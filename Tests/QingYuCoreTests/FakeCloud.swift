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
    /// Answers instead of the server: status and body.
    nonisolated(unsafe) static var answer: ((URLRequest) -> (Int, String)?)?
    private static let lock = NSRecursiveLock()

    static let base = URL(string: "https://cloud.test")!

    static func start() {
        (records, seq, purged, active, pageSize, requests, answer) = ([:], 0, 0, true, 500, [], nil)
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
        default: return (404, text(["error": "not_found"]))
        }
    }
}
