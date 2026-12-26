import Foundation

public final class LexiconStore {
    public let dataDirectory: URL
    public private(set) var entries: [LexiconEntry] = []
    public private(set) var associations: [AssociationRule] = []
    public private(set) var history: [HistoryRecord] = []
    /// What automatic learning has seen, newest first.
    public private(set) var learned: [LearnedCorrection] = []
    public var settings: AppSettings = AppSettings()

    public private(set) var lastPersistenceError: String?
    /// Counts failed saves, so a caller can tell whether its own change reached the disk.
    public private(set) var persistenceFailures = 0
    private var unreadable = Set<URL>()
    private let encoder: JSONEncoder
    private let decoder: JSONDecoder

    public init(dataDirectory: URL? = nil, seedIfEmpty: Bool = true) {
        if let dir = dataDirectory {
            self.dataDirectory = dir
        } else if let envDir = ProcessInfo.processInfo.environment["QINGYU_DATA_DIR"], !envDir.isEmpty {
            self.dataDirectory = URL(fileURLWithPath: envDir, isDirectory: true)
        } else {
            let support = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
                ?? URL(fileURLWithPath: NSTemporaryDirectory(), isDirectory: true)
            self.dataDirectory = support.appendingPathComponent("QingYuIME", isDirectory: true)
        }

        let enc = JSONEncoder()
        enc.outputFormatting = [.prettyPrinted, .sortedKeys]
        enc.dateEncodingStrategy = .iso8601
        self.encoder = enc

        let dec = JSONDecoder()
        dec.dateDecodingStrategy = .iso8601
        self.decoder = dec

        try? FileManager.default.createDirectory(at: self.dataDirectory, withIntermediateDirectories: true)
        loadAll(seedIfEmpty: seedIfEmpty)
    }

    private var entriesURL: URL { dataDirectory.appendingPathComponent("lexicon.json") }
    private var associationsURL: URL { dataDirectory.appendingPathComponent("associations.json") }
    private var historyURL: URL { dataDirectory.appendingPathComponent("history.json") }
    private var settingsURL: URL { dataDirectory.appendingPathComponent("settings.json") }
    private var learnedURL: URL { dataDirectory.appendingPathComponent("learned.json") }

    public func loadAll(seedIfEmpty: Bool = true) {
        if let loaded: [LexiconEntry] = readRows(entriesURL) {
            entries = loaded
        } else if seedIfEmpty && !unreadable.contains(entriesURL) {
            entries = Self.defaultEntries()
            saveEntries()
        }

        if let loaded: [AssociationRule] = readRows(associationsURL) {
            associations = loaded
        } else if seedIfEmpty && !unreadable.contains(associationsURL) {
            associations = Self.defaultAssociations()
            saveAssociations()
        }

        if let loaded: [HistoryRecord] = readRows(historyURL) {
            history = loaded
        } else {
            history = []
        }
        learned = readRows(learnedURL) ?? []

        if let loaded: AppSettings = readJSON(settingsURL) {
            settings = loaded
        } else {
            settings = AppSettings()
        }
    }

    public func saveEntries() { writeJSON(entries, to: entriesURL) }
    public func saveAssociations() { writeJSON(associations, to: associationsURL) }
    @discardableResult public func saveHistory() -> Bool { writeJSON(history, to: historyURL) }
    @discardableResult public func saveSettings() -> Bool { writeJSON(settings, to: settingsURL) }

    public func resetDefaults() {
        entries = Self.defaultEntries()
        associations = Self.defaultAssociations()
        saveEntries()
        saveAssociations()
    }

    public func replaceEntries(_ newEntries: [LexiconEntry]) {
        entries = newEntries
        saveEntries()
    }

    public func replaceAssociations(_ newAssociations: [AssociationRule]) {
        associations = newAssociations
        saveAssociations()
    }

    // MARK: - Conflict & Duplicate Detection

    public func detectConflicts(for candidate: LexiconEntry, ignoringID: UUID? = nil) -> [LexiconConflict] {
        let term = candidate.term.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !term.isEmpty else { return [] }
        let ignore = ignoringID ?? candidate.id
        var conflicts: [LexiconConflict] = []
        // “GitHub, github” is one alias, and an alias that only repeats the term is none.
        var seen: Set = [term.lowercased()]
        let aliases = candidate.aliases.filter { seen.insert($0.lowercased()).inserted }

        for other in entries where other.id != ignore {
            let sameTerm = other.term.caseInsensitiveCompare(term) == .orderedSame
            if sameTerm {
                conflicts.append(LexiconConflict(
                    severity: .error,
                    kind: .duplicateTerm,
                    message: uiText("与已有词条「\(other.term)」重复（忽略大小写）"),
                    entryIDs: [other.id]
                ))
            }
            if !sameTerm && other.aliases.contains(where: { $0.caseInsensitiveCompare(term) == .orderedSame }) {
                conflicts.append(LexiconConflict(
                    severity: .warning,
                    kind: .aliasMatchesExistingTerm,
                    message: uiText("词条「\(term)」同时是「\(other.term)」的替换别名，可能触发意外改写"),
                    entryIDs: [other.id]
                ))
            }
            for alias in aliases {
                if other.term.caseInsensitiveCompare(alias) == .orderedSame {
                    conflicts.append(LexiconConflict(
                        severity: .warning,
                        kind: .aliasMatchesExistingTerm,
                        message: uiText("别名「\(alias)」与已有词条「\(other.term)」同名，可能覆盖标准词"),
                        entryIDs: [other.id]
                    ))
                }
                if other.aliases.contains(where: { $0.caseInsensitiveCompare(alias) == .orderedSame }) {
                    conflicts.append(LexiconConflict(
                        severity: .warning,
                        kind: .duplicateAlias,
                        message: uiText("别名「\(alias)」已被词条「\(other.term)」使用，归属冲突"),
                        entryIDs: [other.id]
                    ))
                }
            }
            if PinyinHelper.isPureCJK(term) && PinyinHelper.isPureCJK(other.term)
                && term != other.term && candidate.pinyin == other.pinyin && !candidate.pinyin.isEmpty {
                conflicts.append(LexiconConflict(
                    severity: .info,
                    kind: .samePinyinInfo,
                    message: uiText("与已有词条「\(other.term)」同音（\(candidate.pinyin)），将按置顶与词频排序"),
                    entryIDs: [other.id]
                ))
            }
        }

        for alias in aliases {
            if let risk = ChineseFormatter.numberOrNegationRisk(from: alias, to: term) {
                conflicts.append(LexiconConflict(
                    severity: .warning,
                    kind: .riskyAlias,
                    message: uiText("别名「\(alias) → \(term)」\(risk)，系统将默认供确认而非静默替换"),
                    entryIDs: []
                ))
            }
        }
        return conflicts
    }

    public func allConflicts() -> [LexiconConflict] {
        var out: [LexiconConflict] = []
        var seen = Set<String>()

        var aliasOwners: [String: [LexiconEntry]] = [:]
        var termOwners: [String: [LexiconEntry]] = [:]

        for e in entries {
            termOwners[e.term.lowercased(), default: []].append(e)
            var seenAliasLowerForEntry = Set<String>()
            for a in e.aliases {
                let key = a.lowercased()
                if seenAliasLowerForEntry.insert(key).inserted {
                    aliasOwners[key, default: []].append(e)
                }
            }
        }

        for (_, list) in termOwners where list.count > 1 {
            let names = list.map(\.term).joined(separator: " / ")
            let msg = uiText("存在重复词条：\(names)")
            if seen.insert(msg).inserted {
                out.append(LexiconConflict(severity: .error, kind: .duplicateTerm, message: msg, entryIDs: list.map(\.id)))
            }
        }

        for (aliasLower, owners) in aliasOwners {
            if owners.count > 1 {
                let sampleAlias = owners[0].aliases.first { $0.lowercased() == aliasLower } ?? aliasLower
                let names = owners.map(\.term).joined(separator: uiText("、"))
                let msg = uiText("别名「\(sampleAlias)」同时指向：\(names)")
                if seen.insert(msg).inserted {
                    out.append(LexiconConflict(severity: .warning, kind: .duplicateAlias, message: msg, entryIDs: owners.map(\.id)))
                }
            }
            if let termList = termOwners[aliasLower] {
                for t in termList {
                    let otherOwners = owners.filter { $0.id != t.id }
                    if !otherOwners.isEmpty {
                        let names = otherOwners.map(\.term).joined(separator: uiText("、"))
                        let msg = uiText("「\(t.term)」既是标准词，又是「\(names)」的别名")
                        if seen.insert(msg).inserted {
                            out.append(LexiconConflict(severity: .warning, kind: .aliasMatchesExistingTerm, message: msg, entryIDs: [t.id] + otherOwners.map(\.id)))
                        }
                    }
                }
            }
        }

        // The dictionaries above have no order of their own.
        return out.sorted { $0.severity != $1.severity ? $0.severity > $1.severity : $0.message < $1.message }
    }

    public func conflictEntryIDs() -> Set<UUID> {
        var ids = Set<UUID>()
        for c in allConflicts() where c.severity >= .warning {
            ids.formUnion(c.entryIDs)
        }
        return ids
    }

    // MARK: - Import Preview & Apply

    // CSV uses the TSV export columns. Reject malformed records, including multi-line
    // quoted values, so a partial file cannot be mistaken for a list of plain terms.
    private static func csvColumns(_ line: String) -> [String]? {
        var fields: [String] = []
        var current = ""
        var quoted = false
        var closed = false
        for char in line {
            if char == "\"" {
                if quoted { quoted = false; closed = true }
                else if closed { current.append(char); quoted = true; closed = false }
                else if current.isEmpty { quoted = true }
                else { return nil }
            } else if char == "," && !quoted {
                fields.append(current)
                current = ""
                closed = false
            } else if closed {
                if !char.isWhitespace { return nil }
            } else {
                current.append(char)
            }
        }
        return quoted ? nil : fields + [current]
    }

    /// Keep the local spelling and any explicit rejection when combining dictionaries.
    private static func mergeAliases(into entry: inout LexiconEntry, aliases: [String], history: [String]?,
                                     rejected: [String]?, heard: [String]?) {
        func union(_ local: [String]?, _ incoming: [String]) -> [String]? {
            var seen = Set((local ?? []).map { $0.lowercased() })
            let extra = incoming.filter { !$0.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && seen.insert($0.lowercased()).inserted }
            return extra.isEmpty ? local : (local ?? []) + extra
        }
        let accepted = aliases.filter { a in
            a != entry.term && entry.rejectedAliases?.contains(where: { same(a, $0) }) != true
        }
        entry.aliases = union(entry.aliases, accepted) ?? []
        let rules = (history ?? []).compactMap { h in entry.aliases.first { same($0, h) } }
        entry.historyAliases = union(entry.historyAliases, rules)
        let blocked = (rejected ?? []).filter { r in !(entry.aliases + (entry.heardAs ?? [])).contains { same(r, $0) } }
        entry.rejectedAliases = union(entry.rejectedAliases, blocked)
        let notes = (heard ?? []).filter { h in entry.rejectedAliases?.contains { same(h, $0) } != true }
        entry.heardAs = union(entry.heardAs, notes)
    }

    private static func merging(_ row: ImportPreviewRow, into existing: LexiconEntry) -> LexiconEntry {
        var entry = existing
        mergeAliases(into: &entry, aliases: row.aliases, history: row.historyAliases,
                     rejected: row.rejectedAliases, heard: row.heardAs)
        return entry
    }

    public func previewImport(_ text: String, defaultCategory: LexiconCategory = .custom,
                              fileExtension: String? = nil) -> ImportPreviewResult {
        var rows: [ImportPreviewRow] = []
        var terms: [String: LexiconEntry] = [:]
        var owners: [String: Set<String>] = [:]
        for e in entries {
            let key = e.term.lowercased()
            terms[key] = e
            for alias in e.aliases { owners[alias.lowercased(), default: []].insert(key) }
        }
        func invalid(_ n: Int, _ raw: String, _ detail: String) -> ImportPreviewRow {
            ImportPreviewRow(lineNumber: n, rawLine: raw, status: .invalid, term: "",
                             category: defaultCategory, detail: detail)
        }
        func append(_ input: ImportPreviewRow) {
            var row = input
            row.term = row.term.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !row.term.isEmpty, row.frequency >= 0, row.frequency <= 1_000_000_000 else {
                rows.append(invalid(row.lineNumber, row.rawLine, uiText("词条为空或词频超出范围")))
                return
            }
            let key = row.term.lowercased()
            var seen = Set<String>()
            row.aliases = row.aliases.map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
                .filter { !$0.isEmpty && $0 != row.term && seen.insert($0.lowercased()).inserted }
            var reasons: [String] = []
            if let other = owners[key]?.first(where: { $0 != key }) {
                reasons.append(uiText("词条已是「\(other)」的别名"))
            }
            for alias in row.aliases {
                let a = alias.lowercased()
                if a != key && terms[a] != nil { reasons.append(uiText("别名「\(alias)」与标准词相同")) }
                if let other = owners[a]?.first(where: { $0 != key }) {
                    reasons.append(uiText("别名「\(alias)」已归属「\(other)」"))
                }
            }
            if !reasons.isEmpty {
                row.status = .conflict
                row.detail = reasons.joined(separator: "；")
            } else if let known = terms[key] {
                let merged = Self.merging(row, into: known)
                let additions = merged.aliases.dropFirst(known.aliases.count)
                row.status = merged == known ? .duplicate : .merge
                row.detail = merged == known ? uiText("词条已存在，无新增别名")
                    : additions.isEmpty ? uiText("合并到已有词条") : uiText("合并别名「\(additions.joined(separator: uiText("、")))」")
            } else {
                row.status = .add
                row.detail = uiText("新增词条（\(row.category.title)）及 \(row.aliases.count) 个别名")
            }
            if row.status != .conflict {
                terms[key] = Self.merging(row, into: terms[key] ?? LexiconEntry(term: row.term))
                for a in seen { owners[a, default: []].insert(key) }
            }
            rows.append(row)
        }
        let content = text.hasPrefix("\u{feff}") ? String(text.dropFirst()) : text
        let head = content.trimmingCharacters(in: .whitespacesAndNewlines)
        let ext = fileExtension?.lowercased()
        if ext == "json" || head.hasPrefix("{") || head.hasPrefix("[") {
            let data = Data(content.utf8)
            let bundle = try? decoder.decode(LexiconExportBundle.self, from: data)
            guard let jsonEntries = bundle?.entries ?? (try? decoder.decode([LexiconEntry].self, from: data)),
                  (bundle?.version ?? 1) == 1 else {
                return ImportPreviewResult(rows: [invalid(1, "JSON", uiText("请使用清语导出的 JSON 词库"))])
            }
            for (i, e) in jsonEntries.enumerated() {
                var row = ImportPreviewRow(lineNumber: i + 1, rawLine: e.term, status: .add,
                                           term: e.term, category: e.category, aliases: e.aliases,
                                           frequency: e.frequency, pinned: e.pinned, note: e.note, detail: "")
                row.enabled = e.enabled
                row.lastUsedAt = e.lastUsedAt
                row.historyAliases = e.historyAliases
                row.rejectedAliases = e.rejectedAliases
                row.heardAs = e.heardAs
                append(row)
            }
            return ImportPreviewResult(rows: rows)
        }
        let csv = ext == "csv" || head.lowercased().hasPrefix("term,") || head.lowercased().hasPrefix("\"term\",")
        for (idx, raw) in content.split(omittingEmptySubsequences: false, whereSeparator: \.isNewline).enumerated() {
            let n = idx + 1
            let line = String(raw)
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            if trimmed.isEmpty || trimmed.hasPrefix("#") { continue }
            var row = ImportPreviewRow(lineNumber: n, rawLine: line, status: .add, term: trimmed,
                                       category: defaultCategory, detail: "")
            if csv || line.contains("\t") {
                guard let fields = csv ? Self.csvColumns(line) : line.components(separatedBy: "\t") else {
                    return ImportPreviewResult(rows: [invalid(n, line, uiText("CSV 引号不配对或含多行字段"))])
                }
                let cols = fields.map { $0.trimmingCharacters(in: .whitespaces) }
                if cols.first?.lowercased() == "term", cols.dropFirst().first?.lowercased() == "category" { continue }
                guard cols.count <= 6 else { rows.append(invalid(n, line, uiText("列数超过 6"))); continue }
                row.term = cols[0]
                if cols.count > 1, !cols[1].isEmpty {
                    guard let category = LexiconCategory(rawValue: cols[1]) else {
                        rows.append(invalid(n, line, uiText("分类无法识别"))); continue
                    }
                    row.category = category
                }
                if cols.count > 2 { row.aliases = cols[2].components(separatedBy: CharacterSet(charactersIn: ",，")) }
                if cols.count > 3 && !cols[3].isEmpty { row.frequency = Int(cols[3]) ?? -1 }
                if cols.count > 4 {
                    let flag = cols[4].lowercased()
                    guard ["", "1", "0", "true", "false"].contains(flag) else {
                        rows.append(invalid(n, line, uiText("置顶值无效"))); continue
                    }
                    row.pinned = ["1", "true"].contains(flag)
                }
                if cols.count > 5 { row.note = cols[5] }
            } else if trimmed.contains("->") {
                let parts = trimmed.components(separatedBy: "->").map { $0.trimmingCharacters(in: .whitespaces) }
                guard parts.count == 2 && !parts[0].isEmpty && !parts[1].isEmpty else {
                    rows.append(invalid(n, line, uiText("请使用「误识别 -> 标准词」格式"))); continue
                }
                row.term = parts[1]
                row.aliases = [parts[0]]
            }
            append(row)
        }
        return ImportPreviewResult(rows: rows)
    }

    @discardableResult
    public func applyImportPreview(
        _ preview: ImportPreviewResult,
        skipConflicts: Bool = true,
        mergeExisting: Bool = true
    ) -> (added: Int, merged: Int, skipped: Int) {
        var next = entries
        var index: [String: Int] = [:]
        var owners: [String: Set<String>] = [:]
        for (i, e) in entries.enumerated() {
            let key = e.term.lowercased()
            index[key] = i
            for alias in e.aliases { owners[alias.lowercased(), default: []].insert(key) }
        }
        var added = 0, merged = 0
        for row in preview.rows {
            guard row.status != .invalid, row.status != .duplicate,
                  !skipConflicts || row.status != .conflict else { continue }
            let key = row.term.lowercased()
            // Recheck the live dictionary and all accepted rows, even for a stale preview.
            if skipConflicts && (owners[key]?.contains(where: { $0 != key }) == true ||
                row.aliases.contains(where: { alias in
                    let a = alias.lowercased()
                    return (a != key && index[a] != nil) || owners[a]?.contains(where: { $0 != key }) == true
                })) { continue }
            if let i = index[key] {
                guard mergeExisting else { continue }
                let combined = Self.merging(row, into: next[i])
                guard combined != next[i] else { continue }
                next[i] = combined
                merged += 1
            } else {
                index[key] = next.count
                let entry = LexiconEntry(term: row.term, category: row.category, frequency: row.frequency,
                                         lastUsedAt: row.lastUsedAt, pinned: row.pinned, enabled: row.enabled, note: row.note)
                next.append(Self.merging(row, into: entry))
                added += 1
            }
            for alias in row.aliases { owners[alias.lowercased(), default: []].insert(key) }
        }
        if added + merged > 0 {
            guard writeJSON(next, to: entriesURL) else { return (0, 0, preview.rows.count) }
            entries = next
        }
        return (added, merged, preview.rows.count - added - merged)
    }

    /// Keep the destination's identity, spelling and settings when combining two words.
    public static func mergingEntry(_ source: LexiconEntry, into destination: LexiconEntry) -> LexiconEntry {
        var dest = destination
        mergeAliases(into: &dest, aliases: source.aliases, history: source.historyAliases,
                     rejected: source.rejectedAliases, heard: source.heardAs)
        dest.pinned = dest.pinned || source.pinned
        dest.frequency = max(dest.frequency, source.frequency)
        dest.lastUsedAt = [dest.lastUsedAt, source.lastUsedAt].compactMap { $0 }.max()
        if !source.note.isEmpty, dest.note != source.note {
            dest.note += (dest.note.isEmpty ? "" : "\n") + source.note
        }
        return dest
    }

    public func upsertEntry(_ entry: LexiconEntry) {
        var normalized = LexiconEntry(
            id: entry.id,
            term: entry.term,
            category: entry.category,
            aliases: entry.aliases,
            frequency: entry.frequency,
            lastUsedAt: entry.lastUsedAt,
            pinned: entry.pinned,
            enabled: entry.enabled,
            note: entry.note
        )
        guard !normalized.term.isEmpty else { return }

        if let idx = entries.firstIndex(where: { $0.id == normalized.id }) {
            if let target = entries.firstIndex(where: { $0.id != normalized.id && Self.same($0.term, normalized.term) }) {
                normalized.historyAliases = entries[idx].historyAliases
                normalized.rejectedAliases = entries[idx].rejectedAliases
                normalized.heardAs = entries[idx].heardAs
                entries[target] = Self.mergingEntry(normalized, into: entries[target])
                entries.remove(at: idx)
                saveEntries()
                return
            }
            if normalized.term == entries[idx].term {
                normalized.historyAliases = entries[idx].historyAliases?.filter(normalized.aliases.contains)
                normalized.rejectedAliases = entries[idx].rejectedAliases?.filter { !normalized.aliases.contains($0) }
                normalized.heardAs = entries[idx].heardAs
            }
            entries[idx] = normalized
        } else if let idx = entries.firstIndex(where: { $0.term.caseInsensitiveCompare(normalized.term) == .orderedSame }) {
            var existing = entries[idx]
            existing.category = normalized.category
            existing.aliases = Array(Set(existing.aliases + normalized.aliases)).sorted()
            existing.pinned = existing.pinned || normalized.pinned
            existing.enabled = normalized.enabled
            if !normalized.note.isEmpty { existing.note = normalized.note }
            entries[idx] = existing
        } else {
            entries.insert(normalized, at: 0)
        }
        saveEntries()
    }

    public func deleteEntry(id: UUID) {
        entries.removeAll { $0.id == id }
        saveEntries()
    }

    public func toggleEntryEnabled(id: UUID) {
        guard let idx = entries.firstIndex(where: { $0.id == id }) else { return }
        entries[idx].enabled.toggle()
        saveEntries()
    }

    public func toggleEntryPinned(id: UUID) {
        guard let idx = entries.firstIndex(where: { $0.id == id }) else { return }
        entries[idx].pinned.toggle()
        saveEntries()
    }

    public func learnCorrection(from wrong: String, to right: String, category: LexiconCategory = .custom) {
        let cleanWrong = wrong.trimmingCharacters(in: .whitespacesAndNewlines)
        let cleanRight = right.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !cleanWrong.isEmpty, !cleanRight.isEmpty else { return }
        guard cleanWrong.caseInsensitiveCompare(cleanRight) != .orderedSame else { return }

        if let idx = entries.firstIndex(where: { $0.term.caseInsensitiveCompare(cleanRight) == .orderedSame }) {
            if !entries[idx].aliases.contains(where: { $0.caseInsensitiveCompare(cleanWrong) == .orderedSame }) {
                entries[idx].aliases.append(cleanWrong)
            }
            entries[idx].frequency += 2
            entries[idx].lastUsedAt = Date()
            entries[idx].enabled = true
        } else {
            let entry = LexiconEntry(
                term: cleanRight,
                category: category,
                aliases: [cleanWrong],
                frequency: 3,
                lastUsedAt: Date(),
                note: "由纠错自动学习"
            )
            entries.insert(entry, at: 0)
        }
        saveEntries()
    }

    public func recordUsage(in text: String) {
        let now = Date()
        var changed = false
        let lowered = text.lowercased()
        for idx in entries.indices where entries[idx].enabled {
            let term = entries[idx].term
            guard !term.isEmpty else { continue }
            if PinyinHelper.containsCJK(term) {
                if text.contains(term) {
                    entries[idx].frequency += 1
                    entries[idx].lastUsedAt = now
                    changed = true
                }
            } else if term.count >= 2 && lowered.contains(term.lowercased()) {
                entries[idx].frequency += 1
                entries[idx].lastUsedAt = now
                changed = true
            }
        }
        if changed { saveEntries() }
    }

    public func upsertAssociation(_ rule: AssociationRule) {
        guard !rule.trigger.isEmpty, !rule.suggestion.isEmpty else { return }
        if let idx = associations.firstIndex(where: { $0.id == rule.id }) {
            associations[idx] = rule
        } else if let idx = associations.firstIndex(where: {
            $0.trigger == rule.trigger && $0.suggestion == rule.suggestion
        }) {
            associations[idx].weight = max(associations[idx].weight, rule.weight)
            associations[idx].enabled = rule.enabled
        } else {
            associations.insert(rule, at: 0)
        }
        saveAssociations()
    }

    public func deleteAssociation(id: UUID) {
        associations.removeAll { $0.id == id }
        saveAssociations()
    }

    public func toggleAssociationEnabled(id: UUID) {
        guard let idx = associations.firstIndex(where: { $0.id == id }) else { return }
        associations[idx].enabled.toggle()
        saveAssociations()
    }

    public func learnAssociation(trigger: String, suggestion: String) {
        let cleanTrigger = trigger.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !cleanTrigger.isEmpty, !suggestion.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return }
        if let idx = associations.firstIndex(where: { $0.trigger == cleanTrigger && $0.suggestion == suggestion }) {
            associations[idx].weight += 3
            associations[idx].enabled = true
        } else {
            let rule = AssociationRule(
                trigger: cleanTrigger,
                suggestion: suggestion,
                category: "输入习惯",
                weight: 12,
                enabled: true,
                source: .history
            )
            associations.insert(rule, at: 0)
        }
        saveAssociations()
    }

    /// Writes a separate revision so a late undo/replace of the original commit cannot erase it.
    public func reviseHistory(id: UUID, text: String, selected: Set<HistoryCorrection>) -> Int? {
        guard let i = history.firstIndex(where: { $0.id == id }),
              !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return nil }
        let original = history[i]
        let pairs = HistoryCorrection.review(original, draft: text, entries: entries, learned: learned).filter(selected.contains)
        let repair = EditLearning.repair(before: history[i].displayText, after: text, raw: history[i].rawText, entries: entries)
        var changed = history
        changed[i].revisedText = text == history[i].finalText ? nil : text
        var next = entries
        guard writeJSON(changed, to: historyURL) else { return nil }
        history = changed
        if let repair, !pairs.isEmpty { return learn([repair]).count }
        var count = 0
        for pair in pairs {
            let added = pair.teach(&next)
            let ids = pair.fragmentIDs(of: original, draft: text, entries: next, learned: learned)
            if !ids.isEmpty { next.removeAll { ids.contains($0.id) } }
            if added || !ids.isEmpty { count += 1 }
        }
        if count > 0 {
            guard writeJSON(next, to: entriesURL) else { return 0 }
            entries = next
        }
        return count
    }

    /// False when the record exists only in memory. `lastPersistenceError` may be about another file.
    @discardableResult
    public func appendHistory(_ record: HistoryRecord) -> Bool {
        history.insert(record, at: 0)
        if history.count > 300 {
            history = Array(history.prefix(300))
        }
        return saveHistory()
    }

    public func updateHistory(id: UUID, finalText: String, selectedStyle: CandidateStyle) {
        guard let idx = history.firstIndex(where: { $0.id == id }) else { return }
        history[idx].finalText = finalText
        history[idx].selectedStyle = selectedStyle
        saveHistory()
    }

    public func clearHistory() {
        history.removeAll()
        saveHistory()
        // Words still waiting for a second correction are leftovers of the same texts.
        if learned.contains(where: { $0.state == .waiting }) {
            learned.removeAll { $0.state == .waiting }
            writeJSON(learned, to: learnedURL)
        }
    }

    // MARK: - Automatic learning

    private static func same(_ a: String, _ b: String) -> Bool { a.caseInsensitiveCompare(b) == .orderedSame }

    /// Applies what the owner just corrected. Returns only what changed the lexicon.
    /// A word that is ordinary, or was cut off by sending, needs the same correction twice.
    /// `withModel`: ordinary words are left to the polish model instead of being replaced everywhere.
    @discardableResult
    public func learn(_ pairs: [EditPair], hasty: Bool = false, withModel: Bool = false, now: Date = Date()) -> [LearnedCorrection] {
        var next = entries
        var log = learned
        var news: [LearnedCorrection] = []
        for pair in pairs {
            if let wrong = pair.replacing {
                // Stage both changes. Never drop the old alias if the new target conflicts.
                var revised = next, revisedLog = log
                guard Self.retire(pair.from, from: wrong, entries: &revised, log: &revisedLog),
                      !revisedLog.contains(where: { $0.state == .undone && Self.same($0.from, pair.from) && Self.same($0.to, pair.to) }),
                      !revised.contains(where: { Self.same($0.term, pair.to) && $0.rejectedAliases?.contains(where: { Self.same($0, pair.from) }) == true })
                else { continue }
                var item = LearnedCorrection(from: pair.from, to: pair.to, state: .waiting, now: now)
                guard Self.teach(&item, in: &revised, contextual: false) else { continue }
                revisedLog.removeAll { Self.same($0.from, pair.from) && Self.same($0.to, pair.to) }
                revisedLog.insert(item, at: 0)
                (next, log) = (revised, revisedLog)
                news.append(item)
                continue
            }
            if pair.reverts {
                guard let i = next.firstIndex(where: { Self.same($0.term, pair.from) }),
                      next[i].rejectedAliases?.contains(where: { Self.same($0, pair.to) }) != true else { continue }
                let term = next[i].term
                if !Self.retire(pair.to, from: term, entries: &next, log: &log) {
                    Self.reject(pair.to, for: &next[i])
                    for j in log.indices where Self.same(log[j].from, pair.to) && Self.same(log[j].to, term) { log[j].state = .undone }
                }
                news.append(LearnedCorrection(from: pair.to, to: term, state: .undone, now: now))
                continue
            }
            let target = next.first { Self.same($0.term, pair.to) }
            guard target?.rejectedAliases?.contains(where: { Self.same($0, pair.from) }) != true,
                  !log.contains(where: { $0.state == .undone && Self.same($0.from, pair.from) && Self.same($0.to, pair.to) })
            else { continue }
            let i = log.firstIndex { Self.same($0.from, pair.from) && $0.to == pair.to }
            var item = i.map { log[$0] } ?? LearnedCorrection(from: pair.from, to: pair.to, state: .waiting, now: now)
            // The rule was deleted from the lexicon since. A new correction counts from the start.
            if item.state == .learned, !next.contains(where: { entry in
                Self.same(entry.term, pair.to) && (entry.aliases + (entry.heardAs ?? [])).contains { Self.same($0, pair.from) }
            }) { (item.state, item.count) = (.waiting, 0) }
            // Undone once means never again. The owner can still add it by hand.
            guard item.state == .waiting else { continue }
            if i != nil { item.count += 1 }
            item.lastSeen = now
            item.declined = pair.declined ? true : nil
            if item.count > 1 || (pair.certain && (!hasty || target?.term == pair.to || EditLearning.completeNameChange(pair))) {
                if Self.teach(&item, in: &next, contextual: pair.ordinary && withModel) { news.append(item) }
            }
            if let i { log.remove(at: i) }
            log.insert(item, at: 0)
        }
        return saveLearning(next, log) ? news : []
    }

    /// Retire only the learned alias involved in this edit. An empty auto-created
    /// typo must not survive as a recognition hint or a near-match candidate.
    private static func retire(_ alias: String, from term: String, entries: inout [LexiconEntry],
                               log: inout [LearnedCorrection]) -> Bool {
        guard let i = entries.firstIndex(where: { $0.enabled && $0.term == term }),
              entries[i].historyAliases?.contains(alias) == true else { return false }
        let entry = entries[i]
        let owned = log.contains { $0.addedEntry && $0.entryID == entry.id && Self.same($0.to, term) }
        for j in log.indices where same(log[j].from, alias) && same(log[j].to, term) { log[j].state = .undone }
        reject(alias, for: &entries[i])
        if owned && entry.category == .custom && !entry.pinned && entry.note.isEmpty
            && entries[i].aliases.isEmpty && entry.heardAs?.isEmpty != false { entries.remove(at: i) }
        return true
    }

    private static func teach(_ item: inout LearnedCorrection, in next: inout [LexiconEntry], contextual: Bool) -> Bool {
        let target = next.first { same($0.term, item.to) }
        let old = target?.term
        var spelling = item.to
        if let target, old != spelling, contextual || !HistoryCorrection.canRefine(target) {
            // An alias can still be taught to a curated name without changing that name.
            spelling = target.term
        }
        let from = item.from
        let taught = contextual
            ? note(EditPair(from: from, to: spelling, certain: true), in: &next)
            : HistoryCorrection(from: from, to: spelling).teach(&next)
        guard taught else {
            // Already covered by a previous history correction. Don't ask about it on every launch.
            if let target, target.enabled, target.term == item.to,
               ((target.historyAliases ?? []) + (target.heardAs ?? [])).contains(where: { same($0, from) }) {
                item.state = .confirmed
            }
            return false
        }
        item.to = spelling
        item.previousTerm = old == spelling ? nil : old
        item.addedEntry = target == nil
        item.state = .learned
        item.entryID = next.first { same($0.term, spelling) }?.id
        return true
    }

    /// Retry repeated edits stranded by the old case-sensitive teach path. Use the saved
    /// evidence as-is, never increment counts, mine dictation history or call the model.
    public func recoverRepeatedSpellings(words: CommonWords) {
        guard settings.learnFromEdits else { return }
        var next = entries, log = learned
        let candidates = learned.indices.filter { i in
            let item = learned[i]
            guard item.state == .waiting, item.count >= 2, item.declined != true,
                  item.to.allSatisfy({ $0.isASCII && $0.isLetter }),
                  item.from.allSatisfy({ $0.isASCII && ($0.isLetter || $0 == " ") }),
                  !EditLearning.ordinary(item.from, words),
                  let target = entries.first(where: { Self.same($0.term, item.to) }),
                  target.enabled, target.term != item.to,
                  target.rejectedAliases?.contains(where: { Self.same($0, item.from) }) != true else { return false }
            return !learned.contains { other in
                Self.same(other.to, item.to) && ((other.state == .undone && Self.same(other.from, item.from))
                    || (other.state == .waiting && other.count >= 2 && other.to != item.to))
            }
        }
        guard !candidates.isEmpty else { return }
        for i in candidates { _ = Self.teach(&log[i], in: &next, contextual: false) }
        saveLearning(next, log)
    }

    /// Remembers the name and what it was heard as, without a rule that would replace the ordinary word.
    private static func note(_ pair: EditPair, in entries: inout [LexiconEntry]) -> Bool {
        if let i = entries.firstIndex(where: { same($0.term, pair.to) }) {
            guard entries[i].enabled, entries[i].heardAs?.contains(where: { same($0, pair.from) }) != true else { return false }
            entries[i].heardAs = (entries[i].heardAs ?? []) + [pair.from]
        } else {
            guard !entries.contains(where: { $0.aliases.contains { same($0, pair.to) } }) else { return false }
            var entry = LexiconEntry(term: pair.to, category: .custom)
            entry.heardAs = [pair.from]
            entries.insert(entry, at: 0)
        }
        return true
    }

    private static func reject(_ alias: String, for entry: inout LexiconEntry) {
        entry.aliases.removeAll { same($0, alias) }
        entry.heardAs?.removeAll { same($0, alias) }
        entry.historyAliases?.removeAll { same($0, alias) }
        entry.rejectedAliases = (entry.rejectedAliases ?? []) + [alias]
    }

    @discardableResult
    private func saveLearning(_ next: [LexiconEntry], _ log: [LearnedCorrection]) -> Bool {
        let changed = next != entries
        if changed, !writeJSON(next, to: entriesURL) { return false }
        let kept = Array(log.prefix(200))
        if kept != learned, !writeJSON(kept, to: learnedURL) {
            let error = lastPersistenceError
            if changed, writeJSON(entries, to: entriesURL) { lastPersistenceError = error }
            return false
        }
        entries = next
        learned = kept
        return true
    }

    /// Undo uses the same paired write as learning. Do not pop its record on failure.
    @discardableResult
    public func restoreLexicon(entries next: [LexiconEntry], learned log: [LearnedCorrection],
                               associations rules: [AssociationRule]?) -> Bool {
        guard saveLearning(next, log) else { return false }
        if let rules, rules != associations {
            guard writeJSON(rules, to: associationsURL) else { return false }
            associations = rules
        }
        return true
    }

    /// Takes a learned word back, and remembers not to learn it again.
    public func undoLearned(_ id: UUID) {
        guard let i = learned.firstIndex(where: { $0.id == id }) else { return }
        var log = learned, next = entries
        let item = log[i]
        if item.state == .learned, let j = next.firstIndex(where: { entry in
            (item.entryID == nil || item.entryID == entry.id) && Self.same(entry.term, item.to)
                && ((entry.historyAliases ?? []) + (entry.heardAs ?? [])).contains { Self.same($0, item.from) }
        }) {
            Self.reject(log[i].from, for: &next[j])
            if let old = item.previousTerm, next[j].term == item.to, Self.same(old, item.to) {
                next[j].term = old
            }
            if item.addedEntry && item.entryID != nil && next[j].aliases.isEmpty && next[j].heardAs?.isEmpty != false { next.remove(at: j) }
        }
        log[i].state = .undone
        saveLearning(next, log)
    }

    /// The owner says a doubtful pair is right.
    @discardableResult
    public func acceptDoubt(_ doubt: LexiconDoubt, now: Date = Date()) -> Bool {
        var next = entries, log = learned
        guard case .misheard(let from, let to) = doubt.kind else {
            if case .oddRule(let from, let to) = doubt.kind, let j = next.firstIndex(where: { Self.same($0.term, to) }) {
                Self.reject(from, for: &next[j])
                // 大球不错 was no word to begin with. A name like TaroBird stays without the bad rule.
                if next[j].category == .custom, next[j].aliases.isEmpty, next[j].heardAs?.isEmpty != false,
                   PinyinHelper.isPureCJK(to) { next.remove(at: j) }
                return saveLearning(next, log)
            }
            return false
        }
        var item = LearnedCorrection(from: from, to: to, state: .waiting, now: now)
        guard Self.teach(&item, in: &next, contextual: false) || item.state == .confirmed else { return false }
        log.removeAll { Self.same($0.from, from) && Self.same($0.to, to) }
        log.insert(item, at: 0)
        return saveLearning(next, log)
    }

    /// The owner says there is nothing wrong. Never ask about this pair again.
    public func dismissDoubt(_ doubt: LexiconDoubt, now: Date = Date()) {
        var log = learned
        let (from, to, state): (String, String, LearnedCorrection.State) = switch doubt.kind {
        case .misheard(let from, let to): (from, to, .undone)
        case .oddRule(let from, let to): (from, to, .confirmed)
        }
        log.removeAll { Self.same($0.from, from) && Self.same($0.to, to) }
        log.insert(LearnedCorrection(from: from, to: to, state: state, now: now), at: 0)
        saveLearning(entries, log)
    }

    public func searchEntries(query: String, category: LexiconCategory? = nil) -> [LexiconEntry] {
        let q = query.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        let qCompact = q.replacingOccurrences(of: " ", with: "")
        return entries.filter { entry in
            if let category, entry.category != category { return false }
            guard !q.isEmpty else { return true }
            if entry.term.lowercased().contains(q) { return true }
            if entry.pinyin.lowercased().contains(q) { return true }
            if entry.pinyin.replacingOccurrences(of: " ", with: "").contains(qCompact) { return true }
            if entry.initials.lowercased().contains(qCompact) { return true }
            if entry.note.lowercased().contains(q) { return true }
            if entry.aliases.contains(where: { $0.lowercased().contains(q) }) { return true }
            return false
        }.sorted { lhs, rhs in
            if lhs.pinned != rhs.pinned { return lhs.pinned }
            if lhs.frequency != rhs.frequency { return lhs.frequency > rhs.frequency }
            return lhs.term < rhs.term
        }
    }

    /// Names for a recogniser on this computer that takes a word list. Only what the owner added or taught:
    /// every extra word also pulls ordinary speech towards it a little.
    public func recognitionWords(limit: Int = 24) -> [String] {
        Array(entries.filter { entry in
            entry.enabled && SoundAlike.owned(entry) && entry.category != .phrase
                && (2...(PinyinHelper.containsCJK(entry.term) ? 8 : 24)).contains(entry.term.count)
                && entry.term.allSatisfy { $0.isLetter || $0.isNumber || " -.+".contains($0) }
        }
        .sorted { a, b in
            func rank(_ e: LexiconEntry) -> (Int, Int, Date) { (e.pinned ? 1 : 0, e.frequency, e.lastUsedAt ?? .distantPast) }
            return rank(a) > rank(b)
        }
        .prefix(limit).map(\.term))
    }

    public func exportJSONData() throws -> Data {
        let bundle = LexiconExportBundle(entries: entries, associations: associations)
        return try encoder.encode(bundle)
    }

    public func exportTSV() -> String {
        var lines = ["term\tcategory\taliases\tfrequency\tpinned\tnote"]
        for e in entries {
            let aliasStr = e.aliases.joined(separator: ",")
            let cleanNote = e.note.replacingOccurrences(of: "[\\t\\r\\n]+", with: " ", options: .regularExpression)
            lines.append("\(e.term)\t\(e.category.rawValue)\t\(aliasStr)\t\(e.frequency)\t\(e.pinned ? "1" : "0")\t\(cleanNote)")
        }
        return lines.joined(separator: "\n")
    }

    @discardableResult
    public func importJSONData(_ data: Data) throws -> (entriesAdded: Int, associationsAdded: Int) {
        let bundle = try decoder.decode(LexiconExportBundle.self, from: data)
        guard bundle.version == 1, let content = String(data: data, encoding: .utf8) else {
            throw CocoaError(.fileReadCorruptFile)
        }
        let preview = previewImport(content, fileExtension: "json")
        guard preview.invalidCount == 0 else { throw CocoaError(.fileReadCorruptFile) }
        let result = applyImportPreview(preview)
        if result.added + result.merged == 0 && preview.addCount + preview.mergeCount > 0 {
            throw CocoaError(.fileWriteUnknown)
        }
        // Imported IDs belong to another store. Identity is the term or the trigger/suggestion pair.
        var next = associations
        for rule in bundle.associations {
            guard !rule.trigger.isEmpty, !rule.suggestion.isEmpty,
                  !next.contains(where: { $0.trigger == rule.trigger && $0.suggestion == rule.suggestion })
            else { continue }
            var imported = rule
            imported.id = UUID()
            next.append(imported)
        }
        let added = next.count - associations.count
        if added > 0 {
            guard writeJSON(next, to: associationsURL) else { throw CocoaError(.fileWriteUnknown) }
            associations = next
        }
        return (result.added, added)
    }

    /// Imports using the same validation, conflict checks and column order as previewImport.
    @discardableResult
    public func importPlainText(_ text: String, defaultCategory: LexiconCategory = .custom) -> Int {
        let result = applyImportPreview(previewImport(text, defaultCategory: defaultCategory))
        return result.added + result.merged
    }

    private struct Row<T: Decodable>: Decodable {
        let value: T?
        init(from decoder: Decoder) throws { value = try? T(from: decoder) }
    }

    /// One bad row must not hide all the others and block every later save.
    /// The untouched original is set aside before the readable rows replace it.
    private func readRows<T: Decodable>(_ url: URL) -> [T]? {
        if let all: [T] = readJSON(url) { return all }
        guard unreadable.contains(url), let data = try? Data(contentsOf: url),
              let rows = try? decoder.decode([Row<T>].self, from: data) else { return nil }
        let good = rows.compactMap(\.value)
        guard !good.isEmpty else { return nil }
        let name = url.deletingPathExtension().lastPathComponent
        var backup = url, n = 0
        repeat {
            n += 1
            backup = url.deletingLastPathComponent().appendingPathComponent("\(name).backup-\(n).json")
        } while FileManager.default.fileExists(atPath: backup.path) && (try? Data(contentsOf: backup)) != data
        guard (try? data.write(to: backup, options: .atomic)) != nil else { return nil }
        unreadable.remove(url)
        lastPersistenceError = uiText("\(url.lastPathComponent) 有 \(rows.count - good.count) 条无法读取，已跳过。原文件备份为 \(backup.lastPathComponent)")
        return good
    }

    private func readJSON<T: Decodable>(_ url: URL) -> T? {
        do {
            let decoded = try decoder.decode(T.self, from: Data(contentsOf: url))
            unreadable.remove(url)
            return decoded
        } catch let error as CocoaError where error.code == .fileReadNoSuchFile {
            unreadable.remove(url)
            return nil
        } catch {
            unreadable.insert(url)
            lastPersistenceError = uiText("无法读取 \(url.lastPathComponent)，已保留原文件")
            return nil
        }
    }

    @discardableResult
    private func writeJSON<T: Encodable>(_ value: T, to url: URL) -> Bool {
        guard !unreadable.contains(url) else {
            persistenceFailures += 1
            lastPersistenceError = uiText("\(url.lastPathComponent) 未能读取，已停止覆盖")
            return false
        }
        do {
            try encoder.encode(value).write(to: url, options: .atomic)
            if unreadable.isEmpty { lastPersistenceError = nil }
            return true
        } catch {
            persistenceFailures += 1
            lastPersistenceError = uiText("保存 \(url.lastPathComponent) 失败，\(error.localizedDescription)")
            return false
        }
    }

    // MARK: - Rich Chinese Seed Lexicon

    public static func defaultEntries() -> [LexiconEntry] {
        [
            // 技术开发
            LexiconEntry(term: "Qwen3-ASR", category: .tech, aliases: ["Quin三 A S R", "Quin三 ASR", "Qwen 3 ASR", "千问三ASR", "qwen3 asr", "千问 3 ASR"], frequency: 18, pinned: true, note: "通义千问语音识别模型"),
            LexiconEntry(term: "GitHub", category: .tech, aliases: ["Git Hub", "git hub", "github"], frequency: 24, pinned: true),
            LexiconEntry(term: "API", category: .tech, aliases: ["A T I", "A P I", "api"], frequency: 30, pinned: true),
            LexiconEntry(term: "SwiftUI", category: .tech, aliases: ["Swift UI", "swift ui", "swiftui"], frequency: 20, pinned: true),
            LexiconEntry(term: "AppKit", category: .tech, aliases: ["App Kit", "app kit"], frequency: 12),
            LexiconEntry(term: "macOS", category: .tech, aliases: ["Mac OS", "MacOS", "macos"], frequency: 26),
            LexiconEntry(term: "Apple Silicon", category: .tech, aliases: ["苹果硅", "apple silicon"], frequency: 10),
            LexiconEntry(term: "MLX", category: .tech, aliases: ["M L X", "mlx"], frequency: 15),
            LexiconEntry(term: "Xcode", category: .tech, aliases: ["X code", "xcode"], frequency: 18),
            LexiconEntry(term: "Cursor", category: .tech, aliases: ["cursor"], frequency: 16),
            LexiconEntry(term: "TypeScript", category: .tech, aliases: ["Type Script", "typescript"], frequency: 16),
            LexiconEntry(term: "Python", category: .tech, aliases: ["python", "派森"], frequency: 18),
            LexiconEntry(term: "JSON", category: .tech, aliases: ["json", "J S O N"], frequency: 14),
            LexiconEntry(term: "Webhook", category: .tech, aliases: ["Web hook", "webhook"], frequency: 9),
            LexiconEntry(term: "WebSocket", category: .tech, aliases: ["Web Socket", "websocket"], frequency: 10),
            LexiconEntry(term: "LLM", category: .tech, aliases: ["L L M", "llm"], frequency: 15),
            LexiconEntry(term: "InputMethodKit", category: .tech, aliases: ["Input Method Kit", "IMKit"], frequency: 8, note: "macOS 系统输入法框架"),
            LexiconEntry(term: "BYOK", category: .tech, aliases: ["B Y O K"], frequency: 8, note: "Bring Your Own Key"),

            // 产品协作与高频易混中文词（同时参与同音纠错）
            LexiconEntry(term: "轻量", category: .general, frequency: 16, pinned: true, note: "常与「清亮」混淆"),
            LexiconEntry(term: "原型", category: .product, frequency: 20, pinned: true, note: "常与「圆形」「原形」混淆"),
            LexiconEntry(term: "评审", category: .product, frequency: 18, note: "常与「平审」混淆"),
            LexiconEntry(term: "上下文", category: .tech, frequency: 19),
            LexiconEntry(term: "词库", category: .general, frequency: 22, pinned: true),
            LexiconEntry(term: "联想", category: .general, frequency: 20),
            LexiconEntry(term: "上屏", category: .general, frequency: 18, note: "输入法候选提交到光标"),
            LexiconEntry(term: "剪贴板", category: .general, frequency: 15),
            LexiconEntry(term: "快捷键", category: .general, frequency: 17),
            LexiconEntry(term: "延迟", category: .tech, frequency: 16, note: "常与「延长」区分"),
            LexiconEntry(term: "流式", category: .tech, frequency: 14),
            LexiconEntry(term: "部署", category: .tech, frequency: 15, note: "常与「部属」混淆"),
            LexiconEntry(term: "排查", category: .tech, frequency: 14),
            LexiconEntry(term: "兼容", category: .tech, frequency: 14),
            LexiconEntry(term: "需求文档", category: .product, frequency: 15),
            LexiconEntry(term: "产品评审会", category: .product, frequency: 16),
            LexiconEntry(term: "上线排期", category: .product, frequency: 14),
            LexiconEntry(term: "交互细节", category: .product, frequency: 13),
            LexiconEntry(term: "优先级", category: .product, frequency: 14),
            LexiconEntry(term: "复用", category: .tech, frequency: 13, note: "常与「附用」混淆"),
            LexiconEntry(term: "常驻", category: .tech, frequency: 11, note: "常与「长住」混淆"),
            LexiconEntry(term: "凭据", category: .tech, frequency: 11),
            LexiconEntry(term: "权限", category: .tech, frequency: 14),

            // 品牌与人名
            LexiconEntry(term: "Antigravity", category: .peopleBrand, aliases: ["anti gravity", "Anti Gravity", "antigravity"], frequency: 18, pinned: true),
            LexiconEntry(term: "DeepSeek", category: .peopleBrand, aliases: ["deep seek", "Deep Seek", "deepseek"], frequency: 18, pinned: true),
            LexiconEntry(term: "ChatGPT", category: .peopleBrand, aliases: ["chat gpt", "Chat GPT", "chatgpt", "Chat G P T"], frequency: 18, pinned: true),
            LexiconEntry(term: "OpenAI", category: .peopleBrand, aliases: ["open ai", "Open AI", "openai"], frequency: 16),
            LexiconEntry(term: "VS Code", category: .tech, aliases: ["V S Code", "vscode"], frequency: 14),
            LexiconEntry(term: "GitLab", category: .tech, aliases: ["git lab", "Git Lab", "gitlab"], frequency: 12),
            LexiconEntry(term: "TaroBird", category: .peopleBrand, aliases: ["taro bird", "Taro Bird", "tarobird"], frequency: 14),
            LexiconEntry(term: "Typeless", category: .peopleBrand, aliases: ["type less", "Type Less", "typeless"], frequency: 18, pinned: true),
            LexiconEntry(term: "清语", category: .peopleBrand, frequency: 14, note: "本项目名称"),
            LexiconEntry(term: "阿里云百炼", category: .peopleBrand, aliases: ["阿里百炼"], frequency: 12),
            LexiconEntry(term: "飞书", category: .peopleBrand, aliases: ["非书"], frequency: 16),
            LexiconEntry(term: "微信", category: .peopleBrand, frequency: 20),
            LexiconEntry(term: "Claude", category: .peopleBrand, aliases: ["claude"], frequency: 14),
            LexiconEntry(term: "Gemini", category: .peopleBrand, aliases: ["gemini"], frequency: 14),

            // 常用短语
            LexiconEntry(term: "辛苦帮忙看一下，谢谢", category: .phrase, frequency: 12),
            LexiconEntry(term: "我稍后同步最新进展", category: .phrase, frequency: 11),
            LexiconEntry(term: "已收到，我马上处理", category: .phrase, frequency: 12),
            LexiconEntry(term: "随时保持沟通", category: .phrase, frequency: 9)
        ]
    }

    public static func defaultAssociations() -> [AssociationRule] {
        [
            // 会议与评审
            AssociationRule(trigger: "产品评审会", suggestion: "请大家提前看下文档。", category: "会议协作", weight: 20),
            AssociationRule(trigger: "产品评审会", suggestion: "会议链接我稍后发群里。", category: "会议协作", weight: 18),
            AssociationRule(trigger: "产品评审会", suggestion: "需要额外拉谁一起吗？", category: "会议协作", weight: 15),
            AssociationRule(trigger: "评审", suggestion: "麻烦提前把问题列在文档里。", category: "会议协作", weight: 14),
            AssociationRule(trigger: "开会", suggestion: "我提前五分钟进会议室。", category: "会议协作", weight: 14),
            AssociationRule(trigger: "三点半", suggestion: "大概一个小时。", category: "会议协作", weight: 12),
            AssociationRule(trigger: "明天", suggestion: "上午方便同步一下吗？", category: "日程安排", weight: 13),
            AssociationRule(trigger: "明天", suggestion: "下午我把更新版发给你。", category: "日程安排", weight: 12),

            // 日常沟通
            AssociationRule(trigger: "收到", suggestion: "我马上看一下。", category: "日常回复", weight: 20),
            AssociationRule(trigger: "收到", suggestion: "感谢同步！", category: "日常回复", weight: 17),
            AssociationRule(trigger: "好的", suggestion: "没问题，我来跟进。", category: "日常回复", weight: 16),
            AssociationRule(trigger: "好的", suggestion: "稍后有结果告诉你。", category: "日常回复", weight: 14),
            AssociationRule(trigger: "麻烦", suggestion: "帮忙确认一下，谢谢。", category: "礼貌结尾", weight: 18),
            AssociationRule(trigger: "辛苦", suggestion: "帮忙看一下，有问题随时叫我。", category: "礼貌结尾", weight: 17),
            AssociationRule(trigger: "不好意思", suggestion: "让你久等了。", category: "日常回复", weight: 18),
            AssociationRule(trigger: "晚点", suggestion: "我整理好发你。", category: "日常回复", weight: 15),
            AssociationRule(trigger: "谢谢", suggestion: "有需要随时沟通。", category: "礼貌结尾", weight: 12),

            // 开发与项目
            AssociationRule(trigger: "原型", suggestion: "你先体验下交互细节，看看哪里要调。", category: "产品开发", weight: 16),
            AssociationRule(trigger: "跑通", suggestion: "接下来我把边界情况再补一轮测试。", category: "产品开发", weight: 16),
            AssociationRule(trigger: "延迟", suggestion: "短句基本在半秒左右。", category: "产品开发", weight: 13),
            AssociationRule(trigger: "词库", suggestion: "支持自定义热词和同音纠错。", category: "产品开发", weight: 14),
            AssociationRule(trigger: "问题", suggestion: "我先本地复现一下原因。", category: "产品开发", weight: 15),
            AssociationRule(trigger: "已更新", suggestion: "麻烦拉最新代码再试一下。", category: "产品开发", weight: 16),
            AssociationRule(trigger: "隐私", suggestion: "默认全部在本地处理。", category: "产品开发", weight: 14),
            AssociationRule(trigger: "方案", suggestion: "你看下这个方向是否合适？", category: "产品开发", weight: 15),
            AssociationRule(trigger: "专业名词", suggestion: "后续也可以随时加入个人词库。", category: "产品开发", weight: 14),
            AssociationRule(trigger: "润色", suggestion: "需要的话也能一键切回原文。", category: "产品开发", weight: 13),
            AssociationRule(trigger: "测试", suggestion: "全部通过后我发你验收。", category: "产品开发", weight: 14),
            AssociationRule(trigger: "文档", suggestion: "链接贴在下面了。", category: "产品开发", weight: 13)
        ]
    }
}
