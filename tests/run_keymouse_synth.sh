#!/bin/bash
# Host (macOS) regression test for the UIKit-free key/mouse synth core.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="${1:-/tmp/test_keymouse_synth}"
clang -fobjc-arc -O1 -Wall -Wextra -Wno-unused-parameter \
    -framework Foundation -framework CoreGraphics \
    "$ROOT/tests/test_keymouse_synth.m" "$ROOT/ios/NCLRKeyMouseSynth.m" \
    -o "$OUT"
"$OUT"
