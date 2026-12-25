import SwiftUI
import QingYuCore

struct MainWindowView: View {
    @ObservedObject var viewModel: AppViewModel
    @Environment(\.openWindow) private var openWindow
    @State private var isFullScreen = false

    var body: some View {
        HStack(spacing: 0) {
            sidebar
                .frame(width: 238)
                .background(QingYuTheme.sidebar)

            if !QingYuTheme.isPearl { Divider().overlay(QingYuTheme.border) }

            ZStack(alignment: .bottom) {
                Group {
                    switch viewModel.selectedSection {
                    case .sandbox:
                        SandboxView(viewModel: viewModel)
                    case .shortcuts:
                        ShortcutsView(viewModel: viewModel)
                    case .lexicon:
                        LexiconView(viewModel: viewModel)
                    case .modes:
                        ModesView(viewModel: viewModel)
                    case .engines:
                        EnginesView(viewModel: viewModel)
                    case .theme:
                        ThemeView(viewModel: viewModel)
                    case .history:
                        HistoryView(viewModel: viewModel)
                    case .member:
                        MemberView(viewModel: viewModel, member: viewModel.member)
                    case .permissions:
                        PermissionsView(viewModel: viewModel)
                    }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(QingYuTheme.canvas)
                // The banner changes in the same update as delete/undo. Its transition
                // must not animate the restored rows or move their click targets.
                .animation(nil, value: viewModel.statusBanner)

                if viewModel.systemHooksEnabled && viewModel.hudMode == .hidden &&
                    !viewModel.hasPendingDictation && !viewModel.showOnboarding && !viewModel.showUpdateSheet &&
                    !viewModel.editingHistory && !viewModel.capturingHotkey && viewModel.statusBanner == nil {
                    ProjectInvitation(history: viewModel.history)
                        .padding(.horizontal, 20)
                        .padding(.bottom, 18)
                }

                if let banner = viewModel.statusBanner {
                    HStack(spacing: 10) {
                        Image(systemName: "info.circle.fill")
                            .foregroundStyle(QingYuTheme.accent)
                        Text(banner)
                            .font(.qingYu(.action, weight: .medium))
                            .foregroundStyle(QingYuTheme.ink)
                        if viewModel.selectedSection == .lexicon, viewModel.latestLexiconUndo != nil {
                            Button(uiText("撤销")) {
                                viewModel.undoLexiconAction()
                            }
                            .font(.qingYu(.action, weight: .semibold))
                            .foregroundStyle(QingYuTheme.accent)
                            .padding(.horizontal, 8)
                            .padding(.vertical, 3)
                            .background(Capsule().fill(QingYuTheme.accentSoft))
                            .buttonStyle(.plain)
                        }
                    }
                    .padding(.horizontal, 14)
                    .padding(.vertical, 9)
                    .background(Capsule().fill(QingYuTheme.surface))
                    .overlay(Capsule().strokeBorder(QingYuTheme.accentBorder, lineWidth: 1))
                    .shadow(color: Color.black.opacity(0.16), radius: 12, y: 4)
                    .padding(.bottom, 18)
                    .transition(.move(edge: .bottom).combined(with: .opacity))
                }
            }
            .animation(.easeOut(duration: 0.2), value: viewModel.statusBanner)
        }
        .background(MainWindowChrome(isFullScreen: $isFullScreen))
        .ignoresSafeArea(.container, edges: .top)
        // Counted below the title bar, so the whole window can get as low as 640.
        .frame(minWidth: 1040, minHeight: 640 - MainWindowChrome.nativeBarHeight)
        .font(.qingYu(.body))
        .tint(QingYuTheme.accent)
        .modifier(PearlButtons())
        .onAppear {
            // An AppKit-hosted panel has no SwiftUI scene of its own.
            let action = openWindow
            viewModel.reopenMainWindow = { action(id: "main") }
            viewModel.applyAppearance()
        }
        .sheet(isPresented: $viewModel.showOnboarding) {
            OnboardingView(viewModel: viewModel).tint(QingYuTheme.accent)
        }
    }

    private var sidebar: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 6) {
                QingYuLogoMark(size: 24)
                Text(uiText("清语输入法")).font(.qingYu(.body, weight: .semibold))
                    .foregroundStyle(QingYuTheme.ink)
                    .fixedSize()
                Spacer(minLength: 0)
                InterfaceLanguageMenu(viewModel: viewModel, compact: true)
            }
            .padding(.leading, isFullScreen ? 18 : MainWindowChrome.buttonsWidth)
            .padding(.trailing, 6)
            .frame(height: MainWindowChrome.barHeight)
            .background(WindowDragArea())
            .padding(.bottom, 6)

            // Lower rows in a small window, so that every page stays in view.
            ViewThatFits(in: .vertical) {
                navigation(rowHeight: 42)
                navigation(rowHeight: 37)
                navigation(rowHeight: 32)
                ScrollView { navigation(rowHeight: 32) }.scrollBounceBehavior(.basedOnSize)
            }
            .frame(maxHeight: .infinity, alignment: .top)

            sidebarFooter
        }
    }

    private func navigation(rowHeight: CGFloat) -> some View {
        VStack(spacing: 3) {
            ForEach(NavSection.allCases) { section in
                if section == .engines { Divider().padding(.vertical, 3).padding(.horizontal, 10) }
                navRow(section, height: rowHeight)
            }
        }
        .padding(.horizontal, 12)
    }

    /// Same columns as the navigation above, so it reads as one list instead of a stack of cards.
    private var sidebarFooter: some View {
        VStack(spacing: 2) {
            Divider().overlay(QingYuTheme.border).padding(.horizontal, 10).padding(.bottom, 5)

            footerRow {
                Image(systemName: "macwindow").font(.qingYu(.section))
            } text: {
                footerText(uiText("桌面浮标"), note: nil)
            } control: {
                Toggle("", isOn: Binding(
                    get: { viewModel.launcher != .closed },
                    set: { viewModel.setLauncher($0 ? .compact : .closed) }
                ))
                .labelsHidden()
                .toggleStyle(QingYuSwitch())
                .controlSize(.mini)
                .accessibilityLabel(uiText("桌面浮标"))
            }

            footerRow {
                statusDot(viewModel.settings.aiPolishEnabled
                          ? ((!viewModel.isRewriteConfiguredCached() || viewModel.lastPolishFailed) ? QingYuTheme.warning : QingYuTheme.success)
                          : QingYuTheme.inkTertiary.opacity(0.45))
            } text: {
                Button { viewModel.openRewriteSettings() } label: {
                    footerText(uiText("AI 润色"), note: viewModel.aiPolishStatusSummary)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
            } control: {
                Toggle("", isOn: Binding(
                    get: { viewModel.settings.aiPolishEnabled },
                    set: { viewModel.toggleAIPolish($0) }
                ))
                .labelsHidden()
                .toggleStyle(QingYuSwitch())
                .controlSize(.mini)
                .accessibilityLabel(uiText("开关 AI 润色"))
            }

            footerRow {
                statusDot(viewModel.engineHealth.isHealthy ? QingYuTheme.success : QingYuTheme.warning)
            } text: {
                footerText(viewModel.currentASRTitle, note: viewModel.engineHealth.title)
            } control: {
                Button { Task { await viewModel.refreshEngineHealth() } } label: {
                    Image(systemName: "arrow.clockwise").font(.qingYu(.action, weight: .medium))
                        .foregroundStyle(QingYuTheme.inkTertiary)
                        .frame(width: 26, height: 32)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .help(uiText("重新检测识别引擎"))
                .accessibilityLabel(uiText("重新检测识别引擎"))
            }
            .help(viewModel.engineHealth.detail)

            HStack(spacing: 4) {
                versionBadge
                Button { viewModel.showOnboarding = true } label: {
                    Image(systemName: "questionmark.circle").font(.qingYu(.body))
                        .foregroundStyle(QingYuTheme.inkTertiary)
                        .frame(width: 26, height: 30)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .help(uiText("快速上手向导"))
                .accessibilityLabel(uiText("快速上手向导"))
                .padding(.trailing, 6)
            }
            .padding(.top, 2)
        }
        .padding(.horizontal, 12)
        .padding(.bottom, 12)
    }

    private func footerRow<Mark: View, Label: View, Control: View>(
        @ViewBuilder mark: () -> Mark, @ViewBuilder text: () -> Label, @ViewBuilder control: () -> Control
    ) -> some View {
        HStack(spacing: 11) {
            mark().foregroundStyle(QingYuTheme.inkSecondary).frame(width: 23)
            text().frame(maxWidth: .infinity, alignment: .leading)
            control()
        }
        .padding(.leading, 12)
        .padding(.trailing, 10)
        .frame(minHeight: 38)
    }

    private func footerText(_ title: String, note: String?) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(title).font(.qingYu(.action, weight: .medium)).foregroundStyle(QingYuTheme.ink)
            if let note {
                // Too long for “DeepSeek · Ready”: the name is enough, the dot already shows the state.
                ViewThatFits(in: .horizontal) {
                    Text(note)
                    Text(note.components(separatedBy: " · ")[0])
                }
                .font(.qingYu(.caption)).foregroundStyle(QingYuTheme.inkTertiary)
            }
        }
        .lineLimit(1)
        .padding(.vertical, note == nil ? 0 : 5)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func statusDot(_ color: Color) -> some View {
        Circle().fill(color).frame(width: 8, height: 8)
    }

    private var versionBadge: some View {
        let availableTag = viewModel.updateNotice?.tag_name
        let hasUpdate = availableTag != nil
        let isActive = viewModel.updateDownloadState.isActive
        let isReady = viewModel.updateDownloadState.isReady
        let highlight = hasUpdate || isActive || isReady
        let leftText: String
        let rightText: String
        switch viewModel.updateDownloadState {
        case .downloading(let downloaded, let total):
            let pct = total > 0 ? min(100, max(0, Int((Double(downloaded) / Double(total) * 100.0).rounded()))) : 0
            leftText = uiText("更新中 \(pct)%")
            rightText = uiText("查看更新")
        case .verifying, .installing:
            leftText = uiText("正在准备安装并重启…")
            rightText = uiText("查看更新")
        case .readyToInstall:
            leftText = uiText("更新已就绪")
            rightText = uiText("立即重启")
        case .idle, .failed:
            if let tag = availableTag {
                leftText = uiText("发现新版 \(tag)")
                rightText = uiText("去更新")
            } else {
                leftText = AppViewModel.displayedVersion
                rightText = viewModel.checkingForUpdates ? uiText("检查中…") : uiText("检查更新")
            }
        }
        let dotColor = isReady ? QingYuTheme.success : QingYuTheme.accent
        let fillColor = isReady ? QingYuTheme.successSoft : (highlight ? QingYuTheme.accentSoft : Color.clear)
        let borderColor = isReady ? QingYuTheme.successBorder : (highlight ? QingYuTheme.accentBorder : Color.clear)
        let rightColor = isReady ? QingYuTheme.success : (highlight ? QingYuTheme.accent : QingYuTheme.inkTertiary)
        return Button {
            if highlight {
                viewModel.showUpdateSheet = true
            } else {
                Task { await viewModel.checkForUpdates(manual: true) }
            }
        } label: {
            HStack(spacing: 0) {
                if highlight {
                    Circle().fill(dotColor).frame(width: 7, height: 7).padding(.trailing, 6)
                }
                Text(leftText)
                    .font(.qingYu(.caption, weight: highlight ? .semibold : .medium))
                    .foregroundStyle(highlight ? QingYuTheme.ink : QingYuTheme.inkSecondary)
                    .lineLimit(1)
                    .truncationMode(.tail)
                Spacer(minLength: 8)
                Text(rightText)
                    .font(.qingYu(.caption, weight: highlight ? .semibold : .regular))
                    .foregroundStyle(rightColor)
                    .fixedSize()
            }
            .padding(.leading, highlight ? 10 : 12)
            .padding(.trailing, highlight ? 10 : 2)
            .padding(.vertical, 7)
            .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(fillColor))
            .overlay(RoundedRectangle(cornerRadius: 10, style: .continuous).strokeBorder(borderColor, lineWidth: 1))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(viewModel.checkingForUpdates && !highlight)
    }

    private func navRow(_ section: NavSection, height: CGFloat) -> some View {
        let selected = viewModel.selectedSection == section
        return Button { viewModel.selectedSection = section } label: {
            HStack(spacing: 11) {
                Image(systemName: section.symbolName)
                    .foregroundStyle(selected ? QingYuTheme.accent : QingYuTheme.inkSecondary)
                    .font(.qingYu(.section, weight: selected ? .semibold : .regular))
                    .frame(width: 23)
                Text(section.title).font(.qingYu(.body, weight: selected ? .semibold : .medium))
                Spacer(minLength: 2)
                if let count = badgeCount(for: section) {
                    Text("\(count)").font(.qingYu(.caption, weight: .medium, design: .rounded))
                        .monospacedDigit()
                        .foregroundStyle(QingYuTheme.inkSecondary)
                        .padding(.horizontal, 7).padding(.vertical, 3)
                        .background(selected ? QingYuTheme.accentSoft : QingYuTheme.surface.opacity(0.76), in: Capsule())
                }
            }
            .foregroundStyle(selected ? (QingYuTheme.isPearl ? QingYuTheme.ink : QingYuTheme.accent) : QingYuTheme.inkSecondary)
            .padding(.horizontal, 12)
            .frame(minHeight: height)
            .background {
                if selected {
                    if QingYuTheme.isPearl { PorcelainGround(shape: RoundedRectangle(cornerRadius: 11, style: .continuous)) }
                    else { RoundedRectangle(cornerRadius: 11).fill(QingYuTheme.surface) }
                }
            }
            .overlay(alignment: .leading) {
                if selected {
                    if !QingYuTheme.isPearl { Capsule().fill(QingYuTheme.accent).frame(width: 3, height: 19) }
                }
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(selected ? .isSelected : [])
    }

    private func badgeCount(for section: NavSection) -> Int? {
        switch section {
        case .history: return viewModel.history.isEmpty ? nil : viewModel.history.count
        default: return nil
        }
    }
}
