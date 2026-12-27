"""Offline CLI integration with disposable signing trust and both Pulley fixtures."""
import base64
import hashlib
import shlex
import json
import os
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile
from zipfile import ZipFile, ZipInfo

here = Path(__file__).resolve().parent
fixtures = Path(sys.argv[1]).resolve()
cores = ("26.3", "26.4.1")

with tempfile.TemporaryDirectory(dir=fixtures) as tmp:
    root = Path(tmp)
    tools = root / "tools"
    tools.mkdir()
    (root / "ios").mkdir()
    tables = Path("port/hzr-legacy/protocol/tables.rs")
    (root/tables).parent.mkdir(parents=True)
    shutil.copyfile(here.parent/tables,root/tables)
    for name in ("version-packs.mjs", "inspect-pack.py", "play-ids.json"):
        shutil.copyfile(here / name, tools / name)
    subprocess.run(["node", "-e", """
    const {privateKey,publicKey}=require("node:crypto").generateKeyPairSync("ed25519");
    const write=require("node:fs").writeFileSync;
    write("test.pem",privateKey.export({type:"pkcs8",format:"pem"}),{mode:0o600});
    write("ios/Info-launcher.plist","<key>NCLRCommunityRegistryPublicKey</key><string>"+
        publicKey.export({format:"jwk"}).x+"</string>");
    """], cwd=root, check=True)

    decoder = root / "decode.exe"
    subprocess.run(shlex.split(os.environ.get("CC", "cc")) + [
        "-std=c11", "-Wall", "-Wextra", "-Werror", "-I", str(here.parent / "ios"),
        str(here / "test-delta.c"), "-o", str(decoder)], check=True)

    swift_decoder = root / "swift-decoder"
    if sys.platform == "darwin":
        ios = here.parent / "ios"
        swift = (ios / "NCLRVersionPacks.swift").read_text(encoding="utf8")
        def section(start, end):
            pos = swift.index(start)
            return swift[pos:swift.index(end, pos)]
        fixture = """import Foundation
import CryptoKit
enum Client {
""" + section("    struct Delta:", "        func canUpgrade") + "    }\n" + section(
            "    enum Failure:", "    private static let endpoint") + section(
            "    private static let limit", "    private static let saveLock") + section(
            "    private static func digest(", "    private static func validDigest(") + section(
            "    private static func applyDelta(", "    private static func install(") + """
    static func check() throws {
        func read(_ i: Int) throws -> Data {
            try Data(contentsOf: URL(fileURLWithPath: CommandLine.arguments[i]))
        }
        let release = try JSONDecoder().decode(Release.self, from: read(1))
        let base = try read(2), patch = try read(3), full = try read(4)
        let result = try applyDelta(patch, base: base, release: release)
        precondition(result == full)
        var corrupt = patch
        corrupt[0] ^= 1
        precondition((try? applyDelta(corrupt, base: base, release: release)) == nil)
        var other = base
        other[0] ^= 1
        precondition((try? applyDelta(patch, base: other, release: release)) == nil)
    }
}
try Client.check()
"""
        (root / "client.swift").write_text(fixture, encoding="utf8")
        subprocess.run(["xcrun", "swiftc", "-swift-version", "5", "-import-objc-header",
                        ios / "NCLRDelta.h", root / "client.swift", "-o", swift_decoder], check=True)
    else:
        print("SKIP Swift/C delta integration (macOS CryptoKit required)")

    def client_delta(row, base, patch, full, magic):
        descriptor = row["delta"]
        for source, digest in ((base, descriptor["base"]), (patch, descriptor["sha256"]), (full, row["sha256"])):
            assert hashlib.sha256(source.read_bytes()).hexdigest() == digest
        assert patch.read_bytes().startswith(magic)
        assert patch.stat().st_size == descriptor["size"]
        result = subprocess.check_output([decoder, base, patch, str(row["size"])])
        assert result == full.read_bytes()
        if sys.platform == "darwin":
            metadata = root / "release.json"
            metadata.write_text(json.dumps(row), encoding="utf8")
            subprocess.run([swift_decoder, metadata, base, patch, full], check=True)
        print("PASS iOS decoder", magic.decode(), row["core"], len(result))
        return result

    def cli(*args, mapping=None, reject=False):
        env = dict(os.environ, PYTHON=sys.executable, NCLR_AUTO_FROM=json.dumps(mapping or {}),
                   NCLR_DELTA_FROM=json.dumps(mapping or {}))
        proc = subprocess.run(["node","tools/version-packs.mjs",*args],cwd=root,env=env,
                              capture_output=True,text=True)
        assert (proc.returncode != 0) == reject, proc.stderr
        return proc.stderr

    def releases(folder):
        cli("--verify",folder)
        doc = json.loads((root/folder/"catalog.json").read_bytes())
        return json.loads(base64.b64decode(doc["payload"]))["releases"]

    def publish(revision, mapping=None, reject=False):
        pairs = []
        for core in cores:
            path = root / f"{core}-{revision}.nclr"
            with ZipFile(fixtures/core/"runtime-v14.nclr") as src, ZipFile(path,"w") as dst:
                # A test-only WASM custom section forces a shared full NCD1 block.
                clock = src.read("clock.wasm")
                size = 65536 - len(clock) - 4
                assert 16384 <= size < 65536
                pad = bytes([0,128 | (size & 127),128 | ((size >> 7) & 127), size >> 14]) + bytes(size)
                dst.writestr(ZipInfo("clock.wasm"),clock + pad)
                for entry in src.namelist():
                    if entry == "clock.wasm":
                        continue
                    data = src.read(entry)
                    if entry == "nclr-engine.json":
                        doc = json.loads(data)
                        doc["ingress"]["overdue_ms"] += revision
                        data = json.dumps(doc).encode()
                    dst.writestr(ZipInfo(entry),data)
            pairs.extend([core+"-r"+str(revision),str(path)])
        return cli(str(revision),"test.pem","repo",*pairs,mapping=mapping,reject=reject)

    if len(sys.argv) > 2:
        candidates = Path(sys.argv[2]).resolve()
        contracts = []
        def collect(folder, rows):
            for row in rows:
                contract = {key:row[key] for key in ("sha256","size","apis","requires")}
                contract["protocol"] = row["wireProtocol"]
                installed = root/"installed"/row["sha256"]
                installed.mkdir(parents=True, exist_ok=True)
                path = installed/"runtime-v14.nclr"
                full = root/folder/(row["sha256"]+".nclr")
                if row.get("delta"):
                    base = root/"installed"/row["delta"]["base"]/"runtime-v14.nclr"
                    patch = root/folder/(row["delta"]["sha256"]+".ncd")
                    decoded = client_delta(row, base, patch, full, b"NCD2")
                    broken = root/"broken.ncd"
                    broken.write_bytes(patch.read_bytes()[:-1])
                    args = ["--apply-delta",str(root/folder/"catalog.json"),row["sha256"],str(base)]
                    cli(*args,str(broken),str(path),reject=True)
                    assert not path.exists()
                    cli(*args,str(patch),str(root/"reference.nclr"))
                    assert (root/"reference.nclr").read_bytes() == decoded
                    (root/"reference.nclr").unlink()
                    path.write_bytes(decoded)
                    assert path.read_bytes() == full.read_bytes()
                elif path.exists():
                    assert path.read_bytes() == full.read_bytes()
                else:
                    shutil.copyfile(full, path)
                contracts.append([str(path), contract])
        for rev in (1, 2):
            args = []
            for core in cores:
                src = candidates / (core + ".nclr")
                if rev == 2:
                    dst = root / (core + "-update.nclr")
                    with ZipFile(src) as archive, ZipFile(dst, "w") as out:
                        for name in archive.namelist():
                            data = archive.read(name)
                            if name == "clock.wasm" and b"weather_step" in data:
                                # Signed revision two changes precipitation speed in the guest.
                                for sign in (1, -1):
                                    before = struct.pack("<f", sign * .01)
                                    assert data.count(before) == 1
                                    data = data.replace(before, struct.pack("<f", sign * .025))
                            if name == "ingress.wasm":
                                # Deliberately reverse the guest comparison in revision two.
                                # A native-only implementation would select the smaller budget.
                                # The batch-aware module wraps the budget in an extra if.
                                budget = bytes([32,3,32,2,32,0,32,1,0x66,0x1b])
                                assert data.count(budget) == 1
                                data = data.replace(budget, budget[:-2] + bytes([0x65,0x1b]))
                            if name == "nclr-engine.json":
                                doc = json.loads(data)
                                doc["ingress"]["overdue_ms"] += 1
                                if "fluid_ticks" in doc:
                                    doc["fluid_ticks"] = [3,11,6] if core == "26.3" else [7,15,8]
                                data = json.dumps(doc, sort_keys=True).encode()
                            out.writestr(ZipInfo(name), data)
                    src = dst
                args.extend([core+"-r"+str(rev), str(src)])
            cli(str(rev),"test.pem","small",*args,mapping={c+"-r2":c+"-r1" for c in cores} if rev==2 else {})
            rows = releases("small")
            collect("small", rows)
            if rev == 1:
                original = rows
                cli("--export-site","small","small-site")
            else:
                for row in rows:
                    patch = root/"small"/(row["delta"]["sha256"]+".ncd")
                    assert patch.read_bytes().startswith(b"NCD2")
                    print(row["core"], patch.stat().st_size, "of", row["size"])
        cli("--restore","small-site","small-back","3","test.pem")
        restored = releases("small-back")
        assert restored == original
        collect("small-back", restored)
        if "--pulley" in sys.argv[3:]:
            # Executable but invalid decisions: one trap and one budget above the ceiling.
            import runpy
            engine = runpy.run_path(str(here / "release-baselines.py"))
            program = engine["ingress_program"]()
            for core in cores:
                for case, replacement in (("trap", bytes([0, 0])), ("oversize", bytes([32, 1]))):
                    folder = root / "fallback" / core / case
                    folder.mkdir(parents=True)
                    # The catchup branch either traps or returns the overdue age (50000 us).
                    assert program.endswith(bytes([0,32,3,32,2,32,0,32,1,0x66,0x1b,11]))
                    altered = program[:-11] + replacement + program[-9:]
                    pack = engine["package"](core, ingress_wasm=altered,
                        ingress=dict(overdue_ms=50, frame_us=1000, catchup_us=4000))
                    (folder / "runtime-v12.nclr").write_bytes(pack)
                from io import BytesIO
                weather = engine["package"](core, clock=True, weather=True)
                for case, op in (("trap", 0), ("invalid", 0x92)):
                    folder = root / "fallback" / core / ("weather-" + case)
                    folder.mkdir(parents=True)
                    with ZipFile(BytesIO(weather)) as src, ZipFile(folder/"runtime-v12.nclr", "w") as dst:
                        for name in src.namelist():
                            data = src.read(name)
                            if name == "clock.wasm":
                                end = bytes([0x96, 0xbb, 11, 11])
                                assert data.endswith(end)
                                data = data[:-4] + bytes([op]) + end[1:]
                            dst.writestr(name, data)
                # Replace delta * rate with delta - rate (hold), + (oversize), or unreachable.
                original = bytes([32,0,32,1,32,2,0xa2,0xa0,11])
                for case, op in (("hold", 0xa1), ("fast", 0xa0), ("trap", 0)):
                    folder = root / "fallback" / core / ("time-" + case)
                    folder.mkdir(parents=True)
                    with ZipFile(BytesIO(weather)) as src, ZipFile(folder/"runtime-v12.nclr", "w") as dst:
                        for name in src.namelist():
                            data = src.read(name)
                            if name == "clock.wasm":
                                assert data.count(original) == 1
                                data = data.replace(original, original[:6] + bytes([op]) + original[7:])
                            dst.writestr(name, data)
            plan = root/"verified-contracts.json"
            plan.write_text(json.dumps(contracts))
            subprocess.run([sys.executable,here/"test-wire.py",sys.argv[4],fixtures],
                env=dict(os.environ,NCLR_VERIFIED_CONTRACTS=str(plan),NCLR_INGRESS_FAILURES=str(root/"fallback")),check=True)
    publish(1)
    first = releases("repo")
    cli("--export-site","repo","snapshot")
    publish(2,{c+"-r2":c+"-r1" for c in cores})
    second = releases("repo")
    assert len(first) == len(second) == 2
    for base, target in zip(first,second):
        assert base["core"] == target["core"]
        assert target["updates"] == [base["sha256"]]
        assert target["delta"]["base"] == base["sha256"]
        client_delta(target, root/"snapshot"/(base["sha256"]+".nclr"),
                     root/"repo"/(target["delta"]["sha256"]+".ncd"),
                     root/"repo"/(target["sha256"]+".nclr"), b"NCD1")
        assert {"food-wasm-v1","clock-wasm-v1","chunk-ingress-v1","registry-aliases-v1","frame-pacing-v1","session-nbt-v1"} <= set(target["requires"])
    publish(3,{"26.3-r3":"26.4.1-r2"},reject=True)
    assert releases("repo") == second
    cli("--restore","snapshot","rollback","4","test.pem")
    assert releases("rollback") == first
    print("PASS two signed revisions, both delta bases, cross-core refusal and rollback")
