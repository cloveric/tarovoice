import SwiftUI
import QingYuCore

struct ShortcutsView: View {
    @ObservedObject var viewModel: AppViewModel

    var body: some View {
        VStack(spacing: 0) {
            PageTitleBar(uiText("快捷键与翻译")) { EmptyView() }
            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    PageSubtitle(uiText("在任何输入框里按键说话。用翻译键说话，说完直接得到译文。"))
                    dictationCard
                    SectionCard { ActionShortcutList(viewModel: viewModel) }
                    insertionCard
                }
                .pageMargins()
            }
        }
    }

    private var dictationCard: some View {
        SectionCard {
            VStack(alignment: .leading, spacing: 12) {
                Text(uiText("听写"))
                    .font(.qingYu(.section, weight: .semibold))
                LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 10), count: 2), spacing: 10) {
                    ForEach(HotkeyPreset.allCases) { preset in
                        let active = viewModel.settings.activeHotkey == nil && viewModel.settings.hotkeyPreset == preset
                        Button {
                            viewModel.selectHotkeyPreset(preset)
                        } label: {
                            VStack(alignment: .leading, spacing: 6) {
                                HStack {
                                    Text(preset.keyNames)
                                        .font(.qingYu(.body, weight: .semibold, design: .rounded))
                                        .foregroundStyle(QingYuTheme.ink)
                                    Spacer()
                                    Image(systemName: active ? "checkmark.circle.fill" : "circle")
                                        .foregroundStyle(active ? QingYuTheme.accent : QingYuTheme.inkTertiary)
                                }
                                Text(preset.note)
                                    .font(.qingYu(.note))
                                    .foregroundStyle(QingYuTheme.inkSecondary)
                            }
                            .padding(12)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .background(RoundedRectangle(cornerRadius: 10).fill(active ? QingYuTheme.accentSoft.opacity(0.55) : QingYuTheme.surfaceSubtle.opacity(0.6)))
                            .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(active ? QingYuTheme.accentBorder : QingYuTheme.border, lineWidth: 1))
                        }
                        .buttonStyle(.plain)
                        .accessibilityAddTraits(active ? .isSelected : [])
                    }
                }
                CustomShortcutRow(viewModel: viewModel)
                if viewModel.hotkeyRegistrationFailed {
                    Label(uiText("快捷键注册失败，请检查按键冲突或切换组合后重试"), systemImage: "exclamationmark.triangle")
                        .foregroundStyle(QingYuTheme.warning)
                }
            }
        }
    }

    private var insertionCard: some View {
        SectionCard {
            VStack(alignment: .leading, spacing: 12) {
                Text(uiText("上屏与取消"))
                    .font(.qingYu(.section, weight: .semibold))
                CancelShortcutRow(viewModel: viewModel)
                Divider()
                Toggle(uiText("说完直接把文字插入当前输入框（关闭则先弹出浮窗确认）"), isOn: Binding(
                    get: { viewModel.settings.commitStyle == .directWithUndo },
                    set: { viewModel.settings.commitStyle = $0 ? .directWithUndo : .candidateBar; viewModel.persistSettings() }
                ))
                .font(.qingYu(.action, weight: .medium))

                Toggle(uiText("自动上屏粘贴后恢复原剪贴板内容"), isOn: Binding(
                    get: { viewModel.settings.restoreClipboard },
                    set: { viewModel.settings.restoreClipboard = $0; viewModel.persistSettings() }
                ))
                .font(.qingYu(.action))

                Toggle(uiText("手动上屏前也检测前台应用变化（自动上屏始终检测）"), isOn: Binding(
                    get: { viewModel.settings.guardFocusChange },
                    set: { viewModel.settings.guardFocusChange = $0; viewModel.persistSettings() }
                ))
                .font(.qingYu(.action))

                Toggle(uiText("显示录音和识别浮窗（需确认或处理错误时仍会显示）"), isOn: Binding(
                    get: { viewModel.settings.showFloatingHUD },
                    set: { viewModel.settings.showFloatingHUD = $0; viewModel.persistSettings() }
                ))
                .font(.qingYu(.action))

                Toggle(uiText("上屏后显示「已请求粘贴」提示，可以在提示里撤销或复制"), isOn: Binding(
                    get: { viewModel.settings.showPasteNotice },
                    set: { viewModel.settings.showPasteNotice = $0; viewModel.persistSettings() }
                ))
                .font(.qingYu(.action))
                .disabled(!viewModel.settings.showFloatingHUD)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}

/// Share one compact editor between onboarding and the full settings page.
struct CustomShortcutRow: View {
    @ObservedObject var viewModel: AppViewModel

    var body: some View {
        let recording = viewModel.capturingHotkey && viewModel.shortcutRole == .dictation
        let binding = recording ? viewModel.hotkeyDraft : viewModel.settings.customHotkey
        let active = !recording && viewModel.settings.activeHotkey != nil
        VStack(alignment: .leading, spacing: 5) {
            HStack(spacing: 10) {
                if let binding {
                    Button {
                        if !recording { viewModel.chooseCustomHotkey(binding) }
                    } label: {
                        Label(binding.title, systemImage: active ? "checkmark.circle.fill" : "keyboard")
                            .font(.qingYu(.body, weight: .semibold))
                            .foregroundStyle(active ? QingYuTheme.accent : QingYuTheme.ink)
                    }.buttonStyle(.plain)
                    Spacer(minLength: 0)
                    Picker(uiText("触发方式"), selection: Binding(
                        get: { binding.hold }, set: { viewModel.changeShortcutHold($0) }
                    )) {
                        Text(uiText("按住说话")).tag(true)
                        Text(uiText("按键切换")).tag(false)
                    }
                    .labelsHidden().pickerStyle(.segmented).fixedSize()
                    .help(binding.hold ? uiText("按住说话，松开结束") : uiText("按一下开始，再按一下结束"))
                } else {
                    Label(recording ? uiText("按下快捷键，Esc 取消") : uiText("自定义快捷键"), systemImage: "keyboard")
                        .font(.qingYu(.action, weight: .medium))
                        .foregroundStyle(recording ? QingYuTheme.accent : QingYuTheme.inkSecondary)
                    Spacer(minLength: 0)
                }
                if recording {
                    Button(uiText("取消")) { viewModel.cancelHotkeyCapture() }
                    if let binding {
                        Button(uiText("保存")) { viewModel.chooseCustomHotkey(binding) }
                            .buttonStyle(.borderedProminent).tint(QingYuTheme.accent)
                    }
                } else {
                    Button(uiText("录制快捷键")) { viewModel.beginHotkeyCapture() }
                }
            }
            .controlSize(.large)
            .frame(minHeight: 36)
            .disabled(viewModel.capturingHotkey && !recording)
            if let message = viewModel.shortcutError, viewModel.shortcutRole == .dictation {
                Text(message).font(.qingYu(.note)).foregroundStyle(QingYuTheme.warning)
            } else if recording, let binding, binding.modifiers == 0, !binding.isModifier, !(112...131).contains(binding.key) {
                Text(uiText("单独用这个键会影响正常打字，建议加修饰键。"))
                    .font(.qingYu(.note)).foregroundStyle(QingYuTheme.warning)
            }
        }
        .onDisappear { viewModel.cancelHotkeyCapture() }
    }
}

/// Extra dictation keys. Each one gives its text one treatment: a translation, a style, or a translation in a style.
/// One of each is always listed. More can be added below them.
struct ActionShortcutList: View {
    @ObservedObject var viewModel: AppViewModel

    var body: some View {
        let settings = viewModel.settings
        let added = settings.addedShortcuts.map(\.action)
        let adding = viewModel.capturingAction.flatMap { action in settings.dictationShortcuts.contains { $0.action == action } ? nil : action }
        VStack(alignment: .leading, spacing: 9) {
            Text(uiText("翻译与风格")).font(.qingYu(.section, weight: .semibold))
            if settings.dictationShortcuts.contains(where: { $0.hotkey != nil }), !viewModel.capturingHotkey, !viewModel.isRewriteConfiguredCached() {
                HStack(spacing: 8) {
                    Text(uiText("AI 润色服务还没有配置好，这些快捷键暂时用不了。")).foregroundStyle(QingYuTheme.warning)
                    Button(uiText("去设置")) { viewModel.openRewriteSettings() }.buttonStyle(.link)
                }
                .font(.qingYu(.note))
            } else {
                Text(uiText("用这些键说话，说完直接得到译文或对应的风格，也可以两样一起。原来的快捷键不受影响。由「识别与润色」里的 AI 润色服务生成。"))
                    .font(.qingYu(.note)).foregroundStyle(QingYuTheme.inkSecondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            ForEach(settings.mainShortcuts.map(\.action), id: \.self) { ActionShortcutRow(viewModel: viewModel, action: $0, main: true) }
            HStack(spacing: 10) {
                Text(uiText("更多快捷键")).font(.qingYu(.action, weight: .semibold))
                Spacer(minLength: 0)
                Menu {
                    if let both = settings.nextStyledTranslation {
                        Button { viewModel.beginHotkeyCapture(for: .action(both)) } label: { Label(both.kind, systemImage: both.symbolName) }
                    }
                    Section(uiText("翻译")) { ForEach(TranslationLanguage.allCases) { item(.translate($0)) } }
                    Section(uiText("风格")) { ForEach(DictationAction.tones) { item(.style($0)) } }
                } label: {
                    Label(uiText("添加翻译或风格"), systemImage: "plus")
                }
                .menuStyle(.button).fixedSize().controlSize(.large)
                .disabled(viewModel.capturingHotkey || settings.dictationShortcuts.count == DictationAction.all.count)
            }
            .padding(.top, 5)
            ForEach(added + (adding.map { [$0] } ?? []), id: \.self) { ActionShortcutRow(viewModel: viewModel, action: $0, main: false) }
        }
        .onAppear { viewModel.refreshActiveRewriteSecret() }
    }

    @ViewBuilder private func item(_ action: DictationAction) -> some View {
        if !viewModel.settings.dictationShortcuts.contains(where: { $0.action == action }) {
            Button { viewModel.beginHotkeyCapture(for: .action(action)) } label: { Label(action.choice, systemImage: action.symbolName) }
        }
    }
}

/// The translation key on the first page, so that people find it without looking for it.
struct HomeTranslationRow: View {
    @ObservedObject var viewModel: AppViewModel

    var body: some View {
        let translations = viewModel.settings.mainShortcuts.filter { $0.action.language != nil }
        // The one in use, when only the key that does both has been recorded.
        if let action = (translations.first { $0.hotkey != nil } ?? translations.first)?.action {
            VStack(alignment: .leading, spacing: 5) {
                HStack(alignment: .top, spacing: 10) {
                    ActionShortcutRow(viewModel: viewModel, action: action, main: true, home: true)
                    Button { viewModel.selectedSection = .shortcuts } label: {
                        HStack(spacing: 4) {
                            Text(uiText("更多")).font(.qingYu(.action, weight: .medium))
                            Image(systemName: "chevron.right").font(.qingYu(.caption, weight: .semibold))
                        }
                        .foregroundStyle(QingYuTheme.inkSecondary)
                        .frame(minHeight: 36).contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .help(uiText("快捷键与翻译"))
                }
                if viewModel.settings.hotkey(for: action) != nil, !viewModel.capturingHotkey, !viewModel.isRewriteConfiguredCached() {
                    HStack(spacing: 8) {
                        Text(uiText("AI 润色服务还没有配置好，翻译暂时用不了。")).foregroundStyle(QingYuTheme.warning)
                        Button(uiText("去设置")) { viewModel.openRewriteSettings() }.buttonStyle(.link)
                    }
                    .font(.qingYu(.note))
                }
            }
            .onAppear { viewModel.refreshActiveRewriteSecret() }
        }
    }
}

private struct ActionShortcutRow: View {
    @ObservedObject var viewModel: AppViewModel
    let action: DictationAction
    let main: Bool
    var home = false

    var body: some View {
        let recording = viewModel.capturingAction == action
        let saved = viewModel.settings.hotkey(for: action)
        let binding = recording ? viewModel.hotkeyDraft : saved
        VStack(alignment: .leading, spacing: 5) {
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 10) {
                    what(recording: recording)
                    keyName(binding, recording: recording)
                    Spacer(minLength: 0)
                    controls(binding, saved: saved, recording: recording)
                }
                if home, binding == nil, !recording { // Without the hint.
                    HStack(spacing: 10) {
                        what(recording: false)
                        Spacer(minLength: 0)
                        controls(nil, saved: nil, recording: false)
                    }
                }
                VStack(alignment: .leading, spacing: 6) {
                    HStack(spacing: 10) {
                        what(recording: recording)
                        keyName(binding, recording: recording)
                    }
                    HStack(spacing: 10) {
                        Spacer(minLength: 0)
                        controls(binding, saved: saved, recording: recording)
                    }
                }
            }
            .controlSize(.large).frame(minHeight: 36)
            if let problem {
                Text(problem).font(.qingYu(.note)).foregroundStyle(QingYuTheme.warning)
            } else if recording, let binding, binding.modifiers == 0, !binding.isModifier, !(112...131).contains(binding.key) {
                Text(uiText("单独用这个键会影响正常打字，建议加修饰键。"))
                    .font(.qingYu(.note)).foregroundStyle(QingYuTheme.warning)
            }
        }
        .disabled(viewModel.capturingHotkey && !recording)
    }

    @ViewBuilder private func what(recording: Bool) -> some View {
        Label { Text(home ? uiText("翻译成") : action.kind) } icon: {
            Image(systemName: action.symbolName).frame(width: 18)
        }
        .font(.qingYu(.action, weight: .medium))
        .fixedSize().frame(minWidth: home ? nil : 112, alignment: .leading)
        Group {
            if action.language == nil || action.tone == nil {
                picker(\.choice, width: 172) { $0.isSameKind(as: action) }
            } else {
                picker({ $0.language?.title ?? "" }, width: 112) { $0.language != nil && $0.tone == action.tone }
                picker({ $0.tone?.title ?? "" }, width: Self.toneWidth) { $0.language == action.language && $0.tone != nil }
            }
        }
        .disabled(recording && viewModel.settings.dictationShortcuts.contains { $0.action == action })
    }

    /// Room for the longest name in the current language, the same in every row.
    private static var toneWidth: CGFloat {
        let font = NSFont.systemFont(ofSize: NSFont.systemFontSize)
        let names = DictationAction.tones.map { ($0.title as NSString).size(withAttributes: [.font: font]).width }
        return max(142, (names.max() ?? 0).rounded(.up) + 46)
    }

    /// Leaves out what other rows already do.
    private func picker(_ name: @escaping (DictationAction) -> String, width: CGFloat,
                        _ offered: (DictationAction) -> Bool) -> some View {
        let choices = DictationAction.all.filter { other in
            other == action || offered(other) && !viewModel.settings.dictationShortcuts.contains { $0.action == other }
        }
        return Group {
            if QingYuTheme.isPearl {
                PearlMenu(label: action.title, items: choices, selection: action, width: width, title: name) { viewModel.changeShortcut(action, to: $0) }
            } else {
                Picker(action.title, selection: Binding(get: { action }, set: { viewModel.changeShortcut(action, to: $0) })) {
                    ForEach(choices, id: \.self) { Text(name($0)).tag($0) }
                }
                .labelsHidden().frame(width: width)
            }
        }
    }

    @ViewBuilder private func keyName(_ binding: CustomHotkey?, recording: Bool) -> some View {
        Group {
            if let binding {
                Text(binding.title).font(.qingYu(.body, weight: .semibold)).foregroundStyle(QingYuTheme.accent)
            } else {
                Text(recording ? uiText("按下快捷键，Esc 取消") : home ? uiText("录一个键，用它说话，说完直接得到译文") : uiText("未设置"))
                    .font(.qingYu(.action)).foregroundStyle(recording ? QingYuTheme.accent : QingYuTheme.inkTertiary)
            }
        }
        .lineLimit(1).fixedSize()
    }

    @ViewBuilder private func controls(_ binding: CustomHotkey?, saved: CustomHotkey?, recording: Bool) -> some View {
        if let binding {
            Picker(uiText("触发方式"), selection: Binding(
                get: { binding.hold }, set: { viewModel.changeShortcutHold($0, for: action) }
            )) {
                Text(uiText("按住说话")).tag(true)
                Text(uiText("按键切换")).tag(false)
            }
            .labelsHidden().pickerStyle(.segmented).fixedSize()
            .help(binding.hold ? uiText("按住说话，松开结束") : uiText("按一下开始，再按一下结束"))
        }
        if recording {
            Button(uiText("取消")) { viewModel.cancelHotkeyCapture() }
            if let binding, viewModel.shortcutError == nil {
                Button(uiText("保存")) { viewModel.chooseShortcut(binding, for: action) }
                    .buttonStyle(.borderedProminent).tint(QingYuTheme.accent)
            }
        } else {
            Button(saved == nil ? uiText("录制快捷键") : uiText("更改按键")) { viewModel.beginHotkeyCapture(for: .action(action)) }
                .fixedSize()
            if !main || saved != nil {
                let label = main ? uiText("清除") : uiText("删除")
                Button { viewModel.removeShortcut(for: action) } label: { Image(systemName: main ? "xmark" : "trash") }
                    .help(label).accessibilityLabel(label)
            }
        }
    }

    private var problem: String? {
        if viewModel.shortcutRole == .action(action), let message = viewModel.shortcutError { return message }
        guard viewModel.capturingAction != action, let saved = viewModel.settings.hotkey(for: action) else { return nil }
        if let conflict = viewModel.settings.shortcutProblem(saved, for: action) { return conflict }
        return viewModel.failedShortcuts.contains(action) ? uiText("快捷键注册失败，请检查按键冲突或切换组合后重试") : nil
    }
}

private struct CancelShortcutRow: View {
    @ObservedObject var viewModel: AppViewModel

    var body: some View {
        let recording = viewModel.capturingCancelKey
        let current = viewModel.settings.activeCancelHotkey
        let draft = recording ? viewModel.hotkeyDraft : current
        VStack(alignment: .leading, spacing: 5) {
            HStack(spacing: 10) {
                Label(uiText("取消听写"), systemImage: "xmark.circle")
                    .font(.qingYu(.action, weight: .medium))
                if let draft {
                    Text(draft.title).font(.qingYu(.body, weight: .semibold)).foregroundStyle(QingYuTheme.accent)
                }
                Spacer(minLength: 0)
                if recording {
                    Button(uiText("取消")) { viewModel.cancelHotkeyCapture() }
                    if let draft, viewModel.shortcutError == nil {
                        Button(uiText("保存")) { viewModel.chooseCancelHotkey(draft) }
                            .buttonStyle(.borderedProminent).tint(QingYuTheme.accent)
                    }
                } else {
                    if viewModel.settings.cancelHotkey != nil {
                        Button(uiText("恢复 Esc")) { viewModel.chooseCancelHotkey(nil) }
                    }
                    Button(uiText("更改按键")) { viewModel.beginHotkeyCapture(for: .cancel) }
                }
            }
            .disabled(viewModel.capturingHotkey && !recording)
            .controlSize(.large).frame(minHeight: 36)
            if recording, let message = viewModel.shortcutError {
                Text(message).font(.qingYu(.note)).foregroundStyle(QingYuTheme.warning)
            } else {
                Text(uiText(recording ? "按下快捷键，Esc 取消" : "仅在录音、识别或上屏前润色时生效。"))
                    .font(.qingYu(.note)).foregroundStyle(QingYuTheme.inkSecondary)
            }
        }
    }
}
