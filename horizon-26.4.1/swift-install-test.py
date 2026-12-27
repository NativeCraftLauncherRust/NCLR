"""Compile the iOS Swift installation path against local release artifacts."""
from pathlib import Path
import json, os, shlex, subprocess

here = Path(__file__).resolve().parent
source = (here.parent/"ios/NCLRVersionPacks.swift").read_text("utf8")

def section(start, end):
    pos = source.index(start)
    return source[pos:source.index(end, pos)]

def build(root):
    verify = section("    private static func verify(", "    private static func fetch(")
    key = 'Bundle.main.object(forInfoDictionaryKey: "NCLRCommunityRegistryPublicKey") as? String'
    verify = verify.replace(key, "Optional(CommandLine.arguments[7])")
    if os.name == "nt":
        # Only accept the two exact envelopes verified by the Node CLI in this run.
        a = verify.index("        guard let encoded")
        b = verify.index("        let catalog", a)
        verify = verify[:a] + """        let current = try read(1), prior = try read(6)
        guard bytes == current || bytes == prior, let payload = Data(base64Encoded: envelope.payload)
        else { throw Failure.invalid }
""" + verify[b:]
    fixture = """import Foundation
#if !os(Windows)
import CryptoKit
#endif
func nclr_requires_baseline() -> Int { 1 }
@main enum Client {
""" + section("    struct Envelope:", "    private static let endpoint") + section(
        "    private static let limit", "    private static var root") + """
    static var root: URL { URL(fileURLWithPath: CommandLine.arguments[5], isDirectory: true) }
    #if os(Windows)
    static func digest(_ bytes: Data) -> String {
        var output = [UInt8](repeating: 0, count: 32)
        let ok = bytes.withUnsafeBytes { (buf: UnsafeRawBufferPointer) in
            test_sha256(buf.bindMemory(to: UInt8.self).baseAddress, buf.count, &output)
        }
        precondition(ok)
        return output.map { String(format: "%02x", $0) }.joined()
    }
    #else
""" + section("    private static func digest(", "    private static func validDigest(") + """
    #endif
""" + section("    private static func validDigest(", "    private static func verify(") + verify + section(
        "    private static func save(", "    @objc(verifiedPath:") + section(
        "    private static func applyDelta(", "    private static func localReleases(") + """
    static func checkContract(_ release: Release, path: String, hostABI: UInt32) throws {
        guard release.compatible(with: hostABI) else { throw Failure.invalid }
    }
    static var requests: [String] = []
    static var damage = false, damageFull = false
    static func read(_ i: Int) throws -> Data {
        try Data(contentsOf: URL(fileURLWithPath: CommandLine.arguments[i]))
    }
    static func fetch(_ file: String, maximum: Int, automatic: Bool) async throws -> Data {
        requests.append(file)
        var bytes = try read(file.hasSuffix(".ncd") ? 3 : 4)
        precondition(maximum == bytes.count)
        if damageFull || (damage && file.hasSuffix(".ncd")) { bytes[0] ^= 1 }
        return bytes
    }
    static func main() async throws {
        let index = try read(1)
        let prior = try read(6)
        let release = try verify(index).releases.first { $0.sha256 == CommandLine.arguments[8] }!
        let previous = try verify(prior).releases.first { $0.sha256 == release.delta!.base }!
        let envelope = try JSONDecoder().decode(Envelope.self, from: index)
        var signature = Data(base64Encoded: envelope.signature)!
        signature[0] ^= 1
        let altered = try JSONEncoder().encode(Envelope(payload: envelope.payload, signature: signature.base64EncodedString()))
        precondition((try? verify(altered)) == nil)
        let abi: UInt32 = release.core == "26.3" ? (1 << 30) | 24 : 24
        let base = try read(2), patch = try read(3), full = try read(4)
        precondition(release.canUpgrade(previous))
        precondition(release.updates?.contains(previous.sha256) == true)
        precondition(release.incompatiblePredecessors([previous]).isEmpty)
        func oldAPI(_ name: String, _ major: UInt16, _ minor: UInt16, _ event: String,
                    _ hash: String) -> Release {
            Release(apis: [ExtensionAPI(name: name, event: event, major: major, minor: minor)],
                    delta: nil, updates: nil, version: previous.version, core: previous.core,
                    sha256: hash, size: previous.size, modABI: previous.modABI,
                    runtimeABI: previous.runtimeABI, wireProtocol: previous.wireProtocol, requires: previous.requires)
        }
        let missing = oldAPI("ext_missing", 1, 0, "", previous.sha256)
        let unrelated = oldAPI("ext_missing", 1, 0, "", release.sha256)
        precondition(release.incompatiblePredecessors([missing, unrelated]) == [previous.version])
        if let api = release.apis?.first {
            for changed in [oldAPI(api.name, api.major + 1, 0, api.event, previous.sha256),
                            oldAPI(api.name, api.major, api.minor + 1, api.event, previous.sha256),
                            oldAPI(api.name, api.major, api.minor, api.event + "_changed", previous.sha256)] {
                precondition(release.incompatiblePredecessors([changed]) == [previous.version])
            }
        }
        precondition(!release.compatible(with: abi ^ (1 << 30)))
        try save(prior, base, previous, hostABI: abi)
        var wrong = base
        wrong[0] ^= 1
        precondition((try? applyDelta(patch, base: wrong, release: release)) == nil)
        let delta = release.delta!.sha256 + ".ncd"
        damageFull = true
        do {
            try await install(release, index: index, hostABI: abi)
            fatalError("accepted corrupt full download")
        } catch {
            precondition(requests == [delta, release.sha256 + ".nclr"])
            precondition(verifiedRelease(release.sha256, hostABI: abi) == nil)
            precondition(verifiedRelease(previous.sha256, hostABI: abi)?.2 == base)
        }
        damageFull = false
        for corrupt in [false,true] {
            requests = []
            damage = corrupt
            try await install(release, index: index, hostABI: abi)
            precondition(requests == (corrupt ? [delta, release.sha256 + ".nclr"] : [delta]))
            precondition(verifiedRelease(release.sha256, hostABI: abi)?.2 == full)
            precondition(verifiedRelease(previous.sha256, hostABI: abi)?.2 == base)
            try await install(release, index: index, hostABI: abi)
            precondition(requests.count == (corrupt ? 2 : 1))
            let stored = try Data(contentsOf: root.appendingPathComponent(release.sha256).appendingPathComponent("catalog.json"))
            precondition(stored == index)
            if !corrupt {
                try FileManager.default.removeItem(at: root.appendingPathComponent(release.sha256))
            }
        }
        print("PASS Swift/C install, corrupt delta fallback, cache and base retention", release.core)
    }
}
"""
    script = root/"swift-install.swift"
    script.write_text(fixture, encoding="utf8")
    exe = root/("swift-install.exe" if os.name=="nt" else "swift-install")
    args = ["-parse-as-library","-swift-version","5","-import-objc-header", str(here/"test-swift-delta.h"),str(script)]
    if os.name == "nt":
        obj = root/"hash.obj"
        subprocess.run(shlex.split(os.environ.get("CC","clang"))+["-c",str(here/"test-swift-delta.c"),"-o",str(obj)],check=True)
        if "NCLR_SWIFT_BUILD" in os.environ:
            subprocess.run(json.loads(os.environ["NCLR_SWIFT_BUILD"])+[str(exe),str(obj),*args],check=True)
            return exe
        args += [str(obj),"-lbcrypt"]
    subprocess.run(["swiftc",*args,"-o",str(exe)],check=True)
    return exe
