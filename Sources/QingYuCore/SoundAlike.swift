import Foundation
import os

/// Finds words that were heard almost right: “terroberg” for TaroBird, “gutuup” for GitHub.
public enum SoundAlike {
    private static let rewrites: [([UInt8], [UInt8])] = [
        ("igh", "i"), ("ph", "f"), ("gh", "g"), ("ck", "k"), ("qu", "k"), ("qw", "k"),
        ("sch", "sk"), ("ch", "g"), ("sh", "s"), ("th", "t"), ("wh", "w")
    ].map { (Array($0.0.utf8), Array($0.1.utf8)) }

    static func letters(_ text: String) -> [UInt8] {
        text.lowercased().utf8.filter { ($0 >= 97 && $0 <= 122) || ($0 >= 48 && $0 <= 57) }
    }

    /// A rough sound of a word. Vowels, voiced and doubled consonants are what recognition confuses.
    static func fold(_ word: [UInt8]) -> [UInt8] {
        var text = word
        for (from, to) in rewrites where text.count >= from.count {
            var i = 0
            while i + from.count <= text.count {
                if text[i..<i + from.count].elementsEqual(from) {
                    text.replaceSubrange(i..<i + from.count, with: to)
                    i += to.count
                } else { i += 1 }
            }
        }
        var out: [UInt8] = []
        for (i, c) in text.enumerated() {
            let next = i + 1 < text.count ? text[i + 1] : 0
            let sound: String
            switch Character(UnicodeScalar(c)) {
            case "a", "e", "i", "o", "u", "y": sound = "a"
            case "c": sound = next == 101 || next == 105 || next == 121 ? "s" : "k"
            case "x": sound = "ks"
            case "g", "k", "q", "j": sound = "k"
            case "z", "s": sound = "s"
            case "v", "f", "w": sound = "f"
            case "d", "t": sound = "t"
            case "b", "p": sound = "p"
            case "h": sound = ""
            default: sound = String(UnicodeScalar(c))
            }
            for s in sound.utf8 where out.last != s { out.append(s) }
        }
        return out
    }

    /// 0 is the same word, 1 is unrelated. Half spelling, half sound.
    static func distance(_ a: [UInt8], _ b: [UInt8], sounds: ([UInt8], [UInt8])? = nil) -> Double {
        let (x, y) = sounds ?? (fold(a), fold(b))
        guard !a.isEmpty, !b.isEmpty, !x.isEmpty, !y.isEmpty else { return 1 }
        return Double(TextDiff.levenshtein(a, b)) / Double(max(a.count, b.count)) / 2
            + Double(TextDiff.levenshtein(x, y)) / Double(max(x.count, y.count)) / 2
    }

    /// Short words have near neighbours everywhere, so they must match more closely.
    private static func limit(_ length: Int) -> Double {
        length >= 6 ? 0.3 : length == 5 ? 0.2 : 0.13
    }

    // MARK: - Automatic correction

    private struct Term {
        let entry: LexiconEntry
        let key: [UInt8]
        let sound: [UInt8]
    }

    private static let word = try! NSRegularExpression(
        pattern: #"(?<![A-Za-z0-9_.@/-])[A-Za-z]+(?![A-Za-z0-9_@/-]|\.[A-Za-z0-9])"#)

    /// Words close to a lexicon term, unless they are words of their own.
    static func edits(in text: String, entries: [LexiconEntry], words: CommonWords,
                      excluding blocked: [NSRange], context: SpellingContext = .init()) -> [TextEditItem] {
        latinEdits(in: text, entries: entries, words: words, blocked: blocked, context: context)
            + chineseEdits(in: text, entries: entries, words: words, blocked: blocked, context: context)
    }

    static func edit(_ original: String, _ entry: LexiconEntry, _ ranges: [NSRange]) -> TextEditItem {
        var item = TextEditItem(id: "", kind: .aliasCorrection, risk: .medium, original: original,
                                replacement: entry.term, reason: uiText("读音和词库里的「\(entry.term)」很像"), applied: true)
        item.aliasRanges = ranges
        return item
    }

    private static func rejects(_ entry: LexiconEntry, _ heard: String) -> Bool {
        entry.rejectedAliases?.contains { $0.caseInsensitiveCompare(heard) == .orderedSame } == true
    }

    static func oneHomophone(_ a: String, _ b: String) -> Bool {
        a.count == 3 && b.count == 3 && PinyinHelper.isPureCJK(a) && PinyinHelper.isPureCJK(b)
            && zip(a, b).filter { $0 != $1 }.count == 1
            && PinyinHelper.compareChinesePinyin(a, b, allowFuzzy: false) == .exact
    }

    /// A three-character name with one new homophone. A taught pronunciation
    /// counts too, but a different given name or an ambiguous match does not.
    static func nameVariant(_ heard: String, entries: [LexiconEntry], words: CommonWords) -> LexiconEntry? {
        guard heard.count == 3, let first = heard.first, ChineseFormatter.commonSurnames.contains(first),
              PinyinHelper.isPureCJK(heard), !words.contains(heard),
              !ChineseFormatter.personTitles.contains(String(heard.dropFirst())),
              !(heard.last == "者" && words.contains(String(heard.prefix(2)))) else { return nil }
        var candidate: LexiconEntry?
        for entry in entries where entry.enabled {
            if entry.term == heard || entry.aliases.contains(heard) || entry.heardAs?.contains(heard) == true { return nil }
            guard entry.term.count == 3, let surname = entry.term.first, ChineseFormatter.commonSurnames.contains(surname),
                  PinyinHelper.isPureCJK(entry.term) else { continue }
            let taught = (entry.historyAliases ?? []).filter(entry.aliases.contains)
            guard oneHomophone(heard, entry.term) || taught.contains(where: { oneHomophone(heard, $0) }) else { continue }
            guard candidate == nil, !taught.isEmpty, !rejects(entry, heard),
                  ChineseFormatter.numberOrNegationRisk(from: heard, to: entry.term) == nil else { return nil }
            candidate = entry
        }
        return candidate
    }

    /// A dictated name by itself has no surrounding language to identify. Only use
    /// a unique name the owner has taught, never an arbitrary dictionary neighbour.
    /// A learned pronunciation can corroborate a spelling just outside the usual limit.
    static func isolatedName(in text: String, entries: [LexiconEntry], words: CommonWords,
                             blocked: [NSRange]) -> TextEditItem? {
        let heard = text.trimmingCharacters(in: .whitespacesAndNewlines.union(CharacterSet(charactersIn: ".,!?。，！？")))
        guard !heard.isEmpty, let range = text.range(of: heard) else { return nil }
        let span = NSRange(range, in: text)
        guard !blocked.contains(where: { NSIntersectionRange($0, span).length > 0 }) else { return nil }
        if let name = nameVariant(heard, entries: entries, words: words) { return edit(heard, name, [span]) }
        guard (6...32).contains(heard.count), heard.allSatisfy({ $0.isASCII && $0.isLetter }),
              !words.contains(heard) else { return nil }
        let key = letters(heard)
        var match: LexiconEntry?
        for entry in entries where entry.enabled {
            if entry.term.caseInsensitiveCompare(heard) == .orderedSame ||
                entry.aliases.contains(where: { $0.caseInsensitiveCompare(heard) == .orderedSame }) { return nil }
            guard let aliases = entry.historyAliases, !aliases.isEmpty,
                  (6...32).contains(entry.term.count), entry.term.allSatisfy({ $0.isASCII && $0.isLetter }),
                  !rejects(entry, heard), !differsInSuffix(heard, entry.term) else { continue }
            let name = letters(entry.term)
            guard name.first == key.first, abs(name.count - key.count) <= 2,
                  !name.starts(with: key), !key.starts(with: name) else { continue }
            let score = distance(key, name)
            guard score <= 0.20 || (score <= 0.35 && aliases.contains { alias in
                guard alias.count <= 32, alias.allSatisfy({ $0.isASCII && ($0.isLetter || $0 == " ") }) else { return false }
                let sound = letters(alias)
                return sound != name && distance(key, sound) <= 0.23
            }) else { continue }
            guard match == nil else { return nil }
            match = entry
        }
        return match.map { edit(heard, $0, [span]) }
    }

    private static func latinEdits(in text: String, entries: [LexiconEntry], words: CommonWords,
                                   blocked: [NSRange], context: SpellingContext) -> [TextEditItem] {
        let ns = text as NSString
        let tokens = word.matches(in: text, range: NSRange(location: 0, length: ns.length)).map(\.range)
        guard !tokens.isEmpty else { return [] }
        let terms = entries.compactMap { entry -> Term? in
            guard entry.enabled, entry.term.allSatisfy({ $0.isASCII && ($0.isLetter || $0 == " ") }) else { return nil }
            let key = letters(entry.term)
            guard (4...32).contains(key.count) else { return nil }
            return Term(entry: entry, key: key, sound: fold(key))
        }
        guard !terms.isEmpty else { return [] }
        let spelled = tokens.map { ns.substring(with: $0) }
        // In other languages written with Latin letters every word would look like a mistake.
        let familiar = spelled.filter { words.contains($0) }.count
        guard PinyinHelper.containsCJK(text) || familiar * 2 >= spelled.count else {
            guard tokens.count == 1, let name = isolatedName(in: text, entries: entries, words: words, blocked: blocked) else { return [] }
            return [name]
        }

        let keys = Set(terms.map(\.key))
        var results: [TextEditItem] = []
        var i = 0
        next: while i < tokens.count {
            for size in stride(from: min(3, tokens.count - i), through: 1, by: -1) {
                let span = NSUnionRange(tokens[i], tokens[i + size - 1])
                let parts = Array(spelled[i..<i + size])
                let heard = ns.substring(with: span)
                guard heard.count == parts.reduce(size - 1, { $0 + $1.count }),
                      heard.filter({ $0 == " " }).count == size - 1,
                      !blocked.contains(where: { NSIntersectionRange($0, span).length > 0 }) else { continue }
                let key = letters(heard)
                guard let term = match(key, heard: heard, parts: parts, terms: terms, keys: keys, words: words, context: context) else { continue }
                // A contextual spelling already named alongside this one may refer
                // to a different product. Keep both tokens in the comparison.
                let repeated = context.rank(term.entry.term) > 0 && spelled.contains(term.entry.term)
                if heard != term.entry.term && !repeated { results.append(edit(heard, term.entry, [span])) }
                i += size
                continue next
            }
            i += 1
        }
        return results
    }

    private static func match(_ key: [UInt8], heard: String, parts: [String], terms: [Term],
                              keys: Set<[UInt8]>, words: CommonWords, context: SpellingContext) -> Term? {
        // Only the spacing or the capitals differ.
        if let same = terms.first(where: { $0.key == key }) {
            guard !rejects(same.entry, heard) else { return nil }
            if parts.count == 1 {
                let camel = same.entry.term.dropFirst().contains(where: \.isUppercase)
                return heard == same.entry.term || camel ? same : nil
            }
            // “type less” is English. A name the owner added or taught is not.
            // And an entry typed in lower case must not flatten a well written name.
            guard same.entry.term.contains(where: \.isUppercase) else { return nil }
            return owned(same.entry) || !parts.allSatisfy({ words.kind(of: $0) == .word }) ? same : nil
        }
        guard !parts.allSatisfy({ words.contains($0) }) else { return nil }
        if parts.count > 1 {
            // “Mac or”, “cloud AI”: a term or an abbreviation next to an unrelated word.
            for part in parts where part.count == 1 || (part == part.uppercased() && words.contains(part)) { return nil }
            for a in parts.indices {
                for b in a..<parts.count where b - a + 1 < parts.count {
                    if keys.contains(letters(parts[a...b].joined())) { return nil }
                }
            }
        }
        let sound = fold(key)
        var best: (score: Double, term: Term)?
        var tied = false
        for term in terms where term.sound.first == sound.first && abs(term.key.count - key.count) <= (parts.count > 1 ? 2 : 4) {
            guard !rejects(term.entry, heard), !differsInSuffix(heard, term.entry.term) else { continue }
            // InputMethod is a word of its own next to InputMethodKit.
            if abs(term.key.count - key.count) > 1, term.key.starts(with: key) || key.starts(with: term.key) { continue }
            let score = distance(key, term.key, sounds: (sound, term.sound))
            guard score <= limit(term.key.count) else { continue }
            // Context can only decide a phonetic tie. Equal positive evidence
            // for both spellings cannot settle it, regardless of lexicon order.
            if let current = best {
                if score > current.score { continue }
                if score == current.score {
                    let rank = context.rank(term.entry.term)
                    let previous = context.rank(current.term.entry.term)
                    if rank > 0 && rank == previous && term.entry.term != current.term.entry.term { tied = true }
                    if rank <= previous { continue }
                }
            }
            best = (score, term)
            tied = false
        }
        return tied ? nil : best?.term
    }

    /// SwiftPM is not a misheard SwiftUI.
    private static func differsInSuffix(_ a: String, _ b: String) -> Bool {
        func split(_ s: String) -> (String, String) {
            let tail = s.reversed().prefix { $0.isUppercase }.reversed()
            return (s.dropLast(tail.count).lowercased(), String(tail))
        }
        let (x, y) = (split(a), split(b))
        return x.0 == y.0 && !x.0.isEmpty && x.1.count > 1 && y.1.count > 1 && x.1 != y.1
    }

    /// How a character is read. Empty for anything that is not Chinese.
    private struct Reading: Sendable {
        let full: String
        let fuzzy: String
        let rhyme: String
        init(_ c: Character) {
            full = PinyinHelper.isPureCJK(String(c)) ? PinyinHelper.compact(String(c)) : ""
            fuzzy = PinyinHelper.fuzzyNormalize(full)
            rhyme = String(full.drop { !"aeiouv".contains($0) })
        }
    }

    /// The system needs a while to read a character, and the word list asks for the same ones every time.
    private static let readings = OSAllocatedUnfairLock<[Character: Reading]>(initialState: [:])

    private static func readings(_ chars: [Character]) -> [Reading] {
        readings.withLock { known in
            chars.map { c in
                if let value = known[c] { return value }
                let value = Reading(c)
                known[c] = value
                return value
            }
        }
    }

    /// Reuse the same per-character pronunciation cache as the ordinary matcher.
    /// Only the transcript and existing lexicon spellings reach this function.
    static func syllables(_ text: String) -> [String] {
        readings(Array(text)).map(\.full)
    }

    /// Chinese text with the sound of every character.
    private struct Spoken {
        let chars: [Character]
        let sounds: [Reading]
        private let offsets: [Int]
        /// Characters that belong to no longer word and are not grammar either.
        private let loose: [Bool]
        private let starts: Set<Int>

        init(_ text: String, words: CommonWords) {
            chars = Array(text)
            sounds = SoundAlike.readings(chars)
            var offsets = [0]
            for c in chars { offsets.append(offsets.last! + c.utf16.count) }
            self.offsets = offsets
            let segments = words.segments(chars)
            starts = Set(segments.map(\.lowerBound) + [chars.count])
            var loose = Array(repeating: false, count: chars.count)
            for s in segments where s.count == 1 { loose[s.lowerBound] = !EditLearning.particles.contains(chars[s.lowerBound]) }
            self.loose = loose
        }

        func text(_ r: Range<Int>) -> String { String(chars[r]) }
        func range(_ r: Range<Int>) -> NSRange { NSRange(location: offsets[r.lowerBound], length: offsets[r.upperBound] - offsets[r.lowerBound]) }
        /// Every character is left over, so together they are a word nobody knows.
        func leftover(_ r: Range<Int>) -> Bool { loose[r].allSatisfy { $0 } }
        /// Starts and ends where other words do.
        func whole(_ r: Range<Int>) -> Bool { starts.contains(r.lowerBound) && starts.contains(r.upperBound) }
    }

    /// Chinese names that sound the same. Two characters are easily another word,
    /// so they must also be left over when the sentence is split into words.
    private static func chineseEdits(in text: String, entries: [LexiconEntry], words: CommonWords,
                                     blocked: [NSRange], context: SpellingContext) -> [TextEditItem] {
        let terms = entries.filter { $0.enabled && (2...8).contains($0.term.count) && PinyinHelper.isPureCJK($0.term) }
        guard !terms.isEmpty else { return [] }
        let spoken = Spoken(text, words: words)
        guard spoken.chars.count >= 2 else { return [] }
        var taken = blocked
        var results: [TextEditItem] = []
        let known = Set(entries.map(\.term))
        // Keep the longest-match order. Only compete for the very same span,
        // never move a fuzzy match ahead of an exact one due to window text.
        var choices: [NSRange: (index: Int, score: Int)] = [:]
        var skipped = Set<Int>()
        for entry in terms.sorted(by: { $0.term.count > $1.term.count }) {
            let want = readings(Array(entry.term))
            guard spoken.chars.count >= want.count else { continue }
            for start in 0...(spoken.chars.count - want.count) where !spoken.sounds[start].full.isEmpty {
                var fuzzy = 0
                var same = true
                for i in want.indices where spoken.sounds[start + i].full != want[i].full {
                    fuzzy += 1
                    if want.count < 3 || fuzzy > 1 || spoken.sounds[start + i].fuzzy != want[i].fuzzy { same = false; break }
                }
                let span = start..<start + want.count
                guard same, want.count > 3 || (want.count == 3 && fuzzy == 0) || spoken.leftover(span) else { continue }
                let heard = spoken.text(span)
                let range = spoken.range(span)
                guard heard != entry.term, !words.contains(heard), !known.contains(heard), !rejects(entry, heard),
                      ChineseFormatter.numberOrNegationRisk(from: heard, to: entry.term) == nil else { continue }
                if want.count == 3, !context.isEmpty {
                    let rank = context.rank(entry.term)
                    let score = (fuzzy == 0 ? 4 : 0) + rank
                    if let old = choices[range] {
                        if score == old.score && rank > 0 && results[old.index].replacement != entry.term {
                            skipped.insert(old.index)
                        }
                        guard score > old.score else { continue }
                        skipped.insert(old.index)
                    } else {
                        guard !taken.contains(where: { NSIntersectionRange($0, range).length > 0 }) else { continue }
                        taken.append(range)
                    }
                    choices[range] = (results.count, score)
                    if rank > 0 && text.contains(entry.term) { skipped.insert(results.count) }
                } else {
                    guard !taken.contains(where: { NSIntersectionRange($0, range).length > 0 }) else { continue }
                    taken.append(range)
                }
                results.append(edit(heard, entry, [range]))
            }
        }
        return skipped.isEmpty ? results : results.enumerated().compactMap { skipped.contains($0.offset) ? nil : $0.element }
    }

    // MARK: - Left for the polish model to decide

    /// A word in the text that the owner may have meant differently. “实验” is a word, but so is their colleague 时砚,
    /// and only the rest of the sentence tells which one was said.
    public struct Hint: Hashable, Sendable {
        public let heard: String
        public let meant: String
        public init(heard: String, meant: String) { (self.heard, self.meant) = (heard, meant) }
    }

    static func hints(in text: String, entries: [LexiconEntry], words: CommonWords,
                      excluding blocked: [NSRange], limit: Int = 8) -> [Hint] {
        // Ordinary words that ship with the app need no help, unless the owner added them.
        let terms = entries.filter { $0.enabled && (owned($0) || words.kind(of: $0.term) != .word) }
        let known = Set(entries.map(\.term))
        var found: [(score: Double, at: Int, hint: Hint)] = []
        func add(_ heard: String, _ entry: LexiconEntry, _ score: Double, _ range: NSRange) {
            guard heard != entry.term, !known.contains(heard), !rejects(entry, heard),
                  !blocked.contains(where: { NSIntersectionRange($0, range).length > 0 }) else { return }
            found.append((score, range.location, Hint(heard: heard, meant: entry.term)))
        }

        // The owner has made this very change before.
        for entry in entries where entry.enabled {
            for heard in entry.heardAs ?? [] {
                guard let regex = ChineseFormatter.makeAliasRegex(heard),
                      let hit = regex.firstMatch(in: text, range: NSRange(text.startIndex..., in: text)),
                      let range = Range(hit.range, in: text) else { continue }
                add(String(text[range]), entry, -1, hit.range)
            }
        }

        let chinese = terms.filter { (2...8).contains($0.term.count) && PinyinHelper.isPureCJK($0.term) }
        if !chinese.isEmpty, PinyinHelper.containsCJK(text) {
            let spoken = Spoken(text, words: words)
            for entry in chinese {
                let want = readings(Array(entry.term))
                guard spoken.chars.count >= want.count else { continue }
                let most = want.count == 2 || !owned(entry) ? 0.15 : 0.34
                for start in 0...(spoken.chars.count - want.count) {
                    let span = start..<start + want.count
                    var total = 0.0
                    for i in want.indices {
                        total += syllableDistance(spoken.sounds[start + i], want[i])
                        if total > most * Double(want.count) { break }
                    }
                    guard total <= most * Double(want.count), spoken.whole(span) else { continue }
                    let heard = spoken.text(span)
                    // “十一” and “不是” carry the facts of the sentence.
                    if want.count == 2, ChineseFormatter.numberOrNegationRisk(from: heard, to: entry.term) != nil { continue }
                    // “是一周” is a verb and a time, not one word.
                    if !words.contains(heard), let first = heard.first, let last = heard.last,
                       EditLearning.particles.contains(first) || EditLearning.particles.contains(last) { continue }
                    add(heard, entry, total / Double(want.count), spoken.range(span))
                }
            }
        }

        let latin = terms.compactMap { entry -> Term? in
            guard entry.term.allSatisfy({ $0.isASCII && ($0.isLetter || $0 == " ") }) else { return nil }
            let key = letters(entry.term)
            // Half the short words in English sound like some abbreviation.
            guard (4...32).contains(key.count), owned(entry) || entry.term != entry.term.uppercased() else { return nil }
            return Term(entry: entry, key: key, sound: fold(key))
        }
        if !latin.isEmpty {
            let ns = text as NSString
            let tokens = word.matches(in: text, range: NSRange(location: 0, length: ns.length)).map(\.range)
            for i in tokens.indices {
                for size in 1...min(3, tokens.count - i) {
                    let span = NSUnionRange(tokens[i], tokens[i + size - 1])
                    let heard = ns.substring(with: span)
                    let key = letters(heard)
                    // One space between the words, nothing else.
                    guard key.count >= 3, key.count == heard.count - size + 1,
                          heard.filter({ $0 == " " }).count == size - 1 else { continue }
                    let ordinary = (0..<size).allSatisfy { words.contains(ns.substring(with: tokens[i + $0])) }
                    let sound = fold(key)
                    for term in latin where term.key != key && abs(term.key.count - key.count) <= 4 {
                        let score = distance(key, term.key, sounds: (sound, term.sound))
                        let most = term.key.count == 4 ? 0.2 : 0.3
                        if score <= (ordinary ? most : most + 0.1) { add(heard, term.entry, score, span) }
                    }
                }
            }
        }

        var seen: Set<Hint> = []
        var perWord: [String: Int] = [:]
        let best = found.sorted { ($0.score, $0.at) < ($1.score, $1.at) }.filter { item in
            guard seen.insert(item.hint).inserted, perWord[item.hint.heard, default: 0] < 2 else { return false }
            perWord[item.hint.heard, default: 0] += 1
            return true
        }
        return best.prefix(limit).sorted { $0.at < $1.at }.map(\.hint)
    }

    /// Typed in or taught by the owner, not shipped with the app.
    static func owned(_ entry: LexiconEntry) -> Bool {
        entry.category == .custom || entry.historyAliases?.isEmpty == false || entry.heardAs?.isEmpty == false
    }

    // MARK: - Would a listener confuse these two?

    /// Looser than the automatic correction, because here the owner has already replaced one with the other.
    /// `nonsense`: what was heard is not a word at all, so the owner had no other reason to replace it.
    static func plausible(_ heard: String, _ meant: String, nonsense: Bool = false) -> Bool {
        let a = PinyinHelper.containsCJK(heard), b = PinyinHelper.containsCJK(meant)
        if a && b, PinyinHelper.isPureCJK(heard), PinyinHelper.isPureCJK(meant) {
            let x = readings(Array(heard)), y = readings(Array(meant))
            guard x.count == y.count else { return false }
            let total = zip(x, y).reduce(0.0) { $0 + syllableDistance($1.0, $1.1) }
            return total / Double(x.count) <= 0.34
        }
        guard a || b else {
            let x = letters(heard), y = letters(meant)
            // Measured on 120 spoken product names: 95 of 98 nonsense words get learned instead of 82,
            // while an unrelated name passes in less than 2% of all pairs.
            let limit = !nonsense || x.count < 4 ? 0.45 : x.first == y.first ? 0.6 : 0.5
            return distance(x, y) <= limit
        }
        // “yunsim” and 云栖木 can only be compared by sound. Recognition mixes up l and r here too.
        func spoken(_ s: String) -> [UInt8] {
            letters(PinyinHelper.compact(s)).map { $0 == 114 ? 108 : $0 }
        }
        return distance(spoken(heard), spoken(meant)) <= 0.5
    }

    private static func syllableDistance(_ a: Reading, _ b: Reading) -> Double {
        if a.full.isEmpty || b.full.isEmpty { return 9 }
        if a.full == b.full { return 0 }
        if a.fuzzy == b.fuzzy { return 0.15 }
        if a.rhyme == b.rhyme || a.full.hasPrefix(b.full) || b.full.hasPrefix(a.full) { return 0.5 }
        return 1
    }
}
