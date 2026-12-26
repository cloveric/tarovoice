import XCTest
import QingYuCore
@testable import QingYuApp

final class HistoryLearningTests: XCTestCase {
    @MainActor func testPhraseLearningRoundTripAndUndo() async throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: dir) }
        let vm = AppViewModel(dataDirectory: dir, enableSystemHooks: false)
        defer { vm.shutDown() }
        let before = "请用 HY 做时机测试。", after = "请用 AGY 做实机测试。"
        let rec = HistoryRecord(activeAppName: "Test", scene: .general, rawText: "请用 AGY 做时机测试。",
                                finalText: before, selectedStyle: .aiPolished, asrEngineLabel: "stub", asrLatencyMs: 1)
        vm.store.appendHistory(rec)
        let pairs = HistoryCorrection.suggestions(before, after)
        XCTAssertEqual(pairs.map(\.from), ["HY", "时机测试"])
        XCTAssertTrue(vm.reviseHistory(rec, text: after, selected: Set(pairs)))
        let loaded = LexiconStore(dataDirectory: dir)
        let saved = try XCTUnwrap(loaded.history.first)
        XCTAssertEqual(saved.displayText, after)
        XCTAssertEqual(saved.finalText, before)
        XCTAssertEqual(saved.rawText, rec.rawText)
        let next = "等待时机。明天做时机测试。HY WHY HYDRA https://example.com/HY"
        for ai in [nil, next] {
            let out = ChineseFormatter.format(rawText: next, scene: .general, settings: loaded.settings,
                entries: loaded.entries, externalPolishedText: ai)
            XCTAssertEqual(out.primaryText, "等待时机。明天做实机测试。AGY WHY HYDRA https://example.com/HY")
        }
        vm.undoLexiconAction()
        XCTAssertEqual(vm.store.history.first?.displayText, after)
        XCTAssertFalse(vm.store.entries.contains { $0.historyAliases?.contains("HY") == true })
    }

    @MainActor func testRevisitingASplitNameIsExplicitAndUndoable() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: dir) }
        let vm = AppViewModel(dataDirectory: dir, enableSystemHooks: false, secretStore: InMemorySecretStore())
        defer { vm.shutDown() }
        let before = "发给时任者。", after = "发给方任哲。"
        var record = HistoryRecord(activeAppName: "Test", scene: .general, rawText: before,
                                   finalText: before, selectedStyle: .raw, asrEngineLabel: "stub", asrLatencyMs: 1)
        record.revisedText = after
        XCTAssertTrue(vm.store.appendHistory(record))
        for (pinned, alreadyLearned) in [(true, false), (false, false), (false, true)] {
            var legacy = [("发给时任", "发给方任"), ("任者", "任哲")].map { alias, term in
                var entry = LexiconEntry(term: term, category: .custom, aliases: [alias])
                entry.historyAliases = [alias]
                return entry
            }
            legacy[0].pinned = pinned
            if alreadyLearned {
                var full = LexiconEntry(term: "方任哲", category: .custom, aliases: ["时任者"])
                full.historyAliases = full.aliases
                legacy.append(full)
                for i in [0, 1, 2] {
                    var protected = legacy
                    if i == 0 { protected[i].pinned = true }
                    if i == 1 { protected[i].note = "Edited" }
                    if i == 2 { protected[i].enabled = false }
                    XCTAssertTrue(HistoryCorrection.review(record, draft: after, entries: protected).isEmpty)
                }
            }
            vm.store.replaceEntries(legacy)
            let pairs = HistoryCorrection.review(record, draft: after, entries: legacy)
            XCTAssertEqual(pairs.map(\.from), ["时任者"])
            XCTAssertTrue(vm.reviseHistory(record, text: after, selected: []))
            XCTAssertEqual(vm.store.entries, legacy)
            XCTAssertTrue(vm.reviseHistory(record, text: after, selected: Set(pairs)))
            if pinned {
                XCTAssertTrue(legacy.allSatisfy(vm.store.entries.contains))
            } else {
                let loaded = LexiconStore(dataDirectory: dir, seedIfEmpty: false)
                XCTAssertEqual(loaded.entries.map(\.term), ["方任哲"])
                XCTAssertTrue(HistoryCorrection.review(record, draft: after, entries: loaded.entries).isEmpty)
                if alreadyLearned { XCTAssertEqual(loaded.entries.first, legacy.last) }
                let raw = "发给时任者。发给时任秘书。"
                let result = ChineseFormatter.format(rawText: raw, scene: .general, settings: loaded.settings,
                                                     entries: loaded.entries, externalPolishedText: raw)
                XCTAssertEqual(result.primaryText, "发给方任哲。发给时任秘书。")
            }
            vm.undoLexiconAction()
            XCTAssertEqual(vm.store.entries, legacy)
            XCTAssertEqual(vm.store.history.first?.displayText, after)
        }
    }

    func testOnlySelectedWordsAndNoGlobalCharacterReplacement() {
        XCTAssertEqual(HistoryCorrection.suggestions("时机测试", "实际测试").first?.from, "时机测试")
        XCTAssertEqual(HistoryCorrection.suggestions("请做时机测试一下", "请做时际测试一下").first?.from, "时机测试")
        XCTAssertEqual(HistoryCorrection.suggestions("国际机测试", "机器机测试").first?.from, "国际机测试")
        XCTAssertTrue(HistoryCorrection.suggestions("机", "际").isEmpty)
        XCTAssertTrue(HistoryCorrection.suggestions("句子！", "句子。").isEmpty)
        XCTAssertTrue(HistoryCorrection.suggestions("This is a whole sentence", "Completely revised text").isEmpty)
    }
}

extension HistoryLearningTests {
    func testUpdaterSkipsIncompatibleArchitecture() {
        #if arch(arm64)
        let other = "x86_64"
        #else
        let other = "arm64"
        #endif
        let package = ReleaseAsset(name: "QingYu-v0.8.0-\(other).dmg", browser_download_url: "https://example.invalid/test")
        let release = ReleaseNotice(tag_name: "v0.8.0", prerelease: false, draft: false, body: nil, assets: [package])
        XCTAssertNil(release.preferredMacAsset)
    }

    func testOldStrictSettingCannotVetoAUsableRewrite() throws {
        let oldData = Data(#"{"rewriteStrictGuard":true,"aiPolishEnabled":true,"rewriteDirectTimeoutSeconds":3.5}"#.utf8)
        let settings = try JSONDecoder().decode(AppSettings.self, from: oldData)
        XCTAssertTrue(settings.aiPolishEnabled)
        XCTAssertEqual(settings.rewriteDirectTimeoutSeconds, 3.5)
        XCTAssertFalse(String(decoding: try JSONEncoder().encode(settings), as: UTF8.self).contains("rewriteStrictGuard"))
        for (old, new) in [
            ("不要删除草稿，也不要发送邮件。","不要删除草稿，也发送邮件。"),
            ("给小林 200 元，给小王 300 元。","给小林 300 元，给小王 200 元。"),
            ("Please do not send the document.","Please send the document."),
            ("本番には送信しないでください。","本番には送信してください。")
        ] {
            let result = ChineseFormatter.format(rawText: old, scene: .general,
                settings: settings, entries: [], externalPolishedText: new)
            XCTAssertEqual(result.primaryStyle, .aiPolished)
            XCTAssertEqual(result.primaryText, new)
            XCTAssertTrue(result.candidates.contains { $0.text == old })
            XCTAssertFalse(result.edits.contains { $0.kind == .llmRewrite && $0.protectionNote != nil })
        }
    }

    @MainActor func testChangingProviderDoesNotReuseKeyOrCancelUpdate() async throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: dir) }
        let vm = AppViewModel(dataDirectory: dir, enableSystemHooks: false, secretStore: InMemorySecretStore())
        defer { vm.shutDown() }
        let t = Task<Void,Never> { try? await Task.sleep(for: .seconds(5)) }
        vm.updateDownloadTask = t
        vm.selectRewritePreset("custom")
        XCTAssertFalse(t.isCancelled)
        vm.updateRewriteConfig(for: "custom") {
            $0.credentialMode = .sessionOnly
            $0.endpoint = "https://example.invalid/first"
            $0.model = "mock"
        }
        XCTAssertTrue(vm.saveLLMSecret("fixture", for: "custom"))
        XCTAssertEqual(vm.pipeline.resolveLLMCredentials().apiKey, "fixture")
        vm.updateRewriteConfig(for: "custom") { $0.endpoint = "https://second.invalid/chat" }
        XCTAssertFalse(vm.pipeline.resolveLLMCredentials().hasKey)
        vm.updateRewriteConfig(for: "custom") { $0.endpoint = "https://example.invalid/first" }
        XCTAssertEqual(vm.pipeline.resolveLLMCredentials().apiKey, "fixture")
        vm.updateRewriteConfig(for: "custom") { $0.endpoint = "https://example.invalid/?bad=fixture" }
        vm.persistSettings()
        let saved = try String(contentsOf: dir.appendingPathComponent("settings.json"), encoding: .utf8)
        XCTAssertFalse(saved.contains("fixture"))
        var old = try JSONDecoder().decode(AppSettings.self, from: Data(
            #"{"rewritePresetID":"custom","rewriteProviderConfigs":{"custom":{"endpoint":"https://example.invalid?key=fixture"}}}"#.utf8))
        var clean = old.rewriteConfig()
        clean.endpoint = "https://example.invalid/valid"
        old.setRewriteConfig(clean)
        XCTAssertFalse(String(decoding: try JSONEncoder().encode(old), as: UTF8.self).contains("fixture"))
    }
}

extension HistoryLearningTests {
    func testOnlyChosenPairsAndConflictsSurviveRestart() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: dir) }
        let store = LexiconStore(dataDirectory: dir)
        let before = "请用 HY 做时机测试。", after = "请用 AGY 做实机测试。"
        let rec = HistoryRecord(activeAppName: "Demo", scene: .general, rawText: before,
            finalText: before, selectedStyle: .raw, asrEngineLabel: "stub", asrLatencyMs: 1)
        store.appendHistory(rec)
        let pairs = HistoryCorrection.suggestions(before, after)
        let first = try XCTUnwrap(pairs.first)
        XCTAssertFalse(first.appearsInTranscript("WHY HYDRA https://example.com/HY"))
        XCTAssertTrue(first.appearsInTranscript("请打开 hy"))
        XCTAssertEqual(store.reviseHistory(id: rec.id, text: after, selected: [first]), 1)
        let saved = store.entries
        XCTAssertFalse(saved.contains { $0.historyAliases?.contains("时机测试") == true })
        XCTAssertEqual(store.reviseHistory(id: rec.id, text: before, selected: []), 0)
        XCTAssertNil(store.history.first?.revisedText)
        XCTAssertEqual(store.reviseHistory(id: rec.id, text: after, selected: [first]), 0)
        XCTAssertEqual(store.reviseHistory(id: rec.id, text: before, selected: []), 0)
        let conflict = "请用 XYZ 做时机测试。"
        XCTAssertEqual(store.reviseHistory(id: rec.id, text: conflict,
            selected: Set(HistoryCorrection.suggestions(before, conflict))), 0)
        let loaded = LexiconStore(dataDirectory: dir)
        XCTAssertEqual(loaded.history.first?.displayText, conflict)
        XCTAssertEqual(loaded.entries, saved)
    }

    func testDisabledTermsDoNotReachPolish() {
        var item = LexiconEntry(term: "晴宇", category: .custom, aliases: ["轻羽"])
        item.enabled = false
        let prepared = ChineseFormatter.prepareForLLM(rawText: "发给轻羽", entries: [item], settings: AppSettings())
        XCTAssertEqual(prepared.text, "发给轻羽")
        XCTAssertTrue(prepared.matchedTerms.isEmpty)
    }
}
