# RML × NCLR 键鼠 / 触控合成对比

- 对比日期：2026-12-17
- RML：`Gsjsjzhznsz/Rust-Minecraft-Launcher`（Quartz）@ `df985b81054abb64158db4ff863d6705ee4cb4a8`
- NCLR：`NativeCraftLauncherRust/NCLR` @ `4c8c2232bce5a4b5747a9ad27bc7ede143be61c0`（`feat/keymouse-synthesizer` 的基线）
- 证据：RML 见 [rml-evidence.md](rml-evidence.md)，NCLR 见 [nclr-evidence.md](nclr-evidence.md)。本文只做归纳、判断与目标输入，不重复全部行号。
- 局限：RML 是浅克隆（只有当前 commit），`third_party/sunrise` 未检出；NCLR 的触控主要在 `patches/`，`.local/horizon` 与 `crates/horizon-client-render/src/touch/` 都是落后快照。**全部移动端“可用”判断均为静态证据，未做真机验证。**

> **方向更新（2026-12-17，用户裁决）**：本文第 1–5 节保留对比阶段的原始判断，其中“推荐只放引擎侧”的建议已被用户明确覆盖——用户要求把 NCLR 的键鼠合成器放在**壳层原生视图**里，像 RML 一样。最终目标和当前实现以 [goal.md](goal.md) / [implementation.md](implementation.md) 为准；本文的对照证据仍然有效。

## 1. 先给结论

### 1.1 “RML 的键鼠合成器”是什么

它**不是**一个叫 `KeyMouseSynthesizer` 的组件。实际是：

1. `quartz-core::controls` 声明式布局（key/mouse/scroll/special/joystick/drawer，多动作、图层、toggle、passThrough 等）；
2. `control_import` + `control_runtime` 把 Pojav/FCL/ZL2/Prisma 的原始布局保留下来，并按真机视口/安全区求值；
3. iOS/Android 原生控件层（`QuartzControlsOverlay.m` / `GameControls.kt`）把触控变成**虚拟键、鼠标键、滚轮、摇杆 WASD、视角增量**；
4. 触摸/虚拟鼠标层（`QuartzSunriseUi.m` / `QuartzIosBridge.m` / `GameView.kt` / `SunriseGameView.kt`）把手指变成光标、左/右键、滚轮、视角；
5. 注入层：Sunrise 的 `sunrise_embed_*` C ABI → `sunrise-embed` 的 256 项队列 → 引擎线程 → `PointerRouter` / `EmbeddedGame`；Java 线走 `quartz_bridge_send_*`。

`quartz-core::inputbus`（`InputEvent`、`VirtualCursor`）看起来最像“统一输入协议”，但它**全仓没有生产调用方**，只有 5 个单测。RML 的“合成器”实际上由 **iOS/Android 各两套原生状态机** 拼成，这也是它最大的问题来源。

### 1.2 NCLR 现在是什么

NCLR 的现役触控**已经是引擎内的合成**，不是壳层合成：

- UIKit/winit 只送原始 `WindowEvent::Touch`；登录后/游戏内多数逻辑在 `horizon-client`。
- touchpad 的 `Profile` / `Contacts`（`patches/touchpad-layout.patch`）产出 `Edge`；
- `pointer_capture.rs` 的 `apply_touchpad_edges` → `set_touchpad_input`；
- 再走 `mapped_key_from_source(..., Source::Touchpad)` / `mouse_mapping` / `look_turn`；
- `HeldKeys` 用**位掩码**记录每个键由哪些 Source 持有（Keyboard/Pad/Touchpad/Agent/Mod），其他设备还按着时不会误发 key-up；
- 菜单虚拟鼠标由 `ios_menu_pointer.rs` 的纯状态机产生 `Cursor/Button/Wheel` 动作；外接键鼠走 winit 的 `UIKey`/`GCMouse`；TouchController hmod 还有 `native_touch_input` 的触点认领钩子。

所以 NCLR **不需要“从零造一个键鼠合成器”**；它需要的是把已经存在的多个触控出口、Source 语义和上下文规则收拢到一个可测试的派发边界。相比 RML，NCLR 在**每源所有权、外接键鼠、手柄、TouchController 模组接入**上反而更完整；RML 在**声明式动作模型、通用布局导入、view 内的虚拟鼠标手势**上更成熟。

### 1.3 目标应该怎么定

对比阶段曾判断“最稳妥的是只在引擎侧统一，不在壳层再写一套合成器”，理由是不想复制 RML 的 4 份原生状态机、也担心壳层看不到 Screen/mod/IME。**用户选择推翻这个稳妥方案**：要把合成器真正放到**壳层原生视图**里（RML 的做法），并且接受改动大。落地时保留了对比里可取的部分：

- **一份**原生视图/状态机（不是 RML 的四份），按 NCLR `touchpad.json` 世界行合成；纯核心无 UIKit，可在 Mac 单测；
- 原生 view 只发标准键鼠/look 事件，**不复制**引擎所有权的最终裁决；引擎的 `HeldKeys`/映射/sink 仍是下游；
- 菜单/IME 暂走引擎，宿主在模式变化时 reset+隐藏 overlay，避免一开始就重写整个菜单；
- 先用独立模拟器预览展示视图/合成效果，再逐步把菜单、keypad、模组和外设迁移。

新的目标与验收矩阵见 [goal.md](goal.md)；已实现的文件/不变量见 [implementation.md](implementation.md)。

## 2. 架构对照

```
RML（实际生产链路）

 Pojav/FCL/ZL2/Prisma 原始 JSON
        │ control_import（raw_payload 保留）
        ▼
 ControlLayout/ControlButton/ControlAction ── control_runtime（按视口+安全区求值）
        │                                   │
        ▼                                   ▼
 iOS QuartzControlsOverlay            Android GameControls
   q_ios_send_key/mouse/scroll          GameIpc.key/mouse/scroll
        │    ┌─ sunriseMode=NO → quartz_bridge_send_*（Java/GLFW）
        │    └─ sunriseMode=YES → dlsym sunrise_embed_*
        ▼
 QuartzSunriseUi / QuartzIosBridge      GameView / SunriseGameView
（触摸 → 虚拟鼠标 / 直触 / grab）
        │
        ▼
 sunrise-embed 全局 256 队列（满则丢最旧）→ 引擎线程 drain → PointerRouter → EmbeddedGame
 quartz-bridge（iOS pump 消费后丢弃；Android JNI 直调）
```

```
NCLR（当前 HEAD，按 patches 正序叠加）

 UIKit touch / UIKey / GCMouse / GCController / TouchController hmod
        │ winit WindowEvent::{Touch, KeyboardInput, CursorMoved, MouseInput, MouseWheel}
        ▼
 loading_screen.rs（触摸分支顺序：hmod cancel / menu pointer / touchpad / pad/pixel / menu mouse）
        ├─ ios_menu_pointer（菜单相对光标 + L/R + 滚轮）→ 合成 WindowEvent → handle_window_event_inner
        ├─ touchpad::Contacts → Edge → pointer_capture::apply_touchpad_edges
        │      └─ set_touchpad_input → mapped_key_from_source / mouse_mapping / handle_window_event_inner / look_turn
        └─ keypad/pixel: TouchControls::update → key_events → apply_touch_key_events
               → mapped_key(..., Source::Pad) / mouse_mapping(..., Source::Pad) / touch_attack_down
        ▼
 horizon-client-input::HeldKeys（Source 位掩码）、toggle_held_elsewhere、mouse_mapping_held_elsewhere
```

两者最本质的差异：

- **RML 把“合成”放在原生视图/壳层**，所以能看到丰富的 UIKit 手势，但看不到 NCLR 引擎里的 Screen/IME/模组认领/多源所有权；于是只能靠每端各写一份状态机。
- **NCLR 把“合成”放在引擎**，能拿到正确上下文并有 Source 所有权，但状态与出口分散在 touchpad/pointer_capture/play_input/menu pointer/shell 几个地方，容易出现语义漂移与竞态。

## 3. 逐项对比

| 维度 | RML（Quartz） | NCLR（main） | 判断 |
| --- | --- | --- | --- |
| **声明式布局** | `ControlLayout`/`ControlButton`/`ControlAction`（key/mouse/scroll/send_text/toggle_layers/special；多动作、long/double、toggle、passThrough、swipeable、图层、摇杆 forwardLock）。36 键默认布局 | `touchpad.json` 4 场景（World/Inventory/Pause/Chat）+ 内建/自定义、`Binding::Single/Combo`、trigger；keypad 另有 `keymap.json` 模型；shell `NCLRTouchpad.m` 与引擎各自维护默认几何 | RML 的模型更统一、可导入；NCLR 的引擎内 touchpad 更贴合游戏场景。**借鉴 RML 模型，保留 NCLR 场景语义** |
| **导入与视口** | Pojav/Prisma/FCL/ZL2 原始 JSON 无损保留（`raw_payload`），真机视口/安全区动态求值；有纯函数测试 | 无通用第三方布局导入；布局由 `touchpad.json` / `keymap.json` 手工/编辑器维护；shell 与引擎两份解析 | RML 明显领先；列为后续 M3，不阻塞核心统一 |
| **触摸 → 键鼠** | iOS/Android overlay 直接发 GLFW 数字键码 / Sunrise 键名、鼠标 0/1/2、滚轮、视角；Java/Sunrise 两线分叉 | 引擎 `Edge` → `mapped_key_from_source` / `mouse_mapping` / `look_turn`；`Delivery.swipe`、`Edge::Modifier`、hmod 钩子都在这一层 | NCLR 的路径更短且能走 `Source` 所有权；**以它为主**，不把 RML 的两套 ABI 引入 |
| **每源所有权** | 每 view 自己维护 toggle/sprint/layer 等状态；`PointerRouter` 只记 primary/down；Sunrise 队列无源信息 | `HeldKeys` 位掩码 + `Source`；`toggle_held_elsewhere` / `mouse_mapping_held_elsewhere`；但 keypad 用 `Source::Pad`，左键另有 `touch_attack_down` latch | NCLR 领先，但语义已现分裂；统一时应复用并补齐，不另造一套 |
| **菜单虚拟鼠标** | iOS Sunrise：相对拖动、轻点左键、双击按住拖动、长按右键、双指滚轮、双指轻点右键；15fps 轮询 grabbed；iOS Java 版本缺长按右键 | 引擎 `ios_menu_pointer`：相对拖动、轻点左键、长按 500ms 右键、双指滚轮、可配置 L/R 按钮；虚拟鼠标关闭时由 `NCLRMenuWheel`（UIPan）补滚动 | NCLR 基础已好；RML 有可借鉴的手势（双击拖拽、双指轻点右键）；但 NCLR 有 L/R 配置，不可直接替换。两套滚轮路径应合一 |
| **直触 / world 视角** | iOS Sunrise：grab 后全屏拖动 `turn`、轻点左键、第二指右键；RML 另有 `sunrise-embed` `PointerRouter`（BEGAN 即左键） | touchpad world：摇杆/控件走 `Edge`，视角走 `camera_delta`/`look_turn`；pixel/keypad 另一套 `TouchControls` → `PadState` + `key_events`；`touch_attack_down` 仍参与左键语义 | NCLR 的场景/摇杆语义更丰富；需统一出口而非重写玩法 |
| **外接键鼠** | iOS 无 `GCKeyboard`/`GCMouse`/`UIKeyCommand` 实现；`quartz-app/input.rs` 的 9 个设置没有 native consumer；Android 仅 Java 路径 `MainActivity.dispatchKeyEvent` 转发物理键盘，无鼠标 | `UIKey` → winit `KeyboardInput`；GCMouse → `hardware_mouse.rs`（热插拔恢复、轮询按钮、pointer capture）；shell 负责存在性/失联；键盘鼠标模式会自动隐藏触控（keypad 例外）；`NCLRInputRoute` 分旧/新系统路径 | **NCLR 明显领先**；RML 的“硬件支持”不能当参照，也不应拿 RML 的简化方案替换 NCLR 现有路径 |
| **手柄 / 模组** | 有 GameController/手柄/Android 部分逻辑；无 touch_input 模组钩子 | GCController → `PadState`，`Source::Pad`；TouchController hmod + `native_touch_input` 可取消触点；键/鼠标映射有 mod 钩子 | NCLR 领先；合成器不能绕开 hmod 认领和 `PadState` |
| **文本 / IME** | Java 线有 `send_char`；Sunrise 线无 char ABI，`sendQuickText` 在 Sunrise 下仍走 GLFW 桥（静态缺陷）；iOS overlay 仅退格/Enter | 走 winit `Ime::Commit` / `horizon_ios_text_commit`；TouchController 的文本在模组侧处理 | NCLR 的 IME 更完整；RML 是反面教材，文本不要经“键鼠合成”的 key 通道 |
| **生命周期 / 防粘键** | 有 `resetActiveTouches`、切 VM 时补 release 等；但缺口多：队列满丢最旧、grab 切换不一定清 pointer、touchesCancelled 可能触发 tap、45ms 延迟点击、iOS Java pump 丢事件 | `reset_touchpad_context`、`clear_world_touch_for_chat`、hardware/gamepad reset；有大量 patch 内单测；仍有硬件接管/焦点切换瞬间的竞态（推断） | NCLR 的底盘更好；目标要把“生命周期=全量释放”写成不变量并用测试覆盖 |
| **测试** | 我们实跑 20 项 `quartz-core` 单测全过（5 `inputbus` + 15 `control*`）；overlay、GameControls、`PointerRouter`、`sunrise-embed` 全无测试 | 大量 `#[cfg(test)]` 在 `touchpad.rs`/`ios_menu_pointer.rs`/`HeldKeys` 等（未跑）；本轮未构建新树 | 不要把 RML 的覆盖当优势；NCLR 需先建立可信基线（fresh prepare + 触控专项） |
| **平台复制/可维护性** | iOS Java/Sunrise + Android Java/Sunrise 共 4 套触摸状态机；GLFW / Sunrise 两套键名表；`sunriseMode` 分支贯通 overlay；常量漂移 | 单平台 iOS，但补丁链极长（152 个 `patches/*.patch`）；`touchpad`/keypad/pixel/menu pointer/hardware 多子路径；shell 与引擎双份默认几何 | 都需收敛；NCLR 应避免再加一份合成逻辑 |
| **文档/现实一致性** | `inputbus` 自述“唯一输入契约”但未接线；`IOS-ADAPTATION-PLAN` 落后于代码 | `ios_touch_hub_*`/`native-touch-panel` 补丁仍在但 shell 调用方已被删（推断为死路径）；`.local/horizon` 与旧 touch 快照容易误导 | 目标文档必须标明证据等级；不要把死代码当现役能力 |

## 4. RML 值得学什么、绝不能照搬什么

### 值得吸收

1. **声明式动作模型**：`ControlAction` 把 key/combo/mouse/scroll/text/layer/special 统一成数据；按钮行为由 schema 驱动，而不是在 4 份 view 代码里各写一遍。
2. **raw-first 布局 + 视口求解**：导入保留原始 JSON，安全区/DPI/尺寸在设备上求值；适合 NCLR 的刘海/旋转/不同设备。
3. **把释放安全当不变量**：`inputbus::set_grabbed` 里“切 grab 先补左键 release”的思路正确（虽然它是死代码）；实际 RML iOS Sunrise 的 `resetActiveTouches` 也有正确样例；但多处缺口说明它还没成为系统级不变量。
4. **虚拟鼠标手势契约**：相对拖动、轻点左键、双击拖拽、长按右键、双指滚轮、双指轻点右键；状态机放在可测试的地方，不要靠 45ms `dispatch_after`。
5. **单一事实源驱动显隐**：iOS Sunrise 用引擎 `is_grabbed()` 驱动控件层，而 Android Sunrise 错误地用 `!virtualMouseEnabled` 代替；这是“单一事实源”的正反例。
6. **可观测**：合成器应能在无设备时输出/回放确定的事件序列；RML 在这方面反而很弱，可借 target 设计补强。

### 不能照搬

- **不要搬四份 view 状态机 / `sunriseMode` 分支 / 手写 GLFW↔Sunrise 键名表**：NCLR 用 Rust `KeyCode` 与既有 sink，不需要重新引入数字键码和双 ABI。
- **不要搬 `inputbus` 当现役代码**：除非重写并真正接线；目前它只是“设计资产”。
- **不要搬 `sunrise-embed` 的 256 全局队列（满则丢最旧）**：会静默丢 key-up，导致粘键；lifecycle/focus 不应与高频输入混在同一条可丢队列。
- **不要照抄 RML 的 45ms 定时键/鼠标点击、0.26/0.30/0.40/0.50/0.55s 各种魔法常量**：应成为合成器里显式、可配置、可测试的时序策略。
- **不要把 RML 的外接键鼠当参照**：iOS 基本未实现；NCLR 已有 GCMouse/UIKey/pointer capture/硬件接管，要保留。
- **不要把 `setGrabbed(!virtualMouseEnabled)`、`_toggleMode = toggle || hold` 这类语义混用带进来**。
- **不要同时留两套世界合成**：用户要求把 world touchpad 合成搬到壳层原生 view 后，就必须在 world 截住 raw touch，不能一边原生合成、一边让引擎 `touchpad_contact` 再合成一次；菜单/IME/模组路径的边界要明确写出来。本实现只迁 world touchpad，keypad/TouchController/菜单暂时仍是引擎路径。

## 5. 关键判断：实际采用的路线（用户裁决后）

对比阶段评估了三条路：A 纯状态机放 render/touch；B 在引擎既有输入层统一入口；C 壳层原生合成后再发给引擎。当时的建议是 **B 为主、A 为纯核、C 仅设备事实**，理由是 context/所有权在引擎侧。

**用户最终选择 C 方向**：合成器做在壳层原生视图里，像 RML 一样。实现上采用折中：

- **C（原生 view/状态机）**：`NCLRKeyMouseSynthView` + 纯核心 `NCLRKeyMouseSynth`，世界触摸由其截获并按 `touchpad.json` 世界行合成；
- **保留引擎 sink 作为下游**：不重写 `mapped_key_from_source` / `mouse_mapping` / `look_turn`，通过 `horizon_ios_synthetic_key` / `_mouse_button`、`horizon_ios_add_motion` 等 C ABI 注入标准输入；
- **B 的边界不做全量重构**：菜单/IME/TouchController/keypad 仍走引擎；`ios_menu_pointer`、`NCLRMenuWheel` 未搬；这是已知缺口与后续 M2/M3；
- **A 的“可测纯核心”思想带走**：原生合成状态机不依赖 UIKit，Mac host 单测（12 组/66 CHECK），预览 harness 复用真实 view。

更完整的目标、范围、真机矩阵见 [goal.md](goal.md)；实现与验证见 [implementation.md](implementation.md)。

## 6. 验证状态与证据强度

| 事项 | 状态 |
| --- | --- |
| RML 文件/行号/架构结论 | 静态阅读；见 [rml-evidence.md](rml-evidence.md) 的 §0 与 §10；浅克隆限制、未检出 submodule 已在文档注明 |
| RML `quartz-core` `inputbus` + `control*` 单测 | **已运行：20 passed / 0 failed**（见 rml-evidence.md §8.1）；仅桌面 Rust 层 |
| RML iOS/Android 状态机、`sunrise-embed`、overlay | 无单测；静态推断，未真机 |
| NCLR 当前路由/Source/配置/接缝 | patch + 当前 `ios/`/`port/winit` 静态阅读；`.local/horizon` 是 2026-12-14 旧树（缺 `0025` 及之后多条补丁） |
| NCLR 本轮测试 | 原对比轮未运行；实现轮见 implementation.md §8（host 单测 / 编译 / 模拟器预览 / 引擎构建） |
| 真机 / 性能 / 手感 | **全部未验证** |
| 目标本身 | 用户已明确：合成器放壳层原生视图；v1 已实现世界 touchpad 切片，菜单/模组/外设见后续 |
