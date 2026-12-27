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
# Resource work outlives UI selection. Both functions must be captured
# together, including their linked-host fallbacks, before the job starts.
pinned = {'horizon_ios_assemble_from_jar': 'assemble', 'horizon_ios_free_string': 'releaseMessage'}
start = source.index('void *engine = scope ?: NCLRSharedHost();')
job = source[start:source.index('\n}', start)]
capture, work = job.split('self.preparing = YES;', 1)
for name, alias in pinned.items():
    typ = f'__typeof__(&{name})'
    binding = f'{typ} {alias} = engine ? ({typ})dlsym(engine, "{name}") : &{name};'
    if (binding not in ' '.join(capture.split()) or 'if (!assemble || !releaseMessage)' not in capture
            or work.count(alias + '(') != 1 or name in wrapped):
        raise SystemExit('Wrong pinned resource dispatch: ' + name)
wrapped.update(pinned)
if required != wrapped or len(required) != 51:
    raise SystemExit(f'Engine symbol mismatch: {required ^ wrapped}, count={len(required)}')
for version, protocol in [('26.3', 777), ('26.4.1', 779)]:
    data = (here / 'website/download/engines' / (version + '.json')).read_bytes()
    profile = json.loads(data)
    if (hashlib.sha256(data).hexdigest() not in source or
            profile['version'] != version or profile['protocol'] != protocol or
            profile['modABI'] != 1 or profile['versions'][0]['id'] != version):
        raise SystemExit('Unexpected profile for ' + version)
# Compare the hand-written Objective-C surface against explicit Swift exports.
header = (ios / 'NCLRDownloadCenter.h').read_text(encoding='utf8')
header = header.split('@interface NCLRVersionPacks : NSObject', 1)[1].split('@end', 1)[0]
swift = (ios / 'NCLRVersionPacks.swift').read_text(encoding='utf8')
selectors = set(re.findall(r'@objc\(([\w:]+)\)', swift)) - {'NCLRVersionPacks'}
declared = set()
for method in re.findall(r'^\+ \([^)]+\)([^;]+);', header, re.M):
    declared.add(''.join(re.findall(r'\b\w+:', method)) or method.strip())
if selectors != declared or len(selectors) != 8:
    raise SystemExit(f'Version pack bridge mismatch: {selectors ^ declared}')
# Conflicting dispatch macros can silently bind a callback to another entry.
for name in required - pinned.keys():
    macros = re.findall(r'^#define ' + name + r' (.+)$', source + '\n' + community, re.M)
    if len(macros) != 1 or f'Symbol("{name}",' not in macros[0] or '&' + name not in macros[0]:
        raise SystemExit('Wrong dispatch mapping: ' + name)
for key in ['NCLRRunningSharedPacks', 'NCLRSharedGameSettingsInitialized', 'NCLRModsEnabled']:
    if f'NCLRVersionKey(@"{key}")' not in source:
        raise SystemExit('Unscoped instance preference: ' + key)
if source.count('cadence != NCLRActiveGame || !atomic_load(&NCLRGameRunning)') != 2:
    raise SystemExit('Background and foreground observers must both check session ownership')
for name in ("nclr_run_baseline_263","nclr_run_baseline_264"):
    if any(symbol not in source or "_"+symbol not in (ios/"engine-link.sh").read_text(encoding="utf8")
           for symbol in (name,name+"_abi",name+"_selected",name+"_verified")):
        raise SystemExit("Missing baseline bridge: "+name)
print('Checked 8 version pack selectors and session isolation guards')
print('Checked 51 engine symbols and both pinned profiles')

# Storage scope must not follow the executable when ABI 19 hosts protocol 777.
for guard in (
    'return NCLRScopeFramework() ?: NCLRSharedHost();',
    'NCLRHomeForEngine(NCLRScopeFramework())',
    '#define NCLRSlot (NCLRScopeFramework() != NULL)',
    'abi() >= 19 && dlsym(candidate, "nclr_run_baseline_264_verified")',
    'runtimeProtocol != (NCLRSlot ? 779 : 777)',
    'replaceInstance ? NCLRActiveGame : NCLRGameSessions[!NCLRSlot]',
    'if (NCLRActiveGame && !replaceInstance)',
    'NCLRGameSessions[source] != parked',
    '[library.packPreviousID isEqual:NCLRRunningIDs[source]]',
    'restored = [library rollbackPack];',
    'resumeResult != 7 && resumeResult != 8 && [library.packPreviousID',
    'parked.frameworkSlot = source;',
    'NCLRRunningIDs[source] = nil;',
    'NCLRSharedHost() && !runtimePath.length',
    'parked.restartCompletion = ^(int state)',
    'if (state == -7) resumeResult = 7;',
    'if (state == -8) resumeResult = 8;',
    'if (resumeResult == 8) {',
    'finish(state);',
    'NCLRGameSessions[target] = parked;',
    'resume(resources.fileSystemRepresentation, game.fileSystemRepresentation,',
    '(!NCLRSlot ? 0x40000000u : 0)',
):
    if guard not in source:
        raise SystemExit(f'Missing shared host guard: {guard}')
packs = (ios / 'NCLRVersionPacks.swift').read_text(encoding='utf8')
for guard in ('hostABI >> 30', 'hostABI & 0x3fffffff',
              'scope == 0 || scope == 2 || (scope == 1 && abi >= 19)',
              'let legacy = scope != 0', 'core == (legacy ? "26.3" : "26.4.1")',
              'wireProtocol == (legacy ? 777 : 779)'):
    if guard not in packs:
        raise SystemExit(f'Missing catalog scope check: {guard}')
print('Checked shared host routing and scope guards (static)')

# Selection may outlive the UI scope, and resource preparation can be cancelled.
assert 'nclr_host_catalog(hostABI, path, wire, $0)' in packs
assert 'nclr_run_baseline_263_catalog' not in packs
assert 'nclr_host_catalog(uint32_t hostABI,' in (ios / 'NCLRResourceCenter-Bridging.h').read_text()
assert 'echo _nclr_run_baseline_264_catalog' in (ios / 'build.sh').read_text()
assert 'if (!nclr_catalog_matches(hostABI, wire)) return 4;' in source
assert '!NCLRGameSessions[0] && !NCLRGameSessions[1] &&' in source
assert source.index('@implementation NCLRGameLaunchCoordinator') < source.index(
    'atomic_store(&NCLRSharedSelected, true)') < source.index('NCLRActiveGame = cadence;')
assert 'nclr_shared_candidate(loading.runtimePath.lastPathComponent.UTF8String)' in source
for token in ('canBindExistingVersion:', 'bindExistingVersion:', 'toPackHash:',
              'verifiedPath:hash hostABI:hostABI', '使用旧实例', '新建独立实例'):
    if token not in source:
        raise SystemExit(f'Missing legacy instance binding guard: {token}')
picker = source.split("- (void)addVersion {", 1)[1].split("completion:selectPack];", 2)
assert len(picker) == 3
assert picker[0].count("if (!canApplyPack(hash)) return;") == 3
assert "nclr_pack_selection_current(hostABI, NCLRPackABI(), origin == store.selected)" in picker[0]
assert "![NCLRVersionPacks verifiedPath:hash hostABI:hostABI].length" in picker[0]
assert "chooseFrom:self hostABI:hostABI" in picker[0]
assert "installedFrom:self hostABI:hostABI" in picker[1]
assert 'nclr_pack_binding_allowed(' in source and 'nclr_pack_hash_valid(' in source
print('Checked deferred shared execution and pinned catalog routing (static)')
