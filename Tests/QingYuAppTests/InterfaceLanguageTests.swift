import XCTest
import Observation
import QingYuCore
@testable import QingYuApp

private final class MemoryLanguageDefaults: UserDefaults {
    private var values = [String: String]()
    override func string(forKey key: String) -> String? { values[key] }
    override func set(_ value: Any?, forKey key: String) { values[key] = value as? String }
}

final class InterfaceLanguageTests: XCTestCase {
    func testOrderedLanguagePreferences() {
        XCTAssertEqual(InterfaceLanguage.system.resolved(preferences: ["fr", "ja-JP", "en-US"]), .japanese)
        XCTAssertEqual(InterfaceLanguage.system.resolved(preferences: ["en-GB", "zh-Hans"]), .english)
        XCTAssertEqual(InterfaceLanguage.system.resolved(preferences: ["zh-Hant-TW", "en-US"]), .chinese)
        XCTAssertEqual(InterfaceLanguage.system.resolved(preferences: ["de"]), .chinese)
        XCTAssertEqual(InterfaceLanguage.english.resolved(preferences: ["ja"]), .english)
        let defaults = MemoryLanguageDefaults()
        defaults.set("invalid", forKey: InterfaceLanguage.preference)
        XCTAssertEqual(InterfaceLanguage.saved(in: defaults), .system)
    }

    func testLanguagesHaveMatchingKeysAndArguments() {
        let en = InterfaceLanguage.english.table
        let ja = InterfaceLanguage.japanese.table
        XCTAssertGreaterThan(en.count, 800)
        XCTAssertEqual(Set(en.keys), Set(ja.keys))
        func arguments(_ text: String) -> [String] {
            text.matches(of: #/\{[0-9]+\}/#).map { String($0.0) }.sorted()
        }
        for table in [en, ja] {
            for (key, value) in table {
                XCTAssertFalse(value.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty, key)
                XCTAssertEqual(arguments(key), arguments(value), key)
            }
        }
    }

    @MainActor
    func testInterpolationReordersValuesWithoutReinterpretingDictation() async {
        let previous = InterfaceLanguage.active
        defer { previous.activate() }
        let x = "{1}%s 中文"
        let y = "Keychain"
        InterfaceLanguage.japanese.activate()
        XCTAssertEqual(uiText("已清除「\(x)」\(y)中的密钥"), "Keychainから {1}%s 中文 のキーを削除しました。")
        InterfaceLanguage.english.activate()
        XCTAssertEqual(uiText("已清除「\(x)」\(y)中的密钥"), "Removed the {1}%s 中文 key from Keychain.")
        InterfaceLanguage.chinese.activate()
        XCTAssertEqual(uiText("已清除「\(x)」\(y)中的密钥"), "已清除「{1}%s 中文」Keychain中的密钥")
    }

    @MainActor
    func testSwitchingRefreshesViewsAndKeepsUserState() async throws {
        let previous = InterfaceLanguage.active
        defer { previous.activate() }
        InterfaceLanguage.chinese.activate()
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: dir) }
        let vm = AppViewModel(dataDirectory: dir, enableSystemHooks: false)
        defer { vm.shutDown() }
        let defaults = MemoryLanguageDefaults()
        vm.sandboxText = "未完成の原稿"
        vm.sandboxRawInput = "嗯，请打开 Git Hub 的 A P I 文档。"
        vm.selectedSection = .lexicon
        let settings = vm.settings
        let terms = vm.entries
        func formatted() -> String {
            ChineseFormatter.format(rawText: vm.sandboxRawInput, scene: .general,
                                    settings: vm.settings, entries: vm.entries).primaryText
        }
        let expected = formatted()
        let changes = expectation(description: "Labels should refresh without rebuilding the root")
        let title = withObservationTracking { NavSection.lexicon.title } onChange: { changes.fulfill() }
        XCTAssertEqual(title, "行为联想及词库")
        vm.selectLanguage(.english, defaults: defaults)
        await fulfillment(of: [changes], timeout: 1)
        XCTAssertEqual(InterfaceLanguage.saved(in: defaults), .english)
        XCTAssertEqual(NavSection.lexicon.title, "Learning & Words")
        XCTAssertEqual(vm.sandboxTargetAppName, "Try Dictation")
        XCTAssertEqual(HotkeyPreset.optionSpace.keyNames, "Option + Space")
        XCTAssertEqual(formatted(), expected)
        let enSenseVoice = LocalSetup.senseVoicePrompt
        XCTAssertTrue(enSenseVoice.contains("18413") && enSenseVoice.contains("#sensevoice"))
        let enParaformer = LocalSetup.paraformerPrompt
        XCTAssertTrue(enParaformer.contains("18415") && enParaformer.contains("#paraformer"))
        XCTAssertFalse(enParaformer.contains("配置"))
        let enPrompt = LocalSetup.prompt
        vm.selectLanguage(.japanese, defaults: defaults)
        XCTAssertEqual(InterfaceLanguage.saved(in: defaults), .japanese)
        XCTAssertEqual(NavSection.lexicon.title, "学習・予測と辞書")
        XCTAssertEqual(HotkeyPreset.optionSpace.keyNames, "Option + スペース")
        XCTAssertNotEqual(enPrompt, LocalSetup.prompt)
        XCTAssertNotEqual(enSenseVoice, LocalSetup.senseVoicePrompt)
        XCTAssertTrue(LocalSetup.senseVoicePrompt.contains("#sensevoice"))
        XCTAssertNotEqual(enParaformer, LocalSetup.paraformerPrompt)
        XCTAssertTrue(LocalSetup.prompt.contains(LocalSetup.guideURL.absoluteString))
        XCTAssertEqual(formatted(), expected)
        XCTAssertEqual(vm.selectedSection, .lexicon)
        XCTAssertEqual(vm.sandboxText, "未完成の原稿")
        XCTAssertEqual(vm.sandboxRawInput, "嗯，请打开 Git Hub 的 A P I 文档。")
        XCTAssertEqual(vm.settings, settings)
        XCTAssertEqual(vm.entries, terms)
        vm.selectLanguage(.chinese, defaults: defaults)
        XCTAssertEqual(NavSection.lexicon.title, "行为联想及词库")
        XCTAssertEqual(InterfaceLanguage.saved(in: defaults), .chinese)
    }
}
