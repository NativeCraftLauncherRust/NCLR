#!/usr/bin/env python3
import os, subprocess, sys
from pathlib import Path
root = Path(__file__).resolve().parents[1]
h = Path(os.environ['HORIZON_DIR'])
compat = root / 'patches/ios-mod-version-compatibility.patch'
def apply(p, *args):
    env = dict(os.environ, GIT_CEILING_DIRECTORIES=str(h.resolve().parent))
    subprocess.run(['git', 'apply', *args, str(p)], cwd=h, env=env, check=True)
# Temporarily restore the shared pre-integration base; reapply every main change below.
apply(compat, '--reverse')
import shutil
shutil.copytree(root/'vendor/nclrf/api/engine-api', h/'nclrf/engine-api', dirs_exist_ok=True)
series=(root/'vendor/nclrf/engine/series').read_text().splitlines()
assert '0008-mod-abi.patch' in series
for name in series:
    if name:
        apply(root/'vendor/nclrf/engine/patches'/name)
        print('Applied '+name, flush=True)
# Preserve main's non-overlapping changes verbatim, then combine its runtime policy
# and mismatch tracking with the ABI-aware loader from NclRf 0008.
text=compat.read_text()
parts=text.split('diff --git ')
runtime=next(p for p in parts if p.startswith('a/crates/horizon-mod-wasm/src/runtime.rs '))
other=''.join('diff --git '+p for p in parts[1:] if p is not runtime)
temp=h/'nclr-main-integration.patch';temp.write_bytes(other.encode())
apply(temp);temp.unlink()
import re
chunks=re.split(r'(?m)(?=^@@ )',runtime)
kept=chunks[0]
for chunk in chunks[1:]:
    if chunk.startswith('@@ -955,') or chunk.startswith('@@ -973,'):
        continue
    kept+=chunk
temp.write_bytes(('diff --git '+kept).encode())
apply(temp);temp.unlink()
p=h/'crates/horizon-mod-wasm/src/runtime.rs'
t=p.read_text()
a='            if layout != *mod_api::wire::LAYOUT {'
assert a in t
t=t.replace(a,'            let mut layout_mismatch = layout != *mod_api::wire::LAYOUT;\n            if layout_mismatch {',1)
t=t.replace('                if abi_compatible {','                if abi_compatible || allow_mismatch {',1)
a='                if built != mod_points::POINT_LAYOUT {'
assert a in t
t=t.replace(a,'                let points_mismatch = built != mod_points::POINT_LAYOUT;\n                layout_mismatch |= points_mismatch;\n                if points_mismatch {',1)
t=t.replace('                    if abi_compatible {','                    if abi_compatible || allow_mismatch {',1)
p.write_bytes(t.encode())

# Keep UI/profile and renderer sensitivity ranges aligned after all vendor patches.
sensitivity_patch = root / "patches/ios-touch-sensitivity-range.patch"
# Earlier touch overlays may already contain individual range changes. Apply
# only the remaining replacements while retaining the published patch verbatim.
for section in re.split(r'(?m)(?=^--- a/)', sensitivity_patch.read_text()):
    if not section.strip():
        continue
    relative = re.search(r'^--- a/(.+)$', section, re.MULTILINE).group(1)
    destination = h / relative
    source = destination.read_text()
    for hunk in re.split(r'(?m)(?=^@@ )', section)[1:]:
        before = [line[1:] for line in hunk.splitlines() if line.startswith('-')]
        after = [line[1:] for line in hunk.splitlines() if line.startswith('+')]
        if len(before) != len(after):
            raise RuntimeError(f"unexpected sensitivity patch shape: {relative}")
        for old, new in zip(before, after):
            if old in source:
                if source.count(old) != 1:
                    raise RuntimeError(f"ambiguous sensitivity replacement: {relative}")
                source = source.replace(old, new, 1)
            elif new not in source:
                raise RuntimeError(f"missing sensitivity replacement: {relative}")
    destination.write_bytes(source.encode())

# Preserve the frozen ABI1 numeric protocol through an explicit per-layout bridge.
apply(root / "patches/0022-legacy-wire-abi1.patch")

# Refreeze the wire contract for this main's SDK surface (after 0022 writes it).
apply(root / "vendor/nclrf/engine/patches/0023-refreeze-wire-contract.patch")

# Keep runtime hardening after the frozen ABI1 bridge without changing its protocol.
apply(root / "patches/0023-wasm-runtime-stability.patch")

# Preserve touchpad controls while the shell owns virtual-mouse look.
apply(root / "patches/0024-ios-virtual-mouse-input.patch")

# Route the virtual menu pointer through the engine's raw touch ownership.
apply(root / "patches/0025-ios-unified-touch-input.patch")

# Keep the hotbar at the standard size for current and previously saved profiles.
apply(root / "patches/0026-ios-fixed-hotbar-scale.patch")

# Reopen the audio output after an iOS session interruption or media-services reset.
apply(root / "patches/0027-ios-audio-recovery.patch")

# Hand the game over only once the title's world tables are loaded, so the title
# cannot wait on them (and freeze input and music) after it is drawn.
apply(root / "patches/0028-ios-title-ready-handoff.patch")

# Keep the touchpad runtime compiling after the layout-editor overlays.
apply(root / "patches/0029-ios-touchpad-compile-fix.patch")

# Keep the menu pointer's drawn buttons and movable grip on the same geometry.
apply(root / "patches/0030-ios-menu-pointer-improvements.patch")

# Keep the shared look and touch paths compiling off iOS: those three answers
# are the shell's, so other targets answer the neutral value.
apply(root / "patches/0031-ios-cross-target-stubs.patch")

# Tick the phone's haptics under the touch controls, as Horizon PE does.
apply(root / "patches/0032-ios-touch-haptics.patch")

# Horizon PE's keyboard and mouse channel only: UIKit's UIKey presses and
# GCMouse handlers in the patched winit deliver them, the shell keeps no second
# owner of either, and the window keeps the home bar visible with both system
# edges deferred, so a thumb at the bottom reaches the game instead of leaving
# it. The touchpad, the keypad and the menus stay NCLR's own.
apply(root / "patches/0033-hpe-system-input.patch")

# The menu pointer's pair keeps no grip strip: it cannot be dragged, and the
# white bar above L and R is gone (the pair stays where the layout put it).
apply(root / "patches/0034-nclr-menu-pointer-no-grip.patch")

# A trade whose payment is in place must show its result: the menu's own
# updateSellItem had stopped storing it, so the output slot stayed empty.
apply(root / "patches/0035-nclr-merchant-result-slot.patch")

# The shell keeps engine stdout/stderr in Documents/engine.log: say whether the
# menu pointer got a sprite and at what size, the two things a "still a dot"
# report needs.
apply(root / "patches/0036-nclr-cursor-diagnostics.patch")

# The pointer is the drawn arrow alone: the old 4x4 white dot beside it is gone,
# and it is drawn for menus and the title only, never over the world.
apply(root / "patches/0037-nclr-pointer-cleanup.patch")

# The menu pointer's L/R pair wears the keypad's skin when the launcher keypad
# is the controller, and shows only on the screens a menu is worked on.
apply(root / "patches/0038-nclr-pair-skin.patch")

# The launcher keypad may add any key the picker shows (the engine resolves it
# through the same key-name table), and a button can carry the player's own
# caption instead of the key's name.
apply(root / "patches/0039-nclr-keypad-keys-labels.patch")

# A launcher keypad button may press a combination: the keys go down in order
# and up in reverse (touch.rs), and the launcher stores them beside the binding.
apply(root / "patches/0040-nclr-keypad-multi-key.patch")

# A keypad button can wear the player's own image: the launcher stores the file
# in touchpad-backgrounds/, the engine uploads it and draws it instead of the
# plain key.
apply(root / "patches/0041-nclr-keypad-button-art.patch")

# Horizon PE lets a click act at once: the pointer is taken on the mouse's first
# motion, not by eating the first click (which left right-click unable to place).
apply(root / "patches/0042-nclr-hpe-mouse-click.patch")

# A package with no pointer image, or one that fails to load, still gets a
# pointer: the arrow is drawn from primitives then.
apply(root / "patches/0043-nclr-cursor-arrow-fallback.patch")

# The old 5x5 dot is not a pointer (ignored even when the atlas has it), and the
# title screen shows the pointer too while the virtual mouse is on.
apply(root / "patches/0044-nclr-cursor-tiny-sprite-and-title.patch")

# Append media only after the previous wire contract and all existing overlays.
apply(root / "patches/0045-nclr-media-abi1.patch", "--ignore-space-change")
subprocess.run([sys.executable, str(root / "scripts/check-media-abi.py"), str(h)], check=True)

# Horizon PE on a phone: the device has no pointer of its own, so a real mouse's
# pointer is drawn by the game in the screens that take one, whatever the
# virtual-mouse switch says.
apply(root / "patches/0046-nclr-hpe-own-pointer.patch")

# Horizon PE's actual pointer grab: the engine asks winit for the cursor, and
# winit's iOS window takes a GCMouse as the capture when the device has no
# pointer lock (an iPhone). The old iOS branch set only the game's `captured`
# flag and returned, and the redraw loop wrote `self.captured` from the shell's
# flags every frame, so winit kept its own capture off (and its `CursorMoved`
# and drawn pointer on) beside the engine's look.
apply(root / "patches/0047-ios-hpe-pointer-capture.patch")

# A hardware mouse suspends the touch pointer and its L/R buttons. The
# phone draws the hardware cursor, while iPad menus use UIKit coordinates.
apply(root / "patches/0048-ios-pointer-ownership.patch")

# A touch keypad button is a key: every keyboard key and mouse button the
# keypad adds must reach the mods' key mappings, key hooks and mouse button
# hooks as a window key or mouse button does, not only the vanilla key path.
apply(root / "patches/0049-nclr-touch-key-mods.patch")

# A screen can keep its text fields itself, so the engine cannot see their
# focus. The keyboard button now toggles the system keyboard for an open
# screen instead of falling back to chat and replacing the screen; only the
# bare world opens chat.
apply(root / "patches/0050-nclr-mod-screen-keyboard.patch")

# The home indicator is a system control that cannot be removed; ask it to
# auto-hide in the game, while keeping the game's edge swipes deferred.
apply(root / "patches/0051-nclr-home-indicator-auto-hide.patch")

# Twilight Forest engine support from NclRf main (0029-0035 there), applied
# after the NCLR touch/input stack so the handheld magic map, custom entity
# attributes/equipment/hitboxes, advancement predicates and worldgen aliases
# stay available to content mods on iOS.
apply(root / "patches/0052-nclr-twilight-trophy-render.patch")
apply(root / "patches/0053-nclr-mod-entity-attribute-rows.patch")
apply(root / "patches/0054-nclr-mod-entity-equipment.patch")
apply(root / "patches/0055-nclr-mod-entity-hitbox.patch")
apply(root / "patches/0056-nclr-advancement-predicate-sets.patch")
apply(root / "patches/0057-nclr-density-argument-aliases.patch")
apply(root / "patches/0058-nclr-twilight-magic-map.patch")

# The Twilight Forest mod source is distributed separately from the launcher
# checkout. When it is present beside the prepared engine, include the portal
# linking and biome climate fixes; vanilla/launcher-only trees skip this patch.
if (h / "mods/twilightforest/src/lib.rs").is_file():
    apply(root / "patches/0059-nclr-twilight-mod-fixes.patch")

# The touchpad's custom buttons are the counterpart of the keypad's: their keys
# and mouse buttons must reach the mods' key mappings and input hooks as a
# window key or mouse button does, not only the vanilla input path.
apply(root / "patches/0060-nclr-touchpad-mods.patch")

# UIKit's key-up event still names the modifier key it released; the iOS winit
# port now publishes the modifiers of the keys actually down. Log every click's
# modifier words (and the Shift transitions) so a stuck modifier is traceable,
# and clear the touchpad's own modifier word when input is torn down.
apply(root / "patches/0061-nclr-ios-modifier-release.patch")

# The fake-player body host call is appended after the existing imports and
# its wire contract hashes are refrozen, so the new id cannot move an old call.
apply(root / "patches/0062-nclr-fake-player-wire.patch")

# A held control or missed UIKit touch end must not disable the whole controller.
apply(root / "patches/0063-ios-controller-handoff.patch")

# Keep saved keypad chords visible and the debug modifier held across F4 taps.
apply(root / "patches/0064-ios-keypad-switcher.patch")

# The latest Twilight Forest portal refinement is one patch with two halves.
# The client guard suppresses the engine's built-in ritual when the content
# mod's safe portal is installed, so it applies to every tree. The mod-source
# half, the same mod's icon, and its item/recipe/giant fixes only apply when
# the separately distributed Twilight Forest source is present.
apply(root / "patches/0065-nclr-twilight-portal-refinement.patch", "--include=crates/horizon-client/src/game/world/tf_portal.rs")
if (h / "mods/twilightforest/src/lib.rs").is_file():
    apply(root / "patches/0065-nclr-twilight-portal-refinement.patch", "--include=mods/twilightforest/src/lib.rs")
    apply(root / "patches/0066-nclr-twilight-mod-icon.patch")
    apply(root / "patches/0067-nclr-twilight-item-fixes.patch")

# The launcher can size each controller's menu L/R pair; the multiplier rides
# the same keymap.json menuButtons entry as the pair's centres.
apply(root / "patches/0068-nclr-menu-pair-size.patch")

# Native launcher touchpad keeps its ordinary movement control in a boat, so
# up/down drive forward/back. Stock Bedrock controls keep their two paddles.
apply(root / "patches/0069-nclr-touchpad-boat-move.patch")

# Custom touch shortcuts are game actions, not menu buttons; don't play the
# vanilla UI click when one is pressed. Built-in offhand/shield feedback stays.
apply(root / "patches/0070-nclr-silence-extra-buttons.patch")

# Keypad opacity is per key; the old global keymap opacity is gone. The
# launcher stores each button's value in keyOpacities.
apply(root / "patches/0071-nclr-keypad-key-opacity.patch")

# Per-player food rules (issue #49): FoodData follows each player's rules, the
# host API exposes them, and an optional engine channel carries them to clients.
# The two host calls append after the frozen imports and the contract is refrozen.
apply(root / "patches/0072-nclr-food-rules.patch")
subprocess.run([sys.executable, str(root / "scripts/check-media-abi.py"), str(h)], check=True)

# Nearby entity reads for client map mods: NclRf's 0024-nearby-entities feature,
# rebased onto NCLR. This is the substance PR #50 tried to carry with the vendor
# 0025 wire-contract refreeze, which cannot apply here because NCLR's wire
# contract is created and frozen later in this script.
apply(root / "patches/0073-nclr-nearby-entities.patch")
subprocess.run([sys.executable, str(root / "scripts/check-media-abi.py"), str(h)], check=True)

# The shell's UIKit touch overlay owns the world scene: the engine draws the
# menu scenes and keeps raw touches (look, the keyboard button, hotbar taps),
# while the overlay draws the world controls and synthesizes keys/mouse. The
# launcher's touchpad.json stays the single source of the layout.
apply(root / "patches/ios-platform-touch.patch")
