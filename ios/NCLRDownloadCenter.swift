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

    var id: String { rawValue }
    var title: String {
        switch self {
        case .downloads: "下载量"
        case .popular: "热门"
        case .updated: "最近更新"
        case .newest: "最新发布"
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
        configuration.urlCache = URLCache(memoryCapacity: 16 * 1024 * 1024,
                                          diskCapacity: 96 * 1024 * 1024)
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
            downloads: (raw["downloadRequests"] as? NSNumber)?.int64Value,
            updatedAt: string(raw["updatedAt"]),
            gameVersions: []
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

@MainActor
private protocol NCLRResourceProvider {
    func search(kind: NCLRResourceKind, query: String, category: String?,
                gameVersion: String?, sort: NCLRResourceSort, page: Int) async throws -> NCLRResourcePage
    func details(for resource: NCLRResource, gameVersion: String?) async throws -> NCLRResourceDetails
}

@MainActor
private final class NCLRCommunityProvider: NCLRResourceProvider {
    private static var cachedFilters: [NCLRResourceFilter] = []
    private static var filtersUpdatedAt = Date.distantPast
    func search(kind: NCLRResourceKind, query: String, category: String?,
                gameVersion: String?, sort: NCLRResourceSort, page: Int) async throws -> NCLRResourcePage {
        var components = URLComponents(url: NCLRResourceParsing.communityURL("projects")!, resolvingAgainstBaseURL: false)!
        var items = [URLQueryItem(name: "page", value: String(page + 1)),
                     URLQueryItem(name: "limit", value: "24"),
                     URLQueryItem(name: "sort", value: sort == .updated ? "updated" : "downloads")]
        if !query.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            items.append(URLQueryItem(name: "q", value: query))
        }
        if let category { items.append(URLQueryItem(name: "category", value: category)) }
        if let gameVersion { items.append(URLQueryItem(name: "game", value: gameVersion)) }
        components.queryItems = items
        guard let url = components.url else { throw NCLRAPIError.invalidURL }
        async let response = NCLRHTTPClient.get(url, source: .community)
        let rawPage = try await response
        guard let body = rawPage as? [String: Any] else { throw NCLRAPIError.invalidResponse }
        let filters = try await Self.categoryFilters()
        let values = NCLRResourceParsing.objects(body["items"])
        return NCLRResourcePage(
            items: values.compactMap { NCLRResourceParsing.communityResource($0, kind: .mods) },
            hasMore: (body["hasMore"] as? Bool) ?? false,
            filters: filters,
            gameVersions: ["26.4.1", "26.3"]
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
            id: resource.id, slug: resource.slug, kind: .mods,
            name: NCLRResourceParsing.string(project["name"]) ?? resource.name,
            summary: NCLRResourceParsing.string(project["summary"]) ?? resource.summary,
            author: NCLRResourceParsing.strings(project["authors"]).first ?? resource.author,
            iconURL: NCLRResourceParsing.communityMediaURL(project["icon"]),
            projectURL: NCLRResourceParsing.url(project["sourceUrl"])
                ?? URL(string: "https://nclauncher.top/mods/project/\(resource.slug)"),
            categoryName: NCLRResourceParsing.string(project["category"]) ?? resource.categoryName,
            downloads: (project["downloadRequests"] as? NSNumber)?.int64Value ?? resource.downloads,
            updatedAt: NCLRResourceParsing.string(project["updatedAt"]) ?? resource.updatedAt,
            gameVersions: Array(Set(versions.flatMap(\.gameVersions))).sorted()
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
            dependencies: dependencies, sourceName: "NCLR 模组社区")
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

    func search(kind: NCLRResourceKind, query: String, category: String?,
                gameVersion: String?, sort: NCLRResourceSort, page: Int) async throws -> NCLRResourcePage {
        guard let type = kind.modrinthProjectType else { throw NCLRAPIError.invalidProjectType }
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
            URLQueryItem(name: "offset", value: String(page * 20))
        ]
        guard let url = components.url else { throw NCLRAPIError.invalidURL }
        async let searchResponse = NCLRHTTPClient.get(url, source: .modrinth)
        let options = try await loadOptions(for: type)
        let rawSearch = try await searchResponse
        guard let body = rawSearch as? [String: Any] else { throw NCLRAPIError.invalidResponse }
        let hits = NCLRResourceParsing.objects(body["hits"])
            .compactMap { NCLRResourceParsing.modrinthResource($0, kind: kind) }
        let offset = (body["offset"] as? NSNumber)?.intValue ?? page * 20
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
        case .popular: "follows"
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
        guard let documents = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask).first else {
            return "missing"
        }
        return installScope(source: source, gameHome: gameHome, resourceHome: resourceHome,
                            documents: documents.path)
    }

    // Background jobs must use their original engine and instance, even after a switch.
    static func installScope(source: NCLRResourceSource, gameHome: String, resourceHome: String?,
                             documents: String) -> String {
        let docs = documents
        let game = gameHome
        let versions = (game as NSString).deletingLastPathComponent
        let root = (versions as NSString).deletingLastPathComponent
        let modern = root == docs + "/NCLR-26.4.1"
        guard (modern || root == docs), (versions as NSString).lastPathComponent == "version",
              !(game as NSString).lastPathComponent.hasPrefix("."),
              let identifier = try? String(contentsOfFile: game + "/.nclr-instance-id", encoding: .utf8),
              UUID(uuidString: identifier) != nil else { return "missing" }
        if source != .community, let resourceHome, resourceHome != game {
            guard resourceHome == root else { return "missing" }
            return modern ? "26.4.1:shared" : "shared"
        }
        return modern ? "26.4.1:" + identifier : identifier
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

    func stagePath(id: String, source: NCLRResourceSource, gameHome: String) -> URL {
        var root = source == .community ? communityStagingRoot : stagingRoot
        if source == .community && URL(fileURLWithPath: gameHome).deletingLastPathComponent().deletingLastPathComponent().lastPathComponent == "NCLR-26.4.1" {
            root = communityStagingRoot.deletingLastPathComponent().deletingLastPathComponent()
                .appendingPathComponent("nclr-mod-community-26.4.1/staging", isDirectory: true)
            try? fileManager.createDirectory(at: root, withIntermediateDirectories: true)
        }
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
                  job.source != .community || (target != "shared" && target != "26.4.1:shared") else {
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
            hashAlgorithm: "sha256", hash: selection.sha256, installedAt: Date(), updateVersionID: nil, scope: job.installScope)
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
                installedAt: Date(), updateVersionID: nil, scope: job.installScope)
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

private struct NCLRCategoryPreferences: Codable {
    var searchText = ""
    var categoryID: String?
    var gameVersion: String?
    var sort: NCLRResourceSort = .downloads
    var lastVisibleID: String?
}

private struct NCLRSearchCache {
    var items: [NCLRResource] = []
    var page = 0
    var hasMore = true
    var loaded = false
    var filters: [NCLRResourceFilter] = []
    var gameVersions: [String] = []
    var error: String?
}

@MainActor
private final class NCLRDownloadCenterModel: ObservableObject {
    private func scope(for source: NCLRResourceSource) -> String {
        NCLRInstalledCatalog.scope(source: source, gameHome: gameHome, resourceHome: resourceHome)
    }

    @Published private(set) var kind: NCLRResourceKind = .mods
    @Published private(set) var items: [NCLRResource] = []
    @Published private(set) var filters: [NCLRResourceFilter] = []
    @Published private(set) var gameVersions: [String] = ["26.3"]
    @Published private(set) var isLoading = false
    @Published private(set) var hasMore = true
    @Published private(set) var errorMessage: String?
    @Published private(set) var details: [String: NCLRResourceDetails] = [:]
    @Published private(set) var detailLoading = Set<String>()
    @Published private(set) var detailErrors: [String: String] = [:]
    @Published private(set) var updateVersions: [String: NCLRResourceVersion] = [:]
    @Published private(set) var updateCheckMessage: String?
    @Published private(set) var isCheckingUpdates = false
    @Published var versionPickerResource: NCLRResource?
    @Published var routeResource: NCLRResource?
    @Published var routeToken = UUID()
    @Published var presentationError: String?
    @Published private(set) var associationRevision = 0

    var searchText = ""
    var categoryID: String?
    var gameVersionFilter: String?
    var sort: NCLRResourceSort = .downloads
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
        for kind in NCLRResourceKind.allCases {
            searches[kind] = NCLRSearchCache()
        }
        loadPreferences(for: kind)
    }

    func configure(gameHome: String, resourceHome: String?, gameVersion: String, initialCategory: Int,
                   route: [String: Any]?) {
        self.gameHome = gameHome
        self.resourceHome = resourceHome
        self.gameVersion = gameVersion.isEmpty ? "26.3" : gameVersion
        if let initialKind = NCLRResourceKind(rawValue: initialCategory) {
            kind = initialKind
        }
        loadPreferences(for: kind)
        restoreSearch(for: kind)
        routeResource = nil
        if let route, let id = route["id"] as? String, !id.isEmpty {
            let resource = NCLRResource(
                id: id, slug: id, kind: .mods, name: id, summary: "",
                author: nil, iconURL: nil, projectURL: nil, categoryName: nil,
                downloads: nil, updatedAt: nil, gameVersions: [])
            routeResource = resource
            preferredVersions[id] = route["version"] as? String
            routeToken = UUID()
        }
    }

    func activate() {
        if searches[kind]?.loaded == true {
            restoreSearch(for: kind)
        } else {
            scheduleSearch(immediate: true)
        }
        if shouldCheckUpdates { Task { await checkUpdates() } }
    }

    private var updateCheckKey: String {
        "NCLRDownloadCenterLastUpdateCheck." + scope(for: .community) + "." + scope(for: .modrinth)
    }

    private var shouldCheckUpdates: Bool {
        guard !NCLRInstalledCatalog.all().isEmpty else { return false }
        let stored = UserDefaults.standard.object(forKey: updateCheckKey) as? Date
        return stored == nil || Date().timeIntervalSince(stored!) > 6 * 60 * 60
    }

    func searchTextChanged(_ value: String) {
        searchText = value
        savePreferences(for: kind)
        scheduleSearch(immediate: false)
    }

    func selectKind(_ value: NCLRResourceKind) {
        guard kind != value else { return }
        searchTask?.cancel()
        searchGeneration += 1
        savePreferences(for: kind)
        kind = value
        loadPreferences(for: value)
        restoreSearch(for: value)
        if searches[value]?.loaded != true { scheduleSearch(immediate: true) }
    }

    func selectFilter(_ value: String?) {
        categoryID = value
        savePreferences(for: kind)
        scheduleSearch(immediate: true)
    }

    func selectGameVersion(_ value: String?) {
        gameVersionFilter = value
        savePreferences(for: kind)
        scheduleSearch(immediate: true)
    }

    func selectSort(_ value: NCLRResourceSort) {
        sort = value
        savePreferences(for: kind)
        scheduleSearch(immediate: true)
    }

    func rememberVisible(_ resource: NCLRResource) {
        guard resource.kind == kind else { return }
        var value = preferences[kind] ?? NCLRCategoryPreferences()
        value.lastVisibleID = resource.id
        preferences[kind] = value
        persistPreferences()
    }

    var lastVisibleID: String? { preferences[kind]?.lastVisibleID }
    var supportsPopularSort: Bool { kind != .mods }
    var availableSorts: [NCLRResourceSort] {
        kind == .mods ? [.downloads, .updated] : [.popular, .downloads, .updated, .newest]
    }

    func loadMore() {
        guard hasMore, !isLoading else { return }
        scheduleSearch(immediate: true, reset: false)
    }

    func retrySearch() { scheduleSearch(immediate: true) }
    func refreshCurrentPage() async { await performSearch(reset: true, generation: nextSearchGeneration()) }

    func openResource(_ resource: NCLRResource) {
        routeResource = resource
        routeToken = UUID()
    }

    private func nextSearchGeneration() -> Int {
        searchTask?.cancel()
        searchGeneration += 1
        return searchGeneration
    }

    private func scheduleSearch(immediate: Bool, reset: Bool = true) {
        searchTask?.cancel()
        searchGeneration += 1
        let generation = searchGeneration
        if reset {
            errorMessage = nil
            if var cache = searches[kind] {
                cache.items = []
                cache.page = 0
                cache.hasMore = true
                cache.loaded = false
                cache.error = nil
                searches[kind] = cache
                items = []
            }
        }
        searchTask = Task {
            if !immediate { try? await Task.sleep(nanoseconds: 350_000_000) }
            guard !Task.isCancelled else { return }
            await performSearch(reset: reset, generation: generation)
        }
    }

    private func performSearch(reset: Bool, generation: Int) async {
        guard generation == searchGeneration else { return }
        isLoading = true
        errorMessage = nil
        let selectedKind = kind
        let page = reset ? 0 : (searches[selectedKind]?.page ?? 0) + 1
        do {
            let provider: any NCLRResourceProvider = selectedKind == .mods ? community : modrinth
            let response = try await provider.search(
                kind: selectedKind, query: searchText, category: categoryID,
                gameVersion: gameVersionFilter, sort: sort, page: page)
            guard generation == searchGeneration, selectedKind == kind else { return }
            var cache = searches[selectedKind] ?? NCLRSearchCache()
            if reset {
                cache.items = response.items
                cache.page = 0
            } else {
                var known = Set(cache.items.map(\.id))
                cache.items.append(contentsOf: response.items.filter { known.insert($0.id).inserted })
                cache.page = page
            }
            cache.hasMore = response.hasMore
            cache.loaded = true
            cache.filters = response.filters
            cache.gameVersions = Array(Set(response.gameVersions + [gameVersion])).sorted(by: versionDescending)
            cache.error = nil
            searches[selectedKind] = cache
            items = cache.items
            hasMore = cache.hasMore
            filters = cache.filters
            gameVersions = cache.gameVersions
        } catch {
            guard generation == searchGeneration, selectedKind == kind else { return }
            errorMessage = error.localizedDescription
            var cache = searches[selectedKind] ?? NCLRSearchCache()
            cache.error = error.localizedDescription
            searches[selectedKind] = cache
        }
        if generation == searchGeneration, selectedKind == kind { isLoading = false }
    }

    private func versionDescending(_ lhs: String, _ rhs: String) -> Bool {
        lhs.localizedStandardCompare(rhs) == .orderedDescending
    }

    private func savePreferences(for kind: NCLRResourceKind) {
        var value = preferences[kind] ?? NCLRCategoryPreferences()
        value.searchText = searchText
        value.categoryID = categoryID
        value.gameVersion = gameVersionFilter
        value.sort = sort
        preferences[kind] = value
        persistPreferences()
    }

    private func persistPreferences() {
        let serializable = Dictionary(uniqueKeysWithValues: preferences.map { (String($0.key.rawValue), $0.value) })
        if let data = try? JSONEncoder().encode(serializable) {
            UserDefaults.standard.set(data, forKey: "NCLRDownloadCenterFilters")
        }
    }

    private func loadPreferences(for kind: NCLRResourceKind) {
        let value = preferences[kind] ?? NCLRCategoryPreferences()
        searchText = value.searchText
        categoryID = value.categoryID
        gameVersionFilter = value.gameVersion
        sort = value.sort
        if kind == .mods && ![NCLRResourceSort.downloads, .updated].contains(sort) {
            sort = .downloads
        }
    }

    private func restoreSearch(for kind: NCLRResourceKind) {
        let cache = searches[kind] ?? NCLRSearchCache()
        items = cache.items
        hasMore = cache.hasMore
        filters = cache.filters
        gameVersions = Array(Set(cache.gameVersions + [gameVersion])).sorted(by: versionDescending)
        errorMessage = cache.error
        isLoading = false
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
            let result = try await provider.details(for: resource, gameVersion: gameVersionFilter)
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
                stagePath: NCLRBackgroundDownloader.shared.stagePath(id: id, source: .community, gameHome: gameHome).path,
                gameHome: gameHome, resourceHome: resourceHome, targetDirectory: nil, communitySelection: selection,
                communityInternalID: internalID, state: .queued, bytesReceived: 0,
                totalBytes: version.fileSize, bytesPerSecond: 0, error: nil,
                resumeDataPath: nil, createdAt: Date())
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
            stagePath: NCLRBackgroundDownloader.shared.stagePath(id: id, source: .modrinth, gameHome: gameHome).path,
            gameHome: gameHome, resourceHome: resourceHome, targetDirectory: targetDirectory, communitySelection: nil,
            communityInternalID: nil, state: .queued, bytesReceived: 0,
            totalBytes: version.fileSize, bytesPerSecond: 0, error: nil,
            resumeDataPath: nil, createdAt: Date())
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
            UserDefaults.standard.set(Date(), forKey: updateCheckKey)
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
        let fractional = ISO8601DateFormatter()
        fractional.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        if let date = fractional.date(from: value) { return date }
        let standard = ISO8601DateFormatter()
        standard.formatOptions = [.withInternetDateTime]
        return standard.date(from: value)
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

private struct NCLRDownloadCenterView: View {
    @ObservedObject var model: NCLRDownloadCenterModel
    let palette: NCLRAccountPalette
    @ObservedObject private var taskStore = NCLRDownloadTaskStore.shared
    @State private var routeActive = false

    var body: some View {
        navigation
        .tint(palette.accent)
        .sheet(item: $model.versionPickerResource) { resource in
            NCLRVersionPickerView(resource: resource, model: model, palette: palette)
        }
        .alert(isPresented: Binding(get: { model.presentationError != nil },
                                    set: { if !$0 { model.presentationError = nil } })) {
            Alert(title: Text("无法安装"),
                  message: Text(model.presentationError ?? "请稍后重试。"),
                  dismissButton: .default(Text("好")))
        }
        .onAppear {
            model.activate()
            if model.routeResource != nil { routeActive = true }
        }
        .onChange(of: model.routeToken) { _ in
            if model.routeResource != nil { routeActive = true }
        }
        .onReceive(NotificationCenter.default.publisher(for: .nclrResourcesDidChange)) { _ in
            model.refreshAssociations()
        }
    }

    @ViewBuilder private var navigation: some View {
        if #available(iOS 16, *) {
            NavigationStack {
                browser
                    .navigationDestination(isPresented: $routeActive) { routedDetail }
            }
        } else {
            NavigationView {
                browser.background {
                    NavigationLink(destination: routedDetail, isActive: $routeActive) { EmptyView() }
                        .frame(width: 0, height: 0)
                        .hidden()
                }
            }
            .navigationViewStyle(.stack)
        }
    }

    @ViewBuilder private var browser: some View {
        #if compiler(>=6.4)
        if #available(iOS 27.1, *) {
            resourceBrowser.toolbarVerticalBehavior(.disabled)
        } else {
            resourceBrowser
        }
        #else
        resourceBrowser
        #endif
    }

    private var searchPlacement: SearchFieldPlacement {
        if #available(iOS 26, *) { return .toolbar }
        return .navigationBarDrawer(displayMode: .automatic)
    }

    private var searchableResources: some View {
        resourceList
        .background { palette.canvas.ignoresSafeArea() }
        .navigationTitle("下载")
        .navigationBarTitleDisplayMode(.inline)
        .searchable(text: Binding(get: { model.searchText }, set: model.searchTextChanged),
                    placement: searchPlacement,
                    prompt: "搜索名称、作者或标签")
    }

    private var downloadTitle: some ToolbarContent {
        ToolbarItem(placement: .navigationBarLeading) {
            Text("下载").font(.headline).accessibilityAddTraits(.isHeader)
        }
    }

    @ViewBuilder private var resourceBrowser: some View {
        if #available(iOS 26, *) {
            resourceControls.toolbar {
                downloadTitle.sharedBackgroundVisibility(.hidden)
                DefaultToolbarItem(kind: .search, placement: .bottomBar)
            }
        } else {
            resourceControls.toolbar { downloadTitle }
        }
    }

    private var resourceControls: some View {
        searchableResources.toolbar {
            ToolbarItem(placement: .principal) {
                Picker("资源类型", selection: Binding(get: { model.kind }, set: model.selectKind)) {
                    ForEach(NCLRResourceKind.allCases) { kind in
                        Text(kind.title).tag(kind)
                    }
                }
                .pickerStyle(.segmented)
            }
            ToolbarItemGroup(placement: .navigationBarTrailing) {
                filterMenu
                NavigationLink(destination: NCLRDownloadTasksView(model: model, palette: palette)) {
                    Image(systemName: "arrow.down.to.line.compact")
                }
                .accessibilityLabel("下载任务")
                .tint(palette.foreground)
                .overlay(alignment: .topTrailing) {
                    if taskStore.jobs.contains(where: { $0.gameHome == model.gameHome && !$0.state.isTerminal }) {
                        Circle().fill(palette.accent).frame(width: 7, height: 7)
                            .offset(x: 1, y: -1).accessibilityHidden(true)
                    }
                }
            }
        }
    }

    @ViewBuilder private var routedDetail: some View {
        if let resource = model.routeResource {
            NCLRResourceDetailView(resource: resource, model: model, palette: palette)
        }
    }

    private var filterMenu: some View {
        let selectedCategory = model.filters.first { $0.id == model.categoryID }?.name
        let versions = model.gameVersions.prefix(80)
        let hasFilters = model.categoryID != nil || model.gameVersionFilter != nil || model.sort != .downloads

        return Menu {
            Picker("分类", selection: Binding(get: { model.categoryID }, set: model.selectFilter)) {
                Text("全部分类").tag(nil as String?)
                if let category = model.categoryID, selectedCategory == nil {
                    Text(category).tag(Optional(category))
                }
                ForEach(model.filters) { filter in
                    Text(filter.name).tag(Optional(filter.id))
                }
            }
            Picker("游戏版本", selection: Binding(get: { model.gameVersionFilter }, set: model.selectGameVersion)) {
                Text("全部版本").tag(nil as String?)
                if let version = model.gameVersionFilter, !versions.contains(version) {
                    Text(version).tag(Optional(version))
                }
                ForEach(versions, id: \.self) { version in
                    Text(version).tag(Optional(version))
                }
            }
            Picker("排序", selection: Binding(get: { model.sort }, set: model.selectSort)) {
                ForEach(model.availableSorts) { sort in
                    Text(sort.title).tag(sort)
                }
            }
        } label: {
            Label("筛选与排序", systemImage: "line.3.horizontal.decrease.circle")
                .labelStyle(.iconOnly)
        }
        .pickerStyle(.menu)
        .tint(hasFilters ? palette.accent : palette.foreground)
        .accessibilityValue([
            selectedCategory ?? model.categoryID ?? "全部分类",
            model.gameVersionFilter ?? "全部版本",
            model.sort.title,
        ].joined(separator: "，"))
    }

    private var resourceList: some View {
        let paginationIDs = Set(model.items.suffix(5).map(\.id))
        return List {
            Section {
                if model.isLoading && model.items.isEmpty {
                    HStack { Spacer(); ProgressView("正在加载资源…"); Spacer() }
                        .listRowSeparator(.hidden)
                        .listRowBackground(palette.surface)
                }
                if let error = model.errorMessage, model.items.isEmpty {
                    VStack(spacing: 12) {
                        Text(error).foregroundStyle(.secondary).multilineTextAlignment(.center)
                        Button("重试") { model.retrySearch() }.buttonStyle(.borderedProminent)
                    }
                    .frame(maxWidth: .infinity).padding(.vertical, 30)
                    .listRowSeparator(.hidden)
                    .listRowBackground(palette.surface)
                }
                if !model.isLoading && model.items.isEmpty && model.errorMessage == nil {
                    Text("没有找到资源。")
                        .foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity, alignment: .center)
                        .padding(.vertical, 28)
                        .listRowSeparator(.hidden)
                        .listRowBackground(palette.surface)
                }
                ForEach(model.items) { resource in
                    NCLRResourceRow(
                        resource: resource, installedText: model.installedSummary(for: resource),
                        palette: palette, onOpen: { model.openResource(resource) },
                        onDownload: { model.showVersions(for: resource) }
                    )
                        .listRowBackground(palette.surface)
                        .onAppear {
                            model.rememberVisible(resource)
                            if paginationIDs.contains(resource.id) { model.loadMore() }
                        }
                }
                if let error = model.errorMessage, !model.items.isEmpty {
                    HStack {
                        Text(error).font(.footnote).foregroundStyle(.secondary)
                        Spacer()
                        Button("重试") { model.retrySearch() }
                    }
                    .listRowBackground(palette.surface)
                }
                if model.isLoading && !model.items.isEmpty {
                    HStack { Spacer(); ProgressView(); Spacer() }.listRowSeparator(.hidden)
                        .listRowBackground(palette.surface)
                }
                if !model.hasMore && !model.items.isEmpty {
                    Text("已显示全部结果")
                        .font(.footnote).foregroundStyle(.tertiary)
                        .frame(maxWidth: .infinity).padding(.vertical, 8)
                        .listRowSeparator(.hidden)
                        .listRowBackground(palette.surface)
                }
            }
        }
        .listStyle(.insetGrouped)
        .nclrLauncherScrollBackground()
        .refreshable { await model.refreshCurrentPage() }
    }
}

private struct NCLRResourceRow: View {
    let resource: NCLRResource
    let installedText: String?
    let palette: NCLRAccountPalette
    let onOpen: () -> Void
    let onDownload: () -> Void
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize

    var body: some View {
        HStack(spacing: 10) {
            Button(action: onOpen) {
                HStack(spacing: 10) {
                    NCLRResourceIcon(resource: resource, size: 36)
                    VStack(alignment: .leading, spacing: 3) {
                        Text(resource.name)
                            .font(.headline)
                            .lineLimit(dynamicTypeSize.isAccessibilitySize ? nil : 2)
                        if !resource.summary.isEmpty {
                            Text(resource.summary).font(.subheadline).foregroundStyle(.secondary)
                                .lineLimit(dynamicTypeSize.isAccessibilitySize ? 3 : 1)
                        }
                        metadata
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)

            Button(action: onDownload) {
                Image(systemName: "arrow.down.circle")
                    .imageScale(.large)
                    .frame(minWidth: 44, minHeight: 44)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.borderless)
            .tint(palette.foreground)
            .accessibilityLabel("选择版本并安装 \(resource.name)")
        }
    }

    @ViewBuilder private var metadata: some View {
        if dynamicTypeSize.isAccessibilitySize {
            VStack(alignment: .leading, spacing: 3) { metadataItems }
                .font(.caption)
                .foregroundStyle(.secondary)
        } else {
            HStack(spacing: 8) { metadataItems }
                .font(.caption)
                .foregroundStyle(.secondary)
                .lineLimit(1)
        }
    }

    @ViewBuilder private var metadataItems: some View {
        if let author = resource.author {
            Text(author)
        }
        if let downloads = resource.downloads {
            Label(downloadCount(downloads), systemImage: "arrow.down")
                .accessibilityLabel("下载 \(downloadCount(downloads)) 次")
                .fixedSize(horizontal: true, vertical: false)
        }
        if let installedText {
            Text(installedText)
                .fontWeight(.semibold)
                .foregroundStyle(installedText.hasPrefix("可更新") ? .orange : palette.accent)
                .layoutPriority(1)
        }
    }
}

private struct NCLRResourceIcon: View {
    let resource: NCLRResource
    let size: CGFloat

    var body: some View {
        Group {
            if let url = resource.iconURL {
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

            if !taskStore.jobs.contains(where: { $0.gameHome == model.gameHome }) {
                Text("没有下载任务。")
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, alignment: .center)
                    .padding(.vertical, 30)
                    .listRowSeparator(.hidden)
                    .listRowBackground(palette.canvas)
            }

            ForEach(taskStore.jobs.filter { $0.gameHome == model.gameHome }) { job in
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

private struct NCLRResourceDetailView: View {
    let resource: NCLRResource
    @ObservedObject var model: NCLRDownloadCenterModel
    let palette: NCLRAccountPalette
    @State private var confirmationVersion: NCLRResourceVersion?
    @State private var showingConfirmation = false

    var body: some View {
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
        .background { palette.canvas.ignoresSafeArea() }
        .navigationTitle(resource.name)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .navigationBarTrailing) {
                NavigationLink(destination: NCLRDownloadTasksView(model: model, palette: palette)) {
                    Image(systemName: "arrow.down.to.line.compact")
                }
                .accessibilityLabel("下载任务")
                .tint(palette.foreground)
            }
        }
        .task { await model.loadDetails(for: resource) }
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

    @ViewBuilder
    private func detailContent(_ details: NCLRResourceDetails) -> some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                HStack(alignment: .top, spacing: 14) {
                    NCLRResourceIcon(resource: details.resource, size: 68)
                    VStack(alignment: .leading, spacing: 5) {
                        Text(details.resource.name).font(.title2.weight(.bold))
                        Text(details.sourceName).font(.subheadline).foregroundStyle(.secondary)
                        if let author = details.resource.author {
                            Text(author).font(.subheadline).foregroundStyle(.secondary)
                        }
                        if let downloads = details.resource.downloads {
                            Label("\(downloadCount(downloads)) 次下载", systemImage: "arrow.down")
                                .font(.caption).foregroundStyle(.secondary)
                        }
                    }
                }

                if !details.resource.summary.isEmpty {
                    Text(details.resource.summary).font(.body)
                }

                if !details.gallery.isEmpty {
                    ScrollView(.horizontal, showsIndicators: false) {
                        HStack(spacing: 10) {
                            ForEach(Array(details.gallery.enumerated()), id: \.offset) { _, url in
                                AsyncImage(url: url) { phase in
                                    if let image = phase.image {
                                        image.resizable().scaledToFill()
                                    } else {
                                        RoundedRectangle(cornerRadius: 12)
                                            .fill(Color(uiColor: .tertiarySystemBackground))
                                            .overlay { ProgressView() }
                                    }
                                }
                                .frame(width: 240, height: 140)
                                .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
                            }
                        }
                    }
                    .accessibilityLabel("项目截图")
                }

                VStack(alignment: .leading, spacing: 8) {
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
                        NCLRMarkdownText(details.description)
                    }
                }

                VStack(alignment: .leading, spacing: 10) {
                    Text("版本").font(.headline)
                    if details.versions.isEmpty {
                        Text("当前来源没有可用版本。").foregroundStyle(.secondary)
                    }
                    ForEach(details.versions) { version in
                        versionRow(version)
                    }
                }
            }
            .frame(maxWidth: 820, alignment: .leading)
            .padding(.horizontal, 18)
            .padding(.vertical, 16)
            .frame(maxWidth: .infinity, alignment: .top)
        }
    }

    private func versionRow(_ version: NCLRResourceVersion) -> some View {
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
            if resource.kind == .mods {
                if let warning = modVersionWarning(version) {
                    Text(warning).font(.caption).foregroundStyle(.orange)
                }
            } else {
                Text(compatibilityDescription(version, currentGame: model.gameVersion))
                    .font(.caption).foregroundStyle(.secondary)
            }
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
    init(_ markdown: String) { self.markdown = markdown }

    var body: some View {
        Text(safeAttributedString(markdown))
            .frame(maxWidth: .infinity, alignment: .leading)
            .textSelection(.enabled)
    }
}

private func safeAttributedString(_ markdown: String) -> AttributedString {
    guard var value = try? AttributedString(markdown: markdown,
        options: .init(interpretedSyntax: .inlineOnlyPreservingWhitespace)) else {
        return AttributedString(markdown)
    }
    for run in value.runs {
        if let link = run.link, link.scheme?.lowercased() != "https" {
            value[run.range].link = nil
        }
    }
    return value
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

private func localizedDate(_ value: String) -> String {
    let formatter = ISO8601DateFormatter()
    guard let date = formatter.date(from: value) else { return value }
    return date.formatted(date: .abbreviated, time: .omitted)
}
