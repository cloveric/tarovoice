import SwiftUI
import QingYuCore

struct ModesView: View {
    @ObservedObject var viewModel: AppViewModel
    @State private var showsExample = false
    private let sampleRaw = "嗯，那个，我们先把Mac上的原型跑通,不对,是先测一下延迟!第一，响应够快。第二，支持中文排版。"

    private enum RepairMode: CaseIterable {
        case off, suggest, auto
        var title: String {
            switch self {
            case .off: return uiText("关")
            case .suggest: return uiText("只提示")
            case .auto: return uiText("自动改")
            }
        }
    }

    private var scene: SceneMode { viewModel.settings.defaultScene }

    var body: some View {
        VStack(spacing: 0) {
            PageTitleBar(uiText("场景与排版"))
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    PartTitle(uiText("排版"))
                    typographyCard

                    PartTitle(uiText("口语整理"), note: uiText("只管本机整理，交给 AI 润色的句子由 AI 处理")).padding(.top, 6)
                    spokenCard

                    exampleCard.padding(.top, 6)
                }
                .pageMargins(top: 12)
            }
        }
    }

    private var sceneNote: String {
        switch scene {
        case .auto: return uiText("跟着当前应用走")
        case .coding: return uiText("保留代码格式，不自动润色")
        default: return scene.subtitle
        }
    }

    private var typographyCard: some View {
        let style = viewModel.settings.punctuationStyle
        return SectionCard(padding: 0) {
            VStack(spacing: 0) {
                LineRow(uiText("使用场景"), icon: "square.grid.2x2", note: sceneNote) {
                    SegmentedPicker(SceneMode.allCases, selection: scene, minWidth: 58, title: { $0.shortTitle }) {
                        viewModel.settings.defaultScene = $0
                        viewModel.persistSettings()
                    }
                }
                SettingRowDivider()
                LineRow(uiText("标点风格"), icon: "text.quote", note: style == .standard ? nil : style.summary) {
                    SegmentedPicker(PunctuationStyle.allCases, selection: style, minWidth: 76, title: { $0.title }) {
                        viewModel.settings.punctuationStyle = $0
                        viewModel.persistSettings()
                    }
                }
                if style != .standard {
                    SettingRowDivider()
                    SwitchRow(uiText("只在聊天时用这种标点"), icon: "bubble.left.and.bubble.right", isOn: setting(\.punctuationChatOnly))
                }
                SettingRowDivider()
                SwitchRow(uiText("中英文之间加空格"), icon: "space", note: uiText("在 Mac 上用 Swift 开发"), isOn: setting(\.autoSpaceCJK))
                SettingRowDivider()
                SwitchRow(uiText("统一成中文标点"), icon: "text.badge.checkmark", note: uiText("网址和数字不变"), isOn: setting(\.normalizePunctuation))
            }
        }
    }

    private var spokenCard: some View {
        SectionCard(padding: 0) {
            VStack(spacing: 0) {
                SwitchRow(uiText("去掉口水词"), icon: "scissors", note: uiText("嗯、啊、那个"), isOn: setting(\.removeFillers))
                SettingRowDivider()
                LineRow(uiText("中途改口"), icon: "arrow.uturn.backward", note: repairNote) {
                    SegmentedPicker(RepairMode.allCases, selection: repairMode, minWidth: 58, title: { $0.title }) { mode in
                        viewModel.settings.applySelfCorrection = mode != .off
                        viewModel.settings.autoApplyHighRiskEdits = mode == .auto
                        viewModel.persistSettings()
                    }
                }
                SettingRowDivider()
                SwitchRow(uiText("自动分点"), icon: "list.number", note: uiText("说「第一、第二」时排成列表"), isOn: setting(\.autoBulletedList))
            }
        }
    }

    /// Runs the real offline formatter, so every switch above shows its effect here.
    private var exampleCard: some View {
        SectionCard(padding: 0) {
            VStack(spacing: 0) {
                FoldRow(uiText("看看效果"), icon: "eye", isOpen: showsExample) { showsExample.toggle() }
                if showsExample {
                    let output = ChineseFormatter.format(rawText: sampleRaw, scene: scene == .auto ? .general : scene,
                                                         settings: viewModel.settings, entries: viewModel.entries)
                    Grid(alignment: .leadingFirstTextBaseline, horizontalSpacing: 12, verticalSpacing: 10) {
                        SampleLine(uiText("原话"), sampleRaw, strong: false)
                        SampleLine(uiText("本机整理"), output.primaryText, strong: true)
                        if output.edits.contains(where: { $0.kind == .selfCorrection && !$0.applied }) {
                            SampleLine(uiText("提示"), uiText("检测到一处改口，可在浮窗的「建议」里确认"), strong: false)
                        }
                    }
                    .padding(.leading, FoldRow.inset).padding(.trailing, 16).padding(.bottom, 16)
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
            }
        }
    }

    private var repairMode: RepairMode {
        guard viewModel.settings.applySelfCorrection else { return .off }
        return viewModel.settings.autoApplyHighRiskEdits ? .auto : .suggest
    }

    private var repairNote: String {
        switch repairMode {
        case .suggest: return uiText("听到「不对，是……」时问你")
        case .auto: return uiText("直接删掉改口前的话，词库里的高风险别名也会自动替换")
        case .off:
            // Settings saved by older versions can still combine these two.
            return viewModel.settings.autoApplyHighRiskEdits ? uiText("不检测改口，词库里的高风险别名仍会自动替换") : ""
        }
    }

    private func setting(_ key: WritableKeyPath<AppSettings, Bool>) -> Binding<Bool> {
        Binding(
            get: { viewModel.settings[keyPath: key] },
            set: { viewModel.settings[keyPath: key] = $0; viewModel.persistSettings() }
        )
    }
}
