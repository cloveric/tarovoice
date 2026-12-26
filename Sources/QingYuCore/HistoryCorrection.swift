import Foundation

/// An explicit phrase pair, never an entire history entry or a global CJK character mapping.
public struct HistoryCorrection: Hashable, Sendable {
    public let from: String
    public let to: String

    public func appearsInTranscript(_ text: String) -> Bool {
        ChineseFormatter.makeAliasRegex(from)?.firstMatch(in: text, range: NSRange(text.startIndex..., in: text)) != nil
    }

    // An unchanged space can separate two halves of a single replacement in
    // the display diff ("Linux 度..." -> "LinuxDo ..."). Never learn the stem.
    private static func isBrand(_ old: String, _ new: String) -> Bool {
        guard (2...32).contains(new.count), new.allSatisfy({ $0.isASCII && $0.isLetter }),
              old.count <= 48 else { return false }
        let compact = old.filter { !" .-·".contains($0) }
        if compact.lowercased() == new.lowercased() { return true }
        let stem = compact.prefix { $0.isASCII && $0.isLetter }
        let suffix = String(compact.dropFirst(stem.count))
        return stem.count >= 2 && stem.count < new.count && new.lowercased().hasPrefix(stem.lowercased())
            && (1...4).contains(suffix.count) && PinyinHelper.isPureCJK(suffix)
            && ChineseFormatter.numberOrNegationRisk(from: old, to: new) == nil
    }

    public static func review(_ record: HistoryRecord, draft: String, entries: [LexiconEntry],
                              learned: [LearnedCorrection] = []) -> [Self] {
        let replay = record.revisedText != nil && draft == record.displayText
        let before = replay ? record.finalText : record.displayText
        if let repair = EditLearning.repair(before: before, after: draft, raw: record.rawText, entries: entries) {
            return [Self(from: repair.from, to: repair.to)]
        }
        var pairs = suggestions(before, draft)
        // Show the ASR spelling too when polishing changed the same word.
        if !pairs.isEmpty && record.rawText != before {
            let targets = Set(pairs.map(\.to))
            for pair in suggestions(record.rawText, draft) where targets.contains(pair.to) && !pairs.contains(pair) {
                // Polishing may have expanded just a stem. Learning it would
                // turn every occurrence of Linux into LinuxDo.
                if pair.to.lowercased().hasPrefix(pair.from.lowercased()), pair.from.count < pair.to.count { continue }
                if !pairs.contains(where: { $0.from.lowercased() == pair.from.lowercased() }) { pairs.append(pair) }
            }
        }
        if replay {
            // A complete alias can coexist with a longer, obsolete fragment that wins at
            // insertion time. Keep the correction available until the fragments are gone.
            pairs.removeAll { pair in
                let known = entries.contains { $0.term == pair.to &&
                    $0.historyAliases?.contains(where: { $0.lowercased() == pair.from.lowercased() }) == true }
                return known && pair.fragmentIDs(of: record, draft: draft, entries: entries, learned: learned).isEmpty
            }
        }
        return pairs
    }

    public static func suggestions(_ before: String, _ after: String) -> [Self] {
        var left = "", removed = "", added = ""
        var joined = false
        var pairs: [Self] = []
        func flush(_ right: String) {
            defer { left = right; removed = ""; added = ""; joined = false }
            guard !removed.isEmpty, !added.isEmpty else { return }
            func latin(_ s: String) -> Bool {
                (2...32).contains(s.count) && s.allSatisfy { $0.isASCII && $0.isLetter }
            }
            var old = removed.trimmingCharacters(in: .whitespaces)
            var new = added.trimmingCharacters(in: .whitespaces)
            guard !old.isEmpty, !new.isEmpty, old != new else { return }
            if joined {
                let pair = Self(from: old, to: new)
                if !pairs.contains(pair) { pairs.append(pair) }
                return
            }
            if PinyinHelper.isPureCJK(old) && PinyinHelper.isPureCJK(new) {
                guard max(old.count, new.count) <= 4 else { return }
                // A short CJK suffix immediately after an English name belongs
                // to that name. Don't capture a following verb as part of it.
                let latinStem = String(left.trimmingCharacters(in: .whitespaces).reversed()
                    .prefix { $0.isASCII && $0.isLetter }.reversed())
                if latin(latinStem), min(old.count, new.count) == 1 && old.count != new.count {
                    let pair = Self(from: latinStem + " " + old, to: latinStem + " " + new)
                    if !pairs.contains(pair) { pairs.append(pair) }
                    return
                }
                if let phrase = EditLearning.phrase(old, new, left: left, right: right) {
                    let pair = Self(from: phrase.from, to: phrase.to)
                    if !pairs.contains(pair) { pairs.append(pair) }
                    return
                }
                // Prefer a shared suffix (时→实 + 机测试). For a change inside a
                // phrase, take the remaining characters on the left (时 + 机 + 测试).
                let room = max(0, 4 - min(old.count, new.count))
                let following = String(right.unicodeScalars.prefix(4).prefix(while: PinyinHelper.isCJKScalar))
                // Avoid taking the start of a trailing particle or modifier (…测试一下).
                let tail = following.dropFirst(2)
                let endsWord = tail.hasPrefix("一下") || tail.first.map { "了的着过吧吗呢啊呀在和就都要也再".contains($0) } == true
                var suffixSize = room
                if endsWord && room == 3 && left.unicodeScalars.last.map(PinyinHelper.isCJKScalar) == true {
                    suffixSize = 2
                } else if room == 2 && following.count == 3 && !endsWord {
                    suffixSize = 3
                }
                let suffix = String(following.prefix(suffixSize))
                // Stop at common verbs instead of learning fragments such as 天做时机.
                let leftRoom = suffix.count == 1 ? 0 : max(0, room - suffix.count)
                let prefix = String(left.reversed().prefix(leftRoom).prefix {
                    PinyinHelper.isPureCJK(String($0)) && !"在做请把用是了的要再和".contains($0)
                }.reversed())
                old = prefix + old + suffix
                new = prefix + new + suffix
                guard min(old.count, new.count) >= 2, !prefix.isEmpty || !suffix.isEmpty || max(old.count, new.count) <= 2 else { return }
            } else if !(latin(old) && latin(new)) && !isBrand(old, new) { return }
            let pair = Self(from: old, to: new)
            if !pairs.contains(pair) { pairs.append(pair) }
        }
        let parts = TextDiff.diff(from: before, to: after)
        if before.split(whereSeparator: \.isWhitespace).count > 1 && !isBrand(before, after) &&
            !parts.contains(where: { $0.kind == .unchanged && $0.text.contains(where: \.isLetter) }) { return [] }
        for (i, part) in parts.enumerated() {
            switch part.kind {
            case .unchanged:
                if EditLearning.joinsChineseWord(removed, added, part.text, parts[(i + 1)...], history: true) {
                    removed += part.text
                    added += part.text
                    joined = true
                    continue
                }
                if !removed.isEmpty || !added.isEmpty, part.text.allSatisfy({ " .-·".contains($0) }),
                   i + 1 < parts.count {
                    let next = parts[i+1]
                    let single = i + 2 == parts.count || parts[i+2].kind == .unchanged
                    if (single || removed.isEmpty || added.isEmpty),
                       (removed + added + next.text).contains(where: { $0.isASCII && $0.isLetter }) {
                        removed += part.text
                        added += part.text
                        continue
                    }
                }
                flush(part.text)
            case .deleted: removed += part.text
            case .inserted: added += part.text
            }
        }
        flush("")
        return pairs.filter { pair in
            !pairs.contains { $0.from.lowercased() == pair.from.lowercased() && $0.to != pair.to }
        }
    }

    /// Earlier versions split one name at its unchanged middle character, even
    /// learning the preceding verb as part of the first half. A longer fragment
    /// would then beat the full name. Only consolidate on an explicit re-save of
    /// that exact revision. Leave independent, edited and automatic rules alone.
    func fragmentIDs(of record: HistoryRecord, draft: String, entries: [LexiconEntry],
                     learned: [LearnedCorrection]) -> Set<UUID> {
        guard record.revisedText == draft, from.count == 3, to.count == 3,
              PinyinHelper.isPureCJK(from), PinyinHelper.isPureCJK(to),
              from.first != to.first, from.last != to.last,
              from.dropFirst().first == to.dropFirst().first,
              entries.contains(where: { $0.term == to && $0.enabled && $0.aliases.contains(from) &&
                  $0.historyAliases?.contains(from) == true && $0.rejectedAliases?.contains(from) != true }) else { return [] }
        func unmodified(_ e: LexiconEntry) -> Bool {
            e.enabled && !e.pinned && e.category == .custom && e.note.isEmpty &&
                e.aliases.count == 1 && e.historyAliases == e.aliases &&
                e.rejectedAliases?.isEmpty != false && e.heardAs?.isEmpty != false &&
                !learned.contains { $0.entryID == e.id || ($0.to == e.term && e.aliases.contains($0.from)) }
        }
        let suffix = entries.filter { $0.term == to.suffix(2) && $0.aliases.first == String(from.suffix(2)) && unmodified($0) }
        guard suffix.count == 1 else { return [] }
        let prefix = entries.filter { entry in
            guard let alias = entry.aliases.first, (2...4).contains(alias.count),
                  alias.hasSuffix(from.prefix(2)), unmodified(entry) else { return false }
            let left = String(alias.dropLast(2))
            return entry.term == left + to.prefix(2)
                && record.finalText.contains(left + from) && draft.contains(left + to)
        }
        guard prefix.count == 1, prefix[0].id != suffix[0].id else { return [] }
        return [prefix[0].id, suffix[0].id]
    }

    /// A learned name can be left with no aliases after undoing its last bad rule.
    /// It can still acquire the spelling the owner consistently types.
    static func canRefine(_ entry: LexiconEntry) -> Bool {
        guard entry.category == .custom else { return false }
        if entry.aliases.isEmpty { return !entry.pinned && entry.note.isEmpty && entry.heardAs?.isEmpty != false }
        return Set(entry.historyAliases ?? []) == Set(entry.aliases)
    }

    func teach(_ entries: inout [LexiconEntry]) -> Bool {
        let key = from.lowercased(), target = to.lowercased()
        for entry in entries where entry.term.lowercased() != target {
            if entry.term.lowercased() == key || entry.aliases.contains(where: {
                $0.lowercased() == key || $0.lowercased() == target
            }) { return false }
        }
        if let i = entries.firstIndex(where: { $0.term.lowercased() == target }) {
            guard entries[i].enabled else { return false }
            var renamed = false
            if entries[i].term != to {
                // A later correction can refine capitalization of a learned name.
                // Keep the spelling of manually curated entries.
                guard Self.canRefine(entries[i]) else { return false }
                entries[i].term = to
                entries[i].aliases.removeAll { $0 == to }
                entries[i].historyAliases?.removeAll { $0 == to }
                renamed = true
            }
            let alias = entries[i].aliases.first { $0.lowercased() == key } ?? from
            if entries[i].historyAliases?.contains(alias) == true || alias == to { return renamed }
            if !entries[i].aliases.contains(alias) { entries[i].aliases.append(alias) }
            entries[i].historyAliases = (entries[i].historyAliases ?? []) + [alias]
        } else {
            var entry = LexiconEntry(term: to, category: .custom, aliases: [from])
            entry.historyAliases = [from]
            entries.insert(entry, at: 0)
        }
        return true
    }
}
