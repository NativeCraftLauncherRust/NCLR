import CryptoKit
import Foundation
import SwiftUI
import UIKit

private enum NCLRResourceKind: Int, CaseIterable, Codable, Hashable, Identifiable {
    case mods
    case shaders
    case resourcePacks

    var id: Int { rawValue }
    var title: String {
        switch self {
        case .mods: "模组"
        case .shaders: "光影"
        case .resourcePacks: "资源包"
        }
    }
    var source: NCLRResourceSource { self == .mods ? .community : .modrinth }
    var modrinthProjectType: String? {
        switch self {
        case .mods: nil
        case .shaders: "shader"
        case .resourcePacks: "resourcepack"
        }
    }
    var installDirectory: String? {
        switch self {
        case .mods: nil
        case .shaders: "shaderpacks"
        case .resourcePacks: "resourcepacks"
        }
    }
}

private enum NCLRResourceSource: String, Codable, Hashable {
    case community
    case modrinth
}

private struct NCLRResourceFilter: Identifiable, Hashable {
    let id: String
    let name: String
}

private struct NCLRResource: Identifiable, Hashable {
    let id: String
    let slug: String
    let kind: NCLRResourceKind
    let name: String
    let summary: String
    let author: String?
    let iconURL: URL?
    let projectURL: URL?
    let categoryName: String?
    let downloads: Int64?
    let updatedAt: String?
    let gameVersions: [String]
    var favorites: Int64?
    var likes: Int?
    var isHorizonOfficial: Bool?
    var platforms: [String] = []
    var publisher: NCLRCommunityMember?
}

private struct NCLRResourceVersion: Identifiable, Hashable {
    let id: String
    let name: String
    let version: String
    let changelog: String?
    let publishedAt: String?
    let gameVersions: [String]
    let nclrVersions: [String]
    let loaders: [String]
    let platformNames: [String]
    let apiVersion: String?
    let fileName: String
    let fileSize: Int64
    let sha256: String?
    let sha512: String?
    let sha1: String?
    let downloadURL: URL?
    let dependencies: [String]
    let available: Bool
    let compatibilityKnown: Bool
}

private struct NCLRResourceDetails {
    let resource: NCLRResource
    let description: String
    let license: String?
    let gallery: [URL]
    let versions: [NCLRResourceVersion]
    let dependencies: [String]
    let sourceName: String
    var maintainers: [NCLRCommunityMember] = []
    var credits: [String] = []
}

private struct NCLRResourcePage {
    let items: [NCLRResource]
    let hasMore: Bool
    let filters: [NCLRResourceFilter]
    let gameVersions: [String]
}

private enum NCLRResourceSort: String, CaseIterable, Codable, Identifiable {
    case downloads
    case popular
    case updated
    case newest
    case relevance
    case favorites
    case trending

    var id: String { rawValue }
    var title: String {
        switch self {
        case .downloads: "下载量"
        case .popular: "热门"
        case .updated: "最近更新"
        case .newest: "最新发布"
        case .relevance: "相关度"
        case .favorites: "收藏最多"
        case .trending: "热门趋势"
        }
    }
}

private enum NCLRAPIError: LocalizedError {
    case invalidURL
    case invalidResponse
    case http(Int, String?)
    case missingFileHash
    case invalidProjectType

    var errorDescription: String? {
        switch self {
        case .invalidURL: "资源来源返回了无效地址。"
        case .invalidResponse: "资源来源返回了无法读取的数据。"
        case let .http(code, message): message ?? "网络请求失败（HTTP \(code)）。"
        case .missingFileHash: "来源没有提供可用的文件校验值。"
        case .invalidProjectType: "Modrinth 返回的项目类型与当前分类不符。"
        }
    }
}

private enum NCLRHTTPClient {
    static let session: URLSession = {
        let configuration = URLSessionConfiguration.default
        configuration.urlCache = NCLRLauncherCache.shared.responseCache
        configuration.requestCachePolicy = .useProtocolCachePolicy
        configuration.timeoutIntervalForRequest = 20
        configuration.timeoutIntervalForResource = 90
        configuration.httpMaximumConnectionsPerHost = 4
        return URLSession(configuration: configuration)
    }()

    static func get(_ url: URL, source: NCLRResourceSource) async throws -> Any {
        var request = URLRequest(url: url, cachePolicy: .useProtocolCachePolicy,
                                 timeoutInterval: 20)
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        request.setValue(userAgent, forHTTPHeaderField: "User-Agent")
        return try await requestJSON(request, source: source, retry429: true)
    }

    static func postJSON(_ url: URL, body: [String: Any]) async throws -> Any {
        var request = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData,
                                 timeoutInterval: 20)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.setValue(userAgent, forHTTPHeaderField: "User-Agent")
        request.httpBody = try JSONSerialization.data(withJSONObject: body)
        return try await requestJSON(request, source: .community, retry429: true)
    }

    static let userAgent: String = {
        let version = Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "1.0"
        return "NCLR/\(version) (https://nclauncher.top; iOS native)"
    }()

    private static func requestJSON(_ request: URLRequest,
                                    source: NCLRResourceSource,
                                    retry429: Bool) async throws -> Any {
        let (data, response) = try await session.data(for: request)
        guard let response = response as? HTTPURLResponse else {
            throw NCLRAPIError.invalidResponse
        }
        if response.statusCode == 429, retry429 {
            let retry = (response.value(forHTTPHeaderField: "Retry-After") as NSString?)?.doubleValue ?? 2
            try await Task.sleep(nanoseconds: UInt64(min(max(retry, 1), 30) * 1_000_000_000))
            return try await requestJSON(request, source: source, retry429: false)
        }
        guard (200..<300).contains(response.statusCode) else {
            let body = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
            let message = ((body?["error"] as? [String: Any])?["message"] as? String)
                ?? (body?["message"] as? String)
            throw NCLRAPIError.http(response.statusCode, message)
        }
        guard let json = try? JSONSerialization.jsonObject(with: data,
                                                            options: [.fragmentsAllowed]) else {
            throw NCLRAPIError.invalidResponse
        }
        _ = source
        return json
    }
}

private enum NCLRResourceParsing {
    static func string(_ value: Any?) -> String? {
        guard let value = value as? String, !value.isEmpty else { return nil }
        return value
    }

    static func strings(_ value: Any?) -> [String] {
        (value as? [Any] ?? []).compactMap { $0 as? String }
    }

    static func object(_ value: Any?) -> [String: Any]? { value as? [String: Any] }
    static func objects(_ value: Any?) -> [[String: Any]] { value as? [[String: Any]] ?? [] }

    static func url(_ value: Any?, relativeTo base: URL? = nil) -> URL? {
        guard let text = string(value), let candidate = URL(string: text, relativeTo: base)?.absoluteURL,
              candidate.scheme?.lowercased() == "https", candidate.host != nil else { return nil }
        return candidate
    }

    static func communityMediaURL(_ value: Any?) -> URL? {
        guard let hash = string(value)?.lowercased(), hash.count == 64,
              hash.allSatisfy(\.isHexDigit) else { return nil }
        return URL(string: "https://nclauncher.top/media/\(hash).webp")
    }

    static func pathSegment(_ value: String) -> String? {
        var allowed = CharacterSet.alphanumerics
        allowed.insert(charactersIn: "-_")
        return value.addingPercentEncoding(withAllowedCharacters: allowed)
    }

    static func communityURL(_ path: String) -> URL? {
        URL(string: "https://nclauncher.top/api/v1/\(path)")
    }

    static func communityResource(_ raw: [String: Any], kind: NCLRResourceKind) -> NCLRResource? {
        guard let id = string(raw["id"]), let slug = string(raw["slug"]),
              let name = string(raw["name"]) else { return nil }
        let category = string(raw["category"])
        return NCLRResource(
            id: id, slug: slug, kind: kind, name: name,
            summary: string(raw["summary"]) ?? "",
            author: string(raw["titleAuthor"]) ?? string(raw["username"])
                ?? strings(raw["authors"]).first,
            iconURL: communityMediaURL(raw["icon"]),
            projectURL: url(raw["sourceUrl"]),
            categoryName: category,
            downloads: (raw["transfers"] as? NSNumber)?.int64Value,
            updatedAt: string(raw["updatedAt"]),
            gameVersions: [],
            favorites: (raw["favorites"] as? NSNumber)?.int64Value,
            likes: raw["likes"] as? Int,
            isHorizonOfficial: raw["official"] as? Bool,
            platforms: strings(raw["platforms"]), publisher: NCLRCommunityMember(raw)
        )
    }

    static func communityVersion(_ raw: [String: Any], kind: NCLRResourceKind) -> NCLRResourceVersion? {
        guard let version = string(raw["version"]), let file = object(raw["file"]),
              let fileName = string(file["name"]) else { return nil }
        let game = strings(raw["gameVersions"])
        let nclr = strings(raw["nclrVersions"])
        let platforms = strings(raw["platforms"])
        let fileURL: URL? = {
            guard let rawURL = string(file["url"]) else { return nil }
            if rawURL.hasPrefix("/") { return URL(string: rawURL, relativeTo: URL(string: "https://nclauncher.top"))?.absoluteURL }
            return url(rawURL)
        }()
        let sha256 = string(file["sha256"])
        let hashValid = sha256.map { $0.count == 64 && $0.allSatisfy(\.isHexDigit) } ?? false
        let fileSize = (file["size"] as? NSNumber)?.int64Value ?? 0
        let supportsDevice = platforms.isEmpty || platforms.contains("ios")
            || (UIDevice.current.userInterfaceIdiom == .pad && platforms.contains("ipados"))
        let available = (string(raw["status"]) ?? "published") == "published"
            && supportsDevice && string(raw["side"]) != "server"
            && fileURL != nil && hashValid && fileSize > 0
        let compatibilityKnown = !game.isEmpty && !nclr.isEmpty && !platforms.isEmpty
        let dependencies = objects(raw["dependencies"]).compactMap {
            string($0["projectId"]) ?? string($0["id"])
        }
        return NCLRResourceVersion(
            id: string(raw["id"]) ?? version,
            name: string(raw["name"]) ?? version,
            version: version,
            changelog: string(raw["changelog"]),
            publishedAt: string(raw["publishedAt"]),
            gameVersions: game, nclrVersions: nclr, loaders: [], platformNames: platforms,
            apiVersion: string(raw["api"]), fileName: fileName,
            fileSize: fileSize,
            sha256: hashValid ? sha256 : nil, sha512: nil, sha1: nil,
            downloadURL: fileURL, dependencies: dependencies,
            available: available, compatibilityKnown: compatibilityKnown
        )
    }

    static func modrinthResource(_ raw: [String: Any], kind: NCLRResourceKind) -> NCLRResource? {
        guard let id = string(raw["project_id"]) ?? string(raw["id"]),
              let slug = string(raw["slug"]),
              let name = string(raw["title"]) ?? string(raw["name"]) else { return nil }
        let updated = string(raw["date_modified"])
        return NCLRResource(
            id: id, slug: slug, kind: kind, name: name,
            summary: string(raw["description"]) ?? "",
            author: string(raw["author"]),
            iconURL: url(raw["icon_url"]),
            projectURL: URL(string: "https://modrinth.com/\(kind.modrinthProjectType ?? "project")/\(slug)"),
            categoryName: strings(raw["categories"]).first,
            downloads: (raw["downloads"] as? NSNumber)?.int64Value,
            updatedAt: updated, gameVersions: []
        )
    }

    static func modrinthVersion(_ raw: [String: Any]) -> NCLRResourceVersion? {
        guard let id = string(raw["id"]),
              let version = string(raw["version_number"]),
              let file = objects(raw["files"]).first(where: { ($0["primary"] as? Bool) == true })
                ?? objects(raw["files"]).first,
              let fileName = string(file["filename"]),
              let fileURL = url(file["url"]),
              let hashes = object(file["hashes"]) else { return nil }
        let sha512 = string(hashes["sha512"])?.lowercased()
        let sha1 = string(hashes["sha1"])?.lowercased()
        let hasHash = (sha512?.count == 128 && sha512!.allSatisfy(\.isHexDigit))
            || (sha1?.count == 40 && sha1!.allSatisfy(\.isHexDigit))
        let game = strings(raw["game_versions"])
        let dependencies = objects(raw["dependencies"]).compactMap {
            string($0["project_id"]) ?? string($0["version_id"])
        }
        return NCLRResourceVersion(
            id: id, name: string(raw["name"]) ?? version, version: version,
            changelog: string(raw["changelog"]),
            publishedAt: string(raw["date_published"]),
            gameVersions: game, nclrVersions: [], loaders: strings(raw["loaders"]),
            platformNames: [], apiVersion: nil,
            fileName: fileName, fileSize: (file["size"] as? NSNumber)?.int64Value ?? 0,
            sha256: nil, sha512: hasHash && sha512?.count == 128 ? sha512 : nil,
            sha1: hasHash && sha1?.count == 40 ? sha1 : nil,
            downloadURL: fileURL, dependencies: dependencies,
            available: hasHash && ((file["size"] as? NSNumber)?.int64Value ?? 0) > 0,
            compatibilityKnown: !game.isEmpty
        )
    }
}

// The community translates its own public projects. Only send an ID and revision,
// never the search query, author bio or arbitrary text from another source.
private enum NCLRModTranslation {
    enum Field: String { case summary, description }
    static let preference = "NCLRDownloadCenterAutoTranslate"
    static let defaultEnabled = true
    static let cache: NSCache<NSURL, NSDictionary> = {
        let cache = NSCache<NSURL, NSDictionary>()
        cache.countLimit = 128
        cache.totalCostLimit = 2 * 1024 * 1024
        return cache
    }()

    static func endpoint(_ project: NCLRResource, field: Field) -> URL? {
        guard project.kind == .mods, UUID(uuidString: project.id) != nil,
              let url = NCLRResourceParsing.communityURL("translations/\(project.id)/zh/\(field.rawValue)"),
              var components = URLComponents(url: url, resolvingAgainstBaseURL: false) else { return nil }
        if let revision = project.updatedAt {
            components.queryItems = [URLQueryItem(name: "v", value: revision)]
        }
        return components.url
    }

    static func needsTranslation(_ text: String, field: Field) -> Bool {
        let range = NSRange(text.startIndex..., in: text)
        // The server evaluates Markdown prose nodes individually.
        if field == .description { return words.firstMatch(in: text, range: range) != nil }
        let summary = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard summary.range(of: "^https?://", options: [.regularExpression, .caseInsensitive]) == nil else { return false }
        return words.numberOfMatches(in: text, range: range) * 2 > han.numberOfMatches(in: text, range: range)
    }

    private static let words = try! NSRegularExpression(pattern: "[A-Za-z]{2,}")
    private static let han = try! NSRegularExpression(pattern: #"\p{Han}"#)

    static func entries(for url: URL) async throws -> [String: String] {
        if let cached = cache.object(forKey: url as NSURL) as? [String: String] { return cached }
        // Skip rows that disappear during a fast scroll or a search update.
        try await Task.sleep(nanoseconds: 160_000_000)
        try Task.checkCancellation()
        let raw = try await NCLRHTTPClient.get(url, source: .community)
        try Task.checkCancellation()
        guard let pairs = NCLRResourceParsing.object(raw)?["entries"] as? [[String]] else {
            throw NCLRAPIError.invalidResponse
        }
        var values: [String: String] = [:]
        var cost = 0
        for pair in pairs where pair.count == 2 {
            let original = pair[0], translated = pair[1]
            guard !original.isEmpty, !translated.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
                  original != translated else { continue }
            values[original] = translated
            cost += original.utf8.count + translated.utf8.count
        }
        // An upstream failure can be returned as the original text. Allow retries.
        if !values.isEmpty, values.count == pairs.count, url.query != nil {
            cache.setObject(values as NSDictionary, forKey: url as NSURL, cost: cost)
        }
        return values
    }
}

// The website displays titleAuthor, but /mods/user/... is always keyed by username.
// Free-form credits in authors are not community accounts.
private struct NCLRCommunityMember: Identifiable, Hashable {
    let username: String
    let name: String
    let avatar: URL?
    var id: String { username }

    init?(_ raw: [String: Any]) {
        guard let username = NCLRResourceParsing.string(raw["username"]),
              (3...32).contains(username.count), username.first?.isLetter == true || username.first?.isNumber == true,
              username.allSatisfy({ $0.isASCII && ($0.isLetter || $0.isNumber || "-_".contains($0)) }) else { return nil }
        self.username = username
        name = NCLRResourceParsing.string(raw["titleAuthor"])
            ?? NCLRResourceParsing.string(raw["displayName"]) ?? username
        avatar = (raw["private"] as? NSNumber)?.boolValue == true ? nil
            : NCLRResourceParsing.communityMediaURL(raw["avatar"])
    }

    var website: URL? {
        guard let segment = NCLRResourceParsing.pathSegment(username) else { return nil }
        return URL(string: "https://nclauncher.top/mods/user/\(segment)")
    }
}

private struct NCLRPublicCollection: Identifiable, Hashable {
    let id: String
    let name: String
    let summary: String?
    let cover: URL?

    init?(_ raw: [String: Any]) {
        guard let id = NCLRResourceParsing.string(raw["id"]), UUID(uuidString: id) != nil,
              let name = NCLRResourceParsing.string(raw["name"]),
              (raw["public"] as? NSNumber)?.boolValue != false else { return nil }
        self.id = id
        self.name = name
        summary = NCLRResourceParsing.string(raw["description"])
        cover = NCLRResourceParsing.communityMediaURL(raw["cover"])
    }
}

private struct NCLRProfileActivity: Identifiable {
    let id: String
    let kind: String
    let date: String
    let body: String?
    let author: NCLRCommunityMember?
    let project: NCLRResource?
    let version: String?
    let likes: Int

    var title: String {
        switch kind {
        case "release": "发布了新模组"
        case "version": "更新了版本"
        case "development": "创作动态"
        case "announcement": "作者公告"
        case "admin": "管理员公告"
        default: "分享"
        }
    }

    // Each release is a separate post, even when bulk publication shares a timestamp.
    init?(_ raw: CommunityJSON) {
        guard let id = NCLRResourceParsing.string(raw["id"]), CommunityUser.validID(id),
              let kind = NCLRResourceParsing.string(raw["kind"]),
              let date = NCLRResourceParsing.string(raw["createdAt"]) else { return nil }
        self.id = id
        self.kind = kind
        self.date = date
        body = NCLRResourceParsing.string(raw["body"])
        author = NCLRCommunityMember(raw)
        version = NCLRResourceParsing.string(raw["version"])
        likes = raw["likes"] as? Int ?? 0
        if let slug = NCLRResourceParsing.string(raw["slug"]), CommunityUser.validID(slug) {
            let key = NCLRResourceParsing.string(raw["projectId"]) ?? slug
            project = NCLRResource(id: key, slug: slug, kind: .mods,
                name: NCLRResourceParsing.string(raw["projectName"]) ?? slug, summary: "",
                author: nil, iconURL: nil, projectURL: nil, categoryName: nil,
                downloads: nil, updatedAt: nil, gameVersions: [])
        } else { project = nil }
    }
}

private struct NCLRCommunityProfile {
    let member: NCLRCommunityMember
    let isPrivate: Bool
    let developer: Bool
    let background: URL?
    let bio: String?
    let joined: String?
    let followers: Int
    let following: Int
    let projects: [NCLRResource]
    let collections: [NCLRPublicCollection]
    let activity: [NCLRProfileActivity]

    init(_ raw: [String: Any], username: String) throws {
        guard let account = NCLRCommunityMember(raw), account.username == username,
              let privacy = raw["private"] as? NSNumber else { throw NCLRAPIError.invalidResponse }
        isPrivate = privacy.boolValue
        // Discard hidden fields even if an older server includes them.
        let visible = isPrivate ? [:] : raw
        member = account
        developer = (visible["developer"] as? NSNumber)?.boolValue == true
        background = NCLRResourceParsing.communityMediaURL(visible["background"])
        bio = NCLRResourceParsing.string(visible["bio"])
        joined = NCLRResourceParsing.string(visible["createdAt"])
        followers = visible["followers"] as? Int ?? 0
        following = visible["following"] as? Int ?? 0
        projects = NCLRResourceParsing.objects(visible["projects"]).compactMap {
            NCLRResourceParsing.communityResource($0, kind: .mods)
        }
        collections = NCLRResourceParsing.objects(visible["collections"]).compactMap(NCLRPublicCollection.init)
        activity = NCLRResourceParsing.objects(visible["activity"]).compactMap(NCLRProfileActivity.init)
    }

}

private enum NCLRCommunityDirectory: Hashable {
    case followers(String), following(String), collection(NCLRPublicCollection)

    var title: String {
        switch self {
        case .followers: "粉丝"
        case .following: "关注"
        case let .collection(value): value.name
        }
    }

    struct Page {
        let members: [NCLRCommunityMember]
        let projects: [NCLRResource]
        let hasMore: Bool
    }

    func load(page: Int) async throws -> Page {
        let path: String
        switch self {
        case let .followers(username): path = "users/\(username)/followers"
        case let .following(username): path = "users/\(username)/following"
        case let .collection(value): path = "collections/\(value.id)"
        }
        guard let url = NCLRResourceParsing.communityURL("\(path)?page=\(page)&limit=24") else {
            throw NCLRAPIError.invalidURL
        }
        let raw = try await NCLRHTTPClient.get(url, source: .community)
        guard let body = NCLRResourceParsing.object(raw), body["page"] as? Int == page,
              let items = body["items"] as? [[String: Any]], let more = body["hasMore"] as? Bool else {
            throw NCLRAPIError.invalidResponse
        }
        if case .collection = self {
            guard body["public"] as? Bool == true else { throw NCLRAPIError.invalidResponse }
            return Page(members: [], projects: items.compactMap {
                NCLRResourceParsing.communityResource($0, kind: .mods)
            }, hasMore: more)
        }
        return Page(members: items.compactMap(NCLRCommunityMember.init), projects: [], hasMore: more)
    }
}

private enum NCLRDownloadRoute: Hashable {
    case resource(NCLRResource)
    case profile(NCLRCommunityMember)
    case feed
    case directory(NCLRCommunityDirectory)
    case feedback(CommunityFeedback, String, UUID)
}

@MainActor
private protocol NCLRResourceProvider {
    func search(kind: NCLRResourceKind, criteria: NCLRCategoryPreferences, page: Int) async throws -> NCLRResourcePage
    func details(for resource: NCLRResource, gameVersion: String?) async throws -> NCLRResourceDetails
}

@MainActor
private final class NCLRCommunityProvider: NCLRResourceProvider {
    private static var cachedFilters: [NCLRResourceFilter] = []
    private static var filtersUpdatedAt = Date.distantPast
    func search(kind: NCLRResourceKind, criteria: NCLRCategoryPreferences, page: Int) async throws -> NCLRResourcePage {
        let url = try criteria.communityURL(page: page)
        async let categories = Self.categoryFilters()
        let raw = try await NCLRHTTPClient.get(url, source: .community)
        guard let body = raw as? [String: Any], let values = body["items"] as? [[String: Any]],
              let hasMore = body["hasMore"] as? Bool, body["page"] as? Int == page else {
            throw NCLRAPIError.invalidResponse
        }
        // A failed category lookup must not hide a valid page of projects.
        let filters = (try? await categories) ?? Self.cachedFilters
        return NCLRResourcePage(
            items: values.compactMap { NCLRResourceParsing.communityResource($0, kind: .mods) },
            hasMore: hasMore, filters: filters, gameVersions: []
        )
    }

    private static func categoryFilters() async throws -> [NCLRResourceFilter] {
        if Date().timeIntervalSince(filtersUpdatedAt) < 6 * 60 * 60, !cachedFilters.isEmpty {
            return cachedFilters
        }
        let raw = try await NCLRHTTPClient.get(NCLRResourceParsing.communityURL("categories")!, source: .community)
        let values = NCLRResourceParsing.objects(NCLRResourceParsing.object(raw)?["items"])
        cachedFilters = values.compactMap { item -> NCLRResourceFilter? in
            guard let id = NCLRResourceParsing.string(item["id"]) else { return nil }
            return NCLRResourceFilter(id: id,
                name: NCLRResourceParsing.string(item["nameZh"]) ?? NCLRResourceParsing.string(item["name"]) ?? id)
        }
        filtersUpdatedAt = Date()
        return cachedFilters
    }

    func details(for resource: NCLRResource, gameVersion _: String?) async throws -> NCLRResourceDetails {
        guard let slug = NCLRResourceParsing.pathSegment(resource.slug) else { throw NCLRAPIError.invalidURL }
        async let projectResponse = NCLRHTTPClient.get(NCLRResourceParsing.communityURL("projects/\(slug)")!, source: .community)
        async let versionsResponse = versions(for: slug)
        let (rawProject, versions) = try await (projectResponse, versionsResponse)
        guard let projectBody = rawProject as? [String: Any],
              let project = NCLRResourceParsing.object(projectBody["project"]) else { throw NCLRAPIError.invalidResponse }
        let screenshots = (project["screenshots"] as? [Any] ?? []).compactMap { value -> URL? in
            NCLRResourceParsing.url(value) ?? NCLRResourceParsing.communityMediaURL(value)
        }
        let detailsResource = NCLRResource(
            // Deep links can use a slug. Translations require the canonical project ID.
            id: NCLRResourceParsing.string(project["id"]) ?? resource.id, slug: resource.slug, kind: .mods,
            name: NCLRResourceParsing.string(project["name"]) ?? resource.name,
            summary: NCLRResourceParsing.string(project["summary"]) ?? resource.summary,
            author: NCLRResourceParsing.string(project["titleAuthor"]) ?? NCLRResourceParsing.string(project["username"])
                ?? NCLRResourceParsing.strings(project["authors"]).first ?? resource.author,
            iconURL: NCLRResourceParsing.communityMediaURL(project["icon"]),
            projectURL: NCLRResourceParsing.url(project["sourceUrl"])
                ?? URL(string: "https://nclauncher.top/mods/project/\(resource.slug)"),
            categoryName: NCLRResourceParsing.string(project["category"]) ?? resource.categoryName,
            downloads: (project["transfers"] as? NSNumber)?.int64Value ?? resource.downloads,
            updatedAt: NCLRResourceParsing.string(project["updatedAt"]) ?? resource.updatedAt,
            gameVersions: Array(Set(versions.flatMap(\.gameVersions))).sorted(),
            likes: project["likes"] as? Int,
            publisher: NCLRCommunityMember(project) ?? resource.publisher
        )
        let license = NCLRResourceParsing.string(project["license"])
        let dependencyAddress = NCLRResourceParsing.communityURL("projects/\(slug)/dependencies")
        var dependencies: [String] = []
        if let dependencyAddress,
           let dependencyBody = try? await NCLRHTTPClient.get(dependencyAddress, source: .community) as? [String: Any] {
            dependencies = NCLRResourceParsing.objects(dependencyBody["items"]).compactMap {
                NCLRResourceParsing.string($0["projectId"]) ?? NCLRResourceParsing.string($0["id"])
            }
        }
        return NCLRResourceDetails(resource: detailsResource,
            description: NCLRResourceParsing.string(project["description"]) ?? detailsResource.summary,
            license: license, gallery: screenshots, versions: versions,
            dependencies: dependencies, sourceName: "NCLR 模组社区",
            maintainers: NCLRResourceParsing.objects(projectBody["maintainers"])
                .compactMap(NCLRCommunityMember.init).filter { $0.username != detailsResource.publisher?.username },
            credits: NCLRResourceParsing.strings(project["authors"]).filter {
                !$0.isEmpty && $0 != detailsResource.author && $0 != detailsResource.publisher?.username
            })
    }

    private func versions(for slug: String) async throws -> [NCLRResourceVersion] {
        let endpoint = NCLRResourceParsing.communityURL("projects/\(slug)/versions")!
        var components = URLComponents(url: endpoint, resolvingAgainstBaseURL: false)!
        var versions: [NCLRResourceVersion] = []
        var page = 1
        while true {
            components.queryItems = [URLQueryItem(name: "page", value: String(page)),
                                     URLQueryItem(name: "limit", value: "50")]
            let raw = try await NCLRHTTPClient.get(components.url!, source: .community)
            guard let body = raw as? [String: Any] else { throw NCLRAPIError.invalidResponse }
            let items = NCLRResourceParsing.objects(body["items"])
            versions += items.compactMap { NCLRResourceParsing.communityVersion($0, kind: .mods) }
            if items.isEmpty || (body["hasMore"] as? Bool) != true { return versions }
            page += 1
        }
    }
}

@MainActor
private final class NCLRModrinthProvider: NCLRResourceProvider {
    private let api = URL(string: "https://api.modrinth.com/v2")!
    private static var cachedFilters: [String: [NCLRResourceFilter]] = [:]
    private static var cachedVersions: [String: [String]] = [:]
    private static var optionsUpdatedAt: [String: Date] = [:]

    func search(kind: NCLRResourceKind, criteria: NCLRCategoryPreferences, page: Int) async throws -> NCLRResourcePage {
        guard let type = kind.modrinthProjectType else { throw NCLRAPIError.invalidProjectType }
        let category = criteria.categoryID
        let gameVersion = criteria.gameVersion
        let query = criteria.searchText
        let sort = criteria.resolvedSort(for: kind)
        var facets = [[String]]([["project_type:\(type)"]])
        if let category { facets.append(["categories:\(category)"]) }
        if let gameVersion { facets.append(["versions:\(gameVersion)"]) }
        let facetsData = try JSONSerialization.data(withJSONObject: facets)
        let facetsString = String(data: facetsData, encoding: .utf8) ?? "[]"
        var components = URLComponents(url: api.appendingPathComponent("search"), resolvingAgainstBaseURL: false)!
        components.queryItems = [
            URLQueryItem(name: "query", value: query),
            URLQueryItem(name: "facets", value: facetsString),
            URLQueryItem(name: "index", value: modrinthSort(sort)),
            URLQueryItem(name: "limit", value: "20"),
            URLQueryItem(name: "offset", value: String((page - 1) * 20))
        ]
        guard let url = components.url else { throw NCLRAPIError.invalidURL }
        async let searchResponse = NCLRHTTPClient.get(url, source: .modrinth)
        let options = try await loadOptions(for: type)
        let rawSearch = try await searchResponse
        guard let body = rawSearch as? [String: Any] else { throw NCLRAPIError.invalidResponse }
        let hits = NCLRResourceParsing.objects(body["hits"])
            .compactMap { NCLRResourceParsing.modrinthResource($0, kind: kind) }
        let offset = (body["offset"] as? NSNumber)?.intValue ?? (page - 1) * 20
        let total = (body["total_hits"] as? NSNumber)?.intValue ?? hits.count
        return NCLRResourcePage(items: hits, hasMore: offset + hits.count < total,
                                filters: options.filters, gameVersions: options.gameVersions)
    }

    func details(for resource: NCLRResource, gameVersion: String?) async throws -> NCLRResourceDetails {
        guard let projectID = NCLRResourceParsing.pathSegment(resource.id),
              let projectSlug = NCLRResourceParsing.pathSegment(resource.slug) else {
            throw NCLRAPIError.invalidURL
        }
        async let projectResponse = NCLRHTTPClient.get(api.appendingPathComponent("project/\(projectID)"), source: .modrinth)
        async let versionsResponse = loadVersions(projectID: projectID, gameVersion: gameVersion)
        let (rawProject, rawVersions) = try await (projectResponse, versionsResponse)
        guard let project = rawProject as? [String: Any] else { throw NCLRAPIError.invalidResponse }
        let expectedType = resource.kind.modrinthProjectType
        guard NCLRResourceParsing.string(project["project_type"]) == expectedType else {
            throw NCLRAPIError.invalidProjectType
        }
        let gallery = NCLRResourceParsing.objects(project["gallery"]).compactMap {
            NCLRResourceParsing.url($0["url"])
        }
        let license = NCLRResourceParsing.object(project["license"])
        let owner = NCLRResourceParsing.string(project["team"])
            ?? resource.author
        let detailsResource = NCLRResource(
            id: resource.id, slug: NCLRResourceParsing.string(project["slug"]) ?? resource.slug,
            kind: resource.kind,
            name: NCLRResourceParsing.string(project["title"]) ?? resource.name,
            summary: NCLRResourceParsing.string(project["description"]) ?? resource.summary,
            author: owner, iconURL: NCLRResourceParsing.url(project["icon_url"]),
            projectURL: URL(string: "https://modrinth.com/\(expectedType ?? "project")/\(projectSlug)"),
            categoryName: NCLRResourceParsing.strings(project["categories"]).first,
            downloads: (project["downloads"] as? NSNumber)?.int64Value ?? resource.downloads,
            updatedAt: NCLRResourceParsing.string(project["updated"]),
            gameVersions: Array(Set(rawVersions.flatMap(\.gameVersions))).sorted()
        )
        let versions = rawVersions
        let dependencies = Array(Set(versions.flatMap(\.dependencies))).sorted()
        let body = NCLRResourceParsing.string(project["body"]) ?? detailsResource.summary
        let licenseName = NCLRResourceParsing.string(license?["name"])
            ?? NCLRResourceParsing.string(license?["id"])
        return NCLRResourceDetails(resource: detailsResource, description: body,
            license: licenseName, gallery: gallery, versions: versions,
            dependencies: dependencies, sourceName: "Modrinth")
    }

    private func loadVersions(projectID: String, gameVersion: String?) async throws -> [NCLRResourceVersion] {
        guard let projectSegment = NCLRResourceParsing.pathSegment(projectID) else {
            throw NCLRAPIError.invalidURL
        }
        var components = URLComponents(url: api.appendingPathComponent("project/\(projectSegment)/version"),
                                       resolvingAgainstBaseURL: false)!
        if let gameVersion {
            let encoded = try JSONSerialization.data(withJSONObject: [gameVersion])
            components.queryItems = [URLQueryItem(name: "game_versions", value: String(data: encoded, encoding: .utf8))]
        }
        guard let url = components.url else { throw NCLRAPIError.invalidURL }
        let raw = try await NCLRHTTPClient.get(url, source: .modrinth)
        return (raw as? [[String: Any]] ?? []).compactMap(NCLRResourceParsing.modrinthVersion)
    }

    private func loadOptions(for type: String) async throws -> (filters: [NCLRResourceFilter], gameVersions: [String]) {
        if let fetched = Self.optionsUpdatedAt[type], Date().timeIntervalSince(fetched) < 6 * 60 * 60,
           let filters = Self.cachedFilters[type], let versions = Self.cachedVersions[type] {
            return (filters, versions)
        }
        async let categoriesResponse = NCLRHTTPClient.get(api.appendingPathComponent("tag/category"), source: .modrinth)
        async let versionsResponse = NCLRHTTPClient.get(api.appendingPathComponent("tag/game_version"), source: .modrinth)
        let (rawCategories, rawVersions) = try await (categoriesResponse, versionsResponse)
        let filters = (rawCategories as? [[String: Any]] ?? []).compactMap { item -> NCLRResourceFilter? in
            let types = NCLRResourceParsing.strings(item["project_type"])
            let singleType = NCLRResourceParsing.string(item["project_type"])
            guard singleType == type || types.contains(type),
                  let id = NCLRResourceParsing.string(item["name"]) else { return nil }
            return NCLRResourceFilter(id: id, name: id)
        }.sorted { $0.name.localizedCaseInsensitiveCompare($1.name) == .orderedAscending }
        let versions = (rawVersions as? [[String: Any]] ?? [])
            .filter { (NCLRResourceParsing.string($0["version_type"]) ?? "release") == "release" }
            .compactMap { NCLRResourceParsing.string($0["version"]) }
        Self.cachedFilters[type] = filters
        Self.cachedVersions[type] = versions
        Self.optionsUpdatedAt[type] = Date()
        return (filters, versions)
    }

    private func modrinthSort(_ sort: NCLRResourceSort) -> String {
        switch sort {
        case .popular, .favorites: "follows"
        case .relevance, .trending: "relevance"
        case .downloads: "downloads"
        case .updated: "updated"
        case .newest: "newest"
        }
    }
}

private enum NCLRDownloadState: String, Codable, CaseIterable, Hashable {
    case queued
    case downloading
    case verifying
    case installing
    case completed
    case failed
    case cancelled

    var title: String {
        switch self {
        case .queued: "等待中"
        case .downloading: "下载中"
        case .verifying: "校验中"
        case .installing: "安装中"
        case .completed: "已完成"
        case .failed: "失败"
        case .cancelled: "已取消"
        }
    }
    var isTerminal: Bool { self == .completed || self == .failed || self == .cancelled }
}

private struct NCLRCommunitySelection: Codable, Hashable {
    let projectID: String
    let version: String
    let sha256: String
    let installedVersion: String?
}

private struct NCLRInstalledAssociation: Codable, Identifiable {
    var id: String { "\(scope ?? "shared"):\(source.rawValue):\(projectID)" }
    let source: NCLRResourceSource
    let projectID: String
    let projectSlug: String
    let kind: NCLRResourceKind
    let versionID: String
    let version: String
    let fileName: String
    let directoryName: String?
    let hashAlgorithm: String
    let hash: String
    let installedAt: Date
    var updateVersionID: String?
    var scope: String? = nil
    var displayName: String? = nil
    var author: String? = nil
    var artwork: URL? = nil
}

private enum NCLRInstalledCatalog {
    private static let lock = NSRecursiveLock()
    private static let path = applicationSupport
        .appendingPathComponent("nclr-download-center", isDirectory: true)
        .appendingPathComponent("installed.json")

    private static var applicationSupport: URL {
        FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? FileManager.default.temporaryDirectory
    }

    static func scope(source: NCLRResourceSource, gameHome: String, resourceHome: String?) -> String {
        let home = source == .community ? gameHome : (resourceHome ?? gameHome)
        if let identifier = try? String(contentsOfFile: home + "/.nclr-instance-id", encoding: .utf8),
           UUID(uuidString: identifier) != nil { return identifier }
        return home == FileManager.default.urls(for: .documentDirectory, in: .userDomainMask).first?.path
            ? "shared" : "missing"
    }

    static func all() -> [NCLRInstalledAssociation] {
        lock.lock(); defer { lock.unlock() }
        guard let data = try? Data(contentsOf: path),
              let values = try? JSONDecoder().decode([NCLRInstalledAssociation].self, from: data) else { return [] }
        return values
    }

    static func get(source: NCLRResourceSource, projectID: String, scope: String) -> NCLRInstalledAssociation? {
        all().first { $0.source == source && $0.projectID == projectID && ($0.scope ?? "shared") == scope }
    }

    static func fileURL(for association: NCLRInstalledAssociation, gameHome: String,
                        resourceHome: String? = nil) -> URL? {
        guard (association.scope ?? "shared") == scope(source: association.source, gameHome: gameHome,
                                                       resourceHome: resourceHome) else { return nil }
        let home = URL(fileURLWithPath: gameHome, isDirectory: true)
        let directory: URL
        if association.source == .community {
            directory = home.appendingPathComponent("horizon-mods", isDirectory: true)
        } else if let name = association.directoryName, ["shaderpacks", "resourcepacks"].contains(name) {
            let resourceRoot = URL(fileURLWithPath: resourceHome ?? gameHome, isDirectory: true)
            directory = resourceRoot.appendingPathComponent(name, isDirectory: true)
        } else {
            return nil
        }
        guard !association.fileName.contains("/"), !association.fileName.contains("\\") else { return nil }
        return directory.appendingPathComponent(association.fileName)
    }

    static func fileExists(_ association: NCLRInstalledAssociation, gameHome: String,
                           resourceHome: String? = nil) -> Bool {
        guard let file = fileURL(for: association, gameHome: gameHome, resourceHome: resourceHome),
              let attributes = try? FileManager.default.attributesOfItem(atPath: file.path) else { return false }
        return attributes[.type] as? FileAttributeType == .typeRegular
    }

    static func put(_ association: NCLRInstalledAssociation) throws {
        lock.lock(); defer { lock.unlock() }
        var values = (try? Data(contentsOf: path))
            .flatMap { try? JSONDecoder().decode([NCLRInstalledAssociation].self, from: $0) } ?? []
        values.removeAll { $0.id == association.id }
        values.append(association)
        try FileManager.default.createDirectory(at: path.deletingLastPathComponent(),
                                                withIntermediateDirectories: true)
        let data = try JSONEncoder().encode(values)
        try data.write(to: path, options: .atomic)
    }

    static func remove(source: NCLRResourceSource, projectID: String, scope: String) throws {
        lock.lock(); defer { lock.unlock() }
        var values = (try? Data(contentsOf: path))
            .flatMap { try? JSONDecoder().decode([NCLRInstalledAssociation].self, from: $0) } ?? []
        values.removeAll { $0.source == source && $0.projectID == projectID && ($0.scope ?? "shared") == scope }
        try JSONEncoder().encode(values).write(to: path, options: .atomic)
    }
}

// An install record belongs to a particular instance. Ignore replaced files.
func localInstallInfo(_ url: URL, modified: Date) -> (name: String?, author: String?, version: String, icon: URL?)? {
    let home = url.deletingLastPathComponent().deletingLastPathComponent().path
    guard let match = NCLRInstalledCatalog.all().first(where: {
        $0.fileName == url.lastPathComponent && modified <= $0.installedAt &&
        NCLRInstalledCatalog.fileURL(for: $0, gameHome: home)?.standardizedFileURL == url.standardizedFileURL
    }) else { return nil }
    return (match.displayName, match.author, match.version, match.artwork)
}

private struct NCLRDownloadJob: Codable, Identifiable, Hashable {
    let id: String
    let source: NCLRResourceSource
    let kind: NCLRResourceKind
    let projectID: String
    let projectSlug: String
    let title: String
    let versionID: String
    let version: String
    let fileName: String
    let fileSize: Int64
    let hashAlgorithm: String
    let expectedHash: String
    let downloadURL: URL
    let stagePath: String
    let gameHome: String
    let resourceHome: String?
    let targetDirectory: String?
    let communitySelection: NCLRCommunitySelection?
    let communityInternalID: String?
    var state: NCLRDownloadState
    var bytesReceived: Int64
    var totalBytes: Int64
    var bytesPerSecond: Double
    var error: String?
    var resumeDataPath: String?
    var foregroundRetry: Bool? = nil
    var automaticRetries: Int? = nil
    var taskNumber: Int? = nil
    var retryStaged: Bool? = nil
    var installScope: String? = nil
    let createdAt: Date
    var author: String? = nil
    var artwork: URL? = nil

    var progress: Double? {
        guard totalBytes > 0 else { return nil }
        return min(1, max(0, Double(bytesReceived) / Double(totalBytes)))
    }
}

@MainActor
private final class NCLRDownloadTaskStore: ObservableObject {
    static let shared = NCLRDownloadTaskStore()
    @Published private(set) var jobs: [NCLRDownloadJob] = []

    private init() {
        jobs = NCLRBackgroundDownloader.shared.allJobs()
    }

    func replace(_ values: [NCLRDownloadJob]) {
        jobs = values.sorted { $0.createdAt > $1.createdAt }
    }

    func cancel(_ job: NCLRDownloadJob) { NCLRBackgroundDownloader.shared.cancel(job.id) }
    func retry(_ job: NCLRDownloadJob) { NCLRBackgroundDownloader.shared.retry(job.id) }
    func remove(_ job: NCLRDownloadJob) { NCLRBackgroundDownloader.shared.remove(job.id) }
}

private final class NCLRBackgroundDownloader: NSObject, URLSessionDownloadDelegate, @unchecked Sendable {
    static let shared = NCLRBackgroundDownloader()
    static let sessionIdentifier = "dev.zrxmaxlnx.nclr.resource-downloads"

    private let lock = NSRecursiveLock()
    private let resourceInstallLock = NSLock()
    private let fileManager = FileManager.default
    private var jobs: [String: NCLRDownloadJob] = [:]
    private var lastProgressSample: [String: (Date, Int64)] = [:]
    private var lastPersistedProgress: [String: Date] = [:]
    private var lastPublishedProgress: [String: Date] = [:]
    private var backgroundCompletionHandlers: [String: () -> Void] = [:]
    private let pendingInstalls = DispatchGroup()
    private let stateFile: URL
    private let stagingRoot: URL
    private let communityStagingRoot: URL
    private lazy var foregroundSession: URLSession = {
        let configuration = URLSessionConfiguration.ephemeral
        configuration.httpMaximumConnectionsPerHost = 3
        configuration.timeoutIntervalForRequest = 60
        return URLSession(configuration: configuration, delegate: self, delegateQueue: session.delegateQueue)
    }()
    private lazy var session: URLSession = {
        let configuration = URLSessionConfiguration.background(withIdentifier: Self.sessionIdentifier)
        configuration.sessionSendsLaunchEvents = true
        configuration.isDiscretionary = false
        configuration.waitsForConnectivity = true
        configuration.httpMaximumConnectionsPerHost = 3
        configuration.timeoutIntervalForRequest = 60
        configuration.timeoutIntervalForResource = 60 * 60 * 12
        let queue = OperationQueue()
        queue.name = "dev.zrxmaxlnx.nclr.resource-download-delegate"
        queue.maxConcurrentOperationCount = 1
        return URLSession(configuration: configuration, delegate: self, delegateQueue: queue)
    }()

    private override init() {
        let support = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? FileManager.default.temporaryDirectory
        let center = support.appendingPathComponent("nclr-download-center", isDirectory: true)
        stateFile = center.appendingPathComponent("tasks.json")
        stagingRoot = center.appendingPathComponent("staging", isDirectory: true)
        communityStagingRoot = support.appendingPathComponent("nclr-mod-community/staging", isDirectory: true)
        super.init()
        loadJobs()
        _ = session
        _ = foregroundSession
        session.getAllTasks { [weak self] tasks in
            guard let self else { return }
            let active = Set(tasks.compactMap(\.taskDescription))
            var queued: [String] = []
            var recovery: [String] = []
            self.lock.lock()
            for (id, var job) in self.jobs {
                switch job.state {
                case .queued:
                    queued.append(id)
                case .downloading where !active.contains(id):
                    if self.fileManager.fileExists(atPath: job.stagePath) {
                        job.state = .verifying
                        job.error = nil
                        self.jobs[id] = job
                        recovery.append(id)
                    } else {
                        job.state = .failed
                        job.error = "下载任务已中断，可重试继续下载。"
                        self.jobs[id] = job
                    }
                case .verifying, .installing:
                    recovery.append(id)
                default:
                    break
                }
            }
            self.persistLocked()
            self.lock.unlock()
            self.publish()
            for id in recovery { self.recover(id) }
            for id in queued { self.start(id) }
        }
    }

    func allJobs() -> [NCLRDownloadJob] {
        lock.lock(); defer { lock.unlock() }
        return Array(jobs.values)
    }

    func stagePath(id: String, source: NCLRResourceSource) -> URL {
        let root = source == .community ? communityStagingRoot : stagingRoot
        return root.appendingPathComponent("\(id).\(source == .community ? "hmod-download" : "zip-download")")
    }

    func enqueue(_ job: NCLRDownloadJob) {
        lock.lock()
        if jobs.values.contains(where: {
            $0.source == job.source && $0.projectID == job.projectID && $0.installScope == job.installScope
                && $0.versionID == job.versionID && !$0.state.isTerminal
        }) {
            lock.unlock()
            return
        }
        jobs[job.id] = job
        persistLocked()
        lock.unlock()
        publish()
        start(job.id)
    }

    func retry(_ id: String) {
        lock.lock()
        guard var job = jobs[id], job.state == .failed || job.state == .cancelled else {
            lock.unlock(); return
        }
        job.automaticRetries = 0
        if job.foregroundRetry == true {
            if let path = job.resumeDataPath { try? fileManager.removeItem(atPath: path) }
            job.resumeDataPath = nil
            job.foregroundRetry = nil
        }
        let staged = job.retryStaged == true && fileManager.fileExists(atPath: job.stagePath)
        job.state = staged ? .verifying : .queued
        job.error = nil
        job.bytesReceived = 0
        job.totalBytes = job.fileSize
        jobs[id] = job
        persistLocked()
        lock.unlock()
        publish()
        if staged { recover(id) } else { start(id) }
    }

    func cancel(_ id: String) {
        lock.lock()
        guard var job = jobs[id], job.state == .queued || job.state == .downloading else {
            lock.unlock(); return
        }
        let number = job.taskNumber
        let wasDownloading = job.state == .downloading
        job.state = .cancelled
        job.error = nil
        jobs[id] = job
        persistLocked()
        lock.unlock()
        guard wasDownloading else { publish(); return }
        let owner = job.foregroundRetry == true ? foregroundSession : session
        owner.getAllTasks { [weak self] tasks in
            guard let self,
                  let task = tasks.first(where: { $0.taskDescription == id && (number == nil || $0.taskIdentifier == number) }) as? URLSessionDownloadTask else {
                self?.publish(); return
            }
            task.cancel(byProducingResumeData: { [weak self] data in
                guard let self else { return }
                self.lock.lock()
                if let data, var current = self.jobs[id], current.state == .cancelled, current.taskNumber == number {
                    let resumeURL = self.resumeURL(id)
                    try? data.write(to: resumeURL, options: .atomic)
                    current.resumeDataPath = resumeURL.path
                    self.jobs[id] = current
                }
                self.persistLocked()
                self.lock.unlock()
                self.publish()
            })
        }
        publish()
    }

    func remove(_ id: String) {
        lock.lock()
        guard let job = jobs[id], job.state.isTerminal else { lock.unlock(); return }
        jobs.removeValue(forKey: id)
        persistLocked()
        lock.unlock()
        try? fileManager.removeItem(atPath: job.stagePath)
        if let resume = job.resumeDataPath { try? fileManager.removeItem(atPath: resume) }
        publish()
    }

    func handleBackgroundEvents(_ identifier: String, completion: @escaping () -> Void) {
        lock.lock(); backgroundCompletionHandlers[identifier] = completion; lock.unlock()
        _ = session
    }

    private func start(_ id: String, previous: Int? = nil) {
        lock.lock()
        guard var job = jobs[id], job.state == .queued, previous == nil || job.taskNumber == previous else {
            lock.unlock(); return
        }
        do {
            let directory = URL(fileURLWithPath: job.stagePath).deletingLastPathComponent()
            try fileManager.createDirectory(at: directory, withIntermediateDirectories: true)
        } catch {
            let ns = error as NSError
            job.state = .failed
            job.error = "无法创建下载目录（\(ns.domain) \(ns.code)）：\(ns.localizedDescription)"
            jobs[id] = job
            persistLocked()
            lock.unlock()
            publish()
            return
        }
        job.state = .downloading
        job.error = nil
        job.totalBytes = max(job.fileSize, job.totalBytes)
        jobs[id] = job
        let resumeData: Data? = {
            guard let path = job.resumeDataPath else { return nil }
            return try? Data(contentsOf: URL(fileURLWithPath: path))
        }()
        if resumeData == nil { job.resumeDataPath = nil }
        job.retryStaged = nil
        lastProgressSample[id] = nil

        var request = URLRequest(url: job.downloadURL, cachePolicy: .reloadIgnoringLocalCacheData,
                                 timeoutInterval: 60)
        request.setValue(NCLRHTTPClient.userAgent, forHTTPHeaderField: "User-Agent")
        let owner = job.foregroundRetry == true ? foregroundSession : session
        let task = resumeData.map { owner.downloadTask(withResumeData: $0) }
            ?? owner.downloadTask(with: request)
        task.taskDescription = id
        job.taskNumber = task.taskIdentifier
        jobs[id] = job
        persistLocked()
        lock.unlock()
        publish()
        task.resume()
    }

    private func loadJobs() {
        try? fileManager.createDirectory(at: stagingRoot, withIntermediateDirectories: true)
        try? fileManager.createDirectory(at: communityStagingRoot, withIntermediateDirectories: true)
        guard let data = try? Data(contentsOf: stateFile),
              let saved = try? JSONDecoder().decode([NCLRDownloadJob].self, from: data) else { return }
        jobs = Dictionary(saved.map { ($0.id, $0) }, uniquingKeysWith: { _, latest in latest })
    }

    private func persistLocked() {
        do {
            try fileManager.createDirectory(at: stateFile.deletingLastPathComponent(),
                                             withIntermediateDirectories: true)
            let data = try JSONEncoder().encode(Array(jobs.values))
            try data.write(to: stateFile, options: .atomic)
        } catch {
            NSLog("NCLR download task journal write failed: %@", error.localizedDescription)
        }
    }

    private func resumeURL(_ id: String) -> URL {
        stagingRoot.appendingPathComponent("\(id).resume")
    }

    private func publish() {
        let snapshot = allJobs()
        DispatchQueue.main.async {
            Task { @MainActor in NCLRDownloadTaskStore.shared.replace(snapshot) }
        }
    }

    private func mutate(_ id: String, _ update: (inout NCLRDownloadJob) -> Void) {
        lock.lock()
        if var job = jobs[id] {
            update(&job)
            jobs[id] = job
            persistLocked()
        }
        lock.unlock()
        publish()
    }

    func urlSession(_ session: URLSession, downloadTask: URLSessionDownloadTask,
                    didWriteData bytesWritten: Int64, totalBytesWritten: Int64,
                    totalBytesExpectedToWrite: Int64) {
        guard let id = downloadTask.taskDescription else { return }
        let now = Date()
        lock.lock()
        guard let active = jobs[id], active.state == .downloading,
              (active.foregroundRetry == true) == (session === foregroundSession),
              active.taskNumber == nil || active.taskNumber == downloadTask.taskIdentifier else {
            lock.unlock(); return
        }
        let previous = lastProgressSample[id]
        let elapsed = max(now.timeIntervalSince(previous?.0 ?? now), 0.01)
        let delta = max(0, totalBytesWritten - (previous?.1 ?? 0))
        let speed = Double(delta) / elapsed
        lastProgressSample[id] = (now, totalBytesWritten)
        let shouldPersist = now.timeIntervalSince(lastPersistedProgress[id] ?? .distantPast) >= 1.0
        let shouldPublish = now.timeIntervalSince(lastPublishedProgress[id] ?? .distantPast) >= 0.25
        if var job = jobs[id] {
            job.bytesReceived = totalBytesWritten
            job.totalBytes = totalBytesExpectedToWrite > 0 ? totalBytesExpectedToWrite : job.fileSize
            job.bytesPerSecond = speed
            jobs[id] = job
            if shouldPersist {
                lastPersistedProgress[id] = now
                persistLocked()
            }
        }
        lock.unlock()
        if shouldPublish {
            lock.lock(); lastPublishedProgress[id] = now; lock.unlock()
            publish()
        }
    }

    func urlSession(_ session: URLSession, task: URLSessionTask,
                    willPerformHTTPRedirection response: HTTPURLResponse,
                    newRequest request: URLRequest,
                    completionHandler: @escaping (URLRequest?) -> Void) {
        guard let id = task.taskDescription,
              let job = allJobs().first(where: { $0.id == id }),
              let source = task.currentRequest?.url,
              let target = request.url,
              target.scheme?.lowercased() == "https",
              target.user == nil, target.password == nil else {
            completionHandler(nil)
            return
        }
        if job.source == .community && target.host?.lowercased() != source.host?.lowercased() {
            completionHandler(nil)
            return
        }
        completionHandler(request)
    }

    func urlSession(_ session: URLSession, downloadTask: URLSessionDownloadTask,
                    didFinishDownloadingTo location: URL) {
        guard let id = downloadTask.taskDescription else { return }
        lock.lock()
        guard var job = jobs[id], job.state == .downloading,
              (job.foregroundRetry == true) == (session === foregroundSession),
              job.taskNumber == nil || job.taskNumber == downloadTask.taskIdentifier else { lock.unlock(); return }
        if job.source == .community, let response = downloadTask.response as? HTTPURLResponse {
            let code = response.statusCode
            let resumed = job.resumeDataPath != nil
            let size = (try? fileManager.attributesOfItem(atPath: location.path)[.size] as? NSNumber)?.int64Value
            if [408, 429, 500, 502, 503, 504].contains(code)
                || (resumed && (code == 416 || ((200..<300).contains(code) && size != job.fileSize))) {
                if let path = job.resumeDataPath { try? fileManager.removeItem(atPath: path) }
                job.resumeDataPath = nil
                let wait = Int(response.value(forHTTPHeaderField: "Retry-After") ?? "") ?? 0
                retryLocked(job, reason: "模组下载失败（HTTP \(code)），请稍后重试。", retryAfter: wait)
                return
            }
        }
        job.state = .verifying
        jobs[id] = job
        let stageURL = URL(fileURLWithPath: job.stagePath)
        lock.unlock()
        do {
            if let response = downloadTask.response as? HTTPURLResponse,
               !(200..<300).contains(response.statusCode) {
                throw NCLRAPIError.http(response.statusCode, "资源服务器返回了无法安装的文件响应。")
            }
            try fileManager.createDirectory(at: stageURL.deletingLastPathComponent(),
                                             withIntermediateDirectories: true)
            if fileManager.fileExists(atPath: stageURL.path) {
                try fileManager.removeItem(at: stageURL)
            }
            try fileManager.moveItem(at: location, to: stageURL)
            mutate(id) { current in
                current.state = .verifying
                current.bytesReceived = current.fileSize
                current.totalBytes = current.fileSize
                current.resumeDataPath = nil
                current.error = nil
            }
            if let resume = job.resumeDataPath { try? fileManager.removeItem(atPath: resume) }
            processInBackground(id)
        } catch {
            let ns = error as NSError
            fail(id, error: "下载暂存失败（\(ns.domain) \(ns.code)）：\(ns.localizedDescription)")
        }
    }

    func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
        guard let id = task.taskDescription, let error else { return }
        lock.lock()
        guard var job = jobs[id], job.state == .downloading,
              (job.foregroundRetry == true) == (session === foregroundSession),
              job.taskNumber == nil || job.taskNumber == task.taskIdentifier else {
            lock.unlock(); return
        }
        let ns = error as NSError
        let transient = ns.domain == NSURLErrorDomain && [
            NSURLErrorTimedOut, NSURLErrorNetworkConnectionLost, NSURLErrorNotConnectedToInternet,
            NSURLErrorCannotConnectToHost, NSURLErrorCannotFindHost, NSURLErrorDNSLookupFailed
        ].contains(ns.code)
        let resumed = job.resumeDataPath != nil
        if let path = job.resumeDataPath { try? fileManager.removeItem(atPath: path) }
        job.resumeDataPath = nil
        let createFailed = ns.domain == NSURLErrorDomain && ns.code == NSURLErrorCannotCreateFile
        if job.source == .community && createFailed {
            // A background daemon failure can persist across retries with resume data.
            if job.foregroundRetry != true {
                job.foregroundRetry = true
                job.bytesReceived = 0
                job.automaticRetries = 0
                retryLocked(job, reason: "后台无法创建文件，改用前台重新下载。")
                return
            }
            job.state = .failed
            job.bytesPerSecond = 0
            job.error = "前台下载无法创建文件（\(ns.domain) \(ns.code)），请检查可用空间后重试。"
            jobs[id] = job
            persistLocked()
            lock.unlock()
            publish()
            return
        }
        if !resumed, let data = ns.userInfo[NSURLSessionDownloadTaskResumeData] as? Data {
            let url = resumeURL(id)
            do {
                try data.write(to: url, options: .atomic)
                job.resumeDataPath = url.path
            } catch { NSLog("NCLR: unable to save download progress") }
        }
        jobs[id] = job
        if job.source == .community && (transient || resumed) {
            retryLocked(job, reason: "模组下载中断：" + error.localizedDescription)
            return
        }
        job.state = .failed
        job.error = error.localizedDescription
        jobs[id] = job
        persistLocked()
        lock.unlock()
        publish()
    }

    // Consumes the lock. Only the same queued attempt may restart after backoff.
    private func retryLocked(_ original: NCLRDownloadJob, reason: String, retryAfter: Int = 0) {
        var job = original
        let count = max(0, job.automaticRetries ?? 0)
        let retry = count < 3 && retryAfter <= 120
        job.state = retry ? .queued : .failed
        job.error = retry ? nil : reason
        job.bytesPerSecond = 0
        if retry { job.automaticRetries = count + 1 }
        jobs[job.id] = job
        persistLocked()
        lock.unlock()
        publish()
        guard retry else { return }
        let delay = max(retryAfter, [2, 5, 10][count]) + (retryAfter > 0 ? Int.random(in: 0...4) : 0)
        let id = job.id
        let number = job.taskNumber
        DispatchQueue.global(qos: .utility).asyncAfter(deadline: .now() + .seconds(delay)) { [weak self] in
            self?.start(id, previous: number)
        }
    }

    func urlSessionDidFinishEvents(forBackgroundURLSession session: URLSession) {
        let handler: (() -> Void)?
        lock.lock(); handler = backgroundCompletionHandlers.removeValue(forKey: Self.sessionIdentifier); lock.unlock()
        if let handler {
            DispatchQueue.main.async {
                // Never hold the system completion indefinitely on a slow registry refresh.
                let finish = DispatchWorkItem(block: handler)
                self.pendingInstalls.notify(queue: .main) {
                    finish.perform()
                    finish.cancel()
                }
                DispatchQueue.main.asyncAfter(deadline: .now() + 10) {
                    finish.perform()
                    finish.cancel()
                }
            }
        }
    }

    private func fail(_ id: String, error: String) {
        mutate(id) { job in job.state = .failed; job.error = error }
    }

    private func recover(_ id: String) {
        guard let job = allJobs().first(where: { $0.id == id }) else { return }
        if installedOutputMatches(job) {
            try? fileManager.removeItem(atPath: job.stagePath)
            if let resume = job.resumeDataPath { try? fileManager.removeItem(atPath: resume) }
            mutate(id) { $0.state = .completed; $0.error = nil; $0.bytesReceived = $0.fileSize }
            DispatchQueue.main.async {
                NotificationCenter.default.post(name: .nclrResourcesDidChange, object: nil)
            }
            return
        }
        guard fileManager.fileExists(atPath: job.stagePath) else {
            fail(id, error: "App 重启时发现下载已完成，但暂存文件缺失；可重试该任务。")
            return
        }
        mutate(id) { $0.state = .verifying; $0.error = nil }
        processInBackground(id)
    }

    private func processInBackground(_ id: String) {
        pendingInstalls.enter()
        Task { @MainActor in
            let grant = NCLRInstallBackgroundGrant()
            await self.process(id)
            grant.finish()
            self.pendingInstalls.leave()
        }
    }

    private func installedOutputMatches(_ job: NCLRDownloadJob) -> Bool {
        guard let association = NCLRInstalledCatalog.get(source: job.source, projectID: job.projectID, scope: job.installScope ?? "shared"),
              association.versionID == job.versionID,
              association.hashAlgorithm.caseInsensitiveCompare(job.hashAlgorithm) == .orderedSame,
              association.hash.caseInsensitiveCompare(job.expectedHash) == .orderedSame,
              let file = NCLRInstalledCatalog.fileURL(for: association, gameHome: job.gameHome,
                                                      resourceHome: job.resourceHome),
              NCLRInstalledCatalog.fileExists(association, gameHome: job.gameHome,
                                              resourceHome: job.resourceHome),
              let digest = try? NCLRFileHash.digest(file: file, algorithm: association.hashAlgorithm) else {
            return false
        }
        return digest.caseInsensitiveCompare(job.expectedHash) == .orderedSame
    }

    private func process(_ id: String) async {
        guard let job = allJobs().first(where: { $0.id == id }) else { return }
        let stage = URL(fileURLWithPath: job.stagePath)
        mutate(id) { $0.retryStaged = nil }
        do {
            let target = NCLRInstalledCatalog.scope(source: job.source, gameHome: job.gameHome,
                                                    resourceHome: job.resourceHome)
            guard target != "missing", target == (job.installScope ?? "shared"),
                  job.source != .community || target != "shared" else {
                throw NCLRAPIError.http(409, "目标实例已更改，请从当前实例重新下载。")
            }
            let attributes = try fileManager.attributesOfItem(atPath: stage.path)
            let actualSize = (attributes[.size] as? NSNumber)?.int64Value ?? -1
            guard actualSize > 0, actualSize <= (1 << 30),
                  job.fileSize <= 0 || actualSize == job.fileSize else {
                throw NCLRAPIError.http(422, "下载文件大小与来源记录不一致。")
            }
            mutate(id) { $0.state = .verifying; $0.bytesReceived = actualSize; $0.totalBytes = actualSize }

            if job.source == .community {
                let digest = try NCLRFileHash.digest(file: stage, algorithm: "sha256")
                guard digest.caseInsensitiveCompare(job.expectedHash) == .orderedSame else {
                    throw NCLRAPIError.http(422, "模组文件校验失败，请重新下载。")
                }
                mutate(id) { $0.retryStaged = true }
                try await installCommunity(job, stage: stage)
            } else {
                let digest = try NCLRFileHash.digest(file: stage, algorithm: job.hashAlgorithm)
                guard digest.caseInsensitiveCompare(job.expectedHash) == .orderedSame else {
                    throw NCLRAPIError.http(422, "文件校验失败，已拒绝安装。")
                }
                guard job.fileName.lowercased().hasSuffix(".zip") else {
                    throw NCLRAPIError.http(415, "Modrinth 光影和资源包必须提供 ZIP 文件。")
                }
                var archiveError: NSString?
                guard NCLRCommunityValidateResourceArchive(stage.path, &archiveError) else {
                    throw NCLRAPIError.http(422, archiveError as String? ?? "压缩包安全检查失败。")
                }
                mutate(id) { $0.state = .installing }
                try installModrinth(job, stage: stage)
            }
            try? fileManager.removeItem(at: stage)
            if let resume = job.resumeDataPath { try? fileManager.removeItem(atPath: resume) }
            mutate(id) { $0.state = .completed; $0.error = nil; $0.bytesReceived = actualSize }
            DispatchQueue.main.async {
                NotificationCenter.default.post(name: .nclrResourcesDidChange, object: nil)
            }
        } catch {
            if allJobs().contains(where: { $0.id == id && $0.retryStaged == true }) {
                fail(id, error: "安装前检查失败，已保留下载文件，可重试。" + error.localizedDescription)
            } else {
                try? fileManager.removeItem(at: stage)
                fail(id, error: error.localizedDescription)
            }
        }
    }

    private func installCommunity(_ job: NCLRDownloadJob, stage: URL) async throws {
        guard let selection = job.communitySelection, let internalID = job.communityInternalID,
              job.hashAlgorithm.caseInsensitiveCompare("sha256") == .orderedSame,
              job.expectedHash.caseInsensitiveCompare(selection.sha256) == .orderedSame else {
            throw NCLRAPIError.invalidResponse
        }
        try await NCLRCommunityBridge.installStaged(gameHome: job.gameHome, body: [
            "id": selection.projectID, "version": selection.version,
            "sha256": selection.sha256, "installed": (selection.installedVersion as Any?) ?? NSNull(),
            "staging": stage.path
        ]) {
            self.mutate(job.id) { $0.state = .installing; $0.retryStaged = nil }
        }
        let association = NCLRInstalledAssociation(
            source: .community, projectID: selection.projectID, projectSlug: job.projectSlug,
            kind: .mods, versionID: job.versionID, version: job.version,
            fileName: "\(internalID).hmod", directoryName: nil,
            hashAlgorithm: "sha256", hash: selection.sha256, installedAt: Date(), updateVersionID: nil, scope: job.installScope,
                displayName: job.title, author: job.author, artwork: job.artwork)
        try NCLRInstalledCatalog.put(association)
    }

    private func installModrinth(_ job: NCLRDownloadJob, stage: URL) throws {
        resourceInstallLock.lock()
        defer { resourceInstallLock.unlock() }
        guard let directoryName = job.targetDirectory,
              ["shaderpacks", "resourcepacks"].contains(directoryName),
              safeFileName(job.fileName) else {
            throw NCLRAPIError.invalidURL
        }
        let home = URL(fileURLWithPath: job.resourceHome ?? job.gameHome, isDirectory: true)
        let directory = home.appendingPathComponent(directoryName, isDirectory: true)
        try fileManager.createDirectory(at: directory, withIntermediateDirectories: true)
        if let type = try? fileManager.attributesOfItem(atPath: directory.path)[.type] as? FileAttributeType,
           type != .typeDirectory {
            throw NCLRAPIError.http(409, "资源安装目录不是普通文件夹。")
        }

        let existing = NCLRInstalledCatalog.get(source: .modrinth, projectID: job.projectID, scope: job.installScope ?? "shared")
        var targetName: String
        var previousURL: URL?
        if let existing,
           existing.directoryName == directoryName,
           safeFileName(existing.fileName) {
            let candidate = directory.appendingPathComponent(existing.fileName)
            if fileManager.fileExists(atPath: candidate.path) {
                try ensureRegularFile(candidate)
                let oldHash = try NCLRFileHash.digest(file: candidate, algorithm: existing.hashAlgorithm)
                guard oldHash.caseInsensitiveCompare(existing.hash) == .orderedSame else {
                    throw NCLRAPIError.http(409, "本地资源已被修改，已保留原文件。")
                }
                targetName = existing.fileName
                previousURL = candidate
            } else {
                try NCLRInstalledCatalog.remove(source: .modrinth, projectID: job.projectID, scope: job.installScope ?? "shared")
                targetName = uniqueName(job.fileName, slug: job.projectSlug, projectID: job.projectID,
                                        in: directory)
            }
        } else {
            targetName = uniqueName(job.fileName, slug: job.projectSlug, projectID: job.projectID,
                                    in: directory)
        }

        let target = directory.appendingPathComponent(targetName)
        let stagingCopy = directory.appendingPathComponent(".nclr-new-\(job.id).tmp")
        let backup = directory.appendingPathComponent(".nclr-backup-\(job.id).tmp")
        try? fileManager.removeItem(at: stagingCopy)
        try fileManager.copyItem(at: stage, to: stagingCopy)
        try ensureRegularFile(stagingCopy)
        let copiedHash = try NCLRFileHash.digest(file: stagingCopy, algorithm: job.hashAlgorithm)
        guard copiedHash.caseInsensitiveCompare(job.expectedHash) == .orderedSame else {
            try? fileManager.removeItem(at: stagingCopy)
            throw NCLRAPIError.http(422, "暂存文件复制后校验失败。")
        }

        var oldMoved = false
        var newFilePromoted = false
        do {
            if let previousURL {
                try fileManager.moveItem(at: previousURL, to: backup)
                oldMoved = true
            } else if fileManager.fileExists(atPath: target.path) {
                throw NCLRAPIError.http(409, "目标文件已存在，未覆盖本地资源。")
            }
            try fileManager.moveItem(at: stagingCopy, to: target)
            newFilePromoted = true
            let association = NCLRInstalledAssociation(
                source: .modrinth, projectID: job.projectID, projectSlug: job.projectSlug,
                kind: job.kind, versionID: job.versionID, version: job.version,
                fileName: targetName, directoryName: directoryName,
                hashAlgorithm: job.hashAlgorithm, hash: job.expectedHash,
                installedAt: Date(), updateVersionID: nil, scope: job.installScope,
                displayName: job.title, author: job.author, artwork: job.artwork)
            try NCLRInstalledCatalog.put(association)
            if oldMoved { try? fileManager.removeItem(at: backup) }
        } catch {
            var recoveryNote: String?
            if newFilePromoted {
                do { try fileManager.removeItem(at: target) }
                catch { recoveryNote = "无法移除本次安装的文件：\(error.localizedDescription)" }
            }
            if oldMoved {
                do { try fileManager.moveItem(at: backup, to: target) }
                catch {
                    recoveryNote = "旧资源仍保存在\(backup.lastPathComponent)：\(error.localizedDescription)"
                }
            }
            try? fileManager.removeItem(at: stagingCopy)
            if let recoveryNote {
                throw NSError(domain: "NCLRDownloadCenter", code: 1, userInfo: [
                    NSLocalizedDescriptionKey: "安装失败：\(error.localizedDescription)\n\(recoveryNote)"
                ])
            }
            throw error
        }
    }

    private func uniqueName(_ original: String, slug: String, projectID: String, in directory: URL) -> String {
        let base = URL(fileURLWithPath: original).deletingPathExtension().lastPathComponent
        let ext = URL(fileURLWithPath: original).pathExtension.lowercased()
        let safeSlug = String(slug.lowercased().map { $0.isLetter || $0.isNumber || $0 == "-" ? $0 : "-" }.prefix(48))
        let shortID = String(projectID.filter(\.isHexDigit).prefix(8))
        var candidates = [original, "\(safeSlug)-\(original)", "\(safeSlug)-\(shortID).\(ext)"]
        var counter = 2
        while let first = candidates.first {
            if !fileManager.fileExists(atPath: directory.appendingPathComponent(first).path) { return first }
            candidates.removeFirst()
            if candidates.isEmpty {
                candidates.append("\(safeSlug)-\(base)-\(counter).\(ext)")
                counter += 1
            }
        }
        return "\(safeSlug)-\(shortID).\(ext)"
    }

    private func safeFileName(_ name: String) -> Bool {
        !name.isEmpty && name.count <= 220 && !name.contains("/") && !name.contains("\\")
            && name != "." && name != ".."
            && URL(fileURLWithPath: name).lastPathComponent == name
    }

    private func ensureRegularFile(_ url: URL) throws {
        let attributes = try fileManager.attributesOfItem(atPath: url.path)
        guard attributes[.type] as? FileAttributeType == .typeRegular else {
            throw NCLRAPIError.http(409, "资源路径不是普通文件。")
        }
    }
}

@MainActor
private final class NCLRInstallBackgroundGrant {
    private var identifier: UIBackgroundTaskIdentifier = .invalid

    init() {
        identifier = UIApplication.shared.beginBackgroundTask(withName: "NCLR resource installation") { [weak self] in
            self?.finish()
        }
    }

    func finish() {
        guard identifier != .invalid else { return }
        let current = identifier
        identifier = .invalid
        UIApplication.shared.endBackgroundTask(current)
    }
}

private enum NCLRFileHash {
    static func digest(file: URL, algorithm: String) throws -> String {
        let handle = try FileHandle(forReadingFrom: file)
        defer { try? handle.close() }
        let name = algorithm.lowercased()
        if name == "sha256" {
            var hasher = SHA256()
            while let data = try handle.read(upToCount: 1024 * 1024), !data.isEmpty { hasher.update(data: data) }
            return hasher.finalize().map { String(format: "%02x", $0) }.joined()
        }
        if name == "sha512" {
            var hasher = SHA512()
            while let data = try handle.read(upToCount: 1024 * 1024), !data.isEmpty { hasher.update(data: data) }
            return hasher.finalize().map { String(format: "%02x", $0) }.joined()
        }
        if name == "sha1" {
            var hasher = Insecure.SHA1()
            while let data = try handle.read(upToCount: 1024 * 1024), !data.isEmpty { hasher.update(data: data) }
            return hasher.finalize().map { String(format: "%02x", $0) }.joined()
        }
        throw NCLRAPIError.missingFileHash
    }
}

private enum NCLRCommunityBridge {
    static func installStaged(gameHome: String, body: [String: Any],
                              willInstall: @escaping () -> Void) async throws {
        try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<Void, Error>) in
            NCLRCommunityInstallStaged(gameHome, body as [AnyHashable: Any], willInstall) { value, error in
                if let error { continuation.resume(throwing: NCLRAPIError.http(400, error)) }
                else if value != nil { continuation.resume(returning: ()) }
                else { continuation.resume(throwing: NCLRAPIError.invalidResponse) }
            }
        }
    }

    static func request(gameHome: String, body: [String: Any]) async throws -> [String: Any] {
        try await withCheckedThrowingContinuation { continuation in
            NCLRCommunityCoreRequest(gameHome, body as [AnyHashable: Any]) { value, error in
                if let error { continuation.resume(throwing: NCLRAPIError.http(400, error)) }
                else if let value = value as? [String: Any] { continuation.resume(returning: value) }
                else { continuation.resume(throwing: NCLRAPIError.invalidResponse) }
            }
        }
    }

    static func refresh(gameHome: String) async throws {
        try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<Void, Error>) in
            NCLRCommunityRefreshCatalog(gameHome) { value, error in
                if let error { continuation.resume(throwing: NCLRAPIError.http(400, error)) }
                else if value != nil { continuation.resume(returning: ()) }
                else { continuation.resume(throwing: NCLRAPIError.invalidResponse) }
            }
        }
    }
}

private extension Notification.Name {
    static let nclrResourcesDidChange = Notification.Name("NCLRResourcesDidChange")
}

private struct NCLRCategoryPreferences: Codable, Equatable {
    var searchText = ""
    var categoryID: String?
    var gameVersion: String?
    var sort: NCLRResourceSort?
    var platform: String?
    var api: String?
    var nclr: String?
    var author: String?
    var tag: String?
    var since: Date?

    var trimmedQuery: String { searchText.trimmingCharacters(in: .whitespacesAndNewlines) }

    func resolvedSort(for kind: NCLRResourceKind) -> NCLRResourceSort {
        if let sort { return sort }
        if kind != .mods { return .downloads }
        return trimmedQuery.isEmpty ? .updated : .relevance
    }

    private var filters: [(String, String?)] {
        [("category", categoryID), ("platform", platform), ("api", api), ("nclr", nclr),
         ("game", gameVersion), ("author", author), ("tag", tag), ("since", since.map { date in
            let formatter = DateFormatter()
            formatter.locale = Locale(identifier: "en_US_POSIX")
            formatter.dateFormat = "yyyy-MM-dd"
            return formatter.string(from: date)
         })]
    }

    var filterItems: [URLQueryItem] {
        filters.compactMap { key, value in
            guard let value = value?.trimmingCharacters(in: .whitespacesAndNewlines), !value.isEmpty else { return nil }
            return URLQueryItem(name: key, value: value)
        }
    }

    func communityURL(page: Int) throws -> URL {
        guard let endpoint = NCLRResourceParsing.communityURL("projects"),
              var components = URLComponents(url: endpoint, resolvingAgainstBaseURL: false) else {
            throw NCLRAPIError.invalidURL
        }
        let order = resolvedSort(for: .mods)
        var items = [URLQueryItem(name: "page", value: String(page)),
                     URLQueryItem(name: "limit", value: "24"),
                     URLQueryItem(name: "sort", value: order == .newest ? "new" : order.rawValue)]
        if !trimmedQuery.isEmpty { items.append(URLQueryItem(name: "q", value: trimmedQuery)) }
        components.queryItems = items + filterItems
        // The community interprets unescaped plus signs as spaces.
        components.percentEncodedQuery = components.percentEncodedQuery?.replacingOccurrences(of: "+", with: "%2B")
        guard let url = components.url else { throw NCLRAPIError.invalidURL }
        return url
    }
}

private struct NCLRSearchCache {
    var items: [NCLRResource] = []
    var page = 1
    var hasMore = false
    var loaded = false
    var filters: [NCLRResourceFilter] = []
    var gameVersions: [String] = []
    var error: String?
    var failedPage: Int?
}

@MainActor
private final class NCLRDownloadCenterModel: ObservableObject {
    private func scope(for source: NCLRResourceSource) -> String {
        NCLRInstalledCatalog.scope(source: source, gameHome: gameHome, resourceHome: resourceHome)
    }

    @Published private(set) var kind: NCLRResourceKind = .mods
    @Published private(set) var criteria = NCLRCategoryPreferences()
    @Published private(set) var catalog = NCLRSearchCache()
    @Published private(set) var isLoading = false
    @Published private(set) var details: [String: NCLRResourceDetails] = [:]
    @Published private(set) var detailLoading = Set<String>()
    @Published private(set) var detailErrors: [String: String] = [:]
    @Published private(set) var updateVersions: [String: NCLRResourceVersion] = [:]
    @Published private(set) var updateCheckMessage: String?
    @Published private(set) var isCheckingUpdates = false
    @Published var versionPickerResource: NCLRResource?
    @Published var navigationPath: [NCLRDownloadRoute] = []
    @Published var presentationError: String?
    @Published private(set) var associationRevision = 0

    var gameHome = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask).first?.path ?? ""
    var resourceHome: String?
    var gameVersion = "26.3"

    private let community = NCLRCommunityProvider()
    private let modrinth = NCLRModrinthProvider()
    private var searches: [NCLRResourceKind: NCLRSearchCache] = [:]
    private var preferences: [NCLRResourceKind: NCLRCategoryPreferences] = [:]
    private var searchTask: Task<Void, Never>?
    private var searchGeneration = 0
    private var detailTasks: [String: Task<Void, Never>] = [:]
    private var preferredVersions: [String: String] = [:]
    private var lastUpdateCheck: Date?

    init() {
        var loadedPreferences: [NCLRResourceKind: NCLRCategoryPreferences] = [:]
        if let data = UserDefaults.standard.data(forKey: "NCLRDownloadCenterFilters"),
           let stored = try? JSONDecoder().decode([String: NCLRCategoryPreferences].self, from: data) {
            for (key, value) in stored {
                if let index = Int(key), let resourceKind = NCLRResourceKind(rawValue: index) {
                    loadedPreferences[resourceKind] = value
                }
            }
        }
        preferences = loadedPreferences
    }

    func configure(gameHome: String, resourceHome: String?, gameVersion: String, initialCategory: Int,
                   route: [String: Any]?) {
        self.gameHome = gameHome
        self.resourceHome = resourceHome
        self.gameVersion = gameVersion.isEmpty ? "26.3" : gameVersion
        if let initialKind = NCLRResourceKind(rawValue: initialCategory) {
            kind = initialKind
        }
        restoreSearch(for: kind)
        navigationPath = []
        if let route, let id = route["id"] as? String, !id.isEmpty {
            let resource = NCLRResource(
                id: id, slug: id, kind: .mods, name: id, summary: "",
                author: nil, iconURL: nil, projectURL: nil, categoryName: nil,
                downloads: nil, updatedAt: nil, gameVersions: [])
            navigationPath = [.resource(resource)]
            preferredVersions[id] = route["version"] as? String
        }
    }

    func activate() {
        if !catalog.loaded && !isLoading { scheduleSearch(page: 1) }
        if shouldCheckUpdates { Task { await checkUpdates() } }
    }

    private var shouldCheckUpdates: Bool {
        guard !NCLRInstalledCatalog.all().isEmpty else { return false }
        let stored = UserDefaults.standard.object(forKey: "NCLRDownloadCenterLastUpdateCheck") as? Date
        return stored == nil || Date().timeIntervalSince(stored!) > 6 * 60 * 60
    }

    var availableSorts: [NCLRResourceSort] {
        kind == .mods ? [.relevance, .updated, .newest, .downloads, .favorites, .trending]
                      : [.popular, .downloads, .updated, .newest]
    }

    func selectKind(_ value: NCLRResourceKind) {
        guard kind != value else { return }
        searchTask?.cancel()
        searchGeneration += 1
        searches[kind] = catalog
        kind = value
        restoreSearch(for: value)
        if !catalog.loaded { scheduleSearch(page: 1) }
    }

    private func restoreSearch(for kind: NCLRResourceKind) {
        criteria = preferences[kind] ?? NCLRCategoryPreferences()
        if let sort = criteria.sort, !availableSorts.contains(sort) { criteria.sort = nil }
        catalog = searches[kind] ?? NCLRSearchCache()
        isLoading = false
    }

    func searchTextChanged(_ text: String) {
        var next = criteria
        next.searchText = text
        apply(next, debounce: true)
    }

    func selectSort(_ sort: NCLRResourceSort) {
        var next = criteria
        next.sort = sort
        apply(next)
    }

    func clearFilters() {
        apply(NCLRCategoryPreferences(searchText: criteria.searchText, sort: criteria.sort))
    }

    func apply(_ next: NCLRCategoryPreferences, debounce: Bool = false) {
        guard next != criteria else { return }
        criteria = next
        preferences[kind] = next
        let serializable = Dictionary(uniqueKeysWithValues: preferences.map { (String($0.key.rawValue), $0.value) })
        if let data = try? JSONEncoder().encode(serializable) {
            UserDefaults.standard.set(data, forKey: "NCLRDownloadCenterFilters")
        }
        catalog = NCLRSearchCache(filters: catalog.filters, gameVersions: catalog.gameVersions)
        scheduleSearch(page: 1, debounce: debounce)
    }

    func turnPage(_ step: Int) {
        guard !isLoading, (step == -1 && catalog.page > 1) || (step == 1 && catalog.hasMore) else { return }
        scheduleSearch(page: catalog.page + step)
    }

    func dismissPageError() { catalog.error = nil }

    func retrySearch() { scheduleSearch(page: catalog.failedPage ?? catalog.page) }

    func refreshCurrentPage() async {
        scheduleSearch(page: catalog.page)
        await searchTask?.value
    }

    func openProfile(_ username: String) {
        if let member = NCLRCommunityMember(["username": username]) {
            navigationPath.append(.profile(member))
        }
    }

    func openResource(_ resource: NCLRResource) {
        navigationPath.append(.resource(resource))
    }

    private func scheduleSearch(page: Int, debounce: Bool = false) {
        searchTask?.cancel()
        searchGeneration += 1
        let generation = searchGeneration
        isLoading = true
        catalog.error = nil
        catalog.failedPage = nil
        searchTask = Task {
            if debounce { try? await Task.sleep(nanoseconds: 350_000_000) }
            guard !Task.isCancelled, generation == searchGeneration else { return }
            await performSearch(page: page, generation: generation)
        }
    }

    private func performSearch(page: Int, generation: Int) async {
        defer { if generation == searchGeneration { isLoading = false } }
        do {
            let provider: any NCLRResourceProvider = kind == .mods ? community : modrinth
            let session = NCLRCommunitySession.shared
            let revision = session.reactionRevision
            let response = try await provider.search(kind: kind, criteria: criteria, page: page)
            guard generation == searchGeneration else { return }
            // Keep the visible page intact until the requested page has arrived.
            if response.items.isEmpty && page > catalog.page {
                catalog.hasMore = false
                return
            }
            let versions = Set(response.gameVersions + [gameVersion]).sorted {
                $0.localizedStandardCompare($1) == .orderedDescending
            }
            if kind == .mods && !session.likeCounts.isEmpty {
                for project in response.items {
                    if let total = project.likes {
                        session.refreshProjectCount(project.id, total: total, since: revision, onlyIfTracked: true)
                    }
                }
            }
            catalog = NCLRSearchCache(items: response.items, page: page, hasMore: response.hasMore,
                                      loaded: true, filters: response.filters, gameVersions: versions)
        } catch {
            guard generation == searchGeneration else { return }
            catalog.error = error.localizedDescription
            catalog.failedPage = page
        }
    }

    func detail(for resource: NCLRResource) -> NCLRResourceDetails? { details[resource.id] }
    func detailError(for resource: NCLRResource) -> String? { detailErrors[resource.id] }

    func loadDetails(for resource: NCLRResource, retry: Bool = false) async {
        if details[resource.id] != nil && !retry { return }
        if detailLoading.contains(resource.id) { return }
        detailLoading.insert(resource.id)
        detailErrors.removeValue(forKey: resource.id)
        do {
            let provider: any NCLRResourceProvider = resource.kind == .mods ? community : modrinth
            let result = try await provider.details(for: resource, gameVersion: criteria.gameVersion)
            details[resource.id] = result
        } catch {
            detailErrors[resource.id] = error.localizedDescription
        }
        detailLoading.remove(resource.id)
    }

    func showVersions(for resource: NCLRResource) {
        versionPickerResource = resource
        Task { await loadDetails(for: resource) }
    }

    func preferredVersionID(for resource: NCLRResource) -> String? {
        preferredVersions[resource.id] ?? NCLRInstalledCatalog.get(source: resource.kind.source,
                                                                   projectID: resource.id, scope: scope(for: resource.kind.source))?.updateVersionID
    }

    func association(for resource: NCLRResource) -> NCLRInstalledAssociation? {
        guard let association = NCLRInstalledCatalog.get(source: resource.kind.source,
                                                          projectID: resource.id, scope: scope(for: resource.kind.source)),
              NCLRInstalledCatalog.fileExists(association, gameHome: gameHome,
                                              resourceHome: resourceHome) else { return nil }
        return association
    }

    func installedSummary(for resource: NCLRResource) -> String? {
        guard let association = association(for: resource) else { return nil }
        if let update = updateVersions[association.id] {
            return "可更新至 \(update.version)"
        }
        return "已安装 \(association.version)"
    }

    func refreshAssociations() { associationRevision += 1 }

    func startInstall(_ version: NCLRResourceVersion, for resource: NCLRResource) {
        versionPickerResource = nil
        Task { await prepareInstall(version, for: resource) }
    }

    private func prepareInstall(_ version: NCLRResourceVersion, for resource: NCLRResource) async {
        do {
            guard version.available else { throw NCLRAPIError.missingFileHash }
            guard version.fileSize > 0, version.fileSize <= 1 << 30 else {
                throw NCLRAPIError.http(413, "文件超过此设备的安全下载大小限制。")
            }
            let homeURL = URL(fileURLWithPath: gameHome, isDirectory: true)
            if let capacity = try? homeURL.resourceValues(forKeys: [.volumeAvailableCapacityForImportantUsageKey]).volumeAvailableCapacityForImportantUsage,
               capacity > 0, capacity < version.fileSize + 16 * 1024 * 1024 {
                throw NCLRAPIError.http(507, "设备可用空间不足。")
            }
            let hash: String
            let algorithm: String
            if resource.kind == .mods {
                guard let value = version.sha256, value.count == 64 else { throw NCLRAPIError.missingFileHash }
                hash = value.lowercased()
                algorithm = "sha256"
            } else if let value = version.sha512, value.count == 128 {
                hash = value.lowercased()
                algorithm = "sha512"
            } else if let value = version.sha1, value.count == 40 {
                hash = value.lowercased()
                algorithm = "sha1"
            } else {
                throw NCLRAPIError.missingFileHash
            }
            guard safeRemoteFileName(version.fileName) else {
                throw NCLRAPIError.invalidURL
            }
            let target = scope(for: resource.kind.source)
            if NCLRBackgroundDownloader.shared.allJobs().contains(where: {
                $0.source == resource.kind.source && $0.projectID == resource.id && $0.installScope == target
                    && $0.versionID == version.id && !$0.state.isTerminal
            }) {
                return
            }
            if let existing = association(for: resource), existing.versionID == version.id {
                presentationError = "此版本已由下载中心安装。"
                return
            }

            var job = try await makeJob(resource: resource, version: version,
                                        hash: hash, algorithm: algorithm)
            guard target != "missing", scope(for: resource.kind.source) == target else {
                throw NCLRAPIError.http(409, "目标实例已更改，请重新下载。")
            }
            job.installScope = target
            NCLRBackgroundDownloader.shared.enqueue(job)
            refreshAssociations()
        } catch {
            presentationError = error.localizedDescription
        }
    }

    private func makeJob(resource: NCLRResource, version: NCLRResourceVersion,
                         hash: String, algorithm: String) async throws -> NCLRDownloadJob {
        let id = UUID().uuidString.lowercased()
        if resource.kind == .mods {
            try await NCLRCommunityBridge.refresh(gameHome: gameHome)
            let signed = try await NCLRCommunityBridge.request(gameHome: gameHome,
                                                               body: ["op": "project", "id": resource.id])
            guard let signedVersions = signed["versions"] as? [[String: Any]],
                  let release = signedVersions.first(where: { ($0["version"] as? String) == version.version }),
                  (release["available"] as? Bool) == true,
                  (release["sha256"] as? String)?.lowercased() == hash,
                  (release["size"] as? NSNumber)?.int64Value == version.fileSize,
                  let internalID = signed["internalId"] as? String else {
                throw NCLRAPIError.http(409, "此版本尚未出现在已验证签名目录中，已拒绝安装。")
            }
            let current = signed["installed"] as? String
            let association = association(for: resource)
            if current != nil && association == nil {
                throw NCLRAPIError.http(409, "检测到同 ID 的本地模组；下载中心不会自动关联或替换手动导入的文件。")
            }
            if let association, association.version != current {
                throw NCLRAPIError.http(409, "本地模组版本已变化，请刷新后重新选择。")
            }
            let selection = NCLRCommunitySelection(projectID: resource.id,
                version: version.version, sha256: hash, installedVersion: current)
            let plan = try await NCLRCommunityBridge.request(gameHome: gameHome, body: [
                "op": "plan", "id": resource.id, "version": version.version,
                "sha256": hash, "installed": (current as Any?) ?? NSNull()
            ])
            guard let urls = plan["urls"] as? [String], let first = urls.first,
                  let url = URL(string: first), url.scheme == "https", url.host == "nclauncher.top",
                  (plan["size"] as? NSNumber)?.int64Value == version.fileSize else {
                throw NCLRAPIError.http(422, "签名目录中的下载信息与版本详情不一致。")
            }
            let safeID = internalID.lowercased()
            guard safeID.count <= 64,
                  safeID.allSatisfy({ $0.isASCII && ($0.isLetter || $0.isNumber || $0 == "_") }) else {
                throw NCLRAPIError.http(422, "签名目录中的模组 ID 无效。")
            }
            return NCLRDownloadJob(
                id: id, source: .community, kind: .mods, projectID: resource.id,
                projectSlug: resource.slug, title: resource.name, versionID: version.id,
                version: version.version, fileName: "\(safeID).hmod", fileSize: version.fileSize,
                hashAlgorithm: algorithm, expectedHash: hash, downloadURL: url,
                stagePath: NCLRBackgroundDownloader.shared.stagePath(id: id, source: .community).path,
                gameHome: gameHome, resourceHome: resourceHome, targetDirectory: nil, communitySelection: selection,
                communityInternalID: internalID, state: .queued, bytesReceived: 0,
                totalBytes: version.fileSize, bytesPerSecond: 0, error: nil,
                resumeDataPath: nil, createdAt: Date(), author: resource.author, artwork: resource.iconURL)
        }

        guard let url = version.downloadURL, url.scheme == "https",
              let targetDirectory = resource.kind.installDirectory else {
            throw NCLRAPIError.invalidURL
        }
        return NCLRDownloadJob(
            id: id, source: .modrinth, kind: resource.kind, projectID: resource.id,
            projectSlug: resource.slug, title: resource.name, versionID: version.id,
            version: version.version, fileName: version.fileName, fileSize: version.fileSize,
            hashAlgorithm: algorithm, expectedHash: hash, downloadURL: url,
            stagePath: NCLRBackgroundDownloader.shared.stagePath(id: id, source: .modrinth).path,
            gameHome: gameHome, resourceHome: resourceHome, targetDirectory: targetDirectory, communitySelection: nil,
            communityInternalID: nil, state: .queued, bytesReceived: 0,
            totalBytes: version.fileSize, bytesPerSecond: 0, error: nil,
            resumeDataPath: nil, createdAt: Date(), author: resource.author, artwork: resource.iconURL)
    }

    private func safeRemoteFileName(_ value: String) -> Bool {
        !value.isEmpty && value.count <= 220 && !value.contains("/") && !value.contains("\\")
            && value != "." && value != ".."
    }

    func checkUpdates() async {
        guard !isCheckingUpdates else { return }
        isCheckingUpdates = true
        updateCheckMessage = "正在检查更新…"
        updateVersions.removeAll()
        defer {
            isCheckingUpdates = false
            UserDefaults.standard.set(Date(), forKey: "NCLRDownloadCenterLastUpdateCheck")
        }
        let associations = NCLRInstalledCatalog.all().filter {
            NCLRInstalledCatalog.fileExists($0, gameHome: gameHome, resourceHome: resourceHome)
        }
        let communityItems = associations.filter { $0.source == .community }
        if !communityItems.isEmpty {
            do {
                var components = URLComponents(url: NCLRResourceParsing.communityURL("updates")!,
                                               resolvingAgainstBaseURL: false)!
                components.queryItems = [
                    URLQueryItem(name: "platform", value: UIDevice.current.userInterfaceIdiom == .pad ? "ipados" : "ios")
                ]
                let body: [String: Any] = ["installed": communityItems.map {
                    ["project": $0.projectSlug, "version": $0.version]
                }]
                let raw = try await NCLRHTTPClient.postJSON(components.url!, body: body)
                let rows = NCLRResourceParsing.objects(NCLRResourceParsing.object(raw)?["items"])
                for row in rows {
                    guard let project = NCLRResourceParsing.string(row["project"]),
                          let association = communityItems.first(where: {
                              $0.projectID == project || $0.projectSlug == project
                          }), let available = NCLRResourceParsing.object(row["available"]),
                          let version = NCLRResourceParsing.communityVersion(available, kind: .mods),
                          version.available, version.version != association.version else { continue }
                    updateVersions[association.id] = version
                    var updated = association
                    updated.updateVersionID = version.id
                    try? NCLRInstalledCatalog.put(updated)
                }
            } catch {
                updateCheckMessage = "社区更新检查失败：\(error.localizedDescription)"
            }
        }

        let modrinthItems = associations.filter { $0.source == .modrinth }.prefix(40)
        for association in modrinthItems {
            do {
                let resource = NCLRResource(
                    id: association.projectID, slug: association.projectSlug,
                    kind: association.kind, name: association.projectSlug, summary: "",
                    author: nil, iconURL: nil, projectURL: nil, categoryName: nil,
                    downloads: nil, updatedAt: nil, gameVersions: [])
                let details = try await modrinth.details(for: resource, gameVersion: nil)
                guard let installed = details.versions.first(where: { $0.id == association.versionID }),
                      let installedDate = publishedDate(installed.publishedAt) else {
                    try await Task.sleep(nanoseconds: 250_000_000)
                    continue
                }
                let newer = details.versions
                    .filter { $0.id != association.versionID && $0.available }
                    .filter { version in
                        guard let date = publishedDate(version.publishedAt) else { return false }
                        return date > installedDate
                    }
                    .max { lhs, rhs in
                        (publishedDate(lhs.publishedAt) ?? .distantPast)
                            < (publishedDate(rhs.publishedAt) ?? .distantPast)
                    }
                if let newer {
                    updateVersions[association.id] = newer
                    var updated = association
                    updated.updateVersionID = newer.id
                    try? NCLRInstalledCatalog.put(updated)
                }
                try await Task.sleep(nanoseconds: 250_000_000)
            } catch {
                continue
            }
        }
        if updateVersions.isEmpty {
            updateCheckMessage = "已检查 \(associations.count) 项资源，没有可用更新。"
        } else {
            updateCheckMessage = "发现 \(updateVersions.count) 项资源更新。"
        }
        refreshAssociations()
    }

    private func publishedDate(_ value: String?) -> Date? {
        guard let value else { return nil }
        return fractionalTimestamp.date(from: value) ?? standardTimestamp.date(from: value)
    }
}

@MainActor
@objc(NCLRDownloadCenterController)
final class NCLRDownloadCenterController: UIViewController {
    @objc(hasPendingInstallForHome:)
    static func hasPendingInstall(forHome home: String) -> Bool {
        NCLRBackgroundDownloader.shared.allJobs().contains { $0.gameHome == home && !$0.state.isTerminal }
    }

    private let model = NCLRDownloadCenterModel()
    private let palette: NCLRAccountPalette

    @objc(initWithGameHome:resourceHome:gameVersion:initialCategory:route:palette:)
    init(gameHome: String, resourceHome: String?, gameVersion: String, initialCategory: Int, route: NSDictionary?,
         palette: NCLRAccountPalette) {
        self.palette = palette
        super.init(nibName: nil, bundle: nil)
        model.configure(gameHome: gameHome, resourceHome: resourceHome, gameVersion: gameVersion,
                        initialCategory: initialCategory, route: route as? [String: Any])
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("Use the download-center initializer") }

    override func viewDidLoad() {
        super.viewDidLoad()
        if #unavailable(iOS 16) {
            UITableView.appearance(whenContainedInInstancesOf: [NCLRDownloadCenterController.self])
                .backgroundColor = palette.canvasColor
        }
        view.backgroundColor = palette.canvasColor
        let hosting = UIHostingController(rootView: NCLRDownloadCenterView(model: model, palette: palette))
        hosting.view.backgroundColor = palette.canvasColor
        addChild(hosting)
        hosting.view.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(hosting.view)
        NSLayoutConstraint.activate([
            hosting.view.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            hosting.view.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            hosting.view.topAnchor.constraint(equalTo: view.topAnchor),
            hosting.view.bottomAnchor.constraint(equalTo: view.bottomAnchor)
        ])
        hosting.didMove(toParent: self)
    }

    override var prefersHomeIndicatorAutoHidden: Bool { true }
    override var preferredScreenEdgesDeferringSystemGestures: UIRectEdge { .bottom }

    @objc(handleBackgroundSessionEvents:completionHandler:)
    class func handleBackgroundSessionEvents(_ identifier: String,
                                             completionHandler: @escaping () -> Void) {
        NCLRBackgroundDownloader.shared.handleBackgroundEvents(identifier, completion: completionHandler)
    }
}

private extension View {
    @ViewBuilder
    func translationToolbar(_ palette: NCLRAccountPalette, visible: Bool) -> some View {
        let control = NCLRTranslationControl(palette: palette).fixedSize()
        if #available(iOS 26, *) {
            toolbar {
                if visible {
                    // The button supplies its own glass. Leave the neighboring actions on the bar's glass.
                    ToolbarItem(placement: .navigationBarTrailing) { control }
                        .sharedBackgroundVisibility(.hidden)
                }
            }
        } else {
            toolbar {
                ToolbarItemGroup(placement: .navigationBarTrailing) {
                    if visible { control }
                }
            }
        }
    }
}

private struct NCLRTranslationControl: UIViewRepresentable {
    let palette: NCLRAccountPalette
    var inline = false
    @AppStorage(NCLRModTranslation.preference) private var enabled = NCLRModTranslation.defaultEnabled

    func makeUIView(context: Context) -> NCLRTranslationButton {
        let button = NCLRTranslationButton(type: .custom)
        button.accessibilityIdentifier = "nclr.translation.toggle"
        button.accessibilityLabel = "自动翻译"
        button.addTarget(button, action: #selector(NCLRTranslationButton.toggleTranslation), for: .primaryActionTriggered)
        return button
    }

    func updateUIView(_ button: NCLRTranslationButton, context: Context) {
        button.apply(enabled: enabled, inline: inline, accent: UIColor(palette.accent),
                     foreground: UIColor(palette.foreground), surface: palette.surfaceColor)
    }
}

private final class NCLRTranslationButton: UIButton {
    @objc func toggleTranslation() {
        // A retained toolbar can outlive its original view binding. Read the
        // shared preference at tap time, including changes made on other pages.
        let defaults = UserDefaults.standard
        let key = NCLRModTranslation.preference
        let current = defaults.object(forKey: key) as? Bool ?? NCLRModTranslation.defaultEnabled
        defaults.set(!current, forKey: key)
    }

    override var intrinsicContentSize: CGSize {
        CGSize(width: max(80, super.intrinsicContentSize.width), height: 44)
    }

    func apply(enabled: Bool, inline: Bool, accent: UIColor, foreground: UIColor, surface: UIColor) {
        accessibilityValue = enabled ? "已开启" : "已关闭"
        accessibilityHint = enabled ? "切换到原文" : "将模组简介和项目介绍翻译为中文"

        var style: UIButton.Configuration
        if #available(iOS 26.0, *) {
            tintColor = accent
            style = enabled ? .prominentGlass() : .clearGlass()
        } else {
            style = .plain()
            style.background.backgroundColor = enabled ? accent : surface
            style.background.cornerRadius = inline ? 12 : 22
            style.cornerStyle = .fixed
        }
        style.title = enabled ? "译文" : "原文"
        let font = UIFontMetrics(forTextStyle: .subheadline).scaledFont(
            for: .systemFont(ofSize: 14, weight: .semibold), maximumPointSize: 18, compatibleWith: traitCollection)
        style.titleTextAttributesTransformer = UIConfigurationTextAttributesTransformer { attributes in
            var result = attributes
            result.font = font
            return result
        }
        let ink = enabled ? surface : foreground
        let symbol = UIImage.SymbolConfiguration(pointSize: font.pointSize + 1, weight: .medium)
        let icon = UIImage(systemName: "translate", withConfiguration: symbol)
            ?? UIImage(systemName: "character.bubble", withConfiguration: symbol)
        // The navigation bar's default tint loses contrast against the active button.
        style.image = icon?.withTintColor(ink, renderingMode: .alwaysOriginal)
        style.imagePadding = 5
        style.contentInsets = .init(top: 0, leading: 12, bottom: 0, trailing: 12)
        style.baseForegroundColor = ink
        configuration = style
    }
}

private struct NCLRProjectText: View {
    let project: NCLRResource
    let description: String?
    @AppStorage(NCLRModTranslation.preference) private var enabled = NCLRModTranslation.defaultEnabled
    @State private var result: (url: URL, entries: [String: String])?

    init(_ project: NCLRResource, description: String? = nil) {
        self.project = project
        self.description = description
    }

    var body: some View {
        let field: NCLRModTranslation.Field = description == nil ? .summary : .description
        let url = enabled ? NCLRModTranslation.endpoint(project, field: field) : nil
        let entries = url != nil && result?.url == url ? result?.entries ?? [:] : [:]
        Group {
            if let description {
                NCLRMarkdownText(description, translations: entries)
            } else {
                Text(entries[project.summary.trimmingCharacters(in: .whitespacesAndNewlines)] ?? project.summary)
            }
        }
        .task(id: url) {
            guard let url, result?.url != url,
                  NCLRModTranslation.needsTranslation(description ?? project.summary, field: field),
                  let values = try? await NCLRModTranslation.entries(for: url),
                  !Task.isCancelled, !values.isEmpty else { return }
            result = (url, values)
        }
    }
}

// Account profiles and the download tab share destinations, version selection
// and installation checks. Opening the wardrobe does not start a catalog search.
struct NCLRAccountNavigation<Content: View>: View {
    let gameHome: String
    let resourceHome: String?
    let version: String
    let palette: NCLRAccountPalette
    @ViewBuilder let content: (@escaping (String) -> Void) -> Content
    @StateObject private var model = NCLRDownloadCenterModel()

    var body: some View {
        NCLRResourceNavigation(model: model, palette: palette) {
            content(model.openProfile)
        }
        .task(id: [gameHome, resourceHome, version]) {
            model.configure(gameHome: gameHome, resourceHome: resourceHome, gameVersion: version,
                            initialCategory: NCLRResourceKind.mods.rawValue, route: nil)
        }
    }
}

// Notification links use the same account, install paths and permission checks
// as the download center. Going back returns to the existing inbox scroll position.
struct InboxContext {
    let gameHome: String
    let resourceHome: String
    let version: String
    let colors: [String: UIColor]

    var palette: NCLRAccountPalette {
        NCLRAccountPalette(canvas: colors["canvas"] ?? .systemGroupedBackground,
            surface: colors["surface"] ?? .secondarySystemGroupedBackground,
            accent: colors["accent"] ?? .systemTeal, foreground: colors["toolbarForeground"] ?? .label,
            secondary: colors["body"] ?? .secondaryLabel)
    }
}

struct NCLRInboxDestination: View {
    let target: InboxMessage.Destination
    let context: InboxContext
    let owner: UUID
    @State private var configured = false
    @ObservedObject private var session = NCLRCommunitySession.shared
    @StateObject private var model = NCLRDownloadCenterModel()
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        let palette = context.palette
        NCLRResourceNavigation(model: model, palette: palette) {
            if session.generation == owner, session.user != nil {
                destination(palette)
                    .foregroundStyle(palette.foreground)
                    .background { palette.canvas.ignoresSafeArea() }
                    .toolbar {
                        ToolbarItem(placement: .navigationBarLeading) {
                            Button("返回通知") { dismiss() }.accessibilityIdentifier("nclr.inbox.back")
                        }
                    }
            }
        }
        .onAppear {
            guard !configured else { return }
            configured = true
            model.configure(gameHome: context.gameHome, resourceHome: context.resourceHome.isEmpty ? nil : context.resourceHome,
                            gameVersion: context.version, initialCategory: NCLRResourceKind.mods.rawValue, route: nil)
        }
        .onChange(of: session.generation) { _ in dismiss() }
    }

    @ViewBuilder private func destination(_ palette: NCLRAccountPalette) -> some View {
        switch target {
        case let .profile(username):
            if let member = NCLRCommunityMember(["username": username]) {
                NCLRProfileView(member: member, model: model, palette: palette)
            } else { Text("该用户不可见。") }
        case let .project(slug):
            project(slug, palette: palette)
        case let .discussion(slug, comment):
            project(slug, palette: palette, tab: .discussion, comment: comment)
        case let .activity(id, comment):
            CommunityDiscussion(slug: id, project: "社区动态", palette: palette, open: model.openProfile,
                                activity: true, comment: comment) {
                InboxLookup(id: id, path: "feed", authenticated: false, parse: NCLRProfileActivity.init) { post in
                    NCLRActivityCard(item: post, showAuthor: true, model: model, palette: palette)
                }
            }
            .padding(.horizontal, 16).padding(.bottom, 6)
            .navigationTitle("动态讨论").navigationBarTitleDisplayMode(.inline)
        case let .feedback(slug, thread):
            if let thread {
                InboxLookup(id: thread, path: "projects/\(slug)/feedback", authenticated: true,
                            parse: CommunityFeedback.init) { item in
                    CommunityFeedbackThread(item: item, project: slug, palette: palette, open: model.openProfile)
                }
            } else {
                project(slug, palette: palette, tab: .feedback)
            }
        }
    }

    private func project(_ slug: String, palette: NCLRAccountPalette, tab: NCLRResourceDetailView.Tab = .details,
                         comment: String? = nil) -> some View {
        let resource = NCLRResource(id: slug, slug: slug, kind: .mods, name: slug, summary: "", author: nil,
            iconURL: nil, projectURL: nil, categoryName: nil, downloads: nil, updatedAt: nil, gameVersions: [])
        return NCLRResourceDetailView(resource: resource, model: model, palette: palette,
            tab: tab, comment: comment, returnToInbox: { dismiss() })
    }
}

private struct InboxLookup<Row: Identifiable, Content: View>: View where Row.ID == String {
    let id: String
    @StateObject private var pages: CommunityPages<Row>
    @ViewBuilder let content: (Row) -> Content

    init(id: String, path: String, authenticated: Bool, parse: @escaping (CommunityJSON) -> Row?,
         @ViewBuilder content: @escaping (Row) -> Content) {
        self.id = id
        self.content = content
        _pages = StateObject(wrappedValue: CommunityPages(path, authenticated: authenticated) { raw, _ in parse(raw) })
    }

    var body: some View {
        Group {
            if let row = pages.items.first(where: { $0.id == id }) {
                content(row)
            } else {
                VStack {
                    if pages.page > 0, !pages.hasMore, !pages.loading, pages.error == nil {
                        Text("该内容已删除或不可见。").font(.subheadline)
                    }
                    CommunityPageFooter(pages: pages, empty: "")
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .task { if pages.page == 0 { await pages.locate(id) } }
    }
}

private struct NCLRResourceNavigation<Content: View>: View {
    @ObservedObject var model: NCLRDownloadCenterModel
    let palette: NCLRAccountPalette
    @ViewBuilder let content: Content
    @ObservedObject private var session = NCLRCommunitySession.shared

    var body: some View {
        navigation
        .tint(palette.accent)
        .onChange(of: session.generation) { _ in
            if let index = model.navigationPath.firstIndex(where: {
                if case .feedback = $0 { return true }
                return false
            }) {
                model.navigationPath.removeSubrange(index...)
            }
        }
        .sheet(item: $model.versionPickerResource) { resource in
            NCLRVersionPickerView(resource: resource, model: model, palette: palette)
        }
        .alert(isPresented: Binding(get: { model.presentationError != nil },
                                    set: { if !$0 { model.presentationError = nil } })) {
            Alert(title: Text("无法安装"),
                  message: Text(model.presentationError ?? "请稍后重试。"),
                  dismissButton: .default(Text("好")))
        }
        .onReceive(NotificationCenter.default.publisher(for: .nclrResourcesDidChange)) { _ in
            model.refreshAssociations()
        }
    }

    @ViewBuilder private var navigation: some View {
        if #available(iOS 16, *) {
            NavigationStack(path: $model.navigationPath) {
                content.navigationDestination(for: NCLRDownloadRoute.self) { route in
                    NCLRDownloadDestination(route: route, model: model, palette: palette)
                }
            }
        } else {
            NavigationView {
                content.modifier(NCLRLegacyDownloadLink(depth: 0, model: model, palette: palette))
            }
            .navigationViewStyle(.stack)
        }
    }
}

private struct NCLRDownloadCenterView: View {
    @ObservedObject var model: NCLRDownloadCenterModel
    let palette: NCLRAccountPalette
    @ObservedObject private var taskStore = NCLRDownloadTaskStore.shared
    @State private var showFilters = false
    @Environment(\.dynamicTypeSize) private var typeSize
    @State private var catalogWidth: CGFloat = 0

    private var inlineTranslation: Bool {
        model.kind == .mods && (catalogWidth < 530 || typeSize >= .xxLarge)
    }

    var body: some View {
        NCLRResourceNavigation(model: model, palette: palette) { browser }
        .sheet(isPresented: $showFilters) {
            NCLRCatalogFilters(model: model, draft: model.criteria).tint(palette.accent)
        }
        .onAppear { model.activate() }
    }

    @ViewBuilder private var browser: some View {
        let title = ToolbarItem(placement: .navigationBarLeading) {
            Text("下载").font(.headline).dynamicTypeSize(...DynamicTypeSize.xxxLarge).fixedSize()
                .accessibilityAddTraits(.isHeader)
        }
        if #available(iOS 27.1, *) {
            resourceBrowser.toolbar { title.sharedBackgroundVisibility(.hidden) }
                .toolbarVerticalBehavior(.disabled)
        } else if #available(iOS 26, *) {
            resourceBrowser.toolbar { title.sharedBackgroundVisibility(.hidden) }
        } else {
            resourceBrowser.toolbar { title }
        }
    }

    private var resourceBrowser: some View {
        NCLRResourceCatalog(model: model, palette: palette, inlineTranslation: inlineTranslation)
        .background {
            GeometryReader { geometry in
                Color.clear.onAppear { catalogWidth = geometry.size.width }
                    .onChange(of: geometry.size.width) { catalogWidth = $0 }
            }
        }
        .background { palette.canvas.ignoresSafeArea() }
        .navigationTitle("下载")
        .navigationBarTitleDisplayMode(.inline)
        .translationToolbar(palette, visible: model.kind == .mods && !inlineTranslation)
        .toolbar {
            ToolbarItem(placement: .principal) {
                Picker("资源类型", selection: Binding(get: { model.kind }, set: model.selectKind)) {
                    ForEach(NCLRResourceKind.allCases) { kind in
                        Text(kind.title).tag(kind)
                    }
                }
                .pickerStyle(.segmented)
            }
            ToolbarItemGroup(placement: .navigationBarTrailing) {
                filterButton
                NavigationLink(destination: NCLRDownloadTasksView(model: model, palette: palette)) {
                    Image(systemName: "arrow.down.to.line.compact")
                }
                .accessibilityLabel("下载任务")
                .tint(palette.foreground)
                .overlay(alignment: .topTrailing) {
                    if taskStore.jobs.contains(where: { !$0.state.isTerminal }) {
                        Circle().fill(palette.accent).frame(width: 7, height: 7)
                            .offset(x: 1, y: -1).accessibilityHidden(true)
                    }
                }
            }
        }
    }

    private var filterButton: some View {
        let count = model.criteria.filterItems.count
        return Button { showFilters = true } label: {
            Image(systemName: count == 0 ? "line.3.horizontal.decrease.circle" : "line.3.horizontal.decrease.circle.fill")
        }
        .tint(count > 0 ? palette.accent : palette.foreground)
        .accessibilityLabel("筛选")
        .accessibilityValue(count == 0 ? "未筛选" : "已应用 \(count) 项")
    }
}

private struct NCLRDownloadDestination: View {
    let route: NCLRDownloadRoute
    @ObservedObject private var session = NCLRCommunitySession.shared
    @ObservedObject var model: NCLRDownloadCenterModel
    let palette: NCLRAccountPalette

    @ViewBuilder var body: some View {
        switch route {
        case let .resource(resource):
            NCLRResourceDetailView(resource: resource, model: model, palette: palette)
        case .feed:
            NCLRCommunityFeed(model: model, palette: palette)
        case let .profile(member):
            NCLRProfileView(member: member, model: model, palette: palette).id(session.generation)
        case let .directory(directory):
            NCLRDirectoryView(directory: directory, model: model, palette: palette)
        case let .feedback(item, project, owner):
            if owner == session.generation, session.user != nil {
                CommunityFeedbackThread(item: item, project: project, palette: palette, open: model.openProfile)
            }
        }
    }
}

// Keep the same back stack on iOS 15, including author → project → maintainer.
private struct NCLRLegacyDownloadLink: ViewModifier {
    let depth: Int
    @ObservedObject var model: NCLRDownloadCenterModel
    let palette: NCLRAccountPalette

    func body(content: Content) -> some View {
        content.background {
            NavigationLink(isActive: Binding(
                get: { model.navigationPath.count > depth },
                set: { active in
                    if !active, model.navigationPath.count > depth {
                        model.navigationPath.removeSubrange(depth...)
                    }
                }
            )) {
                if model.navigationPath.indices.contains(depth) {
                    NCLRDownloadDestination(route: model.navigationPath[depth], model: model, palette: palette)
                        .modifier(NCLRLegacyDownloadLink(depth: depth + 1, model: model, palette: palette))
                }
            } label: { EmptyView() }
            .frame(width: 0, height: 0).hidden()
        }
    }
}

private struct NCLRCatalogFilters: View {
    @ObservedObject var model: NCLRDownloadCenterModel
    @State var draft: NCLRCategoryPreferences
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationView {
            Form {
                Section {
                    Picker("分类", selection: $draft.categoryID) {
                        Text("全部分类").tag(nil as String?)
                        if let id = draft.categoryID, !model.catalog.filters.contains(where: { $0.id == id }) {
                            Text(id).tag(Optional(id))
                        }
                        ForEach(model.catalog.filters) { filter in
                            Text(filter.name).tag(Optional(filter.id))
                        }
                    }
                    if model.kind == .mods {
                        Picker("平台", selection: $draft.platform) {
                            Text("任意平台").tag(nil as String?)
                            ForEach(NCLRCatalogPlatform.allCases, id: \.self) { platform in
                                Text(platform.title).tag(Optional(platform.rawValue))
                            }
                        }
                    } else {
                        Picker("游戏版本", selection: $draft.gameVersion) {
                            Text("全部版本").tag(nil as String?)
                            if let version = draft.gameVersion, !model.catalog.gameVersions.contains(version) {
                                Text(version).tag(Optional(version))
                            }
                            ForEach(model.catalog.gameVersions, id: \.self) { version in
                                Text(version).tag(Optional(version))
                            }
                        }
                    }
                }
                if model.kind == .mods {
                    Section("兼容性") {
                        field("Horizon API", $draft.api)
                        field("NCLR 版本", $draft.nclr)
                        field("游戏版本", $draft.gameVersion)
                    }
                    Section("发布信息") {
                        field("作者用户名", $draft.author)
                        field("标签", $draft.tag)
                        Toggle("限定发布日期", isOn: Binding(
                            get: { draft.since != nil }, set: { draft.since = $0 ? Date() : nil }
                        ))
                        if let since = draft.since {
                            DatePicker("起始日期", selection: Binding(
                                get: { draft.since ?? since }, set: { draft.since = $0 }
                            ), in: ...Date(), displayedComponents: .date)
                        }
                    }
                }
                Button("清除筛选") {
                    draft = NCLRCategoryPreferences(searchText: draft.searchText, sort: draft.sort)
                }
            }
            .navigationTitle("筛选\(model.kind.title)")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("取消") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("应用") { model.apply(draft); dismiss() }
                }
            }
        }
        .navigationViewStyle(.stack)
    }

    private func field(_ name: String, _ value: Binding<String?>) -> some View {
        HStack {
            Text(name)
            TextField("不限", text: Binding(get: { value.wrappedValue ?? "" },
                                         set: { value.wrappedValue = $0.isEmpty ? nil : $0 }))
                .accessibilityLabel(name)
                .multilineTextAlignment(.trailing)
                .textInputAutocapitalization(.never)
                .disableAutocorrection(true)
        }
    }
}

private enum NCLRCatalogPlatform: String, CaseIterable {
    case ios, ipados, macos, linux, windows, android

    var title: String {
        switch self {
        case .ios: "iOS"
        case .ipados: "iPadOS"
        case .macos: "macOS"
        case .linux: "Linux"
        case .windows: "Windows"
        case .android: "Android"
        }
    }
}

private struct NCLRResourceCatalog: View {
    @ObservedObject var model: NCLRDownloadCenterModel
    let palette: NCLRAccountPalette
    let inlineTranslation: Bool
    @AppStorage("NCLRDownloadCenterGrid") private var grid = false
    @Environment(\.dynamicTypeSize) private var typeSize
    @FocusState private var searching: Bool

    var body: some View {
        GeometryReader { geometry in
            let width = geometry.size.width
            let canTile = width >= 480 && typeSize < .xxLarge
            let columns = grid && canTile ? min(3, Int(width / 240)) : 1
            ScrollViewReader { proxy in
                List {
                    tools(width: width, canTile: canTile)
                        .id("catalog-top")
                        .catalogRow()
                    if model.catalog.items.isEmpty {
                        status
                            .catalogRow()
                    } else {
                        results(columns: columns, stacked: columns > 1 || width < 480 || typeSize >= .xxLarge)
                    }
                    if model.catalog.page > 1 || model.catalog.hasMore {
                        pager(compact: false)
                            .frame(maxWidth: .infinity)
                            .padding(.vertical, 8)
                            .catalogRow()
                    }
                }
                .listStyle(.plain)
                .nclrLauncherScrollBackground()
                .refreshable { await model.refreshCurrentPage() }
                .onChange(of: model.catalog.page) { _ in proxy.scrollTo("catalog-top", anchor: .top) }
                .onChange(of: model.kind) { _ in
                    searching = false
                    proxy.scrollTo("catalog-top", anchor: .top)
                }
                .onChange(of: grid) { _ in proxy.scrollTo("catalog-top", anchor: .top) }
                .alert("加载失败", isPresented: Binding(
                    get: { !model.catalog.items.isEmpty && model.catalog.error != nil },
                    set: { if !$0 { model.dismissPageError() } }
                )) {
                    Button("重试") { model.retrySearch() }
                    Button("取消", role: .cancel) {}
                } message: {
                    Text(model.catalog.error ?? "")
                }
            }
        }
    }

    private func tools(width: CGFloat, canTile: Bool) -> some View {
        let compact = inlineTranslation || width < 410 || typeSize >= .xxLarge || (canTile && width < 540)
        return VStack(spacing: 0) {
            HStack(spacing: 8) {
                HStack(spacing: 8) {
                    Image(systemName: "magnifyingglass").font(.system(size: 16))
                        .foregroundStyle(palette.secondary).accessibilityHidden(true)
                    TextField(model.kind == .mods ? "搜索模组、作者或 ID" : "搜索\(model.kind.title)",
                              text: Binding(get: { model.criteria.searchText }, set: model.searchTextChanged))
                        .focused($searching)
                        .textInputAutocapitalization(.never)
                        .disableAutocorrection(true)
                        .submitLabel(.search)
                        .onSubmit { searching = false }
                    if !model.criteria.searchText.isEmpty {
                        Button { model.searchTextChanged("") } label: {
                            Image(systemName: "xmark.circle.fill").font(.system(size: 17))
                                .foregroundStyle(palette.secondary)
                                .frame(width: 44, height: 44)
                                .contentShape(Rectangle())
                        }
                        .accessibilityLabel("清空搜索")
                    }
                }
                .padding(.leading, 12)
                .frame(minHeight: 44)
                .background(palette.surface, in: RoundedRectangle(cornerRadius: 14))
                if inlineTranslation {
                    NCLRTranslationControl(palette: palette, inline: true).fixedSize()
                }
                if model.kind == .mods && !searching {
                    Button { model.navigationPath.append(.feed) } label: {
                        HStack(spacing: 5) {
                            Image(systemName: "bubble.left.and.bubble.right")
                            if width >= 550 && typeSize < .xxLarge {
                                Text(width >= 720 ? "社区动态" : "动态").fontWeight(.medium)
                            }
                        }
                        .padding(.horizontal, 10).frame(minWidth: 44, minHeight: 44)
                        .foregroundStyle(palette.accent)
                        .background(palette.surface, in: RoundedRectangle(cornerRadius: 14))
                    }
                    .fixedSize().accessibilityLabel("社区动态").accessibilityIdentifier("nclr.community.feed")
                }
                sortMenu(compact: compact || (model.kind == .mods && width < 710))
                if canTile && !inlineTranslation && !searching && (model.catalog.page > 1 || model.catalog.hasMore) {
                    pager(compact: true)
                        .background(palette.surface, in: RoundedRectangle(cornerRadius: 14))
                }
                if canTile {
                    HStack(spacing: 0) {
                        layoutButton(false)
                        layoutButton(true)
                    }
                    .background(palette.surface, in: RoundedRectangle(cornerRadius: 14))
                }
            }
            .buttonStyle(.plain)
            .font(.subheadline)
            if !model.criteria.filterItems.isEmpty {
                HStack {
                    Text(filterSummary).font(.footnote).lineLimit(2)
                    Spacer()
                    Button("清除筛选", action: model.clearFilters)
                        .font(.footnote.weight(.semibold))
                        .frame(minHeight: 44).buttonStyle(.borderless)
                }
            }
        }
        .padding(.top, 4)
    }

    private var filterSummary: String {
        let category = model.catalog.filters.first { $0.id == model.criteria.categoryID }
        return model.criteria.filterItems.compactMap { item -> String? in
            guard let value = item.value else { return nil }
            switch item.name {
            case "category": return category?.name ?? value
            case "platform": return NCLRCatalogPlatform(rawValue: value)?.title ?? value
            case "api": return "Horizon " + value
            case "nclr": return "NCLR " + value
            case "game": return "Minecraft " + value
            case "author": return "@" + value
            case "tag": return "#" + value
            case "since": return value + " 起"
            default: return value
            }
        }.joined(separator: " · ")
    }

    private func sortMenu(compact: Bool) -> some View {
        let sort = model.criteria.resolvedSort(for: model.kind)
        return Menu {
            Picker("排序", selection: Binding(get: { model.criteria.resolvedSort(for: model.kind) },
                                             set: model.selectSort)) {
                ForEach(model.availableSorts) { option in
                    Text(sortTitle(option)).tag(option)
                }
            }
        } label: {
            HStack(spacing: 6) {
                Image(systemName: "arrow.up.arrow.down").font(.system(size: 16, weight: .medium))
                if !compact { Text(sortTitle(sort)).fontWeight(.medium).lineLimit(1) }
            }
            .padding(.horizontal, compact ? 0 : 12)
            .frame(minWidth: 44, minHeight: 44)
            .background(palette.surface, in: RoundedRectangle(cornerRadius: 14))
        }
        .fixedSize()
        .accessibilityLabel("排序")
        .accessibilityValue(sortTitle(sort))
    }

    private func sortTitle(_ sort: NCLRResourceSort) -> String {
        if model.kind == .mods && sort == .downloads { return "完整传输最多" }
        return sort.title
    }

    private func layoutButton(_ isGrid: Bool) -> some View {
        Button { grid = isGrid } label: {
            Image(systemName: isGrid ? "square.grid.2x2" : "list.bullet")
                .font(.body.weight(.medium))
                .foregroundStyle(grid == isGrid ? palette.surface : palette.foreground)
                .frame(width: 36, height: 36)
                .background(grid == isGrid ? palette.accent : .clear, in: RoundedRectangle(cornerRadius: 10))
                .frame(width: 44, height: 44)
                .contentShape(Rectangle())
        }
        .accessibilityLabel(isGrid ? "网格视图" : "列表视图")
        .accessibilityAddTraits(grid == isGrid ? .isSelected : [])
    }

    private func pager(compact: Bool) -> some View {
        NCLRCatalogPager(palette: palette, page: model.catalog.page, hasMore: model.catalog.hasMore,
                         isLoading: model.isLoading, compact: compact) { direction in
            searching = false
            model.turnPage(direction)
        }
    }

    private var status: some View {
        VStack(spacing: 12) {
            if model.isLoading {
                NCLRCatalogSkeleton(palette: palette)
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel("正在加载\(model.kind.title)")
            } else if let error = model.catalog.error {
                Text(error).foregroundStyle(.secondary)
                Button("重试", action: model.retrySearch).buttonStyle(.borderedProminent)
            } else {
                Image(systemName: "magnifyingglass").font(.title2).foregroundStyle(.secondary)
                Text("没有符合条件的\(model.kind.title)").font(.headline)
                if !model.criteria.filterItems.isEmpty {
                    Button("清除筛选", action: model.clearFilters).buttonStyle(.bordered)
                }
            }
        }
        .multilineTextAlignment(.center)
        .frame(maxWidth: .infinity).padding(.vertical, 32)
    }

    private func results(columns: Int, stacked: Bool) -> some View {
        let items = model.catalog.items
        return ForEach(Array(stride(from: 0, to: items.count, by: columns)), id: \.self) { start in
            HStack(spacing: 10) {
                ForEach(items[start..<min(start + columns, items.count)]) { resource in
                    NCLRResourceRow(
                        resource: resource, installedText: model.installedSummary(for: resource),
                        stacked: stacked, palette: palette,
                        onAuthor: { member in
                            searching = false
                            model.navigationPath.append(.profile(member))
                        },
                        onOpen: { searching = false; model.openResource(resource) },
                        onDownload: { searching = false; model.showVersions(for: resource) }
                    )
                }
                ForEach(0..<max(0, start + columns - items.count), id: \.self) { _ in
                    Color.clear.frame(maxWidth: .infinity)
                }
            }
            .catalogRow()
        }
    }
}

private struct NCLRCatalogSkeleton: View {
    let palette: NCLRAccountPalette
    @State private var shimmer = false
    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            ForEach(0..<3) { index in
                VStack(alignment: .leading, spacing: 10) {
                    skeletonLine(width: index == 1 ? 0.62 : 0.48, height: 17)
                    skeletonLine(width: 0.94, height: 12)
                    skeletonLine(width: index == 2 ? 0.72 : 0.84, height: 12)
                    HStack(spacing: 8) {
                        skeletonLine(width: 0.22, height: 18)
                        skeletonLine(width: 0.26, height: 18)
                        Spacer(minLength: 0)
                    }
                }
                .padding(16).frame(maxWidth: .infinity, minHeight: 112, alignment: .leading)
                .background(palette.surface, in: RoundedRectangle(cornerRadius: 18, style: .continuous))
            }
        }
        .frame(maxWidth: .infinity).onAppear { shimmer = true }
        .accessibilityIdentifier("nclr.catalog.skeleton")
    }
    private func skeletonLine(width: CGFloat, height: CGFloat) -> some View {
        GeometryReader { geometry in
            Capsule().fill(palette.foreground.opacity(0.075)).overlay {
                GeometryReader { shine in
                    Capsule().fill(LinearGradient(colors: [.clear, .white.opacity(0.25), .clear], startPoint: .leading, endPoint: .trailing))
                        .frame(width: shine.size.width * 0.42)
                        .offset(x: shimmer ? shine.size.width : -shine.size.width * 0.42)
                }.clipped()
            }.frame(width: geometry.size.width * width, height: height)
        }.frame(height: height).animation(.easeInOut(duration: 1.65).repeatForever(autoreverses: false), value: shimmer)
    }
}

private extension View {
    func catalogRow() -> some View {
        listRowInsets(EdgeInsets(top: 5, leading: 14, bottom: 5, trailing: 14))
            .listRowSeparator(.hidden)
            .listRowBackground(Color.clear)
    }
}

private struct NCLRCatalogPager: View {
    let palette: NCLRAccountPalette
    let page: Int
    let hasMore: Bool
    let isLoading: Bool
    let compact: Bool
    let turn: (Int) -> Void
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        HStack(spacing: compact ? 0 : 16) {
            pageButton(-1, compact: compact)
            ZStack {
                Text("\(page)").monospacedDigit().font(.subheadline.weight(.semibold))
                    .accessibilityLabel("第 \(page) 页")
                    .opacity(isLoading ? 0 : 1)
                if isLoading { ProgressView().accessibilityLabel("正在加载") }
            }
            .frame(minWidth: 32, minHeight: 32)
            .background(palette.accent.opacity(0.12), in: Capsule())
            .foregroundStyle(palette.accent)
            pageButton(1, compact: compact)
        }
        .disabled(isLoading)
        .buttonStyle(.borderless)
    }

    private func pageButton(_ direction: Int, compact: Bool) -> some View {
        let back = direction < 0
        let label = back ? "上一页" : "下一页"
        let showText = !compact && !typeSize.isAccessibilitySize
        return Button {
            turn(direction)
        } label: {
            HStack(spacing: 6) {
                if showText && !back { Text(label) }
                Image(systemName: back ? "chevron.left" : "chevron.right")
                    .font(.system(size: 15, weight: .semibold))
                if showText && back { Text(label) }
            }
            .font(.subheadline.weight(.semibold))
            .padding(.horizontal, showText ? 14 : 0)
            .frame(minWidth: 44, minHeight: 44)
            .background(compact ? Color.clear : palette.surface, in: RoundedRectangle(cornerRadius: 14))
            .contentShape(Rectangle())
        }
        .accessibilityLabel(label)
        .disabled(back ? page == 1 : !hasMore)
    }
}

private struct NCLRResourceRow: View {
    let resource: NCLRResource
    let installedText: String?
    let stacked: Bool
    let palette: NCLRAccountPalette
    let onAuthor: ((NCLRCommunityMember) -> Void)?
    let onOpen: () -> Void
    let onDownload: () -> Void
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        ZStack(alignment: stacked ? .topTrailing : .trailing) {
            if stacked {
                VStack(alignment: .leading, spacing: 9) {
                    HStack(spacing: 10) {
                        NCLRResourceIcon(resource: resource, size: 44).allowsHitTesting(false)
                        VStack(alignment: .leading, spacing: 2) { identity }
                    }
                    .padding(.trailing, 50)
                    Group { summary }.allowsHitTesting(false)
                    stackedMetadata.frame(maxHeight: .infinity, alignment: .bottom).allowsHitTesting(false)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            } else {
                HStack(spacing: 14) {
                    NCLRResourceIcon(resource: resource, size: 56).allowsHitTesting(false)
                    VStack(alignment: .leading, spacing: 5) {
                        HStack(alignment: .firstTextBaseline, spacing: 8) { identity }
                        Group { summary }.allowsHitTesting(false)
                        inlineMetadata.allowsHitTesting(false)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .padding(.trailing, 52)
            }
            Button(action: onDownload) {
                Image(systemName: "arrow.down.to.line")
                    .font(.system(size: 17, weight: .semibold))
                    .foregroundStyle(palette.accent)
                    .frame(width: 38, height: 38)
                    .background(palette.accent.opacity(0.12), in: Circle())
                    .frame(width: 44, height: 44)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("选择版本并安装 \(resource.name)")
        }
        .padding(14)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background {
            // The project, publisher and download are independent controls.
            Button(action: onOpen) {
                RoundedRectangle(cornerRadius: 18, style: .continuous).fill(palette.surface)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("查看 \(resource.name) 详情")
            .accessibilitySortPriority(1)
        }
    }

    @ViewBuilder private var inlineMetadata: some View {
        if #available(iOS 16, *), hasBadges {
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 10) {
                    HStack(spacing: 6) { badgeItems }.fixedSize()
                    stats
                }
                stackedMetadata
            }
        } else {
            HStack(spacing: 10) {
                if hasBadges { badges }
                stats
            }
        }
    }

    @ViewBuilder private var identity: some View {
        Text(resource.name).font(stacked ? .subheadline.weight(.semibold) : .headline)
            .foregroundStyle(palette.foreground)
            .lineLimit(typeSize.isAccessibilitySize ? nil : 2)
            .fixedSize(horizontal: false, vertical: true)
            .layoutPriority(1)
            .allowsHitTesting(false).accessibilityHidden(true)
        if let member = resource.publisher, let onAuthor {
            Button { onAuthor(member) } label: {
                HStack(spacing: 4) {
                    Image(systemName: "person.crop.circle").accessibilityHidden(true)
                    Text(member.name).lineLimit(typeSize.isAccessibilitySize ? nil : 1)
                    Image(systemName: "chevron.right").font(.caption2.weight(.bold)).accessibilityHidden(true)
                }
                .font(.footnote.weight(.medium))
                .foregroundStyle(palette.accent)
                .frame(minWidth: stacked ? 44 : 100, minHeight: 44)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .layoutPriority(2)
            .padding(.vertical, stacked ? -8 : -10)
            .accessibilityLabel("查看 \(member.name) 的主页")
        } else if resource.publisher == nil, let author = resource.author {
            Text(author).font(.caption).foregroundStyle(palette.secondary).lineLimit(1).allowsHitTesting(false)
        }
    }

    @ViewBuilder private var summary: some View {
        if !resource.summary.isEmpty {
            NCLRProjectText(resource).font(.subheadline).foregroundStyle(palette.foreground.opacity(0.82))
                .lineLimit(typeSize.isAccessibilitySize ? nil : 2)
        }
        if let installedText {
            Text(installedText).font(.caption.weight(.semibold)).foregroundStyle(palette.accent)
        }
    }

    private var hasBadges: Bool { resource.isHorizonOfficial != nil || !resource.platforms.isEmpty }

    private var stackedMetadata: some View {
        VStack(alignment: .leading, spacing: 9) {
            if hasBadges { badges }
            stats
        }
    }

    @ViewBuilder private var badges: some View {
        if typeSize.isAccessibilitySize {
            VStack(alignment: .leading, spacing: 5) { badgeItems }
        } else if #available(iOS 16, *) {
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 6) { badgeItems }.fixedSize(horizontal: true, vertical: false)
                VStack(alignment: .leading, spacing: 5) { badgeItems }
            }
        } else {
            HStack(spacing: 6) { badgeItems }
        }
    }

    @ViewBuilder private var badgeItems: some View {
        if let official = resource.isHorizonOfficial {
            HStack(spacing: 4) {
                Image(systemName: official ? "checkmark.seal.fill" : "person.2.fill")
                    .accessibilityHidden(true)
                Text(official ? "Horizon 官方" : "社区模组")
            }
            .font(.caption.weight(.semibold))
            .foregroundStyle(official ? palette.surface : palette.foreground)
            .padding(.horizontal, 7).padding(.vertical, 3)
            .background(official ? palette.accent : Color.indigo.opacity(0.16), in: Capsule())
        }
        if !resource.platforms.isEmpty {
            let names = resource.platforms.map { NCLRCatalogPlatform(rawValue: $0)?.title ?? $0 }
            Text(names.joined(separator: " · "))
                .font(.caption.weight(.medium))
                .foregroundStyle(palette.foreground.opacity(0.8))
                .padding(.horizontal, 7).padding(.vertical, 3)
                .background(palette.foreground.opacity(0.07), in: Capsule())
        }
    }

    @ViewBuilder private var stats: some View {
        if typeSize.isAccessibilitySize {
            VStack(alignment: .leading, spacing: 6) { statItems }
                .font(.caption).foregroundStyle(palette.secondary)
        } else {
            HStack(spacing: 10) { statItems }
                .font(.caption).foregroundStyle(palette.secondary)
                .lineLimit(1)
        }
    }

    @ViewBuilder private var statItems: some View {
        if let updated = resource.updatedAt {
            let date = localizedDate(updated, compact: true)
            Text(date).accessibilityLabel("更新于 \(date)")
        }
        if !typeSize.isAccessibilitySize { Spacer(minLength: 0) }
        if let count = resource.downloads {
            HStack(spacing: 3) { Image(systemName: "arrow.down"); Text(downloadCount(count)) }
                .accessibilityElement(children: .combine)
                .accessibilityLabel(resource.kind == .mods ? "完整传输 \(count) 次" : "下载 \(count) 次")
        }
        if resource.kind == .mods, let count = resource.likes {
            NCLRProjectLikeStat(id: resource.id, count: count)
        }
        if let count = resource.favorites {
            HStack(spacing: 3) { Image(systemName: "bookmark"); Text(downloadCount(count)) }
                .accessibilityElement(children: .combine)
                .accessibilityLabel("收藏 \(count) 次")
        }
    }
}

private struct NCLRProjectLikeStat: View {
    let id: String
    let count: Int
    @ObservedObject private var session = NCLRCommunitySession.shared

    var body: some View {
        let path = NCLRCommunitySession.Interaction.like(.project, id).path
        let total = session.likeCounts[path] ?? count
        HStack(spacing: 3) {
            Image(systemName: session.likes.contains(path) ? "heart.fill" : "heart")
                .foregroundStyle(session.likes.contains(path) ? Color.pink : Color.secondary)
            Text(downloadCount(Int64(total)))
        }
        .accessibilityElement(children: .combine)
        .accessibilityLabel("模组获赞 \(total) 次")
        .task(id: session.generation) { await session.loadInteractions() }
    }
}

private struct NCLRResourceIcon: View {
    let resource: NCLRResource
    let size: CGFloat

    var body: some View {
        Group {
            if resource.kind == .mods {
                CommunityImage(url: resource.iconURL) { fallback }
            } else if let url = resource.iconURL {
                AsyncImage(url: url) { phase in
                    if let image = phase.image { image.resizable().scaledToFill() }
                    else { fallback }
                }
            } else {
                fallback
            }
        }
        .frame(width: size, height: size)
        .background(Color(uiColor: .tertiarySystemBackground))
        .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
        .accessibilityHidden(true)
    }

    private var fallback: some View {
        Image(systemName: resource.kind == .mods ? "shippingbox.fill"
            : (resource.kind == .shaders ? "sun.max.fill" : "square.grid.2x2.fill"))
            .font(.system(size: size * 0.38, weight: .medium))
            .foregroundStyle(.secondary)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

private struct NCLRDownloadTasksView: View {
    @ObservedObject var model: NCLRDownloadCenterModel
    let palette: NCLRAccountPalette
    @ObservedObject private var taskStore = NCLRDownloadTaskStore.shared

    var body: some View {
        List {
            Section {
                Button {
                    Task { await model.checkUpdates() }
                } label: {
                    HStack {
                        Label("检查已安装资源更新", systemImage: "arrow.clockwise")
                        Spacer()
                        if model.isCheckingUpdates { ProgressView() }
                    }
                }
                .disabled(model.isCheckingUpdates)
                .listRowBackground(palette.surface)
                if let message = model.updateCheckMessage {
                    Text(message).font(.footnote).foregroundStyle(.secondary)
                        .listRowBackground(palette.surface)
                }
            }

            if taskStore.jobs.isEmpty {
                Text("没有下载任务。")
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, alignment: .center)
                    .padding(.vertical, 30)
                    .listRowSeparator(.hidden)
                    .listRowBackground(palette.canvas)
            }

            ForEach(taskStore.jobs) { job in
                VStack(alignment: .leading, spacing: 8) {
                    HStack(alignment: .firstTextBaseline) {
                        Text(job.title).font(.headline).lineLimit(2)
                        Spacer(minLength: 8)
                        Text(job.state.title).font(.caption).foregroundStyle(.secondary)
                    }
                    Text("\(job.version) · \(job.source == .community ? "NCLR 社区" : "Modrinth")")
                        .font(.subheadline).foregroundStyle(.secondary)
                    if job.state == .downloading {
                        ProgressView(value: job.progress)
                        HStack {
                            Text("\(byteCount(job.bytesReceived)) / \(byteCount(job.totalBytes))")
                            Spacer()
                            Text("\(byteCount(Int64(job.bytesPerSecond)))/s")
                        }.font(.caption).foregroundStyle(.secondary)
                    }
                    if let error = job.error, !error.isEmpty {
                        Text(error).font(.footnote).foregroundStyle(.red)
                    }
                    HStack {
                        Spacer()
                        if job.state == .downloading || job.state == .queued {
                            Button("取消", role: .destructive) { taskStore.cancel(job) }
                                .buttonStyle(.bordered)
                        } else if job.state == .failed || job.state == .cancelled {
                            Button("重试") { taskStore.retry(job) }.buttonStyle(.borderedProminent)
                        }
                        if job.state.isTerminal {
                            Button("移除") { taskStore.remove(job) }.buttonStyle(.bordered)
                        }
                    }
                }
                .padding(.vertical, 5)
                .listRowBackground(palette.surface)
            }
        }
        .listStyle(.insetGrouped)
        .nclrLauncherScrollBackground()
        .background { palette.canvas.ignoresSafeArea() }
        .navigationTitle("下载任务")
        .navigationBarTitleDisplayMode(.inline)
    }
}

// MARK: - Community profiles

private struct NCLRMemberAvatar: View {
    let member: NCLRCommunityMember
    let size: CGFloat
    let palette: NCLRAccountPalette

    var body: some View {
        CommunityAvatar(name: member.name, url: member.avatar, size: size, palette: palette)
    }
}

private struct NCLRMemberRow: View {
    let member: NCLRCommunityMember
    let role: String?
    @ObservedObject var model: NCLRDownloadCenterModel
    let palette: NCLRAccountPalette
    var showsProfileBackdrop = false
    @Environment(\.dynamicTypeSize) private var typeSize
    @State private var resolvedProfile: NCLRCommunityProfile?
    @State private var backdrop: UIImage?

    private var shown: NCLRCommunityMember {
        guard showsProfileBackdrop, let resolvedProfile, !resolvedProfile.isPrivate else { return member }
        return resolvedProfile.member
    }

    private var showsBackdrop: Bool {
        showsProfileBackdrop && backdrop != nil
    }

    private var actionColor: Color {
        showsBackdrop ? Color(red: 0.56, green: 0.96, blue: 0.84) : palette.accent
    }

    var body: some View {
        let person = shown
        Button { model.navigationPath.append(.profile(person)) } label: {
            HStack(spacing: 12) {
                NCLRMemberAvatar(member: person, size: 38, palette: palette)
                VStack(alignment: .leading, spacing: 2) {
                    Text(person.name).font(.subheadline.weight(.semibold))
                        .foregroundStyle(showsBackdrop ? Color.white : palette.foreground)
                    if person.name != person.username || role == nil {
                        Text("@\(person.username)").font(.caption)
                            .foregroundStyle(showsBackdrop ? Color.white.opacity(0.78) : palette.secondary)
                    }
                    if typeSize.isAccessibilitySize, let role {
                        Text(role).font(.caption).foregroundStyle(actionColor)
                    }
                }
                Spacer(minLength: 4)
                if let role, !typeSize.isAccessibilitySize {
                    Text(role).font(.footnote.weight(.medium)).foregroundStyle(actionColor)
                }
                Image(systemName: "chevron.right").font(.caption.weight(.semibold))
                    .foregroundStyle(actionColor)
                    .accessibilityHidden(true)
            }
            .foregroundStyle(palette.accent)
            .padding(.horizontal, 14).padding(.vertical, 10)
            .background {
                if showsProfileBackdrop {
                    ZStack {
                        palette.surface
                        if let backdrop {
                            GeometryReader { geometry in
                                Image(uiImage: backdrop).resizable().scaledToFill()
                                    .frame(width: geometry.size.width, height: geometry.size.height)
                            }
                            .clipped()
                            LinearGradient(
                                colors: [Color.black.opacity(0.58), Color.black.opacity(0.70)],
                                startPoint: .leading, endPoint: .trailing
                            )
                        }
                    }
                    .accessibilityHidden(true)
                }
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityHint("查看作者主页")
        // Project payloads identify the author but omit profile artwork. Resolve
        // the public profile so this row matches the author's own homepage.
        .task(id: member) {
            resolvedProfile = nil
            backdrop = nil
            guard showsProfileBackdrop else { return }
            let session = NCLRCommunitySession.shared
            guard let result = try? await session.publicProfile(member.username),
                  let profile = try? NCLRCommunityProfile(result.json, username: member.username),
                  !profile.isPrivate, !Task.isCancelled else { return }
            resolvedProfile = profile
            guard let cover = profile.background,
                  let data = try? await session.publicImage(cover),
                  let image = UIImage(data: data), !Task.isCancelled else { return }
            backdrop = image
        }
    }
}

private struct NCLRProfileBanner: View {
    let profile: NCLRCommunityProfile
    let palette: NCLRAccountPalette
    let compact: Bool
    let open: (NCLRCommunityDirectory) -> Void
    @Environment(\.dynamicTypeSize) private var typeSize

    @State private var expanded = false

    var body: some View {
        VStack(alignment: .leading, spacing: 11) {
            HStack(spacing: 14) {
                NCLRMemberAvatar(member: profile.member, size: compact ? 48 : 60, palette: palette)
                VStack(alignment: .leading, spacing: 5) {
                    HStack(spacing: 7) {
                        Text(profile.member.name).font(.title2.bold()).lineLimit(typeSize.isAccessibilitySize ? nil : 2)
                            .accessibilityAddTraits(.isHeader)
                        if profile.developer {
                            HStack(spacing: 4) {
                                Image(systemName: "hammer.fill")
                                Text("开发者")
                            }.font(.caption2.weight(.medium)).padding(.horizontal, 7).padding(.vertical, 3)
                                .foregroundStyle(Color(red: 0.72, green: 1, blue: 0.89))
                                .background(.white.opacity(0.12), in: Capsule()).fixedSize()
                        }
                    }
                    HStack(spacing: 6) {
                        Text("@\(profile.member.username)").lineLimit(1)
                        if let joined = profile.joined {
                            Text("· \(localizedDate(joined)) 加入").lineLimit(1).minimumScaleFactor(0.8)
                        }
                    }.font(.footnote).foregroundStyle(.white.opacity(0.86))
                }
                Spacer(minLength: 0)
                if !compact && !profile.isPrivate { statistics }
            }
            if compact && !profile.isPrivate { statistics }
            if let bio = profile.bio {
                NCLRMarkdownText(bio).font(.subheadline).foregroundStyle(.white.opacity(0.94))
                    .lineLimit(expanded || bio.count < 85 && !bio.contains("\n") ? nil : 3)
                if bio.count >= 85 || bio.contains("\n") {
                    Button(expanded ? "收起简介" : "展开简介") { expanded.toggle() }
                        .font(.footnote.weight(.medium)).buttonStyle(.plain).frame(minHeight: 36)
                }
            }
        }
        .foregroundStyle(.white)
        .padding(.horizontal, compact ? 14 : 18).padding(.vertical, 15)
        .background {
            LinearGradient(colors: [Color(red: 0.025, green: 0.13, blue: 0.13),
                                    Color(red: 0.04, green: 0.31, blue: 0.29),
                                    Color(red: 0.08, green: 0.39, blue: 0.37)],
                           startPoint: .bottomLeading, endPoint: .topTrailing)
                .overlay {
                    if let cover = profile.background {
                        GeometryReader { geometry in
                            CommunityImage(url: cover) { Color.clear }
                                .frame(width: geometry.size.width, height: geometry.size.height)
                                .overlay(Color.black.opacity(0.60))
                        }
                    } else {
                        Image(systemName: "cube.transparent")
                            .font(.system(size: 166, weight: .ultraLight))
                            .foregroundStyle(.white.opacity(0.08))
                            .rotationEffect(.degrees(-14)).offset(x: 18, y: 10)
                    }
                }
                .accessibilityHidden(true)
        }
        .clipShape(RoundedRectangle(cornerRadius: 20, style: .continuous))
    }

    private var statistics: some View {
        VStack(spacing: 8) {
            HStack(spacing: 0) {
                peopleButton("粉丝", count: profile.followers, directory: .followers(profile.member.username))
                Rectangle().fill(.white.opacity(0.25)).frame(width: 1, height: 28)
                peopleButton("关注", count: profile.following, directory: .following(profile.member.username))
            }
        }
        .frame(maxWidth: compact ? .infinity : 150)
    }

    private func peopleButton(_ label: String, count: Int, directory: NCLRCommunityDirectory) -> some View {
        Button { open(directory) } label: {
            VStack(spacing: 2) {
                Text("\(count)").font(.title3.weight(.bold)).monospacedDigit()
                HStack(spacing: 4) {
                    Text(label).font(.caption.weight(.medium))
                    Image(systemName: "chevron.right").font(.caption2.weight(.bold)).accessibilityHidden(true)
                }
            }
            .frame(maxWidth: .infinity, minHeight: 44)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel("\(label) \(count) 人")
    }
}

private struct NCLRCommunityStatus: View {
    let message: String
    var symbol = "shippingbox"
    var retry: (() -> Void)?

    var body: some View {
        VStack(spacing: 10) {
            Image(systemName: retry == nil ? symbol : "exclamationmark.triangle").font(.title2)
                .accessibilityHidden(true)
            Text(message).font(.subheadline).multilineTextAlignment(.center)
            if let retry { Button("重新加载", action: retry).buttonStyle(.borderedProminent) }
        }
        .foregroundStyle(.secondary)
        .frame(maxWidth: .infinity).padding(.vertical, 24)
    }
}

private struct NCLRCommunityFeed: View {
    @ObservedObject var model: NCLRDownloadCenterModel
    let palette: NCLRAccountPalette
    @ObservedObject private var session = NCLRCommunitySession.shared
    @StateObject private var posts = CommunityPages<NCLRProfileActivity>("feed", authenticated: false) { raw, _ in
        NCLRProfileActivity(raw)
    }

    var body: some View {
        List {
            ForEach(posts.items) { item in
                NCLRActivityCard(item: item, showAuthor: true, model: model, palette: palette).catalogRow()
            }
            CommunityPageFooter(pages: posts, empty: "暂无公开动态").catalogRow()
        }
        .listStyle(.plain).nclrLauncherScrollBackground()
        .background { palette.canvas.ignoresSafeArea() }
        .navigationBarHidden(false)
        .navigationTitle("社区动态").navigationBarTitleDisplayMode(.inline)
        .task { if posts.page == 0 { await posts.load() } }
        .refreshable {
            await posts.load()
            await session.loadInteractions(force: true)
        }
    }
}

private struct NCLRActivityCard: View {
    let item: NCLRProfileActivity
    let showAuthor: Bool
    @ObservedObject var model: NCLRDownloadCenterModel
    let palette: NCLRAccountPalette

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 9) {
                if showAuthor, let author = item.author {
                    Button { model.navigationPath.append(.profile(author)) } label: {
                        HStack(spacing: 9) {
                            NCLRMemberAvatar(member: author, size: 34, palette: palette)
                            Text(author.name).font(.subheadline.weight(.semibold)).lineLimit(1)
                        }.frame(minHeight: 44).contentShape(Rectangle())
                    }.buttonStyle(.plain).accessibilityIdentifier("nclr.community.feed.author." + item.id)
                }
                Text(item.title).font(.caption.weight(.medium)).foregroundStyle(palette.accent)
                    .padding(.horizontal, 8).padding(.vertical, 4)
                    .background(palette.accent.opacity(0.11), in: Capsule())
                Spacer(minLength: 0)
                Text(localizedDate(item.date, compact: true)).font(.caption).foregroundStyle(palette.secondary)
            }
            if let body = item.body { NCLRMarkdownText(body).font(.subheadline) }
            HStack(spacing: 8) {
                if let project = item.project {
                    Button { model.openResource(project) } label: {
                        HStack(spacing: 6) {
                            Image(systemName: "shippingbox")
                            Text(project.name).lineLimit(1)
                            if let version = item.version { Text(version).font(.caption).lineLimit(1) }
                            Image(systemName: "chevron.right").font(.caption2)
                        }
                        .font(.subheadline.weight(.medium)).foregroundStyle(palette.accent)
                        .frame(minHeight: 44).contentShape(Rectangle())
                    }.buttonStyle(.plain).accessibilityIdentifier("nclr.community.feed.project." + item.id)
                }
                Spacer(minLength: 0)
                CommunityLikeButton(kind: .post, id: item.id, count: item.likes, palette: palette)
            }
        }
        .foregroundStyle(palette.foreground)
        .padding(.horizontal, 14).padding(.top, 10).padding(.bottom, 4)
        .background(palette.surface, in: RoundedRectangle(cornerRadius: 16))
    }
}

private struct NCLRProfileView: View {
    enum Tab { case projects, activity, collections, favorites }
    let member: NCLRCommunityMember
    @ObservedObject var model: NCLRDownloadCenterModel
    let palette: NCLRAccountPalette
    @ObservedObject private var session = NCLRCommunitySession.shared
    @Environment(\.dynamicTypeSize) private var typeSize
    @State private var profile: NCLRCommunityProfile?
    @State private var error: String?
    @State private var cached = false
    @State private var attempt = 0
    @State private var tab = Tab.projects
    @State private var page = 1
    @State private var editing = false
    @StateObject private var library = CommunityPages<NCLRResource>("me/library") { raw, _ in
        NCLRResourceParsing.communityResource(raw, kind: .mods)
    }
    private let pageSize = 24
    private var own: Bool { session.user?.username == member.username }

    var body: some View {
        GeometryReader { geometry in
            let compact = geometry.size.width < 490 || typeSize >= .xxLarge
            ScrollViewReader { proxy in
                List {
                    if let profile {
                        NCLRProfileBanner(profile: profile, palette: palette, compact: compact) {
                            model.navigationPath.append(.directory($0))
                        }.id("profile-top").catalogRow()
                        if cached {
                            Label("正在显示缓存内容", systemImage: "wifi.slash").font(.footnote).catalogRow()
                        }
                        if profile.isPrivate {
                            NCLRCommunityStatus(message: own ? "你的社区主页已隐藏" : "该用户已隐藏个人资料",
                                                symbol: "lock").catalogRow()
                            if own { favorites }
                        } else {
                            HStack(spacing: 10) {
                                tabs
                                if !compact && tab == .projects && profile.projects.count > pageSize {
                                    pager(profile, compact: true)
                                }
                            }.catalogRow()
                            switch tab {
                            case .projects: works(profile, compact: compact)
                            case .activity: activity(profile)
                            case .collections: collections(profile)
                            case .favorites: if own { favorites }
                            }
                        }
                    } else if let error {
                        NCLRCommunityStatus(message: error, retry: { attempt += 1 }).catalogRow()
                    } else {
                        ProgressView("正在加载社区主页…").frame(maxWidth: .infinity).padding(36).catalogRow()
                    }
                }
                .listStyle(.plain).nclrLauncherScrollBackground()
                .onChange(of: page) { _ in proxy.scrollTo("profile-top", anchor: .top) }
                .refreshable {
                    attempt += 1
                    await session.loadInteractions(force: true)
                }
            }
        }
        .background { palette.canvas.ignoresSafeArea() }
        .navigationBarHidden(false)
        .navigationTitle(own ? "我的社区主页" : "社区主页").navigationBarTitleDisplayMode(.inline)
        .translationToolbar(palette, visible: tab == .projects || tab == .favorites)
        .toolbar {
            ToolbarItemGroup(placement: .navigationBarTrailing) {
                if own {
                    Button("编辑资料") { editing = true }.accessibilityIdentifier("nclr.community.edit")
                } else if profile?.isPrivate == false {
                    CommunityInteractionButton(action: .follow(member.username), palette: palette, changed: { _ in
                        attempt += 1
                    }) { following in
                        HStack(spacing: 4) {
                            Image(systemName: following ? "checkmark" : "plus")
                            Text(following ? "已关注" : "关注")
                        }.font(.subheadline.weight(.semibold)).fixedSize()
                    }.accessibilityIdentifier("nclr.community.follow")
                }
                if let url = member.website {
                    Link(destination: url) { Image(systemName: "safari") }.accessibilityLabel("在官网查看主页")
                }
            }
        }
        .task(id: own && (tab == .favorites || profile?.isPrivate == true)) {
            if own && (tab == .favorites || profile?.isPrivate == true) { await library.load() }
        }
        .onChange(of: session.favorites) { _ in
            if own && (tab == .favorites || profile?.isPrivate == true) { Task { await library.load() } }
        }
        .sheet(isPresented: $editing, onDismiss: { attempt += 1 }) {
            if let user = session.user, own { CommunityEditView(user: user, palette: palette) }
        }
        .task(id: attempt) {
            error = nil
            do {
                let result = try await session.publicProfile(member.username)
                try Task.checkCancellation()
                profile = try NCLRCommunityProfile(result.json, username: member.username)
                cached = result.cached
                if let profile, page > 1 && (page - 1) * pageSize >= profile.projects.count { page = 1 }
            } catch {
                if !Task.isCancelled {
                    self.error = error.localizedDescription
                    profile = nil
                }
            }
        }
    }

    private var tabs: some View {
        Picker("主页内容", selection: $tab) {
            Text("作品").tag(Tab.projects)
            Text("合集").tag(Tab.collections)
            Text("动态").tag(Tab.activity)
            if own { Text("收藏").tag(Tab.favorites) }
        }
        .pickerStyle(.segmented)
        .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
        .frame(minHeight: 36)
    }

    @ViewBuilder private var favorites: some View {
        if profile?.isPrivate == true { Text("我的收藏").font(.headline).catalogRow() }
        ForEach(library.items) { project in projectRow(project).catalogRow() }
        CommunityPageFooter(pages: library, empty: "还没有收藏模组").catalogRow()
    }

    private func projectRow(_ project: NCLRResource) -> some View {
        Button { model.openResource(project) } label: {
            HStack(spacing: 12) {
                NCLRResourceIcon(resource: project, size: 44)
                VStack(alignment: .leading, spacing: 4) {
                    Text(project.name).font(.headline).lineLimit(1)
                    NCLRProjectText(project).font(.footnote).lineLimit(2).foregroundStyle(palette.secondary)
                }
                Spacer(minLength: 3)
                Image(systemName: "chevron.right").font(.footnote.bold()).foregroundStyle(palette.secondary)
            }.padding(.horizontal, 15).padding(.vertical, 10).frame(minHeight: 70)
                .communityPanel(palette).contentShape(Rectangle())
        }.buttonStyle(.plain).accessibilityIdentifier("nclr.community.project." + project.slug)
            .contextMenu {
                Button { model.showVersions(for: project) } label: { Label("选择版本", systemImage: "arrow.down") }
            }
    }

    @ViewBuilder private func works(_ profile: NCLRCommunityProfile, compact: Bool) -> some View {
        let start = (page - 1) * pageSize
        if profile.projects.isEmpty {
            NCLRCommunityStatus(message: "还没有公开模组").catalogRow()
        }
        ForEach(profile.projects.dropFirst(start).prefix(pageSize)) { project in projectRow(project).catalogRow() }
        if profile.projects.count > pageSize {
            pager(profile, compact: compact).frame(maxWidth: .infinity).catalogRow()
        }
    }

    private func pager(_ profile: NCLRCommunityProfile, compact: Bool) -> some View {
        NCLRCatalogPager(palette: palette, page: page, hasMore: page * pageSize < profile.projects.count,
                         isLoading: false, compact: compact) { direction in
            page += direction
        }
    }

    @ViewBuilder private func activity(_ profile: NCLRCommunityProfile) -> some View {
        if profile.activity.isEmpty {
            NCLRCommunityStatus(message: "暂无公开动态", symbol: "clock").catalogRow()
        }
        ForEach(profile.activity) { item in
            NCLRActivityCard(item: item, showAuthor: false, model: model, palette: palette).catalogRow()
        }
    }

    @ViewBuilder private func collections(_ profile: NCLRCommunityProfile) -> some View {
        if profile.collections.isEmpty {
            NCLRCommunityStatus(message: "暂无公开合集", symbol: "square.stack").catalogRow()
        }
        ForEach(profile.collections) { collection in
            Button { model.navigationPath.append(.directory(.collection(collection))) } label: {
                HStack(spacing: 12) {
                    CommunityImage(url: collection.cover) {
                        Image(systemName: "square.stack").foregroundStyle(palette.accent)
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                    }
                    .frame(width: 64, height: 52)
                    .background(palette.accent.opacity(0.10))
                    .clipShape(RoundedRectangle(cornerRadius: 10)).accessibilityHidden(true)
                    VStack(alignment: .leading, spacing: 4) {
                        Text(collection.name).font(.headline)
                        if let summary = collection.summary {
                            Text(summary).font(.subheadline).foregroundStyle(.secondary)
                        }
                    }
                    Spacer()
                    Image(systemName: "chevron.right").font(.footnote).foregroundStyle(palette.accent)
                        .accessibilityHidden(true)
                }
                .padding(12).background(palette.surface, in: RoundedRectangle(cornerRadius: 16))
                .contentShape(Rectangle())
            }.buttonStyle(.plain).catalogRow()
        }
    }
}

private struct NCLRDirectoryView: View {
    let directory: NCLRCommunityDirectory
    @ObservedObject var model: NCLRDownloadCenterModel
    let palette: NCLRAccountPalette
    @Environment(\.dynamicTypeSize) private var typeSize
    @State private var content: NCLRCommunityDirectory.Page?
    @State private var page = 1
    @State private var error: String?
    @State private var attempt = 0

    private var showsTranslation: Bool {
        if case .collection = directory { return true }
        return false
    }

    var body: some View {
        GeometryReader { geometry in
            let compact = geometry.size.width < 480 || typeSize >= .xxLarge
            List {
                if let content {
                    ForEach(content.members) { member in
                        NCLRMemberRow(member: member, role: nil, model: model, palette: palette)
                            .background(palette.surface, in: RoundedRectangle(cornerRadius: 16)).catalogRow()
                    }
                    ForEach(content.projects) { project in
                        NCLRResourceRow(resource: project, installedText: model.installedSummary(for: project),
                                        stacked: compact, palette: palette,
                                        onAuthor: { model.navigationPath.append(.profile($0)) },
                                        onOpen: { model.openResource(project) },
                                        onDownload: { model.showVersions(for: project) }).catalogRow()
                    }
                    if content.members.isEmpty && content.projects.isEmpty {
                        NCLRCommunityStatus(message: emptyMessage).catalogRow()
                    }
                    if page > 1 || content.hasMore {
                        NCLRCatalogPager(palette: palette, page: page, hasMore: content.hasMore,
                                         isLoading: false, compact: compact) { direction in
                            self.content = nil
                            page += direction
                            attempt += 1
                        }.frame(maxWidth: .infinity).catalogRow()
                    }
                } else if let error {
                    NCLRCommunityStatus(message: error, retry: { attempt += 1 }).catalogRow()
                    if page > 1 {
                        Button("上一页") { page -= 1; attempt += 1 }.buttonStyle(.bordered).catalogRow()
                    }
                } else {
                    ProgressView("正在加载…").frame(maxWidth: .infinity).padding(36).catalogRow()
                }
            }
            .id(page)
            .listStyle(.plain).nclrLauncherScrollBackground()
        }
        .background { palette.canvas.ignoresSafeArea() }
        .navigationTitle(directory.title).navigationBarTitleDisplayMode(.inline)
        .translationToolbar(palette, visible: showsTranslation)
        .task(id: attempt) {
            guard content == nil else { return }
            error = nil
            do {
                let response = try await directory.load(page: page)
                if !Task.isCancelled { content = response }
            } catch {
                if !Task.isCancelled { self.error = error.localizedDescription }
            }
        }
    }

    private var emptyMessage: String {
        switch directory {
        case .followers: "还没有粉丝"
        case .following: "还没有关注其他用户"
        case .collection: "这个合集还没有公开模组"
        }
    }
}

private struct NCLRResourceDetailView: View {
    let resource: NCLRResource
    @ObservedObject var model: NCLRDownloadCenterModel
    let palette: NCLRAccountPalette
    @State private var confirmationVersion: NCLRResourceVersion?
    @State private var showingConfirmation = false

    @ObservedObject private var session = NCLRCommunitySession.shared
    @Environment(\.dismiss) private var dismiss
    @State private var tab = Tab.details
    enum Tab { case details, discussion, feedback }
    private let comment: String?
    private let returnToInbox: (() -> Void)?

    init(resource: NCLRResource, model: NCLRDownloadCenterModel, palette: NCLRAccountPalette,
         tab: Tab = .details, comment: String? = nil, returnToInbox: (() -> Void)? = nil) {
        self.resource = resource
        self.model = model
        self.palette = palette
        _tab = State(initialValue: tab)
        self.comment = comment
        self.returnToInbox = returnToInbox
    }

    private var project: NCLRResource { model.detail(for: resource)?.resource ?? resource }

    var body: some View {
        Group {
            if resource.kind == .mods {
                GeometryReader { geometry in
                    VStack(spacing: 0) {
                        let compact = geometry.size.width < 480
                        projectHeader(compact: compact)
                        HStack(spacing: 8) {
                            Picker("模组页面", selection: $tab) {
                                Text("详情").tag(Tab.details)
                                Text("讨论").tag(Tab.discussion)
                                Text("反馈").tag(Tab.feedback)
                            }.pickerStyle(.segmented)
                            if compact && tab == .details {
                                NCLRTranslationControl(palette: palette, inline: true).fixedSize()
                            }
                        }.padding(.horizontal, 16).padding(.bottom, 10)
                        switch tab {
                        case .details: content
                        case .discussion:
                            CommunityDiscussion(slug: resource.slug, project: project.name, palette: palette, open: model.openProfile, comment: comment)
                                .id(session.generation).padding(.horizontal, 16).padding(.bottom, 6)
                        case .feedback:
                            CommunityFeedbackList(slug: resource.slug, project: project.name, palette: palette) { item in
                                model.navigationPath.append(.feedback(item, project.name, session.generation))
                            }.id(session.generation).padding(.horizontal, 16).padding(.bottom, 6)
                        }
                    }
                }
                .frame(maxWidth: 860).frame(maxWidth: .infinity).foregroundStyle(palette.foreground)
                .navigationBarHidden(true)
            } else {
                content.navigationTitle(resource.name).navigationBarTitleDisplayMode(.inline)
                    .toolbar { ToolbarItem(placement: .navigationBarTrailing) { tasks } }
            }
        }
        .background { palette.canvas.ignoresSafeArea() }
        .task(id: session.generation) {
            let cached = model.detail(for: resource) != nil
            let revision = session.reactionRevision
            // Revalidate project metadata when detail opens so a changed
            // content-addressed URL replaces the previous cached artwork.
            await model.loadDetails(for: resource, retry: cached)
            guard resource.kind == .mods, !Task.isCancelled else { return }
            if let count = project.likes {
                session.refreshProjectCount(project.id, total: count, since: revision)
            }
        }
        .confirmationDialog("确认下载并安装？", isPresented: $showingConfirmation,
                            titleVisibility: .visible) {
            if let version = confirmationVersion {
                Button(resource.kind == .mods ? "确认安装" : "下载并安装") {
                    model.startInstall(version, for: resource)
                }
            }
            Button("取消", role: .cancel) { confirmationVersion = nil }
        } message: {
            if let version = confirmationVersion {
                Text(confirmationText(version))
            }
        }
    }

    private func projectHeader(compact: Bool) -> some View {
        HStack(spacing: compact ? 5 : 10) {
            Button { if let returnToInbox { returnToInbox() } else { dismiss() } } label: {
                Image(systemName: "chevron.left").font(.headline).frame(width: 44, height: 44)
                    .background(palette.surface, in: Circle())
            }.accessibilityLabel("返回").accessibilityIdentifier("nclr.community.back")
            if !compact { NCLRResourceIcon(resource: project, size: 42) }
            VStack(alignment: .leading, spacing: 2) {
                Text(project.name).font(.headline).lineLimit(1).minimumScaleFactor(0.8)
                    .accessibilityAddTraits(.isHeader)
                if !compact { Text("NCLR 模组社区").font(.caption).foregroundStyle(palette.secondary).lineLimit(1) }
            }.layoutPriority(0.5)
            Spacer(minLength: 0)
            if !compact && tab == .details { NCLRTranslationControl(palette: palette, inline: true).fixedSize() }
            if UUID(uuidString: project.id) != nil {
                if let count = project.likes {
                    CommunityLikeButton(kind: .project, id: project.id, count: count, palette: palette)
                }
                CommunityInteractionButton(action: .favorite(resource.slug, project.id), palette: palette) { saved in
                    Image(systemName: saved ? "bookmark.fill" : "bookmark").font(.headline)
                        .foregroundStyle(saved ? palette.accent : palette.foreground)
                        .frame(width: 44, height: 44).background(palette.surface, in: Circle())
                        .accessibilityLabel(saved ? "取消收藏" : "收藏")
                }.accessibilityIdentifier("nclr.community.favorite")
            }
            tasks.frame(width: 44, height: 44).background(palette.surface, in: Circle())
        }.buttonStyle(.plain).padding(.horizontal, compact ? 10 : 16).frame(minHeight: 64)
    }

    private var tasks: some View {
        NavigationLink(destination: NCLRDownloadTasksView(model: model, palette: palette).navigationBarHidden(false)) {
            Image(systemName: "arrow.down.to.line.compact").frame(width: 42, height: 42)
        }.accessibilityLabel("下载任务").tint(palette.foreground).contentShape(Rectangle())
    }

    @ViewBuilder private var content: some View {
        Group {
            if let details = model.detail(for: resource) {
                detailContent(details)
            } else if model.detailLoading.contains(resource.id) {
                ProgressView("正在加载详情…")
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                VStack(spacing: 12) {
                    Text(model.detailError(for: resource) ?? "无法加载资源详情。")
                        .foregroundStyle(.secondary).multilineTextAlignment(.center)
                    Button("重试") { Task { await model.loadDetails(for: resource, retry: true) } }
                        .buttonStyle(.borderedProminent)
                }
                .padding(24).frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
    }

    @ViewBuilder
    private func detailContent(_ details: NCLRResourceDetails) -> some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                if resource.kind != .mods {
                    HStack(spacing: 14) {
                        NCLRResourceIcon(resource: details.resource, size: 64)
                        VStack(alignment: .leading, spacing: 5) {
                            Text(details.resource.name).font(.title2.weight(.bold))
                            Text(details.sourceName).font(.subheadline).foregroundStyle(.secondary)
                            if details.resource.publisher == nil, let author = details.resource.author {
                                Text(author).font(.subheadline).foregroundStyle(.secondary)
                            }
                            if let downloads = details.resource.downloads {
                                Label("\(downloadCount(downloads)) 次下载", systemImage: "arrow.down")
                                    .font(.caption).foregroundStyle(.secondary)
                            }
                        }
                    }
                }

                if details.resource.publisher != nil || !details.maintainers.isEmpty {
                    VStack(spacing: 0) {
                        if let publisher = details.resource.publisher {
                            NCLRMemberRow(member: publisher, role: "发布者", model: model, palette: palette,
                                          showsProfileBackdrop: true)
                        }
                        ForEach(details.maintainers) { member in
                            Divider().overlay(Color.gray.opacity(0.4)).padding(.leading, 62)
                            NCLRMemberRow(member: member, role: "维护者", model: model, palette: palette,
                                          showsProfileBackdrop: true)
                        }
                    }
                    .background(palette.surface, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
                    .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
                }

                if !details.resource.summary.isEmpty {
                    NCLRProjectText(details.resource).font(.body)
                }

                if resource.kind == .mods { versions(details) }

                if !details.gallery.isEmpty {
                    ScrollView(.horizontal, showsIndicators: false) {
                        HStack(spacing: 10) {
                            ForEach(Array(details.gallery.enumerated()), id: \.offset) { _, url in
                                galleryImage(url)
                                .frame(width: 240, height: 140)
                                .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
                            }
                        }
                    }
                    .accessibilityLabel("项目截图")
                }

                VStack(alignment: .leading, spacing: 8) {
                    if resource.kind == .mods, let downloads = details.resource.downloads {
                        NCLRMetadataLine(title: "下载次数", value: downloadCount(downloads))
                    }
                    if !details.credits.isEmpty {
                        NCLRMetadataLine(title: "项目署名", value: details.credits.joined(separator: "、"))
                    }
                    if let category = details.resource.categoryName {
                        NCLRMetadataLine(title: "分类", value: category)
                    }
                    if let license = details.license, !license.isEmpty {
                        NCLRMetadataLine(title: "许可证", value: license)
                    }
                    if let updated = details.resource.updatedAt {
                        NCLRMetadataLine(title: "最近更新", value: localizedDate(updated))
                    }
                    if !details.resource.gameVersions.isEmpty {
                        NCLRMetadataLine(title: "游戏版本", value: details.resource.gameVersions.joined(separator: ", "))
                    }
                    if !details.dependencies.isEmpty {
                        NCLRMetadataLine(title: "依赖", value: details.dependencies.joined(separator: ", "))
                    }
                    if let projectURL = details.resource.projectURL {
                        Link(destination: projectURL) {
                            Label("原项目页面", systemImage: "arrow.up.right.square")
                        }
                        .padding(.top, 2)
                    }
                }

                if !details.description.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                    VStack(alignment: .leading, spacing: 8) {
                        Text("项目介绍").font(.headline)
                        NCLRProjectText(details.resource, description: details.description)
                    }
                }

                if resource.kind != .mods { versions(details) }
            }
            .frame(maxWidth: 820, alignment: .leading)
            .padding(.horizontal, 18)
            .padding(.vertical, resource.kind == .mods ? 4 : 16)
            .frame(maxWidth: .infinity, alignment: .top)
        }
    }

    private func versions(_ details: NCLRResourceDetails) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(resource.kind == .mods ? "可用版本" : "版本").font(.headline)
            if details.versions.isEmpty {
                Text("当前来源没有可用版本。").foregroundStyle(.secondary)
            }
            ForEach(details.versions) { version in
                versionRow(version)
            }
        }
    }

    @ViewBuilder private func galleryImage(_ url: URL) -> some View {
        if NCLRLauncherCache.isCommunityImageURL(url) {
            CommunityImage(url: url) {
                RoundedRectangle(cornerRadius: 12)
                    .fill(Color(uiColor: .tertiarySystemBackground))
                    .overlay { ProgressView() }
            }
        } else {
            AsyncImage(url: url) { phase in
                if let image = phase.image {
                    image.resizable().scaledToFill()
                } else {
                    RoundedRectangle(cornerRadius: 12)
                        .fill(Color(uiColor: .tertiarySystemBackground))
                        .overlay { ProgressView() }
                }
            }
        }
    }

    @ViewBuilder private func versionRow(_ version: NCLRResourceVersion) -> some View {
        if resource.kind == .mods {
            communityVersion(version)
        } else {
            otherVersion(version)
        }
    }

    private func communityVersion(_ version: NCLRResourceVersion) -> some View {
        VStack(alignment: .leading, spacing: 7) {
            HStack(spacing: 12) {
                Image(systemName: "shippingbox.fill").font(.title2).foregroundStyle(palette.accent)
                    .frame(width: 42, height: 42).background(palette.accent.opacity(0.1), in: RoundedRectangle(cornerRadius: 12))
                VStack(alignment: .leading, spacing: 4) {
                    HStack {
                        Text(version.version).font(.headline).lineLimit(2)
                        if version.name != version.version { Text(version.name).communityBadge(palette.accent).lineLimit(2) }
                    }
                    let fields = [version.gameVersions.joined(separator: ", "),
                                  version.platformNames.map { $0 == "ios" ? "iOS" : ($0 == "ipados" ? "iPadOS" : $0) }
                                    .joined(separator: " / "),
                                  version.fileSize > 0 ? byteCount(version.fileSize) : "",
                                  version.publishedAt.map { localizedDate($0, compact: true) } ?? ""]
                    Text(fields.filter { !$0.isEmpty }.joined(separator: " · "))
                        .font(.footnote).foregroundStyle(palette.secondary)
                }
                Spacer(minLength: 4)
                Button {
                    confirmationVersion = version
                    showingConfirmation = true
                } label: {
                    Label("安装", systemImage: "arrow.down").communityButton(palette, prominent: true).fixedSize()
                }.buttonStyle(.plain).disabled(!version.available).accessibilityLabel("安装版本 \(version.version)")
            }
            if let warning = modVersionWarning(version) {
                Text(warning).font(.caption).foregroundStyle(.orange)
            }
            if !version.dependencies.isEmpty {
                Text("依赖：\(version.dependencies.joined(separator: ", "))").font(.caption).foregroundStyle(palette.secondary)
            }
            if let changelog = version.changelog, !changelog.isEmpty { NCLRMarkdownText(changelog).font(.footnote) }
        }.padding(.horizontal, 14).padding(.vertical, 12).frame(maxWidth: .infinity, alignment: .leading)
            .communityPanel(palette)
    }

    private func otherVersion(_ version: NCLRResourceVersion) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(alignment: .top) {
                VStack(alignment: .leading, spacing: 4) {
                    Text(version.name).font(.subheadline.weight(.semibold))
                    Text(version.version).font(.caption).foregroundStyle(.secondary)
                }
                Spacer(minLength: 8)
                Button("安装") {
                    confirmationVersion = version
                    showingConfirmation = true
                }
                .buttonStyle(.borderedProminent)
                .disabled(!version.available)
                .accessibilityLabel("安装版本 \(version.version)")
            }
            HStack(spacing: 10) {
                if version.fileSize > 0 { Text(byteCount(version.fileSize)) }
                if let date = version.publishedAt { Text(localizedDate(date)) }
            }
            .font(.caption).foregroundStyle(.secondary)
            Text(compatibilityDescription(version, currentGame: model.gameVersion))
                .font(.caption).foregroundStyle(.secondary)
            if !version.gameVersions.isEmpty {
                Text("游戏版本：\(version.gameVersions.joined(separator: ", "))")
                    .font(.caption).foregroundStyle(.secondary)
            }
            if !version.dependencies.isEmpty {
                Text("依赖：\(version.dependencies.joined(separator: ", "))")
                    .font(.caption).foregroundStyle(.secondary)
            }
            if let changelog = version.changelog, !changelog.isEmpty {
                NCLRMarkdownText(changelog).font(.footnote)
            }
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(palette.surface, in: RoundedRectangle(cornerRadius: 12))
    }

    private func confirmationText(_ version: NCLRResourceVersion) -> String {
        var lines = ["\(version.version) · \(byteCount(version.fileSize))"]
        if resource.kind != .mods {
            lines.append(compatibilityDescription(version, currentGame: model.gameVersion))
        }
        if !version.dependencies.isEmpty { lines.append("依赖：\(version.dependencies.joined(separator: ", "))") }
        if resource.kind == .mods, let installed = model.association(for: resource) {
            lines.append("将由现有安装器更新 \(installed.version)，并在写入前重新检查签名和撤销状态。")
        }
        return lines.joined(separator: "\n")
    }
}

private struct NCLRVersionPickerView: View {
    let resource: NCLRResource
    @ObservedObject var model: NCLRDownloadCenterModel
    let palette: NCLRAccountPalette
    @Environment(\.dismiss) private var dismiss
    @State private var confirmationVersion: NCLRResourceVersion?
    @State private var showingConfirmation = false

    private var details: NCLRResourceDetails? { model.detail(for: resource) }

    var body: some View {
        NavigationView {
            Group {
                if let details {
                    List { ForEach(details.versions) { version in versionRow(version) } }
                        .listStyle(.plain)
                        .nclrLauncherScrollBackground()
                } else if model.detailLoading.contains(resource.id) {
                    ProgressView("正在读取版本…")
                } else {
                    VStack(spacing: 12) {
                        Text(model.detailError(for: resource) ?? "无法读取版本列表。")
                            .foregroundStyle(.secondary)
                        Button("重试") { Task { await model.loadDetails(for: resource, retry: true) } }
                    }
                    .padding()
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background { palette.canvas.ignoresSafeArea() }
            .navigationTitle("选择版本")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .navigationBarLeading) {
                    Button("关闭") { dismiss() }
                        .tint(palette.foreground)
                }
            }
        }
        .navigationViewStyle(StackNavigationViewStyle())
        .task { await model.loadDetails(for: resource) }
        .confirmationDialog("确认下载并安装？", isPresented: $showingConfirmation,
                            titleVisibility: .visible) {
            if let version = confirmationVersion {
                Button(resource.kind == .mods ? "确认安装" : "下载并安装") {
                    model.startInstall(version, for: resource)
                    dismiss()
                }
            }
            Button("取消", role: .cancel) { confirmationVersion = nil }
        } message: {
            if let version = confirmationVersion {
                let summary = "\(resource.name) · \(version.version)\n\(byteCount(version.fileSize))"
                Text(resource.kind == .mods ? summary
                     : "\(summary)\n\(compatibilityDescription(version, currentGame: model.gameVersion))")
            }
        }
    }

    private func versionRow(_ version: NCLRResourceVersion) -> some View {
        let isPreferred = model.preferredVersionID(for: resource) == version.id
        let sizeText = byteCount(version.fileSize)
        let choose = {
            confirmationVersion = version
            showingConfirmation = true
        }
        return Button(action: choose) {
            VStack(alignment: .leading, spacing: 5) {
                HStack {
                    Text(version.name).font(.headline)
                    Spacer()
                    if isPreferred {
                        Text("推荐").font(.caption.weight(.semibold)).foregroundStyle(palette.accent)
                    }
                }
                Text("\(version.version) · \(sizeText)")
                    .font(.subheadline).foregroundStyle(.secondary)
                if resource.kind == .mods {
                    if let warning = modVersionWarning(version) {
                        Text(warning).font(.caption).foregroundStyle(.orange)
                    }
                } else {
                    Text(compatibilityDescription(version, currentGame: model.gameVersion))
                        .font(.caption).foregroundStyle(.secondary)
                }
            }
            .padding(.vertical, 4)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(!version.available)
        .listRowBackground(palette.surface)
    }
}

private struct NCLRMetadataLine: View {
    let title: String
    let value: String
    var body: some View {
        HStack(alignment: .top, spacing: 8) {
            Text(title).foregroundStyle(.secondary).frame(width: 84, alignment: .leading)
            Text(value).textSelection(.enabled)
        }
        .font(.subheadline)
    }
}

private struct NCLRMarkdownText: View {
    let markdown: String
    let translations: [String: String]

    init(_ markdown: String, translations: [String: String] = [:]) {
        self.markdown = markdown
        self.translations = translations
    }

    var body: some View {
        Text(safeAttributedString(markdown, translations: translations))
            .frame(maxWidth: .infinity, alignment: .leading)
            .textSelection(.enabled)
    }
}

private func safeAttributedString(_ markdown: String, translations: [String: String] = [:]) -> AttributedString {
    guard var value = try? AttributedString(markdown: markdown,
        options: .init(interpretedSyntax: .inlineOnlyPreservingWhitespace)) else {
        return AttributedString(markdown)
    }
    for run in value.runs {
        if let link = run.link, link.scheme?.lowercased() != "https" {
            value[run.range].link = nil
        }
    }
    guard !translations.isEmpty else { return value }

    // Map the website's prose nodes onto the original attributed runs. Insert
    // translations as literal text so they cannot introduce links or formatting.
    var output = AttributedString()
    for run in value.runs {
        let original = value[run.range]
        if run.inlinePresentationIntent?.contains(.code) == true {
            output.append(AttributedString(original))
            continue
        }
        // The server keeps soft line breaks within paragraphs. A single run
        // can also contain several paragraphs, headings and list items.
        let replacement = String(original.characters).components(separatedBy: "\n\n").map { paragraph in
            let trimmed = paragraph.trimmingCharacters(in: .whitespacesAndNewlines)
            if let translated = translations[trimmed], let range = paragraph.range(of: trimmed) {
                return paragraph.replacingCharacters(in: range, with: translated)
            }
            return paragraph.components(separatedBy: "\n").map { line in
                let prefix = line.range(of: #"^\s*(?:>\s*)*(?:(?:#{1,6}|[-*+]|\d+[.)])\s+)?"#,
                                        options: .regularExpression)
                let prose = line[(prefix?.upperBound ?? line.startIndex)...].trimmingCharacters(in: .whitespaces)
                guard let translated = translations[prose], let range = line.range(of: prose) else { return line }
                return line.replacingCharacters(in: range, with: translated)
            }.joined(separator: "\n")
        }.joined(separator: "\n\n")
        output.append(AttributedString(replacement, attributes: run.attributes))
    }
    return output
}

private let modTargetVersions = NCLRModTargetVersions()

private func modVersionWarning(_ version: NCLRResourceVersion) -> String? {
    let nclr = Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String
    let game = modTargetVersions["game"] as? String
    let api = modTargetVersions["api"] as? String
    let apiMismatch = api.map { current in
        version.apiVersion.map { $0 != current } ?? false
    } ?? false
    let gameMismatch = game.map { !version.gameVersions.isEmpty && !version.gameVersions.contains($0) } ?? false
    let nclrMismatch = nclr.map { !version.nclrVersions.isEmpty && !version.nclrVersions.contains($0) } ?? false
    return apiMismatch || gameMismatch || nclrMismatch ? "版本不一致，可能不兼容" : nil
}

private func compatibilityDescription(_ version: NCLRResourceVersion, currentGame: String) -> String {
    if version.gameVersions.isEmpty {
        return "Minecraft 兼容性未知；NCLR 兼容性未验证。"
    }
    if version.gameVersions.contains(currentGame) {
        return "来源声明支持 Minecraft \(currentGame)；NCLR 兼容性仍以实际运行结果为准。"
    }
    return "来源未声明支持当前 Minecraft \(currentGame)；仍可查看并自行确认安装。"
}

private func byteCount(_ bytes: Int64) -> String {
    ByteCountFormatter.string(fromByteCount: max(0, bytes), countStyle: .file)
}

private func downloadCount(_ count: Int64) -> String {
    NumberFormatter.localizedString(from: NSNumber(value: count), number: .decimal)
}

private let fractionalTimestamp: ISO8601DateFormatter = {
    let formatter = ISO8601DateFormatter()
    formatter.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
    return formatter
}()

private let standardTimestamp = ISO8601DateFormatter()

private func localizedDate(_ value: String, compact: Bool = false) -> String {
    guard let date = fractionalTimestamp.date(from: value) ?? standardTimestamp.date(from: value) else { return value }
    return date.formatted(date: compact ? .numeric : .abbreviated, time: .omitted)
}
