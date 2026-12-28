# WASM 目标上下文音效与自伤写操作

对应 The Sift 所需接口清单第 5 项：`WasmGoalWrite` 原仅有移动/路径/停止导航/看向/设目标/跳跃/速度写入，缺少音效与伤害等目标效果。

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

- `play_sound`：在生物自身位置以自身音源播放声音事件（如 `minecraft:entity.generic.hurt`），经该 tick 的 `MobEvent` 队列发声；空 id、非有限或负数音量/音调被拒绝。
- `hurt_self`：通过游戏既有伤害管线对生物自身造成 `amount` 点已注册伤害类型（如 `minecraft:magic`）的伤害，保留护甲、抗性、无敌帧与伤害事件；空/非法伤害 id 或非有限/非正伤害被拒绝。
- 原生 `Goal::can_use/start/tick/...` 与 WASM 目标均可使用；行为上下文没有事件队列时返回 `false` 不产生副作用。

## 验证

```bash
cargo check -p horizon-mod-vocab --lib --offline
cargo check -p horizon-mod-api --lib --offline
cargo check -p horizon-client --lib --no-default-features --offline
```

三项均通过（仅有仓库既有无关 warning）。同步 `abi/nclr-wire-contract.json` 源码与生成绑定哈希。
