#!/usr/bin/env python3
"""Exercise the launcher's Objective-C pack implementation on macOS."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import tomllib
import zipfile

ROOT = Path(__file__).resolve().parents[1]


def check(tmp, samples):
    driver = tmp / 'driver'
    subprocess.run(['xcrun', '--sdk', 'macosx', 'clang', '-fobjc-arc', '-O2', '-Wall', '-Werror',
                    '-framework', 'Foundation', '-lz', ROOT / 'ios/NCLRInstancePack.m',
                    ROOT / 'tests/instance-pack.m', '-o', driver], check=True,
                   env={k: v for k, v in os.environ.items() if k != 'IPHONEOS_DEPLOYMENT_TARGET'})
    home, shared = tmp / 'instance', tmp / 'shared'
    java = home / 'mods-java/1.21.1'
    request = tmp / 'input.json'
    params = dict(instance=dict(name='农场', loader='Fabric', gameVersion='1.21.1', useSharedResources=True),
                  shared=str(shared), mods={}, compat=False)

    def run(op, source, destination, ok=True):
        request.write_text(json.dumps(params))
        result = subprocess.run([driver, op, request, source, destination], capture_output=True, text=True)
        assert result.returncode == (0 if ok else 1), (source, destination, result)
        if not ok:
            assert not destination.exists() and 'no diagnostic' not in result.stderr, result
        return result.stdout.strip()

    def put(path, data):
        path.parent.mkdir(exist_ok=True, parents=True)
        path.write_bytes(data)

    def mod(path, converted=False):
        path.parent.mkdir(exist_ok=True, parents=True)
        with zipfile.ZipFile(path, 'w') as package:
            desc = 'Imported from a Fabric JAR (1.21.1)' if converted else 'Native'
            package.writestr('horizon-mod.toml', f'id = "example"\ndescription = "{desc}"')

    def register(path):
        with zipfile.ZipFile(path) as z:
            info = tomllib.loads(z.read('horizon-mod.toml').decode())
        desc = info.get('description', '')
        params['mods'][path.name] = dict(id=info['id'], jarProfile=desc.startswith('Imported from a Fabric JAR'),
                                         jarVersion='1.21.1' if desc.endswith('(1.21.1)') else '26.3')

    # Preview is bounded and never stages files or follows symlinks.
    sample = tmp / 'library.zip'
    with zipfile.ZipFile(sample, 'w', zipfile.ZIP_DEFLATED) as package:
        package.writestr('assets/', b'')
        package.writestr('assets/icon.png', b'ignored')
        package.writestr('pack.mcmeta', b'{}')
        package.writestr('pack.png', b'icon')
        package.writestr('preview.jpg', b'preview')
        package.writestr('fabric.mod.json', b'x' * 262145)
    assert set(json.loads(run('library', sample, tmp / 'info'))) == {'pack.mcmeta', 'icon'}
    assert json.loads(run('library', sample, tmp / 'art')) == ['preview']
    folder = tmp / 'library'
    put(folder / 'horizon-shaders.toml', b'name = "Sky"')
    (folder / 'icon.png').symlink_to(sample)
    assert json.loads(run('library', folder, tmp / 'info')) == ['horizon-shaders.toml']
    put(sample, b'not a zip')
    assert not json.loads(run('library', sample, tmp / 'info'))

    mod(home / 'horizon-mods/原生.hmod')
    mod(java / '转换.hmod', True)
    register(home / 'horizon-mods/原生.hmod')
    register(java / '转换.hmod')
    put(home / 'horizon-mods.txt', b'mod.example:false')
    put(java / 'horizon-mods.txt', b'mod.example:true\nmod.disabled:false')
    put(java / 'semantic/choices.json', b'{}')
    put(java / 'semantic/llm-logs/private.json', b'private')
    put(java / 'originals/private.jar', b'private')
    put(home / 'options.txt', b'lang:zh_cn\nresourcePacks:old')
    put(home / 'horizon-graphics.txt', b'fov:85\npickedShaderPack:old')
    put(home / 'saves/world/level.dat', b'private')
    put(home / 'servers.dat', b'private')
    put(home / 'account-settings.json', b'private')
    put(home / 'config/a/empty', b'')
    put(home / 'config/a/options.json', b'A' * 200000)
    put(home / 'icon.png', b'icon')
    put(shared / 'options.txt', b'lang:en_us\nresourcePacks:shared')
    put(shared / 'horizon-graphics.txt', b'pickedShaderPack:light')
    put(shared / 'resourcepacks/纹理包/assets/雪.png', b'texture')
    put(shared / 'resourcepacks/pack.zip', b'zip')
    put(shared / 'shaderpacks/light.hshader', b'light')
    (home / 'resourcepacks').symlink_to(shared / 'resourcepacks')
    (home / 'config/link').symlink_to(home / 'servers.dat')
    pack = tmp / 'good.nclrpack'
    run('export', home, pack)
    with zipfile.ZipFile(pack) as archive:
        assert archive.testzip() is None
        manifest = json.loads(archive.read('nclr-pack.json'))
        assert 'menuBackgrounds' not in manifest
        assert manifest['allLocal'] is True and manifest['compatibilityMode'] is False
        assert manifest['name'] == '农场' and str(tmp) not in str(manifest)
        payload = {e['path']: archive.read(e['path']) for e in manifest['files']}
        assert len(payload) == 12, payload.keys()
        assert all(b'private' not in data for data in payload.values())
        for entry in manifest['files']:
            data = payload[entry['path']]
            assert len(data) == entry['size'] and hashlib.sha256(data).hexdigest() == entry['sha256']
    restored = tmp / 'restored'
    assert run('import', pack, restored) == 'fabric1.21.1'
    assert (restored / 'options.txt').read_text() == 'lang:zh_cn\nresourcePacks:shared'
    assert (restored / 'horizon-graphics.txt').read_text() == 'fov:85\npickedShaderPack:light'
    for root, rel in [(home, 'horizon-mods/原生.hmod'), (home, 'mods-java/1.21.1/转换.hmod'),
                      (home, 'mods-java/1.21.1/horizon-mods.txt'), (home, 'mods-java/1.21.1/semantic/choices.json'),
                      (home, 'config/a/empty'), (home, 'config/a/options.json'), (home, 'icon.png'),
                      (shared, 'resourcepacks/纹理包/assets/雪.png'), (shared, 'shaderpacks/light.hshader'),
                      (shared, 'resourcepacks/pack.zip')]:
        assert (restored / rel).read_bytes() == (root / rel).read_bytes(), rel
    assert not (restored / 'resourcepacks').is_symlink()
    print('PASS mixed HMods, UTF-8, settings, shared resources, shader, exclusions and empty files')

    def repack(case, contents=payload, ok=False, **fields):
        variant = tmp / (case + '.nclrpack')
        with zipfile.ZipFile(variant, 'w', compression=zipfile.ZIP_DEFLATED) as z:
            z.writestr('nclr-pack.json', json.dumps(manifest | fields))
            for key, value in contents.items():
                z.writestr(key, value)
        return run('import', variant, tmp / case, ok=ok)

    assert repack('deflate', ok=True) == 'fabric1.21.1'
    repack('missing', {k: v for k, v in payload.items() if k != 'icon.png'})
    repack('extra', payload | {'unlisted': b'unlisted'})
    repack('corrupt', payload | {'icon.png': b'fake'}, compatibilityMode=True)
    repack('invalid', compatibilityMode=[])
    repack('remote', allLocal=False)
    repack('unknown', profile='unknown')
    assert repack('fallback', profile='unknown', compatibilityMode=True, ok=True) == 'native26.3'
    damaged = tmp / 'damaged.nclrpack'
    raw = pack.read_bytes()
    for case, data in [('truncated', raw[:-1]), ('empty', b''), ('header', b'bad!' + raw[4:])]:
        damaged.write_bytes(data)
        run('import', damaged, tmp / case, ok=False)
    for i, bad in enumerate(['../escape', 'config/../escape', 'config//x', 'config/./x', 'config/\0x',
                             'settings/.nclr-instance-id', 'settings/servers.dat', 'config/A/EMPTY']):
        altered = {bad if k == 'icon.png' else k: v for k, v in payload.items()}
        records = [dict(e, path=bad) if e['path'] == 'icon.png' else e for e in manifest['files']]
        repack(f'bad-{i}', altered, compatibilityMode=True, files=records)
    assert not (tmp / 'escape').exists()
    # Keep the count, use a second instance of an already listed file, and
    # omit the last entry. A manifest must describe every file exactly once.
    repack('repeated-entry', files=manifest['files'][:-1] + [manifest['files'][0]], compatibilityMode=True)
    print('PASS compressed input, missing/extra/corrupt files, invalid headers, unsafe and duplicate paths')

    params['mods']['原生.hmod']['versionMismatch'] = True
    run('import', pack, tmp / 'api-mismatch', ok=False)
    run('export', home, tmp / 'api-mismatch.nclrpack', ok=False)
    params['mods']['原生.hmod']['versionMismatch'] = False
    params['mods']['转换.hmod']['jarVersion'] = '26.3'
    run('import', pack, tmp / 'mismatch', ok=False)
    run('export', home, tmp / 'mismatch.nclrpack', ok=False)
    put(home / 'horizon-mods/unreadable.hmod', b'opaque')
    put(home / 'mods-java/26.3/older.hmod', b'older')
    put(home / 'mods-java/older.hmod', b'flat')
    put(home / 'mods-java/26.3/horizon-mods.txt', b'mod.older:true')
    put(home / 'mods-java/26.3/semantic/choices.json', b'{"entries":{}}')
    params['mods']['原生.hmod']['versionMismatch'] = True
    params['compat'] = True
    permissive = tmp / 'permissive.nclrpack'
    run('export', home, permissive)
    with zipfile.ZipFile(permissive) as archive:
        assert json.loads(archive.read('nclr-pack.json'))['compatibilityMode'] is True
    assert run('import', permissive, tmp / 'compat') == 'fabric1.21.1'
    for path in ['mods-java/1.21.1/转换.hmod', 'mods-java/26.3/older.hmod', 'horizon-mods/unreadable.hmod',
                 'horizon-mods/原生.hmod', 'horizon-mods.txt', 'mods-java/26.3/horizon-mods.txt',
                 'mods-java/1.21.1/horizon-mods.txt', 'mods-java/26.3/semantic/choices.json',
                 'mods-java/1.21.1/semantic/choices.json']:
        assert (tmp / 'compat' / path).read_bytes() == (home / path).read_bytes()
    assert (tmp / 'compat/mods-java/26.3/older (2).hmod').read_bytes() == b'flat'
    assert not (tmp / 'compat/mods-java/1.21.1/older.hmod').exists()
    print('PASS relaxed export and import retain unreadable and mismatched mods, separate version settings and flat imports')
    params['mods']['原生.hmod']['versionMismatch'] = False

    # An inactive Fabric directory must not replace the native switch file.
    # The older 26.3 flat directory may contain a name that is also in the
    # active directory. Preserve both files without silently overwriting one.
    params.update(compat=False)
    params['instance'].update(loader='Native', gameVersion='26.3', useSharedResources=False)
    native = tmp / 'native'
    put(native / 'horizon-mods.txt', b'mod.example:false')
    put(native / 'mods-java/26.3/horizon-mods.txt', b'mod.example:true')
    mod(native / 'horizon-mods/原生.hmod')
    native_pack = tmp / 'native.nclrpack'
    run('export', native, native_pack)
    assert run('import', native_pack, tmp / 'native-out') == 'native26.3'
    assert (tmp / 'native-out/horizon-mods.txt').read_bytes() == b'mod.example:false'
    assert not (tmp / 'native-out/mods-java').exists()
    params['instance'].update(loader='Fabric', useSharedGameSettings=True)
    put(shared / 'options.txt', b'lang:ja_jp\nresourcePacks:global')
    put(native / 'options.txt', b'lang:fr_fr')
    put(native / 'mods-java/26.3/x.hmod', b'new')
    put(native / 'mods-java/x.hmod', b'old')
    params['mods']['x.hmod'] = dict(id='x', jarProfile=True, jarVersion='26.3')
    params['mods']['x (2).hmod'] = params['mods']['x.hmod']
    legacy = tmp / 'legacy.nclrpack'
    run('export', native, legacy)
    assert run('import', legacy, tmp / 'fabric-out') == 'fabric26.3'
    assert (tmp / 'fabric-out/options.txt').read_bytes() == (shared / 'options.txt').read_bytes()
    out26 = tmp / 'fabric-out/mods-java/26.3'
    assert (out26 / 'horizon-mods.txt').read_bytes() == b'mod.example:true'
    assert (out26 / 'x.hmod').read_bytes() == b'new'
    assert (out26 / 'x (2).hmod').read_bytes() == b'old'
    print('PASS native and Fabric 26.3 switches, full settings share and legacy name collisions')

    if samples:
        src, dest = tmp / 'real', tmp / 'roundtrip'
        (src / 'horizon-mods').mkdir(parents=True)
        (src / 'mods-java/1.21.1').mkdir(parents=True)
        for file in [ROOT / 'fixtures/wasm-smoke/wasm_smoke.hmod', *sorted(samples.glob('*.hmod'))]:
            register(file)
            subdir = 'mods-java/1.21.1' if params['mods'][file.name]['jarProfile'] else 'horizon-mods'
            shutil.copyfile(file, src / subdir / file.name)
        params.update(compat=False)
        params['instance'].update(gameVersion='1.21.1', useSharedResources=False, useSharedGameSettings=False)
        exported = tmp / 'real.nclrpack'
        run('export', src, exported)
        run('import', exported, dest)
        mods = list(src.rglob('*.hmod'))
        assert len(mods) > 1 and len(mods) == len(list(dest.rglob('*.hmod')))
        for file in mods:
            with file.open('rb') as before, (dest / file.relative_to(src)).open('rb') as after:
                assert hashlib.file_digest(before, 'sha256').digest() == hashlib.file_digest(after, 'sha256').digest()
        print(f'PASS {len(mods)} actual HMods, {exported.stat().st_size:,} bytes, SHA-256 matches')


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='nclr-pack-test-') as folder:
        check(Path(folder), Path(sys.argv[1]) if len(sys.argv) > 1 else None)
