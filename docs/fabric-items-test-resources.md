# Fabric 物品与自定义生物联机临时资源表

2026-12-19，分支 `jar联机`。本次专用根目录为 `.local/nugget-lab/`，下表路径相对该目录。仅在 Mac 上运行，测试服绑定 `127.0.0.1:34978`，启用白名单，使用临时离线角色 `nclrobserve` 和 `horizonprobe`，未加 Bridge。用户已确认 Minecraft EULA。

| 路径 | 来源与用途 | 保留与清理条件 |
| --- | --- | --- |
| `server/server.jar`、`server/.fabric/`、`server/versions/` | Mojang 26.3，协议 777，官方清单 SHA-1 为 `33680f5f2ac32864d6d7cf5e56a705fdb3e05f4c` | 服务器停止后可移除测试副本，不分发 |
| `server/fabric.jar`、`server/libraries/` | [Fabric Loader 0.20.1，Installer 1.1.1](https://meta.fabricmc.net/v2/versions/loader/26.3/0.20.1/1.1.1/server/jar) 与自动下载的依赖 | 同上 |
| `server/mods/netherite-nuggets.jar`、`server/mod.json` | [Netherite Nuggets 1.7.0](https://modrinth.com/mod/netherite-nuggets/version/aKdPHwnS)，已核对 Modrinth SHA-512 | 服务端和导入测试共用，仅本机 |
| `server/mods/cloth.jar` | [Cloth Config 26.3.172+fabric](https://modrinth.com/mod/cloth-config/version/vlfDgGDj)，补齐启动时缺少的 ConfigData，已核对 SHA-512 | 只供测试服使用 |
| `server/mods/fabric-api-0.165.0+26.3.jar` | 复制自已有的 `.local/java-import-real-fixture/` | 只清理副本 |
| `server/` 其余文件 | 专用配置、临时世界、白名单、日志和玩家数据 | 停服并保留验收记录后可清理，不提交 |
| `fabric-*.zip`、`net/`、`reg/` | Fabric Maven 网络 6.4.0+a21c9eb65d 和注册表 8.0.4+1ca9f6365d 源码 | 协议对照，复测后可清理 |
| `assemble/`、`resources/` | hzr-device 用本机已有的 26.3 游戏资源生成测试树 | 原始 `.local/ipad-backup/Documents/.nclr-cache/` 仅读，保留编译缓存 |
| `base/`、`gen/`、补丁工作副本、准备树 | 干净 vendor 基线、冲突定位、补丁生成与重放测试 | 补丁验证结束后可清理独立副本 |
| `target/`、构建脚本与日志 | Rust 1.100.0 客户端和测试 | 保留构建缓存，日志待验收后再清理 |
| `observe.py`、`sync.bin`、根目录测试脚本和日志 | 本机协议对照、真实注册表样本和测试结果 | 只保留脱敏结论，不分发原始样本 |

## SHA-256

```
2e992b7e2311c4c652b64798924f24e021b4207314bc80e3e7a6ee99a0143529  server/mods/cloth.jar
18442e2ad466d6ef41c37dbb4cb68495e6ca6658b1f1ee9be76143d155ef2c88  server/mods/fabric-api-0.165.0+26.3.jar
92b837b720d557d4f8605e9f5c08e5580f7cc620925c740744ecbc0a38d1b70a  server/mods/netherite-nuggets.jar
d052f14d7a173734fba553711e5b570162e2f2a313267ee31a21b975a679be64  server/server.jar
d61e8a62519172be01cfaf9a928d458dae38e89413962ecb87b33aa4d1e4ff35  server/fabric.jar
32c855d1b8b33ebb795f68df4213f9c9b5d73be51996d9eb42ac6bd4f1f0eca6  fabric-networking-api-v1.zip
9984d03121464179bc0e2ce2c3bf41237155f5f74fb6b80884f4d11fc45d3dfd  fabric-registry-sync-v0.zip
96db2ec25ae8edb621e2922730362efcb1f336081b7fdf5abef56b8ac57442e5  sync.bin
```

## 服务器注册表

未声明同步通道时，服务端提示需要 Fabric Loader 和 Fabric API 并断开。协议探针声明支持后收到 27,194 字节的 `fabric:registry/sync`。仅有 `minecraft:item`，原版 ID 0–1657，新增 `netherite_nugget:netherite_nugget` 的 ID 为 1658。此值只用于记录，由客户端逐项验证。

## 本轮运行记录

- `frame/` 与 `patch-source/` 来自原始分片，处理旧补丁的手臂渲染上下文冲突及本次协议接入。旧补丁保留既有格挡和臂位逻辑。`live/`、`previous-2/`、`test-final/` 为宿主测试树，`ios-a/` 为独立设备构建树。`ios-target/` 是设备编译缓存，其中的 `fast/nclr-wasm-verify` 复用原有同版本校验器。
- `offline-resource-cache/` 是单独运行资源测试时在仓库根产生的 `.horizon-cache`，运行结束后已移回本次专用目录。`runs/fabric-*/` 为每轮临时测试服与客户端的工作目录，由测试脚本在停服后自动释放。测试脚本使用的 `.wasm-prepare-*/` 为一次性补丁验证目录，自行释放。
- `local-2.log` 记录原始 PNG 逐字节比对与三种模型几何检查。`test-first.log` 记录首次成功的完整联机。`test-second.log` 记录复测时客户端已重连，但控制台在玩家断开后才查询到玩家离线。此轮不计为独立计数通过。测试现改为服务端查到 11 粒后才给予木棍作为信号，客户端收到后再离开。
- `replay.log` 记录 15 项 WASM 与补丁检查，`replay-final.log` 再次验证最终补丁顺序。`libtest.log` 记录注册表、网络和版本选择定向测试。11 项通过，另有 1 项需专用原版多版本服的忽略测试未执行。
- 首轮缺 Cloth Config、旧补丁上下文不匹配、Swift 宏在沙盒内无法启动等诊断均留在实验目录。编译期间 Rust 1.100.0 的 rust-objcopy 提示无法加载 libLLVM.dylib，相关构建脚本跳过符号剥离。
- 最终实测 `test-final.log` 于 10:36 CST 完成。Rust Game 从新世界入服，收到 2 粒，移入背包再移回，丢弃 1 粒后确认地面实体，控制台将物品实体传回脚下，实际拾取。1 锭放入玩家合成格，得到服务端返回的 9 粒。控制台 `clear horizonprobe netherite_nugget:netherite_nugget 0` 查询为 11 粒，完成确认再断线重连，读回 11 粒。已停服，`runs/` 为空。验证覆盖真实网络和无窗口游戏逻辑，模型按实际渲染路径解析，未验证 GPU 最终画面或真机触控。

## 空间与交付边界

2026-12-19 10:38 CST 打包期间的磁盘快照。以下数字由 du 取整，后续编译会变化。未清理编译缓存。

| 实验目录内路径 | 占用约 | 处理 |
| --- | ---: | --- |
| `target/` | 18 GiB | 宿主 Rust 编译缓存，保留 |
| `ios-target/` | 9.5 GiB | 设备 Rust 编译缓存及静态库，保留 |
| `assemble/` | 177 MiB | 资源生成工具及编译缓存，保留 |
| `base/`、`gen/`、`previous-2/`、`live/`、`test-final/`、`ios-a/` | 每份约 750 MiB | 独立测试树，结束构建和复测后可按需清理副本，保留树内编译缓存 |
| `patch-source/` | 248 MiB | 已验证补丁来源，可从 vendor 重建 |
| `resources/`、`offline-resource-cache/` | 319 + 105 MiB | 可由玩家资源重新生成 |
| `server/` | 201 MiB | 停服后可清理测试副本 |
| `launch-*/`、`package-*.log`、`verify-*.log` | 另计 | 应用构建中间产物、链接与核验记录，保留到测试完成 |

产物单独放在仓库 `dist/fabric-items-<构建号>/`，不属于临时目录。私仓只发布 IPA，不附带原始模组、游戏资源、编译树和本机日志。原有 `.local/horizon/` 及其缓存均未用作补丁来源。

## 第二阶段 · Duck Mod 5.0.1

本次沿用 `.local/nugget-lab/`，下表的 `fauna/` 是独立实验目录。测试服与第一阶段分开，仅监听 `127.0.0.1:34978`，沿用用户本次已确认的 EULA。候选模组均使用 Modrinth v2 版本清单筛选 Fabric 26.3，下载后比对各自 SHA-512。仅选中的 Duck Mod 进入专用服务端，客户端只读取指定数据文件。

| 相对路径 | 来源和用途 | 保留范围 |
| --- | --- | --- |
| `fauna/mcduckmod.jar`、同名 JSON | [Duck Mod 5.0.1，lvGmqGkc](https://modrinth.com/mod/mcduckmod/version/lvGmqGkc)，319,974 字节 | 导入与联机测试，原件不分发 |
| `fauna/{creeper-rebirth,Nxu5cwsq,untitled-duck-mod,RpKPCJcY}.{jar,json}` | 候选版本 bUuDcHIE、KB60p0Z4、R3vpHCeV、ln7uQDCC，只核对依赖和资源结构 | 未执行，选型后可清理副本 |
| `fauna/server/` | 第一阶段 Mojang、Fabric 与 Fabric API 的副本，加 `mods/mcduckmod.jar`。不含下界合金粒和 Cloth Config | 停服后可清理专用世界、白名单、日志及依赖副本 |
| `fauna/{fetch.py,observe.py,adult.txt,observe.log,fabric.log,sync.bin}` | 版本获取脚本、回环探针、模型结构对照、探针和服务器日志、79,268 字节的同步样本 | 本机复测参考，原始样本不提交 |
| `fauna/runs/fabric-*/` | 每轮独立白名单、临时世界和客户端 HOME | 正常结束或测试失败时停服，再自动释放 |
| `previous-duck*/`、`previous-ios-duck*/`、`live/`、`ios-a/` | 重新解包 vendor 并按顺序应用补丁的独立构建目录 | 只在验收后按需清理副本，保留 `target/`、`ios-target/` 和其他编译缓存 |
| `fauna/*.py`、`*duck*.log`、`duckrun`、`iosrebuild`、`fauna/launcher-check.log` | 实验辅助脚本、构建与验证过程 | 验收期间保留。可复用脚本在 `tools/fabric/` |

```
35f71f200cef0985012af88c55da6bd61c832c5e66f2f91b3b8f55dc84223f23  fauna/mcduckmod.jar
28d31973577f39f897f33fcd954e50b893f08d231c97acd7007e5f02803f2b2b  fauna/sync.bin
```

### 独立测试服实测注册表

| 注册表 | 新增原始 ID | 按网络顺序排列的 duckmod 路径 |
| --- | --- | --- |
| `minecraft:item` | 1658–1663 | duck_spawn_egg、white_egg、green_egg、cream_egg、raw_duck、cooked_duck |
| `minecraft:entity_type` | 161–162 | duck、white_egg |
| `minecraft:data_component_type` | 122–123 | duck/variant、duck/sound_variant |
| `minecraft:sound_event` | 1991–2002 | entity.baby_duck.ambient、entity.baby_duck.death、entity.duck.egg、entity.baby_duck.hurt、entity.duck.step、entity.baby_duck.step、entity.duck.ambient、entity.duck.hurt、entity.duck.death、entity.duck_plucky.ambient、entity.duck_plucky.hurt、entity.duck_plucky.death |
| `fabric-object-builder-api-v1:tracked_data_handler` | 0–1 | duck_variant、duck_sound_variant |

表中数字只适用于上述组合。组件和跟踪器按此版本核对映射，未向其他会话注册通用 Java 编解码器。

### 第二阶段运行记录

- `fauna/fabric.log` 和 `fauna/observe.log` 记录专用探针服及协议数据，已执行 stop。`build-duck1.log` 和 `ios-duck1.log` 记录 ZIP 迭代器类型错误，改用逐条检查后重新 prepare 并构建。
- `local-duck2.log` 记录真实 JAR 转换、PNG 字节对照、6 个物品模型、碰撞尺寸和实际图集纹理检查。`test-duck-live1.log` 首次连接成功，客户端收到 6 件物品、选中自定义实体并生成 192 个顶点，但等候固定 3 HP 超时。
- `fauna/diagnose.py`、`fauna/diagnose` 和 `test-duck-inspect.log` 记录复查。服务端读取玩家槽位为 8，初始 4 HP 的鸭子受击后为 3.152 HP。已取消固定伤害假设，要求客户端收到小于 4 的正数，再与控制台读取的实际浮点值比对，重连后仍需匹配相同血量。
- `fauna/replay.log` 记录 15 项检查，包括全新基线、重复 prepare 和一次性副本逆向验证。`fauna/launcher-check.log` 记录 arm64 iOS 启动器源码与对象编译通过。两项均不代表真机验收。
- `test-duck-live3.log` 的受击值为 3.792，服务端查询为 3.792f，重连读回同值。随后第一次刷怪蛋测试超时。`test-duck-egg-check.log` 是临时端口 127.0.0.1:34979 的对照，服务器仍选中索引 8，背包里尚有 1 枚鸭子刷怪蛋。`fauna/diag-egg*`、`fauna/reversed*` 是这一轮和倒序发放实验的脚本。
- `test-duck-egg-order.log` 只改变发放顺序，刷怪蛋改在索引 5，同一客户端确认消耗并收到第二只鸭子，服务端列出两只鸭子的位置。测试程序现按游戏流程处理重连后第一轮输入，再选择索引 0 的刷怪蛋。此处只修改测试入口。
- `fauna/libtest.log` 记录注册表完整性、拒绝不匹配的 JAR、网络包与版本选择等 12 项通过，另有 1 项需专用原版多版本服的忽略测试未运行。`fauna/replay-final.log` 记录最终生产补丁的重放和逆向验证。`ios-duck3.log` 为设备静态库构建，`build-duck4.log` 为最终宿主测试客户端构建。Rust 工具链的 rust-objcopy 仍提示缺少 libLLVM.dylib，已跳过对应的调试符号剥离。
- `launch-202612191112/`、`launch-202612191115/`、`package-*.log`、`verify-*.log` 和 `fauna/package*` 为两轮打包的工作目录、日志和入口。仓库 `dist/fabric-duck-202612191112/` 是最后一次修改测试脚本前的包，保留本机。最终包复用生产代码相同的已验证 arm64 设备库，清单随测试脚本更新。

### 最终验证

- `test-duck-final.log`、`test-duck-repeat.log` 于 11:16 CST 在两个新世界连续通过。每轮都收到六种物品，确认鸭子的类型、位置和准星目标，使用实际图集和温带成鸭纹理生成 192 个顶点，使用触控攻击入口发出徒手攻击。两次均由 4 HP 变为 3 HP，控制台查询一致，重连后仍是 3 HP。使用第 1 格鸭子刷怪蛋后检查消耗和新实体，服务器也在玩家 5 格内找到无测试标签的另一只鸭子。
- `test-nugget-final.log` 于 11:17 CST 通过背包移动、丢弃、拾取、合成与重连，服务器独立查得 11 粒。所有临时服均已停止，`runs/` 和 `fauna/runs/` 为空。
- `fauna/audit.py` 对照产物与 75 项源文件指纹，验证两个支持版本的二进制标记和鸭子纹理路径，未打入 JAR、CLASS 或 HMOD。最终产物为 `dist/fabric-duck-202612191115/NCLR-26.3-Fabric-DuckMod-202612191115-unsigned.ipa`，98,398,573 字节，SHA-256 为 `1abb110b742da0ccd31332e8e24beea3b530802bbcfad706c1dc32a5d970a42e`。发布说明草案在 `fauna/release.md`。
- 验收覆盖 macOS 无窗口 Rust Game 联机、arm64 iOS 构建、符号和应用包验证。测试选择鸡的骨架与固定温带成鸭贴图，尚未验证各变体、投射物运动、音效播放、自然 AI、GPU 最终画面或 iOS 真机操作。

## 第三阶段 · 静态骨架与年龄、变体联机

2026-12-19，以下路径仍相对 `.local/nugget-lab/`。前两阶段仅作历史记录。设备导入仍只接受 Duck Mod 5.0.1 和 Netherite Nuggets 1.7.0 的原始 SHA-256 和文件大小。新增候选只在 Mac 上离线读取，未启动这些模组或加入设备导入白名单。

| 本机路径 | 来源与用途 | 保留范围 |
| --- | --- | --- |
| `rig/candidates.json`、`rig/additional/{*.json,*.jar,fetch.log}` | Modrinth v2 的 Fabric 26.3 生物分类筛选、版本元数据和 4 个下载样本。Friends & Foes 超过本次采样上限，未下载，不计入结果 | 原件仅供本机测试。与 `fauna/` 的 4 个复用样本均按版本文件 SHA-512 复核 |
| `rig/server/`、`rig/{check,probe.py,probe.log,server.log}` | Duck 独立回环探针，端口 34978，记录变体表和实体元数据。探针读取在服务器关闭后遇到 EOF，完整联机结论采用下方 Game 日志 | 已停服，不分发世界和原始记录 |
| `rig/extract/`、`rig/{scan,scan.log,more.log,inspect.log,*.models.json,*.failures.json}` | 初次扫描、诊断与分工厂结果，部分早期日志来自尚未支持的整包失败路径 | 仅本机，保留编译缓存 |
| `rig/{test-models,models.log,inspect-all,inspect-all.log,example.log,results/}` | 最终 Rust 测试与离线检查工具，结果中的模型和几何数据仅供本地核对 | 不提交或分发导出数据 |
| `rig/{fixture/,vanilla,vanilla.log}` | 独立导出器测试树，用符号链接只读访问已有 26.3 client.jar 和 `resources/{entity-models,mob-data}.json`。不修改源文件 | 只可按需清理测试副本，保留引用源 |
| `rig/export-target/`、`rig/export-models-target/` | 本轮在两个 port crate 下生成的 Cargo 缓存移到此处，避免重复复制进 prepare 树 | 保留 |
| `horizon-model-fresh/`、`horizon-model-test/` | 初次 cargo check 和 client-lib 测试编译树，未作为补丁源或最终 Game 证据 | 验收后可按需清理独立副本，保留缓存 |
| `patch-source/`、`generate.py`、`rig/{add.py,extend.py,generate-more,net-edits,game-edits,model-edits}` | 基线解包及有序前置补丁、实验辅助脚本。持久源码在 port、patches 与 tools 中 | 辅助脚本仅用于本次开发 |
| `live/`、`ios-a/`、`previous-model*/`、`previous-ios-model*/`、`*model*.log` | 从 vendor 重新 prepare 的宿主及设备构建树、历史副本与日志。编译缓存仍在 `target/`、`ios-target/` | 保留缓存和验收记录 |
| `rig/{replay.log,launcher.log,launcher-native.log,package,audit.py}` | 重放、启动器编译、打包与归档核验。SwiftUI 宏首次被沙盒拦截，重新编译对象通过 | 保留验收记录 |

### 样本与实测结果

| 原始模组 | 本机 JAR | 静态结果 |
| --- | --- | --- |
| [Duck Mod 5.0.1](https://modrinth.com/mod/mcduckmod/version/lvGmqGkc) | `fauna/mcduckmod.jar` | 3/3 个 LayerDefinition 工厂，成年、幼年、寒带成年分别 8、5、8 个非根节点，48、48、60 个四边形。已接入客户端 |
| [Deer Mod 0.8.0+26.3](https://modrinth.com/mod/Nxu5cwsq/version/KB60p0Z4) | `fauna/Nxu5cwsq.jar` | 1/1，18 个非根节点、198 面，验证颈、头、鹿角与左右分支 |
| [Fish of Thieves 26.3.1.3](https://modrinth.com/mod/fish-of-thieves/version/6TA8ZJB6) | `rig/additional/fish-of-thieves.jar` | 11/11，10 个鱼模型和 1 个耳机。Wrecker 有 16 个非根节点、102 面，验证鱼嘴层级 |
| [Living Things 26.3-2.3.2](https://modrinth.com/mod/living-things/version/ICKEIwGp) | `rig/additional/living-things.jar` | 21/23。大象 26 个非根节点、216 面，验证三段象鼻。AncientArmor 需要 HumanoidModel.createMesh，AncientBlaze 遇到未支持的循环条件 |
| [Snuffles 1.8.0](https://modrinth.com/mod/snuffles-fabric/version/4bQBmBFe) | `rig/additional/snuffles-fabric.jar` | 1/2，成年 Snuffle 12 个非根节点、60 面。幼体依赖 BABY_TRANSFORMER |
| [Untitled Duck Mod](https://modrinth.com/mod/untitled-duck-mod/version/R3vpHCeV) | `fauna/untitled-duck-mod.jar` | 无匹配工厂。GeckoLib 的鸭、鹅模型分别有 12、13 根骨骼，合计 23 个方块 |
| [Creeper Rebirth](https://modrinth.com/mod/creeper-rebirth/version/bUuDcHIE) | `fauna/creeper-rebirth.jar` | 无匹配工厂。20 个 .geo.json 共 169 根骨骼、304 个方块 |
| [Cosy Critters](https://modrinth.com/mod/cosy-critters/version/BrSfHZnf) | `rig/additional/cosy-critters.jar` | 本次两种入口都未发现适用模型，不能据此断言该模组无模型 |

```
df5e90c77df48194e9750d63641cd36e83f453e1e7cc56b83c755ee3e97748c5  fauna/Nxu5cwsq.jar
e2b620b588d9de9eba4b771349d6991bf40b2d1636011e45908beba68445b7bc  fauna/creeper-rebirth.jar
1fd25df6215c1b3aae33af5638b7aa08bc47294f268162d08aa274d5a6e9d939  fauna/untitled-duck-mod.jar
261f82b884949375a6d69afd311ef9a52395932749ee9b91a051178dcd2ad54a  rig/additional/cosy-critters.jar
028e40aaf0454bab91efc53d3333dbfb71cd7d0b054411cb4ca451f2071ea93e  rig/additional/fish-of-thieves.jar
8b6ede35b795f20f419009ed8b4b3686c99bc7aaedf689e90ee674b376be3fda  rig/additional/living-things.jar
d7fd51ac49de7577a259ac9ec2cdf48f6da6631cf68dd4abcd0e93b217d74273  rig/additional/snuffles-fabric.jar
```

### 证据边界

- 5 份存在匹配 Java 入口的 JAR 共发现 40 个工厂，恢复 37 个。这里计数包含附件和坐姿等变体，不能换算为生物数或任意模组兼容率。其余 3 份没有发现可用的该类入口。离线工具另读出 22 份 GeckoLib 几何，检查父子引用、重名和环，保留原始单位与坐标，尚未在引擎中转换或渲染。
- `rig/models.log` 的 5 项测试含实际 JAR、树和顶点结构校验、尺寸拒绝与修改常量对照。三套 Duck 几何逐字段等于对应的 chicken、chicken_baby 和 cold_chicken 模型。单独将内存中的成年模型常量 left_wing 改为 test_wing 后，输出同名节点改变且几何保持一致。生产导入校验未放宽。`rig/example.log` 的骨架引用检查通过。
- `rig/vanilla.log` 的原版模型 3 项与生物数据 6 项全部通过。最初直接运行导出器测试缺少参考文件，复测使用隔离目录和修改前本机 Rust 导出的参考表，未做独立 Java 渲染器逐顶点对照。`rig/replay.log` 的 15 项通过，覆盖干净基线、重复 prepare 和一次性副本反向检查。
- `local-model1.log` 和 `test-model-live1.log` 验证首版联机。6 张 PNG 逐字节比对、3 套模型键、6 种年龄及变体的 CPU 网格均通过，受击后客户端和服务器均为 3.728 HP，重连和使用刷怪蛋通过。服务器动态变体顺序为 cold、temperate、warm，按名称选择外观，默认温带可以不发变体字段。

### 最终构建与复测

- `build-model2.log` 和 `ios-model1.log` 分别是最终宿主 Game 测试程序和 arm64 iOS 静态库。两个独立准备树的模型解析和 Duck 绑定源码已与仓库逐文件比对。Rust 的符号剥离工具仍报告缺少 libLLVM，相关构建脚本跳过了剥离。链接及产物验证通过。
- `fauna/libtest-model.log` 记录 13 项定向测试通过，包括会话和字段不匹配时禁用额外解码。1 项需要单独原版多版本服的测试未运行。
- `test-model-final.log`、`test-model-repeat.log` 是最终客户端在两个临时世界的独立 Duck 回归。两轮均接收 6 种物品，按位置比对全部 6 种外观的模型键、年龄和纹理。寒带成鸭 240 顶点，其余各 192。徒手准星攻击后客户端与服务端分别核对到 3.792、3.0 HP，重连保持伤后血量，刷怪蛋消耗和新生成的无探针标签实体均已确认。
- `test-nugget-model-final.log` 记录独立下界合金粒服入服、背包移动、丢弃、拾取、合成、服务端查询 11 粒和重连通过。`rig/verify-final.py` 及 `rig/verify-final.log` 再核对日志、两个 runs 目录为空及 127.0.0.1:34978 监听已关闭。
- 构建号 `202612191259`。打包前的 `symbol-*.txt`、`strings-*.txt` 记录静态库转换符号、同步通道、模型表与变体标记。`launch-*/`、`package-*.log`、`verify-*.log`、`build-*.manifest.json` 和 `rig/audit-*.log` 记录应用构建、项目验证及 79 项源文件摘要复核。IPA 中无 JAR、class、hmod 或额外样本资源。独立复验时 WASM 检查临时改写同名 manifest，已恢复包含全部源摘要的构建原件并比对。未进行模拟器或 iOS 真机 GPU 画面验收。
- 仓库相对路径为 `dist/fabric-duck-202612191259/NCLR-26.3-Fabric-DuckMod-202612191259-unsigned.ipa`。大小 98,458,069 字节，SHA-256 为 `80a6ed314ac0ab0df5246e11a935e8f438d2159e587452b6e991550a1ff86edc`。仅交付测试 IPA，保留本地构建目录与日志。
- [GitHub 私仓预发布](https://github.com/kexinOvO/nclr-test-builds/releases/tag/fabric-duck-model-202612191259) 已确认仅含上述一个 IPA。发布前核验仓库为 PRIVATE 且可写。`rig/release.md`、`rig/github-202612191259.json` 与 `rig/release-check.py` 记录说明和回读核验，远端字节数与 SHA-256 匹配。

## 第四阶段 · Java Native Server 版本隔离

2026-12-19。仍使用 `.local/nugget-lab/`，本轮未下载新模组。正式入口为「版本」或首页版本选择中的内置 **Java Native Server**，接着到「模组」点「导入模组」。该入口可选择 .hmod 或支持的 Fabric JAR，普通版本只接受 .hmod。专用版的游戏模式入口只保留多人游戏，继续显示选项、退出等辅助操作。

两种模式仍共用 `horizon-mods/` 和开关文件。按转换包的清单 ID 和名称识别此前导入的 Duck Mod、Netherite Nuggets，包括改名的转换包。普通模式仅检查清单，排除这些包的内容加载、已安装列表和 Fabric 握手。切换版本不会删除文件或清空已有开关。内置版本通过保留标识符选中，自建同名配置不会开启 JAR 权限。

| 本机路径 | 用途与证据 | 处理 |
| --- | --- | --- |
| `native/{generate-before.py,more,rust.py,launcher.py}`、`generate.py` | 从 vendor 基线加前置 overlay 生成 fabric-items 补丁，开发辅助脚本仅供溯源 | 非交付文件 |
| `live/`、`previous-native1/`、`ios-a/`、`previous-ios-native1/` | 全新 prepare 的测试和设备树及其先前副本，运行时代码已比对 | 保留编译缓存，不用于生成补丁 |
| `native/{store_check.py,store.m,store,store-test,store-build.log,store-test.log,testhomes/}` | 在 Mac Foundation 运行从当前源码提取的版本管理和模组列表代码。模拟偏好、文件识别和转换回调，覆盖新建、旧配置、重名、导入、重启、隐藏和恢复、重置 | 临时样本目录，不含真实用户配置。未操作真机文件选择器 |
| `native/{run-host,run-lib,isolated.log,menu.log,library.log}` | 使用已核验的两份 JAR 生成改名包，并用同名普通模组对照。核对普通、专用、普通三次筛选，以及主菜单和输入 | 临时测试包由 Rust 测试释放 |
| `build-native1.log`、`ios-native1.log`、`native/{launcher.log,launcher-final.log,replay.log}` | Mac 宿主和 iOS arm64 静态库、启动器编译、补丁重放和逆向核验。Rust 工具链仍提示 rust-objcopy 跳过调试信息剥离 | 保留日志与缓存 |
| `test-native-duck.log`、`test-native-nugget.log` | 已授权的回环 Fabric 26.3 服，分别使用 Duck Mod、Netherite Nuggets | 独立临时世界和进程在各轮结束时释放 |
| `native/{package,prepack.log,audit.py,audit.log,release.md,release-check.py,github-*.json}`、`launch-*/`、`symbol-*.txt`、`strings-*.txt`、`package-*.log`、`verify-*.log` | 新开关、导入符号和变体标记，IPA 编译、核验和发布记录 | 仅 IPA 交付到私仓 |

### 版本与联机验证

- Mac 版本管理测试、双转换包筛选和独立主菜单测试均通过。专用版按钮列表不含单人游戏和 Realms，多人游戏可进入安全提示或服务器列表，回到普通版能重新进入单人游戏。
- `native/library.log` 共 133 项通过，1 项失败，3 项默认忽略。失败项 `without_a_resolver_the_friends_icon_is_inactive_and_opens_nothing` 要求无解析器时禁用好友图标。现有 `nclr-engine-2da1c007.patch` 直联实现始终启用此入口。`native/friends-d65821e57b717d61.log` 与 `native/friends-39c3e555b769044b.log` 分别用改动前和本轮二进制独立复现相同断言，未改动好友功能。`native/other-cases.log` 单独复核其余用例。忽略的版本切换用例已单独执行通过，另外两项为每日 F5 和需专用原版多版本服的回归。
- 专用版开启时 Duck Mod 的 6 种外观、准星攻击、受击后血量 3.792 HP、重连和刷怪蛋通过。下界合金粒丢弃、拾取、合成、服务端核对 11 粒和重连通过。两轮独立临时服均已停止，两个运行目录为空。上述测试均在 Mac 进行，未启动模拟器或真机。
- 15 项 WASM 与补丁检查通过。最终启动器源码、arm64 对象、设备静态库和 IPA 核验通过，79 项源摘要匹配。打包前已核验版本开关、导入函数和变体标记，包内不含模组、class 或游戏 JAR。
- [私仓预发布 202612191332](https://github.com/kexinOvO/nclr-test-builds/releases/tag/java-native-server-202612191332) 仅有一个未签名 IPA。仓库相对路径为 `dist/java-native-server-202612191332/NCLR-26.3-Java-Native-Server-202612191332-unsigned.ipa`。本地与远端均为 98,474,836 字节，SHA-256 为 `9118af4f4f0d6db21dc737f19b3bf5ce2482d772ff37f9d038db63f2f54ccb36`。

## Fabric 26.3 注册表动态同步

复测目录为 `.local/fabric-sync-lab/`。从 vendor 基线顺序应用引擎、多版本、Fabric 物品和 Polymer 补丁后生成 `patches/fabric-registry.patch`。宿主和设备各从基线重新准备，构建树不用于生成补丁。原服仅查配置、模组摘要和连接日志，保持正版验证及原有世界。隔离测试仅监听本机回环地址，每一轮都使用新世界。

| 隔离测试输入 | SHA-256 |
| --- | --- |
| Fabric API 0.170.0+26.3 | `b09d2387498d66f1abaf68a88ad7d26e9f59d2a3eb75e6f7c4cd25b4972ce63b` |
| Advanced Netherite 2.4.4 | `fbe6c57b6125534562ef4067f8e19b7ff2ee313466f5e4a7d4ef7cfda1c86f9e` |
| Explorer’s Compass 2.5.2 | `0524c71d3da36a249d8cf01745e2c60ebb5b7005515879f9efde9a329b9287cb` |
| More Tools 1.10.1 | `84f5809253a6e04e8a74b9a2185fee430ae671869892690f4667fe89a29a1321` |

- `sample/` 与原服这四份 JAR 已按摘要比对。Fabric Loader 0.20.1，registry-sync-v0 8.0.10。`probe3.log` 与 `sync.bin` 记录隔离服 52,104 字节的 v8 同步包。物品 1,707 项，其中新增 49 项。方块 1,290 项，新增 4 项。组件 132 项，新增 10 项。More Tools 的 Polymer 物品使用原版载体，独立于上述新增 ID。
- `test-final-{dynamic,component,old}.log` 使用真实 Game 客户端，核对三张表的双向映射、49 个新增物品共 98 个背包和第一人称模型、服务端发物、创造槽位、服务端数量、实时方块与重连后的区块。旧包测试从转换结果中移除新增的组件描述，以模拟已安装的转换包。新包测试发送带符号整数、布尔、字符串和方块位置列表，按组件名和值核对重连前后的数据，单次收发核对原始字节。
- `test-final-{alpha,beta}.log` 记录独立测试模组 Plain Cargo 在两个临时服的结果。票据 ID 为 1659 和 1660，锌箱 ID 为 1287 和 1286，里程组件 ID 为 122 和 123。两次使用相同模组文件，均通过发物、创造取物、方块和重连。可用 [注册顺序测试](../tools/fabric/README.md#同一份-jar-的两种注册顺序) 复测。上述数值仅是观察结果。
- `lib-final.log` 记录 61 项通过，另有 1 项原版多版本服测试默认忽略。`palettes-final.log`、`isolation-final.log` 记录三类调色板及普通版与专用版隔离。`replay-final.log` 记录 15 项 WASM 和补丁检查。`store.log` 使用本机 Foundation、模拟转换回调和临时目录核对同内容重导、异内容拒绝、仅更新组件信息并保留备份。`source-compile-full.log` 记录启动器源码和 arm64 对象检查。
- `protocol-final.log` 中协议与缓冲区 159 项通过、12 项默认忽略，`models-final.log` 中组件与资源 155 项通过、41 项默认忽略。`test-final-{moretools,nugget,duck}.log` 中 Polymer 35 件工具、合金粒合成与服务端清点、Duck 生物的攻击血量和刷怪蛋均通过，三服已分别重连。
- `order-final.log` 另用仓库中的 `registry_order.py` 生成一次测试 JAR 并启动两次，复现两组不同的 ID，运行目录已清空。`build-live-final.log`、`build-ios-a-final.log` 的宿主和 arm64 设备树均从基线重建，26 份关联源码逐文件一致。构建脚本仍报告 rust-objcopy 找不到 libLLVM，跳过了部分调试信息剥离。链接、符号和成品检查通过。未启动模拟器。
- [私仓预发布 202612192343](https://github.com/kexinOvO/nclr-test-builds/releases/tag/java-native-server-fabric-202612192343) 仅包含 `dist/java-native-server-202612192343/NCLR-26.3-Java-Native-Server-202612192343-unsigned.ipa`，98,538,254 字节。GitHub 与本机 SHA-256 均为 `3320f14dcc84f2285afdb62ea1bc1eed68608106facadb2a0a8d69bb4d369cf2`。86 项源码摘要匹配。包内不含 JAR、class、hmod 或测试存档。原有统一导入入口随本次构建交付。WASM 成员缺失、清单缺失、内容变化及改写清单四项反向验证均通过。

### 原服登录核验

2026-12-19 北京时间，原服 `25565` 保持 `online-mode=true`。上线前 22:52:38、22:53:31、22:54:52 三次因未完成 Fabric 同步而被拒绝。交付上述 IPA 后，同一账号于 23:54:28 完成正版验证，23:54:29 登录，23:54:30 出现 `joined the game`，23:56:22 记录 `Disconnected` 和离开世界。期间约 112 秒，无 Fabric 拒绝、注册表或解码错误。23:54:32 服务端出现一次落后 2,036 毫秒（40 ticks）的警告。日志没有说明断开的发起方，也不能识别具体客户端构建号或证明模组界面与渲染效果。原服核验限于查看日志，未操作服务端控制台、配置或存档。


### 本轮分页与护甲修复

- 服务端提供的 Polymer 标签和动态注册表标签共用一个页面分配器，先填充第 2 页的空位，再继续向后分页。原版搜索、物品栏和快捷栏的常驻位置不参与分配。隔离实测中 moretools:items、nclr:fabric/advancednetherite 和 nclr:fabric/explorerscompass 均位于第 2/2 页，更新同步内容后仍能保持选中标签。
- Fabric 物品注册表只传 ID，不能提供 Java Item.Properties 的默认组件。导入时读取装备资源图层，登录时使用服务端 minecraft:head_armor、chest_armor、leg_armor 和 foot_armor 标签为新增物品补齐 equippable.slot 与 asset_id。不会复制原版护甲的防护值、耐久或配方，也不按模组 ID 写死。
- test-armor-b 通过 16 件护甲模型、创造模式四槽穿戴、断线重连、切换生存、卸下、右键重新穿戴和服务端装备槽核对。test-armor-b-component 与 test-armor-b-old 也通过，说明组件同步和旧导入包兼容。
- 本轮使用真实 Game 客户端和隔离 Fabric 26.3 服务器。原服未改配置、存档或服务端文件，IPA 登录前的最终真机验证仍需查看原服登录日志。


## 单人游戏与通用 Codec 引擎

2026-12-29。Fabric 实例不再限制为仅多人游戏：标题页恢复标准单人、多人和 Realms 入口，模组目录与 JAR 导入隔离保持不变。单人世界由内置集成服务器提供逻辑服务端，物理客户端通过本机内存连接作为逻辑客户端加入。

- 集成服务器加载 `SyncData` 时，在现有 `registries.json` 和自定义统计之后，运行时追加被动 Fabric JAR 目录中的物品与方块 ID；`mod_content` 生成 prepared `registries.json` 和远程创造标签时仍排除这些 ID，远程 Fabric 注册表同步仍以服务端下发为准。
- 客户端仅在本机内存连接（`local.is_some()`）时使用追加后的 builtin 注册表；远程服务器连接和回放继续使用原始 prepared 注册表。`connect_local` 成功加入后按本地目录填充创造搜索标签。
- 新增 `patches/fabric-singleplayer.patch`，修改 `lan/data.rs`、`game/network/villager_client.rs`、`game/network/remote/mod.rs`、`game/network/remote/connection.rs` 和 `game/interface/developer_launch.rs`，并同步加入 `scripts/prepare-horizon.sh` 与 `scripts/test-wasm-std.py` 的逆序校验列表。`port/hzr-fabric/{assets.rs,mod.rs}` 提供本地目录读取和注册表追加辅助函数。
- 在干净准备树重放全部补丁通过：`prepared /private/tmp/horizon-patchcheck at 2da1c007d805b4090fc10812762944a3d1a59667`，退出码 0。
- 最终准备树上的 `fabric_singleplayer_round_trip` 通过（27.19 秒）：启用 Netherite Nuggets 原始 JAR 打开集成世界，创造取物、服务端背包确认、关闭保存并重开保留物品。
- 新增 `fabric_singleplayer_passive_round_trip` 通过（28.02 秒）：运行时构造最小被动 JAR（`demo:ruby` 物品和 `demo:ruby_block` 方块），确认 prepared `registries.json` 不含这些 ID，客户端和服务端物品表与方块状态均可解析，服务端放置方块后客户端收到更新，创造搜索取物、服务端背包确认及重开后物品和方块均保留。
- 通用 Mojang Codec/DynamicOps 引擎与上述改动一同验证：`hzr-fabric-runtime` 全量测试通过（含 `codec_guest_matches_expected_behavior`、24 项库测试、3 项与 15 项集成测试），`hzr-java-runtime` 全量及 bytecode 测试通过。
