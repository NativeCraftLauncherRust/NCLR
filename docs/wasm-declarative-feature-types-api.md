# WASM 声明式世界生成特征类型

对应 The Sift 所需接口清单第 1 项：WASM 模组此前无法注册自定义 `FeatureType`（`FeaturesRegistrar::add_feature_type` 直接 panic），只能使用原版特征种类。此接口提供可在 WASM 模组中注册并由数据包特征 JSON 命名的声明式特征类型，放置逻辑在 worldgen worker 上以引擎原生代码执行，不回调 guest。

## 新增接口

```rust
impl Host {
    pub fn register_declarative_feature_type(&self, name: &str, kind: &str) -> bool;
}
```

- `name`：非 `minecraft:` 命名空间 id，例如 `the_sift:sift_boulder`；重复注册返回 `false`。
- `kind`：
  - `boulder`：确定性球形替换团块。特征 JSON 字段：`block`（或 `state`）为目标方块 id；可选 `size` / `radius`（1..=32，默认 4）；可选 `replace`（方块 id 或数组；默认 `["minecraft:air"]`；以 `#` 开头视为方块标签；空数组表示任意非空气方块）。边缘按特征随机打散。
  - `ore`：确定性随机游走矿脉。特征 JSON 字段：`block`（或 `state`）；可选 `size`（1..=64，默认 8）；可选 `replace`（默认石头/深板岩/下界岩/末地石）。
- 数据包配置示例：

```json
{
  "type": "the_sift:sift_boulder",
  "block": "the_sift:siftslate_boulder",
  "size": 6,
  "replace": ["the_sift:siftslate"]
}
```

- 特征 JSON 在世界打开时解码，应在打开使用该特征的世界前注册（例如 `server_tick` 首次执行时）；启动期原生注册的 id 优先；运行期重复注册同一 id 返回 false。

## 验证

```bash
cargo check -p horizon-mod-vocab --lib --offline
cargo check -p horizon-mod-api --lib --offline
cargo check -p horizon-client --lib --no-default-features --offline
```

三项均通过（仅有仓库既有无关 warning）。新增 wire 导入并同步 `abi/nclr-wire-contract.json`。