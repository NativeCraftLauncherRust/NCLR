"""Audit native single-core entry points after NCLR patches are prepared."""
import argparse, json, hashlib
import runpy, shutil, tempfile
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
install_shared = runpy.run_path(str(Path(__file__).with_name("install-shared-core.py")))["install"]
with tempfile.TemporaryDirectory(prefix="nclr-core-audit-") as temporary:
 audit_root = Path(temporary)
 for row in rows:
  source = root / row["path"]
  target = audit_root / row["path"]
  target.parent.mkdir(parents=True, exist_ok=True)
  shutil.copyfile(source, target)
 install_shared(audit_root)
 for row in rows:
  source = audit_root / row["path"]
  content = source.read_bytes()
  sibling = source.with_name("nclr_shared_" + row["shared"])
  if row["shared"].encode() not in content or not sibling.is_file() or hashlib.sha256(sibling.read_bytes()).hexdigest() != row["content_sha256"]:
   raise SystemExit("Missing shared native implementation: " + row["area"])
print("Reviewed shared native implementations:", len(rows))

# Registry construction and save codecs remain native, but their reviewed
# 26.4.1 implementations must match the selected single-core source exactly.
# This guards the prepared engine against drift without claiming these paths
# have moved into a downloadable .nclr module.
SOURCE = Path(__file__).resolve().parents[2] / "single-core-source"
REGISTRY = {
 "crates/horizon-world/src/registry.rs": "41d51db2fe57bc23cecaa586d521d92a3a57a0b2b7765327c2cb0c83334e6e33",
 "crates/horizon-world/src/registry/snapshot.rs": "08fcd2e99d23c5288767b1b06e29b57b4c9b8b1ad2f9d579edaac90098e6bf39",
 "crates/horizon-world/src/registry/saved_cache.rs": "e1620ef07e75d265fbcd5d960ab6f3d9421b5bebb57bee32e6898c04c4a6d2ec",
 "crates/horizon-world/src/food_storage.rs": "b1ce17f2d8ef553cf19e6e915a50933e1ee692a37bdc4e1b4ff9e28189653872",
}
for relative, expected in REGISTRY.items():
 prepared = (root / relative).read_bytes()
 source = (SOURCE / relative).read_bytes()
 if hashlib.sha256(prepared).hexdigest() != expected or prepared != source:
  raise SystemExit("Registry/save source differs from reviewed single-core source: " + relative)
snapshot_tests = (root / "crates/horizon-world/src/registry/snapshot.rs").read_text(encoding="utf8")
save_tests = (root / "crates/horizon-world/src/food_storage.rs").read_text(encoding="utf8")
for token in ("snapshot_roundtrips_the_built_tables", "restore_rejects_beyond_the_tables"):
 if token not in snapshot_tests:
  raise SystemExit("Missing registry snapshot regression test: " + token)
for token in ("non_default_rules_round_trip_through_the_player_compound",
              "absent_or_malformed_rules_fall_back_to_vanilla_defaults",
              "default_rules_remove_a_stale_key_and_leave_the_vanilla_fields"):
 if token not in save_tests:
  raise SystemExit("Missing save compatibility regression test: " + token)
print("Reviewed registry construction/snapshot and player NBT save sources against single-core")

