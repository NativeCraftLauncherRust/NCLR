#!/bin/bash
# Compile the Icon Composer source for iPhone and iPad, including the
# deployment-target-compatible renditions produced by actool.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
APP="$1"
OUT="$2"
ICON_DIR="$3"
ICON_SOURCE="$ROOT/ios/NCLRG.icon"
PARTIAL="$OUT/NCLRG-partial.plist"
SDK_NAME="${SDK_NAME:-iphoneos}"
IPHONEOS_DEPLOYMENT_TARGET="${IPHONEOS_DEPLOYMENT_TARGET:-15.0}"

XCODE_VERSION="$(xcodebuild -version)"
if [[ "${NCLR_DUAL_BUILD:-0}" == 1 || "${NCLR_SINGLE_CORE:-0}" == 1 ]]; then
    echo "$XCODE_VERSION" | grep -E '^Xcode (26|27)(\.|$)'
else
    echo "$XCODE_VERSION" | grep -E '^Xcode 27(\.|$)'
fi
test -f "$ICON_SOURCE/icon.json"
test -d "$ICON_SOURCE/Assets"

# Keep the independent in-app brand image; do not copy the old app-icon
# PNGs over the new renditions. The legacy source assets remain in git.
if [ -f "$ICON_DIR/BrandIcon.png" ]; then
    cp "$ICON_DIR/BrandIcon.png" "$APP/"
else
    cp "$ROOT/ios/icons/BrandIcon.png" "$APP/"
fi

cp "$ROOT/ios/icons/BrandIconDark.png" "$ROOT/ios/NCLRMint.wav" "$APP/"

# Xcode 26 cannot decode the refractivity feature of the Xcode 27 icon.
if [[ "${NCLR_SINGLE_CORE:-0}" == 1 ]] && [[ "$XCODE_VERSION" == "Xcode 26"* ]]; then
    ICON_SOURCE="$OUT/Launcher.xcassets"
    SET="$ICON_SOURCE/NCLRG.appiconset"
    mkdir -p "$SET"
    cp "$ROOT/ios/icons/AppIcon1024x1024.png" "$SET/Icon.png"
    echo '{"info":{"author":"xcode","version":1}}' > "$ICON_SOURCE/Contents.json"
    echo '{"images":[{"filename":"Icon.png","idiom":"universal","platform":"ios","size":"1024x1024"}],"info":{"author":"xcode","version":1}}' > "$SET/Contents.json"
fi

xcrun --sdk "$SDK_NAME" actool "$ICON_SOURCE" \
    --compile "$APP" \
    --platform "$SDK_NAME" \
    --minimum-deployment-target "$IPHONEOS_DEPLOYMENT_TARGET" \
    --target-device iphone \
    --target-device ipad \
    --app-icon NCLRG \
    --output-partial-info-plist "$PARTIAL" \
    --output-format human-readable-text --warnings --errors

test -s "$APP/Assets.car"
test -s "$PARTIAL"

# Replace stale PNG icon declarations rather than merging arrays or
# dictionaries with conflicting names. Keep all non-icon app metadata.
python3 - "$APP/Info.plist" "$PARTIAL" <<'PY'
import plistlib
import sys
from pathlib import Path

info_path, partial_path = map(Path, sys.argv[1:])
info = plistlib.loads(info_path.read_bytes())
partial = plistlib.loads(partial_path.read_bytes())
primary = partial.get("CFBundleIcons", {}).get("CFBundlePrimaryIcon", {})
if primary.get("CFBundleIconName", partial.get("CFBundleIconName")) != "NCLRG":
    raise SystemExit(f"actool did not register NCLRG as the primary icon: {partial}")
for key in ("CFBundleIconFile", "CFBundleIconFiles", "CFBundleIconName",
            "CFBundleIcons", "CFBundleIcons~ipad"):
    info.pop(key, None)
info.update(partial)
info_path.write_bytes(plistlib.dumps(info, sort_keys=False))
PY
plutil -lint "$APP/Info.plist"
echo "Compiled native NCLRG icon: $APP/Assets.car"
