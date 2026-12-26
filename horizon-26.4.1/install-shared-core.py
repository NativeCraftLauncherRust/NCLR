"""Install reviewed common native implementations in either prepared engine tree."""
import hashlib
import json
from pathlib import Path

HERE = Path(__file__).resolve().parent / 'shared-core'


def install(root):
    root = Path(root)
    plan = []
    for row in json.loads((HERE / 'manifest.json').read_text(encoding='utf8')):
        target = root / row['path']
        shared = target.with_name('nclr_shared_' + row['shared'])
        data = (HERE / row['shared']).read_bytes()
        # Original source equality is a review gate. Never overwrite a newer
        # upstream implementation or quietly leave a partial shared install.
        if hashlib.sha256(data).hexdigest() != row['sha256']:
            raise ValueError('shared source changed without review: ' + row['area'])
        wrapper = ('// Shared implementation installed by NCLR.\n'
                   'include!("' + shared.name + '");\n').encode()
        lines = data.decode().splitlines(keepends=True)
        docs = []
        while lines and lines[0].startswith('//!'):
            docs.append(lines.pop(0))
        wrapper = ''.join(docs).encode() + wrapper
        body = ''.join(lines).encode()
        if row["area"] == "world_tick":
            body = body.replace(b'let partial = f64::from(clock.partial_tick) + delta as f64 * f64::from(clock.rate);', b'let partial = horizon_client::hunger::baseline_rules::clock_step(\n        clock.partial_tick, delta, clock.rate,\n    ).unwrap_or_else(|| f64::from(clock.partial_tick) + delta as f64 * f64::from(clock.rate));')
        current = target.read_bytes()
        if current != wrapper and hashlib.sha256(current).hexdigest() != row['sha256']:
            raise ValueError('review changed native implementation: ' + row['path'])
        if hashlib.sha256(body).hexdigest() != row['content_sha256']:
            raise ValueError('shared content digest mismatch: ' + row['area'])
        if shared.exists() and shared.read_bytes() != body and not (
                row["area"] == "world_tick" and shared.read_bytes() == data and current == wrapper):
            raise ValueError('conflicting shared implementation: ' + str(shared))
        plan.append((target, shared, wrapper, body))
    for target, shared, wrapper, data in plan:
        shared.write_bytes(data)
        target.write_bytes(wrapper)
    return len(plan)


if __name__ == '__main__':
    import sys
    print('Installed', install(Path(sys.argv[1])), 'shared native implementations')
