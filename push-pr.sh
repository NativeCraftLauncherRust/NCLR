#!/bin/bash
# 把 pr/mod-api-gaps 分支 push 到你的 fork
# 前置条件：你已在浏览器 fork 过 NativeCraftLauncherRust/NCLR
# 用法: bash push-pr.sh 你的GitHub用户名
set -euo pipefail

USER="${1:-}"
if [ -z "$USER" ]; then
    echo "用法: bash push-pr.sh <你的GitHub用户名>"
    exit 1
fi

FORK="https://github.com/$USER/NCLR.git"
BRANCH="pr/mod-api-gaps"

echo "=== 1. 配置 remote ==="
if git remote get-url myfork > /dev/null 2>&1; then
    git remote set-url myfork "$FORK"
    echo "更新 myfork -> $FORK"
else
    git remote add myfork "$FORK"
    echo "添加 myfork -> $FORK"
fi

echo "=== 2. Push ==="
echo "分支: $BRANCH"
echo "弹窗里: 用户名=你的GitHub用户名, 密码=Personal Access Token (不是登录密码)"
git push -u myfork "$BRANCH"

echo "=== 3. 创建 PR ==="
echo "打开: https://github.com/NativeCraftLauncherRust/NCLR/compare/feat/nclrf-api-ios...$USER:$BRANCH"
