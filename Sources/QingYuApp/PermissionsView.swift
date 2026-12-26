import SwiftUI
import AppKit
import UniformTypeIdentifiers
import QingYuCore

struct PermissionsView: View {
    @ObservedObject var viewModel: AppViewModel
    @AppStorage("automaticallyCheckForUpdates") private var automaticUpdates = true

    @State private var showsPrivateApps = false

    var body: some View {
        VStack(spacing: 0) {
            PageTitleBar(uiText("权限与隐私"))
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    PartTitle(uiText("权限"))
                    SectionCard(padding: 0) {
                        VStack(spacing: 0) {
                            LineRow(uiText("麦克风"), icon: "mic", note: uiText("只在你开始听写后录音")) {
                                permission(viewModel.micPermission == .authorized, viewModel.micPermission.title,
                                           viewModel.micPermission == .notDetermined ? uiText("请求麦克风权限") : uiText("打开系统设置")) {
                                    if viewModel.micPermission == .notDetermined { viewModel.requestMicrophonePermission() }
                                    else { viewModel.openMicrophoneSettings() }
                                }
                            }
                            .help(uiText("仅在你开始听写后录音。识别成功后删除录音，失败时暂存以便重试。"))
                            SettingRowDivider()
                            LineRow(uiText("辅助功能"), icon: "accessibility", note: uiText("把文字送进别的应用")) {
                                permission(viewModel.accessibilityTrusted, viewModel.accessibilityTrusted ? uiText("已授权") : uiText("未授权"),
                                           uiText("打开系统设置")) { viewModel.requestAccessibilityPermission() }
                            }
                            .help(uiText("在其他应用中自动粘贴文字。未授权时只复制到剪贴板，仍可使用试写区。"))
                        }
                    }

                    PartTitle(uiText("隐私与数据")).padding(.top, 6)
                    SectionCard(padding: 0) {
                        VStack(alignment: .leading, spacing: 0) {
                            FoldRow(uiText("隐私应用"), icon: "hand.raised", count: viewModel.settings.privateAppBundleIDs.count,
                                    note: uiText("只用本机识别，不记历史"), isOpen: showsPrivateApps) { showsPrivateApps.toggle() }
                            if showsPrivateApps {
                                FlowLayout(spacing: 8, lineSpacing: 8) {
                                    ForEach(viewModel.settings.privateAppBundleIDs, id: \.self) { privateAppChip($0) }
                                    Button(uiText("添加应用…")) { addPrivateApp() }
                                }
                                .padding(.leading, FoldRow.inset).padding(.trailing, 16).padding(.bottom, 14)
                            }
                            SettingRowDivider()
                            LineRow(uiText("本机数据"), icon: "folder", note: uiText("词库、设置和历史只存在这台电脑上")) {
                                Button(uiText("打开文件夹")) { NSWorkspace.shared.open(viewModel.store.dataDirectory) }
                            }
                            .help(viewModel.displayedDataDirectory)
                        }
                    }

                    PartTitle(uiText("版本与更新")).padding(.top, 6)
                    SectionCard(padding: 0) {
                        VStack(spacing: 0) {
                            versionRow
                            if !AppViewModel.updatesViaStore {
                                SettingRowDivider()
                                SwitchRow(uiText("自动检查 GitHub 新版本"), icon: "arrow.triangle.2.circlepath", isOn: $automaticUpdates)
                            }
                            SettingRowDivider()
                            LineRow(uiText("喜欢清语？"), icon: "star") {
                                Button(uiText("在 GitHub 加星")) {
                                    if NSWorkspace.shared.open(ProjectInvitation.repository) {
                                        UserDefaults.standard.set(true, forKey: ProjectInvitation.key)
                                    }
                                }
                            }
                        }
                    }
                }
                .pageMargins(top: 12)
            }
        }
        .onAppear { viewModel.refreshPermissions() }
        // Back from System Settings, with the answer.
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in viewModel.refreshPermissions() }
    }

    /// Granted needs no button. Otherwise the way to grant it.
    @ViewBuilder private func permission(_ granted: Bool, _ status: String, _ action: String, _ run: @escaping () -> Void) -> some View {
        HStack(spacing: 12) {
            Label(status, systemImage: granted ? "checkmark.circle.fill" : "exclamationmark.triangle.fill")
                .font(.qingYu(.action, weight: .medium))
                .foregroundStyle(granted ? QingYuTheme.ready : QingYuTheme.warning)
            if !granted { Button(action, action: run) }
        }
        .fixedSize()
    }

    private var versionRow: some View {
        let tag = viewModel.updateNotice?.tag_name
        return LineRow(uiText("清语 \(AppViewModel.displayedVersion)"), icon: "app.badge", note: tag.map { uiText("发现新版本 \($0)") }) {
            HStack(spacing: 8) {
                if AppViewModel.updatesViaStore {
                    Button(uiText("在 App Store 检查更新")) { Task { await viewModel.checkForUpdates(manual: true) } }
                } else {
                    switch viewModel.updateDownloadState {
                    case .downloading(let downloaded, let total):
                        let pct = total > 0 ? min(100, max(0, Int((Double(downloaded) / Double(total) * 100.0).rounded()))) : 0
                        updatePrimaryButton(uiText("更新中 \(pct)%")) { viewModel.showUpdateSheet = true }
                    case .verifying, .installing:
                        updatePrimaryButton(uiText("正在准备安装并重启…")) { viewModel.showUpdateSheet = true }
                    case .readyToInstall:
                        updatePrimaryButton(uiText("立即重启安装")) { viewModel.showUpdateSheet = true }
                    case .idle, .failed:
                        if tag != nil { updatePrimaryButton(uiText("立即更新")) { viewModel.showUpdateSheet = true } }
                        Button(viewModel.checkingForUpdates ? uiText("检查中…") : uiText("检查更新")) {
                            Task { await viewModel.checkForUpdates(manual: true) }
                        }
                        .disabled(viewModel.checkingForUpdates)
                    }
                }
            }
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

    private func updatePrimaryButton(_ title: String, action: @escaping () -> Void) -> some View {
        Button(title, action: action)
            .font(.qingYu(.action, weight: .semibold))
            .foregroundStyle(QingYuTheme.primaryInk)
            .padding(.horizontal, 12)
            .padding(.vertical, 6)
            .background(RoundedRectangle(cornerRadius: 8, style: .continuous).fill(QingYuTheme.primaryFill))
            .buttonStyle(.plain)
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
        "com.mitchellh.ghostty": "Ghostty",
        "com.bitwarden.desktop": "Bitwarden",
        "org.keepassxc.keepassxc": "KeePassXC"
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
