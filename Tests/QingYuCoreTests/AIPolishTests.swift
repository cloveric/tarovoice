import XCTest
import Darwin
@testable import QingYuCore

private struct QualityCaseFile: Decodable {
    struct CaseItem: Decodable {
        let id: String
        let original: String
        let replacement: String
        let expectPass: Bool
        let intensity: RewriteIntensity?
        let toneStyle: RewriteToneStyle?
    }
    let cases: [CaseItem]
}

final class AIPolishTests: XCTestCase {
    private func repoRoot() -> URL {
        URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
    }

    func testSharedPresetCatalogAndModelOverrides() {
        let catalog = RewritePresetCatalog.shared
        XCTAssertEqual(catalog.presets.count, 11)
        XCTAssertEqual(catalog.onlinePresets.count, 6)
        XCTAssertEqual(catalog.localPresets.count, 4)
        XCTAssertEqual(catalog.customPreset.id, "custom")

        let deepseek = catalog.preset(id: "deepseek")
        XCTAssertEqual(deepseek.defaultModel, "deepseek-flash")
        XCTAssertEqual(deepseek.resolvedBodyPatch(for: "deepseek-flash"), ["thinking": .object(["type": .string("disabled")])])

        let qwen = catalog.preset(id: "aliyunQwen")
        XCTAssertEqual(qwen.defaultModel, "qwen3.8-flash")
        XCTAssertEqual(qwen.suggestedModels, ["qwen3.8-flash", "qwen-flash", "qwen-plus"])
        XCTAssertTrue(qwen.modelNote?.contains("qwen-flash") == true)

        let gemini = catalog.preset(id: "googleGemini")
        XCTAssertEqual(gemini.reusableASR, .googleGemini)
        XCTAssertNotNil(gemini.modelNote)
        XCTAssertTrue(gemini.modelNote?.contains("gemini-3.5-flash-lite") == true)
        XCTAssertTrue(gemini.modelNote?.contains("gemini-4-helium") == true)
        XCTAssertEqual(gemini.resolvedBodyPatch(for: "gemini-3.5-flash-lite"), ["reasoning_effort": .string("minimal")])
        XCTAssertEqual(gemini.resolvedBodyPatch(for: "gemini-3.8-flash-001"), ["reasoning_effort": .string("low")])
        XCTAssertEqual(gemini.resolvedBodyPatch(for: "gemini-4-neon"), ["reasoning_effort": .string("low")])
        XCTAssertEqual(gemini.resolvedBodyPatch(for: "gemini-4-helium"), ["reasoning_effort": .string("low")])
        XCTAssertEqual(gemini.resolvedBodyPatch(for: "gemini-2.5-flash"), ["reasoning_effort": .string("minimal")])
        XCTAssertEqual(gemini.resolvedBodyPatch(for: "gemini-2.5-flash-lite"), ["reasoning_effort": .string("none")])

        let doubao = catalog.preset(id: "volcengineDoubao")
        XCTAssertNil(doubao.reusableASR)

        let llama = catalog.preset(id: "llamaCpp")
        XCTAssertEqual(llama.probe?.ports, [8080, 9931])

        let mlx = catalog.preset(id: "mlx")
        XCTAssertEqual(mlx.resolvedBodyPatch(for: "any"), ["chat_template_kwargs": .object(["enable_thinking": .bool(false)])])

        let openai = catalog.preset(id: "openai")
        XCTAssertEqual(openai.defaultModel, "gpt-5.6-luna")
        XCTAssertEqual(openai.resolvedBodyPatch(for: "gpt-5.6-luna"), ["reasoning_effort": .string("none")])

        let groq = catalog.preset(id: "groq")
        XCTAssertEqual(groq.defaultModel, "openai/gpt-oss-20b")
        XCTAssertEqual(groq.resolvedBodyPatch(for: "openai/gpt-oss-20b"), ["reasoning_effort": .string("low")])
    }

    func testSettingsLegacyMigrationAndPerPresetIsolation() throws {
        let legacyJSON = """
        {
          "rewriteMode": "openAICompatibleLLM",
          "allowExternalTextPolish": true,
          "remoteLLMEndpoint": "https://dashscope.aliyuncs.com/compatible-mode/v1/chat/completions",
          "remoteLLMModel": "qwen-turbo",
          "remoteLLMKeyEnvVar": "MY_QWEN_KEY"
        }
        """
        let migrated = try JSONDecoder().decode(AppSettings.self, from: Data(legacyJSON.utf8))
        XCTAssertTrue(migrated.aiPolishEnabled)
        XCTAssertEqual(migrated.rewritePresetID, "aliyunQwen")
        let qwenCfg = migrated.rewriteConfig(for: "aliyunQwen")
        XCTAssertEqual(qwenCfg.model, "qwen3.8-flash")
        XCTAssertEqual(qwenCfg.credentialMode, .environment)
        XCTAssertEqual(qwenCfg.apiKeyEnvVar, "MY_QWEN_KEY")

        // Clearing endpoint keeps it empty in rewriteConfig while effectiveRewriteEndpoint falls back to preset.
        var epSettings = AppSettings()
        var customDS = epSettings.rewriteConfig(for: "deepseek")
        customDS.endpoint = ""
        epSettings.setRewriteConfig(customDS, for: "deepseek")
        XCTAssertEqual(epSettings.rewriteConfig(for: "deepseek").endpoint, "")
        XCTAssertEqual(epSettings.effectiveRewriteEndpoint(for: "deepseek"), "https://api.deepseek.com/chat/completions")

        // Switching presets never wipes another preset's saved settings.
        var settings = AppSettings()
        var ds = settings.rewriteConfig(for: "deepseek")
        ds.model = "deepseek-v4-pro"
        ds.extraBodyJSON = "{\"top_p\": 0.8}"
        settings.setRewriteConfig(ds, for: "deepseek")

        settings.selectRewritePreset("googleGemini")
        var gm = settings.rewriteConfig(for: "googleGemini")
        gm.reuseASRKey = true
        settings.setRewriteConfig(gm, for: "googleGemini")

        settings.selectRewritePreset("deepseek")
        XCTAssertEqual(settings.rewriteConfig(for: "deepseek").model, "deepseek-v4-pro")
        XCTAssertEqual(settings.rewriteConfig(for: "deepseek").extraBodyJSON, "{\"top_p\": 0.8}")
        XCTAssertTrue(settings.rewriteConfig(for: "googleGemini").reuseASRKey)

        // Clamping + Doubao enableDDC round-trip.
        let clampJSON = """
        {
          "rewriteMinChars": 99999,
          "rewriteDirectTimeoutSeconds": 99.0,
          "cloudProviderConfigs": {
            "volcengineDoubao": {
              "endpoint": "https://openspeech.bytedance.com/api/v3/auc/bigmodel/recognize/flash",
              "model": "bigmodel",
              "enableDDC": true,
              "apiKeyEnvVar": "VOLC_ASR_API_KEY"
            }
          }
        }
        """
        let clamped = try JSONDecoder().decode(AppSettings.self, from: Data(clampJSON.utf8))
        XCTAssertEqual(clamped.rewriteMinChars, 1500)
        XCTAssertEqual(clamped.rewriteDirectTimeoutSeconds, 10.0)
        XCTAssertTrue(clamped.cloudConfig(for: .volcengineDoubao).enableDDC)
        XCTAssertFalse(AppSettings().cloudConfig(for: .volcengineDoubao).enableDDC)
    }

    func testQualityValidatorAgainstSharedEvalDataset() throws {
        let url = repoRoot().appendingPathComponent("eval/llm_polish_quality_cases.json")
        let file = try JSONDecoder().decode(QualityCaseFile.self, from: Data(contentsOf: url))
        XCTAssertGreaterThanOrEqual(file.cases.count, 35)
        for item in file.cases {
            let note = ChineseFormatter.llmRewriteQualityNote(
                from: item.original,
                to: item.replacement,
                intensity: item.intensity ?? .natural,
                toneStyle: item.toneStyle ?? .none
            )
            if item.expectPass {
                XCTAssertNil(note, "Expected PASS for \(item.id), got: \(note ?? "")")
            } else {
                XCTAssertNotNil(note, "Expected REJECT for \(item.id), but passed")
            }
        }
    }

    func testFormatterDecouplesLLMAdoptionFromAutoApplyHighRisk() {
        let settings = AppSettings()
        XCTAssertFalse(settings.autoApplyHighRiskEdits)

        let raw = "那个，预算大概十五万左右，不然的话到时候讨论不完。"
        let good = "预算约 15 万元，否则届时讨论不完。"
        let out = ChineseFormatter.format(rawText: raw, scene: .general, settings: settings, entries: [], externalPolishedText: good)
        XCTAssertEqual(out.primaryStyle, .aiPolished)
        XCTAssertEqual(out.primaryText, good)
        XCTAssertTrue(out.candidates.contains { $0.style == .polished && $0.text != good })
        XCTAssertEqual(ChineseFormatter.recomputeText(rawText: raw, edits: out.edits, settings: settings, scene: .general), good)

        // Default (rewriteStrictGuard = false) lets expressive/creative rewrites pass through freely,
        // blocking only empty/punctuation-only output.
        XCTAssertFalse(settings.rewriteStrictGuard)
        let bad = "预算约 50 万元，否则届时讨论不完。"
        let passByDefault = ChineseFormatter.format(rawText: raw, scene: .general, settings: settings, entries: [], externalPolishedText: bad)
        XCTAssertEqual(passByDefault.primaryStyle, .aiPolished)
        XCTAssertEqual(passByDefault.primaryText, bad)
        let punctOnly = ChineseFormatter.format(rawText: raw, scene: .general, settings: settings, entries: [], externalPolishedText: "。。。")
        XCTAssertNotEqual(punctOnly.primaryStyle, .aiPolished)

        // When strict drift guard is enabled, divergent rewrites are downgraded to candidate, never applied as primary.
        var strictSettings = settings
        strictSettings.rewriteStrictGuard = true
        let rejected = ChineseFormatter.format(rawText: raw, scene: .general, settings: strictSettings, entries: [], externalPolishedText: bad)
        XCTAssertNotEqual(rejected.primaryStyle, .aiPolished)
        XCTAssertNotEqual(rejected.primaryText, bad)
        XCTAssertTrue(rejected.candidates.contains { $0.style == .aiPolished && $0.text == bad })

        // Homophone edit layers cleanly on top of an accepted LLM rewrite.
        var edits = out.edits
        edits.append(TextEditItem(
            id: "homo-1",
            kind: .homophone,
            risk: .high,
            original: "讨论不完",
            replacement: "讨论完毕",
            reason: "同音词",
            applied: true
        ))
        XCTAssertEqual(
            ChineseFormatter.recomputeText(rawText: raw, edits: edits, settings: settings, scene: .general),
            "预算约 15 万元，否则届时讨论完毕。"
        )
    }

    func testPrepareForLLMKeepsFillersAndCapsMatchedTerms() {
        var entries: [LexiconEntry] = [
            LexiconEntry(term: "GitHub", aliases: ["git hub"]),
            LexiconEntry(term: "清语输入法", aliases: [])
        ]
        for i in 1...15 {
            entries.append(LexiconEntry(term: "术语\(i)"))
        }
        let raw = "嗯，把代码推到 git hub 上，不对，先测一下清语输入法，还有 " + (1...15).map { "术语\($0)" }.joined(separator: " ")
        let (prepared, terms) = ChineseFormatter.prepareForLLM(rawText: raw, entries: entries, settings: AppSettings(), maxTerms: 10)
        XCTAssertTrue(prepared.contains("嗯"))
        XCTAssertTrue(prepared.contains("不对"))
        XCTAssertTrue(prepared.contains("GitHub"))
        XCTAssertLessThanOrEqual(terms.count, 10)
        XCTAssertTrue(terms.contains("GitHub"))
    }

    func testPromptBuilderAndCleanModelOutput() throws {
        let msgs = RewritePromptBuilder.buildMessages(preparedText: "帮我查一下", scene: .chat, matchedTerms: ["GitHub"])
        XCTAssertEqual(msgs.count, 10) // system + four short example pairs + user
        XCTAssertEqual(msgs[0]["role"], "system")
        XCTAssertEqual(msgs[0]["content"], RewritePromptBuilder.systemPrompt)
        XCTAssertTrue(msgs.last?["content"]?.contains("<transcript>帮我查一下</transcript>") == true)
        XCTAssertTrue(msgs.last?["content"]?.contains("GitHub") == true)

        let c1 = RewritePromptBuilder.cleanModelOutput("<think>内部思考</think>\n整理后的文本")
        XCTAssertTrue(c1.strippedThink)
        XCTAssertEqual(c1.text, "整理后的文本")

        let c2 = RewritePromptBuilder.cleanModelOutput("<transcript>标签包裹</transcript>")
        XCTAssertFalse(c2.strippedThink)
        XCTAssertEqual(c2.text, "标签包裹")

        let preset = RewritePresetCatalog.shared.preset(id: "deepseek")
        var cfg = preset.defaultConfig
        cfg.extraBodyJSON = "{\"top_p\": 0.9, \"stream\": true}"
        let rewriter = OpenAICompatibleRewriter(preset: preset, config: cfg, apiKey: "sk-test")
        let built = try rewriter.buildRequestBody(preparedText: "你好", scene: .general, matchedTerms: [], includeThinkingPatch: true)
        XCTAssertTrue(built.appliedThinkingPatch)
        XCTAssertTrue(built.appliedTemperature)
        XCTAssertEqual(built.body["top_p"] as? Double, 0.9)
        XCTAssertEqual(built.body["stream"] as? Bool, false)
        let builtNoThink = try rewriter.buildRequestBody(preparedText: "你好", scene: .general, matchedTerms: [], includeThinkingPatch: false)
        XCTAssertFalse(builtNoThink.appliedThinkingPatch)
        XCTAssertNil(builtNoThink.body["thinking"])

        cfg.extraBodyJSON = "[1,2,3]"
        let badRewriter = OpenAICompatibleRewriter(preset: preset, config: cfg, apiKey: "sk-test")
        XCTAssertThrowsError(try badRewriter.buildRequestBody(preparedText: "你好", scene: .general, matchedTerms: [], includeThinkingPatch: true))
    }

    @MainActor
    func testPipelineThresholdKeyReuseAndCachedRebuild() async throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("qingyu-ai-polish-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: dir) }
        let store = LexiconStore(dataDirectory: dir)
        store.settings.selectRewritePreset("aliyunQwen")
        var cfg = store.settings.rewriteConfig(for: "aliyunQwen")
        cfg.reuseASRKey = true
        store.settings.setRewriteConfig(cfg, for: "aliyunQwen")
        store.settings.aiPolishEnabled = true
        store.settings.rewriteMinChars = 60

        let pipeline = DictationPipeline(
            store: store,
            secretResolver: { mode, _, _ in mode == .aliyunQwen ? "sk-reused" : nil },
            secretPresenceResolver: { mode, _, _ in mode == .aliyunQwen }
        )

        let creds = pipeline.resolveLLMCredentials(for: "aliyunQwen", metadataOnly: false)
        XCTAssertEqual(creds.apiKey, "sk-reused")
        XCTAssertTrue(pipeline.isRewriteConfigured(for: "aliyunQwen"))

        let shortText = String(repeating: "你", count: 30)
        let longText = String(repeating: "你", count: 65)
        let hugeText = String(repeating: "你", count: 1600)
        XCTAssertEqual(store.settings.rewriteTriggerMode, .always)
        XCTAssertTrue(pipeline.shouldAutoPolish(rawText: "好的", scene: .general, activeBundleID: "com.tencent.xinWeChat"))
        store.settings.rewriteTriggerMode = .chars
        XCTAssertFalse(pipeline.shouldAutoPolish(rawText: shortText, scene: .general, activeBundleID: "com.tencent.xinWeChat"))
        XCTAssertTrue(pipeline.shouldAutoPolish(rawText: longText, scene: .general, activeBundleID: "com.tencent.xinWeChat"))
        XCTAssertFalse(pipeline.shouldAutoPolish(rawText: hugeText, scene: .general, activeBundleID: "com.tencent.xinWeChat"))
        XCTAssertFalse(pipeline.shouldAutoPolish(rawText: longText, scene: .coding, activeBundleID: "com.microsoft.VSCode"))
        XCTAssertFalse(pipeline.shouldAutoPolish(rawText: longText, scene: .general, activeBundleID: "com.apple.Terminal"))

        // rebuildSession preserves cachedLLMPolish without calling the network.
        let base = await pipeline.buildRuleSession(
            rawText: "嗯，我们明天下午三点开会讨论一下。",
            sceneOverride: .general,
            externalPolishedText: "我们明天下午 3 点开会讨论。",
            rewriteEngineLabel: "通义千问",
            llmLatencyMs: 420
        )
        let rebuilt = await pipeline.rebuildSession(base, forScene: .chat)
        XCTAssertEqual(rebuilt.id, base.id)
        XCTAssertEqual(rebuilt.cachedLLMPolish, "我们明天下午 3 点开会讨论。")
        XCTAssertEqual(rebuilt.llmLatencyMs, 420)
        XCTAssertEqual(rebuilt.scene, .chat)

        // Rejected polish is NOT re-applied when rebuilding for another scene.
        var rejectedBase = base
        rejectedBase.polishRejected = true
        let rebuiltRejected = await pipeline.rebuildSession(rejectedBase, forScene: .notes)
        XCTAssertTrue(rebuiltRejected.polishRejected)
        XCTAssertNil(rebuiltRejected.cachedLLMPolish)
        XCTAssertNotEqual(rebuiltRejected.primaryStyle, .aiPolished)

        // Duration trigger mode honors audioDurationMs with a 12-char silence floor and ~4 chars/s fallback.
        store.settings.rewriteTriggerMode = .duration
        store.settings.rewriteMinDurationSeconds = 10
        XCTAssertTrue(pipeline.shouldAutoPolish(rawText: String(repeating: "你", count: 15), scene: .general, activeBundleID: "com.tencent.xinWeChat", audioDurationMs: 10_500))
        XCTAssertFalse(pipeline.shouldAutoPolish(rawText: "好的", scene: .general, activeBundleID: "com.tencent.xinWeChat", audioDurationMs: 12_000))
        XCTAssertFalse(pipeline.shouldAutoPolish(rawText: String(repeating: "你", count: 30), scene: .general, activeBundleID: "com.tencent.xinWeChat", audioDurationMs: 5_000))
        XCTAssertTrue(pipeline.shouldAutoPolish(rawText: String(repeating: "你", count: 45), scene: .general, activeBundleID: "com.tencent.xinWeChat", audioDurationMs: 0))

        // Always trigger mode polishes short utterances (≥1 effective char) while still guarding empty, >1500 chars, coding, and private apps.
        store.settings.rewriteTriggerMode = .always
        XCTAssertTrue(pipeline.shouldAutoPolish(rawText: "好的", scene: .general, activeBundleID: "com.tencent.xinWeChat", audioDurationMs: 600))
        XCTAssertTrue(pipeline.shouldAutoPolish(rawText: "嗯，今天下雨吗", scene: .chat, activeBundleID: "com.tencent.xinWeChat", audioDurationMs: 0))
        XCTAssertFalse(pipeline.shouldAutoPolish(rawText: "", scene: .general, activeBundleID: "com.tencent.xinWeChat", audioDurationMs: 1_000))
        XCTAssertFalse(pipeline.shouldAutoPolish(rawText: "。。！？", scene: .general, activeBundleID: "com.tencent.xinWeChat", audioDurationMs: 1_000))
        XCTAssertFalse(pipeline.shouldAutoPolish(rawText: hugeText, scene: .general, activeBundleID: "com.tencent.xinWeChat", audioDurationMs: 0))
        XCTAssertFalse(pipeline.shouldAutoPolish(rawText: "好的", scene: .coding, activeBundleID: "com.microsoft.VSCode", audioDurationMs: 0))
        XCTAssertFalse(pipeline.shouldAutoPolish(rawText: "好的", scene: .general, activeBundleID: "com.apple.Terminal", audioDurationMs: 0))
        let encodedAlways = try JSONEncoder().encode(store.settings)
        let decodedAlways = try JSONDecoder().decode(AppSettings.self, from: encodedAlways)
        XCTAssertEqual(decodedAlways.rewriteTriggerMode, .always)
    }

    private final class RecordedBodies: @unchecked Sendable {
        private let lock = NSLock()
        private var items: [String] = []
        func append(_ body: String) { lock.withLock { items.append(body) } }
        var count: Int { lock.withLock { items.count } }
        var first: String? { lock.withLock { items.first } }
    }

    func testCounselingTonePreservesPromptStructureAndSettings() throws {
        let tone = RewriteToneStyle.counseling
        let guidance = try XCTUnwrap(tone.promptGuidance)
        let example = try XCTUnwrap(tone.fewShotExample)
        var settings = AppSettings()
        XCTAssertEqual(settings.rewriteToneStyle, .none)
        settings.rewriteToneStyle = tone
        let encoded = try JSONEncoder().encode(settings)
        XCTAssertEqual(try JSONDecoder().decode(AppSettings.self, from: encoded).rewriteToneStyle, tone)
        XCTAssertEqual(tone.rawValue, "counseling")
        XCTAssertTrue(guidance.contains("人本") && guidance.contains("EFT"))
        for tier in RewriteIntensity.allCases {
            func messages(_ style: RewriteToneStyle) -> [[String: String]] {
                RewritePromptBuilder.buildMessages(preparedText: "我还没准备好。", scene: .chat,
                    matchedTerms: [], intensity: tier, toneStyle: style, customInstruction: "保留第一人称")
            }
            let prompt = messages(tone)
            XCTAssertEqual(prompt.count, messages(.warm).count)
            XCTAssertTrue(prompt[0]["content"]?.hasPrefix(RewritePromptBuilder.systemPrompt(for: tier)) == true)
            XCTAssertTrue(prompt[0]["content"]?.contains(guidance) == true)
            XCTAssertEqual(prompt[prompt.count - 2]["content"], example.output)
            XCTAssertTrue(prompt.last?["content"]?.contains("保留第一人称") == true)
            XCTAssertFalse(messages(.warm).description.contains("EFT"))
            XCTAssertNil(ChineseFormatter.llmRewriteQualityNote(from: example.input, to: example.output,
                                                                 intensity: tier, toneStyle: tone))
        }
    }

    func testCounselingRequestUsesOneLocalCall() async throws {
        let bodies = RecordedBodies()
        let server = try LocalMockServer { body, fd in
            bodies.append(body)
            let msg = #"{"choices":[{"finish_reason":"stop","message":{"content":"我想先缓一缓，明天再聊。"}}]}"#
            LocalMockServer.write(fd, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: \(msg.utf8.count)\r\nConnection: close\r\n\r\n\(msg)")
        }
        defer { server.stop() }
        let preset = RewritePresetCatalog.shared.customPreset
        var config = preset.defaultConfig
        config.endpoint = server.url + "/v1/chat/completions"
        config.model = "local-test"
        let provider = OpenAICompatibleRewriter(preset: preset, config: config, apiKey: nil, toneStyle: .counseling)
        let output = try await provider.rewrite(preparedText: "我想，嗯，先缓一缓，明天再聊。",
                                                scene: .chat, matchedTerms: [], activeBundleID: "test")
        XCTAssertEqual(output?.text, "我想先缓一缓，明天再聊。")
        XCTAssertEqual(bodies.count, 1)
        XCTAssertTrue(bodies.first?.contains("EFT") == true)
    }

    /// The model that reads the dictations says which corrections are names. Only the corrected words are sent.
    func testPolishModelJudgesCorrections() async throws {
        CommonWords.install(AutoLearnTests.words)
        defer { CommonWords.install(nil) }
        let bodies = RecordedBodies()
        let server = try LocalMockServer { body, fd in
            bodies.append(body)
            let verdict = body.contains("gutuup → GitHub") ? "sorry" : #"[\"时砚\", null]"#
            let msg = #"{"choices":[{"finish_reason":"stop","message":{"content":"\#(verdict)"}}]}"#
            LocalMockServer.write(fd, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: \(msg.utf8.count)\r\nConnection: close\r\n\r\n\(msg)")
        }
        defer { server.stop() }
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: dir) }
        let store = LexiconStore(dataDirectory: dir)
        store.settings.selectRewritePreset("custom")
        var config = store.settings.rewriteConfig(for: "custom")
        config.endpoint = server.url + "/v1/chat/completions"
        config.model = "local-test"
        store.settings.setRewriteConfig(config, for: "custom")
        let pipeline = await DictationPipeline(store: store)
        let phrase = EditPair(from: "实验负责", to: "时砚负责", certain: true)
        let remark = EditPair(from: "打球", to: "大球", certain: false, ordinary: true)
        store.settings.aiPolishEnabled = false
        let unasked = await pipeline.judge([phrase])
        XCTAssertEqual(unasked, [phrase])
        XCTAssertEqual(bodies.count, 0, "nothing is sent while polishing is off")
        store.settings.aiPolishEnabled = true
        store.settings.rewriteTriggerMode = .chars
        let readsAll = await pipeline.modelReadsDictations
        XCTAssertFalse(readsAll, "short sentences would never reach the model")
        store.settings.rewriteTriggerMode = .always
        let judged = await pipeline.judge([phrase, remark])
        XCTAssertEqual(judged.map(\.to), ["时砚", "大球"])
        XCTAssertEqual(judged.map(\.from), ["实验", "打球"])
        XCTAssertEqual(judged.map(\.declined), [false, true])
        let unclear = EditPair(from: "gutuup", to: "GitHub", certain: true)
        let kept = await pipeline.judge([unclear])
        XCTAssertEqual(kept, [unclear], "the rules decide when the model does not")
    }

    func testProgressive400RetryAndWallClockTimeout() async throws {
        let cache = ThinkingPatchDropCache()
        let bodies = RecordedBodies()
        let server = try LocalMockServer { body, fd in
            bodies.append(body)
            if body.contains("\"thinking\"") {
                let msg = "{\"error\":\"no thinking\"}"
                LocalMockServer.write(fd, "HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: \(msg.utf8.count)\r\nConnection: close\r\n\r\n\(msg)")
            } else if body.contains("\"temperature\"") {
                let msg = "{\"error\":\"no temperature\"}"
                LocalMockServer.write(fd, "HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: \(msg.utf8.count)\r\nConnection: close\r\n\r\n\(msg)")
            } else {
                let msg = "{\"choices\":[{\"finish_reason\":\"stop\",\"message\":{\"content\":\"整理完成\"}}]}"
                LocalMockServer.write(fd, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: \(msg.utf8.count)\r\nConnection: close\r\n\r\n\(msg)")
            }
        }
        defer { server.stop() }
        let preset = RewritePresetCatalog.shared.preset(id: "deepseek")
        var cfg = preset.defaultConfig
        cfg.endpoint = server.url + "/v1/chat/completions"
        let rewriter = OpenAICompatibleRewriter(preset: preset, config: cfg, apiKey: "k", timeoutSeconds: 5, dropCache: cache)
        let res = try await rewriter.rewrite(preparedText: "你好", scene: .general, matchedTerms: [], activeBundleID: "app")
        XCTAssertEqual(res?.text, "整理完成")
        XCTAssertTrue(cache.shouldDrop(endpoint: cfg.endpoint, model: cfg.model))
        XCTAssertTrue(cache.shouldDropTemperature(endpoint: cfg.endpoint, model: cfg.model))
        let count1 = bodies.count
        XCTAssertEqual(count1, 3)

        // Subsequent call sends only 1 request with both dropped.
        _ = try await rewriter.rewrite(preparedText: "你好", scene: .general, matchedTerms: [], activeBundleID: "app")
        let count2 = bodies.count
        XCTAssertEqual(count2, 4)

        // When HTTP 400 specifically mentions `temperature`, drop temperature FIRST without dropping the thinking patch.
        let tempCache = ThinkingPatchDropCache()
        let tempOnly = try LocalMockServer { body, fd in
            if body.contains("\"temperature\"") {
                let msg = "{\"error\":\"unsupported parameter: temperature\"}"
                LocalMockServer.write(fd, "HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: \(msg.utf8.count)\r\nConnection: close\r\n\r\n\(msg)")
            } else {
                let msg = "{\"choices\":[{\"finish_reason\":\"stop\",\"message\":{\"content\":\"只去温度\"}}]}"
                LocalMockServer.write(fd, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: \(msg.utf8.count)\r\nConnection: close\r\n\r\n\(msg)")
            }
        }
        defer { tempOnly.stop() }
        var toCfg = preset.defaultConfig
        toCfg.endpoint = tempOnly.url + "/v1/chat/completions"
        let toRW = OpenAICompatibleRewriter(preset: preset, config: toCfg, apiKey: "k", timeoutSeconds: 5, dropCache: tempCache)
        let toRes = try await toRW.rewrite(preparedText: "你好", scene: .general, matchedTerms: [], activeBundleID: "app")
        XCTAssertEqual(toRes?.text, "只去温度")
        XCTAssertTrue(tempCache.shouldDropTemperature(endpoint: toCfg.endpoint, model: toCfg.model))
        XCTAssertFalse(tempCache.shouldDrop(endpoint: toCfg.endpoint, model: toCfg.model))

        // HTTP 400 retry must share the remaining wall-clock budget instead of resetting the timeout (P2-13).
        let slow400 = try LocalMockServer { body, fd in
            usleep(280_000)
            let msg = body.contains("\"thinking\"") ? "{\"error\":\"no thinking\"}" : "{\"error\":\"no temp\"}"
            LocalMockServer.write(fd, "HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: \(msg.utf8.count)\r\nConnection: close\r\n\r\n\(msg)")
        }
        defer { slow400.stop() }
        var scfg = preset.defaultConfig
        scfg.endpoint = slow400.url + "/v1/chat/completions"
        let slowRW = OpenAICompatibleRewriter(preset: preset, config: scfg, apiKey: "k", timeoutSeconds: 0.45, dropCache: ThinkingPatchDropCache())
        let st0 = Date()
        do {
            _ = try await slowRW.rewrite(preparedText: "你好", scene: .general, matchedTerms: [], activeBundleID: "app", timeoutOverride: 0.45)
            XCTFail("Expected RewriteError.timeout")
        } catch let err as RewriteError {
            XCTAssertEqual(err, .timeout)
            XCTAssertLessThan(Date().timeIntervalSince(st0), 0.9)
        }

        // Trickling blank-line heartbeat response must still hit the total wall-clock timeout (P1-5).
        let trickle = try LocalMockServer { _, fd in
            LocalMockServer.write(fd, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n")
            for _ in 0..<25 {
                if !LocalMockServer.write(fd, "1\r\n\n\r\n") { break }
                usleep(120_000)
            }
        }
        defer { trickle.stop() }
        var tcfg = RewritePresetCatalog.shared.customPreset.defaultConfig
        tcfg.endpoint = trickle.url + "/v1/chat/completions"
        tcfg.model = "m"
        let trickleRW = OpenAICompatibleRewriter(preset: RewritePresetCatalog.shared.customPreset, config: tcfg, apiKey: nil, timeoutSeconds: 0.45)
        let t0 = Date()
        do {
            _ = try await trickleRW.rewrite(preparedText: "你好", scene: .general, matchedTerms: [], activeBundleID: "app", timeoutOverride: 0.45)
            XCTFail("Expected RewriteError.timeout")
        } catch let err as RewriteError {
            XCTAssertEqual(err, .timeout)
            XCTAssertLessThan(Date().timeIntervalSince(t0), 1.6)
        }
    }

    func testRewriteIntensityCustomInstructionAndQualityTiers() throws {
        // Prompt differentiation across all 3 intensity tiers + custom instruction injection
        let lightMsgs = RewritePromptBuilder.buildMessages(
            preparedText: "测试文本", scene: .general, matchedTerms: [], intensity: .light, customInstruction: ""
        )
        let naturalMsgs = RewritePromptBuilder.buildMessages(
            preparedText: "测试文本", scene: .general, matchedTerms: [], intensity: .natural, customInstruction: "语气随和"
        )
        let conciseMsgs = RewritePromptBuilder.buildMessages(
            preparedText: "测试文本", scene: .general, matchedTerms: [], intensity: .concise, customInstruction: ""
        )
        XCTAssertTrue(lightMsgs[0]["content"]?.contains("轻度保真模式") == true)
        XCTAssertTrue(lightMsgs[0]["content"]?.contains("anti gravity → Antigravity") == true)
        XCTAssertTrue(naturalMsgs[0]["content"]?.contains("自然润色模式") == true)
        XCTAssertTrue(naturalMsgs.last?["content"]?.contains("用户补充整理要求：语气随和") == true)
        XCTAssertTrue(conciseMsgs[0]["content"]?.contains("精炼总结模式") == true)
        XCTAssertGreaterThan(conciseMsgs.count, naturalMsgs.count) // includes extra concise distillation example

        // Concise intensity permits heavy distillation while STILL rejecting hallucinated numbers/negations
        let rambling = "那个我刚才想了半天啊，昨天试了两次，前天又试了三次，感觉上面那排按钮太多了显得有点挤，总之我觉得还是左右分栏看着最顺眼，顺便把标点留空也加上吧。"
        let distilled = "改为左右分栏，顺便加上标点留空。"
        XCTAssertNotNil(ChineseFormatter.llmRewriteQualityNote(from: rambling, to: distilled, intensity: .light))
        XCTAssertNil(ChineseFormatter.llmRewriteQualityNote(from: rambling, to: distilled, intensity: .concise))
        XCTAssertNotNil(ChineseFormatter.llmRewriteQualityNote(from: rambling, to: "不要改为左右分栏。", intensity: .concise))
        XCTAssertNotNil(ChineseFormatter.llmRewriteQualityNote(from: rambling, to: "改为左右分栏，预算 50 万。", intensity: .concise))

        // Settings JSON round-trip for new v0.7.1 fields + backwards compatibility
        var settings = AppSettings()
        settings.rewriteIntensity = .concise
        settings.rewriteToneStyle = .poetic
        settings.rewriteCustomInstruction = "偏要点列表"
        settings.punctuationStyle = .spaced
        settings.punctuationChatOnly = true
        let encoded = try JSONEncoder().encode(settings)
        let decoded = try JSONDecoder().decode(AppSettings.self, from: encoded)
        XCTAssertEqual(decoded.rewriteIntensity, .concise)
        XCTAssertEqual(decoded.rewriteToneStyle, .poetic)
        XCTAssertEqual(decoded.rewriteCustomInstruction, "偏要点列表")
        XCTAssertEqual(decoded.punctuationStyle, .spaced)
        XCTAssertTrue(decoded.punctuationChatOnly)

        // Tone style injects guidance only when non-default
        let poeticMsgs = RewritePromptBuilder.buildMessages(
            preparedText: "今晚月色不错", scene: .chat, matchedTerms: [], intensity: .natural, toneStyle: .poetic, customInstruction: ""
        )
        XCTAssertTrue(poeticMsgs.last?["content"]?.contains("诗情画意") == true)
        XCTAssertFalse(naturalMsgs.last?["content"]?.contains("语气风格要求") == true)

        // Default lexicon includes split-English fixes without corrupting model names, domains, or coding packages (P1-5)
        let entries = LexiconStore.defaultEntries()
        let formatted = ChineseFormatter.format(
            rawText: "我在用 anti gravity 和 deep seek 写代码。",
            scene: .general,
            settings: AppSettings(),
            entries: entries
        )
        XCTAssertTrue(formatted.primaryText.contains("Antigravity"))
        XCTAssertTrue(formatted.primaryText.contains("DeepSeek"))

        let safeBoundary = ChineseFormatter.format(
            rawText: "deepseek-chat 和 openai.com 以及性能 vs code 质量。",
            scene: .general,
            settings: AppSettings(),
            entries: entries
        )
        XCTAssertTrue(safeBoundary.primaryText.contains("deepseek-chat"))
        XCTAssertTrue(safeBoundary.primaryText.contains("openai.com"))
        XCTAssertTrue(safeBoundary.primaryText.contains("vs code"))

        let safeCoding = ChineseFormatter.format(
            rawText: "pip install openai",
            scene: .coding,
            settings: AppSettings(),
            entries: entries
        )
        XCTAssertEqual(safeCoding.primaryText, "pip install openai")

        // Round-2 P1-3: Sentence-ending period still allows ASCII alias replacement while protecting domains
        let sentencePeriod = ChineseFormatter.format(
            rawText: "I love type less. I am using deep seek.",
            scene: .general,
            settings: AppSettings(),
            entries: entries
        )
        XCTAssertEqual(sentencePeriod.primaryText, "I love Typeless. I am using DeepSeek.")

        // Round-2 P2-4: prepareForLLM in coding mode keeps ASCII case-only aliases untouched
        let (prepCoding, _) = ChineseFormatter.prepareForLLM(
            rawText: "pip install openai",
            entries: entries,
            settings: AppSettings(),
            scene: .coding,
            maxTerms: 10
        )
        XCTAssertEqual(prepCoding, "pip install openai")
    }

    func testPunctuationStylesScopeAndLLMPassThrough() {
        let sample = "v0.7.1 测完了，4:30 开会，预算 1,000 元，延迟 0.78 秒！详见 https://example.com/a,b，你方便吗？"
        let spaced = ChineseFormatter.applyPunctuationStyle(sample, style: .spaced)
        XCTAssertEqual(spaced, "v0.7.1 测完了 4:30 开会 预算 1,000 元 延迟 0.78 秒！详见 https://example.com/a,b 你方便吗？")

        let minimal = ChineseFormatter.applyPunctuationStyle(sample, style: .minimal)
        XCTAssertEqual(minimal, "v0.7.1 测完了 4:30 开会 预算 1,000 元 延迟 0.78 秒 详见 https://example.com/a,b 你方便吗")

        // P1-4: Protects quotes, numbered/Chinese lists, book titles, function args, score/clock fullwidth colons, and indentation
        XCTAssertEqual(
            ChineseFormatter.applyPunctuationStyle("他说“我到了。”然后走了", style: .spaced),
            "他说“我到了”然后走了"
        )
        XCTAssertEqual(
            ChineseFormatter.applyPunctuationStyle("1、核心功能；\n2、上线时间。", style: .spaced),
            "1、核心功能\n2、上线时间"
        )
        XCTAssertEqual(
            ChineseFormatter.applyPunctuationStyle("一、核心功能；\n  - 子项。", style: .spaced),
            "一、核心功能\n  - 子项"
        )
        XCTAssertEqual(
            ChineseFormatter.applyPunctuationStyle("我看了《你好，李焕英》，调用 foo(a, b)，比分是 3：1，时间 14：30。", style: .minimal),
            "我看了《你好，李焕英》 调用 foo(a, b) 比分是 3：1 时间 14：30"
        )

        // Preserves numbered list markers across lines
        let list = "1. 核心功能；\n2. 上线时间。"
        XCTAssertEqual(ChineseFormatter.applyPunctuationStyle(list, style: .spaced), "1. 核心功能\n2. 上线时间")

        // Chat-only scope & coding protection
        var s = AppSettings()
        s.punctuationStyle = .spaced
        s.punctuationChatOnly = true
        XCTAssertEqual(s.effectivePunctuationStyle(for: .chat), .spaced)
        XCTAssertEqual(s.effectivePunctuationStyle(for: .general), .standard)
        XCTAssertEqual(s.effectivePunctuationStyle(for: .coding), .standard)

        s.punctuationChatOnly = false
        XCTAssertEqual(s.effectivePunctuationStyle(for: .general), .spaced)
        XCTAssertEqual(s.effectivePunctuationStyle(for: .coding), .standard)

        // P2-1: Bulleted style preserved + alternatives follow punctuation style
        let enumOut = ChineseFormatter.format(
            rawText: "第一，看功能。第二，看时间。",
            scene: .general,
            settings: s,
            entries: []
        )
        XCTAssertEqual(enumOut.primaryStyle, .bulleted)
        XCTAssertEqual(enumOut.primaryText, "1. 看功能\n2. 看时间")

        // Applies deterministically to BOTH local rules and AI polish output + supports independent undo of punctuation edit (P2-2)
        let localOut = ChineseFormatter.format(
            rawText: "我刚看了一下，好像没问题，你方便直接发吗？",
            scene: .general,
            settings: s,
            entries: []
        )
        XCTAssertEqual(localOut.primaryText, "我刚看了一下 好像没问题 你方便直接发吗？")
        XCTAssertEqual(
            ChineseFormatter.recomputeText(rawText: "我刚看了一下，好像没问题，你方便直接发吗？", edits: localOut.edits, settings: s, scene: .general),
            localOut.primaryText
        )

        let aiOut = ChineseFormatter.format(
            rawText: "那个，我刚看了一下，好像没问题，你方便直接发吗？",
            scene: .general,
            settings: s,
            entries: [],
            externalPolishedText: "我刚看了一下，没问题，你方便直接发吗？"
        )
        XCTAssertEqual(aiOut.primaryStyle, .aiPolished)
        XCTAssertEqual(aiOut.primaryText, "我刚看了一下 没问题 你方便直接发吗？")
        var undonePunctEdits = aiOut.edits
        for idx in undonePunctEdits.indices where undonePunctEdits[idx].kind == .tonePolish {
            undonePunctEdits[idx].applied = false
        }
        XCTAssertEqual(
            ChineseFormatter.recomputeText(
                rawText: "那个，我刚看了一下，好像没问题，你方便直接发吗？",
                edits: undonePunctEdits,
                settings: s,
                scene: .general
            ),
            "我刚看了一下，没问题，你方便直接发吗？"
        )

        // Round-2 P2-5: Manual opt-in of a strict-guard downgraded LLM candidate when rule text had no punctuation still applies punctuation style
        var strictS = s
        strictS.rewriteStrictGuard = true
        let manualOut = ChineseFormatter.format(
            rawText: "下午三点开会",
            scene: .general,
            settings: strictS,
            entries: [],
            externalPolishedText: "下午四点开会，记得准时参加。"
        )
        XCTAssertNotEqual(manualOut.primaryStyle, .aiPolished)
        var manualEnabledEdits = manualOut.edits
        for idx in manualEnabledEdits.indices where manualEnabledEdits[idx].kind == .llmRewrite {
            manualEnabledEdits[idx].applied = true
        }
        XCTAssertEqual(
            ChineseFormatter.recomputeText(
                rawText: "下午三点开会",
                edits: manualEnabledEdits,
                settings: s,
                scene: .general
            ),
            "下午四点开会 记得准时参加"
        )
    }
}

private final class LocalMockServer: @unchecked Sendable {
    private let listenFD: Int32
    private var stopped = false
    private let lock = NSLock()
    let port: UInt16
    var url: String { "http://127.0.0.1:\(port)" }

    init(handler: @escaping @Sendable (String, Int32) -> Void) throws {
        let fd = Darwin.socket(AF_INET, SOCK_STREAM, 0)
        precondition(fd >= 0)
        var yes: Int32 = 1
        setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &yes, socklen_t(MemoryLayout<Int32>.size))
        var addr = sockaddr_in()
        addr.sin_len = UInt8(MemoryLayout<sockaddr_in>.size)
        addr.sin_family = sa_family_t(AF_INET)
        addr.sin_addr.s_addr = inet_addr("127.0.0.1")
        addr.sin_port = 0
        let rc = withUnsafePointer(to: &addr) {
            $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
                Darwin.bind(fd, $0, socklen_t(MemoryLayout<sockaddr_in>.size))
            }
        }
        precondition(rc == 0)
        precondition(Darwin.listen(fd, 16) == 0)
        var bound = sockaddr_in()
        var len = socklen_t(MemoryLayout<sockaddr_in>.size)
        _ = withUnsafeMutablePointer(to: &bound) {
            $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
                getsockname(fd, $0, &len)
            }
        }
        self.listenFD = fd
        self.port = UInt16(bigEndian: bound.sin_port)
        Thread.detachNewThread { [weak self] in
            while true {
                var caddr = sockaddr_in()
                var clen = socklen_t(MemoryLayout<sockaddr_in>.size)
                let cfd = withUnsafeMutablePointer(to: &caddr) {
                    $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
                        Darwin.accept(fd, $0, &clen)
                    }
                }
                if cfd < 0 { break }
                var noSigPipe: Int32 = 1
                setsockopt(cfd, SOL_SOCKET, SO_NOSIGPIPE, &noSigPipe, socklen_t(MemoryLayout<Int32>.size))
                Thread.detachNewThread {
                    var data = Data()
                    var buf = [UInt8](repeating: 0, count: 8192)
                    let sep = Data("\r\n\r\n".utf8)
                    var expectedTotal: Int? = nil
                    while true {
                        let n = Darwin.recv(cfd, &buf, buf.count, 0)
                        if n <= 0 { break }
                        data.append(contentsOf: buf[0..<n])
                        if expectedTotal == nil, let r = data.range(of: sep) {
                            let hdr = String(decoding: data[..<r.lowerBound], as: UTF8.self)
                            var contentLen = 0
                            for line in hdr.components(separatedBy: "\r\n") {
                                if line.lowercased().hasPrefix("content-length:") {
                                    contentLen = Int(line.dropFirst("content-length:".count).trimmingCharacters(in: .whitespaces)) ?? 0
                                }
                            }
                            expectedTotal = r.upperBound + contentLen
                        }
                        if let total = expectedTotal, data.count >= total { break }
                    }
                    let body: String
                    if let r = data.range(of: sep) {
                        body = String(decoding: data[r.upperBound...], as: UTF8.self)
                    } else {
                        body = ""
                    }
                    handler(body, cfd)
                    Darwin.close(cfd)
                }
                if let self {
                    self.lock.lock(); let s = self.stopped; self.lock.unlock()
                    if s { break }
                } else { break }
            }
        }
    }

    @discardableResult
    static func write(_ fd: Int32, _ text: String) -> Bool {
        let bytes = Array(text.utf8)
        return bytes.withUnsafeBytes { ptr in
            guard let base = ptr.baseAddress else { return false }
            return Darwin.send(fd, base, bytes.count, 0) == bytes.count
        }
    }

    func stop() {
        lock.lock(); stopped = true; lock.unlock()
        Darwin.close(listenFD)
    }
}
