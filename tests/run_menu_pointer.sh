#!/bin/bash
# Host (macOS) regression test for the UIKit-free menu pointer core.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="${1:-/tmp/test_menu_pointer}"
clang -fobjc-arc -O1 -Wall -Wextra -Wno-unused-parameter \
    -framework Foundation -framework CoreGraphics \
    "$ROOT/tests/test_menu_pointer.m" "$ROOT/ios/NCLRMenuPointerSynth.m" -I"$ROOT/ios" \
    -o "$OUT"
"$OUT"
