# Fabric 新物品与自定义生物联机测试

客户端从启用的 JAR 转换包读取资源，连接时按当前服务器下发的 Fabric 表绑定 ID。两个内置版本共用引擎和基础资源。

## 方块行为与物品亮度

1.21.1 的静态报告按方块状态列出轮廓、碰撞、遮挡、交互、发光和支撑的覆盖率。报告里的邻格规则表示碰撞会读取一个相邻位置。未知遮挡保留相邻面，未知碰撞和轮廓回退到整格。物品提示不再附加亮度行，报告中仍保留整包光照覆盖率。手持和掉落照明沿用动态光源开关。

导入后保留对应版本目录里的 `originals/`。更新后会重新生成派生表，有原始哈希的旧包可以从匹配的原件补读缺失的类。缺少导入元数据或原始哈希时，若报告显示提取不全，可重新导入原件。分析器版本变化后，旧的辅助选择需要重新确认。模型只能在本机提供的候选中选择或跳过。

维护原版 ABI 时，使用与 `vanilla-classes-1.21.1.txt` 对应的纯原版 intermediary 客户端 JAR 和 JDK 21 的 `javap`，从仓库根目录运行 `python3 tools/fabric/behavior_abi.py /path/to/client-intermediary.jar`。生成的 `port/hzr-export-models/src/vanilla-behavior-1.21.1.txt` 记录原版设置来源、方法覆盖关系和静态常量形状。模组注册和状态值在客户端从各自的 JAR 提取。

## 物品与生物的客户端适配

1.21.1 的通用导入会从本地类索引查找物品设置、食物属性、容器、旧版双色刷怪蛋和实体模型工厂。派生资源只进入当前启用包的资源层，原包保留，用户资源包仍可覆盖。具备类索引的旧包可直接使用。静态分析遗漏的注册方式和动态脚本仍需逐项核对。

- 食物按可确认的物品绑定启用食用或饮用，服务端决定最终饱食、物品变化和效果。请在生存模式、饥饿值未满时持续使用，并核对返回的容器。
- 台面同时具备读取主手的交互方法和物品渲染器，并且服务器已同步该方块时，主手使用只触发一次方块交互。客户端显示同步的首槽物品。测试时分别检查放入、取回、工具加工、换区块与重连。
- 旧版模板刷怪蛋使用原始配色生成新图标。实体按本地匹配结果加载提取的模型、兼容原版骨架和纹理。运行时生成的部件或旋转贴片会标记为部分支持。无法匹配时，报告单独统计替代外观。模型层、外观和网络注册分别检查。进服请对照另一位玩家核对同一实体的出现、移动和消失。
- 客户端可以恢复静态几何和简化动作。多层特效、幼体、动态皮肤和依赖服务端自定义数据的姿势需要实际验证。

## 选择启动版本

在「版本」页或首页列表里选择与服务器匹配的内置版本，再到「模组」导入 JAR。两个内置版本都支持单人及多人游戏。手动指定协议、「更多服务器版本」开关和自建同名版本不会改变它们的目标协议。

| 版本 | 协议 | 转换包和模组配置所在目录 |
| --- | --- | --- |
| Java Native Server · 26.3 | 777 | `mods-java/26.3/` |
| Java Native Server · 1.21.1 | 767 | `mods-java/1.21.1/` |

每个目录各有一份 `horizon-mods.txt`，记录开关、按键和运行预算。相同 ID 的 JAR 可分别导入、启停和删除。JAR 声明的 Minecraft 依赖与所选版本不符时会拒绝导入。普通 `.hmod` 文件仍存放在共享的 `horizon-mods/`，普通版本沿用根目录的配置，且不会加载 JAR 转换包。

通过启动器成功导入 JAR 后，原文件保存在 `mods-java/<游戏版本>/originals/`，转换包仍为上一级目录中的 `<模组 ID>.hmod`。同名且内容相同的原件只保留一份。通过转换包冲突检查后，遇到同名但内容不同的原件会加上 ` (2)`、` (3)` 等编号。直接导入 `.hmod` 不会生成原件。旧安装可通过重新导入原始 JAR 补存。

`originals/` 中的文件不会自动启用，也不会直接执行。旧转换包缺少服务索引时，引擎只从同版本目录中 SHA-256 与导入记录完全一致的原件读取 `META-INF/services/` 声明。在模组列表删除转换包会保留原件，仍可从该目录重新导入。需要释放空间时可在「文件」中单独删除原件。「清除本地数据」会同时删除转换包和原件。

升级时，旧的 Java Native Server 选择和未分版本的转换包归入 26.3。启动器从 `mods/`、`horizon-mods/` 和 `mods-java/` 根目录按清单识别旧包，首次初始化时为 26.3 复制一份旧配置。1.21.1 从空清单开始。同名同 ID 的包如果内容不同，会保留目标包并将旧包移为 `.bak` 备份。迁移失败时保留原文件，下次启动重试。

## 模组转换报告和可选 AI 辅助

1. 在「Java Native Server」选择目标版本，在「模组」中导入原始 JAR 并启用。导入结束后查看报告，也可从「模组 → 模组转换报告」重新分析。老转换包缺少类索引或原始文件摘要时，请重新导入相同版本的 JAR。
2. 首页按进服风险优先排序。可按「需关注」「可用 AI」「已应用」「状态」筛选，点开模组查看功能和依据。报告按已启用的包分析，包含导入失败、依赖冲突、类文件未保留、状态声明不全和仅运行时可验证的部分。提取成功只说明本地证据符合该功能的规则。请在目标服核对交互结果。点右上角「更多操作 → 导出完整报告」可保存所有已分析包的功能依据、版本指纹和已应用结果，便于对照两次导入。导入失败的文件仅统计数量，报告不含模型请求、密钥或原始文件。
3. 在「设置 → AI 模型（LLM）」选本机模型或在线 API。本机模型需要 iOS 26 和可用的 Apple 智能。使用在线服务时，填写兼容 OpenAI Chat Completions 的 HTTPS 基础地址或完整对话地址和 API 密钥，点「拉取模型」后搜索并选择支持对话的模型。拉取只请求对应的 `GET /models`，保留地址前缀，例如 `/v1/models`。服务商未提供列表时可手填模型 ID。点「保存」后，所有游戏版本共用模型来源、服务地址、模型 ID 和高级选项。改用本机模型会保留上次保存的在线配置。
4. 默认预览尚未应用的转换项。全部应用后，底部仍可点「重新转换」，也可在模组详情单独选择已应用项。只有新结果通过校验才会替换原方案。点「选择」可限定模组、只重试失败项或接续未完成项。进入模组详情可逐项选择。预览可直接打开同一设置页。相同输入合并为一次请求。核对目标服务、模型、提示和片段，最后确认后才开始转换。在线转换会发送候选、字段类型、注入目标、调用链、配置条件、资源选择器片段、资源名、生物外观候选、部件名称或方块行为统计。JAR、账号、服务器下发的记录、玩家输入和日志均留在本地。网络失败不会自动重试或切换服务。
5. 每项通过后单独保存。系统暂停、手动停止、模型跳过或请求失败后，在报告内选中未完成项，重新预览并确认。可逐项撤销，或在右上角恢复全部默认方案。重新启动游戏后生效。断点仅记录版本指纹与功能 ID。已验证的选择在当前实例的 `mods-java/<版本>/semantic/choices.json`，状态布局记录包含模型和提示词版本，并绑定当前证据摘要。更换游戏版本、启用的包、原件摘要、识别到的配置或分析器版本后会复核有效性。切换模型时，已应用的有效布局仍保留到下一次成功转换或撤销。
6. 每次确认的辅助转换会在当前实例的 `mods-java/<游戏版本>/semantic/llm-logs/` 下生成一个独立目录。目录中的 `events.jsonl` 记录运行开始、每次请求、HTTP 状态、原始回复文件、解析后的转换结果、本机验证结果和失败原因。`*-request.json` 保存实际发送内容，`*-response.raw` 保存服务商或设备模型的原始回复，`*-result.json` 保存经过候选表校验的结果。日志请求体不包含 API 密钥。响应超出上限时会保存截断内容并标记 `truncated`。

### 分析状态变更

在 1.21.1 的「模组转换」点「更多操作 → 分析状态变更」，可重新检查并筛选涉及方块的模组。打开「AI 分析状态变更」可预览按方块拆分的证据。模型需要给出属性值顺序和可核对的依据。仅程序标为条件可选的属性允许用空数组表示停用。通过校验后，程序按游戏规则展开组合并绑定到渲染模型，进服时再按服务器下发的方块顺序分配状态 ID。

确认后每个布局最多自动修正两次。模型会收到原始证据和结构化错误类别，例如属性顺序与字段声明冲突。每次请求单独记入日志，使用在线服务可能产生额外费用。校验失败不会覆盖已生效的布局。完成后可从模组详情恢复默认方案。

应用读取版本目录和实例目录下的 `config/`，包括一层子目录，识别 JSON 布尔字段。无法识别的配置格式、动态插件或服务端专用条件可能影响推断。已识别的未决条件会出现在分析结果中。若无法确定变更所用的字段或声明，连接到使用该方块的服务器时会提示具体原因。

### 进服风险诊断

在报告首页点「AI 诊断进服风险」，或在单个模组详情选中诊断后返回预览。在线模型会收到预览中列出的模组 ID、版本、风险类别、依赖版本、相关方法与资源片段和本机布局摘要。确认后才开始请求并记录日志。模型会给出具体原因、优先处理方向和一至六条操作建议。诊断建议显示在对应模组详情中，不计入已应用项，也不会清除警告或更改注册表、依赖与协议。

方块状态存在全局风险时，即使某个模组的状态声明已全部提取，其他模组的运行时注入也可能改变它在注册表中的起始位置。启动器会从内置版本映射、基础资源和本机 JAR 生成状态基线，并让 AI 结合本机候选诊断版本与配置差异。不会要求用户安装外部状态报告。无法从本机证据确认的运行时行为仍会保留风险提示，需用实际连接结果核验。版本冲突按依赖声明处理。

### 密钥与高级选项

- 新输入的密钥默认在点「保存」时写入此设备的钥匙串，按完整对话地址隔离。可在对应地址下替换或删除。关闭「保存密钥到本机钥匙串」后，从启动器设置输入的密钥只用于拉取列表，从转换预览打开设置时还可用于本次转换。已有密钥会保留。也可以不填密钥先保存模型配置，没有已存密钥时在预览中临时填写。
- 默认开启「严格限制回答格式」。服务商不支持 JSON Schema 时可关闭，客户端仍会验证结果。设备与在线请求均由模型自行决定生成长度，客户端不发送输出 token 上限或关闭推理的参数。网络响应有独立的 8 MiB 保护，只有最终选择会交给本机校验和保存。

### 静态提取的边界

- 先从资源、JAR 内声明和受限的字节码分析恢复注册名、槽位顺序、布局、纹理和数据字段。只在能证明列表编解码、行键、注册方向和点击回调一致时启用选择操作。服务器仍需同步对应菜单、完整窗口和允许发送的通道。未知分支、歧义、超限、无法识别的组件或冲突会限制相应功能。
- AI 可从本机候选中选取表单输入框和选项组的标签、只读辅助字段、选项布局、列表主副列与排序、计量器文案与显示格式、候选背景、方块行为、生物外观与动作，也可以跳过。生物候选依据本机资源、尺寸和模型部件构建。具体外观和动作会随选择一起写入派生缓存的指纹。只有一列的列表也可选择排序方式。表单的初始值、提交字段和顺序、可选范围与权限取自本地声明和服务器消息。模型返回编号，本机恢复相应声明并再次验证。方块 ID、属性顺序、物品组件、未知协议、任意 Java 逻辑和 Mixin 注入都不交给模型猜测。未入选、验证失败和界面撤销均保留原有静态路径。
- iOS 26 优先使用系统持续处理任务和系统实时活动。提交失败时使用限时后台任务，iOS 16.1 及以上在启用实时活动且保留已签名扩展时还可显示进度。后台执行时间由系统决定。重签时应保留主应用及其 `.conversion` 扩展并匹配各自的标识符，主应用的后台任务匹配项为 `<主应用 ID>.conversion.*`。系统不允许任务时仍可在前台完成。

### Java 运行时文件与 NIO 边界

运行时通过 `VirtualFs` 提供有界的 `java.nio` 文件能力。未设置沙箱根时文件只存在于当前运行时的内存中；设置沙箱根后仅允许访问 `config/` 和 `game/`，并拒绝解析到这两个目录之外的路径（包括指向外部的绝对路径和 `..` 穿越）、反斜杠、NUL 和符号链接跟随。单文件上限 1 MiB，最多 4,096 个文件，最多 64 个监视键、256 条排队事件、每个条目 64 个用户自定义属性和每个属性 1 MiB。

- `Files` 支持存在性与类型检查、大小、时间、所有者/组、POSIX 权限、DOS 标志、basic/posix/dos/owner/user 属性视图、`readAttributes`、`getAttribute`/`setAttribute`（含 `user:` 属性）、创建文件/目录/临时文件、硬链接和符号链接、删除、带 `REPLACE_EXISTING`/`COPY_ATTRIBUTES`/`ATOMIC_MOVE` 的复制与移动、读写字节/字符串/行、输入输出流、`newByteChannel`、带选项的 `newBufferedWriter`、`walk`、`walkFileTree`、`find`、`lines`、`list`、`newDirectoryStream`、`getFileStore`、`getFileSystem`、`mismatch` 和 `probeContentType`。`Path`、`Paths`、`FileSystem`、`FileSystems`、`FileStore`、`FileTime`、`Instant` 和常用 `java.io.File` 方法已绑定。
- `ByteBuffer` 支持分配、包装、切片、复制、只读视图、标记、压缩、相对/绝对基本类型读写、字节数组和字节序。`FileChannel` 支持 `open`、`read`、`write`（含 gather/scatter `ByteBuffer[]` 重载及带范围的重载）、`position`、`size`、`truncate`、`force`、`close`、`isOpen`、`transferTo`、`transferFrom`、`map`（`READ_ONLY`/`READ_WRITE`/`PRIVATE`）、`lock` 和 `tryLock`；`MappedByteBuffer` 写入会同步回文件，`force` 刷新；`FileLock` 支持有效性、范围和共享模式，关闭通道会释放锁。`DELETE_ON_CLOSE` 在通道关闭时删除文件；`SYNC`/`DSYNC` 在真实沙箱根上写入后尽力执行宿主同步；`SPARSE` 作为提示接受。`transferTo`/`transferFrom` 也会调用已加载的 guest `WritableByteChannel`/`ReadableByteChannel` 实现；未加载或非 guest 的通道类型仍抛出 `UnsupportedOperationException`。
- `WatchService` 通过目录快照（大小、时间、内容指纹）报告创建、修改和删除事件。`poll()` 和 `take()` 都是有界非阻塞实现；没有事件时 `take` 返回 null，不启动线程。带超时的 `poll(timeout, unit)` 以 5 ms 步进等待请求的超时时间，上限 1,000 ms，负超时抛出 `IllegalArgumentException`。关闭服务会使键失效，之后轮询抛出 `ClosedWatchServiceException`；取消键会丢弃排队事件。
- 内存文件系统保存 POSIX 权限、所有者/组、访问/修改/创建时间、DOS 只读/隐藏/归档/系统标志以及用户自定义属性（`UserDefinedFileAttributeView` 与 `user:*` 属性名）。用户自定义属性在 `move` 和带 `COPY_ATTRIBUTES` 的 `copy` 中保留，删除条目时清除；它们是内存覆盖层，不会写入宿主扩展属性。真实沙箱根上的权限和时间使用宿主元数据，所有者和组使用 `uid:`/`gid:` 与 `chown`；出于安全边界，真实沙箱根不跟随符号链接。内存 `FileStore` 报告有界容量，真实沙箱 `FileStore` 的容量值为 0。
- 文件错误映射为 `FileAlreadyExistsException`、`NoSuchFileException`、`NotDirectoryException`、`DirectoryNotEmptyException`、`FileSystemException` 或 `IOException`；通道错误映射为 `ClosedChannelException`、`NonReadableChannelException`、`NonWritableChannelException` 和 `OverlappingFileLockException`；缓冲区错误映射为 `BufferUnderflowException`、`BufferOverflowException`、`ReadOnlyBufferException` 和 `InvalidMarkException`。

仍不在该有界 NIO 子集内：阻塞式监视线程（带超时的 `poll` 上限 1,000 ms，`take` 非阻塞）、跨进程文件锁、`AsynchronousFileChannel`、面向未加载或非 guest 通道类型的 `transferTo`/`transferFrom`、映射缓冲区的共享内存语义、内存文件系统中真正共享内容的硬链接（共享文件键但复制字节）、跨文件系统移动、`FileSystem.getPathMatcher`、`FileSystem.newFileSystem`、宿主扩展属性持久化（用户自定义属性是内存覆盖层，限制为每个条目 64 个、每个 1 MiB）、真实沙箱根上的 DOS 隐藏/归档/系统标志持久化和创建时间更新、真实沙箱根上的符号链接跟随、`SPARSE` 分配行为（仅作为提示接受），以及超出真实沙箱根上尽力 `sync_all` 的持久 `SYNC`/`DSYNC` 保证。`ByteBuffer` 的包装/数组/切片/复制/只读视图复制字节而不是共享存储；`Files.write`/`writeString` 会自动创建缺失的父目录；`Files.newDirectoryStream` 忽略 filter/glob 参数；`Files.walk`/`Files.find` 接受 `FOLLOW_LINKS` 但不跟随符号链接；`Files.newInputStream` 和 `Files.newBufferedWriter` 不拒绝不支持的打开选项；`FileChannel.lock` 每个通道只跟踪一个锁而不是重叠区间；`FileTime`/`Instant.toString` 使用毫秒格式而不是 ISO-8601；`File.getCanonicalPath`/`Path.toRealPath` 不解析符号链接；内存权限位只报告而不在读写时强制；`probeContentType` 返回 null；真实沙箱上的 `chown` 和 `FileChannel.force` 为尽力而为。NIO 回归测试覆盖内存和真实沙箱路径，包括符号链接与路径穿越拒绝。

### 本地复测

在仓库根目录用 JDK 21、Rust 和 Xcode 运行以下命令。将 `HORIZON_DIR` 设为全新准备的 Horizon 目录。Swift 测试通过独立偏好设置和模拟传输验证配置恢复、拉取模型、转换响应、取消、断点和部分成功，无需密钥。

```sh
WORK="$(mktemp -d)"
python3 tools/fabric/static_states.py
python3 tools/fabric/static_screens.py --horizon "$HORIZON_DIR"
xcrun swiftc -parse-as-library -swift-version 5 ios/NCLRSemanticCore.swift tools/fabric/SemanticChecks.swift -o "$WORK/semantic-checks"
"$WORK/semantic-checks"
```

在新准备的 Horizon 目录执行 `cargo test -p horizon-client-lib --lib -- fabric_items::`。提供以冒号分隔的本机测试 JAR 路径 `NCLR_SEMANTIC_JARS` 和空的输出目录 `NCLR_REPORT_DIR`，可单独运行 `cargo test -p horizon-client-lib --lib local_import_report_and_game -- --ignored --nocapture`。只看整包报告时设 `NCLR_STATIC_ONLY=1`，需要对比外部表时设 `NCLR_TSV` 指向同一份客户端导出。可将生成的 `report.json` 路径传给 Swift 测试。仅在有对应录制数据时运行 `replay_direct_state_capture`，设置 `NCLR_CAPTURE_HOME` 为导入后的输出目录，`NCLR_CAPTURE_BASE` 指向包含 26.3 `facts.json` 和 `gameplay-facts.json` 的资源目录（默认使用注册表所在目录），`NCLR_REGISTRIES` 为本地原版 registries.json，`NCLR_CAPTURE` 目录包含同步包 mod.bin 和逐状态导出 van-rows.tsv、mod-rows.tsv。请勿将这些文件放进应用资源。

## 1.21.1 联机

1.21.1 使用 Fabric API 的 `fabric:registry/sync/direct`，由空分片标记结束。客户端核对原版表和本地资源，回复 `fabric:registry/sync/complete`，按本次连接协商的范围双向换算扩展 ID。旧协议在转换物品栈时使用同一次连接确认的组件编码，重连或重新配置时清空。导入时会为旧版 `models/item/` 模型生成缺少的 `items/` 定义。依赖检查以 Java 21、Fabric Loader 0.20.1 和 Fabric API 0.107.0+1.21.1 为基准。更新内置 Loader 版本时，分别核对 Fabric Meta 的 [1.21.1](https://meta.fabricmc.net/v2/versions/loader/1.21.1) 和 [26.3](https://meta.fabricmc.net/v2/versions/loader/26.3) 最高稳定版本。该版本仅用于依赖解析。

客户端按 1.21.1 原始名称和编号校验物品、方块、数据组件、实体、方块实体、音效、粒子、属性、命令参数类型、状态效果、游戏事件、配方序列化器、菜单和村民职业。校验通过后才替换为本地原版表，模组追加部分沿用服务器的顺序。非 `minecraft` 的原版命名空间也要保留。物品冷却包使用的规范化名称含有新版改名，不能用于校验旧版同步包。

维护版本表时，用未加载模组的 1.21.1 原版数据生成器导出的 `reports/registries.json` 重新生成。表中每段以注册表名开头，后续各项省略 `minecraft:` 前缀，按数字 ID 从零排列。

```sh
python3 scripts/generate-fabric-wire-names.py reports/registries.json > port/hzr-fabric/wire-1.21.1.txt
```

通用 JAR 的材质和兼容资源可以共用命名空间，已导入的转换包也适用。相同模组 ID、重复的物品或方块注册仍会冲突。普通内容模组仍独占其声明的命名空间。

1.21.1 转换器也读取 `fabric.mod.json` 的 `jars` 列表中声明的子包模型、方块状态、物品定义、材质和语言。外层同路径文件优先。子包类和数据包不会获得执行权限。旧转换包若缺少子包资源，请先备份并移走对应的旧 `.hmod`，然后在 1.21.1 版本下重新导入原始聚合 JAR。只更新应用无法补回这些文件。

仅适用于现有转换器和受限运行时能处理的 Fabric 内容。需要专用客户端代码或私有协议的模组需单独验证。下文的 Polymer、Duck Mod、下界合金粒和其他 26.3 示例仅适用于 26.3。

在新准备的 Horizon 目录中单独执行以下测试。最后一项使用本机 TCP 测试对端，覆盖协议选择、登录、注册表分片、配置完成、模组物品槽位和自定义 VarInt 组件回传。真实服务器进服、渲染及真机交互需另外验收。

```sh
cargo test -p horizon-mod-package --lib java_profile_switches_round_trip -- --ignored
cargo test -p hzr-community --lib java_mod_directory_matches_engine_discovery
cargo test -p horizon-client-lib --lib java_profiles_pin_the_wire -- --ignored
cargo test -p horizon-client-lib --lib fabric_767_tcp_round_trip -- --ignored
```

## Fabric 注册表动态同步

选择与服务器匹配的内置版本，导入对应的内容模组，确认开关已打开，完全退出应用再启动。客户端无需导入 Fabric API。服务端按原来的方式加载 Fabric API 和模组。

- 旧通用转换包中保留了方块状态文件和物品模型。升级后首次启动会重建本地状态映射，已有资源无需重新导入。若需要自定义组件、握手、静态界面或运行时回调，请用新版本重新导入同一份原始 JAR。只有新增文件全部属于转换器生成的字段或类文件，且原有清单和所有文件压缩数据完全一致时才会升级，并在同目录保留 `.bak` 备份。资源不同的同名包仍需用户自行处理。
- 协议 777 的配置阶段检测到服务端公布完成通道后，客户端声明 `fabric:registry/sync`，读取 v8 的命名空间、属性和带符号 ID 差值，核验原版 ID 与本地资源。成功后回复 `fabric:registry/sync/complete`。注册表只在当前连接和配置阶段生效，原始 `registries.json` 保持不变。
- 物品用 `assets/<命名空间>/items/<路径>.json` 匹配。创造栏按服务端实际注册的物品分组，按命名空间翻页和搜索。没有默认堆叠信息时，普通物品按单件取出。
- 转换器静态识别直接声明并注册的布尔、VarInt、UTF-8 字符串和方块位置列表组件，按组件名绑定本次连接的数值 ID。启用的 Fabric 入口还可通过受限 Java 回调注册流编码器、菜单和自定义网络消息。注册表本身不包含组件编码、界面布局、渲染器或 AI。收到无法确定长度的组件时不能安全跳读。
- 断开、重连或重新配置时重新建立映射。若提示缺少物品、方块或命名空间，先核对已启用的 JAR 及其版本。关闭 JAR 后重启可撤销本地资源加载。

### 多状态方块

- 客户端从 `assets/<命名空间>/blockstates/<路径>.json` 读取 `variants` 的属性组合及 `multipart` 的条件。单条 variant 可以省略对模型无影响的属性，但展开后每个组合必须恰好匹配一条规则。一个选择器里的加权模型、旋转和多部件模型共用对应的状态。客户端复用引擎的方块和模型表，生成每种属性组合的本地状态。
- 联机时按服务端方块注册顺序拼接各方块的状态映射。属性按名称排序，先出现的变化最慢。没有完整声明时，布尔值按 `true, false`，连续整数按数值升序，枚举按原版状态表中相同值集的唯一顺序。区块、单方块和批量更新共用本次连接的映射。
- 1.21.1 在没有外部报告时静态读取已导入的类索引，关联方块注册工厂、状态属性、原版字段别名和枚举的序列化值，按 Java 声明补全模型省略的属性。此步骤不运行字节码。已包含类索引的转换包可直接使用。缺少索引时需要重新导入原始 JAR 才能做静态提取。
- 1.21.1 读取基础资源的 `facts.json` 和协议版本适配器，重建原版状态前缀。导入时从 JAR 和声明的嵌套库提取 Mixin 配置、目标类、注入方法、属性定义、分支和辅助方法。按当前启用组合重新分析，支持共享属性扩展、构造器替换、继承和条件追加。完整声明优先用于模型行绑定。程序会核对枚举顺序、总量、索引覆盖和投影。
- Fabric 同步包只传方块名和编号。Mixin、条件注册和运行时生成的属性可能改变原版或模组状态，模型本身无法证明状态完整。遇到这种组合可导入描述变更的运行时状态声明，或使用下方的完整状态报告。缺失资源、规则重叠、无法确定枚举顺序或报告与服务端方块集合不符时会报错。每个方块最多 4096 个状态，每个 JAR 最多展开 16384 个渲染状态。使用报告时，超过渲染预算的方块组可以合并模型未使用的属性，保留含水属性和每个网络编号的映射。碰撞仍沿用模板，方块实体动画另行适配。
- 单个方块最多 4096 个状态，单个 JAR 最多展开 16384 个源模型状态。已确认的声明可以展开到每个 JAR 65536 个本机状态，仍受引擎总量限制。实际注入和行为效果需要联机复核。
- `port/hzr-export-models/src/vanilla-symbols-1.21.1.txt` 由下述工具在未加载任何模组的原版客户端上生成，记录原版字段、类、父类调用和设置别名。生成时使用 JDK 21 编译后，在独立目录运行 `java -cp "$WORK/classes:$CP" nclr.StateReport`。不要用加载了模组的输出替换原版符号。移动端不会执行该工具。

### 开发者对照测试与旧报告兼容

正常导入和联机都不要求安装状态报告。以下流程仅用于开发时记录 Java 客户端的实际布局并作独立对照。已有报告启用时仍按原有规则严格核对方块集合。

在仓库根目录设置 `CP` 为包含 1.21.1 intermediary 命名的游戏 JAR、Fabric Loader 和运行库的 Java classpath。使用 JDK 21 编译导出工具。以下示例使用独立的临时目录。

```sh
WORK="$(mktemp -d)"
javac -proc:none -cp "$CP" -d "$WORK/classes" tools/fabric/StateReport.java
python3 tools/fabric/state_report.py exporter "$WORK/classes" "$WORK/state-exporter.jar"
```

将 `state-exporter.jar` 放入该 Java 客户端的 `mods/`，启动一次，在游戏目录找到 `nclr-states.tsv`，导出完成后移走工具。需要手工生成转换包时，将 `GAME` 指向该游戏目录，再运行以下命令。

```sh
python3 tools/fabric/state_report.py pack "$GAME/nclr-states.tsv" "$WORK/Fabric-1.21.1-states.hmod" --jars "$GAME/mods"
```

使用 `--jars` 前先移走导出工具。此目录应只包含参与导出、在手机上也启用的原始 JAR。打包工具会把这些文件的 SHA-256 指纹按顺序写入报告，导入和启动时都会核对。直接导入 TSV 或省略该参数仍可校验协议、属性、模型和服务器方块集合，但无法核实原始 JAR 版本。更换版本或影响状态的配置后请重新导出。

回归测试使用全新的导入目录，设置 `NCLR_CAPTURE_BASE` 指向真实基础资源，清除 `NCLR_TSV` 和 `NCLR_LLM_DIR`。在录制回放阶段设置 `NCLR_EXPECT_LOCAL=1`。测试会断言未加载外部报告，再检查原版前缀和每一行模组状态。录制文件只用于验收。

### 有界 Mixin 子集与 refmap/remap

通用转换器在导入时读取 `fabric.mod.json` 的 Mixin 配置，对转换包类池中的目标类应用有界 Mixin 语义。提供匹配版本的原版 `client.jar` 时，转换器会把 Mixin 指向的原版类按预算加入类池（最多 256 个目标、总计 4 MiB、单类 512 KiB）。转换后的原版类以 overlay 方式保存：被修改的方法执行转换后的字节码，未修改的方法回退到宿主绑定。

- **refmap/remap**：从顶层模组 JAR 或任意嵌套 JAR 读取配置指定的 `refmap` 资源（最多 1 MiB，共享导入预算），解析 `mappings` 与 `data` 上下文；优先使用 `intermediary`、`named:intermediary`、`searge`、`notch`，否则回退到第一个 `data` 表或 `mappings`。会重映射 `@Mixin` 目标、注入器方法选择器、`@At` 目标与 `@Desc` 的 owner/返回/参数类型、`@Shadow`/`@Accessor`/`@Invoker`/`@Overwrite` 成员名，并支持通配符和完整成员引用键。Mixin 或注解上的 `remap = false` 会关闭对应重映射。Mixin 配置和 refmap 资源也会在嵌套 JAR 中查找。
- `@Accessor`、`@Invoker`（含 `@Invoker("<init>")` 构造器工厂）生成字段和方法访问器。
- `@Shadow` 字段和方法解析到目标成员（包括继承成员、`prefix` 和 `aliases`），并重写复制方法中的引用。
- `@Inject` 支持 `HEAD`/`RETURN`/`TAIL`/`INVOKE`/`INVOKE_ASSIGN`/`INVOKE_STRING`/`FIELD`/`NEW`/`CONSTANT`/`JUMP` 注入点、`CallbackInfo`/`CallbackInfoReturnable`、目标参数捕获、`cancellable`、`@Local` 捕获、`@Coerce`、命名或多个 `@Slice`（含 `CONSTANT`/`JUMP` 与 `MIXINEXTRAS:EXPRESSION` 边界）、`@Share`（含 namespace 与延迟初始化）、可变 `@Local` 引用类型（`LocalRef<T>` 与 `Local*Ref` 基本类型引用）、`@Surrogate` 回退处理器（所有注入器签名失败时尝试，符合 Mixin 语义）、`@Group` min/max 计数，以及 `@Desc(next = @Next(...))` 的 lambda/实现方法选择。`require` 和 `allow` 会校验注入次数；`expect` 仅解析为诊断元数据，本有界运行时不强制。
- `@Redirect` 支持 `INVOKE`/`FIELD`/`NEW` 构造器目标与 `MIXINEXTRAS:EXPRESSION` 注入点，要求处理器静态性与目标方法一致。
- `@Overwrite`（含 `aliases`）、`@Unique`、`@Mutable`、`@ModifyVariable`（`HEAD`/`RETURN`/`TAIL`/`STORE`/`LOAD`）、`@ModifyArg`、`@ModifyArgs`（`Args` 处理器会改写为 `Object[]` 视图）、`@ModifyConstant`（int/float/long/double/string/class/null 常量，支持 ordinal 和 slice）、`@ModifyReceiver`、`@WrapWithCondition`（v1/v2，逻辑 void 操作）、`@ModifyReturnValue`、`@ModifyExpressionValue`（含比较、数组创建、方法/构造器引用、常见值产生表达式、嵌套比较如 `foo(a == b)`，以及 `a && b`、`a || b`、`!a`、`a ? b : c` 和分支形式短路条件等跨控制流汇合点的表达式）、`@WrapOperation`（多个 `@At`/目标、`INVOKE`/`FIELD`/`NEW`/`CONSTANT` 与 `MIXINEXTRAS:EXPRESSION` 注入点，覆盖比较、数组读写、`instanceof`、cast、简单算术/一元/转换/arraylength/数组创建、invokedynamic/方法引用和跨控制流汇合点表达式（物化值作为被包装参数传入，`Operation.call(value)` 返回该值），并支持非静态 previous handler、previous handler 任意额外参数（含 `@Local`/`@Share` 与 trailing 目标参数）以及当前 handler 独立的 trailing 参数的链式处理器）、`@WrapMethod`（拒绝初始化器目标）、`@Intrinsic`（`displace`，目标存在时按 Mixin 兼容校验，支持 synthetic 方法和非 soft-interface 方法的 displace）、`@Interface(unique = ...)`、跨 Mixin 的 `@Final` 传播（含 injector 方法）、`@Definition`/`@Expression` 选择器（顶层比较/相等、一元 `~`、数组创建、方法/构造器引用和 `@Slice` 边界）、`@Local`、`@Coerce` 覆盖常见 Mixin/MixinExtras 写法，并支持构造器、`<clinit>` 合并、字段初始化器和接口目标。
- `@Desc` 目标选择器按显式 owner/name/返回/参数描述匹配；`@Implements`/`@Interface` 添加接口并在校验目标接口存在该方法且可见后合并去掉前缀的方法；`@Pseudo` 在目标缺失时静默跳过；`@Final` 保护目标方法不被覆盖和注入，包括被 `@Final` injector 方法（含 `@WrapMethod`）选中的目标方法；`@Mixin(priority)` 决定应用顺序；`setSourceFile` 复制 Mixin 的 `SourceFile` 属性；`@Dynamic` 解析 `value`/`mixin` 并附加到目标查找与注入器诊断信息中，保持 Mixin 的装饰性诊断语义。
- 转换包在 `assets/<模组 ID>/nclr/fabric_runtime/vanilla.json` 记录被修改的原版方法；运行时据此决定哪些 overlay 方法执行转换后的代码。

仍未覆盖：`@WrapMethod` 的初始化器目标（`<init>`/`<clinit>`）按 MixinExtras 语义拒绝；`@Expression` 仍为有界子集（支持捕获、`?`、`this`、字面量、标识符/`@Definition` 成员、字段访问/赋值、方法/静态/super 调用、`new`、`return`/`throw`、数组访问/存储、算术/位运算/移位、一元负号与 `~`、比较/相等（含嵌套比较）、数组创建、cast、`instanceof`、方法/构造器引用、`@Slice` 边界，以及 `a && b`、`a || b`、`!a`、`a ? b : c` 等值形式跨控制流汇合点表达式；分支形式短路链仅匹配纯 `&&`/`||` 链，`if (a && (b || c))` 这类混合分支形式仍不匹配）；`@WrapOperation` 表达式注入点会拒绝不支持的指令，链式处理器会把 previous handler 的额外参数捕获为当前 clone 的隐藏参数，因此不再要求 previous handler 签名固定为“被包装参数 + `Operation` + trailing 目标参数”，也不再要求当前 handler 的 trailing 参数前缀匹配；`@Dynamic` 为装饰性元数据，其 `value`/`mixin` 描述会附加到诊断信息；`@Intrinsic` 仅在目标存在时校验 `@Overwrite`、静态方法和非前缀非 synthetic 方法，并支持 synthetic 与 soft-interface 方法的 `displace`。未支持注解、选择器、类池外目标或校验失败的目标会跳过并记录诊断，不会猜测执行。Mixin 类本身仍保留在转换包中；修改后的目标类在写入前会重新校验。原版 overlay 路径保持有界，不会执行任意原版静态初始化。

### 有界 Gson 支持

运行时为模组提供有界、兼容 Gson 2.14 的 JSON 能力，所有入口共用 256 KiB 输入/输出/树/流缓冲、嵌套深度 32 和最多 65,536 个 token 的硬限制；超限时抛出 `JsonSyntaxException`、`JsonIOException` 或 `MalformedJsonException`，不会无限增长内存或递归。

- **树模型**：`JsonElement`、`JsonObject`、`JsonArray`、`JsonPrimitive`、`JsonNull`、`JsonParser`、`JsonStreamParser`。对象保持插入顺序，支持 `add`、`addProperty`、`remove`、`set`、`addAll`、`contains`、`iterator`、`forEach`、`entrySet`、`keySet`、`asMap`、`deepCopy`。加入父树的子元素保持引用，之后修改子元素会反映到父树。构造的 `JsonPrimitive` 保留原始数字类型，解析得到的数字和数字字符串返回 `LazilyParsedNumber`。
- **流式 API**：`JsonReader`/`JsonWriter` 支持严格/宽松模式、注释、单引号字符串、无引号名称和值、宽松模式下的 `NaN`/`Infinity`、`peek`/`hasNext`/`skipValue`、路径、嵌套上限、缩进/`FormattingStyle`、HTML 转义、`serializeNulls`、`jsonValue` 和关闭状态检查。
- **Gson/GsonBuilder**：`toJson`/`toJsonTree`/`fromJson` 各重载、`getAdapter`、`getDelegateAdapter`、`newJsonReader`/`newJsonWriter`、`newBuilder`、`serializeNulls`、`htmlSafe`、`fieldNamingStrategy`、`toString`。构建器覆盖字段命名策略、排除策略、`@Expose`、`@Since`/`@Until` 与版本、字段修饰符、日期格式与日期/时间样式、长整型与数字策略、HTML 转义、格式化、特殊浮点值、不可执行 JSON、复杂 Map 键、严格模式、`disableJdkUnsafe`、`disableInnerClassSerialization`、反射访问过滤器、实例创建器、自定义适配器/工厂/层级适配器、序列化器/反序列化器和委托适配器。
- **反射与泛型**：`TypeToken`（含匿名子类、`getParameterized`、`getArray`、`isAssignableFrom`、相等与哈希）、`ParameterizedType`、`GenericArrayType`、`WildcardType`、`TypeVariable`、`Class` 泛型父类/接口/类型参数、`Field.getGenericType`、`FieldAttributes` 以及运行时注解（`@SerializedName` 及 alternate、`@Expose`、`@Since`、`@Until`、类/字段/工厂上的 `@JsonAdapter`、`nullSafe = false`）。泛型字段类型会沿声明类层级解析后传给适配器。
- **内置适配器**：基本类型与包装类型、`String`、`BigDecimal`、`BigInteger`、`LazilyParsedNumber`、枚举、数组、集合、Map（含复杂键）、`JsonElement` 子类、`Date`、`Calendar`、`UUID`、`URL`、`URI`、`Locale`、`StringBuilder`、`StringBuffer`、`Class`、`BitSet` 和原子标量/数组类型。

日期格式、日期/时间样式、`Date.toString()` 和 `Calendar` 字段使用运行时本地时区。有界时区层先检查 `TZ`（支持 `:Area/City`、`UTC`/`GMT`、固定 `GMT±HH:MM` 和 `CST-8` 这类 POSIX 形式），再按平台读取：Windows 注册表（`TimeZoneKeyName` 与 `TZI`/`Dynamic DST`，通过 CLDR `windowsZones.xml` 和 tzdb 别名映射）、iOS/macOS 的 Foundation `NSTimeZone`（可读 TZif 时优先使用，否则用 Foundation 过渡规则回退），或 Unix TZif 数据库（`/etc/localtime`、`/etc/timezone`、`/usr/share/zoneinfo`、`/var/db/timezone/zoneinfo`），单文件上限 1 MiB。它解析 `TimeZone` ID、原始偏移、夏令时偏移、缩写，以及由 JDK 25 生成的紧凑 CLDR 表中的 42 种常见 locale 及 `Locale.ROOT` 本地化显示名；其他 locale 回退到英文。`Locale.getAvailableLocales()` 和 `DateFormatSymbols.getAvailableLocales()` 使用 `tools/fabric/gen_locale_data.py` 从 JDK 25 生成的完整 1158 个 locale 表（`locale_names.bin`），包含语言、国家/地区、文字、变体和 `toLanguageTag()`/`forLanguageTag()` 行为。Gson 的 `DefaultDateTypeAdapter` 仍按 Gson 2.14.0 的行为使用 `Locale.US` 模式。`Gson.toString()` 按顺序输出 Gson 2.14.0 的完整内部工厂列表（内置适配器、按注册逆序的用户工厂/适配器、自定义日期适配器、集合/Map/反射工厂），使用 `Class@hex` 对象身份和 `instanceCreators` 映射；静态内置对象在同一 VM 内共享身份，构建器为每个 Gson 创建的工厂拥有新身份，默认 `Object.hashCode()` 和 `System.identityHashCode()` 共享同一 VM 本地身份哈希。`Object.toString()` 按 `Class@Integer.toHexString(hashCode())` 格式化并虚调用 `hashCode()`，因此只重写 `hashCode()` 而不重写 `toString()` 的类与 Java 一致；数组 `toString()` 使用 `[I@hex`/`[Ljava.lang.String;@hex`，而不是列表格式。JVM 身份哈希本身也是进程本地且未指定的值，不是地址哈希，因此十六进制值不跨运行时移植。`JsonReader` 在首次读取时有界切分输入，但会保留错误之前的 token，使嵌套和语法错误在读取到失败 token 时才出现；大小和 token 上限仍保持有界。反射只使用有界类元数据，不执行任意构造器或静态初始化；`ReflectionAccessFilter` 结果会用于反射适配器和构造器，但可访问性按公开类和公开成员判断，不执行完整的 JVM 模块/包访问检查。`JsonObject.entrySet`/`keySet`/`asMap` 为常见 Map/Set/Entry/Iterator 操作返回实时视图，`forEach` 遍历当前条目。`JsonPrimitive.hashCode` 对构造和解析的数字遵循 Gson 的整数、double、`LazilyParsedNumber` 和 `BigDecimal` 规则。回归测试用 Gson 2.14.0 编译 `port/hzr-fabric-runtime/tests/GsonGuest.java`，与 `gson_expected.txt` 对比（期望文件在 `Asia/Shanghai` 下生成，VM 测试固定该时区以保证确定性），并单独检查 256 KiB、深度和 token 限制；另一次运行在 `America/New_York` 下直接与 JVM 对比以覆盖夏令时偏移，缺少 `javac` 或本地 Gson JAR 时跳过。`port/hzr-java-runtime/tests/timezone.rs` 直接与本地 JVM 对比本地时区发现、本地化显示名及 `TimeZone`/`Calendar`/`Date` 行为。`port/hzr-java-runtime/tests/identity.rs` 直接与本地 JVM 对比 `Object.toString()`、重写的 `hashCode()`、数组身份及 `System.identityHashCode()` 行为。iOS 上以 Foundation `NSTimeZone` 为主，不依赖 `/etc/localtime` 可读；`aarch64-apple-ios` 目标已通过编译检查，真机行为仍需在 iPhone 上验证。

### 运行时状态声明（Mixin 替代）

Mixin、条件注册或运行时生成的属性改变方块状态时，可以不启动 Java 客户端，直接导入一份局部声明 JSON：在「模组」页导入 `.json`，原件保存在 `mods-java/<版本>/declarations/`，转换包为 `state_decl_<hash>.hmod`。声明按方块列出 `add` / `replace` / `remove` 三种属性操作，只覆盖受影响的方块与属性；1.21.1 与完整状态表不能同时启用，一次只启用一份。格式、校验、限制和进服核对见 [docs/fabric-state-declarations.md](../../docs/fabric-state-declarations.md)。

```json
{
  "schema": 1,
  "protocol": 767,
  "blocks": {
    "minecraft:oak_stairs": { "add": { "soaked": ["true", "false"] } },
    "mymod:pipe": { "replace": { "fluid": ["empty", "water", "lava"] } }
  }
}
```

26.3 使用 `"protocol": 777`，同样可以修改原版方块（基于 26.3 资源目录的 `facts.json` 打补丁）：

```json
{
  "schema": 1,
  "protocol": 777,
  "blocks": {
    "minecraft:oak_stairs": { "add": { "soaked": ["true", "false"] } },
    "mymod:pipe": { "replace": { "fluid": ["empty", "water", "lava"] } }
  }
}
```

维护内置原版基线时，使用不加载任何模组的同版本 intermediary classpath。下列命令同时生成属性字段表和原版状态域，再校验方块总数及状态总数。

```sh
(cd "$WORK" && java -cp "$WORK/classes:$CP" nclr.StateReport)
python3 tools/fabric/state_report.py vanilla "$WORK/vanilla.tsv" "$WORK/vanilla-states-1.21.1.txt"
cmp "$WORK/vanilla-states-1.21.1.txt" port/hzr-fabric/vanilla-states-1.21.1.txt
cmp "$WORK/vanilla-classes-1.21.1.txt" port/hzr-export-models/src/vanilla-classes-1.21.1.txt
```

运行 `python3 tools/fabric/static_states.py` 可用 JDK 21 和 Rust 单独验证静态提取。测试只编译合成的类，按正序和逆序读取，覆盖同名物品与方块、枚举序列化、原版属性别名和条件声明拒绝。

### 静态容器界面

保留完整类索引的 1.21.1 转换包可在启动时重新分析界面。只含资源或握手信息的旧包需要重新导入原始 JAR。导入后确认已启用，彻底退出并重启应用。基础布局在转换包的 `assets/<模组 ID>/nclr/fabric_screens.json` 中，按当前类索引推导的列表和表单可在「模组转换报告」查看。

导入器为带运行入口的包生成 `assets/<模组 ID>/nclr/fabric_runtime/services.json`。受限 Java 运行时按声明顺序查找同包的公开实现，要求类型匹配并具有公开无参构造函数。旧包缺索引且无法匹配原件时，重新导入原始 JAR 可补齐声明。服务发现成功后，后续调用仍受客户端已实现的 Java 和 Fabric 接口限制。

- 导入时只读 class 文件。提取器用 `MenuType` 字段和屏幕构造函数的菜单参数关联注册名、`AbstractContainerMenu` 与 `AbstractContainerScreen`，按 `addSlot` 的调用顺序记录槽位。支持固定坐标、末尾的 `addStandardInventorySlots`、面板尺寸和从原点裁切的背景贴图。没有可用背景时使用原生槽框。
- 进入服务器后仅启用当前 Fabric 菜单注册表中的布局。原有原版界面和原生模组界面优先。客户端等待完整的容器内容包，校验自定义槽位和后续 36 个背包槽位的总数。数量不符会关窗，不写入背包。点击和关闭走游戏协议，由服务端判定物品是否可放入、能否取出和产物内容。
- 1.21.1 的补充分析会追踪常量循环、父类槽位和有限的工厂调用，也可识别同步整型字段的比例、裁切进度图、零槽列表窗口及已证明的单 UUID 选择消息。只有当前窗口收到对应数量的槽位才允许点击。任意脚本绘制、动态改变槽位、复杂表单、地图搜索、客户端预测和无法还原的私有消息仍需额外实现。
- 对于 1.21.1 零槽编辑页，分析器追踪注册工厂、委托构造、初始记录、控件读写和单条保存消息。当前支持以 UUID 标识的记录、一个有长度上限的单行文本框和可选的服务端枚举列表。输入框可使用游戏键盘按钮，回车只结束编辑。服务端拒绝编辑时显示只读提示。仅在窗口和通道确认后才可保存一次，取消或按退出键只关窗。若回调还要求关闭界面，客户端在发送后关窗。涉及多条消息或未识别条件的动作不会被拆开执行。
- 用 `tools/fabric/loopback.py` 的 `--registry` 测试时，可另加 `--menu 菜单ID 槽位序号 物品ID`。例如，将测试方块设为祛魔台，再加 `--menu disenchanting_table:disenchanting_table 1 minecraft:book`。测试在重连后打开方块，检查绘制、槽位命中、放书、取书、关闭与重新打开。测试客户端还会模拟未完成同步、背景缺失和槽位数量不符，依次检查点击拦截、原生槽框和安全关窗。

### 动态容器与 Traveler’s Backpack

1. 选择内置 **Java Native Server · 26.3**，分别重新导入原始的 Traveler’s Backpack 11.4.8 Fabric 和 ForgeConfigAPIPort 26.3.1 Fabric 两份 JAR。检查开关，完全退出启动器再启动。服务端保留 Fabric API 和这两份模组。这个组合在客户端只需要导入两份 JAR。
2. 在世界里手持标准背包，对空使用，打开背包界面后点击装备按钮。该组合由模组管理穿戴数据，玩家物品栏里没有新增的常规盔甲槽。若要放在地上，蹲下对地面使用，再空手对背包使用。
3. 装备后按默认 **B** 打开随身背包。触控布局没有 B 时，在启动器按键编辑器选择“添加按键”，给游玩界面添加字母 B，保存后使用。展开“更多”再点卸下，检查背包返回物品栏。该路径依赖服务器配置，未验证额外饰品槽模组的联动。

服务器选择菜单 ID 并发送窗口、标题和初始数据。客户端执行本地 JAR 注册的菜单工厂，根据实际的 `addSlot` 调用顺序建立双向映射。服务端首次下发完整容器内容、总槽数吻合后才允许点击。材质来自本地 JAR 的资源，菜单按钮来自屏幕回调。受限运行时只在注册、打开、按键、点击和收到相关消息时调用。详见[运行时边界和验收](../../docs/java-fabric-runtime.md)。

默认 27 格储物对应 67 个总槽位，其中包括 36 个玩家格、2 个工具格和 2 个升级格。服务器把储物数调到 36 后总数为 76。若仍是紫黑格，检查两份 JAR 的重新导入、启用状态和是否彻底重启。若能看到模型却无法打开，检查日志里的 `Fabric runtime`、`Fabric could not open` 和 `confirmed menu`。

## More Tools 1.10.1+26.3

使用内置的 **Java Native Server · 26.3**，在模组列表启用 `moretools.hmod`。已成功导入同版本 JAR 的用户可保留原转换包。完全退出再启动，进入装有 More Tools 和 Fabric API 的 26.3 服务器。进入创造模式后打开物品栏，点面板上方的右箭头翻页，选择钻石锤图标。仅有这款模组时它在第 2 页。搜索页输入 `moretools:` 可查看全部 35 把工具。普通物品栏和生存模式不会显示创造标签。

- 通用转换包中的 `data/` 仅存档，加载时只挂载 `assets/`。More Tools 的 `vein_hammer_applicable` 引用了服务器提供的 `#c:ores`，把它混入本地原版方块标签会触发 `unresolved block tags`。挂载规则写入缓存标识，已导入的旧包会按新规则重新构建。Duck Mod 和下界合金粒的专用声明保持不变。
- 服务器的 Polymer 0.18.2 在配置阶段发送 `polymer:hello`。客户端只在专用版和协议 777 下答复，声明支持同步生命周期 v6 和创造栏 v15。服务器会在游戏阶段下发标签名、图标、列表和搜索物品。未收到对应同步时不生成本地物品 ID。
- 物品以原版载体、`minecraft:item_model` 和 `$polymer:stack` 等组件传输。客户端保留原始组件，使用已导入的 JAR 资源渲染，取物走原版创造槽位协议。切换服务器和断开连接都会清空标签。
- Polymer 独立下发的创造标签和 Fabric 注册表可共存。向原版分类插入物品、Java 客户端逻辑和 More Tools 范围挖掘描边仍未适配。
- 回环测试服使用 Fabric Loader 0.20.1，`mods/` 仅放 `fabric-api-0.170.0+26.3.jar` 和原始 JAR 的副本 `moretools.jar`。给下方联机命令加 `--moretools`。测试检查 35 把工具、图标、搜索、界面及手持模型，取出钻石锤后通过服务端 `clear horizonprobe moretools:diamond_hammer 0` 检查身份，随后断开重连。

## Duck Mod 5.0.1

下载 [Duck Mod 5.0.1 Fabric](https://modrinth.com/mod/mcduckmod/version/lvGmqGkc)。选择 Java Native Server · 26.3，在「模组」页先停用下界合金粒，再点「导入模组」选择原始文件。启动器将生成并启用 `mods-java/26.3/duckmod-5.0.1.hmod`。完全退出并重新打开应用，在多人游戏中连接已装 Duck Mod 和 Fabric API 的 26.3 服务器。服主可用 `/summon duckmod:duck ~ ~ ~2` 和 `/give @s duckmod:duck_spawn_egg` 检查。不要向客户端导入 Fabric API。

如果装过早期鸭子测试包，先备份并移走旧的 `mods-java/26.3/duckmod-5.0.1.hmod`，再导入原始 JAR。同名异内容的包会被拒绝覆盖。旧包只有温带成鸭贴图和鸡模板，单独更新应用不会补齐模型。

- Rust 在导入时校验原始 JAR 的大小和 SHA-256，读取模型声明及资源。转换产物含 6 件物品、3 套鸭子模型、6 张鸭子贴图、语言及声音资源。实体表注册鸭子与白蛋投射物。鸭子仍使用鸡的物种与动作模板，成年宽 0.4、高 0.7，视点高 0.644。
- 模型层来自 `AdultDuckModel`、`BabyDuckModel`、`ColdDuckModel` 的 `createBodyLayer`。导入器将结果写入 `data/duckmod/horizon_entity_model/duck.json`，游戏按实体类型中的 `model` 和年龄、变体选层。只在当前协议且 Fabric 注册表核验通过的 Duck 会话中识别字段 18 的序列化器 44，按动态注册表 `duckmod:duck_variant` 解析名称。温带与暖带成年共用主层，寒带成年使用冷区层，三种幼鸭共用幼体层。
- 客户端使用预编译 Rust 对限定的模型构造指令做静态求值，不加载 Java 类、启动 JVM 或使用 JIT。客户端仍须导入资源。服务器处理 AI、受击和消耗。声音变体、自定义物品组件、任意 Java 动画与其他模组组合尚未验证。
- 联机测试服务器的 `mods/` 只放对应 Fabric API 和 `mcduckmod.jar`。在下面的命令最后添加 `--duck`。脚本召唤 3 种气候 × 2 种年龄的鸭子并暂时关闭这些探针的 AI。测试依次检查包内 6 张 PNG 原始字节、注册表、物品模型、模型键、图集和 CPU 顶点。再通过准星和触控入口攻击温带成鸭，核对服务端血量，重连后使用刷怪蛋，单独验证新实体和物品消耗。此测试不创建 GPU 窗口。

## 离线骨架检查

对已核验来源的本地 JAR，在仓库根目录执行下列命令。`WORK` 是独立的可写测试目录，`JAR` 指向原始文件。输出含模型数据，请留在本地。

```bash
export CARGO_TARGET_DIR="$WORK/model-target"
cargo run --manifest-path port/hzr-export-models/Cargo.toml \
  --example inspect_skeletons -- "$JAR" > "$WORK/skeletons.json"
```

- `layers` 按类名与工厂名索引已烘焙模型，包含局部姿态、子节点、四边形、法线和 UV。仅识别静态无参的 `LayerDefinition` 入口以及受限的辅助调用和常量分支。每个失败工厂记录在 `diagnostics`，正式导入遇到不支持的工厂会拒绝转换。
- `geo` 按资源路径和序号索引 `.geo.json`。保留原始骨骼、枢轴、旋转和方块定义，生成根节点和子节点下标，检查缺失父级、重名与环。仅供离线检查，未实现 GeckoLib 到游戏渲染坐标的转换或动画播放。
- 扫到一份模型不代表它已绑定实体，也不代表已接入该模组的网络协议。额外样本、结果与未覆盖项见[临时资源表](../../docs/fabric-items-test-resources.md)。通用导入器能够提取资源，额外样本尚未验证联机适配。

按临时资源表摆放本地测试样本及 26.3 `resources/entity-models.json`，将 `NCLR_MODEL_FIXTURES` 设为该目录的绝对路径，再执行下列测试。第二条包含在内存中修改一个骨骼名的来源对照。

```bash
cargo test --manifest-path port/hzr-export-models/Cargo.toml --example inspect_skeletons
cargo test --manifest-path port/hzr-export-models/Cargo.toml -- --include-ignored
```

## Netherite Nuggets 1.7.0

第一阶段采用 [Netherite Nuggets 1.7.0](https://modrinth.com/mod/netherite-nuggets/version/aKdPHwnS)。下载这一版原始 JAR，选择 Java Native Server · 26.3，在「模组」页点「导入模组」。生成的 `mods-java/26.3/netherite-nuggets-1.7.0.hmod` 会自动启用。若引擎已在运行，退出应用再启动。客户端无需导入 Fabric API、Cloth Config 或任何 Java 运行时。测试时关闭其他新增物品的模组，在多人游戏中输入可达的服务器地址。停用该物品包后重新启动即可恢复原配置。

### 第一阶段兼容范围

* 客户端先校验整包 SHA-256，仅复制物品定义、模型、PNG 和语言文件。物品使用原版铁粒的普通堆叠模板。此模板供显示和背包预测使用。不会引入 JAR 中的类、配方、原版标签修改或掉落逻辑。
* 客户端沿用启用的内容模组注册流程，因此启用期间本地物品表也会有该物品。用独立测试环境，在打开其他存档前停用。不要用已有生产世界做测试。
* 当前使用上述通用同步流程。物品注册顺序以服务器为准，登录品牌、认证和其他版本协议保持不变。
* 早期资源包只提供下界合金粒的物品、模型和语言资源。测试服不需要 Bridge。服务端必须提供模组本身所需的依赖。缺少 Cloth Config 时服务端会提示 `me.shedaniel.autoconfig.ConfigData`。

## 复测环境

使用独立的 Fabric 26.3 服务器工作目录，准备官方启动器 `fabric.jar`、`server.jar` 和 `mods/`，版本与校验值见[临时资源表](../../docs/fabric-items-test-resources.md)。下界合金粒测试将原始模组的服务器副本命名为 `mods/netherite-nuggets.jar`。不要使用生产服目录。另备一套由本人的游戏生成的完整 26.3 资源树，包含 `facts.json`、`registries.json`、`items.json` 和 `assets/`。

在仓库根目录使用 Rust 1.99.1 和 Java 25 或 26。将 WORK 设为本次专用的空目录，SERVER、ASSETS 分别为上述两处目录。

```bash
export HORIZON_DIR="$WORK/engine" CARGO_TARGET_DIR="$WORK/target"
export CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_DEBUG=0
bash scripts/prepare-horizon.sh
python3 tools/fabric/static_screens.py --horizon "$HORIZON_DIR"
(cd "$HORIZON_DIR" && cargo test -p horizon-client-lib --lib -- fabric_items:: polymer::)
(cd "$HORIZON_DIR" && cargo test -p horizon-client-lib --lib java_native_server_menu_switch -- --ignored --test-threads=1)
(cd "$HORIZON_DIR" && cargo test -p horizon-client --lib --no-run)
```

静态界面测试用 javac 临时生成独立样例，检查同一 JAR 内的两种注册方式、不同的菜单名与贴图名、自定义尺寸、逆序槽位和条件槽位拒绝。它不启动游戏或服务器。将最后一条输出的 Executable unittests 路径设为 CLIENT。只在已接受 [Minecraft EULA](https://aka.ms/MinecraftEULA) 时运行联机测试。

单人集成服务器测试不需要启动外部服务器，使用同一份 26.3 资源树和原始下界合金粒 JAR。它打开集成服务器世界，核对客户端与服务端物品表、创造搜索取物、服务端玩家背包同步，以及关闭保存后重开世界仍保留物品：

```bash
HORIZON_TEST_RESOURCES="$ASSETS" NCLR_NUGGET_JAR="$NUGGET_JAR" \
  "$CLIENT" fabric_singleplayer_round_trip --ignored --test-threads=1
```

被动 Fabric JAR 的集成服务器测试也从同一份 PNG 在运行时构造最小 JAR，核对 prepared `registries.json` 不包含这些 ID、客户端与服务端都能解析物品和方块、方块更新能同步到客户端，以及创造搜索取物和重开后持久化：

```bash
HORIZON_TEST_RESOURCES="$ASSETS" NCLR_NUGGET_JAR="$NUGGET_JAR" \
  "$CLIENT" fabric_singleplayer_passive_round_trip --ignored --test-threads=1
```

```bash
# 仅隔离测试需要同时提供两份原始样本，联机仍每次仅启用一份。
NCLR_DUCK_JAR="$DUCK_JAR" NCLR_NUGGET_JAR="$NUGGET_JAR" \
  "$CLIENT" fabric_profile_isolation --ignored --test-threads=1
python3 tools/fabric/loopback.py --server "$SERVER" --assets "$ASSETS" \
  --client "$CLIENT" --work "$WORK/runs" --accept-eula
```

通用测试将 `TAKE` 设为某个命名空间创造分类前 45 格内的普通物品，`GIVE` 设为另一个物品，`BLOCK` 设为可放置的方块。变量值采用完整资源 ID。按需重复 `--jar`，文件名相对测试服的 `mods/`。可加 `--old-import` 检查旧转换包，或重复使用 `--component "命名空间:键=值"` 给物品附加组件。可重复传入 `--state 'sample:panel[facing=east,powered=false]'`，在实时更新和重连后核对每个方块的全部属性和烘焙模型。

```bash
python3 tools/fabric/loopback.py --server "$SERVER" --assets "$ASSETS" \
  --client "$CLIENT" --work "$WORK/runs" --accept-eula \
  --registry "$TAKE" "$GIVE" "$BLOCK" --jar "$JAR_A" --jar "$JAR_B"
```

脚本只绑定本机回环地址，临时世界和配置在结束时释放。使用 Rust Game 测试入口，加载实际资源与网络会话。下界合金粒测试第一次入服由控制台给予 2 粒，客户端在背包和快捷栏间移动、丢弃 1 粒，服务端将掉落实体移回玩家脚下触发拾取。随后控制台给予 1 锭，客户端将其放进合成格，等到服务端发回 9 粒结果后取出。服务端通过零数量 clear 查询总数，客户端断线重进后再次检查。模型检查覆盖背包、掉落和第一人称的几何与纹理引用，不创建窗口。

### 背包与独立动态菜单回环

下列命令使用上文的测试目录变量。服务端模板的 `mods/` 放置 Fabric API 及下列两份原始 JAR。请使用 Bash 数组保留文件名，并仅在已接受 EULA 时运行。坐标、槽数和材质名是外部测试的预期值。

```bash
run=(python3 tools/fabric/loopback.py --server "$SERVER" --assets "$ASSETS"
  --client "$CLIENT" --work "$WORK/runs" --accept-eula
  --registry travelersbackpack:bat travelersbackpack:standard travelersbackpack:standard
  --jar travelersbackpack-fabric-26.3-11.4.8.jar
  --jar ForgeConfigAPIPort-v26.3.1-mc26.3.x-Fabric.jar
  --model travelersbackpack:standard travelersbackpack:block/backpack/standard 36)
"${run[@]}" --refresh-import protocol --survival \
  --wear travelersbackpack:backpack_item key.keyboard.b 180 78 67 0 \
  --unwear 180 78 168 78
"${run[@]}" --place --survival \
  --menu travelersbackpack:backpack_block 0 minecraft:diamond
"${run[@]}" --place --survival \
  --menu travelersbackpack:backpack_block 0 minecraft:stick \
  --wear travelersbackpack:backpack_item key.keyboard.b 180 78 67 0 \
  --unwear 180 78 168 78
"${run[@]}" --component travelersbackpack:storage_slots=36 \
  --wear travelersbackpack:backpack_item key.keyboard.b 180 96 76 35 \
  --unwear 180 96 168 96
```

再用测试服生成的 `travelersbackpack-server.toml` 副本，只把基础层的 `inventorySlotCount` 从 27 改为 36。将最后一条命令的 `--component` 参数及其值替换成 `--server-config "$WORK/travelersbackpack-server.toml" --refresh-import passive --survival`。文件只复制到临时服，客户端必须从协议收到配置。两次扩容都检查最后一个储物格。

`--refresh-import` 从同一包的原有压缩成员重建旧格式，先走启动器使用的升级校验，再用更新后的包进服。`--old-import` 始终保留旧格式，只适用于无需协议声明和运行时的资源模组。两者不同时使用。

测试程序先列出目标用例，再启动临时服。服务端确认创造取物数量后发一根木棍，开启 `--survival` 时先切换生存模式。在生存模式下，`--place` 通过玩家的蹲下与使用按键放置背包。服务端检查目标方块已出现且玩家已消耗背包，才另发一份给重连和穿戴测试使用。

`--menu` 复用已发的木棍或另发指定物品。玩家放入、取回并重开界面后，服务端通过零数量 `clear` 查询背包，只有恰好一件才发回执。最后向客户端注入一次比当前窗口少一格的内容更新，验证它关闭窗口且玩家物品不变。组合用例接着用手中的另一份背包装入同一根木棍，检查穿戴、B 键、再重连、取回和卸下。

独立样例使用 JDK 编译另一套菜单工厂。它在两次打开时返回不同槽数，并交错插入逆序的玩家物品栏。将 `CLIENT_JAR` 设为 26.3 的原始客户端 JAR。

```bash
python3 tools/fabric/dynamic_menu.py --server "$SERVER" --assets "$ASSETS" \
  --client "$CLIENT" --client-jar "$CLIENT_JAR" --work "$WORK/runs" --accept-eula
```

### 同一份 JAR 的两种注册顺序

使用完成过一次初始化、带 Fabric API 的独立 26.3 服务端目录和 JDK 26。目录需有 `versions/26.3/server-26.3.jar`、`libraries/` 及一份 `mods/fabric-api-*.jar`。脚本临时编译本仓库的 `fixtures/PlainCargo.java`，生成物品、方块和数据组件测试包。两次启动只改变注册顺序，使用同一份 JAR 和两个新世界，不复制原目录里的其他模组或存档。

```bash
python3 tools/fabric/registry_order.py --server "$SERVER" --assets "$ASSETS" \
  --client "$CLIENT" --work "$WORK/runs" --accept-eula
```

脚本核对票据、箱子和里程组件在两次连接中获得的 ID 均不同，并比对服务端与客户端报告的组件 ID。每轮核对创造取物、服务器发物和重连后的背包。服务器另放置 2 个单状态方块、24 个方向 × 等级 × 开关组合（关闭时的 12 种状态共用 4 条规则）和 4 个多部件组合，客户端逐一核对实时更新与重连后的区块属性及模型。


### 分页与护甲实测

bash .local/fabric-sync-lab/run armor-b dynamic 会在本地临时服中检查三类来源的标签是否共用第 2 页，四组 Advanced Netherite 护甲是否能解析、穿戴、重连、卸下并重新穿戴。服务端用 execute if items entity 核对四个装备槽。component 和 old 模式继续覆盖组件编码与旧导入包。
