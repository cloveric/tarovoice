import SwiftUI
import AppKit
import UniformTypeIdentifiers
import QingYuCore

struct SandboxView: View {
    @ObservedObject var viewModel: AppViewModel

    var body: some View {
        VStack(spacing: 0) {
            titleBar
            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    if QingYuTheme.isPearl {
                        PearlStage(viewModel: viewModel).padding(.top, -30).padding(.horizontal, -24)
                        HomeTranslationRow(viewModel: viewModel).padding(.horizontal, 18).padding(.vertical, 10).porcelain(16)
                    } else {
                        PageSubtitle(uiText("在这里练习听写和整理文字，无需辅助功能权限。"))
                        voiceStrip
                    }

                    HStack(alignment: .top, spacing: 16) {
                        leftInputColumn
                            .frame(maxWidth: .infinity)
                        rightEditorColumn
                            .frame(maxWidth: .infinity)
                    }

                    if viewModel.hudMode != .hidden, !viewModel.isQuietlyDone, !QingYuTheme.isPearl || viewModel.pearlVoice == .quiet {
                        candidateStage
                    }
                }
                .pageMargins()
            }
            .scrollClipDisabled(QingYuTheme.isPearl)
        }
        .onChange(of: viewModel.sandboxText) { _, _ in
            viewModel.updateSandboxLiveAssociations()
        }
    }

    private static var boxHeight: CGFloat {
        148
    }

    private var titleBar: some View {
        PageTitleBar(uiText("试写与浮窗")) {
            if QingYuTheme.isPearl {
                PearlTabs(items: [CommitStyle.directWithUndo, .candidateBar], selection: viewModel.settings.commitStyle,
                          title: { $0 == .directWithUndo ? uiText("直接上屏") : uiText("浮窗确认") },
                          choose: { viewModel.settings.commitStyle = $0; viewModel.persistSettings() })
            } else {
            Picker(uiText("上屏模式"), selection: Binding(
                get: { viewModel.settings.commitStyle },
                set: { viewModel.settings.commitStyle = $0; viewModel.persistSettings() }
            )) {
                Text(uiText("直接上屏")).tag(CommitStyle.directWithUndo)
                Text(uiText("浮窗确认")).tag(CommitStyle.candidateBar)
            }
            .labelsHidden()
            .pickerStyle(.segmented)
            .controlSize(.large)
            .frame(width: 236)
            }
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
                            .foregroundStyle(viewModel.currentEngineLocation == .cloud ? QingYuTheme.warning : QingYuTheme.success)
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
                .help(uiText("在试写区录音，使用当前选择的识别引擎"))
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

    private var leftInputColumn: some View {
        SectionCard(padding: 16) {
            VStack(alignment: .leading, spacing: 12) {
                HStack {
                    Label(uiText("听写原文"), systemImage: "waveform")
                        .font(.qingYu(.body, weight: .semibold))
                        .foregroundStyle(QingYuTheme.ink)
                    Spacer()
                    if QingYuTheme.isPearl {
                        PearlMenu(label: uiText("场景"), items: SceneMode.concreteCases, selection: viewModel.sandboxScene, title: { $0.title }) { viewModel.sandboxScene = $0 }
                    } else {
                    Picker(uiText("场景"), selection: $viewModel.sandboxScene) {
                        ForEach(SceneMode.concreteCases) { mode in
                            Text(mode.title).tag(mode)
                        }
                    }
                    .labelsHidden()
                    .controlSize(.large)
                    .frame(width: 124)
                    }
                }
                .frame(minHeight: 32)

                TextEditor(text: $viewModel.sandboxRawInput)
                    .font(.qingYu(.editor))
                    .lineSpacing(6)
                    .scrollContentBackground(.hidden).foregroundStyle(QingYuTheme.ink)
                    .padding(10)
                    .frame(height: Self.boxHeight)
                    .background(RoundedRectangle(cornerRadius: 9, style: .continuous).fill(QingYuTheme.surfaceSubtle.opacity(0.75)))
                    .overlay(RoundedRectangle(cornerRadius: 9, style: .continuous).strokeBorder(QingYuTheme.border, lineWidth: 1))

                    .overlay(alignment: .bottomLeading) {
                        if !viewModel.sandboxPreview.isEmpty {
                            Text(verbatim: viewModel.sandboxPreview)
                                .font(.qingYu(.editor)).foregroundStyle(QingYuTheme.inkSecondary)
                                .lineLimit(1).truncationMode(.head)
                                .padding(10).background(QingYuTheme.surface)
                                .allowsHitTesting(false)
                        }
                    }

                HStack(spacing: 8) {
                    Button {
                        viewModel.simulateRawText(viewModel.sandboxRawInput, scene: viewModel.sandboxScene)
                    } label: {
                        Label(uiText("整理文字"), systemImage: "wand.and.stars")
                            .font(.qingYu(.action, weight: .semibold))
                            .foregroundStyle(QingYuTheme.primaryInk)
                            .padding(.horizontal, 13)
                            .padding(.vertical, 9)
                            .background(RoundedRectangle(cornerRadius: 8, style: .continuous).fill(QingYuTheme.primaryFill))
                    }
                    .buttonStyle(.plain)

                    Button {
                        pickAudioFile()
                    } label: {
                        Label(uiText("音频文件"), systemImage: "folder")
                            .font(.qingYu(.action, weight: .medium))
                            .foregroundStyle(QingYuTheme.ink)
                            .padding(.horizontal, 11)
                            .padding(.vertical, 9)
                            .background(RoundedRectangle(cornerRadius: 8, style: .continuous).fill(QingYuTheme.surfaceSubtle))
                            .overlay(RoundedRectangle(cornerRadius: 8, style: .continuous).strokeBorder(QingYuTheme.border, lineWidth: 1))
                    }
                    .buttonStyle(.plain)

                    Spacer(minLength: 0)
                    Menu(uiText("样例")) {
                        ForEach(AppViewModel.demoSamples) { sample in
                            Button("\(sample.title) · \(sample.tag)") { viewModel.loadDemoSample(sample) }
                        }
                    }
                    .menuStyle(.borderlessButton)
                    .fixedSize()
                    .font(.qingYu(.action, weight: .medium))
                    .help(uiText("载入试写样例"))
                }
            }
        }
    }

    private var rightEditorColumn: some View {
        SectionCard(padding: 16) {
            VStack(alignment: .leading, spacing: 12) {
                HStack {
                    Label(uiText("试写结果"), systemImage: "text.alignleft")
                        .font(.qingYu(.body, weight: .semibold))
                        .foregroundStyle(QingYuTheme.ink)
                    Spacer()
                    if !viewModel.sandboxText.isEmpty {
                        Button(uiText("复制")) { viewModel.copyText(viewModel.sandboxText) }
                            .font(.qingYu(.action, weight: .medium))
                            .buttonStyle(.plain)
                            .foregroundStyle(QingYuTheme.accent)
                        Button(uiText("清空")) { viewModel.sandboxText = "" }
                            .font(.qingYu(.action))
                            .buttonStyle(.plain)
                            .foregroundStyle(QingYuTheme.inkSecondary)
                            .padding(.leading, 10)
                    }
                }
                .frame(minHeight: 32)
                ZStack(alignment: .topLeading) {
                    TextEditor(text: $viewModel.sandboxText)
                        .font(.qingYu(.editor))
                        .lineSpacing(6)
                        .scrollContentBackground(.hidden).foregroundStyle(QingYuTheme.ink)
                        .padding(10)
                        .frame(height: Self.boxHeight)
                        .background(RoundedRectangle(cornerRadius: 9, style: .continuous).fill(QingYuTheme.isPearl ? QingYuTheme.surfaceSubtle.opacity(0.75) : QingYuTheme.canvas.opacity(0.75)))
                        .overlay(RoundedRectangle(cornerRadius: 9, style: .continuous).strokeBorder(QingYuTheme.border, lineWidth: 1))

                    if viewModel.sandboxText.isEmpty {
                        Text(viewModel.settings.commitStyle == .directWithUndo ? uiText("听写或整理后的文字会直接出现在这里。也可以自己输入文字试试联想。") : uiText("在下方浮窗确认后，文字会出现在这里。"))
                            .font(.qingYu(.body))
                            .foregroundStyle(QingYuTheme.inkTertiary)
                            .lineSpacing(4)
                            .padding(15)
                            .allowsHitTesting(false)
                    }
                }

                if !viewModel.sandboxLiveAssociations.isEmpty {
                    VStack(alignment: .leading, spacing: 5) {
                        Text(uiText("点击补全"))
                            .font(.qingYu(.caption, weight: .medium))
                            .foregroundStyle(QingYuTheme.inkSecondary)
                        FlowLayout(spacing: 6, lineSpacing: 5) {
                            ForEach(viewModel.sandboxLiveAssociations) { item in
                                Button {
                                    viewModel.applySandboxLiveAssociation(item)
                                } label: {
                                    HStack(spacing: 4) {
                                        Text(item.displayText)
                                            .font(.qingYu(.action))
                                            .foregroundStyle(QingYuTheme.ink)
                                        Text(item.source.label)
                                            .font(.qingYu(.caption, weight: .medium))
                                            .foregroundStyle(QingYuTheme.indigo)
                                    }
                                    .padding(.horizontal, 9)
                                    .padding(.vertical, 4)
                                    .background(RoundedRectangle(cornerRadius: 7, style: .continuous).fill(QingYuTheme.indigoSoft))
                                }
                                .buttonStyle(.plain)
                            }
                        }
                    }
                } else {
                    HStack(spacing: 6) {
                        Image(systemName: "lightbulb")
                            .font(.qingYu(.note))
                            .foregroundStyle(QingYuTheme.inkTertiary)
                        Text(uiText("试试输入「收到」或「产品评」，查看联想。"))
                            .font(.qingYu(.note))
                            .foregroundStyle(QingYuTheme.inkTertiary)
                    }
                }
            }
        }
    }

    private var candidateStage: some View {
        FloatingHUDView(viewModel: viewModel)
            .frame(maxWidth: .infinity)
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
