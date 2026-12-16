# 实现：壳层原生视图键鼠合成器（第一切片）

- 日期：2026-12-17
- 分支：`feat/keymouse-synthesizer`（NCLR，基线 `4c8c2232bce5a4b5747a9ad27bc7ede143be61c0`）
- 对比基线：RML @ `df985b81054abb64158db4ff863d6705ee4cb4a8`
- 状态：**代码已落地并通过 Objective-C 编译检查与桌面单测；引擎 iOS 库与整包构建结果见 §8；未做真机验收。**

## 0. 方向与边界

对比完成后用户明确要求：**把 NCLR 的「键鼠合成器」放到壳层的原生视图里，像 RML 一样。**

因此本实现把**世界触控**的合成搬到 UIKit：

- 原生 `UIWindow` + `NCLRKeyMouseSynthView` 接管世界触摸；
- 原生视图用同一份 `touchpad.json` 布局确定按钮/摇杆几何，**不再使用引擎的 touchpad 触点状态机来决定世界输入**；
- 合成结果只发**标准键盘/鼠标事件**（以及引擎既有的 look 入口），由壳层 C ABI 注入；
- 引擎仍负责绘制 touchpad（视觉不重写）、菜单、IME、模组钩子与硬件键鼠；
- 菜单目前**仍走引擎既有路径**：原生宿主轮询 `horizon_ios_menu_open()`，菜单/文本打开时隐藏并 reset 合成器，让 raw touch 回到 winit/引擎。这是本轮第一切片的有意边界，不是疏漏。

## 1. 架构

```
                 世界（Screen::Playing、无菜单）                         菜单 / 标题 / IME
                 ============================================           ==========================
 UIKit 原始触摸                                                           UIKit 原始触摸
   └─ NCLRKeyMouseSynthWindow (UIWindowLevelNormal+2, 不抢 key)             └─ winit WinitUIView
       └─ NCLRKeyMouseSynthView (原生 UIView)                                 └─ 引擎既有 ios_menu_pointer /
           ├─ 读取 touchpad.json → 世界控件帧                                   route_touchpad_event / IME
           ├─ NCLRKeyMouseSynth（纯 UIKit-free 核心，可 Mac 单测）
           └─ NCLRKeyMouseSynthHost (事件出口)
                 ├─ horizon_ios_synthetic_key(usage, down, repeat)  ──┐
                 ├─ horizon_ios_synthetic_mouse_button(button, down) ──┤  winit WindowEvent
                 ├─ horizon_ios_hardware_mouse_position(x, y)        ──┤  （is_synthetic=true 的 key；
                 ├─ horizon_ios_add_motion(dx, dy) → look_turn       ──┤   mouse 走 iOS 世界免 capture 路径）
                 └─ horizon_ios_hardware_mouse_scroll(dx, dy)        ──┘
                                                                             ↓
                                              引擎既有 mapped_key_from_source / mouse_mapping / look_turn
```

菜单期间 `NCLRKeyMouseSynthHost` 轮询到 `horizon_ios_menu_open()==YES` 就：

1. `resetSynth`（把合成器仍按住的键/鼠标全部 release 并发送出去）；
2. 把 overlay window `hidden = YES`；
3. 原始触点回到 winit，走 NCLR 原有的菜单虚拟鼠标/触摸路径。

回到世界时（`horizon_ios_menu_open()==NO`，且已见过菜单）重新显示 overlay 并重读布局。
如果构建直接进世界，第一次看到 winit 窗口 2.5s 后也会启用。

## 2. 文件清单

### 新增（核心实现）

| 文件 | 职责 |
| --- | --- |
| `ios/NCLRKeyMouseSynth.h/.m` | **纯合成核心**（Foundation/CoreGraphics，无 UIKit）。读取世界行（id/frame/key/keys/trigger/swipe/repeatRate），维护触点、摇杆/D-pad、组合键顺序、tap/hold 锁存/repeat、swipe 视角、直触指针、每键/每鼠标键计数、reset；输出 `NCLRKeyMouseEvent`。 |
| `ios/NCLRKeyMouseSynthView.h/.m` | 原生 `UIView`：`touchesBegan/Moved/Ended/Cancelled` → 合成核心；`CADisplayLink` tick；绘制按下高亮、摇杆拇指；`debugHUD` 显示合成事件（默认关闭）；`drawsControlChrome` 仅给模拟器预览用。 |
| `ios/NCLRKeyMouseSynthHost.h/.m` | 宿主：找 winit 窗口、创建/显示 overlay window、轮询菜单与 IME/前后台生命周期、在 world/menu 间切换、加载 `touchpad.json`、把 `NCLRKeyMouseEvent` 发到 C ABI、以及 `disable-native-synth.txt` 开关。 |
| `tests/test_keymouse_synth.m` | 桌面 host 测试（12 组，66 个 CHECK）：tap/hold/repeat、组合键、多指所有权、摇杆/D-pad、swipe、直触、look/click/long-hold/cancel、键盘按钮、reset/replace/重复摇杆、键名映射。 |
| `tools/keymouse-synth-preview/` | 独立 UIKit 模拟器预览（真实 `NCLRKeyMouseSynthView` + 脚本化四指手势 + 事件 HUD），不接入游戏、不需要资源。`build-preview.sh` 可编译安装到已启动的 iPad Simulator 并截图。 |

### 修改

| 文件 | 修改 |
| --- | --- |
| `ios/NCLRTouchpad.h/.m` | 暴露 `NCLRTouchpadRuntimeWorldRecords(profile, viewport)`：返回世界布局行（含 `frame` NSValue，单位为 view 点）。原生视图与引擎使用同一份默认几何/profile。 |
| `ios/main_l1.m` | 游戏开始时若 `NCLRKeyMouseSynthEnabled()` 且控制器是 `touchpad`，启动宿主；`horizon_ios_run` 返回后停止。`NCLRNeedsTouchBridge()` 在原生合成器接管时关闭旧转发窗口，避免双发。 |
| `port/winit/src/platform_impl/ios/hardware_input.rs` | 新增 `send_synthetic_key(usage, pressed, repeat)`：与硬件键盘同一套 `physical_key`/`logical_key` 映射，但 `WindowEvent::KeyboardInput.is_synthetic = true`，不会切进硬件键盘/鼠标模式。 |
| `port/winit/src/platform/ios.rs` | 公开 `send_synthetic_key` 给 `horizon-ios`。 |
| `port/horizon-ios/src/lib.rs` | 新增 C ABI：`horizon_ios_synthetic_key`、`horizon_ios_synthetic_mouse_button`。鼠标位置/滚轮/look 复用既有 `horizon_ios_hardware_mouse_position`、`horizon_ios_hardware_mouse_scroll`、`horizon_ios_add_motion`。 |
| `scripts/ios-swift-support.sh` | `main_l1.m` import `NCLRKeyMouseSynthHost.h` 时编译并链接三个新 `.m`。 |
| `scripts/check-launcher-source.sh` | 确认新源文件存在。 |
| `scripts/build-launcher.sh` | manifest 记录新源文件与预览 harness。 |
| `scripts/verify-launcher-ipa.sh` | 若源引用宿主头，检查新 C ABI 与 ObjC 类进入二进制。 |

### 没有修改的引擎

**没有新增或改写 `patches/*.patch`。** 现有 HEAD 的引擎已经具备本切片需要的 sink：

- 世界 `MouseInput` 在 iOS 不要求先 `capture(true)`（`game.rs` 中 `if pressed && !self.captured && !cfg!(target_os = "ios")`），所以合成的左/右键会直接进入 `mouse_mapping`；
- 合成键带 `is_synthetic=true`，`ios_input` 不会把它们当成真实键盘；
- `horizon_ios_add_motion` 走既有 gyro/look_turn 通道；
- 引擎继续绘制 touchpad，因为 `HORIZON_IOS_TOUCH_CONTROLLER=touchpad` 没变；overlay 在 world 直接截获触摸，所以引擎触点状态机在 world 不再收到 raw touch。

## 3. 控件语义（第一切片）

| 控件 | 默认动作 | 说明 |
| --- | --- | --- |
| `move` | 摇杆/方向键 | `movement=joystick`：按相对中心偏移输出 W/S/A/D（0.35 死区）；`dpad`：四方向死区 0.22。方向键集合有变化只发差异 down/up |
| `jump` | Space | tap 按下/抬起 |
| `sneak` | Left Shift | 默认：D-pad 模式为 hold 锁存（再点释放、cancel 时若本次锁存则释放），摇杆模式为 tap |
| `sprint` | Left Ctrl | 默认 hold 锁存 |
| `attack` | 鼠标左键 | tap 按下/抬起 |
| `use` / `shield` | 鼠标右键 | tap 按下/抬起；`shield` 是按住右键 |
| `pause` | Escape | tap |
| `chat` | T | tap |
| `settings` | F1 | tap |
| `debug` | F3 | tap |
| `perspective` | F5 | tap |
| `inventory` | E | tap |
| `offhand` | F | tap |
| `keyboard` | 进入聊天/IME | 合成器发 `NCLRKeyMouseEventKeyboard`；宿主先发 T 的 key.click 打开聊天，随后菜单检测会隐藏 overlay，由既有 IME 完成输入（**不是引擎的 `toggle_keyboard_input` 直接调用；文本/快捷输入有限制**） |
| `escape`（菜单布局） | Escape | 菜单行由引擎处理；理论上若进入 world 记录仍是 Escape |
| 自定义 `key`/`keys` | HID 键/鼠标键/组合键 | `keys` 按顺序按、逆序放；支持鼠标左/右/中键名；`keyboard` 名字也识别 |
| `swipe` | 拖动控件时同时发 look 增量 | 行为对齐现有 `touchpad::Record.swipe`；非 swipe 控件拖出不发 look |
| 空白世界（crosshair 交互） | 拖动 → look；未移动且 <0.30s 抬起 → 左键 click；按住 ≥0.35s → 左键按下当帧，抬起释放 | 对齐现有 RML 世界手势（tap left / hold mine）；look 以点为单位由宿主换算成引擎的 180°/长边规则 |
| 空白世界（touch 交互） | 直接触碰：按下发 CursorMoved + 左键按下，移动发 CursorMoved，抬起左键释放 | 类似 RML VM-off 直触；在真实引擎中的行为待真机验证 |
| 第二根空白手指 | 暂无右键手势（保持第一切片的限制） | 后续再按 RML 第二指右键/双指 tap 扩展 |
| 第二根摇杆手指 | 被消费但不夺走第一根的方向/不会卡键 | 归 `NCLRKeyMouseSynth` 所有权测试覆盖 |

> `tap` / `hold` / `repeat` 语义来自当前 NCLR `touchpad-button-modes.patch`（`tap` 随按下/抬起，`hold` 点按锁存，`repeat` 以 `repeatRate` Hz 触发，初始 350ms），没有套用 RML 的 tap/hold 语义。默认 trigger 对内置 Sprint、D-pad 模式下的 Sneak 取 `hold`，其余 `tap`，与引擎的 `builtin_default_trigger` 对齐。
>
> 键名到 HID usage 的转换在 `NCLRKeyMouseSynth.m`（字母/数字/F1-F12/方向/修饰/标点/小键盘/鼠标键）。`apps` 的布局编辑器可选的全部键需要有 HID 映射；未覆盖的名字会被忽略（待补全表）。

## 4. 所有权与生命周期不变量

1. **按下/抬起平衡**：`_keyCounts` / `_mouseCounts` 按使用次数计数；多指按住同一个控件不会提前释放。`reset` 结束时为所有残留计数补释放（防御性兜底）。
2. **组合键顺序**：`keys` 顺序按下（修饰键由控件绑定顺序决定；例如 Ctrl+W -> `[0xE0, 0x1A]`），释放时用反序（先 W 后 Ctrl）。
3. **hold 锁存**：第一次触摸 -> down + 存 `_latched[control]`；同一控件再点 -> up 并移除锁存；`Cancel` 只在这次触摸造成了锁存时释放它（点按取消不误触发）；多指同时点同一控件不重复 toggle。
4. **窗口/模式切换**：
   - `horizon_ios_menu_open()==YES` → `resetSynth` 再隐藏 overlay；
   - IME 出现（`UIKeyboardWillShowNotification`）→ reset + 隐藏；
   - App resign/background → reset + 隐藏；
   - host 停止（`horizon_ios_run` 返回）→ reset + 隐藏；
   - 布局文件变化/尺寸变化 → `replaceControls` 先 reset（释放旧 layout 下的 held），再装新布局。
5. **触点归属**：`NCLRKeyMouseSynthView` 收到 `touchesBegan/Moved/Ended/Cancelled`（multipleTouchEnabled=YES）；未由合成器拥有的后续 move/end 被忽略；第二根 `move` 触点不抢方向也不泄漏。
6. **无丢释放的队列**：本切片不引入新的事件队列，所有事件在触摸回调或 display-link tick 里同步产出并同步送入 winit；不存在 RML Sunrise 256 容量丢最旧的问题。
7. **可观测**：`debugHUD` 在 overlay 上显示 "NATIVE KEY-MOUSE SYNTH • touches N" 与最近 8 条标准事件（key/鼠标/光标/look/wheel）；通过 `native-synth-debug.txt` 或 `NCLR_NATIVE_SYNTH_DEBUG=1` 启用。模拟器预览默认启用。

## 5. 原生事件出口

| `NCLRKeyMouseEvent` | C ABI / sink | 引擎看见的 |
| --- | --- | --- |
| Key (usage, down, repeat) | `horizon_ios_synthetic_key` → `winit::platform::ios::send_synthetic_key` | `WindowEvent::KeyboardInput{is_synthetic:true}` → `mapped_key...`（不切硬件键盘/鼠标模式） |
| MouseButton (0/1/2) | `horizon_ios_synthetic_mouse_button` → `winit::platform::ios::send_mouse_button` | `WindowEvent::MouseInput`；iOS 世界无需先 capture → `mouse_mapping` |
| MouseMove (view points) | `horizon_ios_hardware_mouse_position(x*scale, y*scale)` | `CursorMoved`（菜单/直触指针） |
| Look (view points) | `horizon_ios_add_motion` | `entry::take_ios_motion` → `look_turn`（仅 Playing/无 GUI）；按 180° 长边×sensitivity 换算，同引擎触摸 look 规则 |
| Scroll (行) | `horizon_ios_hardware_mouse_scroll(dx, dy)` | `MouseWheel` |
| Keyboard requested | host → T key down/up | 打开聊天，由既有菜单/IME 路径接续 |

**键名/Source 说明**：这些合成键进入引擎时走 `WindowEvent::KeyboardInput` 的普通 `Source::Keyboard` 路径；没有新增 `Source`。对纯触控玩家这就是唯一输入源；与实体键鼠同时使用时，引擎的 `HeldKeys` 共用 `Source::Keyboard` 位，而不是独立的 `Source::Touchpad`。这是本切片为了不改引擎而做的取舍，已在限制中列出；**如果要做严格的“虚拟键鼠 vs 实体键鼠”所有权，需要后续扩 Source 位宽/新增类型**（注意当前补丁链的 `Source` 已是 8 个、u8 位满，不能直接加）。

## 6. 开关与回退

- 默认开启（`NCLRKeyMouseSynthEnabled() == YES`），仅在 active touch controller 为 `touchpad` 时启动。
- 自动让路：检测到已启用的 TouchController 模组，或连接了实体键盘/鼠标时，不启动/隐藏原生 overlay，让 raw touch 回到引擎既有路径（保护模组认领和硬件键鼠路径）。
- 回退（不重编）：
  - `Documents/disable-native-synth.txt`（文件存在）；
  - 环境变量 `NCLR_NATIVE_KEYMOUSE_SYNTH=0`；
  - 触控控制器选 `keypad`（该路径本轮仍由引擎合成）。
- 关闭时：旧 touch bridge 标志恢复按原规则；overlay 不创建；world raw touch 回到引擎原有 `touchpad_contact` 路径。
- 回退不删除/改变用户 `touchpad.json` 或 `keymap.json`。

## 7. 代码走查要点（评审请重点看）

1. `NCLRKeyMouseSynth.m` 的 `removeContact`、`cancelControlContact`、`reset`、`replaceControls` 是否处处释放计数/锁存/摇杆/直触。
2. `NCLRKeyMouseSynthHost.timerFired` 的 `menuOpen` 判断与 `flushAndHide` 顺序（先 reset 发 up，再隐藏）；在 UIKit 触摸回调中隐藏 window 是否会导致 touchesCancelled（会，但 reset 已清状态，重复 end 会被忽略）。
3. `NCLRKeyMouseSynthHost.installOverlayForWindow` 创建 `UIWindow` 不抢 key（`canBecomeKeyWindow=NO`），winit 仍是 key window；`horizon_ios_menu_open()` 轮询间隔 80ms。
4. 新 `UIWindow` 在 `windowScene` 上是否始终高于 winit 窗口而低于键盘/系统弹窗；实测如出现焦点问题需真机/模拟器补测。
5. `NCLRKeyMouseSynthView.drawRect` 仅用 `pressedControlIdentifiers` 与 `joystickThumbPoint` 画覆盖高亮；不重绘引擎的控件美术。
6. `NCLRKeyMouseSynthHost` 的 `horizon_ios_menu_open` / `NCLRKeyMouseSynthEnabled` 等符号来自 horizon-ios 静态库；`NCLRKeyMouseSynthEnabled` 在宿主 `.m`。

## 8. 验证记录

### 8.1 已执行

| 项目 | 命令/位置 | 结果 |
| --- | --- | --- |
| 纯合成核心 host 单测 | `clang -fobjc-arc -O1 ... tests/test_keymouse_synth.m ios/NCLRKeyMouseSynth.m` → 运行二进制 | **PASSED**；12 组/66 CHECK；0 failures |
| Launcher ObjC/Swift 编译检查 | `bash scripts/check-launcher-source.sh --compile` | **通过**：`UI object compilation passed: arm64-apple-ios15.0`，`source check passed`（含新 synth/view/host 对象；既有 Swift/deprecated 警告未新增错误） |
| 模拟器预览 | `bash tools/keymouse-synth-preview/build-preview.sh /tmp/nclr-native-synth-preview.png` | 编译、安装、启动、截图成功；见 `docs/input-synthesis/native-synth-preview.png` |
| 引擎 iOS 库构建 | `cargo +1.100.0 build -p horizon-ios --target aarch64-apple-ios --profile fast`（`HORIZON_DIR=.local/horizon-keymouse`，干净 prepare + apply-nclrf；全量约 12 分钟后增量 3.27s） | **通过**：`libhorizon_ios.a` 434 MB；`nm` 确认 `_horizon_ios_synthetic_key`、`_horizon_ios_synthetic_mouse_button`、`_horizon_ios_menu_open`、`_horizon_ios_add_motion` 均在 |
| 整包链接/IPA | `bash scripts/build-launcher.sh`（`PROFILE=fast`、`BUILD_NUMBER=2026121704`、`IPA_NAME=NCLR-native-keymouse-synth-20261217.ipa`；在 commit `6532e1f2` 的干净工作树上重编） | **通过**：`dist/native-keymouse-synth-20261217/NCLR-native-keymouse-synth-20261217.ipa`，85,061,600 字节，SHA-256 `5f2e09ed30f3385cfbb057efacf32f9cf6440e9803cd851dde1dad2c23960b3c`；manifest `commit=6532e1f2a7090f62b9d4d0c867644713815011c5`、`dirty=false`，`built_at=2026-12-16T18:15:41Z` |
| IPA 验证 | `scripts/verify-launcher-ipa.sh`（由 `build-launcher.sh` 自动调用） | **通过**：WASM、source、codesign/zip、SwiftUI 侧栏、新 C ABI/ObjC 类检查；`artifact check passed`。IPA 为 ad-hoc unsigned，不是已签名安装包；**未装真机** |
| 真机 | — | **未测** |

### 8.2 模拟器预览画面说明了什么

`docs/input-synthesis/native-synth-preview.png` 是 iPad Pro 11-inch（M4）模拟器、iOS 18.6 上，独立预览 harness 运行 `NCLRKeyMouseSynthView` 的画面：

- 顶栏 HUD：`NATIVE KEY-MOUSE SYNTH • touches 4`，最近事件 `KEY ↓ W`、`KEY ↓ D`、`KEY ↓ Space`、`MOUSE ↓ L`、`LOOK +36.0, -14.0` 等；
- `MOVE` 盘显示被按下（蓝边/填充）且拇指在右上、`JUMP`/`ATTACK` 高亮；
- 它证明的是**原生 UIView 的触摸状态机与事件输出**在模拟器里工作、HUD 显示的键鼠事件来自同一合成核心。它**不是游戏画面**，也没有经过引擎/真机。

### 8.3 未验证（必须如实保留）

- 真实 iPhone/iPad 上的触摸手感、延迟、方向（look/pitch 符号）、旋转、安全区/刘海、Apple 手势条；
- 引擎消费合成事件后的实际战斗/行走/进入菜单效果；
- 菜单/标题/IME/touch controller mod/外接键鼠/手柄的实际切换与不粘键；
- 应用退后台、来电、窗口失焦、热插拔；
- 性能/内存/掉帧；
- IPA 在真机上的安装、启动与运行行为（新符号已由 `nm` 确认在包内，但未安装）。

> 收敛（2026-12-17 02:15 +08:00）：库构建/IPA 链接及自动验证已通过（见 §8.1 上表）；新符号已由 `nm` 与 verify 脚本确认，**但真机安装、触控/菜单/外设/性能仍未验证**。最终 IPA 已从干净 commit `6532e1f2`（包含硬件/TouchController 自动让路）重建（manifest `dirty=false`）；后续仅追加 docs/evidence 记录，不再改运行时代码。

## 9. 已知限制与下一步

1. **菜单/虚拟鼠标仍走引擎**（不是壳层）；overlay 在 `menu_open` 时隐藏。下一步：把 `ios_menu_pointer` + `NCLRMenuWheel` 也搬进原生视图，替换现有菜单 pointer 路径，避免两套滚轮/指针。
2. **仅接管 `touchpad`**；`keypad` 与 pixel touch world 仍是引擎。TouchController hmod 的 `touch_input` 无法与原生 overlay 同时工作，因此检测到启用的 TouchController 模组时自动回退旧路径；完整兼容（把 claim 协议前移到原生层）留待后续。实体键盘/鼠标连接时同样自动回退旧路径。
3. **键鼠 Source** 走 `Source::Keyboard`；实体键盘/鼠标连接时宿主自动回退旧路径，因此当前不会与原生合成器同时活动。若未来要并行，需新增独立的 `Source::Synth` 位（注意当前 8 个 Source 已把 u8 位占满）。另外，合成修饰键（Ctrl/Shift）会作为 `KeyCode` 进入 `physical_keys`，但没有 broadcast `WindowEvent::ModifiersChanged`：依赖 `self.modifiers` 的 Ctrl 组合（如 Ctrl+Q 整堆丢弃）在未接实体键盘时可能不生效；Shift 的 `has_shift_down` 会从 `physical_keys` 看到。此限制尚未真机验证/修复，是在 winit 增加 `ModifiersChanged` 或让引擎把 synthetic 键计入 modifier word 的后续项。
4. **touch 交互**的空白直触走 CursorMoved + 左键，能否在真实引擎里达到 NCLR 原先的“点哪里打哪里”未验证；`crosshair` 交互预期较接近 RML。
5. **无第二指右键/双指 tap**；RML 的菜单 L/R 按钮、双指手势等留给菜单迁移阶段。
6. 键名到 HID 表目前覆盖主要键位；自定义布局中未覆盖的名字会被跳过（需要完善映射并以测试列出）。
7. 布局是引擎绘制的；原生 view 只在按下时画高亮，不改变控件美术/编辑器。若拖拽/修改 `touchpad.json`，host 以 mtime/size 重新加载（多次初始化 profile，性能待优化）。
8. `NCLRKeyMouseSynthHost` 80ms 轮询菜单是“第一切片”的折中；更稳的方案是由引擎在模式改变时主动通知壳层，或让原生 view 使用引擎同样的事件源。

## 10. 复现命令

```sh
# host tests
cd /Users/kexin/Documents/ChatGPT/NCLR
clang -fobjc-arc -O1 -Wall -Wextra -Wno-unused-parameter \
  -framework Foundation -framework CoreGraphics \
  tests/test_keymouse_synth.m ios/NCLRKeyMouseSynth.m -o /tmp/test_keymouse_synth
/tmp/test_keymouse_synth

# launcher source types check (does not build engine)
bash scripts/check-launcher-source.sh --compile

# simulator preview + screenshot
bash tools/keymouse-synth-preview/build-preview.sh /tmp/nclr-native-synth-preview.png
```

干净引擎构建（准备 + NCLRF）：

```sh
HORIZON_DIR="$PWD/.local/horizon-keymouse" bash scripts/prepare-horizon.sh
HORIZON_DIR="$PWD/.local/horizon-keymouse" python3 scripts/apply-nclrf.py
# then cargo +1.100.0 build -p horizon-ios --target aarch64-apple-ios --profile fast
```

> 不要把 `.local/horizon` 或本分支创建的 `.local/horizon-keymouse` 当作可提交的源码；它们是构建树。补丁源仍是 `patches/`、`port/`、`ios/`。
