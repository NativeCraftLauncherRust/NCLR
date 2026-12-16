#!/bin/bash
# Build and run the standalone UIKit preview of the native key/mouse synth.
# Usage: tools/keymouse-synth-preview/build-preview.sh [screenshot-path]
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/tools/keymouse-synth-preview/build"
APP="$OUT/KeyMouseSynthPreview.app"
SDK="$(xcrun --sdk iphonesimulator --show-sdk-path)"
TARGET="arm64-apple-ios15.0-simulator"
BUNDLE_ID="org.nclr.keymouse-synth-preview"
SHOT="${1:-$OUT/screenshot.png}"
UDID="${NCLR_SIM_UDID:-booted}"

mkdir -p "$APP"
rm -f "$APP/KeyMouseSynthPreview"

xcrun --sdk iphonesimulator clang \
    -target "$TARGET" -isysroot "$SDK" \
    -fobjc-arc -O2 -Wall -Wextra -Wno-unused-parameter \
    -I "$ROOT/ios" \
    "$ROOT/tools/keymouse-synth-preview/main.m" \
    "$ROOT/ios/NCLRKeyMouseSynth.m" \
    "$ROOT/ios/NCLRKeyMouseSynthView.m" \
    -framework UIKit -framework Foundation -framework CoreGraphics -framework QuartzCore \
    -o "$APP/KeyMouseSynthPreview"

cp "$ROOT/tools/keymouse-synth-preview/Info.plist" "$APP/Info.plist"
codesign --force --sign - --timestamp=none "$APP" >/dev/null

# The simulator must already be booted (the harness picks the booted iPad).
xcrun simctl bootstatus "$UDID" -b >/dev/null 2>&1 || true
xcrun simctl terminate "$UDID" "$BUNDLE_ID" >/dev/null 2>&1 || true
xcrun simctl install "$UDID" "$APP"
xcrun simctl launch "$UDID" "$BUNDLE_ID"

# Give the first-run window and the scripted gesture time to settle.
sleep 2.2
xcrun simctl io "$UDID" screenshot "$SHOT"
printf 'screenshot: %s\n' "$SHOT"
printf 'app bundle: %s\n' "$APP"
