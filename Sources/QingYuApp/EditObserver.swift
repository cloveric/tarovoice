import AppKit
@preconcurrency import ApplicationServices
import QingYuCore
import os

/// After a paste, follows the text we typed for a short while to see which words the owner replaces.
/// Reads one field of one app, keeps nothing on disk and stops by itself.
@MainActor
final class EditObserver {
    /// Called with what was typed and what became of it.
    var onChange: ([EditTracker.Result]) -> Void = { _ in }

    private struct Field: @unchecked Sendable {
        let element: AXUIElement
        var stretch: Stretch?
        func isSame(as other: Field) -> Bool { CFEqual(element, other.element) && stretch == other.stretch }
    }

    /// The part of a long document that is looked at. Counted from both ends, so that it grows and
    /// shrinks with the corrections made inside it.
    struct Stretch: Equatable, Sendable {
        let before: Int
        let after: Int

        init(around caret: Int, of length: Int) {
            before = max(0, caret - 4_000)
            after = max(0, length - caret - 2_000)
        }

        func range(in length: Int) -> Range<Int>? {
            let end = length - after
            return end > before && end - before <= EditObserver.maximumLength ? before..<end : nil
        }
    }

    private struct Session {
        let id = UUID()
        let target: FocusTarget
        var tracker = EditTracker()
        var field: Field?
        var pending: [(text: String, raw: String, since: TimeInterval)] = []
        var deadline: TimeInterval
        var limit: TimeInterval
        var misses = 0
    }

    /// Looks up the focused element of an app. Tests pass their own, because a window
    /// that never comes to the front reports no focus.
    typealias FocusLookup = @Sendable (pid_t) -> AXUIElement?
    private let focused: FocusLookup

    init(focused: @escaping FocusLookup = { EditObserver.focusedElement(of: $0) }) { self.focused = focused }

    private var session: Session?
    private var loop: Task<Void, Never>?
    private var sleepTasks: [pid_t: Task<Void, Never>] = [:]

    private static var now: TimeInterval { ProcessInfo.processInfo.systemUptime }
    nonisolated static let maximumLength = 20_000

    // MARK: - Driven by the dictation

    /// Recording begins: whatever was corrected so far is final, and the target gets time to answer.
    func prepare(for target: FocusTarget) {
        settle()
        wake(target)
    }

    func pasted(_ text: String, raw: String, into target: FocusTarget) {
        if session?.target.matches(target) != true { stop() }
        let now = Self.now
        var current = session ?? Session(target: target, deadline: now, limit: now + 180)
        // Every dictation gets its own time, also the tenth one in the same document.
        (current.deadline, current.limit) = (now + 60, now + 180)
        current.pending.append((text, raw, now))
        session = current
        wake(target)
        if loop == nil { loop = Task { [weak self] in await self?.follow() } }
    }

    /// The owner took the dictation back, or we are about to replace it ourselves.
    func forget() {
        session = nil
        loop?.cancel()
        loop = nil
    }

    func stop() {
        settle()
        forget()
    }

    func shutDown() {
        forget()
        for pid in Array(sleepTasks.keys) { sleep(pid) }
    }

    private func settle() {
        guard let results = session?.tracker.settle(at: Self.now), !results.isEmpty else { return }
        onChange(results)
    }

    // MARK: - Reading

    private enum Reading: Sendable {
        case text(String, caret: Int?, field: Field)
        /// Focus is on something that is not a readable text field, or the app did not answer in time.
        case nothing
        case gone
    }

    private func follow() async {
        while !Task.isCancelled, let current = session {
            let now = Self.now
            guard now < min(current.deadline, current.limit) else { break }
            let known = current.field
            let lookingFor = current.pending.isEmpty ? known : nil
            let pid = current.target.pid
            let reading = await Task.detached(priority: .utility) { [focused] in
                Self.read(lookingFor?.element ?? focused(pid), isNew: lookingFor == nil, known: known)
            }.value
            // A new paste, an undo or a new target may have arrived meanwhile.
            guard !Task.isCancelled, session?.id == current.id else { return }
            handle(reading)
            guard let after = session else { return }
            if after.pending.isEmpty && after.tracker.isEmpty { break }
            let quiet = Self.now - after.tracker.changedAt
            try? await Task.sleep(for: .milliseconds(!after.pending.isEmpty || quiet < 4 ? 100 : 300))
        }
        guard !Task.isCancelled else { return }
        loop = nil
        let pid = session?.target.pid
        stop()
        if let pid, sleepTasks[pid] != nil { scheduleSleep(pid, after: 30) }
    }

    private func handle(_ reading: Reading) {
        guard var current = session else { return }
        let now = Self.now
        switch reading {
        case .text(let text, let caret, let field):
            current.misses = 0
            if let old = current.field, !old.isSame(as: field) {
                // Another field of the same app, or a distant part of a long document.
                // The first one can no longer be compared.
                let results = current.tracker.settle(at: now)
                current.tracker = EditTracker()
                current.field = nil
                if !results.isEmpty { onChange(results) }
            }
            let before = current.tracker.changedAt
            let gone = current.tracker.update(text, at: now)
            if current.tracker.changedAt != before, !current.tracker.isEmpty {
                // Still correcting. Give it a little longer than the usual minute.
                current.deadline = max(current.deadline, now + 10)
            }
            current.pending.removeAll { item in
                if current.tracker.adopt(item.text, raw: item.raw, caret: caret) {
                    current.field = field
                    return true
                }
                return now - item.since > 5
            }
            session = current
            if !gone.isEmpty { onChange(gone) }
        case .nothing, .gone:
            current.misses += 1
            current.pending.removeAll { now - $0.since > 5 }
            session = current
            if case .gone = reading, current.pending.isEmpty { stop() } else if current.misses > 30 { stop() }
        }
    }

    private nonisolated static func attribute(_ element: AXUIElement, _ name: String) -> (AXError, CFTypeRef?) {
        var value: CFTypeRef?
        let error = AXUIElementCopyAttributeValue(element, name as CFString, &value)
        return (error, value)
    }

    nonisolated static func focusedElement(of pid: pid_t) -> AXUIElement? {
        let app = AXUIElementCreateApplication(pid)
        AXUIElementSetMessagingTimeout(app, 0.15)
        guard let value = attribute(app, kAXFocusedUIElementAttribute).1,
              CFGetTypeID(value) == AXUIElementGetTypeID() else { return nil }
        return (value as! AXUIElement)
    }

    /// Password fields and anything that is not a text field are refused before their value is asked for.
    private nonisolated static func read(_ element: AXUIElement?, isNew: Bool, known: Field?) -> Reading {
        guard let element else { return .nothing }
        if isNew {
            AXUIElementSetMessagingTimeout(element, 0.15)
            guard let role = attribute(element, kAXRoleAttribute).1 as? String,
                  [kAXTextAreaRole, kAXTextFieldRole, kAXComboBoxRole].contains(role),
                  attribute(element, kAXSubroleAttribute).1 as? String != kAXSecureTextFieldSubrole else { return .nothing }
        }
        var caret: Int?
        if let range = attribute(element, kAXSelectedTextRangeAttribute).1, CFGetTypeID(range) == AXValueGetTypeID() {
            var selection = CFRange()
            if AXValueGetValue(range as! AXValue, .cfRange, &selection), selection.length == 0 { caret = selection.location }
        }
        let stretch = known.flatMap { CFEqual($0.element, element) ? $0.stretch : nil }
        // Long documents are not read as a whole again and again: that would slow the other app down.
        if let length = attribute(element, kAXNumberOfCharactersAttribute).1 as? Int, stretch != nil || length > maximumLength {
            return readStretch(of: element, length: length, caret: caret, known: stretch, isNew: isNew)
        }
        let (error, value) = attribute(element, kAXValueAttribute)
        if error == .invalidUIElement { return .gone }
        guard error == .success, let text = value as? String, text.utf16.count <= maximumLength else { return .nothing }
        return .text(text, caret: caret, field: Field(element: element))
    }

    private nonisolated static func readStretch(of element: AXUIElement, length: Int, caret: Int?,
                                                known: Stretch?, isNew: Bool) -> Reading {
        var stretch = known
        if isNew {
            guard let caret, caret <= length else { return .nothing }
            // New text far away from the part we follow. Look there instead.
            if stretch?.range(in: length).map({ $0.contains(caret) || $0.upperBound == caret }) != true {
                stretch = Stretch(around: caret, of: length)
            }
        }
        guard let stretch, let part = stretch.range(in: length) else { return .gone }
        var range = CFRange(location: part.lowerBound, length: part.count)
        guard let wanted = AXValueCreate(.cfRange, &range) else { return .gone }
        var value: CFTypeRef?
        let error = AXUIElementCopyParameterizedAttributeValue(element, kAXStringForRangeParameterizedAttribute as CFString, wanted, &value)
        // Too busy to answer in time. Anything else means that the app cannot do it.
        if error == .cannotComplete { return .nothing }
        guard error == .success, let text = value as? String else { return .gone }
        return .text(text, caret: caret.flatMap { part.contains($0) || $0 == part.upperBound ? $0 - part.lowerBound : nil },
                     field: Field(element: element, stretch: stretch))
    }

    // MARK: - Electron apps

    /// Apps whose accessibility tree is on only because we asked for it.
    private nonisolated static let awake = OSAllocatedUnfairLock(initialState: Set<pid_t>())
    nonisolated static func isAwake(_ pid: pid_t) -> Bool { awake.withLock { $0.contains(pid) } }

    /// Electron apps build no accessibility tree until asked. Ask when recording starts, so the tree
    /// is there when the text arrives. Keeping it costs the app some work, so the request is taken back
    /// half a minute after the text was sent or left alone.
    private func wake(_ target: FocusTarget) {
        let pid = target.pid
        sleepTasks[pid]?.cancel()
        if sleepTasks[pid] != nil {
            scheduleSleep(pid)
            return
        }
        Task.detached(priority: .utility) { [weak self] in
            let app = AXUIElementCreateApplication(pid)
            AXUIElementSetMessagingTimeout(app, 0.15)
            let (error, value) = Self.attribute(app, "AXManualAccessibility")
            // Already on: somebody else needs it, so leave it alone.
            guard error == .success, (value as? Bool) == false else { return }
            // The tree may still be on because of VoiceOver or another tool.
            guard Self.attribute(app, kAXFocusedUIElementAttribute).1 == nil else { return }
            Self.awake.withLock { _ = $0.insert(pid) }
            guard AXUIElementSetAttributeValue(app, "AXManualAccessibility" as CFString, kCFBooleanTrue) == .success else {
                Self.awake.withLock { _ = $0.remove(pid) }
                return
            }
            await self?.scheduleSleep(pid)
        }
    }

    /// The long default only matters when a recording ends without any text.
    private func scheduleSleep(_ pid: pid_t, after seconds: Double = 240) {
        sleepTasks[pid]?.cancel()
        sleepTasks[pid] = Task { [weak self] in
            try? await Task.sleep(for: .seconds(seconds))
            guard !Task.isCancelled else { return }
            self?.sleep(pid)
        }
    }

    private func sleep(_ pid: pid_t) {
        sleepTasks.removeValue(forKey: pid)?.cancel()
        let app = AXUIElementCreateApplication(pid)
        AXUIElementSetMessagingTimeout(app, 0.15)
        _ = AXUIElementSetAttributeValue(app, "AXManualAccessibility" as CFString, kCFBooleanFalse)
        Self.awake.withLock { _ = $0.remove(pid) }
    }
}
