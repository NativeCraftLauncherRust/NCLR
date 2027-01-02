# NCLR 现役触控 / 键鼠链路与接入点调研（task-2）

- 仓库：`/Users/kexin/Documents/ChatGPT/NCLR`，分支 `feat/keymouse-synthesizer`，HEAD `4c8c2232bce5a4b5747a9ad27bc7ede143be61c0`（2026-12-17 00:42:26 +0800）。
- 抓取时间：2026-12-17 01:38 CST。只读调研，未构建、未跑测试、未改代码；本文件为唯一新增文件。
- 证据标记：**实证** = 直接读到当前仓库文件 / patch hunk / 已记录文档；**推断** = 由代码结构推出，尚未运行验证或真机确认。
- 引用约定：`patches/xxx.patch:行号` 是**补丁文件自身**行号（hunk 内的 `+` 行），不是目标树行号；`ios/`、`port/winit/` 是 HEAD 当前文件；`.local/horizon/...` 行号是 **2026-12-14 22:00 的旧准备树**，只用于辅助理解、可能落后。

> **方向更新与审阅更正（2026-12-17）**：用户随后要求把键鼠合成器放到**壳层原生视图**；下文 §5 的“B 为主、A 为纯核、C 只保留设备事实”是原对比建议，已被用户否决，实现以 [goal.md](goal.md) / [implementation.md](implementation.md) 为准。另经复核：① 当前补丁链的 `Source` 实际为 8 个（见 §5.2 更正），u8 位已满；② `ios_menu_pointer`/`ios_menu_pointer_store` 被 0025/0030 加了 `#[cfg(target_os="ios")]`，不是 Mac host 可直接跑的测试；③ `touch_attack_down` 的“多设备缺口”基于旧树，HEAD 后续补丁已在释放/提前检查处加过保护，需以叠加后源码重新判断；④ 旧树缺失比“0025 后十余条”更多，不能当 HEAD 基线。以下正文保留原调研记录，具体判断以本注和叠加后的源码为准。

## 0. 结论先行

1. **现役触控不是 shell 合成的鼠标/键盘，而是引擎里的独立输入源。** UIKit 只把原始 `UITouch` 变成 winit `WindowEvent::Touch`；登录前的绝大多数“合成”发生在引擎 `horizon-client` 的 `pointer_capture.rs`：`touchpad_contact` → `Edge` → `mapped_key_from_source` / `mouse_mapping`（`Source::Touchpad`）或 `look_turn`。证据：`port/winit/src/platform_impl/ios/view.rs:571-674`、`patches/touchpad-layout.patch:1668-1814`。
2. **touchpad 的“纯状态机”已经在 `horizon-client-render/src/touch/touchpad.rs` 里**（profile/hit-test/Contacts/Edge/Delivery，约 1000+ 行），但不是全部合成器：它只产出 `Edge`/`swipe`，应用层语义（screen、菜单 vs 世界、mod 钩子、修键词、去重）都在 `horizon-client`。**任何新合成器都不应另起一套状态机或绕开 `pointer_capture.rs`。**
3. **`Source::Touchpad` 是设备所有权/去重协议的核心**：`HeldKeys` 用位掩码记录每个 key 由哪些 Source 持有（`crates/horizon-client-input/src/held.rs:24-32, 51-86`）；`mapped_key` 只在“别的设备都不持有”时真正释放（`play_input.rs:239-306`）；鼠标同理 `mouse_mapping_held_elsewhere`（`play_input.rs:395-435`）。**新合成器必须以新的 `Source`（或复用既有 Source）走这套协议，不能直接调用 `key_pressed` / 改 `physical_keys`。**
4. **菜单两态在引擎内部分叉**：菜单/标题/对话框（`gui_takes_touch()`）时，触摸走 `ios_menu_pointer`（相对虚拟鼠标，可点击/长按右键/双指滚轮）或 touchpad 菜单布局，或传统 menu-touch→mouse；只有 `Screen::Playing` 且无 GUI 时才是世界触控/`look_turn`/grab。硬件鼠标只在世界内 `capture()` 拿指针；菜单里释放 grab 显示光标。证据：`patches/0025-ios-unified-touch-input.patch:24-56, 100-260, 281-552`；`patches/0048-ios-pointer-ownership.patch:14-60`；`patches/0033-hpe-system-input.patch:104-170`。
5. **外接键鼠/手柄已经是另一条独立入口，不是合成后的键鼠**：UIKit `UIKey`（`view.rs:816-874`）→ winit `KeyboardInput`；`GCMouse`（`port/winit/.../hardware_mouse.rs`）→ `CursorMoved`/`MouseInput`/`DeviceEvent::MouseMotion`；`GCController` → shell `horizon_ios_gamepad_state` → `entry::set_ios_gamepad_state` → `pad/mod.rs` 的 `PadState`（`Source::Pad`）。shell 的 `attachKeyboard`/`attachMouse` 现在是**显式 no-op**（`ios/main_l1.m:2416-2422, 2537-2542`）。
6. **最大的真实缺口不是“没有合成器”，而是“合成出口分散 + Source 语义分裂 + 配置两份维护 + 部分路径已无人调用”**：
   - touchpad 用 `Source::Touchpad`，keypad 的 `apply_touch_key_events` 用 `Source::Pad`（`patches/0049-nclr-touch-key-mods.patch:20-117`），左键还存在 `touch_attack_down` 与 `mouse_mapping` 两套 latch（`pointer_capture.rs` 旧树 324-349）。
   - shell 与引擎各自维护同一份默认几何（`ios/NCLRTouchpad.m:114-134` vs `touchpad.rs:497-540`（旧树））和各自解析 `keymap.json`（`ios/main_l1.m:3778+` vs `touch/hud layout.rs:383+`）。
   - `6fcadf8` 删除了 shell 的浮动设置面板与 SwiftUI 面板，但补丁链里 `ios-touch-hub-*`、`ios-native-touch-panel.patch` 仍在；引擎 `ios_touch_hub_open` 的桥（`port/horizon-ios/src/lib.rs:232`、`:201`、`:241`）在 `ios/` 内**没有调用方**——这是死路径/漂移而非现役功能（**推断**：无调用方 → `ios_touch_hub_open` 恒为 false）。
7. **推荐：B 为主、A 作纯核，C 只保留“设备事实”。** 即在 `horizon-client` 既有输入层（`pointer_capture.rs` 的 `apply_touchpad_edges` / `set_touchpad_input`，以及 `play_input.rs` 的 `mapped_key_from_source` / `mouse_mapping`）之上加一层**单一意图派发**，把纯状态机（A）下沉到 `horizon-client-render` 可单测模块；shell（C）不合成键鼠，只报告设备/焦点/锁定/系统键盘等事实，继续传原始触摸。
8. **最大风险**：触控/键鼠/手柄/虚拟鼠标之间有大量 `Source` 与 latch 的隐式约定（`toggle_held_elsewhere`、`mouse_mapping_held_elsewhere`、`apply_touch_attack`），一处新 Source 或一个新入口漏改就会变成“松手后仍挖矿/仍潜行”或“设备 A 释放掉设备 B 的按住”。另外 `.local/horizon` 已落后 3 天（缺 `0025` 及之后十几条补丁），按它设计会直接抄到过时结构。

## 1. 现状架构（一图）

```
UIKit (ios/main_l1.m)
  ├─ winit view: touchesBegan/Moved/Ended/Cancelled → handle_touches ──┐
  │    └─ (iOS≤18 / force-touch-bridge) NCLRTouchForwarder ─ horizon_ios_touch → send_touch
  ├─ UIKey → view.handle_presses → WindowEvent::KeyboardInput
  ├─ GCMouse → winit hardware_mouse.rs → CursorMoved / MouseInput / MouseWheel / DeviceEvent::MouseMotion
  ├─ NCLRVirtualMouse → horizon_ios_set_virtual_mouse_mode/speed（只是开关与速度）
  ├─ NCLRMenuWheel → horizon_ios_hardware_mouse_scroll（虚拟鼠标关时才挂）
  └─ GCController sample → horizon_ios_gamepad_state（另有 GCKeyboard/GCMouse 仅做“在/不在”上报）
        │
        ▼ winit 事件队列（app_state::handle_nonuser_event）
Horizon engine（patches 应用后的 `crates/horizon-client*`）
  App::window_event (loading_screen.rs)
    ├─ track_ios_touch → ios_direct_touches、触摸即退出键盘鼠标模式
    ├─ [hub / switcher 分支：hub 现已无 shell 调用方]
    ├─ ios_menu_pointer_owns(id) → route_ios_menu_pointer ─────────────┐ 菜单虚拟鼠标
    ├─ route_touchpad_event → TouchControls::touchpad_contact → Edge/swipe
    │      └─ apply_touchpad_edges → set_touchpad_input → mapped_key_from_source / mouse_mapping
    ├─ 无 touchpad：menu → touch_as_mouse / route_menu_mouse_touch；world → touch_event(pad/pixel)
    └─ 普通 WindowEvent → Game::handle_window_event_inner → mapped_key / apply_mouse_look / screen
  iOS 额外输入层（game.rs 内）
    └─ ios_menu_pointer（相对光标 + L/R + 滚轮）→ 合成 WindowEvent::{CursorMoved,MouseInput,MouseWheel}
  config（Documents = HORIZON_HOME）
    touchpad.json（shell 写/改，引擎读）· keymap.json（shell 写/改，引擎读）· touch-overrides.json · touch-preset.json
    另：ios-menu-pointer.json、Documents/touchpad-backgrounds/*.png
```

| 层 | 关键文件（当前） | 职责 | 证据 |
| --- | --- | --- | --- |
| shell/UIKit | `ios/main_l1.m`、`ios/NCLRTouchpad.m` | 路由选择、触摸桥/转发、HID 发现与标志、指针锁定、触控编辑器 UI、文件读写 | `main_l1.m:939-995, 1057-1156, 1973-2016, 2232-2300, 3358-3493` |
| winit iOS | `port/winit/.../view.rs`、`hardware_mouse.rs`、`hardware_keyboard.rs`、`hardware_input.rs` | 把 UIKit/GCMouse/UIKey 变成 winit 事件；间接指针去重 | `view.rs:169-188, 571-674, 816-874`；`hardware_mouse.rs:92-101, 157-247, 339-373` |
| C ABI | `port/horizon-ios/src/lib.rs` | shell ↔ engine 的唯一桥（触摸、硬件标志、鼠标、手柄、面板、震动、haptics） | `lib.rs:50-414` |
| 引擎入口 | `game/runtime/loading_screen.rs`、`window_handler.rs` | 触摸路由顺序、iOS 按键模式分类、focus/grab 生命周期 | `patches/0025...:24-70`、`0033...:104-170`、`0064...:340-370` |
| 引擎触控 | `game/interface/pointer_capture.rs`、`horizon-client-render/src/touch.rs`、`touch/{touchpad,layout,pixel_controls}.rs`、`ios_menu_pointer.rs` | 触控联系人状态机、命中、Edge、菜单指针、视角 | `touchpad-layout.patch:98-1154, 1564-1814`；`0025...:276-552` |
| 引擎键鼠 | `game/interface/play_input.rs`、`crates/horizon-client-input/src/held.rs`、`actions.rs` | 映射、Source 所有权、去重、toggle、动作 | `play_input.rs:192-306, 395-465`；`held.rs:10-111` |
| 手柄 | `game/interface/pad/mod.rs`、`horizon-client-input/src/gamepad/ios.rs` | `PadState`、Handoff、手柄隐藏触控 | `0063...:1-172`；`ios-gamepad-touch-visibility.patch` |
| 配置 | `ios/NCLRTouchpad.m`、`touch/{layout,touchpad}.rs` | touchpad.json/keymap.json 双端解析与预览/编辑 | `NCLRTouchpad.m:400-592`；`touchpad-layout.patch:369-420`；`.local/.../layout.rs:383+` |

## 2. 触控主链路

### 2.1 UIKit → winit：谁在送事件

- **主路径**：winit 的 `WinitUIView` 直接收到 `touchesBegan/…/Cancelled`（`view.rs:169-188`），`handle_touches`（`view.rs:571-674`）对每个 `UITouch`：
  - 过滤 `UITouchType::IndirectPointer`（`view.rs:576-588`）：若 `!mouse.accepts_uikit_pointer()` 则跳过，避免鼠标/触控板被当成第二只鼠标；间接指针落地时改为 `CursorMoved` + `MouseInput::Left`（`view.rs:634-660`）。
  - `touch_id = touch as *const UITouch as u64`（`view.rs:616`）→ 引擎用这个稳定 id 做联系人键；`phase` 映射 Began/Moved/Ended/Cancelled（`view.rs:617-625`）；位置用 `contentScaleFactor` 转物理像素（`view.rs:627-633`）。
  - 最后合成 `WindowEvent::Touch`（`view.rs:661-670`）。
- **旧设备/异常回退**：`NCLRNeedsTouchBridge()` 默认 **NO**（`main_l1.m:979-995`），只有 `Documents/force-touch-bridge.txt` 才安装透明窗口 `NCLRTouchForwarder`。`NCLRLegacyTouchDispatch()` 对 iPhone≤18 / iPadOS≤18 走窗口级预转发（`main_l1.m:968-973`），`forwardTouches` 里避开间接指针/mouse contact、自己去重后调 `horizon_ios_touch(id, phase, physical x,y)`（`main_l1.m:1057-1099`）；这一路径的 id 是 `0x8000000000000000 | pointer`（`main_l1.m:1083`），不会与 winit 原生 id 冲突。C ABI 再经 `hardware_input.rs:21-49` 发 `WindowEvent::Touch`。
- **触控“原始坐标”归一化**：引擎 `touch_event` 用 `renderer.config.width/height`（surface，不是 `window.inner_size()` 安全区）归一化（`pointer_capture.rs` 旧树 162-183）；`route_touchpad_event` 同（旧树 904-918）；菜单鼠标另用 `offset` 去掉安全区（`loading_screen.rs` 旧树 635-663）。

### 2.2 引擎入口：触摸路由顺序（按补丁叠完后的 HEAD 推断）

`loading_screen.rs` 的 `App::window_event` 先处理 `WindowEvent::Touch`（旧树 554-781，补丁叠加后顺序）：

1. `track_ios_touch`（0025 hunk 前置）：`Started` 把 `touch.id` 放进 `ios_direct_touches`、通知触摸、**`set_ios_keyboard_mouse_mode(false)`**（触摸开始即退出键盘/鼠标模式，见 `pointer_capture.rs` 旧树 41-60 + 0033）。
2. touch hub / switcher 分支：`touch_switcher_keys()`（F3 按住 + F4，0064 在 `ios_menu_pointer_owns` 之前插入）→ `switcher_touch`；hub 分支 `ios_touch_hub_open()` 仍保留，但**当前无 shell 调用方**。
3. `ios_menu_pointer_owns(id)` → `route_ios_menu_pointer`（0025:27-42）。菜单虚拟鼠标一认领就 `return`。
4. `route_touchpad_event`：`gui_takes_touch() || (非 Started && touchpad_contact_was_reset(id))` 时优先；返回 `consumed` 就结束（旧树 575-582）。
5. 菜单 ESC/键盘按钮命中 → `menu_escape_touch`；touchpad 菜单按钮由 `route_touchpad_event` 的 `set_touchpad_input` 合成 `WindowEvent::MouseInput` 处理（旧树 583-619、1002-1037）。
6. 非 GUI（世界）：`prepare_pixel_touch` → `touch_event(event_loop, touch)` → `capture_pixel_touch_tap`（旧树 620-630）。`touch_event` 内先 `native_touch_input`（mod 的 `touch_input` 钩子可 `canceled` 认领），取消则 `cancel_touchpad_contact` + `cancel_pixel_hotbar` + `touch.ignore`（旧树 187-203）。
7. 菜单（无 touchpad）：`route_menu_mouse_touch` / `touch_as_mouse` 把手指转成鼠标事件（旧树 757-776；`menu_mouse_touch` 单指所有权，跨界面投递 release，旧树 765-769）。

> 旧树行号随新补丁移动（0025 之后 `loading_screen.rs` +20 行左右）；这里按函数名与补丁 hunk 为准。`patches/0025...:24-45`、`0064...:343-350`、`ios-native-touch-panel.patch:642-649` 给出插入位置。

### 2.3 touchpad：配置、命中、状态机（纯逻辑层）

- **配置来源**：`TouchControls::load_ios_controller(home, selection)`（`touchpad-layout.patch:675-704`）按 `HORIZON_IOS_TOUCH_CONTROLLER` 选 `touchpad` 或 `keypad`；`HORIZON_HOME` 由 shell 设为 Documents（`main_l1.m:6511-6512`）。touchpad 从 `touchpad.json` 读 `Profile`（`touchpad.rs:445-482`（旧树）），`version == 1`；`movement`（dpad/joystick）、`interaction`（touch/crosshair）、`sensitivity`（HEAD 0.5..10.0，`ios-touch-sensitivity-range.patch` 从旧 0.5..2.0 放宽）、`opacities[4]`、`layouts.{world,inventory,pause,chat}`（`touchpad-layout.patch` 的 `File`/`Rows`/`Profile::parse`）。
- **布局条目**（`Record`）：`id`、几何 `x/y/width/height/opacity`、`key`/`keys`、`label`、`background`、`trigger`、`swipe`、`showInKeyboardMouseMode`（`touchpad-layout.patch` 98 起的 new file；`touchpad-hardware-mode.patch:28-38`）。`Layout::parse` 把内建 id 映射到 `Control`（`Control::from_launcher_id`），`escape` 在 inventory/pause 变成固定 Esc 按钮，`custom-<uuid>` 解析自定义 binding（`Binding::Single/Combo`，`touchpad.rs:233-293`（旧树））。
- **两种 controller 的并存**：`touchpad` 走 `touchpad.rs` 的 `Profile/Contacts`；`keypad` 走 `layout.rs` 的 `apply_launcher_keymap`（`experimentalPixelTouch`、`layout`、`bindings`、`combinations`、`labels`、`keyOpacities`、`menuKeys`、`triggerModes`、`swipeThrough`、`menuButtons` 等，`.local/horizon/.../layout.rs:383-470`+），触摸进 `TouchControls::update`（pad/pixel 按钮/摇杆/视角）→ `PadState`。两者共用 `TouchControls` 但命中/合成路径不同。
- **命中**：`touchpad_contact`（`touchpad-layout.patch:779-830`；button-modes 后为 `touchpad_contact_with_keyboard` 包装）先看 `touchpad_contacts.context`（`World/Inventory/Pause/Chat`，由 `reset_touchpad` 设置）；`Started` 时先命中 custom（倒序、上覆下，`showInKeyboardMouseMode` 过滤），否则（旧版）内建菜单 Esc / 键盘；custom 没命中且 `World` 时再试内建 controls。新 `touch-layout-editor` 的 `layout_edit` 在 `route_touchpad_event` 的更前面（`touch-layout-editor.patch:250-267`）先吃“移动内建控件”的手指。
- **状态机**（`Contacts`）：
  - `fingers: BTreeMap<u64, Option<Contact>>`；`None` 表示“已取消/已 reset 但还欠一个 release”的认领位（`touchpad.rs:566-572`（旧树））。`touchpad_contact_was_reset(id)` 为真走“只消费、不产生新点击”的路径（旧树 575-578）。
  - `begin` / `update` / `repeats` / `reset`（`touchpad-layout.patch:602-651`，button-modes 重写语义）。**当前 trigger 语义**（`docs/.codex/memory.md:72`；`touchpad-button-modes.patch:650-720`）：`tap` = 按下即按、抬起释放（不再有旧 `Click` 的“松开才 click”）；`hold` = 点按锁定 latch；`repeat` = 定时点击（`REPEAT_DELAY/INTERVAL`）；旧文件缺 `buttonModesVersion` 时 tap/hold 读成 hold。
  - `Delivery { consumed, edges: Vec<Edge>, swipe: [f32;2] }`（`touchpad.rs:574-579` 旧树）；`Edge = Press | ComboPress | Release | Click | Modifier`（`touchpad-layout.patch:462-470`）。
  - 组合键：`Binding::parse` 排序（modifier → F3 → others）（`touchpad-layout.patch:156-193`）；`press`/`release_holds` 处理“某设备仍持有就不释放”（`touchpad-layout.patch:534-593`）；`Edge::Modifier` 同步到 `touchpad_modifiers`。
  - `swipe`：`update` 中若 `contact.swipe` 记相对位移，`route_touchpad_event` 转 `camera_delta` → `look_turn`（`touchpad-layout.patch:1668-1714`）。
  - 视角灵敏度 `touch_sensitivity`（HEAD 0.5..10.0：`ios-touch-sensitivity-range.patch`；旧树 0.5..2.0，旧树 136-148）；`touchpad_opacity` 两层相乘（旧树 150-193, 864-866）。
- **场景/焦点清理**：`reset_touchpad(context)` 对 hold/tap 生成 release；`reset_touchpad_context`（`touchpad-layout.patch:1614-1640`）在 context 变化时调用并 `apply_touchpad_edges`；进入 Chat 调 `clear_world_touch_for_chat` 保留 world 手指的认领（旧树 876-882）；`sync_touchpad_context` 比较 `touchpad_screen`（旧树 854-864）。

### 2.4 从 Edge 到游戏状态：唯一的合成出口（最关键接缝）

`apply_touchpad_edges`（`touchpad-layout.patch:1716-1772`）把 `Edge` 映射成：
- `ComboPress(Key)` 且 World 且是 debug 键组合 → `touchpad_debug_key` 走 debug 专用入口；
- `Press|ComboPress(input)` → `set_touchpad_input(..., true)`；`Release(input)` → 如有 `touchpad_debug_modifier` 则清 debug 再 `set_touchpad_input(false)`；`Click(input)` → press，再在“未被其他触点持有”时 release；
- `Modifier(key, pressed)` → `horizon_client_input::modifiers::set_key(&mut touchpad_modifiers, &mut touchpad_modifier_keys, ...)`（与实体键盘 `self.modifiers` 分开，合成时 `input_modifiers()` 取并集，`play_input.rs:62-64`）。

`set_touchpad_input`（`touchpad-layout.patch:1774-1814`；0049/0060/0064 增补）：
| Input | 处理 |
| --- | --- |
| `Keyboard` | 按下 → `toggle_keyboard_input()`（IME/聊天，`pointer_capture.rs` 旧树 376-398） |
| `Key(key)` | `set_key` 记 `touchpad_modifiers`（0064）、debug F3 特判；`mapped_key_from_source(key, pressed, false, Source::Touchpad)`；`with_user_input(true, touch_key_input)` 通知 mod 映射（0060） |
| `Mouse(button)` + `Context::World` | `mouse_mapping(button, pressed, Source::Touchpad)`（0049/0060 前有 `touch_mouse_button_input` pre-hook；左键另外置 `attack_clicked` 走 `apply_touch_attack`） |
| `Mouse(button)` + 菜单上下文 | 若 `touchpad_menu_context()==Some(context) && touchpad_screen==Some(screen)`，**合成 `WindowEvent::MouseInput` 进 `handle_window_event_inner`**（把菜单当鼠标用）；否则 `track_drag_button` 处理 release（旧树 1002-1037） |

往下游（`play_input.rs`，旧树行号）：
- `mapped_key_from_source(key, pressed, repeat, source)`（192-231）→ `settings.keys.translate_all(key)` → `mapped_key`；若 key 是鼠标默认键而当前无键盘上下文，则 `mouse_mapping(button, ..., source)`。
- `mapped_key`（239-306）：toggle sneak/sprint 用 `toggle_held_elsewhere` 保护多设备（155-180）；普通键 `self.keys.press/release(key, source)`（`HeldKeys` 位掩码）；再 `key_pressed(key, raw)` 进屏幕/Game 逻辑；`repeat` 只对 `key.drop` 等例外继续。
- `mouse_mapping`（395-405）→ `play_mouse` → `mouse_mapping_set_down` + `mouse_mapping_click` → `left/right` latch、`pvp_click`、挖矿/使用（`play_input.rs:443-465`）。
- `apply_touch_attack`（旧树 324-349）：touchpad 的**左键在主路径不是它**；它服务 `touch_attack_down`（keypad/pixel 的 `MouseLeft` 标签经 `apply_touch_key_events` 得到 `attack_clicked`）。释放时调 `mouse_mapping_held_elsewhere(button, Source::Pad)`（注意传的是 `Pad` 而不是 `Touchpad`）——这是 **推断的多设备缺口**。
- **mod 钩子**：0049/0060 给触摸键补了 `touch_key_input`（`native_key_mappings.rs` 新增，0049:157-170）和 `touch_mouse_button_input/post`；`native_touch_input` 是更早的“模组可以 cancel 一根手指”钩子（`pointer_capture.rs` 旧树 187-200）。

### 2.5 认领、移动、抬起、取消、清空

| 事件 | 触控层动作 | 证据 |
| --- | --- | --- |
| 触摸开始 | `track_ios_touch` 记 `ios_direct_touches` 并切回触控模式；mod 可 cancel（→ `cancel_touchpad_contact` + `touch.ignore`）；`touchpad_contact(Started)` 命中→`begin`；否则 pad/pixel 的 `land` 分配 Role（Look/Move/按钮…） | 旧树 41-60, 187-203, 583-630；`touchpad-layout.patch:779-830` |
| 移动 | touchpad：`update(Moved)` 更新 `inside`、swipe、repeat 计时；`swipe` → `look_turn`；pad：`update` 返回 `turns` → `camera_delta` → `look_turn` | `touchpad-layout.patch:616-651, 1668-1714`；旧树 243-264 |
| 抬起 | touchpad：`Ended` → hold/tap 的 release 或 tap 的 press（由 button-modes 语义决定），随后移除联系人；pad：`lift` 按 Role 触发 tap/sneak/extra release；`key_events` 交给 `apply_touch_key_events` | `touchpad-layout.patch:616-651`；`touch.rs` 旧树 512-560, 813-853 |
| 取消 | `TouchPhase::Cancelled` → touchpad `update(Cancelled)` 只释放不点击；pad `cancel()` 清 pending/tap/holding；mod cancel 走 `cancel_touchpad_contact` | 旧树 220-222, 562-575, 880-890 |
| 场景切换/焦点丢失 | `reset_touchpad_context(None)`；`clear_world_touch_for_chat`；keyboard-mouse 模式切换时 `touch.clear()`/`clear_pixel_touch`；`window_handler` `Focused(false)` → touchpad reset | `pointer_capture.rs` 旧树 20-38, 834-852；`touchpad-layout.patch:1212-1215` |
| 硬件/手柄隐藏 | `touch.set_touchpad_hardware_mode(active)` → 过滤 `showInKeyboardMouseMode`；gamepad 连接隐藏所有触控并 reset | `touchpad-hardware-mode.patch:95-115`；`ios-gamepad-touch-visibility.patch`（`game.rs` 10362+） |
| `clear` 的边界 | `touch.clear()` 只清 pad/pixel 的 `fingers`、`key_events`、latch；**不清 `touchpad_contacts`**（由 `reset_touchpad_context` 单独清并生成 Edge release） | 旧树 `touch.rs:763-793`；`pointer_capture.rs:834-852` |

### 2.6 菜单虚拟鼠标 vs 世界 grab（两态所有权）

**菜单态**（`gui_takes_touch()`：不在 `Playing`、有 title/sign/prompt/book/dialog 等，`pointer_capture.rs` 旧树 66-76）：
- `ios_menu_pointer_enabled()`（0048）＝`(ios_virtual_mouse_active() || own_pointer) && (gui_takes_touch() || title) && !ios_touch_hub_open() && focused`；其中 `ios_virtual_mouse_active() = ios_virtual_mouse_mode() && !ios_hardware_mouse()`（0048:26-29），`own_pointer = ios_hardware_pointer_own() && ios_hardware_mouse()`（0046/0048）。
- `ios_menu_pointer`（`ios_menu_pointer.rs` 新文件，0025:276-552；0030 增补 grip/offset/geometry；0034 把 grip 归零取消；0038 支持 launcher 的 `menuButtons` 分开 L/R 位置；0068 加 `scale`）用 `contacts/owner/secondary/scrolling` 实现：单指拖相对光标、轻点（<500ms）左键、长按（≥500ms）右键、双指滚轮、点 L/R 按钮的 press/release；`reset()` 释放所有按住的按钮。
- 渲染：`ios_menu_pointer_buttons_shown()`（0048）= `ios_virtual_mouse_menu_active()` ∧ `screen ∈ {Inventory, Creative, Paused, Chat}` → 画 L/R（标题不画）；`sync_ios_menu_pointer_pair` 从 `touch.settings.menu_pair_for(uses_launcher_keypad())` 读 `keymap.json` 的 `menuButtons.<controller>.l/r/scale`（0038/0068）。
- 触摸→虚拟鼠标的入口：`route_ios_menu_pointer`（0025:217-256）把触摸 `Phase` 转 `ios_menu_pointer::Phase`，发 `Action::{Cursor,Button,Wheel}`，`apply_ios_menu_pointer` 再发 `WindowEvent::{CursorMoved, MouseInput, MouseWheel}` 进普通 `handle_window_event_inner`。`Action::Save` 写 `ios-menu-pointer.json`（0030）。
- shell 侧开关：`NCLRVirtualMouseMode` 来自 `NCLRInputPreferences.virtualMouse`（`main_l1.m:3725,3738`）；`NCLRVirtualMouseActive() = NCLRVirtualMouseMode && mouse == nil`（`main_l1.m:1771-1773`）；`NCLRVirtualMouse.attach`（`main_l1.m:3374-3380`）只调 `horizon_ios_set_virtual_mouse_mode(...)` 和 speed；**真正的光标/点击/滚轮全在引擎**。另 engine 用 `entry::set_ios_menu_open(gui_takes_touch())`（`ios-menu-open.patch:38-43`）告诉 shell 可滚；无虚拟鼠标时 shell 的 `NCLRMenuWheel` 用双指 pan → `horizon_ios_hardware_mouse_scroll`（`main_l1.m:3413-3492`）——这是**第二条滚轮合成路径**（虚拟鼠标开时它 detach，避免重复）。

**世界态**（`Screen::Playing`、无 GUI）：
- 触摸 → `route_touchpad_event`（touchpad）或 `touch_event`（pad/pixel）；`look` 通过 `camera_delta`/`look_turn`，不经过 `capture`。
- 只有**硬件鼠标**能 grab：`io` 侧 `ios_mouse_used`（0033:126-170）在 `DeviceEvent::MouseMotion`（非零）/`Button` 且 `ios_hardware_mouse()` 时 `set_ios_keyboard_mouse_mode(true)`，并在世界首动 `capture(true)`；`capture_loaded_world` 在 iOS 无硬件鼠标时直接 return（0033:155-161）。
- `capture(true)`（0047 移除 iOS 特判后）真调 `window.set_cursor_grab(Locked)`（或 Confined，iOS 只支持 Locked）；iOS winit 实现见 `port/winit/src/platform_impl/ios/window.rs:324-354`（没有 `UIPointerLockState` 时，iPhone 若接了 GCMouse 则 `set_mouse_captured(true)` 并返回 Ok；iPad 走 pointer-locked view controller；`set_cursor_visible` 在 iOS 是 no-op，靠 `update_mice`/`DRAWN_POINTER` 决定）。
- **硬件的菜单态**：`ios_menu_pointer` 只在 `own_pointer`（手机，或 iPad 且 `lockHeld`）时启用；否则 iPad 用 UIKit 自己的系统指针（`NCLRHardwareInput refreshPointerLock` `main_l1.m:2232-2285`）。`0048` 在硬件鼠标断开时 `if ios_hardware_mouse && !mouse && captured { capture(false) }`；并 `winit::platform::ios::set_indirect_pointer_ignored(...)` 控制 UIKit 间接指针是否忽略（0048:10728+ hunk）。
- **触摸与硬件互斥**：`track_ios_touch` 开始触摸 → `set_ios_keyboard_mouse_mode(false)`；`ios_input` 真键盘/鼠标事件 → `set_ios_keyboard_mouse_mode(true)`；`set_ios_keyboard_mouse_mode` 里若 `default_touch_ui_hidden()`（=键盘鼠标模式 && 非 keypad），清 `touch`/pixel/pad 并 `reset_touchpad_context(None)`（旧树 20-38；hardware-mode patch）。`default_touch_ui_hidden` 为假（keypad）时触控保持。

## 3. 外接键鼠与手柄

### 3.1 事件所有权（HEAD 实况）

- **键盘**：UIKit `UIKey` → winit `view.handle_presses`（`view.rs:816-874`）→ `WindowEvent::KeyboardInput`（含 `is_synthetic:false`、`physical_key` 来自 `UIKeyboardHIDUsage`，`hardware_keyboard.rs:94-206`）。shell 的 `attachKeyboard` 是 no-op（`main_l1.m:2416-2422`，注释明说“UIKit owns key events now”）。壳层仍做：`GCKeyboard.coalescedKeyboard` 存在性 → `horizon_ios_set_keyboard_connected`（`main_l1.m:2010`）、`horizon_ios_release_hardware_keys`（失活/断连，`main_l1.m:1948-1959, 2148-2160`）、键重复已不被 shell 处理（`beginKeyRepeat` 仍在但 attachKeyboard 提前 return）。
- **鼠标**：`GCMouse` 的 motion/button/scroll 处理器全在 winit `hardware_mouse.rs`（`install_motion_handler` 179-224、`install_button_handler` 157-177、`install_scroll_handler` 226-247）；shell 的 `attachMouse` 是 no-op（`main_l1.m:2537-2542`）。winit 发 `DeviceEvent::MouseMotion`（已乘 `mouse_look_sensitivity`，仅视角）、`WindowEvent::CursorMoved`（当 `own_pointer && !captured && INDIRECT_POINTER_IGNORED`）、`MouseInput`（当 `captured || own_pointer`）、`MouseWheel`。`reconcile` 每 ~0.5s 重建 handler、轮询按钮底态、失联按钮补 release（`hardware_mouse.rs:249-337`），shell 的 `mouseWatch` 120Hz 调 `horizon_ios_poll_hardware_mouse`（`main_l1.m:2124-2146`；`hardware_mouse.rs:364-373`）。
- **设备标志**：shell `publishHardwareInput` → `horizon_ios_set_hardware_input(attached, mouse, ownPointer)`（`main_l1.m:1973-1984`）；`ownPointer = phone || (pad && lockHeld)`。`horizon_ios_set_keyboard_connected` 单列（0033 新增 `IOS_HARDWARE_KEYBOARD`）。`refreshDevices` 每 watchdog tick 重算（`main_l1.m:1986-2016`；GCKeyboard 掉线 3 tick 防抖）。`NCLRInputRoute`：iPhone≤18 legacy / iPhone≥26 modern / iPad / default（`main_l1.m:939-957`），**引擎触控分流不按系统版本分支**（只 shell/winit 路由不同）。
- **`NCLRInputRouteLegacyPhone`** 保留旧 `NCLRLegacyPhoneInput` 一套指针捕获/UIKit button 逻辑（`main_l1.m:1761-1767, 2834+`），其中 `setButton` 等仍会调 `horizon_ios_hardware_mouse_button` 等旧 C 桥（`main_l1.m:2388`）——与 winit GCMouse 路径**并存于旧路由**，是潜在双发片区（**推断**：其 `attachMouse` 仍 no-op，实际触发面有限）。
- **手柄**：shell 每 tick `NCLRSampleGamepad` → `horizon_ios_gamepad_state(buttons, lx,ly,rx,ry,lt,rt)`（`main_l1.m:1465-1488`；`entry.rs` `set_ios_gamepad_state`）；引擎 `pad/mod.rs` 的 `poll_pads` 消费 → `PadState` → 动作（`Source::Pad`）；`ios-gamepad-touch-visibility.patch` 增加 `ios_gamepad_attached`，`gamepad_hides_touch()` 隐藏触控、使 `active_touchpad_context` 返回 None；`0063` 改 `gamepad/ios.rs` 的 `Handoff`（只挡住 handoff 时仍按住的控件，漂移不吞其他键；`ios_direct_touches` 非空时手柄不可用，`ios_touches_idle` 清陈旧所有权）。`pad/mod.rs` 的 `mouse_mapping(button, down, Source::Pad)`（旧树 766-771）让手柄攻/用共享键鼠映射与去重。

### 3.2 模式切换 / 触控自动隐藏

- `ios_input(event, ...)`（0033:104-124；0063 开头加 `if pad_synthetic_input() { return; }`）：`KeyboardInput{is_synthetic:false}` → `!ime_allowed && ios_hardware_keyboard()` 进键盘鼠标模式；`CursorMoved/MouseInput/MouseWheel` → 仅当 `ios_hardware_mouse()`；其他事件不切。**合成事件（IME/菜单虚拟鼠标）不会切换模式**。
- `ios_mouse_used`（0033:126-170）在 `device_event` 里先调；世界内首动/首键 `capture(true)`。
- `set_ios_keyboard_mouse_mode(true)` → `touch.set_touchpad_hardware_mode(true)`；触摸在 `track_ios_touch` 里切回 false（`touchpad_hardware_mode=false` 后控件恢复）。
- `default_touch_ui_hidden() = keyboard_mouse_mode() && !uses_launcher_keypad()`（旧树 15-17）：键盘鼠标模式下 **keypad 玩家的按键仍保留**（不走 hardware filter），touchpad 玩家只有 `showInKeyboardMouseMode` 的控件显示/命中（`touchpad-hardware-mode.patch:95-115, 138-154`）。`keyboard_button_rect`、`visible`、`draw_touchpad` 均吃此过滤（旧树 80-94, 813-821）。
- 触控开始与硬件接管会 `touch.clear()` + `clear_pixel_touch()` + `pixel_inventory=None` + `pad.inject_state(default)` + `reset_touchpad_context(None)`（旧树 20-38；gamepad 同理）。**注意**：`set_ios_keyboard_mouse_mode(false)`（触摸开始）**不会**清 `touchpad_contacts`；只有 true 时若 `default_touch_ui_hidden` 才清。这是隐藏/恢复场景的边界，现有测试 `hardware_mode_filters_*` 只测被过滤控件不命中，未测“切换瞬间已按住的手指”（**推断**：存在“按住时接管”边界：`reset_touchpad_context` 在 true 时清，但 `touchpad_hardware_mode=true` 后旧 fingers 若未清则会继续产生 edges — 需单测确认）。

### 3.3 冲突 / 竞态 / 未覆盖边界（证据 + 推断）

1. **配置/入口两套坐标**：shell `NCLRTouchpadWorldControls`（`NCLRTouchpad.m:114-130`）与引擎 `world_geometry`（`touchpad.rs:497-540`（旧树））是两份相同默认值；`NCLRTouchpadPreview` 与引擎 `draw_touchpad` 两套绘制；`layout.rs` 与 `NCLRKeymap` 两套 keymap 解析。任何“新默认布局”要改两处（推断：已有漂移风险；当前 15 项数值一致）。
2. **左键 latch 分裂**：touchpad world MouseLeft 走 `mouse_mapping(Source::Touchpad)`；keypad/pixel 的 `MouseLeft` 经 `apply_touch_attack` 的 `touch_attack_down` + `toggles.0[2]`，其释放判断传 `Source::Pad`。`mouse_mapping_held_elsewhere` 对 `Touchpad` 分支又看 `touch_attack_down`（`play_input.rs:422-423`）。三者组合易出现“松手后仍 held”（旧树 324-349；**推断**）。
3. **keypad 用 `Source::Pad`**（0049:109）：与手柄共享所有权位；键盘/触控/手柄同时持有同一 key 时，任何一方 release 的语义按 `Source::Pad` 处理，可能误导 `toggle_held_elsewhere` 的 `Source::Pad | Source::Touchpad` 分支（**推断**，需 `HeldKeys` 级单测）。
4. **`Source::Touchpad` 释放只在 `mapped_key_from_source` 对“key 被映射成鼠标按钮”的释放路径补一次 `mouse_mapping`**（`play_input.rs:210-211`）。键到鼠标的 `shared_default_acts`（旧树 439-442）与 `container_key_clones` 是另一套命中；新合成器若直接发 `mapped_key` 而不 replay 这条分支，可能漏掉鼠标映射的 release（**推断**）。
5. **菜单虚拟鼠标三个互斥判据**：`ios_virtual_mouse_mode`（shell 偏好）、`ios_hardware_mouse`（设备在否）、`ios_hardware_pointer_own`（手机/ iPad 锁定），由 0046/0048 在 `ios_menu_pointer_enabled` 里组合。`ios_menu_pointer_enabled` 还要求 `focused` 且 `!ios_touch_hub_open()`；`active_touchpad_context` 同样要求 focused 与 `!gamepad_hides_touch`。**触控/菜单指针/硬件鼠标在焦点切换或热插拔的一帧内可能短暂同时满足或同时不满足**（旧树 `ios_input` 在 `handle_window_event_inner` 开头、`ios_mouse_used` 在 device_event，时序不同；**推断**）。
6. **`ios_menu_pointer` 的释放包在 `WindowEvent` 合成里**：`reset_ios_menu_pointer` 产生 release 进而 `handle_window_event_inner`，若此时 `screen` 变化或菜单关闭，事件路由可能按新屏处理（0025 的 `reset_ios_menu_pointer`/`clear_native_touch_panel_input` 已处理部分；0048 又在 `handle_window_event_inner` 开头 `reset_ios_menu_pointer`，但真实设备上“触摸已抬起、screen 已变”的竞态仍无专门的设备证据；**推断**）。
7. **触控 hub 死路径**：`6fcadf8`（2026-12-11）删除了 shell 的浮动气泡/设置面板（`git show --stat 6fcadf8`：`NCLRLauncherPageContent.*`、`main_l1.m` 大量删除），但 `patches/ios-touch-hub-*`、`ios-native-touch-panel.patch` 仍在 `prepare-horizon.sh`/`apply-nclrf.py` 系列里；`horizon_ios_set_touch_hub`、`horizon_ios_take_hub_value`、`horizon_ios_take_touch_hub_action` 在 `ios/` 无调用方（`git grep` 仅 `port/horizon-ios/src/lib.rs:201,232,241` 定义）。**推断**：引擎 `ios_touch_hub_open()` 恒 false，相关绘制/输入分支不可达；将来做“合成器 UI”前不要把它当作现役入口。
8. **NCLRMenuWheel 与 ios_menu_pointer 的双滚轮路径**：虚拟鼠标开 → `NCLRMenuWheel detach()`（`main_l1.m:3413-3417`），两指滚轮在 `ios_menu_pointer.event` 里（`patches/0025...:412-413`）；虚拟鼠标关 → shell pan 调 `horizon_ios_hardware_mouse_scroll`。判据 `NCLRVirtualMouseActive()` 与引擎 `ios_virtual_mouse_active()` 都是 `mode && !hardware_mouse`，但分别由 shell `mouse`/`GCMouse.mice.count` 和 engine `ios_hardware_mouse` 决定；**热插拔窗口**可能出现两边同时以为自己在管滚轮（**推断**）。
9. **`NCLRTouchForwarder` 回退路径与 winit view 双路径**：默认只 winit；若 `force-touch-bridge.txt` 打开，overlay 的 `forwardTouches` 与 winit view 都可能收到同一 `UITouch`（forwarder 以 `preDispatchedTouches` 去重，`main_l1.m:1079-1082, 1123-1125`），但仅 `NCLRLegacyTouchDispatch()` 为真时 `sendEvent` 预转发；iPhone≥26 不预转发但 `forwardTouches` 仍可能被调用（`main_l1.m:1006-1018, 1101-1126`）→ **推断**：force 标志下现代 iPhone 可能有重复触摸（需真机/日志验证，不建议新合成器依赖该回退）。
10. **`is_synthetic` 与模式切换**：`ios_input` 只认真实 `KeyboardInput`/指针事件；菜单虚拟鼠标合成的 `MouseInput`、IME 的 Enter/Backspace 都不应切模式（0033 注释 + 0063 `pad_synthetic_input` guard）。新合成器必须显式标 `is_synthetic:true` 或走 `apply_ios_menu_pointer` 同款路径，否则会让“键盘鼠标模式”误触发（**推断**）。
11. **输入被 mod 认领后的取消**：`native_touch_input` 只取消 touchpad/pixel 当前手指并 `touch.ignore`；但 `ios_menu_pointer` 的辨认发生在 `route_touchpad_event` 之前（0025 的 `ios_menu_pointer_owns` 在 loading_screen 最前），如果菜单虚拟鼠标已认领，mod 钩子拿不到该指（**推断**：看 `loading_screen` 顺序，`native_touch_input` 在 `touch_event` 内，晚于 menu pointer）。
12. **手柄与触控**：`ios_direct_touches` 非空时 pad `available=false`；`track_ios_touch` 的 Started 会进集合，Ended/Cancelled 才移除；UIKit 丢 end 会残留（0063 用 `ios_touches_idle` 清陈旧所有权，但只发生在 sample.family.is_some 时；**推断**仍可能短暂锁死手柄）。

## 4. UI / 配置双模型与重复

- **`touchpad.json`**（shell 定义，`ios/NCLRTouchpad.m:400-402`）：`version:1`、`movement`（dpad/joystick）、`interaction`（touch/crosshair）、`sensitivity`（shell 与 HEAD 引擎均为 0.5..10：`NCLRTouchpadMaximumSensitivity=10.0`（`NCLRTouchpad.m:47`, `NCLRTouchpadSensitivity` 83-87）；引擎由 `ios-touch-sensitivity-range.patch` 把旧 0.5..2.0 放宽）、`opacities`（四场景）、`defaultsVersion:4`、`buttonModesVersion:1`、`layouts`（world/inventory/pause/chat），每记录 `id/x/y/width/height/opacity/trigger/swipe/repeatRate/key/keys/label/background/showInKeyboardMouseMode`。保存是整包原子写（`NCLRTouchpad.m:541-592`）。
- **`keymap.json`**（keypad 与共享设置）：shell `NCLRKeymap` 解析 `layout`、`bindings`、`combinations`、`labels`、`keyOpacities`、`hidden`、`deletedKeys`、`triggerModes`、`swipeThrough`、`menuKeys`、`menuButtons` 等（`main_l1.m:3778+`，`NCLRKeymap` 接口 3821-...；`keyLayoutSnapshot` 8928-8935）= 引擎 `touch/layout.rs::Settings::apply_launcher_keymap`（383+）与 `touchpad.rs::launcher_input`（`touchpad-layout.patch:337-360`）/`Binding`。另有 `touch-overrides.json`（`touch-layout-editor.patch:73-114, 222-245`，只存 world builtins 几何；`layoutEditor` 开关）、`touch-preset.json`、`touch-layout-export.json`（`ios-touch-layout-presets.patch`）、`ios-menu-pointer.json`（0030 `ios_menu_pointer_store.rs`）、`Documents/touchpad-backgrounds/*.png`。
- **编辑器**：`NCLRTouchpadEditorController`（`NCLRTouchpad.m:1374+`）与 `NCLRTouchpadPreview`（970+）全部是 shell UIKit 绘制/交互；引擎只有 show-而 read/parse；`NCLRTouchpadProfile` 的 `NCLRTouchpadControlVisible`（596-604）在 dpad 时隐藏 sprint、在 touch 交互时隐藏 attack/use，与引擎 `touchpad.rs` 的 `visible` / `Control::from_launcher_id` 的可见性判断是两套实现（**推断**：可能规则漂移）。
- **重复的“默认几何”**：对照 `NCLRTouchpad.m:114-130` 与 `touchpad.rs:497-540`（旧树），15 个内建的世界默认值当前一致（逐项核对）；但两份源码、两处修改，没有共享常量（**推断**：后续改动容易不一致）。
- **UI/设置与引擎的桥接**：`NCLRInputPreferences`（`main_l1.m:3685-3762`：virtualMouse、mouseSensitivity、mouseLookSensitivity、gyro…）→ NSUserDefaults + 环境/`horizon_ios_*`；`NCLRReadTouchpadProfile`（3573-3583）→ save；`NCLRActiveTouchController`（3585-3605）→ `HORIZON_IOS_TOUCH_CONTROLLER`；`NCLRKeymap.shared` 直接读写 `keymap.json`（`main_l1.m:3846-3852+`）。
- **文件时效**：`NCLRTouchpadProfile.load` 读的是 shell 写的 `touchpad.json`；引擎 `Profile::load`（`touchpad-layout.patch:387-418`）同一路径；`touch-layout-editor` 的 `touch-overrides.json` 引擎写、launcher 不知情（只有面板读/写，`ios-touch-layout-reset` 会删）。**两写者**：shell 编辑器与引擎 in-game layout editor 都可能写布局（分别写 touchpad.json 与 touch-overrides.json，不冲突但合起来才是实际布局）。
- **keypad vs touchpad 双控制器**：`TouchControls` 同时存在 `use_launcher_keypad` 与 `touchpad` 分支；`default_touch_ui_hidden` 的 keypad 例外、`showInKeyboardMouseMode` 只对 touchpad 生效、`swipe/trigger` 对 keypad `extra_buttons` 另一套（`touch.rs:635-653` 0064/0070 变更）。**合成器如果只接 touchpad 一侧，会漏 keypad（反之亦然）**。

## 5. 接入点评估与推荐

### 5.1 三个候选

| 方案 | 优点 | 代价/风险 | 判断 |
| --- | --- | --- | --- |
| **A. 引擎 touchpad 内抽纯合成状态机** | 已有 `Contacts/Profile/Layout/Edge`，零 UIKit 依赖，`cargo test -p horizon-client-render --lib touch::` 可测；`Delivery` 已是意图 IR | `touchpad.rs` 只懂 profile/context，不懂 `Screen`/GUI/title/IME/mod 钩子/多设备去重/菜单指针；若把“合成”全部塞进去，要么重复 `pointer_capture`/`play_input` 的逻辑，要么让它拿到 Game 依赖而失去可测性 | **做纯核，不做全部** |
| **B. Horizon 既有输入层（`mapped_key`/`mouse_mapping`/`Source`）统一入口** | 唯一已具备跨设备所有权、toggle、screen 语境、mod 钩子的层；`Source::Touchpad` 已是现成契约；`apply_touchpad_edges`/`set_touchpad_input` 是现成单一出口 | 改 Game 级代码，编译成本高；`Source` 分支散在 `play_input.rs`/`pad`/`pointer_capture.rs`，新增/调整需全量检查（编译器可帮找 match） | **推荐主入口** |
| **C. shell 原生合成后发给引擎** | 可直接用 UIKit/GameController；对“外部键盘映射/系统级手势”最灵活 | shell 看不到 `gui_takes_touch`/Screen/IME focus/mod cancel；会与 `ios_menu_pointer`、`route_touchpad_event`、`touch_as_mouse`、`menu_mouse_touch` 重复；C ABI 已经只有原始事件通道，合成后只能发“伪键鼠”，丢掉 Source 去重与语境；且旧 `NCLRLegacyPhoneInput` 说明这条路已造成双发片 | **只保留设备事实上报** |

### 5.2 原对比建议（“B 为单一应用边界，A 为纯核”——已被壳层方向覆盖）

- 在 `crates/horizon-client-render/src/touch/` 新增**纯、无 IO、无 winit `Window` 的状态机**（例如 `synthesizer.rs`，或 `touchpad.rs` 内新 `Synth` 类型）：输入 `(contact id, phase, point, time, Context)` + 静态 profile，输出 `Vec<Intent>`。`Intent` 建议是现有 `Edge` 的泛化：
  `KeyPress/KeyRelease(KeyCode, modifiers)`、`MousePress/MouseRelease(MouseButton)`、`Wheel([f32;2])`、`Look([f32;2])`、`Tap/Click`、`MenuPointer(...)`、`Text(...)`。纯核复用 `layout::contains/placement/rect`、`launcher_input`、`Binding::parse`、`Trigger` 语义，**不要把 `TouchControls` 的绘制/设置耦合进来**。
- 在 `crates/horizon-client/src/game/interface/pointer_capture.rs` 保留并**收敛**唯一应用入口：`apply_touchpad_edges` → `set_touchpad_input`。把 keypad 的 `apply_touch_key_events` 也视为同一“合成意图”的另一个生产者，但**输出语义统一**（建议 keypad 的触摸键也使用 `Source::Touchpad` 或新增 `Source::Synth`，不再 `Source::Pad`；`pad` 自己的 `Source::Pad` 留给真实手柄）。
- **`Source` 扩展**：如新合成器是“第三类设备”，要在 `held.rs` 的 `Source` 扩展。⚠️ **审阅更正**：补丁链后来新增了 `TouchSneak = 32`、`TouchJump = 64`、`TouchSprint = 128`（`touchpad-sneak.patch:9-18`、`ios-gameplay-controls-and-recipes.patch:9-18`、`ios-controller-experience.patch:453-467`），加上 Keyboard/Pad/Touchpad/Agent/Mod 共 **8 个 Source，u8 位已满**；不能按旧树说的“还有 3 个空位”或“第六个 Source”来算。若扩展必须先把 bits 改为 u16 并检查所有 match/位运算。然后必须同步所有依赖 Source 的判定：
  - `play_input.rs`: `mapped_key_from_source`、`toggle_held_elsewhere`、`mouse_mapping_held_elsewhere`（`Source::Pad | Source::Touchpad` 分支）、`mapped_key` 的 toggle 分支；
  - `pointer_capture.rs`: `apply_touchpad_edges`/`apply_touch_key_events`/`apply_touch_attack`（其传 `Source::Pad` 的调用）；
  - `pad/mod.rs` 的 `mouse_mapping(..., Source::Pad)` 与 `input_holds`；
  - `held.rs` 的单测（tests 在第 139-182 行）。
  **原建议：优先复用既有 Source 语义，不要贸然加新 Source。** 壳层方案第一切片走 `Source::Keyboard`（`is_synthetic` 键），未加 Source；这带来的硬件/触控同源取舍见 implementation §9。
- 文本与菜单：不要经 `mapped_key`。文本走 `WindowEvent::Ime(Ime::Commit)`（`view.rs:676-728`；`hardware_input.rs:53-70`；`horizon_ios_text_commit`）；菜单动作走 `deliver_menu_label`（`tap_label`+`apply_touch_key_events`，旧树 315-322）或合成 `WindowEvent::MouseInput`；虚拟鼠标走 `ios_menu_pointer` → `WindowEvent`。所以“单一入口”应是**意图派发器**，对每个 sink 调用既有入口（`mapped_key_from_source`、`mouse_mapping`、`look_turn`、`toggle_keyboard_input`、`handle_window_event_inner`），而不是一个万能 `key_press()`。
- 不要动 shell（C）：`NCLRVirtualMouse`、`NCLRMenuWheel`、`NCLRTouchForwarder` 保持“设备事实 + 原始触摸”；新增设置也只读写 JSON + env，不进行键鼠合成。

### 5.3 具体接缝（改哪里）

1. **纯核新增**：`crates/horizon-client-render/src/touch/synthesizer.rs`（新文件）；`touch.rs` 里 `mod synthesizer;` 或由 `touchpad.rs` 用 `super::...` 暴露 `pub fn synth_contact(...) -> Vec<Intent>`；只在 `touchpad-layout.patch` 之后追加 1 个小 patch（见 5.5）。
2. **应用适配**：`pointer_capture.rs` 的 `apply_touchpad_edges` / `set_touchpad_input`（`touchpad-layout.patch:1716-1814`）——把 `Intent` 映射到现有调用；`route_touchpad_event`（1668-1714）负责 scene/context/swipe 与 layout-editor 优先级，保持不动。
3. **Source**：`held.rs:10-32` + `play_input.rs:155-231, 395-435` + `pointer_capture.rs:324-349, 940-1039`；若引入 `Synth`，先写 `HeldKeys` 级单测再改 Game。
4. **菜单指针**：`ios_menu_pointer.rs`（0025:276-552；0030 的 `Pointer`）；若要“合成器也发菜单点击”，走 `route_ios_menu_pointer`/`apply_ios_menu_pointer` 既有 `Action`（`Cursor/Button/Wheel/Save`），不要直接发 `WindowEvent` 绕过归属。
5. **触控→键鼠 view 合成**：`set_touchpad_input` 的菜单 `MouseInput` 合成是现有接缝（旧树 1018-1037），但它依赖 `touchpad_screen == Some(screen)`，新入口必须保留这个“屏幕没变才发”的守门。
6. **不要新增**：第二个 `ios_menu_pointer`、第二个 `TouchControls::clear`、第二个 `Source` 状态；不要复制 `NCLRMenuWheel`；除非清理死代码，否则不要碰 `ios_touch_hub_*`。

### 5.4 最小可测试种子（建议顺序）

1. `crates/horizon-client-input/src/held.rs`：`HeldKeys` 多 Source 持有/释放/`release_source`（已有 3 个测试：`a_key_stays_held_while_any_device_holds_it`、`a_script_holds_a_key_by_itself`、`untagged_inserts_and_removes_act_as_before`，`held.rs:143-181`）；加：新 Source 与 `Touchpad` 交叉、release 幂等。
2. `horizon-client-render/src/touch/touchpad.rs` 的 `#[cfg(test)] mod tests`（旧树 1141-1640）：参照 `hardware_mode_filters_world_controls_and_restores_them_after_disconnect`（`touchpad-hardware-mode.patch:219-243`）、`hardware_mode_respects_each_menu_button_and_ignores_hidden_overlaps`（246-277）、`hold_swipe_and_scene_change_release_exactly_once`（旧树 1347）、`chat_transition_releases_old_controls_and_consumes_their_lifts`（1289）、`native_touchpad_boat_dpad_moves_forward_and_back`（`0069...:112-130`）等；加：合成器 intent 的 tap/hold/repeat/取消/reset/场景切换/hardware 过滤/锁定后 release。
3. `crates/horizon-client/src/game/interface/pointer_capture.rs` 的 touchpad 路由测试（`touchpad-layout.patch:1582-1816` 新增的 `mod tests`）；`play_input.rs` 的 `map`/held-elsewhere 测试；如已存在，`pad/parity_tests.rs`（旧树 251-280）可参照。
4. `ios_menu_pointer.rs` 的测试（0025:470-552；0030:336-496）在原文件里有 `#[cfg(target_os="ios")]`，**不能**在 Mac host 直接运行；它们只作为 iOS 目标测试/回归基线：`relative_drag_and_tap`、`hold_once_and_cancel`、`two_fingers_scroll_without_clicking`、`duplicate_button_contact_is_owned_without_early_release`、`explicit_button_releases_on_reset`；以及 `ios_menu_pointer_store.rs` 的 round-trip。
5. `crates/horizon-client-render/src/touch/tests/mod.rs`（旧树存在；0070 增 `extra_button_presses_do_not_play_a_ui_click`）与 `layout.rs` 测试（`apply_launcher_keymap` 的 keymap 兼容：`0064` 的 `keypad_loads_legacy_and_separate_chords_with_the_same_first_key`）。
6. 不建议在本轮跑 `horizon-client` 的完整世界测试（需要 `HORIZON_TEST_RESOURCES`）；`cargo test -p horizon-client-render --lib touch:: --profile fast -- --skip touch::draw::tests` 是文档化的触控专项基线（`AGENTS.md` 第 8 条；HANDOFF 第 9 条）。

### 5.5 如何避免大补丁失配

- **只加新增文件 + 极少 edit**：把纯合成器放新模块，主树只改 1-2 个调用点；避免重写 `touchpad.rs`/`pointer_capture.rs` 大段（当前这些文件已被 10+ 补丁叠加，行号极不稳定）。
- **两个系列分别排序**：
  - `scripts/prepare-horizon.sh:86-254` 的 `touch_patches=(...)` 正序应用（并在 `ios-all.patch` 前反序移除；`test-wasm-std.py:188-200` 维护其逆序）；
  - `scripts/apply-nclrf.py` 的编号补丁系列（`0032`、`0047`-`0049`、`0060`-`0064`、`0069`-`0071` 等）。
  新补丁要放进**正确的系列**（`prepare-horizon` 的 touch_patches 还是 `apply-nclrf.py` after 006x），并更新 `scripts/test-wasm-std.py` 的逆序清单（AGENTS 第 4 条）。**不要**把新补丁塞进 `ios-all.patch`。
- **必须从干净基线 prepare**；`.local/horizon` 只做阅读辅助，不能当基线（其 mtime 2026-12-14 22:00:46；缺 `ios_menu_pointer.rs`、`touch-hitbox`/`touch-attack-speed`/`touch-layout-editor`、`0047+` 等）。当前 `crates/horizon-client-render/src/touch/` 是 2026-11-26 的旧快照（只有 `draw.rs`、`layout.rs`，且 `layout.rs` 614 行 vs 旧准备树 952 行）——**不要读它下结论**。
- 每个 patch 先 `git apply --check`（干净副本）、prepare 两遍字节一致、逆序可移除（AGENTS 1-5）；不要用 `.local/horizon` 生成 patch。
- 优先在旧准备树 `.local/horizon` 上先做纯 `horizon-client-render` 编译/单测（无 Game 依赖、快）；`horizon-client` 的改动等 prepare 后再说。不要为了过一个点改 `Settings`/`Profile` 的 serde 字段而不加默认值（旧 JSON 兼容，`#[serde(default)]`；见 `touchpad-hardware-mode.patch:28-33`）。
- 记录“哪些必须一起改”：新增 `Source` 必须同一 patch 改 `held.rs`、`play_input.rs`、`pointer_capture.rs`、`pad/mod.rs`；新增 `Intent` 必须同步 `apply_touchpad_edges` 的 `match`（编译器可用 exhaustiveness 兜底）。

## 6. 验证边界与测试命令（**本轮未运行**）

- `AGENTS.md` 第 8 条触控专项（基线，非本轮结果）：
  `cargo test -p horizon-client-render --lib touch:: --profile fast -- --skip touch::draw::tests`
  应在从当前仓库重新 prepare 的 Horizon 树上跑。`.local/horizon` 当前**不能**代表 HEAD（缺 `0025` 等），跑出的数字只对它自身（2026-12-14）有效。
- 壳层 UI 编译检查：`scripts/check-launcher-source.sh --compile`（`docs/.codex/memory.md` 提及；不编译引擎，只查混合 ObjC/Swift 编译）；IPA 校验：`scripts/verify-launcher-ipa.sh`；打包入口 `scripts/build-launcher.sh`（不要在本调研中运行）。
- 补丁/准备验证：`scripts/prepare-horizon.sh`（干净树）；`scripts/test-wasm-std.py` 的 fresh vendor + 逆序反装检查（覆盖 prepare-horizon 系列，不含 `apply-nclrf.py` 的编号补丁——这是现有清单边界）；`scripts/apply-nclrf.py` 顺序应用。
- 可用的纯逻辑测试（快，适合下轮）：`held.rs` 单测、`touch/touchpad.rs` 的 `#[cfg(test)]`、`touch/layout.rs` 的 keymap 解析测试、`ios_menu_pointer.rs` / `ios_menu_pointer_store.rs` 单测、`touch/tests/mod.rs`。这些在 `horizon-client-render` 或 `horizon-client-input` 里，不需要资源。
- 需要资源/较长：`horizon-client` 的 `touchpad-layout` 路由测试（`pointer_capture.rs` 的 `mod tests`）、`pad` 相关、任何涉及世界 tick/`HORIZON_TEST_RESOURCES` 的测试；**本轮不跑**。
- 限制：
  1. 主机测试（macOS/非 iOS）**不编译 `#[cfg(target_os="ios")]` 代码**；`ios_menu_pointer`、`ios_input`、`ios_mouse_used`、`ios_virtual_mouse_menu_active`、`set_touchpad_hardware_mode` 调用链等只能在 iOS 目标或通过 `cargo check --target aarch64-apple-ios`/Xcode 验证；真机触摸/热插拔/系统光标必须真机。
  2. `--skip touch::draw::tests` 会跳过绘制快照/旧样式断言；不要把它当绘制回归。
  3. 旧树 `.local/horizon` 的测试结果不能当 HEAD 通过；`.local/horizon` 目前早于 `0025` 等，不可用。
  4. 本轮没有执行任何构建/测试；所有“测试存在/命令”均为静态证据。
- 现有可当基线的工程：`patches/*.patch` + `scripts/prepare-horizon.sh` + `scripts/apply-nclrf.py`（唯一权威代码状态）；`.local/horizon`（2026-12-14，仅辅助）；`docs/.codex/{memory,features}.md`（人写现状）；`HANDOFF_TOUCHPAD_MENUX.md`（验收条款）；`dist/` 历史包（`v2.0.1-8311e35-public`、`direct-multiplayer*`、`touch-test-*` 等，只是历史验收线索）；`docs/touch-controller.md`（mod 的 `touch_input` 钩子基线）。

## 7. 参考索引（按主题）

- **触摸入口**：`port/winit/src/platform_impl/ios/view.rs:169-188`（touches 回调）、`:571-674`（`handle_touches`）、`:634-660`（indirect pointer→mouse）、`:816-874`（UIKey）；`port/winit/.../hardware_input.rs:21-49`（`send_touch`）、`:118-220`（shell virtual mouse/IME 事件）；`ios/main_l1.m:939-995`（路由）、`:1057-1156`（legacy forwarder）、`:2038-2105`（touch bridge）。
- **winit 硬件**：`port/winit/.../hardware_mouse.rs:31-71`（flags/attached）、`:92-101`（button_event）、`:157-247`（handlers）、`:249-337`（reconcile）、`:339-373`（update/poll）、`:378-401`（accepts/capture）；`hardware_keyboard.rs:1-40`（UIKey→HID、held_modifiers）；`window.rs:324-354`（set_cursor_grab）。
- **C ABI**：`port/horizon-ios/src/lib.rs:50-168, 173-220, 232-262, 285-348, 357-414`；`entry.rs` 旧树 58-200（flags）。
- **引擎 touchpad（纯逻辑）**：`patches/touchpad-layout.patch:98-1154`（新增 `touch/touchpad.rs`）；`patches/touchpad-hardware-mode.patch:24-277`；`patches/touchpad-button-modes.patch`（contact/trigger/`Contacts` 重写）；`patches/touch-layout-editor.patch:48-267`；`patches/touch-hitbox.patch`、`patches/touch-attack-speed.patch`。
- **引擎应用/路由**：`patches/touchpad-layout.patch:1564-1814`（touch_event→apply→set→route）、`:1817-2008`（mod 映射/窗口处理）；`patches/0025-ios-unified-touch-input.patch:24-69, 133-256, 276-552`；`patches/0033-hpe-system-input.patch:104-170`；`patches/0047...`（capture 去 iOS 特判）；`patches/0048...:14-60, 99-112`；`patches/0049-nclr-touch-key-mods.patch:20-194`；`patches/0060...`、`0061...`、`0063...`、`0064...`、`0068...`、`0069...`、`0070...`、`0071...`。
- **键鼠/所有权**：`.local/horizon/crates/horizon-client-input/src/held.rs:10-111`（Source/HeldKeys）；`.local/horizon/.../play_input.rs:62-89, 155-306, 395-465`（modifiers、toggle_held_elsewhere、mapped_key_from_source、mouse_mapping、play_mouse）；`.local/horizon/.../pointer_capture.rs:20-76, 162-349, 484-610, 806-1040`（注意旧树，补丁后行号移）。
- **菜单虚拟鼠标**：`patches/0025...:281-552`（`ios_menu_pointer.rs`）；`patches/0030...`（grip/offset/geometry/`Save`）、`0034...`、`0038...`、`0068...`；`patches/0046...`、`0048...`（`ios_menu_pointer_enabled`/`ios_virtual_mouse_active`/`buttons_shown`）；`patches/0047...`；`patches/ios-menu-open.patch`、`ios-stale-menu-mouse.patch`、`ios-pointer-ownership` 等。
- **配置/UI**：`ios/NCLRTouchpad.m:114-134`（默认控件）、`:209-259`（normalize）、`:408-480`（load/migrate）、`:537-592`（save）、`:596-604`（visible）、`:1374+`（editor）；`ios/main_l1.m:3512-3610`（keymap/touchpad 路径与读取）、`:3685-3762`（InputPreferences）、`:3778-3860+`（NCLRKeymap）、`:8928-8935`（snapshot）；`patches/touchpad-layout.patch:337-460`（launcher_input/Profile/parse/world_geometry）。
- **历史/交接**：`HANDOFF_TOUCHPAD_MENUX.md:31-51`（验收条款）；`docs/.codex/memory.md:39-45, 51-52, 72-75`；`docs/.codex/features.md:63-92`；`docs/touch-controller.md`（`touch_input` / `native_touch_input` 钩子）；`docs/project-notes.md:65-67`。

---

**commit**：`4c8c2232bce5a4b5747a9ad27bc7ede143be61c0`（`feat/keymouse-synthesizer`，2026-12-17 00:42:26 +0800）
**抓取时间**：2026-12-17 01:38 CST
**说明**：本轮为只读调研，未运行构建或测试；`.local/horizon` 为 2026-12-14 22:00 的旧准备树，仅作辅助；所有“当前 HEAD”结论以 `patches/` 正序叠加后的结构为据。
