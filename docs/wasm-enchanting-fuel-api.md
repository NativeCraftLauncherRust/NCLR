# WASM 附魔台自定义燃料接口

对应 The Sift 所需接口清单第 7 项：附魔台燃料槽与消耗原硬编码为青金石，无法让模组物品（如次辉石）替代青金石或调整每级消耗数量。

## 新增接口

```rust
impl Host {
    pub fn register_enchanting_fuel(&self, item: &str, per_level: u32) -> bool;
}
```

- `item`：非 `minecraft:` 且存在于物品注册表的命名空间 id；再次注册同一 id 会更新消耗数量。
- `per_level`：每个附魔等级消耗的物品数量，合法范围 1..=64；选择 n 级附魔时共消耗 `per_level * n`。
- 注册后，附魔台燃料槽允许放入该物品，三个附魔选项均按上述消耗检查，附魔成功时从燃料槽扣除对应数量，原版青金石仍按每级 1 个不变；创造模式仍不消耗燃料。
- 客户端与服务端逻辑（含 LAN 附魔扣除）使用同一份注册表；单机与服务端消耗逻辑均已接入。模组应在玩家附魔前在两侧调用（例如启动或每 tick）。
- 未知/非法物品 id 或 `per_level` 超出 1..=64 返回 `false`。

## 验证

```bash
cargo check -p horizon-mod-vocab --lib --offline
cargo check -p horizon-mod-api --lib --offline
cargo check -p horizon-client --lib --no-default-features --offline
```

三项均通过（仅有仓库既有无关 warning）。新增 wire 导入同步到 `abi/nclr-wire-contract.json`。