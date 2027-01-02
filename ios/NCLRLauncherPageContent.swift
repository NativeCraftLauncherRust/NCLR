import SwiftUI
import Combine
import UIKit
import ImageIO
import PhotosUI
import UniformTypeIdentifiers

@MainActor
@objc(NCLRLauncherPageContent)
final class NCLRLauncherPageContent: NSObject {
    private let model: LauncherPageModel
    @objc let controller: UIViewController

    @objc(initWithPage:values:colors:action:)
    init(page: String, values: [String: Any], colors: [String: UIColor],
         action: @escaping (String, [String: Any]) -> Void) {
        let model = LauncherPageModel(values: values, colors: colors, action: action)
        self.model = model
        if page == "home" {
            model.placement = HomePlacement.load()
            model.background = HomeBackground.load()
        }
        let host = UIHostingController(rootView: LauncherPage(page: page, model: model))
        host.view.backgroundColor = page == "home" ? .clear : colors["canvas"]
        controller = host
        model.presenter = host
        super.init()
    }

    @objc func makeHomeEditor() -> UIViewController {
        let host = UIHostingController(rootView: HomeEditor(model: model))
        host.view.backgroundColor = .clear
        return host
    }

    @objc static func customVirtualCursorURL() -> URL? { VirtualCursor.customGameURL() }
    @objc static func builtinVirtualCursorURL() -> URL? {
        let style = UserDefaults.standard.string(forKey: VirtualCursor.styleKey)
        return VirtualCursor.url(style == "dot" ? "dot" : "arrow")
    }
    @objc(makeInstanceEditorWithValues:colors:action:)
    static func makeInstanceEditor(values: [String: Any], colors: [String: UIColor],
                                   action: @escaping (String, [String: Any]) -> Void) -> UIViewController {
        let model = LauncherPageModel(values: values, colors: colors, action: action)
        let host = UIHostingController(rootView: InstanceEditor(model: model))
        host.view.backgroundColor = colors["canvas"] ?? .systemBackground
        model.presenter = host
        return host
    }

    @objc static func virtualCursorPoints() -> Int { VirtualCursor.points }

    @objc static func setHomeRefreshPaused(_ paused: Bool) {
        LauncherNoticeStore.shared.setHomeRefreshPaused(paused)
    }

    @objc static func resetHomeAppearance() {
        UserDefaults.standard.removeObject(forKey: HomePlacement.key)
        try? HomeBackground.write(nil)
    }

    @objc func updateValues(_ values: [String: Any]) {
        model.values.merge(values) { _, updated in updated }
    }
}

@MainActor
private final class LauncherPageModel: NSObject, ObservableObject, UIDocumentPickerDelegate, UIAdaptivePresentationControllerDelegate {
    weak var presenter: UIViewController?
    private weak var cursorPicker: UIDocumentPickerViewController?
    @Published var pendingCursorCopy: URL?

    func cursorLog(_ stage: String) {
        action("cursorLog", ["stage": stage])
    }

    func pickCursor() -> Bool {
        guard let presenter, presenter.viewIfLoaded?.window != nil,
              presenter.presentedViewController == nil, cursorPicker == nil else {
            cursorLog("presentation unavailable")
            return false
        }
        // Some providers identify Windows ANI files only as generic data.
        // Request a local copy and validate its bytes in VirtualCursor.read.
        let picker = UIDocumentPickerViewController(forOpeningContentTypes: [.data], asCopy: true)
        picker.allowsMultipleSelection = false
        picker.delegate = self
        picker.presentationController?.delegate = self
        cursorPicker = picker
        cursorLog("presenting copy picker")
        presenter.present(picker, animated: true) { [weak self] in
            self?.cursorLog("picker visible")
        }
        return true
    }

    func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
        finishCursorPicker(controller, url: urls.first)
    }

    func documentPickerWasCancelled(_ controller: UIDocumentPickerViewController) {
        finishCursorPicker(controller, url: nil)
    }

    func presentationControllerDidDismiss(_ presentationController: UIPresentationController) {
        guard let picker = cursorPicker, presentationController.presentedViewController === picker else { return }
        finishCursorPicker(picker, url: nil)
    }

    private func finishCursorPicker(_ picker: UIDocumentPickerViewController, url: URL?) {
        guard cursorPicker === picker else { return }
        cursorPicker = nil
        cursorLog(url == nil ? "cancelled" : "received local copy")
        let finish = { [weak self] in
            self?.cursorLog("picker closed")
            if let url { self?.pendingCursorCopy = url }
        }
        if picker.isBeingDismissed, let transition = picker.transitionCoordinator,
           transition.animate(alongsideTransition: nil, completion: { _ in finish() }) {
            return
        }
        if picker.presentingViewController != nil && !picker.isBeingDismissed {
            picker.dismiss(animated: true, completion: finish)
        } else {
            finish()
        }
    }

    @Published var previewSize: CGSize = .zero
    @Published var placement = HomePlacement() {
        didSet {
            if placement.yaw != oldValue.yaw { action("yaw", ["degrees": placement.yaw]) }
        }
    }
    @Published var background: CGImage? {
        didSet { action("background", background.map { ["image": UIImage(cgImage: $0)] } ?? [:]) }
    }
    @Published var values: [String: Any]
    let colors: [String: UIColor]
    let action: (String, [String: Any]) -> Void

    init(values: [String: Any], colors: [String: UIColor], action: @escaping (String, [String: Any]) -> Void) {
        self.values = values
        self.colors = colors
        self.action = action
        super.init()
    }

    func text(_ key: String) -> String { values[key] as? String ?? "" }
    func flag(_ key: String) -> Bool { values[key] as? Bool ?? false }
    func color(_ key: String) -> Color { Color(uiColor: colors[key] ?? .label) }

    var rows: [LauncherRow] {
        (values["rows"] as? [[String: Any]] ?? []).compactMap(LauncherRow.init)
    }
}

private struct HomePlayer: View {
    @ObservedObject var model: LauncherPageModel
    let player: UIView
    let size: CGSize
    @State private var dragStart: CGRect?

    var body: some View {
        let rect = model.placement.layout(in: size).frame
        let editing = model.flag("appearancePreview")
        ExistingPageView(view: player)
            .frame(width: rect.width, height: rect.height)
            .allowsHitTesting(!editing)
            .accessibilityHidden(editing)
            .overlay {
                if editing {
                    Color.clear.contentShape(Rectangle())
                        .onAppear { model.previewSize = size }
                        .onChange(of: size) { model.previewSize = $0 }
                        .gesture(DragGesture(coordinateSpace: .global)
                            .onChanged { gesture in
                                guard size.width > 0, size.height > 0 else { return }
                                let start = dragStart ?? rect
                                dragStart = start
                                var draft = model.placement
                                draft.x = min(1, max(0, (start.midX + gesture.translation.width) / size.width))
                                let feet = start.midY + start.height * HomePlacement.footOffset + gesture.translation.height
                                draft.feet = min(1, max(0, feet / size.height))
                                model.placement = draft
                            }
                            .onEnded { _ in dragStart = nil })
                }
            }
            .position(x: rect.midX, y: rect.midY)
    }
}

private struct HomePhotoPicker: UIViewControllerRepresentable {
    let selected: (NSItemProvider?) -> Void

    func makeCoordinator() -> Coordinator { Coordinator(selected) }
    func makeUIViewController(context: Context) -> PHPickerViewController {
        var config = PHPickerConfiguration()
        config.filter = .images
        let picker = PHPickerViewController(configuration: config)
        picker.delegate = context.coordinator
        return picker
    }
    func updateUIViewController(_ controller: PHPickerViewController, context: Context) {}

    final class Coordinator: NSObject, PHPickerViewControllerDelegate {
        let selected: (NSItemProvider?) -> Void
        init(_ selected: @escaping (NSItemProvider?) -> Void) { self.selected = selected }
        func picker(_ picker: PHPickerViewController, didFinishPicking results: [PHPickerResult]) {
            selected(results.first?.itemProvider)
        }
    }
}

private let gameSettingsSharingDescription = "同步画面、音量、游戏键位、语言、资源包和光影选择、多人游戏选项及服务器列表。资源文件和触控布局仍由各自的开关控制。"

private struct InstanceEditor: View {
    @ObservedObject var model: LauncherPageModel
    @Environment(\.dismiss) private var dismiss
    @State private var name: String
    @State private var profile: String
    @State private var sharedResources: Bool
    @State private var sharedKeymap: Bool
    @State private var sharedGameSettings: Bool
    @StateObject private var gameMenu: GameMenuDraft
    @State private var packCompatibilityMode = false
    @State private var icon: UIImage?
    @State private var photos = false
    @State private var warning = false
    @State private var loadingIcon = false
    @State private var iconFailed = false

    init(model: LauncherPageModel) {
        self.model = model
        _gameMenu = StateObject(wrappedValue: GameMenuDraft(
            path: model.text("menuRoot"), skin: model.text("menuPreviewSkin"), slim: model.flag("menuPreviewSlim")))
        _name = State(initialValue: model.text("name"))
        _profile = State(initialValue: model.text("profile").isEmpty ? "native26.3" : model.text("profile"))
        _sharedResources = State(initialValue: model.flag("useSharedResources"))
        _sharedKeymap = State(initialValue: model.flag("useSharedKeymap"))
        _sharedGameSettings = State(initialValue: model.flag("useSharedGameSettings"))
        _icon = State(initialValue: model.values["icon"] as? UIImage)
    }

    private var editing: Bool { model.flag("editing") }
    private var isFabric: Bool { profile.hasPrefix("fabric") }

    var body: some View {
        NavigationView {
            Form {
                if !editing {
                    Section {
                        Button {
                            model.action("importPack", [:])
                        } label: {
                            Label("导入整合包", systemImage: "square.and.arrow.down")
                        }
                        .accessibilityIdentifier("nclr.instance.importPack")
                    }
                }

                Section {
                    HStack(spacing: 14) {
                        Group {
                            if let icon {
                                Image(uiImage: icon).resizable().scaledToFill()
                            } else {
                                Image(systemName: "cube.fill")
                                    .resizable().scaledToFit().padding(16)
                                    .foregroundStyle(model.color("accent"))
                            }
                        }
                        .frame(width: 68, height: 68)
                        .background(model.color("raised"), in: RoundedRectangle(cornerRadius: 16))
                        .clipShape(RoundedRectangle(cornerRadius: 16))
                        if loadingIcon {
                            ProgressView()
                        } else {
                            Button(icon == nil ? "从图库选择图标" : "更换图标") { photos = true }
                        }
                    }
                    if iconFailed {
                        Text("无法读取图片，请重新选择。").font(.footnote).foregroundStyle(.red)
                    }
                    TextField("实例名称", text: $name)
                        .textInputAutocapitalization(.sentences)
                } header: {
                    Text("实例")
                }

                Section("版本") {
                    Picker("运行版本", selection: $profile) {
                        Text("Native26.3").tag("native26.3")
                        Text("Fabric26.3").tag("fabric26.3")
                        Text("Fabric1.21.1").tag("fabric1.21.1")
                    }
                    .pickerStyle(.menu)
                    if isFabric {
                        Label("支持单人及多人游戏，JAR 转换效果无法预测，请谨慎使用。", systemImage: "exclamationmark.triangle.fill")
                            .font(.footnote)
                            .foregroundStyle(.orange)
                    }
                }

                Section {
                    Toggle("使用共享资源包/光影配置", isOn: $sharedResources)
                    Toggle("使用共享按键配置", isOn: $sharedKeymap)
                    Toggle("使用共享游戏设置", isOn: $sharedGameSettings)
                        .accessibilityIdentifier("nclr.instance.sharedGameSettings")
                } header: {
                    Text("共享设置")
                } footer: {
                    Text(gameSettingsSharingDescription)
                }

                Section {
                    NavigationLink {
                        GameMenuSettings(draft: gameMenu, presenter: model.presenter, instance: profile)
                    } label: {
                        HStack {
                            Label("游戏菜单", systemImage: "rectangle.on.rectangle")
                            Spacer()
                            Text(gameMenu.name).foregroundStyle(.secondary).lineLimit(1)
                        }
                    }
                    .accessibilityIdentifier("nclr.instance.gameMenu")
                } footer: {
                    Text(gameMenu.changed ? "请先保存实例，再导出整合包。" : "自定义这个实例的游戏主界面和暂停界面。")
                }

                if editing {
                    Section {
                        Toggle("兼容模式", isOn: $packCompatibilityMode)
                            .accessibilityIdentifier("nclr.instance.packCompatibilityMode")
                        Button {
                            model.action("exportPack", ["compatibilityMode": packCompatibilityMode])
                        } label: {
                            Label("导出整合包", systemImage: "square.and.arrow.up")
                        }
                        .disabled(gameMenu.busy || gameMenu.changed)
                        .accessibilityIdentifier("nclr.instance.exportPack")
                    } header: {
                        Text("整合包")
                    } footer: {
                        Text(packCompatibilityMode
                             ? "跳过模组兼容性检查，部分模组可能无法运行。"
                             : "导出已保存的模组、资源包、光影和配置，不含存档。")
                    }
                }
            }
            .onAppear { gameMenu.load() }
            .navigationTitle(editing ? "编辑实例" : "添加实例")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("取消") { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(editing ? "保存" : "创建") {
                        if isFabric && (!editing || profile != model.text("profile")) { warning = true }
                        else { save() }
                    }
                    .disabled(gameMenu.busy || loadingIcon || name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }
            }
            .sheet(isPresented: $photos) {
                HomePhotoPicker { provider in
                    photos = false
                    guard let provider else { return }
                    loadingIcon = true
                    iconFailed = false
                    provider.loadObject(ofClass: UIImage.self) { value, _ in
                        DispatchQueue.main.async {
                            loadingIcon = false
                            guard let image = value as? UIImage, min(image.size.width, image.size.height) > 0
                            else { iconFailed = true; return }
                            let scale = 256 / min(image.size.width, image.size.height)
                            let size = CGSize(width: image.size.width * scale, height: image.size.height * scale)
                            let format = UIGraphicsImageRendererFormat()
                            format.scale = 1
                            icon = UIGraphicsImageRenderer(size: CGSize(width: 256, height: 256), format: format)
                                .image { _ in image.draw(in: CGRect(x: (256 - size.width) / 2,
                                    y: (256 - size.height) / 2, width: size.width, height: size.height)) }
                        }
                    }
                }
            }
            .alert("Fabric 实例提示", isPresented: $warning) {
                Button("取消", role: .cancel) {}
                Button(editing ? "继续保存" : "继续创建") { save() }
            } message: {
                Text("Fabric 实例支持单人及多人游戏。Fabric JAR 转换效果无法预测，请谨慎使用。")
            }
        }
        .navigationViewStyle(.stack)
    }

    private func save() {
        model.action("saveInstance", [
            "name": name.trimmingCharacters(in: .whitespacesAndNewlines),
            "profile": profile,
            "useSharedResources": sharedResources,
            "useSharedKeymap": sharedKeymap,
            "useSharedGameSettings": sharedGameSettings,
            "menu": gameMenu.change,
            "icon": icon as Any,
        ])
    }
}

private struct HomeEditor: View {
    @ObservedObject var model: LauncherPageModel
    @State private var photos = false
    @State private var files = false
    @State private var changedImage = false
    @State private var busy = false
    @State private var error: String?

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Button("取消") { model.action("closeEditor", [:]) }
                Spacer()
                if busy { ProgressView() }
                Spacer()
                Button("保存", action: save).font(.headline)
                    .accessibilityIdentifier("nclr.background.save")
            }
            .frame(minHeight: 44)
            Divider()
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    Text("启动器背景").font(.headline)
                    Menu {
                        Button { photos = true } label: { Label("从相册选择", systemImage: "photo") }
                        Button { files = true } label: { Label("从文件导入", systemImage: "folder") }
                    } label: {
                        Label(model.background == nil ? "导入图片" : "更换图片", systemImage: "photo.badge.plus")
                            .frame(maxWidth: .infinity)
                    }
                    .buttonStyle(.bordered)
                    if model.background != nil {
                        Button("恢复空岛背景") {
                            model.background = nil
                            changedImage = true
                        }
                    }
                    Divider()
                    Text("3D 人物").font(.headline)
                    Text("拖动右侧人物调整位置").font(.caption).foregroundStyle(.secondary)
                    slider("大小", $model.placement.scale, 0.5...2, 100, "%")
                    slider("默认朝向", $model.placement.yaw, -180...180, 1, "°")
                    let layout = model.placement.layout(in: model.previewSize)
                    positionSlider("水平位置", $model.placement.x, layout.horizontal)
                    positionSlider("垂直位置", $model.placement.feet, layout.vertical)
                    Button("重置人物") { model.placement = HomePlacement() }
                        .frame(minHeight: 44)
                }
                .padding(.vertical, 14)
            }
        }
        .font(.subheadline)
        .padding(.horizontal, 14)
        .background(.regularMaterial, ignoresSafeAreaEdges: .all)
        .disabled(busy)
        .sheet(isPresented: $photos) {
            HomePhotoPicker { provider in
                photos = false
                guard let provider else { return }
                busy = true
                provider.loadFileRepresentation(forTypeIdentifier: UTType.image.identifier) { url, _ in
                    let image = url.flatMap(HomeBackground.read)
                    DispatchQueue.main.async { finishImport(image) }
                }
            }
        }
        .fileImporter(isPresented: $files, allowedContentTypes: [.image]) { result in
            guard case .success(let url) = result else { error = "无法打开图片文件"; return }
            busy = true
            Task {
                let image = await Task.detached(priority: .userInitiated) {
                    let access = url.startAccessingSecurityScopedResource()
                    defer { if access { url.stopAccessingSecurityScopedResource() } }
                    return HomeBackground.read(url)
                }.value
                finishImport(image)
            }
        }
        .alert("启动器背景", isPresented: Binding(get: { error != nil }, set: { if !$0 { error = nil } })) {
            Button("好") { error = nil }
        } message: { Text(error ?? "") }
    }

    private func positionSlider(_ title: String, _ value: Binding<CGFloat>, _ range: ClosedRange<CGFloat>) -> some View {
        // The full track spans only reachable positions, including at maximum zoom.
        let span = range.upperBound - range.lowerBound
        let fraction = Binding<CGFloat>(
            get: { min(1, max(0, (value.wrappedValue - range.lowerBound) / span)) },
            set: { value.wrappedValue = range.lowerBound + $0 * span }
        )
        return slider(title, fraction, 0...1, 100, "%")
    }

    private func slider(_ title: String, _ value: Binding<CGFloat>, _ range: ClosedRange<CGFloat>,
                        _ factor: CGFloat, _ suffix: String) -> some View {
        VStack(spacing: 0) {
            HStack {
                Text(title)
                Spacer()
                Text("\(Int((value.wrappedValue * factor).rounded()))\(suffix)").monospacedDigit()
            }.font(.caption)
            Slider(value: value, in: range, step: 1 / factor).accessibilityLabel(title)
        }
    }

    private func finishImport(_ image: CGImage?) {
        busy = false
        guard let image else { error = "无法读取图片，请选择其他图片。"; return }
        model.background = image
        changedImage = true
    }

    private func save() {
        busy = true
        Task {
            do {
                let data = try JSONEncoder().encode(model.placement)
                if changedImage {
                    let image = model.background
                    try await Task.detached(priority: .userInitiated) { try HomeBackground.write(image) }.value
                }
                UserDefaults.standard.set(data, forKey: HomePlacement.key)
                model.action("closeEditor", [:])
            } catch {
                busy = false
                self.error = "保存失败，请检查可用空间后重试。"
            }
        }
    }
}

private struct LauncherRow: Identifiable {
    let package: LocalPackage
    let id: String
    let title: String
    let detail: String
    let badge: String
    let index: Int
    let current: Bool
    let enabled: Bool
    let converted: Bool
    let stateReport: Bool
    let warning: Bool
    let icon: UIImage?
    let canEdit: Bool
    let canDelete: Bool

    init?(_ record: [String: Any]) {
        guard let id = record["id"] as? String, let title = record["title"] as? String,
              let detail = record["detail"] as? String else { return nil }
        package = LocalPackage(record)
        self.id = id
        self.title = title
        self.detail = detail
        badge = record["badge"] as? String ?? ""
        index = record["index"] as? Int ?? 0
        current = record["current"] as? Bool ?? false
        enabled = record["enabled"] as? Bool ?? false
        converted = record["converted"] as? Bool ?? false
        stateReport = record["stateReport"] as? Bool ?? false
        warning = record["warning"] as? Bool ?? false
        icon = record["icon"] as? UIImage
        canEdit = record["canEdit"] as? Bool ?? false
        canDelete = record["canDelete"] as? Bool ?? false
    }
}

private struct InstanceDropDelegate: DropDelegate {
    let row: LauncherRow
    @Binding var dragging: String?
    let rows: [LauncherRow]
    let action: (String, [String: Any]) -> Void

    func validateDrop(info: DropInfo) -> Bool { dragging != nil }
    func dropUpdated(info: DropInfo) -> DropProposal? { DropProposal(operation: .move) }
    func performDrop(info: DropInfo) -> Bool {
        defer { dragging = nil }
        guard let from = rows.firstIndex(where: { $0.id == dragging }), from != row.index else { return false }
        withAnimation { action("move", ["from": from, "to": row.index]) }
        return true
    }
}

/// Virtual cursor images keep their original pixels. UIKit and the HUD both fit
/// the long edge to the same number of points, independent of device scale.
private enum VirtualCursor {
    static let sizeKey = "NCLRVirtualCursorPoints"
    static let styleKey = "NCLRVirtualCursorStyle"
    static let customKey = "NCLRLastCustomCursor"
    static let limit = 8 * 1024 * 1024
    static let sizes = 8...48
    static let directory = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
        .appendingPathComponent("cursor-styles", isDirectory: true)

    static var points: Int {
        let value = UserDefaults.standard.integer(forKey: sizeKey)
        return sizes.contains(value) ? value : 22
    }

    private static func customFiles() throws -> [URL] {
        let files = try FileManager.default.contentsOfDirectory(
            at: directory, includingPropertiesForKeys: [.isRegularFileKey, .isSymbolicLinkKey],
            options: [.skipsHiddenFiles])
        return files.filter { file in
            guard ["png", "ani"].contains(file.pathExtension.lowercased()),
                  let info = try? file.resourceValues(forKeys: [.isRegularFileKey, .isSymbolicLinkKey])
            else { return false }
            return info.isRegularFile == true && info.isSymbolicLink != true
        }.sorted { $0.lastPathComponent < $1.lastPathComponent }
    }

    static var styles: [String] {
        ["dot", "arrow"] + ((try? customFiles()) ?? []).map(\.lastPathComponent)
    }

    static func remove(_ style: String) throws {
        guard let file = try customFiles().first(where: { $0.lastPathComponent == style }) else {
            throw CursorError("找不到该指针文件，请重新打开触控设置。")
        }
        try FileManager.default.removeItem(at: file)
    }

    static func title(_ style: String) -> String {
        switch style {
        case "dot": return "小圆点"
        case "arrow": return "箭头"
        default: return String(style.dropLast(4))
        }
    }

    static func url(_ style: String) -> URL? {
        switch style {
        case "dot": return Bundle.main.url(forResource: "NCLRMenuCursorDot", withExtension: "png")
        case "arrow": return Bundle.main.url(forResource: "NCLRMenuCursor", withExtension: "png")
        default: return directory.appendingPathComponent(style)
        }
    }

    struct CursorError: LocalizedError {
        let message: String
        init(_ message: String) { self.message = message }
        var errorDescription: String? { message }
    }

    final class Artwork: Sendable {
        let data: Data
        let frames: [CGImage]
        let steps: [NCLRAniStep]
        let started = ProcessInfo.processInfo.systemUptime

        init(data: Data, frames: [CGImage], steps: [NCLRAniStep]) {
            self.data = data
            self.frames = frames
            self.steps = steps
        }

        func currentFrame() -> CGImage {
            let total = steps.reduce(UInt64(0)) { $0 + UInt64($1.ticks) }
            guard total > 0 else { return frames[0] }
            var tick = UInt64(max(0, ProcessInfo.processInfo.systemUptime - started) * 60) % total
            for step in steps {
                if tick < UInt64(step.ticks) { return frames[Int(step.index)] }
                tick -= UInt64(step.ticks)
            }
            return frames[0]
        }
    }

    // Retain at most one decoded cursor. Compare bytes so an externally
    // replaced file cannot reuse stale frames, even with the same filename.
    private static let cache: NSCache<NSString, Artwork> = {
        let cache = NSCache<NSString, Artwork>()
        cache.countLimit = 1
        return cache
    }()

    static func read(_ url: URL) throws -> Artwork {
        let ext = url.pathExtension.lowercased()
        guard ext == "png" || ext == "ani" else {
            throw CursorError("请选择静态 PNG 图片或 ANI 动态指针。")
        }
        let info = try url.resourceValues(forKeys: [.fileSizeKey, .isRegularFileKey, .isSymbolicLinkKey])
        guard info.isRegularFile == true, info.isSymbolicLink != true else {
            throw CursorError("请选择普通文件，不能导入文件夹或链接。")
        }
        guard (info.fileSize ?? 0) <= limit else { throw CursorError("指针文件不能超过 8 MB。") }
        let handle = try FileHandle(forReadingFrom: url)
        defer { try? handle.close() }
        var data = Data()
        while let block = try handle.read(upToCount: min(256 * 1024, limit + 1 - data.count)), !block.isEmpty {
            data.append(block)
            guard data.count <= limit else { throw CursorError("指针文件不能超过 8 MB。") }
        }
        guard !data.isEmpty else { throw CursorError("所选文件为空。") }
        if let cached = cache.object(forKey: ext as NSString), cached.data == data { return cached }
        let art = try parse(data, animated: ext == "ani")
        cache.setObject(art, forKey: ext as NSString)
        return art
    }

    private static func parse(_ data: Data, animated: Bool) throws -> Artwork {
        if animated {
            var ani = NCLRAni()
            let valid = data.withUnsafeBytes { (bytes: UnsafeRawBufferPointer) in
                NCLRAniParse(bytes.bindMemory(to: UInt8.self).baseAddress, bytes.count, &ani)
            }
            guard valid else {
                throw CursorError("ANI 数据无效或超出限制。最多支持 128 帧、1024 个播放步骤，所有帧合计不超过 4194304 像素。")
            }
            var frames: [CGImage] = []
            for index in 0..<ani.frameCount {
                let entry = NCLRAniGetFrame(&ani, index)
                let start = Int(entry.offset)
                let bytes = data.subdata(in: start..<(start + Int(entry.length)))
                guard let image = icon(bytes, entry) else {
                    throw CursorError("无法解码 ANI 的第 \(index + 1) 帧，请检查图片格式。")
                }
                frames.append(image)
            }
            var steps: [NCLRAniStep] = []
            for index in 0..<ani.stepCount { steps.append(NCLRAniGetStep(&ani, index)) }
            return Artwork(data: data, frames: frames, steps: steps)
        }
        let image = try decode(data, png: true, maxSide: 1024)
        return Artwork(data: data, frames: [image], steps: [])
    }

    private static func decode(_ data: Data, png: Bool, maxSide: Int) throws -> CGImage {
        guard let source = CGImageSourceCreateWithData(data as CFData, nil),
              !png || CGImageSourceGetType(source) as String? == UTType.png.identifier else {
            throw CursorError("文件内容与图片格式不符，请检查文件是否损坏。")
        }
        guard CGImageSourceGetCount(source) == 1 else {
            throw CursorError("请选择单帧静态 PNG，动态指针请使用 ANI。")
        }
        guard let props = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
              let width = props[kCGImagePropertyPixelWidth] as? Int,
              let height = props[kCGImagePropertyPixelHeight] as? Int else {
            throw CursorError("无法读取图片尺寸。")
        }
        guard (1...maxSide).contains(width), (1...maxSide).contains(height) else {
            throw CursorError("PNG 尺寸不能超过 1024 × 1024 像素。")
        }
        guard let image = CGImageSourceCreateImageAtIndex(source, 0, nil),
              CGImageSourceGetStatusAtIndex(source, 0) == .statusComplete else {
            throw CursorError("图片数据不完整或已损坏。")
        }
        return image
    }

    private static func icon(_ data: Data, _ frame: NCLRAniFrame) -> CGImage? {
        let png = data.starts(with: [137, 80, 78, 71, 13, 10, 26, 10])
        var encoded = data
        if !png {
            // ImageIO accepts Windows DIB frames in a single-entry ICO container.
            guard data.count >= 40 else { return nil }
            func word(_ i: Int) -> UInt32 {
                data.withUnsafeBytes { (buf: UnsafeRawBufferPointer) in
                    NCLRAniU32(buf.bindMemory(to: UInt8.self).baseAddress!.advanced(by: i))
                }
            }
            guard word(0) >= 40, word(0) <= frame.length, word(4) == frame.width,
                  word(8) == 2 * frame.height else { return nil }
            encoded = Data([0, 0, 1, 0, 1, 0, UInt8(truncatingIfNeeded: frame.width),
                            UInt8(truncatingIfNeeded: frame.height), 0, 0, 1, 0, data[14], data[15]])
            encoded.appendWord(frame.length)
            encoded.appendWord(22)
            encoded.append(data)
        }
        guard let image = try? decode(encoded, png: png, maxSide: 256),
              image.width == Int(frame.width), image.height == Int(frame.height) else { return nil }
        return image
    }

    // The original ANI stays in Documents. The HUD gets one atomic snapshot
    // of the step table and lossless PNGs, so it never decodes in the draw loop.
    static func customGameURL() -> URL? {
        guard let saved = UserDefaults.standard.string(forKey: styleKey),
              saved != "arrow", saved != "dot",
              let file = try? customFiles().first(where: { $0.lastPathComponent == saved }),
              let art = try? read(file) else { return nil }
        if art.steps.isEmpty { return file }
        var cache = Data("NCA1".utf8)
        cache.appendWord(UInt32(art.frames.count))
        cache.appendWord(UInt32(art.steps.count))
        for step in art.steps {
            cache.appendWord(step.index)
            cache.appendWord(step.ticks)
        }
        for frame in art.frames {
            guard let png = UIImage(cgImage: frame).pngData() else { return nil }
            cache.appendWord(UInt32(png.count))
            cache.append(png)
        }
        let temp = FileManager.default.temporaryDirectory.appendingPathComponent("NCLR-cursor.nclra")
        do {
            try cache.write(to: temp, options: .atomic)
            return temp
        } catch { return nil }
    }

    static func importCursor(_ url: URL) throws -> (name: String, artwork: Artwork, duplicate: Bool) {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        let artwork = try read(url)
        let files = FileManager.default
        try files.createDirectory(at: directory, withIntermediateDirectories: true)
        let ext = "." + url.pathExtension.lowercased()
        for file in try customFiles() where file.lastPathComponent.lowercased().hasSuffix(ext) {
            guard let info = try? file.resourceValues(forKeys: [.fileSizeKey]),
                  info.fileSize == artwork.data.count else { continue }
            if let bytes = try? Data(contentsOf: file, options: .mappedIfSafe), bytes == artwork.data {
                return (file.lastPathComponent, artwork, true)
            }
        }
        let stem = url.deletingPathExtension().lastPathComponent
        let base = stem.hasPrefix(".") ? "指针" : stem
        var name = base + ext
        var suffix = 2
        while files.fileExists(atPath: directory.appendingPathComponent(name).path) {
            name = "\(base) (\(suffix))" + ext
            suffix += 1
        }
        try artwork.data.write(to: directory.appendingPathComponent(name), options: .atomic)
        return (name, artwork, false)
    }
}

private extension Data {
    mutating func appendWord(_ value: UInt32) {
        Swift.withUnsafeBytes(of: value.littleEndian) { append(contentsOf: $0) }
    }
}

private struct VirtualCursorPreview: View {
    let art: VirtualCursor.Artwork
    let points: Int

    private func picture(_ frame: CGImage) -> some View {
        Image(decorative: frame, scale: 1)
            .resizable().interpolation(.none).scaledToFit()
            .frame(width: CGFloat(points), height: CGFloat(points))
    }

    var body: some View {
        if art.frames.count == 1 {
            picture(art.frames[0])
        } else {
            TimelineView(.animation(minimumInterval: 1.0 / 60.0)) { _ in
                picture(art.currentFrame())
            }
        }
    }
}

// Use the layout editor's native trigger-mode control and 44 pt height.
private struct CursorStyleSegments: UIViewRepresentable {
    let selection: Int
    let select: (Int) -> Void

    final class Coordinator: NSObject {
        var parent: CursorStyleSegments
        init(_ parent: CursorStyleSegments) { self.parent = parent }

        @objc func changed(_ control: UISegmentedControl) {
            let next = control.selectedSegmentIndex
            // Keep the current style if the importer is cancelled or loading fails.
            control.selectedSegmentIndex = parent.selection
            parent.select(next)
        }
    }

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeUIView(context: Context) -> UISegmentedControl {
        let control = UISegmentedControl(items: ["小圆点", "箭头", "自定义"])
        control.accessibilityLabel = "鼠标样式"
        control.accessibilityIdentifier = "nclr.touch.cursorStyle"
        control.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        control.addTarget(context.coordinator, action: #selector(Coordinator.changed(_:)), for: .valueChanged)
        return control
    }

    func updateUIView(_ control: UISegmentedControl, context: Context) {
        context.coordinator.parent = self
        control.selectedSegmentIndex = selection
        control.isEnabled = context.environment.isEnabled
    }
}

private struct VirtualCursorOptions: View {
    @ObservedObject var model: LauncherPageModel
    @State private var styles: [String] = []
    @State private var selectedSegment = 1
    @State private var lastCustom: String?
    @State private var points = VirtualCursor.points
    @State private var preview: VirtualCursor.Artwork?
    @State private var busy = false
    @State private var failure: String?
    @State private var pendingRemoval: String?
    @State private var duplicate = false

    private var title: String {
        lastCustom.map(VirtualCursor.title) ?? "已导入"
    }

    private func apply(_ style: String, artwork: VirtualCursor.Artwork) {
        duplicate = false
        switch style {
        case "dot": selectedSegment = 0
        case "arrow": selectedSegment = 1
        default:
            selectedSegment = 2
            lastCustom = style
            UserDefaults.standard.set(style, forKey: VirtualCursor.customKey)
        }
        preview = artwork
        UserDefaults.standard.set(style, forKey: VirtualCursor.styleKey)
    }

    private func select(_ style: String) {
        guard styles.contains(style), let url = VirtualCursor.url(style) else { return }
        do {
            apply(style, artwork: try VirtualCursor.read(url))
        } catch {
            failure = error.localizedDescription
        }
    }

    private func restoreStyle() {
        points = VirtualCursor.points
        styles = VirtualCursor.styles
        let defaults = UserDefaults.standard
        lastCustom = defaults.string(forKey: VirtualCursor.customKey).flatMap {
            styles.dropFirst(2).contains($0) ? $0 : nil
        }
        if let saved = defaults.string(forKey: VirtualCursor.styleKey), styles.contains(saved),
           let url = VirtualCursor.url(saved), let art = try? VirtualCursor.read(url) {
            apply(saved, artwork: art)
        } else {
            select("arrow")
        }
    }

    private func remove(_ name: String) {
        do {
            try VirtualCursor.remove(name)
            styles = VirtualCursor.styles
            if lastCustom == name {
                lastCustom = nil
                UserDefaults.standard.removeObject(forKey: VirtualCursor.customKey)
            }
            if UserDefaults.standard.string(forKey: VirtualCursor.styleKey) == name {
                select("arrow")
            }
            duplicate = false
        } catch {
            failure = "删除失败。" + error.localizedDescription
        }
    }

    private func refreshCursorFolder() {
        do {
            try FileManager.default.createDirectory(at: VirtualCursor.directory, withIntermediateDirectories: true)
            let old = styles
            styles = VirtualCursor.styles
            if let lastCustom, !styles.contains(lastCustom) {
                self.lastCustom = nil
                UserDefaults.standard.removeObject(forKey: VirtualCursor.customKey)
                if UserDefaults.standard.string(forKey: VirtualCursor.styleKey) == lastCustom {
                    select("arrow")
                    selectedSegment = 2
                }
            }
            if old != styles { duplicate = false }
        } catch {
            failure = error.localizedDescription
        }
    }

    private func importPendingCopy() {
        guard let url = model.pendingCursorCopy else { return }
        model.pendingCursorCopy = nil
        busy = true
        model.cursorLog("reading and validating")
        Task {
            defer { busy = false }
            do {
                let imported = try await Task.detached(priority: .userInitiated) {
                    try VirtualCursor.importCursor(url)
                }.value
                model.cursorLog(imported.duplicate ? "reused existing file" : "saved new file")
                styles = VirtualCursor.styles
                apply(imported.name, artwork: imported.artwork)
                duplicate = imported.duplicate
                model.cursorLog("preview updated")
            } catch {
                let reason = error as NSError
                model.cursorLog("import failed \(reason.domain) \(reason.code)")
                if (error as? CocoaError)?.code == .fileWriteOutOfSpace {
                    failure = "存储空间不足，无法保存指针文件。"
                } else {
                    failure = error.localizedDescription
                }
            }
        }
    }

    private func selectSegment(_ segment: Int) {
        switch segment {
        case 0: select("dot")
        case 1: select("arrow")
        case 2:
            selectedSegment = 2
            refreshCursorFolder()
            duplicate = false
            if let lastCustom, styles.contains(lastCustom) {
                select(lastCustom)
            } else if let first = styles.dropFirst(2).first {
                select(first)
            }
        default: break
        }
    }

    private var importedStyles: some View {
        Menu {
            ForEach(styles.dropFirst(2), id: \.self) { style in
                Button { select(style) } label: {
                    if lastCustom == style {
                        Label(style, systemImage: "checkmark")
                    } else {
                        Text(verbatim: style)
                    }
                }
            }
        } label: {
            HStack(spacing: 4) {
                Text(title).lineLimit(1).truncationMode(.middle)
                Image(systemName: "chevron.down").font(.caption)
            }
            .foregroundColor(model.color("current"))
        }
        .disabled(busy)
        .accessibilityIdentifier("nclr.touch.importedCursors")
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 8) {
                Text("虚拟鼠标").foregroundColor(model.color("ink")).accessibilityHidden(true)
                Spacer(minLength: 0)
                ZStack {
                    RoundedRectangle(cornerRadius: 10).fill(Color(white: 0.45))
                    if let art = preview {
                        VirtualCursorPreview(art: art, points: points)
                    }
                }
                .frame(width: 60, height: 60)
                .accessibilityHidden(true)
                if let toggle = model.values["virtualMouse"] as? UISwitch {
                    ExistingPageView(view: toggle).frame(width: toggle.intrinsicContentSize.width, height: 44)
                }
            }
            Text("打开后，拖动屏幕移动指针。关闭后，拖动屏幕转动视角。")
                .font(.system(size: 11)).foregroundColor(model.color("subdued"))
            if !model.flag("virtualMouseEnabled"), let toggle = model.values["showTouchCursor"] as? UISwitch {
                HStack(spacing: 8) {
                    Text("显示指针").accessibilityHidden(true)
                    Spacer(minLength: 0)
                    ExistingPageView(view: toggle).frame(width: toggle.intrinsicContentSize.width, height: 44)
                }
                Text("在菜单和背包中显示触点位置，松手后指针留在原处。")
                    .font(.system(size: 11)).foregroundColor(model.color("subdued"))
            }
            HStack {
                Text("鼠标样式").fixedSize()
                Spacer(minLength: 4)
                if selectedSegment == 2 && styles.count > 2 { importedStyles }
            }.padding(.top, 8)
            CursorStyleSegments(selection: selectedSegment, select: selectSegment)
                .frame(maxWidth: .infinity).frame(height: 44)
                .disabled(busy || styles.isEmpty)
            if selectedSegment == 2 {
                HStack(spacing: 4) {
                    Button {
                        duplicate = false
                        if !model.pickCursor() {
                            failure = "暂时无法打开文件选择器，请关闭其他窗口后重试。"
                        }
                    } label: {
                        Label("添加新样式（PNG / ANI）", systemImage: "plus.circle")
                            .font(.system(size: 13, weight: .semibold))
                            .fixedSize(horizontal: false, vertical: true)
                            .frame(minHeight: 44)
                    }
                    .buttonStyle(.plain).foregroundColor(model.color("accent"))
                    .accessibilityIdentifier("nclr.touch.addCursor")
                    Spacer(minLength: 0)
                    if busy {
                        ProgressView()
                    } else if styles.count > 2 {
                        Menu {
                            ForEach(styles.dropFirst(2), id: \.self) { name in
                                Button(name, role: .destructive) { pendingRemoval = name }
                            }
                        } label: {
                            Image(systemName: "trash").frame(width: 44, height: 44)
                        }
                        .accessibilityLabel("删除已导入的指针")
                        .accessibilityIdentifier("nclr.touch.deleteCursor")
                    }
                }
                .disabled(busy)
                Text("也可在“文件”中将 PNG 或 ANI 复制到“我的 iPhone/iPad → NCLR → cursor-styles”，返回后从上方菜单选择。")
                    .font(.caption).foregroundColor(model.color("subdued"))
                    .fixedSize(horizontal: false, vertical: true)
                if duplicate {
                    Text("该指针已导入，已选中现有样式。")
                        .font(.caption).foregroundColor(model.color("subdued"))
                }
            }
            HStack {
                Text("指针大小")
                Spacer()
                Text("\(points) pt").monospacedDigit().foregroundColor(model.color("current"))
            }
            Slider(value: Binding(get: { Double(points) }, set: { value in
                points = Int(value.rounded())
                UserDefaults.standard.set(points, forKey: VirtualCursor.sizeKey)
            }), in: Double(VirtualCursor.sizes.lowerBound)...Double(VirtualCursor.sizes.upperBound), step: 1)
            .frame(height: 44)
            .accessibilityLabel("指针大小").accessibilityValue("\(points) pt")
            .accessibilityIdentifier("nclr.touch.cursorSize")
        }
        .font(.system(size: 14, weight: .semibold))
        .foregroundColor(model.color("ink"))
        .tint(model.color("accent"))
        .onAppear {
            if styles.isEmpty { restoreStyle() }
            if selectedSegment == 2 { refreshCursorFolder() }
            importPendingCopy()
        }
        .onChange(of: model.pendingCursorCopy) { _ in importPendingCopy() }
        .onReceive(NotificationCenter.default.publisher(for: UIApplication.didBecomeActiveNotification)) { _ in
            if selectedSegment == 2 && !busy { refreshCursorFolder() }
        }
        .alert("删除指针样式？", isPresented: Binding(
            get: { pendingRemoval != nil }, set: { if !$0 { pendingRemoval = nil } }
        ), presenting: pendingRemoval) { name in
            Button("取消", role: .cancel) {}
            Button("删除", role: .destructive) { remove(name) }
        } message: { name in
            Text("将删除启动器中的「\(name)」。如果正在使用该样式，将切换到箭头。")
        }
        .alert("无法使用鼠标贴图", isPresented: Binding(get: { failure != nil }, set: { if !$0 { failure = nil } })) {
            Button("好") { failure = nil }
        } message: { Text(failure ?? "") }
    }
}


// The current mod occupies one slot, even when it is the only item in the queue.
private struct WasmActivity: View {
    let completed: CGFloat
    let step: CGFloat
    @State private var advancing = false
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        GeometryReader { proxy in
            let slot = proxy.size.width * step
            let marker = min(slot, max(3, slot * 0.28))
            Capsule()
                .fill(Color.mint.opacity(0.65))
                .frame(width: marker, height: 4)
                .frame(maxHeight: .infinity)
                .offset(x: (slot - marker) * (reduceMotion ? 0.5 : (advancing ? 1 : 0)))
                .animation(reduceMotion ? nil : .easeInOut(duration: 1.1).repeatForever(autoreverses: true),
                           value: advancing)
                .offset(x: proxy.size.width * completed)
        }
        .onAppear { advancing = true }
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}

private struct LauncherPage: View {
    let page: String
    @ObservedObject var model: LauncherPageModel
    @State private var showingModelSettings = false
    @State private var modelTitle = FabricModelSettings().title
    @State private var libraryQuery = ""
    @State private var libraryOrder = LibraryOrder.original
    @State private var libraryFilter = LibraryFilter.all
    @State private var libraryEntries: [LocalPackage: LibraryEntry] = [:]
    @State private var indexing = false
    @AppStorage("nclr.library.tiles") private var libraryTiles = true
    @State private var selectingMods = false
    @State private var confirmingCacheClear = false
    @ObservedObject private var launcherCache = NCLRLauncherCache.shared
    @AppStorage("nclr.shader.clearNextLaunch") private var clearShaderCache = false
    @AppStorage("nclr.shader.metal") private var metalArchive = true
    @AppStorage("nclr.shader.volume") private var volumeOptimization = true
    @AppStorage("nclr.shader.ir") private var shaderIR = true
    @AppStorage("nclr.mods.native.expanded") private var nativeExpanded = true
    @AppStorage("nclr.mods.converted.expanded") private var convertedExpanded = true
    @State private var selectedModIDs: Set<String> = []
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.colorScheme) private var interfaceColorScheme

    var body: some View {
        if page == "home" {
            home
        } else if let title = toolbarTitle {
            LauncherNavigation { toolbarPage(title: title) }
        } else {
            content
        }
    }

    private var toolbarTitle: String? {
        switch page {
        case "versions": return "实例"
        case "mods", "pack": return model.text("title")
        case "touch": return "触控"
        default: return nil
        }
    }

    private func toolbarPage(title: String) -> some View {
        content
            .navigationTitle(selectingMods ? "已选 \(selectedModIDs.count) 项" : title)
            .navigationBarTitleDisplayMode(.inline)
            .onChange(of: model.rows.map(\.id)) { _ in
                if selectingMods { endModSelection() }
            }
            .toolbar {
                ToolbarItem(placement: .navigationBarLeading) {
                    if selectingMods {
                        Button("取消", action: endModSelection)
                            .tint(model.color("toolbarForeground"))
                    }
                }
                ToolbarItemGroup(placement: .primaryAction) {
                    switch page {
                    case "versions":
                        toolbarButton("添加实例", symbol: "plus", action: "add")
                    case "touch":
                        toolbarButton("编辑布局", symbol: "slider.horizontal.3", action: "edit")
                    case "mods" where selectingMods:
                        let allSelected = selectedModIDs.count == visibleRows.count
                        Button(allSelected ? "取消全选" : "全选") {
                            selectedModIDs = allSelected ? [] : Set(visibleRows.map(\.id))
                        }
                        .tint(model.color("toolbarForeground"))
                        Button(role: .destructive) {
                            model.action("deleteSelectedMods", ["ids": Array(selectedModIDs)])
                        } label: {
                            Label("删除所选模组", systemImage: "trash")
                        }
                        .tint(.red)
                        .disabled(selectedModIDs.isEmpty)
                        .accessibilityIdentifier("nclr.mods.deleteSelected")
                    default:
                        if page == "mods" && !model.rows.isEmpty {
                            Button("选择") { selectingMods = true }
                                .disabled(indexing || visibleRows.isEmpty)
                                .tint(model.color("toolbarForeground"))
                                .accessibilityIdentifier("nclr.mods.select")
                        }
                        toolbarButton(page == "mods" ? "导入模组" : "导入",
                                      symbol: "square.and.arrow.down", action: "import")
                        toolbarButton("下载", symbol: "arrow.down.circle", action: "download")
                    }
                }
            }
    }

    private func endModSelection() {
        selectedModIDs.removeAll()
        selectingMods = false
    }

    private func toolbarButton(_ title: String, symbol: String, action: String) -> some View {
        Button { model.action(action, [:]) } label: {
            Label(title, systemImage: symbol)
        }
        .tint(model.color("toolbarForeground"))
    }

    private var content: some View {
        GeometryReader { geometry in
            let width = geometry.size.width
            let margin = width < 560 ? 14.0 : width < 760 ? 18.0 : 24.0
            VStack(spacing: 0) {
                if (page == "mods" || page == "pack") && !model.rows.isEmpty {
                    libraryTools.padding(.horizontal, margin).padding(.vertical, 6)
                }
                ScrollView(showsIndicators: false) {
                    VStack(alignment: .leading, spacing: 14) {
                        switch page {
                        case "versions": versions
                        case "mods", "pack": LazyVStack(spacing: 8) { resources }
                        case "settings": settings
                        case "touch": touch(width: width)
                        default: EmptyView()
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, margin)
                    .padding(.top, page == "mods" || page == "pack" ? 4 : 18)
                    .padding(.bottom, 24 + max(16, geometry.safeAreaInsets.bottom + 12) / 3)
                }
            }
        }
        .background { model.color("canvas").ignoresSafeArea() }
    }

    private var home: some View {
        GeometryReader { geometry in
            let size = CGSize(width: geometry.size.width + geometry.safeAreaInsets.trailing,
                              height: geometry.size.height + geometry.safeAreaInsets.bottom)
            let compact = size.width < 580 || size.height < 380
            let edge: CGFloat = compact ? 12 : size.height > 580 ? 28 : 18
            let barHeight: CGFloat = compact ? 48 : size.height > 580 ? 68 : 56
            let trailing = max(edge, geometry.safeAreaInsets.trailing + 6)
            let cardWidth = min(size.width * 0.218, size.height > 580 ? 172 : 142,
                                max(76, (size.width * 0.515 - trailing - 8) / 2))
            let compactStats = compact || cardWidth < 123
            ZStack {
                if let player = model.values["playerView"] as? UIView {
                    HomePlayer(model: model, player: player, size: size)
                }
                VStack(alignment: .trailing, spacing: 8) {
                    HStack(alignment: .top, spacing: 8) {
                        VStack(spacing: 8) {
                            HStack(spacing: 8) {
                                stat("已启用模组", "puzzlepiece.fill", "modCount", 2, compactStats)
                                stat("游戏实例", "square.stack.3d.up.fill", "versionCount", 1, compactStats)
                            }
                            HStack(spacing: 8) {
                                stat("光影包", "sun.max.fill", "shaderCount", 3, compactStats)
                                stat("资源包", "shippingbox.fill", "packCount", 4, compactStats)
                            }
                        }
                        .frame(width: cardWidth * 2 + 8)
                        if !model.flag("appearancePreview") {
                            HomeNoticeButton(store: .shared, colorScheme: interfaceColorScheme,
                                context: InboxContext(gameHome: model.text("gameHome"),
                                    resourceHome: model.text("resourceHome"), version: model.text("gameVersion"),
                                    colors: model.colors))
                                .frame(height: compactStats ? 46 : 56)
                        } else {
                            Color.clear.frame(width: 44, height: 44)
                        }
                    }
                    // Keep the lower controls inside the safe area. The bell occupies
                    // the free corner beside the first row, above the camera cutout.
                    .padding(.trailing, min(edge, 14) - trailing)
                    Spacer(minLength: 0)
                    if model.flag("progressVisible") || !model.text("status").isEmpty {
                        statusBar
                    }
                    HStack(spacing: 10) {
                        versionPicker(height: barHeight)
                            .frame(width: min(size.width * 0.40, 290))
                        Spacer(minLength: 0)
                        launchButton(height: barHeight)
                            .frame(width: min(size.width * 0.32, 244))
                    }
                    if model.flag("memoryExit") {
                        Label("上次游戏疑似因可用内存不足而闪退，建议调低渲染距离。", systemImage: "exclamationmark.triangle.fill")
                            .font(.caption.weight(.medium))
                            .foregroundStyle(.yellow)
                            .multilineTextAlignment(.leading)
                            .fixedSize(horizontal: false, vertical: true)
                            .padding(.horizontal, 10).padding(.vertical, 5)
                            .frame(maxWidth: 320, alignment: .trailing)
                            .background(.black.opacity(0.65), in: RoundedRectangle(cornerRadius: 9))
                            .accessibilityIdentifier("nclr.home.memoryExit")
                    }
                }
                .padding(.leading, edge)
                .padding(.trailing, trailing)
                .padding(.top, edge)
                .padding(.bottom, max(edge, geometry.safeAreaInsets.bottom + 4))
                .foregroundStyle(.white)
                .environment(\.colorScheme, .dark)
                .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
                .allowsHitTesting(!model.flag("appearancePreview"))
                .accessibilityHidden(model.flag("appearancePreview"))
            }
            .frame(width: size.width, height: size.height)
            .clipped()
        }
    }

    private func stat(_ title: String, _ symbol: String, _ key: String, _ page: Int, _ compact: Bool) -> some View {
        Button { model.action("open", ["page": page]) } label: {
            HStack(spacing: compact ? 5 : 9) {
                if !compact {
                    Image(systemName: symbol).font(.system(size: 19, weight: .semibold))
                        .foregroundStyle(.white.opacity(0.85)).frame(width: 23)
                }
                VStack(alignment: .leading, spacing: 1) {
                    Text(title).font(.caption.weight(.semibold))
                    Text(model.text(key)).font(.system(.title3, design: .rounded).bold()).monospacedDigit()
                }
                .lineLimit(1).minimumScaleFactor(0.65)
                Spacer(minLength: 0)
                Image(systemName: "chevron.right").font(.system(size: 10, weight: .bold))
            }
            .padding(.horizontal, compact ? 9 : 12)
            .frame(maxWidth: .infinity, minHeight: compact ? 46 : 56)
            .homeGlass(radius: 18)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(title + "，" + model.text(key))
        .accessibilityIdentifier("nclr.home." + key)
    }

    private func versionPicker(height: CGFloat) -> some View {
        Menu {
            ForEach(model.rows) { row in
                Button { model.action("select", ["index": row.index]) } label: {
                    Label(row.title + " · " + row.detail, systemImage: row.current ? "checkmark" : "cube")
                }
            }
            Divider()
            Button { model.action("open", ["page": 1]) } label: {
                Label("管理实例", systemImage: "square.stack.3d.up")
            }
        } label: {
            HStack(spacing: 9) {
                if let custom = model.rows.first(where: { $0.current })?.icon {
                    Image(uiImage: custom).resizable().scaledToFill()
                        .frame(width: height * 0.65, height: height * 0.65)
                        .clipShape(RoundedRectangle(cornerRadius: 8))
                } else if let icon = model.values["block"] as? UIImage {
                    Image(uiImage: icon).resizable().interpolation(.none)
                        .frame(width: height * 0.65, height: height * 0.65)
                } else {
                    Image(systemName: "cube.fill")
                }
                VStack(alignment: .leading, spacing: 2) {
                    Text(model.text("title")).font(.headline)
                    Text(model.text("subtitle")).font(.caption).foregroundStyle(.white.opacity(0.9))
                }
                .lineLimit(1).minimumScaleFactor(0.7)
                Spacer(minLength: 0)
                Image(systemName: "chevron.down").font(.caption.bold())
            }
            .padding(.leading, 12).padding(.trailing, 17)
            .frame(maxWidth: .infinity).frame(height: height)
            .homeGlass(radius: height / 2)
        }
        .buttonStyle(.plain)
        .disabled(model.flag("launchDisabled"))
        .accessibilityIdentifier("nclr.home.version")
    }

    private func launchButton(height: CGFloat) -> some View {
        let disabled = model.flag("launchDisabled")
        return Button { model.action("launch", [:]) } label: {
            HStack(spacing: 9) {
                if disabled { ProgressView().tint(.white) }
                else { Image(systemName: "play.fill") }
                Text(model.text("launchTitle")).lineLimit(1).minimumScaleFactor(0.63)
            }
            .font(.system(size: height * 0.33, weight: .bold))
            .padding(.horizontal, 12)
            .frame(maxWidth: .infinity).frame(height: height)
            .homeGlass(radius: height / 2, primary: true)
            .shadow(color: .black.opacity(0.2), radius: 6, y: 3)
        }
        .buttonStyle(.plain)
        .disabled(disabled)
        .accessibilityIdentifier("nclr.home.launch")
    }

    private var statusBar: some View {
        HStack(spacing: 10) {
            VStack(alignment: .leading, spacing: 6) {
                Text(model.text("status")).font(.caption.weight(.medium)).lineLimit(2)
                if model.flag("progressVisible") {
                    let progress = min(1, max(0, model.values["progress"] as? Float ?? 0))
                    ProgressView(value: progress)
                        .tint(.mint)
                        .overlay {
                            if let step = model.values["wasmStep"] as? Float, step > 0 {
                                WasmActivity(completed: CGFloat(progress), step: CGFloat(step))
                            }
                        }
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            if model.flag("cancelVisible") {
                Button("取消下载") { model.action("cancel", [:]) }
                    .font(.subheadline.bold()).buttonStyle(.plain).frame(minHeight: 44)
            }
        }
        .padding(.horizontal, 16).padding(.vertical, model.flag("cancelVisible") ? 2 : 10)
        .homeGlass(radius: 16, interactive: false)
    }

    @State private var draggingInstance: String?

    private var versions: some View {
        Group {
            ForEach(model.rows) { row in
                card {
                    HStack(spacing: 12) {
                        Group {
                            if let icon = row.icon {
                                Image(uiImage: icon).resizable().scaledToFill()
                            } else {
                                Image(systemName: "cube.fill")
                                    .resizable().scaledToFit().padding(9)
                                    .foregroundStyle(model.color("accent"))
                            }
                        }
                        .frame(width: 42, height: 42)
                        .background(model.color("raised"), in: RoundedRectangle(cornerRadius: 11))
                        .clipShape(RoundedRectangle(cornerRadius: 11))
                        rowTitle(row).padding(.vertical, 14)
                        button(row.current ? "当前" : "选择", width: 80) {
                            model.action("select", ["index": row.index])
                        }
                        Menu {
                            if row.canEdit {
                                Button { model.action("edit", ["index": row.index]) } label: {
                                    Label("编辑", systemImage: "pencil")
                                }
                            }
                            if row.canDelete {
                                Button(role: .destructive) { model.action("delete", ["index": row.index]) } label: {
                                    Label("删除", systemImage: "trash")
                                }
                            }
                            Button { model.action("move", ["from": row.index, "to": max(0, row.index - 1)]) } label: {
                                Label("上移", systemImage: "arrow.up")
                            }
                            .disabled(row.index == 0)
                            Button { model.action("move", ["from": row.index, "to": min(model.rows.count - 1, row.index + 1)]) } label: {
                                Label("下移", systemImage: "arrow.down")
                            }
                            .disabled(row.index == model.rows.count - 1)
                        } label: {
                            Image(systemName: "ellipsis.circle")
                                .font(.title3)
                                .foregroundStyle(model.color("toolbarForeground"))
                                .frame(width: 38, height: 44)
                        }
                    }
                    .padding(.leading, 16)
                    .padding(.trailing, 14)
                    .contentShape(Rectangle())
                    .onDrag {
                        draggingInstance = row.id
                        return NSItemProvider(object: row.id as NSString)
                    }
                    .onDrop(of: [.text], delegate: InstanceDropDelegate(row: row, dragging: $draggingInstance,
                                                                         rows: model.rows, action: model.action))
                }
            }
            if model.flag("progressVisible") {
                card {
                    HStack(spacing: 8) {
                        VStack(alignment: .leading, spacing: 9) {
                            text(model.text("status"), 11, .semibold, "progressLabel")
                            progress(track: "versionTrack", tint: "versionProgress")
                        }
                        button("取消", font: 11, width: 56, height: 44) { model.action("cancel", [:]) }
                            .disabled(!model.flag("cancelEnabled"))
                    }
                    .padding(.leading, 16)
                    .padding(.trailing, 14)
                    .padding(.vertical, 13)
                    .frame(minHeight: 56)
                }
            }
        }
    }

    private var filtered: Bool { !searchTerm.isEmpty || libraryFilter != .all }
    private var searchTerm: String { libraryQuery.trimmingCharacters(in: .whitespacesAndNewlines) }

    private var visibleRows: [LauncherRow] {
        let term = searchTerm
        let matches = model.rows.filter { row in
            switch libraryFilter {
            case .enabled where !row.enabled, .disabled where row.enabled, .warning where !row.warning: return false
            default: break
            }
            if term.isEmpty { return true }
            let item = row.package
            let entry = libraryEntries[item]
            return [item.title, item.identifier, item.version, entry?.name, entry?.author, entry?.version]
                .compactMap { $0 }.contains { $0.localizedStandardContains(term) }
        }
        if libraryOrder == .original { return matches }
        return matches.sorted { left, right in
            let a = left.package, b = right.package
            switch libraryOrder {
            case .largest where a.bytes != b.bytes: return a.bytes > b.bytes
            case .recent where a.modified != b.modified: return a.modified > b.modified
            case .name:
                let comparison = (libraryEntries[a]?.name ?? a.fallback)
                    .localizedStandardCompare(libraryEntries[b]?.name ?? b.fallback)
                if comparison != .orderedSame { return comparison == .orderedAscending }
            default: break
            }
            return left.index < right.index
        }
    }

    private var libraryTools: some View {
        let rows = model.rows
        let items = rows.map(\.package)
        let requested = (!searchTerm.isEmpty || libraryOrder == .name) ? items : []
        return LibraryTools(query: $libraryQuery, order: $libraryOrder, filter: $libraryFilter,
                     tiles: $libraryTiles, mods: page == "mods", total: rows.count,
                     enabled: rows.filter(\.enabled).count, warnings: rows.filter(\.warning).count,
                     indexing: indexing, surface: model.color("surface"), ink: model.color("title"),
                     muted: model.color("detail"), accent: model.color("accent"))
            .disabled(selectingMods)
            .task(id: requested) {
                let missing = requested.filter { libraryEntries[$0] == nil }
                indexing = !missing.isEmpty
                guard !missing.isEmpty else { return }
                let additions = await libraryIndex(missing)
                guard !Task.isCancelled else { return }
                let current = Set(items)
                libraryEntries = libraryEntries.filter { current.contains($0.key) }.merging(additions) { _, new in new }
                indexing = false
            }
    }

    private func resourceLabel(_ row: LauncherRow) -> some View {
        LocalPackageLabel(tile: page == "pack" && libraryTiles, item: row.package, detail: row.detail, warning: row.warning,
                          selecting: selectingMods, accent: model.color("accent"),
                          titleColor: model.color("rowTitle"), secondaryColor: model.color("detail"))
    }

    private func selectableMod(_ row: LauncherRow) -> some View {
        let selected = selectedModIDs.contains(row.id)
        return Button {
            if selected { selectedModIDs.remove(row.id) }
            else { selectedModIDs.insert(row.id) }
        } label: {
            HStack(spacing: 12) {
                Image(systemName: selected ? "checkmark.circle.fill" : "circle")
                    .font(.title2)
                    .foregroundColor(model.color(selected ? "accent" : "detail"))
                    .accessibilityHidden(true)
                resourceLabel(row)
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 12)
            .frame(minHeight: 68)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(selected ? .isSelected : [])
    }

    private var resources: some View {
        let rows = visibleRows
        return Group {
            if page == "mods", !selectingMods, !model.text("javaProfile").isEmpty {
                card {
                    Button {
                        model.action("semantic", [:])
                    } label: {
                        HStack(spacing: 12) {
                            Image(systemName: "doc.text.magnifyingglass")
                                .font(.title2)
                                .foregroundColor(model.color("accent"))
                            VStack(alignment: .leading, spacing: 4) {
                                text("模组转换报告", 15, .semibold, "title")
                                text("Fabric " + model.text("javaProfile") + " · 本机分析与可选 AI 辅助", 12, .regular, "detail")
                            }
                            Spacer()
                            Image(systemName: "chevron.right").foregroundColor(model.color("detail"))
                        }
                        .contentShape(Rectangle())
                        .padding(16)
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("fabric.semantic.report")
                }
            }
            if !model.text("refusals").isEmpty {
                card {
                    VStack(alignment: .leading, spacing: 5) {
                        text("WASM 行为未加载，相关模组内容已禁用", 12, .semibold, "warningTitle")
                        text(model.text("refusals"), 10, .regular, "warningBody")
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 16)
                    .padding(.vertical, 14)
                }
            }
            if model.rows.isEmpty {
                card {
                    text(model.text("empty"), 13, .regular, "status")
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.horizontal, 16)
                        .padding(.vertical, 18)
                }
            }
            if rows.isEmpty && !model.rows.isEmpty {
                VStack(spacing: 10) {
                    Image(systemName: "magnifyingglass").font(.title2)
                    Text(indexing ? "正在查找…" : "没有符合条件的项目").font(.subheadline)
                    Button("清除筛选") { libraryFilter = .all; libraryQuery = "" }.foregroundColor(model.color("accent"))
                }.foregroundColor(model.color("detail")).padding(.vertical, 22)
            }
            if page == "mods" {
                ForEach(rows.filter { $0.stateReport }) { row in
                    card {
                        if selectingMods { selectableMod(row) } else { resourceControls(row) }
                    }
                }
                modGroup("原生 HMOD", matches: rows, converted: false, expanded: $nativeExpanded)
                modGroup("JAR 自动转换", matches: rows, converted: true, expanded: $convertedExpanded)
            } else {
                LazyVGrid(columns: [libraryTiles ? GridItem(.adaptive(minimum: 240), spacing: 12) : GridItem(.flexible())], spacing: 12) {
                    ForEach(rows) { row in card { resourceControls(row) } }
                }
            }
        }
    }

    @ViewBuilder
    private func modGroup(_ name: String, matches: [LauncherRow], converted: Bool, expanded: Binding<Bool>) -> some View {
        let rows = matches.filter { !$0.stateReport && $0.converted == converted }
        if !rows.isEmpty {
            let forcedOpen = filtered || selectingMods
            HStack(spacing: 8) {
                Button {
                    withAnimation { expanded.wrappedValue.toggle() }
                } label: {
                    HStack(spacing: 8) {
                        if !forcedOpen {
                            Image(systemName: expanded.wrappedValue ? "chevron.down" : "chevron.right")
                                .frame(width: 16)
                        }
                        text(name, 15, .semibold, "title")
                        text("已启用 \(rows.filter(\.enabled).count) / \(rows.count)", 12, .medium, "detail")
                        Spacer(minLength: 0)
                    }.frame(minHeight: 44).contentShape(Rectangle())
                }
                .disabled(forcedOpen)
                .accessibilityValue(forcedOpen || expanded.wrappedValue ? "已展开" : "已折叠")
                .accessibilityIdentifier(converted ? "nclr.mods.jar" : "nclr.mods.native")
                if converted && !selectingMods {
                    Button { model.action("reloadJars", [:]) } label: {
                        Label("重载 JAR", systemImage: "arrow.clockwise").frame(minHeight: 44)
                    }.accessibilityIdentifier("nclr.mods.reloadJars")
                }
            }.buttonStyle(.plain).foregroundColor(model.color("accent")).padding(.horizontal, 8)
            if expanded.wrappedValue || forcedOpen {
                ForEach(rows) { row in
                    card {
                        if selectingMods { selectableMod(row) } else { resourceControls(row) }
                    }
                }
            }
        }
    }

    @ViewBuilder
    private func resourceMenu(_ row: LauncherRow) -> some View {
        if page == "mods" || page == "pack" {
            Menu {
                if page == "mods" {
                    Button { model.action("details", ["index": row.index]) } label: {
                        Label("文件详情", systemImage: "info.circle")
                    }
                }
                Button(role: .destructive) {
                    model.action("delete", ["index": row.index, "id": row.id])
                } label: { Label("删除", systemImage: "trash") }
            } label: {
                Image(systemName: "ellipsis").frame(width: 44, height: 44).contentShape(Rectangle())
            }.foregroundColor(model.color("detail")).accessibilityLabel("管理 " + row.title)
        }
    }

    @ViewBuilder private func resourceControls(_ row: LauncherRow) -> some View {
        if page == "pack" && libraryTiles {
            resourceLabel(row).overlay(alignment: .topTrailing) { resourceMenu(row) }
        } else {
            HStack(spacing: 6) {
                resourceLabel(row)
                if page == "mods" {
                    Toggle(row.title, isOn: Binding(get: { row.enabled }, set: { enabled in
                        model.action("toggle", ["index": row.index, "enabled": enabled])
                    })).labelsHidden().tint(model.color("accent")).fixedSize()
                }
                resourceMenu(row)
            }.padding(.leading, 14).padding(.trailing, 5).padding(.vertical, 10)
        }
    }

    private func touch(width: CGFloat) -> some View {
        Group {
            // The navigation bar can change the scroll viewport height during interaction.
            if width >= 510 {
                VStack(spacing: 12) {
                    HStack(alignment: .top, spacing: 12) {
                        touchOptions(stacked: true).frame(width: 228)
                        touchPreview
                    }
                }
            } else {
                VStack(spacing: 12) {
                    touchOptions(stacked: width < 330)
                    touchPreview
                }
            }
        }
    }

    private func touchOptions(stacked: Bool) -> some View {
        settingsCard(spacing: 10, horizontal: 14, vertical: 12) {
            touchSelector("触控控制器", "controller")
            if model.flag("touchpad") {
                if stacked {
                    VStack(alignment: .leading, spacing: 12) {
                        touchSelector("移动方式", "movement")
                        touchSelector("交互方式", "interaction")
                    }
                } else {
                    HStack(alignment: .top, spacing: 12) {
                        touchSelector("移动方式", "movement")
                        touchSelector("交互方式", "interaction")
                    }
                }
                if model.flag("touchpadJoystick") {
                    VStack(alignment: .leading, spacing: 4) {
                        HStack {
                            text("摇杆冲刺", 14, .semibold, "ink").accessibilityHidden(true)
                            Spacer()
                            control("joystickSprint", intrinsic: true)
                        }
                        text("向前推过摇杆外圈时冲刺，收回时停止。开启后隐藏独立疾跑键。", 11, .regular, "subdued")
                    }
                }
            }
            VStack(alignment: .leading, spacing: 4) {
                text("视角灵敏度", 14, .semibold, "ink").accessibilityHidden(true)
                HStack(spacing: 10) {
                    control("sensitivity", height: 44)
                    text(model.text("sensitivityValue"), 11, .semibold, "current")
                        .frame(width: 56, alignment: .trailing)
                }
                text("拖动场景时的视角转速，可调 50%～1000%；100% 为默认，调低更便于精细瞄准。", 11, .regular, "subdued")
            }
            VStack(alignment: .leading, spacing: 4) {
                text("加速度灵敏度", 14, .semibold, "ink").accessibilityHidden(true)
                HStack(spacing: 10) {
                    control("accelerationSensitivity", height: 44)
                    text(model.text("accelerationSensitivityValue"), 11, .semibold, "current")
                        .frame(width: 56, alignment: .trailing)
                }
                text("快速拖动时增强视角转速，可调 0～2；0 为关闭加速。", 11, .regular, "subdued")
            }
            VirtualCursorOptions(model: model)
            VStack(alignment: .leading, spacing: 4) {
                text("虚拟鼠标速度", 14, .semibold, "ink").accessibilityHidden(true)
                HStack(spacing: 10) {
                    control("virtualMouseSpeed", height: 44)
                    text(model.text("virtualMouseSpeedValue"), 11, .semibold, "current")
                        .frame(width: 56, alignment: .trailing)
                }
                text("触屏虚拟鼠标模式下的指针移动速度，可调 0.5×～10×。", 11, .regular, "subdued")
            }
        }
    }

    private func touchSelector(_ title: String, _ key: String) -> some View {
        VStack(alignment: .leading, spacing: 5) {
            text(title, 14, .semibold, "ink").accessibilityHidden(true)
            control(key, height: 44)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private var touchPreview: some View {
        settingsCard(spacing: 10, horizontal: 14, vertical: 12) {
            text("当前布局", 15, .semibold, "ink")
            if model.flag("touchpad") {
                control("scene", height: 44)
            }
            if let preview = model.values["preview"] as? UIView {
                let aspect = (model.values["previewAspect"] as? NSNumber).map { CGFloat($0.doubleValue) } ?? 16.0 / 9.0
                ExistingPageView(view: preview)
                    .aspectRatio(aspect, contentMode: .fit)
                    .frame(maxWidth: 240 * aspect, maxHeight: 240)
                    .frame(maxWidth: .infinity)
            }
            if model.flag("touchpad") {
                VStack(alignment: .leading, spacing: 6) {
                    text("场景不透明度", 14, .semibold, "ink")
                    ForEach(opacityControls) { scene in
                        VStack(alignment: .leading, spacing: 2) {
                            text(scene.title, 13, .regular, "sceneCaption").accessibilityHidden(true)
                            HStack(spacing: 10) {
                                controlView(scene.slider, height: 44)
                                text(model.text(scene.id), 11, .semibold, "current")
                                    .frame(width: 48, alignment: .trailing)
                                    .accessibilityLabel(scene.title + "不透明度百分比")
                            }
                        }
                    }
                }
            }
        }
    }

    private var opacityControls: [SceneOpacityControl] {
        (model.values["opacityControls"] as? [[String: Any]] ?? []).compactMap(SceneOpacityControl.init)
    }

    private var shaderCacheSettings: some View {
        settingsCard(spacing: 8) {
            eyebrow("光影与渲染 · 所有实例")
            Toggle("Metal 管线缓存", isOn: $metalArchive)
            Toggle("光影编译磁盘缓存", isOn: $shaderIR)
            Toggle("减少体积光照纹理复制", isOn: $volumeOptimization)
            Divider()
            Toggle("下次启动游戏时清理光影缓存", isOn: $clearShaderCache)
            text("下次启动游戏生效。清理只执行一次，保留光影包、画质设置和存档。首次重新编译会更久。", 11, .regular, "subdued")
        }
    }

    private var launcherCacheSettings: some View {
        settingsCard(spacing: 10) {
            HStack(spacing: 12) {
                Image(systemName: "internaldrive")
                    .font(.system(size: 22, weight: .medium))
                    .foregroundColor(model.color("accent"))
                    .frame(width: 28)
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 3) {
                    eyebrow("启动器缓存")
                    text("社区图片缓存", 12, .regular, "body")
                }
                Spacer(minLength: 8)
                VStack(alignment: .trailing, spacing: 2) {
                    text(NCLRLauncherCache.formatByteCount(launcherCache.usedBytes),
                         16, .semibold, "accent")
                        .monospacedDigit()
                        .accessibilityIdentifier("nclr.settings.cacheSize")
                        .accessibilityLabel("当前缓存占用 \(NCLRLauncherCache.formatByteCount(launcherCache.usedBytes))")
                    text("当前占用", 10, .regular, "subdued")
                }
            }
            Divider()
            Button { confirmingCacheClear = true } label: {
                Label("清理启动器缓存", systemImage: "trash")
                    .font(.system(size: 15, weight: .semibold))
                    .frame(maxWidth: .infinity, minHeight: 42)
            }
            .buttonStyle(LauncherButtonStyle(ink: model.color("ink"), fill: model.color("raised")))
            .accessibilityIdentifier("nclr.settings.clearCache")
            text("社区图片按内容更新自动替换；清理同时删除下载中心网络响应缓存，不影响账号、设置、存档、已安装内容或正在下载的文件。",
                 11, .regular, "subdued")
        }
        .onAppear { Task { await launcherCache.refreshUsage() } }
        .confirmationDialog("清理启动器缓存？", isPresented: $confirmingCacheClear,
                            titleVisibility: .visible) {
            Button("清理缓存", role: .destructive) {
                Task { await launcherCache.clear() }
            }
            .accessibilityIdentifier("nclr.settings.confirmClearCache")
            Button("取消", role: .cancel) {}
        } message: {
            Text("将删除社区图片和下载中心网络响应缓存。账号、设置、存档、已安装内容及正在下载的文件都会保留。")
        }
    }

    private var settings: some View {
        Group {
            text("设置", 28, .bold, "title").accessibilityAddTraits(.isHeader)
            settingsCard(spacing: 8) {
                eyebrow("外观")
                control("theme")
                Divider()
                Button { model.action("editBackground", [:]) } label: {
                    inputHeader("启动器背景", icon: "photo.on.rectangle.angled") {
                        Text("编辑背景与人物").font(.subheadline)
                        Image(systemName: "chevron.right").font(.caption.bold())
                    }
                    .frame(minHeight: 44).contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .foregroundColor(model.color("accent"))
                .accessibilityIdentifier("nclr.settings.background")
            }
            settingsCard(spacing: 0, vertical: 10) {
                Button { showingModelSettings = true } label: {
                    inputHeader("AI 模型（LLM）", icon: "sparkles") {
                        Text(verbatim: modelTitle).font(.subheadline).lineLimit(1).truncationMode(.middle)
                        Image(systemName: "chevron.right").font(.caption.bold())
                    }
                    .frame(minHeight: 44).contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .foregroundColor(model.color("accent"))
                .accessibilityIdentifier("nclr.settings.model")
                text("为模组辅助转换选择本机模型，或连接在线服务。", 12, .regular, "body")
            }
            .onAppear { modelTitle = FabricModelSettings().title }
            .sheet(isPresented: $showingModelSettings, onDismiss: { modelTitle = FabricModelSettings().title }) {
                FabricModelSettingsPage()
            }
            shaderCacheSettings
            launcherCacheSettings
            settingsCard(spacing: 7) {
                eyebrow("资源下载")
                control("source", height: 44)
                text("国内源由 BMCLAPI 提供，失败时自动使用 Mojang 官方源。下次下载生效。", 12, .regular, "body")
                settingValue("下载并发", "concurrencyValue")
                control("downloadConcurrency")
                text("同时下载 1–64 个资源文件，默认 64 路。修改后于下一次资源下载生效。", 11, .regular, "subdued")
            }
            settingsCard(spacing: 7) {
                eyebrow("当前实例 · " + model.text("instanceName"))
                inputHeader("使用共享游戏设置", icon: "slider.horizontal.3") {
                    control("sharedGameSettings", intrinsic: true)
                }
                text(gameSettingsSharingDescription + "下次启动游戏时生效。", 12, .regular, "body")
            }
            settingsCard(spacing: 7) {
                inputHeader("更多版本联机", icon: "network") {
                    control("moreServerVersions", intrinsic: true)
                }
                text("Native26.3 可自动识别或手动指定服务器协议。关闭后使用 26.3 并保留每个服务器的设置。Fabric 实例始终使用所选版本的协议。", 12, .regular, "body")
            }
            settingsCard(spacing: 7) {
                settingValue("WASM 模组内存", "wasmValue")
                control("wasm")
                text("wasm 模组共享的线性内存上限，默认 1024 MB，按 256 MB 调节。设备内存紧张或加载 wasm 模组闪退时调低；调高只放宽上限，不会预占内存。下次启动游戏生效。",
                     11, .regular, "subdued")
            }
            settingsCard(spacing: 7) {
                settingValue("WASM 模组执行栈", "guestStackValue")
                control("guestStack", height: 44)
                text("默认使用均衡模式。内存紧张时可试用低内存模式。若模组提示栈溢出，请改用高兼容模式。重新启动应用后生效。",
                     11, .regular, "subdued")
            }
            settingsCard(spacing: 7) {
                settingValue("WASM 模组单次调用时限", "callBudgetValue")
                control("callBudget", height: 44)
                text("自动采用同组模组声明的最长时限，未声明时为 0.5 秒。手动设置会覆盖所有模组组的普通调用时限。导入大型模型超时可试用 8 秒，时限过长可能延长卡顿。下次启动游戏生效。",
                     11, .regular, "subdued")
            }
            settingsCard(spacing: 0) {
                HStack(spacing: 14) {
                    VStack(alignment: .leading, spacing: 6) {
                        eyebrow("界面动效")
                        text("开启后，切换页面时使用动态高斯模糊过渡；关闭后保留轻量滑动动画，以降低图形渲染开销。",
                             12, .regular, "body")
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    control("motion", intrinsic: true)
                }
                Divider().padding(.vertical, 12)
                HStack(spacing: 14) {
                    VStack(alignment: .leading, spacing: 6) {
                        eyebrow("启动器开场动画")
                        text("关闭后，下次从桌面冷启动时直接进入主页，跳过开场动画和音效。", 12, .regular, "body")
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    control("launchIntro", intrinsic: true)
                }
            }
            settingsCard(spacing: 5, horizontal: 14, vertical: 10) {
                inputHeader(model.flag("gyroAvailable") ? "陀螺仪视角" : "此设备不支持陀螺仪", icon: "gyroscope") {
                    control("gyroEnabled", intrinsic: true)
                }
                inputSlider("gyro", value: "gyroValue", valueWidth: 42)
                axisRows("gyroAxes")
            }
            settingsCard(spacing: 5, horizontal: 14, vertical: 10) {
                inputHeader("外接鼠标", icon: "computermouse") { EmptyView() }
                text("键鼠接入时触控键自动隐藏。灵敏度倍率会乘到游戏内灵敏度上；反转轴可在游戏内选项中调整。", 11, .regular, "mouseHint")
                if !model.text("diagnostics").isEmpty {
                    text(model.text("diagnostics"), 12, .medium, "diagnostics")
                        .accessibilityIdentifier("nclr.settings.rawMouseDiagnostics")
                }
                inputSlider("mouseLookSensitivity", value: "mouseLookSensitivityValue", valueWidth: 56,
                            label: "灵敏度倍率")
            }
            settingsCard(spacing: 6) {
                eyebrow("关于")
                text(model.text("about"), 11, .regular, "status")
            }
            Button { model.action("clear", [:]) } label: {
                Text("清除本地启动器数据")
                    .font(.system(size: 15, weight: .semibold))
                    .frame(maxWidth: .infinity, minHeight: 42)
            }
            .buttonStyle(LauncherButtonStyle(ink: model.color("clearInk"), fill: model.color("clearFill")))
        }
    }

    private func settingsCard<Content: View>(spacing: CGFloat, horizontal: CGFloat = 16,
                                             vertical: CGFloat = 14, @ViewBuilder content: () -> Content) -> some View {
        card {
            VStack(alignment: .leading, spacing: spacing, content: content)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, horizontal)
                .padding(.vertical, vertical)
        }
    }

    private func settingValue(_ title: String, _ value: String) -> some View {
        HStack {
            eyebrow(title)
            Spacer()
            text(model.text(value), 12, .semibold, "accent")
        }
    }

    private func inputHeader<Trailing: View>(_ title: String, icon: String,
                                             @ViewBuilder trailing: () -> Trailing) -> some View {
        HStack(spacing: 10) {
            Image(systemName: icon)
                .resizable().scaledToFit().frame(width: 22, height: 22)
                .foregroundColor(model.color("accent")).accessibilityHidden(true)
            text(title, 15, .semibold, "ink")
            Spacer(minLength: 0)
            trailing()
        }
    }

    private func inputSlider(_ key: String, value: String, valueWidth: CGFloat,
                             label: String = "灵敏度") -> some View {
        HStack(spacing: 10) {
            text(label, 12, .medium, "caption")
            control(key)
            text(model.text(value), 12, .semibold, "accent")
                .monospacedDigit().frame(width: valueWidth, alignment: .trailing)
        }
    }

    private func axisRows(_ key: String) -> some View {
        let toggles = model.values[key] as? [UISwitch] ?? []
        return ForEach(toggles, id: \.self) { toggle in
            HStack(spacing: 10) {
                text(toggle.accessibilityLabel ?? "", 12, .medium, "caption").accessibilityHidden(true)
                Spacer(minLength: 0)
                controlView(toggle, intrinsic: true)
            }
        }
    }

    @ViewBuilder
    private func control(_ key: String, height: CGFloat? = nil, intrinsic: Bool = false) -> some View {
        if let control = model.values[key] as? UIControl {
            controlView(control, height: height, intrinsic: intrinsic)
        }
    }

    private func controlView(_ control: UIControl, height: CGFloat? = nil, intrinsic: Bool = false) -> some View {
        let size = control.intrinsicContentSize
        return ExistingPageView(view: control)
            .frame(width: intrinsic ? max(1, size.width) : nil, height: height ?? max(1, size.height))
            .frame(maxWidth: intrinsic ? nil : .infinity)
    }

    private func rowTitle(_ row: LauncherRow) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            text(row.title, 14, .semibold, "rowTitle")
            text(row.detail, 11, .regular, "detail")
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func eyebrow(_ title: String, color: String = "note") -> some View {
        Text(title)
            .font(.system(size: 9, weight: .bold))
            .tracking(1.6)
            .foregroundColor(model.color(color))
    }

    private func text(_ title: String, _ size: CGFloat, _ weight: Font.Weight, _ color: String) -> some View {
        Text(title).font(.system(size: size, weight: weight)).foregroundColor(model.color(color))
            .fixedSize(horizontal: false, vertical: true)
    }

    private func button(_ title: String, primary: Bool = false, font: CGFloat = 15, width: CGFloat? = nil,
                        height: CGFloat = 42, weight: Font.Weight = .semibold, fullWidth: Bool = false,
                        action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(title)
                .font(.system(size: font, weight: weight))
                .multilineTextAlignment(.center)
                .padding(.horizontal, 6)
                .frame(minWidth: width, maxWidth: fullWidth ? .infinity : nil, minHeight: height)
        }
        .buttonStyle(LauncherButtonStyle(ink: model.color(primary ? "primaryInk" : "ink"),
                                        fill: model.color(primary ? "accent" : "raised")))
    }

    private func card<Content: View>(@ViewBuilder _ content: () -> Content) -> some View {
        content().background(model.color("surface"), in: RoundedRectangle(cornerRadius: 18))
    }

    private func progress(track: String, tint: String) -> some View {
        LauncherProgress(value: model.values["progress"] as? Float ?? 0,
                         track: model.colors[track] ?? .clear, tint: model.colors[tint] ?? .systemGreen,
                         animated: model.flag("animate") && !reduceMotion)
            .frame(maxWidth: .infinity)
    }
}

private struct SceneOpacityControl: Identifiable {
    let id: String
    let title: String
    let slider: UISlider

    init?(_ record: [String: Any]) {
        guard let id = record["id"] as? String, let title = record["title"] as? String,
              let slider = record["slider"] as? UISlider else { return nil }
        self.id = id
        self.title = title
        self.slider = slider
    }
}

private struct HomeGlass: ViewModifier {
    let radius: CGFloat
    let primary: Bool
    let interactive: Bool
    @Environment(\.accessibilityReduceTransparency) private var opaque

    func body(content: Content) -> some View {
        let shape = RoundedRectangle(cornerRadius: radius, style: .continuous)
        let green = Color(red: 0.0, green: 0.47, blue: 0.29)
        let ink = Color(red: 0.07, green: 0.11, blue: 0.19)
        Group {
            if opaque {
                content.background(primary ? green : ink, in: shape)
            } else if #available(iOS 26.0, *) {
                content.glassEffect(.regular.tint(primary ? green.opacity(0.92) : ink.opacity(0.36))
                    .interactive(interactive), in: shape)
            } else {
                content.background(primary ? green.opacity(0.9) : ink.opacity(0.36), in: shape)
                    .background(.ultraThinMaterial, in: shape)
                    .overlay(shape.strokeBorder(.white.opacity(0.28), lineWidth: 0.8))
            }
        }
        .contentShape(shape)
    }
}

extension View {
    func homeGlass(radius: CGFloat, primary: Bool = false, interactive: Bool = true) -> some View {
        modifier(HomeGlass(radius: radius, primary: primary, interactive: interactive))
    }
}

private struct LauncherButtonStyle: ButtonStyle {
    let ink: Color
    let fill: Color

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .foregroundColor(ink.opacity(configuration.isPressed ? 0.45 : 1))
            .background(fill, in: RoundedRectangle(cornerRadius: 12))
    }
}

private struct ExistingPageView: UIViewRepresentable {
    let view: UIView
    func makeUIView(context: Context) -> UIView {
        let holder = UIView()
        updateUIView(holder, context: context)
        return holder
    }

    func updateUIView(_ holder: UIView, context: Context) {
        guard view.superview !== holder else { return }
        holder.subviews.forEach { $0.removeFromSuperview() }
        view.translatesAutoresizingMaskIntoConstraints = false
        holder.addSubview(view)
        NSLayoutConstraint.activate([
            view.leadingAnchor.constraint(equalTo: holder.leadingAnchor),
            view.trailingAnchor.constraint(equalTo: holder.trailingAnchor),
            view.topAnchor.constraint(equalTo: holder.topAnchor),
            view.bottomAnchor.constraint(equalTo: holder.bottomAnchor),
        ])
    }
}

private struct LauncherProgress: UIViewRepresentable {
    let value: Float
    let track: UIColor
    let tint: UIColor
    let animated: Bool

    func makeUIView(context: Context) -> UIProgressView {
        UIProgressView(progressViewStyle: .default)
    }

    func updateUIView(_ view: UIProgressView, context: Context) {
        view.trackTintColor = track
        view.progressTintColor = tint
        view.setProgress(value, animated: animated)
    }
}

struct LauncherNavigation<Content: View>: View {
    @ViewBuilder let content: () -> Content

    var body: some View {
        if #available(iOS 16, *) {
            NavigationStack(root: content)
        } else {
            NavigationView(content: content)
                .navigationViewStyle(StackNavigationViewStyle())
        }
    }
}

@MainActor
private final class LauncherModalActions: ObservableObject {
    @Published var confirmVisible = true
    @Published var confirmEnabled = true
}

@MainActor
@objc(NCLRLauncherModalToolbar)
final class NCLRLauncherModalToolbar: NSObject {
    private let actions: LauncherModalActions
    private let controller: UIViewController

    @objc(initWithTitle:content:palette:cancelTitle:confirmTitle:confirmIdentifier:cancel:confirm:)
    init(title: String, content: UIView, palette: NCLRAccountPalette,
         cancelTitle: String, confirmTitle: String?, confirmIdentifier: String?,
         cancel: @escaping () -> Void, confirm: (() -> Void)?) {
        let actions = LauncherModalActions()
        self.actions = actions
        controller = UIHostingController(rootView: LauncherModalPage(
            title: title, content: content, palette: palette, cancelTitle: cancelTitle, confirmTitle: confirmTitle,
            confirmIdentifier: confirmIdentifier, cancel: cancel, confirm: confirm,
            actions: actions))
        super.init()
    }

    @objc(attachTo:)
    func attach(to parent: UIViewController) {
        parent.addChild(controller)
        let hosted: UIView = controller.view
        hosted.backgroundColor = .clear
        hosted.translatesAutoresizingMaskIntoConstraints = false
        parent.view.addSubview(hosted)
        NSLayoutConstraint.activate([
            hosted.leadingAnchor.constraint(equalTo: parent.view.leadingAnchor),
            hosted.trailingAnchor.constraint(equalTo: parent.view.trailingAnchor),
            hosted.topAnchor.constraint(equalTo: parent.view.topAnchor),
            hosted.bottomAnchor.constraint(equalTo: parent.view.bottomAnchor),
        ])
        controller.didMove(toParent: parent)
    }

    @objc(updateConfirmVisible:enabled:)
    func updateConfirm(visible: Bool, enabled: Bool) {
        actions.confirmVisible = visible
        actions.confirmEnabled = enabled
    }
}

private struct LauncherModalPage: View {
    let title: String
    let content: UIView
    let palette: NCLRAccountPalette
    let cancelTitle: String
    let confirmTitle: String?
    let confirmIdentifier: String?
    let cancel: () -> Void
    let confirm: (() -> Void)?
    @ObservedObject var actions: LauncherModalActions

    var body: some View {
        LauncherNavigation {
            ExistingPageView(view: content)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background { palette.canvas.ignoresSafeArea() }
                .navigationTitle(title)
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItemGroup(placement: .primaryAction) {
                        Button(cancelTitle, action: cancel)
                        if actions.confirmVisible, let confirmTitle, let confirm {
                            Button(confirmTitle, action: confirm)
                                .disabled(!actions.confirmEnabled)
                                .accessibilityIdentifier(confirmIdentifier ?? "")
                        }
                    }
                }
        }
        .tint(palette.foreground)
    }
}
