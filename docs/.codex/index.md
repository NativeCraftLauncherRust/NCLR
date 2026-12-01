# NCLR 项目上下文

Last reviewed 2026-12-02

- [features.md](features.md) 记录 SwiftUI 侧边栏、页面转场、动效开关与触控控制器。
- [memory.md](memory.md) 记录本次实现的稳定性和构建约束。

## 构建入口

- 新版完整界面使用 `ios/main_l1.m`，由 `scripts/build-launcher.sh` 或 `ios/build.sh` 构建。
- 侧边栏使用 `ios/NCLRSidebar.swift`，通过 `ios/NCLRSidebar.h` 接入根控制器。混合编译和运行库打包由 `scripts/ios-swift-support.sh` 处理。
- 独立旧版启动器使用 `ios/main_launcher_only.m`，由 `ios/build-launcher.sh` 构建。
- 发布前运行 `scripts/check-launcher-source.sh`，产物生成后运行 `scripts/verify-launcher-ipa.sh`。
- `scripts/prepare-horizon.sh` 在基础 iOS 补丁之上按依赖顺序应用触控补丁，包含 touchpad 疾跑触发模式、菜单 Esc 双态图与视角灵敏度。触控专项测试使用 `cargo test -p horizon-client-render --lib touch:: --profile fast -- --skip touch::draw::tests`。
- 打包使用应用了当前触控补丁的 `libhorizon_ios.a`，让游戏端读取启动器写入的布局。

## 模组社区

- [客户端接入](../mod-community-client.md) 记录真实包格式、信任根配置、启动器入口和验证命令。

## WASM 标准库

- [标准库清单与构建检查](../../ios/wasm-std/README.md) 说明兼容成员来源、最终 IPA 检查与回归入口。
