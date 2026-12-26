import SwiftUI
import QingYuCore

struct ShortcutsView: View {
    @ObservedObject var viewModel: AppViewModel

    var body: some View {
        VStack(spacing: 0) {
            PageTitleBar(uiText("快捷键与翻译"))
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    PartTitle(uiText("听写"))
                    SectionCard(padding: 0) {
                        VStack(spacing: 0) {
                            DictationKeyRow(viewModel: viewModel)
                            SettingRowDivider()
                            CancelShortcutRow(viewModel: viewModel)
                        }
                    }

                    PartTitle(uiText("翻译与风格"), note: uiText("用这些键说话，说完就是译文或那种风格")).padding(.top, 6)
                    SectionCard(padding: 0) { ActionShortcutList(viewModel: viewModel) }

                    PartTitle(uiText("上屏")).padding(.top, 6)
                    insertionCard
                }
                .pageMargins(top: 12)
            }
        }
    }

    private var insertionCard: some View {
        SectionCard(padding: 0) {
            VStack(spacing: 0) {
                SwitchRow(uiText("显示录音和识别浮窗"), icon: "macwindow", note: uiText("要确认或出错时总会显示"), isOn: setting(\.showFloatingHUD))
                SettingRowDivider()
                SwitchRow(uiText("上屏后提示一下"), icon: "text.bubble", note: uiText("可以在提示里撤销或复制"), isOn: setting(\.showPasteNotice))
                    .disabled(!viewModel.settings.showFloatingHUD)
                    .opacity(viewModel.settings.showFloatingHUD ? 1 : 0.5)
                SettingRowDivider()
                SwitchRow(uiText("粘贴后恢复剪贴板"), icon: "doc.on.clipboard", isOn: setting(\.restoreClipboard))
                SettingRowDivider()
                SwitchRow(uiText("换了应用先问我"), icon: "arrow.left.arrow.right", note: uiText("手动上屏时。自动上屏总会检查"), isOn: setting(\.guardFocusChange))
            }
        }
    }

    private func setting(_ key: WritableKeyPath<AppSettings, Bool>) -> Binding<Bool> {
        Binding(
            get: { viewModel.settings[keyPath: key] },
            set: { viewModel.settings[keyPath: key] = $0; viewModel.persistSettings() }
        )
    }
}

/// A key, and behind it everything that can be done with it.
private struct KeyMenu<Items: View>: View {
    let title: String
    let label: String
    let lit: Bool
    let items: Items

    init(_ title: String, label: String, lit: Bool = false, @ViewBuilder items: () -> Items) {
        (self.title, self.label, self.lit) = (title, label, lit)
        self.items = items()
    }

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 9, style: .continuous)
        Menu { items } label: {
            HStack(spacing: 8) {
                Text(title).font(.qingYu(.action, weight: .semibold, design: .rounded)).lineLimit(1)
                Image(systemName: "chevron.down").font(.system(size: 10, weight: .semibold))
                    .foregroundStyle(lit ? QingYuTheme.primaryInk.opacity(0.6) : QingYuTheme.inkTertiary)
            }
            .foregroundStyle(lit ? QingYuTheme.primaryInk : QingYuTheme.accent)
            .padding(.horizontal, 12).frame(minHeight: 32)
            .background { if lit { shape.fill(QingYuTheme.primaryFill) } else { PorcelainGround(shape: shape) } }
            .contentShape(Rectangle())
        }
        .menuStyle(.button).buttonStyle(.plain).menuIndicator(.hidden)
        .fixedSize()
        .accessibilityLabel(label)
        .accessibilityValue(title)
    }
}

/// How a key works: held down while speaking, or pressed at the start and at the end.
private struct HoldPicker: View {
    let hold: Bool
    let choose: (Bool) -> Void

    var body: some View {
        Picker(uiText("触发方式"), selection: Binding(get: { hold }, set: { value in
            // A picker can notify during a SwiftUI update.
            DispatchQueue.main.async { choose(value) }
        })) {
            Text(uiText("按住说话")).tag(true)
            Text(uiText("按键切换")).tag(false)
        }
    }
}

struct DictationKeyRow: View {
    @ObservedObject var viewModel: AppViewModel

    var body: some View {
        let settings = viewModel.settings
        let recording = viewModel.capturingHotkey && viewModel.shortcutRole == .dictation
        VStack(alignment: .leading, spacing: 0) {
            if recording {
                CustomShortcutRow(viewModel: viewModel).padding(.horizontal, 16).padding(.vertical, 6)
            } else {
                LineRow(uiText("说话键"), icon: "mic", note: settings.hotkeyHint) {
                    DictationKeyMenu(viewModel: viewModel)
                }
                .disabled(viewModel.capturingHotkey)
                if let message = viewModel.dictationKeyWarning { ShortcutWarning(message) }
            }
        }
        .onDisappear { viewModel.cancelHotkeyCapture() }
    }
}

private struct DictationKeyMenu: View {
    @ObservedObject var viewModel: AppViewModel
    var lit = false

    var body: some View {
        let settings = viewModel.settings
        KeyMenu(settings.hotkeyTitle, label: uiText("说话键"), lit: lit) {
            ForEach(HotkeyPreset.allCases) { preset in
                choice(preset.keyNames, chosen: settings.activeHotkey == nil && settings.hotkeyPreset == preset) { viewModel.selectHotkeyPreset(preset) }
            }
            Divider()
            if let custom = settings.customHotkey {
                choice(custom.title, chosen: settings.activeHotkey != nil) { viewModel.chooseCustomHotkey(custom) }
            }
            Button(uiText("录制快捷键…")) { viewModel.beginHotkeyCapture() }
            if let custom = settings.activeHotkey {
                Divider()
                HoldPicker(hold: custom.hold) { viewModel.changeShortcutHold($0) }.pickerStyle(.inline).labelsHidden()
            }
        }
    }

    private func choice(_ title: String, chosen: Bool, _ run: @escaping () -> Void) -> some View {
        Button(action: run) { if chosen { Label(title, systemImage: "checkmark") } else { Text(title) } }
    }
}

private extension AppViewModel {
    var isRecordingDictationKey: Bool { capturingHotkey && shortcutRole == .dictation }

    var dictationKeyWarning: String? {
        if shortcutRole == .dictation, let shortcutError { return shortcutError }
        if isRecordingDictationKey { return draftWarning }
        return hotkeyRegistrationFailed ? uiText("快捷键注册失败，请检查按键冲突或切换组合后重试") : nil
    }

    func keyWarning(for action: DictationAction) -> String? {
        if shortcutRole == .action(action), let shortcutError { return shortcutError }
        if capturingAction == action { return draftWarning }
        guard let saved = settings.hotkey(for: action) else { return nil }
        if let conflict = settings.shortcutProblem(saved, for: action) { return conflict }
        return failedShortcuts.contains(action) ? uiText("快捷键注册失败，请检查按键冲突或切换组合后重试") : nil
    }

    private var draftWarning: String? {
        guard let draft = hotkeyDraft, draft.modifiers == 0, !draft.isModifier, !(112...131).contains(draft.key) else { return nil }
        return uiText("单独用这个键会影响正常打字，建议加修饰键。")
    }
}

private struct ShortcutWarning: View {
    let text: String
    init(_ text: String) { self.text = text }

    var body: some View {
        Text(text).font(.qingYu(.note)).foregroundStyle(QingYuTheme.warning)
            .fixedSize(horizontal: false, vertical: true)
            .padding(.leading, FoldRow.inset).padding(.trailing, 16).padding(.top, -4).padding(.bottom, 11)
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
                    SegmentedPicker([true, false], selection: binding.hold, minWidth: 70,
                                    title: { $0 ? uiText("按住说话") : uiText("按键切换") }) { viewModel.changeShortcutHold($0) }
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
                            .buttonStyle(PearlKeyButton(lit: true))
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
        let main = settings.mainShortcuts.map(\.action)
        let adding = viewModel.capturingAction.flatMap { action in settings.dictationShortcuts.contains { $0.action == action } ? nil : action }
        VStack(alignment: .leading, spacing: 0) {
            if settings.dictationShortcuts.contains(where: { $0.hotkey != nil }), !viewModel.capturingHotkey, !viewModel.isRewriteConfiguredCached() {
                NeedsPolish(viewModel: viewModel).padding(.horizontal, 16).padding(.top, 12).padding(.bottom, 4)
            }
            ForEach(main + settings.addedShortcuts.map(\.action) + (adding.map { [$0] } ?? []), id: \.self) { action in
                if action != main.first { SettingRowDivider() }
                ActionShortcutRow(viewModel: viewModel, action: action, main: main.contains(action)).padding(.horizontal, 16).padding(.vertical, 6)
            }
            SettingRowDivider()
            LineRow(uiText("更多快捷键"), icon: "plus") {
                Menu {
                    if let both = settings.nextStyledTranslation {
                        Button { viewModel.beginHotkeyCapture(for: .action(both)) } label: { Label(both.kind, systemImage: both.symbolName) }
                    }
                    Section(uiText("翻译")) { ForEach(TranslationLanguage.allCases) { item(.translate($0)) } }
                    Section(uiText("风格")) { ForEach(DictationAction.tones) { item(.style($0)) } }
                } label: {
                    Text(uiText("添加翻译或风格"))
                }
                .menuStyle(.button).menuIndicator(.hidden).fixedSize().controlSize(.large)
                .disabled(viewModel.capturingHotkey || settings.dictationShortcuts.count == DictationAction.all.count)
            }
        }
        .onAppear { viewModel.refreshActiveRewriteSecret() }
    }

    @ViewBuilder private func item(_ action: DictationAction) -> some View {
        if !viewModel.settings.dictationShortcuts.contains(where: { $0.action == action }) {
            Button { viewModel.beginHotkeyCapture(for: .action(action)) } label: { Label(action.choice, systemImage: action.symbolName) }
        }
    }
}

/// Translations and styles come from the polish service, so without one these keys do nothing yet.
private struct NeedsPolish: View {
    @ObservedObject var viewModel: AppViewModel

    var body: some View {
        HStack(spacing: 8) {
            Label(uiText("还没有配置 AI 润色，这些键暂时用不了"), systemImage: "exclamationmark.triangle.fill").foregroundStyle(QingYuTheme.warning)
            Button(uiText("去设置")) { viewModel.openRewriteSettings() }.buttonStyle(.plain).fontWeight(.semibold).foregroundStyle(QingYuTheme.accent)
        }
        .font(.qingYu(.note))
    }
}

/// The keys, on the first page: the one to talk with, and what the others do with the words on the way.
struct HomeKeys: View {
    @ObservedObject var viewModel: AppViewModel

    var body: some View {
        let settings = viewModel.settings
        let actions = settings.mainShortcuts.map(\.action)
        VStack(spacing: 0) {
            line(uiText("说话"), icon: "mic", lit: true, recording: viewModel.isRecordingDictationKey, warning: viewModel.dictationKeyWarning,
                 hold: { viewModel.changeShortcutHold($0) }, save: { viewModel.chooseCustomHotkey($0) }) {
                Text(DictationAction(language: settings.dictationTranslation, tone: settings.everydayTone)?.title ?? uiText("说什么写什么，口水词去掉"))
                    .font(.qingYu(.action)).foregroundStyle(QingYuTheme.inkSecondary).fixedSize(horizontal: false, vertical: true)
            } key: {
                DictationKeyMenu(viewModel: viewModel, lit: true).help(settings.hotkeyHint)
            }
            ForEach(actions, id: \.self) { action in
                SettingRowDivider()
                line(action.kind, icon: action.symbolName, recording: viewModel.capturingAction == action, warning: viewModel.keyWarning(for: action),
                     hold: { viewModel.changeShortcutHold($0, for: action) }, save: { viewModel.chooseShortcut($0, for: action) }) {
                    HStack(spacing: 6) { ActionChoices(viewModel: viewModel, action: action) }
                } key: {
                    ActionKey(viewModel: viewModel, action: action, main: true)
                }
            }
            if actions.contains(where: { settings.hotkey(for: $0) != nil }), !viewModel.capturingHotkey, !viewModel.isRewriteConfiguredCached() {
                SettingRowDivider()
                NeedsPolish(viewModel: viewModel).padding(.horizontal, 18).padding(.vertical, 11).frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        .padding(.vertical, 6)
        .porcelain(18)
        .onAppear { viewModel.refreshActiveRewriteSecret() }
        .onDisappear { viewModel.cancelHotkeyCapture() }
    }

    /// The key stands beside both lines, or beside the name where there is no room for that.
    private func line(_ name: String, icon: String, lit: Bool = false, recording: Bool, warning: String?,
                      hold: @escaping (Bool) -> Void, save: @escaping (CustomHotkey) -> Void,
                      @ViewBuilder what: () -> some View, @ViewBuilder key: () -> some View) -> some View {
        let name = Text(name).font(.qingYu(.body, weight: .semibold)).foregroundStyle(QingYuTheme.ink).fixedSize()
        let (what, key) = (what(), key())
        return HStack(spacing: 14) {
            Image(systemName: icon).font(.system(size: 17)).foregroundStyle(lit ? QingYuTheme.accent : QingYuTheme.inkTertiary).frame(width: 26)
            VStack(alignment: .leading, spacing: 5) {
                if recording {
                    HStack(spacing: 10) { name; Spacer(minLength: 0); RecordingButtons(viewModel: viewModel, save: save) }.controlSize(.large)
                    HStack(spacing: 10) { RecordedKey(draft: viewModel.hotkeyDraft, choosesHold: true, hold: hold) }.frame(minHeight: 32)
                } else {
                    ViewThatFits(in: .horizontal) {
                        HStack(spacing: 8) {
                            VStack(alignment: .leading, spacing: 5) { name; what }
                            Spacer(minLength: 0)
                            key
                        }
                        VStack(alignment: .leading, spacing: 5) {
                            HStack(spacing: 8) { name; Spacer(minLength: 0); key }
                            what
                        }
                    }
                }
                if let warning {
                    Text(warning).font(.qingYu(.note)).foregroundStyle(QingYuTheme.warning).fixedSize(horizontal: false, vertical: true)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(.horizontal, 18).padding(.vertical, 11)
        .disabled(viewModel.capturingHotkey && !recording)
    }
}

struct ActionShortcutRow: View {
    @ObservedObject var viewModel: AppViewModel
    let action: DictationAction
    let main: Bool

    var body: some View {
        let recording = viewModel.capturingAction == action
        VStack(alignment: .leading, spacing: 5) {
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 10) {
                    what(recording: recording)
                    Spacer(minLength: 0)
                    controls(recording: recording)
                }
                VStack(alignment: .leading, spacing: 6) {
                    HStack(spacing: 10) { what(recording: recording) }
                    HStack(spacing: 10) {
                        Spacer(minLength: 0)
                        controls(recording: recording)
                    }
                }
            }
            .controlSize(.large).frame(minHeight: 36)
            if let warning = viewModel.keyWarning(for: action) {
                Text(warning).font(.qingYu(.note)).foregroundStyle(QingYuTheme.warning)
            }
        }
        .disabled(viewModel.capturingHotkey && !recording)
    }

    @ViewBuilder private func what(recording: Bool) -> some View {
        HStack(spacing: 11) {
            Image(systemName: action.symbolName).font(.qingYu(.action)).foregroundStyle(QingYuTheme.inkTertiary).frame(width: 20)
            Text(action.kind).font(.qingYu(.body, weight: .semibold)).foregroundStyle(QingYuTheme.ink)
        }
        .fixedSize().frame(minWidth: 122, alignment: .leading)
        ActionChoices(viewModel: viewModel, action: action)
            .disabled(recording && viewModel.settings.dictationShortcuts.contains { $0.action == action })
    }

    @ViewBuilder private func controls(recording: Bool) -> some View {
        if recording {
            RecordedKey(draft: viewModel.hotkeyDraft, choosesHold: true) { viewModel.changeShortcutHold($0, for: action) }
            RecordingButtons(viewModel: viewModel) { viewModel.chooseShortcut($0, for: action) }
        } else {
            ActionKey(viewModel: viewModel, action: action, main: main)
        }
    }
}

/// The language and the tone of a key, whichever it has.
private struct ActionChoices: View {
    @ObservedObject var viewModel: AppViewModel
    let action: DictationAction

    var body: some View {
        if action.language == nil || action.tone == nil {
            picker(\.choice, width: max(172, Self.toneWidth)) { $0.isSameKind(as: action) }
        } else {
            picker({ $0.language?.title ?? "" }, width: 112) { $0.language != nil && $0.tone == action.tone }
            picker({ $0.tone?.title ?? "" }, width: Self.toneWidth) { $0.language == action.language && $0.tone != nil }
        }
    }

    /// Room for the longest name in the current language, the same in every row.
    private static var toneWidth: CGFloat {
        let font = NSFont.systemFont(ofSize: Font.QingYuStyle.action.rawValue, weight: .medium)
        let names = DictationAction.tones.map { ($0.title as NSString).size(withAttributes: [.font: font]).width }
        return max(142, (names.max() ?? 0).rounded(.up) + 52)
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
}

/// The key of an action, or the button that records one.
private struct ActionKey: View {
    @ObservedObject var viewModel: AppViewModel
    let action: DictationAction
    let main: Bool

    var body: some View {
        if let saved = viewModel.settings.hotkey(for: action) {
            KeyMenu(saved.title, label: uiText("\(action.kind)的按键")) {
                HoldPicker(hold: saved.hold) { hold in
                    guard viewModel.capturingAction == nil, viewModel.settings.hotkey(for: action) == saved else { return }
                    viewModel.changeShortcutHold(hold, for: action)
                }
                .pickerStyle(.inline).labelsHidden()
                Divider()
                Button(uiText("更改按键…")) { viewModel.beginHotkeyCapture(for: .action(action)) }
                Button(main ? uiText("清除") : uiText("删除"), role: .destructive) { viewModel.removeShortcut(for: action) }
            }
        } else {
            Button(uiText("录制快捷键")) { viewModel.beginHotkeyCapture(for: .action(action)) }.fixedSize().controlSize(.large)
            if !main {
                Button { viewModel.removeShortcut(for: action) } label: { Image(systemName: "trash") }
                    .help(uiText("删除")).accessibilityLabel(uiText("删除")).controlSize(.large)
            }
        }
    }
}

struct CancelShortcutRow: View {
    @ObservedObject var viewModel: AppViewModel

    var body: some View {
        let recording = viewModel.capturingCancelKey
        VStack(alignment: .leading, spacing: 0) {
            LineRow(uiText("取消键"), icon: "xmark.circle", note: recording ? nil : uiText("录音、识别或润色时按它停下")) {
                if recording {
                    HStack(spacing: 10) {
                        RecordedKey(draft: viewModel.hotkeyDraft, choosesHold: false) { _ in }
                        RecordingButtons(viewModel: viewModel) { viewModel.chooseCancelHotkey($0) }
                    }
                } else {
                    KeyMenu(viewModel.settings.activeCancelHotkey.title, label: uiText("取消键")) {
                        Button(uiText("更改按键…")) { viewModel.beginHotkeyCapture(for: .cancel) }
                        if viewModel.settings.cancelHotkey != nil {
                            Button(uiText("恢复 Esc")) { viewModel.chooseCancelHotkey(nil) }
                        }
                    }
                }
            }
            .controlSize(.large)
            .disabled(viewModel.capturingHotkey && !recording)
            if recording, let message = viewModel.shortcutError { ShortcutWarning(message) }
        }
    }
}

/// While the next key pressed becomes the shortcut.
private struct RecordedKey: View {
    let draft: CustomHotkey?
    let choosesHold: Bool
    let hold: (Bool) -> Void

    var body: some View {
        Text(draft?.title ?? uiText("按下快捷键，Esc 取消"))
            .font(.qingYu(.action, weight: draft == nil ? .regular : .semibold)).foregroundStyle(QingYuTheme.accent)
            .lineLimit(1).fixedSize()
        if choosesHold, let draft {
            SegmentedPicker([true, false], selection: draft.hold, minWidth: 70,
                            title: { $0 ? uiText("按住说话") : uiText("按键切换") }, onSelect: hold)
        }
    }
}

private struct RecordingButtons: View {
    @ObservedObject var viewModel: AppViewModel
    let save: (CustomHotkey) -> Void

    var body: some View {
        Button(uiText("取消")) { viewModel.cancelHotkeyCapture() }
        if let draft = viewModel.hotkeyDraft, viewModel.shortcutError == nil {
            Button(uiText("保存")) { save(draft) }.buttonStyle(PearlKeyButton(lit: true))
        }
    }
}
