import AppKit
@preconcurrency import ApplicationServices
import XCTest
@testable import QingYuApp
import QingYuCore

final class WindowContextTests: XCTestCase {
    @MainActor
    func testKeyUpConsumesOnlyTheReadyPartAndDiscardsLateResults() async {
        let current = WindowContextCapture()
        let near = SpellingContext(entries: [.init(term: "林辰宇")], preceding: "林辰宇")
        let late = SpellingContext(entries: [.init(term: "林晨雨")], preceding: "林晨雨")
        let started = expectation(description: "Partial snapshot published")
        let next = expectation(description: "Next recording has a different mailbox")
        let gate = DispatchSemaphore(value: 0)
        current.start { active, publish in
            publish(near)
            started.fulfill()
            // The worker cannot finish until *after* take() returns.
            XCTAssertEqual(gate.wait(timeout: .now() + 5), .success)
            XCTAssertFalse(active())
            publish(late)
        }
        await fulfillment(of: [started], timeout: 5)
        XCTAssertEqual(current.take(), near)
        XCTAssertTrue(current.take().isEmpty)
        current.start { active, _ in
            XCTAssertTrue(active())
            next.fulfill()
        }
        gate.signal()
        await fulfillment(of: [next], timeout: 5)
        XCTAssertTrue(current.take().isEmpty)
    }

    @MainActor
    func testCancellationDiscardsPendingAndReadyMatches() async {
        let current = WindowContextCapture()
        let ready = expectation(description: "Ready for cancellation")
        let context = SpellingContext(entries: [.init(term: "林辰宇")], preceding: "林辰宇")
        current.start { _, publish in
            publish(context)
            ready.fulfill()
        }
        await fulfillment(of: [ready], timeout: 5)
        current.cancel()
        XCTAssertTrue(current.take().isEmpty)
        let started = expectation(description: "Reading")
        let ended = expectation(description: "Late read ignored")
        let gate = DispatchSemaphore(value: 0)
        current.start { _, publish in
            started.fulfill()
            XCTAssertEqual(gate.wait(timeout: .now() + 5), .success)
            publish(context)
            ended.fulfill()
        }
        await fulfillment(of: [started], timeout: 5)
        XCTAssertTrue(current.take().isEmpty)
        gate.signal()
        await fulfillment(of: [ended], timeout: 5)
        XCTAssertTrue(current.take().isEmpty)
    }

    /// Exercise the actual AX range and geometry APIs, using only this test
    /// process. No global focus changes, event injection, TCC prompts or audio.
    @MainActor
    func testNativeWindowOnlyContributesTheDraftAndMessagesAboveIt() async throws {
        let app = NSApplication.shared
        app.setActivationPolicy(.prohibited)
        try XCTSkipUnless(NSScreen.main != nil, "Requires an AppKit display")
        app.finishLaunching()
        let window = NSWindow(contentRect: NSRect(x: -9000, y: -9000, width: 640, height: 320),
                              styleMask: [.titled], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        defer { window.close() }
        let id = UUID().uuidString
        window.title = id
        let box = NSView(frame: NSRect(x: 0, y: 0, width: 640, height: 320))
        let editor = NSTextView(frame: NSRect(x: 180, y: 12, width: 440, height: 120))
        let message = NSTextField(labelWithString: "昨天联系过林晨雨。")
        message.frame = NSRect(x: 180, y: 180, width: 420, height: 30)
        let sidebar = NSTextField(labelWithString: "林辰宇")
        sidebar.frame = NSRect(x: 71, y: 160, width: 110, height: 44) // 1 point inside the column
        let secure = NSSecureTextField(frame: NSRect(x: 180, y: 226, width: 140, height: 22))
        secure.stringValue = "林辰宇"
        let other = NSTextField(string: "林辰宇")
        other.frame = NSRect(x: 180, y: 266, width: 180, height: 22)
        [editor, message, sidebar, secure, other].forEach { box.addSubview($0) }
        window.contentView = box
        window.alphaValue = 0.01
        window.orderBack(nil)
        window.contentView?.layoutSubtreeIfNeeded()

        let fields: [TextInjector.InputFocus] = try await Task.detached {
            func value(_ element: AXUIElement, _ key: String) -> CFTypeRef? {
                var result: CFTypeRef?
                AXUIElementCopyAttributeValue(element, key as CFString, &result)
                return result
            }
            let ownApp = AXUIElementCreateApplication(getpid())
            func find(_ item: AXUIElement, secure: Bool) -> AXUIElement? {
                let key = secure ? kAXSubroleAttribute : kAXRoleAttribute
                let expected = secure ? kAXSecureTextFieldSubrole : kAXTextAreaRole
                if value(item, key) as? String == expected { return item }
                for child in value(item, kAXChildrenAttribute) as? [AXUIElement] ?? [] {
                    if let field = find(child, secure: secure) { return field }
                }
                return nil
            }
            for _ in 0..<20 {
                let windows = value(ownApp, kAXWindowsAttribute) as? [AXUIElement] ?? []
                if let own = windows.first(where: { value($0, kAXTitleAttribute) as? String == id }),
                   let editor = find(own, secure: false), let password = find(own, secure: true) {
                    // Leave secure false so the reader has to detect the native subrole.
                    return [editor, password].map {
                        TextInjector.InputFocus(element: $0, window: own, selection: nil, secure: false)
                    }
                }
                try await Task.sleep(for: .milliseconds(30))
            }
            return []
        }.value
        guard fields.count == 2 else { return XCTFail("Could not find the isolated native controls") }
        let entries = ["林晨雨", "林辰宇"].map { LexiconEntry(term: $0, category: .custom) }
        func snapshot(_ field: TextInjector.InputFocus) async -> SpellingContext {
            await Task.detached {
                let reader = AXContextReader(pid: getpid(), deadline: ProcessInfo.processInfo.systemUptime + 3)
                var context = SpellingContext()
                reader.read(field, entries: entries, active: { true }, publish: { context = $0 })
                return context
            }.value
        }
        let chat = await snapshot(fields[0])
        XCTAssertEqual(chat, SpellingContext(entries: entries, preceding: "", visible: "林晨雨"))
        let password = await snapshot(fields[1])
        XCTAssertTrue(password.isEmpty)
        message.isHidden = true
        let empty = await snapshot(fields[0])
        XCTAssertTrue(empty.isEmpty)
        editor.string = String(repeating: "甲", count: 16_000) + "林辰宇和林晨雨"
        editor.setSelectedRange(NSRange(location: 16_004, length: 3))
        let draft = await snapshot(fields[0])
        XCTAssertEqual(draft, SpellingContext(entries: entries, preceding: "林辰宇"))
    }
}
