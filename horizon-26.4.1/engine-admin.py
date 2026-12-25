"""NCLR engine catalog administration. Run on the Linux origin via SSH."""
import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

BASE = Path("/opt/nclr/engines")
PUBLIC = BASE / "public/download/engines/v1"
HISTORY = BASE / "history"
KEY = Path("/opt/nclr/private/registry.pem")
TOOL = Path(__file__).with_name("version-packs.mjs")


def node(*args):
    return subprocess.check_output(["node", TOOL, *map(str, args)], text=True)


def verify(path):
    node("--verify", path)
    return json.loads(node("--summary", path / "catalog.json"))


def put(src, dst, replace=False):
    if dst.is_symlink():
        raise ValueError("symlink destination")
    if dst.exists() and not replace:
        if hashlib.sha256(dst.read_bytes()).digest() != hashlib.sha256(src.read_bytes()).digest():
            raise ValueError("immutable object mismatch: " + dst.name)
        return
    with tempfile.NamedTemporaryFile(dir=dst.parent, delete=False) as out:
        tmp = Path(out.name)
        try:
            with src.open("rb") as stream:
                shutil.copyfileobj(stream, out)
            out.flush()
            os.fchmod(out.fileno(), 0o644)
            os.fsync(out.fileno())
            os.replace(tmp, dst)
        finally:
            tmp.unlink(missing_ok=True)


def commit(site, current):
    incoming = verify(site)
    revision = incoming["revision"]
    if revision <= current:
        raise ValueError("revision must increase")
    for obj in site.iterdir():
        if obj.name != "catalog.json":
            put(obj, PUBLIC / obj.name)
    history = HISTORY / (str(revision) + ".json")
    put(site / "catalog.json", history)
    # The catalog is the sole commit point. Historical objects remain addressable.
    put(history, PUBLIC / "catalog.json", replace=True)
    return incoming


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("action", choices=["status","history","plan","publish","restore","empty"])
    parser.add_argument("--expect", type=int)
    parser.add_argument("--revision", type=int)
    parser.add_argument("--from-revision", type=int)
    parser.add_argument("--source", type=Path)
    parser.add_argument("--allow-empty", action="store_true")
    a = parser.parse_args()
    PUBLIC.mkdir(parents=True, exist_ok=True)
    HISTORY.mkdir(mode=0o700, exist_ok=True)
    with (BASE / ".lock").open("a") as lock, tempfile.TemporaryDirectory(dir=BASE) as d:
        fcntl.flock(lock, fcntl.LOCK_EX)
        catalog = PUBLIC / "catalog.json"
        live = verify(PUBLIC) if catalog.exists() else {"revision":0, "releases":[]}
        current = live["revision"]
        if a.action == "status":
            print(json.dumps(live, ensure_ascii=False, indent=2))
            return
        if a.action == "history":
            for path in sorted(HISTORY.glob("*.json"), key=lambda p: int(p.stem)):
                data = json.loads(node("--summary", path))
                print(data["revision"], [r["version"] for r in data["releases"]])
            return
        if a.expect != current:
            parser.error(f"expected revision must equal current revision {current}")
        site = Path(d) / "site"
        if a.action in ("publish", "plan"):
            if not a.source:
                parser.error("missing --source")
            node("--export-site", a.source.resolve(), site)
        elif a.action == "restore":
            if not a.from_revision or a.from_revision >= current:
                parser.error("select an earlier revision")
            old = Path(d) / "old"
            old.mkdir()
            archive = HISTORY / (str(a.from_revision) + ".json")
            data = json.loads(node("--summary", archive))
            if data["revision"] != a.from_revision:
                raise ValueError("archive mismatch")
            shutil.copyfile(archive, old / "catalog.json")
            for path in PUBLIC.iterdir():
                if path.suffix in (".nclr", ".hmod", ".ncd") and path.is_file() and not path.is_symlink():
                    os.link(path, old / path.name)
            node("--restore", old, site, a.revision or current+1, KEY)
        else:
            node("--empty", site, a.revision or current+1, KEY)
        incoming = verify(site)
        if not incoming["releases"] and not a.allow_empty:
            parser.error("empty release requires --allow-empty")
        if incoming["revision"] <= current:
            parser.error("revision must increase")
        before, after = [{r["version"]:r["sha256"] for r in c["releases"]} for c in (live,incoming)]
        print(json.dumps({"current":current, "next":incoming["revision"],
                          "removed":sorted(before.keys()-after.keys()),
                          "new_or_changed":[k for k in after if before.get(k)!=after[k]]}))
        if a.action != "plan":
            commit(site,current)
            print("Live revision",verify(PUBLIC)["revision"])


if __name__ == "__main__":
    main()
