# 实现记忆

Last reviewed 2026-12-06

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
- 打包前先确认准备树里的 `crates/horizon-ios` 与 `third_party/winit` 是从当前仓库 `port/` 同步的；`.local/horizon` 可能早于 IME 导出（`horizon_ios_text_commit` / `horizon_ios_set_text_input_hooks`），直接用会链接失败。重复 prepare 会先反向移除 overlay，手工反向检查后必须恢复，否则下一次“already applied”判断会跳过新补丁。`scripts/build-launcher.sh` 的 manifest 只有 engine / ipa / sha256 / wasm_runtime_check 四项；`ios/build.sh` 是最终打 zip 的地方。
- v1 自定义按钮用可选的 `keys` 数组保存组合键，`key` 保存首个键值兼容单键读取。组合修饰键与实体键盘状态分别持有，游戏动作合并读取。多个触点共享相同键值时，由最后一个触点释放该键。
- 启动器通过 `HORIZON_IOS_TOUCH_CONTROLLER` 把当前选择交给引擎。首次启动迁移旧实验开关的选择及移动、交互选项，现有 keypad 布局保留原 JSON。陀螺仪和鼠标偏好迁移至 `NSUserDefaults`。
- `scripts/prepare-horizon.sh` 使用同一个有序列表应用和反向移除触控补丁。菜单补丁在分场景透明度补丁之前，疾跑补丁在触控配置补丁之后。
- iOS 基础补丁的菜单退出绘制走 `draw_menu_escape`。触控叠加补丁保留这个回退路径，并按当前键鼠模式控制菜单触控和触摸光标；独立 touchpad 布局由对应场景绘制。
- `touchpad-input-mode.patch` 将设备连接状态与键鼠模式分开。GameController 的实际输入进入键鼠模式，直接触摸先切换回触控，再执行命中和世界手势；持有的手指离开前禁止键鼠模式切换。UIKit 的间接指针触点由独立的鼠标输入路径处理。
- `ios/main_l1.m` 的触控桥由透明窗口的根视图直接接收手指和 Pencil 的多点触控。游戏窗口保留键盘焦点。触点按 ID 转发，抬起时移除。应用失去活跃状态、隐藏触控层或退出游戏时，取消仍按住的触点。虚拟鼠标手势同时接收拖动，视图及时收到按下和抬起事件。
- iOS 外接鼠标以游戏窗口所在 scene 的实际指针锁状态决定菜单光标。锁定时由位移更新引擎坐标，`ios-mouse-cursor-style.patch` 加载并居中绘制默认或自定义 PNG。未锁定时，UIKit 从游戏窗口或触控覆盖层提供绝对位置，点击前先更新位置。游戏视角经独立的相对位移接口输入，有焦点时可在等待锁定期间继续转动。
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
