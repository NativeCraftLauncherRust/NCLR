# WASM Tweakeroo 扩展接口批次

补齐 Tweakeroo 2.x 剩余功能所需的模组 API，覆盖截图中的 16 项需求；第 12 项背包药水
效果过滤沿用已有 `screen_render_inventory_mob_effects`，未重复新增。

## 新增 / 扩展接口

| # | 接口 | 说明 |
|---|------|------|
| 1 | `camera_overlay_filter` | 按类型取消相机 HUD 遮罩：`Vignette`、`Equipment`、`Spyglass`、`Freezing`、`Portal`、`Nausea`。`Equipment` 的 `texture` 为遮挡物贴图路径。 |
| 2 | `view_bobbing` | 监听 `bob_view: &mut bool` 与 `strength: &mut f64`，可整体关闭或缩放视角摇晃幅度（0 即禁用）。 |
| 3 | `entity_shadows` | 取消原版圆形实体阴影渲染，实体本身与光影包 shadow map 不受影响。 |
| 4 | `entity_render_filter` | `EntityRenderAction::{Default, Render, Skip}`：跳过实体渲染，或强制渲染被距离/视锥/遮挡/隐身裁剪的实体。本地玩家自身不过滤。 |
| 5 | `block_entity_render_filter` | 按 `BlockEntityRenderPart::{Body, SpawnerEntity, BeaconBeam}` 取消方块实体本体、刷怪笼展示生物、信标光束渲染。 |
| 6 | `client_entity_tick_filter` / `client_block_entity_tick_filter` | 取消客户端实体 tick 与方块实体动画/模组 tick（本地玩家实体不被跳过）。 |
| 7 | `client_packet`（扩展） | 由只读监听改为可取消：监听器取消后入站 Play 包被丢弃且不再触发 `client_packet_body`，覆盖全部入站 Play 包入口。 |
| 8 | `chunk_render_filter` / `world_border_render` | 按区块列取消地形与 LOD 渲染（含投影可见集），以及取消世界边界墙绘制。 |
| 9 | `chunk_save_filter` | 双端区块写入磁盘前可取消：自动保存、卸载保存、显式保存均经过过滤；取消时保留脏标记。 |
| 10 | `chat_background_color` / `chat_history_persistence` | 修改聊天行背景 RGB 颜色与不透明度；将聊天记录持久化到游戏目录 `chat_history.txt` 并在下次启动恢复。 |
| 11 | `screen_render_transform` | 对打开的界面按 `scale`（围绕 GUI 中心缩放）与 `offset_x`/`offset_y` 变换绘制顶点。仅影响绘制，槽位交互仍按原版坐标。 |
| 12 | 已有接口 | `screen_render_inventory_mob_effects` 已覆盖背包药水效果面板过滤。 |
| 13 | `build_creative_mode_tab_contents`（扩展） | 新增 `remove: Vec<ItemStack>`，匹配 item+components 的堆栈从创造标签与搜索页移除。 |
| 14 | `register_flat_presets` | 注册 `FlatWorldPreset`（id、图标物品、群系、层、装饰与结构集），追加到创建超平坦世界的预设列表；世界预设自定义界面继续走已有 `register_preset_editors`。 |
| 15 | `item_stack_max_stack_size`（扩展） | 改为双端生效，客户端菜单与集成/LAN 服务端权威菜单共用同一最大堆叠数（1..=99）。 |
| 16 | `tab_list_visibility` + 本地玩家列表数据 | 玩家列表常显监听；`client_tab_list` 在本地单机与 LAN 主机也返回本地玩家与已加入访客数据。 |

## 新增 Wire 类型

- `CameraOverlayKind`、`EntityRenderAction`、`BlockEntityRenderPart`（`client::types`）
- `FlatWorldPreset`（`world::dimension`）

## 验证

在准备好的引擎目录中运行：

```bash
cargo check -p horizon-mod-wasm --lib
cargo check -p horizon-client --lib --no-default-features
python3 scripts/check-media-abi.py .
```

已实测通过（wire 契约已重新冻结）。
