import XCTest
import Foundation
@testable import QingYuCore

final class QingYuCoreTests: XCTestCase {
    private var tempDir: URL!

    override func setUp() {
        super.setUp()
        tempDir = FileManager.default.temporaryDirectory
            .appendingPathComponent("qingyu-tests-\(UUID().uuidString)", isDirectory: true)
        try? FileManager.default.createDirectory(at: tempDir, withIntermediateDirectories: true)
    }

    override func tearDown() {
        try? FileManager.default.removeItem(at: tempDir)
        super.tearDown()
    }

    func testPinyinAnalysisAndHomophones() {
        let a = PinyinHelper.analyze("清语输入法")
        XCTAssertEqual(a.syllables, ["qing", "yu", "shu", "ru", "fa"])
        XCTAssertEqual(a.initials, "qysrf")

        XCTAssertEqual(PinyinHelper.compareChinesePinyin("清亮", "轻量", allowFuzzy: false), .exact)
        XCTAssertEqual(PinyinHelper.compareChinesePinyin("圆形", "原型", allowFuzzy: false), .exact)
        XCTAssertEqual(PinyinHelper.compareChinesePinyin("平审", "评审", allowFuzzy: true), .exact)
        XCTAssertEqual(PinyinHelper.compareChinesePinyin("平生", "评审", allowFuzzy: true), .fuzzy)
        XCTAssertEqual(PinyinHelper.compareChinesePinyin("延迟", "延词", allowFuzzy: true), .fuzzy)
        XCTAssertEqual(PinyinHelper.compareChinesePinyin("延迟", "延词", allowFuzzy: false), .none)
    }

    func testHighRiskSelfCorrectionIsNotSilentlyAppliedByDefault() {
        let store = LexiconStore(dataDirectory: tempDir)
        let raw = "嗯，那个，我们今天把 Mac 上的 Typeless 替代原型跑通。不对，是先用 Quin三 A S R 测一下延迟，然后再接 A P I 做口语润色，顺便支持一下 Git Hub。"
        let out = ChineseFormatter.format(rawText: raw, scene: .general, settings: store.settings, entries: store.entries)

        // Low-risk edits applied safely
        XCTAssertFalse(out.primaryText.hasPrefix("嗯"))
        XCTAssertTrue(out.primaryText.contains("Qwen3-ASR"))
        XCTAssertTrue(out.primaryText.contains("API"))
        XCTAssertTrue(out.primaryText.contains("GitHub"))

        // High-risk self-correction MUST NOT silently delete the retracted clause by default
        XCTAssertTrue(out.primaryText.contains("Typeless"), "Default output must preserve clause before high-risk self-correction: \(out.primaryText)")
        XCTAssertTrue(out.primaryText.contains("不对"))

        let repair = out.edits.first { $0.kind == .selfCorrection }
        XCTAssertNotNil(repair)
        XCTAssertEqual(repair?.risk, .high)
        XCTAssertEqual(repair?.applied, false)

        // Explicitly toggling the repair edit ON applies it cleanly
        var toggled = out.edits
        if let idx = toggled.firstIndex(where: { $0.kind == .selfCorrection }) {
            toggled[idx].applied = true
        }
        let appliedText = ChineseFormatter.recomputeText(rawText: raw, edits: toggled, settings: store.settings, scene: .general)
        XCTAssertTrue(appliedText.contains("我们今天先用 Qwen3-ASR"), "Expected applied repair in: \(appliedText)")
        XCTAssertFalse(appliedText.contains("不对"))
    }

    func testSelfCorrectionDoesNotKeepTheRetractedDayOrTimeOfDay() {
        // The new clause names its own day: only the speaker survives from the old clause.
        XCTAssertEqual(ChineseFormatter.resolveSelfCorrections("我明天去公司，不对，是后天去公司。"), "我后天去公司。")
        XCTAssertEqual(ChineseFormatter.resolveSelfCorrections("我们今天开会。不对，是明天开会。"), "我们明天开会。")

        // The new clause names its own time of day: the day survives, the retracted half does not.
        XCTAssertEqual(ChineseFormatter.resolveSelfCorrections("我明天上午十点开会，不对，是下午三点开始。"), "我明天下午三点开始。")
        XCTAssertEqual(ChineseFormatter.resolveSelfCorrections("我今天下午开会，不对，是上午十点。"), "我今天上午十点。")

        // Without a time in the new clause the old subject and day are still kept.
        XCTAssertEqual(ChineseFormatter.resolveSelfCorrections("我们今天把原型跑通。不对，是先用测一下延迟"), "我们今天先用测一下延迟")
    }

    func testShortNumericTimeSelfCorrectionSuggestion() {
        let store = LexiconStore(dataDirectory: tempDir)
        let raw = "明天两点开会，不对，是三点。"
        let out = ChineseFormatter.format(rawText: raw, scene: .general, settings: store.settings, entries: store.entries)

        // Primary preserves original times without silently rewriting
        XCTAssertTrue(out.primaryText.contains("两点"))
        XCTAssertTrue(out.primaryText.contains("三点"))

        let repair = out.edits.first { $0.kind == .selfCorrection }
        XCTAssertNotNil(repair)
        XCTAssertEqual(repair?.applied, false)
        XCTAssertEqual(repair?.replacement, "明天三点开会")
    }

    func testCrossLetterASCIIAliasMarkedHighRisk() {
        let store = LexiconStore(dataDirectory: tempDir)
        let raw = "然后再接 A T I 做接口。"
        let out = ChineseFormatter.format(rawText: raw, scene: .general, settings: store.settings, entries: store.entries)

        // "A T I" != "API" letters -> must NOT silently overwrite ATI
        XCTAssertTrue(out.primaryText.contains("A T I"), "Should not silently overwrite A T I: \(out.primaryText)")
        let suggested = out.edits.first { $0.original == "A T I" && $0.replacement == "API" }
        XCTAssertNotNil(suggested)
        XCTAssertEqual(suggested?.risk, .high)
        XCTAssertEqual(suggested?.applied, false)
    }

    func testPerEditUndoAndRestoreRaw() {
        let store = LexiconStore(dataDirectory: tempDir)
        let raw = "嗯，我们把 Git Hub 接上。"
        let out = ChineseFormatter.format(rawText: raw, scene: .general, settings: store.settings, entries: store.entries)
        XCTAssertEqual(out.primaryText, "我们把 GitHub 接上。")

        // Undo ONLY the filler removal; GitHub stays replaced
        var edits = out.edits
        if let idx = edits.firstIndex(where: { $0.kind == .fillerRemoval }) {
            edits[idx].applied = false
        }
        let afterUndoFiller = ChineseFormatter.recomputeText(rawText: raw, edits: edits, settings: store.settings, scene: .general)
        XCTAssertEqual(afterUndoFiller, "嗯，我们把 GitHub 接上。")

        // Undo all -> exact raw text
        for i in edits.indices { edits[i].applied = false }
        let restored = ChineseFormatter.recomputeText(rawText: raw, edits: edits, settings: store.settings, scene: .general)
        XCTAssertEqual(restored, raw)
    }

    func testProtectsNamesNumbersNegationAndMixedCode() {
        let store = LexiconStore(dataDirectory: tempDir)
        // Add a term that sounds like a person name's surname/given name ("黎明" / "长总")
        store.upsertEntry(LexiconEntry(term: "黎明", category: .general, frequency: 30, pinned: true))
        store.upsertEntry(LexiconEntry(term: "不署", category: .custom, frequency: 30))

        let raw = "明天不要发给李明，请张总核对 3.14 和 ¥1200，访问 https://example.com:8412/v1/test 与 user@example.com，代码 `my_var_name` 别改。"
        let out = ChineseFormatter.format(rawText: raw, scene: .general, settings: store.settings, entries: store.entries)

        XCTAssertTrue(out.primaryText.contains("不要"))
        XCTAssertTrue(out.primaryText.contains("别改"))
        XCTAssertTrue(out.primaryText.contains("李明"))
        XCTAssertTrue(out.primaryText.contains("张总"))
        XCTAssertTrue(out.primaryText.contains("3.14"))
        XCTAssertTrue(out.primaryText.contains("¥1200"))
        XCTAssertTrue(out.primaryText.contains("https://example.com:8412/v1/test"))
        XCTAssertTrue(out.primaryText.contains("user@example.com"))
        XCTAssertTrue(out.primaryText.contains("`my_var_name`"))

        // "李明" introduced by "给" must NOT trigger a homophone hint to "黎明"
        XCTAssertFalse(out.corrections.contains { $0.original == "李明" })
    }

    func testTextDiffAndNearDuplicateSuppression() {
        let segs = TextDiff.diff(from: "嗯，我们用 Git Hub。", to: "我们用 GitHub。")
        XCTAssertTrue(segs.contains { $0.kind == .deleted && $0.text.contains("嗯") })
        XCTAssertTrue(segs.contains { $0.kind == .unchanged && $0.text.contains("我们用") })

        let sim = TextDiff.normalizedSimilarity("第一，我们希望按住快捷键就能开始说话。", "第一 我们希望按住快捷键就能开始说话")
        XCTAssertEqual(sim, 1.0, accuracy: 0.001)
    }

    func testFillerDoesNotStripMeaningfulWordsOrQuotes() {
        let text = "那个文件已经发了，里面提到很多“嗯啊”的例子。"
        XCTAssertEqual(ChineseFormatter.stripFillers(text), text)
    }

    func testAliasDoesNotCorruptEnglishSubstrings() {
        let entries = [LexiconEntry(term: "API", category: .tech, aliases: ["api"])]
        let (replaced, _) = ChineseFormatter.applyAliases(to: "rapid capital api 测试api接口", entries: entries)
        XCTAssertEqual(replaced, "rapid capital API 测试API接口")
    }

    func testHomophoneHintDetectionFromBenchmark() {
        let store = LexiconStore(dataDirectory: tempDir)
        let text = "除了基础语音识别之外，还需要一层清亮的上下文润色。"
        let hints = ChineseFormatter.findCorrectionHints(in: text, entries: store.entries, allowFuzzy: true)
        XCTAssertTrue(hints.contains { $0.original == "清亮" && $0.replacement == "轻量" && $0.reason == .pinyinHomophone })

        // And it is NOT silently applied in format()
        let out = ChineseFormatter.format(rawText: text, scene: .general, settings: store.settings, entries: store.entries)
        XCTAssertTrue(out.primaryText.contains("清亮"))
        XCTAssertTrue(out.edits.contains { $0.kind == .homophone && $0.original == "清亮" && !$0.applied })
    }

    func testLexiconConflictsImportPreviewAndUndo() {
        let store = LexiconStore(dataDirectory: tempDir)
        // Duplicate term conflict
        let dup = LexiconEntry(term: "github", category: .custom)
        let dupConflicts = store.detectConflicts(for: dup)
        XCTAssertTrue(dupConflicts.contains { $0.severity == .error && $0.kind == .duplicateTerm })

        // Alias collision conflict
        let col = LexiconEntry(term: "某工具", category: .custom, aliases: ["Git Hub"])
        let colConflicts = store.detectConflicts(for: col)
        XCTAssertTrue(colConflicts.contains { $0.kind == .duplicateAlias })

        // Risky numeric/negation alias warning
        let risky = LexiconEntry(term: "确定", category: .custom, aliases: ["不要确定"])
        let riskyConflicts = store.detectConflicts(for: risky)
        XCTAssertTrue(riskyConflicts.contains { $0.kind == .riskyAlias })

        // Import preview classification
        let batch = """
        # 注释
        百炼平台
        G Top -> GitHub
        GitHub
        Git Hub -> 冲突词条
        -> 无效行
        """
        let preview = store.previewImport(batch, defaultCategory: .custom)
        XCTAssertEqual(preview.addCount, 1)
        XCTAssertEqual(preview.mergeCount, 1)
        XCTAssertEqual(preview.duplicateCount, 1)
        XCTAssertEqual(preview.conflictCount, 1)
        XCTAssertEqual(preview.invalidCount, 1)

        let beforeSnapshot = store.entries
        let res = store.applyImportPreview(preview, skipConflicts: true, mergeExisting: true)
        XCTAssertEqual(res.added, 1)
        XCTAssertEqual(res.merged, 1)
        XCTAssertEqual(res.skipped, 3)
        XCTAssertTrue(store.entries.contains { $0.term == "百炼平台" })
        XCTAssertFalse(store.entries.contains { $0.term == "冲突词条" })

        // Undo via replaceEntries
        store.replaceEntries(beforeSnapshot)
        XCTAssertFalse(store.entries.contains { $0.term == "百炼平台" })
    }

    func testFocusGuardDecisions() {
        let wechat = FocusTarget(pid: 10, bundleID: "com.tencent.xinWeChat", appName: "微信")
        let cursor = FocusTarget(pid: 20, bundleID: "com.todesktop.cursor", appName: "Cursor")
        let qingyu = FocusTarget(pid: 30, bundleID: "local.qingyu.ime", appName: "清语输入法")

        XCTAssertEqual(
            FocusGuard.evaluate(expected: wechat, frontmost: wechat, selfBundleID: "local.qingyu.ime", isTargetAlive: true, hasAccessibility: false),
            .copyOnlyNoPermission
        )
        XCTAssertEqual(
            FocusGuard.evaluate(expected: wechat, frontmost: wechat, selfBundleID: "local.qingyu.ime", isTargetAlive: true, hasAccessibility: true),
            .insertNow(wechat)
        )
        XCTAssertEqual(
            FocusGuard.evaluate(expected: wechat, frontmost: qingyu, selfBundleID: "local.qingyu.ime", isTargetAlive: true, hasAccessibility: true),
            .reactivateTargetFirst(wechat)
        )
        XCTAssertEqual(
            FocusGuard.evaluate(expected: wechat, frontmost: cursor, selfBundleID: "local.qingyu.ime", isTargetAlive: true, hasAccessibility: true),
            .confirmFocusSwitch(expected: wechat, actual: cursor)
        )
        XCTAssertEqual(
            FocusGuard.evaluate(expected: wechat, frontmost: cursor, selfBundleID: "local.qingyu.ime", isTargetAlive: false, hasAccessibility: true),
            .copyOnlyTargetGone("原目标应用「微信」已退出")
        )
    }

    func testPrivacyGuardsBlockExternalCallsByDefault() async {
        let dummyAudio = tempDir.appendingPathComponent("sample.wav")
        try? Data([0, 1, 2, 3]).write(to: dummyAudio)

        let badLocal = LocalQwenASRClient(baseURLString: "http://example.com:8412")
        do {
            _ = try await badLocal.transcribe(audioFileURL: dummyAudio, contextHints: [], language: "zh")
            XCTFail("Expected nonLoopbackLocalEndpoint")
        } catch let err as ASRError {
            XCTAssertEqual(err, .nonLoopbackLocalEndpoint("example.com"))
        } catch {
            XCTFail("Unexpected error: \(error)")
        }

        let cloud = OpenAICompatibleASRClient(
            endpoint: "https://example.com/v1/audio/transcriptions",
            model: "qwen3-asr-flash",
            apiKeyEnvVar: "DASHSCOPE_API_KEY",
            allowExternalUpload: false
        )
        do {
            _ = try await cloud.transcribe(audioFileURL: dummyAudio, contextHints: [], language: "zh")
            XCTFail("Expected externalUploadDisabled")
        } catch let err as ASRError {
            XCTAssertEqual(err, .externalUploadDisabled)
        } catch {
            XCTFail("Unexpected error: \(error)")
        }

        let settings = AppSettings()
        let rewriter = OpenAICompatibleRewriter(settings: settings)
        let privateRes = try? await rewriter.rewrite(
            rawText: "secret",
            scene: .general,
            contextHints: [],
            activeBundleID: "com.apple.keychainaccess"
        )
        XCTAssertEqual(privateRes?.bypassedForPrivacy, true)
    }

    func testSeedLexiconHasNoBlockingConflicts() {
        let store = LexiconStore(dataDirectory: tempDir)
        let severe = store.allConflicts().filter { $0.severity >= .warning }
        XCTAssertTrue(severe.isEmpty, "Default seed lexicon should have no conflicts: \(severe)")
    }
}
