import QingYuCore
import SwiftUI

/// The name of a group of settings, above its card. What belongs to the whole group stands at the end of the line.
struct PartTitle<Trailing: View>: View {
    private let title: String
    private let note: String?
    private let icon: String?
    private let trailing: Trailing

    init(_ title: String, note: String? = nil, icon: String? = nil, @ViewBuilder trailing: () -> Trailing = { EmptyView() }) {
        (self.title, self.note, self.icon) = (title, note, icon)
        self.trailing = trailing()
    }

    var body: some View {
        HStack(spacing: 8) {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                if let icon { Image(systemName: icon).font(.qingYu(.action, weight: .medium)).foregroundStyle(QingYuTheme.accent) }
                Text(title).font(.qingYu(.section, weight: .semibold)).foregroundStyle(icon == nil ? QingYuTheme.ink : QingYuTheme.accent)
                    .accessibilityAddTraits(.isHeader)
                if let note { Text(note).font(.qingYu(.note)).foregroundStyle(QingYuTheme.inkTertiary).lineLimit(1) }
            }
            Spacer(minLength: 8)
            trailing
        }
        .frame(minHeight: 24)
        .padding(.horizontal, 2).padding(.bottom, -4)
    }
}

/// One setting is one line: a symbol, its name, a few words if the name is not enough, and the control at the end.
/// The words go below the name where the line is too short for them.
struct LineRow<Control: View>: View {
    let title: String
    let icon: String
    let note: String?
    let control: Control

    init(_ title: String, icon: String, note: String? = nil, @ViewBuilder control: () -> Control) {
        (self.title, self.icon, self.note) = (title, icon, note)
        self.control = control()
    }

    var body: some View {
        HStack(spacing: 11) {
            Image(systemName: icon).font(.qingYu(.action)).foregroundStyle(QingYuTheme.inkTertiary).frame(width: 20)
            if let note, !note.isEmpty {
                ViewThatFits(in: .horizontal) {
                    HStack(alignment: .firstTextBaseline, spacing: 15) {
                        name.fixedSize()
                        words(note).fixedSize()
                    }
                    VStack(alignment: .leading, spacing: 2) {
                        name
                        words(note).fixedSize(horizontal: false, vertical: true)
                    }
                    .padding(.vertical, 3)
                }
            } else {
                name
            }
            Spacer(minLength: 8)
            control
        }
        .padding(.horizontal, 16).padding(.vertical, 6)
        .frame(minHeight: 48)
    }

    private var name: some View {
        Text(title).font(.qingYu(.body, weight: .semibold)).foregroundStyle(QingYuTheme.ink)
    }

    private func words(_ text: String) -> some View {
        Text(text).font(.qingYu(.note)).foregroundStyle(QingYuTheme.inkTertiary)
    }
}

/// One line for what is folded away under it: its name and how much there is.
struct FoldRow: View {
    /// Where the name begins. What is under it begins there as well.
    static let inset: CGFloat = 47

    let title: String
    let icon: String
    let count: Int?
    let note: String?
    let isOpen: Bool
    let toggle: () -> Void

    init(_ title: String, icon: String, count: Int? = nil, note: String? = nil, isOpen: Bool, toggle: @escaping () -> Void) {
        (self.title, self.icon, self.count, self.note, self.isOpen, self.toggle) = (title, icon, count, note, isOpen, toggle)
    }

    var body: some View {
        Button(action: toggle) {
            HStack(spacing: 11) {
                Image(systemName: icon).font(.qingYu(.action)).foregroundStyle(QingYuTheme.inkTertiary).frame(width: 20)
                HStack(alignment: .firstTextBaseline, spacing: 15) {
                    HStack(alignment: .firstTextBaseline, spacing: 9) {
                        Text(title).font(.qingYu(.body, weight: .semibold)).foregroundStyle(QingYuTheme.ink).fixedSize()
                        if let count { Text("\(count)").font(.qingYu(.note)).monospacedDigit().foregroundStyle(QingYuTheme.inkTertiary).fixedSize() }
                    }
                    if let note { Text(note).font(.qingYu(.note)).foregroundStyle(QingYuTheme.inkTertiary).lineLimit(1) }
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

/// Where to look something up on a page.
struct SearchField: View {
    let prompt: String
    @Binding var text: String
    var focus: FocusState<Bool>.Binding
    var submit: () -> Void = {}

    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: "magnifyingglass").font(.qingYu(.action)).foregroundStyle(QingYuTheme.inkTertiary)
            TextField(prompt, text: $text)
                .textFieldStyle(.plain).font(.qingYu(.action)).focused(focus).onSubmit(submit)
            if !text.isEmpty {
                Button { text = "" } label: {
                    Image(systemName: "xmark.circle.fill").foregroundStyle(QingYuTheme.inkTertiary)
                }
                .buttonStyle(.plain).help(uiText("清除")).accessibilityLabel(uiText("清除搜索词"))
            }
        }
        .padding(.horizontal, 11).frame(height: 32)
        .background(QingYuTheme.ink.opacity(0.055), in: RoundedRectangle(cornerRadius: 9, style: .continuous))
        .overlay { if focus.wrappedValue { RoundedRectangle(cornerRadius: 9, style: .continuous).strokeBorder(QingYuTheme.accent, lineWidth: 1) } }
    }
}

/// A line with a switch.
struct SwitchRow: View {
    let title: String
    let icon: String
    let note: String?
    @Binding var isOn: Bool

    init(_ title: String, icon: String, note: String? = nil, isOn: Binding<Bool>) {
        (self.title, self.icon, self.note) = (title, icon, note)
        _isOn = isOn
    }

    var body: some View {
        LineRow(title, icon: icon, note: note) {
            Toggle("", isOn: $isOn)
                .labelsHidden().toggleStyle(QingYuSwitch()).controlSize(.small)
                .accessibilityLabel(title)
        }
    }
}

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

struct SettingRowDivider: View {
    var body: some View {
        Divider().overlay(QingYuTheme.border).padding(.horizontal, 16)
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
