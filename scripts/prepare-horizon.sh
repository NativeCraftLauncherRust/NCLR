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
    (cd "$HORIZON_DIR" && GIT_CEILING_DIRECTORIES="$(dirname "$HORIZON_DIR")" git apply "$@")
}

# The port crate plus the four crates it depends on.
rm -rf "$HORIZON_DIR/crates/horizon-ios"
cp -R "$ROOT/port/horizon-ios" "$HORIZON_DIR/crates/horizon-ios"

for crate in hzr-p2p hzr-pack hzr-fetch hzr-device hzr-download hzr-community hzr-bytecode hzr-export \
    hzr-export-behaviour hzr-export-blocks hzr-export-commands hzr-export-creative \
    hzr-export-entity hzr-export-gameplay hzr-export-items hzr-export-mob \
    hzr-export-models hzr-export-registries hzr-export-render hzr-export-shapes \
    hzr-export-structure hzr-export-world; do
    rm -rf "$HORIZON_DIR/crates/$crate"
    cp -R "$ROOT/port/$crate" "$HORIZON_DIR/crates/$crate"
done

# The patched winit carries the UIScene adoption and the late-start path that
# lets the launcher call UIApplicationMain first and start the engine on tap.
rm -rf "$HORIZON_DIR/third_party/winit"
cp -R "$ROOT/port/winit" "$HORIZON_DIR/third_party/winit"

python3 - "$HORIZON_DIR" <<'PY'
import sys
from pathlib import Path

root = Path(sys.argv[1])
members = ["horizon-ios", "hzr-p2p", "hzr-pack", "hzr-fetch", "hzr-device", "hzr-download",
           "hzr-community", "hzr-bytecode", "hzr-export", "hzr-export-behaviour", "hzr-export-blocks",
           "hzr-export-commands", "hzr-export-creative", "hzr-export-entity",
           "hzr-export-gameplay", "hzr-export-items", "hzr-export-mob",
           "hzr-export-models", "hzr-export-registries", "hzr-export-render",
           "hzr-export-shapes", "hzr-export-structure", "hzr-export-world"]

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
ENGINE_PATCH="$ROOT/patches/nclr-engine-2da1c007.patch"
PROTOCOL_PATCH="$ROOT/patches/java-multiversion.patch"
LAUNCH_PATCH="$ROOT/patches/nclr-ios-launch-diagnostics.patch"
if [ "$fresh" = true ] || apply_horizon_patch --check "$ENGINE_PATCH" 2>/dev/null; then
    apply_horizon_patch "$ENGINE_PATCH"
    apply_horizon_patch "$PROTOCOL_PATCH"
    apply_horizon_patch "$LAUNCH_PATCH"
elif python3 "$ROOT/scripts/check-applied-overlays.py" "$HORIZON_DIR" "$ENGINE_PATCH" "$PROTOCOL_PATCH" "$LAUNCH_PATCH"; then
    echo "NCLR engine, multiplayer and launch-diagnostics patches already applied"
elif python3 "$ROOT/scripts/check-applied-overlays.py" "$HORIZON_DIR" "$ENGINE_PATCH" "$PROTOCOL_PATCH" &&
    apply_horizon_patch --check "$LAUNCH_PATCH" 2>/dev/null; then
    apply_horizon_patch "$LAUNCH_PATCH"
    echo "NCLR engine and multiplayer patches already applied; added launch diagnostics"
elif python3 "$ROOT/scripts/check-applied-overlays.py" "$HORIZON_DIR" "$ENGINE_PATCH"; then
    apply_horizon_patch "$PROTOCOL_PATCH"
    apply_horizon_patch "$LAUNCH_PATCH"
else
    echo "Engine patch set differs from $PIN. Prepare in a new HORIZON_DIR." >&2
    exit 1
fi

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

# The engine patch carries the frozen NclRf ABI 1 contract and the media/food/
# nearby host calls appended after it. Reject a stale or mismatched contract
# before cargo gets a chance to build it.
( cd "$HORIZON_DIR" && python3 "$ROOT/scripts/check-media-abi.py" . )

# The experimental touch sprites are embedded by the renderer at build time.
mkdir -p "$HORIZON_DIR/crates/horizon-client-render/src/touch/assets"
cp -R "$ROOT/assets/bedrock-touch/." "$HORIZON_DIR/crates/horizon-client-render/src/touch/assets/"

# Controller glyphs and UI textures are compiled into the built-in HUD atlas.
CONTROLIFY_ASSETS="$HORIZON_DIR/crates/horizon-client-render/src/controlify_assets"
rm -rf "$CONTROLIFY_ASSETS"
mkdir -p "$CONTROLIFY_ASSETS"
cp -R "$ROOT/assets/controlify/controller" "$ROOT/assets/controlify/ui" "$CONTROLIFY_ASSETS/"

echo "prepared $HORIZON_DIR at $PIN"
