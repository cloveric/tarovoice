import SwiftUI
import AppKit
import UniformTypeIdentifiers
import QingYuCore

/// The first page: the pearl beside the keys, and under them what was said here.
struct HomeView: View {
    @ObservedObject var viewModel: AppViewModel

    var body: some View {
        VStack(spacing: 0) {
            titleBar
            GeometryReader { page in
                ScrollView {
                    VStack(alignment: .leading, spacing: 18) {
                        HStack(spacing: 18) {
                            // Its waves run on into the margin and below the card.
                            PearlStage(viewModel: viewModel).padding(.horizontal, -24).frame(width: min(330, (page.size.width - 48) * 0.37))
                            HomeKeys(viewModel: viewModel)
                        }
                        .padding(.top, air(page.size.height))
                        if viewModel.hudMode != .hidden, !viewModel.isQuietlyDone, viewModel.pearlVoice == .quiet {
                            FloatingHUDView(viewModel: viewModel).frame(maxWidth: .infinity)
                        }
                        if !viewModel.homeText.isEmpty || !viewModel.homePreview.isEmpty { said }
                    }
                    .pageMargins()
                }
                .scrollClipDisabled()
            }
        }
    }

    /// The pearl does not hang at the top of an empty page, and keeps its place when words appear below it.
    /// Only in a low window it makes way for words to confirm, or the button for that would be out of sight.
    private func air(_ height: CGFloat) -> CGFloat {
        let air = (height - 330) * 0.36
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
