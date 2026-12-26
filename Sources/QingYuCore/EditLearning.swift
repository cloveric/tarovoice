import Foundation

/// One word the owner replaced after it was typed for them.
public struct EditPair: Hashable, Sendable {
    public let from: String
    public let to: String
    /// False when `from` is an ordinary word or phrase. Then a second, equal correction is needed.
    public let certain: Bool
    /// The owner changed a lexicon word back: `from` is the term, `to` what they had really said.
    public let reverts: Bool
    /// `from` is a word of its own, so it can only be corrected where the sentence calls for it.
    public let ordinary: Bool
    /// The model saw nothing worth remembering.
    public let declined: Bool
    /// The user corrected a previous learned substitution of this very source.
    public internal(set) var replacing: String?

    public init(from: String, to: String, certain: Bool, reverts: Bool = false, ordinary: Bool = false, declined: Bool = false) {
        (self.from, self.to, self.certain, self.reverts) = (from, to, certain, reverts)
        (self.ordinary, self.declined) = (ordinary, declined)
    }
}

/// Reads corrections out of “what was typed” and “what the owner left in the field”.
/// Rewording, numbers, negations and grammar are not misheard words and are ignored.
public enum EditLearning {
    private struct Hunk {
        var old: String
        var new: String
        var left: String
        var right: String
    }

    /// `withModel`: a polish model reads every sentence, so ordinary words that were meant as a name are worth knowing.
    public static func pairs(before: String, after: String, raw: String? = nil,
                             entries: [LexiconEntry], words: CommonWords, withModel: Bool = false) -> [EditPair] {
        if let raw, let repair = repair(before: before, after: after, raw: raw, entries: entries) { return [repair] }
        var found = extract(before, after, entries, words)
            .filter { pair in
                withModel || !pair.ordinary || !PinyinHelper.isPureCJK(pair.from) || entries.contains { $0.term == pair.to }
            }
        // An earlier settle can have learned A → B while the user is still
        // editing A in the very same field. Their last edit of A wins.
        if raw == before, found.count == 1, let pair = found.first, !pair.reverts, !pair.ordinary,
           let old = entries.first(where: { $0.enabled && $0.historyAliases?.contains(pair.from) == true }),
           old.term.caseInsensitiveCompare(pair.to) != .orderedSame, SoundAlike.plausible(old.term, pair.to) {
            found[0].replacing = old.term
        }
        guard let raw, raw != before, !found.isEmpty else { return found }
        // Polishing may have respelled the same mistake. Remember what recognition itself wrote, too.
        let targets = Set(found.filter { !$0.reverts }.map(\.to))
        return found + extract(raw, after, entries, words).filter { pair in
            !pair.reverts && targets.contains(pair.to)
                && !found.contains { $0.from.caseInsensitiveCompare(pair.from) == .orderedSame }
        }
    }

    /// Match all three versions of a single edit: heard A, inserted B, owner kept C.
    /// Changing B must replace A → B, not teach a chain B → C or reject C as a mishearing.
    static func repair(before: String, after: String, raw: String, entries: [LexiconEntry]) -> EditPair? {
        guard before != after, !raw.isEmpty else { return nil }
        func trim(_ s: String) -> String {
            s.trimmingCharacters(in: .whitespacesAndNewlines.union(CharacterSet(charactersIn: ".,!?。，！？")))
        }
        let typed = trim(before), kept = trim(after), original = trim(raw)
        func compact(_ s: String) -> String { s.lowercased().filter { !$0.isWhitespace } }
        for entry in entries where entry.enabled && entry.historyAliases?.isEmpty == false {
            guard entry.term.count >= 2, let span = typed.range(of: entry.term),
                  let match = ChineseFormatter.makeAliasRegex(entry.term)?.firstMatch(in: typed, range: NSRange(typed.startIndex..., in: typed)),
                  match.range == NSRange(span, in: typed) else { continue }
            let left = typed[..<span.lowerBound], right = typed[span.upperBound...]
            guard kept.hasPrefix(left), kept.hasSuffix(right), kept.count >= left.count + right.count + 2 else { continue }
            let new = String(kept.dropFirst(left.count).dropLast(right.count))
            guard new.count <= 32, new.caseInsensitiveCompare(entry.term) != .orderedSame,
                  new.allSatisfy({ $0.isLetter || $0 == " " }), new.first?.isLetter == true, new.last?.isLetter == true,
                  !risky(entry.term, new), !ChineseFormatter.protectedRanges(typed).contains(where: {
                      NSIntersectionRange($0, NSRange(span, in: typed)).length > 0
                  }) else { continue }
            let aliases = (entry.historyAliases ?? []).filter { alias in
                entry.aliases.contains(alias) && compact(String(left) + alias + String(right)) == compact(original)
            }
            guard aliases.count == 1, let alias = aliases.first else { continue }
            if alias.caseInsensitiveCompare(new) == .orderedSame {
                return EditPair(from: entry.term, to: alias, certain: true, reverts: true)
            }
            guard !new.hasPrefix(entry.term), !new.hasSuffix(entry.term), !risky(alias, new),
                  SoundAlike.plausible(entry.term, new) || SoundAlike.plausible(alias, new) else { continue }
            var pair = EditPair(from: alias, to: new, certain: true)
            pair.replacing = entry.term
            return pair
        }
        return nil
    }

    private static let scriptSpace = try! NSRegularExpression(pattern: #"(?<=[\u3400-\u9fff]) +| +(?=[\u3400-\u9fff])"#)

    private static func extract(_ typed: String, _ kept: String, _ entries: [LexiconEntry],
                                _ words: CommonWords) -> [EditPair] {
        // Spaces between scripts are typography. They would only confuse the comparison.
        func plain(_ s: String) -> String {
            scriptSpace.stringByReplacingMatches(in: s, range: NSRange(s.startIndex..., in: s), withTemplate: "")
        }
        let before = plain(typed), after = plain(kept)
        guard before != after, !after.isEmpty else { return [] }
        let hunks = split(before, after, words)
        let changed = hunks.reduce(0) { $0 + TextDiff.tokenize($1.old).count }
        let total = TextDiff.tokenize(before).count
        // A rewritten sentence says nothing about single words.
        guard total <= 5 || changed * 5 <= total * 3 else { return [] }
        var out: [EditPair] = []
        for hunk in hunks {
            guard let pair = judge(hunk, entries, words), !out.contains(where: { $0.from == pair.from }) else { continue }
            out.append(pair)
        }
        return out.count <= 4 ? out : []
    }

    /// Real words, and abbreviations: GUI and MVP mean something even though no dictionary lists them.
    static func ordinary(_ text: String, _ words: CommonWords) -> Bool {
        if words.contains(text) || isAbbreviation(text) { return true }
        let parts = text.split(separator: " ")
        return parts.count > 1 && parts.allSatisfy { $0.allSatisfy(\.isASCII) && words.contains(String($0)) }
            && parts.contains { glue.contains($0.lowercased()) }
    }
    private static func isAbbreviation(_ text: String) -> Bool {
        (2...5).contains(text.count) && text.allSatisfy { $0.isASCII && $0.isUppercase }
    }
    private static let glue: Set<String> = ["a", "an", "the", "or", "and", "to", "of", "in", "on", "up", "at", "is", "it", "i", "my", "we", "for", "with"]

    private static func isLatinWord(_ s: String) -> Bool {
        !s.isEmpty && s.allSatisfy { $0.isASCII && ($0.isLetter || $0.isNumber) }
    }

    private static func split(_ before: String, _ after: String, _ words: CommonWords) -> [Hunk] {
        let parts = TextDiff.diff(from: before, to: after)
        var hunks: [Hunk] = []
        var old = "", new = "", left = ""
        for (i, part) in parts.enumerated() {
            switch part.kind {
            case .deleted: old += part.text
            case .inserted: new += part.text
            case .unchanged:
                // “tro bird” became “Taro Bird”: one name, not two words.
                if part.text == " ", i + 1 < parts.count, !(old + new).isEmpty, joins(old, new, parts[(i + 1)...], words) {
                    old += " "
                    new += " "
                    continue
                }
                if joinsChineseWord(old, new, part.text, parts[(i + 1)...]) {
                    old += part.text
                    new += part.text
                    continue
                }
                if !old.isEmpty || !new.isEmpty {
                    hunks.append(Hunk(old: old, new: new, left: left, right: part.text))
                }
                (old, new, left) = ("", "", part.text)
            }
        }
        if !old.isEmpty || !new.isEmpty { hunks.append(Hunk(old: old, new: new, left: left, right: "")) }
        return hunks
    }

    // A correctly heard middle character can split one word into two changes.
    // In a history edit, join only a complete, phonetically plausible three-character
    // correction. Keep ordinary editing and independent phrase edits separate.
    static func joinsChineseWord(_ old: String, _ new: String, _ middle: String,
                                 _ rest: ArraySlice<DiffSegment>, history: Bool = false) -> Bool {
        guard middle.count == 1, PinyinHelper.isPureCJK(middle), !particles.contains(middle.first!),
              sameLengthChinese(old, new) else { return false }
        let next = rest.prefix { $0.kind != .unchanged }
        let a = next.filter { $0.kind == .deleted }.map(\.text).joined()
        let b = next.filter { $0.kind == .inserted }.map(\.text).joined()
        guard sameLengthChinese(a, b), old.count + a.count < 6 else { return false }
        guard history else { return true }
        guard old.count == 1, a.count == 1 else { return false }
        let from = old + middle + a, to = new + middle + b
        return !risky(from, to) && SoundAlike.plausible(from, to)
    }

    private static func sameLengthChinese(_ a: String, _ b: String) -> Bool {
        a.count == b.count && PinyinHelper.isPureCJK(a) && PinyinHelper.isPureCJK(b)
    }

    private static func joins(_ old: String, _ new: String, _ rest: ArraySlice<DiffSegment>, _ words: CommonWords) -> Bool {
        let changes = rest.prefix { $0.kind != .unchanged }
        let nextOld = changes.filter { $0.kind == .deleted }.map(\.text).joined()
        let nextNew = changes.filter { $0.kind == .inserted }.map(\.text).joined()
        func latin(_ s: String) -> Bool { s.isEmpty || s.last.map { isLatinWord(String($0)) } == true }
        guard latin(old), latin(new), (nextOld + nextNew).contains(where: { isLatinWord(String($0)) }) else { return false }
        /// A mistake that was corrected on its own.
        func complete(_ a: String, _ b: String) -> Bool {
            isLatinWord(a) && isLatinWord(b) && !words.contains(a) && SoundAlike.plausible(a, b)
        }
        return !(complete(old, new) && complete(nextOld, nextNew))
    }

    private static let edges = CharacterSet.whitespacesAndNewlines.union(.punctuationCharacters).union(.symbols)

    private static func judge(_ hunk: Hunk, _ entries: [LexiconEntry], _ words: CommonWords) -> EditPair? {
        var old = hunk.old.trimmingCharacters(in: edges), new = hunk.new.trimmingCharacters(in: edges)
        guard !old.isEmpty, !new.isEmpty, old != new else { return nil }
        let pure = (old + new).allSatisfy { $0.isLetter || $0.isNumber || " -.'".contains($0) }
        if !pure || max(old.count, new.count) > 32 || !PinyinHelper.isPureCJK(old) && !SoundAlike.plausible(old, new) {
            // The owner corrected a name and went on typing. Compare the names alone.
            let best = latinRuns(old).flatMap { a in latinRuns(new).map { (a, $0) } }
                .min { SoundAlike.distance(SoundAlike.letters($0.0), SoundAlike.letters($0.1))
                    < SoundAlike.distance(SoundAlike.letters($1.0), SoundAlike.letters($1.1)) }
            if let best, best.0 != best.1, best != (old, new) { (old, new) = best } else if !pure { return nil }
        }
        guard old.count <= 32, new.count <= 32 else { return nil }
        let chinese = PinyinHelper.isPureCJK(old) && PinyinHelper.isPureCJK(new)
        // Punctuation next to a Chinese change separates it from the neighbouring words.
        let left = chinese && hunk.old.hasPrefix(old) && hunk.new.hasPrefix(new) ? hunk.left : ""
        let right = chinese && hunk.old.hasSuffix(old) && hunk.new.hasSuffix(new) ? hunk.right : ""
        return chinese ? chinesePair(old, new, left: left, right: right, entries, words)
            : latinPair(old, new, hunk, entries, words)
    }

    private static let latinRun = try! NSRegularExpression(pattern: #"[A-Za-z0-9]+(?:[ .'-][A-Za-z0-9]+)*"#)
    private static func latinRuns(_ s: String) -> [String] {
        latinRun.matches(in: s, range: NSRange(s.startIndex..., in: s)).prefix(8).map { (s as NSString).substring(with: $0.range) }
    }

    // MARK: - Names written with Latin letters, and changes between scripts

    private static func latinPair(_ oldText: String, _ newText: String, _ hunk: Hunk,
                                  _ entries: [LexiconEntry], _ words: CommonWords) -> EditPair? {
        var old = oldText, new = newText
        if let entry = entries.first(where: { $0.term.caseInsensitiveCompare(old) == .orderedSame }),
           SoundAlike.letters(old) != SoundAlike.letters(new) || PinyinHelper.containsCJK(new) {
            // The old word is one we know, so it was not misheard letters. Did we put it there?
            let ours = entry.aliases.contains { $0.caseInsensitiveCompare(new) == .orderedSame }
                || SoundAlike.distance(SoundAlike.letters(old), SoundAlike.letters(new)) <= 0.3
            let other = entries.contains { $0.term.caseInsensitiveCompare(new) == .orderedSame }
            return ours && !other ? EditPair(from: entry.term, to: new, certain: true, reverts: true) : nil
        }
        // “Taro Bert” to “Taro Bird”: the changed half alone would rewrite every Bert.
        if words.contains(old), new.first?.isUppercase == true, !new.contains(" "), !old.contains(" ") {
            if hunk.left.hasSuffix(" "), let word = hunk.left.split(separator: " ").last.map(String.init),
               isLatinWord(word), word.first?.isUppercase == true, hunk.left.dropLast().hasSuffix(word) {
                old = word + " " + old
                new = word + " " + new
            } else if hunk.right.hasPrefix(" "), let word = hunk.right.split(separator: " ").first.map(String.init),
                      isLatinWord(word), word.first?.isUppercase == true, hunk.right.dropFirst().hasPrefix(word) {
                old += " " + word
                new += " " + word
            }
        }
        let a = SoundAlike.letters(old), b = SoundAlike.letters(new)
        let oldParts = old.split(separator: " ").map(String.init), newParts = new.split(separator: " ").map(String.init)
        guard oldParts.count <= 4, newParts.count <= 3, old.contains(where: \.isLetter), new.contains(where: \.isLetter),
              !onlyDigitsDiffer(old, new) else { return nil }
        let crosses = PinyinHelper.containsCJK(old) || PinyinHelper.containsCJK(new)
        guard crosses || min(a.count, b.count) >= 3 else { return nil }
        // Digits inside a name were misheard letters (“xas2”). Everything else about numbers is off limits.
        if !old.contains(where: \.isNumber), !new.contains(where: \.isNumber),
           ChineseFormatter.numberOrNegationRisk(from: old, to: new) != nil { return nil }
        if old.allSatisfy({ $0.isNumber || $0 == "." || $0 == " " }) || new.allSatisfy({ $0.isNumber || $0 == "." || $0 == " " }) { return nil }

        let spelling = !crosses && a == b
        func familiar(_ parts: [String]) -> Bool {
            parts.allSatisfy { part in
                if PinyinHelper.isPureCJK(part) { return words.segments(Array(part)).allSatisfy { $0.count > 1 } }
                return !part.contains(where: \.isNumber) && words.contains(part)
            }
        }
        let named = new.contains(where: \.isUppercase) || PinyinHelper.containsCJK(new)
            || !newParts.allSatisfy { words.kind(of: $0) == .word }
            || entries.contains { $0.term.caseInsensitiveCompare(new) == .orderedSame }
        let nonsense = named && !crosses && !familiar(oldParts)
        guard spelling || SoundAlike.plausible(old, new, nonsense: nonsense) else { return nil }
        if spelling {
            // A capital at the start of a sentence is not a name.
            let camel = new.dropFirst().contains(where: \.isUppercase)
            guard camel || !newParts.allSatisfy({ words.kind(of: $0) == .word }) else { return nil }
            return EditPair(from: old, to: new, certain: camel)
        }
        guard familiar(oldParts) else {
            if PinyinHelper.containsCJK(old), old.count < 3 { return EditPair(from: old, to: new, certain: false) }
            let ordinary = ordinary(old, words)
            return EditPair(from: old, to: new, certain: named && !ordinary, ordinary: ordinary)
        }
        guard named, !isInflection(a, b) else { return nil }
        if oldParts.count == 1, newParts.allSatisfy({ words.kind(of: $0) == .word }),
           !new.dropFirst().contains(where: \.isUppercase), !crosses { return nil }
        let ordinary = ordinary(old, words)
        return EditPair(from: old, to: new, certain: oldParts.count > 1 && !ordinary && !crosses, ordinary: ordinary)
    }

    /// “skills” and “skill”, “Linux” and “LinuxDo”: longer, not misheard.
    private static func isInflection(_ a: [UInt8], _ b: [UInt8]) -> Bool {
        a.starts(with: b) || b.starts(with: a)
    }

    /// V2 to V3 is a new version, not a correction.
    private static func onlyDigitsDiffer(_ a: String, _ b: String) -> Bool {
        func strip(_ s: String) -> String { s.lowercased().filter { !$0.isNumber && !" .-".contains($0) } }
        return (a + b).contains(where: \.isNumber) && strip(a) == strip(b)
    }

    // MARK: - Chinese

    static let particles = Set("的了在是我你他她它这那有个到和跟与就都也还要会能可把被给用对从里去来说看做想让很太不没又再吧吗呢啊呀哦嗯么拿叫找问请将向为以所而且或")
    private static let connectors: Set<String> = [
        "那个", "这个", "我们", "你们", "他们", "一个", "一下", "什么", "怎么", "这样", "那样", "然后", "就是", "可以",
        "没有", "不是", "因为", "所以", "如果", "但是", "或者", "以及", "现在", "已经", "还是", "时候", "里面", "上面", "下面", "之后", "之前",
        "不错", "不好", "不行", "不能", "不要", "一样", "一点", "有点", "还好", "挺好", "很好", "需要", "应该", "可能", "觉得", "知道", "开始",
        "今天", "明天", "昨天", "后天", "上午", "下午", "晚上", "早上", "刚才", "刚刚"
    ]

    /// Whether a rule from earlier would not be learned like this today: 际测试之 was cut out of the middle of a sentence,
    /// 大球不错 took a remark along, and GUI means something else to most people.
    static func looksOdd(_ alias: String, _ term: String, _ words: CommonWords) -> Bool {
        guard PinyinHelper.isPureCJK(alias), PinyinHelper.isPureCJK(term), alias.count == term.count else {
            return isAbbreviation(alias) || words.contains(alias) && !SoundAlike.plausible(alias, term)
        }
        if words.contains(alias) { return !SoundAlike.plausible(alias, term) }
        return alias.count > 2 && !extract(alias, term, [], words).contains { $0.from == alias }
    }

    /// The whole words around a change that the owner made in the history. Nil when it is no misheard word.
    static func phrase(_ old: String, _ new: String, left: String, right: String) -> (from: String, to: String)? {
        guard let words = CommonWords.shared else { return nil }
        // A surname edited in front of an unchanged given name: the following
        // word (e.g. 负责) belongs to the sentence, never to the learned name.
        if old.count == 1, new.count == 1, let first = new.first, ChineseFormatter.commonSurnames.contains(first),
           left.last.map({ $0.isWhitespace || $0.isPunctuation || "给请让找由是叫问和跟".contains($0) }) ?? true
                || left.hasSuffix("联系") || left.hasSuffix("通知") {
            let suffix = String(right.prefix(2))
            let following = String(right.dropFirst(2).prefix(2))
            let from = old + suffix, to = new + suffix
            if suffix.count == 2, PinyinHelper.isPureCJK(suffix), !words.contains(suffix),
               !ChineseFormatter.personTitles.contains(suffix), !words.contains(from), !words.contains(to),
               words.contains(following), !risky(from, to) { return (from, to) }
        }
        guard let pair = chinesePair(old, new, left: left, right: right, [], words), !pair.ordinary else { return nil }
        return (pair.from, pair.to)
    }

    /// A complete one-character homophone correction cannot be a truncated suffix.
    static func completeNameChange(_ pair: EditPair) -> Bool {
        !pair.ordinary && pair.from.first == pair.to.first
            && pair.to.first.map(ChineseFormatter.commonSurnames.contains) == true
            && SoundAlike.oneHomophone(pair.from, pair.to)
    }

    private static func chinesePair(_ old: String, _ new: String, left: String, right: String,
                                    _ entries: [LexiconEntry], _ words: CommonWords) -> EditPair? {
        guard old.count == new.count, old.count <= 6 else { return nil }
        func cjk(_ c: Character) -> Bool { PinyinHelper.isPureCJK(String(c)) }
        let head = Array(left.reversed().prefix(6).prefix(while: cjk).reversed())
        let tail = Array(right.prefix(6).prefix(while: cjk))
        let before = head + Array(old) + tail, after = head + Array(new) + tail
        let hunk = head.count..<head.count + old.count

        /// A lexicon term that contains the whole change.
        func term(in text: [Character]) -> (LexiconEntry, Range<Int>)? {
            for entry in entries where entry.enabled && entry.term.count >= max(2, old.count) && PinyinHelper.isPureCJK(entry.term) {
                let want = Array(entry.term)
                guard want.count <= text.count else { continue }
                for start in max(0, hunk.upperBound - want.count)...max(0, min(hunk.lowerBound, text.count - want.count))
                where start + want.count >= hunk.upperBound && Array(text[start..<start + want.count]) == want {
                    return (entry, start..<start + want.count)
                }
            }
            return nil
        }
        if let (entry, range) = term(in: before), term(in: after) == nil {
            let heard = String(after[range])
            let ours = entry.aliases.contains(heard) || (range.count >= 3 && SoundAlike.plausible(heard, entry.term))
            return ours ? EditPair(from: entry.term, to: heard, certain: true, reverts: true) : nil
        }
        if let (entry, range) = term(in: after) {
            let heard = String(before[range])
            guard SoundAlike.plausible(heard, entry.term), !risky(heard, entry.term) else { return nil }
            let ordinary = words.contains(heard)
            return EditPair(from: heard, to: entry.term, certain: heard.count >= 3 && !ordinary, ordinary: ordinary)
        }

        // A standalone name may split as an ordinary two-character word
        // and a final character that the user didn't have to change.
        if before.count == 3, hunk.count == 2, hunk.lowerBound == 0,
           words.contains(old), !particles.contains(before[2]),
           ChineseFormatter.commonSurnames.contains(before[0]), ChineseFormatter.commonSurnames.contains(after[0]),
           !words.contains(String(before)), !words.contains(String(after)),
           !words.contains(new), SoundAlike.plausible(String(before), String(after)),
           !risky(String(before), String(after)) {
            return EditPair(from: String(before), to: String(after), certain: true)
        }

        let segments = words.segments(before)
        var span = hunk
        for s in segments where s.overlaps(hunk) {
            span = min(span.lowerBound, s.lowerBound)..<max(span.upperBound, s.upperBound)
        }
        func ends(at i: Int) -> Range<Int>? { segments.first { $0.upperBound == i } }
        func starts(at i: Int) -> Range<Int>? { segments.first { $0.lowerBound == i } }
        // Characters outside every dictionary word are probably part of the same unknown name.
        let isWord = words.contains(String(before[span]))
        while !isWord, span.count < 4, let s = ends(at: span.lowerBound), s.count == 1, !particles.contains(before[s.lowerBound]) {
            span = s.lowerBound..<span.upperBound
        }
        while !isWord, span.count < 4, let s = starts(at: span.upperBound), s.count == 1, !particles.contains(before[s.lowerBound]) {
            span = span.lowerBound..<s.upperBound
        }
        // 商会 is a real word. 商会大师 is not, so the correction needs its neighbour.
        if words.contains(String(before[span])) || span.count == 1 {
            func usable(_ s: Range<Int>?) -> Range<Int>? {
                guard let s, s.count > 1, !connectors.contains(String(before[s])) else { return nil }
                return s
            }
            if let s = usable(starts(at: span.upperBound)) {
                span = span.lowerBound..<s.upperBound
            } else if let s = usable(ends(at: span.lowerBound)) {
                span = s.lowerBound..<span.upperBound
            }
        }
        let from = String(before[span]), to = String(after[span])
        let fromParts = words.segments(Array(from)), toParts = words.segments(Array(to))
        // Both are ordinary words: a homophone chosen wrongly here, right somewhere else.
        guard from.count >= 2, !toParts.allSatisfy({ $0.count > 1 }),
              SoundAlike.plausible(from, to), !risky(from, to) else { return nil }
        return EditPair(from: from, to: to, certain: from.count >= 3 && !fromParts.allSatisfy { $0.count > 1 },
                        ordinary: words.contains(from))
    }

    private static func risky(_ a: String, _ b: String) -> Bool {
        ChineseFormatter.numberOrNegationRisk(from: a, to: b) != nil
    }
}

// MARK: - Following the typed text inside a field

/// Keeps track of the stretch of text we typed while the owner edits around and inside it.
/// The rest of the field is held in memory only to follow positions. It is never compared, stored or sent.
public struct EditTracker: Sendable {
    public struct Result: Equatable, Sendable {
        public let typed: String
        public let raw: String
        public let kept: String
        /// The last keystroke came right before the field was cleared, so a letter may be missing.
        public let hasty: Bool
    }

    private struct Region {
        var typed: [UInt16]
        var raw: String
        var range: Range<Int>
        var settled: [UInt16]
        var replacingTail = false
    }

    private var value: [UInt16] = []
    private var regions: [Region] = []
    public private(set) var changedAt: TimeInterval = 0

    public init() {}

    public var isEmpty: Bool { regions.isEmpty }

    private static func units(_ text: String) -> [UInt16] {
        text.utf16.map { $0 == 0xA0 ? 32 : $0 == 13 || $0 == 0x2028 ? 10 : $0 }
    }

    private static func string(_ units: ArraySlice<UInt16>) -> String { String(decoding: units, as: UTF16.self) }

    /// Finds freshly pasted text in the current value. The caret sits right behind it.
    public mutating func adopt(_ text: String, raw: String, caret: Int?) -> Bool {
        let want = Self.units(text.trimmingCharacters(in: .whitespacesAndNewlines))
        guard !want.isEmpty, value.count >= want.count else { return false }
        // A correction and this text may have arrived between two looks. What sits right before the caret is ours,
        // so an earlier stretch that seems to reach into it ends where it begins.
        if let caret, caret <= value.count, caret >= want.count, value[caret - want.count..<caret].elementsEqual(want) {
            let start = caret - want.count
            // Dictated again over an earlier text. That was no correction, and the stretch is this text now.
            regions.removeAll { (start..<caret).contains($0.range.lowerBound) && !value[$0.range].elementsEqual($0.settled) }
            for i in regions.indices where regions[i].range.contains(start) && regions[i].range.lowerBound < start {
                regions[i].range = regions[i].range.lowerBound..<start
            }
        }
        func matches(_ start: Int) -> Bool {
            start >= 0 && start + want.count <= value.count && value[start..<start + want.count].elementsEqual(want)
                && !regions.contains { $0.range.overlaps(start..<start + want.count) }
        }
        var start: Int?
        if let caret, let hit = (0...2).map({ caret - want.count - $0 }).first(where: matches) {
            start = hit
        } else {
            let hits = (0...(value.count - want.count)).filter { value[$0] == want[0] && matches($0) }
            if hits.count == 1 { start = hits[0] }
        }
        guard let start else { return false }
        regions.append(Region(typed: want, raw: raw, range: start..<start + want.count, settled: want))
        return true
    }

    /// Follows one change of the field. Returns the text that was there just before it was sent or cleared.
    public mutating func update(_ text: String, at now: TimeInterval) -> [Result] {
        let next = Self.units(text)
        guard next != value else { return [] }
        let hasty = now - changedAt < 0.3
        var a = 0
        while a < value.count, a < next.count, value[a] == next[a] { a += 1 }
        var tail = 0
        while tail < value.count - a, tail < next.count - a, value[value.count - 1 - tail] == next[next.count - 1 - tail] { tail += 1 }
        let b = value.count - tail, c = next.count - tail
        var gone: [Result] = []
        regions = regions.compactMap { region in
            var region = region
            let s = region.range.lowerBound, e = region.range.upperBound
            let continuing = region.replacingTail
            region.replacingTail = false
            if b <= s {
                region.range = s + c - b..<e + c - b
            } else if a == e, b == e, c > a, continuing,
                      next[a..<c].allSatisfy({ (65...90).contains($0) || (97...122).contains($0) })
                        || (c - s <= region.typed.count && PinyinHelper.isPureCJK(Self.string(next[a..<c]))
                            && PinyinHelper.isPureCJK(Self.string(region.typed[(e - s)..<(c - s)]))) {
                // Follow a retyped suffix. IMEs can commit a Chinese name in parts.
                // Stop at the original Han span so the next sentence stays outside.
                region.range = s..<c
                region.replacingTail = true
            } else if a < e {
                region.replacingTail = b == e && c < b
                let start = min(a, s), end = b > e ? c : e + c - b
                // Cleared, or replaced as a whole by something unrelated.
                if (a <= s && b >= e && (c == a || a < s || b > e)) || end <= start {
                    if let result = result(region, hasty: hasty) { gone.append(result) }
                    return nil
                }
                // Replaced in one go. A chat box does that when the message was sent and its hint is shown again.
                if a == s, b == e, let result = result(region, hasty: hasty) {
                    gone.append(result)
                    region.settled = Array(value[s..<e])
                }
                region.range = start..<end
                // Two places changed between two looks. Our text still ends where its last characters are.
                if b > e, let tail = anchor(value[max(s, a, e - 6)..<e], in: next[a..<c]) { region.range = start..<tail.upperBound }
                if a < s, let head = anchor(value[s..<min(e, b, s + 6)], in: next[a..<c]) { region.range = head.lowerBound..<region.range.upperBound }
                if region.range.isEmpty { return nil }
            }
            return region
        }
        value = next
        changedAt = now
        return gone
    }

    /// The only place where these characters occur, trying fewer of them when the edge itself was edited.
    private func anchor(_ edge: ArraySlice<UInt16>, in text: ArraySlice<UInt16>) -> Range<Int>? {
        guard edge.count >= 2, text.count >= edge.count else { return nil }
        let hits = (text.startIndex...(text.endIndex - edge.count)).filter { text[$0..<$0 + edge.count].elementsEqual(edge) }
        return hits.count == 1 ? hits[0]..<hits[0] + edge.count : nil
    }

    private func result(_ region: Region, hasty: Bool) -> Result? {
        let kept = value[region.range]
        guard !kept.elementsEqual(region.settled) else { return nil }
        return Result(typed: Self.string(region.typed[...]), raw: region.raw, kept: Self.string(kept), hasty: hasty)
    }

    /// What has changed since the last call. The regions stay in place.
    public mutating func settle(at now: TimeInterval) -> [Result] {
        var out: [Result] = []
        for i in regions.indices {
            regions[i].replacingTail = false
            guard let result = result(regions[i], hasty: now - changedAt < 0.3) else { continue }
            out.append(result)
            regions[i].settled = Array(value[regions[i].range])
        }
        return out
    }
}
