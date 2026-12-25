import SwiftUI
import AppKit
import QingYuCore

/// Derive eligibility locally from existing dates. No separate usage log.
struct ProjectInvitation: View {
    static let key = "githubInvitationShown"
    static let repository = URL(string: "https://github.com/cloveric/tarovoice")!
    let history: [HistoryRecord]
    @Environment(\.controlActiveState) private var activeState
    @AppStorage(Self.key) private var shown = false
    @State private var visible = false

    static func eligible(_ history: [HistoryRecord]) -> Bool {
        var days = Set<Date>()
        var count = 0
        let calendar = Calendar.current
        for record in history where record.engineLocation != .simulated {
            count += 1
            days.insert(calendar.startOfDay(for: record.timestamp))
            if count >= 10 && days.count >= 3 { return true }
        }
        return false
    }

    var body: some View {
        ZStack {
            if visible && activeState == .key {
                ProjectInvitationBanner(
                    open: { NSWorkspace.shared.open(Self.repository); visible = false },
                    dismiss: { visible = false })
            }
        }
        .task(id: activeState == .key) {
            guard activeState == .key, !shown, Self.eligible(history) else { return }
            var wait: TimeInterval = 30
            while wait > 0 {
                do { try await Task.sleep(for: .seconds(wait)) } catch { return }
                guard !Task.isCancelled, !shown, NSApp.isActive, NSApp.keyWindow?.isMainWindow == true,
                      NSApp.modalWindow == nil, NSApp.keyWindow?.attachedSheet == nil else { return }
                let idle = [CGEventType.keyDown, .leftMouseDown, .rightMouseDown, .scrollWheel].map {
                    CGEventSource.secondsSinceLastEventType(.combinedSessionState, eventType: $0)
                }.min() ?? 0
                wait = 30 - idle
            }
            shown = true
            visible = true
            try? await Task.sleep(for: .seconds(20))
            visible = false
        }
    }
}

struct ProjectInvitationBanner: View {
    let open: () -> Void
    let dismiss: () -> Void

    var body: some View {
        HStack(spacing: 14) {
            Image(systemName: "star.fill")
                .font(.system(size: 20)).foregroundStyle(QingYuTheme.birdFlame)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 3) {
                Text(uiText("喜欢清语吗？"))
                    .font(.qingYu(.action, weight: .semibold)).foregroundStyle(QingYuTheme.ink)
                Text(uiText("在 GitHub 上给项目加颗星，帮更多人发现它。"))
                    .font(.qingYu(.note)).foregroundStyle(QingYuTheme.inkSecondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            Button(action: open) {
                Text(uiText("在 GitHub 加星"))
                    .font(.qingYu(.action, weight: .semibold))
                    .foregroundStyle(QingYuTheme.primaryInk)
                    .padding(.horizontal, 12).padding(.vertical, 7)
                    .background(RoundedRectangle(cornerRadius: 8).fill(QingYuTheme.primaryFill))
            }
            .buttonStyle(.plain)
            .fixedSize()
            Button(uiText("不再提醒"), action: dismiss)
                .buttonStyle(.plain).foregroundStyle(QingYuTheme.inkSecondary)
                .keyboardShortcut(.cancelAction)
        }
        .font(.qingYu(.action, weight: .medium))
        .padding(.horizontal, 18).padding(.vertical, 12)
        .background(RoundedRectangle(cornerRadius: 14).fill(QingYuTheme.surface))
        .overlay(RoundedRectangle(cornerRadius: 14).strokeBorder(QingYuTheme.border))
        .shadow(color: Color.black.opacity(0.13), radius: 12, y: 4)
    }
}
