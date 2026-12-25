# Java Native Server 的 Fabric Mod Protocol v1

## 使用与排查

在 Java Native Server 中导入并启用模组和它的必需依赖，重新启动游戏后连接服务器。只含资源的早期转换包缺少协议声明，后来的握手版仍缺少运行时类文件。两种情况都需要用新版本重新导入同一份原始 JAR。启动器逐项比较原有成员的压缩内容，允许新增转换器生成的协议、组件、界面和受限运行时文件，并为旧包保留 .bak 备份。不同版本或资源发生改动的同名包仍按已有冲突流程处理。

服务器显示 `Local: Missing!` 时，先区分两个阶段。服务端在收到第一条 `minecraft:register` 后就可以决定是否向客户端发送模组协议请求。缺少请求通道会触发对整个客户端的兼容性提示。已收到请求时，NCLR 会检查本地协议版本、必需依赖和服务端版本，并在不匹配时列出具体原因。

## 实现范围

- 仅启用 Java Native Server 当前版本的配置阶段处理。每次配置独立协商。收到服务端对响应通道和注册表完成通道的声明时，客户端在同一条注册消息中声明相应接收通道，随后才回复 Ping。
- 从 `fabric.mod.json` 的 `custom.fabric:mod_protocol_v1` 读取字符串、对象或完整对象数组。默认标识保留原始模组 ID。依赖库可以没有协议声明。只返回双方都声明且满足客户端版本要求的协议，版本来自本地。严格请求不匹配时停止配置，非严格请求回传支持的版本和服务端缺失列表。
- 只从本次启用的导入包读取元数据。仅检查清单显式列出的嵌套 JAR，最多四层、128 个候选、累计 32 MiB。优先独立导入的版本，其次为内嵌的较新版本。依赖解析支持 `provides`、传递依赖、候选版本列表、范围与预发布版本。`depends` 和 `breaks` 影响声明资格，推荐项与软冲突只作提示。没有实现 Fabric Loader 的全局候选版本回溯求解。
- Minecraft 版本取当前协议的 `GAME_VERSION`。26.3 配置在没有显式导入时以 Java 25、Fabric Loader 0.20.1、Fabric API 0.170.0+26.3 为依赖检查基准。显式导入的版本优先，包括版本过低的情况。这些基准不产生协议，也不运行 JVM。
- 握手只读取元数据。协议声明通过后，客户端使用[受限运行时](java-fabric-runtime.md)执行本地已启用模组的部分入口、菜单和网络回调。远端能下发注册表、已声明配置及菜单参数。远端不能提供类文件。Mixin 和任意动态渲染仍未覆盖；Mixin 或运行时注入改变方块状态时，可用本地[运行时状态声明](fabric-state-declarations.md)描述变更（1.21.1 也可用完整导出状态表）。

## 复测

在仓库根目录设置 `HORIZON_DIR` 为新的临时目录并执行 `bash scripts/prepare-horizon.sh`。随后在准备树执行以下命令。

```sh
cargo test -p horizon-client-lib --lib -- fabric_items::
```

外部样本测试使用一个声明字符串协议的模组和它的必需库。设置 `NCLR_TEST_JARS` 为按此顺序排列的绝对路径列表，macOS 用冒号分隔，第一项依赖库应是单独导入主模组时首先缺少的依赖。设置 `HORIZON_TEST_RESOURCES` 为对应版本的完整基础资源目录，可以额外检查生成的资源根和真实客户端网络线程。该用例临时切换进程级 Java Native Server 开关，应单独运行。

```sh
cargo test -p horizon-client-lib --lib -- --ignored --exact \
  fabric_items::mod_protocol::tests::external_jar_dependency_roundtrip --nocapture
```

测试服务端通过内存管道发送登录、通道注册、Ping、模组版本请求、已知资源包与结束配置消息。该用例不执行样本 JAR，也不覆盖实际服务端的注册表内容或进入世界后的行为。
