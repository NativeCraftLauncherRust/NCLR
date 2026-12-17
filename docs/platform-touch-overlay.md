# 平台浮层触控实验（iOS）

状态：**可行性分支** `feat/ios-platform-touch`，默认关闭，未在实机验证。
分支基于 `797ac66`（Horizon `69ab572` 的 NCLR 集成）；`NCLR-work` 中尚未提交的
Horizon `87f37a` 升级不在本分支内。

## 怎么打开

1. 用本分支按完整流程构建（`scripts/prepare-horizon.sh` +
   `scripts/apply-nclrf.py`，与 `.github/workflows/ios-build.yml` 一致）。
2. 在 Files 的 NCLR `Documents` 目录放一个空文件 `platform-touch.txt`。
3. 触控控制器选择 `touchpad`（keypad 模式不会启用本实验）。
4. 进入世界后，**世界场景**的触控按钮由 UIKit 浮层绘制并合成键鼠；菜单
   （背包/暂停/聊天）仍由引擎绘制和处理。删除 `platform-touch.txt` 后重启
   游戏即回到纯引擎触控。

启动器在进入游戏前设置环境变量 `HORIZON_IOS_PLATFORM_TOUCH=1`；引擎据此把
`touchpad` 的**世界场景**从自己的绘制/命中里去掉，但保留：

- 菜单场景的触控布局（背包、暂停、聊天）；
- 世界里的原生触摸通道：拖动视角、点击快捷栏、菜单指针；
- 引擎自带的常驻键盘按钮（安全区左上角）。

因此浮层故意**不绘制也不响应** `id = keyboard` 的控件记录，触摸该位置会作为
普通触摸转发给引擎，从而仍能打开系统键盘。

## 实现

### Shell（UIKit）

`ios/NCLRTouchpad.m` 末尾新增：

- `NCLRTouchpadLiveView`：继承启动器预览用的 `NCLRTouchpadCanvas`，复用同一套
  `touchpad.json` 记录（工厂控件 + 覆盖 + 自定义键）和贴图/九宫格绘制。
  - 命中记录：按下时按记录绑定发送键/鼠标；`trigger = hold` 做点按锁定，
    其余按按住/抬起处理；`keys` 组合按顺序按下、逆序释放。
  - `move` 记录：`dpad` 用 1/3 格阈值、`joystick` 用默认 0.16 死区合成 W/A/S/D。
  - 未命中记录的触摸（空白区域、键盘按钮位置）：通过 `horizon_ios_touch`
    转发到 winit，保持引擎的视角/快捷栏/菜单指针/键盘按钮路径。
  - 隐藏、取消、视图移除时释放所有合成键并清空修饰键。
- `NCLRPlatformTouchOverlay`：在游戏 `Winit` 窗口之上创建
  `windowLevel = UIWindowLevelNormal + 2` 的透明浮层窗口（不抢 key window）；
  引擎 `horizon_ios_menu_open()` 为真（标题、菜单、暂停、聊天、触摸设置面板）
  或 App 不在前台时隐藏；用 `CADisplayLink` 每帧刷新，输入心跳/设备刷新/
  窗口成为 key 也会补刷。

### 键鼠合成（Rust）

- `port/winit/src/platform_impl/ios/hardware_input.rs` 新增
  `send_platform_key(KeyCode, pressed)`：产出 `is_synthetic = true` 的
  `KeyboardInput`，所以不会把引擎切到键鼠模式；修饰键变化通过
  `ModifiersChanged` 发布。`release_platform_keys()` 用于丢指/取消。
- `port/winit/src/platform/ios.rs` 暴露同名公开函数。
- `port/horizon-ios/src/lib.rs` 新增 `horizon_ios_platform_key(name, pressed)`
  与 `horizon_ios_platform_release_keys()`。前者接受启动器触控布局里保存的
  键名/鼠标名（`W`、`Esc`、`MouseLeft`、`key.mouse.right`、`key.keyboard.*`
  等），经引擎自己的 `keybinds::key_code` 解析成物理键；未知名称返回 0。
  鼠标键复用已有 `send_mouse_button`。

### 引擎

`patches/ios-platform-touch.patch` 只改
`crates/horizon-client-render/src/touch/touchpad.rs`：

- 新增 `PLATFORM_TOUCH_ENV = "HORIZON_IOS_PLATFORM_TOUCH"`。
- `Profile` 增加 `platform_world`；加载触控配置时若变量存在，则仅把世界场景
  的 `layout()` 返回空布局，并把 `Settings.button_visibility` 全部设为
  `HIDDEN`（世界内建控件不再由引擎绘制/响应）。菜单布局、`KEYBOARD` 常驻按钮、
  原始触摸与世界手势都保持不变。
- 由 `scripts/apply-nclrf.py` 在 `0073` 之后应用。

## 已验证 / 未验证

已验证：

- `patches/ios-platform-touch.patch` 能对应用完 `0073` 的引擎正向/反向
  `git apply --check`。
- `scripts/apply-nclrf.py` 在当前准备树上跑通（包含新补丁）。
- 在全新的 `HORIZON_DIR` 上执行 `prepare-horizon.sh` 再执行
  `apply-nclrf.py` 全部成功，且新补丁出现在最终树中。
- 修改后的 winit fork 以独立 crate 方式通过
  `cargo check --lib --target aarch64-apple-ios`（新增的
  `send_platform_key` / `release_platform_keys` 在 iOS 目标下编译通过）。
- 2026-12-17 的 GitHub Actions `nclr-build` 运行
  [#49948575996](https://github.com/NativeCraftLauncherRust/NCLR/actions/runs/49948575996)
  在代码提交 `26f1c57` 上全流程通过：Xcode 27 / iPhoneOS 27.1 下
  `NCLRTouchpad.m` 以 `-fobjc-arc -O2` 编译、链接进 NCLR，未新增告警；
  static library、WASM smoke、两项回归和 IPA 打包均成功。生成的
  `NCLR-V2.0.1-unsigned.ipa` sha256 为
  `faea5bd6b52fa3d2a0cfd0d7991098d3054b96b29adfb2d976c6ad4b74330bf6`
  （artifact 67,331,533 字节）。
- 本机 Windows 没有 clang/iOS SDK，本地只做了 `rustfmt` 解析、括号配平和
  tree-sitter-objc 语法检查；完整的 Rust/ObjC 目标编译由上述 CI 验证。

未验证/未实现：

- CI 只证明可以编译和打包，**尚未在 iPhone/iPad 上实机运行**；浮层窗口层级、
  触摸转发坐标、键盘按钮点击、菜单切换时释放按键都依赖实机确认。
- 键位固定为 Minecraft 默认键（W/A/S/D、Space、Shift、Ctrl、E/T/Esc、F3/F5/F）。
  引擎里玩家改键后的绑定尚未查询，遇到改键会不正确；自定义键按记录里的名字走，
  不受此限制。
- 菜单/背包/暂停/聊天仍由引擎绘制和处理，不走浮层；`trigger = repeat`
  被当作按住处理；`swipe`/按住滑动转视角、双击潜行、连点频率、手持攻速/
  hitbox 等依赖引擎触控通道的语义尚未迁移到合成键路径。
- 摇杆由 W/A/S/D 合成，只有数字键盘式的全速/不动两档，没有引擎触控的模拟量
  与推到底疾跑；D-pad 和摇杆的锚点都取控件中心（引擎的像素 D-pad 和模拟
  摇杆语义更细）。
- 未处理硬件键鼠模式（外接键盘时浮层不会被隐藏）、`showInKeyboardMouseMode`
  逐键过滤、安全区偏移与 iPad 分屏；没有改键/宏/文字输入（文字仍走引擎的
  系统键盘按钮与 IME）。
- Android 未实现。

## 下一步（若要产品化）

1. 让引擎暴露当前场景（world/inventory/pause/chat）和玩家实际键位；浮层按场景
   切换并合成真实绑定，而不是默认键。
2. 把菜单场景也迁到浮层后，引擎只需提供“原始触摸 → 视角/菜单指针”的通道与
   显式键盘/IME 动作，不再保留整套触控绘制/命中。
3. 补齐 `trigger = repeat`、`swipe`、按住拖动穿透、`showInKeyboardMouseMode`
   与硬件模式自动隐藏。
4. 在 iOS 真机上验证后再决定是否把 `platform-touch.txt` 换成启动器设置项，
   以及是否把世界/菜单记录从 `touchpad.json` 拆出或复用。
