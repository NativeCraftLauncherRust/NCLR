"""Run isolated Pulley session tests on a prepared Horizon checkout, without an IPA."""
import os
import json
import tempfile
import zipfile
from pathlib import Path
import subprocess
import sys

if len(sys.argv) not in (2, 3):
    raise SystemExit("usage: test-pulley-sessions.py PREPARED_HORIZON [ABI14_PACK_DIR]")
root = Path(__file__).resolve().parents[1]
env = dict(os.environ, NCLR_WORK_ROOT=str(root), NCLR_FIXTURE_ROOT=str(root))
env.pop("NCLR_SESSION_COMPONENTS", None)
prepared = Path(sys.argv[1]).resolve() / "crates/horizon-mod-wasm/src/pulley_session_test.rs"
if prepared.read_text(encoding="utf8") != Path(__file__).with_name(prepared.name).read_text(encoding="utf8"):
    raise SystemExit("prepared checkout has a stale Pulley session test")
# Only materialize named components, never paths supplied by the archive.
scratch = tempfile.TemporaryDirectory(dir=Path(sys.argv[1]).resolve().parent)
if len(sys.argv) > 2:
    for version, wire in [("26.3", 777), ("26.4.1", 779)]:
        dest = Path(scratch.name) / version
        dest.mkdir()
        with zipfile.ZipFile(Path(sys.argv[2]) / (version + ".nclr")) as pack:
            names = {"nclr-engine.json", "api.wasm", "logic.wasm", "clock.wasm", "pacing.wasm", "food_guest.wasm"}
            if "ingress.wasm" in pack.namelist():
                names.add("ingress.wasm")
            if len(pack.infolist()) != len(names) or set(pack.namelist()) != names:
                raise ValueError("unexpected ABI14 components")
            for member in pack.infolist():
                if not 0 < member.file_size <= 65536:
                    raise ValueError("invalid component size")
                (dest / member.filename).write_bytes(pack.read(member))
        meta = json.loads((dest / "nclr-engine.json").read_bytes())
        if (meta["schema"], meta["mod_abi"], meta["core"], meta["protocol"]) != (14, 1, version, wire):
            raise ValueError("wrong engine fixture")
    env["NCLR_SESSION_COMPONENTS"] = scratch.name
suites = [("nclr_pulley_session", ["--ignored", "--test-threads=1"])]
if len(sys.argv) == 2:
    suites.append(("real_87f37a_listener_", ["--test-threads=1"]))
for name, flags in suites:
    command = ["cargo", "test", "--offline", "-p", "horizon-mod-wasm", "--lib",
               "--features", "release-verifier", name, "--", *flags]
    result = subprocess.run(command, cwd=Path(sys.argv[1]).resolve(), env=env,
                            stdout=subprocess.PIPE, text=True, errors="replace")
    print(result.stdout, flush=True)
    result.check_returncode()
    expected = ("nclr_pulley_session", "nclr_pulley_session_legacy_guests") if name.startswith("nclr") else (
        "real_87f37a_listener_toast_add_decodes_old_payload_and_applies_reply",
        "real_87f37a_listener_play_sound_echoes_old_fields_and_lifts_default_effects",
        "real_87f37a_listener_v020_direct_hooks_roundtrip",
    )
    for test in expected:
        if f"::{test} ... ok" not in result.stdout:
            raise SystemExit(f"missing passing test {test}")
