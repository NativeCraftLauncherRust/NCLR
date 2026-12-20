# Horizon 2da1c007 上游移植分支

本分支（`upstream/horizon-2da1c007`）把 NCLR 的 Horizon 引擎从
`87f37a793e5d08fbce702adf80f12c1f943157de` 更新到
`2da1c007d805b4090fc10812762944a3d1a59667`（上游 2026-12-17 的 `main`，
比 87f37a 多 144 个提交）。它不合并 `main`，原来的
`upstream/horizon-87f37a` 分支保留不动。

后续上游更新的兼容方案见 [nclr-horizon-update-plan.md](nclr-horizon-update-plan.md)；
给 NCLR 添加私有 Mod API 的步骤见 [nclr-private-api-guide.md](nclr-private-api-guide.md)。

## 接入方式

- `vendor/horizon-2da1c007.tar.gz.??` 是 2da1c007 的上游源码归档。
- `scripts/prepare-horizon.sh` 解压归档、覆盖 `port/horizon-ios`、`port/hzr-*`
  和 `port/winit`、把 `port/horizon-ios` 等加入工作区，然后应用
  `patches/nclr-engine-2da1c007.patch`，最后运行 `scripts/check-media-abi.py`。
- `patches/nclr-engine-2da1c007.patch` 是在 87f37a 的完整 NCLR 层与上游
  2da1c007 之间做三方合并后导出的单一引擎补丁。除大量自动合并外，真实文本冲突
  为 15 个文件、19 处（`game.rs` 的 iOS 指针/模块、`dialogs.rs`、`friends.rs`、
  `inventory_slots.rs`、`audio.rs`、`hud_layout.rs`、`item_use.rs`、
  `native_give_stack.rs`、`resource_load.rs`、`wire/host.rs` 等），以及上游新
  `GuiPointer`/`DisplayKey`/`ModifierRow.coverage` 等类型的编译适配。
- NCLR wire 兼容层按 append-only 处理：
  - `crates/horizon-mod-api-gen/src/wire/calls.rs` 的 `numbered_imports` 把冻结的
    1472 个 import 固定在前面（包含 media 1459..1467 与 NCLR 追加的
    1468..1471），上游新增的 599 个 host call 追加在后，总数 2071；老的数值 ID
    不变，legacy ABI1 仍按名字映射。
  - `legacy_abi1_payloads` 的 `p1.screen.menu_window` 投影从 27 更新到 29：
    2da1c007 在 87f37a 之上又新增了两处 ScreenView payload 写入；legacy guest
    仍不接收 `menu_window`，Cake 的 `can_always_eat` 返回值投影不变。
  - `abi/nclr-wire-contract.json` 重新冻结：1738 个 `source_sha256`、新的
    `generated_host_sha256`、imports 2071 条（旧 1472 前缀原样）、exports 1027 条
    （旧 846 前缀原样 + 上游新增的 181 个回调），并更新
    `legacy_payload_projection` 说明。
  - `crates/horizon-mod-wasm/src/legacy_abi1.json`（69ab572 旧线上客 profile）不变；
    `scripts/check-media-abi.py` 的断言不变并通过。
- 旧的 `patches/nclr-engine-87f37a.patch`、`vendor/horizon-87f37a.tar.gz.??` 和
  `docs/upstream-horizon-87f37a.md` 保留作上一底座的记录。

## 已验证（Windows 宿主）

环境：Horizon Launcher 自带 Rust 1.99.1 x86_64-pc-windows-gnu 与自带 gcc；
target/CARGO_HOME 使用纯 ASCII 路径。

- 从 2da1c007 归档分片 + `scripts/prepare-horizon.sh` 重新 prepare 成功，
  `check-media-abi.py` 通过；重放树与三方合并结果逐文件一致（忽略根
  `Cargo.toml` 的成员顺序与 `third_party/winit/target` 构建产物）。
- `cargo metadata --no-deps` 通过。
- `cargo check -p horizon-mod-api-gen --lib`、`cargo check -p horizon-mod-api`、
  `cargo check -p horizon-client --lib`、`cargo check -p horizon-client --tests`
  通过（client 14 warnings）。
- `cargo test -p horizon-mod-wasm --lib`：128 passed，0 failed，7 ignored。
- `cargo test -p nclrf-engine-api` 通过（17 tests）。
- `scripts/check-launcher-source.sh`、`bash -n scripts/prepare-horizon.sh`、
  `bash -n scripts/build-launcher.sh` 通过。
- 用 Rust 1.99.1（host）+ `wasm32-unknown-unknown` rust-std/rust-src 运行
  `cargo-horizon-mod wasm-std`：重新生成的 std 与现有
  `ios/wasm-std/horizon-wasm-std-1.99.1.wasm` **字节一致**
  （sha256 `c1d04e08…`），所以 std 与 `check-media-abi.py` 的 std 哈希无需改动。
- 从 2da1c007 引擎构建 `cargo-horizon-mod` 并重建
  `fixtures/wasm-smoke/wasm_smoke.hmod`（sha512 见
  `fixtures/wasm-smoke/horizon-mod.toml`，`cc60cecd…`）；
  `nclr-wasm-verify ios/wasm-std fixtures/wasm-smoke/wasm_smoke.hmod` 通过
  （shared-library link、package linking、API and initialization passed for 1
  packages）。
- 旧 87f37a smoke 已作为 `fixtures/compat/87f37a-wasm-smoke.hmod` 加入回归夹具。
  其最初被拒于 `Backend::level_block_shape changed`；上游在 2da1c007 只是给
  `BlockShapeKind` / `ClipBlock` / `ClipFluid` 追加了枚举变体，旧值的判别码不变。
  `horizon-mod-wasm/src/calls.rs` 的 `COMPATIBLE_CHANGED_CALLS` 白名单已放行
  `Backend::level_block_shape`、`Backend::level_clip`、`Backend::level_clip_typed`
  的旧 layout（`cargo test -p horizon-mod-wasm --lib` 仍 128 passed）。
  随后 `Backend::level_dimension_type` 因 `LevelDimensionType` 中间新增
  `hide_sun`、`hide_moon`、`hide_sunrise` 三个 bool 被拒：已新增旧 34 字段的
  `LevelDimensionTypeV1`，生成的 host 在调用方 `layout_mismatch`（旧 ABI 1 layout）
  时把该调用返回编码为 V1，否则保持新类型；contract 已重新冻结。
  2da1c007 还给 `TicketController` 增加了私有字段 `registered_id: &'static str`。
  旧 smoke 的四个相关调用曾被拒；已在 host 生成器中对 `module.layout_mismatch`
  的旧 guest 按旧 `u32(slot)` 形状解码 `TicketController`（新 guest 保持完整
  形状），并放行 `Backend::level_mod_forced_chunks`、`chunk_set_mod_forced`、
  `chunk_set_transient_forced`、`level_request_chunk`；`player_open_mod_menu`
  （仅追加 `OpenMenuError` 变体）也加入白名单。
  2da1c007 还给多个 wire 结构体追加字段/变体。已为 `ModContainer`、`ModEnergyBuffer`、
  `ModFluidTanks`、`SoundPlay`、`ClientFishingHook`、`DimensionSettings`、`Screen`
  生成旧 `*V1` wire 形状与转换，生成 host 对旧 layout guest 解码旧参数（Returns 分别
  为 `CapabilityProviders::{block_container,block_energy,block_fluids}` 与
  `ClientSession::client_fishing_hook` 编码旧 `*V1` 返回）。`CommandArgumentValue`
  在中间插入 `Long` 变体导致 `CommandInvocation` 变化，也加了
  `CommandArgumentValueV1`/`CommandArgumentV1`/`CommandInvocationV1` 返回适配
  （旧 guest 的 `Long` 值映射为 `Number(v as f64)`）；`open_menu_type`、`data_fix`、
  `register_ticket_controller` 等追加型/返回变化已放行（旧 guest 的
  `register_ticket_controller` 返回旧 u32 slot）。诊断开关
  `NCLR_DEBUG_CALL_MISMATCHES=1` 现在同时收集 import 与 export mismatch。
  import 侧的 `held-EntityRenderLayer::submit`、`held-EntityRenderer::submit`
  （`EntityRenderState` 新增 `item: Option<ItemRenderState>`）也有旧 `EntityRenderStateV1`
  入参解码（`layout_mismatch` 时），并有 2 个运行时测试：旧调用者传给 held handler 的
  state 为 `item: None` 且旧七字段逐项不变，当前 layout 调用者保留 `item: Some`。
  export 侧 16 个 changed hook（`BlockEntityPart::{can_place_item,screen}`、
  `CommandArgumentType::kind`、`EntityRenderLayer::submit`、`EntityRenderer::submit`、
  `Hooks::{item_attribute_modifier,living_model_posed,play_sound,play_sound_source,
  play_streaming_source,register_render_pipelines,render_first_person_body,
  run_mod_command,toast_add,validate_tickets}`、`MenuPart::menu_screen`）已加入
  `COMPATIBLE_CHANGED_EXPORTS` 白名单，并为其中 15 个生成旧 payload 投影（新 `*V1`
  wire 类型：`SoundPlayV1`、`ScreenV1`、`CommandInvocationV1`、
  `ItemAttributeModifiersV1` 链、`EntityRenderStateV1`、`RenderPipelineV1`、
  `TicketController` 旧 u32 slot、`toast_add` 的 `Mod`→`Other`、`can_place_item` 旧
  事件/回复）；`CommandArgumentType::kind` 只是追加了枚举变体，allowlist 足够。
  `crates/horizon-mod-wasm/src/runtime_tests/legacy_exports.rs` 先用合成旧 layout
  的 WAT guest（真实 87f37a export hash）对 16 个 hook 各做一个运行时测试：校验 host
  写出的请求字节等于旧 wire 形状，并校验旧形状回复被解码、lift 并写回。另有 6 个
  **真实 87f37a SDK 编译的 listener**测试，夹具是
  `fixtures/compat/nclr_legacy_listener-0.1.0-87f37a.hmod`（3,539,967 bytes，
  sha256 `925115dc…d419f`，`toast_add`、`play_sound`）和
  `fixtures/compat/nclr_legacy_listener-0.2.0-87f37a.hmod`（3,550,954 bytes，
  sha256 `f66dcfba…3d59b`，实现/订阅全部 16 个 changed export）。测试走生产加载
  路径（`Package::read` + `horizon_mod_wasm::load` + `loaded.initialize`，配
  `ios/wasm-std`）实例化它们：
  - v0.1.0：`toast_add` 的旧 guest 看到 `Other`、回写 `NCLR87-TOAST[...]` 标记 title
    与 `NCLR87-TOAST-ACK` description、返回 `Flow::Cancel`（`dispatch_toast_add` 使
    `cancel == true`）；`play_sound` 的旧 9 字段 echo 回复 lift 后
    `effects == SoundEffects::NONE`、`instance/starting` 不变，
    `nclr87:probe/cancel` 分支 lift 为 `None`。
  - v0.2.0：8 个原先未覆盖的 Hooks（`play_sound_source`、`play_streaming_source`、
    `item_attribute_modifier`、`run_mod_command`、`validate_tickets`、
    `living_model_posed`、`render_first_person_body`、`register_render_pipelines`）；
    用捕获式测试 Registrar 从真实 `Hooks::register` 拿到的
    `BlockEntityPart::{can_place_item,screen}`、`MenuPart::menu_screen`、
    `CommandArgumentType::kind`；以及从注册事件捕获的 `EntityRenderLayer::submit` /
    `EntityRenderer::submit`。
  因此 16/16 changed export 都有真实旧 SDK listener 的运行时证据。另有三个 69ab572
  legacy profile 测试：旧数值 export id 68（`Hooks::can_eat`）和 numeric import id 51
  （`Host::is_loaded`）经 `legacy_abi1` 名字映射成功；非 legacy layout 仍禁止 numeric
  `horizon.host`。修了 `runtime.rs::control`：原来它拒绝所有非保留 id，使
  `legacy_abi1::import` 永远不可达；现在只对精确旧 layout 放行。**真实 Keystrokes
  3.0.1 现已有兼容并通过加载/初始化/注册回归**：
  - `ios/wasm-std` 增加了历史成员 `horizon-wasm-std-69ab572-legacy.wasm`
    （652,933 bytes，sha256 `123d39c4…296b`；与 `fixtures/wasm-std-legacy.wasm`
    同字节；`manifest.json` 中它的 rustc/sdk/build_policy provenance 如实为 `null`）。
    新 std 排序在前，正常模组行为不变；只有候选循环落到这个精确 sha256 的旧 std 时，
    `link.rs` 才对缺失的 `horizon_group_words` 放行，且 `runtime.rs` 要求每个 mod 的
    layout 正好是 legacy profile `7170628247135325645`，否则拒绝。
  - legacy profile guest 的 `horizon_hook` 早于 CALLS 查询协议（`0xFFFFFF04`），
    因此 `runtime.rs` 对 legacy profile 跳过 `calls_of`/`calls::check`（它没有 per-name
    call table）；其它 guest 照常验证。旧 `Hooks::subscribed`（旧数值 export 0）经
    `legacy_abi1::export` 映射后正常应答 4 个订阅：`MouseButtonPre`、
    `ClientResourcesReloaded`、`RenderFramePre`、`RenderGuiPost`。
  - 新回归测试 `real_69ab_keystrokes_3_0_1_loads_initializes_and_registers_with_the_legacy_std`
    走生产 `Inventory::read(ios/wasm-std, …)` + `load_packages`：第一个 std candidate
    （1.99.1）对真实 Keystrokes 失败，第二个旧 std candidate 加载成功；断言
    `refused` 空、layout/legacy、4 订阅、`initialize`、`install_parts_fixture` 注册成功
    且未停止，并实际调用订阅的 `client_resources_reloaded` 无 refusal。
    `nclr-wasm-verify ios/wasm-std fixtures/legacy-wire/keystrokes-3.0.1.hmod` 也通过。
  详见 `docs/nclr-runtime-regression-plan.md`。旧 87f37a smoke 与两个真实 listener
  都通过 `nclr-wasm-verify ios/wasm-std <fixture>`（package linking、API and
  initialization passed for 1 package），`scripts/check-mod-compat.py` 3/3 pass；
  verifier 本身仍只覆盖加载/初始化。`cargo test -p horizon-mod-wasm --lib`：
  **155 passed、0 failed、7 ignored**（`runtime_tests::legacy_exports` 过滤 27 passed）。
- **修复全量测试偶发 flake**：`an_oversized_guest_log_line_is_cut_before_it_is_copied`
  曾偶发在 `assert_eq!(answer, Some(()))` 得到 `None`。根因是
  `a_hook_that_runs_past_its_budget_keeps_its_group` 曾把进程级
  `runtime::CALL_BUDGET` 设为 1 ms，并行时其它测试的非-load call 撞上 1 ms 截止
  （50 KB log 的 debug 调用偶尔超时）。现在 `State` 有 per-module
  `call_budget_override: Option<u64>`，`try_call` 先看它再看进程级 `CALL_BUDGET`；
  该预算测试只设置自己 module store 的 override，`copy_probe::with_load_budget`
  的进程级 30 s 行为不变。修复后连续两次全量 lib 测试 155 passed / 0 failed / 7 ignored。
- **iOS-only 编译修复**：macOS Xcode 27 / CI #528 暴露的 `horizon-client` iOS-only 错误
  已修（commit `9cfcb46`）：删掉 `entry.rs` 末尾重复的 `IOS_VIRTUAL_MOUSE_MODE` /
  `set_ios_virtual_mouse_mode` / `ios_virtual_mouse_mode` 第二份定义（保留前面带注释的
  第一份），并把 `hud.rs` iOS-only `draw_menu_cursor` 调用的 `self.cursor` 改成
  `self.cursor.pixel()`。Windows `cargo check -p horizon-client --lib` 通过；macOS
  结果待 CI 重跑。

## 未完成 / 仍依赖其它环境

- **旧 ABI1 模组兼容仍不完整**：旧 87f37a smoke 已能通过加载/初始化验证；export
  侧 16 个 changed hook 已有旧 payload 投影，并由合成旧 layout WAT guest（16 个）和
  真实 87f37a SDK listener（v0.1.0 的 toast_add/play_sound + v0.2.0 的其余 14 个）
  做了运行时回归（`runtime_tests::legacy_exports` 27 项通过）。import 侧 held 渲染回调
  的旧 `EntityRenderStateV1` 入参也已适配并测试。真实 69ab572 Keystrokes 3.0.1 现在能
  经旧 std candidate 加载/初始化/注册并由回归测试覆盖，一个订阅 hook 实际调用成功；
  仍未覆盖它的其余 3 个渲染/GUI 订阅 hook（需要 `Host::on` 等真实 host 能力，测试
  FakeHost 未实现）。其它 import 侧 `*V1` 适配不在本轮 harness 中。
  payload 投影的 15 个 hook adapter 已迁到 schema 化的
  `abi/nclr-legacy-hook-adapters.json`（owner::name + ops，exactly-once；生成输出
  字节不变）；P2.2 第一切片已把 SoundPlay family 三个 hook 改为
  `mod_api::LegacyCodec<T>`（`abi/nclr-legacy-codecs.json`，生成 host 哈希
  与 contract 已更新），P2.2 第二切片迁完其余 type-shaped hooks，现仅剩
  `BlockEntityPart::can_place_item` 字段级 ops adapter（见
  `docs/nclr-p2-adapters.md`）；旧夹具现在有
  `fixtures/compat/87f37a-wasm-smoke.hmod`、`nclr_legacy_listener-0.1.0-87f37a.hmod`
  与 `nclr_legacy_listener-0.2.0-87f37a.hmod`（都只做 load/init，后两者的 hook 由
  lib tests 实际触发）。ABI 差异门禁已实现（`scripts/check-abi-diff.py`）；详见
  `docs/nclr-horizon-update-plan.md`、`docs/nclr-runtime-regression-plan.md`。
- **iOS/Xcode 真机验证未做**：没有 xcrun/iPhoneOS SDK；`horizon-ios` 静态库、
  `ios/build.sh`、`build-launcher.sh`、IPA 与真机启动/触控/Mod 加载/音频回归
  仍需 macOS + Xcode 27。iOS-only 代码（`#[cfg(target_os = "ios")]`）的
  `GuiPointer`/`DisplayKey` 适配的 iOS-only 编译错误已按 CI #528 修复（`9cfcb46`），
  需用 macOS CI 复验；游戏内行为/真机仍没有跑。
- `scripts/test-wasm-std.py` 的 `check_preparation` 仍是旧的逐项补丁反向流程，
  `check_preflight` 依赖 macOS 打包工具链，整脚本仍未适配本接入方式。
- 本分支引擎基线上游仍只到 `2da1c007`；NCLR-work 的 `main` 独有提交 `4c8c223`
  （TradeCycling）已通过合并保留历史，且其引擎语义已移植到本分支，见下。

## main 合并：服务端交易刷新（TradeCycling，issue #55）

NCLR-work `main` 的独有提交 `4c8c223` 已 merge 进本分支（保留 main 历史）。
它原先以旧 1472 项 import 表为基数的 `0074-nclr-trade-cycling.patch` 不再用于
本树（已移除）；交易的语义移植直接进入 `patches/nclr-engine-2da1c007.patch` 与冻结契约：

- `TradeCycling`（`can_cycle_trades` / `cycle_trades`）作为 `ServerHost` 的 supertrait；
  词表 `trade_cycling.rs`、导出的 trait、host generator 的 `SERVER_HOST_TRAITS`
  与 test-double 默认实现、generator 的 `areas_source`/`generate` 都已包含。
- **import 编号按当前 2071 项契约实际追加**：`TradeCycling.can_cycle_trades = 2071`、
  `TradeCycling.cycle_trades = 2072`（不是 main 的 1472/1473）。原有 id 0..2070
  （包括 frozen 0..1471）一一不变；`legacy_abi1.json` 的旧布局/旧映射不动。
- `crates/horizon-client/src/game/modding/native_trade_cycling.rs`（host 自己窗口与
  LAN guest 会话的读取/重新生成/推送 + 测试）与 `trading.rs`/`lan_trading.rs` 的
  可见性修改来自 main 语义，适配到 2da1c007 树。
- `scripts/check-media-abi.py` 的 trade cycling 检查改为 2071/2072；
  `scripts/apply-nclrf.py` 已在本分支废弃（early exit），不在其中恢复旧 0074 应用。
  `docs/trade-cycling.md` 的 ABI 段落与补丁路径已同步到本树。

## Issue #57 核验：非玩家 mob 的 worn armor 已渲染

GitHub issue #57（“Non-player mobs do not render worn armor layers”）的代码指针是
`creatures/mod.rs` 中 `let armor = if is_player { self.worn_armor_layers(mob) } else { Vec::new() };`。
在 2da1c007 分支（含 0204d28）上，该 `armor` 只是 **玩家 avatar 的 `extra` 列表**
（`render_with_hidden` 的参数）；同一渲染块已经计算 `let worn = self.mob_armor_layers(mob);`
并把 `worn` 传给 `render_skinned_with_packs`、`render_seen_invisible`、
`render_layers_with_hidden`、`render_with_hidden`。非玩家经以下通用路径绘制：

- `Game::mob_armor_layers -> worn_equipment_layers` 按 `extra.equipment`/gear、物品的
  `equippable` 资源和 `humanoid`/`humanoid_leggings`/`humanoid_baby` 层类型解析盔甲层；
- `mobs::render::layers_into -> humanoid_armor` 把 `worn` 的层加入所有非 avatar、非
  equine 的类人 mob 的模型层（baby、trim、染色、`render_worn_equipment` 的
  hide/tint/glint 均沿用既有路径）；CPU 与 GPU/skinned 路径都经 `layers_into`。

因此本分支不再复现该 issue；旧 `armor` 的空 Vec 非 bug（代码处已加注释）。
既有回归测试 `game::armor_stands::worn_equipment_tests`（5 个）已覆盖 adult/baby
husk、trim、spawned gear；本轮又新增 `crates/horizon-client/src/game/modding/native_equipment_render_tests.rs`
中的 `a_non_player_humanoid_draws_each_worn_armor_piece`：通过真实 `Game::mob_geometry`
给 zombie 逐件穿四件钻石盔甲并检查顶点数增加、脱掉后回到裸体。该测试 Windows 本地
在 `HORIZON_TEST_RESOURCES` 下运行通过（79.38 s）。**无行为代码改动、无 ABI/contract 变化**。

## Issue #60：RenderHand 请求原生本地玩家手臂

新导出 `ArmSide{Left,Right}`（物理左右，`client/first_person.rs`）及
`BlockEntityDrawContext::draw_local_player_arm(side, transform) -> bool`（host/draw.rs
末尾，非 hand draw 默认 false）。host call **追加为 import id 2073**（contract
2074 imports；0..2072 包括 frozen 0..1471、TradeCycling 2071/2072 不变）；
`APPENDED_IMPORTS` 固定其发布顺序。`RenderHandEvent` v2 的 payload/字段不改。

实现：`BlockEntityDraw` 只在 `render_hand_cancelled` 建的 hand draw 上开启
`[Left,Right]` 请求槽；请求经有限性/scale>0/blocked 检查、每次 draw 同侧 first-wins；
`hand_geometry` 按 `side_hand`（主手设置）映射到主/副手，合并跨事件请求（先到先得），
在 OIT 清理前（整手事件循环之后）以 `to_world(sway) * part_pose_matrix(transform) *
player_arm_pose(left, equip_displacement(heights[idx], scales[idx]), attacks[idx])`
调用现有 `first_person_arm`，按手部 run 标记并照常触发 `RenderArmEvent`。拒绝/跳过空
主手自然臂、任何地图帧、own invisible、shown=false 的手位、legacy_block 副手、
无本地玩家/皮肤/宽窄臂模型；无效变换不占槽。复用现有皮肤/slim/袖口/光照/姿态。

验证：4 个 Windows Game-level runtime 测试 + 1 个请求槽单测（见
`docs/local-player-arm.md`）。无 ABI 破坏；iOS/WASM 实机与旧引擎对新 import 的
链接拒绝行为不在本机验证范围（文档已说明需要 legacy build）。

## Issue #56 首批：寄生方块写入与 Bat 目标 API

为 MITE 风格生物机制追加的两个 host API 已进入本分支（详见
`docs/mod-api-infest-and-bat-target.md`）：

- `BackendMut::level_set_infested(level, pos, infested) -> Result<bool, LevelWriteError>`：
  按原版 infest 白名单与 `minecraft:` ↔ `minecraft:infested_` 映射写入/还原本方块的
  可寄生形态，保留 properties 并走 `NEIGHBORS | CLIENTS` 标准写入；非白名单/越界/重复/
  锁定返回 `Ok(false)`，句柄过期或 level 不可用返回 typed Err。
- `Backend::mob_bat_target(mob) -> Option<[i32;3]>` 与
  `BackendMut::mob_set_bat_target(mob, Option<[i32;3]>) -> bool`：仅 `Species::Bat`，
  读写 `extra.positions[0]`，越界（绝对值 > 2,000,000,000）拒绝；不修改导航/Goal。
- imports 按顺序追加为 **2074 `level_set_infested`、2075 `mob_bat_target`、
  2076 `mob_set_bat_target`**；连同 issue #60 的 2073，当前 contract 为 **2077 imports**。
  既有 0..2072（含冻结 0..1471、TradeCycling 2071/2072）不变，`legacy_abi1.json` 未改。
- 验证：`cargo check -p horizon-mod-api`、`cargo check -p horizon-client --lib`、
  `cargo check -p horizon-client --tests` 通过；新增的 infested 与 Bat 定向测试各
  1 passed；合并 #60 后 `horizon-mod-wasm --lib` 155 passed / 0 failed / 7 ignored；
  ABI gate 23 additive / 0 undeclared breaking / OK；FROZEN_IMPORTS、media ABI、
  patch reverse-check 通过。
- 未在本切片：完整 wasm 自定义 Goal 协议、mob 发射前 hook、原版女巫选药替换等大项；
  现有可用通用组合与仍缺项见 issue #56 回复草稿/维护者说明。

## Issue #56 第 2 项：`mob_projectile_launch` 预发射 hook

在 `Game::launch_mob_projectile` 最前（实体 id 分配、LlamaSpit 粒子、Flame/附魔
projectile_spawned、旧 `projectile_launch` 之前）触发新服务端 cancel export hook
`Hooks::mob_projectile_launch`。新增导出 Wire 类型 `MobProjectile`
（`entity_type`, `position`, `velocity`, `yaw`, `pitch`, `fire_ticks`, `critical`,
`base_damage`, `pierce_level`）及 `MobProjectileLaunchEvent`（`mob: Option<EntityRef>`,
`weapon: Option<&ItemStack>`, `projectile: &mut MobProjectile`, `cancelled: bool`）。
可改箭字段/位置/速度/旋转/燃烧，改常见 vanilla 投射物类型，或取消；无效数值或
不支持的类型修改整体忽略，原弹仍发射。覆盖 `MobEvent::Projectile`、`BowShot`、
`CrossbowShot` 普通箭；不覆盖玩家发射、命令/dispenser、反弹重入队与装填烟花火箭的
弩（独立 rocket 路径）。

ABI：**imports 不变仍 2077**；contract exports 追加 `Hooks::mob_projectile_launch`
id **1024**（exports 1028，旧 id 不变）；generated_host_sha256 已 refreeze。
`MobProjectile` 是新增导出类型；hook 是新增 export。详见 `docs/mob-projectile-launch.md`。

本地验证：`cargo check -p horizon-mod-api --lib` + `cargo check -p horizon-client --lib`
PASS；2 个 Game-level 测试（`mob_projectile_launch_tests`，HORIZON_TEST_RESOURCES）
**2 passed / 0 failed**（71.01s）；ABI gate **29 additive / 0 undeclared breaking**；
`FROZEN_IMPORTS OK: 1472 frozen imports match contract prefix (of 2077 total)`；
`check-media-abi.py` PASS。未在 Windows 验证实机 WASM/iOS。

## Issue #56 追加：`spawn_projectile_from_rotation` 支持 arrow / spectral_arrow

扩展现有 host call `spawn_projectile_from_rotation`（不新增 import id），让模组可以
用完整 `ItemStack` 弹药物品生成箭：

- 支持 `minecraft:arrow`、`minecraft:spectral_arrow`；复用
  `Game::arrow_from_ammo`（`crossbow.rs` 中仅把既有辅助函数可见性放宽到
  `pub(in crate::game)`），保留 owner/已知运动继承与 eye−0.1 出生点。
- 普通箭、光灵箭（glowing 200）、药水箭（item `potion_contents` 的 custom effects）
  的射弹效果、pickup 规则与 `can_break` 由弹药 stack 决定；只有玩家 owner 可拾取，
  mob owner 默认不可 pickup。`base_damage=2.0`、`critical=false`、`pierce=0`；
  `power` 直接作为 shoot speed（不额外乘 3）。
- 现有 non-arrow 投射物（含自定义 splash/lingering potion）路径保持不变；本次不新增
  arrow typed spawn 参数（仍通过 `spawn_projectile_from_rotation` 的 stack/power）。
- `abi/nclr-wire-contract.json` 仅刷新 `host/projectiles.rs` source hash，
  generated-host hash/imports/exports 均不变（仍 2077 imports/1028 exports）。
- 测试：`native_projectile_launch_tests` **5 passed / 0 failed**（95.18s，单 job），
  其中新增 3 项覆盖普通 arrow、spectral/tipped arrow、mob owner 自定义 splash potion
  contents；既有 owner/guest listener 2 项继续通过。`cargo check -p horizon-mod-api`、
  `cargo check -p horizon-client --lib`、`cargo check -p horizon-client --tests` 通过。

## Issue #56 追加：wasm 自定义 mob Goal（第一版核心子集）

新增 append-only host import **2077** `Registrar::attach_wasm_goal` 和 export hook
**299241672** `Hooks::wasm_mob_goal`；提供 guest `WasmGoal` / `WasmGoalCx` /
`WasmGoalAnswer` / `WasmGoalWrite`、生命周期 `CanUse/CanContinue/Start/Stop/Tick`、
按 `(kind, instance)` 保存的每实例 guest 状态，以及经现有 `GoalContext` 在回调后
按序应用的排队写动作。`horizon-client` 的 `WasmMobGoal` 实现 native
`mod_api::Goal`，在 Mob 构造时挂入现有 `ModGoal` / `GoalSelector`；旧 native Goal
和 EntityPart 路径不变，仅 wasm 模组可注册。

合并后的 wire contract：**2078 imports / 1029 exports**（在 2077 imports 与 1024
pre-launch export 基础上分别追加 2077 `attach_wasm_goal`、299241672
`wasm_mob_goal`）；旧编号不变，generated_host_sha256 已按最终合并树重新生成。
详见 `docs/wasm-mob-goals.md`。

外部 macOS 验证（独立 prepared engine，含同一 WIP + fix 补丁）：
`cargo check -p horizon-mod-vocab -p horizon-mod-api -p horizon-client --lib` 通过；
vocab `wasm_goal` **3 passed**；api `wasm_goal` **1 passed**；
`horizon-mod-wasm --lib` **152 passed / 0 failed / 13 ignored**。修复包含 wasm
host-boundary 生成器的过度替换（`WasmMobGoalEvent`/`WasmGoalAnswer` 不应被改成
`crate::Wasm*`）、旧 `CaptureRegistrar` 测试桩、`HandRender` 测试初始化字段、
`EmptyHost` 的 Host area supertraits，以及真正执行生命周期/状态保持的测试。
本地合并后 `cargo check -p horizon-mod-api --lib` 与 `cargo check -p horizon-client
--lib` 均通过，FROZEN_IMPORTS 2078、media ABI 通过。

已知限制（第一版）：仅服务端；无 wasm EntityPart/BehaviorRegistrar；每实例状态不持久化、
无显式 Drop；`delta_movement()` 只反映当前回调此前排队的 set/add；random stream 与
target goal 完整语义未实现；真实 client Game-level mob AI 行为测试仍待资源环境验证。

## 旧 NCLR 69ab572 numeric-ID 模组兼容（2026-12-18）

87f37a 的按名调用与 CALLS 协议、以及重建后的新 core hash std，使旧 NCLR 69ab572 SDK
编译的社区模组几乎全部被拒（Twilight Forest、AppleSkin、JEI、Chain 等）。现已新增
`legacy_nclr.json`（layout `1390890841654478048`，从旧 NCLR 生成代码导出的 numeric
import/export 映射）与历史 macOS std `3e961c6b…`，并允许两份精确历史 std
（`123d39c4…`、`3e961c6b…`）服务旧 numeric layout；当前 layout 与新 std 的严格检查
不变。四个真实 registry 包均通过链接/API/初始化；本机
`horizon-mod-wasm --lib` 156 passed / 0 failed / 7 ignored，`check-mod-compat.py`
3/3。详见 `docs/nclr-runtime-regression-plan.md` 的 E 节。

与此同时，iOS 构建在 `port/horizon-ios/Cargo.toml` 恢复启用 `horizon-extras`，
恢复标题页 `RUST EDITION` 与 Horizon Settings/Mods 页入口。新增
`scripts/check-ios-features.py` 和 CI 前置步骤，防止以后构建再次漏掉该 feature 或
历史 std 候选；CI 负向 probe 的期望文案也已随错误信息更新。

## 旧 numeric profile 的验收修正（2026-12-19）

E 节把 `legacy_nclr.json`（来自 `nclrf-ref-0021`）当成所有旧 NCLR 模组的唯一
139 layout profile。实际用户安装的 Twilight horizon.1 与 Netease Flow 0.1.8 来自
`nclr-media-engine-1214` 的另一份旧 SDK，numeric ID 不同（`item_key` 等），
注册时 host 回错类型 → guest panic / `Decode(Tag(15))` / `Mod parts refused` →
闪退。现改为：

- layout 不再单独选择 numeric profile；只有 `legacy_packages.json` 中精确
  `mod.wasm` SHA-512 的包才进入对应 profile，未列出的旧 numeric 包 fail-closed。
- `NclrMedia` profile 来自真实 `nclr-media-engine-1214` 生成代码（1390 import /
  843 export，owner 名称已规范化到当前 boundary），覆盖 Twilight horizon.1/2 与
  Netease Flow 0.1.8；此前 `legacy_nclr.json` 已删除。`Frozen69ab`（7170）覆盖
  Keystrokes 3.0.1、AppleSkin 0.3.1、JEI 0.8.2、Chain 0.3.2。
- `legacy_abi1::adapt_host_call` 为旧 media `add_dimension` 投影 49 字段
  `DimensionSettings` → 当前旧 layout 解码器使用的 50 字段 `DimensionSettingsV1`。
- `nclr-wasm-verify` 现在还会执行 `Hooks::register` / `install_parts` 并检查
  `stopped_modules()`；CI `P1` 与 `check-mod-compat.py` 新增 5 个真实旧包 fixture
  （Twilight horizon.1/2、Netease 0.1.8、AppleSkin 0.3.1、Keystrokes 3.0.1，
  共 8 个全部要求 registration pass）。此前只测 load/init，正是漏掉注册 panic 的
  原因。详见 `docs/nclr-runtime-regression-plan.md` F 节。

## Issue #64：iOS 启动静默退出的诊断（2026-12-20）

V2.0.1 的 `engine.log` 停在 `Error while loading narrator: Unsupported platform ios`
之后，`nclr-startup.log` 没有 `FATAL signal`。没有崩溃处理器记录通常意味着进程被系统
以 SIGKILL 结束：Jetsam（内存）或主线程 watchdog；两者要靠 `.ips` 区分。在此之前
两个日志都看不到 narrator 之后发生了什么，也看不到内存和主线程状态。

现在：

- 启动器（`ios/main_l1.m`）在调用引擎期间每 250 ms（15 秒后每秒，60 秒结束）向
  `nclr-startup.log` 写 `launch probe:`：`phys_footprint`、`resident`、
  `os_proc_available_memory()`、`footprint + available` 的 `limit`，以及主线程心跳
  的 `main_stall`；并记录 UIKit 的 `memory warning` 和启动基线。
- 引擎启动路径在 `entry.rs`、`game.rs`、`resource_loader.rs`、`loading_screen.rs`、
  `startup_menu.rs`、`port/horizon-ios`、`port/winit` 写入 `Horizon: startup:` /
  `winit: iOS` 阶段行；winit 的 `MemoryWarning` 会写日志并调用
  `horizon_threads::release_everywhere()`（iOS 上是 `malloc_zone_pressure_relief`）。
- 这些引擎改动在单独的 `patches/nclr-ios-launch-diagnostics.patch` 中，
  `scripts/prepare-horizon.sh` 在引擎与协议补丁之后应用它；`build-launcher.sh` 的
  清单也记录该补丁的哈希。

读法与仍需用户提供的 `.ips` 见 `docs/ios-launch-diagnostics.md`。在没有新日志和
`.ips` 之前，不能把这次退出断定为 Jetsam 或 watchdog。
