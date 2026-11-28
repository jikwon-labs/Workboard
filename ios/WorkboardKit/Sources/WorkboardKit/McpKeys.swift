// MCP keys, the Mac app's Settings > MCP connections (src/app/mcp_keys.rs,
// server/src/mcp.rs): a key lets an AI tool such as Claude Code use the
// workspace on the team server as me. It reads, or also writes; it never
// deletes. Its secret comes back once, right after it is made.

import Foundation

/// One of my MCP keys (wb_net::McpKeyInfo).
public struct McpKeyItem: Identifiable, Hashable, Sendable {
    public let id: UInt64
    public let name: String
    public let write: Bool
    /// When it was made and last used (milliseconds).
    public let created: Int64
    public let used: Int64?

    public init(id: UInt64, name: String, write: Bool, created: Int64, used: Int64? = nil) {
        self.id = id; self.name = name; self.write = write; self.created = created; self.used = used
    }

    init?(_ j: JSON) {
        guard let id = j["id"]?.uint else { return nil }
        self.init(id: id, name: j["name"]?.string ?? "", write: j["write"]?.bool ?? false,
                  created: j["created"]?.int ?? 0, used: j["used"]?.int)
    }

    public var json: JSON {
        var o: [String: JSON] = ["id": .id(id), "name": .string(name), "write": .bool(write), "created": .int(created)]
        if let used { o["used"] = .int(used) }
        return .object(o)
    }
}

public enum McpKeys {
    /// The line that adds a key at `address` to Claude Code.
    public static func claudeCommand(address: String, key: String) -> String {
        "claude mcp add --transport http workboard \(address) --header \"Authorization: Bearer \(key)\""
    }
}

extension SyncClient {
    /// The server's /mcp address (empty without one).
    public var mcpAddress: String {
        ServerAddress.httpAddress(settings.server, path: "/mcp") ?? ""
    }

    /// Ask for my keys again (after welcome they come by themselves).
    public func askMcpKeys() {
        if state.isConnected, let ws = socket { send(.mcpKeys, on: ws) }
    }

    /// Make a key; its secret arrives in `mcpSecret`. False when not connected.
    @discardableResult
    public func addMcpKey(name: String, write: Bool) -> Bool {
        guard state.isConnected, let ws = socket else { return false }
        send(.mcpKeyAdd(name: name.trimmed, write: write), on: ws)
        return true
    }

    /// Turn key `id` off for good.
    public func removeMcpKey(_ id: UInt64) {
        guard let ws = socket else { return }
        send(.mcpKeyRemove(id: id), on: ws)
        mcpKeys?.removeAll { $0.id == id }
    }
}
