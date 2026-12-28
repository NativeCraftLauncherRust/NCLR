# WASM 结构模板放置接口（`level.place_template`）

面向需要在服务端按原版 `/place template` 路径拼装存档结构模板 NBT（方块、方块实体、战利品表与模板实体）的模组，例如 The Sift 的 21 个原版结构和 296 个结构模板。此前 `structure_template` 只提供只读快照，模组无法把读取到的模板真正写回世界；本接口复用引擎 `/place template` 的放置管线，把这条写入路径开放给模组。

## 新增接口

```rust
impl LevelRef {
    pub fn place_template(
        self,
        host: &mut dyn ServerHost,
        pos: [i32; 3],
        template: &str,
        rotation: StructureRotation,
        mirror: StructureMirror,
        integrity: f32,
        seed: i64,
        strict: bool,
    ) -> Result<bool, TemplateRefusal>;
}
```

- `level`：当前服务端正在 tick 的世界句柄，必须与 `in_place` 的世界一致。
- `pos`：模板原点（模板最小角放置位置），等价于 `/place template <template> <pos>`。
- `template`：存档结构模板 id，例如 `minecraft:igloo_bottom` 或模组 `data/<namespace>/structure/<path>.nbt`；非法标识或含 `.`/`..` 路径段会被拒绝。
- `rotation`、`mirror`：沿用 `/place template` 的四档旋转与三档镜像语义，先镜像后旋转。
- `integrity`：保留方块比例，范围 `0.0..=1.0`；`seed` 用于调色板与完整度随机选择，保证同种子可复现。
- `strict`：对应 `/place template ... strict` 的严格放置标志（`2 | 816`），要求模板形状与结构完整匹配。
- 返回值：`Ok(true)` 表示已放置；`Ok(false)` 表示当前调用方没有世界写入权限、位置被锁或世界没有可用的状态转换表，未改动世界；`Err(TemplateRefusal)` 表示调用被拒绝且未排队任何写入。

### `TemplateRefusal`

`Stale`（世界句柄已过期）、`Client`（客户端调用）、`NotInPlace`（不是当前正在 tick 的世界）、`BadTemplateId`、`BadRotation`、`BadMirror`、`BadIntegrity`（超出 `0.0..=1.0`）、`UnknownTemplate`（世界与游戏/模组资源中都没有该模板）、`ChunksUnloaded`（模板包围盒覆盖的区块未加载）、`PlaceFailed`（底层写入失败或缺少状态转换表）。

## 行为

- 服务端专用（`WorldOnly`），通过 `ServerHost` 调用；对 `LevelRef` 的句柄调用会进入引擎现有 `place_template_entry` 路径，与 `/place template` 共享模板解析、方块实体与战利品表写入、模板实体生成及状态转换规则。
- 写入前检查模板包围盒覆盖的所有区块都必须已加载；任一区块未加载返回 `ChunksUnloaded`，不会部分放置或跨越未加载区块。
- 模板 id、旋转、镜像或完整度在校验失败时直接返回对应拒绝值，不产生任何方块或实体改动。
- `structure_template` 只读接口保持不变；新增导入编号为 2109，旧模组接口编号、回调与布局保持不变。
- 需要在服务端 tick 或等价的服务端逻辑中调用；在客户端调用返回 `Client`。模板来源可以是原版、已安装模组或当前存档内的结构模板 NBT。

## 验证

```bash
cargo check -p horizon-mod-vocab --lib --offline
cargo check -p horizon-mod-api --lib --offline
cargo check -p horizon-mod-wasm --lib --offline
cargo check -p horizon-client --lib --no-default-features --offline
```

以上四项均通过（`wire_guard` 通过，只有仓库既有无关 warning）。`abi/nclr-wire-contract.json` 已同步生成代码哈希与 2109 导入。实际接入模组（The Sift 0.8.0 结构拼装）仍需在客户端实机验收。

## 使用示例

```rust
let placed = level.place_template(
    host,
    [x, y, z],
    "minecraft:igloo_bottom",
    StructureRotation::None,
    StructureMirror::None,
    1.0,
    0,
    false,
)?;
```

游戏内等价指令为 `/place template minecraft:igloo_bottom <x> <y> <z>`。