import XCTest
import AppKit
import Carbon.HIToolbox
import Darwin
import QingYuCore
@testable import QingYuApp

@MainActor
final class ActionShortcutTests: XCTestCase {
    /// Loopback server that records each request body and answers with a fixed reply.
    private final class Service: @unchecked Sendable {
        let port: UInt16
        private let fd: Int32
        private let lock = NSLock()
        private var bodies: [String] = []
        var requests: [String] { lock.withLock { bodies } }

        init(status: Int = 200, type: String = "text/plain", body: String, delay: Double = 0) {
            let listener = Darwin.socket(AF_INET, SOCK_STREAM, 0)
            fd = listener
            var address = sockaddr_in()
            var length = socklen_t(MemoryLayout<sockaddr_in>.size)
            address.sin_len = UInt8(length)
            address.sin_family = sa_family_t(AF_INET)
            address.sin_addr.s_addr = inet_addr("127.0.0.1")
            _ = withUnsafeMutablePointer(to: &address) {
                $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
                    Darwin.bind(listener, $0, length) + Darwin.listen(listener, 16) + getsockname(listener, $0, &length)
                }
            }
            port = UInt16(bigEndian: address.sin_port)
            let reply = Array(("HTTP/1.1 \(status) X\r\nContent-Type: \(type); charset=utf-8\r\n"
                + "Content-Length: \(body.utf8.count)\r\nConnection: close\r\n\r\n\(body)").utf8)
            Thread.detachNewThread { [weak self] in
                while case let client = Darwin.accept(listener, nil, nil), client >= 0 {
                    var on: Int32 = 1
                    setsockopt(client, SOL_SOCKET, SO_NOSIGPIPE, &on, socklen_t(MemoryLayout<Int32>.size))
                    Thread.detachNewThread {
                        var request = Data(), buffer = [UInt8](repeating: 0, count: 65_536)
                        while !Self.complete(request), case let n = Darwin.recv(client, &buffer, buffer.count, 0), n > 0 {
                            request.append(contentsOf: buffer[..<n])
                        }
                        self?.lock.withLock { self?.bodies.append(String(decoding: request, as: UTF8.self)) }
                        Thread.sleep(forTimeInterval: delay)
                        _ = Darwin.send(client, reply, reply.count, 0)
                        Darwin.close(client)
                    }
                }
            }
        }
        deinit { Darwin.close(fd) }

        private static func complete(_ request: Data) -> Bool {
            guard let split = request.range(of: Data("\r\n\r\n".utf8)) else { return false }
            let head = String(decoding: request[..<split.lowerBound], as: UTF8.self).lowercased()
            let length = head.components(separatedBy: "content-length: ").dropFirst().first
                .flatMap { Int($0.prefix { $0.isNumber }) } ?? 0
            return request.count - split.upperBound >= length
        }

        static func chat(_ text: String, status: Int = 200, delay: Double = 0) -> Service {
            let body = try! JSONSerialization.data(withJSONObject: ["choices": [["message": ["content": text], "finish_reason": "stop"]]])
            return Service(status: status, type: "application/json", body: String(decoding: body, as: UTF8.self), delay: delay)
        }
    }

    private var services: [Service] = [] // They stop listening when released.

    private func folder() throws -> URL {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("qingyu-test-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        addTeardownBlock { try? FileManager.default.removeItem(at: dir) }
        return dir
    }

    private func model(_ dir: URL, speech: Service, language: Service?) -> AppViewModel {
        services += [speech, language].compactMap { $0 }
        let vm = AppViewModel(dataDirectory: dir.appendingPathComponent("data"), enableSystemHooks: false,
                              secretStore: InMemorySecretStore())
        vm.settings.localQwenURL = "http://127.0.0.1:\(speech.port)"
        vm.settings.selectRewritePreset("custom")
        if let language {
            var config = vm.settings.rewriteConfig(for: "custom")
            config.endpoint = "http://127.0.0.1:\(language.port)/v1/chat/completions"
            config.model = "test"
            vm.settings.setRewriteConfig(config, for: "custom")
        }
        vm.settings.commitStyle = .directWithUndo
        vm.persistSettings()
        return vm
    }

    /// Everything the shortcut does except open the microphone.
    private func dictate(_ vm: AppViewModel, in dir: URL, _ action: DictationAction?, target: FocusTarget? = nil) throws {
        vm.startRecording(inSandbox: true, action: action)
        vm.dismissHUD()
        let url = dir.appendingPathComponent("rec-\(UUID().uuidString).wav")
        try Data(repeating: 0, count: 32_044).write(to: url)
        vm.transcribeRecording((url, 1000), target: target, inSandbox: target == nil)
    }

    private func wait(for vm: AppViewModel, _ condition: () -> Bool) async {
        let start = Date()
        while !condition(), Date().timeIntervalSince(start) < 4 { try? await Task.sleep(for: .milliseconds(20)) }
        XCTAssertTrue(condition(), "timed out in \(vm.hudMode)")
    }

    private func candidate(_ vm: AppViewModel) -> CandidateSession? {
        if case .candidates(let session) = vm.hudMode { session } else { nil }
    }

    func testWindowContextDoesNotChangeRecognitionOrPolishRequests() async throws {
        let dir = try folder()
        let raw = "请发给林晨宇。"
        let speech = Service(body: raw), language = Service.chat(raw)
        let vm = model(dir, speech: speech, language: language)
        let previous = CommonWords.shared
        AppViewModel.installCommonWords()
        defer { vm.shutDown(); CommonWords.install(previous) }
        let entries = ["林辰宇", "林晨雨"].map { LexiconEntry(term: $0, category: .custom) }
        vm.store.replaceEntries(entries)
        vm.settings.aiPolishEnabled = true
        vm.settings.rewriteTriggerMode = .always
        vm.settings.rewriteDirectTimeoutSeconds = 3
        let marker = "WindowTextMustNotLeave"
        let url = dir.appendingPathComponent("same.wav")
        for name in ["", "林辰宇", "林晨雨"] {
            vm.settings.useWindowContext = !name.isEmpty
            vm.persistSettings()
            vm.sandboxText = ""
            let context = SpellingContext(entries: entries, preceding: marker + name)
            try Data(repeating: 0, count: 32_044).write(to: url)
            vm.transcribeRecording((url, 1000), target: nil, inSandbox: true, spellingContext: context)
            await wait(for: vm) { !vm.sandboxText.isEmpty }
            XCTAssertEqual(vm.sandboxText, name.isEmpty ? raw : "请发给\(name)。")
            XCTAssertFalse(vm.lastPolishFailed)
        }
        XCTAssertEqual(speech.requests.count, 3)
        XCTAssertEqual(language.requests.count, 3)
        XCTAssertFalse((speech.requests + language.requests).contains { $0.contains(marker) })
        let messages = try language.requests.map { request -> Data in
            let body = try XCTUnwrap(request.components(separatedBy: "\r\n\r\n").last)
            let object = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(body.utf8)) as? [String: Any])
            return try JSONSerialization.data(withJSONObject: XCTUnwrap(object["messages"]), options: [.sortedKeys])
        }
        XCTAssertEqual(Set(messages).count, 1)
    }

    func testTheTranslationIsInsertedAndTheOrdinaryKeyIsUnchanged() async throws {
        let dir = try folder()
        // Slower than the wait allowed for ordinary polish, which would have typed the original by then.
        let language = Service.chat("See you on Monday.", delay: 0.6)
        let vm = model(dir, speech: Service(body: "嗯，我们周一见。"), language: language)
        defer { vm.shutDown() }
        vm.settings.rewriteDirectTimeoutSeconds = 0.5
        vm.persistSettings()
        XCTAssertFalse(vm.settings.aiPolishEnabled)

        try dictate(vm, in: dir, nil)
        await wait(for: vm) { !vm.sandboxText.isEmpty }
        XCTAssertEqual(vm.sandboxText, "我们周一见。")
        XCTAssertTrue(language.requests.isEmpty)

        vm.sandboxText = ""
        vm.settings.rewriteToneStyle = .warm // For ordinary polish only. A translation is just a translation.
        vm.persistSettings()
        try dictate(vm, in: dir, .translate(.english))
        await wait(for: vm) { !vm.sandboxText.isEmpty }
        XCTAssertEqual(vm.sandboxText, "See you on Monday.")
        XCTAssertEqual(vm.history.first?.finalText, "See you on Monday.")
        XCTAssertEqual(language.requests.count, 1)
        let sent = try XCTUnwrap(language.requests.first)
        XCTAssertTrue(sent.contains("翻译成英文"))
        XCTAssertFalse(sent.contains("语气风格"))
    }

    func testAStyleShortcutUsesItsStyleOnce() async throws {
        let dir = try folder(), language = Service.chat("我们周一见哦，路上慢点。", delay: 0.6)
        let vm = model(dir, speech: Service(body: "嗯，我们周一见。"), language: language)
        defer { vm.shutDown() }
        vm.settings.rewriteDirectTimeoutSeconds = 0.5
        vm.persistSettings()
        try dictate(vm, in: dir, .style(.warm))
        await wait(for: vm) { !vm.sandboxText.isEmpty }
        XCTAssertEqual(vm.sandboxText, "我们周一见哦，路上慢点。")
        let sent = try XCTUnwrap(language.requests.first)
        XCTAssertTrue(sent.contains("温暖亲和"))
        XCTAssertFalse(sent.contains("翻译成"))
        XCTAssertEqual(vm.settings.rewriteToneStyle, .none, "the style belongs to this shortcut only")

        vm.sandboxText = ""
        try dictate(vm, in: dir, nil)
        await wait(for: vm) { !vm.sandboxText.isEmpty }
        XCTAssertEqual(vm.sandboxText, "我们周一见。")
        XCTAssertEqual(language.requests.count, 1)
    }

    func testOneShortcutTranslatesInItsStyle() async throws {
        let dir = try folder(), language = Service.chat("See you on Monday, take care!", delay: 0.6)
        let vm = model(dir, speech: Service(body: "嗯，我们周一见。"), language: language)
        defer { vm.shutDown() }
        vm.settings.rewriteDirectTimeoutSeconds = 0.5
        vm.settings.rewriteToneStyle = .strict // For ordinary polish only.
        vm.persistSettings()
        try dictate(vm, in: dir, .translateInStyle(.english, .warm))
        await wait(for: vm) { !vm.sandboxText.isEmpty }
        XCTAssertEqual(vm.sandboxText, "See you on Monday, take care!")
        XCTAssertEqual(vm.history.first?.finalText, "See you on Monday, take care!")
        XCTAssertEqual(language.requests.count, 1, "one request does both")
        let sent = try XCTUnwrap(language.requests.first)
        XCTAssertTrue(sent.contains("英文") && sent.contains("温暖亲和"))
        XCTAssertFalse(sent.contains("严谨专业"))
    }

    func testTheOrdinaryKeyTranslatesWhenThePanelSaysSo() async throws {
        let dir = try folder(), language = Service.chat("See you on Monday, take care!", delay: 0.6)
        let vm = model(dir, speech: Service(body: "嗯，我们周一见。"), language: language)
        defer { vm.shutDown() }
        vm.settings.rewriteDirectTimeoutSeconds = 0.5
        vm.chooseEverydayTranslation(.english)
        XCTAssertEqual(vm.settings.everydayAction, .translate(.english))
        vm.chooseEverydayTone(.warm)
        XCTAssertTrue(vm.settings.aiPolishEnabled, "a tone needs AI polish")
        try dictate(vm, in: dir, nil)
        await wait(for: vm) { !vm.sandboxText.isEmpty }
        XCTAssertEqual(vm.sandboxText, "See you on Monday, take care!")
        XCTAssertEqual(language.requests.count, 1)
        let sent = try XCTUnwrap(language.requests.first)
        XCTAssertTrue(sent.contains("英文") && sent.contains("温暖亲和"))

        // A key of its own still decides for its dictation, and nothing leaves a private app.
        vm.startRecording(inSandbox: true, action: .style(.strict))
        XCTAssertEqual(vm.recordingAction, .style(.strict))
        vm.dismissHUD()
        XCTAssertNil(vm.everydayAction(for: "com.bitwarden.desktop"))
        XCTAssertEqual(vm.everydayAction(for: "com.apple.TextEdit"), .translateInStyle(.english, .warm))

        vm.chooseEverydayTone(.none)
        XCTAssertEqual(LexiconStore(dataDirectory: dir.appendingPathComponent("data")).settings.everydayAction, .translate(.english))
        vm.chooseEverydayTranslation(nil)
        XCTAssertNil(vm.settings.everydayAction)
    }

    func testThePanelChangesNothingWithoutAService() throws {
        let vm = model(try folder(), speech: Service(body: "x"), language: nil)
        defer { vm.shutDown() }
        vm.chooseEverydayTranslation(.english)
        XCTAssertNil(vm.settings.dictationTranslation)
        XCTAssertEqual(vm.selectedSection, .engines)
        vm.selectedSection = .sandbox
        vm.chooseEverydayTone(.warm)
        XCTAssertEqual(vm.settings.rewriteToneStyle, .none)
        XCTAssertFalse(vm.settings.aiPolishEnabled)
        XCTAssertEqual(vm.selectedSection, .engines)

        // The service went away later: say so before recording.
        vm.settings.dictationTranslation = .english
        vm.startRecording(inSandbox: true)
        guard case .error = vm.hudMode else { return XCTFail("expected an explanation before recording") }
        XCTAssertFalse(vm.hasActiveDictation)
    }

    func testSubstantialPolishIsInsertedAndRecordedOnce() async throws {
        let raw = "嗯，周一九点见。"
        let reply = "我们周一上午 9 点在楼下咖啡馆见吧。出门前记得带上资料，有变化随时联系。"
        for action in [nil, DictationAction.style(.warm)] {
            let dir = try folder(), language = Service.chat(reply)
            let vm = model(dir, speech: Service(body: raw), language: language)
            defer { vm.shutDown() }
            vm.settings.aiPolishEnabled = true
            vm.settings.rewriteTriggerMode = .always
            vm.persistSettings()
            try dictate(vm, in: dir, action)
            await wait(for: vm) { !vm.sandboxText.isEmpty }
            XCTAssertEqual(vm.sandboxText, reply)
            XCTAssertEqual(vm.history.first?.rawText, raw)
            XCTAssertEqual(vm.history.first?.finalText, reply)
            XCTAssertFalse(vm.lastPolishFailed)
            XCTAssertNil(vm.candidateWarning)
            XCTAssertEqual(language.requests.count, 1)
        }
    }

    func testAFailedStyleNeverTypesTheOriginal() async throws {
        for language in [Service.chat("", status: 500), Service.chat(""), Service.chat("。。。")] {
            let dir = try folder()
            let vm = model(dir, speech: Service(body: "我们周一9点见。"), language: language)
            defer { vm.shutDown() }
            try dictate(vm, in: dir, .style(.warm))
            await wait(for: vm) { candidate(vm) != nil }
            XCTAssertEqual(vm.sandboxText, "")
            XCTAssertTrue(vm.history.isEmpty)
            XCTAssertNotEqual(candidate(vm)?.primaryStyle, .aiPolished)
            XCTAssertNotNil(vm.candidateWarning)
        }
    }

    func testAFailedTranslationNeverTypesTheOriginal() async throws {
        let replies: [(String, Int)] = [("", 500), ("我们周一见", 200), ("", 200)]
        for (action, reply) in [DictationAction.translate(.english), .translateInStyle(.english, .warm)].flatMap({ a in replies.map { (a, $0) } }) {
            let dir = try folder(), language = Service.chat(reply.0, status: reply.1)
            let vm = model(dir, speech: Service(body: "我们周一见。"), language: language)
            defer { vm.shutDown() }
            try dictate(vm, in: dir, action)
            await wait(for: vm) { candidate(vm) != nil }
            let session = try XCTUnwrap(candidate(vm))
            XCTAssertEqual(vm.sandboxText, "")
            XCTAssertTrue(vm.history.isEmpty)
            XCTAssertNotEqual(session.primaryStyle, .aiPolished)
            XCTAssertEqual(session.editedText, "我们周一见。")
            XCTAssertNotNil(vm.candidateWarning)
        }
    }

    func testStoppingATranslationShowsTheOriginalAndItCanBeRetried() async throws {
        let dir = try folder()
        let vm = model(dir, speech: Service(body: "我们周一见。"), language: Service.chat("See you on Monday.", delay: 0.5))
        defer { vm.shutDown() }
        try dictate(vm, in: dir, .translate(.english))
        await wait(for: vm) { if case .transcribing(_, _, true) = vm.hudMode { true } else { false } }
        vm.cancelTranscription()
        XCTAssertEqual(candidate(vm)?.editedText, "我们周一见。")
        XCTAssertEqual(vm.sandboxText, "")
        vm.triggerManualPolish()
        await wait(for: vm) { candidate(vm)?.primaryStyle == .aiPolished }
        XCTAssertEqual(candidate(vm)?.editedText, "See you on Monday.")
        vm.switchCandidateScene(to: .email)
        await wait(for: vm) { candidate(vm)?.scene == .email }
        XCTAssertEqual(candidate(vm)?.editedText, "See you on Monday.")
        XCTAssertEqual(candidate(vm)?.action, .translate(.english))
    }

    func testNothingIsRecordedWhenTranslationCannotWork() throws {
        let dir = try folder()
        let vm = model(dir, speech: Service(body: "x"), language: nil)
        defer { vm.shutDown() }
        vm.startRecording(inSandbox: true, action: .translate(.english))
        guard case .error = vm.hudMode else { return XCTFail("expected an explanation before recording") }
        XCTAssertFalse(vm.hasActiveDictation)
    }

    func testPrivateAppTextStaysLocal() async throws {
        let dir = try folder(), language = Service.chat("See you on Monday.")
        let vm = model(dir, speech: Service(body: "我们周一见。"), language: language)
        defer { vm.shutDown() }
        try dictate(vm, in: dir, .translate(.english),
                    target: FocusTarget(pid: 999_998, bundleID: "com.bitwarden.desktop", appName: "Bitwarden"))
        await wait(for: vm) { candidate(vm) != nil }
        XCTAssertEqual(candidate(vm)?.editedText, "我们周一见。")
        XCTAssertTrue(language.requests.isEmpty)
    }

    func testAnEarlierDictationIsStillTranslatedForHistory() async throws {
        let dir = try folder()
        let vm = model(dir, speech: Service(body: "我们周一见。", delay: 0.4), language: Service.chat("See you on Monday."))
        defer { vm.shutDown() }
        try dictate(vm, in: dir, .translate(.english))
        try await Task.sleep(for: .milliseconds(150))
        vm.startRecording(inSandbox: true) // The next dictation, not translated.
        vm.dismissHUD()
        await wait(for: vm) { !vm.history.isEmpty }
        XCTAssertEqual(vm.history.first?.finalText, "See you on Monday.")
        XCTAssertNil(vm.recordingAction)
    }

    // MARK: Keys

    func testRecordingAndChangingTheShortcut() throws {
        let dir = try folder()
        let vm = AppViewModel(dataDirectory: dir, enableSystemHooks: false, secretStore: InMemorySecretStore())
        defer { vm.shutDown() }
        func press(_ code: Int, _ flags: NSEvent.ModifierFlags) throws {
            vm.recordShortcut(try XCTUnwrap(NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: flags, timestamp: 1,
                windowNumber: 0, context: nil, characters: "", charactersIgnoringModifiers: "", isARepeat: false, keyCode: UInt16(code))))
        }
        let trigger = vm.settings.triggerBinding
        func saved() -> AppSettings { LexiconStore(dataDirectory: dir).settings }
        vm.beginHotkeyCapture(for: .action(.translate(.english)))
        XCTAssertEqual(vm.capturingAction, .translate(.english))
        XCTAssertFalse(vm.capturingCancelKey)
        try press(kVK_Space, .option)
        XCTAssertNotNil(vm.shortcutError, "⌥Space already starts dictation")
        try press(kVK_Space, [.option, .shift])
        XCTAssertNil(vm.shortcutError)
        vm.chooseShortcut(try XCTUnwrap(vm.hotkeyDraft), for: .translate(.english))
        XCTAssertFalse(vm.capturingHotkey)
        let key = CustomHotkey(key: 32, modifiers: 6, hold: false)
        XCTAssertEqual(saved().hotkey(for: .translate(.english)), key)
        XCTAssertEqual(vm.settings.triggerBinding, trigger)

        // One more, next to the three rows that are always there.
        vm.beginHotkeyCapture(for: .action(.style(.poetic)))
        try press(kVK_Space, [.option, .shift])
        XCTAssertNotNil(vm.shortcutError, "the translation already uses this key")
        vm.cancelHotkeyCapture()
        XCTAssertEqual(vm.settings.dictationShortcuts.count, 3, "nothing is added without a key")
        vm.beginHotkeyCapture(for: .action(.style(.poetic)))
        try press(kVK_ANSI_1, .option)
        vm.chooseShortcut(try XCTUnwrap(vm.hotkeyDraft), for: .style(.poetic))
        XCTAssertEqual(saved().activeDictationShortcuts.map(\.action), [.translate(.english), .style(.poetic)])

        vm.changeShortcutHold(true, for: .translate(.english))
        XCTAssertEqual(saved().hotkey(for: .translate(.english))?.hold, true)
        vm.changeShortcut(.translate(.english), to: .translate(.korean))
        XCTAssertEqual(saved().hotkey(for: .translate(.korean))?.key, 32)
        vm.removeShortcut(for: .translate(.korean))
        vm.removeShortcut(for: .style(.poetic))
        XCTAssertEqual(saved().dictationShortcuts, [.init(action: .translate(.korean)), .init(action: .style(.warm)),
                                                    .init(action: .translateInStyle(.english, .warm))])
    }

    func testOneShortcutCanTranslateInAStyle() throws {
        let dir = try folder()
        let vm = AppViewModel(dataDirectory: dir, enableSystemHooks: false, secretStore: InMemorySecretStore())
        defer { vm.shutDown() }
        func saved() -> AppSettings { LexiconStore(dataDirectory: dir).settings }
        let first = CustomHotkey(key: 49, modifiers: 2, hold: false), second = CustomHotkey(key: 50, modifiers: 2, hold: false)
        vm.beginHotkeyCapture(for: .action(.translateInStyle(.english, .warm)))
        vm.chooseShortcut(first, for: .translateInStyle(.english, .warm))
        vm.changeShortcut(.translateInStyle(.english, .warm), to: .translateInStyle(.japanese, .warm))
        vm.changeShortcut(.translateInStyle(.japanese, .warm), to: .translateInStyle(.japanese, .strict))
        XCTAssertEqual(saved().activeDictationShortcuts, [.init(action: .translateInStyle(.japanese, .strict), hotkey: first)])

        // Another one, whose language is chosen before its key.
        let next = try XCTUnwrap(vm.settings.nextStyledTranslation)
        vm.beginHotkeyCapture(for: .action(next))
        vm.changeShortcut(next, to: .translateInStyle(.korean, .warm))
        XCTAssertEqual(vm.capturingAction, .translateInStyle(.korean, .warm))
        XCTAssertEqual(vm.settings.dictationShortcuts.count, 3, "nothing is added without a key")
        vm.chooseShortcut(second, for: .translateInStyle(.korean, .warm))
        XCTAssertEqual(saved().addedShortcuts, [.init(action: .translateInStyle(.korean, .warm), hotkey: second)])
        XCTAssertEqual(saved().hotkey(for: .translateInStyle(.japanese, .strict)), first)
    }

    func testAFeatureKeyDoesNotDisturbAHeldDictationKey() throws {
        let manager = HotkeyManager()
        var log: [String] = []
        manager.onHoldStart = { log.append("start") }
        manager.onHoldEnd = { log.append("stop") }
        manager.onHoldCancel = { log.append("cancel") }
        manager.handlePress(true, hold: true) // Sets the mode without registering a key.
        manager.handlePress(false, hold: true)
        manager.companions = [CustomHotkey(key: 49, modifiers: 2, hold: false), CustomHotkey(key: 32, modifiers: 2, hold: false)]
        log = []
        func send(_ type: NSEvent.EventType, _ code: Int, _ option: Bool, _ time: TimeInterval) throws {
            let flags = option ? UInt(NX_DEVICERALTKEYMASK) | NSEvent.ModifierFlags.option.rawValue : 0
            manager.handleModifier(try XCTUnwrap(NSEvent.keyEvent(
                with: type, location: .zero, modifierFlags: .init(rawValue: flags), timestamp: time, windowNumber: 0, context: nil,
                characters: "", charactersIgnoringModifiers: "", isARepeat: false, keyCode: UInt16(code))), doubleTap: false)
        }
        try send(.flagsChanged, kVK_RightOption, true, 1)
        XCTAssertTrue(manager.isHolding)
        try send(.keyDown, kVK_Space, true, 1.1)
        XCTAssertTrue(manager.isHolding)
        try send(.flagsChanged, kVK_RightOption, false, 3)
        XCTAssertEqual(log, ["start", "stop"])
        XCTAssertFalse(manager.isHolding)
        try send(.flagsChanged, kVK_RightOption, true, 4)
        try send(.keyDown, kVK_LeftArrow, true, 4.1)
        XCTAssertFalse(manager.isHolding)
        XCTAssertEqual(log, ["start", "stop", "start", "cancel"])
    }
}
