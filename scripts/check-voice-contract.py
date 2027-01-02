"""Prove the voice adapter leaves the previously frozen file implementation intact."""
import hashlib
import json
import sys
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
for endpoint, api in [('pcm_v1', 'pcm_'), ('options', 'settings_'), ('groups_v1', 'group_'), ('v1', '')]:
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
