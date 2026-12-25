"""Audit native single-core entry points after NCLR patches are prepared."""
import argparse, json, hashlib
import runpy
from pathlib import Path
REQUIRED = {
 "world_simulation": ["crates/horizon-client/src/game.rs", "crates/horizon-world/src/lib.rs"],
 "network_state_machine": ["crates/horizon-client/src/game/network", "crates/horizon-protocol/src"],
 "registry": ["crates/horizon-world/src/registry.rs", "crates/horizon-mod-vocab/src/world/datapack_registry.rs"],
 "render_loop": ["crates/horizon-client-render/src/graphics.rs", "crates/horizon-client-render/src/gfx"],
 "save_flow": ["crates/horizon-client/src/game", "crates/horizon-client/src/save"],
}
parser = argparse.ArgumentParser(); parser.add_argument("horizon", type=Path); args = parser.parse_args()
root = args.horizon.resolve(); report = {}; missing = []
for name, paths in REQUIRED.items():
 found = []
 for relative in paths:
  exists = (root / relative).exists(); found.append({"path": relative, "present": exists})
  if not exists: missing.append(f"{name}: {relative}")
 report[name] = found
print(json.dumps({"root": str(root), "checks": report}, indent=2))
if missing: raise SystemExit("Missing native core entry points:\n" + "\n".join(missing))
print("Native core entry-point audit passed for", len(REQUIRED), "subsystems")
shared = runpy.run_path(str(Path(__file__).with_name("install-shared-core.py")))["HERE"]
rows = json.loads((shared / "manifest.json").read_text(encoding="utf8"))
for row in rows:
 source = root / row["path"]
 content = source.read_bytes()
 sibling = source.with_name("nclr_shared_" + row["shared"])
 if row["shared"].encode() not in content or not sibling.is_file() or hashlib.sha256(sibling.read_bytes()).hexdigest() != row["content_sha256"]:
  raise SystemExit("Missing shared native implementation: " + row["area"])
print("Reviewed shared native implementations:", len(rows))

