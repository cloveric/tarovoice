import SwiftUI
import QingYuCore

struct ThemeView: View {
    @ObservedObject var viewModel: AppViewModel
    @State private var cachedSession: CandidateSession?
    @State private var cachedLanguage: InterfaceLanguage?

    private static let sampleLevels: [CGFloat] = [
        0.16, 0.28, 0.48, 0.72, 0.56, 0.88, 0.94, 0.64,
        0.38, 0.74, 0.86, 0.52, 0.34, 0.50, 0.78, 0.60,
        0.28, 0.22, 0.46, 0.68, 0.52, 0.30, 0.18, 0.14
    ]

    var body: some View {
        let session = (cachedLanguage == viewModel.interfaceLanguage ? cachedSession : nil) ?? makePreviewSession()
        VStack(spacing: 0) {
            PageTitleBar(uiText("主题"))
            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    PageSubtitle(uiText("选颜色和深浅。下面能看到浮窗的样子。"))

                    PearlGallery(viewModel: viewModel)
                    SectionCard {
                        HStack(spacing: 20) {
                            VStack(alignment: .leading, spacing: 4) {
                                Text(uiText("深浅外观"))
                                    .font(.qingYu(.section, weight: .semibold))
                                    .foregroundStyle(QingYuTheme.ink)
                                Text(uiText("选择「跟随系统」时会随系统浅深色自动切换"))
                                    .font(.qingYu(.note))
                                    .foregroundStyle(QingYuTheme.inkTertiary)
                                    .fixedSize(horizontal: false, vertical: true)
                            }
                            Spacer(minLength: 0)
                            PearlTabs(items: AppearanceMode.allCases, selection: viewModel.settings.appearanceMode, title: { $0.title }) {
                                viewModel.settings.appearanceMode = $0; viewModel.persistSettings()
                            }
                            .fixedSize()
                        }
                    }

                    // Static floating HUD style preview
                    SectionCard {
                        VStack(alignment: .leading, spacing: 12) {
                            HStack {
                                Text(uiText("浮窗样式预览"))
                                    .font(.qingYu(.section, weight: .semibold))
                                    .foregroundStyle(QingYuTheme.ink)
                                Spacer()
                                Text(uiText("预览会随上方设置变化"))
                                    .font(.qingYu(.note))
                                    .foregroundStyle(QingYuTheme.inkTertiary)
                            }

                            VStack(spacing: 18) {
                                VStack(spacing: 8) {
                                    Text(uiText("候选浮窗"))
                                        .font(.qingYu(.caption, weight: .medium))
                                        .foregroundStyle(QingYuTheme.inkTertiary)
                                    CompactCandidateHUD(
                                        session: session,
                                        activeDrawer: nil,
                                        onToggleDrawer: { _ in },
                                        onEditText: { _ in },
                                        onSwitchScene: { _ in },
                                        onToggleEdit: { _ in },
                                        onLearnPair: { _, _ in },
                                        onRestoreRaw: {},
                                        onUseAlternative: { _ in },
                                        onApplyAssociation: { _ in },
                                        onCopy: {},
                                        onCancel: {},
                                        onCommit: {}
                                    )
                                    .frame(width: QingYuTheme.hudWidth)
                                }

                                // Under the pearl it is shown above, where it is chosen.
                                if !QingYuTheme.isPearl {
                                VStack(spacing: 8) {
                                    Text(uiText("录音胶囊"))
                                        .font(.qingYu(.caption, weight: .medium))
                                        .foregroundStyle(QingYuTheme.inkTertiary)
                                    RecordingCapsuleView(
                                        appName: uiText("微信"),
                                        scene: .chat,
                                        location: .local,
                                        elapsed: 3.4,
                                        levels: Self.sampleLevels,
                                        onStop: {},
                                        onCancel: {}
                                    )
                                }
                                }
                            }
                            .frame(maxWidth: .infinity)
                            .padding(.vertical, 22)
                            .padding(.horizontal, 16)
                            .background(
                                RoundedRectangle(cornerRadius: 14, style: .continuous)
                                    .fill(QingYuTheme.sidebar.opacity(0.65))
                            )
                            .overlay(
                                RoundedRectangle(cornerRadius: 14, style: .continuous)
                                    .strokeBorder(QingYuTheme.border, lineWidth: 1)
                            )
                            .allowsHitTesting(false)
                            .focusable(false)
                            .accessibilityElement(children: .ignore)
                            .accessibilityLabel(uiText("浮窗样式预览"))
                        }
                    }
                }
                .pageMargins()
            }
        }
        .onAppear { refreshPreviewCache() }
        .onChange(of: viewModel.interfaceLanguage) { _, _ in refreshPreviewCache() }
    }

    private func refreshPreviewCache() {
        cachedLanguage = viewModel.interfaceLanguage
        cachedSession = makePreviewSession()
    }

    private func makePreviewSession() -> CandidateSession {
        let raw = uiText("嗯，产品评审会定在明天上午。不对，是明天下午三点半。我会提前把 A P I 文档发到群里。")
        let out = ChineseFormatter.format(
            rawText: raw,
            scene: .general,
            settings: AppSettings(),
            entries: []
        )
        return CandidateSession(
            rawText: raw,
            editedText: out.primaryText,
            primaryStyle: out.primaryStyle,
            asrLatencyMs: 637,
            polishLatencyMs: 4,
            scene: .general,
            activeAppName: uiText("微信"),
            activeBundleID: "com.tencent.xinWeChat",
            target: FocusTarget(pid: 0, bundleID: "com.tencent.xinWeChat", appName: uiText("微信")),
            isPrivateApp: false,
            candidates: out.candidates,
            edits: out.edits,
            diffSegments: out.diffSegments,
            appliedReplacements: out.appliedReplacements,
            corrections: out.corrections,
            associations: [],
            asrEngineLabel: uiText("本机 Qwen3-ASR 0.6B"),
            engineLocation: .local
        )
    }
}
