// Run with the launcher's NCLRSemanticCore.swift. No provider or Keychain I/O.
// An optional report path also exercises the Rust-to-Swift ABI on real data.
import Foundation

private final class FixtureProtocol: URLProtocol, @unchecked Sendable {
    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }

    override func startLoading() {
        let url = request.url!
        precondition(url.host == "fixture.invalid")
        let listing = url.path.hasSuffix("/models")
        precondition(request.httpMethod == (listing ? "GET" : "POST"))
        if listing { precondition(request.httpBody == nil && request.httpBodyStream == nil) }
        precondition(request.value(forHTTPHeaderField: "Authorization") == "Bearer demo-test")
        precondition(request.value(forHTTPHeaderField: "Cookie") == nil)
        let status = ["/denied/models": 401, "/unknown/models": 404, "/redirect/models": 307][url.path] ?? 200
        let response = HTTPURLResponse(url: url, statusCode: status, httpVersion: nil,
                                       headerFields: ["Content-Type": "application/json"])!
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        if url.path.contains("/wait/") { return }
        let data: Data
        if listing {
            switch url.path {
            case "/v1/models", "/custom/api/v2/models":
                data = Data(#"{"data":[{"id":"z"},{"id":"a/b"},{"id":"z"},{"id":""},{"id":"bad id"},{}]}"#.utf8)
            case "/empty/models": data = Data(#"{"data":[]}"#.utf8)
            case "/excess/models": data = Data(repeating: 32, count: 2 * 1024 * 1024 + 1)
            case "/bad/models", "/denied/models", "/unknown/models", "/redirect/models": data = Data("{}".utf8)
            default: fatalError("unexpected model list path")
            }
        } else if url.path.contains("/broken-layout/") || url.path.contains("/fixed-layout/") {
            let answer = url.path.contains("/broken-layout/") ? "not JSON" :
                #"{"kind":"state_layout","block":"demo:machine","properties":{"facing":["west","north","south"],"powered":[]},"basis":["field:demo/MachineBlock.FACING"]}"#
            data = try! JSONSerialization.data(withJSONObject: [
                "choices": [["finish_reason": "stop", "message": ["content": answer]]]
            ])
        } else {
            data = url.path.contains("/excess/") ? Data(repeating: 32, count: FabricModel.responseByteLimit + 1) : Checks.answer
        }
        client?.urlProtocol(self, didLoad: data)
        client?.urlProtocolDidFinishLoading(self)
    }
    override func stopLoading() {}
}

@main
struct Checks {
    static let output = #"{"kind":"list","primary":1,"secondary":-1,"alphabetical":false}"#
    static let input = #"{"kind":"list","choices":{"C00":{"kind":"list","primary":1,"secondary":-1,"alphabetical":false}}}"#
    static let selection = #"{"choice":"C00"}"#
    static let answer = try! JSONSerialization.data(withJSONObject: [
        "choices": [["finish_reason": "stop", "message": ["content": selection]]]
    ])
    private static func expectError<T>(_ f: () throws -> T) {
        do { _ = try f(); fatalError("expected rejection") } catch {}
    }
    private static func simulate(_ path: String) async throws -> String {
        let url = try FabricModel.endpoint("https://fixture.invalid/" + path)
        let model = FabricModel.remote(url: url, model: "test-1", token: "demo-test")
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [FixtureProtocol.self]
        return try await model.convert(input, configuration: config)
    }

    private static func catalog(_ path: String) async throws -> [String] {
        let endpoint = try FabricModel.endpoint("https://fixture.invalid/" + path)
        let configuration = URLSessionConfiguration.ephemeral
        configuration.protocolClasses = [FixtureProtocol.self]
        return try await FabricModel.listModels(at: endpoint, token: "demo-test", configuration: configuration)
    }

    private static func checkSettings(_ defaults: UserDefaults) throws {
        let old = "https://fixture.invalid/custom/api/v2/chat/completions"
        defaults.set(old, forKey: "fabric.model.endpoint")
        defaults.set("old", forKey: "fabric.model.name")
        var draft = FabricModelSettings(defaults: defaults)
        precondition(draft.endpoint == old && draft.model == "old")
        precondition(!draft.remote && draft.structured)
        draft.remote = true
        draft.structured = false
        draft.endpoint = "  https://fixture.invalid/v1/ "
        draft.model = "  a/b  "
        try draft.save(defaults: defaults)
        let saved = FabricModelSettings(defaults: defaults)
        guard case let .remote(url, name, key, structured) = try saved.resolve(temporaryKey: "demo-test")
        else { fatalError("lost online mode") }
        precondition(url.absoluteString == "https://fixture.invalid/v1/chat/completions")
        precondition(name == "a/b" && key == "demo-test" && !structured)
        precondition(!defaults.dictionaryRepresentation().values.contains { ($0 as? String) == "demo-test" })
        draft.model = "bad name"
        expectError { try draft.save(defaults: defaults) }
        draft.model = "ok"
        draft.endpoint = "http://fixture.invalid"
        expectError { try draft.save(defaults: defaults) }
        precondition(FabricModelSettings(defaults: defaults) == saved)
        draft.remote = false
        try draft.save(defaults: defaults)
        var device = FabricModelSettings(defaults: defaults)
        guard case .device = try device.resolve(temporaryKey: "") else { fatalError("lost device mode") }
        device.remote = true
        precondition(device == saved)
    }

    @MainActor
    static func main() async throws {
        let target = "https://example.org/v1/chat/completions"
        for item in ["https://EXAMPLE.org", "https://example.org/v1/", target, target + "/"] {
            let url = try FabricModel.endpoint(item)
            precondition(url.absoluteString == target)
        }
        for invalid in ["file:///foo", "http://example.org", "https://x:a@example.org", "https://a#b",
                        "https://a?x=b", "https://a/a/../b", "https://a:88888", "https://a/%2e%2e",
                        "https://a\\example.org", "https://a \nb", "https://"] {
            expectError { try FabricModel.endpoint(invalid) }
        }
        for invalid in ["", "a\r\nb", "a b", String(repeating: "x", count: 4097)] {
            expectError { try FabricModel.validateModel(invalid) }
            expectError { try FabricModel.validateToken(invalid) }
        }
        expectError { try FabricModel.body(model: "x", input: String(repeating: "x", count: FabricModel.inputLimit + 1)) }
        let body = try FabricModel.body(model: "test-1", input: input)
        let payload = try JSONSerialization.jsonObject(with: body) as! [String: Any]
        precondition(Set(payload.keys) == ["model", "messages", "stream", "response_format"])
        let messages = payload["messages"] as! [[String: String]]
        precondition(messages == [["role":"system","content":FabricModel.prompt], ["role":"user","content":input]])
        let format = payload["response_format"] as! [String: Any]
        let schema = format["json_schema"] as! [String: Any]
        precondition(schema["strict"] as? Bool == true)
        let old = try FabricModel.body(model: "test-1", input: input, structured: false)
        let legacy = try JSONSerialization.jsonObject(with: old) as! [String: Any]
        precondition(legacy["response_format"] == nil)
        for payload in [payload,legacy] {
            for key in ["reasoning_effort","max_tokens","max_completion_tokens","max_output_tokens"] {
                precondition(payload[key] == nil)
            }
        }
        for kind in ["appearance","motion"] {
            let request = #"{"kind":"\#(kind)","choices":{"C00":{"kind":"\#(kind)","index":0}}}"#
            let answer = try FabricProposal(request).resolve(selection)
            let choice = try JSONDecoder().decode(FabricAnalysis.Choice.self, from: Data(answer.utf8))
            precondition(choice.kind == kind && choice.index == 0)
        }
        let stateInput = #"{"kind":"state_layout","block":"demo:machine","properties":{"facing":["north","south","west"],"powered":["true","false"]},"evidence_refs":["class:demo/MachineBlock","field:demo/MachineBlock.FACING"]}"#
        let stateProposal = try FabricProposal(stateInput)
        let stateSchema = try JSONSerialization.jsonObject(with: stateProposal.schemaBytes) as! [String: Any]
        let stateRoot = stateSchema["properties"] as! [String: Any]
        precondition((stateSchema["required"] as! [String]).contains("basis"))
        precondition(stateRoot["basis"] != nil)
        let stateAnswer = #"{"kind":"state_layout","block":"demo:machine","properties":{"facing":["west","north","south"],"powered":["true","false"]},"basis":["field:demo/MachineBlock.FACING"]}"#
        let stateResult = try stateProposal.resolve(stateAnswer)
        let stateChoice = try JSONDecoder().decode(FabricAnalysis.Choice.self, from: Data(stateResult.utf8))
        precondition(stateChoice.kind == "state_layout" && stateChoice.basis == ["field:demo/MachineBlock.FACING"])
        let optionalInput = stateInput.replacingOccurrences(of: #""kind":"state_layout""#, with: #""kind":"state_layout","optional_properties":["powered"]"#)
        let optionalProposal = try FabricProposal(optionalInput)
        let off = stateAnswer.replacingOccurrences(of: #"["true","false"]"#, with: "[]")
        let disabledLayout = try optionalProposal.resolve(off)
        let disabledChoice = try JSONDecoder().decode(FabricAnalysis.Choice.self, from: Data(disabledLayout.utf8))
        precondition(disabledChoice.summary.contains("3 种状态") && disabledChoice.summary.contains("条件未启用"))
        expectError { try stateProposal.resolve(off) }
        expectError { try optionalProposal.resolve(stateAnswer.replacingOccurrences(of: #"["true","false"]"#, with: #"["true"]"#)) }
        for raw in [
            #"{"kind":"state_layout","block":"demo:machine","properties":{"facing":["west","north","south"],"powered":["true","false"]}}"#,
            #"{"kind":"state_layout","block":"demo:machine","properties":{"facing":["west","north","south"],"powered":["true","false"]},"basis":["field:other/Block.FACING"]}"#,
            #"{"kind":"state_layout","block":"demo:machine","properties":{"facing":["west","north"],"powered":["true","false"]},"basis":["class:demo/MachineBlock"]}"#
        ] { expectError { try stateProposal.resolve(raw) } }
        let reasoning = String(repeating: "x", count: 150000)
        for text in [selection,"<think>" + reasoning + "</think>" + selection] {
            let answer = try JSONSerialization.data(withJSONObject:["choices":[["message":["reasoning_content":reasoning,"content":text]]]])
            let final = try FabricModel.content(answer,status:200)
            precondition(final == selection)
        }
        let proposal = try FabricProposal(input)
        precondition(proposal.keys == ["C00", "skip"])
        let canonicalCandidate = try proposal.resolve(selection)
        let directCandidate = try proposal.resolve(output)
        precondition(directCandidate == canonicalCandidate)
        let fencedCandidate = try proposal.resolve("```json\n" + output + "\n```")
        precondition(fencedCandidate == canonicalCandidate)
        for raw in ["{}", #"{"choice":"C01"}"#, #"{"choice":"skip"}"#,
                    #"{"choice":"C00","channel":"inject"}"#, #"{"choice":"C00","choice":"C00"}"#,
                    #"{"choice":" C00"}"#, "plain", selection + "x", selection + selection] {
            expectError { try proposal.resolve(raw) }
        }
        let valid = try proposal.resolve(" \n" + selection + " \t")
        for status in [301, 307, 400, 401, 403, 429, 503] {
            expectError { try FabricModel.content(answer, status: status) }
        }
        for raw in ["{}", #"{"choices":[]}"#,
                    #"{"choices":[{"finish_reason":"length","message":{"content":"{}"}}]}"#,
                    #"{"choices":[{"message":{"content":"text"}}]}"#] {
            expectError { try FabricModel.content(Data(raw.utf8), status: 200) }
        }
        for path in ["", "v1/", "custom/api/v2/chat/completions/"] {
            let names = try await catalog(path)
            precondition(names == ["a/b", "z"])
        }
        for path in ["empty", "bad", "denied", "unknown", "redirect", "excess"] {
            do { _ = try await catalog(path); fatalError("accepted invalid model list") }
            catch { precondition(error is FabricIssue) }
        }
        let listing = Task { try await catalog("wait") }
        try await Task.sleep(nanoseconds: 100_000_000)
        listing.cancel()
        do { _ = try await listing.value; fatalError("expected list cancellation") } catch {}
        let response = try await simulate("demo")
        let result = try JSONDecoder().decode(FabricAnalysis.Choice.self, from: Data(response.utf8))
        precondition(response == valid && result.primary == 1 && result.secondary == -1)
        do { _ = try await simulate("excess"); fatalError("oversized response") }
        catch { precondition(error is FabricIssue) }
        let slow = Task { try await simulate("wait") }
        try await Task.sleep(nanoseconds: 100_000_000)
        slow.cancel()
        do { _ = try await slow.value; fatalError("expected cancellation") } catch {}
        var report = try JSONDecoder().decode(FabricAnalysis.self, from: Data(#"""
        {"generation":"abc","profile":"1.21.1","analyzer":"example","mods":[
          {"id":"example","version":"1","sha256":"abc","features":[
            {"id":"example:left#list","name":"left","status":"AMBIGUOUS","evidence":"test","affects_join":false,"input":"typed"},
            {"id":"example:right#list","name":"right","status":"AMBIGUOUS","evidence":"test","affects_join":false,"input":"typed"},
            {"id":"protocol","name":"wire","status":"MISSING","evidence":"missing","affects_join":true}]}]}
        """#.utf8))
        // Reopening a report with no new offers must still allow both diagnosis
        // and an explicit retry. Neither selection may clear the old choice.
        let previous = try JSONDecoder().decode(FabricAnalysis.self, from: Data(#"""
        {"generation":"same","profile":"1.21.1","analyzer":"example","mods":[
          {"id":"demo","version":"1","sha256":"abc","features":[
            {"id":"demo:mob#motion","name":"motion","status":"AMBIGUOUS","evidence":"ok","affects_join":false,"input":"prior","applied":{"kind":"motion","index":2}},
            {"id":"states","name":"states","status":"AMBIGUOUS","evidence":"/private/secret.tsv","affects_join":true,"report_status":"required"}]},
          {"id":"lib","version":"1","sha256":"def","features":[
            {"id":"dependencies","name":"dependency","status":"MISSING","evidence":"/private/secret.jar","affects_join":true,"dependency":{"id":"example_api","required":[">=2.0"],"installed":["1.5"],"incompatible":false}}]}]}
        """#.utf8))
        precondition(previous.jobs.isEmpty && previous.retries.count == 1 && previous.diagnoses.count == 2)
        for status in ["conflict", "unverified", "verified"] {
            let sample = """
            {"generation":"x","profile":"1.21.1","analyzer":"example","mods":[
              {"id":"report","version":"/private/secret","sha256":"","features":[
                {"id":"state_report","status":"CONFLICT","name":"report","evidence":"/private/path",
                 "affects_join":true,"report_status":"\(status)"}]}]}
            """
            let item = try JSONDecoder().decode(FabricAnalysis.self, from: Data(sample.utf8))
            let prompt = item.diagnoses[0].input
            precondition(!prompt.contains("/private") && prompt.contains(status))
            precondition(prompt.contains("verify_base_game_resources") == (status == "unverified"))
            precondition(!prompt.contains("import_matching_java_state_report"))
        }
        let localReviewJSON = """
        {"generation":"x","profile":"1.21.1","analyzer":"test","mods":[
          {"id":"demo","version":"1","sha256":"abc","features":[
            {"id":"state_hooks","name":"hooks","status":"AMBIGUOUS","evidence":"local","affects_join":true,"report_status":"local_review"}]}]}
        """
        let localReview = try JSONDecoder().decode(FabricAnalysis.self, from: Data(localReviewJSON.utf8))
        precondition(localReview.diagnoses[0].input.contains("check_state_changing_mixins_and_configuration"))
        precondition(!localReview.diagnoses[0].input.contains("import_matching_java_state_report"))
        let hookDiagnosis = try JSONDecoder().decode(FabricAnalysis.self, from: Data(#"""
        {"generation":"x","profile":"1.21.1","analyzer":"test","mods":[
          {"id":"demo","version":"1","sha256":"abc","features":[
            {"id":"state_hooks","name":"hooks","status":"AMBIGUOUS","evidence":"local","affects_join":true},
            {"id":"state-layout/demo:machine","name":"layout","status":"AMBIGUOUS","evidence":"local","affects_join":false,"input":"{\"kind\":\"state_layout\"}"}]}]}
        """#.utf8))
        let hookPrompt = hookDiagnosis.diagnoses[0].input
        precondition(hookPrompt.contains("demo:machine"))
        precondition(hookPrompt.contains("apply_local_state_layouts"))
        precondition(hookDiagnosis.available.count == 2)
        func layoutReport(_ input: String) throws -> FabricAnalysis {
            let jobs = (0..<6).map { i in
                ["id": "state-layout/demo:machine" + (i == 0 ? "" : String(i)), "name": "layout", "status": "AMBIGUOUS", "evidence": "local", "affects_join": false, "input": input] as [String: Any]
            }
            let risk: [String: Any] = ["id":"state_hooks", "name":"hooks", "status":"RUNTIME", "evidence":"example", "affects_join":true]
            let row: [String: Any] = ["id":"demo", "version":"1","sha256":"abc", "features":[risk]+jobs]
            let bytes = try JSONSerialization.data(withJSONObject: ["generation":"x","profile":"1.21.1","analyzer":"test","mods":[row]])
            return try JSONDecoder().decode(FabricAnalysis.self, from: bytes)
        }
        let large = try layoutReport(stateInput.replacingOccurrences(of: #""kind":"state_layout""#, with: #""kind":"state_layout","class_evidence":{"trace":""# + String(repeating: "x", count: 24000) + #""}"#))
        precondition(large.diagnoses.count == 1 && large.diagnoses[0].input.contains("omitted_details"))
        let layoutBatch = FabricBatch(report: try layoutReport(optionalInput), selection: ["state-layout/demo:machine"])
        var attempts = 0
        var saves = 0
        var completed = 0
        try await layoutBatch.run(preflight: {}, convert: { text, _ in
            attempts += 1
            precondition(text.contains("validation_feedback") == (attempts > 1))
            if attempts == 1 { throw FabricRejection(message: "invalid model output") }
            if attempts == 3 { precondition(text.contains("field_order_mismatch")) }
            return off
        }, apply: { _, _ in
            saves += 1
            if saves == 1 { throw FabricRejection(message: "incorrect order", feedback: "field_order_mismatch") }
        }, advance: { _, choice, failure in
            precondition(choice?.kind == "state_layout" && failure == nil)
            completed += 1
        })
        precondition(attempts == 3 && saves == 2 && completed == 1)
        attempts = 0
        try await layoutBatch.run(preflight: {}, convert: { _, _ in
            attempts += 1
            throw URLError(.timedOut)
        }, apply: { _, _ in fatalError() }, advance: { _, _, failure in precondition(failure?.category == "transport_failure") })
        precondition(attempts == 1)
        attempts = 0
        try await layoutBatch.run(preflight: {}, convert: { _, _ in
            attempts += 1
            throw FabricRejection(message: "invalid layout")
        }, apply: { _, _ in fatalError() }, advance: { _, _, failure in precondition(failure != nil) })
        precondition(attempts == 3)
        // A malformed model answer should produce exactly one correction and
        // a complete request/response audit for both HTTP transactions.
        let layoutHome = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: layoutHome) }
        let layoutAudit = try FabricLLMAuditLog(home: layoutHome.path, profile: "1.21.1", generation: "x", model: "demo")
        let fixture = URLSessionConfiguration.ephemeral
        fixture.protocolClasses = [FixtureProtocol.self]
        var requests = 0
        var verified = false
        try await layoutBatch.run(preflight: {}, convert: { input, ids in
            requests += 1
            let corrected = input.contains("invalid_json")
            let base = corrected ? "https://fixture.invalid/fixed-layout" : "https://fixture.invalid/broken-layout"
            let model = FabricModel.remote(url: try FabricModel.endpoint(base), model: "demo", token: "demo-test")
            return try await model.convert(input, audit: layoutAudit, jobIDs: ids, configuration: fixture)
        }, apply: { id, _ in
            verified = true
            layoutAudit.recordNativeVerification(jobID: id, success: true)
        }, advance: { _, choice, failure in
            precondition(choice?.kind == "state_layout" && failure == nil)
        })
        layoutAudit.finish(accepted: 1, total: 1, cancelled: false)
        let logs = layoutHome.appendingPathComponent("mods-java/1.21.1/semantic/llm-logs")
        let session = try FileManager.default.contentsOfDirectory(at: logs, includingPropertiesForKeys: nil).first!
        let names = try FileManager.default.contentsOfDirectory(atPath: session.path)
        precondition(verified && requests == 2)
        precondition(names.filter { $0.hasSuffix("-request.json") }.count == 2)
        precondition(names.filter { $0.hasSuffix("-response.raw") }.count == 2)
        let retry = FabricBatch(report: previous, selection: Set(previous.retries.map(\.id)))
        precondition(retry.groups.count == 1 && retry.diagnosisCount == 0)
        try await retry.run(preflight: {}, convert: { _, _ in throw FabricIssue("offline") },
                            apply: { _,_ in fatalError() }, advance: { _, choice, failure in
            precondition(choice == nil && failure != nil)
        })
        precondition(previous.mods[0].features[0].applied?.index == 2)
        let diagnostics = FabricBatch(report: previous, selection: Set(previous.diagnoses.map(\.id)))
        let riskInput = previous.diagnoses.map(\.input).joined()
        precondition(riskInput.contains("example_api") && riskInput.contains(">=2.0") && riskInput.contains("1.5"))
        precondition(riskInput.contains("report_status") && riskInput.contains("required"))
        precondition(!riskInput.contains("secret") && !riskInput.contains("/private"))
        precondition(previous.mods[1].features[0].dependency?.detail.contains("example_api") == true)
        try await diagnostics.run(preflight: {}, convert: { _,_ in
            #"{"kind":"join_advice","role":"check_client_and_server_mod_versions","path":"unexpected"}"#
        }, apply: { _,_ in fatalError() }, advance: { _, choice, failure in
            precondition(choice == nil && failure?.stage == "native_verification")
        })
        var recommendations = 0
        try await diagnostics.run(preflight: {}, convert: { input, _ in
            let proposal = try FabricProposal(input)
            guard let properties = proposal.schema["properties"] as? [String: Any],
                  let roleSchema = properties["role"] as? [String: Any],
                  let roles = roleSchema["enum"] as? [String], let role = roles.first else {
                throw FabricIssue("diagnosis schema missing roles")
            }
            let response = try JSONSerialization.data(withJSONObject: [
                "kind": "join_advice", "role": role,
                "analysis": "根据本机证据先核对兼容性。",
                "steps": ["核对服务端模组版本和依赖。"]
            ], options: [.sortedKeys])
            return try proposal.resolve(String(decoding: response, as: UTF8.self))
        }, apply: { _,_ in fatalError("diagnosis entered native apply") }, advance: { job, choice, failure in
            precondition(job.diagnosis && choice?.kind == "join_advice" && failure == nil)
            recommendations += 1
        })
        precondition(recommendations == 2 && previous.mods.allSatisfy(\.joinRisk))
        try await diagnostics.run(preflight: {}, convert: { _,_ in
            #"{"kind":"join_advice","role":"reimport_original_jar"}"#
        }, apply: { _,_ in fatalError() }, advance: { _, choice, failure in
            precondition(choice == nil && failure != nil)
        })
        let suite = "nclr.tests." + UUID().uuidString
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        try checkSettings(defaults)
        FabricCheckpoint.save(previous, retry.ids.union(diagnostics.ids), defaults: defaults)
        precondition(FabricCheckpoint.load(previous, defaults: defaults) == retry.ids.union(diagnostics.ids))
        let selected = Set(report.jobs.map(\.id))
        let batch = FabricBatch(report: report, selection: selected.union(["protocol"]))
        precondition(batch.ids == selected && batch.groups.count == 1)
        FabricCheckpoint.save(report, selected, defaults: defaults)
        precondition(FabricCheckpoint.load(report, defaults: defaults) == selected)
        var calls = 0, checks = 0, applied = 0, failed = 0
        try await batch.run(preflight: { checks += 1 }, convert: { input, _ in
            precondition(input == "typed")
            calls += 1
            return output
        }, apply: { id, text in
            precondition(text == output)
            if id.contains("right") { throw FabricRejection(message: "not offered") }
        }, advance: { job, choice, reason in
            if let choice {
                report.record(id: job.id, choice: choice)
                applied += 1
            } else { precondition(reason != nil); failed += 1 }
        })
        precondition(calls == 1 && checks == 1 && applied == 1 && failed == 1)
        precondition(report.diagnoses.count == 1)
        precondition(report.diagnoses[0].input.contains("analyze_local_runtime_compatibility"))
        let summary = report.textReport(importFailures: 2)
        precondition(summary.contains("本次导入失败 2 个文件"))
        precondition(summary.contains("可能影响进服 1 个包"))
        precondition(summary.contains("可选 AI 辅助 3 项（含进服诊断 1 项）· 已应用 1 项"))
        precondition(summary.contains("wire · 缺少信息") && summary.contains("标题列 1"))
        precondition(!summary.contains("typed") && !summary.contains("not offered"))
        precondition(FabricCheckpoint.load(report, defaults: defaults) == ["example:right#list"])
        do {
            try await batch.run(preflight: { throw FabricIssue("changed") },
                                convert: { _, _ in fatalError("changed profile") },
                                apply: { _,_ in fatalError() }, advance: { _,_,_ in fatalError() })
            fatalError()
        } catch {}
        var skipped = 0
        try await batch.run(preflight: {}, convert: { _, _ in try proposal.resolve(#"{"choice":"skip"}"#) },
                            apply: { _,_ in fatalError() }, advance: { _,c,e in
            precondition(c == nil && e != nil)
            skipped += 1
        })
        precondition(skipped == 2)
        FabricCheckpoint.save(report, [], defaults: defaults)
        precondition(FabricCheckpoint.load(report, defaults: defaults).isEmpty)
        let auditHome = FileManager.default.temporaryDirectory
            .appendingPathComponent("nclr-audit-" + UUID().uuidString, isDirectory: true)
        let audit = try FabricLLMAuditLog(home: auditHome.path, profile: "1.21.1",
                                          generation: "generation-test", model: "test-1")
        let auditRequest = audit.recordRequest(provider: "remote", endpoint: "https://fixture.invalid/v1/chat/completions",
                                               model: "test-1", jobIDs: ["example:left#list"],
                                               body: Data(#"{"token":"hidden-token","nested":{"api_key":"hidden-key","authorization":"hidden-auth","password":"hidden-password","secret_value":"hidden-secret"},"array":[{"token":"hidden-array-token"}],"input":"typed"}"#.utf8))
        audit.recordResponse(requestID: auditRequest, status: 200, body: Data(#"{"choice":"C00"}"#.utf8))
        audit.recordResult(requestID: auditRequest, jobIDs: ["example:left#list"], result: #"{"choice":"C00"}"#)
        audit.recordNativeVerification(jobID: "example:left#list", success: false, message: "not offered")
        audit.recordFailure(stage: "native_verification", category: "native_verification", requestID: auditRequest, jobIDs: ["example:left#list"], message: "not offered")
        audit.finish(accepted: 0, total: 1, cancelled: false)
        let auditRoot = auditHome.appendingPathComponent("mods-java/1.21.1/semantic/llm-logs")
        let runs = try FileManager.default.contentsOfDirectory(at: auditRoot, includingPropertiesForKeys: nil)
        precondition(runs.count == 1)
        let eventText = try String(contentsOf: runs[0].appendingPathComponent("events.jsonl"), encoding: .utf8)
        for event in ["run_started", "request", "response", "conversion_result", "native_verification", "failure", "run_finished"] {
            precondition(eventText.contains("\"event\":\"") && eventText.contains(event))
        }
        precondition(!eventText.contains("demo-test"))
        let auditFiles = try FileManager.default.contentsOfDirectory(at: runs[0], includingPropertiesForKeys: nil)
        precondition(auditFiles.contains { $0.lastPathComponent.contains("request") })
        precondition(auditFiles.contains { $0.lastPathComponent.contains("response") })
        let requestFile = auditFiles.first { $0.lastPathComponent.contains("request") }!
        let requestText = try String(contentsOf: requestFile, encoding: .utf8)
        for secret in ["hidden-token", "hidden-key", "hidden-auth", "hidden-password", "hidden-secret", "hidden-array-token"] {
            precondition(!requestText.contains(secret))
        }
        precondition(requestText.contains("[REDACTED]"))
        let failedEvents = eventText.split(separator: "\n").filter { $0.contains("\"event\":\"failure\"") }
        precondition(failedEvents.contains { $0.contains("native_verification") && $0.contains("example:left#list") })
        let blockedHome = FileManager.default.temporaryDirectory.appendingPathComponent("nclr-audit-file-" + UUID().uuidString)
        try Data().write(to: blockedHome, options: .atomic)
        expectError { try FabricLLMAuditLog(home: blockedHome.path, profile: "1.21.1", generation: "x", model: "x") }
        let interruptedHome = FileManager.default.temporaryDirectory.appendingPathComponent("nclr-audit-interrupted-" + UUID().uuidString, isDirectory: true)
        let interruptedAudit = try FabricLLMAuditLog(home: interruptedHome.path, profile: "1.21.1", generation: "x", model: "test")
        let interruptedConfiguration = URLSessionConfiguration.ephemeral
        interruptedConfiguration.protocolClasses = [FixtureProtocol.self]
        let interruptedTask = Task {
            try await FabricModel.remote(url: try FabricModel.endpoint("https://fixture.invalid/wait"), model: "test-1", token: "demo-test").convert(input, audit: interruptedAudit, jobIDs: ["example:left#list"], configuration: interruptedConfiguration)
        }
        try await Task.sleep(nanoseconds: 100_000_000)
        interruptedTask.cancel()
        do { _ = try await interruptedTask.value; fatalError("expected interrupted model request") } catch {}
        interruptedAudit.finish(accepted: 0, total: 1, cancelled: true)
        let interruptedRoot = interruptedHome.appendingPathComponent("mods-java/1.21.1/semantic/llm-logs")
        let interruptedRun = try FileManager.default.contentsOfDirectory(at: interruptedRoot, includingPropertiesForKeys: nil).first!
        let interruptedEvents = try String(contentsOf: interruptedRun.appendingPathComponent("events.jsonl"), encoding: .utf8)
        precondition(interruptedEvents.contains("\"event\":\"response\"") && interruptedEvents.contains("\"truncated\":true"))
        if let file = CommandLine.arguments.dropFirst().first {
            let data = try Data(contentsOf: URL(fileURLWithPath: file))
            let real = try JSONDecoder().decode(FabricAnalysis.self, from: data)
            let exported = real.textReport(importFailures: 0)
            precondition(real.mods.allSatisfy { exported.contains("[\($0.id)]") })
            precondition(real.jobs.allSatisfy { !exported.contains($0.input) })
            let all = FabricBatch(report: real, selection: Set(real.jobs.map(\.id)))
            precondition(real.jobs.count == all.ids.count)
            for group in all.groups {
                let input = try JSONSerialization.jsonObject(with: Data(group.input.utf8)) as! [String: Any]
                let proposal = try FabricProposal(group.input)
                if proposal.isStateLayout {
                    let refs = input["evidence_refs"] as! [String]
                    let answer = try JSONSerialization.data(withJSONObject: ["kind":"state_layout", "block":input["block"]!, "properties":input["properties"]!, "basis":[refs.first!]])
                    _ = try proposal.resolve(String(decoding: answer, as: UTF8.self))
                    continue
                }
                precondition(input["choices"] != nil && input["kind"] != nil)
                for key in proposal.keys.dropLast() {
                    let approved = try proposal.resolve("{\"choice\":\"\(key)\"}")
                    _ = try JSONDecoder().decode(FabricAnalysis.Choice.self, from: Data(approved.utf8))
                }
            }
            for job in real.diagnoses {
                _ = try FabricProposal(job.input)
                if job.input.contains("extra_local_models_outside_report") {
                    precondition(job.input.contains("verify_server_block_set"))
                    precondition(!job.input.contains("import_matching_java_state_report"))
                }
                precondition(!exported.contains(job.input))
            }
            print("Join diagnoses: \(real.diagnoses.count)")
            print("ABI \(real.mods.count) mods, \(real.jobs.count) offers, \(all.groups.count) requests")
        }
        print("Model settings, catalog, transport, cancellation, consent boundary, checkpoint and partial acceptance passed")
        print("On-device availability:", FabricModel.localStatus ?? "available")
    }
}
