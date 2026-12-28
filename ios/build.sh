#!/bin/bash
# Build the full Horizon iOS shell or engine app.
#
# The standalone legacy launcher UI is built by ios/build-launcher.sh.
# This script builds the complete launcher or a custom engine-linked entrypoint.
#
# Inputs:
#   NCLR_SINGLE_CORE  1 links only the prepared 26.4.1 archive and requires a verified pack
#   HORIZON_DIR       checkout of horizon-rust/horizon with horizon-ios added
#   CARGO_TARGET_DIR  cargo target directory (default: $HORIZON_DIR/target)
#   APP_NAME          app/executable name (default: NCLR)
#   MAIN_SOURCE       Objective-C entry source (default: $ROOT/ios/main_l1.m)
#   BUNDLE_ID         CFBundleIdentifier (default: dev.zrxmaxlnx.nclr)
#   DISPLAY_NAME      Home-screen name (default: NCLR)
#   IPA_NAME          output IPA name (default: ${APP_NAME}-dev-unsigned.ipa)
#   BUILD_DIR         app build directory (default: $ROOT/build)
#   DIST_DIR          IPA output directory (default: $ROOT/dist)
#   BUILD_NUMBER      CFBundleVersion (default: UTC timestamp)
#   SDK_NAME          iphoneos (default) or iphonesimulator
#   ARCH              arm64 (default), or x86_64 for the simulator
#   IPHONEOS_DEPLOYMENT_TARGET  minimum OS version (default: 15.0)
#   NCLR_SIGNING_PROFILE       optional Apple provisioning profile for BUNDLE_ID
#   NCLR_SIGNING_IDENTITY      SHA-1 fingerprint of a signing certificate in the profile
#   SHIP_BUNDLE       ship.hzr3 to place in the app for first-run assembly
#                     (default: $ROOT/ship.hzr3 when present)
#   WASM_STD          horizon-wasm-std.wasm placed beside the executable
#                     (optional legacy member, in addition to WASM_STD_DIR)
#   WASM_STD_DIR      manifested members (default: $ROOT/ios/wasm-std)
set -euxo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
HORIZON_DIR="${HORIZON_DIR:-/tmp/horizon}"
TARGET_DIR="${CARGO_TARGET_DIR:-$HORIZON_DIR/target}"
BUILD_NUMBER="${BUILD_NUMBER:-$(date -u +%Y%m%d%H%M)}"
PROFILE="${PROFILE:-release}"
APP_NAME="${APP_NAME:-NCLR}"
MAIN_SOURCE="${MAIN_SOURCE:-$ROOT/ios/main_l1.m}"
BUNDLE_ID="${BUNDLE_ID:-dev.zrxmaxlnx.nclr}"
DISPLAY_NAME="${DISPLAY_NAME:-NCLR}"
IPA_NAME="${IPA_NAME:-${APP_NAME}-dev-unsigned.ipa}"
SHIP_BUNDLE="${SHIP_BUNDLE-}"
INFO_PLIST="${INFO_PLIST:-$ROOT/ios/Info.plist}"
RESOURCE_DIR="${RESOURCE_DIR:-}"
ICON_DIR="${ICON_DIR:-$ROOT/ios/icons}"
OUT="${BUILD_DIR:-$ROOT/build}"
APP="$OUT/$APP_NAME.app"
DIST="${DIST_DIR:-$ROOT/dist}"
WASM_STD_DIR="${WASM_STD_DIR-$ROOT/ios/wasm-std}"
STD_ARGS=()
if [ -n "${WASM_STD:-}" ]; then
    STD_ARGS+=(--legacy "$WASM_STD")
fi
# Reject missing or corrupt inputs before compilation or deleting old outputs.
python3 "$ROOT/scripts/wasm-std.py" "$WASM_STD_DIR" ${STD_ARGS[@]+"${STD_ARGS[@]}"}

source "$ROOT/scripts/ios-swift-support.sh"
nclr_configure_ios_toolchain
test -f "$MAIN_SOURCE"

if nclr_uses_swift_sidebar "$MAIN_SOURCE"; then
    bash "$ROOT/scripts/check-launcher-source.sh" "$MAIN_SOURCE"
fi

# In single-core mode TARGET_DIR belongs to the prepared modern checkout.
source "$ROOT/ios/engine-link.sh"
nclr_engine_link "$MAIN_SOURCE"
STATIC_LIB="$TARGET_DIR/$RUST_TARGET/$PROFILE/libhorizon_ios.a"
test -f "$STATIC_LIB"
if [[ "${NCLR_SINGLE_CORE:-0}" == 1 ]]; then
    # Reject a wrong checkout or archive before replacing any output.
    if [[ -n "${NCLR_ARCHIVE_NM:-}" ]]; then
        "$NCLR_ARCHIVE_NM" --extern-only --defined-only --format=just-symbols "$STATIC_LIB" | nclr_verify_archive
    else
        xcrun nm -gjU "$STATIC_LIB" | nclr_verify_archive
    fi
fi
HORIZON_DIR="$HORIZON_DIR" CARGO_TARGET_DIR="$TARGET_DIR" \
    bash "$ROOT/scripts/verify-wasm-std.sh" "$WASM_STD_DIR" ${STD_ARGS[@]+"${STD_ARGS[@]}"}

rm -rf "$OUT" "$DIST"
mkdir -p "$APP" "$DIST"

nclr_compile_ios_sources "$MAIN_SOURCE" "$OUT/Objects"

"${IOS_LINKER[@]}" \
    -Xlinker -stack_size -Xlinker 0xA000000 \
    -Xlinker -rpath -Xlinker @executable_path/Frameworks \
    -framework UIKit \
    -framework Foundation \
    -framework CoreFoundation \
    -framework CoreGraphics \
    -framework CoreImage \
    -framework Metal \
    -framework QuartzCore \
    -framework Security \
    -framework AuthenticationServices \
    -framework SafariServices \
    -framework IOKit \
    -framework AudioToolbox \
    -framework CoreAudio \
    -framework AVFoundation \
    -framework SceneKit \
    -framework CoreMotion \
    -framework GameController \
    -framework CoreHaptics \
    -framework ImageIO \
    -framework UniformTypeIdentifiers \
    "${IOS_OBJECTS[@]}" \
    "${ENGINE_LINK[@]}" "$STATIC_LIB" \
    -o "$APP/$APP_NAME"

if [[ "${NCLR_SINGLE_CORE:-0}" == 1 ]]; then
    xcrun nm -gjU "$APP/$APP_NAME" > "$OUT/single-core.actual"
    nclr_verify_single_core "$OUT/single-core.actual"
fi

# Optional second engine, linked and signed before the app bundle is sealed.
if [ -n "${NCLR_264_STATIC_LIB:-}" ]; then
    test -f "$NCLR_264_STATIC_LIB"
    FW="$APP/Frameworks/Horizon264.framework"
    mkdir -p "$FW"
    sed -n 's/^            "\([a-zA-Z0-9_]*\)",$/_\1/p' "$MAIN_SOURCE" | grep -E '^_(horizon_ios_|nclr_community_|nclr_direct_)' | sort -u > "$OUT/engine264.exports"
    test "$(wc -l < "$OUT/engine264.exports" | tr -d ' ')" = 51
    echo _nclr_bind_host >> "$OUT/engine264.exports"
    echo _nclr_run_baseline_264_abi >> "$OUT/engine264.exports"
    echo _nclr_run_baseline_264_selected >> "$OUT/engine264.exports"
    echo _nclr_run_baseline_264_resume_status >> "$OUT/engine264.exports"
    echo _nclr_run_baseline_264_resume >> "$OUT/engine264.exports"
    echo _nclr_run_baseline_264_catalog >> "$OUT/engine264.exports"
    echo _nclr_run_baseline_264_verified >> "$OUT/engine264.exports"
    echo _nclr_run_baseline_264 >> "$OUT/engine264.exports"
    echo _nclr_version_pack_abi >> "$OUT/engine264.exports"
    echo _nclr_run_version_pack_v1 >> "$OUT/engine264.exports"
    xcrun --sdk "$SDK_NAME" clang -target "$IOS_TARGET" -isysroot "$SDK" -dynamiclib "$ROOT/ios/engine_host.c" \
        -Wl,-install_name,@rpath/Horizon264.framework/Horizon264 \
        -Wl,-exported_symbols_list,"$OUT/engine264.exports" \
        -Wl,-force_load,"$NCLR_264_STATIC_LIB" -lc++ -lz \
    -framework UIKit \
    -framework Foundation \
    -framework CoreFoundation \
    -framework CoreGraphics \
    -framework CoreImage \
    -framework Metal \
    -framework QuartzCore \
    -framework Security \
    -framework AuthenticationServices \
    -framework SafariServices \
    -framework IOKit \
    -framework AudioToolbox \
    -framework CoreAudio \
    -framework AVFoundation \
    -framework SceneKit \
    -framework CoreMotion \
    -framework GameController \
    -framework CoreHaptics \
    -framework ImageIO \
    -framework UniformTypeIdentifiers \
        -o "$FW/Horizon264"
    xcrun nm -gjU "$FW/Horizon264" > "$OUT/engine264.actual"
    while read -r sym; do grep -Fxq "$sym" "$OUT/engine264.actual"; done < "$OUT/engine264.exports"
    cat > "$FW/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>$BUNDLE_ID.engine264</string>
<key>CFBundleName</key><string>Horizon264</string>
<key>CFBundleExecutable</key><string>Horizon264</string>
<key>CFBundlePackageType</key><string>FMWK</string>
<key>CFBundleVersion</key><string>1</string>
<key>CFBundleShortVersionString</key><string>26.4.1</string>
<key>MinimumOSVersion</key><string>$IPHONEOS_DEPLOYMENT_TARGET</string>
</dict></plist>
PLIST
    codesign --force --sign "${NCLR_SIGNING_IDENTITY:--}" --timestamp=none "$FW"
fi

if nclr_uses_swift_sidebar "$MAIN_SOURCE"; then
    xcrun nm -m -U "$APP/$APP_NAME" > "$OUT/launcher-symbols.txt"
    if nclr_uses_swift_page_content "$MAIN_SOURCE"; then
        grep -Fq '_NCLRCreateSkyIsland' "$OUT/launcher-symbols.txt"
        grep -Fq -- '-[NCLRHomeController renderLandscape:]' "$OUT/launcher-symbols.txt"
        grep -Fq '_OBJC_CLASS_$_NCLRLauncherPageContent' "$OUT/launcher-symbols.txt"
        grep -Fq '_OBJC_CLASS_$_NCLRLauncherModalToolbar' "$OUT/launcher-symbols.txt"
        grep -Fq '+[NCLRGameLaunchCoordinator runFromWindow:resources:gameHome:sessionPath:loading:]' "$OUT/launcher-symbols.txt"
        grep -Fq '_horizon_ios_run' "$OUT/launcher-symbols.txt"
        if grep -Fq horizon_ios_resume_title "$MAIN_SOURCE"; then
            grep -Fq '_horizon_ios_attach_launcher' "$OUT/launcher-symbols.txt"
            grep -Fq '_horizon_ios_launcher_parked' "$OUT/launcher-symbols.txt"
            grep -Fq '_horizon_ios_resume_title' "$OUT/launcher-symbols.txt"
        fi
    fi
    if grep -Fq 'moreServerVersionsChanged:' "$MAIN_SOURCE"; then
        grep -Fq 'moreServerVersionsChanged:' "$OUT/launcher-symbols.txt"
        python3 "$ROOT/scripts/check-multiversion-engine.py" "$APP/$APP_NAME"
        cp "$ROOT/tools/multiversion/MIT-minecraft-data.txt" "$APP/MIT-minecraft-data.txt"
    fi
    grep -Fq 'downloadSourceChanged:' "$OUT/launcher-symbols.txt"
    if grep -Fq 'horizon_ios_gamepad_state' "$MAIN_SOURCE"; then
        grep -Fq '_horizon_ios_gamepad_state' "$OUT/launcher-symbols.txt"
        grep -Fq '_horizon_ios_gamepad_device' "$OUT/launcher-symbols.txt"
        LC_ALL=C strings -a "$APP/$APP_NAME" > "$OUT/controller-assets-strings.txt"
        for asset in radial_selected key_pressed gesture_long_hold; do
            grep -Fq "horizon:gui/controlify/$asset" "$OUT/controller-assets-strings.txt"
        done
    fi
    grep -Fq -- '-[NCLRResourceDownloader fetchResource:' "$OUT/launcher-symbols.txt"
    if grep -Fq 'consumePhoneMouseTouchEvent:' "$MAIN_SOURCE"; then
        grep -Fq -- '-[NCLRHardwareInput consumePhoneMouseTouchEvent:]' "$OUT/launcher-symbols.txt"
        grep -Fq -- '-[NCLRHardwareInput beginPhoneMouseCapture]' "$OUT/launcher-symbols.txt"
        grep -Fq '_horizon_ios_touch' "$OUT/launcher-symbols.txt"
        grep -Fq '_horizon_ios_hardware_mouse_position' "$OUT/launcher-symbols.txt"
    fi
    if grep -Fq 'rawMouseDiagnostics' "$MAIN_SOURCE"; then
        grep -Fq -- '-[NCLRHardwareInput startMouseObservation]' "$OUT/launcher-symbols.txt"
        grep -Fq -- '-[NCLRHardwareInput mouseDiagnostics]' "$OUT/launcher-symbols.txt"
    fi
    if grep -Fq '@interface NCLRModernPhoneInputPolicy' "$MAIN_SOURCE"; then
        grep -Fq -- '-[NCLRModernPhoneInputPolicy updateGameView:overlayView:hidden:]' "$OUT/launcher-symbols.txt"
        grep -Fq -- '-[NCLRModernPhoneInputPolicy pointerInteraction:styleForRegion:]' "$OUT/launcher-symbols.txt"
        strings "$APP/$APP_NAME" > "$OUT/modern-phone-pointer-strings.txt"
        grep -Fxq 'hiddenPointerStyle' "$OUT/modern-phone-pointer-strings.txt"
    fi
    if grep -Fq 'NCLR_MENU_CURSOR_SIZE_POINTS' "$MAIN_SOURCE"; then
        strings "$STATIC_LIB" > "$OUT/menu-cursor-engine-strings.txt"
        grep -Fq 'NCLR_MENU_CURSOR_SIZE_POINTS' "$OUT/menu-cursor-engine-strings.txt"
        if grep -Fq 'NCLR_VIRTUAL_CURSOR_PNG' "$MAIN_SOURCE"; then
            grep -Fq 'NCLR_VIRTUAL_CURSOR_PNG' "$OUT/menu-cursor-engine-strings.txt"
            grep -Fq 'NCLR_VIRTUAL_CURSOR_POINTS' "$OUT/menu-cursor-engine-strings.txt"
            if grep -Fq 'NCLR_SHOW_TOUCH_CURSOR' "$MAIN_SOURCE"; then
                grep -Fq 'NCLR_SHOW_TOUCH_CURSOR' "$OUT/menu-cursor-engine-strings.txt"
            fi
        fi
    fi
    if grep -Eq '^[[:space:]]*#[[:space:]]*import[[:space:]]*[<"]NCLRDownloadCenter[.]h[>"]' "$MAIN_SOURCE"; then
        grep -Fq '_OBJC_CLASS_$_NCLRDownloadCenterController' "$OUT/launcher-symbols.txt"
        grep -Fq 'NCLRCommunityValidateResourceArchive' "$OUT/launcher-symbols.txt"
        grep -Fq 'NCLRCommunityInstallStaged' "$OUT/launcher-symbols.txt"
        grep -Fq 'nclr_community_validate_archive' "$OUT/launcher-symbols.txt"
    fi
    if grep -Fq 'NCLRLocalModInfo(' "$MAIN_SOURCE"; then
        grep -Fq '_horizon_ios_local_mod_info' "$OUT/launcher-symbols.txt"
        grep -Fq '_horizon_ios_mod_target_versions' "$OUT/launcher-symbols.txt"
    fi
    if grep -Fq 'NCLRCommunityRequest' "$MAIN_SOURCE"; then
        xcrun nm -m "$OUT/Objects/main.o" > "$OUT/account-symbols.txt"
        grep -Fq -- '-[NCLRAuth refreshAccount:completion:]' "$OUT/account-symbols.txt"
        grep -Fq -- '-[NCLRAuth storeSession:refreshToken:]' "$OUT/account-symbols.txt"
        grep -Fq -- '-[NCLRAccountController handleWardrobeAction:values:]' "$OUT/launcher-symbols.txt"
        grep -Fq -- '-[NCLRAccountController createOfflineAccount]' "$OUT/launcher-symbols.txt"
        grep -Fq -- '-[NCLRAccountController showSettingsForAccount:' "$OUT/launcher-symbols.txt"
        grep -Fq 'NCLRAccountWardrobeController' "$OUT/launcher-symbols.txt"
        grep -Fq 'NCLRAccountSheetController' "$OUT/launcher-symbols.txt"
        cp "$ROOT/ios/icons/NCLRDefaultSteve.png" "$APP/NCLRDefaultSteve.png"
        grep -Fq -- '-[NCLRAccountController authenticateCommunity:' "$OUT/launcher-symbols.txt"
        LC_ALL=C strings -a "$APP/$APP_NAME" > "$OUT/launcher-strings.txt"
        if grep -Fq 'nclr_direct_install' "$MAIN_SOURCE"; then
            grep -Fq '_nclr_direct_install' "$OUT/launcher-symbols.txt"
            grep -Fq '_nclr_direct_background' "$OUT/launcher-symbols.txt"
            grep -Fq 'wss://nclauncher.top/direct/v1' "$OUT/launcher-strings.txt"
        fi
        grep -Fq 'NCLRAuthSessionChanged' "$OUT/launcher-strings.txt"
        grep -Fq 'account-settings.json' "$OUT/launcher-strings.txt"
        grep -Fq '/sessionserver/session/minecraft/join' "$OUT/launcher-strings.txt"
    fi
fi

cp "$INFO_PLIST" "$APP/Info.plist"
nclr_stage_touchpad_resources "$MAIN_SOURCE" "$APP"
if grep -Fq 'horizon_ios_gamepad_state' "$MAIN_SOURCE"; then
    cp -R "$ROOT/assets/controlify" "$APP/controlify"
fi
if grep -q 'NCLRMenuCursor' "$MAIN_SOURCE"; then
    cp -X "$ROOT/assets/cursor/arrow.png" "$APP/NCLRMenuCursor.png"
    cp -X "$ROOT/assets/cursor/dot.png" "$APP/NCLRMenuCursorDot.png"
fi
/usr/libexec/PlistBuddy -c "Set :CFBundleVersion $BUILD_NUMBER" "$APP/Info.plist"
/usr/libexec/PlistBuddy -c "Set :CFBundleIdentifier $BUNDLE_ID" "$APP/Info.plist"
/usr/libexec/PlistBuddy -c "Set :CFBundleExecutable $APP_NAME" "$APP/Info.plist"
/usr/libexec/PlistBuddy -c "Set :CFBundleName $APP_NAME" "$APP/Info.plist"
/usr/libexec/PlistBuddy -c "Set :CFBundleDisplayName $DISPLAY_NAME" "$APP/Info.plist"
/usr/libexec/PlistBuddy -c "Set :MinimumOSVersion $IPHONEOS_DEPLOYMENT_TARGET" "$APP/Info.plist"
/usr/libexec/PlistBuddy -c "Set :CFBundleSupportedPlatforms:0 $BUNDLE_PLATFORM" "$APP/Info.plist"

# The engine app looks for a prepared resource tree in its bundle. It stays
# empty in the development package: Mojang assets are never bundled.
mkdir -p "$APP/horizon-client/26.4.1"

if [ -n "${RESOURCE_DIR:-}" ]; then
    test -f "$RESOURCE_DIR/horizon-resources.json"
    cp -R "$RESOURCE_DIR/"* "$APP/horizon-client/26.4.1/"
fi

# Compile the native Icon Composer app icon before signing.
bash "$ROOT/ios/compile-app-icon.sh" "$APP" "$OUT" "$ICON_DIR"

# The shipped table bundle sits at the app root, where the shell looks it up by
# name (pathForResource:@"ship" ofType:@"hzr3"). With it, a first run needs no
# computer: the app downloads its own copy from Mojang and assembles around it.
# Leave SHIP_BUNDLE unset for a build that carries no derived data at all.
if [ -n "${SHIP_BUNDLE:-}" ]; then
    test -f "$SHIP_BUNDLE"
    cp "$SHIP_BUNDLE" "$APP/ship.hzr3"
    ls -lh "$APP/ship.hzr3"
fi

# Stage the verified inventory before signing the app resources.
python3 "$ROOT/scripts/wasm-std.py" "$WASM_STD_DIR" ${STD_ARGS[@]+"${STD_ARGS[@]}"} \
    --stage "$APP" --engine "$STATIC_LIB" --root "$ROOT"

# Sign with the player's provisioning profile when one is supplied; otherwise
# ad-hoc, so the IPA stays re-signable by Sideloadly/AltStore.
if nclr_uses_swift_sidebar "$MAIN_SOURCE"; then
    nclr_embed_swift_runtime "$APP" "$APP_NAME"
fi
if [ -n "${NCLR_SIGNING_PROFILE:-}" ] || [ -n "${NCLR_SIGNING_IDENTITY:-}" ]; then
    test "$SDK_NAME" = iphoneos
    test -n "${NCLR_SIGNING_PROFILE:?Provide the provisioning profile}"
    test -n "${NCLR_SIGNING_IDENTITY:?Provide a certificate fingerprint}"
    security cms -D -i "$NCLR_SIGNING_PROFILE" > "$OUT/signing-profile.plist"
    python3 - "$OUT/signing-profile.plist" "$OUT/signing-entitlements.plist" "$BUNDLE_ID" "$NCLR_SIGNING_IDENTITY" <<'PY_SIGN'
import datetime
import hashlib
import plistlib
import sys
from pathlib import Path

profile_path, entitlements_path, bundle_id, identity = sys.argv[1:]
profile = plistlib.loads(Path(profile_path).read_bytes())
entitlements = profile["Entitlements"]
if profile["ExpirationDate"] <= datetime.datetime.now(datetime.timezone.utc).replace(tzinfo=None):
    raise SystemExit("The provisioning profile expired")
if identity.upper() not in {hashlib.sha1(cert).hexdigest().upper() for cert in profile["DeveloperCertificates"]}:
    raise SystemExit("The certificate is not in the provisioning profile")
prefix, allowed = entitlements["application-identifier"].split(".", 1)
if allowed != bundle_id and not (allowed.endswith("*") and bundle_id.startswith(allowed[:-1])):
    raise SystemExit("The provisioning profile does not cover " + bundle_id)

# Request only the identity entitlements. The launcher does not need executable
# memory or debugger permissions to run the Zero interpreter.
requested = {
    "application-identifier": prefix + "." + bundle_id,
    "com.apple.developer.team-identifier": entitlements["com.apple.developer.team-identifier"],
}
Path(entitlements_path).write_bytes(plistlib.dumps(requested))
PY_SIGN
    cp "$NCLR_SIGNING_PROFILE" "$APP/embedded.mobileprovision"
    if [ -d "$APP/Frameworks" ]; then
        while IFS= read -r -d '' library; do
            codesign --force --sign "$NCLR_SIGNING_IDENTITY" --timestamp=none "$library"
        done < <(find "$APP/Frameworks" -type f -name '*.dylib' -print0)
    fi
    codesign --force --sign "$NCLR_SIGNING_IDENTITY" --timestamp=none \
        --entitlements "$OUT/signing-entitlements.plist" "$APP"
else
    codesign --force --sign - --timestamp=none "$APP/$APP_NAME"
    codesign --force --sign - --timestamp=none "$APP"
fi

mkdir -p "$OUT/Payload"
cp -R "$APP" "$OUT/Payload/"
IPA_CANDIDATE="$DIST/.${IPA_NAME%.ipa}.unverified.ipa"
trap 'rm -f "$IPA_CANDIDATE" "${IPA_CANDIDATE%.ipa}.manifest.json"' EXIT
(cd "$OUT" && zip -qry "$IPA_CANDIDATE" Payload)

# Publish the requested filename only after the final archive passes.
if nclr_uses_swift_sidebar "$MAIN_SOURCE"; then
    WASM_STD_DIR="$WASM_STD_DIR" HORIZON_DIR="$HORIZON_DIR" CARGO_TARGET_DIR="$TARGET_DIR" \
        bash "$ROOT/scripts/verify-launcher-ipa.sh" "$IPA_CANDIDATE" "$MAIN_SOURCE"
else
    WASM_STD_DIR="$WASM_STD_DIR" HORIZON_DIR="$HORIZON_DIR" CARGO_TARGET_DIR="$TARGET_DIR" \
        python3 "$ROOT/scripts/verify-wasm-ipa.py" "$IPA_CANDIDATE"
fi
mv "$IPA_CANDIDATE" "$DIST/$IPA_NAME"
python3 - "$DIST/${IPA_NAME%.ipa}.manifest.json" "${IPA_CANDIDATE%.ipa}.manifest.json" "$IPA_NAME" <<'PY_MANIFEST'
import json, sys
from pathlib import Path
output, candidate, name = sys.argv[1:]
manifest = json.loads(Path(candidate).read_text())
manifest["ipa"] = name
Path(output).write_text(json.dumps(manifest, indent=2) + "\n")
Path(candidate).unlink()
PY_MANIFEST

echo "--- artifact ---"
echo "entrypoint: $MAIN_SOURCE"
ls -lh "$DIST/$IPA_NAME"
shasum -a 256 "$DIST/$IPA_NAME"
echo "--- app ---"
file "$APP/$APP_NAME"
plutil -p "$APP/Info.plist" | sed -n '1,40p'
unzip -l "$DIST/$IPA_NAME" | sed -n '1,30p'
