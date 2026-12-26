"""Generate unsigned gameplay candidates. Never publish or sign from this command."""
import hashlib, json, runpy, subprocess, sys, tempfile
from pathlib import Path

here = Path(__file__).resolve().parent
package = runpy.run_path(str(here / "release-baselines.py"))["package"]
out = Path(sys.argv[1]).resolve()
out.mkdir(parents=True, exist_ok=True)
with tempfile.TemporaryDirectory(dir=out) as temp:
    guest = Path(temp) / "food.wasm"
    subprocess.run(["node", here/"test-food-guest.mjs", guest], check=True)
    food = guest.read_bytes()
    builds = {}
    for version in ("26.3", "26.4.1"):
        def build():
            return package(version, food_guest=food, clock=True, pacing=True,
                ingress=dict(overdue_ms=50, frame_us=1000 if version=="26.3" else 1250, catchup_us=4000))
        data = build()
        if data != build():
            raise ValueError("non-reproducible candidate")
        identity = json.loads(subprocess.check_output([sys.executable, here/"inspect-pack.py", "--identity"], input=data))
        if identity["core"] != version or identity["abi"] != 12:
            raise ValueError(identity)
        builds[version] = data
    for version, data in builds.items():
        path = out / (version+".nclr")
        path.write_bytes(data)
        print("UNSIGNED CANDIDATE", path, len(data), hashlib.sha256(data).hexdigest())
