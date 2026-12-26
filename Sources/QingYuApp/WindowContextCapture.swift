import AppKit
@preconcurrency import ApplicationServices
import QingYuCore
import os

/// A single worker, a fresh mailbox per recording. No AX calls, queues to drain or
/// continuations to resume on key-up. Dropping a mailbox invalidates even a stuck read.
@MainActor
final class WindowContextCapture {
    typealias Read = @Sendable (_ active: () -> Bool, _ publish: (SpellingContext) -> Void) -> Void
    private final class Slot: Sendable {
        let result = OSAllocatedUnfairLock(initialState: SpellingContext())
    }
    private var slot: Slot?
    private let queue = DispatchQueue(label: "qingyu.window-context", qos: .utility)

    func start(after delay: DispatchTimeInterval = .milliseconds(0), read: @escaping Read) {
        let ticket = Slot()
        slot = ticket
        queue.asyncAfter(deadline: .now() + delay) { [weak ticket] in
            guard ticket != nil else { return }
            read({ ticket != nil }, { value in ticket?.result.withLock { $0 = value } })
        }
    }

    func cancel() { slot = nil }

    func take() -> SpellingContext {
        defer { cancel() }
        return slot?.result.withLockIfAvailable { $0 } ?? .init()
    }

    func start(target: FocusTarget, expected: TextInjector.InputFocus?, entries: [LexiconEntry]) {
        // Give an Electron app a moment to publish its tree if the edit observer woke it.
        start(after: .milliseconds(expected == nil ? 80 : 0)) { active, publish in
            guard AXIsProcessTrusted(), !entries.isEmpty else { return }
            let app = AXUIElementCreateApplication(target.pid)
            let deadline = ProcessInfo.processInfo.systemUptime + 0.25
            let reader = AXContextReader(pid: target.pid, deadline: deadline)
            guard let field = reader.focus(in: app), expected?.matches(field) != false else { return }
            reader.read(field, entries: entries, active: active) { context in
                guard active(), field.matches(reader.focus(in: app)) else { return }
                publish(context)
            }
        }
    }
}

/// Read a short range before the selection. In a conversation the composer
/// is often empty, so also look for text directly above it in the same window.
struct AXContextReader {
    let pid: pid_t
    let deadline: TimeInterval
    private var inTime: Bool { ProcessInfo.processInfo.systemUptime < deadline }

    private func attribute(_ element: AXUIElement, _ key: String) -> CFTypeRef? {
        guard inTime else { return nil }
        var value: CFTypeRef?
        guard AXUIElementCopyAttributeValue(element, key as CFString, &value) == .success else { return nil }
        return value
    }

    private func valid(_ element: AXUIElement) -> Bool {
        var owner: pid_t = 0
        guard inTime, AXUIElementGetPid(element, &owner) == .success, owner == pid else { return false }
        AXUIElementSetMessagingTimeout(element, 0.04)
        return true
    }

    func focus(in app: AXUIElement) -> TextInjector.InputFocus? {
        func child(_ key: String) -> AXUIElement? {
            guard let value = attribute(app, key), CFGetTypeID(value) == AXUIElementGetTypeID() else { return nil }
            return (value as! AXUIElement)
        }
        guard valid(app), attribute(app, kAXFrontmostAttribute) as? Bool == true,
              let field = child(kAXFocusedUIElementAttribute), valid(field),
              let window = child(kAXFocusedWindowAttribute), valid(window), readable(field) else { return nil }
        return TextInjector.InputFocus(element: field, window: window, selection: nil, secure: false)
    }

    private func readable(_ field: AXUIElement) -> Bool {
        guard let role = attribute(field, kAXRoleAttribute) as? String,
              [kAXTextAreaRole, kAXTextFieldRole, kAXComboBoxRole].contains(role) else { return false }
        var subrole: CFTypeRef?
        let status = AXUIElementCopyAttributeValue(field, kAXSubroleAttribute as CFString, &subrole)
        return [.success, .attributeUnsupported, .noValue].contains(status)
            && subrole as? String != kAXSecureTextFieldSubrole
            && attribute(field, "AXProtectedContent") as? Bool != true
    }

    private func preceding(_ field: AXUIElement) -> String {
        guard let selected = attribute(field, kAXSelectedTextRangeAttribute), CFGetTypeID(selected) == AXValueGetTypeID() else { return "" }
        var range = CFRange()
        guard AXValueGetValue(selected as! AXValue, .cfRange, &range), range.location > 0 else { return "" }
        let start = max(0, range.location - 240)
        var part = CFRange(location: start, length: range.location - start)
        guard let wanted = AXValueCreate(.cfRange, &part), inTime else { return "" }
        var value: CFTypeRef?
        if AXUIElementCopyParameterizedAttributeValue(field, kAXStringForRangeParameterizedAttribute as CFString, wanted, &value) == .success,
           let text = value as? String, text.utf16.count <= part.length { return text }
        // A provider with no range API may still expose a short composer. Never
        // fetch the entire value of a document with an unknown or large length.
        guard let length = attribute(field, kAXNumberOfCharactersAttribute) as? Int, length <= 512, length >= range.location,
              let text = attribute(field, kAXValueAttribute) as? String, text.utf16.count == length else { return "" }
        return (text as NSString).substring(with: NSRange(location: start, length: part.length))
    }

    private func bounds(_ item: AXUIElement) -> CGRect? {
        guard let p = attribute(item, kAXPositionAttribute), CFGetTypeID(p) == AXValueGetTypeID(),
              let s = attribute(item, kAXSizeAttribute), CFGetTypeID(s) == AXValueGetTypeID() else { return nil }
        var point = CGPoint.zero, size = CGSize.zero
        guard AXValueGetValue(p as! AXValue, .cgPoint, &point), AXValueGetValue(s as! AXValue, .cgSize, &size),
              size.width > 0, size.height > 0 else { return nil }
        return CGRect(origin: point, size: size)
    }

    private func children(_ item: AXUIElement) -> [AXUIElement] {
        for key in [kAXVisibleChildrenAttribute, kAXChildrenAttribute] where inTime {
            var count = 0
            guard AXUIElementGetAttributeValueCount(item, key as CFString, &count) == .success else { continue }
            guard count > 0 else { return [] }
            var value: CFArray?
            let n = min(count, 16)
            if AXUIElementCopyAttributeValues(item, key as CFString, count - n, n, &value) == .success {
                return value as? [AXUIElement] ?? []
            }
        }
        return []
    }

    func read(_ focus: TextInjector.InputFocus, entries: [LexiconEntry],
              active: () -> Bool, publish: (SpellingContext) -> Void) {
        guard active(), !focus.secure, valid(focus.element), readable(focus.element),
              let window = focus.window, valid(window) else { return }
        // During a switch, the window and editor can momentarily be from different
        // documents in the same process. Do not combine their contents.
        if let owner = attribute(focus.element, kAXWindowAttribute), !CFEqual(owner, window) { return }
        let before = preceding(focus.element)
        let title = String((attribute(window, kAXTitleAttribute) as? String ?? "").prefix(128))
        guard active() else { return }
        let near = SpellingContext(entries: entries, preceding: before, title: title)
        if !near.isEmpty { publish(near) }
        // A document is its own context. Asking for its entire frame can trigger
        // expensive text layout in the host app, so scan above short composers only.
        if let length = attribute(focus.element, kAXNumberOfCharactersAttribute) as? Int, length > 512 { return }
        guard active(), let field = bounds(focus.element), let frame = bounds(window),
              field.intersects(frame), field.minY > frame.minY else { return }
        let column = CGRect(x: field.minX, y: frame.minY, width: field.width, height: field.minY - frame.minY).intersection(frame)
        let containers = [kAXGroupRole, kAXScrollAreaRole, kAXListRole, kAXTableRole, kAXRowRole, kAXCellRole,
                          kAXSplitGroupRole, "AXWebArea", "AXLayoutArea"]
        var visited = 0
        var text = ""
        func visit(_ parent: AXUIElement, clip: CGRect, depth: Int) {
            guard active(), depth < 8, inTime else { return }
            for child in children(parent).reversed() {
                guard visited < 64, text.utf16.count < 1536, active(), inTime else { return }
                visited += 1
                guard !CFEqual(child, focus.element), valid(child), let role = attribute(child, kAXRoleAttribute) as? String,
                      role == kAXStaticTextRole || containers.contains(role),
                      let rect = bounds(child), clip.intersects(rect),
                      attribute(child, kAXHiddenAttribute) as? Bool != true else { continue }
                if role == kAXStaticTextRole {
                    // A sliver of an adjacent column is not a message above the composer.
                    guard clip.intersection(rect).width * 2 >= min(rect.width, column.width),
                          attribute(child, "AXProtectedContent") as? Bool != true,
                          let string = attribute(child, kAXValueAttribute) as? String, !string.isEmpty else { continue }
                    text += String(string.prefix(256)) + "\n"
                } else {
                    visit(child, clip: clip.intersection(rect), depth: depth + 1)
                }
            }
        }
        visit(window, clip: column, depth: 0)
        if active(), !text.isEmpty {
            publish(SpellingContext(entries: entries, preceding: before, title: title, visible: text))
        }
    }
}
