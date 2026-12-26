import Foundation

@MainActor
public final class DictationPipeline {
    public let store: LexiconStore
    private let secretResolver: ASRSecretResolver?
    private let secretPresenceResolver: ASRSecretPresenceResolver?
    private let llmSecretResolver: LLMSecretResolver?
    private let llmSecretPresenceResolver: LLMSecretPresenceResolver?
    private let session: URLSession
    /// Runtime registration in this login session. Never rewrite the user's chosen endpoint.
    public var localAgentEnabled = false

    public init(
        store: LexiconStore,
        secretResolver: ASRSecretResolver? = nil,
        secretPresenceResolver: ASRSecretPresenceResolver? = nil,
        llmSecretResolver: LLMSecretResolver? = nil,
        llmSecretPresenceResolver: LLMSecretPresenceResolver? = nil,
        session: URLSession = .shared
    ) {
        self.store = store
        self.secretResolver = secretResolver
        self.secretPresenceResolver = secretPresenceResolver
        self.llmSecretResolver = llmSecretResolver
        self.llmSecretPresenceResolver = llmSecretPresenceResolver
        self.session = session
    }

    public func resolveCredentials(for mode: ASREngineMode, config: CloudASRConfig? = nil, metadataOnly: Bool = false) -> ResolvedCloudCredentials {
        let cfg = config ?? store.settings.cloudConfig(for: mode)
        guard store.settings.credentialMatchesEndpoint(for: mode, config: cfg) else {
            return ResolvedCloudCredentials(missingHint: uiText("请为当前自定义接口单独保存密钥"))
        }
        let needsPair = mode == .volcengineDoubao && cfg.volcAuthMode == .appKeyPair
        switch cfg.credentialMode {
        case .environment:
            let pName = cfg.apiKeyEnvVar.trimmingCharacters(in: .whitespacesAndNewlines)
            let sName = cfg.secondaryKeyEnvVar.trimmingCharacters(in: .whitespacesAndNewlines)
            let env = ProcessInfo.processInfo.environment
            let p = pName.isEmpty ? nil : env[pName]
            let s = !needsPair || sName.isEmpty ? nil : env[sName]
            let hasP = !(p?.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ?? true)
            let hasS = !(s?.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ?? true)
            return ResolvedCloudCredentials(
                primary: metadataOnly ? nil : p,
                secondary: metadataOnly ? nil : s,
                hasPrimary: hasP,
                hasSecondary: hasS,
                sourceLabel: pName.isEmpty ? uiText("环境变量") : uiText("环境变量 \(pName)"),
                missingHint: pName.isEmpty ? uiText("请填写环境变量名") : uiText("未检测到环境变量 \(pName)")
            )
        case .keychain, .sessionOnly:
            if metadataOnly {
                guard let presence = secretPresenceResolver else { return ResolvedCloudCredentials() }
                return ResolvedCloudCredentials(
                    primary: nil,
                    secondary: nil,
                    hasPrimary: presence(mode, .primary, cfg.credentialMode),
                    hasSecondary: needsPair && presence(mode, .secondary, cfg.credentialMode),
                    sourceLabel: cfg.credentialMode.title,
                    missingHint: uiText("请在「识别与润色」中粘贴并保存 API Key")
                )
            }
            guard let resolver = secretResolver else {
                let fallbackEnv = cfg.apiKeyEnvVar.isEmpty ? uiText("对应 API Key") : cfg.apiKeyEnvVar
                return ResolvedCloudCredentials(
                    primary: nil,
                    secondary: nil,
                    hasPrimary: false,
                    hasSecondary: false,
                    sourceLabel: cfg.credentialMode.title,
                    missingHint: uiText("当前环境无法读取应用密钥库，请在设置中切换为环境变量 \(fallbackEnv)")
                )
            }
            return ResolvedCloudCredentials(
                primary: resolver(mode, .primary, cfg.credentialMode),
                secondary: needsPair ? resolver(mode, .secondary, cfg.credentialMode) : nil,
                sourceLabel: cfg.credentialMode.title,
                missingHint: uiText("请在「识别与润色」中粘贴并保存 API Key")
            )
        }
    }

    public func makeASRClient(for bundleID: String? = nil, modeOverride: ASREngineMode? = nil, metadataOnly: Bool = false,
                              audioFile: URL? = nil) -> ASRTranscribing {
        let s = store.settings
        let timeout = Self.recognitionTimeout(base: s.asrTimeoutSeconds, audioFile: audioFile)
        let mode = bundleID.map { isPrivateApp(bundleID: $0) } == true ? .localQwenHTTP : (modeOverride ?? s.asrMode)
        func localClient() -> LocalQwenASRClient {
            LocalQwenASRClient(baseURLString: s.localQwenURL, timeoutSeconds: timeout, session: session,
                               localAgentEnabled: localAgentEnabled)
        }
        if mode == .localQwenHTTP {
            return localClient()
        }
        let cfg = s.cloudConfig(for: mode)
        let allowed = s.isUploadConsented(for: mode)
        let localCustom = mode == .openAICompatibleCloud && URL(string: cfg.endpoint.trimmingCharacters(in: .whitespacesAndNewlines)).map(EngineEndpoint.loopback) == true
        let creds = allowed && mode.acceptsEndpoint(cfg.endpoint) && !localCustom
            ? resolveCredentials(for: mode, config: cfg, metadataOnly: metadataOnly)
            : ResolvedCloudCredentials()

        switch mode {
        case .localQwenHTTP:
            return localClient()
        case .aliyunQwen:
            return AliyunQwenASRClient(
                endpoint: cfg.endpoint,
                model: cfg.model,
                language: cfg.language,
                enableITN: cfg.enableITN,
                credentials: creds,
                allowExternalUpload: allowed,
                timeoutSeconds: timeout,
                session: session
            )
        case .volcengineDoubao:
            return VolcengineDoubaoASRClient(
                endpoint: cfg.endpoint,
                resourceID: cfg.resourceID,
                authMode: cfg.volcAuthMode,
                enableITN: cfg.enableITN,
                enableDDC: cfg.enableDDC,
                language: cfg.language,
                credentials: creds,
                allowExternalUpload: allowed,
                timeoutSeconds: timeout,
                session: session
            )
        case .googleGemini:
            return GoogleGeminiASRClient(
                endpointTemplate: cfg.endpoint,
                model: cfg.model,
                language: cfg.language,
                credentials: creds,
                allowExternalUpload: allowed,
                timeoutSeconds: timeout,
                session: session
            )
        case .googleCloudSTT:
            return GoogleCloudSTTASRClient(
                endpoint: cfg.endpoint,
                model: cfg.model,
                language: cfg.language,
                credentials: creds,
                allowExternalUpload: allowed,
                timeoutSeconds: timeout,
                session: session
            )
        case .deepgram:
            return DeepgramASRClient(
                endpoint: cfg.endpoint,
                model: cfg.model,
                language: cfg.language,
                smartFormat: cfg.enableITN,
                credentials: creds,
                allowExternalUpload: allowed,
                timeoutSeconds: timeout,
                session: session
            )
        case .openai, .groq:
            return OpenAICompatibleASRClient(
                endpoint: cfg.endpoint,
                model: cfg.model,
                apiKeyEnvVar: cfg.apiKeyEnvVar,
                allowExternalUpload: allowed,
                timeoutSeconds: timeout,
                session: session,
                providerTitle: mode.shortTitle,
                defaultLanguage: cfg.language,
                credentials: creds,
                allowLoopbackWithoutKey: false,
                fixedProvider: mode
            )
        case .openAICompatibleCloud:
            return OpenAICompatibleASRClient(
                endpoint: cfg.endpoint,
                model: cfg.model,
                apiKeyEnvVar: cfg.apiKeyEnvVar,
                allowExternalUpload: allowed,
                timeoutSeconds: timeout,
                session: session,
                providerTitle: mode.shortTitle,
                defaultLanguage: cfg.language,
                credentials: creds,
                allowLoopbackWithoutKey: true
            )
        }
    }

    /// Recognition time grows with the recording. A fixed limit fails long dictations, and every retry with them.
    static func recognitionTimeout(base: Double, audioFile: URL?) -> Double {
        let base = base.isFinite ? min(600, max(5, base)) : 25
        // Not `resourceValues`: a URL caches those, and the file was still growing a moment ago.
        guard let audioFile, let size = (try? FileManager.default.attributesOfItem(atPath: audioFile.path))?[.size] as? Int
        else { return base }
        let seconds = Double(size) / 32_000 // 16 kHz mono PCM16, as recorded by the app
        return max(base, min(600, base + max(0, seconds - 30) * 0.5))
    }

    public func resolveLLMCredentials(
        for presetID: String? = nil,
        config: RewriteProviderConfig? = nil,
        metadataOnly: Bool = false
    ) -> ResolvedLLMCredentials {
        let s = store.settings
        let id = presetID ?? s.rewritePresetID
        let preset = RewritePresetCatalog.shared.preset(id: id)
        let cfg = config ?? s.rewriteConfig(for: id)

        let ep = s.effectiveRewriteEndpoint(for: id, config: cfg)
        let isEffectiveLoopback = URL(string: ep).map(EngineEndpoint.loopback) ?? cfg.isLoopbackEndpoint
        if isEffectiveLoopback {
            return ResolvedLLMCredentials(apiKey: nil, hasKey: true, sourceLabel: uiText("本机免密钥"))
        }

        if cfg.reuseASRKey, let asrMode = preset.reusableASR, s.canReuseSpeechKey(for: id, config: cfg) {
            let asrCreds = resolveCredentials(for: asrMode, metadataOnly: metadataOnly)
            return ResolvedLLMCredentials(
                apiKey: metadataOnly ? nil : asrCreds.primary,
                hasKey: asrCreds.hasPrimary,
                sourceLabel: uiText("复用 \(asrMode.shortTitle) Key"),
                missingHint: uiText("尚未保存 \(asrMode.shortTitle) 语音识别 Key，请先配置或取消复用")
            )
        }

        switch cfg.credentialMode {
        case .environment:
            let envName = cfg.apiKeyEnvVar.trimmingCharacters(in: .whitespacesAndNewlines)
            let val = envName.isEmpty ? nil : ProcessInfo.processInfo.environment[envName]
            let has = !(val?.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ?? true)
            return ResolvedLLMCredentials(
                apiKey: metadataOnly ? nil : val,
                hasKey: has,
                sourceLabel: envName.isEmpty ? uiText("环境变量") : uiText("环境变量 \(envName)"),
                missingHint: envName.isEmpty ? uiText("请填写环境变量名") : uiText("未检测到环境变量 \(envName)")
            )
        case .keychain, .sessionOnly:
            if metadataOnly {
                let has = llmSecretPresenceResolver?(cfg.account(id), cfg.credentialMode) ?? false
                return ResolvedLLMCredentials(
                    apiKey: nil,
                    hasKey: has,
                    sourceLabel: cfg.credentialMode.title,
                    missingHint: uiText("请在「识别与润色」粘贴并保存 \(preset.localizedShortTitle) API Key")
                )
            }
            let val = llmSecretResolver?(cfg.account(id), cfg.credentialMode)
            return ResolvedLLMCredentials(
                apiKey: val,
                sourceLabel: cfg.credentialMode.title,
                missingHint: uiText("请在「识别与润色」粘贴并保存 \(preset.localizedShortTitle) API Key")
            )
        }
    }

    public func isRewriteConfigured(for presetID: String? = nil, config: RewriteProviderConfig? = nil) -> Bool {
        let s = store.settings
        let id = presetID ?? s.rewritePresetID
        let cfg = config ?? s.rewriteConfig(for: id)
        let ep = s.effectiveRewriteEndpoint(for: id, config: cfg)
        let model = cfg.model.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !ep.isEmpty, !model.isEmpty,
              let url = URL(string: ep), EngineEndpoint.allowed(url) else {
            return false
        }
        if EngineEndpoint.loopback(url) { return true }
        return resolveLLMCredentials(for: id, config: cfg, metadataOnly: true).hasKey
    }

    public func makeOpenAIRewriter(
        presetID: String? = nil,
        config: RewriteProviderConfig? = nil,
        timeoutSeconds: Double = 12,
        action: DictationAction? = nil
    ) -> OpenAICompatibleRewriter {
        let s = store.settings
        let id = presetID ?? s.rewritePresetID
        let preset = RewritePresetCatalog.shared.preset(id: id)
        let cfg = config ?? s.rewriteConfig(for: id)
        let creds = resolveLLMCredentials(for: id, config: cfg, metadataOnly: false)
        return OpenAICompatibleRewriter(
            preset: preset,
            config: cfg,
            apiKey: creds.apiKey,
            allowExternal: true,
            privateAppBundleIDs: s.privateAppBundleIDs,
            timeoutSeconds: timeoutSeconds,
            intensity: s.rewriteIntensity,
            toneStyle: action?.tone ?? s.rewriteToneStyle,
            customInstruction: s.rewriteCustomInstruction,
            translation: action?.language,
            translationTone: action?.tone,
            settings: s
        )
    }

    /// The online services this dictation may use: only those the user has authorised and configured.
    func onlineEndpoints(for bundleID: String, requested: Bool = false) -> (speech: String?, polish: String?) {
        guard !isPrivateApp(bundleID: bundleID) else { return (nil, nil) }
        let s = store.settings
        let cfg = s.cloudConfig(for: s.asrMode)
        let speech = s.asrMode != .localQwenHTTP && s.isUploadConsented(for: s.asrMode) && s.asrMode.acceptsEndpoint(cfg.endpoint)
            && resolveCredentials(for: s.asrMode, config: cfg, metadataOnly: true).hasPrimary
        let polish = (requested || s.aiPolishEnabled || s.rewriteMode == .openAICompatibleLLM) && isRewriteConfigured()
        return (speech ? cfg.endpoint : nil, polish ? s.effectiveRewriteEndpoint(for: s.rewritePresetID) : nil)
    }

    /// Call when recording starts. See `EngineEndpoint.preconnect`.
    public func preconnect(for bundleID: String, requested: Bool = false) {
        let (speech, polish) = onlineEndpoints(for: bundleID, requested: requested)
        if let speech { Task { [session] in await EngineEndpoint.preconnect(speech, session: session) } }
        if let polish { Task { await EngineEndpoint.preconnect(polish, session: OpenAICompatibleRewriter.sharedSession) } }
    }

    public func makeRewriter() -> TextRewriting {
        guard store.settings.aiPolishEnabled || store.settings.rewriteMode == .openAICompatibleLLM else {
            return LocalRuleRewriter()
        }
        return makeOpenAIRewriter()
    }

    public func isPrivateApp(bundleID: String) -> Bool {
        store.settings.privateAppBundleIDs.contains { $0.caseInsensitiveCompare(bundleID) == .orderedSame }
    }

    public func effectiveScene(requested: SceneMode?, activeAppName: String, activeBundleID: String) -> SceneMode {
        let req = requested ?? store.settings.defaultScene
        return req == .auto ? AppSceneDetector.detect(bundleID: activeBundleID, appName: activeAppName) : req
    }

    public static let maxAutoPolishChars = 1500
    public static let minCharsForDurationTrigger = 12

    public func shouldAutoPolish(
        rawText: String,
        scene: SceneMode,
        activeBundleID: String,
        audioDurationMs: Int = 0,
        action: DictationAction? = nil
    ) -> Bool {
        let s = store.settings
        if action != nil {
            // Asked for by pressing its key, so the switch and thresholds for automatic polish do not apply.
            return !isPrivateApp(bundleID: activeBundleID) && ChineseFormatter.effectiveCharCount(rawText) > 0 && isRewriteConfigured()
        }
        guard s.aiPolishEnabled || s.rewriteMode == .openAICompatibleLLM else { return false }
        guard !isPrivateApp(bundleID: activeBundleID) else { return false }
        guard scene != .coding else { return false }
        let count = ChineseFormatter.effectiveCharCount(rawText)
        guard count <= Self.maxAutoPolishChars else { return false }
        let meetsThreshold: Bool
        switch s.rewriteTriggerMode {
        case .always:
            meetsThreshold = count >= 1
        case .chars:
            meetsThreshold = count >= s.rewriteMinChars
        case .duration:
            if audioDurationMs > 0 {
                // Guard against long silence followed by a tiny reply (e.g. "好的").
                meetsThreshold = count >= Self.minCharsForDurationTrigger
                    && audioDurationMs >= s.rewriteMinDurationSeconds * 1000
            } else {
                // Sandbox or audio files without measured duration fall back to ~4 chars/s equivalent.
                meetsThreshold = count >= max(Self.minCharsForDurationTrigger, s.rewriteMinDurationSeconds * 4)
            }
        }
        guard meetsThreshold else { return false }
        return isRewriteConfigured()
    }

    private static func asrDestinationChanged(from old: AppSettings, to new: AppSettings) -> Bool {
        old.asrMode != new.asrMode
            || old.localQwenURL != new.localQwenURL
            || old.allowExternalAudioUpload != new.allowExternalAudioUpload
            || old.consentedCloudProviders != new.consentedCloudProviders
            || old.cloudProviderConfigs != new.cloudProviderConfigs
    }

    /// Runs ASR only (without waiting for LLM polish) so callers can show rules immediately or bound LLM wait.
    public func transcribeAudioFile(
        url: URL,
        activeBundleID: String = "local.qingyu.sandbox",
        target: FocusTarget? = nil
    ) async throws -> (asr: ASRResult, asrSettingsChanged: Bool) {
        try Task.checkCancellation()
        let effectiveBundleID = target?.bundleID ?? activeBundleID
        let client = makeASRClient(for: effectiveBundleID, audioFile: url)
        let initialSettings = store.settings
        // The word list stays on this computer. A cloud engine gets the recording and nothing else.
        let asr = try await client.transcribe(
            audioFileURL: url,
            contextHints: client is LocalQwenASRClient ? store.recognitionWords() : [],
            language: nil
        )
        try Task.checkCancellation()
        return (asr, Self.asrDestinationChanged(from: initialSettings, to: store.settings))
    }

    public func processAudioFile(
        url: URL,
        audioDurationMs: Int = 0,
        activeAppName: String = uiText("沙盒试写区"),
        activeBundleID: String = "local.qingyu.sandbox",
        target: FocusTarget? = nil,
        sceneOverride: SceneMode? = nil
    ) async throws -> CandidateSession {
        let effectiveBundleID = target?.bundleID ?? activeBundleID
        let (asr, asrChanged) = try await transcribeAudioFile(url: url, activeBundleID: effectiveBundleID, target: target)
        return await buildSession(
            rawText: asr.text,
            audioDurationMs: audioDurationMs,
            asrLatencyMs: asr.latencyMs,
            asrEngineLabel: asr.engineLabel,
            engineLocation: asr.location,
            activeAppName: activeAppName,
            activeBundleID: effectiveBundleID,
            target: target,
            sceneOverride: sceneOverride,
            localRulesOnly: asrChanged
        )
    }

    /// Runs alias-only prep + matched lexicon term extraction + LLM rewrite request.
    public func runLLMPolish(
        rawText: String,
        scene: SceneMode,
        activeBundleID: String,
        timeoutSeconds: Double = 12,
        action: DictationAction? = nil
    ) async throws -> RewriteResult? {
        let timeoutSeconds = action == nil ? timeoutSeconds : max(timeoutSeconds, DictationAction.timeoutSeconds(for: rawText))
        guard !isPrivateApp(bundleID: activeBundleID) else { return nil }
        let settings = store.settings
        let entries = store.entries
        let endpoint = settings.effectiveRewriteEndpoint(for: settings.rewritePresetID)
        let local = URL(string: endpoint).map(EngineEndpoint.loopback) == true
        let prepTask = Task.detached(priority: .userInitiated) {
            let (text, terms) = ChineseFormatter.prepareForLLM(rawText: rawText, entries: entries, settings: settings, scene: scene, maxTerms: 10, includeRelatedTerms: local)
            // Code names a model may not second-guess.
            let hints = scene == .coding ? [] : ChineseFormatter.soundHints(in: text, entries: entries, settings: settings)
            return (text, terms, hints)
        }
        let (prepared, matchedTerms, soundHints) = await withTaskCancellationHandler {
            await prepTask.value
        } onCancel: {
            prepTask.cancel()
        }
        try Task.checkCancellation()
        guard !prepared.isEmpty else { return nil }
        let rewriter = makeOpenAIRewriter(timeoutSeconds: timeoutSeconds, action: action)
        return try await rewriter.rewrite(
            preparedText: prepared,
            scene: scene,
            matchedTerms: matchedTerms,
            soundHints: soundHints,
            activeBundleID: activeBundleID,
            timeoutOverride: timeoutSeconds
        )
    }

    /// Every sentence goes to the polish model, short ones too, so words can be left to it.
    public var modelReadsDictations: Bool {
        (store.settings.aiPolishEnabled || store.settings.rewriteMode == .openAICompatibleLLM)
            && store.settings.rewriteTriggerMode == .always && isRewriteConfigured()
    }

    /// Sends the corrected words and nothing around them. Unchanged when the model does not answer.
    public func judge(_ pairs: [EditPair]) async -> [EditPair] {
        let open = pairs.filter { !$0.reverts }
        guard modelReadsDictations, !open.isEmpty, let words = CommonWords.shared else { return pairs }
        guard let reply = try? await makeOpenAIRewriter().answer(WordJudge.messages(for: open), timeout: 10) else { return pairs }
        return WordJudge.apply(reply, to: pairs, words: words) ?? pairs
    }

    /// Builds a formatted session using only local rules (plus an optional precomputed LLM text).
    public func buildRuleSession(
        rawText: String,
        audioDurationMs: Int = 0,
        asrLatencyMs: Int = 0,
        asrEngineLabel: String = uiText("本地模拟"),
        engineLocation: EngineLocation = .simulated,
        activeAppName: String = uiText("沙盒试写区"),
        activeBundleID: String = "local.qingyu.sandbox",
        target: FocusTarget? = nil,
        sceneOverride: SceneMode? = nil,
        externalPolishedText: String? = nil,
        rewriteEngineLabel: String? = nil,
        llmLatencyMs: Int? = nil,
        isPolishing: Bool = false,
        polishRejected: Bool = false,
        llmStatusNote: String? = nil,
        action: DictationAction? = nil,
        spellingContext: SpellingContext = .init(),
        sessionID: UUID = UUID()
    ) async -> CandidateSession {
        let activeBundleID = target?.bundleID ?? activeBundleID
        let settings = store.settings
        let effectiveScene = self.effectiveScene(requested: sceneOverride, activeAppName: activeAppName, activeBundleID: activeBundleID)
        let privateApp = isPrivateApp(bundleID: activeBundleID)
        let context = !privateApp && settings.useWindowContext && settings.fixSoundAlikes && action?.language == nil
            ? spellingContext : SpellingContext()
        let cleanExternal = privateApp ? nil : externalPolishedText?.trimmingCharacters(in: .whitespacesAndNewlines)
        let effectiveExternal = (cleanExternal?.isEmpty == false) ? cleanExternal : nil

        let start = Date()
        let entries = store.entries
        let rules = store.associations
        let history = privateApp ? [] : store.history
        let (formatted, associations) = await Task.detached(priority: .userInitiated) { [effectiveExternal] in
            let formatted = ChineseFormatter.format(
                rawText: rawText,
                scene: effectiveScene,
                settings: settings,
                entries: entries,
                externalPolishedText: effectiveExternal,
                action: action,
                context: context
            )
            let associations = settings.enableAssociations
                ? ChineseFormatter.predictAssociations(
                    for: formatted.primaryText,
                    rules: rules,
                    entries: entries,
                    history: history,
                    limit: settings.maxAssociations
                )
                : []
            return (formatted, associations)
        }.value
        let ruleMs = max(1, Int(Date().timeIntervalSince(start) * 1000))

        var session = CandidateSession(
            id: sessionID,
            rawText: rawText,
            editedText: formatted.primaryText,
            primaryStyle: formatted.primaryStyle,
            hasManualEdits: false,
            audioDurationMs: audioDurationMs,
            asrLatencyMs: asrLatencyMs,
            polishLatencyMs: ruleMs,
            scene: effectiveScene,
            activeAppName: activeAppName,
            activeBundleID: activeBundleID,
            target: target,
            isPrivateApp: privateApp,
            candidates: formatted.candidates,
            edits: formatted.edits,
            diffSegments: formatted.diffSegments,
            appliedReplacements: formatted.appliedReplacements,
            corrections: formatted.corrections,
            associations: associations,
            selectedIndex: formatted.recommendedIndex,
            asrEngineLabel: asrEngineLabel,
            engineLocation: engineLocation,
            rewriteEngineLabel: rewriteEngineLabel ?? (effectiveExternal != nil ? settings.activeRewritePreset.localizedShortTitle : uiText("本地安全规则")),
            llmLatencyMs: llmLatencyMs,
            isPolishing: isPolishing,
            polishRejected: polishRejected,
            cachedLLMPolish: effectiveExternal,
            llmStatusNote: llmStatusNote,
            action: action
        )
        session.spellingContext = context
        return session
    }

    public func buildSession(
        rawText: String,
        audioDurationMs: Int = 0,
        asrLatencyMs: Int = 0,
        asrEngineLabel: String = uiText("本地模拟"),
        engineLocation: EngineLocation = .simulated,
        activeAppName: String = uiText("沙盒试写区"),
        activeBundleID: String = "local.qingyu.sandbox",
        target: FocusTarget? = nil,
        sceneOverride: SceneMode? = nil,
        localRulesOnly: Bool = false
    ) async -> CandidateSession {
        let activeBundleID = target?.bundleID ?? activeBundleID
        let effectiveScene = self.effectiveScene(requested: sceneOverride, activeAppName: activeAppName, activeBundleID: activeBundleID)
        var externalText: String?
        var rewriteLabel = uiText("本地安全规则")
        var llmMs: Int?
        var statusNote: String?

        if !Task.isCancelled && !localRulesOnly && shouldAutoPolish(rawText: rawText, scene: effectiveScene, activeBundleID: activeBundleID, audioDurationMs: audioDurationMs) {
            do {
                if let res = try await runLLMPolish(rawText: rawText, scene: effectiveScene, activeBundleID: activeBundleID, timeoutSeconds: 12) {
                    if res.bypassedForPrivacy {
                        rewriteLabel = res.engineLabel
                    } else if !res.text.isEmpty {
                        externalText = res.text
                        rewriteLabel = res.engineLabel
                        llmMs = res.latencyMs
                    }
                }
            } catch let err as RewriteError {
                rewriteLabel = uiText("本地规则（\(err.shortLabel)）")
                statusNote = err.shortLabel
            } catch {
                rewriteLabel = uiText("本地规则（润色失败）")
                statusNote = uiText("润色失败")
            }
        }

        return await buildRuleSession(
            rawText: rawText,
            audioDurationMs: audioDurationMs,
            asrLatencyMs: asrLatencyMs,
            asrEngineLabel: asrEngineLabel,
            engineLocation: engineLocation,
            activeAppName: activeAppName,
            activeBundleID: activeBundleID,
            target: target,
            sceneOverride: effectiveScene,
            externalPolishedText: externalText,
            rewriteEngineLabel: rewriteLabel,
            llmLatencyMs: llmMs,
            llmStatusNote: statusNote
        )
    }

    /// Rebuilds a session for a new scene WITHOUT re-invoking the LLM (reuses cached polish text unless rejected).
    public func rebuildSession(_ session: CandidateSession, forScene newScene: SceneMode) async -> CandidateSession {
        await buildRuleSession(
            rawText: session.rawText,
            audioDurationMs: session.audioDurationMs,
            asrLatencyMs: session.asrLatencyMs,
            asrEngineLabel: session.asrEngineLabel,
            engineLocation: session.engineLocation,
            activeAppName: session.activeAppName,
            activeBundleID: session.activeBundleID,
            target: session.target,
            sceneOverride: newScene,
            externalPolishedText: session.polishRejected ? nil : session.cachedLLMPolish,
            rewriteEngineLabel: session.polishRejected ? uiText("本地安全规则") : session.rewriteEngineLabel,
            llmLatencyMs: session.polishRejected ? nil : session.llmLatencyMs,
            isPolishing: session.isPolishing,
            polishRejected: session.polishRejected,
            llmStatusNote: session.llmStatusNote,
            action: session.action,
            spellingContext: session.spellingContext,
            sessionID: session.id
        )
    }
}
