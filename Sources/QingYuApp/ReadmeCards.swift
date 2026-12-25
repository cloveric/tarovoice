import SwiftUI
import AppKit
import QingYuCore

/// Picks the text of a homepage image in the language being rendered.
@MainActor
func readmeText(_ zh: String, _ en: String, _ ja: String) -> String {
    switch InterfaceLanguage.active.resolved() {
    case .english: return en
    case .japanese: return ja
    default: return zh
    }
}

/// A feature card for the GitHub homepage. The content is the app's real interface.
struct ReadmeCard<Content: View>: View {
    static var size: CGSize { CGSize(width: 480, height: 388) }
    let title: String
    let note: String
    /// Moves the line pattern, so that neighbouring cards do not look the same.
    var shift: CGFloat = 0
    @ViewBuilder var content: () -> Content
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(title).font(.system(size: 25, weight: .bold)).tracking(-0.3)
                .lineLimit(1).minimumScaleFactor(0.8)
            Text(note).font(.system(size: 15.5, weight: .medium)).lineSpacing(3)
                .foregroundStyle(ReadmePaper.ink(scheme).opacity(0.7))
                .fixedSize(horizontal: false, vertical: true)
                .padding(.top, 7)
            Spacer(minLength: 0)
        }
        .foregroundStyle(ReadmePaper.ink(scheme))
        .padding(.horizontal, 26).padding(.top, 24)
        .frame(width: Self.size.width, height: Self.size.height, alignment: .topLeading)
        .overlay(alignment: .top) {
            content()
                .frame(width: Self.size.width, height: Self.size.height - 124, alignment: .top)
                .padding(.top, 124)
        }
        .background { ReadmePaper(shift: shift) }
        .clipShape(RoundedRectangle(cornerRadius: 24, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 24, style: .continuous)
            .strokeBorder(ReadmePaper.orange.opacity(scheme == .dark ? 0.22 : 0.16)))
    }
}

/// The warm paper and fine lines shared with `ReadmeBanner`.
struct ReadmePaper: View {
    static let orange = Color(red: 0.86, green: 0.27, blue: 0.04)
    static func ink(_ scheme: ColorScheme) -> Color {
        scheme == .dark ? Color(red: 0.97, green: 0.94, blue: 0.91) : Color(red: 0.16, green: 0.12, blue: 0.10)
    }
    var shift: CGFloat = 0
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        let line = scheme == .dark ? Color(red: 1, green: 0.55, blue: 0.3).opacity(0.17) : Self.orange.opacity(0.17)
        ZStack {
            scheme == .dark ? Color(red: 0.165, green: 0.127, blue: 0.104) : Color(red: 1, green: 0.945, blue: 0.888)
            Canvas { context, size in
                for i in 0..<30 {
                    let t = CGFloat(i) / 29
                    var wave = Path()
                    wave.move(to: CGPoint(x: -10, y: size.height * (0.98 - shift * 0.3) + 60 * t))
                    wave.addCurve(to: CGPoint(x: size.width + 10, y: size.height * (0.16 + shift * 0.25) + 190 * t),
                                  control1: CGPoint(x: size.width * (0.34 + shift * 0.2), y: size.height * 1.02 + 20 * t),
                                  control2: CGPoint(x: size.width * 0.62, y: size.height * (0.2 + shift * 0.3) + 230 * t))
                    context.stroke(wave, with: .color(line), lineWidth: 1)
                }
            }
        }
    }
}

/// White sheet behind an interface fragment.
private struct ReadmeSheet: ViewModifier {
    var radius: CGFloat = 16
    func body(content: Content) -> some View {
        content
            .clipShape(RoundedRectangle(cornerRadius: radius, style: .continuous))
            // The shadow belongs to the sheet. On the whole view it would also darken the area around the text.
            .background(RoundedRectangle(cornerRadius: radius, style: .continuous).fill(QingYuTheme.surface)
                .shadow(color: .black.opacity(0.14), radius: 11, y: 5))
            .overlay(RoundedRectangle(cornerRadius: radius, style: .continuous).strokeBorder(QingYuTheme.border))
    }
}

extension View {
    func readmeSheet(radius: CGFloat = 16) -> some View { modifier(ReadmeSheet(radius: radius)) }

    /// Shows one part of a larger view. `area` is in the view's own points.
    func readmeCrop(_ area: CGRect, of size: CGSize, scale: CGFloat) -> some View {
        frame(width: size.width, height: size.height)
            .offset(x: -area.minX, y: -area.minY)
            .frame(width: area.width, height: area.height, alignment: .topLeading)
            .clipped()
            .scaleEffect(scale, anchor: .topLeading)
            .frame(width: area.width * scale, height: area.height * scale, alignment: .topLeading)
    }
}

// MARK: - Cards

struct ReadmeLearnCard: View {
    let viewModel: AppViewModel
    let record: HistoryRecord
    let draft: String

    var body: some View {
        ReadmeCard(title: readmeText("改过一次，它就记住", "Fix it once and it sticks", "一度直せば、次から正しく"),
                   note: readmeText("把 HY 改回 AGY，勾选要记的词。\nWHY 里的字母不会跟着变。",
                                    "Correct HY to AGY and tick what to remember.\nThe letters in WHY stay as they are.",
                                    "HY を AGY に直し、覚える語を選びます。\nWHY の中の文字は変わりません。")) {
            HistoryRevisionView(viewModel: viewModel, record: record, draft: draft)
                .readmeCrop(CGRect(x: 0, y: 187, width: 560, height: 303), of: CGSize(width: 560, height: 490), scale: 0.764)
                .readmeSheet()
                .padding(.top, 8)
        }
    }
}

struct ReadmeLanguageCard: View {
    let sessions: [CandidateSession]

    var body: some View {
        ReadmeCard(title: readmeText("说哪种语言，就写哪种语言", "Written in the language you spoke", "話した言語のまま、文字に"),
                   note: readmeText("中英日可以混着说。\n开了 AI 润色，也还是原来的语言。",
                                    "Mix English, Chinese and Japanese.\nAI polish keeps each one as you said it.",
                                    "日本語、英語、中国語を混ぜて話せます。\nAI で整えても、元の言語のままです。"), shift: 0.5) {
            // Each reply covers the buttons of the one before it.
            VStack(spacing: -50) {
                ForEach(sessions) { session in
                    CompactCandidateHUD(session: session, activeDrawer: nil, onToggleDrawer: { _ in }, onEditText: { _ in },
                                        onSwitchScene: { _ in }, onToggleEdit: { _ in }, onLearnPair: { _, _ in },
                                        onRestoreRaw: {}, onUseAlternative: { _ in }, onApplyAssociation: { _ in },
                                        onCopy: {}, onCancel: {}, onCommit: {})
                        .frame(width: QingYuTheme.hudWidth)
                }
            }
            .fixedSize()
            .scaleEffect(0.8, anchor: .top)
            .padding(.top, 4)
        }
    }
}

struct ReadmeShortcutCard: View {
    let viewModel: AppViewModel

    var body: some View {
        ReadmeCard(title: readmeText("快捷键自己录", "Record your own shortcut", "キーは自分で決める"),
                   note: readmeText("按住说话，或按一下开始、再按一下结束。\n说到一半想重来，按 Esc 取消。",
                                    "Hold to talk, or press to start and press to stop.\nChanged your mind? Press Esc to cancel.",
                                    "押して話すか、押して開始・もう一度で終了。\nやり直したいときは Esc でキャンセル。"), shift: 1) {
            VStack(spacing: 30) {
                HStack(spacing: 9) {
                    key("", "esc", width: 60)
                    key("", "space", width: 99)
                    key("⌘", "command", width: 84)
                    key("⌥", "option", width: 74, pressed: true)
                    key("⌃", "control", width: 75)
                }
                let wide: CGFloat = InterfaceLanguage.active.resolved() == .chinese ? 428 : 514
                CustomShortcutRow(viewModel: viewModel)
                    .padding(.horizontal, 16).padding(.vertical, 12)
                    .frame(width: wide)
                    .readmeSheet(radius: 14)
                    .scaleEffect(428 / wide)
            }
            .padding(.top, 28)
        }
    }

    private func key(_ symbol: String, _ name: String, width: CGFloat, pressed: Bool = false) -> some View {
        ReadmeKey(symbol: symbol, name: name, pressed: pressed).frame(width: width, height: 78)
    }
}

private struct ReadmeKey: View {
    let symbol: String
    let name: String
    let pressed: Bool

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 12, style: .continuous)
        VStack(alignment: .trailing) {
            Text(symbol).font(.system(size: 20, weight: .medium)).padding(.trailing, 5)
            Spacer(minLength: 0)
            Text(name).font(.system(size: 14, weight: .medium)).fixedSize().frame(maxWidth: .infinity)
        }
        .padding(.horizontal, 6).padding(.vertical, 9)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .foregroundStyle(pressed ? .white : QingYuTheme.inkSecondary)
        .background(pressed ? ReadmePaper.orange : QingYuTheme.surface, in: shape)
        .overlay(shape.strokeBorder(pressed ? ReadmePaper.orange : QingYuTheme.borderStrong.opacity(0.7)))
        .shadow(color: pressed ? ReadmePaper.orange.opacity(0.35) : .black.opacity(0.12), radius: pressed ? 12 : 3, y: pressed ? 4 : 2)
    }
}

struct ReadmeLocalCard: View {
    let viewModel: AppViewModel

    var body: some View {
        ReadmeCard(title: readmeText("识别可以全在本机", "Transcribe on your own computer", "パソコンの中だけで文字起こし"),
                   note: readmeText("SenseVoice 用 CPU 就能跑，也可以换千问。\n想用在线服务，有八种接口可选。",
                                    "SenseVoice runs on a CPU, or switch to Qwen3-ASR.\nPrefer the cloud? Pick one of eight API options.",
                                    "SenseVoice は CPU で動き、Qwen3-ASR も選べます。\nオンラインなら 8 種類の API に対応。"), shift: 0.25) {
            VStack(spacing: 10) {
                VoiceIllustration(symbol: "laptopcomputer")
                LocalSetupView(viewModel: viewModel)
            }
            .padding(.horizontal, 26).padding(.top, 12).padding(.bottom, 18)
            .frame(width: 594)
            .foregroundStyle(QingYuTheme.ink)
            .readmeSheet(radius: 20)
            .scaleEffect(0.72, anchor: .top)
            .padding(.top, 8)
        }
    }
}

struct ReadmePolishCard: View {
    var body: some View {
        let tone = RewriteToneStyle.warm
        ReadmeCard(title: readmeText("口语变成能发的字", "From spoken to ready to send", "話し言葉を、送れる文章に"),
                   note: readmeText("三档整理程度，七种语气，也能写自己的要求。\n本机模型和自己的 API Key 都能用。",
                                    "Three levels, seven tones and your own instructions.\nUse a local model or your own API key.",
                                    "整え方は 3 段階、トーンは 7 種類。指示も追加できます。\nローカルモデルでも、自分の API キーでも。"), shift: 0.75) {
            VStack(alignment: .leading, spacing: 14) {
                SegmentedPicker(RewriteIntensity.allCases, selection: .natural, minWidth: 100, title: { $0.title }) { _ in }
                line(uiText("原话"), uiText("嗯，明天下午两点，不对，三点开评审会，我觉得那个文档还得再改一下，然后我晚点发群里。"))
                line(RewriteIntensity.natural.title, uiText("明天下午三点开评审会。文档还需要再改一下，我晚点发到群里。"), strong: true)
                // The English sample above already fills the card.
                if InterfaceLanguage.active.resolved() != .english, let sample = tone.samplePreview {
                    line(tone.shortTitle, sample)
                }
            }
            .padding(18)
            .frame(width: 428, alignment: .leading)
            .readmeSheet()
            .padding(.top, 8)
        }
    }

    /// `SampleLine` for a narrow sheet, where a `Grid` would give both columns half the width.
    private func line(_ label: String, _ text: String, strong: Bool = false) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 10) {
            Text(label).font(.qingYu(.caption)).foregroundStyle(QingYuTheme.inkTertiary)
                .frame(width: InterfaceLanguage.active.resolved() == .chinese ? 60 : 92, alignment: .leading)
            Text(text).font(.qingYu(.action, weight: strong ? .semibold : .regular)).lineSpacing(3)
                .foregroundStyle(strong ? QingYuTheme.ink : QingYuTheme.inkSecondary)
                .fixedSize(horizontal: false, vertical: true)
        }
    }
}

struct ReadmeThemeCard: View {
    /// The same panel, captured once per colour.
    let panels: [NSImage]

    var body: some View {
        ReadmeCard(title: readmeText("八种颜色的珠", "Eight colors, one pearl", "8 色から選べる珠"),
                   note: readmeText("窗口的底色跟着变，深浅都有。\n说话时，它跟着声音发光。",
                                    "The window takes on its color, light or dark.\nIt glows with your voice as you speak.",
                                    "画面の色も変わり、ライトもダークも。\n話すと声に合わせて光ります。"), shift: 0.1) {
            ZStack(alignment: .topLeading) {
                ForEach(panels.indices, id: \.self) { index in
                    let image = panels[index]
                    Image(nsImage: image).resizable()
                        .frame(width: image.size.width * 0.78, height: image.size.height * 0.78)
                        .shadow(color: .black.opacity(0.16), radius: 12, x: -3, y: 5)
                        .offset(x: CGFloat(index) * 44, y: CGFloat(index) * 10)
                }
            }
            .frame(width: 428, alignment: .topLeading)
            .padding(.top, 8)
        }
    }
}

/// The Mac window next to the Windows one, which is rendered by the Windows app itself.
struct ReadmePlatforms: View {
    static let size = CGSize(width: 1000, height: 610)
    let mac: NSImage
    let windows: NSImage
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        ZStack(alignment: .topLeading) {
            ReadmePaper(shift: 0.3)
            window(mac, radius: 11, scale: 0.62).offset(x: 34, y: 34)
            window(windows, radius: 8, scale: 0.58).offset(x: 282, y: 178)
        }
        .frame(width: Self.size.width, height: Self.size.height, alignment: .topLeading)
        .clipShape(RoundedRectangle(cornerRadius: 24, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 24, style: .continuous)
            .strokeBorder(ReadmePaper.orange.opacity(scheme == .dark ? 0.22 : 0.16)))
    }

    private func window(_ image: NSImage, radius: CGFloat, scale: CGFloat) -> some View {
        Image(nsImage: image).resizable().interpolation(.high)
            .frame(width: image.size.width * scale, height: image.size.height * scale)
            .clipShape(RoundedRectangle(cornerRadius: radius, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: radius, style: .continuous).strokeBorder(scheme == .dark ? .white.opacity(0.16) : .black.opacity(0.14)))
            .shadow(color: .black.opacity(0.2), radius: 22, y: 10)
    }
}
