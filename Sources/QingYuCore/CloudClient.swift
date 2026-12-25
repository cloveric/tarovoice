import Foundation

public struct CloudFailure: Error, Equatable, Sendable {
    /// 0: no answer.
    public var status: Int
    public var code: String

    public static let offline = CloudFailure(status: 0, code: "offline")
    /// The same question may get another answer a little later.
    var mayPass: Bool { status == 0 || status == 429 || status >= 500 }
}

public struct CloudMember: Decodable, Equatable, Sendable {
    public struct Membership: Decodable, Equatable, Sendable {
        public struct Source: Decodable, Equatable, Sendable {
            public var source: String
            public var until: Date
            public var renews: Bool
            public var active: Bool
            public init(source: String, until: Date, renews: Bool, active: Bool) {
                (self.source, self.until, self.renews, self.active) = (source, until, renews, active)
            }
        }
        public var active: Bool
        public var until: Date?
        public var sources: [Source]
        public init(active: Bool, until: Date?, sources: [Source]) { (self.active, self.until, self.sources) = (active, until, sources) }
    }
    public struct Device: Decodable, Equatable, Identifiable, Sendable {
        public var id: String
        public var name: String
        public var platform: String
        public var lastSeenAt: Date
        public var isThis: Bool
        public init(id: String, name: String, platform: String, lastSeenAt: Date, isThis: Bool) {
            (self.id, self.name, self.platform, self.lastSeenAt, self.isThis) = (id, name, platform, lastSeenAt, isThis)
        }
    }
    public var accountId: String
    public var keyId: String?
    public var membership: Membership
    public var devices: [Device]

    public init(accountId: String, keyId: String?, membership: Membership, devices: [Device]) {
        (self.accountId, self.keyId, self.membership, self.devices) = (accountId, keyId, membership, devices)
    }
}

public struct RemoteRecord: Decodable, Equatable, Sendable {
    public var collection: String
    public var id: String
    public var seq: Int
    /// nil: deleted.
    public var blob: String?
}

public struct SyncChange: Encodable, Equatable, Sendable {
    public var collection: SyncCollection
    public var id: String
    /// The version this device saw last. 0: none.
    public var base: Int
    public var blob: String?

    // The server wants to see an explicit null.
    public func encode(to encoder: Encoder) throws {
        var all = encoder.container(keyedBy: Keys.self)
        try all.encode(collection, forKey: .collection)
        try all.encode(id, forKey: .id)
        try all.encode(base, forKey: .base)
        try all.encode(blob, forKey: .blob)
    }
    private enum Keys: String, CodingKey { case collection, id, base, blob }
}

/// Talks to TaroVoice Cloud. Everything it sends about the owner's words is encrypted already.
public struct CloudClient: Sendable {
    public let base: URL
    private let session: URLSession
    private let streams: URLSession
    /// Tests answer the requests themselves.
    nonisolated(unsafe) static var protocols: [URLProtocol.Type] = []

    public init(base: URL) {
        self.base = base
        let quick = URLSessionConfiguration.ephemeral
        if !Self.protocols.isEmpty { quick.protocolClasses = Self.protocols }
        quick.timeoutIntervalForRequest = 20
        quick.httpShouldSetCookies = false
        session = URLSession(configuration: quick)
        let long = URLSessionConfiguration.ephemeral
        if !Self.protocols.isEmpty { long.protocolClasses = Self.protocols }
        // The server sends a sign of life every 25 seconds.
        long.timeoutIntervalForRequest = 70
        long.httpShouldSetCookies = false
        streams = URLSession(configuration: long)
    }

    static let decoder: JSONDecoder = {
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .custom {
            let text = try $0.singleValueContainer().decode(String.self)
            guard let date = try? Date(text, strategy: Date.ISO8601FormatStyle(includingFractionalSeconds: true)) else {
                throw DecodingError.dataCorrupted(.init(codingPath: $0.codingPath, debugDescription: "Not a date"))
            }
            return date
        }
        return decoder
    }()

    private func request(_ method: String, _ path: String, token: String?, body: (any Encodable)? = nil) throws -> URLRequest {
        var request = URLRequest(url: URL(string: path, relativeTo: base)!)
        request.httpMethod = method
        if let token { request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization") }
        if let body {
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
            request.httpBody = try JSONEncoder().encode(body)
        }
        return request
    }

    private struct Refusal: Decodable { var error: String }

    private func send(_ request: URLRequest) async throws -> Data {
        let (data, response): (Data, URLResponse)
        do { (data, response) = try await session.data(for: request) } catch {
            if Task.isCancelled { throw CancellationError() }
            throw CloudFailure.offline
        }
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        guard (200..<300).contains(status) else {
            // A page from somebody in between, such as a hotel's sign-in page, has no code.
            throw CloudFailure(status: status, code: (try? JSONDecoder().decode(Refusal.self, from: data))?.error ?? "unknown")
        }
        return data
    }

    private func read<T: Decodable>(_ data: Data) throws -> T {
        do { return try Self.decoder.decode(T.self, from: data) } catch { throw CloudFailure(status: 0, code: "unknown") }
    }

    // MARK: Signing in

    public struct Session: Decodable, Sendable { public var accountId, deviceId, deviceToken: String; public var keyId: String? }
    private struct SignIn: Encodable { var code, verifier: String; var device: SyncDevice }

    public func signIn(_ web: WebSignIn, code: String, device: SyncDevice) async throws -> Session {
        try read(await send(request("POST", "/v1/session/web", token: nil, body: SignIn(code: code, verifier: web.verifier, device: device))))
    }

    // MARK: Getting the key

    public struct KeyAnswer: Decodable, Sendable {
        public var answer, sealed, keyId: String?
        /// The name of the device that answered.
        public var by: String?
    }

    public func requestKey(_ commitment: Data, token: String) async throws {
        _ = try await send(request("PUT", "/v1/key/request", token: token, body: ["commitment": commitment.base64URL]))
    }
    /// nil: it took too long, or somebody ended it.
    public func keyAnswer(token: String) async throws -> KeyAnswer? {
        do { return try read(await send(request("GET", "/v1/key/request", token: token))) as KeyAnswer } catch let failure as CloudFailure where failure.code == "no_request" { return nil }
    }
    public func reveal(_ shown: KeyRequest.Shown, token: String) async throws {
        _ = try await send(request("PUT", "/v1/key/request/reveal", token: token, body: ["publicKey": shown.publicKey.base64URL, "number": shown.number.base64URL]))
    }
    public func endKeyRequest(token: String) async throws { _ = try await send(request("DELETE", "/v1/key/request", token: token)) }

    private struct Recovery: Decodable { var recovery: String }
    public func key(recoveryCode: String, token: String) async throws -> AccountKey {
        let found: Recovery = try read(await send(request("GET", "/v1/key/recovery", token: token)))
        guard let wrapped = Data(base64URL: found.recovery) else { throw SyncError.unknownFormat }
        return try AccountKey(wrapped: wrapped, recoveryCode: recoveryCode)
    }

    // MARK: Handing the key on, on a device that has it

    /// Another device of the owner that waits for the key.
    public struct Waiting: Decodable, Equatable, Identifiable, Sendable {
        public enum Answered: String, Decodable, Sendable { case no, here, elsewhere }
        public var deviceId, name, platform, commitment: String
        public var answered: Answered
        public var publicKey, number: String?
        public var id: String { deviceId }

        /// What it shows after it got the answer.
        public var shown: KeyRequest.Shown? {
            guard let publicKey = publicKey.flatMap(Data.init(base64URL:)), let number = number.flatMap(Data.init(base64URL:)) else { return nil }
            return KeyRequest.Shown(publicKey: publicKey, number: number)
        }
    }
    private struct Requests: Decodable { var requests: [Waiting] }

    public func waiting(token: String) async throws -> [Waiting] { (try read(await send(request("GET", "/v1/key/requests", token: token))) as Requests).requests }
    public func answer(_ grant: KeyRequest.Grant, _ device: String, token: String) async throws {
        _ = try await send(request("POST", "/v1/key/requests/\(device)/answer", token: token, body: ["answer": grant.answer.base64URL, "commitment": grant.commitment.base64URL]))
    }
    public func approve(_ sealed: Data, _ device: String, token: String) async throws {
        _ = try await send(request("POST", "/v1/key/requests/\(device)/approve", token: token, body: ["sealed": sealed.base64URL]))
    }

    private struct NewKey: Encodable { var keyId, recovery: String }
    /// The first device names the key. With the same key again: a new recovery code, and the old one is good for nothing.
    public func setKey(_ key: AccountKey, recoveryCode: String, token: String) async throws {
        _ = try await send(request("PUT", "/v1/key", token: token, body: NewKey(keyId: key.id, recovery: key.wrapped(with: recoveryCode).base64URL)))
    }
    /// All devices and the recovery code are gone. Everything on the server goes, and the other devices are signed out.
    public func startOver(with key: AccountKey, recoveryCode: String, token: String) async throws {
        _ = try await send(request("POST", "/v1/key/reset", token: token, body: NewKey(keyId: key.id, recovery: key.wrapped(with: recoveryCode).base64URL)))
    }

    // MARK: Signed in

    private struct Purchases: Encodable { var store: String; var purchases: [String] }
    /// What the store signed. The server looks at the signature, not at who brings it.
    public func bring(_ purchases: [String], from store: String, token: String) async throws -> CloudMember.Membership {
        try read(await send(request("POST", "/v1/membership/purchases", token: token, body: Purchases(store: store, purchases: purchases))))
    }

    public func deleteAccount(token: String) async throws { _ = try await send(request("DELETE", "/v1/me", token: token)) }

    public func member(token: String) async throws -> CloudMember { try read(await send(request("GET", "/v1/me", token: token))) }

    public func removeDevice(_ id: String, token: String) async throws { _ = try await send(request("DELETE", "/v1/devices/\(id)", token: token)) }

    public struct Page: Decodable, Sendable {
        public var reset: Bool
        public var records: [RemoteRecord]
        public var seq: Int
        public var more: Bool
    }
    /// - Parameter full: this is a later page of everything there is.
    public func pull(since: Int, only collection: SyncCollection? = nil, full: Bool = false, token: String) async throws -> Page {
        try read(await send(request("GET", "/v1/sync?since=\(since)" + (full ? "&full=true" : "") + (collection.map { "&collection=\($0.rawValue)" } ?? ""), token: token)))
    }

    public struct Pushed: Decodable, Sendable {
        public struct Result: Decodable, Sendable { public var id: String; public var seq: Int?; public var conflict: RemoteRecord? }
        public var seq: Int
        public var results: [Result]
    }
    private struct Push: Encodable { var keyId: String; var changes: [SyncChange] }
    public func push(_ changes: [SyncChange], keyID: String, token: String) async throws -> Pushed {
        try read(await send(request("POST", "/v1/sync", token: token, body: Push(keyId: keyID, changes: changes))))
    }

    public enum News: Sendable {
        case changed
        /// A device asks for the key, or got it.
        case keyRequest
    }
    /// Says when another device did something, and once at the start. Ends when the connection does.
    public func news(token: String) -> AsyncThrowingStream<News, Error> {
        AsyncThrowingStream { stream in
            let task = Task {
                do {
                    let (lines, response) = try await streams.bytes(for: request("GET", "/v1/events", token: token))
                    let status = (response as? HTTPURLResponse)?.statusCode ?? 0
                    guard status == 200 else { throw CloudFailure(status: status, code: "unknown") }
                    stream.yield(.changed)
                    var news = News.changed
                    for try await line in lines.lines {
                        if line.hasPrefix("event:") { news = line.hasSuffix("request") ? .keyRequest : .changed }
                        if line.hasPrefix("data:") { stream.yield(news) }
                    }
                    stream.finish()
                } catch { stream.finish(throwing: error) }
            }
            stream.onTermination = { _ in task.cancel() }
        }
    }
}
