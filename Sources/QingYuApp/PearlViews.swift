import AppKit
import SwiftUI
import QingYuCore

/// Pictures have no display link: they show one moment.
@MainActor enum PearlPose {
    static var still = false
}

/// The ball with its shadow, and the ground around it that carries the voice outward.
struct PearlView: View {
    var radius: CGFloat
    /// Middle of the ball, from the top.
    var y: CGFloat
    var voice = PearlMotion.Voice.quiet
    var colour: PearlColour?
    var ripples = true
    /// One moment of it, for things to choose from and examples.
    var still = false
    /// How far the waves run, 1 on the phone.
    var reach: CGFloat = 1
    var loudness: () -> CGFloat = { 0 }
    @Environment(\.colorScheme) private var scheme
    @Environment(\.displayScale) private var scale

    var body: some View {
        let look = PearlLiveView.Look(radius: radius, y: y, reach: reach, colour: colour ?? QingYuTheme.pearl, dark: scheme == .dark, ripples: ripples)
        Group {
            if still || PearlPose.still || PearlRenderer.shared == nil {
                GeometryReader { space in
                    if let picture = picture(look, space.size) {
                        Image(decorative: picture, scale: max(2, scale))
                    }
                }
            } else {
                PearlLive(look: look, voice: voice, loudness: loudness)
            }
        }
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }

    private func picture(_ look: PearlLiveView.Look, _ size: CGSize) -> CGImage? {
        guard size.width > 4, size.height > 4 else { return nil }
        let motion = PearlMotion.posed(voice)
        return PearlRenderer.shared?.still(motion, PearlLiveView.uniforms(motion, look, size, max(2, scale)), scale: max(2, scale))
    }
}

extension AppViewModel {
    /// 0 in a quiet room, 1 for a loud voice. The recorder's own meter never goes below a tenth.
    var pearlLoudness: () -> CGFloat {
        { [weak recorder] in recorder.map { $0.isRecording ? max(0, (($0.levels.last ?? 0) - 0.16) / 0.72) : 0 } ?? 0 }
    }
    var pearlVoice: PearlMotion.Voice {
        switch hudMode {
        case .recording: return .listening
        case .transcribing: return .working
        default: return recorder.isRecording ? .listening : .quiet
        }
    }
}

/// Nothing but the ball. It is the button: on the first page for the practice area, in the panel for every app.
struct PearlStage: View {
    @ObservedObject var viewModel: AppViewModel
    var compact = false
    /// Room above the ball for its glow.
    private var air: CGFloat { compact ? 14 : 20 }

    var body: some View {
        Button {
            if compact, viewModel.hudMode.isTranscribing { viewModel.cancelTranscription() } else { viewModel.toggleRecording(inSandbox: !compact) }
        } label: {
            ZStack(alignment: .bottom) {
                PearlView(radius: compact ? 40 : 58, y: (compact ? 50 : 84) + air, voice: viewModel.pearlVoice, reach: compact ? 1.15 : 2.1, loudness: viewModel.pearlLoudness)
                    .padding(.top, -air)
                VStack(spacing: compact ? 5 : 8) {
                    Text(caption)
                        .font(.qingYu(compact ? .action : .body)).tracking(InterfaceLanguage.active.resolved() == .chinese ? (compact ? 2 : 4) : 0)
                        .foregroundStyle(QingYuTheme.inkSecondary)
                    HStack(spacing: 7) {
                        PearlKeycap(viewModel.settings.hotkeyTitle)
                        if viewModel.hotkeyRegistrationFailed {
                            if !compact { Text(uiText("快捷键不可用")).font(.qingYu(.caption)).foregroundStyle(QingYuTheme.warning) }
                        } else if !compact {
                            Text(uiText("在别的应用里按这个键")).font(.qingYu(.caption)).foregroundStyle(QingYuTheme.inkTertiary)
                        }
                    }
                }
                .padding(.bottom, compact ? 6 : 10)
            }
            .frame(height: compact ? 156 : 236)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(viewModel.recorder.isRecording ? uiText("结束听写") : uiText("开始听写"))
        .accessibilityValue(caption)
        .help(compact ? "" : uiText("在试写区录音，使用当前选择的识别引擎"))
    }

    private var caption: String {
        switch viewModel.hudMode {
        case .recording: return uiText("正在听，点一下结束")
        case .transcribing(_, _, true): return compact ? uiText("取消润色") : uiText("正在润色")
        case .transcribing: return compact ? uiText("取消识别") : uiText("正在识别")
        default: return viewModel.recorder.isRecording ? uiText("正在听，点一下结束") : uiText("点一下说话")
        }
    }
}

struct PearlKeycap: View {
    let title: String
    init(_ title: String) { self.title = title }

    var body: some View {
        Text(title).font(.qingYu(.caption, weight: .medium, design: .rounded)).foregroundStyle(QingYuTheme.inkSecondary)
            .padding(.horizontal, 8).frame(minHeight: 22)
            .background(PorcelainGround(shape: RoundedRectangle(cornerRadius: 6, style: .continuous)))
    }
}

/// Two or more porcelain keys in one tray; the chosen one is raised and has a dot of the pearl's colour.
struct PearlTabs<Item: Hashable>: View {
    let items: [Item]
    let selection: Item
    let title: (Item) -> String
    let choose: (Item) -> Void

    var body: some View {
        HStack(spacing: 2) {
            ForEach(items, id: \.self) { item in
                let on = item == selection
                Button { choose(item) } label: {
                    HStack(spacing: 6) {
                        if on { Circle().fill(QingYuTheme.mark).frame(width: 5, height: 5) }
                        Text(title(item)).font(.qingYu(.action, weight: on ? .medium : .regular))
                    }
                    .foregroundStyle(on ? QingYuTheme.ink : QingYuTheme.inkSecondary)
                    .padding(.horizontal, 14).frame(height: 28)
                    .background { if on { PorcelainGround(shape: RoundedRectangle(cornerRadius: 8, style: .continuous)) } }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(on ? .isSelected : [])
            }
        }
        .padding(3)
        .background(QingYuTheme.ink.opacity(0.055), in: RoundedRectangle(cornerRadius: 11, style: .continuous))
        .fixedSize()
    }
}

/// Follows the meter of the recorder. Everything around it would otherwise be worked out again 24 times a second.
struct Metered<Content: View>: View {
    @ObservedObject var recorder: AudioRecorder
    @ViewBuilder let content: (AudioRecorder) -> Content
    var body: some View { content(recorder) }
}

/// On the desktop while somebody speaks, and until the words are there.
struct PearlRecording: View {
    var look = RecordingLook.ball
    let voice: PearlMotion.Voice
    let title: String
    var elapsed: TimeInterval?
    var recorder: AudioRecorder?
    var action: DictationAction?
    let location: EngineLocation
    var hint = ""
    var still = false
    var loudness: () -> CGFloat = { 0 }
    var done: (() -> Void)?
    let cancel: () -> Void

    var body: some View {
        if look == .bar { bar } else { ball }
    }

    /// A slim bar. The ball takes the place of logo and meter.
    private var bar: some View {
        HStack(spacing: 0) {
            HStack(spacing: 0) {
                PearlView(radius: 14, y: 21 + 8, voice: voice, ripples: false, still: still, loudness: loudness).padding(-8).frame(width: 50, height: 44)
                words
            }
            .overlay { HUDDragArea() }
            place.padding(.leading, 12)
            cross(34)
            if let done {
                Button(action: done) {
                    Text(uiText("完成")).font(.qingYu(.action, weight: .medium)).foregroundStyle(QingYuTheme.primaryInk)
                        .padding(.horizontal, 15).frame(minHeight: 32)
                        .background(Capsule().fill(QingYuTheme.primaryFill).shadow(color: .black.opacity(0.12), radius: 1.2, y: 1))
                        .contentShape(Capsule())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(uiText("结束听写"))
            }
        }
        .padding(.leading, 4).padding(.trailing, done == nil ? 5 : 7)
        .frame(minHeight: 48)
        .background(PorcelainGround(shape: Capsule()))
        .shadow(color: .black.opacity(0.10), radius: 14, y: 6)
        .fixedSize()
    }

    /// Nothing but the ball. A click on it ends the recording; what there is to know stands below.
    private var ball: some View {
        VStack(spacing: 0) {
            PearlView(radius: 34, y: 52 + 12, voice: voice, still: still, reach: 0.8, loudness: loudness).padding(.top, -12).frame(width: 300, height: 122)
                .overlay(alignment: .top) {
                    HUDDragArea(onClick: done, clickHint: uiText("正在听，点一下结束")).frame(width: 84, height: 96).clipShape(Circle())
                }
                .accessibilityElement()
                .accessibilityAddTraits(done == nil ? [] : .isButton)
                .accessibilityLabel(done == nil ? title : uiText("结束听写"))
                .accessibilityAction { done?() }
            HStack(spacing: 0) {
                words.overlay { HUDDragArea() }
                place.padding(.leading, 9)
                cross(28)
            }
            .padding(.leading, 13)
            .frame(minHeight: 30)
            .background(PorcelainGround(shape: Capsule()))
        }
        .fixedSize()
    }

    private var words: some View {
        HStack(spacing: 0) {
            Text(title).font(.qingYu(look == .bar ? .body : .note)).foregroundStyle(QingYuTheme.ink)
            if let recorder { Metered(recorder: recorder) { clock($0.elapsedSeconds) } } else if let elapsed { clock(elapsed) }
            if let action { ActionBadge(action: action).padding(.leading, 11) }
        }
        .fixedSize()
    }

    private func clock(_ elapsed: TimeInterval) -> some View {
        let tenths = Int(elapsed * 10)
        return Text(String(format: "%d:%02d.%d", tenths / 600, tenths % 600 / 10, tenths % 10))
            .font(.qingYu(look == .bar ? .action : .note, design: .rounded)).monospacedDigit()
            .foregroundStyle(QingYuTheme.inkTertiary).padding(.leading, 9)
    }

    private var place: some View {
        Image(systemName: location.symbolName).font(.qingYu(.caption))
            .foregroundStyle(location == .cloud ? QingYuTheme.warning : QingYuTheme.inkTertiary)
            .accessibilityLabel(location.label)
            .help(hint.isEmpty ? location.detailLabel : hint)
    }

    private func cross(_ size: CGFloat) -> some View {
        Button(action: cancel) {
            Image(systemName: "xmark").font(.system(size: 11, weight: .medium)).foregroundStyle(QingYuTheme.inkTertiary)
                .frame(width: size, height: size).contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(voice == .listening ? uiText("取消录音") : uiText("取消"))
        .help(voice == .listening ? uiText("取消录音") : uiText("取消"))
    }
}

/// A drop-down that looks like a key.
struct PearlMenu<Item: Hashable>: View {
    let label: String
    let items: [Item]
    let selection: Item
    var width: CGFloat?
    let title: (Item) -> String
    let choose: (Item) -> Void

    var body: some View {
        Menu {
            Picker(label, selection: Binding(get: { selection }, set: choose)) {
                ForEach(items, id: \.self) { Text(title($0)).tag($0) }
            }
            .pickerStyle(.inline).labelsHidden()
        } label: {
            HStack(spacing: 8) {
                Text(title(selection)).font(.qingYu(.action, weight: .medium)).lineLimit(1)
                if width != nil { Spacer(minLength: 0) }
                Image(systemName: "chevron.down").font(.system(size: 10, weight: .semibold)).foregroundStyle(QingYuTheme.inkTertiary)
            }
            .foregroundStyle(QingYuTheme.ink)
            .padding(.horizontal, 12)
            .frame(width: width).frame(minHeight: 32)
            .background(PorcelainGround(shape: RoundedRectangle(cornerRadius: 9, style: .continuous)))
            .contentShape(Rectangle())
        }
        .menuStyle(.button).buttonStyle(.plain).menuIndicator(.hidden)
        .fixedSize()
        .accessibilityLabel(label)
        .accessibilityValue(title(selection))
    }
}

/// The eight pearls to choose from, and what they look like while somebody speaks.
struct PearlGallery: View {
    @ObservedObject var viewModel: AppViewModel

    var body: some View {
        SectionCard {
            VStack(alignment: .leading, spacing: 6) {
                HStack {
                    Text(uiText("珠")).font(.qingYu(.section, weight: .semibold)).foregroundStyle(QingYuTheme.ink)
                    Spacer()
                    Text(uiText("和手机版同一颗珠，八种颜色")).font(.qingYu(.note)).foregroundStyle(QingYuTheme.inkTertiary)
                }
                LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 4), count: 8), spacing: 4) {
                    ForEach(PearlColour.allCases) { colour in
                        let on = viewModel.settings.palette == .pearl && viewModel.settings.pearl == colour
                        tile(colour.title, on: on) {
                            viewModel.settings.palette = .pearl
                            viewModel.settings.pearl = colour
                        } picture: {
                            PearlView(radius: 27, y: 38, colour: colour, ripples: false, still: true).frame(height: 84)
                        }
                    }
                }
                if viewModel.settings.palette == .pearl {
                    Divider().overlay(QingYuTheme.border).padding(.vertical, 8)
                    Text(uiText("说话时桌面上显示")).font(.qingYu(.action, weight: .medium)).foregroundStyle(QingYuTheme.inkSecondary)
                    HStack(spacing: 8) {
                        ForEach(RecordingLook.allCases) { look in
                            tile(look.title, on: viewModel.settings.recordingLook == look) {
                                viewModel.settings.recordingLook = look
                            } picture: {
                                PearlRecording(look: look, voice: .listening, title: uiText("正在听"), elapsed: 3.4, location: .local, still: true, done: {}, cancel: {})
                                    .scaleEffect(look == .bar ? 0.9 : 0.8).frame(height: 132).allowsHitTesting(false).accessibilityHidden(true)
                            }
                        }
                    }
                }
            }
        }
    }

    private func tile(_ title: String, on: Bool, choose: @escaping () -> Void, @ViewBuilder picture: () -> some View) -> some View {
        Button {
            choose()
            viewModel.persistSettings()
        } label: {
            VStack(spacing: 2) {
                picture()
                HStack(spacing: 5) {
                    if on { Circle().fill(QingYuTheme.mark).frame(width: 5, height: 5) }
                    Text(title).font(.qingYu(.action, weight: on ? .semibold : .regular)).lineLimit(1).minimumScaleFactor(0.8)
                        .foregroundStyle(on ? QingYuTheme.ink : QingYuTheme.inkSecondary)
                }
                .padding(.bottom, 10)
            }
            .frame(maxWidth: .infinity)
            .background { if on { RoundedRectangle(cornerRadius: 14, style: .continuous).fill(QingYuTheme.ink.opacity(0.05)) } }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(title)
        .accessibilityAddTraits(on ? .isSelected : [])
    }
}

/// Buttons without a style of their own become porcelain keys.
struct PearlButtons: ViewModifier {
    func body(content: Content) -> some View {
        if QingYuTheme.isPearl { content.buttonStyle(PearlKeyButton()) } else { content }
    }
}

struct PearlKeyButton: ButtonStyle {
    @Environment(\.controlSize) private var size
    @Environment(\.isEnabled) private var enabled

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.qingYu(.action, weight: .medium)).lineLimit(1)
            .foregroundStyle(QingYuTheme.ink)
            .padding(.horizontal, 12).frame(minHeight: size == .large || size == .extraLarge ? 30 : 25)
            .background(PorcelainGround(shape: RoundedRectangle(cornerRadius: 8.5, style: .continuous)))
            .scaleEffect(configuration.isPressed ? 0.97 : 1)
            .opacity(enabled ? 1 : 0.45)
            .contentShape(Rectangle())
    }
}

/// The system switch, or under the pearl one in its colour. Used without a label.
struct QingYuSwitch: ToggleStyle {
    @Environment(\.controlSize) private var size

    func makeBody(configuration: Configuration) -> some View {
        if QingYuTheme.isPearl {
            let height: CGFloat = size == .mini ? 16 : size == .small ? 19 : 23
            Button { configuration.isOn.toggle() } label: {
                Capsule().fill(configuration.isOn ? QingYuTheme.mark : QingYuTheme.ink.opacity(0.14))
                    .overlay(Capsule().fill(LinearGradient(colors: [.white.opacity(configuration.isOn ? 0.28 : 0), .clear], startPoint: .topLeading, endPoint: .bottomTrailing)))
                    .overlay(alignment: configuration.isOn ? .trailing : .leading) {
                        Circle().fill(.white).shadow(color: .black.opacity(0.22), radius: 1.2, y: 0.8).padding(2)
                    }
                    .frame(width: height * 1.72, height: height)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .animation(.snappy(duration: 0.18), value: configuration.isOn)
            .accessibilityAddTraits(.isToggle)
            .accessibilityValue(configuration.isOn ? uiText("已开启") : uiText("已关闭"))
        } else {
            Toggle(configuration).toggleStyle(.switch)
        }
    }
}
