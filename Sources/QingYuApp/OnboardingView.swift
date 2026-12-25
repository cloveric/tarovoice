import SwiftUI
import QingYuCore

struct OnboardingView: View {
    @ObservedObject var viewModel: AppViewModel
    @State private var step: Int
    @State private var keyDraft = ""
    @State private var appIDDraft = ""

    static let shortcuts: [HotkeyPreset] = [.rightOptionHold, .rightControlDoubleTap, .optionSpace, .controlShiftSpace]

    private let featuredModes: [ASREngineMode] = [
        .localQwenHTTP,
        .aliyunQwen,
        .volcengineDoubao,
        .googleGemini
    ]
    private let moreModes: [ASREngineMode] = [
        .googleCloudSTT,
        .openai,
        .groq,
        .deepgram,
        .openAICompatibleCloud
    ]

    init(viewModel: AppViewModel, initialStep: Int = 0) {
        self.viewModel = viewModel
        _step = State(initialValue: max(0, min(2, initialStep)))
    }

    private var activeMode: ASREngineMode { viewModel.settings.asrMode }

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 12) {
                QingYuLogoMark(size: 44)
                Text(uiText("欢迎使用清语")).font(.qingYu(.heading, weight: .bold))
                    .foregroundStyle(QingYuTheme.ink)
                Spacer(minLength: 8)
                stepPill(index: 0, title: uiText("识别引擎"))
                stepLine
                stepPill(index: 1, title: uiText("快捷键与权限"))
                stepLine
                stepPill(index: 2, title: uiText("开始使用"))
            }
            .padding(.horizontal, 30)
            .padding(.vertical, 20)
            .background(QingYuTheme.surface)

            Divider().overlay(QingYuTheme.border)

            // Keep navigation visible even with large text and extra credential fields.
            ScrollView {
                Group {
                    switch step {
                    case 0: stepEngine
                    case 1: stepHotkeyAndPermissions
                    default: stepReady
                    }
                }
                .frame(maxWidth: .infinity, alignment: .topLeading)
                .padding(.horizontal, 26)
                .padding(.vertical, 22)
            }
            .id(step)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            .background(QingYuTheme.canvas)

            Divider().overlay(QingYuTheme.border)

            // Footer
            HStack(spacing: 16) {
                InterfaceLanguageMenu(viewModel: viewModel)
                Divider().frame(height: 18)
                Button(uiText("跳过，先去试写区")) {
                    viewModel.completeOnboarding()
                }
                .font(.qingYu(.action, weight: .medium))
                .foregroundStyle(QingYuTheme.inkSecondary)
                .buttonStyle(.plain)

                Spacer()

                if step > 0 {
                    Button(uiText("上一步")) {
                        step -= 1
                    }
                    .buttonStyle(.bordered)
                }

                Button {
                    guard saveKeyDrafts() else { step = 0; return }
                    if step < 2 { step += 1 } else { viewModel.completeOnboarding() }
                } label: {
                    HStack(spacing: 9) {
                        Text(step < 2 ? uiText("下一步") : uiText("开始使用清语"))
                        Image(systemName: "arrow.right")
                    }
                    .font(.qingYu(.body, weight: .semibold))
                    .foregroundStyle(QingYuTheme.primaryInk)
                    .padding(.horizontal, 20)
                    .frame(height: 42)
                    .background(QingYuTheme.primaryFill, in: RoundedRectangle(cornerRadius: 12))
                }
                .buttonStyle(.plain)
            }
            .padding(.horizontal, 26)
            .padding(.vertical, 14)
            .background(QingYuTheme.surface)
        }
        .frame(width: 864, height: 642)
        .onChange(of: viewModel.cloudConfig(for: activeMode).endpoint) { _, _ in
            keyDraft = ""
            appIDDraft = ""
        }
        .onChange(of: viewModel.settings.asrMode) { _, _ in
            keyDraft = ""
            appIDDraft = ""
        }
    }

    private var hasKeyDrafts: Bool {
        !(keyDraft + appIDDraft).trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    /// Saves the key and App ID typed on the first step. `false` when one could not be saved.
    private func saveKeyDrafts() -> Bool {
        func save(_ draft: Binding<String>, _ slot: SecretSlot) -> Bool {
            guard !draft.wrappedValue.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return true }
            guard viewModel.saveSecret(draft.wrappedValue, for: activeMode, slot: slot) else { return false }
            draft.wrappedValue = ""
            return true
        }
        return save($appIDDraft, .secondary) && save($keyDraft, .primary)
    }

    private var stepLine: some View {
        Rectangle().fill(QingYuTheme.borderStrong).frame(width: 20, height: 1)
    }

    private func stepPill(index: Int, title: String) -> some View {
        let current = step == index
        return Button { step = index } label: {
            HStack(spacing: 7) {
                ZStack {
                    Circle().fill(QingYuTheme.primary(current, else: QingYuTheme.surfaceSubtle))
                    // Passing the first step does not set up an engine.
                    if step > index, index > 0 || viewModel.isProviderQuickReady(activeMode) {
                        Image(systemName: "checkmark").foregroundStyle(QingYuTheme.success)
                    } else {
                        Text(String(index + 1))
                            .foregroundStyle(current ? QingYuTheme.primaryInk : QingYuTheme.inkSecondary)
                    }
                }
                .frame(width: 26, height: 26)
                Text(title).foregroundStyle(current ? QingYuTheme.ink : QingYuTheme.inkSecondary)
            }
            .font(.qingYu(.action, weight: current ? .semibold : .medium))
            .frame(minHeight: 36).contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(current ? .isSelected : [])
    }

    private var stepEngine: some View {
        HStack(alignment: .top, spacing: 26) {
            VStack(alignment: .leading, spacing: 9) {
                Text(uiText("选择识别引擎"))
                    .font(.qingYu(.heading, weight: .bold))
                    .padding(.bottom, 9)
                ForEach(featuredModes) { mode in
                    featuredCard(mode)
                }
                Menu {
                    ForEach(moreModes) { mode in
                        Button(mode.shortTitle) { viewModel.selectASRProvider(mode) }
                    }
                } label: {
                    HStack {
                        Label(moreModes.contains(activeMode) ? activeMode.shortTitle : uiText("更多在线引擎"),
                              systemImage: "ellipsis.circle")
                        Spacer()
                        Image(systemName: "chevron.down")
                    }
                    .font(.qingYu(.body, weight: .medium))
                    .foregroundStyle(QingYuTheme.inkSecondary)
                }
                .menuStyle(.borderlessButton).menuIndicator(.hidden)
                // The menu style drops the background and the padding of its label.
                .padding(.horizontal, 14)
                .frame(height: 44)
                .background(QingYuTheme.surface, in: RoundedRectangle(cornerRadius: 12))
                .overlay(RoundedRectangle(cornerRadius: 12).strokeBorder(QingYuTheme.border))
            }
            .frame(width: 288)
            .foregroundStyle(QingYuTheme.ink)

            VStack(spacing: 16) {
                VoiceIllustration(symbol: activeMode.symbolName)
                if activeMode.isCloud {
                    Text(activeMode.shortTitle).font(.qingYu(.title, weight: .bold))
                    Text(uiText("使用在线识别时，音频会发给所选服务商。"))
                        .font(.qingYu(.action)).foregroundStyle(QingYuTheme.inkSecondary)
                    inlineCloudSetup(for: activeMode)
                } else {
                    LocalSetupView(viewModel: viewModel)
                }
            }
            .padding(.horizontal, 26).padding(.vertical, 22)
            .frame(maxWidth: .infinity, minHeight: 418)
            .foregroundStyle(QingYuTheme.ink)
            .background(QingYuTheme.surface, in: RoundedRectangle(cornerRadius: 22, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: 22, style: .continuous).strokeBorder(QingYuTheme.border))
        }
    }

    private func featuredCard(_ mode: ASREngineMode) -> some View {
        let active = activeMode == mode
        let note: String
        switch mode {
        case .localQwenHTTP: note = uiText("离线识别 · 无需密钥")
        case .aliyunQwen: note = uiText("在线 · 中文与方言")
        case .volcengineDoubao: note = uiText("在线 · 日常口语")
        case .googleGemini: note = uiText("在线 · 多语言混输")
        default: note = mode.subtitle
        }
        return Button { viewModel.selectASRProvider(mode) } label: {
            HStack(spacing: 12) {
                Image(systemName: mode.symbolName)
                    .font(.qingYu(.editor, weight: .medium))
                    .frame(width: 38, height: 38)
                    .foregroundStyle(active ? QingYuTheme.primaryInk : QingYuTheme.inkSecondary)
                    .background(QingYuTheme.primary(active, else: QingYuTheme.surfaceSubtle),
                                in: RoundedRectangle(cornerRadius: 11))
                VStack(alignment: .leading, spacing: 4) {
                    Text(mode == .localQwenHTTP ? uiText("本机识别") : mode.shortTitle).font(.qingYu(.body, weight: .semibold))
                    Text(note).font(.qingYu(.note)).foregroundStyle(QingYuTheme.inkSecondary)
                }
                Spacer(minLength: 0)
                if active {
                    Image(systemName: "checkmark.circle.fill").foregroundStyle(QingYuTheme.accent)
                        .font(.qingYu(.section))
                }
            }
            .padding(.horizontal, 14).frame(height: 70)
            .background(QingYuTheme.surface, in: RoundedRectangle(cornerRadius: 15))
            .overlay(RoundedRectangle(cornerRadius: 15).strokeBorder(
                active ? QingYuTheme.accent : QingYuTheme.border, lineWidth: active ? 1.5 : 1))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(active ? .isSelected : [])
    }

    private func inlineCloudSetup(for mode: ASREngineMode) -> some View {
        let hasKey = viewModel.hasConfiguredSecret(for: mode, slot: .primary)
        let consented = viewModel.settings.isUploadConsented(for: mode)
        let cfg = viewModel.cloudConfig(for: mode)
        return VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text(uiText("\(mode.shortTitle) API Key（可稍后设置）"))
                    .font(.qingYu(.action, weight: .semibold))
                    .foregroundStyle(QingYuTheme.ink)
                Spacer()
                if let urlStr = mode.consoleURLString, let url = URL(string: urlStr) {
                    Link(destination: url) {
                        Label(uiText("获取 Key"), systemImage: "arrow.up.right.square")
                            .font(.qingYu(.note, weight: .medium))
                            .foregroundStyle(QingYuTheme.accent)
                    }
                }
            }
            if mode == .aliyunQwen {
                Picker(uiText("模型"), selection: Binding(
                    get: { cfg.model },
                    set: { selected in viewModel.updateCloudConfig(for: mode) { $0.model = selected } }
                )) {
                    ForEach(mode.presetModels, id: \.self) { Text($0).tag($0) }
                    if !mode.presetModels.contains(cfg.model) { Text(cfg.model).tag(cfg.model) }
                }
                .font(.qingYu(.action))
            }
            if cfg.credentialMode == .environment {
                Text(uiText("当前已设为环境变量模式（\(cfg.apiKeyEnvVar)），可在「识别与润色」中切换为钥匙串保存。"))
                    .font(.qingYu(.note))
                    .foregroundStyle(QingYuTheme.inkSecondary)
            } else {
                if mode == .volcengineDoubao && cfg.volcAuthMode == .appKeyPair {
                    SecureField(uiText("粘贴 App ID"), text: $appIDDraft)
                        .textFieldStyle(.roundedBorder)
                }
                HStack(spacing: 8) {
                    SecureField(hasKey ? uiText("已保存（可留空继续）") : keyPlaceholder(for: mode, auth: cfg.volcAuthMode), text: $keyDraft)
                        .textFieldStyle(.roundedBorder)
                    Button(uiText("保存")) { _ = saveKeyDrafts() }
                    .font(.qingYu(.action, weight: .semibold))
                    .foregroundStyle(QingYuTheme.primaryInk)
                    .padding(.horizontal, 12)
                    .padding(.vertical, 5.5)
                    .background(RoundedRectangle(cornerRadius: 7, style: .continuous).fill(QingYuTheme.primaryFill))
                    .buttonStyle(.plain)
                    .disabled(!hasKeyDrafts)
                    .opacity(hasKeyDrafts ? 1 : 0.55)
                }
            }
            Toggle(uiText("允许向「\(viewModel.uploadRecipient(for: mode))」上传音频（密码/终端等隐私应用仍强制本机）"), isOn: Binding(
                get: { consented },
                set: { viewModel.setUploadConsent($0, for: mode) }
            ))
            .font(.qingYu(.note))
            .foregroundStyle(QingYuTheme.inkSecondary)
        }
        .padding(12)
        .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(QingYuTheme.surface))
        .overlay(RoundedRectangle(cornerRadius: 10, style: .continuous).strokeBorder(QingYuTheme.border, lineWidth: 1))
    }

    private var stepHotkeyAndPermissions: some View {
        VStack(alignment: .leading, spacing: 12) {
            VStack(alignment: .leading, spacing: 7) {
                Text(uiText("选择语音输入快捷键"))
                    .font(.qingYu(.section, weight: .semibold))
                    .foregroundStyle(QingYuTheme.ink)
                LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 10), count: 2), spacing: 10) {
                    ForEach(Self.shortcuts) { preset in
                        let active = viewModel.settings.activeHotkey == nil && viewModel.settings.hotkeyPreset == preset
                        Button {
                            viewModel.selectHotkeyPreset(preset)
                        } label: {
                            VStack(alignment: .leading, spacing: 4) {
                                HStack {
                                    Text(preset.keyNames)
                                        .font(.qingYu(.body, weight: .semibold))
                                        .foregroundStyle(QingYuTheme.ink)
                                    Spacer()
                                    if active {
                                        Image(systemName: "checkmark.circle.fill")
                                            .foregroundStyle(QingYuTheme.accent)
                                    }
                                }
                                Text(preset.note)
                                    .font(.qingYu(.caption))
                                    .foregroundStyle(QingYuTheme.inkSecondary)
                                    .lineLimit(2)
                                    .fixedSize(horizontal: false, vertical: true)
                            }
                            .padding(11)
                            .frame(maxWidth: .infinity, minHeight: 66, alignment: .topLeading)
                            .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(active ? QingYuTheme.accentSoft.opacity(0.65) : QingYuTheme.surface))
                            .overlay(RoundedRectangle(cornerRadius: 10, style: .continuous).strokeBorder(active ? QingYuTheme.accentBorder : QingYuTheme.border, lineWidth: active ? 1.5 : 1))
                        }
                        .buttonStyle(.plain)
                        .accessibilityAddTraits(active ? .isSelected : [])
                    }
                }
                CustomShortcutRow(viewModel: viewModel)
                if viewModel.hotkeyRegistrationFailed {
                    Label(uiText("当前快捷键与其他应用冲突，请换一个组合"), systemImage: "exclamationmark.triangle.fill")
                        .font(.qingYu(.note, weight: .medium))
                        .foregroundStyle(QingYuTheme.warning)
                }
            }

            HStack(spacing: 12) {
                VStack(alignment: .leading, spacing: 1) {
                    Text(uiText("说话结束后"))
                        .font(.qingYu(.body, weight: .semibold))
                        .foregroundStyle(QingYuTheme.ink)
                    Text(viewModel.settings.commitStyle == .directWithUndo ? uiText("直接插入当前输入框，隐私应用先确认") : uiText("先弹出简洁浮窗，编辑或按 ⌘↵ 后再上屏"))
                        .font(.qingYu(.caption))
                        .foregroundStyle(QingYuTheme.inkSecondary)
                }
                Spacer()
                Picker("", selection: Binding(
                    get: { viewModel.settings.commitStyle },
                    set: { viewModel.settings.commitStyle = $0; viewModel.persistSettings() }
                )) {
                    Text(uiText("直接上屏")).tag(CommitStyle.directWithUndo)
                    Text(uiText("浮窗先确认")).tag(CommitStyle.candidateBar)
                }
                .pickerStyle(.segmented)
                .labelsHidden()
                .frame(width: 230)
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 9)
            .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(QingYuTheme.surface))
            .overlay(RoundedRectangle(cornerRadius: 10, style: .continuous).strokeBorder(QingYuTheme.border, lineWidth: 1))

            VStack(alignment: .leading, spacing: 7) {
                Text(uiText("开启系统权限（按快捷键直接出字需开启以下两项）"))
                    .font(.qingYu(.section, weight: .semibold))
                    .foregroundStyle(QingYuTheme.ink)

                permissionRow(
                    icon: "mic.fill",
                    title: uiText("麦克风权限"),
                    detail: uiText("开始听写后才录音。识别成功后清理录音，失败时暂存以便重试。"),
                    granted: viewModel.micPermission == .authorized,
                    buttonTitle: viewModel.micPermission == .denied ? uiText("前往系统设置") : uiText("允许麦克风"),
                    action: {
                        if viewModel.micPermission == .denied {
                            viewModel.openMicrophoneSettings()
                        } else {
                            viewModel.requestMicrophonePermission()
                        }
                    }
                )

                permissionRow(
                    icon: "cursorarrow.click.2",
                    title: uiText("辅助功能（自动上屏）"),
                    detail: uiText("用于把文字自动插入微信、备忘录、编辑器光标处；不开启也可自动复制到剪贴板。"),
                    granted: viewModel.accessibilityTrusted,
                    buttonTitle: uiText("前往开启"),
                    action: { viewModel.requestAccessibilityPermission() }
                )
            }
        }
    }

    private func permissionRow(
        icon: String,
        title: String,
        detail: String,
        granted: Bool,
        buttonTitle: String,
        action: @escaping () -> Void
    ) -> some View {
        HStack(spacing: 12) {
            ZStack {
                RoundedRectangle(cornerRadius: 9, style: .continuous)
                    .fill(granted ? QingYuTheme.successSoft : QingYuTheme.surfaceSubtle)
                    .frame(width: 36, height: 36)
                Image(systemName: icon)
                    .font(.qingYu(.editor, weight: .semibold))
                    .foregroundStyle(granted ? QingYuTheme.success : QingYuTheme.inkSecondary)
            }
            VStack(alignment: .leading, spacing: 2) {
                Text(title)
                    .font(.qingYu(.body, weight: .semibold))
                    .foregroundStyle(QingYuTheme.ink)
                Text(detail)
                    .font(.qingYu(.note))
                    .foregroundStyle(QingYuTheme.inkSecondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            Spacer()
            if granted {
                PillTag(text: uiText("已允许"), foreground: QingYuTheme.success, background: QingYuTheme.successSoft, icon: "checkmark.circle.fill")
            } else {
                Button(buttonTitle, action: action)
                    .buttonStyle(.bordered)
                    .controlSize(.regular)
            }
        }
        .padding(12)
        .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(QingYuTheme.surface))
        .overlay(RoundedRectangle(cornerRadius: 10, style: .continuous).strokeBorder(QingYuTheme.border, lineWidth: 1))
    }

    private var stepReady: some View {
        VStack(spacing: 18) {
            Spacer(minLength: 4)
            QingYuLogoMark(size: 76)
                .shadow(color: Color.black.opacity(0.10), radius: 14, y: 6)

            VStack(spacing: 5) {
                Text(viewModel.isProviderQuickReady(activeMode) ? uiText("引擎配置就绪") : uiText("可先体验试写区"))
                    .font(.qingYu(.heading, weight: .bold))
                    .foregroundStyle(QingYuTheme.ink)
                Text(uiText("语音输入需要可用的识别服务和麦克风权限，可在「识别与润色」中检查配置。"))
                    .font(.qingYu(.action))
                    .foregroundStyle(QingYuTheme.inkSecondary)
            }

            HStack(spacing: 10) {
                summaryChip(label: uiText("当前引擎"), value: viewModel.currentASRTitle, icon: activeMode.symbolName)
                summaryChip(label: uiText("快捷键"), value: viewModel.settings.hotkeyTitle, icon: "command")
                summaryChip(label: uiText("安全保护"), value: uiText("隐私应用强制本机"), icon: "lock.shield.fill")
            }

            let isDirect = viewModel.settings.commitStyle == .directWithUndo
            HStack(spacing: 12) {
                tipCard(num: "1", title: uiText("在任意输入框按快捷键"), detail: uiText("悬窗实时显示录音与本地/云端标识"))
                tipCard(num: "2", title: uiText("安全整理不改原意"), detail: uiText("自动去口水词与标点，高风险不静默覆盖"))
                tipCard(num: "3", title: isDirect ? uiText("说完直接出字") : uiText("确认后一键上屏"), detail: isDirect ? uiText("隐私应用会先确认，其他输入框默认直接插入") : uiText("编辑或按 ⌘↵ 插入，切窗时自动防误贴"))
            }
            Spacer(minLength: 4)
        }
        .frame(maxWidth: .infinity)
    }

    private func summaryChip(label: String, value: String, icon: String) -> some View {
        HStack(spacing: 7) {
            Image(systemName: icon)
                .font(.qingYu(.action, weight: .semibold))
                .foregroundStyle(QingYuTheme.accent)
            VStack(alignment: .leading, spacing: 1) {
                Text(label).font(.qingYu(.caption)).foregroundStyle(QingYuTheme.inkTertiary)
                Text(value).font(.qingYu(.action, weight: .semibold)).foregroundStyle(QingYuTheme.ink)
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .background(RoundedRectangle(cornerRadius: 9, style: .continuous).fill(QingYuTheme.surface))
        .overlay(RoundedRectangle(cornerRadius: 9, style: .continuous).strokeBorder(QingYuTheme.border, lineWidth: 1))
    }

    private func tipCard(num: String, title: String, detail: String) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(num)
                .font(.qingYu(.caption, weight: .bold, design: .rounded))
                .foregroundStyle(QingYuTheme.accent)
                .frame(width: 20, height: 20)
                .background(Circle().fill(QingYuTheme.accentSoft))
            Text(title)
                .font(.qingYu(.action, weight: .semibold))
                .foregroundStyle(QingYuTheme.ink)
            Text(detail)
                .font(.qingYu(.caption))
                .foregroundStyle(QingYuTheme.inkSecondary)
                .fixedSize(horizontal: false, vertical: true)
        }
        .padding(11)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(RoundedRectangle(cornerRadius: 9, style: .continuous).fill(QingYuTheme.surface))
        .overlay(RoundedRectangle(cornerRadius: 9, style: .continuous).strokeBorder(QingYuTheme.border, lineWidth: 1))
    }
}
