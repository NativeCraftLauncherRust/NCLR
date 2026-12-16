# RML 键鼠/触控合成链路证据调研

> **这是对比证据，不是真机验收。** 本文主体做只读静态阅读与 grep；成稿时**未构建、未运行测试、未上真机**。Lead 之后补跑了 §8.1 的两条 Rust 单测，不代表任何移动端路径已验证。
> 所有「实际会不会这样」的判断，除明确写「已证实」外均为静态推断或未验证。
>
> - 对比对象：`Rust-Minecraft-Launcher`（下文缩写 RML / Quartz），路径 `/tmp/nclr-input-compare/Rust-Minecraft-Launcher`
> - 固定 commit：`df985b81054abb64158db4ff863d6705ee4cb4a8`（2026-12-17T01:17:54+08:00，主线 merge PR #104）
> - 抓取 / 撰写时间：2026-12-17 01:38 +08:00
> - 克隆为浅克隆（`.git/shallow` 只有这 1 个 commit），**不能追溯历史与提交意图**
> - `third_party/sunrise` submodule 未检出（`git submodule status` 显示 `-8be3979…`），Sunrise 引擎内部语义不在本证据范围内
> - 关键文件采用 commit-pinned 链接（见 §10 索引）；正文中 `path:line` 均相对上述 commit 的仓库根

---

## 0. 结论先行

1. **RML 没有一个叫「键鼠合成器」的单一模块。** 它由四层拼起来：声明式布局模型（`quartz-core::controls`）→ 平台原生控件状态机（iOS `QuartzControlsOverlay.m`，Android `GameControls.kt`）→ 触摸/虚拟鼠标路由状态机（`QuartzSunriseUi.m` / `QuartzIosBridge.m` / `GameView.kt` / `SunriseGameView.kt`）→ 设备事件注入 ABI（`sunrise_embed_*` 或 `quartz_bridge_send_*`）。纯逻辑可单测的只有 Rust 的模型/导入/求值层。
2. **两条承载线并存且不对称**：Java/GLFW 线（JVM + Pojav 系 LWJGL 垫片）与 Sunrise 26.3 线（Rust 引擎进程内嵌）。控件层大体共享，但触摸路由与注入链各写一套；**同样的虚拟键在两条线上的行为与可达性不同**。
3. **`quartz-core::inputbus` 是「设计良好的死契约」**：`InputEvent`/`VirtualCursor` 有 5 个单测，注释自称「五端唯一输入契约」，但**全仓库没有任何生产调用方**（仅 `lib.rs` 注册模块 + 自身测试；grep `VirtualCursor`/`InputEvent` 无其它命中）。它不能当作 RML 现役链路的证据。
4. **Sunrise 注入链是现役、可自洽闭环的合成器样本**：`sunrise_embed_{touch,scroll,key,mouse,turn,resize,focus}` → 256 上限全局队列（**满则丢最旧**）→ 引擎线程逐帧 drain → `PointerRouter`/`EmbeddedGame`。`PointerRouter` 规则：首指 `pointer_move + 左键按下`，第二指纵向拖动按 48px/行合成滚轮，HOVER 只移动指针。
5. **Shell 的合成能力很丰富**：单/组合键（校验上限 4 键）、鼠标 0/1/2、滚轮、摇杆 WASD + 前推锁疾跑（W+Ctrl）、`toggle`、`doubleTapSprint`、长按/双击/附加多事件、`swipeable` 热栏连按、`passThrough` 穿透转视角、图层与 `gui_toggle`。但这些语义在 iOS/Android 被**重复实现 3–4 份**，细节已出现漂移。
6. **外接键鼠基本未落地**：iOS 侧没有 `GCKeyboard`/`GCMouse` 实现（仓库源码只有 `quartz-app/src/input.rs` 的注释提到它）；`quartz-app::input` 的 `InputSettings`（自动隐藏触控、pointer capture、滚轮速度、侧键、手柄等）在 UI/Rust 有定义和持久化，**没有任何 native consumer**。Android 只有「物理键盘 → GLFW」一条（`MainActivity.dispatchKeyEvent`，仅 Java 路径）；Sunrise Activity 未覆写 `dispatchKeyEvent`，Android 也未见外接鼠标的 `onGenericMotionEvent` 处理。
7. **iOS 的 Java/GLFW 路径是半接线状态**（必须诚实降级其分量）：`quartz_bridge_is_grabbed()` 在 iOS **硬编码返回 0**，`nativeSetGrabbing` 是**空函数**，`pojavPumpEvents` 消费事件后**直接丢弃**（注释明说等 jar natives 对齐）。所以 iOS Java 路径的「grab 游戏视角」自动分支实际不可达，键盘注入也不可依赖。
8. **iOS Sunrise 与 Android Sunrise 的关键分歧**：iOS 用 `sunrise_embed_is_grabbed()` 15fps 轮询驱动控件 `menu/game` 显隐；Android Sunrise **完全没接**这个状态，`GameControls` 的 grab 直接等于 `!virtualMouseEnabled`（默认虚拟鼠标开 → 只显示 menu 控件）。这是静态读出的可移植性反例，需实机确认。
9. **测试只在 Rust 层**：`control_import` 8 个、`controls` 4 个、`control_runtime` 1 个、`inputbus` 5 个、`quartz-bridge` 10 个 `#[test]`、`quartz-app` 8 个 `#[tokio::test]`；**四路触摸状态机（iOS/Android × Java/Sunrise）、iOS overlay、Android GameControls、`sunrise-embed::PointerRouter` 全部 0 测试**（`sunrise-embed` 全文件无 `#[test]`）。Lead 复跑了其中 20 个 Rust 单测（§8.1，全过）；其余未运行。
10. **可移植结论**：RML 值得借的是「布局/动作模型与宿主的边界」「raw-first + 安全区求值」「事件配对与释放不变量」；**不要照搬** GLFW 数字键码、两套引擎的 `sunriseMode` 分支、三份触摸状态机、45ms 定时模拟点击、`setGrabbed(!virtualMouseEnabled)` 这类壳层缝合。

---

## 1. 「键鼠合成器」在 RML 中对应的结构与边界

| 层 | 主要结构 | 职责 | 是否做键鼠合成 |
| --- | --- | --- | --- |
| 声明式布局 | `ControlLayout` / `ControlButton` / `ControlAction`（`controls.rs:45-197`） | 按钮 kind、键码、位置、图层、多事件 | 否（数据） |
| 导入与求值 | `control_import.rs`、`control_runtime.rs`、`control_repo.rs` | Pojav/FCL/ZL2 → 统一模型；raw-first + 视口/安全区 | 否（纯函数） |
| 原生控件层 | iOS `QuartzControlsOverlay.m`；Android `GameControls.kt` | 触控 → 键/鼠/滚轮/摇杆/图层 | **是** |
| 触摸/虚拟鼠标路由 | `QuartzSunriseUi.m`、`QuartzIosBridge.m`；`GameView.kt`、`SunriseGameView.kt` | 触控 → 光标/视角/右键/滚轮 | **是** |
| 注入 ABI | `sunrise_embed_*`（`sunrise-embed/src/lib.rs`）、`quartz_bridge_send_*`（`quartz-bridge`） | 跨语言事件通道 | 否（通道） |
| 引擎内合成 | `sunrise-embed::PointerRouter`（`lib.rs:229-288`） | 触控 → pointer/left/scroll | **是** |
| 未接线协议 | `inputbus::VirtualCursor`（`inputbus.rs:69-158`） | 文档 + 单测 | —（未用） |

**两条引擎线**：

- **Java/GLFW 线**：iOS `QuartzGameSurfaceView` + `QuartzControlsOverlay(sunriseMode=NO)` → `quartz_bridge_send_*` → `quartz-bridge/ios_bridge.rs` 队列；Android `GameControls`/`GameView` → `GameIpc` → `:game` 的 `GameService` → `QuartzBridge` JNI → `quartz-bridge/bridge.rs`（`grabbing` 为真实状态，见 `bridge.rs:2042-2066`）。
- **Sunrise 线**：iOS `QuartzSunriseView` + overlay(`sunriseMode=YES`) → `q_ios_send_*` 经 `dlsym("sunrise_embed_*")`；Android `SunriseGameView` + `GameControls` → `GameIpc.sunriseDirect` → `host_jni.rs` → `sunrise_embed_*` → `sunrise-embed`。

---

## 2. 架构图（按代码路径归纳）

```
                       ┌──────────────────────── 声明式数据（Rust，可测） ───────────────────────┐
  Pojav / FCL / ZL2 ──▶ control_import.rs ──▶ ControlLayout{buttons[], layers[]} ──▶ control_runtime.rs
  (raw_payload 保存)      (validate, clamp)      controls.rs 存取/校验/默认布局          (视口+安全区实时求值)
                                                                                             │ 写 <id>.resolved.json
        ┌──────────────────────────────────────────────┬─────────────────────────────────────┘
        ▼                                              ▼
  iOS: QuartzControlsOverlay.m              Android: GameControls.kt (JSON 或 classic 流式)
       │ q_ios_send_key/mouse/scroll              │ GameIpc.{key,mouse,scroll,char,cursor}
       │  ┌─ sunriseMode=YES → dlsym sunrise_embed_*   ├─ sunriseDirect → host_jni.rs → sunrise_embed_*
       │  └─ sunriseMode=NO  → quartz_bridge_send_*      ├─ sdlDirect → SDLActivity JNI
       ▼                                                 ├─ else → Messenger IPC → GameService → QuartzBridge JNI
  iOS 触摸层: QuartzSunriseUi.m（Sunrise 三模式）          ▼
             QuartzIosBridge.m（Java/GLFW 触摸）     Android 触摸层: GameView.kt（Java）
                                                    SunriseGameView.kt（Sunrise）
        │                                                 │
        ▼                                                 ▼
  sunrise-embed 队列(256, 丢最旧) ⟶ 引擎线程逐帧 drain ⟶ PointerRouter / game.{pointer_move,mouse_button,scroll,key,turn,focus}
  quartz-bridge 队列(iOS: pump 丢弃；Android: JNI 直调/队列) ⟶ Java GLFW 回调
```

---

## 3. 数据模型与运行时（Rust，端无关）

### 3.1 `controls.rs`：布局 JSON 契约（`crates/quartz-core/src/controls.rs`）

- 模型：`ControlLayout{id,name,canvas[2],layers[],source_format,raw_payload,buttons[]}`（`241-261`）；`ControlButton` 约 40 个字段（`93-197`）：`kind` ∈ key/mouse/scroll/special/joystick/drawer/label，`key`/`keys`、`mouse_button`、`scroll_delta`、`action`、`visibility`（menu/game/both）、`toggle`/`pass_through`/`swipeable`、`layer`/`target_layer(s)`、`forward_lock`、`double_tap_sprint`、`extra_actions`/`long_click_actions`/`double_click_actions`、样式与圆角。
- `ControlAction` 六种：`Key{keys}`、`Mouse{button}`、`Scroll{delta}`、`SendText{text,send_enter}`、`ToggleLayers{layers}`、`Special{action}`（`67-87`）。`special` 白名单 9 个：ime/sensitivity/sprint/pick/mouse_toggle/gui_toggle/menu/send_text/layer_toggle（`283-293`）。
- `validate()` 是硬校验（`297-410`）：键码 32..=348、组合键 ≤4、鼠标 0/1/2、scroll |d|≤10、joystick ≥80、id 唯一、坐标非负且在画布内、opacity 0.1..=1.0。
- 存储：`game_root()/controls/<id>.json` + `active.json`（`25-39, 440-497`）；`classic` 是内置 id 无文件。默认布局 `DEFAULT_LAYOUT` 36 个按钮（`505-555`，测试断言 36 与 layers=1，`566-599`）。
- 角色：**编辑器 / 导入 / 两端 Web/原生共用的唯一 schema**（Android `ControlLayoutStore.kt:9-12` 自述「Rust 侧是唯一权威，这里负责读取」）。但 Android 另写了一套解析/校验（`ControlLayoutStore.kt:272-314`），iOS 又在 ObjC 重写了一遍（`QuartzControlsOverlay.m:1640-1863`）→ **三份校验逻辑**。

### 3.2 `control_import.rs` + `control_runtime.rs`：raw-first 与安全区

- 识别 `quartz-controls-v2` / zl2 / fcl / pojav / quartz-native（`control_import.rs:167-198`）；非 Quartz 格式把**原始 JSON 原样保存**到 `layout.raw_payload`（`115-130`）。
- `ViewportSpec{width,height,density,safe_*}` 带 `sanitized()`（宽≥320、高≥200、密度 0.5…6、安全区 ≤25% 边）与 `usable_w/h()`（`31-77`）。
- `import_any_layout_for_viewport` 按视口求值、`normalize_layout` 负责 clamps（按钮最小 18 / 摇杆 80、夹进安全区）（`103-161, 1929-1956`）。
- `control_runtime::resolve_layout_for_viewport`：有 `raw_payload` 且非 quartz 源时**在真机视口上重跑原协议求值**；否则对 Quartz 布局按安全区等比缩放（`15-64`）。三个入口：`resolve_active_layout_in_root`（Android JNI 直调，`67-93`）、`resolve_active_layout_for_viewport`（`96-107`）、`prepare_resolved_active_for_viewport`（写 `<id>.resolved.json`，`110-123`）。
- iOS 调用：`QuartzControlsOverlay.m:1579-1594` 把物理像素 + `safeAreaInsets*scale` 传给 `quartz_controls_resolve_active_json`；返回成功则 `_viewportExact` 直接用像素 / uiScale 排布（`1986-2000`）。Android 经 `ControlLayoutStore.nativeResolveActiveJson` → `Java_com_quartz_launcher_ControlLayoutStore_nativeResolveActiveJson`（`src-tauri/src/lib.rs:5934-5969`）。
- 测试：`control_runtime` 有 1 个「notched iPhone 16 Pro 2532×1170 + 安全区」断言（`140-178`）；`control_import` 8 个（4 格式 + 多事件/多键/图层等，见 §8）。
- **设计要点**：导入不丢原始语义，设备侧再求值；安全区是求值入参，不是硬编码。这是可移植性最高的一层。

### 3.3 `inputbus.rs`：未接线的“理想契约”

- `InputEvent` 9 种（Touch/PointerMove/PointerButton/LookDelta/Wheel/Key/Text/GamepadAxis/GamepadButton，`28-67`）；`VirtualCursor`（`69-158`）实现 tap→move+press/release、drag→move、grab→LookDelta、`set_grabbed` 时补发左键抬起防卡键（`146-157`）；5 个单测（`160-239`）。
- **未接线证据**：全仓 grep `VirtualCursor`/`TouchPhase`/`InputEvent` 只在 `inputbus.rs` 自身命中；`crates/quartz-core/src/lib.rs:36` 仅 `pub mod inputbus;`。也就是说，它是设计文档 + 单测资产，不是现役代码。可借鉴它「切模式先补 release」的不变量，但**不能引用它作为 RML 已实现五端输入总线的证据**。

### 3.4 `control_repo.rs`

远端布局仓库（FCL / Prisma / Pojav / ZL2）下载 → `control_import::import_any_layout` → `write_layout` / `set_active_layout`（`control_repo.rs:1-15, 384+`）。属于布局分发，不是合成逻辑，可忽略。

---

## 4. 逐条链路

### 4.1 iOS 共享控件层：`QuartzControlsOverlay.m`（`apps/.../QuartzIosBridge/`）

统一出口：`q_ios_send_key` / `q_ios_send_mouse` / `q_ios_send_scroll`（`98-121`）——**sunriseMode 分流**：
`sunriseMode` → `q_ios_glfw_to_sunrise_name` 把 GLFW 键码翻成 `key.keyboard.*` 全名再 dlsym `sunrise_embed_key`；否则 `quartz_bridge_send_key(key,0,action,0)` / `send_mouse_button` / `send_scroll`。`q_ios_glfw_to_sunrise_name` 是手写表（`26-89`，字母、数字、F1-12、方向、修饰、标点），**无字符映射**。

- **空白穿透**：`hitTest` 命中自己时返回 nil（`857-860`），否则触摸落到下层 `QuartzSunriseView`/`QuartzGameSurfaceView`；`multipleTouchEnabled=YES`（`843`）。
- **按钮触摸模型**：每个 `QuartzControlButtonView` 只跟踪一个 `_touchId`（`563-566`）；`touchesBegan` → 触发 `onClickBlock`（toggle/one-shot）或 `onPressBlock` + `onExtraBlock`（`588-599`）；`touchesEnded` → 非 toggle 取消视觉、非 swipe 调 `onReleaseBlock`（`618-639`）。`_toggleMode = toggle || hold`（`490`）——注意 `hold` 在 iOS 上被当 toggle 用。
- **key**（`1673-1728`）：`key`/`keys` 过滤 32..348；默认 `pressAll` 顺序按下、`releaseAll` 逆序松开（`1703-1708`）；`toggle` 时点击翻转 `toggleActive` 并 press/release（`1715-1722`）；`doubleTapSprint` 仅单键：0.30s 内二次按下 → 置 `_sprinting` 并补发 Ctrl(341)，松开时清（`1688-1712`）。
- **mouse**（`1730-1750`）：`toggleMode` → 点击 lock；否则 press/release 直发（`1746-1747`）。
- **scroll**（`1752-1757`）：`onClickBlock` 发 `scrollDelta`（默认 1）。
- **joystick**（`1642-1652` → `QuartzJoystickView 343-434`）：`updateWithPoint` 归一化到半径，阈值 0.35 → 合成 W(87)/S(83)/A(65)/D(68)，集合去重保序（`343-375`）；**前推满松手**（`ny < -0.88 && |nx| < 0.45`）→ 锁定 W + Ctrl，再触摇杆先解除（`383-386, 410-425`）；`forwardLock` 来自 spec（默认 YES）。
- **多事件**：`extraActions`（按下即执行）、`longClickActions`（400ms，`577-586`；**不因移动取消**——只查 `_touchId`/token）、`doubleClickActions`（0.30s 二击，`569-575`；**同时仍会执行主按下**）。`executeActionList`（`1865-1934`）：key 按下→45ms 后逆序松开；mouse 45ms 点击；scroll 立即；sendText；toggleLayers；special。
- **swipeable**（`2080-2109`）：滑入另一个 swipeable 按钮 → 前一个 `onReleaseBlock` + 后一个 `onPressBlock`，抬手只 release 当前；`passThrough` 的 dx/dy 同时交给 `surfaceDelegate quartzDispatchPassThroughDeltaX:deltaY:`（`2081-2083`）。
- **图层/显隐**：`refreshVisibility`（`2054-2076`）：`guiHidden` 隐藏除 `isGuiToggle` 外全部；`layer` 查 `_layerVisible`；`visibility` = menu→`!_isGrabbed`、game→`_isGrabbed`、both→始终。默认布局含 `layers:[{id:"tools",defaultVisible:false}]`（`178-180`）、`layer_toggle` 按钮（`191`）。
- **文本/IME**（`862-892, 1936-1956`）：隐藏 `UITextField` 抢焦点 → 软键盘；`shouldChangeCharacters`：退格发 key 259，**只有 `!_sunriseMode` 才 `quartz_bridge_send_char`**；回车 257。`sendQuickText`（`send_text` 按钮）**无条件走 `quartz_bridge_send_char/key(84)`**——`_sunriseMode` 下仍走 GLFW 桥，静态看是缺陷。
- 灵敏度：0.2..=4.0 夹取（`221-231`，`loadTouchSettings 253-276` 读 `quartz-settings.json`）。

### 4.2 iOS Sunrise 触摸层：`QuartzSunriseUi.m`（`apps/.../QuartzIosBridge/QuartzSunriseUi.m`）

三模式（注释 `13-19`；分发 `507-556`），`_isGrabbed` 由 15fps `CADisplayLink` → `sunrise_embed_is_grabbed` 驱动（`129-133, 170-180`）；切换时 `resetActiveTouches` 释放 double-tap-drag 的 touch(ENDED) 与第二指右键，并清全部 touch id（`153-168`）。`sunrise_embed_is_grabbed` 缺符号（旧 dylib）时保留手动切换（`172`；`quartzToggleManualGrabbed 182-187`）。

- **A. 菜单 + 虚拟鼠标（默认）**：`virtualMouseEnabled` 读 `quartz-settings.json`（`253-276`）。按中心起步（`319-325`）；轻点 = 在当前虚拟光标位置发 `BEGAN+ENDED`（`395-401`）；双击按住 = 发 `BEGAN` 后拖动发 `MOVED`（`338-341, 374-375, 391-394`）；第二指轻点 = 右键 down/up（`383-388`）；第二指纵拖 = 滚轮（`/48`，阈值 0.25，`350-362`）；移动期间发 `PHASE_HOVER` 而不是 BEGAN。`_vmMoved` 阈值 8pt（`365-367`）。
- **B. 菜单直触（VM 关）**：首指 `PHASE_BEGAN/MOVED/END` 直传 `sunrise_embed_touch`（`411-445`），第二指纵拖合成滚轮（`434-443`）。
- **C. 游戏内（`_isGrabbed==YES`，与 VM 开关无关）**：首指拖动 → `sunrise_embed_turn(dx*sens*0.45, dy*sens*0.45)`（`468-485`）；抬手若未移动且 <0.25s 且无第二指 → 延迟 45ms 的左键点击（`487-505`）；第二指按下 → 右键 down，抬起 up（`461-464, 490-492`）；**cancel 抑制点击**（`495`）。
- **passThrough 回调**（`233-251`）：未 grab 且 VM 开 → 光标按 `cursorSensitivity` 累加并 clamp 到 bounds，再发 `PHASE_HOVER`；否则 → `turn(dx*sens*0.5, dy*sens*0.5)`。
- 注意：**touchesCancelled 在 VM 分支直接走 `handleVirtualMouseEnded`**（`545-556`），若未移动会发出一次 BEGAN+ENDED 点击；这是静态推断的 cancel 误点击风险。

### 4.3 Sunrise 注入 ABI 与 `PointerRouter`（`crates/sunrise-embed/src/lib.rs`）

- C ABI：`sunrise_embed_start {414-505}`、`touch 510-520`、`scroll 524-526`、`key 533-544`、`mouse 549-557`、`turn 561-566`、`is_grabbed 570-572`、`resize 576-581`、`focus 585-587`、`stop 592-612`、`status 620-643`。
- 事件模型 `InputEvent` 8 种（`49-81`）：Pointer/Scroll/Key{name}/Turn/MouseButton{0/1/2}/Resize/Focus。
- 队列：`INPUT_CAP = 256`，`push_input` 满则 `pop_front()` 丢最旧（`116, 136-142`）；引擎线程每个循环 **step 之前** drain 全部（`346-380`），step 后 `GRABBED.store(game.is_grabbed())`（`384-390`）。**touch/scroll/key/focus/resize 共用一条队列**。
- `PointerRouter`（`229-288`）：
  - `PHASE_BEGAN`：若 `down` 为空 → 记 primary，`pointer_move(x,y)` + `mouse_button(Left,true)`；否则记 `second_last_y`（`253-261`）。
  - `PHASE_MOVED`：primary → `pointer_move`；非 primary 且有 second anchor → `steps=(last-y)/48`，`|steps|>=0.25` 才 `scroll(x,y,clamp(±3))` 并更新 anchor（`263-273`）。
  - `ENDED|CANCELLED`：从 down 删除，若为 primary → `mouse_button(Left,false)` 并清 primary/second anchor（`275-281`）。
  - `HOVER`：`pointer_move`（`282-284`）。**注意**：BEGAN 就会按左键（不是 hover）。
- Key 按字符串小写传入 `game.key(&name,pressed)` 失败仅 warn（`356-360`）；mouse 越界丢弃（`362-375`）；`Turn` 单位是度（`559`）。
- **测试**：`sunrise-embed` 全文件 0 个 `#[test]`，`PointerRouter` 无单测。

### 4.4 iOS Java/GLFW 路径（`QuartzIosBridge.m` + `quartz-bridge/src/ios_bridge.rs`）

- 触摸：`QuartzGameSurfaceView`（`1347-1401`）在 init 时 `gQuartzGrabbed = quartz_bridge_is_grabbed()!=0`（`1388`）；CADisplayLink 每帧再查（`1472-1490`）。
- **但** `ios_bridge.rs:1474-1479` 的 `quartz_bridge_is_grabbed()` **恒返 0**（注释：「触屏无 grab 语义」）；`Java_org_lwjgl_glfw_CallbackBridge_nativeSetGrabbing` 在 iOS **是空函数**（`1840-1846`）。因此 `gQuartzGrabbed` 永远 NO → 「grabbed 游戏内视角」代码块（`1584-1599, 1647-1653`）自动不可达（**已证实为代码事实**；是否另有未读补丁路径未验证）。
- **事件消费**：`pojavPumpEvents`（`ios_bridge.rs:1121-1150`）本帧事件**消费后丢弃**；注释说明依赖 jar natives 对齐、待实机。也就是 iOS Java 路径的 key/mouse 注入只是入队，未必到达 MC。`input_ready` 由 `quartz_bridge_ios_set_surface` 置位（`1180-1214`）。
- 菜单触摸（iOS Java）：VM 开：双击 0.26s 进入拖拽 press（`1622-1626`）；双指触摸 ≥2 → 右键 Click（`1602-1608`）；轻点 → 光标处左键 click（`1689-1695`）；VM 关：`loc` 直接设光标 + 左键 press（`1627-1633`）；**无长按右键**。
- `quartzDispatchPassThroughDeltaX`（`1434-1450`）：grab → `gVirtualXY += dx*1.45*sens`；VM 开 → 光标累加 + clamp；否则无操作。
- 生命周期：仅 `displayLink.paused`（`1493-1501`），没有向 `ios_bridge` 发 focus/释放；`touchesCancelled` 复用 `touchesEnded`（`1720-1723`）。
- 对照 Android Java：`bridge.rs:2042-2066` 的 `nativeSetGrabbing` 真正写 `grabbing` 并回调 `onGrabStateChanged` → `MainActivity.onGrabStateChanged`（`620-622`）→ `GameControls.setGrabbed`。**Android Java 的 grab 是真的，iOS Java 的不是**——这正是「不要照搬这条路径」的直接证据。

### 4.5 Android 控件与注入（`GameControls.kt` / `GameIpc.kt` / `host_jni.rs`）

- `GameControls`（`gameView: GameView?` 可为 null，Sunrise 用 `SunriseGameView.attachControls` 回调）：`isGrabbedState` + `refreshButtonVisibilities`（`400-434`）按 `visibility`/`layer`/`guiHidden` 显隐，与 iOS 同构。
- `makeLayoutButton`（`708-922`）：key（`793-826`，含 toggle、doubleTapSprint、advancedTouchListener）、mouse（`827-857`，`hold||toggle` 锁定）、scroll（`858-864`）、joystick（`865-869` → `JoystickView 2045-2185`）、label、drawer、special（`884-919`）。多事件 `executeActionList`（`965-1019`）与 iOS 等价（45ms 键序列/鼠标 click）。
- `advancedTouchListener`（`1021-1091`）：passThrough → `gameView?.dispatchPassThroughDelta`（`1064-1066`）；swipeable → `findSwipeTarget`（`1093-1105`）；long 400ms（`1046-1051`）；double 300ms（`1040-1045`）。`doubleTapSprint` 的 Android 实现是独立 `sprintKeyTouchListener`（`1108-1136`，300ms 内二次 W → Ctrl）。
- `GameIpc`（`sunriseDirect` 分支，`91-102, 112-210`）：
  - `cursor`：按下期间 → `nativeTouchJNI(x,y,PHASE_MOVED,0)`（`112-122`）。
  - `mouse`：**左键 (0) 被翻译成 touch BEGAN/ENDED**（`136-144`），右键/中键才走 `nativeMouseJNI`（`146-148`）；即左键在 Android Sunrise 走 `touch → PointerRouter → pointer_move+左键`。**iOS Sunrise 左键直接走 `sunrise_embed_mouse`**（overlay `q_ios_send_mouse`）。同是 Sunrise，左右键通路不同。
  - `key`：`GlfwKeys.toSunriseName(k)` → `nativeKeyJNI(name, action)`（`160-167`）；`char`：**Sunrise 下直接 return（TODO v0.2.79，无字符注入 ABI）**（`179-184`）；`scroll`：`dy` 同向直传 + 最近光标坐标（`196-202`）。
  - `GlfwKeys.toSunriseName`（`2306-2342`）与 iOS `q_ios_glfw_to_sunrise_name` 是**两份独立表**。
- `host_jni.rs:301-372` 把 `nativeTouch/Mouse/Scroll/Turn/Key` 直转 `sunrise_embed_*`；`GameSunriseActivity` 在 `onResume/onPause` 调 `nativeFocus(1/0)`（`362-370`）——即有 `sunrise_embed_focus` 的来源（Android 唯一可见来源；iOS 侧未找到调用）。
- **Android Sunrise 的显隐缝**：`SunriseGameView.attachControls` 里 `c.setGrabbed(!virtualMouseEnabled)`（`88-105`），`setVirtualMouseEnabled` 同样（`107-131`）；`GameControls` 只有 `GameIpc.sunriseDirect` 时用 `isGrabbedState`（`636`）。**没有** `sunrise_embed_is_grabbed` 的 JNI 出口（`host_jni.rs` 只有上述 5 个输入函数 + status/resize/focus/start/stop）。含义：Android Sunrise 默认 `virtualMouseEnabled=true`（`readVirtualMouseEnabled`）时 `visibility:"game"` 控件不显示；需关虚拟鼠标才出现。与 iOS 的引擎驱动 grabbed 不一致——**静态推断的可用性/规格缺陷，待实机确认**。

### 4.6 Android 触摸路由

- **Java：`GameView.kt`**（`onTouchEvent 201-392`）：VM 开 → 相对拖动光标 + 轻点左键 + 双击按住拖拽 + **长按 500ms 右键**（`82-98`）；VM 关 → 直接触碰（按下即 `cursor+left down`；长按 550ms 右）；grab → 单指 `virtualX/Y += dx*lookSensitivity` + `cursor()`、轻点左键、第二指右键；第二指滚动 `dy*0.12*cursorSensitivity`（`280-289`）；`dispatchPassThroughDelta`（`143-157`）。阈值 `moved` 16pt（VM）/20pt（直触/grab）。`virtualMouseEnabled` setter 会补鼠标松开（`43-60`）。
- **Sunrise：`SunriseGameView.kt`**（`onTouchEvent 148-343`）：VM 开 → HOVER 相对光标；轻点/双击拖拽/长按 500ms 右键（`71-79`）；第二指滚动 `(anchorY-y)/density/48`（`198-205`）；**与 Java 版不同：第二指没有 `doubleTap` 滚动系数一样，但把 `density` 除了一次**（Java 直接用 density 像素）。VM 关 → 按起点 x 分派 `ROLE_MOUSE`（左半屏，touch phase 直传）/`ROLE_TURN`（右半屏，`dx/density*0.5*lookSensitivity`，纵向取反）/`ROLE_SCROLL`（第 2 指）；`roles` 按 pointerId 维护（`265-343`）。
- Android Sunrise 的 `ACTION_CANCEL` 与 ACTION_UP 同支；`!moved && secondPointerId == -1` 时会发左键 tap（`242-257`）——cancel 误点击风险（推断）。

---

## 5. 外接键鼠 / 手柄 / 焦点 / 释放

**总的结论：RML 这部分的「产品文案/设置项」远多于实现。**

- `crates/quartz-app/src/input.rs:1-8` 的模块文档明确写「iOS `GCKeyboard`/`GCMouse` & Android `KeyEvent` 共用」，但：
  - `InputSettings` 9 个字段（`14-51`）：`keyboard_mouse_enabled / auto_hide_touch_controls / pointer_capture / mouse_sensitivity / scroll_speed / invert_scroll / swap_cmd_ctrl / enable_side_buttons / gamepad_enabled`。
  - Tauri 命令 `input.settings_get/update/map_hid_key/map_android_key`（`quartz-app/src/lib.rs:584-610`），UI 设置页可改并持久化（`SettingsPage.svelte:168-204, 545-624`），单测覆盖映射（`quartz-app/src/lib.rs:1044-1076`）。
  - **全仓（除 `.git`/`third_party`）grep 这些字段/`autoHideTouchControls`/`pointerCapture` 只在 `input.rs`、UI、`mock.ts`、`lib.rs` 分发/测试出现——没有任何 native 读取或应用它们。** 所以「自动隐藏触控」「指针捕获」「滚轮速度」「侧键」「手柄」在已读代码里**未接线**，不能算已交付能力。
- **iOS**：`gen/apple/Sources` 与 `crates/` 中**未找到 `GCKeyboard`/`GCMouse`/`UIKeyCommand`/`pressesBegan`** 的引用（全仓源码只有 `input.rs` 注释；`libSDL3.dylib` 二进制带符号不算接线）。`docs/IOS-ADAPTATION-PLAN.md:89-96` 提的 MFi/陀螺仪/`KeyboardInput`/`TrackedTextField` 属 Java 补丁/SDL 体系，本轮未读取其实现，**未验证**。
- **Android**：`MainActivity.dispatchKeyEvent`（`674-708`）把物理键盘（蓝牙键盘）`KeyEvent` → `GlfwKeys.toGlfwKey` → `GameIpc.key`（并 `isPrintingKey` 时补 `GameIpc.char`），仅当主进程 `gameView != null`（Java 路径），且 `repeats==0` 才发 down（忽略重复键）；**`GameSunriseActivity.kt` 未覆写 `dispatchKeyEvent`/`onKeyDown`**（grep 无 `KeyEvent`）→ Android Sunrise 下外接键盘未转发（静态读）。外接鼠标：`com.quartz` 包内无 `onGenericMotionEvent`/`ACTION_HOVER`/`AXIS_RELATIVE`；只有 vendor `org.libsdl.app.SDLControllerManager` 的手柄逻辑。
- **映射表重复**：`quartz-app::input::map_android_keycode_to_glfw`（`167-213`）与 Android `GlfwKeys.toGlfwKey`（`GameControls.kt:2217-2249`）是两套；`map_hid_usage_to_glfw`（`110-164`）只为设置页/单测服务（无调用方）。`swap_cmd_ctrl` 只在 `map_hid_usage_to_glfw` 使用，**没有接到任何按键事件入口**。
- **焦点/释放**：Sunrise `InputEvent::Focus` → `game.focus`（`sunrise-embed/src/lib.rs:378, 585-587`），注释称「按住的键由引擎焦点链释放」（`583`）；Android `GameSunriseActivity` 在 `onPause/onResume` 发 focus；iOS 未找到调用点（`sunrise_embed_focus` 只有 Tauri 命令和 FFI 表，无 UI 调用）。iOS Java 路径仅暂停 displayLink，无按键释放/焦点事件；切后台若系统不发 `touchesCancelled` 有不释放风险（推断）。Sunrise 切换 grabbed 时 `resetActiveTouches` 会清第二指右键并结束 doubleTap（iOS）；Android `SunriseGameView.setVirtualMouseEnabled` 也会补松开（`107-131`）。
- **自动隐藏/单一 owner**：**未实现**（没有「检测到外接键鼠 → 隐藏虚拟控件」或 owner 仲裁代码）。

---

## 6. 合成器契约 / 不变量（RML 现状 → 可否移植）

| 不变量 | RML 现状（证据） | 评价 |
| --- | --- | --- |
| 按下→抬起必须成对，切模式补 release | `inputbus::set_grabbed` 补左键抬起（`inputbus.rs:146-157`，死代码）；iOS Sunrise `resetActiveTouches`（`QuartzSunriseUi.m:153-168`）；`setVirtualMouseEnabled` 补左/右长按释放（`SunriseGameView.kt:107-131`, `GameView.kt:43-60`）；Android `SunriseGameView` 切换时清 `roles` 前只补 doubleTap/longPress 松开（`107-121`）；若直触模式 ROLE_MOUSE 正按着，**未看到** `nativeTouchJNI(..., PHASE_ENDED)`，可能残留左键按下。 | 部分成立，**有洞** |
| 组合键按顺序按下、逆序松开 | iOS `QuartzControlsOverlay.m:1703-1708`；Android `GameControls.kt:800-806`；多事件 45ms 版同（`1875-1882` / `977-980`） | 已实现且两端一致 |
| 每控件单活触点（touch identity） | overlay `_touchId`（`563`）、joystick `_activeTouchId`（`379`）、GameView pointerId `secondPointerId`、SunriseGameView `roles`/`primaryPointerId` | 有，但每端各写 |
| 幂等 setKey（按下集合） | joystick `_pressedKeys`/`pressed`（iOS `343-353`；Android `2175-2184`） | 已实现 |
| toggle = 状态与事件一致 | iOS `toggleActive` + `pressAll/releaseAll`；Android `toggleKeyStates`/`holdStates` | 两端实现不同（iOS `hold` 也算 toggle；Android key 不算） |
| 方向阈值 / 死区 | 摇杆 0.35；前推锁 `ny<-0.88 && |nx|<0.45`；`moved` 8/12/16/20pt 各端不同 | 常量硬编码、各端漂移 |
| 视角灵敏度公式 | iOS Sunrise grabbed 0.45；Android Sunrise 0.5°/逻辑px；Java iOS passThrough 1.45；iOS Sunrise passThrough 0.5；Android Java passThrough 1.0 | **不是统一契约**，是壳层调参 |
| 滚动单位 | Sunrise: 48px/行（embed/Android Sunrise）；Android Java: `dy*0.12`；iOS VM: `/48`；iOS Java: 无第二指滚动 | 不统一 |
| 图层/可见性 | `visibility` menu/game/both + `layer` + `guiHidden`，iOS/Android 各写一份（`2054-2076` / `414-434`） | 语义一致，实现重复 |
| passThrough | 仅当按钮触摸移动且 `passThrough` 才转发（iOS `2081-2083`；Android `1064-1066`），方向/模式由 surface 决定 | 概念可用（详情见 §4） |
| 切 grab 时所有触摸作废 | iOS Sunrise 有 `resetActiveTouches`；iOS Java `gQuartzGrabbed` 变 true 只补 doubleTap 左键（`1485-1488`），**未清** `gQuartzPrimaryTouchId`/`gQuartzSecondaryTouchId`（`1279-1280`）；Android Java 靠 setGrabbed 只改显隐，未清 `GameView` 的 pointer 状态 | **有洞**，可移植时须补全 |
| 队列有界 & 公平 | Sunrise 256 全局队列、丢最旧（`sunrise-embed/src/lib.rs:116,136-142`）；focus/resize 与 key 同队列 | 只是防 OOM；无优先级/无 coalesce；建议分开 lifecycle 与高频输入 |
| 文本 / IME 契约 | GLFW 线 `send_char`；Sunrise 线**无 char ABI**（Android `GameIpc.kt:179-184` TODO；iOS overlay `shouldChange...` 仅退格/Enter，`sendQuickText` 还误走 GLFW 桥） | **最大能力缺口之一** |

---

## 7. 能力矩阵（按 commit 静态核对；`—` = 该路径不存在）

| 能力 | iOS Java/GLFW | iOS Sunrise | Android Java | Android Sunrise |
| --- | --- | --- | --- | --- |
| 虚拟控件 overlay / 动作模型 | ✅ overlay | ✅ overlay | ✅ GameControls | ✅ GameControls |
| 菜单虚拟鼠标（相对拖动、轻点） | ✅（触摸层） | ✅ | ✅ | ✅ |
| 菜单直触（VM 关） | ✅ | ✅ 模式 B | ✅ | ✅ |
| 抓取游戏视角 | ⚠️ 代码有，**自动 grab 恒 0** | ✅ 由引擎 grabbed | ✅（bridge→GameHost） | ⚠️ 仅直触右半屏 turn；无 grabbed 状态 |
| 第二指右键 | ✅（grab 中） | ✅ | ✅ | VM：双指轻点=右键；直触：第二指=滚轮 |
| 滚轮 | ⚠️ 仅控件 scroll 按钮（代码无第二指滚动） | ✅ 第二指/按钮 | ✅ 第二指/按钮 | ✅ 第二指/按钮 |
| 虚拟键 down/up（key） | ⚠️ 入队后 pump 丢弃 | ✅ `sunrise_embed_key` | ✅ bridge | ✅ `toSunriseName` |
| 左键 | ✅ bridge | ✅ `sunrise_embed_mouse(0)` | ✅ bridge | ⚠️ 走 `touch`→PointerRouter；右/中走 `mouse` |
| 字符 / IME | ✅ `send_char`（pump 同缺） | ❌（仅退格/Enter） | ✅ `send_char` | ❌（TODO 无 ABI） |
| 快捷文本 `send_text` | ✅（GLFW 桥） | ⚠️ 实现误走 GLFW 桥 | ✅ | ⚠️ `char` 被丢 |
| 外接键盘 | ❌ | ❌ | ✅ `MainActivity.dispatchKeyEvent` | ❌ |
| 外接鼠标 | ❌ | ❌ | ❌ | ❌ |
| 引擎 grabbed 驱动控件显隐 | ❌（恒 0） | ✅ 15fps 轮询 | ✅（GameHost） | ❌（用 `!virtualMouseEnabled`） |
| 自动隐藏触控 / pointer capture 设置 | ❌ 无 consumer | ❌ | ❌ | ❌ |

> 说明：IOS/Android 的「✅」仅指**代码路径存在**，不代表真机可用。iOS Java 的 Java 侧事件投递明确未完成（`ios_bridge.rs:1121-1150`）。

---

## 8. 测试与缺口（**成稿时未运行；Lead 复核结果见 §8.1**）

- Rust 单测（静态列出）：
  - `control_import.rs` 8 个：`import_pojav_with_drawer_and_specials`、`import_prisma_ios_px_and_specialbtn`、`import_fcl_layout`、`fcl_mcpe_top_level_text_transparent_stroke_and_direction_visibility`、`fcl_preserves_compound_and_long_double_events`、`zl2_preserves_all_compound_click_events`、`import_zl2_layout`、`zl2_default_layout_positions_visibility_mouse_ime_and_joystick_buttons`。
  - `controls.rs` 4 个：`default_layout_valid`、`advanced_buttons_validate`、`joystick_validation`、`reject_bad_layouts`。
  - `control_runtime.rs` 1 个：`raw_payload_resolves_dynamically_for_notched_device_viewport`。
  - `inputbus.rs` 5 个（死代码的测试）：tap/drag/grab 灵敏度/离开 grab 释放粘键/JSON roundtrip。
  - `quartz-bridge/src/ios_bridge.rs` 的 `glfw_action_constants`、`input_event_encoding` 等（编码层）。
  - `quartz-app/src/lib.rs:1044-1076`：设置 + HID/Android 键码映射（只测映射）。
- **0 测试**：`QuartzControlsOverlay.m`、`QuartzSunriseUi.m`、`QuartzIosBridge.m`、`GameControls.kt`、`GameView.kt`、`SunriseGameView.kt`、`GameIpc` 的状态机、`sunrise-embed`（含 `PointerRouter`）、`sunrise-native` 的输入 JNI。仓库内未发现这些模块的 XCTest/Kotlin 测试。
- **文档漂移**：`docs/IOS-ADAPTATION-PLAN.md:237-240` 还写「send_key/send_char/send_scroll 已实装**待虚拟控件接线**（后续版本）」；而本次 commit 已有完整 overlay。`docs/SUNRISE.md:104-110` 写的输入路由是「左半屏=鼠标、右半屏=视角、第二指=滚轮」，而 iOS`QuartzSunriseUi.m` 实际是「虚拟鼠标三模式」，落后于代码。
- 明显的已知/静态缺口：
  1. iOS Java 路径：grab 永不置位 + pump 丢事件 + `nativeSetGrabbing` 空函数；
  2. Sunrise 无 char/IME 注入（两端）；
  3. Android Sunrise 控件显隐绑 `!virtualMouseEnabled`，没有引擎 grabbed；
  4. 外接键鼠设置全部未消费；Android Sunrise 物理键盘未接；
  5. `touchesCancelled`（iOS Sunrise VM 菜单）与 `ACTION_CANCEL`（SunriseGameView）会走 tap 分支 → 可能误点击（推断）；
  6. `setVirtualMouseEnabled` 清理不完整（Android Sunrise direct 模式按下左键/触摸时未发 ENDED；iOS Java 切 grab 未清 touch id）；
  7. `sendQuickText` 在 Sunrise iOS 走 GLFW 桥（推断无效果）；
  8. Sunrise 输入队列与 focus/resize 共用，满 256 丢最旧。

### 8.1 Lead 复核（2026-12-17 01:43 +08:00，仅本机桌面 Rust 单测）

在本报告的浅克隆（commit `df985b81`）上额外运行：

```sh
cargo test -p quartz-core --lib inputbus --locked
# 5 passed; 0 failed; 192 filtered out
cargo test -p quartz-core --lib control --locked
# 15 passed; 0 failed; 182 filtered out
```

合计 20 项通过（`inputbus` 5 项；`controls`/`control_import`/`control_repo`/`control_runtime` 15 项），0 失败；1 条既有的 `sunrise.rs` unused-variable warning。**这些测试只覆盖 Rust 数据模型/导入/死契约状态机，不覆盖 iOS/Android 触摸状态机、overlay、`sunrise-embed::PointerRouter` 或任何真机路径；不能据此说 RML 的键鼠合成已通过验收。**

---

## 9. 可移植到 NCLR 的判断

> 这里只给「可搬什么/别搬什么」，不替代 task-2 的 NCLR 现状审计。

**值得吸收的设计原则**

1. **两层分离：布局/动作是声明式数据，触控→动作是执行状态机。** 动作语义（组合键、mouse、scroll、toggle、passThrough、图层、多事件）用 schema 表达；合成状态机只消费 schema。（证据：`controls.rs` 模型 + `QuartzControlsOverlay.buildItemFromSpec`。）
2. **raw-first + 设备视口求值。** 导入不丢原始 JSON，运行期用真实像素/密度/安全区求值（`control_import.rs` + `control_runtime.rs`），并配纯函数单测。这是 RML 最值得复刻的可测试内核。
3. **把「释放安全」写成不变量而不是零散补丁**：切模式/丢焦点/视图移除时，对**所有**已合成按下（键、鼠标键、toggle 锁存、长按、摇杆、拖拽）做一次幂等 release，再清 touch→owner 表。RML 有正确样例（`inputbus::set_grabbed`、`resetActiveTouches`）也有缺漏（见 §6 表）→ 应作为 NCLR 的验收测试点。
4. **每个触点显式 owner/claim，且消费有确定性顺序。** RML 靠 UIKit hitTest（控件在 surface 之上）与 `_touchId` 间接实现，Android 用 `roles` map；NCLR 引擎已有 `touchpad_contact`（`patches/touchpad-layout.patch:779`）这种「contact → edges」模型，更适合把 owner/claim 做成纯函数（`consumed` 标志）并可单测。**建议合成器重心放在引擎侧 contact→action 层，壳层只保留「手势采集 + 当前触点集合」**；RML 的 3 份壳层状态机是反面教材。
5. **单一事实源驱动显隐**：`menu/game` 可见性必须跟「游戏是否抓取输入」这一引擎真值走（RML iOS Sunrise 的做法），不能拿虚拟鼠标开关/触控模式代理（RML Android Sunrise 的反例）。NCLR 需确认 `grabbed`/pointer capture 状态与 touchpad 显隐是同一个状态。
6. **`passThrough` 的语义要明确成「同触点双消费」还是「按钮先消费、剩余给 look」**。RML 是「按钮拖动时把 delta 透传」（可同时按按钮 + 转视角），而且各端灵敏度系数不同。移植前应把它定义成显式 policy + 常量表，并加 order 测试。
7. **队列/节拍**：Sunrise 的「逐帧 drain，在 step 前注入」模型清晰、跨线程简单；但 256 全局丢最旧、lifecycle 与输入混队是风险。NCLR 建议：输入事件按帧合批、lifecycle（focus/resize）单独优先通道，避免排队丢焦点。
8. **文本/IME 作为一级契约尽早定**（`Text{chars}` 还是 key+char 双发、哪个引擎态可收）。RML 的 Sunrise 线缺 char ABI 是最痛的半成品证据。
9. **可观测性**：RML 的合成器几乎没有结构化事件日志（只有首次触摸 QLOG）；NCLR 若要验收「按了 W 是否产生 W down/up」，建议合成器提供可断言的事件记录（有界 ring buffer），这也能替代大部分真机黑盒。

**不应照搬的 RML 壳层细节**

- GLFW 32..348 数字键码作为模型主键、Pojav 负数键码；两套 `GlfwKeys`/`toSunriseName` 手写表与 `sunriseMode` 布尔分支。建议 NCLR 用自身 `KeyCode`/动作 ID，映射只留在边界。
- `QuartzControlsOverlay` 的 UIKit 实现细节（`hitTest` 返回 nil、floating ball、菜单面板、`UIView` 逐控件、CADisplayLink 15fps 轮询、`quartz-settings.json` 混放 UI/视图设置）。
- Android 两套触摸状态机（`GameView` 与 `SunriseGameView`）+ iOS 两套（`QuartzSunriseUi` 与 `QuartzIosBridge`）按引擎各自复制；以及 Java/GLFW 桥（`quartz_bridge_send_*`）的 Pojav 兼容层。
- 「假点击」的定时器（45ms/40ms/75ms 的 `postDelayed`/`dispatch_after`）与 0.26/0.30/0.40/0.50/0.55s 各端不同阈值；应统一成可配置常量的状态机，而不是业务里散落延迟。
- `setGrabbed(!virtualMouseEnabled)`、`_toggleMode = toggle || hold` 等接口语义混用。
- `send_text` / `sendQuickText` 的 GLFW 直连假设（Sunrise 下失效）。
- 外接键鼠的「设置先行、实现缺席」：不要把 UI 选项当能力证明。

**证据强度**（相对于本报告结论）

| 结论 | 强度 |
| --- | --- |
| 上述文件/行号/分支/字段、`inputbus` 无调用、无 GCKeyboard/GCMouse、无 `InputSettings` consumer、iOS `is_grabbed` 恒 0、`nativeSetGrabbing` 空、pump 丢事件、Android Sunrise 显隐绑 `!virtualMouseEnabled` | **已证实（静态代码事实）**；除 §8.1 的 20 项 `quartz-core` 单测外未运行，不能等同运行期行为。 |
| 「iOS Java grab 视角不可达」「Sunrise 文本输入失效」「cancel 可能误点击」「默认 VM 开时 Android Sunrise 游戏控件不可见」 | **推断** — 由上述代码直接推导，待真机/运行验证。 |
| 真机帧率、手感、按键延迟、触摸抖动、跨版本 jar 行为 | **未验证**（本轮无设备、无构建）。 |
| Sunrise 引擎内部 `game.key`/`turn` 的语义与保护 | **未验证**（`third_party/sunrise` 未检出）。 |
| 历史动机/回归来源 | **未验证**（浅克隆仅 1 commit）。 |

---

## 10. 参考索引（commit-pinned）

所有链接 base：`https://github.com/Gsjsjzhznsz/Rust-Minecraft-Launcher/blob/df985b81054abb64158db4ff863d6705ee4cb4a8/`

**iOS**
- [`QuartzControlsOverlay.m`](https://github.com/Gsjsjzhznsz/Rust-Minecraft-Launcher/blob/df985b81054abb64158db4ff863d6705ee4cb4a8/apps/shell-tauri/src-tauri/gen/apple/Sources/QuartzIosBridge/QuartzControlsOverlay.m) — 共享控件的核心（出口 `98-121`；默认布局 `173-233`；joystick `343-434`；按钮触摸 `561-643`；文本 `862-892`；reload/build `1555-1863`；多事件 `1865-1934`；显隐 `2054-2076`；swipe `2080-2110`）
- [`QuartzSunriseUi.m`](https://github.com/Gsjsjzhznsz/Rust-Minecraft-Launcher/blob/df985b81054abb64158db4ff863d6705ee4cb4a8/apps/shell-tauri/src-tauri/gen/apple/Sources/QuartzIosBridge/QuartzSunriseUi.m) — Sunrise 触摸三模式（`507-556`）、VM `319-405`、直触 `411-445`、游戏内 `451-505`、grab 轮询 `170-180`
- [`QuartzIosBridge.m`](https://github.com/Gsjsjzhznsz/Rust-Minecraft-Launcher/blob/df985b81054abb64158db4ff863d6705ee4cb4a8/apps/shell-tauri/src-tauri/gen/apple/Sources/QuartzIosBridge/QuartzIosBridge.m) — Java/GLFW 触摸（`1265-1730`）
- [`QuartzControlsOverlay.h`](https://github.com/Gsjsjzhznsz/Rust-Minecraft-Launcher/blob/df985b81054abb64158db4ff863d6705ee4cb4a8/apps/shell-tauri/src-tauri/gen/apple/Sources/QuartzIosBridge/QuartzControlsOverlay.h) — delegate 接口 `5-15`

**Rust core / bridge**
- [`crates/quartz-core/src/controls.rs`](https://github.com/Gsjsjzhznsz/Rust-Minecraft-Launcher/blob/df985b81054abb64158db4ff863d6705ee4cb4a8/crates/quartz-core/src/controls.rs) · [`control_import.rs`](https://github.com/Gsjsjzhznsz/Rust-Minecraft-Launcher/blob/df985b81054abb64158db4ff863d6705ee4cb4a8/crates/quartz-core/src/control_import.rs) · [`control_runtime.rs`](https://github.com/Gsjsjzhznsz/Rust-Minecraft-Launcher/blob/df985b81054abb64158db4ff863d6705ee4cb4a8/crates/quartz-core/src/control_runtime.rs) · [`inputbus.rs`](https://github.com/Gsjsjzhznsz/Rust-Minecraft-Launcher/blob/df985b81054abb64158db4ff863d6705ee4cb4a8/crates/quartz-core/src/inputbus.rs) · [`control_repo.rs`](https://github.com/Gsjsjzhznsz/Rust-Minecraft-Launcher/blob/df985b81054abb64158db4ff863d6705ee4cb4a8/crates/quartz-core/src/control_repo.rs)
- [`crates/sunrise-embed/src/lib.rs`](https://github.com/Gsjsjzhznsz/Rust-Minecraft-Launcher/blob/df985b81054abb64158db4ff863d6705ee4cb4a8/crates/sunrise-embed/src/lib.rs) — InputEvent `49-81`、队列 `136-142`、PointerRouter `229-288`、主循环 `346-398`、ABI `507-587`
- [`crates/quartz-bridge/src/ios_bridge.rs`](https://github.com/Gsjsjzhznsz/Rust-Minecraft-Launcher/blob/df985b81054abb64158db4ff863d6705ee4cb4a8/crates/quartz-bridge/src/ios_bridge.rs) — 事件编码 `80-200`、pump `1121-1150`、输入 C ABI `1416-1479`、`nativeSetGrabbing` `1840-1846`
- [`crates/quartz-bridge/src/bridge.rs`](https://github.com/Gsjsjzhznsz/Rust-Minecraft-Launcher/blob/df985b81054abb64158db4ff863d6705ee4cb4a8/crates/quartz-bridge/src/bridge.rs) — Android grabbing `2042-2066`
- [`crates/quartz-app/src/input.rs`](https://github.com/Gsjsjzhznsz/Rust-Minecraft-Launcher/blob/df985b81054abb64158db4ff863d6705ee4cb4a8/crates/quartz-app/src/input.rs) — 外设设置/映射（`14-51`, `110-213`）
- [`crates/quartz-app/src/lib.rs`](https://github.com/Gsjsjzhznsz/Rust-Minecraft-Launcher/blob/df985b81054abb64158db4ff863d6705ee4cb4a8/crates/quartz-app/src/lib.rs) — input 命令 `584-610`；测试 `1044-1076`
- [`apps/shell-tauri/src-tauri/src/lib.rs`](https://github.com/Gsjsjzhznsz/Rust-Minecraft-Launcher/blob/df985b81054abb64158db4ff863d6705ee4cb4a8/apps/shell-tauri/src-tauri/src/lib.rs) — Android 视口求值 JNI `5934-5969`
- [`apps/shell-tauri/src-tauri/src/sunrise_bridge.rs`](https://github.com/Gsjsjzhznsz/Rust-Minecraft-Launcher/blob/df985b81054abb64158db4ff863d6705ee4cb4a8/apps/shell-tauri/src-tauri/src/sunrise_bridge.rs) — iOS Tauri 桥（`59-69`、`353-391`）

**Android**
- [`GameControls.kt`](https://github.com/Gsjsjzhznsz/Rust-Minecraft-Launcher/blob/df985b81054abb64158db4ff863d6705ee4cb4a8/apps/shell-tauri/src-tauri/gen/android/app/src/main/java/com/quartz/launcher/GameControls.kt)
- [`SunriseGameView.kt`](https://github.com/Gsjsjzhznsz/Rust-Minecraft-Launcher/blob/df985b81054abb64158db4ff863d6705ee4cb4a8/apps/shell-tauri/src-tauri/gen/android/app/src/main/java/com/quartz/launcher/SunriseGameView.kt)
- [`GameView.kt`](https://github.com/Gsjsjzhznsz/Rust-Minecraft-Launcher/blob/df985b81054abb64158db4ff863d6705ee4cb4a8/apps/shell-tauri/src-tauri/gen/android/app/src/main/java/com/quartz/launcher/GameView.kt)
- [`GameIpc.kt`](https://github.com/Gsjsjzhznsz/Rust-Minecraft-Launcher/blob/df985b81054abb64158db4ff863d6705ee4cb4a8/apps/shell-tauri/src-tauri/gen/android/app/src/main/java/com/quartz/launcher/GameIpc.kt) · [`GameSunriseActivity.kt`](https://github.com/Gsjsjzhznsz/Rust-Minecraft-Launcher/blob/df985b81054abb64158db4ff863d6705ee4cb4a8/apps/shell-tauri/src-tauri/gen/android/app/src/main/java/com/quartz/launcher/GameSunriseActivity.kt) · [`MainActivity.kt`](https://github.com/Gsjsjzhznsz/Rust-Minecraft-Launcher/blob/df985b81054abb64158db4ff863d6705ee4cb4a8/apps/shell-tauri/src-tauri/gen/android/app/src/main/java/com/quartz/launcher/MainActivity.kt) · [`ControlLayoutStore.kt`](https://github.com/Gsjsjzhznsz/Rust-Minecraft-Launcher/blob/df985b81054abb64158db4ff863d6705ee4cb4a8/apps/shell-tauri/src-tauri/gen/android/app/src/main/java/com/quartz/launcher/ControlLayoutStore.kt) · [`GameService.kt`](https://github.com/Gsjsjzhznsz/Rust-Minecraft-Launcher/blob/df985b81054abb64158db4ff863d6705ee4cb4a8/apps/shell-tauri/src-tauri/gen/android/app/src/main/java/com/quartz/launcher/GameService.kt) · [`GameHost.kt`](https://github.com/Gsjsjzhznsz/Rust-Minecraft-Launcher/blob/df985b81054abb64158db4ff863d6705ee4cb4a8/apps/shell-tauri/src-tauri/gen/android/app/src/main/java/com/quartz/launcher/GameHost.kt)
- [`crates/sunrise-native/src/host_jni.rs`](https://github.com/Gsjsjzhznsz/Rust-Minecraft-Launcher/blob/df985b81054abb64158db4ff863d6705ee4cb4a8/crates/sunrise-native/src/host_jni.rs) — JNI → `sunrise_embed_*` `280-391`

**Docs**
- [`docs/SUNRISE.md`](https://github.com/Gsjsjzhznsz/Rust-Minecraft-Launcher/blob/df985b81054abb64158db4ff863d6705ee4cb4a8/docs/SUNRISE.md) · [`docs/IOS-ADAPTATION-PLAN.md`](https://github.com/Gsjsjzhznsz/Rust-Minecraft-Launcher/blob/df985b81054abb64158db4ff863d6705ee4cb4a8/docs/IOS-ADAPTATION-PLAN.md)

---

### 附：证据口径

- **commit**：`df985b81054abb64158db4ff863d6705ee4cb4a8`（RML，浅克隆）
- **抓取/撰写时间**：2026-12-17 01:38 +08:00
- **未运行**：移动端构建、模拟器/真机；除 §8.1 的 20 项桌面 `quartz-core` 单测外，其余 `cargo test` 未运行。本报告所有运行期结论均为静态推断，并已逐条标注。
- **范围限制**：未读 `third_party/sunrise`（未检出）；未审计 RML 的 Java 补丁 jar 内部实现；未审计 NCLR 自身代码（见 task-2 的 `nclr-evidence.md`）。
