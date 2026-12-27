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
  sibling = source.with_name("nclr_shared_" + row["shared"])
  if sibling.exists():
   shutil.copyfile(sibling, target.with_name(sibling.name))
 install_shared(audit_root)
 for row in rows:
  source = audit_root / row["path"]
  content = source.read_bytes()
  sibling = source.with_name("nclr_shared_" + row["shared"])
  if row["shared"].encode() not in content or not sibling.is_file() or hashlib.sha256(sibling.read_bytes()).hexdigest() != row["content_sha256"]:
   raise SystemExit("Missing shared native implementation: " + row["area"])
print("Reviewed shared native implementations:", len(rows))

# The runtime and the actual network RegistryData adapter both compile this
# shared source file. Ensure preparation installed it and the call remains live.
prepared_registry = root / "crates/horizon-client/src/registry_snapshot.rs"
registry_logic = shared / "registry_snapshot.rs"
registry_runtime = root / "crates/horizon-client/src/version_rules.rs"
registry_net = root / "crates/horizon-client/src/net.rs"
if not registry_logic.is_file() or not prepared_registry.is_file() or "registry_snapshot.rs" not in registry_runtime.read_text(encoding="utf8"):
 raise SystemExit("Missing shared registry snapshot logic from version runtime")
if prepared_registry.read_bytes().replace(b"\r\n", b"\n") != registry_logic.read_bytes().replace(b"\r\n", b"\n"):
 raise SystemExit("Prepared registry logic differs from shared implementation")
if "apply_registry_aliases" not in registry_net.read_text(encoding="utf8"):
 raise SystemExit("Shared registry transformation is not connected to RegistryData")
for token in ("validates_canonical_ids", "maps_and_keeps_entry_order", "duplicate_targets_reject_atomically", "malformed_target_rejects_atomically"):
 if token not in registry_logic.read_text(encoding="utf8"):
  raise SystemExit("Missing shared registry regression test: " + token)
print("Shared registry validation and alias mapping are installed on the live RegistryData path")

# Registry construction and save codecs remain native, but their reviewed
# 26.4.1 implementations must match the selected single-core source exactly.
# This guards the prepared engine against drift without claiming these paths
# have moved into a downloadable .nclr module.
REGISTRY = {
 # Prepared BlockRegistry::from_nbt checks save_session::version() on both protocols.
 "crates/horizon-world/src/registry.rs": "3c63f7c0459d308a9bc32e8f9f889a03810ef2ed44e610efc44edcfeb3aa9744",
 "crates/horizon-world/src/registry/snapshot.rs": "08fcd2e99d23c5288767b1b06e29b57b4c9b8b1ad2f9d579edaac90098e6bf39",
 "crates/horizon-world/src/registry/saved_cache.rs": "e1620ef07e75d265fbcd5d960ab6f3d9421b5bebb57bee32e6898c04c4a6d2ec",
}
for relative, expected in REGISTRY.items():
 prepared = (root / relative).read_bytes()
 if hashlib.sha256(prepared.replace(b"\r\n", b"\n")).hexdigest() != expected:
  raise SystemExit("Registry/save source differs from reviewed single-core source: " + relative)
snapshot_tests = (root / "crates/horizon-world/src/registry/snapshot.rs").read_text(encoding="utf8")
save_tests = (shared / "food_storage.rs").read_text(encoding="utf8")
for token in ("snapshot_roundtrips_the_built_tables", "restore_rejects_beyond_the_tables"):
 if token not in snapshot_tests:
  raise SystemExit("Missing registry snapshot regression test: " + token)
for token in ("non_default_rules_round_trip_through_the_player_compound",
              "absent_or_malformed_rules_fall_back_to_vanilla_defaults",
              "default_rules_remove_a_stale_key_and_leave_the_vanilla_fields"):
 if token not in save_tests:
  raise SystemExit("Missing save compatibility regression test: " + token)
print("Reviewed registry construction/snapshot and player NBT save sources against single-core")
shared_food = root / "crates/horizon-world/src/nclr_shared_food_storage.rs"
if not shared_food.is_file() or hashlib.sha256(shared_food.read_bytes().replace(b"\r\n",b"\n")).hexdigest() != next(r["content_sha256"] for r in rows if r["area"] == "save_nbt"):
 raise SystemExit("Missing shared player NBT storage implementation")
food_adapter = root / "crates/horizon-world/src/food_storage.rs"
if 'include!("nclr_shared_food_storage.rs")' not in food_adapter.read_text(encoding="utf8"):
 raise SystemExit("Shared player NBT storage is not installed in the live adapter")
for token in ("non_default_rules_round_trip_through_the_player_compound",
              "absent_or_malformed_rules_fall_back_to_vanilla_defaults",
              "invalid_saved_rules_are_sanitized_when_read",
              "default_rules_remove_a_stale_key_and_leave_the_vanilla_fields"):
 if token not in shared_food.read_text(encoding="utf8"):
  raise SystemExit("Missing shared player NBT compatibility regression: " + token)
print("Shared player NBT read/write is installed with legacy-save regression coverage")

