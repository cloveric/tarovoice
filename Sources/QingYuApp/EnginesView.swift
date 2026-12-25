import SwiftUI
import QingYuCore

struct EnginesView: View {
    @ObservedObject var viewModel: AppViewModel
    @State private var primaryDraft = ""
    @State private var secondaryDraft = ""
    @State private var llmKeyDraft = ""
    @State private var showAdvanced = false
    @State private var showRewriteAdvanced = false

    private var activeMode: ASREngineMode { viewModel.settings.asrMode }
    /// The service shown on the right. Browsing never changes the one in use.
    private var viewedMode: ASREngineMode { viewModel.enginesUI.viewedASR ?? activeMode }
    private var viewedPreset: RewritePreset {
        viewModel.enginesUI.viewedPresetID.map { RewritePresetCatalog.shared.preset(id: $0) }
            ?? viewModel.settings.activeRewritePreset
    }

    var body: some View {
        VStack(spacing: 0) {
            titleBar
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    SegmentedPicker(EnginesPage.allCases, selection: viewModel.enginesUI.page, minWidth: 132,
                              title: { $0.title }, icon: { $0.symbolName }) { viewModel.enginesUI.page = $0 }
                    switch viewModel.enginesUI.page {
                    case .speech: speechPage
                    case .polish: polishPage
                    }
                }
                .pageMargins(top: 8)
            }
        }
        .onAppear {
            viewModel.refreshAllLLMSecretPresence()
        }
        .onChange(of: viewModel.cloudConfig(for: viewedMode).credentialMode) { _, _ in clearASRDrafts() }
        .onChange(of: viewModel.cloudConfig(for: viewedMode).volcAuthMode) { _, _ in clearASRDrafts() }
        .onChange(of: viewModel.cloudConfig(for: viewedMode).endpoint) { _, _ in clearASRDrafts() }
        .onChange(of: viewedMode) { _, newMode in
            clearASRDrafts()
            showAdvanced = false
            viewModel.refreshSecretPresence(for: newMode)
        }
        .onChange(of: viewModel.settings.rewriteConfig(for: viewedPreset.id).endpoint) { _, _ in llmKeyDraft = "" }
        .onChange(of: viewedPreset.id) { _, newID in
            llmKeyDraft = ""
            showRewriteAdvanced = false
            viewModel.refreshLLMSecretPresence(for: newID)
        }
    }

    private func clearASRDrafts() {
        primaryDraft = ""
        secondaryDraft = ""
    }

    private var titleBar: some View {
        PageTitleBar(uiText("识别与润色")) {
            Button {
                viewModel.showOnboarding = true
            } label: {
                Label(uiText("快速上手向导"), systemImage: "questionmark.circle")
                    .font(.qingYu(.action, weight: .medium))
                    .foregroundStyle(QingYuTheme.inkSecondary)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
        }
    }

    // MARK: Speech recognition

    private var speechPage: some View {
        VStack(alignment: .leading, spacing: 14) {
            SectionCard(padding: 16) {
                HStack(spacing: 14) {
                    iconTile(activeMode.symbolName)
                    VStack(alignment: .leading, spacing: 3) {
                        Text(uiText("正在使用"))
                            .font(.qingYu(.caption))
                            .foregroundStyle(QingYuTheme.inkTertiary)
                        Text(activeMode == .localQwenHTTP ? viewModel.localASRLabel ?? activeMode.title : activeMode.title)
                            .font(.qingYu(.section, weight: .semibold))
                            .foregroundStyle(QingYuTheme.ink)
                    }
                    Spacer(minLength: 12)
                    statusLabel(viewModel.engineHealth.title, ok: viewModel.engineHealth.isHealthy)
                    plainButton(viewModel.isCheckingHealth ? uiText("检测中…") : uiText("重新检测")) {
                        viewModel.agentMessage = nil
                        Task { await viewModel.refreshEngineHealth() }
                    }
                    .disabled(viewModel.isCheckingHealth)
                }
            }

            splitPane {
                railHeader(.local)
                asrRailRow(.localQwenHTTP)
                railDivider
                railHeader(.cloud)
                ForEach(ASREngineMode.cloudProviders) { asrRailRow($0) }
            } detail: {
                if viewedMode == .localQwenHTTP {
                    localConfigPanel
                } else {
                    cloudConfigPanel(for: viewedMode)
                }
            }
        }
    }

    private func asrRailRow(_ mode: ASREngineMode) -> some View {
        railRow(
            mode == .localQwenHTTP ? uiText("本机识别") : mode.shortTitle,
            selected: viewedMode == mode,
            inUse: activeMode == mode,
            ready: mode.isCloud && viewModel.isProviderQuickReady(mode)
        ) { viewModel.enginesUI.viewedASR = mode }
    }

    private var localConfigPanel: some View {
        VStack(alignment: .leading, spacing: 14) {
            panelTitle(activeMode == .localQwenHTTP ? uiText("本机模型") : uiText("本机识别"))
            if activeMode == .localQwenHTTP {
                LocalSetupView(viewModel: viewModel, compact: true)
                    .frame(maxWidth: .infinity, alignment: .leading)
            } else {
                Text(uiText("语音在这台 Mac 上识别，免费，音频不出电脑。"))
                    .font(.qingYu(.action))
                    .foregroundStyle(QingYuTheme.inkSecondary)
                primaryButton(uiText("切换到本机识别"), enabled: true) {
                    viewModel.selectASRProvider(.localQwenHTTP)
                }
                LocalServiceHeader(expanded: $viewModel.enginesUI.localServiceOpen)
            }

            if viewModel.enginesUI.localServiceOpen {
                VStack(alignment: .leading, spacing: 8) {
                    labeledField(uiText("本机服务地址（仅限 127.0.0.1 / localhost）"), text: Binding(
                        get: { viewModel.settings.localQwenURL },
                        set: { viewModel.settings.localQwenURL = $0; viewModel.persistSettings() }
                    ))
                    Button(uiText("恢复默认地址")) {
                        viewModel.settings.localQwenURL = LocalQwenASRClient.sharedAddress
                        viewModel.persistSettings()
                        Task { await viewModel.refreshEngineHealth() }
                    }
                }
                .font(.qingYu(.action, weight: .medium))
                .foregroundStyle(QingYuTheme.inkSecondary)
            }
        }
    }

    private func cloudConfigPanel(for mode: ASREngineMode) -> some View {
        let cfg = viewModel.cloudConfig(for: mode)
        let consented = viewModel.settings.isUploadConsented(for: mode)
        let hasPrimary = viewModel.hasConfiguredSecret(for: mode, slot: .primary)
        let hasSecondary = viewModel.hasConfiguredSecret(for: mode, slot: .secondary)
        let isLoopbackCustom = mode == .openAICompatibleCloud
            && ["127.0.0.1", "localhost", "::1", "[::1]"].contains(URL(string: cfg.endpoint)?.host?.lowercased() ?? "")

        let active = activeMode == mode
        let ready = viewModel.isProviderQuickReady(mode)

        return VStack(alignment: .leading, spacing: 14) {
            HStack(alignment: .center, spacing: 10) {
                panelTitle(mode.title)
                Spacer()
                if let urlStr = mode.consoleURLString, let url = URL(string: urlStr) {
                    Link(destination: url) {
                        Label(uiText("获取 API Key"), systemImage: "arrow.up.right")
                            .font(.qingYu(.action, weight: .medium))
                            .foregroundStyle(QingYuTheme.accent)
                    }
                    .help(mode.consoleLabel)
                }
            }
            Text(mode.subtitle)
                .font(.qingYu(.action))
                .foregroundStyle(QingYuTheme.inkSecondary)
                .fixedSize(horizontal: false, vertical: true)

            if !isLoopbackCustom {
                Toggle(uiText("允许向「\(viewModel.uploadRecipient(for: mode))」上传音频"), isOn: Binding(
                    get: { consented },
                    set: { viewModel.setUploadConsent($0, for: mode) }
                ))
                .font(.qingYu(.action, weight: .medium))
                .foregroundStyle(QingYuTheme.ink)

                // Volcengine auth mode toggle
                if mode == .volcengineDoubao {
                    HStack(spacing: 10) {
                        Text(uiText("火山鉴权方式"))
                            .font(.qingYu(.action, weight: .medium))
                            .foregroundStyle(QingYuTheme.inkSecondary)
                        Picker("", selection: Binding(
                            get: { cfg.volcAuthMode },
                            set: { newAuth in
                                viewModel.updateCloudConfig(for: mode) { $0.volcAuthMode = newAuth }
                                Task { await viewModel.refreshEngineHealth() }
                            }
                        )) {
                            ForEach(VolcengineAuthMode.allCases) { a in
                                Text(a.title).tag(a)
                            }
                        }
                        .pickerStyle(.segmented)
                        .labelsHidden()
                        .frame(maxWidth: 344)
                        Spacer()
                    }
                }

                // Key input (empty by default; never read back into UI)
                if cfg.credentialMode == .environment {
                    HStack(spacing: 12) {
                        labeledField(uiText("API Key 环境变量名"), text: Binding(
                            get: { cfg.apiKeyEnvVar },
                            set: { val in viewModel.updateCloudConfig(for: mode) { $0.apiKeyEnvVar = val } }
                        ))
                        if mode == .volcengineDoubao && cfg.volcAuthMode == .appKeyPair {
                            labeledField(uiText("App ID 环境变量名"), text: Binding(
                                get: { cfg.secondaryKeyEnvVar },
                                set: { val in viewModel.updateCloudConfig(for: mode) { $0.secondaryKeyEnvVar = val } }
                            ))
                        }
                    }
                    Text(hasPrimary ? uiText("✓ 当前进程已检测到环境变量 \(cfg.apiKeyEnvVar)。") : uiText("尚未检测到环境变量 \(cfg.apiKeyEnvVar)。也可以在「高级参数」里改成「钥匙串保存」。"))
                        .font(.qingYu(.note))
                        .foregroundStyle(hasPrimary ? QingYuTheme.success : QingYuTheme.inkSecondary)
                } else {
                    if mode == .volcengineDoubao && cfg.volcAuthMode == .appKeyPair {
                        secretRow(
                            label: "App ID",
                            placeholder: hasSecondary ? uiText("已保存，输入可替换") : uiText("粘贴火山引擎 App ID"),
                            isSaved: hasSecondary,
                            draft: $secondaryDraft,
                            onSave: {
                                if viewModel.saveSecret(secondaryDraft, for: mode, slot: .secondary) {
                                    secondaryDraft = ""
                                }
                            },
                            onClear: {
                                secondaryDraft = ""
                                viewModel.clearSecret(for: mode, slot: .secondary)
                            }
                        )
                    }
                    secretRow(
                        label: (mode == .volcengineDoubao && cfg.volcAuthMode == .appKeyPair) ? "Access Token" : "API Key",
                        placeholder: hasPrimary ? uiText("已保存，输入可替换") : keyPlaceholder(for: mode, auth: cfg.volcAuthMode),
                        isSaved: hasPrimary,
                        draft: $primaryDraft,
                        onSave: {
                            if viewModel.saveSecret(primaryDraft, for: mode, slot: .primary) {
                                primaryDraft = ""
                            }
                        },
                        onClear: {
                            primaryDraft = ""
                            viewModel.clearSecret(for: mode, slot: .primary)
                        }
                    )
                }
            } else {
                Text(uiText("当前地址为本机回环（\(cfg.endpoint)），无需 API Key，音频不会离开本机。"))
                    .font(.qingYu(.action))
                    .foregroundStyle(QingYuTheme.success)
            }

            // Collapsible advanced parameters
            DisclosureGroup(uiText("高级参数"), isExpanded: $showAdvanced) {
                VStack(alignment: .leading, spacing: 10) {
                    if !isLoopbackCustom {
                        VStack(alignment: .leading, spacing: 6) {
                            HStack(spacing: 10) {
                                Text(uiText("密钥存放方式"))
                                    .font(.qingYu(.action, weight: .medium))
                                    .foregroundStyle(QingYuTheme.inkSecondary)
                                Picker("", selection: Binding(
                                    get: { cfg.credentialMode },
                                    set: { newStorage in
                                        viewModel.updateCloudConfig(for: mode) { $0.credentialMode = newStorage }
                                        if newStorage == .keychain {
                                            viewModel.refreshSecretPresence(for: mode)
                                        }
                                        Task { await viewModel.refreshEngineHealth() }
                                    }
                                )) {
                                    ForEach(CredentialStorageMode.allCases) { m in
                                        Text(m.title).tag(m)
                                    }
                                }
                                .pickerStyle(.segmented)
                                .labelsHidden()
                                .frame(maxWidth: 344)
                                Spacer()
                            }
                            Text(cfg.credentialMode.subtitle)
                                .font(.qingYu(.caption))
                                .foregroundStyle(QingYuTheme.inkTertiary)
                        }
                    }
                    if mode == .aliyunQwen {
                        HStack(spacing: 8) {
                            Text(uiText("地域节点"))
                                .font(.qingYu(.note, weight: .medium))
                                .foregroundStyle(QingYuTheme.inkSecondary)
                            quickChip(uiText("中国北京（默认）")) {
                                viewModel.updateCloudConfig(for: mode) {
                                    $0.endpoint = "https://dashscope.aliyuncs.com/compatible-mode/v1/chat/completions"
                                }
                            }
                            quickChip(uiText("国际新加坡")) {
                                viewModel.updateCloudConfig(for: mode) {
                                    $0.endpoint = "https://dashscope-intl.aliyuncs.com/compatible-mode/v1/chat/completions"
                                }
                            }
                        }
                    }

                    if mode == .openAICompatibleCloud {
                        labeledField(uiText("接口地址（HTTPS 或本机回环，不含查询参数）"), text: Binding(
                            get: { cfg.endpoint },
                            set: { val in viewModel.updateCloudConfig(for: mode) { $0.endpoint = val } }
                        ))
                        Text(uiText("更换地址后需重新授权，并为新地址保存密钥。"))
                            .font(.qingYu(.note)).foregroundStyle(QingYuTheme.inkSecondary)
                    } else {
                        let address = mode == .aliyunQwen
                            ? (try? AliyunQwenASRClient.requestURL(endpoint: cfg.endpoint, model: cfg.model))?.absoluteString
                            : (mode.acceptsEndpoint(cfg.endpoint) ? cfg.endpoint : nil)
                        Text(address ?? uiText("接口地址无效，请恢复默认参数"))
                            .font(.qingYu(.note)).foregroundStyle(QingYuTheme.inkSecondary).textSelection(.enabled)
                    }

                    HStack(spacing: 12) {
                        if mode == .volcengineDoubao {
                            labeledField(uiText("Resource ID（如 volc.bigasr.auc_turbo）"), text: Binding(
                                get: { cfg.resourceID },
                                set: { val in viewModel.updateCloudConfig(for: mode) { $0.resourceID = val } }
                            ))
                        } else {
                            labeledField(uiText("模型名"), text: Binding(
                                get: { cfg.model },
                                set: { val in viewModel.updateCloudConfig(for: mode) { $0.model = val } }
                            ))
                        }
                        let languageLabel = mode == .googleCloudSTT || mode == .deepgram
                            ? uiText("识别语言（如 zh / cmn-Hans-CN / multi）")
                            : uiText("识别语言（留空自动）")
                        labeledField(languageLabel, text: Binding(
                            get: { cfg.language },
                            set: { val in viewModel.updateCloudConfig(for: mode) { $0.language = val } }
                        ))
                    }

                    if mode.presetModels.count > 1 && mode != .volcengineDoubao {
                        FlowLayout(spacing: 6, lineSpacing: 6) {
                            Text(uiText("常用模型："))
                                .font(.qingYu(.caption))
                                .foregroundStyle(QingYuTheme.inkTertiary)
                            ForEach(mode.presetModels, id: \.self) { m in
                                quickChip(m) {
                                    viewModel.updateCloudConfig(for: mode) { $0.model = m }
                                }
                            }
                        }
                    } else if mode == .volcengineDoubao {
                        FlowLayout(spacing: 6, lineSpacing: 6) {
                            Text(uiText("常用资源 ID："))
                                .font(.qingYu(.caption))
                                .foregroundStyle(QingYuTheme.inkTertiary)
                            quickChip("volc.bigasr.auc_turbo") {
                                viewModel.updateCloudConfig(for: mode) { $0.resourceID = "volc.bigasr.auc_turbo" }
                            }
                        }
                    }

                    if mode == .volcengineDoubao {
                        Toggle(uiText("启用豆包语义顺滑（enable_ddc，会直接去除原文中的停顿词与重复）"), isOn: Binding(
                            get: { cfg.enableDDC },
                            set: { val in viewModel.updateCloudConfig(for: mode) { $0.enableDDC = val } }
                        ))
                        .font(.qingYu(.action))
                    }

                    HStack {
                        if (mode == .aliyunQwen && !AliyunQwenASRClient.usesNativeAPI(cfg.model)) || mode == .volcengineDoubao || mode == .deepgram {
                            Toggle(mode == .deepgram ? uiText("启用智能格式与标点（smart_format）") : uiText("启用云端数字与标点规整（ITN）"), isOn: Binding(
                                get: { cfg.enableITN },
                                set: { val in viewModel.updateCloudConfig(for: mode) { $0.enableITN = val } }
                            ))
                            .font(.qingYu(.action))
                        }
                        Spacer()
                        Button(uiText("恢复默认参数")) {
                            viewModel.resetCloudConfig(for: mode)
                        }
                        .font(.qingYu(.note, weight: .medium))
                        .buttonStyle(.bordered)
                        .controlSize(.regular)
                    }
                }
                .padding(.top, 8)
            }
            .font(.qingYu(.action, weight: .medium))
            .foregroundStyle(QingYuTheme.inkSecondary)

            HStack(spacing: 12) {
                if active {
                    statusLabel(uiText("当前使用"), ok: ready)
                } else {
                    primaryButton(uiText("切换到\(mode.shortTitle)"), enabled: ready) {
                        viewModel.selectASRProvider(mode)
                    }
                    if !ready {
                        Text(uiText("授权并保存密钥后可切换，现在仍使用\(viewModel.currentASRTitle)"))
                            .font(.qingYu(.caption))
                            .foregroundStyle(QingYuTheme.inkTertiary)
                    }
                }
            }
        }
    }

    private func secretRow(
        label: String,
        placeholder: String,
        isSaved: Bool,
        draft: Binding<String>,
        onSave: @escaping () -> Void,
        onClear: @escaping () -> Void
    ) -> some View {
        HStack(spacing: 8) {
            Text(label)
                .font(.qingYu(.action, weight: .medium))
                .foregroundStyle(QingYuTheme.inkSecondary)
                .frame(width: 96, alignment: .leading)
            SecureField(placeholder, text: draft)
                .textFieldStyle(.roundedBorder)
                .onSubmit {
                    if !draft.wrappedValue.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                        onSave()
                    }
                }
            Button(uiText("保存密钥"), action: onSave)
                .font(.qingYu(.action, weight: .semibold))
                .foregroundStyle(QingYuTheme.primaryInk)
                .padding(.horizontal, 12)
                .padding(.vertical, 5.5)
                .background(RoundedRectangle(cornerRadius: 7, style: .continuous).fill(QingYuTheme.primaryFill))
                .buttonStyle(.plain)
                .disabled(draft.wrappedValue.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                .opacity(draft.wrappedValue.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? 0.55 : 1)
            if isSaved {
                Button(uiText("清除"), action: onClear)
                    .font(.qingYu(.action, weight: .medium))
                    .buttonStyle(.bordered)
                    .controlSize(.regular)
            }
        }
    }

    private func quickChip(_ title: String, action: @escaping () -> Void) -> some View {
        Button(title, action: action)
            .font(.qingYu(.caption, weight: .medium))
            .foregroundStyle(QingYuTheme.ink)
            .padding(.horizontal, 8)
            .padding(.vertical, 3.5)
            .background(Capsule().fill(QingYuTheme.surface))
            .overlay(Capsule().strokeBorder(QingYuTheme.border, lineWidth: 1))
            .buttonStyle(.plain)
    }

    // MARK: AI polish

    private var polishPage: some View {
        let on = viewModel.settings.aiPolishEnabled
        let preset = viewModel.settings.activeRewritePreset
        let cfg = viewModel.rewriteConfig(for: preset.id)
        let configured = viewModel.isRewriteConfiguredCached(for: preset.id, config: cfg)
        let picking = viewModel.enginesUI.modelPickerOpen

        return VStack(alignment: .leading, spacing: 14) {
            SectionCard(padding: 0) {
                VStack(spacing: 0) {
                    SettingRow(uiText("AI 润色"),
                               on ? uiText("说完后由大模型整理文字，不上传音频") : uiText("已关闭，使用本机规则整理。原有设置会保留")) {
                        Toggle("", isOn: Binding(
                            get: { on },
                            set: { viewModel.toggleAIPolish($0) }
                        ))
                        .labelsHidden()
                        .toggleStyle(QingYuSwitch())
                        .accessibilityLabel(uiText("开关 AI 润色"))
                    }
                    SettingRowDivider()
                    SettingRow(uiText("模型"), cfg.model.isEmpty ? preset.localizedShortTitle : "\(preset.localizedShortTitle) · \(cfg.model)") {
                        HStack(spacing: 12) {
                            polishStatus(configured: configured)
                            plainButton(picking ? uiText("收起") : uiText("更换")) {
                                viewModel.enginesUI.modelPickerOpen.toggle()
                                viewModel.enginesUI.viewedPresetID = nil
                            }
                        }
                    }
                }
            }

            if picking { modelPicker }

            if on {
                effectCard
                moreCard
            }
        }
    }

    private var modelPicker: some View {
        let catalog = RewritePresetCatalog.shared
        let cfg = viewModel.rewriteConfig(for: viewedPreset.id)
        return splitPane {
            railHeader(.cloud)
            ForEach(catalog.onlinePresets) { presetRailRow($0) }
            railDivider
            railHeader(.local)
            ForEach(catalog.localPresets) { presetRailRow($0) }
            railDivider
            presetRailRow(catalog.customPreset)
        } detail: {
            rewriteConfigPanel(
                for: viewedPreset, config: cfg,
                isConfigured: viewModel.isRewriteConfiguredCached(for: viewedPreset.id, config: cfg)
            )
        }
    }

    private func presetRailRow(_ preset: RewritePreset) -> some View {
        railRow(
            preset.localizedShortTitle,
            selected: viewedPreset.id == preset.id,
            inUse: viewModel.settings.rewritePresetID == preset.id,
            ready: viewModel.isRewriteConfiguredCached(for: preset.id)
        ) { viewModel.enginesUI.viewedPresetID = preset.id }
    }

    private var effectCard: some View {
        let tier = viewModel.settings.rewriteIntensity
        let tone = viewModel.settings.rewriteToneStyle
        return SectionCard(padding: 0) {
            VStack(spacing: 0) {
                SettingRow(uiText("整理程度"), tier.summary) {
                    SegmentedPicker(RewriteIntensity.allCases, selection: tier, minWidth: 76, title: { $0.title }) {
                        viewModel.settings.rewriteIntensity = $0
                        viewModel.persistSettings()
                    }
                }
                SettingRowDivider()
                SettingRow(uiText("语气风格"), tone == .counseling
                    ? uiText("温和地表达感受和需要，尊重对方的节奏")
                    : uiText("只改口吻，不改事实和数字")) {
                    Menu {
                        ForEach(RewriteToneStyle.allCases) { style in
                            Button {
                                viewModel.settings.rewriteToneStyle = style
                                viewModel.persistSettings()
                            } label: {
                                if tone == style { Label(style.title, systemImage: "checkmark") } else { Text(style.title) }
                            }
                        }
                    } label: {
                        popupLabel(icon: tone.symbolName, iconColor: toneIconColor(tone), text: tone.title, minWidth: 150)
                    }
                    .menuStyle(.button)
                    .buttonStyle(.plain)
                    .menuIndicator(.hidden)
                    .fixedSize()
                }
                effectSample(tier: tier, tone: tone)
                    .padding(.horizontal, 16)
                    .padding(.bottom, 16)
            }
        }
    }

    /// Fixed examples, so the preview never calls a model.
    private func effectSample(tier: RewriteIntensity, tone: RewriteToneStyle) -> some View {
        let before = tone == .counseling
            ? uiText("嗯，你说你挺委屈的，就是想让我听你把话说完。")
            : uiText("嗯，明天下午两点，不对，三点开评审会，我觉得那个文档还得再改一下，然后我晚点发群里。")
        let after: String
        switch (tone, tier) {
        case (.counseling, .light): after = uiText("你说你挺委屈的，就是想让我听你把话说完。")
        case (.counseling, .natural): after = uiText("听起来，你心里挺委屈的，只是希望我能听你把话说完。")
        case (.counseling, .concise): after = uiText("你很委屈，只想让我听你说完。")
        case (_, .light): after = uiText("明天下午三点开评审会，我觉得文档还得再改一下，然后我晚点发群里。")
        case (_, .natural): after = uiText("明天下午三点开评审会。文档还需要再改一下，我晚点发到群里。")
        case (_, .concise): after = uiText("明天下午三点评审会；文档改完后发群。")
        }
        return Grid(alignment: .leadingFirstTextBaseline, horizontalSpacing: 12, verticalSpacing: 10) {
            SampleLine(uiText("原话"), before, strong: false)
            SampleLine(tier.title, after, strong: true)
            if let sample = tone.samplePreview {
                SampleLine(tone.shortTitle, sample, strong: false)
            }
        }
        .padding(13)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(QingYuTheme.surfaceSubtle))
    }

    private var moreCard: some View {
        let open = viewModel.enginesUI.moreOpen
        let wait = String(format: "%.1f", viewModel.settings.rewriteDirectTimeoutSeconds)
        let summary = [
            triggerSummary,
            uiText("最多等 \(wait) 秒"),
            viewModel.settings.rewriteStrictGuard ? uiText("防跑偏已开") : uiText("防跑偏未开")
        ].joined(separator: " · ")
        return SectionCard(padding: 0) {
            VStack(spacing: 0) {
                SettingRow(uiText("更多设置"), summary) {
                    plainButton(open ? uiText("收起") : uiText("展开")) { viewModel.enginesUI.moreOpen.toggle() }
                }
                if open {
                    SettingRowDivider()
                    SettingRow(uiText("自动触发"), uiText("代码和超过 1500 字的内容不触发")) { triggerMenu }
                    SettingRowDivider()
                    SettingRow(uiText("最多等待"), uiText("超时先用规则版，润色好后可一键替换")) { waitMenu }
                    SettingRowDivider()
                    SettingRow(uiText("防跑偏拦截"), uiText("数字、时间或否定词变化较大时，退回规则版")) {
                        Toggle("", isOn: Binding(
                            get: { viewModel.settings.rewriteStrictGuard },
                            set: { viewModel.settings.rewriteStrictGuard = $0; viewModel.persistSettings() }
                        ))
                        .labelsHidden()
                        .toggleStyle(QingYuSwitch())
                        .controlSize(.small)
                        .accessibilityLabel(uiText("防跑偏拦截"))
                    }
                    SettingRowDivider()
                    SettingRow(uiText("补充要求"), uiText("可选，最多 200 字")) { customInstructionField }
                }
            }
        }
    }

    private var customInstructionField: some View {
        let hasText = !viewModel.settings.rewriteCustomInstruction.isEmpty
        return TextField(
            uiText("例如：偏要点列表、保留英文原词…"),
            text: Binding(
                get: { viewModel.settings.rewriteCustomInstruction },
                set: { val in
                    viewModel.settings.rewriteCustomInstruction = String(val.prefix(200))
                    viewModel.persistSettings()
                }
            )
        )
        .textFieldStyle(.roundedBorder)
        .frame(minWidth: 220, idealWidth: 300, maxWidth: 340)
        .overlay(alignment: .trailing) {
            Button {
                viewModel.settings.rewriteCustomInstruction = ""
                viewModel.persistSettings()
            } label: {
                Image(systemName: "xmark.circle.fill")
                    .font(.system(size: 13))
                    .foregroundStyle(QingYuTheme.inkSecondary)
            }
            .buttonStyle(.plain)
            .padding(.trailing, 6)
            .accessibilityLabel(uiText("清空"))
            .opacity(hasText ? 1 : 0)
            .disabled(!hasText)
        }
    }

    private var triggerMenu: some View {
        let s = viewModel.settings
        return Menu {
            menuItem(uiText("全部（每句都润色）"), selected: s.rewriteTriggerMode == .always) {
                viewModel.settings.rewriteTriggerMode = .always
            }
            Divider()
            ForEach([40, 60, 100], id: \.self) { chars in
                menuItem(uiText("满 \(chars) 字触发"),
                         selected: s.rewriteTriggerMode == .chars && s.rewriteMinChars == chars) {
                    viewModel.settings.rewriteTriggerMode = .chars
                    viewModel.settings.rewriteMinChars = chars
                }
            }
            Divider()
            ForEach([10, 15], id: \.self) { secs in
                menuItem(uiText("满 \(secs) 秒语音触发"),
                         selected: s.rewriteTriggerMode == .duration && s.rewriteMinDurationSeconds == secs) {
                    viewModel.settings.rewriteTriggerMode = .duration
                    viewModel.settings.rewriteMinDurationSeconds = secs
                }
            }
        } label: {
            popupLabel(icon: nil, iconColor: QingYuTheme.inkSecondary, text: currentTriggerLabel, minWidth: 158)
        }
        .menuStyle(.button)
        .buttonStyle(.plain)
        .menuIndicator(.hidden)
        .fixedSize()
    }

    private var waitMenu: some View {
        let current = viewModel.settings.rewriteDirectTimeoutSeconds
        return Menu {
            ForEach([1.5, 2.5, 4.0], id: \.self) { sec in
                let text = String(format: "%.1f", sec)
                menuItem(abs(sec - 2.5) < 0.1 ? uiText("最多等 \(text) 秒（推荐）") : uiText("最多等 \(text) 秒"),
                         selected: abs(current - sec) < 0.1) {
                    viewModel.settings.rewriteDirectTimeoutSeconds = sec
                }
            }
        } label: {
            popupLabel(icon: nil, iconColor: QingYuTheme.inkSecondary,
                       text: uiText("最多等 \(String(format: "%.1f", current)) 秒"), minWidth: 118)
        }
        .menuStyle(.button)
        .buttonStyle(.plain)
        .menuIndicator(.hidden)
        .fixedSize()
    }

    private func menuItem(_ title: String, selected: Bool, action: @escaping () -> Void) -> some View {
        Button {
            action()
            viewModel.persistSettings()
        } label: {
            if selected { Label(title, systemImage: "checkmark") } else { Text(title) }
        }
    }

    private var triggerSummary: String {
        viewModel.settings.rewriteTriggerMode == .chars
            ? uiText("满 \(viewModel.settings.rewriteMinChars) 字触发") : currentTriggerLabel
    }

    private var currentTriggerLabel: String {
        switch viewModel.settings.rewriteTriggerMode {
        case .always:
            return uiText("全部（每句都润色）")
        case .chars:
            let chars = viewModel.settings.rewriteMinChars
            return uiText("满 \(chars) 字触发")
        case .duration:
            let secs = viewModel.settings.rewriteMinDurationSeconds
            return uiText("满 \(secs) 秒语音触发")
        }
    }

    private func toneIconColor(_ style: RewriteToneStyle) -> Color {
        switch style {
        case .none: return QingYuTheme.inkTertiary
        case .warm: return Color(red: 0.85, green: 0.45, blue: 0.14)
        case .counseling: return .teal
        case .poetic: return Color(red: 0.18, green: 0.56, blue: 0.40)
        case .cold: return Color(red: 0.22, green: 0.46, blue: 0.72)
        case .strict: return QingYuTheme.inkSecondary
        case .romantic: return Color(red: 0.82, green: 0.28, blue: 0.42)
        case .humorous: return Color(red: 0.76, green: 0.52, blue: 0.08)
        }
    }

    private func popupLabel(icon: String?, iconColor: Color, text: String, minWidth: CGFloat) -> some View {
        HStack(spacing: 6) {
            if let icon {
                Image(systemName: icon)
                    .font(.qingYu(.caption))
                    .foregroundStyle(iconColor)
            }
            Text(text)
                .font(.qingYu(.caption, weight: .medium))
                .foregroundStyle(QingYuTheme.ink)
                .lineLimit(1)
            Spacer(minLength: 8)
            Image(systemName: "chevron.up.chevron.down")
                .font(.system(size: 9.5, weight: .semibold))
                .foregroundStyle(QingYuTheme.inkSecondary)
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 6)
        .frame(minWidth: minWidth)
        .background(RoundedRectangle(cornerRadius: 8, style: .continuous).fill(QingYuTheme.surface))
        .overlay(RoundedRectangle(cornerRadius: 8, style: .continuous).strokeBorder(QingYuTheme.border, lineWidth: 1))
    }


    // MARK: Shared pieces

    private func splitPane<Rail: View, Detail: View>(
        @ViewBuilder rail: () -> Rail, @ViewBuilder detail: () -> Detail
    ) -> some View {
        HStack(alignment: .top, spacing: 0) {
            VStack(alignment: .leading, spacing: 2) { rail() }
                .padding(10)
                .frame(width: 216, alignment: .topLeading)
                .frame(maxHeight: .infinity, alignment: .topLeading)
                .background(QingYuTheme.surfaceSubtle)
            Rectangle().fill(QingYuTheme.border).frame(width: 1)
            VStack(alignment: .leading, spacing: 0) { detail() }
                .padding(20)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
                .background(QingYuTheme.surface)
        }
        .fixedSize(horizontal: false, vertical: true)
        .clipShape(RoundedRectangle(cornerRadius: QingYuTheme.cardRadius, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: QingYuTheme.cardRadius, style: .continuous)
                .strokeBorder(QingYuTheme.border, lineWidth: 1)
        )
    }

    /// Group title. Same icon and color as the local/online badge in the floating panel.
    private func railHeader(_ location: EngineLocation) -> some View {
        let local = location == .local
        return HStack(spacing: 6) {
            Group {
                Image(systemName: location.symbolName)
                    .font(.qingYu(.caption, weight: .medium))
                    .frame(width: 18)
                Text(local ? uiText("本机") : uiText("在线"))
                    .font(.qingYu(.action, weight: .bold))
            }
            .foregroundStyle(local ? QingYuTheme.success : QingYuTheme.warning)
            Spacer(minLength: 4)
            Text(local ? uiText("无需密钥") : uiText("需要密钥"))
                .font(.qingYu(.caption))
                .foregroundStyle(QingYuTheme.inkTertiary)
        }
        .lineLimit(1)
        .padding(.horizontal, 9)
        .frame(minHeight: 28)
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isHeader)
    }

    private var railDivider: some View {
        Rectangle().fill(QingYuTheme.border).frame(height: 1)
            .padding(.horizontal, 9).padding(.vertical, 7)
    }

    private func railRow(_ title: String, selected: Bool, inUse: Bool, ready: Bool,
                         action: @escaping () -> Void) -> some View {
        Button(action: action) {
            HStack(spacing: 7) {
                Text(title)
                    .font(.qingYu(.action, weight: selected ? .semibold : .medium))
                    .foregroundStyle(selected ? QingYuTheme.ink : QingYuTheme.inkSecondary)
                    .lineLimit(1)
                Spacer(minLength: 4)
                if inUse {
                    Text(uiText("使用中"))
                        .font(.qingYu(.caption, weight: .medium))
                        .foregroundStyle(QingYuTheme.success)
                } else if ready {
                    Text(uiText("已配置"))
                        .font(.qingYu(.caption))
                        .foregroundStyle(QingYuTheme.inkTertiary)
                }
            }
            // Lines up with the group title, past its icon.
            .padding(.leading, 33)
            .padding(.trailing, 9)
            .frame(maxWidth: .infinity, minHeight: 32, alignment: .leading)
            .background(
                RoundedRectangle(cornerRadius: 8, style: .continuous)
                    .fill(selected ? QingYuTheme.surface : Color.clear)
            )
            .overlay(
                RoundedRectangle(cornerRadius: 8, style: .continuous)
                    .strokeBorder(selected ? QingYuTheme.accentBorder : Color.clear, lineWidth: 1)
            )
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(selected ? .isSelected : [])
    }

    private func panelTitle(_ title: String) -> some View {
        Text(title)
            .font(.qingYu(.section, weight: .semibold))
            .foregroundStyle(QingYuTheme.ink)
    }

    private func iconTile(_ symbol: String) -> some View {
        Image(systemName: symbol)
            .font(.qingYu(.editor, weight: .semibold))
            .foregroundStyle(QingYuTheme.primaryInk)
            .frame(width: 40, height: 40)
            .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(QingYuTheme.primaryFill))
    }

    /// Filled-in fields prove nothing. Only a successful test makes the model ready.
    private func polishStatus(configured: Bool) -> some View {
        guard configured else { return statusLabel(uiText("待配置"), ok: false) }
        return switch viewModel.rewriteTestOutcome?.ok {
        case true?: statusLabel(uiText("已就绪"), ok: true)
        case false?: statusLabel(uiText("测试失败"), ok: false)
        case nil: statusLabel(uiText("已填写，未测试"), ok: nil)
        }
    }

    /// `nil` means not known yet.
    private func statusLabel(_ text: String, ok: Bool?) -> some View {
        Label(text, systemImage: ok.map { $0 ? "checkmark.circle.fill" : "exclamationmark.triangle.fill" } ?? "circle.dashed")
            .font(.qingYu(.action, weight: .medium))
            .foregroundStyle(ok.map { $0 ? QingYuTheme.success : QingYuTheme.warning } ?? QingYuTheme.inkSecondary)
            .lineLimit(1)
            .fixedSize()
    }

    private func plainButton(_ title: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(title)
                .font(.qingYu(.action, weight: .medium))
                .foregroundStyle(QingYuTheme.ink)
                .padding(.horizontal, 12)
                .padding(.vertical, 6)
                .background(RoundedRectangle(cornerRadius: 8, style: .continuous).fill(QingYuTheme.surface))
                .overlay(RoundedRectangle(cornerRadius: 8, style: .continuous).strokeBorder(QingYuTheme.borderStrong.opacity(0.7), lineWidth: 1))
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .fixedSize()
    }

    private func primaryButton(_ title: String, enabled: Bool, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(title)
                .font(.qingYu(.action, weight: .semibold))
                .foregroundStyle(enabled ? QingYuTheme.primaryInk : QingYuTheme.inkTertiary)
                .padding(.horizontal, 14)
                .padding(.vertical, 7)
                .background(RoundedRectangle(cornerRadius: 8, style: .continuous)
                    .fill(QingYuTheme.primary(enabled, else: QingYuTheme.accentSoft)))
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(!enabled)
        .fixedSize()
    }

    @ViewBuilder
    private func rewriteConfigPanel(for preset: RewritePreset, config cfg: RewriteProviderConfig, isConfigured: Bool) -> some View {
        let effectiveEP = viewModel.settings.effectiveRewriteEndpoint(for: preset.id, config: cfg)
        let isLocal = URL(string: effectiveEP).map(EngineEndpoint.loopback)
            ?? (preset.isLocal && cfg.endpoint.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
        let hasOwnKey = viewModel.hasConfiguredLLMSecret(for: preset.id)
        let active = viewModel.settings.rewritePresetID == preset.id
        VStack(alignment: .leading, spacing: 13) {
            HStack(spacing: 8) {
                panelTitle(preset.localizedTitle)
                Spacer()
                if let urlStr = preset.consoleURL, let url = URL(string: urlStr), let lbl = preset.localizedConsoleLabel {
                    Link(destination: url) {
                        Label(lbl, systemImage: "arrow.up.right.square")
                            .font(.qingYu(.caption, weight: .medium))
                            .foregroundStyle(QingYuTheme.accent)
                    }
                }
            }

            Text(preset.localizedSubtitle)
                .font(.qingYu(.caption))
                .foregroundStyle(QingYuTheme.inkSecondary)
                .fixedSize(horizontal: false, vertical: true)

            // Local probe
            if active, preset.probe != nil {
                HStack(spacing: 10) {
                    Button {
                        Task { await viewModel.probeLocalLLMModels(for: preset.id) }
                    } label: {
                        Label(
                            viewModel.isProbingLocalLLM ? uiText("探测中…") : uiText("探测本机服务"),
                            systemImage: "magnifyingglass"
                        )
                    }
                    .buttonStyle(.bordered)
                    .disabled(viewModel.isProbingLocalLLM)

                    if let probe = viewModel.localLLMProbeResult {
                        Text(probe.detail)
                            .font(.qingYu(.caption))
                            .foregroundStyle(probe.reachable ? QingYuTheme.success : QingYuTheme.warning)
                    }
                }
                if let probe = viewModel.localLLMProbeResult, !probe.models.isEmpty {
                    FlowLayout(spacing: 6, lineSpacing: 6) {
                        Text(uiText("已安装模型："))
                            .font(.qingYu(.caption))
                            .foregroundStyle(QingYuTheme.inkTertiary)
                        ForEach(probe.models, id: \.self) { m in
                            quickChip(m) {
                                viewModel.updateRewriteConfig(for: preset.id) { $0.model = m }
                            }
                        }
                    }
                }
            }

            // Model field + suggested chips
            labeledField(uiText("模型名"), text: Binding(
                get: { cfg.model },
                set: { val in viewModel.updateRewriteConfig(for: preset.id) { $0.model = val } }
            ))
            if !preset.suggestedModels.isEmpty {
                FlowLayout(spacing: 6, lineSpacing: 6) {
                    Text(uiText("常用模型："))
                        .font(.qingYu(.caption))
                        .foregroundStyle(QingYuTheme.inkTertiary)
                    ForEach(preset.suggestedModels, id: \.self) { m in
                        quickChip(m) {
                            viewModel.updateRewriteConfig(for: preset.id) { $0.model = m }
                        }
                    }
                }
            }
            if let note = preset.localizedModelNote, !note.isEmpty {
                HStack(alignment: .top, spacing: 6) {
                    Image(systemName: "info.circle")
                        .font(.qingYu(.caption))
                        .foregroundStyle(QingYuTheme.accent)
                        .padding(.top, 1.5)
                    Text(note)
                        .font(.qingYu(.caption))
                        .foregroundStyle(QingYuTheme.inkSecondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 7)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(
                    RoundedRectangle(cornerRadius: 8, style: .continuous)
                        .fill(QingYuTheme.surface.opacity(0.72))
                )
                .overlay(
                    RoundedRectangle(cornerRadius: 8, style: .continuous)
                        .strokeBorder(QingYuTheme.border, lineWidth: 1)
                )
            }

            // Credentials for online / non-loopback custom
            if !isLocal {
                let canReuse = viewModel.settings.canReuseSpeechKey(for: preset.id, config: cfg)
                if canReuse, let asrMode = preset.reusableASR {
                    let asrHasKey = viewModel.pipeline.resolveCredentials(for: asrMode, metadataOnly: true).hasPrimary
                    Toggle(
                        asrHasKey
                            ? uiText("复用已保存的 \(asrMode.shortTitle) 语音识别 Key（已检测到）")
                            : uiText("复用已保存的 \(asrMode.shortTitle) 语音识别 Key（暂未配置）"),
                        isOn: Binding(
                            get: { cfg.reuseASRKey },
                            set: { val in viewModel.updateRewriteConfig(for: preset.id) { $0.reuseASRKey = val } }
                        )
                    )
                    .font(.qingYu(.action, weight: .medium))
                }

                if !(cfg.reuseASRKey && canReuse) {
                    if cfg.credentialMode == .environment {
                        labeledField(uiText("API Key 环境变量名"), text: Binding(
                            get: { cfg.apiKeyEnvVar },
                            set: { val in viewModel.updateRewriteConfig(for: preset.id) { $0.apiKeyEnvVar = val } }
                        ))
                    } else {
                        secretRow(
                            label: "API Key",
                            placeholder: hasOwnKey ? uiText("已保存，输入可替换") : uiText("粘贴 \(preset.localizedShortTitle) API Key"),
                            isSaved: hasOwnKey,
                            draft: $llmKeyDraft,
                            onSave: {
                                if viewModel.saveLLMSecret(llmKeyDraft, for: preset.id) {
                                    llmKeyDraft = ""
                                }
                            },
                            onClear: {
                                llmKeyDraft = ""
                                viewModel.clearLLMSecret(for: preset.id)
                            }
                        )
                    }
                }
            }

            // Endpoint + advanced
            if preset.id == "custom" {
                labeledField(uiText("Chat Completions 接口地址"), text: Binding(
                    get: { cfg.endpoint },
                    set: { val in viewModel.updateRewriteConfig(for: preset.id) { $0.endpoint = val } }
                ))
            }

            DisclosureGroup(uiText("高级参数"), isExpanded: $showRewriteAdvanced) {
                VStack(alignment: .leading, spacing: 8) {
                    if !isLocal, !(cfg.reuseASRKey && preset.reusableASR != nil) {
                        HStack(spacing: 10) {
                            Text(uiText("密钥存放方式"))
                                .font(.qingYu(.action, weight: .medium))
                                .foregroundStyle(QingYuTheme.inkSecondary)
                            Picker("", selection: Binding(
                                get: { cfg.credentialMode },
                                set: { newMode in
                                    llmKeyDraft = ""
                                    viewModel.updateRewriteConfig(for: preset.id) { $0.credentialMode = newMode }
                                    viewModel.refreshLLMSecretPresence(for: preset.id)
                                }
                            )) {
                                ForEach(CredentialStorageMode.allCases) { m in
                                    Text(m.title).tag(m)
                                }
                            }
                            .pickerStyle(.segmented)
                            .labelsHidden()
                            .frame(maxWidth: 344)
                            Spacer()
                        }
                    }
                    if preset.id != "custom" {
                        labeledField(uiText("Chat Completions 接口地址"), text: Binding(
                            get: { cfg.endpoint },
                            set: { val in viewModel.updateRewriteConfig(for: preset.id) { $0.endpoint = val } }
                        ))
                    }
                    labeledField(uiText("额外请求体 JSON（可选，例如 {\"top_p\": 0.9}）"), text: Binding(
                        get: { cfg.extraBodyJSON },
                        set: { val in viewModel.updateRewriteConfig(for: preset.id) { $0.extraBodyJSON = val } }
                    ))
                    Toggle(uiText("关闭深度思考（推荐，响应更快）"), isOn: Binding(
                        get: { cfg.disableThinking },
                        set: { val in viewModel.updateRewriteConfig(for: preset.id) { $0.disableThinking = val } }
                    ))
                    .font(.qingYu(.action))
                    Button(uiText("恢复当前预设默认")) {
                        viewModel.updateRewriteConfig(for: preset.id) { $0 = preset.defaultConfig }
                    }
                    .font(.qingYu(.caption, weight: .medium))
                    .buttonStyle(.bordered)
                }
                .padding(.top, 6)
            }
            .font(.qingYu(.action, weight: .medium))
            .foregroundStyle(QingYuTheme.inkSecondary)

            // Test connection with real ~100-char spoken sample
            HStack(spacing: 12) {
                if active {
                    primaryButton(viewModel.isTestingRewrite ? uiText("试跑中…") : uiText("测试连接"),
                                  enabled: !viewModel.isTestingRewrite && isConfigured) {
                        Task { await viewModel.testRewriteConnection() }
                    }
                } else {
                    // Local servers are detected after switching, so they can be chosen before a model is known.
                    primaryButton(uiText("切换到\(preset.localizedShortTitle)"), enabled: isConfigured || preset.isLocal) {
                        viewModel.selectRewritePreset(preset.id)
                    }
                    if !isConfigured && !preset.isLocal {
                        Text(uiText("保存密钥后可切换，现在仍使用\(viewModel.settings.activeRewritePreset.localizedShortTitle)"))
                            .font(.qingYu(.caption))
                            .foregroundStyle(QingYuTheme.inkTertiary)
                    }
                }

                if active, let outcome = viewModel.rewriteTestOutcome {
                    let okLabel: String = {
                        if outcome.model.isEmpty {
                            return uiText("成功 · \(outcome.latencyMs) ms")
                        }
                        return uiText("成功 · \(outcome.model) · \(outcome.latencyMs) ms")
                    }()
                    Text(outcome.ok ? okLabel : (outcome.errorMessage ?? uiText("测试失败")))
                        .font(.qingYu(.caption, weight: .semibold))
                        .foregroundStyle(
                            outcome.ok
                                ? (outcome.qualityNote == nil ? QingYuTheme.success : QingYuTheme.warning)
                                : QingYuTheme.danger
                        )
                        .lineLimit(2)
                }
            }

            if active, let outcome = viewModel.rewriteTestOutcome, outcome.ok {
                let cleanPass = outcome.qualityNote == nil
                VStack(alignment: .leading, spacing: 6) {
                    HStack(spacing: 6) {
                        Image(systemName: cleanPass ? "checkmark.circle.fill" : "exclamationmark.triangle.fill")
                            .foregroundStyle(cleanPass ? QingYuTheme.success : QingYuTheme.warning)
                        Text(cleanPass
                             ? uiText("最近试跑通过 · \(outcome.latencyMs) ms")
                             : uiText("连接成功，但结果会被退回规则版（\(outcome.qualityNote ?? "")）"))
                            .font(.qingYu(.caption, weight: .semibold))
                            .foregroundStyle(cleanPass ? QingYuTheme.success : QingYuTheme.warning)
                            .fixedSize(horizontal: false, vertical: true)
                        Spacer()
                        Text(outcome.toneStyle == .none
                             ? outcome.intensity.title
                             : "\(outcome.intensity.title) · \(outcome.toneStyle.shortTitle)")
                            .font(.qingYu(.caption))
                            .foregroundStyle(QingYuTheme.inkTertiary)
                            .fixedSize(horizontal: true, vertical: false)
                    }
                    if outcome.thinkingDetected {
                        Text(uiText("提示：检测到模型仍返回了思考内容，建议在高级参数中核对关思考字段。"))
                            .font(.qingYu(.caption))
                            .foregroundStyle(QingYuTheme.warning)
                    }
                    if outcome.thinkingPatchDropped {
                        Text(uiText("提示：该接口拒绝了默认关思考参数，已自动去掉并记住。"))
                            .font(.qingYu(.caption))
                            .foregroundStyle(QingYuTheme.inkSecondary)
                    }
                    Text(uiText("示例原文：\(outcome.sampleInput)"))
                        .font(.qingYu(.caption))
                        .foregroundStyle(QingYuTheme.inkTertiary)
                    Text(uiText("润色结果：\(outcome.sampleOutput)"))
                        .font(.qingYu(.note))
                        .foregroundStyle(QingYuTheme.ink)
                        .textSelection(.enabled)
                }
                .padding(10)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(RoundedRectangle(cornerRadius: 8, style: .continuous).fill(cleanPass ? QingYuTheme.successSoft.opacity(0.6) : QingYuTheme.surface))
                .overlay(RoundedRectangle(cornerRadius: 8, style: .continuous).strokeBorder(cleanPass ? QingYuTheme.successBorder : QingYuTheme.border, lineWidth: 1))
            }
        }
    }

    private func labeledField(_ label: String, text: Binding<String>) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(label).font(.qingYu(.note, weight: .medium)).foregroundStyle(QingYuTheme.inkSecondary)
            TextField("", text: text).textFieldStyle(.roundedBorder)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

/// Hint in an empty key field, the same on the engines page and in the setup guide.
func keyPlaceholder(for mode: ASREngineMode, auth: VolcengineAuthMode) -> String {
    switch mode {
    case .volcengineDoubao where auth == .appKeyPair: uiText("粘贴 Access Token")
    case .openAICompatibleCloud: uiText("粘贴 API Key")
    default: uiText("粘贴 \(mode.shortTitle) API Key")
    }
}
