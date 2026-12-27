"""Check the shared-host water hooks on pristine or previously patched Horizon."""
from pathlib import Path
import runpy
import sys
import tempfile

install = runpy.run_path(str(Path(__file__).with_name("install-save-session.py")))["install_water_ticks"]
source = Path(sys.argv[1]) / "crates/horizon-world/src"
with tempfile.TemporaryDirectory() as sandbox:
    root = Path(sandbox)
    shapes = root / "level/shapes.rs"
    processor = root / "worldgen/structure/processor.rs"
    hook = "crate::save_session::fluid_delay(false, false)"
    for target in (shapes, processor):
        target.parent.mkdir(parents=True)
        text = (source / target.relative_to(root)).read_text("utf8")
        target.write_bytes(text.replace(hook, "5").encode())
    original = shapes.read_bytes()
    valid = processor.read_bytes()
    for invalid in (valid.replace(b"previous.kind(), 5", b"previous.kind(), 6"), valid + valid):
        processor.write_bytes(invalid)
        try:
            install(root)
        except ValueError:
            pass
        else:
            raise AssertionError("unexpected structure placement code accepted")
        assert shapes.read_bytes() == original and processor.read_bytes() == invalid
    processor.write_bytes(valid)
    for _ in range(2):
        install(root)
        for path, count, before in [(shapes, 1, original), (processor, 2, valid)]:
            patched = path.read_bytes()
            assert patched.count(hook.encode()) == count
            assert patched.replace(hook.encode(), b"5") == before
print("PASS water tick hooks, repeat installation and unchanged files on source drift")
