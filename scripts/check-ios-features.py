#!/usr/bin/env python3
"""Guard the iOS engine feature set and historical WASM std candidates.

A missing `horizon-extras` feature silently removes the title-screen RUST
EDITION banner and the Horizon Settings/Mods page. Dropping a historical std
member likewise makes every mod built with that toolchain fail to load. Both
are build-configuration regressions, so fail the build before compiling.
"""
import hashlib
import json
from pathlib import Path
import tomllib

ROOT = Path(__file__).resolve().parent.parent
EXPECTED_STD = {
    "horizon-wasm-std-1.99.1.wasm": "c1d04e08fb402134fb849ae6cb5d5af518c1e5612d715a75b3757c2a5bd3ec5f",
    "horizon-wasm-std-69ab572-legacy.wasm": "123d39c44516ea2fed47f9a8099b5a96e35a675cf802a7e9aa4d149cb781296b",
    "horizon-wasm-std-1.99.1_legacy-darwin.wasm": "3e961c6b0eaac00c85b7c8d203b41165b6f6337cbf6592bbd5e0410d875ee1c1",
    "horizon-wasm-std-1.99.1_legacy-linux.wasm": "520af1c39f24a7c2488ae5a2498ed8cc83b7e03821c65593215965c49ea08ae9",
}


def main():
    manifest = tomllib.loads((ROOT / "port/horizon-ios/Cargo.toml").read_text())
    dependency = manifest["dependencies"]["horizon-client"]
    features = set(dependency.get("features", []))
    required = {"audio", "friends", "horizon-extras"}
    missing = sorted(required - features)
    if missing:
        raise SystemExit(
            "port/horizon-ios/Cargo.toml: horizon-client is missing features: "
            + ", ".join(missing)
        )
    if dependency.get("default-features", True):
        raise SystemExit(
            "port/horizon-ios/Cargo.toml: horizon-client must keep default-features = false"
        )

    std = ROOT / "ios/wasm-std"
    inventory = json.loads((std / "manifest.json").read_text())
    members = {member["file"]: member for member in inventory["members"]}
    for name, expected in EXPECTED_STD.items():
        member = members.get(name)
        if member is None:
            raise SystemExit(f"ios/wasm-std/manifest.json: missing historical std member {name}")
        actual = hashlib.sha256((std / name).read_bytes()).hexdigest()
        if actual != expected or member.get("sha256") != expected:
            raise SystemExit(f"ios/wasm-std: {name} is not the expected compatibility bytes")
    print(f"iOS engine features and {len(EXPECTED_STD)} WASM std candidates verified")


if __name__ == "__main__":
    main()
