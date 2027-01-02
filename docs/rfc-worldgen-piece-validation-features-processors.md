# HMOD 世界生成：布局约束、候选组合特征与共享调色板

本实现新增三个引擎原生声明能力及一个小型放置节点，使用 HMOD 现有数据包资源路径。无需新增 guest wire call、冻结编号或 SDK 变更；旧 `boulder` / `ore` 注册接口及既有结构不变。特征在 native worldgen worker 上执行，不调用任意 guest 代码。底层固定 Horizon 2da1c007，按 NCLR overlay 接入。

## 1. `horizon:piece_height_range`

在现有 `worldgen/processor_list` 的处理器列表中声明：

```json
{"processor_type":"horizon:piece_height_range","reference":"sea_level","min_offset":-1,"max_offset":22}
```

参考可为 `sea_level`（生成器海平面）或六个原生高度图名称。高度图在实际布局箱中心 X/Z 查询生成器基础高度。偏移必须为 i32 且下限不超过上限；使用宽化整数做闭区间比较。每个实际拼图片使用布局后的 `min_y`，不使用顶面或起点近似。组合模板内的直接处理器列表及 `reference` 引用列表使用同一完整拼图片布局箱；随机、逐块条件或 capped 嵌套不是布局规则。

任何 piece 不通过则拒绝整个新结构起点，先于 terrain adaptation、保存、定位及区块放置；已有存档不重新校验。该处理器在方块放置阶段不修改方块，也不抽取额外随机数。

## 2. `horizon:bounded_candidates` 和 `horizon:verified_block`

在 `worldgen/configured_feature` 声明（以下为扁平 native codec 形态；与既有 feature 一样由数据包载入）：

```json
{
  "type":"horizon:bounded_candidates",
  "origin_filter":{"type":"minecraft:matching_block_tag","tag":"minecraft:dirt","offset":[0,-1,0]},
  "candidate_filter":{"type":"minecraft:matching_blocks","blocks":["minecraft:air"]},
  "candidates":[{"offset":[1,0,0]},{"offset":[-1,0,0],"weight":2}],
  "limit":2,
  "feature":{"feature":{"type":"horizon:verified_block","state_provider":{"id":"example:plant"},"flags":2},"placement":[]}
}
```

- `origin_filter`、`candidate_filter` 为可选的原生 BlockPredicate，缺省为 true。候选坐标按数据顺序、一轮查询后冻结；包含 1–256 个不重复相对偏移，每轴 -32..32，正整数权重 1–1,000,000。`limit` 1–64，按权重无放回选择（相等权重即均匀）。拒绝坐标溢出，检查原生生成区域的写权限和 build height。查询、子特征、姿态变换与原生 graph 共享工作预算。
- `feature` 为每个选中候选调用的 placed feature；`before` 可选，仅有有效候选时在原点调用，失败停止；`after` 可选，仅有至少一个 child 返回成功时在原点调用，返回其实际成功值。三者支持内联或 `placed_feature` 命名引用，复用原本 catalog 展开/循环检查、原生模板/状态 provider、sequence/overlay/随机选择器。失败不回滚已成功的写入。
- `horizon:verified_block` 接受原生 `state_provider`（含明确属性/随机 provider），flags 2 或 3；检查宿主写权限、实际 set 结果及读回状态。可在 `before` 先放中心植物，或在 `after` 仅当首个簇成功后放核心，并用已有有限的 sequence / nested candidate 节点扩展。
- 不开放新的任意网络/文件/脚本访问；每个子特征的真实行为、写入边界仍由原生 feature graph 和 worldgen region 管理。无需任意 WASM worker 回调。

## 3. `horizon:grouped_states`

原生模板 `processor_list` 内对共享 pivot 的所有匹配块选同一组，再对每块选组成员及其状态。例如两组、每组两种成员：

```json
{
  "processor_type":"horizon:grouped_states",
  "probability":1.0,
  "seed_mode":"pivot_hash",
  "salt":0,
  "rules":[{"predicate_type":"minecraft:tag_match","tag":"minecraft:crops"}],
  "groups":[
    [[{"state":{"id":"example:plant_a","properties":{"age":"1"}}},{"state":{"id":"example:plant_a","properties":{"age":"2"}}}],[{"state":"example:plant_b"}]],
    [[{"state":"example:plant_c"}],[{"state":"example:plant_d"}]]
  ]
}
```

`rules` 为 1–32 个原生 RuleTest（任一满足即替换）。1–256 组，每组 1–32 成员，每成员 1–32 状态，全部状态上限 8192。组初始概率和索引由 pivot 随机源抽取；缺省 `seed_mode:"world"` 将世界 seed 和 pivot 位置混合，也支持 `pivot_hash`（保留 Java 有符号 i32 pivot hash）；`salt` 可选 i64。成员及状态由独立世界/方块位置随机源选择，跨区块裁剪、线程和遍历顺序不改变同一位置的结果。没有跨世界保存的可变状态。

状态必须存在，显式未知/非法属性报错。可选 `initialization` 仅适用于目标状态具有匹配的已注册非 `minecraft:` 方块实体类型，形态为 `{"entity_type":"example:plant","fields":{"age":{"type":"int","value":2}}}`；最多 16 个有界标量字段，支持 byte/int/string，不接受任意嵌套 NBT、保留字段 id/x/y/z/keepPacked。未声明初始化时仅在原/新状态的非空 BlockEntityType 相同才保留原数据，否则清除。由宿主实际方块实体接收这些字段，模组仍须在自己的实体端验证字段语义。选择及初始化不改写旋转或模板顺序。

## 验证及限制

- 对固定 Horizon 原生 `horizon-world` 编译运行覆盖：高度边界/后续旋转 piece veto/未声明旧行为；共享组选择、跨分块遍历顺序、合法/非法状态与实体初始化；候选选择无放回、无候选、首写失败不放 core、写入受限及命名引用循环。
- Linux 原生 `cargo test -p horizon-world --lib --offline --locked -- --test-threads=2`：824 通过，0 失败，273 原有 ignored。新实现的四项测试包含在其中。另通过精确 vendor patch apply / reverse 检查、脚本语法检查和 Rustfmt。
- 旧 wire contract 与 shared stdlib 不变；新增 overlay 同步 `prepare-horizon.sh` 与反向检查 inventory。
- 这不是完整第三方模组的移植；原作使用非确定性 RNG 的单块分配不能声称同种子相同。需要在 NCLR 的真实 iOS 构建和原数据包上进行进一步验收；此 PR 不上传第三方游戏资源。
