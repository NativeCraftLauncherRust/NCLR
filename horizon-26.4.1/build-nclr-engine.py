"""Build a runnable NCLR engine package from compiled engine artifacts.

This tool deliberately refuses the historical tiny validation packages. A
production package must contain a compiled engine entry module, a version
manifest, and the versioned WASM standard library members used by the loader.
"""
import argparse
import hashlib
import json
import tempfile
import zipfile
from pathlib import Path

MAX = 64 * 1024 * 1024
REQUIRED_EXPORTS = {"nclr_engine_init", "nclr_engine_tick", "nclr_engine_shutdown"}

def sha256(data):
    return hashlib.sha256(data).hexdigest()

def read_wasm(path):
    data = Path(path).read_bytes()
    if len(data) < 8 or data[:4] != b"\0asm" or data[4:8] != b"\1\0\0\0":
        raise SystemExit(f"{path}: invalid WASM module")
    if len(data) > MAX:
        raise SystemExit(f"{path}: module exceeds package limit")
    return data

def exports(data):
    # Export names are stored in plain WASM name strings. This is a cheap
    # preflight. The production loader performs full type validation.
    return {name.encode() for name in REQUIRED_EXPORTS if name.encode() in data}

def build(version, core, std_dir, output):
    core_bytes = read_wasm(core)
    missing = REQUIRED_EXPORTS - {x.decode() for x in exports(core_bytes)}
    if missing:
        raise SystemExit(
            f"{core}: missing production engine exports: {', '.join(sorted(missing))}"
        )
    std = []
    for path in sorted(Path(std_dir).glob("*.wasm")):
        data = read_wasm(path)
        std.append((path.name, data))
    if not std:
        raise SystemExit("standard library directory contains no WASM members")
    manifest = {
        "schema": 2,
        "kind": "nclr-runnable-engine",
        "version": version,
        "entry": "engine.wasm",
        "entry_sha256": sha256(core_bytes),
        "entry_bytes": len(core_bytes),
        "required_exports": sorted(REQUIRED_EXPORTS),
        "wasm_std": [
            {"file": name, "sha256": sha256(data), "bytes": len(data)}
            for name, data in std
        ],
    }
    output = Path(output)
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=output.parent, suffix=".tmp", delete=False) as tmp:
        temp = Path(tmp.name)
    try:
        with zipfile.ZipFile(temp, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as z:
            z.writestr("nclr-engine.json", json.dumps(manifest, sort_keys=True, indent=2) + "\n")
            z.writestr("engine.wasm", core_bytes)
            for name, data in std:
                z.writestr("wasm-std/" + name, data)
        if temp.stat().st_size >= MAX:
            raise SystemExit("package exceeds package limit")
        temp.replace(output)
    finally:
        temp.unlink(missing_ok=True)
    print(json.dumps({"path": str(output), "bytes": output.stat().st_size,
                      "sha256": sha256(output.read_bytes()), "version": version}, indent=2))

if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("version")
    parser.add_argument("--core", required=True)
    parser.add_argument("--std-dir", required=True)
    parser.add_argument("--output", required=True)
    args = parser.parse_args()
    if args.version not in {"26.3", "26.4.1"}:
        raise SystemExit("only supported official engine versions may be packaged")
    build(args.version, args.core, args.std_dir, args.output)
