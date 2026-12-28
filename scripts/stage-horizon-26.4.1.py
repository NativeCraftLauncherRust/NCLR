"""Rebuild the 26.4.1 three-way integration in a NEW disposable directory.

Run with Python 3.11+, Git and the pinned upstream tar.gz. The integration
exits with status 2 if any unresolved paths remain. This does not run a build.
"""
import argparse
import hashlib
import io
from pathlib import Path
import re
import shutil
import subprocess
import tarfile

ROOT = Path(__file__).resolve().parents[1]
PIN = "10b0960909d236186e68ff31d83268c9d09231e5"
BASE_SHA256 = "806d1e8080dd924b5cc4dcfc3569d7220a1687d8e1a18ea519a2b10fd83b21c9"
NEXT_SHA256 = "31afc455338284b2d461fa393c4fb0a0c04a1fb380f2b7175540683acd1df01d"
FIXES = ROOT / "patches" / ("horizon-" + PIN[:8])


def sources():
    script = (ROOT / "scripts/prepare-horizon.sh").read_text(encoding="utf-8")
    names = script.split("overlays=(", 1)[1].split(")", 1)[0].split()
    files = set()
    patches = []
    for name in names:
        data = (ROOT / "patches" / (name + ".patch")).read_bytes()
        files.update(re.findall(rb"(?m)^(?:--- a/|\+\+\+ b/)([^\t\r\n ]+)", data))
        for pair in re.findall(rb"(?m)^diff --git a/(.*?) b/(.*?)$", data):
            files.update(pair)
        if name == "nclr-engine-2da1c007":
            # The aggregate patch edits dynamic_textures.rs twice. Its first
            # header omits the mode, which conflicts with the later 100644.
            data = re.sub(rb"(?m)^index [0-9a-f]+\.\.[0-9a-f]+ 100644\n", b"", data)
        patches.append(data)
    return patches, {f.decode().strip() for f in files}


def unpack(data, expected, dest, selected=None):
    if hashlib.sha256(data).hexdigest() != expected:
        raise SystemExit("Unexpected source archive digest")
    with tarfile.open(fileobj=io.BytesIO(data), mode="r:gz") as archive:
        for entry in archive:
            name = entry.name.partition("/")[2]
            if not entry.isfile() or (selected is not None and name not in selected):
                continue
            file = dest / name
            if not file.resolve().is_relative_to(dest) or ".git" in file.parts:
                raise ValueError(name)
            file.parent.mkdir(parents=True, exist_ok=True)
            with archive.extractfile(entry) as stream, file.open("wb") as out:
                shutil.copyfileobj(stream, out)
            if entry.mode & 0o111:
                file.chmod(0o755)


def stage(dest, archive):
    patches, paths = sources()
    parts = sorted((ROOT / "vendor").glob("horizon-2da1c007.tar.gz.??"))
    dest.mkdir(parents=True, exist_ok=False)

    def git(*args, data=None, check=True):
        return subprocess.run(["git", *args], cwd=dest, input=data, check=check,
                              stdout=subprocess.PIPE)

    def save(msg):
        git("add", "-f", ".")
        git("commit", "-qm", msg)

    git("init", "-qb", "base")
    for key, value in [("core.autocrlf", "false"), ("core.longpaths", "true"),
                       ("user.name", "NCLR staging"), ("user.email", "stage@localhost"),
                       ("commit.gpgsign", "false"), ("rerere.enabled", "false")]:
        git("config", key, value)
    # Only read base files touched by active overlays. New source is complete.
    unpack(b"".join(p.read_bytes() for p in parts), BASE_SHA256, dest, paths)
    save("2da1c007 overlay inputs")
    git("switch", "-qc", "nclr")
    for patch in patches:
        git("apply", "--whitespace=nowarn", "--unidiff-zero", "-", data=patch)
    save("NCLR engine before branding and port copies")
    git("switch", "-qc", "upstream", "base")
    git("rm", "-qrf", ".")
    unpack(archive.read_bytes(), NEXT_SHA256, dest)
    save(PIN)
    git("switch", "-qc", "integration")
    result = git("merge", "--no-commit", "--no-ff", "-Xno-renames", "nclr", check=False)
    if result.returncode not in (0, 1):
        raise SystemExit("Git merge failed")
    fixed = (FIXES / "resolved.txt").read_text().splitlines()
    # The new release moved the cursor and overlay into separate crates.
    git("rm", "-f", "--", "crates/horizon-client-render/src/pad_cursor.rs",
        "crates/horizon-client/src/perf_overlay.rs")
    git("add", "-f", "--", *fixed)
    git("restore", "--source=upstream", "--staged", "--worktree", "--", *fixed)
    git("apply", "--index", "--whitespace=nowarn", str(FIXES / "resolved.patch"))
    # Keep NCLR's scene lifecycle and winit fork. prepare-horizon.sh will
    # register crates/horizon-ios and patch crates.io when the port is ready.
    manifest = dest / "Cargo.toml"
    text = manifest.read_text(encoding="utf-8")
    manifest.write_bytes(text.replace('    "ios/rust/horizon-ios",\n', '').encode())
    split = dest / "crates/horizon-splitscreen/Cargo.toml"
    text = split.read_text(encoding="utf-8")
    text = text[:text.index("[target.")] + (
        '[dependencies]\nwinit = { version = "0.30.13", default-features = false, '
        'features = ["rwh_06"] }\n\n') + text[text.index("[lints]"):]
    split.write_bytes(text.encode())
    tests = dest / "crates/horizon-threads/src/tests.rs"
    text = tests.read_text(encoding="utf-8")
    marker = "#[test]\nfn configuring_the_allocator_purges_at_once"
    assert marker in text
    tests.write_bytes(text.replace(marker, '#[cfg(not(target_os = "ios"))]\n' + marker).encode())
    git("add", "Cargo.toml", "crates/horizon-splitscreen/Cargo.toml",
        "crates/horizon-threads/src/tests.rs")
    pending = git("diff", "--diff-filter=U", "--name-only").stdout.splitlines()
    print(f"{len(patches)} overlays, {len(fixed)} reviewed paths, {len(pending)} unresolved")
    if pending:
        raise SystemExit(2)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("archive", type=Path)
    cli.add_argument("destination", type=Path)
    args = cli.parse_args()
    stage(args.destination.resolve(), args.archive)
