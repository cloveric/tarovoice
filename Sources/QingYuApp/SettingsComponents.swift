import QingYuCore
import SwiftUI

/// One setting: name and a short note on the left, its control on the right.
struct SettingRow<Control: View>: View {
    let title: String
    let subtitle: String
    @ViewBuilder let control: () -> Control

    init(_ title: String, _ subtitle: String, @ViewBuilder control: @escaping () -> Control) {
        self.title = title
        self.subtitle = subtitle
        self.control = control
    }

    var body: some View {
        HStack(alignment: .center, spacing: 16) {
            VStack(alignment: .leading, spacing: 3) {
                Text(title)
                    .font(.qingYu(.body, weight: .semibold))
                    .foregroundStyle(QingYuTheme.ink)
                Text(subtitle)
                    .font(.qingYu(.caption))
                    .foregroundStyle(QingYuTheme.inkTertiary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            control()
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 12)
    }
}

/// One line for what is folded away under it: its name, how much there is, and a few things from it.
struct FoldRow: View {
    /// Where the name begins. What is under it begins there as well.
    static let inset: CGFloat = 47

    let title: String
    let icon: String
    var count: Int?
    var sample: [String]
    let isOpen: Bool
    let toggle: () -> Void

    init(_ title: String, icon: String, count: Int? = nil, sample: [String] = [], isOpen: Bool, toggle: @escaping () -> Void) {
        (self.title, self.icon, self.count, self.sample, self.isOpen, self.toggle) = (title, icon, count, sample, isOpen, toggle)
    }

    var body: some View {
        Button(action: toggle) {
            HStack(spacing: 11) {
                Image(systemName: icon).font(.qingYu(.action)).foregroundStyle(QingYuTheme.inkTertiary).frame(width: 20)
                HStack(alignment: .firstTextBaseline, spacing: 9) {
                    Text(title).font(.qingYu(.body, weight: .semibold)).foregroundStyle(QingYuTheme.ink).fixedSize()
                    if let count { Text("\(count)").font(.qingYu(.caption)).monospacedDigit().foregroundStyle(QingYuTheme.inkTertiary).fixedSize() }
                    if !isOpen {
                        Text(verbatim: sample.joined(separator: "  ·  ")).font(.qingYu(.note)).foregroundStyle(QingYuTheme.inkTertiary)
                            .lineLimit(1).padding(.leading, 6)
                    }
                }
                Spacer(minLength: 8)
                Image(systemName: "chevron.right").font(.system(size: 11, weight: .semibold)).foregroundStyle(QingYuTheme.inkTertiary)
                    .rotationEffect(.degrees(isOpen ? 90 : 0))
            }
            .padding(.horizontal, 16)
            .frame(minHeight: 48)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(isOpen ? uiText("收起\(title)") : uiText("展开\(title)"))
        .accessibilityValue(count.map(String.init) ?? "")
    }
}

/// A switch laid out like a `FoldRow`, so that both make one list.
struct SwitchRow: View {
    let title: String
    let icon: String
    let note: String
    @Binding var isOn: Bool

    init(_ title: String, icon: String, note: String, isOn: Binding<Bool>) {
        (self.title, self.icon, self.note) = (title, icon, note)
        _isOn = isOn
    }

    var body: some View {
        HStack(spacing: 11) {
            Image(systemName: icon).font(.qingYu(.action)).foregroundStyle(QingYuTheme.inkTertiary).frame(width: 20)
            HStack(alignment: .firstTextBaseline, spacing: 15) {
                Text(title).font(.qingYu(.body, weight: .semibold)).foregroundStyle(QingYuTheme.ink).fixedSize()
                Text(note).font(.qingYu(.note)).foregroundStyle(QingYuTheme.inkTertiary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            Spacer(minLength: 8)
            Toggle("", isOn: $isOn)
                .labelsHidden().toggleStyle(QingYuSwitch()).controlSize(.small)
                .accessibilityLabel(title)
        }
        .padding(.horizontal, 16).padding(.vertical, 6)
        .frame(minHeight: 48)
    }
}

struct SettingRowDivider: View {
    var body: some View {
        Divider().overlay(QingYuTheme.border).padding(.horizontal, 16)
    }
}

struct SettingSwitch: View {
    let title: String
    let subtitle: String
    @Binding var isOn: Bool

    init(_ title: String, _ subtitle: String, isOn: Binding<Bool>) {
        self.title = title
        self.subtitle = subtitle
        _isOn = isOn
    }

    var body: some View {
        SettingRow(title, subtitle) {
            Toggle("", isOn: $isOn)
                .labelsHidden()
                .toggleStyle(QingYuSwitch())
                .accessibilityLabel(title)
        }
    }
}

struct SegmentedPicker<Item: Hashable>: View {
    let items: [Item]
    let selection: Item
    let minWidth: CGFloat
    let title: (Item) -> String
    var icon: ((Item) -> String)?
    let onSelect: (Item) -> Void

    init(_ items: [Item], selection: Item, minWidth: CGFloat, title: @escaping (Item) -> String,
         icon: ((Item) -> String)? = nil, onSelect: @escaping (Item) -> Void) {
        self.items = items
        self.selection = selection
        self.minWidth = minWidth
        self.title = title
        self.icon = icon
        self.onSelect = onSelect
    }

    var body: some View {
        HStack(spacing: 2) {
            ForEach(items, id: \.self) { item in
                let selected = item == selection
                Button { onSelect(item) } label: {
                    HStack(spacing: 6) {
                        if let icon { Image(systemName: icon(item)) }
                        Text(title(item)).lineLimit(1)
                    }
                    .font(.qingYu(.action, weight: selected ? .semibold : .medium))
                    .foregroundStyle(selected ? QingYuTheme.ink : QingYuTheme.inkSecondary)
                    .padding(.horizontal, 12)
                    .frame(minWidth: minWidth, minHeight: 28)
                    .background {
                        if selected, QingYuTheme.isPearl { PorcelainGround(shape: RoundedRectangle(cornerRadius: 7, style: .continuous)) }
                        else {
                            RoundedRectangle(cornerRadius: 7, style: .continuous)
                                .fill(selected ? QingYuTheme.surface : Color.clear)
                                .shadow(color: selected ? Color.black.opacity(0.10) : .clear, radius: 1.5, y: 1)
                        }
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(selected ? .isSelected : [])
            }
        }
        .padding(3)
        .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(QingYuTheme.isPearl ? QingYuTheme.ink.opacity(0.055) : QingYuTheme.accentSoft))
        .fixedSize()
    }
}

/// A labelled line inside a before/after example. Use inside a `Grid`, so the labels share one column.
struct SampleLine: View {
    let label: String
    let text: String
    let strong: Bool

    init(_ label: String, _ text: String, strong: Bool) {
        self.label = label
        self.text = text
        self.strong = strong
    }

    var body: some View {
        GridRow {
            Text(label)
                .font(.qingYu(.caption))
                .foregroundStyle(QingYuTheme.inkTertiary)
                .fixedSize()
                .frame(minWidth: 62, alignment: .leading)
            Text(text)
                .font(.qingYu(.action, weight: strong ? .semibold : .regular))
                .foregroundStyle(strong ? QingYuTheme.ink : QingYuTheme.inkSecondary)
                .lineSpacing(3)
                .fixedSize(horizontal: false, vertical: true)
        }
    }
}

/// The pinned top row of a page, level with the window buttons in the sidebar. The rest scrolls below it.
struct PageTitleBar<Actions: View>: View {
    private let title: String
    private let actions: Actions

    init(_ title: String, @ViewBuilder actions: () -> Actions = { EmptyView() }) {
        self.title = title
        self.actions = actions()
    }

    var body: some View {
        HStack(spacing: 8) {
            Text(title)
                .font(.qingYu(.title, weight: QingYuTheme.isPearl ? .regular : .bold))
                .foregroundStyle(QingYuTheme.ink)
                .lineLimit(1)
            Spacer(minLength: 16)
            actions
        }
        .frame(height: 40)
        .padding(.top, MainWindowChrome.barHeight - 46)
        .padding(.horizontal, 24)
        .background(WindowDragArea())
    }
}

/// What a page is for, as the first line below its title.
struct PageSubtitle: View {
    private let text: String

    init(_ text: String) { self.text = text }

    var body: some View {
        Text(text)
            .font(.qingYu(.body))
            .foregroundStyle(QingYuTheme.inkSecondary)
            .fixedSize(horizontal: false, vertical: true)
    }
}

extension View {
    /// Margins of everything below a `PageTitleBar`.
    func pageMargins(top: CGFloat = 0) -> some View {
        padding(EdgeInsets(top: top, leading: 24, bottom: 24, trailing: 24))
    }
}
