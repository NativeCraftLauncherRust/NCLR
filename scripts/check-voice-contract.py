"""Prove the voice adapter leaves the previously frozen file implementation intact."""
import hashlib
import json
import sys
import os
import subprocess
import tempfile
from pathlib import Path

root = Path(sys.argv[1])
name = 'crates/horizon-client/src/game/modding/native_config_files.rs'
contract = json.loads((root / 'abi/nclr-wire-contract.json').read_bytes())
source = (root / name).read_text(encoding='utf-8')
before = '7e08c524b51717dc081dd504e89b54e11f3bcb3cdbb1716eb8e3e90d061865e0'

def digest(text):
    return hashlib.sha256(text.encode('utf-8')).hexdigest()

if digest(source) != contract['source_sha256'][name]:
    sys.exit('Voice file adapter differs from the reviewed version')
# On builds containing the map client API, reverse only its reviewed
# ConfigFiles hunks in an isolated copy before applying the original
# voice-adapter proof. Changes outside that exact patch still fail.
if any(row["owner"] == "ClientHost" and row["method"] == "client_save_data_read"
       for row in contract["imports"]):
    patch = Path(__file__).resolve().parents[1] / "patches/nclr-map-client-api.patch"
    with tempfile.TemporaryDirectory(prefix="nclr-voice-contract-") as tmp:
        work = Path(tmp).resolve()
        target = work / name
        target.parent.mkdir(parents=True)
        target.write_bytes(source.encode("utf-8"))
        subprocess.run(["git", "apply", "--reverse", "--unidiff-zero",
                        "--include=" + name, str(patch)], cwd=work, check=True,
                       env=dict(os.environ, GIT_CEILING_DIRECTORIES=str(work.parent)))
        source = target.read_text(encoding="utf-8")
for endpoint, api in [('options', 'settings_'), ('groups_v1', 'group_'), ('v1', '')]:
    prefix = ('    if root.bulk && file.as_str() == "voice_' + endpoint +
              '.bin" && calling_mod(root, file)? == "voicechat" {\n        ')
    for body in ('return Ok(nclr_voice::' + api + 'read());',
                 'nclr_voice::' + (api + 'write' if api else 'command') + '(bytes); return Ok(());'):
        block = prefix + body + '\n    }\n'
        if source.count(block) != 1:
            sys.exit(f'Expected one caller-scoped {endpoint} adapter')
        source = source.replace(block, '', 1)
if digest(source) != before:
    sys.exit('ConfigFiles outside the voice adapter changed')
print('Voice adapter and original ConfigFiles implementation verified')
