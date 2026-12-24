import CryptoKit
import Foundation

public enum SyncError: Error, Equatable {
    case notACode
    case unknownFormat
    /// Something between the two devices is not what it says it is.
    case notTheDevice
}

/// The encryption that every device of one owner uses. The server gets no key, no code and no text.
enum SyncCipher {
    private static let label = "tarovoice/v1/"

    static func derive(_ key: Data, _ purpose: String, length: Int = 32, salt: Data = Data()) -> SymmetricKey {
        HKDF<SHA256>.deriveKey(inputKeyMaterial: SymmetricKey(data: key), salt: salt, info: Data((label + purpose).utf8), outputByteCount: length)
    }

    /// Version, nonce, text, tag.
    static func seal(_ text: Data, with key: SymmetricKey, about: String) throws -> Data {
        try Data([1]) + ChaChaPoly.seal(text, using: key, authenticating: Data((label + about).utf8)).combined
    }

    static func open(_ sealed: Data, with key: SymmetricKey, about: String) throws -> Data {
        guard sealed.first == 1, sealed.count >= 29 else { throw SyncError.unknownFormat }
        return try ChaChaPoly.open(ChaChaPoly.SealedBox(combined: sealed.dropFirst()), using: key, authenticating: Data((label + about).utf8))
    }

    private static let letters = Array("0123456789ABCDEFGHJKMNPQRSTVWXYZ")

    static func newCode(_ length: Int) -> String {
        var random = SystemRandomNumberGenerator()
        let code = (0..<length).map { _ in letters[Int(random.next() as UInt8) & 31] }
        return stride(from: 0, to: length, by: 4).map { String(code[$0..<min($0 + 4, length)]) }.joined(separator: "-")
    }

    /// Letters that look like digits count as those.
    static func read(_ typed: String) throws -> Data {
        let clean = typed.uppercased().filter { !$0.isWhitespace && $0 != "-" }.map { $0 == "O" ? "0" : $0 == "I" || $0 == "L" ? "1" : $0 }
        guard !clean.isEmpty, clean.allSatisfy(letters.contains) else { throw SyncError.notACode }
        return Data(String(clean).utf8)
    }
}

extension Data {
    var base64URL: String {
        base64EncodedString().replacingOccurrences(of: "+", with: "-").replacingOccurrences(of: "/", with: "_").replacingOccurrences(of: "=", with: "")
    }

    public init?(base64URL text: String) {
        let plain = text.replacingOccurrences(of: "-", with: "+").replacingOccurrences(of: "_", with: "/")
        self.init(base64Encoded: plain + String(repeating: "=", count: (4 - plain.count % 4) % 4))
    }
}

/// Encrypts everything that is synchronized. Only the owner's devices have it.
public struct AccountKey: Equatable, Sendable {
    public let bytes: Data
    public let id: String

    public init(bytes: Data) throws {
        guard bytes.count == 32 else { throw SyncError.unknownFormat }
        self.bytes = bytes
        id = SyncCipher.derive(bytes, "key-id", length: 16).withUnsafeBytes { Data($0) }.base64URL
    }

    public static func new() -> AccountKey { try! AccountKey(bytes: SymmetricKey(size: .bits256).withUnsafeBytes { Data($0) }) }

    /// The owner writes it down: 28 characters, 140 bits.
    public static func newRecoveryCode() -> String { SyncCipher.newCode(28) }

    public func wrapped(with recoveryCode: String) throws -> Data {
        try SyncCipher.seal(bytes, with: SyncCipher.derive(SyncCipher.read(recoveryCode), "recovery"), about: "recovery")
    }

    public init(wrapped: Data, recoveryCode: String) throws {
        try self.init(bytes: SyncCipher.open(wrapped, with: SyncCipher.derive(SyncCipher.read(recoveryCode), "recovery"), about: "recovery"))
    }

    /// The same word has the same number on every device. Without the key nobody can tell which word it is.
    public func recordID(_ collection: SyncCollection, _ name: [String]) -> String {
        let mark = HMAC<SHA256>.authenticationCode(for: Data(([collection.rawValue] + name).joined(separator: "\0").utf8), using: SyncCipher.derive(bytes, "record-id"))
        return Data(mark.prefix(16)).base64URL
    }

    /// The length is rounded up to 64, so that it does not give a password away.
    public func encrypt(_ text: Data, _ collection: SyncCollection, id: String) throws -> Data {
        var padded = text + [0x80]
        padded.append(Data(count: (64 - padded.count % 64) % 64))
        return try SyncCipher.seal(padded, with: SyncCipher.derive(bytes, "records/\(collection.rawValue)"), about: "record/\(collection.rawValue)/\(id)")
    }

    public func decrypt(_ blob: Data, _ collection: SyncCollection, id: String) throws -> Data {
        let padded = try SyncCipher.open(blob, with: SyncCipher.derive(bytes, "records/\(collection.rawValue)"), about: "record/\(collection.rawValue)/\(id)")
        guard let end = padded.lastIndex(of: 0x80) else { throw SyncError.unknownFormat }
        return Data(padded[padded.startIndex..<end])
    }
}

public enum SyncCollection: String, Codable, Sendable { case clipboard, lexicon, memory }

public struct SyncDevice: Codable, Equatable, Sendable {
    public enum Platform: String, Codable, Sendable { case ios, android, macos, windows }
    public var name: String
    public var platform: Platform

    public init(name: String, platform: Platform) {
        // The server takes 60 characters, counted the way JavaScript does.
        var short = name.trimmingCharacters(in: .whitespacesAndNewlines).filter { !$0.isNewline }
        while short.utf16.count > 60 { short.removeLast() }
        self.name = short.isEmpty ? platform.rawValue : short
        self.platform = platform
    }

    fileprivate func mark(_ secret: Data, _ publicKey: Data) -> Data {
        var mac = HMAC<SHA256>(key: SyncCipher.derive(secret, "pairing/mark"))
        mac.update(data: publicKey)
        mac.update(data: Data("\(platform.rawValue)\0\(name)".utf8))
        return Data(mac.finalize())
    }
}

/// A device on its way in. It shows `code`, as a QR code and as 12 characters. The server only sees a number made from it.
/// The code proves to either side that the other one saw it, so the server cannot put itself between them.
public struct PairingOffer: Sendable {
    public let code: String
    public let device: SyncDevice
    private let own: Curve25519.KeyAgreement.PrivateKey

    public init(device: SyncDevice) { self.init(device: device, code: SyncCipher.newCode(12), own: .init()) }

    init(device: SyncDevice, code: String, own: Curve25519.KeyAgreement.PrivateKey) {
        (self.device, self.code, self.own) = (device, code, own)
    }

    /// What the phone scans.
    public var link: String { "tarovoice://pair/" + code.filter { $0 != "-" } }

    public struct Request: Codable, Equatable, Sendable {
        public var lookup, publicKey, mac: String
        public var device: SyncDevice
    }

    public func request() throws -> Request {
        let secret = try SyncCipher.read(code), publicKey = own.publicKey.rawRepresentation
        return Request(lookup: try Self.lookup(code), publicKey: publicKey.base64URL, mac: device.mark(secret, publicKey).base64URL, device: device)
    }

    public static func lookup(_ typedCode: String) throws -> String {
        SyncCipher.derive(try SyncCipher.read(typedCode), "pairing/lookup", length: 16).withUnsafeBytes { Data($0) }.base64URL
    }

    private static func key(_ shared: SharedSecret, _ secret: Data, from: Data, to: Data) -> SymmetricKey {
        SyncCipher.derive(shared.withUnsafeBytes { Data($0) } + secret, "pairing/key", salt: from + to)
    }

    public func receive(_ sealed: Data, accountID: String) throws -> AccountKey {
        guard sealed.count > 32 else { throw SyncError.unknownFormat }
        let from = Data(sealed.prefix(32))
        let shared = try own.sharedSecretFromKeyAgreement(with: .init(rawRepresentation: from))
        let key = try Self.key(shared, SyncCipher.read(code), from: from, to: own.publicKey.rawRepresentation)
        return try AccountKey(bytes: SyncCipher.open(Data(sealed.dropFirst(32)), with: key, about: "pairing/\(accountID)"))
    }

    /// On a device that is already in, once the owner typed or scanned the code and agreed.
    public static func letIn(_ found: Request, typedCode: String, key: AccountKey, accountID: String) throws -> Data {
        let secret = try SyncCipher.read(typedCode)
        guard let publicKey = Data(base64URL: found.publicKey), let mac = Data(base64URL: found.mac),
              HMAC<SHA256>.isValidAuthenticationCode(mac, authenticating: publicKey + Data("\(found.device.platform.rawValue)\0\(found.device.name)".utf8),
                                                     using: SyncCipher.derive(secret, "pairing/mark")) else { throw SyncError.notTheDevice }
        let own = Curve25519.KeyAgreement.PrivateKey(), from = own.publicKey.rawRepresentation
        let shared = try own.sharedSecretFromKeyAgreement(with: .init(rawRepresentation: publicKey))
        return try from + SyncCipher.seal(key.bytes, with: Self.key(shared, secret, from: from, to: publicKey), about: "pairing/\(accountID)")
    }
}
