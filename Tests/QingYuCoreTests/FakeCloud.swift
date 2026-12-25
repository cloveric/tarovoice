import Foundation
@testable import QingYuCore

/// TaroVoice Cloud in memory: one owner, any number of devices. It follows the rules of the real server.
final class FakeCloud: URLProtocol, @unchecked Sendable {
    struct Record { var collection: String; var id: String; var seq: Int; var blob: String? }

    nonisolated(unsafe) static var records: [String: Record] = [:]
    nonisolated(unsafe) static var seq = 0
    nonisolated(unsafe) static var purged = 0
    nonisolated(unsafe) static var active = true
    nonisolated(unsafe) static var pageSize = 500
    nonisolated(unsafe) static var requests: [String] = []
    nonisolated(unsafe) static var brought: [String] = []
    /// The name of the key, and the key as the recovery code locked it.
    nonisolated(unsafe) static var key: (id: String, recovery: String)?
    /// The one device that waits for the key.
    nonisolated(unsafe) static var waiting: [String: String]?
    /// Answers instead of the server: status and body.
    nonisolated(unsafe) static var answer: ((URLRequest) -> (Int, String)?)?
    private static let lock = NSRecursiveLock()

    static let base = URL(string: "https://cloud.test")!

    static func start() {
        (records, seq, purged, active, pageSize, requests, answer) = ([:], 0, 0, true, 500, [], nil)
        (brought, key, waiting) = ([], nil, nil)
        CloudClient.protocols = [FakeCloud.self]
    }
    static func stop() { CloudClient.protocols = [] }

    override class func canInit(with request: URLRequest) -> Bool { request.url?.host == base.host }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func stopLoading() {}

    override func startLoading() {
        let (status, body) = Self.lock.withLock { Self.answer?(request) ?? Self.handle(request) }
        client?.urlProtocol(self, didReceive: HTTPURLResponse(url: request.url!, statusCode: status, httpVersion: nil, headerFields: nil)!, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: Data(body.utf8))
        client?.urlProtocolDidFinishLoading(self)
    }

    static func body(_ request: URLRequest) -> [String: Any] {
        guard let stream = request.httpBodyStream else { return [:] }
        stream.open()
        defer { stream.close() }
        var data = Data(), buffer = [UInt8](repeating: 0, count: 65536)
        while case let count = stream.read(&buffer, maxLength: buffer.count), count > 0 { data.append(contentsOf: buffer[..<count]) }
        return (try? JSONSerialization.jsonObject(with: data) as? [String: Any]) ?? [:]
    }

    private static func text(_ value: Any) -> String { String(decoding: try! JSONSerialization.data(withJSONObject: value), as: UTF8.self) }
    private static func show(_ record: Record) -> [String: Any] { ["collection": record.collection, "id": record.id, "seq": record.seq, "blob": record.blob ?? NSNull()] }

    private static func handle(_ request: URLRequest) -> (Int, String) {
        let parts = URLComponents(url: request.url!, resolvingAgainstBaseURL: true)!
        let query = Dictionary(uniqueKeysWithValues: (parts.queryItems ?? []).map { ($0.name, $0.value ?? "") })
        requests.append("\(request.httpMethod!) \(parts.path)")
        switch (request.httpMethod!, parts.path) {
        case ("GET", "/v1/sync"):
            let since = Int(query["since"] ?? "0")!, only = query["collection"]
            let reset = since > 0 && (since < purged || since > seq)
            let all = records.values.filter { $0.seq > (reset ? 0 : since) && (only == nil || $0.collection == only) }.sorted { $0.seq < $1.seq }
            let page = all.prefix(pageSize), more = all.count > page.count
            return (200, text(["reset": reset, "records": page.map(show), "seq": more ? page.last!.seq : seq, "more": more]))
        case ("POST", "/v1/sync"):
            guard active else { return (402, text(["error": "membership_required"])) }
            var results: [[String: Any]] = []
            for change in body(request)["changes"] as? [[String: Any]] ?? [] {
                let collection = change["collection"] as! String, id = change["id"] as! String, name = "\(collection) \(id)"
                if let old = records[name], old.seq != change["base"] as! Int, collection != "clipboard" {
                    results.append(["id": id, "conflict": show(old)])
                    continue
                }
                seq += 1
                records[name] = Record(collection: collection, id: id, seq: seq, blob: change["blob"] as? String)
                results.append(["id": id, "seq": seq])
            }
            return (200, text(["seq": seq, "results": results]))
        case ("PUT", "/v1/key"), ("POST", "/v1/key/reset"):
            let new = body(request) as! [String: String]
            if request.httpMethod == "PUT", let key, key.id != new["keyId"] { return (409, text(["error": "key_exists"])) }
            key = (new["keyId"]!, new["recovery"]!)
            return (204, "")
        case ("GET", "/v1/key/recovery"):
            guard let key else { return (404, text(["error": "no_key"])) }
            return (200, text(["keyId": key.id, "recovery": key.recovery]))
        case ("PUT", "/v1/key/request"):
            guard key != nil else { return (409, text(["error": "no_key"])) }
            waiting = body(request) as? [String: String]
            waiting!["name"] = String(request.value(forHTTPHeaderField: "Authorization")!.dropFirst("Bearer ".count))
            return (200, text([:] as [String: String]))
        case ("GET", "/v1/key/request"):
            guard let waiting else { return (404, text(["error": "no_request"])) }
            return (200, text(["answer": waiting["answer"] ?? NSNull(), "sealed": waiting["sealed"] ?? NSNull(), "keyId": waiting["sealed"] == nil ? NSNull() : key!.id, "by": waiting["by"] ?? NSNull()] as [String: Any]))
        case ("GET", "/v1/key/requests"):
            guard let waiting, waiting["sealed"] == nil else { return (200, text(["requests": [] as [Any]])) }
            let one: [String: Any] = ["deviceId": waiting["name"]!, "name": waiting["name"]!, "platform": "macos", "commitment": waiting["commitment"]!,
                                      "answered": waiting["answer"] == nil ? "no" : "here", "publicKey": waiting["publicKey"] ?? NSNull(), "number": waiting["number"] ?? NSNull()]
            return (200, text(["requests": [one]]))
        case ("PUT", "/v1/key/request/reveal"), ("POST", "/v1/key/requests/\(waiting?["name"] ?? "")/answer"), ("POST", "/v1/key/requests/\(waiting?["name"] ?? "")/approve"):
            let sent = body(request) as! [String: String]
            if let seen = sent["commitment"], seen != waiting!["commitment"] { return (404, text(["error": "no_request"])) }
            waiting!.merge(sent) { $1 }
            if parts.path.hasSuffix("/answer") { waiting!["by"] = String(request.value(forHTTPHeaderField: "Authorization")!.dropFirst("Bearer ".count)) }
            return (204, "")
        case ("DELETE", "/v1/key/request"):
            waiting = nil
            return (204, "")
        case ("POST", "/v1/membership/purchases"):
            let all = body(request)
            brought += (all["purchases"] as! [String]).map { "\(all["store"]!) \($0)" }
            return (200, #"{"active":true,"until":"2027-01-01T00:00:00.000Z","sources":[]}"#)
        case ("DELETE", "/v1/me"): return (204, "")
        default: return (404, text(["error": "not_found"]))
        }
    }
}
