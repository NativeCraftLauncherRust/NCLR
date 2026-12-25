"""Package admission and actual chunk save callsite patch checks. No IPA build."""
import json
import runpy
import subprocess
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
validate = runpy.run_path(str(HERE / 'inspect-pack.py'))['validate']

def profile(aliases, schema=3):
    return json.dumps(dict(schema=schema, core_protocol=779, saved_tick_aliases=aliases)).encode()

assert validate(profile({'minecraft:block': {'mod:old': 'mod:new'},
                         'minecraft:fluid': {'old:water': 'minecraft:water'}})) == 3
for aliases in (None, [], {'mod:other': {}}, {'minecraft:block': []},
                {'minecraft:block': {'bad': 'mod:new'}},
                {'minecraft:block': {'mod:old': 'mod:old'}},
                {'minecraft:block': {f'mod:a{i}': 'mod:new' for i in range(4097)}}):
    try:
        validate(profile(aliases))
    except (ValueError, AssertionError):
        pass
    else:
        raise AssertionError(f'invalid saved tick aliases accepted {aliases!r}')
try:
    validate(profile({'minecraft:block': {'mod:old': 'mod:new'}}, 2))
except (ValueError, AssertionError):
    pass
else:
    raise AssertionError('old schema accepted new field')

# Apply the committed patch to an isolated real source copy, without modifying it.
source = HERE.parent.parent / 'single-core-source/crates/horizon-client/src/save.rs'
if source.exists():
    with tempfile.TemporaryDirectory() as td:
        root = Path(td)
        target = root / 'crates/horizon-client/src/save.rs'
        target.parent.mkdir(parents=True)
        before = source.read_text(encoding='utf8')
        target.write_text(before, encoding='utf8', newline='\n')
        subprocess.run(['git', 'apply', '--unsafe-paths', str(HERE / 'saved-tick-aliases.patch')], cwd=root, check=True)
        after = target.read_text(encoding='utf8')
        assert after.count('saved_tick_id(') == 2
        assert before[before.index('fn tick_list('):before.index('fn read_ticks(')] == after[after.index('fn tick_list('):after.index('fn read_ticks(')]
        assert before[before.index('fn read_ticks('):before.index('fn fluid_name(')] == after[after.index('fn read_ticks('):after.index('fn fluid_name(')]
        assert 'saved-tick-aliases.patch' in (HERE / 'prepare.py').read_text(encoding='utf8')
    print('PASS actual chunk read callsites patched, writer and NBT parsing unchanged')
else:
    print('SKIP source patch application, prepared source checkout unavailable')
print('PASS saved tick profile admission, limits and legacy schema rejection')
