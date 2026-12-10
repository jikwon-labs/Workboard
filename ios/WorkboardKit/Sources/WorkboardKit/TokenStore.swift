// Where the device token from an invite code is kept: the Keychain, never the
// workspace copy or settings.json. One token per server address, however it
// is typed (TokenKey).

import Foundation
import Security

public protocol TokenStore: Sendable {
    func token(for server: String) -> String?
    func setToken(_ token: String?, for server: String)
}

/// The name a server's token is kept under: its address as every way of
/// typing it reads (ServerAddress.same), so "macmini" and
/// "ws://macmini:8787/ws" are one sign-in. A name that isn't an address
/// (a push unregister's) stays as it is. Builds before kept a token under
/// the address exactly as typed; it moves to its name when first read.
enum TokenKey {
    static func of(_ server: String) -> String {
        ServerAddress.websocket(server)?.absoluteString.lowercased() ?? server
    }

    /// The token for `server` from a store read and written by name.
    static func read(_ server: String, get: (String) -> String?, set: (String, String?) -> Void) -> String? {
        let key = of(server)
        if let t = get(key) { return t }
        guard key != server, let old = get(server) else { return nil }
        set(key, old)
        set(server, nil)
        return old
    }

    /// Keep (nil: forget) the token for `server`, under its name only.
    static func write(_ token: String?, for server: String, set: (String, String?) -> Void) {
        let key = of(server)
        if key != server { set(server, nil) }
        set(key, token)
    }
}

public struct KeychainTokenStore: TokenStore {
    let service: String

    public init(service: String = "workboard.device-token") { self.service = service }

    func query(_ account: String) -> [String: Any] {
        [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: service, kSecAttrAccount as String: account]
    }

    public func token(for server: String) -> String? {
        TokenKey.read(server, get: saved, set: save)
    }

    public func setToken(_ token: String?, for server: String) {
        TokenKey.write(token, for: server, set: save)
    }

    /// The Keychain entry named `account`.
    func saved(_ account: String) -> String? {
        var q = query(account)
        q[kSecReturnData as String] = true
        q[kSecMatchLimit as String] = kSecMatchLimitOne
        var out: CFTypeRef?
        guard SecItemCopyMatching(q as CFDictionary, &out) == errSecSuccess, let d = out as? Data else { return nil }
        return String(data: d, encoding: .utf8)
    }

    func save(_ account: String, _ token: String?) {
        SecItemDelete(query(account) as CFDictionary)
        guard let token, !token.isEmpty else { return }
        var q = query(account)
        q[kSecValueData as String] = Data(token.utf8)
        q[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        SecItemAdd(q as CFDictionary, nil)
    }
}

/// For tests and command-line tools: forgets everything on exit.
public final class MemoryTokenStore: TokenStore, @unchecked Sendable {
    private var map: [String: String] = [:]
    private let lock = NSLock()
    public init() {}
    /// Tokens kept by name as given (tests: what an older build kept).
    init(saved: [String: String]) { map = saved }
    public func token(for server: String) -> String? {
        lock.withLock { TokenKey.read(server, get: { map[$0] }, set: { map[$0] = $1 }) }
    }
    public func setToken(_ token: String?, for server: String) {
        lock.withLock { TokenKey.write(token, for: server, set: { map[$0] = $1 }) }
    }
    /// What is kept, by name (tests).
    var names: Set<String> { lock.withLock { Set(map.keys) } }
}
