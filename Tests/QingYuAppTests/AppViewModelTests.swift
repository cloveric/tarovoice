import XCTest
import Darwin
import AppKit
import Carbon.HIToolbox
import QingYuCore
@testable import QingYuApp

final class AppViewModelTests: XCTestCase {
    @MainActor
    func testProjectInvitationUsesDistinctDaysAndIgnoresDemos() {
        func history(_ count: Int, days: Int) -> [HistoryRecord] {
            (0..<count).map { i in
                HistoryRecord(timestamp: Calendar.current.date(byAdding: .day, value: -(i % days), to: Date())!,
                              activeAppName: "Test", scene: .general, rawText: "", finalText: "",
                              selectedStyle: .raw, asrEngineLabel: "X-ASR", asrLatencyMs: 10)
            }
        }
        XCTAssertFalse(ProjectInvitation.eligible(history(9, days: 3)))
        XCTAssertFalse(ProjectInvitation.eligible(history(12, days: 2)))
        var records = history(10, days: 3)
        XCTAssertTrue(ProjectInvitation.eligible(records))
        records[0].engineLocation = .simulated
        XCTAssertFalse(ProjectInvitation.eligible(records))
        XCTAssertEqual(ProjectInvitation.repository.absoluteString, "https://github.com/cloveric/tarovoice")
    }

    @MainActor
    func testXASRPreviewIsTemporaryAndPreservesSurroundingText() async throws {
        let app = NSApplication.shared
        app.setActivationPolicy(.prohibited)
        let field = NSTextView(frame: NSRect(x: 0, y: 0, width: 360, height: 80))
        field.string = "前缀 🍐 后缀"
        field.setSelectedRange(NSRange(location: 6, length: 0))
        let selection = field.selectedRange()
        let panel = XASRInlinePreview.makePanel()
        defer { panel.close() }
        XCTAssertTrue(panel.ignoresMouseEvents)
        XCTAssertTrue(panel.styleMask.contains(.nonactivatingPanel))
        let label = try XCTUnwrap(panel.contentView as? NSTextField)
        let draft = XASRInlinePreview(target: nil, focus: nil) { label.stringValue = $0 }
        draft.update("时机")
        XCTAssertEqual(label.stringValue, "时机")
        draft.update("实机测试\nX-ASR")
        XCTAssertEqual(label.stringValue, "实机测试 X-ASR")
        draft.clear()
        XCTAssertTrue(label.stringValue.isEmpty)
        XCTAssertEqual(field.string, "前缀 🍐 后缀")
        XCTAssertEqual(field.selectedRange(), selection)

        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: dir) }
        let vm = AppViewModel(dataDirectory: dir, enableSystemHooks: false, secretStore: InMemorySecretStore())
        defer { vm.shutDown() }
        vm.settings.localQwenURL = LocalQwenASRClient.xasrAddress
        XCTAssertTrue(vm.canPreviewXASR)
        vm.settings.asrMode = .openai
        XCTAssertFalse(vm.canPreviewXASR)
        vm.settings.asrMode = .localQwenHTTP
        vm.settings.localQwenURL = LocalQwenASRClient.sharedAddress
        XCTAssertFalse(vm.canPreviewXASR)
        vm.engineHealth = EngineHealth(isHealthy: true, title: "X-ASR", detail: "")
        vm.engineHealth.isXASR = true
        XCTAssertTrue(vm.canPreviewXASR)
    }

    @MainActor
    func testXASRPreviewTracksCaretWithinFieldAcrossMonitors() {
        let screen = CGRect(x: -1440, y: 150, width: 1440, height: 900)
        let field = CGRect(x: -520, y: 300, width: 300, height: 40)
        func frame(_ x: CGFloat, _ y: CGFloat) -> CGRect? {
            XASRInlinePreview.frame(caret: CGRect(x: x, y: y, width: 0, height: 20), field: field,
                                    primaryTop: 900, screen: screen, width: 160, height: 24)
        }
        XCTAssertEqual(frame(-512, 310), CGRect(x: -512, y: 568, width: 160, height: 24))
        XCTAssertEqual(frame(-220, 310)?.maxX, -220)
        XCTAssertNil(frame(-580, 310))
        XCTAssertNil(frame(-480, 280))
    }

    @MainActor
    func testCustomShortcutRecordingCancelModeAndRoundTrip() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: dir) }
        let vm = AppViewModel(dataDirectory: dir, enableSystemHooks: false, secretStore: InMemorySecretStore())
        defer { vm.shutDown() }
        func send(_ code: Int, _ flags: NSEvent.ModifierFlags, _ type: NSEvent.EventType = .keyDown) throws {
            let key = try XCTUnwrap(NSEvent.keyEvent(with: type, location: .zero, modifierFlags: flags, timestamp: 1,
                windowNumber: 0, context: nil, characters: "", charactersIgnoringModifiers: "",
                isARepeat: false, keyCode: UInt16(code)))
            vm.recordShortcut(key)
        }
        let ctrl = NSEvent.ModifierFlags(rawValue: UInt(NX_DEVICERCTLKEYMASK)).union(.control)
        vm.selectHotkeyPreset(.rightOptionHold)
        vm.beginHotkeyCapture()
        try send(kVK_RightControl, ctrl, .flagsChanged)
        try send(kVK_RightControl, [], .flagsChanged)
        let right = try XCTUnwrap(vm.hotkeyDraft)
        XCTAssertEqual(right, CustomHotkey(key: 163, modifiers: 0, hold: true))
        vm.chooseCustomHotkey(right)
        XCTAssertEqual(LexiconStore(dataDirectory: dir).settings.activeHotkey, right)
        vm.beginHotkeyCapture()
        try send(kVK_Escape, [])
        XCTAssertFalse(vm.capturingHotkey)
        XCTAssertEqual(vm.settings.activeHotkey, right)
        vm.beginHotkeyCapture()
        try send(kVK_RightControl, ctrl, .flagsChanged)
        try send(kVK_ANSI_K, [.shift, .control])
        try send(kVK_RightControl, [], .flagsChanged)
        vm.changeShortcutHold(false)
        let combo = try XCTUnwrap(vm.hotkeyDraft)
        XCTAssertEqual(combo.title, "⌃⇧K")
        XCTAssertEqual(combo.carbonModifiers, UInt32(controlKey | shiftKey))
        vm.chooseCustomHotkey(combo)
        let reloaded = LexiconStore(dataDirectory: dir).settings
        XCTAssertEqual(reloaded.hotkeyMode, .toggle)
        XCTAssertEqual(reloaded.activeHotkey, combo)
        vm.selectHotkeyPreset(.rightControlDoubleTap)
        XCTAssertNil(vm.settings.activeHotkey)
        XCTAssertEqual(vm.settings.customHotkey, combo)
        XCTAssertEqual(Set(CustomHotkey.macKeys.values).count, CustomHotkey.macKeys.count)
        let invalid = #"{"customHotkey":{"key":0,"modifiers":2,"hold":true},"useCustomHotkey":true,"rewriteTriggerMode":"chars"}"#
        let decoded = try JSONDecoder().decode(AppSettings.self, from: Data(invalid.utf8))
        XCTAssertNil(decoded.activeHotkey)
        XCTAssertEqual(decoded.rewriteTriggerMode, .chars)
    }

    @MainActor
    func testCancelShortcutDoesNotSubmitOrAffectIdleInput() throws {
        var settings = try JSONDecoder().decode(AppSettings.self, from: Data("{}".utf8))
        XCTAssertEqual(settings.activeCancelHotkey, .escape)
        XCTAssertEqual(settings.activeCancelHotkey.title, "Esc")
        settings.cancelHotkey = settings.triggerBinding
        XCTAssertEqual(settings.activeCancelHotkey, .escape)
        settings.hotkeyPreset = .rightOptionHold
        XCTAssertEqual(settings.heldTriggerModifiers, 2)
        settings.useCustomHotkey = true
        settings.customHotkey = .init(key: 163, modifiers: 0, hold: true)
        XCTAssertEqual(settings.heldTriggerModifiers, 1)

        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: dir) }
        let vm = AppViewModel(dataDirectory: dir, enableSystemHooks: false, secretStore: InMemorySecretStore())
        defer { vm.shutDown() }
        let manager = HotkeyManager()
        var submissions = 0
        manager.onHoldEnd = { submissions += 1 }
        manager.handlePress(true, hold: true)
        vm.hudMode = .recording(appName: "test", scene: .general, location: .local)
        XCTAssertTrue(vm.canCancelDictation)
        manager.cancelHeldPress()
        vm.cancelDictationByKey()
        manager.handlePress(false, hold: true)
        XCTAssertEqual(submissions, 0)
        XCTAssertEqual(vm.hudMode, .hidden)
        XCTAssertFalse(vm.canCancelDictation)
        manager.handlePress(true, hold: true)
        manager.handlePress(false, hold: true)
        XCTAssertEqual(submissions, 1)
        vm.sandboxText = "keep"
        vm.hudMode = .transcribing(engineLabel: "test", location: .local)
        vm.cancelDictationByKey()
        XCTAssertEqual(vm.hudMode, .hidden)
        XCTAssertEqual(vm.sandboxText, "keep")
        XCTAssertTrue(vm.history.isEmpty)
    }

    @MainActor
    func testCarbonHoldReleaseAndRepeat() {
        let manager = HotkeyManager()
        var actions: [String] = []
        manager.onToggle = { actions.append("toggle") }
        manager.onHoldStart = { actions.append("down") }
        manager.onHoldEnd = { actions.append("up") }
        manager.handlePress(true, hold: false)
        manager.handlePress(true, hold: false)
        manager.handlePress(false, hold: false)
        XCTAssertEqual(actions, ["toggle"])
        manager.handlePress(true, hold: true)
        manager.handlePress(true, hold: true)
        manager.handlePress(false, hold: true)
        manager.handlePress(false, hold: true)
        manager.handlePress(true, hold: true)
        manager.unregisterAll()
        XCTAssertEqual(actions, ["toggle", "down", "up", "down", "up"])
    }

    @MainActor
    func testRightControlDoubleTapUsesCleanReleasesOnly() throws {
        let manager = HotkeyManager()
        var count = 0
        manager.onToggle = { count += 1 }
        func send(_ time: Double, _ down: Bool, code: Int = kVK_RightControl) throws {
            let flags = NSEvent.ModifierFlags(rawValue: UInt(NX_DEVICERCTLKEYMASK)).union(.control)
            let event = try XCTUnwrap(NSEvent.keyEvent(with: code == kVK_ANSI_C ? .keyDown : .flagsChanged,
                location: .zero, modifierFlags: down ? flags : [], timestamp: time, windowNumber: 0, context: nil,
                characters: "", charactersIgnoringModifiers: "", isARepeat: false, keyCode: UInt16(code)))
            manager.handleModifier(event, doubleTap: true)
        }
        try send(1, true); try send(1.06, false)
        try send(1.15, true)
        XCTAssertEqual(count, 0)
        try send(1.2, false)
        XCTAssertEqual(count, 1)
        try send(1.25, true); try send(1.32, false)
        try send(1.4, true); try send(1.41, true, code: kVK_ANSI_C); try send(1.45, false)
        try send(1.5, true); try send(1.56, false)
        try send(1.62, true); try send(2.01, false)
        try send(2.1, true); try send(2.14, false)
        manager.unregisterAll()
        try send(2.2, true); try send(2.23, false)
        try send(2.25, true, code: kVK_Control); try send(2.3, false, code: kVK_Control)
        try send(2.4, true); try send(2.45, false)
        try send(3.0, true); try send(3.05, false)
        XCTAssertEqual(count, 1)
        try send(3.2, true); try send(3.27, false)
        XCTAssertEqual(count, 2)
    }

    @MainActor
    func testRemotePasteGivesClientTimeBeforeRestoringClipboard() {
        XCTAssertEqual(TextInjector.restoreDelay(for: "com.apple.Terminal"), 1.5)
        XCTAssertEqual(TextInjector.restoreDelay(for: "com.microsoft.rdc.macos"), 1.5)
        XCTAssertEqual(TextInjector.restoreDelay(for: "com.apple.TextEdit"), 0.45)
    }

    @MainActor
    func testQuickEngineSelectionRoutesOnlyUnconfiguredProvidersToSettings() async throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: dir) }
        let memory = InMemorySecretStore()
        let vm = AppViewModel(dataDirectory: dir, enableSystemHooks: false, secretStore: memory)
        defer { vm.shutDown() }
        var setup: [ASREngineMode] = []
        for mode in ASREngineMode.cloudProviders {
            vm.selectQuickEngine(mode) { setup.append(vm.settings.asrMode) }
            XCTAssertFalse(vm.settings.isUploadConsented(for: mode))
            XCTAssertEqual(LexiconStore(dataDirectory: dir).settings.asrMode, mode)
        }
        XCTAssertEqual(setup, ASREngineMode.cloudProviders)
        vm.setUploadConsent(true, for: .aliyunQwen)
        try memory.save("mock", mode: .aliyunQwen, slot: .primary, storage: .keychain)
        vm.selectQuickEngine(.aliyunQwen) { XCTFail("Already configured") }
        XCTAssertEqual(vm.currentEngineLocation, .cloud)
        vm.selectQuickEngine(.localQwenHTTP) { XCTFail("Local selection should stay in the panel") }
        XCTAssertEqual(vm.currentEngineLocation, .local)
        XCTAssertTrue(vm.settings.isUploadConsented(for: .aliyunQwen))
        XCTAssertFalse(vm.settings.isUploadConsented(for: .googleGemini))
        XCTAssertEqual(LexiconStore(dataDirectory: dir).settings.asrMode, .localQwenHTTP)
    }

    @MainActor
    func testQuickEngineLoopbackPreservesDraftAndLauncher() async {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: dir) }
        let vm = AppViewModel(dataDirectory: dir, enableSystemHooks: false)
        defer { vm.shutDown() }
        vm.setLauncher(.expanded)
        vm.hudMode = .candidates(await vm.pipeline.buildSession(rawText: "明天开会"))
        vm.updateEditedText("明早十点开会")
        let draft = vm.hudMode
        vm.updateCloudConfig(for: .openAICompatibleCloud) { $0.endpoint = "http://127.0.0.1:8412/v1/audio/transcriptions" }
        vm.selectQuickEngine(.openAICompatibleCloud) { XCTFail("Loopback requires no key") }
        XCTAssertEqual(vm.currentEngineLocation, .local)
        XCTAssertEqual(vm.hudMode, draft)
        XCTAssertEqual(vm.launcher, .expanded)
        XCTAssertFalse(vm.settings.allowExternalAudioUpload)
    }

    func testStableReleaseComparisonAndLocalSetup() throws {
        let next = try JSONDecoder().decode(ReleaseNotice.self, from: Data(
            #"{"tag_name":"v0.10.0","prerelease":false,"draft":false,"body":null}"#.utf8))
        XCTAssertTrue(next.isNewer(than: "0.9.9"))
        XCTAssertFalse(next.isNewer(than: "0.10.0"))
        XCTAssertFalse(next.isNewer(than: "1.0.0"))
        XCTAssertFalse(ReleaseNotice(tag_name: "v2.0.0", prerelease: true, draft: false, body: nil).isNewer(than: "1.0.0"))
        XCTAssertFalse(ReleaseNotice(tag_name: "v2.0.0", prerelease: false, draft: true, body: nil).isNewer(than: "1.0.0"))
        for tag in ["1.0", "1..2", "1.0.0-beta", "-1.0.0", "1.0.1.0"] {
            XCTAssertNil(ReleaseNotice.version(tag))
        }
        XCTAssertTrue(LocalSetup.prompt.contains(LocalSetup.guideURL.absoluteString))
        XCTAssertLessThan(LocalSetup.prompt.count, 100)

        let sums = """
        40ed1a77e2d818e54c5bed660dd444637af8d3fe034526b44a7fa81cecc2528d  QingYu-v0.6.2-arm64.dmg
        E6C8A7B5E8C1FF38DDE5ACFDB7BA733387552B1A1B453FFD314DF74D0DDA2291 *./QingYu-v0.6.2-win-x64-setup.exe
        not-a-hash  broken.dmg
        """
        XCTAssertEqual(
            ReleaseNotice.parseSHA256Sums(sums, filename: "QingYu-v0.6.2-arm64.dmg"),
            "40ed1a77e2d818e54c5bed660dd444637af8d3fe034526b44a7fa81cecc2528d"
        )
        XCTAssertEqual(
            ReleaseNotice.parseSHA256Sums(sums, filename: "qingyu-v0.6.2-win-x64-setup.exe"),
            "e6c8a7b5e8c1ff38dde5acfdb7ba733387552b1a1b453ffd314df74d0dda2291"
        )
        XCTAssertNil(ReleaseNotice.parseSHA256Sums(sums, filename: "broken.dmg"))
        XCTAssertNil(ReleaseNotice.parseSHA256Sums(sums, filename: "missing.dmg"))

        let withAssets = ReleaseNotice(
            tag_name: "v0.7.0",
            prerelease: false,
            draft: false,
            body: nil,
            assets: [
                ReleaseAsset(name: "QingYu-v0.7.0-win-x64-setup.exe", browser_download_url: "https://example.com/setup.exe", size: 100),
                ReleaseAsset(name: "QingYu-v0.7.0-arm64.dmg", browser_download_url: "https://example.com/arm64.dmg", size: 200),
                ReleaseAsset(name: "SHA256SUMS.txt", browser_download_url: "https://example.com/SHA256SUMS.txt", size: 50),
            ]
        )
        XCTAssertEqual(withAssets.preferredMacAsset?.name, "QingYu-v0.7.0-arm64.dmg")
        XCTAssertEqual(withAssets.checksumsAsset?.name, "SHA256SUMS.txt")
    }

    @MainActor
    func testWelcomeShortcutOrderAndSelectionPersist() {
        XCTAssertEqual(OnboardingView.shortcuts.first, .rightOptionHold)
        XCTAssertEqual(Set(OnboardingView.shortcuts), Set(HotkeyPreset.allCases))
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: dir) }
        let vm = AppViewModel(dataDirectory: dir, enableSystemHooks: false)
        defer { vm.shutDown() }
        vm.selectHotkeyPreset(.rightOptionHold)
        vm.completeOnboarding()
        let saved = LexiconStore(dataDirectory: dir).settings
        XCTAssertTrue(saved.hasCompletedOnboarding)
        XCTAssertEqual(saved.hotkeyPreset, .rightOptionHold)
        XCTAssertEqual(saved.hotkeyMode, .pushToTalk)
        XCTAssertEqual(saved.commitStyle, .directWithUndo)
    }

    @MainActor
    func testVocabularyRoundTripAndLiveAssociation() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: dir) }
        let vm = AppViewModel(dataDirectory: dir, enableSystemHooks: false)
        defer { vm.shutDown() }
        let term = "清语词库验收"
        let preview = vm.store.previewImport("清雨词库验收 -> \(term)")
        vm.applyImportPreview(preview, skipConflicts: true, mergeExisting: true)
        let entry = try XCTUnwrap(vm.entries.first { $0.term == term })
        vm.toggleEntryPinned(id: entry.id)
        vm.toggleEntryEnabled(id: entry.id)
        vm.deleteEntry(id: entry.id)
        vm.undoLexiconAction()
        let rule = AssociationRule(trigger: "年末例会", suggestion: "请带好笔记本", weight: 99)
        vm.sandboxText = rule.trigger
        vm.saveAssociation(rule)
        let item = try XCTUnwrap(vm.sandboxLiveAssociations.first { $0.displayText.contains(rule.suggestion) })
        vm.applySandboxLiveAssociation(item)
        XCTAssertTrue(vm.sandboxText.hasSuffix(rule.suggestion))
        let restored = LexiconStore(dataDirectory: dir.appendingPathComponent("restore"), seedIfEmpty: false)
        _ = try restored.importJSONData(vm.store.exportJSONData())
        let copy = try XCTUnwrap(restored.entries.first { $0.term == term })
        XCTAssertTrue(copy.pinned)
        XCTAssertFalse(copy.enabled)
        XCTAssertEqual(copy.aliases, ["清雨词库验收"])
        XCTAssertTrue(restored.associations.contains { $0.trigger == rule.trigger && $0.suggestion == rule.suggestion })
    }

    @MainActor
    func testEngineBadgeFollowsActiveSessionUntilDismissal() async {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: dir) }
        let vm = AppViewModel(dataDirectory: dir, enableSystemHooks: false)
        defer { vm.shutDown() }
        vm.settings.asrMode = .aliyunQwen
        XCTAssertEqual(vm.currentEngineLocation, .cloud)
        vm.hudMode = .recording(appName: "终端", scene: .coding, location: .local)
        XCTAssertEqual(vm.currentEngineLocation, .local)
        vm.hudMode = .transcribing(engineLabel: "本机千问", location: .local)
        XCTAssertEqual(vm.currentEngineLocation, .local)
        XCTAssertTrue(vm.engineStatusLine.contains("本机千问"))
        vm.dismissHUD()
        XCTAssertEqual(vm.currentEngineLocation, .cloud)
    }

    @MainActor
    func testSandboxAudioDisplaysOriginalAndKeepsLaterTyping() async {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: dir) }
        let vm = AppViewModel(dataDirectory: dir, enableSystemHooks: false)
        defer { vm.shutDown() }
        let session = await vm.pipeline.buildSession(rawText: "嗯，明天开会。")
        vm.sandboxRawInput = "上一次的原文"
        vm.finishAudioSession(session, inSandbox: true, rawInputAtStart: vm.sandboxRawInput)
        XCTAssertEqual(vm.sandboxRawInput, session.rawText)
        XCTAssertEqual(vm.sandboxText, session.editedText)
        vm.dismissHUD()
        vm.settings.commitStyle = .candidateBar
        vm.sandboxRawInput = "识别中手动输入"
        vm.finishAudioSession(session, inSandbox: true, rawInputAtStart: "先前内容")
        XCTAssertEqual(vm.sandboxRawInput, "识别中手动输入")
        XCTAssertEqual(vm.hudMode, .candidates(session))
    }

    /// The large text size is gone. Settings that still name it are read as before, and it is not written again.
    @MainActor
    func testCommitPreferenceSurvivesTheOldTextSize() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: dir) }
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let file = dir.appendingPathComponent("settings.json")
        try Data(#"{"prefersLargeText":true,"commitStyle":"candidateBar"}"#.utf8).write(to: file)
        let vm = AppViewModel(dataDirectory: dir, enableSystemHooks: false)
        defer { vm.shutDown() }
        XCTAssertEqual(vm.settings.commitStyle, .candidateBar)
        vm.settings.restoreClipboard.toggle()
        vm.persistSettings()
        XCTAssertEqual(LexiconStore(dataDirectory: dir).settings.commitStyle, .candidateBar)
        XCTAssertFalse(try String(contentsOf: file, encoding: .utf8).contains("prefersLargeText"))
        XCTAssertEqual(try JSONDecoder().decode(AppSettings.self, from: Data("{}".utf8)).commitStyle, .directWithUndo)
    }

    @MainActor
    func testFloatingLauncherPreservesDraftAndCollapsesAfterDismissal() async {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: dir) }
        let vm = AppViewModel(dataDirectory: dir, enableSystemHooks: false)
        defer { vm.shutDown() }
        XCTAssertEqual(vm.launcher, .closed)
        vm.setLauncher(.compact)
        vm.hudMode = .candidates(await vm.pipeline.buildSession(rawText: "暂存文字"))
        vm.updateEditedText("手工编辑后")
        let draft = vm.hudMode
        vm.setLauncher(.expanded)
        XCTAssertEqual(vm.hudMode, draft)
        vm.setLauncher(.closed)
        XCTAssertEqual(vm.hudMode, draft)
        vm.setLauncher(.expanded)
        vm.dismissHUD()
        XCTAssertEqual(vm.launcher, .compact)
        XCTAssertEqual(vm.hudMode, .hidden)
        XCTAssertTrue(vm.history.isEmpty)
        vm.setLauncher(.closed)
        vm.dismissHUD()
        XCTAssertEqual(vm.launcher, .closed)
    }

    @MainActor
    func testManualDraftSurvivesUndo() async throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: dir) }
        let vm = AppViewModel(dataDirectory: dir, enableSystemHooks: false)
        let session = await vm.pipeline.buildSession(rawText: "嗯，我们用 Git Hub。")
        vm.hudMode = .candidates(session)
        vm.updateEditedText("我们用 GitHub。补充说明")
        vm.toggleEdit(id: try XCTUnwrap(session.edits.first { $0.kind == .aliasCorrection }).id)
        guard case .candidates(let edited) = vm.hudMode else { return XCTFail() }
        XCTAssertEqual(edited.editedText, "我们用 Git Hub。补充说明")
        XCTAssertTrue(edited.hasManualEdits)
        XCTAssertTrue(edited.appliedReplacements.isEmpty)
        vm.toggleEdit(id: try XCTUnwrap(session.edits.first { $0.kind == .fillerRemoval }).id)
        guard case .candidates(let twice) = vm.hudMode else { return XCTFail() }
        XCTAssertEqual(twice.editedText, "嗯，我们用 Git Hub。补充说明")
        vm.shutDown()
    }

    @MainActor
    func testCancelledSimulationDoesNotReviveAndResetUndoRestoresRules() async throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: dir) }
        let vm = AppViewModel(dataDirectory: dir, enableSystemHooks: false)
        vm.simulateRawText("已取消")
        vm.dismissHUD()
        await Task.yield()
        XCTAssertEqual(vm.hudMode, .hidden)
        vm.store.replaceAssociations([])
        vm.resetDefaultLexicon()
        XCTAssertFalse(vm.associations.isEmpty)
        vm.undoLexiconAction()
        XCTAssertTrue(vm.associations.isEmpty)
        vm.shutDown()
    }

    @MainActor
    func testOverlappingEditDoesNotSilentlyToggleOrChangeText() async throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: dir) }
        let vm = AppViewModel(dataDirectory: dir, enableSystemHooks: false)
        let session = await vm.pipeline.buildSession(rawText: "用 Git Hub。")
        vm.hudMode = .candidates(session)
        vm.updateEditedText("改用 GitLab。")
        let before = vm.hudMode
        vm.toggleEdit(id: try XCTUnwrap(session.edits.first { $0.kind == .aliasCorrection }).id)
        XCTAssertEqual(vm.hudMode, before)
        XCTAssertNotNil(vm.candidateWarning)
        vm.shutDown()
    }

    @MainActor
    func testSandboxUndoProtectsLaterTypingAndPrivateHistory() async {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: dir) }
        let vm = AppViewModel(dataDirectory: dir, enableSystemHooks: false)
        let session = await vm.pipeline.buildSession(rawText: "私密测试", activeBundleID: "com.apple.Terminal")
        vm.hudMode = .candidates(session)
        vm.isFloatingPanelVisible = true
        vm.commitCurrentResult()
        XCTAssertEqual(vm.sandboxText, "私密测试")
        XCTAssertTrue(vm.history.isEmpty)
        vm.sandboxText.append("后续输入")
        vm.undoLastCommit()
        XCTAssertEqual(vm.sandboxText, "私密测试后续输入")
        vm.shutDown()
    }

    @MainActor
    func testLatestSimulationWinsWithNoHooksOrExternalCalls() async throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: dir) }
        let vm = AppViewModel(dataDirectory: dir, enableSystemHooks: false)
        vm.settings.commitStyle = .candidateBar
        vm.simulateRawText("第一条")
        vm.simulateRawText("第二条")
        for _ in 0..<100 where vm.hudMode == .hidden {
            try await Task.sleep(nanoseconds: 5_000_000)
        }
        guard case .candidates(let session) = vm.hudMode else { return XCTFail() }
        XCTAssertEqual(session.rawText, "第二条")
        vm.switchCandidateScene(to: .notes)
        vm.dismissHUD()
        await Task.yield()
        XCTAssertEqual(vm.hudMode, .hidden)
        vm.shutDown()
    }

    @MainActor
    func testCloudSecretNeverPersistsToSettingsJSONAndOnboardingCompletes() async throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: dir) }
        let mem = InMemorySecretStore()
        let vm = AppViewModel(dataDirectory: dir, enableSystemHooks: false, secretStore: mem)
        XCTAssertFalse(vm.settings.hasCompletedOnboarding)
        vm.selectASRProvider(.aliyunQwen)
        vm.setUploadConsent(true, for: .aliyunQwen)
        let fakeSecret = "demo-never-write-to-disk-98765"
        XCTAssertTrue(vm.saveSecret(fakeSecret, for: .aliyunQwen))
        XCTAssertTrue(vm.hasConfiguredSecret(for: .aliyunQwen))
        XCTAssertFalse(vm.hasConfiguredSecret(for: .googleGemini))
        XCTAssertTrue(vm.isProviderQuickReady(.aliyunQwen))
        XCTAssertFalse(vm.isProviderQuickReady(.googleGemini))

        let settingsData = try Data(contentsOf: dir.appendingPathComponent("settings.json"))
        let settingsText = String(decoding: settingsData, as: UTF8.self)
        XCTAssertFalse(settingsText.contains(fakeSecret), "API key must never be serialized into settings.json")

        vm.clearSecret(for: .aliyunQwen)
        XCTAssertFalse(vm.hasConfiguredSecret(for: .aliyunQwen))

        vm.completeOnboarding()
        XCTAssertTrue(vm.settings.hasCompletedOnboarding)
        let reloaded = AppViewModel(dataDirectory: dir, enableSystemHooks: false, secretStore: mem)
        XCTAssertTrue(reloaded.settings.hasCompletedOnboarding)
        vm.shutDown()
        reloaded.shutDown()
    }

    func testRecordingDestinationCannotSwitchCloudProvidersOrEndpoints() {
        var s = AppSettings()
        s.asrMode = .aliyunQwen
        let origin = AudioDestination(settings: s, location: .cloud)
        XCTAssertTrue(origin.permits(origin))
        s.asrMode = .openAICompatibleCloud
        let custom = AudioDestination(settings: s, location: .cloud)
        XCTAssertFalse(origin.permits(custom))
        var cfg = s.cloudConfig(for: s.asrMode)
        cfg.endpoint = "https://second.invalid/audio"
        s.setCloudConfig(cfg, for: s.asrMode)
        XCTAssertFalse(custom.permits(AudioDestination(settings: s, location: .cloud)))
        let local = AudioDestination(settings: s, location: .local)
        XCTAssertTrue(origin.permits(local))
        XCTAssertFalse(local.permits(origin))
    }

    @MainActor
    func testCustomCredentialDoesNotFollowEndpointChanges() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: dir) }
        let vm = AppViewModel(dataDirectory: dir, enableSystemHooks: false, secretStore: InMemorySecretStore())
        defer { vm.shutDown() }
        let mode = ASREngineMode.openAICompatibleCloud
        vm.selectASRProvider(mode)
        vm.setUploadConsent(true, for: mode)
        XCTAssertTrue(vm.saveSecret("unit-test-only", for: mode))
        XCTAssertTrue(vm.isProviderQuickReady(mode))
        vm.updateCloudConfig(for: mode) { $0.endpoint = "https://second.invalid/audio" }
        XCTAssertFalse(vm.settings.isUploadConsented(for: mode))
        XCTAssertTrue(vm.cloudConfig(for: mode).apiKeyEnvVar.isEmpty)
        vm.setUploadConsent(true, for: mode)
        XCTAssertFalse(vm.hasConfiguredSecret(for: mode))
        XCTAssertFalse(vm.isProviderQuickReady(mode))
        vm.updateCloudConfig(for: mode) { $0.endpoint = "https://second.invalid/audio?key=bad" }
        XCTAssertEqual(vm.cloudConfig(for: mode).endpoint, "https://second.invalid/audio")
        let json = try String(contentsOf: dir.appendingPathComponent("settings.json"), encoding: .utf8)
        XCTAssertFalse(json.contains("?key=bad"))
        XCTAssertFalse(json.contains("unit-test-only"))
    }

    @MainActor
    func testPolishEndpointChangeResetsGrantAndEnvironmentKeyName() {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: dir) }
        let vm = AppViewModel(dataDirectory: dir, enableSystemHooks: false, secretStore: InMemorySecretStore())
        defer { vm.shutDown() }
        vm.settings.allowExternalTextPolish = true
        vm.persistSettings()
        vm.settings.remoteLLMEndpoint = "https://other.invalid/v1/chat/completions"
        vm.persistSettings()
        XCTAssertFalse(vm.store.settings.allowExternalTextPolish)
        XCTAssertTrue(vm.store.settings.remoteLLMKeyEnvVar.isEmpty)
        vm.settings.remoteLLMEndpoint += "?key=bad"
        vm.persistSettings()
        XCTAssertEqual(vm.settings.remoteLLMEndpoint, "https://other.invalid/v1/chat/completions")
    }

    @MainActor
    func testDirectInsertIsDefaultAndHotkeyPresetSyncsMode() async throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: dir) }
        let vm = AppViewModel(dataDirectory: dir, enableSystemHooks: false, secretStore: InMemorySecretStore())
        defer { vm.shutDown() }

        XCTAssertEqual(vm.settings.commitStyle, .directWithUndo)
        XCTAssertEqual(vm.settings.hotkeyPreset, .optionSpace)
        XCTAssertEqual(vm.settings.hotkeyMode, .toggle)

        vm.selectHotkeyPreset(.rightOptionHold)
        XCTAssertEqual(vm.settings.hotkeyMode, .pushToTalk)
        vm.selectHotkeyPreset(.rightControlDoubleTap)
        let saved = LexiconStore(dataDirectory: dir).settings
        XCTAssertEqual(saved.hotkeyPreset, .rightControlDoubleTap)
        XCTAssertEqual(saved.hotkeyMode, .toggle)
        vm.selectHotkeyPreset(.controlShiftSpace)
        XCTAssertEqual(vm.settings.hotkeyMode, .toggle)

        vm.simulateRawText("明天下午三点开会。")
        for _ in 0..<100 where vm.sandboxText.isEmpty {
            try await Task.sleep(nanoseconds: 5_000_000)
        }
        XCTAssertEqual(vm.sandboxText, "明天下午三点开会。")
    }

    @MainActor
    func testPreviewDoesNotInsertOrRecordHistoryInDirectMode() async throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: dir) }
        let vm = AppViewModel(dataDirectory: dir, enableSystemHooks: false)
        defer { vm.shutDown() }
        vm.sandboxText = "已有内容"
        vm.simulateRawText("默认样例", showPanel: true, previewOnly: true)
        for _ in 0..<100 where vm.hudMode == .hidden { try await Task.sleep(nanoseconds: 5_000_000) }
        guard case .candidates = vm.hudMode else { return XCTFail("Expected an editable preview") }
        vm.updateEditedText(" \n ")
        vm.commitCurrentResult()
        XCTAssertEqual(vm.sandboxText, "已有内容")
        XCTAssertTrue(vm.history.isEmpty)
    }

    func testLegacyShortcutIsNormalizedWithoutChangingTheSavedCommitStyle() throws {
        let json = #"{"hotkeyPreset":"rightOptionHold","hotkeyMode":"toggle","commitStyle":"candidateBar"}"#
        let settings = try JSONDecoder().decode(AppSettings.self, from: Data(json.utf8))
        XCTAssertEqual(settings.hotkeyMode, .pushToTalk)
        XCTAssertEqual(settings.commitStyle, .candidateBar)
    }

    @MainActor
    func testDirectInsertHonorsPrivateTargetsAndInitialConfirmation() {
        func allowed(_ start: CommitStyle, _ current: CommitStyle, isPrivate: Bool = false, secure: Bool = false) -> Bool {
            AppViewModel.allowsDirectInsert(current: current, atStart: start, privateApp: isPrivate, secureField: secure)
        }
        XCTAssertTrue(allowed(.directWithUndo, .directWithUndo))
        XCTAssertFalse(allowed(.directWithUndo, .directWithUndo, isPrivate: true))
        XCTAssertFalse(allowed(.directWithUndo, .directWithUndo, secure: true))
        XCTAssertFalse(allowed(.candidateBar, .directWithUndo))
        XCTAssertFalse(allowed(.directWithUndo, .candidateBar))
    }

    @MainActor
    func testUndoRequiresExpectedUTF16CaretAndNoSelection() {
        let before = CFRange(location: 3, length: 2)
        let count = "中🐦".utf16.count
        func check(_ offset: Int, selection: Int = 0) -> Bool {
            TextInjector.caretMatchesPaste(before: before, current: CFRange(location: offset, length: selection),
                                            utf16Count: count)
        }
        XCTAssertTrue(check(6))
        XCTAssertFalse(check(7))
        XCTAssertFalse(check(3))
        XCTAssertFalse(check(6, selection: 1))
    }

    @MainActor
    func testDirectPolishTimeoutAndCancelPreservation() async throws {
        // Bind a tiny local server that sleeps 4 s before answering (P0-1 & P1-1).
        let fd = Darwin.socket(AF_INET, SOCK_STREAM, 0)
        XCTAssertGreaterThanOrEqual(fd, 0)
        var yes: Int32 = 1
        setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &yes, socklen_t(MemoryLayout<Int32>.size))
        var addr = sockaddr_in()
        addr.sin_len = UInt8(MemoryLayout<sockaddr_in>.size)
        addr.sin_family = sa_family_t(AF_INET)
        addr.sin_addr.s_addr = inet_addr("127.0.0.1")
        addr.sin_port = 0
        let rc = withUnsafePointer(to: &addr) {
            $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
                Darwin.bind(fd, $0, socklen_t(MemoryLayout<sockaddr_in>.size))
            }
        }
        XCTAssertEqual(rc, 0)
        XCTAssertEqual(Darwin.listen(fd, 8), 0)
        var bound = sockaddr_in()
        var len = socklen_t(MemoryLayout<sockaddr_in>.size)
        _ = withUnsafeMutablePointer(to: &bound) {
            $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
                getsockname(fd, $0, &len)
            }
        }
        let port = UInt16(bigEndian: bound.sin_port)
        defer { Darwin.close(fd) }
        Thread.detachNewThread {
            while true {
                var caddr = sockaddr_in()
                var clen = socklen_t(MemoryLayout<sockaddr_in>.size)
                let cfd = withUnsafeMutablePointer(to: &caddr) {
                    $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
                        Darwin.accept(fd, $0, &clen)
                    }
                }
                if cfd < 0 { break }
                Thread.detachNewThread {
                    var buf = [UInt8](repeating: 0, count: 4096)
                    _ = Darwin.recv(cfd, &buf, buf.count, 0)
                    usleep(4_000_000)
                    Darwin.close(cfd)
                }
            }
        }

        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("qingyu-vm-polish-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: dir) }
        let vm = AppViewModel(dataDirectory: dir, enableSystemHooks: false)
        defer { vm.shutDown() }
        vm.settings.selectRewritePreset("custom")
        var cfg = vm.settings.rewriteConfig(for: "custom")
        cfg.endpoint = "http://127.0.0.1:\(port)/v1/chat/completions"
        cfg.model = "local-slow"
        vm.settings.setRewriteConfig(cfg, for: "custom")
        vm.settings.aiPolishEnabled = true
        vm.settings.rewriteMinChars = 1
        vm.settings.rewriteDirectTimeoutSeconds = 0.5
        vm.settings.commitStyle = .directWithUndo
        vm.persistSettings()

        // 1. P0-1: Direct-insert timeout fires near 0.5 s instead of waiting 4 s.
        let t0 = Date()
        vm.simulateRawText("测试直出超时机制", scene: .general, showPanel: false, previewOnly: false)
        while vm.sandboxText.isEmpty && Date().timeIntervalSince(t0) < 2.5 {
            try await Task.sleep(nanoseconds: 40_000_000)
        }
        let elapsed = Date().timeIntervalSince(t0)
        XCTAssertTrue(vm.sandboxText.contains("测试直出超时机制"), "Expected rule text committed on timeout")
        XCTAssertLessThan(elapsed, 2.0, "Direct polish timeout should fire near 0.5 s, took \(elapsed) s")

        // 2. P1-1: Cancelling during "AI 润色中…" commits rule text instead of dropping it.
        vm.dismissHUD()
        vm.sandboxText = ""
        vm.settings.rewriteDirectTimeoutSeconds = 5.0
        vm.persistSettings()
        vm.simulateRawText("取消润色不能丢字", scene: .general, showPanel: false, previewOnly: false)
        let waitStart = Date()
        while Date().timeIntervalSince(waitStart) < 1.5 {
            if case .transcribing = vm.hudMode { break }
            try await Task.sleep(nanoseconds: 20_000_000)
        }
        vm.dismissHUD()
        XCTAssertTrue(vm.sandboxText.contains("取消润色不能丢字"), "Cancelling during pending direct polish must commit rule text")
        XCTAssertTrue(vm.history.contains { $0.finalText.contains("取消润色不能丢字") })

        // The explicit dictation shortcut must discard even the rule fallback.
        vm.sandboxText = ""
        let count = vm.history.count
        vm.simulateRawText("整段取消不应上屏", scene: .general, showPanel: false, previewOnly: false)
        for _ in 0..<75 where !vm.canCancelDictation { try await Task.sleep(for: .milliseconds(20)) }
        XCTAssertTrue(vm.canCancelDictation)
        vm.cancelDictationByKey()
        try await Task.sleep(for: .milliseconds(100))
        XCTAssertEqual(vm.hudMode, .hidden)
        XCTAssertEqual(vm.history.count, count)
        XCTAssertEqual(vm.sandboxText, "")

        // 3. P1-6: Undoing an LLM rewrite edit marks polishRejected and resets primaryStyle.
        let polishedSession = await vm.pipeline.buildRuleSession(
            rawText: "那个，预算大概十五万左右。",
            sceneOverride: .general,
            externalPolishedText: "预算约 15 万元。"
        )
        XCTAssertEqual(polishedSession.primaryStyle, .aiPolished)
        vm.hudMode = .candidates(polishedSession)
        if let llmEdit = polishedSession.edits.first(where: { $0.kind == .llmRewrite }) {
            vm.toggleEdit(id: llmEdit.id)
            if case .candidates(let after) = vm.hudMode {
                XCTAssertTrue(after.polishRejected)
                XCTAssertNotEqual(after.primaryStyle, .aiPolished)
            } else {
                XCTFail("Expected candidates HUD mode")
            }
            // Re-enabling restores aiPolished and preset engine label.
            vm.toggleEdit(id: llmEdit.id)
            if case .candidates(let restored) = vm.hudMode {
                XCTAssertFalse(restored.polishRejected)
                XCTAssertEqual(restored.primaryStyle, .aiPolished)
                XCTAssertEqual(restored.rewriteEngineLabel, vm.settings.activeRewritePreset.localizedShortTitle)
            } else {
                XCTFail("Expected candidates HUD mode")
            }
        } else {
            XCTFail("Expected llmRewrite edit")
        }
    }
}
