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
    mkdir -p "$objects"

    IOS_OBJECTS=("$objects/main.o")
    IOS_LINKER=(xcrun --sdk "$SDK_NAME" clang -target "$IOS_TARGET" -isysroot "$SDK")

    if nclr_uses_swift_sidebar "$source"; then
        # Library compilation supplies @objc symbols alongside Objective-C main.
        local swift_sources=("$ROOT/ios/NCLRSidebar.swift")
        if nclr_uses_swift_page_content "$source"; then
            swift_sources+=("$ROOT/ios/NCLRLauncherPageContent.swift")
        fi
        if grep -Fq '#import "NCLRAccountSheets.h"' "$source"; then
            swift_sources+=("$ROOT/ios/NCLRAccountSheets.swift")
        fi
        if grep -Fq '#import "NCLRDownloadCenter.h"' "$source"; then
            swift_sources+=("$ROOT/ios/NCLRDownloadCenter.swift")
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

    if grep -Fq '#import "NCLRJavaDependencies.h"' "$source"; then
        xcrun --sdk "$SDK_NAME" clang \
            -target "$IOS_TARGET" -isysroot "$SDK" \
            -fobjc-arc -O2 -I "$ROOT/ios" \
            -c "$ROOT/ios/NCLRJavaDependencies.m" -o "$objects/NCLRJavaDependencies.o"
        IOS_OBJECTS+=("$objects/NCLRJavaDependencies.o")
    fi

    if grep -Fq '#import "NCLRJavaMods.h"' "$source"; then
        xcrun --sdk "$SDK_NAME" clang \
            -target "$IOS_TARGET" -isysroot "$SDK" \
            -fobjc-arc -O2 -I "$ROOT/ios" \
            -c "$ROOT/ios/NCLRJavaMods.m" -o "$objects/NCLRJavaMods.o"
        IOS_OBJECTS+=("$objects/NCLRJavaMods.o")
        IOS_LINKER+=(-lz)
    fi

    if grep -Fq '#import "NCLRJavaRuntime.h"' "$source"; then
        local JAVA_RUNTIME_ARGS=(-I "$ROOT/ios")
        if [ -n "${NCLR_JAVA_RUNTIME_BUILD:-}" ]; then
            if [ "$SDK_NAME/$ARCH" != iphoneos/arm64 ]; then
                echo 'The OpenJDK Zero build targets iOS ARM64 devices.' >&2
                return 1
            fi
            local JAVA_INCLUDE="$NCLR_JAVA_RUNTIME_BUILD/jdk/include"
            local JAVA_IOS_INCLUDE="$JAVA_INCLUDE/ios"
            test -f "$JAVA_INCLUDE/jni.h"
            JAVA_RUNTIME_ARGS+=(-DNCLR_JAVA_RUNTIME_ENABLED=1 -I "$JAVA_INCLUDE" -I "$JAVA_IOS_INCLUDE")
        fi
        xcrun --sdk "$SDK_NAME" clang \
            -target "$IOS_TARGET" -isysroot "$SDK" \
            -fobjc-arc -O2 "${JAVA_RUNTIME_ARGS[@]}" \
            -c "$ROOT/ios/NCLRJavaRuntime.m" -o "$objects/NCLRJavaRuntime.o"
        IOS_OBJECTS+=("$objects/NCLRJavaRuntime.o")
        if [ -n "${NCLR_JAVA_RUNTIME_BUILD:-}" ]; then
            local JAVA_LIB="$NCLR_JAVA_RUNTIME_BUILD/images/static-libs/lib"
            local JAVA_FFI="${NCLR_JAVA_LIBFFI:-}"
            test -f "$JAVA_LIB/zero/libjvm.a"
            test -f "$JAVA_LIB/libjava.a"
            test -f "$JAVA_LIB/libzip.a"
            test -f "$JAVA_LIB/libnet.a"
            test -f "$JAVA_LIB/libnio.a"
            test -f "$JAVA_LIB/libjimage.a"
            test -f "$JAVA_LIB/libmanagement.a"
            test -f "$JAVA_LIB/libverify.a"
            test -f "$JAVA_FFI"
            IOS_LINKER+=(
                -Xlinker -force_load -Xlinker "$JAVA_LIB/zero/libjvm.a"
                -Xlinker -force_load -Xlinker "$JAVA_LIB/libjava.a"
                -Xlinker -force_load -Xlinker "$JAVA_LIB/libzip.a"
                -Xlinker -force_load -Xlinker "$JAVA_LIB/libnet.a"
                -Xlinker -force_load -Xlinker "$JAVA_LIB/libnio.a"
                -Xlinker -force_load -Xlinker "$JAVA_LIB/libjimage.a"
                -Xlinker -force_load -Xlinker "$JAVA_LIB/libmanagement.a"
                # HotSpot loads VerifyClassForMajorVersion by name from the process; a
                # statically linked runtime without it throws "Could not link verifier".
                -Xlinker -force_load -Xlinker "$JAVA_LIB/libverify.a"
                "$JAVA_FFI" -lc++ -Xlinker -export_dynamic
            )
        fi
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
        -c "$source" -o "$objects/main.o"
}

nclr_stage_touchpad_resources() {
    local source="$1"
    local app="$2"
    if nclr_uses_touchpad_layout "$source"; then
        # Finder metadata on imported artwork cannot be signed in an iOS bundle.
        cp -RX "$ROOT/assets/bedrock-touch" "$app/touchpad-assets"
    fi
}

nclr_stage_java_runtime() {
    local source="$1" app="$2"
    if [ -z "${NCLR_JAVA_RUNTIME_BUILD:-}" ]; then
        return 0
    fi
    if ! grep -Fq '#import "NCLRJavaRuntime.h"' "$source"; then
        echo 'The selected launcher entry does not support the embedded Java runtime.' >&2
        return 1
    fi
    local host_jdk="${NCLR_JAVA_HOST_HOME:-}"
    test -n "$host_jdk"
    python3 "$ROOT/scripts/stage-java-runtime.py" \
        --jdk-build "$NCLR_JAVA_RUNTIME_BUILD" \
        --host-jdk "$host_jdk" \
        --app "$app"
    # The bridge classpath's game libraries: pinned here, downloaded and checked on
    # the device from the official URLs (scripts/java-mod-libraries.json).
    cp "$ROOT/scripts/java-mod-libraries.json" "$app/java-runtime/game-libraries.json"
    # Fabric Loader, its libraries and Fabric API: staged so the device never downloads
    # them, and on the JVM's class path from the first class.
    if grep -Fq '#import "NCLRJavaDependencies.h"' "$source"; then
        test -n "${NCLR_JAVA_FABRIC_LIBS:?Path to the pinned Fabric Loader libraries is required}"
        test -n "${NCLR_JAVA_FABRIC_API:?Path to the pinned Fabric API JAR is required}"
        test -n "${NCLR_JAVA_BRIDGE_JAR:?Path to the Rust bridge JAR is required}"
    fi
    if [ -n "${NCLR_JAVA_FABRIC_LIBS:-}" ]; then
        test -d "$NCLR_JAVA_FABRIC_LIBS"
        mkdir -p "$app/java-runtime/lib"
        cp "$NCLR_JAVA_FABRIC_LIBS"/*.jar "$app/java-runtime/lib/"
    fi
    # Fabric API is a mod, not a class-path library: it goes where the bridge finds it.
    if [ -n "${NCLR_JAVA_FABRIC_API:-}" ]; then
        test -f "$NCLR_JAVA_FABRIC_API"
        mkdir -p "$app/java-runtime/fabric-api"
        cp "$NCLR_JAVA_FABRIC_API" "$app/java-runtime/fabric-api/"
    fi
    # The bridge's own classes (FabricBoot, the natives' Java side): the shell creates the
    # JVM before Fabric runs, so this jar must be on the class path from the first class.
    if [ -n "${NCLR_JAVA_BRIDGE_JAR:-}" ]; then
        test -f "$NCLR_JAVA_BRIDGE_JAR"
        cp "$NCLR_JAVA_BRIDGE_JAR" "$app/java-runtime/lib/horizon-bridge.jar"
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
