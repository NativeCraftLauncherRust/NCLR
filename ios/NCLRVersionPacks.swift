import Foundation
import CryptoKit
import UIKit

// Version packs are signed WASM/content packages. They never supply native code.
@objc(NCLRVersionPacks)
final class NCLRVersionPacks: NSObject {
    struct Envelope: Codable { let payload, signature: String }
    struct Catalog: Codable { let schema, revision: Int; let releases: [Release] }
    struct Delta: Codable, Equatable {
        let base, sha256: String
        let size: Int
    }
    struct ExtensionAPI: Codable, Equatable {
        let name, event: String
        let major, minor: UInt16
    }
    private struct CatalogContract: Encodable {
        let sha256: String
        let size: Int
        let wireProtocol: Int
        let apis: [ExtensionAPI]
        let requires: [String]
        enum CodingKeys: String, CodingKey {
            case sha256, size, apis, requires
            case wireProtocol = "protocol"
        }
    }
    struct Release: Codable, Equatable {
        let apis: [ExtensionAPI]?
        let delta: Delta?
        let updates: [String]?
        let version, core, sha256: String
        let size, modABI, runtimeABI, wireProtocol: Int
        let requires: [String]

        var filename: String { runtimeABI >= 2 ? "runtime-v\(runtimeABI).nclr" : "runtime.nclr" }

        func canUpgrade(_ previous: Release) -> Bool {
            guard previous.core == core, previous.wireProtocol == wireProtocol,
                  previous.modABI == modABI else { return false }
            return (previous.apis ?? []).allSatisfy { old in
                (apis ?? []).contains { next in
                    next.name == old.name && next.major == old.major &&
                    next.minor >= old.minor && next.event == old.event
                }
            }
        }

        // A delta base describes byte reuse only. Only signed update links
        // identify predecessors whose mod contracts should be compared.
        func incompatiblePredecessors(_ installed: [Release]) -> [String] {
            let sources = Set(updates ?? [])
            return installed.compactMap { previous in
                guard sources.contains(previous.sha256), !canUpgrade(previous) else { return nil }
                return previous.version
            }
        }

        func compatible(with hostABI: UInt32) -> Bool {
            incompatibility(hostABI) == nil
        }

        func incompatibility(_ hostABI: UInt32) -> String? {
            // Upper bits pin the catalog to the initiating storage scope across awaits.
            let scope = hostABI >> 30
            let abi = hostABI & 0x3fffffff
            guard scope == 0 || scope == 2 || (scope == 1 && abi >= 19) else {
                return "共享引擎需要宿主 ABI 19"
            }
            let legacy = scope != 0
            if (12...14).contains(runtimeABI) {
                var required = Set(["engine-rules-v12", "regeneration-wasm-v1"])
                if runtimeABI >= 13 {
                    var kinds = ["","heal","exhaustion"]
                    if runtimeABI == 14 {
                        kinds += ["uppercase","json.pointer","item.use","block.break","entity.attack"]
                        required.insert("text-api-v1")
                    }
                    guard let apis = apis, (1...(runtimeABI == 14 ? 11 : 6)).contains(apis.count),
                          Set(apis.map(\.name)).count == apis.count,
                          apis.allSatisfy({ $0.major > 0 && kinds.contains($0.event) &&
                              $0.name.range(of: #"\Aext_[a-z0-9_]{1,44}\z"#, options: .regularExpression) != nil })
                    else { return "扩展 API 不兼容" }
                    required.insert("numeric-api-v1")
                }
                let extras: Set<String> = ["fluid-registry-v1", "fluid-ticks-v1", "autosave-v1", "known-core-v1", "weather-wasm-v1", "food-wasm-v1", "clock-wasm-v1", "chunk-ingress-v1", "ingress-wasm-v1", "registry-aliases-v1", "frame-pacing-v1", "session-nbt-v1"]
                let requested = extras.intersection(requires)
                if !requested.isEmpty {
                    if requested.contains("fluid-registry-v1") && abi < 24 {
                        return "流体注册表需要 ABI 24 宿主"
                    }
                    if requested.contains("fluid-ticks-v1") && abi < 23 {
                        return "流体更新间隔需要 ABI 23 宿主"
                    }
                    if requested.contains("autosave-v1") || requested.contains("known-core-v1") {
                        guard abi >= 22 else { return "自动存档或注册表协商需要 ABI 22 宿主" }
                    }
                    if requested.contains("weather-wasm-v1") {
                        guard requested.contains("clock-wasm-v1"), abi >= 21 else { return "天气模拟需要时钟模块和 ABI 21 宿主" }
                    }
                    let minimum: UInt32
                    if requested.contains("ingress-wasm-v1") {
                        guard requested.contains("chunk-ingress-v1") else { return "缺少区块收包限制" }
                        minimum = 20
                    } else if requested.contains("session-nbt-v1") { minimum = 18 }
                    else if requested.contains("frame-pacing-v1") { minimum = 17 }
                    else { minimum = requested.contains("registry-aliases-v1") ? 16 : 15 }
                    guard abi >= minimum else { return "需要新版引擎宿主" }
                    required.formUnion(requested)
                }
                guard abi >= UInt32(runtimeABI), core == (legacy ? "26.3" : "26.4.1"),
                      wireProtocol == (legacy ? 777 : 779), modABI == 1,
                      Set(requires) == required, requires.count == required.count else {
                    return "需要 \(core) 核心及运行时 v\(runtimeABI)"
                }
                return nil
            }
            if nclr_requires_baseline() != 0 { return "单核心宿主需要运行时 v12 至 v14 的引擎包" }
            if legacy { return "需要 26.4.1 核心" }
            if core != "26.4.1" { return "需要核心 \(core)" }
            if wireProtocol != 779 { return "协议 \(wireProtocol) 不支持" }
            if modABI != 1 { return "模组 ABI \(modABI) 不支持" }
            if !(1...11).contains(runtimeABI) || runtimeABI > Int(hostABI) {
                return "需要运行时 v\(runtimeABI)，当前 v\(hostABI)"
            }
            let base = Set(["wasm-hmod-v1", "content-v1"])
            var expected = runtimeABI >= 2 ? base.union(["gameplay-v2", "play-layout-v2"]) : base
            if runtimeABI == 11 { expected.formUnion(["logic-wasm-v11", "gameplay-hooks-v11"]) }
            if runtimeABI >= 10 { expected.formUnion(["device-recovery-v10", "pass-handles-v10", "draw-rules-v10"]) }
            if runtimeABI >= 9 { expected.formUnion(["metal-device-v9", "metal-queue-v9", "post-commands-v9"]) }
            if runtimeABI >= 8 { expected.formUnion(["metal-surface-v8", "pixel-program-v8", "density-program-v8"]) }
            if runtimeABI >= 7 { expected.formUnion(["gpu-sampler-v7", "octaves-v7", "packet-rle-v7"]) }
            if runtimeABI >= 6 { expected.formUnion(["gpu-kernel-v6", "warped-noise-v6", "compression-v6"]) }
            if runtimeABI >= 5 { expected.formUnion(["gpu-post-v5", "noise-layers-v5", "framing-v5"]) }
            if runtimeABI >= 4 { expected.formUnion(["lightmap-v4", "density-v4", "codecs-v4"]) }
            if runtimeABI >= 3 { expected.formUnion(["packet-fields-v3", "worldgen-v3", "registries-v3", "render-v3"]) }
            let valid = runtimeABI >= 2 ? Set(requires) == expected : Set(requires).isSubset(of: base)
            return valid ? nil : "核心能力不匹配"
        }
    }
    enum Failure: LocalizedError {
        case invalid, network
        var errorDescription: String? {
            switch self {
            case .invalid: return "版本包签名、内容或版本信息无效，已保留原实例。"
            case .network: return "无法获取官网版本包，请稍后重试。"
            }
        }
    }
    private static let endpoint = "https://nclauncher.top/download/engines/v1/"
    private static let limit = 64 * 1024 * 1024
    private static let saveLock = NSLock()
    private static var root: URL {
        FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
            .appendingPathComponent("NCLRVersionPacks/v1", isDirectory: true)
    }
    private static func digest(_ data: Data) -> String {
        SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined()
    }
    private static func validDigest(_ value: String) -> Bool {
        value.utf8.count == 64 && value.utf8.allSatisfy { (48...57).contains($0) || (97...102).contains($0) }
    }
    private static func verify(_ bytes: Data) throws -> Catalog {
        let envelope = try JSONDecoder().decode(Envelope.self, from: bytes)
        guard let encoded = Bundle.main.object(forInfoDictionaryKey: "NCLRCommunityRegistryPublicKey") as? String,
              let rawKey = Data(base64Encoded: encoded.replacingOccurrences(of: "-", with: "+")
                .replacingOccurrences(of: "_", with: "/") + "="),
              let payload = Data(base64Encoded: envelope.payload),
              let signature = Data(base64Encoded: envelope.signature),
              try Curve25519.Signing.PublicKey(rawRepresentation: rawKey)
                .isValidSignature(signature, for: Data("NCLR/version-packs/v1\n".utf8) + payload)
        else { throw Failure.invalid }
        let catalog = try JSONDecoder().decode(Catalog.self, from: payload)
        guard catalog.schema == 1, catalog.revision > 0, catalog.releases.count <= 64,
              Set(catalog.releases.map(\.sha256)).count == catalog.releases.count,
              Set(catalog.releases.map(\.version)).count == catalog.releases.count,
              catalog.releases.allSatisfy({ validDigest($0.sha256) && (1...limit).contains($0.size) &&
                $0.version.range(of: #"\A[0-9][0-9A-Za-z._-]{0,39}\z"#, options: .regularExpression) != nil })
        else { throw Failure.invalid }
        var sources = Set<String>()
        for release in catalog.releases {
            let predecessors = release.updates ?? []
            guard predecessors.count <= 16 else { throw Failure.invalid }
            for source in predecessors {
                guard validDigest(source), source != release.sha256, sources.insert(source).inserted
                else { throw Failure.invalid }
            }
            if let patch = release.delta {
                guard validDigest(patch.base), validDigest(patch.sha256), patch.base != release.sha256,
                      patch.size >= 9, patch.size < release.size else { throw Failure.invalid }
            }
        }
        return catalog
    }
    private static func fetch(_ file: String, maximum: Int, automatic: Bool = false) async throws -> Data {
        guard let url = URL(string: endpoint + file) else { throw Failure.invalid }
        var request = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 60)
        if automatic {
            request.allowsCellularAccess = false
            request.allowsExpensiveNetworkAccess = false
            request.allowsConstrainedNetworkAccess = false
        }
        let (stream, response) = try await URLSession.shared.bytes(for: request)
        guard response.url == url, (response as? HTTPURLResponse)?.statusCode == 200,
              response.expectedContentLength <= Int64(maximum) else { throw Failure.network }
        var data = Data()
        for try await byte in stream {
            if data.count % 65536 == 0 { try Task.checkCancellation() }
            guard data.count < maximum else { throw Failure.invalid }
            data.append(byte)
        }
        return data
    }
    private static func checkContract(_ release: Release, path: String, hostABI: UInt32) throws {
        if (12...14).contains(release.runtimeABI) {
            let contract = CatalogContract(sha256: release.sha256, size: release.size,
                                           wireProtocol: release.wireProtocol,
                                           apis: release.apis ?? [], requires: release.requires)
            let metadata = String(decoding: try JSONEncoder().encode(contract), as: UTF8.self)
            guard let wire = Int32(exactly: release.wireProtocol) else { throw Failure.invalid }
            let status = path.withCString { path in
                metadata.withCString { nclr_host_catalog(hostABI, path, wire, $0) }
            }
            guard status == 0 else { throw Failure.invalid }
        }
        try Task.checkCancellation()
    }

    private static func save(_ index: Data, _ pack: Data, _ release: Release, hostABI: UInt32) throws {
        guard pack.count == release.size, digest(pack) == release.sha256 else { throw Failure.invalid }
        saveLock.lock()
        defer { saveLock.unlock() }
        let fm = FileManager.default
        try fm.createDirectory(at: root, withIntermediateDirectories: true)
        let dir = root.appendingPathComponent(release.sha256, isDirectory: true)
        let tmp = root.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try fm.createDirectory(at: tmp, withIntermediateDirectories: false)
        defer { try? fm.removeItem(at: tmp) }
        let staged = tmp.appendingPathComponent(release.filename)
        try pack.write(to: staged)
        try checkContract(release, path: staged.path, hostABI: hostABI)
        try index.write(to: tmp.appendingPathComponent("catalog.json"))
        try Task.checkCancellation()
        if fm.fileExists(atPath: dir.path) {
            _ = try fm.replaceItemAt(dir, withItemAt: tmp)
        } else {
            try fm.moveItem(at: tmp, to: dir)
        }
    }
    private static func verifiedRelease(_ hash: String, hostABI: UInt32) -> (URL, Release, Data)? {
        guard validDigest(hash) else { return nil }
        saveLock.lock()
        defer { saveLock.unlock() }
        guard let (path, release, bytes, _, _) = readLocked(hash, hostABI: hostABI) else { return nil }
        return (path, release, bytes)
    }

    // A reissued release can carry a corrected catalog entry without changing
    // the engine bytes. Validate both under the same lock as publication.
    private static func reuseCached(_ release: Release, index: Data, hostABI: UInt32) throws -> Bool {
        saveLock.lock()
        defer { saveLock.unlock() }
        try Task.checkCancellation()
        guard let (path, _, bytes, prior, cached) = readLocked(release.sha256, hostABI: hostABI) else { return false }
        guard path.lastPathComponent == release.filename, bytes.count == release.size,
              release.compatible(with: hostABI) else { throw Failure.invalid }
        let file = path.deletingLastPathComponent().appendingPathComponent("catalog.json")
        let fresh = try verify(index)
        guard fresh.releases.contains(release), fresh.revision >= cached.revision,
              fresh.revision != cached.revision || cached.releases.contains(release)
        else { throw Failure.invalid }
        try checkContract(release, path: path.path, hostABI: hostABI)
        try Task.checkCancellation()
        if index != prior { try index.write(to: file, options: .atomic) }
        return true
    }

    // Caller holds saveLock. Only migrate a legacy name after digest verification.
    private static func readLocked(_ hash: String, hostABI: UInt32) -> (URL, Release, Data, Data, Catalog)? {
        guard validDigest(hash) else { return nil }
        let fm = FileManager.default
        let dir = root.appendingPathComponent(hash, isDirectory: true)
        let index = dir.appendingPathComponent("catalog.json")
        guard let folder = try? fm.attributesOfItem(atPath: dir.path),
              folder[.type] as? FileAttributeType == .typeDirectory,
              let info = try? fm.attributesOfItem(atPath: index.path),
              info[.type] as? FileAttributeType == .typeRegular,
              let count = (info[.size] as? NSNumber)?.intValue, (1...131072).contains(count),
              let data = try? Data(contentsOf: index), data.count == count,
              let catalog = try? verify(data),
              let release = catalog.releases.first(where: { $0.sha256 == hash && $0.compatible(with: hostABI) })
        else { return nil }
        let canonical = dir.appendingPathComponent(release.filename)
        var path = canonical
        if !fm.fileExists(atPath: canonical.path) {
            guard release.runtimeABI < 14 else { return nil }
            let legacy = release.runtimeABI >= 2 ? "runtime-v\(release.runtimeABI).hmod" : "runtime.hmod"
            path = dir.appendingPathComponent(legacy)
        }
        guard let attrs = try? fm.attributesOfItem(atPath: path.path),
              attrs[.type] as? FileAttributeType == .typeRegular,
              (attrs[.size] as? NSNumber)?.intValue == release.size,
              let bytes = try? Data(contentsOf: path, options: .uncached),
              bytes.count == release.size, digest(bytes) == hash else { return nil }
        if path != canonical {
            do { try fm.moveItem(at: path, to: canonical) }
            catch { return nil }
        }
        return (canonical, release, bytes, data, catalog)
    }

    private static func verifiedPath(_ hash: String, hostABI: UInt32) -> String? {
        verifiedRelease(hash, hostABI: hostABI)?.0.path
    }

    @objc(verifiedPath:hostABI:)
    static func verifiedRollbackPath(_ hash: String, hostABI: UInt32) -> String? {
        guard let (path, release, _) = verifiedRelease(hash, hostABI: hostABI) else { return nil }
        do { try checkContract(release, path: path.path, hostABI: hostABI) }
        catch { return nil }
        return path.path
    }

    // One verification yields the path and contract; the engine rechecks the bytes.
    @objc(verifiedLaunchForHash:hostABI:)
    static func verifiedLaunch(forHash hash: String, hostABI: UInt32) -> [String]? {
        guard let (path, release, _) = verifiedRelease(hash, hostABI: hostABI) else { return nil }
        let contract = CatalogContract(sha256: release.sha256, size: release.size,
                                       wireProtocol: release.wireProtocol,
                                       apis: release.apis ?? [], requires: release.requires)
        guard let bytes = try? JSONEncoder().encode(contract),
              let metadata = String(data: bytes, encoding: .utf8) else { return nil }
        return [path.path, metadata]
    }


    private static func applyDelta(_ patch: Data, base: Data, release: Release) throws -> Data {
        guard let descriptor = release.delta, patch.count == descriptor.size,
              digest(patch) == descriptor.sha256, digest(base) == descriptor.base,
              (1...limit).contains(release.size) else { throw Failure.invalid }
        try Task.checkCancellation()
        var result = Data(count: release.size)
        let decoded = result.withUnsafeMutableBytes { (out: UnsafeMutableRawBufferPointer) in
            patch.withUnsafeBytes { (delta: UnsafeRawBufferPointer) in
                base.withUnsafeBytes { (old: UnsafeRawBufferPointer) in
                    nclr_delta_decode(delta.bindMemory(to: UInt8.self).baseAddress, delta.count,
                                      old.bindMemory(to: UInt8.self).baseAddress, old.count,
                                      out.bindMemory(to: UInt8.self).baseAddress, out.count)
                }
            }
        }
        try Task.checkCancellation()
        guard decoded, digest(result) == release.sha256 else { throw Failure.invalid }
        return result
    }

    private static func install(_ release: Release, index: Data, hostABI: UInt32, automatic: Bool = false) async throws {
        guard release.compatible(with: hostABI) else { throw Failure.invalid }
        if try reuseCached(release, index: index, hostABI: hostABI) { return }
        var result: Data?
        if let patch = release.delta,
           let (_, previous, base) = verifiedRelease(patch.base, hostABI: hostABI),
           previous.core == release.core, previous.wireProtocol == release.wireProtocol {
            do {
                let bytes = try await fetch(patch.sha256 + ".ncd", maximum: patch.size, automatic: automatic)
                result = try applyDelta(bytes, base: base, release: release)
            } catch {
                try Task.checkCancellation()
                // Retry the original signed release once using the full object.
            }
        }
        let bytes: Data
        if let result = result { bytes = result }
        else {
            do { bytes = try await fetch(release.sha256 + ".nclr", maximum: release.size, automatic: automatic) }
            catch {
                guard release.runtimeABI < 14, !Task.isCancelled else { throw error }
                bytes = try await fetch(release.sha256 + ".hmod", maximum: release.size, automatic: automatic)
            }
        }
        try Task.checkCancellation()
        try save(index, bytes, release, hostABI: hostABI)
        guard verifiedPath(release.sha256, hostABI: hostABI) != nil else { throw Failure.invalid }
    }

    private static func localReleases(hostABI: UInt32) -> [Release] {
        let dirs = (try? FileManager.default.contentsOfDirectory(at: root, includingPropertiesForKeys: nil)) ?? []
        return dirs.compactMap { dir -> Release? in
            let hash = dir.lastPathComponent
            guard let (_, item, _) = verifiedRelease(hash, hostABI: hostABI) else { return nil }
            return item
        }.sorted { $0.version.localizedStandardCompare($1.version) == .orderedDescending }
    }

    @MainActor private static func remoteCatalog(automatic: Bool = false) async throws -> (Data, Catalog) {
        let data = try await fetch("catalog.json", maximum: 131072, automatic: automatic)
        try Task.checkCancellation()
        let list = try verify(data)
        let key = "NCLR.VersionPacks.revision.v1"
        let defaults = UserDefaults.standard
        let current = defaults.integer(forKey: key)
        let payload = try JSONDecoder().decode(Envelope.self, from: data).payload
        let fingerprint = digest(Data(payload.utf8))
        if list.revision < current { throw Failure.invalid }
        if list.revision == current, let old = defaults.string(forKey: key + ".\(current)"), old != fingerprint {
            throw Failure.invalid
        }
        defaults.set(fingerprint, forKey: key + ".\(list.revision)")
        defaults.set(list.revision, forKey: key)
        if current != list.revision { defaults.removeObject(forKey: key + ".\(current)") }
        return (data, list)
    }

    private static let autoKey = "NCLR.VersionPacks.auto.264"
    @MainActor private static var prefetch: Task<Void, Never>?
    @MainActor private static var nextCheck: [String: Date] = [:]

    @MainActor @objc(autoEnabled)
    static func autoEnabled() -> Bool { UserDefaults.standard.bool(forKey: autoKey) }

    @MainActor @objc(setAutoEnabled:)
    static func setAutoEnabled(_ enabled: Bool) {
        UserDefaults.standard.set(enabled, forKey: autoKey)
        if !enabled { prefetch?.cancel(); nextCheck.removeAll() }
    }

    @MainActor @objc(checkUpdatesFor:hostABI:)
    static func checkUpdates(for hash: String, hostABI: UInt32) {
        guard autoEnabled(), validDigest(hash), hostABI > 0, !busy, prefetch == nil,
              Date() >= (nextCheck[hash] ?? .distantPast) else { return }
        prefetch = Task { @MainActor in
            defer { prefetch = nil }
            do {
                let (data, list) = try await remoteCatalog(automatic: true)
                try Task.checkCancellation()
                UserDefaults.standard.removeObject(forKey: autoKey + ".ready." + hash)
                guard let target = list.releases.first(where: { $0.updates?.contains(hash) == true }),
                      target.compatible(with: hostABI) else {
                    nextCheck[hash] = Date().addingTimeInterval(21600)
                    return
                }
                let worker = Task.detached(priority: .utility) {
                    try Task.checkCancellation()
                    guard let (previousURL, previous, _) = verifiedRelease(hash, hostABI: hostABI),
                          target.canUpgrade(previous) else { throw Failure.invalid }
                    try checkContract(previous, path: previousURL.path, hostABI: hostABI)
                    try await install(target, index: data, hostABI: hostABI, automatic: true)
                }
                try await withTaskCancellationHandler(operation: { try await worker.value },
                                                      onCancel: { worker.cancel() })
                try Task.checkCancellation()
                nextCheck[hash] = Date().addingTimeInterval(21600)
                UserDefaults.standard.set(target.version + " · " + String(target.sha256.prefix(8)),
                                          forKey: autoKey + ".ready." + hash)
            } catch {
                if !Task.isCancelled { nextCheck[hash] = Date().addingTimeInterval(900) }
            }
        }
    }

    @MainActor @objc(updateStatusFor:)
    static func updateStatus(for hash: String) -> String {
        if autoEnabled(), let name = UserDefaults.standard.string(forKey: autoKey + ".ready." + hash) {
            return "已预下载 " + name + "，请从已安装版本中选择。"
        }
        return "自动更新仅预下载当前包的兼容升级，不使用蜂窝网络。切换需手动确认。"
    }

    @MainActor private static var busy = false
    @MainActor @objc(chooseFrom:hostABI:completion:)
    static func choose(from owner: UIViewController, hostABI: UInt32, completion: @escaping (String, String) -> Void) {
        show(owner, hostABI, false, completion)
    }
    @MainActor @objc(installedFrom:hostABI:completion:)
    static func installed(from owner: UIViewController, hostABI: UInt32, completion: @escaping (String, String) -> Void) {
        show(owner, hostABI, true, completion)
    }

    @MainActor private static func show(_ owner: UIViewController, _ hostABI: UInt32, _ local: Bool,
                                         _ completion: @escaping (String, String) -> Void) {
        guard !busy else { return }
        busy = true
        func alert(_ title: String, _ message: String) -> UIAlertController {
            UIAlertController(title: title, message: message, preferredStyle: .alert)
        }
        func present(_ box: UIAlertController) {
            if owner.viewIfLoaded?.window != nil { owner.present(box, animated: true) }
        }
        prefetch?.cancel()
        Task {
            await prefetch?.value
            let installed = await Task.detached(priority: .utility) { localReleases(hostABI: hostABI) }.value
            let hashes = Set(installed.map(\.sha256))
            var index: Data?
            var items = installed
            var note = "可离线选回已安装的版本。切换不会迁移或覆盖存档。"
            if !local {
                do {
                    let (data, list) = try await remoteCatalog()
                    index = data
                    items = list.releases.sorted { $0.compatible(with: hostABI) && !$1.compatible(with: hostABI) }
                    let game = (hostABI >> 30) == 0 ? "26.4.1" : "26.3"
                    note = "目录 #\(list.revision) · \(game)。新包使用独立实例。增量失败会自动下载完整包。"
                } catch {
                    note = "官网目录不可用或校验失败，当前仅显示本地版本。"
                }
            }
            busy = false
            guard owner.viewIfLoaded?.window != nil, owner.presentedViewController == nil else { return }
            let extensions = items.compactMap { item -> String? in
                guard item.compatible(with: hostABI), let apis = item.apis else { return nil }
                return item.version + " · " + apis.map { "\($0.name) v\($0.major).\($0.minor)" }.joined(separator: "、")
            }
            if !extensions.isEmpty { note += "\n" + extensions.prefix(3).joined(separator: "\n") }
            let box = alert(index == nil ? "本地版本包" : "官网版本包", note + (items.isEmpty ? "\n暂无可用版本。" : ""))
            let signedIndex = index
            for release in items {
                let cached = hashes.contains(release.sha256)
                let patch = release.delta.flatMap { hashes.contains($0.base) ? $0 : nil }
                let size = ByteCountFormatter.string(fromByteCount: Int64(patch?.size ?? release.size), countStyle: .file)
                let state = cached ? "本地" : (patch != nil ? "增量 " : "完整 ") + size
                let kind = release.incompatibility(hostABI) ?? state
                let title = "\(release.version) · v\(release.runtimeABI) · \(kind) · \(release.sha256.prefix(8))"
                let conflicts = release.incompatiblePredecessors(installed)
                let start: @MainActor () -> Void = {
                    guard !busy else { return }
                    busy = true
                    Task { @MainActor in
                        defer { busy = false }
                        let progress = alert("正在核验版本包", "请稍候，原实例将保留。")
                        let work = Task.detached(priority: .userInitiated) {
                            if let data = signedIndex {
                                try await install(release, index: data, hostABI: hostABI)
                            } else if let path = verifiedPath(release.sha256, hostABI: hostABI) {
                                try checkContract(release, path: path, hostABI: hostABI)
                            } else {
                                throw Failure.invalid
                            }
                        }
                        progress.addAction(UIAlertAction(title: "取消", style: .cancel) { _ in work.cancel() })
                        owner.present(progress, animated: false)
                        let outcome = await work.result
                        if work.isCancelled { return }
                        let finish = {
                            guard owner.viewIfLoaded?.window != nil else { return }
                            switch outcome {
                            case .success: completion(release.version, release.sha256)
                            case .failure(let error):
                                let message = alert("未切换版本", error.localizedDescription + "\n原实例已保留。")
                                message.addAction(UIAlertAction(title: "好", style: .cancel))
                                present(message)
                            }
                        }
                        if progress.presentingViewController != nil { progress.dismiss(animated: true, completion: finish) }
                        else { finish() }
                    }
                }
                let action = UIAlertAction(title: conflicts.isEmpty ? title : "兼容性提醒 · " + title,
                                           style: .default) { [weak box] _ in
                    guard !conflicts.isEmpty else { start(); return }
                    let names = conflicts.joined(separator: "、")
                    let warning = alert("旧模组可能无法运行",
                        "与已安装的 " + names + " 相比，此包的协议或模组 API 不兼容。建议保留原实例，使用独立实例测试。")
                    warning.addAction(UIAlertAction(title: "取消", style: .cancel))
                    warning.addAction(UIAlertAction(title: "继续选择", style: .default) { _ in start() })
                    if let box = box, box.presentingViewController != nil {
                        box.dismiss(animated: true) { present(warning) }
                    } else {
                        present(warning)
                    }
                }
                action.isEnabled = release.compatible(with: hostABI)
                box.addAction(action)
            }
            box.addAction(UIAlertAction(title: "取消", style: .cancel))
            present(box)
        }
    }
}
