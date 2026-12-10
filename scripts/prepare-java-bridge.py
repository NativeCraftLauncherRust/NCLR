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
# The engine's own files this port adds, and the bridge files it carries beyond
# the pinned upstream and the overlay patch.
ENGINE_FILES = (
    (Path("crates/horizon-client/src/java_server_tick.rs"), "java_server_tick.rs"),
    (Path("crates/horizon-client/src/game/native_hooks/java_server_tick.rs"),
     "hook_java_server_tick.rs"),
)
ENGINE_EDITS = (
    (Path("crates/horizon-client/src/client_lib.rs"),
     "pub mod join_seq;", "pub mod java_server_tick;\npub mod join_seq;"),
    (Path("crates/horizon-client/src/game/world/levels.rs"),
     "            self.native_lifecycle_server_tick_end(paused);\n        }\n        Ok(())",
     "            self.native_lifecycle_server_tick_end(paused);\n        }\n"
     "        self.java_server_tick(server, running.is_some());\n        Ok(())"),
    (Path("crates/horizon-client/src/game.rs"),
     "    world_root: PathBuf,\n    carrier_retention_snapshot",
     "    world_root: PathBuf,\n"
     "    /// Server ticks handed to the Java mod bridge, when one is installed.\n"
     "    java_tick: i64,\n    carrier_retention_snapshot"),
    (Path("crates/horizon-client/src/game.rs"),
     "        world_root: PathBuf::new(),",
     "        world_root: PathBuf::new(),\n        java_tick: 0,"),
)
BRIDGE_FILES = (Path("src/server_protocol.rs"),)
# ios.patch carries both on a tree prepared by this port; these keep a tree made by
# an older patch correct. Each edit skips itself once its result is already there.
BRIDGE_EDITS = (
    (Path("src/lib.rs"), "pub mod runtime;",
     "pub mod runtime;\npub mod server_protocol;"),
    (Path("Cargo.toml"),
     'horizon-port-pack = { path = "../horizon-port-pack" }\nserde_json',
     'horizon-port-pack = { path = "../horizon-port-pack" }\n'
     "# The game's server tick: the bridge answers it with the mods' actions.\n"
     'horizon-client = { path = "../horizon-client", default-features = false }\n'
     'serde_json'),
)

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
        # The bridge's side of the game's server tick: beyond the pinned upstream.
        for relative in BRIDGE_FILES:
            shutil.copyfile(VENDOR / relative.name, stage / CRATE / relative)
        for relative, before, after in BRIDGE_EDITS:
            apply_edit(stage / CRATE / relative, before, after, relative)

        target = workspace / CRATE
        if target.is_symlink() or (target.exists() and not same_tree(stage / CRATE, target)):
            raise ValueError(f"{target} has changes or uses a different port. Prepare a new tree.")
        if not target.exists():
            os.rename(stage / CRATE, target)
        if java.read_text() != java_text:
            java.write_text(java_text)
        if manifest.read_text() != manifest_text:
            manifest.write_text(manifest_text)

    # The engine's side of that tick.
    # The hook module and its call site have different file names in the tree.
    for relative, name in ENGINE_FILES:
        destination = workspace / relative
        destination.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(VENDOR / "engine" / name, destination)
    for relative, before, after in ENGINE_EDITS:
        apply_edit(workspace / relative, before, after, relative)


def apply_edit(path, before, after, relative):
    """Make one named edit in an engine or bridge file, once."""
    text = path.read_text()
    if after in text:
        return
    if text.count(before) != 1:
        raise ValueError(f"{relative}: this tree does not have the place {before!r} once")
    path.write_text(text.replace(before, after, 1))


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
