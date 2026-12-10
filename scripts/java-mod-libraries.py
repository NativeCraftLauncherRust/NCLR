#!/usr/bin/env python3
"""Pin the Minecraft libraries the embedded Java bridge needs on iOS.

Reads the official version JSON of the game NCLR plays and writes a small
manifest of plain Java libraries: paths the bridge loads from, their URLs and
SHA-1s. Native bundles (`natives-*` classifiers) are left out: iOS ships no
LWJGL binaries, and a jar of machine code must never be extracted and loaded.

    python3 scripts/java-mod-libraries.py VERSION.json -o libraries-ios.json
"""

import argparse
import json
from pathlib import Path


PLATFORM = ("natives-", "linux-", "windows-", "osx-", "macos-",
            "-arm64", "-x86_64", "-aarch_64", "-x86")


def native_library(library):
    """A jar of machine code, or a per-platform build: iOS loads neither."""
    name = library.get("name", "")
    path = library.get("downloads", {}).get("artifact", {}).get("path", "")
    if len(name.split(":")) > 3 or any(part in path for part in PLATFORM):
        return True
    return any(marker in name for marker in PLATFORM)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("version_json", type=Path)
    parser.add_argument("-o", "--output", type=Path, required=True)
    parser.add_argument("--version", required=True, help="the game version to pin")
    args = parser.parse_args()

    version = json.loads(args.version_json.read_text())
    if version.get("id") != args.version:
        raise SystemExit(
            f"{args.version_json} is {version.get('id')!r}, expected {args.version!r}"
        )

    libraries = []
    for library in version.get("libraries", []):
        if native_library(library):
            continue
        artifact = library.get("downloads", {}).get("artifact")
        if not artifact:
            continue
        libraries.append({
            "path": artifact["path"],
            "url": artifact["url"],
            "sha1": artifact["sha1"],
            "size": artifact["size"],
        })
    libraries.sort(key=lambda entry: entry["path"])
    if not libraries:
        raise SystemExit("the version JSON names no plain Java library")
    client = version["downloads"]["client"]
    manifest = {
        "game": args.version,
        "client": {key: client[key] for key in ("url", "sha1", "size")},
        "libraries": libraries,
    }
    args.output.write_text(json.dumps(manifest, indent=2) + "\n")
    print(f"{len(libraries)} libraries, {sum(e['size'] for e in libraries) / 1e6:.1f} MB")


if __name__ == "__main__":
    main()
