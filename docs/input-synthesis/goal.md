# 目标：NCLR 壳层原生视图键鼠合成器

> 2026-12-17。分支 `feat/keymouse-synthesizer`，NCLR 基线 `4c8c2232bce5a4b5747a9ad27bc7ede143be61c0`。
> 对比基线 RML（Quartz）`df985b81054abb64158db4ff863d6705ee4cb4a8`。
> 本文是**用户最新指示后的目标**：NCLR 的键鼠合成器放在**壳层原生视图（UIKit）**里，像 RML 的 `QuartzControlsOverlay` / 触摸路由一样。原先“推荐只放引擎侧”的对比结论（保留在 [comparison.md](comparison.md) 的变更说明中）已被此方向覆盖。
> 实现细节和当前完成度见 [implementation.md](implementation.md)。

## 1. 目标陈述

**目标**

> 把 NCLR 的触控 → 键鼠合成从引擎内部的 `touchpad_contact`/`apply_touchpad_edges` 路径，迁到**壳层的原生 UIKit 视图**：原生视图接收触摸、解读布局/手势，输出标准键盘、鼠标、滚轮、视角事件，经窄 C ABI 注入现有引擎 sink；引擎继续负责绘制、菜单/IME、模组、硬件键鼠，不再决定世界触控的键鼠含义。

**用户给定方向（原话）**

> “建分支，使 NCLR 的『键鼠合成器』做在壳层的原生视图里，像 RML 一样。我知道改动可能很大，但是我希望你做下去，给我看看效果。”

**第一切片（本分支）的验收目标**

1. 新增一个可独立运行的**原生 UIKit 合成器视图**（`NCLRKeyMouseSynthView`）+ 纯逻辑核心（`NCLRKeyMouseSynth`），不把控件/手势实现塞进 `main_l1.m` 的巨方法。
2. 世界触摸由原生视图接管；控件几何直接来自 NCLR 既有 `touchpad.json` 的**世界布局**（同一份 profile，不复制默认坐标）。
3. 触控输出**标准键鼠事件**：WASD/Shift/Ctrl/Space/Esc/E/F1/F3/F5/T/Esc...、鼠标左/右/中、光标 move、look delta、滚轮、键盘请求；不直接改游戏状态。
4. C ABI 能从壳层注入**合成键盘事件**（`is_synthetic=true`，不误切硬件键鼠模式）与**鼠标事件**（世界 `MouseInput` 在 iOS 已有免 capture 路径）。
5. 菜单/标题/IME 打开时：原生视图隐藏并 `reset`，raw touch 回到引擎现有菜单路径；回世界时重新显示。
6. 用可复现方式展示效果：host 单测全过 + 模拟器预览截图（真实 view 运行、四指手势与 HUD 事件）。
7. 失败/未测边界如实记录，不把单测/模拟器/编译通过写成真机可玩。

## 2. 范围

### 本轮（第一切片）已纳入

- `touchpad` 的**世界触控**：摇杆/D-pad、动作键、look 拖动、世界 tap/hold、`swipe` 边按边看、直触交互（touch 模式）。
- `touchpad.json` 世界行、`movement`（dpad/joystick）、`interaction`（touch/crosshair）、`sensitivity`、trigger（tap/hold/repeat）、组合键、显隐已由现有 `NCLRTouchpadRuntimeWorldRecords` 读取。
- 原生 view 的按下高亮、摇杆拇指、可选事件 HUD（`debugHUD`）。
- 宿主：安装/移除 overlay window、菜单/IME/前后台生命周期、配置重载、开关与回退。
- C ABI：合成键、合成鼠标按键；复用既有鼠标位置/滚轮/look 入口。
- 独立模拟器预览 harness。

### 留到后续

- **菜单/标题虚拟鼠标搬到原生 view**（当前仍走引擎 `ios_menu_pointer` + `NCLRMenuWheel`；overlay 在这些界面隐藏）。
- **keypad / pixel touch / legacy touch** 的合成迁移（当前仍是引擎路径；原生视图只接管 `touchpad`）。
- **TouchController hmod**：`touch_input` claim 无法由原生 overlay 直接完成；当前检测到启用该模组时整个合成器回退旧引擎路径。后续可把 claim 前移到原生层以支持两者同时。
- RML 的声明式 `ControlAction`/多动作/长按双击/图层/通用布局导入（M3）。
- 实体键鼠/手柄与合成键的**独立 Source**（当前走 `Source::Keyboard`；见风险）。
- 第二指右键、双指 tap、菜单 L/R 重做等 RML 手势。

### 明确不做

- 不完整复刻 RML 的 ObjC overlay（4 份状态机、`sunriseMode` 分支、两套 ABI）。
- 不把 `inputbus`（RML 死契约）或 Sunrise 的 256 丢最旧队列搬进 NCLR。
- 不改引擎的触摸绘制/美术、不重写菜单 UI、不改变用户 `touchpad.json`/`keymap.json` 格式。
- 不把合成器做成第二套 shell 状态机（没有第二次合成；只有一个原生合成器）。
- 不以单测、编译、模拟器截图替代真机验收。

## 3. 目标架构（第一切片）

```
[世界: Screen::Playing, 无菜单]
UIKit touch → 原生 overlay window
             → NCLRKeyMouseSynthView (UIView, 世界全屏)
                 → 读取 touchpad.json 世界行(同一份几何)
                 → NCLRKeyMouseSynth (纯状态机, Mac 可单测)
                 → NCLRKeyMouseEvent (标准键/鼠标/look/滚动)
                 → NCLRKeyMouseSynthHost
                      → horizon_ios_synthetic_key       (is_synthetic KeyboardInput)
                      → horizon_ios_synthetic_mouse_button (MouseInput; iOS 世界免 capture)
                      → horizon_ios_hardware_mouse_position (CursorMoved)
                      → horizon_ios_add_motion          (look → look_turn)
                      → horizon_ios_hardware_mouse_scroll
                 ↓
       引擎现有 mapped_key_from_source / mouse_mapping / look_turn
       （引擎仍在底下绘制 touchpad 美术；世界收不到 raw touch）

[菜单/标题/IME]
UIKeyboard 出现 / horizon_ios_menu_open()==YES
  → Host: resetSynth(发全部 release) → overlay hidden
  → raw touches 回 winit → 引擎原有 ios_menu_pointer / 菜单触摸 / IME
[回到世界]
  → overlay 显示、重读 profile；新触摸重新开始
```

**为什么是壳层原生视图**（用户决定 + 工程含义）

- 与 RML 的同构点：触摸识别、控件/虚拟指针状态机、键鼠事件合成都在原生视图侧；引擎仅当事件消费者。
- NCLR 的特有语义仍由既有 sink/引擎处理：`HeldKeys` 所有权、模组钩子、Screen/IME、硬件键鼠；壳层只发事件，不复制这些。
- 第一切片不新增引擎 patch（当前 HEAD 的 iOS 世界 `MouseInput` 已经不由 capture 门控；`is_synthetic` 已经存在）。新状态机全在原生层，可用 Mac host tests 和模拟器预览迭代。

## 4. 不变量（自动测试优先）

### I1 按下/抬起守恒
- 对每个 `(key usage)`、`(mouse button)`，合成器输出的 down 数 = up 数；`reset` 后不残留。
- 多指按同一控件不提前释放；重复触点不重复 down。
- `cancel` 不产生 click；hold 锁存只在“这次触摸点了锁存”时被 cancel 释放。

### I2 组合键顺序
- 修饰键先下、主键后下；抬起反序。
- 组合键中途取消/抬起：按释放逻辑释放仍 owned 的部分；不留下 Ctrl/Shift 卡住。

### I3 摇杆/D-pad 差分
- 每帧仅发方向变化（W/S/A/D）；回中全部释放；第二根 `move` 触点不抢方向、不泄键。
- 死区 0.35（摇杆）/0.22（D-pad）第一切片常量，后续可由配置接管。

### I4 模式/生命周期
- `menu_open`、键盘出现、App resign/background、`horizon_ios_run` 返回、布局替换 → `reset` + hide。
- 进入菜单后 raw touch 必须回到原引擎路径；回来不复活旧键。
- 菜单隐藏/显示 80ms 轮询是当前折中（后续用引擎事件/显式通知）。

### I5 单一触点归属
- 原生 view 接管 world 后，winit 不应收到同一触摸（独立 overlay window 处于上层）；
- 空白触摸由 look/direct 角色独占；触点在控件间移动不重新分配（直到抬起）；
- 未拥有的 `id` 的 move/end 被忽略；同一 `id` 重复 begin 先清理旧状态。

### I6 事件 sink 是标准事件
- 合成键：`is_synthetic=true`，不触发 `ios_input` 的硬件键鼠模式；
- 合成鼠标：走 `WindowEvent::MouseInput`；不直接写 `physical_buttons`/`touch_attack_down`；
- look：走 `horizon_ios_add_motion` 既有入口；不复制引擎 look 状态；
- 文本/IME：不把任意文字伪装成按键；`keyboard` 按钮先走聊天键，菜单出现后回 IME 既有路径（限制见 implementation §9）。

### I7 可观测/回退
- `debugHUD` 记录最近 8 条标准事件，截图可见；
- `disable-native-synth.txt` / `NCLR_NATIVE_KEYMOUSE_SYNTH=0` 可无条件回退旧引擎路径；条件不满足时不启动宿主。

## 5. 验收场景

### 5.1 已实现的 host 单测（`tests/test_keymouse_synth.m`）

- T01 tap jump → Space down/up。
- T02 attack/use → 鼠标左/右键 down/up。
- T03 摇杆四方向：中心净区、W、右转 W↑D↓、对角 W+D、回中释放、抬起清 pressed。
- T04 多指：摇杆 W + 跳跃 Space，各自释放互不干扰。
- T05 组合键：Ctrl+W 顺序 down，反序 up。
- T06 hold 锁存：Sprint 第一次按下 Ctrl 锁存；抬起不释放；再点释放；cancel 释放本次锁存。
- T07 repeat：`repeatRate=10`，350ms 首重复、之后 100ms；抬起停止。
- T08 look：拖动只产生 look；tap 生成左键点击；≥350ms hold 生成 mining 左键按下/抬起；cancel 不点击。
- T09 直触 touch 交互：Began → CursorMoved + 左键 down，Moved → CursorMoved，Ended → 左键 up。
- T10 `swipe` 控件拖动同时发 look 且保持按键；键盘按钮产生 keyboard event。
- T11 D-pad 方向转换与释放。
- T12 `reset` 幂等、`replaceControls` 释放旧键、第二摇杆触点的防误释放、未知触点无操作、键名→HID 映射。

（共 12 组，66 个 CHECK；实际输出见 implementation §8。）

### 5.2 已做的非真机验证

- `check-launcher-source.sh --compile`：新 .m 编入 arm64-apple-ios15.0 对象；通过。
- iPad Pro 11 M4 / iOS 18.6 Simulator：原生 preview 启动、四指脚本手势、按下高亮、HUD 显示 W/D/Space/L/Look 事件；截图见 `native-synth-preview.png`。
- 注意：截图**不是游戏**，不证明引擎真的被这些事件驱动。

### 5.3 真机验收矩阵（尚为“未测”）

| 场景 | 预期 | 真机结果 |
| --- | --- | --- |
| 启动 → 标题 → 进入世界 | overlay 不挡菜单；进世界显示/接收 touch | 未测 |
| 摇杆上/右/对角/回中 | W/D 等正确变化、停下即停；不粘键 | 未测 |
| Jump/攻击/使用/暂停/背包 | 动作正确；打开菜单时 overlay 消失且不残留 | 未测 |
| 世界拖动 | 视角方向/灵敏度与旧 touchpad 同量级；无加倍 | 未测 |
| crosshair tap / hold；touch 直触 | tap 点击、hold 挖掘；直触“点哪打哪”成立 | 未测 |
| 菜单虚拟鼠标、双指滚动 | overlay 隐藏后原路径可用；回世界不误点 | 未测 |
| 开关 overlay 边界 | 进入/离开菜单的 80ms 窗口无误触/粘键 | 未测 |
| 外接键盘/鼠标、手柄 | 连接时原生 overlay 自动隐藏回退；无重复输入或卡键 | 未测 |
| TouchController hmod | 启用时原生 overlay 自动回退；旧路径可用 | 未测 |
| 前后台/失焦/旋转/来电 | 全 release；恢复后空状态；布局重读 | 未测 |
| 性能 | 输入延迟、帧时间不劣化 | 未测 |

> 真机验收必须用与源码/构建哈希匹配的包并记录设备、iOS、测试标识与日志；未测一律不可写“通过”。

## 6. 里程碑

### M0 — 对比 + 目标调整（已完成）
- 两仓证据、对比文档、用户改方向（壳层原生视图）。

### M1 — 壳层世界合成器第一切片（本分支已写入代码，待真机）
- `NCLRKeyMouseSynth` + `NCLRKeyMouseSynthView` + `NCLRKeyMouseSynthHost`；
- C ABI 合成键/鼠标；`main_l1` 启动/停止接线；旧 touch bridge 回退；
- host 单测、编译检查、模拟器预览；引擎构建/IPA结果见 implementation §8。
- 退出条件：以上验证完成；真机不通过也不阻塞进入下一步，但状态保留“未测”。

### M2 — 菜单虚拟鼠标/窗口生命周期搬到壳层
- 原生 view 接管菜单指针/菜单 L/R/双指滚动，移除/改道 `NCLRMenuWheel` 与引擎 `ios_menu_pointer`；
- 用引擎显式模式事件（或更稳的查询）代替 80ms 轮询；
- 增加第二指右键/双指 tap 等 RML 手势（需确认与现有 L/R 设置共存）。

### M3 — 其余触控源与模组所有权
- keypad/pixel/legacy 也接到原生合成器；`Source::Touchpad` 或新 typed source（注意 8 个 Source 位已满）设计评审；
- TouchController hmod 的触摸认领：回退策略或前移到原生层；
- 实体键鼠/手柄与虚拟源的严格所有权。
- RML 声明式动作/多动作/布局导入作为可选分支。

### M4 — 真机与性能验收
- 按 §5.3 逐项填写；不达标不标 FINAL/RELEASE。

## 7. 风险与开放问题

| 风险 | 影响 | 缓解/现状 |
| --- | --- | --- |
| 原生 overlay 的 `UIWindow` 触碰/焦点行为与 winit 冲突 | 菜单/键盘无响应、焦点被抢 | `canBecomeKeyWindow=NO`、菜单/IME 隐藏 overlay；真机必须测 |
| `horizon_ios_menu_open` 80ms 轮询窗口 | 切菜单瞬间旧手势/新触点竞争 | reset-before-hide、后续改显式模式事件；真机测 |
| 合成键走 `Source::Keyboard` | 实体键盘+触控同时按时所有权合并 | 回退开关；后续 typed source；真机对照 |
| TouchController hmod 与原生 overlay 冲突 | 两者不能同时；模组认领被截 | 已加自动回退（启用该模组时不启动 overlay）；后续 claim 迁移 |
| 世界 look 用 `horizon_ios_add_motion` 的符号/缩放 | 方向反转或速度不对 | 按引擎公式换算；真机调校 |
| touch 交互直触依赖“无 capture 世界 MouseInput” | 点哪不打哪 | 与 crosshair 分离；真机对照；必要时回退 |
| 模拟器/主机测试不等于 iOS 真机 | 假阳性 | 真机矩阵单列；不写“通过” |
| 当前 `Source` 8 位已满、旧结论过时 | 后续所有权改造误判 | 以当前补丁链为准；不要盲加 Source |
| 引擎构建/整包尚未完成 | “能编译”不代表可运行 | 见 implementation §8 的实际结果；不夸大 |

## 8. 本轮边界

- 代码已写入分支，但真机未跑、菜单仍走引擎、TouchController 仅自动回退未做 claim 前移；**不能称功能验收通过或可玩版本完成**。
- **回退**：`Documents/disable-native-synth.txt` 或 `NCLR_NATIVE_KEYMOUSE_SYNTH=0` 恢复原引擎触控。
- 下一步优先级：先把世界切片在真机上走通（方向/灵敏度/菜单切换），再做 M2 菜单迁移和 M3 模组/所有权。
