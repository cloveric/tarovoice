import Foundation

/// Something that was copied on one of the owner's devices.
public struct SharedClip: Equatable, Identifiable, Sendable {
    public var id: String
    public var text: String
    public var at: Date
    /// Name of the device.
    public var from: String

    public init(id: String, text: String, at: Date, from: String) { (self.id, self.text, self.at, self.from) = (id, text, at, from) }

    /// 64 KB with everything around it.
    public static let longest = 60_000
}

/// A device that is signed in and has the key. Hands copied text around.
public struct CloudSession: Sendable {
    public let client: CloudClient
    public let token: String
    public let key: AccountKey
    /// Its name.
    public let device: String

    public init(client: CloudClient, token: String, key: AccountKey, device: String) { (self.client, self.token, self.key, self.device) = (client, token, key, device) }

    private struct ClipValue: Codable { var text: String; var at: Int; var from: String }

    func read(_ record: RemoteRecord) -> SharedClip? {
        guard let blob = record.blob.flatMap({ Data(base64URL: $0) }), let text = try? key.decrypt(blob, .clipboard, id: record.id),
              let value = try? JSONDecoder().decode(ClipValue.self, from: text) else { return nil }
        return SharedClip(id: record.id, text: value.text, at: Date(timeIntervalSince1970: Double(value.at) / 1000), from: value.from)
    }

    /// The last things that were copied, newest first.
    public func clips() async throws -> [SharedClip] {
        var shelf = ClipShelf()
        try await shelf.refresh(from: self)
        return shelf.clips
    }

    /// The same text again only moves to the front.
    public func share(_ text: String) async throws -> SharedClip {
        let clip = SharedClip(id: key.recordID(.clipboard, [text]), text: text, at: Date(), from: device)
        let value = try JSONEncoder().encode(ClipValue(text: text, at: Int(clip.at.timeIntervalSince1970 * 1000), from: device))
        try await push(clip.id, key.encrypt(value, .clipboard, id: clip.id).base64URL)
        return clip
    }

    public func remove(_ clip: SharedClip) async throws { try await push(clip.id, nil) }

    private func push(_ id: String, _ blob: String?) async throws {
        _ = try await client.push([SyncChange(collection: .clipboard, id: id, base: 0, blob: blob)], keyID: key.id, token: token)
    }
}

/// The last things that were copied on all devices, newest first. They are not kept on the disk.
public struct ClipShelf: Sendable {
    public private(set) var clips: [SharedClip] = []
    private var since = 0

    public init() {}

    /// Fetches only what is new since the last time.
    public mutating func refresh(from session: CloudSession) async throws {
        var next = self, full = since == 0
        while true {
            let page = try await session.client.pull(since: next.since, only: .clipboard, full: full && next.since > 0, token: session.token)
            if page.reset { (next.clips, full) = ([], true) }
            for record in page.records {
                next.clips.removeAll { $0.id == record.id }
                if let clip = session.read(record) { next.clips.insert(clip, at: 0) }
            }
            next.since = page.seq
            if !page.more { break }
        }
        self = next
    }

    /// This device has just shared it.
    public mutating func put(_ clip: SharedClip) {
        clips.removeAll { $0.id == clip.id }
        clips.insert(clip, at: 0)
    }
}

/// Brings the lexicon of this device and of the owner's other devices together. One call at a time.
@MainActor public final class SyncEngine {
    public enum Halt: Error, Equatable {
        /// More than half of the words are gone here. Only the owner knows whether that was on purpose.
        case manyDeleted(Int)
        case unreadable
        case notSaved
    }

    public struct Outcome: Sendable {
        /// Oldest first.
        public var clips: [SharedClip] = []
        public var removedClips: Set<String> = []
    }

    public let session: CloudSession
    private var client: CloudClient { session.client }
    private var token: String { session.token }
    private var key: AccountKey { session.key }
    private let store: LexiconStore
    private let file: URL
    private var sync: LexiconSync
    /// The owner said that the words may go everywhere.
    public var deletionsAreMeant = false
    /// Words have just come in. What happens after that, for example while the own ones go out, does not matter to who shows them.
    public var onLexiconChange: () -> Void = {}

    public init(_ session: CloudSession, accountID: String, store: LexiconStore) {
        (self.session, self.store) = (session, store)
        let key = session.key
        file = store.dataDirectory.appendingPathComponent("sync.json")
        let account = "\(accountID) \(key.id)"
        let saved = (try? Data(contentsOf: file)).flatMap { try? JSONDecoder().decode(SyncState.self, from: $0) }
        sync = LexiconSync(key: key, state: saved?.account == account ? saved! : SyncState(account: account))
        if store.lostWords { startOver() }
    }

    public static func forget(in store: LexiconStore) { try? FileManager.default.removeItem(at: store.dataDirectory.appendingPathComponent("sync.json")) }

    private func save() { try? JSONEncoder().encode(sync.state).write(to: file, options: .atomic) }

    /// Everything the server has comes back, and nothing is deleted there.
    public func startOver() {
        sync.state = SyncState(account: sync.state.account)
        save()
    }

    /// Goes through all words again, for example after the owner had this off for a while.
    public func readAgain() {
        sync.state.since = 0
        save()
    }

    /// - Parameter sends: false after the membership ended. What is there can still be fetched for a while.
    public func run(lexicon: Bool, sends: Bool) async throws -> Outcome {
        guard !lexicon || store.canReadWords else { throw Halt.unreadable }
        var outcome = Outcome()
        try await fetch(lexicon, &outcome)
        guard lexicon, sends else { return outcome }
        for _ in 0..<8 {
            let (sync, entries, rules) = (sync, store.entries, store.associations)
            let outgoing = try await Task.detached { try sync.outgoing(entries, rules) }.value
            let deleted = outgoing.count { $0.digest == nil }
            if deleted > 20, deleted * 2 > sync.state.known.count, !deletionsAreMeant { throw Halt.manyDeleted(deleted) }
            guard !outgoing.isEmpty else { break }
            var next = outgoing[...], conflicts: [RemoteRecord] = []
            while !next.isEmpty {
                try Task.checkCancellation()
                var size = 0
                let part = Array(next.prefix(200).prefix { size += ($0.change.blob?.utf8.count ?? 0) + 100; return size < 700_000 })
                next = next.dropFirst(part.count)
                let answer = try await client.push(part.map(\.change), keyID: key.id, token: token)
                conflicts += self.sync.sent(part, answer)
                save()
            }
            deletionsAreMeant = false
            if conflicts.isEmpty { break }
            try take(conflicts)
        }
        return outcome
    }

    private func fetch(_ lexicon: Bool, _ outcome: inout Outcome) async throws {
        let before = sync.state.since
        var since = before, full = before == 0
        // A full download also shows what is missing. If it breaks off, it starts again, or that would be lost.
        var seen: Set<String>? = full && !sync.state.known.isEmpty ? [] : nil
        while true {
            let page = try await client.pull(since: since, full: full && since > 0, token: token)
            if page.reset { (seen, full) = ([], true) }
            seen?.formUnion(page.records.map(\.id))
            if lexicon { try take(page.records) }
            for record in page.records where record.collection == SyncCollection.clipboard.rawValue {
                if let clip = session.read(record) { outcome.clips.append(clip) } else { outcome.removedClips.insert(record.id) }
            }
            since = page.seq
            if !page.more { break }
        }
        sync.state.since = since
        // The server is older than what this device saw, for instance after a backup was put back. That deletes nothing here.
        if since < before, let seen { sync.state.known = sync.state.known.filter { seen.contains($0.key) } }
        if lexicon, let seen {
            var (entries, rules) = (store.entries, store.associations)
            if sync.keepOnly(seen, &entries, &rules) {
                guard store.takeSynced(entries: entries, associations: rules) else { throw Halt.notSaved }
                onLexiconChange()
            }
        }
        save()
    }

    /// The words first, then the note that they are here. The other way round one could get lost.
    private func take(_ records: [RemoteRecord]) throws {
        var (entries, rules, next) = (store.entries, store.associations, sync)
        if next.take(records, &entries, &rules) {
            guard store.takeSynced(entries: entries, associations: rules) else { throw Halt.notSaved }
            onLexiconChange()
        }
        sync = next
    }
}
