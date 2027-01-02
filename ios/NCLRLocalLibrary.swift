import SwiftUI
import ImageIO

struct LocalPackage: Hashable {
    let path, kind, title, version, identifier, side: String
    let modified: Date
    let folder, report: Bool
    let bytes: Int64

    init(_ record: [String: Any]) {
        func string(_ key: String) -> String { record[key] as? String ?? "" }
        bytes = (record["bytes"] as? NSNumber)?.int64Value ?? 0
        path = string("path")
        kind = string("kind")
        title = string("title")
        version = string("version")
        identifier = string("modID")
        side = string("side")
        modified = Date(timeIntervalSince1970: record["revision"] as? Double ?? 0)
        folder = record["folder"] as? Bool ?? false
        report = record["stateReport"] as? Bool ?? false
    }

    var symbol: String {
        if report { return "doc.text" }
        switch kind {
        case "mods": return "cube.fill"
        case "shaderpacks": return "sun.max.fill"
        default: return "square.stack.3d.up.fill"
        }
    }

    var fallback: String {
        if report || folder { return title }
        return ((path as NSString).lastPathComponent as NSString).deletingPathExtension
    }
}

private struct PackageInfo {
    var name = ""
    var author = ""
    var version = ""
    var summary = ""
    var format = ""
    var license = ""
    var icon: UIImage?
    var artwork: URL?

    static func clean(_ value: String) -> String {
        String(value.prefix(4096)).replacingOccurrences(of: "§[0-9a-fk-orxA-FK-ORX]", with: "",
            options: .regularExpression).trimmingCharacters(in: .whitespacesAndNewlines)
    }

    static func component(_ value: Any?, depth: Int = 0) -> String {
        guard depth < 10 else { return "" }
        if let string = value as? String { return string }
        if let number = value as? NSNumber { return number.stringValue }
        if let list = value as? [Any] {
            return list.map { component($0, depth: depth + 1) }.joined()
        }
        guard let object = value as? [String: Any] else { return "" }
        let base = (object["text"] ?? object["name"] ?? object["fallback"] ?? object["translate"]) as? String ?? ""
        return base + component(object["extra"], depth: depth + 1)
    }

    // Only read display fields in the top-level Horizon manifest. Never execute package code.
    mutating func readManifest(_ text: String) {
        var readingAuthors = false
        var names: [String] = []
        for raw in text.split(separator: "\n") {
            let line = raw.trimmingCharacters(in: .whitespacesAndNewlines)
            if line.hasPrefix("#") { continue }
            if !readingAuthors && line.hasPrefix("[") { break }
            let pair = line.split(separator: "=", maxSplits: 1)
            guard readingAuthors || pair.count == 2 else { continue }
            let key = readingAuthors ? "authors" : pair[0].trimmingCharacters(in: .whitespaces)
            let value = readingAuthors ? line : pair[1].trimmingCharacters(in: .whitespaces)
            guard ["name","version","description","license","author","authors"].contains(key) else { continue }
            var tokens: [String] = []
            var quote: Character?
            var token = ""
            var escaped = false
            for char in value {
                if let delimiter = quote {
                    if escaped {
                        token.append(char == "n" ? "\n" : char)
                        escaped = false
                    } else if char == "\\" && delimiter == "\"" {
                        escaped = true
                    } else if char == delimiter {
                        tokens.append(Self.clean(token))
                        quote = nil
                        token = ""
                    } else { token.append(char) }
                } else if char == "#" { break }
                else if char == "'" || char == "\"" { quote = char }
                else if key == "authors" && (char == "[" || char == "]") { readingAuthors = char == "[" }
            }
            guard let first = tokens.first else { continue }
            switch key {
            case "name": name = first
            case "version": version = first
            case "description": summary = first
            case "license": license = first
            default: names += tokens
            }
        }
        author = Self.clean(names.joined(separator: "、"))
    }

    mutating func readJSON(_ data: Data) {
        guard let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return }
        let pack = root["pack"] as? [String: Any] ?? root
        func field(_ key: String) -> String { Self.clean(Self.component(pack[key] ?? root[key])) }
        name = field("name")
        version = field("version")
        summary = field("description")
        format = field("pack_format")
        license = field("license")
        if let authors = (pack["authors"] ?? root["authors"]) as? [Any] {
            author = Self.clean(authors.map { Self.component($0) }.joined(separator: "、"))
        } else { author = field("author") }
    }
}

private actor LibraryReader {
    static let shared = LibraryReader()

    private func thumbnail(_ data: Data?, size: Int) -> UIImage? {
        guard let data, let source = CGImageSourceCreateWithData(data as CFData, nil),
              let image = CGImageSourceCreateThumbnailAtIndex(source, 0, [
                kCGImageSourceCreateThumbnailFromImageAlways: true,
                kCGImageSourceCreateThumbnailWithTransform: true,
                kCGImageSourceShouldCacheImmediately: true,
                kCGImageSourceThumbnailMaxPixelSize: size
              ] as CFDictionary) else { return nil }
        return UIImage(cgImage: image)
    }

    func inspect(_ item: LocalPackage, icon: Bool = true) -> PackageInfo {
        var info = PackageInfo()
        guard !Task.isCancelled, !item.report, !item.path.isEmpty else { return info }
        let files = NCLRLibraryFiles(item.path, false)
        let manifest = item.kind == "mods" ? "horizon-mod.toml" : "horizon-shaders.toml"
        if let data = files[manifest], let text = String(data: data, encoding: .utf8) {
            info.readManifest(text)
        } else if let data = files[item.kind == "mods" ? "fabric.mod.json" : "pack.mcmeta"] {
            info.readJSON(data)
        }
        if icon { info.icon = thumbnail(files["icon"], size: 256) }
        if !item.folder, let record = localInstallInfo(URL(fileURLWithPath: item.path), modified: item.modified) {
            if info.name.isEmpty { info.name = record.name ?? "" }
            if info.author.isEmpty { info.author = record.author ?? "" }
            if info.version.isEmpty { info.version = record.version }
            info.artwork = record.icon
        }
        if !item.version.isEmpty { info.version = item.version }
        return info
    }

    func preview(_ item: LocalPackage) -> UIImage? {
        guard !Task.isCancelled, !item.report else { return nil }
        return thumbnail(NCLRLibraryFiles(item.path, true)["preview"], size: 1440)
    }
}

enum LibraryOrder: String, CaseIterable {
    case original = "默认顺序", name = "名称", recent = "最近修改", largest = "文件大小"
}

enum LibraryFilter: String, CaseIterable {
    case all = "全部", enabled = "已启用", disabled = "未启用", warning = "版本警告"
}

struct LibraryEntry {
    let name, author, version: String
}

// Index text only on demand. Icons remain owned by visible rows.
func libraryIndex(_ items: [LocalPackage]) async -> [LocalPackage: LibraryEntry] {
    var result: [LocalPackage: LibraryEntry] = [:]
    for item in items {
        if Task.isCancelled { break }
        let info = await LibraryReader.shared.inspect(item, icon: false)
        result[item] = LibraryEntry(name: info.name.isEmpty ? item.fallback : info.name,
                                    author: info.author, version: info.version)
    }
    return result
}

struct LibraryTools: View {
    @Binding var query: String
    @Binding var order: LibraryOrder
    @Binding var filter: LibraryFilter
    @Binding var tiles: Bool
    let mods: Bool
    let total, enabled, warnings: Int
    let indexing: Bool
    let surface, ink, muted, accent: Color
    @FocusState private var focused: Bool

    var body: some View {
        HStack(spacing: 8) {
            HStack(spacing: 8) {
                if indexing { ProgressView().scaleEffect(0.8) }
                else { Image(systemName: "magnifyingglass").foregroundColor(muted) }
                TextField("搜索名称、作者或版本", text: $query)
                    .textInputAutocapitalization(.never).disableAutocorrection(true)
                    .focused($focused).submitLabel(.search).onSubmit { focused = false }
                    .accessibilityIdentifier("library.search")
                if !query.isEmpty {
                    Button { query = ""; focused = false } label: {
                        Image(systemName: "xmark.circle.fill").foregroundColor(muted).frame(width: 32, height: 42)
                    }.accessibilityLabel("清空搜索")
                }
            }
            .padding(.leading, 13).padding(.trailing, 6).frame(height: 44)
            .background(surface, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: 14).stroke(focused ? accent : muted.opacity(0.12)))
            if mods {
                Menu {
                    Picker("筛选模组", selection: $filter) {
                        ForEach(LibraryFilter.allCases, id: \.self) { choice in
                            let counts: [LibraryFilter:Int] = [.all:total, .enabled:enabled, .disabled:total-enabled, .warning:warnings]
                            Text("\(choice.rawValue) · \(counts[choice] ?? 0)").tag(choice)
                        }
                    }
                } label: {
                    HStack(spacing: 6) {
                        Image(systemName: "line.3.horizontal.decrease.circle")
                        Text(filter == .all ? "全部 \(total)" : filter.rawValue)
                    }.padding(.horizontal, 12).frame(height: 44)
                        .foregroundColor(filter == .all ? ink : accent)
                        .background(filter == .all ? surface : accent.opacity(0.12), in: Capsule())
                }.accessibilityIdentifier("library.filter")
            } else {
                Button { tiles.toggle() } label: {
                    Image(systemName: tiles ? "list.bullet" : "square.grid.2x2")
                        .frame(width: 44, height: 44).background(surface, in: Circle())
                }.accessibilityLabel(tiles ? "列表视图" : "网格视图").accessibilityIdentifier("library.layout")
            }
            Menu {
                Picker("排序方式", selection: $order) {
                    ForEach(LibraryOrder.allCases, id: \.self) { option in
                        Text(option.rawValue).tag(option)
                    }
                }
            } label: {
                Image(systemName: "arrow.up.arrow.down").frame(width: 44, height: 44)
                    .foregroundColor(order == .original ? ink : accent)
                    .background(order == .original ? surface : accent.opacity(0.12), in: Circle())
            }.accessibilityLabel("排序，" + order.rawValue).accessibilityIdentifier("library.sort")
        }.font(.system(size: 14, weight: .medium)).buttonStyle(.plain).foregroundColor(ink).tint(accent)
    }
}

struct LocalPackageLabel: View {
    let tile: Bool
    let item: LocalPackage
    let detail: String
    let warning: Bool
    let selecting: Bool
    let accent, titleColor, secondaryColor: Color
    @State private var info = PackageInfo()
    @State private var showing = false
    @State private var preview: UIImage?

    private var name: String { info.name.isEmpty ? item.fallback : info.name }
    private var version: String { info.version.isEmpty ? item.version : info.version }
    private var author: String { info.author.isEmpty ? "作者未注明" : info.author }
    private var size: String {
        if item.folder { return "文件夹" }
        if item.bytes < 1024 { return "\(item.bytes) B" }
        return ByteCountFormatter.string(fromByteCount: item.bytes, countStyle: .file)
    }
    private var fileDetail: String {
        guard let range = detail.range(of: " · ", options: .backwards) else { return detail }
        return String(detail[..<range.lowerBound]) + " · " + size
    }

    private func artwork(_ side: CGFloat) -> some View {
        ZStack {
            let tone: Color = item.kind == "shaderpacks" ? .orange : item.kind == "resourcepacks" ? .indigo : accent
            LinearGradient(colors: [tone.opacity(0.20), tone.opacity(0.055)], startPoint: .topLeading, endPoint: .bottomTrailing)
            let placeholder = Image(systemName: item.symbol).font(.system(size: side * 0.44)).foregroundColor(tone)
            if let image = info.icon {
                Image(uiImage: image).resizable().scaledToFit()
            } else if let url = info.artwork, url.scheme == "https" {
                if item.kind == "mods" {
                    CommunityImage(url: url) { placeholder }
                } else if url.host == "cdn.modrinth.com" {
                    AsyncImage(url: url) { phase in
                        if let image = phase.image { image.resizable().scaledToFit() }
                        else { placeholder }
                    }
                } else { placeholder }
            } else { placeholder }
        }
        .frame(width: side, height: side)
        .clipShape(RoundedRectangle(cornerRadius: side * 0.23, style: .continuous))
        .accessibilityHidden(true)
    }

    private var tileLabel: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 11) {
                artwork(46)
                VStack(alignment: .leading, spacing: 4) {
                    Text(verbatim: name).font(.system(size: 16, weight: .semibold, design: .rounded)).foregroundColor(titleColor)
                    Text(verbatim: author).font(.system(size: 12)).foregroundColor(secondaryColor)
                }.lineLimit(1).frame(maxWidth: .infinity, alignment: .leading)
            }.padding(.trailing, 30)
            HStack(spacing: 8) {
                Text(item.folder ? "文件夹" : (item.path as NSString).pathExtension.uppercased())
                    .font(.system(size: 10, weight: .bold, design: .rounded))
                    .foregroundColor(accent).padding(.horizontal, 7).padding(.vertical, 4)
                    .background(accent.opacity(0.11), in: RoundedRectangle(cornerRadius: 6))
                if !version.isEmpty { Text(verbatim: version).fontWeight(.medium) }
                Spacer(minLength: 0)
                if !item.folder { Text(size).monospacedDigit().fixedSize() }
            }.foregroundColor(secondaryColor).font(.system(size: 12)).lineLimit(1)
        }.padding(14).contentShape(Rectangle())
    }

    @ViewBuilder private var label: some View {
        if tile { tileLabel } else { listLabel }
    }

    private var listLabel: some View {
        HStack(spacing: 12) {
            artwork(50)
            VStack(alignment: .leading, spacing: 4) {
                Text(verbatim: name).font(.system(size: 16, weight: .semibold, design: .rounded))
                    .foregroundColor(titleColor).lineLimit(1)
                if !item.report {
                    Text(verbatim: author).font(.system(size: 12))
                        .foregroundColor(secondaryColor).lineLimit(1)
                }
                HStack(spacing: 7) {
                    if !item.report && !version.isEmpty {
                        Text(verbatim: version).font(.system(size: 11, weight: .semibold, design: .rounded))
                            .foregroundColor(accent).lineLimit(1)
                        Circle().fill(secondaryColor.opacity(0.55)).frame(width: 3, height: 3)
                    }
                    Text(size).font(.system(size: 11)).foregroundColor(secondaryColor).fixedSize()
                }
                if warning {
                    Label("版本不一致，可能不兼容", systemImage: "exclamationmark.triangle.fill")
                        .foregroundColor(.orange).font(.caption)
                }
            }.frame(maxWidth: .infinity, alignment: .leading)
            if !selecting {
                Image(systemName: "chevron.right").font(.system(size: 12, weight: .semibold))
                    .foregroundColor(secondaryColor.opacity(0.7)).accessibilityHidden(true)
            }
        }.contentShape(Rectangle())
    }

    var body: some View {
        Group {
            if selecting { label }
            else {
                Button { showing = true } label: { label }
                    .buttonStyle(.plain)
                    .accessibilityHint("打开本地预览")
                    .sheet(isPresented: $showing, onDismiss: { preview = nil }) { sheet }
            }
        }
        .task(id: item) {
            info = PackageInfo()
            let value = await LibraryReader.shared.inspect(item)
            if !Task.isCancelled { info = value }
        }
    }

    private func field(_ key: String, _ value: String) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 12) {
            Text(key).foregroundColor(.secondary).frame(width: 76, alignment: .leading)
            Text(verbatim: value).textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading)
        }.font(.subheadline)
    }

    private var details: some View {
        VStack(alignment: .leading, spacing: 12) {
            if !item.report { field("版本", version.isEmpty ? "未注明" : version) }
            if !info.format.isEmpty { field("包格式", info.format) }
            if !item.identifier.isEmpty { field("模组 ID", item.identifier) }
            if !item.report, let side = ["both":"客户端与服务端", "client":"客户端", "server":"服务端"][item.side] {
                field("运行端", side)
            }
            if !info.license.isEmpty { field("许可", info.license) }
            Divider()
            field("本地文件", fileDetail)
        }.padding(16).background(Color(uiColor: .secondarySystemGroupedBackground), in: RoundedRectangle(cornerRadius: 16))
    }

    @State private var zoomed = false

    private var overview: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(spacing: 14) {
                artwork(62)
                VStack(alignment: .leading, spacing: 5) {
                    Text(verbatim: name).font(.title3.bold()).textSelection(.enabled)
                    if !item.report { Text(verbatim: author).font(.subheadline).foregroundColor(.secondary).fixedSize(horizontal: false, vertical: true).textSelection(.enabled) }
                }
            }
            if warning { Text("版本不一致，可能不兼容").foregroundColor(.orange) }
            if let preview {
                Button { zoomed = true } label: {
                    Image(uiImage: preview).resizable().scaledToFit().frame(maxHeight: 170)
                        .clipShape(RoundedRectangle(cornerRadius: 14))
                        .overlay(alignment: .bottomTrailing) {
                            Image(systemName: "arrow.up.left.and.arrow.down.right").font(.caption.bold())
                                .foregroundColor(.white).padding(8).background(Color.black.opacity(0.6), in: Circle()).padding(8)
                        }
                }.buttonStyle(.plain).accessibilityLabel("放大预览图")
                .fullScreenCover(isPresented: $zoomed) {
                    ZStack(alignment: .topTrailing) {
                        Color.black.ignoresSafeArea()
                        Image(uiImage: preview).resizable().scaledToFit().frame(maxWidth: .infinity, maxHeight: .infinity)
                        Button { zoomed = false } label: {
                            Image(systemName: "xmark").foregroundColor(.white).frame(width: 44, height: 44)
                                .background(Color.black.opacity(0.65), in: Circle())
                        }.padding(10).accessibilityLabel("退出大图")
                    }
                }
            }
            if !info.summary.isEmpty {
                Text(verbatim: info.summary).font(.subheadline).lineSpacing(4).textSelection(.enabled)
            }
        }
    }

    private var sheet: some View {
        VStack(spacing: 0) {
            HStack {
                Text("本地预览").font(.headline)
                Spacer()
                Button { showing = false } label: {
                    Image(systemName: "xmark.circle.fill").font(.title2)
                        .foregroundColor(.secondary).frame(width: 44, height: 44)
                }.accessibilityLabel("关闭")
            }.padding(.horizontal, 20).padding(.top, 6)
            Divider()
            GeometryReader { proxy in
                ScrollView {
                    Group {
                        if proxy.size.width >= 610 {
                            HStack(alignment: .top, spacing: 22) {
                                overview.frame(maxWidth: .infinity, alignment: .leading)
                                details.frame(maxWidth: .infinity)
                            }
                        } else {
                            VStack(alignment: .leading, spacing: 18) { overview; details }
                        }
                    }.frame(maxWidth: 900).padding(20).frame(maxWidth: .infinity)
                }
            }
        }
        .background(Color(uiColor: .systemGroupedBackground).ignoresSafeArea())
        .task {
            let value = await LibraryReader.shared.preview(item)
            if !Task.isCancelled { preview = value }
        }
    }
}
