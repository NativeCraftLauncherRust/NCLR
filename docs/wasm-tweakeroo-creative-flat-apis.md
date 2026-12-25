# WASM Tweakeroo 扩展接口（3/3）：创造栏、超平坦、堆叠与玩家列表

按 Tweakeroo 2.x 接口表顺序拆分的第三部分（基于前两部分），覆盖第 12–16 项；第 12 项沿用已有接口，未重复新增。

## 新增 / 扩展接口

| # | 接口 | 说明 |
|---|------|------|
| 12 | 已有接口 | `screen_render_inventory_mob_effects` 已覆盖背包药水效果面板过滤。 |
| 13 | `build_creative_mode_tab_contents`（扩展） | 新增 `remove: Vec<ItemStack>`，匹配 item+components 的堆栈从创造标签与搜索页移除。 |
| 14 | `register_flat_presets` | 注册 `FlatWorldPreset`（id、图标物品、群系、层、装饰与结构集），追加到创建超平坦世界的预设列表；世界预设自定义界面继续走已有 `register_preset_editors`。 |
| 15 | `item_stack_max_stack_size`（扩展） | 改为双端生效，客户端菜单与集成/LAN 服务端权威菜单共用同一最大堆叠数（本 PR 保持 1..=99；超过 99 的上限扩展见 `wasm-stack-size-past-99.md`）。 |
| 16 | `tab_list_visibility` + 本地玩家列表数据 | 玩家列表常显监听；`client_tab_list` 在本地单机与 LAN 主机也返回本地玩家与已加入访客数据。 |

## 新增 Wire 类型

- `FlatWorldPreset`（`world::dimension`）

## 验证

在准备好的引擎目录中运行：

```bash
cargo check -p horizon-mod-wasm --lib
cargo check -p horizon-client --lib --no-default-features
python3 /path/to/check-media-abi.py .
```

已实测通过（wire 契约已重新冻结）。
