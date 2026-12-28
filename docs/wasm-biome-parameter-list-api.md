# WASM 多噪声群系参数表接口

为模组维度开放原版 `minecraft:multi_noise` 的数据包群系参数表引用，让 The Sift 等需要完整 11 群系气候参数、深度洞穴群系分布的模组不必再手工压缩为少量 `BiomePoint`。

## 使用方式

`DimensionSettings` 新增公开字段：

```rust
pub biome_parameter_list: Option<String>
```

- 设为数据包里的 `worldgen/multi_noise_biome_source_parameter_list/<path>.json` 的命名空间 id，例如 `the_sift:the_sift`。
- 仅与 `BiomeSourceKind::MultiNoise` 搭配；设置后生成的原版维度 stem 为 `{"type":"minecraft:multi_noise","biomes":"the_sift:the_sift"}`，不再使用 `biome_preset`。
- `biome_preset` 仍保留 `minecraft:overworld` / `minecraft:nether` 兼容行为；未设置 `biome_parameter_list` 时行为与旧版本完全一致。
- 领域校验拒绝空命名空间/路径、非法字符及路径中的 `.`/`..`，返回明确字段错误。
- `DimensionSettingsV1` 转换到新结构时该字段为 `None`，旧模组二进制兼容；反向转换保持 V1 原字段集。

## 验证

```bash
cargo check -p horizon-mod-vocab --lib --offline
cargo check -p horizon-mod-api --lib --offline
cargo check -p horizon-client --lib --no-default-features --offline
```

三项均通过（仅有仓库既有无关 warning）。新增字段已同步 `abi/nclr-wire-contract.json` 的源码哈希与生成绑定哈希。