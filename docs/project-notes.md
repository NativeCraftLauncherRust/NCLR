# NCLR 工程与版权说明

本文保留 README 首页移出的完整工程说明、资源分发原则和版权注意事项。项目概况、功能与安装步骤见仓库根目录的 [README](../README.md)。

## 关于 Horizon

Horizon 是使用 Rust 与 wgpu 构建 Minecraft: Java Edition 客户端实现的开源项目。Horizon 及其贡献者完成了游戏引擎架构、世界渲染、游戏逻辑、资源格式、网络协议以及大量底层功能。

NCLR 建立在 Horizon 的工作之上。NCLR 作者负责启动器、iOS 平台适配、触控与键盘映射、资源导出链整合、设备端资源组装以及 NCLR 自身的界面和工程改动。

谨向 Horizon 项目及所有贡献者致以诚挚敬意。第三方组件继续适用各自的许可证与版权声明。

## 版权与资源分发原则

> **仓库、CI 构建目录和发布的 IPA 不包含任何 Mojang 或 Microsoft 的 Minecraft 专有游戏资源，也不提供游戏资源镜像。**
>
> **No Mojang or Microsoft proprietary Minecraft assets are bundled or redistributed by this repository or its CI artifacts.**

NCLR 与 Mojang Studios、Microsoft 及其关联公司没有隶属、授权或背书关系。Minecraft 名称、游戏内容、商标及相关权利归各自权利人所有。

本仓库只维护项目自行编写的启动器代码、iOS 适配代码、构建脚本、测试和文档，不分发 Minecraft 客户端 JAR、服务端 JAR、资源索引、纹理、音效、音乐、语言文件、字体、官方库、Realms 或 Xbox 相关二进制，也不附带由官方文件生成的 `ship.hzr3` 等数据束。

仓库通过以下方式避免提交或打包官方游戏资源。

- `.gitignore` 排除 `*.jar`、`.local/`、`horizon-client/`、`assets/objects/` 与 `*.ipa`
- CI 构建使用空的 `SHIP_BUNDLE` 与 `RESOURCE_DIR`
- 发布 IPA 不包含 `horizon-client/26.3` 资源树
- 发布 IPA 不包含 `ship.hzr3`
- Pull Request、Issue 附件和构建缓存不得包含 Mojang 专有资源

## 游戏文件如何获得

玩家启动游戏时，NCLR 以 Mojang 官方版本清单和校验值为准，文件默认使用 BMCLAPI 国内源和 64 路并发下载。可在「设置 → 资源下载」切换为官方源或调整并发数，已经保存过的选择继续生效。国内源文件缺失、超时或校验失败时自动使用官方源。设备直接下载并校验文件，已验证的文件留在本地供下次继续使用。首次准备资源时请将 NCLR 留在前台。

本项目不运营 Minecraft 文件镜像、网盘、种子、代理下载池或资源分发 API，不向其他人转售、转存或分享下载得到的游戏内容。

在线登录、正版验证与 Minecraft 服务访问由 Microsoft 和 Mojang 的官方服务处理。NCLR 不绕过账号验证、所有权检查、付费流程或数字版权管理。用户需要自行确保自己拥有使用相关游戏内容与在线服务所需的合法资格，并遵守 Minecraft 最终用户许可协议、Microsoft 服务条款及适用法律。

## 作者移植的 Rust 资源导出与设备端组装链

NCLR 包含作者移植并整合的 Rust 资源导出与设备端组装链路。这条链路让 iPhone 使用玩家自己下载的 `client.jar` 在设备上生成 Horizon 所需的数据表，不再依赖预先生成的 `ship.hzr3`，也不需要在电脑上运行资源准备工具。

资源准备流程如下。

1. 从 Mojang 官方版本清单获取当前版本的 `client.jar` 与资源索引
2. `hzr-export` 在设备上读取 JAR 字节码和 Minecraft 数据文件
3. 生成方块、物品、命令、碰撞、生物、渲染、结构、创造模式等 38 组数据表
4. `hzr-device` 将数据表组装为本地资源目录
5. 生成 `horizon-resources.json` 和准备完成标记
6. 所有原始文件与生成结果只保存在当前设备

当前 Rust 导出链已经覆盖以下内容。

- 38/38 组 Horizon 数据表
- 1,286/1,286 个方块的 27 个 gameplay 字段
- 35,723 行方块状态行为
- 14/14 个创造模式物品分类
- 1,658/1,658 个物品的语义一致性
- 碰撞、遮挡、支撑形状、结构方块、粒子、声音、命令注册表与生物数据

工程上，`hzr-export` 已拆分为一个 Rust 库和 10 个分组命令，解决大型表在单次 `rustc` 编译时可能出现的内存耗尽，同时让设备端只链接实际需要的导出库。设备端构建不再需要提交 `ship.hzr3`，也不需要把旧版资源准备流程生成的中间数据放入 IPA。

这条资源导出链是 NCLR 无 Mojang 资源分发的技术基础。仓库保留转换和组装代码，官方 JAR、资源文件和生成后的数据表都留在用户设备上，不进入 Git 历史、CI artifact 或公开发布包。

## TouchController 触控模组

`mods/touch-controller/` 是 [TouchController](https://github.com/TouchController/TouchController) 核心触控操作的 `.hmod` 移植（LGPL-3.0-or-later）。模组 API 原本没有触摸钩子，因此这次移植同时给引擎加了一个 `touch_input` 钩子，把每根手指的 id、阶段和坐标交给模组，并允许模组认领自己的控件；内建触控层只在没被认领的手指上工作。

```bash
HORIZON_DIR="$PWD/.local/horizon" bash scripts/prepare-horizon.sh   # 引擎补丁（含 touch_input）
bash mods/touch-controller/build.sh                                 # 产出 touch_controller.hmod
```

细节、配置项与已知限制见 [docs/touch-controller.md](touch-controller.md)。

## WASM 模组内存

Horizon 运行时为每个 wasm 依赖组分配一块共享线性内存。此前该内存类型不设上限（`maximum = None`），wasmtime 会按 wasm32 的整个 4 GiB 地址空间预留，在 iOS/LiveContainer 上挤占进程余量，导致加载任何 wasm 模组后闪退或卡死（[Issue #4](https://github.com/NativeCraftLauncherRust/NCLR/issues/4)）。

现在引擎把 `horizon-mods.txt` 中的 `wasm.memory_cap_mib` 作为该内存的硬上限：

- 默认 1024 MB。启动器「设置 → WASM 模组内存」可在 256–4096 MB 之间按 256 MB 调节，写入同一文件的 `wasm.memory_cap_mib` 行。
- 模组在 `horizon-mod.toml` 中声明的 `wasm_memory_mib` 超过上限时按上限加载，不再整组拒绝；运行期越界由 `memory.grow` 返回 -1，交给模组处理。
- 调低可缓解 iOS 内存压力；调高只放宽上限，不会预占内存。修改在下次启动游戏时生效。

## 从源码构建

构建环境需要 macOS、Xcode、Rust 1.100 工具链以及 iOS 编译目标。

```bash
rustup target add aarch64-apple-ios wasm32-unknown-unknown
HORIZON_DIR="$PWD/.local/horizon" bash scripts/prepare-horizon.sh
```

生成新版启动器时，请使用完整引擎构建脚本。它固定使用 `ios/main_l1.m`，包含游戏大厅、版本库和主题设置。

```bash
RESOURCE_DIR="" \
SHIP_BUNDLE="" \
bash ios/build.sh
```

发布前使用统一构建脚本。它会先检查新版入口的关键实现，再构建并验证 IPA 内的符号，最后写出带提交号、工作区改动和 SHA-256 的清单文件。

```bash
HORIZON_DIR="$PWD/.local/horizon" PROFILE=release bash scripts/build-launcher.sh
```

产物位于 `dist/`，同时生成同名的 `.manifest.json`。源码检查可以单独运行 `bash scripts/check-launcher-source.sh`，已有 IPA 可以运行 `bash scripts/verify-launcher-ipa.sh dist/<文件名>.ipa` 复核。

仓库管理约定：功能改动从 `main` 拉出短生命周期分支，用 Pull Request 或至少一次明确的独立提交合入。每次合并后重新构建并验证产物。新的 UI、下载器或模组工作先放在独立分支，完成构建与产物检查后合入。CI 和本地发布都使用 `ios/main_l1.m`；旧入口脚本只在明确测试旧启动器时使用。

`ios/build-launcher.sh` 用于独立的旧版启动器入口 `ios/main_launcher_only.m`。完整引擎构建需要先构建 `horizon-ios` 静态库。两个脚本都会在构建输出中打印实际使用的入口文件。

如需自行准备测试资源，请将文件保存在本机被忽略的目录中，并确认你的使用行为符合相关协议。这类文件不应提交到仓库，也不应上传到 CI、Issue 或 Pull Request。

## 开发与贡献

提交代码前请确认改动只涉及项目源码、脚本、测试和文档。以下内容不接收。

- Minecraft 客户端或服务端 JAR
- 官方资源索引与 Objects
- 官方纹理、音效、音乐、语言文件和字体
- `ship.hzr3` 或其他由官方文件生成的数据束
- Mojang、Microsoft 或第三方账户令牌
- 用于绕过登录、所有权验证或付费流程的代码

涉及第三方模组、光影、资源包或库时，请同时遵守对应项目的许可证。

## iOS 启动诊断

`Documents/nclr-startup.log` 的 `launch probe:` 行记录引擎启动期间的内存、可用余量和
主线程心跳，`Documents/engine.log` 的 `Horizon: startup:` / `winit: iOS` 行记录启动
阶段；如何读这些日志、遇到静默退出还需要哪份 `.ips`，见
[iOS 启动诊断](ios-launch-diagnostics.md)。

## 许可证

NCLR 使用 GNU Lesser General Public License v3.0。仓库中的第三方组件继续适用各自的许可证与版权声明。

Minecraft、Mojang 与 Xbox 是各自权利人的商标或注册商标。NCLR 项目不声称拥有这些名称、商标或游戏内容的任何权利。

## 致谢

- Horizon 项目及全体贡献者
- Starling 项目及贡献者
- winit 与 Rust 社区
- TouchController 项目及贡献者
- NCLR 项目作者 **ZRXMAXLNX** 与 **可心**

## 权利人联系

如果权利人认为仓库中的某个文件侵犯其权利，请通过仓库维护者公布的 GitHub 联系方式提交具体文件路径、权利说明和处理请求。维护者会检查相关内容，并及时删除、替换或停止分发有争议的材料。

请勿在 Issue、Pull Request 或讨论区上传游戏 JAR、资源包、官方资源索引或其他专有文件。

以上内容为项目的资源管理与发布原则，不构成法律意见。
