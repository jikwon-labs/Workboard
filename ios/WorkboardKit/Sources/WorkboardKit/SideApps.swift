import Foundation

/// One row of Chat's Apps, as the Mac sidebar's Apps (src/app/apps.rs):
/// a channel's incoming or outgoing webhook, a slash command, or one of my
/// MCP keys. There is no app store; each kind leads to where it is made.
public struct SideApp: Identifiable, Hashable, Sendable {
    public enum Kind: String, Sendable { case incoming, outgoing, command, mcp }

    public let kind: Kind
    /// The webhook's or key's name, or "/deploy".
    public let name: String
    /// A webhook's channel and its name.
    public let channel: UInt64?
    public let channelName: String?

    public var id: String { "\(kind.rawValue)-\(channel ?? 0)-\(name)" }
}

public enum SideApps {
    /// Webhooks (owners and admins are told them) by name, then slash
    /// commands, then my MCP keys, like the Mac. A webhook whose channel
    /// isn't in `channels` is left out.
    public static func list(hooks: [HookItem], commands: [CommandItem], keys: [McpKeyItem], channels: [ChannelView]) -> [SideApp] {
        let byName = { (a: SideApp, b: SideApp) in a.name.lowercased() < b.name.lowercased() }
        let webhooks: [SideApp] = hooks.compactMap { h in
            let kind: SideApp.Kind
            switch h.kind {
            case "in": kind = .incoming
            case "out": kind = .outgoing
            default: return nil
            }
            guard let c = channels.first(where: { $0.id == h.channel }) else { return nil }
            return SideApp(kind: kind, name: h.name, channel: c.id, channelName: c.name)
        }
        let cmds = commands.map { SideApp(kind: .command, name: "/" + $0.name, channel: nil, channelName: nil) }
        let mine = keys.map { SideApp(kind: .mcp, name: $0.name, channel: nil, channelName: nil) }
        return webhooks.sorted(by: byName) + cmds.sorted { $0.name < $1.name } + mine.sorted(by: byName)
    }
}

extension SyncClient {
    /// Chat's Apps for the channels I can see.
    public var sideApps: [SideApp] {
        SideApps.list(hooks: hooks, commands: commands, keys: mcpKeys ?? [], channels: view.visibleChannels(me: me ?? 0))
    }
}
