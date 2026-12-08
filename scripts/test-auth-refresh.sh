#!/bin/bash
# Exercise the production authentication exchange against controlled macOS responses.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="$(mktemp -d "${TMPDIR:-/tmp}/nclr-auth-test.XXXXXX")"
trap 'rm -rf "$OUT"' EXIT
xcrun --sdk macosx clang -fobjc-arc -Wall -Wextra \
    -framework Foundation -I "$ROOT/ios" "$ROOT/ios/NCLRAuthSession.m" \
    "$ROOT/fixtures/auth-refresh/test.m" -o "$OUT/test"
python3 - "$OUT/test" <<'PY'
import subprocess, sys
subprocess.run([sys.argv[1]], check=True, timeout=60)
PY
