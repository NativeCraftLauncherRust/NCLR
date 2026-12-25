# WASM Tweakeroo 扩展接口（1/3）：相机与渲染

按 Tweakeroo 2.x 接口表顺序拆分的第一部分，覆盖第 1–5、8、11 项。

## 新增接口

| # | 接口 | 说明 |
|---|------|------|
| 1 | `camera_overlay_filter` | 按类型取消相机 HUD 遮罩：`Vignette`、`Equipment`、`Spyglass`、`Freezing`、`Portal`、`Nausea`。`Equipment` 的 `texture` 为遮挡物贴图路径。 |
| 2 | `view_bobbing` | 监听 `bob_view: &mut bool` 与 `strength: &mut f64`，可整体关闭或缩放视角摇晃幅度（0 即禁用）。 |
| 3 | `entity_shadows` | 取消原版圆形实体阴影渲染，实体本身与光影包 shadow map 不受影响。 |
| 4 | `entity_render_filter` | `EntityRenderAction::{Default, Render, Skip}`：跳过实体渲染，或强制渲染被距离/视锥/遮挡/隐身裁剪的实体。本地玩家自身不过滤。 |
| 5 | `block_entity_render_filter` | 按 `BlockEntityRenderPart::{Body, SpawnerEntity, BeaconBeam}` 取消方块实体本体、刷怪笼展示生物、信标光束渲染。 |
| 8 | `chunk_render_filter` / `world_border_render` | 按区块列取消地形与 LOD 渲染（含投影可见集），以及取消世界边界墙绘制。 |
| 11 | `screen_render_transform` | 对打开的界面按 `scale`（围绕 GUI 中心缩放）与 `offset_x`/`offset_y` 变换绘制顶点。仅影响绘制，槽位交互仍按原版坐标。 |

## 新增 Wire 类型

- `CameraOverlayKind`、`EntityRenderAction`、`BlockEntityRenderPart`（`client::types`）

## 验证

在准备好的引擎目录中运行：

```bash
cargo check -p horizon-mod-wasm --lib
cargo check -p horizon-client --lib --no-default-features
python3 /path/to/check-media-abi.py .
```

已实测通过（wire 契约已重新冻结）。
