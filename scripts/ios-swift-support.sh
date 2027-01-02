#!/bin/bash
# Shared toolchain settings for the hand-written Objective-C/Swift launcher.
# Callers set ROOT and their own shell error handling before sourcing this file.

nclr_configure_ios_toolchain() {
    SDK_NAME="${SDK_NAME:-iphoneos}"
    ARCH="${ARCH:-arm64}"
    IPHONEOS_DEPLOYMENT_TARGET="${IPHONEOS_DEPLOYMENT_TARGET:-15.0}"

    case "$SDK_NAME/$ARCH" in
        iphoneos/arm64)
            IOS_TARGET="arm64-apple-ios$IPHONEOS_DEPLOYMENT_TARGET"
            RUST_TARGET=aarch64-apple-ios
            BUNDLE_PLATFORM=iPhoneOS
            ;;
        iphonesimulator/arm64)
            IOS_TARGET="arm64-apple-ios$IPHONEOS_DEPLOYMENT_TARGET-simulator"
            RUST_TARGET=aarch64-apple-ios-sim
            BUNDLE_PLATFORM=iPhoneSimulator
            ;;
        iphonesimulator/x86_64)
            IOS_TARGET="x86_64-apple-ios$IPHONEOS_DEPLOYMENT_TARGET-simulator"
            RUST_TARGET=x86_64-apple-ios
            BUNDLE_PLATFORM=iPhoneSimulator
            ;;
        *)
            printf 'unsupported iOS SDK/architecture: %s/%s\n' "$SDK_NAME" "$ARCH" >&2
            return 1
            ;;
    esac

    SDK="$(xcrun --sdk "$SDK_NAME" --show-sdk-path)"
    export SDK_NAME ARCH IPHONEOS_DEPLOYMENT_TARGET
}

nclr_uses_swift_sidebar() {
    [ "$(basename "$1")" = main_l1.m ] ||
        grep -Eq '^[[:space:]]*#[[:space:]]*import[[:space:]]*[<"]NCLRSidebar[.]h[>"]' "$1"
}

nclr_uses_swift_page_content() {
    grep -Fq '#import "NCLRLauncherPageContent.h"' "$1"
}

nclr_uses_touchpad_layout() {
    grep -Eq '^[[:space:]]*#[[:space:]]*import[[:space:]]*[<"]NCLRTouchpad[.]h[>"]' "$1"
}

nclr_native_compile() {
    python3 "$ROOT/scripts/native_cache.py" "$SDK_NAME" "$@"
}

nclr_compile_ios_sources() {
    local native_profile="${NCLR_NATIVE_PROFILE:-${PROFILE:-release}}"
    NCLR_NATIVE_ID="$(python3 "$ROOT/scripts/native_cache.py" --identity "$SDK_NAME")"
    export NCLR_NATIVE_ID
    local modules="${NCLR_MODULE_CACHE:-${NCLR_CACHE_DIR:-$ROOT/.local/nclr-build}/modules/$NCLR_NATIVE_ID/$IOS_TARGET}"
    mkdir -p "$modules"
    export CLANG_MODULE_CACHE_PATH="$modules"
    local source="$1"
    local objects="$2"
    mkdir -p "$objects"

    nclr_native_compile clang -target "$IOS_TARGET" -isysroot "$SDK" \
        -fobjc-arc -O2 -c "$ROOT/ios/NCLRGlassFrame.m" -o "$objects/NCLRGlassFrame.o"
    nclr_native_compile clang -target "$IOS_TARGET" -isysroot "$SDK" \
        -fobjc-arc -O2 -c "$ROOT/ios/NCLRModPanel.m" -o "$objects/NCLRModPanel.o"
    IOS_OBJECTS=("$objects/main.o" "$objects/NCLRGlassFrame.o" "$objects/NCLRModPanel.o")
    IOS_LINKER=(xcrun --sdk "$SDK_NAME" clang -target "$IOS_TARGET" -isysroot "$SDK")

    if nclr_uses_swift_sidebar "$source"; then
        # Library compilation supplies @objc symbols alongside Objective-C main.
        local swift_sources=("$ROOT/ios/NCLRSidebar.swift" "$ROOT/ios/NCLRLauncherCache.swift")
        if nclr_uses_swift_page_content "$source"; then
            swift_sources+=("$ROOT/ios/NCLRLauncherPageContent.swift" "$ROOT/ios/NCLRLocalLibrary.swift" "$ROOT/ios/NCLRGameMenu.swift" "$ROOT/ios/NCLRHomeAppearance.swift")
            swift_sources+=("$ROOT/ios/NCLRLauncherNotices.swift")
            swift_sources+=("$ROOT"/ios/NCLRMenu*.swift)
            swift_sources+=("$ROOT/ios/NCLRSemanticCore.swift" "$ROOT/ios/NCLRModelSettings.swift" "$ROOT/ios/NCLRSemanticReview.swift"
                "$ROOT/ios/NCLRSemanticProgress.swift" "$ROOT/ios/NCLRConversionActivity.swift")
        fi
        if grep -Fq '#import "NCLRAccountSheets.h"' "$source"; then
            swift_sources+=("$ROOT/ios/NCLRAccountSheets.swift")
        fi
        if grep -Fq '#import "NCLRDownloadCenter.h"' "$source" ||
            grep -Fq '#import "NCLRMultiplayerRooms.h"' "$source"; then
            swift_sources+=("$ROOT/ios/NCLRDownloadCenter.swift" "$ROOT/ios/NCLRCommunitySession.swift" "$ROOT/ios/NCLRCommunityInbox.swift"
                "$ROOT/ios/NCLRCommunityViews.swift" "$ROOT/ios/NCLRProjectConversation.swift")
        fi
        if grep -Fq '#import "NCLRMultiplayerRooms.h"' "$source"; then
            swift_sources+=("$ROOT/ios/NCLRMultiplayerRooms.swift")
        fi
        local swift_flags=(-O -whole-module-optimization)
        NCLR_SWIFT_OBJECTS=("$objects/NCLRSidebar.o")
        if [ "$native_profile" = fast ]; then
            swift_flags=(-Onone -incremental -enable-batch-mode -j 2)
            NCLR_SWIFT_OBJECTS=()
            local unit
            for unit in "${swift_sources[@]}"; do
                NCLR_SWIFT_OBJECTS+=("$objects/$(basename "$unit" .swift).o")
            done
        fi
        nclr_native_compile swiftc \
            -disable-sandbox -sdk "$SDK" -target "$IOS_TARGET" \
            -swift-version 5 -parse-as-library -module-name NCLRSidebar \
            -module-cache-path "$modules" "${swift_flags[@]}" \
            -import-objc-header "$ROOT/ios/NCLRResourceCenter-Bridging.h" -emit-object \
            "${swift_sources[@]}" -o "$objects/NCLRSidebar.o"
        IOS_OBJECTS+=("${NCLR_SWIFT_OBJECTS[@]}")
        # The Swift driver supplies SDK overlays and runtime compatibility libs.
        IOS_LINKER=(xcrun --sdk "$SDK_NAME" swiftc -sdk "$SDK" -target "$IOS_TARGET")
    fi

    if grep -Fq '#import "NCLRInstancePack.h"' "$source"; then
        nclr_native_compile clang -target "$IOS_TARGET" -isysroot "$SDK" \
            -fobjc-arc -O2 -c "$ROOT/ios/NCLRInstancePack.m" -o "$objects/NCLRInstancePack.o"
        IOS_OBJECTS+=("$objects/NCLRInstancePack.o")
    fi
    if grep -Fq '#import "NCLRSkyIsland.h"' "$source"; then
        nclr_native_compile clang++ -target "$IOS_TARGET" -isysroot "$SDK" \
            -fobjc-arc -std=c++17 -O3 -c "$ROOT/ios/NCLRSkyIsland.mm" -o "$objects/NCLRSkyIsland.o"
        IOS_OBJECTS+=("$objects/NCLRSkyIsland.o")
        IOS_LINKER+=(-lc++)
    fi
    if grep -Eq '#import "(NCLRSkyIsland|NCLRInstancePack)\.h"' "$source"; then
        IOS_LINKER+=(-lz)
    fi

    if grep -Eq '^[[:space:]]*#[[:space:]]*import[[:space:]]+"NCLRResourceDownloader[.]h"' "$source"; then
        nclr_native_compile clang \
            -target "$IOS_TARGET" -isysroot "$SDK" \
            -fobjc-arc -O2 -I "$ROOT/ios" \
            -c "$ROOT/ios/NCLRResourceDownloader.m" -o "$objects/NCLRResourceDownloader.o"
        IOS_OBJECTS+=("$objects/NCLRResourceDownloader.o")
    fi

    if grep -Eq '^[[:space:]]*#[[:space:]]*import[[:space:]]*[<"]NCLRModCommunity[.]h[>"]' "$source"; then
        nclr_native_compile clang \
            -target "$IOS_TARGET" -isysroot "$SDK" \
            -fobjc-arc -O2 -I "$ROOT/ios" \
            -c "$ROOT/ios/NCLRModCommunity.m" -o "$objects/NCLRModCommunity.o"
        nclr_native_compile clang \
            -target "$IOS_TARGET" -isysroot "$SDK" \
            -fobjc-arc -O2 -I "$ROOT/ios" \
            -c "$ROOT/ios/NCLRCommunityTransfer.m" -o "$objects/NCLRCommunityTransfer.o"
        IOS_OBJECTS+=("$objects/NCLRModCommunity.o" "$objects/NCLRCommunityTransfer.o")
    fi

    if nclr_uses_touchpad_layout "$source"; then
        nclr_native_compile clang \
            -target "$IOS_TARGET" -isysroot "$SDK" \
            -fobjc-arc -O2 -I "$ROOT/ios" \
            -c "$ROOT/ios/NCLRTouchpad.m" -o "$objects/NCLRTouchpad.o"
        IOS_OBJECTS+=("$objects/NCLRTouchpad.o")
    fi

    if grep -Eq '^[[:space:]]*#[[:space:]]*import[[:space:]]*["]NCLRKeyMouseSynthHost[.]h["]' "$source"; then
        for name in NCLRKeyMouseSynth NCLRKeyMouseSynthView NCLRKeyMouseSynthHost; do
            xcrun --sdk "$SDK_NAME" clang \
                -target "$IOS_TARGET" -isysroot "$SDK" \
                -fobjc-arc -O2 -I "$ROOT/ios" \
                -c "$ROOT/ios/$name.m" -o "$objects/$name.o"
            IOS_OBJECTS+=("$objects/$name.o")
        done
    fi

    if grep -Eq '^[[:space:]]*#[[:space:]]*import[[:space:]]*["]NCLRAuthSession[.]h["]' "$source"; then
        nclr_native_compile clang \
            -target "$IOS_TARGET" -isysroot "$SDK" \
            -fobjc-arc -O2 -I "$ROOT/ios" \
            -c "$ROOT/ios/NCLRAuthSession.m" -o "$objects/NCLRAuthSession.o"
        IOS_OBJECTS+=("$objects/NCLRAuthSession.o")
    fi

    nclr_native_compile clang \
        -target "$IOS_TARGET" -isysroot "$SDK" \
        -fobjc-arc -O2 -I "$ROOT/ios" \
        -c "$source" -o "$objects/main.o"
}

nclr_stage_touchpad_resources() {
    local source="$1"
    local app="$2"
    if nclr_uses_touchpad_layout "$source"; then
        # Finder metadata on imported artwork cannot be signed in an iOS bundle.
        cp -RX "$ROOT/assets/bedrock-touch" "$app/touchpad-assets"
        local scene
        for scene in village survival; do
            if [ -n "${HORIZON_DIR:-}" ] && [ -f "$HORIZON_DIR/docs/media/$scene.jpg" ]; then
                cp -X "$HORIZON_DIR/docs/media/$scene.jpg" "$app/layout-$scene.jpg"
            fi
        done
    fi
}

nclr_embed_swift_runtime() {
    local app="$1"
    local executable="$2"
    local library
    mkdir -p "$app/Frameworks"
    # The scanner uses the executable's deployment target to select back-deployed
    # libraries. iOS supplies the baseline Swift runtime at our iOS 15 minimum.
    xcrun --sdk "$SDK_NAME" swift-stdlib-tool --copy \
        --platform "$SDK_NAME" --scan-executable "$app/$executable" \
        --destination "$app/Frameworks"
    for library in "$app/Frameworks/"*.dylib; do
        [ -f "$library" ] || continue
        codesign --force --sign - --timestamp=none "$library"
    done
}

# Check the same symbols and resource markers both before archiving and after
# extraction. The dynamic handshake no longer embeds fully qualified item IDs.
nclr_verify_fabric_binary() {
    local strings_file="$1"
    local symbols="$2"
    local symbol
    for symbol in _horizon_ios_convert_fabric_item _horizon_ios_set_java_native_profile \
        _horizon_ios_fabric_codec_upgrade _horizon_ios_java_mod_directory \
        _horizon_ios_validate_fabric_report _horizon_ios_fabric_semantic '_OBJC_CLASS_$_NCLRSemanticReview'; do
        grep -Fq "$symbol" "$symbols" || { echo "Missing Fabric symbol $symbol" >&2; return 1; }
    done
    python3 -c '
import sys
expected = {
    b"nclr.java-native-server.26.3", b"nclr.java-native-server.1.21.1",
    b"mods-java", b"fabric:registry/sync/direct", b"fabric:registry/sync/complete",
    b"nclr-fabric-catalog.json", b"fabric_component_codecs.json", b"nclr:fabric/",
    b"fabric:mod_protocol/request/v1", b"fabric:mod_protocol/response/v1",
    b"nclr/fabric_runtime/", b"fabric-menu-api-v1:open_screen", b"forgeconfigapiport:config_file",
    # Rust compiles the owner match into a compact string/hash dispatch and may
    # remove the fully qualified owner literal from the final executable. The
    # runtime lambda path still retains this diagnostic marker, so use it for
    # the artifact check instead of depending on an optimizer-sensitive string.
    b"lambda target", b"invalid player inventory",
    b"jar content with verified state catalog v9", b"Fabric catalog bound:", b"Fabric state layouts:",
    b"/nclr/state_report.json", b"/nclr/state_declaration.json", b"Nested JAR entry limit exceeded",
    b"Fabric local state plan:", b"fabric-state-catalog-v2:", b"state_layout", b"fabric.semantic.states",
    b"Fabric surface use tick=", b"Fabric surface sync pos=", b"Fabric surface timeout tick=",
    b"layout_feedback", b"validation_feedback", b"optional_properties", b"/nclr/fabric_runtime/mixins.json",
    b"fabric_screens.json", b"static container screens v2",
    b"fabric-screen-handler-api-v1:open_screen", b"fabric_source.json", b"choices.json",
    b"fabric.semantic.inspect", b"/chat/completions", b"fabric.semantic.report",
    b"nclr.settings.model", b"fabric.model.fetch", b"fabric.model.structured",
    b"polymer:sync/creative_tab/contents/add", b"duckmod:duck_variant", b"duck_spawn_egg",
    b"data/duckmod/horizon_entity_model/duck.json", b"duckmod:entity/duck/duck_cold_baby",
    b"netherite_nugget", b"Netherite Nuggets",
}
for line in sys.stdin.buffer:
    if expected:
        expected = {entry for entry in expected if entry not in line}
if expected:
    raise SystemExit("Missing Fabric markers: " + ", ".join(sorted(s.decode() for s in expected)))
' < "$strings_file"
}

# iOS 26 owns the continued-processing live activity. This WidgetKit extension
# renders the ActivityKit fallback, without linking the engine or the launcher.
nclr_compile_conversion_widget() {
    local target="$ARCH-apple-ios16.1"
    if [ "$SDK_NAME" = iphonesimulator ]; then target="$target-simulator"; fi
    nclr_native_compile swiftc -module-cache-path "$CLANG_MODULE_CACHE_PATH" -sdk "$SDK" -target "$target" \
        -swift-version 5 -O -parse-as-library -application-extension \
        -module-name NCLRConversion -D NCLR_ACTIVITY_EXTENSION \
        -Xlinker -rpath -Xlinker @executable_path/../../Frameworks \
        "$ROOT/ios/NCLRConversionActivity.swift" -o "$1"
}

nclr_stage_conversion_widget() {
    local app="$1"
    local widget="$app/PlugIns/NCLRConversion.appex"
    mkdir -p "$widget"
    nclr_compile_conversion_widget "$widget/NCLRConversion"
    python3 - "$app/Info.plist" "$widget/Info.plist" <<'PY'
from pathlib import Path
import plistlib, sys
app = plistlib.loads(Path(sys.argv[1]).read_bytes())
info = {key: app[key] for key in ("CFBundleVersion", "CFBundleShortVersionString",
        "CFBundleSupportedPlatforms", "UIDeviceFamily", "CFBundleInfoDictionaryVersion",
        "CFBundleDevelopmentRegion")}
info.update(CFBundlePackageType="XPC!", CFBundleDisplayName="NCLR 模组转换",
            CFBundleExecutable="NCLRConversion", CFBundleName="NCLRConversion",
            CFBundleIdentifier=app["CFBundleIdentifier"] + ".conversion",
            MinimumOSVersion="16.1",
            NSExtension={"NSExtensionPointIdentifier": "com.apple.widgetkit-extension"})
Path(sys.argv[2]).write_bytes(plistlib.dumps(info))
PY
}

nclr_verify_conversion_widget() {
    local app="$1"
    local widget="$app/PlugIns/NCLRConversion.appex"
    local scratch="$2"
    python3 - "$app" "$widget" <<'PY'
from pathlib import Path
import plistlib, sys
root, plug = map(Path, sys.argv[1:])
app = plistlib.loads((root / "Info.plist").read_bytes())
prefix = app["CFBundleIdentifier"] + ".conversion"
assert app["BGTaskSchedulerPermittedIdentifiers"] == [prefix + ".*"]
assert "processing" in app["UIBackgroundModes"]
assert app["NSSupportsLiveActivities"] is True
if not plug.exists():
    assert (root / "embedded.mobileprovision").is_file(), "missing live activity widget"
else:
    info = plistlib.loads((plug / "Info.plist").read_bytes())
    assert info["CFBundleIdentifier"] == prefix
    assert info["NSExtension"]["NSExtensionPointIdentifier"] == "com.apple.widgetkit-extension"
    assert info["CFBundleExecutable"] == "NCLRConversion" and info["MinimumOSVersion"] == "16.1"
    for key in ("CFBundleVersion","CFBundleShortVersionString","CFBundleSupportedPlatforms","UIDeviceFamily"):
        assert info[key] == app[key], key
    assert (root / "embedded.mobileprovision").exists() == (plug / "embedded.mobileprovision").exists()
PY
    if [ -d "$widget" ]; then
        codesign --verify --strict "$widget"
        xcrun lipo -verify_arch "$ARCH" "$widget/NCLRConversion"
        # The module and widget share a prefix that Swift substitutes in
        # mangled symbols. Verify the actual widget body and its attributes.
        xcrun nm -m -U "$widget/NCLRConversion" | xcrun swift-demangle > "$scratch/widget-symbols.txt"
        grep -Fq 'NCLRConversion.NCLRConversionActivity.body' "$scratch/widget-symbols.txt"
        grep -Fq 'NCLRConversion.NCLRConversionAttributes' "$scratch/widget-symbols.txt"
        xcrun otool -L "$widget/NCLRConversion" > "$scratch/widget-libs.txt"
        grep -Fq '/WidgetKit.framework/WidgetKit' "$scratch/widget-libs.txt"
        grep -Fq '/ActivityKit.framework/ActivityKit' "$scratch/widget-libs.txt"
    fi
}

nclr_verify_instance_pack() {
    local symbols="$1" strings_file="$2" plist="$3" executable="$4" marker
    # SwiftUI calls are framework imports. The defined-symbol and string
    # tables alone do not reliably include these on every Xcode version.
    xcrun nm -u "$executable" | xcrun swift-demangle > "$symbols.imports"
    grep -Fq 'SwiftUI.View.glassEffect' "$symbols.imports"
    grep -Fq 'SwiftUI.Glass.interactive' "$symbols.imports"
    for marker in _horizon_ios_set_menu_presenter _horizon_ios_menu_surface _horizon_ios_menu_covered \
        _horizon_ios_menu_audio _horizon_ios_free_menu_audio \
        '_OBJC_CLASS_$_NCLRPlayerSkin' '_OBJC_CLASS_$_NCLRMenuRuntime' '_OBJC_CLASS_$_NCLRMenuWindow' _horizon_ios_game_menu _NCLRGameMenuDirectory _NCLRCommitGameMenu; do
        grep -Fq "$marker" "$symbols"
    done
    for marker in nclr.menu.import nclr.menu.importFolder; do
        grep -Fxq "$marker" "$strings_file"
    done
    for marker in menu_background_image activate-fabric nclr.menu.studio.backgrounds 'animateMenuParallax:' \
        nclr.menu.studio.open nclr.menu.studio.preview nclr.menu.studio.save nclr.menu.studio.inspector \
        nclr.menu.texture.tile nclr.menu.texture.slice nclr.menu.preview.profile \
        'prepareSurface:inScene:' 'addTo:skin:slim:spreadArms:' nclr.skin.outer. \
        'configure:root:player:version:skin:fabric:' customization/studio-fabric.json nine_slice_custom_background \
        nclr.menu.escape customization/studio.json nclr.instance.gameMenu nclr.menu.export nclr.menu.enabled nclr.menu.remove; do
        grep -Fq "$marker" "$strings_file"
    done
    plutil -extract UTExportedTypeDeclarations xml1 -o - "$plist" | grep -Fq 'dev.zrxmaxlnx.nclrmenu'
    plutil -extract UTImportedTypeDeclarations xml1 -o - "$plist" | grep -Fq 'dev.zrxmaxlnx.fancymenu-profile'
    for marker in _NCLRCreateInstancePack _NCLRStageInstancePack _NCLRPackBackgroundIndex \
        '-[NCLRStore installInstancePack:stagedAt:]' '-[NCLRVersionsController importPackTapped]' \
        '-[NCLRVersionsController exportPackForVersion:compatibilityMode:]'; do
        grep -Fq -- "$marker" "$symbols"
    done
    for marker in nclr-pack.json menuBackgrounds faceOrder configFiles cubemap nclr.instance.importPack nclr.instance.exportPack nclr.instance.packCompatibilityMode; do
        grep -Fq -- "$marker" "$strings_file"
    done
    plutil -extract UTExportedTypeDeclarations xml1 -o - "$plist" | grep -Fq 'dev.zrxmaxlnx.nclrpack'
}
