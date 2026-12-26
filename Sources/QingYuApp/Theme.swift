import SwiftUI
import AppKit
import QingYuCore

/// TaroBird-aligned design tokens extracted directly from TaroBird's desktop palette system.
/// The pearl is the only look to choose; its eight colours tint the ground of every window.
/// The four older palettes are no longer offered.
@MainActor
enum QingYuTheme {
    @Observable @MainActor final class ThemeState {
        var palette: AppPalette = .pearl
        var pearl = PearlColour.dawn
    }
    private static let state = ThemeState()
    static var currentPalette: AppPalette {
        get { state.palette }
        set { if state.palette != newValue { state.palette = newValue } }
    }

    static var pearl: PearlColour {
        get { state.pearl }
        set { if state.pearl != newValue { state.pearl = newValue } }
    }
    static var isPearl: Bool { currentPalette == .pearl }

    /// Of the button that matters most: a lit porcelain key under the pearl, a plain colour otherwise.
    static var primaryFill: AnyShapeStyle {
        guard isPearl else { return AnyShapeStyle(accentButtonBg) }
        return AnyShapeStyle(LinearGradient(colors: pearl.glow.map { Color(nsColor: nsColor(hex: $0)) }, startPoint: .topLeading, endPoint: .bottomTrailing))
    }
    static var primaryInk: Color {
        guard isPearl else { return accentButtonFg }
        return pearl.onGlowIsLight ? .white : Color(nsColor: nsColor(hex: 0x34313E))
    }
    static func primary(_ on: Bool, else other: Color) -> AnyShapeStyle { on ? primaryFill : AnyShapeStyle(other) }
    /// Small marks: dots, meters.
    static var mark: Color {
        // The dark mark of 墨晶 would vanish on its dark ground.
        isPearl ? dynamic((pearl.mark, pearl == .smoke ? pearl.wordsDark : pearl.mark)) : accent
    }

    static var hudWidth: CGFloat { 522 }
    static var controlHeight: CGFloat { 34 }

    struct PaletteTokens {
        let canvas: (UInt32, UInt32)
        let sidebar: (UInt32, UInt32)
        let surface: (UInt32, UInt32)
        let surfaceSubtle: (UInt32, UInt32)
        let hudBackground: (UInt32, UInt32)
        let border: (UInt32, UInt32)
        let borderStrong: (UInt32, UInt32)
        let ink: (UInt32, UInt32)
        let inkSecondary: (UInt32, UInt32)
        let inkTertiary: (UInt32, UInt32)
        let accent: (UInt32, UInt32)
        let accentSoft: (UInt32, UInt32)
        let accentBorder: (UInt32, UInt32)
        let accentButtonBg: (UInt32, UInt32)
        let accentButtonFg: (UInt32, UInt32)
        let assoc: (UInt32, UInt32)
        let assocSoft: (UInt32, UInt32)
        let assocBorder: (UInt32, UInt32)
    }

    /// A grey as it looks on the ground of the chosen pearl.
    private static func onGround(_ light: UInt32 = 0xFFFFFF, _ dark: UInt32, _ share: Double = 1) -> (UInt32, UInt32) {
        func shift(_ grey: UInt32, _ from: UInt32, _ to: UInt32) -> UInt32 {
            [16, 8, 0].reduce(UInt32(0)) { sum, bit in
                let part = { (value: UInt32) in Double((value >> UInt32(bit)) & 0xFF) }
                return sum | UInt32(min(255, max(0, part(grey) + (part(to) - part(from)) * share)).rounded()) << UInt32(bit)
            }
        }
        return (shift(light, 0xFBFBFC, pearl.ground.0), shift(dark, 0x1B1B1F, pearl.ground.1))
    }
    private static func onGround(_ dark: UInt32) -> (UInt32, UInt32) { onGround(0xFFFFFF, dark, 1) }
    /// Upper and lower end of a porcelain key.
    static func porcelain(dark: Bool) -> [Color] {
        let (top, low) = (onGround(0xFFFFFF, 0x2E2E34), onGround(0xFEFEFE, 0x28282D, 0.7))
        return dark ? [top.1, low.1].map { Color(nsColor: nsColor(hex: $0)) } : [.white, Color(nsColor: nsColor(hex: low.0))]
    }

    private static func tokens(for palette: AppPalette) -> PaletteTokens {
        switch palette {
        case .pearl:
            // The grounds and the ink of the phone keyboard.
            return PaletteTokens(
                canvas: pearl.ground,
                sidebar: pearl.ground,
                surface: (0xFFFFFF, onGround(0x28282E).1),
                surfaceSubtle: onGround(0xF8F8FA, 0x313138, 0.6),
                hudBackground: onGround(0xFEFEFF, 0x26262C, 0.8),
                border: onGround(0xE0E0E8, 0x3A3A43),
                borderStrong: onGround(0xC7C8D2, 0x5A5A66),
                ink: (0x34313E, 0xF2F1F8),
                inkSecondary: (0x55525F, 0xCDCBD8),
                inkTertiary: (0x656271, 0xA5A3B2),
                accent: (pearl.words, pearl.wordsDark),
                accentSoft: onGround(0xF6F6F9, 0x33333B, 0.8),
                accentBorder: onGround(0xD9D9E3, 0x4B4B56),
                accentButtonBg: (pearl.words, pearl.wordsDark),
                accentButtonFg: (0xFFFFFF, 0x1B1B1F),
                assoc: (0x55525F, 0xCDCBD8),
                assocSoft: onGround(0xF6F6F9, 0x33333B, 0.8),
                assocBorder: onGround(0xD9D9E3, 0x4B4B56)
            )
        case .monoWarmGray:
            // TaroBird `mono` + `warm-gray` (--data-soft-light: #f0ede9, --data-accent-light: #554c42)
            return PaletteTokens(
                canvas: (0xF9F8F6, 0x151514),
                sidebar: (0xEFEDE9, 0x1D1C1B),
                surface: (0xFFFFFF, 0x232220),
                surfaceSubtle: (0xF6F5F3, 0x2E2C29),
                hudBackground: (0xFFFFFF, 0x1A1A1A),
                border: (0xE4E0DA, 0x3B3935),
                borderStrong: (0xC6C1BA, 0x59554F),
                ink: (0x171717, 0xEEEEEE),
                inkSecondary: (0x424242, 0xCCCCCC),
                inkTertiary: (0x595959, 0xA8A49E),
                accent: (0x554C42, 0xC4B8A8),
                accentSoft: (0xF0EDE9, 0x2D2A27),
                accentBorder: (0xCFC8BF, 0x524B43),
                accentButtonBg: (0x554C42, 0xEAE5DF),
                accentButtonFg: (0xFFFFFF, 0x171614),
                assoc: (0x5C4C73, 0xC2B3D9),       // TaroBird `mauve` echoing the tiny taro feather
                assocSoft: (0xF1EEF5, 0x2B2633),
                assocBorder: (0xD4CCE0, 0x4E455C)
            )
        case .whiteOrange:
            // TaroBird `white-orange` (--tone-accent-light: #b6530b, --tone-canvas-light: #f4f1f1)
            return PaletteTokens(
                canvas: (0xFCFCFC, 0x191C21),
                sidebar: (0xF4F1F1, 0x14171B),
                surface: (0xFFFFFF, 0x21252B),
                surfaceSubtle: (0xF6F7F9, 0x252A31),
                hudBackground: (0xFFFFFF, 0x1F2329),
                border: (0xE8EAEE, 0x353C45),
                borderStrong: (0xCDD2DA, 0x505B68),
                ink: (0x20242B, 0xEDF0F5),
                inkSecondary: (0x424A56, 0xC7CED8),
                inkTertiary: (0x565F6D, 0xA4AEBB),
                accent: (0xB6530B, 0xEDBA87),
                accentSoft: (0xFFF5EA, 0x372B20),
                accentBorder: (0xF1CFAA, 0x70583C),
                accentButtonBg: (0xB6530B, 0xEDBA87),
                accentButtonFg: (0xFFFFFF, 0x17202B),
                assoc: (0x6B4A8E, 0xC6ADF3),
                assocSoft: (0xF5F0FF, 0x30273F),
                assocBorder: (0xD9C8F5, 0x655080)
            )
        case .whiteViolet:
            // TaroBird `white-violet` (--tone-accent-light: #7550c4, --tone-canvas-light: #f2f1f6)
            return PaletteTokens(
                canvas: (0xFCFCFD, 0x191C21),
                sidebar: (0xF2F1F6, 0x14171B),
                surface: (0xFFFFFF, 0x21252B),
                surfaceSubtle: (0xF6F7F9, 0x252A31),
                hudBackground: (0xFFFFFF, 0x1F2329),
                border: (0xE8EAEE, 0x353C45),
                borderStrong: (0xCDD2DA, 0x505B68),
                ink: (0x20242B, 0xEDF0F5),
                inkSecondary: (0x424A56, 0xC7CED8),
                inkTertiary: (0x565F6D, 0xA4AEBB),
                accent: (0x6442B0, 0xC6ADF3),
                accentSoft: (0xF5F0FF, 0x30273F),
                accentBorder: (0xD9C8F5, 0x655080),
                accentButtonBg: (0x6442B0, 0xC6ADF3),
                accentButtonFg: (0xFFFFFF, 0x17202B),
                assoc: (0x5B4B75, 0xD2C0F0),
                assocSoft: (0xEEE6FC, 0x362C47),
                assocBorder: (0xCFC0EA, 0x5F4D7B)
            )
        case .whiteBlue:
            // TaroBird `white-blue` (--tone-accent-light: #2563eb, --tone-canvas-light: #f0f2f8)
            return PaletteTokens(
                canvas: (0xFCFCFD, 0x191C21),
                sidebar: (0xF0F2F8, 0x14171B),
                surface: (0xFFFFFF, 0x21252B),
                surfaceSubtle: (0xF6F7F9, 0x252A31),
                hudBackground: (0xFFFFFF, 0x1F2329),
                border: (0xE8EAEE, 0x353C45),
                borderStrong: (0xCDD2DA, 0x505B68),
                ink: (0x20242B, 0xEDF0F5),
                inkSecondary: (0x424A56, 0xC7CED8),
                inkTertiary: (0x565F6D, 0xA4AEBB),
                accent: (0x1D4ED8, 0x98BCFF),
                accentSoft: (0xEFF5FF, 0x202C43),
                accentBorder: (0xC4D8FF, 0x435A7E),
                accentButtonBg: (0x1D4ED8, 0x98BCFF),
                accentButtonFg: (0xFFFFFF, 0x17202B),
                assoc: (0x5C4C73, 0xC6ADF3),
                assocSoft: (0xF3F0FA, 0x2B253A),
                assocBorder: (0xD6CCE8, 0x52466B)
            )
        }
    }

    private static func dynamic(_ pair: (UInt32, UInt32)) -> Color {
        Color(nsColor: NSColor(name: nil) { appearance in
            let isDark = appearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
            return nsColor(hex: isDark ? pair.1 : pair.0)
        })
    }

    private static func dynamic(_ keyPath: KeyPath<PaletteTokens, (UInt32, UInt32)>) -> Color {
        let active = currentPalette
        let pair = tokens(for: active)[keyPath: keyPath]
        return dynamic(pair)
    }

    nonisolated private static func nsColor(hex: UInt32, alpha: CGFloat = 1.0) -> NSColor {
        let r = CGFloat((hex >> 16) & 0xFF) / 255.0
        let g = CGFloat((hex >> 8) & 0xFF) / 255.0
        let b = CGFloat(hex & 0xFF) / 255.0
        return NSColor(srgbRed: r, green: g, blue: b, alpha: alpha)
    }

    // Swatch helper for palette picker cards
    static func swatchPair(for palette: AppPalette) -> (rail: Color, accent: Color) {
        let t = tokens(for: palette)
        return (Color(nsColor: nsColor(hex: t.sidebar.0)), Color(nsColor: nsColor(hex: t.accent.0)))
    }

    // Surfaces
    static var canvas: Color { dynamic(\.canvas) }
    static var sidebar: Color { dynamic(\.sidebar) }
    static var surface: Color { dynamic(\.surface) }
    static var surfaceSubtle: Color { dynamic(\.surfaceSubtle) }
    static var hudBackground: Color { dynamic(\.hudBackground) }
    static var border: Color { dynamic(\.border) }
    static var borderStrong: Color { dynamic(\.borderStrong) }

    // Ink
    static var ink: Color { dynamic(\.ink) }
    static var inkSecondary: Color { dynamic(\.inkSecondary) }
    static var inkTertiary: Color { dynamic(\.inkTertiary) }

    // Primary & Accent
    static var accent: Color { dynamic(\.accent) }
    static var accentSoft: Color { dynamic(\.accentSoft) }
    static var accentBorder: Color { dynamic(\.accentBorder) }
    static var accentButtonBg: Color { dynamic(\.accentButtonBg) }
    static var accentButtonFg: Color { dynamic(\.accentButtonFg) }

    // Subtle TaroBird flame-orange highlight (used sparingly on live recording waveform)
    static var birdFlame: Color { dynamic((0xD95816, 0xFF8C42)) }

    // Semantic (TaroBird :root green/orange/red tuned for WCAG >= 5:1, always paired with icons + text)
    static var success: Color { dynamic((0x217038, 0x7AD08E)) }
    static var successSoft: Color { dynamic((0xEBF6EE, 0x182C1E)) }
    static var successBorder: Color { dynamic((0xB4DEC0, 0x2E573A)) }

    static var warning: Color { dynamic((0x9A5608, 0xF0B95B)) }
    static var warningSoft: Color { dynamic((0xFEF5E7, 0x302614)) }
    static var warningBorder: Color { dynamic((0xEED09D, 0x604B25)) }

    /// Everything is fine. Under the pearl that is its own colour, so only what needs attention stands out.
    static var ready: Color { isPearl ? accent : success }
    static var readySoft: Color { isPearl ? accentSoft : successSoft }
    static var readyBorder: Color { isPearl ? accentBorder : successBorder }

    static var danger: Color { dynamic((0xB8302C, 0xFF8A85)) }
    /// Fill of the stop button under a white symbol. `danger` is too light for that in dark mode.
    static let recordingFill = Color(red: 0.71, green: 0.15, blue: 0.14)
    static var dangerSoft: Color { dynamic((0xFDECEC, 0x341919)) }
    static var dangerBorder: Color { dynamic((0xF0B9B7, 0x6B302F)) }

    // Association pill (Taro-mauve / taro-violet accent)
    static var indigo: Color { dynamic(\.assoc) }
    static var indigoSoft: Color { dynamic(\.assocSoft) }
    static var indigoBorder: Color { dynamic(\.assocBorder) }

    static var diffDeleteBg: Color { dynamic((0xFDECEC, 0x3A1B1C)) }
    static var diffInsertBg: Color { dynamic((0xEBF6EE, 0x173120)) }

    static let cardRadius: CGFloat = 16
    static let panelRadius: CGFloat = 14
    static let chipRadius: CGFloat = 8
}

// Layout uses real point sizes so SwiftUI reflows the text and the click targets together.
extension Font {
    enum QingYuStyle: CGFloat {
        case caption = 13, note = 13.5, action = 14, body = 15
        case section = 16, editor = 17, heading = 20, title = 26
    }

    @MainActor static func qingYu(_ style: QingYuStyle, weight: Weight = .regular,
                                  design: Design = .default) -> Font {
        .system(size: style.rawValue, weight: weight, design: design)
    }
}

struct KeycapBadge: View {
    let text: String
    var highlighted: Bool = false

    var body: some View {
        Text(text)
            .font(.qingYu(.caption, weight: .semibold, design: .rounded))
            .monospacedDigit()
            .foregroundStyle(highlighted ? QingYuTheme.accentButtonFg : QingYuTheme.inkSecondary)
            .frame(minWidth: 26, minHeight: 26)
            .padding(.horizontal, 5)
            .background(
                RoundedRectangle(cornerRadius: 6, style: .continuous)
                    .fill(highlighted ? QingYuTheme.accentButtonBg : QingYuTheme.surfaceSubtle)
            )
            .overlay(
                RoundedRectangle(cornerRadius: 6, style: .continuous)
                    .strokeBorder(highlighted ? QingYuTheme.accentButtonBg : QingYuTheme.border, lineWidth: 1)
            )
    }
}

struct SectionCard<Content: View>: View {
    let padding: CGFloat
    @ViewBuilder var content: () -> Content

    init(padding: CGFloat = 18, @ViewBuilder content: @escaping () -> Content) {
        self.padding = padding
        self.content = content
    }

    var body: some View {
        content()
            .padding(padding)
            .porcelain(QingYuTheme.cardRadius)
    }
}

extension View {
    /// A card. Under the pearl it is a porcelain key: no line around it, a light upper edge and a soft shadow.
    @ViewBuilder func porcelain(_ radius: CGFloat) -> some View {
        let shape = RoundedRectangle(cornerRadius: radius, style: .continuous)
        if QingYuTheme.isPearl {
            background(PorcelainGround(shape: shape))
        } else {
            background(shape.fill(QingYuTheme.surface)).overlay(shape.strokeBorder(QingYuTheme.border, lineWidth: 1))
        }
    }
}

struct PorcelainGround<S: InsettableShape>: View {
    let shape: S
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        let dark = scheme == .dark
        shape
            .fill(LinearGradient(colors: QingYuTheme.porcelain(dark: dark),
                                 startPoint: .top, endPoint: .bottom))
            .overlay(shape.strokeBorder(LinearGradient(colors: [.white.opacity(dark ? 0.10 : 1), .white.opacity(dark ? 0.02 : 0.2)], startPoint: .top, endPoint: .bottom), lineWidth: 1))
            .shadow(color: dark ? .black.opacity(0.45) : Color(red: 0.20, green: 0.17, blue: 0.32).opacity(0.13), radius: 0.8, y: 0.8)
            .shadow(color: dark ? .black.opacity(0.30) : Color(red: 0.20, green: 0.17, blue: 0.32).opacity(0.075), radius: 11, y: 5)
    }
}

struct PillTag: View {
    let text: String
    var foreground: Color = QingYuTheme.inkSecondary
    var background: Color = QingYuTheme.surfaceSubtle
    var borderColor: Color = .clear
    var icon: String? = nil

    var body: some View {
        HStack(spacing: 4) {
            if let icon {
                Image(systemName: icon)
                    .font(.qingYu(.caption, weight: .medium))
            }
            Text(text)
                .font(.qingYu(.caption, weight: .medium))
                .lineLimit(1)
        }
        .foregroundStyle(foreground)
        .padding(.horizontal, 8)
        .padding(.vertical, 3.5)
        .background(Capsule().fill(background))
        .overlay(Capsule().strokeBorder(borderColor, lineWidth: borderColor == .clear ? 0 : 1))
        .fixedSize(horizontal: true, vertical: false)
    }
}

extension EngineLocation {
    /// The symbol and the word tell where speech goes. Under the pearl both places have its colour.
    @MainActor var tint: Color {
        switch self {
        case .local: return QingYuTheme.ready
        case .cloud: return QingYuTheme.isPearl ? QingYuTheme.accent : QingYuTheme.warning
        case .simulated: return QingYuTheme.inkTertiary
        }
    }

    @MainActor var tintSoft: Color {
        switch self {
        case .local: return QingYuTheme.readySoft
        case .cloud: return QingYuTheme.isPearl ? QingYuTheme.accentSoft : QingYuTheme.warningSoft
        case .simulated: return QingYuTheme.surfaceSubtle
        }
    }
}

/// Renders explicit local/cloud/simulated badge with both icon and text (never color-only).
struct EngineLocationBadge: View {
    let location: EngineLocation
    var compact: Bool = false

    var body: some View {
        PillTag(
            text: compact ? location.label : location.detailLabel,
            foreground: location.tint,
            background: location.tintSoft,
            icon: location.symbolName
        )
        .accessibilityLabel(uiText("识别位置：\(location.detailLabel)"))
    }
}

/// Renders token-level inline diff with strikethrough deletions and tinted/underlined insertions.
struct InlineDiffView: View {
    let segments: [DiffSegment]

    private var composedText: Text {
        var result = Text("")
        for seg in segments {
            let visible = seg.text.replacingOccurrences(of: "\n", with: " ↵\n")
            switch seg.kind {
            case .unchanged:
                result = result + Text(visible)
                    .foregroundColor(QingYuTheme.ink)
            case .deleted:
                result = result + Text(visible)
                    .strikethrough(true, color: QingYuTheme.danger)
                    .foregroundColor(QingYuTheme.danger)
            case .inserted:
                result = result + Text(visible)
                    .underline(true, color: QingYuTheme.success)
                    .fontWeight(.semibold)
                    .foregroundColor(QingYuTheme.success)
            }
        }
        return result
    }

    var body: some View {
        composedText
            .font(.qingYu(.body))
            .lineSpacing(4.5)
            .fixedSize(horizontal: false, vertical: true)
            .frame(maxWidth: .infinity, alignment: .leading)
            .textSelection(.enabled)
            .accessibilityLabel(uiText("原文与当前结果差异对比"))
    }
}

/// Wrapping horizontal flow layout with vertical row centering.
struct FlowLayout: Layout {
    var spacing: CGFloat = 6
    var lineSpacing: CGFloat = 6

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let maxWidth = proposal.width ?? .infinity
        var x: CGFloat = 0
        var y: CGFloat = 0
        var rowHeight: CGFloat = 0
        var usedWidth: CGFloat = 0

        for view in subviews {
            let ideal = view.sizeThatFits(.unspecified)
            let size = ideal.width > maxWidth ? view.sizeThatFits(.init(width: maxWidth, height: nil)) : ideal
            if x > 0 && x + size.width > maxWidth {
                x = 0
                y += rowHeight + lineSpacing
                rowHeight = 0
            }
            rowHeight = max(rowHeight, size.height)
            x += size.width + spacing
            usedWidth = max(usedWidth, min(x - spacing, maxWidth))
        }
        return CGSize(width: proposal.width ?? usedWidth, height: y + rowHeight)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        var rows: [[(LayoutSubview, CGSize)]] = []
        var currentRow: [(LayoutSubview, CGSize)] = []
        var currentWidth: CGFloat = 0

        for view in subviews {
            let ideal = view.sizeThatFits(.unspecified)
            let size = ideal.width > bounds.width ? view.sizeThatFits(.init(width: bounds.width, height: nil)) : ideal
            if !currentRow.isEmpty && currentWidth + spacing + size.width > bounds.width {
                rows.append(currentRow)
                currentRow = [(view, size)]
                currentWidth = size.width
            } else {
                currentWidth += (currentRow.isEmpty ? 0 : spacing) + size.width
                currentRow.append((view, size))
            }
        }
        if !currentRow.isEmpty { rows.append(currentRow) }

        var y = bounds.minY
        for row in rows {
            let rowHeight = row.map { $0.1.height }.max() ?? 0
            var x = bounds.minX
            for (view, size) in row {
                let offsetY = (rowHeight - size.height) / 2
                view.place(at: CGPoint(x: x, y: y + offsetY), proposal: ProposedViewSize(size))
                x += size.width + spacing
            }
            y += rowHeight + lineSpacing
        }
    }
}
