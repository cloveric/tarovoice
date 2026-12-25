import Foundation

extension CloudClient {
    /// How far a new device is with getting the key.
    public enum Asking: Equatable, Sendable {
        case waiting
        /// The owner compares them with the ones on the device that has the key.
        case digits(String)
        /// No phone has made the key yet.
        case nobodyHasOne
    }

    /// Asks the owner's other devices for the key, and waits for ten minutes at most.
    /// nil: it took too long, or somebody ended it.
    @MainActor public func askForKey(accountID: String, deviceID: String, token: String, _ show: (Asking) -> Void) async throws -> AccountKey? {
        var request = KeyRequest(accountID: accountID, deviceID: deviceID), shown: KeyRequest.Shown?
        var pause = 5.0, revealed = false
        while true {
            do { try await requestKey(request.commitment, token: token); break }
            catch let failure as CloudFailure where failure == .offline || failure.code == "no_key" {
                if failure != .offline { show(.nobodyHasOne) }
                try await Task.sleep(for: .seconds(pause))
                pause = min(pause * 1.2, 60)
            }
        }
        show(.waiting)
        while true {
            try await Task.sleep(for: .seconds(2))
            do {
                guard let answer = try await keyAnswer(token: token) else { return nil }
                if let sealed = answer.sealed {
                    guard let sealed = Data(base64URL: sealed) else { throw SyncError.unknownFormat }
                    let key = try request.receive(sealed)
                    guard key.id == answer.keyId else { throw SyncError.notTheDevice }
                    try? await endKeyRequest(token: token)
                    return key
                }
                if shown == nil, let number = answer.answer {
                    guard let number = Data(base64URL: number) else { throw SyncError.unknownFormat }
                    let (own, digits) = try request.reveal(answer: number)
                    shown = own
                    show(.digits(digits))
                }
                // Again, should it have got lost on its way.
                if let shown, !revealed {
                    try await reveal(shown, token: token)
                    revealed = true
                }
            } catch let failure as CloudFailure where failure == .offline { continue }
        }
    }
}

/// On a device that has the key: lets the owner's new devices in.
@MainActor public final class KeyGiver {
    /// A device that shows the same digits.
    public struct Visitor: Equatable, Identifiable, Sendable {
        public var id, name, platform, digits: String
        fileprivate var shown: KeyRequest.Shown

        public init(id: String, name: String, platform: String, digits: String) {
            (self.id, self.name, self.platform, self.digits) = (id, name, platform, digits)
            shown = KeyRequest.Shown(publicKey: Data(), number: Data())
        }
    }

    private let session: CloudSession, accountID: String
    private var grants: [String: (commitment: String, grant: KeyRequest.Grant)] = [:]

    public init(_ session: CloudSession, accountID: String) { (self.session, self.accountID) = (session, accountID) }

    /// Answers who has just come, and tells who can be compared with now.
    public func look() async throws -> [Visitor] {
        var visitors: [Visitor] = []
        for one in try await session.client.waiting(token: session.token) {
            switch one.answered {
            case .elsewhere: continue
            case .no:
                guard let commitment = Data(base64URL: one.commitment) else { continue }
                let grant = KeyRequest.Grant(accountID: accountID, deviceID: one.id, commitment: commitment)
                try await session.client.answer(grant, one.id, token: session.token)
                grants[one.id] = (one.commitment, grant)
            case .here:
                // It shows something else than it promised: nobody is asked about such a device.
                guard let own = grants[one.id], own.commitment == one.commitment, let shown = one.shown, let digits = try? own.grant.digits(shown) else { continue }
                var visitor = Visitor(id: one.id, name: one.name, platform: one.platform, digits: digits)
                visitor.shown = shown
                visitors.append(visitor)
            }
        }
        return visitors
    }

    /// The owner saw the same digits on both.
    public func allow(_ visitor: Visitor) async throws {
        guard let grant = grants[visitor.id]?.grant else { throw SyncError.notTheDevice }
        try await session.client.approve(grant.seal(session.key, for: visitor.shown), visitor.id, token: session.token)
        grants[visitor.id] = nil
    }

    /// Somebody else has signed in with the owner's account.
    public func refuse(_ visitor: Visitor) async throws {
        try await session.client.removeDevice(visitor.id, token: session.token)
        grants[visitor.id] = nil
    }
}
