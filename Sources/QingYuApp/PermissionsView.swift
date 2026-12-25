import SwiftUI
import AppKit
import UniformTypeIdentifiers
import QingYuCore

struct PermissionsView: View {
    @ObservedObject var viewModel: AppViewModel
    @AppStorage("automaticallyCheckForUpdates") private var automaticUpdates = true

    var body: some View {
        VStack(spacing: 0) {
            PageTitleBar(uiText("权限与隐私")) {
                Button(uiText("刷新状态")) { viewModel.refreshPermissions() }
                    .buttonStyle(.bordered)
            }
            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    PageSubtitle(uiText("录音需要麦克风权限。向其他应用直接上屏还需要辅助功能权限。"))

                    // Permission cards
                    HStack(spacing: 14) {
                        permissionCard(
                            title: uiText("麦克风权限"),
                            status: viewModel.micPermission.title,
                            granted: viewModel.micPermission == .authorized,
                            reason: uiText("仅在你开始听写后录音。识别成功后删除录音，失败时暂存以便重试。"),
                            primaryTitle: viewModel.micPermission == .notDetermined ? uiText("请求麦克风权限") : uiText("打开系统设置"),
                            primaryAction: {
                                if viewModel.micPermission == .notDetermined {
                                    viewModel.requestMicrophonePermission()
                                } else {
                                    viewModel.openMicrophoneSettings()
                                }
                            }
                        )

                        permissionCard(
                            title: uiText("辅助功能权限"),
                            status: viewModel.accessibilityTrusted ? uiText("已授权") : uiText("未授权"),
                            granted: viewModel.accessibilityTrusted,
                            reason: uiText("在其他应用中自动粘贴文字。未授权时只复制到剪贴板，仍可使用试写区。"),
                            primaryTitle: uiText("打开系统设置"),
                            primaryAction: {
                                viewModel.requestAccessibilityPermission()
                            }
                        )
                    }

                    privateAppsCard

                    // Data directory & Version/Update (2 columns, aligned with Windows)
                    HStack(alignment: .top, spacing: 14) {
                        SectionCard {
                            VStack(alignment: .leading, spacing: 8) {
                                Label(uiText("本机数据"), systemImage: "folder.badge.gearshape")
                                    .font(.qingYu(.section, weight: .semibold))
                                Text(dataLocation)
                                    .font(.qingYu(.note))
                                    .foregroundStyle(QingYuTheme.inkSecondary)
                                    .textSelection(.enabled)
                                Text(uiText("清语通过全局快捷键工作，无需在系统设置中添加输入法。"))
                                    .font(.qingYu(.action))
                                    .foregroundStyle(QingYuTheme.inkSecondary)
                                    .lineSpacing(4)
                            }
                            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
                        }
                        .frame(maxWidth: .infinity, maxHeight: .infinity)

                        versionUpdateCard
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                    }
                    .fixedSize(horizontal: false, vertical: true)
                }
                .pageMargins()
            }
        }
        .onAppear { viewModel.refreshPermissions() }
    }

    private var dataLocation: AttributedString {
        let path = viewModel.displayedDataDirectory
        var text = AttributedString(uiText("词库、联想、设置和历史记录保存在\n\(path)"))
        if let range = text.range(of: path) { text[range].font = .qingYu(.note, design: .monospaced) }
        return text
    }

    private var privateAppsCard: some View {
        SectionCard {
            VStack(alignment: .leading, spacing: 12) {
                HStack(alignment: .center, spacing: 12) {
                    VStack(alignment: .leading, spacing: 3) {
                        Text(uiText("隐私应用"))
                            .font(.qingYu(.section, weight: .semibold))
                        Text(uiText("在这些应用里只用本机识别和规则整理，也不记录历史。"))
                            .font(.qingYu(.note))
                            .foregroundStyle(QingYuTheme.inkSecondary)
                    }
                    Spacer()
                    Button(uiText("添加应用…")) { addPrivateApp() }
                        .buttonStyle(.bordered)
                }
                FlowLayout(spacing: 8, lineSpacing: 8) {
                    ForEach(viewModel.settings.privateAppBundleIDs, id: \.self) { privateAppChip($0) }
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private func privateAppChip(_ bundleID: String) -> some View {
        let app = PrivateAppInfo.resolve(bundleID)
        return HStack(spacing: 7) {
            if let icon = app.icon {
                Image(nsImage: icon).resizable().frame(width: 18, height: 18)
            } else {
                Image(systemName: "app.dashed").frame(width: 18, height: 18)
                    .foregroundStyle(QingYuTheme.inkTertiary)
            }
            Text(app.name)
                .font(.qingYu(.action, weight: .medium))
                .foregroundStyle(QingYuTheme.ink)
                .lineLimit(1)
            Button {
                viewModel.settings.privateAppBundleIDs.removeAll { $0 == bundleID }
                viewModel.persistSettings()
            } label: {
                Image(systemName: "xmark")
                    .font(.system(size: 10, weight: .semibold))
                    .foregroundStyle(QingYuTheme.inkTertiary)
                    .frame(width: 18, height: 18)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(uiText("移除 \(app.name)"))
        }
        .padding(.leading, 9)
        .padding(.trailing, 5)
        .padding(.vertical, 5)
        .background(RoundedRectangle(cornerRadius: 9, style: .continuous).fill(QingYuTheme.surfaceSubtle))
        .overlay(RoundedRectangle(cornerRadius: 9, style: .continuous).strokeBorder(QingYuTheme.border, lineWidth: 1))
        .help(bundleID)
    }

    private func addPrivateApp() {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.application]
        panel.directoryURL = URL(fileURLWithPath: "/Applications", isDirectory: true)
        guard panel.runModal() == .OK, let url = panel.url,
              let bundleID = Bundle(url: url)?.bundleIdentifier else { return }
        guard !viewModel.pipeline.isPrivateApp(bundleID: bundleID) else {
            viewModel.showBanner(uiText("已在列表中"))
            return
        }
        viewModel.settings.privateAppBundleIDs.append(bundleID)
        viewModel.persistSettings()
    }

    private var versionUpdateCard: some View {
        let availableTag = viewModel.updateNotice?.tag_name
        let versionPill = availableTag.map { "\(AppViewModel.displayedVersion) → \($0)" } ?? AppViewModel.displayedVersion
        return SectionCard {
            VStack(alignment: .leading, spacing: 10) {
                HStack {
                    Text(uiText("版本与更新"))
                        .font(.qingYu(.section, weight: .semibold))
                    Spacer()
                    PillTag(
                        text: versionPill,
                        foreground: QingYuTheme.accent,
                        background: QingYuTheme.accentSoft
                    )
                }

                Button {
                    if NSWorkspace.shared.open(ProjectInvitation.repository) {
                        UserDefaults.standard.set(true, forKey: ProjectInvitation.key)
                    }
                } label: {
                    Label(uiText("在 GitHub 加星"), systemImage: "star")
                        .font(.qingYu(.action, weight: .medium))
                        .foregroundStyle(QingYuTheme.accent)
                }
                .buttonStyle(.plain)

                if AppViewModel.updatesViaStore {
                    Text(uiText("通过 App Store 获取更新。"))
                        .font(.qingYu(.action))
                        .foregroundStyle(QingYuTheme.inkSecondary)
                    Button(uiText("在 App Store 检查更新")) {
                        Task { await viewModel.checkForUpdates(manual: true) }
                    }
                    .buttonStyle(.bordered)
                } else {
                    Toggle(uiText("自动检查 GitHub 新版本"), isOn: $automaticUpdates)
                        .font(.qingYu(.action))
                    if let tag = availableTag {
                        Text(uiText("发现新版本 \(tag)"))
                            .font(.qingYu(.note, weight: .medium))
                            .foregroundStyle(QingYuTheme.accent)
                    } else {
                        Text(uiText("从 GitHub Releases 检查并下载校验后的新版安装包。"))
                            .font(.qingYu(.note))
                            .foregroundStyle(QingYuTheme.inkTertiary)
                    }
                    Spacer(minLength: 2)
                    HStack(spacing: 8) {
                        switch viewModel.updateDownloadState {
                        case .downloading(let downloaded, let total):
                            let pct = total > 0 ? min(100, max(0, Int((Double(downloaded) / Double(total) * 100.0).rounded()))) : 0
                            updatePrimaryButton(uiText("更新中 \(pct)%")) {
                                viewModel.showUpdateSheet = true
                            }
                        case .verifying, .installing:
                            updatePrimaryButton(uiText("正在准备安装并重启…")) {
                                viewModel.showUpdateSheet = true
                            }
                        case .readyToInstall:
                            updatePrimaryButton(uiText("立即重启安装")) {
                                viewModel.showUpdateSheet = true
                            }
                        case .idle, .failed:
                            if availableTag != nil {
                                updatePrimaryButton(uiText("立即更新")) {
                                    viewModel.showUpdateSheet = true
                                }
                            }
                            Button(viewModel.checkingForUpdates ? uiText("检查中…") : uiText("检查更新")) {
                                Task { await viewModel.checkForUpdates(manual: true) }
                            }
                            .font(.qingYu(.action, weight: .medium))
                            .foregroundStyle(QingYuTheme.ink)
                            .padding(.horizontal, 12)
                            .padding(.vertical, 6)
                            .background(RoundedRectangle(cornerRadius: 8, style: .continuous).fill(QingYuTheme.surfaceSubtle))
                            .overlay(RoundedRectangle(cornerRadius: 8, style: .continuous).strokeBorder(QingYuTheme.border, lineWidth: 1))
                            .buttonStyle(.plain)
                            .disabled(viewModel.checkingForUpdates)
                        }
                    }
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        }
    }

    private func updatePrimaryButton(_ title: String, action: @escaping () -> Void) -> some View {
        Button(title, action: action)
            .font(.qingYu(.action, weight: .semibold))
            .foregroundStyle(QingYuTheme.primaryInk)
            .padding(.horizontal, 12)
            .padding(.vertical, 6)
            .background(RoundedRectangle(cornerRadius: 8, style: .continuous).fill(QingYuTheme.primaryFill))
            .buttonStyle(.plain)
    }

    private func permissionCard(
        title: String,
        status: String,
        granted: Bool,
        reason: String,
        primaryTitle: String,
        primaryAction: @escaping () -> Void
    ) -> some View {
        SectionCard {
            VStack(alignment: .leading, spacing: 10) {
                HStack {
                    Text(title)
                        .font(.qingYu(.section, weight: .semibold))
                    Spacer()
                    PillTag(
                        text: status,
                        foreground: granted ? QingYuTheme.success : QingYuTheme.warning,
                        background: granted ? QingYuTheme.successSoft : QingYuTheme.warningSoft,
                        icon: granted ? "checkmark.circle.fill" : "exclamationmark.circle"
                    )
                }
                Text(reason)
                    .font(.qingYu(.action))
                    .foregroundStyle(QingYuTheme.inkSecondary)
                    .lineSpacing(4)
                Spacer(minLength: 4)
                Button(primaryTitle, action: primaryAction)
                    .font(.qingYu(.action, weight: .semibold))
                    .foregroundStyle(granted ? QingYuTheme.ink : QingYuTheme.primaryInk)
                    .padding(.horizontal, 12)
                    .padding(.vertical, 6)
                    .background(RoundedRectangle(cornerRadius: 8, style: .continuous).fill(QingYuTheme.primary(!granted, else: QingYuTheme.surfaceSubtle)))
                    .buttonStyle(.plain)
            }
        }
        .frame(maxWidth: .infinity)
    }
}

/// Shows a private app by name instead of its bundle ID. Apps that are not installed fall back to known names.
private struct PrivateAppInfo {
    let name: String
    let icon: NSImage?

    private static let knownNames = [
        "com.agilebits.onepassword7": "1Password 7",
        "com.1password.1password": "1Password",
        "com.googlecode.iterm2": "iTerm2",
        "com.mitchellh.ghostty": "Ghostty"
    ]

    @MainActor static func resolve(_ bundleID: String) -> PrivateAppInfo {
        guard let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: bundleID) else {
            return PrivateAppInfo(name: knownNames[bundleID.lowercased()] ?? bundleID, icon: nil)
        }
        let name = FileManager.default.displayName(atPath: url.path)
        return PrivateAppInfo(
            name: name.hasSuffix(".app") ? String(name.dropLast(4)) : name,
            icon: NSWorkspace.shared.icon(forFile: url.path)
        )
    }
}
