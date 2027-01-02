#!/bin/bash
# Verify a launcher IPA, its source entry, and the features built into it.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
IPA="${1:?usage: verify-launcher-ipa.sh path/to/app.ipa [source]}"
SOURCE="${2:-$ROOT/ios/main_l1.m}"

test -f "$IPA"
test -f "$SOURCE"
python3 "$ROOT/scripts/verify-wasm-ipa.py" "$IPA"
bash "$ROOT/scripts/check-launcher-source.sh" "$SOURCE"
source "$ROOT/scripts/ios-swift-support.sh"
nclr_configure_ios_toolchain
unzip -tq "$IPA"
if unzip -Z1 "$IPA" | grep -E '(^|/)(\.DS_Store$|\._[^/]*$|__MACOSX/)' >&2; then
    echo "unexpected macOS metadata in launcher archive" >&2
    exit 1
fi

UPLOAD="$(mktemp -d "${TMPDIR:-/tmp}/nclr-ipa-check.XXXXXX")"
trap 'rm -rf "$UPLOAD"' EXIT
unzip -q "$IPA" -d "$UPLOAD"

APP="$(find "$UPLOAD/Payload" -maxdepth 1 -name '*.app' -type d -print -quit)"
test -n "$APP"
codesign --verify --deep --strict "$APP"
if [ -f "$APP/embedded.mobileprovision" ]; then
    codesign -d --entitlements - --xml "$APP" > "$UPLOAD/signing-entitlements.plist"
    security cms -D -i "$APP/embedded.mobileprovision" > "$UPLOAD/signing-profile.plist"
    python3 - "$APP/Info.plist" "$UPLOAD/signing-entitlements.plist" "$UPLOAD/signing-profile.plist" <<'PY_SIGN'
import datetime
import plistlib
import sys
from pathlib import Path

info, signed, profile = [plistlib.loads(Path(path).read_bytes()) for path in sys.argv[1:]]
if profile["ExpirationDate"] <= datetime.datetime.now(datetime.timezone.utc).replace(tzinfo=None):
    raise SystemExit("The embedded provisioning profile expired")
allowed = profile["Entitlements"]
prefix, pattern = allowed["application-identifier"].split(".", 1)
bundle_id = info["CFBundleIdentifier"]
if pattern != bundle_id and not (pattern.endswith("*") and bundle_id.startswith(pattern[:-1])):
    raise SystemExit("The provisioning profile does not cover the signed bundle")
expected = {
    "application-identifier": prefix + "." + bundle_id,
    "com.apple.developer.team-identifier": allowed["com.apple.developer.team-identifier"],
}
if signed != expected:
    raise SystemExit("Unexpected launcher signing entitlements")
PY_SIGN
fi
if grep -q 'NCLRMenuCursor' "$SOURCE"; then
    cmp "$ROOT/assets/cursor/arrow.png" "$APP/NCLRMenuCursor.png"
    cmp "$ROOT/assets/cursor/dot.png" "$APP/NCLRMenuCursorDot.png"
fi
EXECUTABLE="$APP/$(/usr/libexec/PlistBuddy -c 'Print :CFBundleExecutable' "$APP/Info.plist")"
test -f "$EXECUTABLE"
xcrun lipo -verify_arch "$ARCH" "$EXECUTABLE"
xcrun otool -l "$EXECUTABLE" > "$UPLOAD/load-commands.txt"
xcrun otool -L "$EXECUTABLE" > "$UPLOAD/libraries.txt"
xcrun nm -m -U "$EXECUTABLE" > "$UPLOAD/symbols.txt"
LC_ALL=C strings -a "$EXECUTABLE" > "$UPLOAD/strings.txt"
if grep -Fq 'horizon_ios_convert_fabric_item' "$SOURCE"; then
    nclr_verify_fabric_binary "$UPLOAD/strings.txt" "$UPLOAD/symbols.txt"
fi
if grep -Fq 'NCLRSemanticReview' "$SOURCE"; then
    nclr_verify_conversion_widget "$APP" "$UPLOAD"
fi
if grep -Fq '#import "NCLRSkyIsland.h"' "$SOURCE"; then
    grep -Fq '_NCLRCreateSkyIsland' "$UPLOAD/symbols.txt"
    grep -Fq -- '-[NCLRHomeController renderLandscape:]' "$UPLOAD/symbols.txt"
    grep -Fq -- '-[NCLRPlayerStage updateSunlight]' "$UPLOAD/symbols.txt"
    test -s "$APP/BrandIcon.png"
    test -s "$APP/NCLRDefaultSteve.png"
fi

python3 - "$APP/Info.plist" "$UPLOAD/load-commands.txt" "$SDK_NAME" <<'PY'
import plistlib
import re
import sys
from pathlib import Path

with Path(sys.argv[1]).open("rb") as handle:
    info = plistlib.load(handle)
commands = Path(sys.argv[2]).read_text()
sdk = sys.argv[3]
platform = "2" if sdk == "iphoneos" else "7"
bundle_platform = "iPhoneOS" if sdk == "iphoneos" else "iPhoneSimulator"
if not re.search(r"^\s*platform\s+" + platform + r"\s*$", commands, re.MULTILINE):
    raise SystemExit(f"executable does not target {sdk}")
if info.get("CFBundleSupportedPlatforms") != [bundle_platform]:
    raise SystemExit("bundle platform does not match the executable")
minimum = re.search(r"^\s*minos\s+(\S+)", commands, re.MULTILINE)

def version(value):
    parts = tuple(map(int, value.split(".")))
    return parts + (0,) * (3 - len(parts))

if minimum is None or version(minimum[1]) != version(info["MinimumOSVersion"]):
    raise SystemExit("bundle and executable minimum OS versions differ")
PY

# Check the feature methods and Swift bridge among defined symbols, including
# Swift classes whose private external symbols become local during linking.
grep -Fq 'downloadSourceChanged:' "$UPLOAD/symbols.txt"
grep -Fq -- '-[NCLRResourceDownloader fetchResource:' "$UPLOAD/symbols.txt"
grep -Fq 'downloadConcurrencyChanged:' "$UPLOAD/symbols.txt"
if grep -Fq 'moreServerVersionsChanged:' "$SOURCE"; then
    grep -Fq 'moreServerVersionsChanged:' "$UPLOAD/symbols.txt"
    python3 "$ROOT/scripts/check-multiversion-engine.py" "$EXECUTABLE"
    cmp "$ROOT/tools/multiversion/MIT-minecraft-data.txt" "$APP/MIT-minecraft-data.txt"
fi
# The preference getter may be inlined in the release build.
if grep -Fq 'NCLRCreateInstancePack' "$SOURCE"; then
    nclr_verify_instance_pack "$UPLOAD/symbols.txt" "$UPLOAD/strings.txt" "$APP/Info.plist" "$EXECUTABLE"
fi
grep -Fq 'offline_access XboxLive.signin' "$UPLOAD/strings.txt"
grep -Fq ':microsoft-refresh' "$UPLOAD/strings.txt"
grep -Fq ':microsoft-access' "$UPLOAD/strings.txt"
grep -Fq 'NCLRAuthSessionChanged' "$UPLOAD/strings.txt"
python3 - "$EXECUTABLE" <<'PY_AUTH_STRING'
import sys
from pathlib import Path

binary = Path(sys.argv[1]).read_bytes()
message = '正在续期登录…'
if not any(message.encode(encoding) in binary for encoding in ('utf-8', 'utf-16-le')):
    raise SystemExit('missing account renewal status message in executable')
PY_AUTH_STRING
grep -Fxq 'NCLRResourceDownloadConcurrency' "$UPLOAD/strings.txt"
grep -Fxq 'NCLRResourceUseBMCLAPI' "$UPLOAD/strings.txt"
grep -Fxq 'bmclapi2.bangbang93.com' "$UPLOAD/strings.txt"

if grep -Fq 'horizon_ios_gamepad_state' "$SOURCE"; then
    for symbol in horizon_ios_gamepad_device horizon_ios_gamepad_state; do
        grep -Eq "[[:space:]]_$symbol$" "$UPLOAD/symbols.txt"
    done
    diff -qr "$ROOT/assets/controlify" "$APP/controlify"
    for asset in radial_selected key_pressed gesture_long_hold; do
        grep -Fq "horizon:gui/controlify/$asset" "$UPLOAD/strings.txt"
    done
    grep -Fq 'lookSensitivityY' "$UPLOAD/strings.txt"
fi

if nclr_uses_touchpad_layout "$SOURCE"; then
    grep -Fq 'NCLRTouchpadEditorController' "$UPLOAD/symbols.txt"
    cmp "$ROOT/assets/bedrock-touch/custom_button.png" "$APP/touchpad-assets/custom_button.png"
    if [ -f "$APP/touchpad-assets/native_so/keyboard.png" ]; then
        cmp "$ROOT/assets/bedrock-touch/native_so/keyboard.png" "$APP/touchpad-assets/native_so/keyboard.png"
        cmp "$ROOT/assets/bedrock-touch/native_so/keyboard_pressed.png" "$APP/touchpad-assets/native_so/keyboard_pressed.png"
    fi
    cmp "$ROOT/assets/bedrock-touch/native_so/esc.png" "$APP/touchpad-assets/native_so/esc.png"
    cmp "$ROOT/assets/bedrock-touch/native_so/esc_pressed.png" "$APP/touchpad-assets/native_so/esc_pressed.png"
fi

if grep -Eq '^[[:space:]]*#[[:space:]]*import[[:space:]]*["]NCLRKeyMouseSynthHost[.]h["]' "$SOURCE"; then
    for symbol in _horizon_ios_synthetic_key _horizon_ios_synthetic_mouse_button; do
        grep -Eq "[[:space:]]$symbol$" "$UPLOAD/symbols.txt"
    done
    grep -Fq '_OBJC_CLASS_$_NCLRKeyMouseSynthHost' "$UPLOAD/symbols.txt"
    grep -Fq '_OBJC_CLASS_$_NCLRKeyMouseSynthView' "$UPLOAD/symbols.txt"
    grep -Fq '_OBJC_CLASS_$_NCLRKeyMouseSynth' "$UPLOAD/symbols.txt"
    grep -Fq -- '-[NCLRKeyMouseSynth touch:phase:point:time:]' "$UPLOAD/symbols.txt"
    grep -Fq -- '-[NCLRKeyMouseSynthHost refresh]' "$UPLOAD/symbols.txt"
fi

if nclr_uses_swift_sidebar "$SOURCE"; then
    grep -Eq '[[:space:]]_OBJC_CLASS_\$_NCLRSidebarController$' "$UPLOAD/symbols.txt"
    if nclr_uses_swift_page_content "$SOURCE"; then
        grep -Fq '_OBJC_CLASS_$_NCLRLauncherPageContent' "$UPLOAD/symbols.txt"
        grep -Fq '_OBJC_CLASS_$_NCLRLauncherModalToolbar' "$UPLOAD/symbols.txt"
        grep -Fq '+[NCLRGameLaunchCoordinator runFromWindow:resources:gameHome:sessionPath:loading:]' "$UPLOAD/symbols.txt"
        grep -Fq '_horizon_ios_run' "$UPLOAD/symbols.txt"
        if grep -Fq horizon_ios_resume_title "$SOURCE"; then
            grep -Fq '_horizon_ios_attach_launcher' "$UPLOAD/symbols.txt"
            grep -Fq '_horizon_ios_launcher_parked' "$UPLOAD/symbols.txt"
            grep -Fq '_horizon_ios_resume_title' "$UPLOAD/symbols.txt"
        fi
    fi
    grep -Fq 's11NCLRSidebar' "$UPLOAD/symbols.txt"
    grep -Fq '/SwiftUI.framework/SwiftUI' "$UPLOAD/libraries.txt"
    grep -Fq 'path @executable_path/Frameworks ' "$UPLOAD/load-commands.txt"
    grep -Fq 'path /usr/lib/swift ' "$UPLOAD/load-commands.txt"

    # The same scanner used during packaging identifies toolchain libraries
    # required in Frameworks, while system-provided Swift libraries stay in iOS.
    xcrun --sdk "$SDK_NAME" swift-stdlib-tool --print --platform "$SDK_NAME" \
        --scan-executable "$EXECUTABLE" --scan-folder "$APP/Frameworks" \
        > "$UPLOAD/swift-libraries.txt"
    while IFS= read -r library; do
        [ -n "$library" ] || continue
        test -f "$APP/Frameworks/$(basename "$library")"
    done < "$UPLOAD/swift-libraries.txt"
    for library in "$APP/Frameworks/"*.dylib; do
        [ -f "$library" ] || continue
        xcrun lipo -verify_arch "$ARCH" "$library"
        codesign --verify --strict "$library"
    done
    printf 'SwiftUI sidebar and Swift runtime check passed\n'
fi

if grep -Eq '^[[:space:]]*#[[:space:]]*import[[:space:]]*[<"]NCLRDownloadCenter[.]h[>"]' "$SOURCE"; then
    grep -Fq '_OBJC_CLASS_$_NCLRDownloadCenterController' "$UPLOAD/symbols.txt"
    grep -Fq 'NCLRCommunityValidateResourceArchive' "$UPLOAD/symbols.txt"
    grep -Fq 'NCLRCommunityInstallStaged' "$UPLOAD/symbols.txt"
    grep -Fq 'nclr_community_validate_archive' "$UPLOAD/symbols.txt"
    grep -Fq 'dev.zrxmaxlnx.nclr.resource-downloads' "$UPLOAD/strings.txt"
fi
if grep -Fq 'NCLRLocalModInfo(' "$SOURCE"; then
    grep -Fq '_horizon_ios_local_mod_info' "$UPLOAD/symbols.txt"
    grep -Fq '_horizon_ios_mod_target_versions' "$UPLOAD/symbols.txt"
fi

SHA256="$(shasum -a 256 "$IPA" | awk '{print $1}')"
printf 'ipa: %s\n' "$IPA"
printf 'source: %s\n' "$SOURCE"
printf 'sha256: %s\n' "$SHA256"
printf 'artifact check passed\n'
