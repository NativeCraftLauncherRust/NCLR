# engine — Horizon 补丁层

本目录把 `NclRf` 的引擎改动保存为 **patch series**，上游不 fork 整份源码。

```
engine/
├─ pin.toml          # upstream repo + commit + toolchain
├─ series            # 应用顺序
├─ apply.sh          # 校验 pin 后按序 git apply
└─ patches/          # 12 个领域补丁
```

## 用法

```sh
git clone https://github.com/horizon-rust/horizon.git horizon
git -C horizon checkout "$(sed -n 's/^commit = "\(.*\)"/\1/p' engine/pin.toml)"
engine/apply.sh horizon
cd horizon && cargo build --profile fast -p horizon-game
```

`apply.sh` 会：
1. 对比 `pin.toml` 的 commit 与 checkout 的 HEAD，不一致直接拒绝；
2. 把 `api/engine-api` 复制到 `horizon/nclrf/engine-api`（补丁不包含这份源码）；
3. 每个 patch 先 `git apply --check`，再 `git apply`；
4. 失败即停，不落半套补丁。

## API 依赖

- 补丁把 `nclrf/engine-api` 加入引擎 workspace，并让 `horizon-world` 以
  `path = "../../nclrf/engine-api"` 依赖它；
- 目前接入点：`FeatureDecorationPlan::new` 用
  `nclrf_engine_api::dedupe_by` 去掉同一步骤里重复的 placed feature（否则排序图成环、维度打不开）；
- 该 crate 只依赖 serde/serde_json，可独立放进任何 workspace。

## 校验记录

- pin `69ab572dbd1bf2f2924a424f791014e09d9d0b50`
- 8 个 patch 在**干净 worktree** 上全部 `git apply --check` 通过；
- 打完后 `cargo check -p horizon-game --profile fast` 通过（16 万行级 crate，需 `-j 2` 防 rustc OOM）；
- `0007-mod-api-gaps.patch` 在全部 6 个既有 patch 之上叠加验证：
  `cargo check -p horizon-mod-api -p horizon-mod-vocab --profile fast` 通过。
- `0008-mod-abi.patch` 在全部 7 个既有 patch 之上叠加验证：
  `cargo check -p horizon-mod-api -p horizon-mod-vocab -p horizon-mod-wasm -p cargo-horizon-mod --profile fast` 通过；
  `MOD_ABI` 固定为 1，模组自动导出 `horizon_mod_abi()`，加载器按 abi 放行 layout 差异。
- `0009-client-read-gaps.patch` 在 7 个既有 patch（含 0007）之上叠加验证：
  `cargo check -p horizon-mod-vocab -p horizon-client --profile fast` 通过，
  生成的 host forwarder（`game_host_modules.rs`）已含新增的 `entity_frame_item` 与 `MerchantsHost::merchant`。
- `0010-datapack-list-fields.patch` **在 6 个 patch 的构建树上**单独验证（不依赖 0007/0008/0009）：
  `cargo check -p horizon-mod-vocab --profile fast` 通过，
  `cargo test -p horizon-mod-vocab datapack` 33 项全过（含 5 项新增列表用例）。
- `0011-datapack-nested-fields.patch` 叠在 0010 之上，同样在 **6 补丁构建树**上验证：
  `cargo check -p horizon-mod-vocab --profile fast` 通过，
  `cargo test -p horizon-mod-vocab datapack` **36 项全过**（新增 3 项：嵌套对象解码、拒绝报叶子路径、嵌套 schema 注册期校验）。

## 0009 — 客户端读取补齐（三个 API 缺口）

1. **展示框内容**：新增 `entity_frame_item(entity)`（`EntitiesBackend`，Side both），读 `ItemFrame.getItem`。
   框内物品一直由实体数据 `DATA_ITEM` 同步、`ItemFrame.item` 也一直留着，但公开 API 只有服务端写入，
   客户端 mod（WAWLA 之类）只能靠 payload 绕行。
2. **其它实体的属性**：`native_living_read_target` 在客户端不再只解析本地玩家，改为解析
   「服务器同步给本窗口的任何生物/盔甲架/末影龙」。客户端一直保存 `ClientboundUpdateAttributesPacket`
   的属性实例（`Mob.extra.live`），限制原本是人为的；马的移动速度/跳跃力量、生物最大生命值因此可读。
3. **村民职业/等级**：`merchant()` 从 `MerchantsServerHost` 移入新的 `MerchantsHost`（Side both），
   `merchant_profession`/`merchant_level`/`merchant_villager_type` 客户端从同步的 `VillagerData` 作答；
   `merchant_offers`/`merchant_xp` 仍只在服务端有值（客户端没有这两项数据）。

## 0010 — 数据注册表支持列表字段

`declare_datapack_registry` 的字段类型原来只有标量，任何「一个条目带一组 id」的数据
（EMC 换算的 ingredients、群组归属、多标签引用）都表达不了，只能退化成 `Host::resource()` 读原始字节自解析。

新增 `DatapackFieldKind::List { element, min_len, max_len }`：

- `element` 是新的 `DatapackElement`（六种标量，**不含 List**），列表只有一维；
- 长度由 `min_len..=max_len` 约束，`max_len` 上限 `MAX_LIST_LEN = 4096`，注册期即拒；
- 解码仍是引擎代码，不跑 mod 代码，错误照旧 `DatapackDecodeError` 且**报字段名不报下标**；
- 值侧 `DatapackValue::List(Vec<DatapackValue>)`，元素按文件顺序；默认值校验与标量同一套。

## 0011 — 数据注册表支持嵌套对象

0010 的列表只能装标量，于是「数组里放对象」（`ingredients: [{type, id}]`）、
「对象里放对象」（`groups: { chainmail: { conversions: [...] } }`）仍然只能走 `resource()`。

- 新增 `DatapackFieldKind::Object { fields }`，`DatapackElement` 也新增 `Object { fields }`
  —— 后者让 0010 的列表自动支持"记录数组"，不需要 `Box`（递归经 `Vec` 走），
  所以 wire 层不用处理自引用类型；
- 值侧新增 `DatapackValue::Object(Vec<(String, DatapackValue)>)`，并提供只读便捷方法
  `as_list()` / `object_get(&str)`；
- 嵌套深度上限 `DatapackFieldKind::MAX_DEPTH = 8`，注册期即拒；每层都做名字去重、kind 校验与默认值校验
  （`fields_usable` / `defaults_usable`）；
- **错误改为报路径而非字段名**：`ingredients[2].id`、`group.wieght`、`ingredients[0].count`，
  嵌套数据失败时能直接定位到叶子；顶层路径与原来一致（`power`），既有断言不受影响；
- 列表仍是"不装列表"：数组套数组没有对应 kind，这一点由类型本身挡住。

## 仍属架构级缺口（补丁补不了）

- wasm 世界生成 hook（`register_chunk_generator`/`register_biome_source` 仅 native mod）；
- mob AI / goal 注册 API 完全缺失；
- `Ingredient` wire 类型只含物品（流体配方做不了）；
- 合成台不能新增**参与匹配**的自定义配方类型（`register_read_only_recipe_serializer` 只读不匹配）；
- mod 菜单类型只能挂在方块上，物品无法打开自定义菜单（`open_menu` 只到箱子菜单）；
- 无 Curios 等价饰品槽位系统；
- 客户端实体 NBT：按原版语义客户端本就没有，只能服务端 payload 下发。

## 0012 — 菜单类型可以声明自己的屏幕

`MenuType`（`crates/horizon-mod-package/src/content.rs:930`）此前只认
`slots` / `data_slots` / `results` / `crafting` / `links`，而文档
（`docs/modding/src/how-to/content-mods.md:752`）说菜单"shows it through the mod's own screen (`screen`)"——
文档承诺的字段加载器根本不受，于是 mod 菜单没有声明式的屏幕绑定，方块一开菜单客户端就关掉（ProjectE 转化桌实测）。

新增 `screen: Option<String>`：

- 格式 `<mod>:<screen>`，命名空间必须在本文档声明的 `namespaces` 里（即声明方自己的屏幕）；
  别人的命名空间、未拥有的命名空间、无冒号的裸名、空路径，一律在加载期报错并点名文件；
- 缺省为无屏幕，行为与今天一致；
- 只做**声明与校验**这一半：客户端在该类型菜单打开时调用 `mod_screen_open` 的那一半在 PR #18 里，
  等设计定了再做。

验证：`cargo test -p horizon-mod-package --profile fast` → **171 passed / 0 failed / 2 ignored**，
新增 1 条接受用例（自己的 screen 读回）与 4 条拒绝用例（外来/未拥有/无冒号/空路径）。

## 0013 — 菜单点击带上菜单类型

`menu_clicked` 原来的事件只有 `window`，拥有 mod 菜单类型的 mod 无法判断"这个窗口是不是我的菜单"
（`menu_kind` / `menu_slot` 在引擎私有 `MenusBackend` 上，`MenuRef` 只有 `cursor()`），于是任何"点自己菜单才做事"的逻辑
都会波及玩家点开的箱子——**数据丢失级**错误。ProjectE 转化桌的"学习/遗忘/燃烧"正卡在这里（PR #17）。

改动：事件加 `menu: Option<String>`，由引擎在派发前解析：

- 钩子声明把五个既有字段显式列出并追加 `menu: Option<String>`（生成器的 Call 结构因此为 `MenuClickedCall { uuid, window, slot, button, mode, menu }`）；
- 调用点 `let menu = self.menu(uuid, window).and_then(|m| self.menu_kind(m)).flatten();` 再派发；
- **原版菜单与 `open_menu` 打开的菜单没有注册类型，报 `None`** —— 这正是不能把它改成 `MenuPart` 的原因：
  `open_menu` 的菜单本来就没有 `MenuType`，迁过去会让原钩子对它的原始用途失效（测试夹具实测暴露）。

验证：pin + 0001–0011 + 本补丁，冷构建 `cargo check -p horizon-mod-vocab -p horizon-client --profile fast` **0 error**。

## 0014 — 合成网格的动态结果

`register_read_only_recipe_serializer` 只发布 JSON、从不匹配，所以"结果由堆叠内容决定"的配方
（ProjectE 的 Klein 星、Covalence 修复）只能塞一条原版配方再事后改写，结果槽显示的和拿到的不一致。

新增 `crafting_result` 钩子，**只读 host**（`host = "read"`）：参数里不出现 `ItemStack`，网格以
`grid_items`（id）与 `grid_counts` 传递，mod 回答 `answer_recipe` / `answer_item` / `answer_count`，
引擎用 `Items` 建栈并写入结果槽。

关键点：

- `host = "read"` 让生成器的派发变成 `&dyn Host`（否则是 `&mut dyn ServerHost`），因此可以按
  `SlotRules` 那套"把 Game 借给菜单"的方式进 `Env`，不必改 57 处字面量；
- 只在服务端问，客户端预测仍是引擎自己的答案；
- 消耗仍由引擎按 vanilla 规则执行（每格各扣 1）；"只消耗部分格子"要改取走路径，属于后续；
- 无订阅者时不产生调用。

验证：pin + 0001–0011 + 0013 + 本补丁，`cargo check -p horizon-mod-vocab -p horizon-client --profile fast` **0 error**；
`git apply --check` 在 0013 之上通过。

## 0015 — 无方块 mod 菜单

把引擎已有的 `player_open_mod_menu` 提升为公开的 `PlayersServerHost::open_menu_type`，
让 mod 能打开没有方块背后的菜单类型（如 27 槽容器），配合 `ItemPlace::MenuSlot` 填内容、
`menu_clicked` 的 `menu` 字段接收点击。方法名用 `open_menu_type`，避免与
`Game::open_mod_menu` 重名触发生成器 panic。

验证：pin + 0001–0014 + 本补丁，`cargo check -p horizon-mod-vocab -p horizon-client` 通过。

## 0016 — mod 声明自己的饰品槽

`Parts` 原本只能声明属性、实体类型等，玩家的额外饰品槽（戒指、护符、腰带）只能靠
mod 自己用附件 + 自绘 GUI 兜着：每个 mod 重写一遍过滤与持久化，`living_equipment_change`
也听不到。0016 只落**声明半**，不碰存储与屏幕：

- 新 part `EquipmentSlotsRegistrar::declare_equipment_slots(id, EquipmentSlotSpec)`，
  native 与 wasm 共用同一条注册通路，由生成器自动并入 `Registrar`；
- `EquipmentSlotSpec { count, accepts, drop_on_death, sync }`，
  `EquipmentSlotFilter::{Tag, Items}`：标签名写成 `example:rings` 或 `#example:rings`，
  显式集合是一组 `namespace:path` 物品 id；
- 声明进 `Installed.equipment_slots`，引擎侧可用 `equipment_slot_declarations()` 查询；
  重复 id、越界命名空间、`count == 0` 或超过 8、空/坏过滤器、每玩家超过 8 个槽位或
  8 个佩戴位、注册冻结后的声明，一律拒绝并记入 `refused`（mod 自我拒绝会回滚本次声明）；
- **标签存在性不在注册期校验**：注册时 datapack 的 item tags 还没加载，命名会被保存下来，
  由加载阶段判定未知标签，不能把"标签不存在"误当作"谁都不接受"。

按设计稿 #11/#15 的分工，0017 再做 `player_slot` / `player_set_slot`（走已有的
`AttachedStacks`），0018 再做属性修饰解析（真正贵的一半）。

验证：pin + 0001–0011 + 本补丁，`cargo check -p horizon-mod-vocab -p horizon-mod-api
-p horizon-client -p horizon-mod-wasm -p horizon-port-pack --profile fast` 0 error；
`cargo test -p horizon-mod-vocab -p horizon-mod-api -p horizon-mod-api-gen --profile fast`
全绿（新增 5 条声明校验用例）；干净树下 `git apply --check` 通过。

## 0017 — 玩家读写声明过的饰品槽

0016 只让 mod 说出「我有几个戒指位、它们接受什么」，还没有地方放东西。0017 把读写接到玩家已有的附件存储上：

- `player_equipment_slot(player, slot, index)` 与 `player_set_equipment_slot(player, slot, index, stack)`，
  服务端读写、拥有者客户端只读（`client_equipment_slot`）；`PlayerRef` 也有对应 handle 方法；
- 两个附件按死亡规则分开：`equipment_slots_keep`（戒指留下）与 `equipment_slots_drop`（腰带掉落），
  扁平索引来自冻结的声明顺序，不超过 8 个佩戴位；
- 写路径检查调用 mod 是否拥有该声明、位置是否越界、物品是否过过滤器、数量是否超过物品上限；
  拒绝分别命名为 `UnknownEquipmentSlot` / `EquipmentSlotIndex` / `EquipmentSlotOwner` /
  `EquipmentSlotFilter` / `Stack`，不写部分状态。写入进附件 journal，提交时触发装备事件和属性重算；
- 同步只发给拥有者本人：`attachment_sync` 对这两个命名空间按 holder 的 uuid 过滤收件人，
  追踪该玩家的其他客户端拿不到饰品内容；
- wasm 的调用方身份由生成的 import 从当前 `WasmMod.id` 注入，native 走已有的 dispatch scope，
  两条路径共用同一个归属校验。

验证：pin + 0001–0016 + 本补丁，冷 `cargo check`（vocab/api/client/wasm/api-gen/port-pack）
0 error；vocab + mod-api + api-gen 测试全绿；新增 caller guard 嵌套恢复测试。

## 0018 — 饰品上的属性修饰参与计算

0017 能把戒指放进声明过的槽位，但 `max_health` 之类的组件写在戒指上时不会生效：
`apply_equipment` 只看四件护甲和两手。本补丁让饰品走同一条 `item_attribute_modifier` 解析路径：

- `apply_equipment()` 在重算玩家属性前，按声明顺序读出两个饰品附件的栈（服务端权威），
  逐栈调用既有的 `item_attributes::attribute_modifiers()`，并把结果写进同一张 transient modifier 表；
- 每个修饰的 id 带 `<slot>#<index>:` 前缀，避免两枚戒指的同名修饰互相覆盖；
- 卸下或换掉饰品走原来的 `After::PlayerEquip` 提交路径，旧的 transient 修饰先清掉再重算，
  最后照旧 `clamp_health_to_max()`；
- LAN guest 的 `play.equipped` 快照加上饰品栈，所以 mod 菜单里换戒指在下一次 guest 回合就会重算属性；
- 不改 `item_attribute_modifier` hook、`EquipmentSlot` 枚举或 wire 布局；槽组按字符串匹配，
  组件里写 `any` 或写声明的槽 id 都能命中。

验证：pin + 0001–0017 + 本补丁，冷 `cargo check` 0 error；核心 crate 测试全绿。
客户端 test binary 在本机链接时被环境 SIGTERM 终止（不是编译错误），留待 CI 验证运行期断言。

## 0019 — mod 自定义显示上下文

`ItemDisplayContext` 在 vanilla 里是枚举，NeoForge 用 `IExtensibleEnum` 让 mod 往里加值，
于是 mod 会写下 `"when": "twilightforest:jarred"` 这样的选择项和同名的模型 `display` 键。
引擎把 `display_context` 的选择项与 `display` 的键都按 vanilla 十字面校验，遇到这种 id
直接判 `invalid display context`，**整条物品定义作废**：暮色森林的九个战利品每读一次就是
一条 `item definition ... not loaded`，贴图全空。

- 新类型 `DisplayKey::{Vanilla(DisplayContext), Custom(String)}`，`parse` 接受 vanilla 名或
  `minecraft:` 之外的名字空间 id；`Context.display` 改用它，仍是 `Copy` 语义（`Vanilla` 分支）；
- 模型 `display` 解码多收一个 `custom` 表（显式 `null` 也算占位），父链继承时子优先，
  烘焙进 `BakedItemModel::custom_transforms`，`layer_matrix` / `transform` 按 key 查表；
- 渲染侧 `ItemRenderState.display` 换成 `DisplayKey`，`gui_glint`、左手判定只在 `Vanilla` 命中时成立，
  自定义上下文永远不算 GUI、也不算左手；
- mod API 新增 `BlockEntityDrawContext::item_with_context(stack, context, owner_yaw, seed)`：
  mod 画自己的容器（罐中战利品的方块实体）时按名字指定上下文，不被 ABI 的十个值卡住，
  非法 id 返回 `false` 而不是画错；
- **ABI 不动**：`ItemDisplayContext` 仍是 vanilla 十个值，`TryIntoApi` 对自定义上下文读回 `None`，
  老 mod 编译与运行行为不变。

多点选择（`minecraft:select` 里同一个自定义上下文当 `fallback`）与「未知上下文退回 `none`
照画」的语义沿用 vanilla：未命中的 case 走 `fallback`，没有 `fallback` 才是 `Missing`。

验证：pin + 0001–0016 + 本补丁，`cargo check -p horizon-assets -p horizon-mod-vocab
-p horizon-mod-api --profile fast` 0 error；`cargo test -p horizon-assets` **111 通过**
（新增 4 条：自定义 case 选中自己的模型、上下文合法性、父链继承、带自己变换烘焙）；
干净 69ab572 树上 `git apply --check` 通过，且只打 0001–0006 时同样通过。

## 0020 — 客户端批量读列

地图类 mod 在客户端只能一格一格问：一屏地图瓦片（256×256）就是 65,536 次跨 ABI 的
`level_block_state`，洞穴模式还要乘上每列 384 格，量级直接不可行。服务端早就有
`read_columns`（一次调用返回状态表、每列基准高度、索引与群系草/叶/水着色），客户端没有对应的读。

0020 把同一个形状搬到客户端：

- 新方法 `ClientViewClientHost::client_read_columns(columns, heightmap, range)`，返回
  `ColumnBlocks`，与服务端 `read_columns` **完全同一个类型**：状态表 + 每列基准高度 +
  自下而上的方块索引 + 群系着色（未混合）；
- 读的是客户端自己手上的区块副本（`read_loaded_block_columns` 本来就跑在客户端世界），
  客户端没持有的列按空气读，和 `client_surface_heights` 的约定一致；
- 限制沿用 `read_size`：`below + above` 为 0 或超过世界高度、整次读超过 1,048,576 格都拒绝并说明原因；
  大范围地图按 256×256 分块读，一块一次调用；
- `Err` 只在没有客户端世界、参数越界或超量时返回，读不到区块不算错误。

效果：地表取色从 65,536 次调用变成 1 次；洞穴模式要的「某高度以下的楼层」把 `range` 往下探即可，
不必每列扫满高度。

验证：pin + 0001–0016 + 0019 + 本补丁，`cargo check -p horizon-mod-vocab -p horizon-client
--profile fast` 0 error；干净 69ab572 树上 `git apply --check` 通过。

## 0021 — mod 图像的部分上传

`mod_image` 只能整张换：1024×1024 的地图每次滚动或缩放都要重传 4 MiB，走路时按帧率传会顶满
带宽；同一张图里放多张瓦片（16 张 256×256）也没有办法只更新其中一张。地图 mod 真正的瓶颈在这里，
不在图大小。

0021 加一个矩形上传：

- 新方法 `ClientRenderClientHost::mod_image_patch(rect, rgba)`：`rect` 是
  `[x, y, width, height]`（像素），只替换 mod 图里这一块，其余保持不变；
- 校验与 `mod_image` 同一套：矩形必须整块落在槽内、宽高非零、`rgba` 恰好是 `width * height * 4`，
  否则返回 `false` 且不改变任何像素；
- 底层复用已有的 `map_patches`（`horizon_client::font::Patch` 本来就带 x/y/宽/高），
  所以是一次普通的 texture patch，不新增纹理、不新增图集槽。

效果：瓦片图集方案成立——地图把 16 张 256×256 瓦片拼在 1024×1024 里，只补变化的瓦片（256 KiB，
而不是 4 MiB），1024 格视距在 1 px/格下变成 4096 格且拖动不卡。

验证：pin + 0001–0016 + 0019 + 0020 + 本补丁，`cargo check -p horizon-mod-vocab
-p horizon-client --profile fast` 0 error；新增一条 `#[ignore = "daily"]` 的像素级用例
（先整张上传、再补中间矩形、经 `native_sprite` 走真实 HUD 管线，断言补丁内变黑、补丁外仍是绿，
越界与尺寸不符都被拒）。

## 新增 patch 的规则

1. 先在 `D:\nclrf-tf-engine` 里改，跑通构建；
2. 只提交**语义改动**（`git diff -w` 应为唯一差异来源；行尾必须是 LF）；
3. 按领域归入现有 patch 之一，或新增 `000N-`；
4. 重新生成后必须在干净 worktree 上验证 apply + 构建；
5. 同步更新 `series` 与 `pin.toml`（若升级上游）。
