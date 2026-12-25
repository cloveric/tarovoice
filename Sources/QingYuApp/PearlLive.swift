import AppKit
import QuartzCore
import QingYuCore
import SwiftUI

/// The ball in motion. It flows for a while after somebody was here, then comes to rest and costs nothing.
@MainActor final class PearlLiveView: NSView {
    struct Look: Equatable {
        var radius: CGFloat = 40, y: CGFloat = 60, reach: CGFloat = 1
        var colour = PearlColour.dawn, dark = false, ripples = true
    }

    var look = Look() { didSet { if look != oldValue { wake() } } }
    var voice = PearlMotion.Voice.quiet {
        didSet {
            guard voice != oldValue else { return }
            motion.set(voice)
            if oldValue == .working, voice == .quiet { motion.celebrate() }
            wake()
        }
    }
    var loudness: () -> CGFloat = { 0 }

    private var motion = PearlMotion()
    private var pace: Float = 1
    private var link: CADisplayLink?
    private var last: CFTimeInterval = 0
    private var lastVisit = CACurrentMediaTime()
    /// Waiting for the screen must not hold up the window, so that happens over there, one picture at a time.
    private let drawing = DispatchQueue(label: "qingyu.pearl", qos: .userInteractive)
    private let turn = DispatchSemaphore(value: 1)
    private let metal = CAMetalLayer()
    private static let idle: CFTimeInterval = 20

    override init(frame: NSRect) {
        super.init(frame: frame)
        metal.device = PearlRenderer.shared?.device
        metal.pixelFormat = .bgra8Unorm
        metal.colorspace = CGColorSpace(name: CGColorSpace.sRGB)
        metal.isOpaque = false
        wantsLayer = true
        layerContentsRedrawPolicy = .never
    }
    required init?(coder: NSCoder) { nil }
    override func makeBackingLayer() -> CALayer { metal }
    override var isFlipped: Bool { true }
    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func layout() {
        super.layout()
        let scale = window?.backingScaleFactor ?? 2
        let size = CGSize(width: (bounds.width * scale).rounded(), height: (bounds.height * scale).rounded())
        if metal.contentsScale != scale { metal.contentsScale = scale }
        if metal.drawableSize != size {
            metal.drawableSize = size
            // The screen says a moment later that the window is there. The ball should be in it from the start.
            if window != nil, size.width > 8, size.height > 8, turn.wait(timeout: .now()) == .success { draw() }
        }
        wake()
    }
    override func viewDidChangeBackingProperties() { super.viewDidChangeBackingProperties(); needsLayout = true }
    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        link?.invalidate()
        link = nil
        NotificationCenter.default.removeObserver(self)
        guard let window else { return }
        for name in [NSWindow.didChangeOcclusionStateNotification, NSWindow.didBecomeKeyNotification] {
            NotificationCenter.default.addObserver(self, selector: #selector(visited), name: name, object: window)
        }
        visited()
    }
    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect], owner: self))
    }
    override func mouseEntered(with event: NSEvent) { visited() }

    @objc private func visited() {
        lastVisit = CACurrentMediaTime()
        wake()
    }

    private func wake() {
        guard let window, window.occlusionState.contains(.visible), bounds.width > 4, bounds.height > 4 else { return }
        if link == nil {
            let next = displayLink(target: self, selector: #selector(tick))
            next.add(to: .main, forMode: .common)
            next.isPaused = true
            link = next
        }
        if link?.isPaused == true { last = 0 }
        link?.isPaused = false
    }

    @objc private func tick(_ link: CADisplayLink) {
        guard let window, window.occlusionState.contains(.visible) else { link.isPaused = true; return }
        guard turn.wait(timeout: .now()) == .success else { return }
        let now = link.targetTimestamp, dt = last == 0 ? 1 / 60 : min(0.05, max(0, now - last))
        last = now
        let still = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        let lively = motion.isLively
        let idling = !still && !ProcessInfo.processInfo.isLowPowerModeEnabled && now - lastVisit < Self.idle
        pace = min(1, max(0, pace + Float(lively || idling ? dt * 3 : -dt / 1.2)))
        motion.step(Float(dt), loudness: Float(loudness()), pace: pace)
        draw()
        let rate: Float = lively ? 60 : 30
        link.preferredFrameRateRange = CAFrameRateRange(minimum: rate / 2, maximum: rate, preferred: rate)
        if pace == 0, !lively { link.isPaused = true }
    }

    private func draw() {
        let motion = motion, u = Self.uniforms(motion, look, bounds.size, metal.contentsScale), turn = turn
        nonisolated(unsafe) let layer = metal
        drawing.async {
            defer { turn.signal() }
            autoreleasepool {
                guard let renderer = PearlRenderer.shared, let drawable = layer.nextDrawable(), let buffer = renderer.queue.makeCommandBuffer() else { return }
                renderer.draw(motion, u, into: drawable.texture, buffer)
                buffer.present(drawable)
                buffer.commit()
            }
        }
    }

    static func uniforms(_ motion: PearlMotion, _ look: Look, _ size: CGSize, _ scale: CGFloat) -> PearlUniforms {
        var u = motion.u
        u.res = SIMD2(Float(size.width), Float(size.height))
        u.hero = SIMD2(Float(size.width / 2), Float(look.y))
        u.heroR = Float(look.radius) * (1 + 0.10 * u.press + 0.09 * u.level)
        u.px = Float(scale)
        u.variant = Float(look.colour.index)
        u.dark = look.dark ? 1 : 0
        u.floorOn = look.ripples ? 1 : 0
        u.reach = Float(look.reach)
        return u
    }
}

struct PearlLive: NSViewRepresentable {
    let look: PearlLiveView.Look
    let voice: PearlMotion.Voice
    let loudness: () -> CGFloat

    func makeNSView(context: Context) -> PearlLiveView { PearlLiveView(frame: .zero) }
    func updateNSView(_ view: PearlLiveView, context: Context) {
        view.loudness = loudness
        view.look = look
        view.voice = voice
    }
}
