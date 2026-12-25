import SwiftUI
import QingYuCore

/// The owner's account: signing in, what is shared, and the devices. Nothing is sold here.
struct MemberView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var member: MemberAccount
    @Environment(\.locale) private var locale
    @Environment(\.colorScheme) private var scheme
    @State private var typesCode = false
    @State private var code = ""
    @State private var codeProblem: String?

    var body: some View {
        VStack(spacing: 0) {
            PageTitleBar(uiText("会员与同步")) {
                if member.phase == .signedIn, member.keyStep == nil {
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
                    case .signedOut, .signingIn: signedOut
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
        case .signInFailed: uiText("没有登录成功，请再试一次。")
        case .offline where member.phase == .signedOut: uiText("现在连不上同步服务，请稍后再登录。")
        case .offline: uiText("现在连不上同步服务，连上后会自动继续。听写和本机词库不受影响。")
        case .outdated: uiText("和手机的安全校验没有通过，请再试一次。如果一直这样，请更新手机版和电脑版。")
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
                VStack(alignment: .leading, spacing: 6) {
                    Text(uiText("登录 TaroBird 会员")).font(.qingYu(.title, weight: .semibold)).foregroundStyle(QingYuTheme.ink)
                    Text(uiText("会员在手机版清语里开通，电脑登录后自动继承，不用再买。"))
                        .font(.qingYu(.body)).foregroundStyle(QingYuTheme.inkSecondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                if member.phase == .signingIn {
                    HStack(spacing: 10) {
                        ProgressView().controlSize(.small)
                        Text(uiText("请在浏览器里完成登录…")).font(.qingYu(.body)).foregroundStyle(QingYuTheme.ink)
                        Button(uiText("取消")) { member.cancelSignIn() }.buttonStyle(.bordered)
                    }
                    .frame(minHeight: 40)
                } else {
                    VStack(alignment: .leading, spacing: 10) {
                        HStack(spacing: 12) {
                            providerButton(uiText("用 Apple 登录"), .apple)
                            providerButton(uiText("用 Google 登录"), .google)
                        }
                        Text(uiText("手机上用哪一种登录，这里就选哪一种。"))
                            .font(.qingYu(.caption)).foregroundStyle(QingYuTheme.inkTertiary)
                    }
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

    /// Black on light, white on dark, the way both companies want it.
    private func providerButton(_ title: String, _ provider: WebSignIn.Provider) -> some View {
        let dark = scheme == .dark, shape = RoundedRectangle(cornerRadius: 10, style: .continuous)
        return Button { member.signIn(provider) } label: {
            HStack(spacing: 9) {
                switch provider {
                case .apple: Image(systemName: "apple.logo").font(.system(size: 16, weight: .medium)).offset(y: -1)
                case .google: GoogleMark().frame(width: 17, height: 17)
                }
                Text(title).font(.qingYu(.body, weight: .semibold))
            }
            .foregroundStyle(provider == .apple && !dark ? Color.white : Color(white: 0.12))
            .padding(.horizontal, 18)
            .frame(minWidth: 172, minHeight: 40)
            .background(provider == .apple && !dark ? Color.black : .white, in: shape)
            .overlay(shape.strokeBorder(QingYuTheme.border, lineWidth: provider == .google ? 1 : 0))
            .contentShape(shape)
        }
        .buttonStyle(.plain)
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

    // MARK: Getting the key

    /// Signed in, and the words are still locked for this computer.
    private func keyCard(_ step: MemberAccount.KeyStep) -> some View {
        SectionCard(padding: 24) {
            VStack(alignment: .leading, spacing: 16) {
                VStack(alignment: .leading, spacing: 6) {
                    Text(uiText("还差一步：在手机上点「允许」")).font(.qingYu(.title, weight: .semibold)).foregroundStyle(QingYuTheme.ink)
                    Text(keyHint(step)).font(.qingYu(.body)).foregroundStyle(QingYuTheme.inkSecondary).fixedSize(horizontal: false, vertical: true)
                }
                switch step {
                case .asking(.digits(let digits, _)):
                    large(digits)
                case .asking:
                    HStack(spacing: 10) {
                        ProgressView().controlSize(.small)
                        Text(uiText("正在等手机…")).font(.qingYu(.action)).foregroundStyle(QingYuTheme.inkTertiary)
                    }
                case .idle: mainButton(uiText("向手机请求")) { member.askForKey() }
                }
                if step != .asking(.nobodyHasOne) { recovery }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private func large(_ digits: String) -> some View {
        Text(digits.prefix(3) + " " + digits.suffix(3))
            .font(.system(size: 40, weight: .semibold, design: .rounded).monospacedDigit())
            .foregroundStyle(QingYuTheme.ink)
            .padding(.horizontal, 24).padding(.vertical, 12)
            .background(QingYuTheme.surfaceSubtle, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
            .accessibilityLabel(digits.map(String.init).joined(separator: " "))
    }

    /// Another device of the owner, or of somebody who should not be there.
    private func visitorCard(_ visitor: KeyGiver.Visitor) -> some View {
        SectionCard(padding: 24) {
            VStack(alignment: .leading, spacing: 16) {
                VStack(alignment: .leading, spacing: 6) {
                    Text(uiText("「\(visitor.name)」想加入你的账号")).font(.qingYu(.title, weight: .semibold)).foregroundStyle(QingYuTheme.ink)
                    Text(uiText("那台设备上也是这 6 位数字，才点「允许」。它就能看到你的词库和同步的剪贴板。"))
                        .font(.qingYu(.body)).foregroundStyle(QingYuTheme.inkSecondary).fixedSize(horizontal: false, vertical: true)
                }
                large(visitor.digits)
                HStack(spacing: 10) {
                    mainButton(uiText("允许")) { member.answer(visitor, allow: true) }
                    Button(uiText("不是我")) { member.answer(visitor, allow: false) }.buttonStyle(.bordered)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private func keyHint(_ step: MemberAccount.KeyStep) -> String {
        switch step {
        case .idle: uiText("你的词库是加密的，要由手机把钥匙交给这台电脑。")
        case .asking(.waiting): uiText("在手机上打开清语，两边会出现同样的 6 位数字。")
        case .asking(.digits(_, let device?)): uiText("「\(device)」上也是这 6 位数字，就在那边点「允许」。不一样就点「不是我」。")
        case .asking(.digits): uiText("手机上也是这 6 位数字，就点「允许」。不一样就点「不是我」。")
        case .asking(.nobodyHasOne): uiText("这个账号还没有在手机上用过。先在手机上打开清语，用同一个账号登录。")
        }
    }

    @ViewBuilder private var recovery: some View {
        if typesCode {
            VStack(alignment: .leading, spacing: 8) {
                HStack(spacing: 10) {
                    TextField("XXXX-XXXX-XXXX-XXXX-XXXX-XXXX-XXXX", text: $code)
                        .textFieldStyle(.roundedBorder)
                        .font(.qingYu(.body, design: .monospaced))
                        .autocorrectionDisabled()
                        .frame(maxWidth: 380)
                        .onSubmit(useCode)
                    Button(uiText("确定"), action: useCode).buttonStyle(.bordered).disabled(code.isEmpty)
                }
                Text(codeProblem ?? uiText("开通时手机上显示过的 28 位代码。"))
                    .font(.qingYu(.caption)).foregroundStyle(codeProblem == nil ? QingYuTheme.inkTertiary : QingYuTheme.warning)
            }
        } else {
            Button(uiText("手机不在身边？用恢复码")) { typesCode = true }
                .buttonStyle(.plain).font(.qingYu(.action)).foregroundStyle(QingYuTheme.accent)
        }
    }

    private func useCode() {
        Task {
            switch await member.useRecoveryCode(code) {
            case .done: (code, codeProblem, typesCode) = ("", nil, false)
            case .wrongCode: codeProblem = uiText("恢复码不对，请核对后再输入。")
            case .offline: codeProblem = uiText("现在连不上同步服务，请稍后再试。")
            }
        }
    }

    // MARK: Signed in

    @ViewBuilder private var signedIn: some View {
        if let visitor = member.visitor { visitorCard(visitor) }
        if let count = member.deletedWords { deletedWords(count) }
        membership
        if let step = member.keyStep {
            if member.isActive { keyCard(step) }
        } else { shared }
        devices
    }

    @ViewBuilder private var shared: some View {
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
                + (member.member?.membership.sources.isEmpty == true ? "\n" + otherProvider : "")
        }
        guard member.keyStep == nil else { return signedInWith }
        guard let last = member.lastSync else { return uiText("正在同步…") }
        return uiText("上次同步：\(last.formatted(.dateTime.hour().minute().locale(locale)))")
    }

    private var signedInWith: String { member.provider == .google ? uiText("已用 Google 登录") : uiText("已用 Apple 登录") }

    /// Bought with the other one: nothing else on this page would say why it is missing.
    private var otherProvider: String {
        member.provider == .google ? uiText("如果手机上用的是 Apple 登录，请退出后换成 Apple。") : uiText("如果手机上用的是 Google 登录，请退出后换成 Google。")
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

/// Google's own mark, which may not be changed.
private struct GoogleMark: View {
    private static let image = NSImage(data: Data("""
    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48"><path fill="#EA4335" d="M24 9.5c3.54 0 6.71 1.22 9.21 3.6l6.85-6.85C35.9 2.38 30.47 0 24 0 14.62 0 6.51 5.38 2.56 13.22l7.98 6.19C12.43 13.72 17.74 9.5 24 9.5z"/><path fill="#4285F4" d="M46.98 24.55c0-1.57-.15-3.09-.38-4.55H24v9.02h12.94c-.58 2.96-2.26 5.48-4.78 7.18l7.73 6c4.51-4.18 7.09-10.36 7.09-17.65z"/><path fill="#FBBC05" d="M10.53 28.59c-.48-1.45-.76-2.99-.76-4.59s.27-3.14.76-4.59l-7.98-6.19C.92 16.46 0 20.12 0 24c0 3.88.92 7.54 2.56 10.78l7.97-6.19z"/><path fill="#34A853" d="M24 48c6.48 0 11.93-2.13 15.89-5.81l-7.73-6c-2.15 1.45-4.92 2.3-8.16 2.3-6.26 0-11.57-4.22-13.47-9.91l-7.98 6.19C6.51 42.62 14.62 48 24 48z"/></svg>
    """.utf8))

    var body: some View { if let image = Self.image { Image(nsImage: image).resizable().interpolation(.high) } }
}
