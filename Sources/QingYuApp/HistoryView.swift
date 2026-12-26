import SwiftUI
import QingYuCore

struct HistoryView: View {
    @ObservedObject var viewModel: AppViewModel
    @State private var editing: HistoryRecord?
    @State private var query = ""
    @State private var confirmsClear = false
    @State private var confirmsDiscard = false
    @State private var opened: UUID?
    @State private var hovered: UUID?
    @FocusState private var searchFocused: Bool

    private var filtered: [HistoryRecord] {
        let q = query.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        guard !q.isEmpty else { return viewModel.history }
        return viewModel.history.filter {
            $0.displayText.lowercased().contains(q)
                || $0.finalText.lowercased().contains(q)
                || $0.rawText.lowercased().contains(q)
                || $0.activeAppName.lowercased().contains(q)
        }
    }

    private static let clock: DateFormatter = {
        let f = DateFormatter()
        f.dateFormat = "HH:mm"
        return f
    }()

    private static func dayName(_ day: Date) -> String {
        if Calendar.current.isDateInToday(day) { return uiText("今天") }
        if Calendar.current.isDateInYesterday(day) { return uiText("昨天") }
        return day.formatted(.dateTime.month().day().weekday().locale(InterfaceLanguage.active.locale))
    }

    /// The first record of each day has the day above it.
    private static func days(_ records: [HistoryRecord]) -> [UUID: String] {
        var found: [UUID: String] = [:], last: Date?
        for record in records {
            let day = Calendar.current.startOfDay(for: record.timestamp)
            if day != last { found[record.id] = dayName(day); last = day }
        }
        return found
    }

    private func unfinishedRow<Actions: View>(_ symbol: String, _ title: String, _ detail: String,
                                              @ViewBuilder actions: @escaping () -> Actions) -> some View {
        SectionCard(padding: 14) {
            HStack(spacing: 12) {
                Image(systemName: symbol)
                    .foregroundStyle(QingYuTheme.accent)
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 3) {
                    Text(title)
                        .font(.qingYu(.body, weight: .semibold))
                        .foregroundStyle(QingYuTheme.ink)
                    Text(detail)
                        .font(.qingYu(.action))
                        .foregroundStyle(QingYuTheme.inkSecondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                Spacer(minLength: 12)
                HStack(spacing: 8) { actions() }.fixedSize()
            }
        }
    }

    private func exportRecordings() {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.canCreateDirectories = true
        panel.prompt = uiText("导出")
        if panel.runModal() == .OK, let folder = panel.url { viewModel.exportPendingRecordings(to: folder) }
    }

    var body: some View {
        VStack(spacing: 0) {
            PageTitleBar(uiText("历史记录")) {
                if viewModel.latestLexiconUndo?.learnedFromHistory == true {
                    Button(uiText("撤销学习")) { viewModel.undoLexiconAction() }.buttonStyle(.plain)
                }
                if !viewModel.history.isEmpty {
                    SearchField(prompt: uiText("搜索内容或应用"), text: $query, focus: $searchFocused).frame(width: 220)
                    Button { confirmsClear = true } label: {
                        Image(systemName: "trash").font(.qingYu(.action)).foregroundStyle(QingYuTheme.inkSecondary)
                            .frame(width: 32, height: 32).contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .help(uiText("清空历史")).accessibilityLabel(uiText("清空历史"))
                    .alert(uiText("清空全部 \(viewModel.history.count) 条历史记录？"), isPresented: $confirmsClear) {
                        Button(uiText("清空历史"), role: .destructive) { viewModel.clearHistory() }
                        Button(uiText("取消"), role: .cancel) {}
                    } message: {
                        Text(uiText("清空后无法恢复。"))
                    }
                }
            }

            VStack(alignment: .leading, spacing: 14) {
                if let session = viewModel.unconfirmedResult {
                    unfinishedRow("text.badge.checkmark",
                                  uiText("「\(session.activeAppName)」有一段文字尚未上屏"),
                                  session.isPrivateApp || viewModel.pipeline.isPrivateApp(bundleID: session.activeBundleID)
                                    ? uiText("隐私应用的内容只暂存在内存中，不写入历史，退出后即清除。")
                                    : uiText("上一段文字尚未上屏，可在历史记录页取回")) {
                        Button(uiText("取回")) { viewModel.restoreUnconfirmedResult() }
                        Button(uiText("丢弃"), role: .destructive) { viewModel.discardUnconfirmedResult() }
                    }
                }
                if !viewModel.pendingRecordings.isEmpty {
                    unfinishedRow("waveform.badge.exclamationmark",
                                  uiText("\(viewModel.pendingRecordings.count) 段录音尚未完成识别"),
                                  uiText("重试从最早的一段开始，识别后先核对再上屏。也可以导出 WAV 文件另行处理。")) {
                        Button(uiText("重试")) { viewModel.retryPendingRecording() }
                        Button(uiText("导出…")) { exportRecordings() }
                        Button(uiText("删除"), role: .destructive) { confirmsDiscard = true }
                            .alert(uiText("删除 \(viewModel.pendingRecordings.count) 段未识别的录音？"), isPresented: $confirmsDiscard) {
                                Button(uiText("删除"), role: .destructive) { viewModel.discardPendingRecordings() }
                                Button(uiText("取消"), role: .cancel) {}
                            } message: {
                                Text(uiText("删除后无法恢复。"))
                            }
                    }
                }

                if filtered.isEmpty {
                    SectionCard {
                        VStack(spacing: 10) {
                            TaroBirdSilhouette(size: 44)
                            Text(viewModel.history.isEmpty ? uiText("还没有上屏记录") : uiText("没有匹配的历史记录"))
                                .font(.qingYu(.section, weight: .medium))
                                .foregroundStyle(QingYuTheme.inkSecondary)
                            Text(viewModel.history.isEmpty
                                ? uiText("说过的每一句都会留在这里，点开能看到原文。")
                                : uiText("换个词试试，或清除搜索。"))
                                .font(.qingYu(.action))
                                .foregroundStyle(QingYuTheme.inkTertiary)
                        }
                        .frame(maxWidth: .infinity)
                        .padding(48)
                    }
                    Spacer()
                } else {
                    let records = filtered
                    let days = Self.days(records)
                    ScrollView {
                        SectionCard(padding: 0) {
                            LazyVStack(alignment: .leading, spacing: 0) {
                                ForEach(records) { record in
                                    if let day = days[record.id] {
                                        Text(day).font(.qingYu(.note, weight: .medium)).foregroundStyle(QingYuTheme.accent)
                                            .padding(.horizontal, 16).padding(.top, record.id == records.first?.id ? 13 : 20).padding(.bottom, 2)
                                            .accessibilityAddTraits(.isHeader)
                                    } else {
                                        SettingRowDivider()
                                    }
                                    row(record)
                                }
                            }
                            .padding(.bottom, 4)
                        }
                        .padding(.bottom, 24)
                    }
                    .scrollClipDisabled()
                }
            }
            .padding(EdgeInsets(top: 12, leading: 24, bottom: 0, trailing: 24))
            .clipped()
        }
        .sheet(item: $editing, onDismiss: { viewModel.editingHistory = false }) { record in
            HistoryRevisionView(viewModel: viewModel, record: record)
                .onAppear { viewModel.editingHistory = true }
                .onDisappear { viewModel.editingHistory = false }
        }
    }

    private static let toolsWidth: CGFloat = 58, whereWidth: CGFloat = 136

    /// What was written, where and when. A click shows how it came about.
    private func row(_ record: HistoryRecord) -> some View {
        let isOpen = opened == record.id
        return VStack(alignment: .leading, spacing: 0) {
            Button { opened = isOpen ? nil : record.id } label: {
                HStack(alignment: .firstTextBaseline, spacing: 14) {
                    // Folded to two lines, so blank ones must not count.
                    Text(isOpen ? record.displayText : record.displayText.split(whereSeparator: \.isNewline).joined(separator: "  "))
                        .font(.qingYu(.body)).foregroundStyle(QingYuTheme.ink).lineSpacing(4)
                        .lineLimit(isOpen ? nil : 2)
                        .multilineTextAlignment(.leading)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.trailing, Self.toolsWidth + 14)
                    // The time is always whole. A long name makes way for it.
                    HStack(spacing: 8) {
                        Text(verbatim: record.activeAppName).lineLimit(1)
                        Text(verbatim: Self.clock.string(from: record.timestamp)).monospacedDigit().fixedSize()
                    }
                    .font(.qingYu(.note)).foregroundStyle(QingYuTheme.inkTertiary)
                    .frame(width: Self.whereWidth, alignment: .trailing)
                }
                // Inside the button, so its edges answer a click too.
                .padding(EdgeInsets(top: 11, leading: 16, bottom: isOpen ? 7 : 11, trailing: 16))
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityHint(isOpen ? uiText("收起") : uiText("展开"))
            .overlay(alignment: .topTrailing) {
                HStack(spacing: 2) {
                    icon("doc.on.doc", uiText("复制")) { viewModel.copyText(record.displayText) }
                    icon("pencil", uiText("修订")) { editing = record }
                }
                .opacity(isOpen || hovered == record.id ? 1 : 0)
                .padding(.top, 11).padding(.trailing, Self.whereWidth + 14 + 16)
            }
            if isOpen { details(record).padding(.horizontal, 16).padding(.bottom, 11) }
        }
        .contentShape(Rectangle())
        .onHover { inside in if inside { hovered = record.id } else if hovered == record.id { hovered = nil } }
    }

    private func details(_ record: HistoryRecord) -> some View {
        VStack(alignment: .leading, spacing: 5) {
            if record.revisedText != nil { Text(uiText("上屏时：\(record.finalText)")) }
            if record.rawText != record.finalText { Text(uiText("原文：\(record.rawText)")) }
            Text(verbatim: [record.asrEngineLabel, record.asrLatencyMs > 0 ? "\(record.asrLatencyMs) ms" : nil, record.selectedStyle.title]
                .compactMap { $0 }.joined(separator: " · "))
        }
        .font(.qingYu(.note)).foregroundStyle(QingYuTheme.inkTertiary).lineSpacing(3)
        .textSelection(.enabled)
    }

    private func icon(_ symbol: String, _ label: String, _ run: @escaping () -> Void) -> some View {
        Button(action: run) {
            Image(systemName: symbol).font(.qingYu(.action)).foregroundStyle(QingYuTheme.inkSecondary)
                .frame(width: 28, height: 22).contentShape(Rectangle())
        }
        .buttonStyle(.plain).help(label).accessibilityLabel(label)
    }
}

struct HistoryRevisionView: View {
    @ObservedObject var viewModel: AppViewModel
    let record: HistoryRecord
    @Environment(\.dismiss) private var dismiss
    @State private var draft: String
    @State private var excluded: Set<HistoryCorrection> = []

    init(viewModel: AppViewModel, record: HistoryRecord, draft: String? = nil) {
        self.viewModel = viewModel
        self.record = record
        _draft = State(initialValue: draft ?? record.displayText)
    }

    var body: some View {
        let pairs = HistoryCorrection.review(record, draft: draft, entries: viewModel.entries, learned: viewModel.store.learned)
        let replay = draft == record.displayText && record.revisedText != nil && !pairs.isEmpty
        VStack(alignment: .leading, spacing: 16) {
            Text(uiText("修订听写")).font(.qingYu(.heading, weight: .bold))
            TextEditor(text: $draft)
                .font(.qingYu(.editor))
                .scrollContentBackground(.hidden)
                .padding(10)
                .background(RoundedRectangle(cornerRadius: 10).fill(QingYuTheme.surface))
                .overlay(RoundedRectangle(cornerRadius: 10).stroke(QingYuTheme.border))
                .frame(height: 122)
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    InlineDiffView(segments: TextDiff.diff(from: record.displayText, to: draft))
                    Text(uiText("原文：\(record.rawText)"))
                        .foregroundStyle(QingYuTheme.inkSecondary)
                    if record.rawText != record.finalText || record.revisedText != nil {
                        Text(uiText("上屏时：\(record.finalText)")).foregroundStyle(QingYuTheme.inkSecondary)
                    }
                    if pairs.isEmpty && draft != record.displayText {
                        Text(uiText("这次只保存文字，没有可学习的词条")).foregroundStyle(QingYuTheme.inkSecondary)
                    }
                    if !pairs.isEmpty {
                        Divider()
                        Text(uiText("记住以下纠正")).font(.qingYu(.section, weight: .semibold))
                        ForEach(pairs, id: \.self) { pair in
                            Toggle(isOn: Binding(get: { !excluded.contains(pair) }, set: { value in
                                if value { excluded.remove(pair) } else { excluded.insert(pair) }
                            })) {
                                HStack {
                                    Text(verbatim: "\(pair.from)   →   \(pair.to)").font(.qingYu(.body, weight: .medium))
                                    Spacer()
                                    Text(pair.appearsInTranscript(record.rawText) ? uiText("识别原文中已有") : (record.selectedStyle == .aiPolished ? uiText("润色后出现") : uiText("仅在整理后出现")))
                                        .foregroundStyle(QingYuTheme.inkSecondary)
                                }
                            }.toggleStyle(.checkbox)
                        }
                    }
                }.frame(maxWidth: .infinity, alignment: .leading)
            }
            HStack {
                Spacer()
                Button(uiText("取消")) { dismiss() }.keyboardShortcut(.cancelAction)
                let canSave = !draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && (draft != record.displayText || (replay && !Set(pairs).subtracting(excluded).isEmpty))
                Button {
                    if viewModel.reviseHistory(record, text: draft, selected: Set(pairs).subtracting(excluded)) { dismiss() }
                } label: {
                    Text(replay ? uiText("记入词库") : uiText("保存修订"))
                        .font(.qingYu(.action, weight: .semibold))
                        .foregroundStyle(QingYuTheme.primaryInk)
                        .padding(.horizontal, 16)
                        .frame(height: 34)
                        .background(QingYuTheme.primaryFill, in: RoundedRectangle(cornerRadius: 9))
                        .opacity(canSave ? 1 : 0.45)
                }
                .keyboardShortcut(.return, modifiers: .command)
                .buttonStyle(.plain)
                .disabled(!canSave)
            }.controlSize(.large)
        }
        .font(.qingYu(.action)).foregroundStyle(QingYuTheme.ink)
        .padding(24).frame(width: 560, height: 490).background(QingYuTheme.canvas).tint(QingYuTheme.accent)
    }
}
