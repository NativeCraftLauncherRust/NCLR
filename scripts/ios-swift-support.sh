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

nclr_compile_ios_sources() {
    local source="$1"
    local objects="$2"
    local single="${NCLR_SINGLE_CORE:-0}"
    mkdir -p "$objects"

    xcrun --sdk "$SDK_NAME" clang -target "$IOS_TARGET" -isysroot "$SDK" \
        -fobjc-arc -O2 -c "$ROOT/ios/NCLRGlassFrame.m" -o "$objects/NCLRGlassFrame.o"
    xcrun --sdk "$SDK_NAME" clang -target "$IOS_TARGET" -isysroot "$SDK" \
        -fobjc-arc -O2 -c "$ROOT/ios/NCLRModPanel.m" -o "$objects/NCLRModPanel.o"
    IOS_OBJECTS=("$objects/main.o" "$objects/NCLRGlassFrame.o" "$objects/NCLRModPanel.o")
    IOS_LINKER=(xcrun --sdk "$SDK_NAME" clang -target "$IOS_TARGET" -isysroot "$SDK")

    if nclr_uses_swift_sidebar "$source"; then
        # Library compilation supplies @objc symbols alongside Objective-C main.
        local swift_sources=("$ROOT/ios/NCLRSidebar.swift")
        if nclr_uses_swift_page_content "$source"; then
            swift_sources+=("$ROOT/ios/NCLRLauncherPageContent.swift" "$ROOT/ios/NCLRHomeAppearance.swift")
        fi
        if grep -Fq '#import "NCLRAccountSheets.h"' "$source"; then
            swift_sources+=("$ROOT/ios/NCLRAccountSheets.swift")
        fi
        if grep -Fq '#import "NCLRDownloadCenter.h"' "$source"; then
            swift_sources+=("$ROOT/ios/NCLRDownloadCenter.swift" "$ROOT/ios/NCLRVersionPacks.swift")
        fi
        xcrun --sdk "$SDK_NAME" swiftc \
            -sdk "$SDK" -target "$IOS_TARGET" \
            -swift-version 5 -parse-as-library -module-name NCLRSidebar \
            -module-cache-path "${NCLR_MODULE_CACHE:-$objects/ModuleCache}" \
            -O -whole-module-optimization -import-objc-header "$ROOT/ios/NCLRResourceCenter-Bridging.h" -emit-object \
            "${swift_sources[@]}" -o "$objects/NCLRSidebar.o"
        IOS_OBJECTS+=("$objects/NCLRSidebar.o")
        # The Swift driver supplies SDK overlays and runtime compatibility libs.
        IOS_LINKER=(xcrun --sdk "$SDK_NAME" swiftc -sdk "$SDK" -target "$IOS_TARGET")
    fi

    if grep -Fq '#import "NCLRSkyIsland.h"' "$source"; then
        xcrun --sdk "$SDK_NAME" clang++ -target "$IOS_TARGET" -isysroot "$SDK" \
            -fobjc-arc -std=c++17 -O3 -c "$ROOT/ios/NCLRSkyIsland.mm" -o "$objects/NCLRSkyIsland.o"
        IOS_OBJECTS+=("$objects/NCLRSkyIsland.o")
        IOS_LINKER+=(-lc++ -lz)
    fi

    if grep -Eq '^[[:space:]]*#[[:space:]]*import[[:space:]]+"NCLRResourceDownloader[.]h"' "$source"; then
        xcrun --sdk "$SDK_NAME" clang \
            -target "$IOS_TARGET" -isysroot "$SDK" \
            -fobjc-arc -O2 -I "$ROOT/ios" \
            -c "$ROOT/ios/NCLRResourceDownloader.m" -o "$objects/NCLRResourceDownloader.o"
        IOS_OBJECTS+=("$objects/NCLRResourceDownloader.o")
    fi

    if grep -Eq '^[[:space:]]*#[[:space:]]*import[[:space:]]*[<"]NCLRModCommunity[.]h[>"]' "$source"; then
        xcrun --sdk "$SDK_NAME" clang \
            -target "$IOS_TARGET" -isysroot "$SDK" \
            -fobjc-arc -O2 -I "$ROOT/ios" \
            -c "$ROOT/ios/NCLRModCommunity.m" -o "$objects/NCLRModCommunity.o"
        IOS_OBJECTS+=("$objects/NCLRModCommunity.o")
    fi

    if nclr_uses_touchpad_layout "$source"; then
        xcrun --sdk "$SDK_NAME" clang \
            -target "$IOS_TARGET" -isysroot "$SDK" \
            -fobjc-arc -O2 -I "$ROOT/ios" \
            -c "$ROOT/ios/NCLRTouchpad.m" -o "$objects/NCLRTouchpad.o"
        IOS_OBJECTS+=("$objects/NCLRTouchpad.o")
    fi

    if grep -Eq '^[[:space:]]*#[[:space:]]*import[[:space:]]*["]NCLRAuthSession[.]h["]' "$source"; then
        xcrun --sdk "$SDK_NAME" clang \
            -target "$IOS_TARGET" -isysroot "$SDK" \
            -fobjc-arc -O2 -I "$ROOT/ios" \
            -c "$ROOT/ios/NCLRAuthSession.m" -o "$objects/NCLRAuthSession.o"
        IOS_OBJECTS+=("$objects/NCLRAuthSession.o")
    fi

    xcrun --sdk "$SDK_NAME" clang \
        -target "$IOS_TARGET" -isysroot "$SDK" \
        -fobjc-arc -O2 -I "$ROOT/ios" \
        -DNCLR_SINGLE_CORE="$single" -c "$source" -o "$objects/main.o"
}

nclr_stage_touchpad_resources() {
    local source="$1"
    local app="$2"
    if nclr_uses_touchpad_layout "$source"; then
        # Finder metadata on imported artwork cannot be signed in an iOS bundle.
        cp -RX "$ROOT/assets/bedrock-touch" "$app/touchpad-assets"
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
