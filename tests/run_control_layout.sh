#!/bin/bash
# Host (macOS) regression test for the declarative control layout and importers.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="${1:-/tmp/test_control_layout}"
clang -fobjc-arc -O1 -Wall -Wextra -Wno-unused-parameter \
    -framework Foundation -framework CoreGraphics \
    "$ROOT/tests/test_control_layout.m" "$ROOT/ios/NCLRControlLayout.m" \
    "$ROOT/ios/NCLRKeyMouseSynth.m" -I"$ROOT/ios" -o "$OUT"
"$OUT"
