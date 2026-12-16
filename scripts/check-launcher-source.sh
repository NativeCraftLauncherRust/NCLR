#!/bin/bash
# Verify the complete launcher's source and optionally compile its UI objects.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
COMPILE=0
if [ "${1:-}" = --compile ]; then
    COMPILE=1
    shift
fi
MAIN_SOURCE="${1:-$ROOT/ios/main_l1.m}"
if [ "$#" -gt 1 ]; then
    echo 'usage: check-launcher-source.sh [--compile] [source]' >&2
    exit 1
fi
source "$ROOT/scripts/ios-swift-support.sh"

test -f "$MAIN_SOURCE"

if grep -Eq '^[[:space:]]*#[[:space:]]*import[[:space:]]*["]NCLRAuthSession[.]h["]' "$MAIN_SOURCE"; then
    test -s "$ROOT/ios/NCLRAuthSession.h"
    test -s "$ROOT/ios/NCLRAuthSession.m"
fi

grep -q 'initWithConcurrency:concurrency' "$MAIN_SOURCE"
grep -q 'downloadConcurrencyChanged:' "$MAIN_SOURCE"
grep -q 'downloadSourceChanged:' "$MAIN_SOURCE"

if nclr_uses_swift_sidebar "$MAIN_SOURCE"; then
    test -s "$ROOT/ios/NCLRSidebar.swift"
    test -s "$ROOT/ios/NCLRSidebar.h"
    grep -Eq '^[[:space:]]*#[[:space:]]*import[[:space:]]*[<"]NCLRSidebar[.]h[>"]' "$MAIN_SOURCE"
    grep -Eq '^[[:space:]]*import[[:space:]]+SwiftUI([[:space:]]|$)' "$ROOT/ios/NCLRSidebar.swift"
    grep -Eq '@interface[[:space:]]+NCLRSidebarController([[:space:]:]|$)' "$ROOT/ios/NCLRSidebar.h"
    grep -Eq '@objc\(NCLRSidebarController\)' "$ROOT/ios/NCLRSidebar.swift"
fi

if grep -Eq '^[[:space:]]*#[[:space:]]*import[[:space:]]*[<"]NCLRDownloadCenter[.]h[>"]' "$MAIN_SOURCE"; then
    test -s "$ROOT/ios/NCLRDownloadCenter.swift"
    test -s "$ROOT/ios/NCLRDownloadCenter.h"
    test -s "$ROOT/ios/NCLRResourceCenter-Bridging.h"
    grep -Eq '@objc\(NCLRDownloadCenterController\)' "$ROOT/ios/NCLRDownloadCenter.swift"
    grep -Fq 'arrow.down.circle.fill' "$ROOT/ios/NCLRSidebar.swift"
    grep -Fq 'NCLRCommunityValidateResourceArchive' "$ROOT/ios/NCLRDownloadCenter.swift"
fi

if grep -Eq '^[[:space:]]*#[[:space:]]*import[[:space:]]*[<"]NCLRModCommunity[.]h[>"]' "$MAIN_SOURCE"; then
    test -s "$ROOT/ios/NCLRModCommunity.h"
    test -s "$ROOT/ios/NCLRModCommunity.m"
fi

if nclr_uses_swift_page_content "$MAIN_SOURCE"; then
    test -s "$ROOT/ios/NCLRLauncherPageContent.h"
    test -s "$ROOT/ios/NCLRLauncherPageContent.swift"
    test -s "$ROOT/ios/NCLRHomeAppearance.swift"
fi

if nclr_uses_touchpad_layout "$MAIN_SOURCE"; then
    test -s "$ROOT/ios/NCLRTouchpad.m"
    test -s "$ROOT/ios/NCLRTouchpad.h"
    test -s "$ROOT/assets/bedrock-touch/custom_button.png"
    test -s "$ROOT/assets/bedrock-touch/native_so/keyboard.png"
    test -s "$ROOT/assets/bedrock-touch/native_so/esc.png"
    test -s "$ROOT/assets/bedrock-touch/native_so/esc_pressed.png"
fi

if grep -Eq '^[[:space:]]*#[[:space:]]*import[[:space:]]*["]NCLRKeyMouseSynthHost[.]h["]' "$MAIN_SOURCE"; then
    for name in NCLRKeyMouseSynth.h NCLRKeyMouseSynth.m \
                NCLRKeyMouseSynthView.h NCLRKeyMouseSynthView.m \
                NCLRKeyMouseSynthHost.h NCLRKeyMouseSynthHost.m; do
        test -s "$ROOT/ios/$name"
    done
    test -s "$ROOT/tests/test_keymouse_synth.m"
fi

if [ "$COMPILE" = 1 ]; then
    nclr_configure_ios_toolchain
    OBJECT_DIR="$(mktemp -d "${TMPDIR:-/tmp}/nclr-source-check.XXXXXX")"
    trap 'rm -rf "$OBJECT_DIR"' EXIT
    nclr_compile_ios_sources "$MAIN_SOURCE" "$OBJECT_DIR"
    if grep -Eq '^[[:space:]]*#[[:space:]]*import[[:space:]]*["]NCLRAuthSession[.]h["]' "$MAIN_SOURCE"; then
        xcrun nm -m "$OBJECT_DIR/NCLRAuthSession.o" > "$OBJECT_DIR/auth-symbols.txt"
        grep -Fq -- '-[NCLRAuthSession renewWithRefreshToken:clientId:preserveTokens:completion:]' "$OBJECT_DIR/auth-symbols.txt"
        grep -Fq -- '-[NCLRAuthSession exchangeMicrosoftAccessToken:completion:]' "$OBJECT_DIR/auth-symbols.txt"
        xcrun nm -m "$OBJECT_DIR/main.o" > "$OBJECT_DIR/account-symbols.txt"
        grep -Fq -- '-[NCLRAuth refreshAccount:completion:]' "$OBJECT_DIR/account-symbols.txt"
        grep -Fq -- '-[NCLRAuth storeSession:refreshToken:]' "$OBJECT_DIR/account-symbols.txt"
    fi
    if nclr_uses_swift_sidebar "$MAIN_SOURCE"; then
        xcrun nm -U "$OBJECT_DIR/NCLRSidebar.o" > "$OBJECT_DIR/swift-symbols.txt"
        grep -Eq '[[:space:]]_OBJC_CLASS_\$_NCLRSidebarController$' "$OBJECT_DIR/swift-symbols.txt"
        if nclr_uses_swift_page_content "$MAIN_SOURCE"; then
            grep -Fq '_OBJC_CLASS_$_NCLRLauncherPageContent' "$OBJECT_DIR/swift-symbols.txt"
            grep -Fq '_OBJC_CLASS_$_NCLRLauncherModalToolbar' "$OBJECT_DIR/swift-symbols.txt"
        fi
        if grep -Eq '^[[:space:]]*#[[:space:]]*import[[:space:]]*[<"]NCLRDownloadCenter[.]h[>"]' "$MAIN_SOURCE"; then
            grep -Eq '[[:space:]]_OBJC_CLASS_\$_NCLRDownloadCenterController$' "$OBJECT_DIR/swift-symbols.txt"
        fi
    fi
    if grep -Eq '^[[:space:]]*#[[:space:]]*import[[:space:]]*[<"]NCLRModCommunity[.]h[>"]' "$MAIN_SOURCE"; then
        xcrun nm -U "$OBJECT_DIR/NCLRModCommunity.o" > "$OBJECT_DIR/community-symbols.txt"
        grep -Fq 'NCLRCommunityCoreRequest' "$OBJECT_DIR/community-symbols.txt"
        grep -Fq 'NCLRCommunityInstallStaged' "$OBJECT_DIR/community-symbols.txt"
        grep -Fq 'NCLRCommunityValidateResourceArchive' "$OBJECT_DIR/community-symbols.txt"
    fi
    printf 'UI object compilation passed: %s\n' "$IOS_TARGET"
fi

printf 'source check passed: %s\n' "$MAIN_SOURCE"
