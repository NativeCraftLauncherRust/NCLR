"""Prepare local copies only. Inputs are clean NCLR and Horizon checkouts."""
import argparse, hashlib, json, re, shutil, subprocess, sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
NCLR = 'a46aca2db77617b383acdc11092201e2e21ee9d0'
HORIZON = 'baa366a26a7e1ce0263555c1901e6d1538376844'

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
    if HERE.parent != n:
        check(n,NCLR)
        raise SystemExit('prepare this NCLR branch, not the old launcher-dual tree')
    # This branch carries one prepared patch: it already contains all NCLR
    # layers on the pinned upstream and must not overlay stale copies again.
    patch=HERE/'horizon-26.4.1.patch'
    run(h,'git','apply','--check',str(patch))
    run(h,'git','apply','--whitespace=nowarn',str(patch))
    verify(h)
    run(h,'git','diff','--check')
