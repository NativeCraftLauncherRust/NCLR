#!/usr/bin/env python3
"""Check the ABI-1 append-only extension independently of MOD_ABI."""
import hashlib
import json
from pathlib import Path
import sys


def digest(value):
    return hashlib.sha256(json.dumps(value, sort_keys=True, separators=(",", ":")).encode()).hexdigest()


def check(engine):
    contract = json.loads((engine / "abi/nclr-wire-contract.json").read_bytes())
    legacy = json.loads((engine / "crates/horizon-mod-wasm/src/legacy_abi1.json").read_bytes())
    # e854aca's generated dispatch (including held calls), not its stale imports array.
    checks = [
        ("ABI", contract["mod_abi"], 1),
        ("legacy layout", str(legacy["layout"]), "7170628247135325645"),
        ("legacy profile", digest(legacy), "98dc1d0f6bfb37174d0acf88e994c3a4da3c5d095a1a0ada460e68df1627726f"),
        ("old imports", digest(contract["imports"][:1459]), "7378631af6e92951bce92222e2c55ff7e974609eccc9084d06f72ffc011b3ddb"),
        ("old callbacks", digest(contract["exports"][:846]), "1a4ee94df8c51e7f60e45406e6059fb1ff7c0978dc7c555e68ff88a10d51ea61"),
    ]
    # Freeze the entire published prefix, including the portal and LAN extension.
    # A later release may append entries, never renumber existing dispatch slots.
    checks.extend([
        ("imports 0..2108", digest(contract["imports"][:2109]),
         "f39a3e5596f366289ea39c9c13e1a232ba420e920569b9c0d9fc7733bc85d2da"),
        ("first 1050 callbacks", digest(contract["exports"][:1050]),
         "016a391f412375bc574daec2e971253edc9034c8d4e74132e5a5ba4b552ac034"),
    ])
    # A tool-aware shear is additive; do not disturb the published 0..2114 slots.
    if len(contract["imports"]) > 2115:
        checks.extend([
            ("imports 0..2114", digest(contract["imports"][:2115]),
             "c1ab99625e2a6721a992b44f10e769525d059f50abee85368652b0c0b16ce59e"),
            ("first 1052 callbacks", digest(contract["exports"][:1052]),
             "5c10c60a0c555e198cb2ea587b08fbd4d00d3f61f2f2fa235c5eb396686443a8"),
            ("tool-aware shearing", contract["imports"][2115],
             dict(id=2115, owner="BackendMut", method="mob_shear_with_tool")),
        ])
    # Clock calls are appended after the complete pre-port ABI. Older prepared
    # trees still pass the prior checks, but the new entries must come as a pair.
    if len(contract["imports"]) > 2116:
        checks.extend([
            ("imports 0..2115", digest(contract["imports"][:2116]),
             "77972fed8b41d05dc4109b372f0bdfc4e1633025e898c60161427ec5c37f2723"),
            ("client clock", contract["imports"][2116:2118], [
                dict(id=2116, owner="ClientHost", method="unix_millis"),
                dict(id=2117, owner="ClientHost", method="utc_offset_at"),
            ]),
        ])
    # Keep the numeric quad batch call and the mapper distinct on older and newer SDKs.
    if len(contract["imports"]) > 2118:
        checks.append(("imports 0..2118", digest(contract["imports"][:2119]),
                       "8df23eb56895dcde3f6ac483903ef5df311b2a31ab98f64fbfca47b7b7e61c9d"))
    if len(contract["imports"]) > 2119:
        checks.append(("grid biome mapper", contract["imports"][2119],
                       dict(id=2119, owner="Host", method="register_declarative_biome_mapper")))
    # Freeze the published prefix plus the six new calls. Tags already occupy 2021..2028.
    if len(contract["imports"]) > 2120:
        checks.append(("imports 0..2125", digest(contract["imports"][:2126]),
                       "1f75727e84270f41ee3bd5fba8824a1602c64c1a94b73c789ac411241cdb83de"))
        keys = [(row["owner"], row["method"]) for row in contract["imports"]]
        if len(keys) != len(set(keys)):
            raise SystemExit("Duplicate Wasm import would renumber dispatch slots")
    # The six runtime calls and five callbacks must arrive together.
    if len(contract["imports"]) > 2126 or len(contract["exports"]) > 1052:
        checks.extend([
            ("imports 0..2131", digest(contract["imports"][:2132]),
             "ff347d1af7b190d8920c16b21a1c14bdcdc12f521f4055c6d0f7ff8af2a80e0d"),
            ("first 1057 callbacks", digest(contract["exports"][:1057]),
             "6917e5c2d1116c749d3680c4a2d6ac7da305962dfd525a6caab1b2afd79fc5ef"),
        ])
    methods = ("open", "poll", "seek", "analyze", "pause", "volume", "stop")
    for i, suffix in enumerate(methods, 1459):
        checks.append((suffix, contract["imports"][i], dict(id=i, owner="ClientHost", method="audio_" + suffix)))
    for i, name in enumerate(("media_nonce", "media_local_minutes"), 1466):
        checks.append((name, contract["imports"][i], dict(id=i, owner="ClientHost", method=name)))
    # Later NCLR patches append host calls after the frozen media block. The check runs
    # before those patches too, so verify each appended entry when it is present.
    for i, owner, method in (
        (1468, "ServerHost", "fake_player_shown"),
        (1469, "Backend", "player_food_rules"),
        (1470, "BackendMut", "player_set_food_rules"),
        (1471, "ClientHost", "client_entities_in_range"),
        # On upstream/horizon-2da1c007 the current contract already has 2071
        # imports; trade cycling appends after those, not at main's old 1472/1473.
        (2071, "TradeCycling", "can_cycle_trades"),
        (2072, "TradeCycling", "cycle_trades"),
        # issue #60: the first-person arm host call appended after trade cycling.
        (2073, "BlockEntityDrawContext", "draw_local_player_arm"),
        # issue #56: infest conversion and Bat target accessors, appended after #60.
        (2074, "BackendMut", "level_set_infested"),
        (2075, "Backend", "mob_bat_target"),
        (2076, "BackendMut", "mob_set_bat_target"),
        # issue #56: wasm custom Goal registration, appended after the host calls above.
        (2077, "Registrar", "attach_wasm_goal"),
        # mod API: player as a carrier for one mob and a custom riding seat.
        (2090, "BackendMut", "entity_set_riding_offset"),
    ):
        if len(contract["imports"]) > i:
            checks.append((f"appended call {i}", contract["imports"][i], dict(id=i, owner=owner, method=method)))
    # These imports are required on current builds, including reused SDK trees.
    for i, method in enumerate(("panel_search_rect", "recipe_catalysts", "recipe_fluids"), 2094):
        checks.append((f"recipe viewer call {i}", contract["imports"][i:i+1],
                       [dict(id=i, owner="ClientHost", method=method)]))
    # The numeric SDK shipped the first 1,468 import IDs and 843 callbacks.
    # Validate every slot, including held-object calls formerly left null.
    media_path = engine / "crates/horizon-mod-wasm/src/legacy_nclr_media.json"
    if media_path.is_file():
        media = json.loads(media_path.read_bytes())
        expected = [[row["owner"], row["method"]] for row in contract["imports"][:1468]]
        callbacks = [[row["id"], row["owner"], row["method"]] for row in contract["exports"][:843]]
        if media["imports"] != expected or media["exports"] != callbacks:
            raise SystemExit("NCLR legacy SDK dispatch table differs from frozen ABI 1")
    # The numeric SDK shipped the first 1,468 import IDs and 843 callbacks.
    # Validate every slot, including held-object calls formerly left null.
    media_path = engine / "crates/horizon-mod-wasm/src/legacy_nclr_media.json"
    if media_path.is_file():
        media = json.loads(media_path.read_bytes())
        expected = [[row["owner"], row["method"]] for row in contract["imports"][:1468]]
        callbacks = [[row["id"], row["owner"], row["method"]] for row in contract["exports"][:843]]
        if media["imports"] != expected or media["exports"] != callbacks:
            raise SystemExit("NCLR legacy SDK dispatch table differs from frozen ABI 1")
    # The 87f37a build ships the rebuilt member. Historical std members in
    # ios/wasm-std are pinned by scripts/check-ios-features.py; the loader accepts
    # each only by its exact sha256 and only for the old numeric layouts.
    std = Path(__file__).resolve().parents[1] / "ios/wasm-std"
    for name, expected in (
        ("horizon-wasm-std-1.99.1.wasm", "c1d04e08fb402134fb849ae6cb5d5af518c1e5612d715a75b3757c2a5bd3ec5f"),
    ):
        checks.append((name, hashlib.sha256((std / name).read_bytes()).hexdigest(), expected))
    for label, actual, expected in checks:
        if actual != expected:
            raise SystemExit(f"NCLR media compatibility mismatch in {label}")
    print(f"ABI 1: legacy profile, {len(contract['imports'])} imports and "
          f"{len(contract['exports'])} callbacks checked")


if __name__ == "__main__":
    check(Path(sys.argv[1]))
