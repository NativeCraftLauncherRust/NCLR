# Horizon 26.4.1 移植进度

本分支处于移植阶段。默认构建仍使用 2da1c007 和 26.3。暂时不要将未完成的引擎用于正式存档。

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

脚本按 prepare-horizon.sh 的顺序重放 100 个补丁。base 仅包含补丁输入，nclr 表示叠加完成的旧引擎，upstream 包含新版常规文件，integration 保留三方合并索引。此目录只供移植，未复制 port、资源或执行品牌替换。存在待处理冲突时脚本返回 2。

首次合并有 200 个冲突文件。已将 28 个文件的处理结果记录在 patches/horizon-10b09609。重新执行得到 172 个未解决文件，包括上游删除的 pad_cursor.rs 与 perf_overlay.rs。保留这些文件，先查找相应的新模块再迁移功能。resolved.txt 中包含两个由上游 Apple 平台条件编译覆盖需求的文件，故与上游无差异。

## 验证与后续工作

- hzr-export 与 hzr-device 从客户端 version.json 读取并校验版本组合。已运行清单单测、模拟 JAR 导出和 hzr-device 的 cargo check。这只验证清单。旧资源转换表和准备器输出仍需适配。
- 触控输入位掩码扩大至 16 位。使用简化键值和动作类型隔离运行 held.rs 的 4 个测试，全部通过。需在完整引擎中复测手柄、触摸、输入法和物理键盘。
- 下一步处理客户端、渲染、网络协议、存档和模组接口。保留冻结的导入和导出编号、旧 ABI 投影、Fabric 旧实例和局域网登录策略。检查上游 wgpu 31 与 NCLR Metal 路径。
- 完成冲突处理后，按上游基线重新导出引擎补丁，接入 port、winit、资源和 ABI 检查。更新启动器版本、缓存隔离和资源准备。校验旧存档副本、iOS 构建和真机，再考虑切换默认引擎。
