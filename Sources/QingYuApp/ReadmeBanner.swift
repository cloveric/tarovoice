import SwiftUI
import QingYuCore

/// One moment of the moving banner: a key goes down, somebody speaks, and the words arrive.
struct ReadmeMoment {
    var spoken = 0
    var voice = PearlMotion.Voice.quiet
    var elapsed: TimeInterval = 0
    var written = false
    var caret = true

    static let framesPerSecond = 15.0
    static let frames = 108
    private static let down = 0.6, up = 3.9, arrived = 4.6

    /// What the still banner shows.
    static let still = ReadmeMoment(spoken: .max, voice: .listening, elapsed: 2.8, written: true)

    init(spoken: Int = 0, voice: PearlMotion.Voice = .quiet, elapsed: TimeInterval = 0, written: Bool = false, caret: Bool = true) {
        (self.spoken, self.voice, self.elapsed, self.written, self.caret) = (spoken, voice, elapsed, written, caret)
    }

    init(frame: Int, parts: Int) {
        let t = Double(frame) / Self.framesPerSecond
        voice = t < Self.down ? .quiet : t < Self.up ? .listening : t < Self.arrived ? .working : .quiet
        elapsed = min(max(0, t - Self.down), Self.up - Self.down)
        let said = (t - Self.down - 0.35) / (Self.up - Self.down - 0.7)
        spoken = t < Self.down ? 0 : max(0, min(parts, Int((said * Double(parts)).rounded(.up))))
        written = t >= Self.arrived
        caret = written ? t.truncatingRemainder(dividingBy: 1) < 0.6 : true
    }

    static func loudness(_ t: Double) -> Float {
        t > down + 0.3 && t < up - 0.25 ? PearlMotion.sample(at: t) : 0
    }
}

/// The message is an example. Pearl, clock and key are the views the app itself uses.
struct ReadmeBanner: View {
    static let size = CGSize(width: 1200, height: 520)
    var moment = ReadmeMoment.still
    /// A card of its own, or part of a larger picture.
    var framed = true
    @Environment(\.colorScheme) private var scheme
    private var dark: Bool { scheme == .dark }

    private struct Copy {
        let line1, line2, note, key, app, friend, asked, written: String
        let spoken: [String]
    }

    private static var copy: Copy {
        switch InterfaceLanguage.active.resolved() {
        case .english:
            return Copy(line1: "Say it.", line2: "It’s written.", note: "Hold a key and talk. Your words land\nat the cursor, tidied up.", key: "Hold to talk",
                        app: "Team chat", friend: "Mia", asked: "When is the review?", written: "The review is at 3:30 tomorrow.",
                        spoken: ["um, ", "the review ", "is at two… ", "no, ", "three thirty ", "tomorrow"])
        case .japanese:
            return Copy(line1: "話すだけで、", line2: "文章になる。", note: "キーを押して話すと、整った文章が\nカーソルの位置に入ります。", key: "押して話す",
                        app: "チームチャット", friend: "美咲", asked: "レビュー会は何時から？", written: "レビュー会は明日の15時半からです。",
                        spoken: ["えっと、", "レビュー会は", "明日の14時、", "いや、", "15時半から", "です"])
        default:
            return Copy(line1: "说出来，", line2: "就写好了。", note: "按住一个键说话，整理好的文字\n直接落在光标处。", key: "按住说话",
                        app: "团队聊天", friend: "小满", asked: "评审会改到几点了？", written: "评审会改到明天下午三点半。",
                        spoken: ["嗯，", "评审会", "改到明天下午", "两点，", "不对，", "三点半"])
        }
    }
    static var parts: Int { copy.spoken.count }

    var body: some View {
        let copy = Self.copy
        let content = HStack(spacing: 0) {
            words(copy).frame(width: 520, alignment: .leading)
            scene(copy).frame(width: 552)
        }
        .padding(.leading, 64).padding(.trailing, 64)
        .foregroundStyle(QingYuTheme.ink)
        .frame(width: Self.size.width, height: Self.size.height)
        if framed {
            content.background { ReadmeMist(colour: .dawn) }
                .clipShape(RoundedRectangle(cornerRadius: 30, style: .continuous))
                .overlay(RoundedRectangle(cornerRadius: 30, style: .continuous).strokeBorder(QingYuTheme.ink.opacity(dark ? 0.12 : 0.07)))
        } else {
            content
        }
    }

    private func words(_ copy: Copy) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 13) {
                QingYuLogoMark(size: 56)
                Text(uiText("清语输入法")).font(.system(size: 27, weight: .bold))
                Text("TaroVoice").font(.system(size: 20, weight: .medium)).foregroundStyle(QingYuTheme.inkTertiary)
            }
            Spacer()
            VStack(alignment: .leading, spacing: 2) {
                Text(copy.line1)
                Text(copy.line2).foregroundStyle(QingYuTheme.accent)
            }
            .font(.system(size: 72, weight: .bold)).tracking(-2).lineLimit(1).minimumScaleFactor(0.7)
            Text(copy.note).font(.system(size: 20, weight: .medium)).lineSpacing(6)
                .foregroundStyle(QingYuTheme.inkSecondary).padding(.top, 18)
            Spacer()
            HStack(spacing: 12) {
                Image(systemName: "apple.logo")
                Text("macOS")
                Text("·").foregroundStyle(QingYuTheme.inkTertiary)
                Grid(horizontalSpacing: 2, verticalSpacing: 2) {
                    ForEach(0..<2) { _ in
                        GridRow { Rectangle().frame(width: 8, height: 8); Rectangle().frame(width: 8, height: 8) }
                    }
                }
                Text("Windows")
            }
            .font(.system(size: 19, weight: .semibold)).foregroundStyle(QingYuTheme.inkSecondary)
        }
        .padding(.vertical, 58)
    }

    private func scene(_ copy: Copy) -> some View {
        VStack(spacing: 0) {
            VStack(alignment: .leading, spacing: 0) {
                HStack(spacing: 9) {
                    Image(systemName: "bubble.left.and.bubble.right.fill").foregroundStyle(QingYuTheme.mark)
                    Text(copy.app).foregroundStyle(QingYuTheme.inkSecondary)
                    Spacer()
                    Image(systemName: "ellipsis").foregroundStyle(QingYuTheme.inkTertiary)
                }
                .font(.system(size: 16, weight: .semibold))
                HStack(alignment: .firstTextBaseline, spacing: 10) {
                    Text(copy.friend).font(.system(size: 15, weight: .medium)).foregroundStyle(QingYuTheme.inkTertiary)
                    Text(copy.asked).font(.system(size: 18)).padding(.horizontal, 14).padding(.vertical, 8)
                        .background(QingYuTheme.ink.opacity(dark ? 0.09 : 0.05), in: RoundedRectangle(cornerRadius: 13, style: .continuous))
                }
                .padding(.top, 17)
                HStack(spacing: 2) {
                    if moment.written { Text(copy.written) }
                    Capsule().fill(QingYuTheme.mark).frame(width: 2.5, height: 27).opacity(moment.caret ? 1 : 0)
                    Spacer(minLength: 0)
                }
                .font(.system(size: 23, weight: .medium)).lineLimit(1).minimumScaleFactor(0.8)
                .padding(.horizontal, 17).frame(height: 56)
                .background(RoundedRectangle(cornerRadius: 14, style: .continuous).fill(dark ? QingYuTheme.canvas : .white))
                .overlay(RoundedRectangle(cornerRadius: 14, style: .continuous).strokeBorder(QingYuTheme.mark.opacity(0.55), lineWidth: 1.5))
                .padding(.top, 15)
            }
            .padding(.horizontal, 24).padding(.vertical, 20)
            .frame(width: 528)
            .background(RoundedRectangle(cornerRadius: 24, style: .continuous).fill(QingYuTheme.surface)
                .shadow(color: ReadmeMist.shadow(scheme, 0.13), radius: 26, y: 12))

            Text(copy.spoken.prefix(moment.spoken).joined())
                .font(.system(size: 18, weight: .medium)).foregroundStyle(QingYuTheme.inkSecondary)
                .frame(height: 26).padding(.top, 20)
                .opacity(moment.written && moment.voice == .quiet ? 0.45 : 1)

            HStack(alignment: .center, spacing: 0) {
                VStack(spacing: 9) {
                    ReadmeKey(symbol: "alt", name: "option", pressed: moment.voice == .listening).frame(width: 84, height: 66)
                    Text(copy.key).font(.system(size: 15, weight: .medium)).foregroundStyle(QingYuTheme.inkSecondary).fixedSize()
                }
                .frame(width: 130)
                ZStack(alignment: .bottom) {
                    PearlView(radius: 50, y: 88, voice: moment.voice, reach: 1.1).frame(width: 300, height: 194).padding(.top, -8)
                    pill
                }
                .frame(width: 268, height: 186)
                Color.clear.frame(width: 130, height: 10)
            }
            .padding(.top, 2)
        }
        .padding(.top, 6)
    }

    @ViewBuilder private var pill: some View {
        if moment.voice != .quiet {
            let tenths = Int(moment.elapsed * 10 + 0.01)
            HStack(spacing: 8) {
                Text(moment.voice == .listening ? uiText("正在听") : uiText("正在识别")).foregroundStyle(QingYuTheme.ink)
                Text(String(format: "%d:%02d.%d", tenths / 600, tenths % 600 / 10, tenths % 10)).monospacedDigit().foregroundStyle(QingYuTheme.inkTertiary)
                Image(systemName: EngineLocation.local.symbolName).foregroundStyle(QingYuTheme.inkTertiary)
            }
            .font(.system(size: 14, weight: .medium)).fixedSize()
            .padding(.horizontal, 14).frame(height: 31)
            .background(PorcelainGround(shape: Capsule()))
        }
    }
}

/// The picture that goes with a shared link.
struct ReadmeSocial: View {
    static let size = CGSize(width: 1280, height: 640)

    var body: some View {
        ReadmeBanner(framed: false).frame(width: Self.size.width, height: Self.size.height).background { ReadmeMist(colour: .dawn) }
    }
}

/// The light a pearl throws on what is around it. By day almost white, so the words and the interface stay in front.
struct ReadmeMist: View {
    let colour: PearlColour
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        let dark = scheme == .dark
        let glow = colour.glow.map { Color(hex: $0) }
        let deep = colour == .smoke
        GeometryReader { space in
            let w = space.size.width, h = space.size.height, r = max(w, h)
            ZStack {
                Color(hex: dark ? colour.ground.1 : colour.ground.0)
                light(glow[0], dark ? 0.09 : deep ? 0.10 : 0.95, r * 0.62).position(x: w * 0.02, y: h * 1.02)
                light(glow[1], dark ? 0.10 : deep ? 0.10 : 0.80, r * 0.55).position(x: w * 0.55, y: h * 1.12)
                light(glow[2], dark ? 0.15 : deep ? 0.13 : 0.90, r * 0.60).position(x: w * 1.0, y: h * 0.72)
                light(glow[3], dark ? 0.12 : deep ? 0.10 : 0.70, r * 0.50).position(x: w * 0.98, y: -h * 0.05)
            }
        }
    }

    /// The shadow of a sheet that lies on it.
    static func shadow(_ scheme: ColorScheme, _ strength: Double) -> Color {
        scheme == .dark ? .black.opacity(0.32) : Color(red: 0.2, green: 0.15, blue: 0.35).opacity(strength)
    }

    private func light(_ colour: Color, _ strength: Double, _ radius: CGFloat) -> some View {
        RadialGradient(colors: [colour.opacity(strength), colour.opacity(strength * 0.45), colour.opacity(0)], center: .center, startRadius: 0, endRadius: radius)
            .frame(width: radius * 2, height: radius * 2)
    }
}

extension Color {
    init(hex: UInt32) {
        self.init(.sRGB, red: Double(hex >> 16 & 0xFF) / 255, green: Double(hex >> 8 & 0xFF) / 255, blue: Double(hex & 0xFF) / 255)
    }
}
