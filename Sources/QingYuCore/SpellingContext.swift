import Foundation

/// Ephemeral evidence for one recording. Only canonical spellings already in the user's
/// dictionary survive the intersection. Never used to build ASR hints or a rewrite prompt.
public struct SpellingContext: Equatable, Sendable {
    private var ranks: [String: Int] = [:]
    public init() {}
    public var isEmpty: Bool { ranks.isEmpty }
    func rank(_ term: String) -> Int { ranks[term] ?? 0 }

    public init(entries: [LexiconEntry], preceding: String, title: String = "", visible: String = "") {
        // Tokenize each surface once instead of searching the window once per dictionary entry.
        var matches: [String: Int] = [:]
        func index(_ text: Substring, _ priority: Int) {
            var han: [Character] = []
            var latin = ""
            func endWord() {
                if (5...32).contains(latin.utf8.count) { matches[latin.lowercased()] = priority }
                latin = ""
            }
            for c in text {
                if c.isASCII && (c.isLetter || c.isNumber || c == "_") { latin.append(c) }
                else if !latin.isEmpty { endWord() }
                if let scalar = c.unicodeScalars.first, PinyinHelper.isCJKScalar(scalar) {
                    han.append(c)
                    if han.count == 3 {
                        matches[String(han)] = priority
                        han.removeFirst()
                    }
                } else { han.removeAll(keepingCapacity: true) }
            }
            endWord()
        }
        index(visible.prefix(1536), 1)
        index(title.prefix(128), 2)
        index(preceding.suffix(240), 3)
        guard !matches.isEmpty else { return }
        for entry in entries where entry.enabled && (5...32).contains(entry.term.utf8.count) {
            guard let priority = matches[entry.term.lowercased()] else { continue }
            ranks[entry.term] = priority
        }
    }

    /// A protected name needs both a location in the sentence and matching speech.
    /// Prefer a homophone to a weaker near miss, then use caret > title > visible text.
    /// Two equally supported people are not a reason to guess.
    func nameEdits(in text: String, entries: [LexiconEntry], words: CommonWords,
                   names: [NSRange], taken: inout [NSRange]) -> [TextEditItem] {
        guard !isEmpty, text.utf8.count <= 3072 else { return [] }
        let active = entries.filter { entry in
            entry.enabled && entry.term.utf8.count == 9 && rank(entry.term) > 0 && entry.term.count == 3 &&
            PinyinHelper.isPureCJK(entry.term) && entry.term.first.map(ChineseFormatter.commonSurnames.contains) == true &&
            (entry.category == .peopleBrand || SoundAlike.owned(entry))
        }
        guard !active.isEmpty else { return [] }
        var spans = names.filter { $0.length == 3 }
        if let re = cachedRegex(#"(?<=联系|通知|转交|谢谢|我是)[\p{Han}]{3}"#) {
            spans += re.matches(in: text, range: NSRange(text.startIndex..., in: text)).map(\.range)
        }
        // The recognizer can spell the surname as a non-surname. In that case
        // require a homophone of an actual correction, not just a nearby name.
        if active.contains(where: { rank($0.term) >= 2 && $0.historyAliases?.isEmpty == false }) {
            let alone = text.trimmingCharacters(in: .whitespacesAndNewlines.union(.init(charactersIn: ".,!?。，！？")))
            if alone.count == 3, let r = text.range(of: alone) { spans.append(NSRange(r, in: text)) }
            if let re = cachedRegex(#"(?<=[给请让找由是叫问])[\p{Han}]{3}"#) {
                for m in re.matches(in: text, range: NSRange(text.startIndex..., in: text)) {
                    if let r = Range(m.range, in: text), !ChineseFormatter.commonSurnames.contains(text[r.lowerBound]) {
                        spans.append(m.range)
                    }
                }
            }
        }
        var result: [TextEditItem] = []
        for span in spans where !taken.contains(where: { NSIntersectionRange($0, span).length > 0 }) {
            guard let range = Range(span, in: text) else { continue }
            let heard = String(text[range])
            guard heard.count == 3, PinyinHelper.isPureCJK(heard),
                  let first = heard.first, !words.contains(heard),
                  !ChineseFormatter.personTitles.contains(String(heard.dropFirst())),
                  !(heard.last == "者" && words.contains(String(heard.prefix(2)))),
                  !entries.contains(where: { $0.enabled && ($0.term == heard || $0.aliases.contains(heard)
                       || $0.heardAs?.contains(heard) == true) }) else { continue }
            let surname = ChineseFormatter.commonSurnames.contains(first)
            let sounds = SoundAlike.syllables(heard)
            guard sounds.count == 3, sounds.allSatisfy({ !$0.isEmpty }) else { continue }
            var best: LexiconEntry?
            var top = 0
            for entry in active {
                let priority = rank(entry.term)
                let target = SoundAlike.syllables(entry.term)
                guard target.count == 3, entry.rejectedAliases?.contains(heard) != true else { continue }
                if surname {
                    guard sounds[0] == target[0], sounds[2] == target[2] else { continue }
                } else {
                    guard priority >= 2, entry.historyAliases?.contains(where: {
                        SoundAlike.oneHomophone(heard, $0) && entry.aliases.contains($0)
                            && SoundAlike.plausible($0, entry.term)
                    }) == true else { continue }
                }
                guard ChineseFormatter.numberOrNegationRisk(from: heard, to: entry.term) == nil else { continue }
                let exact = !surname || sounds[1] == target[1]
                // A new middle syllable is evidence only with an already taught name,
                // a homophonous *misspelled* surname and the exact final character.
                // Leave people with the same written surname and a different given name alone.
                if !exact {
                    guard priority >= 2, heard.first != entry.term.first, heard.last == entry.term.last,
                          sounds[1].hasSuffix("n"), target[1].hasSuffix("n"),
                          entry.historyAliases?.contains(where: entry.aliases.contains) == true else { continue }
                }
                let score = priority + (exact ? 3 : 0)
                if score > top { top = score; best = entry }
                else if score == top { best = nil }
            }
            // A sentence contrasting two names must not collapse into two copies of one.
            if let best, !text.contains(best.term) {
                result.append(SoundAlike.edit(heard, best, [span]))
            }
            if top > 0 { taken.append(span) }
        }
        return result
    }
}
