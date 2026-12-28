import SwiftUI
import UIKit
import UniformTypeIdentifiers

// Keep all expensive package I/O and bytecode analysis off the main actor.
// A request always names its profile. Changing the launcher selection never
// redirects a pending conversion into a different version's storage.
private struct FabricBridge {
    let home: String
    let profile: String
    private static let queue = DispatchQueue(label: "nclr.fabric.inspect", qos: .userInitiated)
    private struct Reply: Decodable { let error: String?; let ok: Bool?; let layout_feedback: String? }

    func request(_ op: String, generation: String? = nil, id: String? = nil,
                 output: String? = nil, model: String? = nil) async throws -> FabricAnalysis? {
        var fields = ["op": op, "generation": generation, "id": id, "output": output].compactMapValues { $0 }
        if op == "apply", let model {
            fields["model"] = model
            fields["prompt"] = FabricModel.promptVersion
        }
        if op == "reload_jars", let documents = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask).first {
            fields["client_jar"] = documents.appendingPathComponent(".nclr-cache/client.jar").path
        }
        if op == "inspect", let documents = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask).first {
            fields["resources"] = documents.appendingPathComponent("horizon-client/26.4.1", isDirectory: true).path
        }
        let json = try JSONSerialization.data(withJSONObject: fields, options: [.withoutEscapingSlashes])
        let command = String(decoding: json, as: UTF8.self)
        return try await withCheckedThrowingContinuation { continuation in
            Self.queue.async {
                continuation.resume(with: Result {
                    guard let pointer = horizon_ios_fabric_semantic(home, profile, command) else {
                        throw FabricIssue("分析器未返回结果。")
                    }
                    defer { horizon_ios_free_string(pointer) }
                    let data = Data(bytes: pointer, count: strlen(pointer))
                    let decoder = JSONDecoder()
                    let reply = try decoder.decode(Reply.self, from: data)
                    if let issue = reply.error {
                        if op == "apply" { throw FabricRejection(message: issue, feedback: reply.layout_feedback) }
                        throw FabricIssue(issue)
                    }
                    if op == "inspect" {
                        let report = try decoder.decode(FabricAnalysis.self, from: data)
                        guard report.profile == profile else { throw FabricIssue("版本已变化，请重新分析。") }
                        return report
                    }
                    guard reply.ok == true else { throw FabricIssue("本地验证失败。") }
                    return nil
                })
            }
        }
    }
}

@MainActor
private final class FabricReviewState: ObservableObject {
    // One session per instance and profile. Dismissing the sheet leaves the confirmed batch
    // running, but the next sheet cannot start it a second time.
    private static var sessions = [String: FabricReviewState]()
    static func isBusy(home: String) -> Bool {
        sessions.values.contains { $0.bridge.home == home && $0.busy }
    }
    static func open(home: String, profile: String, refresh: Bool = true) -> FabricReviewState {
        let scope = (try? String(contentsOfFile: home + "/.nclr-instance-id", encoding: .utf8)) ?? home
        let key = scope + "/" + profile
        if sessions[key]?.bridge.home != home { sessions[key] = nil }
        let state = sessions[key] ?? FabricReviewState(bridge: FabricBridge(home: home, profile: profile), scope: scope)
        sessions[key] = state
        if refresh && !state.busy { state.refresh() }
        return state
    }

    private let bridge: FabricBridge
    var profile: String { bridge.profile }
    @Published private(set) var plan: FabricPlan
    @Published var report: FabricAnalysis? {
        didSet { plan = FabricPlan(report, level: plan.level) }
    }
    @Published var selected = Set<String>()
    @Published var pending = Set<String>()
    @Published var loading = false
    @Published var running = false
    @Published var checked = 0
    @Published var total = 0
    @Published var status = ""
    @Published var activityStatus = ""
    @Published var failures = [String: String]()
    @Published var advice = [String: FabricAnalysis.Choice]()
    private var worker: Task<Void, Never>?
    private var progress: FabricProgress?
    private var audit: FabricLLMAuditLog?
    private var interrupted = false
    var busy: Bool { loading || running }

    private let scope: String
    private let levelKey: String
    private let reviewCache: FabricReviewCache
    private init(bridge: FabricBridge, scope: String) {
        self.bridge = bridge
        self.scope = scope
        reviewCache = FabricReviewCache(home: bridge.home, profile: bridge.profile)
        let key = "nclr.fabric.assistance.\(bridge.profile).\(scope)"
        levelKey = key
        let saved = UserDefaults.standard.object(forKey: key) as? Int
        plan = FabricPlan(nil, level: saved.flatMap(FabricAssistanceLevel.init(rawValue:)) ?? .all)
    }

    func changeLevel(_ level: FabricAssistanceLevel) {
        guard !busy, plan.level != level else { return }
        selected.removeAll()
        plan = FabricPlan(report, level: level)
        UserDefaults.standard.set(level.rawValue, forKey: levelKey)
    }

    var proposed: Set<String> {
        plan.proposed(selected: selected, pending: pending, completed: Set(advice.keys))
    }
    var remaining: Set<String> { pending.intersection(plan.ids) }
    var failed: Set<String> { Set(failures.keys).intersection(plan.ids) }

    func reloadJars() async throws {
        guard !Self.isBusy(home: bridge.home) else { throw FabricIssue("请等待当前分析完成。") }
        loading = true
        defer { loading = false }
        _ = try await bridge.request("reload_jars")
        failures.removeAll()
        advice.removeAll()
        selected.removeAll()
        pending.removeAll()
        report = nil
        status = ""
    }

    func refresh() {
        guard !busy else { return }
        loading = true
        Task {
            defer { loading = false }
            do {
                let next = try await bridge.request("inspect")
                if report?.generation != next?.generation ||
                    report?.diagnoses.map(\.input) != next?.diagnoses.map(\.input) ||
                    report?.reviews.map(\.input) != next?.reviews.map(\.input) {
                    failures.removeAll()
                    advice.removeAll()
                    if let next {
                        let cache = reviewCache
                        advice = await Task.detached(priority: .userInitiated) { cache.load(next) }.value
                    }
                    selected.removeAll()
                    status = ""
                }
                report = next
                selected.formIntersection(plan.ids)
                pending = next.map { FabricCheckpoint.load($0, scope: self.scope) } ?? []
            } catch {
                report = nil
                status = error.localizedDescription
            }
        }
    }

    func reset(id: String?) {
        guard !busy, let report else { return }
        loading = true
        Task {
            defer { loading = false }
            do {
                _ = try await bridge.request("reset", generation: report.generation, id: id)
                if let id {
                    self.report?.record(id: id, choice: nil)
                } else {
                    var updated = report
                    for mod in report.mods {
                        for feature in mod.features where feature.applied != nil {
                            updated.record(id: feature.id, choice: nil)
                        }
                    }
                    self.report = updated
                }
                status = "已恢复静态结果。重新启动游戏后生效。"
            } catch { status = error.localizedDescription }
        }
    }

    func discardPending() {
        guard let report, !busy else { return }
        selected.subtract(pending)
        pending = []
        failures.removeAll()
        FabricCheckpoint.save(report, [], scope: scope)
        status = ""
    }

    func begin(_ batch: FabricBatch, model: FabricModel) {
        guard !busy, !batch.ids.isEmpty, batch.ids.isSubset(of: plan.ids),
              report?.generation == batch.report.generation else { return }
        let count = batch.ids.count
        do {
            audit = try FabricLLMAuditLog(home: bridge.home, profile: bridge.profile,
                                          generation: batch.report.generation, model: model.auditLabel)
        } catch {
            status = error.localizedDescription
            return
        }
        running = true
        interrupted = false
        checked = 0
        total = count
        pending.formUnion(batch.ids)
        FabricCheckpoint.save(batch.report, pending, scope: scope)
        failures = failures.filter { !batch.ids.contains($0.key) }
        status = "正在申请后台处理…"
        activityStatus = ""
        let progress = FabricProgress(total: total) { [weak self] in self?.stop(expired: true) }
        self.progress = progress
        progress.start { [weak self] info in
            guard let self, self.running else { return }
            self.activityStatus = info
            self.worker = Task { await self.process(batch, model: model) }
        }
    }

    private func process(_ batch: FabricBatch, model: FabricModel) async {
        var accepted = 0
        var diagnosed = 0, reviewed = 0, unsaved = 0
        var message: String?
        let version = batch.report.generation
        do {
            try await batch.run(parallelism: FabricModelSettings().parallelism, retry: { ids, attempt, delay in
                self.audit?.recordRetry(jobIDs: ids, attempt: attempt, delay: delay)
                self.status = "接口暂时不可用，等待第 \(attempt)/5 次重试…"
                try await Task.sleep(nanoseconds: UInt64(delay * 1_000_000_000))
            }, preflight: {
                self.status = "正在复核模组版本…"
                _ = try await self.bridge.request("check", generation: version)
            }, convert: { input, jobIDs in
                self.status = input.contains("\"validation_feedback\"") ? "正在根据本机校验结果修正回答…" : "正在分析所选功能…"
                self.progress?.update(checked: self.checked, stage: "正在分析功能")
                return try await model.convert(input, audit: self.audit, jobIDs: jobIDs)
            }, apply: { id, answer in
                self.status = "正在本机验证结果…"
                do {
                    _ = try await self.bridge.request("apply", generation: version, id: id, output: answer, model: model.auditLabel)
                    self.audit?.recordNativeVerification(jobID: id, success: true)
                } catch {
                    self.audit?.recordNativeVerification(jobID: id, success: false,
                                                          message: error.localizedDescription)
                    throw error
                }
            }, advance: { job, choice, failure in
                self.checked += 1
                if let choice {
                    if job.kind != .conversion {
                        self.advice[job.id] = choice
                        self.audit?.recordNativeVerification(jobID: job.id, success: true, message: choice.role ?? "")
                        if job.kind == .review {
                            reviewed += 1
                            do { try self.reviewCache.save(choice, job: job, report: batch.report) }
                            catch { unsaved += 1 }
                        } else {
                            diagnosed += 1
                        }
                    } else {
                        self.report?.record(id: job.id, choice: choice)
                    }
                    self.pending.remove(job.id)
                    self.selected.remove(job.id)
                    FabricCheckpoint.save(batch.report, self.pending, scope: self.scope)
                    accepted += 1
                } else {
                    let failure = failure ?? FabricFailure(error: FabricIssue("未通过验证"), stage: "batch")
                    self.failures[job.id] = failure.message
                    self.audit?.recordFailure(stage: failure.stage, category: failure.category,
                                              jobIDs: [job.id], message: failure.message)
                }
                self.progress?.update(checked: self.checked, stage: "已验证 \(accepted) 项")
            })
        } catch {
            if !Task.isCancelled {
                let detail = error.localizedDescription
                message = detail
                let failure = FabricFailure(error: error, stage: "batch")
                for id in batch.ids.intersection(pending) {
                    audit?.recordFailure(stage: failure.stage, category: failure.category,
                                         jobIDs: [id], message: failure.message)
                }
            }
        }
        audit?.finish(accepted: accepted, total: total, cancelled: Task.isCancelled,
                      error: message)
        audit = nil
        let remaining = total - accepted
        let applied = accepted - diagnosed - reviewed
        var detail = applied > 0 ? "转换结果重启后生效。" : ""
        if reviewed > 0 { detail += "已分析 \(reviewed) 个模组，结果见模组详情。" }
        if unsaved > 0 { detail += "\(unsaved) 项分析建议未能保存，退出应用前请先查看。" }
        if diagnosed > 0 { detail += "已诊断 \(diagnosed) 项进服风险，建议见模组详情。" }
        if remaining > 0 { detail += "其余 \(remaining) 项保留原方案，可重新选择。" }
        let prefix = Task.isCancelled ? (interrupted ? "后台处理已结束。" : "已停止。") : (message ?? "")
        status = "\(prefix)完成 \(accepted) / \(total) 项，已应用 \(applied) 项。\(detail)"
        end(success: remaining == 0)
    }

    func stop(expired: Bool = false) {
        guard running else { return }
        interrupted = expired
        if let worker {
            worker.cancel()
            status = "正在停止，已完成的结果会保留。"
        } else {
            status = "任务已停止，未发送模型请求。"
            audit?.finish(accepted: 0, total: total, cancelled: true, error: status)
            audit = nil
            end(success: false)
        }
    }

    private func end(success: Bool) {
        progress?.finish(success: success)
        progress = nil
        worker = nil
        running = false
    }
}

@objc(NCLRSemanticReview)
@MainActor
final class NCLRSemanticReview: NSObject {
    @objc(reloadHome:profile:completion:)
    static func reload(home: String, profile: String, completion: @escaping (String?) -> Void) {
        let state = FabricReviewState.open(home: home, profile: profile, refresh: false)
        Task {
            do { try await state.reloadJars(); completion(nil) }
            catch { completion(error.localizedDescription) }
        }
    }

    @objc(isBusyForHome:)
    static func isBusy(forHome home: String) -> Bool { FabricReviewState.isBusy(home: home) }

    @objc(controllerWithHome:profile:failures:accent:action:)
    static func controller(home: String, profile: String, failures: [String], accent: UIColor,
                           action: @escaping (String) -> Void) -> UIViewController {
        let state = FabricReviewState.open(home: home, profile: profile)
        return UIHostingController(rootView: FabricReportPage(state: state, imports: failures, accent: accent, action: action)
            .tint(Color(uiColor: accent)))
    }

    @objc static func clearAbandonedActivities() { FabricProgress.clearAbandonedActivities() }
}

private struct FabricReportDocument: FileDocument {
    static let readableContentTypes: [UTType] = [.plainText]
    let data: Data

    init(_ report: FabricAnalysis, importFailures: Int) {
        data = Data(report.textReport(importFailures: importFailures).utf8)
    }
    init(configuration: ReadConfiguration) throws {
        guard let contents = configuration.file.regularFileContents else {
            throw CocoaError(.fileReadCorruptFile)
        }
        data = contents
    }
    func fileWrapper(configuration: WriteConfiguration) throws -> FileWrapper {
        FileWrapper(regularFileWithContents: data)
    }
}

private struct FabricReportPage: View {
    @ObservedObject var state: FabricReviewState
    let imports: [String]
    let accent: UIColor
    let action: (String) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var filter = 0
    @State private var bottomInset: CGFloat = 0
    @State private var search = ""
    @State private var preview: FabricBatch?
    @State private var searching = false
    @FocusState private var searchFocused: Bool
    @State private var reset = false
    @State private var document: FabricReportDocument?
    @State private var exporting = false
    @State private var exportError = false

    var body: some View {
        NavigationView {
            List {
                if state.loading {
                    Section {
                        HStack(spacing: 14) {
                            ProgressView()
                            Text("正在检查本机模组…").foregroundStyle(.secondary)
                        }.padding(.vertical, 10)
                    }
                } else if let report = state.report {
                    if search.isEmpty {
                        overview(report)
                        if state.running || !state.status.isEmpty { activity }
                    }
                    if !imports.isEmpty {
                        DisclosureGroup("导入失败的文件 · \(imports.count)") {
                            ForEach(imports.indices, id: \.self) { Text(imports[$0]).font(.footnote) }
                        }.foregroundColor(.orange)
                    }
                    if !report.mods.isEmpty { results(report) }
                } else {
                    Section {
                        Label("无法读取报告", systemImage: "exclamationmark.triangle")
                        Text(state.status).font(.callout).foregroundStyle(.secondary)
                        Button("重试") { state.refresh() }
                    }
                }
            }
            .listStyle(.insetGrouped)
            .navigationTitle("模组转换")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("完成") { dismiss() } }
                ToolbarItemGroup(placement: .navigationBarTrailing) {
                    if let report = state.report, !state.loading {
                        if !report.mods.isEmpty {
                            Button {
                                if searching { closeSearch() } else { searching = true }
                            } label: {
                                Label(searching ? "结束搜索" : "搜索", systemImage: searching ? "xmark" : "magnifyingglass")
                            }
                            if state.running {
                                Button { state.stop() } label: { Label("停止并保留进度", systemImage: "stop.fill") }
                            }
                        }
                        Menu { tools(report) } label: { Label("选择和工具", systemImage: "ellipsis.circle") }
                            .disabled(state.busy)
                            .accessibilityIdentifier("fabric.semantic.tools")
                    }
                }
            }
            .safeAreaInset(edge: .top, spacing: 0) {
                if searching {
                    HStack {
                        Image(systemName: "magnifyingglass").foregroundStyle(.secondary)
                        TextField("搜索模组、功能或物品", text: $search)
                            .focused($searchFocused).submitLabel(.search)
                            .textInputAutocapitalization(.never).disableAutocorrection(true)
                            .onAppear { searchFocused = true }
                        if !search.isEmpty {
                            Button { search = "" } label: { Label("清空", systemImage: "xmark.circle.fill").labelStyle(.iconOnly) }
                        }
                    }
                    .padding(.horizontal, 16).frame(minHeight: 44)
                    .background(.regularMaterial, in: Capsule()).padding(.horizontal).padding(.bottom, 6)
                }
            }
            .overlay(alignment: .bottom) {
                if let report = state.report, !report.mods.isEmpty, !state.busy, !searchFocused {
                    let proposed = state.proposed
                    HStack(alignment: .bottom, spacing: 12) {
                        FabricAssistanceBar(level: state.plan.level, tasks: proposed.count) { level in
                            state.changeLevel(level)
                            if filter == 2 && state.plan.ids.isEmpty { filter = 0 }
                        }
                        if state.plan.level != .local {
                            FabricConversionButton(accent: accent, summary: previewTitle) { showPreview(proposed) }
                                .disabled(proposed.isEmpty)
                        }
                    }
                    .padding(.horizontal, 16).padding(.vertical, 10)
                    .background(GeometryReader { proxy in
                        Color.clear.preference(key: FabricBarHeight.self, value: proxy.size.height)
                    })
                }
            }
            .onPreferenceChange(FabricBarHeight.self) { bottomInset = $0 }
        }
        .navigationViewStyle(.stack)
        .sheet(item: $preview) { batch in
            FabricConfirmPage(batch: batch) { batch, model in
                preview = nil
                closeSearch()
                filter = 0
                state.begin(batch, model: model)
            }
        }
        .fileExporter(isPresented: $exporting, document: document, contentType: .plainText,
                      defaultFilename: "NCLR-Fabric-\(state.profile).txt") { result in
            document = nil
            if case .failure = result { exportError = true }
        }
        .alert("无法保存报告，请检查目标文件夹和可用空间。", isPresented: $exportError) {
            Button("好", role: .cancel) {}
        }
        .confirmationDialog("恢复全部默认方案？", isPresented: $reset) {
            Button("移除本版本的辅助结果", role: .destructive) { state.reset(id: nil) }
        } message: { Text("保留原始 JAR 和本机提取结果。") }
    }

    private var activity: some View {
        Section {
            if state.running {
                ProgressView(value: Double(state.checked), total: Double(max(1, state.total))) {
                    Text("AI 辅助 · \(state.checked) / \(state.total)").monospacedDigit()
                }
                if !state.activityStatus.isEmpty { Text(state.activityStatus).font(.footnote).foregroundStyle(.secondary) }
                Button("停止并保留进度", role: .cancel) { state.stop() }
            }
            if !state.status.isEmpty { Text(state.status).font(.callout) }
        }
    }

    private func overview(_ report: FabricAnalysis) -> some View {
        let risk = report.mods.filter(\.joinRisk).count
        let issues = report.mods.filter(\.unresolved).count
        let applied = report.mods.flatMap(\.features).filter { $0.applied != nil }.count
        let caution = risk > 0 || !imports.isEmpty
        let title = report.mods.isEmpty ? "没有已启用的模组" :
            (risk > 0 ? "\(risk) 个模组可能影响进服" : (imports.isEmpty ? "本机分析完成" : "部分文件未导入"))
        return Section {
            VStack(alignment: .leading, spacing: 12) {
                HStack(spacing: 12) {
                    Image(systemName: caution ? "exclamationmark.triangle.fill" : "shippingbox.fill")
                        .font(.title2).foregroundColor(caution ? .orange : .accentColor)
                        .frame(width: 46, height: 46)
                        .background((caution ? Color.orange : Color.accentColor).opacity(0.12), in: RoundedRectangle(cornerRadius: 12))
                    VStack(alignment: .leading, spacing: 4) {
                        Text(title).font(.headline)
                        Text("Fabric \(state.profile) · 已检查 \(report.mods.count) 个模组")
                            .font(.subheadline).foregroundStyle(.secondary)
                    }
                }
                if report.mods.isEmpty {
                    Text("导入 JAR 或启用模组后，点右上角重新分析。").font(.callout)
                } else {
                    Text(state.plan.level == .local ? "本机结果已启用。调整下方档位可开启 AI 辅助。" :
                         (risk > 0 ? "可在顶栏工具中诊断进服风险。服务器注册表和运行时注入仍需联机核验。" :
                         "本地方案已自动使用。服务器注册表和实际交互仍需进服核对。"))
                        .font(.subheadline).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                    Divider()
                    HStack(spacing: 6) {
                        metric("需关注 · 模组", value: issues, target: 1)
                        metric("本档可用 AI", value: state.plan.ids.count, target: 2)
                        metric("已应用项", value: applied, target: 3)
                    }
                    if state.plan.level == .everyMod {
                        let reviewed = state.plan.reviews.intersection(state.advice.keys).count
                        Text("已分析 \(reviewed) / \(report.mods.count) 个模组。点开模组查看建议。")
                            .font(.footnote).foregroundStyle(.secondary)
                    } else if state.plan.level != .local && state.plan.jobs.isEmpty {
                        Text(state.plan.retries.isEmpty ? "本档没有转换候选。调至全模组分析可逐个检查兼容性。" :
                             "本档的转换候选均已应用。重新转换失败时会保留原方案。")
                            .font(.footnote).foregroundStyle(.secondary)
                    }
                }
            }.padding(.vertical, 6)
        }
    }

    private func metric(_ title: String, value: Int, target: Int) -> some View {
        Button {
            filter = filter == target ? 0 : target
        } label: {
            VStack(spacing: 3) {
                Text("\(value)").font(.system(.title3, design: .rounded).bold()).monospacedDigit()
                    .foregroundColor(filter == target ? .accentColor : .primary)
                Text(title).font(.caption).foregroundStyle(.secondary)
            }
            .padding(.vertical, 5).frame(maxWidth: .infinity)
            .background(filter == target ? Color.accentColor.opacity(0.1) : Color.clear, in: RoundedRectangle(cornerRadius: 9))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(filter == target ? .isSelected : [])
    }

    private func matchingRows(_ report: FabricAnalysis) -> [Int] {
        report.mods.indices.filter { index in
            let mod = report.mods[index]
            let match = search.isEmpty || mod.id.localizedCaseInsensitiveContains(search)
                || mod.features.contains { $0.name.localizedCaseInsensitiveContains(search) || $0.evidence.localizedCaseInsensitiveContains(search) }
            if !match { return false }
            switch filter {
            case 1: return mod.unresolved
            case 2: return !availableIDs(report, index).isEmpty
            case 3: return mod.features.contains { $0.applied != nil }
            case 4: return mod.features.contains { $0.id.hasPrefix("state-layout/") || ["states", "state_hooks", "state_report", "state_declaration"].contains($0.id) }
            default: return true
            }
        }.sorted { FabricAnalysis.Mod.reportOrder(report.mods[$0], report.mods[$1]) }
    }

    private func availableIDs(_ report: FabricAnalysis, _ index: Int) -> Set<String> {
        let mod = report.mods[index]
        var ids = Set(mod.features.filter(\.canConvert).map(\.id))
        ids.insert(mod.diagnosisID)
        ids.insert(report.reviews[index].id)
        return ids.intersection(state.plan.ids)
    }

    @ViewBuilder
    private func results(_ report: FabricAnalysis) -> some View {
        let rows = matchingRows(report)
        Section {
            Picker("显示范围", selection: $filter) {
                Text("全部").tag(0)
                Text("需关注").tag(1)
                Text("可用 AI").tag(2)
                Text("已应用").tag(3)
                Text("状态").tag(4)
            }.pickerStyle(.segmented).listRowInsets(EdgeInsets()).listRowBackground(Color.clear)
            if rows.isEmpty {
                VStack(spacing: 8) {
                    Text("当前范围内没有匹配项").foregroundStyle(.secondary)
                    Button("查看全部模组") { filter = 0; search = "" }
                }.frame(maxWidth: .infinity).padding(.vertical)
            }
            ForEach(rows, id: \.self) { index in
                let mod = report.mods[index]
                let ids = availableIDs(report, index)
                let hasAdvice = state.advice[mod.diagnosisID] != nil || state.advice[report.reviews[index].id] != nil
                NavigationLink {
                    FabricModDetail(state: state, index: index, modID: mod.id, action: action)
                } label: {
                    FabricModRow(mod: mod, available: ids.count, selected: ids.intersection(state.selected).count,
                                 hasAdvice: hasAdvice)
                }
            }
        } footer: {
            Text("共 \(rows.count) 个模组 · 点击模组查看依据和单项设置")
                .padding(.bottom, bottomInset)
        }
    }

    private func closeSearch() {
        searchFocused = false
        searching = false
        search = ""
    }

    private var previewTitle: String {
        let next = state.proposed
        if state.plan.level == .local { return "AI 已关闭" }
        if next.isEmpty { return "暂无任务" }
        if !state.selected.isEmpty { return "已选 \(next.count) 项" }
        if next == state.remaining { return "继续处理 · \(next.count) 项" }
        if next.isSubset(of: state.plan.retries) { return "重新转换 · \(next.count) 项" }
        if next.isSubset(of: state.plan.diagnoses) { return "进服诊断 · \(next.count) 项" }
        if next == state.plan.reviews {
            return next.isSubset(of: state.advice.keys) ? "重新分析 · \(next.count) 项" : "分析 \(next.count) 个模组"
        }
        return "预览 · \(next.count) 项"
    }

    private func showPreview(_ ids: Set<String>) {
        guard !state.busy, let report = state.report else { return }
        let batch = FabricBatch(report: report, selection: ids, level: state.plan.level)
        if !batch.groups.isEmpty { preview = batch }
    }

    @ViewBuilder private func tools(_ report: FabricAnalysis) -> some View {
        let plan = state.plan
        if !plan.ids.isEmpty {
            Section {
                Menu {
                    if !plan.jobs.isEmpty { Button("选择未应用的转换项") { state.selected = plan.jobs } }
                    if !plan.reviews.isEmpty { Button("逐个分析全部模组") { state.selected = plan.reviews } }
                    if !plan.diagnoses.isEmpty { Button("选择进服诊断") { state.selected = plan.diagnoses } }
                    if !plan.retries.isEmpty { Button("重新转换已应用项") { state.selected = plan.retries } }
                    Button("按模组挑选") { closeSearch(); filter = 2 }
                    let visible = Set(matchingRows(report).flatMap { availableIDs(report, $0) })
                    if !visible.isEmpty {
                        let all = visible.isSubset(of: state.selected)
                        Button(all ? "取消选择当前结果" : "选择当前结果 · \(visible.count) 项") {
                            if all { state.selected.subtract(visible) } else { state.selected.formUnion(visible) }
                        }
                    }
                    if !state.remaining.isEmpty { Button("只选未完成项") { state.selected = state.remaining } }
                    if !state.failed.isEmpty { Button("只选失败项") { state.selected = state.failed } }
                    if !state.selected.isEmpty { Button("清空选择") { state.selected.removeAll() } }
                } label: { Label("选择", systemImage: "checklist") }
                if !plan.states.isEmpty {
                    let fresh = plan.states.intersection(plan.jobs)
                    let states = fresh.isEmpty ? plan.states : fresh
                    Button { showPreview(states) } label: {
                        Label("AI 分析状态变更 · \(states.count) 项", systemImage: "square.stack.3d.up")
                    }
                }
                if !plan.diagnoses.isEmpty {
                    Button { showPreview(plan.diagnoses) } label: {
                        Label("AI 诊断进服风险 · \(plan.diagnoses.count) 个模组", systemImage: "stethoscope")
                    }
                }
            }
        }
        Section {
            Button { state.refresh() } label: { Label("重新分析", systemImage: "arrow.clockwise") }
                .accessibilityIdentifier("fabric.semantic.inspect")
            if state.profile == "1.21.1" {
                Button {
                    closeSearch()
                    filter = 4
                    state.refresh()
                } label: { Label("分析状态变更", systemImage: "square.stack.3d.up") }
                .accessibilityIdentifier("fabric.semantic.states")
            }
            Button {
                document = FabricReportDocument(report, importFailures: imports.count)
                exporting = true
            } label: { Label("导出完整报告", systemImage: "square.and.arrow.up") }
            .accessibilityIdentifier("fabric.semantic.export")
        }
        if !state.pending.isEmpty {
            Button("清除未完成记录", role: .destructive) { state.discardPending() }
        }
        if !report.appliedIDs.isEmpty {
            Button("恢复全部默认方案", role: .destructive) { reset = true }
        }
    }
}

private struct FabricBarHeight: PreferenceKey {
    static var defaultValue: CGFloat { 0 }
    static func reduce(value: inout CGFloat, nextValue: () -> CGFloat) { value = max(value, nextValue()) }
}

private struct FabricAssistanceGlass: ViewModifier {
    @Environment(\.accessibilityReduceTransparency) private var opaque

    func body(content: Content) -> some View {
        Group {
            if opaque {
                content.background(Color(uiColor: .secondarySystemGroupedBackground), in: Capsule())
            } else if #available(iOS 26.0, *) {
                content.glassEffect(.regular, in: Capsule())
            } else {
                content.background(.regularMaterial, in: Capsule())
                    .overlay(Capsule().strokeBorder(.white.opacity(0.3), lineWidth: 0.8))
            }
        }
        .shadow(color: .black.opacity(0.09), radius: 8, y: 3)
    }
}

private struct FabricConversionButton: View {
    let accent: UIColor
    let summary: String
    let preview: () -> Void
    @Environment(\.isEnabled) private var enabled
    @Environment(\.accessibilityReduceTransparency) private var opaque
    @Environment(\.colorScheme) private var scheme

    private var ink: Color {
        guard enabled else { return .secondary }
        let traits = UITraitCollection(userInterfaceStyle: scheme == .dark ? .dark : .light)
        var r: CGFloat = 0, g: CGFloat = 0, b: CGFloat = 0
        accent.resolvedColor(with: traits).getRed(&r, green: &g, blue: &b, alpha: nil)
        return 0.299 * r + 0.587 * g + 0.114 * b > 0.55 ? .black : .white
    }

    var body: some View {
        Button(action: preview) {
            Image(systemName: "wand.and.stars")
                .font(.system(size: 22, weight: .medium))
                .foregroundStyle(ink)
                .frame(width: 54, height: 54)
                .contentShape(Circle())
        }
        .buttonStyle(.plain)
        .background {
            let tint = Color(uiColor: accent)
            if !enabled {
                Circle().fill(Color(uiColor: .secondarySystemGroupedBackground))
            } else if opaque {
                Circle().fill(tint)
            } else if #available(iOS 26.0, *) {
                Color.clear.glassEffect(.regular.tint(tint).interactive(), in: Circle())
            } else {
                Circle().fill(.regularMaterial).overlay(Circle().fill(tint.opacity(0.9)))
            }
        }
        .shadow(color: .black.opacity(0.12), radius: 8, y: 3)
        .accessibilityLabel("开始转换")
        .accessibilityValue(summary)
        .accessibilityHint("预览所选任务，确认后开始")
        .accessibilityIdentifier("fabric.semantic.preview")
    }
}

private struct FabricAssistanceBar: View {
    let level: FabricAssistanceLevel
    let tasks: Int
    let change: (FabricAssistanceLevel) -> Void

    var body: some View {
        let count = FabricAssistanceLevel.allCases.count
        let position = Binding<Double>(get: { Double(level.rawValue) }, set: { value in
            if let next = FabricAssistanceLevel(rawValue: Int(value.rounded())) { change(next) }
        })
        return VStack(spacing: 8) {
            HStack(spacing: 8) {
                badge("\(level.rawValue + 1)/\(count) \(level.title)")
                Spacer(minLength: 0)
                badge("\(tasks)项")
            }
            .accessibilityHidden(true)
            .allowsHitTesting(false)
            Group {
                if #available(iOS 26.0, *) {
                    Slider(value: position, in: 0...Double(count - 1), step: 1,
                           label: { Text("AI 辅助程度") }, tick: { SliderTick($0) })
                        .labelsHidden()
                } else {
                    Slider(value: position, in: 0...Double(count - 1), step: 1)
                }
            }
            .padding(.horizontal, 18).frame(minHeight: 54)
            .modifier(FabricAssistanceGlass())
            .accessibilityLabel("AI 辅助程度")
            .accessibilityValue("\(level.rawValue + 1) 档，\(level.title)，\(level.detail)，\(tasks)项")
            .accessibilityIdentifier("fabric.semantic.level")
        }
        .frame(maxWidth: 520)
    }

    private func badge(_ text: String) -> some View {
        Text(verbatim: text)
            .font(.subheadline.weight(.semibold)).monospacedDigit()
            .lineLimit(1).minimumScaleFactor(0.75)
            .padding(.horizontal, 14).padding(.vertical, 8)
            .modifier(FabricAssistanceGlass())
    }
}

private struct FabricModRow: View {
    let mod: FabricAnalysis.Mod
    let available: Int
    let selected: Int
    let hasAdvice: Bool

    var body: some View {
        let lead = mod.features.first { $0.affects_join } ?? mod.features.first { $0.unresolved }
        let icon = mod.joinRisk ? "exclamationmark.triangle.fill" : (mod.unresolved ? "info.circle.fill" : "checkmark.circle.fill")
        let color: Color = mod.joinRisk ? .orange : (mod.unresolved ? .secondary : .green)
        HStack(spacing: 12) {
            Image(systemName: icon).font(.title3).foregroundColor(color)
            VStack(alignment: .leading, spacing: 4) {
                Text(verbatim: mod.id).font(.body.weight(.medium)).lineLimit(2)
                Text(lead?.name ?? (mod.offers.isEmpty ? "已分析" : "可优化外观或交互"))
                    .font(.caption).foregroundStyle(.secondary).lineLimit(2)
            }
            Spacer(minLength: 4)
            if available > 0 || hasAdvice {
                Text(selected > 0 ? "已选 \(selected)" : (hasAdvice ? "查看建议" : "AI \(available)"))
                    .font(.caption.weight(.semibold)).foregroundColor(.accentColor)
                    .padding(.horizontal, 8).padding(.vertical, 4)
                    .background(Color.accentColor.opacity(0.09), in: Capsule())
            }
        }.padding(.vertical, 5)
    }
}

private struct FabricModDetail: View {
    @ObservedObject var state: FabricReviewState
    let index: Int
    let modID: String
    let action: (String) -> Void
    private typealias Feature = FabricAnalysis.Feature
    var body: some View {
        List {
            if let report = state.report, report.mods.indices.contains(index), report.mods[index].id == modID {
                let mod = report.mods[index]
                let review = report.reviews[index]
                let offers = mod.offers.filter { state.plan.jobs.contains($0.id) }
                if !mod.version.isEmpty { Text(verbatim: "版本 " + mod.version).foregroundStyle(.secondary) }
                if state.plan.reviews.contains(review.id) || state.advice[review.id] != nil || state.failures[review.id] != nil {
                    Section("AI 模组分析") {
                        if let guidance = state.advice[review.id]?.guidance {
                            Text(verbatim: guidance).font(.callout).textSelection(.enabled)
                        } else {
                            Text("根据本机提取的资源、依赖和运行限制给出核对建议。")
                                .font(.footnote).foregroundStyle(.secondary)
                        }
                        if state.plan.reviews.contains(review.id) {
                            Toggle("选中模组分析，返回报告预览", isOn: selection(review.id)).disabled(state.busy)
                        }
                        if let failure = state.failures[review.id] { Text(failure).foregroundColor(.orange) }
                    }
                }
                if let job = report.diagnoses.first(where: { $0.id == mod.diagnosisID }) {
                    Section("AI 进服诊断") {
                        if let suggestion = state.advice[job.id] {
                            Text(suggestion.guidance ?? "模型没有给出可用建议。").font(.callout).textSelection(.enabled)
                        }
                        let suggestedAction = state.advice[job.id].flatMap {
                            $0.role.flatMap { FabricAnalysis.JoinAction(rawValue: $0) }
                        }
                        steps(mod, suggestion: suggestedAction)
                        if state.plan.diagnoses.contains(job.id) {
                            Toggle("选中诊断，返回报告预览", isOn: selection(job.id)).disabled(state.busy)
                        }
                        if let failure = state.failures[job.id] { Text(failure).foregroundColor(.orange) }
                    }
                }
                group("可能影响进服", mod.features.filter(\.affects_join))
                group("兼容性说明", mod.features.filter { !$0.affects_join && $0.unresolved })
                if !offers.isEmpty {
                    let ids = Set(offers.map(\.id))
                    let all = ids.isSubset(of: state.selected)
                    Section {
                        Button(all ? "取消本模组的选择" : "选中本模组全部 \(ids.count) 项") {
                            if all { state.selected.subtract(ids) } else { state.selected.formUnion(ids) }
                        }.disabled(state.busy)
                        ForEach(offers, id: \.id) { item in
                            VStack(alignment: .leading, spacing: 4) {
                                Toggle(isOn: Binding(get: { state.selected.contains(item.id) }, set: { flag in
                                    if flag { state.selected.insert(item.id) } else { state.selected.remove(item.id) }
                                })) { Text(verbatim: item.name).font(.subheadline) }.disabled(state.busy)
                                Text(verbatim: item.evidence).font(.footnote).foregroundStyle(.secondary)
                                if let reason = state.failures[item.id] {
                                    Text(reason).font(.footnote).foregroundColor(.orange)
                                }
                            }.padding(.vertical, 3)
                        }
                    } header: { Text("AI 辅助") } footer: { Text("选好后返回报告预览。确认前不会发送请求。") }
                }
                group("已应用的方案", mod.features.filter { $0.applied != nil })
                group("本机分析", mod.features.filter { !$0.affects_join && !$0.unresolved && $0.input == nil && $0.applied == nil })
                if !mod.sha256.isEmpty {
                    DisclosureGroup("JAR 指纹") {
                        Text(verbatim: mod.sha256).font(.caption.monospaced()).textSelection(.enabled)
                    }
                }
            }
        }
        .navigationTitle(modID)
        .navigationBarTitleDisplayMode(.inline)
    }

    @ViewBuilder private func steps(_ mod: FabricAnalysis.Mod, suggestion: FabricAnalysis.JoinAction?) -> some View {
        let risks = mod.features.filter(\.affects_join)
        let dependency = risks.compactMap(\.dependency).first
        if let dependency {
            Text(verbatim: dependency.detail).font(.subheadline).textSelection(.enabled)
            if !dependency.installed.isEmpty {
                Text("先备份对应模组，再移走冲突的版本。请勿同时启用两个版本。更换 JAR 后请重新分析状态变更。")
                    .font(.footnote).foregroundStyle(.secondary)
            }
            if dependency.id != mod.id, let target = state.report?.mods.firstIndex(where: { $0.id == dependency.id }) {
                NavigationLink("查看 \(dependency.id) 的版本和风险") {
                    FabricModDetail(state: state, index: target, modID: dependency.id, action: action)
                }
            }
        }
        if risks.contains(where: { ["dependencies", "metadata", "package"].contains($0.id) }) || suggestion == .reimport {
            Button { action("jar") } label: {
                Label(dependency.map { "导入兼容的 \($0.id) JAR" } ?? "导入原始 JAR", systemImage: "square.and.arrow.down")
            }.disabled(state.busy)
        }
        let localLayouts = mod.offers.filter { state.plan.jobs.contains($0.id) && $0.id.hasPrefix("state-layout/") }
        if suggestion == .applyLocalStateLayouts, !localLayouts.isEmpty {
            Button {
                state.selected.formUnion(localLayouts.map { $0.id })
            } label: {
                Label("选中本机状态布局（" + String(localLayouts.count) + " 项）", systemImage: "wand.and.stars")
            }.disabled(state.busy)
        }
        Button { state.refresh() } label: {
            Label("重新检查进服风险", systemImage: "arrow.clockwise")
        }.disabled(state.busy)
    }

    private func selection(_ id: String) -> Binding<Bool> {
        Binding(get: { state.selected.contains(id) }, set: { on in
            if on { state.selected.insert(id) } else { state.selected.remove(id) }
        })
    }

    @ViewBuilder private func group(_ title: String, _ features: [Feature]) -> some View {
        if !features.isEmpty {
            Section {
                ForEach(features.indices, id: \.self) { idx in
                    let feature = features[idx]
                    VStack(alignment: .leading, spacing: 6) {
                        Text(verbatim: feature.name).font(.subheadline.weight(.semibold))
                        if let result = feature.resultText {
                            Text(verbatim: result).font(.callout).foregroundStyle(.secondary)
                            if let basis = feature.applied?.basis, !basis.isEmpty {
                                DisclosureGroup("查看状态依据") {
                                    Text(verbatim: basis.joined(separator: "\n"))
                                        .font(.caption.monospaced()).textSelection(.enabled)
                                }
                            }
                            if state.plan.retries.contains(feature.id) {
                                Toggle("重新转换此项", isOn: selection(feature.id)).disabled(state.busy)
                                if let failure = state.failures[feature.id] { Text(failure).foregroundColor(.orange) }
                            }
                            Button("恢复默认方案") { state.reset(id: feature.id) }
                                .buttonStyle(.borderless).disabled(state.busy)
                        } else {
                            Text(feature.title).font(.caption).foregroundColor(feature.affects_join ? .orange : .secondary)
                            Text(verbatim: feature.evidence).font(.footnote).foregroundStyle(.secondary).textSelection(.enabled)
                            if let hint = feature.guidance {
                                Label(hint, systemImage: "lightbulb").font(.footnote)
                            }
                        }
                    }.padding(.vertical, 4)
                }
            } header: { Text(title) }
        }
    }
}

private struct FabricConfirmPage: View {
    let batch: FabricBatch
    let confirm: (FabricBatch, FabricModel) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var settings = FabricModelSettings()
    @State private var editing = false
    @State private var token = ""
    @State private var stored = false
    @State private var error = ""
    @State private var asking = false

    private var remote: Bool { settings.remote }
    private var address: URL? { settings.address }
    private var temporaryKey: String { token.trimmingCharacters(in: .whitespacesAndNewlines) }
    private var issue: String? {
        if !remote { return FabricModel.localStatus }
        if address == nil { return "请在模型设置中检查服务地址。" }
        do {
            try FabricModel.validateModel(settings.model)
            if !token.isEmpty || !stored { try FabricModel.validateToken(temporaryKey) }
        } catch { return error.localizedDescription }
        return nil
    }

    var body: some View {
        NavigationView {
            Form {
                Section {
                    Button { editing = true } label: {
                        HStack(spacing: 12) {
                            Image(systemName: remote ? "cloud" : "iphone").font(.title2)
                            VStack(alignment: .leading, spacing: 4) {
                                Text(verbatim: settings.title).font(.headline).foregroundStyle(.primary)
                                Text(verbatim: remote ? (address?.host ?? "检查服务地址") : "仅在本机处理")
                                    .font(.subheadline).foregroundStyle(.secondary)
                            }
                            Spacer()
                            Text("设置").fixedSize()
                            Image(systemName: "chevron.right").font(.caption.bold())
                        }.frame(minHeight: 44).contentShape(Rectangle())
                    }
                    .accessibilityIdentifier("fabric.semantic.settings")
                    if remote && (!stored || !token.isEmpty) {
                        SecureField("本次转换的 API 密钥", text: $token)
                            .textInputAutocapitalization(.never).disableAutocorrection(true)
                    }
                    if let issue { Text(issue).font(.footnote).foregroundColor(.orange) }
                } header: { Text("使用模型") }
                Section {
                    Text("\(batch.ids.count) 项任务 · 合并为 \(batch.groups.count) 次推理")
                    if batch.groups.contains(where: { $0.jobs.contains { $0.id.hasPrefix("state-layout/") } }) {
                        Text("状态任务会分析注入方法、调用链、属性和配置条件。")
                            .font(.footnote).foregroundStyle(.secondary)
                    }
                    Text("最多 \(settings.parallelism) 路并行。网络中断、超时或临时限流最多重试 5 次。状态和分析建议格式错误最多修正 2 次，在线服务可能另计费用。")
                    if batch.reviewCount > 0 {
                        Text("逐个分析 \(batch.reviewCount) 个模组。模型会收到各模组的版本、资源、依赖和功能摘要。分析建议可在详情查看，不会直接改写转换结果。")
                            .font(.footnote).foregroundStyle(.secondary)
                    }
                    if batch.diagnosisCount > 0 {
                        Text("含 \(batch.diagnosisCount) 项进服诊断。会使用模组标识、版本、依赖约束、状态风险及相关的类、方法、条件和资源片段。不会上传 JAR 或服务器数据。")
                            .font(.footnote).foregroundStyle(.secondary)
                    }
                    Text("预计输入约 \(batch.tokens) tokens。推理时间和输出长度由模型决定。")
                        .font(.footnote).foregroundStyle(.secondary)
                    Text(remote
                         ? "所选服务商将收到下方的提示与提取片段，可能包含模组名称与版本、进服风险摘要、类名、方法名、枚举常量名、资源名、模型部件、外观候选和方块行为统计。费用和留存规则由服务商决定。不会上传 JAR、账号、服务器数据、表单输入或存档。"
                         : "相同的证据只处理一次，每项结果都要通过本地验证。可以随时停止。")
                        .font(.footnote)
                    if batch.reviewCount < batch.ids.count {
                        DisclosureGroup("转换与诊断提示词") { snippet(FabricModel.prompt) }
                    }
                    if batch.reviewCount > 0 {
                        DisclosureGroup("模组分析提示词") { snippet(FabricModel.reviewPrompt) }
                    }
                    DisclosureGroup("查看全部输入片段") {
                        ForEach(batch.groups.indices, id: \.self) { i in
                            let group = batch.groups[i]
                            DisclosureGroup(group.jobs.first?.title ?? "片段 \(i + 1)") {
                                ForEach(group.jobs) { job in Text(verbatim: job.title).font(.caption) }
                                snippet(group.input)
                                if remote && settings.structured, let proposal = try? FabricProposal(group.input) {
                                    Text("响应格式").font(.caption)
                                    snippet(String(decoding: proposal.schemaBytes, as: UTF8.self))
                                }
                            }
                        }
                    }
                } header: { Text(remote ? "发送预览" : "本机输入预览") }
                if !error.isEmpty { Text(error).font(.callout).foregroundColor(.red) }
            }
            .safeAreaInset(edge: .bottom) {
                VStack(spacing: 8) {
                    Button {
                        if remote { asking = true } else { start() }
                    } label: {
                        Label(remote ? "确认发送并开始" : "开始本机转换", systemImage: "wand.and.stars")
                            .frame(maxWidth: .infinity, minHeight: 30)
                    }
                    .buttonStyle(.borderedProminent)
                    .disabled(issue != nil || batch.groups.isEmpty)
                    .accessibilityIdentifier("fabric.semantic.confirm")
                    Text("可随时停止并续跑，后台运行时间由 iOS 决定。")
                        .font(.caption).foregroundStyle(.secondary)
                }.padding().background(.regularMaterial)
            }
            .navigationTitle("辅助转换预览")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("返回") { dismiss() } }
            }
            .confirmationDialog(remote ? "发送至 \(address?.host ?? "")？" : "开始本机转换？",
                                isPresented: $asking, titleVisibility: .visible) {
                Button(remote ? "发送 \(batch.groups.count) 次请求" : "仅在本机运行") { start() }
            } message: {
                Text(remote ? "\(settings.model)\n\(address?.absoluteString ?? "")\n仅发送预览中的片段。可能产生费用。" :
                        "未通过验证的功能将保留静态结果。")
            }
            .onAppear { checkVault() }
            .sheet(isPresented: $editing, onDismiss: { checkVault() }) {
                FabricModelSettingsPage(settings: settings, temporaryKey: token) { temporaryKey in
                    settings = FabricModelSettings()
                    token = temporaryKey
                }
            }
        }.navigationViewStyle(.stack)
    }

    private func snippet(_ value: String) -> some View {
        Text(verbatim: value).font(.system(.caption, design: .monospaced))
            .textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading)
    }

    private func checkVault() {
        error = ""
        stored = false
        if remote, let address {
            do { stored = try FabricVault.read(address) != nil }
            catch { self.error = error.localizedDescription }
        }
    }

    private func start() {
        guard issue == nil else { return }
        do {
            let model = try settings.resolve(temporaryKey: temporaryKey)
            token = ""
            confirm(batch, model)
        } catch { self.error = error.localizedDescription }
    }
}
