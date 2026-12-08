<p align="center">
  <img src="assets/readme/icon.webp" width="128" alt="NCLR 图标">
</p>

<h1 align="center">NCLR</h1>

<p align="center">Native Craft Launcher · Rust</p>

<p align="center">
  <a href="https://nclauncher.top">官网</a> ·
  <a href="https://nclauncher.top/download/">下载</a> ·
  <a href="https://github.com/NativeCraftLauncherRust/NCLR/releases">Releases</a> ·
  <a href="https://github.com/NativeCraftLauncherRust/NCLR/issues">Issues</a>
</p>

在 iPhone 和 iPad 上运行 Minecraft: Java Edition 的开源启动器。游戏由 Horizon 的 Rust 客户端运行，通过 wgpu 调用 Metal 渲染；游戏资源在设备上准备，无需在电脑上预先生成。

![NCLR 游戏截图](assets/readme/gameplay.webp)

## 功能

- iOS / iPadOS 15.0 及以上，arm64，横屏
- Metal 渲染，跟随屏幕刷新率（60 / 120 Hz）
- Microsoft 正版、第三方 Yggdrasil 与离线账号
- 版本、模组、光影和资源包管理，内置模组社区与下载中心
- 可编辑的触控布局：按键位置、尺寸、透明度、组合键和四种场景
- 摇杆或十字键、准心或触摸模式，附 TouchController 触控模组
- 外接键盘、鼠标，陀螺仪视角与灵敏度调节
- 资源在设备上下载与校验，支持 BMCLAPI 国内源
- 局域网和服务器联机
- 深色、浅色与跟随系统主题

## 安装

从 [Releases](https://github.com/NativeCraftLauncherRust/NCLR/releases) 或[官网下载页](https://nclauncher.top/download/)获取 IPA。

发行包是未签名构建，需要用你自己的 Apple 开发者证书或侧载工具签名后安装。安装包只包含 NCLR 项目代码，首次启动时应用会从 Mojang 官方清单下载并校验游戏文件，也可以在同一设置页改用 BMCLAPI 源。准备资源的过程需要保持应用在前台。

在线登录和联机需要有效的 Microsoft 账号与 Minecraft: Java Edition 访问资格。

## 实现

NCLR 使用 Horizon 作为游戏引擎，负责启动器界面、iOS 平台集成、输入和资源准备。Horizon 提供 Java 版客户端逻辑、世界与渲染；NCLR 固定上游修订版，编译为 arm64 静态库，通过 C ABI 和 UIKit 生命周期接到同一个进程。

游戏文件由设备直接下载，导出与组装链路见下一节。仓库和发行包都不包含 Minecraft 专有资源。

## 作者移植的 Rust 资源导出与设备端组装链

NCLR 包含作者移植并整合的 Rust 资源导出与设备端组装链路。这条链路让 iPhone 使用玩家自己下载的 `client.jar` 在设备上生成 Horizon 所需的数据表，不再依赖预先生成的 `ship.hzr3`，也不需要在电脑上运行资源准备工具。

资源准备流程如下。

1. 从 Mojang 官方版本清单获取当前版本的 `client.jar` 与资源索引
2. `hzr-export` 在设备上读取 JAR 字节码和 Minecraft 数据文件
3. 生成方块、物品、命令、碰撞、生物、渲染、结构、创造模式等 38 组数据表
4. `hzr-device` 将数据表组装为本地资源目录
5. 生成 `horizon-resources.json` 和准备完成标记
6. 所有原始文件与生成结果只保存在当前设备

## 从源码构建

需要 macOS、Xcode 和 Rust 工具链。完整步骤见 [docs/project-notes.md](docs/project-notes.md) 的「从源码构建」。

```bash
rustup target add aarch64-apple-ios wasm32-unknown-unknown
HORIZON_DIR="$PWD/.local/horizon" bash scripts/prepare-horizon.sh
HORIZON_DIR="$PWD/.local/horizon" PROFILE=fast bash scripts/build-launcher.sh
```

产物位于 `dist/`，构建脚本会同时写出带提交号和工作区状态的 manifest。

## 说明

NCLR 与 Mojang、Microsoft 没有隶属或授权关系。仓库不附带游戏 JAR、资源索引、纹理、音效等官方内容，也不提供游戏资源镜像。完整的版权说明、资源分发原则、构建细节和 TouchController 移植说明在 [docs/project-notes.md](docs/project-notes.md)。

项目以 [LGPL-3.0](LICENSE) 发布，第三方组件沿用各自的许可证。

## 开发者

**ZRXMAXLNX & 可心**

感谢 Horizon、Starling、winit、TouchController 及所有贡献者。
