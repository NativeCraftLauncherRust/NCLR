#!/usr/bin/env python3
"""Build the NCLR Java smoke-test mod against the prepared 26.3 game.

It compiles the way the bridge compiles its platform mod: the game jar, the game's
libraries and Fabric Loader on the class path, with Fabric API's modules unpacked
because javac cannot read a jar inside a jar.

    python3 tests/java/build-smoke.py --game DIR --fabric-libs DIR \
        --fabric-api JAR --javac JAVAC -o OUT.jar
"""

import argparse
import pathlib
import subprocess
import tempfile
import zipfile


def jars(root):
    return sorted(path for path in pathlib.Path(root).rglob("*.jar") if path.is_file())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--game", type=pathlib.Path, required=True)
    parser.add_argument("--fabric-libs", type=pathlib.Path, required=True)
    parser.add_argument("--fabric-api", type=pathlib.Path, required=True)
    parser.add_argument("--javac", type=pathlib.Path, required=True)
    parser.add_argument("-o", "--output", type=pathlib.Path, required=True)
    args = parser.parse_args()

    source = pathlib.Path(__file__).resolve().parent / "nclr-smoke"
    game_jar = args.game / "client.jar"
    if not game_jar.is_file():
        raise SystemExit(f"missing game jar: {game_jar}")

    with tempfile.TemporaryDirectory() as temporary:
        work = pathlib.Path(temporary)
        modules = work / "api"
        modules.mkdir()
        class_path = [game_jar, *jars(args.game), *jars(args.fabric_libs)]
        with zipfile.ZipFile(args.fabric_api) as archive:
            for name in archive.namelist():
                if name.startswith("META-INF/jars/") and name.endswith(".jar"):
                    target = modules / name.rsplit("/", 1)[-1]
                    target.write_bytes(archive.read(name))
                    class_path.append(target)

        classes = work / "classes"
        classes.mkdir()
        files = sorted(str(path) for path in source.rglob("*.java"))
        subprocess.run(
            [
                str(args.javac),
                "--release", "21",
                "-encoding", "UTF-8",
                "-nowarn",
                "-proc:none",
                "-cp", ":".join(str(path) for path in class_path),
                "-d", str(classes),
                *files,
            ],
            check=True,
        )

        args.output.parent.mkdir(parents=True, exist_ok=True)
        with zipfile.ZipFile(args.output, "w", zipfile.ZIP_DEFLATED) as jar:
            jar.write(source / "fabric.mod.json", "fabric.mod.json")
            for path in sorted(classes.rglob("*.class")):
                jar.write(path, path.relative_to(classes).as_posix())
    print(f"built {args.output} ({args.output.stat().st_size} bytes)")


if __name__ == "__main__":
    main()
