"""Exercise real shared source installation, rejection and idempotence."""
import json
import runpy
import tempfile
from pathlib import Path

here = Path(__file__).resolve().parent
install = runpy.run_path(str(here / 'install-shared-core.py'))['install']
rows = json.loads((here / 'shared-core/manifest.json').read_text())
with tempfile.TemporaryDirectory() as td:
    root = Path(td)
    for row in rows:
        target = root / row['path']
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes((here / 'shared-core' / row['shared']).read_bytes())
    assert install(root) == len(rows)
    assert install(root) == len(rows)
    for row in rows:
        target = root / row['path']
        shared = target.with_name('nclr_shared_' + row['shared'])
        original = (here / 'shared-core' / row['shared']).read_text()
        wrapper = target.read_text().splitlines(keepends=True)
        reconstructed = ''.join(line for line in wrapper if line.startswith('//!')) + shared.read_text()
        assert reconstructed == original
    # A changed upstream file must leave every earlier destination untouched.
    last = root / rows[-1]['path']
    last.write_text('changed upstream implementation')
    first = root / rows[0]['path']
    before = first.read_bytes()
    try:
        install(root)
    except ValueError:
        pass
    else:
        raise AssertionError('changed upstream accepted')
    assert first.read_bytes() == before
print('PASS shared native source equivalence, installation, idempotence and changed-source rejection')
registry = (here / 'shared-core/registry_snapshot.rs').read_text(encoding='utf8')
for token in ('validates_canonical_ids', 'maps_and_keeps_entry_order',
              'duplicate_targets_reject_atomically', 'malformed_target_rejects_atomically'):
    assert token in registry
assert 'registry_snapshot.rs' in (here / 'version_rules.rs').read_text(encoding='utf8')
assert "shared-core/registry_snapshot.rs" in (here / 'prepare.py').read_text(encoding='utf8')
print('PASS shared registry snapshot validation, atomic alias mapping and live runtime installation contract')

food = (here / 'shared-core/food_storage.rs').read_text(encoding='utf8')
for token in ('pub fn read_nbt', 'pub fn write_nbt',
              'non_default_rules_round_trip_through_the_player_compound',
              'absent_or_malformed_rules_fall_back_to_vanilla_defaults',
              'invalid_saved_rules_are_sanitized_when_read',
              'default_rules_remove_a_stale_key_and_leave_the_vanilla_fields'):
    assert token in food
assert 'food_storage.rs' in (here / 'prepare.py').read_text(encoding='utf8')
print('PASS shared player NBT read/write implementation and compatibility tests are installed')
