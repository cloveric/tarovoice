import AppKit
import Metal
import SwiftUI
import QingYuCore

/// The same fields as `Stage` in pearl-shader.txt.
struct PearlUniforms {
    var res = SIMD2<Float>(400, 240), hero = SIMD2<Float>(200, 100)
    var heroR: Float = 50, time: Float = 0, flow: Float = 0, press: Float = 0
    var level: Float = 0, low: Float = 0, mid: Float = 0, slow: Float = 0
    var busy: Float = 0, done: Float = 1, px: Float = 2, variant: Float = 0
    var dark: Float = 0, floorOn: Float = 1, reach: Float = 1, glow: Float = 0
}

/// How the ball moves. The numbers are those of the phone keyboard, so both feel the same.
struct PearlMotion {
    enum Voice { case quiet, listening, working }

    private struct Spring {
        var x: Float = 0, v: Float = 0, to: Float = 0
        let w: Float, z: Float

        init(response: Float, damping: Float) { w = 2 * .pi / response; z = damping }

        mutating func step(_ dt: Float) {
            let h = dt / 4
            for _ in 0..<4 { v += (-w * w * (x - to) - 2 * z * w * v) * h; x += v * h }
        }
    }

    private(set) var u = PearlUniforms()
    /// Loudness, newest first, sixty a second.
    private(set) var history = [Float](repeating: 0, count: 180)
    private(set) var voice = Voice.quiet
    var isLively: Bool { voice != .quiet || u.done < 1 || abs(press.x) + abs(press.v) + abs(busy.x) + u.low + u.slow > 0.02 }
    private var clock: Float = 0
    private var press = Spring(response: 0.42, damping: 0.62)
    private var busy = Spring(response: 0.5, damping: 0.95)
    private var level = Spring(response: 0.16, damping: 0.8)

    mutating func set(_ next: Voice) {
        voice = next
        press.to = next == .listening ? 1 : 0
        busy.to = next == .working ? 1 : 0
    }

    /// The words have arrived.
    mutating func celebrate() { u.done = 0 }

    mutating func step(_ dt: Float, loudness: Float, pace: Float = 1) {
        u.time += dt * pace
        level.to = voice == .listening ? loudness : 0
        level.step(dt)
        u.level = max(0, level.x)
        // What is slow in the voice moves the body, what is sudden its surface.
        let sudden = max(0, u.level - u.low)
        u.low += (0.92 * u.level - u.low) * (1 - exp(-dt * 9))
        u.mid += (min(1, 0.36 * u.level + 1.2 * sudden) - u.mid) * (1 - exp(-dt * 16))
        let loud = min(1, u.level * 1.5)
        u.slow += (loud - u.slow) * (1 - exp(-dt * (loud > u.slow ? 3.0 : 0.9)))
        clock += dt * 60
        while clock >= 1 {
            clock -= 1
            history.removeLast()
            history.insert(u.level, at: 0)
        }
        press.step(dt)
        busy.step(dt)
        u.press = press.x
        u.busy = min(max(busy.x, 0), 1.05)
        u.flow += dt * (0.22 * pace + 0.25 * max(0, u.press) + u.level * 1.5 + u.busy * 0.8)
        if u.done < 1 { u.done = min(1, u.done + dt / 1.25) }
        // The body moves as loudly as the voice is; the glow also answers somebody who speaks softly or far away.
        u.glow = 0.16 * min(max(0, u.press), 1.1) + 0.92 * min(1, pow(u.level * 1.35, 0.75)) + 0.34 * u.busy + (u.done < 1 ? 0.35 * exp(-u.done * 4) : 0)
    }

    /// Half a sentence has been said, or it has been thinking for a moment.
    static func posed(_ voice: Voice) -> PearlMotion {
        var motion = PearlMotion()
        motion.set(voice)
        for i in 0..<150 { motion.step(1 / 60, loudness: sample(at: Double(i) / 60)) }
        return motion
    }

    /// A voice for pictures and demonstrations.
    static func sample(at t: Double) -> Float {
        let syllable = pow(abs(sin(t * 7.3 + 0.6 * sin(t * 2.1))), 0.8)
        return Float(min(1, max(0, syllable * (0.62 + 0.38 * sin(t * 1.7 + 0.4)) * 0.95)))
    }
}

/// Metal device and pipeline. Nil where there is no Metal; a still picture takes the place of the ball then.
final class PearlRenderer: @unchecked Sendable {
    static let shared = PearlRenderer()

    let device: MTLDevice
    let queue: MTLCommandQueue
    let pipeline: MTLRenderPipelineState

    private init?() {
        guard let device = MTLCreateSystemDefaultDevice(), let queue = device.makeCommandQueue(),
              let url = Bundle.module.url(forResource: "pearl-shader", withExtension: "txt"),
              let source = try? String(contentsOf: url, encoding: .utf8) else { return nil }
        let descriptor = MTLRenderPipelineDescriptor()
        do {
            let library = try device.makeLibrary(source: source, options: nil)
            descriptor.vertexFunction = library.makeFunction(name: "quadV")
            descriptor.fragmentFunction = library.makeFunction(name: "pearlF")
            let target = descriptor.colorAttachments[0]!
            target.pixelFormat = .bgra8Unorm
            target.isBlendingEnabled = true
            target.sourceRGBBlendFactor = .one
            target.destinationRGBBlendFactor = .oneMinusSourceAlpha
            target.sourceAlphaBlendFactor = .one
            target.destinationAlphaBlendFactor = .oneMinusSourceAlpha
            pipeline = try device.makeRenderPipelineState(descriptor: descriptor)
        } catch {
            NSLog("The pearl cannot be drawn: \(error)")
            return nil
        }
        self.device = device
        self.queue = queue
    }

    func draw(_ motion: PearlMotion, _ u: PearlUniforms, into texture: MTLTexture, _ buffer: MTLCommandBuffer) {
        let pass = MTLRenderPassDescriptor()
        let target = pass.colorAttachments[0]!
        target.texture = texture
        target.loadAction = .clear
        target.storeAction = .store
        target.clearColor = MTLClearColorMake(0, 0, 0, 0)
        guard let encoder = buffer.makeRenderCommandEncoder(descriptor: pass) else { return }
        var u = u
        encoder.setRenderPipelineState(pipeline)
        encoder.setVertexBytes(&u, length: MemoryLayout<PearlUniforms>.stride, index: 0)
        encoder.setFragmentBytes(&u, length: MemoryLayout<PearlUniforms>.stride, index: 0)
        encoder.setFragmentBytes(motion.history, length: motion.history.count * MemoryLayout<Float>.stride, index: 1)
        encoder.drawPrimitives(type: .triangle, vertexStart: 0, vertexCount: 3)
        encoder.endEncoding()
    }

    func still(_ motion: PearlMotion, _ u: PearlUniforms, scale: CGFloat) -> CGImage? {
        let w = Int(CGFloat(u.res.x) * scale), h = Int(CGFloat(u.res.y) * scale)
        let d = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: .bgra8Unorm, width: w, height: h, mipmapped: false)
        d.usage = .renderTarget
        d.storageMode = .shared
        guard w > 0, h > 0, let texture = device.makeTexture(descriptor: d), let buffer = queue.makeCommandBuffer() else { return nil }
        draw(motion, u, into: texture, buffer)
        buffer.commit()
        buffer.waitUntilCompleted()
        guard buffer.status == .completed else { return nil }
        var bytes = [UInt8](repeating: 0, count: w * h * 4)
        texture.getBytes(&bytes, bytesPerRow: w * 4, from: MTLRegionMake2D(0, 0, w, h), mipmapLevel: 0)
        guard let provider = CGDataProvider(data: Data(bytes) as CFData) else { return nil }
        return CGImage(width: w, height: h, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: w * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!,
                       bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue),
                       provider: provider, decode: nil, shouldInterpolate: true, intent: .defaultIntent)
    }
}

/// The colours of the ball and what goes with them, in the order of the shader. Same as on the phone.
extension PearlColour {
    /// Of a lit key.
    var glow: [UInt32] {
        [[0xFFF1DC, 0xFFDCE2, 0xE9DDFB, 0xD6ECF3], [0xDDF6F2, 0xC9EBF8, 0xBBDCFA, 0xB4CCF4],
         [0xF6F3D2, 0xDCF0CF, 0xBFE8D2, 0xA9DCCB], [0xFFF2E2, 0xFFE0D0, 0xFFCFC8, 0xFBC0C8],
         [0xFBE4F1, 0xEBD6FB, 0xD6C8F9, 0xC4BEF2], [0xFFF3D0, 0xFFE3A8, 0xFFD08C, 0xF9BC82],
         [0xFFFFFF, 0xF8F3F3, 0xECEEF6, 0xDFE6F2], [0x5A5D6B, 0x454856, 0x343743, 0x262833]][index]
    }
    /// Small marks.
    var mark: UInt32 { [0xE79A97, 0x1B7FDB, 0x12936F, 0xF06F6B, 0x7A4BE0, 0xE28416, 0x8FA3C4, 0x343743][index] }
    /// Words on white.
    var words: UInt32 { [0x7D4C93, 0x1560AE, 0x0B6E52, 0xA8473F, 0x6536C8, 0x9A5200, 0x46597C, 0x343743][index] }
    /// Words on the dark ground.
    var wordsDark: UInt32 { [0xE3BDF2, 0x8FC7FF, 0x7EDDB8, 0xFFB0A6, 0xCDB4FF, 0xFFC774, 0xC3D2EE, 0xD5D7E2][index] }
    /// What the ball lies on, by day and at night. Close to white by day: the colour is in the ball and its marks.
    var ground: (UInt32, UInt32) {
        [(0xFDFBFC, 0x231A20), (0xFAFCFD, 0x131D27), (0xFAFCFB, 0x13201A), (0xFDFBFA, 0x261A18),
         (0xFBFBFE, 0x1D192A), (0xFDFCF9, 0x241D12), (0xFBFCFD, 0x1A1E26), (0xFAFBFB, 0x171719)][index]
    }
    var onGlowIsLight: Bool { self == .smoke }
}
