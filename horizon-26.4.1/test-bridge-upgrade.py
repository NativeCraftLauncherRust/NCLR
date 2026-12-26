"""Migration tests for published iOS host bridges and unrecognized user changes."""
import runpy, subprocess, tempfile
from pathlib import Path

here = Path(__file__).resolve().parent
install = runpy.run_path(str(here / "install-baselines.py"))["install_bridge"]
with tempfile.TemporaryDirectory() as tmp:
    path = Path(tmp) / "lib.rs"
    for modern, number in [(False, "263"), (True, "264")]:
        symbol = "nclr_run_baseline_" + number
        current = (here / "baseline_bridge.rs").read_text().replace("RUN_BASELINE", symbol)
        for old in ["", "d4911544", "3f06eb45", "32e1356c", "94ebb969", "7fe04769"]:
            text = "// original client\n"
            if old:
                text += subprocess.check_output(["git", "show", old + ":horizon-26.4.1/baseline_bridge.rs"], cwd=here).decode().replace("RUN_BASELINE", symbol)
            path.write_bytes(text.encode())
            install(path, modern)
            expected = path.read_bytes()
            assert expected.startswith(b"// original client") and expected.endswith(current.encode())
            install(path, modern)
            assert path.read_bytes() == expected
            if old:
                custom = (text + "// custom addition\n").encode()
                path.write_bytes(custom)
                try:
                    install(path, modern)
                except ValueError:
                    assert path.read_bytes() == custom
                else:
                    raise AssertionError("overwrote modified bridge")
print("PASS both host bridge upgrades and user change protection")
