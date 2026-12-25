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
