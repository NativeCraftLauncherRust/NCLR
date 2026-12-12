#!/usr/bin/env python3
import os, subprocess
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
temp=h/'nclr-main-integration.patch';temp.write_text(other)
apply(temp);temp.unlink()
import re
chunks=re.split(r'(?m)(?=^@@ )',runtime)
kept=chunks[0]
for chunk in chunks[1:]:
    if chunk.startswith('@@ -955,') or chunk.startswith('@@ -973,'):
        continue
    kept+=chunk
temp.write_text('diff --git '+kept)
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
p.write_text(t)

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
    destination.write_text(source)

# Preserve the frozen ABI1 numeric protocol through an explicit per-layout bridge.
apply(root / "patches/0022-legacy-wire-abi1.patch")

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
