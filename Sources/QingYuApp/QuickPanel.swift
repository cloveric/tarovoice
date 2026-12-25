import SwiftUI
import AppKit
import QingYuCore

struct FloatingLauncher: View {
    @ObservedObject var viewModel: AppViewModel

    var body: some View {
        let recording = viewModel.recorder.isRecording
        let action = recording ? uiText("结束听写") : uiText("开始听写")
        HStack(spacing: QingYuTheme.isPearl ? 0 : 6) {
            // On the left, where it also is in the bar while somebody speaks. No logo next to it.
            if QingYuTheme.isPearl {
                Button { viewModel.toggleRecording(inSandbox: false) } label: {
                    PearlView(radius: 17, y: 26, voice: viewModel.pearlVoice, ripples: false, loudness: viewModel.pearlLoudness).frame(width: 52, height: 56).padding(.vertical, -6)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(action)
                .overlay { HUDDragArea(onClick: { viewModel.toggleRecording(inSandbox: false) }, clickHint: "\(action) · \(viewModel.settings.hotkeyTitle)") }
            }
            Button { viewModel.setLauncher(.expanded) } label: {
                HStack(spacing: 7) {
                    if !QingYuTheme.isPearl { QingYuLogoMark(size: 34) }
                    Text(uiText("清语")).font(.qingYu(.section, weight: .semibold))
                    Image(systemName: "chevron.up").font(.qingYu(.caption, weight: .semibold))
                        .foregroundStyle(QingYuTheme.inkSecondary)
                }
                .padding(.horizontal, 7)
                .frame(minHeight: 44)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .help(uiText("展开清语面板"))
            .accessibilityLabel(uiText("展开清语面板"))
            .overlay { HUDDragArea(onClick: { viewModel.setLauncher(.expanded) }) }
            if !QingYuTheme.isPearl {
            Button { viewModel.toggleRecording(inSandbox: false) } label: {
                Image(systemName: recording ? "stop.fill" : "mic.fill")
                    .font(.qingYu(.editor, weight: .semibold))
                    .foregroundStyle(recording ? .white : QingYuTheme.primaryInk)
                    .frame(width: 43, height: 43)
                    .background(QingYuTheme.primary(!recording, else: QingYuTheme.recordingFill), in: Circle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(action)
            .help("\(action) · \(viewModel.settings.hotkeyTitle)")
            }
        }
        .padding(6)
        .foregroundStyle(QingYuTheme.ink)
        .modifier(LauncherGround())
        .contextMenu { Button(uiText("关闭桌面浮标")) { viewModel.setLauncher(.closed) } }
    }
}

/// A visible on/off cue even when the nonactivating desktop panel isn't key.
private struct PanelSwitch: ToggleStyle {
    func makeBody(configuration: Configuration) -> some View {
        Button { configuration.isOn.toggle() } label: {
            HStack(spacing: 10) {
                configuration.label
                Spacer(minLength: 8)
                Capsule()
                    .fill(QingYuTheme.primary(configuration.isOn, else: QingYuTheme.isPearl ? QingYuTheme.ink.opacity(0.13) : QingYuTheme.surfaceSubtle))
                    .frame(width: 50, height: 28)
                    .overlay(Capsule().strokeBorder(QingYuTheme.isPearl ? QingYuTheme.ink.opacity(0.08) : QingYuTheme.borderStrong.opacity(0.7)))
                    .overlay(alignment: configuration.isOn ? .trailing : .leading) {
                        Circle()
                            .fill(QingYuTheme.isPearl ? Color.white : configuration.isOn ? QingYuTheme.primaryInk : QingYuTheme.inkSecondary)
                            .shadow(color: .black.opacity(QingYuTheme.isPearl ? 0.25 : 0), radius: 1.5, y: 1)
                            .frame(width: 22, height: 22)
                            .padding(3)
                    }
                    .overlay(alignment: .leading) {
                        if configuration.isOn {
                            Image(systemName: "checkmark")
                                .font(.system(size: 12, weight: .bold))
                                .foregroundStyle(QingYuTheme.primaryInk).padding(.leading, 8)
                        }
                    }
                    .accessibilityHidden(true)
            }
            .frame(minHeight: 38)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityValue(configuration.isOn ? uiText("已开启") : uiText("已关闭"))
    }
}

/// One setting of ordinary dictation. The first option turns it off.
private struct PanelChoice<Value: Hashable>: View {
    let title: String
    let symbol: String
    let selection: Value
    let options: [Value]
    let name: (Value) -> String
    let choose: (Value) -> Void

    var body: some View {
        let on = selection != options.first
        HStack(spacing: 10) {
            Label(title, systemImage: symbol)
            Spacer(minLength: 8)
            Menu {
                Picker(title, selection: Binding(get: { selection }, set: choose)) {
                    ForEach(options, id: \.self) { Text(name($0)).tag($0) }
                }
                .pickerStyle(.inline).labelsHidden()
            } label: {
                HStack(spacing: 7) {
                    Text(name(selection)).font(.qingYu(.action, weight: on ? .semibold : .medium)).lineLimit(1)
                    Image(systemName: "chevron.up.chevron.down").font(.system(size: 10, weight: .semibold))
                }
                .foregroundStyle(on ? QingYuTheme.accent : QingYuTheme.inkSecondary)
                .padding(.horizontal, 11)
                .frame(minHeight: 32)
                .background(on ? QingYuTheme.accentSoft : QingYuTheme.surfaceSubtle, in: RoundedRectangle(cornerRadius: 9))
                .overlay(RoundedRectangle(cornerRadius: 9).strokeBorder(QingYuTheme.border))
                .contentShape(Rectangle())
            }
            .menuStyle(.button)
            .buttonStyle(.plain)
            .menuIndicator(.hidden)
            .fixedSize()
            .accessibilityLabel(title)
            .accessibilityValue(name(selection))
        }
        .frame(minHeight: 38)
    }
}

struct QuickPanel: View {
    @ObservedObject var viewModel: AppViewModel
    var floating = false
    @Environment(\.openWindow) private var openWindow
    private var busy: Bool { if case .transcribing = viewModel.hudMode { return true }; return false }
    private var polishing: Bool { if case .transcribing(_, _, true) = viewModel.hudMode { return true }; return false }
    private var recording: Bool { viewModel.recorder.isRecording }

    var body: some View {
        VStack(alignment: .leading, spacing: floating ? 14 : 11) {
            HStack(spacing: 11) {
                QingYuLogoMark(size: 42)
                    .overlay { if floating { HUDDragArea() } }
                VStack(alignment: .leading, spacing: 2) {
                    Text(uiText("清语输入法")).font(.qingYu(.editor, weight: .semibold))
                        .overlay { if floating { HUDDragArea() } }
                    if busy || recording {
                        Text(viewModel.engineStatusLine)
                            .font(.qingYu(.note))
                            .foregroundStyle(QingYuTheme.inkSecondary)
                            .lineLimit(1)
                    } else {
                        engineMenu
                    }
                }
                Spacer(minLength: 0)
                if floating {
                    headerButton("chevron.down", uiText("收起为浮标")) { viewModel.setLauncher(.compact) }
                    headerButton("xmark", uiText("关闭浮标")) { viewModel.setLauncher(.closed) }
                } else {
                    EngineLocationBadge(location: viewModel.currentEngineLocation, compact: true)
                }
            }

            if QingYuTheme.isPearl {
                PearlStage(viewModel: viewModel, compact: true)
                    .padding(.horizontal, -19).padding(.top, -6)
            } else {
            Button {
                if busy { viewModel.cancelTranscription() }
                else { viewModel.toggleRecording(inSandbox: false) }
            } label: {
                HStack(spacing: 10) {
                    Image(systemName: busy ? "xmark.circle" : (recording ? "stop.circle.fill" : "mic.fill"))
                        .font(.qingYu(.heading, weight: .medium))
                    Text(polishing ? uiText("取消润色") : (busy ? uiText("取消识别") : (recording ? uiText("结束听写") : uiText("开始听写"))))
                        .font(.qingYu(.section, weight: .semibold))
                    Spacer(minLength: 4)
                    if !busy {
                        Text(viewModel.settings.hotkeyTitle)
                            .font(.qingYu(.note, weight: .medium, design: .rounded))
                            .padding(.horizontal, 9).padding(.vertical, 5)
                            .background(.primary.opacity(0.12), in: RoundedRectangle(cornerRadius: 7))
                    }
                }
                .padding(.horizontal, 16)
                .frame(minHeight: 56)
                .foregroundStyle(recording ? .white : QingYuTheme.primaryInk)
                .background(QingYuTheme.primary(!recording, else: QingYuTheme.recordingFill),
                            in: RoundedRectangle(cornerRadius: 14, style: .continuous))
            }
            .buttonStyle(.plain)
            }

            if viewModel.hotkeyRegistrationFailed {
                Label(uiText("快捷键不可用，请在「快捷键与翻译」中更换"), systemImage: "exclamationmark.triangle")
                    .font(.qingYu(.note)).foregroundStyle(QingYuTheme.warning)
            }

            VStack(spacing: 8) {
                Toggle(isOn: Binding(
                    get: { viewModel.settings.commitStyle == .directWithUndo },
                    set: { viewModel.settings.commitStyle = $0 ? .directWithUndo : .candidateBar; viewModel.persistSettings() }
                )) {
                    Label(uiText("直接上屏"), systemImage: "text.cursor")
                }
                .toggleStyle(PanelSwitch())

                if !floating {
                    Toggle(isOn: Binding(
                        get: { viewModel.launcher != .closed },
                        set: { viewModel.setLauncher($0 ? .compact : .closed) }
                    )) { Label(uiText("桌面浮标"), systemImage: "macwindow") }
                    .toggleStyle(PanelSwitch())
                }

                Toggle(isOn: Binding(
                    get: { viewModel.settings.aiPolishEnabled },
                    set: { viewModel.toggleAIPolish($0) }
                )) { Label(uiText("AI 润色"), systemImage: "sparkles") }
                .toggleStyle(PanelSwitch())

                PanelChoice(title: uiText("翻译"), symbol: "character.bubble", selection: viewModel.settings.dictationTranslation,
                            options: [nil] + TranslationLanguage.allCases, name: { $0?.title ?? uiText("不翻译") },
                            choose: viewModel.chooseEverydayTranslation)
                PanelChoice(title: uiText("风格"), symbol: "wand.and.stars", selection: viewModel.settings.everydayTone,
                            options: RewriteToneStyle.allCases, name: { $0 == .none ? uiText("不选风格") : $0.title },
                            choose: viewModel.chooseEverydayTone)
            }
            .font(.qingYu(.body, weight: .medium))
            Divider()
            if !viewModel.history.isEmpty && !floating {
                RecentDictations(items: viewModel.history.prefix(3), copy: viewModel.copyText,
                                  showAll: { showMainWindow(.history) })
            }
            HStack {
                Button { showMainWindow() } label: {
                    Label(uiText("打开主窗口"), systemImage: "rectangle.split.2x1")
                        .frame(minHeight: 32).contentShape(Rectangle())
                }
                Spacer()
                if floating {
                    EngineLocationBadge(location: viewModel.currentEngineLocation, compact: true)
                } else {
                    Button { NSApp.terminate(nil) } label: {
                        Label(uiText("退出"), systemImage: "power")
                            .frame(minHeight: 32).contentShape(Rectangle())
                    }
                    .foregroundStyle(QingYuTheme.inkSecondary)
                }
            }
            .font(.qingYu(.action, weight: .medium)).buttonStyle(.plain)
        }
        .padding(19)
        .frame(width: 374)
        .foregroundStyle(QingYuTheme.ink)
        .background(RoundedRectangle(cornerRadius: 20, style: .continuous)
            .fill(QingYuTheme.hudBackground)
            .shadow(color: .black.opacity(floating ? 0.14 : 0), radius: 12, y: 4))
        .overlay(RoundedRectangle(cornerRadius: 20, style: .continuous).strokeBorder(QingYuTheme.border))
    }

    private func showMainWindow(_ section: NavSection? = nil) {
        if let section { viewModel.selectedSection = section }
        if floating { viewModel.setLauncher(.compact) }
        if floating, let reopen = viewModel.reopenMainWindow { reopen() }
        else { openWindow(id: "main") }
        NSApp.activate(ignoringOtherApps: true)
    }

    private var engineMenu: some View {
        Menu {
            Picker(uiText("识别引擎"), selection: Binding(
                get: { viewModel.settings.asrMode },
                set: { mode in
                    viewModel.selectQuickEngine(mode) { showMainWindow(.engines) }
                }
            )) {
                ForEach(ASREngineMode.allCases) { mode in
                    Label(mode == .localQwenHTTP ? viewModel.localASRLabel ?? mode.shortTitle : mode.shortTitle, systemImage: mode.symbolName).tag(mode)
                }
            }
            .pickerStyle(.inline)
            Button { showMainWindow(.engines) } label: {
                Label(uiText("识别与润色设置…"), systemImage: "gearshape")
            }
        } label: {
            HStack(spacing: 5) {
                Text(viewModel.currentASRTitle)
                    .font(.qingYu(.action, weight: .semibold))
                Image(systemName: "chevron.down")
                    .font(.system(size: 11, weight: .bold))
                Text(viewModel.engineHealth.title)
                    .font(.qingYu(.caption))
                    .foregroundStyle(QingYuTheme.inkSecondary)
                    .lineLimit(2)
                    .minimumScaleFactor(0.85)
                    .layoutPriority(-1)
            }
            .lineLimit(1)
            .foregroundStyle(QingYuTheme.accent)
            .frame(minHeight: 25)
            .contentShape(Rectangle())
        }
        .menuStyle(.button)
        .buttonStyle(.plain)
        .menuIndicator(.hidden)
        .help(uiText("切换识别引擎 · \(viewModel.engineStatusLine)"))
        .accessibilityLabel(uiText("切换识别引擎"))
        .accessibilityValue(viewModel.engineStatusLine)
    }

    private func headerButton(_ symbol: String, _ label: String, _ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: symbol).font(.qingYu(.action, weight: .medium))
                .frame(width: 34, height: 34)
                .background(QingYuTheme.surfaceSubtle, in: Circle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
        .help(label)
    }
}

struct RecentDictations: View {
    let items: ArraySlice<HistoryRecord>
    let copy: (String) -> Bool
    let showAll: () -> Void
    @State private var hovered: UUID?
    @State private var copied: UUID?
    @State private var feedbackID = UUID()

    var body: some View {
        VStack(spacing: 8) {
            HStack {
                Label(uiText("最近听写"), systemImage: "clock.arrow.circlepath")
                    .font(.qingYu(.body, weight: .semibold))
                Spacer()
                Button(action: showAll) {
                    HStack(spacing: 4) {
                        Text(uiText("查看全部"))
                        Image(systemName: "chevron.right").imageScale(.small)
                    }
                    .font(.qingYu(.note, weight: .medium))
                    .foregroundStyle(QingYuTheme.accent)
                    .frame(minHeight: 24)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
            }
            VStack(spacing: 0) {
                ForEach(items) { item in
                    if item.id != items.first?.id { Divider().padding(.horizontal, 11) }
                    row(item)
                }
            }
            .background(QingYuTheme.surfaceSubtle, in: RoundedRectangle(cornerRadius: 12))
            .clipShape(RoundedRectangle(cornerRadius: 12))
        }
        .task(id: feedbackID) {
            guard copied != nil else { return }
            do { try await Task.sleep(for: .milliseconds(1500)) } catch { return }
            copied = nil
        }
        .onDisappear { copied = nil; hovered = nil }
    }

    private func row(_ item: HistoryRecord) -> some View {
        let done = copied == item.id
        return Button {
            copied = copy(item.displayText) ? item.id : nil
            feedbackID = UUID()
        } label: {
            HStack(spacing: 9) {
                Text(item.displayText)
                    .font(.qingYu(.action))
                    .lineLimit(1)
                    .frame(maxWidth: .infinity, alignment: .leading)
                Image(systemName: done ? "checkmark.circle.fill" : "doc.on.doc")
                    .font(.qingYu(.action, weight: .medium))
                    .foregroundStyle(done ? QingYuTheme.success : QingYuTheme.inkSecondary)
                    .frame(width: 19)
            }
            .padding(.horizontal, 11)
            .padding(.vertical, 9)
            .frame(minHeight: 42)
            .background(done ? QingYuTheme.successSoft : (hovered == item.id ? QingYuTheme.accentSoft : Color.clear))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { inside in
            if inside { hovered = item.id } else if hovered == item.id { hovered = nil }
        }
        .help(done ? uiText("已复制") : uiText("点击复制全文"))
        .accessibilityLabel(Text(item.displayText))
        .accessibilityHint(done ? uiText("已复制") : uiText("复制全文"))
    }
}

private struct LauncherGround: ViewModifier {
    func body(content: Content) -> some View {
        if QingYuTheme.isPearl {
            content.background(PorcelainGround(shape: Capsule())).shadow(color: .black.opacity(0.08), radius: 10, y: 5)
        } else {
            content.background(Capsule().fill(QingYuTheme.hudBackground).shadow(color: .black.opacity(0.15), radius: 10, y: 4))
                .overlay(Capsule().strokeBorder(QingYuTheme.border))
        }
    }
}
