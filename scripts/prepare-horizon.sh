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

# The world-table exporter shares the runtime registry validator.
mkdir -p "$HORIZON_DIR/horizon-26.4.1/shared-core"
cp "$ROOT/horizon-26.4.1/shared-core/registry_snapshot.rs" "$HORIZON_DIR/horizon-26.4.1/shared-core/registry_snapshot.rs"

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
NAV_PATCH="$ROOT/patches/nclr-mob-navigation-mode.patch"
TERRAIN_PATCH="$ROOT/patches/nclr-ios-terrain-memory.patch"
CONTROLS_PATCH="$ROOT/patches/nclr-custom-mob-controls.patch"
PLACEMENT_PATCH="$ROOT/patches/nclr-placement-input.patch"
TAG_PATCH="$ROOT/patches/nclr-block-tags.patch"
RECOVERY_PATCH="$ROOT/patches/nclr-startup-recovery.patch"
placement_applied=false
controls_applied=false
terrain_applied=false
COMPAT_PATCH="$ROOT/patches/nclr-legacy-waterlogging.patch"
compat_applied=false
POINTER_PATCH="$ROOT/patches/nclr-menu-pointer.patch"
CHAT_PATCH="$ROOT/patches/nclr-chat-keyboard.patch"
SHADER_FLOW_PATCH="$ROOT/patches/nclr-shader-flow.patch"
SHADER_ANGLE_PATCH="$ROOT/patches/nclr-shader-angle.patch"
SHADER_DETAIL_PATCH="$ROOT/patches/nclr-shader-detail.patch"
SHADER_STEADY_PATCH="$ROOT/patches/nclr-shader-steady.patch"
SHADER_MOTION_PATCH="$ROOT/patches/nclr-shader-motion.patch"
SHADER_STABILITY_PATCH="$ROOT/patches/nclr-shader-stability.patch"
SHADER_CLARITY_PATCH="$ROOT/patches/nclr-shader-clarity.patch"
REGLASS_PATCH="$ROOT/patches/nclr-reglass.patch"
DELIVERY_PATCH="$ROOT/patches/nclr-frame-delivery.patch"
ACTIVE_PACING_PATCH="$ROOT/patches/nclr-ios-active-pacing.patch"
MODEL_PREVIEW_PATCH="$ROOT/patches/nclr-model-preview.patch"
MODEL_PICKER_PATCH="$ROOT/patches/nclr-model-picker.patch"
OPEN_MODELS_PATCH="$ROOT/patches/nclr-open-models.patch"
YSM_LANGUAGE_PATCH="$ROOT/patches/nclr-ysm-language.patch"
YSM_EFFECTS_PATCH="$ROOT/patches/nclr-ysm-effects.patch"
YSM_PATCH="$ROOT/patches/nclr-ysm-animation.patch"
ENTITY_SKINS_PATCH="$ROOT/patches/nclr-entity-skins.patch"
RECIPE_VIEWER_PATCH="$ROOT/patches/nclr-recipe-viewer.patch"
MOD_ACTIONS_PATCH="$ROOT/patches/nclr-mob-break-and-placement.patch"
STRUCTURE_BOUNDS_PATCH="$ROOT/patches/nclr-structure-bounds-api.patch"
CLIENT_SEED_PATCH="$ROOT/patches/nclr-client-seed-api.patch"
SPAWN_CHUNK_RANGE_PATCH="$ROOT/patches/nclr-spawn-chunk-range-api.patch"
PERFORMANCE_PATCH="$ROOT/patches/nclr-engine-performance.patch"
RESOLUTION_RECOVERY_PATCH="$ROOT/patches/nclr-resolution-recovery.patch"
REMOTE_MESH_PATCH="$ROOT/patches/nclr-remote-mesh.patch"
CHAT_SAFE_PATCH="$ROOT/patches/nclr-chat-safe-area.patch"
STACK_PATCH="$ROOT/patches/nclr-mobile-guest-stack.patch"
SWITCHER_PATCH="$ROOT/patches/nclr-switcher-cycle.patch"
BUDGET_PATCH="$ROOT/patches/nclr-wasm-call-budget.patch"
MAIN_STACK_PATCH="$ROOT/patches/nclr-ios-main-stack.patch"
CURSOR_PATCH="$ROOT/patches/nclr-virtual-cursor.patch"
DIRECT_CURSOR_PATCH="$ROOT/patches/nclr-direct-touch-cursor.patch"
KEYBINDS_PREVIEW_PATCH="$ROOT/patches/nclr-keybinds-touch-preview.patch"
ANIMATED_CURSOR_PATCH="$ROOT/patches/nclr-animated-cursor.patch"
TOUCH_COORDS_PATCH="$ROOT/patches/nclr-touch-coordinates.patch"
JOYSTICK_ZONE_PATCH="$ROOT/patches/nclr-joystick-safe-zone.patch"
PREVIEW_RENDER_PATCH="$ROOT/patches/nclr-keybinds-preview-render.patch"
VISIBILITY_PATCH="$ROOT/patches/nclr-terrain-visibility.patch"
TERRAIN_GUARDS_PATCH="$ROOT/patches/nclr-terrain-guards.patch"
PASSENGER_API_PATCH="$ROOT/patches/nclr-entity-passenger-api.patch"
FRAMEGEN_PATCH="$ROOT/patches/nclr-framegen-performance.patch"
GRAPHICS_PREFS_PATCH="$ROOT/patches/nclr-ios-graphics-preferences.patch"
IOS_RENDER_RESUME_PATCH="$ROOT/patches/nclr-ios-render-resume.patch"
GAME_LOADING_PATCH="$ROOT/patches/nclr-game-loading.patch"
BRANDING_PATCH="$ROOT/patches/nclr-branding.patch"
TOAST_PATCH="$ROOT/patches/nclr-advancement-toasts.patch"
COMMAND_PATCH="$ROOT/patches/nclr-clicked-commands.patch"
BOOK_PROMPT_PATCH="$ROOT/patches/nclr-book-prompt.patch"
MENU_PROGRESS_PATCH="$ROOT/patches/nclr-menu-progress.patch"
WORLD_COMPAT_PATCH="$ROOT/patches/nclr-world-compat.patch"
RESTART_PATCH="$ROOT/patches/nclr-engine-restart.patch"
RETURN_PATCH="$ROOT/patches/nclr-launcher-return.patch"
# The animation module extends the skin registry added by ENTITY_SKINS_PATCH.
ysm_applied=false
effects_applied=false
language_applied=false
models_applied=false
picker_applied=false
preview_applied=false
if [ "$fresh" = false ] && apply_horizon_patch --reverse --check "$MODEL_PREVIEW_PATCH" 2>/dev/null; then
    python3 "$ROOT/scripts/check-applied-overlays.py" "$HORIZON_DIR" "$ENTITY_SKINS_PATCH" "$YSM_PATCH" "$YSM_EFFECTS_PATCH" "$YSM_LANGUAGE_PATCH" "$OPEN_MODELS_PATCH" "$MODEL_PICKER_PATCH" "$MODEL_PREVIEW_PATCH"
    ysm_applied=true
    effects_applied=true
    language_applied=true
    models_applied=true
    picker_applied=true
    preview_applied=true
elif [ "$fresh" = false ] && apply_horizon_patch --reverse --check "$MODEL_PICKER_PATCH" 2>/dev/null; then
    python3 "$ROOT/scripts/check-applied-overlays.py" "$HORIZON_DIR" "$ENTITY_SKINS_PATCH" "$YSM_PATCH" "$YSM_EFFECTS_PATCH" "$YSM_LANGUAGE_PATCH" "$OPEN_MODELS_PATCH" "$MODEL_PICKER_PATCH"
    ysm_applied=true
    effects_applied=true
    language_applied=true
    models_applied=true
    picker_applied=true
elif [ "$fresh" = false ] && apply_horizon_patch --reverse --check "$OPEN_MODELS_PATCH" 2>/dev/null; then
    python3 "$ROOT/scripts/check-applied-overlays.py" "$HORIZON_DIR" "$ENTITY_SKINS_PATCH" "$YSM_PATCH" "$YSM_EFFECTS_PATCH" "$YSM_LANGUAGE_PATCH" "$OPEN_MODELS_PATCH"
    ysm_applied=true
    effects_applied=true
    language_applied=true
    models_applied=true
elif [ "$fresh" = false ] && apply_horizon_patch --reverse --check "$YSM_LANGUAGE_PATCH" 2>/dev/null; then
    python3 "$ROOT/scripts/check-applied-overlays.py" "$HORIZON_DIR" "$ENTITY_SKINS_PATCH" "$YSM_PATCH" "$YSM_EFFECTS_PATCH" "$YSM_LANGUAGE_PATCH"
    ysm_applied=true
    effects_applied=true
    language_applied=true
elif [ "$fresh" = false ] && apply_horizon_patch --reverse --check "$YSM_EFFECTS_PATCH" 2>/dev/null; then
    python3 "$ROOT/scripts/check-applied-overlays.py" "$HORIZON_DIR" "$ENTITY_SKINS_PATCH" "$YSM_PATCH" "$YSM_EFFECTS_PATCH"
    ysm_applied=true
    effects_applied=true
elif [ "$fresh" = false ] && apply_horizon_patch --reverse --check "$YSM_PATCH" 2>/dev/null; then
    python3 "$ROOT/scripts/check-applied-overlays.py" "$HORIZON_DIR" "$ENTITY_SKINS_PATCH" "$YSM_PATCH"
    ysm_applied=true
fi

# The performance overlay edits terrain guards and remote mesh context.
performance_applied=false
if [ "$fresh" = false ] && apply_horizon_patch --reverse --check "$PERFORMANCE_PATCH" 2>/dev/null; then
    python3 "$ROOT/scripts/check-applied-overlays.py" "$HORIZON_DIR" "$TERRAIN_GUARDS_PATCH" "$REMOTE_MESH_PATCH" "$PERFORMANCE_PATCH"
    performance_applied=true
fi

# Each API overlay extends the same contract. Only the last one can be
# reverse-checked independently. Verify its full prefix in scratch.
UI_PATCH="$ROOT/patches/nclr-mod-ui.patch"
api_chain=("$PASSENGER_API_PATCH" "$MOD_ACTIONS_PATCH" "$RECIPE_VIEWER_PATCH"
           "$STRUCTURE_BOUNDS_PATCH" "$CLIENT_SEED_PATCH" "$SPAWN_CHUNK_RANGE_PATCH" "$UI_PATCH")
api_count=0
if [ "$fresh" = false ]; then
    for ((i=${#api_chain[@]}-1; i>=1; i--)); do
        if apply_horizon_patch --reverse --check "${api_chain[i]}" 2>/dev/null; then
            api_count=$((i+1))
            python3 "$ROOT/scripts/check-applied-overlays.py" "$HORIZON_DIR" "${api_chain[@]:0:api_count}"
            break
        fi
    done
fi
actions_applied=false
if (( api_count >= 2 )); then actions_applied=true; fi

# RETURN_PATCH extends the resume guard. Verify the pair in reverse order
# in scratch so repeated preparations also recognize the original overlay.
return_applied=false
restart_applied=false
if [ "$fresh" = false ] && apply_horizon_patch --reverse --check "$RESTART_PATCH" 2>/dev/null; then
    python3 "$ROOT/scripts/check-applied-overlays.py" "$HORIZON_DIR" "$IOS_RENDER_RESUME_PATCH" "$RETURN_PATCH" "$RESTART_PATCH"
    return_applied=true
    restart_applied=true
elif [ "$fresh" = false ] && apply_horizon_patch --reverse --check "$RETURN_PATCH" 2>/dev/null; then
    python3 "$ROOT/scripts/check-applied-overlays.py" "$HORIZON_DIR" "$IOS_RENDER_RESUME_PATCH" "$RETURN_PATCH"
    return_applied=true
fi

# Independent shader and GUI overlays are checked on existing engine trees too.
clarity_applied=false
stability_applied=false
motion_applied=false
steady_applied=false
detail_applied=false
angle_applied=false
flow_applied=false
if [ "$fresh" = false ] && apply_horizon_patch --reverse --check "$SHADER_FLOW_PATCH" 2>/dev/null; then
    python3 "$ROOT/scripts/check-applied-overlays.py" "$HORIZON_DIR" "$SHADER_CLARITY_PATCH" "$SHADER_STABILITY_PATCH" "$SHADER_MOTION_PATCH" "$SHADER_STEADY_PATCH" "$SHADER_DETAIL_PATCH" "$SHADER_ANGLE_PATCH" "$SHADER_FLOW_PATCH"
    flow_applied=true
    angle_applied=true
    detail_applied=true
    steady_applied=true
    motion_applied=true
    stability_applied=true
    clarity_applied=true
elif [ "$fresh" = false ] && apply_horizon_patch --reverse --check "$SHADER_ANGLE_PATCH" 2>/dev/null; then
    python3 "$ROOT/scripts/check-applied-overlays.py" "$HORIZON_DIR" "$SHADER_CLARITY_PATCH" "$SHADER_STABILITY_PATCH" "$SHADER_MOTION_PATCH" "$SHADER_STEADY_PATCH" "$SHADER_DETAIL_PATCH" "$SHADER_ANGLE_PATCH"
    angle_applied=true
    detail_applied=true
    steady_applied=true
    motion_applied=true
    stability_applied=true
    clarity_applied=true
elif [ "$fresh" = false ] && apply_horizon_patch --reverse --check "$SHADER_DETAIL_PATCH" 2>/dev/null; then
    python3 "$ROOT/scripts/check-applied-overlays.py" "$HORIZON_DIR" "$SHADER_CLARITY_PATCH" "$SHADER_STABILITY_PATCH" "$SHADER_MOTION_PATCH" "$SHADER_STEADY_PATCH" "$SHADER_DETAIL_PATCH"
    detail_applied=true
    steady_applied=true
    motion_applied=true
    stability_applied=true
    clarity_applied=true
elif [ "$fresh" = false ] && apply_horizon_patch --reverse --check "$SHADER_STEADY_PATCH" 2>/dev/null; then
    python3 "$ROOT/scripts/check-applied-overlays.py" "$HORIZON_DIR" "$SHADER_CLARITY_PATCH" "$SHADER_STABILITY_PATCH" "$SHADER_MOTION_PATCH" "$SHADER_STEADY_PATCH"
    steady_applied=true
    motion_applied=true
    stability_applied=true
    clarity_applied=true
elif [ "$fresh" = false ] && apply_horizon_patch --reverse --check "$SHADER_MOTION_PATCH" 2>/dev/null; then
    python3 "$ROOT/scripts/check-applied-overlays.py" "$HORIZON_DIR" "$SHADER_CLARITY_PATCH" "$SHADER_STABILITY_PATCH" "$SHADER_MOTION_PATCH"
    motion_applied=true
    stability_applied=true
    clarity_applied=true
elif [ "$fresh" = false ] && apply_horizon_patch --reverse --check "$SHADER_STABILITY_PATCH" 2>/dev/null; then
    python3 "$ROOT/scripts/check-applied-overlays.py" "$HORIZON_DIR" "$SHADER_CLARITY_PATCH" "$SHADER_STABILITY_PATCH"
    stability_applied=true
    clarity_applied=true
elif [ "$fresh" = false ] && apply_horizon_patch --reverse --check "$SHADER_CLARITY_PATCH" 2>/dev/null; then
    clarity_applied=true
fi
reglass_applied=false
if [ "$fresh" = false ] && apply_horizon_patch --reverse --check "$REGLASS_PATCH" 2>/dev/null; then
    reglass_applied=true
fi
delivery_applied=false
if [ "$fresh" = false ] && apply_horizon_patch --reverse --check "$DELIVERY_PATCH" 2>/dev/null; then
    delivery_applied=true
fi

# Existing builds may already have any of the independent overlays below.
# Include them in the scratch reverse check: the preview and passenger
# overlays change files also touched by earlier patches in the series.
check_current_overlays() {
    local overlay
    for overlay in "$PREVIEW_RENDER_PATCH" "$VISIBILITY_PATCH" "$TERRAIN_GUARDS_PATCH" "$PASSENGER_API_PATCH" "$FRAMEGEN_PATCH" "$GRAPHICS_PREFS_PATCH" "$IOS_RENDER_RESUME_PATCH" "$GAME_LOADING_PATCH" "$BRANDING_PATCH" "$TOAST_PATCH" "$COMMAND_PATCH" "$BOOK_PROMPT_PATCH" "$MENU_PROGRESS_PATCH" "$WORLD_COMPAT_PATCH" "$CHAT_SAFE_PATCH" "$REMOTE_MESH_PATCH" "$ENTITY_SKINS_PATCH"; do
        if { [ "$restart_applied" = true ] && { [ "$overlay" = "$PREVIEW_RENDER_PATCH" ] || [ "$overlay" = "$GRAPHICS_PREFS_PATCH" ]; }; } ||
           { [ "$performance_applied" = true ] && { [ "$overlay" = "$TERRAIN_GUARDS_PATCH" ] || [ "$overlay" = "$REMOTE_MESH_PATCH" ]; }; } ||
           { [ "$overlay" = "$IOS_RENDER_RESUME_PATCH" ] && [ "$return_applied" = true ]; } ||
           { [ "$overlay" = "$PASSENGER_API_PATCH" ] && [ "$actions_applied" = true ]; } ||
           { [ "$overlay" = "$ENTITY_SKINS_PATCH" ] && [ "$ysm_applied" = true ]; } ||
           { [ "$delivery_applied" = true ] && [ "$overlay" = "$FRAMEGEN_PATCH" ]; } ||
           apply_horizon_patch --reverse --check "$overlay" 2>/dev/null; then
            set -- "$@" "$overlay"
        fi
    done
    if [ "$performance_applied" = true ]; then
        set -- "$@" "$PERFORMANCE_PATCH"
    fi
    if [ "$motion_applied" = true ] || apply_horizon_patch --reverse --check "$RESOLUTION_RECOVERY_PATCH" 2>/dev/null; then
        set -- "$@" "$RESOLUTION_RECOVERY_PATCH"
    fi
    if [ "$return_applied" = true ]; then
        set -- "$@" "$RETURN_PATCH"
    fi
    if (( api_count >= 2 )); then
        set -- "$@" "${api_chain[@]:1:api_count-1}"
    fi
    if [ "$ysm_applied" = true ]; then
        set -- "$@" "$YSM_PATCH"
    fi
    if [ "$effects_applied" = true ]; then
        set -- "$@" "$YSM_EFFECTS_PATCH"
    fi
    if [ "$language_applied" = true ]; then
        set -- "$@" "$YSM_LANGUAGE_PATCH"
    fi
    if [ "$models_applied" = true ]; then
        set -- "$@" "$OPEN_MODELS_PATCH"
    fi
    if [ "$picker_applied" = true ]; then
        set -- "$@" "$MODEL_PICKER_PATCH"
    fi
    if [ "$preview_applied" = true ]; then
        set -- "$@" "$MODEL_PREVIEW_PATCH"
    fi
    if apply_horizon_patch --reverse --check "$TOUCH_COORDS_PATCH" 2>/dev/null; then
        set -- "$@" "$TOUCH_COORDS_PATCH"
    fi
    if apply_horizon_patch --reverse --check "$JOYSTICK_ZONE_PATCH" 2>/dev/null; then
        set -- "$@" "$JOYSTICK_ZONE_PATCH"
    fi
    if [ "$delivery_applied" = true ] || apply_horizon_patch --reverse --check "$ACTIVE_PACING_PATCH" 2>/dev/null; then
        set -- "$@" "$ACTIVE_PACING_PATCH"
    fi
    if [ "$delivery_applied" = true ]; then
        set -- "$@" "$DELIVERY_PATCH"
    fi
    if [ "$reglass_applied" = true ]; then
        set -- "$@" "$REGLASS_PATCH"
    fi
    if [ "$clarity_applied" = true ]; then
        set -- "$@" "$SHADER_CLARITY_PATCH"
    fi
    if [ "$stability_applied" = true ]; then
        set -- "$@" "$SHADER_STABILITY_PATCH"
    fi
    if [ "$motion_applied" = true ]; then
        set -- "$@" "$SHADER_MOTION_PATCH"
    fi
    if [ "$steady_applied" = true ]; then
        set -- "$@" "$SHADER_STEADY_PATCH"
    fi
    if [ "$detail_applied" = true ]; then
        set -- "$@" "$SHADER_DETAIL_PATCH"
    fi
    if [ "$angle_applied" = true ]; then
        set -- "$@" "$SHADER_ANGLE_PATCH"
    fi
    if [ "$flow_applied" = true ]; then
        set -- "$@" "$SHADER_FLOW_PATCH"
    fi
    if [ "$restart_applied" = true ]; then
        set -- "$@" "$RESTART_PATCH"
    fi
    python3 "$ROOT/scripts/check-applied-overlays.py" "$HORIZON_DIR" "$@"
}

animated_cursor_applied=false
keybinds_preview_applied=false
direct_cursor_applied=false
cursor_applied=false
main_stack_applied=false
budget_applied=false
switcher_applied=false
stack_applied=false
chat_applied=false
pointer_applied=false
if [ "$fresh" = false ] && check_current_overlays "$ENGINE_PATCH" "$PROTOCOL_PATCH" "$LAUNCH_PATCH" "$NAV_PATCH" "$TERRAIN_PATCH" "$CONTROLS_PATCH" "$PLACEMENT_PATCH" "$TAG_PATCH" "$RECOVERY_PATCH" "$COMPAT_PATCH" "$POINTER_PATCH" "$CHAT_PATCH" "$STACK_PATCH" "$SWITCHER_PATCH" "$BUDGET_PATCH" "$MAIN_STACK_PATCH" "$CURSOR_PATCH" "$DIRECT_CURSOR_PATCH" "$KEYBINDS_PREVIEW_PATCH" "$ANIMATED_CURSOR_PATCH"; then
    animated_cursor_applied=true
    keybinds_preview_applied=true
    direct_cursor_applied=true
    cursor_applied=true
    terrain_applied=true
    controls_applied=true
    placement_applied=true
    compat_applied=true
    pointer_applied=true
    chat_applied=true
    stack_applied=true
    switcher_applied=true
    budget_applied=true
    main_stack_applied=true
elif [ "$fresh" = false ] && python3 "$ROOT/scripts/check-applied-overlays.py" "$HORIZON_DIR" "$ENGINE_PATCH" "$PROTOCOL_PATCH" "$LAUNCH_PATCH" "$NAV_PATCH" "$TERRAIN_PATCH" "$CONTROLS_PATCH" "$PLACEMENT_PATCH" "$TAG_PATCH" "$RECOVERY_PATCH" "$COMPAT_PATCH" "$POINTER_PATCH" "$CHAT_PATCH" "$STACK_PATCH" "$SWITCHER_PATCH" "$BUDGET_PATCH" "$MAIN_STACK_PATCH" "$CURSOR_PATCH" "$DIRECT_CURSOR_PATCH" "$KEYBINDS_PREVIEW_PATCH"; then
    keybinds_preview_applied=true
    direct_cursor_applied=true
    cursor_applied=true
    terrain_applied=true
    controls_applied=true
    placement_applied=true
    compat_applied=true
    pointer_applied=true
    chat_applied=true
    stack_applied=true
    switcher_applied=true
    budget_applied=true
    main_stack_applied=true
elif [ "$fresh" = false ] && python3 "$ROOT/scripts/check-applied-overlays.py" "$HORIZON_DIR" "$ENGINE_PATCH" "$PROTOCOL_PATCH" "$LAUNCH_PATCH" "$NAV_PATCH" "$TERRAIN_PATCH" "$CONTROLS_PATCH" "$PLACEMENT_PATCH" "$TAG_PATCH" "$RECOVERY_PATCH" "$COMPAT_PATCH" "$POINTER_PATCH" "$CHAT_PATCH" "$STACK_PATCH" "$SWITCHER_PATCH" "$BUDGET_PATCH" "$MAIN_STACK_PATCH" "$CURSOR_PATCH" "$DIRECT_CURSOR_PATCH"; then
    direct_cursor_applied=true
    cursor_applied=true
    terrain_applied=true
    controls_applied=true
    placement_applied=true
    compat_applied=true
    pointer_applied=true
    chat_applied=true
    stack_applied=true
    switcher_applied=true
    budget_applied=true
    main_stack_applied=true
elif [ "$fresh" = false ] && python3 "$ROOT/scripts/check-applied-overlays.py" "$HORIZON_DIR" "$ENGINE_PATCH" "$PROTOCOL_PATCH" "$LAUNCH_PATCH" "$NAV_PATCH" "$TERRAIN_PATCH" "$CONTROLS_PATCH" "$PLACEMENT_PATCH" "$TAG_PATCH" "$RECOVERY_PATCH" "$COMPAT_PATCH" "$POINTER_PATCH" "$CHAT_PATCH" "$STACK_PATCH" "$SWITCHER_PATCH" "$BUDGET_PATCH" "$MAIN_STACK_PATCH" "$CURSOR_PATCH"; then
    cursor_applied=true
    terrain_applied=true
    controls_applied=true
    placement_applied=true
    compat_applied=true
    pointer_applied=true
    chat_applied=true
    stack_applied=true
    switcher_applied=true
    budget_applied=true
    main_stack_applied=true
elif [ "$fresh" = false ] && python3 "$ROOT/scripts/check-applied-overlays.py" "$HORIZON_DIR" "$ENGINE_PATCH" "$PROTOCOL_PATCH" "$LAUNCH_PATCH" "$NAV_PATCH" "$TERRAIN_PATCH" "$CONTROLS_PATCH" "$PLACEMENT_PATCH" "$TAG_PATCH" "$RECOVERY_PATCH" "$COMPAT_PATCH" "$POINTER_PATCH" "$CHAT_PATCH" "$STACK_PATCH" "$SWITCHER_PATCH" "$BUDGET_PATCH" "$MAIN_STACK_PATCH"; then
    terrain_applied=true
    controls_applied=true
    placement_applied=true
    compat_applied=true
    pointer_applied=true
    chat_applied=true
    stack_applied=true
    switcher_applied=true
    budget_applied=true
    main_stack_applied=true
elif [ "$fresh" = false ] && python3 "$ROOT/scripts/check-applied-overlays.py" "$HORIZON_DIR" "$ENGINE_PATCH" "$PROTOCOL_PATCH" "$LAUNCH_PATCH" "$NAV_PATCH" "$TERRAIN_PATCH" "$CONTROLS_PATCH" "$PLACEMENT_PATCH" "$TAG_PATCH" "$RECOVERY_PATCH" "$COMPAT_PATCH" "$POINTER_PATCH" "$CHAT_PATCH" "$STACK_PATCH" "$SWITCHER_PATCH" "$BUDGET_PATCH"; then
    terrain_applied=true
    controls_applied=true
    placement_applied=true
    compat_applied=true
    pointer_applied=true
    chat_applied=true
    stack_applied=true
    switcher_applied=true
    budget_applied=true
elif [ "$fresh" = false ] && python3 "$ROOT/scripts/check-applied-overlays.py" "$HORIZON_DIR" "$ENGINE_PATCH" "$PROTOCOL_PATCH" "$LAUNCH_PATCH" "$NAV_PATCH" "$TERRAIN_PATCH" "$CONTROLS_PATCH" "$PLACEMENT_PATCH" "$TAG_PATCH" "$RECOVERY_PATCH" "$COMPAT_PATCH" "$POINTER_PATCH" "$CHAT_PATCH" "$STACK_PATCH" "$SWITCHER_PATCH"; then
    terrain_applied=true
    controls_applied=true
    placement_applied=true
    compat_applied=true
    pointer_applied=true
    chat_applied=true
    stack_applied=true
    switcher_applied=true
elif [ "$fresh" = false ] && python3 "$ROOT/scripts/check-applied-overlays.py" "$HORIZON_DIR" "$ENGINE_PATCH" "$PROTOCOL_PATCH" "$LAUNCH_PATCH" "$NAV_PATCH" "$TERRAIN_PATCH" "$CONTROLS_PATCH" "$PLACEMENT_PATCH" "$TAG_PATCH" "$RECOVERY_PATCH" "$COMPAT_PATCH" "$POINTER_PATCH" "$CHAT_PATCH" "$STACK_PATCH"; then
    terrain_applied=true
    controls_applied=true
    placement_applied=true
    compat_applied=true
    pointer_applied=true
    chat_applied=true
    stack_applied=true
elif [ "$fresh" = false ] && python3 "$ROOT/scripts/check-applied-overlays.py" "$HORIZON_DIR" "$ENGINE_PATCH" "$PROTOCOL_PATCH" "$LAUNCH_PATCH" "$NAV_PATCH" "$TERRAIN_PATCH" "$CONTROLS_PATCH" "$PLACEMENT_PATCH" "$TAG_PATCH" "$RECOVERY_PATCH" "$COMPAT_PATCH" "$POINTER_PATCH" "$CHAT_PATCH"; then
    terrain_applied=true
    controls_applied=true
    placement_applied=true
    compat_applied=true
    pointer_applied=true
    chat_applied=true
elif [ "$fresh" = false ] && python3 "$ROOT/scripts/check-applied-overlays.py" "$HORIZON_DIR" "$ENGINE_PATCH" "$PROTOCOL_PATCH" "$LAUNCH_PATCH" "$NAV_PATCH" "$TERRAIN_PATCH" "$CONTROLS_PATCH" "$PLACEMENT_PATCH" "$TAG_PATCH" "$RECOVERY_PATCH" "$COMPAT_PATCH" "$POINTER_PATCH"; then
    terrain_applied=true
    controls_applied=true
    placement_applied=true
    compat_applied=true
    pointer_applied=true
elif [ "$fresh" = false ] && python3 "$ROOT/scripts/check-applied-overlays.py" "$HORIZON_DIR" "$ENGINE_PATCH" "$PROTOCOL_PATCH" "$LAUNCH_PATCH" "$NAV_PATCH" "$TERRAIN_PATCH" "$CONTROLS_PATCH" "$PLACEMENT_PATCH" "$TAG_PATCH" "$RECOVERY_PATCH" "$COMPAT_PATCH"; then
    terrain_applied=true
    controls_applied=true
    placement_applied=true
    compat_applied=true
elif [ "$fresh" = false ] && python3 "$ROOT/scripts/check-applied-overlays.py" "$HORIZON_DIR" "$ENGINE_PATCH" "$PROTOCOL_PATCH" "$LAUNCH_PATCH" "$NAV_PATCH" "$TERRAIN_PATCH" "$CONTROLS_PATCH" "$PLACEMENT_PATCH" "$TAG_PATCH" "$RECOVERY_PATCH"; then
    terrain_applied=true
    controls_applied=true
    placement_applied=true
    echo "All NCLR patches including startup recovery already applied"
elif [ "$fresh" = false ] && python3 "$ROOT/scripts/check-applied-overlays.py" "$HORIZON_DIR" "$ENGINE_PATCH" "$PROTOCOL_PATCH" "$LAUNCH_PATCH" "$NAV_PATCH" "$TERRAIN_PATCH" "$CONTROLS_PATCH" "$PLACEMENT_PATCH" "$TAG_PATCH"; then
    terrain_applied=true
    controls_applied=true
    placement_applied=true
    echo "NCLR block tags already applied"
elif [ "$fresh" = false ] && python3 "$ROOT/scripts/check-applied-overlays.py" "$HORIZON_DIR" "$ENGINE_PATCH" "$PROTOCOL_PATCH" "$LAUNCH_PATCH" "$NAV_PATCH" "$TERRAIN_PATCH" "$CONTROLS_PATCH" "$PLACEMENT_PATCH"; then
    terrain_applied=true
    controls_applied=true
    placement_applied=true
    echo "All NCLR patches including placement input already applied"
elif [ "$fresh" = false ] && python3 "$ROOT/scripts/check-applied-overlays.py" "$HORIZON_DIR" "$ENGINE_PATCH" "$PROTOCOL_PATCH" "$LAUNCH_PATCH" "$NAV_PATCH" "$TERRAIN_PATCH" "$CONTROLS_PATCH"; then
    terrain_applied=true
    controls_applied=true
    echo "All NCLR patches including custom mob controls already applied"
elif [ "$fresh" = false ] && python3 "$ROOT/scripts/check-applied-overlays.py" "$HORIZON_DIR" "$ENGINE_PATCH" "$PROTOCOL_PATCH" "$LAUNCH_PATCH" "$NAV_PATCH" "$TERRAIN_PATCH"; then
    terrain_applied=true
elif [ "$fresh" = true ] || apply_horizon_patch --check "$ENGINE_PATCH" 2>/dev/null; then
    apply_horizon_patch "$ENGINE_PATCH"
    apply_horizon_patch "$PROTOCOL_PATCH"
    apply_horizon_patch "$LAUNCH_PATCH"
    apply_horizon_patch "$NAV_PATCH"
elif python3 "$ROOT/scripts/check-applied-overlays.py" "$HORIZON_DIR" "$ENGINE_PATCH" "$PROTOCOL_PATCH" "$LAUNCH_PATCH" "$NAV_PATCH"; then
    echo "NCLR engine, multiplayer, launch-diagnostics and navigation-mode patches already applied"
elif python3 "$ROOT/scripts/check-applied-overlays.py" "$HORIZON_DIR" "$ENGINE_PATCH" "$PROTOCOL_PATCH" "$LAUNCH_PATCH" &&
    apply_horizon_patch --check "$NAV_PATCH" 2>/dev/null; then
    apply_horizon_patch "$NAV_PATCH"
    echo "NCLR engine, multiplayer and launch-diagnostics patches already applied; added mob navigation mode"
elif python3 "$ROOT/scripts/check-applied-overlays.py" "$HORIZON_DIR" "$ENGINE_PATCH" "$PROTOCOL_PATCH" &&
    apply_horizon_patch --check "$LAUNCH_PATCH" 2>/dev/null; then
    apply_horizon_patch "$LAUNCH_PATCH"
    apply_horizon_patch "$NAV_PATCH"
    echo "NCLR engine and multiplayer patches already applied; added launch diagnostics and mob navigation mode"
elif python3 "$ROOT/scripts/check-applied-overlays.py" "$HORIZON_DIR" "$ENGINE_PATCH"; then
    apply_horizon_patch "$PROTOCOL_PATCH"
    apply_horizon_patch "$LAUNCH_PATCH"
    apply_horizon_patch "$NAV_PATCH"
else
    echo "Engine patch set differs from $PIN. Prepare in a new HORIZON_DIR." >&2
    exit 1
fi

if [ "$terrain_applied" = false ]; then
    apply_horizon_patch "$TERRAIN_PATCH"
fi
if [ "$controls_applied" = false ]; then
    apply_horizon_patch "$CONTROLS_PATCH"
fi

if [ "$placement_applied" = false ]; then
    apply_horizon_patch "$PLACEMENT_PATCH"
fi

if [ "$compat_applied" = false ]; then
    for overlay in "$TAG_PATCH" "$RECOVERY_PATCH" "$COMPAT_PATCH"; do
        if ! apply_horizon_patch --reverse --check "$overlay" 2>/dev/null; then
            apply_horizon_patch "$overlay"
        fi
    done
fi

if [ "$pointer_applied" = false ]; then
    apply_horizon_patch "$POINTER_PATCH"
fi

if [ "$chat_applied" = false ]; then
    apply_horizon_patch "$CHAT_PATCH"
fi

if [ "$stack_applied" = false ]; then
    apply_horizon_patch "$STACK_PATCH"
fi

if [ "$switcher_applied" = false ]; then
    apply_horizon_patch "$SWITCHER_PATCH"
fi

if [ "$budget_applied" = false ]; then
    apply_horizon_patch "$BUDGET_PATCH"
fi

if [ "$main_stack_applied" = false ]; then
    apply_horizon_patch "$MAIN_STACK_PATCH"
fi

if [ "$cursor_applied" = false ]; then
    apply_horizon_patch "$CURSOR_PATCH"
fi

if [ "$direct_cursor_applied" = false ]; then
    apply_horizon_patch "$DIRECT_CURSOR_PATCH"
fi

if [ "$keybinds_preview_applied" = false ]; then
    apply_horizon_patch "$KEYBINDS_PREVIEW_PATCH"
fi

if [ "$animated_cursor_applied" = false ]; then
    apply_horizon_patch "$ANIMATED_CURSOR_PATCH"
fi

if [ "$restart_applied" = false ] && ! apply_horizon_patch --reverse --check "$PREVIEW_RENDER_PATCH" 2>/dev/null; then
    apply_horizon_patch "$PREVIEW_RENDER_PATCH"
fi

# This overlay touches separate renderer files and can update an existing engine tree.
if ! apply_horizon_patch --reverse --check "$VISIBILITY_PATCH" 2>/dev/null; then
    apply_horizon_patch "$VISIBILITY_PATCH"
fi

if [ "$performance_applied" = false ] && ! apply_horizon_patch --reverse --check "$TERRAIN_GUARDS_PATCH" 2>/dev/null; then
    apply_horizon_patch "$TERRAIN_GUARDS_PATCH"
fi

# Mod API: a mob may ride a player, with a mod-chosen seat offset for carrying.
if [ "$actions_applied" = false ] && ! apply_horizon_patch --reverse --check "$PASSENGER_API_PATCH" 2>/dev/null; then
    apply_horizon_patch "$PASSENGER_API_PATCH"
fi

if [ "$delivery_applied" = false ] && ! apply_horizon_patch --reverse --check "$FRAMEGEN_PATCH" 2>/dev/null; then
    apply_horizon_patch "$FRAMEGEN_PATCH"
fi

if [ "$restart_applied" = false ] && ! apply_horizon_patch --reverse --check "$GRAPHICS_PREFS_PATCH" 2>/dev/null; then
    apply_horizon_patch "$GRAPHICS_PREFS_PATCH"
fi

if [ "$return_applied" = false ] && ! apply_horizon_patch --reverse --check "$IOS_RENDER_RESUME_PATCH" 2>/dev/null; then
    apply_horizon_patch "$IOS_RENDER_RESUME_PATCH"
fi

if ! apply_horizon_patch --reverse --check "$GAME_LOADING_PATCH" 2>/dev/null; then
    apply_horizon_patch "$GAME_LOADING_PATCH"
fi

if ! apply_horizon_patch --reverse --check "$BRANDING_PATCH" 2>/dev/null; then
    apply_horizon_patch "$BRANDING_PATCH"
fi
if ! apply_horizon_patch --reverse --check "$TOAST_PATCH" 2>/dev/null; then
    apply_horizon_patch "$TOAST_PATCH"
fi
if ! apply_horizon_patch --reverse --check "$COMMAND_PATCH" 2>/dev/null; then
    apply_horizon_patch "$COMMAND_PATCH"
fi
if ! apply_horizon_patch --reverse --check "$BOOK_PROMPT_PATCH" 2>/dev/null; then
    apply_horizon_patch "$BOOK_PROMPT_PATCH"
fi
if ! apply_horizon_patch --reverse --check "$MENU_PROGRESS_PATCH" 2>/dev/null; then
    apply_horizon_patch "$MENU_PROGRESS_PATCH"
fi
if ! apply_horizon_patch --reverse --check "$WORLD_COMPAT_PATCH" 2>/dev/null; then
    apply_horizon_patch "$WORLD_COMPAT_PATCH"
fi
if ! apply_horizon_patch --reverse --check "$CHAT_SAFE_PATCH" 2>/dev/null; then
    apply_horizon_patch "$CHAT_SAFE_PATCH"
fi
if [ "$performance_applied" = false ] && ! apply_horizon_patch --reverse --check "$REMOTE_MESH_PATCH" 2>/dev/null; then
    apply_horizon_patch "$REMOTE_MESH_PATCH"
fi
if [ "$return_applied" = false ]; then
    apply_horizon_patch "$RETURN_PATCH"
fi
if [ "$actions_applied" = false ]; then
    apply_horizon_patch "$MOD_ACTIONS_PATCH"
fi
if (( api_count < 3 )); then
    apply_horizon_patch "$RECIPE_VIEWER_PATCH"
fi
if [ "$ysm_applied" = false ]; then
    if ! apply_horizon_patch --reverse --check "$ENTITY_SKINS_PATCH" 2>/dev/null; then
        apply_horizon_patch "$ENTITY_SKINS_PATCH"
    fi
    apply_horizon_patch "$YSM_PATCH"
fi

if [ "$performance_applied" = false ]; then
    apply_horizon_patch "$PERFORMANCE_PATCH"
fi
if [ "$motion_applied" = false ] && ! apply_horizon_patch --reverse --check "$RESOLUTION_RECOVERY_PATCH" 2>/dev/null; then
    apply_horizon_patch "$RESOLUTION_RECOVERY_PATCH"
fi
if ! apply_horizon_patch --reverse --check "$TOUCH_COORDS_PATCH" 2>/dev/null; then
    apply_horizon_patch "$TOUCH_COORDS_PATCH"
fi
if ! apply_horizon_patch --reverse --check "$JOYSTICK_ZONE_PATCH" 2>/dev/null; then
    apply_horizon_patch "$JOYSTICK_ZONE_PATCH"
fi
if [ "$effects_applied" = false ]; then
    apply_horizon_patch "$YSM_EFFECTS_PATCH"
fi
if [ "$language_applied" = false ]; then
    apply_horizon_patch "$YSM_LANGUAGE_PATCH"
fi
if [ "$models_applied" = false ]; then
    apply_horizon_patch "$OPEN_MODELS_PATCH"
fi
if [ "$picker_applied" = false ]; then
    apply_horizon_patch "$MODEL_PICKER_PATCH"
fi
if [ "$preview_applied" = false ]; then
    apply_horizon_patch "$MODEL_PREVIEW_PATCH"
fi
if [ "$delivery_applied" = false ] && ! apply_horizon_patch --reverse --check "$ACTIVE_PACING_PATCH" 2>/dev/null; then
    apply_horizon_patch "$ACTIVE_PACING_PATCH"
fi
if [ "$delivery_applied" = false ]; then
    apply_horizon_patch "$DELIVERY_PATCH"
fi
if [ "$reglass_applied" = false ]; then
    apply_horizon_patch "$REGLASS_PATCH"
fi
if [ "$clarity_applied" = false ]; then
    apply_horizon_patch "$SHADER_CLARITY_PATCH"
fi
if [ "$stability_applied" = false ]; then
    apply_horizon_patch "$SHADER_STABILITY_PATCH"
fi
if [ "$motion_applied" = false ]; then
    apply_horizon_patch "$SHADER_MOTION_PATCH"
fi
if [ "$steady_applied" = false ]; then
    apply_horizon_patch "$SHADER_STEADY_PATCH"
fi
if [ "$detail_applied" = false ]; then
    apply_horizon_patch "$SHADER_DETAIL_PATCH"
fi
if [ "$angle_applied" = false ]; then
    apply_horizon_patch "$SHADER_ANGLE_PATCH"
fi
if [ "$flow_applied" = false ]; then
    apply_horizon_patch "$SHADER_FLOW_PATCH"
fi
if [ "$restart_applied" = false ]; then
    apply_horizon_patch "$RESTART_PATCH"
fi
for ((i=3; i<${#api_chain[@]}; i++)); do
    if (( i >= api_count )); then
        apply_horizon_patch "${api_chain[i]}"
    fi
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

if ! apply_horizon_patch --reverse --check "$ROOT/patches/mobile-ui-bridge.patch" 2>/dev/null; then
    apply_horizon_patch "$ROOT/patches/mobile-ui-bridge.patch"
fi

python3 "$ROOT/horizon-26.4.1/install-baselines.py" "$HORIZON_DIR" 26.3
echo "prepared $HORIZON_DIR at $PIN"
