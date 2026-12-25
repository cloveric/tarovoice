import CryptoKit
import XCTest
@testable import QingYuCore

@MainActor final class SyncTests: XCTestCase {
    private struct Vectors: Decodable {
        struct Value: Decodable { let term: String; let aliases: [String] }
        let accountKey, keyId, recordId, recovered, wrapped, blob, received, sealed, accountId, deviceId, privateKey, number, answer, publicKey, commitment, digits: String
        let decrypted: Value
    }
    private let key = AccountKey.new()
    private var folders: [URL] = []

    override func setUp() async throws { FakeCloud.start() }
    override func tearDown() async throws {
        FakeCloud.stop()
        for folder in folders { try? FileManager.default.removeItem(at: folder) }
    }

    /// The server and the phones use the same file.
    func testEveryDeviceEncryptsTheSameWay() throws {
        let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        let v = try JSONDecoder().decode(Vectors.self, from: Data(contentsOf: root.appendingPathComponent("eval/sync_vectors.json")))
        let key = try AccountKey(bytes: XCTUnwrap(Data(base64URL: v.accountKey)))
        XCTAssertEqual(key.id, v.keyId)
        XCTAssertEqual(key.recordID(.lexicon, ["清语"]), v.recordId)
        let value = try JSONDecoder().decode(Vectors.Value.self, from: key.decrypt(XCTUnwrap(Data(base64URL: v.blob)), .lexicon, id: v.recordId))
        XCTAssertEqual([value.term] + value.aliases, [v.decrypted.term] + v.decrypted.aliases)
        XCTAssertThrowsError(try key.decrypt(XCTUnwrap(Data(base64URL: v.blob)), .clipboard, id: v.recordId))
        XCTAssertEqual(try AccountKey(wrapped: XCTUnwrap(Data(base64URL: v.wrapped)), recoveryCode: "abcd efgh jkmn pqrs tvwx yzoi 2345").id, v.recovered)
        func data(_ text: String) throws -> Data { try XCTUnwrap(Data(base64URL: text)) }
        var request = KeyRequest(accountID: v.accountId, deviceID: v.deviceId, own: try .init(rawRepresentation: data(v.privateKey)), number: try data(v.number))
        XCTAssertEqual(request.commitment.base64URL, v.commitment)
        let (shown, digits) = try request.reveal(answer: data(v.answer))
        XCTAssertEqual([shown.publicKey.base64URL, shown.number.base64URL, digits], [v.publicKey, v.number, v.digits])
        XCTAssertEqual(try request.receive(data(v.sealed)).id, v.received)
        XCTAssertThrowsError(try request.reveal(answer: data(v.answer)), "only once")
    }

    func testThePhoneHandsTheKeyOverAndNobodyComesBetween() throws {
        var mac = KeyRequest(accountID: "a", deviceID: "d")
        let phone = KeyRequest.Grant(accountID: "a", deviceID: "d", commitment: mac.commitment)
        let (shown, digits) = try mac.reveal(answer: phone.answer)
        XCTAssertEqual(digits.count, 6)
        XCTAssertEqual(try phone.digits(shown), digits)
        XCTAssertEqual(try mac.receive(phone.seal(key, for: shown)), key)
        // Another public key than the one it bound itself to.
        var other = KeyRequest(accountID: "a", deviceID: "d")
        let theirs = try other.reveal(answer: phone.answer).shown
        XCTAssertThrowsError(try phone.seal(key, for: theirs)) { XCTAssertEqual($0 as? SyncError, .notTheDevice) }
        // Somebody in between answers the Mac himself: the digits differ.
        var fooled = KeyRequest(accountID: "a", deviceID: "d")
        XCTAssertNotEqual(try fooled.reveal(answer: Data(repeating: 1, count: 32)).digits, digits)
        XCTAssertEqual(SyncDevice(name: String(repeating: "长👩‍👩‍👧", count: 20), platform: .macos).name.utf16.count, 55)
        XCTAssertEqual(SyncDevice(name: " \n", platform: .macos).name, "macos")
    }

    /// Both roles, over the wire.
    func testThePhoneMakesTheKeyAndLetsAComputerIn() async throws {
        let client = CloudClient(base: FakeCloud.base), code = AccountKey.newRecoveryCode()
        do { try await client.requestKey(Data(count: 32), token: "Mac"); XCTFail("There is no key yet") } catch { XCTAssertEqual((error as? CloudFailure)?.code, "no_key") }
        try await client.setKey(key, recoveryCode: code, token: "iPhone")
        let back = try await client.key(recoveryCode: code, token: "Mac")
        XCTAssertEqual(back, key)
        do { try await client.setKey(.new(), recoveryCode: code, token: "iPhone"); XCTFail("There is another key") } catch { XCTAssertEqual((error as? CloudFailure)?.code, "key_exists") }

        var asking = KeyRequest(accountID: "account", deviceID: "Mac")
        try await client.requestKey(asking.commitment, token: "Mac")
        let new = try await client.waiting(token: "iPhone")[0]
        XCTAssertEqual([new.name, new.platform, new.answered.rawValue], ["Mac", "macos", "no"])
        XCTAssertNil(new.shown)
        let grant = KeyRequest.Grant(accountID: "account", deviceID: new.id, commitment: Data(base64URL: new.commitment)!)
        try await client.answer(grant, new.id, token: "iPhone")
        let answer = try await client.keyAnswer(token: "Mac")!
        let (shown, digits) = try asking.reveal(answer: Data(base64URL: answer.answer!)!)
        try await client.reveal(shown, token: "Mac")
        let waiting = try await client.waiting(token: "iPhone")[0]
        XCTAssertEqual(waiting.answered, .here)
        XCTAssertEqual(try grant.digits(waiting.shown!), digits)
        try await client.approve(grant.seal(key, for: waiting.shown!), new.id, token: "iPhone")
        let sealed = try await client.keyAnswer(token: "Mac")!
        XCTAssertEqual(try asking.receive(Data(base64URL: sealed.sealed!)!), key)
        let nobody = try await client.waiting(token: "iPhone")
        XCTAssertEqual(nobody, [])
        // Nobody has the key or the code any more.
        let new2 = AccountKey.new(), code2 = AccountKey.newRecoveryCode()
        try await client.startOver(with: new2, recoveryCode: code2, token: "iPhone")
        do { _ = try await client.key(recoveryCode: code, token: "Mac"); XCTFail("The old code is good for nothing") } catch {}
        let second = try await client.key(recoveryCode: code2, token: "Mac")
        XCTAssertEqual(second, new2)
    }

    @MainActor func testTheGiverComparesDigitsWithTheNewDevice() async throws {
        let client = CloudClient(base: FakeCloud.base)
        try await client.setKey(key, recoveryCode: AccountKey.newRecoveryCode(), token: "iPhone")
        let giver = KeyGiver(CloudSession(client: client, token: "iPhone", key: key, device: "iPhone"), accountID: "account")
        var steps: [CloudClient.Asking] = []
        let asking = Task { try await client.askForKey(accountID: "account", deviceID: "Mac", token: "Mac") { steps.append($0) } }
        var visitors: [KeyGiver.Visitor] = []
        while visitors.isEmpty {
            try await Task.sleep(for: .milliseconds(100))
            visitors = try await giver.look().visitors
        }
        XCTAssertEqual(visitors.map(\.name), ["Mac"])
        XCTAssertEqual(steps, [.waiting, .digits(visitors[0].digits, on: "iPhone")])
        // Another phone that did not answer has nobody to compare.
        let other = KeyGiver(CloudSession(client: client, token: "iPad", key: key, device: "iPad"), accountID: "account")
        let nobody = try await other.look()
        XCTAssertEqual(nobody.visitors, [])
        XCTAssertTrue(nobody.isDone)
        let stillThere = try await giver.look()
        XCTAssertFalse(stillThere.isDone)
        try await giver.allow(visitors[0])
        let received = try await asking.value
        XCTAssertEqual(received, key)
        let after = try await giver.look()
        XCTAssertTrue(after.visitors.isEmpty && after.isDone)
    }

    func testAPurchaseIsBroughtAsItWasSigned() async throws {
        let client = CloudClient(base: FakeCloud.base)
        let now = try await client.bring(["signed.by.apple"], from: "app_store", token: "iPhone")
        XCTAssertTrue(now.active)
        XCTAssertEqual(FakeCloud.brought, ["app_store signed.by.apple"])
        try await client.deleteAccount(token: "iPhone")
        XCTAssertEqual(FakeCloud.requests.last, "DELETE /v1/me")
    }

    func testTheBrowserBringsTheCodeBack() throws {
        let web = WebSignIn(provider: .google, redirect: "tarovoice://signed-in")
        let items = Dictionary(uniqueKeysWithValues: URLComponents(url: web.page(at: FakeCloud.base), resolvingAgainstBaseURL: true)!.queryItems!.map { ($0.name, $0.value!) })
        XCTAssertEqual([items["provider"], items["redirect"], items["challenge"]], ["google", "tarovoice://signed-in", Data(SHA256.hash(data: Data(web.verifier.utf8))).base64URL])
        XCTAssertFalse(web.page(at: FakeCloud.base).absoluteString.contains(web.verifier))
        let state = items["state"]!
        XCTAssertEqual(try web.code(from: URL(string: "tarovoice://signed-in?code=abc&state=\(state)")!), "abc")
        for (address, failure) in [("tarovoice://signed-in?code=abc&state=other", WebSignIn.Failure.failed), ("https://example.com/?code=abc&state=\(state)", .failed),
                                   ("tarovoice://signed-in?error=cancelled&state=\(state)", .cancelled), ("tarovoice://signed-in?error=expired&state=\(state)", .failed)] {
            XCTAssertThrowsError(try web.code(from: URL(string: address)!)) { XCTAssertEqual($0 as? WebSignIn.Failure, failure) }
        }
    }

    func testTheShelfFetchesOnlyWhatIsNew() async throws {
        func session(_ name: String) -> CloudSession { CloudSession(client: CloudClient(base: FakeCloud.base), token: name, key: key, device: name) }
        let mac = session("Mac"), phone = session("iPhone")
        var shelf = ClipShelf()
        FakeCloud.pageSize = 2
        for text in ["one", "two", "three"] { _ = try await mac.share(text) }
        try await shelf.refresh(from: phone)
        XCTAssertEqual(shelf.clips.map(\.text), ["three", "two", "one"])
        // The same text again moves to the front, and what was removed is gone.
        let one = try await mac.share("one")
        try await mac.remove(shelf.clips[1])
        try await shelf.refresh(from: phone)
        XCTAssertEqual(shelf.clips.map(\.text), ["one", "three"])
        XCTAssertEqual(shelf.clips[0].id, one.id)
        try await shelf.refresh(from: phone)
        XCTAssertEqual(shelf.clips.count, 2)
        shelf.put(try await phone.share("four"))
        XCTAssertEqual(shelf.clips.map(\.text), ["four", "one", "three"])
        XCTAssertTrue(FakeCloud.requests.contains("GET /v1/sync"))
    }

    // MARK: Several devices

    @MainActor private final class Device {
        let store: LexiconStore, name: String, key: AccountKey
        private(set) var engine: SyncEngine
        var clips: [SharedClip] = []

        init(_ name: String, _ key: AccountKey, folder: URL, seeds: Bool = false) {
            (self.name, self.key) = (name, key)
            store = LexiconStore(dataDirectory: folder, seedIfEmpty: seeds)
            engine = Self.engine(name, key, store)
        }
        private static func engine(_ name: String, _ key: AccountKey, _ store: LexiconStore) -> SyncEngine {
            SyncEngine(CloudSession(client: CloudClient(base: FakeCloud.base), token: name, key: key, device: name), accountID: "account", store: store)
        }
        func restart() { engine = Self.engine(name, key, store) }
        @discardableResult func sync(lexicon: Bool = true, sends: Bool = true) async throws -> SyncEngine.Outcome {
            let outcome = try await engine.run(lexicon: lexicon, sends: sends)
            clips += outcome.clips
            return outcome
        }
        func add(_ term: String, _ aliases: [String] = []) { store.replaceEntries(store.entries + [LexiconEntry(term: term, aliases: aliases)]) }
        func change(_ term: String, _ edit: (inout LexiconEntry) -> Void) {
            store.replaceEntries(store.entries.map { var entry = $0; if entry.term == term { edit(&entry) }; return entry })
        }
        func delete(_ term: String) { store.replaceEntries(store.entries.filter { $0.term != term }) }
        var terms: [String] { store.entries.map(\.term).sorted() }
        subscript(_ term: String) -> LexiconEntry? { store.entries.first { $0.term == term } }
    }

    private func device(_ name: String, seeds: Bool = false) -> Device {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("sync-\(UUID().uuidString)")
        folders.append(folder)
        return Device(name, key, folder: folder, seeds: seeds)
    }

    func testWordsAndPhrasesReachTheOtherDevice() async throws {
        let mac = device("Mac"), phone = device("iPhone")
        mac.add("清语", ["轻语"])
        mac.store.replaceAssociations([AssociationRule(trigger: "收到", suggestion: "我马上看。", weight: 12, source: .custom)])
        try await mac.sync()
        let first = try await phone.sync()
        XCTAssertTrue(first.changedLexicon)
        XCTAssertEqual(phone["清语"]?.aliases, ["轻语"])
        XCTAssertEqual(phone.store.associations.map(\.suggestion), ["我马上看。"])
        XCTAssertEqual(phone.store.associations.first?.source, .custom)
        // It is on the disk, and nothing on the server says what it is.
        XCTAssertEqual(LexiconStore(dataDirectory: phone.store.dataDirectory).entries.map(\.term), ["清语"])
        XCTAssertFalse(FakeCloud.records.values.contains { ($0.id + ($0.blob ?? "")).contains("清语") })

        // Using a word is not a change.
        let known = FakeCloud.seq
        phone.store.recordUsage(in: "清语真好用")
        XCTAssertGreaterThan(phone["清语"]!.frequency, 1)
        let again = try await phone.sync()
        XCTAssertFalse(again.changedLexicon)
        XCTAssertEqual(FakeCloud.seq, known)
        let frequency = phone["清语"]!.frequency, id = phone["清语"]!.id
        mac.change("清语") { $0.pinned = true }
        try await mac.sync()
        try await phone.sync()
        XCTAssertEqual(phone["清语"].map { [$0.pinned ? 1 : 0, $0.frequency] }, [1, frequency])
        XCTAssertEqual(phone["清语"]?.id, id)
    }

    func testDeletingGoesEverywhereButNeverOverAChange() async throws {
        let mac = device("Mac"), phone = device("iPhone")
        for term in ["甲", "乙", "丙"] { mac.add(term) }
        try await mac.sync(); try await phone.sync()
        mac.delete("甲")
        try await mac.sync(); try await phone.sync()
        XCTAssertEqual(phone.terms, ["丙", "乙"].sorted())
        // Deleted here, changed there at the same time.
        mac.delete("乙")
        phone.change("乙") { $0.aliases = ["一"] }
        try await phone.sync(); try await mac.sync(); try await phone.sync()
        XCTAssertEqual(mac["乙"]?.aliases, ["一"])
        XCTAssertEqual(phone["乙"]?.aliases, ["一"])
        phone.delete("丙")
        mac.change("丙") { $0.note = "留着" }
        try await phone.sync(); try await mac.sync(); try await phone.sync()
        XCTAssertEqual(phone["丙"]?.note, "留着")
        // A deleted word can come back.
        phone.add("甲")
        try await phone.sync(); try await mac.sync()
        XCTAssertEqual(mac.terms, phone.terms)
        XCTAssertNotNil(mac["甲"])
    }

    func testTwoDevicesTeachTheSameWord() async throws {
        let mac = device("Mac"), phone = device("iPhone"), pc = device("PC")
        mac.add("TaroBird"); try await mac.sync(); try await phone.sync()
        mac.change("TaroBird") { $0.aliases = ["太罗鸟"]; $0.historyAliases = ["太罗鸟"] }
        phone.change("TaroBird") { $0.aliases = ["塔罗"]; $0.note = "我的软件" }
        try await mac.sync(); try await phone.sync(); try await mac.sync()
        XCTAssertEqual(Set(mac["TaroBird"]!.aliases), ["太罗鸟", "塔罗"])
        XCTAssertEqual(Set(phone["TaroBird"]!.aliases), ["太罗鸟", "塔罗"])
        XCTAssertEqual(mac["TaroBird"]?.note, "我的软件")
        // Taken back on one, still there on the other, which changed something else.
        phone.change("TaroBird") { $0.aliases.removeAll { $0 == "太罗鸟" }; $0.historyAliases = nil; $0.rejectedAliases = ["太罗鸟"] }
        mac.change("TaroBird") { $0.pinned = true }
        try await phone.sync(); try await mac.sync(); try await phone.sync()
        XCTAssertEqual(mac["TaroBird"]?.aliases, ["塔罗"])
        XCTAssertEqual(phone["TaroBird"]?.pinned, true)
        // A computer that already has words of its own joins.
        pc.add("tarobird", ["芋鸟"]); pc.add("只在这里")
        try await pc.sync(); try await mac.sync()
        XCTAssertEqual(pc["TaroBird"].map { Set($0.aliases) }, ["塔罗", "芋鸟"])
        XCTAssertEqual(mac.terms, ["TaroBird", "只在这里"])
        let settled = FakeCloud.seq
        for one in [mac, phone, pc, mac] { try await one.sync() }
        XCTAssertEqual(FakeCloud.seq, settled)
        XCTAssertEqual(phone.terms, mac.terms)
    }

    func testWordsThatCameWithTheAppDoNotReturn() async throws {
        let mac = device("Mac", seeds: true), pc = device("PC", seeds: true)
        let count = mac.store.entries.count
        try await mac.sync()
        mac.delete("GitHub")
        try await mac.sync(); try await pc.sync()
        XCTAssertNil(pc["GitHub"])
        XCTAssertEqual(pc.store.entries.count, count - 1)
        XCTAssertEqual(Set(pc.store.associations.map(\.suggestion)), Set(mac.store.associations.map(\.suggestion)))
        XCTAssertEqual(FakeCloud.records.values.count { $0.blob != nil }, count - 1 + mac.store.associations.count)
    }

    func testAnEmptyLexiconDoesNotEmptyTheOthers() async throws {
        let mac = device("Mac"), phone = device("iPhone")
        for i in 0..<30 { mac.add("词\(i)") }
        try await mac.sync(); try await phone.sync()
        mac.store.replaceEntries([])
        do { try await mac.sync(); XCTFail("asks first") } catch { XCTAssertEqual(error as? SyncEngine.Halt, .manyDeleted(30)) }
        try await phone.sync()
        XCTAssertEqual(phone.terms.count, 30)
        // Bring them back …
        mac.engine.startOver()
        try await mac.sync()
        XCTAssertEqual(mac.terms.count, 30)
        // … or mean it.
        mac.store.replaceEntries([])
        mac.engine.deletionsAreMeant = true
        try await mac.sync(); try await phone.sync()
        XCTAssertEqual(phone.terms, [])
    }

    func testAFileThatCannotBeReadChangesNothingElsewhere() async throws {
        let mac = device("Mac"), phone = device("iPhone")
        mac.add("甲"); mac.add("乙")
        try await mac.sync()
        let file = mac.store.dataDirectory.appendingPathComponent("lexicon.json"), good = try Data(contentsOf: file)
        try Data("[{".utf8).write(to: file)
        mac.store.loadAll(seedIfEmpty: false); mac.restart()
        do { try await mac.sync(); XCTFail("stops") } catch { XCTAssertEqual(error as? SyncEngine.Halt, .unreadable) }
        // One word is damaged: it comes back from the cloud.
        try Data(String(decoding: good, as: UTF8.self).replacingOccurrences(of: "\"term\" : \"甲\"", with: "\"term\" : 5").utf8).write(to: file)
        mac.store.loadAll(seedIfEmpty: false); mac.restart()
        XCTAssertEqual(mac.terms, ["乙"])
        try await mac.sync(); try await phone.sync()
        XCTAssertEqual(mac.terms, ["乙", "甲"].sorted())
        XCTAssertEqual(phone.terms, mac.terms)
    }

    func testADeviceThatWasAwayForLong() async throws {
        let mac = device("Mac"), phone = device("iPhone")
        for i in 0..<5 { mac.add("词\(i)") }
        try await mac.sync(); try await phone.sync()
        mac.delete("词0"); mac.delete("词1"); mac.add("新词")
        try await mac.sync()
        // The server forgot the deletions meanwhile.
        FakeCloud.records = FakeCloud.records.filter { $0.value.blob != nil }
        FakeCloud.purged = FakeCloud.seq
        phone.add("手机的词")
        phone.change("词1") { $0.note = "改过" }
        try await phone.sync(); try await mac.sync()
        XCTAssertEqual(phone.terms, ["手机的词", "新词", "词1", "词2", "词3", "词4"].sorted())
        XCTAssertEqual(mac.terms, phone.terms)
    }

    func testAServerThatWentBackTakesNothingAway() async throws {
        let mac = device("Mac")
        mac.add("甲"); try await mac.sync()
        let (records, seq) = (FakeCloud.records, FakeCloud.seq)
        mac.add("乙"); mac.add("丙"); try await mac.sync()
        (FakeCloud.records, FakeCloud.seq) = (records, seq)
        try await mac.sync()
        XCTAssertEqual(mac.terms, ["甲", "乙", "丙"].sorted())
        XCTAssertEqual(FakeCloud.records.count, 3)
    }

    func testAfterTheMembershipEnded() async throws {
        let mac = device("Mac"), phone = device("iPhone")
        mac.add("甲"); try await mac.sync()
        FakeCloud.active = false
        mac.add("乙")
        do { try await mac.sync(); XCTFail("refused") } catch { XCTAssertEqual(error as? CloudFailure, CloudFailure(status: 402, code: "membership_required")) }
        try await phone.sync(sends: false)
        XCTAssertEqual(phone.terms, ["甲"])
        XCTAssertEqual(mac.terms, ["乙", "甲"].sorted())
        FakeCloud.active = true
        try await mac.sync(); try await phone.sync()
        XCTAssertEqual(phone.terms, mac.terms)
    }

    func testManyWordsAndOneThatIsTooLong() async throws {
        FakeCloud.pageSize = 50
        let mac = device("Mac"), phone = device("iPhone")
        mac.store.replaceEntries((0..<700).map { LexiconEntry(term: "词\($0)", aliases: ["别名\($0)"]) } + [LexiconEntry(term: "长", note: String(repeating: "很长", count: 3000))])
        try await mac.sync()
        XCTAssertEqual(FakeCloud.requests.filter { $0.hasPrefix("POST") }.count, 4)
        try await phone.sync()
        XCTAssertEqual(phone.terms.count, 700)
        XCTAssertNil(phone["长"])
        // The sender does not fetch its own words again.
        FakeCloud.requests = []
        try await mac.sync()
        XCTAssertEqual(FakeCloud.requests, ["GET /v1/sync"])
    }

    func testTheLexiconCanBeTurnedOnLater() async throws {
        let mac = device("Mac"), phone = device("iPhone")
        mac.add("甲"); try await mac.sync()
        try await phone.sync(lexicon: false)
        XCTAssertEqual(phone.terms, [])
        phone.engine.readAgain()
        try await phone.sync()
        XCTAssertEqual(phone.terms, ["甲"])
        // And off for a while.
        try await phone.sync(lexicon: false)
        mac.delete("甲"); mac.add("乙"); try await mac.sync()
        try await phone.sync(lexicon: false)
        phone.restart()
        phone.engine.readAgain()
        try await phone.sync()
        XCTAssertEqual(phone.terms, ["乙"])
    }

    func testCopiedText() async throws {
        let mac = device("Mac"), phone = device("iPhone")
        let first = try await mac.engine.session.share("地址：长安街 1 号")
        let second = try await mac.engine.session.share("👋🏽\nline")
        try await phone.sync()
        XCTAssertEqual(phone.clips.map(\.text), [first.text, second.text])
        XCTAssertEqual(phone.clips.first?.from, "Mac")
        // Copied again: one entry, at the front.
        let again = try await phone.engine.session.share(first.text)
        XCTAssertEqual(again.id, first.id)
        var all = try await mac.engine.session.clips()
        XCTAssertEqual(all.map(\.text), [first.text, second.text])
        XCTAssertEqual(all.first?.from, "iPhone")
        try await mac.engine.session.remove(first)
        all = try await phone.engine.session.clips()
        XCTAssertEqual(all.map(\.text), [second.text])
        let gone = try await phone.sync()
        XCTAssertEqual(gone.removedClips, [first.id])
        XCTAssertFalse(FileManager.default.fileExists(atPath: mac.store.dataDirectory.appendingPathComponent("sync.json").path))
    }

    /// Something a newer version wrote is neither read nor overwritten.
    func testUnknownThingsAreLeftAlone() async throws {
        let mac = device("Mac")
        let id = key.recordID(.lexicon, ["later", "x"])
        FakeCloud.seq = 1
        FakeCloud.records["lexicon \(id)"] = .init(collection: "lexicon", id: id, seq: 1, blob: try key.encrypt(Data(#"{"kind":"later","enabled":true,"category":""}"#.utf8), .lexicon, id: id).base64URL)
        mac.add("甲")
        try await mac.sync(); try await mac.sync()
        XCTAssertEqual(mac.terms, ["甲"])
        XCTAssertEqual(FakeCloud.records["lexicon \(id)"]?.seq, 1)
    }
}
