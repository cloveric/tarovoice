import SwiftUI
import AppKit
import UniformTypeIdentifiers
import QingYuCore

private extension LexiconEntry {
    /// For “API” the pinyin would only repeat the term.
    var showsPinyin: Bool {
        func letters(_ text: String) -> String { text.lowercased().filter { !$0.isWhitespace } }
        return !pinyin.isEmpty && letters(pinyin) != letters(term)
    }
}

struct LexiconView: View {
    @ObservedObject var viewModel: AppViewModel
    @State private var searchText = ""
    @State private var selectedCategory: LexiconCategory? = nil
    @State private var showConflictsOnly = false
    @State private var hoveredEntryID: UUID? = nil
    @State private var editingEntry: LexiconEntry? = nil
    @State private var isAddingNew = false
    @State private var isImporting = false
    @FocusState private var searchFocused: Bool
    @FocusState private var listFocused: Bool

    private var allConflicts: [LexiconConflict] {
        viewModel.store.allConflicts().filter { $0.severity >= .warning }
    }

    private var conflictIDs: Set<UUID> {
        viewModel.store.conflictEntryIDs()
    }

    private var filteredEntries: [LexiconEntry] {
        let base = viewModel.store.searchEntries(query: searchText, category: selectedCategory)
        if showConflictsOnly {
            let ids = conflictIDs
            return base.filter { ids.contains($0.id) }
        }
        return base
    }

    var body: some View {
        let conflicts = conflictIDs
        VStack(spacing: 0) {
            PageTitleBar(uiText("词库管理")) {
                if let undo = viewModel.latestLexiconUndo {
                    Button {
                        viewModel.undoLexiconAction()
                    } label: {
                        Image(systemName: "arrow.uturn.backward")
                            .font(.qingYu(.action, weight: .medium))
                            .foregroundStyle(QingYuTheme.inkSecondary)
                            .frame(width: 32, height: 32)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .keyboardShortcut(searchFocused ? nil : KeyboardShortcut("z", modifiers: [.command]))
                    .help(uiText("撤销：\(undo.label) (⌘Z)"))
                    .accessibilityLabel(uiText("撤销上一步词库操作：\(undo.label)"))
                }

                Button {
                    isImporting = true
                } label: {
                    Label(uiText("导入词库"), systemImage: "square.and.arrow.down")
                        .font(.qingYu(.action, weight: .medium))
                        .foregroundStyle(QingYuTheme.ink)
                        .padding(.horizontal, 11)
                        .padding(.vertical, 7)
                        .background(RoundedRectangle(cornerRadius: 8, style: .continuous).fill(QingYuTheme.surface))
                        .overlay(RoundedRectangle(cornerRadius: 8, style: .continuous).strokeBorder(QingYuTheme.border, lineWidth: 1))
                }
                .buttonStyle(.plain)
                .help(uiText("支持粘贴或读取 TXT、TSV、CSV 和清语 JSON，导入前先预览新增、合并与冲突"))

                Button {
                    exportJSON()
                } label: {
                    Label(uiText("导出 JSON"), systemImage: "square.and.arrow.up")
                        .font(.qingYu(.action, weight: .medium))
                        .foregroundStyle(QingYuTheme.ink)
                        .padding(.horizontal, 11)
                        .padding(.vertical, 7)
                        .background(RoundedRectangle(cornerRadius: 8, style: .continuous).fill(QingYuTheme.surface))
                        .overlay(RoundedRectangle(cornerRadius: 8, style: .continuous).strokeBorder(QingYuTheme.border, lineWidth: 1))
                }
                .buttonStyle(.plain)

                Button {
                    isAddingNew = true
                } label: {
                    Label(uiText("新建词条"), systemImage: "plus")
                        .font(.qingYu(.action, weight: .semibold))
                        .foregroundStyle(QingYuTheme.accentButtonFg)
                        .padding(.horizontal, 13)
                        .padding(.vertical, 7)
                        .background(RoundedRectangle(cornerRadius: 8, style: .continuous).fill(QingYuTheme.accentButtonBg))
                }
                .buttonStyle(.plain)
                .keyboardShortcut("n", modifiers: [.command])
                .help(uiText("新建词条 (⌘N)"))
            }

            VStack(alignment: .leading, spacing: 14) {
                PageSubtitle(uiText("管理常用词和别名，高风险替换只作建议。"))

                LearningCard(viewModel: viewModel)

                // Global conflict banner (when any duplicate/alias collision exists)
                if !allConflicts.isEmpty {
                    HStack(spacing: 10) {
                        Image(systemName: "exclamationmark.triangle.fill")
                            .foregroundStyle(QingYuTheme.warning)
                        VStack(alignment: .leading, spacing: 2) {
                            Text(uiText("检测到 \(allConflicts.count) 处词条重复或别名冲突"))
                                .font(.qingYu(.action, weight: .semibold))
                                .foregroundStyle(QingYuTheme.ink)
                            Text(allConflicts.prefix(2).map(\.message).joined(separator: uiText("；")))
                                .font(.qingYu(.note))
                                .foregroundStyle(QingYuTheme.inkSecondary)
                                .lineLimit(2)
                        }
                        Spacer()
                        Button(showConflictsOnly ? uiText("显示全部词条") : uiText("仅看冲突词条")) {
                            showConflictsOnly.toggle()
                        }
                        .font(.qingYu(.action, weight: .semibold))
                        .foregroundStyle(QingYuTheme.warning)
                        .padding(.horizontal, 10)
                        .padding(.vertical, 5)
                        .background(Capsule().fill(QingYuTheme.surface))
                        .overlay(Capsule().strokeBorder(QingYuTheme.warningBorder, lineWidth: 1))
                        .buttonStyle(.plain)
                    }
                    .padding(.horizontal, 14)
                    .padding(.vertical, 10)
                    .background(RoundedRectangle(cornerRadius: 10).fill(QingYuTheme.warningSoft))
                    .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(QingYuTheme.warningBorder, lineWidth: 1))
                }

                // Search & category filter strip
                VStack(alignment: .leading, spacing: 10) {
                    HStack(spacing: 8) {
                        Image(systemName: "magnifyingglass")
                            .foregroundStyle(QingYuTheme.inkTertiary)
                        TextField(uiText("搜索词条、拼音、首字母或别名  ⌘F"), text: $searchText)
                            .textFieldStyle(.plain)
                            .font(.qingYu(.body))
                            .focused($searchFocused)
                            .onSubmit {
                                viewModel.selectedLexiconID = filteredEntries.first?.id
                                listFocused = true
                            }
                            .accessibilityLabel(uiText("搜索词库词条"))
                        if !searchText.isEmpty {
                            Button {
                                searchText = ""
                            } label: {
                                Label(uiText("清除"), systemImage: "xmark.circle.fill")
                                    .labelStyle(.iconOnly)
                                    .foregroundStyle(QingYuTheme.inkTertiary)
                            }
                            .buttonStyle(.plain)
                            .accessibilityLabel(uiText("清除搜索词"))
                        }
                    }
                    .padding(.horizontal, 12)
                    .padding(.vertical, 8)
                    .background(RoundedRectangle(cornerRadius: 9, style: .continuous).fill(QingYuTheme.surface))
                    .overlay(RoundedRectangle(cornerRadius: 9, style: .continuous).strokeBorder(searchFocused ? QingYuTheme.accent : QingYuTheme.border, lineWidth: 1))
                    .background {
                        // Hidden shortcut helper for ⌘F
                        Button("") { searchFocused = true }
                            .keyboardShortcut("f", modifiers: [.command])
                            .opacity(0)
                            .accessibilityHidden(true)
                    }

                    FlowLayout(spacing: 4, lineSpacing: 4) {
                        categoryChip(nil, title: uiText("全部"), count: viewModel.entries.count)
                        ForEach(LexiconCategory.allCases) { cat in
                            categoryChip(cat, title: cat.title, count: viewModel.entries.filter { $0.category == cat }.count)
                        }
                    }
                }

                // Entry list
                SectionCard(padding: 0) {
                    VStack(spacing: 0) {
                        HStack(spacing: Column.spacing) {
                            Text(uiText("词条")).frame(width: Column.term, alignment: .leading)
                            Text(uiText("分类")).frame(width: Column.category, alignment: .leading)
                            Text(uiText("别名与备注")).frame(maxWidth: .infinity, alignment: .leading)
                            Text(uiText("词频")).frame(width: Column.frequency, alignment: .trailing)
                            Text(uiText("启用")).frame(width: Column.enabled, alignment: .trailing)
                        }
                        .lineLimit(1)
                        .font(.qingYu(.caption, weight: .medium))
                        .foregroundStyle(QingYuTheme.inkTertiary)
                        .padding(.horizontal, 16)
                        .padding(.vertical, 9)

                        Divider().overlay(QingYuTheme.border)

                        if filteredEntries.isEmpty {
                            VStack(spacing: 8) {
                                Text(showConflictsOnly ? uiText("当前没有冲突词条") : uiText("没有匹配的词条"))
                                    .font(.qingYu(.section, weight: .medium))
                                    .foregroundStyle(QingYuTheme.inkSecondary)
                                Text(uiText("可尝试按拼音首字母搜索，或点击右上角「新建词条」。"))
                                    .font(.qingYu(.action))
                                    .foregroundStyle(QingYuTheme.inkTertiary)
                            }
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                            .padding(40)
                        } else {
                            ScrollViewReader { proxy in
                                ScrollView {
                                    LazyVStack(spacing: 0) {
                                        ForEach(filteredEntries) { entry in
                                            lexiconRow(entry, hasConflict: conflicts.contains(entry.id)).id(entry.id)
                                            Divider().overlay(QingYuTheme.border.opacity(0.5)).padding(.horizontal, 16)
                                        }
                                    }
                                }
                                .focusable()
                                .focused($listFocused)
                                // The selected row shows where the keys go. The system ring would frame the whole list.
                                .focusEffectDisabled()
                                .onChange(of: viewModel.selectedLexiconID) { _, id in
                                    if let id { proxy.scrollTo(id) }
                                }
                                .onKeyPress(.downArrow) {
                                    moveRowSelection(delta: 1)
                                    return .handled
                                }
                                .onKeyPress(.upArrow) {
                                    moveRowSelection(delta: -1)
                                    return .handled
                                }
                                .onKeyPress(.return) {
                                    if listFocused, let id = viewModel.selectedLexiconID, let entry = filteredEntries.first(where: { $0.id == id }) {
                                        editingEntry = entry
                                        return .handled
                                    }
                                    return .ignored
                                }
                            }
                        }

                        // Subtle keyboard accessibility footer
                        Divider().overlay(QingYuTheme.border)
                        HStack(spacing: 12) {
                            Text(uiText("指向或选中一行，可置顶、编辑、删除 · ↑↓ 选择 · 回车编辑 · ⌘N 新建 · ⌘Z 撤销"))
                                .font(.qingYu(.caption))
                                .foregroundStyle(QingYuTheme.inkTertiary)
                                .lineLimit(2)
                                .fixedSize(horizontal: false, vertical: true)
                            Spacer()
                            Text(uiText("共显示 \(filteredEntries.count) 条"))
                                .font(.qingYu(.caption))
                                .monospacedDigit()
                                .foregroundStyle(QingYuTheme.inkTertiary)
                                .fixedSize()
                        }
                        .padding(.horizontal, 16)
                        .padding(.vertical, 8)
                    }
                }
                .frame(maxHeight: .infinity)
            }
            .pageMargins()
        }
        .onAppear {
            listFocused = true
            viewModel.refreshDoubts()
        }
        // The button that turns the filter off goes away with the last conflict.
        .onChange(of: conflicts.isEmpty) { _, none in if none { showConflictsOnly = false } }
        .sheet(isPresented: $isAddingNew) {
            LexiconEditorSheet(entry: nil, store: viewModel.store) { saved in
                viewModel.saveEntry(saved)
            }
        }
        .sheet(item: $editingEntry) { entry in
            LexiconEditorSheet(entry: entry, store: viewModel.store) { saved in
                viewModel.saveEntry(saved)
            }
        }
        .sheet(isPresented: $isImporting) {
            LexiconImportSheet(store: viewModel.store) { preview, skipConflicts, mergeExisting in
                viewModel.applyImportPreview(preview, skipConflicts: skipConflicts, mergeExisting: mergeExisting)
            }
        }
    }

    private func moveRowSelection(delta: Int) {
        guard !filteredEntries.isEmpty else { return }
        if let id = viewModel.selectedLexiconID, let idx = filteredEntries.firstIndex(where: { $0.id == id }) {
            let next = max(0, min(filteredEntries.count - 1, idx + delta))
            viewModel.selectedLexiconID = filteredEntries[next].id
        } else {
            viewModel.selectedLexiconID = filteredEntries.first?.id
        }
    }

    private enum Column {
        static let spacing: CGFloat = 12
        static let term: CGFloat = 220
        static let category: CGFloat = 84
        static let frequency: CGFloat = 44
        static let enabled: CGFloat = 44
    }

    private func categoryChip(_ cat: LexiconCategory?, title: String, count: Int) -> some View {
        let active = selectedCategory == cat && !showConflictsOnly
        return Button {
            showConflictsOnly = false
            selectedCategory = cat
        } label: {
            HStack(spacing: 5) {
                Text(title)
                    .font(.qingYu(.action, weight: active ? .semibold : .regular))
                    .foregroundStyle(active ? QingYuTheme.accent : QingYuTheme.inkSecondary)
                Text("\(count)")
                    .font(.qingYu(.caption))
                    .monospacedDigit()
                    .foregroundStyle(active ? QingYuTheme.accent : QingYuTheme.inkTertiary)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 5)
            .background(Capsule().fill(active ? QingYuTheme.accentSoft : .clear))
            .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(uiText("筛选分类：\(title)"))
        .accessibilityAddTraits(active ? .isSelected : [])
    }

    private func lexiconRow(_ entry: LexiconEntry, hasConflict: Bool) -> some View {
        let isSelected = viewModel.selectedLexiconID == entry.id
        let showsActions = isSelected || hoveredEntryID == entry.id

        return HStack(spacing: Column.spacing) {
            HStack(spacing: Column.spacing) {
                Group {
                    termCell(entry, hasConflict: hasConflict)
                        .frame(width: Column.term, alignment: .leading)

                    Text(entry.category.title)
                        .font(.qingYu(.note))
                        .foregroundStyle(QingYuTheme.inkTertiary)
                        .lineLimit(1)
                        .frame(width: Column.category, alignment: .leading)

                    aliasCell(entry)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                .opacity(entry.enabled ? 1 : 0.75)

                Text("\(entry.frequency)")
                    .font(.qingYu(.note))
                    .monospacedDigit()
                    .foregroundStyle(QingYuTheme.inkTertiary)
                    .frame(width: Column.frequency, alignment: .trailing)
            }
            .padding(.leading, 16)
            .padding(.vertical, 7)
            .frame(minHeight: 44)
            .contentShape(Rectangle())
            // Not on the whole row: its buttons would wait for a possible second click.
            .onTapGesture(count: 2) { editingEntry = entry }
            .simultaneousGesture(TapGesture().onEnded {
                listFocused = true
                viewModel.selectedLexiconID = entry.id
            })

            Toggle("", isOn: Binding(
                get: { entry.enabled },
                set: { _ in viewModel.toggleEntryEnabled(id: entry.id) }
            ))
            .labelsHidden()
            .toggleStyle(.switch)
            .controlSize(.mini)
            .help(entry.enabled ? uiText("已启用") : uiText("已停用"))
            .accessibilityLabel(uiText("启用词条「\(entry.term)」"))
            .frame(width: Column.enabled, alignment: .trailing)
            .padding(.trailing, 16)
        }
        .overlay(alignment: .trailing) {
            if showsActions {
                rowActions(entry)
                    .padding(.trailing, 16 + Column.enabled + Column.frequency + 2 * Column.spacing)
            }
        }
        .background(isSelected ? QingYuTheme.accentSoft.opacity(0.6)
                    : hoveredEntryID == entry.id ? QingYuTheme.surfaceSubtle : Color.clear)
        .onHover { inside in
            if inside { hoveredEntryID = entry.id } else if hoveredEntryID == entry.id { hoveredEntryID = nil }
        }
        .accessibilityElement(children: .contain)
        .accessibilityActions {
            Button(uiText("编辑")) { editingEntry = entry }
            Button(entry.pinned ? uiText("取消置顶") : uiText("置顶")) { viewModel.toggleEntryPinned(id: entry.id) }
            Button(uiText("删除")) { viewModel.deleteEntry(id: entry.id) }
        }
    }

    private func termCell(_ entry: LexiconEntry, hasConflict: Bool) -> some View {
        HStack(spacing: 6) {
            Text(entry.term)
                .font(.qingYu(.body, weight: .semibold))
                .foregroundStyle(QingYuTheme.ink)
                .lineLimit(1)
                .layoutPriority(1)
            if entry.pinned {
                Image(systemName: "pin.fill")
                    .font(.system(size: 10))
                    .foregroundStyle(QingYuTheme.accent)
                    .help(uiText("置顶"))
                    .accessibilityLabel(uiText("置顶"))
            }
            if hasConflict {
                PillTag(text: uiText("冲突"), foreground: QingYuTheme.warning, background: QingYuTheme.warningSoft, icon: "exclamationmark.triangle")
                    .fixedSize()
            }
            if entry.showsPinyin {
                Text(entry.pinyin)
                    .font(.qingYu(.caption))
                    .foregroundStyle(QingYuTheme.inkTertiary)
                    .lineLimit(1)
            }
        }
        .help(entry.term + "\n" + uiText("\(entry.pinyin) · 首字母 \(entry.initials)"))
    }

    @ViewBuilder
    private func aliasCell(_ entry: LexiconEntry) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            if !entry.aliases.isEmpty {
                FlowLayout(spacing: 4, lineSpacing: 4) {
                    ForEach(entry.aliases, id: \.self) { alias in
                        let high = ChineseFormatter.classifyAliasRisk(alias: alias, entry: entry).0 == .high
                        HStack(spacing: 3) {
                            if high {
                                Image(systemName: "exclamationmark.shield").font(.qingYu(.caption))
                            }
                            Text(alias).font(.qingYu(.caption))
                        }
                        .foregroundStyle(high ? QingYuTheme.warning : QingYuTheme.inkSecondary)
                        .padding(.horizontal, 7)
                        .padding(.vertical, 2.5)
                        .background(RoundedRectangle(cornerRadius: 5).fill(high ? QingYuTheme.warningSoft : QingYuTheme.surfaceSubtle))
                        .help(high ? uiText("高风险别名：命中时仅作为建议，不静默替换") : uiText("低风险别名：命中时自动替换并可撤销"))
                    }
                }
            }
            if !entry.note.isEmpty {
                Text(entry.note)
                    .font(.qingYu(.note))
                    .foregroundStyle(QingYuTheme.inkTertiary)
                    .lineLimit(1)
                    .help(entry.note)
            }
        }
    }

    /// Only on the row under the pointer and on the selected one, so the list stays calm.
    private func rowActions(_ entry: LexiconEntry) -> some View {
        HStack(spacing: 0) {
            rowActionButton(entry.pinned ? uiText("取消置顶") : uiText("置顶"), icon: entry.pinned ? "pin.slash" : "pin",
                            accessibility: entry.pinned ? uiText("取消置顶词条「\(entry.term)」") : uiText("置顶词条「\(entry.term)」以提高优先级")) {
                viewModel.toggleEntryPinned(id: entry.id)
            }
            rowActionButton(uiText("编辑"), icon: "pencil", accessibility: uiText("编辑词条「\(entry.term)」")) {
                editingEntry = entry
            }
            rowActionButton(uiText("删除"), icon: "trash", tint: QingYuTheme.danger,
                            accessibility: uiText("删除词条「\(entry.term)」，删除后可按 ⌘Z 撤销")) {
                viewModel.deleteEntry(id: entry.id)
            }
        }
        .background(RoundedRectangle(cornerRadius: 8, style: .continuous).fill(QingYuTheme.surface))
        .overlay(RoundedRectangle(cornerRadius: 8, style: .continuous).strokeBorder(QingYuTheme.border, lineWidth: 1))
    }

    private func rowActionButton(_ title: String, icon: String, tint: Color? = nil,
                                 accessibility: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: icon)
                .font(.qingYu(.action, weight: .medium))
                .foregroundStyle(tint ?? QingYuTheme.inkSecondary)
                .frame(width: 32, height: 28)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help(title)
        .accessibilityLabel(accessibility)
    }

    private func exportJSON() {
        let panel = NSSavePanel()
        panel.title = uiText("导出清语词库与联想规则")
        panel.nameFieldStringValue = "qingyu-lexicon.json"
        panel.allowedContentTypes = [.json]
        if panel.runModal() == .OK, let url = panel.url {
            do {
                let data = try viewModel.store.exportJSONData()
                try data.write(to: url, options: .atomic)
                viewModel.showBanner(uiText("已导出词库到 \(url.lastPathComponent)"))
            } catch {
                viewModel.showBanner(uiText("导出失败：\(error.localizedDescription)"))
            }
        }
    }
}

// MARK: - Editor Sheet with Live Conflict & Duplicate Detection

private struct LexiconEditorSheet: View {
    let entry: LexiconEntry?
    let store: LexiconStore
    let onSave: (LexiconEntry) -> Void
    @Environment(\.dismiss) private var dismiss

    @State private var term: String = ""
    @FocusState private var termFocused: Bool
    @State private var category: LexiconCategory = .custom
    @State private var aliasesText: String = ""
    @State private var note: String = ""
    @State private var pinned: Bool = false

    private var parsedAliases: [String] {
        aliasesText
            .split(whereSeparator: { $0 == "," || $0 == "，" })
            .map { String($0).trimmingCharacters(in: .whitespaces) }
            .filter { !$0.isEmpty }
    }

    private var draftEntry: LexiconEntry {
        LexiconEntry(
            id: entry?.id ?? UUID(),
            term: term,
            category: category,
            aliases: parsedAliases,
            frequency: entry?.frequency ?? 5,
            lastUsedAt: entry?.lastUsedAt,
            pinned: pinned,
            enabled: entry?.enabled ?? true,
            note: note
        )
    }

    private var conflicts: [LexiconConflict] {
        store.detectConflicts(for: draftEntry, ignoringID: entry?.id)
    }

    private var hasBlockingDuplicate: Bool {
        conflicts.contains { $0.severity == .error }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text(entry == nil ? uiText("新建词条") : uiText("编辑词条"))
                .font(.qingYu(.heading, weight: .bold))
                .foregroundStyle(QingYuTheme.ink)

            VStack(alignment: .leading, spacing: 5) {
                Text(uiText("标准词条")).font(.qingYu(.action, weight: .medium)).foregroundStyle(QingYuTheme.inkSecondary)
                TextField(uiText("例如：清语输入法 / Qwen3-ASR / 产品评审"), text: $term)
                    .textFieldStyle(.roundedBorder)
                    .focused($termFocused)
                if !draftEntry.term.isEmpty {
                    Text(uiText("自动拼音：\(draftEntry.pinyin)   首字母：\(draftEntry.initials)"))
                        .font(.qingYu(.note))
                        .foregroundStyle(QingYuTheme.accent)
                }
            }

            HStack {
                VStack(alignment: .leading, spacing: 5) {
                    Text(uiText("分类")).font(.qingYu(.action, weight: .medium)).foregroundStyle(QingYuTheme.inkSecondary)
                    Picker("", selection: $category) {
                        ForEach(LexiconCategory.allCases) { cat in
                            Text(cat.title).tag(cat)
                        }
                    }
                    .labelsHidden()
                    .frame(width: 150)
                }
                Spacer()
                Toggle(uiText("置顶（提高热词与同音排序优先级）"), isOn: $pinned)
                    .toggleStyle(.checkbox)
                    .padding(.top, 16)
            }

            VStack(alignment: .leading, spacing: 5) {
                Text(uiText("误识别别名（用逗号分隔；拼写差异大或含数字/否定词时默认仅作建议）"))
                    .font(.qingYu(.action, weight: .medium))
                    .foregroundStyle(QingYuTheme.inkSecondary)
                TextField(uiText("例如：Git Hub, git hub, github"), text: $aliasesText)
                    .textFieldStyle(.roundedBorder)
            }

            VStack(alignment: .leading, spacing: 5) {
                Text(uiText("备注（可选）")).font(.qingYu(.action, weight: .medium)).foregroundStyle(QingYuTheme.inkSecondary)
                TextField(uiText("例如：常与某个同音词混淆"), text: $note)
                    .textFieldStyle(.roundedBorder)
            }

            if !conflicts.isEmpty {
                VStack(alignment: .leading, spacing: 6) {
                    ForEach(conflicts) { c in
                        HStack(alignment: .top, spacing: 6) {
                            Image(systemName: c.severity.symbolName)
                                .font(.qingYu(.action))
                                .foregroundStyle(color(for: c.severity))
                                .padding(.top, 1)
                            Text("[\(c.severity.label)] \(c.message)")
                                .font(.qingYu(.note))
                                .foregroundStyle(QingYuTheme.ink)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                    }
                }
                .padding(10)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(RoundedRectangle(cornerRadius: 8).fill(hasBlockingDuplicate ? QingYuTheme.dangerSoft : QingYuTheme.warningSoft))
                .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(hasBlockingDuplicate ? QingYuTheme.dangerBorder : QingYuTheme.warningBorder, lineWidth: 1))
            }

            Spacer()

            HStack {
                if hasBlockingDuplicate {
                    Text(uiText("请修改词条名，或点击「合并到已有词条」"))
                        .font(.qingYu(.note))
                        .foregroundStyle(QingYuTheme.danger)
                }
                Spacer()
                Button(uiText("取消")) { dismiss() }.keyboardShortcut(.cancelAction)
                Button(hasBlockingDuplicate ? uiText("合并到已有词条") : uiText("保存")) {
                    onSave(draftEntry)
                    dismiss()
                }
                .buttonStyle(.borderedProminent)
                .keyboardShortcut(.defaultAction)
                .disabled(draftEntry.term.isEmpty)
            }
        }
        .padding(22)
        .frame(minWidth: 580, maxWidth: 580, minHeight: 430)
        .onAppear {
            if let entry {
                term = entry.term
                category = entry.category
                aliasesText = entry.aliases.joined(separator: ", ")
                note = entry.note
                pinned = entry.pinned
            } else {
                // The sheet is not key yet on the first pass; ask for the caret next runloop.
                DispatchQueue.main.async { termFocused = true }
            }
        }
    }

    private func color(for severity: ConflictSeverity) -> Color {
        switch severity {
        case .error: return QingYuTheme.danger
        case .warning: return QingYuTheme.warning
        case .info: return QingYuTheme.accent
        }
    }
}

// MARK: - Import Sheet with Live Preview & Conflict Handling

struct LexiconImportSheet: View {
    let store: LexiconStore
    let onApply: (ImportPreviewResult, Bool, Bool) -> Void
    @Environment(\.dismiss) private var dismiss

    @State private var rawText = ""
    @State private var fileExtension: String?
    @State private var readError: String?
    @State private var category: LexiconCategory = .custom
    @State private var skipConflicts = true
    @State private var mergeExisting = true

    var body: some View {
        let preview = store.previewImport(rawText, defaultCategory: category, fileExtension: fileExtension)
        let effectiveImportCount = preview.addCount + (mergeExisting ? preview.mergeCount : 0)
            + (skipConflicts ? 0 : preview.conflictCount)
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text(uiText("批量导入词库（带预览）"))
                        .font(.qingYu(.heading, weight: .bold))
                    Text(uiText("支持纯词、误识别 -> 标准词、TSV、CSV 和清语 JSON（只导入词条，不导入联想）。"))
                        .font(.qingYu(.action))
                        .foregroundStyle(QingYuTheme.inkSecondary)
                }
                Spacer()
                Button(uiText("从文件读取…")) { loadFromFile() }
                    .buttonStyle(.bordered)
                    .controlSize(.regular)
            }

            HStack(spacing: 14) {
                HStack(spacing: 6) {
                    Text(uiText("默认分类：")).font(.qingYu(.action))
                    Picker("", selection: $category) {
                        ForEach(LexiconCategory.allCases) { cat in
                            Text(cat.title).tag(cat)
                        }
                    }
                    .labelsHidden()
                    .frame(width: 120)
                }
                Toggle(uiText("跳过冲突行"), isOn: $skipConflicts).font(.qingYu(.action))
                Toggle(uiText("已有词条合并新增别名"), isOn: $mergeExisting).font(.qingYu(.action))
                Spacer()
            }

            HStack(spacing: 12) {
                VStack(alignment: .leading, spacing: 6) {
                    Text(uiText("输入内容")).font(.qingYu(.action, weight: .semibold)).foregroundStyle(QingYuTheme.inkSecondary)
                    if let readError { Text(readError).foregroundStyle(QingYuTheme.danger) }
                    TextEditor(text: $rawText)
                        .font(.qingYu(.action, design: .monospaced))
                        .padding(6)
                        .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(QingYuTheme.border, lineWidth: 1))
                }
                .frame(width: 270)

                VStack(alignment: .leading, spacing: 6) {
                    HStack(spacing: 6) {
                        Text(uiText("导入预览")).font(.qingYu(.action, weight: .semibold)).foregroundStyle(QingYuTheme.inkSecondary)
                        Spacer()
                        PillTag(text: uiText("新增 \(preview.addCount)"), foreground: QingYuTheme.success, background: QingYuTheme.successSoft)
                        PillTag(text: uiText("合并 \(preview.mergeCount)"), foreground: QingYuTheme.accent, background: QingYuTheme.accentSoft)
                        PillTag(text: uiText("跳过 \(preview.duplicateCount)"), foreground: QingYuTheme.inkSecondary, background: QingYuTheme.surfaceSubtle)
                        if preview.conflictCount + preview.invalidCount > 0 {
                            PillTag(text: uiText("异常 \(preview.conflictCount + preview.invalidCount)"), foreground: QingYuTheme.warning, background: QingYuTheme.warningSoft)
                        }
                    }

                    ScrollView {
                        LazyVStack(spacing: 4) {
                            ForEach(preview.rows) { row in
                                HStack(alignment: .top, spacing: 8) {
                                    Text("L\(row.lineNumber)")
                                        .font(.qingYu(.caption, design: .monospaced))
                                        .foregroundStyle(QingYuTheme.inkTertiary)
                                        .frame(width: 26, alignment: .leading)
                                    PillTag(
                                        text: row.status.label,
                                        foreground: statusColor(row.status),
                                        background: statusColor(row.status).opacity(0.14),
                                        icon: row.status.symbolName
                                    )
                                    VStack(alignment: .leading, spacing: 1) {
                                        Text(row.term.isEmpty ? row.rawLine : row.term)
                                            .font(.qingYu(.action, weight: .semibold))
                                            .foregroundStyle(QingYuTheme.ink)
                                        Text(row.detail)
                                            .font(.qingYu(.caption))
                                            .foregroundStyle(QingYuTheme.inkSecondary)
                                    }
                                    Spacer()
                                }
                                .padding(7)
                                .background(RoundedRectangle(cornerRadius: 7).fill(QingYuTheme.surfaceSubtle.opacity(0.65)))
                            }
                        }
                    }
                    .padding(6)
                    .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(QingYuTheme.border, lineWidth: 1))
                }
                .frame(maxWidth: .infinity)
            }

            HStack {
                Spacer()
                Button(uiText("取消")) { dismiss() }.keyboardShortcut(.cancelAction)
                Button(uiText("确认导入 \(effectiveImportCount) 项")) {
                    onApply(preview, skipConflicts, mergeExisting)
                    dismiss()
                }
                .buttonStyle(.borderedProminent)
                .disabled(effectiveImportCount == 0)
            }
        }
        .padding(20)
        .frame(width: 842, height: 546)
    }

    private func statusColor(_ status: ImportRowStatus) -> Color {
        switch status {
        case .add: return QingYuTheme.success
        case .merge: return QingYuTheme.accent
        case .duplicate: return QingYuTheme.inkTertiary
        case .conflict: return QingYuTheme.warning
        case .invalid: return QingYuTheme.danger
        }
    }

    private func loadFromFile() {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.plainText, .tabSeparatedText, .commaSeparatedText, .json]
        panel.allowsMultipleSelection = false
        if panel.runModal() == .OK, let url = panel.url {
            do {
                rawText = try String(contentsOf: url, encoding: .utf8)
                fileExtension = url.pathExtension
                readError = nil
            } catch {
                rawText = ""
                fileExtension = nil
                readError = uiText("无法读取文件，请检查 UTF-8 编码")
            }
        }
    }
}
