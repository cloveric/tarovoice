import Foundation

public enum SceneMode: String, CaseIterable, Codable, Identifiable, Sendable {
    case auto
    case general
    case chat
    case coding
    case email
    case notes

    public var id: String { rawValue }

    public var title: String { uiText(InterfaceMessage(stringLiteral: promptTitle)) }

    var promptTitle: String {
        switch self {
        case .auto: return "自动场景"
        case .general: return "通用"
        case .chat: return "聊天"
        case .coding: return "代码"
        case .email: return "邮件"
        case .notes: return "笔记"
        }
    }

    public var shortTitle: String {
        self == .auto ? uiText("自动") : title
    }

    public var symbolName: String {
        switch self {
        case .auto: return "sparkles"
        case .general: return "text.alignleft"
        case .chat: return "bubble.left.and.bubble.right"
        case .coding: return "chevron.left.forwardslash.chevron.right"
        case .email: return "envelope"
        case .notes: return "note.text"
        }
    }

    public var subtitle: String { uiText(InterfaceMessage(stringLiteral: promptSubtitle)) }

    var promptSubtitle: String {
        switch self {
        case .auto: return "根据当前前台应用自动切换语气与标点"
        case .general: return "保留原意和原语种，整理为自然流畅的书面语"
        case .chat: return "更轻快口语化，单句默认省略末尾句号"
        case .coding: return "严格保留英文技术术语、标识符与代码格式"
        case .email: return "礼貌得体，适合对外沟通与汇报"
        case .notes: return "结构清晰，自动识别分点与待办"
        }
    }

    public var defaultStyle: CandidateStyle {
        switch self {
        case .auto, .general: return .polished
        case .chat: return .concise
        case .coding: return .corrected
        case .email: return .formal
        case .notes: return .bulleted
        }
    }

    public static var concreteCases: [SceneMode] {
        [.general, .chat, .coding, .email, .notes]
    }
}

public enum EngineLocation: String, Codable, Sendable {
    case local
    case cloud
    case simulated

    public var label: String {
        switch self {
        case .local: return uiText("本机")
        case .cloud: return uiText("云端")
        case .simulated: return uiText("模拟")
        }
    }

    public var detailLabel: String {
        switch self {
        case .local: return uiText("本机 · 离线")
        case .cloud: return uiText("云端 · 联网")
        case .simulated: return uiText("本地模拟")
        }
    }

    public var symbolName: String {
        switch self {
        case .local: return "laptopcomputer"
        case .cloud: return "cloud"
        case .simulated: return "doc.text.magnifyingglass"
        }
    }
}

public enum CommitStyle: String, CaseIterable, Codable, Identifiable, Sendable {
    case directWithUndo
    case candidateBar

    public var id: String { rawValue }

    public var title: String {
        switch self {
        case .directWithUndo: return uiText("直接上屏（推荐）")
        case .candidateBar: return uiText("浮窗先确认")
        }
    }

    public var summary: String {
        switch self {
        case .directWithUndo: return uiText("说完自动插入当前输入框，保留撤销与切回原文浮条（切窗时自动暂停）")
        case .candidateBar: return uiText("先显示简洁可编辑浮窗，确认或编辑后按 ⌘↵ 上屏")
        }
    }
}

public enum LexiconCategory: String, CaseIterable, Codable, Identifiable, Sendable {
    case general
    case tech
    case product
    case peopleBrand
    case phrase
    case custom

    public var id: String { rawValue }

    public var title: String {
        switch self {
        case .general: return uiText("通用高频")
        case .tech: return uiText("技术开发")
        case .product: return uiText("产品协作")
        case .peopleBrand: return uiText("人名品牌")
        case .phrase: return uiText("常用短语")
        case .custom: return uiText("自定义")
        }
    }

    public var symbolName: String {
        switch self {
        case .general: return "text.alignleft"
        case .tech: return "terminal"
        case .product: return "rectangle.3.group"
        case .peopleBrand: return "person.text.rectangle"
        case .phrase: return "text.quote"
        case .custom: return "star"
        }
    }

    /// A category added by a newer version must not make the entry unreadable.
    public init(from decoder: Decoder) throws {
        self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .custom
    }
}

public struct LexiconEntry: Codable, Identifiable, Equatable, Sendable {
    public var id: UUID
    public var term: String
    public var pinyin: String
    public var initials: String
    public var category: LexiconCategory
    public var historyAliases: [String]?
    /// Words the owner changed back. Never corrected to this term again.
    public var rejectedAliases: [String]?
    /// Ordinary words the owner has changed into this term. Only the polish model may do the same, where it fits.
    public var heardAs: [String]?
    public var aliases: [String]
    public var frequency: Int
    public var lastUsedAt: Date?
    public var pinned: Bool
    public var enabled: Bool
    public var note: String

    public init(
        id: UUID = UUID(),
        term: String,
        pinyin: String? = nil,
        initials: String? = nil,
        category: LexiconCategory = .general,
        aliases: [String] = [],
        frequency: Int = 1,
        lastUsedAt: Date? = nil,
        pinned: Bool = false,
        enabled: Bool = true,
        note: String = ""
    ) {
        let trimmed = term.trimmingCharacters(in: .whitespacesAndNewlines)
        self.id = id
        self.term = trimmed
        let computed = PinyinHelper.analyze(trimmed)
        self.pinyin = pinyin ?? computed.joined
        self.initials = initials ?? computed.initials
        self.category = category
        var seen = Set<String>()
        self.aliases = aliases
            .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
            .filter { !$0.isEmpty && $0 != trimmed && seen.insert($0.lowercased()).inserted }
        self.frequency = max(0, frequency)
        self.lastUsedAt = lastUsedAt
        self.pinned = pinned
        self.enabled = enabled
        self.note = note
    }
}

public enum ConflictSeverity: String, Codable, Sendable, Comparable {
    case info
    case warning
    case error

    private var rank: Int {
        switch self {
        case .info: return 0
        case .warning: return 1
        case .error: return 2
        }
    }

    public static func < (lhs: ConflictSeverity, rhs: ConflictSeverity) -> Bool {
        lhs.rank < rhs.rank
    }

    public var label: String {
        switch self {
        case .info: return uiText("提示")
        case .warning: return uiText("冲突")
        case .error: return uiText("重复")
        }
    }

    public var symbolName: String {
        switch self {
        case .info: return "info.circle"
        case .warning: return "exclamationmark.triangle"
        case .error: return "xmark.octagon"
        }
    }
}

public enum LexiconConflictKind: String, Codable, Sendable {
    case duplicateTerm
    case aliasMatchesExistingTerm
    case duplicateAlias
    case riskyAlias
    case samePinyinInfo
}

public struct LexiconConflict: Identifiable, Equatable, Sendable {
    public var id: String
    public var severity: ConflictSeverity
    public var kind: LexiconConflictKind
    public var message: String
    public var entryIDs: [UUID]

    public init(severity: ConflictSeverity, kind: LexiconConflictKind, message: String, entryIDs: [UUID] = []) {
        self.id = "\(kind.rawValue)-\(message)"
        self.severity = severity
        self.kind = kind
        self.message = message
        self.entryIDs = entryIDs
    }
}

public enum ImportRowStatus: String, Sendable {
    case add
    case merge
    case duplicate
    case conflict
    case invalid

    public var label: String {
        switch self {
        case .add: return uiText("新增")
        case .merge: return uiText("合并别名")
        case .duplicate: return uiText("重复跳过")
        case .conflict: return uiText("存在冲突")
        case .invalid: return uiText("格式无效")
        }
    }

    public var symbolName: String {
        switch self {
        case .add: return "plus.circle"
        case .merge: return "arrow.triangle.merge"
        case .duplicate: return "minus.circle"
        case .conflict: return "exclamationmark.triangle"
        case .invalid: return "xmark.circle"
        }
    }
}

public struct ImportPreviewRow: Identifiable, Equatable, Sendable {
    public var id: Int { lineNumber }
    public var lineNumber: Int
    public var rawLine: String
    public var enabled = true
    public var lastUsedAt: Date? = nil
    public var status: ImportRowStatus
    public var term: String
    public var category: LexiconCategory
    public var aliases: [String]
    public var frequency: Int
    public var pinned: Bool
    public var note: String
    public var detail: String

    public init(
        lineNumber: Int,
        rawLine: String,
        status: ImportRowStatus,
        term: String,
        category: LexiconCategory,
        aliases: [String] = [],
        frequency: Int = 1,
        pinned: Bool = false,
        note: String = "",
        detail: String
    ) {
        self.lineNumber = lineNumber
        self.rawLine = rawLine
        self.status = status
        self.term = term
        self.category = category
        self.aliases = aliases
        self.frequency = frequency
        self.pinned = pinned
        self.note = note
        self.detail = detail
    }
}

public struct ImportPreviewResult: Equatable, Sendable {
    public var rows: [ImportPreviewRow]
    public var addCount: Int { rows.filter { $0.status == .add }.count }
    public var mergeCount: Int { rows.filter { $0.status == .merge }.count }
    public var duplicateCount: Int { rows.filter { $0.status == .duplicate }.count }
    public var conflictCount: Int { rows.filter { $0.status == .conflict }.count }
    public var invalidCount: Int { rows.filter { $0.status == .invalid }.count }

    public init(rows: [ImportPreviewRow]) {
        self.rows = rows
    }
}

public enum AssociationSource: String, Codable, Sendable {
    case builtin
    case custom
    case lexicon
    case history

    public var label: String {
        switch self {
        case .builtin: return uiText("内置")
        case .custom: return uiText("自定义")
        case .lexicon: return uiText("词库")
        case .history: return uiText("习惯")
        }
    }
}

public struct AssociationRule: Codable, Identifiable, Equatable, Sendable {
    public var id: UUID
    public var trigger: String
    public var suggestion: String
    public var category: String
    public var weight: Int
    public var enabled: Bool
    public var source: AssociationSource

    public init(
        id: UUID = UUID(),
        trigger: String,
        suggestion: String,
        category: String = "常用续写",
        weight: Int = 10,
        enabled: Bool = true,
        source: AssociationSource = .builtin
    ) {
        self.id = id
        self.trigger = trigger.trimmingCharacters(in: .whitespacesAndNewlines)
        self.suggestion = suggestion
        self.category = category
        self.weight = weight
        self.enabled = enabled
        self.source = source
    }
}

public struct AssociationItem: Identifiable, Equatable, Sendable {
    public var id: String
    public var displayText: String
    public var insertText: String
    public var replaceTrailingLength: Int
    public var trigger: String
    public var source: AssociationSource
    public var score: Double

    public init(
        id: String = UUID().uuidString,
        displayText: String,
        insertText: String? = nil,
        replaceTrailingLength: Int = 0,
        trigger: String,
        source: AssociationSource,
        score: Double
    ) {
        self.id = id
        self.displayText = displayText
        self.insertText = insertText ?? displayText
        self.replaceTrailingLength = replaceTrailingLength
        self.trigger = trigger
        self.source = source
        self.score = score
    }
}

public enum EditRisk: String, Codable, Sendable {
    case low
    case medium
    case high

    public var label: String {
        switch self {
        case .low: return uiText("低风险")
        case .medium: return uiText("轻度润色")
        case .high: return uiText("高风险·需确认")
        }
    }

    public var symbolName: String {
        switch self {
        case .low: return "checkmark.shield"
        case .medium: return "sparkles"
        case .high: return "exclamationmark.shield"
        }
    }
}

public enum EditKind: String, Codable, Sendable {
    case aliasCorrection
    case fillerRemoval
    case selfCorrection
    case enumeration
    case punctuationAndSpacing
    case homophone
    case tonePolish
    case llmRewrite
    case termRestoration
    case spokenNumber

    public var label: String {
        switch self {
        case .aliasCorrection: return uiText("词库替换")
        case .fillerRemoval: return uiText("去口水词")
        case .selfCorrection: return uiText("改口精简")
        case .enumeration: return uiText("自动分点")
        case .punctuationAndSpacing: return uiText("标点空格")
        case .homophone: return uiText("同音建议")
        case .tonePolish: return uiText("语气调整")
        case .llmRewrite: return uiText("AI 润色")
        case .termRestoration: return uiText("恢复词库拼写")
        case .spokenNumber: return uiText("数字格式")
        }
    }
}

public struct TextEditItem: Identifiable, Equatable, Codable, Sendable {
    public var id: String
    public var kind: EditKind
    public var risk: EditRisk
    public var original: String
    public var replacement: String
    public var reason: String
    public var applied: Bool
    public var protectionNote: String?
    public var learnablePair: Bool
    // UTF-16 offsets into the original transcript. Optional for older history records.
    var aliasRanges: [NSRange]?
    var occurrenceFromEnd: Int?

    public init(
        id: String,
        kind: EditKind,
        risk: EditRisk,
        original: String,
        replacement: String,
        reason: String,
        applied: Bool,
        protectionNote: String? = nil,
        learnablePair: Bool = false
    ) {
        self.id = id
        self.kind = kind
        self.risk = risk
        self.original = original
        self.replacement = replacement
        self.reason = reason
        self.applied = applied
        self.protectionNote = protectionNote
        self.learnablePair = learnablePair
    }
}

public enum CorrectionReason: String, Codable, Sendable {
    case alias
    case pinyinHomophone
    case fuzzyPinyin

    public var label: String {
        switch self {
        case .alias: return uiText("词库别名")
        case .pinyinHomophone: return uiText("同音建议")
        case .fuzzyPinyin: return uiText("近音建议")
        }
    }
}

public struct CorrectionHint: Identifiable, Equatable, Sendable {
    public var id: String
    public var original: String
    public var replacement: String
    public var reason: CorrectionReason
    public var confidence: Double
    public var entryID: UUID?

    public init(
        original: String,
        replacement: String,
        reason: CorrectionReason,
        confidence: Double,
        entryID: UUID? = nil
    ) {
        self.id = "\(original)->\(replacement)"
        self.original = original
        self.replacement = replacement
        self.reason = reason
        self.confidence = confidence
        self.entryID = entryID
    }
}

public struct AppliedReplacement: Codable, Identifiable, Equatable, Sendable {
    public var id: String { "\(original)->\(replacement)" }
    public var original: String
    public var replacement: String

    public init(original: String, replacement: String) {
        self.original = original
        self.replacement = replacement
    }
}

public enum CandidateStyle: String, Codable, CaseIterable, Sendable {
    case aiPolished
    case polished
    case corrected
    case concise
    case formal
    case bulleted
    case selfCorrected
    case raw

    public var title: String {
        switch self {
        case .aiPolished: return uiText("AI 润色")
        case .polished: return uiText("安全整理")
        case .corrected: return uiText("仅纠错")
        case .concise: return uiText("精简口语")
        case .formal: return uiText("书面正式")
        case .bulleted: return uiText("分点排版")
        case .selfCorrected: return uiText("改口精简")
        case .raw: return uiText("原始听写")
        }
    }
}

public struct CandidateItem: Identifiable, Equatable, Sendable {
    public var id: String
    public var rank: Int
    public var style: CandidateStyle
    public var text: String
    public var isRecommended: Bool
    public var isHighRisk: Bool
    public var note: String?

    public init(
        rank: Int,
        style: CandidateStyle,
        text: String,
        isRecommended: Bool = false,
        isHighRisk: Bool = false,
        note: String? = nil
    ) {
        self.id = "\(style.rawValue)-\(rank)"
        self.rank = rank
        self.style = style
        self.text = text
        self.isRecommended = isRecommended
        self.isHighRisk = isHighRisk
        self.note = note
    }
}

public struct CandidateSession: Identifiable, Equatable, Sendable {
    public var id: UUID
    public var rawText: String
    public var editedText: String
    public var primaryStyle: CandidateStyle
    public var hasManualEdits: Bool
    public var audioDurationMs: Int
    public var asrLatencyMs: Int
    public var polishLatencyMs: Int
    public var scene: SceneMode
    public var activeAppName: String
    public var activeBundleID: String
    public var target: FocusTarget?
    public var isPrivateApp: Bool
    public var candidates: [CandidateItem]
    public var edits: [TextEditItem]
    public var diffSegments: [DiffSegment]
    public var appliedReplacements: [AppliedReplacement]
    public var corrections: [CorrectionHint]
    public var associations: [AssociationItem]
    public var selectedIndex: Int
    public var asrEngineLabel: String
    public var engineLocation: EngineLocation
    public var rewriteEngineLabel: String
    public var llmLatencyMs: Int?
    public var isPolishing: Bool
    public var polishRejected: Bool
    public var cachedLLMPolish: String?
    public var llmStatusNote: String?
    /// Set when a feature shortcut asked for a translation or a style.
    public var action: DictationAction?
    public var createdAt: Date

    public init(
        id: UUID = UUID(),
        rawText: String,
        editedText: String? = nil,
        primaryStyle: CandidateStyle = .polished,
        hasManualEdits: Bool = false,
        audioDurationMs: Int = 0,
        asrLatencyMs: Int = 0,
        polishLatencyMs: Int = 0,
        scene: SceneMode = .general,
        activeAppName: String = uiText("沙盒试写区"),
        activeBundleID: String = "local.qingyu.sandbox",
        target: FocusTarget? = nil,
        isPrivateApp: Bool = false,
        candidates: [CandidateItem],
        edits: [TextEditItem] = [],
        diffSegments: [DiffSegment]? = nil,
        appliedReplacements: [AppliedReplacement] = [],
        corrections: [CorrectionHint] = [],
        associations: [AssociationItem] = [],
        selectedIndex: Int = 0,
        asrEngineLabel: String = uiText("本地模拟"),
        engineLocation: EngineLocation = .simulated,
        rewriteEngineLabel: String = uiText("本地安全规则"),
        llmLatencyMs: Int? = nil,
        isPolishing: Bool = false,
        polishRejected: Bool = false,
        cachedLLMPolish: String? = nil,
        llmStatusNote: String? = nil,
        action: DictationAction? = nil,
        createdAt: Date = Date()
    ) {
        let initialText = editedText ?? candidates.first?.text ?? rawText
        self.id = id
        self.rawText = rawText
        self.editedText = initialText
        self.primaryStyle = candidates.first?.style ?? primaryStyle
        self.hasManualEdits = hasManualEdits
        self.audioDurationMs = audioDurationMs
        self.asrLatencyMs = asrLatencyMs
        self.polishLatencyMs = polishLatencyMs
        self.scene = scene
        self.activeAppName = activeAppName
        self.activeBundleID = activeBundleID
        self.target = target
        self.isPrivateApp = isPrivateApp
        self.candidates = candidates
        self.edits = edits
        self.diffSegments = diffSegments ?? TextDiff.diff(from: rawText, to: initialText)
        self.appliedReplacements = appliedReplacements
        self.corrections = corrections
        self.associations = associations
        self.selectedIndex = max(0, min(selectedIndex, max(0, candidates.count - 1)))
        self.asrEngineLabel = asrEngineLabel
        self.engineLocation = engineLocation
        self.rewriteEngineLabel = rewriteEngineLabel
        self.llmLatencyMs = llmLatencyMs
        self.isPolishing = isPolishing
        self.polishRejected = polishRejected
        self.cachedLLMPolish = cachedLLMPolish
        self.llmStatusNote = llmStatusNote
        self.action = action
        self.createdAt = createdAt
    }

    public var appliedEdits: [TextEditItem] {
        edits.filter(\.applied)
    }

    public var suggestedEdits: [TextEditItem] {
        edits.filter { !$0.applied }
    }

    public var hasChangesFromRaw: Bool {
        editedText != rawText
    }

    /// Alternative candidates that differ meaningfully from the current editable result.
    public var alternativeCandidates: [CandidateItem] {
        let currentTrimmed = editedText.trimmingCharacters(in: .whitespacesAndNewlines)
        return candidates.filter { item in
            let t = item.text.trimmingCharacters(in: .whitespacesAndNewlines)
            if t == currentTrimmed { return false }
            if item.style == .raw { return currentTrimmed != rawText.trimmingCharacters(in: .whitespacesAndNewlines) }
            if item.style == .aiPolished || (primaryStyle == .aiPolished && item.style == .polished) { return true }
            if t.count > 20 && currentTrimmed.count > 20 {
                if TextDiff.normalizedSimilarity(t, currentTrimmed) >= 0.94 {
                    return false
                }
            }
            return true
        }
    }

    public var selectedCandidate: CandidateItem? {
        guard candidates.indices.contains(selectedIndex) else { return candidates.first }
        return candidates[selectedIndex]
    }
}

public struct HistoryRecord: Codable, Identifiable, Equatable, Sendable {
    public var id: UUID
    public var timestamp: Date
    public var activeAppName: String
    public var scene: SceneMode
    public var rawText: String
    public var revisedText: String?
    public var displayText: String { revisedText ?? finalText }
    public var finalText: String
    public var selectedStyle: CandidateStyle
    public var asrEngineLabel: String
    public var engineLocation: EngineLocation
    public var asrLatencyMs: Int
    public var appliedReplacements: [AppliedReplacement]
    public var appliedEdits: [TextEditItem]

    public init(
        id: UUID = UUID(),
        timestamp: Date = Date(),
        activeAppName: String,
        scene: SceneMode,
        rawText: String,
        finalText: String,
        selectedStyle: CandidateStyle,
        asrEngineLabel: String,
        engineLocation: EngineLocation = .local,
        asrLatencyMs: Int,
        appliedReplacements: [AppliedReplacement] = [],
        appliedEdits: [TextEditItem] = []
    ) {
        self.id = id
        self.timestamp = timestamp
        self.activeAppName = activeAppName
        self.scene = scene
        self.rawText = rawText
        self.finalText = finalText
        self.selectedStyle = selectedStyle
        self.asrEngineLabel = asrEngineLabel
        self.engineLocation = engineLocation
        self.asrLatencyMs = asrLatencyMs
        self.appliedReplacements = appliedReplacements
        self.appliedEdits = appliedEdits
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(UUID.self, forKey: .id)
        timestamp = try c.decode(Date.self, forKey: .timestamp)
        activeAppName = try c.decode(String.self, forKey: .activeAppName)
        scene = (try? c.decode(SceneMode.self, forKey: .scene)) ?? .general
        rawText = try c.decode(String.self, forKey: .rawText)
        revisedText = try c.decodeIfPresent(String.self, forKey: .revisedText)
        finalText = try c.decode(String.self, forKey: .finalText)
        selectedStyle = (try? c.decode(CandidateStyle.self, forKey: .selectedStyle)) ?? .polished
        asrEngineLabel = try c.decode(String.self, forKey: .asrEngineLabel)
        engineLocation = (try? c.decode(EngineLocation.self, forKey: .engineLocation)) ?? .local
        asrLatencyMs = try c.decode(Int.self, forKey: .asrLatencyMs)
        appliedReplacements = (try? c.decode([AppliedReplacement].self, forKey: .appliedReplacements)) ?? []
        appliedEdits = (try? c.decode([TextEditItem].self, forKey: .appliedEdits)) ?? []
    }
}

public enum CredentialStorageMode: String, CaseIterable, Codable, Identifiable, Sendable {
    case keychain
    case sessionOnly
    case environment

    public var id: String { rawValue }

    public var title: String {
        switch self {
        case .keychain: return uiText("钥匙串保存")
        case .sessionOnly: return uiText("仅本次生效")
        case .environment: return uiText("环境变量")
        }
    }

    public var subtitle: String {
        switch self {
        case .keychain: return uiText("存入本机 macOS 钥匙串（推荐，重启后免重填，不写入配置文件）")
        case .sessionOnly: return uiText("仅保留在内存中，退出清语后自动清除")
        case .environment: return uiText("从启动进程的环境变量读取（适合开发者）")
        }
    }
}

public enum SecretSlot: String, CaseIterable, Codable, Hashable, Sendable {
    case primary
    case secondary
}

public enum VolcengineAuthMode: String, CaseIterable, Codable, Identifiable, Sendable {
    case apiKey
    case appKeyPair

    public var id: String { rawValue }

    public var title: String {
        switch self {
        case .apiKey: return uiText("新版单 API Key")
        case .appKeyPair: return "App ID + Access Token"
        }
    }
}

/// Non-secret configuration for a single cloud ASR provider.
/// Raw API keys are NEVER stored in this struct or in settings.json.
public struct CloudASRConfig: Codable, Equatable, Sendable {
    public var endpoint: String
    public var model: String
    public var resourceID: String
    public var volcAuthMode: VolcengineAuthMode
    public var language: String
    public var enableITN: Bool
    public var enableDDC: Bool
    public var credentialMode: CredentialStorageMode
    public var apiKeyEnvVar: String
    public var secondaryKeyEnvVar: String

    public init(
        endpoint: String,
        model: String,
        resourceID: String = "",
        volcAuthMode: VolcengineAuthMode = .apiKey,
        language: String = "",
        enableITN: Bool = true,
        enableDDC: Bool = false,
        credentialMode: CredentialStorageMode = .keychain,
        apiKeyEnvVar: String,
        secondaryKeyEnvVar: String = ""
    ) {
        self.endpoint = endpoint
        self.model = model
        self.resourceID = resourceID
        self.volcAuthMode = volcAuthMode
        self.language = language
        self.enableITN = enableITN
        self.enableDDC = enableDDC
        self.credentialMode = credentialMode
        self.apiKeyEnvVar = apiKeyEnvVar
        self.secondaryKeyEnvVar = secondaryKeyEnvVar
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        endpoint = (try? c.decodeIfPresent(String.self, forKey: .endpoint)) ?? ""
        model = (try? c.decodeIfPresent(String.self, forKey: .model)) ?? ""
        resourceID = (try? c.decodeIfPresent(String.self, forKey: .resourceID)) ?? ""
        volcAuthMode = (try? c.decodeIfPresent(VolcengineAuthMode.self, forKey: .volcAuthMode)) ?? .apiKey
        language = (try? c.decodeIfPresent(String.self, forKey: .language)) ?? ""
        enableITN = (try? c.decodeIfPresent(Bool.self, forKey: .enableITN)) ?? true
        enableDDC = (try? c.decodeIfPresent(Bool.self, forKey: .enableDDC)) ?? false
        credentialMode = (try? c.decodeIfPresent(CredentialStorageMode.self, forKey: .credentialMode)) ?? .keychain
        apiKeyEnvVar = (try? c.decodeIfPresent(String.self, forKey: .apiKeyEnvVar)) ?? ""
        secondaryKeyEnvVar = (try? c.decodeIfPresent(String.self, forKey: .secondaryKeyEnvVar)) ?? ""
    }
}

public enum ASREngineMode: String, CaseIterable, Codable, Identifiable, Sendable {
    case localQwenHTTP
    case aliyunQwen
    case volcengineDoubao
    case googleGemini
    case googleCloudSTT
    case openai
    case groq
    case deepgram
    case openAICompatibleCloud

    public var id: String { rawValue }

    public var isCloud: Bool { self != .localQwenHTTP }

    public static var cloudProviders: [ASREngineMode] {
        allCases.filter(\.isCloud)
    }

    public var shortTitle: String {
        switch self {
        case .localQwenHTTP: return uiText("本机千问")
        case .aliyunQwen: return uiText("阿里千问")
        case .volcengineDoubao: return uiText("火山豆包")
        case .googleGemini: return "Google Gemini"
        case .googleCloudSTT: return "Google STT"
        case .openai: return "OpenAI"
        case .groq: return "Groq"
        case .deepgram: return "Deepgram"
        case .openAICompatibleCloud: return uiText("自定义兼容")
        }
    }

    public var title: String {
        switch self {
        case .localQwenHTTP: return uiText("本机千问 Qwen3-ASR 0.6B")
        case .aliyunQwen: return uiText("阿里千问 · 百炼（Qwen3-ASR）")
        case .volcengineDoubao: return uiText("火山引擎 · 豆包语音（极速版）")
        case .googleGemini: return "Google Gemini Audio"
        case .googleCloudSTT: return "Google Cloud Speech-to-Text"
        case .openai: return "OpenAI Transcribe"
        case .groq: return "Groq Whisper Turbo"
        case .deepgram: return "Deepgram Nova-3"
        case .openAICompatibleCloud: return uiText("自定义 OpenAI 兼容接口")
        }
    }

    public var subtitle: String {
        switch self {
        case .localQwenHTTP: return uiText("复用 127.0.0.1:8412 本机服务，免费离线、音频不出电脑")
        case .aliyunQwen: return uiText("阿里云百炼 qwen3-asr-flash，中文与方言准确度高，国内直连")
        case .volcengineDoubao: return uiText("字节跳动豆包大模型极速识别，中文口语与中英混排表现优秀")
        case .googleGemini: return uiText("Gemini 原生多模态音频理解，中英混排与技术词强")
        case .googleCloudSTT: return uiText("Google Cloud 标准语音转写 v1，稳定支持普通话与英文混说")
        case .openai: return uiText("gpt-4o-mini-transcribe / gpt-4o-transcribe，全球多语言高精度")
        case .groq: return uiText("LPU 加速 Whisper Large v3 Turbo，响应极快、性价比高")
        case .deepgram: return uiText("Nova-3 多语言低延迟识别，自带智能标点与格式整理")
        case .openAICompatibleCloud: return uiText("接入任意兼容 /audio/transcriptions 的云端或本机推理服务")
        }
    }

    public var badge: String {
        switch self {
        case .localQwenHTTP: return uiText("免费 · 离线")
        case .aliyunQwen: return uiText("中文推荐")
        case .volcengineDoubao: return uiText("口语强")
        case .googleGemini: return uiText("多模态")
        case .googleCloudSTT: return uiText("企业级")
        case .openai: return uiText("高精度")
        case .groq: return uiText("极速")
        case .deepgram: return uiText("多语快")
        case .openAICompatibleCloud: return uiText("自定义")
        }
    }

    public var symbolName: String {
        switch self {
        case .localQwenHTTP: return "laptopcomputer"
        case .aliyunQwen: return "cloud"
        case .volcengineDoubao: return "flame"
        case .googleGemini: return "sparkles"
        case .googleCloudSTT: return "waveform.circle"
        case .openai: return "bolt.horizontal.circle"
        case .groq: return "hare"
        case .deepgram: return "dot.radiowaves.left.and.right"
        case .openAICompatibleCloud: return "server.rack"
        }
    }

    public var consoleURLString: String? {
        switch self {
        case .localQwenHTTP: return nil
        case .aliyunQwen: return "https://bailian.console.aliyun.com/cn-beijing/model/settings/api-key"
        case .volcengineDoubao: return "https://console.volcengine.com/speech/app"
        case .googleGemini: return "https://aistudio.google.com/apikey"
        case .googleCloudSTT: return "https://console.cloud.google.com/apis/credentials"
        case .openai: return "https://platform.openai.com/api-keys"
        case .groq: return "https://console.groq.com/keys"
        case .deepgram: return "https://console.deepgram.com/"
        case .openAICompatibleCloud: return nil
        }
    }

    public var consoleLabel: String {
        switch self {
        case .aliyunQwen: return uiText("前往阿里云百炼获取 Key")
        case .volcengineDoubao: return uiText("前往火山引擎控制台")
        case .googleGemini: return uiText("前往 Google AI Studio")
        case .googleCloudSTT: return uiText("前往 Google Cloud 控制台")
        case .openai: return uiText("前往 OpenAI 控制台")
        case .groq: return uiText("前往 Groq 控制台")
        case .deepgram: return uiText("前往 Deepgram 控制台")
        case .localQwenHTTP, .openAICompatibleCloud: return ""
        }
    }

    public var presetModels: [String] {
        switch self {
        case .localQwenHTTP: return ["Qwen3-ASR-0.6B"]
        case .aliyunQwen: return ["qwen3-asr-flash", "qwen-audio-3.1-asr-flash", "qwen3-asr-flash-2025-09-08"]
        case .volcengineDoubao: return ["bigmodel"]
        case .googleGemini: return ["gemini-3.5-flash-lite"]
        case .googleCloudSTT: return ["default", "latest_long", "latest_short"]
        case .openai: return ["gpt-4o-mini-transcribe", "gpt-4o-transcribe", "whisper-1"]
        case .groq: return ["whisper-large-v3-turbo", "whisper-large-v3"]
        case .deepgram: return ["nova-3", "nova-2"]
        case .openAICompatibleCloud: return ["gpt-4o-mini-transcribe", "whisper-1"]
        }
    }

    public var defaultConfig: CloudASRConfig {
        switch self {
        case .localQwenHTTP:
            return CloudASRConfig(endpoint: "http://127.0.0.1:8412", model: "Qwen3-ASR-0.6B", credentialMode: .environment, apiKeyEnvVar: "")
        case .aliyunQwen:
            return CloudASRConfig(
                endpoint: "https://dashscope.aliyuncs.com/compatible-mode/v1/chat/completions",
                model: "qwen3-asr-flash",
                enableITN: true,
                credentialMode: .keychain,
                apiKeyEnvVar: "DASHSCOPE_API_KEY"
            )
        case .volcengineDoubao:
            return CloudASRConfig(
                endpoint: "https://openspeech.bytedance.com/api/v3/auc/bigmodel/recognize/flash",
                model: "bigmodel",
                resourceID: "volc.bigasr.auc_turbo",
                volcAuthMode: .apiKey,
                enableITN: true,
                credentialMode: .keychain,
                apiKeyEnvVar: "VOLC_ASR_API_KEY",
                secondaryKeyEnvVar: "VOLC_ASR_APP_KEY"
            )
        case .googleGemini:
            return CloudASRConfig(
                endpoint: "https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent",
                model: "gemini-3.5-flash-lite",
                enableITN: true,
                credentialMode: .keychain,
                apiKeyEnvVar: "GEMINI_API_KEY"
            )
        case .googleCloudSTT:
            return CloudASRConfig(
                endpoint: "https://speech.googleapis.com/v1/speech:recognize",
                model: "default",
                language: "cmn-Hans-CN",
                enableITN: true,
                credentialMode: .keychain,
                apiKeyEnvVar: "GOOGLE_STT_API_KEY"
            )
        case .openai:
            return CloudASRConfig(
                endpoint: "https://api.openai.com/v1/audio/transcriptions",
                model: "gpt-4o-mini-transcribe",
                enableITN: true,
                credentialMode: .keychain,
                apiKeyEnvVar: "OPENAI_API_KEY"
            )
        case .groq:
            return CloudASRConfig(
                endpoint: "https://api.groq.com/openai/v1/audio/transcriptions",
                model: "whisper-large-v3-turbo",
                enableITN: true,
                credentialMode: .keychain,
                apiKeyEnvVar: "GROQ_API_KEY"
            )
        case .deepgram:
            return CloudASRConfig(
                endpoint: "https://api.deepgram.com/v1/listen",
                model: "nova-3",
                language: "multi",
                enableITN: true,
                credentialMode: .keychain,
                apiKeyEnvVar: "DEEPGRAM_API_KEY"
            )
        case .openAICompatibleCloud:
            return CloudASRConfig(
                endpoint: "https://api.openai.com/v1/audio/transcriptions",
                model: "gpt-4o-mini-transcribe",
                enableITN: true,
                credentialMode: .keychain,
                apiKeyEnvVar: "OPENAI_API_KEY"
            )
        }
    }
}

public enum RewriteEngineMode: String, CaseIterable, Codable, Identifiable, Sendable {
    case localRules
    case openAICompatibleLLM

    public var id: String { rawValue }

    public var title: String {
        switch self {
        case .localRules: return uiText("本地安全规则引擎（推荐默认）")
        case .openAICompatibleLLM: return uiText("在线 LLM 文本润色（BYOK）")
        }
    }

    public var subtitle: String {
        switch self {
        case .localRules: return uiText("低风险自动纠错与排版，高风险改写仅作建议，支持逐项撤销")
        case .openAICompatibleLLM: return uiText("仅发送纯文本（不传音频），支持百炼 Qwen / DeepSeek / 本地 Ollama")
        }
    }
}

public enum HotkeyTriggerMode: String, CaseIterable, Codable, Identifiable, Sendable {
    case toggle
    case pushToTalk

    public var id: String { rawValue }

    public var title: String {
        switch self {
        case .toggle: return uiText("按一下开始 / 再按结束")
        case .pushToTalk: return uiText("按住说话 / 松开识别")
        }
    }
}

public enum HotkeyPreset: String, CaseIterable, Codable, Identifiable, Sendable {
    case optionSpace
    case controlShiftSpace
    case rightOptionHold
    case rightControlDoubleTap

    public var id: String { rawValue }

    public var title: String {
        switch self {
        case .optionSpace: return uiText("⌥ Space")
        case .controlShiftSpace: return uiText("⌃⇧ Space")
        case .rightOptionHold: return uiText("右 Option（长按）")
        case .rightControlDoubleTap: return uiText("右 Ctrl × 2")
        }
    }

    public var note: String {
        switch self {
        case .optionSpace: return uiText("按一次开始，再按一次结束")
        case .controlShiftSpace: return uiText("与大多数编辑器和输入法兼容")
        case .rightOptionHold: return uiText("按住说话，松开结束")
        case .rightControlDoubleTap: return uiText("双击开始，再双击结束")
        }
    }

    public var keyNames: String {
        switch self {
        case .optionSpace: return uiText("Option + 空格键")
        case .controlShiftSpace: return uiText("Control + Shift + 空格键")
        case .rightOptionHold, .rightControlDoubleTap: return title
        }
    }
}

public enum AppearanceMode: String, CaseIterable, Codable, Identifiable, Sendable {
    case system
    case light
    case dark

    public var id: String { rawValue }

    public var title: String {
        switch self {
        case .system: return uiText("跟随系统")
        case .light: return uiText("浅色")
        case .dark: return uiText("深色")
        }
    }
}

public enum AppPalette: String, CaseIterable, Codable, Identifiable, Sendable {
    case pearl
    case monoWarmGray
    case whiteOrange
    case whiteViolet
    case whiteBlue

    public var id: String { rawValue }

    public var title: String {
        switch self {
        case .pearl: return uiText("珠")
        case .monoWarmGray: return uiText("黑白 · 浅暖灰")
        case .whiteOrange: return uiText("白瓷橙")
        case .whiteViolet: return uiText("白瓷紫")
        case .whiteBlue: return uiText("白瓷蓝")
        }
    }

    public var subtitle: String {
        switch self {
        case .pearl: return uiText("八种颜色")
        case .monoWarmGray: return uiText("TaroBird 默认")
        case .whiteOrange: return uiText("小鸟羽色")
        case .whiteViolet: return uiText("芋泥尾羽")
        case .whiteBlue: return uiText("清爽纯白")
        }
    }
}

/// The eight colours of the pearl, in the order of the shader and of the phone keyboard.
public enum PearlColour: String, CaseIterable, Codable, Identifiable, Sendable {
    case dawn, sea, jade, peach, violet, amber, moon, smoke

    public var id: String { rawValue }
    public var index: Int { Self.allCases.firstIndex(of: self)! }
    public var title: String {
        switch self {
        case .dawn: return uiText("霞")
        case .sea: return uiText("海")
        case .jade: return uiText("玉")
        case .peach: return uiText("桃")
        case .violet: return uiText("紫")
        case .amber: return uiText("琥珀")
        case .moon: return uiText("月白")
        case .smoke: return uiText("墨晶")
        }
    }
}

/// What is on the desktop under the pearl while somebody speaks.
public enum RecordingLook: String, CaseIterable, Codable, Identifiable, Sendable {
    case ball, bar

    public var id: String { rawValue }
    public var title: String { self == .bar ? uiText("一条里有颗珠") : uiText("只有一颗珠") }
}

public enum PunctuationStyle: String, CaseIterable, Codable, Identifiable, Sendable {
    case standard
    case spaced
    case minimal

    public var id: String { rawValue }

    public var title: String {
        switch self {
        case .standard: return uiText("标准标点")
        case .spaced: return uiText("空格断句")
        case .minimal: return uiText("极简留空")
        }
    }

    public var badge: String {
        switch self {
        case .standard: return uiText("默认")
        case .spaced: return uiText("聊天风")
        case .minimal: return uiText("全留空")
        }
    }

    public var summary: String {
        switch self {
        case .standard: return uiText("正常中文全角标点；聊天场景单句仍省略末尾句号。")
        case .spaced: return uiText("逗号与句号改为空格，保留问号和感叹号（保护小数点、版本号与网址）。")
        case .minimal: return uiText("逗号、句号、问号、感叹号统一留空（仍保护小数点、版本号与网址）。")
        }
    }
}

public struct AppSettings: Codable, Equatable, Sendable {
    public var palette: AppPalette = .pearl
    public var pearl: PearlColour = .dawn
    public var recordingLook: RecordingLook = .ball
    public var appearanceMode: AppearanceMode = .system
    public var asrMode: ASREngineMode = .localQwenHTTP
    public var xasrInlinePreview = false
    public var localQwenURL: String = "http://127.0.0.1:8412"
    public var asrTimeoutSeconds: Double = 25

    // External APIs are strictly opt-in and never persist raw secrets in settings.
    public var allowExternalAudioUpload: Bool = false
    /// Providers for which the user has explicitly consented to uploading audio (raw values of ASREngineMode).
    public var consentedCloudProviders: [String] = []
    /// Per-provider non-secret cloud settings keyed by ASREngineMode.rawValue.
    public var cloudProviderConfigs: [String: CloudASRConfig] = [:]
    // A custom server must not inherit the previous server's saved Keychain/session key.
    public var customCredentialEndpoints: [String: String] = [:]

    public func credentialMatchesEndpoint(for mode: ASREngineMode, config: CloudASRConfig) -> Bool {
        mode != .openAICompatibleCloud || config.credentialMode == .environment ||
            customCredentialEndpoints[config.credentialMode.rawValue] == config.endpoint
    }

    // Legacy v0.1/v0.2 fields retained for backwards-compatible JSON decoding and custom OpenAI-compatible mode.
    public var cloudASREndpoint: String = "https://api.openai.com/v1/audio/transcriptions"
    public var cloudASRModel: String = "gpt-4o-mini-transcribe"
    public var cloudASRKeyEnvVar: String = "OPENAI_API_KEY"

    public var rewriteMode: RewriteEngineMode = .localRules
    public var allowExternalTextPolish: Bool = false
    public var remoteLLMEndpoint: String = "https://dashscope.aliyuncs.com/compatible-mode/v1/chat/completions"
    public var remoteLLMModel: String = "qwen3.8-flash"
    public var remoteLLMKeyEnvVar: String = "DASHSCOPE_API_KEY"

    /// Master switch for optional AI backend polishing (Issue #11). Off by default.
    public var aiPolishEnabled: Bool = false
    /// Active preset ID from `RewritePresetCatalog`.
    public var rewritePresetID: String = "deepseek"
    /// Per-preset non-secret polish settings keyed by preset ID so switching never erases another preset.
    public var rewriteProviderConfigs: [String: RewriteProviderConfig] = [:]
    /// Trigger condition mode for auto-polish: `.always` (default), `.chars`, or `.duration`.
    public var rewriteTriggerMode: RewriteTriggerMode = .always
    /// Polish depth tier: `.light`, `.natural` (default), or `.concise`.
    public var rewriteIntensity: RewriteIntensity = .natural
    /// Optional stylistic tone for AI polish (`.none` by default).
    public var rewriteToneStyle: RewriteToneStyle = .none
    /// Optional user-specified extra polish guidance appended to the LLM user message.
    public var rewriteCustomInstruction: String = ""
    /// Minimum effective character count (excluding whitespace/punctuation) to auto-trigger AI polish.
    public var rewriteMinChars: Int = 60
    /// Minimum recording duration in seconds to auto-trigger AI polish when `rewriteTriggerMode == .duration`.
    public var rewriteMinDurationSeconds: Int = 10
    /// Direct-insert wait budget in seconds before falling back to local rules (default 2.5 s).
    public var rewriteDirectTimeoutSeconds: Double = 2.5
    /// When enabled, rejects AI rewrites whose numbers, times, negations, or length diverge too far from raw speech.
    /// Off by default so expressive tone styles (romantic, poetic, humorous, warm) and creative rewrites pass through freely.
    public var rewriteStrictGuard: Bool = false

    public var privateAppBundleIDs: [String] = [
        "com.apple.keychainaccess",
        "com.apple.Passwords",
        "com.agilebits.onepassword7",
        "com.1password.1password",
        "com.apple.Terminal",
        "com.googlecode.iterm2",
        "com.mitchellh.ghostty"
    ] + Self.addedPasswordManagers + [
        "dev.warp.Warp-Stable",
        "net.kovidgoyal.kitty",
        "org.alacritty",
        "com.github.wez.wezterm",
        "com.termius.mac"
    ]
    private static let addedPasswordManagers = ["com.bitwarden.desktop", "org.keepassxc.keepassxc"]
    /// Records which additions a saved list has already received, so removed entries stay removed.
    public var privateAppDefaultsVersion = 1

    public var commitStyle: CommitStyle = .directWithUndo
    public var defaultScene: SceneMode = .auto

    public var autoSpaceCJK: Bool = true
    public var normalizePunctuation: Bool = true
    public var punctuationStyle: PunctuationStyle = .standard
    public var punctuationChatOnly: Bool = false
    public var removeFillers: Bool = true
    public var applySelfCorrection: Bool = true
    public var autoApplyHighRiskEdits: Bool = false
    public var autoBulletedList: Bool = true
    public var enableHomophoneHints: Bool = true
    public var enableFuzzyPinyin: Bool = true
    public var enableAssociations: Bool = true
    public var maxAssociations: Int = 5
    public var autoLearnCorrections: Bool = false
    /// Watch the text we just typed for a short while and remember the words the owner replaces.
    public var learnFromEdits: Bool = true
    /// Correct words that sound almost like a lexicon term, unless they are ordinary words.
    public var fixSoundAlikes: Bool = true
    /// Only with a membership: words and associations are the same on all of the owner's devices.
    public var syncLexicon: Bool = true
    /// Copied text goes to the owner's other devices. Off until the owner wants it.
    public var syncClipboard: Bool = false
    /// Text copied on another device is ready to paste here.
    public var takeRemoteClipboard: Bool = true
    public var restoreClipboard: Bool = true
    /// A line on the desktop after every insertion. The text itself is there to see, so it is off.
    public var showPasteNotice: Bool = false
    public var guardFocusChange: Bool = true

    public var customHotkey: CustomHotkey?
    public var cancelHotkey: CustomHotkey?
    public var useCustomHotkey = false
    /// Extra keys that dictate straight into a translation or a style. None has a key until the user records one.
    public var dictationShortcuts = DictationShortcut.standard
    /// The language ordinary dictation is translated into. Nil inserts what was said.
    public var dictationTranslation: TranslationLanguage?
    public var hotkeyMode: HotkeyTriggerMode = .toggle
    public var hotkeyPreset: HotkeyPreset = .optionSpace
    public var showFloatingHUD: Bool = true
    public var hasCompletedOnboarding: Bool = false

    public init() {}

    public func cloudConfig(for mode: ASREngineMode) -> CloudASRConfig {
        if let saved = cloudProviderConfigs[mode.rawValue] {
            return saved
        }
        if mode == .openAICompatibleCloud {
            var base = mode.defaultConfig
            base.endpoint = cloudASREndpoint
            base.model = cloudASRModel
            base.apiKeyEnvVar = cloudASRKeyEnvVar
            return base
        }
        return mode.defaultConfig
    }

    public mutating func setCloudConfig(_ config: CloudASRConfig, for mode: ASREngineMode) {
        guard mode.isCloud else { return }
        let previous = cloudConfig(for: mode)
        var config = config
        if config.endpoint != previous.endpoint {
            setUploadConsent(false, for: mode)
            // Do not implicitly reuse the old server's environment key at another origin.
            if mode == .openAICompatibleCloud && config.apiKeyEnvVar == previous.apiKeyEnvVar {
                config.apiKeyEnvVar = ""
            }
        }
        cloudProviderConfigs[mode.rawValue] = config
        if mode == .openAICompatibleCloud {
            cloudASREndpoint = config.endpoint
            cloudASRModel = config.model
            cloudASRKeyEnvVar = config.apiKeyEnvVar
        }
    }

    public func isUploadConsented(for mode: ASREngineMode) -> Bool {
        guard mode.isCloud, allowExternalAudioUpload else { return false }
        return consentedCloudProviders.contains(mode.rawValue)
    }

    public mutating func setUploadConsent(_ allowed: Bool, for mode: ASREngineMode) {
        guard mode.isCloud else { return }
        if allowed {
            guard mode.acceptsEndpoint(cloudConfig(for: mode).endpoint) else { return }
            if !consentedCloudProviders.contains(mode.rawValue) {
                consentedCloudProviders.append(mode.rawValue)
            }
            allowExternalAudioUpload = true
        } else {
            consentedCloudProviders.removeAll { $0 == mode.rawValue }
            if consentedCloudProviders.isEmpty {
                allowExternalAudioUpload = false
            }
        }
    }

    public var activeRewritePreset: RewritePreset {
        RewritePresetCatalog.shared.preset(id: rewritePresetID)
    }

    public func effectivePunctuationStyle(for scene: SceneMode, action: DictationAction? = nil) -> PunctuationStyle {
        guard punctuationStyle != .standard else { return .standard }
        // The chat styles drop Chinese punctuation. Other languages need theirs to be readable.
        if let language = action?.language, language != .chinese { return .standard }
        if scene == .coding { return .standard }
        if punctuationChatOnly && scene != .chat { return .standard }
        return punctuationStyle
    }

    public func rewriteConfig(for presetID: String? = nil) -> RewriteProviderConfig {
        let id = presetID ?? rewritePresetID
        let preset = RewritePresetCatalog.shared.preset(id: id)
        if let saved = rewriteProviderConfigs[id] {
            var cfg = saved
            if cfg.legacyEndpoint == nil && cfg.apiKeyEnvVar.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && !preset.envVar.isEmpty {
                cfg.apiKeyEnvVar = preset.envVar
            }
            return cfg
        }
        return preset.defaultConfig
    }

    /// The speech key may only go to a host that already receives it.
    public func canReuseSpeechKey(for presetID: String, config: RewriteProviderConfig? = nil) -> Bool {
        let preset = RewritePresetCatalog.shared.preset(id: presetID)
        guard let mode = preset.reusableASR else { return false }
        func host(_ address: String) -> String? {
            URL(string: address.trimmingCharacters(in: .whitespacesAndNewlines))?.host?.lowercased()
        }
        guard let target = host(effectiveRewriteEndpoint(for: presetID, config: config)) else { return false }
        return target == host(preset.endpoint) || target == host(cloudConfig(for: mode).endpoint)
    }

    public func effectiveRewriteEndpoint(for presetID: String? = nil, config: RewriteProviderConfig? = nil) -> String {
        let id = presetID ?? rewritePresetID
        let preset = RewritePresetCatalog.shared.preset(id: id)
        let cfg = config ?? rewriteConfig(for: id)
        let raw = cfg.endpoint.trimmingCharacters(in: .whitespacesAndNewlines)
        return raw.isEmpty ? preset.endpoint.trimmingCharacters(in: .whitespacesAndNewlines) : raw
    }

    public mutating func setRewriteConfig(_ config: RewriteProviderConfig, for presetID: String? = nil) {
        let id = presetID ?? rewritePresetID
        guard !config.endpoint.contains(where: { "?#@".contains($0) }) else { return }
        let old = rewriteConfig(for: id)
        var config = config
        config.legacyEndpoint = old.legacyEndpoint
        let prior = effectiveRewriteEndpoint(for: id, config: old)
        if prior != effectiveRewriteEndpoint(for: id, config: config) {
            // A rejected address saved by an older build must not follow a corrected URL into settings.
            let original = old.legacyEndpoint ?? prior
            config.legacyEndpoint = original.contains(where: { "?#@".contains($0) }) ? "" : original
            config.reuseASRKey = false
            if config.apiKeyEnvVar == old.apiKeyEnvVar { config.apiKeyEnvVar = "" }
        }
        rewriteProviderConfigs[id] = config
        if id == rewritePresetID {
            syncLegacyRewriteFields(from: config)
        }
    }

    public mutating func selectRewritePreset(_ presetID: String) {
        let preset = RewritePresetCatalog.shared.preset(id: presetID)
        rewritePresetID = preset.id
        let cfg = rewriteConfig(for: preset.id)
        syncLegacyRewriteFields(from: cfg)
    }

    public mutating func syncLegacyRewriteFields(from config: RewriteProviderConfig? = nil) {
        let cfg = config ?? rewriteConfig(for: rewritePresetID)
        let ep = effectiveRewriteEndpoint(for: rewritePresetID, config: cfg)
        let isLoopback = URL(string: ep).map(EngineEndpoint.loopback) ?? cfg.isLoopbackEndpoint
        remoteLLMEndpoint = ep
        remoteLLMModel = cfg.model
        remoteLLMKeyEnvVar = cfg.apiKeyEnvVar
        rewriteMode = aiPolishEnabled ? .openAICompatibleLLM : .localRules
        if aiPolishEnabled && !isLoopback {
            allowExternalTextPolish = true
        }
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let d = AppSettings()
        palette = (try? c.decodeIfPresent(AppPalette.self, forKey: .palette)) ?? d.palette
        // There is only the pearl now. Who had chosen one of the older colours gets the ball closest to it.
        let closest: PearlColour = switch palette { case .whiteOrange: .amber; case .whiteViolet: .violet; case .whiteBlue: .sea; default: d.pearl }
        pearl = (try? c.decodeIfPresent(PearlColour.self, forKey: .pearl)) ?? closest
        palette = .pearl
        recordingLook = (try? c.decodeIfPresent(RecordingLook.self, forKey: .recordingLook)) ?? d.recordingLook
        appearanceMode = (try? c.decodeIfPresent(AppearanceMode.self, forKey: .appearanceMode)) ?? d.appearanceMode
        asrMode = (try? c.decodeIfPresent(ASREngineMode.self, forKey: .asrMode)) ?? d.asrMode
        xasrInlinePreview = (try? c.decode(Bool.self, forKey: .xasrInlinePreview)) ?? false
        localQwenURL = (try? c.decodeIfPresent(String.self, forKey: .localQwenURL)) ?? d.localQwenURL
        asrTimeoutSeconds = (try? c.decodeIfPresent(Double.self, forKey: .asrTimeoutSeconds)) ?? d.asrTimeoutSeconds
        allowExternalAudioUpload = (try? c.decodeIfPresent(Bool.self, forKey: .allowExternalAudioUpload)) ?? d.allowExternalAudioUpload
        let decodedConsented = try? c.decodeIfPresent([String].self, forKey: .consentedCloudProviders)
        if let decodedConsented {
            consentedCloudProviders = Array(Set(decodedConsented)).sorted()
        } else if !c.contains(.consentedCloudProviders), !c.contains(.cloudProviderConfigs),
                  allowExternalAudioUpload, asrMode == .openAICompatibleCloud,
                  let legacyEndpoint = try? c.decode(String.self, forKey: .cloudASREndpoint),
                  asrMode.acceptsEndpoint(legacyEndpoint) {
            // Preserve consent only for the previously active cloud mode when upgrading from v0.1/v0.2.
            consentedCloudProviders = [asrMode.rawValue]
        } else {
            consentedCloudProviders = []
        }
        let decodedConfigs = try? c.decodeIfPresent([String: CloudASRConfig].self, forKey: .cloudProviderConfigs)
        cloudProviderConfigs = decodedConfigs ?? d.cloudProviderConfigs
        customCredentialEndpoints = (try? c.decodeIfPresent([String: String].self, forKey: .customCredentialEndpoints)) ?? [:]
        if decodedConfigs == nil && c.contains(.cloudProviderConfigs) {
            consentedCloudProviders = []
            allowExternalAudioUpload = false
        }
        cloudASREndpoint = (try? c.decodeIfPresent(String.self, forKey: .cloudASREndpoint)) ?? d.cloudASREndpoint
        cloudASRModel = (try? c.decodeIfPresent(String.self, forKey: .cloudASRModel)) ?? d.cloudASRModel
        cloudASRKeyEnvVar = (try? c.decodeIfPresent(String.self, forKey: .cloudASRKeyEnvVar)) ?? d.cloudASRKeyEnvVar
        if decodedConfigs == nil && c.contains(.cloudASRKeyEnvVar) {
            var migrated = ASREngineMode.openAICompatibleCloud.defaultConfig
            migrated.endpoint = cloudASREndpoint
            migrated.model = cloudASRModel
            migrated.apiKeyEnvVar = cloudASRKeyEnvVar
            migrated.credentialMode = .environment
            cloudProviderConfigs[ASREngineMode.openAICompatibleCloud.rawValue] = migrated
        }
        rewriteMode = (try? c.decodeIfPresent(RewriteEngineMode.self, forKey: .rewriteMode)) ?? d.rewriteMode
        allowExternalTextPolish = (try? c.decodeIfPresent(Bool.self, forKey: .allowExternalTextPolish)) ?? d.allowExternalTextPolish
        remoteLLMEndpoint = (try? c.decodeIfPresent(String.self, forKey: .remoteLLMEndpoint)) ?? d.remoteLLMEndpoint
        let rawLegacyModel = (try? c.decodeIfPresent(String.self, forKey: .remoteLLMModel)) ?? d.remoteLLMModel
        let trimmedLegacyModel = rawLegacyModel.trimmingCharacters(in: .whitespacesAndNewlines)
        remoteLLMModel = trimmedLegacyModel.caseInsensitiveCompare("qwen-turbo") == .orderedSame ? "qwen3.8-flash" : rawLegacyModel
        remoteLLMKeyEnvVar = (try? c.decodeIfPresent(String.self, forKey: .remoteLLMKeyEnvVar)) ?? d.remoteLLMKeyEnvVar

        let decodedAIEnabled = try? c.decodeIfPresent(Bool.self, forKey: .aiPolishEnabled)
        let decodedPresetID = try? c.decodeIfPresent(String.self, forKey: .rewritePresetID)
        let decodedRewriteConfigs = try? c.decodeIfPresent([String: RewriteProviderConfig].self, forKey: .rewriteProviderConfigs)
        rewriteProviderConfigs = decodedRewriteConfigs ?? [:]
        if let enabled = decodedAIEnabled {
            aiPolishEnabled = enabled
        } else {
            aiPolishEnabled = (rewriteMode == .openAICompatibleLLM)
        }
        if let pid = decodedPresetID, !pid.isEmpty {
            rewritePresetID = pid
        } else if decodedAIEnabled == nil && rewriteMode == .openAICompatibleLLM {
            let matched = RewritePresetCatalog.shared.matchPreset(forEndpoint: remoteLLMEndpoint)
            let targetID = matched?.id ?? "custom"
            rewritePresetID = targetID
            if rewriteProviderConfigs[targetID] == nil {
                var migrated = (matched ?? RewritePresetCatalog.shared.customPreset).defaultConfig
                if !remoteLLMEndpoint.isEmpty { migrated.endpoint = remoteLLMEndpoint }
                if !remoteLLMModel.isEmpty { migrated.model = remoteLLMModel }
                migrated.credentialMode = .environment
                migrated.apiKeyEnvVar = remoteLLMKeyEnvVar
                rewriteProviderConfigs[targetID] = migrated
            }
        } else {
            rewritePresetID = d.rewritePresetID
        }
        rewriteTriggerMode = (try? c.decodeIfPresent(RewriteTriggerMode.self, forKey: .rewriteTriggerMode)) ?? d.rewriteTriggerMode
        rewriteIntensity = (try? c.decodeIfPresent(RewriteIntensity.self, forKey: .rewriteIntensity)) ?? d.rewriteIntensity
        rewriteToneStyle = (try? c.decodeIfPresent(RewriteToneStyle.self, forKey: .rewriteToneStyle)) ?? d.rewriteToneStyle
        rewriteCustomInstruction = String(((try? c.decodeIfPresent(String.self, forKey: .rewriteCustomInstruction)) ?? d.rewriteCustomInstruction).prefix(200))
        let decodedMinChars = (try? c.decodeIfPresent(Int.self, forKey: .rewriteMinChars)) ?? d.rewriteMinChars
        rewriteMinChars = max(1, min(1500, decodedMinChars))
        let decodedMinDur = (try? c.decodeIfPresent(Int.self, forKey: .rewriteMinDurationSeconds)) ?? d.rewriteMinDurationSeconds
        rewriteMinDurationSeconds = max(1, min(180, decodedMinDur))
        let decodedTimeout = (try? c.decodeIfPresent(Double.self, forKey: .rewriteDirectTimeoutSeconds)) ?? d.rewriteDirectTimeoutSeconds
        rewriteDirectTimeoutSeconds = max(0.5, min(10.0, decodedTimeout))
        rewriteStrictGuard = (try? c.decodeIfPresent(Bool.self, forKey: .rewriteStrictGuard)) ?? d.rewriteStrictGuard
        privateAppBundleIDs = (try? c.decodeIfPresent([String].self, forKey: .privateAppBundleIDs)) ?? d.privateAppBundleIDs
        if ((try? c.decodeIfPresent(Int.self, forKey: .privateAppDefaultsVersion)) ?? 0) < 1 {
            // Password managers only. Existing users may rely on online polish in their terminal.
            let known = Set(privateAppBundleIDs.map { $0.lowercased() })
            privateAppBundleIDs += Self.addedPasswordManagers.filter { !known.contains($0.lowercased()) }
        }
        commitStyle = (try? c.decodeIfPresent(CommitStyle.self, forKey: .commitStyle)) ?? d.commitStyle
        defaultScene = (try? c.decodeIfPresent(SceneMode.self, forKey: .defaultScene)) ?? d.defaultScene
        autoSpaceCJK = (try? c.decodeIfPresent(Bool.self, forKey: .autoSpaceCJK)) ?? d.autoSpaceCJK
        normalizePunctuation = (try? c.decodeIfPresent(Bool.self, forKey: .normalizePunctuation)) ?? d.normalizePunctuation
        punctuationStyle = (try? c.decodeIfPresent(PunctuationStyle.self, forKey: .punctuationStyle)) ?? d.punctuationStyle
        punctuationChatOnly = (try? c.decodeIfPresent(Bool.self, forKey: .punctuationChatOnly)) ?? d.punctuationChatOnly
        removeFillers = (try? c.decodeIfPresent(Bool.self, forKey: .removeFillers)) ?? d.removeFillers
        applySelfCorrection = (try? c.decodeIfPresent(Bool.self, forKey: .applySelfCorrection)) ?? d.applySelfCorrection
        autoApplyHighRiskEdits = (try? c.decodeIfPresent(Bool.self, forKey: .autoApplyHighRiskEdits)) ?? d.autoApplyHighRiskEdits
        autoBulletedList = (try? c.decodeIfPresent(Bool.self, forKey: .autoBulletedList)) ?? d.autoBulletedList
        enableHomophoneHints = (try? c.decodeIfPresent(Bool.self, forKey: .enableHomophoneHints)) ?? d.enableHomophoneHints
        enableFuzzyPinyin = (try? c.decodeIfPresent(Bool.self, forKey: .enableFuzzyPinyin)) ?? d.enableFuzzyPinyin
        enableAssociations = (try? c.decodeIfPresent(Bool.self, forKey: .enableAssociations)) ?? d.enableAssociations
        maxAssociations = (try? c.decodeIfPresent(Int.self, forKey: .maxAssociations)) ?? d.maxAssociations
        autoLearnCorrections = (try? c.decodeIfPresent(Bool.self, forKey: .autoLearnCorrections)) ?? d.autoLearnCorrections
        syncLexicon = (try? c.decodeIfPresent(Bool.self, forKey: .syncLexicon)) ?? d.syncLexicon
        syncClipboard = (try? c.decodeIfPresent(Bool.self, forKey: .syncClipboard)) ?? d.syncClipboard
        takeRemoteClipboard = (try? c.decodeIfPresent(Bool.self, forKey: .takeRemoteClipboard)) ?? d.takeRemoteClipboard
        learnFromEdits = (try? c.decodeIfPresent(Bool.self, forKey: .learnFromEdits)) ?? d.learnFromEdits
        fixSoundAlikes = (try? c.decodeIfPresent(Bool.self, forKey: .fixSoundAlikes)) ?? d.fixSoundAlikes
        restoreClipboard = (try? c.decodeIfPresent(Bool.self, forKey: .restoreClipboard)) ?? d.restoreClipboard
        showPasteNotice = (try? c.decodeIfPresent(Bool.self, forKey: .showPasteNotice)) ?? d.showPasteNotice
        guardFocusChange = (try? c.decodeIfPresent(Bool.self, forKey: .guardFocusChange)) ?? d.guardFocusChange
        hotkeyPreset = (try? c.decodeIfPresent(HotkeyPreset.self, forKey: .hotkeyPreset)) ?? d.hotkeyPreset
        if let saved = try? c.decode(CustomHotkey.self, forKey: .customHotkey), saved.isValid {
            customHotkey = saved
            useCustomHotkey = (try? c.decode(Bool.self, forKey: .useCustomHotkey)) ?? false
        }
        if var cancel = try? c.decode(CustomHotkey.self, forKey: .cancelHotkey), cancel.isValid {
            cancel.hold = false
            cancelHotkey = cancel
        }
        if let saved = try? c.decode([DictationShortcut.Lenient].self, forKey: .dictationShortcuts) {
            dictationShortcuts = DictationShortcut.restored(saved.compactMap(\.value))
        }
        dictationTranslation = try? c.decode(TranslationLanguage.self, forKey: .dictationTranslation)
        hotkeyMode = (activeHotkey?.hold ?? (hotkeyPreset == .rightOptionHold)) ? .pushToTalk : .toggle
        showFloatingHUD = (try? c.decodeIfPresent(Bool.self, forKey: .showFloatingHUD)) ?? d.showFloatingHUD
        hasCompletedOnboarding = (try? c.decodeIfPresent(Bool.self, forKey: .hasCompletedOnboarding)) ?? d.hasCompletedOnboarding
    }
}

public enum LocalServiceState: Equatable, Sendable {
    case offline, loading, busy, conflict, failed, shared, resident, residentWithConflict

    public var hasConflict: Bool { self == .conflict || self == .residentWithConflict }
}

public struct EngineHealth: Equatable, Sendable {
    public var localState: LocalServiceState?
    public var isSenseVoice: Bool = false
    public var isXASR: Bool = false
    public var isParaformer = false
    public var supportsXASRPreview = false
    /// The name of a local model other than Qwen.
    public var modelLabel: String? { isXASR ? "X-ASR" : isParaformer ? "Paraformer" : isSenseVoice ? "SenseVoice" : nil }
    public var isHealthy: Bool
    public var location: EngineLocation
    public var title: String
    public var detail: String
    public var latencyMs: Int?
    public var checkedAt: Date

    public init(
        isHealthy: Bool,
        location: EngineLocation = .local,
        title: String,
        detail: String,
        latencyMs: Int? = nil,
        checkedAt: Date = Date(),
        localState: LocalServiceState? = nil
    ) {
        self.localState = localState
        self.isHealthy = isHealthy
        self.location = location
        self.title = title
        self.detail = detail
        self.latencyMs = latencyMs
        self.checkedAt = checkedAt
    }

    public static var unknown: EngineHealth { EngineHealth(
        isHealthy: false,
        location: .local,
        title: uiText("待检测"),
        detail: uiText("尚未检测识别服务"),
        latencyMs: nil
    ) }
}

public struct LexiconExportBundle: Codable, Sendable {
    public var version: Int
    public var exportedAt: Date
    public var entries: [LexiconEntry]
    public var associations: [AssociationRule]

    public init(
        version: Int = 1,
        exportedAt: Date = Date(),
        entries: [LexiconEntry],
        associations: [AssociationRule]
    ) {
        self.version = version
        self.exportedAt = exportedAt
        self.entries = entries
        self.associations = associations
    }
}
