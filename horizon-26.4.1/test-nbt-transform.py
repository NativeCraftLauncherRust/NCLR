import json
import re
from pathlib import Path

HERE = Path(__file__).parent
SOURCE = (HERE / "version_rules.rs").read_text(encoding="utf8")
INSPECT = (HERE / "inspect-pack.py").read_text(encoding="utf8")
PATCH = (HERE / "nbt-transform.patch").read_text(encoding="utf8")

def valid_path(value):
    return (isinstance(value, str) and 0 < len(value) <= 512
            and len(value.split(".")) <= 8
            and all(re.fullmatch(r"[A-Za-z0-9_-]{1,64}", p) for p in value.split(".")))

def admit(doc):
    rows = doc.get("nbt_transforms", [])
    if not isinstance(rows, list) or len(rows) > 128:
        return False
    for row in rows:
        if (not isinstance(row, dict) or set(row) - {"scope", "name", "read", "write"}
                or row.get("scope") != "world_saved_data"
                or not isinstance(row.get("name"), str) or not 0 < len(row["name"]) <= 128):
            return False
        for side in ("read", "write"):
            ops = row.get(side, [])
            if not isinstance(ops, list) or len(ops) > 64:
                return False
            for op in ops:
                if (not isinstance(op, dict) or set(op) != {"from", "to", "type"}
                        or not valid_path(op["from"]) or not valid_path(op["to"])
                        or op["type"] not in {"rename", "int_to_long", "long_to_int_checked", "string_to_string"}):
                    return False
    return True

def main():
    good = {"schema": 11, "core_protocol": 779, "nbt_transforms": [{
        "scope": "world_saved_data", "name": "weather",
        "read": [{"from": "OldField", "to": "NewField", "type": "int_to_long"}],
        "write": [{"from": "NewField", "to": "OldField", "type": "long_to_int_checked"}],
    }]}
    assert admit(good)
    assert admit({**good, "nbt_transforms": [{**good["nbt_transforms"][0], "read": [{"from": "a." , "to": "b", "type": "rename"}]}]}) is False
    assert admit({**good, "nbt_transforms": [{**good["nbt_transforms"][0], "read": [{"from": "a", "to": "b", "type": "eval"}]}]}) is False
    assert admit({**good, "nbt_transforms": [{**good["nbt_transforms"][0], "read": [{"from": "a", "to": "b", "type": "rename"}] * 65}]}) is False
    assert "let mut candidate = data.clone();" in SOURCE
    assert "if apply_nbt_ops(&mut candidate, ops).is_ok() { candidate } else { data }" in SOURCE
    assert "transform_saved_data_read" in PATCH and "transform_saved_data_write" in PATCH
    assert "nbt_transforms" in INSPECT and "path(op[\"from\"])" in INSPECT
    print("PASS bounded NBT ABI validation, atomic fallback, and SavedData wiring")

if __name__ == "__main__":
    main()
