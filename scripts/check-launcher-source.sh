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
if grep -Fq 'moreServerVersionsChanged:' "$MAIN_SOURCE" || [ "$MAIN_SOURCE" = "$ROOT/ios/main_l1.m" ]; then
    grep -Fq 'setenv("HORIZON_OLDER_SERVERS", NCLRMoreServerVersionsEnabled()' "$MAIN_SOURCE"
    grep -Fq '@selector(moreServerVersionsChanged:)' "$MAIN_SOURCE"
    grep -Fq 'control("moreServerVersions"' "$ROOT/ios/NCLRLauncherPageContent.swift"
    test -s "$ROOT/port/hzr-legacy/protocol/ids.bin"
fi
grep -q 'downloadSourceChanged:' "$MAIN_SOURCE"
grep -Fq 'static BOOL NCLRResourceMirrorEnabled(void)' "$MAIN_SOURCE"
grep -Fq 'return saved == nil ? YES : saved.boolValue;' "$MAIN_SOURCE"
grep -Fq 'BOOL mirror = NCLRResourceMirrorEnabled();' "$MAIN_SOURCE"
grep -Fq 'BOOL preferMirror = NCLRResourceMirrorEnabled();' "$MAIN_SOURCE"
grep -Fq 'preferredScreenEdgesDeferringSystemGestures' "$MAIN_SOURCE"
grep -Fq 'return UIRectEdgeBottom;' "$MAIN_SOURCE"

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
    test -s "$ROOT/ios/NCLRLauncherCache.swift"
    for unit in NCLRCommunitySession NCLRCommunityInbox NCLRCommunityViews NCLRProjectConversation; do
        test -s "$ROOT/ios/$unit.swift"
    done
    test -s "$ROOT/ios/NCLRDownloadCenter.h"
    test -s "$ROOT/ios/NCLRResourceCenter-Bridging.h"
    grep -Eq '@objc\(NCLRDownloadCenterController\)' "$ROOT/ios/NCLRDownloadCenter.swift"
    grep -Fq 'preferredScreenEdgesDeferringSystemGestures: UIRectEdge { .bottom }' "$ROOT/ios/NCLRDownloadCenter.swift"
    grep -Fq 'arrow.down.circle.fill' "$ROOT/ios/NCLRSidebar.swift"
    grep -Fq 'NCLRCommunityValidateResourceArchive' "$ROOT/ios/NCLRDownloadCenter.swift"
    grep -Fq 'NCLRLauncherCache.shared.responseCache' "$ROOT/ios/NCLRDownloadCenter.swift"
fi

if grep -Eq '^[[:space:]]*#[[:space:]]*import[[:space:]]*[<"]NCLRModCommunity[.]h[>"]' "$MAIN_SOURCE"; then
    test -s "$ROOT/ios/NCLRModCommunity.h"
    test -s "$ROOT/ios/NCLRModCommunity.m"
    test -s "$ROOT/ios/NCLRCommunityTransfer.h"
    test -s "$ROOT/ios/NCLRCommunityTransfer.m"
    grep -Fq 'NCLRCommunityNavigationController' "$ROOT/ios/NCLRModCommunity.m"
    grep -Fq 'preferredScreenEdgesDeferringSystemGestures' "$ROOT/ios/NCLRModCommunity.m"
    grep -Fq 'NCLRCommunityRegistryTransferTimeout = 90' "$ROOT/ios/NCLRCommunityTransfer.m"
    ! grep -Fq 'forHTTPHeaderField:@"Accept-Encoding"' "$ROOT/ios/NCLRCommunityTransfer.m"
fi

if grep -Eq '^[[:space:]]*#[[:space:]]*import[[:space:]]*[<"]NCLRMultiplayerRooms[.]h[>"]' "$MAIN_SOURCE"; then
    test -s "$ROOT/ios/NCLRMultiplayerRooms.h"
    test -s "$ROOT/ios/NCLRMultiplayerRoomsBridge.h"
    test -s "$ROOT/ios/NCLRMultiplayerRooms.swift"
    grep -Eq '@objc\(NCLRMultiplayerRoomsController\)' "$ROOT/ios/NCLRMultiplayerRooms.swift"
    grep -Fq 'NCLRRoomActivateHost' "$ROOT/ios/NCLRMultiplayerRooms.swift"
    grep -Fq 'NCLRRoomActivateGuest' "$ROOT/ios/NCLRMultiplayerRooms.swift"
    grep -Fq 'nclr.multiplayer.preflight' "$ROOT/ios/NCLRMultiplayerRooms.swift"
    grep -Fq 'nclr.multiplayer.superadmin.bypass' "$ROOT/ios/NCLRMultiplayerRooms.swift"
    grep -Fq 'HORIZON_ROOM_STATE_FILE' "$MAIN_SOURCE"
    grep -Fq 'NCLRRoomValidateLiveMods' "$MAIN_SOURCE"
    grep -Fq 'NCLRRoomSessionReset();' "$MAIN_SOURCE"
fi

if grep -Fq 'horizon_ios_convert_fabric_item' "$MAIN_SOURCE"; then
    # Temporary conversions must keep the .hmod suffix so NCLRLocalModInfo can read the manifest.
    grep -Fq 'NSUUID.UUID.UUIDString stringByAppendingPathExtension:@"hmod"' "$MAIN_SOURCE"
fi

if nclr_uses_swift_page_content "$MAIN_SOURCE"; then
    test -s "$ROOT/ios/NCLRLauncherPageContent.h"
    test -s "$ROOT/ios/NCLRLauncherPageContent.swift"
    test -s "$ROOT/ios/NCLRLocalLibrary.swift"
    test -s "$ROOT/ios/NCLRLocalLibrary.h"
    test -s "$ROOT/ios/NCLRHomeAppearance.swift"
    test -s "$ROOT/ios/NCLRLauncherNotices.swift"
    test -s "$ROOT/ios/NCLRLauncherCache.swift"
    for unit in NCLRSemanticCore NCLRModelSettings NCLRSemanticProgress NCLRConversionActivity NCLRSemanticReview; do
        test -s "$ROOT/ios/$unit.swift"
    done
    grep -Fq 'nclr.settings.model' "$ROOT/ios/NCLRLauncherPageContent.swift"
    grep -Fq 'nclr.settings.clearCache' "$ROOT/ios/NCLRLauncherPageContent.swift"
    grep -Fq 'fabric.model.fetch' "$ROOT/ios/NCLRModelSettings.swift"
    grep -Fq 'model.action("semantic"' "$ROOT/ios/NCLRLauncherPageContent.swift"
    grep -Fq 'horizon_ios_fabric_semantic' "$ROOT/ios/NCLRResourceCenter-Bridging.h"
    plutil -lint "$ROOT/ios/Info-launcher.plist" >/dev/null
    grep -Fq 'if page == "mods" || page == "pack"' "$ROOT/ios/NCLRLauncherPageContent.swift"
    grep -Fq 'model.action("delete", ["index": row.index, "id": row.id])' "$ROOT/ios/NCLRLauncherPageContent.swift"
    grep -Fq 'model.action("exportPack", ["compatibilityMode": packCompatibilityMode])' "$ROOT/ios/NCLRLauncherPageContent.swift"
    grep -Fq 'model.action("importPack", [:])' "$ROOT/ios/NCLRLauncherPageContent.swift"
    grep -Fq 'nclr.instance.gameMenu' "$ROOT/ios/NCLRLauncherPageContent.swift"
    grep -Fq 'nclr.menu.studio.open' "$ROOT/ios/NCLRGameMenu.swift"
    for marker in nclr.menu.studio.preview nclr.menu.studio.save nclr.menu.studio.inspector nclr.menu.studio.backgrounds; do
        grep -Fq "$marker" "$ROOT/ios/NCLRMenuStudio.swift"
    done
    grep -Fq 'nclr.menu.texture.slice' "$ROOT/ios/NCLRMenuInspector.swift"
    grep -Fq 'byTiling:' "$ROOT/ios/NCLRMenuTexture.swift"
    test -s "$ROOT/ios/NCLRMenuParallax.swift"
    for marker in 'parallax.track(' 'parallax.sample(' 'animateMenuParallax(' 'parallax.pause()'; do
        grep -Fq "$marker" "$ROOT/ios/NCLRMenuCanvas.swift"
    done
    grep -Fq 'customization/studio-fabric.json' "$ROOT/ios/NCLRMenuDocument.swift"
    grep -Fq 'customization/studio-fabric.json' "$ROOT/port/hzr-menu/src/studio.rs"
    grep -Fq 'fabric:NCLRStore.shared.javaNativeServer' "$MAIN_SOURCE"
    grep -Fq '@objc(configure:root:player:version:skin:fabric:)' "$ROOT/ios/NCLRMenuRuntime.swift"
    grep -Fq 'horizon_ios_menu_surface' "$ROOT/ios/NCLRMenuRuntime.swift"
    grep -Fq 'horizon_ios_set_menu_presenter(NCLRPrepareMenuSurface)' "$MAIN_SOURCE"
    grep -Fq '@objc(prepareSurface:inScene:)' "$ROOT/ios/NCLRMenuRuntime.swift"
    grep -Fq 'content.glassEffect(' "$ROOT/ios/NCLRMenuChrome.swift"
    grep -Fq 'shape.fill(.ultraThinMaterial)' "$ROOT/ios/NCLRMenuChrome.swift"
    grep -Fq 'PlayerSkin.add(' "$ROOT/ios/NCLRMenuMedia.swift"
    grep -Fq '[NCLRPlayerSkin addTo:' "$MAIN_SOURCE"
    grep -Fq '@objc(NCLRPlayerSkin)' "$ROOT/ios/NCLRMenuSkin.swift"
    grep -Fq '[NCLRMenuRuntime tick:' "$MAIN_SOURCE"
    grep -Fq 'GameMenuSettings(draft: gameMenu, presenter: model.presenter, instance: profile)' "$ROOT/ios/NCLRLauncherPageContent.swift"
    for marker in '"nclr.menu.import"' '"nclr.menu.importFolder"' 'draft.pick(.file,' 'draft.pick(.folder,' \
        'forOpeningContentTypes: [.item], asCopy: true' 'forOpeningContentTypes: [.folder], asCopy: false'; do
        grep -Fq "$marker" "$ROOT/ios/NCLRGameMenu.swift"
    done
    grep -Fq 'NCLRCommitGameMenu(home, menu)' "$MAIN_SOURCE"
    grep -Fq 'char *activeMenu = horizon_ios_game_menu(' "$MAIN_SOURCE"
    grep -Fq 'NCLRStore.shared.javaNativeServer ? "activate-fabric" : "activate",' "$MAIN_SOURCE"
    test -s "$ROOT/ios/NCLRInstancePack.h"
    test -s "$ROOT/ios/NCLRInstancePack.m"
    grep -Fq 'NCLRCreateInstancePack' "$MAIN_SOURCE"
    grep -Fq 'NCLRStageInstancePack' "$MAIN_SOURCE"
    grep -Fq 'NCLRLocalModInfo, NCLRReadGameMenu, error' "$MAIN_SOURCE"
    for marker in menuBackgrounds faceOrder configFiles NCLRPackBackgroundIndex 'absent isSubsetOfSet:optional'; do
        grep -Fq "$marker" "$ROOT/ios/NCLRInstancePack.m"
    done
    grep -Fq 'installInstancePack:info stagedAt:stage' "$MAIN_SOURCE"
    grep -Fq 'dev.zrxmaxlnx.nclrpack' "$ROOT/ios/Info-launcher.plist"
    grep -Fq -- '- (void)confirmDeleteOfFile:(NSString *)identifier atIndex:(NSInteger)index' "$MAIN_SOURCE"
    grep -Fq '[NSFileManager.defaultManager removeItemAtPath:path error:&problem]' "$MAIN_SOURCE"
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
        xcrun nm -U "${NCLR_SWIFT_OBJECTS[@]}" > "$OBJECT_DIR/swift-symbols.txt"
        grep -Eq '[[:space:]]_OBJC_CLASS_\$_NCLRSidebarController$' "$OBJECT_DIR/swift-symbols.txt"
        if nclr_uses_swift_page_content "$MAIN_SOURCE"; then
            grep -Fq '_OBJC_CLASS_$_NCLRLauncherPageContent' "$OBJECT_DIR/swift-symbols.txt"
            grep -Fq '_OBJC_CLASS_$_NCLRLauncherModalToolbar' "$OBJECT_DIR/swift-symbols.txt"
            grep -Fq '_OBJC_CLASS_$_NCLRSemanticReview' "$OBJECT_DIR/swift-symbols.txt"
            LC_ALL=C strings -a "${NCLR_SWIFT_OBJECTS[@]}" > "$OBJECT_DIR/swift-strings.txt"
            for marker in nclr.settings.model fabric.model.fetch fabric.model.structured; do
                grep -Fq "$marker" "$OBJECT_DIR/swift-strings.txt"
            done
            nclr_compile_conversion_widget "$OBJECT_DIR/NCLRConversion"
            xcrun lipo -verify_arch "$ARCH" "$OBJECT_DIR/NCLRConversion"
        fi
        if grep -Eq '^[[:space:]]*#[[:space:]]*import[[:space:]]*[<"]NCLRDownloadCenter[.]h[>"]' "$MAIN_SOURCE"; then
            grep -Eq '[[:space:]]_OBJC_CLASS_\$_NCLRDownloadCenterController$' "$OBJECT_DIR/swift-symbols.txt"
            grep -Eq '[[:space:]]_OBJC_CLASS_\$_NCLRCommunitySession$' "$OBJECT_DIR/swift-symbols.txt"
        fi
        if grep -Eq '^[[:space:]]*#[[:space:]]*import[[:space:]]*[<"]NCLRMultiplayerRooms[.]h[>"]' "$MAIN_SOURCE"; then
            grep -Eq '[[:space:]]_OBJC_CLASS_\$_NCLRMultiplayerRoomsController$' "$OBJECT_DIR/swift-symbols.txt"
        fi
    fi
    if grep -Eq '^[[:space:]]*#[[:space:]]*import[[:space:]]*[<"]NCLRModCommunity[.]h[>"]' "$MAIN_SOURCE"; then
        xcrun nm -U "$OBJECT_DIR/NCLRModCommunity.o" > "$OBJECT_DIR/community-symbols.txt"
        grep -Fq 'NCLRCommunityCoreRequest' "$OBJECT_DIR/community-symbols.txt"
        grep -Fq 'NCLRCommunityInstallStaged' "$OBJECT_DIR/community-symbols.txt"
        grep -Fq 'NCLRCommunityValidateResourceArchive' "$OBJECT_DIR/community-symbols.txt"
        xcrun nm -U "$OBJECT_DIR/NCLRCommunityTransfer.o" > "$OBJECT_DIR/community-transfer-symbols.txt"
        grep -Fq 'NCLRCommunityRegistryTransferTimeout' "$OBJECT_DIR/community-transfer-symbols.txt"
        grep -Fq 'OBJC_CLASS_$_NCLRCommunityTransfer' "$OBJECT_DIR/community-transfer-symbols.txt"
    fi
    printf 'UI object compilation passed: %s\n' "$IOS_TARGET"
fi

printf 'source check passed: %s\n' "$MAIN_SOURCE"
