"""Inspect official runtime archives offline. No module is executed or extracted."""
import io
import json
import math
import tomllib
from pathlib import Path
import re
import sys
from zipfile import ZipFile

HERE = Path(__file__).resolve().parent
ENTRY = "assets/nclr_runtime/runtime-v2.json"
LIMIT = 256 * 1024
TABLES = (HERE.parent / "port/hzr-legacy/protocol/tables.rs").read_text(encoding="utf8")
LEGACY = {int(p): (inc, out) for p, inc, out in re.findall(
    r'protocol: (\d+),\s+name: "[^"]+",\s+incoming: (PACKETS_\d+),\s+outgoing: (PACKETS_\d+),', TABLES
) if int(p) < 764}
PACKETS = {name: json.loads(array) for name, array in re.findall(
    r'const (PACKETS_\d+): &\[&str\] = &(\[.*?\]);', TABLES
)}
MODERN = json.loads((HERE / "play-ids.json").read_bytes())


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def unique(pairs):
    out = {}
    for key, value in pairs:
        require(key not in out, "duplicate " + key)
        out[key] = value
    return out


def integer(n, low, high):
    return type(n) is int and low <= n <= high


def number(n, high):
    return type(n) in (float, int) and 0 <= n <= high and math.isfinite(n)


def validate_rules(rules):
    limits = {"hive_capacity": 64, "heal_ticks": 12000, "food_ticks": 12000}
    floats = {"heal_amount": 20, "strength_factor": 10, "weakness_penalty": 10,
              "climb_horizontal": 2, "climb_descent": 2, "climb_ascent": 2}
    toggles = {"berry_pricks", "peaceful_regeneration", "climb_collision"}
    require(type(rules) is dict, "expected gameplay object")
    for key, value in rules.items():
        if key in limits:
            require(integer(value, 1, limits[key]), key)
        elif key in floats:
            require(number(value, floats[key]), key)
        elif key in toggles:
            require(type(value) is bool, key)
        elif key in {"villager_food", "villager_pickup", "weapon_bonus"}:
            require(type(value) is dict, key)
            for item, v in value.items():
                require(len(item) <= 128 and re.fullmatch(r"[a-z0-9_./-]+:[a-z0-9_./-]+", item), item)
                require({"villager_food": integer(v, 0, 64), "villager_pickup": type(v) is bool,
                         "weapon_bonus": number(v, 128)}[key], key)
        else:
            raise ValueError("unknown gameplay field " + key)


def layout(wire, direction, moves):
    require(wire in LEGACY, "named moves require a legacy codec")
    original = PACKETS[LEGACY[wire][direction]]
    slots = {i: name for i, name in enumerate(original) if name}
    pending = {}
    for name, target in moves:
        require(name and type(name) is str and original.count(name) == 1, "unknown or ambiguous packet")
        require(integer(target, 0, 511) and target not in pending, "bad packet number")
        source = original.index(name)
        require(source in slots, "duplicate packet")
        pending[target] = slots.pop(source)
    require(not slots.keys() & pending.keys(), "packet number in use")
    return slots | pending


def validate(data):
    require(len(data) <= LIMIT, "oversize profile")
    doc = json.loads(data.decode("utf8"), object_pairs_hook=unique)
    require(type(doc) is dict and doc.keys() <= {"schema", "core_protocol", "gameplay", "protocols"}, "schema")
    require(integer(doc.get("schema"), 2, 2) and integer(doc.get("core_protocol"), 779, 779), "core")
    validate_rules(doc.get("gameplay", {}))
    rows = doc.get("protocols", [])
    require(type(rows) is list and len(rows) <= 128, "protocols")
    seen = set()
    for row in rows:
        require(type(row) is dict and row.keys() <= {"wire", "label", "chat_limit", "allow_transfer", "same_layout_as",
            "local_chunk_center", "incoming", "outgoing", "incoming_swaps", "outgoing_swaps"}, "protocol fields")
        p = row.get("wire")
        compatible = "same_layout_as" in row
        if compatible:
            require(integer(p, 780, 65535) and integer(row["same_layout_as"],779,779) and "label" in row, "wire alias")
        require(type(p) is int and (compatible or p in LEGACY or 764 <= p <= 779) and p not in seen, "wire")
        seen.add(p)
        label = row.get("label", "default")
        require(isinstance(label, str) and label.isprintable() and 0 < len(label.encode()) <= 64, "label")
        require(integer(row.get("chat_limit", 1), 1, 100 if p < 315 else 256), "chat_limit")
        for key in ("allow_transfer", "local_chunk_center"):
            require(type(row.get(key, False)) is bool, key)
        require(not row.get("allow_transfer") or p >= 766, "transfer")
        for i, key in enumerate(("incoming", "outgoing")):
            moves, swaps = row.get(key, []), row.get(key + "_swaps", [])
            for entries in (moves, swaps):
                require(type(entries) is list and all(type(v) is list and len(v) == 2 for v in entries), key)
            if moves:
                layout(p, i, moves)
            if swaps:
                require(compatible or 764 <= p < 779, "no translated codec")
                ids = MODERN["779" if compatible else str(p)][i]
                used = set()
                for pair in swaps:
                    for n in pair:
                        require(type(n) is int and n in ids and n not in used, "invalid or repeated swap")
                        used.add(n)
    return 2


def inspect(data):
    require(len(data) <= 64 * 1024 * 1024, "oversize hmod")
    with ZipFile(io.BytesIO(data)) as z:
        names = z.namelist()
        require(len(set(n.casefold() for n in names)) == len(names), "duplicate archive entry")
        require({"horizon-mod.toml", "mod.wasm"} <= set(names), "expected WASM hmod")
        with z.open("mod.wasm") as wasm:
            require(wasm.read(8) == b"\x00asm\x01\x00\x00\x00", "invalid WASM header")
        require(not any(n != ENTRY and n.lower().startswith("assets/nclr_runtime/runtime-") for n in names), "unknown ABI")
        if ENTRY not in names:
            return 1
        require(z.getinfo("horizon-mod.toml").file_size <= LIMIT, "oversize manifest")
        manifest = tomllib.loads(z.read("horizon-mod.toml").decode("utf8"))
        namespaces = manifest.get("namespaces", [])
        require(type(namespaces) is list and ((manifest.get("id") == "nclr_runtime") +
                namespaces.count("nclr_runtime") == 1),
                "declare the nclr_runtime asset namespace")
        require("wasm" in manifest, "no WASM manifest")
        require(z.getinfo(ENTRY).file_size <= LIMIT, "oversize profile")
        return validate(z.read(ENTRY))


if __name__ == "__main__":
    print(inspect(sys.stdin.buffer.read(64 * 1024 * 1024 + 1)))
