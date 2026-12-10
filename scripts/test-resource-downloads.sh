#!/bin/bash
# Exercise the production URLSession downloader against controlled responses on macOS.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="$(mktemp -d "${TMPDIR:-/tmp}/nclr-download-test.XXXXXX")"
trap 'rm -rf "$OUT"' EXIT
xcrun --sdk macosx clang -fobjc-arc -Wall -Wextra -Wno-deprecated-declarations \
    -framework Foundation -I "$ROOT/ios" "$ROOT/ios/NCLRResourceDownloader.m" \
    "$ROOT/ios/NCLRJavaDependencies.m" \
    "$ROOT/fixtures/resource-downloads/test.m" -o "$OUT/test"
python3 - "$OUT" <<'PY'
import subprocess, sys
out = sys.argv[1]
subprocess.run([out + "/test", out], check=True, timeout=40)
PY
