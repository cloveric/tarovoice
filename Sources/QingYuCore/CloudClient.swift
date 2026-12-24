import Foundation

public struct CloudFailure: Error, Equatable, Sendable {
    /// 0: no answer.
    public var status: Int
    public var code: String

    public static let offline = CloudFailure(status: 0, code: "offline")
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

    /// The answer, or nil when the server says to wait.
    private func send(_ request: URLRequest) async throws -> Data? {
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
        return status == 202 ? nil : data
    }

    private func read<T: Decodable>(_ data: Data?) throws -> T {
        do { return try Self.decoder.decode(T.self, from: data ?? Data()) } catch { throw CloudFailure(status: 0, code: "unknown") }
    }

    // MARK: Signing in

    public struct Pairing: Decodable, Sendable { public var id, pollToken: String; public var expiresAt: Date }
    public struct Claim: Decodable, Sendable { public var accountId, deviceId, deviceToken, sealed: String }

    public func startPairing(_ offer: PairingOffer) async throws -> Pairing {
        try read(await send(request("POST", "/v1/pairings", token: nil, body: offer.request())))
    }

    /// nil: nobody agreed yet.
    public func claim(_ pairing: Pairing) async throws -> Claim? {
        guard let data = try await send(request("POST", "/v1/pairings/\(pairing.id)/claim", token: pairing.pollToken)) else { return nil }
        return try read(data) as Claim
    }

    // MARK: Signed in

    public func member(token: String) async throws -> CloudMember { try read(await send(request("GET", "/v1/me", token: token))) }

    public func removeDevice(_ id: String, token: String) async throws { _ = try await send(request("DELETE", "/v1/devices/\(id)", token: token)) }

    public struct Page: Decodable, Sendable {
        public var reset: Bool
        public var records: [RemoteRecord]
        public var seq: Int
        public var more: Bool
    }
    public func pull(since: Int, only collection: SyncCollection? = nil, token: String) async throws -> Page {
        try read(await send(request("GET", "/v1/sync?since=\(since)" + (collection.map { "&collection=\($0.rawValue)" } ?? ""), token: token)))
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

    /// Says when another device changed something. Ends when the connection does.
    public func changes(token: String) -> AsyncThrowingStream<Void, Error> {
        AsyncThrowingStream { stream in
            let task = Task {
                do {
                    let (lines, response) = try await streams.bytes(for: request("GET", "/v1/events", token: token))
                    let status = (response as? HTTPURLResponse)?.statusCode ?? 0
                    guard status == 200 else { throw CloudFailure(status: status, code: "unknown") }
                    stream.yield()
                    for try await line in lines.lines where line.hasPrefix("data:") { stream.yield() }
                    stream.finish()
                } catch { stream.finish(throwing: error) }
            }
            stream.onTermination = { _ in task.cancel() }
        }
    }
}
