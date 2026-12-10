#!/usr/bin/env python3
"""Prepare the pinned Horizon Java Bridge in an existing Horizon development tree."""

import argparse
import filecmp
import os
import shutil
import subprocess
import tarfile
import tempfile
from io import BytesIO
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
UPSTREAM = "https://github.com/iaxivers/horizon-java-bridge.git"
REVISION = "99e8ba80497e0515909af4601a4b078020034d2c"
VENDOR = ROOT / "vendor/horizon-java-bridge"
CRATE = Path("crates/horizon-jvm")
MEMBER = '    "crates/horizon-jvm",\n'


def git(directory, *args, capture=False):
    return subprocess.run(
        ["git", "-C", directory, *args], check=True,
        stdout=subprocess.PIPE if capture else None,
    ).stdout


def same_tree(left, right):
    names = {path.relative_to(left) for path in left.rglob("*")}
    if names != {path.relative_to(right) for path in right.rglob("*")}:
        return False
    for name in names:
        source, destination = left / name, right / name
        if destination.is_symlink() or source.is_dir() != destination.is_dir():
            return False
        if source.is_file() and not filecmp.cmp(source, destination, shallow=False):
            return False
    return True


def prepare(workspace, upstream):
    manifest = workspace / "Cargo.toml"
    java = workspace / "crates/horizon-prepare/src/java.rs"
    if not (workspace / "crates/horizon-ios/Cargo.toml").is_file():
        raise ValueError("Prepare the NCLR Horizon tree first")
    manifest_text = manifest.read_text()
    if MEMBER not in manifest_text:
        if not manifest_text.startswith("[workspace]\n") or "members = [\n" not in manifest_text:
            raise ValueError("Unsupported Horizon workspace manifest")
        manifest_text = manifest_text.replace("members = [\n", "members = [\n" + MEMBER, 1)
    java_text = java.read_text()
    for function in ("real_path", "without_verbatim"):
        private = f"\nfn {function}("
        public = f"\npub fn {function}("
        if public in java_text:
            continue
        if java_text.count(private) != 1:
            raise ValueError(f"Unsupported Horizon path helper: {function}")
        java_text = java_text.replace(private, public)

    with tempfile.TemporaryDirectory(prefix="nclr-java-bridge-", dir=workspace.parent) as temporary:
        stage = Path(temporary)
        if upstream is None:
            upstream = stage / "upstream"
            upstream.mkdir()
            git(upstream, "init", "-q")
            git(upstream, "fetch", "--depth", "1", UPSTREAM, REVISION)
        archive = git(upstream, "archive", REVISION, str(CRATE), capture=True)
        with tarfile.open(fileobj=BytesIO(archive), mode="r:") as source:
            source.extractall(stage, filter="data")
        git(stage, "init", "-q")
        git(stage, "apply", str(VENDOR / "ios.patch"))
        compiler = stage / CRATE / "java/nclr/NCLRPlatformCompiler.java"
        compiler.parent.mkdir()
        shutil.copyfile(ROOT / "scripts/java-runtime/NCLRPlatformCompiler.java", compiler)
        shutil.copyfile(VENDOR / "LICENSE", stage / CRATE / "LICENSE")

        target = workspace / CRATE
        if target.is_symlink() or (target.exists() and not same_tree(stage / CRATE, target)):
            raise ValueError(f"{target} has changes or uses a different port. Prepare a new tree.")
        if not target.exists():
            os.rename(stage / CRATE, target)
        if java.read_text() != java_text:
            java.write_text(java_text)
        if manifest.read_text() != manifest_text:
            manifest.write_text(manifest_text)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("workspace", type=Path, help="prepared NCLR Horizon tree")
    parser.add_argument("--upstream", type=Path, help="local Git repository holding the pinned ref")
    args = parser.parse_args()
    try:
        prepare(args.workspace.resolve(), args.upstream.resolve() if args.upstream else None)
    except (OSError, subprocess.CalledProcessError, tarfile.TarError, ValueError) as error:
        parser.exit(1, f"Java Bridge preparation failed: {error}\n")
    print(f"Prepared Horizon Java Bridge {REVISION} in {args.workspace}")


if __name__ == "__main__":
    main()
