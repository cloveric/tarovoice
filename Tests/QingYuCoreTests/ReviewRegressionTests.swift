import XCTest
@testable import QingYuCore

final class ReviewRegressionTests: XCTestCase {
    private var dir: URL!

    override func setUpWithError() throws {
        dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws {
        try FileManager.default.removeItem(at: dir)
    }

    func testAssociationCompletesOnlyRemainingWordsAndPreservesWhitespace() throws {
        let rules = [AssociationRule(trigger: "明天", suggestion: "上午方便吗？", weight: 13),
                     AssociationRule(trigger: "明天", suggestion: "下午我把更新版发给你。", weight: 12)]
        let suggestions = ChineseFormatter.predictAssociations(for: "明天下午", rules: rules, entries: [], history: [])
        XCTAssertEqual(suggestions.count, 1)
        XCTAssertEqual(ChineseFormatter.predictAssociations(for: "明天", rules: rules, entries: [], history: []).count, 2)
        let continuation = try XCTUnwrap(suggestions.first)
        XCTAssertEqual(continuation.displayText, "我把更新版发给你。")
        XCTAssertEqual(ChineseFormatter.applyAssociation(continuation, to: "明天下午"), "明天下午我把更新版发给你。")
        let entries = [LexiconEntry(term: "GitHub"), LexiconEntry(term: "清语")]
        for (input, expected) in [("请看 Git  ", "请看 GitHub  "), ("开始清\n", "开始清语\n")] {
            let items = ChineseFormatter.predictAssociations(for: input, rules: [], entries: entries, history: [])
            let first = try XCTUnwrap(items.first)
            XCTAssertEqual(ChineseFormatter.applyAssociation(first, to: input), expected)
        }
    }

    func testManualMergeProtectsOverlapsAndUnicode() {
        let baseline = "用 GitHub 发给我。"
        let undo = "用 Git Hub 发给我。"
        XCTAssertEqual(TextDiff.mergingToggle(baseline: baseline, draft: "🔍用 GitHub 发给你。🌤️", result: undo), "🔍用 Git Hub 发给你。🌤️")
        XCTAssertNil(TextDiff.mergingToggle(baseline: baseline, draft: "用 GitLab 发给我。", result: undo))
        XCTAssertNil(TextDiff.mergingToggle(baseline: "甲乙", draft: "甲丙乙", result: "甲丁乙"))
    }

    func testProtectedRangesAndOrdinalBoundaries() throws {
        let raw = "第一名是李明，第二名是张总。标注“甲，嗯，乙”和 `甲，嗯，乙`。"
        let out = ChineseFormatter.format(rawText: raw, scene: .notes, settings: AppSettings(), entries: [])
        XCTAssertEqual(out.primaryText, raw)
        XCTAssertNil(ChineseFormatter.formatEnumeration("「第一，原文。第二，原文。」"))
        XCTAssertNil(ChineseFormatter.formatEnumeration("先说。第一，第二，完毕。"))
        XCTAssertEqual(ChineseFormatter.formatEnumeration("第一，甲。第二，乙。"), "1. 甲。\n2. 乙。")
        let repeated = "“甲，嗯，乙”。好，嗯，继续。"
        XCTAssertEqual(ChineseFormatter.stripFillers(repeated), "“甲，嗯，乙”。好，继续。")
        let rawCode = "嗯，保留 `a  b`。"
        var toggles = ChineseFormatter.format(rawText: rawCode, scene: .general, settings: AppSettings(), entries: []).edits
        for i in toggles.indices { toggles[i].applied = false }
        XCTAssertEqual(ChineseFormatter.recomputeText(rawText: rawCode, edits: toggles, settings: AppSettings(), scene: .general), rawCode)
    }

    func testAliasesCannotCascadeOrCrossProtectedRanges() {
        let entries = [
            LexiconEntry(term: "甲乙", aliases: ["测试词"]),
            LexiconEntry(term: "丙丁", aliases: ["甲乙"]),
            LexiconEntry(term: "黎明", aliases: ["李明"]),
            LexiconEntry(term: "API", aliases: ["api"])
        ]
        let raw = "测试词和甲乙，请发给李明。api `api` https://api.test/api “api” a@api.test /tmp/api"
        let expected = "甲乙和丙丁，请发给李明。API `api` https://api.test/api “api” a@api.test /tmp/api"
        XCTAssertEqual(ChineseFormatter.applyAliases(to: raw, entries: entries).0, expected)
        let out = ChineseFormatter.format(rawText: raw, scene: .general, settings: AppSettings(), entries: entries)
        XCTAssertEqual(ChineseFormatter.recomputeText(rawText: raw, edits: out.edits, settings: AppSettings(), scene: .general), expected)
    }

    func testIdenticalFillerEditsAreIndependent() throws {
        let raw = "甲，嗯，乙。丙，嗯，丁。"
        var edits = ChineseFormatter.format(rawText: raw, scene: .general, settings: AppSettings(), entries: []).edits
        let first = try XCTUnwrap(edits.firstIndex { $0.kind == .fillerRemoval })
        edits[first].applied = false
        XCTAssertEqual(ChineseFormatter.recomputeText(rawText: raw, edits: edits, settings: AppSettings(), scene: .general), "甲，嗯，乙。丙，丁。")
    }

    func testNumericAndNegationSafety() {
        XCTAssertNotNil(ChineseFormatter.numberOrNegationRisk(from: "不要发，不要删", to: "不要发，删"))
        XCTAssertNotNil(ChineseFormatter.numberOrNegationRisk(from: "一点开会", to: "开会"))
        XCTAssertNotNil(ChineseFormatter.numberOrNegationRisk(from: "-3.14", to: "3.14"))
        var settings = AppSettings()
        settings.autoApplyHighRiskEdits = true
        let out = ChineseFormatter.format(rawText: "不要删", scene: .general, settings: settings, entries: [], externalPolishedText: "删")
        XCTAssertEqual(out.primaryText, "删", "local alias checks do not apply to AI replies")
        let polished = ChineseFormatter.format(rawText: "明天见", scene: .general, settings: settings, entries: [], externalPolishedText: "明天见面")
        XCTAssertEqual(polished.primaryText, "明天见面")
        XCTAssertEqual(polished.primaryText, ChineseFormatter.recomputeText(rawText: "明天见", edits: polished.edits, settings: settings, scene: .general))
    }

    func testSpokenNumbersAreExplicitSuggestionsOnly() {
        let raw = "请核对三点一四版本和百分之一百覆盖率。本地端口八千四百一十二，不要改动。"
        var settings = AppSettings()
        settings.autoApplyHighRiskEdits = true
        let formatted = ChineseFormatter.format(rawText: raw, scene: .coding, settings: settings, entries: [])
        XCTAssertEqual(formatted.primaryText, raw)
        var edits = formatted.edits.filter { $0.kind == .spokenNumber }
        XCTAssertEqual(edits.count, 3)
        XCTAssertTrue(edits.allSatisfy { !$0.applied && $0.risk == .high })
        for i in edits.indices { edits[i].applied = true }
        XCTAssertEqual(ChineseFormatter.recomputeText(rawText: raw, edits: edits, settings: settings, scene: .coding),
                       "请核对 3.14 版本和 100% 覆盖率。本地端口 8412，不要改动。")
        let protected = "下午三点一四分和 `端口八千`，“百分之一百”。"
        XCTAssertFalse(ChineseFormatter.format(rawText: protected, scene: .notes, settings: settings, entries: []).edits.contains { $0.kind == .spokenNumber })
    }

    func testImportCrossConflictsCaseAndDisabledMetadata() {
        let store = LexiconStore(dataDirectory: dir, seedIfEmpty: false)
        store.upsertEntry(LexiconEntry(term: "API", category: .tech, aliases: ["api"], enabled: false))
        let preview = store.previewImport("Foo\nfoo -> Bar\nBAZ -> Foo\nbaz\nA P I -> API\na p i -> api")
        XCTAssertEqual(preview.rows.map(\.status), [.add, .conflict, .merge, .conflict, .merge, .duplicate])
        let result = store.applyImportPreview(preview)
        XCTAssertEqual(result.added, 1)
        XCTAssertEqual(result.merged, 2)
        XCTAssertEqual(result.skipped, 3)
        let loaded = LexiconStore(dataDirectory: dir, seedIfEmpty: false)
        XCTAssertEqual(loaded.entries.first?.category, .tech)
        XCTAssertEqual(loaded.entries.first?.enabled, false)
        XCTAssertEqual(loaded.entries.first?.aliases, ["api", "A P I"])
    }

    func testCSVAndJSONPreview() throws {
        let store = LexiconStore(dataDirectory: dir, seedIfEmpty: false)
        let csv = "\u{FEFF}term,category,aliases,frequency,pinned,note\r\nTool,tech,\"tool x,Tool X,另名\",12,true,\"说明,详细\""
        let preview = store.previewImport(csv)
        XCTAssertEqual(preview.addCount, 1)
        XCTAssertEqual(preview.rows.first?.lineNumber, 2)
        XCTAssertEqual(preview.rows.first?.aliases, ["tool x", "另名"])
        XCTAssertEqual(preview.rows.first?.note, "说明,详细")
        store.applyImportPreview(preview)
        let json = try store.exportJSONData()
        let other = LexiconStore(dataDirectory: dir.appendingPathComponent("second"), seedIfEmpty: false)
        let imported = other.previewImport(String(decoding: json, as: UTF8.self))
        XCTAssertEqual(imported.addCount, 1)
        XCTAssertEqual(imported.rows.first?.term, "Tool")
        XCTAssertEqual(other.previewImport("{\ninvalid\n}").invalidCount, 1)
        XCTAssertEqual(other.previewImport("\ttech\talias").invalidCount, 1)
        XCTAssertEqual(other.previewImport("term,category\n\"未闭合,tech\n后续,tech").invalidCount, 1)
    }

    func testStalePreviewCannotOverrideNewConflicts() {
        let store = LexiconStore(dataDirectory: dir, seedIfEmpty: false)
        let preview = store.previewImport("代称 -> 清语")
        store.upsertEntry(LexiconEntry(term: "代称"))
        let result = store.applyImportPreview(preview)
        XCTAssertEqual(result.skipped, 1)
        XCTAssertEqual(store.entries.map(\.term), ["代称"])
    }

    func testJSONImportCannotOverwriteLocalIDs() throws {
        let store = LexiconStore(dataDirectory: dir, seedIfEmpty: false)
        let local = LexiconEntry(term: "本地")
        let other = LexiconEntry(id: local.id, term: "外来")
        store.upsertEntry(local)
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        let data = try encoder.encode(LexiconExportBundle(entries: [other], associations: []))
        XCTAssertEqual(try store.importJSONData(data).entriesAdded, 1)
        XCTAssertEqual(store.entries.first { $0.id == local.id }?.term, "本地")
        XCTAssertEqual(Set(store.entries.map(\.id)).count, 2)
    }

    func testUnreadableFileAndFailedImportAreNotOverwritten() throws {
        let url = dir.appendingPathComponent("lexicon.json")
        let damaged = Data("{partial".utf8)
        try damaged.write(to: url)
        let store = LexiconStore(dataDirectory: dir)
        XCTAssertNotNil(store.lastPersistenceError)
        XCTAssertEqual(store.applyImportPreview(store.previewImport("新词")).added, 0)
        XCTAssertTrue(store.entries.isEmpty)
        XCTAssertEqual(try Data(contentsOf: url), damaged)
    }

    func testFocusIdentityIncludesBundleAndPid() {
        let target = FocusTarget(pid: 42, bundleID: "org.test", appName: "A")
        XCTAssertTrue(target.matches(FocusTarget(pid: 42, bundleID: "org.test", appName: "B")))
        XCTAssertFalse(target.matches(FocusTarget(pid: 42, bundleID: "org.other", appName: "A")))
        XCTAssertFalse(target.matches(nil))
    }

    @MainActor
    func testPrivateAppForcesLocalEngineAndRules() async throws {
        let store = LexiconStore(dataDirectory: dir)
        store.settings.asrMode = .openAICompatibleCloud
        store.settings.rewriteMode = .openAICompatibleLLM
        let pipeline = DictationPipeline(store: store)
        XCTAssertEqual(pipeline.makeASRClient(for: "com.apple.terminal").engineLocation, .local)
        XCTAssertEqual(pipeline.makeASRClient(for: "com.example.test").engineLocation, .cloud)
        let session = await pipeline.buildSession(rawText: "测试", activeBundleID: "com.apple.Terminal")
        let target = FocusTarget(pid: 42, bundleID: "com.apple.Terminal", appName: "终端")
        let inferredSession = await pipeline.buildSession(rawText: "测试", target: target)
        XCTAssertTrue(inferredSession.isPrivateApp)
        XCTAssertTrue(session.isPrivateApp)
        XCTAssertEqual(session.rewriteEngineLabel, "本地安全规则")
    }

    func testEndpointAndRedirectPolicyWithoutNetwork() async throws {
        XCTAssertFalse(EngineEndpoint.allowed(try XCTUnwrap(URL(string: "http://example.invalid/"))))
        XCTAssertFalse(EngineEndpoint.allowed(try XCTUnwrap(URL(string: "file://localhost/etc"))))
        XCTAssertTrue(EngineEndpoint.allowed(try XCTUnwrap(URL(string: "http://[::1]:8412"))))
        let source = try XCTUnwrap(URL(string: "http://127.0.0.1:8412/health"))
        let response = try XCTUnwrap(HTTPURLResponse(url: source, statusCode: 307, httpVersion: nil, headerFields: nil))
        let session = URLSession(configuration: .ephemeral)
        defer { session.invalidateAndCancel() }
        let task = session.dataTask(with: source)
        let request: URLRequest? = await withCheckedContinuation { continuation in
            NoRedirectDelegate().urlSession(session, task: task, willPerformHTTPRedirection: response, newRequest: URLRequest(url: source)) {
                continuation.resume(returning: $0)
            }
        }
        XCTAssertNil(request)
    }
}
