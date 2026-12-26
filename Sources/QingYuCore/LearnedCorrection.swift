import Foundation

/// One correction that automatic learning has seen.
public struct LearnedCorrection: Codable, Identifiable, Equatable, Sendable {
    public enum State: String, Codable, Sendable {
        /// Seen once. Too ordinary to act on yet.
        case waiting
        case learned
        /// Taken back by the owner. Never learned again.
        case undone
        /// An odd-looking rule the owner wants to keep.
        case confirmed
    }

    public var id = UUID()
    public var from: String
    public var to: String
    public var count = 1
    public var state: State
    public var firstSeen: Date
    public var lastSeen: Date
    public var addedEntry = false
    /// Older logs have no ID and cannot establish ownership of a whole entry.
    public var entryID: UUID?
    /// Preserve the old spelling for undo when learning refined an existing term.
    public var previousTerm: String?
    /// The model saw nothing worth remembering. Kept for a second correction, but no reason to ask.
    public var declined: Bool?

    init(from: String, to: String, state: State, now: Date) {
        (self.from, self.to, self.state, firstSeen, lastSeen) = (from, to, state, now, now)
    }
}

/// Something in the lexicon or the history that only the owner can decide.
public struct LexiconDoubt: Identifiable, Equatable, Sendable {
    public enum Kind: Equatable, Sendable {
        /// `from` looks like a misheard `to`.
        case misheard(from: String, to: String)
        /// A learned rule replaces an ordinary word, or half of one.
        case oddRule(from: String, to: String)
    }
    public let kind: Kind
    public let count: Int
    public var id: String {
        switch kind {
        case .misheard(let from, let to): "misheard|\(from.lowercased())|\(to.lowercased())"
        case .oddRule(let from, let to): "odd|\(from.lowercased())|\(to.lowercased())"
        }
    }

    /// Goes through the lexicon and recent history. Runs on this computer only.
    public static func find(entries: [LexiconEntry], history: [HistoryRecord], learned: [LearnedCorrection],
                            words: CommonWords, fixesSoundAlikes: Bool = true) -> [LexiconDoubt] {
        func key(_ a: String, _ b: String) -> String { a.lowercased() + "\u{1f}" + b.lowercased() }
        let settled = Set(learned.filter { $0.state != .waiting }.map { key($0.from, $0.to) })
        var out: [LexiconDoubt] = []
        for entry in entries where entry.enabled {
            for alias in entry.historyAliases ?? [] where !settled.contains(key(alias, entry.term))
                && EditLearning.looksOdd(alias, entry.term, words) {
                out.append(LexiconDoubt(kind: .oddRule(from: alias, to: entry.term), count: 1))
            }
        }
        for item in learned where item.state == .waiting && item.declined != true {
            out.append(LexiconDoubt(kind: .misheard(from: item.from, to: item.to), count: item.count))
        }
        // Unknown words that keep coming back and resemble a term, but not closely enough to be changed unasked.
        let taken = Set(entries.flatMap { [$0.term.lowercased()] + $0.aliases.map { $0.lowercased() } })
        var seen: [String: (text: String, sentence: String, count: Int)] = [:]
        for record in history {
            for token in Set(TextDiff.tokenize(record.rawText)) where (4...24).contains(token.count)
                && token.allSatisfy({ $0.isASCII && $0.isLetter }) && !words.contains(token) && !taken.contains(token.lowercased()) {
                seen[token.lowercased(), default: (token, record.rawText, 0)].count += 1
            }
        }
        let terms = entries.filter { $0.enabled && $0.term.count >= 5 && $0.term.allSatisfy { $0.isASCII && $0.isLetter } }
        // Judged in its sentence: a lone unknown word passes for a foreign language and is left alone there.
        func fixed(_ word: String, in sentence: String) -> Bool {
            fixesSoundAlikes && SoundAlike.edits(in: sentence, entries: entries, words: words, excluding: [])
                .contains { $0.original.localizedCaseInsensitiveContains(word) }
        }
        for (_, hit) in seen.sorted(by: { ($1.value.count, $0.key) < ($0.value.count, $1.key) }) where hit.count >= 2 {
            let heard = SoundAlike.letters(hit.text)
            let near = terms.map { ($0, SoundAlike.distance(heard, SoundAlike.letters($0.term))) }.min { $0.1 < $1.1 }
            guard let (entry, score) = near, score <= 0.42, !settled.contains(key(hit.text, entry.term)),
                  entry.rejectedAliases?.contains(where: { $0.lowercased() == hit.text.lowercased() }) != true,
                  !fixed(hit.text, in: hit.sentence) else { continue }
            let doubt = LexiconDoubt(kind: .misheard(from: hit.text, to: entry.term), count: hit.count)
            if !out.contains(where: { $0.id == doubt.id }) { out.append(doubt) }
        }
        return out
    }
}
