# 平台浮层触控实验（iOS）

状态：**可行性分支** `feat/ios-platform-touch`，默认关闭，未在实机验证。
分支基于 `797ac66`（Horizon `69ab572` 的 NCLR 集成）；`NCLR-work` 中尚未提交的
Horizon `87f37a` 升级不在本分支内。

## 怎么打开

1. 用本分支按完整流程构建（`scripts/prepare-horizon.sh` +
   `scripts/apply-nclrf.py`，与 `.github/workflows/ios-build.yml` 一致）。
2. 在 Files 的 NCLR `Documents` 目录放一个空文件 `platform-touch.txt`。
3. 触控控制器选择 `touchpad`（keypad 模式不会启用本实验）。
4. 启动游戏后，touchpad 的四个场景——**世界、背包（含创造模式物品栏）、暂停菜单、
   聊天界面**——的触控按钮全部由 UIKit 浮层绘制并处理；其余界面（标题、设置、对话框、
   书、告示牌、触摸设置面板等）浮层隐藏，仍由引擎原有 UI 处理和绘制。
   删除 `platform-touch.txt` 后重启游戏即回到纯引擎触控。

启动器在进入游戏前设置环境变量 `HORIZON_IOS_PLATFORM_TOUCH=1`；引擎据此把
touchpad 的**所有场景布局**和世界内建按钮从自己的绘制/命中里去掉，但保留：

- 原始触摸通道：世界视角、快捷栏点击、菜单指针、物品栏长按分堆；
- 菜单/对话框里引擎原有的键盘按钮（浮层隐藏的非 touchpad 界面）；
- 显式的系统键盘动作（浮层上的键盘控件会请求它）。

世界的常驻键盘按钮仍由引擎绘制（它跟随窗口安全区定位），浮层在世界场景过滤掉
`id = keyboard` 的记录并把该区域触摸转发给引擎。菜单/聊天没有这个引擎按钮，浮层会
绘制菜单布局里的 `keyboard` 控件；这类控件不再合成键盘按键，而是请求引擎在下一帧执行
`toggle_keyboard_input()`：世界内打开聊天并弹出键盘，菜单/聊天中则切换系统键盘。

## 实现

### Shell（UIKit）

`ios/NCLRTouchpad.m` 末尾新增：

- `NCLRTouchpadLiveView`：继承启动器预览用的 `NCLRTouchpadCanvas`，复用同一套
  `touchpad.json` 记录（工厂控件 + 覆盖 + 自定义键）和贴图/九宫格绘制。
  - 当前场景由 `horizon_ios_touch_scene()` 决定；场景切换时先释放所有按键/转发触摸，
    再换布局。
  - 命中记录：按下时按记录绑定发送键/鼠标或请求键盘动作；`trigger = hold` 做点按
    锁定，其余按按住/抬起处理；`keys` 组合按顺序按下、逆序释放。
  - `move` 记录：`dpad` 用 1/3 格阈值、`joystick` 用默认 0.16 死区合成 W/A/S/D。
  - 世界场景过滤 `keyboard` 记录（留给引擎的安全区按钮）；菜单场景绘制并处理布局
    里的键盘/关闭等控件。
  - 未命中记录的触摸（空白区域）：通过 `horizon_ios_touch` 转发到 winit，保持引擎的
    视角、快捷栏、菜单指针和物品栏长按路径。
  - 隐藏、取消、场景切换、视图移除时释放所有合成键并清空修饰键。
- `NCLRPlatformTouchOverlay`：在游戏 `Winit` 窗口之上创建
  `windowLevel = UIWindowLevelNormal + 2` 的透明浮层窗口（不抢 key window）；
  按 `horizon_ios_touch_scene()` 非 0 且 App 在前台显示；用 `CADisplayLink` 每帧
  刷新，输入心跳/设备刷新/窗口成为 key 也会补刷。

### 键鼠合成与引擎动作（Rust）

- `port/winit/src/platform_impl/ios/hardware_input.rs` 新增
  `send_platform_key(KeyCode, pressed)`：产出 `is_synthetic = true` 的
  `KeyboardInput`，所以不会把引擎切到键鼠模式；修饰键变化通过
  `ModifiersChanged` 发布。`release_platform_keys()` 用于丢指/取消。
- `port/winit/src/platform/ios.rs` 暴露同名公开函数。
- `port/horizon-ios/src/lib.rs` 新增：
  - `horizon_ios_platform_key(name, pressed)` / `horizon_ios_platform_release_keys()`：
    接受启动器保存的键名/鼠标名（`W`、`Esc`、`MouseLeft`、`key.mouse.right`、
    `key.keyboard.*` 等），经引擎自己的 `keybinds::key_code` 解析成物理键；鼠标键复用
    `send_mouse_button`。`keyboard` 不是键：按下时设置引擎键盘请求，抬起无动作。
  - `horizon_ios_touch_scene()`：返回当前 touchpad 场景（0 隐藏、1 世界、
    2 背包、3 暂停、4 聊天），由引擎每帧在 `RedrawRequested` 中发布。

### 引擎

`patches/ios-platform-touch.patch` 改四个文件：

- `crates/horizon-client-render/src/touch/touchpad.rs`：
  - 新增 `PLATFORM_TOUCH_ENV = "HORIZON_IOS_PLATFORM_TOUCH"`。
  - `Profile` 增加 `platform_overlay`；环境变量存在时所有场景的 `layout()` 返回空
    布局，`Settings.button_visibility` 全部设为 `HIDDEN`。
- `crates/horizon-client/src/game/interface/pointer_capture.rs`：
  - 新增 `ios_touch_scene()`，用引擎自己的 `active_touchpad_context()` 计算浮层场景；
    标题、对话框、设置/书/告示牌、触摸设置面板、未聚焦窗口都返回 0。
- `crates/horizon-client/src/entry.rs`：
  - 新增 touchpad 场景状态与键盘动作请求（`set_ios_touch_scene` /
    `ios_touch_scene` / `request_ios_platform_keyboard` / `take_ios_platform_keyboard`）。
- `crates/horizon-client/src/game.rs`：
  - `RedrawRequested` 中发布当前场景，并消费一次键盘请求调用
    `toggle_keyboard_input()`。

补丁由 `scripts/apply-nclrf.py` 在 `0073` 之后应用。

## 已验证 / 未验证

已验证（截至当前分支）：

- `patches/ios-platform-touch.patch` 能对应用完 `0073` 的引擎正向/反向
  `git apply --check`；`scripts/apply-nclrf.py` 在全新 `HORIZON_DIR` 上跑通。
- 修改后的 winit fork 以独立 crate 方式通过
  `cargo check --lib --target aarch64-apple-ios`。
- 2026-12-17 的 GitHub Actions `nclr-build` 运行
  [#49948575996](https://github.com/NativeCraftLauncherRust/NCLR/actions/runs/49948575996)
  在初版（仅世界场景，提交 `26f1c57`）上全流程通过：Xcode 27 / iPhoneOS 27.1 下
  `NCLRTouchpad.m` 编译、链接进 NCLR，static library、WASM smoke、两项回归和 IPA
  打包均成功。
- 本机 Windows 没有 clang/iOS SDK，本地只做了 `rustfmt` 解析、括号配平和
  tree-sitter-objc 语法检查；完整的 Rust/ObjC 目标编译由 CI 验证。

未验证/未实现：

- **尚未在 iPhone/iPad 上实机运行**；浮层窗口层级、触摸转发坐标、菜单切换时的按键
  释放、系统键盘弹出/收起都依赖实机确认。
- 键位固定为 Minecraft 默认键（W/A/S/D、Space、Shift、Ctrl、E/T/Esc、F3/F5/F）。
  引擎里玩家改键后的绑定尚未查询，遇到改键会不正确；自定义键按记录里的名字走，
  不受此限制。
- 标题、设置、对话框、书、告示牌等非 touchpad 场景仍走引擎原有 UI；`trigger =
  repeat` 在浮层上被当作按住处理；`swipe`/按住滑动转视角、双击潜行、连点频率、
  手持攻速/hitbox/look damping 等依赖引擎触控通道的语义尚未迁移到合成键路径。
- 摇杆由 W/A/S/D 合成，只有数字键盘式的全速/不动两档，没有引擎触控的模拟量
  与推到底疾跑；D-pad 和摇杆的锚点都取控件中心（引擎的像素 D-pad 和模拟
  摇杆语义更细）。
- 调试三指/F3 切换器仍由引擎的触控通道触发，浮层合成的 F3 设置不了
  `touchpad_debug_modifier`；该组合在浮层模式下可能不可用。
- 世界常驻键盘按钮仍是引擎绘制；菜单/聊天键盘由浮层控制。未处理硬件键鼠模式
  （外接键盘时浮层不会被隐藏）、`showInKeyboardMouseMode`
  逐键过滤、安全区偏移与 iPad 分屏；没有改键/宏/文字输入（文字仍走引擎的系统
  键盘与 IME）。
- Android 未实现。

## 下一步（若要产品化）

1. 让引擎暴露玩家实际键位；浮层按场景合成真实绑定，而不是默认键。
2. 补齐 `trigger = repeat`、`swipe`、按住拖动穿透、`showInKeyboardMouseMode`
   与硬件模式自动隐藏，并让调试切换器/双击潜行等引擎语义动作有显式接口。
3. 把标题、设置、对话框等非 touchpad 界面也纳入浮层（或明确保留为引擎 UI），
   并按场景刷新 `touchpad.json`，不要求重启。
4. 在 iOS 真机上验证后再决定是否把 `platform-touch.txt` 换成启动器设置项，
   以及是否把世界/菜单记录从 `touchpad.json` 拆出或复用。
