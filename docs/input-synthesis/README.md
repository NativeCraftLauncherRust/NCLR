# NCLR 壳层原生视图键鼠合成器

- 日期：2026-12-17
- 分支：`feat/keymouse-synthesizer`（NCLR，从 `origin/main` 创建）
- NCLR 基线：`4c8c2232bce5a4b5747a9ad27bc7ede143be61c0`
- RML 对比基线：`df985b81054abb64158db4ff863d6705ee4cb4a8`（`Rust-Minecraft-Launcher` `main`）
- 状态：**有真实代码的原生视图切片；已过 ObjC 编译检查与 host 单测；模拟器预览截图已有；尚未真机验收。**

## 用户方向（本分支的目标）

> “建分支，使 NCLR 的『键鼠合成器』做在壳层的原生视图里，像 RML 一样。我知道改动可能很大，但是我希望你做下去，给我看看效果。”

此前对比阶段曾建议“只放引擎侧”；该建议已被用户明确否决。现在实现的是**壳层 UIKit 原生视图**：触摸识别、控件/手势状态机与键鼠合成在原生层，引擎是标准事件的消费者。

## 这一版做了什么

- 新增原生 `NCLRKeyMouseSynthView`（`UIView`）：截获世界触摸，按 NCLR `touchpad.json` 的**世界布局**（同一份几何）进行摇杆/D-pad、动作键、look、世界 tap/hold、swipe、直触交互，并绘制按下高亮/摇杆拇指/事件 HUD。
- 新增 `NCLRKeyMouseSynthHost`：安装不抢 key 的 overlay `UIWindow`；轮询 `horizon_ios_menu_open()`，菜单/IME/后台时 `reset` 并隐藏，让 raw touch 回到引擎既有菜单路径；回世界再显示。
- 新增纯逻辑核心 `NCLRKeyMouseSynth`（无 UIKit，Mac 可单测）：键鼠输出、组合键顺序、hold 锁存、repeat、多指所有权、组合/取消/reset 释放。
- 新增 C ABI：`horizon_ios_synthetic_key`（winit `is_synthetic=true` 键盘输入，不误切硬件键鼠模式）、`horizon_ios_synthetic_mouse_button`；鼠标位置/滚轮/look 复用既有 `horizon_ios_hardware_mouse_position`、`horizon_ios_hardware_mouse_scroll`、`horizon_ios_add_motion`。
- `main_l1.m` 在游戏启动时安装宿主（默认开；touchpad/keypad/legacy pixel 控制器）；旧 `force-touch-bridge` 在接管时禁用，避免双发。可用 `Documents/disable-native-synth.txt` 或 `NCLR_NATIVE_KEYMOUSE_SYNTH=0` 回退。实体键盘通过独立 `Source::Synth` 与合成键共存；TouchController 模组通过 `touch_input` 认领协议共存；实体鼠标在世界模式共存、在菜单模式让路。
- 独立模拟器预览 harness（同一 `NCLRKeyMouseSynthView`，脚本化四指手势 + HUD）。

**后续切片已全部落地**：菜单/标题虚拟指针原生接管（含双击按住拖动、双指轻点右键）、keypad/pixel 世界控件快照中继、菜单内 keypad 网格原生化、声明式动作/图层与 Pojav/FCL/ZL2/Prisma 布局导入、`Source::Synth` 独立所有权与硬件/合成修饰键词复合、TouchController `touch_input` 认领共存、引擎主动菜单状态通知。当前唯一缺口是**真机验收**。详见 [implementation.md](implementation.md) §9。

## 现在能看的“效果”

![Native key-mouse synth simulator preview](native-synth-preview.png)

iPad Pro 11-inch（M4）/ iOS 18.6 Simulator 上独立预览：`NCLRKeyMouseSynthView` 接收四指脚本手势，HUD 显示合成出的 `KEY ↓ W`、`KEY ↓ D`、`KEY ↓ Space`、`MOUSE ↓ L`、`LOOK +36.0,-14.0`；MOVE 盘拇指在右上，JUMP/ATTACK 高亮。**这是原生视图/合成器的模拟器预览，不是游戏截图，不证明引擎已消费或真机通过。**

复现：`bash tools/keymouse-synth-preview/build-preview.sh /tmp/nclr-native-synth-preview.png`（需已启动 iPad Simulator）。

## 验证状态（如实）

| 项 | 结果 |
| --- | --- |
| `tests/test_keymouse_synth.m` + `test_menu_pointer.m` + `test_control_layout.m` | **PASSED**，0 failures |
| `scripts/check-launcher-source.sh --compile` | **通过**（arm64-apple-ios15.0 ObjC/Swift 对象，包含新视图/核心/宿主） |
| 模拟器预览 | 编译/安装/启动/截图成功；见上图 |
| 引擎 iOS 库 & IPA | **通过**：`libhorizon_ios.a` 构建成功；干净 commit 的未签名 IPA 85,061,600 字节，SHA-256 `5f2e09ed...60b3c`，`verify-launcher-ipa.sh` 通过；详见 [implementation.md](implementation.md) §8 |
| 真机 / 手感 / 菜单切换 / 模组 / 外设 | **未测** |

## 文档

| 文档 | 内容 |
| --- | --- |
| [implementation.md](implementation.md) | 本版实现：文件清单、架构、行为表、不变量、C ABI、验证、限制 |
| [goal.md](goal.md) | 用户新方向后的目标、范围、架构、验收矩阵、后续里程碑 |
| [comparison.md](comparison.md) | RML/NCLR 原始对比证据与判断；含“方向被用户覆盖”的说明 |
| [rml-evidence.md](rml-evidence.md) | RML 证据调研（commit-pinned；附带 20 项 `quartz-core` 单测实跑） |
| [nclr-evidence.md](nclr-evidence.md) | NCLR 引擎内 touchpad/Source/硬件链路证据（供后续菜单/所有权迁移参考） |
| [native-synth-preview.png](native-synth-preview.png) | 模拟器预览截图 |

## 主要风险（全在 goal §7 / implementation §9）

- 原生 overlay window 在真机上的触摸/焦点/键盘/旋转行为未经真机验证；
- 菜单边界靠 80ms 轮询，存在切换瞬间竞态；
- 触控合成的键走 `Source::Keyboard`，与实体键鼠不是独立 Source；
- TouchController hmod 启用时当前自动回退旧路径（未把 `touch_input` 认领先移到原生层，故不能用原生视图 + 该模组同时）；
- `touch` 交互直触“点哪打哪”在真实引擎中的效果未验证；
- 上述任一都不能用单测/模拟器/编译通过替代。
