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
    static let label = "tarovoice/v1/"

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
}

/// A device that is signed in and still needs the key. It sends `publicKey`, and any device that has the key locks the key for it.
public struct KeyRequest: Sendable {
    private let own: Curve25519.KeyAgreement.PrivateKey
    private let about: String

    public init(accountID: String, deviceID: String) { self.init(accountID: accountID, deviceID: deviceID, own: .init()) }
    init(accountID: String, deviceID: String, own: Curve25519.KeyAgreement.PrivateKey) { (self.own, about) = (own, "key-request/\(accountID)/\(deviceID)") }

    public var publicKey: Data { own.publicKey.rawRepresentation }

    public func receive(_ sealed: Data) throws -> AccountKey {
        guard sealed.count > 32 else { throw SyncError.unknownFormat }
        let from = Data(sealed.prefix(32))
        return try AccountKey(bytes: SyncCipher.open(Data(sealed.dropFirst(32)), with: Self.key(own, from, salt: from + publicKey), about: about))
    }

    /// On a device that has the key: only the device with this `publicKey` can open it.
    public static func seal(_ key: AccountKey, for publicKey: Data, accountID: String, deviceID: String) throws -> Data {
        let own = Curve25519.KeyAgreement.PrivateKey(), from = own.publicKey.rawRepresentation
        return try from + SyncCipher.seal(key.bytes, with: Self.key(own, publicKey, salt: from + publicKey), about: "key-request/\(accountID)/\(deviceID)")
    }

    private static func key(_ own: Curve25519.KeyAgreement.PrivateKey, _ other: Data, salt: Data) throws -> SymmetricKey {
        let shared = try own.sharedSecretFromKeyAgreement(with: .init(rawRepresentation: other))
        return SyncCipher.derive(shared.withUnsafeBytes { Data($0) }, "key-request/key", salt: salt)
    }
}

/// Signing in with the browser (RFC 7636). The code that comes back is only good together with `verifier`, which stays here.
public struct WebSignIn: Sendable {
    public enum Provider: String, Codable, CaseIterable, Sendable { case apple, google }
    public enum Failure: Error, Equatable { case cancelled, failed }

    public let provider: Provider
    public let redirect: String
    public let verifier = Self.newNumber().base64URL
    private let state = Self.newNumber().base64URL

    private static func newNumber() -> Data { SymmetricKey(size: .bits256).withUnsafeBytes { Data($0) } }

    public init(provider: Provider, redirect: String) { (self.provider, self.redirect) = (provider, redirect) }

    public func page(at base: URL) -> URL {
        var page = URLComponents(url: base.appendingPathComponent("v1/login"), resolvingAgainstBaseURL: true)!
        page.queryItems = [.init(name: "provider", value: provider.rawValue), .init(name: "redirect", value: redirect),
                           .init(name: "challenge", value: Data(SHA256.hash(data: Data(verifier.utf8))).base64URL), .init(name: "state", value: state)]
        return page.url!
    }

    /// What the browser brought back.
    public func code(from address: URL) throws -> String {
        let items = URLComponents(url: address, resolvingAgainstBaseURL: true)?.queryItems ?? []
        func value(_ name: String) -> String? { items.first { $0.name == name }?.value }
        guard address.absoluteString.hasPrefix(redirect + "?"), value("state") == state else { throw Failure.failed }
        guard let code = value("code") else { throw value("error") == "cancelled" ? Failure.cancelled : Failure.failed }
        return code
    }
}
