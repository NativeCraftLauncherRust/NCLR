#!/bin/bash
# Clone/pin upstream Horizon and overlay the iOS port crate, its four data
# crates, and the patch that adds them.
#
# Inputs:
#   HORIZON_DIR  upstream checkout (default: sibling ../horizon)
set -euxo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
HORIZON_DIR="${HORIZON_DIR:-$ROOT/../horizon}"
PIN="69ab572dbd1bf2f2924a424f791014e09d9d0b50"

ARCHIVE_PARTS="$ROOT/vendor/horizon-69ab572.tar.gz"
fresh=false
if [ ! -d "$HORIZON_DIR/crates/horizon-core" ]; then
    fresh=true
    rm -rf "$HORIZON_DIR"
    mkdir -p "$HORIZON_DIR"
    cat "$ARCHIVE_PARTS".?? | tar -xzf - -C "$HORIZON_DIR"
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

# Apply overlays in dependency order and remove them in reverse before
# checking ios-all.patch. Restore any removed overlay if preparation fails.
touch_patches=(
    ios-srv-resolution
    mod-api-touch-input
    pixel-touch-controls
    touchpad-layout
    touchpad-hardware-mode
    touchpad-opacity
    touchpad-menu
    touchpad-scene-opacity
    touchpad-input-mode
    touchpad-sensitivity
    touchpad-sprint
    touchpad-esc-art
    touchpad-chat-scene
    touchpad-attack-indicator
    touchpad-sneak
    wasm-memory
    wasm-reservation
    ios-frame-generation
    ios-title-touch
    ios-input-audit
    ios-controller
    ios-gamepad-touch-visibility
    ios-yggdrasil
    ios-locked-mouse-cursor
    ios-mouse-cursor-style
    ios-mouse-cursor-size
    touchpad-button-modes
    ios-gameplay-controls-and-recipes
    ios-compact-recipe-book
    ios-mod-version-compatibility
    ios-controller-experience
    ios-controlify-ui
    ios-controller-settings-language
    ios-controller-hint-layout
    ios-gamemode-touchpad
    ios-workbench-right-click
    direct-multiplayer
    # An open trade menu follows the server's offers (a used-up trade shows at
    # once, instead of taking the payment and producing no result).
    merchant-offer-refresh
    # A menu-mouse owner whose finger never reported its release stops eating
    # every later menu touch (the title included).
    ios-stale-menu-mouse
    # The shell's virtual mouse asks whether a screen owns the fingers before
    # it sends a right click (a hold in the world is the dig).
    ios-menu-open
    # A virtual mouse has no capture to turn the game's drawn cursor on, so the
    # cursor follows the shell's report instead of the capture alone.
    ios-virtual-mouse-pointer
    # A keyboard or mouse is the player's input: the on-screen keypad goes too.
    ios-hide-keypad-in-keyboard-mouse-mode
    # A server's merchant slots recompute the client menu, or a used-up trade
    # stays drawn and paying it gives nothing.
    remote-merchant-slot-sync
    # The select-trade auto-fill uses the quoted price (demand, reputation).
    merchant-autofill-quoted-price
    # The open trade screen commits its offers to the villager after every
    # click, so a save or a crash keeps the trades that were made.
    merchant-session-commit
    # A guest's trade screen follows the villager every tick, as a vanilla
    # menu shares one `MerchantOffers`.
    lan-merchant-offers-each-tick
    # An overdue packet backlog still gets a per-frame budget on a phone.
    remote-overdue-chunk-budget
    # A pad pulse the shell plays through the controller's Core Haptics engine.
    ios-gamepad-rumble
    # An emptied arena page is kept for the next page of the same size, so a
    # teleport or a dimension change does not free and recreate it.
    arena-spare-page
    # A finger has no crosshair: after the exact pick misses, the entity box
    # grows (`hitbox` in keymap.json, 1.0 off .. 2.25) with the reach unchanged.
    touch-hitbox
    # A held touch attack repeats at `attackSpeed` a second (0 off, 5..12).
    touch-attack-speed
    # A first install on a phone starts at settings the device can hold.
    ios-mobile-first-run-defaults
    # In-game layout editing (`layoutEditor` in keymap.json): a finger moves a
    # built-in control, and `touch-overrides.json` keeps it.
    touch-layout-editor
    # The floating panel's changes reach the running game, not only the next
    # start.
    ios-live-touch-options
    # The bubble's panel is drawn by the game: touch settings in the game's
    # own UI, with the bubble only opening and closing it.
    ios-touch-hub-panel
    # A change made in that panel goes back to keymap.json, not only this run.
    ios-touch-hub-persist
    # A reversed vertical look (`invertY`), a row in that panel.
    ios-touch-invert-y
    # The menu cursor's size (`cursorScale`), another row.
    ios-touch-cursor-size
    # The virtual mouse's speed: the panel asks, the shell owns the setting.
    ios-touch-vm-speed
    # The hotbar's size (`hotbarScale`): the bar and its items scale together.
    ios-touch-hotbar-size
    # Look drags turn less while the use button is held (`lookDamping`); the
    # panel goes to ten compact rows so it still fits a phone's screen.
    ios-touch-look-damping
    # One placement per press (`useOnce`), a row in the panel.
    ios-touch-use-once
    # The layout editor grows a pinch to resize, a tap to fade a control, and
    # the panel's undo row.
    ios-touch-layout-gestures
    # The panel squeezes its rows when the GUI is short instead of running off
    # the screen.
    ios-touch-hub-fit
    # The panel's "恢复默认" row drops touch-overrides.json and reloads the
    # launcher's layout.
    ios-touch-layout-reset
    # The editor's scene row: the world, the inventory, the pause screen or
    # chat, each kept in touch-overrides.json.
    ios-touch-edit-scenes
    # Presets and sharing: touch-preset.json, touch-layout-export.json.
    ios-touch-layout-presets
    # While the panel is open a finger clicks it like a menu, or no row answers.
    ios-touch-hub-input
    # The panel's title, group separators and width: the game's own UI style.
    ios-touch-hub-style
    # Shared touch sensitivity, acceleration, and modal hub input/drawing.
    ios-touch-panel-redesign
    # Native SwiftUI modal input, queued options and profile reload.
    ios-native-touch-panel
    # A stack mod may raise an item's ceiling above vanilla's 99 (PR #37, #36).
    stack-count-ceiling
    # The mod API's stack conversion, SNBT reader and item containers also
    # hard-coded 99, so mod writes failed once a stack mod raised the limit.
    stack-count-ceiling-mod-api
    # A mod hides armour, held items, cape, ears, elytra, head item or parrot (PR #19).
    mod-api-hidden-layers
    # A mod turns and scales a living entity's whole model for a frame (issue #42).
    mod-api-living-model-transform
    # A map mod's batch column colours and sub-rectangle image updates (issue #40).
    mod-api-map-support
    # A wasm hook over its epoch budget loses the call, not the group (issue #40).
    wasm-budget-recovery
    # Client block reads and block-model ids for projection mods (issue #41).
    mod-api-block-projection
    # A wasm hook can read how much of its budget is left (issue #40).
    mod-api-hook-budget
    # The projection example in the modding book (issue #41).
    mod-api-block-projection-example
    # First-person parts and the local player's frame (issue #38).
    mod-api-first-person-parts
    # Signed player profile textures as skin/cape/elytra (issue #27).
    mod-api-profile-textures
    # Client player-list skins for a profile UUID (issue #27).
    mod-api-client-skins
    # Mod-uploaded per-profile player skins (issue #27).
    mod-api-mod-player-skins
    # Mod-uploaded per-profile player capes (issue #27).
    mod-api-player-capes
    # Controlled async HTTP/HTTPS requests for mods (issue #27).
    mod-api-http
    # Data-driven first-person part animations (issue #38).
    mod-api-first-person-animation
    # Chest and shulker-box lid openness for mod drawing (issue #38).
    mod-api-block-entity-openness
    # First-person use and mining tick state (issue #38).
    mod-api-first-person-use-state
    # A fake player a mod makes can be shown: `fake_player_shown` sends its
    # body (`minecraft:player`, with the skin of the profile it is given) to the
    # clients of its level, with no tab-list row and off the online count.
    mod-api-fake-player-shown
    # Desktop cargo-check stub for the iOS-only hardware getter.
    # Review follow-ups: change note ids, texture hash, base64 strictness, partial clamp.
    api-hardening
    desktop-check-stub
)
removed_touch_patches=()
restore_touch_overlay() {
    for index in "${!touch_patches[@]}"; do
        if [ "${removed_touch_patches[index]:-false}" = true ]; then
            apply_horizon_patch "$ROOT/patches/${touch_patches[index]}.patch"
        fi
    done
}
trap restore_touch_overlay EXIT

if [ "$fresh" = false ]; then
    for ((index = ${#touch_patches[@]} - 1; index >= 0; index--)); do
        patch_path="$ROOT/patches/${touch_patches[index]}.patch"
        if apply_horizon_patch --reverse --check "$patch_path" 2>/dev/null; then
            apply_horizon_patch --reverse "$patch_path"
            removed_touch_patches[index]=true
        fi
    done
fi

if apply_horizon_patch --check "$ROOT/patches/ios-all.patch"; then
    apply_horizon_patch "$ROOT/patches/ios-all.patch"
elif apply_horizon_patch --reverse --check "$ROOT/patches/ios-all.patch"; then
    echo "iOS patch already applied"
else
    echo "iOS patch does not apply to $PIN" >&2
    exit 1
fi

for index in "${!touch_patches[@]}"; do
    patch="${touch_patches[index]}"
    if apply_horizon_patch --check "$ROOT/patches/$patch.patch"; then
        apply_horizon_patch "$ROOT/patches/$patch.patch"
    elif apply_horizon_patch --reverse --check "$ROOT/patches/$patch.patch"; then
        echo "$patch already applied"
    else
        echo "patch $patch does not apply to $PIN" >&2
        exit 1
    fi
    removed_touch_patches[index]=false
done

# The experimental touch sprites are embedded by the renderer at build time.
mkdir -p "$HORIZON_DIR/crates/horizon-client-render/src/touch/assets"
cp -R "$ROOT/assets/bedrock-touch/." "$HORIZON_DIR/crates/horizon-client-render/src/touch/assets/"

# Controller glyphs and UI textures are compiled into the built-in HUD atlas.
CONTROLIFY_ASSETS="$HORIZON_DIR/crates/horizon-client-render/src/controlify_assets"
rm -rf "$CONTROLIFY_ASSETS"
mkdir -p "$CONTROLIFY_ASSETS"
cp -R "$ROOT/assets/controlify/controller" "$ROOT/assets/controlify/ui" "$CONTROLIFY_ASSETS/"

echo "prepared $HORIZON_DIR at $PIN"
