import Foundation
import AppKit
// The AX prompt option is a constant exposed by the C SDK as a global variable.
@preconcurrency import ApplicationServices
import QingYuCore

enum InjectionOutcome {
    case pasteRequested
    case interrupted
    case noPermission
}

@MainActor
final class TextInjector {
    // Compare AX identities and selection metadata only. Pasting never reads the field's value.
    // Immutable AX references may also be queried on the preview worker.
    struct InputFocus: @unchecked Sendable {
        let element: AXUIElement
        let window: AXUIElement?
        let selection: CFRange?
        let secure: Bool

        func matches(_ other: InputFocus?) -> Bool {
            guard let other, !other.secure, !secure, CFEqual(element, other.element) else { return false }
            if let window {
                guard let current = other.window, CFEqual(window, current) else { return false }
            }
            return true
        }
    }

    private struct PasteReceipt {
        let target: FocusTarget
        let before: InputFocus
        let utf16Count: Int
    }
    private var lastPaste: PasteReceipt?

    static func inputFocus(for target: FocusTarget) -> InputFocus? {
        guard isAccessibilityTrusted(), target.matches(frontmostTarget()) else { return nil }
        return readFocus(for: target)
    }

    nonisolated static func readFocus(for target: FocusTarget) -> InputFocus? {
        let app = AXUIElementCreateApplication(target.pid)
        AXUIElementSetMessagingTimeout(app, 0.08)
        func attribute(_ element: AXUIElement, _ name: String) -> CFTypeRef? {
            var value: CFTypeRef?
            guard AXUIElementCopyAttributeValue(element, name as CFString, &value) == .success else { return nil }
            return value
        }
        func element(_ name: String) -> AXUIElement? {
            guard let value = attribute(app, name), CFGetTypeID(value) == AXUIElementGetTypeID() else { return nil }
            return (value as! AXUIElement)
        }
        guard let field = element(kAXFocusedUIElementAttribute) else { return nil }
        AXUIElementSetMessagingTimeout(field, 0.08)
        let secure = attribute(field, kAXSubroleAttribute) as? String == kAXSecureTextFieldSubrole
        var selection: CFRange?
        if !secure, let value = attribute(field, kAXSelectedTextRangeAttribute),
           CFGetTypeID(value) == AXValueGetTypeID() {
            var range = CFRange()
            if AXValueGetValue(value as! AXValue, .cfRange, &range), range.location >= 0, range.length >= 0 {
                selection = range
            }
        }
        // An Electron app that answers only because EditObserver asked it to may rebuild its field at any
        // time. A changed identity there must not hold a paste back, so only its password fields count.
        guard secure || !EditObserver.isAwake(target.pid) else { return nil }
        return InputFocus(element: field, window: element(kAXFocusedWindowAttribute),
                          selection: selection, secure: secure)
    }

    struct SavedPasteboardItem {
        let dataByType: [NSPasteboard.PasteboardType: Data]
    }

    private var pendingRestore: (changeCount: Int, items: [SavedPasteboardItem])?

    /// Read-only Accessibility check (never prompts or changes security settings).
    static func isAccessibilityTrusted() -> Bool {
        AXIsProcessTrusted()
    }

    /// Triggers the standard macOS prompt ONLY when the user explicitly clicks the grant button.
    @discardableResult
    static func requestAccessibilityPrompt() -> Bool {
        let key = kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String
        let options = [key: true] as CFDictionary
        return AXIsProcessTrustedWithOptions(options)
    }

    static func openPrivacyPane(_ anchor: String) {
        if let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?\(anchor)") {
            NSWorkspace.shared.open(url)
        }
    }

    static func frontmostTarget() -> FocusTarget? {
        guard let app = NSWorkspace.shared.frontmostApplication else { return nil }
        return FocusTarget(
            pid: app.processIdentifier,
            bundleID: app.bundleIdentifier ?? "",
            appName: app.localizedName ?? uiText("当前应用")
        )
    }

    private static func application(for target: FocusTarget) -> NSRunningApplication? {
        guard target.pid > 0, let app = NSRunningApplication(processIdentifier: target.pid),
              !app.isTerminated, (app.bundleIdentifier ?? "") == target.bundleID else { return nil }
        return app
    }

    static func isProcessAlive(_ target: FocusTarget) -> Bool {
        application(for: target) != nil
    }

    /// Begin the switch in the button event, before yielding to the next run loop.
    static func activateProcess(_ target: FocusTarget) -> Activation {
        Activation(target, source: frontmostTarget()) {
            guard let app = application(for: target) else { return false }
            if NSApp?.isActive == true {
                NSApp.yieldActivation(to: app)
                return app.activate(from: .current, options: [])
            }
            return app.activate(options: [])
        }
    }

    @MainActor
    struct Activation {
        let target: FocusTarget
        let source: FocusTarget?
        private let started = ContinuousClock.now
        private let retryAfter: Duration?

        init(_ target: FocusTarget, source: FocusTarget?, request: () -> Bool) {
            self.target = target
            self.source = source
            // AppKit reports whether it sent a request, not which app now has focus.
            retryAfter = target.matches(source) ? nil : (request() ? .milliseconds(160) : .milliseconds(20))
        }

        func wait(stillCurrent: () -> Bool) async -> Bool {
            await wait(
                frontmost: TextInjector.frontmostTarget,
                retry: {
                    // A nonactivating HUD may be unable to hand off activation via AppKit.
                    guard TextInjector.isAccessibilityTrusted(), TextInjector.isProcessAlive(target) else { return }
                    let element = AXUIElementCreateApplication(target.pid)
                    AXUIElementSetMessagingTimeout(element, 0.08)
                    _ = AXUIElementSetAttributeValue(element, kAXFrontmostAttribute as CFString, kCFBooleanTrue)
                },
                stillCurrent: stillCurrent,
                elapsed: { started.duration(to: .now) },
                pause: { try? await Task.sleep(for: $0) }
            )
        }

        func wait(
            frontmost: () -> FocusTarget?,
            retry: () -> Void,
            stillCurrent: () -> Bool,
            elapsed: () -> Duration,
            pause: (Duration) async -> Void
        ) async -> Bool {
            var retried = false
            while !Task.isCancelled, stillCurrent(), elapsed() < .seconds(1) {
                let current = frontmost()
                if target.matches(current) { return true }
                // Never reactivate after the user has moved on to a third app.
                guard let retryAfter else { return false }
                if let current, current.pid != ProcessInfo.processInfo.processIdentifier,
                   source?.matches(current) != true { return false }
                if !retried, elapsed() >= retryAfter {
                    retried = true
                    retry()
                    continue
                }
                await pause(.milliseconds(20))
            }
            return false
        }
    }

    /// - Parameter byOwner: the owner pressed a button for it, so it may go to the other devices like anything else that is copied.
    @discardableResult
    func copyToClipboard(_ text: String, byOwner: Bool = false) -> Bool {
        let pb = NSPasteboard.general
        pendingRestore = nil
        let count = pb.clearContents()
        if !byOwner { Self.ownChange = count }
        return pb.setString(text, forType: .string)
    }

    /// The last change that dictation made. Nobody copied that, so it stays on this computer.
    private(set) static var ownChange = -1

    static func replaceContents(of pb: NSPasteboard, with text: String, temporary: Bool) -> Int {
        let count = temporary ? pb.prepareForNewContents(with: .currentHostOnly) : pb.clearContents()
        let item = NSPasteboardItem()
        item.setString(text, forType: .string)
        // Convention shared by clipboard managers, http://nspasteboard.org
        if temporary { item.setData(Data(), forType: .init("org.nspasteboard.TransientType")) }
        pb.writeObjects([item])
        ownChange = count
        return count
    }

    // Remote clients may fetch the local clipboard after the shortcut has been posted.
    static func restoreDelay(for bundleID: String) -> TimeInterval {
        switch bundleID.lowercased() {
        case "com.apple.terminal", "com.googlecode.iterm2", "com.mitchellh.ghostty",
             "dev.warp.warp-stable", "com.microsoft.rdc.macos", "com.termius.mac":
            return 1.5
        default:
            return 0.45
        }
    }

    func insertIntoActiveApp(_ text: String, target: FocusTarget, restoreClipboard: Bool,
                             expectedFocus: InputFocus? = nil, automatic: Bool = false) -> InjectionOutcome {
        lastPaste = nil
        guard Self.isAccessibilityTrusted() else { return .noPermission }
        guard target.matches(Self.frontmostTarget()) else { return .interrupted }

        let pb = NSPasteboard.general
        let initialCount = pb.changeCount
        let previous = pendingRestore
        let savedItems = restoreClipboard
            ? (previous?.changeCount == pb.changeCount ? previous?.items : snapshotPasteboard(pb))
            : nil
        // Lazy pasteboard providers can block while rendering. Re-check both owners afterwards.
        let focus = Self.inputFocus(for: target)
        guard !automatic || focus?.secure != true,
              expectedFocus?.matches(focus) != false, target.matches(Self.frontmostTarget()),
              pb.changeCount == initialCount else { return .interrupted }
        if let before = expectedFocus?.selection {
            guard let now = focus?.selection, now.location == before.location,
                  now.length == before.length else { return .interrupted }
        }
        pendingRestore = nil
        // Text that is about to be replaced again must not reach clipboard managers or other devices.
        let injectedChangeCount = Self.replaceContents(of: pb, with: text, temporary: savedItems != nil)
        guard pb.string(forType: .string) == text, pb.changeCount == injectedChangeCount else {
            if let savedItems, pb.changeCount == injectedChangeCount {
                restorePasteboard(pb, items: savedItems)
            }
            return .interrupted
        }
        if let savedItems {
            pendingRestore = (injectedChangeCount, savedItems)
            DispatchQueue.main.asyncAfter(deadline: .now() + Self.restoreDelay(for: target.bundleID)) { [weak self] in
                guard let self, self.pendingRestore?.changeCount == injectedChangeCount else { return }
                self.pendingRestore = nil
                if pb.changeCount == injectedChangeCount {
                    self.restorePasteboard(pb, items: savedItems)
                }
            }
        }
        guard pb.changeCount == injectedChangeCount,
              postCommandKey(virtualKey: 9, target: target) else { return .interrupted }
        if let focus, !focus.secure, focus.selection != nil {
            lastPaste = PasteReceipt(target: target, before: focus, utf16Count: text.utf16.count)
        }
        return .pasteRequested
    }

    static func caretMatchesPaste(before: CFRange, current: CFRange, utf16Count: Int) -> Bool {
        guard before.location >= 0, current.length == 0, utf16Count > 0,
              current.location >= before.location else { return false }
        return current.location - before.location == utf16Count
    }

    // A posted Command-V does not acknowledge insertion. Never send a blind Command-Z.
    func sendUndo(to target: FocusTarget) -> Bool {
        guard let receipt = lastPaste, receipt.target.matches(target),
              let current = Self.inputFocus(for: target), receipt.before.matches(current),
              let prior = receipt.before.selection, let now = current.selection,
              Self.caretMatchesPaste(before: prior, current: now, utf16Count: receipt.utf16Count) else { return false }
        return postCommandKey(virtualKey: 6, target: target)
    }

    func focusAfterUndo(of target: FocusTarget) -> InputFocus? {
        guard let receipt = lastPaste, receipt.target.matches(target),
              let current = Self.inputFocus(for: target), receipt.before.matches(current),
              let prior = receipt.before.selection, let now = current.selection,
              prior.location == now.location, prior.length == now.length else { return nil }
        return current
    }

    private func postCommandKey(virtualKey: CGKeyCode, target: FocusTarget) -> Bool {
        // Use a private event source so currently-held physical modifiers (e.g. Option right after
        // releasing ⌥Space) cannot leak into ⌘V, and post to the session event tap after verifying
        // frontmost identity so Electron/Chromium/Safari/WeChat apps receive the paste reliably
        // (many drop `postToPid`).
        guard let src = CGEventSource(stateID: .privateState),
              let down = CGEvent(keyboardEventSource: src, virtualKey: virtualKey, keyDown: true),
              let up = CGEvent(keyboardEventSource: src, virtualKey: virtualKey, keyDown: false),
              Self.isProcessAlive(target) else { return false }
        down.flags = .maskCommand
        up.flags = .maskCommand
        down.setIntegerValueField(.eventSourceUserData, value: 0x51595531)
        up.setIntegerValueField(.eventSourceUserData, value: 0x51595531)
        // Session delivery is not PID-bound. Do no work between the final check and posting.
        guard target.matches(Self.frontmostTarget()) else { return false }
        down.post(tap: .cgSessionEventTap)
        up.post(tap: .cgSessionEventTap)
        return true
    }

    func snapshotPasteboard(_ pb: NSPasteboard) -> [SavedPasteboardItem] {
        guard let items = pb.pasteboardItems else { return [] }
        // Other apps may render each format on demand. Types are listed richest first, so
        // what has been read when time runs out is still worth restoring.
        let deadline = ContinuousClock.now + .seconds(1)
        return items.compactMap { item in
            var map: [NSPasteboard.PasteboardType: Data] = [:]
            for type in item.types where map.isEmpty || ContinuousClock.now < deadline {
                if let data = item.data(forType: type) {
                    map[type] = data
                }
            }
            return map.isEmpty ? nil : SavedPasteboardItem(dataByType: map)
        }
    }

    private func restorePasteboard(_ pb: NSPasteboard, items: [SavedPasteboardItem]) {
        Self.ownChange = pb.clearContents()
        guard !items.isEmpty else { return }
        let restored = items.map { saved -> NSPasteboardItem in
            let item = NSPasteboardItem()
            for (type, data) in saved.dataByType {
                item.setData(data, forType: type)
            }
            return item
        }
        pb.writeObjects(restored)
    }
}
