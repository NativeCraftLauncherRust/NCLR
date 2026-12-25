import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
BUILDER = HERE / "build-nclr-engine.py"

def run(*args):
    return subprocess.run([sys.executable, BUILDER, *map(str, args)],
                          capture_output=True, text=True)

with tempfile.TemporaryDirectory() as td:
    root = Path(td)
    std = root / "std"
    std.mkdir()
    (std / "std.wasm").write_bytes(b"\0asm\1\0\0\0")
    # A ZIP validation package must never be accepted as an engine entry.
    result = run("26.3", "--core",
                 HERE / "website/download/engines/26.3.nclr",
                 "--std-dir", std, "--output", root / "out.nclr")
    assert result.returncode != 0
    assert "invalid WASM module" in result.stderr + result.stdout
    # A module without the production entry ABI must also be refused.
    fake = root / "fake.wasm"
    fake.write_bytes(b"\0asm\1\0\0\0")
    result = run("26.4.1", "--core", fake, "--std-dir", std,
                 "--output", root / "out.nclr")
    assert result.returncode != 0
    assert "missing production engine exports" in result.stderr + result.stdout
print("PASS runnable NCLR builder rejects validation packages and incomplete cores")
