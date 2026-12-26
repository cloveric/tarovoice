import SwiftUI
import AppKit
import UniformTypeIdentifiers
import QingYuCore

/// The first page: the pearl, the key that translates, and under them what was said here.
struct HomeView: View {
    @ObservedObject var viewModel: AppViewModel

    var body: some View {
        VStack(spacing: 0) {
            titleBar
            GeometryReader { page in
                ScrollView {
                    VStack(alignment: .leading, spacing: 18) {
                        if QingYuTheme.isPearl {
                            PearlStage(viewModel: viewModel).padding(.top, air(page.size.height) - 30).padding(.horizontal, -24)
                            HomeTranslationRow(viewModel: viewModel).padding(.horizontal, 16).padding(.vertical, 6).porcelain(16)
                        } else {
                            voiceStrip
                        }
                        if viewModel.hudMode != .hidden, !viewModel.isQuietlyDone, !QingYuTheme.isPearl || viewModel.pearlVoice == .quiet {
                            FloatingHUDView(viewModel: viewModel).frame(maxWidth: .infinity)
                        }
                        if !viewModel.homeText.isEmpty || !viewModel.homePreview.isEmpty { said }
                    }
                    .pageMargins()
                }
                .scrollClipDisabled(QingYuTheme.isPearl)
            }
        }
    }

    /// The pearl does not hang at the top of an empty page, and keeps its place when words appear below it.
    /// Only in a low window it makes way for words to confirm, or the button for that would be out of sight.
    private func air(_ height: CGFloat) -> CGFloat {
        let air = (height - 330) * 0.22
        guard case .candidates = viewModel.hudMode else { return max(0, air) }
        return max(0, min(air, height - 330 - 240))
    }

    private var titleBar: some View {
        PageTitleBar(uiText("首页")) {
            Button(action: pickAudioFile) {
                Label(uiText("音频文件转文字…"), systemImage: "waveform").font(.qingYu(.action)).foregroundStyle(QingYuTheme.inkSecondary)
                    .padding(.horizontal, 10).frame(height: 32).contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .help(uiText("选一段录音，转出来的文字会出现在这一页"))
            SegmentedPicker([CommitStyle.directWithUndo, .candidateBar], selection: viewModel.settings.commitStyle, minWidth: 76,
                            title: { $0 == .directWithUndo ? uiText("直接上屏") : uiText("浮窗确认") }) {
                viewModel.settings.commitStyle = $0; viewModel.persistSettings()
            }
            .help(uiText("说完直接把文字插入当前输入框，或先弹出浮窗确认"))
        }
    }

    /// Only there once something was said.
    @ViewBuilder private var said: some View {
        PartTitle(uiText("刚才说的")) {
            if !viewModel.homeText.isEmpty {
                HStack(spacing: 14) {
                    Button(uiText("清空")) { viewModel.homeText = "" }.foregroundStyle(QingYuTheme.inkSecondary)
                    Button(uiText("复制")) { viewModel.copyText(viewModel.homeText) }.foregroundStyle(QingYuTheme.accent)
                }
                .font(.qingYu(.action, weight: .medium)).buttonStyle(.plain)
            }
        }
        SectionCard(padding: 16) {
            VStack(alignment: .leading, spacing: 8) {
                if !viewModel.homeText.isEmpty { Text(verbatim: viewModel.homeText).foregroundStyle(QingYuTheme.ink).textSelection(.enabled) }
                if !viewModel.homePreview.isEmpty { Text(verbatim: viewModel.homePreview).foregroundStyle(QingYuTheme.inkTertiary) }
            }
            .font(.qingYu(.editor)).lineSpacing(6)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private var voiceStrip: some View {
        let recording = viewModel.recorder.isRecording
        let status: String
        switch viewModel.hudMode {
        case .recording: status = uiText("正在听写")
        case .transcribing(_, _, true): status = uiText("正在润色")
        case .transcribing: status = uiText("正在识别")
        default: status = viewModel.currentASRTitle
        }
        let tint = recording ? QingYuTheme.danger : QingYuTheme.accent
        return VStack(alignment: .leading, spacing: 13) {
            HStack(spacing: 20) {
                VStack(alignment: .leading, spacing: 9) {
                    HStack(spacing: 9) {
                        Image(systemName: recording ? "record.circle.fill" : viewModel.currentEngineLocation.symbolName)
                            .foregroundStyle(tint)
                        Text(status)
                            .font(.qingYu(.editor, weight: .semibold))
                        Text(viewModel.currentEngineLocation.label)
                            .font(.qingYu(.caption, weight: .medium))
                            .foregroundStyle(viewModel.currentEngineLocation.tint)
                    }
                    HStack(spacing: 9) {
                        KeycapBadge(text: viewModel.settings.hotkeyTitle)
                        Text(viewModel.hotkeyRegistrationFailed ? uiText("快捷键不可用") :
                                viewModel.settings.hotkeyHint)
                            .font(.qingYu(.action))
                            .foregroundStyle(QingYuTheme.inkSecondary)
                    }
                }
                .fixedSize(horizontal: true, vertical: false)
                Metered(recorder: viewModel.recorder) { SoundRibbon(levels: recording ? $0.levels : []) }
                    .frame(maxWidth: .infinity, minHeight: 54, maxHeight: 62)
                    .accessibilityHidden(true)
                Button {
                    viewModel.toggleRecording(inSandbox: true)
                } label: {
                    Label(recording ? uiText("结束听写") : uiText("开始听写"), systemImage: recording ? "stop.fill" : "mic.fill")
                        .font(.qingYu(.section, weight: .semibold))
                        .foregroundStyle(recording ? Color.white : QingYuTheme.primaryInk)
                        .frame(minWidth: 142, minHeight: 48)
                        .background(QingYuTheme.primary(!recording, else: QingYuTheme.recordingFill),
                                    in: RoundedRectangle(cornerRadius: 14, style: .continuous))
                }
                .buttonStyle(.plain)
                .help(uiText("说完的文字会出现在下面，不会打进别的应用"))
            }
            Divider().overlay(QingYuTheme.accentBorder.opacity(0.5))
            HomeTranslationRow(viewModel: viewModel)
        }
        .padding(.horizontal, 22)
        .padding(.top, 19)
        .padding(.bottom, 12)
        .background(LinearGradient(colors: [QingYuTheme.surface, QingYuTheme.accentSoft.opacity(0.9)],
                                   startPoint: .leading, endPoint: .trailing),
                    in: RoundedRectangle(cornerRadius: 18, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 18).strokeBorder(QingYuTheme.accentBorder.opacity(0.74)))
    }

    private func pickAudioFile() {
        let panel = NSOpenPanel()
        panel.title = uiText("选择本地音频文件（将发往 \(viewModel.currentASRTitle)）")
        panel.allowedContentTypes = [.wav, .mp3, .mpeg4Audio, .aiff, .audio]
        panel.allowsMultipleSelection = false
        panel.canChooseDirectories = false
        if panel.runModal() == .OK, let url = panel.url {
            viewModel.transcribeLocalAudioFile(url)
        }
    }
}

/// The idle ribbon is illustrative. During recording it displays the live meter samples.
private struct SoundRibbon: View {
    let levels: [CGFloat]

    var body: some View {
        let accent = QingYuTheme.accent
        let flame = QingYuTheme.birdFlame
        return Canvas { context, size in
            let count = max(1, Int(size.width / 7))
            let color = GraphicsContext.Shading.linearGradient(
                Gradient(colors: [accent.opacity(0.28), accent, flame, accent.opacity(0.38)]),
                startPoint: .zero, endPoint: CGPoint(x: size.width, y: 0)
            )
            for i in 0..<count {
                let t = CGFloat(i) / CGFloat(max(1, count - 1))
                let magnitude: CGFloat
                if levels.isEmpty {
                    let envelope = sin(.pi * t) * (0.62 + 0.34 * cos(5 * .pi * t))
                    magnitude = envelope * (0.28 + 0.68 * abs(sin(t * 43)))
                } else {
                    magnitude = levels[min(levels.count - 1, Int(t * CGFloat(levels.count)))]
                }
                let h = max(4, min(1, magnitude) * size.height)
                context.fill(Path(roundedRect: CGRect(x: CGFloat(i) * 7, y: (size.height - h) / 2,
                                                       width: 3.6, height: h), cornerRadius: 2), with: color)
            }
        }
    }
}
