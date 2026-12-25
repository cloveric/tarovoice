import XCTest
@testable import QingYuCore

private final class StubURLProtocol: URLProtocol, @unchecked Sendable {
    private static let lock = NSLock()
    private static var _handler: (@Sendable (URLRequest, Data?) throws -> (HTTPURLResponse, Data))?
    private static var _captured: [(URLRequest, Data?)] = []

    static func reset(handler: (@Sendable (URLRequest, Data?) throws -> (HTTPURLResponse, Data))? = nil) {
        lock.lock()
        defer { lock.unlock() }
        _handler = handler
        _captured = []
    }

    static var captured: [(URLRequest, Data?)] {
        lock.lock()
        defer { lock.unlock() }
        return _captured
    }

    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }

    override func startLoading() {
        let body = readBody(from: request)
        let handler: (@Sendable (URLRequest, Data?) throws -> (HTTPURLResponse, Data))?
        Self.lock.lock()
        Self._captured.append((request, body))
        handler = Self._handler
        Self.lock.unlock()

        guard let handler else {
            client?.urlProtocol(self, didFailWithError: URLError(.notConnectedToInternet))
            return
        }
        do {
            let (resp, data) = try handler(request, body)
            client?.urlProtocol(self, didReceive: resp, cacheStoragePolicy: .notAllowed)
            client?.urlProtocol(self, didLoad: data)
            client?.urlProtocolDidFinishLoading(self)
        } catch {
            client?.urlProtocol(self, didFailWithError: error)
        }
    }

    override func stopLoading() {}

    private func readBody(from request: URLRequest) -> Data? {
        if let body = request.httpBody { return body }
        guard let stream = request.httpBodyStream else { return nil }
        stream.open()
        defer { stream.close() }
        var data = Data()
        let bufSize = 4096
        let buf = UnsafeMutablePointer<UInt8>.allocate(capacity: bufSize)
        defer { buf.deallocate() }
        while stream.hasBytesAvailable {
            let read = stream.read(buf, maxLength: bufSize)
            if read <= 0 { break }
            data.append(buf, count: read)
        }
        return data
    }
}

final class CloudASRProviderTests: XCTestCase {
    private var dir: URL!
    private var wavURL: URL!
    private var session: URLSession!

    override func setUpWithError() throws {
        dir = FileManager.default.temporaryDirectory.appendingPathComponent("qingyu-cloud-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        wavURL = dir.appendingPathComponent("sample.wav")
        try makeMinimalWAV(sampleRate: 16000, channels: 1).write(to: wavURL)
        let cfg = URLSessionConfiguration.ephemeral
        cfg.protocolClasses = [StubURLProtocol.self]
        session = URLSession(configuration: cfg)
        StubURLProtocol.reset()
    }

    override func tearDownWithError() throws {
        StubURLProtocol.reset()
        session.invalidateAndCancel()
        try? FileManager.default.removeItem(at: dir)
    }

    private func makeMinimalWAV(sampleRate: UInt32, channels: UInt16) -> Data {
        var d = Data()
        d.append(contentsOf: "RIFF".utf8)
        d.append(contentsOf: withUnsafeBytes(of: UInt32(36 + 4).littleEndian, Array.init))
        d.append(contentsOf: "WAVEfmt ".utf8)
        d.append(contentsOf: withUnsafeBytes(of: UInt32(16).littleEndian, Array.init))
        d.append(contentsOf: withUnsafeBytes(of: UInt16(1).littleEndian, Array.init)) // PCM
        d.append(contentsOf: withUnsafeBytes(of: channels.littleEndian, Array.init))
        d.append(contentsOf: withUnsafeBytes(of: sampleRate.littleEndian, Array.init))
        let byteRate = sampleRate * UInt32(channels) * 2
        d.append(contentsOf: withUnsafeBytes(of: byteRate.littleEndian, Array.init))
        d.append(contentsOf: withUnsafeBytes(of: (channels * 2).littleEndian, Array.init))
        d.append(contentsOf: withUnsafeBytes(of: UInt16(16).littleEndian, Array.init))
        d.append(contentsOf: "data".utf8)
        d.append(contentsOf: withUnsafeBytes(of: UInt32(4).littleEndian, Array.init))
        d.append(Data([0, 0, 1, 0]))
        return d
    }

    func testAutomaticASRDoesNotSendChineseHints() async throws {
        let qwen = ASREngineMode.aliyunQwen.defaultConfig
        let credentials = ResolvedCloudCredentials(primary: "fixture")
        for model in [qwen.model, "qwen-audio-3.1-asr-flash"] {
            let native = model != qwen.model
            StubURLProtocol.reset { req, body in
                let json = try XCTUnwrap(JSONSerialization.jsonObject(with: try XCTUnwrap(body)) as? [String: Any])
                let options = try XCTUnwrap(json[native ? "parameters" : "asr_options"] as? [String: Any])
                XCTAssertNil(options["language"])
                XCTAssertNil(options["language_hints"])
                let response = HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
                let result = native ? #"{"output":{"sentence":{"text":"Hello."}}}"#
                    : #"{"choices":[{"message":{"content":"Hello."}}]}"#
                return (response, Data(result.utf8))
            }
            let client = AliyunQwenASRClient(endpoint: qwen.endpoint, model: model, credentials: credentials,
                                             allowExternalUpload: true, session: session)
            let result = try await client.transcribe(audioFileURL: wavURL, contextHints: [], language: nil)
            XCTAssertEqual(result.text, "Hello.")
        }

        StubURLProtocol.reset { req, body in
            let json = try XCTUnwrap(JSONSerialization.jsonObject(with: try XCTUnwrap(body)) as? [String: Any])
            let contents = try XCTUnwrap(json["contents"] as? [[String: Any]])
            let parts = try XCTUnwrap(contents.first?["parts"] as? [[String: Any]])
            let prompt = try XCTUnwrap(parts.first?["text"] as? String)
            XCTAssertTrue(prompt.contains("不翻译"))
            XCTAssertFalse(prompt.contains("主要语种提示"))
            let response = HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
            return (response, Data(#"{"candidates":[{"content":{"parts":[{"text":"はい。"}]}}]}"#.utf8))
        }
        let gemini = ASREngineMode.googleGemini.defaultConfig
        let client = GoogleGeminiASRClient(endpointTemplate: gemini.endpoint, model: gemini.model,
                                          credentials: credentials, allowExternalUpload: true, session: session)
        let result = try await client.transcribe(audioFileURL: wavURL, contextHints: [], language: nil)
        XCTAssertEqual(result.text, "はい。")
    }

    func testAliyunQwenChatCompletionsInputAudioContract() async throws {
        let token = "demo-aliyun-placeholder-001"
        StubURLProtocol.reset { req, body in
            XCTAssertEqual(req.url?.absoluteString, "https://dashscope.aliyuncs.com/compatible-mode/v1/chat/completions")
            XCTAssertEqual(req.value(forHTTPHeaderField: "Authorization"), "Bearer \(token)")
            let json = try XCTUnwrap(JSONSerialization.jsonObject(with: try XCTUnwrap(body)) as? [String: Any])
            XCTAssertEqual(json["model"] as? String, "qwen3-asr-flash")
            XCTAssertEqual(json["stream"] as? Bool, false)
            let messages = try XCTUnwrap(json["messages"] as? [[String: Any]])
            XCTAssertEqual(messages.count, 1) // no system message when hints empty
            let content = try XCTUnwrap(messages[0]["content"] as? [[String: Any]])
            XCTAssertEqual(content[0]["type"] as? String, "input_audio")
            let audio = try XCTUnwrap(content[0]["input_audio"] as? [String: Any])
            XCTAssertTrue((audio["data"] as? String ?? "").hasPrefix("data:audio/wav;base64,"))
            let opts = try XCTUnwrap(json["asr_options"] as? [String: Any])
            XCTAssertEqual(opts["language"] as? String, "zh")
            XCTAssertEqual(opts["enable_itn"] as? Bool, true)

            let resp = HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
            let payload = #"{"choices":[{"message":{"content":"你好世界"}}]}"#.data(using: .utf8)!
            return (resp, payload)
        }

        let client = AliyunQwenASRClient(
            endpoint: ASREngineMode.aliyunQwen.defaultConfig.endpoint,
            language: "zh",
            credentials: ResolvedCloudCredentials(primary: token),
            allowExternalUpload: true,
            session: session
        )
        let res = try await client.transcribe(audioFileURL: wavURL, contextHints: [], language: nil)
        XCTAssertEqual(res.text, "你好世界")
        XCTAssertEqual(res.location, .cloud)
    }

    func testQwenAudioFlashUsesNativeProtocolAndSameRegion() async throws {
        let model = "qwen-audio-3.1-asr-flash"
        for host in ["dashscope.aliyuncs.com", "dashscope-intl.aliyuncs.com"] {
            StubURLProtocol.reset { req, body in
                XCTAssertEqual(req.url?.absoluteString, "https://\(host)/api/v1/services/aigc/multimodal-generation/generation")
                let json = try XCTUnwrap(JSONSerialization.jsonObject(with: try XCTUnwrap(body)) as? [String: Any])
                let parameters = try XCTUnwrap(json["parameters"] as? [String: Any])
                XCTAssertEqual(parameters["format"] as? String, "wav")
                XCTAssertEqual(parameters["sample_rate"] as? String, "16000")
                XCTAssertEqual(parameters["language_hints"] as? [String], ["zh"])
                let input = try XCTUnwrap(json["input"] as? [String: Any])
                let messages = try XCTUnwrap(input["messages"] as? [[String: Any]])
                let content = try XCTUnwrap(messages.first?["content"] as? [[String: Any]])
                let audio = try XCTUnwrap(content.first?["input_audio"] as? [String: String])
                XCTAssertTrue(audio["data"]?.hasPrefix("data:audio/wav;base64,") == true)
                XCTAssertNil(json["asr_options"])
                let resp = HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
                return (resp, Data(#"{"output":{"sentence":{"text":"明天下午三点开会。"}}}"#.utf8))
            }
            let client = AliyunQwenASRClient(endpoint: "https://\(host)/compatible-mode/v1/chat/completions",
                model: model, language: "zh", credentials: .init(primary: "fixture"), allowExternalUpload: true, session: session)
            let result = try await client.transcribe(audioFileURL: wavURL, contextHints: [], language: nil)
            XCTAssertEqual(result.text, "明天下午三点开会。")
        }
    }

    func testVolcengineSingleKeyLegacyPairAndErrorHeader() async throws {
        let token = "demo-volc-key-002"
        StubURLProtocol.reset { req, body in
            XCTAssertEqual(req.url?.absoluteString, "https://openspeech.bytedance.com/api/v3/auc/bigmodel/recognize/flash")
            XCTAssertEqual(req.value(forHTTPHeaderField: "X-Api-Key"), token)
            XCTAssertNil(req.value(forHTTPHeaderField: "X-Api-App-Key"))
            XCTAssertEqual(req.value(forHTTPHeaderField: "X-Api-Resource-Id"), "volc.bigasr.auc_turbo")
            XCTAssertEqual(req.value(forHTTPHeaderField: "X-Api-Sequence"), "-1")
            let json = try XCTUnwrap(JSONSerialization.jsonObject(with: try XCTUnwrap(body)) as? [String: Any])
            let audio = try XCTUnwrap(json["audio"] as? [String: Any])
            XCTAssertEqual(audio["format"] as? String, "wav")
            XCTAssertEqual(audio["language"] as? String, "ja-JP")
            let resp = HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: ["X-Api-Status-Code": "20000000"])!
            return (resp, #"{"result":{"text":"豆包测试通过"}}"#.data(using: .utf8)!)
        }

        let single = VolcengineDoubaoASRClient(
            endpoint: ASREngineMode.volcengineDoubao.defaultConfig.endpoint,
            authMode: .apiKey,
            language: "ja",
            credentials: ResolvedCloudCredentials(primary: token),
            allowExternalUpload: true,
            session: session
        )
        let r1 = try await single.transcribe(audioFileURL: wavURL, contextHints: [], language: nil)
        XCTAssertEqual(r1.text, "豆包测试通过")

        StubURLProtocol.reset { req, _ in
            (HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!,
             Data(#"{"result":{"text":"不能接受缺失状态码的结果"}}"#.utf8))
        }
        do {
            _ = try await single.transcribe(audioFileURL: wavURL, contextHints: [], language: nil)
            XCTFail("A missing provider status must not be treated as success")
        } catch ASRError.invalidResponse {}

        // Legacy App ID + Access Token pair & non-20000000 status header
        let appID = "demo-app-999"
        StubURLProtocol.reset { req, _ in
            XCTAssertNil(req.value(forHTTPHeaderField: "X-Api-Key"))
            XCTAssertEqual(req.value(forHTTPHeaderField: "X-Api-App-Key"), appID)
            XCTAssertEqual(req.value(forHTTPHeaderField: "X-Api-Access-Key"), token)
            let resp = HTTPURLResponse(
                url: req.url!,
                statusCode: 200,
                httpVersion: nil,
                headerFields: ["X-Api-Status-Code": "45000001", "X-Api-Message": "invalid key \(token)"]
            )!
            return (resp, Data())
        }
        let pair = VolcengineDoubaoASRClient(
            endpoint: ASREngineMode.volcengineDoubao.defaultConfig.endpoint,
            authMode: .appKeyPair,
            credentials: ResolvedCloudCredentials(primary: token, secondary: appID),
            allowExternalUpload: true,
            session: session
        )
        do {
            _ = try await pair.transcribe(audioFileURL: wavURL, contextHints: [], language: nil)
            XCTFail("Expected serverError")
        } catch ASRError.serverError(let code, let msg) {
            XCTAssertEqual(code, 45000001)
            XCTAssertFalse(msg.contains(token), "Error message must redact API key")
            XCTAssertTrue(msg.contains("[REDACTED]"))
        }
    }

    func testGoogleGeminiAndCloudSTTUseHeaderNotQuery() async throws {
        let token = "demo-google-key-003"
        StubURLProtocol.reset { req, body in
            let urlStr = try XCTUnwrap(req.url?.absoluteString)
            XCTAssertEqual(urlStr, "https://generativelanguage.googleapis.com/v1beta/models/gemini-3.5-flash-lite:generateContent")
            XCTAssertNil(req.url?.query)
            XCTAssertEqual(req.value(forHTTPHeaderField: "x-goog-api-key"), token)
            let json = try XCTUnwrap(JSONSerialization.jsonObject(with: try XCTUnwrap(body)) as? [String: Any])
            let contents = try XCTUnwrap(json["contents"] as? [[String: Any]])
            let parts = try XCTUnwrap(contents[0]["parts"] as? [[String: Any]])
            XCTAssertEqual(parts.count, 2)
            XCTAssertTrue((parts[0]["text"] as? String)?.contains("fr") == true)
            let resp = HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
            return (resp, #"{"candidates":[{"content":{"parts":[{"thought":true,"text":"ignore"},{"text":"Gemini 转写"}]}}]}"#.data(using: .utf8)!)
        }
        let gemini = GoogleGeminiASRClient(
            endpointTemplate: ASREngineMode.googleGemini.defaultConfig.endpoint,
            model: ASREngineMode.googleGemini.defaultConfig.model,
            language: "fr",
            credentials: ResolvedCloudCredentials(primary: token),
            allowExternalUpload: true,
            session: session
        )
        let rg = try await gemini.transcribe(audioFileURL: wavURL, contextHints: [], language: nil)
        XCTAssertEqual(rg.text, "Gemini 转写")

        // Path traversal / query injection inside model name is rejected
        let badGemini = GoogleGeminiASRClient(
            endpointTemplate: ASREngineMode.googleGemini.defaultConfig.endpoint,
            model: "gemini?key=leak",
            credentials: ResolvedCloudCredentials(primary: token),
            allowExternalUpload: true,
            session: session
        )
        do {
            _ = try await badGemini.transcribe(audioFileURL: wavURL, contextHints: [], language: nil)
            XCTFail("Expected invalidEndpoint")
        } catch ASRError.invalidEndpoint {}

        // Google Cloud STT parses WAV header and uses x-goog-api-key
        StubURLProtocol.reset { req, body in
            XCTAssertEqual(req.url?.absoluteString, "https://speech.googleapis.com/v1/speech:recognize")
            XCTAssertEqual(req.value(forHTTPHeaderField: "x-goog-api-key"), token)
            let json = try XCTUnwrap(JSONSerialization.jsonObject(with: try XCTUnwrap(body)) as? [String: Any])
            let cfg = try XCTUnwrap(json["config"] as? [String: Any])
            XCTAssertEqual(cfg["encoding"] as? String, "LINEAR16")
            XCTAssertEqual(cfg["sampleRateHertz"] as? Int, 16000)
            XCTAssertEqual(cfg["languageCode"] as? String, "cmn-Hans-CN")
            XCTAssertEqual(cfg["alternativeLanguageCodes"] as? [String], ["en-US", "ja-JP"])
            let resp = HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
            return (resp, #"{"results":[{"alternatives":[{"transcript":"谷歌语音"}]}]}"#.data(using: .utf8)!)
        }
        let stt = GoogleCloudSTTASRClient(
            endpoint: ASREngineMode.googleCloudSTT.defaultConfig.endpoint,
            credentials: ResolvedCloudCredentials(primary: token),
            allowExternalUpload: true,
            session: session
        )
        let rs = try await stt.transcribe(audioFileURL: wavURL, contextHints: [], language: nil)
        XCTAssertEqual(rs.text, "谷歌语音")
    }

    func testDeepgramAndOpenAICompatibleContracts() async throws {
        let dgToken = "demo-dg-key-004"
        StubURLProtocol.reset { req, body in
            let url = try XCTUnwrap(req.url)
            let comps = try XCTUnwrap(URLComponents(url: url, resolvingAgainstBaseURL: false))
            XCTAssertEqual(comps.host, "api.deepgram.com")
            let items = Dictionary(uniqueKeysWithValues: (comps.queryItems ?? []).map { ($0.name, $0.value ?? "") })
            XCTAssertEqual(items["model"], "nova-3")
            XCTAssertEqual(items["language"], "multi")
            XCTAssertEqual(items["smart_format"], "true")
            XCTAssertEqual(req.value(forHTTPHeaderField: "Authorization"), "Token \(dgToken)")
            XCTAssertEqual(req.value(forHTTPHeaderField: "Content-Type"), "audio/wav")
            XCTAssertEqual(body?.prefix(4), Data("RIFF".utf8))
            let resp = HTTPURLResponse(url: url, statusCode: 200, httpVersion: nil, headerFields: nil)!
            return (resp, #"{"results":{"channels":[{"alternatives":[{"transcript":"Deepgram 成功"}]}]}}"#.data(using: .utf8)!)
        }
        let dg = DeepgramASRClient(
            endpoint: ASREngineMode.deepgram.defaultConfig.endpoint,
            credentials: ResolvedCloudCredentials(primary: dgToken),
            allowExternalUpload: true,
            session: session
        )
        let rd = try await dg.transcribe(audioFileURL: wavURL, contextHints: [], language: nil)
        XCTAssertEqual(rd.text, "Deepgram 成功")

        // OpenAI multipart
        let oaToken = "demo-oa-key-005"
        StubURLProtocol.reset { req, body in
            XCTAssertEqual(req.url?.absoluteString, "https://api.openai.com/v1/audio/transcriptions")
            XCTAssertEqual(req.value(forHTTPHeaderField: "Authorization"), "Bearer \(oaToken)")
            XCTAssertTrue((req.value(forHTTPHeaderField: "Content-Type") ?? "").hasPrefix("multipart/form-data; boundary="))
            let bodyStr = String(decoding: try XCTUnwrap(body), as: UTF8.self)
            XCTAssertTrue(bodyStr.contains("gpt-4o-mini-transcribe"))
            let resp = HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
            return (resp, #"{"text":"OpenAI 正常"}"#.data(using: .utf8)!)
        }
        let oa = OpenAICompatibleASRClient(
            endpoint: ASREngineMode.openai.defaultConfig.endpoint,
            model: "gpt-4o-mini-transcribe",
            apiKeyEnvVar: "OPENAI_API_KEY",
            allowExternalUpload: true,
            session: session,
            providerTitle: "OpenAI",
            credentials: ResolvedCloudCredentials(primary: oaToken)
        )
        let ro = try await oa.transcribe(audioFileURL: wavURL, contextHints: [], language: "zh")
        XCTAssertEqual(ro.text, "OpenAI 正常")
    }

    @MainActor
    func testGroqPresetThroughPipeline() async throws {
        let store = LexiconStore(dataDirectory: dir)
        store.settings.asrMode = .groq
        store.settings.setUploadConsent(true, for: .groq)
        let pipeline = DictationPipeline(store: store, secretResolver: { _, _, _ in "fixture" }, session: session)
        StubURLProtocol.reset { request, body in
            XCTAssertEqual(request.url?.absoluteString, "https://api.groq.com/openai/v1/audio/transcriptions")
            XCTAssertEqual(request.value(forHTTPHeaderField: "Authorization"), "Bearer fixture")
            let multipart = String(decoding: try XCTUnwrap(body), as: UTF8.self)
            XCTAssertTrue(multipart.contains("name=\"model\"\r\n\r\nwhisper-large-v3-turbo\r\n"))
            XCTAssertFalse(multipart.contains("name=\"language\""))
            XCTAssertTrue(multipart.contains("filename=\"audio.wav\""))
            let response = HTTPURLResponse(url: request.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
            return (response, Data(#"{"text":"听写成功。"}"#.utf8))
        }
        let result = try await pipeline.processAudioFile(url: wavURL)
        XCTAssertEqual(result.rawText, "听写成功。")
    }

    @MainActor
    func testConsentIsolationPrivateAppAndNoLexiconLeak() async throws {
        let store = LexiconStore(dataDirectory: dir)
        store.upsertEntry(LexiconEntry(term: "绝密词条X", aliases: ["绝密"]))
        store.settings.asrMode = .aliyunQwen
        store.settings.setUploadConsent(true, for: .aliyunQwen)

        let token = "demo-secret-006"
        let pipeline = DictationPipeline(
            store: store,
            secretResolver: { mode, slot, storage in
                (mode == .aliyunQwen && slot == .primary && storage == .keychain) ? token : nil
            },
            secretPresenceResolver: { mode, slot, storage in
                mode == .aliyunQwen && slot == .primary && storage == .keychain
            },
            session: session
        )

        // Switching to Google Gemini without consent keeps upload blocked!
        store.settings.asrMode = .googleGemini
        XCTAssertFalse(store.settings.isUploadConsented(for: .googleGemini))
        let gemClient = pipeline.makeASRClient()
        do {
            _ = try await gemClient.transcribe(audioFileURL: wavURL, contextHints: [], language: nil)
            XCTFail("Expected externalUploadDisabled when switching to unconsented provider")
        } catch ASRError.externalUploadDisabled {}
        XCTAssertTrue(StubURLProtocol.captured.isEmpty)

        // Private app forces local engine for EVERY cloud provider
        for mode in ASREngineMode.cloudProviders {
            store.settings.asrMode = mode
            store.settings.setUploadConsent(true, for: mode)
            XCTAssertEqual(pipeline.makeASRClient(for: "com.apple.Passwords").engineLocation, .local)
        }

        // Personal lexicon hints are NEVER sent to cloud provider
        store.settings.asrMode = .aliyunQwen
        StubURLProtocol.reset { req, body in
            let bodyStr = String(decoding: try XCTUnwrap(body), as: UTF8.self)
            XCTAssertFalse(bodyStr.contains("绝密词条X"), "Personal lexicon must never be sent to cloud ASR")
            let resp = HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
            return (resp, #"{"choices":[{"message":{"content":"普通句子"}}]}"#.data(using: .utf8)!)
        }
        let sessionResult = try await pipeline.processAudioFile(url: wavURL, activeBundleID: "com.example.notes")
        XCTAssertEqual(sessionResult.rawText, "普通句子")

        // metadataOnly health check never reads secret value
        let metaPipeline = DictationPipeline(
            store: store,
            secretResolver: { _, _, _ in
                XCTFail("checkHealth(metadataOnly: true) must not invoke secretResolver")
                return nil
            },
            secretPresenceResolver: { _, _, _ in true },
            session: session
        )
        let health = await metaPipeline.makeASRClient(metadataOnly: true).checkHealth()
        XCTAssertTrue(health.isHealthy)
    }

    func testRejectsHTTPExternalAndLegacyV02Migration() async throws {
        let httpClient = AliyunQwenASRClient(
            endpoint: "http://dashscope.aliyuncs.com/compatible-mode/v1/chat/completions",
            credentials: ResolvedCloudCredentials(primary: "demo-key"),
            allowExternalUpload: true,
            session: session
        )
        do {
            _ = try await httpClient.transcribe(audioFileURL: wavURL, contextHints: [], language: nil)
            XCTFail("Expected invalidEndpoint for HTTP external URL")
        } catch ASRError.invalidEndpoint {}

        let legacyJSON = """
        {
          "asrMode": "openAICompatibleCloud",
          "allowExternalAudioUpload": true,
          "cloudASREndpoint": "https://example.invalid/v1/audio/transcriptions",
          "cloudASRModel": "whisper-1",
          "cloudASRKeyEnvVar": "CUSTOM_ASR_KEY"
        }
        """
        let decoded = try JSONDecoder().decode(AppSettings.self, from: Data(legacyJSON.utf8))
        XCTAssertEqual(decoded.asrMode, .openAICompatibleCloud)
        XCTAssertTrue(decoded.isUploadConsented(for: .openAICompatibleCloud))
        XCTAssertFalse(decoded.isUploadConsented(for: .aliyunQwen))
        let cfg = decoded.cloudConfig(for: .openAICompatibleCloud)
        XCTAssertEqual(cfg.credentialMode, .environment)
        XCTAssertEqual(cfg.apiKeyEnvVar, "CUSTOM_ASR_KEY")
        XCTAssertFalse(decoded.hasCompletedOnboarding)
    }

    @MainActor
    func testLockedMetadataAndInvalidDestinationsNeverReadSecrets() async throws {
        let store = LexiconStore(dataDirectory: dir)
        let pipeline = DictationPipeline(store: store, secretResolver: { _, _, _ in
            XCTFail("A locked, metadata-only or invalid client must not resolve plaintext")
            return nil
        }, session: session)
        for mode in ASREngineMode.cloudProviders {
            store.settings.asrMode = mode
            _ = pipeline.makeASRClient()
            store.settings.setUploadConsent(true, for: mode)
            _ = pipeline.makeASRClient(metadataOnly: true)
            guard mode != .openAICompatibleCloud else { continue }
            var cfg = mode.defaultConfig
            cfg.endpoint = "https://wrong.invalid/audio"
            // Simulate an edited settings file that retained a provider grant.
            store.settings.cloudProviderConfigs[mode.rawValue] = cfg
            let client = pipeline.makeASRClient()
            let health = await client.checkHealth()
            XCTAssertFalse(health.isHealthy, mode.rawValue)
            do {
                _ = try await client.transcribe(audioFileURL: wavURL, contextHints: [], language: nil)
                XCTFail("Wrong host accepted for \(mode)")
            } catch ASRError.invalidEndpoint {}
        }
        XCTAssertTrue(StubURLProtocol.captured.isEmpty)
    }

    @MainActor
    func testCustomLoopbackGetsNoCredentialsFilenameOrLexicon() async throws {
        let store = LexiconStore(dataDirectory: dir)
        store.upsertEntry(LexiconEntry(term: "私密词条X", aliases: ["私密"]))
        let mode = ASREngineMode.openAICompatibleCloud
        var cfg = mode.defaultConfig
        cfg.endpoint = "http://127.0.0.1:8412/v1/audio/transcriptions"
        store.settings.asrMode = mode
        store.settings.setCloudConfig(cfg, for: mode)
        store.settings.customCredentialEndpoints[cfg.credentialMode.rawValue] = cfg.endpoint
        store.settings.setUploadConsent(true, for: mode)
        let pipeline = DictationPipeline(store: store, secretResolver: { _, _, _ in
            XCTFail("No secret for loopback")
            return nil
        }, session: session)
        StubURLProtocol.reset { req, body in
            XCTAssertNil(req.value(forHTTPHeaderField: "Authorization"))
            let form = String(decoding: try XCTUnwrap(body), as: UTF8.self)
            XCTAssertFalse(form.contains("私密词条X"))
            XCTAssertFalse(form.contains("sample.wav"))
            XCTAssertFalse(form.contains("name=\"prompt\""))
            return (HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!,
                    Data(#"{"text":"离线模拟"}"#.utf8))
        }
        _ = try await pipeline.processAudioFile(url: wavURL)
        XCTAssertEqual(StubURLProtocol.captured.count, 1)
    }

    func testConsentMigrationAndEndpointBoundaries() throws {
        for raw in [
            #"{"allowExternalAudioUpload":true,"asrMode":"openai","consentedCloudProviders":true}"#,
            #"{"allowExternalAudioUpload":true,"asrMode":"openAICompatibleCloud","cloudASREndpoint":null}"#,
            #"{"allowExternalAudioUpload":true,"asrMode":"groq"}"#
        ] {
            let decoded = try JSONDecoder().decode(AppSettings.self, from: Data(raw.utf8))
            XCTAssertFalse(decoded.isUploadConsented(for: decoded.asrMode))
        }
        let mode = ASREngineMode.openAICompatibleCloud
        for url in ["https://127.0.0.2", "https://localhost.", "https://[::ffff:127.0.0.1]",
                    "https://example.invalid/path?key=bad", "https://user@example.invalid"] {
            XCTAssertFalse(mode.acceptsEndpoint(url), url)
        }
        var settings = AppSettings()
        settings.setUploadConsent(true, for: .aliyunQwen)
        var cfg = ASREngineMode.aliyunQwen.defaultConfig
        cfg.endpoint = "https://dashscope-intl.aliyuncs.com/compatible-mode/v1/chat/completions"
        XCTAssertTrue(ASREngineMode.aliyunQwen.acceptsEndpoint(cfg.endpoint))
        settings.setCloudConfig(cfg, for: .aliyunQwen)
        XCTAssertFalse(settings.isUploadConsented(for: .aliyunQwen))
    }
}

extension CloudASRProviderTests {
    private func localClient(agent: Bool = true, address: String = LocalQwenASRClient.sharedAddress,
                             primary: String? = nil, backup: String? = nil) -> LocalQwenASRClient {
        StubURLProtocol.reset { request, _ in
            let url = try XCTUnwrap(request.url)
            let message: String
            if url.path.hasSuffix("/transcribe") || url.path == "/stream/start" {
                message = "明天下午三点开会。"
            } else {
                XCTAssertEqual(request.cachePolicy, .reloadIgnoringLocalCacheData)
                guard let body = url.port == 18412 ? backup : primary else { throw URLError(.cannotConnectToHost) }
                message = body
            }
            return (HTTPURLResponse(url: url, statusCode: 200, httpVersion: nil, headerFields: nil)!, Data(message.utf8))
        }
        return LocalQwenASRClient(baseURLString: address, session: session, localAgentEnabled: agent)
    }

    private var sharedReply: String { #"{"ok":true,"model":"/models/Qwen3-ASR-0.6B"}"# }
    private var agentReply: String { #"{"ok":true,"model":"Qwen3-ASR-0.6B","service":"qingyu-local-v1","state":"ready"}"# }
    private var taroBirdStatus: String {
        #"{"format":1,"service":"tarobot-qwen3-asr","installationId":"private-test-id","modelPresent":true,"activeRequests":1,"exiting":false,"consecutiveFailures":0,"watchdog":{"enabled":true}}"#
    }

    private func taroBirdClient(agent: Bool = true, status: String, code: Int = 200,
                                postCode: Int = 200, postBody: String = "听写成功") -> LocalQwenASRClient {
        StubURLProtocol.reset { request, _ in
            let url = try XCTUnwrap(request.url)
            let response: (Int, String)
            switch url.path {
            case "/health": response = (200, "ok\n")
            case "/status":
                if code == 0 { throw URLError(.timedOut) }
                response = (code, status)
            case "/transcribe": response = (postCode, postBody)
            default: throw URLError(.badURL)
            }
            return (HTTPURLResponse(url: url, statusCode: response.0, httpVersion: nil,
                                    headerFields: ["Content-Type": "text/plain; charset=utf-8"])!, Data(response.1.utf8))
        }
        return LocalQwenASRClient(session: session, localAgentEnabled: agent)
    }

    func testXASRPreviewIsOptInAndAcceptsRevisedHypotheses() async throws {
        let client = LocalQwenASRClient(baseURLString: LocalQwenASRClient.xasrAddress, session: session)
        StubURLProtocol.reset { request, _ in
            let health = request.url?.path == "/health"
            let result = health ? #"{"ok":true,"service":"qingyu-xasr-v1","model":"X-ASR","preview":"ndjson-v1"}"#
                : "{\"text\":\"时机\"}\ninvalid\n{\"text\":\"实机测试 X\"}\n"
            return (HTTPURLResponse(url: request.url!, statusCode: 200, httpVersion: nil,
                headerFields: ["Content-Type": health ? "application/json" : "application/x-ndjson"])!, Data(result.utf8))
        }
        actor Updates {
            var values = [String]()
            func add(_ text: String) { values.append(text) }
        }
        let received = Updates()
        await client.startXASRStream(wavURL)
        await client.startXASRStream(wavURL) { await received.add($0) }
        let values = await received.values
        XCTAssertEqual(values, ["时机", "实机测试 X"])
        let requests = StubURLProtocol.captured.filter { $0.0.url?.path == "/stream/start" }
        XCTAssertEqual(requests.count, 2)
        XCTAssertNil(requests.first?.0.value(forHTTPHeaderField: "Accept"))
        XCTAssertEqual(requests.last?.0.value(forHTTPHeaderField: "Accept"), "application/x-ndjson")
    }

    func testXASRProbesBeforeStreamingAndNeverFallsBackToQwen() async throws {
        let endpoint = LocalQwenASRClient.xasrAddress + "/"
        let valid = #"{"ok":true,"service":"qingyu-xasr-v1","model":"X-ASR-zh-en-480ms-int8"}"#
        let client = localClient(address: endpoint, primary: valid, backup: agentReply)
        let status = await client.checkHealth()
        XCTAssertTrue(status.isHealthy && status.isXASR && !status.isSenseVoice)
        await client.startXASRStream(wavURL)
        let result = try await client.transcribe(audioFileURL: wavURL, contextHints: ["private"], language: nil)
        XCTAssertEqual(result.engineLabel, "X-ASR")
        XCTAssertEqual(StubURLProtocol.captured.compactMap { $0.0.url?.path },
                       ["/health", "/health", "/stream/start", "/health", "/transcribe"])
        for reply in [sharedReply, "ok", agentReply, #"{"ok":true,"model":"SenseVoice"}"#] {
            let wrong = localClient(address: endpoint, primary: reply, backup: agentReply)
            await wrong.startXASRStream(wavURL)
            do {
                _ = try await wrong.transcribe(audioFileURL: wavURL, contextHints: [], language: nil)
                XCTFail("Unexpected X-ASR fallback")
            } catch {
                XCTAssertTrue(StubURLProtocol.captured.allSatisfy { $0.0.url?.port == 18414 && $0.0.url?.path == "/health" })
            }
        }
    }

    func testSenseVoiceReusesSharedServiceAndDoesNotFallBackFromDedicatedPort() async throws {
        for address in [LocalQwenASRClient.sharedAddress, LocalQwenASRClient.senseVoiceAddress + "/"] {
            for model in ["SenseVoiceSmall-int8", "sherpa-onnx-sense-voice-zh-en", "sense_voice"] {
                let client = localClient(address: address, primary: #"{"ok":true,"model":"\#(model)"}"#, backup: agentReply)
                let status = await client.checkHealth()
                XCTAssertEqual(status.localState, .shared)
                XCTAssertTrue(status.isSenseVoice)
                XCTAssertTrue(status.isHealthy)
                let result = try await client.transcribe(audioFileURL: wavURL, contextHints: [], language: nil)
                XCTAssertEqual(result.engineLabel, "SenseVoice")
                XCTAssertEqual(result.location, .local)
                XCTAssertTrue(StubURLProtocol.captured.allSatisfy { $0.0.url?.port == URL(string: address)?.port })
            }
        }
        let resident = localClient(backup: #"{"ok":true,"service":"qingyu-local-v1","model":"SenseVoiceSmall"}"#)
        let residentStatus = await resident.checkHealth()
        XCTAssertEqual(residentStatus.localState, .resident)
        XCTAssertTrue(residentStatus.isSenseVoice)
        let result = try await resident.transcribe(audioFileURL: wavURL, contextHints: [], language: nil)
        XCTAssertEqual(result.engineLabel, "SenseVoice")
        let unavailable = localClient(address: LocalQwenASRClient.senseVoiceAddress, backup: agentReply)
        let status = await unavailable.checkHealth()
        XCTAssertEqual(status.localState, .offline)
        XCTAssertEqual(StubURLProtocol.captured.map { $0.0.url?.port }, [18413])
    }

    func testOnlyQwenIsSentTheWordList() async throws {
        func sent(_ client: LocalQwenASRClient) async throws -> [String]? {
            _ = try await client.transcribe(audioFileURL: wavURL, contextHints: ["时砚"], language: nil)
            let body = try XCTUnwrap(StubURLProtocol.captured.last { $0.0.url?.path == "/transcribe" }?.1)
            let fields = try XCTUnwrap(JSONSerialization.jsonObject(with: body) as? [String: Any])
            XCTAssertNotNil(fields["path"])
            return fields["words"] as? [String]
        }
        let qwen = try await sent(localClient(backup: agentReply))
        XCTAssertEqual(qwen, ["时砚"])
        for model in ["SenseVoiceSmall", "Paraformer-zh-small-int8"] {
            let other = try await sent(localClient(primary: #"{"ok":true,"model":"\#(model)"}"#))
            XCTAssertNil(other, model)
        }
    }

    func testParaformerIsSharedOnTheCommonPortAndAloneOnItsOwn() async throws {
        let ready = #"{"ok":true,"model":"Paraformer-zh-small-int8"}"#
        for address in [LocalQwenASRClient.sharedAddress, LocalQwenASRClient.paraformerAddress + "/"] {
            let client = localClient(address: address, primary: ready, backup: agentReply)
            let status = await client.checkHealth()
            XCTAssertEqual(status.localState, .shared)
            XCTAssertTrue(status.isHealthy && status.isParaformer && !status.isSenseVoice && !status.isXASR)
            let result = try await client.transcribe(audioFileURL: wavURL, contextHints: [], language: nil)
            XCTAssertEqual(result.engineLabel, "Paraformer")
            XCTAssertTrue(StubURLProtocol.captured.allSatisfy { $0.0.url?.port == URL(string: address)?.port })
        }
        XCTAssertEqual(LocalQwenASRClient(baseURLString: LocalQwenASRClient.paraformerAddress).displayName, "Paraformer")
        for (address, reply) in [(LocalQwenASRClient.paraformerAddress, sharedReply),
                                 (LocalQwenASRClient.paraformerAddress, #"{"ok":true,"model":"SenseVoiceSmall-int8"}"#),
                                 (LocalQwenASRClient.paraformerAddress, "ok"),
                                 (LocalQwenASRClient.senseVoiceAddress, ready), (LocalQwenASRClient.xasrAddress, ready)] {
            let client = localClient(address: address, primary: reply, backup: agentReply)
            let status = await client.checkHealth()
            XCTAssertEqual(status.localState, .conflict, "\(address) \(reply)")
            do {
                _ = try await client.transcribe(audioFileURL: wavURL, contextHints: [], language: nil)
                XCTFail("Used another model on a reserved port")
            } catch {
                XCTAssertTrue(StubURLProtocol.captured.allSatisfy { $0.0.url?.path == "/health" })
            }
        }
    }

    func testSenseVoicePresetDoesNotUseAnotherEngineOnItsPort() async {
        for reply in [sharedReply, agentReply, "ok", #"{"ok":true,"model":"unrelated"}"#] {
            let client = localClient(address: LocalQwenASRClient.senseVoiceAddress, primary: reply, backup: agentReply)
            let status = await client.checkHealth()
            XCTAssertEqual(status.localState, .conflict)
            do {
                _ = try await client.transcribe(audioFileURL: wavURL, contextHints: [], language: nil)
                XCTFail("Used another service on the SenseVoice port")
            } catch {
                XCTAssertTrue(StubURLProtocol.captured.allSatisfy { $0.0.url?.port == 18413 && $0.0.url?.path == "/health" })
            }
        }
        let custom = localClient(address: "http://127.0.0.1:19001", primary: #"{"ok":true,"model":"custom"}"#)
        let status = await custom.checkHealth()
        XCTAssertTrue(status.isHealthy)
    }

    func testTaroBirdPlainHealthAndStatusShareWithOrWithoutAgent() async throws {
        for agent in [false, true] {
            let client = taroBirdClient(agent: agent, status: taroBirdStatus)
            let health = await client.checkHealth()
            XCTAssertTrue(health.isHealthy)
            XCTAssertEqual(health.localState, .shared)
            XCTAssertTrue(health.title.contains("TaroBird"))
            XCTAssertFalse(health.detail.contains("private-test-id"))
            let result = try await client.transcribe(audioFileURL: wavURL, contextHints: [], language: nil)
            XCTAssertEqual(result.text, "听写成功")
            let requests = StubURLProtocol.captured.map(\.0)
            XCTAssertEqual(requests.map { $0.url?.path }, ["/health", "/status", "/health", "/status", "/transcribe"])
            XCTAssertTrue(requests.allSatisfy { $0.url?.port == 8412 })
            XCTAssertTrue(requests.dropLast().allSatisfy { $0.httpMethod == "GET" && $0.cachePolicy == .reloadIgnoringLocalCacheData })
        }
    }

    func testConflictingDefaultPortNeverReceivesFilePath() async {
        let client = taroBirdClient(agent: false, status: "{}", postBody: "Demo Service Home")
        do {
            _ = try await client.transcribe(audioFileURL: wavURL, contextHints: [], language: nil)
            XCTFail("Unrelated HTTP service accepted as ASR")
        } catch {
            XCTAssertFalse(StubURLProtocol.captured.contains { $0.0.httpMethod == "POST" })
        }
    }

    func testPlainHealthAloneCannotIdentifyASRorResident() async {
        for (code, body) in [(200, "ok"), (200, "<html>"), (404, "not found"), (302, taroBirdStatus),
                             (200, #"{"format":1,"service":"other"}"#), (200, #"{"format":true,"service":"tarobot-qwen3-asr"}"#)] {
            let h = await taroBirdClient(agent: false, status: body, code: code).checkHealth()
            XCTAssertFalse(h.isHealthy)
            XCTAssertEqual(StubURLProtocol.captured.map { $0.0.url?.path }, ["/health", "/status"])
        }
        let agent = await taroBirdClient(status: taroBirdStatus).checkAgentPort()
        XCTAssertEqual(agent.localState, .conflict)
        XCTAssertEqual(StubURLProtocol.captured.count, 1)
    }

    func testTaroBirdUnavailableDoesNotRaceSecondModel() async {
        for code in [0, 429, 503] {
            let h = await taroBirdClient(status: taroBirdStatus, code: code).checkHealth()
            XCTAssertEqual(h.localState, .busy)
            XCTAssertEqual(StubURLProtocol.captured.count, 2)
        }
        let exiting = await taroBirdClient(status: #"{"service":"tarobot-qwen3-asr","format":1,"exiting":true}"#).checkHealth()
        XCTAssertEqual(exiting.localState, .loading)
        let missing = await taroBirdClient(status: #"{"service":"tarobot-qwen3-asr","format":1,"modelPresent":false}"#).checkHealth()
        XCTAssertEqual(missing.localState, .failed)
    }

    func testResidentYieldsBetweenProbeAndPost() async throws {
        let (agent, status) = (agentReply, taroBirdStatus)
        StubURLProtocol.reset { request, _ in
            let url = try XCTUnwrap(request.url)
            if StubURLProtocol.captured.count == 1 { throw URLError(.cannotConnectToHost) }
            let response: (Int, String)
            switch (url.port, url.path) {
            case (18412, "/health"): response = (200, agent)
            case (18412, "/transcribe"): response = (503, "model not ready")
            case (8412, "/health"): response = (200, "ok")
            case (8412, "/status"): response = (200, status)
            case (8412, "/transcribe"): response = (200, "已切换")
            default: throw URLError(.badURL)
            }
            return (HTTPURLResponse(url: url, statusCode: response.0, httpVersion: nil, headerFields: nil)!, Data(response.1.utf8))
        }
        let client = LocalQwenASRClient(session: session, localAgentEnabled: true)
        let result = try await client.transcribe(audioFileURL: wavURL, contextHints: [], language: nil)
        XCTAssertEqual(result.text, "已切换")
        XCTAssertEqual(StubURLProtocol.captured.filter { $0.0.httpMethod == "POST" }.map { $0.0.url?.port }, [18412, 8412])
    }

    func testTaroBirdSilenceAndBusyDoNotResubmit() async throws {
        for (code, body) in [(422, "no speech recognized"), (503, "service busy; retry")] {
            let client = taroBirdClient(status: taroBirdStatus, postCode: code, postBody: body)
            do {
                _ = try await client.transcribe(audioFileURL: wavURL, contextHints: [], language: nil)
                XCTFail("Expected a rejected recording")
            } catch let error as ASRError {
                XCTAssertEqual(error, code == 422 ? .emptyTranscript : .serverError(code, body))
            }
            XCTAssertEqual(StubURLProtocol.captured.filter { $0.0.httpMethod == "POST" }.count, 1)
        }
    }

    func testExistingTaroBirdAlwaysWins() async throws {
        let client = localClient(primary: sharedReply, backup: agentReply)
        let health = await client.checkHealth()
        XCTAssertEqual(health.localState, .shared)
        XCTAssertFalse(health.detail.contains("/models/"))
        _ = try await client.transcribe(audioFileURL: wavURL, contextHints: [], language: nil)
        XCTAssertEqual(StubURLProtocol.captured.compactMap { $0.0.url?.port }, [8412, 8412, 8412])
    }

    func testNoResidentProbeUnlessEnabledAndDefault() async {
        let first = await localClient(agent: false, backup: agentReply).checkHealth()
        XCTAssertEqual(first.localState, .offline)
        XCTAssertEqual(StubURLProtocol.captured.count, 1)
        let custom = await localClient(address: "http://localhost:8899/asr/", backup: agentReply).checkHealth()
        XCTAssertEqual(custom.localState, .offline)
        XCTAssertEqual(StubURLProtocol.captured.compactMap { $0.0.url?.absoluteString }, ["http://localhost:8899/asr/health"])
    }

    func testLocalConflictIsNotReady() async throws {
        for body in [#"{"ok":true}"#, #"{"ok":true,"model":"another"}"#, "<html>", #"{"ok":1}"#] {
            let h = await localClient(agent: false, primary: body).checkHealth()
            XCTAssertFalse(h.isHealthy)
            XCTAssertEqual(h.localState, .conflict)
        }
        let wrongPort = localClient(backup: sharedReply)
        let status = await wrongPort.checkHealth()
        XCTAssertEqual(status.localState, .conflict)
        XCTAssertTrue(status.detail.contains("18412"))
        do {
            _ = try await wrongPort.transcribe(audioFileURL: wavURL, contextHints: [], language: nil)
            XCTFail("Unexpected transcription")
        } catch ASRError.serviceUnavailable { }
        XCTAssertTrue(StubURLProtocol.captured.allSatisfy { $0.0.httpMethod == "GET" })
    }

    func testAgentRoutingAndReturnToShared() async throws {
        let client = localClient(backup: agentReply)
        let health = await client.checkHealth()
        XCTAssertEqual(health.localState, .resident)
        _ = try await client.transcribe(audioFileURL: wavURL, contextHints: [], language: nil)
        XCTAssertEqual(StubURLProtocol.captured.last?.0.url?.absoluteString, "http://127.0.0.1:18412/transcribe")
        _ = localClient(primary: sharedReply, backup: agentReply)
        _ = try await client.transcribe(audioFileURL: wavURL, contextHints: [], language: nil)
        XCTAssertEqual(StubURLProtocol.captured.last?.0.url?.port, 8412)
        let conflict = await localClient(primary: "other", backup: agentReply).checkHealth()
        XCTAssertTrue(conflict.isHealthy)
        XCTAssertTrue(conflict.detail.contains("8412"))
    }

    func testLocalStartupAndBusyNeverTriggerSecondModel() async {
        let loading = await localClient(primary: #"{"ok":false,"state":"loading"}"#, backup: agentReply).checkHealth()
        XCTAssertEqual(loading.localState, .loading)
        XCTAssertEqual(StubURLProtocol.captured.count, 1)
        StubURLProtocol.reset { _, _ in throw URLError(.timedOut) }
        let busy = await LocalQwenASRClient(session: session, localAgentEnabled: true).checkHealth()
        XCTAssertEqual(busy.localState, .busy)
        XCTAssertEqual(StubURLProtocol.captured.count, 1)
        let failed = await localClient(backup: #"{"ok":false,"state":"failed","service":"qingyu-local-v1"}"#).checkHealth()
        XCTAssertEqual(failed.localState, .failed)
    }
}

extension CloudASRProviderTests {
    func testSpellingLineInActualPolishRequests() async throws {
        let preset = RewritePresetCatalog.shared.preset(id: "custom")
        let hints = ["LinuxDo", "Linux", "未命中的同音词"]
        for local in [false, true] {
            StubURLProtocol.reset { request, _ in
                let ok = HTTPURLResponse(url: request.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
                let body = #"{"choices":[{"finish_reason":"stop","message":{"content":"打开 Linux.do。"}}]}"#
                return (ok, Data(body.utf8))
            }
            var cfg = preset.defaultConfig
            cfg.endpoint = local ? "http://127.0.0.1:8412/mock" : "https://example.invalid/mock"
            cfg.model = "fixture"
            let writer = OpenAICompatibleRewriter(preset: preset, config: cfg, apiKey: "fixture",
                privateAppBundleIDs: ["app.private"], session: session)
            _ = try await writer.rewrite(preparedText: "打开 LinuxDo。", scene: .general,
                                         matchedTerms: hints, activeBundleID: "app.private")
            XCTAssertTrue(StubURLProtocol.captured.isEmpty)
            let reply = try await writer.rewrite(preparedText: "打开 LinuxDo。", scene: .general,
                                                  matchedTerms: hints, activeBundleID: "app.notes")
            XCTAssertEqual(reply?.text, "打开 Linux.do。")
            XCTAssertEqual(StubURLProtocol.captured.count, 1)
            let data = try XCTUnwrap(StubURLProtocol.captured.first?.1)
            let json = try XCTUnwrap(try JSONSerialization.jsonObject(with: data) as? [String: Any])
            let messages = try XCTUnwrap(json["messages"] as? [[String: String]])
            let expected = RewritePromptBuilder.buildMessages(preparedText: "打开 LinuxDo。", scene: .general,
                                                                matchedTerms: local ? hints : ["LinuxDo"])
            XCTAssertEqual(messages, expected)
        }
    }
}
