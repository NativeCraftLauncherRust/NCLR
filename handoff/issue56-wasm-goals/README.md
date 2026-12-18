# 外部验证交接：NCLR wasm 自定义 AI Goal（Issue #56）

本目录是给另一台电脑上的智能体的独立任务包。请在自己的机器/分支上编译、测试并修复；**不要推送 `main` 或 `upstream/horizon-2da1c007`，不要 force-push，也不要改我们的本机目录**。

## 目标

接手一个尚未完成的 wasm 自定义 Goal 实现，完成编译验证、单元/运行时测试，发现问题就修复，并交回可复现的结果。

- WIP 代码在 `.local/goals-2da` 引擎 scratch 中，commit `fea0c64`（父 `1207671`），功能 diff 已导出为同目录的 `issue56-wasm-goals-feature.patch`（41,681 字节）。
- 集成基线是 NCLR 的 `66a5a60`（`main` 当前提交）：其中 `patches/nclr-engine-2da1c007.patch` 准备出的引擎等价于 `1207671`。
- Rust 代码已于此前通过 `cargo check -p horizon-mod-api`（WIP API crate）；**`horizon-client` 的新 native 适配器还没有编译通过/未完成验证**，vocab/api 新单测与客户端集成测试也尚未运行。原机器只有约 15 GB RAM，多 rustc 同时编译会 OOM，因此借你的机器跑。

## 如何取得代码

仓库：<https://github.com/NativeCraftLauncherRust/NCLR>

```bash
git clone https://github.com/NativeCraftLauncherRust/NCLR.git
cd NCLR
git fetch origin handoff/issue56-wasm-goals
git checkout handoff/issue56-wasm-goals   # 本交接分支，只基于 66a5a60 加交接文件
```

准备基础引擎（会使用仓库内 vendor 归档并应用 NCLR engine patch，得到 WIP 的父基线 `1207671` 等价树）：

```bash
export HORIZON_DIR="$PWD/.local/horizon"
bash scripts/prepare-horizon.sh
```

然后把 WIP 功能补丁应用上去：

```bash
cd "$HORIZON_DIR"
git apply --binary --check "$OLDPWD/handoff/issue56-wasm-goals/issue56-wasm-goals-feature.patch"
git apply --binary "$OLDPWD/handoff/issue56-wasm-goals/issue56-wasm-goals-feature.patch"
```

注意：`prepare-horizon.sh` 需要 bash、tar 等 POSIX 工具；Windows 请用 Git Bash/WSL，macOS/Linux 直接跑。工具链需支持 engine 的 Rust 版本（NCLR CI 用 Rust 1.100.0；原开发机用 1.99.1 工具链也能编译）。

## 先读设计

`design-notes.md` 是原实现者的设计/测试计划。核心方向：

- 不改 native Goal ABI；新增 append-only host call `Registrar::attach_wasm_goal`（import **2077**）和 export hook `Hooks::wasm_mob_goal`（export id **299241672**）。
- guest 侧 `WasmGoal / WasmGoalCx / WasmGoalAnswer / WasmGoalWrite / WasmGoalOp` + per-instance state/factory registry。
- `horizon-client/src/mobs/part_goals.rs` 的 `WasmMobGoal` 实现 native `mod_api::Goal`，套进现有 ModGoal/GoalSelector，并在 Mob 构造时挂载。
- native hook 实现文件、vocab 类型/声明、generator/contract 修改都在补丁中；contract 已刷新为 2078 imports / 1028 exports（以补丁内为准）。
- 约束：旧 native Goal/EntityPart 路径不受影响；只允许 wasm 模组注册；新接口只能 append，旧 import/export 编号不能动；不破坏 #60 / infest / Bat API。

## 请在快的机器上跑

建议先快速编译检查，不要一开始就全量 release：

```bash
cd "$HORIZON_DIR"
cargo check -p horizon-mod-vocab -p horizon-mod-api -p horizon-client --lib
```

若编译错误，请保留完整首个错误，定位到具体 crate/文件，修复后继续。可能的重点是 `crates/horizon-client/src/mobs/part_goals.rs` 的 `WasmMobGoal` 适配器及与现有 native Goal/ModGoal 路径的兼容，以及 `crates/horizon-mod-vocab/src/parts/wasm_goals.rs`、`crates/horizon-mod-vocab/src/entity/goals.rs`、`crates/horizon-client/src/game/native_hooks/wasm_mob_goal.rs`（若实际路径名不同以补丁为准）。

然后跑：

```bash
cargo test -p horizon-mod-vocab wasm_goal --lib -- --nocapture
cargo test -p horizon-mod-api wasm_goal --lib -- --nocapture
cargo test -p horizon-mod-wasm --lib
cargo test -p horizon-client --lib wasm_goal -- --nocapture
```

如果测试过滤器没有命中，先 `cargo test -p <crate> --lib -- --list` 找实际测试名；`horizon-client` 的 Game 级测试可能需要 `HORIZON_TEST_RESOURCES` 指向对应版本资源目录（原机器的路径不能在这里直接用；没有资源就先完成 `--lib` 编译、vocab/api/wasm tests，并在报告里说明未跑项）。

原实现新增的测试名线索：

- `wasm_goal_dispatch_keeps_state_per_instance_and_queues_writes`
- `wasm_goal_cx_refuses_invalid_write_inputs_before_queueing`
- `wasm_goal_registration_requires_wasm_and_namespaced_entity`

也应从代码/设计笔记补充至少一个真实的集成/生命周期行为测试（CanUse / Start / Tick / 写动作 / Stop 或 per-instance 状态隔离），若发现设计漏洞请修。

## 约束与注意

- 只在自己的 clone/临时分支里改动，**不要 push 到 main、upstream/horizon-2da1c007 或 handoff branch**；可以 push 到自己的 fork/分支，或把 `git diff` 和日志交回。
- 不要 force-push，不要删除/改写上游已有提交。
- 不要打印/写入任何 token/凭证。
- PowerShell/Shell 中不要给 `$home`、`$HOME`、`$PROFILE`、`$env:USERPROFILE` 赋值或把它们当测试路径删除（历史事故）。
- 若为了修复改变任何 wire 类型/编号，必须保持 append-only 并正确刷新 `abi/nclr-wire-contract.json` 的 source hash/generated_host_sha256；若无法确认，先保留现状并交回错误证据，不要盲改契约。

## 最终请交回

1. 实际使用的基础 commit + 你的修复提交/完整 diff（或 fork 链接）；
2. 每条执行的命令、退出码、测试 passed/failed 数、关键日志；
3. 修了哪些 bug、改了哪些文件、剩余未验证项/外部阻塞；
4. 不要报未实际跑过的步骤为通过。

## 怎么把成果交接回来

推荐在开始修改前，把应用完 WIP 补丁的引擎树做成自己的基线，这样最后一条命令即可导出修复补丁：

```bash
cd "$HORIZON_DIR"
git init
git add -A
git commit -m "base: 1207671 + issue56 wasm-goals WIP fea0c64"
# ... 编译、测试、修改 ...
git diff --binary > issue56-wasm-goals-fix.patch
```

（如果引擎目录已经是 Git 仓库，先保留当前 WIP 状态为一个本地 commit，再提交你的修改，用 `git diff <wip-commit>..HEAD` 导出同样的补丁。）

交回任选一种即可：

- **GitHub fork（推荐，若你能 push）**：把 `issue56-wasm-goals-fix.patch`、`results.md`（命令/退出码/测试计数/日志摘要/剩余问题）放进仓库或直接发到你自己 fork 的新分支（不要 push 官方 main/upstream/handoff），把 **fork 仓库 URL + 分支名/commit SHA** 发回。例如：
  ```bash
  # 在你自己的 NCLR fork 里，从 handoff/issue56-wasm-goals 建分支
  git checkout -b fix/issue56-wasm-goals
  mkdir -p handoff/issue56-wasm-goals/result
  cp "$HORIZON_DIR/issue56-wasm-goals-fix.patch" handoff/issue56-wasm-goals/result/
  # 写入 results.md / 日志，然后：
  git add handoff/issue56-wasm-goals/result
  git commit -m "result: verified wasm custom Goal"
  git push <你的fork> fix/issue56-wasm-goals
  ```
  把 fork 的 `fix/issue56-wasm-goals` 分支 URL 或 commit SHA 发回给用户即可，我们会 fetch。
- **文件包（没有 GitHub 写权限时）**：把以下内容打成 zip 发给用户（用你惯用的聊天/网盘回传即可）：
  - `issue56-wasm-goals-fix.patch`：相对于 WIP 基线的完整修复 diff，`git apply --binary` 可直接应用；
  - `results.md`：每条命令、退出码、测试 passed/failed 数、环境/工具链版本、剩余未验证项；
  - `logs/`：失败/通过的原始日志（可选但推荐）；
  - 可选：你修改过的完整文件副本/你的本地分支 commit。
  用户会把文件包放进原开发机目录，我们解包后 `git apply --binary issue56-wasm-goals-fix.patch` 到 `goals-2da` worktree 并继续集成验证。

最差情况下，即使只交回「完整首个编译错误 + 日志 + 最小改动 diff」，也比只写结论有用。请确保补丁基于 WIP 基线 `fea0c64` 导出，避免把整个准备后的引擎树打进补丁。
