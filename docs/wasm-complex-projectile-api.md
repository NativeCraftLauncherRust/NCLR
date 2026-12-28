# WASM 复杂投射物发射接口

对应 The Sift 所需接口清单第 6 项：原 `spawn_projectile_from_rotation` 只支持雪球/蛋/末影珍珠/药水/经验瓶/风弹/箭/自定义投掷物，缺少火球、龙息弹、潜影弹、凋灵头颅、三叉戟、羊驼口水、风袭弹等复杂投射物模板及初始参数。

## 新增接口

```rust
pub struct ProjectileLaunchOptions {
    pub base_damage: Option<f32>,   // 箭矢基础伤害，有限 0..=10,000
    pub critical: bool,             // 箭矢/三叉戟暴击
    pub fireball_power: Option<u8>, // 大火球爆炸威力 1..=127
    pub dangerous: bool,            // 凋灵头颅是否为蓝色危险头颅
}

impl ServerHost {
    pub fn spawn_projectile_with_options(
        &mut self,
        owner: LivingRef,
        entity_type: &Identifier,
        stack: &ItemStack,
        offset: f32,
        power: f32,
        inaccuracy: f32,
        options: ProjectileLaunchOptions,
    ) -> Option<ProjectileRef>;
}
```

- 在原有支持类型上新增：`minecraft:trident`、`minecraft:small_fireball`、`minecraft:fireball`（`fireball_power` 控制爆炸威力）、`minecraft:dragon_fireball`、`minecraft:llama_spit`、`minecraft:breeze_wind_charge`、`minecraft:shulker_bullet`、`minecraft:wither_skull`（`dangerous` 控制蓝色头颅）。
- 箭矢在弹药效果应用后应用 `base_damage` / `critical`；三叉戟使用 `critical`。
- 非法初始参数（非有限值、箭矢伤害越界、火球威力不在 1..=127）在生成任何实体前返回 `None`。
- 返回的投射物句柄仍可通过既有 `set_pickup` / `set_pierce_level` / `set_base_damage` / `set_critical` 等接口进一步调整。
- 原 `spawn_projectile_from_rotation` 行为不变，等价于传入默认 `ProjectileLaunchOptions`。

## 验证

```bash
cargo check -p horizon-mod-vocab --lib --offline
cargo check -p horizon-mod-api --lib --offline
cargo check -p horizon-client --lib --no-default-features --offline
```

三项均通过（仅有仓库既有无关 warning）。新增 wire 导入并同步 `abi/nclr-wire-contract.json`。