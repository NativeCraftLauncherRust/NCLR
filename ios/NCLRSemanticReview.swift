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
        if op == "inspect", let documents = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask).first {
            fields["resources"] = documents.appendingPathComponent("horizon-client/26.3", isDirectory: true).path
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
    static func open(home: String, profile: String) -> FabricReviewState {
        let scope = (try? String(contentsOfFile: home + "/.nclr-instance-id", encoding: .utf8)) ?? home
        let key = scope + "/" + profile
        if sessions[key]?.bridge.home != home { sessions[key] = nil }
        let state = sessions[key] ?? FabricReviewState(bridge: FabricBridge(home: home, profile: profile), scope: scope)
        sessions[key] = state
        if !state.busy { state.refresh() }
        return state
    }

    private let bridge: FabricBridge
    var profile: String { bridge.profile }
    @Published var report: FabricAnalysis?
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
    private init(bridge: FabricBridge, scope: String) { self.bridge = bridge; self.scope = scope }

    func refresh() {
        guard !busy else { return }
        loading = true
        Task {
            defer { loading = false }
            do {
                let next = try await bridge.request("inspect")
                if report?.generation != next?.generation ||
                    report?.diagnoses.map(\.input) != next?.diagnoses.map(\.input) {
                    failures.removeAll()
                    advice.removeAll()
                    selected.removeAll()
                    status = ""
                }
                selected.formIntersection(next?.available.map(\.id) ?? [])
                report = next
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
        guard !busy, !batch.ids.isEmpty, report?.generation == batch.report.generation else { return }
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
        var diagnosed = 0
        var message: String?
        let version = batch.report.generation
        do {
            try await batch.run(preflight: {
                self.status = "正在复核模组版本…"
                _ = try await self.bridge.request("check", generation: version)
            }, convert: { input, jobIDs in
                self.status = input.contains("\"validation_feedback\"") ? "正在根据本机校验结果修正状态布局…" : "正在分析所选功能…"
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
                    if job.diagnosis, let role = choice.role,
                       FabricAnalysis.JoinAction(rawValue: role) != nil,
                       choice.guidance != nil {
                        self.advice[job.id] = choice
                        self.audit?.recordNativeVerification(jobID: job.id, success: true, message: role)
                        diagnosed += 1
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
                for id in batch.ids {
                    audit?.recordFailure(stage: failure.stage, category: failure.category,
                                         jobIDs: [id], message: failure.message)
                }
            }
        }
        audit?.finish(accepted: accepted, total: total, cancelled: Task.isCancelled,
                      error: message)
        audit = nil
        let remaining = total - accepted
        var detail = accepted > diagnosed ? "转换结果重启后生效。" : ""
        if diagnosed > 0 { detail += "诊断建议见模组详情，仍需核对进服结果。" }
        if remaining > 0 { detail += "其余 \(remaining) 项保留原方案，可重新选择。" }
        let prefix = Task.isCancelled ? (interrupted ? "后台处理已结束。" : "已停止。") : (message ?? "")
        status = "\(prefix)完成 \(accepted) / \(total) 项，已应用 \(accepted - diagnosed) 项，诊断 \(diagnosed) 项。\(detail)"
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
    @objc(isBusyForHome:)
    static func isBusy(forHome home: String) -> Bool { FabricReviewState.isBusy(home: home) }

    @objc(controllerWithHome:profile:failures:action:)
    static func controller(home: String, profile: String, failures: [String],
                           action: @escaping (String) -> Void) -> UIViewController {
        let state = FabricReviewState.open(home: home, profile: profile)
        return UIHostingController(rootView: FabricReportPage(state: state, imports: failures, action: action))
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
    let action: (String) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var filter = 0
    @State private var search = ""
    @State private var preview = false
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
            .searchable(text: $search, prompt: "搜索模组、功能或物品")
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("完成") { dismiss() } }
                ToolbarItem(placement: .primaryAction) {
                    Menu {
                        Button { state.refresh() } label: { Label("重新分析", systemImage: "arrow.clockwise") }
                            .accessibilityIdentifier("fabric.semantic.inspect")
                        if state.profile == "1.21.1" {
                            Button {
                                search = ""
                                filter = 4
                                state.refresh()
                            } label: { Label("分析状态变更", systemImage: "square.stack.3d.up") }
                            .accessibilityIdentifier("fabric.semantic.states")
                        }
                        if let report = state.report {
                            Button {
                                document = FabricReportDocument(report, importFailures: imports.count)
                                exporting = true
                            } label: { Label("导出完整报告", systemImage: "square.and.arrow.up") }
                            .accessibilityIdentifier("fabric.semantic.export")
                            if !state.pending.isEmpty {
                                Button("清除未完成记录", role: .destructive) { state.discardPending() }
                            }
                            if report.mods.contains(where: { $0.features.contains(where: { $0.applied != nil }) }) {
                                Button("恢复全部默认方案", role: .destructive) { reset = true }
                            }
                        }
                    } label: { Label("更多操作", systemImage: "ellipsis.circle") }
                    .disabled(state.busy)
                }
            }
            .safeAreaInset(edge: .bottom) {
                if let report = state.report, !state.busy, !report.available.isEmpty {
                    actionBar(report)
                }
            }
        }
        .navigationViewStyle(.stack)
        .sheet(isPresented: $preview) {
            if let report = state.report {
                FabricConfirmPage(batch: FabricBatch(report: report, selection: state.selected)) { batch, model in
                    preview = false
                    search = ""
                    filter = 0
                    state.begin(batch, model: model)
                }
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
                    Text(risk > 0 ? "启动器会从原版状态表和本机 JAR 生成状态目录。AI 可补全属性顺序并诊断进服风险，服务器注册表和运行时注入仍需联机核验。" :
                         "本地方案已自动使用。服务器注册表和实际交互仍需进服核对。")
                        .font(.subheadline).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                    Divider()
                    HStack(spacing: 6) {
                        metric("需关注 · 模组", value: issues, target: 1)
                        metric("可用 AI", value: report.available.count, target: 2)
                        metric("已应用项", value: applied, target: 3)
                    }
                    if !report.stateJobs.isEmpty {
                        Button {
                            let pending = report.jobs.filter { $0.id.hasPrefix("state-layout/") }
                            state.selected = Set((pending.isEmpty ? report.stateJobs : pending).map(\.id))
                            preview = true
                        } label: {
                            Label("AI 分析状态变更 · \(report.stateJobs.count) 项", systemImage: "square.stack.3d.up")
                        }.buttonStyle(.borderless).disabled(state.busy)
                    }
                    if !report.diagnoses.isEmpty {
                        Button {
                            state.selected = Set(report.diagnoses.map(\.id))
                            preview = true
                        } label: {
                            Label("AI 诊断进服风险 · \(report.diagnoses.count) 个模组", systemImage: "stethoscope")
                        }.buttonStyle(.borderless).disabled(state.busy)
                    }
                    if report.jobs.isEmpty {
                        Text(report.retries.isEmpty ? "本次没有可验证的转换候选。可在模组详情查看缺少的依据。" :
                             "当前转换候选均已应用。可重新转换，失败或跳过会保留原方案。")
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

    @ViewBuilder
    private func results(_ report: FabricAnalysis) -> some View {
        let rows = report.mods.filter { mod in
            let match = search.isEmpty || mod.id.localizedCaseInsensitiveContains(search)
                || mod.features.contains { $0.name.localizedCaseInsensitiveContains(search) || $0.evidence.localizedCaseInsensitiveContains(search) }
            if !match { return false }
            switch filter {
            case 1: return mod.unresolved
            case 2: return mod.features.contains(where: \.canConvert) || mod.diagnosis(profile: report.profile) != nil
            case 3: return mod.features.contains { $0.applied != nil }
            case 4: return mod.features.contains { $0.id.hasPrefix("state-layout/") || ["states", "state_hooks", "state_report"].contains($0.id) }
            default: return true
            }
        }.sorted(by: FabricAnalysis.Mod.reportOrder)
        Section {
            Picker("显示范围", selection: $filter) {
                Text("全部").tag(0)
                Text("需关注").tag(1)
                Text("可用 AI").tag(2)
                Text("已应用").tag(3)
                Text("状态").tag(4)
            }.pickerStyle(.segmented).listRowInsets(EdgeInsets()).listRowBackground(Color.clear)
            if filter == 2 && !rows.isEmpty {
                let visible = Set(rows.flatMap { $0.features.filter(\.canConvert).map(\.id) } + rows.compactMap { $0.diagnosis(profile: report.profile)?.id })
                let all = visible.isSubset(of: state.selected)
                Button(all ? "取消选择当前结果" : "选择当前结果 · \(visible.count) 项") {
                    if all { state.selected.subtract(visible) } else { state.selected.formUnion(visible) }
                }.disabled(state.busy)
            }
            if rows.isEmpty {
                VStack(spacing: 8) {
                    Text("当前范围内没有匹配项").foregroundStyle(.secondary)
                    Button("查看全部模组") { filter = 0; search = "" }
                }.frame(maxWidth: .infinity).padding(.vertical)
            }
            ForEach(rows.indices, id: \.self) { index in
                let mod = rows[index]
                NavigationLink {
                    FabricModDetail(state: state, modID: mod.id, action: action)
                } label: {
                    FabricModRow(mod: mod, selected: state.selected, diagnosis: mod.diagnosis(profile: report.profile), advice: state.advice)
                }
            }
        } footer: {
            Text("共 \(rows.count) 个模组 · 点击模组查看依据和单项设置")
        }
    }

    private func actionBar(_ report: FabricAnalysis) -> some View {
        let hasSelection = !state.selected.isEmpty
        let resume = !hasSelection && !state.pending.isEmpty
        let retry = !report.retries.isEmpty && report.jobs.isEmpty
        let initial = retry ? report.retries : (report.jobs.isEmpty ? report.diagnoses : report.jobs)
        let count = hasSelection ? state.selected.count : (resume ? state.pending.count : initial.count)
        return HStack(spacing: 14) {
            Menu {
                if !report.jobs.isEmpty {
                    Button("选择未应用的转换项") { state.selected = Set(report.jobs.map(\.id)) }
                }
                if !report.diagnoses.isEmpty {
                    Button("选择进服诊断") { state.selected = Set(report.diagnoses.map(\.id)) }
                }
                if !report.retries.isEmpty {
                    Button("重新转换已应用项") { state.selected = Set(report.retries.map(\.id)) }
                }
                Button("按模组挑选") { search = ""; filter = 2 }
                if !state.pending.isEmpty {
                    Button("只选未完成项") { state.selected = state.pending }
                }
                if !state.failures.isEmpty {
                    Button("只选失败项") { state.selected = Set(state.failures.keys).intersection(report.available.map(\.id)) }
                }
                if hasSelection { Button("清空选择") { state.selected = [] } }
            } label: { Label("选择", systemImage: "checklist") }
            Button {
                if !hasSelection { state.selected = resume ? state.pending : Set(initial.map(\.id)) }
                preview = true
            } label: {
                Label(resume ? "继续处理 · \(count) 项" : (hasSelection ? "预览所选 · \(count) 项" : (retry ? "重新转换 · \(count) 项" : "预览 AI 辅助 · \(count) 项")),
                      systemImage: "wand.and.stars").frame(maxWidth: .infinity, minHeight: 30)
            }
            .buttonStyle(.borderedProminent)
            .accessibilityIdentifier("fabric.semantic.preview")
        }.padding(.horizontal).padding(.vertical, 10).background(.regularMaterial)
    }
}

private struct FabricModRow: View {
    let mod: FabricAnalysis.Mod
    let selected: Set<String>
    let diagnosis: FabricAnalysis.Job?
    let advice: [String: FabricAnalysis.Choice]

    var body: some View {
        let n = mod.features.filter { $0.canConvert && selected.contains($0.id) }.count + (diagnosis.map { selected.contains($0.id) ? 1 : 0 } ?? 0)
        let available = mod.features.filter(\.canConvert).count + (diagnosis == nil ? 0 : 1)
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
            if available > 0 || n > 0 {
                Text(n > 0 ? "已选 \(n)" : (diagnosis.flatMap { advice[$0.id] } == nil ? "AI \(available)" : "查看建议"))
                    .font(.caption.weight(.semibold)).foregroundColor(.accentColor)
                    .padding(.horizontal, 8).padding(.vertical, 4)
                    .background(Color.accentColor.opacity(0.09), in: Capsule())
            }
        }.padding(.vertical, 5)
    }
}

private struct FabricModDetail: View {
    @ObservedObject var state: FabricReviewState
    let modID: String
    let action: (String) -> Void
    private typealias Feature = FabricAnalysis.Feature
    var body: some View {
        List {
            if let mod = state.report?.mods.first(where: { $0.id == modID }) {
                if !mod.version.isEmpty { Text(verbatim: "版本 " + mod.version).foregroundStyle(.secondary) }
                if let job = mod.diagnosis(profile: state.profile) {
                    Section("AI 进服诊断") {
                        if let suggestion = state.advice[job.id] {
                            Text(suggestion.guidance ?? "模型没有给出可用建议。").font(.callout).textSelection(.enabled)
                        }
                        let suggestedAction = state.advice[job.id].flatMap {
                            $0.role.flatMap { FabricAnalysis.JoinAction(rawValue: $0) }
                        }
                        steps(mod, suggestion: suggestedAction)
                        Toggle("选中诊断，返回报告预览", isOn: selection(job.id)).disabled(state.busy)
                        if let failure = state.failures[job.id] { Text(failure).foregroundColor(.orange) }
                    }
                }
                group("可能影响进服", mod.features.filter(\.affects_join))
                group("兼容性说明", mod.features.filter { !$0.affects_join && $0.unresolved })
                if !mod.offers.isEmpty {
                    let ids = Set(mod.offers.map(\.id))
                    let all = ids.isSubset(of: state.selected)
                    Section {
                        Button(all ? "取消本模组的选择" : "选中本模组全部 \(ids.count) 项") {
                            if all { state.selected.subtract(ids) } else { state.selected.formUnion(ids) }
                        }.disabled(state.busy)
                        ForEach(mod.offers, id: \.id) { item in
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
            if dependency.id != mod.id, state.report?.mods.contains(where: { $0.id == dependency.id }) == true {
                NavigationLink("查看 \(dependency.id) 的版本和风险") {
                    FabricModDetail(state: state, modID: dependency.id, action: action)
                }
            }
        }
        if risks.contains(where: { ["dependencies", "metadata", "package"].contains($0.id) }) || suggestion == .reimport {
            Button { action("jar") } label: {
                Label(dependency.map { "导入兼容的 \($0.id) JAR" } ?? "导入原始 JAR", systemImage: "square.and.arrow.down")
            }.disabled(state.busy)
        }
        let localLayouts = mod.offers.filter { $0.id.hasPrefix("state-layout/") }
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
                            if feature.canConvert {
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
                    Text("\(batch.ids.count) 项功能 · 合并为 \(batch.groups.count) 次推理")
                    if batch.groups.contains(where: { $0.jobs.contains { $0.id.hasPrefix("state-layout/") } }) {
                        Text("状态任务会分析注入方法、调用链、属性和配置条件。每项校验失败最多自动修正 2 次，在线服务可能另计费用。网络错误不会自动重试。")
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
                    DisclosureGroup("共同提示词") { snippet(FabricModel.prompt) }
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
