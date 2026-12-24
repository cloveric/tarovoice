import CryptoKit
import Foundation

/// A term or a continuation, the way it travels. How often it was used stays on each device.
struct LexiconValue: Codable, Equatable {
    var kind: String
    var enabled = true
    var category = ""

    var term: String?
    var aliases: [String]?
    var learned: [String]?
    var rejected: [String]?
    var pinned: Bool?
    var note: String?

    var trigger: String?
    var suggestion: String?
    var weight: Int?
    var source: String?

    init(_ entry: LexiconEntry) {
        kind = "term"
        (enabled, category, term) = (entry.enabled, entry.category.rawValue, entry.term)
        (aliases, learned, rejected) = (entry.aliases, entry.historyAliases ?? [], entry.rejectedAliases ?? [])
        (pinned, note) = (entry.pinned, entry.note)
    }

    init(_ rule: AssociationRule) {
        kind = "rule"
        (enabled, category) = (rule.enabled, rule.category)
        (trigger, suggestion, weight, source) = (rule.trigger, rule.suggestion, rule.weight, rule.source.rawValue)
    }

    /// The same on every device, so that one word has one record.
    var name: [String]? {
        if kind == "term", let term, !term.isEmpty { return ["term", term.lowercased()] }
        if kind == "rule", let trigger, let suggestion, !trigger.isEmpty { return ["rule", trigger.lowercased(), suggestion] }
        return nil
    }

    var digest: String {
        let encoder = JSONEncoder()
        encoder.outputFormatting = .sortedKeys
        return Data(SHA256.hash(data: (try? encoder.encode(self)) ?? Data())).prefix(12).base64URL
    }

    /// Both sides changed. Names for a word come together; the rest is as `self` has it, or as the others have it when this device just joined.
    func merged(with other: LexiconValue, joining: Bool) -> LexiconValue {
        func union(_ a: [String]?, _ b: [String]?) -> [String] {
            var seen = Set<String>()
            return ((a ?? []) + (b ?? [])).filter { seen.insert($0.lowercased()).inserted }
        }
        var out = joining ? other : self
        guard kind == "term" else { return out }
        let both = (learned: union(learned, other.learned), rejected: union(rejected, other.rejected))
        // A name that was learned here and taken back there is gone.
        let gone = Set(both.rejected.map { $0.lowercased() }).intersection(both.learned.map { $0.lowercased() })
        out.aliases = union(aliases, other.aliases).filter { !gone.contains($0.lowercased()) }
        out.learned = both.learned.filter { !gone.contains($0.lowercased()) }
        out.rejected = both.rejected
        if joining {
            out.pinned = pinned == true || other.pinned == true
            if other.note?.isEmpty != false { out.note = note }
        }
        return out
    }
}

/// What this device and the server have agreed on. Holds no words.
public struct SyncState: Codable, Equatable, Sendable {
    struct Known: Codable, Equatable, Sendable {
        var seq: Int
        /// Of the word as it is here. Empty: has to be sent. "?": made by a newer version, left alone.
        var digest: String
    }
    var account: String
    var since = 0
    var known: [String: Known] = [:]
}

/// Compares the lexicon with what was agreed, and brings both together. No network in here.
struct LexiconSync: Sendable {
    private enum Item: Equatable {
        case entry(LexiconEntry), rule(AssociationRule)
        var value: LexiconValue { switch self { case .entry(let entry): LexiconValue(entry); case .rule(let rule): LexiconValue(rule) } }

        init?(_ value: LexiconValue, replacing old: Item?) {
            if value.kind == "term", let term = value.term {
                var entry = LexiconEntry(term: term, category: LexiconCategory(rawValue: value.category) ?? .custom, aliases: value.aliases ?? [],
                                         pinned: value.pinned ?? false, enabled: value.enabled, note: value.note ?? "")
                entry.historyAliases = value.learned?.isEmpty == false ? value.learned : nil
                entry.rejectedAliases = value.rejected?.isEmpty == false ? value.rejected : nil
                if case .entry(let old) = old { (entry.id, entry.frequency, entry.lastUsedAt) = (old.id, old.frequency, old.lastUsedAt) }
                self = .entry(entry)
            } else if value.kind == "rule", let trigger = value.trigger, let suggestion = value.suggestion {
                var rule = AssociationRule(trigger: trigger, suggestion: suggestion, category: value.category, weight: value.weight ?? 10,
                                           enabled: value.enabled, source: value.source.flatMap(AssociationSource.init) ?? .custom)
                if case .rule(let old) = old { rule.id = old.id }
                self = .rule(rule)
            } else { return nil }
        }
    }

    let key: AccountKey
    var state: SyncState

    private func id(_ value: LexiconValue) -> String? { value.name.map { key.recordID(.lexicon, $0) } }

    private func items(_ entries: [LexiconEntry], _ rules: [AssociationRule]) -> [String: Item] {
        var all: [String: Item] = [:]
        // Of two entries for one word the first is the one that travels.
        for item in entries.map(Item.entry) + rules.map(Item.rule) { if let id = id(item.value), all[id] == nil { all[id] = item } }
        return all
    }

    /// Takes in what other devices changed. False when nothing is different here.
    mutating func take(_ records: [RemoteRecord], _ entries: inout [LexiconEntry], _ rules: inout [AssociationRule]) -> Bool {
        let records = records.filter { $0.collection == SyncCollection.lexicon.rawValue && $0.seq != state.known[$0.id]?.seq }
        guard !records.isEmpty else { return false }
        let local = items(entries, rules)
        var changes: [String: Item?] = [:]
        var seeds: Set<String>?
        for record in records {
            let here = changes[record.id] ?? local[record.id], known = state.known[record.id]
            let untouched = here.map { $0.value.digest == known?.digest } ?? (known == nil)
            guard let blob = record.blob else {
                if let here, !untouched {
                    // Changed here, deleted there: the change wins. Words that came with the app say nothing.
                    if known == nil {
                        if seeds == nil { seeds = Set(LexiconStore.defaultEntries().map { LexiconValue($0).digest } + LexiconStore.defaultAssociations().map { LexiconValue($0).digest }) }
                        if seeds!.contains(here.value.digest) { changes[record.id] = .some(nil); continue }
                    }
                    state.known[record.id] = .init(seq: record.seq, digest: "")
                } else {
                    if here != nil { changes[record.id] = .some(nil) }
                    state.known[record.id] = nil
                }
                continue
            }
            guard let sealed = Data(base64URL: blob), let text = try? key.decrypt(sealed, .lexicon, id: record.id),
                  let theirs = try? JSONDecoder().decode(LexiconValue.self, from: text), id(theirs) == record.id,
                  let new = Item(theirs, replacing: here) else {
                state.known[record.id] = .init(seq: record.seq, digest: "?")
                continue
            }
            guard let here, !untouched else {
                // Also when it was deleted here and changed there.
                changes[record.id] = new
                state.known[record.id] = .init(seq: record.seq, digest: new.value.digest)
                continue
            }
            let both = Item(here.value.merged(with: new.value, joining: known == nil), replacing: here) ?? here
            changes[record.id] = both
            state.known[record.id] = .init(seq: record.seq, digest: both.value == new.value ? both.value.digest : "")
        }
        return apply(changes, local, &entries, &rules)
    }

    /// After a full download: what the server no longer has was deleted while this device was away.
    mutating func keepOnly(_ seen: Set<String>, _ entries: inout [LexiconEntry], _ rules: inout [AssociationRule]) -> Bool {
        let local = items(entries, rules)
        var changes: [String: Item?] = [:]
        for (id, known) in state.known where !seen.contains(id) {
            if let here = local[id], here.value.digest == known.digest { changes[id] = .some(nil) }
            state.known[id] = nil
        }
        return apply(changes, local, &entries, &rules)
    }

    private func apply(_ changes: [String: Item?], _ local: [String: Item], _ entries: inout [LexiconEntry], _ rules: inout [AssociationRule]) -> Bool {
        let real = changes.filter { $0.value != local[$0.key] }
        guard !real.isEmpty else { return false }
        var newEntries: [UUID: LexiconEntry?] = [:], newRules: [UUID: AssociationRule?] = [:]
        for (id, item) in real {
            switch local[id] {
            case .entry(let old): newEntries[old.id] = .some(item.flatMap { if case .entry(let entry) = $0 { entry } else { nil } })
            case .rule(let old): newRules[old.id] = .some(item.flatMap { if case .rule(let rule) = $0 { rule } else { nil } })
            case nil: break
            }
        }
        entries = entries.compactMap { newEntries[$0.id] ?? $0 }
        rules = rules.compactMap { newRules[$0.id] ?? $0 }
        let added = real.filter { local[$0.key] == nil }.compactMap(\.value)
        entries += added.compactMap { if case .entry(let entry) = $0 { entry } else { nil } }.sorted { $0.term < $1.term }
        rules += added.compactMap { if case .rule(let rule) = $0 { rule } else { nil } }.sorted { ($0.trigger, $0.suggestion) < ($1.trigger, $1.suggestion) }
        return true
    }

    struct Outgoing: Sendable {
        var change: SyncChange
        /// nil: a deletion.
        var digest: String?
    }
    /// One word with a very long note or very many names.
    static let largest = 8 * 1024

    /// What changed here since both sides agreed.
    func outgoing(_ entries: [LexiconEntry], _ rules: [AssociationRule]) throws -> [Outgoing] {
        let local = items(entries, rules)
        var out: [Outgoing] = []
        for (id, item) in local {
            let value = item.value, digest = value.digest, known = state.known[id]
            guard known?.digest != digest else { continue }
            let blob = try key.encrypt(JSONEncoder().encode(value), .lexicon, id: id)
            guard blob.count <= Self.largest else { continue }
            out.append(Outgoing(change: SyncChange(collection: .lexicon, id: id, base: known?.seq ?? 0, blob: blob.base64URL), digest: digest))
        }
        for (id, known) in state.known where local[id] == nil && known.digest != "?" {
            out.append(Outgoing(change: SyncChange(collection: .lexicon, id: id, base: known.seq, blob: nil), digest: nil))
        }
        return out.sorted { $0.change.id < $1.change.id }
    }

    /// Notes what the server took, and returns what it refused because another device was faster.
    mutating func sent(_ outgoing: [Outgoing], _ answer: CloudClient.Pushed) -> [RemoteRecord] {
        let digests = Dictionary(outgoing.map { ($0.change.id, $0.digest) }, uniquingKeysWith: { a, _ in a })
        var taken = 0
        for result in answer.results {
            guard let seq = result.seq, let digest = digests[result.id] else { continue }
            taken += 1
            state.known[result.id] = digest.map { .init(seq: seq, digest: $0) }
        }
        // Nobody else sent anything in between, so there is nothing to fetch.
        if answer.seq == state.since + taken { state.since = answer.seq }
        return answer.results.compactMap(\.conflict)
    }
}
