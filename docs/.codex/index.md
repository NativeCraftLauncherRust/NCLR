# NCLR 项目上下文

Last reviewed 2026-12-08

- [features.md](features.md) 记录 SwiftUI 侧边栏、原生资源下载中心、页面转场、动效开关与触控控制器。
- [memory.md](memory.md) 记录实现稳定性、后台下载恢复和构建约束。

## 构建入口

- 新版完整界面使用 `ios/main_l1.m`，由 `scripts/build-launcher.sh` 或 `ios/build.sh` 构建。
- 侧边栏使用 `ios/NCLRSidebar.swift`，通过 `ios/NCLRSidebar.h` 接入根控制器。游戏大厅、版本、模组、光影、资源包、设置及触控主页由 `ios/NCLRLauncherPageContent.swift` 构建。混合编译和运行库打包由 `scripts/ios-swift-support.sh` 处理。
- 独立旧版启动器使用 `ios/main_launcher_only.m`，由 `ios/build-launcher.sh` 构建。
- 发布前运行 `scripts/check-launcher-source.sh`，产物生成后运行 `scripts/verify-launcher-ipa.sh`。
- `scripts/prepare-horizon.sh` 在基础 iOS 补丁之上按依赖顺序应用触控补丁，包含 touchpad 疾跑触发模式、菜单 Esc 双态图与视角灵敏度。触控专项测试使用 `cargo test -p horizon-client-render --lib touch:: --profile fast -- --skip touch::draw::tests`。
- 社区模组客户端位于 `port/hzr-community`，由 `scripts/prepare-horizon.sh` 复制进干净 Horizon 树；新增或调整源码 overlay 时同步检查 prepare 顺序及逆序验证清单。
- 打包使用应用了当前触控补丁的 `libhorizon_ios.a`，让游戏端读取启动器写入的布局。

## WASM 标准库

- [标准库清单与构建检查](../../ios/wasm-std/README.md) 说明兼容成员来源、最终 IPA 检查与回归入口。

- 已编译同一引擎的设备库与宿主验证器时，可用 `NCLR_USE_PREBUILT_WASM_VERIFIER=1` 运行离线打包。验证器来自同一 `CARGO_TARGET_DIR`，日志记录其 SHA-256，打包仍执行最终 IPA 的 Pulley、API 和初始化检查。
