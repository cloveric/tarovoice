import XCTest
@testable import QingYuApp
@testable import QingYuCore

@MainActor
final class AutoLearnAppTests: XCTestCase {
    override func setUp() async throws { AppViewModel.installCommonWords() }
    override func tearDown() async throws { CommonWords.install(nil) }

    private func model() -> AppViewModel {
        AppViewModel(dataDirectory: FileManager.default.temporaryDirectory.appendingPathComponent("autolearn-app-\(UUID())"),
                     enableSystemHooks: false, secretStore: InMemorySecretStore())
    }

    private func typed(_ before: String, _ after: String, hasty: Bool = false) -> EditTracker.Result {
        EditTracker.Result(typed: before, raw: before, kept: after, hasty: hasty)
    }

    private func settled(_ vm: AppViewModel, _ done: () -> Bool) async {
        for _ in 0..<100 where !done() { try? await Task.sleep(for: .milliseconds(20)) }
    }

    func testCorrectionIsRememberedAnnouncedAndUndone() async {
        XCTAssertNotNil(CommonWords.shared, "the word list ships with the app")
        let vm = model()
        vm.learn(from: [typed("拿云栖录去测", "拿云栖木去测")])
        XCTAssertEqual(vm.entries.first?.term, "云栖木")
        await settled(vm) { vm.hudMode != .hidden }
        guard case .notice(let notice) = vm.hudMode else { return XCTFail("no notice") }
        XCTAssertEqual(notice.detail, "云栖木")
        XCTAssertFalse(vm.isDictationBusy)
        vm.actOnLearningNotice(notice)
        XCTAssertEqual(vm.hudMode, .hidden)
        XCTAssertFalse(vm.entries.contains { $0.term == "云栖木" })
        vm.learn(from: [typed("拿云栖录去测", "拿云栖木去测")])
        XCTAssertFalse(vm.entries.contains { $0.term == "云栖木" }, "an undone word is not learned again")
    }

    func testNothingIsLearnedWhenSwitchedOffOrOrdinary() {
        let vm = model()
        let before = vm.entries
        vm.learn(from: [typed("把 boat 重启一下", "把 Bot 重启一下"), typed("看 gutup", "看 GitHu", hasty: true)])
        XCTAssertEqual(vm.entries, before)
        vm.settings.learnFromEdits = false
        vm.learn(from: [typed("先看 terroberg 的问题", "先看 TaroBird 的问题")])
        XCTAssertEqual(vm.entries, before)
    }

    func testNoticeWaitsForTheRunningDictation() async {
        let vm = model()
        vm.hudMode = .transcribing(engineLabel: "", location: .local)
        vm.learn(from: [typed("先看 terroberg 的问题", "先看 TaroBird 的问题")])
        try? await Task.sleep(for: .milliseconds(60))
        XCTAssertEqual(vm.hudMode, .transcribing(engineLabel: "", location: .local))
        vm.dismissHUD()
        await settled(vm) { vm.hudMode != .hidden }
        guard case .notice = vm.hudMode else { return XCTFail("no notice") }
    }

    func testDoubtsAreResolvedFromTheLexiconPage() async {
        let vm = model()
        var odd = LexiconEntry(term: "tarobird", category: .custom, aliases: ["Telegram"])
        odd.historyAliases = ["Telegram"]
        vm.store.replaceEntries([odd])
        vm.learn(from: [typed("把 boat 重启一下", "把 Bot 重启一下")])
        vm.refreshDoubts()
        await settled(vm) { vm.doubts.count == 2 }
        XCTAssertEqual(vm.doubts.map(\.kind), [.oddRule(from: "Telegram", to: "tarobird"), .misheard(from: "boat", to: "Bot")])
        for doubt in vm.doubts { vm.resolve(doubt, accept: true) }
        XCTAssertTrue(vm.doubts.isEmpty)
        XCTAssertEqual(vm.entries.first { $0.term == "tarobird" }?.aliases, [])
        XCTAssertEqual(vm.entries.first { $0.term == "Bot" }?.aliases, ["boat"])
        vm.undoLexiconAction()
        XCTAssertFalse(vm.entries.contains { $0.term == "Bot" })
    }

    func testSecondHistoryEditReplacesTheOriginalAliasAndUndoes() throws {
        let vm = model()
        vm.store.replaceEntries([])
        vm.store.learn([EditPair(from: "gutuup", to: "GitHup", certain: true)])
        let record = HistoryRecord(activeAppName: "Demo", scene: .general, rawText: "gutuup",
            finalText: "GitHup", selectedStyle: .raw, asrEngineLabel: "", asrLatencyMs: 0)
        vm.store.appendHistory(record)
        vm.syncFromStore()
        let old = vm.store.learned
        let selected = Set(HistoryCorrection.review(record, draft: "GitHub", entries: vm.entries))
        XCTAssertEqual(selected.map(\.from), ["gutuup"])
        XCTAssertTrue(vm.reviseHistory(record, text: "GitHub", selected: selected))
        XCTAssertEqual(vm.entries.map(\.term), ["GitHub"])
        vm.undoLexiconAction()
        XCTAssertEqual(vm.store.learned, old)
        XCTAssertEqual(vm.entries.map(\.term), ["GitHup"])
    }

    func testLongDocumentsAreReadAroundTheCaretOnly() {
        let end = EditObserver.Stretch(around: 28_000, of: 28_000)
        XCTAssertEqual(end.range(in: 28_000), 24_000..<28_000)
        XCTAssertEqual(end.range(in: 28_040), 24_000..<28_040, "grows with the text typed inside it")
        let middle = EditObserver.Stretch(around: 50_000, of: 90_000)
        XCTAssertEqual(middle.range(in: 90_000), 46_000..<52_000)
        XCTAssertEqual(middle.range(in: 89_998), 46_000..<51_998)
        XCTAssertEqual(EditObserver.Stretch(around: 10, of: 30_000).range(in: 30_000), 0..<2_010)
        XCTAssertNil(middle.range(in: 80_000), "the document was replaced")
        XCTAssertNil(middle.range(in: 200_000), "far too much arrived at once")
    }
}
