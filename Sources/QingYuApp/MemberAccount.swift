import AppKit
import Combine
import QingYuCore
import Security

/// What this computer needs to stay signed in.
struct MemberLogin: Codable, Equatable {
    var token: String
    var accountID: String
    var deviceID: String
    var key: Data
}

protocol MemberVault: Sendable {
    func read() -> MemberLogin?
    func save(_ login: MemberLogin) throws
    func delete()
}

final class MemoryMemberVault: MemberVault, @unchecked Sendable {
    private let lock = NSLock()
    private var login: MemberLogin?
    func read() -> MemberLogin? { lock.withLock { login } }
    func save(_ login: MemberLogin) { lock.withLock { self.login = login } }
    func delete() { lock.withLock { login = nil } }
}

struct KeychainMemberVault: MemberVault {
    var service = "com.tarobird.qingyu"
    private var item: [String: Any] {
        [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: service, kSecAttrAccount as String: "member"]
    }

    func read() -> MemberLogin? {
        var found: CFTypeRef?
        let query = item.merging([kSecReturnData as String: true, kSecMatchLimit as String: kSecMatchLimitOne]) { $1 }
        guard SecItemCopyMatching(query as CFDictionary, &found) == errSecSuccess, let data = found as? Data else { return nil }
        return try? JSONDecoder().decode(MemberLogin.self, from: data)
    }

    func save(_ login: MemberLogin) throws {
        let value = [kSecValueData as String: try JSONEncoder().encode(login)]
        var status = SecItemUpdate(item as CFDictionary, value as CFDictionary)
        if status == errSecItemNotFound {
            let new = item.merging(value) { $1 }.merging([kSecAttrAccessible as String: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly]) { $1 }
            status = SecItemAdd(new as CFDictionary, nil)
        }
        guard status == errSecSuccess else { throw SecretStoreError.keychainFailure(status) }
    }

    func delete() { SecItemDelete(item as CFDictionary) }
}

/// The owner's 清语 account on this computer. A membership is bought in the phone version; here it is only used.
/// Dictation, the lexicon and everything else work without it.
@MainActor final class MemberAccount: ObservableObject {
    enum Phase: Equatable { case signedOut, pairing(code: String, link: String), signedIn }
    enum Problem: Equatable { case offline, outdated, signedOutElsewhere, noKeychain, unreadable, notSaved, other(String) }

    /// Where 清语 Cloud answers.
    static var server: URL? {
        let other = ProcessInfo.processInfo.environment["QINGYU_CLOUD_URL"]
        return URL(string: other ?? "https://tarovoice.896686.xyz")
    }

    @Published private(set) var phase = Phase.signedOut
    @Published private(set) var member: CloudMember?
    @Published private(set) var problem: Problem?
    @Published private(set) var syncing = false
    @Published private(set) var lastSync: Date?
    @Published private(set) var clips: [SharedClip] = []
    /// So many words are gone here that the owner has to say whether they shall go everywhere.
    @Published private(set) var deletedWords: Int?

    /// The lexicon changed through another device.
    var onLexiconChange: () -> Void = {}
    var isPrivateApp: (String) -> Bool = { _ in false }

    private let store: LexiconStore
    private let client: CloudClient?
    private let vault: MemberVault
    private let clipboard: ClipboardWatch?
    private let marker: URL
    private var login: MemberLogin?
    private var engine: SyncEngine?
    private var pairing: Task<Void, Never>?
    private var listening: Task<Void, Never>?
    private var waiting: Task<Void, Never>?
    /// The pause before the server is asked again. A membership that just began ends it.
    private var nap: Task<Void, Never>?
    private var again = false
    private var settings: AppSettings { store.settings }

    init(store: LexiconStore, server: URL?, vault: MemberVault, pasteboard: NSPasteboard?) {
        (self.store, self.vault) = (store, vault)
        client = server.map(CloudClient.init)
        clipboard = pasteboard.map(ClipboardWatch.init)
        marker = store.dataDirectory.appendingPathComponent("member")
        clipboard?.skips = { [weak self] in self?.isPrivateApp($0) ?? true }
        clipboard?.onCopy = { [weak self] in self?.share($0) }
    }

    var isActive: Bool { member?.membership.active == true }
    var thisDevice: CloudMember.Device? { member?.devices.first(where: \.isThis) }

    /// Asks the keychain only on a computer that is signed in.
    func start() {
        guard phase == .signedOut, FileManager.default.fileExists(atPath: marker.path) else { return }
        guard let login = vault.read() else { return problem = .noKeychain }
        begin(login)
    }

    func stop() {
        for task in [pairing, listening, waiting, nap] { task?.cancel() }
        clipboard?.stop()
    }

    // MARK: Signing in

    func signIn() {
        guard let client, login == nil else { return }
        pairing?.cancel()
        problem = nil
        let offer = PairingOffer(device: SyncDevice(name: Host.current().localizedName ?? "Mac", platform: .macos))
        pairing = Task { [weak self] in
            do {
                let open = try await client.startPairing(offer)
                self?.phase = .pairing(code: offer.code, link: offer.link)
                while open.expiresAt > Date() {
                    try await Task.sleep(for: .seconds(2))
                    let claim: CloudClient.Claim?
                    do { claim = try await client.claim(open) } catch let failure as CloudFailure where failure == .offline { continue }
                    guard let claim else { continue }
                    guard let sealed = Data(base64URL: claim.sealed) else { throw SyncError.unknownFormat }
                    let key = try offer.receive(sealed, accountID: claim.accountId)
                    try self?.finish(MemberLogin(token: claim.deviceToken, accountID: claim.accountId, deviceID: claim.deviceId, key: key.bytes))
                    return
                }
                self?.signIn()
            } catch is CancellationError {
            } catch {
                guard !Task.isCancelled else { return }
                self?.phase = .signedOut
                self?.show(error)
            }
        }
    }

    func cancelSignIn() {
        pairing?.cancel()
        phase = .signedOut
    }

    private func finish(_ login: MemberLogin) throws {
        try vault.save(login)
        try Data().write(to: marker)
        begin(login)
    }

    private func begin(_ login: MemberLogin) {
        guard let client, let key = try? AccountKey(bytes: login.key) else { return }
        self.login = login
        engine = SyncEngine(client: client, token: login.token, key: key, accountID: login.accountID,
                            device: Host.current().localizedName ?? "Mac", store: store)
        phase = .signedIn
        listening = Task { [weak self] in
            var pause = 2.0
            while !Task.isCancelled {
                // The stream only says that something is new. Asking first also covers what happened while it was gone.
                await self?.refresh()
                guard self?.login != nil else { return }
                let began = Date()
                let timer = Task { [weak self] in
                    while !Task.isCancelled {
                        try await Task.sleep(for: .seconds(300))
                        await self?.refresh()
                    }
                }
                do { for try await _ in client.changes(token: login.token) { self?.syncSoon(after: 0) } } catch {}
                timer.cancel()
                pause = began.timeIntervalSinceNow < -30 ? 2 : min(pause * 2, 60)
                let nap = Task { _ = try? await Task.sleep(for: .seconds(pause)) }
                self?.nap = nap
                await nap.value
            }
        }
    }

    /// The words stay on this computer.
    func signOut() {
        if let client, let login { Task { try? await client.removeDevice(login.deviceID, token: login.token) } }
        leave()
        problem = nil
    }

    private func leave() {
        for task in [pairing, listening, waiting, nap] { task?.cancel() }
        vault.delete()
        try? FileManager.default.removeItem(at: marker)
        SyncEngine.forget(in: store)
        (login, engine, member, lastSync, deletedWords, syncing, again) = (nil, nil, nil, nil, nil, false, false)
        clips = []
        clipboard?.stop()
        phase = .signedOut
    }

    func removeDevice(_ device: CloudMember.Device) {
        guard let client, let login else { return }
        guard !device.isThis else { return signOut() }
        Task {
            do { try await client.removeDevice(device.id, token: login.token) } catch { show(error) }
            await refresh()
        }
    }

    // MARK: Staying the same

    func refresh() async {
        let login = login
        do {
            guard try await reload() else { return }
            await sync()
        } catch { if self.login == login { show(error) } }
    }

    private func reload() async throws -> Bool {
        guard let client, let login else { return false }
        let now = try await client.member(token: login.token)
        guard self.login == login else { return false }
        let began = !isActive && now.membership.active
        if member != now { member = now }
        watchClipboard()
        if began { nap?.cancel() }
        return true
    }

    func syncSoon(after seconds: Double = 2) {
        guard engine != nil else { return }
        waiting?.cancel()
        waiting = Task { [weak self] in
            try? await Task.sleep(for: .seconds(seconds))
            guard !Task.isCancelled else { return }
            // Not part of this task: the next change must not stop a sync halfway.
            Task { await self?.sync() }
        }
    }

    /// A switch on the page changed.
    func settingsChanged() {
        watchClipboard()
        if settings.syncLexicon { engine?.readAgain() }
        if settings.syncClipboard, clips.isEmpty { lastSync = nil }
        syncSoon(after: 0)
    }

    private func sync() async {
        guard let engine else { return }
        guard !syncing else { again = true; return }
        syncing = true
        repeat {
            again = false
            do {
                let first = lastSync == nil
                let outcome = try await engine.run(lexicon: settings.syncLexicon, sends: isActive)
                guard self.engine === engine else { return }
                if outcome.changedLexicon { onLexiconChange() }
                if first, settings.syncClipboard { clips = try await engine.clips() }
                else { take(outcome) }
                lastSync = Date()
                problem = nil
                deletedWords = nil
            } catch SyncEngine.Halt.manyDeleted(let count) {
                guard self.engine === engine else { return }
                deletedWords = count
            } catch {
                guard self.engine === engine else { return }
                show(error)
            }
        } while again
        syncing = false
    }

    func answerDeletedWords(deleteEverywhere: Bool) {
        if deleteEverywhere { engine?.deletionsAreMeant = true } else { engine?.startOver() }
        deletedWords = nil
        syncSoon(after: 0)
    }

    private func show(_ error: Error) {
        switch error {
        case is CancellationError: break
        case let failure as CloudFailure where failure == .offline: problem = .offline
        case let failure as CloudFailure where failure.status == 401:
            leave()
            problem = .signedOutElsewhere
        // No membership, or not any more. Asking again now would only give the same answer.
        case let failure as CloudFailure where failure.status == 402: Task { _ = try? await reload() }
        case let failure as CloudFailure: problem = failure.status >= 500 ? .offline : .other(failure.code)
        case SyncEngine.Halt.unreadable: problem = .unreadable
        case SyncEngine.Halt.notSaved: problem = .notSaved
        case is SecretStoreError: problem = .noKeychain
        case is SyncError: problem = .outdated
        default: problem = .other(error.localizedDescription)
        }
    }

    // MARK: Clipboard

    /// The system asks before every single look at the clipboard until the owner allows it for good.
    var clipboardIsBlocked: Bool { settings.syncClipboard && clipboard?.isBlocked == true }

    private func watchClipboard() {
        guard let clipboard else { return }
        if isActive, settings.syncClipboard { clipboard.start() } else { clipboard.stop() }
        if !settings.syncClipboard { clips = [] }
    }

    private func share(_ text: String) {
        guard let engine, isActive, settings.syncClipboard, text.utf8.count <= SharedClip.longest else { return }
        Task {
            do { show(try await engine.share(text)) } catch { show(error) }
        }
    }

    private func show(_ clip: SharedClip) {
        clips = Array(([clip] + clips.filter { $0.id != clip.id }).prefix(50))
    }

    private func take(_ outcome: SyncEngine.Outcome) {
        guard settings.syncClipboard else { return }
        clips.removeAll { outcome.removedClips.contains($0.id) }
        for clip in outcome.clips { show(clip) }
        // Something from last night does not push away what is in the clipboard now.
        guard settings.takeRemoteClipboard, isActive, let clip = outcome.clips.last, clip.at.timeIntervalSinceNow > -120 else { return }
        clipboard?.put(clip)
    }

    func copy(_ clip: SharedClip) { clipboard?.put(clip, always: true) }

    func remove(_ clip: SharedClip) {
        guard let engine else { return }
        clips.removeAll { $0.id == clip.id }
        Task { do { try await engine.remove(clip) } catch { show(error) } }
    }

    /// For pictures and tests of the page.
    func pose(_ phase: Phase, member: CloudMember? = nil, clips: [SharedClip] = [], lastSync: Date? = nil, problem: Problem? = nil, deletedWords: Int? = nil) {
        (self.phase, self.member, self.clips, self.lastSync, self.problem, self.deletedWords) = (phase, member, clips, lastSync, problem, deletedWords)
    }
}

/// Notices what the owner copies, and leaves alone what is not meant for others to see.
@MainActor final class ClipboardWatch {
    private static let secret: Set<String> = [
        "org.nspasteboard.ConcealedType", "org.nspasteboard.TransientType", "org.nspasteboard.AutoGeneratedType",
        "com.agilebits.onepassword", "de.petermaurer.TransientPasteboardType", "com.typeit4me.clipping", "Pasteboard generator type"
    ]
    /// Apple brings the clipboard of an iPhone over by itself, and only fetches it when somebody reads it.
    private static let fromApple = "com.apple.is-remote-clipboard"
    private static let ours = NSPasteboard.PasteboardType("com.tarobird.qingyu.synced")

    var onCopy: (String) -> Void = { _ in }
    /// Whether nothing is taken from this app.
    var skips: (String) -> Bool = { _ in false }
    private let pasteboard: NSPasteboard
    private var seen = 0
    private var text: String?
    private var copiedAt = Date.distantPast
    private var timer: Timer?

    init(_ pasteboard: NSPasteboard) { self.pasteboard = pasteboard }

    var isBlocked: Bool {
        guard #available(macOS 15.4, *) else { return false }
        return pasteboard.accessBehavior == .ask || pasteboard.accessBehavior == .alwaysDeny
    }

    /// What is in the clipboard now was not copied for the other devices.
    func start() {
        guard timer == nil else { return }
        seen = pasteboard.changeCount
        let timer = Timer(timeInterval: 0.7, repeats: true) { [weak self] _ in MainActor.assumeIsolated { self?.look() } }
        timer.tolerance = 0.2
        RunLoop.main.add(timer, forMode: .common)
        self.timer = timer
    }

    func stop() {
        timer?.invalidate()
        timer = nil
        text = nil
    }

    func look() {
        let count = pasteboard.changeCount
        guard count != seen else { return }
        seen = count
        guard count != TextInjector.ownChange, !isBlocked, !skips(NSWorkspace.shared.frontmostApplication?.bundleIdentifier ?? "") else { return }
        let types = Set((pasteboard.types ?? []).map(\.rawValue))
        guard types.contains(NSPasteboard.PasteboardType.string.rawValue), types.isDisjoint(with: Self.secret),
              !types.contains(Self.ours.rawValue), !types.contains(Self.fromApple),
              let text = pasteboard.string(forType: .string), pasteboard.changeCount == count,
              !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return }
        copiedAt = Date()
        guard text != self.text else { return }
        self.text = text
        onCopy(text)
    }

    /// - Parameter always: the owner clicked on it.
    func put(_ clip: SharedClip, always: Bool = false) {
        look()
        guard always || clip.at > copiedAt, clip.text != text || always else { return }
        // Dictation is pasting right now. It puts the old contents back in a moment.
        if seen == TextInjector.ownChange, pasteboard.types?.contains(.init("org.nspasteboard.TransientType")) == true {
            Task { [weak self] in
                try? await Task.sleep(for: .seconds(2))
                self?.put(clip, always: always)
            }
            return
        }
        text = clip.text
        let item = NSPasteboardItem()
        item.setString(clip.text, forType: .string)
        item.setData(Data(), forType: Self.ours)
        // Apple's own shared clipboard must not carry it further.
        seen = pasteboard.prepareForNewContents(with: .currentHostOnly)
        pasteboard.writeObjects([item])
    }
}
