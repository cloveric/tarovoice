import XCTest
@testable import QingYuCore

final class SpellingTests: XCTestCase {
    func testSharedRevisionPairs() throws {
        let url = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent().appendingPathComponent("eval/history_learning_cases.json")
        for row in try JSONDecoder().decode([[String]].self, from: Data(contentsOf: url)) {
            let pairs = HistoryCorrection.suggestions(row[0], row[1])
            XCTAssertEqual(pairs.map { [$0.from, $0.to] }, row[2].isEmpty ? [] : [[row[2],row[3]]], row[0])
        }
    }

    func testLearnFromSavedRevisionAndRawSpelling() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: dir) }
        let store = LexiconStore(dataDirectory: dir)
        var rec = HistoryRecord(activeAppName: "Test", scene: .chat, rawText: "我在 Linux 度讨论。",
            finalText: "我在 Linux.do 讨论。", selectedStyle: .aiPolished, asrEngineLabel: "fixture", asrLatencyMs: 0)
        let draft = "我在 LinuxDo 讨论。"
        rec.revisedText = draft
        store.appendHistory(rec)
        let pairs = HistoryCorrection.review(rec, draft: draft, entries: store.entries)
        XCTAssertEqual(pairs.map(\.from), ["Linux.do", "Linux 度"])
        XCTAssertEqual(store.reviseHistory(id: rec.id, text: draft, selected: Set(pairs)), 2)
        let copy = LexiconStore(dataDirectory: dir)
        XCTAssertTrue(HistoryCorrection.review(rec, draft: draft, entries: copy.entries).isEmpty)
        XCTAssertEqual(copy.entries.filter { $0.term == "LinuxDo" }.count, 1)
        for input in ["Linux度","Linux 度", "Linux Do", "Linux.do", "linuxdo"] {
            let raw = "请打开 " + input + "，在 Linux 系统上测试。"
            let out = ChineseFormatter.format(rawText: raw, scene: .general, settings: copy.settings, entries: copy.entries)
            XCTAssertEqual(out.primaryText,"请打开 LinuxDo，在 Linux 系统上测试。", input)
        }
        let raw = "Linux 系统。https://linux.do/help 和 me@linux.do"
        XCTAssertEqual(ChineseFormatter.format(rawText: raw, scene: .general, settings: copy.settings, entries: copy.entries).primaryText,raw)
    }

    func testRestoreOnlyPresentWordsAndUndo() throws {
        let settings = AppSettings()
        var words = [LexiconEntry(term: "LinuxDo", category: .custom, aliases: ["Linux Do"])]
        XCTAssertTrue(HistoryCorrection(from: "HY", to: "AGY").teach(&words))
        let raw = "我想打开 Linux Do。"
        let response = "打开 Linux.do 和 HY。"
        let out = ChineseFormatter.format(rawText: raw, scene: .general, settings: settings, entries: words, externalPolishedText: response)
        XCTAssertEqual(out.primaryText, "打开 LinuxDo 和 HY。")
        var edits = out.edits
        let i = try XCTUnwrap(edits.firstIndex { $0.kind == .termRestoration })
        func render() -> String { ChineseFormatter.recomputeText(rawText: raw, edits: edits, settings: settings, scene: .general) }
        XCTAssertEqual(render(), out.primaryText)
        edits[i].applied = false
        XCTAssertEqual(render(), response)
        edits[i].applied = true
        let j = try XCTUnwrap(edits.firstIndex { $0.kind == .llmRewrite })
        edits[j].applied = false
        XCTAssertEqual(render(), "我想打开 LinuxDo。")
        let omitted = ChineseFormatter.format(rawText: raw, scene: .general, settings: settings, entries: words, externalPolishedText: "打开新方案。")
        XCTAssertEqual(omitted.primaryText, "打开新方案。")
    }

    func testRemotePromptRestoresOnlyPresentSpellings() {
        let entries = [LexiconEntry(term:"LinuxDo",aliases:["Linux Do"]), LexiconEntry(term:"晴宇"), LexiconEntry(term:"私人专名")]
        let raw = "请把 Linux Do 发给清雨"
        let local = ChineseFormatter.prepareForLLM(rawText:raw,entries:entries,settings:AppSettings())
        let cloud = ChineseFormatter.prepareForLLM(rawText:raw,entries:entries,settings:AppSettings(),includeRelatedTerms:false)
        XCTAssertEqual(local.text,cloud.text)
        XCTAssertTrue(local.matchedTerms.contains("晴宇"))
        XCTAssertEqual(cloud.matchedTerms,["LinuxDo"])
        let terms = RewritePromptBuilder.visibleTerms(in: cloud.text, candidates: ["Linux","LinuxDo","晴宇","私人专名"])
        XCTAssertEqual(terms,["LinuxDo"])
        let body = RewritePromptBuilder.buildMessages(preparedText: cloud.text, scene: .general, matchedTerms: terms)
        XCTAssertTrue(body.last?["content"]?.contains("优先保留以下专有名词拼写：LinuxDo。") == true)
        // A pair may leave with a sentence that contains what was heard, never the rest of the list.
        let pairs = [SoundAlike.Hint(heard: "清雨", meant: "晴宇"), SoundAlike.Hint(heard: "私人", meant: "私人专名")]
        let hints = RewritePromptBuilder.visibleHints(in: cloud.text, candidates: pairs)
        XCTAssertEqual(hints, [pairs[0]])
        let asked = RewritePromptBuilder.buildMessages(preparedText: cloud.text, scene: .general, matchedTerms: [], soundHints: hints)
        XCTAssertTrue(asked.last?["content"]?.contains("「清雨」→「晴宇」") == true)
        XCTAssertFalse(asked.last?["content"]?.contains("私人专名") == true)
        XCTAssertFalse(RewritePromptBuilder.buildMessages(preparedText: "好", scene: .general, matchedTerms: []).last?["content"]?.contains("专有名词") == true)
    }
}

extension SpellingTests {
    func testCaseRefinementAndCompetingOutputs() throws {
        var entries: [LexiconEntry] = []
        for (from, to) in [("Linux Do","Linuxdo"),("Linux 度","LinuxDo"),("HY","AGY")] {
            XCTAssertTrue(HistoryCorrection(from: from, to: to).teach(&entries))
        }
        XCTAssertEqual(entries.count, 2)
        let settings = AppSettings()
        func run(_ raw: String, _ reply: String?) -> String {
            ChineseFormatter.format(rawText: raw, scene: .general, settings: settings, entries: entries,
                                    externalPolishedText: reply).primaryText
        }
        XCTAssertEqual(run("Linux Do 和 Linux度。", nil),"LinuxDo 和 LinuxDo。")
        XCTAssertEqual(run("打开 HY。","现在打开 A G Y。"),"现在打开 AGY。")
        XCTAssertEqual(run("打开 HY。","使用 AGY 或 HY。"),"使用 AGY 或 HY。")
        XCTAssertEqual(run("打开 HY。","使用 HY 或 HY。"),"使用 HY 或 HY。")
        XCTAssertTrue(HistoryCorrection(from: "时机测试", to: "实机测试").teach(&entries))
        XCTAssertEqual(run("等待时机测试新版，再做时机测试。", nil), "等待时机测试新版，再做实机测试。")
        XCTAssertEqual(run("打开 Linux 度量工具和 Linux 度。", nil), "打开 Linux 度量工具和 LinuxDo。")
        XCTAssertEqual(run("What can Linux do for me?", nil), "What can Linux do for me?")
        let record = HistoryRecord(activeAppName: "App", scene: .chat, rawText: "打开 Linux。",
            finalText: "打开 Linux.do。", selectedStyle: .aiPolished, asrEngineLabel: "Test", asrLatencyMs: 0)
        XCTAssertEqual(HistoryCorrection.review(record, draft: "打开 LinuxDo。", entries: []).map(\.from), ["Linux.do"])
    }
}
