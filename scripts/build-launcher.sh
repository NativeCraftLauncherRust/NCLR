#!/bin/bash
# Build the release launcher without losing track of which source and
# workspace changes produced the IPA.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
HORIZON_DIR="${HORIZON_DIR:-$ROOT/.local/horizon}"
TARGET_DIR="${CARGO_TARGET_DIR:-$HORIZON_DIR/target}"
# Ship the engine with thin LTO and one codegen unit; `fast` is for iteration.
PROFILE="${PROFILE:-release}"
MAIN_SOURCE="$ROOT/ios/main_l1.m"
BUILD_NUMBER="${BUILD_NUMBER:-$(date -u +%Y%m%d%H%M)}"
IPA_NAME="${IPA_NAME:-NCLR-unsigned.ipa}"
DIST_DIR="${DIST_DIR:-$ROOT/dist}"
BUILD_DIR="${BUILD_DIR:-$ROOT/build-nclr}"

source "$ROOT/scripts/ios-swift-support.sh"
nclr_configure_ios_toolchain

mkdir -p "$DIST_DIR"

cd "$ROOT"
bash scripts/check-launcher-source.sh "$MAIN_SOURCE"

if [ ! -f "$TARGET_DIR/$RUST_TARGET/$PROFILE/libhorizon_ios.a" ]; then
    echo "missing static library: $TARGET_DIR/$RUST_TARGET/$PROFILE/libhorizon_ios.a" >&2
    echo "prepare and build horizon-ios first" >&2
    exit 1
fi

HORIZON_DIR="$HORIZON_DIR" \
CARGO_TARGET_DIR="$TARGET_DIR" \
PROFILE="$PROFILE" \
MAIN_SOURCE="$MAIN_SOURCE" \
INFO_PLIST="$ROOT/ios/Info-launcher.plist" \
RESOURCE_DIR="" \
SHIP_BUNDLE="" \
APP_NAME=NCLR \
IPA_NAME="$IPA_NAME" \
BUILD_NUMBER="$BUILD_NUMBER" \
BUILD_DIR="$BUILD_DIR" \
DIST_DIR="$DIST_DIR" \
bash ios/build.sh

IPA="$DIST_DIR/$IPA_NAME"

MANIFEST="$DIST_DIR/${IPA_NAME%.ipa}.manifest.json"
python3 - "$ROOT" "$MAIN_SOURCE" "$IPA" "$MANIFEST" "$BUILD_NUMBER" "$PROFILE" "$IOS_TARGET" <<'PY'
import hashlib
import json
import subprocess
import sys
import zipfile
from datetime import datetime, timezone
from pathlib import Path

root = Path(sys.argv[1])
source = Path(sys.argv[2])
ipa = Path(sys.argv[3])
output = Path(sys.argv[4])
build_number = sys.argv[5]
profile = sys.argv[6]
ios_target = sys.argv[7]

def git(*args):
    return subprocess.check_output(["git", "-C", str(root), *args], text=True).strip()

digest = hashlib.sha256(ipa.read_bytes()).hexdigest()
sources = [
    source, root / "ios/NCLRSidebar.swift", root / "ios/NCLRSidebar.h",
    root / "ios/NCLRSkyIsland.mm", root / "ios/NCLRSkyIsland.h",
    root / "ios/NCLRHomeAppearance.swift",
    root / "ios/NCLRLauncherPageContent.swift", root / "ios/NCLRLauncherPageContent.h",
    root / "ios/NCLRSemanticCore.swift", root / "ios/NCLRSemanticProgress.swift",
    root / "ios/NCLRModelSettings.swift", root / "ios/NCLRSemanticReview.swift", root / "ios/NCLRConversionActivity.swift",
    root / "scripts/build-launcher.sh", root / "scripts/check-launcher-source.sh",
    root / "scripts/test-wasm-std.py", root / "tools/fabric/SemanticChecks.swift",
    root / "ios/NCLRDownloadCenter.swift", root / "ios/NCLRDownloadCenter.h",
    root / "ios/NCLRModCommunity.m", root / "ios/NCLRModCommunity.h",
    root / "ios/NCLRResourceCenter-Bridging.h", root / "ios/NCLRAnimatedCursor.h",
    root / "ios/NCLRResourceDownloader.m", root / "ios/NCLRResourceDownloader.h",
    root / "ios/Info-launcher.plist", root / "ios/NCLRG.icon/icon.json",
    root / "port/horizon-ios/Cargo.toml", root / "port/horizon-ios/src/lib.rs",
    root / "port/hzr-p2p/Cargo.toml",
    *sorted((root / "port/hzr-p2p/src").glob("*.rs")),
    root / "port/hzr-community/Cargo.toml", root / "port/hzr-community/src/lib.rs",
    root / "port/hzr-community/src/registry.rs", root / "port/hzr-community/src/package.rs",
    root / "ios/NCLRAccountSheets.swift", root / "ios/NCLRAccountSheets.h",
    root / "ios/NCLRAuthSession.m", root / "ios/NCLRAuthSession.h",
    root / "scripts/ios-swift-support.sh", root / "ios/build.sh",
    root / "ios/NCLRTouchpad.m", root / "ios/NCLRTouchpad.h",
    root / "scripts/prepare-horizon.sh", root / "patches/nclr-engine-2da1c007.patch",
    root / "patches/nclr-ios-launch-diagnostics.patch",
    root / "patches/nclr-mob-navigation-mode.patch",
    root / "patches/nclr-ios-terrain-memory.patch",
    root / "patches/nclr-custom-mob-controls.patch",
    root / "patches/nclr-placement-input.patch",
    root / "patches/nclr-block-tags.patch",
    root / "patches/nclr-startup-recovery.patch",
    root / "patches/nclr-legacy-waterlogging.patch",
    root / "patches/nclr-menu-pointer.patch",
    root / "patches/nclr-chat-keyboard.patch",
    root / "patches/nclr-chat-safe-area.patch",
    root / "patches/nclr-remote-mesh.patch",
    root / "patches/nclr-engine-performance.patch",
    root / "patches/nclr-resolution-recovery.patch",
    root / "patches/nclr-mob-break-and-placement.patch",
    root / "patches/nclr-recipe-viewer.patch",
    root / "patches/nclr-structure-bounds-api.patch",
    root / "patches/nclr-client-seed-api.patch",
    root / "patches/nclr-spawn-chunk-range-api.patch",
    root / "patches/nclr-tweakeroo-render-apis.patch",
    root / "patches/nclr-tweakeroo-tick-chat-apis.patch",
    root / "patches/nclr-tweakeroo-creative-flat-apis.patch",
    root / "patches/nclr-stack-size-past-99-api.patch",
    root / "patches/nclr-mod-parity.patch",
    root / "patches/nclr-abi1-observers.patch",
    root / "patches/nclr-native-ui-hooks.patch",
    root / "patches/nclr-mod-ui.patch", root / "ios/NCLRGlassFrame.m",
    root / "ios/NCLRModPanel.m",
    root / "patches/nclr-entity-skins.patch",
    root / "patches/nclr-ysm-animation.patch",
    root / "patches/nclr-ysm-effects.patch",
    root / "patches/nclr-ysm-language.patch",
    root / "patches/nclr-open-models.patch",
    root / "patches/nclr-model-picker.patch",
    root / "patches/nclr-model-preview.patch",
    root / "patches/nclr-ios-active-pacing.patch",
    root / "patches/nclr-frame-delivery.patch",
    root / "patches/nclr-engine-restart.patch",
    root / "patches/nclr-reglass.patch",
    root / "patches/nclr-shader-clarity.patch",
    root / "patches/nclr-shader-stability.patch",
    root / "patches/nclr-shader-motion.patch",
    root / "patches/nclr-shader-steady.patch",
    root / "patches/nclr-shader-detail.patch",
    root / "patches/nclr-shader-angle.patch",
    root / "patches/nclr-shader-flow.patch",
    root / "patches/nclr-mobile-guest-stack.patch",
    root / "patches/nclr-switcher-cycle.patch",
    root / "patches/nclr-wasm-call-budget.patch",
    root / "patches/nclr-mobile-performance.patch",
    root / "patches/nclr-frame-work.patch",
    root / "patches/nclr-relief.patch",
    root / "patches/nclr-smooth.patch",
    root / "patches/nclr-play.patch",
    root / "patches/nclr-metal-render.patch",
    root / "patches/nclr-render-reuse.patch",
    root / "patches/fabric-verified-catalog.patch",
    root / "patches/nclr-ios-main-stack.patch", root / "patches/nclr-virtual-cursor.patch",
    root / "patches/nclr-direct-touch-cursor.patch",
    root / "patches/nclr-keybinds-touch-preview.patch",
    root / "patches/nclr-animated-cursor.patch",
    root / "patches/nclr-keybinds-preview-render.patch",
    root / "patches/nclr-touch-coordinates.patch",
    root / "patches/nclr-joystick-safe-zone.patch",
    root / "patches/nclr-terrain-visibility.patch",
    root / "patches/nclr-terrain-guards.patch",
    root / "patches/nclr-framegen-performance.patch",
    root / "patches/nclr-ios-graphics-preferences.patch",
    root / "patches/nclr-ios-render-resume.patch", root / "patches/nclr-launcher-return.patch",
    root / "patches/nclr-game-loading.patch", root / "patches/nclr-menu-progress.patch",
    root / "patches/nclr-world-compat.patch",
    root / "patches/nclr-advancement-toasts.patch",
    root / "patches/nclr-clicked-commands.patch",
    root / "patches/nclr-book-prompt.patch",
    root / "patches/nclr-branding.patch", root / "scripts/brand-client.py",
    root / "ios/icons/NCLRMark.png",
    root / "scripts/check-applied-overlays.py", root / "patches/java-multiversion.patch",
    root / "patches/java-mod-storage.patch",
    root / "patches/fabric-mod-protocol.patch", root / "port/hzr-fabric/mod_protocol.rs",
    root / "patches/fabric-runtime-content.patch", root / "port/hzr-fabric/runtime.rs",
    root / "port/hzr-fabric/mod_protocol_tests.rs",
    root / "patches/fabric-screens.patch", root / "port/hzr-fabric/screens.rs",
    root / "patches/fabric-form-input.patch",
    root / "patches/fabric-block-behavior.patch", root / "port/hzr-fabric/behavior.rs",
    root / "port/hzr-export-models/src/vanilla-behavior-1.21.1.txt",
    root / "tools/fabric/behavior_abi.py",
    root / "patches/fabric-semantic.patch", root / "port/hzr-fabric/semantic.rs",
    root / "port/hzr-bytecode/src/lib.rs", root / "port/hzr-bytecode/src/flow.rs",
    root / "port/hzr-bytecode/src/mixin.rs",
    root / "port/hzr-export-models/src/vanilla-classes-1.21.1.txt",
    root / "port/hzr-export-models/src/semantic.rs", root / "tools/fabric/static_states.py",
    *sorted((root / "port/hzr-export-models/src/semantic").rglob("*.rs")),
    *sorted((root / "port/hzr-export-models/src/block_states").rglob("*.rs")),
    root / "port/hzr-export-models/src/screens.rs",
    root / "patches/fabric-block-states.patch", root / "port/hzr-fabric/states.rs",
    root / "patches/fabric-state-layouts.patch", root / "port/hzr-fabric/layouts.rs",
    root / "port/hzr-fabric/local_states.rs", root / "port/hzr-export-models/src/vanilla-symbols-1.21.1.txt",
    root / "port/hzr-fabric/state_decl.rs",
    root / "port/hzr-fabric/vanilla-states-1.21.1.txt", root / "port/hzr-fabric/nested.rs",
    root / "port/hzr-export-models/src/block_states.rs", root / "tools/fabric/StateReport.java",
    root / "tools/fabric/state_report.py", root / "tools/fabric/gen_timezone_data.py",
    root / "patches/fabric-passive-namespaces.patch", root / "port/hzr-fabric/wire-1.21.1.txt",
    root / "scripts/generate-fabric-wire-names.py",
    root / "patches/fabric-registry.patch", root / "port/hzr-fabric/registry.rs", root / "port/hzr-fabric/assets.rs",
    root / "patches/polymer-tabs.patch", root / "port/hzr-fabric/polymer.rs",
    root / "patches/fabric-items.patch", root / "port/hzr-fabric/mod.rs",
    root / "patches/fabric-content.patch", root / "port/hzr-fabric/adapt.rs", root / "port/hzr-export-models/src/content.rs",
    root / "port/hzr-export/src/models.rs", root / "port/hzr-export/src/mod_layers.rs",
    root / "port/hzr-bytecode/src/classfile.rs", root / "port/hzr-export-models/src/components.rs",
    root / "port/hzr-export-models/src/lib.rs", root / "port/hzr-export-models/Cargo.toml",
    root / "tools/fabric/game.rs", root / "tools/fabric/loopback.py",
    root / "tools/fabric/dynamic_menu.py", root / "tools/fabric/registry_order.py",
    root / "tools/fabric/fixtures/ParcelDesk.java", root / "tools/fabric/fixtures/ParcelClient.java",
    root / "scripts/verify-launcher-ipa.sh",
    *sorted(path for path in (root / "port/hzr-java-runtime/src").rglob("*.rs")),
    root / "port/hzr-java-runtime/src/timezone_names.bin",
    root / "port/hzr-fabric/game_runtime.rs",
    *sorted(path for path in (root / "port/hzr-fabric/runtime").rglob("*.rs")),
    *sorted(path for path in (root / "port/hzr-fabric-runtime/src").rglob("*.rs")),
    root / "port/hzr-java-runtime/Cargo.toml", root / "port/hzr-fabric-runtime/Cargo.toml",
    root / "scripts/check-multiversion-engine.py",
    root / "tools/multiversion/MIT-minecraft-data.txt",
    root / "tools/multiversion/game.rs", root / "tools/multiversion/acceptance.rs",
    *sorted(path for path in (root / "port/hzr-legacy").rglob("*") if path.suffix in (".rs", ".bin")),
    root / "ios/NCLRResourceDownloader.m", root / "ios/NCLRResourceDownloader.h",
    root / "assets/bedrock-touch/custom_button.png",
    root / "assets/cursor/dot.png", root / "assets/cursor/arrow.png",
    root / "ios/compile-app-icon.sh", root / "ios/icons/BrandIcon.png",
    root / "ios/icons/BrandIconDark.png", root / "ios/NCLRMint.wav",
    root / "ios/icons/NCLRDefaultSteve.png",
    root / "patches/fabric-state-26-3.patch",
    root / "patches/fabric-surface-use.patch",
    root / "patches/nclr-portal-lan-api.patch",
    root / "patches/nclr-lan-login-mode-pin.patch",
    root / "patches/nclr-legacy-linux-std.patch",
    root / "patches/nclr-mod-content-extensions.patch",
    root / "patches/nclr-sift-mod-api.patch",
    root / "patches/fabric-placement-models.patch", root / "port/hzr-fabric/inheritance.rs",
]
with zipfile.ZipFile(ipa) as archive:
    names = [name for name in archive.namelist() if name.startswith("Payload/") and name.endswith(".app/nclr-build.json")]
    if len(names) != 1:
        raise SystemExit("expected one engine build identity in IPA")
    engine_build = json.loads(archive.read(names[0]))
manifest = {
    "wasm_runtime_check": json.loads(output.read_text())["wasm_runtime_check"],
    "engine": engine_build,
    "ipa": ipa.name,
    "sha256": digest,
    "source": str(source.relative_to(root)),
    "source_sha256": {
        str(path.relative_to(root)): hashlib.sha256(path.read_bytes()).hexdigest()
        for path in sources
    },
    "ios_target": ios_target,
    "profile": profile,
    "build_number": build_number,
    "commit": git("rev-parse", "HEAD"),
    "dirty": bool(git("status", "--porcelain")),
    "worktree": git("status", "--porcelain"),
    "built_at": datetime.now(timezone.utc).isoformat(),
    "feature_download_concurrency": True,
}
output.write_text(json.dumps(manifest, ensure_ascii=False, indent=2) + "\n")
print(f"manifest: {output}")
PY
