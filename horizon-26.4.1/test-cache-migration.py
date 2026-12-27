"""Run the iOS cache reader with a fixture catalog and digest, without UIKit."""
from pathlib import Path
import shutil
import subprocess
import tempfile

source = (Path(__file__).resolve().parents[1] / "ios/NCLRVersionPacks.swift").read_text("utf8")
reader = source[source.index("    private static func verifiedRelease("):
                source.index("    private static func verifiedPath(")]
if not shutil.which("swift"):
    print("SKIP cache migration fixtures (Swift toolchain missing)")
    raise SystemExit()

fixture = r"""
import Foundation
enum Cache {
    static let root = URL(fileURLWithPath: CommandLine.arguments[1], isDirectory: true)
    static let saveLock = NSLock()
    enum Failure: Error { case invalid }
    static var reject = false
    static func checkContract(_ release: Release, path: String, hostABI: UInt32) throws {
        if reject { throw Failure.invalid }
    }
    struct Release: Equatable {
        let runtimeABI: Int
        let version: Int
        let sha256 = "hash"
        let size = 3
        var filename: String { "runtime-v\(runtimeABI).nclr" }
        func compatible(with abi: UInt32) -> Bool { abi == 20 }
    }
    struct Catalog { let revision: Int; let releases: [Release] }
    static func validDigest(_ value: String) -> Bool { value == "hash" }
    static func digest(_ bytes: Data) -> String { bytes == Data("abc".utf8) ? "hash" : "bad" }
    static func verify(_ index: Data) throws -> Catalog {
        guard let abi = index.first, abi > 0 else { throw Failure.invalid }
        let revision = Int(index.dropFirst().first ?? 1)
        return Catalog(revision: revision, releases: [Release(runtimeABI: Int(abi), version: Int(index.last!))])
    }
""" + reader + r"""
    static func test() throws {
        let fm = FileManager.default
        let dir = root.appendingPathComponent("hash")
        try fm.createDirectory(at: dir, withIntermediateDirectories: false)
        let index = dir.appendingPathComponent("catalog.json")
        let old = dir.appendingPathComponent("runtime-v13.hmod")
        let new = dir.appendingPathComponent("runtime-v13.nclr")
        func read() -> String? { verifiedRelease("hash", hostABI: 20)?.0.lastPathComponent }
        try Data([13]).write(to: index)
        try Data("bad".utf8).write(to: old)
        precondition(read() == nil && fm.fileExists(atPath: old.path))
        try Data("abc".utf8).write(to: old)
        precondition(verifiedRelease("hash", hostABI: 19) == nil)
        precondition(read() == new.lastPathComponent && !fm.fileExists(atPath: old.path))
        precondition(read() == new.lastPathComponent)
        let updated = Release(runtimeABI: 13, version: 2)
        let fresh = Data([13,2])
        reject = true
        precondition((try? reuseCached(updated, index: fresh, hostABI: 20)) == nil)
        precondition((try? Data(contentsOf: index)) == Data([13]))
        reject = false
        let reused = try reuseCached(updated, index: fresh, hostABI: 20)
        precondition(reused && verifiedRelease("hash", hostABI: 20)?.1 == updated)
        for stale in [Data([13,1,2]), Data([13,2,3]), Data([0]), Data([13,3,4])] {
            let item = stale.count == 3 && stale[1] == 2 ? Release(runtimeABI: 13, version: 3) : updated
            precondition((try? reuseCached(item, index: stale, hostABI: 20)) == nil)
            precondition((try? Data(contentsOf: index)) == fresh)
        }
        try Data(repeating: 13, count: 131073).write(to: index)
        precondition(read() == nil)
        try fm.removeItem(at: index)
        let external = root.appendingPathComponent("external")
        try Data([13]).write(to: external)
        #if os(Windows)
        print("SKIP symlink fixtures on Windows (requires link privileges)")
        #else
        try fm.createSymbolicLink(at: index, withDestinationURL: external)
        precondition(read() == nil)
        try fm.removeItem(at: index)
        #endif
        try Data([14]).write(to: index)
        try fm.moveItem(at: new, to: dir.appendingPathComponent("runtime-v14.hmod"))
        precondition(read() == nil)
        try Data([13]).write(to: index)
        try Data("abc".utf8).write(to: external)
        #if !os(Windows)
        try fm.createSymbolicLink(at: old, withDestinationURL: external)
        precondition(read() == nil)
        #endif
    }
}
try Cache.test()
"""
with tempfile.TemporaryDirectory() as tmp:
    script = Path(tmp) / "cache.swift"
    script.write_text(fixture, encoding="utf8")
    subprocess.run(["swift", str(script), tmp], check=True)
print("PASS verified cache migration, catalog refresh, stale revision and invalid input rejection")
