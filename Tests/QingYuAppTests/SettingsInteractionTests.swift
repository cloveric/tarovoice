import AppKit
import SwiftUI
import XCTest
import QingYuCore
@testable import QingYuApp

/// Clicks through the settings pages in a real but invisible window. Events stay inside this process.
final class SettingsInteractionTests: XCTestCase {
    private final class TestWindow: NSWindow {
        override var canBecomeKey: Bool { true }
        override var isKeyWindow: Bool { true }
        // Keeps the window, and any sheet attached to it, away from the visible desktop.
        override func constrainFrameRect(_ frameRect: NSRect, to screen: NSScreen?) -> NSRect { frameRect }
    }

    private final class TestHost<Content: View>: NSHostingView<Content> {
        override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    }

    override func setUp() { continueAfterFailure = false }

    private struct Element {
        let label: String
        let role: String
        let frame: NSRect
    }

    @MainActor
    private struct Page {
        let vm: AppViewModel
        let directory: URL
        let window: NSWindow

        private func elements() -> [Element] {
            var found: [Element] = []
            func text(_ object: NSObject, _ key: String) -> String {
                guard object.responds(to: NSSelectorFromString(key)) else { return "" }
                return object.value(forKey: key) as? String ?? ""
            }
            func visit(_ object: NSObject) {
                let value = text(object, "accessibilityRole") == "AXStaticText" ? text(object, "accessibilityValue") : ""
                let label = [text(object, "accessibilityLabel"), text(object, "accessibilityTitle"), value].first { !$0.isEmpty }
                if let label, let frame = (object.value(forKey: "accessibilityFrame") as? NSValue)?.rectValue {
                    found.append(Element(label: label, role: text(object, "accessibilityRole"), frame: frame))
                }
                guard object.responds(to: NSSelectorFromString("accessibilityChildren")) else { return }
                for child in object.value(forKey: "accessibilityChildren") as? [NSObject] ?? [] { visit(child) }
            }
            if let root = window.contentView { visit(root) }
            return found
        }

        func settle() async throws {
            window.contentView?.layoutSubtreeIfNeeded()
            try await Task.sleep(for: .milliseconds(60))
        }

        private static let controls: Set<String> = ["AXLink", "AXButton", "AXCheckBox", "AXSwitch", "AXDisclosureTriangle", "AXPopUpButton", "AXRadioButton"]

        /// Controls with this label, right of the sidebar. List entries may add a state, as in “DeepSeek、已配置”.
        private func matches(_ label: String, inSidebar: Bool = false) -> [Element] {
            elements().filter {
                ($0.label == label || $0.label.hasPrefix(label + "、") || $0.label.hasPrefix(label + ", "))
                    && Self.controls.contains($0.role)
                    && ($0.frame.midX < window.frame.minX + 250) == inSidebar
            }
        }

        func showsText(_ text: String) -> Bool {
            elements().contains { $0.role == "AXStaticText" && $0.label == text && !$0.frame.isEmpty }
        }

        /// Waits for the control to appear or go away. Returns whether it is there.
        func isShown(_ label: String, expecting expected: Bool = true) async throws -> Bool {
            let deadline = ContinuousClock.now + .seconds(3)
            while matches(label).isEmpty == expected, ContinuousClock.now < deadline { try await settle() }
            return !matches(label).isEmpty
        }

        func controlFrame(_ label: String) async throws -> NSRect {
            _ = try await isShown(label)
            return try XCTUnwrap(matches(label).first?.frame)
        }

        /// Where a line of text is, counted from the top of the screen downwards.
        func lineOfText(_ text: String) throws -> CGFloat {
            -(try XCTUnwrap(elements().first { $0.role == "AXStaticText" && $0.label == text && !$0.frame.isEmpty }, text).frame.midY)
        }

        /// Of several controls with this label, `beside` picks the one closest to the line with that text.
        func click(_ label: String, beside text: String? = nil, inSidebar: Bool = false,
                   file: StaticString = #filePath, line: UInt = #line) async throws {
            let deadline = ContinuousClock.now + .seconds(5)
            while matches(label, inSidebar: inSidebar).isEmpty, ContinuousClock.now < deadline { try await settle() }
            let height = try text.map { -(try lineOfText($0)) }
            let found = matches(label, inSidebar: inSidebar)
            guard let target = height.map({ y in found.min { abs($0.frame.midY - y) < abs($1.frame.midY - y) } }) ?? found.first else {
                let shown = elements().filter { Self.controls.contains($0.role) }.map { "\($0.role) \($0.label)" }
                XCTFail("No control “\(label)”. Shown: \(shown)", file: file, line: line)
                return
            }
            let center = NSPoint(x: target.frame.midX, y: target.frame.midY)
            guard window.frame.contains(center) else {
                XCTFail("“\(label)” is scrolled out of view at \(target.frame), window \(window.frame)", file: file, line: line)
                return
            }
            try press(at: window.convertPoint(fromScreen: center))
            try await settle()
        }

        func press(at point: NSPoint) throws {
            func event(_ type: NSEvent.EventType) throws -> NSEvent {
                try XCTUnwrap(NSEvent.mouseEvent(
                    with: type, location: point, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                    windowNumber: window.windowNumber, context: nil, eventNumber: 1, clickCount: 1, pressure: 1))
            }
            // AppKit-backed switches track the mouse in their own loop, so the release has to be queued first.
            let app = NSApplication.shared
            app.postEvent(try event(.leftMouseUp), atStart: false)
            app.sendEvent(try event(.leftMouseDown))
            if let up = app.nextEvent(matching: .leftMouseUp, until: nil, inMode: .default, dequeue: true) {
                app.sendEvent(up)
            }
        }
    }

    @MainActor
    private func withPage(_ section: NavSection, secrets: InMemorySecretStore = InMemorySecretStore(),
                          prepare: (AppViewModel) -> Void = { _ in },
                          _ operation: @MainActor (Page) async throws -> Void) async throws {
        let app = NSApplication.shared
        app.setActivationPolicy(.prohibited)
        try XCTSkipUnless(NSScreen.main != nil, "Requires a macOS display")
        // SwiftUI builds its accessibility tree only after a client asks for it.
        let enable = NSSelectorFromString("accessibilitySetValue:forAttribute:")
        try XCTSkipUnless(app.responds(to: enable), "Cannot read the accessibility tree")
        app.perform(enable, with: NSNumber(value: true), with: "AXEnhancedUserInterface" as NSString)

        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: directory) }
        let vm = AppViewModel(dataDirectory: directory, enableSystemHooks: false, secretStore: secrets)
        defer { vm.shutDown() }
        vm.settings.asrMode = .localQwenHTTP
        vm.showOnboarding = false
        prepare(vm)
        vm.persistSettings()
        vm.refreshAllLLMSecretPresence()
        vm.selectedSection = section
        let size = NSSize(width: 1180, height: 1400)
        let frame = NSRect(origin: NSPoint(x: -9000, y: -9000), size: size)
        let window = TestWindow(contentRect: frame, styleMask: [.titled, .fullSizeContentView], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = TestHost(rootView: MainWindowView(viewModel: vm))
        // `MainWindowChrome` adds the title bar, as in the app. Controls in the top row must work under it.
        window.setFrame(frame, display: false)
        window.alphaValue = 0
        window.orderFrontRegardless()
        defer { window.orderOut(nil) }
        let page = Page(vm: vm, directory: directory, window: window)
        try await page.settle()
        // AppKit uses up the first click in a window that has just been opened. Spend it on an empty corner.
        try page.press(at: NSPoint(x: size.width - 4, y: 4))
        try await page.settle()
        try await operation(page)
    }

    @MainActor
    private func saved(_ page: Page) -> AppSettings {
        LexiconStore(dataDirectory: page.directory).settings
    }

    @MainActor
    func testRecordSaveAndReapplyShortcut() async throws {
        try await withPage(.shortcuts) { page in
            // A native menu cannot be opened in a hidden window, so its commands are given directly.
            page.vm.beginHotkeyCapture()
            XCTAssertTrue(page.vm.capturingHotkey)
            let event = try XCTUnwrap(NSEvent.keyEvent(with: .keyDown, location: .zero,
                modifierFlags: [.control, .shift], timestamp: 1, windowNumber: page.window.windowNumber,
                context: nil, characters: "K", charactersIgnoringModifiers: "k", isARepeat: false, keyCode: 40))
            page.vm.recordShortcut(event)
            try await page.click(uiText("按住说话"))
            try await page.click(uiText("保存"))
            XCTAssertEqual(saved(page).activeHotkey, CustomHotkey(key: 75, modifiers: 5, hold: true))
            page.vm.selectHotkeyPreset(.rightControlDoubleTap)
            XCTAssertNil(saved(page).activeHotkey)
            page.vm.beginHotkeyCapture()
            try await page.click(uiText("取消"))
            page.vm.chooseCustomHotkey(try XCTUnwrap(saved(page).customHotkey))
            XCTAssertEqual(saved(page).hotkeyMode, .pushToTalk)
            XCTAssertEqual(saved(page).activeHotkey?.title, "⌃⇧K")
        }
    }

    @MainActor
    func testCancelKeyEditorKeepsTheStartShortcutAndResetsToEscape() async throws {
        try await withPage(.shortcuts) { page in
            let original = saved(page).hotkeyTitle
            XCTAssertEqual(saved(page).activeCancelHotkey, .escape)
            page.vm.beginHotkeyCapture(for: .cancel)
            XCTAssertTrue(page.vm.capturingCancelKey)
            let event = try XCTUnwrap(NSEvent.keyEvent(with: .keyDown, location: .zero,
                modifierFlags: [.control, .shift], timestamp: 1, windowNumber: page.window.windowNumber,
                context: nil, characters: "K", charactersIgnoringModifiers: "k", isARepeat: false, keyCode: 40))
            page.vm.recordShortcut(event)
            try await page.click(uiText("保存"))
            XCTAssertEqual(saved(page).activeCancelHotkey, CustomHotkey(key: 75, modifiers: 5, hold: false))
            page.vm.beginHotkeyCapture(for: .cancel)
            try await page.click(uiText("取消"))
            XCTAssertEqual(saved(page).activeCancelHotkey.title, "⌃⇧K")
            page.vm.chooseCancelHotkey(nil)
            XCTAssertEqual(saved(page).activeCancelHotkey, .escape)
            XCTAssertEqual(saved(page).hotkeyTitle, original)
        }
    }

    @MainActor
    func testEveryKeyCanBeSetOnTheFirstPage() async throws {
        try await withPage(.home) { page in
            @MainActor func press(_ letter: String, _ code: UInt16) throws {
                page.vm.recordShortcut(try XCTUnwrap(NSEvent.keyEvent(with: .keyDown, location: .zero,
                    modifierFlags: [.control, .shift], timestamp: 1, windowNumber: page.window.windowNumber,
                    context: nil, characters: letter, charactersIgnoringModifiers: letter.lowercased(), isARepeat: false, keyCode: code)))
            }
            let lines = try ["说话", "风格", "翻译", "翻译＋风格"].map { try page.lineOfText(uiText($0)) }
            XCTAssertEqual(lines, lines.sorted(), "talking first, and what leaves the language alone before what does not")
            XCTAssertTrue(page.showsText(uiText("说什么写什么，口水词去掉")))

            try await page.click(uiText("录制快捷键"), beside: uiText("翻译"))
            XCTAssertEqual(page.vm.capturingAction, .translate(.english))
            try press("K", 40)
            try await page.click(uiText("保存"))
            try await page.click(uiText("录制快捷键"), beside: uiText("风格"))
            XCTAssertEqual(page.vm.capturingAction, .style(.warm))
            try await page.click(uiText("取消"))
            XCTAssertFalse(page.vm.capturingHotkey)
            try await page.click(uiText("录制快捷键"), beside: uiText("翻译＋风格"))
            try press("L", 37)
            try await page.click(uiText("按住说话"))
            try await page.click(uiText("保存"))
            XCTAssertEqual(saved(page).activeDictationShortcuts,
                           [.init(action: .translate(.english), hotkey: .init(key: 75, modifiers: 5, hold: false)),
                            .init(action: .translateInStyle(.english, .warm), hotkey: .init(key: 76, modifiers: 5, hold: true))])

            // The menu of the key to talk with is native, so its command is given directly.
            page.vm.beginHotkeyCapture()
            try press("J", 38)
            try await page.click(uiText("保存"))
            XCTAssertEqual(saved(page).activeHotkey, CustomHotkey(key: 74, modifiers: 5, hold: false))

            page.vm.settings.dictationTranslation = .japanese
            try await page.settle()
            XCTAssertTrue(page.showsText(DictationAction.translate(.japanese).title), "says so when talking translates as well")

            try await page.click(uiText("去设置"))
            XCTAssertEqual(page.vm.selectedSection, .engines)
        }
    }

    @MainActor
    func testHistoryEditorCanOpenAndCancelWithoutLearning() async throws {
        try await withPage(.history, prepare: { vm in
            vm.store.appendHistory(HistoryRecord(activeAppName: "Demo", scene: .general,
                rawText: "时机测试", finalText: "时机测试", selectedStyle: .aiPolished,
                asrEngineLabel: "Demo", asrLatencyMs: 1))
            vm.syncFromStore()
        }) { page in
            let previous = page.vm.entries
            // The buttons come with the pointer. A click on the line keeps them there.
            try await page.click("时机测试")
            try await page.click(uiText("修订"))
            for _ in 0..<25 where page.window.attachedSheet == nil { try await page.settle() }
            let sheet = try XCTUnwrap(page.window.attachedSheet)
            let editor = Page(vm: page.vm, directory: page.directory, window: sheet)
            try await Task.sleep(for: .milliseconds(480)) // Wait for the sheet's opening animation.
            XCTAssertTrue(page.vm.editingHistory)
            XCTAssertTrue(page.vm.isDictationBusy)
            try await editor.click(uiText("取消"))
            for _ in 0..<25 where page.vm.editingHistory { try await page.settle() }
            XCTAssertNil(page.window.attachedSheet)
            XCTAssertFalse(page.vm.editingHistory)
            XCTAssertNil(page.vm.store.history.first?.revisedText)
            XCTAssertEqual(page.vm.entries, previous)
        }
    }

    @MainActor
    func testInsertionSwitchOnTheFirstPage() async throws {
        try await withPage(.home) { page in
            for (label, style) in [(uiText("浮窗确认"), CommitStyle.candidateBar), (uiText("直接上屏"), .directWithUndo)] {
                try await page.click(label)
                XCTAssertEqual(page.vm.settings.commitStyle, style)
                XCTAssertEqual(saved(page).commitStyle, style)
            }
        }
    }

    @MainActor
    func testLocalPresetSwitchPersistsWithoutCloudUpload() async throws {
        try await withPage(.engines) { page in
            let vm = page.vm
            XCTAssertEqual(vm.settings.localQwenURL, LocalQwenASRClient.sharedAddress)
            let lite = try await page.controlFrame(uiText("SenseVoice · 轻量"))
            let shared = try await page.controlFrame("Qwen3-ASR")
            let streaming = try await page.controlFrame(uiText("X-ASR · 流式"))
            let small = try await page.controlFrame(uiText("Paraformer · 省内存"))
            XCTAssertLessThan(lite.midX, small.midX)
            XCTAssertLessThan(small.midX, streaming.midX)
            XCTAssertLessThan(streaming.midX, shared.midX)
            try await page.click(uiText("Paraformer · 省内存"))
            XCTAssertEqual(saved(page).localQwenURL, LocalQwenASRClient.paraformerAddress)
            XCTAssertEqual(vm.currentASRTitle, "Paraformer")
            // No punctuation from this model, so the polish hint stays up even before the service runs.
            let polishTip = uiText("出字快、省内存，以中文为主。不加标点，强烈建议开启 AI 润色。")
            for ready in [false, true] {
                vm.engineHealth = EngineHealth(isHealthy: ready, title: "ASR", detail: "127.0.0.1:18415",
                                               localState: ready ? .shared : .offline)
                vm.engineHealth.isParaformer = ready
                try await page.settle()
                let shown = try await page.isShown(polishTip)
                XCTAssertTrue(shown)
            }
            try await page.click(polishTip)
            XCTAssertEqual(vm.enginesUI.page, .polish)
            XCTAssertFalse(saved(page).aiPolishEnabled)
            try await page.click(EnginesPage.speech.title)
            try await page.click(uiText("X-ASR · 流式"))
            XCTAssertEqual(saved(page).localQwenURL, LocalQwenASRClient.xasrAddress)
            XCTAssertEqual(vm.currentASRTitle, "X-ASR")
            let showsLanguages = page.showsText(uiText("中英混说 · 边说边识别，暂不支持日语。"))
            XCTAssertTrue(showsLanguages)
            let preview = uiText("在输入框实时预览")
            XCTAssertFalse(saved(page).xasrInlinePreview)
            try await page.click(preview)
            XCTAssertTrue(saved(page).xasrInlinePreview)
            XCTAssertFalse(saved(page).allowExternalAudioUpload)
            try await page.click(uiText("SenseVoice · 轻量"))
            XCTAssertEqual(saved(page).localQwenURL, LocalQwenASRClient.senseVoiceAddress)
            XCTAssertEqual(vm.currentASRTitle, "SenseVoice")
            let hidden = try await page.isShown(preview, expecting: false)
            XCTAssertFalse(hidden)
            XCTAssertFalse(vm.canPreviewXASR)
            XCTAssertTrue(saved(page).xasrInlinePreview)
            let tip = uiText("SenseVoice 出字快，建议开启 AI 润色，帮助纠错和断句。")
            try await page.click(tip)
            XCTAssertEqual(vm.enginesUI.page, .polish)
            XCTAssertFalse(saved(page).aiPolishEnabled)
            XCTAssertEqual(saved(page).rewriteTriggerMode, .always)
            try await page.click(EnginesPage.speech.title)
            vm.settings.aiPolishEnabled = true
            let tipHidden = try await page.isShown(tip, expecting: false)
            XCTAssertFalse(tipHidden)
            vm.settings.aiPolishEnabled = false
            vm.installation = LocalASRInstallation(python: page.directory, model: page.directory)
            for state in [LocalServiceState.offline, .conflict, .failed, .shared] {
                let ready = state == .shared
                vm.engineHealth = EngineHealth(isHealthy: ready, title: "ASR", detail: "127.0.0.1:18413", localState: state)
                vm.engineHealth.isSenseVoice = ready
                try await page.settle()
                let tipShown = try await page.isShown(tip, expecting: ready)
                XCTAssertEqual(tipShown, ready)
                if ready {
                    let hidden = try await page.isShown(uiText("复制安装提示词"), expecting: false)
                    XCTAssertFalse(hidden)
                    XCTAssertFalse(page.showsText("127.0.0.1:18413"))
                    try await page.click(uiText("服务与安装"))
                    XCTAssertTrue(page.showsText("127.0.0.1:18413"))
                    _ = try await page.controlFrame(uiText("恢复默认地址"))
                } else {
                    _ = try await page.controlFrame(uiText("服务地址"))
                }
                let prompt = try await page.isShown(uiText("复制安装提示词"))
                let download = try await page.isShown(uiText("模型下载页"), expecting: !ready)
                XCTAssertTrue(prompt)
                XCTAssertEqual(download, !ready)
                if ready {
                    try await page.click(uiText("服务与安装"))
                    XCTAssertFalse(page.showsText("127.0.0.1:18413"))
                    XCTAssertEqual(saved(page).localQwenURL, LocalQwenASRClient.senseVoiceAddress)
                }
            }
            XCTAssertEqual(vm.settings.asrMode, .localQwenHTTP)
            XCTAssertFalse(vm.settings.allowExternalAudioUpload)
            try await page.click("Qwen3-ASR")
            XCTAssertEqual(saved(page).localQwenURL, LocalQwenASRClient.sharedAddress)
            XCTAssertFalse(vm.usesSenseVoice)
        }
    }

    @MainActor
    func testBrowsingASpeechServiceDoesNotSwitchToIt() async throws {
        try await withPage(.engines) { page in
            let vm = page.vm
            try await page.click(uiText("阿里千问"))
            XCTAssertEqual(vm.enginesUI.viewedASR, .aliyunQwen)
            XCTAssertEqual(vm.settings.asrMode, .localQwenHTTP)

            // Not set up yet: the button is there but must not switch.
            try await page.click(uiText("切换到\(ASREngineMode.aliyunQwen.shortTitle)"))
            XCTAssertEqual(vm.settings.asrMode, .localQwenHTTP)

            try await page.click(uiText("允许向「\(vm.uploadRecipient(for: .aliyunQwen))」上传音频"))
            XCTAssertTrue(vm.settings.isUploadConsented(for: .aliyunQwen))
            XCTAssertTrue(vm.saveSecret("test-key", for: .aliyunQwen))
            try await page.settle()
            XCTAssertEqual(vm.settings.asrMode, .localQwenHTTP)

            try await page.click(uiText("切换到\(ASREngineMode.aliyunQwen.shortTitle)"))
            XCTAssertEqual(vm.settings.asrMode, .aliyunQwen)
            XCTAssertNil(vm.enginesUI.viewedASR)
            XCTAssertEqual(saved(page).asrMode, .aliyunQwen)

            try await page.click(uiText("本机识别"))
            XCTAssertEqual(vm.settings.asrMode, .aliyunQwen)
            try await page.click(uiText("切换到本机识别"))
            XCTAssertEqual(vm.settings.asrMode, .localQwenHTTP)
        }
    }

    @MainActor
    func testCounselingPreviewTracksIntensityAndPersists() async throws {
        try await withPage(.engines, prepare: {
            $0.settings.aiPolishEnabled = true
            $0.settings.rewriteToneStyle = .counseling
            $0.enginesUI.page = .polish
            $0.enginesUI.modelPickerOpen = false
        }) { page in
            let raw = uiText("嗯，你说你挺委屈的，就是想让我听你把话说完。")
            let examples: [(RewriteIntensity, String)] = [
                (.light, uiText("你说你挺委屈的，就是想让我听你把话说完。")),
                (.concise, uiText("你很委屈，只想让我听你说完。")),
                (.natural, uiText("听起来，你心里挺委屈的，只是希望我能听你把话说完。"))
            ]
            for (tier, expected) in examples {
                try await page.click(tier.title)
                XCTAssertTrue(page.showsText(raw))
                XCTAssertTrue(page.showsText(expected))
                let stored = saved(page)
                XCTAssertEqual(stored.rewriteToneStyle, .counseling)
                XCTAssertEqual(stored.rewriteIntensity, tier)
            }
            page.vm.settings.rewriteToneStyle = .warm
            page.vm.persistSettings()
            try await page.settle()
            XCTAssertFalse(page.showsText(raw))
            XCTAssertEqual(saved(page).rewriteToneStyle, .warm)
        }
    }

    @MainActor
    func testPolishPageSeparatesSwitchingFromBrowsing() async throws {
        let secrets = InMemorySecretStore()
        try secrets.saveLLM("test-key", presetID: "googleGemini", storage: .keychain)
        try secrets.saveLLM("test-key", presetID: "deepseek", storage: .keychain)
        try await withPage(.engines, secrets: secrets, prepare: { $0.settings.rewritePresetID = "googleGemini" }) { page in
            let vm = page.vm
            let deepSeek = RewritePresetCatalog.shared.preset(id: "deepseek").localizedShortTitle
            try await page.click(EnginesPage.polish.title)
            XCTAssertEqual(vm.enginesUI.page, .polish)
            let listed = try await page.isShown(deepSeek, expecting: true)
            XCTAssertTrue(listed, "The models are listed right away, also while AI polish is off")

            try await page.click(uiText("收起"))
            XCTAssertFalse(vm.enginesUI.modelPickerOpen)
            let collapsed = try await page.isShown(deepSeek, expecting: false)
            XCTAssertFalse(collapsed)
            try await page.click(uiText("更换"))
            XCTAssertTrue(vm.enginesUI.modelPickerOpen, "The list can be reopened while AI polish is off")

            try await page.click(uiText("开关 AI 润色"))
            XCTAssertTrue(vm.settings.aiPolishEnabled)
            XCTAssertTrue(vm.enginesUI.modelPickerOpen)

            try await page.click(deepSeek)
            XCTAssertEqual(vm.enginesUI.viewedPresetID, "deepseek")
            XCTAssertEqual(vm.settings.rewritePresetID, "googleGemini")
            try await page.click(uiText("切换到\(deepSeek)"))
            XCTAssertEqual(vm.settings.rewritePresetID, "deepseek")
            XCTAssertEqual(saved(page).rewritePresetID, "deepseek")

            for tier in RewriteIntensity.allCases {
                try await page.click(tier.title)
                XCTAssertEqual(vm.settings.rewriteIntensity, tier)
            }
            try await page.click(uiText("展开"))
            XCTAssertTrue(vm.enginesUI.moreOpen)
            try await page.settle()
            XCTAssertTrue(page.showsText(uiText("补充要求")))
            XCTAssertFalse(page.showsText("防跑偏拦截"))

            try await page.click(uiText("开关 AI 润色"))
            XCTAssertFalse(vm.settings.aiPolishEnabled)
            XCTAssertEqual(saved(page).rewritePresetID, "deepseek", "Turning it off keeps the setup")
        }
    }

    @MainActor
    func testTurningOnPolishWithoutAKeyOpensTheModelSetup() async throws {
        try await withPage(.engines, prepare: { $0.settings.rewritePresetID = "deepseek" }) { page in
            try await page.click(EnginesPage.polish.title)
            page.vm.enginesUI.modelPickerOpen = false
            try await page.click(uiText("开关 AI 润色"))
            XCTAssertFalse(page.vm.settings.aiPolishEnabled)
            XCTAssertTrue(page.vm.enginesUI.modelPickerOpen)
        }
    }

    @MainActor
    func testModesPageSavesEveryControl() async throws {
        try await withPage(.modes) { page in
            let vm = page.vm
            for scene in SceneMode.allCases.reversed() {
                try await page.click(scene.shortTitle)
                XCTAssertEqual(vm.settings.defaultScene, scene)
            }
            let chatOnly = uiText("只在聊天时用这种标点")
            for style in PunctuationStyle.allCases.reversed() {
                try await page.click(style.title)
                XCTAssertEqual(vm.settings.punctuationStyle, style)
                let shown = try await page.isShown(chatOnly, expecting: style != .standard)
                XCTAssertEqual(shown, style != .standard)
            }
            let switches: [(String, KeyPath<AppSettings, Bool>)] = [
                (uiText("中英文之间加空格"), \.autoSpaceCJK), (uiText("统一成中文标点"), \.normalizePunctuation),
                (uiText("去掉口水词"), \.removeFillers), (uiText("自动分点"), \.autoBulletedList),
            ]
            for (title, key) in switches {
                let before = vm.settings[keyPath: key]
                try await page.click(title)
                XCTAssertEqual(vm.settings[keyPath: key], !before, title)
                XCTAssertEqual(saved(page)[keyPath: key], !before, title)
            }
            for (title, detects, applies) in [
                (uiText("自动改"), true, true), (uiText("只提示"), true, false), (uiText("关"), false, false),
            ] {
                try await page.click(title)
                XCTAssertEqual(vm.settings.applySelfCorrection, detects, title)
                XCTAssertEqual(vm.settings.autoApplyHighRiskEdits, applies, title)
            }
        }
    }

    @MainActor
    func testClearingHistoryAsksFirst() async throws {
        try await withPage(.history, prepare: { vm in
            vm.store.appendHistory(HistoryRecord(
                activeAppName: "Notes", scene: .general, rawText: "测试", finalText: "测试。",
                selectedStyle: .polished, asrEngineLabel: "Test", asrLatencyMs: 1))
            vm.history = vm.store.history
        }) { page in
            let vm = page.vm
            let count = vm.history.count
            XCTAssertGreaterThan(count, 0)
            for (choice, remaining) in [(uiText("取消"), count), (uiText("清空历史"), 0)] {
                try await page.click(uiText("清空历史"))
                XCTAssertEqual(vm.history.count, count, "Nothing is deleted before confirming")
                let deadline = ContinuousClock.now + .seconds(5)
                while page.window.attachedSheet == nil, ContinuousClock.now < deadline { try await page.settle() }
                let sheet = try XCTUnwrap(page.window.attachedSheet, "Expected a confirmation")
                @MainActor func buttons(in view: NSView) -> [NSButton] {
                    if let button = view as? NSButton { return [button] }
                    return view.subviews.flatMap { buttons(in: $0) }
                }
                let button = try XCTUnwrap(sheet.contentView.map(buttons)?.first { $0.title == choice })
                button.performClick(nil)
                while page.window.attachedSheet != nil, ContinuousClock.now < deadline { try await page.settle() }
                XCTAssertNil(page.window.attachedSheet)
                XCTAssertEqual(vm.history.count, remaining)
            }
            XCTAssertTrue(LexiconStore(dataDirectory: page.directory).history.isEmpty)
        }
    }

    @MainActor
    func testQuickEnginePanelLandsOnTheSpeechPage() throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: directory) }
        let vm = AppViewModel(dataDirectory: directory, enableSystemHooks: false, secretStore: InMemorySecretStore())
        defer { vm.shutDown() }
        vm.enginesUI.page = .polish
        vm.enginesUI.viewedASR = .groq
        var opened = false
        vm.selectQuickEngine(.aliyunQwen) { opened = true }
        XCTAssertTrue(opened)
        XCTAssertEqual(vm.enginesUI.page, .speech)
        XCTAssertNil(vm.enginesUI.viewedASR)

        vm.enginesUI.modelPickerOpen = false
        vm.openRewriteSettings()
        XCTAssertEqual(vm.enginesUI.page, .polish)
        XCTAssertTrue(vm.enginesUI.modelPickerOpen)
    }

    @MainActor
    func testDictionaryRowControls() async throws {
        try await withPage(.lexicon) { page in
            let vm = page.vm
            let api = vm.entries.first { $0.term == "API" }
            let entry = try XCTUnwrap(api)
            @MainActor func current() -> LexiconEntry? { vm.entries.first { $0.id == entry.id } }
            let toggle = uiText("启用词条「\(entry.term)」")
            let edit = uiText("编辑词条「\(entry.term)」")

            // The page opens folded: nobody wants to see every word at once.
            let folded = try await page.isShown(toggle, expecting: false)
            XCTAssertFalse(folded)
            let kind = entry.category.title
            try await page.click(uiText("展开\(kind)"))
            let unfolded = try await page.isShown(toggle)
            XCTAssertTrue(unfolded)
            let early = try await page.isShown(edit, expecting: false)
            XCTAssertFalse(early, "A row shows its buttons only when pointed at or selected")
            try await page.click(uiText("收起\(kind)"))
            let again = try await page.isShown(toggle, expecting: false)
            XCTAssertFalse(again)
            // Whatever is selected is brought into view.
            // Set directly: tap gestures in a scroll view do not react to clicks made inside the process.
            vm.selectedLexiconID = entry.id
            let shown = try await page.isShown(edit)
            XCTAssertTrue(shown)

            try await page.click(toggle)
            XCTAssertEqual(current()?.enabled, !entry.enabled)
            try await page.click(toggle)
            XCTAssertEqual(current()?.enabled, entry.enabled)

            try await page.click(uiText("删除词条「\(entry.term)」，删除后可按 ⌘Z 撤销"))
            XCTAssertNil(current())
            let latest = vm.latestLexiconUndo
            let undo = try XCTUnwrap(latest)
            try await page.click(uiText("撤销上一步词库操作：\(undo.label)"))
            XCTAssertNotNil(current())

            vm.selectedLexiconID = entry.id
            try await page.click(entry.pinned ? uiText("取消置顶词条「\(entry.term)」") : uiText("置顶词条「\(entry.term)」以提高优先级"))
            XCTAssertEqual(current()?.pinned, !entry.pinned)
        }
    }

    @MainActor
    func testPredictionsAreOnTheSamePage() async throws {
        try await withPage(.lexicon) { page in
            let vm = page.vm
            let first = vm.associations.max { $0.weight < $1.weight }
            let rule = try XCTUnwrap(first)
            let toggle = uiText("启用「\(rule.trigger)」")
            let folded = try await page.isShown(toggle, expecting: false)
            XCTAssertFalse(folded)
            let rules = uiText("联想与短语")
            try await page.click(uiText("展开\(rules)"))
            try await page.click(toggle)
            XCTAssertEqual(vm.associations.first { $0.id == rule.id }?.enabled, !rule.enabled)
            try await page.click(uiText("收起\(rules)"))
            // How it learns and predicts is not folded.
            let context = uiText("参考当前窗口")
            XCTAssertTrue(vm.settings.useWindowContext)
            try await page.click(context)
            XCTAssertFalse(saved(page).useWindowContext)
            try await page.click(uiText("读音很像的词直接改对"))
            let hidden = try await page.isShown(context, expecting: false)
            XCTAssertFalse(hidden)
            try await page.click(uiText("读音很像的词直接改对"))
            XCTAssertFalse(vm.settings.useWindowContext)
            try await page.click(context)
            XCTAssertTrue(saved(page).useWindowContext)
            let before = vm.settings.enableFuzzyPinyin
            try await page.click(uiText("模糊音匹配"))
            XCTAssertEqual(vm.settings.enableFuzzyPinyin, !before)
        }
    }

    @MainActor
    func testSidebarFooterControls() async throws {
        try await withPage(.modes) { page in
            let vm = page.vm
            try await page.click(uiText("桌面浮标"), inSidebar: true)
            XCTAssertEqual(vm.launcher, .compact)
            try await page.click(uiText("桌面浮标"), inSidebar: true)
            XCTAssertEqual(vm.launcher, .closed)
            try await page.click(uiText("AI 润色"), inSidebar: true)
            XCTAssertEqual(vm.selectedSection, .engines)
            XCTAssertEqual(vm.enginesUI.page, .polish)
            try await page.click(uiText("快速上手向导"), inSidebar: true)
            XCTAssertTrue(vm.showOnboarding)
            vm.showOnboarding = false
            while page.window.attachedSheet != nil { try await page.settle() }
        }
    }

    @MainActor
    func testDockIconReopensTheMainWindow() {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: directory) }
        let vm = AppViewModel(dataDirectory: directory, enableSystemHooks: false, secretStore: InMemorySecretStore())
        defer { vm.shutDown() }
        let delegate = QingYuAppDelegate()
        XCTAssertTrue(delegate.applicationShouldHandleReopen(.shared, hasVisibleWindows: false))
        var opened = 0
        vm.reopenMainWindow = { opened += 1 }
        delegate.viewModel = vm
        // Other windows, such as the desktop widget, must not get in the way.
        for visible in [false, true] {
            XCTAssertFalse(delegate.applicationShouldHandleReopen(.shared, hasVisibleWindows: visible))
        }
        XCTAssertEqual(opened, 2)
    }
}

extension SettingsInteractionTests {
    @MainActor
    private func relearn(_ page: Page) async throws {
        try await page.click(try XCTUnwrap(page.vm.history.first?.displayText))
        try await page.click(uiText("修订"))
        let deadline = ContinuousClock.now + .seconds(5)
        while page.window.attachedSheet == nil, ContinuousClock.now < deadline { try await page.settle() }
        let editor = Page(vm: page.vm, directory: page.directory, window: try XCTUnwrap(page.window.attachedSheet))
        try await editor.settle()
        try await editor.click(uiText("记入词库"))
        for _ in 0..<30 where page.vm.editingHistory { try await page.settle() }
    }

    @MainActor
    func testReopenKnownNameWithShadowingFragments() async throws {
        let legacy = [("发给时任", "发给方任"), ("任者", "任哲"), ("时任者", "方任哲")].map { old, new in
            var entry = LexiconEntry(term: new, category: .custom, aliases: [old])
            entry.historyAliases = entry.aliases
            return entry
        }
        try await withPage(.history, prepare: { vm in
            var record = HistoryRecord(activeAppName: "Notes", scene: .general, rawText: "发给时任者。",
                finalText: "发给时任者。", selectedStyle: .raw, asrEngineLabel: "Test", asrLatencyMs: 1)
            record.revisedText = "发给方任哲。"
            vm.store.replaceEntries(legacy)
            vm.store.appendHistory(record)
            vm.syncFromStore()
        }) { page in
            try await relearn(page)
            let saved = LexiconStore(dataDirectory: page.directory)
            XCTAssertEqual(saved.entries, [legacy[2]])
            try await page.click(uiText("撤销学习"))
            XCTAssertEqual(page.vm.entries, legacy)
            XCTAssertEqual(page.vm.history.first?.displayText, "发给方任哲。")
        }
    }

    @MainActor
    func testReopenSavedCorrectionAndLearnWithoutRetyping() async throws {
        let revision = "我在 LinuxDo 讨论。"
        try await withPage(.history, prepare: { vm in
            var record = HistoryRecord(activeAppName: "Notes", scene: .general,
                rawText: "我在 Linux 度讨论。", finalText: "我在 Linux.do 讨论。",
                selectedStyle: .aiPolished, asrEngineLabel: "Test", asrLatencyMs: 1)
            record.revisedText = revision
            vm.store.appendHistory(record)
            vm.syncFromStore()
        }) { page in
            try await relearn(page)
            let saved = LexiconStore(dataDirectory: page.directory)
            XCTAssertEqual(saved.history.first?.displayText, revision)
            let term = try XCTUnwrap(saved.entries.first { $0.term == "LinuxDo" })
            XCTAssertEqual(Set(term.historyAliases ?? []), ["Linux.do", "Linux 度"])
            try await page.click(uiText("撤销学习"))
            XCTAssertFalse(page.vm.entries.contains { $0.term == "LinuxDo" })
            XCTAssertEqual(page.vm.history.first?.displayText, revision)
        }
    }

    @MainActor private func model() throws -> (AppViewModel, URL) {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("qingyu-test-\(UUID().uuidString)")
        addTeardownBlock { try? FileManager.default.removeItem(at: dir) }
        return (AppViewModel(dataDirectory: dir, enableSystemHooks: false, secretStore: InMemorySecretStore()), dir)
    }

    @MainActor func testDeletedPredictionCanBeRestored() throws {
        let (vm, _) = try model()
        let rules = vm.associations.map(\.id)
        let rule = try XCTUnwrap(vm.associations.first)
        vm.deleteAssociation(id: rule.id)
        XCTAssertFalse(vm.associations.contains { $0.id == rule.id })
        vm.undoLexiconAction()
        XCTAssertEqual(Set(vm.associations.map(\.id)), Set(rules))
    }

    @MainActor func testFailedSaveIsNotReportedAsDone() throws {
        let (vm, dir) = try model()
        vm.clearHistory()
        XCTAssertEqual(vm.statusBanner, uiText("已清空历史记录"))
        // A folder in the place of the file makes the save fail.
        let file = dir.appendingPathComponent("history.json")
        try? FileManager.default.removeItem(at: file)
        try FileManager.default.createDirectory(at: file.appendingPathComponent("x"), withIntermediateDirectories: true)
        vm.clearHistory()
        XCTAssertNotEqual(vm.statusBanner, uiText("已清空历史记录"))
    }

    @MainActor func testPolishIsOnlyReadyAfterATest() throws {
        let (vm, _) = try model()
        vm.selectRewritePreset("deepseek")
        let id = vm.settings.rewritePresetID
        vm.rewriteTestOutcome = RewriteTestOutcome(ok: true, latencyMs: 1, sampleInput: "")
        XCTAssertTrue(vm.saveLLMSecret("sk-new", for: id))
        XCTAssertNil(vm.rewriteTestOutcome, "the test was made with another key")
    }
}
