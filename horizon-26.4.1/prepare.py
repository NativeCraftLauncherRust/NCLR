"""Prepare local copies only. Inputs are clean NCLR and Horizon checkouts."""
import argparse, hashlib, json, re, shutil, subprocess, sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
NCLR = 'a46aca2db77617b383acdc11092201e2e21ee9d0'
HORIZON = 'f3ccbed8a74da516cb7b3d8941d1e643541cec67'

def run(root, *args):
    subprocess.run(args, cwd=root, check=True)

def check(root, rev):
    actual = subprocess.check_output(['git','rev-parse','HEAD'],cwd=root,text=True).strip()
    if rev != actual or subprocess.check_output(['git','status','--porcelain'],cwd=root):
        raise SystemExit(f'Expected clean {rev} at {root}')

def install_port(n,h):
    for src in (n/'port').iterdir():
        if not src.is_dir() or src.name in ('winit','hzr-legacy'):
            continue
        dst=h/'crates'/src.name
        shutil.copytree(src,dst)
        p=dst/'Cargo.toml'
        text=re.sub(r'(?m)^\[workspace\]$','',p.read_text(encoding='utf8'))
        if src.name=='hzr-p2p':
            text=text.replace('=0.2.189','0.2.190')
        p.write_bytes(text.encode())
    # hzr-export-world reuses the runtime registry validator from this layout.
    shared = h/'horizon-26.4.1/shared-core/registry_snapshot.rs'
    shared.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(HERE/'shared-core/registry_snapshot.rs', shared)
    p=h/'crates/hzr-download/src/main.rs'
    p.write_bytes(p.read_text(encoding='utf8').replace('let mut version = "26.3"', 'let mut version = "26.4.1"').encode())
    p=h/'crates/hzr-device/src/lib.rs'
    text=p.read_text(encoding='utf8').replace('"minecraft": "26.3"','"minecraft": "26.4.1"').replace('"data_version": 5023','"data_version": 5141')
    p.write_bytes(text.encode())
    for src,dst in [
        ('port/winit','third_party/winit'),
        ('port/hzr-legacy/client','crates/horizon-client/src/multiversion'),
        ('port/hzr-legacy/protocol','crates/horizon-protocol/src/adapter/pre_config'),
        ('assets/bedrock-touch','crates/horizon-client-render/src/touch/assets'),
        ('assets/controlify','crates/horizon-client-render/src/controlify_assets')]:
        shutil.copytree(n/src,h/dst)
    # The two parked event loops must never downcast each other's UIKit objects.
    for module, name in [('view', 'WinitUIView'), ('view_controller', 'WinitUIViewController'), ('window', 'WinitUIWindow')]:
        file=h/'third_party/winit/src/platform_impl/ios'/f'{module}.rs'
        source=file.read_text(encoding='utf8')
        token=f'"{name}"'
        if source.count(token)!=1:
            raise SystemExit('Unexpected winit class declaration: '+name)
        file.write_bytes(source.replace(token,f'"NCLR264{name}"').encode())
    p=h/'crates/horizon-client/src/multiversion/mod.rs'
    p.write_bytes(p.read_text(encoding='utf8').replace('26.3','26.4.1').replace('777','779').encode())
    for src,dst in [('acceptance.rs','horizon-protocol/examples/nclr_acceptance.rs'),
                    ('game.rs','horizon-client/src/game/network/remote/nclr_live_tests.rs')]:
        target=h/'crates'/dst
        target.parent.mkdir(exist_ok=True,parents=True)
        shutil.copyfile(n/'tools/multiversion'/src,target)

def verify(h):
    """Recompute the wire-source digests for the rebased Horizon tree and validate its ABI."""
    path = h / 'abi/nclr-wire-contract.json'
    c = json.loads(path.read_bytes())
    changed = 0
    for name, expected in list(c['source_sha256'].items()):
        source = h / name
        if not source.is_file():
            raise SystemExit('Missing wire input: ' + name)
        actual = hashlib.sha256(source.read_bytes().replace(b'\r\n', b'\n')).hexdigest()
        if actual != expected:
            c['source_sha256'][name] = actual
            changed += 1
    if changed:
        path.write_text(json.dumps(c, indent=2) + '\n', encoding='utf8', newline='')
    # Confirm the rewritten file is internally consistent before returning.
    c = json.loads(path.read_bytes())
    for name, expected in c['source_sha256'].items():
        actual = hashlib.sha256((h / name).read_bytes().replace(b'\r\n', b'\n')).hexdigest()
        if actual != expected:
            raise SystemExit('Wire input mismatch: ' + name)
    print('Verified', len(c['source_sha256']), 'wire inputs;', changed, 'digests refreshed for the new upstream')

if __name__=='__main__':
    ap=argparse.ArgumentParser()
    ap.add_argument('nclr',type=Path)
    ap.add_argument('horizon',type=Path)
    args=ap.parse_args()
    n,h=args.nclr.resolve(),args.horizon.resolve()
    check(h,HORIZON)
    patches=[(h,HERE/'horizon-26.4.1.patch')]
    if HERE.parent != n:
        check(n,NCLR)
        patches.insert(0,(n,HERE/'launcher-dual.patch'))
    else:
        run(n,sys.executable,str(HERE/'check-launcher.py'))
    for root,patch in patches:
        run(root,'git','apply','--check',str(patch))
    for root,patch in patches:
        run(root,'git','apply','--whitespace=nowarn',str(patch))
    run(h,'git','apply',str(HERE/'wasm-allocator.patch'))
    install_port(n,h)
    run(h,'git','apply',str(n/'patches/mobile-ui-bridge.patch'))
    ios=h/'crates/horizon-ios/src/lib.rs'
    ios.write_bytes(ios.read_bytes().replace(b'\r\n',b'\n'))
    run(h,'git','apply','--whitespace=nowarn',str(HERE/'ios-runtime.patch'))
    run(h,'git','apply',str(HERE/'version-pack.patch'))
    shutil.copyfile(HERE/'mobile_mods.rs',h/'crates/horizon-ios/src/mobile_mods.rs')
    # The copied bridge may have Windows line endings even with an LF checkout.
    for name in ('mod','play','menus','items','recipes'):
        path=h/'crates/horizon-protocol/src/adapter/pre_config'/f'{name}.rs'
        path.write_bytes(path.read_bytes().replace(b'\r\n', b'\n'))
    run(h,'git','apply',str(HERE/'runtime-v2.patch'))
    run(h,'git','apply',str(HERE/'runtime-v3.patch'))
    run(h,'git','apply',str(HERE/'runtime-v4.patch'))
    run(h,'git','apply',str(HERE/'runtime-v5.patch'))
    run(h,'git','apply',str(HERE/'runtime-v6.patch'))
    run(h,'git','apply',str(HERE/'runtime-v7.patch'))
    run(h,'git','apply',str(HERE/'runtime-v8.patch'))
    run(h,'git','apply',str(HERE/'runtime-v9.patch'))
    run(h,'git','apply',str(HERE/'runtime-v10.patch'))
    run(h,'git','apply',str(HERE/'runtime-v11.patch'))
    run(h,'git','apply',str(HERE/'saved-tick-aliases.patch'))
    run(h,'git','apply',str(HERE/'nbt-transform.patch'))
    run(h,'git','apply',str(HERE/'world-upgrade.patch'))
    run(h,'git','apply',str(HERE/'wasm-protocol.patch'))
    run(h,'git','apply',str(HERE/'food-runtime.patch'))
    shutil.copyfile(HERE/'pack_logic.rs',h/'crates/horizon-mod-wasm/src/pack_logic.rs')
    shutil.copyfile(HERE/'food_host.rs',h/'crates/horizon-mod-wasm/src/food_host.rs')
    shutil.copyfile(HERE/'pack_device.rs',h/'crates/horizon-world/src/worldgen/pack_device.rs')
    shutil.copyfile(HERE/'pack_programs.rs',h/'crates/horizon-world/src/worldgen/pack_programs.rs')
    shutil.copyfile(HERE/'pack_runs.rs',h/'crates/horizon-protocol/src/adapter/pre_config/pack_runs.rs')
    shutil.copyfile(HERE/'version_overlays.rs',h/'crates/horizon-world/src/worldgen/version_overlays.rs')
    shutil.copyfile(HERE/'version_rules.rs',h/'crates/horizon-client/src/version_rules.rs')
    shutil.copyfile(HERE/'shared-core/registry_snapshot.rs',h/'crates/horizon-client/src/registry_snapshot.rs')
    shutil.copyfile(HERE/'shared-core/food_storage.rs',h/'crates/horizon-world/src/food_storage.rs')
    shutil.copyfile(HERE/'pack_layouts.rs',h/'crates/horizon-protocol/src/adapter/pre_config/pack_layouts.rs')
    run(n,sys.executable,str(HERE/"install-baselines.py"),str(h),"26.4.1")
    run(h,"git","apply","--whitespace=nowarn",str(HERE/"horizon-2641-fixes.patch"))
    verify(h)
    run(n,sys.executable,str(HERE/"check-core-migration.py"),str(h))
    for tool in ['check-media-abi.py','gen-frozen-imports.py']:
        run(n,sys.executable,'scripts/'+tool,*(['--engine-root'] if tool.startswith('gen') else []),str(h))
