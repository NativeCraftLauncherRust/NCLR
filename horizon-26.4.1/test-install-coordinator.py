"""Exercise the actual Swift installation coordinator with deterministic transport and contract doubles."""
from pathlib import Path
import os
import subprocess
import tempfile

src = (Path(__file__).resolve().parents[1]/"ios/NCLRVersionPacks.swift").read_text("utf8")
def section(a,b):
    start = src.index("    private static func "+a+"(")
    return src[start:src.index("    private static func "+b+"(", start)]

fixture = r"""
import Foundation
@main enum TestInstall {
    static let root = URL(fileURLWithPath: CommandLine.arguments[1], isDirectory: true)
    static let saveLock = NSLock()
    enum Failure: Error { case invalid }
    struct Patch: Equatable {
        let base: String
        let sha256 = "patch"
        let size = 1
    }
    struct Release: Equatable {
        let sha256: String
        let core: String
        let delta: Patch?
        let runtimeABI = 14
        var wireProtocol: Int { core == "26.3" ? 777 : 779 }
        let filename = "runtime-v14.nclr"
        var size: Int { sha256.utf8.count }
        func compatible(with abi: UInt32) -> Bool { abi == 24 }
    }
    struct Catalog { let revision: Int; let releases: [Release] }
    static var releases: [Release] = []
    static var requests: [String] = []
    static var mode = ""
    static func verify(_ data: Data) throws -> Catalog {
        guard data == Data([1]) else { throw Failure.invalid }
        return Catalog(revision: 1, releases: releases)
    }
    static func validDigest(_ hash: String) -> Bool { releases.contains { $0.sha256 == hash } }
    static func digest(_ data: Data) -> String { String(decoding: data, as: UTF8.self) }
    static func checkContract(_ release: Release, path: String, hostABI: UInt32) throws {
        if mode == "reject" { throw Failure.invalid }
    }
    static func fetch(_ file: String, maximum: Int, automatic: Bool) async throws -> Data {
        precondition(automatic)
        requests.append(file)
        if file == "patch.ncd" {
            if mode == "offline" { throw Failure.invalid }
            if mode == "cancel" { withUnsafeCurrentTask { $0?.cancel() }; throw CancellationError() }
            return Data([1])
        }
        precondition(file.hasSuffix(".nclr"))
        return Data((mode == "corrupt" ? "bad" : String(file.dropLast(5))).utf8)
    }
    static func applyDelta(_ patch: Data, base: Data, release: Release) throws -> Data {
        guard mode == "delta" else { throw Failure.invalid }
        precondition(digest(base) == release.delta!.base)
        return Data(release.sha256.utf8)
    }
""" + section("save","applyDelta").split("    @objc(verifiedPath:hostABI:)")[0] + section("install","localReleases") + r"""
    static func main() async throws {
        let index = Data([1])
        for core in ["26.3","26.4.1"] {
            let old = Release(sha256: core+"-base", core: core, delta: nil)
            releases.append(old)
            try await install(old, index: index, hostABI: 24, automatic: true)
            for test in ["delta","offline","invalid","corrupt","reject","cancel","other"] {
                mode = test
                requests = []
                let next = Release(sha256: core+"-"+test, core: test == "other" ? "other" : core,
                                   delta: Patch(base: old.sha256))
                releases.append(next)
                let job = Task.detached { try await install(next, index: index, hostABI: 24, automatic: true) }
                let failed = ["corrupt","reject","cancel"].contains(test)
                switch await job.result {
                case .success: precondition(!failed)
                case .failure: precondition(failed)
                }
                let full = next.sha256+".nclr"
                let expected = test == "other" ? [full] : (["cancel","delta"].contains(test) ? ["patch.ncd"] : ["patch.ncd",full])
                precondition(requests == expected)
                precondition((verifiedPath(next.sha256, hostABI: 24) == nil) == failed)
                precondition(verifiedPath(old.sha256, hostABI: 24) != nil)
                if !failed {
                    try await install(next, index: index, hostABI: 24, automatic: true)
                    precondition(requests == expected)
                }
            }
            print("PASS", core, "Swift install, delta fallback, cancellation, rejection, cache and base retention")
        }
    }
}
"""
with tempfile.TemporaryDirectory() as tmp:
    script = Path(tmp)/"install.swift"
    script.write_text(fixture,encoding="utf8")
    exe = Path(tmp)/("install.exe" if os.name == "nt" else "install")
    subprocess.run(["swiftc","-parse-as-library",str(script),"-o",str(exe)],check=True)
    subprocess.run([str(exe),tmp],check=True)
