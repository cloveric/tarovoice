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

/// A feature card for the GitHub homepage. The content is the app's real interface, in the colour of the card's pearl.
struct ReadmeCard<Content: View>: View {
    static var size: CGSize { CGSize(width: 480, height: 404) }
    let title: String
    let note: String
    /// The interface runs on past the lower edge instead of sitting in the middle.
    var bleeds = false
    @ViewBuilder var content: () -> Content
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(title).font(.system(size: 26, weight: .bold)).tracking(-0.3)
                .lineLimit(1).minimumScaleFactor(0.8)
                .padding(.trailing, 58)
            Text(note).font(.system(size: 15.5, weight: .medium)).lineSpacing(4)
                .foregroundStyle(QingYuTheme.inkSecondary)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.top, 9)
            Spacer(minLength: 0)
        }
        .foregroundStyle(QingYuTheme.ink)
        .padding(.leading, 28).padding(.trailing, 24).padding(.top, 26)
        .frame(width: Self.size.width, height: Self.size.height, alignment: .topLeading)
        .overlay(alignment: .topTrailing) {
            PearlView(radius: 17, y: 34, ripples: false, still: true).frame(width: 76, height: 72).padding(.trailing, 10).padding(.top, 5)
        }
        .overlay(alignment: .top) {
            content()
                .frame(width: Self.size.width, height: Self.size.height - (bleeds ? 144 : 150), alignment: bleeds ? .top : .center)
                .padding(.top, bleeds ? 144 : 124)
        }
        .background { ReadmeMist(colour: QingYuTheme.pearl) }
        .clipShape(RoundedRectangle(cornerRadius: 26, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 26, style: .continuous).strokeBorder(QingYuTheme.ink.opacity(scheme == .dark ? 0.12 : 0.07)))
    }
}

/// White sheet behind an interface fragment.
private struct ReadmeSheet: ViewModifier {
    var radius: CGFloat = 16
    @Environment(\.colorScheme) private var scheme

    func body(content: Content) -> some View {
        content
            .clipShape(RoundedRectangle(cornerRadius: radius, style: .continuous))
            // The shadow belongs to the sheet. On the whole view it would also darken the area around the text.
            .background(RoundedRectangle(cornerRadius: radius, style: .continuous).fill(QingYuTheme.surface)
                .shadow(color: ReadmeMist.shadow(scheme, 0.12), radius: 15, y: 7))
    }
}

extension View {
    func readmeSheet(radius: CGFloat = 16) -> some View { modifier(ReadmeSheet(radius: radius)) }

    /// Shows one part of a larger view. `area` is in the view's own points.
    func readmeCrop(_ area: CGRect, of size: CGSize, scale: CGFloat) -> some View {
        frame(width: size.width, height: size.height, alignment: .top)
            .offset(x: -area.minX, y: -area.minY)
            .frame(width: area.width, height: area.height, alignment: .topLeading)
            .clipped()
            .scaleEffect(scale, anchor: .topLeading)
            .frame(width: area.width * scale, height: area.height * scale, alignment: .topLeading)
    }
}

/// A key of the keyboard. It lights up in the colour of the pearl while it is held.
struct ReadmeKey: View {
    let symbol: String
    let name: String
    var pressed = false

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 13, style: .continuous)
        VStack(alignment: .trailing, spacing: 0) {
            Text(symbol).font(.system(size: symbol.count > 1 ? 12.5 : 18, weight: .medium)).padding(.trailing, 4)
            Spacer(minLength: 0)
            Text(name).font(.system(size: 14, weight: .medium)).fixedSize().frame(maxWidth: .infinity)
        }
        .padding(.horizontal, 7).padding(.vertical, 9)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .foregroundStyle(pressed ? QingYuTheme.primaryInk : QingYuTheme.inkSecondary)
        .background { if pressed { shape.fill(QingYuTheme.primaryFill) } else { PorcelainGround(shape: shape) } }
        .overlay { if pressed { shape.strokeBorder(QingYuTheme.mark.opacity(0.75), lineWidth: 1.5) } }
        .shadow(color: pressed ? QingYuTheme.mark.opacity(0.35) : .clear, radius: 11, y: 3)
        .offset(y: pressed ? 2 : 0)
    }
}

/// A text field of another app.
private struct ReadmeField<Words: View>: View {
    let app: String
    @ViewBuilder let words: () -> Words

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(app).font(.system(size: 13.5, weight: .semibold)).foregroundStyle(QingYuTheme.inkTertiary)
            HStack(spacing: 2) { words(); Spacer(minLength: 0) }
                .font(.system(size: 18, weight: .medium)).lineLimit(1).minimumScaleFactor(0.75)
                .frame(height: 26)
        }
        .padding(.horizontal, 20).padding(.vertical, 15)
        .frame(width: 424, alignment: .leading)
        .readmeSheet()
    }
}

private struct ReadmeCaret: View {
    var body: some View { Capsule().fill(QingYuTheme.mark).frame(width: 2.5, height: 23) }
}

// MARK: - Cards

/// The main thing: hold a key, talk, and the words are there.
struct ReadmeDictateCard: View {
    let viewModel: AppViewModel

    var body: some View {
        ReadmeCard(title: readmeText("按住一个键，说完就出字", "Hold a key, talk, done", "キーを押して、話すだけ"),
                   note: readmeText("字直接落在光标处，哪个应用都行。\n用哪个键、怎么按，点一下就能换。",
                                    "Words land at your cursor, in any app.\nClick a key to change it or how it works.",
                                    "どのアプリでも、カーソルの位置に入力。\nキーも押し方も、クリックで変えられます。")) {
            VStack(spacing: 24) {
                HStack(spacing: 9) {
                    ReadmeKey(symbol: "", name: "space").frame(width: 137, height: 72)
                    ReadmeKey(symbol: "⌘", name: "command").frame(width: 94, height: 72)
                    ReadmeKey(symbol: "alt", name: "option", pressed: true).frame(width: 84, height: 72)
                    ReadmeKey(symbol: "⌃", name: "control").frame(width: 82, height: 72)
                }
                VStack(spacing: 0) {
                    DictationKeyRow(viewModel: viewModel)
                    SettingRowDivider()
                    CancelShortcutRow(viewModel: viewModel)
                }
                .frame(width: 470).padding(.vertical, 6)
                .readmeSheet()
                .scaleEffect(424 / 470)
            }
        }
    }
}

struct ReadmeLiveCard: View {
    var body: some View {
        ReadmeCard(title: readmeText("边说，边看见字", "Read along as you speak", "話しながら、文字が見える"),
                   note: readmeText("选 X-ASR，中英文边说边显示。\n说完再按你的词库，整理成定稿。",
                                    "With X-ASR, Chinese and English appear as you\ntalk. Your dictionary then tidies the final text.",
                                    "X-ASR なら中国語と英語をその場で表示。\n話し終えると、辞書を使って整えます。")) {
            VStack(spacing: 24) {
                ReadmeField(app: uiText("备忘录")) {
                    ReadmeCaret()
                    Text(readmeText("下午先过一遍 onboarding 流程，再", "Let’s walk through the onboarding flow and", "Let’s walk through the onboarding flow and"))
                        .foregroundStyle(QingYuTheme.inkTertiary)
                }
                PearlRecording(look: .bar, voice: .listening, title: uiText("正在听"), elapsed: 3.4, location: .local, still: true, done: {}, cancel: {})
                    .scaleEffect(1.25)
            }
        }
    }
}

struct ReadmeLearnCard: View {
    let viewModel: AppViewModel
    let learned: LearnedCorrection

    var body: some View {
        ReadmeCard(title: readmeText("改过一次，它就记住", "Fix it once and it sticks", "一度直せば、次から正しく"),
                   note: readmeText("在输入框里顺手改对就行，不用去设置。\n之后听成这样，它会直接写对。",
                                    "Correct a word right where you type.\nThe next time, QingYu writes it your way.",
                                    "入力欄でそのまま直すだけ。設定は不要です。\n次からは、正しい書き方で入力します。")) {
            VStack(spacing: 18) {
                ReadmeField(app: uiText("备忘录")) {
                    Text(readmeText("请", "Ask ", "資料は"))
                    Text(learned.from).strikethrough().foregroundStyle(QingYuTheme.inkTertiary)
                    Text(" " + learned.to).foregroundStyle(QingYuTheme.accent).fontWeight(.semibold)
                    ReadmeCaret()
                    Text(readmeText("把合同发给我。", " to send me the contract.", " さんに送ってください。"))
                }
                LearningNoticeCapsule(notice: LearningNotice(kind: .learned([learned])), onAction: {}, onClose: {}).scaleEffect(1.18)
                LearningCard(viewModel: viewModel).fixedSize(horizontal: false, vertical: true)
                    .readmeCrop(CGRect(x: 0, y: 0, width: 560, height: InterfaceLanguage.active.resolved() == .chinese ? 76 : InterfaceLanguage.active.resolved() == .japanese ? 84 : 98), of: CGSize(width: 560, height: 520), scale: 424.0 / 560)
                    .readmeSheet()
            }
        }
    }
}

struct ReadmePolishCard: View {
    private var wide: Bool { InterfaceLanguage.active.resolved() != .chinese }

    var body: some View {
        ReadmeCard(title: readmeText("口语变成能发的字", "From spoken to ready to send", "話し言葉を、送れる文章に"),
                   note: readmeText("去掉口水词，改口只留最后一句。\n三档整理程度，也能写自己的要求。",
                                    "Fillers go, and only your final word stays.\nThree levels, plus your own instructions.",
                                    "口ぐせを消し、言い直しは最後だけ残します。\n整え方は 3 段階。自分の指示も加えられます。")) {
            VStack(alignment: .leading, spacing: 15) {
                PearlTabs(items: RewriteIntensity.allCases, selection: .natural, title: { $0.title }) { _ in }
                line(uiText("原话"), uiText("嗯，明天下午两点，不对，三点开评审会，我觉得那个文档还得再改一下，然后我晚点发群里。"))
                line(RewriteIntensity.natural.title, uiText("明天下午三点开评审会。文档还需要再改一下，我晚点发到群里。"), strong: true)
            }
            .padding(20)
            .frame(width: wide ? 480 : 424, alignment: .leading)
            .readmeSheet()
            .scaleEffect(wide ? 424 / 480 : 1)
        }
    }

    /// `SampleLine` for a narrow sheet, where a `Grid` would give both columns half the width.
    private func line(_ label: String, _ text: String, strong: Bool = false) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 10) {
            Text(label).font(.qingYu(.caption)).foregroundStyle(strong ? QingYuTheme.accent : QingYuTheme.inkTertiary)
                .frame(width: wide ? 92 : 60, alignment: .leading)
            Text(text).font(.qingYu(.body, weight: strong ? .semibold : .regular)).lineSpacing(4)
                .foregroundStyle(strong ? QingYuTheme.ink : QingYuTheme.inkSecondary)
                .fixedSize(horizontal: false, vertical: true)
        }
    }
}

/// Tone, translation and both, each with a key of its own.
struct ReadmeToneCard: View {
    let viewModel: AppViewModel

    var body: some View {
        ReadmeCard(title: readmeText("换个语气，换种语言", "Another tone, another language", "口調も、言語も切り替え"),
                   note: readmeText("风格、翻译、翻译＋风格，各配一个键。\n七种风格，中英日韩四种语言。",
                                    "Give tone, translation or both a key each.\nSeven tones. English, Chinese, Japanese, Korean.",
                                    "口調、翻訳、翻訳＋口調に、それぞれキーを。\n7 種類の口調と、日英中韓の 4 言語。")) {
            let main = viewModel.settings.mainShortcuts.map(\.action) // a translation, a tone, and both
            VStack(spacing: 14) {
                VStack(spacing: 0) {
                    ForEach([main[1], main[0], main[2]], id: \.self) { action in
                        if action != main[1] { SettingRowDivider() }
                        ActionShortcutRow(viewModel: viewModel, action: action, main: true).padding(.horizontal, 16).padding(.vertical, 6)
                    }
                }
                .frame(width: 640).padding(.vertical, 5)
                .readmeSheet(radius: 22)
                .scaleEffect(424.0 / 640, anchor: .top)
                .frame(width: 424, height: 164 * 424.0 / 640, alignment: .top)
                VStack(alignment: .leading, spacing: 9) {
                    sample(uiText("原话"), readmeText("这周五前能改好吗", "can you fix it by Friday", "金曜までに直せる？"))
                    sample(main[1].tone?.shortTitle ?? "", readmeText("辛苦啦，方便的话这周五前改好就行～", "Thanks for this! Could you fix it by Friday?", "お疲れさま！金曜までに直せそう？"))
                    sample(main[0].language?.title ?? "", readmeText("Can you have it fixed by Friday?", "金曜までに直せますか？", "Can you fix it by Friday?"))
                }
                .padding(.horizontal, 20).padding(.vertical, 14)
                .frame(width: 424, alignment: .leading)
                .readmeSheet()
            }
        }
    }

    private func sample(_ label: String, _ text: String) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 10) {
            Text(label).font(.qingYu(.caption)).foregroundStyle(QingYuTheme.accent).lineLimit(1).fixedSize()
                .frame(width: InterfaceLanguage.active.resolved() == .chinese ? 62 : InterfaceLanguage.active.resolved() == .japanese ? 122 : 104, alignment: .leading)
            Text(text).font(.qingYu(.action, weight: .medium)).foregroundStyle(QingYuTheme.ink).lineLimit(1).minimumScaleFactor(0.8)
        }
    }
}

struct ReadmeLocalCard: View {
    let viewModel: AppViewModel

    var body: some View {
        ReadmeCard(title: readmeText("声音留在你的电脑里", "Your voice stays on your computer", "声は、自分のパソコンの中だけ"),
                   note: readmeText("四个本机模型随你选，不联网也能听写。\n想用在线服务，也有八种接口。",
                                    "Four local models that work offline.\nPrefer the cloud? There are eight API options.",
                                    "4 つのローカルモデルはオフラインでも使えます。\nオンラインなら 8 種類の API に対応。")) {
            LocalSetupView(viewModel: viewModel)
                .padding(.horizontal, 22).padding(.top, 24).padding(.bottom, 22)
                .frame(width: 530)
                .foregroundStyle(QingYuTheme.ink)
                .readmeSheet(radius: 20)
                .scaleEffect(424.0 / 530)
        }
    }
}

struct ReadmeLanguageCard: View {
    let sessions: [CandidateSession]

    var body: some View {
        ReadmeCard(title: readmeText("说哪种语言，就写哪种语言", "Written in the language you spoke", "話した言語のまま、文字に"),
                   note: readmeText("中英日可以混着说。\n开了 AI 润色，也还是原来的语言。",
                                    "Mix English, Chinese and Japanese.\nAI polish keeps each one as you said it.",
                                    "日本語、英語、中国語を混ぜて話せます。\nAI で整えても、元の言語のままです。"), bleeds: true) {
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
            .scaleEffect(424 / QingYuTheme.hudWidth, anchor: .top)
        }
    }
}

/// What was said is kept: by day, with the original, and recordings that did not get through can be tried again.
struct ReadmeHistoryCard: View {
    let viewModel: AppViewModel

    var body: some View {
        ReadmeCard(title: readmeText("说过的话，不会丢", "Nothing you say gets lost", "話した言葉をなくさない"),
                   note: readmeText("麦克风断开、睡眠或意外退出，录音都还在，\n七天内随时重试。历史按天排好。",
                                    "Microphone gone, sleep or a crash? Retry the\nrecording for 7 days. History is sorted by day.",
                                    "マイク切断、スリープ、強制終了でも録音は残り、\n7 日間やり直せます。履歴は日付順です。"), bleeds: true) {
            HistoryView(viewModel: viewModel)
                .readmeCrop(CGRect(x: 24, y: 66, width: 592, height: 364), of: CGSize(width: 640, height: 620), scale: 424.0 / 592)
        }
    }
}

// MARK: - Wide pictures

/// The eight pearls in a row.
struct ReadmePearls: View {
    static let size = CGSize(width: 1000, height: 236)
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        HStack(spacing: 0) {
            ForEach(PearlColour.allCases) { colour in
                VStack(spacing: 0) {
                    PearlView(radius: 40, y: 72, colour: colour, ripples: false, still: true).frame(width: 118, height: 150)
                    Text(colour.title).font(.system(size: 18, weight: .medium)).foregroundStyle(QingYuTheme.inkSecondary)
                }
                .frame(maxWidth: .infinity)
            }
        }
        .padding(.horizontal, 26).padding(.bottom, 8)
        .frame(width: Self.size.width, height: Self.size.height)
        .background { ReadmeMist(colour: .moon) }
        .clipShape(RoundedRectangle(cornerRadius: 26, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 26, style: .continuous).strokeBorder(QingYuTheme.ink.opacity(scheme == .dark ? 0.12 : 0.07)))
    }
}

/// The Mac window next to the Windows one, which is rendered by the Windows app itself.
struct ReadmePlatforms: View {
    static let size = CGSize(width: 1000, height: 640)
    let mac: NSImage
    let windows: NSImage
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        ZStack(alignment: .topLeading) {
            ReadmeMist(colour: .violet)
            window(mac, radius: 11, scale: 0.63).offset(x: 36, y: 38)
            window(windows, radius: 8, scale: 0.58).offset(x: 280, y: 196)
        }
        .frame(width: Self.size.width, height: Self.size.height, alignment: .topLeading)
        .clipShape(RoundedRectangle(cornerRadius: 26, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 26, style: .continuous).strokeBorder(QingYuTheme.ink.opacity(scheme == .dark ? 0.12 : 0.07)))
    }

    private func window(_ image: NSImage, radius: CGFloat, scale: CGFloat) -> some View {
        Image(nsImage: image).resizable().interpolation(.high)
            .frame(width: image.size.width * scale, height: image.size.height * scale)
            .clipShape(RoundedRectangle(cornerRadius: radius, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: radius, style: .continuous).strokeBorder(scheme == .dark ? .white.opacity(0.16) : .black.opacity(0.10)))
            .shadow(color: ReadmeMist.shadow(scheme, 0.2), radius: 26, y: 12)
    }
}
