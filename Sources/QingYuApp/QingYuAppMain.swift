import SwiftUI
import AppKit
import QingYuCore
import AVFoundation

/// Brings the main window back when the Dock icon is clicked.
@MainActor
final class QingYuAppDelegate: NSObject, NSApplicationDelegate {
    weak var viewModel: AppViewModel?

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows: Bool) -> Bool {
        // Left to the default, a closed main window stays closed. When it is still open,
        // this only brings it to the front.
        guard let reopen = viewModel?.reopenMainWindow else { return true }
        reopen()
        return false
    }
}

@main
struct QingYuAppMain: App {
    @NSApplicationDelegateAdaptor private var appDelegate: QingYuAppDelegate
    @StateObject private var viewModel = AppViewModel()
    @AppStorage("automaticallyCheckForUpdates") private var automaticUpdates = true

    init() {
        let args = CommandLine.arguments
        #if !MAC_APP_STORE
        if args.dropFirst().first == "--local-asr-agent" { LocalASRService.runAgent() }
        if args.dropFirst().first == "--local-asr-status" {
            let status = LocalASRService.status()
            print("QingYu local agent: \(status)")
            exit(status == .unavailable ? 1 : 0)
        }
        #endif
        if let idx = args.firstIndex(of: "--render-icon"), idx + 1 < args.count {
            let outDir = args[idx + 1]
            let ok = MainActor.assumeIsolated { () -> Bool in
                let app = NSApplication.shared
                app.setActivationPolicy(.prohibited)
                return PreviewSnapshotRenderer.renderIconSet(to: outDir)
            }
            Foundation.exit(ok ? 0 : 1)
        }
        if let idx = args.firstIndex(where: { ["--render-previews", "--render-homepage"].contains($0) }), idx + 1 < args.count {
            let previewLanguage = args.firstIndex(of: "--language").flatMap { index in
                args.indices.contains(index + 1) ? InterfaceLanguage(rawValue: args[index + 1]) : nil
            }
            (previewLanguage ?? .chinese).activate()
            let outDir = args[idx + 1]
            let ok = MainActor.assumeIsolated { () -> Bool in
                let app = NSApplication.shared
                app.setActivationPolicy(.prohibited)
                PearlPose.still = true
                return args[idx] == "--render-homepage" ? PreviewSnapshotRenderer.renderHomepage(to: outDir)
                    : PreviewSnapshotRenderer.render(to: outDir)
            }
            Foundation.exit(ok ? 0 : 1)
        }
        InterfaceLanguage.saved().activate()
    }

    var body: some Scene {
        Window(uiText("清语输入法"), id: "main") {
            MainWindowView(viewModel: viewModel)
                .modifier(UpdatePrompt(viewModel: viewModel))
                .environment(\.locale, viewModel.interfaceLanguage.locale)
                .onAppear { appDelegate.viewModel = viewModel }
        }
        .windowStyle(.hiddenTitleBar)
        .defaultSize(width: 1220, height: 808)
        .windowResizability(.contentMinSize)
        .commands {
            CommandGroup(after: .appInfo) {
                Button(AppViewModel.updatesViaStore ? uiText("在 App Store 检查更新…") : uiText("检查更新…")) {
                    if !AppViewModel.updatesViaStore { viewModel.reopenMainWindow?() }
                    Task { await viewModel.checkForUpdates(manual: true) }
                }
                .disabled(viewModel.checkingForUpdates)
                if !AppViewModel.updatesViaStore {
                    Toggle(uiText("自动检查 GitHub 新版本"), isOn: $automaticUpdates)
                }
            }
        }

        MenuBarExtra {
            QuickPanel(viewModel: viewModel)
                .environment(\.locale, viewModel.interfaceLanguage.locale)
        } label: {
            Image(systemName: viewModel.recorder.isRecording ? "waveform.circle.fill" : "bird.fill")
        }
        .menuBarExtraStyle(.window)
    }
}

/// Reports itself as key so that switches and buttons draw in their active colours off screen.
private final class PreviewWindow: NSWindow {
    override var isKeyWindow: Bool { true }
    override var isMainWindow: Bool { true }
    /// Draws text at the size of the saved image, also when the Mac only has a standard display.
    override var backingScaleFactor: CGFloat { 2 }
    /// Keeps titled windows off screen too.
    override func constrainFrameRect(_ frameRect: NSRect, to screen: NSScreen?) -> NSRect { frameRect }
    #if !MAC_APP_STORE
    /// Colors the window buttons, which otherwise look inactive in the screenshots.
    @objc(_hasKeyAppearance) func hasKeyAppearance() -> Bool { true }
    #endif
}

@MainActor
private enum PreviewSnapshotRenderer {
    /// Every colour by day and at night: the first page, the panel, the theme page and what is on the desktop.
    private static func renderLooks(to dir: URL, data: URL) -> Bool {
        let raw = uiText("嗯，产品评审会定在明天上午。不对，是明天下午三点半。我会提前把 A P I 文档发到群里。")
        func model(_ palette: AppPalette, _ colour: PearlColour, _ setup: (AppViewModel) -> Void = { _ in }) -> AppViewModel {
            let vm = AppViewModel(dataDirectory: data.appendingPathComponent(UUID().uuidString), enableSystemHooks: false, secretStore: InMemorySecretStore())
            vm.engineHealth = EngineHealth(isHealthy: true, location: .local, title: uiText("本机已就绪"), detail: "Qwen3-ASR-0.6B · 127.0.0.1:8412", latencyMs: 2)
            vm.micPermission = .authorized
            vm.accessibilityTrusted = true
            vm.homeText = ChineseFormatter.format(rawText: raw, scene: .general, settings: vm.settings, entries: vm.entries).primaryText
            setup(vm)
            vm.settings.palette = palette
            vm.settings.pearl = colour
            vm.persistSettings()
            return vm
        }
        func window(_ name: String, _ vm: AppViewModel, _ size: NSSize = NSSize(width: 1180, height: 800), dark: Bool = false) -> Bool {
            saveMainWindow(vm, width: size.width, height: size.height, dark: dark, to: dir.appendingPathComponent("look-\(name).png"))
        }
        func desktop(_ name: String, _ size: NSSize, dark: Bool, @ViewBuilder _ content: () -> some View) -> Bool {
            let sky = dark ? [Color(red: 0.10, green: 0.12, blue: 0.22), Color(red: 0.12, green: 0.20, blue: 0.28)] : [Color(red: 0.70, green: 0.80, blue: 0.90), Color(red: 0.92, green: 0.86, blue: 0.84)]
            let view = content().frame(width: size.width, height: size.height).background(LinearGradient(colors: sky, startPoint: .topLeading, endPoint: .bottomTrailing))
            return saveOffscreenWindow(view, size: size, dark: dark, to: dir.appendingPathComponent("look-\(name).png"))
        }
        for colour in PearlColour.allCases {
            for dark in [false, true] {
                let tail = colour.rawValue + (dark ? "-dark" : "")
                guard window("home-\(tail)", model(.pearl, colour), dark: dark) else { return false }
                let vm = model(.pearl, colour) { $0.settings.dictationTranslation = .english; $0.settings.aiPolishEnabled = true; $0.settings.rewriteToneStyle = .warm }
                guard desktop("desktop-\(tail)", NSSize(width: 860, height: 640), dark: dark, {
                    HStack(spacing: 30) {
                        QuickPanel(viewModel: vm, floating: true)
                        VStack(spacing: 14) {
                            ForEach(RecordingLook.allCases) { look in
                                PearlRecording(look: look, voice: .listening, title: uiText("正在听"), elapsed: 3.4, action: look == .bar ? .translateInStyle(.english, .warm) : nil, location: .local, done: {}, cancel: {})
                                PearlRecording(look: look, voice: .working, title: uiText("识别中…"), location: .cloud, cancel: {})
                            }
                            FloatingLauncher(viewModel: vm)
                        }
                    }
                }) else { return false }
            }
        }
        for dark in [false, true] {
            let tail = dark ? "-dark" : ""
            for section in [NavSection.theme, .shortcuts, .engines, .modes, .permissions, .history] {
                guard window("page-\(section.rawValue)\(tail)", model(.pearl, dark ? .sea : .dawn) { $0.selectedSection = section }, NSSize(width: 1180, height: section == .theme ? 1180 : 800), dark: dark) else { return false }
            }
        }
        guard window("smallest", model(.pearl, .jade), NSSize(width: 1040, height: 640)),
              window("smallest-theme", model(.pearl, .violet) { $0.selectedSection = .theme }, NSSize(width: 1040, height: 1180)) else { return false }
        for palette in AppPalette.allCases where palette != .pearl {
            guard window("home-\(palette.rawValue)", model(palette, .dawn)) else { return false }
        }
        return window("theme-monoWarmGray", model(.monoWarmGray, .dawn) { $0.selectedSection = .theme })
    }

    static func render(to directory: String) -> Bool {
        let dirURL = URL(fileURLWithPath: directory, isDirectory: true)
        try? FileManager.default.createDirectory(at: dirURL, withIntermediateDirectories: true)

        let tempData = FileManager.default.temporaryDirectory
            .appendingPathComponent("qingyu-preview-\(UUID().uuidString)", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: tempData) }

        QingYuTheme.currentPalette = .pearl
        guard renderLooks(to: dirURL, data: tempData.appendingPathComponent("looks", isDirectory: true)) else { return false }
        QingYuTheme.currentPalette = .pearl
        QingYuTheme.pearl = .dawn
        let store = LexiconStore(dataDirectory: tempData)

        // Synthetic text for the screenshots only. Always show the real formatter's output.
        let raw = uiText("嗯，产品评审会定在明天上午。不对，是明天下午三点半。我会提前把 A P I 文档发到群里。")
        let out = ChineseFormatter.format(rawText: raw, scene: .general, settings: store.settings, entries: store.entries)
        let assoc = ChineseFormatter.predictAssociations(for: out.primaryText, rules: store.associations, entries: store.entries, history: [], limit: 4)
        let session = CandidateSession(
            rawText: raw,
            editedText: out.primaryText,
            primaryStyle: out.primaryStyle,
            asrLatencyMs: 637,
            polishLatencyMs: 4,
            scene: .general,
            activeAppName: uiText("微信"),
            activeBundleID: "com.tencent.xinWeChat",
            target: FocusTarget(pid: 100, bundleID: "com.tencent.xinWeChat", appName: uiText("微信")),
            isPrivateApp: false,
            candidates: out.candidates,
            edits: out.edits,
            diffSegments: out.diffSegments,
            appliedReplacements: out.appliedReplacements,
            corrections: out.corrections,
            associations: assoc,
            asrEngineLabel: uiText("本机 Qwen3-ASR 0.6B"),
            engineLocation: .local
        )

        // Consistent homophone + enumeration sample for drawer comparison
        let rawEnum = uiText("第一，按住快捷键就能开始说话。第二，日常沟通还需要一层清亮的上下文润色。第三，本地完成识别更安心。")
        let outEnum = ChineseFormatter.format(rawText: rawEnum, scene: .notes, settings: store.settings, entries: store.entries)
        let enumSession = CandidateSession(
            rawText: rawEnum,
            editedText: outEnum.primaryText,
            primaryStyle: outEnum.primaryStyle,
            asrLatencyMs: 1120,
            polishLatencyMs: 3,
            scene: .notes,
            activeAppName: uiText("备忘录"),
            candidates: outEnum.candidates,
            edits: outEnum.edits,
            diffSegments: outEnum.diffSegments,
            appliedReplacements: outEnum.appliedReplacements,
            corrections: outEnum.corrections,
            associations: [],
            asrEngineLabel: uiText("本机 Qwen3-ASR 0.6B"),
            engineLocation: .local
        )

        let hudLight = makeHUDShowcase(session: session, enumSession: enumSession, dark: false)
        let hudDark = makeHUDShowcase(session: session, enumSession: enumSession, dark: true)

        let vmSandbox = AppViewModel(dataDirectory: tempData, enableSystemHooks: false)
        vmSandbox.engineHealth = EngineHealth(isHealthy: true, location: .local, title: uiText("本机已就绪"), detail: "Qwen3-ASR-0.6B · 127.0.0.1:8412", latencyMs: 2)
        vmSandbox.hudMode = .candidates(session)

        let vmLex = AppViewModel(dataDirectory: tempData.appendingPathComponent("dictionary"), enableSystemHooks: false)
        if InterfaceLanguage.active.resolved() != .chinese {
            // Keep the dictionary screenshot independent of the default Chinese vocabulary.
            vmLex.entries = vmLex.entries.filter { entry in
                entry.category == .tech && ([entry.term, entry.note] + entry.aliases)
                    .allSatisfy { $0.allSatisfy(\.isASCII) }
            }
            vmLex.store.replaceEntries(vmLex.entries)
        }
        vmLex.engineHealth = vmSandbox.engineHealth
        vmLex.selectedSection = .lexicon
        vmLex.selectedLexiconID = vmLex.entries.dropFirst(2).first?.id
        vmLex.lexiconUndoStack.append(LexiconUndoItem(label: uiText("新增「清语测试」"), previousEntries: vmLex.entries))

        guard saveOffscreenWindow(ProjectInvitationBanner(open: {}, dismiss: {})
            .padding(24).frame(width: 810, height: 130).background(QingYuTheme.canvas),
            size: NSSize(width: 810, height: 130), dark: false,
            to: dirURL.appendingPathComponent("project-invitation.png")) else { return false }
        let r1 = saveOffscreenWindow(hudLight, size: NSSize(width: 1190, height: 1140), dark: false, to: dirURL.appendingPathComponent("v03-hud-light.png"))
        let r2 = saveOffscreenWindow(hudDark, size: NSSize(width: 1190, height: 1140), dark: true, to: dirURL.appendingPathComponent("v03-hud-dark.png"))
        let r3 = saveMainWindow(vmSandbox, width: 1180, height: 800, to: dirURL.appendingPathComponent("v03-home-light.png"))
        vmSandbox.activeDrawer = .changes
        let editView = FloatingHUDView(viewModel: vmSandbox)
            .frame(width: 620, height: 480).background(QingYuTheme.sidebar)
        guard saveOffscreenWindow(editView, size: NSSize(width: 620, height: 480), dark: false,
                                  to: dirURL.appendingPathComponent("edit.png")) else { return false }
        vmSandbox.activeDrawer = nil
        let r4 = saveMainWindow(vmLex, width: 1180, height: 740, to: dirURL.appendingPathComponent("v03-lexicon-light.png"))

        // Automatic learning: something remembered, something only the owner can decide, and the one-line notice.
        AppViewModel.installCommonWords()
        let vmLearn = AppViewModel(dataDirectory: tempData.appendingPathComponent("learning"), enableSystemHooks: false)
        vmLearn.engineHealth = vmSandbox.engineHealth
        vmLearn.selectedSection = .lexicon
        var odd = LexiconEntry(term: "WorkBuddy", category: .custom, aliases: ["Telegram"])
        odd.historyAliases = ["Telegram"]
        vmLearn.store.upsertEntry(odd)
        vmLearn.store.replaceEntries([odd] + vmLearn.store.entries.filter { $0.term != odd.term })
        let learned = vmLearn.store.learn([
            EditPair(from: "terroberg", to: "TaroBird", certain: true), EditPair(from: "gutuup", to: "GitHub", certain: true),
            EditPair(from: "云栖录", to: "云栖木", certain: true), EditPair(from: "boat", to: "Bot", certain: false)
        ])
        vmLearn.syncFromStore()
        if let words = CommonWords.shared {
            vmLearn.doubts = LexiconDoubt.find(entries: vmLearn.store.entries, history: [], learned: vmLearn.store.learned, words: words)
        }
        guard saveMainWindow(vmLearn, width: 1180, height: 800, to: dirURL.appendingPathComponent("lexicon-learning.png")),
              saveMainWindow(vmLearn, width: 1180, height: 800, dark: true, to: dirURL.appendingPathComponent("lexicon-learning-dark.png"))
        else { return false }
        guard let firstLearned = learned.first else { return false }
        let notices = VStack(spacing: 14) {
            ForEach(0..<3, id: \.self) { i in
                LearningNoticeCapsule(notice: [
                    LearningNotice(kind: .learned(Array(learned.prefix(1)))),
                    LearningNotice(kind: .learned(learned)),
                    LearningNotice(kind: .forgotten(firstLearned))
                ][i], onAction: {}, onClose: {})
            }
        }
        .padding(24).frame(width: 460, height: 220).background(QingYuTheme.canvas)
        guard saveOffscreenWindow(notices, size: NSSize(width: 460, height: 220), dark: false,
                                  to: dirURL.appendingPathComponent("learning-notice.png")) else { return false }

        // Multi-provider EnginesView (empty key field, zero secrets, Aliyun Qwen selected)
        let vmEngines = AppViewModel(dataDirectory: tempData, enableSystemHooks: false)
        vmEngines.settings.asrMode = .aliyunQwen
        vmEngines.store.settings = vmEngines.settings
        vmEngines.engineHealth = EngineHealth(isHealthy: false, location: .cloud, title: uiText("外发已锁定"), detail: uiText("请开启「允许向阿里千问上传音频」"))
        vmEngines.selectedSection = .engines
        let r5 = saveMainWindow(vmEngines, width: 1180, height: 800, to: dirURL.appendingPathComponent("v03-engines-light.png"))

        // Settings pages that open in more than one state, with an in-memory demo key.
        let demoSecrets = InMemorySecretStore()
        for id in ["googleGemini", "deepseek"] {
            try? demoSecrets.saveLLM("demo", presetID: id, storage: .keychain)
        }
        func settingsShot(_ name: String, section: NavSection, dark: Bool = false, height: CGFloat = 808,
                          _ setup: (AppViewModel) -> Void = { _ in }) -> Bool {
            let vm = AppViewModel(dataDirectory: tempData.appendingPathComponent(name), enableSystemHooks: false,
                                  secretStore: demoSecrets)
            vm.settings.asrMode = .localQwenHTTP
            vm.settings.rewritePresetID = "deepseek"
            vm.engineHealth = vmSandbox.engineHealth
            vm.micPermission = .authorized
            vm.accessibilityTrusted = true
            vm.refreshAllLLMSecretPresence()
            vm.selectedSection = section
            setup(vm)
            return saveMainWindow(vm, width: 1220, height: height, dark: dark,
                                  to: dirURL.appendingPathComponent(name + ".png"))
        }
        func showPolish(_ vm: AppViewModel) {
            vm.settings.aiPolishEnabled = true
            vm.enginesUI.page = .polish
        }
        guard settingsShot("engines-browse", section: .engines, { $0.enginesUI.viewedASR = .aliyunQwen }),
              settingsShot("engines-polish", section: .engines, showPolish),
              settingsShot("engines-polish-dark", section: .engines, dark: true, showPolish),
              settingsShot("engines-counseling", section: .engines, {
                  showPolish($0)
                  $0.settings.rewriteToneStyle = .counseling
                  $0.enginesUI.modelPickerOpen = false
              }),
              settingsShot("engines-polish-off", section: .engines, { $0.enginesUI.page = .polish }),
              settingsShot("engines-polish-model", section: .engines, {
                  showPolish($0)
                  $0.enginesUI.viewedPresetID = "googleGemini"
              }),
              settingsShot("engines-polish-more", section: .engines, height: 900, {
                  showPolish($0)
                  $0.settings.rewriteToneStyle = .warm
                  $0.enginesUI.modelPickerOpen = false
                  $0.enginesUI.moreOpen = true
              }),
              settingsShot("modes", section: .modes),
              settingsShot("lexicon", section: .lexicon),
              settingsShot("modes-dark", section: .modes, dark: true),
              settingsShot("modes-chat", section: .modes, height: 880, {
                  $0.settings.defaultScene = .chat
                  $0.settings.punctuationStyle = .spaced
                  $0.settings.autoApplyHighRiskEdits = true
              }),
              settingsShot("permissions", section: .permissions, height: 1000),
              settingsShot("shortcuts", section: .shortcuts, height: 1000),
              settingsShot("home-translation", section: .home, {
                  $0.settings.setHotkey(.init(key: 163, modifiers: 0, hold: true), for: .translate(.english))
              }),
              settingsShot("shortcuts-added", section: .shortcuts, height: 1100, {
                  $0.settings.setHotkey(.init(key: 49, modifiers: 2, hold: false), for: .translate(.english))
                  $0.settings.setHotkey(.init(key: 50, modifiers: 2, hold: false), for: .translate(.japanese))
                  $0.settings.setHotkey(.init(key: 51, modifiers: 2, hold: true), for: .style(.warm))
                  $0.settings.setHotkey(.init(key: 52, modifiers: 2, hold: false), for: .style(.strict))
                  $0.settings.setHotkey(.init(key: 163, modifiers: 0, hold: true), for: .translateInStyle(.english, .warm))
                  $0.settings.setHotkey(.init(key: 53, modifiers: 2, hold: false), for: .translateInStyle(.japanese, .strict))
              }),
              settingsShot("shortcuts-unready", section: .shortcuts, height: 1100, {
                  $0.settings.rewritePresetID = "qwen"
                  $0.settings.setHotkey(.init(key: 49, modifiers: 2, hold: false), for: .translate(.english))
                  $0.beginHotkeyCapture(for: .action(.style(.poetic)))
              }),
              actionShot(store: store, dark: false, to: dirURL),
              actionShot(store: store, dark: true, to: dirURL) else { return false }

        // 3-step beginner-friendly OnboardingView framed on warm-stone surface
        let vmOnboard = AppViewModel(dataDirectory: tempData, enableSystemHooks: false)
        // The public onboarding images should not reflect the host's actual permission state.
        vmOnboard.micPermission = .notDetermined
        vmOnboard.accessibilityTrusted = false
        vmOnboard.settings.asrMode = .aliyunQwen
        vmOnboard.store.settings = vmOnboard.settings
        let onboardView = ZStack {
            Color(red: 0.91, green: 0.89, blue: 0.87)
            OnboardingView(viewModel: vmOnboard, initialStep: 0)
                .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
                .overlay(RoundedRectangle(cornerRadius: 16, style: .continuous).strokeBorder(Color.black.opacity(0.08), lineWidth: 1))
                .shadow(color: Color.black.opacity(0.14), radius: 22, y: 10)
        }
        .frame(width: 944, height: 722)
        let r6 = saveOffscreenWindow(onboardView, size: NSSize(width: 944, height: 722), dark: false, to: dirURL.appendingPathComponent("v03-onboarding-light.png"))

        let onboardStep2 = ZStack {
            Color(red: 0.91, green: 0.89, blue: 0.87)
            OnboardingView(viewModel: vmOnboard, initialStep: 1)
                .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
                .overlay(RoundedRectangle(cornerRadius: 16, style: .continuous).strokeBorder(Color.black.opacity(0.08), lineWidth: 1))
                .shadow(color: Color.black.opacity(0.14), radius: 22, y: 10)
        }
        .frame(width: 944, height: 722)
        let step2OK = saveOffscreenWindow(onboardStep2, size: NSSize(width: 944, height: 722), dark: false, to: dirURL.appendingPathComponent("v03-onboarding-step2.png"))

        vmOnboard.settings.asrMode = .localQwenHTTP
        vmOnboard.store.settings = vmOnboard.settings
        vmOnboard.engineHealth = EngineHealth(isHealthy: false, title: uiText("服务未启动"), detail: uiText("请启动本机服务"), localState: .offline)
        func localWelcome(_ name: String, dark: Bool = false) -> Bool {
            let sheet = OnboardingView(viewModel: vmOnboard, initialStep: 0)
                .clipShape(RoundedRectangle(cornerRadius: 20, style: .continuous))
                .shadow(color: .black.opacity(0.16), radius: 20, y: 6)
                .frame(width: 944, height: 722)
                .background(dark ? Color.black : QingYuTheme.sidebar)
            return saveOffscreenWindow(sheet, size: NSSize(width: 944, height: 722), dark: dark,
                                       to: dirURL.appendingPathComponent(name + ".png"))
        }
        guard localWelcome("welcome-local") else { return false }
        guard localWelcome("welcome-dark", dark: true) else { return false }
        vmOnboard.installation = LocalASRInstallation(python: tempData, model: tempData)
        guard localWelcome("welcome-installed") else { return false }
        vmOnboard.engineHealth = EngineHealth(isHealthy: false, title: uiText("端口冲突"),
            detail: uiText("8412 已被其他服务占用或接口不兼容，请检查本机服务地址。"), localState: .conflict)
        guard localWelcome("welcome-conflict") else { return false }
        vmOnboard.localAgent = .enabled
        vmOnboard.engineHealth = EngineHealth(isHealthy: true, title: uiText("清语常驻中"),
            detail: "Qwen3-ASR-0.6B · 127.0.0.1:18412", localState: .resident)
        guard localWelcome("welcome-resident") else { return false }
        vmOnboard.localAgent = .off
        vmOnboard.engineHealth = vmSandbox.engineHealth
        guard localWelcome("welcome-ready") else { return false }
        vmOnboard.engineHealth = EngineHealth(isHealthy: true, title: uiText("共用 TaroBird"),
            detail: "TaroBird · Qwen3-ASR · 127.0.0.1:8412", localState: .shared)
        guard localWelcome("welcome-tarobird") else { return false }
        vmOnboard.selectedSection = .engines
        guard saveMainWindow(vmOnboard, width: 1220, height: 808,
                             to: dirURL.appendingPathComponent("engines-tarobird.png")) else { return false }

        vmOnboard.settings.localQwenURL = LocalQwenASRClient.xasrAddress
        vmOnboard.engineHealth = EngineHealth(isHealthy: false, title: uiText("服务未启动"),
            detail: uiText("未连接到 \("127.0.0.1:18414")"), localState: .offline)
        guard localWelcome("welcome-xasr-setup") else { return false }
        vmOnboard.engineHealth = EngineHealth(isHealthy: true, title: uiText("本机已就绪"),
            detail: "X-ASR-zh-en-480ms-int8 · 127.0.0.1:18414", localState: .shared)
        vmOnboard.engineHealth.isXASR = true
        vmOnboard.engineHealth.supportsXASRPreview = true
        guard saveMainWindow(vmOnboard, width: 1220, height: 808,
                             to: dirURL.appendingPathComponent("engines-xasr.png")) else { return false }

        vmOnboard.settings.localQwenURL = LocalQwenASRClient.paraformerAddress
        vmOnboard.engineHealth = EngineHealth(isHealthy: false, title: uiText("服务未启动"),
            detail: uiText("未连接到 \("127.0.0.1:18415")"), localState: .offline)
        guard localWelcome("welcome-paraformer-setup"),
              saveMainWindow(vmOnboard, width: 1220, height: 808,
                             to: dirURL.appendingPathComponent("engines-paraformer-setup.png")) else { return false }
        vmOnboard.engineHealth = EngineHealth(isHealthy: true, title: uiText("本机已就绪"),
            detail: "Paraformer-zh-small-int8 · 127.0.0.1:18415", localState: .shared)
        vmOnboard.engineHealth.isParaformer = true
        guard saveMainWindow(vmOnboard, width: 1220, height: 808,
                             to: dirURL.appendingPathComponent("engines-paraformer.png")) else { return false }

        vmOnboard.settings.localQwenURL = LocalQwenASRClient.senseVoiceAddress
        vmOnboard.engineHealth = EngineHealth(isHealthy: false, title: uiText("服务未启动"),
            detail: uiText("未连接到 \("127.0.0.1:18413")"), localState: .offline)
        guard localWelcome("welcome-sensevoice-setup"),
              saveMainWindow(vmOnboard, width: 1220, height: 808,
                             to: dirURL.appendingPathComponent("engines-sensevoice-setup.png")) else { return false }
        vmOnboard.engineHealth = EngineHealth(isHealthy: true, title: uiText("本机已就绪"),
            detail: "SenseVoiceSmall-int8 · 127.0.0.1:18413", localState: .shared)
        vmOnboard.engineHealth.isSenseVoice = true
        guard localWelcome("welcome-sensevoice"),
              saveMainWindow(vmOnboard, width: 1220, height: 808,
                             to: dirURL.appendingPathComponent("engines-sensevoice.png")) else { return false }

        vmOnboard.settings.aiPolishEnabled = true
        guard saveMainWindow(vmOnboard, width: 1220, height: 808,
                             to: dirURL.appendingPathComponent("engines-local-ready.png")) else { return false }
        vmOnboard.enginesUI.localServiceOpen = true
        guard saveMainWindow(vmOnboard, width: 1040, height: 808, dark: true,
                             to: dirURL.appendingPathComponent("engines-local-service.png")) else { return false }
        vmOnboard.enginesUI.localServiceOpen = false
        vmOnboard.settings.aiPolishEnabled = false

        // Standalone transparent HUD card & recording capsule for README hero banner compositing
        let heroHUD = CompactCandidateHUD(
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
        .fixedSize()
        .padding(44)
        .frame(width: 630, height: 400, alignment: .center)
        let r7 = saveOffscreenWindow(heroHUD, size: NSSize(width: 630, height: 400), dark: true, transparent: true, to: dirURL.appendingPathComponent("v03-hero-hud-dark.png"))
        let r8 = saveOffscreenWindow(heroHUD, size: NSSize(width: 630, height: 400), dark: false, transparent: true, to: dirURL.appendingPathComponent("v03-hero-hud-light.png"))

        let heroCapsule = RecordingCapsuleView(
            appName: uiText("微信"),
            scene: .chat,
            location: .local,
            elapsed: 2.8,
            levels: [0.18, 0.34, 0.56, 0.82, 0.64, 0.92, 0.88, 0.58, 0.42, 0.78, 0.90, 0.60, 0.36, 0.52, 0.74, 0.50, 0.28, 0.22],
            onStop: {},
            onCancel: {}
        )
        .fixedSize()
        .padding(44)
        .frame(width: 660, height: 156, alignment: .center)
        let r9 = saveOffscreenWindow(heroCapsule, size: NSSize(width: 660, height: 156), dark: false, transparent: true, to: dirURL.appendingPathComponent("v03-hero-capsule-light.png"))

        // Render only synthetic, in-memory examples, with no system hooks.
        let vmPanel = AppViewModel(dataDirectory: tempData, enableSystemHooks: false)
        vmPanel.engineHealth = vmSandbox.engineHealth
        vmPanel.history = [uiText("明天下午三点半开产品评审会。"), uiText("记得带上相机和备用电池。"), uiText("周末一起去海边看日出吧。")].map {
            HistoryRecord(activeAppName: uiText("备忘录"), scene: .notes, rawText: $0, finalText: $0,
                          selectedStyle: session.primaryStyle, asrEngineLabel: uiText("本机千问"), asrLatencyMs: 637)
        }
        vmPanel.setLauncher(.compact)
        func panels(_ dark: Bool, name: String? = nil) -> Bool {
            // Check the same desktop root while it changes state, without ordering a panel on screen.
            let host = NSHostingView(rootView: FloatingHUDView(viewModel: vmPanel, isDesktop: true))
            func measure(_ state: LauncherState) -> NSSize {
                vmPanel.setLauncher(state)
                RunLoop.main.run(until: Date().addingTimeInterval(0.04))
                host.layoutSubtreeIfNeeded()
                return host.fittingSize
            }
            let compact = measure(.compact)
            let expanded = measure(.expanded)
            let collapsed = measure(.compact)
            guard compact.width > 130, compact.height >= 54, compact == collapsed,
                  expanded.width >= 358, expanded.width <= 660,
                  expanded.height > 300, expanded.height <= 600 else {
                print("浮标尺寸异常", compact, expanded, collapsed)
                return false
            }
            let panelView = HStack(spacing: 52) {
                VStack(spacing: 24) {
                    FloatingLauncher(viewModel: vmPanel)
                    QuickPanel(viewModel: vmPanel, floating: true)
                }
                QuickPanel(viewModel: vmPanel)
                    .background(RoundedRectangle(cornerRadius: 20).fill(QingYuTheme.hudBackground)
                        .shadow(color: .black.opacity(0.12), radius: 12, y: 5))
            }
            .frame(width: 960, height: 760)
            .background(QingYuTheme.sidebar)
            return saveOffscreenWindow(panelView, size: NSSize(width: 960, height: 760), dark: dark,
                to: dirURL.appendingPathComponent("panels-\(name ?? (dark ? "dark" : "light")).png"))
        }
        guard panels(false), panels(true) else { return false }
        let everyday = vmPanel.settings
        vmPanel.settings.dictationTranslation = .english
        vmPanel.settings.aiPolishEnabled = true
        vmPanel.settings.rewriteToneStyle = .warm
        guard panels(false, name: "translating") else { return false }
        vmPanel.settings = everyday
        for vm in [vmSandbox, vmLex, vmEngines] {
            guard saveMainWindow(vm, width: 1280, height: 800,
                  to: dirURL.appendingPathComponent("store-draft-\(vm.selectedSection.rawValue).png")) else { return false }
        }
        guard settingsShot("engines-counseling-dark", section: .engines, dark: true, height: 860, {
            showPolish($0)
            $0.settings.rewriteToneStyle = .counseling
            $0.enginesUI.modelPickerOpen = false
        }) else { return false }
        vmPanel.selectedSection = .history
        let sample: (raw: String, sent: String, revised: String)
        switch InterfaceLanguage.active.resolved() {
        case .english: sample = ("Send the notes to AGY.", "Send the notes to HY.", "Send the notes to AGY.")
        case .japanese: sample = ("AGY に議事録を送ります。", "HY に議事録を送ります。", "AGY に議事録を送ります。")
        default: sample = ("请用 AGY 做时机测试。", "请用 HY 做时机测试。", "请用 AGY 做实机测试。")
        }
        let example = HistoryRecord(activeAppName: uiText("备忘录"), scene: .general,
            rawText: sample.raw, finalText: sample.sent,
            selectedStyle: .polished, asrEngineLabel: "Qwen3-ASR", asrLatencyMs: 530)
        for dark in [false, true] {
            let filename = dark ? "history-revision-dark.png" : "history-revision.png"
            guard saveOffscreenWindow(HistoryRevisionView(viewModel: vmPanel, record: example,
                draft: sample.revised), size: NSSize(width: 560, height: 490),
                dark: dark, to: dirURL.appendingPathComponent(filename)) else { return false }
        }
        for vm in [vmSandbox, vmLex, vmEngines, vmPanel] {
            guard saveMainWindow(vm, width: 1040, height: 650, dark: vm === vmSandbox,
                  to: dirURL.appendingPathComponent("small-\(vm.selectedSection.rawValue).png")) else { return false }
        }
        for section in [NavSection.shortcuts, .modes, .theme, .permissions] {
            vmPanel.selectedSection = section
            guard saveMainWindow(vmPanel, width: 1040, height: 640,
                  to: dirURL.appendingPathComponent("small-\(section.rawValue).png")) else { return false }
        }
        vmSandbox.activeDrawer = .changes
        let drawer = FloatingHUDView(viewModel: vmSandbox)
            .frame(width: 690, height: 550).background(QingYuTheme.sidebar)
        guard saveOffscreenWindow(drawer, size: NSSize(width: 690, height: 550), dark: true,
              to: dirURL.appendingPathComponent("drawer-dark.png")) else { return false }
        return r1 && r2 && r3 && r4 && r5 && r6 && step2OK && r7 && r8 && r9
    }

    /// The homepage images, each in light and dark. A `windows.png` or `windows-dark.png` in the directory adds the
    /// two-platform one. `live` and `live-dark` get the frames of the moving banner.
    static func renderHomepage(to directory: String) -> Bool {
        let dirURL = URL(fileURLWithPath: directory, isDirectory: true)
        for folder in ["pages", "tints"] {
            try? FileManager.default.createDirectory(at: dirURL.appendingPathComponent(folder), withIntermediateDirectories: true)
        }
        let tempData = FileManager.default.temporaryDirectory
            .appendingPathComponent("qingyu-readme-\(UUID().uuidString)", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: tempData) }

        func model(_ name: String, sense: Bool = false) -> AppViewModel {
            let secrets = InMemorySecretStore()
            try? secrets.saveLLM("example", presetID: "deepseek", storage: .keychain)
            let vm = AppViewModel(dataDirectory: tempData.appendingPathComponent(name), enableSystemHooks: false, secretStore: secrets)
            vm.settings.rewritePresetID = "deepseek"
            vm.settings.aiPolishEnabled = true
            vm.refreshActiveRewriteSecret()
            vm.micPermission = .authorized
            vm.accessibilityTrusted = true
            vm.settings.asrMode = .localQwenHTTP
            if sense { vm.settings.localQwenURL = LocalQwenASRClient.senseVoiceAddress }
            vm.engineHealth = EngineHealth(isHealthy: true, location: .local, title: uiText("本机已就绪"),
                detail: sense ? "SenseVoiceSmall-int8 · 127.0.0.1:18413" : "Qwen3-ASR-0.6B · 127.0.0.1:8412",
                latencyMs: 2, localState: .shared)
            vm.engineHealth.isSenseVoice = sense
            return vm
        }

        let samples = [readmeText("下午和 design team 过一下 onboarding。", "Let’s review the onboarding flow with design.", "午後、design チームと onboarding を確認します。"),
                       readmeText("資料は金曜までに送ります。", "资料我周五前发给你。", "资料我周五前发给你。"),
                       readmeText("Thanks, see you on Monday.", "資料は金曜までに送ります。", "Thanks, see you on Monday.")]
        let sessions = samples.map { text in
            CandidateSession(rawText: text, asrLatencyMs: 410,
                             activeAppName: InterfaceLanguage.active.resolved() == .chinese ? uiText("微信") : uiText("备忘录"),
                             candidates: [CandidateItem(rank: 1, style: .polished, text: text)], engineLocation: .local)
        }

        // Every key in use, so that the pages show what they are for.
        let keys = model("keys")
        keys.settings.hotkeyPreset = .rightOptionHold
        keys.settings.hotkeyMode = .pushToTalk
        if InterfaceLanguage.active.resolved() == .english {
            keys.settings.changeShortcut(.translate(.english), to: .translate(.japanese))
            keys.settings.changeShortcut(.translateInStyle(.english, .warm), to: .translateInStyle(.japanese, .warm))
        }
        for (shortcut, key) in zip(keys.settings.mainShortcuts, [UInt16(49), 50, 51]) {
            keys.settings.setHotkey(CustomHotkey(key: key, modifiers: 2, hold: false), for: shortcut.action)
        }

        let taught = readmeText("石燕", "Prya", "美崎"), name = readmeText("时砚", "Priya", "美咲")
        let learn = model("learn"), lexicon = model("lexicon")
        if InterfaceLanguage.active.resolved() != .chinese {
            lexicon.entries = lexicon.entries.filter { entry in
                entry.category == .tech && ([entry.term, entry.note] + entry.aliases).allSatisfy { $0.allSatisfy(\.isASCII) }
            }
            lexicon.store.replaceEntries(lexicon.entries)
        }
        // Taught the way an edit teaches it.
        var news: [LearnedCorrection] = []
        for vm in [learn, lexicon] {
            news = vm.store.learn([EditPair(from: taught, to: name, certain: true),
                                   EditPair(from: "gutuup", to: "GitHub", certain: true)])
            let settings = vm.settings
            vm.syncFromStore()
            vm.settings = settings
        }
        guard let learned = news.first else { return false }

        let history = model("history")
        let day: TimeInterval = 86_400, today = Calendar.current.startOfDay(for: Date()).addingTimeInterval(11 * 3600 + 26 * 60)
        history.history = [
            (0, "备忘录", readmeText("评审会改到明天下午三点半。", "The review is at 3:30 tomorrow.", "レビュー会は明日の15時半からです。")),
            (-1500, "备忘录", readmeText("把 API 文档发到项目群里。", "Post the API docs in the project chat.", "API の資料をプロジェクトのチャットに送ります。")),
            (-day, "备忘录", readmeText("周末一起去看日出吧。", "Let’s watch the sunrise this weekend.", "週末、一緒に日の出を見に行こう。")),
            (-day - 5400, "备忘录", readmeText("记得带上相机和备用电池。", "Remember the camera and a spare battery.", "カメラと予備のバッテリーを忘れずに。"))
        ].map { offset, app, text in
            HistoryRecord(timestamp: today.addingTimeInterval(offset), activeAppName: uiText(app), scene: .notes, rawText: text, finalText: text,
                          selectedStyle: .polished, asrEngineLabel: "SenseVoice", asrLatencyMs: 210)
        }
        let clips = tempData.appendingPathComponent("clips", isDirectory: true)
        try? FileManager.default.createDirectory(at: clips, withIntermediateDirectories: true)
        guard writeSilence(to: clips.appendingPathComponent("rec-example.wav")) else { return false }
        let lost = model("lost")
        lost.history = history.history
        lost.recoverRecordings(in: clips)
        guard lost.pendingRecordings.count == 1 else { return false }

        let local = model("local", sense: true)
        defer { QingYuTheme.pearl = .dawn; PearlPose.moment = nil }
        guard saveOffscreenWindow(ReadmeSocial(), size: ReadmeSocial.size, dark: false,
                                  to: dirURL.appendingPathComponent("social.png")) else { return false }
        for dark in [false, true] {
            let suffix = dark ? "-dark" : ""
            QingYuTheme.pearl = .dawn
            // Shown instead of the moving one to people who turned motion off.
            guard dark || saveOffscreenWindow(ReadmeBanner(), size: ReadmeBanner.size, dark: false, transparent: true,
                                              to: dirURL.appendingPathComponent("hero-banner.png")),
                  saveOffscreenWindow(ReadmePearls(), size: ReadmePearls.size, dark: dark, transparent: true,
                                      to: dirURL.appendingPathComponent("pearls\(suffix).png")) else { return false }
            func card(_ name: String, _ pearl: PearlColour, _ view: some View) -> Bool {
                QingYuTheme.pearl = pearl
                defer { QingYuTheme.pearl = .dawn }
                return saveOffscreenWindow(view, size: ReadmeCard<EmptyView>.size, dark: dark, transparent: true,
                                           to: dirURL.appendingPathComponent("card-\(name)\(suffix).png"))
            }
            guard card("dictate", .dawn, ReadmeDictateCard(viewModel: keys)),
                  card("live", .sea, ReadmeLiveCard()),
                  card("learn", .jade, ReadmeLearnCard(viewModel: learn, learned: learned)),
                  card("polish", .peach, ReadmePolishCard()),
                  card("tone", .amber, ReadmeToneCard(viewModel: keys)),
                  card("local", .violet, ReadmeLocalCard(viewModel: local)),
                  card("language", .moon, ReadmeLanguageCard(sessions: sessions)),
                  card("history", .smoke, ReadmeHistoryCard(viewModel: lost)) else { return false }

            let pages: [(String, NavSection, AppViewModel)] = [
                ("home", .home, keys), ("shortcuts", .shortcuts, keys), ("learning", .lexicon, lexicon), ("modes", .modes, keys),
                ("engines", .engines, local), ("theme", .theme, keys), ("history", .history, history), ("privacy", .permissions, keys)
            ]
            for (name, section, vm) in pages {
                vm.selectedSection = section
                guard saveMainWindow(vm, width: 1080, height: 720, dark: dark,
                                     to: dirURL.appendingPathComponent("pages/\(name)\(suffix).png")) else { return false }
            }

            // The website lets people try the colours on the window itself.
            for pearl in PearlColour.allCases {
                keys.settings.pearl = pearl
                QingYuTheme.pearl = pearl
                keys.selectedSection = .home
                guard saveMainWindow(keys, width: 1080, height: 720, dark: dark,
                                     to: dirURL.appendingPathComponent("tints/\(pearl.rawValue)\(suffix).png")) else { return false }
            }
            keys.settings.pearl = .dawn
            QingYuTheme.pearl = .dawn

            if let windows = NSImage(contentsOf: dirURL.appendingPathComponent("windows\(suffix).png")) {
                let macSize = NSSize(width: 1180, height: 760)
                keys.selectedSection = .shortcuts
                guard let mac = capture(MainWindowView(viewModel: keys), size: macSize, dark: dark, titled: true)?.image(macSize),
                      saveOffscreenWindow(ReadmePlatforms(mac: mac, windows: windows), size: ReadmePlatforms.size, dark: dark,
                                          transparent: true, to: dirURL.appendingPathComponent("platforms\(suffix).png")) else { return false }
            }
            guard only == nil || only!.contains("live") else { continue }
            guard renderMovingBanner(to: dirURL.appendingPathComponent("live\(suffix)", isDirectory: true), dark: dark) else { return false }
        }
        return true
    }

    /// Follows the pearl through one dictation and takes a picture for every frame.
    private static func renderMovingBanner(to folder: URL, dark: Bool) -> Bool {
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let keep = only
        only = nil
        defer { PearlPose.moment = nil; only = keep }
        var motion = PearlMotion(), time = 0.0
        // It already flows when the picture starts.
        for _ in 0..<240 { motion.step(1 / 60, loudness: 0) }
        let steps = Int(60 / ReadmeMoment.framesPerSecond)
        for frame in 0..<ReadmeMoment.frames {
            let moment = ReadmeMoment(frame: frame, parts: ReadmeBanner.parts)
            if motion.voice != moment.voice {
                if motion.voice == .working { motion.celebrate() }
                motion.set(moment.voice)
            }
            PearlPose.moment = motion
            guard saveOffscreenWindow(ReadmeBanner(moment: moment), size: ReadmeBanner.size, dark: dark, transparent: true,
                                      to: folder.appendingPathComponent(String(format: "%03d.png", frame))) else { return false }
            for _ in 0..<steps { motion.step(1 / 60, loudness: ReadmeMoment.loudness(time)); time += 1 / 60 }
        }
        return true
    }

    private static func writeSilence(to url: URL) -> Bool {
        let format = AVAudioFormat(standardFormatWithSampleRate: 16_000, channels: 1)!
        guard let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: 96_000),
              let file = try? AVAudioFile(forWriting: url, settings: [AVFormatIDKey: kAudioFormatLinearPCM, AVSampleRateKey: 16_000,
                                                                      AVNumberOfChannelsKey: 1, AVLinearPCMBitDepthKey: 16]) else { return false }
        buffer.frameLength = 96_000
        return (try? file.write(from: buffer)) != nil
    }

    private static func makeHUDShowcase(session: CandidateSession, enumSession: CandidateSession, dark: Bool) -> some View {
        let bg = dark ? Color(red: 0.04, green: 0.04, blue: 0.04) : Color(red: 0.91, green: 0.89, blue: 0.87)
        return VStack(alignment: .leading, spacing: 18) {
            HStack(alignment: .top, spacing: 24) {
                VStack(alignment: .leading, spacing: 14) {
                    sectionTag(uiText("默认态（收起抽屉 · 单个可编辑结果）"))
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

                    sectionTag(session.suggestedEdits.isEmpty ? uiText("查看其他候选")
                        : uiText("按需展开「建议」抽屉（高风险改口 / 同音默认不静默覆盖）"))
                    CompactCandidateHUD(
                        session: session,
                        activeDrawer: session.suggestedEdits.isEmpty ? .alternatives : .suggestions,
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

                VStack(alignment: .leading, spacing: 14) {
                    sectionTag(uiText("按需展开「改动」抽屉（原文差异对比 + 逐项撤销 + 一键恢复）"))
                    CompactCandidateHUD(
                        session: enumSession,
                        activeDrawer: .changes,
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

                    sectionTag(uiText("全状态胶囊（录音 / 识别中 / 完成 / 焦点切换 / 失败恢复）"))
                    RecordingCapsuleView(
                        appName: uiText("微信"),
                        scene: .chat,
                        location: .local,
                        elapsed: 3.4,
                        levels: [0.16, 0.28, 0.48, 0.72, 0.56, 0.88, 0.94, 0.64, 0.38, 0.74, 0.86, 0.52, 0.34, 0.50, 0.78, 0.60, 0.28, 0.22, 0.46, 0.68, 0.52, 0.30, 0.18, 0.14],
                        onStop: {},
                        onCancel: {}
                    )
                    HStack(spacing: 10) {
                        TranscribingCapsuleView(engineLabel: "Qwen3-ASR 0.6B", location: .local, onCancel: {})
                    }
                    CommittedToastCapsule(
                        toast: CommittedToast(
                            text: uiText("明天下午三点半开产品评审会。"),
                            rawText: uiText("明天下午三点半开产品评审会。"),
                            insertedIntoSandbox: false,
                            outcomeTitle: uiText("已请求粘贴"),
                            outcomeNote: uiText("微信"),
                            isClipboardFallback: false,
                            previousSandboxText: nil,
                            location: .local
                        ),
                        onCopy: {},
                        onUndo: {},
                        onRevertRaw: {},
                        onClose: {}
                    )
                    FocusMismatchCard(
                        prompt: FocusMismatchPrompt(
                            text: session.editedText,
                            rawText: session.rawText,
                            style: session.primaryStyle,
                            session: session,
                            expected: FocusTarget(pid: 100, bundleID: "com.tencent.xinWeChat", appName: uiText("微信")),
                            actual: FocusTarget(pid: 200, bundleID: "com.todesktop.cursor", appName: "Cursor")
                        ),
                        onReturnToExpected: {},
                        onInsertIntoActual: {},
                        onCopyOnly: {}
                    )
                    .frame(width: QingYuTheme.hudWidth)

                    ErrorRecoveryCard(
                        info: HUDErrorInfo(
                            kind: .engineUnavailable,
                            title: uiText("识别服务不可用"),
                            message: uiText("无法连接 127.0.0.1:8412。你的录音已暂存，服务恢复后可直接重试。"),
                            location: .local,
                            canRetryAudio: true,
                            canRetryRecording: false,
                            canOpenMicSettings: false,
                            canOpenAccessibilitySettings: false,
                            canRecheckEngine: true,
                            preservedText: nil
                        ),
                        onRetryAudio: {},
                        onRetryRecording: {},
                        onOpenMicSettings: {},
                        onOpenAccessibilitySettings: {},
                        onRecheckEngine: {},
                        onCopyPreserved: {},
                        onClose: {}
                    )
                    .frame(width: QingYuTheme.hudWidth)
                }
            }
        }
        .padding(26)
        .frame(width: 1190, height: 1140, alignment: .topLeading)
        .background(bg)
    }

    private static func actionShot(store: LexiconStore, dark: Bool, to dirURL: URL) -> Bool {
        let raw = "嗯，明天下午三点半我们开产品评审会，记得带上资料。"
        func session(_ action: DictationAction, _ result: String?) -> CandidateSession {
            let out = ChineseFormatter.format(rawText: raw, scene: .chat, settings: store.settings, entries: store.entries,
                                              externalPolishedText: result, action: action)
            return CandidateSession(rawText: raw, editedText: out.primaryText, primaryStyle: out.primaryStyle, asrLatencyMs: 410,
                                    scene: .chat, activeAppName: uiText("微信"), candidates: out.candidates, edits: out.edits,
                                    engineLocation: .local, rewriteEngineLabel: "DeepSeek", cachedLLMPolish: result, action: action)
        }
        func column(_ action: DictationAction, _ result: String) -> some View {
            VStack(alignment: .leading, spacing: 18) {
                RecordingCapsuleView(appName: uiText("微信"), scene: .chat, location: .local, elapsed: 3.4,
                                     levels: [0.34, 0.50, 0.78, 0.60, 0.28, 0.22, 0.46, 0.68], action: action,
                                     onStop: {}, onCancel: {})
                TranscribingCapsuleView(engineLabel: "DeepSeek", location: .cloud, isPolishing: true, action: action, onCancel: {})
                ForEach([session(action, result), session(action, nil)]) { session in
                    CompactCandidateHUD(session: session, activeDrawer: nil, onToggleDrawer: { _ in }, onEditText: { _ in },
                                        onSwitchScene: { _ in }, onToggleEdit: { _ in }, onLearnPair: { _, _ in }, onRestoreRaw: {},
                                        onUseAlternative: { _ in }, onApplyAssociation: { _ in }, onCopy: {}, onCancel: {}, onCommit: {},
                                        onManualPolish: {})
                        .frame(width: QingYuTheme.hudWidth)
                }
            }
        }
        let view = HStack(alignment: .top, spacing: 26) {
            column(.translate(.english), "We're having the product review tomorrow at 3:30 p.m. Don't forget to bring your materials.")
            column(.translateInStyle(.english, .warm), "We're having our product review tomorrow at 3:30 p.m. Please remember to bring your materials, and take care!")
        }
        .padding(26)
        .frame(width: 1190, height: 520, alignment: .topLeading)
        .background(dark ? Color(red: 0.04, green: 0.04, blue: 0.04) : Color(red: 0.91, green: 0.89, blue: 0.87))
        return saveOffscreenWindow(view, size: NSSize(width: 1190, height: 520), dark: dark,
                                   to: dirURL.appendingPathComponent("shortcut-actions\(dark ? "-dark" : "").png"))
    }

    private static func sectionTag(_ text: String) -> some View {
        Text(text)
            .font(.qingYu(.note, weight: .semibold))
            .foregroundStyle(QingYuTheme.inkSecondary)
    }

    static func renderIconSet(to directory: String) -> Bool {
        let dirURL = URL(fileURLWithPath: directory, isDirectory: true)
        try? FileManager.default.createDirectory(at: dirURL, withIntermediateDirectories: true)
        let sizes: [(Int, String)] = [
            (16, "icon_16x16.png"), (32, "icon_16x16@2x.png"),
            (32, "icon_32x32.png"), (64, "icon_32x32@2x.png"),
            (128, "icon_128x128.png"), (256, "icon_128x128@2x.png"),
            (256, "icon_256x256.png"), (512, "icon_256x256@2x.png"),
            (512, "icon_512x512.png"), (1024, "icon_512x512@2x.png")
        ]
        for (px, name) in sizes {
            let s = CGFloat(px)
            let pad = s * 0.08
            let view = QingYuLogoMark(size: s - pad * 2)
                .padding(pad)
                .frame(width: s, height: s)
            let renderer = ImageRenderer(content: view)
            renderer.scale = 1
            guard let img = renderer.nsImage,
                  let tiff = img.tiffRepresentation,
                  let rep = NSBitmapImageRep(data: tiff),
                  let png = rep.representation(using: .png, properties: [:]) else {
                return false
            }
            if (try? png.write(to: dirURL.appendingPathComponent(name), options: .atomic)) == nil {
                return false
            }
        }
        return true
    }

    /// `--only name,name` draws just these. All of them take minutes.
    private static var only: Set<String>? = {
        let args = ProcessInfo.processInfo.arguments
        guard let i = args.firstIndex(of: "--only"), i + 1 < args.count else { return nil }
        return Set(args[i + 1].split(separator: ",").map(String.init))
    }()

    /// The main window as it looks on screen, window buttons included.
    private static func saveMainWindow(_ vm: AppViewModel, width: CGFloat, height: CGFloat, dark: Bool = false, to url: URL) -> Bool {
        // No fixed frame here: it would be laid out below the title bar and stick out at the top.
        saveOffscreenWindow(MainWindowView(viewModel: vm), size: NSSize(width: width, height: height),
                            dark: dark, titled: true, to: url)
    }

    private static func saveOffscreenWindow<V: View>(_ view: V, size: NSSize, dark: Bool, transparent: Bool = false,
                                                     titled: Bool = false, to url: URL) -> Bool {
        if let only, !only.contains(url.deletingPathExtension().lastPathComponent) { return true }
        guard let png = capture(view, size: size, dark: dark, transparent: transparent, titled: titled)?
            .representation(using: .png, properties: [:]) else { return false }
        return (try? png.write(to: url, options: .atomic)) != nil
    }

    private static func capture<V: View>(_ view: V, size: NSSize, dark: Bool, transparent: Bool = false,
                                         titled: Bool = false) -> NSBitmapImageRep? {
        let appearance = NSAppearance(named: dark ? .darkAqua : .aqua)
        let hosting = NSHostingView(rootView: view.environment(\.colorScheme, dark ? .dark : .light)
            .environment(\.locale, InterfaceLanguage.active.locale)
            .environment(\.displayScale, 2)
            .environment(\.controlActiveState, .key))
        hosting.frame = NSRect(origin: .zero, size: size)
        hosting.appearance = appearance

        let win = PreviewWindow(
            contentRect: NSRect(x: -10000, y: -10000, width: size.width, height: size.height),
            styleMask: titled ? [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView] : [.borderless],
            backing: .buffered,
            defer: false
        )
        win.isReleasedWhenClosed = false
        // The real pointer must not highlight anything in the screenshots.
        win.ignoresMouseEvents = true
        win.appearance = appearance
        if transparent {
            win.isOpaque = false
            win.backgroundColor = .clear
            hosting.wantsLayer = true
            hosting.layer?.backgroundColor = NSColor.clear.cgColor
        }
        win.contentView = hosting
        if titled {
            // The title bar that `MainWindowChrome` sets up would otherwise be added to the height.
            win.setFrame(NSRect(origin: win.frame.origin, size: size), display: false)
            // The window buttons only get their colors in a window that is on screen, here unseen.
            win.alphaValue = 0
            win.orderFrontRegardless()
        }
        // A window that stays alive is laid out again with every change of the theme.
        defer { win.orderOut(nil); win.contentView = nil }
        hosting.layoutSubtreeIfNeeded()
        RunLoop.main.run(until: Date().addingTimeInterval(0.08))
        hosting.layoutSubtreeIfNeeded()

        guard let rep = NSBitmapImageRep(
            bitmapDataPlanes: nil,
            pixelsWide: Int(size.width * 2),
            pixelsHigh: Int(size.height * 2),
            bitsPerSample: 8,
            samplesPerPixel: 4,
            hasAlpha: true,
            isPlanar: false,
            colorSpaceName: .deviceRGB,
            bytesPerRow: 0,
            bitsPerPixel: 0
        ) else {
            return nil
        }
        rep.size = size
        let root = titled ? hosting.superview ?? hosting : hosting
        root.cacheDisplay(in: root.bounds, to: rep)
        return rep
    }
}

private extension NSBitmapImageRep {
    func image(_ size: NSSize) -> NSImage {
        let image = NSImage(size: size)
        image.addRepresentation(self)
        return image
    }
}
