#!/usr/bin/env python3
"""Regression checks for discovery, candidate fallback and release rejection."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parent.parent
SOURCE_CRATE_OVERLAYS = (
    "nclr-voice", "hzr-p2p", "hzr-menu", "hzr-pack", "hzr-fetch", "hzr-device", "hzr-download", "hzr-community", "hzr-bytecode", "hzr-java-runtime", "hzr-fabric-runtime",
    "hzr-export", "hzr-export-behaviour", "hzr-export-blocks", "hzr-export-commands",
    "hzr-export-creative", "hzr-export-entity", "hzr-export-gameplay", "hzr-export-items",
    "hzr-export-mob", "hzr-export-models", "hzr-export-registries", "hzr-export-render",
    "hzr-export-shapes", "hzr-export-structure", "hzr-export-world",
)


def run(command, success=True, contains=(), env=None):
    result = subprocess.run([str(value) for value in command], cwd=ROOT, env=env,
                            text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    if (result.returncode == 0) != success or any(value not in result.stdout for value in contains):
        raise AssertionError(f"{command}\nexit={result.returncode}\n{result.stdout}")
    return result.stdout


def uleb(value):
    result = bytearray()
    while value >= 128:
        result.append((value & 127) | 128)
        value >>= 7
    return bytes(result + bytes([value]))


def name(value):
    value = value.encode()
    return uleb(len(value)) + value


def section(kind, payload):
    return bytes([kind]) + uleb(len(payload)) + payload


def layout_fixture(path):
    # A valid shared member whose declared mod ABI deliberately differs. NclRf
    # accepts an older layout for ABI-1 guests, but an explicitly declared
    # incompatible ABI must be refused before layout selection; the guest
    # exports the current transport signatures.
    module = b'\0asm\x01\0\0\0'
    module += section(0, name('dylink.0') + b'\x01\x04\0\0\0\0')
    types = (b'\x04'
             + b'\x60\x00\x01\x7e'    # () -> i64: horizon_layout
             + b'\x60\x01\x7f\x01\x7f'  # (i32) -> i32: horizon_in
             + b'\x60\x01\x7f\x01\x7e'  # (i32) -> i64: horizon_hook
             + b'\x60\x00\x01\x7f')   # () -> i32: horizon_mod_abi
    module += section(1, types)
    module += section(3, b'\x04\x00\x01\x02\x03')
    exports = [name(value) + b'\0' + bytes([index]) for index, value in
               enumerate(('horizon_layout', 'horizon_in', 'horizon_hook', 'horizon_mod_abi'))]
    module += section(7, b'\x04' + b''.join(exports))
    bodies = (b'\0\x42\0\x0b', b'\0\x41\0\x0b', b'\0\x42\0\x0b', b'\0\x41\0\x0b')
    module += section(10, b'\x04' + b''.join(uleb(len(body)) + body for body in bodies))
    path.mkdir()
    (path / 'mod.wasm').write_bytes(module)
    (path / 'horizon-mod.toml').write_text(
        "id='layout_probe'\nname='Layout probe'\nversion='1.0.0'\napi='0.2'\n"
        "capabilities=['registries']\n[wasm]\n"
        f"sha512='{hashlib.sha512(module).hexdigest()}'\ntoolchain='test'\nbuilt_with='test'\n")


def check_linux_std(verifier, temporary, guest=None):
    directory = temporary / 'linux-std'
    directory.mkdir()
    member = directory / 'horizon-wasm-std-1.99.1_legacy-linux.wasm'
    original = (ROOT / 'ios/wasm-std' / member.name).read_bytes()
    base = [verifier, directory, '--legacy', temporary / 'absent.wasm']
    member.write_bytes(original)
    run(base, contains=('shared-library link passed',))
    if guest:
        run(base + [guest.resolve()], contains=('package registration passed for 1 packages',))
        print('PASS ABI 1 Linux guest links, initializes and registers with the Linux std alone')
    # A valid extra custom section changes only the digest. The unversioned
    # module must still be rejected even though its exports are identical.
    member.write_bytes(original + section(0, name('digest-test')))
    run(base, success=False, contains=('this shared std is older than the game',))
    print('PASS only the pinned ABI 1 Linux std bytes are recognized')


def check_loader(verifier, temporary):
    directory = temporary / 'members'
    directory.mkdir()
    good = (ROOT / 'ios/wasm-std/horizon-wasm-std-1.99.1.wasm').read_bytes()
    old = (ROOT / 'fixtures/wasm-std-legacy.wasm').read_bytes()
    package = ROOT / 'fixtures/wasm-smoke/wasm_smoke.hmod'
    legacy = temporary / 'legacy.wasm'
    base = [verifier, directory, '--load-only', '--legacy', legacy]
    (directory / 'a.wasm').write_bytes(old)
    (directory / 'b.wasm').write_bytes(good)
    run(base + [package], contains=('a.wasm', 'which no earlier member has', 'b.wasm', 'initialization passed'))
    print('PASS incompatible first candidate falls through to compatible member')
    (directory / 'a.wasm').write_bytes(b'corrupt')
    run(base + [package], contains=('invalid wasm', 'a.wasm', 'initialization passed'))
    print('PASS corrupt first candidate is diagnosed and skipped')
    legacy.write_bytes(good)
    run(base + [package], contains=('duplicate', 'initialization passed'))
    print('PASS directory and legacy candidates are deduplicated by SHA-256')
    (directory / 'a.wasm').write_bytes(old)
    (directory / 'b.wasm').unlink()
    run(base + [package], contains=('which no earlier member has', 'legacy.wasm', 'initialization passed'))
    print('PASS incompatible directory candidates fall through to the legacy member')
    shutil.rmtree(directory)
    run(base + [package], contains=('read directory', 'initialization passed'))
    print('PASS legacy single-file installation loads without a directory or manifest')
    legacy.unlink()
    run(base + [package], success=False, contains=('no valid standard-library', str(directory), str(legacy)))
    print('PASS missing resources identify both searched locations')
    directory.mkdir()
    (directory / 'a.wasm').write_bytes(old)
    (directory / 'b.wasm').write_bytes(old + section(0, name('probe')))
    run(base + [package], success=False, contains=('a.wasm', 'b.wasm', 'package load refused'))
    print('PASS all incompatible candidates retain individual failure evidence')
    (directory / 'a.wasm').write_bytes(good)
    (directory / 'b.wasm').unlink()
    fixture = temporary / 'layout_probe'
    layout_fixture(fixture)
    run(base + [fixture], success=False, contains=('mod ABI 0 differs from runtime ABI 1', 'Rebuild with the matching SDK'))
    print('PASS declared ABI mismatch is rejected before layout selection')
    manifest = {'members': [{'file': 'a.wasm', 'sha256': '0' * 64}]}
    (directory / 'manifest.json').write_text(json.dumps(manifest))
    run(base + [package], success=False, contains=('SHA-256 mismatch', 'no valid standard-library'))
    print('PASS installed manifest hash mismatch rejects the changed member')


def check_preflight(temporary):
    directory = temporary / 'source'
    output = temporary / 'previous-build'
    dist = temporary / 'previous-dist'
    for path in (output, dist):
        path.mkdir()
        (path / 'sentinel').write_text('preserve')
    env = {**os.environ, 'BUILD_DIR': str(output), 'DIST_DIR': str(dist), 'WASM_STD_DIR': str(directory)}
    env.pop('WASM_STD', None)
    for label in ('missing', 'empty', 'corrupt', 'hash'):
        if label == 'empty':
            directory.mkdir()
        if label in ('corrupt', 'hash'):
            shutil.copytree(ROOT / 'ios/wasm-std', directory, dirs_exist_ok=True)
            member = directory / 'horizon-wasm-std-1.99.1.wasm'
            data = member.read_bytes()
            member.write_bytes(b'corrupt' if label == 'corrupt' else data + section(0, name('changed')))
        run(['bash', 'ios/build.sh'], success=False, env=env, contains=('wasm standard library:',))
        assert all((path / 'sentinel').read_text() == 'preserve' for path in (output, dist))
        print(f'PASS {label} source fails before previous build or IPA outputs are deleted')
    env['WASM_STD_DIR'] = ''
    run(['bash', 'ios/build.sh'], success=False, env=env, contains=('WASM_STD_DIR',))
    assert (output / 'sentinel').exists() and (dist / 'sentinel').exists()
    print('PASS explicitly empty WASM_STD_DIR fails before deleting outputs')


def check_preparation():
    # Keep the fixture inside this Git checkout to catch parent-repo discovery.
    with tempfile.TemporaryDirectory(prefix='.wasm-prepare-', dir=ROOT) as temporary:
        horizon = Path(temporary) / 'horizon'
        env = {**os.environ, 'HORIZON_DIR': str(horizon)}
        run(['bash', 'scripts/prepare-horizon.sh'], env=env)
        paths = [horizon / 'crates/horizon-mod-wasm' / path
                 for path in ('src/lib.rs', 'src/runtime.rs', 'src/module_cache.rs',
                              'src/module_cache_tests.rs', 'Cargo.toml',
                              'src/standard_library.rs', 'src/bin/nclr-wasm-verify.rs')]
        paths += [horizon / path for path in (
            'crates/horizon-client-render/src/auth.rs',
            'crates/horizon-client-render/src/touch/touchpad.rs',
            'crates/horizon-client-render/src/controlify_ui.rs',
            'crates/horizon-client-render/src/pad_glyph.rs',
            'crates/horizon-client-render/src/hud_kit/hint.rs',
            'crates/horizon-client/src/game/interface/pad/guide.rs',
            'crates/horizon-client-render/src/radial_editor.rs',
            'crates/horizon-client-render/src/controller_ui.rs',
            'crates/horizon-client-render/src/options_ui.rs',
            'crates/horizon-client/assets/horizon/lang/zh_cn.json',
            'crates/horizon-client-render/src/controlify_assets/controller/xb_a.png',
            'crates/horizon-client-render/src/controlify_assets/ui/virtual_mouse.png',
            'crates/horizon-client/src/osk.rs',
            'crates/horizon-client/src/game/interface/pointer_capture.rs',
            'crates/horizon-client/src/game/interface/menu_clicks.rs',
            'crates/horizon-client/src/entry.rs',
            'crates/horizon-client/src/game/interface/pad/mod.rs',
            'crates/horizon-client/src/game/interface/pad_menu.rs',
            'crates/horizon-client/src/game/interface/pad_actions.rs',
            'crates/horizon-client-input/src/gamepad.rs',
            'crates/horizon-client-input/src/gamepad/ios.rs',
            'crates/horizon-client/src/game/items/recipe_book.rs',
            'crates/horizon-client/src/game/interface/inventory_slots.rs',
            'crates/horizon-client/src/game/network/remote/mod.rs',
            'crates/horizon-client/src/game/world/integrated.rs',
            'crates/horizon-client/src/game/network/friends.rs',
            'crates/horizon-client/src/game/network/lan_trading.rs',
            'crates/horizon-client/src/multiplayer.rs',
            'crates/horizon-client/src/net.rs',
            'crates/horizon-client/src/multiversion/mod.rs',
            'crates/horizon-protocol/src/adapter/pre_config/mod.rs',
            'crates/horizon-protocol/examples/nclr_acceptance.rs',
            'crates/horizon-client/src/game/network/remote/nclr_live_tests.rs',
            'crates/horizon-protocol/src/adapter/session.rs',
            'crates/horizon-protocol/src/servers.rs',
            'crates/horizon-client/tests/lan_bot.rs',
            'crates/hzr-p2p/src/lib.rs',
            'crates/horizon-mod-package/src/manifest.rs',
            'crates/horizon-client/src/mod_registry.rs',
            'crates/horizon-client/src/game/modding/mods/mod.rs',
        )]
        for relative in ('crates/horizon-client/src/multiversion',
                         'crates/horizon-protocol/src/adapter/pre_config'):
            paths.extend(p for p in (horizon / relative).rglob('*') if p.is_file())
        # Compare every patched integration point as well as the copied modules.
        reverse_patches = (
            'nclr-retained-gui-scene',
            'nclr-p2p-admission',
            'nclr-p2p-offline',
            'nclr-keypad-outlines',
            'nclr-frame-reaudit',
            'nclr-p2p-lobby',
            'nclr-jank-stability',
            'nclr-p2p-rooms',
            'nclr-p2p-hmod',
            'nclr-mod-runtime-extensions',
            'nclr-wasm-client-fluids-worldgen',
            'nclr-fabric-datapack-compat',
            'nclr-wasm-declarative-grid-biome-mapper',
            'nclr-spear-swing',
            'nclr-block-entity-quad-batch',
            'nclr-high-load-stability',
            'nclr-multiversion-recovery',
            'nclr-shadow-metal',
            'nclr-shader-bandwidth',
            'nclr-turn-performance',
            'nclr-wasm-size-limit',
            'nclr-mod-clock',
            'nclr-multiversion-test-order',
            'nclr-player-fps',
            'nclr-shader-recovery',
            'nclr-metal-volume',
            'nclr-metal-archive',
            'nclr-shader-disk',
            'nclr-legacy-world-compat',
            'fabric-singleplayer',
            'nclr-farm-parity',
            'nclr-fake-player-spawn-anchor',
            'nclr-verifier-registration',
            'nclr-mob-shear-tool-api',
            'nclr-wasm-precompile',
            'nclr-named-abi',
            'nclr-menu-backgrounds',
            'nclr-menu-studio',
            'nclr-game-menu',
            'nclr-redstone-parity',
            'nclr-tnt-motion',
            'nclr-server-preset',
            'nclr-fresh-session',
            'nclr-hdr-and-shader-limits',
            'nclr-entity-frame-cost',
            'nclr-json-number-compat',
            'nclr-touchpad-layout-numbers',
            'nclr-keypad-menu-modifiers',
            'nclr-mod-content-json-numbers',
            'nclr-dimension-221-compat',
            'nclr-voice',
            'nclr-sift-mod-api',
            'nclr-mod-content-extensions',
            'nclr-legacy-linux-std',
            'nclr-lan-login-mode-pin',
            'nclr-portal-lan-api',
            'fabric-surface-use',
            'fabric-placement-models',
            'fabric-state-26-3',
            'nclr-abi1-observers',
            'nclr-mod-parity',
            'nclr-stack-size-past-99-api',
            'nclr-tweakeroo-creative-flat-apis',
            'nclr-tweakeroo-tick-chat-apis',
            'nclr-tweakeroo-render-apis',
            'fabric-verified-catalog',
            'nclr-render-reuse',
            'nclr-metal-render',
            'nclr-play',
            'nclr-smooth',
            'nclr-relief',
            'nclr-frame-work',
            'nclr-mobile-performance',
            'fabric-content',
            'fabric-block-behavior',
            'fabric-form-input',
            'fabric-semantic',
            'nclr-native-ui-hooks',
            'nclr-mod-ui',
            'nclr-spawn-chunk-range-api',
            'nclr-client-seed-api',
            'nclr-structure-bounds-api',
            'nclr-engine-restart',
            'nclr-shader-compat',
            'nclr-shader-loading',
            'nclr-shader-flow',
            'nclr-shader-angle',
            'nclr-shader-detail',
            'nclr-shader-steady',
            'nclr-shader-motion',
            'nclr-shader-stability',
            'nclr-shader-clarity',
            'nclr-reglass',
            'nclr-frame-delivery',
            'nclr-ios-active-pacing',
            'nclr-model-preview',
            'nclr-model-picker',
            'nclr-open-models',
            'nclr-ysm-language',
            'nclr-ysm-effects',
            'nclr-joystick-safe-zone',
            'nclr-touch-coordinates',
            'nclr-resolution-recovery',
            'nclr-engine-performance',
            'nclr-ysm-animation',
            'nclr-entity-skins',
            'nclr-recipe-viewer',
            'nclr-mob-break-and-placement',
            'nclr-launcher-return',
            'nclr-remote-mesh',
            'nclr-chat-history-keyboard',
            'nclr-chat-safe-area',
            'nclr-world-compat',
            'nclr-menu-progress',
            'nclr-book-prompt',
            'nclr-clicked-commands',
            'nclr-advancement-toasts',
            'nclr-branding',
            'nclr-game-loading',
            'nclr-ios-render-resume',
            'nclr-ios-graphics-preferences',
            'nclr-framegen-performance',
            'nclr-entity-passenger-api',
            'nclr-terrain-guards',
            'nclr-terrain-visibility',
            'nclr-keybinds-preview-render',
            'nclr-animated-cursor',
            'nclr-keybinds-touch-preview',
            'nclr-direct-touch-cursor',
            'nclr-virtual-cursor',
            'fabric-state-layouts',
            'fabric-passive-namespaces',
            'java-native-profiles',
            'nclr-ios-main-stack',
            'nclr-wasm-call-budget',
            'nclr-switcher-cycle',
            'nclr-mobile-guest-stack',
            'nclr-chat-keyboard',
            'nclr-menu-pointer',
            'nclr-legacy-waterlogging',
            'nclr-startup-recovery',
            'nclr-block-tags',
            'nclr-placement-input',
            'nclr-custom-mob-controls',
            'nclr-ios-terrain-memory',
            'fabric-runtime-content',
            'fabric-mod-protocol',
            'fabric-screens',
            'fabric-block-states',
            'java-mod-storage',
            'fabric-registry',
            'polymer-tabs',
            'fabric-items',
            'nclr-mob-navigation-mode',
            'nclr-ios-launch-diagnostics',
            'java-multiversion',
            'nclr-engine-2da1c007',
        )
        order = json.loads(run(['bash', 'scripts/prepare-horizon.sh', '--list']))
        assert list(reversed(reverse_patches)) == order["overlays"], "patch order mismatch"
        assert list(SOURCE_CRATE_OVERLAYS) == order["crates"], "source crate order mismatch"
        delta = [line for patch in reverse_patches
                 for line in (ROOT / f'patches/{patch}.patch').read_text().splitlines()]
        fabric_files = [horizon / 'crates/horizon-client/src' / name for name in
                        ('fabric_items.rs', 'fabric_items/mod_protocol.rs', 'fabric_items/mod_protocol_tests.rs',
                         'fabric_items/adapt.rs', 'fabric_items/behavior.rs', 'fabric_items/inheritance.rs', 'fabric_items/layouts.rs', 'fabric_items/local_states.rs', 'fabric_items/state_decl.rs', 'fabric_items/nested.rs', 'fabric_items/semantic.rs', 'fabric_items/vanilla-states-1.21.1.txt',
                         'fabric_items/wire-1.21.1.txt', 'fabric_items/registry.rs', 'fabric_items/assets.rs', 'fabric_items/states.rs', 'fabric_items/screens.rs', 'fabric_items/runtime.rs', 'polymer.rs', 'game/network/remote/fabric_runtime.rs', 'game/network/remote/fabric_item_tests.rs')]
        fabric_files.extend(sorted((horizon / 'crates/horizon-client/src/fabric_items/runtime').rglob('*.rs')))
        paths.extend(fabric_files)
        paths.append(horizon / "crates/horizon-client-render/src/gfx/panorama/custom.rs")
        paths.extend(horizon / 'crates' / name for name in (
            'hzr-export/src/models.rs', 'hzr-export/src/mod_layers.rs',
            'hzr-bytecode/src/classfile.rs', 'hzr-bytecode/src/lib.rs', 'hzr-bytecode/src/flow.rs', 'hzr-bytecode/src/mixin.rs',
            'hzr-export-models/src/content.rs', 'hzr-export-models/src/components.rs', 'hzr-export-models/src/semantic.rs',
            'hzr-export-models/src/vanilla-behavior-1.21.1.txt',
            'hzr-export-models/src/vanilla-classes-1.21.1.txt', 'hzr-java-runtime/src/ir.rs',
            'hzr-export-models/src/block_states.rs', 'hzr-export-models/src/screens.rs', 'hzr-export-models/src/lib.rs', 'hzr-export-models/Cargo.toml'))
        for module in ('semantic', 'block_states'):
            paths.extend((horizon / 'crates/hzr-export-models/src' / module).rglob('*.rs'))
        paths.extend(horizon / line[6:] for line in delta if line.startswith('+++ b/')
                     and (horizon / line[6:]).is_file())
        paths.extend([horizon / "Cargo.toml", horizon / "crates/horizon-ios/Cargo.toml",
                      horizon / "crates/horizon-ios/src/lib.rs", horizon / "third_party/winit/src/lib.rs"])
        before = {path: (path.read_bytes(), path.stat().st_mtime_ns) for path in paths}
        run(['bash', 'scripts/prepare-horizon.sh'], env=env)
        assert before == {path: (path.read_bytes(), path.stat().st_mtime_ns) for path in paths}
        shutil.rmtree(horizon / 'crates/horizon-client-render/src/controlify_assets')
        (horizon / 'crates/horizon-client-render/src/gfx/panorama/custom.rs').unlink()
        env['GIT_CEILING_DIRECTORIES'] = str(horizon.parent)
        for path in reversed(fabric_files):
            path.unlink()
        (horizon / 'crates/horizon-client/src/game/network/remote/nclr_live_tests.rs').unlink()
        (horizon / 'crates/horizon-protocol/examples/nclr_acceptance.rs').unlink()
        shutil.rmtree(horizon / 'crates/horizon-client/src/multiversion')
        shutil.rmtree(horizon / 'crates/horizon-protocol/src/adapter/pre_config')
        for patch in reverse_patches:
            patch_path = ROOT / f'patches/{patch}.patch'
            # Dispose of the check tree before doing any work on the fixture.
            with tempfile.TemporaryDirectory(dir=temporary) as check:
                root = Path(check) / 'scratch'
                root.mkdir()
                for line in patch_path.read_text().splitlines():
                    if line.startswith('+++ b/'):
                        file = Path(line[6:])
                        if (horizon / file).is_file():
                            (root / file).parent.mkdir(parents=True, exist_ok=True)
                            shutil.copy2(horizon / file, root / file)
                run(['git', '-C', root, 'apply', '--reverse', '--check', '--unidiff-zero', patch_path],
                    env={**env, 'GIT_CEILING_DIRECTORIES': str(root.parent.resolve())})
            run(['git', '-C', horizon, 'apply', '--reverse', '--unidiff-zero', patch_path], env=env)
        # Source overlays are copied before patches are applied. Remove them in
        # the exact reverse of the preparation sequence for the disposable fixture.
        shutil.rmtree(horizon / 'third_party/winit')
        for crate in reversed(SOURCE_CRATE_OVERLAYS):
            shutil.rmtree(horizon / 'crates' / crate)
        shutil.rmtree(horizon / 'crates/horizon-ios')
        assert not (horizon / 'crates/hzr-community').exists()
        print('PASS fresh vendor tree applies and reverses source and patch overlays; repeated preparation preserves loader and authentication sources')


def check_ipa(ipa, temporary):
    with zipfile.ZipFile(ipa) as original:
        entries = [(entry, original.read(entry)) for entry in original.infolist()]
    manifest_name = next(entry.filename for entry, _ in entries if entry.filename.endswith('/horizon-wasm-std/manifest.json'))
    std_name = next(entry.filename for entry, _ in entries if entry.filename.endswith('/horizon-wasm-std/horizon-wasm-std-1.99.1.wasm'))
    for label in ('missing-member', 'missing-manifest', 'changed-member', 'rewritten-inventory'):
        candidate = temporary / f'{label}.ipa'
        with zipfile.ZipFile(candidate, 'w', zipfile.ZIP_DEFLATED) as output:
            for entry, data in entries:
                if entry.filename == std_name and label in ('missing-member', 'rewritten-inventory'):
                    continue
                if entry.filename == manifest_name:
                    if label == 'missing-manifest':
                        continue
                    if label == 'rewritten-inventory':
                        manifest = json.loads(data)
                        manifest['members'] = [m for m in manifest['members'] if m['file'] != Path(std_name).name]
                        data = json.dumps(manifest).encode()
                if entry.filename == std_name and label == 'changed-member':
                    data += section(0, name('changed'))
                output.writestr(entry, data)
        run(['python3', 'scripts/verify-wasm-ipa.py', candidate], success=False, contains=('IPA WASM check failed:',))
        assert not candidate.with_suffix('.manifest.json').exists()
        print(f'PASS final IPA rejects {label}')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--prepare-only', action='store_true')
    parser.add_argument('--verifier', type=Path)
    parser.add_argument('--ipa', type=Path)
    parser.add_argument('--linux-guest', type=Path, help='ABI 1 Preview 1 HMOD built on x86_64 Linux')
    args = parser.parse_args()
    if args.prepare_only:
        if args.ipa:
            parser.error("--prepare-only cannot check an IPA")
        check_preparation()
        return
    if args.verifier is None:
        target = run(['bash', '-c', 'ROOT="$PWD"; source scripts/build-paths.sh; echo "$TARGET_DIR"'])
        args.verifier = Path(target.strip()) / "fast/nclr-wasm-verify"
    with tempfile.TemporaryDirectory(prefix='nclr-wasm-regression-') as temporary:
        temporary = Path(temporary)
        check_linux_std(args.verifier, temporary, args.linux_guest)
        check_loader(args.verifier, temporary)
        check_preflight(temporary)
        check_preparation()
        if args.ipa:
            check_ipa(args.ipa, temporary)


if __name__ == '__main__':
    main()
