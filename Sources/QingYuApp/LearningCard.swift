import SwiftUI
import QingYuCore

/// Keep optional suggestions out of the normal learning flow.
struct LearningCard: View {
    @ObservedObject var viewModel: AppViewModel
    @State private var reviewing = false

    private var recent: [LearnedCorrection] {
        Array(viewModel.store.learned.filter { $0.state == .learned }.prefix(6))
    }

    var body: some View {
        SectionCard(padding: 0) {
            VStack(alignment: .leading, spacing: 0) {
                row(uiText("我改过的词自动记住"), "wand.and.stars", uiText("上屏后留意约一分钟，密码框和隐私应用不读"), \.learnFromEdits)
                    .help(uiText("上屏后留意约一分钟。开着 AI 润色时，只把改动的词发给它判断要不要记。密码框和隐私应用不读。"))
                if !recent.isEmpty { lately }
                SettingRowDivider()
                row(uiText("读音很像的词直接改对"), "waveform", uiText("对照词库，每处都能撤销"), \.fixSoundAlikes)
                    .help(uiText("对照词库里的词，每处都能撤销。听成常见词的，开着 AI 润色时由它看整句判断。"))
                if viewModel.settings.fixSoundAlikes {
                    SettingRowDivider()
                    row(uiText("参考当前窗口"), "text.viewfinder", uiText("在本机对照前文，区分人名和术语"), \.useWindowContext)
                        .help(uiText("在本机对照前文和可见文字，区分词库里的人名和术语。"))
                }
                SettingRowDivider()
                row(uiText("模糊音匹配"), "arrow.left.arrow.right", uiText("z 和 zh、in 和 ing、n 和 l 算同一个音"), \.enableFuzzyPinyin)
                SettingRowDivider()
                row(uiText("中文联想与续写"), "text.append", uiText("只在确认浮窗里出现"), \.enableAssociations)
                SettingRowDivider()
                row(uiText("同音纠错建议"), "text.bubble", uiText("只在确认浮窗里出现"), \.enableHomophoneHints)
                SettingRowDivider()
                row(uiText("选过的同音建议记进词库"), "text.badge.plus", uiText("下次直接写对"), \.learnChosenHomophones)
                if !viewModel.doubts.isEmpty {
                    SettingRowDivider()
                    FoldRow(uiText("其他纠错建议（可选）"), icon: "list.bullet", count: viewModel.doubts.count, isOpen: reviewing) {
                        reviewing.toggle()
                    }
                    if reviewing {
                        ForEach(viewModel.doubts) { doubt in
                            SettingRowDivider()
                            doubtRow(doubt)
                        }
                    }
                }
            }
        }
    }

    private func row(_ title: String, _ icon: String, _ note: String, _ key: WritableKeyPath<AppSettings, Bool>) -> some View {
        SwitchRow(title, icon: icon, note: note, isOn: Binding(
            get: { viewModel.settings[keyPath: key] },
            set: { viewModel.settings[keyPath: key] = $0; viewModel.persistSettings() }
        ))
    }

    /// Belongs to the line above it, so nothing divides them. As many as one line holds, the latest first.
    private var lately: some View {
        ViewThatFits(in: .horizontal) {
            ForEach((1...recent.count).reversed(), id: \.self) { count in
                HStack(spacing: 6) {
                    Text(uiText("最近记住")).font(.qingYu(.note)).foregroundStyle(QingYuTheme.inkTertiary).fixedSize().padding(.trailing, 3)
                    ForEach(recent.prefix(count)) { learnedChip($0).fixedSize() }
                }
            }
        }
        .padding(.leading, FoldRow.inset).padding(.trailing, 16)
        .padding(.top, -4).padding(.bottom, 11)
    }

    private func pair(_ from: String, _ to: String) -> some View {
        HStack(spacing: 5) {
            Text(verbatim: from).foregroundStyle(QingYuTheme.inkSecondary)
            Image(systemName: "arrow.right").font(.qingYu(.caption)).foregroundStyle(QingYuTheme.inkTertiary)
            Text(verbatim: to).fontWeight(.semibold).foregroundStyle(QingYuTheme.ink)
        }
        .font(.qingYu(.action))
        .lineLimit(1)
    }

    private func learnedChip(_ item: LearnedCorrection) -> some View {
        HStack(spacing: 2) {
            pair(item.from, item.to)
            Button { viewModel.undoLearned(item) } label: {
                Image(systemName: "xmark")
                    .font(.system(size: 9, weight: .semibold))
                    .foregroundStyle(QingYuTheme.inkTertiary)
                    .frame(width: 22, height: 22)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .help(uiText("撤销，以后也不再学"))
            .accessibilityLabel(uiText("撤销「\(item.from) → \(item.to)」"))
        }
        .padding(.leading, 10)
        .padding(.trailing, 2)
        .background(Capsule().fill(QingYuTheme.accentSoft))
    }

    private func doubtRow(_ doubt: LexiconDoubt) -> some View {
        HStack(spacing: 11) {
            Image(systemName: "questionmark.circle").font(.qingYu(.action)).foregroundStyle(QingYuTheme.warning).frame(width: 20)
            switch doubt.kind {
            case .misheard(let from, let to):
                Text(uiText("是不是听错了？")).font(.qingYu(.action)).foregroundStyle(QingYuTheme.inkSecondary)
                pair(from, to)
                if doubt.count > 1 {
                    Text(uiText("出现 \(doubt.count) 次")).font(.qingYu(.caption)).foregroundStyle(QingYuTheme.inkTertiary)
                }
                Spacer(minLength: 8)
                action(uiText("是，以后都改"), strong: true) { viewModel.resolve(doubt, accept: true) }
                action(uiText("不用改")) { viewModel.resolve(doubt, accept: false) }
            case .oddRule(let from, let to):
                Text(uiText("这条规则像是学错了")).font(.qingYu(.action)).foregroundStyle(QingYuTheme.inkSecondary)
                pair(from, to)
                Spacer(minLength: 8)
                action(uiText("删掉"), strong: true) { viewModel.resolve(doubt, accept: true) }
                action(uiText("保留")) { viewModel.resolve(doubt, accept: false) }
            }
        }
        .padding(.horizontal, 16)
        .frame(minHeight: 48)
    }

    private func action(_ title: String, strong: Bool = false, _ run: @escaping () -> Void) -> some View {
        Button(action: run) {
            Text(title)
                .font(.qingYu(.action, weight: strong ? .semibold : .medium))
                .foregroundStyle(strong ? QingYuTheme.accent : QingYuTheme.inkSecondary)
                .padding(.horizontal, 10)
                .padding(.vertical, 4)
                .background(Capsule().fill(strong ? QingYuTheme.accentSoft : .clear))
                .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .fixedSize()
    }
}
