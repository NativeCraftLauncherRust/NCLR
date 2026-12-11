import SwiftUI
import UIKit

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
        let host = UIHostingController(rootView: LauncherPage(page: page, model: model))
        host.view.backgroundColor = colors["canvas"]
        controller = host
        super.init()
    }

    @objc func updateValues(_ values: [String: Any]) {
        model.values.merge(values) { _, updated in updated }
    }
}

@MainActor
@objc(NCLRGamePanelContent)
final class NCLRGamePanelContent: NSObject {
    private let panel: GamePanelController
    @objc let controller: UIViewController

    @objc(initWithValues:colors:action:)
    init(values: [String: Any], colors: [String: UIColor],
         action: @escaping (String, [String: Any]) -> Void) {
        let panel = GamePanelController(values: values, colors: colors, action: action)
        self.panel = panel
        controller = panel
        super.init()
    }

    @objc func updateValues(_ values: [String: Any]) {
        panel.updateValues(values)
    }
}

@MainActor
private final class GamePanelController: UIViewController {
    private var values: [String: Any]
    private let colors: [String: UIColor]
    private let action: (String, [String: Any]) -> Void
    private let sections = UISegmentedControl(items: ["视角", "操作", "显示", "鼠标"])
    private let rows = UIStackView()
    private let scroll = UIScrollView()
    private var sliders: [String: UISlider] = [:]
    private var valueLabels: [String: UILabel] = [:]
    private var mouseSwitch: UISwitch?

    init(values: [String: Any], colors: [String: UIColor],
         action: @escaping (String, [String: Any]) -> Void) {
        self.values = values
        self.colors = colors
        self.action = action
        super.init(nibName: nil, bundle: nil)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = color("canvas", fallback: .systemBackground)
        view.isUserInteractionEnabled = true
        view.layer.cornerRadius = 22
        view.clipsToBounds = true
        let title = UILabel()
        title.text = "触控设置"
        title.font = .systemFont(ofSize: 20, weight: .bold)
        title.textColor = color("ink", fallback: .label)
        title.accessibilityTraits.insert(.header)
        let edit = UIButton(type: .system)
        edit.setTitle("编辑按键", for: .normal)
        edit.setImage(UIImage(systemName: "slider.horizontal.3"), for: .normal)
        edit.backgroundColor = color("accent", fallback: .systemMint)
        edit.tintColor = color("primaryInk", fallback: .white)
        edit.addAction(UIAction { [weak self] _ in self?.sendAction("layoutEdit") }, for: .touchUpInside)
        edit.accessibilityIdentifier = "nclr.gamePanel.layoutEdit"
        let close = UIButton(type: .system)
        close.setImage(UIImage(systemName: "xmark"), for: .normal)
        close.backgroundColor = color("raised", fallback: .secondarySystemBackground)
        close.tintColor = color("ink", fallback: .label)
        close.addAction(UIAction { [weak self] _ in self?.sendAction("close") }, for: .touchUpInside)
        close.accessibilityLabel = "关闭触控设置"
        close.accessibilityIdentifier = "nclr.gamePanel.close"
        for button in [edit, close] {
            button.layer.cornerRadius = 12
            button.heightAnchor.constraint(equalToConstant: 44).isActive = true
        }
        edit.widthAnchor.constraint(greaterThanOrEqualToConstant: 112).isActive = true
        close.widthAnchor.constraint(equalToConstant: 44).isActive = true
        let header = UIStackView(arrangedSubviews: [title, edit, close])
        header.alignment = .center
        header.spacing = 12
        sections.selectedSegmentIndex = 0
        sections.accessibilityIdentifier = "nclr.gamePanel.sections"
        sections.selectedSegmentTintColor = color("accent", fallback: .systemMint)
        sections.setTitleTextAttributes([.foregroundColor: color("ink", fallback: .label)], for: .normal)
        sections.setTitleTextAttributes([.foregroundColor: color("primaryInk", fallback: .white)], for: .selected)
        sections.addTarget(self, action: #selector(sectionChanged), for: .valueChanged)
        scroll.alwaysBounceVertical = true
        scroll.canCancelContentTouches = true
        scroll.showsVerticalScrollIndicator = true
        scroll.contentInsetAdjustmentBehavior = .never
        rows.axis = .vertical
        rows.spacing = 14
        rows.isLayoutMarginsRelativeArrangement = true
        rows.directionalLayoutMargins = NSDirectionalEdgeInsets(top: 14, leading: 14, bottom: 14, trailing: 14)
        rows.backgroundColor = color("surface", fallback: .secondarySystemBackground)
        rows.layer.cornerRadius = 16
        for item in [header, sections, scroll, rows] { item.translatesAutoresizingMaskIntoConstraints = false }
        view.addSubview(header)
        view.addSubview(sections)
        view.addSubview(scroll)
        scroll.addSubview(rows)
        NSLayoutConstraint.activate([
            header.topAnchor.constraint(equalTo: view.topAnchor, constant: 12),
            header.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: 16),
            header.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -16),
            sections.topAnchor.constraint(equalTo: header.bottomAnchor, constant: 12),
            sections.leadingAnchor.constraint(equalTo: header.leadingAnchor),
            sections.trailingAnchor.constraint(equalTo: header.trailingAnchor),
            scroll.topAnchor.constraint(equalTo: sections.bottomAnchor, constant: 12),
            scroll.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: 16),
            scroll.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -16),
            scroll.bottomAnchor.constraint(equalTo: view.bottomAnchor, constant: -12),
            rows.topAnchor.constraint(equalTo: scroll.contentLayoutGuide.topAnchor),
            rows.bottomAnchor.constraint(equalTo: scroll.contentLayoutGuide.bottomAnchor),
            rows.leadingAnchor.constraint(equalTo: scroll.contentLayoutGuide.leadingAnchor),
            rows.trailingAnchor.constraint(equalTo: scroll.contentLayoutGuide.trailingAnchor),
            rows.widthAnchor.constraint(equalTo: scroll.frameLayoutGuide.widthAnchor),
        ])
        rebuildRows()
    }

    func updateValues(_ updated: [String: Any]) {
        values.merge(updated) { _, value in value }
        guard isViewLoaded else { return }
        for (key, slider) in sliders {
            let value = number(key, minimum: slider.minimumValue, maximum: slider.maximumValue)
            if !slider.isTracking { slider.value = value }
            valueLabels[key]?.text = formatted(value, key: key)
        }
        mouseSwitch?.setOn((values["virtualMouse"] as? NSNumber)?.boolValue ?? false, animated: false)
    }

    private func color(_ key: String, fallback: UIColor) -> UIColor { colors[key] ?? fallback }

    private func sendAction(_ name: String) {
        NSLog("NCLR panel action=%@", name)
        action(name, [:])
    }

    @objc private func sectionChanged() {
        NSLog("NCLR panel section=%ld", sections.selectedSegmentIndex)
        rebuildRows()
    }

    private func rebuildRows() {
        for row in rows.arrangedSubviews {
            rows.removeArrangedSubview(row)
            row.removeFromSuperview()
        }
        sliders.removeAll()
        valueLabels.removeAll()
        mouseSwitch = nil
        switch sections.selectedSegmentIndex {
        case 0:
            addSlider("视角灵敏度", key: "sensitivity", minimum: 0.5, maximum: 10)
            addSlider("加速度灵敏度", key: "accelerationSensitivity", minimum: 0, maximum: 2)
        case 1:
            addSlider("加宽瞄准", key: "hitbox", minimum: 1, maximum: 2.25)
            addSlider("按住攻速", key: "attackSpeed", minimum: 0, maximum: 12)
            addSlider("交互减速", key: "lookDamping", minimum: 0.3, maximum: 1)
        case 2:
            addSlider("指针大小", key: "cursorScale", minimum: 0.5, maximum: 2.5)
        default:
            let toggle = UISwitch()
            toggle.onTintColor = color("accent", fallback: .systemMint)
            toggle.isOn = (values["virtualMouse"] as? NSNumber)?.boolValue ?? false
            toggle.addTarget(self, action: #selector(mouseChanged(_:)), for: .valueChanged)
            toggle.accessibilityIdentifier = "nclr.gamePanel.virtualMouse"
            let row = UIStackView(arrangedSubviews: [label("虚拟鼠标"), toggle])
            row.alignment = .center
            rows.addArrangedSubview(row)
            mouseSwitch = toggle
            addSlider("虚拟鼠标速度", key: "virtualMouseSpeed", minimum: 0.5, maximum: 10)
        }
        scroll.setContentOffset(.zero, animated: false)
    }

    private func addSlider(_ title: String, key: String, minimum: Float, maximum: Float) {
        let slider = UISlider()
        slider.minimumValue = minimum
        slider.maximumValue = maximum
        slider.value = number(key, minimum: minimum, maximum: maximum)
        slider.minimumTrackTintColor = color("accent", fallback: .systemMint)
        slider.accessibilityLabel = title
        slider.accessibilityIdentifier = "nclr.gamePanel." + key
        slider.addTarget(self, action: #selector(sliderChanged(_:)), for: .valueChanged)
        let value = label(formatted(slider.value, key: key))
        value.font = .monospacedDigitSystemFont(ofSize: 12, weight: .semibold)
        value.textColor = color("accent", fallback: .systemMint)
        value.setContentHuggingPriority(.required, for: .horizontal)
        let heading = UIStackView(arrangedSubviews: [label(title), value])
        let row = UIStackView(arrangedSubviews: [heading, slider])
        row.axis = .vertical
        row.spacing = 4
        rows.addArrangedSubview(row)
        sliders[key] = slider
        valueLabels[key] = value
    }

    private func label(_ text: String) -> UILabel {
        let label = UILabel()
        label.text = text
        label.textColor = color("ink", fallback: .label)
        label.font = .systemFont(ofSize: 14, weight: .semibold)
        return label
    }

    private func number(_ key: String, minimum: Float, maximum: Float) -> Float {
        let fallback: Float = key == "accelerationSensitivity" || key == "attackSpeed" ? 0 : 1
        let value = (values[key] as? NSNumber)?.floatValue ?? fallback
        return value.isFinite ? min(maximum, max(minimum, value)) : fallback
    }

    private func formatted(_ value: Float, key: String) -> String {
        String(format: key == "attackSpeed" ? "%.0f" : "%.2f", Double(value))
    }

    @objc private func sliderChanged(_ sender: UISlider) {
        guard let key = sliders.first(where: { $0.value === sender })?.key else { return }
        let value = key == "attackSpeed" ? sender.value.rounded() : sender.value
        values[key] = NSNumber(value: value)
        valueLabels[key]?.text = formatted(value, key: key)
        NSLog("NCLR panel setting key=%@ value=%.3f", key, Double(value))
        action("setting", ["key": key, "value": NSNumber(value: value)])
    }

    @objc private func mouseChanged(_ sender: UISwitch) {
        values["virtualMouse"] = NSNumber(value: sender.isOn)
        NSLog("NCLR panel setting key=virtualMouse value=%d", sender.isOn ? 1 : 0)
        action("setting", ["key": "virtualMouse", "value": NSNumber(value: sender.isOn)])
    }
}

@MainActor
private final class LauncherPageModel: ObservableObject {
    @Published var values: [String: Any]
    let colors: [String: UIColor]
    let action: (String, [String: Any]) -> Void

    init(values: [String: Any], colors: [String: UIColor], action: @escaping (String, [String: Any]) -> Void) {
        self.values = values
        self.colors = colors
        self.action = action
    }

    func text(_ key: String) -> String { values[key] as? String ?? "" }
    func flag(_ key: String) -> Bool { values[key] as? Bool ?? false }
    func color(_ key: String) -> Color { Color(uiColor: colors[key] ?? .label) }

    var rows: [LauncherRow] {
        (values["rows"] as? [[String: Any]] ?? []).compactMap(LauncherRow.init)
    }
}

private struct LauncherRow: Identifiable {
    let id: String
    let title: String
    let detail: String
    let badge: String
    let index: Int
    let current: Bool
    let enabled: Bool
    let warning: Bool

    init?(_ record: [String: Any]) {
        guard let id = record["id"] as? String, let title = record["title"] as? String,
              let detail = record["detail"] as? String else { return nil }
        self.id = id
        self.title = title
        self.detail = detail
        badge = record["badge"] as? String ?? ""
        index = record["index"] as? Int ?? 0
        current = record["current"] as? Bool ?? false
        enabled = record["enabled"] as? Bool ?? false
        warning = record["warning"] as? Bool ?? false
    }
}

private struct LauncherPage: View {
    let page: String
    @ObservedObject var model: LauncherPageModel
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        if let title = toolbarTitle {
            LauncherNavigation { toolbarPage(title: title) }
        } else {
            content
        }
    }

    private var toolbarTitle: String? {
        switch page {
        case "versions": return "版本"
        case "mods", "pack": return model.text("title")
        case "touch": return "触控"
        default: return nil
        }
    }

    private func toolbarPage(title: String) -> some View {
        content
            .navigationTitle(title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItemGroup(placement: .primaryAction) {
                    switch page {
                    case "versions":
                        toolbarButton("添加版本", symbol: "plus", action: "add")
                    case "touch":
                        toolbarButton("编辑布局", symbol: "slider.horizontal.3", action: "edit")
                    default:
                        toolbarButton(page == "mods" ? "导入模组" : "导入",
                                      symbol: "square.and.arrow.down", action: "import")
                        toolbarButton("下载", symbol: "arrow.down.circle", action: "download")
                    }
                }
            }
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
            ScrollView(showsIndicators: false) {
                VStack(alignment: .leading, spacing: 14) {
                    switch page {
                    case "home": home(width: max(1, width - margin * 2))
                    case "versions": versions
                    case "mods", "pack": resources
                    case "settings": settings
                    case "touch": touch(width: width)
                    default: EmptyView()
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, margin)
                .padding(.top, 18)
                .padding(.bottom, 24 + max(16, geometry.safeAreaInsets.bottom + 12) / 3)
            }
        }
        .background { model.color("canvas").ignoresSafeArea() }
    }

    private func home(width: CGFloat) -> some View {
        Group {
            HStack(spacing: 14) {
                VStack(alignment: .leading, spacing: 8) {
                    eyebrow("NCLR · 游戏大厅", color: "accent")
                    text(model.text("title"), 28, .bold, "title")
                    text(model.text("subtitle"), 11, .regular, "heroDetail")
                    button(model.text("launchTitle"), primary: true, font: 17, height: 50,
                           weight: .bold, fullWidth: true) { model.action("launch", [:]) }
                        .disabled(model.flag("launchDisabled"))
                    if model.flag("progressVisible") {
                        progress(track: "raised", tint: "accent")
                    }
                    if !model.text("status").isEmpty {
                        text(model.text("status"), 12, .medium, "status")
                    }
                    if model.flag("cancelVisible") {
                        button("取消下载", fullWidth: true) { model.action("cancel", [:]) }
                    }
                }
                .animation(model.flag("animate") && !reduceMotion ? .easeInOut(duration: 0.20) : nil,
                           value: model.flag("progressVisible"))
                .animation(model.flag("animate") && !reduceMotion ? .easeInOut(duration: 0.20) : nil,
                           value: model.flag("cancelVisible"))
                .frame(maxWidth: .infinity, alignment: .leading)
                playerStage.frame(width: width * 0.41)
            }
            .padding(.leading, 20)
            .padding(EdgeInsets(top: 12, leading: 0, bottom: 12, trailing: 12))
            .background(model.color("sunken"), in: RoundedRectangle(cornerRadius: 18))

            HStack(spacing: 10) {
                stat("版本", model.text("versionCount"))
                stat("模组", model.text("modCount"))
                stat("账号", model.text("accountStatus"))
            }
            eyebrow("版本库")
            ForEach(model.rows) { row in
                card {
                    HStack(spacing: 12) {
                        rowTitle(row)
                        text(row.badge, 10, .semibold, row.current ? "current" : "subdued")
                    }
                    .padding(.horizontal, 16)
                    .padding(.vertical, 12)
                }
            }
        }
    }

    private var playerStage: some View {
        ZStack {
            Image(systemName: "circle.dotted")
                .font(.system(size: 108, weight: .ultraLight))
                .foregroundColor(model.color("accent").opacity(0.26))
                .offset(y: -6)
                .accessibilityHidden(true)
            VStack(spacing: 0) {
                if let player = model.values["playerView"] as? UIView {
                    ExistingPageView(view: player)
                        .frame(minHeight: 170, maxHeight: .infinity)
                }
                text(model.text("player"), 13, .semibold, "ink")
                    .multilineTextAlignment(.center)
                    .padding(.horizontal, 8)
                    .padding(.bottom, 10)
            }
        }
        .frame(minHeight: 204)
        .background(model.color("canvas"), in: RoundedRectangle(cornerRadius: 16))
        .clipShape(RoundedRectangle(cornerRadius: 16))
    }

    private func stat(_ name: String, _ value: String) -> some View {
        card {
            VStack(alignment: .leading, spacing: 5) {
                eyebrow(name)
                text(value, 20, .bold, "title")
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 12)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        }
    }

    private var versions: some View {
        Group {
            ForEach(model.rows) { row in
                card {
                    HStack(spacing: 12) {
                        rowTitle(row).padding(.vertical, 14)
                        button(row.current ? "当前" : "选择", width: 80) {
                            model.action("select", ["index": row.index])
                        }
                    }
                    .padding(.leading, 16)
                    .padding(.trailing, 14)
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

    private var resources: some View {
        Group {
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
            ForEach(model.rows) { row in
                card {
                    HStack(spacing: 12) {
                        VStack(alignment: .leading, spacing: 3) {
                            text(row.title, 14, .semibold, "rowTitle")
                            text(row.detail, 10, .regular, "detail")
                            if row.warning {
                                text("版本不一致，可能不兼容", 11, .medium, "orange")
                            }
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                        if page == "mods" {
                            Toggle(row.title, isOn: Binding(get: { row.enabled }, set: { enabled in
                                model.action("toggle", ["index": row.index, "enabled": enabled])
                            }))
                            .labelsHidden()
                            .fixedSize()
                        }
                    }
                    .padding(.horizontal, 16)
                    .padding(.vertical, 12)
                }
            }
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
                ExistingPageView(view: preview)
                    .aspectRatio(16.0 / 9.0, contentMode: .fit)
                    .frame(maxWidth: 240 * 16.0 / 9.0, maxHeight: 240)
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

    private var settings: some View {
        Group {
            text("设置", 28, .bold, "title").accessibilityAddTraits(.isHeader)
            settingsCard(spacing: 8) {
                eyebrow("外观")
                control("theme")
            }
            settingsCard(spacing: 7) {
                eyebrow("资源下载")
                control("source", height: 44)
                text("国内源由 BMCLAPI 提供，失败时自动使用 Mojang 官方源。下次下载生效。", 12, .regular, "body")
                settingValue("下载并发", "concurrencyValue")
                control("downloadConcurrency")
                text("同时下载 1–64 个资源文件，默认 64 路。修改后于下一次资源下载生效。", 11, .regular, "subdued")
            }
            settingsCard(spacing: 7) {
                settingValue("WASM 模组内存", "wasmValue")
                control("wasm")
                text("wasm 模组共享的线性内存上限，默认 1024 MB，按 256 MB 调节。设备内存紧张或加载 wasm 模组闪退时调低；调高只放宽上限，不会预占内存。下次启动游戏生效。",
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
                text("键鼠接入时触控键自动隐藏。视角方向不合适时在这里校正，设置会保存。", 11, .regular, "mouseHint")
                if !model.text("diagnostics").isEmpty {
                    text(model.text("diagnostics"), 12, .medium, "diagnostics")
                        .accessibilityIdentifier("nclr.settings.rawMouseDiagnostics")
                }
                VStack(alignment: .leading, spacing: 5) {
                    text("光标样式", 12, .medium, "caption").accessibilityHidden(true)
                    control("mouseCursor", height: 44)
                    if model.flag("customCursor") {
                        Button("选择光标 PNG") { model.action("cursor", [:]) }
                            .tint(model.color("accent"))
                            .frame(maxWidth: .infinity, minHeight: 44)
                    }
                }
                inputSlider("mouse", value: "mouseValue", valueWidth: 46)
                axisRows("mouseAxes")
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

    private func inputSlider(_ key: String, value: String, valueWidth: CGFloat) -> some View {
        HStack(spacing: 10) {
            text("灵敏度", 12, .medium, "caption")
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

private struct LauncherNavigation<Content: View>: View {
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
