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

/// How it learns and predicts, all in the open, and under it the words: one folded line for each kind, with a few of its
/// words to recognize it by. A search goes through all of them.
struct LexiconView: View {
    private enum Fold: Hashable { case words(LexiconCategory), rules }

    @ObservedObject var viewModel: AppViewModel
    @State private var open: Set<Fold> = []
    @State private var searchText = ""
    @State private var showConflictsOnly = false
    @State private var hoveredID: UUID? = nil
    @State private var editingEntry: LexiconEntry? = nil
    @State private var isAddingNew = false
    @State private var isImporting = false
    @FocusState private var searchFocused: Bool
    @FocusState private var listFocused: Bool

    /// The owner's own words first.
    private static let kinds: [LexiconCategory] = [.custom] + LexiconCategory.allCases.filter { $0 != .custom }

    private var query: String { searchText.trimmingCharacters(in: .whitespacesAndNewlines) }
    private var isSearching: Bool { showConflictsOnly || !query.isEmpty }

    private var foundEntries: [LexiconEntry] {
        let found = viewModel.store.searchEntries(query: searchText)
        guard showConflictsOnly else { return found }
        let ids = viewModel.store.conflictEntryIDs()
        return found.filter { ids.contains($0.id) }
    }
    private var rules: [AssociationRule] { viewModel.associations.sorted { $0.weight > $1.weight } }
    private var foundRules: [AssociationRule] {
        guard !showConflictsOnly else { return [] }
        return rules.filter { $0.trigger.localizedCaseInsensitiveContains(query) || $0.suggestion.localizedCaseInsensitiveContains(query) }
    }
    /// What the arrow keys walk through.
    private var visibleEntries: [LexiconEntry] {
        isSearching ? foundEntries : Self.kinds.filter { open.contains(.words($0)) }.flatMap { viewModel.store.searchEntries(query: "", category: $0) }
    }

    var body: some View {
        let conflicts = viewModel.store.conflictEntryIDs()
        VStack(spacing: 0) {
            titleBar
            searchField.padding(.horizontal, 24).padding(.top, 8).padding(.bottom, 10)
            ScrollViewReader { proxy in
                ScrollView {
                    VStack(alignment: .leading, spacing: 14) {
                        if isSearching {
                            if showConflictsOnly { conflictBanner }
                            results(conflicts)
                        } else {
                            part(uiText("行为联想"))
                            LearningCard(viewModel: viewModel)
                            part(uiText("词库")).padding(.top, 6)
                            conflictBanner
                            words(conflicts)
                        }
                        if !visibleEntries.isEmpty {
                            Text(uiText("指向或选中一行，可置顶、编辑、删除 · ↑↓ 选择 · 回车编辑 · ⌘N 新建 · ⌘Z 撤销"))
                                .font(.qingYu(.caption))
                                .foregroundStyle(QingYuTheme.inkTertiary)
                                .padding(.horizontal, 16)
                        }
                    }
                    .pageMargins(top: 6)
                }
                .focusable()
                .focused($listFocused)
                // The selected row shows where the keys go. The system ring would frame the whole list.
                .focusEffectDisabled()
                .onChange(of: viewModel.selectedLexiconID) { _, id in
                    guard let id, let entry = viewModel.entries.first(where: { $0.id == id }) else { return }
                    if !isSearching { open.insert(.words(entry.category)) }
                    proxy.scrollTo(id)
                }
                .onKeyPress(.downArrow) { moveSelection(1) }
                .onKeyPress(.upArrow) { moveSelection(-1) }
                .onKeyPress(.return) {
                    guard listFocused, let entry = visibleEntries.first(where: { $0.id == viewModel.selectedLexiconID }) else { return .ignored }
                    editingEntry = entry
                    return .handled
                }
            }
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
                open.insert(.words(saved.category))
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

    // MARK: Above the list

    private var titleBar: some View {
        PageTitleBar(uiText("行为联想及词库")) {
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

            Menu {
                Button(uiText("导入词库"), systemImage: "square.and.arrow.down") { isImporting = true }
                Button(uiText("导出 JSON"), systemImage: "square.and.arrow.up") { exportJSON() }
            } label: {
                HStack(spacing: 7) {
                    Text(uiText("导入 / 导出")).font(.qingYu(.action, weight: .medium))
                    Image(systemName: "chevron.down").font(.system(size: 10, weight: .semibold)).foregroundStyle(QingYuTheme.inkTertiary)
                }
                .foregroundStyle(QingYuTheme.ink)
                .padding(.horizontal, 12).frame(minHeight: 32)
                .background(PorcelainGround(shape: RoundedRectangle(cornerRadius: 9, style: .continuous)))
                .contentShape(Rectangle())
            }
            .menuStyle(.button).buttonStyle(.plain).menuIndicator(.hidden)
            .fixedSize()
            .help(uiText("支持粘贴或读取 TXT、TSV、CSV 和清语 JSON，导入前先预览新增、合并与冲突"))

            Button {
                isAddingNew = true
            } label: {
                Label(uiText("新建词条"), systemImage: "plus")
                    .font(.qingYu(.action, weight: .semibold))
                    .foregroundStyle(QingYuTheme.primaryInk)
                    .padding(.horizontal, 13).frame(minHeight: 32)
                    .background(RoundedRectangle(cornerRadius: 9, style: .continuous).fill(QingYuTheme.primaryFill))
            }
            .buttonStyle(.plain)
            .keyboardShortcut("n", modifiers: [.command])
            .help(uiText("新建词条 (⌘N)"))
        }
    }

    private var searchField: some View {
        HStack(spacing: 8) {
            Image(systemName: "magnifyingglass")
                .foregroundStyle(QingYuTheme.inkTertiary)
            TextField(uiText("搜索词条、拼音、首字母或别名  ⌘F"), text: $searchText)
                .textFieldStyle(.plain)
                .font(.qingYu(.body))
                .focused($searchFocused)
                .onSubmit {
                    viewModel.selectedLexiconID = visibleEntries.first?.id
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
    }

    /// Shown while a term or an alias stands for more than one entry.
    @ViewBuilder private var conflictBanner: some View {
        let all = viewModel.store.allConflicts().filter { $0.severity >= .warning }
        if !all.isEmpty {
            HStack(spacing: 10) {
                Image(systemName: "exclamationmark.triangle.fill")
                    .foregroundStyle(QingYuTheme.warning)
                VStack(alignment: .leading, spacing: 2) {
                    Text(uiText("检测到 \(all.count) 处词条重复或别名冲突"))
                        .font(.qingYu(.action, weight: .semibold))
                        .foregroundStyle(QingYuTheme.ink)
                    Text(all.prefix(2).map(\.message).joined(separator: uiText("；")))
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
    }

    // MARK: Words

    private func words(_ conflicts: Set<UUID>) -> some View {
        SectionCard(padding: 0) {
            LazyVStack(spacing: 0) {
                ForEach(Self.kinds.filter { kind in viewModel.entries.contains { $0.category == kind } }) { kind in
                    let entries = viewModel.store.searchEntries(query: "", category: kind)
                    let isOpen = open.contains(.words(kind))
                    if kind != firstKind { SettingRowDivider() }
                    FoldRow(kind.title, icon: kind.symbolName, count: entries.count, sample: entries.prefix(8).map(\.term), isOpen: isOpen) { toggle(.words(kind)) }
                    if isOpen {
                        ForEach(entries) { lexiconRow($0, hasConflict: conflicts.contains($0.id)).id($0.id) }
                        Color.clear.frame(height: 8)
                    }
                }
                if firstKind != nil { SettingRowDivider() }
                FoldRow(uiText("联想与短语"), icon: "sparkles.rectangle.stack", count: rules.count,
                        sample: Array(rules.map(\.trigger).reduce(into: [String]()) { if !$0.contains($1) { $0.append($1) } }.prefix(6)), isOpen: open.contains(.rules)) { toggle(.rules) }
                if open.contains(.rules) {
                    PredictionTrial(viewModel: viewModel).padding(.leading, FoldRow.inset).padding(.trailing, 16).padding(.bottom, 8)
                    NewRuleRow { viewModel.saveAssociation($0) }
                    ForEach(rules) { ruleRow($0) }
                    Color.clear.frame(height: 8)
                }
            }
        }
    }

    private func part(_ title: String) -> some View {
        Text(title).font(.qingYu(.section, weight: .semibold)).foregroundStyle(QingYuTheme.ink)
            .padding(.leading, 2).padding(.bottom, -4)
            .accessibilityAddTraits(.isHeader)
    }

    private var firstKind: LexiconCategory? { Self.kinds.first { kind in viewModel.entries.contains { $0.category == kind } } }

    private func results(_ conflicts: Set<UUID>) -> some View {
        SectionCard(padding: 0) {
            LazyVStack(spacing: 0) {
                let (entries, rules) = (foundEntries, foundRules)
                if entries.isEmpty, rules.isEmpty {
                    VStack(spacing: 8) {
                        Text(showConflictsOnly ? uiText("当前没有冲突词条") : uiText("没有匹配的词条"))
                            .font(.qingYu(.section, weight: .medium))
                            .foregroundStyle(QingYuTheme.inkSecondary)
                        Text(uiText("可尝试按拼音首字母搜索，或点击右上角「新建词条」。"))
                            .font(.qingYu(.action))
                            .foregroundStyle(QingYuTheme.inkTertiary)
                    }
                    .frame(maxWidth: .infinity)
                    .padding(40)
                }
                ForEach(entries) { lexiconRow($0, hasConflict: conflicts.contains($0.id), kind: $0.category.title).id($0.id) }
                if !entries.isEmpty, !rules.isEmpty { SettingRowDivider().padding(.vertical, 4) }
                ForEach(rules) { ruleRow($0) }
            }
            .padding(.vertical, 6)
        }
    }

    private func toggle(_ fold: Fold) {
        listFocused = true
        if open.remove(fold) == nil { open.insert(fold) }
    }

    private func moveSelection(_ delta: Int) -> KeyPress.Result {
        let entries = visibleEntries
        guard !entries.isEmpty else { return .ignored }
        let now = entries.firstIndex { $0.id == viewModel.selectedLexiconID }
        viewModel.selectedLexiconID = entries[now.map { max(0, min(entries.count - 1, $0 + delta)) } ?? 0].id
        return .handled
    }

    private func lexiconRow(_ entry: LexiconEntry, hasConflict: Bool, kind: String? = nil) -> some View {
        let isSelected = viewModel.selectedLexiconID == entry.id
        return HStack(spacing: 12) {
            HStack(spacing: 12) {
                termCell(entry, hasConflict: hasConflict).frame(width: 210, alignment: .leading)
                aliasCell(entry).frame(maxWidth: .infinity, alignment: .leading)
                if let kind {
                    Text(kind).font(.qingYu(.caption)).foregroundStyle(QingYuTheme.inkTertiary).fixedSize()
                }
            }
            .opacity(entry.enabled ? 1 : 0.6)
            .padding(.leading, FoldRow.inset)
            .padding(.vertical, 5)
            .frame(minHeight: 38)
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
            .toggleStyle(QingYuSwitch())
            .controlSize(.mini)
            .help(entry.enabled ? uiText("已启用") : uiText("已停用"))
            .accessibilityLabel(uiText("启用词条「\(entry.term)」"))
            .padding(.trailing, 16)
        }
        .overlay(alignment: .trailing) {
            if isSelected || hoveredID == entry.id { rowActions(entry).padding(.trailing, 56) }
        }
        .modifier(RowGround(id: entry.id, isSelected: isSelected, hovered: $hoveredID))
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
                .font(.qingYu(.body, weight: .medium))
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
        .help(entry.term + "\n" + uiText("\(entry.pinyin) · 首字母 \(entry.initials)") + "\n" + uiText("词频 \(entry.frequency)"))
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
        .background(PorcelainGround(shape: RoundedRectangle(cornerRadius: 8, style: .continuous)))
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

    // MARK: Predictions

    private func ruleRow(_ rule: AssociationRule) -> some View {
        let group = rule.source == .builtin ? uiText(InterfaceMessage(stringLiteral: rule.category)) : rule.category
        return HStack(spacing: 12) {
            HStack(spacing: 12) {
                Text(rule.trigger).font(.qingYu(.body, weight: .medium)).foregroundStyle(QingYuTheme.ink).lineLimit(1)
                    .frame(width: 118, alignment: .leading)
                Image(systemName: "arrow.right").font(.qingYu(.caption)).foregroundStyle(QingYuTheme.inkTertiary)
                Text(rule.suggestion).font(.qingYu(.body)).foregroundStyle(QingYuTheme.inkSecondary).lineLimit(1)
                    .frame(maxWidth: .infinity, alignment: .leading)
                Text(group).font(.qingYu(.caption)).foregroundStyle(QingYuTheme.inkTertiary).lineLimit(1).fixedSize()
            }
            .opacity(rule.enabled ? 1 : 0.6)
            .help("\(rule.trigger) → \(rule.suggestion)\n\(rule.source.label) · \(uiText("权重")) \(rule.weight)")
            Toggle("", isOn: Binding(
                get: { rule.enabled },
                set: { _ in viewModel.toggleAssociationEnabled(id: rule.id) }
            ))
            .labelsHidden()
            .toggleStyle(QingYuSwitch())
            .controlSize(.mini)
            .accessibilityLabel(uiText("启用「\(rule.trigger)」"))
        }
        .padding(.leading, FoldRow.inset).padding(.trailing, 16)
        .frame(minHeight: 38)
        .contentShape(Rectangle())
        .overlay(alignment: .trailing) {
            if hoveredID == rule.id {
                rowActionButton(uiText("删除"), icon: "trash", tint: QingYuTheme.danger, accessibility: uiText("删除「\(rule.trigger)」")) {
                    viewModel.deleteAssociation(id: rule.id)
                }
                .background(PorcelainGround(shape: RoundedRectangle(cornerRadius: 8, style: .continuous)))
                .padding(.trailing, 56)
            }
        }
        .modifier(RowGround(id: rule.id, isSelected: false, hovered: $hoveredID))
        .accessibilityElement(children: .contain)
        .accessibilityAction(named: uiText("删除「\(rule.trigger)」")) { viewModel.deleteAssociation(id: rule.id) }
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

/// A row that answers the pointer, inside the edges of its card.
private struct RowGround: ViewModifier {
    let id: UUID
    let isSelected: Bool
    @Binding var hovered: UUID?

    func body(content: Content) -> some View {
        content
            .background {
                RoundedRectangle(cornerRadius: 8, style: .continuous)
                    .fill(isSelected ? QingYuTheme.accentSoft : hovered == id ? QingYuTheme.surfaceSubtle : .clear)
                    .padding(.horizontal, 6)
            }
            .onHover { inside in
                if inside { hovered = id } else if hovered == id { hovered = nil }
            }
    }
}

/// A line to try the predictions on, and how many of them it offers.
private struct PredictionTrial: View {
    @ObservedObject var viewModel: AppViewModel
    @State private var input = "明天下午三点半开产品评审会。"

    private var results: [AssociationItem] {
        ChineseFormatter.predictAssociations(for: input, rules: viewModel.associations, entries: viewModel.entries,
                                             history: viewModel.history, limit: viewModel.settings.maxAssociations)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 9) {
            HStack(spacing: 14) {
                Text(uiText("实时联想预览")).font(.qingYu(.action, weight: .medium)).foregroundStyle(QingYuTheme.ink).fixedSize()
                TextField(uiText("输入任意中文或拼音前缀（如 收到 / 需求文 / qwe）…"), text: $input)
                    .textFieldStyle(.roundedBorder)
                HStack(spacing: 8) {
                    Text(uiText("单次最多显示联想条数")).foregroundStyle(QingYuTheme.inkSecondary)
                    Stepper(uiText("\(viewModel.settings.maxAssociations) 条"), value: Binding(
                        get: { viewModel.settings.maxAssociations },
                        set: { viewModel.settings.maxAssociations = $0; viewModel.persistSettings() }
                    ), in: 2...8)
                }
                .font(.qingYu(.action)).fixedSize()
            }
            if results.isEmpty {
                Text(uiText("暂无命中联想，可以试试输入「收到」「原型」「已更新」或「产品评」。"))
                    .font(.qingYu(.note)).foregroundStyle(QingYuTheme.inkTertiary)
            } else {
                FlowLayout(spacing: 6, lineSpacing: 6) {
                    ForEach(results) { item in
                        HStack(spacing: 4) {
                            Text(item.displayText).font(.qingYu(.action)).foregroundStyle(QingYuTheme.ink)
                            Text("· \(item.source.label)").font(.qingYu(.caption)).foregroundStyle(QingYuTheme.inkTertiary)
                        }
                        .padding(.horizontal, 10).padding(.vertical, 5)
                        .background(Capsule().fill(QingYuTheme.surfaceSubtle))
                    }
                }
            }
        }
    }
}

/// The first line under the predictions: a button that turns into the fields for a new one.
private struct NewRuleRow: View {
    let save: (AssociationRule) -> Void
    @State private var isOpen = false
    @State private var trigger = ""
    @State private var suggestion = ""
    @State private var group = ""

    var body: some View {
        HStack(spacing: 8) {
            if isOpen {
                TextField(uiText("触发词（如：周报）"), text: $trigger).textFieldStyle(.roundedBorder).frame(width: 150)
                TextField(uiText("续写建议（如：我周五下班前同步。）"), text: $suggestion).textFieldStyle(.roundedBorder).onSubmit(add)
                TextField(uiText("分组"), text: $group, prompt: Text(uiText("常用续写"))).textFieldStyle(.roundedBorder).frame(width: 96)
                Button(uiText("添加"), action: add).disabled(!isComplete)
                Button { isOpen = false } label: {
                    Image(systemName: "xmark").font(.system(size: 11, weight: .medium)).foregroundStyle(QingYuTheme.inkTertiary)
                        .frame(width: 24, height: 24).contentShape(Rectangle())
                }
                .buttonStyle(.plain).accessibilityLabel(uiText("取消"))
            } else {
                Button { isOpen = true } label: {
                    Label(uiText("添加联想规则"), systemImage: "plus")
                        .font(.qingYu(.action, weight: .medium)).foregroundStyle(QingYuTheme.accent)
                        .frame(minHeight: 30).contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                Spacer()
            }
        }
        .padding(.leading, FoldRow.inset).padding(.trailing, 16).padding(.bottom, 4)
    }

    private var isComplete: Bool {
        ![trigger, suggestion].contains { $0.trimmingCharacters(in: .whitespaces).isEmpty }
    }

    private func add() {
        guard isComplete else { return }
        save(AssociationRule(trigger: trigger, suggestion: suggestion, category: group.isEmpty ? uiText("常用续写") : group, weight: 18, source: .custom))
        (trigger, suggestion, isOpen) = ("", "", false)
    }
}

// MARK: - Editor Sheet with Live Conflict & Duplicate Detection

private struct LexiconEditorSheet: View {
    let entry: LexiconEntry?
    let store: LexiconStore
    let onSave: (LexiconEntry) -> Void
    @Environment(\.dismiss) private var dismiss

    @State private var term: String = ""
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
