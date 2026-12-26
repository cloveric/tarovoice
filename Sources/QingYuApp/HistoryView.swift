import SwiftUI
import QingYuCore

struct HistoryView: View {
    @ObservedObject var viewModel: AppViewModel
    @State private var editing: HistoryRecord?
    @State private var query = ""
    @State private var confirmsClear = false
    @State private var confirmsDiscard = false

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

    private static let formatter: DateFormatter = {
        let f = DateFormatter()
        f.dateFormat = "MM-dd HH:mm:ss"
        return f
    }()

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
                    Button {
                        confirmsClear = true
                    } label: {
                        Label(uiText("清空历史"), systemImage: "trash")
                            .font(.qingYu(.action, weight: .medium))
                            .foregroundStyle(QingYuTheme.danger)
                            .padding(.horizontal, 11)
                            .padding(.vertical, 6)
                            .background(RoundedRectangle(cornerRadius: 8).fill(QingYuTheme.dangerSoft))
                    }
                    .buttonStyle(.plain)
                    .alert(uiText("清空全部 \(viewModel.history.count) 条历史记录？"), isPresented: $confirmsClear) {
                        Button(uiText("清空历史"), role: .destructive) { viewModel.clearHistory() }
                        Button(uiText("取消"), role: .cancel) {}
                    } message: {
                        Text(uiText("清空后无法恢复。"))
                    }
                }
            }

            VStack(alignment: .leading, spacing: 16) {
                PageSubtitle(uiText("仅保存在本机独立目录中，方便回查、复制，以及为续写联想提供个人习惯参考。"))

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

                HStack(spacing: 8) {
                    Image(systemName: "magnifyingglass").foregroundStyle(QingYuTheme.inkTertiary)
                    TextField(uiText("搜索历史转写内容或目标应用…"), text: $query)
                        .textFieldStyle(.plain)
                        .font(.qingYu(.body))
                    if !query.isEmpty {
                        Button { query = "" } label: {
                            Image(systemName: "xmark.circle.fill").foregroundStyle(QingYuTheme.inkTertiary)
                        }
                        .buttonStyle(.plain)
                        .help(uiText("清除"))
                        .accessibilityLabel(uiText("清除搜索词"))
                    }
                }
                .padding(.horizontal, 12)
                .padding(.vertical, 8)
                .background(RoundedRectangle(cornerRadius: 9).fill(QingYuTheme.surface))
                .overlay(RoundedRectangle(cornerRadius: 9).strokeBorder(QingYuTheme.border, lineWidth: 1))

                if filtered.isEmpty {
                    SectionCard {
                        VStack(spacing: 10) {
                            TaroBirdSilhouette(size: 44)
                            Text(viewModel.history.isEmpty ? uiText("还没有上屏记录") : uiText("没有匹配的历史记录"))
                                .font(.qingYu(.section, weight: .medium))
                                .foregroundStyle(QingYuTheme.inkSecondary)
                            Text(viewModel.history.isEmpty
                                ? uiText("在「试写与浮窗」中确认一次候选上屏后，这里会保留原文与润色结果对比。")
                                : uiText("换个词试试，或清除搜索。"))
                                .font(.qingYu(.action))
                                .foregroundStyle(QingYuTheme.inkTertiary)
                        }
                        .frame(maxWidth: .infinity)
                        .padding(48)
                    }
                    Spacer()
                } else {
                    ScrollView {
                        LazyVStack(spacing: 10) {
                            ForEach(filtered) { rec in
                                SectionCard(padding: 14) {
                                    VStack(alignment: .leading, spacing: 8) {
                                        HStack(spacing: 8) {
                                            PillTag(text: rec.activeAppName, foreground: QingYuTheme.accent, background: QingYuTheme.accentSoft, icon: rec.scene.symbolName)
                                                .lineLimit(1)
                                            PillTag(text: rec.selectedStyle.title).fixedSize()
                                            Text(rec.asrEngineLabel)
                                                .font(.qingYu(.caption))
                                                .foregroundStyle(QingYuTheme.inkTertiary)
                                                .lineLimit(1)
                                                .help(rec.asrEngineLabel)
                                            if rec.asrLatencyMs > 0 {
                                                Text("· \(rec.asrLatencyMs) ms")
                                                    .font(.qingYu(.caption))
                                                    .monospacedDigit()
                                                    .foregroundStyle(QingYuTheme.inkTertiary)
                                                    .fixedSize()
                                            }
                                            Spacer()
                                            Text(Self.formatter.string(from: rec.timestamp))
                                                .font(.qingYu(.caption))
                                                .monospacedDigit()
                                                .foregroundStyle(QingYuTheme.inkTertiary)
                                                .fixedSize()
                                            Button(uiText("修订")) { editing = rec }
                                                .font(.qingYu(.note, weight: .medium))
                                                .foregroundStyle(QingYuTheme.accent)
                                                .buttonStyle(.plain)
                                                .fixedSize()
                                            Button(uiText("复制")) { viewModel.copyText(rec.displayText) }
                                                .font(.qingYu(.note, weight: .medium))
                                                .foregroundStyle(QingYuTheme.accent)
                                                .buttonStyle(.plain)
                                                .fixedSize()
                                        }

                                        Text(rec.displayText)
                                            .font(.qingYu(.body, weight: .medium))
                                            .foregroundStyle(QingYuTheme.ink)
                                            .lineSpacing(4)

                                        if rec.revisedText != nil {
                                            Text(uiText("上屏时：\(rec.finalText)"))
                                                .font(.qingYu(.note)).foregroundStyle(QingYuTheme.inkSecondary)
                                        }
                                        if rec.rawText != rec.finalText {
                                            Text(uiText("原文：\(rec.rawText)"))
                                                .font(.qingYu(.note))
                                                .foregroundStyle(QingYuTheme.inkTertiary)
                                                .lineSpacing(3)
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            .pageMargins()
        }
        .sheet(item: $editing, onDismiss: { viewModel.editingHistory = false }) { record in
            HistoryRevisionView(viewModel: viewModel, record: record)
                .onAppear { viewModel.editingHistory = true }
                .onDisappear { viewModel.editingHistory = false }
        }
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
