# WASM 命名自定义世界时钟接口

为模组维度开放独立于主世界 `day_time` 的命名世界时钟，用于 The Sift 的 25200 tick `the_sift:the_sift` 时钟与 `thrive_tide` / `flow_tide` / `endure_tide` 阶段推进。

## 新增接口

```rust
impl LevelRef {
    pub fn named_clock_time(&self, host: &dyn Host, clock: &str) -> Option<i64>;
    pub fn set_named_clock(
        &mut self,
        host: &mut dyn ServerHost,
        clock: &str,
        time: Option<i64>,
        rate: Option<f32>,
        paused: Option<bool>,
    ) -> bool;
}
```

- `clock`：非 `minecraft:` 命名空间 id，例如 `the_sift:the_sift`；拒绝非法命名空间、空路径、`.`/`..` 段及 `minecraft:` 内建时钟。
- `set_named_clock`：首次调用即注册命名时钟；可同时设置初始总刻数 `time`（非负）、每 tick 推进速率 `rate`（有限，0..=10000）和暂停状态 `paused`。至少提供一项，否则返回 `false`。
- `named_clock_time`：读取已注册时钟的当前总刻数；未注册、非法 id、过期句柄或客户端返回 `None`。
- 已注册时钟进入引擎现有世界时钟表：服务端每 tick 按自身速率推进，随世界保存到 `world_clocks.dat`，通过 LAN 时钟表与客户端同步；模组可按 `clock_time % period` 计算潮汐阶段。阶段事件可由模组在 `server_tick` 中检测切换并调用现有音效/方块/粒子接口。
- 原有 `level_clock_time` / `level_set_clock_time` 对维度默认时钟的行为不变。

## 验证

```bash
cargo check -p horizon-mod-vocab --lib --offline
cargo check -p horizon-mod-api --lib --offline
cargo check -p horizon-client --lib --no-default-features --offline
```

三项均通过（仅有仓库既有无关 warning）。新增 wire 导入编号 2110、2111 并同步 `abi/nclr-wire-contract.json` 源码与生成绑定哈希。