import Foundation

public struct FormatOutput: Sendable {
    public let primaryText: String
    public let primaryStyle: CandidateStyle
    public let candidates: [CandidateItem]
    public let edits: [TextEditItem]
    public let diffSegments: [DiffSegment]
    public let appliedReplacements: [AppliedReplacement]
    public let corrections: [CorrectionHint]
    public let recommendedIndex: Int
}

public enum ChineseFormatter {
    private static let protectedCommonWords: Set<String> = [
        "然后", "因为", "所以", "我们", "你们", "他们", "可以", "这个", "那个", "这些", "那些",
        "进行", "已经", "没有", "需要", "希望", "可能", "就是", "还是", "但是", "如果", "时候",
        "之前", "之后", "自己", "现在", "应该", "什么", "怎么", "一下", "一个", "一些", "问题",
        "工作", "时间", "大家", "觉得", "比较", "非常", "开始", "结束", "这样", "那样", "这里",
        "那里", "而且", "或者", "虽然", "不过", "其实", "大概", "基本", "目前", "今天", "明天",
        "昨天", "上午", "下午", "晚上", "直接", "完全", "自动", "本地", "系统", "中文", "不是",
        "不对", "不要", "不能", "不会", "不用", "无需", "禁止", "取消", "拒绝", "并非",
        "第一", "第二", "第三", "第四", "第五", "首先", "其次", "最后", "以上", "以下"
    ]

    public static let negationTokens: [String] = [
        "不可以", "不要", "不能", "不会", "不可", "不是", "不对", "没有", "从未",
        "无需", "不用", "并非", "禁止", "取消", "拒绝", "无法", "无须", "无", "切勿", "请勿", "别", "没", "未", "非", "不", "勿"
    ]

    static let commonSurnames: Set<Character> = Set(
        "赵钱孙李周吴郑王冯陈褚卫蒋沈韩杨朱秦尤许何吕施张孔曹严华金魏陶姜"
        + "谢邹喻柏水窦章云苏潘葛奚范彭郎鲁韦昌马苗凤花方俞任袁柳唐罗薛伍余"
        + "顾孟平黄和穆萧尹姚邵湛汪祁毛狄米贝明臧计成戴宋庞熊纪舒屈项祝董梁"
        + "杜阮蓝闵席季麻强贾路娄危江童颜郭梅盛林刁钟徐邱骆高夏蔡田樊胡凌霍"
        + "虞万支柯管卢莫房裘缪干解应宗丁宣邓郁单杭洪包诸左石崔吉龚程嵇邢滑"
        + "裴陆荣翁荀羊惠甄曲家封芮储靳汲邴糜松井段富巫乌焦巴弓牧隗山谷车侯"
        + "全班仰秋仲伊宫宁仇栾暴甘钭厉戎祖武符刘景詹束龙叶幸司韶郜黎蓟薄印"
        + "宿白怀蒲邰从鄂索咸籍赖卓蔺屠蒙池乔阴郁胥能苍双闻莘党翟谭贡劳逄姬"
        + "申扶堵冉宰郦雍郤璩桑桂濮牛寿通边扈燕冀郏浦尚农温别庄晏柴瞿阎充慕"
        + "连茹习宦艾鱼容向古易慎戈廖庾终暨居衡步都耿满弘匡国文寇广禄阙东欧"
    )

    static let personTitles: [String] = [
        "老师", "经理", "主任", "总监", "博士", "教授", "先生", "女士", "小姐",
        "同学", "医生", "大夫", "律师", "队长", "局长", "总", "工", "哥", "姐", "叔", "姨"
    ]

    private static let personIntroducers: Set<Character> = Set("找问给跟和让请由叫向对帮同约")

    // MARK: - Safety Inspection Helpers

    public static func containsNegation(_ text: String) -> Bool {
        negationTokens.contains { text.contains($0) }
    }

    public static func extractNumberSignatures(_ text: String) -> [String] {
        // Ignore common non-numeric idioms/brand names like "一下" or "千问" or model tags like "Qwen3".
        let cleaned = text
            .replacingOccurrences(of: "千问", with: "")
            .replacingOccurrences(of: "一下", with: "")
            .replacingOccurrences(of: "一样", with: "")
            .replacingOccurrences(of: "一般", with: "")
            .replacingOccurrences(of: "一起", with: "")
            .replacingOccurrences(of: "一直", with: "")
            .replacingOccurrences(of: "一定", with: "")
        let pattern = "[+−-]?[¥$€£]?\\d+(?:[.,:]\\d+)*%?|[零一二三四五六七八九十百千万亿两半]+"
        guard let regex = cachedRegex(pattern) else { return [] }
        let range = NSRange(cleaned.startIndex..<cleaned.endIndex, in: cleaned)
        return regex.matches(in: cleaned, range: range).compactMap { m in
            Range(m.range, in: cleaned).map { String(cleaned[$0]) }
        }
    }

    /// Returns a human-readable protection warning if replacing `original` with `replacement`
    /// modifies, drops, or adds numbers or negation words.
    public static func numberOrNegationRisk(from original: String, to replacement: String) -> String? {
        func negations(in text: String) -> [String] {
            let regex = cachedRegex(negationTokens.joined(separator: "|"))!
            return regex.matches(in: text, range: NSRange(text.startIndex..., in: text))
                .compactMap { Range($0.range, in: text).map { String(text[$0]) } }
        }
        let negA = negations(in: original)
        let negB = negations(in: replacement)
        if negA != negB {
            return uiText("涉及否定词变化，已保护原意")
        }
        let numA = extractNumberSignatures(original).map(normalizeNumeral)
        let numB = extractNumberSignatures(replacement).map(normalizeNumeral)
        if numA != numB {
            return uiText("涉及数字/时间变化，需人工确认")
        }
        return nil
    }

    private static func normalizeNumeral(_ s: String) -> String {
        let map: [Character: String] = [
            "零": "0", "一": "1", "二": "2", "两": "2", "三": "3", "四": "4",
            "五": "5", "六": "6", "七": "7", "八": "8", "九": "9"
        ]
        if s.count == 1, let ch = s.first, let mapped = map[ch] { return mapped }
        return s.lowercased()
    }

    public static func classifyAliasRisk(alias: String, entry: LexiconEntry) -> (EditRisk, String?) {
        if WordPack.shared?.hears(alias, as: entry.term) == true { return (.low, nil) }
        if let reason = numberOrNegationRisk(from: alias, to: entry.term) {
            return (.high, reason)
        }
        if entry.historyAliases?.contains(alias) == true { return (.low, nil) }
        // Pure-ASCII alias whose stripped letters differ from the stripped term letters (e.g. "A T I" vs "API")
        // could accidentally rewrite a different acronym like ATI; offer as a high-risk suggestion instead.
        let aliasCompact = alias.lowercased().filter { $0.isASCII && $0.isLetter }
        let termCompact = entry.term.lowercased().filter { $0.isASCII && $0.isLetter }
        let aliasIsPureASCII = alias.unicodeScalars.allSatisfy { $0.isASCII }
        let termIsPureASCII = entry.term.unicodeScalars.allSatisfy { $0.isASCII }
        if aliasIsPureASCII && termIsPureASCII && !aliasCompact.isEmpty && !termCompact.isEmpty {
            if aliasCompact != termCompact {
                return (.high, uiText("英文缩写拼写不同（\(alias) → \(entry.term)），请确认"))
            }
            return (.low, nil)
        }
        // Person/brand entries with purely CJK single/two-char aliases (e.g. "非书" -> "飞书")
        // are safer as a suggestion unless user explicitly taught them as custom.
        if entry.category == .peopleBrand && PinyinHelper.isPureCJK(alias) && alias.count <= 2 && entry.note != "由纠错自动学习" {
            return (.high, uiText("涉及人名/品牌词条，默认供确认"))
        }
        return (.low, nil)
    }

    /// Detects likely Chinese person names (e.g. "张总", "王老师", "给李明") so homophone hints don't mangle them.
    public static func likelyPersonNameRanges(in chars: [Character], peopleTerms: Set<String>) -> [Range<Int>] {
        var ranges: [Range<Int>] = []
        let n = chars.count

        // Known people/brand terms
        for term in peopleTerms where PinyinHelper.isPureCJK(term) && term.count >= 2 && term.count <= 4 {
            let tChars = Array(term)
            if n >= tChars.count {
                for i in 0...(n - tChars.count) {
                    if Array(chars[i..<(i + tChars.count)]) == tChars {
                        ranges.append(i..<(i + tChars.count))
                    }
                }
            }
        }

        // Surname + title (e.g. 张总, 王老师, 李经理)
        for i in 0..<n where commonSurnames.contains(chars[i]) {
            for title in personTitles {
                let tLen = title.count
                if i + 1 + tLen <= n {
                    let slice = String(chars[(i + 1)..<(i + 1 + tLen)])
                    if slice == title {
                        ranges.append(i..<(i + 1 + tLen))
                    }
                }
            }
            // Introducer + surname + 1..2 CJK chars (e.g. 找李明, 给陈小华)
            let introduced = i >= 1 && personIntroducers.contains(chars[i - 1])
            let standalone = (i == 0 || chars[i - 1].isWhitespace || chars[i - 1].isPunctuation)
                && [2, 3].contains { k in
                    i + k <= n && (i + k == n || chars[i + k].isWhitespace || chars[i + k].isPunctuation)
                }
            if introduced || standalone {
                let end2 = min(n, i + 2)
                if end2 - i == 2 && !protectedCommonWords.contains(String(chars[i..<end2])) && PinyinHelper.isPureCJK(String(chars[i..<end2])) {
                    ranges.append(i..<end2)
                }
                let end3 = min(n, i + 3)
                if end3 - i == 3 && PinyinHelper.isPureCJK(String(chars[i..<end3])) {
                    if !protectedCommonWords.contains(String(chars[(i + 1)..<end3])) {
                        ranges.append(i..<end3)
                    }
                }
            }
        }
        return ranges
    }

    // MARK: - Main Formatting Entrypoint

    public static func format(
        rawText: String,
        scene: SceneMode,
        settings: AppSettings,
        entries: [LexiconEntry],
        externalPolishedText: String? = nil,
        action: DictationAction? = nil,
        context: SpellingContext = .init()
    ) -> FormatOutput {
        let trimmedRaw = rawText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedRaw.isEmpty else {
            return FormatOutput(
                primaryText: "",
                primaryStyle: .raw,
                candidates: [],
                edits: [],
                diffSegments: [],
                appliedReplacements: [],
                corrections: [],
                recommendedIndex: 0
            )
        }

        let language = action?.language
        let effectiveScene: SceneMode = (scene == .auto) ? .general : scene
        let codingMode = (effectiveScene == .coding)
        let context = settings.useWindowContext && settings.fixSoundAlikes && !codingMode && language == nil
            ? context : SpellingContext()

        var edits: [TextEditItem] = []
        var working = trimmedRaw
        var editSeq = 0

        func nextID(_ prefix: String) -> String {
            editSeq += 1
            return "\(prefix)-\(editSeq)"
        }

        // Step 1: Collect alias matches (low-risk auto-applied, high-risk suggested only;
        // in coding mode, ASCII case-only aliases stay suggestion-only so package/symbol names are not altered).
        let aliasPlan = collectAliasEdits(in: working, entries: entries)
        for item in aliasPlan {
            var e = item
            e.id = nextID("alias")
            let isCaseOnlyASCII = e.original.unicodeScalars.allSatisfy(\.isASCII)
                && e.replacement.unicodeScalars.allSatisfy(\.isASCII)
                && e.original.caseInsensitiveCompare(e.replacement) == .orderedSame
            if (e.risk == .high && !settings.autoApplyHighRiskEdits) || (codingMode && isCaseOnlyASCII) {
                e.applied = false
            } else {
                e.applied = true
            }
            edits.append(e)
        }
        let sounds = soundEdits(in: working, entries: entries, settings: settings, aliases: aliasPlan, context: context)
        for var item in sounds {
            item.id = nextID("sound")
            edits.append(item)
        }

        working = applyingAliases(edits, to: working)
        let afterSafeAliases = working

        // Step 2: Filler word stripping (record each distinct removal so user can undo individually)
        if settings.removeFillers {
            let fillerEdits = collectFillerEdits(in: working)
            for var fe in fillerEdits {
                fe.id = nextID("filler")
                if let range = editRange(fe, in: working), range != working.startIndex..<working.endIndex {
                    working.replaceSubrange(range, with: fe.replacement)
                    fe.applied = true
                    edits.append(fe)
                }
            }
        }

        // Step 3: Self-correction detection — HIGH RISK by default (suggest instead of silently overwriting!)
        var selfCorrectedPreview: String? = nil
        if settings.applySelfCorrection {
            let scEdits = collectSelfCorrectionEdits(in: working)
            if !scEdits.isEmpty {
                var scWorking = working
                for var sc in scEdits {
                    sc.id = nextID("repair")
                    let shouldAuto = settings.autoApplyHighRiskEdits
                    sc.applied = shouldAuto
                    if let range = editRange(sc, in: scWorking) {
                        scWorking.replaceSubrange(range, with: sc.replacement)
                    }
                    if shouldAuto, let range = editRange(sc, in: working) {
                        working.replaceSubrange(range, with: sc.replacement)
                    }
                    edits.append(sc)
                }
                if scWorking != working {
                    selfCorrectedPreview = finalizeTypography(scWorking, settings: settings, codingMode: codingMode)
                }
            }
        }

        // Step 4: Punctuation & CJK-ASCII spacing (protects URLs, emails, paths, code, decimals)
        let beforeTypo = working
        let afterTypo = finalizeTypography(beforeTypo, settings: settings, codingMode: codingMode)
        if afterTypo != beforeTypo {
            edits.append(TextEditItem(
                id: nextID("typo"),
                kind: .punctuationAndSpacing,
                risk: .low,
                original: beforeTypo,
                replacement: afterTypo,
                reason: uiText("规范中英混排空格与标点"),
                applied: true
            ))
            working = afterTypo
        }

        // Step 5: Enumeration auto-bulleting (medium risk, undoable back to single paragraph)
        var bulletedText: String? = nil
        if settings.autoBulletedList, let bulleted = formatEnumeration(working), bulleted != working {
            bulletedText = bulleted
            let autoBullet = (effectiveScene == .notes || effectiveScene == .general)
            edits.append(TextEditItem(
                id: nextID("enum"),
                kind: .enumeration,
                risk: .medium,
                original: working,
                replacement: bulleted,
                reason: uiText("检测到「第一/第二/…」分点结构"),
                applied: autoBullet
            ))
            if autoBullet {
                working = bulleted
            }
        }

        let wasBulleted = (bulletedText != nil && working == bulletedText)

        // Step 6: Punctuation style or chat-mode trailing period removal (low risk, undoable)
        let effectivePunct = settings.effectivePunctuationStyle(for: effectiveScene)
        var addedPunctStyleEdit = false
        if effectivePunct != .standard {
            let styled = applyPunctuationStyle(working, style: effectivePunct)
            if styled != working {
                edits.append(TextEditItem(
                    id: nextID("punct"),
                    kind: .tonePolish,
                    risk: .low,
                    original: working,
                    replacement: styled,
                    reason: effectivePunct == .spaced ? uiText("空格断句（聊天风）") : uiText("极简留空（无标点）"),
                    applied: true
                ))
                working = styled
                addedPunctStyleEdit = true
            }
        } else if effectiveScene == .chat {
            let trimmedPeriod = dropSingleSentenceTrailingPeriod(working)
            if trimmedPeriod != working {
                edits.append(TextEditItem(
                    id: nextID("chat"),
                    kind: .tonePolish,
                    risk: .low,
                    original: working,
                    replacement: trimmedPeriod,
                    reason: uiText("聊天场景省略单句末尾句号"),
                    applied: true
                ))
                working = trimmedPeriod
            }
        }

        // Step 7: External LLM rewrite — decouple adoption from `autoApplyHighRiskEdits` because
        // `externalPolishedText` is only supplied when the user explicitly enabled AI polish or clicked "深度整理".
        // Store normalized pre-punctuation-style AI text on the `.llmRewrite` edit so toggling `.tonePolish`
        // (spaced/minimal punctuation) off in the HUD cleanly restores standard punctuation!
        let ruleWorking = working
        let normalizedAI = externalPolishedText.flatMap { text -> String? in
            let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
            return trimmed.isEmpty ? nil : finalizeTypography(trimmed, settings: settings, codingMode: codingMode)
        }
        // Never put a Chinese spelling back into a translation, where the name is written differently on purpose.
        let spellings = language == nil ? entries : entries.filter { !$0.term.unicodeScalars.contains(where: PinyinHelper.isCJKScalar) }
        let restorations = normalizedAI.map { result in
            spellingEdits(in: result, prepared: afterSafeAliases, entries: spellings, coding: codingMode,
                          restoreIsolatedName: language == nil && settings.fixSoundAlikes,
                          contextual: context.isEmpty ? [] : sounds.filter { context.rank($0.replacement) > 0 })
        } ?? []
        let aiPunct = settings.effectivePunctuationStyle(for: effectiveScene, action: action)
        let externalNormalized = normalizedAI.map { applyingAliases(restorations, to: $0) }
        let externalClean = externalNormalized.map { norm -> String in
            aiPunct == .standard ? norm : applyPunctuationStyle(norm, style: aiPunct)
        }
        var llmApplied = false
        // Agreeing with the local spelling is a successful reply, too. Do not
        // manufacture a rewrite edit for it or report a rejected polish in the HUD.
        if action != nil || restorations.isEmpty, let ext = externalClean, !ext.isEmpty, ext == ruleWorking,
           language.flatMap({ translationReviewNote(ext, language: $0) }) == nil {
            llmApplied = true
        } else if let extNorm = externalNormalized, let ext = externalClean, !ext.isEmpty, ext != ruleWorking || !restorations.isEmpty {
            let qualityNote: String?
            if let language {
                qualityNote = translationReviewNote(extNorm, language: language)
            } else if effectiveCharCount(extNorm) == 0 {
                qualityNote = uiText("润色结果为空")
            } else if let note = languageReviewNote(from: afterSafeAliases, to: extNorm,
                                                    instruction: settings.rewriteCustomInstruction) {
                // Recheck only a possible language switch. A learned bilingual name can
                // legitimately change script. Do not scan the dictionary twice otherwise.
                let read = adoptingHints(soundHints(in: afterSafeAliases, entries: entries, settings: settings),
                                         in: afterSafeAliases, from: extNorm)
                qualityNote = read == afterSafeAliases ? note : languageReviewNote(
                    from: read, to: extNorm, instruction: settings.rewriteCustomInstruction
                )
            } else {
                qualityNote = nil
            }
            let isAcceptable = (qualityNote == nil)
            edits.append(TextEditItem(
                id: nextID("llm"),
                kind: .llmRewrite,
                risk: .high,
                original: ruleWorking,
                replacement: isAcceptable ? (normalizedAI ?? extNorm) : extNorm,
                reason: language.map { isAcceptable ? uiText("翻译成 \($0.title)") : uiText("翻译（\(qualityNote!)）") }
                    ?? (isAcceptable ? uiText("AI 语义润色") : uiText("AI 润色（\(qualityNote!)）")),
                applied: isAcceptable,
                protectionNote: qualityNote
            ))
            if isAcceptable {
                for var correction in restorations {
                    correction.kind = .termRestoration
                    correction.id = nextID("spelling")
                    correction.reason = correction.kind.label
                    edits.append(correction)
                }
                if aiPunct != .standard && !addedPunctStyleEdit && ext != extNorm {
                    edits.append(TextEditItem(
                        id: nextID("punct"),
                        kind: .tonePolish,
                        risk: .low,
                        original: extNorm,
                        replacement: ext,
                        reason: aiPunct == .spaced ? uiText("空格断句（聊天风）") : uiText("极简留空（无标点）"),
                        applied: true
                    ))
                }
                working = ext
                llmApplied = true
            }
        }

        // Step 8: Homophone & near-homophone suggestions (NEVER silently applied)
        // Both hints below read Chinese speech. A translation was written, not heard.
        let translated = language != nil && llmApplied
        let corrections = settings.enableHomophoneHints && !translated
            ? findCorrectionHints(in: working, entries: entries, allowFuzzy: settings.enableFuzzyPinyin)
            : []
        for hint in corrections {
            let riskNote = numberOrNegationRisk(from: hint.original, to: hint.replacement)
            guard riskNote == nil else { continue }
            // Avoid duplicating an existing suggestion for the exact same pair
            let already = edits.contains { $0.original == hint.original && $0.replacement == hint.replacement }
            if !already {
                edits.append(TextEditItem(
                    id: nextID("homo"),
                    kind: .homophone,
                    risk: .high,
                    original: hint.original,
                    replacement: hint.replacement,
                    reason: hint.reason.label,
                    applied: false,
                    protectionNote: hint.reason == .fuzzyPinyin ? uiText("模糊音近音，请人工确认") : uiText("同音词候选，未自动覆盖"),
                    learnablePair: true
                ))
            }
        }

        // ITN is intentionally suggestion-only, even with automatic high-risk edits enabled.
        for var suggestion in translated ? [] : spokenNumberSuggestions(in: working, addSpacing: settings.autoSpaceCJK) {
            suggestion.id = nextID("number")
            edits.append(suggestion)
        }

        // Build clean, non-redundant candidate list
        let primaryText = working.isEmpty ? trimmedRaw : working
        let ruleStyle: CandidateStyle = wasBulleted
            ? .bulleted
            : (effectiveScene == .chat ? .concise : (effectiveScene == .coding ? .corrected : .polished))
        let primaryStyle: CandidateStyle = llmApplied ? .aiPolished : ruleStyle

        let styleForAlt: (String) -> String = { text in
            effectivePunct == .standard ? text : applyPunctuationStyle(text, style: effectivePunct)
        }
        let correctedOnly = styleForAlt(finalizeTypography(afterSafeAliases, settings: settings, codingMode: codingMode))
        let concise = styleForAlt(makeConcise(afterTypo, isChat: effectiveScene == .chat))
        let formal = styleForAlt(makeFormal(afterTypo))
        let styledBulleted = bulletedText.map(styleForAlt)
        let styledSelfCorrected = selfCorrectedPreview.map(styleForAlt)

        var rawCandidates: [(CandidateStyle, String, Bool, String?)] = [
            (primaryStyle, primaryText, false, translated ? uiText("译文") : llmApplied ? uiText("AI 润色") : buildPrimaryNote(edits: edits))
        ]
        if llmApplied && ruleWorking != primaryText {
            rawCandidates.append((.polished, ruleWorking, false, translated ? uiText("未翻译") : uiText("本地规则整理")))
        }
        if let sc = styledSelfCorrected {
            rawCandidates.append((.selfCorrected, sc, true, uiText("已删除改口前句 · 请核对原意")))
        }
        if let ext = externalClean, !ext.isEmpty, !llmApplied {
            rawCandidates.append((.aiPolished, ext, true, language == nil ? uiText("AI 润色 · 请核对") : uiText("译文 · 请核对")))
        }
        if let b = styledBulleted, b != primaryText {
            rawCandidates.append((.bulleted, b, false, uiText("分点列表")))
        }
        if concise != primaryText {
            rawCandidates.append((.concise, concise, false, uiText("更精简")))
        }
        if formal != primaryText {
            rawCandidates.append((.formal, formal, true, uiText("书面正式 · 用词略有替换")))
        }
        if correctedOnly != primaryText {
            rawCandidates.append((.corrected, correctedOnly, false, uiText("保留口语")))
        }
        if trimmedRaw != primaryText {
            rawCandidates.append((.raw, trimmedRaw, false, uiText("原始听写")))
        }
        if translated {
            // Rewordings of the original are no alternative to a translation. The original itself stays.
            rawCandidates.removeAll { [.selfCorrected, .bulleted, .concise, .formal, .corrected].contains($0.0) }
        }

        var items: [CandidateItem] = []
        for (style, text, isHighRisk, note) in rawCandidates {
            let clean = text.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !clean.isEmpty else { continue }
            if items.contains(where: { $0.text == clean }) { continue }
            // Suppress near-duplicate long alternatives (e.g. only differing by one comma or whitespace),
            // always keeping `raw`, `selfCorrected`, and `bulleted` when explicitly distinct.
            let bypassSim = (style == .raw || style == .selfCorrected || style == .bulleted || style == .formal || style == .aiPolished || (llmApplied && style == .polished))
            if !bypassSim && clean.count > 22 {
                let tooClose = items.contains { existing in
                    existing.text.count > 22 && TextDiff.normalizedSimilarity(existing.text, clean) >= 0.94
                }
                if tooClose { continue }
            }
            let rank = items.count + 1
            items.append(CandidateItem(
                rank: rank,
                style: style,
                text: clean,
                isRecommended: rank == 1,
                isHighRisk: isHighRisk,
                note: note
            ))
            if items.count >= 5 { break }
        }

        let appliedReplacements = edits
            .filter { $0.applied && $0.kind == .aliasCorrection }
            .map { AppliedReplacement(original: $0.original, replacement: $0.replacement) }

        return FormatOutput(
            primaryText: primaryText,
            primaryStyle: primaryStyle,
            candidates: items,
            edits: edits,
            diffSegments: TextDiff.diff(from: trimmedRaw, to: primaryText),
            appliedReplacements: appliedReplacements,
            corrections: corrections,
            recommendedIndex: 0
        )
    }

    /// Recomputes text deterministically from `rawText` and the user's current `applied` toggles on `edits`.
    public static func recomputeText(
        rawText: String,
        edits: [TextEditItem],
        settings: AppSettings,
        scene: SceneMode,
        action: DictationAction? = nil
    ) -> String {
        var text = rawText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard edits.contains(where: \.applied) else { return rawText }
        let codingMode = scene == .coding
        if let llm = edits.first(where: { $0.kind == .llmRewrite && $0.applied }) {
            // Start from the accepted normalized LLM rewrite, layer homophone suggestions,
            // then re-apply active punctuation style so users can independently undo spaced/minimal punctuation.
            text = applyingAliases(edits, to: llm.replacement, kind: .termRestoration)
            for edit in edits where edit.applied && edit.kind == .homophone {
                text = replaceExactOnceOrAll(in: text, original: edit.original, replacement: edit.replacement)
            }
            let effectivePunct = settings.effectivePunctuationStyle(for: scene, action: action)
            if effectivePunct != .standard {
                let toneEdit = edits.first(where: { $0.kind == .tonePolish })
                if toneEdit == nil || toneEdit?.applied == true {
                    text = applyPunctuationStyle(text, style: effectivePunct)
                }
            }
        } else {
            text = applyingAliases(edits, to: text)

            // Replay active edits against the same source used to plan them.
            for edit in edits where edit.applied {
                switch edit.kind {
                case .homophone:
                    text = replaceExactOnceOrAll(in: text, original: edit.original, replacement: edit.replacement)
                case .fillerRemoval, .selfCorrection:
                    if let range = editRange(edit, in: text) {
                        text.replaceSubrange(range, with: edit.replacement)
                    }
                case .aliasCorrection, .termRestoration, .punctuationAndSpacing, .enumeration, .tonePolish, .llmRewrite, .spokenNumber:
                    break
                }
            }

            // 2. Re-run punctuation/spacing if that edit is active
            if edits.contains(where: { $0.kind == .punctuationAndSpacing && $0.applied }) {
                text = finalizeTypography(text, settings: settings, codingMode: codingMode)
            }

            // 3. Re-apply enumeration if active
            if edits.contains(where: { $0.kind == .enumeration && $0.applied }),
               let bulleted = formatEnumeration(text) {
                text = bulleted
            }

            // 4. Re-apply punctuation style or chat trailing period trim if active
            if edits.contains(where: { $0.kind == .tonePolish && $0.applied }) {
                let effectivePunct = settings.effectivePunctuationStyle(for: scene)
                if effectivePunct == .standard {
                    text = dropSingleSentenceTrailingPeriod(text)
                } else {
                    text = applyPunctuationStyle(text, style: effectivePunct)
                }
            }
        }

        for edit in edits where edit.kind == .spokenNumber && edit.applied {
            if let range = editRange(edit, in: text) {
                text.replaceSubrange(range, with: edit.replacement)
            }
        }
        return text.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    private static func spokenNumberSuggestions(in text: String, addSpacing: Bool) -> [TextEditItem] {
        guard text.contains("百分之") || text.contains("端口") || text.contains("版本") else { return [] }
        let integer = "[零〇一二两三四五六七八九十百千万]{1,10}"
        let fraction = "[零〇一二三四五六七八九]{1,8}"
        let pattern = "(?:百分之(\(integer))|端口(\(integer))|(?<![零〇一二两三四五六七八九十百千万亿点])(\(integer))点(\(fraction))版本)(?![零〇一二两三四五六七八九十百千万亿点])"
        guard let regex = cachedRegex(pattern) else { return [] }
        let parser = NumberFormatter()
        parser.locale = Locale(identifier: "zh_CN")
        parser.numberStyle = .spellOut
        func canonical(_ s: String) -> String {
            s.replacingOccurrences(of: "〇", with: "零").replacingOccurrences(of: "两", with: "二")
        }
        let blocked = protectedRanges(text)
        var suggestions: [TextEditItem] = []
        for match in regex.matches(in: text, range: NSRange(text.startIndex..., in: text)) {
            guard !blocked.contains(where: { NSIntersectionRange($0, match.range).length > 0 }),
                  let r = Range(match.range, in: text),
                  let group = (1...3).first(where: { match.range(at: $0).location != NSNotFound }),
                  let numberRange = Range(match.range(at: group), in: text) else { continue }
            let spoken = canonical(String(text[numberRange]))
            guard let parsed = parser.number(from: spoken), let roundTrip = parser.string(from: parsed),
                  canonical(roundTrip) == spoken, (0...65535).contains(parsed.intValue) else { continue }
            var replacement: String
            switch group {
            case 1: replacement = "\(parsed.intValue)%"
            case 2: replacement = "端口" + (addSpacing ? " " : "") + String(parsed.intValue)
            default:
                guard let decimal = Range(match.range(at: 4), in: text) else { continue }
                let digits = canonical(String(text[decimal])).map { normalizeNumeral(String($0)) }.joined()
                replacement = "\(parsed.intValue).\(digits)" + (addSpacing ? " " : "") + "版本"
            }
            if addSpacing, group != 2, let left = text[..<r.lowerBound].last, PinyinHelper.isPureCJK(String(left)) {
                replacement = " " + replacement
            }
            if addSpacing, group != 3, let right = text[r.upperBound...].first, PinyinHelper.isPureCJK(String(right)) {
                replacement += " "
            }
            let original = String(text[r])
            let literal = try! NSRegularExpression(pattern: NSRegularExpression.escapedPattern(for: original))
            guard availableRanges(literal, in: text, excluding: blocked).count == 1 else { continue }
            suggestions.append(TextEditItem(id: "", kind: .spokenNumber, risk: .high, original: original,
                                            replacement: replacement, reason: uiText("口述数字转写，请核对"),
                                            applied: false, protectionNote: uiText("仅建议，确认后替换")))
        }
        return suggestions
    }

    private static func buildPrimaryNote(edits: [TextEditItem]) -> String {
        let appliedCount = edits.filter(\.applied).count
        let suggestedCount = edits.filter { !$0.applied }.count
        if appliedCount == 0 && suggestedCount == 0 { return uiText("无需改动") }
        if appliedCount > 0 && suggestedCount > 0 { return uiText("已自动处理 \(appliedCount) 处 · 另有 \(suggestedCount) 项建议") }
        if appliedCount > 0 { return uiText("已安全处理 \(appliedCount) 处 · 可逐项撤销") }
        return uiText("保留原文 · 有 \(suggestedCount) 项待确认建议")
    }

    // MARK: - Protected Span Masking (URLs, emails, paths, code, decimals, IPs)

    private struct ProtectedMask {
        let masked: String
        let tokens: [(placeholder: String, original: String)]

        func restore(_ text: String) -> String {
            var out = text
            for (ph, orig) in tokens {
                out = out.replacingOccurrences(of: ph, with: orig)
            }
            return out
        }
    }

    // One pass on the original string, so overlapping URL/code/path patterns never
    // capture a placeholder emitted for another match.
    // A suffix of a failed email or identifier prefix cannot succeed either.
    // Start once per run, including immediately after an earlier protected span (\G).
    private static let emailPattern = #"(?:\G|(?<![A-Za-z0-9._%+-]))[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}"#
    private static let identifierPattern = #"(?:\G|(?<![A-Za-z0-9]))[A-Za-z0-9]+_[A-Za-z0-9_]+"#

    private static let protectedPattern = try! NSRegularExpression(pattern: [
        #"\x60{3}[\s\S]*?\x60{3}|\x60[^\x60]*\x60"#,
        #"“[^”]*”|「[^」]*」|『[^』]*』|"[^"\n]*""#,
        #"https?://[^\s，。！？；：、)」”]+"#,
        emailPattern,
        #"(?:[~.]?/|[A-Za-z]:\\)[\p{L}0-9._~:/\\-]+"#,
        #"\d{1,3}(?:\.\d{1,3}){3}(?::\d+)?"#,
        identifierPattern
    ].joined(separator: "|"), options: [.caseInsensitive])

    static func protectedRanges(_ text: String) -> [NSRange] {
        let ns = text as NSString
        var out: [NSRange] = [], from = 0
        while from < ns.length, let m = protectedPattern.firstMatch(in: text, range: NSRange(location: from, length: ns.length - from))?.range {
            var kept = m
            // "前端/后端", "1/3的人": a slash right after a word is "or", not the start of a path.
            if ns.character(at: m.location) == 47, m.location > 0, let prev = Unicode.Scalar(ns.character(at: m.location - 1)),
               CharacterSet.alphanumerics.contains(prev) {
                let tail = ns.substring(with: m).dropFirst().prefix(while: \.isASCII).utf16.count
                if tail == 0 { from = m.location + 1; continue }
                if prev.isASCII { kept.length = 1 + tail }
            }
            out.append(kept); from = kept.location + max(kept.length, 1)
        }
        return out
    }

    private static func maskProtectedSpans(_ text: String) -> ProtectedMask {
        var result = text
        var tokens: [(String, String)] = []
        var prefix = "\u{E000}P"
        while text.contains(prefix) { prefix += "P" }
        for match in protectedRanges(text).reversed() {
            guard let range = Range(match, in: result) else { continue }
            let placeholder = "\(prefix)\(tokens.count)\u{E001}"
            tokens.append((placeholder, String(result[range])))
            result.replaceSubrange(range, with: placeholder)
        }
        return ProtectedMask(masked: result, tokens: tokens)
    }

    private static func availableRanges(_ regex: NSRegularExpression, in text: String,
                                        excluding blocked: [NSRange]) -> [NSRange] {
        regex.matches(in: text, range: NSRange(text.startIndex..., in: text)).map(\.range).filter { match in
            !blocked.contains { NSIntersectionRange($0, match).length > 0 }
        }
    }

    static func nameRanges(in text: String, people: Set<String> = []) -> [NSRange] {
        let chars = Array(text)
        let indices = Array(text.indices) + [text.endIndex]
        return likelyPersonNameRanges(in: chars, peopleTerms: people).map {
            NSRange(indices[$0.lowerBound]..<indices[$0.upperBound], in: text)
        }
    }

    private static func editRange(_ edit: TextEditItem, in text: String) -> Range<String.Index>? {
        guard !edit.original.isEmpty,
              let regex = try? NSRegularExpression(pattern: NSRegularExpression.escapedPattern(for: edit.original)) else {
            return nil
        }
        let ranges = availableRanges(regex, in: text, excluding: protectedRanges(text))
        let index = edit.occurrenceFromEnd.map { ranges.count - 1 - $0 } ?? 0
        guard ranges.indices.contains(index) else { return nil }
        return Range(ranges[index], in: text)
    }

    public static func finalizeTypography(_ text: String, settings: AppSettings, codingMode: Bool) -> String {
        let mask = maskProtectedSpans(text)
        var out = mask.masked
        if settings.normalizePunctuation {
            out = normalizePunctuation(out, codingMode: codingMode)
        }
        if settings.autoSpaceCJK {
            out = applyCJKSpacing(out)
        }
        out = cleanupWhitespace(out)
        return mask.restore(out)
    }

    // MARK: - 1. Lexicon Alias Replacement

    /// Keep the model's wording, including its omissions and self-corrections.
    /// Only reconcile names actually present in the input, never the entire lexicon.
    private static func spellingEdits(in result: String, prepared: String, entries: [LexiconEntry],
                                      coding: Bool, restoreIsolatedName: Bool, contextual: [TextEditItem]) -> [TextEditItem] {
        guard !coding else { return [] }
        let blocked = protectedRanges(prepared)
        let initials = Set(prepared)
        let alreadyProtected = protectedRanges(result)
        var missing: [String: Int] = [:]
        let active = entries.filter { entry in
            guard entry.enabled, let first = entry.term.first, initials.contains(first), prepared.contains(entry.term),
                  let re = makeAliasRegex(entry.term) else { return false }
            func exactCount(_ text: String, _ excluded: [NSRange]) -> Int {
                availableRanges(re, in: text, excluding: excluded).filter { match in
                    Range(match, in: text).map { text[$0] == entry.term } == true
                }.count
            }
            let count = exactCount(prepared, blocked) - exactCount(result, alreadyProtected)
            guard count > 0 else { return false }
            missing[entry.term] = count
            return true
        }
        var edits = collectAliasEdits(in: result, entries: active, restoring: true).filter(\.applied)
        // The model did not see our window matches. Reconcile only the exact mishearing
        // still present in its reply, never add omitted words or change extra repetitions.
        if !contextual.isEmpty {
            var excluded = alreadyProtected + edits.flatMap { $0.aliasRanges ?? [] }
            for var item in contextual where missing[item.replacement] != nil {
                guard let regex = makeAliasRegex(item.original) else { continue }
                let ranges = availableRanges(regex, in: result, excluding: excluded)
                let heard = contextual.filter { $0.original == item.original && $0.replacement == item.replacement }
                    .reduce(0) { $0 + ($1.aliasRanges?.count ?? 0) }
                guard !ranges.isEmpty, ranges.count <= heard else { continue }
                item.aliasRanges = ranges
                edits.append(item)
                excluded.append(contentsOf: ranges)
            }
        }
        // Polishing sometimes respells a single name even after the raw transcript was fixed.
        if restoreIsolatedName, edits.isEmpty, active.count == 1,
           prepared.trimmingCharacters(in: .whitespacesAndNewlines.union(CharacterSet(charactersIn: ".,!?。，！？"))) == active[0].term,
           let words = CommonWords.shared,
           let fix = SoundAlike.isolatedName(in: result, entries: entries, words: words, blocked: alreadyProtected),
           fix.replacement == active[0].term { return [fix] }
        // If the model also used a legitimate homonym, don't replace every occurrence.
        let totals = Dictionary(grouping: edits, by: \.replacement).mapValues { group in
            group.reduce(0) { $0 + ($1.aliasRanges?.count ?? 0) }
        }
        return edits.filter { totals[$0.replacement, default: 0] <= missing[$0.replacement, default: 0] }
    }

    /// Generate spelling variants only at a confirmed word boundary. Never use
    /// the Latin stem alone as an alias for a longer name.
    private static func variants(of alias: String, for term: String) -> [String] {
        guard term.allSatisfy({ $0.isASCII && $0.isLetter }) else { return [] }
        let stem = String(alias.prefix { $0.isASCII && $0.isLetter })
        guard stem.count >= 2, stem.count < term.count, term.lowercased().hasPrefix(stem.lowercased()) else { return [] }
        let tail = String(alias.dropFirst(stem.count).drop(while: { " .-·".contains($0) }))
        let suffix = String(term.dropFirst(stem.count))
        let mixed = PinyinHelper.isPureCJK(tail) && (1...4).contains(tail.count)
        guard mixed || tail.lowercased() == suffix.lowercased() else { return [] }
        var forms = [stem + " " + suffix, stem + "." + suffix]
        if mixed { forms += [stem + tail, stem + " " + tail] }
        return forms
    }

    // A learned phrase may straddle a different word in the new sentence.
    // Compare spans, so a separate occurrence in the same line still matches.
    private static let phraseBoundaries = try! NSRegularExpression(pattern:
        #"(?:等待|把握|找准|抓住|错过|选择|寻找|最佳|合适的)时机|度量|度数|度假|库文件|库函数|库目录|库存|\b(?:can|could|would|will|does|did|should|might|must)\s+[A-Za-z]+\s+do\b"#,
        options: [.caseInsensitive])

    static func collectAliasEdits(in text: String, entries: [LexiconEntry], restoring: Bool = false) -> [TextEditItem] {
        var pairs: [(alias: String, entry: LexiconEntry)] = []
        let lower = FastText(text.lowercased())
        let initials = Set(text.lowercased().unicodeScalars)
        var generated: [(String, LexiconEntry)] = []
        for entry in entries where entry.enabled {
            let learned = entry.historyAliases ?? []
            for alias in entry.aliases where !alias.isEmpty {
                if let first = alias.unicodeScalars.first, PinyinHelper.isCJKScalar(first),
                   !initials.contains(first) { continue }
                // Avoid compiling regexes for thousands of unrelated aliases.
                if lower.contains(alias.lowercased()) { pairs.append((alias, entry)) }
                if restoring || learned.contains(alias) {
                    for form in variants(of: alias, for: entry.term) where lower.contains(form.lowercased()) {
                        generated.append((form, entry))
                    }
                }
            }
            if (restoring || !learned.isEmpty), entry.term.count >= 2,
               entry.term.allSatisfy({ $0.isASCII && $0.isLetter }) {
                if lower.contains(entry.term.lowercased()) { generated.append((entry.term.lowercased(), entry)) }
                if restoring && entry.term.count <= 8 && entry.term == entry.term.uppercased() {
                    let letters = entry.term.map(String.init).joined(separator: " ")
                    if lower.contains(letters.lowercased()) { generated.append((letters, entry)) }
                }
            }
        }
        if !generated.isEmpty {
            let explicit = Set(pairs.map { $0.alias.lowercased() })
            for (alias, entry) in generated where !explicit.contains(alias.lowercased()) {
                pairs.append((alias, entry))
            }
        }
        guard !pairs.isEmpty else { return [] }
        pairs.sort { lhs, rhs in
            if lhs.alias.count != rhs.alias.count { return lhs.alias.count > rhs.alias.count }
            return lhs.alias < rhs.alias
        }

        let people = Set(entries.filter { $0.category == .peopleBrand }.map(\.term))
        var blocked = protectedRanges(text)
        let names = nameRanges(in: text, people: people)
        let contexts = phraseBoundaries.matches(in: text, range: NSRange(text.startIndex..., in: text)).map(\.range)
        var results: [TextEditItem] = []
        var seenPairs = Set<String>()

        for (alias, entry) in pairs {
            if entry.rejectedAliases?.contains(where: { $0.caseInsensitiveCompare(alias) == .orderedSame }) == true { continue }
            let key = "\(alias.lowercased())->\(entry.term)"
            guard seenPairs.insert(key).inserted, let regex = makeAliasRegex(alias) else { continue }
            let taught = entry.historyAliases?.contains(alias) == true   // the owner corrected this exact word before
            let matches = availableRanges(regex, in: text, excluding: taught ? blocked : blocked + names).filter { match in
                guard let r = Range(match, in: text) else { return false }
                if !taught && isPlainEnglish(alias, after: text[..<r.lowerBound]) { return false }
                // “Rust is fast.” is how a sentence starts, also when the lexicon has “rust”.
                if alias == entry.term, text[r].first?.isUppercase == true, text[r].dropFirst().allSatisfy(\.isLowercase),
                   SentenceStart.follows(text[..<r.lowerBound]), CommonWords.shared?.kind(of: alias) == .word { return false }
                if entry.historyAliases?.isEmpty == false || restoring {
                    if contexts.contains(where: { context in
                        let overlap = NSIntersectionRange(context, match).length
                        return overlap > 0 && overlap < context.length
                    }) { return false }
                }
                return String(text[r]) != entry.term
            }
            guard !matches.isEmpty else { continue }
            blocked.append(contentsOf: matches)

            let (risk, note) = classifyAliasRisk(alias: alias, entry: entry)
            results.append(TextEditItem(
                id: "",
                kind: .aliasCorrection,
                risk: risk,
                original: alias,
                replacement: entry.term,
                reason: risk == .high ? uiText("高风险词库别名（未自动替换）") : uiText("词库别名自动校正"),
                applied: risk != .high,
                protectionNote: note,
                learnablePair: false
            ))

            results[results.count - 1].aliasRanges = matches
        }
        return results
    }

    /// “the cursor” and “to type less” are plain English, not the products.
    private static let plainEnglish: [String: Set<String>] = [
        "cursor": ["the", "a", "your", "my", "this", "that", "mouse", "text", "blinking"],
        "type less": ["to", "can", "will", "could", "should", "must", "you", "we", "they", "and", "or", "not", "just"]
    ]

    private static func isPlainEnglish(_ alias: String, after text: Substring) -> Bool {
        guard let words = plainEnglish[alias.lowercased()] else { return false }
        let word = text.reversed().drop { $0 == " " }.prefix { $0.isASCII && $0.isLetter }
        return words.contains(String(word.reversed()).lowercased())
    }

    static func makeAliasRegex(_ alias: String) -> NSRegularExpression? {
        let escaped = NSRegularExpression.escapedPattern(for: alias)
        let startsASCII = alias.unicodeScalars.first.map(isASCIIWord) ?? false
        let endsASCII = alias.unicodeScalars.last.map(isASCIIWord) ?? false
        let prefix = startsASCII ? "(?<![A-Za-z0-9_.@/-])" : ""
        let suffix = endsASCII ? "(?![A-Za-z0-9_@/-]|\\.[A-Za-z0-9])" : ""
        let options: NSRegularExpression.Options = alias.unicodeScalars.contains(where: isASCIIWord) ? [.caseInsensitive] : []
        return try? NSRegularExpression(pattern: "\(prefix)\(escaped)\(suffix)", options: options)
    }

    private static func replaceExactOnceOrAll(in text: String, original: String, replacement: String) -> String {
        guard !original.isEmpty, let regex = makeAliasRegex(original) else { return text }
        let matches = availableRanges(regex, in: text, excluding: protectedRanges(text) + nameRanges(in: text))
        var out = text
        for match in matches.reversed() {
            if let r = Range(match, in: out) { out.replaceSubrange(r, with: replacement) }
        }
        return out
    }

    static func applyingAliases(_ edits: [TextEditItem], to text: String, kind: EditKind = .aliasCorrection) -> String {
        let aliases = edits.filter { $0.applied && $0.kind == kind }
        let planned = aliases.flatMap { edit in
            (edit.aliasRanges ?? []).map { ($0, edit.replacement) }
        }
        var out = text
        for (match, replacement) in planned.sorted(by: { $0.0.location > $1.0.location }) {
            if let range = Range(match, in: out) { out.replaceSubrange(range, with: replacement) }
        }
        for edit in aliases where edit.aliasRanges == nil {
            out = replaceExactOnceOrAll(in: out, original: edit.original, replacement: edit.replacement)
        }
        return out
    }

    public static func applyAliases(
        to text: String,
        entries: [LexiconEntry]
    ) -> (String, [AppliedReplacement]) {
        let edits = collectAliasEdits(in: text, entries: entries).filter(\.applied)
        let out = applyingAliases(edits, to: text)
        return (out, edits.map { AppliedReplacement(original: $0.original, replacement: $0.replacement) })
    }

    // MARK: - 2. Filler Word Stripping

    private static func collectFillerEdits(in text: String) -> [TextEditItem] {
        var found: [TextEditItem] = []
        var working = text

        let specs: [(pattern: String, risk: EditRisk, label: String)] = [
            ("^(?:嗯+|啊+|呃+|额+|哦+)[，,、\\s]+", .low, uiText("去除句首语气词")),
            ("^(?:那个|这个嘛|就是说|怎么说呢|然后就是|其实吧|反正就是)[，,][，,、\\s]*", .medium, uiText("去除句首口水词")),
            ("([。！？!?；;\\n]\\s*)(?:嗯+|啊+|呃+|额+)[，,、\\s]+", .low, uiText("去除句首语气词")),
            ("([，,]\\s*)(?:嗯+|啊+|呃+|额+|那个|就是说|怎么说呢)[，,]+", .medium, uiText("去除句中独立口水词"))
        ]

        for _ in 0..<200 {
            var changed = false
            for spec in specs {
                guard let regex = cachedRegex(spec.pattern) else { continue }
                let range = NSRange(working.startIndex..<working.endIndex, in: working)
                let blocked = protectedRanges(working)
                guard let match = regex.matches(in: working, range: range).first(where: { m in
                    !blocked.contains { NSIntersectionRange($0, m.range).length > 0 }
                }),
                      let fullRange = Range(match.range, in: working) else { continue }
                let fullStr = String(working[fullRange])
                var keepPrefix = ""
                if match.numberOfRanges >= 2, let pr = Range(match.range(at: 1), in: working) {
                    keepPrefix = String(working[pr])
                }
                let removed = String(fullStr.dropFirst(keepPrefix.count)).trimmingCharacters(in: .whitespaces)
                guard !removed.isEmpty else { continue }
                guard !containsNegation(removed) else { continue }
                if removed.hasPrefix("那个"), !keepPrefix.isEmpty || fullStr.contains("、") {
                    let before = working[..<fullRange.lowerBound], after = working[fullRange.upperBound...]
                    if ["这个", "那个", "哪个", "这些", "那些"].contains(where: before.hasSuffix)
                        || ["也", "都", "还", "和", "跟", "或", "不要"].contains(where: after.hasPrefix) { continue }
                }
                found.append(TextEditItem(
                    id: "",
                    kind: .fillerRemoval,
                    risk: spec.risk,
                    original: fullStr,
                    replacement: keepPrefix,
                    reason: "\(spec.label)「\(removed)」",
                    applied: true
                ))
                let literal = try! NSRegularExpression(pattern: NSRegularExpression.escapedPattern(for: fullStr))
                found[found.count - 1].occurrenceFromEnd = availableRanges(literal, in: working, excluding: blocked)
                    .filter { $0.location > match.range.location }.count
                working.replaceSubrange(fullRange, with: keepPrefix)
                changed = true
            }
            if !changed { break }
        }
        return found
    }

    public static func stripFillers(_ text: String) -> String {
        var result = text
        for e in collectFillerEdits(in: text) {
            if let r = editRange(e, in: result) {
                result.replaceSubrange(r, with: e.replacement)
            }
        }
        return result.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    // MARK: - 3. Self-Correction Detection (High-Risk, Suggested Only by Default)

    private static func collectSelfCorrectionEdits(in text: String) -> [TextEditItem] {
        var results: [TextEditItem] = []

        // Pattern A: Clause-level repair ("把原型跑通。不对，是先用 Qwen3-ASR 测一下延迟")
        let pattern = "(?:^|(?<=[。！？!?；;\\n]))([^。！？!?；;\\n]{4,60}?)[，,。；;\\s]+(?:不对|哦不对|说错了|重说|不是)[，,、\\s]*(?:是|应该是|应该|改成|换成|我是说)\\s*([^。！？!?；;\\n]{4,})"
        if let regex = cachedRegex(pattern) {
            let nsRange = NSRange(text.startIndex..<text.endIndex, in: text)
            for match in regex.matches(in: text, range: nsRange) {
                guard match.numberOfRanges >= 3,
                      let fullRange = Range(match.range, in: text),
                      let oldRange = Range(match.range(at: 1), in: text),
                      let newRange = Range(match.range(at: 2), in: text) else { continue }
                let fullStr = String(text[fullRange])
                let oldClause = String(text[oldRange]).trimmingCharacters(in: .whitespaces)
                let newClause = String(text[newRange]).trimmingCharacters(in: .whitespaces)
                let prefix = extractLeadingSubjectPrefix(from: oldClause, newClause: newClause)
                let replacement = prefix + newClause
                guard replacement != fullStr else { continue }
                let extraNote = numberOrNegationRisk(from: oldClause, to: replacement)
                let note: String
                if let extraNote, !extraNote.isEmpty, oldClause.count < 28 {
                    note = uiText("会删去改口前表述（\(extraNote)）")
                } else {
                    note = uiText("会删去改口前表述，默认不静默覆盖")
                }
                results.append(TextEditItem(
                    id: "",
                    kind: .selfCorrection,
                    risk: .high,
                    original: fullStr,
                    replacement: replacement,
                    reason: uiText("检测到中途改口，建议仅保留后半句"),
                    applied: false,
                    protectionNote: note
                ))
            }
        }

        // Pattern B: Short time/number pivot ("明天两点开会，不对，是三点" -> "明天三点开会")
        if results.isEmpty, text.contains("点"), ["不对", "说错了", "不是"].contains(where: text.contains) {
            let timePattern = "([^。！？!?；;\\n]*?)([0-9一二两三四五六七八九十]+点(?:半|[0-9一二三四五六七八九十分]*)?)([^，,。！？!?；;\\n]{0,8}?)[，,。；;\\s]*(?:不对|哦不对|说错了|不是)[，,、\\s]*(?:是|改成|应该是)\\s*([0-9一二两三四五六七八九十]+点(?:半|[0-9一二三四五六七八九十分]*)?)"
            if let regex = cachedRegex(timePattern) {
                let nsRange = NSRange(text.startIndex..<text.endIndex, in: text)
                if let match = regex.firstMatch(in: text, range: nsRange),
                   match.numberOfRanges >= 5,
                   let fullRange = Range(match.range, in: text),
                   let beforeRange = Range(match.range(at: 1), in: text),
                   let oldTimeRange = Range(match.range(at: 2), in: text),
                   let afterRange = Range(match.range(at: 3), in: text),
                   let newTimeRange = Range(match.range(at: 4), in: text) {
                    let oldTime = String(text[oldTimeRange])
                    let newTime = String(text[newTimeRange])
                    let replacement = String(text[beforeRange]) + newTime + String(text[afterRange])
                    results.append(TextEditItem(
                        id: "",
                        kind: .selfCorrection,
                        risk: .high,
                        original: String(text[fullRange]),
                        replacement: replacement,
                        reason: uiText("检测到时间改口（\(oldTime) → \(newTime)）"),
                        applied: false,
                        protectionNote: uiText("涉及时间/数字修改，请确认后再应用")
                    ))
                }
            }
        }

        return results.filter { editRange($0, in: text) != nil }
    }

    public static func resolveSelfCorrections(_ text: String) -> String {
        var out = text
        for e in collectSelfCorrectionEdits(in: text) {
            if let r = editRange(e, in: out) {
                out.replaceSubrange(r, with: e.replacement)
            }
        }
        return out
    }

    private static func extractLeadingSubjectPrefix(from oldClause: String, newClause: String) -> String {
        let subjects = ["我们", "你们", "他们", "大家", "这边", "我", "你", "他"]
        let times = ["今天下午", "今天上午", "今天", "明天下午", "明天上午", "明天", "现在", "待会", "稍后"]
        // Day-level words a correction can move to. A new clause that names its own day must not
        // inherit the one the speaker just took back ("我明天去公司，不对，是后天去公司").
        let dayWords = ["大后天", "大前天", "今天", "明天", "后天", "昨天", "前天", "今晚", "明晚", "今早", "明早", "这周", "本周", "下周", "上周", "周末", "下个月", "这个月", "上个月", "今年", "明年", "去年"]
        let parts = ["上午", "中午", "下午", "晚上", "早上", "凌晨", "夜里"]
        guard !subjects.contains(where: { newClause.hasPrefix($0) }) else { return "" }

        // The new clause names its own day: only the speaker survives from the old one.
        if dayWords.contains(where: { newClause.contains($0) }) {
            return subjects.first(where: { oldClause.hasPrefix($0) }) ?? ""
        }
        // The new clause names its own time of day ("下午三点"): keep the day, not the old half of it.
        let newPart = parts.contains(where: { newClause.hasPrefix($0) })

        for subj in subjects where oldClause.hasPrefix(subj) {
            let rest = String(oldClause.dropFirst(subj.count))
            if let t = times.first(where: { rest.hasPrefix($0) }) {
                var keep = t
                if newPart, let p = parts.first(where: { t.hasSuffix($0) }) {
                    keep = String(t.dropLast(p.count))
                }
                return newClause.hasPrefix(keep) ? subj : subj + keep
            }
            if newClause.first.map({ "先用改把去写发看做再换".contains($0) }) == true {
                return subj
            }
        }
        return ""
    }

    // MARK: - 4. Punctuation & CJK-ASCII Spacing

    public static func normalizePunctuation(_ text: String, codingMode: Bool) -> String {
        let mask = maskProtectedSpans(text)
        var result = mask.masked
        if !codingMode {
            let rules: [(String, String)] = [
                ("(?<=[\\p{Han}]),[^\\S\\r\\n]*", "，"),
                ("(?<=[\\p{Han}])\\?", "？"),
                ("(?<=[\\p{Han}])!", "！"),
                ("(?<=[\\p{Han}]);", "；"),
                ("(?<=[\\p{Han}]):(?!//)", "：")
            ]
            for (pattern, template) in rules {
                if let regex = cachedRegex(pattern) {
                    let range = NSRange(result.startIndex..<result.endIndex, in: result)
                    result = regex.stringByReplacingMatches(in: result, range: range, withTemplate: template)
                }
            }
        }

        let cleanup: [(String, String)] = [
            ("[，,]{2,}", "，"),
            ("。{2,}", "。"),
            ("，。", "。"),
            ("。，", "。"),
            ("！。", "！"),
            ("？。", "？"),
            ("\\s+([，。！？；：、])", "$1"),
            ("([，。！？；：、]) +(?=[\\p{Han}])", "$1")
        ]
        for (pattern, template) in cleanup {
            if let regex = cachedRegex(pattern) {
                let range = NSRange(result.startIndex..<result.endIndex, in: result)
                result = regex.stringByReplacingMatches(in: result, range: range, withTemplate: template)
            }
        }
        return mask.restore(result)
    }

    public static func applyCJKSpacing(_ text: String) -> String {
        let mask = maskProtectedSpans(text)
        let rules = [
            "([\\p{Han}])([A-Za-z0-9])", "([A-Za-z0-9%+#])([\\p{Han}])"
        ].compactMap { try? NSRegularExpression(pattern: $0) }
        func spaced(_ sentence: Substring) -> String {
            var result = String(sentence)
            for regex in rules {
                let range = NSRange(result.startIndex..., in: result)
                result = regex.stringByReplacingMatches(in: result, range: range, withTemplate: "$1 $2")
            }
            return result
        }
        // Keep Japanese units such as 午後3時 intact. Decide per sentence so
        // switching languages later in the same dictation still works.
        if !mask.masked.unicodeScalars.contains(where: Self.isKana) {
            return mask.restore(spaced(mask.masked[...]))
        }
        var output = ""
        var start = mask.masked.startIndex
        var hasKana = false
        for i in mask.masked.indices {
            let ch = mask.masked[i]
            if ch.unicodeScalars.contains(where: Self.isKana) {
                hasKana = true
            }
            if "。！？!?\n".contains(ch) || mask.masked.index(after: i) == mask.masked.endIndex {
                let part = mask.masked[start...i]
                output += hasKana ? String(part) : spaced(part)
                start = mask.masked.index(after: i)
                hasKana = false
            }
        }
        return mask.restore(output)
    }

    private static func cleanupWhitespace(_ text: String) -> String {
        text
            .replacingOccurrences(of: "(?<=\\S)[ \\t]{2,}", with: " ", options: .regularExpression) // not the indentation
            .replacingOccurrences(of: "\\n{3,}", with: "\n\n", options: .regularExpression)
            .trimmingCharacters(in: .whitespacesAndNewlines)
    }

    private static func dropSingleSentenceTrailingPeriod(_ text: String) -> String {
        let sentenceEnds = text.filter { "。！？!?".contains($0) }.count
        if sentenceEnds <= 1 && (2...28).contains(text.count) && text.hasSuffix("。") {
            return String(text.dropLast())
        }
        return text
    }

    private static let punctuationProtectedPattern = try! NSRegularExpression(pattern: [
        #"\x60{3}[\s\S]*?\x60{3}|\x60[^\x60]*\x60"#,
        #"https?://[^\s，。！？；：、)」”]+"#,
        emailPattern,
        #"(?:[~.]?/|[A-Za-z]:\\)[\p{L}0-9._~:/\\-]+"#,
        #"《[^》\n]+》"#,
        #"(?:\G|(?<![A-Za-z_]))[A-Za-z_][A-Za-z0-9_]*\([^()\n]*\)"#,
        #"\d{1,3}(?:\.\d{1,3}){3}(?::\d+)?"#,
        #"(?<![0-9A-Za-z])v?\d+(?:\.\d+)+"#,
        #"(?<![0-9])\d{1,2}[:：]\d{1,2}(?:[:：]\d{2})?(?![0-9])"#,
        #"\b\d{1,3}(?:,\d{3})+\b"#,
        identifierPattern,
        #"(?m)^[ \t]*(?:\d{1,2}(?:\.(?=[ \t])|、)|[一二三四五六七八九十]+、)"#
    ].joined(separator: "|"), options: [.caseInsensitive])

    private static func maskForPunctuationStyle(_ text: String) -> ProtectedMask {
        var result = text
        var tokens: [(String, String)] = []
        var prefix = "\u{E002}Q"
        while text.contains(prefix) { prefix += "Q" }
        let matches = punctuationProtectedPattern.matches(in: text, range: NSRange(text.startIndex..., in: text))
        for match in matches.reversed() {
            guard let range = Range(match.range, in: result) else { continue }
            let placeholder = "\(prefix)\(tokens.count)\u{E003}"
            tokens.append((placeholder, String(result[range])))
            result.replaceSubrange(range, with: placeholder)
        }
        return ProtectedMask(masked: result, tokens: tokens)
    }

    /// Converts sentence/clause punctuation into casual spaces while protecting code, URLs,
    /// book titles, function arguments, decimals, version numbers, clock/score ratios,
    /// thousands-grouped digits, numbered/Chinese list markers, and line indentation.
    public static func applyPunctuationStyle(_ text: String, style: PunctuationStyle) -> String {
        guard style != .standard, !text.isEmpty else { return text }
        let mask = maskForPunctuationStyle(text)
        var out = mask.masked

        let spacedRules: [(String, String)] = [
            (#"[，。；、]+"#, " "),
            (#"(?<=[\p{Han}])[,;]+|[,;]+(?=[\p{Han}\s]|$)"#, " "),
            (#"[ \t]+([？！?!：)）”’」』》】])"#, "$1")
        ]
        let minimalExtra: [(String, String)] = [
            (#"[？！?!：]+"#, " "),
            (#"(?<=[\p{Han}]):+|:(?=[\p{Han}\s]|$)"#, " "),
            (#"[ \t]+([)）”’」』》】])"#, "$1")
        ]
        let rules = style == .minimal ? (spacedRules + minimalExtra) : spacedRules
        for (pattern, template) in rules {
            if let regex = cachedRegex(pattern) {
                let range = NSRange(out.startIndex..<out.endIndex, in: out)
                out = regex.stringByReplacingMatches(in: out, range: range, withTemplate: template)
            }
        }

        // Preserve leading indentation on each line; collapse interior runs and trim trailing spaces.
        let lines = out.split(separator: "\n", omittingEmptySubsequences: false).map { rawLine -> String in
            let line = String(rawLine)
            let leadEnd = line.firstIndex(where: { $0 != " " && $0 != "\t" }) ?? line.endIndex
            let indent = String(line[..<leadEnd])
            var rest = String(line[leadEnd...])
                .replacingOccurrences(of: #"[ \t]{2,}"#, with: " ", options: .regularExpression)
            while let last = rest.last, last == " " || last == "\t" {
                rest.removeLast()
            }
            return rest.isEmpty ? "" : (indent + rest)
        }
        out = lines.joined(separator: "\n")
            .replacingOccurrences(of: #"\n{3,}"#, with: "\n\n", options: .regularExpression)
            .trimmingCharacters(in: CharacterSet.newlines)
        return mask.restore(out)
    }

    // MARK: - 5. Auto Enumeration / Bulleting

    private static let closingRemark = "(?<=[。！？!?])\\s*以上(?:就是|是|这些|几点)"

    public static func formatEnumeration(_ text: String) -> String? {
        let blocked = protectedRanges(text)
        let ordinalGroups: [[String]] = [
            ["第一", "第二", "第三", "第四", "第五", "第六", "第七", "第八", "第九", "第十"],
            ["首先", "其次", "最后"]
        ]

        for markers in ordinalGroups {
            var found: [(marker: String, range: Range<String.Index>)] = []
            var searchStart = text.startIndex
            for marker in markers {
                let escaped = NSRegularExpression.escapedPattern(for: marker)
                let pattern = "(?:^|(?<=[。！？!?；;，,：:\\s]))\(escaped)[，,、：:\\s]+"
                if let regex = cachedRegex(pattern) {
                    let nsRange = NSRange(searchStart..<text.endIndex, in: text)
                    if let match = regex.matches(in: text, options: [.withoutAnchoringBounds, .withTransparentBounds], range: nsRange)
                        .first(where: { m in !blocked.contains { NSIntersectionRange($0, m.range).length > 0 } }),
                       let range = Range(match.range, in: text) {
                        found.append((marker, range))
                        searchStart = range.upperBound
                    } else {
                        break
                    }
                }
            }

            if found.count >= 2 {
                // A second list, a skipped number or “再次” would land inside the wrong item.
                let all = cachedRegex("(?:^|(?<=[。！？!?；;，,：:\\s]))(?:第[一二三四五六七八九十]+|首先|其次|再次|最后)[，,、：:\\s]+")!
                guard availableRanges(all, in: text, excluding: blocked).count == found.count else { return nil }
                var lines: [String] = []
                let lead = String(text[..<found[0].range.lowerBound]).trimmingCharacters(in: .whitespacesAndNewlines)
                if !lead.isEmpty { lines.append(lead) }
                for i in 0..<found.count {
                    let start = found[i].range.upperBound
                    let end = (i + 1 < found.count) ? found[i + 1].range.lowerBound : text.endIndex
                    let body = String(text[start..<end]).trimmingCharacters(in: .whitespacesAndNewlines)
                    guard !body.isEmpty else { return nil }
                    if i == found.count - 1, let closing = body.range(of: closingRemark, options: .regularExpression) {
                        lines.append("\(i + 1). \(body[..<closing.lowerBound])")
                        lines.append(String(body[closing.lowerBound...]).trimmingCharacters(in: .whitespacesAndNewlines))
                    } else {
                        lines.append("\(i + 1). \(body)")
                    }
                }
                if lines.count >= 2 {
                    return lines.joined(separator: "\n")
                }
            }
        }
        return nil
    }

    // MARK: - 6. Tone Variants

    private static func makeConcise(_ text: String, isChat: Bool) -> String {
        let mask = maskProtectedSpans(text)
        var result = mask.masked
        let softeners = [
            "顺便说一下，", "我个人觉得，", "我个人觉得", "大概就是", "基本就是",
            "简单来说，", "简单来说", "稍微", "的话，"
        ]
        for s in softeners {
            result = result.replacingOccurrences(of: s, with: s == "的话，" ? "，" : "")
        }
        result = cleanupWhitespace(result)
        if isChat || result.count <= 24 {
            result = dropSingleSentenceTrailingPeriod(result)
        }
        return mask.restore(result)
    }

    private static func makeFormal(_ text: String) -> String {
        let mask = maskProtectedSpans(text)
        var result = mask.masked
        let replacements: [(String, String)] = [
            ("看一下", "查阅一下"),
            ("测一下", "测试一下"),
            ("跑通", "完成联调验证"),
            ("弄好", "整理完成"),
            ("搞定", "处理完成"),
            ("发你", "发送给您"),
            ("给你", "给您"),
            ("麻烦", "烦请")
        ]
        for (k, v) in replacements {
            result = result.replacingOccurrences(of: k, with: v)
        }
        if let last = result.last, !"。！？!?；;….」』”".contains(last) {
            let usePeriod = !PinyinHelper.containsCJK(text) && !text.unicodeScalars.contains(where: Self.isKana)
                && text.unicodeScalars.contains { $0.isASCII && CharacterSet.letters.contains($0) }
            result.append(usePeriod ? "." : "。")
        }
        return mask.restore(result)
    }

    // MARK: - 7. Homophone & Near-Homophone Hint Scanner (Protects names, numbers, negations, quotes)

    public static func findCorrectionHints(
        in text: String,
        entries: [LexiconEntry],
        allowFuzzy: Bool
    ) -> [CorrectionHint] {
        let chars = Array(text)
        guard chars.count >= 2 else { return [] }

        let cjkEntries = entries.filter { entry in
            entry.enabled &&
            PinyinHelper.isPureCJK(entry.term) &&
            entry.term.count >= 2 &&
            entry.term.count <= 4
        }
        guard !cjkEntries.isEmpty else { return [] }
        let knownTerms = Set(cjkEntries.map(\.term))

        let peopleTerms = Set(entries.filter { $0.category == .peopleBrand }.map(\.term))
        let nameRanges = likelyPersonNameRanges(in: chars, peopleTerms: peopleTerms)

        var exactByPinyin: [String: [LexiconEntry]] = [:]
        var fuzzyByPinyin: [String: [LexiconEntry]] = [:]
        for entry in cjkEntries {
            let syllables = entry.pinyin.split(separator: " ").map(String.init)
            guard syllables.count == entry.term.count else { continue }
            exactByPinyin[entry.pinyin, default: []].append(entry)
            if allowFuzzy && (entry.pinned || entry.frequency >= 14) {
                let fKey = syllables.map(PinyinHelper.fuzzyNormalize).joined(separator: " ")
                fuzzyByPinyin[fKey, default: []].append(entry)
            }
        }

        var insideQuotes = Array(repeating: false, count: chars.count)
        var quoteOpen = false
        var backtickOpen = false
        for i in chars.indices {
            if chars[i] == "“" || chars[i] == "「" { quoteOpen = true }
            if chars[i] == "`" {
                insideQuotes[i] = true
                backtickOpen.toggle()
                continue
            }
            insideQuotes[i] = quoteOpen || backtickOpen
            if chars[i] == "”" || chars[i] == "」" { quoteOpen = false }
        }

        for match in protectedRanges(text) {
            guard let r = Range(match, in: text) else { continue }
            let start = text.distance(from: text.startIndex, to: r.lowerBound)
            for i in start..<(start + text[r].count) { insideQuotes[i] = true }
        }
        var hints: [CorrectionHint] = []
        var seenOriginals = Set<String>()
        var seenPairs = Set<String>()

        func overlapsName(_ r: Range<Int>) -> Bool {
            nameRanges.contains { $0.overlaps(r) }
        }

        for length in [4, 3, 2] {
            guard chars.count >= length else { continue }
            for start in 0...(chars.count - length) {
                let span = start..<(start + length)
                if insideQuotes[start] || overlapsName(span) { continue }
                let slice = String(chars[span])
                guard PinyinHelper.isPureCJK(slice) else { continue }
                guard !protectedCommonWords.contains(slice) else { continue }
                guard !seenOriginals.contains(slice), !knownTerms.contains(slice) else { continue }
                guard !containsNegation(slice) else { continue }
                guard extractNumberSignatures(slice).isEmpty else { continue }

                let analysis = PinyinHelper.analyze(slice)
                guard analysis.syllables.count == length else { continue }

                if let matches = exactByPinyin[analysis.joined] {
                    if let best = matches
                        .filter({ $0.term != slice && !containsNegation($0.term) })
                        .sorted(by: { ($0.pinned ? 1000 : 0) + $0.frequency > ($1.pinned ? 1000 : 0) + $1.frequency })
                        .first {
                        let pairKey = "\(slice)->\(best.term)"
                        if seenPairs.insert(pairKey).inserted {
                            seenOriginals.insert(slice)
                            hints.append(CorrectionHint(
                                original: slice,
                                replacement: best.term,
                                reason: .pinyinHomophone,
                                confidence: best.pinned ? 0.92 : 0.84,
                                entryID: best.id
                            ))
                        }
                        continue
                    }
                }

                if allowFuzzy {
                    let fKey = analysis.syllables.map(PinyinHelper.fuzzyNormalize).joined(separator: " ")
                    if let matches = fuzzyByPinyin[fKey] {
                        if let best = matches
                            .filter({
                                $0.term != slice &&
                                !containsNegation($0.term) &&
                                PinyinHelper.compareChinesePinyin(slice, $0.term, allowFuzzy: true) == .fuzzy
                            })
                            .sorted(by: { ($0.pinned ? 1000 : 0) + $0.frequency > ($1.pinned ? 1000 : 0) + $1.frequency })
                            .first {
                            let pairKey = "\(slice)->\(best.term)"
                            if seenPairs.insert(pairKey).inserted {
                                seenOriginals.insert(slice)
                                hints.append(CorrectionHint(
                                    original: slice,
                                    replacement: best.term,
                                    reason: .fuzzyPinyin,
                                    confidence: 0.62,
                                    entryID: best.id
                                ))
                            }
                        }
                    }
                }
            }
        }

        return hints
            .sorted { $0.confidence > $1.confidence }
            .prefix(4)
            .map { $0 }
    }

    // MARK: - 8. Chinese Context & Prefix Association Predictor

    public static func predictAssociations(
        for text: String,
        rules: [AssociationRule],
        entries: [LexiconEntry],
        history: [HistoryRecord],
        limit: Int = 5
    ) -> [AssociationItem] {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, limit > 0 else { return [] }

        var scored: [AssociationItem] = []
        var seenDisplay = Set<String>()

        func push(_ item: AssociationItem) {
            let key = item.displayText.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !key.isEmpty else { return }
            guard !trimmed.hasSuffix(key) else { return }
            if seenDisplay.insert(key).inserted {
                scored.append(item)
            }
        }

        if let token = trailingASCIIOrPinyinToken(in: trimmed), token.count >= 2 {
            let lowered = token.lowercased()
            let matches = entries
                .filter { entry in
                    guard entry.enabled else { return false }
                    if entry.term.lowercased() == lowered { return false }
                    let compact = entry.pinyin.replacingOccurrences(of: " ", with: "")
                    return entry.term.lowercased().hasPrefix(lowered)
                        || compact.hasPrefix(lowered)
                        || entry.initials.hasPrefix(lowered)
                }
                .sorted { lhs, rhs in
                    (lhs.pinned ? 100 : 0) + lhs.frequency > (rhs.pinned ? 100 : 0) + rhs.frequency
                }
                .prefix(4)

            for entry in matches {
                push(AssociationItem(
                    id: "lex-ascii-\(entry.id.uuidString)",
                    displayText: entry.term,
                    insertText: entry.term,
                    replaceTrailingLength: token.count,
                    trigger: token,
                    source: .lexicon,
                    score: 120 + Double(entry.frequency)
                ))
            }
        }

        if let cjkTail = trailingCJKToken(in: trimmed), cjkTail.count >= 1 {
            let maxLen = min(4, cjkTail.count)
            for len in stride(from: maxLen, through: 1, by: -1) {
                let prefix = String(cjkTail.suffix(len))
                let matches = entries.filter { entry in
                    entry.enabled &&
                    entry.term.hasPrefix(prefix) &&
                    entry.term.count > prefix.count &&
                    entry.term.count <= 14
                }
                for entry in matches.prefix(3) {
                    let remainder = String(entry.term.dropFirst(prefix.count))
                    guard !remainder.isEmpty else { continue }
                    push(AssociationItem(
                        id: "lex-cjk-\(entry.id.uuidString)",
                        displayText: entry.term,
                        insertText: remainder,
                        replaceTrailingLength: 0,
                        trigger: prefix,
                        source: .lexicon,
                        score: 90 + Double(len * 8) + Double(entry.frequency) * 0.5
                    ))
                }
            }
        }

        let tailWindow = String(trimmed.suffix(28))
        let tailChars = Array(tailWindow)
        let matchingRules = rules.compactMap { rule -> (AssociationRule, Range<String.Index>)? in
            guard rule.enabled,
                  let range = tailWindow.range(of: rule.trigger, options: [.backwards, .caseInsensitive]) else { return nil }
            return (rule, range)
        }
        let partialTriggers = Set(matchingRules.compactMap { rule, range -> String? in
            let typed = tailWindow[range.upperBound...]
            return !typed.isEmpty && rule.suggestion.hasPrefix(typed) ? rule.trigger.lowercased() : nil
        })
        for (rule, range) in matchingRules {
            let distanceFromEnd = tailWindow.distance(from: range.upperBound, to: tailWindow.endIndex)
            let recencyBonus = max(0.0, Double(tailChars.count - distanceFromEnd)) * 1.4
            let lengthBonus = Double(rule.trigger.count) * 4.5
            // A partially typed continuation is a stronger match than a bare trigger.
            let typed = tailWindow[range.upperBound...]
            let partial = partialTriggers.contains(rule.trigger.lowercased())
            if partial && !rule.suggestion.hasPrefix(typed) { continue }
            let remainder = partial ? String(rule.suggestion.dropFirst(typed.count)) : rule.suggestion
            let score = 50.0 + Double(rule.weight) + recencyBonus + lengthBonus
                + (partial ? Double(typed.count) * 8 : 0)
            push(AssociationItem(
                id: "rule-\(rule.id.uuidString)",
                displayText: remainder,
                insertText: remainder,
                replaceTrailingLength: 0,
                trigger: rule.trigger,
                source: rule.source,
                score: score
            ))
        }

        let shortTail = String(trimmed.trimmingCharacters(in: CharacterSet(charactersIn: "。！？!?，, ")).suffix(4))
        if shortTail.count >= 2 {
            for rec in history.prefix(40) {
                let sentences = rec.displayText
                    .components(separatedBy: CharacterSet(charactersIn: "。！？!?\n"))
                    .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
                    .filter { !$0.isEmpty }
                guard sentences.count >= 2 else { continue }
                for i in 0..<(sentences.count - 1) {
                    if sentences[i].contains(shortTail) {
                        let next = sentences[i + 1]
                        if next.count >= 4 && next.count <= 26 {
                            push(AssociationItem(
                                id: "hist-\(rec.id.uuidString)-\(i)",
                                displayText: next + "。",
                                insertText: next + "。",
                                replaceTrailingLength: 0,
                                trigger: shortTail,
                                source: .history,
                                score: 78.0
                            ))
                        }
                    }
                }
            }
        }

        return scored
            .sorted { $0.score > $1.score }
            .prefix(limit)
            .map { $0 }
    }

    public static func applyAssociation(_ item: AssociationItem, to baseText: String) -> String {
        // Lexicon matches were calculated on trimmed text. Replace at that same boundary.
        guard item.source == .lexicon || item.replaceTrailingLength > 0 else {
            return baseText + item.insertText
        }
        let end = baseText.lastIndex(where: { !$0.isWhitespace }).map { baseText.index(after: $0) }
            ?? baseText.endIndex
        let before = baseText[..<end]
        let suffix = baseText[end...]
        let count = item.replaceTrailingLength
        let prefix = count > 0 && before.count >= count ? before.dropLast(count) : before
        return String(prefix) + item.insertText + suffix
    }

    private static func trailingASCIIOrPinyinToken(in text: String) -> String? {
        var scalars: [UnicodeScalar] = []
        for s in text.unicodeScalars.reversed() {
            if isASCIIWord(s) || s == "-" {
                scalars.append(s)
            } else {
                break
            }
        }
        guard !scalars.isEmpty else { return nil }
        return String(String.UnicodeScalarView(scalars.reversed()))
    }

    private static func trailingCJKToken(in text: String) -> String? {
        var scalars: [UnicodeScalar] = []
        for s in text.unicodeScalars.reversed() {
            if PinyinHelper.isCJKScalar(s) {
                scalars.append(s)
            } else {
                break
            }
        }
        guard !scalars.isEmpty else { return nil }
        return String(String.UnicodeScalarView(scalars.reversed()))
    }

    private static func isASCIIWord(_ scalar: UnicodeScalar) -> Bool {
        (scalar.value >= 0x30 && scalar.value <= 0x39)
            || (scalar.value >= 0x41 && scalar.value <= 0x5A)
            || (scalar.value >= 0x61 && scalar.value <= 0x7A)
            || scalar.value == 0x5F
    }
}

// NSCache is safe to use from any thread, but is not marked Sendable.
nonisolated(unsafe) private let regexCache = NSCache<NSString, NSRegularExpression>()

/// Compiling a pattern costs far more than running it on a sentence.
func cachedRegex(_ pattern: String) -> NSRegularExpression? {
    if let hit = regexCache.object(forKey: pattern as NSString) { return hit }
    guard let made = try? NSRegularExpression(pattern: pattern) else { return nil }
    regexCache.setObject(made, forKey: pattern as NSString)
    return made
}

/// Exact UTF-8 search. String.contains compares grapheme by grapheme and is about 50 times slower.
struct FastText {
    let bytes: [UInt8]
    init(_ s: String) { bytes = Array(s.utf8) }
    func contains(_ needle: String) -> Bool {
        var n = needle
        return n.withUTF8 { p in p.isEmpty || bytes.withUnsafeBytes { h in memmem(h.baseAddress!, h.count, p.baseAddress!, p.count) != nil } }
    }
}
