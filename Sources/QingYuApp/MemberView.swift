import CoreImage.CIFilterBuiltins
import SwiftUI
import QingYuCore

/// The owner's account: signing in with the phone, what is shared, and the devices. Nothing is sold here.
struct MemberView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var member: MemberAccount
    @Environment(\.locale) private var locale

    var body: some View {
        VStack(spacing: 0) {
            PageTitleBar(uiText("会员与同步")) {
                if member.phase == .signedIn {
                    Button(member.syncing ? uiText("正在同步…") : uiText("立即同步")) { Task { await member.refresh() } }
                        .buttonStyle(.bordered)
                        .disabled(member.syncing)
                }
            }
            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    PageSubtitle(uiText("手机和电脑用同一份词库，在一台设备上复制，到另一台就能粘贴。"))
                    if let text = problemText { notice(text, icon: "exclamationmark.triangle.fill") }
                    switch member.phase {
                    case .signedOut: signedOut
                    case .pairing(let code, let link): pairing(code, link)
                    case .signedIn: signedIn
                    }
                }
                .pageMargins()
            }
        }
    }

    private var problemText: String? {
        switch member.problem {
        case nil: nil
        case .offline where member.phase == .signedOut: uiText("现在连不上同步服务，请稍后再登录。")
        case .offline: uiText("现在连不上同步服务，连上后会自动继续。听写和本机词库不受影响。")
        case .outdated: uiText("这次登录没有通过安全校验，请重新登录。如果一直这样，请更新手机版和电脑版。")
        case .signedOutElsewhere: uiText("这台电脑已被移出账号。词库仍在本机，需要同步请重新登录。")
        case .noKeychain: uiText("读不到 macOS 钥匙串里的登录信息，请重新登录。")
        case .unreadable: uiText("本机词库文件读不出来，已暂停同步，避免影响其他设备。")
        case .notSaved: uiText("同步来的词没能写入磁盘，请检查剩余空间。")
        case .other(let detail): uiText("同步遇到问题：\(detail)")
        }
    }

    private func notice(_ text: String, icon: String) -> some View {
        HStack(alignment: .top, spacing: 10) {
            Image(systemName: icon).foregroundStyle(QingYuTheme.warning)
            Text(text).font(.qingYu(.action)).foregroundStyle(QingYuTheme.ink).fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 14).padding(.vertical, 11)
        .background(RoundedRectangle(cornerRadius: 12, style: .continuous).fill(QingYuTheme.warningSoft))
    }

    private func mainButton(_ title: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(title)
                .font(.qingYu(.body, weight: .semibold))
                .foregroundStyle(QingYuTheme.accentButtonFg)
                .padding(.horizontal, 20)
                .frame(minWidth: 84, minHeight: 36)
                .background(QingYuTheme.accentButtonBg, in: RoundedRectangle(cornerRadius: 10, style: .continuous))
        }
        .buttonStyle(.plain)
    }

    // MARK: Signed out

    private var signedOut: some View {
        SectionCard(padding: 24) {
            VStack(alignment: .leading, spacing: 22) {
                HStack(alignment: .center, spacing: 20) {
                    VStack(alignment: .leading, spacing: 6) {
                        Text(uiText("用手机登录这台电脑")).font(.qingYu(.title, weight: .semibold)).foregroundStyle(QingYuTheme.ink)
                        Text(uiText("会员在手机版清语里开通，电脑登录后自动继承，不用再买。"))
                            .font(.qingYu(.body)).foregroundStyle(QingYuTheme.inkSecondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    Spacer(minLength: 0)
                    mainButton(uiText("登录")) { member.signIn() }
                }
                Divider().overlay(QingYuTheme.border)
                VStack(alignment: .leading, spacing: 16) {
                    benefit("books.vertical", uiText("词库和联想"), uiText("在哪台设备上教过的词，其他设备都会。"))
                    benefit("doc.on.clipboard", uiText("剪贴板"), uiText("手机上复制，电脑上直接粘贴，反过来也一样。由你决定开不开。"))
                    benefit("lock", uiText("只有你的设备能看"), uiText("内容先在本机加密再上传，服务器读不出来。"))
                }
                Text(uiText("不登录也能正常使用：听写、润色、本机词库都不受影响。"))
                    .font(.qingYu(.caption)).foregroundStyle(QingYuTheme.inkTertiary)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private func benefit(_ icon: String, _ title: String, _ text: String) -> some View {
        HStack(alignment: .top, spacing: 14) {
            Image(systemName: icon).font(.qingYu(.section)).foregroundStyle(QingYuTheme.accent).frame(width: 24)
            VStack(alignment: .leading, spacing: 3) {
                Text(title).font(.qingYu(.body, weight: .semibold)).foregroundStyle(QingYuTheme.ink)
                Text(text).font(.qingYu(.action)).foregroundStyle(QingYuTheme.inkSecondary).fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    private func pairing(_ code: String, _ link: String) -> some View {
        SectionCard(padding: 24) {
            HStack(alignment: .top, spacing: 28) {
                QRCode(text: link)
                    .frame(width: 186, height: 186)
                    .padding(12)
                    .background(RoundedRectangle(cornerRadius: 14, style: .continuous).fill(.white))
                    .overlay(RoundedRectangle(cornerRadius: 14, style: .continuous).strokeBorder(QingYuTheme.border))
                    .accessibilityLabel(uiText("登录二维码"))
                VStack(alignment: .leading, spacing: 16) {
                    Text(uiText("用手机登录这台电脑")).font(.qingYu(.title, weight: .semibold)).foregroundStyle(QingYuTheme.ink)
                    VStack(alignment: .leading, spacing: 10) {
                        step(1, uiText("在手机上打开清语，进入「会员与同步」。"))
                        step(2, uiText("点「添加电脑」，扫左边的二维码，或输入下面的代码。"))
                        step(3, uiText("核对电脑名称，点「允许」。"))
                    }
                    Text(code)
                        .font(.qingYu(.title, weight: .semibold, design: .monospaced))
                        .foregroundStyle(QingYuTheme.ink)
                        .textSelection(.enabled)
                        .padding(.horizontal, 14).padding(.vertical, 9)
                        .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(QingYuTheme.surfaceSubtle))
                    HStack(spacing: 10) {
                        ProgressView().controlSize(.small)
                        Text(uiText("等待手机确认。代码过期会自动换新，不要发给别人。"))
                            .font(.qingYu(.caption)).foregroundStyle(QingYuTheme.inkTertiary)
                        Spacer(minLength: 0)
                        Button(uiText("取消")) { member.cancelSignIn() }.buttonStyle(.bordered)
                    }
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private func step(_ number: Int, _ text: String) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 10) {
            Text("\(number)").font(.qingYu(.action, weight: .semibold, design: .rounded)).foregroundStyle(QingYuTheme.accent).frame(width: 14)
            Text(text).font(.qingYu(.body)).foregroundStyle(QingYuTheme.ink).fixedSize(horizontal: false, vertical: true)
        }
    }

    // MARK: Signed in

    @ViewBuilder private var signedIn: some View {
        if let count = member.deletedWords { deletedWords(count) }
        membership
        SectionCard(padding: 0) {
            VStack(spacing: 0) {
                SettingSwitch(uiText("同步词库和联想"), uiText("新教的词、改过的词和删掉的词，在所有设备上保持一致。"), isOn: setting(\.syncLexicon))
                SettingRowDivider()
                SettingSwitch(uiText("同步剪贴板"), uiText("复制的文字会加密传到你的其他设备。密码管理器和隐私应用里的内容不会传。"), isOn: setting(\.syncClipboard))
                if member.clipboardIsBlocked {
                    HStack(spacing: 12) {
                        Text(uiText("macOS 还没允许清语读取剪贴板，所以这台电脑上复制的内容传不出去。"))
                            .font(.qingYu(.caption)).foregroundStyle(QingYuTheme.warning).fixedSize(horizontal: false, vertical: true)
                        Spacer(minLength: 0)
                        Button(uiText("打开系统设置")) {
                            NSWorkspace.shared.open(URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Pasteboard")!)
                        }
                        .buttonStyle(.bordered).controlSize(.small)
                    }
                    .padding(.horizontal, 16).padding(.bottom, 12)
                }
                if viewModel.settings.syncClipboard {
                    SettingRowDivider()
                    SettingSwitch(uiText("收到后可直接粘贴"), uiText("其他设备上刚复制的文字，自动放进这台电脑的剪贴板。关闭后只在下面列出。"), isOn: setting(\.takeRemoteClipboard))
                }
            }
        }
        if viewModel.settings.syncClipboard, !member.clips.isEmpty { recentClips }
        devices
    }

    private func setting(_ path: WritableKeyPath<AppSettings, Bool>) -> Binding<Bool> {
        Binding(get: { viewModel.settings[keyPath: path] }, set: {
            viewModel.settings[keyPath: path] = $0
            viewModel.persistSettings()
            member.settingsChanged()
        })
    }

    private var membership: some View {
        SectionCard {
            HStack(spacing: 14) {
                Image(systemName: member.isActive ? "checkmark.seal.fill" : "seal")
                    .font(.qingYu(.title)).foregroundStyle(member.isActive ? QingYuTheme.success : QingYuTheme.inkTertiary)
                VStack(alignment: .leading, spacing: 3) {
                    Text(membershipTitle).font(.qingYu(.section, weight: .semibold)).foregroundStyle(QingYuTheme.ink)
                    Text(membershipNote).font(.qingYu(.action)).foregroundStyle(QingYuTheme.inkSecondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                Spacer(minLength: 0)
                Button(uiText("退出登录")) { member.signOut() }.buttonStyle(.bordered)
                    .help(uiText("词库留在这台电脑上，只是不再同步。"))
            }
        }
    }

    private var membershipTitle: String {
        guard let info = member.member?.membership else { return uiText("正在读取会员状态…") }
        guard info.active else { return info.sources.isEmpty ? uiText("还没有会员") : uiText("会员已到期") }
        guard let until = info.until else { return uiText("会员有效") }
        return uiText("会员有效，到 \(until.formatted(.dateTime.year().month(.wide).day().locale(locale)))")
    }

    private var membershipNote: String {
        guard member.member == nil || member.isActive else {
            return uiText("在手机版清语里开通后，这台电脑会自动继承。本机功能不受影响。")
        }
        guard let last = member.lastSync else { return uiText("正在同步…") }
        return uiText("上次同步：\(last.formatted(.dateTime.hour().minute().locale(locale)))")
    }

    private func deletedWords(_ count: Int) -> some View {
        SectionCard {
            VStack(alignment: .leading, spacing: 12) {
                Label(uiText("这台电脑少了 \(count) 个词"), systemImage: "questionmark.circle")
                    .font(.qingYu(.section, weight: .semibold)).foregroundStyle(QingYuTheme.ink)
                Text(uiText("为了避免误删，同步已暂停。这些词是你要删掉的吗？"))
                    .font(.qingYu(.action)).foregroundStyle(QingYuTheme.inkSecondary)
                HStack(spacing: 10) {
                    mainButton(uiText("不是，取回来")) { member.answerDeletedWords(deleteEverywhere: false) }
                    Button(uiText("是，所有设备都删掉")) { member.answerDeletedWords(deleteEverywhere: true) }.buttonStyle(.bordered)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private var recentClips: some View {
        SectionCard(padding: 0) {
            VStack(alignment: .leading, spacing: 0) {
                Text(uiText("最近复制")).font(.qingYu(.section, weight: .semibold)).foregroundStyle(QingYuTheme.ink)
                    .padding(.horizontal, 16).padding(.top, 14).padding(.bottom, 6)
                ForEach(member.clips.prefix(8)) { clip in
                    HStack(spacing: 12) {
                        Button { member.copy(clip); viewModel.showBanner(uiText("已复制到剪贴板")) } label: {
                            VStack(alignment: .leading, spacing: 3) {
                                Text(clip.text.split(whereSeparator: \.isNewline).joined(separator: " "))
                                    .font(.qingYu(.body)).foregroundStyle(QingYuTheme.ink).lineLimit(1)
                                Text("\(clip.from) · \(clip.at.formatted(.relative(presentation: .named).locale(locale)))")
                                    .font(.qingYu(.caption)).foregroundStyle(QingYuTheme.inkTertiary).lineLimit(1)
                            }
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .help(uiText("点一下复制"))
                        Button { member.remove(clip) } label: {
                            Image(systemName: "xmark").font(.qingYu(.caption)).foregroundStyle(QingYuTheme.inkTertiary)
                                .frame(width: 26, height: 26).contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .help(uiText("从所有设备删除"))
                        .accessibilityLabel(uiText("从所有设备删除"))
                    }
                    .padding(.horizontal, 16).padding(.vertical, 8)
                }
            }
            .padding(.bottom, 8)
        }
    }

    private var devices: some View {
        SectionCard(padding: 0) {
            VStack(alignment: .leading, spacing: 0) {
                Text(uiText("我的设备")).font(.qingYu(.section, weight: .semibold)).foregroundStyle(QingYuTheme.ink)
                    .padding(.horizontal, 16).padding(.top, 14).padding(.bottom, 6)
                ForEach(member.member?.devices ?? []) { device in
                    HStack(spacing: 14) {
                        Image(systemName: icon(device.platform)).font(.qingYu(.section)).foregroundStyle(QingYuTheme.inkSecondary).frame(width: 24)
                        VStack(alignment: .leading, spacing: 3) {
                            Text(device.name).font(.qingYu(.body, weight: .medium)).foregroundStyle(QingYuTheme.ink).lineLimit(1)
                            Text(device.isThis ? uiText("这台电脑") : uiText("上次在线：\(device.lastSeenAt.formatted(.relative(presentation: .named).locale(locale)))"))
                                .font(.qingYu(.caption)).foregroundStyle(QingYuTheme.inkTertiary)
                        }
                        Spacer(minLength: 0)
                        if !device.isThis { RemoveDeviceButton(name: device.name) { member.removeDevice(device) } }
                    }
                    .padding(.horizontal, 16).padding(.vertical, 9)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.bottom, 8)
        }
    }

    private func icon(_ platform: String) -> String {
        switch platform {
        case "ios": "iphone"
        case "android": "smartphone"
        case "windows": "pc"
        default: "laptopcomputer"
        }
    }
}

private struct RemoveDeviceButton: View {
    let name: String
    let action: () -> Void
    @State private var asking = false

    var body: some View {
        Button(uiText("移除")) { asking = true }
            .buttonStyle(.bordered).controlSize(.small)
            .confirmationDialog(uiText("移除「\(name)」？"), isPresented: $asking) {
                Button(uiText("移除"), role: .destructive, action: action)
                Button(uiText("取消"), role: .cancel) {}
            } message: { Text(uiText("它会立刻退出登录，已经同步过去的词仍留在那台设备上。")) }
    }
}

private struct QRCode: View {
    let text: String

    var body: some View {
        if let image = Self.image(text) {
            Image(decorative: image, scale: 1).interpolation(.none).resizable()
        }
    }

    static func image(_ text: String) -> CGImage? {
        let code = CIFilter.qrCodeGenerator()
        code.message = Data(text.utf8)
        code.correctionLevel = "M"
        guard let output = code.outputImage else { return nil }
        return CIContext().createCGImage(output, from: output.extent)
    }
}
