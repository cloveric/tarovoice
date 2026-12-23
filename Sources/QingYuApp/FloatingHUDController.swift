import AppKit
import SwiftUI
import QingYuCore

/// Fractions of the space the panel can travel. A wider panel stays against the
/// same edge, and temporary size changes never rewrite the user's preference.
struct HUDPosition {
    let display: UInt32?
    let x: CGFloat
    let y: CGFloat

    init(frame: NSRect, visible: NSRect, display: UInt32?) {
        self.display = display
        func fraction(_ offset: CGFloat, _ travel: CGFloat) -> CGFloat {
            travel > 0 ? min(1, max(0, offset / travel)) : 0.5
        }
        x = fraction(frame.minX - visible.minX, visible.width - frame.width)
        y = fraction(frame.minY - visible.minY, visible.height - frame.height)
    }

    /// Gaps from the visible-frame edges before the user moves the panel. The HUD
    /// defaults to the bottom-right corner so it never lands on the input field.
    static let defaultRightMargin: CGFloat = 24
    static let defaultBottomMargin: CGFloat = 64

    static func frame(for size: NSSize, in visible: NSRect, position: Self?) -> NSRect {
        let dx = max(0, visible.width - size.width)
        let dy = max(0, visible.height - size.height)
        let (x, y) = position.map { ($0.x * dx, $0.y * dy) }
            ?? (dx - Self.defaultRightMargin, Self.defaultBottomMargin)
        return NSRect(x: visible.minX + min(dx, max(0, x.rounded())),
                      y: visible.minY + min(dy, max(0, y.rounded())),
                      width: size.width, height: size.height)
    }
}

private extension NSScreen {
    var hudDisplayID: UInt32? {
        (deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? NSNumber)?.uint32Value
    }
}

private final class EditableHUDPanel: NSPanel {
    var allowsKeyFocus = false
    override var canBecomeKey: Bool { allowsKeyFocus }
    override var canBecomeMain: Bool { false }
    var onDrop: ((NSPoint) -> Void)?
    var onTracking: ((Bool) -> Void)?
    // A SwiftUI button or context menu can win AppKit hit testing even when
    // the pointer is inside its overlay. Use the live grip bounds instead.
    let grips = NSHashTable<HUDDragArea.Handle>.weakObjects()

    // SwiftUI replaces the grip when recognition completes. Keep the mouse
    // sequence on the panel so movement and mouse-up survive that replacement.
    private struct Tracking {
        weak var grip: HUDDragArea.Handle?
        let anchor: NSPoint
        let start: NSPoint
        var pointer: NSPoint
        var moved = false

        func origin(for size: NSSize) -> NSPoint {
            NSPoint(x: pointer.x - min(anchor.x, size.width - 16),
                    y: pointer.y - min(anchor.y, size.height - 16))
        }
    }

    private var tracking: Tracking?

    func dragOrigin(for size: NSSize) -> NSPoint? {
        guard let tracking, tracking.moved else { return nil }
        return tracking.origin(for: size)
    }

    override func sendEvent(_ event: NSEvent) {
        switch event.type {
        case .leftMouseDown:
            finishTracking()
            let point = event.locationInWindow
            guard !event.modifierFlags.contains(.control),
                  let grip = grips.allObjects.first(where: { $0.containsPointer(point, in: self) }) else { break }
            let pointer = convertPoint(toScreen: point)
            tracking = Tracking(grip: grip, anchor: point, start: pointer, pointer: pointer)
            onTracking?(true)
            return
        case .leftMouseDragged:
            guard var current = tracking else { break }
            let pointer = convertPoint(toScreen: event.locationInWindow)
            guard current.moved || hypot(pointer.x - current.start.x, pointer.y - current.start.y) >= 3 else { return }
            current.moved = true
            current.pointer = pointer
            tracking = current
            setFrameOrigin(current.origin(for: frame.size))
            return
        case .leftMouseUp:
            guard let current = tracking else { break }
            finishTracking()
            if !current.moved, let grip = current.grip, grip.containsPointer(event.locationInWindow, in: self) {
                grip.onClick?()
            }
            return
        default: break
        }
        super.sendEvent(event)
    }

    func finishTracking() {
        guard let current = tracking else { return }
        tracking = nil
        onTracking?(false)
        if current.moved { onDrop?(current.pointer) }
    }
}

/// Applied only to non-editable parts of the floating UI. In the main window
/// and in previews this is transparent to both the pointer and accessibility.
struct HUDDragArea: NSViewRepresentable {
    var onClick: (() -> Void)? = nil

    func makeNSView(context: Context) -> Handle {
        let view = Handle()
        view.setAccessibilityElement(false)
        return view
    }

    func updateNSView(_ view: Handle, context: Context) {
        view.onClick = onClick
        view.hint = onClick == nil ? uiText("按住拖动浮窗") : uiText("点击展开，按住拖动浮标")
    }

    final class Handle: NSView {
        var onClick: (() -> Void)?
        var hint = "" {
            didSet { if hint != oldValue, window is EditableHUDPanel { toolTip = hint } }
        }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            (window as? EditableHUDPanel)?.grips.add(self)
            toolTip = window is EditableHUDPanel ? hint : nil
        }

        func containsPointer(_ point: NSPoint, in panel: NSWindow) -> Bool {
            window === panel && !isHiddenOrHasHiddenAncestor && bounds.contains(convert(point, from: nil))
        }

        override var mouseDownCanMoveWindow: Bool { false }
        override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

        override func hitTest(_ point: NSPoint) -> NSView? {
            guard window is EditableHUDPanel, NSApp.currentEvent?.type != .rightMouseDown,
                  NSApp.currentEvent?.modifierFlags.contains(.control) != true else { return nil }
            return super.hitTest(point)
        }

        override func resetCursorRects() {
            if window is EditableHUDPanel { addCursorRect(bounds, cursor: .openHand) }
        }
    }
}

@MainActor
final class FloatingHUDController: NSObject {
    private let panel: EditableHUDPanel
    private let hostingView: NSHostingView<FloatingHUDView>
    // Shared by all dictations in this run. Relaunching starts at the bottom right.
    private var position: HUDPosition?

    init(viewModel: AppViewModel) {
        let rootView = FloatingHUDView(viewModel: viewModel, isDesktop: true)
        let hosting = NSHostingView(rootView: rootView)
        hosting.translatesAutoresizingMaskIntoConstraints = false
        self.hostingView = hosting

        let p = EditableHUDPanel(
            contentRect: NSRect(x: 0, y: 0, width: QingYuTheme.hudWidth, height: 140),
            styleMask: [.borderless, .nonactivatingPanel],
            backing: .buffered,
            defer: false
        )
        p.becomesKeyOnlyIfNeeded = true
        p.isOpaque = false
        p.backgroundColor = .clear
        p.hasShadow = false
        p.level = .floating
        p.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
        p.isMovableByWindowBackground = false
        p.hidesOnDeactivate = false
        p.contentView = hosting
        self.panel = p
        super.init()
        p.onTracking = { [weak viewModel] active in viewModel?.trackHUDInteraction(active) }
        p.onDrop = { [weak self] point in
            guard let self, let screen = NSScreen.screens.first(where: { $0.frame.contains(point) })
                    ?? self.panel.screen ?? NSScreen.main else { return }
            self.position = HUDPosition(frame: self.panel.frame, visible: screen.visibleFrame,
                                        display: screen.hudDisplayID)
            self.positionPanel(size: self.panel.frame.size, screen: screen)
        }
        NotificationCenter.default.addObserver(self, selector: #selector(screenChanged),
                                               name: NSApplication.didChangeScreenParametersNotification, object: nil)
    }

    @objc private func screenChanged() {
        if panel.isVisible { resizeAndPosition() }
    }

    func setEditable(_ editable: Bool) {
        panel.allowsKeyFocus = editable
        if !editable, panel.isKeyWindow {
            panel.makeFirstResponder(nil)
            panel.resignKey()
        }
    }

    var isKeyWindow: Bool { panel.isKeyWindow }

    func show(editable: Bool = false) {
        setEditable(editable)
        resizeAndPosition()
        panel.orderFrontRegardless()
        DispatchQueue.main.async { [weak self] in
            self?.resizeAndPosition()
        }
    }

    func hide() {
        panel.finishTracking()
        panel.allowsKeyFocus = false
        panel.orderOut(nil)
    }

    func resizeAndPosition() {
        hostingView.layoutSubtreeIfNeeded()
        let fitting = hostingView.fittingSize
        let size = NSSize(width: max(140, min(660, ceil(fitting.width))),
                          height: max(56, min(600, ceil(fitting.height))))
        let savedScreen = position?.display.flatMap { id in NSScreen.screens.first { $0.hudDisplayID == id } }
        guard let screen = savedScreen ?? NSScreen.main ?? NSScreen.screens.first else { return }
        positionPanel(size: size, screen: screen)
    }

    private func positionPanel(size: NSSize, screen: NSScreen) {
        let frame = panel.dragOrigin(for: size).map { NSRect(origin: $0, size: size) }
            ?? HUDPosition.frame(for: size, in: screen.visibleFrame, position: position)
        if panel.frame != frame {
            panel.setFrame(frame, display: true, animate: false)
            hostingView.layoutSubtreeIfNeeded()
        }
    }
}
