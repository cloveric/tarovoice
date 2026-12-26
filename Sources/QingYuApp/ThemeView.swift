import SwiftUI
import QingYuCore

struct ThemeView: View {
    @ObservedObject var viewModel: AppViewModel

    var body: some View {
        VStack(spacing: 0) {
            PageTitleBar(uiText("主题"))
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    PearlGallery(viewModel: viewModel)
                    SectionCard(padding: 0) {
                        LineRow(uiText("深浅外观"), icon: "circle.lefthalf.filled") {
                            SegmentedPicker(AppearanceMode.allCases, selection: viewModel.settings.appearanceMode, minWidth: 76, title: { $0.title }) {
                                viewModel.settings.appearanceMode = $0; viewModel.persistSettings()
                            }
                        }
                    }
                    .padding(.top, 6)
                }
                .pageMargins(top: 12)
            }
        }
    }
}
