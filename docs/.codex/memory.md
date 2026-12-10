# 实现记忆

Last reviewed 2026-12-09

- 独立 Java 运行时验证入口是 `tests/java-runtime/main.m`，构建入口是 `tests/java-runtime/build.py`，使用现有 Zero 静态库。`ProbeSceneDelegate` 与场景清单共同负责窗口启动，App delegate 持有验证控制器以复用进程内 JVM。
- Zero iOS 验证包必须保留并导出 java、zip、net、nio、jimage 静态库入口，HotSpot 使用 `dlsym` 查找它们。当前上游从可执行文件所在目录加 `lib` 推导 Java home，解包类库与配置分别位于该目录的 `modules/java.base`、`conf` 和 `lib`。标准类库资源通过 OpenJDK 的 `java.base-copy java.base-gendata` 生成。
- 2026-12-09 的独立验证包在 iPadOS 27.2.1 真机上脱离调试器通过 11 项检查，涵盖 Java 26 类文件、反射、Lambda、MethodHandle、线程、JNI、动态 JAR、ZIP、文件及异常。VM 自报 28-internal。构建细节见 `tests/java-runtime/README.md`，最低 iOS 15 真机与 Fabric 集成验收待完成。

- `scripts/apply-nclrf.py` 在 vendor 准备树内调用 Git 时设置 `GIT_CEILING_DIRECTORIES` 为其父目录，避免发现外层 NCLR 仓库后静默跳过补丁。全新准备后运行该入口应用 NclRf 系列及冻结 ABI1 桥接。

- 页面转场只捕获右侧内容区域，快照通过根视图绘制以包含背景。
- 页面切换模糊开关的新用户默认值为关闭，已有 `NSUserDefaults` 值优先保留。
- 模糊使用共享 GPU `CIContext`、复用的 `CIAffineClamp` 和 `CIGaussianBlur`，`CADisplayLink` 限制为 60Hz。
- `transitionGeneration` 和控制器引用负责处理快速点击、反向切换、旋转、后台和动效设置变化。
- 主题使用 `NCLRThemeMode` 保存跟随系统、深色或浅色模式，旧版 `NCLRThemeDark` 值会兼容迁移。
- `ios/build.sh` 必须链接 Core Image。完整链接检查可使用 `.local/horizon/target/aarch64-apple-ios/fast/libhorizon_ios.a`。
- SwiftUI 侧边栏由 `UIHostingController` 承载，根控制器通过标准子控制器流程接入。手写的 `ios/NCLRSidebar.h` 与 Swift 的 `@objc` 选择器保持一致。
- 侧边栏根布局使用 `.ignoresSafeArea(.container, edges: .bottom)`，账号按钮由 8pt 底部内边距定位。品牌按内容高度布局，底部 8pt 内边距与导航首行 32pt 占位合计 40pt 间距。
- 侧边栏渐变直接使用主题底色的透明度，实色区与渐变起点使用同一颜色。首尾占位属于导航的滚动目标，避免返回首尾项目时被自动滚动消耗。
- 选中图层使用 `CASpringAnimation`，刚度 280、阻尼 26，时长取 `settlingDuration`，从 presentation layer 接续快速反向切换。普通 SwiftUI 更新保留进行中的动画，布局尺寸变化与减少动态效果取消动画。页面控制器仍同步构建，首次页面构建耗时需要与选择器渲染分别评估。
- 右侧进入、退出、进入延迟和模糊时长统一缩短 20%，减少动态效果路径同步缩短。
- 头像占位背景显式设置 `ignoresSafeAreaEdges: []`，并将头像裁剪在 32pt 方形内，避免背景延伸到底部边缘。
- 完整启动器的 Objective-C 和 Swift 分别编译为对象，再由 `swiftc` 链接，Swift 使用 5 语言模式，最低 iOS 15。`scripts/ios-swift-support.sh` 管理 SDK、目标架构和运行库扫描。
- `scripts/check-launcher-source.sh --compile` 可编译检查混合 UI，`scripts/verify-launcher-ipa.sh` 检查侧边栏定义、SwiftUI 依赖、运行库和最低系统版本。
- `ios/main.m` 的并发下载实现不会进入 `ios/main_l1.m` 的产物；功能需要同时检查入口源码和最终 IPA 符号。
- `ios/NCLRResourceDownloader.m` 用每轮独立的前台会话处理版本信息、JAR、资源索引和对象。以 Mojang HTTPS 元数据建立校验链，BMCLAPI 只提供可验证的文件。缓存中的 26.3 版本信息用官方 SHA-1 复核，六小时内直接复用，刷新失败可使用上次已校验的版本信息。
- 传输停滞会取消当前请求并有界重试。镜像临时失败时冷却并逐文件回退，按下载主机处理 HTTP 429/503 的等待时间。资源对象继续处理其余文件，再用最多 4 路补下载。验证成功后原子写入缓存，断开或取消后复用已写好的文件。下载回归入口是 `bash scripts/test-resource-downloads.sh`。
- `scripts/build-launcher.sh` 会在 `dist/` 生成同名 manifest，记录提交、工作区状态、入口和 SHA-256。
- 下载中心使用独立的 `nclr-download-center/tasks.json` 和 `installed.json`。后台下载委托与校验/安装恢复分开处理；资源替换只回滚本次实际提升的新文件，避免错误路径删除已安装版本。
- Modrinth 更新判断必须以安装版本的发布时间为基准，只将发布时间较新的可用版本列为更新；项目版本 ID 不在 API 返回列表或缺少可解析发布时间时，不推断存在更新。
- `scripts/ios-swift-support.sh` 按入口的导入编译 `NCLRModCommunity.m`，并与下载中心 Swift 文件一起链接；修改新桥接文件时同步检查对象编译及最终 IPA 符号。
- 社区 Registry 生产信任锚当前为 `ios/Info-launcher.plist` 中的 Ed25519 公钥和最低 revision。真实快照验收可设置 `NCLR_COMMUNITY_TEST_INDEX` 指向包含 `root.json`、`catalog.json` 与 `revocations.json` 的目录，运行 `cargo test -p hzr-community --lib live_registry_snapshot_verifies_with_the_launcher_trust_anchor -- --ignored`。
- Registry V2 的依赖与冲突可使用 `projectId: null` 和 Horizon `internalId` 引用社区外的模组。安装检查按内部 ID 查询已启用的本地模组、匹配版本约束，并读取签名撤销清单。回归入口为 `signed_relations_can_reference_local_mods_without_a_project_id`。
- 下载中心在 `.hmod` 下载完成后刷新一次签名根。已验签根的摘要一致时复用目录与撤销清单，否则并行获取这两份文件，验签通过后才允许安装。Rust 安装器在安装锁内检查本地版本和依赖、复制暂存文件并计算 SHA-256，校验包清单后原子写入。回归入口为 `refresh_reuses_a_verified_snapshot_only_for_the_same_signed_root`。
- `patches/ios-mod-version-compatibility.patch` 将 Horizon 清单的 API 版本和 iOS WASM 布局指纹作为兼容信息。WASM 仍需链接、导出类型匹配并成功初始化。启动器通过清单 ID 和 WASM 哈希定位运行时布局差异，并通过签名目录中的发行记录检查 NCLR 和 Minecraft 版本。

- WASM 标准库资源由 `ios/wasm-std/manifest.json` 定义，完整构建入口默认强制校验并打包整个兼容集合。`WASM_STD` 继续支持附加旧单文件。
- `scripts/verify-wasm-ipa.py` 校验最终 IPA 的完整清单、成员哈希与构建身份，再通过生产加载器的 Pulley64 后端检查 `fixtures/wasm-smoke` 测试包的链接、API 和初始化。通过后才发布正式 IPA 文件名，CI 同时上传身份 manifest。
- `patches/ios-all.patch` 保留加载器发现、去重、多候选诊断及发布 verifier。准备脚本在检查基础补丁前暂时移除触控叠加补丁，检查失败也会恢复它。设置 Git 发现边界，避免仓库内解压的 vendor 树因上层 Git 跳过补丁并误报成功。回归实际核对新增文件、连续准备后的字节一致性和两个补丁的反向检查。已有准备树的额外源码修改需保留。
- `scripts/test-wasm-std.py --ipa /path/to/app.ipa` 覆盖候选损坏、不兼容回退、旧单文件、哈希不符、API 布局拒绝、构建前失败保护，以及最终 IPA 删改资源。宿主机检查与真机游戏验收分别记录。
- 历史 `horizon-wasm-std.wasm` 的完整编译器与 SDK 来源未核实，清单以 null 如实记录。1.99.1 成员已用固定 SDK 重建并核对完整字节。

- touchpad 配置由 `ios/NCLRTouchpad.m` 与 `patches/touchpad-layout.patch` 共同维护。v1 的 `layouts` 包含 `world`、`inventory`、`pause`、`chat`。按键中心使用视口比例，尺寸使用短边比例，`move` 是整组正方形。屏幕和焦点改变时释放自定义按键的触点状态。
- `defaultsVersion: 4` 把旧菜单 X 或自定义 Esc 合并为唯一的 `escape` 布局记录，移除一次性迁移的 `key`、背景和标签；JSON 格式仍为 v1。显式空数组保持为空。旧 v1 的 `escape`（无 `key`）与 `keyboard` 在读取时丢弃。`touchpad-esc-art.patch` 让引擎把菜单 `escape` 识别为固定 Esc 动作，绘制 `native_so/esc` / `_pressed` 双态图并更新按下命中；启动器预览在编辑器中提供按压预览。切换场景后继续消费已认领手指的移动与抬起。
- touchpad 不透明度分两层：顶层 `opacities` 按 `world`、`inventory`、`pause`、`chat` 保存四个场景值，按键的 `opacity` 控制单个控件；`patches/touchpad-opacity.patch` 提供两层值，`patches/touchpad-scene-opacity.patch` 按当前场景取值并在其后应用。原有三个场景沿用旧版 `opacity` 作为缺省值，聊天界面独立默认为 100%。游戏内按两层值相乘绘制。启动器预览对每张贴图和文字显式传入 alpha；`CGContext` 全局 alpha 不会影响这些图片绘制。启动器首页每个场景各有独立的滑杆和百分比标签（`nclr.touchpad.opacity.<scene>`），保存时比较全部场景并在失败时整组回滚；不要再用单个滑杆按当前预览场景写入，否则调节菜单会把游戏内值也改掉。`touchpad-scene-opacity.patch` 内的 `opacity_defaults_to_opaque_and_multiplies_per_page_and_control` 还验证菜单全不透明绘制后，世界控件仍按 0.3 绘制。
- `touchpad-chat-scene.patch` 在 `Screen::Chat` 绘制和命中聊天布局，进入聊天释放世界控件和自定义键的触点状态，旧触点抬起仍由触控层消费。旧布局缺少 `chat` 时用两个默认按键，显式 `chat: []` 保持为空。游戏内默认键盘位置使用 iOS winit 安全区原点，绘制和命中共用同一矩形。
- `touchpad-attack-indicator.patch` 修复触控方案把 `attackIndicator` 的“准心”模式强制改成“物品栏”。触控设置只决定准心精灵是否绘制；隐藏准心时 `hud_layout::crosshair_attack` 继续在原版中心位置绘制攻击指示器，关闭和物品栏模式保持各自路径，不写回保存的选项。该补丁在 `touchpad-chat-scene` 之后、`wasm-memory` 之前应用。
- `touchpad-sneak.patch` 让内建潜行／下降和 keypad 的 Shift 共用独立的触控潜行状态。手柄重绑、键盘修饰键状态和键鼠潜行切换独立处理。游戏刻仍从 `Action::Sneak` 读取触控潜行，短触至少保留一刻，打开界面或失焦释放触控输入。
- `ios-gameplay-controls-and-recipes.patch` 让内建跳跃直接持有 `Action::Jump`，使手柄设置和重绑不影响触控，短触可保留一游戏刻。飞行和水中把 touchpad 下降固定为随触点按放，地面潜行继续读取各自的触发设置。工作台由服务端菜单 ID 识别，走现有配方书绘制和点击入口。
- `ios-compact-recipe-book.patch` 使用配方书已有的窄界面判定，在 iOS 上隐藏底层容器与效果栏。书本按钮移动到分页箭头右侧，绘制、点击和手柄焦点共用同一位置。
- 打包前先确认准备树里的 `crates/horizon-ios` 与 `third_party/winit` 是从当前仓库 `port/` 同步的；`.local/horizon` 可能早于 IME 导出（`horizon_ios_text_commit` / `horizon_ios_set_text_input_hooks`），直接用会链接失败。重复 prepare 会先反向移除 overlay，手工反向检查后必须恢复，否则下一次“already applied”判断会跳过新补丁。`scripts/build-launcher.sh` 的 manifest 只有 engine / ipa / sha256 / wasm_runtime_check 四项；`ios/build.sh` 是最终打 zip 的地方。
- v1 自定义按钮用可选的 `keys` 数组保存组合键，`key` 保存首个键值兼容单键读取。组合修饰键与实体键盘状态分别持有，游戏动作合并读取。多个触点共享相同键值时，由最后一个触点释放该键。
- 启动器通过 `HORIZON_IOS_TOUCH_CONTROLLER` 把当前选择交给引擎。首次启动迁移旧实验开关的选择及移动、交互选项，现有 keypad 布局保留原 JSON。陀螺仪和鼠标偏好迁移至 `NSUserDefaults`。
- `scripts/prepare-horizon.sh` 使用同一个有序列表应用和反向移除触控补丁。菜单补丁在分场景透明度补丁之前，疾跑补丁在触控配置补丁之后。
- iOS 基础补丁的菜单退出绘制走 `draw_menu_escape`。触控叠加补丁保留这个回退路径，并按当前键鼠模式控制菜单触控和触摸光标；独立 touchpad 布局由对应场景绘制。
- `touchpad-input-mode.patch` 将设备连接状态与键鼠模式分开。GameController 的实际输入进入键鼠模式，直接触摸先切换回触控，再执行命中和世界手势；持有的手指离开前禁止键鼠模式切换。UIKit 的间接指针触点由独立的鼠标输入路径处理。`ios-controller-experience.patch` 使用实际手柄输入驱动准心和触控显隐。触摸开始时先释放手柄动作，再执行触控命中。在触摸、失焦或切换手柄时已持有的输入需回到中立再触发。GameController 的数字按键和扳机短按跨帧保留一次，断开时清空。触控帧释放攻击时检查扳机仍持有的动作。
- `ios/main_l1.m` 的触控桥由透明窗口的根视图直接接收手指和 Pencil 的多点触控。游戏窗口保留键盘焦点。触点按 ID 转发，抬起时移除。应用失去活跃状态、隐藏触控层或退出游戏时，取消仍按住的触点。虚拟鼠标手势同时接收拖动，视图及时收到按下和抬起事件。
- `NCLRCurrentInputRoute` 按设备与系统版本选择旧版 iPhone、iOS 26 及以上的 iPhone、iPadOS 及其他设备的默认路径。现代 iPhone 的 `NCLRModernPhoneInputPolicy` 独立管理指针锁策略与显示，复用既有 UIKit／GCMouse 传输。用户已验证 iOS 27.2 走 UIKit 路径并关闭「执行触控手势」后可操作游戏，游戏内系统指针仍可见。现代 iPhone 适配器在游戏视图和触控覆盖层安装 `UIPointerInteraction`，视角模式返回 `hiddenPointerStyle`，状态切换时 invalidate，失焦、系统键盘或退出游戏时移除交互并恢复指针。用户真机反馈该方案仍无法隐藏系统光标，隐藏问题继续待修复。
- 用户要求构建模拟器版本后，使用 Rust 1.100.0 的 `aarch64-apple-ios-sim` 重新编译引擎，并经 `scripts/build-launcher.sh` 导出 arm64 模拟器构建 `202612061542`。`ios/compile-app-icon.sh` 读取现有 `SDK_NAME` 和部署目标参数，模拟器与真机图标编译均通过。产物位于主仓库 `dist/ios186-uikit-simulator-20261206/`，包含 `NCLR.app` 和 `NCLR-iOS186-UIKit-Simulator-20261206.app.zip`。官方源码／WASM／IPA 检查、源文件哈希、Mach-O 模拟器平台 7、签名、输入策略符号、原始 PNG 及 ZIP 内全部 89 个文件字节核对通过。隔离的 iOS 18.6 iPhone 16 Pro 模拟器安装启动后显示首页并持续运行，游戏内鼠标行为待验证。
- 光标样式的保存值为圆点 0、系统 1、自定义 2。界面通过 `NCLRMouseCursorStyleOrder` 按系统、圆点、自定义映射，读取及点击均转换显示索引。支持系统指针的路径在缺少有效保存值时默认系统，旧版 iPhone 默认圆点。已有有效选择优先读取，避免调整显示顺序后改变保存值含义。
- iOS 26 及以上的 iPhone 与 iPad 在应用启动时绑定 `GCMouse`，连接及成为当前设备的通知对象可在设备列表为空时作为发现来源。原始回调在游戏焦点判断前计数，「外接鼠标」页独立显示原始计数和最近一次游戏移动转发计数。断开设备立即移除其回调并释放接管。
- 菜单触摸转换为鼠标左键后，跨界面释放仍需走鼠标路径。否则 `physical_buttons` 残留左键，`apply_touch_attack` 的多设备保护会保留攻击状态。`menu_mouse_touch` 按手指记录该输入，`route_menu_mouse_touch` 覆盖进入世界后的释放、取消与其他手指隔离。
- 像素动作键在地面也为下降格预留空间，并避让下方背包、副手和盾牌。飞行与浅水的上升键复用跳跃锚点。斜方向按纵向移动状态分别显示前方或后方两个角。
- touchpad 从 `touchpad.json` 读取移动和交互选项。keypad 的 `mode` 与 `split_controls` 沿用原格式。
- `touchpad-button-modes.patch` 统一内置和自定义按键事件。JSON v1 使用 `buttonModesVersion: 1` 标记新版语义，旧文件中的 `tap` 和 `hold` 读取为 `hold`。新版 `tap` 是随触点按下和释放，`hold` 是点按锁定，`repeat` 是定时点击，频率由 `repeatRate` 保存。场景、焦点或键鼠接管时清理触点和锁定状态。地面十字键潜行在「按住」模式下，接连完成两次短触才切换锁定。
- 资源 PNG 保持用户提供的原始字节，内建贴图编译嵌入 HUD。准备脚本复制 `assets/bedrock-touch/` 作为引擎编译输入，打包脚本将同一资源目录装入启动器以绘制预览。
- 方向键四角与正方向同尺寸，`pixel_cell` 直接按三分之一格切分。跳跃始终使用 `02_action_glyphs/jump`，不按十字键状态切换贴图。潜行双击保持静音，touchpad 通过统一按键状态管理锁定。通用绘制和按钮贴图对 `double_tap_sneak` 忽略触摸按压，只显示已经锁定的下蹲。飞行、入水、骑乘切换释放潜行锁定，乘船状态切换清理已有触控所有权。
- 飞行和浅水的上升键位于跳跃锚点，下降键固定在其下方一格间距；原实现两个按钮共用锚点并被裁到同一点。顶部行只由菜单、聊天、HUD 显隐、调试和视角五个控件组成，使用 `native_so/{menu,chat,hide_ui,debug,perspective}` 的 18×18 原图与 `_pressed` 变体。系统键盘键使用重绘的 `native_so/keyboard` 及其 `_pressed` 变体，引擎贴图键仍沿用 `bedrock/native_so/keyboard` 以兼容旧自定义记录。潜行在十字键和摇杆状态都使用 `02_action_glyphs/sneak`。
- 情境操作共用 `touch_context_action()` 与控制器引导查询，翻译来自既有 Verb。顶部 `Settings` 控件沿用 F1 的 HUD 显隐入口，Debug 为 F3，Perspective 为 F5。紧凑顶部行使用可见矩形命中，避免原通用外扩范围吞掉相邻按钮。
- 背包分堆手势独立存放于 `pixel_inventory`，菜单鼠标已有所有者时沿用该输入。提交时校验原始物品与容器。快捷栏长按丢弃另存物品快照，滑出和 Mod 接管取消待执行动作。
- HUD 显隐与乘船状态改变时释放已有触控动作，隐藏 HUD 后禁止快捷栏和额外按钮命中，顶部恢复按钮继续可用。
- 2026-11-29 最终补丁在全新准备树及重复准备中还原，19 个源码文件与全部资源逐字节一致，58 张 PNG 与用户提供的原件字节一致。常规 arm64 iOS 库检查与启动器对象编译通过。完整触控测试为 90 通过、3 失败，三个失败函数及其普通按钮绘制逻辑与修改前一致，涉及旧样式断言。触控专项 83 项通过。扩展 iOS 测试目标在 `horizon-threads/src/allocation_count.rs` 的 mimalloc 引用失败，游戏资源相关测试和真机操作待验证。
- iPhone 的内建圆点由启动器通过 NCLR_MENU_CURSOR_SIZE_POINTS=10.8 配置，PNG 原件保持逐字节一致。ios-mouse-cursor-size 补丁在 ios-mouse-cursor-style 之后应用，HUD 绘制时读取尺寸并校验有限正值。自定义光标与 iPad 沿用 18 pt 缺省尺寸。尺寸按当前游戏启动环境读取，支持同一进程切换样式后重新启动游戏。
- 旧版 iPhone 输入以用户提供的 NCLR-Input-Profiles-20261206-unsigned.ipa 为参考。该文件与 dist/input-profiles-20261206 留存包的 SHA-256 相同，为 3d4a252a171e6ca6a15ea12a3007b5d1a8b539e4e552fe76a77ce66af2ac1e51，构建号 202612060447。入口源码 SHA-256 为 1152a39ec4f419afe2ee412b67da9b8c93820786b42d6d356846bf5b9281af2a，对应 52d9ec4 上的未提交改动。NCLRLegacyPhoneInput 覆盖该参考实现的差异方法，共用相同的键盘、手柄和指针请求辅助方法。旧版设备在开始游戏时绑定鼠标，结束时解绑。
- 路由按设备与系统选择。iPhone <=18 使用 NCLRLegacyPhoneInput，iPhone >=26 使用独立 modernPhoneInput 策略，iPad 使用自身路径，其他组合使用默认路径。临时宿主机回归核对 30 个旧版输入方法及全部触控转发方法与参考源码一致，诊断计数与适配类类型声明单独归一化。6400 组版本／设备路由与 30 组实际源码触点去重、取消、菜单相对到绝对坐标切换、点击释放、锁定丢失和 IME 场景通过。arm64-apple-ios15.0 UI 编译通过。iOS 26 与 iPad 的原有硬件输入方法及现代指针策略与改动前逐字节核对一致。
- 旧版 iPhone 的 `launchTapped` 通过主运行循环默认模式调度 `launchGameIfReady`。启动点击应先退出 UIKit 的事件分发栈，随后才能进入会嵌套调用 `CFRunLoopRun` 的引擎。资源准备和账号校验完成后仍从 `launchTapped` 发起，待调度期间防止重复进入。iOS 18.6 的独立 UIKit 对照验证了这一顺序。真机日志使用 `touch diag: engine entry dispatchDepth=0` 核对启动时机，再用触点的窗口归属和转发记录确认输入已恢复。
- `NCLRLegacyTouchDispatch()` 把窗口级触控转发扩展到 iPadOS 18 及以下：`launchTapped` 先退出 UIKit 派发栈，`sendEvent` 里预转发覆盖层触点并按事件去重，覆盖层 frame 跟随游戏窗口。iPad 不走旧版 iPhone 的 `consumePhoneMouseTouchEvent`，转发器因此也查 `sharedMouseContacts`，间接指针与触控板点击只走鼠标路径。iPad 的 `NCLRPadEscapeResponder`、指针锁和 `UIPointerInteraction` 不受影响，仍由 `NCLRInputRoutePad` 分支决定。`NCLRVersionPickerView.versionRow` 用显式 `Button(action:)` 绑定闭包，避免在带 `return` 的 opaque View 构建方法里直接被判定为修改只读 `self`；此修复在 `NCLRDownloadCenter.swift` 内，与触控无关但为 IPA 编译所必需。
- iPadOS 18 及以下的触控修复只在启动器和外壳层。引擎的触控分流不按系统版本分支，因此本修复不生成新的引擎补丁。

- 参考输入适配真机包由 scripts/build-launcher.sh 导出至主仓库 dist/ios18-input-profiles-20261206/NCLR-iOS18-Input-Profiles-20261206-unsigned.ipa，构建号 202612061728，SHA-256 为 9d349fdf4c38aec7140321bac9887201dd94840627e2d5115e0848a65f6b2d69。正式源码／WASM／IPA 校验通过，最终二进制已核对旧版适配类及输入方法、现代指针类、arm64 iOS 平台、最低 iOS 15.0、源码和引擎哈希、原 PNG 字节及 10.8 尺寸标记。包内为 ad-hoc 签名，codesign 深度严格校验通过，真机安装需重签。真机触控与鼠标交互待验收。

- `ios/main_l1.m` 的两条 iOS 输入路径共用 GameController 采样和生命周期管理。桥接按物理位置解码，并从控制器类型选择提示图标。游戏内控制器页面读写 `PadSettings`，保存时保留旧版的显式重绑和其他设置。没有显式重绑的动作使用新的 iOS 默认键位。内建触控的跳跃、潜行、疾跑、使用和背包不受手柄重绑影响。

- Controlify 的原始字形按机型使用对应的 `controller/font_mapping` 查找输入，Xbox 不可按其他机型的码位切图。标准字形使用用户提供的 16×16 整格原始 PNG，其他样式从各自源图集完整切格，生成至 `assets/controlify/controller`。`scripts/prepare-horizon.sh` 编译期嵌入图集资源，复用可覆盖的 `horizon:gui/controller/` ID。IPA 同时保留原图、映射与 LGPL／GPL 许可证。

- `ios-controller-settings-language.patch` 接在 Controlify overlay 后，完整源格等比绘制；后续的 `ios-controller-hint-layout.patch` 将逻辑高度统一为 10 GUI 像素，居中对齐 8 像素文字。游戏内控制器页管理垂直灵敏度、疾跑模式和触控隐藏，同一份 PadSettings 序列化保留旧绑定和未知字段。径向菜单的简体中文词条与 Minecraft 语言切换共用 `lang::Language`，回归覆盖切换语言、页面名、方向、动作和格式化参数。

- 手柄提示行保留 11 GUI 像素高度及 1 像素行间距。图标与轻点／长按标记共用 10 像素高度，标记宽度及重叠按原始 6×16 源格比例计算，测量宽度包含标记外伸。原始 236 个 Controlify 文件逐字节保留，渲染继续使用 HUD 最近邻采样。顶点回归覆盖九种手柄图案、全部按键、五种标记状态、左右对齐及两种视口，核对实际绘制落在布局保留区域内。

- 2026-12-07 手柄图标尺寸修复 IPA 为 `dist/controller-hint-20261207/NCLR-Controller-Hint-20261207-unsigned.ipa`，SHA-256 为 `5f6741e4c905fab4534e221043ccfe49d7f0accdf53ca0ffa64963faab508e86`。干净基线的正序、重复 prepare 和逆序移除通过。宿主机 hint 7、pad 33、HUD kit 47（含 hint，1 项原有忽略）、触控 102 项通过，arm64 iOS 编译、正式 IPA 验证和签名严格校验通过。最终 Mach-O 反汇编核对图标高度 10、坐标偏移 -1 和标记外伸 2.5；包内全部 236 个资源及编译嵌入的 144 张 PNG 与原始文件一致。按用户要求跳过模拟器，真机视觉验收待用户确认。

- Issue #31（2026-12-08）确认 Microsoft OAuth 虽申请 `offline_access`，旧实现却丢弃 `refresh_token`，只保存短期 Minecraft token。`ios/NCLRAuthSession` 统一交互登录和续期的 OAuth/Xbox/XSTS/Minecraft 交换；`NCLRAuth` 按账号在 Keychain 保存 `:microsoft-refresh` 和 `:microsoft-access`，先保存轮换结果再交换，使用账号 generation 阻止在途续期恢复已删除账号。续期入口为 `refreshAccount:completion:`；启动、账号切换、皮肤设置、首页和前台通知调用它。授权终态错误才清理续期凭据，其他失败保留。`scripts/test-auth-refresh.sh` 用 macOS NSURLProtocol 覆盖 JWT 边界、表单、轮换、完整交换和失败分类；UI 对象编译不编译引擎。游戏内会话仍为启动时固定，运行中替换 token 需要后续引擎侧工作。

## Java 模组导入边界（2026-12-10）

- Java 运行时接入：`scripts/ios-swift-support.sh` 在入口导入 `NCLRJavaRuntime.h` 且设置了 `NCLR_JAVA_RUNTIME_BUILD` 时编译 `ios/NCLRJavaRuntime.m`，并以 `-force_load` 链接 `images/static-libs/lib/{zero/libjvm,libjava,libzip,libnet,libnio,libjimage}.a` 与 libffi，加 `-export_dynamic`。`symbol_keeper.o` 只在一次性副本里用 `xcrun ar -d` 移除，原 Zero 构建目录不动。
- `scripts/stage-java-runtime.py` 把 Zero 的 `modules/{java.base,java.compiler,jdk.compiler,jdk.internal.opt,jdk.unsupported,jdk.zipfs}`、`conf`、`lib` 复制到 app 内 `lib/`，用宿主 JDK 26 编译 `NCLRBridge.jar`（含 `NCLRPlatformCompiler`），校验类库清单哈希与 classfile 版本 26。
- `NCLRJavaRuntimeStart` 先 `dlsym` 检查 JIMAGE/ZIP/JNI 库入口再创建 JVM，参数含 `-Xint -Xrs -Xshare:off`；创建线程随后 detach。iOS 只允许一次 JVM 创建，桥接侧用 `AtomicBool` 拒绝二次启动。

- JAR 导入使用 ios/NCLRJavaMods.m，UIKit 导入回调在后台执行 ZIP 校验，再回主线程刷新列表。HMOD 导入继续在主线程更新 Store。
- HMOD 使用 horizon-mods.txt 的开关，Java 模组使用独立的 NCLRJavaModsEnabled，避免相同 ID 混写。JAR 导入成功重置该 ID 为关闭状态。
- 导入阶段未修改 Rust 引擎和 Horizon overlay。正式 Fabric Loader、JVM 生命周期和 Rust 游戏事件桥接仍待实现，JAR 识别成功不可记录为游戏兼容成功。
- 导入回归执行 python3 scripts/test-java-import.py，IPA 验证还需 scripts/verify-launcher-ipa.sh。用户要求继续暂停真机测试。


## Java 模组桥接（2026-12-10，续）

- 复现链固定为三步：`scripts/prepare-horizon.sh` → `HORIZON_DIR=... python3 scripts/apply-nclrf.py` → `python3 scripts/prepare-java-bridge.py <tree>`。第三条接入固定版本的上游 crate（99e8ba8049）、iOS 补丁和引擎事件 hook，支持在同一准备树重复执行。
- iOS 仅由启动器创建 Zero；桥接在启动 Fabric 时查找进程导出的 `JNI_GetCreatedJavaVMs` 并附着。平台模组编译失败时，启动器给出 Fabric 失败原因。
- Fabric Loader 0.20.1、Mixin、ASM 打包在 `java-runtime/lib`，默认 Fabric API 在 `java-runtime/fabric-api`。Fabric 的目录发现指向空目录，带入本次启用的 JAR。启用单独导入的 Fabric API 时使用该版本。
- `scripts/java-mod-libraries.py` 从官方 26.3 元数据固定客户端与 54 个 Java 库。已有原版资源可独立补齐 Java 依赖。完整缓存经 SHA-1 和大小校验后支持离线加载。设备下载的客户端 JAR 不随 IPA 分发。运行 `bash scripts/test-resource-downloads.sh` 验证升级缓存、离线重用与损坏修复。
- 服务器 tick 协议通过 `horizon-client::java_server_tick` 传入在线玩家、加入离开和已发送聊天。广播、个人消息与动作栏文本在桥接锁外投递。仅 Java 启动模式启用事件通路；启动阶段写入 `Documents/logs/nclr-java.log`。
- 世界协议还传入玩家的 41 槽背包快照、破坏事件，并提供只读方块/光照/区块修订/区段状态。Java 返回的方块、掉落物、库存、饱食度、能力、规则、出生点和等级事件在桥接锁外交给现有引擎路径。破坏前回调会立刻应用模组动作，只有回调仍允许时引擎才继续破坏。
- HUD 的 blit 首次引用模组资源时，HorizonImageOps 从模组类路径读取纹理、裁出本次 UV 区域并发一次 base64 RGBA image 操作；后续帧复用稳定图像键。Rust 解析操作，保存图像并用 HudBatch::picture_rgba 叠加。AppleSkin 帧在宿主机生成 9×9 图标和两张 blit，设备显示仍待验收。
- 2026-12-10 HUD 帧不再只画文字与模组图片：fill/gradient/sprite/scissor/tooltip 和物品数量装饰都接上 HudBatch，未带 image 的 blit 用 GUI 图集的 sprite 按纹理路径和 UV 子区域绘制，位姿平移缩放作用于矩形与文字。因此模组界面和容器界面的背景、按钮、物品图标不再整批丢弃。准备树的 horizon-client 单元测试 `java_hud_ops_tests` 通过 3 项（路径映射、位姿、tooltip 文本）；上游固定版本的 lib test 目标另有三个与本次无关的编译错误，只在准备树临时修正，未进入产物。设备上的界面显示仍待验收，旋转的图片和文字尚未绘制。
- 2026-12-10 模组界面输入接通：`events::Action::ClientScreen` 经 `server_protocol` 变成 `JavaAction::ClientScreen`，引擎记录打开的界面并在打开/窗口变化时发送 `size`；`handle_window_event_inner` 在界面打开时先经 `java_screen_event` 把 move/press/release/drag/scroll/key/char 交给 `horizon_jvm::events::screen_input`，`gui_takes_touch` 同时把触摸当 GUI 点击。键盘只映射 Escape/Enter/Backspace/Tab/Space/Delete/Home/End/PageUp/PageDown/四个方向键的 SDL scancode 与 keycode，字母数字靠 `char` 事件输入。`java_screen_tests` 通过 2 项（尺寸 JSON、SDL 键码）。准备树必须从干净基线重建，因为 `horizon-jvm` 的 `server_protocol.rs` 变了。设备上点击、拖动和打字仍待验收，手柄与软键盘弹出尚未接。
- 2026-12-10 模组热键接通：`server_protocol` 安装 `set_key_bindings`，分别转发 `events::bound_keys()`（Java `boundKeys()`）和通过 JNI 调用的 `HorizonClient.mainPlayer()`；引擎在游戏进行中把命中绑定集合的按键以 `bind` JSON 送到该玩家，`sdl_key` 扩展到字母、数字、F1–F12、常用标点与编辑/方向键。键在引擎里不被吞掉，和 vanilla 的窗口一样同时交给游戏。准备树的 Java 编辑给 HorizonClient 加了 `mainPlayer()`，用 `serverPlayer(minecraft.player)`，单玩家时回退到唯一的镜像玩家。设备上热键触发仍待验收；手柄按键与鼠标按钮绑定尚未接。
- 2026-12-10 设备首次启动暴露两个静态运行时缺口：App 没有链接 `libverify.a`，HotSpot 通过进程查找的 `VerifyClassForMajorVersion` 为空，Mixin 校验抛 `VerifyError: Could not link verifier`；`ios-swift-support.sh` 现已 force_load 该库并靠 `-export_dynamic` 导出符号。移动版 Zero 镜像缺 `java.sql`，Gson 解析 Fabric API mixin 时链接 `java.sql.Time` 抛 `NoClassDefFoundError`；`stage-java-runtime.py` 从同版本宿主 JDK 的 jmods 提取 `java.sql` 与 `java.transaction.xa` 放入 `lib/modules`，运行时校验通过。设备上 Fabric 是否能越过 advancement mixin 仍待用户实测。
- 2026-12-10 缺类链已定位到 Mixin 自带的遮蔽 Gson：`sponge-mixin` 里的 `org/spongepowered/include/com/google/gson/internal/bind/TimeTypeAdapter` 直接引用 `java.sql.Time`。宿主机用 `java --limit-modules` 复现：不加载 `java.sql` 时该类抛 `NoClassDefFoundError: java/sql/Time`，加入后正常。运行时模块因此再补 `java.net.http`、`jdk.charsets`、`jdk.crypto.ec`、`java.xml.crypto`、`jdk.naming.dns`、`java.sql.rowset`；Java 失败弹窗新增「复制错误」，复制 `logs/nclr-java.log` 供粘贴完整原因链。
- 2026-12-10 宿主机近似设备验证：用桥接 JNI dylib 的 PinnedBoot、真实 client.jar、Fabric API、AppleSkin 与烟测模组，加 `--limit-modules` 限定为 App 的 23 个模块，Fabric Loader 加载 52 个模组、MixinExtras 初始化、Horizon 无头客户端启动并输出 `PINNED_FABRIC_CLIENT_BOOT_PASS 52`；不限制模块的对照组结果相同。注意 `pinned-args` 里的 asm/loader/mixin 不能再重复作为游戏库传入，否则会出现 Knot/App 双份类与 `loader constraint violation`，这是测试台问题，不是设备问题。设备上的真实启动仍待实测。
- 2026-12-10 同一条模块限制下又验证了设备独有的运行时编译路径：用 `NCLRPlatformCompiler` 编译准备树里的 `java/platform` 源码，类路径为真实 client.jar、54 个库、Fabric API、ASM/Mixin/Loader 与 horizon-bridge.jar，输出 `PLATFORM_COMPILE_OK`。这一步在宿主机上只验证类与模块齐备，Zero 解释器下的耗时仍未测。
- 2026-12-10 用 `devicectl` 只读查看已配对设备：iPhone 与 iPad 上安装的 NCLR 构建号都是 `202612081243`（12 月 8 日），早于全部 Java 运行时修复；当天构建为 `202612101216`。因此 Java 失败弹窗现在附带 `CFBundleVersion`，截图即可判断装的是不是新包。宿主机测试台跑出的 `logs/` 曾留在仓库根目录，使构建被标记 dirty；该目录已移到 `.local`。
- 2026-12-10 设备真机堆栈终于拿到：第一次 `Unsupported class file major version 72`，因为移动版 Zero 运行时其实是 JDK 28（`java.base` 是 major 72），而 App 内平台编译默认目标跟着运行时走；`NCLRPlatformCompiler` 已加 `--release 21`。第二次 `UnsatisfiedLinkError: no awt`，因为平台源码用 `ImageIO` 读 `ascii.png` 与模组纹理，iOS 运行时没有 AWT 原生库；新增纯 Java 的 `PngImage`（1/2/4/8-bit 灰度或调色板、8-bit RGB/GA/RGBA）替换了 HorizonClient、HorizonTextures、HorizonSprites、HorizonEntityRender 与 HorizonImageOps 的 ImageIO 读取。平台源码变化也顺带换掉 `.nclr-java/platform` 的缓存键，避免继续复用旧的 major-72 jar。
- 2026-12-10 的宿主机回归使用 Timber 1.0.19 原始 JAR。破坏一根原木后，模组读到测试树，请求移除上方 4 根原木并生成 4 个原木掉落；共 36 个动作。该证据来自 Mac 宿主机的真实 26.3 客户端和 Fabric，不构成设备或完整游戏验收。
- 尚缺：设备上 Fabric 在 Zero 解释执行下的实际启动结果；模组方块/物品/传送/菜单/GUI 尚未接回引擎；平台模组中依赖 LWJGL 的路径未在 iOS 验证。
- `tests/java/nclr-smoke` 与 `tests/java/build-smoke.py` 生成一个冒烟模组，世界打开时在聊天输出一行，用来在设备上一眼判断桥接是否打通。
