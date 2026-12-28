# HMOD 方块内容描述扩展

本次实现 [方块生命周期 RFC](rfc-block-state-lifecycle.md) 中的数据声明部分，以及 [天气与药水 RFC](rfc-weather-potion-effects.md) 的风铃随机刻部分。字段均为可选，省略保持原行为。

| 字段 | 行为 |
| --- | --- |
| `support_shapes` | 按方块状态独立声明支撑形状，保持碰撞、轮廓、遮挡不变；仅显式声明的 HMOD 重算支撑位，现有 Fabric 支撑来源不变。 |
| `experience_range: [min,max]` | 非负闭区间，只接受 DropExperienceBlock 模板，沿用原采掘经验流程。 |
| `stackable_half: true` | 同类型方块层数合并，保持正常放置、消耗和碰撞检查。 |
| `aquatic_surface: true` | 接入原生水面物品放置、支撑与存活检查。 |
| `opening_block: true` | 单格开关方块的铰链、方位、供电状态和声音；由资源声明形状。 |
| `weather_chime: true` | 服务端随机刻依据雨量触发原生声音，并使用有限的调度间隔。 |

配置数据不新增 WASM host 调用；已有 ABI 保持不变。缓存版本递增，避免复用旧行为缓存。

屋瓦同步降雪、药水效果云、加工台原子交易等运行时扩展不属于本次数据型 PR。
