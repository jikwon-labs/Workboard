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

    /// The `~/.codex/config.toml` lines for a key at `address`. `codex mcp
    /// add` can only read a key from an environment variable, so the header
    /// goes straight into Codex's settings.
    public static func codexSettings(address: String, key: String) -> String {
        "[mcp_servers.workboard]\nurl = \"\(address)\"\nhttp_headers = { Authorization = \"Bearer \(key)\" }"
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

    /// Make a key; its secret arrives in `mcpSecret` (while reconnecting,
    /// once the server lets this phone in again). False when it can't go.
    @discardableResult
    public func addMcpKey(name: String, write: Bool) -> Bool {
        request(.mcpKeyAdd(name: name.trimmed, write: write))
    }

    /// Turn key `id` off for good (while reconnecting, once back).
    public func removeMcpKey(_ id: UInt64) {
        if request(.mcpKeyRemove(id: id)) { mcpKeys?.removeAll { $0.id == id } }
    }
}
