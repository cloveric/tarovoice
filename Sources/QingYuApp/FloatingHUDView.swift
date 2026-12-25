import SwiftUI
import QingYuCore

struct FloatingHUDView: View {
    @ObservedObject var viewModel: AppViewModel

    var isDesktop = false

    var body: some View {
        Group {
            if isDesktop && !viewModel.isFloatingPanelVisible {
                if viewModel.launcher == .expanded {
                    QuickPanel(viewModel: viewModel, floating: true)
                } else if viewModel.launcher == .compact {
                    FloatingLauncher(viewModel: viewModel)
                }
            } else {
                liveContent
            }
        }
        .padding(14)
        .fixedSize()
        .environment(\.locale, viewModel.interfaceLanguage.locale)
    }

    @ViewBuilder private var liveContent: some View {
        // One view for both, so the ball goes on moving when the words are being recognized.
        if QingYuTheme.isPearl, viewModel.hudMode.isRecording || viewModel.hudMode.isTranscribing {
            VStack(spacing: 6) {
                if viewModel.hudMode.isRecording { fallbackText }
                pearlRecording
            }
        } else {
            classicContent
        }
    }

    private var pearlRecording: some View {
        var title = uiText("正在听"), hint = "", location = EngineLocation.local, recording = false
        switch viewModel.hudMode {
        case .recording(let appName, let scene, let place):
            (recording, location, hint) = (true, place, uiText("目标：\(appName)（\(scene.title)）· \(place.detailLabel)"))
        case .transcribing(let engine, let place, let polishing):
            (location, hint) = (place, engine)
            title = polishing ? viewModel.recordingAction?.progress ?? uiText("AI 润色中…") : uiText("识别中…")
        default: break
        }
        return PearlRecording(look: viewModel.settings.recordingLook, voice: recording ? .listening : .working, title: title,
                              recorder: recording ? viewModel.recorder : nil, action: viewModel.recordingAction, location: location, hint: hint,
                              loudness: viewModel.pearlLoudness, done: recording ? { viewModel.stopRecordingAndTranscribe() } : nil,
                              cancel: { if recording { viewModel.dismissHUD() } else { viewModel.cancelTranscription() } })
    }

    @ViewBuilder private var fallbackText: some View {
        if isDesktop && !viewModel.previewFallback.isEmpty {
            Text(verbatim: viewModel.previewFallback)
                .font(.qingYu(.editor))
                .lineLimit(1).truncationMode(.head)
                .frame(width: 284)
                .padding(.horizontal, 12).padding(.vertical, 6)
                .background(Capsule().fill(QingYuTheme.hudBackground))
        }
    }

    @ViewBuilder private var classicContent: some View {
        switch viewModel.hudMode {
        case .hidden:
            EmptyView()
        case .recording(let appName, let scene, let location):
            VStack(spacing: 6) {
                fallbackText
                Metered(recorder: viewModel.recorder) { recorder in
                    RecordingCapsuleView(
                        appName: appName,
                        scene: scene,
                        location: location,
                        elapsed: recorder.elapsedSeconds,
                        levels: recorder.levels,
                        action: viewModel.recordingAction,
                        onStop: { viewModel.stopRecordingAndTranscribe() },
                        onCancel: { viewModel.dismissHUD() }
                    )
                }
            }
        case .transcribing(let engineLabel, let location, let isPolishing):
            TranscribingCapsuleView(
                engineLabel: engineLabel,
                location: location,
                isPolishing: isPolishing,
                action: viewModel.recordingAction,
                onCancel: { viewModel.cancelTranscription() }
            )
        case .candidates(let session):
            CompactCandidateHUD(
                session: session,
                activeDrawer: viewModel.activeDrawer,
                onToggleDrawer: { viewModel.toggleDrawer($0) },
                onEditText: { viewModel.updateEditedText($0) },
                onSwitchScene: { viewModel.switchCandidateScene(to: $0) },
                onToggleEdit: { viewModel.toggleEdit(id: $0) },
                onLearnPair: { viewModel.learnPair(from: $0, to: $1) },
                onRestoreRaw: { viewModel.restoreRawText() },
                onUseAlternative: { viewModel.useAlternativeCandidate($0) },
                onApplyAssociation: { viewModel.appendAssociationToCandidate($0) },
                onCopy: { viewModel.copyCurrentResult() },
                onCancel: { viewModel.dismissHUD() },
                onCommit: { viewModel.commitCurrentResult() },
                onManualPolish: { viewModel.triggerManualPolish() }
            )
            .frame(width: QingYuTheme.hudWidth)
            .overlay(alignment: .top) {
                if let problem = viewModel.candidateWarning {
                    Text(problem)
                        .font(.qingYu(.action, weight: .medium))
                        .foregroundStyle(QingYuTheme.warning)
                        .padding(8)
                        .background(Capsule().fill(QingYuTheme.warningSoft))
                        .allowsHitTesting(false)
                }
            }
        case .focusMismatch(let prompt):
            FocusMismatchCard(
                prompt: prompt,
                onReturnToExpected: { viewModel.resolveFocusMismatch(.returnToExpected) },
                onInsertIntoActual: { viewModel.resolveFocusMismatch(.insertIntoActual) },
                onCopyOnly: { viewModel.resolveFocusMismatch(.copyOnly) }
            )
            .frame(width: QingYuTheme.hudWidth)
        case .committed(let toast):
            CommittedToastCapsule(
                toast: toast,
                onCopy: { viewModel.copyCommittedText(id: toast.id) },
                onUndo: { viewModel.undoLastCommit() },
                onRevertRaw: {
                    guard case .committed(let current) = viewModel.hudMode, current.id == toast.id else { return }
                    viewModel.revertLastCommitToRaw()
                },
                onApplyLatePolish: { viewModel.applyLatePolishedCommit() },
                onClose: { viewModel.dismissHUD() }
            )
            .onReceive(NotificationCenter.default.publisher(for: NSMenu.didBeginTrackingNotification)) { note in
                guard let menu = note.object as? NSMenu, menu.item(withTitle: uiText("切回原文")) != nil else { return }
                viewModel.trackToastMenu(menu, active: true, id: toast.id)
            }
            .onReceive(NotificationCenter.default.publisher(for: NSMenu.didEndTrackingNotification)) { note in
                guard let menu = note.object as? NSMenu else { return }
                viewModel.trackToastMenu(menu, active: false, id: toast.id)
            }
        case .notice(let notice):
            LearningNoticeCapsule(
                notice: notice,
                onAction: { viewModel.actOnLearningNotice(notice) },
                onClose: { viewModel.dismissHUD() }
            )
        case .error(let info):
            ErrorRecoveryCard(
                info: info,
                onRetryAudio: { viewModel.retryPreservedAudio() },
                onRetryRecording: { viewModel.retryRecording() },
                onOpenMicSettings: { viewModel.openMicrophoneSettings() },
                onOpenAccessibilitySettings: { viewModel.openAccessibilitySettings() },
                onRecheckEngine: { Task { await viewModel.refreshEngineHealth() } },
                onCopyPreserved: { if let t = info.preservedText { viewModel.copyText(t) } },
                onClose: { viewModel.dismissHUD() }
            )
            .frame(width: QingYuTheme.hudWidth)
        }
    }
}

/// Keep the entire visible control inside the button's hit target.
private struct HUDTextStyle: ButtonStyle {
    var fill = AnyShapeStyle(Color.clear)
    var border: Color = .clear
    var compact = false

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .padding(.horizontal, compact ? 8 : 10)
            .frame(minHeight: QingYuTheme.controlHeight - (compact ? 4 : 0))
            .background(fill, in: RoundedRectangle(cornerRadius: 8))
            .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(border))
            .contentShape(Rectangle())
            .opacity(configuration.isPressed ? 0.62 : 1)
    }
}

// MARK: - 1. Recording Capsule (minimal pill, zero nested borders)

struct RecordingCapsuleView: View {
    let appName: String
    let scene: SceneMode
    let location: EngineLocation
    let elapsed: TimeInterval
    let levels: [CGFloat]
    var action: DictationAction?
    let onStop: () -> Void
    let onCancel: () -> Void

    private var formattedElapsed: String {
        let totalTenths = Int(elapsed * 10)
        let mins = totalTenths / 600
        let secs = (totalTenths % 600) / 10
        let tenths = totalTenths % 10
        return String(format: "%d:%02d.%d", mins, secs, tenths)
    }

    private var locationColor: Color {
        switch location {
        case .local: return QingYuTheme.success
        case .cloud: return QingYuTheme.warning
        case .simulated: return QingYuTheme.inkTertiary
        }
    }

    var body: some View {
        if QingYuTheme.isPearl {
            PearlRecording(voice: .listening, title: uiText("正在听"), elapsed: elapsed, action: action, location: location, done: onStop, cancel: onCancel)
        } else {
            capsule
        }
    }

    private var capsule: some View {
        HStack(spacing: 0) {
            HStack(spacing: 7) {
                QingYuLogoMark(size: 22, isRecording: true)
                Text(uiText("录音中"))
                    .font(.qingYu(.note, weight: .semibold))
                    .foregroundStyle(QingYuTheme.danger)

                HStack(spacing: 2.2) {
                    ForEach(Array(levels.suffix(8).enumerated()), id: \.offset) { _, level in
                        Capsule()
                            .fill(QingYuTheme.birdFlame)
                            .frame(width: 2.8, height: max(4, level * 20))
                    }
                }
                .frame(width: 38, height: 22, alignment: .trailing)
                .accessibilityHidden(true)

                Text(formattedElapsed)
                    .font(.qingYu(.note, weight: .medium, design: .rounded))
                    .monospacedDigit()
                    .foregroundStyle(QingYuTheme.inkSecondary)
            }
            .padding(.trailing, 9)
            .frame(minHeight: 30)
            .overlay { HUDDragArea() }

            Rectangle().fill(QingYuTheme.border).frame(width: 1, height: 14)

            if let action {
                ActionBadge(action: action).padding(.leading, 9)
            }

            HStack(spacing: 3) {
                Image(systemName: location.symbolName)
                Text(location.label)
            }
            .font(.qingYu(.caption, weight: .medium))
            .foregroundStyle(locationColor)
            .padding(.leading, 9)
            .help(uiText("目标：\(appName)（\(scene.title)）· \(location.detailLabel)"))

            CapsuleCloseButton(label: uiText("取消录音"), action: onCancel)
                .padding(.horizontal, 3)

            Button(action: onStop) {
                Text(uiText("完成"))
                    .font(.qingYu(.note, weight: .semibold))
                    .foregroundStyle(QingYuTheme.primaryInk)
                    .padding(.horizontal, 11)
                    .frame(minHeight: QingYuTheme.controlHeight - 4)
                    .background(Capsule().fill(QingYuTheme.primaryFill))
                    .contentShape(Capsule())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(uiText("停止录音并开始识别"))
        }
        .fixedSize()
        .padding(.leading, 10)
        .padding(.trailing, 5)
        .padding(.vertical, 5)
        .compactCapsule()
    }
}

/// Shows at a glance what a feature shortcut will do with this dictation.
struct ActionBadge: View {
    let action: DictationAction

    var body: some View {
        HStack(spacing: 3) {
            Image(systemName: action.symbolName)
            Text(verbatim: action.language == nil ? action.choice : "→ \(action.choice)")
        }
        .font(.qingYu(.caption, weight: .medium))
        .foregroundStyle(QingYuTheme.accent)
        .fixedSize()
        .help(action.title)
        .accessibilityLabel(action.title)
    }
}

private struct CapsuleCloseButton: View {
    let label: String
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Image(systemName: "xmark")
                .font(.system(size: 11, weight: .medium))
                .foregroundStyle(QingYuTheme.inkTertiary)
                .frame(width: 30, height: 30)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
        .help(label)
    }
}

private extension View {
    func compactCapsule(border: Color? = nil) -> some View {
        background { if QingYuTheme.isPearl { PorcelainGround(shape: Capsule()) } else { Capsule().fill(QingYuTheme.hudBackground) } }
            .overlay(Capsule().strokeBorder(border ?? (QingYuTheme.isPearl ? .clear : QingYuTheme.border), lineWidth: 0.8))
            .shadow(color: .black.opacity(0.115), radius: 9, y: 4)
            .shadow(color: .black.opacity(0.045), radius: 1.5, y: 1)
    }
}

// MARK: - 2. Transcribing Capsule

struct TranscribingCapsuleView: View {
    let engineLabel: String
    let location: EngineLocation
    var isPolishing: Bool = false
    var action: DictationAction?
    let onCancel: () -> Void

    private var locationColor: Color {
        switch location {
        case .local: return QingYuTheme.success
        case .cloud: return QingYuTheme.warning
        case .simulated: return QingYuTheme.inkTertiary
        }
    }

    var body: some View {
        if QingYuTheme.isPearl {
            PearlRecording(voice: .working, title: isPolishing ? action?.progress ?? uiText("AI 润色中…") : uiText("识别中…"), action: action, location: location, cancel: onCancel)
        } else {
            capsule
        }
    }

    private var capsule: some View {
        HStack(spacing: 9) {
            HStack(spacing: 9) {
                QingYuLogoMark(size: 24)
                ProgressView()
                    .controlSize(.regular)
                    .scaleEffect(0.8)
                Text(isPolishing ? action?.progress ?? uiText("AI 润色中…") : uiText("识别中…"))
                    .font(.qingYu(.action, weight: .medium))
                    .foregroundStyle(QingYuTheme.ink)
                    .fixedSize()
                if let action { ActionBadge(action: action) }
            }
            .overlay { HUDDragArea() }

            HStack(spacing: 3) {
                Image(systemName: location.symbolName)
                    .font(.qingYu(.caption))
                Text(location.label)
                    .font(.qingYu(.note, weight: .medium))
            }
            .foregroundStyle(locationColor)
            .fixedSize()
            .help(engineLabel)
            Button(uiText("取消"), action: onCancel)
                .font(.qingYu(.note, weight: .medium))
                .foregroundStyle(QingYuTheme.inkTertiary)
                .buttonStyle(HUDTextStyle())
                .accessibilityLabel(!isPolishing ? uiText("取消当前识别") : action?.language == nil ? uiText("取消当前润色") : uiText("取消翻译"))
        }
        .padding(.horizontal, 13)
        .padding(.vertical, 8)
        .background(Capsule().fill(QingYuTheme.hudBackground))
        .overlay(Capsule().strokeBorder(QingYuTheme.border, lineWidth: 0.8))
        .shadow(color: Color.black.opacity(0.14), radius: 18, y: 7)
        .shadow(color: Color.black.opacity(0.05), radius: 3, y: 1)
    }
}

// MARK: - 3. Minimal Candidate HUD (Single-surface editable text + whisper action bar)

/// Report the natural height under a fixed width, even when NSHostingView
/// proposes the panel's previous (taller) size during a drawer switch.
private struct DrawerViewport: Layout {
    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        guard let content = subviews.first else { return .zero }
        let size = content.sizeThatFits(.unspecified)
        return CGSize(width: size.width, height: min(224, size.height))
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        subviews.first?.place(at: bounds.origin, anchor: .topLeading, proposal: .unspecified)
    }
}

struct CompactCandidateHUD: View {
    let session: CandidateSession
    let activeDrawer: HUDDrawer?
    let onToggleDrawer: (HUDDrawer) -> Void
    let onEditText: (String) -> Void
    let onSwitchScene: (SceneMode) -> Void
    let onToggleEdit: (String) -> Void
    let onLearnPair: (String, String) -> Void
    let onRestoreRaw: () -> Void
    let onUseAlternative: (CandidateItem) -> Void
    let onApplyAssociation: (AssociationItem) -> Void
    let onCopy: () -> Void
    let onCancel: () -> Void
    let onCommit: () -> Void
    var onManualPolish: (() -> Void)? = nil

    @State private var isHoveringText = false
    @Environment(\.colorScheme) private var colorScheme

    private var appliedCount: Int { session.appliedEdits.count }
    private var suggestedCount: Int { session.suggestedEdits.count }
    private var latencyText: String {
        if let llmMs = session.llmLatencyMs, session.asrLatencyMs > 0 {
            return "\(session.asrLatencyMs)+\(llmMs) ms"
        }
        if let llmMs = session.llmLatencyMs {
            return "\(llmMs) ms"
        }
        return session.asrLatencyMs > 0 ? "\(session.asrLatencyMs) ms" : "\(session.polishLatencyMs) ms"
    }

    private var locationColor: Color {
        switch session.engineLocation {
        case .local: return QingYuTheme.success
        case .cloud: return QingYuTheme.warning
        case .simulated: return QingYuTheme.inkTertiary
        }
    }

    private func drawers(for alternatives: [CandidateItem]) -> [HUDDrawer] {
        var list: [HUDDrawer] = []
        if appliedCount > 0 || session.hasChangesFromRaw { list.append(.changes) }
        if suggestedCount > 0 { list.append(.suggestions) }
        if !alternatives.isEmpty { list.append(.alternatives) }
        if !session.associations.isEmpty { list.append(.associations) }
        return list
    }

    /// Keep at most 2 quiet inline links in the footer; overflow the rest into the `···` menu.
    /// If the user opens an overflow drawer, promote it temporarily so it stays easy to toggle off.
    private func inlineLinks(from availableDrawers: [HUDDrawer]) -> [HUDDrawer] {
        var picked = Array(availableDrawers.prefix(2))
        if let active = activeDrawer, availableDrawers.contains(active), !picked.contains(active) {
            if picked.count >= 2 { picked.removeLast() }
            picked.append(active)
        }
        return picked
    }

    var body: some View {
        // Similarity filtering runs once per edit, not once per footer link and menu item.
        let alternatives = session.alternativeCandidates
        let availableDrawers = drawers(for: alternatives)
        let inlineDrawers = inlineLinks(from: availableDrawers)
        let overflowDrawers = availableDrawers.filter { !inlineDrawers.contains($0) }
        let visibleDrawer = activeDrawer.flatMap { availableDrawers.contains($0) ? $0 : nil }
        VStack(alignment: .leading, spacing: 0) {
            candidateHeader
            candidateEditor(maxLines: visibleDrawer == nil ? 8 : 5)
            candidateDrawer(visibleDrawer, alternatives: alternatives)
            Rectangle().fill(QingYuTheme.border.opacity(0.75)).frame(height: 0.5)
            candidateFooter(inlineDrawers: inlineDrawers, overflowDrawers: overflowDrawers,
                            alternativeCount: alternatives.count)
        }
        .background(QingYuTheme.hudBackground)
        .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .strokeBorder(
                    colorScheme == .dark ? Color.white.opacity(0.11) : Color.black.opacity(0.08),
                    lineWidth: 0.8
                )
        )
        .shadow(color: Color.black.opacity(colorScheme == .dark ? 0.38 : 0.14), radius: 26, y: 12)
        .shadow(color: Color.black.opacity(colorScheme == .dark ? 0.22 : 0.05), radius: 4, y: 1)
    }

    private var candidateHeader: some View {
        HStack(spacing: 6) {
            Group { if QingYuTheme.isPearl { PearlView(radius: 10, y: 14, ripples: false).frame(width: 30, height: 30) } else { QingYuLogoMark(size: 22) } }
                .overlay { HUDDragArea() }

            Menu {
                ForEach(SceneMode.concreteCases) { mode in
                    Button {
                        onSwitchScene(mode)
                    } label: {
                        Label(mode.title, systemImage: mode == session.scene ? "checkmark" : mode.symbolName)
                    }
                }
            } label: {
                Text(session.scene.shortTitle)
                    .font(.qingYu(.note, weight: .medium))
                    .foregroundStyle(QingYuTheme.inkSecondary)
            }
            .menuStyle(.borderlessButton)
            .fixedSize()
            .help(uiText("切换场景（Tab）"))
            .accessibilityLabel(uiText("当前场景：\(session.scene.title)，点击切换"))

            Text("·")
                .font(.qingYu(.caption))
                .foregroundStyle(QingYuTheme.inkTertiary)

            Text(session.activeAppName)
                .font(.qingYu(.note))
                .foregroundStyle(QingYuTheme.inkTertiary)
                .lineLimit(1)
                .overlay { HUDDragArea() }

            if session.hasManualEdits {
                Text(uiText("· 已编辑"))
                    .font(.qingYu(.caption))
                    .foregroundStyle(QingYuTheme.inkTertiary)
            }

            if session.isPrivateApp {
                HStack(spacing: 3) {
                    Image(systemName: "lock.fill")
                        .font(.qingYu(.caption))
                    Text(uiText("隐私"))
                        .font(.qingYu(.caption, weight: .medium))
                }
                .foregroundStyle(QingYuTheme.warning)
                .padding(.leading, 2)
            }

            Spacer(minLength: 8)

            if session.isPolishing {
                HStack(spacing: 4) {
                    ProgressView().controlSize(.mini).scaleEffect(0.75)
                    Text(session.action?.progress ?? uiText("AI 润色中…"))
                        .font(.qingYu(.caption, weight: .medium))
                }
                .foregroundStyle(QingYuTheme.accent)
                .padding(.horizontal, 7).padding(.vertical, 2)
                .background(Capsule().fill(QingYuTheme.accentSoft))
                .fixedSize()
            } else if let action = session.action {
                if session.primaryStyle == .aiPolished {
                    ActionBadge(action: action).help(session.rewriteEngineLabel)
                } else {
                    Label(action.language == nil ? uiText("未润色") : uiText("未翻译"), systemImage: "exclamationmark.triangle.fill")
                        .font(.qingYu(.caption, weight: .medium))
                        .foregroundStyle(QingYuTheme.warning)
                        .fixedSize()
                }
            } else if session.primaryStyle == .aiPolished {
                HStack(spacing: 3) {
                    Image(systemName: "sparkles").font(.qingYu(.caption))
                    Text(session.rewriteEngineLabel).font(.qingYu(.caption, weight: .medium))
                }
                .foregroundStyle(QingYuTheme.accent)
                .fixedSize()
            }

            HStack(spacing: 3.5) {
                Image(systemName: session.engineLocation.symbolName)
                    .font(.qingYu(.caption, weight: .medium))
                Text(session.engineLocation.label)
                    .font(.qingYu(.caption, weight: .medium))
            }
            .foregroundStyle(locationColor)
            .fixedSize()
            .help("\(session.engineLocation.detailLabel) · \(session.asrEngineLabel) · \(latencyText)")
            .accessibilityLabel(uiText("识别完成，\(session.engineLocation.detailLabel)"))
        }
        .padding(.horizontal, 16)
        .padding(.top, 12)
        .padding(.bottom, 8)
    }

    private func candidateEditor(maxLines: Int) -> some View {
        TextField(
            uiText("识别结果（可直接编辑）"),
            text: Binding(
                get: { session.editedText },
                set: { onEditText($0) }
            ),
            axis: .vertical
        )
        .textFieldStyle(.plain)
        .font(.qingYu(.editor))
        .foregroundStyle(QingYuTheme.ink)
        .lineSpacing(6)
        .lineLimit(1...maxLines)
        .fixedSize(horizontal: false, vertical: true)
        .padding(.horizontal, 8)
        .padding(.vertical, 6)
        .background(
            RoundedRectangle(cornerRadius: 8, style: .continuous)
                .fill(isHoveringText ? QingYuTheme.surfaceSubtle.opacity(0.48) : Color.clear)
        )
        .padding(.horizontal, 8)
        .padding(.bottom, 10)
        .onHover { isHoveringText = $0 }
        .onKeyPress(keys: Set<KeyEquivalent>([.return, .escape])) { press in
            // Embedded sandbox editor has no NSPanel monitor. Respect IME composition.
            if let input = NSApp.keyWindow?.firstResponder as? NSTextInputClient,
               input.hasMarkedText() { return .ignored }
            if press.key == .return && press.modifiers == .command {
                onCommit()
                return .handled
            }
            if press.key == .escape && press.modifiers.isEmpty {
                onCancel()
                return .handled
            }
            return .ignored
        }
        .accessibilityLabel(uiText("可编辑的识别结果"))
    }

    @ViewBuilder private func candidateDrawer(_ visibleDrawer: HUDDrawer?, alternatives: [CandidateItem]) -> some View {
        if let drawer = visibleDrawer {
            let inner = drawerContent(drawer, alternatives: alternatives)
                .frame(width: QingYuTheme.hudWidth - 48, alignment: .topLeading)
            DrawerViewport {
                inner.fixedSize(horizontal: false, vertical: true).hidden()
            }
            .overlay(alignment: .topLeading) {
                ScrollView(.vertical, showsIndicators: true) { inner }
                    .scrollBounceBehavior(.basedOnSize)
                    .id(drawer)
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 10)
            .frame(maxWidth: .infinity, alignment: .topLeading)
            .background(
                RoundedRectangle(cornerRadius: 10, style: .continuous)
                    .fill(QingYuTheme.surfaceSubtle.opacity(colorScheme == .dark ? 0.65 : 0.72))
            )
            .overlay(
                RoundedRectangle(cornerRadius: 10, style: .continuous)
                    .strokeBorder(QingYuTheme.border.opacity(0.7), lineWidth: 0.5)
            )
            .padding(.horizontal, 12)
            .padding(.bottom, 10)
        }
    }

    private var polishLabel: String {
        if session.action?.language != nil {
            return session.isPolishing ? uiText("取消翻译") : session.cachedLLMPolish != nil ? uiText("重新翻译") : uiText("翻译")
        }
        return session.isPolishing ? uiText("取消润色") : session.cachedLLMPolish != nil ? uiText("重新润色")
            : session.action == nil ? uiText("深度整理") : uiText("AI 润色")
    }

    private func candidateFooter(inlineDrawers: [HUDDrawer], overflowDrawers: [HUDDrawer], alternativeCount: Int) -> some View {
        HStack(spacing: 6) {
            ForEach(inlineDrawers, id: \.self) { drawer in
                footerDrawerLink(drawer, alternativeCount: alternativeCount)
            }

            if !overflowDrawers.isEmpty || session.hasChangesFromRaw {
                Menu {
                    ForEach(overflowDrawers, id: \.self) { drawer in
                        Button {
                            onToggleDrawer(drawer)
                        } label: {
                            Label(drawerLabel(drawer, alternativeCount: alternativeCount), systemImage: drawerIcon(drawer))
                        }
                    }
                    if session.hasChangesFromRaw {
                        if !overflowDrawers.isEmpty { Divider() }
                        Button(action: onRestoreRaw) {
                            Label(uiText("恢复原文"), systemImage: "arrow.uturn.backward")
                        }
                    }
                    Divider()
                    Text("\(session.asrEngineLabel) · \(latencyText)")
                } label: {
                    Image(systemName: "ellipsis")
                        .font(.qingYu(.action, weight: .semibold))
                        .foregroundStyle(QingYuTheme.inkSecondary)
                        .frame(width: 34, height: 34)
                        .contentShape(Rectangle())
                }
                .menuStyle(.borderlessButton)
                .menuIndicator(.hidden)
                .fixedSize()
                .help(uiText("更多选项（其他候选、联想、恢复原文）"))
                .accessibilityLabel(uiText("更多选项"))
            }

            Spacer(minLength: 8)

            if !session.isPrivateApp, let onManualPolish {
                Button(action: onManualPolish) {
                    let icon = Image(systemName: session.isPolishing ? "xmark" : session.action?.symbolName ?? "sparkles")
                        .font(.qingYu(.caption, weight: .semibold))
                    // The label is dropped rather than cut off when the footer is full.
                    ViewThatFits(in: .horizontal) {
                        HStack(spacing: 3.5) {
                            icon
                            Text(polishLabel).font(.qingYu(.caption, weight: .medium)).fixedSize()
                        }
                        icon
                    }
                    .foregroundStyle(session.isPolishing ? QingYuTheme.warning : QingYuTheme.accent)
                    .padding(.horizontal, 8)
                    .frame(height: 28)
                    .background(Capsule().fill(session.isPolishing ? QingYuTheme.warningSoft : QingYuTheme.accentSoft))
                }
                .buttonStyle(.plain)
                .help(session.action == nil ? uiText("使用 AI 后端润色当前听写（不限字数）") : polishLabel)
                .accessibilityLabel(polishLabel)
            }

            Button(action: onCopy) {
                Image(systemName: "doc.on.doc")
                    .font(.qingYu(.action, weight: .medium))
                    .foregroundStyle(QingYuTheme.inkSecondary)
                    .frame(width: 34, height: 34)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .help(uiText("复制当前文本"))
            .accessibilityLabel(uiText("复制当前文本"))

            Button(action: onCancel) {
                Text(uiText("取消"))
                    .font(.qingYu(.action, weight: .medium))
                    .foregroundStyle(QingYuTheme.inkSecondary)
                    .padding(.horizontal, 8)
                    .padding(.vertical, 7)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .help(uiText("取消（Esc）"))
            .accessibilityLabel(uiText("取消并关闭浮窗"))

            Button(action: onCommit) {
                HStack(spacing: 5) {
                    Text(uiText("上屏"))
                        .font(.qingYu(.body, weight: .semibold))
                    Text("⌘↵")
                        .font(.qingYu(.caption, weight: .medium, design: .rounded))
                        .opacity(0.76)
                }
                .foregroundStyle(QingYuTheme.primaryInk)
                .padding(.horizontal, 12)
                .padding(.vertical, 8)
                .background(RoundedRectangle(cornerRadius: 8, style: .continuous).fill(QingYuTheme.primaryFill))
            }
            .buttonStyle(.plain)
            .help(uiText("上屏到「\(session.activeAppName)」（⌘↵）"))
            .accessibilityLabel(uiText("确认上屏到\(session.activeAppName)"))
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
    }

    private func drawerLabel(_ drawer: HUDDrawer, alternativeCount: Int) -> String {
        switch drawer {
        case .changes: return appliedCount > 0 ? uiText("改动 \(appliedCount)") : uiText("原文")
        case .suggestions: return uiText("建议 \(suggestedCount)")
        case .alternatives: return uiText("候选 \(alternativeCount)")
        case .associations: return uiText("联想 \(session.associations.count)")
        }
    }

    private func drawerIcon(_ drawer: HUDDrawer) -> String {
        switch drawer {
        case .changes: return "text.badge.checkmark"
        case .suggestions: return "exclamationmark.circle"
        case .alternatives: return "list.bullet.rectangle"
        case .associations: return "sparkles"
        }
    }

    private func footerDrawerLink(_ drawer: HUDDrawer, alternativeCount: Int) -> some View {
        let isOpen = activeDrawer == drawer
        let label = drawerLabel(drawer, alternativeCount: alternativeCount)
        let isSuggestion = drawer == .suggestions
        let fg: Color = {
            if isSuggestion { return QingYuTheme.warning }
            if isOpen { return drawer == .associations ? QingYuTheme.indigo : QingYuTheme.accent }
            return QingYuTheme.inkSecondary
        }()
        let bg: Color = {
            if !isOpen { return Color.clear }
            if isSuggestion { return QingYuTheme.warningSoft }
            return drawer == .associations ? QingYuTheme.indigoSoft : QingYuTheme.accentSoft
        }()
        return Button {
            onToggleDrawer(drawer)
        } label: {
            HStack(spacing: 3.5) {
                if isSuggestion {
                    Image(systemName: "exclamationmark.circle.fill")
                        .font(.qingYu(.caption))
                }
                Text(label)
                    .font(.qingYu(.action, weight: (isOpen || isSuggestion) ? .semibold : .medium))
            }
            .foregroundStyle(fg)
            .padding(.horizontal, isOpen ? 8 : 6)
            .padding(.vertical, 6)
            .background(Capsule().fill(bg))
            .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(isOpen ? uiText("收起\(label)") : uiText("展开\(label)"))
    }

    @ViewBuilder
    private func drawerContent(_ drawer: HUDDrawer, alternatives: [CandidateItem]) -> some View {
        switch drawer {
        case .changes:
            VStack(alignment: .leading, spacing: 8) {
                HStack {
                    Text(uiText("改动对比（删除线为移除，下划线为新增）"))
                        .font(.qingYu(.caption, weight: .semibold))
                        .foregroundStyle(QingYuTheme.inkSecondary)
                    Spacer()
                    if session.hasChangesFromRaw {
                        Button(uiText("一键恢复原文"), action: onRestoreRaw)
                            .font(.qingYu(.caption, weight: .semibold))
                            .foregroundStyle(QingYuTheme.accent)
                            .buttonStyle(HUDTextStyle(compact: true))
                    }
                }

                InlineDiffView(segments: session.diffSegments)
                    .padding(8)
                    .background(RoundedRectangle(cornerRadius: 8).fill(QingYuTheme.surface))
                    .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(QingYuTheme.border, lineWidth: 1))

                let visibleAppliedEdits: [TextEditItem] = {
                    if let llmEdit = session.appliedEdits.first(where: { $0.kind == .llmRewrite }) {
                        return [llmEdit]
                    }
                    return session.appliedEdits
                }()
                if !visibleAppliedEdits.isEmpty {
                    VStack(spacing: 5) {
                        ForEach(visibleAppliedEdits) { edit in
                            HStack(spacing: 8) {
                                Image(systemName: edit.risk.symbolName)
                                    .font(.qingYu(.caption))
                                    .foregroundStyle(QingYuTheme.accent)
                                Text(editSummary(edit))
                                    .font(.qingYu(.note))
                                    .foregroundStyle(QingYuTheme.ink)
                                    .lineLimit(2)
                                    .frame(maxWidth: .infinity, alignment: .leading)
                                Button(uiText("撤销")) { onToggleEdit(edit.id) }
                                    .font(.qingYu(.caption, weight: .medium))
                                    .foregroundStyle(QingYuTheme.ink)
                                    .buttonStyle(HUDTextStyle(fill: AnyShapeStyle(QingYuTheme.surface), border: QingYuTheme.border, compact: true))
                            }
                        }
                    }
                }

                Text("\(session.asrEngineLabel) · \(latencyText) · \(session.primaryStyle.title)")
                    .font(.qingYu(.caption))
                    .foregroundStyle(QingYuTheme.inkTertiary)
                    .padding(.top, 2)
            }

        case .suggestions:
            VStack(alignment: .leading, spacing: 8) {
                Text(uiText("以下改动可能影响原意、人名或数字，默认未静默覆盖："))
                    .font(.qingYu(.caption, weight: .medium))
                    .foregroundStyle(QingYuTheme.warning)
                ForEach(session.suggestedEdits) { edit in
                    VStack(alignment: .leading, spacing: 6) {
                        HStack(alignment: .top, spacing: 8) {
                            Image(systemName: edit.risk.symbolName)
                                .font(.qingYu(.action))
                                .foregroundStyle(QingYuTheme.warning)
                                .padding(.top, 1)
                            VStack(alignment: .leading, spacing: 3) {
                                Text(editSummary(edit))
                                    .font(.qingYu(.action, weight: .medium))
                                    .foregroundStyle(QingYuTheme.ink)
                                    .fixedSize(horizontal: false, vertical: true)
                                if let note = edit.protectionNote {
                                    Text(note)
                                        .font(.qingYu(.caption))
                                        .foregroundStyle(QingYuTheme.inkTertiary)
                                }
                            }
                            Spacer()
                            HStack(spacing: 6) {
                                if edit.learnablePair {
                                    Button(uiText("记住词条")) {
                                        onLearnPair(edit.original, edit.replacement)
                                    }
                                    .font(.qingYu(.caption, weight: .medium))
                                    .foregroundStyle(QingYuTheme.inkSecondary)
                                    .buttonStyle(HUDTextStyle(fill: AnyShapeStyle(QingYuTheme.surface), border: QingYuTheme.border, compact: true))
                                }
                                Button(uiText("应用")) { onToggleEdit(edit.id) }
                                    .font(.qingYu(.caption, weight: .semibold))
                                    .foregroundStyle(QingYuTheme.warning)
                                    .buttonStyle(HUDTextStyle(fill: AnyShapeStyle(QingYuTheme.warningSoft), border: QingYuTheme.warningBorder, compact: true))
                            }
                        }
                    }
                    .padding(8)
                    .background(RoundedRectangle(cornerRadius: 8).fill(QingYuTheme.surface))
                    .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(QingYuTheme.border, lineWidth: 1))
                }
            }

        case .alternatives:
            VStack(alignment: .leading, spacing: 6) {
                ForEach(alternatives) { item in
                    HStack(alignment: .top, spacing: 8) {
                        VStack(alignment: .leading, spacing: 3) {
                            HStack(spacing: 6) {
                                Text(item.style.title)
                                    .font(.qingYu(.caption, weight: .semibold))
                                    .foregroundStyle(item.isHighRisk ? QingYuTheme.warning : QingYuTheme.accent)
                                if let note = item.note, note != item.style.title {
                                    Text(note)
                                        .font(.qingYu(.caption))
                                        .foregroundStyle(QingYuTheme.inkTertiary)
                                }
                            }
                            Text(item.text)
                                .font(.qingYu(.action))
                                .foregroundStyle(QingYuTheme.ink)
                                .lineLimit(2)
                                .lineSpacing(3)
                        }
                        Spacer()
                        Button(uiText("采用")) { onUseAlternative(item) }
                            .font(.qingYu(.caption, weight: .semibold))
                            .foregroundStyle(QingYuTheme.accent)
                            .buttonStyle(HUDTextStyle(fill: AnyShapeStyle(QingYuTheme.accentSoft), compact: true))
                    }
                    .padding(8)
                    .background(RoundedRectangle(cornerRadius: 8).fill(QingYuTheme.surface))
                    .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(QingYuTheme.border, lineWidth: 1))
                }
            }

        case .associations:
            FlowLayout(spacing: 6, lineSpacing: 6) {
                ForEach(session.associations) { item in
                    Button {
                        onApplyAssociation(item)
                    } label: {
                        HStack(spacing: 4) {
                            Text(item.displayText)
                                .font(.qingYu(.action))
                                .foregroundStyle(QingYuTheme.ink)
                                .lineLimit(1)
                            Text(item.source.label)
                                .font(.qingYu(.caption, weight: .medium))
                                .foregroundStyle(QingYuTheme.indigo)
                        }
                        .padding(.horizontal, 9)
                        .padding(.vertical, 4.5)
                        .background(RoundedRectangle(cornerRadius: 8).fill(QingYuTheme.indigoSoft))
                        .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(QingYuTheme.indigoBorder.opacity(0.6), lineWidth: 1))
                    }
                    .buttonStyle(.plain)
                }
            }
        }
    }

    private func editSummary(_ edit: TextEditItem) -> String {
        switch edit.kind {
        case .punctuationAndSpacing, .enumeration, .tonePolish:
            return uiText("\(edit.kind.label)：\(edit.reason)")
        case .fillerRemoval:
            return edit.reason
        case .aliasCorrection, .termRestoration, .homophone, .spokenNumber:
            return uiText("\(edit.original) → \(edit.replacement)（\(edit.kind.label)）")
        case .selfCorrection, .llmRewrite:
            let shortOrig = edit.original.count > 26 ? String(edit.original.prefix(26)) + "…" : edit.original
            let shortRep = edit.replacement.count > 26 ? String(edit.replacement.prefix(26)) + "…" : edit.replacement
            let change = "\(shortOrig) → \(shortRep)"
            return uiText("\(edit.reason)：\(change)")
        }
    }
}

// MARK: - 4. Focus Mismatch Guard Card

struct FocusMismatchCard: View {
    let prompt: FocusMismatchPrompt
    let onReturnToExpected: () -> Void
    let onInsertIntoActual: () -> Void
    let onCopyOnly: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                Image(systemName: "exclamationmark.triangle.fill")
                    .font(.qingYu(.editor))
                    .foregroundStyle(QingYuTheme.warning)
                Text(uiText("焦点已切换，已暂停自动上屏"))
                    .font(.qingYu(.body, weight: .semibold))
                    .foregroundStyle(QingYuTheme.ink)
                Spacer()
                PillTag(text: uiText("防误插入"), foreground: QingYuTheme.warning, background: QingYuTheme.warningSoft, icon: "shield.lefthalf.filled")
            }
            .overlay { HUDDragArea() }

            Text(uiText("录音开始时你在「\(prompt.expected.appName)」，当前前台是「\(prompt.actual.appName)」。请选择上屏目标，或只复制文本。"))
                .font(.qingYu(.action))
                .foregroundStyle(QingYuTheme.inkSecondary)
                .lineSpacing(3.5)

            Text(prompt.text)
                .font(.qingYu(.action))
                .foregroundStyle(QingYuTheme.ink)
                .lineLimit(2)
                .padding(8)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(RoundedRectangle(cornerRadius: 8).fill(QingYuTheme.surfaceSubtle))

            ViewThatFits(in: .horizontal) {
                HStack(spacing: 8) { targetButtons }.fixedSize(horizontal: true, vertical: false)
                VStack(alignment: .leading, spacing: 8) { targetButtons }
            }
        }
        .padding(14)
        .background(QingYuTheme.hudBackground)
        .clipShape(RoundedRectangle(cornerRadius: QingYuTheme.panelRadius, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: QingYuTheme.panelRadius, style: .continuous)
                .strokeBorder(QingYuTheme.warningBorder, lineWidth: 1)
        )
        .shadow(color: Color.black.opacity(0.20), radius: 20, y: 8)
    }

    @ViewBuilder private var targetButtons: some View {
        Button(uiText("仅复制到剪贴板"), action: onCopyOnly)
            .font(.qingYu(.action, weight: .medium))
            .foregroundStyle(QingYuTheme.inkSecondary)
            .buttonStyle(HUDTextStyle(fill: AnyShapeStyle(QingYuTheme.surfaceSubtle)))

        Button(uiText("插入「\(prompt.actual.appName)」"), action: onInsertIntoActual)
            .font(.qingYu(.action, weight: .medium))
            .foregroundStyle(QingYuTheme.ink)
            .buttonStyle(HUDTextStyle(fill: AnyShapeStyle(QingYuTheme.surface), border: QingYuTheme.borderStrong))

        Button(uiText("切回「\(prompt.expected.appName)」上屏"), action: onReturnToExpected)
            .font(.qingYu(.action, weight: .semibold))
            .foregroundStyle(QingYuTheme.primaryInk)
            .buttonStyle(HUDTextStyle(fill: QingYuTheme.primaryFill))
    }
}

// MARK: - 5. Committed Toast Capsule

/// “Remembered TaroBird · Undo”. Appears by itself, takes no focus and goes away by itself.
struct LearningNoticeCapsule: View {
    let notice: LearningNotice
    let onAction: () -> Void
    let onClose: () -> Void

    var body: some View {
        HStack(spacing: 0) {
            HStack(spacing: 6) {
                Image(systemName: notice.symbolName)
                    .font(.qingYu(.caption, weight: .semibold))
                    .foregroundStyle(QingYuTheme.accent)
                Text(notice.title)
                    .font(.qingYu(.caption, weight: .medium))
                    .foregroundStyle(QingYuTheme.inkSecondary)
                if !notice.detail.isEmpty {
                    Text(verbatim: notice.detail)
                        .font(.qingYu(.note, weight: .semibold))
                        .foregroundStyle(QingYuTheme.ink)
                        .lineLimit(1)
                        .frame(maxWidth: 260, alignment: .leading)
                }
            }
            .padding(.leading, 15)
            .padding(.trailing, 12)
            .frame(minHeight: 30)
            .overlay { HUDDragArea() }
            .help(notice.hint)
            Rectangle().fill(QingYuTheme.border).frame(width: 1, height: 16).padding(.trailing, 5)
            Button(action: onAction) {
                Text(notice.actionTitle)
                    .font(.qingYu(.caption, weight: .medium))
                    .foregroundStyle(QingYuTheme.ink)
                    .padding(.horizontal, 6)
                    .frame(height: 30)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            CapsuleCloseButton(label: uiText("关闭"), action: onClose)
        }
        .fixedSize()
        .padding(.trailing, 6)
        .padding(.vertical, 5)
        .compactCapsule()
    }
}

struct CommittedToastCapsule: View {
    let toast: CommittedToast
    let onCopy: () -> Void
    let onUndo: () -> Void
    let onRevertRaw: () -> Void
    var onApplyLatePolish: (() -> Void)? = nil
    let onClose: () -> Void

    var body: some View {
        HStack(spacing: 0) {
            HStack(spacing: 6) {
                Image(systemName: toast.isPasteRequest ? "arrow.up.right" : "checkmark.circle.fill")
                    .font(.qingYu(.caption, weight: .semibold))
                    .foregroundStyle(toast.isPasteRequest ? QingYuTheme.accent : QingYuTheme.success)
                Text(toast.outcomeTitle)
                    .font(.qingYu(.caption, weight: .medium))
                    .foregroundStyle(QingYuTheme.inkSecondary)
                Circle().fill(QingYuTheme.inkTertiary.opacity(0.55))
                    .frame(width: 3, height: 3).padding(.horizontal, 1)
                if toast.isClipboardFallback {
                    VStack(alignment: .leading, spacing: 1) {
                        Text(toast.outcomeNote)
                            .font(.qingYu(.note, weight: .medium))
                            .foregroundStyle(QingYuTheme.ink)
                            .fixedSize(horizontal: false, vertical: true)
                        Text(toast.text)
                            .font(.qingYu(.caption))
                            .foregroundStyle(QingYuTheme.inkTertiary)
                            .lineLimit(1)
                    }
                    .frame(maxWidth: 235, alignment: .leading)
                } else {
                    Text(toast.outcomeNote)
                        .lineLimit(1)
                        .font(.qingYu(.note, weight: .semibold))
                        .foregroundStyle(QingYuTheme.ink)
                        .frame(maxWidth: 172, alignment: .leading)
                        .help(toast.outcomeNote)
                }
            }
            .padding(.leading, 15)
            .padding(.trailing, 12)
            .frame(minHeight: 30)
            .overlay { HUDDragArea() }
            Rectangle().fill(QingYuTheme.border).frame(width: 1, height: 16).padding(.trailing, 5)

            if toast.isPasteRequest {
                Button(action: onCopy) {
                    Image(systemName: "doc.on.doc")
                        .font(.qingYu(.action, weight: .medium))
                        .foregroundStyle(QingYuTheme.inkSecondary)
                        .frame(width: 29, height: 30)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(uiText("复制当前文本"))
                .help(uiText("未上屏？复制本次听写后手动粘贴"))
            }
            if toast.polishPending {
                HStack(spacing: 4) {
                    ProgressView().controlSize(.mini)
                    Text(uiText("润色中…")).font(.qingYu(.caption))
                }
                .foregroundStyle(QingYuTheme.inkSecondary)
                .padding(.horizontal, 5)
            } else if toast.latePolishedText != nil, let onApplyLatePolish {
                Button(uiText("换成润色版"), action: onApplyLatePolish)
                    .font(.qingYu(.note, weight: .semibold))
                    .foregroundStyle(QingYuTheme.primaryInk)
                    .buttonStyle(HUDTextStyle(fill: QingYuTheme.primaryFill, compact: true))
            }
            if !toast.isClipboardFallback {
                Button(action: onUndo) {
                    Text(uiText("撤销"))
                        .font(.qingYu(.caption, weight: .medium))
                        .foregroundStyle(QingYuTheme.ink)
                        .padding(.horizontal, 6)
                        .frame(height: 30)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
            }
            if toast.text != toast.rawText {
                if toast.isClipboardFallback {
                    Button(uiText("复制原文"), action: onRevertRaw)
                        .font(.qingYu(.note, weight: .semibold))
                        .foregroundStyle(QingYuTheme.accent)
                        .buttonStyle(HUDTextStyle(fill: AnyShapeStyle(QingYuTheme.accentSoft), compact: true))
                } else {
                    Menu {
                        Button(action: onRevertRaw) {
                            Label(uiText("切回原文"), systemImage: "arrow.uturn.backward")
                        }
                    } label: {
                        Image(systemName: "ellipsis")
                            .font(.qingYu(.body, weight: .medium))
                            .foregroundStyle(QingYuTheme.inkSecondary)
                            .frame(width: 29, height: 30)
                            .contentShape(Rectangle())
                    }
                    .menuStyle(.borderlessButton)
                    .menuIndicator(.hidden)
                    .frame(width: 29, height: 30)
                    .accessibilityLabel(uiText("更多选项"))
                    .help(uiText("切回原文"))
                }
            }
            CapsuleCloseButton(label: uiText("关闭"), action: onClose)
        }
        .fixedSize()
        .padding(.trailing, 6)
        .padding(.vertical, 4)
        .compactCapsule(border: toast.isPasteRequest ? QingYuTheme.border : QingYuTheme.successBorder)
    }
}

// MARK: - 6. Actionable Error Recovery Card

struct ErrorRecoveryCard: View {
    let info: HUDErrorInfo
    let onRetryAudio: () -> Void
    let onRetryRecording: () -> Void
    let onOpenMicSettings: () -> Void
    let onOpenAccessibilitySettings: () -> Void
    let onRecheckEngine: () -> Void
    let onCopyPreserved: () -> Void
    let onClose: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                PillTag(
                    text: uiText("操作未完成"),
                    foreground: QingYuTheme.danger,
                    background: QingYuTheme.dangerSoft,
                    icon: "exclamationmark.triangle.fill"
                )
                Text(info.title)
                    .font(.qingYu(.body, weight: .semibold))
                    .foregroundStyle(QingYuTheme.ink)
                Spacer()
                EngineLocationBadge(location: info.location, compact: true)
            }
            .overlay { HUDDragArea() }

            Text(info.message)
                .font(.qingYu(.action))
                .foregroundStyle(QingYuTheme.inkSecondary)
                .lineSpacing(3.5)
                .fixedSize(horizontal: false, vertical: true)

            HStack(spacing: 8) {
                Spacer()
                if info.canRecheckEngine {
                    secondaryButton(uiText("检测服务"), action: onRecheckEngine)
                }
                if info.canOpenMicSettings {
                    primaryButton(uiText("打开麦克风设置"), action: onOpenMicSettings)
                }
                if info.canOpenAccessibilitySettings {
                    primaryButton(uiText("打开辅助功能设置"), action: onOpenAccessibilitySettings)
                }
                if info.preservedText != nil {
                    secondaryButton(uiText("再次复制"), action: onCopyPreserved)
                }
                if info.canRetryAudio {
                    primaryButton(uiText("重试识别"), action: onRetryAudio)
                }
                if info.canRetryRecording {
                    primaryButton(uiText("重新录音"), action: onRetryRecording)
                }
                secondaryButton(uiText("关闭"), action: onClose)
            }
        }
        .padding(14)
        .background(QingYuTheme.hudBackground)
        .clipShape(RoundedRectangle(cornerRadius: QingYuTheme.panelRadius, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: QingYuTheme.panelRadius, style: .continuous)
                .strokeBorder(QingYuTheme.dangerBorder, lineWidth: 1)
        )
        .shadow(color: Color.black.opacity(0.18), radius: 18, y: 8)
    }

    private func primaryButton(_ title: String, action: @escaping () -> Void) -> some View {
        Button(title, action: action)
            .font(.qingYu(.action, weight: .semibold))
            .foregroundStyle(QingYuTheme.primaryInk)
            .buttonStyle(HUDTextStyle(fill: QingYuTheme.primaryFill))
    }

    private func secondaryButton(_ title: String, action: @escaping () -> Void) -> some View {
        Button(title, action: action)
            .font(.qingYu(.action, weight: .medium))
            .foregroundStyle(QingYuTheme.ink)
            .buttonStyle(HUDTextStyle(fill: AnyShapeStyle(QingYuTheme.surfaceSubtle), border: QingYuTheme.border))
    }
}
