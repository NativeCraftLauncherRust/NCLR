# Horizon 26.4.1 移植进度

本分支默认构建使用 10b09609 和 26.4.1。保留 Fabric 26.3 和 1.21.1 的协议选择。真机回归完成前，请使用存档副本。

| 项目 | 原版 | 目标 |
| --- | --- | --- |
| Horizon | 2da1c007 | 10b09609 |
| Minecraft | 26.3 | 26.4.1 |
| 协议 | 777 | 779 |
| DataVersion | 5023 | 5141 |
| 资源 schema | 7 | 7 |
| 准备器输出版本 | 4 | 6 |

## 复现三方合并

使用 Python 3.11 以上版本和 Git，在 NCLR 根目录执行。目标目录必须尚不存在。脚本校验两版源码的 SHA-256，不执行下载的脚本。

```sh
curl -fL https://codeload.github.com/horizon-rust/horizon/tar.gz/10b0960909d236186e68ff31d83268c9d09231e5 -o ../horizon-10b09609.tar.gz
python3 scripts/stage-horizon-26.4.1.py ../horizon-10b09609.tar.gz ../horizon-integration
git -C ../horizon-integration diff --name-only --diff-filter=U
```

脚本按 legacy-overlays.txt 的顺序重放 103 个旧补丁，再应用 resolved.patch。复现结果为 0 个未解决文件。手柄光标和性能面板分别迁移到 horizon-controllers 和 horizon-client-perf。三方合并目录只供移植，未复制 port、资源或执行品牌替换。

## 构建和验证

在空目录中准备引擎。准备脚本解压 vendor 中的 10b09609 分卷并应用 nclr-engine-10b09609.patch。

```sh
export HORIZON_DIR="$PWD/../horizon-26.4.1"
bash scripts/prepare-horizon.sh
python3 scripts/check-ios-features.py
python3 scripts/check-media-abi.py "$HORIZON_DIR"
cd "$HORIZON_DIR"
cargo test -p hzr-export --lib
cargo build -p horizon-ios --target aarch64-apple-ios --release
```

### 本轮验证

- 从空目录运行新的 prepare-horizon.sh，再对同一份已应用补丁的源码运行 cargo check -p horizon-ios，Windows GNU 宿主通过。
- 同一份源码运行 cargo build -p horizon-ios，Windows GNU 调试静态库构建通过。宿主构建覆盖 Rust 类型、链接和补丁一致性，不能替代设备测试。
- python3 scripts/check-ios-features.py 通过，保留 4 个 WASM std 候选。
- python3 scripts/check-media-abi.py 通过，固定导入前缀为 2339 个导入与 1127 个回调。
- cargo test -p hzr-export --lib 通过 2 个测试，检查 26.4.1 版本与 DataVersion 5141 的组合及元数据导出。
- python3 scripts/check-abi-diff.py 尚未通过，报告 1148 项变化，其中 1048 项为新增，97 项未声明的破坏性变化涉及上游 26.4.1 的公开 trait、事件布局及 wire revision。当前保留 NCLR 的冻结编号、旧库表和 LegacyCodec，但未把该报告声称为全部旧模组均已兼容。

### 仍需设备验证

iOS 目标需要 Apple SDK。本机缺少 TargetConditionals.h，无法链接 macOS 交叉依赖。升级分支的推送触发了现有 Xcode 工作流，但运行未分配 runner 即被取消，未产生构建日志。发布前需在 Apple 环境验证 UIKit、Metal、触控、设备端资源准备、旧 ABI 1 模组、Fabric 26.3 和 1.21.1、存档副本、联机登录与动态纹理。
