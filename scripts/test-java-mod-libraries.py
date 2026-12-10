#!/usr/bin/env python3
"""Check the Java library pinning and the iOS Java runtime glue without a device."""

import json
import pathlib
import re
import sys

root = pathlib.Path(__file__).resolve().parents[1]
fails = []


def check(condition, message):
    if not condition:
        fails.append(message)


manifest = json.loads((root / "scripts/java-mod-libraries.json").read_text())
libraries = manifest["libraries"]
check(manifest.get("game") == "26.3", "the pinned game is 26.3")
client = manifest["client"]
check(re.fullmatch(r"[0-9a-f]{40}", client["sha1"]) is not None, "client SHA-1")
check(client["url"] == f"https://piston-data.mojang.com/v1/objects/{client['sha1']}/client.jar",
      "client URL matches the Mojang object")
check(isinstance(client["size"], int) and client["size"] > 0, "client size")
check(30 <= len(libraries) <= 120, f"library count {len(libraries)}")
paths = [entry["path"] for entry in libraries]
check(paths == sorted(paths), "paths are sorted")
check(len(set(paths)) == len(paths), "no duplicate paths")
for entry in libraries:
    check(entry["url"].startswith("https://"), f"{entry['path']}: https URL")
    check(re.fullmatch(r"[0-9a-f]{40}", entry["sha1"]) is not None, f"{entry['path']}: sha1")
    check(isinstance(entry["size"], int) and entry["size"] > 0, f"{entry['path']}: size")
    check(re.fullmatch(r"[A-Za-z0-9._+/-]+", entry["path"]) is not None, f"{entry['path']}: safe path")
    check(".." not in entry["path"].split("/"), f"{entry['path']}: no parent")
    native = ("natives-", "-linux-", "-windows-", "-osx-", "-arm64", "-x86_64", "-aarch_64")
    check(not any(marker in entry["path"] for marker in native), f"{entry['path']}: no native jar")
    check(not entry["path"].endswith(".dylib"), f"{entry['path']}: no dylib")

check("game-libraries.json" in (root / "scripts/ios-swift-support.sh").read_text(),
      "the build stages game-libraries.json")
launcher = (root / "ios/main_l1.m").read_text()
check("NCLRPrepareJavaDependencies" in launcher, "the launcher reads the library manifest")
check("java-runtime/game-libraries.json" in launcher, "the manifest path")
check("NCLRJavaRuntimeHasStarted" in (root / "ios/NCLRJavaRuntime.h").read_text(),
      "the runtime reports whether it started")
check("NCLRJavaRuntimeStarted = YES" in (root / "ios/NCLRJavaRuntime.m").read_text(),
      "the runtime remembers its start")

if fails:
    print(f"java mod checks failed ({len(fails)}):")
    for fail in fails:
        print(" -", fail)
    sys.exit(1)
print(f"java mod checks passed: {len(libraries)} pinned libraries")

