import Foundation
import Darwin

// A redirect could forward the local path, transcript, or upload to another origin.
final class NoRedirectDelegate: NSObject, URLSessionTaskDelegate {
    func urlSession(_ session: URLSession, task: URLSessionTask,
                    willPerformHTTPRedirection response: HTTPURLResponse,
                    newRequest request: URLRequest, completionHandler: @escaping @Sendable (URLRequest?) -> Void) {
        completionHandler(nil)
    }
}

public enum EngineEndpoint {
    public static func loopback(_ url: URL) -> Bool {
        ["127.0.0.1", "localhost", "::1", "[::1]"].contains(url.host?.lowercased() ?? "")
    }

    public static func allowed(_ url: URL) -> Bool {
        guard let host = url.host, !host.isEmpty, url.user == nil, url.password == nil else { return false }
        if loopback(url) { return ["http", "https"].contains(url.scheme?.lowercased() ?? "") }
        // Refuse alternate localhost spellings rather than treating them as keyed HTTPS targets.
        let name = host.lowercased().trimmingCharacters(in: CharacterSet(charactersIn: "[]."))
        if name == "localhost" || name.hasSuffix(".localhost") { return false }
        var v4 = in_addr()
        if inet_aton(name, &v4) == 1, UInt32(bigEndian: v4.s_addr) >> 24 == 127 { return false }
        var v6 = in6_addr()
        if inet_pton(AF_INET6, name, &v6) == 1 {
            let bytes = withUnsafeBytes(of: v6) { Array($0) }
            if bytes.dropLast().allSatisfy({ $0 == 0 }) && bytes.last == 1 { return false }
            if bytes.prefix(10).allSatisfy({ $0 == 0 }), bytes[10] == 255, bytes[11] == 255, bytes[12] == 127 { return false }
        }
        return url.scheme?.lowercased() == "https"
    }

    /// Opens the connection while the user is still speaking, so that the upload does not wait for DNS and TLS.
    /// The request carries no audio, text, key or cookie. A failure only means the usual connection setup later.
    static func preconnect(_ endpoint: String, session: URLSession) async {
        let parts = endpoint.trimmingCharacters(in: .whitespacesAndNewlines)
            .split(separator: "/", maxSplits: 3, omittingEmptySubsequences: false)
        guard parts.count >= 3, let origin = URL(string: parts.prefix(3).joined(separator: "/") + "/"),
              allowed(origin), !loopback(origin) else { return }
        var req = URLRequest(url: origin, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 5)
        req.httpMethod = "HEAD"
        req.httpShouldHandleCookies = false
        _ = try? await session.data(for: req, delegate: NoRedirectDelegate())
    }

    /// True for RFC1918 LAN IPs (10/8, 172.16/12, 192.168/16), Tailscale CGNAT (100.64/10),
    /// and mDNS `.local` hostnames — used on mobile to reach a home Mac/Windows local ASR server.
    public static func privateLAN(_ url: URL) -> Bool {
        guard let host = url.host, !host.isEmpty else { return false }
        let name = host.lowercased().trimmingCharacters(in: CharacterSet(charactersIn: "[]."))
        if name.hasSuffix(".local") && name != "local" { return true }
        var v4 = in_addr()
        if inet_aton(name, &v4) == 1 {
            let ip = UInt32(bigEndian: v4.s_addr)
            let a = (ip >> 24) & 0xFF
            let b = (ip >> 16) & 0xFF
            if a == 10 { return true }
            if a == 172 && (16...31).contains(b) { return true }
            if a == 192 && b == 168 { return true }
            if a == 100 && (64...127).contains(b) { return true }
        }
        return false
    }

    /// Mobile-friendly endpoint check: permits standard `allowed(_:)` plus HTTP on private LAN / Tailscale.
    public static func allowedForMobile(_ url: URL) -> Bool {
        if allowed(url) { return true }
        guard url.user == nil, url.password == nil, privateLAN(url) else { return false }
        return ["http", "https"].contains(url.scheme?.lowercased() ?? "")
    }
}

extension ASREngineMode {
    /// Validate the configured template before substituting the Gemini model or adding Deepgram options.
    public func acceptsEndpoint(_ endpoint: String) -> Bool {
        let raw = endpoint.trimmingCharacters(in: .whitespacesAndNewlines)
        if self == .openAICompatibleCloud || self == .localQwenHTTP {
            guard let url = URL(string: raw), EngineEndpoint.allowed(url),
                  url.query == nil, url.fragment == nil else { return false }
            return self == .openAICompatibleCloud || EngineEndpoint.loopback(url)
        }
        if self == .aliyunQwen && raw == "https://dashscope-intl.aliyuncs.com/compatible-mode/v1/chat/completions" {
            return true
        }
        return raw == defaultConfig.endpoint
    }
}

public struct ASRResult: Equatable, Sendable {
    public let text: String
    public let latencyMs: Int
    public let engineLabel: String
    public let location: EngineLocation

    public init(text: String, latencyMs: Int, engineLabel: String, location: EngineLocation = .local) {
        self.text = text
        self.latencyMs = latencyMs
        self.engineLabel = engineLabel
        self.location = location
    }
}

public typealias ASRSecretResolver = @Sendable (_ mode: ASREngineMode, _ slot: SecretSlot, _ storage: CredentialStorageMode) -> String?
public typealias ASRSecretPresenceResolver = @Sendable (_ mode: ASREngineMode, _ slot: SecretSlot, _ storage: CredentialStorageMode) -> Bool

public struct ResolvedCloudCredentials: Sendable {
    public let primary: String?
    public let secondary: String?
    public let hasPrimary: Bool
    public let hasSecondary: Bool
    public let sourceLabel: String
    public let missingHint: String

    public init(
        primary: String? = nil,
        secondary: String? = nil,
        hasPrimary: Bool? = nil,
        hasSecondary: Bool? = nil,
        sourceLabel: String = uiText("未配置"),
        missingHint: String = uiText("请在「识别与润色」中粘贴 API Key")
    ) {
        let p = primary?.trimmingCharacters(in: .whitespacesAndNewlines)
        let s = secondary?.trimmingCharacters(in: .whitespacesAndNewlines)
        let cleanP = (p?.isEmpty == false) ? p : nil
        let cleanS = (s?.isEmpty == false) ? s : nil
        self.primary = cleanP
        self.secondary = cleanS
        self.hasPrimary = hasPrimary ?? (cleanP != nil)
        self.hasSecondary = hasSecondary ?? (cleanS != nil)
        self.sourceLabel = sourceLabel
        self.missingHint = missingHint
    }
}

public enum ASRError: LocalizedError, Equatable {
    case invalidEndpoint(String)
    case nonLoopbackLocalEndpoint(String)
    case missingAudioFile(String)
    case audioTooLarge(Int, Int)
    case emptyTranscript
    case externalUploadDisabled
    case missingAPIKeyEnv(String)
    case missingAPIKey(provider: String, hint: String)
    case serviceUnavailable(String)
    case timeout(Double)
    case serverError(Int, String)
    case invalidResponse

    public var errorDescription: String? {
        switch self {
        case .invalidEndpoint:
            return uiText("识别接口地址无效，请恢复默认接口或检查自定义地址")
        case .nonLoopbackLocalEndpoint(let host):
            return uiText("本地模式仅允许访问回环地址（127.0.0.1 / localhost），已拒绝：\(host)")
        case .missingAudioFile(let path):
            return uiText("找不到音频文件：\(path)")
        case .audioTooLarge(let actualMB, let maxMB):
            return uiText("音频文件过大（约 \(actualMB) MB，单次上限 \(maxMB) MB），请分段后再转写")
        case .emptyTranscript:
            return uiText("未检测到清晰语音，请靠近麦克风重试")
        case .externalUploadDisabled:
            return uiText("安全保护已生效：尚未开启向该在线服务发送音频的授权")
        case .missingAPIKeyEnv(let name):
            return uiText("未在环境变量中找到 API Key：\(name)（本应用不保存明文密钥）")
        case .missingAPIKey(let provider, let hint):
            return uiText("尚未配置「\(provider)」的 API Key：\(hint)")
        case .serviceUnavailable(let detail):
            return uiText("识别服务不可用：\(detail)")
        case .timeout(let sec):
            return uiText("识别请求超时（超过 \(Int(sec)) 秒），录音已暂存可重试")
        case .serverError(let code, let body):
            return uiText("识别服务返回错误（状态 \(code)）：\(body)")
        case .invalidResponse:
            return uiText("识别服务返回了无法解析的响应")
        }
    }
}

public protocol ASRTranscribing: Sendable {
    var displayName: String { get }
    var engineLocation: EngineLocation { get }
    func checkHealth() async -> EngineHealth
    func transcribe(audioFileURL: URL, contextHints: [String], language: String?) async throws -> ASRResult
}

/// Shared loopback transport for Qwen3-ASR, SenseVoice, Paraformer and X-ASR. Keep the original settings key.
/// Never modifies the server or sends audio outside localhost.
public final class LocalQwenASRClient: ASRTranscribing {
    public let baseURLString: String
    public let timeoutSeconds: Double
    private let session: URLSession

    public var displayName: String {
        Self.dedicatedName(baseURLString) ?? uiText("本机 Qwen3-ASR 0.6B")
    }
    public var engineLocation: EngineLocation { .local }

    public static let sharedAddress = "http://127.0.0.1:8412"
    public static let residentAddress = "http://127.0.0.1:18412"
    public static let senseVoiceAddress = "http://127.0.0.1:18413"
    public static func isSenseVoiceAddress(_ address: String) -> Bool {
        let value = address.trimmingCharacters(in: .whitespacesAndNewlines)
        return value == senseVoiceAddress || value == senseVoiceAddress + "/"
    }

    public static let xasrAddress = "http://127.0.0.1:18414"
    public static func isXASRAddress(_ address: String) -> Bool {
        let value = address.trimmingCharacters(in: .whitespacesAndNewlines)
        return value == xasrAddress || value == xasrAddress + "/"
    }

    public static let paraformerAddress = "http://127.0.0.1:18415"
    public static func isParaformerAddress(_ address: String) -> Bool {
        let value = address.trimmingCharacters(in: .whitespacesAndNewlines)
        return value == paraformerAddress || value == paraformerAddress + "/"
    }

    /// The model that has this port to itself. Nil for the shared Qwen port and custom addresses.
    public static func dedicatedName(_ address: String) -> String? {
        isXASRAddress(address) ? "X-ASR" : isParaformerAddress(address) ? "Paraformer" : isSenseVoiceAddress(address) ? "SenseVoice" : nil
    }

    /// Optional head start. The normal /transcribe call still owns the result.
    public func startXASRStream(_ file: URL,
                                onPreview: (@Sendable (String) async -> Void)? = nil) async {
        guard let base = try? validatedBaseURL(), EngineEndpoint.loopback(base),
              !shouldUseMultipartUpload(for: base) else { return }
        let status = await probe(base, expectAgent: false)
        guard status.isHealthy, status.isXASR, !Task.isCancelled,
              FileManager.default.fileExists(atPath: file.path) else { return }
        var req = URLRequest(url: base.appendingPathComponent("stream/start"), timeoutInterval: 2)
        req.httpMethod = "POST"
        req.setValue("application/json", forHTTPHeaderField: "Content-Type")
        req.httpBody = try? JSONEncoder().encode(["path": file.standardizedFileURL.path])
        guard let onPreview, status.supportsXASRPreview else {
            _ = try? await session.data(for: req, delegate: NoRedirectDelegate())
            return
        }
        req.timeoutInterval = 60
        req.setValue("application/x-ndjson", forHTTPHeaderField: "Accept")
        struct Partial: Decodable { let text: String }
        do {
            let (bytes, response) = try await session.bytes(for: req, delegate: NoRedirectDelegate())
            defer { bytes.task.cancel() }
            guard (response as? HTTPURLResponse)?.statusCode == 200,
                  response.mimeType == "application/x-ndjson" else { return }
            var line = Data()
            for try await byte in bytes {
                if byte == 10 {
                    guard !Task.isCancelled else { return }
                    if let update = try? JSONDecoder().decode(Partial.self, from: line) {
                        await onPreview(update.text)
                    }
                    line.removeAll(keepingCapacity: true)
                } else {
                    guard line.count < 4096 else { return }
                    line.append(byte)
                }
            }
        } catch { /* The final transcript is independent of this optional channel. */ }
    }

    private let localAgentEnabled: Bool
    public let allowPrivateLAN: Bool
    public let uploadAudioBytes: Bool

    public static func isDefaultAddress(_ address: String) -> Bool {
        guard let url = URL(string: address.trimmingCharacters(in: .whitespacesAndNewlines)),
              url.scheme?.lowercased() == "http", url.host == "127.0.0.1", url.port == 8412,
              url.user == nil, url.password == nil, url.query == nil, url.fragment == nil else { return false }
        return url.path.isEmpty || url.path == "/"
    }

    public init(baseURLString: String = LocalQwenASRClient.sharedAddress, timeoutSeconds: Double = 25,
                session: URLSession = .shared, localAgentEnabled: Bool = false, allowPrivateLAN: Bool = false,
                uploadAudioBytes: Bool = false) {
        self.localAgentEnabled = localAgentEnabled && Self.isDefaultAddress(baseURLString)
        self.allowPrivateLAN = allowPrivateLAN
        self.uploadAudioBytes = uploadAudioBytes
        self.baseURLString = baseURLString.trimmingCharacters(in: .whitespacesAndNewlines)
        self.timeoutSeconds = max(3, timeoutSeconds)
        self.session = session
    }

    private func shouldUseMultipartUpload(for base: URL) -> Bool {
        uploadAudioBytes || (allowPrivateLAN && !EngineEndpoint.loopback(base))
    }

    private struct MobileCapabilitiesReply: Decodable {
        var service: String?
        var ok: Bool?
        var state: String?
        var model: String?
        var max_bytes: Int?
        var max_duration_seconds: Int?
        var detail: String?
    }

    private struct MobileTranscribeReply: Decodable {
        var ok: Bool?
        var text: String?
        var model: String?
        var latency_ms: Int?
        var error: String?
    }

    private func validatedBaseURL() throws -> URL {
        guard let url = URL(string: baseURLString), let host = url.host?.lowercased() else {
            throw ASRError.invalidEndpoint(baseURLString)
        }
        let isAllowedHost = EngineEndpoint.loopback(url) || (allowPrivateLAN && EngineEndpoint.privateLAN(url))
        guard isAllowedHost else {
            throw ASRError.nonLoopbackLocalEndpoint(host)
        }
        let schemeOK = allowPrivateLAN ? EngineEndpoint.allowedForMobile(url) : EngineEndpoint.allowed(url)
        guard schemeOK, url.query == nil, url.fragment == nil else { throw ASRError.invalidEndpoint(baseURLString) }
        return url
    }

    private struct HealthReply: Decodable {
        var ok: Bool?
        var model: String?
        var preview: String?
        var service: String?
        var state: String?
    }

    // TaroBird's installer ships a plain-text health check. Its JSON service
    // identity lives on /status (also served with a text/plain content type).
    private struct TaroBirdStatus: Decodable {
        let service: String
        let format: Int
        let exiting: Bool?
        let modelPresent: Bool?
    }

    private func probe(_ base: URL, expectAgent: Bool) async -> EngineHealth {
        let start = Date()
        let port = base.port ?? (base.scheme == "https" ? 443 : 80)
        let address = "\(base.host ?? "127.0.0.1"):\(port)"
        func result(_ state: LocalServiceState, _ title: String, _ detail: String) -> EngineHealth {
            EngineHealth(isHealthy: state == .shared || state == .resident, title: title, detail: detail,
                         latencyMs: Int(Date().timeIntervalSince(start) * 1000), localState: state)
        }
        func conflict() -> EngineHealth {
            result(.conflict, uiText("端口冲突"), uiText("\(port) 已被其他服务占用或接口不兼容，请检查本机服务地址。"))
        }
        func get(_ route: String) async throws -> (Data, URLResponse) {
            let request = URLRequest(url: base.appendingPathComponent(route),
                                     cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: min(5, timeoutSeconds))
            return try await session.data(for: request, delegate: NoRedirectDelegate())
        }
        do {
            // Mobile LAN / Tailscale bridge exposes /v1/capabilities with WAV upload metadata.
            if allowPrivateLAN && !expectAgent {
                if let (capData, capResp) = try? await get("v1/capabilities"),
                   let capHTTP = capResp as? HTTPURLResponse,
                   capHTTP.statusCode != 404,
                   let cap = try? JSONDecoder().decode(MobileCapabilitiesReply.self, from: capData),
                   cap.service == "tarovoice-mobile-bridge-v1" {
                    if capHTTP.statusCode == 200, cap.ok == true {
                        let model = cap.model?.trimmingCharacters(in: .whitespacesAndNewlines)
                        let modelName = (model?.isEmpty == false ? model! : "Qwen3-ASR")
                        var health = result(.shared, uiText("电脑算力已就绪"), "\(modelName) · \(address)")
                        health.isSenseVoice = modelName.localizedCaseInsensitiveContains("sensevoice")
                        health.isParaformer = modelName.localizedCaseInsensitiveContains("paraformer")
                        return health
                    }
                    switch cap.state {
                    case "offline":
                        return result(.offline, uiText("电脑语音服务未启动"), cap.detail ?? uiText("桥接已连通，但电脑本机 8412 服务未运行"))
                    case "loading", "starting":
                        return result(.loading, uiText("电脑正在加载模型"), uiText("桥接已连通，模型加载完成后会自动就绪。"))
                    case "failed", "error":
                        return result(.failed, uiText("电脑模型异常"), cap.detail ?? uiText("请检查电脑端本机语音服务。"))
                    default:
                        return result(.busy, uiText("电脑服务未就绪"), cap.detail ?? uiText("\(address) 暂未就绪。"))
                    }
                }
            }
            let (data, response) = try await get("health")
            guard let http = response as? HTTPURLResponse else { return conflict() }
            let dedicated = Self.dedicatedName(base.absoluteString)
            if !expectAgent, dedicated == nil, http.statusCode == 200,
               String(decoding: data, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines) == "ok" {
                // Do not mistake a generic "ok" from an unrelated process for an ASR server.
                let status: Data
                let metadata: URLResponse
                do {
                    try Task.checkCancellation()
                    (status, metadata) = try await get("status")
                } catch {
                    return result(.busy, uiText("服务未响应"), uiText("\(address) 暂时无法确认服务状态，稍后自动重试。"))
                }
                guard let code = (metadata as? HTTPURLResponse)?.statusCode else { return conflict() }
                if code >= 500 || code == 429 {
                    return result(.busy, uiText("服务未就绪"), uiText("\(address) 暂未就绪，稍后自动重试。"))
                }
                guard code == 200, let info = try? JSONDecoder().decode(TaroBirdStatus.self, from: status),
                      info.service == "tarobot-qwen3-asr", info.format == 1 else {
                    return result(.conflict, uiText("服务待确认"), uiText("\(port) 返回了 ok，但未能确认是 TaroBird 的千问服务。"))
                }
                if info.exiting == true {
                    return result(.loading, uiText("服务正在重启"), uiText("TaroBird 正在重启本机千问，稍后自动重试。"))
                }
                if info.modelPresent == false {
                    return result(.failed, uiText("未找到模型"), uiText("请在 TaroBird 中检查本机千问模型。"))
                }
                return result(.shared, uiText("共用 TaroBird"), "TaroBird · Qwen3-ASR · \(address)")
            }
            let reply = try? JSONDecoder().decode(HealthReply.self, from: data)
            let isAgent = reply?.service == "qingyu-local-v1"
            if expectAgent && !isAgent { return conflict() }
            if http.statusCode == 503 || http.statusCode == 200 {
                if let reply, reply.ok == false || http.statusCode == 503 {
                    switch reply.state {
                    case "failed", "error":
                        return result(.failed, uiText("模型加载失败"), uiText("请核对本机模型和运行环境，修复后重新启动服务。"))
                    case "standby":
                        return result(.loading, uiText("正在切换服务"), uiText("清语正在等待已有服务，稍后自动重试。"))
                    case "loading", "starting", "warming":
                        return result(.loading, uiText("正在加载模型"), uiText("服务已启动，模型加载完成后会自动连接。"))
                    default:
                        return result(.busy, uiText("服务未就绪"), uiText("\(address) 暂未就绪，稍后自动重试。"))
                    }
                }
            }
            if http.statusCode >= 500 || http.statusCode == 429 {
                return result(.busy, uiText("服务暂不可用"), uiText("\(address) 返回 HTTP \(http.statusCode)，请稍后重试。"))
            }
            guard http.statusCode == 200, let reply, reply.ok == true else { return conflict() }
            guard let model = reply.model?.trimmingCharacters(in: .whitespacesAndNewlines), !model.isEmpty else {
                return result(.conflict, uiText("服务待确认"), uiText("\(port) 未返回模型名称，请核对是否为本机语音服务。"))
            }
            let name = URL(fileURLWithPath: model).lastPathComponent
            let normalized = model.lowercased().filter { $0 != "-" && $0 != "_" }
            let isSenseVoice = normalized.contains("sensevoice")
            let isParaformer = normalized.contains("paraformer")
            let sharedQwen = model.localizedCaseInsensitiveContains("qwen") && model.localizedCaseInsensitiveContains("asr")
            let xasr = reply.service == "qingyu-xasr-v1" && normalized.hasPrefix("xasr")
            let found = xasr ? "X-ASR" : isParaformer ? "Paraformer" : isSenseVoice ? "SenseVoice" : nil
            if (dedicated != nil && dedicated != found) ||
                (Self.isDefaultAddress(base.absoluteString) && !isAgent && !sharedQwen && found == nil) {
                return result(.conflict, uiText("服务待确认"), uiText("\(port) 返回了其他模型，请检查服务地址或模型名称。"))
            }
            var health = result(isAgent ? .resident : .shared, isAgent ? uiText("清语常驻中") : uiText("本机已就绪"), "\(name) · \(address)")
            health.isSenseVoice = isSenseVoice
            health.isXASR = xasr
            health.isParaformer = isParaformer
            health.supportsXASRPreview = xasr && reply.preview == "ndjson-v1"
            return health
        } catch let err as URLError where [.cannotConnectToHost, .cannotFindHost].contains(err.code) {
            return result(.offline, uiText("服务未启动"), uiText("未连接到 \(address)"))
        } catch {
            return result(.busy, uiText("服务未响应"), uiText("\(address) 暂未响应，稍后自动重试。"))
        }
    }

    public func checkAgentPort() async -> EngineHealth {
        await probe(URL(string: Self.residentAddress)!, expectAgent: true)
    }

    private func resolve(_ base: URL) async -> (URL, EngineHealth) {
        let primary = await probe(base, expectAgent: false)
        guard localAgentEnabled, primary.localState == .offline || primary.localState == .conflict else {
            return (base, primary)
        }
        let agent = await checkAgentPort()
        if primary.localState == .conflict {
            guard agent.isHealthy else { return (base, primary) }
            var available = agent
            available.localState = .residentWithConflict
            available.title = uiText("常驻可用 · 8412 冲突")
            available.detail = uiText("8412 接口不兼容，已使用清语常驻服务 18412。")
            return (URL(string: Self.residentAddress)!, available)
        }
        return (URL(string: Self.residentAddress)!, agent)
    }

    public func checkHealth() async -> EngineHealth {
        do { return await resolve(try validatedBaseURL()).1 }
        catch {
            return EngineHealth(isHealthy: false, title: uiText("地址无效"), detail: error.localizedDescription, localState: .failed)
        }
    }

    public func transcribe(audioFileURL: URL, contextHints: [String], language: String?) async throws -> ASRResult {
        let path = audioFileURL.standardizedFileURL.path
        guard FileManager.default.fileExists(atPath: path) else {
            throw ASRError.missingAudioFile(path)
        }

        var base = try validatedBaseURL()
        var label = displayName
        var words: [String] = []
        if localAgentEnabled || Self.isDefaultAddress(baseURLString) || Self.dedicatedName(baseURLString) != nil {
            let (endpoint, status) = await resolve(base)
            try Task.checkCancellation()
            guard status.isHealthy else { throw ASRError.serviceUnavailable(status.detail) }
            base = endpoint
            label = status.modelLabel ?? displayName
            // Only the Qwen model reads a word list.
            if !status.isSenseVoice && !status.isXASR && !status.isParaformer { words = contextHints }
        }
        if shouldUseMultipartUpload(for: base) {
            return try await postMultipartWAV(audioFileURL: audioFileURL, to: base, label: label)
        }
        do {
            return try await post(path: path, words: words, to: base, label: label)
        } catch ASRError.serverError(503, "model not ready")
                    where localAgentEnabled && base.absoluteString == Self.residentAddress {
            // The worker can yield between its health reply and accepting this POST.
            // Only replay a known rejection, never an ambiguous timeout or lost response.
            try Task.checkCancellation()
            let shared = try validatedBaseURL()
            let status = await probe(shared, expectAgent: false)
            try Task.checkCancellation()
            guard status.localState == .shared else { throw ASRError.serviceUnavailable(status.detail) }
            return try await post(path: path, words: words, to: shared, label: status.modelLabel ?? displayName)
        }
    }

    private func postMultipartWAV(audioFileURL: URL, to base: URL, label: String) async throws -> ASRResult {
        let wavData = try Data(contentsOf: audioFileURL)
        guard !wavData.isEmpty else {
            throw ASRError.missingAudioFile(audioFileURL.path)
        }
        let url = base.appendingPathComponent("v1").appendingPathComponent("transcribe")
        let boundary = "TaroVoiceBoundary-\(UUID().uuidString.replacingOccurrences(of: "-", with: ""))"
        var body = Data()
        body.append("--\(boundary)\r\n".data(using: .utf8)!)
        body.append("Content-Disposition: form-data; name=\"file\"; filename=\"audio.wav\"\r\n".data(using: .utf8)!)
        body.append("Content-Type: audio/wav\r\n\r\n".data(using: .utf8)!)
        body.append(wavData)
        body.append("\r\n--\(boundary)--\r\n".data(using: .utf8)!)

        var req = URLRequest(url: url)
        req.httpMethod = "POST"
        req.timeoutInterval = max(timeoutSeconds, 30)
        req.setValue("multipart/form-data; boundary=\(boundary)", forHTTPHeaderField: "Content-Type")
        req.httpBody = body

        let start = Date()
        let data: Data
        let response: URLResponse
        do {
            (data, response) = try await session.data(for: req, delegate: NoRedirectDelegate())
        } catch let err as URLError {
            if err.code == .timedOut {
                throw ASRError.timeout(timeoutSeconds)
            }
            if err.code == .cannotConnectToHost || err.code == .networkConnectionLost || err.code == .cannotFindHost {
                throw ASRError.serviceUnavailable(uiText("无法连接电脑语音桥接服务 \(base.absoluteString)，请确认电脑已启动移动端适配桥接"))
            }
            throw err
        }
        let latency = Int(Date().timeIntervalSince(start) * 1000)
        guard let http = response as? HTTPURLResponse else {
            throw ASRError.invalidResponse
        }

        if let parsed = try? JSONDecoder().decode(MobileTranscribeReply.self, from: data) {
            if http.statusCode == 200, parsed.ok != false {
                let text = parsed.text?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
                guard !text.isEmpty else { throw ASRError.emptyTranscript }
                let model = parsed.model?.trimmingCharacters(in: .whitespacesAndNewlines)
                let engineLabel = (model?.isEmpty == false) ? uiText("电脑 · \(model!)") : label
                return ASRResult(text: text, latencyMs: latency, engineLabel: engineLabel, location: .local)
            }
            let errText = parsed.error ?? ""
            if errText.lowercased().contains("empty transcript") || http.statusCode == 422 {
                throw ASRError.emptyTranscript
            }
            throw ASRError.serverError(http.statusCode, errText.isEmpty ? "HTTP \(http.statusCode)" : errText)
        }

        let raw = String(data: data, encoding: .utf8)?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        if http.statusCode == 200 {
            guard !raw.isEmpty else { throw ASRError.emptyTranscript }
            return ASRResult(text: raw, latencyMs: latency, engineLabel: label, location: .local)
        }
        if raw.lowercased().contains("empty transcript") || http.statusCode == 422 {
            throw ASRError.emptyTranscript
        }
        throw ASRError.serverError(http.statusCode, raw.isEmpty ? "HTTP \(http.statusCode)" : raw)
    }

    private func post(path: String, words: [String], to base: URL, label: String) async throws -> ASRResult {
        let url = base.appendingPathComponent("transcribe")
        var req = URLRequest(url: url)
        req.httpMethod = "POST"
        req.timeoutInterval = timeoutSeconds
        req.setValue("application/json", forHTTPHeaderField: "Content-Type")

        var payload: [String: Any] = ["path": path]
        if !words.isEmpty { payload["words"] = words }
        req.httpBody = try JSONSerialization.data(withJSONObject: payload)

        let start = Date()
        let data: Data
        let response: URLResponse
        do {
            (data, response) = try await session.data(for: req, within: timeoutSeconds)
        } catch let err as URLError {
            if err.code == .timedOut {
                throw ASRError.timeout(timeoutSeconds)
            }
            if err.code == .cannotConnectToHost || err.code == .networkConnectionLost || err.code == .cannotFindHost {
                throw ASRError.serviceUnavailable(uiText("无法连接 \(base.absoluteString)，请确认本机语音服务正在运行"))
            }
            throw err
        }
        let latency = Int(Date().timeIntervalSince(start) * 1000)

        guard let http = response as? HTTPURLResponse else {
            throw ASRError.invalidResponse
        }

        var body = String(data: data, encoding: .utf8)?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        if http.statusCode == 200 {
            // The protocol is plain text. Never type another service's JSON or web page as speech.
            switch http.mimeType?.lowercased() {
            case "text/html": throw ASRError.invalidResponse
            case "application/json":
                guard let reply = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
                      let text = reply["text"] as? String else { throw ASRError.invalidResponse }
                body = text.trimmingCharacters(in: .whitespacesAndNewlines)
            default: break
            }
            guard !body.isEmpty else { throw ASRError.emptyTranscript }
            let model = http.value(forHTTPHeaderField: "X-ASR-Model")
            let name = ["SenseVoice", "X-ASR", "Paraformer"].contains(model) ? model : nil
            return ASRResult(text: body, latencyMs: latency, engineLabel: name ?? label, location: .local)
        }

        if body.lowercased().contains("empty transcript") ||
            (http.statusCode == 422 && body.lowercased() == "no speech recognized") {
            throw ASRError.emptyTranscript
        }
        throw ASRError.serverError(http.statusCode, body.isEmpty ? uiText("无响应内容") : body)
    }
}

/// Guarded OpenAI-compatible audio transcription client (OpenAI, Groq, or custom compatible server).
/// Blocks external uploads unless explicitly consented and never sends API keys over plaintext loopback HTTP.
public final class OpenAICompatibleASRClient: ASRTranscribing {
    public let endpoint: String
    public let model: String
    public let apiKeyEnvVar: String
    public let allowExternalUpload: Bool
    public let timeoutSeconds: Double
    public let providerTitle: String
    public let defaultLanguage: String?
    private let fixedProvider: ASREngineMode?
    public let allowLoopbackWithoutKey: Bool
    private let credentials: ResolvedCloudCredentials?
    private let session: URLSession

    public var displayName: String {
        model.isEmpty ? providerTitle : "\(providerTitle) (\(model))"
    }
    public var engineLocation: EngineLocation {
        if allowLoopbackWithoutKey, let url = URL(string: endpoint), EngineEndpoint.loopback(url) {
            return .local
        }
        return .cloud
    }

    public init(
        endpoint: String,
        model: String,
        apiKeyEnvVar: String,
        allowExternalUpload: Bool,
        timeoutSeconds: Double = 25,
        session: URLSession = .shared,
        providerTitle: String = uiText("在线 ASR"),
        defaultLanguage: String? = nil,
        credentials: ResolvedCloudCredentials? = nil,
        allowLoopbackWithoutKey: Bool = false,
        fixedProvider: ASREngineMode? = nil
    ) {
        self.endpoint = endpoint.trimmingCharacters(in: .whitespacesAndNewlines)
        self.model = model.trimmingCharacters(in: .whitespacesAndNewlines)
        self.apiKeyEnvVar = apiKeyEnvVar.trimmingCharacters(in: .whitespacesAndNewlines)
        self.allowExternalUpload = allowExternalUpload
        self.timeoutSeconds = max(5, timeoutSeconds)
        self.session = session
        self.providerTitle = providerTitle
        let lang = defaultLanguage?.trimmingCharacters(in: .whitespacesAndNewlines)
        self.defaultLanguage = (lang?.isEmpty == false) ? lang : nil
        self.credentials = credentials
        self.allowLoopbackWithoutKey = allowLoopbackWithoutKey
        self.fixedProvider = fixedProvider
    }

    private func resolveKey() -> (key: String, hasKey: Bool, source: String, hint: String, legacyEnv: Bool) {
        if let credentials {
            return (credentials.primary ?? "", credentials.hasPrimary, credentials.sourceLabel, credentials.missingHint, false)
        }
        let val = ProcessInfo.processInfo.environment[apiKeyEnvVar]?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        return (val, !val.isEmpty, uiText("环境变量 \(apiKeyEnvVar)"), uiText("未检测到环境变量 \(apiKeyEnvVar)"), true)
    }

    public func checkHealth() async -> EngineHealth {
        guard (fixedProvider ?? .openAICompatibleCloud).acceptsEndpoint(endpoint), let url = URL(string: endpoint),
              (allowLoopbackWithoutKey || (!EngineEndpoint.loopback(url) && url.scheme?.lowercased() == "https")) else {
            let hint = allowLoopbackWithoutKey ? uiText("请使用 HTTPS 接口地址（或回环 127.0.0.1）") : uiText("请使用 HTTPS 接口地址")
            return EngineHealth(isHealthy: false, location: engineLocation, title: uiText("地址无效"), detail: hint)
        }
        if EngineEndpoint.loopback(url) && allowLoopbackWithoutKey {
            return EngineHealth(isHealthy: true, location: .local, title: uiText("本机兼容待调用"), detail: "\(url.host ?? "127.0.0.1") · \(model)")
        }
        guard allowExternalUpload else {
            return EngineHealth(isHealthy: false, location: .cloud, title: uiText("外发已锁定"), detail: uiText("请开启「允许向 \(providerTitle) 上传音频」"))
        }
        let resolved = resolveKey()
        if resolved.hasKey {
            return EngineHealth(isHealthy: true, location: .cloud, title: uiText("云端待调用"), detail: "\(resolved.source) · \(model)")
        }
        return EngineHealth(isHealthy: false, location: .cloud, title: uiText("缺少密钥"), detail: resolved.hint)
    }

    public func transcribe(audioFileURL: URL, contextHints: [String], language: String?) async throws -> ASRResult {
        guard (fixedProvider ?? .openAICompatibleCloud).acceptsEndpoint(endpoint), let url = URL(string: endpoint),
              (allowLoopbackWithoutKey || (!EngineEndpoint.loopback(url) && url.scheme?.lowercased() == "https")) else {
            if !allowExternalUpload {
                throw ASRError.externalUploadDisabled
            }
            throw ASRError.invalidEndpoint(endpoint)
        }
        let isLoopback = allowLoopbackWithoutKey && EngineEndpoint.loopback(url)
        if !isLoopback && !allowExternalUpload {
            throw ASRError.externalUploadDisabled
        }

        var key = ""
        if !isLoopback {
            let resolved = resolveKey()
            guard !resolved.key.isEmpty else {
                if resolved.legacyEnv { throw ASRError.missingAPIKeyEnv(apiKeyEnvVar) }
                throw ASRError.missingAPIKey(provider: providerTitle, hint: resolved.hint)
            }
            key = resolved.key
        }

        let audioData = try CloudASRSupport.readAudioData(at: audioFileURL)
        let (mime, format) = CloudASRSupport.mimeType(for: audioFileURL)
        let safeFilename = "audio." + format
        let boundary = "Boundary-\(UUID().uuidString)"
        var body = Data()

        func appendField(_ name: String, _ value: String) {
            body.append("--\(boundary)\r\n".data(using: .utf8)!)
            body.append("Content-Disposition: form-data; name=\"\(name)\"\r\n\r\n".data(using: .utf8)!)
            body.append("\(value)\r\n".data(using: .utf8)!)
        }

        appendField("model", model)
        let effectiveLang = (language?.isEmpty == false) ? language : defaultLanguage
        if let effectiveLang, !effectiveLang.isEmpty { appendField("language", effectiveLang) }
        if !contextHints.isEmpty {
            appendField("prompt", "常用词条：" + contextHints.prefix(30).joined(separator: "、"))
        }

        body.append("--\(boundary)\r\n".data(using: .utf8)!)
        body.append("Content-Disposition: form-data; name=\"file\"; filename=\"\(safeFilename)\"\r\n".data(using: .utf8)!)
        body.append("Content-Type: \(mime)\r\n\r\n".data(using: .utf8)!)
        body.append(audioData)
        body.append("\r\n--\(boundary)--\r\n".data(using: .utf8)!)

        var req = URLRequest(url: url)
        req.httpMethod = "POST"
        req.timeoutInterval = timeoutSeconds
        if !key.isEmpty {
            req.setValue("Bearer \(key)", forHTTPHeaderField: "Authorization")
        }
        req.setValue("multipart/form-data; boundary=\(boundary)", forHTTPHeaderField: "Content-Type")
        req.httpBody = body

        let (data, _, latency) = try await CloudASRSupport.perform(req, session: session, timeoutSeconds: timeoutSeconds, secrets: [key])
        if let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
           let text = obj["text"] as? String {
            let clean = text.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !clean.isEmpty else { throw ASRError.emptyTranscript }
            return ASRResult(text: clean, latencyMs: latency, engineLabel: displayName, location: isLoopback ? .local : .cloud)
        }
        throw ASRError.invalidResponse
    }
}

extension URLSession {
    /// `URLRequest.timeoutInterval` only measures silence. This also ends a reply that trickles in forever.
    func data(for request: URLRequest, within seconds: Double) async throws -> (Data, URLResponse) {
        try await withThrowingTaskGroup(of: (Data, URLResponse).self) { group in
            group.addTask { try await self.data(for: request, delegate: NoRedirectDelegate()) }
            group.addTask {
                // Leave the ordinary timeout to URLSession when nothing arrives at all.
                try await Task.sleep(for: .seconds(seconds + 1))
                throw URLError(.timedOut)
            }
            defer { group.cancelAll() }
            guard let first = try await group.next() else { throw URLError(.timedOut) }
            return first
        }
    }
}
