"""Check engine dispatch coverage and pinned website manifests without Xcode."""
import hashlib
import json
import re
from pathlib import Path

here = Path(__file__).resolve().parent
ios = here.parent / 'ios'
source = (ios / 'main_l1.m').read_text(encoding='utf8')
community = (ios / 'NCLRModCommunity.m').read_text(encoding='utf8')
prefix = r'((?:horizon_ios_|nclr_community_|nclr_direct_)\w+)'
required = set(re.findall(r'^            "' + prefix + r'",$', source, re.M))
wrapped = set(re.findall(r'^#define ' + prefix + r' ', source + '\n' + community, re.M))
if required != wrapped or len(required) != 51:
    raise SystemExit(f'Engine symbol mismatch: {required ^ wrapped}, count={len(required)}')
for version, protocol in [('26.3', 777), ('26.4.1', 779)]:
    data = (here / 'website/download/engines' / (version + '.json')).read_bytes()
    profile = json.loads(data)
    if (hashlib.sha256(data).hexdigest() not in source or
            profile['version'] != version or profile['protocol'] != protocol or
            profile['modABI'] != 1 or profile['versions'][0]['id'] != version):
        raise SystemExit('Unexpected profile for ' + version)
print('Checked 51 engine symbols and both pinned profiles')
