import Foundation

extension ChineseFormatter {
    static func isKana(_ scalar: UnicodeScalar) -> Bool {
        switch scalar.value {
        case 0x3041...0x3096, 0x30A1...0x30FA, 0xFF66...0xFF9D: return true
        default: return false
        }
    }

    // Compare the scripts of the actual texts, independent of the UI locale.
    // Leave ordinary changes to individual terms in mixed speech alone.
    static func languageReviewNote(from input: String, to output: String, instruction: String) -> String? {
        func counts(_ text: String) -> (han: Int, kana: Int, words: Int, letters: Int) {
            var han = 0, kana = 0, words = 0, letters = 0, run = 0
            for ch in text.unicodeScalars {
                if ch.isASCII && CharacterSet.letters.contains(ch) {
                    letters += 1
                    run += 1
                    if run == 2 { words += 1 }
                } else {
                    run = 0
                    if isKana(ch) { kana += 1 }
                    if PinyinHelper.isCJKScalar(ch) { han += 1 }
                }
            }
            return (han, kana, words, letters)
        }
        let a = counts(input), b = counts(output)
        let addedCJK = b.han + b.kana >= a.han + a.kana + 2
        let lostEnglish = (a.letters >= 6 && b.letters * 2 < a.letters && addedCJK)
            || (a.han + a.kana == 0 && a.letters >= 2 && b.letters == 0 && b.han + b.kana > 0)
        let lostJapanese = a.kana >= 3 && b.kana == 0 && (b.han >= 2 || b.words >= 1)
        let lostChinese = a.han >= 2 && a.kana == 0
            && (b.kana >= 3 || (b.words >= a.words + 2 && b.han * 2 < a.han)
                || (a.letters == 0 && b.han == 0 && b.letters >= 2)) // “好的” became “OK”
        guard lostEnglish || lostJapanese || lostChinese else { return nil }
        return requestsTranslation(instruction) ? nil : uiText("润色改变了原语种，已保留为候选")
    }

    // Only inspect the custom setting. A separate exception ("don't translate
    // names") must not cancel a preceding request to translate the sentence.
    private static func requestsTranslation(_ instruction: String) -> Bool {
        let rule = instruction.trimmingCharacters(in: .whitespacesAndNewlines).prefix(200)
            .lowercased().replacingOccurrences(of: "’", with: "'")
        let preserve = ["不", "别", "別", "无需", "無需", "禁止", "勿", "do not", "don't", "never", "no translat",
                        "without translat", "しない", "しなく", "しません", "せず"]
        let translate = ["翻译", "翻譯", "译成", "译为", "譯成", "譯為", "译英", "译中", "译日",
                         "translate", "translation", "翻訳", "に訳", "英訳", "和訳"]
        return rule.split(whereSeparator: { "，,。.!！?？;；\n".contains($0) }).contains { clause in
            if preserve.contains(where: { clause.contains($0) }) { return false }
            if translate.contains(where: { clause.contains($0) }) { return true }
            let specifiesOutput = ["输出", "輸出", "改成", "改为", "改為", "转成", "轉成"]
                .contains { clause.contains($0) }
            if specifiesOutput && ["中文", "英文", "日文", "汉语", "漢語", "英语", "英語", "日语", "日語", "日本語"]
                .contains(where: { clause.contains($0) }) { return true }
            return ["in english", "in chinese", "in japanese", "into english", "into chinese", "into japanese",
                    "用英文写", "用中文写", "用日文写", "用英文回复", "用中文回复", "用日文回复",
                    "英語で", "中国語で", "日本語で"].contains { clause.contains($0) }
        }
    }

    /// Counts non-whitespace, non-punctuation characters (Unicode letters & numbers)
    /// used for intuitive auto-polish length thresholds (40 / 60 / 100).
    public static func effectiveCharCount(_ text: String) -> Int {
        var count = 0
        for scalar in text.unicodeScalars {
            if CharacterSet.letters.contains(scalar) || CharacterSet.decimalDigits.contains(scalar) {
                count += 1
            }
        }
        return count
    }

    /// Runs only safe alias replacement (without filler removal, self-correction, or enumeration)
    /// and collects up to `maxTerms` lexicon entries that match (directly, by alias, or by exact/fuzzy pinyin).
    public static func prepareForLLM(
        rawText: String,
        entries: [LexiconEntry],
        settings: AppSettings,
        scene: SceneMode = .general,
        maxTerms: Int = 10,
        includeRelatedTerms: Bool = true
    ) -> (text: String, matchedTerms: [String]) {
        let trimmed = rawText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return ("", []) }

        let codingMode = (scene == .coding)
        let entries = entries.filter(\.enabled)
        let aliasPlan = collectAliasEdits(in: trimmed, entries: entries)
        let appliedAliases = aliasPlan.map { item -> TextEditItem in
            var copy = item
            let isCaseOnlyASCII = item.original.unicodeScalars.allSatisfy(\.isASCII)
                && item.replacement.unicodeScalars.allSatisfy(\.isASCII)
                && item.original.caseInsensitiveCompare(item.replacement) == .orderedSame
            copy.applied = !((item.risk == .high && !settings.autoApplyHighRiskEdits) || (codingMode && isCaseOnlyASCII))
            return copy
        } + soundEdits(in: trimmed, entries: entries, settings: settings, aliases: aliasPlan)
        let prepared = applyingAliases(appliedAliases, to: trimmed)

        var terms: [String] = []
        var seen: Set<String> = []
        func add(_ term: String) {
            let t = term.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !t.isEmpty else { return }
            let key = t.lowercased()
            if seen.insert(key).inserted && terms.count < maxTerms {
                terms.append(t)
            }
        }

        // Remote requests can repeat only spellings already present in the
        // exact outgoing text. Do not search homophones or consult unused aliases.
        if !includeRelatedTerms {
            for edit in appliedAliases where edit.applied { add(edit.replacement) }
            let initials = Set(prepared)
            for entry in entries {
                if terms.count >= maxTerms { break }
                guard let first = entry.term.first, initials.contains(first), entry.term.count >= 2 else { continue }
                if prepared.contains(entry.term) { add(entry.term) }
            }
            return (prepared, terms)
        }

        // 1. Terms produced by alias plan (including high-risk alias hits).
        for edit in aliasPlan + appliedAliases {
            add(edit.replacement)
        }
        if terms.count >= maxTerms { return (prepared, terms) }

        // 2. Direct substring hits in raw or prepared text.
        let lowerRaw = FastText(trimmed.lowercased())
        let lowerPrep = FastText(prepared.lowercased())
        for entry in entries where terms.count < maxTerms {
            let term = entry.term.trimmingCharacters(in: .whitespacesAndNewlines)
            guard term.count >= 2 else { continue }
            let lt = term.lowercased()
            if lowerRaw.contains(lt) || lowerPrep.contains(lt) {
                add(term)
            }
        }
        if terms.count >= maxTerms { return (prepared, terms) }

        // 3. Exact or fuzzy pinyin hits (for Chinese proper nouns).
        let textSyllables = PinyinHelper.analyze(prepared).syllables
        let joinedText = FastText(" " + textSyllables.joined(separator: " ") + " ")
        let fuzzyJoined = FastText(settings.enableFuzzyPinyin
            ? " " + textSyllables.map(PinyinHelper.fuzzyNormalize).joined(separator: " ") + " "
            : "")
        for entry in entries where terms.count < maxTerms {
            let term = entry.term.trimmingCharacters(in: .whitespacesAndNewlines)
            guard term.count >= 2 else { continue }
            guard term.unicodeScalars.contains(where: { (0x4E00...0x9FFF).contains($0.value) }) else { continue }
            let sylls = entry.pinyin.isEmpty ? PinyinHelper.analyze(term).syllables : entry.pinyin.split(separator: " ").map(String.init)
            guard sylls.count >= 2 else { continue }
            let needle = " " + sylls.joined(separator: " ") + " "
            if joinedText.contains(needle) {
                add(term)
                continue
            }
            if settings.enableFuzzyPinyin {
                let fNeedle = " " + sylls.map(PinyinHelper.fuzzyNormalize).joined(separator: " ") + " "
                if fuzzyJoined.contains(fNeedle) {
                    add(term)
                }
            }
        }

        return (prepared, terms)
    }

    /// Near misses of a known name (“terroberg”). Ordinary words are never among them.
    static func soundEdits(in text: String, entries: [LexiconEntry], settings: AppSettings, aliases: [TextEditItem],
                           context: SpellingContext = .init()) -> [TextEditItem] {
        guard settings.fixSoundAlikes, let words = CommonWords.shared else { return [] }
        var taken = protectedRanges(text) + aliases.flatMap { $0.aliasRanges ?? [] }
        let names = nameRanges(in: text)
        var learned = context.nameEdits(in: text, entries: entries, words: words, names: names, taken: &taken)
        // Names are normally protected. Only a unique, taught homophone may override that.
        for span in names where span.length == 3 && !taken.contains(where: { NSIntersectionRange($0, span).length > 0 }) {
            let heard = (text as NSString).substring(with: span)
            guard let entry = SoundAlike.nameVariant(heard, entries: entries, words: words) else { continue }
            learned.append(SoundAlike.edit(heard, entry, [span]))
            taken.append(span)
        }
        return learned + SoundAlike.edits(in: text, entries: entries, words: words, excluding: taken + names, context: context)
    }

    /// Words in the prepared text that may be a misheard name. The model decides, the rules never replace these.
    public static func soundHints(in prepared: String, entries: [LexiconEntry], settings: AppSettings) -> [SoundAlike.Hint] {
        guard settings.fixSoundAlikes, let words = CommonWords.shared else { return [] }
        return SoundAlike.hints(in: prepared, entries: entries, words: words, excluding: protectedRanges(prepared))
    }

    /// The original as the model read it, so that a name it took from a hint is not counted as a changed number.
    static func adoptingHints(_ hints: [SoundAlike.Hint], in original: String, from result: String) -> String {
        hints.reduce(original) { text, hint in
            result.contains(hint.meant) && !text.contains(hint.meant)
                ? text.replacingOccurrences(of: hint.heard, with: hint.meant) : text
        }
    }

    private struct TemporalFeatures: Equatable {
        var weekdays: Set<String> = []
        var weekRels: Set<String> = []
        var monthRels: Set<String> = []
        var yearRels: Set<String> = []
        var dayRels: Set<String> = []
        var periods: Set<String> = []

        var allTagged: Set<String> {
            weekdays.union(weekRels).union(monthRels).union(yearRels).union(dayRels).union(periods)
        }

        mutating func formUnion(_ other: TemporalFeatures) {
            weekdays.formUnion(other.weekdays)
            weekRels.formUnion(other.weekRels)
            monthRels.formUnion(other.monthRels)
            yearRels.formUnion(other.yearRels)
            dayRels.formUnion(other.dayRels)
            periods.formUnion(other.periods)
        }
    }

    private struct ClauseFeatures {
        var negations: Set<String> = []
        var clockNumbers: Set<String> = []
        var otherNumbers: Set<String> = []
        var ordinals: Set<Int64> = []
        var listNumbers: Set<Int64> = []
        var temporals = TemporalFeatures()

        var allNumbers: Set<String> { clockNumbers.union(otherNumbers) }

        mutating func formUnion(_ other: ClauseFeatures) {
            negations.formUnion(other.negations)
            clockNumbers.formUnion(other.clockNumbers)
            otherNumbers.formUnion(other.otherNumbers)
            ordinals.formUnion(other.ordinals)
            listNumbers.formUnion(other.listNumbers)
            temporals.formUnion(other.temporals)
        }
    }

    /// Relaxed accuracy guard strictly for LLM rewrite outputs.
    /// Returns `nil` when acceptable to apply directly, or a short reason string when downgraded to a candidate.
    public static func llmRewriteQualityNote(
        from original: String,
        to replacement: String,
        intensity: RewriteIntensity = .natural,
        toneStyle: RewriteToneStyle = .none
    ) -> String? {
        let origTrim = original.trimmingCharacters(in: .whitespacesAndNewlines)
        let repTrim = replacement.trimmingCharacters(in: .whitespacesAndNewlines)
        if repTrim.isEmpty {
            return uiText("润色结果为空")
        }

        let origLen = effectiveCharCount(origTrim)
        let repLen = effectiveCharCount(repTrim)
        if repLen == 0 {
            return uiText("润色结果为空")
        }

        let isExpressiveTone = (toneStyle == .warm || toneStyle == .poetic || toneStyle == .romantic || toneStyle == .humorous)
        let analysis = analyzeOriginal(origTrim)
        let out = extractClauseFeatures(repTrim, stripLiteraryYi: isExpressiveTone)
        let repHasMarker = containsSelfCorrectionMarker(repTrim)
        let allowed = repHasMarker ? analysis.allowedWithMarkers : analysis.allowedWithoutMarkers
        let required = analysis.required

        let lowerBase = (analysis.hasSelfCorrection && analysis.requiredEffectiveLen > 0)
            ? min(origLen, analysis.requiredEffectiveLen)
            : origLen
        var minRatio: Double
        switch intensity {
        case .light: minRatio = 0.55
        case .natural: minRatio = 0.28
        case .concise: minRatio = 0.10
        }
        if toneStyle == .cold {
            minRatio = min(minRatio, 0.20)
        }
        if lowerBase >= 10 {
            if Double(repLen) / Double(lowerBase) < minRatio || (intensity == .concise && lowerBase >= 20 && repLen < 3) {
                return uiText("字数变化过大，请核对是否遗漏或扩写")
            }
        } else if lowerBase > 0 {
            if Double(repLen) / Double(lowerBase) < (intensity == .concise || toneStyle == .cold ? 0.12 : 0.2) {
                return uiText("字数变化过大，请核对是否遗漏或扩写")
            }
        }

        let maxRatio: Double = (toneStyle == .none) ? 1.25 : 2.20
        let maxShortExtra: Int = (toneStyle == .none) ? 8 : 24
        if origLen >= 10 {
            if Double(repLen) / Double(origLen) > maxRatio {
                return uiText("字数变化过大，请核对是否遗漏或扩写")
            }
        } else if origLen > 0 {
            if repLen > origLen + maxShortExtra {
                return uiText("字数变化过大，请核对是否遗漏或扩写")
            }
        }

        // In concise summary mode:
        // 1) Numbers, ordinals, and temporals may ONLY come from still-active (non-retracted) clauses (+ inherited temporals).
        // 2) Never hallucinate negations (`out.negations ⊆ allowed.negations`).
        // 3) If an active negated clause's topic is retained in the summary, its negation polarity must be preserved.
        if intensity == .concise {
            let activeAllowed = repHasMarker ? analysis.allowedWithMarkers : analysis.activeAllowed
            if !out.negations.isSubset(of: allowed.negations) {
                return uiText("涉及否定含义变化，请核对原意")
            }
            for negatedClause in analysis.activeNegatedClauses {
                if sharesContentTopic(clause: negatedClause.text, output: repTrim)
                    && !negatedClause.negations.isSubset(of: out.negations) {
                    return uiText("涉及否定含义变化，请核对原意")
                }
            }
            if !out.allNumbers.isSubset(of: activeAllowed.allNumbers) {
                return uiText("涉及数字或时间变化，请核对原意")
            }
            let allowOrd = activeAllowed.ordinals.union(activeAllowed.listNumbers)
            if !out.ordinals.isSubset(of: allowOrd) {
                return uiText("涉及数字或时间变化，请核对原意")
            }
            if !out.temporals.allTagged.isSubset(of: activeAllowed.temporals.allTagged) {
                return uiText("涉及数字或时间变化，请核对原意")
            }
            return nil
        }

        // A set alone cannot distinguish repeated negatives or numbers swapped between clauses.
        if !analysis.hasSelfCorrection {
            let foreignNegative = #"\b(?:not|never|no|cannot)\b|n['’]t\b|ないで|しない|ません|禁止"#
            let a = origTrim.range(of: foreignNegative, options: [.regularExpression, .caseInsensitive]) != nil
            let b = repTrim.range(of: foreignNegative, options: [.regularExpression, .caseInsensitive]) != nil
            if a != b { return uiText("涉及否定含义变化，请核对原意") }
            let split: (String) -> [String] = { $0.components(separatedBy: CharacterSet(charactersIn: "，。！？；;!?\n"))
                .map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty } }
            let orig = split(origTrim), output = split(repTrim)
            if orig.count == output.count && orig.count > 1 {
                for (old, new) in zip(orig, output) {
                    let x = extractClauseFeatures(old), y = extractClauseFeatures(new)
                    if !x.negations.isEmpty && y.negations.isEmpty {
                        return uiText("涉及否定含义变化，请核对原意")
                    }
                    if (!x.allNumbers.isEmpty && !y.allNumbers.isEmpty && x.allNumbers.isDisjoint(with: y.allNumbers))
                        || (!x.temporals.weekdays.isEmpty && !y.temporals.weekdays.isEmpty && x.temporals.weekdays != y.temporals.weekdays) {
                        return uiText("涉及数字或时间变化，请核对原意")
                    }
                }
            }
        }
        if !required.negations.isSubset(of: out.negations) || !out.negations.isSubset(of: allowed.negations) {
            return uiText("涉及否定含义变化，请核对原意")
        }

        let reqNums = required.allNumbers
        let outNums = out.allNumbers
        var outNumsCover = outNums
        if isContiguousEnumeration(out.listNumbers) {
            outNumsCover.insert(String(out.listNumbers.count))
        }
        let allowNums = allowed.allNumbers
        if !reqNums.isSubset(of: outNumsCover) || !outNums.isSubset(of: allowNums) {
            return uiText("涉及数字或时间变化，请核对原意")
        }

        var reqOrd = required.ordinals
        if isContiguousEnumeration(reqOrd) {
            reqOrd.removeAll()
        }
        let allowOrd = allowed.ordinals.union(allowed.listNumbers)
        let outOrdCover = out.ordinals.union(out.listNumbers)
        if !reqOrd.isSubset(of: outOrdCover) || !out.ordinals.isSubset(of: allowOrd) {
            return uiText("涉及数字或时间变化，请核对原意")
        }

        var reqTemp = required.temporals.allTagged
        if toneStyle != .none {
            // In stylistic rewrites, omitting redundant "今天" (day:today) is natural when time/context remains clear.
            reqTemp.remove("day:today")
        }
        let outTemp = out.temporals.allTagged
        let allowTemp = allowed.temporals.allTagged
        if !reqTemp.isSubset(of: outTemp) || !outTemp.isSubset(of: allowTemp) {
            return uiText("涉及数字或时间变化，请核对原意")
        }

        return nil
    }

    private struct OriginalAnalysis {
        let required: ClauseFeatures
        let activeAllowed: ClauseFeatures
        let activeNegatedClauses: [(text: String, negations: Set<String>)]
        let allowedWithoutMarkers: ClauseFeatures
        let allowedWithMarkers: ClauseFeatures
        let hasSelfCorrection: Bool
        let requiredEffectiveLen: Int
    }

    private enum CorrectionKind: Int, Comparable {
        case bareGuide = 0
        case weak = 1
        case filler = 2
        case strong = 3
        case sentenceReset = 4
        case fullReset = 5

        static func < (lhs: CorrectionKind, rhs: CorrectionKind) -> Bool {
            lhs.rawValue < rhs.rawValue
        }
    }

    private struct ClausePart {
        let text: String
        let precededBySentenceBreak: Bool
    }

    private static let clauseSplitPattern = #"[。！？!?；;，,\n]+"#
    private static let resetLookahead = #"(?=$|[\s，,。！？!?：:]|其实|应该|我是说|我的意思是|改到|改成|改为|换成|(?:[今明后上下本这][天周月年]|周[一二三四五六日天]|星期|\d|[一二两三四五六七八九十]+点))"#
    private static let fullResetPattern = #"^(?:[哦嗯啊呃哎诶噢唉呀]+)?(?:(?:不对|不是)[，,、\s]*)?(?:(?:前面|刚才)(?:的|那段|那些|说的)?都?不算了?|算了[，,、\s]*我?(?:重说|重新说)(?:一下|一遍)?|我?(?:重说|重新说)(?:一下|一遍)?)"# + resetLookahead + #"[\s，,。！？!?：:]*"#
    private static let sentenceResetPattern = #"^(?:[哦嗯啊呃哎诶噢唉呀]+)?(?:(?:不对|不是)[，,、\s]*)?(?:不是这样(?:子|的啦|的|啊|呀|吧)?)"# + resetLookahead + #"[\s，,。！？!?：:]*"#
    private static let strongMarkerPattern = #"^(?:不对不对|口误|说错了(?=$|[\s，,。！？!?：:]))[\s，,。！？!?：:]*"#
    private static let fillerMarkerPattern = #"^[哦嗯啊呃哎诶噢唉呀]+(?:不是|不对|不)(?=$|[\s，,。！？!?：:]|改到|改成|改为|换成|是)[\s，,。！？!?：:]*"#
    private static let weakMarkerPattern = #"^(?:不对|不是|算了)(?=$|[\s，,。！？!?：:]|改到|改成|改为|换成|应该|其实|我|是)[\s，,。！？!?：:]*"#
    private static let bareGuidePattern = #"^(?:改到|改成|改为|换成)"#
    private static let replacementGuidePattern = #"^(?:改到|改成|改为|换成|应该是|其实是|我是说|我的意思是|是说|是(?=[这那明后今上下周月年\d一二两三四五六七八九十]))"#
    private static let leadingPrefixTrimPattern = #"^(?:我们|大家|麻烦|帮我|请先|请|先|把|再|也|都|就|直接|还是|那|然后)+"#

    private static func splitClausesWithBreaks(_ text: String) -> [ClausePart] {
        guard let regex = cachedRegex(clauseSplitPattern) else {
            let t = text.trimmingCharacters(in: .whitespacesAndNewlines)
            return t.isEmpty ? [] : [ClausePart(text: t, precededBySentenceBreak: false)]
        }
        let ns = text as NSString
        var out: [ClausePart] = []
        var last = 0
        var nextBreak = false
        for m in regex.matches(in: text, range: NSRange(location: 0, length: ns.length)) {
            let part = ns.substring(with: NSRange(location: last, length: m.range.location - last))
                .trimmingCharacters(in: .whitespacesAndNewlines)
            if !part.isEmpty {
                out.append(ClausePart(text: part, precededBySentenceBreak: nextBreak))
                nextBreak = false
            }
            let sep = ns.substring(with: m.range)
            if sep.contains(where: { "。！？!?\n".contains($0) }) {
                nextBreak = true
            }
            last = m.range.location + m.range.length
        }
        if last < ns.length {
            let tail = ns.substring(with: NSRange(location: last, length: ns.length - last))
                .trimmingCharacters(in: .whitespacesAndNewlines)
            if !tail.isEmpty {
                out.append(ClausePart(text: tail, precededBySentenceBreak: nextBreak))
            }
        }
        return out
    }

    private static func sharesContentTopic(clause: String, output: String) -> Bool {
        // Strip negation tokens and filler words, then check if any 2-char CJK content bigram appears in output.
        let stripped = replacingRegex(
            #"千万别|不可以|不需要|切勿|请勿|不要|尚未|从未|没有|不能|不可|无法|禁止|不用|不必|无需|无须|并非|不是|不会|别|勿|没|未|无|不|非|这个|那个|这些|那些|我们|你们|他们|大家|一下|一点|这里|那里"#,
            in: clause,
            with: " "
        )
        let runs = stripped.split { ch in
            !ch.unicodeScalars.allSatisfy { (0x4E00...0x9FFF).contains($0.value) }
        }
        var foundBigram = false
        for run in runs {
            let chars = Array(run)
            guard chars.count >= 2 else { continue }
            foundBigram = true
            for idx in 0..<(chars.count - 1) {
                let bg = String(chars[idx...(idx + 1)])
                if output.contains(bg) { return true }
            }
        }
        if !foundBigram {
            // Very short negated clause (e.g. "不要删" -> "删"): check single CJK verb/noun char.
            for run in runs {
                for ch in run {
                    if output.contains(ch) { return true }
                }
            }
        }
        return false
    }

    private static func firstMatchLength(_ pattern: String, in text: String) -> Int? {
        guard let regex = cachedRegex(pattern) else { return nil }
        let ns = text as NSString
        guard let m = regex.firstMatch(in: text, range: NSRange(location: 0, length: ns.length)),
              m.range.location == 0 else { return nil }
        return m.range.length
    }

    private static func detectClauseMarker(_ clause: String) -> (CorrectionKind, Int)? {
        if let len = firstMatchLength(fullResetPattern, in: clause) { return (.fullReset, len) }
        if let len = firstMatchLength(sentenceResetPattern, in: clause) { return (.sentenceReset, len) }
        if let len = firstMatchLength(strongMarkerPattern, in: clause) { return (.strong, len) }
        if let len = firstMatchLength(fillerMarkerPattern, in: clause) { return (.filler, len) }
        if let len = firstMatchLength(weakMarkerPattern, in: clause) { return (.weak, len) }
        if firstMatchLength(bareGuidePattern, in: clause) != nil { return (.bareGuide, 0) }
        return nil
    }

    private static func actionHead(_ clause: String) -> String {
        let stripped = replacingRegex(leadingPrefixTrimPattern, in: clause, with: "")
            .trimmingCharacters(in: .whitespacesAndNewlines)
        var chars = ""
        for sc in stripped.unicodeScalars {
            if (0x4E00...0x9FFF).contains(sc.value) {
                chars.unicodeScalars.append(sc)
                if chars.count == 2 { break }
            }
        }
        return chars.count == 2 ? chars : ""
    }

    private static func overlapScore(prior: ClauseFeatures, repl: ClauseFeatures) -> Int {
        var score = 0
        if !repl.clockNumbers.isEmpty && !prior.clockNumbers.isEmpty { score += 10 }
        if !repl.temporals.weekdays.isEmpty && !prior.temporals.weekdays.isEmpty { score += 8 }
        if !repl.temporals.dayRels.isEmpty && (!prior.temporals.dayRels.isEmpty || !prior.temporals.weekdays.isEmpty) { score += 8 }
        if !repl.temporals.weekRels.isEmpty && !prior.temporals.weekRels.isEmpty { score += 6 }
        if !repl.temporals.monthRels.isEmpty && !prior.temporals.monthRels.isEmpty { score += 6 }
        if !repl.temporals.yearRels.isEmpty && !prior.temporals.yearRels.isEmpty { score += 6 }
        if !repl.temporals.periods.isEmpty && !prior.temporals.periods.isEmpty { score += 5 }
        if !repl.ordinals.isEmpty && !prior.ordinals.isEmpty { score += 4 }
        if !repl.otherNumbers.isEmpty && !prior.otherNumbers.isEmpty { score += 4 }
        return score
    }

    private static func containsSelfCorrectionMarker(_ text: String) -> Bool {
        let clauses = splitClausesWithBreaks(text)
        for (i, part) in clauses.enumerated() {
            guard i > 0, let (kind, _) = detectClauseMarker(part.text) else { continue }
            if kind >= .weak { return true }
        }
        return false
    }

    private static func analyzeOriginal(_ text: String) -> OriginalAnalysis {
        let parts = splitClausesWithBreaks(text)
        let clauses = parts.map(\.text)
        let allowedWith = extractClauseFeatures(text)
        if clauses.count <= 1 {
            let negList = allowedWith.negations.isEmpty ? [] : [(text: text, negations: allowedWith.negations)]
            return OriginalAnalysis(
                required: allowedWith,
                activeAllowed: allowedWith,
                activeNegatedClauses: negList,
                allowedWithoutMarkers: allowedWith,
                allowedWithMarkers: allowedWith,
                hasSelfCorrection: false,
                requiredEffectiveLen: effectiveCharCount(text)
            )
        }

        var clauseTexts = clauses
        var clauseFeats = clauses.map { extractClauseFeatures($0) }
        var active = Array(repeating: true, count: clauses.count)
        var strippedForAllowed = clauses
        var consumedAsRepl = Array(repeating: false, count: clauses.count)
        var hasCorrection = false
        var inheritedTemporals = TemporalFeatures()
        var resetAllowedTemporals = TemporalFeatures()

        func inheritUnchangedTemporals(from prior: TemporalFeatures, replacement repl: TemporalFeatures, into target: inout TemporalFeatures) {
            let replHasFullDay = !repl.dayRels.isEmpty
            let replHasWeekday = !repl.weekdays.isEmpty
            if !replHasFullDay && !replHasWeekday {
                target.dayRels.formUnion(prior.dayRels)
                target.weekdays.formUnion(prior.weekdays)
            }
            if !replHasFullDay && repl.weekRels.isEmpty {
                target.weekRels.formUnion(prior.weekRels)
            }
            if repl.monthRels.isEmpty {
                target.monthRels.formUnion(prior.monthRels)
            }
            if repl.yearRels.isEmpty {
                target.yearRels.formUnion(prior.yearRels)
            }
            if repl.periods.isEmpty {
                target.periods.formUnion(prior.periods)
            }
        }

        for i in 1..<clauses.count {
            if consumedAsRepl[i] { continue }
            guard let (initialKind, initialLen) = detectClauseMarker(clauses[i]) else { continue }

            // Resolve chained consecutive marker clauses (e.g. "不对不对，不是这样，改到四点半")
            var effectiveKind = initialKind
            var chainIndices: [Int] = []
            var replText: String = ""
            var replIdx: Int? = nil
            var finalMarkerIdx: Int = i
            var finalMarkerLen: Int = initialLen
            var finalRem: String = ""
            var usesNext = false

            var curIdx = i
            var curLen = initialLen
            while true {
                let ns = clauses[curIdx] as NSString
                let rem = curLen > 0
                    ? ns.substring(from: curLen).trimmingCharacters(in: .whitespacesAndNewlines)
                    : clauses[curIdx]
                if curLen > 0 && rem.isEmpty {
                    chainIndices.append(curIdx)
                    let nextIdx = curIdx + 1
                    if nextIdx < clauses.count, let (nextKind, nextLen) = detectClauseMarker(clauses[nextIdx]), nextLen > 0 {
                        if nextKind > effectiveKind { effectiveKind = nextKind }
                        curIdx = nextIdx
                        curLen = nextLen
                        continue
                    } else if nextIdx < clauses.count {
                        usesNext = true
                        replText = clauses[nextIdx]
                        replIdx = nextIdx
                        finalMarkerIdx = curIdx
                        finalMarkerLen = curLen
                        finalRem = ""
                        break
                    } else {
                        usesNext = true
                        replText = ""
                        replIdx = nil
                        finalMarkerIdx = curIdx
                        finalMarkerLen = curLen
                        finalRem = ""
                        break
                    }
                } else {
                    finalMarkerIdx = curIdx
                    finalMarkerLen = curLen
                    finalRem = rem
                    replText = rem
                    replIdx = curIdx
                    break
                }
            }

            // Collect up to 3 nearest active prior clause indices (nearest first).
            var recent: [Int] = []
            var j = i - 1
            while j >= 0 && recent.count < 3 {
                if active[j] && !clauseTexts[j].isEmpty { recent.append(j) }
                j -= 1
            }
            if recent.isEmpty { continue }

            let replFeat = extractClauseFeatures(replText)
            let replHead = actionHead(replText)
            let hasGuide = !replText.isEmpty && firstMatchLength(replacementGuidePattern, in: replText) != nil

            var bestOverlapIdx: Int? = nil
            var bestScore = 0
            for idx in recent {
                let sc = overlapScore(prior: clauseFeats[idx], repl: replFeat)
                if sc > bestScore {
                    bestScore = sc
                    bestOverlapIdx = idx
                }
            }
            var prefixMatchIdx: Int? = nil
            if !replHead.isEmpty {
                for idx in recent {
                    if actionHead(clauseTexts[idx]) == replHead {
                        prefixMatchIdx = idx
                        break
                    }
                }
            }

            let shouldTrigger: Bool
            switch effectiveKind {
            case .fullReset, .sentenceReset:
                shouldTrigger = !replText.isEmpty
            case .strong, .filler:
                shouldTrigger = true
            case .weak:
                shouldTrigger = !replText.isEmpty && (hasGuide || bestOverlapIdx != nil || prefixMatchIdx != nil)
            case .bareGuide:
                shouldTrigger = bestOverlapIdx != nil
            }
            if !shouldTrigger {
                if effectiveKind == .weak, usesNext, replIdx != nil {
                    hasCorrection = true
                    for m in chainIndices {
                        strippedForAllowed[m] = ""
                        clauseTexts[m] = ""
                        active[m] = false
                        if m != i { consumedAsRepl[m] = true }
                    }
                }
                continue
            }

            hasCorrection = true
            for m in chainIndices {
                strippedForAllowed[m] = ""
                clauseTexts[m] = ""
                clauseFeats[m] = ClauseFeatures()
                active[m] = false
                if m != i { consumedAsRepl[m] = true }
            }
            if finalMarkerLen > 0 && !finalRem.isEmpty {
                strippedForAllowed[finalMarkerIdx] = finalRem
                clauseTexts[finalMarkerIdx] = finalRem
                clauseFeats[finalMarkerIdx] = extractClauseFeatures(finalRem)
                if finalMarkerIdx != i { consumedAsRepl[finalMarkerIdx] = true }
            }
            if let rIdx = replIdx, rIdx != i {
                consumedAsRepl[rIdx] = true
            }

            if effectiveKind == .fullReset {
                var retractedTemps = inheritedTemporals
                for k in 0..<i where active[k] {
                    retractedTemps.formUnion(clauseFeats[k].temporals)
                    active[k] = false
                }
                inheritedTemporals = TemporalFeatures()
                resetAllowedTemporals = TemporalFeatures()
                inheritUnchangedTemporals(from: retractedTemps, replacement: replFeat.temporals, into: &resetAllowedTemporals)
                continue
            }
            if effectiveKind == .sentenceReset {
                // Retract back to the start of the current (or immediately preceding) sentence only.
                var sentenceStart = i - 1
                while sentenceStart > 0 && !parts[sentenceStart].precededBySentenceBreak {
                    sentenceStart -= 1
                }
                var retractedTemps = (sentenceStart == 0) ? inheritedTemporals : TemporalFeatures()
                for k in sentenceStart..<i where active[k] {
                    retractedTemps.formUnion(clauseFeats[k].temporals)
                    active[k] = false
                }
                if sentenceStart == 0 {
                    inheritedTemporals = TemporalFeatures()
                }
                inheritUnchangedTemporals(from: retractedTemps, replacement: replFeat.temporals, into: &resetAllowedTemporals)
                continue
            }

            let targetIdx = bestOverlapIdx ?? prefixMatchIdx ?? recent[0]
            let priorFeat = clauseFeats[targetIdx]

            // Inherit unchanged temporal slots from the superseded clause.
            inheritUnchangedTemporals(from: priorFeat.temporals, replacement: replFeat.temporals, into: &inheritedTemporals)

            // If replacement only swaps a clock time inside a clause that also carries non-clock numbers
            // (e.g. "下午三点在五楼开会，不对，改到四点半"), keep the non-clock numbers required.
            let clockOnlySwap = !replFeat.clockNumbers.isEmpty
                && !priorFeat.clockNumbers.isEmpty
                && replFeat.otherNumbers.isEmpty
                && replFeat.ordinals.isEmpty
                && !priorFeat.otherNumbers.isEmpty
            if clockOnlySwap {
                var kept = ClauseFeatures()
                kept.otherNumbers = priorFeat.otherNumbers
                kept.ordinals = priorFeat.ordinals
                kept.negations = priorFeat.negations
                clauseFeats[targetIdx] = kept
                active[targetIdx] = true
                // Keep length reduction proportional by excluding retracted clock phrase roughly.
                clauseTexts[targetIdx] = ""
            } else {
                active[targetIdx] = false
            }
        }

        if !hasCorrection {
            var negClauses: [(text: String, negations: Set<String>)] = []
            for idx in 0..<clauses.count where !clauseFeats[idx].negations.isEmpty {
                negClauses.append((text: clauseTexts[idx], negations: clauseFeats[idx].negations))
            }
            return OriginalAnalysis(
                required: allowedWith,
                activeAllowed: allowedWith,
                activeNegatedClauses: negClauses,
                allowedWithoutMarkers: allowedWith,
                allowedWithMarkers: allowedWith,
                hasSelfCorrection: false,
                requiredEffectiveLen: effectiveCharCount(text)
            )
        }

        var required = ClauseFeatures()
        var activeNegClauses: [(text: String, negations: Set<String>)] = []
        var reqLen = 0
        for i in 0..<clauses.count where active[i] {
            required.formUnion(clauseFeats[i])
            reqLen += effectiveCharCount(clauseTexts[i])
            if !clauseFeats[i].negations.isEmpty && !clauseTexts[i].isEmpty {
                activeNegClauses.append((text: clauseTexts[i], negations: clauseFeats[i].negations))
            }
        }
        required.temporals.formUnion(inheritedTemporals)
        var activeAllowed = required
        activeAllowed.temporals.formUnion(resetAllowedTemporals)

        let allowedWithoutText = strippedForAllowed.filter { !$0.isEmpty }.joined(separator: "，")
        var allowedWithout = extractClauseFeatures(allowedWithoutText)
        allowedWithout.temporals.formUnion(inheritedTemporals)
        allowedWithout.temporals.formUnion(resetAllowedTemporals)
        return OriginalAnalysis(
            required: required,
            activeAllowed: activeAllowed,
            activeNegatedClauses: activeNegClauses,
            allowedWithoutMarkers: allowedWithout,
            allowedWithMarkers: allowedWith,
            hasSelfCorrection: true,
            requiredEffectiveLen: reqLen
        )
    }

    private static func isContiguousEnumeration(_ ordinals: Set<Int64>) -> Bool {
        guard ordinals.count >= 2 else { return false }
        for n in 1...ordinals.count {
            if !ordinals.contains(Int64(n)) { return false }
        }
        return true
    }

    private static func extractClauseFeatures(_ text: String, stripLiteraryYi: Bool = false) -> ClauseFeatures {
        var feat = ClauseFeatures()
        feat.negations = extractNegationCategories(text)
        let (afterTemp, temps) = extractTemporalsAndStrip(text)
        feat.temporals = temps
        let (afterOrd, ords, listNums) = extractOrdinalsAndStrip(afterTemp)
        feat.ordinals = ords
        feat.listNumbers = listNums
        let (clocks, others) = extractNormalizedNumberSets(afterOrd, stripLiteraryYi: stripLiteraryYi)
        feat.clockNumbers = clocks
        feat.otherNumbers = others
        return feat
    }

    private static func weekdayTag(_ raw: String) -> String? {
        switch raw {
        case "一", "1": return "wd:1"
        case "二", "2": return "wd:2"
        case "三", "3": return "wd:3"
        case "四", "4": return "wd:4"
        case "五", "5": return "wd:5"
        case "六", "6": return "wd:6"
        case "日", "天", "7": return "wd:7"
        default: return nil
        }
    }

    private static let weekdayDigitPattern = #"(?:[一1](?!(?:共|起|直|度|般|些|样|边|次|遍|回|趟|个|点|下(?!午)))|[二三四五六日天234567](?!(?:次|遍|回|趟|个|点)))"#

    private static func extractTemporalsAndStrip(_ text: String) -> (String, TemporalFeatures) {
        var s = text
        var t = TemporalFeatures()

        // 1. Compound day + period (e.g. "今晚" == "今天晚上").
        let compounds: [(String, String, String)] = [
            ("昨天晚上|昨晚|昨夜|昨宵", "day:prev", "period:evening"),
            ("今天晚上|今晚|今夜|今宵|今夕", "day:today", "period:evening"),
            ("明天晚上|明晚|明夜|明宵", "day:next", "period:evening"),
            ("昨天早上|昨早", "day:prev", "period:morning"),
            ("今天早上|今早|今晨", "day:today", "period:morning"),
            ("明天早上|明早|明晨", "day:next", "period:morning"),
        ]
        for (pat, dayTag, perTag) in compounds {
            s = replaceMatches(of: pat, in: s) { _ in
                t.dayRels.insert(dayTag)
                t.periods.insert(perTag)
                return " "
            }
        }

        // 2. Relative-week + weekday ("这周四"/"本周四" -> wd:4 only; "下周四" -> week:next + wd:4).
        s = replaceMatches(of: #"(?:这个?|本)(?:星期|礼拜|周)(\#(weekdayDigitPattern))"#, in: s) { raw in
            if let last = raw.last, let tag = weekdayTag(String(last)) { t.weekdays.insert(tag) }
            return " "
        }
        s = replaceMatches(of: #"上上?个?(?:星期|礼拜|周)(\#(weekdayDigitPattern))"#, in: s) { raw in
            if let last = raw.last, let tag = weekdayTag(String(last)) {
                t.weekRels.insert(raw.hasPrefix("上上") ? "week:prev2" : "week:prev")
                t.weekdays.insert(tag)
            }
            return " "
        }
        s = replaceMatches(of: #"下下?个?(?:星期|礼拜|周)(\#(weekdayDigitPattern))"#, in: s) { raw in
            if let last = raw.last, let tag = weekdayTag(String(last)) {
                t.weekRels.insert(raw.hasPrefix("下下") ? "week:next2" : "week:next")
                t.weekdays.insert(tag)
            }
            return " "
        }

        // 3. Bare weekday ("周四", "星期三", "每周一例会").
        s = replaceMatches(of: #"(?:星期|礼拜|周)(\#(weekdayDigitPattern))"#, in: s) { raw in
            if let last = raw.last, let tag = weekdayTag(String(last)) { t.weekdays.insert(tag) }
            return " "
        }

        // 4. Standalone relative week / month / year / day.
        let weekPats: [(String, String)] = [
            (#"上上个?(?:周|星期|礼拜)"#, "week:prev2"),
            (#"下下个?(?:周|星期|礼拜)"#, "week:next2"),
            (#"上个?(?:周|星期|礼拜)"#, "week:prev"),
            (#"下个?(?:周|星期|礼拜)"#, "week:next"),
            (#"(?:这个?|本)(?:周|星期|礼拜)"#, "week:this"),
        ]
        for (pat, tag) in weekPats {
            s = replaceMatches(of: pat, in: s) { _ in t.weekRels.insert(tag); return " " }
        }
        let monthPats: [(String, String)] = [
            (#"上上个?月"#, "month:prev2"),
            (#"下下个?月"#, "month:next2"),
            (#"上个?月"#, "month:prev"),
            (#"下个?月"#, "month:next"),
            (#"(?:这个?|本)月"#, "month:this"),
        ]
        for (pat, tag) in monthPats {
            s = replaceMatches(of: pat, in: s) { _ in t.monthRels.insert(tag); return " " }
        }
        let yearPats: [(String, String)] = [
            ("大前年", "year:prev3"), ("前年", "year:prev2"), ("去年", "year:prev"),
            ("今年", "year:this"), ("明年", "year:next"), ("大后年", "year:next3"), ("后年", "year:next2"),
        ]
        for (pat, tag) in yearPats {
            s = replaceMatches(of: pat, in: s) { _ in t.yearRels.insert(tag); return " " }
        }
        let dayPats: [(String, String)] = [
            ("大前天", "day:prev3"), ("前天", "day:prev2"), ("昨天|昨日", "day:prev"),
            ("今天|今日|今儿", "day:today"), ("明天|明日", "day:next"),
            ("大后天", "day:next3"), ("后天", "day:next2"),
        ]
        for (pat, tag) in dayPats {
            s = replaceMatches(of: pat, in: s) { _ in t.dayRels.insert(tag); return " " }
        }

        // 5. Five period buckets (dawn / morning / noon / afternoon / evening).
        let periodPats: [(String, String)] = [
            ("凌晨|半夜|深夜", "period:dawn"),
            ("早上|早晨|上午|清晨|一早|早间", "period:morning"),
            ("中午|正午|午间", "period:noon"),
            ("下午|午后", "period:afternoon"),
            ("晚上|晚间|夜里|夜晚|夜间|傍晚|暮色|夜色|入夜|薄暮|向晚|日暮", "period:evening"),
        ]
        for (pat, tag) in periodPats {
            s = replaceMatches(of: pat, in: s) { _ in t.periods.insert(tag); return " " }
        }

        return (s, t)
    }

    private static func parseSmallInt(_ raw: String) -> Int64? {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        if let v = Int64(trimmed) { return v }
        return parseRelaxedChineseInt(trimmed)
    }

    private static func extractOrdinalsAndStrip(_ text: String) -> (String, Set<Int64>, Set<Int64>) {
        var s = text
        var ordinals: Set<Int64> = []
        var listNums: Set<Int64> = []

        // 1. Strip non-ordinal idioms ("第一时间" -> "尽快", "第二天" -> "次日", etc.).
        s = replacingRegex(#"第一时间|第一手|第一反应|第一次|第二天|第三方"#, in: s, with: " ")

        // 2. Strip list markers while recording their index for ordinal/list interop.
        // Parenthesized "(1)" / "（1）" / "（一）".
        s = replaceMatches(of: #"(?<![A-Za-z0-9])[（(]\s*(?:\d{1,2}|[一二三四五六七八九十])\s*[）)]"#, in: s) { raw in
            let inner = raw.trimmingCharacters(in: CharacterSet(charactersIn: "()（） "))
            if let v = parseSmallInt(inner), v >= 1 { listNums.insert(v) }
            return " "
        }
        // Line-start or post-sentence numeric list marker ("1.看", "1. ", "2、", "3)").
        s = replaceMatches(of: #"(?m)(?:^|[。！？!?\n；;：:])\s*\d{1,2}\s*(?:\.(?!\d)|[、)）])\s*"#, in: s) { raw in
            let lead = raw.first.map { "。！？!?\n；;：:".contains($0) ? String($0) : "" } ?? ""
            let digits = raw.filter { $0.isASCII && $0.isNumber }
            if let v = Int64(digits), v >= 1 { listNums.insert(v) }
            return lead + " "
        }
        // Chinese "一、" only at line start or after 。/；/：, and NOT in "一、二、三组".
        s = replaceMatches(of: #"(?m)(?:^|[。！？!?\n；;：:])\s*[一二三四五六七八九十]\s*、(?!\s*[一二三四五六七八九十]\s*[、，,组排])"#, in: s) { raw in
            let lead = raw.first.map { "。！？!?\n；;：:".contains($0) ? String($0) : "" } ?? ""
            let zh = raw.filter { "一二三四五六七八九十".contains($0) }
            if let v = parseSmallInt(zh), v >= 1 { listNums.insert(v) }
            return lead + " "
        }
        // Clause-start "一是" / "二是" / "第一是" / "第一，" / "第一点".
        s = replaceMatches(of: #"(?m)(?:^|[。！？!?\n；;，,：:])\s*[一二三四五六七八九十]\s*是(?![一二三四五六七八九十])"#, in: s) { raw in
            let lead = raw.first.map { "。！？!?\n；;，,：:".contains($0) ? String($0) : "" } ?? ""
            let zh = raw.filter { "一二三四五六七八九十".contains($0) }
            if let v = parseSmallInt(zh), v >= 1 { listNums.insert(v) }
            return lead + " "
        }
        s = replaceMatches(of: #"(?m)(?:^|[。！？!?\n；;，,：:])\s*第\s*(?:\d{1,2}|[一二三四五六七八九十]+)\s*(?:是|点|[，,、：:\s])"#, in: s) { raw in
            let lead = raw.first.map { "。！？!?\n；;，,：:".contains($0) ? String($0) : "" } ?? ""
            let numPart = raw.filter { ($0.isASCII && $0.isNumber) || "一二三四五六七八九十".contains($0) }
            if let v = parseSmallInt(numPart), v >= 1 { listNums.insert(v) }
            return lead + " "
        }

        // 3. Extract remaining true ordinals ("第三章", "第十一章", "第 11 章", "第二个方案"),
        //    leaving quarter expressions ("第二季度" == "二季度") as regular numbers.
        s = replaceMatches(of: #"第\s*(?:\d+|[一二三四五六七八九十百]+)(?!\s*季度)"#, in: s) { raw in
            let numPart = raw.filter { ($0.isASCII && $0.isNumber) || "一二三四五六七八九十百".contains($0) }
            if let v = parseSmallInt(numPart), v >= 1 { ordinals.insert(v) }
            return " "
        }

        return (s, ordinals, listNums)
    }

    // MARK: - Negation polarity extraction (idiom-stripped, synonym-normalized)

    private static let negationIdioms: [String] = [
        "不然的话", "要不然", "不然", "不过",
        "可不可以", "要不要", "是不是", "能不能", "会不会", "好不好", "对不对", "行不行", "有没有",
        "不仅如此", "不仅", "不但", "不只", "不光",
        "不管", "不论", "不好意思", "不客气", "不错",
        "差不多吧", "差不多", "不可思议", "不可避免", "不可开交", "不得不", "不得了", "恨不得", "免不了",
        "不至于", "一不小心", "不妨", "不禁", "不时", "不像话",
        "脚不沾地", "迫不及待", "不亦乐乎", "爱不释手", "赞不绝口", "不胜感激", "不胜荣幸", "络绎不绝", "美不胜收", "目不暇接", "乐不可支", "毫不犹豫",
        "非得", "除非", "非但",
        "特别", "别的", "区别", "分别", "级别", "个别", "告别", "识别", "辨别", "差别", "性别", "类别",
        "未知", "无论", "无所谓", "无聊", "无缝", "无奈", "无敌", "无比", "无尽",
        "莫名", "莫非", "莫过于", "莫大", "莫测", "莫逆", "莫衷", "约莫", "莫斯科", "沙漠", "冷漠", "淡漠", "寂漠", "落漠", "漠视", "漠然"
    ]

    private static func extractNegationCategories(_ text: String) -> Set<String> {
        var s = text
        // Strip clause-initial discourse filler "不是，" / "不是说".
        s = replacingRegex(#"(?:^|[。！？!?\n；;，,])\s*不是(?:[，,、：:\s]|说)"#, in: s, with: " ")
        for idiom in negationIdioms {
            s = s.replacingOccurrences(of: idiom, with: " ")
        }
        // Context-bounded non-negation words so "无数据"/"别人工"/"并非常规"/"未来得及"/"无限制"/"无线索"/"无疑问" remain negations.
        s = replacingRegex(
            #"(?<!并)非常|别人(?!工)|(?<!并)未来(?!得及|过)|无线(?!索)|无疑(?!问)|无限(?!制)|无数(?!据)"#,
            in: s,
            with: " "
        )
        let pattern = #"千万别|不可以|不需要|不可行|切勿|请勿|切莫|不要|不许|不准|不得|避免|杜绝|尚未|从未|没有|不能|不可|无法|禁止|不用|不必|无需|无须|并非|不是|不会|别|勿|莫|没|未|无|不|非"#
        guard let regex = cachedRegex(pattern) else { return [] }
        let ns = s as NSString
        var cats: Set<String> = []
        for match in regex.matches(in: s, range: NSRange(location: 0, length: ns.length)) {
            let tok = ns.substring(with: match.range)
            switch tok {
            case "不要", "千万别", "别", "勿", "切勿", "请勿", "切莫", "莫", "不许", "不准", "不得", "避免", "杜绝":
                cats.insert("prohibit")
            case "没有", "没", "未", "尚未", "从未", "无":
                cats.insert("absent")
            case "不能", "不可", "不可以", "无法", "禁止":
                cats.insert("forbid")
            case "不用", "不必", "无需", "无须", "不需要":
                cats.insert("unneeded")
            default:
                cats.insert("negate")
            }
        }
        return cats
    }

    // MARK: - Normalized number set extraction

    private static func addClockToken(_ raw: String, into clocks: inout Set<String>) {
        if let v = parseSmallInt(raw) {
            clocks.insert(String(v))
        }
    }

    private static func extractNormalizedNumberSets(_ text: String, stripLiteraryYi: Bool = false) -> (Set<String>, Set<String>) {
        var s = text
        var clocks: Set<String> = []
        // Strip non-quantity "一" idioms (safe after "点", e.g. "八点一起") and classifiers (guarded against "点一版").
        s = replacingRegex(
            #"(?<![0-9零〇一二两三四五六七八九十百千万亿])一(?:不小心|方面|会儿|会|下子|下|些|般|直|起|同|样|边|点儿|共|定|致|旦|切|遍|件事|想到|看到|听到|说起|提起)|(?<![0-9零〇一二两三四五六七八九十百千万亿点])一(?:种|位|处|版|次)"#,
            in: s,
            with: " "
        )
        if stripLiteraryYi {
            // Strip strictly figurative literary "一" phrases used by expressive tones (never clock times, money, or countable facts).
            s = replacingRegex(
                #"(?<![0-9零〇一二两三四五六七八九十百千万亿月年点第])(?:一(?:抹|缕|丝|盏|弯|袭|纸|腔|隅|瞬|念|叶|卷|泓|汪|庭|窗|帘|枕|阕|脉|川|尘|生|世|如|往|帧|瓯|壶|炉|席|桌|觉|顿)|一份(?:心意|温暖|温柔|思念|牵挂|欢喜|浪漫|默契|问候|祝福|宁静|从容|惬意|安稳|甜蜜)|一(?:场|段)(?:梦|雨|雪|风|花事|烟火|旅途|时光|岁月|清欢|好梦|温柔|缘分|邂逅)|一日(?:疲惫|忙碌|奔波|喧嚣|清欢|安好|欢喜|温柔|辛劳|风尘)|一夜(?:星河|月色|微风|烟火|相思|良辰|好梦|安眠|清欢))"#,
                in: s,
                with: " "
            )
        }
        s = replacingRegex(
            #"(?<![0-9零〇一二两三四五六七八九十百千万亿点])一个(?![月年天小时分钟秒块元万亿])"#,
            in: s,
            with: " "
        )
        // Strip vague "有一点" (e.g., 有一点慢 -> 有点慢) while preserving "有一点五" / "一点半".
        s = replacingRegex(#"有一点(?![0-9零〇一二三四五六七八九十百千万亿半钟分])"#, in: s, with: " ")
        // Strip common non-numeric numeral idioms ("千万不要", "万一", "十分满意", "万千", etc.) with numeric boundaries.
        s = replacingRegex(
            #"(?<![0-9零〇一二两三四五六七八九十百千万亿点])(?:另一方面|千方百计|千万|万千|万一|万分|十足|百忙|一再|再三|一时|一度|一律|一概|一向|一贯|一味|一举|一目|一齐|一并|一早|一连|一通|一番|一阵)|(?<![0-9零〇一二两三四五六七八九十百千万亿点])十分(?!钟|之)"#,
            in: s,
            with: " "
        )
        // Strip conversational/literary non-factual whole-day expressions ("一整天", "忙了一天", "奔波一整日").
        s = replacingRegex(#"一整[天日]|(?:忙(?:碌)?|累|折腾|奔波|辛苦|劳碌)了?一[天日]"#, in: s, with: " ")
        // Strip comparative "一点" (e.g., 好一点/快一点) while preserving "一点开会".
        s = replacingRegex(#"[好快慢多少小大早晚轻重长短高低远近]一点"#, in: s, with: " ")

        // Extract clock times into `clocks` and strip them BEFORE decimals/other numbers.
        let extractClock: (String, (NSTextCheckingResult, NSString) -> Void) -> Void = { pattern, handle in
            guard let regex = cachedRegex(pattern) else { return }
            let ns = s as NSString
            let matches = regex.matches(in: s, range: NSRange(location: 0, length: ns.length))
            guard !matches.isEmpty else { return }
            for m in matches.reversed() {
                handle(m, ns)
                if let r = Range(m.range, in: s) {
                    s.replaceSubrange(r, with: " ")
                }
            }
        }
        extractClock(#"(?<!:)\b(\d{1,2}):00\b(?!:)"#) { m, ns in
            addClockToken(ns.substring(with: m.range(at: 1)), into: &clocks)
        }
        extractClock(#"(?<!:)\b(\d{1,2}):([0-5]\d)\b(?!:)"#) { m, ns in
            addClockToken(ns.substring(with: m.range(at: 1)), into: &clocks)
            addClockToken(ns.substring(with: m.range(at: 2)), into: &clocks)
        }
        extractClock(#"([0-9零〇一二两三四五六七八九十]+)\s*点\s*一刻"#) { m, ns in
            addClockToken(ns.substring(with: m.range(at: 1)), into: &clocks)
            clocks.insert("15")
        }
        extractClock(#"([0-9零〇一二两三四五六七八九十]+)\s*点\s*三刻"#) { m, ns in
            addClockToken(ns.substring(with: m.range(at: 1)), into: &clocks)
            clocks.insert("45")
        }
        extractClock(#"([0-9零〇一二两三四五六七八九十]+)\s*点\s*半"#) { m, ns in
            addClockToken(ns.substring(with: m.range(at: 1)), into: &clocks)
            clocks.insert("30")
        }
        extractClock(#"([0-9零〇一二两三四五六七八九十]+)\s*点\s*([零〇][一二三四五六七八九]|[二三四五]?十[一二三四五六七八九]?|[0-5][0-9])\s*分(?!之|钟)"#) { m, ns in
            addClockToken(ns.substring(with: m.range(at: 1)), into: &clocks)
            addClockToken(ns.substring(with: m.range(at: 2)), into: &clocks)
        }
        extractClock(#"([零〇一二两三四五六七八九十]+)点([二三四五]十[一二三四五六七八九]?|十[一二三四五六七八九]?)(?!点)"#) { m, ns in
            addClockToken(ns.substring(with: m.range(at: 1)), into: &clocks)
            addClockToken(ns.substring(with: m.range(at: 2)), into: &clocks)
        }
        extractClock(#"(?<![这那看有说提0-9零〇一二两三四五六七八九十百千万亿点])([0-9]{1,2}|[零〇一二两三四五六七八九十]{1,3})\s*点(?:\s*[钟整])?(?![0-9零〇一二三四五六七八九十百千万点儿])"#) { m, ns in
            let hr = ns.substring(with: m.range(at: 1))
            if let v = parseSmallInt(hr) {
                clocks.insert(String(v))
            }
        }
        // Literary Chinese clock hours (e.g. "三时", "七时", "十时") while avoiding "时代/时间/时候/时光/时机/时刻/时长/时差/时效/时速".
        extractClock(#"(?<![0-9零〇一二两三四五六七八九十百千万亿点小])([零〇一二两三四五六七八九十]{1,3})\s*时(?![代间候光机刻长差效速])"#) { m, ns in
            let hr = ns.substring(with: m.range(at: 1))
            if let v = parseSmallInt(hr), v >= 1 && v <= 24 {
                clocks.insert(String(v))
            }
        }

        // Normalize "百分之X" -> "X%" (handled below via percent token).
        s = replacingRegex(#"百分之([0-9]+(?:\.[0-9]+)?|[零〇一二两三四五六七八九十百千万]+(?:点[零〇一二三四五六七八九]+)?)"#, in: s, with: "$1%")
        // Convert Chinese multi-dot version or decimal phrases like "零点六点二" or "三点一四".
        s = replaceMatches(of: #"[零〇一二两三四五六七八九十百千万]+(?:点[零〇一二两三四五六七八九]+)+"#, in: s) { raw in
            let parts = raw.split(separator: "点", omittingEmptySubsequences: false).map(String.init)
            var converted: [String] = []
            for (idx, part) in parts.enumerated() {
                if idx == 0 {
                    if let val = parseRelaxedChineseInt(part) {
                        converted.append(String(val))
                    } else {
                        return raw
                    }
                } else {
                    if let digits = parseChineseDigitRun(part) {
                        converted.append(digits)
                    } else {
                        return raw
                    }
                }
            }
            return converted.joined(separator: ".")
        }

        var result: Set<String> = []
        let tokenPattern = #"(?<![A-Za-z0-9])(-?\d+(?:\.\d+){2,})|((?:(?<![A-Za-z0-9])-)?\d+(?:\.\d+)?)\s*([十百千万亿]?)(%?)|(?:一半|半个|半天|半小时|半年|半月|半分钟|(?<![一-龥])半)|([零〇一二两三四五六七八九十百千万亿]+)(%?)"#
        guard let regex = cachedRegex(tokenPattern) else { return (clocks, result) }
        let ns = s as NSString
        for match in regex.matches(in: s, range: NSRange(location: 0, length: ns.length)) {
            if match.range(at: 1).location != NSNotFound {
                let ver = ns.substring(with: match.range(at: 1))
                result.insert(ver)
            } else if match.range(at: 2).location != NSNotFound {
                let numStr = ns.substring(with: match.range(at: 2))
                let unit = match.range(at: 3).location != NSNotFound ? ns.substring(with: match.range(at: 3)) : ""
                let pct = match.range(at: 4).location != NSNotFound ? ns.substring(with: match.range(at: 4)) : ""
                if let base = Double(numStr) {
                    let mult = unitMultiplier(unit)
                    result.insert(formatCanonicalNumber(base * mult) + pct)
                }
            } else if match.range(at: 5).location != NSNotFound {
                let zh = ns.substring(with: match.range(at: 5))
                let pct = match.range(at: 6).location != NSNotFound ? ns.substring(with: match.range(at: 6)) : ""
                if let val = parseRelaxedChineseInt(zh) {
                    result.insert(String(val) + pct)
                }
            } else {
                result.insert("0.5")
            }
        }
        return (clocks, result)
    }

    private static func unitMultiplier(_ unit: String) -> Double {
        switch unit {
        case "十": return 10
        case "百": return 100
        case "千": return 1_000
        case "万": return 10_000
        case "亿": return 100_000_000
        default: return 1
        }
    }

    private static func formatCanonicalNumber(_ value: Double) -> String {
        if value.rounded() == value && abs(value) < 1e15 {
            if value == 0 { return "0" }
            return String(Int64(value))
        }
        var s = String(format: "%.6f", value)
        while s.contains(".") && (s.hasSuffix("0") || s.hasSuffix(".")) {
            s.removeLast()
        }
        return s == "-0" ? "0" : s
    }

    private static func chineseDigit(_ ch: Character) -> Int64? {
        switch ch {
        case "零", "〇": return 0
        case "一": return 1
        case "二", "两": return 2
        case "三": return 3
        case "四": return 4
        case "五": return 5
        case "六": return 6
        case "七": return 7
        case "八": return 8
        case "九": return 9
        default: return nil
        }
    }

    private static func parseChineseDigitRun(_ s: String) -> String? {
        guard !s.isEmpty else { return nil }
        var out = ""
        for ch in s {
            guard let d = chineseDigit(ch) else { return nil }
            out.append(String(d))
        }
        return out
    }

    private static func checkedAdd(_ a: Int64, _ b: Int64) -> Int64? {
        let (value, overflow) = a.addingReportingOverflow(b)
        return overflow ? nil : value
    }

    private static func checkedMul(_ a: Int64, _ b: Int64) -> Int64? {
        let (value, overflow) = a.multipliedReportingOverflow(by: b)
        return overflow ? nil : value
    }

    private static func parseRelaxedChineseInt(_ s: String) -> Int64? {
        guard !s.isEmpty else { return nil }
        var total: Int64 = 0
        var section: Int64 = 0
        var number: Int64 = 0
        var hasDigit = false
        var hasUnit = false
        var lastUnit: Int64 = 0
        var sawZeroSinceLastUnit = false
        for ch in s {
            if let d = chineseDigit(ch) {
                if hasDigit && !hasUnit {
                    // Digit-by-digit reading like "八四一二" or "二零二六"
                    if let run = parseChineseDigitRun(s), let v = Int64(run) {
                        return v
                    }
                    return nil
                }
                if d == 0 && hasUnit {
                    sawZeroSinceLastUnit = true
                    hasDigit = false
                    number = 0
                } else {
                    number = d
                    hasDigit = true
                }
            } else {
                switch ch {
                case "十":
                    guard let next = checkedAdd(section, (hasDigit ? number : 1) * 10) else { return nil }
                    section = next
                    number = 0; hasDigit = false; hasUnit = true; lastUnit = 10; sawZeroSinceLastUnit = false
                case "百":
                    guard let next = checkedAdd(section, (hasDigit ? number : 1) * 100) else { return nil }
                    section = next
                    number = 0; hasDigit = false; hasUnit = true; lastUnit = 100; sawZeroSinceLastUnit = false
                case "千":
                    guard let next = checkedAdd(section, (hasDigit ? number : 1) * 1_000) else { return nil }
                    section = next
                    number = 0; hasDigit = false; hasUnit = true; lastUnit = 1_000; sawZeroSinceLastUnit = false
                case "万":
                    let add: Int64 = hasDigit ? number : (section == 0 ? 1 : 0)
                    guard let sec = checkedAdd(section, add),
                          let scaled = checkedMul(sec, 10_000),
                          let next = checkedAdd(total, scaled) else { return nil }
                    total = next
                    section = 0; number = 0; hasDigit = false; hasUnit = true; lastUnit = 10_000; sawZeroSinceLastUnit = false
                case "亿":
                    let add: Int64 = hasDigit ? number : (section == 0 && total == 0 ? 1 : 0)
                    guard let sec = checkedAdd(section, add),
                          let sum = checkedAdd(total, sec),
                          let next = checkedMul(sum, 100_000_000) else { return nil }
                    total = next
                    section = 0; number = 0; hasDigit = false; hasUnit = true; lastUnit = 100_000_000; sawZeroSinceLastUnit = false
                default:
                    return nil
                }
            }
        }
        if hasDigit {
            let tail: Int64
            if !sawZeroSinceLastUnit && lastUnit >= 100 && number > 0 && number < 10 {
                guard let scaled = checkedMul(number, lastUnit / 10) else { return nil }
                tail = scaled
            } else {
                tail = number
            }
            guard let next = checkedAdd(section, tail) else { return nil }
            section = next
        }
        guard let value = checkedAdd(total, section) else { return nil }
        if value == 0 && !s.contains("零") && !s.contains("〇") { return nil }
        return value
    }

    private static func replacingRegex(_ pattern: String, in text: String, with template: String) -> String {
        guard let regex = cachedRegex(pattern) else { return text }
        let range = NSRange(location: 0, length: (text as NSString).length)
        return regex.stringByReplacingMatches(in: text, range: range, withTemplate: template)
    }

    private static func replaceMatches(of pattern: String, in text: String, transform: (String) -> String) -> String {
        guard let regex = cachedRegex(pattern) else { return text }
        let ns = text as NSString
        let matches = regex.matches(in: text, range: NSRange(location: 0, length: ns.length))
        guard !matches.isEmpty else { return text }
        var out = text
        for m in matches.reversed() {
            guard let r = Range(m.range, in: out) else { continue }
            let raw = String(out[r])
            out.replaceSubrange(r, with: transform(raw))
        }
        return out
    }
}
