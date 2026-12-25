# WASM Tweakeroo 扩展接口（2/3）：tick、网络、保存与聊天

按 Tweakeroo 2.x 接口表顺序拆分的第二部分（基于渲染/相机部分），覆盖第 6、7、9、10 项。

## 新增 / 扩展接口

| # | 接口 | 说明 |
|---|------|------|
| 6 | `client_entity_tick_filter` / `client_block_entity_tick_filter` | 取消客户端实体 tick 与方块实体动画/模组 tick（本地玩家实体不被跳过）。 |
| 7 | `client_packet`（扩展） | 由只读监听改为可取消：监听器取消后入站 Play 包被丢弃且不再触发 `client_packet_body`，覆盖全部入站 Play 包入口。 |
| 9 | `chunk_save_filter` | 双端区块写入磁盘前可取消：自动保存、卸载保存、显式保存均经过过滤；取消时保留脏标记。 |
| 10 | `chat_background_color` / `chat_history_persistence` | 修改聊天行背景 RGB 颜色与不透明度；将聊天记录持久化到游戏目录 `chat_history.txt` 并在下次启动恢复。 |

## 验证

在准备好的引擎目录中运行：

```bash
cargo check -p horizon-mod-wasm --lib
cargo check -p horizon-client --lib --no-default-features
python3 /path/to/check-media-abi.py .
```

已实测通过（wire 契约已重新冻结）。
