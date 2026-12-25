import Foundation

extension CloudClient {
    /// How far a new device is with getting the key.
    public enum Asking: Equatable, Sendable {
        case waiting
        /// No phone has made the key yet.
        case nobodyHasOne
    }

    /// Asks for the key, and waits for a day at most until another device of the owner is awake.
    /// nil: it took too long, or somebody ended it.
    @MainActor public func askForKey(accountID: String, deviceID: String, token: String, _ show: (Asking) -> Void) async throws -> AccountKey? {
        let request = KeyRequest(accountID: accountID, deviceID: deviceID)
        var pause = 5.0
        while true {
            do { try await requestKey(request.publicKey, token: token); break }
            catch let failure as CloudFailure where failure.mayPass || failure.code == "no_key" {
                if failure.code == "no_key" { show(.nobodyHasOne) }
                try await Task.sleep(for: .seconds(pause))
                pause = min(pause * 1.2, 60)
            }
        }
        show(.waiting)
        pause = 2
        while true {
            try await Task.sleep(for: .seconds(pause))
            pause = min(pause * 1.05, 20)
            do {
                guard let answer = try await keyAnswer(token: token) else { return nil }
                guard let sealed = answer.sealed else { continue }
                guard let sealed = Data(base64URL: sealed) else { throw SyncError.unknownFormat }
                let key = try request.receive(sealed)
                guard key.id == answer.keyId else { throw SyncError.notTheDevice }
                try? await endKeyRequest(token: token)
                return key
            } catch let failure as CloudFailure where failure.mayPass { continue }
        }
    }
}

extension CloudSession {
    /// Hands the key to the owner's new devices that wait for it: whoever has signed in is let in. Gives their names.
    public func letOthersIn(accountID: String) async throws -> [String] {
        var names: [String] = []
        for one in try await client.waiting(token: token) {
            guard let publicKey = Data(base64URL: one.publicKey), let sealed = try? KeyRequest.seal(key, for: publicKey, accountID: accountID, deviceID: one.id) else { continue }
            do {
                try await client.giveKey(sealed, to: one, token: token)
                names.append(one.name)
            } catch let failure as CloudFailure where failure.code == "no_request" { continue } // Another device was faster, or the new one has gone.
        }
        return names
    }
}
