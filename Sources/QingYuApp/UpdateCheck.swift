import QingYuCore
import CryptoKit
import Foundation
import SwiftUI
import AppKit

struct ReleaseAsset: Codable, Equatable, Sendable {
    let name: String
    let browser_download_url: String
    let size: UInt64

    enum CodingKeys: String, CodingKey {
        case name, browser_download_url, size
    }

    init(name: String, browser_download_url: String, size: UInt64 = 0) {
        self.name = name
        self.browser_download_url = browser_download_url
        self.size = size
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        name = try c.decode(String.self, forKey: .name)
        browser_download_url = try c.decode(String.self, forKey: .browser_download_url)
        size = (try? c.decodeIfPresent(UInt64.self, forKey: .size)) ?? 0
    }
}

struct ReleaseNotice: Codable, Identifiable, Equatable, Sendable {
    let tag_name: String
    let prerelease: Bool
    let draft: Bool
    let body: String?
    let html_url: String?
    let assets: [ReleaseAsset]
    var id: String { tag_name }

    enum CodingKeys: String, CodingKey {
        case tag_name, prerelease, draft, body, html_url, assets
    }

    init(
        tag_name: String,
        prerelease: Bool,
        draft: Bool,
        body: String?,
        html_url: String? = nil,
        assets: [ReleaseAsset] = []
    ) {
        self.tag_name = tag_name
        self.prerelease = prerelease
        self.draft = draft
        self.body = body
        self.html_url = html_url
        self.assets = assets
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        tag_name = try c.decode(String.self, forKey: .tag_name)
        prerelease = try c.decode(Bool.self, forKey: .prerelease)
        draft = try c.decode(Bool.self, forKey: .draft)
        body = try? c.decodeIfPresent(String.self, forKey: .body)
        html_url = try? c.decodeIfPresent(String.self, forKey: .html_url)
        assets = (try? c.decodeIfPresent([ReleaseAsset].self, forKey: .assets)) ?? []
    }

    static let repository = "cloveric/tarovoice"
    static let defaultAPIBase = URL(string: "https://api.github.com")!
    static let endpoint = URL(string: "https://api.github.com/repos/\(repository)/releases/latest")!
    static let page = URL(string: "https://github.com/\(repository)/releases/latest")!

    var pageURL: URL {
        if let raw = html_url, raw.lowercased().hasPrefix("https://"), let url = URL(string: raw) {
            return url
        }
        return Self.page
    }

    var checksumsAsset: ReleaseAsset? {
        assets.first { $0.name.lowercased() == "sha256sums.txt" }
    }

    var preferredMacAsset: ReleaseAsset? {
        let dmgs = assets.filter { $0.name.lowercased().hasSuffix(".dmg") }
        #if arch(arm64)
        if let exact = dmgs.first(where: { $0.name.lowercased().contains("arm64") }) { return exact }
        #elseif arch(x86_64)
        if let exact = dmgs.first(where: { $0.name.lowercased().contains("x86_64") || $0.name.lowercased().contains("amd64") }) { return exact }
        #endif
        return dmgs.first(where: { $0.name.lowercased().contains("universal") })
    }

    static func version(_ tag: String) -> [Int]? {
        let raw = tag.lowercased().hasPrefix("v") ? String(tag.dropFirst()) : tag
        let parts = raw.split(separator: ".", omittingEmptySubsequences: false)
        guard parts.count == 3 else { return nil }
        let values = parts.compactMap { part -> Int? in
            guard part.allSatisfy({ $0.isASCII && $0.isNumber }) else { return nil }
            return Int(part)
        }
        return values.count == 3 ? values : nil
    }

    func isNewer(than current: String) -> Bool {
        guard !draft, !prerelease, let installed = Self.version(current),
              let candidate = Self.version(tag_name) else { return false }
        return installed.lexicographicallyPrecedes(candidate)
    }

    static func isLoopbackHTTP(_ url: URL) -> Bool {
        guard url.scheme?.lowercased() == "http", let host = url.host?.lowercased() else { return false }
        return host == "127.0.0.1" || host == "localhost" || host == "::1"
    }

    static func isAllowedDownloadURL(_ url: URL, allowLoopbackHTTP: Bool) -> Bool {
        if url.scheme?.lowercased() == "https" { return true }
        return allowLoopbackHTTP && isLoopbackHTTP(url)
    }

    /// Optional loopback override (`QINGYU_UPDATE_API_BASE`) for local update-flow verification.
    static func envAPIBase() -> URL? {
        guard let raw = ProcessInfo.processInfo.environment["QINGYU_UPDATE_API_BASE"]?
            .trimmingCharacters(in: .whitespacesAndNewlines),
              !raw.isEmpty,
              let url = URL(string: raw.hasSuffix("/") ? String(raw.dropLast()) : raw),
              isLoopbackHTTP(url) else { return nil }
        return url
    }

    static func parseSHA256Sums(_ content: String, filename: String) -> String? {
        let target = filename.trimmingCharacters(in: .whitespacesAndNewlines)
            .replacingOccurrences(of: #"^\./"#, with: "", options: .regularExpression)
        guard !target.isEmpty else { return nil }
        for rawLine in content.split(whereSeparator: \.isNewline) {
            let line = rawLine.trimmingCharacters(in: .whitespaces)
            guard !line.isEmpty, !line.hasPrefix("#") else { continue }
            guard let splitIdx = line.firstIndex(where: { $0.isWhitespace }) else { continue }
            let hash = String(line[..<splitIdx])
            guard hash.count == 64, hash.allSatisfy({ $0.isASCII && $0.isHexDigit }) else { continue }
            var name = String(line[splitIdx...]).trimmingCharacters(in: .whitespaces)
            if name.hasPrefix("*") { name.removeFirst() }
            if name.hasPrefix("./") { name.removeFirst(2) }
            let base = name.split(whereSeparator: { $0 == "/" || $0 == "\\" }).last.map(String.init) ?? name
            if base.caseInsensitiveCompare(target) == .orderedSame {
                return hash.lowercased()
            }
        }
        return nil
    }

    static func formatByteSize(_ bytes: UInt64) -> String {
        let kb = 1024.0
        let mb = 1024.0 * 1024.0
        let value = Double(bytes)
        if value >= mb { return String(format: "%.1f MB", value / mb) }
        if value >= kb { return String(format: "%.0f KB", value / kb) }
        return "\(bytes) B"
    }

    static func latest(using session: URLSession, apiBase: URL? = nil) async throws -> ReleaseNotice {
        let url: URL
        if let base = apiBase {
            url = base.appendingPathComponent("repos/\(repository)/releases/latest")
        } else {
            url = endpoint
        }
        var request = URLRequest(url: url, timeoutInterval: 12)
        request.setValue("QingYu", forHTTPHeaderField: "User-Agent")
        request.setValue("application/vnd.github+json", forHTTPHeaderField: "Accept")
        let (data, response) = try await session.data(for: request)
        guard (response as? HTTPURLResponse)?.statusCode == 200 else { throw URLError(.badServerResponse) }
        let release = try JSONDecoder().decode(ReleaseNotice.self, from: data)
        guard version(release.tag_name) != nil else { throw URLError(.cannotParseResponse) }
        return release
    }
}

enum UpdateDownloadState: Equatable, Sendable {
    case idle
    case downloading(downloaded: UInt64, total: UInt64)
    case verifying
    case readyToInstall
    case installing
    case failed(String)

    var isActive: Bool {
        switch self {
        case .downloading, .verifying, .installing: return true
        case .idle, .readyToInstall, .failed: return false
        }
    }

    var isReady: Bool {
        if case .readyToInstall = self { return true }
        return false
    }
}

private enum UpdateInstallError: Error {
    case invalidURL
    case httpStatus(Int)
    case missingChecksum
    case checksumMismatch
    case mountFailed
    case missingAppInDMG
    case untrustedSignature
    case fileTooLarge
}

final class UpdateDownloadDelegate: NSObject, URLSessionDownloadDelegate, @unchecked Sendable {
    private let lock = NSLock()
    private let destURL: URL
    private let allowLoopbackHTTP: Bool
    private let onProgress: @Sendable (UInt64, UInt64) -> Void
    private var continuation: CheckedContinuation<URL, Error>?
    private var movedURL: URL?
    private var moveError: Error?
    private var lastReported: Int64 = 0
    private var lastTick: TimeInterval = 0

    init(destURL: URL, allowLoopbackHTTP: Bool, onProgress: @escaping @Sendable (UInt64, UInt64) -> Void) {
        self.destURL = destURL
        self.allowLoopbackHTTP = allowLoopbackHTTP
        self.onProgress = onProgress
    }

    func setContinuation(_ cont: CheckedContinuation<URL, Error>) {
        lock.lock()
        continuation = cont
        lock.unlock()
    }

    func urlSession(
        _ session: URLSession,
        downloadTask: URLSessionDownloadTask,
        didWriteData bytesWritten: Int64,
        totalBytesWritten: Int64,
        totalBytesExpectedToWrite: Int64
    ) {
        let maxBytes: Int64 = 512 * 1024 * 1024
        if totalBytesWritten > maxBytes || totalBytesExpectedToWrite > maxBytes {
            downloadTask.cancel()
            finish(with: .failure(UpdateInstallError.fileTooLarge))
            return
        }
        let now = Date().timeIntervalSinceReferenceDate
        lock.lock()
        let shouldReport = (totalBytesWritten - lastReported >= 65_536) || (now - lastTick >= 0.1)
        if shouldReport {
            lastReported = totalBytesWritten
            lastTick = now
        }
        lock.unlock()
        if shouldReport {
            let total = totalBytesExpectedToWrite > 0 ? UInt64(totalBytesExpectedToWrite) : 0
            onProgress(UInt64(max(0, totalBytesWritten)), total)
        }
    }

    func urlSession(_ session: URLSession, downloadTask: URLSessionDownloadTask, didFinishDownloadingTo location: URL) {
        let fm = FileManager.default
        do {
            try? fm.removeItem(at: destURL)
            try fm.moveItem(at: location, to: destURL)
            lock.lock()
            movedURL = destURL
            lock.unlock()
        } catch {
            lock.lock()
            moveError = error
            lock.unlock()
        }
    }

    func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
        if let error {
            try? FileManager.default.removeItem(at: destURL)
            finish(with: .failure(error))
            return
        }
        if let finalURL = task.response?.url,
           !ReleaseNotice.isAllowedDownloadURL(finalURL, allowLoopbackHTTP: allowLoopbackHTTP) {
            try? FileManager.default.removeItem(at: destURL)
            finish(with: .failure(UpdateInstallError.invalidURL))
            return
        }
        if let http = task.response as? HTTPURLResponse, http.statusCode != 200 {
            try? FileManager.default.removeItem(at: destURL)
            finish(with: .failure(UpdateInstallError.httpStatus(http.statusCode)))
            return
        }
        lock.lock()
        let url = movedURL
        let err = moveError
        lock.unlock()
        if let err {
            finish(with: .failure(err))
        } else if let url {
            finish(with: .success(url))
        } else {
            finish(with: .failure(URLError(.cannotCreateFile)))
        }
    }

    private func finish(with result: Result<URL, Error>) {
        lock.lock()
        let cont = continuation
        continuation = nil
        lock.unlock()
        cont?.resume(with: result)
    }
}

enum MacUpdater {
    static func ephemeralSession(allowLoopbackHTTP: Bool, delegate: URLSessionDelegate? = nil) -> URLSession {
        let config = URLSessionConfiguration.ephemeral
        config.timeoutIntervalForRequest = 30
        config.timeoutIntervalForResource = 1800
        if allowLoopbackHTTP {
            config.connectionProxyDictionary = [:]
        }
        return URLSession(configuration: config, delegate: delegate, delegateQueue: nil)
    }

    static func downloadFile(
        from url: URL,
        to destURL: URL,
        allowLoopbackHTTP: Bool,
        onProgress: @escaping @Sendable (UInt64, UInt64) -> Void
    ) async throws -> URL {
        let delegate = UpdateDownloadDelegate(
            destURL: destURL,
            allowLoopbackHTTP: allowLoopbackHTTP,
            onProgress: onProgress
        )
        let session = ephemeralSession(allowLoopbackHTTP: allowLoopbackHTTP, delegate: delegate)
        defer { session.finishTasksAndInvalidate() }
        var request = URLRequest(url: url, timeoutInterval: 30)
        request.setValue("QingYu", forHTTPHeaderField: "User-Agent")
        let task = session.downloadTask(with: request)
        return try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { cont in
                delegate.setContinuation(cont)
                task.resume()
            }
        } onCancel: {
            task.cancel()
        }
    }

    static func sha256File(at url: URL) throws -> String {
        let handle = try FileHandle(forReadingFrom: url)
        defer { try? handle.close() }
        var hasher = SHA256()
        while autoreleasepool(invoking: {
            let chunk = try? handle.read(upToCount: 256 * 1024)
            guard let chunk, !chunk.isEmpty else { return false }
            hasher.update(data: chunk)
            return true
        }) {}
        let digest = hasher.finalize()
        return digest.map { String(format: "%02x", $0) }.joined()
    }

    static func mountDMG(at dmgURL: URL) throws -> URL {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/usr/bin/hdiutil")
        process.arguments = ["attach", "-nobrowse", "-readonly", "-plist", dmgURL.path]
        let stdout = Pipe()
        process.standardOutput = stdout
        process.standardError = FileHandle.nullDevice
        try process.run()
        let data = stdout.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        guard process.terminationStatus == 0,
              let plist = try PropertyListSerialization.propertyList(from: data, format: nil) as? [String: Any],
              let entities = plist["system-entities"] as? [[String: Any]] else {
            throw UpdateInstallError.mountFailed
        }
        for entity in entities {
            if let mount = entity["mount-point"] as? String, !mount.isEmpty {
                return URL(fileURLWithPath: mount, isDirectory: true)
            }
        }
        throw UpdateInstallError.mountFailed
    }

    static func detachDMG(at mountPoint: URL) {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/usr/bin/hdiutil")
        process.arguments = ["detach", mountPoint.path, "-quiet"]
        process.standardOutput = FileHandle.nullDevice
        process.standardError = FileHandle.nullDevice
        do { try process.run(); process.waitUntilExit() } catch { return }
    }

    static func findAppBundle(in mountPoint: URL, expectedVersion: String?) throws -> URL {
        let app = mountPoint.appendingPathComponent("QingYu.app", isDirectory: true)
        guard let bundle = Bundle(url: app), bundle.bundleIdentifier == "com.tarobird.qingyu",
              let executable = bundle.executableURL, FileManager.default.isExecutableFile(atPath: executable.path),
              let expectedVersion, let expected = ReleaseNotice.version(expectedVersion),
              let version = bundle.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String,
              ReleaseNotice.version(version) == expected else { throw UpdateInstallError.missingAppInDMG }
        #if arch(arm64)
        let cpu = Int32(CPU_TYPE_ARM64)
        #else
        let cpu = Int32(CPU_TYPE_X86_64)
        #endif
        guard bundle.executableArchitectures?.contains(NSNumber(value: cpu)) == true else {
            throw UpdateInstallError.missingAppInDMG
        }
        guard hasTrustedSignature(app) else { throw UpdateInstallError.untrustedSignature }
        return app
    }

    /// The checksum file comes from the same release as the image, so it cannot prove who built it.
    /// Requires the new version to be signed by the publisher of the running one.
    static func hasTrustedSignature(_ app: URL) -> Bool {
        var running: SecCode?
        var file: SecStaticCode?
        var info: CFDictionary?
        guard SecCodeCopySelf([], &running) == errSecSuccess, let running,
              SecCodeCopyStaticCode(running, [], &file) == errSecSuccess, let file,
              SecCodeCopySigningInformation(file, SecCSFlags(rawValue: kSecCSSigningInformation), &info) == errSecSuccess
        else { return false }
        // Builds from source are signed ad hoc and have no publisher to compare with.
        guard let team = (info as? [String: Any])?[kSecCodeInfoTeamIdentifier as String] as? String else { return true }
        return isSigned(app, byTeam: team)
    }

    static func isSigned(_ app: URL, byTeam team: String) -> Bool {
        let rule = "anchor apple generic and identifier \"com.tarobird.qingyu\" and certificate leaf[subject.OU] = \"\(team)\""
            + " and certificate leaf[field.1.2.840.113635.100.6.1.13] exists" // Developer ID Application
        var code: SecStaticCode?
        var requirement: SecRequirement?
        guard SecStaticCodeCreateWithPath(app as CFURL, [], &code) == errSecSuccess, let code,
              SecRequirementCreateWithString(rule as CFString, [], &requirement) == errSecSuccess, let requirement
        else { return false }
        let flags = SecCSFlags(rawValue: kSecCSCheckAllArchitectures | kSecCSCheckNestedCode | kSecCSStrictValidate)
        return SecStaticCodeCheckValidity(code, flags, requirement) == errSecSuccess
    }

    static let updaterScript = """
        #!/bin/sh
        PID="$1"; MOUNT="$2"; SRC="$3"; DST="$4"; WORK="$5"; SETTLE="${6:-5}"
        WAIT_OK=0
        FAILED=1
        running() {
          /bin/ps -axo pid=,command= | APP="$DST/Contents/MacOS/" /usr/bin/awk \
            'index($0, ENVIRON["APP"]) && !index($0, "--local-asr-agent") { print $1; exit }'
        }
        # open only reports that the launch was accepted. Wait until the app is up and stays up.
        starts() {
          /usr/bin/open -n "$DST" >/dev/null 2>&1 || return 1
          n=0
          while [ -z "$(running)" ]; do
            n=$((n + 1))
            [ "$n" -ge 150 ] && return 1
            /bin/sleep 0.2
          done
          /bin/sleep "$SETTLE"
          [ -n "$(running)" ]
        }
        cleanup() {
          [ -n "$MOUNT" ] && /usr/bin/hdiutil detach "$MOUNT" -quiet >/dev/null 2>&1 || true
          [ -n "$WORK" ] && /bin/rm -rf "$WORK" >/dev/null 2>&1 || true
          if [ "$WAIT_OK" -eq 1 ] && [ -e "$DST" ]; then
            if [ "$FAILED" -eq 0 ]; then
              if starts; then
                /bin/rm -rf "$BACKUP"
              elif [ -e "$BACKUP" ] && /bin/mv "$DST" "$STAGE"; then
                if /bin/mv "$BACKUP" "$DST"; then
                  /bin/rm -rf "$STAGE"
                  /usr/bin/open -n "$DST" --args --update-failed >/dev/null 2>&1 || true
                else
                  /bin/mv "$STAGE" "$DST"
                fi
              fi
            else
              /usr/bin/open -n "$DST" --args --update-failed >/dev/null 2>&1 || true
            fi
          fi
        }
        trap cleanup EXIT
        i=0
        while /bin/kill -0 "$PID" 2>/dev/null; do
          i=$((i + 1))
          [ "$i" -ge 150 ] && exit 1
          /bin/sleep 0.2
        done
        WAIT_OK=1
        STAGE="${DST}.new.$$"
        BACKUP="${DST}.bak.$$"
        /bin/rm -rf "$STAGE" "$BACKUP"
        if ! /usr/bin/ditto "$SRC" "$STAGE"; then
          /bin/rm -rf "$STAGE"
          exit 1
        fi
        if [ -e "$DST" ]; then
          if ! /bin/mv "$DST" "$BACKUP"; then
            /bin/rm -rf "$STAGE"
            exit 1
          fi
        fi
        if ! /bin/mv "$STAGE" "$DST"; then
          [ -e "$BACKUP" ] && /bin/mv "$BACKUP" "$DST"
          /bin/rm -rf "$STAGE"
          exit 1
        fi
        FAILED=0
        """

    static func launchUpdaterScript(
        mountPoint: URL,
        sourceApp: URL,
        targetApp: URL,
        workDir: URL
    ) throws {
        let scriptURL = workDir.appendingPathComponent("apply-update.sh")
        try Data(updaterScript.utf8).write(to: scriptURL, options: .atomic)
        try FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: scriptURL.path)

        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/bin/sh")
        process.arguments = [
            scriptURL.path,
            String(getpid()),
            mountPoint.path,
            sourceApp.path,
            targetApp.path,
            workDir.path
        ]
        process.standardInput = FileHandle.nullDevice
        process.standardOutput = FileHandle.nullDevice
        process.standardError = FileHandle.nullDevice
        try process.run()
    }
}

@MainActor
extension AppViewModel {
    static var updatesViaStore: Bool {
        #if MAC_APP_STORE
        return true
        #else
        guard let receipt = Bundle.main.appStoreReceiptURL else { return false }
        return FileManager.default.fileExists(atPath: receipt.path)
        #endif
    }

    static var installedVersionString: String? {
        guard let installed = Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String,
              ReleaseNotice.version(installed) != nil else { return nil }
        return installed
    }

    static var displayedVersion: String {
        if let v = installedVersionString { return "v\(v)" }
        return uiText("开发版")
    }

    static func updatableAppBundleURL() -> URL? {
        guard !updatesViaStore else { return nil }
        let bundleURL = Bundle.main.bundleURL.standardizedFileURL
        guard bundleURL.pathExtension == "app",
              !bundleURL.path.hasPrefix("/Volumes/"),
              FileManager.default.isWritableFile(atPath: bundleURL.deletingLastPathComponent().path) else {
            return nil
        }
        return bundleURL
    }

    private static let cachedReleaseKey = "cachedReleaseNotice"

    var isDictationBusy: Bool {
        // Other unfinished recordings survive a restart and are offered again.
        if hasActiveDictation || hasPrivateLeftovers || editingHistory { return true }
        switch hudMode {
        case .recording, .transcribing, .candidates, .focusMismatch:
            return true
        case .error(let info): return info.canRetryAudio || info.preservedText != nil
        case .hidden, .committed, .notice: return false
        }
    }

    func restoreCachedRelease() {
        guard systemHooksEnabled, !Self.updatesViaStore,
              let installed = Self.installedVersionString else { return }
        guard let data = UserDefaults.standard.data(forKey: Self.cachedReleaseKey),
              let notice = try? JSONDecoder().decode(ReleaseNotice.self, from: data) else { return }
        if notice.isNewer(than: installed) {
            updateNotice = notice
        } else {
            UserDefaults.standard.removeObject(forKey: Self.cachedReleaseKey)
        }
    }

    private func saveCachedRelease(_ notice: ReleaseNotice?) {
        if let notice, let data = try? JSONEncoder().encode(notice) {
            UserDefaults.standard.set(data, forKey: Self.cachedReleaseKey)
        } else {
            UserDefaults.standard.removeObject(forKey: Self.cachedReleaseKey)
        }
    }

    func checkForUpdates(manual: Bool) async {
        guard systemHooksEnabled else { return }
        if updateDownloadState.isActive || updateDownloadState.isReady {
            if manual { showUpdateSheet = true }
            return
        }
        guard !checkingForUpdates else { return }
        if Self.updatesViaStore {
            if manual, let url = URL(string: "macappstore://showUpdatesPage") { NSWorkspace.shared.open(url) }
            return
        }
        guard let installed = Self.installedVersionString else {
            if manual { NSWorkspace.shared.open(ReleaseNotice.page) }
            return
        }
        let apiBase = ReleaseNotice.envAPIBase()
        let key = "lastReleaseCheck"
        if !manual, apiBase == nil,
           let last = UserDefaults.standard.object(forKey: key) as? Date,
           (0..<86400).contains(Date().timeIntervalSince(last)) { return }
        checkingForUpdates = true
        defer { checkingForUpdates = false }
        let session = MacUpdater.ephemeralSession(allowLoopbackHTTP: apiBase != nil)
        defer { session.finishTasksAndInvalidate() }
        do {
            let notice = try await ReleaseNotice.latest(using: session, apiBase: apiBase)
            try Task.checkCancellation()
            if apiBase == nil { UserDefaults.standard.set(Date(), forKey: key) }
            if notice.isNewer(than: installed) {
                if apiBase == nil { saveCachedRelease(notice) }
                let tagChanged = updateNotice?.tag_name != notice.tag_name
                if !updateDownloadState.isActive && !updateDownloadState.isReady {
                    if tagChanged { updateDownloadState = .idle }
                    updateNotice = notice
                }
                if manual || dismissedUpdateTag != notice.tag_name {
                    showUpdateSheet = true
                }
            } else {
                if apiBase == nil { saveCachedRelease(nil) }
                if !updateDownloadState.isActive && !updateDownloadState.isReady { updateNotice = nil }
                if manual { showBanner(uiText("清语 \(installed) 已是最新正式版")) }
            }
        } catch {
            if manual && !Task.isCancelled { showBanner(uiText("暂时无法检查更新，请稍后重试")) }
        }
    }

    func dismissUpdateSheet() {
        if !updateDownloadState.isActive && !updateDownloadState.isReady {
            dismissedUpdateTag = updateNotice?.tag_name
        }
        showUpdateSheet = false
    }

    func startUpdateDownload() {
        if updateDownloadState.isReady {
            applyReadyUpdate()
            return
        }
        guard !updateDownloadState.isActive, let release = updateNotice else { return }
        guard let targetApp = Self.updatableAppBundleURL() else {
            updateDownloadState = .failed(uiText("当前安装位置无法自动覆盖，请前往 GitHub 页面手动下载安装。"))
            return
        }
        guard let asset = release.preferredMacAsset else {
            updateDownloadState = .failed(uiText("未找到适用于当前系统的安装包，请前往 GitHub 页面手动下载。"))
            return
        }
        guard let checksums = release.checksumsAsset else {
            updateDownloadState = .failed(uiText("发布包缺少 SHA-256 校验文件，请前往 GitHub 页面手动下载。"))
            return
        }
        let allowLoopback = ReleaseNotice.envAPIBase() != nil
        guard let assetURL = URL(string: asset.browser_download_url),
              let sumsURL = URL(string: checksums.browser_download_url),
              ReleaseNotice.isAllowedDownloadURL(assetURL, allowLoopbackHTTP: allowLoopback),
              ReleaseNotice.isAllowedDownloadURL(sumsURL, allowLoopbackHTTP: allowLoopback) else {
            updateDownloadState = .failed(uiText("未找到适用于当前系统的安装包，请前往 GitHub 页面手动下载。"))
            return
        }

        cleanupUpdateWorkDir()
        let runID = UUID()
        let workDir = FileManager.default.temporaryDirectory
            .appendingPathComponent("qingyu-update-\(runID.uuidString)", isDirectory: true)
        let safeName = URL(fileURLWithPath: asset.name).lastPathComponent
        let dmgURL = workDir.appendingPathComponent(safeName.isEmpty ? "QingYu-update.dmg" : safeName)
        let expectedSize = asset.size
        let assetName = asset.name

        updateDownloadID = runID
        updateWorkDir = workDir
        updateDownloadState = .downloading(downloaded: 0, total: expectedSize)
        showUpdateSheet = true

        let reportProgress: @Sendable (UInt64, UInt64) -> Void = { [weak self] downloaded, total in
            let effectiveTotal = total > 0 ? total : expectedSize
            Task { @MainActor in
                guard let self, self.updateDownloadID == runID, self.updateDownloadState.isActive else { return }
                self.updateDownloadState = .downloading(downloaded: downloaded, total: effectiveTotal)
            }
        }

        updateDownloadTask?.cancel()
        updateDownloadTask = Task { [weak self] in
            var handedOff = false
            defer {
                if !handedOff {
                    try? FileManager.default.removeItem(at: workDir)
                }
            }
            do {
                try FileManager.default.createDirectory(at: workDir, withIntermediateDirectories: true)
                let metaSession = MacUpdater.ephemeralSession(allowLoopbackHTTP: allowLoopback)
                defer { metaSession.finishTasksAndInvalidate() }
                var sumReq = URLRequest(url: sumsURL, timeoutInterval: 20)
                sumReq.setValue("QingYu", forHTTPHeaderField: "User-Agent")
                let (sumData, sumResp) = try await metaSession.data(for: sumReq)
                try Task.checkCancellation()
                guard let sumHTTP = sumResp as? HTTPURLResponse, sumHTTP.statusCode == 200,
                      sumData.count <= 1024 * 1024,
                      let sumText = String(data: sumData, encoding: .utf8),
                      let expectedHash = ReleaseNotice.parseSHA256Sums(sumText, filename: assetName) else {
                    throw UpdateInstallError.missingChecksum
                }

                _ = try await MacUpdater.downloadFile(
                    from: assetURL,
                    to: dmgURL,
                    allowLoopbackHTTP: allowLoopback,
                    onProgress: reportProgress
                )
                try Task.checkCancellation()
                guard let self, self.updateDownloadID == runID else { return }
                self.updateDownloadState = .verifying

                let actualHash = try await Task.detached(priority: .userInitiated) {
                    try MacUpdater.sha256File(at: dmgURL)
                }.value
                try Task.checkCancellation()
                guard actualHash == expectedHash else {
                    throw UpdateInstallError.checksumMismatch
                }
                guard self.updateDownloadID == runID else { return }
                self.readyUpdateDMG = dmgURL
                self.readyUpdateTargetApp = targetApp
                self.updateDownloadTask = nil
                handedOff = true
                // With the sheet closed the user has moved on, perhaps to an unsaved draft. Let them choose when.
                if self.isDictationBusy || !self.showUpdateSheet {
                    self.updateDownloadState = .readyToInstall
                    return
                }
                await self.installVerifiedDMG(dmgURL: dmgURL, targetApp: targetApp, workDir: workDir, runID: runID)
            } catch is CancellationError {
                return
            } catch let err as URLError where err.code == .cancelled {
                return
            } catch {
                guard let self, self.updateDownloadID == runID else { return }
                let msg = Self.updateErrorMessage(for: error)
                self.updateDownloadState = .failed(msg)
                self.updateDownloadTask = nil
                self.updateWorkDir = nil
                self.readyUpdateDMG = nil
                self.readyUpdateTargetApp = nil
                self.showUpdateSheet = true
                self.showBanner(msg)
            }
        }
    }

    func applyReadyUpdate() {
        if isDictationBusy {
            showUpdateSheet = false
            showBanner(hasPrivateLeftovers && !hasActiveDictation && !editingHistory
                ? uiText("请先在历史记录页处理未完成的内容，再重启安装")
                : uiText("请先完成当前听写或编辑，再重启安装"))
            return
        }
        guard updateDownloadState.isReady,
              let dmgURL = readyUpdateDMG,
              let targetApp = readyUpdateTargetApp,
              let workDir = updateWorkDir,
              FileManager.default.fileExists(atPath: dmgURL.path) else {
            updateDownloadState = .idle
            startUpdateDownload()
            return
        }
        let runID = updateDownloadID
        updateDownloadTask?.cancel()
        updateDownloadTask = Task { [weak self] in
            guard let self else { return }
            await self.installVerifiedDMG(dmgURL: dmgURL, targetApp: targetApp, workDir: workDir, runID: runID)
        }
    }

    private func installVerifiedDMG(dmgURL: URL, targetApp: URL, workDir: URL, runID: UUID) async {
        var mountedPoint: URL?
        var scriptLaunched = false
        var deferredInstall = false
        defer {
            if !scriptLaunched {
                if let mp = mountedPoint {
                    Task.detached { MacUpdater.detachDMG(at: mp) }
                }
                if !deferredInstall {
                    try? FileManager.default.removeItem(at: workDir)
                    if updateWorkDir == workDir {
                        updateWorkDir = nil
                        readyUpdateDMG = nil
                        readyUpdateTargetApp = nil
                    }
                }
            }
        }
        do {
            updateDownloadState = .installing
            let expectedVersion = updateNotice?.tag_name
            let (mp, srcApp) = try await Task.detached(priority: .userInitiated) {
                let mp = try MacUpdater.mountDMG(at: dmgURL)
                do {
                    let app = try MacUpdater.findAppBundle(in: mp, expectedVersion: expectedVersion)
                    return (mp, app)
                } catch {
                    MacUpdater.detachDMG(at: mp)
                    throw error
                }
            }.value
            mountedPoint = mp
            try Task.checkCancellation()
            guard updateDownloadID == runID else { return }

            if !isDictationBusy { await dismissAllSheetsBeforeTermination() }
            guard updateDownloadID == runID else { return }
            if isDictationBusy {
                deferredInstall = true
                updateDownloadTask = nil
                updateDownloadState = .readyToInstall
                return
            }

            try MacUpdater.launchUpdaterScript(
                mountPoint: mp,
                sourceApp: srcApp,
                targetApp: targetApp,
                workDir: workDir
            )
            scriptLaunched = true
            launchingUpdater = true
            NSApp?.terminate(nil)

            // Fallback in case AppKit blocks termination unexpectedly.
            try? await Task.sleep(for: .seconds(5))
            guard updateDownloadID == runID else { return }
            launchingUpdater = false
            updateDownloadTask = nil
            updateWorkDir = nil
            readyUpdateDMG = nil
            readyUpdateTargetApp = nil
            let msg = uiText("无法自动退出以完成更新，请手动关闭窗口后前往 GitHub 页面下载安装。")
            updateDownloadState = .failed(msg)
            showUpdateSheet = true
            showBanner(msg)
        } catch is CancellationError {
            return
        } catch {
            guard updateDownloadID == runID else { return }
            let msg = Self.updateErrorMessage(for: error)
            updateDownloadState = .failed(msg)
            updateDownloadTask = nil
            showUpdateSheet = true
            showBanner(msg)
        }
    }

    private func dismissAllSheetsBeforeTermination() async {
        showUpdateSheet = false
        showOnboarding = false
        guard let app = NSApp else { return }
        for attempt in 0..<40 {
            var hasSheet = false
            for window in app.windows {
                window.preventsApplicationTerminationWhenModal = false
                if let sheet = window.attachedSheet {
                    hasSheet = true
                    sheet.preventsApplicationTerminationWhenModal = false
                    if attempt == 0 { window.endSheet(sheet) }
                }
            }
            if !hasSheet { return }
            try? await Task.sleep(for: .milliseconds(50))
        }
        for window in app.windows {
            window.preventsApplicationTerminationWhenModal = false
            window.attachedSheet?.preventsApplicationTerminationWhenModal = false
        }
    }

    private static func updateErrorMessage(for error: Error) -> String {
        switch error {
        case UpdateInstallError.missingChecksum:
            return uiText("发布包缺少 SHA-256 校验文件，请前往 GitHub 页面手动下载。")
        case UpdateInstallError.checksumMismatch:
            return uiText("安装包 SHA-256 校验失败，请重试或前往 GitHub 页面下载。")
        case UpdateInstallError.untrustedSignature:
            return uiText("安装包的开发者签名与当前版本不一致，已停止安装。请前往 GitHub 页面核对。")
        case UpdateInstallError.mountFailed, UpdateInstallError.missingAppInDMG:
            return uiText("无法挂载或读取更新镜像，请前往 GitHub 页面手动下载。")
        default:
            return uiText("下载失败：\(error.localizedDescription)")
        }
    }

    func cancelUpdateDownload() {
        updateDownloadID = UUID()
        updateDownloadTask?.cancel()
        updateDownloadTask = nil
        readyUpdateDMG = nil
        readyUpdateTargetApp = nil
        updateDownloadState = .idle
        cleanupUpdateWorkDir()
    }

    func cleanupUpdateWorkDir() {
        if let dir = updateWorkDir {
            try? FileManager.default.removeItem(at: dir)
            updateWorkDir = nil
        }
    }
}

struct UpdatePrompt: ViewModifier {
    @ObservedObject var viewModel: AppViewModel
    @AppStorage("automaticallyCheckForUpdates") private var automatic = true

    func body(content: Content) -> some View {
        let enabled = automatic && !viewModel.showOnboarding && viewModel.systemHooksEnabled && !AppViewModel.updatesViaStore
        content
            .task(id: enabled) {
                guard enabled else { return }
                while !Task.isCancelled {
                    await viewModel.checkForUpdates(manual: false)
                    do { try await Task.sleep(for: .seconds(3600)) } catch { return }
                }
            }
            .sheet(isPresented: $viewModel.showUpdateSheet) {
                if let release = viewModel.updateNotice {
                    UpdateSheetView(viewModel: viewModel, release: release)
                }
            }
    }
}

private struct UpdateSheetView: View {
    @ObservedObject var viewModel: AppViewModel
    let release: ReleaseNotice

    var body: some View {
        let notes = (release.body ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        let summary = notes.isEmpty ? uiText("前往 GitHub 查看更新说明并下载新版。") : String(notes.prefix(800))
        let canInstall = AppViewModel.updatableAppBundleURL() != nil && release.preferredMacAsset != nil
        let isWritable = AppViewModel.updatableAppBundleURL() != nil

        VStack(alignment: .leading, spacing: 14) {
            HStack(alignment: .firstTextBaseline) {
                Text(uiText("发现清语新版本 \(release.tag_name)"))
                    .font(.qingYu(.heading, weight: .bold))
                    .foregroundStyle(QingYuTheme.ink)
                Spacer()
                Text("\(AppViewModel.displayedVersion) → \(release.tag_name)")
                    .font(.qingYu(.caption, design: .rounded))
                    .foregroundStyle(QingYuTheme.inkTertiary)
            }

            ScrollView {
                Text(verbatim: summary)
                    .font(.qingYu(.action))
                    .foregroundStyle(QingYuTheme.inkSecondary)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .textSelection(.enabled)
            }
            .frame(minHeight: 76, maxHeight: 140)
            .padding(12)
            .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(QingYuTheme.surfaceSubtle))

            switch viewModel.updateDownloadState {
            case .idle:
                if !isWritable {
                    Text(uiText("当前安装位置无法自动覆盖，请前往 GitHub 页面手动下载安装。"))
                        .font(.qingYu(.note))
                        .foregroundStyle(QingYuTheme.ink)
                        .padding(10)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(RoundedRectangle(cornerRadius: 8).fill(QingYuTheme.warningSoft))
                        .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(QingYuTheme.warningBorder, lineWidth: 1))
                }
            case .downloading(let downloaded, let total):
                VStack(alignment: .leading, spacing: 6) {
                    if total > 0 {
                        ProgressView(value: Double(downloaded), total: Double(total))
                            .tint(QingYuTheme.accent)
                        Text(uiText("正在下载… \(ReleaseNotice.formatByteSize(downloaded)) / \(ReleaseNotice.formatByteSize(total))"))
                            .font(.qingYu(.note))
                            .foregroundStyle(QingYuTheme.inkSecondary)
                            .monospacedDigit()
                    } else {
                        ProgressView()
                            .progressViewStyle(.linear)
                            .tint(QingYuTheme.accent)
                        Text(uiText("正在下载… \(ReleaseNotice.formatByteSize(downloaded))"))
                            .font(.qingYu(.note))
                            .foregroundStyle(QingYuTheme.inkSecondary)
                            .monospacedDigit()
                    }
                }
            case .verifying:
                HStack(spacing: 8) {
                    ProgressView().controlSize(.small)
                    Text(uiText("正在校验 SHA-256…"))
                        .font(.qingYu(.note))
                        .foregroundStyle(QingYuTheme.inkSecondary)
                }
            case .readyToInstall:
                Text(uiText("新版本已下载并校验完成。因当前正在听写或编辑候选，已暂缓重启，请完成后点击「立即重启安装」。"))
                    .font(.qingYu(.note))
                    .foregroundStyle(QingYuTheme.ink)
                    .padding(10)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(RoundedRectangle(cornerRadius: 8).fill(QingYuTheme.successSoft))
                    .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(QingYuTheme.successBorder, lineWidth: 1))
            case .installing:
                HStack(spacing: 8) {
                    ProgressView().controlSize(.small)
                    Text(uiText("正在准备安装并重启…"))
                        .font(.qingYu(.note))
                        .foregroundStyle(QingYuTheme.success)
                }
            case .failed(let message):
                Text(message)
                    .font(.qingYu(.note))
                    .foregroundStyle(QingYuTheme.danger)
                    .padding(10)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(RoundedRectangle(cornerRadius: 8).fill(QingYuTheme.dangerSoft))
                    .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(QingYuTheme.dangerBorder, lineWidth: 1))
            }

            HStack(spacing: 8) {
                Spacer()
                switch viewModel.updateDownloadState {
                case .downloading:
                    secondarySheetButton(uiText("取消下载")) {
                        viewModel.cancelUpdateDownload()
                    }
                    primarySheetButton(uiText("后台下载")) {
                        viewModel.showUpdateSheet = false
                    }
                case .readyToInstall:
                    secondarySheetButton(uiText("暂不重启")) {
                        viewModel.showUpdateSheet = false
                    }
                    primarySheetButton(uiText("立即重启安装")) {
                        viewModel.applyReadyUpdate()
                    }
                case .verifying, .installing:
                    EmptyView()
                case .idle, .failed:
                    secondarySheetButton(uiText("稍后提醒")) {
                        viewModel.dismissUpdateSheet()
                    }
                    secondarySheetButton(uiText("前往 GitHub 页面")) {
                        NSWorkspace.shared.open(release.pageURL)
                    }
                    if canInstall {
                        primarySheetButton(viewModel.updateDownloadState == .idle ? uiText("下载并安装") : uiText("重试")) {
                            viewModel.startUpdateDownload()
                        }
                    }
                }
            }
        }
        .padding(22)
        .frame(width: 480)
        .fixedSize(horizontal: false, vertical: true)
        .background(QingYuTheme.surface)
        .interactiveDismissDisabled(viewModel.updateDownloadState == .installing || viewModel.updateDownloadState == .verifying)
    }

    private func primarySheetButton(_ title: String, action: @escaping () -> Void) -> some View {
        Button(title, action: action)
            .font(.qingYu(.action, weight: .semibold))
            .foregroundStyle(QingYuTheme.primaryInk)
            .padding(.horizontal, 13)
            .padding(.vertical, 7)
            .background(RoundedRectangle(cornerRadius: 8, style: .continuous).fill(QingYuTheme.primaryFill))
            .buttonStyle(.plain)
    }

    private func secondarySheetButton(_ title: String, action: @escaping () -> Void) -> some View {
        Button(title, action: action)
            .font(.qingYu(.action, weight: .medium))
            .foregroundStyle(QingYuTheme.ink)
            .padding(.horizontal, 12)
            .padding(.vertical, 7)
            .background(RoundedRectangle(cornerRadius: 8, style: .continuous).fill(QingYuTheme.surfaceSubtle))
            .overlay(RoundedRectangle(cornerRadius: 8, style: .continuous).strokeBorder(QingYuTheme.border, lineWidth: 1))
            .buttonStyle(.plain)
    }
}
