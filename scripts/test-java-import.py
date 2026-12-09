#!/usr/bin/env python3
"""Exercise the production JAR importer on macOS, including hostile archive inputs."""
import io
import json
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile
import warnings
import zipfile

ROOT = Path(__file__).resolve().parent.parent


def jar(metadata=None, extra=(), compression=zipfile.ZIP_DEFLATED):
    data = io.BytesIO()
    with zipfile.ZipFile(data, "w", compression=compression) as archive:
        if metadata is not None:
            archive.writestr("fabric.mod.json", json.dumps(metadata))
        for name, body in extra:
            archive.writestr(name, body)
    return data.getvalue()


def main():
    with tempfile.TemporaryDirectory(prefix="nclr-jar-tests-") as temporary:
        work = Path(temporary)
        binary = work / "java-import-test"
        subprocess.run([
            "xcrun", "clang", "-fobjc-arc", "-O1", "-g", "-fsanitize=address,undefined",
            "-framework", "Foundation", "-lz", "-I", str(ROOT / "ios"),
            str(ROOT / "tests/java-import/main.m"), str(ROOT / "ios/NCLRJavaMods.m"),
            "-o", str(binary),
        ], check=True)
        total = 0

        def run(operation, path, destination=None, success=True):
            nonlocal total
            command = [str(binary), operation, str(path)]
            if destination is not None:
                command.append(str(destination))
            result = subprocess.run(command, text=True, capture_output=True)
            assert result.returncode == (0 if success else 1), (command, result.stdout, result.stderr)
            assert "Sanitizer" not in result.stderr, result.stderr
            total += 1
            return json.loads(result.stdout)

        base = {"schemaVersion": 1, "id": "test_mod", "version": "1.0.0", "name": "测试模组",
                "authors": ["Alice", {"name": "Bob"}], "description": "原始 JAR 导入验证",
                "depends": {"minecraft": ">=26.3", "fabricloader": ">=0.18.0", "java": ">=26"}}
        valid = work / "sample.jar"
        valid.write_bytes(jar(base, [("assets/test_mod/data.txt", b"original bytes")]))
        info = run("inspect", valid)
        assert info["authors"] == ["Alice", "Bob"] and info["status"] == "identified"
        assert "minecraft >=26.3" in info["details"] and "测试模组" == info["name"]
        stored = work / "stored.jar"
        stored.write_bytes(jar(base, compression=zipfile.ZIP_STORED))
        run("inspect", stored)
        legacy = work / "legacy.jar"
        legacy.write_bytes(jar({"id": "legacy_mod", "version": "1"}))
        run("inspect", legacy)
        child = jar({"schemaVersion": 1, "id": "child_mod", "version": "1"})
        nested = work / "nested.jar"
        nested.write_bytes(jar({**base, "jars": [{"file": "META-INF/jars/child.jar"}]},
                              [("META-INF/jars/child.jar", child)]))
        assert run("inspect", nested)["nested"][0]["id"] == "child_mod"
        malformed = {
            "path-traversal": jar(base, [("../outside", b"bad")]),
            "absolute": jar(base, [("/outside", b"bad")]),
            "backslash": jar(base, [("a\\b", b"bad")]),
            "native": jar(base, [("native/libmod.dylib", b"bad")]),
            "quilt": jar(extra=[("quilt.mod.json", b"{}")]),
            "neoforge": jar(extra=[("META-INF/neoforge.mods.toml", b"modLoader='javafml'")]),
            "forge": jar(extra=[("META-INF/mods.toml", b"modLoader='javafml'")]),
            "unknown": jar(extra=[("Hello.class", b"bytes")]),
            "bad-json": jar(extra=[("fabric.mod.json", b"{")]),
            "json-array": jar(extra=[("fabric.mod.json", b"[]")]),
            "id": jar({**base, "id": "../Bad"}),
            "version": jar({**base, "version": 1}),
            "schema": jar({**base, "schemaVersion": 2}),
            "schema-type": jar({**base, "schemaVersion": []}),
            "authors": jar({**base, "authors": [None]}),
            "depends": jar({**base, "depends": {"java": [1]}}),
            "environment": jar({**base, "environment": "invalid"}),
            "missing-child": jar({**base, "jars": [{"file": "missing.jar"}]}),
            "unsafe-child": jar({**base, "jars": [{"file": "../child.jar"}]}),
            "duplicate-child": jar({**base, "jars": [{"file": "child.jar"}, {"file": "child.jar"}]}, [("child.jar", child)]),
            "metadata-limit": jar(extra=[("fabric.mod.json", b" " * (1024 * 1024 + 1))]),
            "truncated": valid.read_bytes()[:-5],
        }
        with warnings.catch_warnings():
            warnings.simplefilter("ignore", UserWarning)
            malformed["duplicate-entry"] = jar(base, [("fabric.mod.json", b"{}")])
        symlink = zipfile.ZipInfo("link")
        symlink.create_system = 3
        symlink.external_attr = 0o120777 << 16
        malformed["symlink"] = jar(base, [(symlink, b"../../outside")])
        corrupt = bytearray(stored.read_bytes())
        offset = corrupt.index(b"fabric.mod.json") + len(b"fabric.mod.json")
        corrupt[offset] ^= 1
        malformed["crc"] = bytes(corrupt)
        overflow = bytearray(valid.read_bytes())
        central = overflow.index(b"PK\x01\x02")
        struct.pack_into("<I", overflow, central + 24, 0xffffffff)
        malformed["size-limit"] = bytes(overflow)
        offset_bad = bytearray(valid.read_bytes())
        struct.pack_into("<I", offset_bad, central + 42, 0xffffffff)
        malformed["offset"] = bytes(offset_bad)
        for name, body in malformed.items():
            path = work / (name + ".jar")
            path.write_bytes(body)
            run("inspect", path, success=False)
        # Atomic installation preserves the exact user bytes and every existing file on failures.
        destination = work / "mods-java"
        run("import", valid, destination)
        assert (destination / valid.name).read_bytes() == valid.read_bytes()
        duplicate = work / "duplicate.jar"
        duplicate.write_bytes(jar({**base, "version": "2.0"}))
        run("import", duplicate, destination, success=False)
        assert list(destination.iterdir()) == [destination / valid.name]
        collision = work / "collision"
        collision.mkdir()
        (collision / valid.name).write_bytes(jar({**base, "id": "other_mod"}))
        run("import", collision / valid.name, destination, success=False)
        assert (destination / valid.name).read_bytes() == valid.read_bytes()
        run("import", work / "crc.jar", destination, success=False)
        assert list(destination.iterdir()) == [destination / valid.name]
        uppercase = work / "Upper.JAR"
        uppercase.write_bytes(jar({**base, "id": "upper_mod"}))
        run("import", uppercase, destination)
        assert (destination / "Upper.jar").is_file()
        link = work / "linked.jar"
        link.symlink_to(valid)
        run("inspect", link, success=False)
        for number in range(4):
            shutil.copyfile(valid, work / f"race{number}.jar")
        races = work / "concurrent"
        assert run("race", work, races)["successes"] == 1
        assert len(list(races.iterdir())) == 1
        print(f"JAR importer passed {total} host checks with AddressSanitizer and UndefinedBehaviorSanitizer")


if __name__ == "__main__":
    main()
