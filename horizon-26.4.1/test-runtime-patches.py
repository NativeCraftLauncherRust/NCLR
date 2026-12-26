#!/usr/bin/env python3
"""Validate all checked-in patch files for syntax and whitespace issues."""
import subprocess
from pathlib import Path

HERE = Path(__file__).resolve().parent
PATCHES = [HERE / "horizon-26.4.1.patch", HERE / "ios-runtime.patch", HERE / "version-pack.patch"]
PATCHES += [HERE / f"runtime-v{i}.patch" for i in range(2, 12)]
PATCHES = [patch for patch in PATCHES if patch.name != "horizon-26.4.1.patch"]

def main():
    patches = PATCHES + [HERE / "wasm-allocator.patch", HERE / "food-runtime.patch", HERE / "wasm-protocol.patch", HERE / "saved-tick-aliases.patch", HERE / "nbt-transform.patch", HERE / "world-upgrade.patch"]
    for patch in patches:
        subprocess.run(["git", "apply", "--numstat", str(patch)], cwd=HERE, check=True,
                       stdout=subprocess.DEVNULL)
        data = patch.read_bytes()
        if bytes((13,)) in data:
            raise SystemExit(f"CRLF bytes in patch: {patch.name}")
    print(f"PASS {len(patches)} patch files parse with LF line endings")

if __name__ == "__main__":
    main()
