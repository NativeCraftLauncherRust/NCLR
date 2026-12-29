#!/bin/bash
# Extract the pinned upstream Horizon, overlay NCLR's iOS port crates and
# winit fork, then apply the NCLR engine delta for that base. The base
# engine patch also carries the complete NclRf ABI 1 layer, so
# `scripts/apply-nclrf.py` is no longer run on this branch.
#
# Inputs:
#   HORIZON_DIR  upstream checkout (default: sibling ../horizon)
set -euxo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
HORIZON_DIR="${HORIZON_DIR:-$ROOT/../horizon}"
PIN="2da1c007d805b4090fc10812762944a3d1a59667"

ARCHIVE_PARTS="$ROOT/vendor/horizon-2da1c007.tar.gz"
fresh=false
if [ ! -d "$HORIZON_DIR/crates/horizon-core" ]; then
    fresh=true
    rm -rf "$HORIZON_DIR"
    mkdir -p "$HORIZON_DIR"
    cat "$ARCHIVE_PARTS".?? | tar -xzf - -C "$HORIZON_DIR" --strip-components=1
fi

# Stop Git discovery at the parent so vendor trees inside this checkout are
# patched relative to Horizon even when they do not have their own .git.
HORIZON_DIR="$(cd "$HORIZON_DIR" && pwd -P)"
apply_horizon_patch() {
    (cd "$HORIZON_DIR" && GIT_CEILING_DIRECTORIES="$(dirname "$HORIZON_DIR")" git apply --unidiff-zero "$@")
}

# The port crate plus the four crates it depends on.
rm -rf "$HORIZON_DIR/crates/horizon-ios"
cp -R "$ROOT/port/horizon-ios" "$HORIZON_DIR/crates/horizon-ios"

for crate in nclr-voice hzr-p2p hzr-pack hzr-fetch hzr-device hzr-download hzr-community hzr-bytecode hzr-java-runtime hzr-fabric-runtime hzr-export \
    hzr-export-behaviour hzr-export-blocks hzr-export-commands hzr-export-creative \
    hzr-export-entity hzr-export-gameplay hzr-export-items hzr-export-legacy hzr-export-mob \
    hzr-export-models hzr-export-registries hzr-export-render hzr-export-shapes \
    hzr-export-structure hzr-export-world hzr-legacy-runtime; do
    rm -rf "$HORIZON_DIR/crates/$crate"
    # Do not embed a developer's Cargo build cache in a prepared source tree.
    mkdir -p "$HORIZON_DIR/crates/$crate"
    (cd "$ROOT/port/$crate" && tar --exclude='./target' -cf - .) | tar -xf - -C "$HORIZON_DIR/crates/$crate"
done

# The patched winit carries the UIScene adoption and the late-start path that
# lets the launcher call UIApplicationMain first and start the engine on tap.
rm -rf "$HORIZON_DIR/third_party/winit"
cp -R "$ROOT/port/winit" "$HORIZON_DIR/third_party/winit"

python3 - "$HORIZON_DIR" <<'PY'
import sys
from pathlib import Path

root = Path(sys.argv[1])
members = ["horizon-ios", "nclr-voice", "hzr-p2p", "hzr-pack", "hzr-fetch", "hzr-device", "hzr-download",
           "hzr-community", "hzr-bytecode", "hzr-java-runtime", "hzr-fabric-runtime", "hzr-export", "hzr-export-behaviour", "hzr-export-blocks",
           "hzr-export-commands", "hzr-export-creative", "hzr-export-entity",
           "hzr-export-gameplay", "hzr-export-items", "hzr-export-legacy", "hzr-export-mob",
           "hzr-export-models", "hzr-export-registries", "hzr-export-render",
           "hzr-export-shapes", "hzr-export-structure", "hzr-export-world", "hzr-legacy-runtime"]

# Each crate ships with a standalone `[workspace]` so it can be tested on its
# own; inside Horizon it has to join the parent workspace instead.
for crate in members:
    manifest = root / "crates" / crate / "Cargo.toml"
    lines = manifest.read_text().splitlines()
    kept = [line for line in lines if line.strip() != "[workspace]"]
    manifest.write_text("\n".join(kept).rstrip() + "\n")

workspace = root / "Cargo.toml"
text = workspace.read_text()
for crate in members:
    marker = f'"crates/{crate}"'
    if marker not in text:
        text = text.replace("members = [", "members = [\n    " + marker + ",", 1)
# NclRf's engine API crate sits at the repository root, not under `crates/`.
for relative in ("nclrf/engine-api",):
    marker = f'"{relative}"'
    if marker not in text:
        text = text.replace("members = [", "members = [\n    " + marker + ",", 1)
if "[patch.crates-io]" not in text:
    text = text.rstrip() + '\n\n[patch.crates-io]\nwinit = { path = "third_party/winit" }\n'
elif 'winit = { path = "third_party/winit" }' not in text:
    text = text.replace(
        "[patch.crates-io]",
        '[patch.crates-io]\nwinit = { path = "third_party/winit" }',
        1,
    )
workspace.write_text(text)
PY

# Apply the NCLR engine delta for this pinned upstream. The port crates,
# winit and their assets were overlaid above; the delta excludes those
# paths and the generated workspace manifest.
# Keep this in lockstep with the reverse order in test-wasm-std.py.
overlays=(
    nclr-engine-2da1c007
    java-multiversion
    nclr-ios-launch-diagnostics
    nclr-mob-navigation-mode
    fabric-items
    polymer-tabs
    fabric-registry
    java-mod-storage
    fabric-block-states
    fabric-screens
    fabric-mod-protocol
    fabric-runtime-content
    nclr-ios-terrain-memory
    nclr-custom-mob-controls
    nclr-placement-input
    nclr-block-tags
    nclr-startup-recovery
    nclr-legacy-waterlogging
    nclr-menu-pointer
    nclr-chat-keyboard
    nclr-mobile-guest-stack
    nclr-switcher-cycle
    nclr-wasm-call-budget
    nclr-ios-main-stack
    java-native-profiles
    fabric-passive-namespaces
    fabric-state-layouts
    nclr-virtual-cursor
    nclr-direct-touch-cursor
    nclr-keybinds-touch-preview
    nclr-animated-cursor
    nclr-keybinds-preview-render
    nclr-terrain-visibility
    nclr-terrain-guards
    nclr-entity-passenger-api
    nclr-framegen-performance
    nclr-ios-graphics-preferences
    nclr-ios-render-resume
    nclr-game-loading
    nclr-branding
    nclr-advancement-toasts
    nclr-clicked-commands
    nclr-book-prompt
    nclr-menu-progress
    nclr-world-compat
    nclr-chat-safe-area
    nclr-remote-mesh
    nclr-launcher-return
    nclr-mob-break-and-placement
    nclr-recipe-viewer
    nclr-entity-skins
    nclr-ysm-animation
    nclr-engine-performance
    nclr-resolution-recovery
    nclr-touch-coordinates
    nclr-joystick-safe-zone
    nclr-ysm-effects
    nclr-ysm-language
    nclr-open-models
    nclr-model-picker
    nclr-model-preview
    nclr-ios-active-pacing
    nclr-frame-delivery
    nclr-reglass
    nclr-shader-clarity
    nclr-shader-stability
    nclr-shader-motion
    nclr-shader-steady
    nclr-shader-detail
    nclr-shader-angle
    nclr-shader-flow
    nclr-engine-restart
    nclr-structure-bounds-api
    nclr-client-seed-api
    nclr-spawn-chunk-range-api
    nclr-mod-ui
    nclr-native-ui-hooks
    fabric-semantic
    fabric-form-input
    fabric-block-behavior
    fabric-content
    nclr-mobile-performance
    nclr-frame-work
    nclr-relief
    nclr-smooth
    nclr-play
    nclr-metal-render
    nclr-render-reuse
    fabric-verified-catalog
    nclr-tweakeroo-render-apis
    nclr-tweakeroo-tick-chat-apis
    nclr-tweakeroo-creative-flat-apis
    nclr-stack-size-past-99-api
    nclr-mod-parity
    nclr-abi1-observers
    fabric-state-26-3
    fabric-placement-models
    fabric-surface-use
    nclr-portal-lan-api
    nclr-lan-login-mode-pin
    nclr-legacy-linux-std
    nclr-mod-content-extensions
    nclr-sift-mod-api
    nclr-voice
    nclr-revert-sift-wasm-goal-effects
    nclr-dimension-221-compat
    nclr-mod-content-json-numbers
)
patches=()
for overlay in "${overlays[@]}"; do
    patches+=("$ROOT/patches/$overlay.patch")
done

# A later patch may change an earlier patch's context. Check complete
# prefixes, always in the helper's disposable copy, never in the build tree.
applied=0
if [ "$fresh" = false ] && ! apply_horizon_patch --check "${patches[0]}" 2>/dev/null; then
    for ((n=${#patches[@]}; n>0; n--)); do
        if python3 "$ROOT/scripts/check-applied-overlays.py" "$HORIZON_DIR" "${patches[@]:0:n}"; then
            applied=$n
            break
        fi
    done
    if [ "$applied" = 0 ]; then
        echo "Engine patch set differs from $PIN. Prepare in a new HORIZON_DIR." >&2
        exit 1
    fi
fi
for ((i=applied; i<${#patches[@]}; i++)); do
    apply_horizon_patch "${patches[i]}"
done

python3 "$ROOT/scripts/brand-client.py" "$HORIZON_DIR"

# The two standalone source directories belong to the new protocol layer.
for module in protocol:protocol/src/adapter/pre_config client:client/src/multiversion; do
    destination="$HORIZON_DIR/crates/horizon-${module#*:}"
    rm -rf "$destination"
    cp -R "$ROOT/port/hzr-legacy/${module%:*}" "$destination"
done
cp "$ROOT/tools/multiversion/acceptance.rs" \
    "$HORIZON_DIR/crates/horizon-protocol/examples/nclr_acceptance.rs"
cp "$ROOT/tools/multiversion/game.rs" \
    "$HORIZON_DIR/crates/horizon-client/src/game/network/remote/nclr_live_tests.rs"

cp "$ROOT/port/hzr-fabric/mod.rs" "$HORIZON_DIR/crates/horizon-client/src/fabric_items.rs"
mkdir -p "$HORIZON_DIR/crates/horizon-client/src/fabric_items"
cp "$ROOT/port/hzr-fabric/wire-1.21.1.txt" "$ROOT/port/hzr-fabric/registry.rs" "$ROOT/port/hzr-fabric/assets.rs" \
    "$ROOT/port/hzr-fabric/behavior.rs" "$ROOT/port/hzr-fabric/inheritance.rs" "$ROOT/port/hzr-fabric/layouts.rs" "$ROOT/port/hzr-fabric/local_states.rs" "$ROOT/port/hzr-fabric/nested.rs" "$ROOT/port/hzr-fabric/vanilla-states-1.21.1.txt" \
    "$ROOT/port/hzr-fabric/states.rs" "$ROOT/port/hzr-fabric/screens.rs" \
    "$ROOT/port/hzr-fabric/state_decl.rs" \
    "$HORIZON_DIR/crates/horizon-client/src/fabric_items/"
cp "$ROOT/port/hzr-fabric/mod_protocol.rs" "$ROOT/port/hzr-fabric/mod_protocol_tests.rs" \
    "$HORIZON_DIR/crates/horizon-client/src/fabric_items/"
cp "$ROOT/port/hzr-fabric/adapt.rs" "$ROOT/port/hzr-fabric/runtime.rs" "$ROOT/port/hzr-fabric/semantic.rs" "$HORIZON_DIR/crates/horizon-client/src/fabric_items/"
rm -rf "$HORIZON_DIR/crates/horizon-client/src/fabric_items/runtime"
cp -R "$ROOT/port/hzr-fabric/runtime" "$HORIZON_DIR/crates/horizon-client/src/fabric_items/runtime"
cp "$ROOT/port/hzr-fabric/polymer.rs" "$HORIZON_DIR/crates/horizon-client/src/polymer.rs"
cp "$ROOT/port/hzr-fabric/game_runtime.rs" \
    "$HORIZON_DIR/crates/horizon-client/src/game/network/remote/fabric_runtime.rs"
cp "$ROOT/tools/fabric/game.rs" \
    "$HORIZON_DIR/crates/horizon-client/src/game/network/remote/fabric_item_tests.rs"
# The engine patch carries the frozen NclRf ABI 1 contract and the media/food/
# nearby host calls appended after it. Reject a stale or mismatched contract
# before cargo gets a chance to build it.
( cd "$HORIZON_DIR" && python3 "$ROOT/scripts/check-media-abi.py" . )

python3 "$ROOT/scripts/check-voice-contract.py" "$HORIZON_DIR"

# The experimental touch sprites are embedded by the renderer at build time.
mkdir -p "$HORIZON_DIR/crates/horizon-client-render/src/touch/assets"
cp -R "$ROOT/assets/bedrock-touch/." "$HORIZON_DIR/crates/horizon-client-render/src/touch/assets/"

# Controller glyphs and UI textures are compiled into the built-in HUD atlas.
CONTROLIFY_ASSETS="$HORIZON_DIR/crates/horizon-client-render/src/controlify_assets"
rm -rf "$CONTROLIFY_ASSETS"
mkdir -p "$CONTROLIFY_ASSETS"
cp -R "$ROOT/assets/controlify/controller" "$ROOT/assets/controlify/ui" "$CONTROLIFY_ASSETS/"

echo "prepared $HORIZON_DIR at $PIN"
