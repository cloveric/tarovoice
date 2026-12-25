import SwiftUI
import QingYuCore

enum LocalSetup {
    static let modelURL = URL(string: "https://huggingface.co/Qwen/Qwen3-ASR-0.6B/tree/main")!
    static let guideURL = URL(string: "https://github.com/cloveric/tarovoice/blob/main/docs/LOCAL_ASR.md")!
    static let xasrModelURL = URL(string: "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-x-asr-480ms-streaming-zipformer-transducer-zh-en-punct-int8-2026-06-05.tar.bz2")!
    static let xasrGuideURL = URL(string: "#x-asr", relativeTo: guideURL)!.absoluteURL
    static var xasrPrompt: String {
        uiText("请按 \(xasrGuideURL.absoluteString) 配置本机 X-ASR 中英流式识别，先复用，默认 18414，冲突先告知，按需常驻，合成音验收。")
    }
    static let senseVoiceModelURL = URL(string: "https://huggingface.co/csukuangfj/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-2024-07-17/tree/2365baeacb507f821a0c8120fcee3d484dba7a07")!
    static let senseVoiceGuideURL = URL(string: "#sensevoice", relativeTo: guideURL)!.absoluteURL
    static var senseVoicePrompt: String {
        uiText("请按 \(senseVoiceGuideURL.absoluteString) 配置本机 SenseVoice，先复用，默认 18413，冲突先告知，按需常驻，合成音验收。")
    }
    static let paraformerModelURL = URL(string: "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-paraformer-zh-small-2024-03-09.tar.bz2")!
    static let paraformerGuideURL = URL(string: "#paraformer", relativeTo: guideURL)!.absoluteURL
    static var paraformerPrompt: String {
        uiText("请按 \(paraformerGuideURL.absoluteString) 配置本机 Paraformer，先复用，默认 18415，冲突先告知，按需常驻，合成音验收。")
    }
    static var prompt: String { uiText("请按 \(guideURL.absoluteString) 配置本机千问，先复用，冲突先告知，合成音验收。") }
}

struct LocalSetupView: View {
    @ObservedObject var viewModel: AppViewModel
    var compact = false
    @State private var copied: Bool?

    private var health: EngineHealth { viewModel.engineHealth }
    private var agent: LocalAgentStatus { viewModel.localAgent }
    private var install: LocalASRInstallation { viewModel.installation }
    private var standard: Bool { LocalQwenASRClient.isDefaultAddress(viewModel.settings.localQwenURL) }
    private var xasr: Bool { LocalQwenASRClient.isXASRAddress(viewModel.settings.localQwenURL) }
    private var paraformer: Bool { LocalQwenASRClient.isParaformerAddress(viewModel.settings.localQwenURL) }
    private var dedicatedName: String? { LocalQwenASRClient.dedicatedName(viewModel.settings.localQwenURL) }
    private var dedicated: Bool { dedicatedName != nil }
    private var guide: URL {
        viewModel.usesXASR ? LocalSetup.xasrGuideURL : viewModel.usesParaformer ? LocalSetup.paraformerGuideURL : viewModel.usesSenseVoice ? LocalSetup.senseVoiceGuideURL : LocalSetup.guideURL
    }
    private var modelURL: URL { xasr ? LocalSetup.xasrModelURL : paraformer ? LocalSetup.paraformerModelURL : dedicated ? LocalSetup.senseVoiceModelURL : LocalSetup.modelURL }
    private var setupPrompt: String { viewModel.usesXASR ? LocalSetup.xasrPrompt : viewModel.usesParaformer ? LocalSetup.paraformerPrompt : viewModel.usesSenseVoice ? LocalSetup.senseVoicePrompt : LocalSetup.prompt }
    private var showDedicatedSetup: Bool {
        dedicated && (offline || health.localState == .failed || health.localState == .conflict)
    }
    private var offline: Bool { health.localState == .offline }
    private var ready: Bool { health.isHealthy && health.location == .local }
    private var offerAgent: Bool { standard && agent == .off && offline && install.complete }
    private var needsSetup: Bool { standard && offline && !agent.registered && !offerAgent }
    private var warning: Bool {
        health.localState?.hasConflict == true || health.localState == .failed || viewModel.agentMessage != nil
    }

    private var title: String {
        if ready && health.localState == .residentWithConflict { return uiText("端口冲突，已切换到清语常驻") }
        if ready, let name = viewModel.localASRLabel { return uiText("\(name) 已就绪") }
        if offline, let name = dedicatedName { return uiText("设置本机 \(name)") }
        if health.localState == nil, let name = dedicatedName { return uiText("正在检测 \(name)") }
        if ready { return health.localState == .resident ? uiText("本机千问常驻中") : uiText("本机千问已就绪") }
        if agent == .approval && standard { return uiText("允许清语在后台运行") }
        if offline && standard {
            if agent == .enabled { return uiText("等待常驻服务连接") }
            if offerAgent { return uiText("本机千问已安装") }
            if install.model != nil { return uiText("已找到千问模型") }
            return uiText("设置本机千问")
        }
        return health.localState == nil ? uiText("正在检测本机千问") : health.title
    }

    private var description: String {
        if dedicated && health.localState == nil { return viewModel.settings.localQwenURL }
        if ready || warning || (!offline && health.localState != nil) || !standard { return health.detail }
        return uiText("Qwen3-ASR-0.6B · 语音在这台 Mac 上识别")
    }

    private var hint: String {
        if dedicated && offline { return uiText("把提示词发给本机 AI 助手，或按指南启动服务。") }
        if let message = viewModel.agentMessage { return message }
        if ready {
            if health.localState == .residentWithConflict { return uiText("原有程序仍在运行，无需更改它的设置。") }
            if health.localState == .resident { return uiText("登录后自动启动，退出清语也能保持运行。") }
            return standard && agent == .enabled ? uiText("优先使用已有服务，清语常驻待命。") : uiText("正在复用已有服务，无需重复安装。")
        }
        if agent == .approval && standard { return uiText("在「登录项与扩展」中允许清语在后台运行。") }
        if health.localState == .conflict { return uiText("可在「识别与润色」更改地址。清语不会停止已有服务。") }
        if health.localState == .failed { return uiText("请按安装指南检查，完成后点「重新检测」。") }
        if !offline { return "" }
        if !standard { return uiText("请检查自定义地址，或在「识别与润色」恢复默认地址。") }
        if agent == .enabled { return uiText("正在自动检测。若长时间未连接，请检查运行环境和登录项。") }
        if offerAgent { return uiText("开启后随登录启动，退出清语仍可使用。随时可以关闭。") }
        if agent == .unavailable { return uiText("按指南启动本机服务，或请 AI 助手代为配置。") }
        if install.model != nil { return uiText("还需配置运行环境。把提示词交给 AI 助手，已有模型可复用。") }
        if install.python != nil { return uiText("运行环境已找到。请选择模型文件夹，或按指南下载模型。") }
        return uiText("可请 AI 助手帮你配置，也可以按指南安装。完成后自动检测。")
    }

    private var selection: Binding<String> {
        Binding(
            get: { xasr ? LocalQwenASRClient.xasrAddress : paraformer ? LocalQwenASRClient.paraformerAddress : dedicated ? LocalQwenASRClient.senseVoiceAddress : LocalQwenASRClient.sharedAddress },
            set: { address in
                // AppKit may deliver a segmented selection while SwiftUI is updating this view.
                let previous = viewModel.settings.localQwenURL
                guard address != previous else { return }
                Task { @MainActor in
                    guard viewModel.settings.asrMode == .localQwenHTTP,
                          viewModel.settings.localQwenURL == previous else { return }
                    viewModel.settings.localQwenURL = address
                    viewModel.persistSettings()
                    await viewModel.refreshEngineHealth()
                }
            }
        )
    }

    /// Every local model but Qwen reads better after AI polish, so its card says so.
    private func modelOption(_ name: String, _ note: String, address: String, label: String, advisesPolish: Bool = true) -> some View {
        let selected = selection.wrappedValue == address
        let advice = advisesPolish ? uiText("建议开润色") : nil
        return Button {
            if !selected { selection.wrappedValue = address }
        } label: {
            VStack(spacing: 5) {
                Text(name)
                    .font(.qingYu(.body, weight: .semibold))
                    .foregroundStyle(selected ? QingYuTheme.accent : QingYuTheme.ink)
                Text(note)
                    .font(.qingYu(.caption))
                    .foregroundStyle(QingYuTheme.inkTertiary)
                if let advice {
                    Text(advice)
                        .font(.qingYu(.caption))
                        .foregroundStyle(QingYuTheme.accent)
                }
            }
            .lineLimit(1)
            .minimumScaleFactor(0.85)
            .padding(.horizontal, 6)
            .frame(maxWidth: .infinity, minHeight: 94)
            .background(selected ? QingYuTheme.accentSoft : QingYuTheme.surfaceSubtle,
                        in: RoundedRectangle(cornerRadius: 12, style: .continuous))
            .overlay {
                if selected {
                    // Whole points only. On a standard display 1.5 leaves dark notches where the corners meet the sides.
                    RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(QingYuTheme.accentBorder, lineWidth: 1)
                }
            }
            .overlay(alignment: .topTrailing) {
                if selected {
                    Image(systemName: "checkmark.circle.fill")
                        .font(.system(size: 15, weight: .semibold))
                        .foregroundStyle(QingYuTheme.accent).padding(6)
                }
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
        .accessibilityHint(advice ?? "")
        .accessibilityAddTraits(selected ? .isSelected : [])
    }

    @ViewBuilder private var modelPicker: some View {
        let shared = standard && viewModel.localASRLabel != nil
        let sharedLabel = shared ? uiText("共享服务 · 8412") : "Qwen3-ASR"
        if compact {
            HStack(spacing: 10) {
                modelOption("SenseVoice", uiText("轻量快速"), address: LocalQwenASRClient.senseVoiceAddress,
                            label: uiText("SenseVoice · 轻量"))
                modelOption("Paraformer", uiText("省内存"), address: LocalQwenASRClient.paraformerAddress,
                            label: uiText("Paraformer · 省内存"))
                modelOption("X-ASR", uiText("中英流式"), address: LocalQwenASRClient.xasrAddress,
                            label: uiText("X-ASR · 流式"))
                modelOption(shared ? uiText("共享服务") : "Qwen3-ASR", shared ? "8412" : uiText("多语言"),
                            address: LocalQwenASRClient.sharedAddress, label: sharedLabel, advisesPolish: false)
            }
        } else {
            Picker(uiText("本机识别"), selection: selection) {
                // Names only. Four labels with notes are wider than the welcome card in English and Japanese.
                Text("SenseVoice").tag(LocalQwenASRClient.senseVoiceAddress)
                Text("Paraformer").tag(LocalQwenASRClient.paraformerAddress)
                Text("X-ASR").tag(LocalQwenASRClient.xasrAddress)
                Text(sharedLabel).tag(LocalQwenASRClient.sharedAddress)
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .controlSize(.large)
            .frame(maxWidth: 490)
        }
    }

    var body: some View {
        VStack(alignment: compact ? .leading : .center, spacing: compact ? 16 : 12) {
            if standard || dedicated { modelPicker }
            if viewModel.canPreviewXASR {
                let enabled = Binding(
                    get: { viewModel.settings.xasrInlinePreview },
                    set: { viewModel.settings.xasrInlinePreview = $0; viewModel.persistSettings() }
                )
                let preview = uiText("在输入框实时预览")
                let note = compact || viewModel.settings.aiPolishEnabled
                    ? uiText("中英混说 · 边说边识别，暂不支持日语。")
                    : uiText("中英混说 · 边说边识别，暂不支持日语。建议开启 AI 润色。")
                let help = uiText("结束时才写入定稿。无法定位光标时，在录音浮窗预览。")
                if compact {
                    SettingSwitch(preview, note, isOn: enabled)
                        .padding(.horizontal, -12).padding(.vertical, -6).help(help)
                } else {
                    Toggle(preview, isOn: enabled)
                        .toggleStyle(.switch)
                        .accessibilityLabel(preview)
                        .font(.qingYu(.action, weight: .medium))
                        .fixedSize().help(help)
                }
                if enabled.wrappedValue && health.isHealthy && !health.supportsXASRPreview {
                    Link(uiText("请更新本机 X-ASR 服务以启用预览"), destination: LocalSetup.xasrGuideURL)
                        .font(.qingYu(.note))
                }
                if !compact {
                    Text(note)
                        .font(.qingYu(.note, weight: .medium))
                        .foregroundStyle(QingYuTheme.inkSecondary)
                        .multilineTextAlignment(.center)
                        .fixedSize(horizontal: false, vertical: true)
                }
            } else if (viewModel.usesSenseVoice || viewModel.usesParaformer) && !viewModel.settings.aiPolishEnabled && !warning && (!compact || !offline || paraformer) {
                let tip = viewModel.usesParaformer
                    ? uiText("出字快、省内存，以中文为主。不加标点，强烈建议开启 AI 润色。")
                    : uiText("SenseVoice 出字快，建议开启 AI 润色，帮助纠错和断句。")
                if compact {
                    Button { viewModel.enginesUI.page = .polish } label: {
                        HStack(spacing: 10) {
                            Image(systemName: "sparkles")
                            Text(tip).fixedSize(horizontal: false, vertical: true)
                            Spacer(minLength: 0)
                            Image(systemName: "chevron.right").imageScale(.small)
                        }
                        .font(.qingYu(.action))
                        .foregroundStyle(QingYuTheme.accent)
                        .frame(minHeight: 32)
                        .contentShape(Rectangle())
                    }.buttonStyle(.plain).accessibilityLabel(tip)
                } else {
                    Text(tip).font(.qingYu(.note)).foregroundStyle(QingYuTheme.inkSecondary)
                        .multilineTextAlignment(.center)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            if compact && ready && !warning {
                Divider()
                LocalServiceHeader(expanded: $viewModel.enginesUI.localServiceOpen,
                                   summary: health.localState == .resident ? uiText("清语常驻中") : uiText("使用已有服务"))
                if viewModel.enginesUI.localServiceOpen { quietBody }
            } else {
                setupBody
                if compact { LocalServiceHeader(expanded: $viewModel.enginesUI.localServiceOpen) }
            }
        }
        .onChange(of: viewModel.settings.localQwenURL) { copied = nil }
        .task(id: viewModel.settings.localQwenURL) {
            guard viewModel.systemHooksEnabled else { return }
            while !Task.isCancelled && viewModel.settings.asrMode == .localQwenHTTP {
                let interval = ready ? 15 : 3
                do { try await Task.sleep(for: .seconds(interval)) } catch { return }
                guard !Task.isCancelled, viewModel.settings.asrMode == .localQwenHTTP else { return }
                if !viewModel.isCheckingHealth && !viewModel.changingAgent { await viewModel.refreshEngineHealth() }
            }
        }
    }

    @ViewBuilder private var setupLinks: some View {
        Link(uiText("安装指南"), destination: guide)
        if ready && viewModel.localASRLabel != nil {
            Button(copied == true ? uiText("已复制提示词") : uiText("复制安装提示词")) {
                copied = viewModel.copyText(setupPrompt)
            }
            .buttonStyle(.plain)
            .help(setupPrompt)
        }
    }

    private var setupBody: some View {
        VStack(spacing: compact ? 12 : 15) {
            VStack(spacing: 7) {
                Text(title).font(.qingYu(compact ? .editor : .title, weight: .bold))
                Text(description)
                    .font(.qingYu(.action))
                    .foregroundStyle(warning ? QingYuTheme.warning : QingYuTheme.inkSecondary)
            }
            if !hint.isEmpty {
                HStack(spacing: 7) {
                    if ready || warning {
                        Image(systemName: warning ? "exclamationmark.triangle.fill" : "checkmark.circle.fill")
                    }
                    Text(hint).lineSpacing(3)
                }
                .font(.qingYu(.body, weight: ready ? .medium : .regular))
                .foregroundStyle(warning ? QingYuTheme.warning : ready ? QingYuTheme.success : QingYuTheme.inkSecondary)
            }
            if needsSetup || showDedicatedSetup {
                HStack(spacing: 12) {
                    Button {
                        copied = viewModel.copyText(setupPrompt)
                    } label: {
                        action(copied == true ? uiText("已复制提示词") : uiText("复制安装提示词"),
                               copied == true ? "checkmark" : "doc.on.doc")
                    }
                    .help(setupPrompt)
                    if dedicated || install.model == nil {
                        Link(destination: modelURL) { action(uiText("模型下载页"), "arrow.up.right", secondary: true) }
                            .help(modelURL.absoluteString)
                    }
                }
                if copied == false { Text(setupPrompt).textSelection(.enabled).font(.qingYu(.note)) }
            } else if offerAgent {
                Button { Task { await viewModel.changeLocalAgent(enable: true) } } label: {
                    action(viewModel.changingAgent ? uiText("正在检测…") : uiText("开启常驻"), "power")
                }.disabled(viewModel.changingAgent)
            } else if standard && agent == .approval {
                Button { viewModel.openLoginItems() } label: { action(uiText("前往登录项"), "arrow.up.right") }
            }
            HStack(spacing: 20) {
                setupLinks
                if (needsSetup || offerAgent) && agent != .unavailable {
                    Button(uiText("选择模型文件夹")) { viewModel.chooseLocalModel() }
                }
                if standard && agent.registered {
                    Button(uiText("关闭清语常驻")) { Task { await viewModel.changeLocalAgent(enable: false) } }
                        .disabled(viewModel.changingAgent)
                }
                if !compact {
                    Button {
                        viewModel.agentMessage = nil
                        Task { await viewModel.refreshEngineHealth() }
                    } label: {
                        Label(viewModel.isCheckingHealth ? uiText("检测中…") : uiText("重新检测"), systemImage: "arrow.clockwise")
                            .frame(minHeight: 30).contentShape(Rectangle())
                    }
                }
            }
            .font(.qingYu(.action, weight: .medium))
            .foregroundStyle(QingYuTheme.accent)
        }
        .multilineTextAlignment(.center)
        .fixedSize(horizontal: false, vertical: true)
        .buttonStyle(.plain)
        .foregroundStyle(QingYuTheme.ink)
    }

    private var quietBody: some View {
        VStack(alignment: .leading, spacing: 10) {
            if standard && agent.registered {
                Text(hint).font(.qingYu(.action)).foregroundStyle(QingYuTheme.inkSecondary)
            }
            Text(health.detail)
                .font(.qingYu(.caption))
                .foregroundStyle(QingYuTheme.inkTertiary)
                .textSelection(.enabled)
            FlowLayout(spacing: 18) {
                setupLinks
                if standard && agent.registered {
                    Button(uiText("关闭清语常驻")) { Task { await viewModel.changeLocalAgent(enable: false) } }
                        .disabled(viewModel.changingAgent)
                        .buttonStyle(.plain)
                }
            }
            .font(.qingYu(.action, weight: .medium))
            .foregroundStyle(QingYuTheme.accent)
        }
    }

    private func action(_ text: String, _ icon: String, secondary: Bool = false) -> some View {
        Label(text, systemImage: icon)
            .font(.qingYu(.action, weight: .semibold))
            .frame(maxWidth: .infinity, minHeight: 46)
            .foregroundStyle(secondary ? QingYuTheme.accent : QingYuTheme.primaryInk)
            .background(QingYuTheme.primary(!secondary, else: QingYuTheme.accentSoft), in: RoundedRectangle(cornerRadius: 13))
            .contentShape(Rectangle())
    }
}

/// The address editor is kept outside this header so a health update can't interrupt typing.
struct LocalServiceHeader: View {
    @Binding var expanded: Bool
    var summary: String? = nil

    var body: some View {
        let title = summary == nil ? uiText("服务地址") : uiText("服务与安装")
        Button { expanded.toggle() } label: {
            HStack(spacing: 10) {
                Image(systemName: "slider.horizontal.3")
                Text(title).fontWeight(.medium)
                Spacer(minLength: 0)
                if let summary {
                    Text(summary).font(.qingYu(.caption)).foregroundStyle(QingYuTheme.inkTertiary)
                }
                Image(systemName: expanded ? "chevron.down" : "chevron.right").imageScale(.small)
            }
            .font(.qingYu(.action))
            .foregroundStyle(QingYuTheme.inkSecondary)
            .frame(minHeight: 32)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(title)
        .accessibilityValue(summary ?? "")
        .accessibilityHint(expanded ? uiText("收起") : uiText("展开"))
    }
}

/// A local illustration that follows the current palette without remote assets.
struct VoiceIllustration: View {
    let symbol: String

    var body: some View {
        if QingYuTheme.isPearl {
            PearlView(radius: 40, y: 50, still: true, reach: 1.2).frame(height: 118).accessibilityHidden(true)
        } else {
            ribbon
        }
    }

    private var ribbon: some View {
        let flame = QingYuTheme.birdFlame
        let accent = QingYuTheme.accent
        return ZStack {
            Canvas { context, size in
                let middle = CGPoint(x: size.width / 2, y: size.height / 2)
                for direction: CGFloat in [-1, 1] {
                    for i in 0..<19 {
                        let t = CGFloat(i) / 18
                        let x = middle.x + direction * (60 + t * (middle.x - 72))
                        let envelope: CGFloat = 0.65 + 0.34 * cos(t * 11)
                        let oscillation: CGFloat = 0.64 + 0.36 * sin(t * 35)
                        let magnitude = (1 - t) * envelope * oscillation
                        let h = max(4, magnitude * 64)
                        let rect = CGRect(x: x - 2, y: middle.y - h / 2, width: 4, height: h)
                        context.fill(Path(roundedRect: rect, cornerRadius: 2),
                                     with: .color((i < 10 ? flame : accent).opacity(0.92 - 0.68 * Double(t))))
                    }
                }
            }
            Circle().fill(flame.opacity(0.055)).frame(width: 116, height: 116)
            Circle().stroke(flame.opacity(0.15)).frame(width: 96, height: 96)
            Image(systemName: symbol)
                .font(.system(size: 32, weight: .medium))
                .foregroundStyle(flame).frame(width: 76, height: 76)
                .background(LinearGradient(colors: [flame.opacity(0.17), flame.opacity(0.06)],
                                           startPoint: .top, endPoint: .bottom), in: Circle())
        }
        .frame(height: 118)
        .accessibilityHidden(true)
    }
}
