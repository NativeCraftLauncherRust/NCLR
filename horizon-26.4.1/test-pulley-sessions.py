"""Run isolated Pulley session tests on a prepared Horizon checkout, without an IPA."""
import os
from pathlib import Path
import subprocess
import sys

root = Path(__file__).resolve().parents[1]
env = dict(os.environ, NCLR_WORK_ROOT=str(root), NCLR_FIXTURE_ROOT=str(root))
for name, flags in [
    ("nclr_pulley_session", ["--ignored", "--test-threads=1"]),
    ("real_87f37a_listener_", ["--test-threads=1"]),
]:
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
