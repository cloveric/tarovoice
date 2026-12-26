import Foundation
import SwiftUI
import AppKit
import Combine
import QingYuCore

enum NavSection: String, CaseIterable, Identifiable {
    case sandbox
    case shortcuts
    case lexicon
    case modes
    case engines
    case theme
    case history
    case permissions

    var id: String { rawValue }

    var title: String {
        switch self {
        case .sandbox: return uiText("试写与浮窗")
        case .shortcuts: return uiText("快捷键与翻译")
        case .lexicon: return uiText("行为联想及词库")
        case .modes: return uiText("场景与排版")
        case .engines: return uiText("识别与润色")
        case .theme: return uiText("主题")
        case .history: return uiText("历史记录")
        case .permissions: return uiText("权限与隐私")
        }
    }

    var symbolName: String {
        switch self {
        case .sandbox: return "character.bubble"
        case .shortcuts: return "keyboard"
        case .lexicon: return "books.vertical"
        case .modes: return "slider.horizontal.3"
        case .engines: return "waveform.badge.magnifyingglass"
        case .theme: return "paintpalette"
        case .history: return "clock.arrow.circlepath"
        case .permissions: return "hand.raised"
        }
    }
}

enum LauncherState { case closed, compact, expanded }

enum HUDDrawer: String, Equatable {
    case changes
    case suggestions
    case alternatives
    case associations
}

struct FocusMismatchPrompt: Equatable {
    let text: String
    let rawText: String
    let style: CandidateStyle
    let session: CandidateSession
    let expected: FocusTarget
    let actual: FocusTarget
}

/// Snapshot the destination before capture (or file selection), including retries.
struct AudioDestination: Equatable {
    let mode: ASREngineMode
    let endpoint: String
    let location: EngineLocation

    init(settings: AppSettings, location: EngineLocation) {
        mode = settings.asrMode
        endpoint = settings.cloudConfig(for: mode).endpoint
        self.location = location
    }

    func permits(_ next: AudioDestination) -> Bool {
        next.location == .local || self == next
    }
}

enum HUDErrorKind: Equatable {
    case noMicrophone
    case engineUnavailable
    case timeout
    case emptyTranscript
    case injectionFailed
    case generic
}

struct HUDErrorInfo: Equatable {
    let kind: HUDErrorKind
    let title: String
    let message: String
    let location: EngineLocation
    let canRetryAudio: Bool
    let canRetryRecording: Bool
    let canOpenMicSettings: Bool
    let canOpenAccessibilitySettings: Bool
    let canRecheckEngine: Bool
    let preservedText: String?
}

struct CommittedToast: Equatable {
    let id: UUID = UUID()
    let text: String
    let rawText: String
    let insertedIntoSandbox: Bool
    let outcomeTitle: String
    var outcomeNote: String
    let isClipboardFallback: Bool
    var target: FocusTarget? = nil
    var committedSandboxText: String? = nil
    let previousSandboxText: String?
    let location: EngineLocation
    var polishPending: Bool = false
    var latePolishedText: String? = nil
    var latePolishLabel: String? = nil
    var mayObserveReplacement = false
    var isPasteRequest: Bool { !insertedIntoSandbox && !isClipboardFallback }
}

enum HUDMode: Equatable {
    case hidden
    case recording(appName: String, scene: SceneMode, location: EngineLocation)
    case transcribing(engineLabel: String, location: EngineLocation, isPolishing: Bool = false)
    case candidates(CandidateSession)
    case focusMismatch(FocusMismatchPrompt)
    case committed(CommittedToast)
    case notice(LearningNotice)
    case error(HUDErrorInfo)

    var isRecording: Bool { if case .recording = self { return true } else { return false } }
    var isTranscribing: Bool { if case .transcribing = self { return true } else { return false } }
}

/// What automatic learning has to say, in one line.
struct LearningNotice: Equatable {
    enum Kind: Equatable {
        case learned([LearnedCorrection])
        case forgotten(LearnedCorrection)
    }
    let kind: Kind

    var symbolName: String {
        switch kind {
        case .learned: "text.badge.checkmark"
        case .forgotten: "arrow.uturn.backward"
        }
    }
    var title: String {
        switch kind {
        case .learned: uiText("已记住")
        case .forgotten: uiText("以后不改成")
        }
    }
    var detail: String {
        switch kind {
        case .learned(let items): items.map(\.to).reduce(into: [String]()) { if !$0.contains($1) { $0.append($1) } }
            .joined(separator: uiText("、"))
        case .forgotten(let item): item.to
        }
    }
    var hint: String {
        switch kind {
        case .learned(let items): items.map { uiText("以后听到「\($0.from)」会写成「\($0.to)」") }.joined(separator: "\n")
        case .forgotten(let item): uiText("「\(item.from)」不再改成「\(item.to)」")
        }
    }
    var actionTitle: String {
        if case .learned = kind { uiText("撤销") } else { uiText("看一下") }
    }
}

struct LexiconUndoItem: Identifiable {
    let id = UUID()
    let label: String
    let previousEntries: [LexiconEntry]
    var previousAssociations: [AssociationRule]? = nil
    var learnedFromHistory = false
    var previousLearning: [LearnedCorrection] = []
    var after: (entries: [LexiconEntry], learned: [LearnedCorrection], rules: [AssociationRule])?
}

struct DemoSample: Identifiable {
    let id: String
    let title: String
    let tag: String
    let scene: SceneMode
    let rawText: String
}

enum EnginesPage: String, CaseIterable, Identifiable {
    case speech, polish
    var id: String { rawValue }
    var title: String { self == .speech ? uiText("语音识别") : uiText("AI 润色") }
    var symbolName: String { self == .speech ? "waveform" : "sparkles" }
}

enum ShortcutRole: Equatable { case dictation, cancel, action(DictationAction) }

extension RewriteToneStyle {
    var symbolName: String {
        switch self {
        case .none: return "minus.circle"
        case .warm: return "sun.max.fill"
        case .counseling: return "ear"
        case .poetic: return "leaf.fill"
        case .cold: return "snowflake"
        case .strict: return "briefcase.fill"
        case .romantic: return "heart.fill"
        case .humorous: return "face.smiling.fill"
        }
    }
}

extension DictationAction {
    var symbolName: String { language == nil ? tone?.symbolName ?? "sparkles" : "character.bubble" }
    var choice: String { [language?.title, tone?.title].compactMap { $0 }.joined(separator: " · ") }
    /// What a row of the settings page is about.
    var kind: String { language == nil ? uiText("风格") : tone == nil ? uiText("翻译") : uiText("翻译＋风格") }
    var progress: String { language == nil ? uiText("AI 润色中…") : uiText("翻译中…") }
    var cancelled: String { language == nil ? uiText("已取消润色") : uiText("已取消翻译") }
    var emptyResult: String { language == nil ? uiText("润色结果为空") : uiText("译文为空") }
    var rejected: String {
        language == nil ? uiText("AI 润色改动较大，已保留在「其他候选」供核对") : uiText("译文语种不对，已放在「其他候选」供核对")
    }

    func failure(_ error: Error) -> String {
        guard let detail = (error as? RewriteError)?.shortLabel else { return language == nil ? uiText("润色失败") : uiText("翻译失败") }
        return language == nil ? uiText("润色失败（\(detail)）") : uiText("翻译失败（\(detail)）")
    }
}

struct EnginesUIState: Equatable {
    var page: EnginesPage = .speech
    /// `nil` means the service in use.
    var viewedASR: ASREngineMode?
    var viewedPresetID: String?
    var localServiceOpen = false
    var modelPickerOpen = true
    var moreOpen = false
}

@MainActor
final class AppViewModel: ObservableObject {
    @Published private(set) var interfaceLanguage = InterfaceLanguage.active

    func selectLanguage(_ selection: InterfaceLanguage, defaults: UserDefaults = .standard) {
        guard selection != interfaceLanguage else { return }
        let usesDefaultName = sandboxTargetAppName == uiText("沙盒试写区")
        selection.activate()
        interfaceLanguage = selection
        defaults.set(selection.rawValue, forKey: InterfaceLanguage.preference)
        if usesDefaultName { sandboxTargetAppName = uiText("沙盒试写区") }
        statusBanner = nil
        agentMessage = nil
        engineHealth = .unknown
        if systemHooksEnabled {
            Task { await refreshEngineHealth() }
            if isFloatingPanelVisible || launcher != .closed {
                DispatchQueue.main.async { [weak self] in
                    self?.hudController?.resizeAndPosition()
                }
            }
        }
    }

    @Published var selectedSection: NavSection = .sandbox
    @Published var entries: [LexiconEntry] = []
    @Published var associations: [AssociationRule] = []
    @Published var history: [HistoryRecord] = []
    @Published var settings: AppSettings = AppSettings()

    @Published var engineHealth: EngineHealth = .unknown
    @Published var isCheckingHealth = false
    @Published var localAgent: LocalAgentStatus = .off
    @Published var installation = LocalASRInstallation()
    @Published var changingAgent = false
    @Published var agentMessage: String?
    @Published var hudMode: HUDMode = .hidden {
        didSet { syncCancellationHotkey() }
    }
    @Published var activeDrawer: HUDDrawer? = nil
    @Published var isFloatingPanelVisible = false
    var reopenMainWindow: (() -> Void)?
    @Published private(set) var launcher: LauncherState = .closed

    // Sandbox playground state (zero system permissions needed)
    @Published var sandboxText: String = ""
    @Published var sandboxRawInput: String = "嗯，那个，我们今天把 Mac 上的 Typeless 替代原型跑通。不对，是先用 Quin三 A S R 测一下延迟，然后再接 A P I 做口语润色，顺便支持一下 Git Hub。"
    @Published var sandboxScene: SceneMode = .general
    @Published var sandboxTargetAppName: String = uiText("沙盒试写区")
    @Published var sandboxLiveAssociations: [AssociationItem] = []

    @Published var statusBanner: String?
    @Published var candidateWarning: String?
    @Published var lexiconUndoStack: [LexiconUndoItem] = []
    @Published var micPermission: MicrophonePermissionState = .notDetermined
    @Published var accessibilityTrusted: Bool = false
    @Published var hotkeyRegistrationFailed = false
    @Published private(set) var capturingHotkey = false
    /// The shortcut being recorded, or the last one, which `shortcutError` is about.
    @Published private(set) var shortcutRole = ShortcutRole.dictation
    var capturingCancelKey: Bool { capturingHotkey && shortcutRole == .cancel }
    /// The action whose key is being recorded. It may not be in the saved list yet.
    var capturingAction: DictationAction? {
        if capturingHotkey, case .action(let action) = shortcutRole { action } else { nil }
    }
    @Published private(set) var failedShortcuts: Set<DictationAction> = []
    @Published private(set) var hotkeyDraft: CustomHotkey?
    @Published private(set) var shortcutError: String?
    private var pendingModifier: UInt16?
    private weak var shortcutWindow: NSWindow?
    @Published var showOnboarding = false
    @Published var updateNotice: ReleaseNotice?
    @Published var showUpdateSheet = false
    @Published var checkingForUpdates = false
    @Published var updateDownloadState: UpdateDownloadState = .idle
    var dismissedUpdateTag: String?
    var updateDownloadID = UUID()
    var updateDownloadTask: Task<Void, Never>?
    var updateWorkDir: URL?
    var readyUpdateDMG: URL?
    var readyUpdateTargetApp: URL?
    var launchingUpdater = false
    @Published var recorder = AudioRecorder()
    @Published private var secretPresenceCache: [SecretCacheKey: Bool] = [:]
    @Published private var llmSecretPresenceCache: [LLMSecretCacheKey: Bool] = [:]
    @Published var lastPolishStatus: String?
    @Published var lastPolishFailed = false
    @Published var isTestingRewrite = false
    @Published var rewriteTestOutcome: RewriteTestOutcome?
    @Published var isProbingLocalLLM = false
    @Published var localLLMProbeResult: LocalLLMProbeResult?
    /// 「识别与润色」页面的浏览状态。只影响界面，不改变正在使用的服务。
    @Published var enginesUI = EnginesUIState()
    @Published var selectedLexiconID: UUID?

    let store: LexiconStore
    let pipeline: DictationPipeline
    private let secretStore: SecretStoring
    private let injector = TextInjector()
    private let hotkeyManager = HotkeyManager()
    private let cancelKeyManager = HotkeyManager()
    private let heldCancelKeyManager = HotkeyManager()
    private var actionKeyManagers: [DictationAction: HotkeyManager] = [:]
    private var registeredShortcuts: [DictationShortcut] = []
    private var registeredCancelKey: CustomHotkey?
    private var registeredHeldModifiers: UInt8 = 0
    private var hudController: FloatingHUDController?
    private var localKeyMonitor: Any?
    let systemHooksEnabled: Bool
    private var healthRequestID = UUID()
    private var startTask: Task<Void, Never>? {
        didSet { syncCancellationHotkey() }
    }
    private var pasteTask: Task<Void, Never>?
    private var recordingDestination: AudioDestination?
    private var previewTask: Task<Void, Never>?
    private var inlinePreview: XASRInlinePreview?
    @Published private(set) var previewFallback = ""
    var sandboxPreview: String { activeRecordingTargetSandbox ? previewFallback : "" }

    private var recordingFocus: TextInjector.InputFocus?
    private let windowContext = WindowContextCapture()
    private var recordingCommitStyle: CommitStyle?
    /// The translation or style asked for with a feature shortcut. Nil for an ordinary dictation.
    @Published private(set) var recordingAction: DictationAction?
    private var sandboxInputAtCapture: String?
    private var transcriptionTask: Task<Void, Never>?
    private var polishTask: Task<Void, Never>?
    private var polishTimerTask: Task<Void, Never>?
    private var polishRequestID = UUID()
    private var directPolishCommitted = false
    private var directPolishToastID: UUID?
    private var pendingDirectPolish: (session: CandidateSession, inSandbox: Bool)?
    private var lastHistoryRecordID: UUID?
    private var rewriteTestRequestID = UUID()
    private var rewriteTestTask: Task<Void, Never>?
    private var localLLMProbeRequestID = UUID()
    private var localLLMProbeTask: Task<Void, Never>?
    private var trackingHUD = false
    private weak var activeToastMenu: NSMenu?
    private var toastDismissTask: Task<Void, Never>?
    private var bannerDismissTask: Task<Void, Never>?

    private var activeRecordingTargetSandbox = true
    private var capturedTarget: FocusTarget?
    struct PendingRecording {
        let url: URL
        let durationMs: Int
        let sandbox: Bool
        let target: FocusTarget?
        let destination: AudioDestination
        let focus: TextInjector.InputFocus?
        var action: DictationAction?
    }
    private var finishing: [URL: (task: Task<Void, Never>, clip: PendingRecording)] = [:]
    @Published private(set) var pendingRecordings: [PendingRecording] = []
    /// Private or unsaved results displaced by newer dictations, in recovery order.
    @Published private var unconfirmedResults: [CandidateSession] = []
    var unconfirmedResult: CandidateSession? { unconfirmedResults.first }
    private var interruptionNotice: String?
    var editingHistory = false
    var hasPendingDictation: Bool { hasActiveDictation || !pendingRecordings.isEmpty || unconfirmedResult != nil }
    var hasActiveDictation: Bool {
        recorder.isRecording || startTask != nil || pasteTask != nil || preservedAudioURL != nil || !finishing.isEmpty
    }
    /// Content from private apps is not kept on disk, so a restart would lose it.
    var hasPrivateLeftovers: Bool {
        unconfirmedResults.contains { $0.isPrivateApp || pipeline.isPrivateApp(bundleID: $0.activeBundleID) }
            || pendingRecordings.contains(where: isPrivate)
    }
    private var preservedAudioURL: URL?
    private var preservedAudioDurationMs: Int = 0
    private var preservedAudioSandbox: Bool = true
    private var cancellables = Set<AnyCancellable>()
    let editObserver: EditObserver
    private var wordJudgments: [UUID: Task<Void, Never>] = [:]

    private func discardEditTracking() {
        editObserver.forget() // stop() would submit the very changes we need to discard.
        for task in wordJudgments.values { task.cancel() }
        wordJudgments.removeAll()
    }
    @Published var doubts: [LexiconDoubt] = []
    private var doubtsTask: Task<Void, Never>?
    private var waitingNotice: LearningNotice?

    static var demoSamples: [DemoSample] { [
        DemoSample(
            id: "mixed",
            title: uiText("中英混输 + 改口"),
            tag: uiText("高风险不静默"),
            scene: .general,
            rawText: "嗯，那个，我们今天把 Mac 上的 Typeless 替代原型跑通。不对，是先用 Quin三 A S R 测一下延迟，然后再接 A P I 做口语润色，顺便支持一下 Git Hub。"
        ),
        DemoSample(
            id: "homophone",
            title: uiText("分点 + 同音词"),
            tag: uiText("逐项撤销"),
            scene: .notes,
            rawText: "第一，按住快捷键就能开始说话。第二，日常沟通里经常会夹杂很多“嗯啊”之类的口水话，还需要一层清亮的上下文润色。第三，涉及私人备忘录时，完全在本地完成识别更安心。"
        ),
        DemoSample(
            id: "protected",
            title: uiText("人名/数字/否定保护"),
            tag: uiText("安全边界"),
            scene: .general,
            rawText: "明天不要发给李明，等张总确认 3.14 版本和 ¥1200 预算后，再把 https://example.com:8412 贴过去。明天两点开会，不对，是三点。"
        ),
        DemoSample(
            id: "meeting",
            title: uiText("会议短句 + 联想"),
            tag: uiText("聊天模式"),
            scene: .chat,
            rawText: "明天下午三点半开产品评审会。"
        )
    ] }

    init(dataDirectory: URL? = nil, enableSystemHooks: Bool = true, secretStore: SecretStoring? = nil,
         editObserver: EditObserver? = nil) {
        self.editObserver = editObserver ?? EditObserver()
        let store = LexiconStore(dataDirectory: dataDirectory)
        if enableSystemHooks {
            Self.installCommonWords()
            if let words = CommonWords.shared { store.recoverRepeatedSpellings(words: words) }
        }
        let resolvedSecrets: SecretStoring = secretStore ?? (enableSystemHooks ? KeychainSecretStore() : InMemorySecretStore())
        systemHooksEnabled = enableSystemHooks
        self.store = store
        self.secretStore = resolvedSecrets
        self.pipeline = DictationPipeline(
            store: store,
            secretResolver: { [resolvedSecrets] mode, slot, storage in
                resolvedSecrets.read(mode: mode, slot: slot, storage: storage)
            },
            secretPresenceResolver: { [resolvedSecrets] mode, slot, storage in
                resolvedSecrets.hasSecret(mode: mode, slot: slot, storage: storage)
            },
            llmSecretResolver: { [resolvedSecrets] presetID, storage in
                resolvedSecrets.readLLM(presetID: presetID, storage: storage)
            },
            llmSecretPresenceResolver: { [resolvedSecrets] presetID, storage in
                resolvedSecrets.hasLLMSecret(presetID: presetID, storage: storage)
            }
        )
        syncFromStore()
        refreshPermissions()
        updateSandboxLiveAssociations()

        // Not for every step of its meter: that would work out every window again, 24 times a second.
        recorder.$isRecording.removeDuplicates().dropFirst()
            .sink { [weak self] _ in self?.objectWillChange.send() }
            .store(in: &cancellables)
        recorder.onInterrupted = { [weak self] in
            self?.interruptRecording(uiText("麦克风已断开或录音中断，只识别了中断前的内容。"))
        }

        if let problem = store.lastPersistenceError { showBanner(problem) }
        self.editObserver.onChange = { [weak self] in self?.learn(from: $0) }
        if enableSystemHooks {
            syncLocalAgent()
            restoreCachedRelease()
            if CommandLine.arguments.contains("--update-failed") {
                showBanner(uiText("自动更新未完成，已恢复原版本，请前往 GitHub 页面手动下载。"))
            }
            if !settings.hasCompletedOnboarding {
                showOnboarding = true
            }
            if NSRunningApplication.runningApplications(withBundleIdentifier: Bundle.main.bundleIdentifier ?? "").count < 2 {
                recoverRecordings()
            }
            let unattended = [
                NSWorkspace.shared.notificationCenter.publisher(for: NSWorkspace.willSleepNotification),
                NSWorkspace.shared.notificationCenter.publisher(for: NSWorkspace.sessionDidResignActiveNotification)
            ]
            Publishers.MergeMany(unattended)
                .sink { [weak self] _ in self?.interruptRecording(uiText("电脑睡眠或锁屏，录音已自动停止。请核对后上屏。")) }
                .store(in: &cancellables)
            DistributedNotificationCenter.default().publisher(for: Notification.Name("com.apple.screenIsLocked"))
                .receive(on: RunLoop.main)
                .sink { [weak self] _ in self?.interruptRecording(uiText("电脑睡眠或锁屏，录音已自动停止。请核对后上屏。")) }
                .store(in: &cancellables)
            NotificationCenter.default.publisher(for: NSApplication.willTerminateNotification)
                .sink { [weak self] _ in self?.shutDown() }
                .store(in: &cancellables)
            NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)
                .sink { [weak self] _ in
                    guard let self else { return }
                    self.refreshPermissions()
                    self.syncLocalAgent()
                    if self.settings.asrMode == .localQwenHTTP && !self.isCheckingHealth {
                        Task { await self.refreshEngineHealth() }
                    }
                    if self.hotkeyRegistrationFailed && !self.capturingHotkey {
                        self.hotkeyRegistrationFailed = !self.hotkeyManager.configure(preset: self.settings.hotkeyPreset, custom: self.settings.activeHotkey)
                    }
                    self.syncActionHotkeys()
                }
                .store(in: &cancellables)
            NotificationCenter.default.publisher(for: NSWindow.didResignKeyNotification)
                .sink { [weak self] note in
                    guard let self, let window = note.object as? NSWindow, self.shortcutWindow === window else { return }
                    self.cancelHotkeyCapture()
                }
                .store(in: &cancellables)
            setupHotkeys()
            setupLocalKeyMonitor()
            Task {
                if self.settings.aiPolishEnabled { self.refreshActiveRewriteSecret() }
                await refreshEngineHealth()
            }
        }
    }

    func shutDown(keepsUnfinishedAudio: Bool? = nil) {
        windowContext.cancel()
        discardEditTracking()
        editObserver.shutDown()
        let keepsAudio = keepsUnfinishedAudio ?? systemHooksEnabled
        // Speech that has no text yet stays on disk and is offered again at the next launch.
        // Recordings from private apps are never kept.
        if let rec = recorder.stop() {
            preservedAudioURL = rec.url
            preservedAudioDurationMs = rec.durationMs
        }
        var unfinished = pendingRecordings + finishing.values.map(\.clip)
        if let url = preservedAudioURL {
            unfinished.append(PendingRecording(url: url, durationMs: preservedAudioDurationMs, sandbox: true, target: capturedTarget,
                                               destination: AudioDestination(settings: settings, location: .local), focus: nil))
            preservedAudioURL = nil
        }
        for item in finishing.values { item.task.cancel() }
        finishing.removeAll()
        for clip in unfinished where !keepsAudio || clip.durationMs < 250 || isPrivate(clip) {
            try? FileManager.default.removeItem(at: clip.url)
        }
        pendingRecordings.removeAll()
        preserveUnconfirmedResultIfAny()
        unconfirmedResults.removeAll()
        reopenMainWindow = nil
        launcher = .closed
        preservePendingDirectPolishIfAny()
        dismissHUD()
        rewriteTestTask?.cancel()
        rewriteTestTask = nil
        localLLMProbeTask?.cancel()
        localLLMProbeTask = nil
        updateDownloadTask?.cancel()
        updateDownloadTask = nil
        if !launchingUpdater { cleanupUpdateWorkDir() }
        capturingHotkey = false
        cancellables.removeAll()
        cancelKeyManager.unregisterAll()
        heldCancelKeyManager.unregisterAll()
        hotkeyManager.unregisterAll()
        actionKeyManagers.values.forEach { $0.unregisterAll() }
        bannerDismissTask?.cancel()
        if let localKeyMonitor {
            NSEvent.removeMonitor(localKeyMonitor)
            self.localKeyMonitor = nil
        }
        hudController = nil
    }

    var usesSenseVoice: Bool {
        if engineHealth.isHealthy && engineHealth.location == .local && engineHealth.localState != nil {
            return engineHealth.isSenseVoice
        }
        return LocalQwenASRClient.isSenseVoiceAddress(settings.localQwenURL)
    }

    var usesXASR: Bool {
        LocalQwenASRClient.isXASRAddress(settings.localQwenURL) ||
            (engineHealth.isHealthy && engineHealth.location == .local && engineHealth.isXASR)
    }

    var usesParaformer: Bool {
        LocalQwenASRClient.isParaformerAddress(settings.localQwenURL) ||
            (engineHealth.isHealthy && engineHealth.location == .local && engineHealth.isParaformer)
    }

    var canPreviewXASR: Bool { settings.asrMode == .localQwenHTTP && usesXASR }

    var localASRLabel: String? { usesXASR ? "X-ASR" : usesParaformer ? "Paraformer" : usesSenseVoice ? "SenseVoice" : nil }

    var currentASRTitle: String {
        settings.asrMode == .localQwenHTTP ? localASRLabel ?? settings.asrMode.shortTitle : settings.asrMode.shortTitle
    }

    var engineStatusLine: String {
        switch hudMode {
        case .recording(_, _, let location): return location.label + uiText(" · 正在听写")
        case .transcribing(let engine, _, let isPolishing):
            return engine + (isPolishing ? uiText(" · 正在润色") : uiText(" · 正在识别"))
        default: return currentASRTitle + " · " + engineHealth.title
        }
    }

    var currentEngineLocation: EngineLocation {
        switch hudMode {
        case .recording(_, _, let location), .transcribing(_, let location, _): return location
        default: break
        }
        let mode = settings.asrMode
        if mode == .localQwenHTTP { return .local }
        if mode == .openAICompatibleCloud {
            let endpoint = settings.cloudConfig(for: mode).endpoint.trimmingCharacters(in: .whitespacesAndNewlines)
            if mode.acceptsEndpoint(endpoint), let host = URL(string: endpoint)?.host?.lowercased(),
               ["127.0.0.1", "localhost", "::1", "[::1]"].contains(host) { return .local }
        }
        return .cloud
    }

    var latestLexiconUndo: LexiconUndoItem? {
        lexiconUndoStack.last
    }

    // MARK: - Cloud ASR Providers, Secrets & Onboarding

    func cloudConfig(for mode: ASREngineMode) -> CloudASRConfig {
        settings.cloudConfig(for: mode)
    }

    func updateCloudConfig(for mode: ASREngineMode, _ mutate: (inout CloudASRConfig) -> Void) {
        var cfg = settings.cloudConfig(for: mode)
        mutate(&cfg)
        guard !cfg.endpoint.contains(where: { "?#@".contains($0) }) else {
            showBanner(uiText("接口地址不能包含查询参数、账号或密钥，请使用单独的密钥输入框"))
            return
        }
        settings.setCloudConfig(cfg, for: mode)
        persistSettings()
        if mode == settings.asrMode {
            Task { await refreshEngineHealth() }
        }
    }

    func resetCloudConfig(for mode: ASREngineMode) {
        guard mode.isCloud else { return }
        settings.setCloudConfig(mode.defaultConfig, for: mode)
        persistSettings()
        showBanner(uiText("已恢复「\(mode.shortTitle)」默认接口参数"))
        Task { await refreshEngineHealth() }
    }

    func selectASRProvider(_ mode: ASREngineMode) {
        settings.asrMode = mode
        enginesUI.viewedASR = nil
        persistSettings()
        if mode.isCloud {
            refreshSecretPresence(for: mode)
        }
        if systemHooksEnabled || mode.isCloud {
            Task { await refreshEngineHealth() }
        }
    }

    func selectQuickEngine(_ mode: ASREngineMode, openSettings: () -> Void) {
        selectASRProvider(mode)
        if mode.isCloud && !isProviderQuickReady(mode) {
            enginesUI.page = .speech
            openSettings()
        }
    }

    func setUploadConsent(_ allowed: Bool, for mode: ASREngineMode) {
        guard !allowed || mode.acceptsEndpoint(settings.cloudConfig(for: mode).endpoint) else {
            showBanner(uiText("请先检查接口地址或恢复默认参数"))
            return
        }
        settings.setUploadConsent(allowed, for: mode)
        persistSettings()
        Task { await refreshEngineHealth() }
    }

    func hasConfiguredSecret(for mode: ASREngineMode, slot: SecretSlot = .primary) -> Bool {
        guard mode.isCloud else { return false }
        let cfg = settings.cloudConfig(for: mode)
        guard settings.credentialMatchesEndpoint(for: mode, config: cfg) else { return false }
        switch cfg.credentialMode {
        case .environment:
            let envName = (slot == .primary ? cfg.apiKeyEnvVar : cfg.secondaryKeyEnvVar)
                .trimmingCharacters(in: .whitespacesAndNewlines)
            guard !envName.isEmpty else { return false }
            let val = ProcessInfo.processInfo.environment[envName]?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            return !val.isEmpty
        case .sessionOnly:
            return secretStore.hasSecret(mode: mode, slot: slot, storage: .sessionOnly)
        case .keychain:
            let key = SecretCacheKey(mode: mode, slot: slot, storage: .keychain)
            if let cached = secretPresenceCache[key] { return cached }
            return false
        }
    }

    func uploadRecipient(for mode: ASREngineMode) -> String {
        guard mode == .openAICompatibleCloud || mode == .aliyunQwen else { return mode.shortTitle }
        let endpoint = settings.cloudConfig(for: mode).endpoint.trimmingCharacters(in: .whitespacesAndNewlines)
        guard mode.acceptsEndpoint(endpoint), let host = URL(string: endpoint)?.host else { return uiText("无效接口") }
        return "\(mode.shortTitle) · \(host)"
    }

    func isProviderQuickReady(_ mode: ASREngineMode) -> Bool {
        guard mode.isCloud else { return engineHealth.location == .local && engineHealth.isHealthy }
        let cfg = settings.cloudConfig(for: mode)
        guard mode.acceptsEndpoint(cfg.endpoint) else { return false }
        if mode == .openAICompatibleCloud,
           let url = URL(string: cfg.endpoint.trimmingCharacters(in: .whitespacesAndNewlines)),
           ["127.0.0.1", "localhost", "::1", "[::1]"].contains(url.host?.lowercased() ?? "") {
            return true
        }
        guard settings.isUploadConsented(for: mode) else { return false }
        let hasPrimary = hasConfiguredSecret(for: mode, slot: .primary)
        if mode == .volcengineDoubao && cfg.volcAuthMode == .appKeyPair {
            return hasPrimary && hasConfiguredSecret(for: mode, slot: .secondary)
        }
        return hasPrimary
    }

    func refreshSecretPresence(for mode: ASREngineMode) {
        guard mode.isCloud else { return }
        let cfg = settings.cloudConfig(for: mode)
        guard cfg.credentialMode == .keychain, settings.credentialMatchesEndpoint(for: mode, config: cfg),
              mode.acceptsEndpoint(cfg.endpoint) else { return }
        let needsPair = mode == .volcengineDoubao && cfg.volcAuthMode == .appKeyPair
        for slot in SecretSlot.allCases where slot == .primary || needsPair {
            let key = SecretCacheKey(mode: mode, slot: slot, storage: .keychain)
            secretPresenceCache[key] = secretStore.hasSecret(mode: mode, slot: slot, storage: .keychain)
        }
    }

    func refreshAllCloudSecretPresence() {
        for mode in ASREngineMode.cloudProviders {
            refreshSecretPresence(for: mode)
        }
    }

    // MARK: - AI Polish Presets, Secrets & Controls (Issue #11)

    func rewriteConfig(for presetID: String? = nil) -> RewriteProviderConfig {
        settings.rewriteConfig(for: presetID)
    }

    func hasConfiguredLLMSecret(for presetID: String) -> Bool {
        let cfg = settings.rewriteConfig(for: presetID)
        switch cfg.credentialMode {
        case .environment:
            let envName = cfg.apiKeyEnvVar.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !envName.isEmpty else { return false }
            return !(ProcessInfo.processInfo.environment[envName]?.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ?? true)
        case .sessionOnly:
            return secretStore.hasLLMSecret(presetID: cfg.account(presetID), storage: .sessionOnly)
        case .keychain:
            let key = LLMSecretCacheKey(presetID: cfg.account(presetID), storage: .keychain)
            return llmSecretPresenceCache[key] ?? false
        }
    }

    func refreshLLMSecretPresence(for presetID: String) {
        let cfg = settings.rewriteConfig(for: presetID)
        guard cfg.credentialMode == .keychain else { return }
        let key = LLMSecretCacheKey(presetID: cfg.account(presetID), storage: .keychain)
        llmSecretPresenceCache[key] = secretStore.hasLLMSecret(presetID: cfg.account(presetID), storage: .keychain)
    }

    func refreshActiveRewriteSecret() {
        let preset = settings.activeRewritePreset
        if settings.rewriteConfig(for: preset.id).reuseASRKey, let asrMode = preset.reusableASR {
            refreshSecretPresence(for: asrMode)
        } else if !preset.isLocal {
            refreshLLMSecretPresence(for: preset.id)
        }
    }

    func refreshAllLLMSecretPresence() {
        refreshAllCloudSecretPresence()
        for preset in RewritePresetCatalog.shared.presets where !preset.isLocal {
            let key = LLMSecretCacheKey(presetID: settings.rewriteConfig(for: preset.id).account(preset.id), storage: .keychain)
            llmSecretPresenceCache[key] = secretStore.hasLLMSecret(presetID: settings.rewriteConfig(for: preset.id).account(preset.id), storage: .keychain)
        }
    }

    @discardableResult
    func saveLLMSecret(_ value: String, for presetID: String) -> Bool {
        let cfg = settings.rewriteConfig(for: presetID)
        let preset = RewritePresetCatalog.shared.preset(id: presetID)
        guard cfg.credentialMode != .environment else {
            showBanner(uiText("当前为环境变量模式，请在终端中设置 \(cfg.apiKeyEnvVar)"))
            return false
        }
        let trimmed = value.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            showBanner(uiText("请先粘贴有效的密钥"))
            return false
        }
        do {
            try secretStore.saveLLM(trimmed, presetID: cfg.account(presetID), storage: cfg.credentialMode)
            llmSecretPresenceCache[LLMSecretCacheKey(presetID: cfg.account(presetID), storage: cfg.credentialMode)] = true
            forgetRewriteTest(of: presetID)
            let whereText = cfg.credentialMode == .keychain ? uiText("macOS 钥匙串") : uiText("本次会话内存")
            showBanner(uiText("已将「\(preset.localizedShortTitle)」润色密钥存入\(whereText)"))
            return true
        } catch {
            showBanner(error.localizedDescription)
            return false
        }
    }

    func clearLLMSecret(for presetID: String) {
        let cfg = settings.rewriteConfig(for: presetID)
        let preset = RewritePresetCatalog.shared.preset(id: presetID)
        do {
            try secretStore.deleteLLM(presetID: cfg.account(presetID), storage: cfg.credentialMode)
            llmSecretPresenceCache[LLMSecretCacheKey(presetID: cfg.account(presetID), storage: cfg.credentialMode)] = false
            forgetRewriteTest(of: presetID)
            showBanner(uiText("已清除「\(preset.localizedShortTitle)」润色密钥"))
        } catch {
            showBanner(error.localizedDescription)
        }
    }

    /// A test only vouches for the key it was made with.
    private func forgetRewriteTest(of presetID: String) {
        guard settings.rewritePresetID == presetID else { return }
        rewriteTestOutcome = nil
        lastPolishStatus = nil
        lastPolishFailed = false
    }

    func selectRewritePreset(_ presetID: String) {
        rewriteTestTask?.cancel()
        rewriteTestTask = nil
        rewriteTestRequestID = UUID()
        isTestingRewrite = false
        localLLMProbeTask?.cancel()
        localLLMProbeTask = nil
        localLLMProbeRequestID = UUID()
        isProbingLocalLLM = false
        settings.selectRewritePreset(presetID)
        rewriteTestOutcome = nil
        localLLMProbeResult = nil
        lastPolishStatus = nil
        lastPolishFailed = false
        refreshLLMSecretPresence(for: presetID)
        persistSettings()
    }

    func updateRewriteConfig(for presetID: String, mutate: (inout RewriteProviderConfig) -> Void) {
        let old = settings.rewriteConfig(for: presetID)
        var cfg = old
        mutate(&cfg)
        guard !cfg.endpoint.contains(where: { "?#@".contains($0) }) else {
            showBanner(uiText("请勿在接口地址中填写查询参数、账号或密钥"))
            return
        }
        settings.setRewriteConfig(cfg, for: presetID)
        if cfg.endpoint != old.endpoint { refreshLLMSecretPresence(for: presetID) }
        if cfg != old && settings.rewritePresetID == presetID {
            rewriteTestTask?.cancel()
            rewriteTestTask = nil
            rewriteTestRequestID = UUID()
            isTestingRewrite = false
            rewriteTestOutcome = nil
            lastPolishStatus = nil
            lastPolishFailed = false
        }
        persistSettings()
    }

    func isRewriteConfiguredCached(for presetID: String? = nil, config: RewriteProviderConfig? = nil) -> Bool {
        let id = presetID ?? settings.rewritePresetID
        let preset = RewritePresetCatalog.shared.preset(id: id)
        let cfg = config ?? settings.rewriteConfig(for: id)
        let ep = settings.effectiveRewriteEndpoint(for: id, config: cfg)
        let model = cfg.model.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !ep.isEmpty, !model.isEmpty,
              let url = URL(string: ep), EngineEndpoint.allowed(url) else {
            return false
        }
        if EngineEndpoint.loopback(url) { return true }
        if cfg.reuseASRKey, let asrMode = preset.reusableASR, settings.canReuseSpeechKey(for: id, config: cfg) {
            return hasConfiguredSecret(for: asrMode, slot: .primary)
        }
        switch cfg.credentialMode {
        case .environment:
            let envName = cfg.apiKeyEnvVar.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !envName.isEmpty else { return false }
            return !(ProcessInfo.processInfo.environment[envName]?.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ?? true)
        case .sessionOnly:
            return secretStore.hasLLMSecret(presetID: cfg.account(id), storage: .sessionOnly)
        case .keychain:
            return llmSecretPresenceCache[LLMSecretCacheKey(presetID: cfg.account(id), storage: .keychain)] ?? false
        }
    }

    var aiPolishStatusSummary: String {
        guard settings.aiPolishEnabled else { return uiText("关") }
        if let status = lastPolishStatus, !status.isEmpty { return status }
        let preset = settings.activeRewritePreset
        return isRewriteConfiguredCached()
            ? preset.localizedShortTitle
            : uiText("待配置")
    }

    func openRewriteSettings() {
        selectedSection = .engines
        enginesUI.page = .polish
        if !isRewriteConfiguredCached() {
            enginesUI.viewedPresetID = nil
            enginesUI.modelPickerOpen = true
        }
        refreshAllLLMSecretPresence()
        reopenMainWindow?()
        if systemHooksEnabled {
            NSApp.activate(ignoringOtherApps: true)
        }
    }

    private func askForRewriteService() {
        openRewriteSettings()
        let preset = settings.activeRewritePreset
        showBanner(preset.isLocal
            ? uiText("请先在下方选择或填写 \(preset.localizedShortTitle) 模型")
            : uiText("请先在下方填写 \(preset.localizedShortTitle) API Key 或复用已有 ASR Key"))
    }

    /// Nil inserts what was said. Without a service it opens the settings and changes nothing.
    func chooseEverydayTranslation(_ language: TranslationLanguage?) {
        if language != nil {
            refreshAllLLMSecretPresence()
            guard pipeline.isRewriteConfigured() else { return askForRewriteService() }
        }
        settings.dictationTranslation = language
        persistSettings()
    }

    /// A tone needs AI polish, so choosing one turns that on.
    func chooseEverydayTone(_ tone: RewriteToneStyle) {
        if tone != .none, !settings.aiPolishEnabled {
            toggleAIPolish(true)
            guard settings.aiPolishEnabled else { return }
        }
        settings.rewriteToneStyle = tone
        persistSettings()
    }

    func toggleAIPolish(_ enabled: Bool) {
        if enabled {
            refreshAllLLMSecretPresence()
            if !pipeline.isRewriteConfigured() {
                settings.aiPolishEnabled = false
                settings.syncLegacyRewriteFields()
                persistSettings()
                askForRewriteService()
                return
            }
            settings.aiPolishEnabled = true
            lastPolishFailed = false
            settings.syncLegacyRewriteFields()
            persistSettings()
            let preset = settings.activeRewritePreset
            switch settings.rewriteTriggerMode {
            case .always:
                showBanner(uiText("已开启 AI 润色（\(preset.localizedShortTitle) · 全部句子自动触发）"))
            case .duration:
                showBanner(uiText("已开启 AI 润色（\(preset.localizedShortTitle) · ≥\(settings.rewriteMinDurationSeconds) 秒自动触发）"))
            case .chars:
                showBanner(uiText("已开启 AI 润色（\(preset.localizedShortTitle) · ≥\(settings.rewriteMinChars) 字自动触发）"))
            }
        } else {
            settings.aiPolishEnabled = false
            if !commitPendingDirectPolishIfAny() { cancelPolish() }
            lastPolishStatus = nil
            lastPolishFailed = false
            settings.syncLegacyRewriteFields()
            persistSettings()
            showBanner(uiText("已关闭 AI 润色（仅使用本地规则）"))
        }
    }

    func testRewriteConnection() async {
        guard !isTestingRewrite else { return }
        let reqID = UUID()
        rewriteTestRequestID = reqID
        isTestingRewrite = true
        rewriteTestOutcome = nil
        let presetTitle = settings.activeRewritePreset.localizedShortTitle
        let rewriter = pipeline.makeOpenAIRewriter(timeoutSeconds: 12)
        let task = Task { [weak self] in
            let outcome = await rewriter.testConnection()
            guard let self, !Task.isCancelled, self.rewriteTestRequestID == reqID else { return }
            self.isTestingRewrite = false
            self.rewriteTestTask = nil
            self.rewriteTestOutcome = outcome
            if outcome.ok {
                if outcome.qualityNote != nil {
                    self.lastPolishFailed = true
                    self.lastPolishStatus = uiText("AI 改动较大，已用规则版")
                } else {
                    self.lastPolishFailed = false
                    self.lastPolishStatus = String(format: "%@ · %.1fs", presetTitle, Double(outcome.latencyMs) / 1000.0)
                }
            } else {
                self.lastPolishFailed = true
                self.lastPolishStatus = uiText("测试失败")
            }
        }
        rewriteTestTask = task
        await withTaskCancellationHandler {
            await task.value
        } onCancel: {
            task.cancel()
        }
    }

    func probeLocalLLMModels(for presetID: String) async {
        guard !isProbingLocalLLM else { return }
        let reqID = UUID()
        localLLMProbeRequestID = reqID
        isProbingLocalLLM = true
        let preset = RewritePresetCatalog.shared.preset(id: presetID)
        let cfg = settings.rewriteConfig(for: presetID)
        let task = Task { [weak self] in
            let res = await OpenAICompatibleRewriter.probeLocalModels(for: preset, customEndpoint: cfg.endpoint)
            guard let self, !Task.isCancelled, self.localLLMProbeRequestID == reqID,
                  self.settings.rewritePresetID == presetID else { return }
            self.isProbingLocalLLM = false
            self.localLLMProbeTask = nil
            self.localLLMProbeResult = res
            if res.reachable {
                self.updateRewriteConfig(for: presetID) { c in
                    if let ep = res.endpoint { c.endpoint = ep }
                    if c.model.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty, let first = res.models.first {
                        c.model = first
                    }
                }
            }
        }
        localLLMProbeTask = task
        await withTaskCancellationHandler {
            await task.value
        } onCancel: {
            task.cancel()
        }
    }

    @discardableResult
    func saveSecret(_ value: String, for mode: ASREngineMode, slot: SecretSlot = .primary) -> Bool {
        guard mode.isCloud else { return false }
        let cfg = settings.cloudConfig(for: mode)
        guard cfg.credentialMode != .environment else {
            showBanner(uiText("当前为环境变量模式，请在终端中设置 \(cfg.apiKeyEnvVar)"))
            return false
        }
        guard mode.acceptsEndpoint(cfg.endpoint) else {
            showBanner(uiText("请先检查接口地址或恢复默认参数"))
            return false
        }
        let trimmed = value.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            showBanner(uiText("请先粘贴有效的密钥"))
            return false
        }
        do {
            if mode == .openAICompatibleCloud && !settings.credentialMatchesEndpoint(for: mode, config: cfg) {
                // Invalidate the old association on disk before replacing the shared custom slot.
                settings.customCredentialEndpoints.removeValue(forKey: cfg.credentialMode.rawValue)
                guard persistSettings() else { return false }
            }
            try secretStore.save(trimmed, mode: mode, slot: slot, storage: cfg.credentialMode)
            if mode == .openAICompatibleCloud {
                settings.customCredentialEndpoints[cfg.credentialMode.rawValue] = cfg.endpoint
                guard persistSettings() else { return false }
            }
            secretPresenceCache[SecretCacheKey(mode: mode, slot: slot, storage: cfg.credentialMode)] = true
            let whereText = cfg.credentialMode == .keychain ? uiText("macOS 钥匙串") : uiText("本次会话内存")
            showBanner(uiText("已将「\(mode.shortTitle)」密钥存入\(whereText)"))
            Task { await refreshEngineHealth() }
            return true
        } catch {
            showBanner(error.localizedDescription)
            return false
        }
    }

    func clearSecret(for mode: ASREngineMode, slot: SecretSlot = .primary) {
        guard mode.isCloud else { return }
        let cfg = settings.cloudConfig(for: mode)
        guard cfg.credentialMode != .environment else { return }
        do {
            try secretStore.delete(mode: mode, slot: slot, storage: cfg.credentialMode)
            secretPresenceCache[SecretCacheKey(mode: mode, slot: slot, storage: cfg.credentialMode)] = false
            showBanner(uiText("已清除「\(mode.shortTitle)」\(cfg.credentialMode.title)中的密钥"))
            Task { await refreshEngineHealth() }
        } catch {
            showBanner(error.localizedDescription)
        }
    }

    func completeOnboarding() {
        settings.hasCompletedOnboarding = true
        showOnboarding = false
        persistSettings()
        if systemHooksEnabled {
            Task { await refreshEngineHealth() }
        }
    }

    func attachHUDController() {
        guard hudController == nil else { return }
        hudController = FloatingHUDController(viewModel: self)
    }

    func syncFromStore() {
        // Seal a manual edit before asynchronous learning can change its result.
        if let i = lexiconUndoStack.indices.last, lexiconUndoStack[i].after == nil {
            lexiconUndoStack[i].after = (store.entries, store.learned, store.associations)
        }
        entries = store.entries
        associations = store.associations
        history = store.history
        settings = store.settings
        QingYuTheme.currentPalette = settings.palette
        QingYuTheme.pearl = settings.pearl
        applyAppearance()
    }

    func applyAppearance() {
        guard systemHooksEnabled else { return }
        switch settings.appearanceMode {
        case .system: NSApp?.appearance = nil
        case .light: NSApp?.appearance = NSAppearance(named: .aqua)
        case .dark: NSApp?.appearance = NSAppearance(named: .darkAqua)
        }
    }

    /// False when the settings did not reach the disk.
    @discardableResult
    func persistSettings() -> Bool { saveSettings(shortcutAlreadyRegistered: false) }

    @discardableResult
    private func saveSettings(shortcutAlreadyRegistered: Bool) -> Bool {
        let changedURLs = [(settings.localQwenURL, store.settings.localQwenURL),
                           (settings.remoteLLMEndpoint, store.settings.remoteLLMEndpoint)]
        if changedURLs.contains(where: { new, old in new != old && new.contains(where: { "?#@".contains($0) }) }) {
            settings.localQwenURL = store.settings.localQwenURL
            settings.remoteLLMEndpoint = store.settings.remoteLLMEndpoint
            showBanner(uiText("请勿在接口地址中填写查询参数、账号或密钥"))
            return false
        }
        let managedRewriteChange = settings.rewritePresetID != store.settings.rewritePresetID
            || settings.rewriteProviderConfigs != store.settings.rewriteProviderConfigs
        if !managedRewriteChange && settings.remoteLLMEndpoint != store.settings.remoteLLMEndpoint {
            settings.allowExternalTextPolish = false
            if settings.remoteLLMKeyEnvVar == store.settings.remoteLLMKeyEnvVar {
                settings.remoteLLMKeyEnvVar = ""
            }
        }
        QingYuTheme.currentPalette = settings.palette
        QingYuTheme.pearl = settings.pearl
        applyAppearance()
        if !settings.useWindowContext || !settings.fixSoundAlikes || settings.privateAppBundleIDs != store.settings.privateAppBundleIDs {
            windowContext.cancel()
        }
        if !settings.learnFromEdits || settings.privateAppBundleIDs != store.settings.privateAppBundleIDs {
            discardEditTracking()
        }
        let hotkeyChanged = settings.hotkeyPreset != store.settings.hotkeyPreset
            || settings.activeHotkey != store.settings.activeHotkey
        let engineChanged = settings.asrMode != store.settings.asrMode
            || settings.localQwenURL != store.settings.localQwenURL
            || settings.allowExternalAudioUpload != store.settings.allowExternalAudioUpload
            || settings.consentedCloudProviders != store.settings.consentedCloudProviders
            || settings.cloudProviderConfigs != store.settings.cloudProviderConfigs
        if engineChanged || !settings.xasrInlinePreview { endXASRPreview() }
        if engineChanged {
            agentMessage = nil
            engineHealth = .unknown
        }
        store.settings = settings
        let saved = store.saveSettings()
        if let problem = store.lastPersistenceError { showBanner(problem) }
        if systemHooksEnabled && !shortcutAlreadyRegistered && !capturingHotkey && (hotkeyChanged || hotkeyRegistrationFailed) {
            hotkeyRegistrationFailed = !hotkeyManager.configure(preset: settings.hotkeyPreset, custom: settings.activeHotkey)
        }
        syncCancellationHotkey()
        syncActionHotkeys()
        updateSandboxLiveAssociations()
        return saved
    }

    func beginHotkeyCapture(for role: ShortcutRole = .dictation) {
        shortcutRole = role
        shortcutWindow = NSApp?.keyWindow
        shortcutError = nil
        pendingModifier = nil
        hotkeyDraft = nil
        capturingHotkey = true
        syncCancellationHotkey()
        syncActionHotkeys()
        hotkeyManager.unregisterAll()
    }

    func cancelHotkeyCapture() {
        shortcutError = nil
        guard capturingHotkey else { return }
        capturingHotkey = false
        defer { syncCancellationHotkey(); syncActionHotkeys() }
        pendingModifier = nil
        hotkeyDraft = nil
        shortcutWindow = nil
        if systemHooksEnabled {
            hotkeyRegistrationFailed = !hotkeyManager.configure(preset: settings.hotkeyPreset, custom: settings.activeHotkey)
        }
    }

    func recordShortcut(_ event: NSEvent) {
        if event.keyCode == 53 {
            cancelHotkeyCapture()
            return
        }
        defer {
            if capturingCancelKey, var binding = hotkeyDraft {
                binding.hold = false
                hotkeyDraft = binding
                shortcutError = settings.conflictsWithTrigger(binding) ? uiText("与听写快捷键重复") : nil
            }
            if let capturingAction, let hotkeyDraft { shortcutError = settings.shortcutProblem(hotkeyDraft, for: capturingAction) }
        }
        if event.type == .flagsChanged {
            shortcutError = nil
            if CustomHotkey.modifierIsDown(event) {
                pendingModifier = event.keyCode
            } else if event.keyCode == pendingModifier {
                pendingModifier = nil
                if let single = CustomHotkey.capture(event), single.isValid { hotkeyDraft = single }
            }
        } else if event.type == .keyDown && !event.isARepeat {
            pendingModifier = nil
            hotkeyDraft = CustomHotkey.capture(event)
            let prior = capturingAction.map { settings.hotkey(for: $0) } ?? settings.customHotkey
            if let prior, hotkeyDraft != nil { hotkeyDraft?.hold = prior.hold }
            shortcutError = hotkeyDraft == nil ? uiText("未识别这个按键，请换一个") : nil
        }
    }

    func chooseCancelHotkey(_ shortcut: CustomHotkey?) {
        if let shortcut {
            guard shortcut.isValid, !settings.conflictsWithTrigger(shortcut) else {
                shortcutError = uiText("与听写快捷键重复")
                return
            }
            settings.cancelHotkey = CustomHotkey(key: shortcut.key, modifiers: shortcut.modifiers, hold: false)
        } else {
            settings.cancelHotkey = nil
        }
        cancelHotkeyCapture()
        persistSettings()
    }

    func chooseShortcut(_ shortcut: CustomHotkey, for action: DictationAction) {
        shortcutRole = .action(action)
        if let problem = settings.shortcutProblem(shortcut, for: action) {
            shortcutError = problem
            return
        }
        // Probe the new registration before replacing a working saved binding.
        registeredShortcuts.removeAll { $0.action == action }
        if systemHooksEnabled && !actionKeyManager(for: action).configure(preset: settings.hotkeyPreset, custom: shortcut) {
            cancelHotkeyCapture()
            syncActionHotkeys()
            shortcutError = uiText("当前快捷键与其他应用冲突，请换一个组合")
            return
        }
        settings.setHotkey(shortcut, for: action)
        cancelHotkeyCapture()
        persistSettings()
        refreshActiveRewriteSecret()
    }

    /// Clears the key of a shortcut that is always listed, and removes any other.
    func removeShortcut(for action: DictationAction) {
        cancelHotkeyCapture()
        settings.removeShortcut(for: action)
        persistSettings()
    }

    func changeShortcut(_ action: DictationAction, to other: DictationAction) {
        if capturingAction == action, !settings.dictationShortcuts.contains(where: { $0.action == action }) {
            shortcutRole = .action(other) // Being added, so there is nothing to change yet.
            return
        }
        cancelHotkeyCapture()
        settings.changeShortcut(action, to: other)
        persistSettings()
    }

    func changeShortcutHold(_ hold: Bool, for action: DictationAction) {
        if capturingAction == action { hotkeyDraft?.hold = hold }
        else if var saved = settings.hotkey(for: action) {
            saved.hold = hold
            chooseShortcut(saved, for: action)
        }
    }

    func chooseCustomHotkey(_ shortcut: CustomHotkey) {
        guard shortcut.isValid else { return }
        shortcutRole = .dictation
        // Probe the new registration before replacing a working saved binding.
        if systemHooksEnabled && !hotkeyManager.configure(preset: settings.hotkeyPreset, custom: shortcut) {
            if capturingHotkey { cancelHotkeyCapture() }
            else { hotkeyRegistrationFailed = !hotkeyManager.configure(preset: settings.hotkeyPreset, custom: settings.activeHotkey) }
            shortcutError = uiText("当前快捷键与其他应用冲突，请换一个组合")
            return
        }
        capturingHotkey = false
        shortcutWindow = nil
        shortcutError = nil
        hotkeyDraft = nil
        pendingModifier = nil
        settings.customHotkey = shortcut
        settings.useCustomHotkey = true
        settings.hotkeyMode = shortcut.hold ? .pushToTalk : .toggle
        hotkeyRegistrationFailed = false
        saveSettings(shortcutAlreadyRegistered: true)
    }

    func changeShortcutHold(_ hold: Bool) {
        if capturingHotkey { hotkeyDraft?.hold = hold }
        else if var saved = settings.customHotkey {
            saved.hold = hold
            chooseCustomHotkey(saved)
        }
    }

    func selectHotkeyPreset(_ preset: HotkeyPreset) {
        cancelHotkeyCapture()
        settings.useCustomHotkey = false
        settings.hotkeyPreset = preset
        settings.hotkeyMode = (preset == .rightOptionHold) ? .pushToTalk : .toggle
        persistSettings()
    }

    var displayedDataDirectory: String {
        systemHooksEnabled ? store.dataDirectory.path : "~/Library/Application Support/QingYuIME"
    }

    func refreshPermissions() {
        guard systemHooksEnabled else { return }
        micPermission = AudioRecorder.permissionState()
        accessibilityTrusted = TextInjector.isAccessibilityTrusted()
    }

    func requestMicrophonePermission() {
        Task {
            _ = await AudioRecorder.requestPermission()
            refreshPermissions()
        }
    }

    func requestAccessibilityPermission() {
        TextInjector.requestAccessibilityPrompt()
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.8) {
            self.refreshPermissions()
        }
    }

    func openMicrophoneSettings() {
        TextInjector.openPrivacyPane("Privacy_Microphone")
    }

    func openAccessibilitySettings() {
        TextInjector.openPrivacyPane("Privacy_Accessibility")
    }

    func refreshEngineHealth() async {
        if !systemHooksEnabled && !store.settings.asrMode.isCloud {
            return
        }
        syncLocalAgent()
        let requestID = UUID()
        healthRequestID = requestID
        let snapshot = store.settings
        isCheckingHealth = true
        let status = await pipeline.makeASRClient(metadataOnly: true).checkHealth()
        var detected: LocalASRInstallation?
        if snapshot.asrMode == .localQwenHTTP && !status.isHealthy && localAgent != .unavailable &&
            LocalQwenASRClient.isDefaultAddress(snapshot.localQwenURL) {
            detected = await Task.detached(priority: .utility) { LocalASRInstallation.discover() }.value
        }
        guard healthRequestID == requestID else { return }
        isCheckingHealth = false
        guard !Task.isCancelled,
              snapshot.asrMode == store.settings.asrMode,
              snapshot.localQwenURL == store.settings.localQwenURL,
              snapshot.allowExternalAudioUpload == store.settings.allowExternalAudioUpload,
              snapshot.consentedCloudProviders == store.settings.consentedCloudProviders,
              snapshot.cloudProviderConfigs == store.settings.cloudProviderConfigs else { return }
        if let detected, installation != detected { installation = detected }
        let newConflict = status.localState?.hasConflict == true && engineHealth.localState?.hasConflict != true
        engineHealth = status
        if newConflict && !showOnboarding { showBanner(status.detail) }
    }

    // MARK: - HUD Panel Control

    // A pinned launcher and a live dictation share a single nonactivating panel.
    // Showing the launcher must never cancel a pending recording or replace a draft.
    func setLauncher(_ next: LauncherState) {
        launcher = next
        guard systemHooksEnabled, !isFloatingPanelVisible else { return }
        if next == .closed {
            hudController?.hide()
        } else {
            attachHUDController()
            hudController?.show(editable: false)
        }
    }

    private func returnToLauncher() {
        isFloatingPanelVisible = false
        setLauncher(launcher == .closed ? .closed : .compact)
    }

    func showFloatingPanel(_ visible: Bool) {
        guard systemHooksEnabled else { return }
        attachHUDController()
        isFloatingPanelVisible = visible
        if visible {
            if hudMode == .hidden {
                simulateRawText(sandboxRawInput, scene: sandboxScene, showPanel: true, previewOnly: true)
            } else {
                let editable: Bool
                if case .candidates = hudMode { editable = true } else { editable = false }
                hudController?.show(editable: editable)
            }
        } else {
            returnToLauncher()
        }
    }

    private func setHUDMode(_ mode: HUDMode, openPanel: Bool, resetDrawer: Bool = true) {
        candidateWarning = nil
        pasteTask?.cancel()
        pasteTask = nil
        toastDismissTask?.cancel()
        if resetDrawer { activeDrawer = nil }
        activeToastMenu = nil
        hudMode = mode
        if mode == .hidden { presentWaitingNotice() }
        let editable: Bool
        switch mode {
        case .candidates: editable = true
        default: editable = false
        }
        let requiresAction: Bool
        switch mode {
        case .error, .focusMismatch, .candidates: requiresAction = true
        default: requiresAction = false
        }
        if isQuietlyDone {
            returnToLauncher()
        } else if openPanel && (settings.showFloatingHUD || requiresAction || launcher != .closed) && systemHooksEnabled {
            attachHUDController()
            isFloatingPanelVisible = true
            hudController?.show(editable: editable)
        } else if mode == .hidden {
            returnToLauncher()
        } else {
            refreshFloatingPanelSizeIfVisible(editable: editable)
        }
    }

    /// The text is in place and there is nothing to choose, so nobody needs to be told.
    var isQuietlyDone: Bool {
        guard case .committed(let toast) = hudMode else { return false }
        return !settings.showPasteNotice && toast.isPasteRequest && toast.latePolishedText == nil
    }

    func toggleDrawer(_ drawer: HUDDrawer) {
        if activeDrawer == drawer {
            activeDrawer = nil
        } else {
            activeDrawer = drawer
        }
        refreshFloatingPanelSizeIfVisible(editable: true)
    }

    private func refreshFloatingPanelSizeIfVisible(editable: Bool? = nil) {
        guard isFloatingPanelVisible || launcher != .closed else { return }
        if let editable { hudController?.setEditable(editable && isFloatingPanelVisible) }
        DispatchQueue.main.async {
            self.hudController?.resizeAndPosition()
        }
    }

    private func cancelPolishTasks(clearPending: Bool = true) {
        polishTask?.cancel()
        polishTask = nil
        polishTimerTask?.cancel()
        polishTimerTask = nil
        polishRequestID = UUID()
        directPolishToastID = nil
        if clearPending {
            pendingDirectPolish = nil
        }
    }

    @discardableResult
    private func commitPendingDirectPolishIfAny() -> Bool {
        guard let pending = pendingDirectPolish else { return false }
        pendingDirectPolish = nil
        directPolishCommitted = true
        cancelPolishTasks(clearPending: false)
        lastPolishFailed = false
        lastPolishStatus = pending.session.action?.cancelled ?? uiText("已取消润色")
        insertUnpolished(pending.session, inSandbox: pending.inSandbox, warning: showingOriginal(pending.session.action?.cancelled))
        return true
    }

    /// Falls back to the local version. After a feature shortcut the original is shown but never typed by itself.
    private func insertUnpolished(_ session: CandidateSession, inSandbox: Bool, warning: String) {
        guard session.action != nil else {
            commitText(session.editedText, from: session, style: session.primaryStyle,
                       inSandbox: inSandbox, showToast: true, automatic: true)
            return
        }
        recordingCommitStyle = nil
        setHUDMode(.candidates(session), openPanel: !inSandbox || isFloatingPanelVisible, resetDrawer: true)
        showCandidateWarning(warning)
    }

    private func showingOriginal(_ reason: String?) -> String { uiText("\(reason ?? "")，这是原文") }

    private func preservePendingDirectPolishIfAny() {
        guard let pending = pendingDirectPolish else { return }
        pendingDirectPolish = nil
        directPolishCommitted = true
        cancelPolishTasks(clearPending: false)
        let text = pending.session.editedText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return }
        let session = pending.session
        if session.isPrivateApp || pipeline.isPrivateApp(bundleID: session.activeBundleID) {
            keepInMemory(session)
            return
        }
        let lastID = lastHistoryRecordID
        let saved = recordHistory(text: session.editedText, session: session, style: session.primaryStyle)
        lastHistoryRecordID = lastID
        let copied = injector.copyToClipboard(session.editedText)
        if saved {
            showBanner(copied ? uiText("已保留上一段规则版到历史与剪贴板") : uiText("上一段听写已保存到历史记录"))
        } else {
            keepInMemory(session, error: store.lastPersistenceError)
        }
    }

    private func keepInMemory(_ result: CandidateSession, error: String? = nil) {
        var session = result
        session.isPolishing = false
        unconfirmedResults.append(session)
        showBanner(error ?? uiText("上一段文字尚未上屏，可在历史记录页取回"))
    }

    /// Recognition deletes its audio on success, so an unconfirmed result exists only in the HUD.
    /// Starting something new must not throw it away. Closing it explicitly still does.
    private func preserveUnconfirmedResultIfAny() {
        var session: CandidateSession
        let style: CandidateStyle
        switch hudMode {
        case .candidates(let current):
            (session, style) = (current, current.primaryStyle)
        case .focusMismatch(let prompt):
            (session, style) = (prompt.session, prompt.style)
            session.editedText = prompt.text
        default: return
        }
        // Typed samples are still in the sandbox input, and an imported file is still on disk.
        guard session.audioDurationMs > 0,
              !session.editedText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return }
        if session.isPrivateApp || pipeline.isPrivateApp(bundleID: session.activeBundleID) {
            keepInMemory(session)
        } else {
            let lastID = lastHistoryRecordID
            let saved = recordHistory(text: session.editedText, session: session, style: style)
            lastHistoryRecordID = lastID
            if saved {
                showBanner(uiText("上一段听写已保存到历史记录"))
            } else {
                keepInMemory(session, error: store.lastPersistenceError)
            }
        }
    }

    func restoreUnconfirmedResult() {
        guard let session = unconfirmedResult, canReplaceHUD else { return }
        unconfirmedResults.removeFirst()
        detachPreviousRecording()
        dismissHUD()
        activeRecordingTargetSandbox = session.target == nil
        capturedTarget = session.target
        setHUDMode(.candidates(session), openPanel: true)
    }

    func discardUnconfirmedResult() { if !unconfirmedResults.isEmpty { unconfirmedResults.removeFirst() } }

    private var canReplaceHUD: Bool {
        guard !recorder.isRecording, startTask == nil, pasteTask == nil else { return false }
        switch hudMode {
        case .hidden, .committed, .error: return true
        default: return false
        }
    }

    private func isPrivate(_ clip: PendingRecording) -> Bool {
        clip.target.map { pipeline.isPrivateApp(bundleID: $0.bundleID) } == true
    }

    /// Offers speech from an earlier run again. Its app and service are unknown, so it never
    /// goes online and is never pasted without confirmation.
    func recoverRecordings(in folder: URL = AudioRecorder.folder) {
        let local = AudioDestination(settings: settings, location: .local)
        let found = AudioRecorder.leftovers(in: folder)
        pendingRecordings += found.map {
            PendingRecording(url: $0.url, durationMs: $0.durationMs, sandbox: true, target: nil, destination: local, focus: nil)
        }
        if !found.isEmpty { showBanner(uiText("上次有 \(found.count) 段录音未完成识别，可在历史记录页处理")) }
    }

    /// The microphone must not stay open unattended. Keep what was said, and let the user confirm it.
    func interruptRecording(_ notice: String) {
        guard recorder.isRecording else {
            if startTask != nil { dismissHUD() }
            return
        }
        hotkeyManager.cancelHeldPress()
        actionKeyManagers.values.forEach { $0.cancelHeldPress() }
        recordingCommitStyle = .candidateBar
        interruptionNotice = notice
        stopRecordingAndTranscribe()
    }

    private func endXASRPreview() {
        previewTask?.cancel()
        previewTask = nil
        inlinePreview?.clear()
        inlinePreview = nil
    }

    private func beginXASRStream(_ client: LocalQwenASRClient, file: URL) {
        guard canPreviewXASR && settings.xasrInlinePreview else {
            Task { await client.startXASRStream(file) }
            return
        }
        let preview = XASRInlinePreview(target: capturedTarget, focus: recordingFocus) { [weak self] text in
            guard let self, text != previewFallback else { return }
            let resize = text.isEmpty != previewFallback.isEmpty
            previewFallback = text
            if resize { refreshFloatingPanelSizeIfVisible() }
        }
        inlinePreview = preview
        previewTask = Task {
            await client.startXASRStream(file) { text in
                guard !Task.isCancelled else { return }
                await preview.update(text)
            }
            if !Task.isCancelled { preview.clear() }
        }
    }

    func dismissHUD(discardPreservedAudio: Bool = true) {
        windowContext.cancel()
        endXASRPreview()
        if commitPendingDirectPolishIfAny() {
            return
        }
        startTask?.cancel()
        startTask = nil
        transcriptionTask?.cancel()
        transcriptionTask = nil
        cancelPolishTasks()
        if recorder.isRecording {
            recorder.cancel()
        }
        if discardPreservedAudio {
            recordingFocus = nil
            recordingCommitStyle = nil
            clearPreservedAudio()
        }
        setHUDMode(.hidden, openPanel: false)
    }

    func cancelTranscription() {
        if case .transcribing(_, let location, let isPolishing) = hudMode,
           !isPolishing,
           let url = preservedAudioURL,
           FileManager.default.fileExists(atPath: url.path) {
            startTask?.cancel()
            startTask = nil
            transcriptionTask?.cancel()
            transcriptionTask = nil
            cancelPolishTasks()
            let info = HUDErrorInfo(
                kind: .generic,
                title: uiText("已取消识别"),
                message: uiText("已取消识别，录音已暂存，可点击「重试识别」重新转写。"),
                location: location,
                canRetryAudio: true,
                canRetryRecording: true,
                canOpenMicSettings: false,
                canOpenAccessibilitySettings: false,
                canRecheckEngine: false,
                preservedText: nil
            )
            setHUDMode(.error(info), openPanel: !preservedAudioSandbox || isFloatingPanelVisible)
            return
        }
        dismissHUD()
    }

    private func clearPreservedAudio() {
        if let url = preservedAudioURL {
            try? FileManager.default.removeItem(at: url)
            preservedAudioURL = nil
        }
        preservedAudioDurationMs = 0
        sandboxInputAtCapture = nil
    }

    // MARK: - Recording & Transcription (with preserved audio & cancel)

    func toggleRecording(inSandbox: Bool) {
        if recorder.isRecording || startTask != nil {
            stopRecordingAndTranscribe()
        } else {
            startRecording(inSandbox: inSandbox)
        }
    }

    // A completed ASR request belongs to its original recording. It must never type
    // over the next utterance or change the current paste/undo target.
    private func detachPreviousRecording() {
        guard let url = preservedAudioURL, let destination = recordingDestination else { return }
        let clip = PendingRecording(url: url, durationMs: preservedAudioDurationMs,
            sandbox: preservedAudioSandbox, target: capturedTarget, destination: destination, focus: recordingFocus,
            action: recordingAction)
        if case .transcribing(_, _, false) = hudMode, let task = transcriptionTask {
            finishing[url] = (task, clip)
            transcriptionTask = nil
        } else if case .error(let info) = hudMode, info.kind == .emptyTranscript, Self.isDisposableSilence(clip.durationMs) {
            try? FileManager.default.removeItem(at: url)
        } else {
            pendingRecordings.append(clip)
        }
        preservedAudioURL = nil
    }

    /// A short clip without speech has nothing to recover. Longer ones may be an engine fault.
    static func isDisposableSilence(_ durationMs: Int) -> Bool { durationMs < 10_000 }

    func discardPendingRecordings() {
        for clip in pendingRecordings { try? FileManager.default.removeItem(at: clip.url) }
        pendingRecordings.removeAll()
    }

    /// Copies the audio out, so speech survives even when no engine can recognize it.
    func exportPendingRecordings(to folder: URL) {
        let formatter = DateFormatter()
        formatter.dateFormat = "yyyy-MM-dd HH.mm.ss"
        var saved = 0
        for clip in pendingRecordings {
            let date = (try? clip.url.resourceValues(forKeys: [.contentModificationDateKey]))?.contentModificationDate ?? Date()
            let name = "QingYu \(formatter.string(from: date))"
            var target = folder.appendingPathComponent(name + ".wav")
            var n = 2
            while FileManager.default.fileExists(atPath: target.path) {
                target = folder.appendingPathComponent("\(name) \(n).wav")
                n += 1
            }
            if (try? FileManager.default.copyItem(at: clip.url, to: target)) != nil { saved += 1 }
        }
        showBanner(saved == pendingRecordings.count ? uiText("已导出 \(saved) 段录音") : uiText("部分录音导出失败，原录音仍保留"))
    }

    func retryPendingRecording() {
        guard !pendingRecordings.isEmpty, canReplaceHUD else { return }
        let clip = pendingRecordings.removeFirst()
        detachPreviousRecording()
        dismissHUD()
        capturedTarget = clip.target
        activeRecordingTargetSandbox = clip.sandbox
        recordingDestination = clip.destination
        recordingFocus = clip.focus
        recordingAction = clip.action
        recordingCommitStyle = .candidateBar
        preservedAudioURL = clip.url
        preservedAudioDurationMs = clip.durationMs
        preservedAudioSandbox = clip.sandbox
        // The history page has no result area of its own.
        if clip.sandbox { isFloatingPanelVisible = true }
        runTranscription(url: clip.url, durationMs: clip.durationMs, inSandbox: clip.sandbox,
                         target: clip.target, deleteOnSuccess: true)
    }

    /// Checked before the microphone opens, so nobody dictates a passage that cannot be handled.
    private func actionProblem(for bundleID: String) -> String? {
        if pipeline.isPrivateApp(bundleID: bundleID) { return uiText("隐私应用里的内容不发给大模型") }
        return pipeline.isRewriteConfigured() ? nil : uiText("请先在「识别与润色」的 AI 润色里选好服务并填写 Key")
    }

    /// For the ordinary key. It keeps working in private apps, where nothing is sent to a model.
    func everydayAction(for bundleID: String) -> DictationAction? {
        pipeline.isPrivateApp(bundleID: bundleID) ? nil : settings.everydayAction
    }

    // Pressed during a dictation, a feature shortcut changes what happens to that one. The last key pressed wins.
    private func switchAction(to action: DictationAction) -> Bool {
        guard recorder.isRecording || startTask != nil else { return false }
        recordingAction = action
        refreshFloatingPanelSizeIfVisible()
        return true
    }

    func toggleAction(_ action: DictationAction) {
        if switchAction(to: action) {
            // While another key is held to talk, releasing that key ends the recording as usual.
            if !isHoldingToTalk { stopRecordingAndTranscribe() }
        } else {
            startRecording(inSandbox: false, action: action)
        }
    }

    private var isHoldingToTalk: Bool { hotkeyManager.isHolding || actionKeyManagers.values.contains(where: \.isHolding) }

    func startRecording(inSandbox: Bool, action: DictationAction? = nil) {
        guard !recorder.isRecording, startTask == nil else { return }
        preservePendingDirectPolishIfAny()
        preserveUnconfirmedResultIfAny()
        detachPreviousRecording()
        dismissHUD()
        interruptionNotice = nil

        let selfBundle = Bundle.main.bundleIdentifier ?? ""
        let selfPID = ProcessInfo.processInfo.processIdentifier
        if inSandbox {
            activeRecordingTargetSandbox = true
            capturedTarget = nil
        } else if let front = TextInjector.frontmostTarget(),
                  front.pid != selfPID,
                  (selfBundle.isEmpty || front.bundleID != selfBundle) {
            activeRecordingTargetSandbox = false
            capturedTarget = front
        } else {
            activeRecordingTargetSandbox = true
            capturedTarget = nil
        }

        let appName = activeRecordingTargetSandbox ? sandboxTargetAppName : (capturedTarget?.appName ?? uiText("当前应用"))
        let bundleID = activeRecordingTargetSandbox ? "local.qingyu.sandbox" : (capturedTarget?.bundleID ?? "")
        let action = action ?? everydayAction(for: bundleID)
        recordingAction = action
        let scene: SceneMode = activeRecordingTargetSandbox
            ? sandboxScene
            : (settings.defaultScene == .auto
                ? AppSceneDetector.detect(bundleID: bundleID, appName: appName)
                : settings.defaultScene)
        recordingFocus = capturedTarget.flatMap { TextInjector.inputFocus(for: $0) }
        if recordingFocus?.secure == true {
            let info = HUDErrorInfo(kind: .generic, title: uiText("密码输入框已暂停听写"),
                                    message: uiText("未开始录音。请将光标移至普通输入框后重试。"),
                                    location: .local, canRetryAudio: false, canRetryRecording: false,
                                    canOpenMicSettings: false, canOpenAccessibilitySettings: false,
                                    canRecheckEngine: false, preservedText: nil)
            setHUDMode(.error(info), openPanel: true)
            return
        }
        if let action, let problem = actionProblem(for: bundleID) {
            let info = HUDErrorInfo(kind: .generic, title: action.language == nil ? uiText("现在不能润色") : uiText("现在不能翻译"),
                                    message: uiText("未开始录音。\(problem)。"),
                                    location: .local, canRetryAudio: false, canRetryRecording: false,
                                    canOpenMicSettings: false, canOpenAccessibilitySettings: false,
                                    canRecheckEngine: false, preservedText: nil)
            setHUDMode(.error(info), openPanel: true)
            return
        }
        let captureClient = pipeline.makeASRClient(for: bundleID, metadataOnly: true)
        let loc = captureClient.engineLocation
        let streamClient = usesXASR ? captureClient as? LocalQwenASRClient : nil
        recordingDestination = AudioDestination(settings: store.settings, location: loc)
        recordingCommitStyle = settings.commitStyle
        sandboxInputAtCapture = activeRecordingTargetSandbox ? sandboxRawInput : nil
        let isPrivate = pipeline.isPrivateApp(bundleID: bundleID)
        startTask = Task {
            defer { if !Task.isCancelled { startTask = nil } }
            do {
                try await recorder.start(isPrivate: isPrivate)
                guard !Task.isCancelled else { return }
                if let streamClient, let file = recorder.currentURL {
                    beginXASRStream(streamClient, file: file)
                }
                refreshPermissions()
                setHUDMode(.recording(appName: appName, scene: scene, location: loc), openPanel: true)
                // After the focus was recorded above, so waking the app cannot change what a paste is checked against.
                if let target = capturedTarget, watchesEdits(in: target, isPrivate: isPrivate) { editObserver.prepare(for: target) }
                if let target = capturedTarget, systemHooksEnabled, settings.useWindowContext, settings.fixSoundAlikes,
                   !isPrivate, !pipeline.isPrivateApp(bundleID: target.bundleID), !target.bundleID.isEmpty,
                   scene != .coding, action?.language == nil {
                    windowContext.start(target: target, expected: recordingFocus, entries: store.entries)
                }
                if systemHooksEnabled { pipeline.preconnect(for: bundleID, requested: action != nil) }
                if (settings.aiPolishEnabled || action != nil) && !pipeline.isPrivateApp(bundleID: bundleID) {
                    let preset = settings.activeRewritePreset
                    let cfg = settings.rewriteConfig(for: preset.id)
                    if preset.isLocal {
                        Task.detached(priority: .utility) {
                            await OpenAICompatibleRewriter.warmupLocal(preset: preset, config: cfg)
                        }
                    }
                }
            } catch {
                guard !Task.isCancelled else { return }
                refreshPermissions()
                let isMicErr = (error as? RecorderError) == .permissionDenied
                let info = HUDErrorInfo(
                    kind: isMicErr ? .noMicrophone : .generic,
                    title: isMicErr ? uiText("缺少麦克风权限") : uiText("无法启动录音"),
                    message: error.localizedDescription,
                    location: loc,
                    canRetryAudio: false,
                    canRetryRecording: !isMicErr,
                    canOpenMicSettings: isMicErr,
                    canOpenAccessibilitySettings: false,
                    canRecheckEngine: false,
                    preservedText: nil
                )
                setHUDMode(.error(info), openPanel: !inSandbox || isFloatingPanelVisible)
                showBanner(info.title)
            }
        }
    }

    func retryRecording() {
        startRecording(inSandbox: activeRecordingTargetSandbox, action: recordingAction)
    }

    func stopRecordingAndTranscribe() {
        let spellingContext = windowContext.take()
        endXASRPreview()
        // A key-up can arrive while macOS is still resolving microphone access.
        startTask?.cancel()
        startTask = nil
        guard let rec = recorder.stop() else { return }
        let targetSandbox = activeRecordingTargetSandbox
        let target = capturedTarget

        if rec.durationMs < 250 {
            try? FileManager.default.removeItem(at: rec.url)
            let info = HUDErrorInfo(
                kind: .emptyTranscript,
                title: uiText("录音时间过短"),
                message: uiText("录音不足 0.25 秒，已忽略。请稍长按并靠近麦克风重试。"),
                location: currentEngineLocation,
                canRetryAudio: false,
                canRetryRecording: true,
                canOpenMicSettings: false,
                canOpenAccessibilitySettings: false,
                canRecheckEngine: false,
                preservedText: nil
            )
            setHUDMode(.error(info), openPanel: !targetSandbox || isFloatingPanelVisible)
            toastDismissTask = Task {
                try? await Task.sleep(for: .seconds(3))
                if !Task.isCancelled, hudMode == .error(info) { dismissHUD() }
            }
            return
        }

        transcribeRecording(rec, target: target, inSandbox: targetSandbox, spellingContext: spellingContext)
    }

    /// Everything after the microphone closes.
    func transcribeRecording(_ rec: (url: URL, durationMs: Int), target: FocusTarget?, inSandbox targetSandbox: Bool,
                             spellingContext: SpellingContext = .init()) {
        capturedTarget = target
        if recordingDestination == nil {
            let bundleID = target?.bundleID ?? "local.qingyu.sandbox"
            recordingDestination = AudioDestination(settings: store.settings,
                location: pipeline.makeASRClient(for: bundleID, metadataOnly: true).engineLocation)
        }
        // Preserve audio until transcription succeeds so transient server failures never lose speech.
        preservedAudioURL = rec.url
        preservedAudioDurationMs = rec.durationMs
        preservedAudioSandbox = targetSandbox

        runTranscription(url: rec.url, durationMs: rec.durationMs, inSandbox: targetSandbox, target: target, deleteOnSuccess: true,
                         spellingContext: spellingContext)
    }

    func retryPreservedAudio() {
        guard case .error = hudMode, !recorder.isRecording, startTask == nil,
              let url = preservedAudioURL, FileManager.default.fileExists(atPath: url.path) else {
            showBanner(uiText("没有可重试的暂存录音"))
            return
        }
        runTranscription(
            url: url,
            durationMs: preservedAudioDurationMs,
            inSandbox: preservedAudioSandbox,
            target: capturedTarget,
            deleteOnSuccess: true
        )
    }

    func transcribeLocalAudioFile(_ url: URL) {
        guard !recorder.isRecording, startTask == nil else { return }
        let keepOpen = isFloatingPanelVisible
        preservePendingDirectPolishIfAny()
        preserveUnconfirmedResultIfAny()
        detachPreviousRecording()
        dismissHUD()
        isFloatingPanelVisible = keepOpen
        recordingAction = nil
        activeRecordingTargetSandbox = true
        capturedTarget = nil
        runTranscription(url: url, durationMs: 0, inSandbox: true, target: nil, deleteOnSuccess: false)
    }

    private func runTranscription(
        url: URL,
        durationMs: Int,
        inSandbox: Bool,
        target: FocusTarget?,
        deleteOnSuccess: Bool,
        spellingContext: SpellingContext = .init()
    ) {
        let appName = inSandbox ? sandboxTargetAppName : (target?.appName ?? uiText("当前应用"))
        let bundleID = inSandbox ? "local.qingyu.sandbox" : (target?.bundleID ?? "")
        let rawInputAtStart = sandboxInputAtCapture ?? sandboxRawInput
        let client = pipeline.makeASRClient(for: bundleID, metadataOnly: true)
        let selected = AudioDestination(settings: store.settings, location: client.engineLocation)
        let original = deleteOnSuccess ? recordingDestination : selected
        let action = recordingAction
        let previous = PendingRecording(url: url, durationMs: durationMs, sandbox: inSandbox,
            target: target, destination: original ?? selected, focus: recordingFocus, action: action)
        let sceneOverride: SceneMode? = inSandbox ? sandboxScene : nil

        let label = client is LocalQwenASRClient ? localASRLabel ?? client.displayName : client.displayName
        setHUDMode(.transcribing(engineLabel: label, location: client.engineLocation), openPanel: !inSandbox || isFloatingPanelVisible)

        transcriptionTask?.cancel()
        preservePendingDirectPolishIfAny()
        cancelPolishTasks()
        transcriptionTask = Task {
            do {
                try Task.checkCancellation()
                let actualLocation = pipeline.makeASRClient(for: bundleID, metadataOnly: true).engineLocation
                let current = AudioDestination(settings: store.settings, location: actualLocation)
                guard original?.permits(current) == true, selected.permits(current) else {
                    throw ASRError.serviceUnavailable(uiText("识别目标已改变，未上传音频。请切回原接口或改用本机识别"))
                }
                let (asr, asrChanged) = try await pipeline.transcribeAudioFile(
                    url: url,
                    activeBundleID: bundleID,
                    target: target
                )
                guard !Task.isCancelled else { return }
                var ruleSession = await pipeline.buildRuleSession(
                    rawText: asr.text,
                    audioDurationMs: durationMs,
                    asrLatencyMs: asr.latencyMs,
                    asrEngineLabel: asr.engineLabel,
                    engineLocation: asr.location,
                    activeAppName: appName,
                    activeBundleID: bundleID,
                    target: target,
                    sceneOverride: sceneOverride,
                    action: action,
                    spellingContext: spellingContext
                )
                guard !Task.isCancelled else { return }
                let willPolish = !asrChanged && pipeline.shouldAutoPolish(
                    rawText: ruleSession.rawText,
                    scene: ruleSession.scene,
                    activeBundleID: ruleSession.activeBundleID,
                    audioDurationMs: ruleSession.audioDurationMs,
                    action: action
                )
                if finishing[url] != nil {
                    // The next dictation has started, so this one goes to history. Save what was asked for.
                    if action != nil, willPolish, let done = await carriedOut(ruleSession) { ruleSession = done }
                    guard !Task.isCancelled, finishing.removeValue(forKey: url) != nil else { return }
                    if ruleSession.isPrivateApp || pipeline.isPrivateApp(bundleID: bundleID) {
                        pendingRecordings.append(previous)
                        showBanner(uiText("上一段录音可在历史页重试"))
                    } else {
                        let lastID = lastHistoryRecordID
                        let saved = recordHistory(text: ruleSession.editedText, session: ruleSession, style: ruleSession.primaryStyle)
                        lastHistoryRecordID = lastID
                        if !saved {
                            pendingRecordings.append(previous)
                            showBanner(uiText("上一段录音可在历史页重试"))
                        } else {
                            try? FileManager.default.removeItem(at: url)
                            showBanner(uiText("上一段听写已保存到历史记录"))
                        }
                    }
                    return
                }
                if deleteOnSuccess { clearPreservedAudio() }
                if inSandbox && sandboxRawInput == rawInputAtStart { sandboxRawInput = ruleSession.rawText }
                let openPanel = !inSandbox || isFloatingPanelVisible
                if willPolish {
                    deliverSessionWithPolish(ruleSession, inSandbox: inSandbox, openPanel: openPanel)
                } else if action != nil {
                    insertUnpolished(ruleSession, inSandbox: inSandbox,
                                     warning: showingOriginal(actionProblem(for: ruleSession.activeBundleID) ?? uiText("识别设置刚刚变了，这段没有发给大模型")))
                } else {
                    handleSessionReady(ruleSession, inSandbox: inSandbox, openPanel: openPanel)
                }
                if let notice = interruptionNotice, case .candidates = hudMode {
                    interruptionNotice = nil
                    bannerDismissTask?.cancel()
                    statusBanner = nil
                    candidateWarning = notice // Stays until the text is handled. Nobody may be watching.
                    refreshFloatingPanelSizeIfVisible()
                }
                if !deleteOnSuccess {
                    showBanner(uiText("已完成识别（\(ruleSession.asrLatencyMs) ms）"))
                }
            } catch {
                guard !Task.isCancelled else { return }
                if finishing.removeValue(forKey: url) != nil {
                    if case .emptyTranscript? = error as? ASRError, Self.isDisposableSilence(durationMs) {
                        try? FileManager.default.removeItem(at: url)
                        return
                    }
                    pendingRecordings.append(previous)
                    showBanner(uiText("上一段录音可在历史页重试"))
                    return
                }
                let info = makeHUDError(from: error, location: client.engineLocation, canRetryAudio: deleteOnSuccess && preservedAudioURL != nil)
                setHUDMode(.error(info), openPanel: !inSandbox || isFloatingPanelVisible)
                showBanner(info.title)
                if settings.asrMode == .localQwenHTTP { await refreshEngineHealth() }
            }
        }
    }

    func finishAudioSession(_ session: CandidateSession, inSandbox: Bool, rawInputAtStart: String) {
        if inSandbox && sandboxRawInput == rawInputAtStart { sandboxRawInput = session.rawText }
        handleSessionReady(session, inSandbox: inSandbox, openPanel: !inSandbox || isFloatingPanelVisible)
    }

    private func makeHUDError(from error: Error, location: EngineLocation, canRetryAudio: Bool) -> HUDErrorInfo {
        if let asrErr = error as? ASRError {
            switch asrErr {
            case .serviceUnavailable(let detail):
                return HUDErrorInfo(
                    kind: .engineUnavailable,
                    title: uiText("识别服务不可用"),
                    message: canRetryAudio ? uiText("\(detail)。你的录音已暂存，服务恢复后可直接重试。") : detail,
                    location: location,
                    canRetryAudio: canRetryAudio,
                    canRetryRecording: false,
                    canOpenMicSettings: false,
                    canOpenAccessibilitySettings: false,
                    canRecheckEngine: true,
                    preservedText: nil
                )
            case .timeout(let sec):
                return HUDErrorInfo(
                    kind: .timeout,
                    title: uiText("识别请求超时"),
                    message: uiText("超过 \(Int(sec)) 秒未响应。\(canRetryAudio ? uiText("录音已暂存，可点击重试。") : uiText("请检查服务状态后重试。"))"),
                    location: location,
                    canRetryAudio: canRetryAudio,
                    canRetryRecording: false,
                    canOpenMicSettings: false,
                    canOpenAccessibilitySettings: false,
                    canRecheckEngine: true,
                    preservedText: nil
                )
            case .emptyTranscript:
                return HUDErrorInfo(
                    kind: .emptyTranscript,
                    title: uiText("未检测到清晰语音"),
                    message: uiText("识别结果为空，请检查环境噪声或麦克风输入后重试。"),
                    location: location,
                    canRetryAudio: canRetryAudio,
                    canRetryRecording: true,
                    canOpenMicSettings: false,
                    canOpenAccessibilitySettings: false,
                    canRecheckEngine: false,
                    preservedText: nil
                )
            case .externalUploadDisabled:
                return HUDErrorInfo(
                    kind: .engineUnavailable,
                    title: uiText("未开启在线上传授权"),
                    message: uiText("请打开「识别与润色」，开启当前在线服务的音频上传授权后重试。"),
                    location: location,
                    canRetryAudio: canRetryAudio,
                    canRetryRecording: false,
                    canOpenMicSettings: false,
                    canOpenAccessibilitySettings: false,
                    canRecheckEngine: false,
                    preservedText: nil
                )
            case .missingAPIKey(_, let hint), .missingAPIKeyEnv(let hint):
                return HUDErrorInfo(
                    kind: .engineUnavailable,
                    title: uiText("缺少 API Key"),
                    message: canRetryAudio ? uiText("\(hint)。你的录音已暂存，填好密钥后可直接重试。") : hint,
                    location: location,
                    canRetryAudio: canRetryAudio,
                    canRetryRecording: false,
                    canOpenMicSettings: false,
                    canOpenAccessibilitySettings: false,
                    canRecheckEngine: true,
                    preservedText: nil
                )
            default:
                break
            }
        }
        return HUDErrorInfo(
            kind: .generic,
            title: uiText("识别失败"),
            message: error.localizedDescription,
            location: location,
            canRetryAudio: canRetryAudio,
            canRetryRecording: true,
            canOpenMicSettings: false,
            canOpenAccessibilitySettings: false,
            canRecheckEngine: true,
            preservedText: nil
        )
    }

    func simulateRawText(_ text: String, scene: SceneMode? = nil, showPanel: Bool = false, previewOnly: Bool = false) {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, !recorder.isRecording, startTask == nil else { return }
        let open = showPanel || isFloatingPanelVisible
        preservePendingDirectPolishIfAny()
        preserveUnconfirmedResultIfAny()
        detachPreviousRecording()
        dismissHUD()
        recordingAction = nil
        activeRecordingTargetSandbox = true
        capturedTarget = nil
        transcriptionTask = Task {
            guard !Task.isCancelled else { return }
            let session = await pipeline.buildRuleSession(
                rawText: trimmed,
                activeAppName: sandboxTargetAppName,
                sceneOverride: scene ?? sandboxScene
            )
            guard !Task.isCancelled else { return }
            if previewOnly {
                setHUDMode(.candidates(session), openPanel: open)
            } else if pipeline.shouldAutoPolish(
                rawText: session.rawText,
                scene: session.scene,
                activeBundleID: session.activeBundleID,
                audioDurationMs: session.audioDurationMs
            ) {
                deliverSessionWithPolish(session, inSandbox: true, openPanel: open)
            } else {
                handleSessionReady(session, inSandbox: true, openPanel: open)
            }
        }
    }

    func loadDemoSample(_ sample: DemoSample) {
        sandboxRawInput = sample.rawText
        sandboxScene = sample.scene
        simulateRawText(sample.rawText, scene: sample.scene, showPanel: isFloatingPanelVisible)
    }

    static func allowsDirectInsert(current: CommitStyle, atStart: CommitStyle?,
                                   privateApp: Bool, secureField: Bool) -> Bool {
        current == .directWithUndo && atStart != .candidateBar && !privateApp && !secureField
    }

    private func handleSessionReady(_ session: CandidateSession, inSandbox: Bool, openPanel: Bool) {
        let atStart = recordingCommitStyle
        recordingCommitStyle = nil
        if Self.allowsDirectInsert(current: settings.commitStyle, atStart: atStart,
                                   privateApp: session.isPrivateApp, secureField: recordingFocus?.secure == true) {
            commitText(session.editedText, from: session, style: session.primaryStyle,
                       inSandbox: inSandbox, showToast: true, automatic: true)
        } else {
            setHUDMode(.candidates(session), openPanel: openPanel, resetDrawer: true)
        }
    }

    private func carriedOut(_ session: CandidateSession) async -> CandidateSession? {
        guard let res = try? await pipeline.runLLMPolish(rawText: session.rawText, scene: session.scene,
                                                         activeBundleID: session.activeBundleID, action: session.action),
              !res.text.isEmpty, !res.bypassedForPrivacy else { return nil }
        var done = session
        done.cachedLLMPolish = res.text
        done.rewriteEngineLabel = res.engineLabel
        done.llmLatencyMs = res.latencyMs
        return await pipeline.rebuildSession(done, forScene: session.scene)
    }

    private func deliverSessionWithPolish(_ ruleSession: CandidateSession, inSandbox: Bool, openPanel: Bool) {
        let atStart = recordingCommitStyle
        recordingCommitStyle = nil
        let isDirect = Self.allowsDirectInsert(
            current: settings.commitStyle,
            atStart: atStart,
            privateApp: ruleSession.isPrivateApp,
            secureField: recordingFocus?.secure == true
        )
        if !isDirect {
            var pending = ruleSession
            pending.isPolishing = true
            setHUDMode(.candidates(pending), openPanel: openPanel, resetDrawer: true)
            launchCandidatePolish(for: pending, timeoutSeconds: 12)
            return
        }

        // Direct-insert mode: wait up to `rewriteDirectTimeoutSeconds` (default 2.5 s).
        // Never use `withTaskGroup` over `Task.value` (it waits for all children even after `cancelAll()`).
        // Instead run a cancellable MainActor timer task alongside the directly cancellable `polishTask`.
        let budget = max(0.2, min(10.0, settings.rewriteDirectTimeoutSeconds))
        cancelPolishTasks()
        let reqID = UUID()
        polishRequestID = reqID
        directPolishCommitted = false
        directPolishToastID = nil
        pendingDirectPolish = (ruleSession, inSandbox)
        let activeEP = settings.effectiveRewriteEndpoint(for: settings.rewritePresetID)
        let polishLocation: EngineLocation = (URL(string: activeEP).map(EngineEndpoint.loopback) == true) ? .local : .cloud
        setHUDMode(.transcribing(engineLabel: settings.activeRewritePreset.localizedShortTitle, location: polishLocation, isPolishing: true), openPanel: openPanel)

        // After a feature shortcut there is no local version to type meanwhile. Wait until the request itself gives up.
        polishTimerTask = ruleSession.action != nil ? nil : Task { [weak self] in
            try? await Task.sleep(nanoseconds: UInt64(budget * 1_000_000_000))
            guard !Task.isCancelled, let self,
                  self.polishRequestID == reqID, !self.directPolishCommitted else { return }
            self.handleDirectPolishTimeout(reqID: reqID, ruleSession: ruleSession, inSandbox: inSandbox)
        }

        polishTask = Task { [weak self, pipeline] in
            let llmResult: Result<RewriteResult?, Error>
            do {
                llmResult = .success(try await pipeline.runLLMPolish(
                    rawText: ruleSession.rawText,
                    scene: ruleSession.scene,
                    activeBundleID: ruleSession.activeBundleID,
                    timeoutSeconds: 12,
                    action: ruleSession.action
                ))
            } catch {
                llmResult = .failure(error)
            }
            guard !Task.isCancelled, let self, self.polishRequestID == reqID else { return }
            self.polishTask = nil
            self.polishTimerTask?.cancel()
            self.polishTimerTask = nil

            if !self.directPolishCommitted {
                switch llmResult {
                case .success(let res?) where !res.text.isEmpty && !res.bypassedForPrivacy:
                    let polishedSession = await self.pipeline.buildRuleSession(
                        rawText: ruleSession.rawText,
                        audioDurationMs: ruleSession.audioDurationMs,
                        asrLatencyMs: ruleSession.asrLatencyMs,
                        asrEngineLabel: ruleSession.asrEngineLabel,
                        engineLocation: ruleSession.engineLocation,
                        activeAppName: ruleSession.activeAppName,
                        activeBundleID: ruleSession.activeBundleID,
                        target: ruleSession.target,
                        sceneOverride: ruleSession.scene,
                        externalPolishedText: res.text,
                        rewriteEngineLabel: res.engineLabel,
                        llmLatencyMs: res.latencyMs,
                        action: ruleSession.action,
                        spellingContext: ruleSession.spellingContext,
                        sessionID: ruleSession.id
                    )
                    guard !Task.isCancelled, self.polishRequestID == reqID, !self.directPolishCommitted else { return }
                    if polishedSession.primaryStyle == .aiPolished {
                        self.recordPolishSuccess(res)
                    } else if let action = polishedSession.action {
                        self.directPolishCommitted = true
                        self.pendingDirectPolish = nil
                        self.lastPolishFailed = true
                        self.lastPolishStatus = action.language == nil ? uiText("AI 改动较大") : uiText("译文语种不对")
                        self.insertUnpolished(polishedSession, inSandbox: inSandbox, warning: action.rejected)
                        return
                    } else {
                        self.lastPolishFailed = true
                        self.lastPolishStatus = uiText("AI 改动较大，已用规则版")
                    }
                    let rejectedStyled: String? = (polishedSession.primaryStyle != .aiPolished)
                        ? polishedSession.edits
                            .first { $0.kind == .llmRewrite && !$0.applied && $0.protectionNote != nil }
                            .map { edit in
                                let effPunct = self.settings.effectivePunctuationStyle(for: polishedSession.scene)
                                return effPunct == .standard
                                    ? edit.replacement
                                    : ChineseFormatter.applyPunctuationStyle(edit.replacement, style: effPunct)
                            }
                        : nil
                    self.directPolishCommitted = true
                    self.pendingDirectPolish = nil
                    self.commitText(polishedSession.editedText, from: polishedSession, style: polishedSession.primaryStyle,
                                    inSandbox: inSandbox, showToast: true, automatic: true)
                    if let rejectedStyled, case .committed(var toast) = self.hudMode, rejectedStyled != toast.text {
                        toast.outcomeNote = uiText("AI 改动较大，已用规则版")
                        toast.latePolishedText = rejectedStyled
                        toast.latePolishLabel = res.engineLabel
                        self.updateCommittedToast(toast)
                    }
                case .failure(let err):
                    if err is CancellationError { return }
                    self.directPolishCommitted = true
                    self.pendingDirectPolish = nil
                    self.recordPolishFailure(err)
                    self.insertUnpolished(ruleSession, inSandbox: inSandbox, warning: self.showingOriginal(ruleSession.action?.failure(err)))
                default:
                    self.directPolishCommitted = true
                    self.pendingDirectPolish = nil
                    self.insertUnpolished(ruleSession, inSandbox: inSandbox, warning: self.showingOriginal(ruleSession.action?.emptyResult))
                }
            } else {
                guard case .committed(var toast) = self.hudMode,
                      self.directPolishToastID == nil || toast.id == self.directPolishToastID else { return }
                toast.polishPending = false
                switch llmResult {
                case .success(let res?) where !res.text.isEmpty && !res.bypassedForPrivacy:
                    let formatted = ChineseFormatter.format(
                        rawText: ruleSession.rawText,
                        scene: ruleSession.scene,
                        settings: self.settings,
                        entries: self.store.entries,
                        externalPolishedText: res.text,
                        context: self.pipeline.isPrivateApp(bundleID: ruleSession.activeBundleID) ? .init() : ruleSession.spellingContext
                    )
                    if formatted.primaryStyle == .aiPolished {
                        self.recordPolishSuccess(res)
                        if formatted.primaryText != toast.text {
                            toast.latePolishedText = formatted.primaryText
                            toast.latePolishLabel = res.engineLabel
                        }
                    } else {
                        self.lastPolishFailed = true
                        self.lastPolishStatus = uiText("AI 改动较大，已用规则版")
                        if let rejected = formatted.edits.first(where: { $0.kind == .llmRewrite && !$0.applied && $0.protectionNote != nil }) {
                            let effPunct = self.settings.effectivePunctuationStyle(for: ruleSession.scene)
                            let styled = effPunct == .standard
                                ? rejected.replacement
                                : ChineseFormatter.applyPunctuationStyle(rejected.replacement, style: effPunct)
                            if styled != toast.text {
                                toast.outcomeNote = uiText("AI 改动较大，已用规则版")
                                toast.latePolishedText = styled
                                toast.latePolishLabel = res.engineLabel
                            }
                        }
                    }
                case .failure(let err):
                    if !(err is CancellationError) {
                        self.recordPolishFailure(err)
                    }
                default:
                    break
                }
                self.updateCommittedToast(toast)
            }
        }
    }

    private func handleDirectPolishTimeout(reqID: UUID, ruleSession: CandidateSession, inSandbox: Bool) {
        guard polishRequestID == reqID, !directPolishCommitted else { return }
        directPolishCommitted = true
        pendingDirectPolish = nil
        polishTimerTask = nil
        lastPolishFailed = true
        lastPolishStatus = uiText("上次超时")
        commitText(ruleSession.editedText, from: ruleSession, style: ruleSession.primaryStyle,
                   inSandbox: inSandbox, showToast: true, automatic: true)
        if case .committed(var toast) = hudMode {
            toast.polishPending = true
            directPolishToastID = toast.id
            updateCommittedToast(toast)
        } else {
            cancelPolishTasks()
        }
    }

    private func recordPolishSuccess(_ res: RewriteResult) {
        lastPolishFailed = false
        lastPolishStatus = String(format: "%@ · %.1fs", res.engineLabel, Double(res.latencyMs) / 1000.0)
    }

    private func recordPolishFailure(_ error: Error) {
        rewriteTestOutcome = nil
        lastPolishFailed = true
        if let re = error as? RewriteError {
            lastPolishStatus = uiText("上次\(re.shortLabel)")
        } else {
            lastPolishStatus = uiText("上次失败")
        }
    }

    func cancelPolish() {
        cancelPolishTasks()
        if case .candidates(var cur) = hudMode, cur.isPolishing {
            cur.isPolishing = false
            hudMode = .candidates(cur)
        }
    }

    func triggerManualPolish() {
        guard case .candidates(var session) = hudMode, !session.isPrivateApp else { return }
        if session.isPolishing {
            cancelPolish()
            return
        }
        refreshAllLLMSecretPresence()
        guard pipeline.isRewriteConfigured() else {
            openRewriteSettings()
            let preset = settings.activeRewritePreset
            showBanner(preset.isLocal
                ? uiText("请先在下方选择或填写 \(preset.localizedShortTitle) 模型")
                : uiText("请先在下方配置 \(preset.localizedShortTitle) API Key"))
            return
        }
        session.isPolishing = true
        session.polishRejected = false
        session.llmStatusNote = nil
        hudMode = .candidates(session)
        launchCandidatePolish(for: session, timeoutSeconds: 12)
    }

    private func launchCandidatePolish(for baseSession: CandidateSession, timeoutSeconds: Double) {
        cancelPolishTasks()
        let reqID = UUID()
        polishRequestID = reqID
        let sessionID = baseSession.id
        polishTask = Task {
            do {
                let res = try await pipeline.runLLMPolish(
                    rawText: baseSession.rawText,
                    scene: baseSession.scene,
                    activeBundleID: baseSession.activeBundleID,
                    timeoutSeconds: timeoutSeconds,
                    action: baseSession.action
                )
                guard !Task.isCancelled, self.polishRequestID == reqID else { return }
                self.polishTask = nil
                guard case .candidates(var current) = self.hudMode, current.id == sessionID else { return }
                guard let res, !res.text.isEmpty && !res.bypassedForPrivacy else {
                    current.isPolishing = false
                    self.hudMode = .candidates(current)
                    return
                }
                self.recordPolishSuccess(res)
                let attachAlternative: (inout CandidateSession) -> Void = { target in
                    target.isPolishing = false
                    target.cachedLLMPolish = res.text
                    target.llmLatencyMs = res.latencyMs
                    if !target.polishRejected {
                        target.rewriteEngineLabel = res.engineLabel
                    }
                    let clean = ChineseFormatter.format(
                        rawText: target.rawText,
                        scene: target.scene,
                        settings: self.settings,
                        entries: self.store.entries,
                        externalPolishedText: res.text,
                        action: target.action,
                        context: self.pipeline.isPrivateApp(bundleID: target.activeBundleID) ? .init() : target.spellingContext
                    ).candidates.first { $0.style == .aiPolished }?.text ?? res.text
                    target.candidates.removeAll { $0.style == .aiPolished }
                    target.candidates.insert(
                        CandidateItem(rank: target.candidates.count + 1, style: .aiPolished, text: clean, isRecommended: false, isHighRisk: false,
                                      note: target.action?.language == nil ? uiText("AI 润色") : uiText("译文")),
                        at: min(1, target.candidates.count)
                    )
                }
                if current.hasManualEdits || current.polishRejected {
                    // Never overwrite the user's manual edits or explicitly rejected polish; offer as alternative.
                    attachAlternative(&current)
                    self.hudMode = .candidates(current)
                    self.showBanner(current.action?.language == nil ? uiText("AI 润色已完成，可在「其他候选」中切换")
                                                               : uiText("翻译已完成，可在「其他候选」中切换"))
                    return
                }
                var rebuilt = await self.pipeline.buildRuleSession(
                    rawText: current.rawText,
                    audioDurationMs: current.audioDurationMs,
                    asrLatencyMs: current.asrLatencyMs,
                    asrEngineLabel: current.asrEngineLabel,
                    engineLocation: current.engineLocation,
                    activeAppName: current.activeAppName,
                    activeBundleID: current.activeBundleID,
                    target: current.target,
                    sceneOverride: current.scene,
                    externalPolishedText: res.text,
                    rewriteEngineLabel: res.engineLabel,
                    llmLatencyMs: res.latencyMs,
                    isPolishing: false,
                    action: current.action,
                    spellingContext: current.spellingContext,
                    sessionID: sessionID
                )
                guard !Task.isCancelled, self.polishRequestID == reqID else { return }
                guard case .candidates(var latest) = self.hudMode, latest.id == sessionID else { return }
                if latest.hasManualEdits || latest.polishRejected {
                    attachAlternative(&latest)
                    self.hudMode = .candidates(latest)
                    return
                }
                if latest.scene != current.scene {
                    rebuilt = await self.pipeline.rebuildSession(rebuilt, forScene: latest.scene)
                    guard !Task.isCancelled, self.polishRequestID == reqID,
                          case .candidates(let after) = self.hudMode, after.id == sessionID,
                          !after.hasManualEdits, !after.polishRejected else { return }
                }
                self.hudMode = .candidates(rebuilt)
                let wasDowngraded = rebuilt.edits.contains { $0.kind == .llmRewrite && !$0.applied && $0.protectionNote != nil }
                if wasDowngraded {
                    self.showCandidateWarning(rebuilt.action?.rejected ?? uiText("AI 润色改动较大，已保留在「其他候选」供核对"))
                }
                self.refreshFloatingPanelSizeIfVisible(editable: true)
            } catch is CancellationError {
                return
            } catch {
                guard !Task.isCancelled, self.polishRequestID == reqID else { return }
                self.polishTask = nil
                self.recordPolishFailure(error)
                guard case .candidates(var current) = self.hudMode, current.id == sessionID else { return }
                current.isPolishing = false
                let short = (error as? RewriteError)?.shortLabel ?? uiText("润色失败")
                current.llmStatusNote = short
                self.hudMode = .candidates(current)
                self.showCandidateWarning(current.action.map { self.showingOriginal($0.failure(error)) } ?? uiText("AI 润色失败（\(short)），已保留规则版"))
            }
        }
    }

    // MARK: - Editable Result, Per-Edit Undo, Suggestions & Candidates

    func updateEditedText(_ newText: String) {
        guard case .candidates(var session) = hudMode else { return }
        guard session.editedText != newText else { return }
        session.editedText = newText
        session.hasManualEdits = true
        session.diffSegments = TextDiff.diff(from: session.rawText, to: newText)
        if settings.enableAssociations {
            session.associations = ChineseFormatter.predictAssociations(
                for: newText,
                rules: store.associations,
                entries: store.entries,
                history: session.isPrivateApp ? [] : store.history,
                limit: settings.maxAssociations
            )
        }
        hudMode = .candidates(session)
        refreshFloatingPanelSizeIfVisible(editable: true)
    }

    func toggleEdit(id: String) {
        guard case .candidates(var session) = hudMode,
              let idx = session.edits.firstIndex(where: { $0.id == id }) else { return }
        func render(_ edits: [TextEditItem]) -> String {
            ChineseFormatter.recomputeText(rawText: session.rawText, edits: edits,
                                           settings: settings, scene: session.scene, action: session.action)
        }
        let baseline = render(session.edits)
        session.edits[idx].applied.toggle()
        let edit = session.edits[idx]
        let result = render(session.edits)
        guard !(edit.kind == .llmRewrite && edit.applied && baseline != edit.original),
              result != baseline,
              let recomputed = TextDiff.mergingToggle(baseline: baseline, draft: session.editedText, result: result) else {
            showCandidateWarning(uiText("这项改动与当前文本冲突，已保留编辑内容"))
            return
        }
        session.editedText = recomputed
        session.hasManualEdits = recomputed != result || (session.isPolishing && edit.kind != .llmRewrite)
        if edit.kind == .llmRewrite {
            if edit.applied {
                session.polishRejected = false
                session.primaryStyle = .aiPolished
                session.rewriteEngineLabel = settings.activeRewritePreset.localizedShortTitle
            } else {
                session.polishRejected = true
                session.primaryStyle = session.edits.contains(where: \.applied) ? .polished : .raw
                session.rewriteEngineLabel = uiText("本地安全规则")
            }
        }
        session.appliedReplacements = session.appliedEdits.filter { $0.kind == .aliasCorrection }
            .map { AppliedReplacement(original: $0.original, replacement: $0.replacement) }
        session.diffSegments = TextDiff.diff(from: session.rawText, to: recomputed)
        if settings.enableAssociations {
            session.associations = ChineseFormatter.predictAssociations(
                for: recomputed,
                rules: store.associations,
                entries: store.entries,
                history: session.isPrivateApp ? [] : store.history,
                limit: settings.maxAssociations
            )
        }
        hudMode = .candidates(session)
        refreshFloatingPanelSizeIfVisible(editable: true)

        if edit.applied && edit.learnablePair && !session.isPrivateApp && settings.autoLearnCorrections {
            learnPair(from: edit.original, to: edit.replacement)
        } else {
            showBanner(edit.applied ? uiText("已应用：\(edit.kind.label)") : uiText("已撤销：\(edit.kind.label)"))
        }
    }

    func learnPair(from wrong: String, to right: String) {
        pushLexiconUndo(uiText("记住纠错「\(wrong) → \(right)」"))
        store.learnCorrection(from: wrong, to: right, category: .custom)
        syncFromStore()
        showBanner(uiText("已记入个人词库：\(wrong) → \(right)"))
    }

    func restoreRawText() {
        guard case .candidates(var session) = hudMode else { return }
        for i in session.edits.indices {
            session.edits[i].applied = false
        }
        session.appliedReplacements = []
        session.editedText = session.rawText
        session.primaryStyle = .raw
        session.hasManualEdits = false
        session.polishRejected = true
        session.rewriteEngineLabel = uiText("本地安全规则")
        session.diffSegments = TextDiff.diff(from: session.rawText, to: session.rawText)
        if settings.enableAssociations {
            session.associations = ChineseFormatter.predictAssociations(
                for: session.rawText,
                rules: store.associations,
                entries: store.entries,
                history: session.isPrivateApp ? [] : store.history,
                limit: settings.maxAssociations
            )
        }
        hudMode = .candidates(session)
        refreshFloatingPanelSizeIfVisible(editable: true)
        showBanner(uiText("已恢复原始听写文本"))
    }

    func useAlternativeCandidate(_ candidate: CandidateItem) {
        guard case .candidates(var session) = hudMode else { return }
        session.editedText = candidate.text
        session.primaryStyle = candidate.style
        session.hasManualEdits = (candidate.style != .raw && candidate.rank != 1)
        session.polishRejected = (candidate.style != .aiPolished)
        if candidate.style == .aiPolished {
            session.rewriteEngineLabel = settings.activeRewritePreset.localizedShortTitle
        } else {
            session.rewriteEngineLabel = uiText("本地安全规则")
            if candidate.style == .raw {
                session.appliedReplacements = []
                for i in session.edits.indices { session.edits[i].applied = false }
            }
        }
        session.diffSegments = TextDiff.diff(from: session.rawText, to: candidate.text)
        if settings.enableAssociations {
            session.associations = ChineseFormatter.predictAssociations(
                for: candidate.text,
                rules: store.associations,
                entries: store.entries,
                history: session.isPrivateApp ? [] : store.history,
                limit: settings.maxAssociations
            )
        }
        hudMode = .candidates(session)
        activeDrawer = nil
        refreshFloatingPanelSizeIfVisible(editable: true)
    }

    func switchCandidateScene(to scene: SceneMode) {
        guard case .candidates(let session) = hudMode else { return }
        guard !session.hasManualEdits else {
            showCandidateWarning(uiText("切换场景会覆盖手动编辑，请先复制或上屏"))
            return
        }
        transcriptionTask?.cancel()
        transcriptionTask = Task {
            guard !Task.isCancelled else { return }
            let rebuilt = await pipeline.rebuildSession(session, forScene: scene)
            guard !Task.isCancelled, case .candidates(let latest) = hudMode,
                  latest.id == session.id, !latest.hasManualEdits else { return }
            var finalSession = rebuilt
            if latest.cachedLLMPolish != session.cachedLLMPolish || latest.polishRejected != session.polishRejected {
                finalSession = await pipeline.rebuildSession(latest, forScene: scene)
                guard !Task.isCancelled, case .candidates(let after) = hudMode,
                      after.id == session.id, !after.hasManualEdits else { return }
            } else {
                finalSession.isPolishing = latest.isPolishing
                finalSession.llmStatusNote = latest.llmStatusNote
                finalSession.polishRejected = latest.polishRejected
            }
            setHUDMode(.candidates(finalSession), openPanel: false)
            refreshFloatingPanelSizeIfVisible(editable: true)
        }
    }

    func cycleCandidateScene() {
        guard case .candidates(let session) = hudMode else { return }
        let list = SceneMode.concreteCases
        let idx = list.firstIndex(of: session.scene) ?? 0
        switchCandidateScene(to: list[(idx + 1) % list.count])
    }

    func appendAssociationToCandidate(_ item: AssociationItem) {
        guard case .candidates(var session) = hudMode else { return }
        let updated = ChineseFormatter.applyAssociation(item, to: session.editedText)
        session.editedText = updated
        session.hasManualEdits = true
        session.diffSegments = TextDiff.diff(from: session.rawText, to: updated)
        if !session.isPrivateApp && (item.source == .builtin || item.source == .custom) {
            store.learnAssociation(trigger: item.trigger, suggestion: item.displayText)
            syncFromStore()
        }
        session.associations = ChineseFormatter.predictAssociations(
            for: updated,
            rules: store.associations,
            entries: store.entries,
            history: session.isPrivateApp ? [] : store.history,
            limit: settings.maxAssociations
        )
        hudMode = .candidates(session)
        refreshFloatingPanelSizeIfVisible(editable: true)
    }

    func applySandboxLiveAssociation(_ item: AssociationItem) {
        sandboxText = ChineseFormatter.applyAssociation(item, to: sandboxText)
        store.recordUsage(in: item.displayText)
        syncFromStore()
        updateSandboxLiveAssociations()
    }

    func updateSandboxLiveAssociations() {
        guard settings.enableAssociations else {
            sandboxLiveAssociations = []
            return
        }
        sandboxLiveAssociations = ChineseFormatter.predictAssociations(
            for: sandboxText,
            rules: store.associations,
            entries: store.entries,
            history: store.history,
            limit: settings.maxAssociations
        )
    }

    // MARK: - Commit with Focus-Change Guard & Recovery

    func commitCurrentResult() {
        guard case .candidates(let session) = hudMode else { return }
        let text = session.editedText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else {
            showBanner(uiText("当前内容为空，已取消上屏"))
            return
        }
        commitText(
            text,
            from: session,
            style: session.primaryStyle,
            inSandbox: session.target == nil,
            showToast: isFloatingPanelVisible || session.target != nil
        )
    }

    func copyCurrentResult() {
        guard case .candidates(let session) = hudMode else { return }
        copyText(session.editedText)
    }

    private func appendingSandboxText(_ text: String, to previous: String) -> String {
        let separate = !previous.isEmpty && !previous.hasSuffix("\n") && text.contains("\n")
        return previous + (separate ? "\n" : "") + text
    }

    private func commitText(
        _ text: String,
        from session: CandidateSession,
        style: CandidateStyle,
        inSandbox: Bool,
        showToast: Bool,
        automatic: Bool = false
    ) {
        guard pasteTask == nil else { return }
        guard !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            dismissHUD()
            return
        }
        if automatic && settings.commitStyle == .candidateBar {
            setHUDMode(.candidates(session), openPanel: !inSandbox || isFloatingPanelVisible)
            return
        }
        if inSandbox {
            let prev = sandboxText
            sandboxText = appendingSandboxText(text, to: prev)
            updateSandboxLiveAssociations()
            recordHistory(text: text, session: session, style: style)
            if showToast {
                presentCommittedToast(
                    text: text,
                    rawText: session.rawText,
                    inSandbox: true,
                    title: uiText("已上屏"),
                    note: uiText("已插入到试写区"),
                    isClipboardFallback: false,
                    previousSandbox: prev,
                    location: session.engineLocation,
                    openPanel: isFloatingPanelVisible
                )
            } else {
                hudMode = .hidden
                showBanner(uiText("已上屏到试写区"))
            }
            return
        }

        // External app insertion: check Accessibility + FocusGuard
        let selfBundle = Bundle.main.bundleIdentifier ?? ""
        let selfPID = ProcessInfo.processInfo.processIdentifier
        let expected = session.target
        let frontmost = TextInjector.frontmostTarget()
        let isAlive = expected.map { TextInjector.isProcessAlive($0) } ?? false
        let trusted = TextInjector.isAccessibilityTrusted()
        refreshPermissions()

        let isSelfFrontmost = (frontmost?.pid == selfPID) || (!selfBundle.isEmpty && frontmost?.bundleID == selfBundle)
        let decision: InsertionDecision
        if automatic || settings.guardFocusChange || isSelfFrontmost {
            let syntheticSelf = "com.tarobird.qingyu.self"
            let normalizedFront: FocusTarget? = frontmost.map {
                isSelfFrontmost ? FocusTarget(pid: $0.pid, bundleID: syntheticSelf, appName: $0.appName) : $0
            }
            decision = FocusGuard.evaluate(
                expected: expected,
                frontmost: normalizedFront,
                selfBundleID: isSelfFrontmost ? syntheticSelf : selfBundle,
                isTargetAlive: isAlive,
                hasAccessibility: trusted
            )
        } else {
            decision = trusted ? (frontmost.map { .insertNow($0) } ?? .copyOnlyTargetGone(uiText("目标应用未知"))) : .copyOnlyNoPermission
        }

        switch decision {
        case .insertNow(let target):
            performPasteAndFinalize(text: text, session: session, style: style, target: target, automatic: automatic)

        case .reactivateTargetFirst(let target):
            // Foreground may be temporarily nil, or the user may have opened QingYu.
            // Only an explicit commit may bring an application back to the foreground.
            guard !automatic else {
                setHUDMode(.candidates(session), openPanel: true)
                showCandidateWarning(uiText("焦点已变化，请确认上屏目标"))
                return
            }
            activateAndPaste(text: text, session: session, style: style, target: target)

        case .confirmFocusSwitch(let expectedTarget, let actualTarget):
            let prompt = FocusMismatchPrompt(
                text: text,
                rawText: session.rawText,
                style: style,
                session: session,
                expected: expectedTarget,
                actual: actualTarget
            )
            setHUDMode(.focusMismatch(prompt), openPanel: true)

        case .copyOnlyNoPermission:
            fallbackCopyWithError(
                text: text,
                session: session,
                style: style,
                title: uiText("未授辅助功能权限，已复制"),
                message: uiText("内容已安全保存到剪贴板，请按 ⌘V 粘贴；或前往系统设置开启辅助功能以支持自动上屏。"),
                openAccessibility: true
            )

        case .copyOnlyTargetGone(let reason):
            fallbackCopyWithError(
                text: text,
                session: session,
                style: style,
                title: uiText("目标窗口不可用，已复制"),
                message: uiText("\(reason)。文本已安全复制到剪贴板，避免误插入。"),
                openAccessibility: false
            )
        }
    }

    enum FocusMismatchAction {
        case returnToExpected
        case insertIntoActual
        case copyOnly
    }

    func resolveFocusMismatch(_ action: FocusMismatchAction) {
        guard case .focusMismatch(let prompt) = hudMode else { return }
        guard pasteTask == nil else { return }
        switch action {
        case .returnToExpected, .insertIntoActual:
            let target = action == .returnToExpected ? prompt.expected : prompt.actual
            activateAndPaste(text: prompt.text, session: prompt.session, style: prompt.style, target: target)
        case .copyOnly:
            guard injector.copyToClipboard(prompt.text) else {
                showBanner(uiText("剪贴板写入失败，请重试"))
                return
            }
            recordHistory(text: prompt.text, session: prompt.session, style: prompt.style)
            presentCommittedToast(
                text: prompt.text,
                rawText: prompt.rawText,
                inSandbox: false,
                title: uiText("已复制到剪贴板"),
                note: uiText("已暂停自动粘贴，请手动 ⌘V"),
                isClipboardFallback: true,
                previousSandbox: nil,
                location: prompt.session.engineLocation,
                openPanel: true
            )
        }
    }

    private func activateAndPaste(text: String, session: CandidateSession, style: CandidateStyle, target: FocusTarget) {
        cancelPolishTasks() // A late rewrite would change the session and silently abort this paste.
        let expectedMode = hudMode
        var destinationSession = session
        destinationSession.isPrivateApp = session.isPrivateApp || pipeline.isPrivateApp(bundleID: target.bundleID)
        hudController?.setEditable(false)
        let activation = TextInjector.activateProcess(target)
        pasteTask = Task {
            defer { if !Task.isCancelled { pasteTask = nil } }
            let activated = await activation.wait { self.hudMode == expectedMode }
            guard !Task.isCancelled, hudMode == expectedMode else { return }
            guard activated, target.matches(TextInjector.frontmostTarget()) else {
                fallbackCopyWithError(text: text, session: destinationSession, style: style,
                                      title: uiText("未能切回「\(target.appName)」"),
                                      message: uiText("已停止自动上屏，文本已复制，请手动粘贴。"),
                                      openAccessibility: false)
                return
            }
            performPasteAndFinalize(text: text, session: destinationSession, style: style, target: target)
        }
    }

    private func performPasteAndFinalize(text: String, session: CandidateSession, style: CandidateStyle,
                                         target: FocusTarget, automatic: Bool = false) {
        hudController?.setEditable(false)
        let targetName = target.appName
        let outcome = injector.insertIntoActiveApp(text, target: target, restoreClipboard: settings.restoreClipboard,
                                                   expectedFocus: automatic ? recordingFocus : nil, automatic: automatic)
        switch outcome {
        case .interrupted:
            setHUDMode(.candidates(session), openPanel: true)
            showCandidateWarning(uiText("焦点或剪贴板已变化，未发送粘贴，请确认后重试"))
        case .pasteRequested:
            var actualSession = session
            actualSession.activeAppName = target.appName
            actualSession.isPrivateApp = session.isPrivateApp || pipeline.isPrivateApp(bundleID: session.activeBundleID)
                || pipeline.isPrivateApp(bundleID: target.bundleID)
            recordHistory(text: text, session: actualSession, style: style)
            // Corrections of a translation say nothing about what was heard.
            let mayObserve = session.action?.language == nil && !actualSession.isPrivateApp
            if mayObserve, watchesEdits(in: target, isPrivate: false) {
                editObserver.pasted(text, raw: session.rawText, into: target)
            }
            presentCommittedToast(
                target: target,
                mayObserveReplacement: mayObserve,
                text: text,
                rawText: session.rawText,
                inSandbox: false,
                title: uiText("已请求粘贴"),
                note: targetName,
                isClipboardFallback: false,
                previousSandbox: nil,
                location: session.engineLocation,
                openPanel: true
            )
        case .noPermission:
            fallbackCopyWithError(
                text: text,
                session: session,
                style: style,
                title: uiText("未授辅助功能权限，已复制"),
                message: uiText("文本已保存到剪贴板，请按 ⌘V 粘贴。"),
                openAccessibility: true
            )
        }
    }

    private func fallbackCopyWithError(
        text: String,
        session: CandidateSession,
        style: CandidateStyle,
        title: String,
        message: String,
        openAccessibility: Bool
    ) {
        let copied = injector.copyToClipboard(text)
        if copied { recordHistory(text: text, session: session, style: style) }
        let info = HUDErrorInfo(
            kind: .injectionFailed,
            title: copied ? title : uiText("上屏和复制均失败"),
            message: copied ? message : uiText("文本仍在此处，请重试复制。"),
            location: session.engineLocation,
            canRetryAudio: false,
            canRetryRecording: false,
            canOpenMicSettings: false,
            canOpenAccessibilitySettings: openAccessibility,
            canRecheckEngine: false,
            preservedText: text
        )
        setHUDMode(.error(info), openPanel: true)
    }

    @discardableResult
    private func recordHistory(text: String, session: CandidateSession, style: CandidateStyle) -> Bool {
        guard !session.isPrivateApp, !pipeline.isPrivateApp(bundleID: session.activeBundleID) else {
            lastHistoryRecordID = nil
            return false
        }
        store.recordUsage(in: text)
        let record = HistoryRecord(
            activeAppName: session.activeAppName,
            scene: session.scene,
            rawText: session.rawText,
            finalText: text,
            selectedStyle: style,
            asrEngineLabel: session.asrEngineLabel,
            engineLocation: session.engineLocation,
            asrLatencyMs: session.asrLatencyMs,
            appliedReplacements: session.appliedReplacements,
            appliedEdits: session.appliedEdits
        )
        lastHistoryRecordID = record.id
        let saved = store.appendHistory(record)
        syncFromStore()
        return saved
    }

    private func presentCommittedToast(
        target: FocusTarget? = nil,
        mayObserveReplacement: Bool = false,
        text: String,
        rawText: String,
        inSandbox: Bool,
        title: String,
        note: String,
        isClipboardFallback: Bool,
        previousSandbox: String?,
        location: EngineLocation,
        openPanel: Bool
    ) {
        let toast = CommittedToast(
            text: text,
            rawText: rawText,
            insertedIntoSandbox: inSandbox,
            outcomeTitle: title,
            outcomeNote: note,
            isClipboardFallback: isClipboardFallback,
            target: target,
            committedSandboxText: inSandbox ? sandboxText : nil,
            previousSandboxText: previousSandbox,
            location: location,
            mayObserveReplacement: mayObserveReplacement
        )
        setHUDMode(.committed(toast), openPanel: openPanel)
        scheduleToastDismissal()
    }

    func copyCommittedText(id: UUID) {
        guard case .committed(var toast) = hudMode, toast.id == id, toast.isPasteRequest else { return }
        let copied = injector.copyToClipboard(toast.text)
        toast.outcomeNote = copied ? uiText("已复制到剪贴板") : uiText("剪贴板写入失败，请重试")
        updateCommittedToast(toast)
    }

    private func updateCommittedToast(_ toast: CommittedToast) {
        let wasQuiet = isQuietlyDone
        hudMode = .committed(toast)
        if wasQuiet, !isQuietlyDone, settings.showFloatingHUD, systemHooksEnabled {
            // The better version came late. Now there is something to choose.
            attachHUDController()
            isFloatingPanelVisible = true
            hudController?.show(editable: false)
        } else {
            refreshFloatingPanelSizeIfVisible(editable: false)
        }
        scheduleToastDismissal()
    }

    // Keep the toast alive while its overflow menu is open, including during late AI updates.
    func trackToastMenu(_ menu: NSMenu, active: Bool, id: UUID) {
        guard case .committed(let toast) = hudMode, toast.id == id else { return }
        if active {
            activeToastMenu = menu
            toastDismissTask?.cancel()
        } else if activeToastMenu === menu {
            activeToastMenu = nil
            if pasteTask == nil { scheduleToastDismissal() }
        }
    }

    func trackHUDInteraction(_ active: Bool) {
        trackingHUD = active
        guard case .committed = hudMode, pasteTask == nil else { return }
        if active { toastDismissTask?.cancel() }
        else { scheduleToastDismissal() }
    }

    private func scheduleToastDismissal() {
        toastDismissTask?.cancel()
        guard !trackingHUD, activeToastMenu == nil else { return }
        let seconds: UInt64
        if case .committed(let toast) = hudMode {
            if toast.polishPending {
                seconds = 13
            } else if toast.latePolishedText != nil {
                seconds = 6
            } else {
                seconds = 4
            }
        } else {
            seconds = 4
        }
        toastDismissTask = Task {
            try? await Task.sleep(nanoseconds: seconds * 1_000_000_000)
            if !Task.isCancelled, case .committed = hudMode {
                cancelPolishTasks()
                setHUDMode(.hidden, openPanel: false)
            }
        }
    }

    private func preserveForManualEdit(_ text: String, location: EngineLocation) {
        let info = HUDErrorInfo(kind: .injectionFailed, title: uiText("请在原输入框中手动处理"),
                                message: uiText("无法核实光标或撤销结果，已暂停自动操作。请先检查原输入框。"),
                                location: location, canRetryAudio: false, canRetryRecording: false,
                                canOpenMicSettings: false, canOpenAccessibilitySettings: false,
                                canRecheckEngine: false, preservedText: text)
        setHUDMode(.error(info), openPanel: true)
    }

    func undoLastCommit() {
        guard case .committed(let toast) = hudMode, pasteTask == nil else { return }
        if toast.insertedIntoSandbox, let prev = toast.previousSandboxText {
            guard sandboxText == toast.committedSandboxText else {
                showBanner(uiText("试写区已修改，未覆盖后续输入"))
                return
            }
            cancelPolishTasks()
            sandboxText = prev
            updateSandboxLiveAssociations()
            showBanner(uiText("已撤销上次上屏"))
        } else {
            cancelPolishTasks()
            editObserver.forget()
            if let target = toast.target, !injector.sendUndo(to: target) {
                preserveForManualEdit(toast.rawText, location: toast.location)
                return
            }
        }
        setHUDMode(.hidden, openPanel: false)
    }

    func revertLastCommitToRaw() {
        guard case .committed(let toast) = hudMode else { return }
        replaceLastCommit(toast: toast, replacement: toast.rawText,
                          historyStyle: .raw,
                          sandboxBanner: uiText("已切回原始识别文本"),
                          pasteBanner: uiText("已发送原文粘贴请求"),
                          fallbackBanner: uiText("已复制原文到剪贴板"),
                          copyOnFailure: false)
    }

    func applyLatePolishedCommit() {
        guard case .committed(let toast) = hudMode, let polished = toast.latePolishedText else { return }
        replaceLastCommit(toast: toast, replacement: polished,
                          historyStyle: .aiPolished,
                          sandboxBanner: uiText("已替换为 AI 润色版"),
                          pasteBanner: uiText("已替换为 AI 润色版"),
                          fallbackBanner: uiText("原窗口已变化，已复制润色版到剪贴板"),
                          copyOnFailure: true)
    }

    private func replaceLastCommit(
        toast: CommittedToast,
        replacement: String,
        historyStyle: CandidateStyle,
        sandboxBanner: String,
        pasteBanner: String,
        fallbackBanner: String,
        copyOnFailure: Bool
    ) {
        guard pasteTask == nil else { return }
        if toast.insertedIntoSandbox, toast.previousSandboxText != nil, sandboxText != toast.committedSandboxText {
            if copyOnFailure {
                _ = injector.copyToClipboard(replacement)
                showBanner(uiText("试写区已修改，未覆盖后续输入（已复制到剪贴板）"))
            } else {
                showBanner(uiText("试写区已修改，未覆盖后续输入"))
            }
            return
        }
        cancelPolishTasks()
        let historyID = lastHistoryRecordID
        let recordUpdated: () -> Void = {
            if let hid = historyID {
                self.store.updateHistory(id: hid, finalText: replacement, selectedStyle: historyStyle)
                self.syncFromStore()
            }
        }
        func handleFailure() {
            if copyOnFailure {
                let copied = injector.copyToClipboard(replacement)
                let info = HUDErrorInfo(
                    kind: .injectionFailed,
                    title: copied ? uiText("替换粘贴失败，已复制") : uiText("替换粘贴和复制均失败"),
                    message: copied ? fallbackBanner : uiText("文本仍在此处，请重试复制。"),
                    location: toast.location,
                    canRetryAudio: false,
                    canRetryRecording: false,
                    canOpenMicSettings: false,
                    canOpenAccessibilitySettings: false,
                    canRecheckEngine: false,
                    preservedText: replacement
                )
                setHUDMode(.error(info), openPanel: true)
                showBanner(info.title)
            } else {
                preserveForManualEdit(replacement, location: toast.location)
            }
        }
        if toast.insertedIntoSandbox, let prev = toast.previousSandboxText {
            guard sandboxText == toast.committedSandboxText else {
                showBanner(uiText("试写区已修改，未覆盖后续输入"))
                return
            }
            sandboxText = appendingSandboxText(replacement, to: prev)
            updateSandboxLiveAssociations()
            recordUpdated()
            showBanner(sandboxBanner)
        } else if let target = toast.target, injector.sendUndo(to: target) {
            editObserver.forget()
            toastDismissTask?.cancel()
            let toastID = toast.id
            pasteTask = Task {
                defer { if !Task.isCancelled { pasteTask = nil } }
                try? await Task.sleep(nanoseconds: 80_000_000)
                guard !Task.isCancelled, case .committed(let cur) = hudMode, cur.id == toastID else { return }
                guard let focus = injector.focusAfterUndo(of: target) else {
                    handleFailure()
                    return
                }
                let outcome = injector.insertIntoActiveApp(replacement, target: target,
                                                           restoreClipboard: settings.restoreClipboard, expectedFocus: focus)
                if case .pasteRequested = outcome {
                    if toast.mayObserveReplacement, watchesEdits(in: target, isPrivate: false) {
                        editObserver.pasted(replacement, raw: toast.rawText, into: target)
                    }
                    recordUpdated()
                    showBanner(pasteBanner)
                } else {
                    handleFailure()
                    return
                }
                setHUDMode(.hidden, openPanel: false)
            }
            return
        } else if toast.isClipboardFallback {
            copyText(replacement)
            recordUpdated()
        } else {
            handleFailure()
            return
        }
        setHUDMode(.hidden, openPanel: false)
    }

    // MARK: - Automatic learning

    /// The list of ordinary words is only needed by the running app. Tests and previews install it themselves.
    static func installCommonWords() {
        guard CommonWords.shared == nil,
              let url = Bundle.module.url(forResource: "common-words", withExtension: "txt"),
              let data = try? Data(contentsOf: url, options: .mappedIfSafe) else { return }
        CommonWords.install(CommonWords(data))
    }

    private func watchesEdits(in target: FocusTarget, isPrivate: Bool) -> Bool {
        settings.learnFromEdits && systemHooksEnabled && !isPrivate && !pipeline.isPrivateApp(bundleID: target.bundleID)
    }

    func learn(from results: [EditTracker.Result]) {
        guard settings.learnFromEdits, let words = CommonWords.shared else { return }
        let asks = pipeline.modelReadsDictations
        for result in results {
            let pairs = EditLearning.pairs(before: result.typed, after: result.kept, raw: result.raw,
                                           entries: store.entries, words: words, withModel: asks)
            guard !pairs.isEmpty else { continue }
            guard asks, pairs.contains(where: { !$0.reverts && $0.replacing == nil }) else {
                apply(pairs, hasty: result.hasty)
                continue
            }
            let id = UUID()
            wordJudgments[id] = Task { [weak self, pipeline] in
                defer { self?.wordJudgments[id] = nil }
                guard !Task.isCancelled else { return }
                let judged = await pipeline.judge(pairs)
                guard !Task.isCancelled, let self, self.settings.learnFromEdits else { return }
                self.apply(judged, hasty: result.hasty, withModel: true)
            }
        }
    }

    private func apply(_ pairs: [EditPair], hasty: Bool, withModel: Bool = false) {
        let failures = store.persistenceFailures
        let news = store.learn(pairs, hasty: hasty, withModel: withModel)
        if store.persistenceFailures != failures, let error = store.lastPersistenceError { showBanner(error) }
        guard !news.isEmpty else { return }
        syncFromStore()
        let learned = news.filter { $0.state == .learned }
        if !learned.isEmpty {
            show(LearningNotice(kind: .learned(learned)))
        } else if let undone = news.first {
            show(LearningNotice(kind: .forgotten(undone)))
        }
        refreshDoubts()
    }

    /// A notice never replaces a dictation in progress. It waits until the panel is free.
    private func show(_ notice: LearningNotice) {
        waitingNotice = notice
        if hudMode == .hidden { presentWaitingNotice() }
    }

    private func presentWaitingNotice() {
        guard waitingNotice != nil else { return }
        // One turn later, so that a new recording that is just closing the old panel goes first.
        Task { [weak self] in
            guard let self, self.hudMode == .hidden, !self.hasActiveDictation, let notice = self.waitingNotice else { return }
            self.waitingNotice = nil
            self.setHUDMode(.notice(notice), openPanel: true)
            self.toastDismissTask = Task {
                try? await Task.sleep(for: .seconds(6))
                if !Task.isCancelled, self.hudMode == .notice(notice) { self.setHUDMode(.hidden, openPanel: false) }
            }
        }
    }

    func actOnLearningNotice(_ notice: LearningNotice) {
        setHUDMode(.hidden, openPanel: false)
        if case .learned(let items) = notice.kind {
            for item in items { store.undoLearned(item.id) }
            syncFromStore()
            refreshDoubts()
        } else {
            selectedSection = .lexicon
            NSApp?.activate(ignoringOtherApps: true)
            reopenMainWindow?()
        }
    }

    func undoLearned(_ item: LearnedCorrection) {
        pushLexiconUndo(uiText("撤销「\(item.from) → \(item.to)」"))
        changeStore(uiText("以后不再把「\(item.from)」改成「\(item.to)」")) { store.undoLearned(item.id) }
        refreshDoubts()
    }

    func resolve(_ doubt: LexiconDoubt, accept: Bool) {
        pushLexiconUndo(uiText("处理拿不准的词"))
        changeStore { if accept { store.acceptDoubt(doubt) } else { store.dismissDoubt(doubt) } }
        doubts.removeAll { $0.id == doubt.id }
    }

    /// Looks through the lexicon and the history for words only the owner can decide about.
    func refreshDoubts() {
        guard let words = CommonWords.shared else { return }
        doubtsTask?.cancel()
        let (entries, history, learned, fixes) = (store.entries, store.history, store.learned, settings.fixSoundAlikes)
        doubtsTask = Task { [weak self] in
            let found = await Task.detached(priority: .utility) {
                LexiconDoubt.find(entries: entries, history: history, learned: learned, words: words, fixesSoundAlikes: fixes)
            }.value
            guard !Task.isCancelled, let self else { return }
            if self.doubts != found { self.doubts = found }
        }
    }

    // MARK: - Lexicon & Association Mutations (with Undo Stack)

    private func pushLexiconUndo(_ label: String, previous: [LexiconEntry]? = nil, includeAssociations: Bool = false,
                                 learnedFromHistory: Bool = false, previousLearning: [LearnedCorrection]? = nil) {
        lexiconUndoStack.append(LexiconUndoItem(label: label, previousEntries: previous ?? store.entries,
                                               previousAssociations: includeAssociations ? store.associations : nil,
                                               learnedFromHistory: learnedFromHistory, previousLearning: previousLearning ?? store.learned))
        if lexiconUndoStack.count > 20 {
            lexiconUndoStack.removeFirst()
        }
    }

    /// Changes the store and says what happened. A save that failed is never reported as done.
    private func changeStore(_ success: String? = nil, _ change: () -> Void) {
        let failures = store.persistenceFailures
        change()
        syncFromStore()
        updateSandboxLiveAssociations()
        if store.persistenceFailures != failures, let problem = store.lastPersistenceError {
            showBanner(problem)
        } else if let success {
            showBanner(success)
        }
    }

    func undoLexiconAction() {
        guard let item = lexiconUndoStack.last else { return }
        changeStore(uiText("已撤销：\(item.label)")) {
            if item.restore(in: store) { lexiconUndoStack.removeLast() }
        }
        refreshDoubts()
    }

    func saveEntry(_ entry: LexiconEntry) {
        let existed = store.entries.contains { $0.id == entry.id }
        pushLexiconUndo(existed ? uiText("编辑「\(entry.term)」") : uiText("新增「\(entry.term)」"))
        changeStore(existed ? uiText("已更新词条「\(entry.term)」") : uiText("已添加词条「\(entry.term)」")) {
            store.upsertEntry(entry)
        }
    }

    func deleteEntry(id: UUID) {
        guard let target = store.entries.first(where: { $0.id == id }) else { return }
        pushLexiconUndo(uiText("删除「\(target.term)」"))
        changeStore(uiText("已删除词条「\(target.term)」（可点击撤销）")) { store.deleteEntry(id: id) }
    }

    func toggleEntryEnabled(id: UUID) {
        guard let target = store.entries.first(where: { $0.id == id }) else { return }
        pushLexiconUndo(target.enabled ? uiText("停用「\(target.term)」") : uiText("启用「\(target.term)」"))
        changeStore { store.toggleEntryEnabled(id: id) }
    }

    func toggleEntryPinned(id: UUID) {
        guard let target = store.entries.first(where: { $0.id == id }) else { return }
        pushLexiconUndo(target.pinned ? uiText("取消置顶「\(target.term)」") : uiText("置顶「\(target.term)」"))
        changeStore { store.toggleEntryPinned(id: id) }
    }

    func applyImportPreview(_ preview: ImportPreviewResult, skipConflicts: Bool, mergeExisting: Bool) {
        let before = store.entries
        let res = store.applyImportPreview(preview, skipConflicts: skipConflicts, mergeExisting: mergeExisting)
        guard res.added + res.merged > 0 else {
            showBanner(store.lastPersistenceError ?? uiText("没有可导入的词条"))
            return
        }
        pushLexiconUndo(uiText("批量导入词库"), previous: before)
        syncFromStore()
        updateSandboxLiveAssociations()
        showBanner(uiText("导入完成：新增 \(res.added) 条、合并 \(res.merged) 条、跳过 \(res.skipped) 条（可撤销）"))
    }

    func saveAssociation(_ rule: AssociationRule) {
        changeStore { store.upsertAssociation(rule) }
    }

    func deleteAssociation(id: UUID) {
        guard let trigger = store.associations.first(where: { $0.id == id })?.trigger else { return }
        pushLexiconUndo(uiText("删除联想「\(trigger)」"), includeAssociations: true)
        changeStore(uiText("已删除联想「\(trigger)」（可撤销）")) { store.deleteAssociation(id: id) }
    }

    func toggleAssociationEnabled(id: UUID) {
        changeStore { store.toggleAssociationEnabled(id: id) }
    }

    func resetDefaultLexicon() {
        pushLexiconUndo(uiText("恢复默认词库"), includeAssociations: true)
        changeStore(uiText("已恢复默认内置词库与联想规则（可撤销）")) { store.resetDefaults() }
    }

    @discardableResult
    func copyText(_ text: String) -> Bool {
        let copied = injector.copyToClipboard(text)
        showBanner(copied ? uiText("已复制到剪贴板") : uiText("剪贴板写入失败，请重试"))
        return copied
    }

    @discardableResult
    func reviseHistory(_ record: HistoryRecord, text: String, selected: Set<HistoryCorrection>) -> Bool {
        let previous = store.entries, learning = store.learned
        guard let count = store.reviseHistory(id: record.id, text: text, selected: selected) else {
            showBanner(store.lastPersistenceError ?? uiText("未能保存修订"))
            return false
        }
        if count > 0 { pushLexiconUndo(uiText("历史纠错"), previous: previous, learnedFromHistory: true, previousLearning: learning) }
        syncFromStore()
        updateSandboxLiveAssociations()
        let result = count < selected.count ? uiText("修订已保存，重复或冲突项未学习")
            : count > 0 ? uiText("修订已保存并记入词库") : uiText("修订已保存，词库未变")
        showBanner(store.lastPersistenceError ?? result)
        return true
    }

    func clearHistory() {
        changeStore(uiText("已清空历史记录")) { store.clearHistory() }
    }

    private func showCandidateWarning(_ message: String) {
        showBanner(message)
        candidateWarning = message
    }

    func showBanner(_ message: String) {
        candidateWarning = nil
        bannerDismissTask?.cancel()
        statusBanner = message
        bannerDismissTask = Task {
            try? await Task.sleep(nanoseconds: 3_600_000_000)
            if !Task.isCancelled {
                statusBanner = nil
                candidateWarning = nil
            }
        }
    }

    // MARK: - Hotkeys & Local IME Keyboard Navigation

    var canCancelDictation: Bool {
        if startTask != nil { return true }
        switch hudMode {
        case .recording, .transcribing: return true
        default: return false
        }
    }

    // Explicitly cancelling the dictation must not commit the rule text. The
    // existing "skip polish" button still keeps the draft and inserts it.
    func cancelDictationByKey() {
        guard canCancelDictation, !capturingHotkey else { return }
        hotkeyManager.cancelHeldPress()
        actionKeyManagers.values.forEach { $0.cancelHeldPress() }
        if case .transcribing(_, _, true) = hudMode { cancelPolishTasks() }
        cancelTranscription()
    }

    private func syncCancellationHotkey() {
        guard systemHooksEnabled else { return }
        let binding = canCancelDictation && !capturingHotkey ? settings.activeCancelHotkey : nil
        let held: UInt8
        let trigger = actionKeyManagers.first { $0.value.isHolding }.flatMap { settings.hotkey(for: $0.key)?.heldModifiers } ?? settings.heldTriggerModifiers
        if case .recording = hudMode { held = trigger }
        else { held = startTask == nil ? 0 : trigger }
        guard registeredCancelKey != binding || registeredHeldModifiers != held else { return }
        registeredCancelKey = binding
        registeredHeldModifiers = held
        cancelKeyManager.unregisterAll()
        heldCancelKeyManager.unregisterAll()
        guard let binding else { return }
        let primary = cancelKeyManager.configureCancellation(binding, heldModifiers: binding.isModifier ? held : 0)
        var whileHeld = true
        if !binding.isModifier, held & ~binding.modifiers != 0 {
            whileHeld = heldCancelKeyManager.configureCancellation(binding, heldModifiers: held)
        }
        if !primary || !whileHeld { showBanner(uiText("当前快捷键与其他应用冲突，请换一个组合")) }
    }

    private func syncActionHotkeys() {
        guard systemHooksEnabled else { return }
        let wanted = capturingHotkey ? [] : settings.activeDictationShortcuts
        guard registeredShortcuts != wanted || !failedShortcuts.isEmpty else { return }
        // Free every key that changes hands before taking any.
        for (action, manager) in actionKeyManagers
        where !wanted.contains(where: { $0.action == action && registeredShortcuts.contains($0) }) {
            manager.unregisterAll()
        }
        var failed: Set<DictationAction> = []
        for shortcut in wanted where !registeredShortcuts.contains(shortcut) || failedShortcuts.contains(shortcut.action) {
            guard let key = shortcut.hotkey else { continue }
            if !actionKeyManager(for: shortcut.action).configure(preset: settings.hotkeyPreset, custom: key) {
                failed.insert(shortcut.action)
            }
        }
        registeredShortcuts = wanted
        if failedShortcuts != failed { failedShortcuts = failed }
        hotkeyManager.companions = wanted.compactMap(\.hotkey)
        for (action, manager) in actionKeyManagers { manager.companions = wanted.filter { $0.action != action }.compactMap(\.hotkey) }
    }

    private func actionKeyManager(for action: DictationAction) -> HotkeyManager {
        if let manager = actionKeyManagers[action] { return manager }
        let manager = HotkeyManager()
        manager.onToggle = { [weak self, weak manager] in
            self?.forgetTaps(except: manager)
            self?.toggleAction(action)
        }
        manager.onHoldStart = { [weak self, weak manager] in
            guard let self else { return }
            self.forgetTaps(except: manager)
            if !self.switchAction(to: action) { self.startRecording(inSandbox: false, action: action) }
        }
        manager.onHoldEnd = { [weak self] in
            guard let self, !self.isHoldingToTalk else { return }
            self.stopRecordingAndTranscribe()
        }
        manager.onHoldCancel = { [weak self] in self?.dismissHUD() }
        actionKeyManagers[action] = manager
        return manager
    }

    private func forgetTaps(except used: HotkeyManager?) {
        for manager in [hotkeyManager] + actionKeyManagers.values where manager !== used { manager.forgetTap() }
    }

    private func setupHotkeys() {
        cancelKeyManager.onToggle = { [weak self] in self?.cancelDictationByKey() }
        heldCancelKeyManager.onToggle = cancelKeyManager.onToggle
        syncActionHotkeys()
        hotkeyManager.onToggle = { [weak self] in
            guard let self else { return }
            self.forgetTaps(except: self.hotkeyManager)
            if self.actionKeyManagers.values.contains(where: \.isHolding) {
                // The held key was only the start of this combination, such as Right Option in ⌥Space.
                self.actionKeyManagers.values.forEach { $0.cancelHeldPress() }
                if self.recorder.isRecording || self.startTask != nil {
                    self.recordingAction = self.everydayAction(for: self.capturedTarget?.bundleID ?? "")
                    self.refreshFloatingPanelSizeIfVisible()
                    return
                }
            }
            self.toggleRecording(inSandbox: false)
        }
        hotkeyManager.onHoldStart = { [weak self] in
            self?.startRecording(inSandbox: false)
        }
        hotkeyManager.onHoldEnd = { [weak self] in
            self?.stopRecordingAndTranscribe()
        }
        hotkeyManager.onHoldCancel = { [weak self] in self?.dismissHUD() }
        hotkeyRegistrationFailed = !hotkeyManager.configure(preset: settings.hotkeyPreset, custom: settings.activeHotkey)
    }

    private func setupLocalKeyMonitor() {
        localKeyMonitor = NSEvent.addLocalMonitorForEvents(matching: [.keyDown, .flagsChanged]) { [weak self] event in
            guard let self else { return event }
            if self.capturingHotkey, let window = self.shortcutWindow, window === NSApp.keyWindow {
                self.recordShortcut(event)
                return event.type == .flagsChanged ? event : nil
            }
            guard event.type == .keyDown else { return event }
            let mods = event.modifierFlags.intersection([.command, .option, .control, .shift])
            let isHUDKey = self.hudController?.isKeyWindow == true
            guard let window = event.window, window === NSApp.keyWindow else { return event }
            let responder = window.firstResponder
            if let editor = responder as? NSTextInputClient, editor.hasMarkedText() { return event }
            if !isHUDKey {
                let isMainWin = (window === NSApp.mainWindow)
                    && window.attachedSheet == nil
                    && window.sheetParent == nil
                    && !self.showOnboarding
                let isActiveSession: Bool
                switch self.hudMode {
                case .recording, .transcribing: isActiveSession = true
                default: isActiveSession = false
                }
                if event.keyCode == 53, mods.isEmpty, self.settings.activeCancelHotkey == .escape,
                   isMainWin, self.selectedSection == .sandbox, isActiveSession {
                    self.cancelDictationByKey()
                    return nil
                }
                return event
            }
            let isEditingText = (responder is NSTextView)

            switch self.hudMode {
            case .recording, .transcribing:
                if event.keyCode == 53, mods.isEmpty, self.settings.activeCancelHotkey == .escape {
                    self.cancelDictationByKey()
                    return nil
                }
            case .candidates:
                if event.keyCode == 53 { // Escape
                    self.dismissHUD()
                    return nil
                }
                if mods == [.command] && event.keyCode == 36 { // ⌘Return commits even while editing inline
                    self.commitCurrentResult()
                    return nil
                }
                if !isEditingText && mods.isEmpty {
                    if event.keyCode == 36 { // Return
                        self.commitCurrentResult()
                        return nil
                    }
                    if event.keyCode == 48 { // Tab cycles scene
                        self.cycleCandidateScene()
                        return nil
                    }
                }
            case .focusMismatch, .error:
                if event.keyCode == 53 {
                    self.dismissHUD()
                    return nil
                }
            default:
                break
            }
            return event
        }
    }
}
