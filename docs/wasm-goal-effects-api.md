# WASM 目标上下文音效与自伤写操作

对应 The Sift 所需接口清单第 5 项：`WasmGoalWrite` 原本只有移动、路径、停止导航、看向、设目标、跳跃和速度写入，缺少音效与伤害等目标效果。

## 新增写操作

```rust
pub enum WasmGoalWrite {
    // ...既有变体...
    PlaySound { sound: String, volume: f32, pitch: f32 },
    HurtSelf { damage_type: String, amount: f32 },
}
```

`GoalContext` / `WasmGoalCx` 对应新增便捷方法：

```rust
pub fn play_sound(&mut self, sound: &str, volume: f32, pitch: f32) -> bool;
pub fn hurt_self(&mut self, damage_type: &str, amount: f32) -> bool;
```

- `play_sound`：在生物自身位置以自身音源播放声音事件（如 `minecraft:entity.generic.hurt`、`the_sift:entity.pollinator.spit`），通过生物本 tick 的 `outbox` 发声事件队列生效；静默生物、空 id、非有限或负数音量/音调被拒绝。
- `hurt_self`：通过游戏既有伤害管线对生物自身造成 `amount` 点伤害，`damage_type` 在事件应用时按游戏的伤害类型表解析（如 `minecraft:magic`），保留护甲、抗性、无敌帧与伤害事件；空伤害 id、非有限或负数伤害被拒绝。
- 原生 `Goal::can_use/start/tick/...` 与 WASM 目标均可使用。
- `Hooks::wasm_mob_goal` 的 `WasmGoalWrite` 在末尾追加两个变体，`WasmGoalAnswer` 布局随之更新，call-layout hash 为 `6abd187e15248937`；`Hooks::wasm_mob_goal` 已加入 `compatible_changed_exports`，V2.2.1 旧 `.hmod` 无需重编译即可继续加载（旧目标只发送既有的前 8 个写入标签）。

## 验证

```bash
cargo check -p horizon-mod-vocab --lib --offline
cargo check -p horizon-mod-api --lib --offline
cargo check -p horizon-client --lib --no-default-features --offline
```

三项均通过（仅有仓库既有无关 warning）。同步 `abi/nclr-wire-contract.json` 源码与生成绑定哈希。
