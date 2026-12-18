# Issue #56 wasm custom mob goals (P1 core subset) — design & test plan

Worktree: `D:\我的世界rust构写\.local\goals-2da`; branch `issue56-wasm-goals`; base `1207671` (includes #60 and infest/Bat #56); WIP commit `fea0c64`.

## API (append-only)
- New host import: `Registrar::attach_wasm_goal(entity, kind:u32, priority:i32, target:bool, flags:GoalFlags, every_tick:bool, interruptable:bool, name:&str)` -> id 2077 (append list in wire/calls.rs; existing 0..2076 unchanged). Only mod_wasm accepted; native mods are refused with a registration refusal. Host stores `(entity, WasmGoalDecl)` in `Installed.wasm_goals`; accessor `mod_api::wasm_goals_for(kind)`.
- New hook/export: `Hooks::wasm_mob_goal(provider:&str, kind:u32, instance:u32, op:WasmGoalOp, mob:MobRef, answer:&mut Option<Answered<WasmGoalAnswer>>)`; `side=server`, `contract=replace`, `out=answer`, `answered_by=mod`, `owner=provider`, `host=read`; export id 299241672. Only the registering mod is called (entered_owned_with_id).
- Vocabulary (`entity/goals.rs`): `WasmGoalOp{CanUse,CanContinue,Start,Stop,Tick}`, `WasmGoalWrite{MoveTo,MoveToPath,StopNavigation,LookAt,SetTarget,Jump,SetDeltaMovement,AddDeltaMovement}`, `WasmGoalAnswer{value:bool, writes:Vec<WasmGoalWrite>}`, `WasmGoal` user trait (flags/name/requires_update_every_tick/is_interruptable/can_use/can_continue/start/stop/tick; Default per mob), `WasmGoalCx` guest context (host read + mob handle + queued writes), guest factory/state registry.
- Guest registration ergonomic helper (wasm guest): `impl dyn Registrar { pub fn wasm_goal<P: WasmGoal + Default>(&mut self, entity:&str, priority:i32, target:bool) }`; mod author forwards `Hooks::wasm_mob_goal` to `mod_api::dispatch_registered_wasm_goal(host, event.kind, event.instance, event.op, event.mob)`. SDK creates a fresh guest goal per mob instance (state keyed (kind, instance), never saved).
- Engine adapter: `horizon-client/src/mobs/part_goals.rs` `WasmMobGoal` implements native `mod_api::Goal`, wrapped in existing `ModGoal`, added to `m.ai.goals` or `m.ai.targets` in `part_goals::attach` at Mob construction after native EntityPart goals. Thus selector priority/flags/interruption/tick cadence/GoalHost/GoalCx all reuse existing native path. Guest callback gets GoalCx read host and MobRef; `WasmGoalWrite`s are applied after callback via existing GoalContext methods (move_to/look_at/...), so engine validation/refusal parity stays.
- Contract refreshed: imports 2078 (ids 0..2077; 2073 draw_arm, 2074..2076 infest/Bat, 2077 attach_wasm_goal), exports 1028 (+299241672). Source hashes updated; generated host sha b7120fdbdbff884f943245335bf8489f4a3c46b449e1ba9f0a7d3dac3d4cb027.

## Boundary / known limits (first usable subset)
- Wasm custom goals are server-side only; no `EntityPart` attachment required. Native mods still use `EntityPart::register_goals`; old behavior untouched.
- `WasmGoal::flags/name/requires_update_every_tick/is_interruptable` are sampled from a `Default` prototype once at registration; per-instance state created lazily by guest callback.
- Guest `WasmGoalCx::delta_movement()` only reflects writes queued earlier in the same callback (no generic Host velocity read available); set/add validate finite and update local movement.
- Writes are queued rather than immediate; can_use sees pre-write host read state; writes applied after callback in order. `set_target`/move_to return queued acceptance, not engine success; engine applies through GoalContext and ignores refusals as GoCx does. No random draw returned in answer (guest could later add op).
- No explicit instance Drop/cleanup op: guest state map keyed by (kind,instance) lives for guest module lifetime; host assigns unique u32 instance per Mob construction. No save/load persistence (same as vanilla goals).
- Can add/remove via existing `mob_remove_goal` by goal name at runtime if present; API itself is construction-time registration only (like native GoalRegistrar).
- Not implemented: BehaviorRegistrar/wasm brain behaviors, Goal.random stream in answer, target goal custom semantics beyond selector choice.

## Verification done / TODO
- Passed: `cargo check -p horizon-mod-api` with temp wire_guard host dump (exit 0, 25m42s) after all vocabulary/generator/hook changes; generated IDs above verified in dump.
- Added unrun tests: vocab `entity::goals::tests::{wasm_goal_dispatch_keeps_state_per_instance_and_queues_writes, wasm_goal_cx_refuses_invalid_write_inputs_before_queueing}`; api `parts::wasm_goals::tests::wasm_goal_registration_requires_wasm_and_namespaced_entity`.
- TODO (awaiting target window from lead): `cargo check -p horizon-client --lib` (adapter compile); `cargo test -p horizon-mod-vocab --lib wasm_goal`; `cargo test -p horizon-mod-api --lib wasm_goal_registration`; optionally horizon-client runtime test with a host fixture; contract gate check via normal cargo check.
- Note earlier combined check with restored contract gate failed before adapter compile even though Python check showed all source hashes + fresh dump host sha match contract; fresh dump2 hash identical b712. Likely race/old build cache; must rerun normal `cargo check -p horizon-mod-api` when window allows to confirm.
