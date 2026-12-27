# NCLR 26.3 与 26.4.1 单核心开发与双引擎回归

## 单核心模式

`NCLR_SINGLE_CORE=1` 选择单核心启动器。该模式只接受用本目录 `prepare.py` 准备的现代宿主静态库。工具链通过 `HORIZON_DIR` 和 `CARGO_TARGET_DIR` 查找该工作副本和产物。不要设置 `NCLR_264_STATIC_LIB`。现有 `scripts/build-launcher.sh` 继承该环境变量，未指定模式时保留原路径。现有双引擎工作流仍用于回归。

单核心链接检查要求 51 个服务入口和 7 个版本包入口。游戏版本选择只改变目录、设置和协议。无绑定实例首次点击启动会进入版本管理，可从官网选择或使用已安装的版本包。单核心模式要求通过签名目录校验的 v12 至 v14 包，保留 v12、v13 的历史缓存文件名。动态规则包不包含原生宿主或游戏资源。两版候选包尚未正式签名发布。

组装资源时读取玩家 JAR 的 `version.json`，核对版本、数据版本和协议。26.3 对应 5023 和 777，26.4.1 对应 5141 和 779。渲染器按当前会话的数据版本检查资源。切换后模组兼容提示按目标实例判断游戏版本。

无需构建 IPA 的检查包括 `bash horizon-26.4.1/test-engine-link.sh`、`python3 horizon-26.4.1/test-pack-runner.py` 和 `python3 horizon-26.4.1/test-switch.py`。最后一项中的 Foundation 和 Swift 测试需要 macOS。准备好的现代工作副本可运行 `cargo test -p hzr-fetch --lib resource_identity_matches_client_jar` 检查模拟 JAR。上述检查无法证明 iOS 可执行文件已成功链接或真实游戏世界可以正常加载。

## 双引擎回归模式

启动器保留 26.3 静态库作为默认引擎。可选的 26.4.1 Framework 在构建阶段随 IPA 打包、签名，启动时检查 51 个 C 入口和引擎自报版本。在游戏标题页返回启动器后，等待当前引擎暂停，再选择另一引擎。每个引擎只保留一个暂停会话。恢复前检查实例标识、模组、账号和启动设置。若这些内容已改变，需要选回原实例或完全退出再打开。切换过程中两个引擎可能同时占用内存，仍需真机验证。

## 实例与共享

沿用 main 的 093f1dd 实例目录和共享策略。26.3 使用 Documents/version/<实例 ID>，26.4.1 使用 Documents/NCLR-26.4.1/version/<实例 ID>。同名实例相互独立。每个引擎有自己的 nclr-launcher.json。旧格式首次导入时保留原存档路径，默认原生实例通过相对链接访问旧 saves。升级测试前请备份。

模组和启用列表按实例保存。资源包和键位默认在同一引擎内共享，游戏设置默认独立。编辑实例可分别调整三个选项。当前双引擎包只支持原生实例，保留已有 Fabric 实例记录，未接入 main 的 Java 转换服务。

回归测试运行 python3 horizon-26.4.1/test-switch.py，需要 macOS 和 clang。测试使用模拟动态库和真实启动器目录方法。真机还需分别创建同名存档、安装不同模组、返回启动器后往返切换，检查资源、按键、内存及下载归属。

website/download/engines/ 下两个 JSON 供网站维护者按原始字节部署到 https://nclauncher.top/download/engines/ 。文件已按 SHA-256 固定，必须禁用自动重排和换行转换。它们仅包含对应版本的 Mojang 元数据地址、摘要、协议号与模组 ABI。选择器可下载校验该配置，也可走内置的 Mojang 清单路径。游戏资源仍由原资源准备链下载。未实现运行从网站下载的原生二进制。只装过旧单引擎包的用户必须先安装一次双引擎版。

## 官网版本包 v2（源码阶段）

v2 增加随包下发的游戏规则和客户端联机映射。使用一次包含 v2 支持的 IPA 后，已有能力范围内的规则和编号调整可以仅更新官网包。旧版 IPA 不能加载 v2，现有 v1 包和普通实例仍使用原启动入口。没有发布新游戏版本或官网文件。

将 runtime-v2.example.json 作为 assets/nclr_runtime/runtime-v2.json 放入已有 WASM 模块，确保 horizon-mod.toml 以 nclr_runtime 为模组 ID 或在顶层 namespaces 列表声明该命名空间。不要在两处重复声明。保留原有 WASM 校验、资源权限和模组 ABI 1。普通玩家模组不提供全局版本配置。签名发布工具使用 Python 3.11+，可通过 PYTHON 指定解释器。它会按归档内容自动选择 v1 或 v2。检查现有文件时可使用以下命令。

    python3 horizon-26.4.1/test-version-packs.py
    python3 horizon-26.4.1/test-runtime-patches.py
    node horizon-26.4.1/version-packs.mjs --self-test

规则文件最大 256 KiB。schema 为 2，core_protocol 为 779。字段省略时保留核心原行为，示例不改变原协议编号。版本包与账号、模组、启动参数一起参与恢复检查。修改包内容会产生新摘要，下载后创建独立实例。不同规则的包不能在同一个已初始化的 26.4.1 会话内互换，须重启应用。

| 字段 | 作用 |
| --- | --- |
| hive_capacity、berry_pricks | 蜂巢上限和甜浆果丛伤害开关 |
| peaceful_regeneration、heal_ticks、food_ticks、heal_amount | 和平难度自然恢复开关、生命和食物恢复间隔、治疗量。保留世界规则和治疗回调 |
| climb_horizontal、climb_descent、climb_ascent、climb_collision | 攀爬时水平限速、下降限速、上升速度和碰撞攀爬 |
| villager_food、villager_pickup | 按带命名空间的物品 ID 配置食物点数及拾取意愿 |
| weapon_bonus、strength_factor、weakness_penalty | 仅在旧版战斗规则下使用的武器、力量和虚弱系数 |

每条 protocols 记录指定 wire，可选 label、chat_limit、local_chunk_center、allow_transfer。聊天上限只能收紧，不能打开旧版不支持的转服。旧协议 4 至 763 中已有的 38 个适配器支持 incoming 和 outgoing，格式为包名与目标编号的二元数组。所有调整同时生效，禁止重复、占用未让出的编号或使用未知包名。764 至 778 支持 incoming_swaps 和 outgoing_swaps，按对应线上协议的原始编号成对交换，每个编号只能出现一次。以上仅用于游戏阶段。play-ids.json 来自固定上游的 adapter/v*.rs 与 ids.rs，发布前检查使用这份快照，运行时再按实际核心校验。

新增协议号只允许 780 至 65535，必须提供 label 和 same_layout_as 等于 779。只有确认登录、配置、注册表、数据字段及存档语义都兼容时才可声明。该声明使客户端可选择并使用新协议号握手，允许交换游戏阶段已有包编号。工具无法验证远端实际报文是否兼容。新报文结构、新原生接口和渲染能力仍需单独移植。协议映射不修改 26.3 核心或服务端可接受版本。

离线检查只验证文件格式和源码契约。发布前仍需实际测试原生和 v1、v2 实例，检查旧模组初始化、存档读写、断线重连、跨版本进服、返回启动器和重新打开应用。

## 官网版本包 v1（开发中）

在 26.4.1 的实例管理中选择“新增”再选择“从 NCLR 官网下载版本包”。仅导出 nclr_run_version_pack_v1 的核心提供此入口。原生实例仍使用原有启动入口。版本包通过独立参数加入 Horizon 的 WASM 和内容加载流程，包内模组必须成功载入。拒绝加载或初始化失败时禁止进入游戏。此功能尚未通过设备验证。

v1 使用现有 26.4.1 资源、协议 779、存档格式和模组 ABI 1。版本包是包含行为和内容的 .hmod。版本标签仅用于展示，不能更改协议号、原生渲染或存档格式。新版本需要将变化逐项实现为模块，并验证行为、存档和旧模组后才能发布。

官网目录为 https://nclauncher.top/download/engines/v1/ 。发布工具读取已有的 .nclr 和离线 Ed25519 PEM，检查与 Info-launcher.plist 的注册表公钥匹配，仅在本地生成文件。私钥不要放入仓库或站点目录。

    node horizon-26.4.1/version-packs.mjs --self-test
    node horizon-26.4.1/version-packs.mjs 1 /secure/release.pem /staging/v1 26.4.1-test /artifacts/runtime.nclr

每次发布递增 revision，传入完整版本列表，每个版本由标签和包路径两个参数组成。先部署按 SHA-256 命名的 .hmod，最后部署 catalog.json。目录载荷按原始字节添加专用签名前缀，签名和载荷采用标准 Base64。客户端限制目录 128 KiB、64 个版本，每包最多 64 MiB。旧包保留在 Application Support 内，启动时重新验证已保存的签名、摘要和实例绑定。下载新摘要会创建独立实例，同一摘要选回已有实例。已加载的核心仍有单会话限制。切换同一核心的不同模块可能需要重开应用。

## 本地复现

使用本开发分支和独立的干净 Horizon 工作树。脚本只修改 Horizon 工作树。脚本使用 Python 3.10 或更新版本和 Git。

- NativeCraftLauncherRust/NCLR 使用 upstream/horizon-26.4.1 分支
- horizon-rust/horizon 固定 5204d24083fcde627ab5237ad89341a53ce6b62a，源码声明 26.4.1，协议 779，DataVersion 5141

从本包所在目录执行，替换下面的绝对路径。

```sh
N=/path/to/NCLR
H=/path/to/horizon-264
python3 "$N/horizon-26.4.1/prepare.py" "$N" "$H"
cd "$H"
cargo build --locked -p horizon-mod-wasm --features release-verifier --bin nclr-wasm-verify
python3 "$N/scripts/check-mod-compat.py" --verifier "$H/target/debug/nclr-wasm-verify" --std "$N/ios/wasm-std"
cargo check --locked -p horizon-protocol
cargo check --locked -p horizon-client -p horizon-ios
```

Windows 下验证程序带 .exe 后缀。原版 prepare-horizon.sh 仅用于另一个 26.3 工作树，不能对 26.4.1 目录重复执行。在 Mac 上分别构建两份 arm64 静态库。保持 HORIZON_DIR 和 CARGO_TARGET_DIR 指向 26.3 的标准构建，给修改后的 ios/build.sh 额外设置 NCLR_264_STATIC_LIB 为 26.4.1 的 libhorizon_ios.a 绝对路径。未设置时仍为单引擎构建。需要检查 Framework 链接的宿主符号、两套 winit 的 Objective-C 类名冲突、嵌套签名、冷启动和切回行为。

## 验证结果与边界

- 原 95 个冲突文件已完成文本合并，Git 未合并项为零。已改接移动后的手柄光标。两个补丁在对应原始文件上做过应用检查，Horizon 补丁回放后比对了修改文件。已从开发分支对干净的 Horizon 工作树运行 prepare.py，完成补丁应用、移植目录复制与 ABI 核验。
- 重新生成宿主接口并核查了 1860 个 ABI 输入文件。2101 个旧宿主调用均在原编号，新增 201 个。1032 个旧回调名称均存在，新增 62 个。1026 个旧数字回调与当前按名称计算的编号不同，旧版依赖按 SDK 分派和名称映射。不能据此认定每个参数、返回值和运行行为都等价。
- Windows GNU 上构建了 release-verifier 功能的调试版验证器。使用同一份程序按独立进程并行运行了仓库九个样例和 SDK 身份变体。10 项均通过链接、初始化和注册，见 validation.zip。验证器使用 Pulley，维度注册使用测试专用宽松校验器。未运行存档加载、实际回调、联机和渲染验收。
- 对旧 87f37a SDK，缺少调用使用清单时允许未使用的差异留在注册表里，对没有适配的变更调用仍保留运行时拦截。这些调用一旦触发可能停用对应模组。旧界面槽位图标、装备扩展、容器朝向和自定义渲染还需游戏内核对。
- overlay-review.zip 保留另外 64 个增量补丁首次尝试的日志及 69 个历史拒绝文件，部分已手工改写，不能重复直接应用。这些记录与原来的 95 个文件不是同一份清单。仍需逐项核对跨版本协议、渲染、资源链、触控、性能及语言文件，不能认定所有补丁语义已迁移。
- Windows GNU 环境下 horizon-protocol、nclrf-engine-api、horizon-client 与 horizon-ios 的宿主平台 cargo check 已通过。客户端仍有警告。启动器通过 scripts/check-launcher-source.sh 和 check-launcher.py。尚未完成 iOS 目标编译。构建脚本只通过 shell 语法检查，设备安装、签名、官网下载和切换尚未实测。

## 需重点回归的功能

手柄图标和菜单输入、地图装饰、物品自定义展示上下文、模组合成结果、方块放置角度、动态纹理与阴影缓存均需要游戏内验证。暮色森林奖杯已接回方块实体绘制路径。生物 AI 在 part_goals.rs 直接调用 dispatch_wasm_mob_goal。手持地图仍需实测。请勿把注册验证作为完整游戏兼容性结论。

## 26.4.1 移动端模组加载

prepare.py 在复制旧版端口后应用 ios-runtime.patch 并放入 mobile_mods.rs，26.3 的 port 目录保持原样。26.4.1 先解析依赖、构建模组清单，再初始化和发布 Wasm 回调。初始化失败时排除被拒模组并重新解析，无法继续时返回启动错误码 4。报告写入游戏目录的 nclr-wasm-refusals.txt。Windows 检查不覆盖 iOS 条件编译代码、Apple 链接及设备运行。
## 第三阶段版本包 ABI 3

在声明 nclr_runtime 命名空间的官方 hmod 中放入 assets/nclr_runtime/runtime-v3.json，使用 version-packs.mjs 生成签名目录。v1、v2 包沿用原路径。单份配置最多 256 KiB。runtime-v3.example.json 的 800 是虚构协议号，仅演示格式，不能作为真实版本发布。

- 对 764 至 778 或显式声明沿用 779 的新协议，incoming_fields 在还原报文 ID 后执行，outgoing_fields 在换成目标 ID 前执行。每条规则按基础报文 ID 匹配，最多顺序执行 32 步。copy 复制 1 至 65536 字节，expect_u8 读取并核对一个字节，emit_u8 和 emit_varint 写常量，varint_to_i32 和 i32_to_varint 的参数填 0。剩余内容原样传递。字段不足或标记错误会中止转换。登录、加密、分帧和原生 779 保持宿主实现。
- registry_aliases 在客户端配置阶段由共享纯逻辑验证完整 ID 并按注册表名映射条目标识符。保持数字顺序与条目数据，格式错误或映射后重名会拒绝连接。注册表资源解码和完整注册表构造仍由宿主执行，不会自动改写嵌套 NBT 引用。
- worldgen 按资源集合和完整 ID 提供 JSON 对象。允许集合见 inspect-pack.py 的 BUNDLES。只替换已有 minecraft 条目，新增使用 nclr_runtime 命名空间，禁止新增生物群系。缺失的可选集合不会创建。世界数据包最后应用。发布检查验证外层结构，各资源的游戏语义由宿主加载时解析。更改只作用于后续生成，不重写已有区块。
- render.matrix 对游戏内雾色 RGB 做三行矩阵变换并限制结果到 0 至 1，保留透明度。distance、sky、cloud 分别调整视距雾、天空与云雾距离，范围 0.25 至 2。关闭距离雾时不调整距离。原有模组回调最后运行。
- 版本包沿用内容哈希绑定的独立实例。首次使用 v3 需要支持该 ABI 的 IPA。新的底层编解码器、生成算法、原生着色器和新增宿主 API 仍需要升级核心。测试须覆盖旧包、独立存档、返回启动器切换、真实服务器和模组渲染。

## 第四阶段版本包 ABI 4

官方 hmod 使用 assets/nclr_runtime/runtime-v4.json。沿用原签名目录和按哈希隔离的实例，v1 至 v3 仍使用各自的文件名。runtime-v4.example.json 仅提供格式样例，协议 800 为虚构编号。首次使用需支持 ABI 4 的宿主。

- lightmap 在默认 16×16 光照贴图上传前逐通道执行。自定义光照着色器、有效的资源包调色板和全亮模式优先。每步为操作名与参数组成的数组。constant 压入绝对值不超过 4 的常量，其余操作参数为 0。channel、red、green、blue、u、v 分别读取当前通道、原始 RGB 和归一化纹理坐标。add、sub、mul、min、max 消耗两个输入，sqrt、square、invert 分别开平方、平方和取 1 减去输入。最多 32 步，栈深 8，结束时保留一个结果。中间值限制在正负 64，输出限制到 0 至 1，透明度不变。
- density 按噪声设置 ID 包装已有 final_density，最多 32 组，每组按顺序叠加 1 至 12 个 add、mul、min 或 max 节点。右操作数可用绝对值不超过 64 的常量或密度函数 ID。可配合 worldgen.densities 引入函数。不存在的设置跳过，引用由宿主世界生成器解析。存档数据包仍最后应用。新地形可能与老区块交界不连续。
- incoming_fields 与 outgoing_fields 增加 varlong_to_i64、i64_to_varlong、zigzag_decode、zigzag_encode，参数为 0。ZigZag 在两种 32 位 VarInt 表示间转换。bytes_varint_to_u16 和 bytes_u16_to_varint 在 VarInt 与大端无符号短整数长度前缀间转换，参数为 1 至 65535 字节的上限，负长度、超限和截断均拒绝。沿用 v3 的协议范围与报文 ID 顺序。
- 规则无循环，不下载原生可执行库。GPU 管线、新的密度节点种类、网络分帧和登录流程仍由宿主提供。发布前须在设备上验证资源包优先级、相同种子的区块生成与高度查询、双向报文、旧模组回调及实例切换。

## 第五阶段版本包 ABI 5

官方 hmod 中使用 assets/nclr_runtime/runtime-v5.json。v1 至 v4 的文件名和能力检查保持不变。示例 runtime-v5.example.json 的协议 800 仅为格式测试，不能直接用于实际服务器。

- gpu_post 依次声明最多 8 个 exposure、contrast、saturation 或 gamma 步骤，每步参数在 0.125 到 3 之间。宿主用固定 WGSL 模板生成片元处理，逐步限制 RGB 到 0 至 1，保留透明度。仅作用于现有世界 FXAA 与锐化输出，不强制启用抗锯齿。直出、普通复制与资源包专用 FXAA 不经过此处理。版本包不能提供任意着色器或 GPU 指令。
- noise_layers 以噪声设置 ID 分组，最多 16 组，每组 1 至 8 层。每层按顺序填写合并方式、噪声 ID、水平缩放、垂直缩放和增益。水平范围 0.0001 至 16，垂直允许 0 至 16，增益为正负 4 以内。add、min、max 把当前最终密度与缩放后的噪声合并，ridge 加入增益乘以一减去噪声绝对值的结果。使用宿主种子与噪声注册表。先应用各层，再执行 v4 density 规则，最后由世界数据包覆盖设置。引用缺失仍需通过实际世界加载排查。
- protocols 中可选 framing 仅供明确声明 same_layout_as 为 779 的新增协议。u24be 或 u24le 用三字节大端或小端无符号数表示帧内容长度，不计长度字段。从连接选定协议开始生效，要求对端使用相同格式。仍限制在 1 至 2097151 字节。默认沿用 VarInt21。压缩、加密和本地内存连接保持原处理。
- 首次使用需支持 ABI 5 的 IPA。沿用签名目录、内容哈希和实例隔离。实际发布前需要验证 GPU 管线创建时序、资源包与旧模组叠加、固定种子生成、切换实例、网络分片和压缩加密连接。

## 第六阶段版本包 ABI 6

官方包入口为 assets/nclr_runtime/runtime-v6.json。runtime-v6.example.json 的协议号 800 仅为测试示例。首次使用需支持 ABI 6 的宿主。沿用签名目录和内容哈希隔离，v1 至 v5 文件名和能力声明不变。

- gpu_kernel 是按行排列的九个权重。单项绝对值不超过 4，绝对值之和大于 0 且不超过 8。宿主根据权重生成 3×3 WGSL 卷积，只采样非零邻点。中心使用原复制或 FXAA 结果，保留透明度，颜色限制在 0 到 1。FXAA 路径随后执行 v5 的调色。只在世界后处理的复制和 FXAA 入口生效，不强制开启后处理，不加载外部原生库。
- warped_noise 以噪声设置 ID 分组，最多八组。参数依次为主噪声、X 和 Z 位移噪声 ID、初始频率、位移强度、增益、频带数、衰减。频率范围 0.001 到 2，位移 0 到 64，增益正负 2 以内，频带数 1 到 4，衰减 0 到 1。每层使用半频水平噪声偏移主噪声采样坐标，累加后频率翻倍，增益乘以衰减。沿用宿主种子，先于 v5 的 noise_layers 和 v4 的 density 执行。存档数据包保留最终覆盖权。地形变更需在独立测试世界检查区块衔接。
- protocols 的 compression 为两项数组。首项 zlib 或 deflate，后者使用无 zlib 包装的 DEFLATE 流，需要对端明确支持。第二项是发送压缩级别 1 到 9。仅允许 same_layout_as 为 779 的新协议。服务端协商启用压缩后才生效，原有阈值、帧长度和解压大小限制不变。本地内存传输不压缩。未指定时沿用 zlib 级别 2。
- 发布前需实测 GPU 管线创建、资源包与模组叠加、固定种子生成、压缩模式切换、真实联机和返回启动器后的版本隔离。离线包检查不执行 Rust、着色器或模组。

## 第七阶段版本包 ABI 7

官方 hmod 入口为 assets/nclr_runtime/runtime-v7.json。runtime-v7.example.json 使用虚构协议 800，仅用于格式检查。首次使用需要 ABI 7 宿主。签名、实例哈希与旧模组接口沿用原方案。

- gpu_sampler 依次指定放大过滤、缩小过滤和 UV 寻址。过滤为 nearest 或 linear，寻址为 clamp、mirror 或 repeat。默认 linear、linear、clamp。在创建世界后处理共用的 wgpu 采样器时应用，会影响使用该采样器的缩放、抗锯齿及资源包后处理。版本包没有 Metal 设备指针或原生驱动加载权限。
- octave_samplers 只接受本包 worldgen.noises 声明的 nclr_runtime 噪声，最多 32 组。依次指定两组 Perlin 采样的共同频率倍率（0.125 至 4）、第二组相对频率（0.5 至 2）和无符号 32 位种子偏移标识（0 保留原名称）。振幅和归一化仍由 NormalNoise 处理。存档数据包替换噪声定义后不再套用原参数。基础噪声 JSON 使用 26.4.1 的 base_octave、octave_count、amplitude_modifiers。
- run_codec 只供新协议别名使用，与 compression 互斥。首项是 3 至 16 的最短重复长度，第二项按顺序列出最多四个 delta 或 xor 步骤，步长 1 至 64。各步从尾部向前，将当前字节与前方相隔指定步长的字节做模 256 减法或异或，开头不足步长的部分不变。接收端逆序、从头向尾还原。
- 必须由服务端协商开启压缩并实现同一规则。保留原长度字段和阈值。达到阈值后，模式字节 0 后紧跟原始报文，模式 1 后跟编码块。块头低七位加一是长度，高位置位时后跟单个重复字节，否则跟随等长字面量。压缩无收益时发送模式 0。无跨包字典。解码检查截断、非法长度及膨胀上限。原服务器继续使用原有压缩。
- 版本包选择和组合宿主支持的操作。新增 GPU 调用、不同的噪声内核或完全不同的压缩原语仍需升级宿主。发布前需运行 Rust 边界测试，检查 GPU 创建时序、不同种子、旧存档、模组、联机互通和实例切换。

## 第八阶段版本包 ABI 8

官方包使用 assets/nclr_runtime/runtime-v8.json。runtime-v8.example.json 展示像素混合和地形细节叠加。首次使用需要支持 v8 的 IPA。继续使用原签名目录、旧版包路径及内容哈希绑定的独立实例。

- metal_surface 第一项为 auto、fifo 或 mailbox，第二项为 1 至 3 的期望最大排队帧数。iOS 通过 wgpu 配置 Metal 表面。已有呈现模式优先，设备不支持的模式回退到宿主选择。帧数为请求值，设备不保证严格遵循。原生驱动、设备指针和命令提交仍由宿主管理。
- pixel_program 在世界复制、FXAA 和锐化的输出上执行。input 读取该阶段 RGB，tap 以两个负 4 至正 4 的整数为偏移，采样原世界纹理。宿主从固定模板生成 WGSL，保留透明度。未启用相应后处理路径时不会额外开启。资源包专用 FXAA 保留原路径。
- terrain_programs 按噪声设置 ID 提供最多八组计算步骤。input 读取 v4 至 v6 处理后的最终密度。noise 引用同包 worldgen.noises 下的 nclr_runtime 噪声，按宿主种子采样。计算步骤转成宿主密度图，存档数据包仍最后应用。不会重新生成已保存的区块。
- 两种计算均使用后缀表达式，每步为操作名和参数。constant 压入绝对值不超过 4 的常量。abs、negate、square 处理栈顶值，add、mul、min、max 合并两个值。除 constant、tap 和 noise 外参数均为整数 0。必须恰好读取一次 input，最终只剩一个值。每组最多 24 步，栈深 8，最多 6 次额外采样，无循环或外部调用。
- 发布前需真机检查版本包激活和首个渲染表面的先后顺序、后台恢复、设备回退、着色器创建、固定种子区块生成、旧模组和切换隔离。离线检查只覆盖格式、源码及接口。

## 第九阶段版本包 ABI 9

官方包入口为 assets/nclr_runtime/runtime-v9.json。runtime-v9.example.json 演示所有新增选项，并非性能推荐。旧包沿用原先的名称和能力检查。首次使用需要 ABI 9 宿主。

- metal_device 的三个字符串分别控制 iOS 适配器功耗偏好、Metal 设备内存提示和主帧提交方式。performance 与 low_power 分别请求高性能与低功耗适配器。default 保留原分配策略，compact 请求 wgpu 的 MemoryUsage 提示。设备可能忽略偏好。只有配置生效后新建的设备会读取这些选项。
- batch 合并上传与渲染提交。uploads_first 在有区块复制命令时，先在同一队列提交复制，再提交绘制。最终提交序号仍用于跟踪完成状态。后台提交线程、设备丢失回调、能力检查和恢复流程由宿主管理。
- post_commands 可指定 copy、fxaa、sharpen 三条现有世界后处理路径。每条先绑定 pipeline 和 texture 各一次，顺序可选，参数均为 0。最后使用 draw 和参数 0 绘制整屏，或使用 rows、columns 和 2 至 8 的整数，通过裁剪矩形分区绘制。多级纹理回退到整屏。未配置的路径以及资源包专用 FXAA 保留原绘制。分区会产生额外绘制调用，不保证提速。
- 指令只访问当前渲染通道中宿主提供的资源，不能传入设备指针、加载原生库或直接执行机器码。签名目录、实例隔离和旧模组接口沿用原方案。实测应包括设备初始化与包激活先后、前后台恢复、旧模组、截图回读、不同分辨率的接缝和版本切换。

## 第十阶段版本包 ABI 10

官方包入口为 assets/nclr_runtime/runtime-v10.json。runtime-v10.example.json 演示设备恢复和按渲染目标尺寸选择指令。首次使用需要支持 ABI 10 的 IPA。

- metal_recovery 包含重试间隔数组和恢复动作。允许 1 至 4 个非递减毫秒数，每项 100 至 1500，总和不超过 3250。加载画面、进入世界和游戏运行中重建设备时读取。未声明则使用上游延迟。保留宿主的连续丢失保护、分屏限制、安全启动标记、纹理清理和网格重建。
- rebind 在新设备上继续使用版本包配置。host 在本次引擎会话剩余时间内跳过版本包的设备偏好、呈现设置、后处理采样器、着色器扩展、光照贴图变换及绘制指令。雾色、地形、网络、模组和存档绑定不随回退切换。
- draw_rules 按 copy、fxaa 或 sharpen 分组，每组 1 至 8 条。每条依次给出最小宽度、最小高度、管线名称、绘制方式和参数。尺寸为 1 至 16384 的整数，按顺序选择第一条同时满足两个下限的规则。无法命中的规则会被拒绝。管线可选 current、copy、fxaa、sharpen。draw 的参数为 0，rows 和 columns 的参数为 2 至 8。无匹配时使用 v9 指令或原绘制逻辑。专用资源包管线不参与。
- 资源名在每次绘制时解析到当前渲染器的管线，原生句柄不跨设备缓存。包内逻辑沿用 WASM 和受限绘制指令，不能下载执行原生机器码或替换系统 Metal 驱动。修改恢复策略无需改写世界数据。发布前需验证真实设备丢失、资源重建、两种回退动作、返回启动器后切换实例以及旧模组回调。

## 第十一阶段版本包 ABI 11

保留原 hmod 的 mod.wasm、清单和 nclr_runtime 命名空间。另放入 assets/nclr_runtime/runtime-v11.json 与 assets/nclr_runtime/logic.wasm。参考 runtime-v11.example.json 和 logic.example.wat。WAT 是源码示例，不能直接改名为 WASM 使用。目录签名和哈希覆盖整个包。首次使用需支持 ABI 11 的宿主。

logic_hooks 列出 1 至 6 个不重复的导出名。每个导出接收五个 f64 并返回一个 f64。第一参数是宿主现有规则算出的基础值，之后四项如下。所有返回值下限为零。

| 导出 | 四个附加参数，按顺序 | 上限 |
| --- | --- | --- |
| heal | 当前生命、生命上限、食物值、玩家刻数 | 20 |
| exhaustion | 食物值、饱和度、生命、玩家刻数 | 40 |
| saturation | 当前饱和度、和平模式上限、食物值、玩家刻数 | 20 |
| climb | 俯仰角、垂直速度、前进输入、潜行标志 | 2 |
| attack | 武器加成、力量放大等级、虚弱放大等级、0，缺失效果为 -1 | 1024 |
| food_points | 村民食物原始分值、0、0、0，仅对正基础分调用，结果取整 | 64 |

和平模式恢复和攀爬调整先于原有模组回调。attack 仅用于旧版战斗计算。未声明的入口直接使用原值。独立模块不能读写玩家存档或访问网络，不能声明导入、内存、表、全局变量或启动函数。最多 64 KiB 和 64 个函数。iOS 复用现有 Pulley 配置，独立 Store 每次调用重新分配 20000 单位 fuel。运行时陷阱、超预算或越界结果停用当前会话中的对应入口，返回原值。格式或签名错误阻止该包启动。版本模块与模组初始化全部成功后才发布规则。

发布工具离线检查模块结构和导出签名。指令有效性由客户端 Wasmtime 在加载时验证。真机验证应覆盖低血量恢复、旧模组取消治疗、攀爬预测、旧战斗、超预算回退、切换包与实例隔离。

## 第十二阶段 · 官网更新与恢复

在 26.4.1 的新增实例菜单中选择官网下载或更新，也可离线选择已安装包。目录不可用时显示本地列表。选择时重新核验签名、内容哈希和核心能力。相同内容复用实例，新哈希创建独立实例，旧存档和模组不自动迁移。已有运行中的游戏不能原地替换核心。

发布时保留上次的签名目录和完整包，使用原发布命令、同一输出目录及更大的 revision。默认按版本名查找旧包，可设置环境变量 `NCLR_DELTA_FROM='{"26.5":"26.4.1"}'` 指定上一目录中的基线。每次传入完整的目标版本列表。先上传按 SHA-256 命名的 .hmod 和 .ncd 文件，最后替换 catalog.json。保留旧对象供仍持有旧目录的客户端下载。

签名条目的可选 delta 字段记录基线哈希 base、补丁哈希 sha256 和字节数 size。NCD1 逐块复制或写入 64 KiB 数据，补丁小于完整包的 90% 才发布。缺少基线或合并校验失败时下载完整包，取消操作不会触发重试。安装前核验最终内容，目录降级或同序号内容变化会被拒绝。

新包启动前记录试运行状态，主菜单就绪或正常返回启动器时确认。首次加载报错或确认前进程中断时尝试恢复之前可核验的实例，进程中断需下次打开才恢复。也可在菜单手动回滚。回滚只更改选择，无法恢复世界文件的历史状态。原实例已删除或损坏时需另选可用实例。

需先安装包含此客户端的 IPA。继续使用运行时 ABI 1–11 和旧模组 ABI 1，超出现有宿主能力的版本仍需更新 IPA。

## 第十三阶段 · 官网发布与自动预下载

在仓库根目录使用 Node 和 Python 3.11 以上版本。沿用前述签名命令，签名前设置可选环境变量 `NCLR_AUTO_FROM='{"26.5":"26.4.1"}'`，将新版本名映射到上一份签名目录的版本名。示例仅说明格式。每次发布都要明确指定要保留的升级路线。同名更新也可指定同名基线。每条路线最多保留 16 个来源哈希，同一来源只能指向一个目标。增量基线仍由 NCLR_DELTA_FROM 单独指定。

```sh
node horizon-26.4.1/version-packs.mjs --verify releases
node horizon-26.4.1/version-packs.mjs --export-site releases public-v1
node horizon-26.4.1/version-packs.mjs --verify public-v1
```

releases 是已有签名发布目录，public-v1 必须尚不存在。导出仅包含签名目录、完整包、引用的基线和补丁。先将内容对象追加上传到 https://nclauncher.top/download/engines/v1/，核对可访问后最后更新 catalog.json。目录应重新验证缓存，哈希文件可长期缓存。工具不连接生产环境。撤回时用更高 revision 重新签发目录，移除有问题的升级路线。已下载包仍可手动选择。

在新增实例菜单开启自动预下载，默认关闭。首页刷新时按当前实例哈希检查签名升级路线，进程内成功检查间隔 6 小时，失败后 15 分钟可重试。自动请求排除蜂窝、昂贵和受限网络。手动下载优先。预下载完成后在新增实例菜单查看提示，从已安装版本选择新包。不会自动启动、切换、迁移世界或启用模组。旧客户端可忽略 updates 字段。

发布前重新检查包内格式和能力声明，客户端检查核心、协议、模组 ABI、运行时及能力集合。兼容性检查不能证明每个模组的运行行为，正式发布前仍需设备回归。

## 第十五阶段 · 官网版本包管理

管理入口是 Linux 服务器上的 SSH 命令行，不提供公开写入接口。需要 Node 22+、Python 3.11 或 Python 3.10 加 tomli、flock 和已配置的 Ed25519 发布密钥。SSH 登录密钥只用于传输。发布密钥留在服务器私有目录，公钥必须与启动器 plist 一致。工具使用仓库相对路径读取 plist、协议表和检查脚本。管理脚本仅对受信任的管理员开放。

Nginx 在主域名 HTTPS server 内包含 engines.nginx.conf，依赖既有下载限流区。公开目录仅提供两个固定配置、签名目录以及按哈希命名的完整包和差分包。后台、历史和工作目录放在公开目录外。重建站点配置时需保留 include。固定配置更新涉及 IPA 内置哈希，应单独协调。

在服务器工具的 horizon-26.4.1 目录运行以下命令。示例假设当前 revision 为 1，RELEASE_KEY 指向服务器签名密钥，STAGE 为私有发布工作目录，PACK 是已审核的正式包。每次列出本次需要保留的全部版本。复用上一次工作目录以生成增量包，切勿把工作目录设为线上公开目录。

```sh
python3 engine-admin.py status
python3 engine-admin.py history
node version-packs.mjs 2 "$RELEASE_KEY" "$STAGE" 26.4.1 "$PACK"
python3 engine-admin.py plan --source "$STAGE" --expect 1
python3 engine-admin.py publish --source "$STAGE" --expect 1
```

plan 输出新增、变更及移除项。publish 在文件锁下再次验签、检查目标 ABI 和基线、拒绝过期的 expect，先落盘内容与历史，最后原子替换目录。历史对象保留供旧客户端访问。发布后从公网下载 catalog.json，用 node version-packs.mjs --summary catalog.json 核对签名和序号，完整导出目录用 --verify 检查。

例如当前为 5，要恢复第 3 版，执行 `python3 engine-admin.py restore --from-revision 3 --expect 5`。工具以第 6 版重新签发，移除旧自动升级路径和差分依赖，不删除已有实例或旧文件。发布或恢复空目录必须显式指定 --allow-empty。首发空目录使用 `python3 engine-admin.py empty --expect 0 --allow-empty`。隔离演练用 `python3 test-engine-admin.py`，需要 openssl，使用临时密钥和测试包，不改线上目录。

## 第十六阶段 · 官网引擎管理后台

在 [官网社区](https://nclauncher.top/mods/) 登录 superadmin 后打开 [引擎管理](https://nclauncher.top/admin/engines/)。页面框架公开，管理 API 每次向本机社区服务查询网页会话和角色，写入还校验 Origin 和会话 CSRF。普通管理员与应用令牌无发布权限。网页和 SSH 沿用同一把目录锁与同一套历史记录。管理员共用暂存区，最多 12 个包。

1. 上传审核过的 .nclr，核对 SHA-256 和运行时 ABI。最大 64 MiB，解压总量最多 256 MiB，最多 8192 项。校验不执行游戏逻辑，不能替代设备回归。
2. 输入版本号。选择基线可尝试生成增量包，也可单独授权自动预下载。跨版本自动升级会把原基线的升级来源转到新目标。相同哈希不能重复上架。确认前核对是否覆盖同名版本。
3. 发布后刷新目录，查看增量体积和升级路径数量。下架只移除目录条目，历史对象保留。恢复旧目录将重新签发更高序号，移除自动更新路径和补丁依赖。发布空目录需额外确认。并发冲突时先刷新再操作。
4. 服务由 systemd 的 nclr-engines.service 管理，使用独立账号和 LoadCredential 读取签名密钥。查看发布日志用 `journalctl -u nclr-engines`。不记录令牌、Cookie 或私钥。管理后端仅监听 127.0.0.1:18716，社区会话接口使用 127.0.0.1:18081。将 console.nginx.conf 包含在主站 HTTPS server 内。撤销网页入口时先移除该 include，检查并平滑重载 Nginx，再停用管理服务，保留第十五阶段的下载入口。
5. 部署目录为 /opt/nclr/engines/manager，保留仓库相对路径及第十五阶段的校验依赖。代码由 root 持有，服务账号只读。服务可写 console、history、public/download/engines/v1 与 .lock，历史目录需允许读取 CLI 新增的文件。升级时同步更新管理端及发布工具，先用独立目录执行 `python3 -B test-engine-console.py`。测试使用临时密钥、模拟会话及仓库测试包，不操作线上目录。

## 第十七阶段 · 双核心运行时基线

官网目录第 2 版发布两份 ABI 12 包。它们包含 nclr-engine.json 和 logic.wasm，依赖包含对应原生核心与 v12 入口的 IPA。不能作为独立游戏、用户模组或原生框架使用。当前包负责和平模式回血、饱和度和食物恢复的触发时序，原有核心继续处理数值、回调、存档、网络、生成、渲染和用户模组。旧版 IPA 无法使用这两个新入口。

| 核心 | 协议 | 包体字节 | SHA-256 |
|---|---|---|---|
| 26.3 | 777 | 478 | 72af50dfc404c182c387ec554469fa8a509cbb36ef1e4ff588c25a7aca82401d |
| 26.4.1 | 779 | 480 | 99a6a9559cf13bf11b549a439a3735743005b5eca1bc1ba34a4d37d9e8bbd7cc |

通过 `python3 horizon-26.4.1/release-baselines.py OUT` 重现原始包并用 Node 执行时序对照。发布工具从包内识别核心、协议和配置摘要。首发不指定自动升级和增量基线。ABI 12 为独立的引擎调度入口，不接收普通模组注册。26.4.1 保留 ABI 1–11 加载路径，26.3 只启用 ABI 12。每个版本使用独立实例，切换核心不会自动迁移原存档。包只由启动器核验后交给对应核心，禁止放入 horizon-mods。

准备 26.3 时需同时保留本目录的 install-baselines.py、baseline_rules.rs 和 pack_logic.rs。两份核心各自持有独立调度状态，游戏返回启动器时保留，运行入口退出后清理。发布检查固定了获准的调度程序摘要，变更时必须重新审查。当前未验证 Apple 链接、设备运行或真实存档兼容性。

## 第十八阶段 · 多版本共用扩展接口

26.3 和 26.4.1 使用同一份版本包解析、API 注册和事件分发代码，仍由两个独立原生核心提供游戏实现。不能仅靠切换协议号运行另一个核心的存档。ABI 12 包和普通实例继续走原路径。新增 ABI 13 需要先安装带新入口的 IPA，配置发布端也需同步更新 version-packs.mjs、inspect-pack.py 和 console.js。示例包只供测试，不替换正式目录。

玩家从对应核心的新增实例菜单选择官网版本包。启动器核验签名、核心、协议、模组 ABI、扩展能力和摘要。下载到本地后可离线选择。新摘要使用独立实例。自动预下载要求旧包的所有扩展保持名称、主版本、订阅事件及不低于原版的次版本。它无法证明函数行为等价，改变语义时应升级主版本并停用该自动路线。

### 扩展开发

将 nclr-engine.json 的 schema 设为 13，保留基线文件和逻辑，另加 api.wasm，并加入如下 apis 字段。

```json
{"apis":[["ext_cap",1,1,""],["ext_heal",1,0,"heal"]]}
```

每行按顺序声明函数名、主版本、次版本、订阅事件。允许 1 到 6 个互不重名的函数。api.wasm 最多 64 KiB，导出必须完全匹配，禁止导入、内存、全局状态和启动函数。每个导出接受五个 f64 并返回一个 f64。模组可以使用以下 WASM 导入声明。

```wat
(import "nclr_api" "ext_cap@1.0" (func $cap (param f64 f64 f64 f64 f64) (result f64)))
```

主版本精确匹配，次版本表示最低要求。必需接口缺失时链接失败。可选接口使用 ?ext_cap@1.0，缺失时返回首参。普通调用约定首参为回退值，有效结果为 0 到 10 亿。原有 horizon 命名空间和 API 编号保持不变。

事件 heal 在和平模式自然回血时触发，早于原有治疗回调。exhaustion 在生存玩家写入饥饿消耗前触发。参数依次为当前数值、玩家刻数、食物值、饱和度和协议号。同事件按声明顺序传递结果。返回值范围分别为 0–20 和 0–40。异常回退至输入值。模组主动调用和事件使用不同的执行状态。卸载时清除注册表，旧绑定不能调用其他实例的函数。全新原生事件、参数类型和系统能力仍需新增宿主支持。

### 离线验证

```sh
python3 horizon-26.4.1/test-dynamic-packs.py work/api13
node horizon-26.4.1/version-packs.mjs --self-test work/api13
cargo test --manifest-path horizon-26.4.1/registry-tests/Cargo.toml --lib
```

独立 Rust 测试替换了执行器，Node 测试使用真实 WASM 函数和示例来宾导入。尚需在 iOS 上验证 Wasmtime 链接、旧模组联动、跨核心切换与存档。

## 第十九阶段 · 共享交互与 ABI 14

对比 26.3 归档与 26.4.1 iOS 移植树（运行时补丁前）的 crates/**/*.rs，统一换行后，8611 个同路径文件中 5523 个一致。客户端为 2032/3635，协议为 62/153，WASM 模组为 151/190。另有 43 个路径仅在旧树、1159 个仅在新树。统计包含移植变化。协议 777 和 779 的报文、注册表和存档仍分别处理。两个原生目标共用 interactions.rs 的四个方法，准备脚本先核对上游方法摘要。摘要变化时须复核方法差异再更新。

官网引擎包使用 .nclr。部署时先更新 engines.nginx.conf，将公开的 .nclr 地址内部映射到原有哈希对象，保留旧地址、签名、增量和回滚历史。旧运行时保留原缓存名，ABI 14 使用 runtime-v14.nclr。模组仍为 .hmod。仅更名无法通过目录签名及内容校验。此次没有新增离线文件导入。

ABI 14 延用 ABI 13 的 apis 数组，保留 1–6 个数值导出，另加 1–5 个文本声明，如 ["ext_break",1,0,"block.break"]。文本操作由宿主提供，不在 api.wasm 中导出。示例生成命令见上方，输出 *-typed.nclr。对应 WASM 导入为 nclr_text 模块的 ext_break@1.0，前置 ? 表示可选。四个 i32 依次为 UTF-8 输入地址、字节数、输出地址、容量。返回需要的字节数，不含终止符，容量不足不写入。输入最多 4096 字节，输出最多 16384 字节。-1 表示绑定失效，-2 表示编码或 JSON 错误，-3 表示无数据，-4 表示越界或超限。

- uppercase 返回 Unicode 大写字符串。json.pointer 接收 [文档,指针]，例如 [{"a":[42]},"/a/0"]，返回 JSON 编码的值。
- item.use 对应客户端 item_used 通知，data 首项为主手 0 或副手 1。block.break 对应客户端成功破坏，data 为 [x,y,z]。entity.attack 对应成功攻击，data 为三个零，未提供目标 ID。
- 空输入读取每种事件的最新 JSON 快照，包含 event、sequence、data、protocol。按事件独立计数，可重复读取，连续事件可能覆盖。仅供观察，无法取消动作。退出清空，不跨版本共享。

依赖 ABI 14 的客户端需要首次更新宿主。包可增加已支持的操作绑定和数值 WASM 实现。新的原生回调、文本操作类型和协议布局仍需宿主支持。

- 原生核心准备阶段安装共享的 `food_storage.rs`，统一玩家食物字段和 `horizon:food_rules` Compound 的读写。该实现仍编译进原生核心，不能通过下载 .nclr 独立替换。完整注册表构建和世界、区块 NBT 存档仍未迁移。

### Frame generation timing in downloadable packs

With `pacing=True`, `release-baselines.py` accepts `streaks=(30, 180, 120)` in
reduce, improve, native order. Each value counts consecutive frames in the same
trend. The optional `nclr.streak.v1` custom section of `pacing.wasm` contains
exactly three unsigned bytes in that order, each from 5 through 240. Duplicate
sections and invalid bounds fail admission. Use `streaks=None` to reproduce the
old module. An absent section uses the original timings. Older hosts ignore the
section and retain those timings. The host still requires GPU timing before
returning to native presentation. Run `python test-version-packs.py` and
`python test-shared-core.py` for package validation and renderer behavior.

### Per-frame network scheduling

Host ABI 20 adds the optional `ingress-wasm-v1` capability to package schemas
12 through 14. It requires `chunk-ingress-v1`. Catalog clients on earlier hosts
must keep the compatible release. A budget-only pack continues to use its own
limits and the native age comparison.

The optional `ingress.wasm` exports `ingress_us` with five f64 parameters and
one f64 result. Parameters are the oldest backlog age in microseconds, overdue
threshold in microseconds, normal and catch-up budgets in microseconds, and
pending event count. Age and count saturate at u32::MAX. The host calls this
once per nonempty frame poll. Only integer results between the two signed
limits are accepted. A failed decision falls back to the native comparison.
Individual overdue items still get the catch-up budget. Packet ordering,
bundle boundaries and transport flow control stay in the host.

An empty `nclr.batch.v1` custom section enables two additional calls on
ChunkBatchReceived. Slots 0–3 carry the bounded request, previous rate,
congestion flag and current window. Slot 4 selects rate (-1) or window (-2).
Both outputs must pass host bounds before either is applied. Older modules
retain native feedback. The 26.3 guest caps requests at 64 and sets window
10. The 26.4.1 guest damps congested rates and grows the window gradually.
Use NCLR_TEST_BATCH=1 with test-wire.py and both current candidates.

Run `python test-release-cli.py FIXTURES CANDIDATES --pulley FOOD_WASM` with
a prepared HORIZON_DIR to test signed delta replacement, failed restart,
rollback and invalid decisions with disposable signing keys. This runs a
desktop harness with simulated game entry.

### Local weather transitions

Host ABI 21 accepts the optional `weather-wasm-v1` feature with
`clock-wasm-v1`. The clock module exports `weather_step` alongside
`clock_step` and `level_flags`. Its five f64 inputs are the current
strength, the target (0 or 1), the channel (0 rain, 1 thunder), and two
reserved zeros. The result must be finite and in [0, 1]. Both channels
commit together. If either fails or the hook is absent, the host performs
the original weather tick. The game retains the previous levels for
interpolation and owns weather timers, random events and frozen ticks.

The candidate builder includes this hook. The offline signed-update test
changes the step from 0.01 to 0.025 and checks both rollback and restart
failure. This is desktop evidence only.

### Pack-controlled liquid scheduling

Host ABI 24 accepts the optional signed capability `fluid-registry-v1`.
Each `fluid_registry` row maps a prepared fluid ID to its flowing and
source indices in FluidKind::ALL. Protocol 777 has five separate holders.
Protocol 779 uses three holders and selects the source column for full,
non-falling states. The host checks the table against the pinned resource
profile at admission and snapshots it once per behaviour table build.
Omitted maps retain legacy defaults. Set NCLR_TEST_REGISTRY=1 in the
two-version test-wire.py run to require packaged maps.

Host ABI 23 accepts the optional signed capability `fluid-ticks-v1`.
The engine manifest's `fluid_ticks` array gives three integer delays in game
ticks for water, lava and fast lava, respectively. Each must be 1 through
1200. Omission retains `[5,30,10]`. Mod fluid rules remain independent.
Changing the interval affects newly scheduled updates only.

For desktop coverage set `NCLR_CANDIDATES`, `NCLR_RESOURCES_26_3` and
`NCLR_RESOURCES_26_4_1` to the unsigned candidate directory and the two
prepared resource roots. Run `test-wire.py` with its usual guest and fixtures,
then repeat with `NCLR_CUSTOM_FLUID_TEST=1`. The second run writes disposable
packs and checks the first downward flow tick before and after switching.
It also checks the fast-lava delay directly. These tests do not start Metal.
