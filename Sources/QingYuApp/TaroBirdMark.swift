import SwiftUI
import AppKit

private final class QingYuResourceAnchor {}

@MainActor
private enum QingYuAppIconLoader {
    static let image: NSImage? = {
        let candidates: [URL?] = [
            Bundle.main.url(forResource: "AppIcon", withExtension: "png"),
            Bundle.main.url(forResource: "QingYuIME_QingYuApp", withExtension: "bundle")
                .flatMap(Bundle.init(url:))?
                .url(forResource: "AppIcon", withExtension: "png"),
            Bundle.main.bundleURL
                .appendingPathComponent("QingYuIME_QingYuApp.bundle")
                .appendingPathComponent("AppIcon.png"),
            Bundle(for: QingYuResourceAnchor.self)
                .bundleURL
                .deletingLastPathComponent()
                .appendingPathComponent("QingYuIME_QingYuApp.bundle")
                .appendingPathComponent("AppIcon.png")
        ]
        for url in candidates.compactMap({ $0 }) {
            if FileManager.default.fileExists(atPath: url.path), let img = NSImage(contentsOf: url) {
                return img
            }
        }
        return nil
    }()
}

/// The pearl phoenix artwork with a separate recording dot.
/// The vector mark is a fallback for builds without the bundled PNG.
struct QingYuLogoMark: View {
    var size: CGFloat = 28
    var isRecording: Bool = false
    var showSoundWaves: Bool = true
    var preferVector: Bool = false

    var body: some View {
        ZStack(alignment: .topTrailing) {
            if !preferVector, let nsImage = QingYuAppIconLoader.image {
                Image(nsImage: nsImage)
                    .resizable()
                    .interpolation(.high)
                    .aspectRatio(contentMode: .fill)
                    .frame(width: size, height: size)
                    .clipShape(RoundedRectangle(cornerRadius: size * 0.23, style: .continuous))
                    .overlay(
                        RoundedRectangle(cornerRadius: size * 0.23, style: .continuous)
                            .strokeBorder(Color.black.opacity(0.08), lineWidth: max(0.6, size * 0.018))
                    )
            } else {
                vectorMark
            }

            if isRecording {
                let dot = max(7, min(14, size * 0.26))
                Circle()
                    .fill(Color(red: 0.98, green: 0.215, blue: 0.195))
                    .frame(width: dot, height: dot)
                    .padding(1.5)
                    .background(QingYuTheme.hudBackground, in: Circle())
                    .offset(x: dot * 0.35, y: -dot * 0.35)
            }
        }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }

    private var vectorMark: some View {
        Canvas { ctx, canvasSize in
            let s = min(canvasSize.width, canvasSize.height)
            let p = { (x: CGFloat, y: CGFloat) in CGPoint(x: x * s, y: y * s) }
            let r = { (x: CGFloat, y: CGFloat, w: CGFloat, h: CGFloat) in
                CGRect(x: x * s, y: y * s, width: w * s, height: h * s)
            }

            // 1. Soft warm-stone squircle background (matching TaroBird app icon)
            let bgRect = CGRect(origin: .zero, size: CGSize(width: s, height: s))
            let bgPath = Path(roundedRect: bgRect, cornerRadius: s * 0.24, style: .continuous)
            ctx.fill(
                bgPath,
                with: .linearGradient(
                    Gradient(colors: [
                        Color(red: 0.92, green: 0.90, blue: 0.88),
                        Color(red: 0.87, green: 0.84, blue: 0.81)
                    ]),
                    startPoint: p(0.2, 0.0),
                    endPoint: p(0.8, 1.0)
                )
            )

            ctx.clip(to: bgPath)

            // 2. Signature tail feathers (golden upper + signature taro-lavender lower tip)
            if s >= 24 {
                var tailUpper = Path()
                tailUpper.move(to: p(0.72, 0.88))
                tailUpper.addQuadCurve(to: p(0.92, 0.44), control: p(0.96, 0.72))
                tailUpper.addQuadCurve(to: p(0.82, 0.56), control: p(0.82, 0.45))
                tailUpper.addQuadCurve(to: p(0.70, 0.84), control: p(0.86, 0.70))
                tailUpper.closeSubpath()
                ctx.fill(tailUpper, with: .color(Color(red: 0.91, green: 0.27, blue: 0.09)))

                var tailGold = Path()
                tailGold.move(to: p(0.84, 0.56))
                tailGold.addQuadCurve(to: p(0.97, 0.36), control: p(0.96, 0.50))
                tailGold.addQuadCurve(to: p(0.82, 0.52), control: p(0.83, 0.39))
                tailGold.closeSubpath()
                ctx.fill(tailGold, with: .color(Color(red: 1.0, green: 0.82, blue: 0.14)))

                // Taro-purple accent feather tip (family echo of TaroBird logo)
                var tailTaro = Path()
                tailTaro.move(to: p(0.84, 0.70))
                tailTaro.addQuadCurve(to: p(0.99, 0.56), control: p(0.98, 0.68))
                tailTaro.addQuadCurve(to: p(0.85, 0.65), control: p(0.87, 0.56))
                tailTaro.closeSubpath()
                ctx.fill(tailTaro, with: .color(Color(red: 0.70, green: 0.54, blue: 0.94)))
            }

            // 3. Double flame crest (golden back plume + vermilion front plume)
            var crestBack = Path()
            crestBack.move(to: p(0.42, 0.38))
            crestBack.addCurve(to: p(0.78, 0.10), control1: p(0.44, 0.16), control2: p(0.74, 0.22))
            crestBack.addCurve(to: p(0.54, 0.38), control1: p(0.86, 0.22), control2: p(0.70, 0.38))
            crestBack.closeSubpath()
            ctx.fill(crestBack, with: .color(Color(red: 1.0, green: 0.82, blue: 0.14)))

            var crestLeft = Path()
            crestLeft.move(to: p(0.42, 0.39))
            crestLeft.addCurve(to: p(0.50, 0.18), control1: p(0.36, 0.30), control2: p(0.40, 0.21))
            crestLeft.addQuadCurve(to: p(0.44, 0.39), control: p(0.45, 0.28))
            crestLeft.closeSubpath()
            ctx.fill(crestLeft, with: .color(Color(red: 0.91, green: 0.27, blue: 0.09)))

            var crestMid = Path()
            crestMid.move(to: p(0.43, 0.39))
            crestMid.addCurve(to: p(0.85, 0.30), control1: p(0.54, 0.20), control2: p(0.74, 0.36))
            crestMid.addCurve(to: p(0.47, 0.41), control1: p(0.80, 0.42), control2: p(0.62, 0.31))
            crestMid.closeSubpath()
            ctx.fill(crestMid, with: .color(Color(red: 0.91, green: 0.27, blue: 0.09)))

            // 4. Plump round flame-orange body
            let bodyPath = Path(ellipseIn: r(0.06, 0.32, 0.72, 0.72))
            ctx.fill(
                bodyPath,
                with: .linearGradient(
                    Gradient(colors: [
                        Color(red: 1.0, green: 0.50, blue: 0.11),
                        Color(red: 0.96, green: 0.43, blue: 0.09)
                    ]),
                    startPoint: p(0.3, 0.32),
                    endPoint: p(0.6, 1.0)
                )
            )

            // 5. Fluffy warm-cream scalloped belly
            var belly = Path()
            belly.addEllipse(in: r(0.01, 0.65, 0.26, 0.40))
            belly.addEllipse(in: r(0.18, 0.69, 0.26, 0.38))
            belly.addEllipse(in: r(0.35, 0.74, 0.26, 0.34))
            ctx.fill(belly, with: .color(Color(red: 0.99, green: 0.95, blue: 0.91)))

            // 6. Wing (vermilion rounded tear with soft cream highlight)
            ctx.drawLayer { layer in
                layer.translateBy(x: s * 0.62, y: s * 0.80)
                layer.rotate(by: .degrees(-26))
                let wing = Path(ellipseIn: CGRect(x: -s * 0.14, y: -s * 0.17, width: s * 0.28, height: s * 0.34))
                layer.fill(wing, with: .color(Color(red: 0.91, green: 0.27, blue: 0.09)))
                if s >= 24 {
                    let hi = Path(ellipseIn: CGRect(x: -s * 0.02, y: -s * 0.10, width: s * 0.13, height: s * 0.09))
                    layer.fill(hi, with: .color(Color(red: 0.99, green: 0.95, blue: 0.91)))
                    let tip = Path(ellipseIn: CGRect(x: s * 0.02, y: s * 0.04, width: s * 0.11, height: s * 0.12))
                    layer.fill(tip, with: .color(Color(red: 1.0, green: 0.82, blue: 0.14)))
                }
            }

            // 7. Two expressive dark-ink tilted oval eyes
            let eyeColor = Color(red: 0.11, green: 0.10, blue: 0.09)
            ctx.drawLayer { layer in
                layer.translateBy(x: s * 0.24, y: s * 0.50)
                layer.rotate(by: .degrees(24))
                layer.fill(Path(ellipseIn: CGRect(x: -s * 0.038, y: -s * 0.062, width: s * 0.076, height: s * 0.124)), with: .color(eyeColor))
            }
            ctx.drawLayer { layer in
                layer.translateBy(x: s * 0.45, y: s * 0.57)
                layer.rotate(by: .degrees(24))
                layer.fill(Path(ellipseIn: CGRect(x: -s * 0.038, y: -s * 0.062, width: s * 0.076, height: s * 0.124)), with: .color(eyeColor))
            }

            // 8. Cute golden diamond beak
            var beak = Path()
            beak.move(to: p(0.32, 0.50))
            beak.addQuadCurve(to: p(0.39, 0.57), control: p(0.37, 0.52))
            beak.addQuadCurve(to: p(0.31, 0.60), control: p(0.35, 0.60))
            beak.addQuadCurve(to: p(0.27, 0.53), control: p(0.28, 0.57))
            beak.closeSubpath()
            ctx.fill(beak, with: .color(Color(red: 1.0, green: 0.82, blue: 0.14)))

            // 9. Delicate speech-wave arcs at upper-left (voice-input sibling motif)
            if showSoundWaves {
                let waveColor = isRecording
                    ? Color(red: 0.88, green: 0.26, blue: 0.12)
                    : Color(red: 0.35, green: 0.31, blue: 0.27).opacity(0.62)
                var w1 = Path()
                w1.addArc(center: p(0.25, 0.31), radius: s * 0.10, startAngle: .degrees(190), endAngle: .degrees(258), clockwise: false)
                ctx.stroke(w1, with: .color(waveColor), style: StrokeStyle(lineWidth: max(1.2, s * 0.048), lineCap: .round))

                var w2 = Path()
                w2.addArc(center: p(0.25, 0.31), radius: s * 0.175, startAngle: .degrees(186), endAngle: .degrees(262), clockwise: false)
                ctx.stroke(w2, with: .color(waveColor.opacity(0.72)), style: StrokeStyle(lineWidth: max(1.1, s * 0.042), lineCap: .round))
            }

            // Crisp hairline rim
            ctx.stroke(bgPath, with: .color(Color.black.opacity(0.08)), lineWidth: max(0.8, s * 0.025))
        }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }
}

/// Restrained monochrome TaroBird crest-and-bird silhouette for empty states.
struct TaroBirdSilhouette: View {
    var size: CGFloat = 40
    var tint: Color = QingYuTheme.inkTertiary
    var opacity: Double = 0.50

    var body: some View {
        Canvas { ctx, canvasSize in
            let s = min(canvasSize.width, canvasSize.height)
            let p = { (x: CGFloat, y: CGFloat) in CGPoint(x: x * s, y: y * s) }

            var bodyPath = Path()
            bodyPath.addEllipse(in: CGRect(x: s * 0.18, y: s * 0.34, width: s * 0.56, height: s * 0.50))
            ctx.fill(bodyPath, with: .color(tint))

            var crest = Path()
            crest.move(to: p(0.45, 0.36))
            crest.addCurve(to: p(0.74, 0.14), control1: p(0.48, 0.18), control2: p(0.68, 0.24))
            crest.addCurve(to: p(0.56, 0.38), control1: p(0.78, 0.26), control2: p(0.66, 0.36))
            crest.closeSubpath()
            ctx.fill(crest, with: .color(tint))

            var beak = Path()
            beak.move(to: p(0.20, 0.53))
            beak.addLine(to: p(0.09, 0.58))
            beak.addLine(to: p(0.20, 0.63))
            beak.closeSubpath()
            ctx.fill(beak, with: .color(tint))

            var tail = Path()
            tail.move(to: p(0.71, 0.68))
            tail.addQuadCurve(to: p(0.91, 0.48), control: p(0.90, 0.66))
            ctx.stroke(tail, with: .color(tint), style: StrokeStyle(lineWidth: max(1.6, s * 0.06), lineCap: .round))

            // Two quiet sound-wave arcs (drawn outside the bird with zero overlap)
            var w1 = Path()
            w1.addArc(center: p(0.18, 0.56), radius: s * 0.14, startAngle: .degrees(145), endAngle: .degrees(215), clockwise: false)
            ctx.stroke(w1, with: .color(tint), style: StrokeStyle(lineWidth: max(1.3, s * 0.045), lineCap: .round))
        }
        .frame(width: size, height: size)
        .opacity(opacity)
        .accessibilityHidden(true)
    }
}
