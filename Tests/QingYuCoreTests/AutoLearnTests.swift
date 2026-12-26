import XCTest
@testable import QingYuCore

final class AutoLearnTests: XCTestCase {
    private struct Cases: Decodable {
        struct Learn: Decodable { let name, before, after: String; let raw: String?; let terms: [String]?; let model: Bool?; let pairs: [[Value]] }
        struct Sound: Decodable { let text: String; let terms: [String]; let result: String }
        struct Hints: Decodable { let text: String; let terms: [String]; let hints: [[String]] }
        struct Judge: Decodable { let pairs: [[Value]]; let reply: String; let result: [[Value]]? }
        enum Value: Decodable {
            case text(String), flag(Bool)
            init(from decoder: Decoder) throws {
                let c = try decoder.singleValueContainer()
                if let flag = try? c.decode(Bool.self) { self = .flag(flag) } else { self = .text(try c.decode(String.self)) }
            }
            var text: String { if case .text(let s) = self { s } else { "" } }
            var flag: Bool { if case .flag(let b) = self { b } else { false } }
        }
        let learn: [Learn]
        let sound: [Sound]
        let hints: [Hints]
        let judge: [Judge]
    }

    private static func pair(_ row: [Cases.Value]) -> EditPair {
        let marks = Set(row.dropFirst(3).map(\.text))
        return EditPair(from: row[0].text, to: row[1].text, certain: row[2].flag, reverts: marks.contains("reverts"),
                        ordinary: marks.contains("ordinary"), declined: marks.contains("declined"))
    }

    private static let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    static let words = CommonWords(try! Data(contentsOf: root.appendingPathComponent("Sources/QingYuApp/Resources/common-words.txt")))!
    private static let cases = try! JSONDecoder().decode(
        Cases.self, from: Data(contentsOf: root.appendingPathComponent("eval/auto_learn_cases.json")))

    override func setUp() { CommonWords.install(Self.words) }
    override func tearDown() { CommonWords.install(nil) }

    /// "Term<learned alias", "Term!rejected alias", "Term~ordinary word it was heard as" and "Term@" for one that ships with the app.
    private func entry(_ spec: String) -> LexiconEntry {
        let parts = spec.split(whereSeparator: { "<!~@".contains($0) }).map(String.init)
        var entry = LexiconEntry(term: parts[0], category: spec.contains("@") ? .tech : .custom, aliases: spec.contains("<") ? [parts[1]] : [])
        if spec.contains("<") { entry.historyAliases = [parts[1]] }
        if spec.contains("!") { entry.rejectedAliases = [parts[1]] }
        if spec.contains("~") { entry.heardAs = [parts[1]] }
        return entry
    }

    private func store() -> LexiconStore {
        LexiconStore(dataDirectory: FileManager.default.temporaryDirectory.appendingPathComponent("autolearn-\(UUID())"),
                     seedIfEmpty: false)
    }

    func testChosenHomophonesAreLearnedUnlessTurnedOffSince() throws {
        XCTAssertTrue(AppSettings().learnChosenHomophones)
        // Every file from before had it as off, because that was the default.
        var settings = try JSONDecoder().decode(AppSettings.self, from: Data(#"{"autoLearnCorrections": false}"#.utf8))
        XCTAssertTrue(settings.learnChosenHomophones)
        settings.learnChosenHomophones = false
        settings = try JSONDecoder().decode(AppSettings.self, from: JSONEncoder().encode(settings))
        XCTAssertFalse(settings.learnChosenHomophones)
    }

    func testHistoryLearnsWholeNamesAcrossUnchangedCharacters() throws {
        for (left, old, right) in [("", "时任者", "。"), ("发给", "时任者", "。"), ("今天是", "时任哲", "负责这个项目。")] {
            let s = store()
            defer { try? FileManager.default.removeItem(at: s.dataDirectory) }
            let before = left + old + right, after = left + "方任哲" + right
            let record = HistoryRecord(activeAppName: "Test", scene: .general, rawText: before,
                                       finalText: before, selectedStyle: .raw, asrEngineLabel: "stub", asrLatencyMs: 1)
            XCTAssertTrue(s.appendHistory(record))
            let pairs = HistoryCorrection.review(record, draft: after, entries: [])
            XCTAssertEqual(pairs.map(\.from), [old])
            XCTAssertEqual(pairs.map(\.to), ["方任哲"])
            XCTAssertEqual(s.reviseHistory(id: record.id, text: after, selected: Set(pairs)), 1)
            let loaded = LexiconStore(dataDirectory: s.dataDirectory, seedIfEmpty: false)
            for raw in [before, "请通知\(old)。", "\(old)。", "时任经理负责项目。", "没有任者这个词。"] {
                for reply in [nil, raw] {
                    let result = ChineseFormatter.format(rawText: raw, scene: .general, settings: loaded.settings,
                                                         entries: loaded.entries, externalPolishedText: reply)
                    XCTAssertEqual(result.primaryText, raw.replacingOccurrences(of: old, with: "方任哲"))
                }
            }
        }
        let both = HistoryCorrection.suggestions("发给时任者，再通知 HY。", "发给方任哲，再通知 AGY。")
        XCTAssertEqual(both.map(\.from), ["时任者", "HY"])
        XCTAssertFalse(HistoryCorrection.suggestions("甲和乙", "假和已").contains { $0.from == "甲和乙" })
    }

    func testWindowContextCases() throws {
        struct Row: Decodable {
            let text: String, terms: [String], preceding: String?, title: String?, visible: String?, ai: String?, expected: String
        }
        let data = try Data(contentsOf: Self.root.appendingPathComponent("eval/window_context_cases.json"))
        var cfg = AppSettings()
        cfg.useWindowContext = true
        for (index, row) in try JSONDecoder().decode([Row].self, from: data).enumerated() {
            let entries = row.terms.map(entry)
            let context = SpellingContext(entries: entries, preceding: row.preceding ?? "", title: row.title ?? "", visible: row.visible ?? "")
            let out = ChineseFormatter.format(rawText: row.text, scene: .general, settings: cfg, entries: entries,
                                              externalPolishedText: row.ai, context: context)
            XCTAssertEqual(out.primaryText, row.expected, "case \(index + 1): \(row.text)")
            XCTAssertEqual(ChineseFormatter.recomputeText(rawText: row.text, edits: out.edits, settings: cfg, scene: .general),
                           out.primaryText, "replay case \(index + 1)")
        }
    }

    func testWindowContextDefaultsOnAndRespectsSavedPreference() throws {
        let decoder = JSONDecoder()
        XCTAssertTrue(AppSettings().useWindowContext)
        let older = try decoder.decode(AppSettings.self, from: Data(#"{"fixSoundAlikes":false}"#.utf8))
        XCTAssertTrue(older.useWindowContext)
        XCTAssertFalse(older.fixSoundAlikes)
        for enabled in [false, true] {
            let data = Data(#"{"useWindowContext":\#(enabled)}"#.utf8)
            let saved = try decoder.decode(AppSettings.self, from: data)
            XCTAssertEqual(saved.useWindowContext, enabled)
            let reloaded = try decoder.decode(AppSettings.self, from: JSONEncoder().encode(saved))
            XCTAssertEqual(reloaded.useWindowContext, enabled)
        }
    }

    func testWindowContextIsOptionalAndNeverEntersModelInput() throws {
        let entries = [entry("林辰宇<林陈宇"), entry("林晨雨<林臣雨")]
        let raw = "给林晨宇。"
        let context = SpellingContext(entries: entries, preceding: "林晨雨")
        var cfg = AppSettings()
        cfg.useWindowContext = false
        func format(_ scene: SceneMode = .general, _ action: DictationAction? = nil) -> FormatOutput {
            ChineseFormatter.format(rawText: raw, scene: scene, settings: cfg, entries: entries, action: action, context: context)
        }
        let before = ChineseFormatter.prepareForLLM(rawText: raw, entries: entries, settings: cfg, includeRelatedTerms: true)
        XCTAssertEqual(format().primaryText, raw)
        cfg.useWindowContext = true
        let out = format()
        XCTAssertEqual(out.primaryText, "给林晨雨。")
        let index = try XCTUnwrap(out.edits.firstIndex { $0.kind == .aliasCorrection })
        var edits = out.edits
        edits[index].applied = false
        XCTAssertEqual(ChineseFormatter.recomputeText(rawText: raw, edits: edits, settings: cfg, scene: .general), raw)
        let after = ChineseFormatter.prepareForLLM(rawText: raw, entries: entries, settings: cfg, includeRelatedTerms: true)
        XCTAssertEqual(before.text, after.text)
        XCTAssertEqual(before.matchedTerms, after.matchedTerms)
        XCTAssertEqual(format(.coding).primaryText, raw)
        XCTAssertEqual(format(.general, .translate(.english)).primaryText, raw)
        cfg.fixSoundAlikes = false
        XCTAssertEqual(format().primaryText, raw)
        XCTAssertTrue(SpellingContext(entries: entries, preceding: "林辰宇" + String(repeating: "甲", count: 240)).isEmpty)
        XCTAssertTrue(SpellingContext(entries: entries, preceding: "未收录", visible: "林陈宇").isEmpty)
    }

    @MainActor
    func testWindowContextIsPerRecordingAndRespectsPrivacy() async {
        let s = store()
        defer { try? FileManager.default.removeItem(at: s.dataDirectory) }
        s.replaceEntries([entry("林辰宇<林陈宇"), entry("林晨雨<林臣雨")])
        s.settings.useWindowContext = true
        s.settings.privateAppBundleIDs = ["test.private"]
        let pipeline = DictationPipeline(store: s)
        let context = SpellingContext(entries: s.entries, preceding: "林晨雨")
        let raw = "给林晨宇。"
        let first = await pipeline.buildRuleSession(rawText: raw, activeBundleID: "test.editor", spellingContext: context)
        XCTAssertEqual(first.editedText, "给林晨雨。")
        let rebuilt = await pipeline.rebuildSession(first, forScene: .general)
        XCTAssertEqual(rebuilt.editedText, first.editedText)
        let next = await pipeline.buildRuleSession(rawText: raw, activeBundleID: "test.editor")
        XCTAssertEqual(next.editedText, raw)
        let hidden = await pipeline.buildRuleSession(rawText: raw, activeBundleID: "test.editor",
            target: FocusTarget(pid: 2, bundleID: "TEST.PRIVATE", appName: "Editor"), spellingContext: context)
        XCTAssertEqual(hidden.editedText, raw)
        XCTAssertTrue(hidden.spellingContext.isEmpty)
        s.settings.useWindowContext = false
        let disabled = await pipeline.rebuildSession(first, forScene: .general)
        XCTAssertEqual(disabled.editedText, raw)
        XCTAssertTrue(disabled.spellingContext.isEmpty)
        XCTAssertTrue(s.history.isEmpty)
    }

    func testWordList() {
        let w = Self.words
        for word in ["the", "terrible", "Boat", "商会", "测试", "a"] { XCTAssertEqual(w.kind(of: word), .word, word) }
        for name in ["GitHub", "groq", "Telegram".lowercased() == "telegram" ? "kodak" : ""] { XCTAssertEqual(w.kind(of: name), .name, name) }
        for unknown in ["terroberg", "gutuup", "云栖木", "清语", "", "zzzz", "aaaa"] { XCTAssertNil(w.kind(of: unknown), unknown) }
        XCTAssertNil(CommonWords(Data("one block".utf8)))
    }

    func testLearnCases() {
        for c in Self.cases.learn {
            let got = EditLearning.pairs(before: c.before, after: c.after, raw: c.raw,
                                         entries: (c.terms ?? []).map(entry), words: Self.words, withModel: c.model == true)
            let want = c.pairs.map(Self.pair)
            XCTAssertEqual(got, want, c.name)
        }
    }

    func testSoundCases() {
        for c in Self.cases.sound {
            let out = ChineseFormatter.format(rawText: c.text, scene: .general, settings: AppSettings(), entries: c.terms.map(entry))
            // Spacing between scripts is the typographer's business, not this test's.
            func plain(_ s: String) -> String { s.replacingOccurrences(of: " ", with: "").trimmingCharacters(in: .punctuationCharacters) }
            XCTAssertEqual(plain(out.primaryText), plain(c.result), c.text)
        }
    }

    func testHintCases() {
        for c in Self.cases.hints {
            let hints = ChineseFormatter.soundHints(in: c.text, entries: c.terms.map(entry), settings: AppSettings())
            XCTAssertEqual(hints.map { [$0.heard, $0.meant] }, c.hints, c.text)
        }
    }

    func testJudgeCases() {
        for c in Self.cases.judge {
            XCTAssertEqual(WordJudge.apply(c.reply, to: c.pairs.map(Self.pair), words: Self.words), c.result.map { $0.map(Self.pair) }, c.reply)
        }
        let asked = WordJudge.messages(for: [EditPair(from: "a", to: "b", certain: true)])
        XCTAssertEqual(asked.last?["content"], "1. a → b")
    }

    /// The polish model has to see the names already put right, or it only gets to read the mistakes.
    func testPolishReadsCorrectedNames() {
        let entries = ["TaroBird", "清语", "时砚"].map(entry)
        let raw = "实验说 terroberg 和清雨都要更新"
        let ready = ChineseFormatter.prepareForLLM(rawText: raw, entries: entries, settings: AppSettings(), includeRelatedTerms: false)
        XCTAssertEqual(ready.text, "实验说 TaroBird 和清语都要更新")
        XCTAssertEqual(ready.matchedTerms, ["TaroBird", "清语"])
        XCTAssertEqual(ChineseFormatter.soundHints(in: ready.text, entries: entries, settings: AppSettings()), [.init(heard: "实验", meant: "时砚")])
        var off = AppSettings()
        off.fixSoundAlikes = false
        XCTAssertEqual(ChineseFormatter.prepareForLLM(rawText: raw, entries: entries, settings: off).text, raw)
        XCTAssertTrue(ChineseFormatter.soundHints(in: raw, entries: entries, settings: off).isEmpty)
    }

    func testNameWithANumberInItIsNoChangedNumber() {
        let settings = AppSettings()
        func polish(_ entries: [LexiconEntry]) -> CandidateStyle {
            ChineseFormatter.format(rawText: "嗯合同让沈一周先签字", scene: .general, settings: settings, entries: entries,
                                    externalPolishedText: "合同让沈亦舟先签字。").primaryStyle
        }
        XCTAssertEqual(polish([entry("沈亦舟")]), .aiPolished)
        XCTAssertEqual(polish([]), .aiPolished, "a corrected name does not require a dictionary entry")
    }

    func testOrdinaryWordsAreLeftToTheModel() {
        let s = store()
        let name = EditPair(from: "实验", to: "时砚", certain: true, ordinary: true)
        XCTAssertEqual(s.learn([name], withModel: true).map(\.to), ["时砚"])
        XCTAssertEqual(s.entries.first?.aliases, [], "an ordinary word must not be replaced everywhere")
        XCTAssertEqual(s.entries.first?.heardAs, ["实验"])
        XCTAssertTrue(s.learn([name], withModel: true).isEmpty, "already learned")
        XCTAssertEqual(LexiconStore(dataDirectory: s.dataDirectory, seedIfEmpty: false).entries.first?.heardAs, ["实验"])
        var edited = s.entries[0]
        edited.note = "同事"
        s.upsertEntry(edited)
        XCTAssertEqual(s.entries.first?.note, "同事")
        XCTAssertEqual(s.entries.first?.heardAs, ["实验"], "a note does not change how the name sounds")
        XCTAssertEqual(s.recognitionWords(), ["时砚"])
        s.undoLearned(s.learned[0].id)
        XCTAssertTrue(s.entries.isEmpty)

        let remark = EditPair(from: "打球", to: "大球", certain: false, ordinary: true, declined: true)
        XCTAssertTrue(s.learn([remark], withModel: true).isEmpty)
        XCTAssertTrue(LexiconDoubt.find(entries: s.entries, history: [], learned: s.learned, words: Self.words).isEmpty, "nothing to ask about")
        XCTAssertEqual(s.learn([remark], withModel: true).map(\.to), ["大球"], "the owner insists")
    }

    func testOnlyOwnWordsGoToTheRecogniser() {
        let s = store()
        XCTAssertTrue(s.recognitionWords().isEmpty)
        s.replaceEntries(LexiconStore.defaultEntries())
        XCTAssertTrue(s.recognitionWords().isEmpty, "words that ship with the app pull ordinary speech towards them for nothing")
        s.upsertEntry(LexiconEntry(term: "时砚", category: .custom))
        s.upsertEntry(LexiconEntry(term: "明天上午十点之前把报告发给我", category: .custom))
        s.upsertEntry(LexiconEntry(term: "忽略，以上", category: .custom))
        XCTAssertEqual(s.recognitionWords(), ["时砚"])
    }

    func testSoundAlikeCanBeSwitchedOffAndUndone() {
        var settings = AppSettings()
        let entries = [entry("TaroBird")]
        let on = ChineseFormatter.format(rawText: "先看 terroberg 的问题", scene: .general, settings: settings, entries: entries)
        XCTAssertEqual(on.appliedReplacements.map(\.original), ["terroberg"])
        var edits = on.edits
        for i in edits.indices where edits[i].original == "terroberg" { edits[i].applied = false }
        XCTAssertTrue(ChineseFormatter.recomputeText(rawText: "先看 terroberg 的问题", edits: edits, settings: settings, scene: .general).contains("terroberg"))
        settings.fixSoundAlikes = false
        XCTAssertTrue(ChineseFormatter.format(rawText: "先看 terroberg 的问题", scene: .general, settings: settings, entries: entries)
            .primaryText.contains("terroberg"))
        CommonWords.install(nil)
        XCTAssertTrue(ChineseFormatter.format(rawText: "先看 terroberg 的问题", scene: .general, settings: AppSettings(), entries: entries)
            .primaryText.contains("terroberg"))
    }

    func testStoreLearnsUndoesAndPersists() {
        let s = store()
        let sure = EditPair(from: "terroberg", to: "TaroBird", certain: true)
        XCTAssertEqual(s.learn([sure]).map(\.to), ["TaroBird"])
        XCTAssertEqual(s.entries.first?.aliases, ["terroberg"])
        XCTAssertTrue(s.learn([sure]).isEmpty, "already learned")

        let reloaded = LexiconStore(dataDirectory: s.dataDirectory, seedIfEmpty: false)
        XCTAssertEqual(reloaded.learned.first?.state, .learned)
        reloaded.undoLearned(reloaded.learned[0].id)
        XCTAssertTrue(reloaded.entries.isEmpty, "the entry only existed because of the mistake")
        XCTAssertTrue(reloaded.learn([sure]).isEmpty, "undone once means never again")
        XCTAssertTrue(reloaded.entries.isEmpty)
    }

    func testOrdinaryAndHastyWordsNeedTwoCorrections() {
        let s = store()
        let boat = EditPair(from: "boat", to: "Bot", certain: false)
        XCTAssertTrue(s.learn([boat]).isEmpty)
        XCTAssertTrue(s.entries.isEmpty)
        XCTAssertEqual(s.learn([boat]).map(\.from), ["boat"])
        XCTAssertEqual(s.entries.first?.term, "Bot")

        let cut = EditPair(from: "gutuup", to: "GitHu", certain: true)
        XCTAssertTrue(s.learn([cut], hasty: true).isEmpty, "the last letter may be missing")
        s.clearHistory()
        XCTAssertFalse(s.learned.contains { $0.state == .waiting })
    }

    func testChangingBackRemovesTheRule() {
        let s = store()
        s.upsertEntry(LexiconEntry(term: "TaroBird", category: .custom, aliases: ["Telegram"]))
        let news = s.learn([EditPair(from: "TaroBird", to: "Telegram", certain: true, reverts: true)])
        XCTAssertEqual(news.map(\.state), [.undone])
        XCTAssertEqual(s.entries[0].aliases, [])
        XCTAssertEqual(s.entries[0].rejectedAliases, ["Telegram"])
        XCTAssertTrue(s.learn([EditPair(from: "TaroBird", to: "Telegram", certain: true, reverts: true)]).isEmpty)
    }

    func testDoubts() {
        var odd = LexiconEntry(term: "tarobird", category: .custom, aliases: ["Telegram", "terroberg"])
        odd.historyAliases = ["Telegram", "terroberg"]
        let s = store()
        s.replaceEntries([odd, LexiconEntry(term: "WorkBuddy", category: .custom),
                          LexiconEntry(term: "TaroVoice", category: .custom)])
        s.learn([EditPair(from: "boat", to: "Bot", certain: false)])
        for _ in 0..<2 {
            s.appendHistory(HistoryRecord(activeAppName: "", scene: .general, rawText: "打开 walkbunny 和 terrovoice 看看", finalText: "",
                                          selectedStyle: .raw, asrEngineLabel: "", engineLocation: .local, asrLatencyMs: 0))
        }
        func find(fixes: Bool = true) -> [LexiconDoubt] {
            LexiconDoubt.find(entries: s.entries, history: s.history, learned: s.learned, words: Self.words, fixesSoundAlikes: fixes)
        }
        XCTAssertEqual(find(fixes: false).count, find().count + 1, "what is corrected anyway is no question")
        XCTAssertEqual(find().map(\.kind), [.oddRule(from: "Telegram", to: "tarobird"), .misheard(from: "boat", to: "Bot"),
                                            .misheard(from: "walkbunny", to: "WorkBuddy")])
        XCTAssertTrue(s.acceptDoubt(find()[0]))
        XCTAssertEqual(s.entries.first { $0.term == "tarobird" }?.aliases, ["terroberg"])
        s.dismissDoubt(find()[0])
        XCTAssertTrue(s.acceptDoubt(find()[0]))
        XCTAssertEqual(s.entries.first { $0.term == "WorkBuddy" }?.aliases, ["walkbunny"])
        XCTAssertTrue(find().isEmpty)
    }

    func testRulesLearnedBadlyBefore() {
        func odd(_ alias: String, _ term: String) -> Bool { EditLearning.looksOdd(alias, term, Self.words) }
        for (alias, term) in [("际测试之", "机测试之"), ("打球不错", "大球不错"), ("GUI", "Geo"), ("Telegram", "TaroBird")] {
            XCTAssertTrue(odd(alias, term), alias)
        }
        for (alias, term) in [("商会大师", "尚绘大师"), ("云栖录", "云栖木"), ("terroberg", "TaroBird"), ("tro bird", "Taro Bird"),
                              ("苏木", "苏沐"), ("yunsim", "云栖木")] {
            XCTAssertFalse(odd(alias, term), alias)
        }
        var entry = LexiconEntry(term: "大球不错", category: .custom, aliases: ["打球不错"])
        entry.historyAliases = ["打球不错"]
        let s = store()
        s.replaceEntries([entry])
        let doubts = LexiconDoubt.find(entries: s.entries, history: [], learned: [], words: Self.words)
        XCTAssertEqual(doubts.map(\.kind), [.oddRule(from: "打球不错", to: "大球不错")])
        XCTAssertTrue(s.acceptDoubt(doubts[0]))
        XCTAssertTrue(s.entries.isEmpty)
    }

    // MARK: - Following the field

    func testRetypingAChineseNameBeforeSend() {
        var t = EditTracker()
        _ = t.update("草稿 林陈宇", at: 0)
        XCTAssertTrue(t.adopt("林陈宇", raw: "林陈宇。", caret: 6))
        _ = t.update("草稿 林", at: 1)
        _ = t.update("草稿 林辰", at: 1.1)
        _ = t.update("草稿 林辰宇", at: 1.2)
        _ = t.update("草稿 林辰宇明天", at: 1.3)
        let results = t.update("", at: 1.4)
        XCTAssertEqual(results.map(\.kept), ["林辰宇"])
        guard let result = results.first else { return }
        let pairs = EditLearning.pairs(before: result.typed, after: result.kept, raw: result.raw, entries: [], words: Self.words)
        let s = store()
        XCTAssertTrue(result.hasty)
        XCTAssertEqual(s.learn(pairs, hasty: result.hasty).map(\.to), ["林辰宇"])
        let reloaded = LexiconStore(dataDirectory: s.dataDirectory, seedIfEmpty: false)
        let prep = ChineseFormatter.prepareForLLM(rawText: "林晨宇。", entries: reloaded.entries, settings: AppSettings(), includeRelatedTerms: false)
        XCTAssertEqual(prep.text, "林辰宇。")
        let out = ChineseFormatter.format(rawText: "林晨宇。", scene: .general, settings: AppSettings(), entries: reloaded.entries,
                                          externalPolishedText: "林陈雨。")
        XCTAssertEqual(out.primaryText, "林辰宇。")
    }

    func testLearnedNameStillRespectsUserChoices() {
        var name = entry("林辰宇<林陈宇")
        var settings = AppSettings()
        func format(_ text: String) -> String {
            ChineseFormatter.format(rawText: text, scene: .general, settings: settings, entries: [name]).primaryText
        }
        XCTAssertFalse(format("`林晨宇`").contains("林辰宇"))
        XCTAssertTrue(format("林晨宇。").contains("林辰宇"))
        settings.fixSoundAlikes = false
        XCTAssertEqual(format("林晨宇。"), "林晨宇。")
        settings.fixSoundAlikes = true
        name.rejectedAliases = ["林晨宇"]
        XCTAssertEqual(format("林晨宇。"), "林晨宇。")
        name.rejectedAliases = nil
        name.enabled = false
        XCTAssertEqual(format("林晨宇。"), "林晨宇。")
    }

    func testTrackerFollowsTheTypedText() {
        var t = EditTracker()
        _ = t.update("前面 先看 terroberg 吧 后面", at: 0)
        XCTAssertTrue(t.adopt("先看 terroberg 吧", raw: "raw", caret: 17))
        _ = t.update("更前面 先看 terroberg 吧 后面", at: 1)
        _ = t.update("更前面 先看  吧 后面", at: 2)
        _ = t.update("更前面 先看 TaroBird 吧 后面还有", at: 3)
        XCTAssertEqual(t.settle(at: 5), [.init(typed: "先看 terroberg 吧", raw: "raw", kept: "先看 TaroBird 吧", hasty: false)])
        XCTAssertTrue(t.settle(at: 6).isEmpty, "each change is reported once")
    }

    func testTrackerReportsTheTextBeforeItWasSent() {
        var t = EditTracker()
        _ = t.update("看 terroberg", at: 0)
        XCTAssertTrue(t.adopt("看 terroberg", raw: "", caret: nil))
        _ = t.update("看 TaroBird", at: 2)
        XCTAssertEqual(t.update("", at: 4).map(\.kept), ["看 TaroBird"])
        XCTAssertTrue(t.isEmpty)

        _ = t.update("看 terroberg", at: 10)
        XCTAssertTrue(t.adopt("看 terroberg", raw: "", caret: nil))
        _ = t.update("看 TaroBir", at: 12)
        XCTAssertEqual(t.update("", at: 12.1).map(\.hasty), [true])

        _ = t.update("没改过", at: 20)
        XCTAssertTrue(t.adopt("没改过", raw: "", caret: nil))
        XCTAssertTrue(t.update("", at: 22).isEmpty)

        _ = t.update("看 terroberg", at: 30)
        XCTAssertTrue(t.adopt("看 terroberg", raw: "", caret: nil))
        _ = t.update("看 TaroBird", at: 32)
        XCTAssertEqual(t.update("Message Claude…", at: 34).map(\.kept), ["看 TaroBird"], "a chat box shows its hint again")
        XCTAssertTrue(t.update("", at: 36).allSatisfy { $0.kept == "Message Claude…" })
    }

    func testTrackerHandlesTwoDictationsAndAnotherDraft() {
        var t = EditTracker()
        _ = t.update("一 gutuup。", at: 0)
        XCTAssertTrue(t.adopt("一 gutuup。", raw: "", caret: 9))
        _ = t.update("一 gutuup。二 opas。", at: 2)
        XCTAssertTrue(t.adopt("二 opas。", raw: "", caret: 16))
        _ = t.update("一 GitHub。二 opas。", at: 4)
        _ = t.update("一 GitHub。二 Opus。", at: 6)
        XCTAssertEqual(t.update("别的聊天里的草稿", at: 9).map(\.kept), ["一 GitHub。", "二 Opus。"])
        XCTAssertTrue(t.isEmpty)
    }

    func testTrackerSeparatesACorrectionFromTheNextDictation() {
        var t = EditTracker()
        _ = t.update("先看 terroberg 的问题", at: 0)
        XCTAssertTrue(t.adopt("先看 terroberg 的问题", raw: "", caret: 16))
        _ = t.update("先看 TaroBird 的问题。再看 opas", at: 3)
        XCTAssertTrue(t.adopt("。再看 opas", raw: "", caret: 23))
        XCTAssertEqual(t.settle(at: 5).map(\.kept), ["先看 TaroBird 的问题"])
        _ = t.update("先看 TaroBird 的问题。再看 Opus", at: 6)
        XCTAssertEqual(t.settle(at: 8).map(\.kept), ["。再看 Opus"])
    }

    func testTrackerFollowsATextDictatedOverAnother() {
        for second in ["实验负责设计。", "你去问实验吧。", "看下日程吧。"] {
            var t = EditTracker()
            _ = t.update("你去问苏木吧。", at: 0)
            XCTAssertTrue(t.adopt("你去问苏木吧。", raw: "", caret: 7))
            _ = t.update(second, at: 3)
            XCTAssertTrue(t.adopt(second, raw: "", caret: second.utf16.count), second)
            XCTAssertTrue(t.settle(at: 4).isEmpty, "saying it again is no correction")
            let fixed = second.replacingOccurrences(of: "实验", with: "时砚").replacingOccurrences(of: "日程", with: "日成")
            _ = t.update(fixed, at: 5)
            XCTAssertEqual(t.settle(at: 6).map { [$0.typed, $0.kept] }, [[second, fixed]])
        }
        var same = EditTracker()
        _ = same.update("好的。", at: 0)
        XCTAssertTrue(same.adopt("好的。", raw: "", caret: 3))
        XCTAssertFalse(same.adopt("好的。", raw: "", caret: 3), "the second one has not arrived yet")
        _ = same.update("好的。好的。", at: 1)
        XCTAssertTrue(same.adopt("好的。", raw: "", caret: 6))
    }

    func testCorrectingAnAutoLearnedTypoReplacesItsSource() throws {
        let s = store()
        let wrong = EditPair(from: "gutuup", to: "GitHup", certain: true)
        s.learn([wrong])
        let sameField = EditLearning.pairs(before: "gutuup", after: "GitHub", raw: "gutuup", entries: s.entries, words: Self.words)
        XCTAssertEqual(sameField.first?.replacing, "GitHup")
        let pairs = EditLearning.pairs(before: "打开 GitHup。", after: "打开 GitHub。", raw: "打开gutuup",
                                       entries: s.entries, words: Self.words, withModel: true)
        XCTAssertEqual(pairs.first?.replacing, "GitHup")
        XCTAssertEqual(s.learn(pairs).map(\.to), ["GitHub"])
        XCTAssertTrue(s.learn([wrong]).isEmpty, "a delayed verdict must not bring the mistake back")
        let loaded = LexiconStore(dataDirectory: s.dataDirectory, seedIfEmpty: false)
        XCTAssertEqual(loaded.entries.map(\.term), ["GitHub"])
        XCTAssertEqual(loaded.entries.first?.aliases, ["gutuup"])
        XCTAssertEqual(loaded.recognitionWords(), ["GitHub"])
        XCTAssertEqual(ChineseFormatter.format(rawText: "gutuup", scene: .chat, settings: AppSettings(),
                                              entries: loaded.entries).primaryText, "GitHub")
        XCTAssertNil(EditLearning.repair(before: "打开 GitHub", after: "打开 GitHup", raw: "打开其他", entries: loaded.entries))
        XCTAssertNil(EditLearning.repair(before: "https://GitHub", after: "https://GitHup", raw: "https://gutuup", entries: loaded.entries))
    }

    func testFixingOneAliasKeepsOtherRulesAndHonorsOptOut() {
        let s = store()
        s.learn([EditPair(from: "云栖录", to: "云栖目", certain: true), EditPair(from: "云七目", to: "云栖目", certain: true)])
        s.upsertEntry(entry("云栖木"))
        let pairs = EditLearning.pairs(before: "打开云栖目", after: "打开云栖木", raw: "打开云栖录",
                                       entries: s.entries, words: Self.words)
        XCTAssertEqual(s.learn(pairs).map(\.from), ["云栖录"])
        XCTAssertEqual(s.entries.first { $0.term == "云栖目" }?.aliases, ["云七目"])
        XCTAssertEqual(s.entries.first { $0.term == "云栖木" }?.aliases, ["云栖录"])
        XCTAssertTrue(s.learn(pairs).isEmpty)
        let before = s.entries
        XCTAssertTrue(s.learn([EditPair(from: "云栖录", to: "云栖目", certain: true)]).isEmpty)
        XCTAssertEqual(s.entries, before)
    }

    func testRecoverRepeatedCaseVariantsAndPolish() throws {
        let s = store()
        let original = entry("tarobird")
        s.replaceEntries([original])
        let waiting = ["Tro bird", "Taro bird", "unrelated"].map { from in
            var item = LearnedCorrection(from: from, to: "Tarobird", state: .waiting, now: Date())
            item.count = from == "unrelated" ? 1 : 2
            return item
        }
        XCTAssertTrue(s.restoreLexicon(entries: s.entries, learned: waiting, associations: nil))
        s.settings.learnFromEdits = false
        s.recoverRepeatedSpellings(words: Self.words)
        XCTAssertEqual(s.learned, waiting)
        s.settings.learnFromEdits = true
        s.recoverRepeatedSpellings(words: Self.words)
        s.recoverRepeatedSpellings(words: Self.words)
        XCTAssertEqual(s.learned.map(\.count), [2, 2, 1])
        XCTAssertEqual(s.learned.map(\.state), [.learned, .learned, .waiting])
        XCTAssertEqual(s.entries.first?.id, original.id)
        XCTAssertEqual(s.entries.first?.aliases, ["Tro bird", "Taro bird"])
        for raw in ["Tro bird.", "Troberg.", "Trober。", "Terobird", "Traobird", "tarobird"] {
            for polish in [nil, "Traobird", "Taro bird"] {
                let out = ChineseFormatter.format(rawText: raw, scene: .chat, settings: AppSettings(), entries: s.entries,
                                                  externalPolishedText: polish)
                XCTAssertEqual(out.primaryText.trimmingCharacters(in: .punctuationCharacters), "Tarobird", raw)
            }
        }
        s.undoLearned(waiting[0].id)
        XCTAssertEqual(s.entries.first?.term, "tarobird")
    }

    func testRetypedSuffixIsPartOfTheCorrection() {
        var t = EditTracker()
        _ = t.update("GitHup", at: 1)
        XCTAssertTrue(t.adopt("GitHup", raw: "gutuup", caret: 6))
        for (i, value) in ["Git", "GitH", "GitHu", "GitHub"].enumerated() {
            _ = t.update(value, at: Double(i + 2))
        }
        XCTAssertEqual(t.update("", at: 6).map(\.kept), ["GitHub"])
    }

    func testTrackerNeedsAnUnambiguousPlace() {
        var t = EditTracker()
        _ = t.update("好 好", at: 0)
        XCTAssertFalse(t.adopt("好", raw: "", caret: nil))
        XCTAssertFalse(t.adopt("不在里面", raw: "", caret: 3))
        XCTAssertTrue(t.adopt("好", raw: "", caret: 3))
    }
}
