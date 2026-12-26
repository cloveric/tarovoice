import XCTest
@testable import QingYuCore

private final class Replies: URLProtocol, @unchecked Sendable {
    private static let lock = NSLock()
    nonisolated(unsafe) private static var reply = (status: 200, type: "text/plain", body: "")
    nonisolated(unsafe) private static var log: [URLRequest] = []

    static func set(_ type: String, _ body: String) { lock.withLock { reply = (200, type, body); log = [] } }
    static var requests: [URLRequest] { lock.withLock { log } }

    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func stopLoading() {}
    override func startLoading() {
        let reply = Self.lock.withLock { Self.log.append(request); return Self.reply }
        let head = HTTPURLResponse(url: request.url!, statusCode: reply.status, httpVersion: nil,
                                   headerFields: ["Content-Type": reply.type])!
        client?.urlProtocol(self, didReceive: head, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: Data(reply.body.utf8))
        client?.urlProtocolDidFinishLoading(self)
    }
}

/// Damaged files, unexpected replies and settings from another version or platform.
final class RobustnessTests: XCTestCase {
    private var folder: URL!
    private var session: URLSession!

    override func setUpWithError() throws {
        folder = FileManager.default.temporaryDirectory.appendingPathComponent("qingyu-robust-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [Replies.self]
        session = URLSession(configuration: config)
    }

    override func tearDownWithError() throws {
        session.invalidateAndCancel()
        try FileManager.default.removeItem(at: folder)
    }

    @MainActor func testOneUnreadableRowDoesNotHideTheRestOrBlockSaving() throws {
        let store = LexiconStore(dataDirectory: folder, seedIfEmpty: false)
        store.upsertEntry(LexiconEntry(term: "甲", category: .tech))
        store.upsertEntry(LexiconEntry(term: "乙", category: .tech))
        let file = folder.appendingPathComponent("lexicon.json")
        var rows = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(contentsOf: file)) as? [[String: Any]])
        rows[0]["category"] = "addedInAFutureVersion"
        rows.append(["term": 42])
        let damaged = try JSONSerialization.data(withJSONObject: rows)
        try damaged.write(to: file)

        let reopened = LexiconStore(dataDirectory: folder, seedIfEmpty: false)
        XCTAssertEqual(Set(reopened.entries.map(\.term)), ["甲", "乙"])
        XCTAssertTrue(reopened.entries.contains { $0.category == .custom })
        XCTAssertNotNil(reopened.lastPersistenceError)
        XCTAssertEqual(try Data(contentsOf: folder.appendingPathComponent("lexicon.backup-1.json")), damaged)
        reopened.upsertEntry(LexiconEntry(term: "丙", category: .tech))
        XCTAssertEqual(LexiconStore(dataDirectory: folder, seedIfEmpty: false).entries.count, 3)
    }

    func testPasswordManagersAreAddedOnceAndTerminalsAreLeftToTheUser() throws {
        func load(_ json: String) throws -> AppSettings { try JSONDecoder().decode(AppSettings.self, from: Data(json.utf8)) }
        let old = try load(#"{"privateAppBundleIDs":["com.apple.Terminal"]}"#)
        XCTAssertTrue(old.privateAppBundleIDs.contains("com.bitwarden.desktop"))
        XCTAssertFalse(old.privateAppBundleIDs.contains("dev.warp.Warp-Stable"), "terminals may rely on online polish")
        var trimmed = old
        trimmed.privateAppBundleIDs = []
        let again = try JSONDecoder().decode(AppSettings.self, from: JSONEncoder().encode(trimmed))
        XCTAssertTrue(again.privateAppBundleIDs.isEmpty, "a choice made later is kept")
    }

    func testRepliesThatAreNotSpeechAreNotTyped() async throws {
        let audio = folder.appendingPathComponent("a.wav")
        try Data(count: 3_244).write(to: audio)
        let client = LocalQwenASRClient(baseURLString: "http://127.0.0.1:9", session: session)
        for (type, body, expected) in [
            ("application/json", #"{"text":" 你好 "}"#, "你好"),
            ("application/json", #"{"error":"busy"}"#, nil),
            ("text/html", "<html>登录</html>", nil),
            ("text/plain; charset=utf-8", "{口述的文字}", "{口述的文字}"),
        ] as [(String, String, String?)] {
            Replies.set(type, body)
            let text = try? await client.transcribe(audioFileURL: audio, contextHints: [], language: nil).text
            XCTAssertEqual(text, expected, body)
        }
    }

    @MainActor func testEarlyConnectionCarriesNothingAndOnlyGoesToAllowedServices() async throws {
        Replies.set("text/plain", "")
        await EngineEndpoint.preconnect("https://api.example.com/v1/audio?x=1", session: session)
        let sent = try XCTUnwrap(Replies.requests.first)
        XCTAssertEqual(sent.url?.absoluteString, "https://api.example.com/")
        XCTAssertEqual(sent.httpMethod, "HEAD")
        XCTAssertNil(sent.httpBody)
        XCTAssertNil(sent.value(forHTTPHeaderField: "Authorization"))
        for address in ["http://127.0.0.1:11434/v1", "http://api.example.com/v1", "", "not an address"] {
            await EngineEndpoint.preconnect(address, session: session)
        }
        XCTAssertEqual(Replies.requests.count, 1)

        let store = LexiconStore(dataDirectory: folder, seedIfEmpty: false)
        let pipeline = DictationPipeline(store: store, secretPresenceResolver: { _, _, _ in true }, session: session)
        XCTAssertNil(pipeline.onlineEndpoints(for: "com.apple.TextEdit").speech, "on-device by default")
        store.settings.asrMode = .openai
        XCTAssertNil(pipeline.onlineEndpoints(for: "com.apple.TextEdit").speech, "no consent")
        store.settings.setUploadConsent(true, for: .openai)
        XCTAssertEqual(pipeline.onlineEndpoints(for: "com.apple.TextEdit").speech?.hasPrefix("https://api.openai.com/"), true)
        XCTAssertNil(pipeline.onlineEndpoints(for: "com.apple.Terminal").speech, "private apps never go online")
    }

    func testSpeechKeyIsOnlyReusedOnAHostThatAlreadyReceivesIt() {
        let settings = AppSettings()
        var config = settings.rewriteConfig(for: "aliyunQwen")
        XCTAssertTrue(settings.canReuseSpeechKey(for: "aliyunQwen", config: config))
        config.endpoint = "https://other.example.com/v1/chat/completions"
        XCTAssertFalse(settings.canReuseSpeechKey(for: "aliyunQwen", config: config))
    }

    @MainActor func testLongRecordingsGetMoreTime() throws {
        let audio = folder.appendingPathComponent("long.wav")
        for (seconds, expected) in [(20, 25.0), (60, 40.0), (1_000, 510.0), (3_600, 600.0)] {
            FileManager.default.createFile(atPath: audio.path, contents: nil)
            let handle = try FileHandle(forWritingTo: audio)
            try handle.truncate(atOffset: UInt64(seconds * 32_000)) // sparse, takes no disk space
            try handle.close()
            XCTAssertEqual(DictationPipeline.recognitionTimeout(base: 25, audioFile: audio), expected, "\(seconds) s")
        }
        XCTAssertEqual(DictationPipeline.recognitionTimeout(base: .infinity, audioFile: nil), 25)
        XCTAssertEqual(DictationPipeline.recognitionTimeout(base: 0, audioFile: nil), 5)
    }

    func testCommandLineNeverFallsBackToTheUsersData() throws {
        let options = try CLIOptions(["format", "--scene=coding", "--data-dir", "/tmp/x", "--json", "--", "--text"])
        XCTAssertEqual(options.positionals, ["format", "--text"])
        XCTAssertEqual(options.dataDir?.path, "/tmp/x")
        XCTAssertEqual(options.scene, .coding)
        XCTAssertTrue(options.json)
        for bad in [["format", "--data-dir"], ["--data-dir="], ["--scene", "bogus"], ["--unknown"], ["--local-engine", "x"]] {
            XCTAssertThrowsError(try CLIOptions(bad), bad.joined(separator: " "))
        }
    }

    func testCleanupKeepsWhatWasSaid() throws {
        struct Case: Decodable { let input: String, scene: SceneMode, expected: String }
        struct File: Decodable { let cases: [Case] }
        let url = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().appendingPathComponent("eval/text_cleanup_cases.json")
        let cases = try JSONDecoder().decode(File.self, from: Data(contentsOf: url)).cases
        XCTAssertGreaterThan(cases.count, 20)
        for item in cases {
            let result = ChineseFormatter.format(rawText: item.input, scene: item.scene, settings: AppSettings(),
                                                 entries: LexiconStore.defaultEntries())
            XCTAssertEqual(result.primaryText, item.expected)
        }
    }

    func testTaughtNamesAreCorrectedInEveryPhrase() {
        var entry = LexiconEntry(term: "王磊", category: .peopleBrand, aliases: ["王蕾"], frequency: 1)
        func format(_ text: String) -> String {
            ChineseFormatter.format(rawText: text, scene: .general, settings: AppSettings(), entries: [entry]).primaryText
        }
        XCTAssertEqual(format("发给王蕾"), "发给王蕾", "a name nobody corrected may be another person")
        entry.historyAliases = ["王蕾"]
        XCTAssertEqual(format("发给王蕾"), "发给王磊")
        XCTAssertEqual(format("请王蕾来一下"), "请王磊来一下")
    }

    func testAShortReplyIsNotTranslated() {
        for (said, polished) in [("好的。", "OK."), ("谢谢。", "Thanks.")] {
            XCTAssertNotNil(ChineseFormatter.languageReviewNote(from: said, to: polished, instruction: ""))
        }
        XCTAssertNil(ChineseFormatter.languageReviewNote(from: "好的。", to: "好。", instruction: ""))
    }

    func testLongPrefixesStillProtectTheWholeTokenAndAdjacentSpans() {
        let prefix = String(repeating: "a123", count: 140)
        let email = "\(prefix).test+1@example.org"
        let identifier = "\(prefix)_id"
        let text = "发给\(email)，再找 \(identifier)，还有 10.0.0.1next_key。"
        let spans = ChineseFormatter.protectedRanges(text).map { (text as NSString).substring(with: $0) }
        XCTAssertEqual(spans, [email, identifier, "10.0.0.1", "next_key"])
        let masked = ChineseFormatter.applyPunctuationStyle("\(email)，10.0.0.1next_key，\(prefix)(a,b)。", style: .minimal)
        for term in [email, "10.0.0.1next_key", "\(prefix)(a,b)"] {
            XCTAssertTrue(masked.contains(term))
        }
    }

    /// Took over 20 seconds before patterns were compiled once and searched only when they can match.
    func testLongRunsOfDigitsStayFast() {
        let start = Date()
        for unit in ["1234567890", "一二三四五六七八九十"] {
            _ = ChineseFormatter.format(rawText: String(repeating: unit, count: 150), scene: .general,
                                        settings: AppSettings(), entries: LexiconStore.defaultEntries())
        }
        XCTAssertLessThan(Date().timeIntervalSince(start), 5)
    }

    func testTheOldColoursBecomeThePearl() throws {
        func read(_ json: String) throws -> AppSettings { try JSONDecoder().decode(AppSettings.self, from: Data(json.utf8)) }
        XCTAssertEqual(AppSettings().palette, .pearl)
        for (old, ball) in [("monoWarmGray", PearlColour.dawn), ("whiteOrange", .amber), ("whiteViolet", .violet), ("whiteBlue", .sea)] {
            let settings = try read(#"{"palette":"\#(old)"}"#)
            XCTAssertEqual(settings.palette, .pearl)
            XCTAssertEqual(settings.pearl, ball, "closest to \(old)")
        }
        XCTAssertEqual(try read(#"{"palette":"whiteBlue","pearl":"jade"}"#).pearl, .jade, "a ball somebody chose stays")
        let odd = try read(#"{"palette":"nacre","pearl":"crimson","recordingLook":7,"restoreClipboard":false}"#)
        XCTAssertEqual(odd.palette, .pearl)
        XCTAssertEqual(odd.pearl, .dawn)
        XCTAssertEqual(odd.recordingLook, .ball)
        XCTAssertFalse(odd.restoreClipboard)
        for colour in PearlColour.allCases {
            var settings = AppSettings()
            settings.pearl = colour
            settings.recordingLook = .bar
            XCTAssertEqual(try JSONDecoder().decode(AppSettings.self, from: JSONEncoder().encode(settings)), settings)
        }
    }
}
