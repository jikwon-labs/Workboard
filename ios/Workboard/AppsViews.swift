import SwiftUI
import WorkboardKit

// Chat's Apps, under Direct messages as on the Mac sidebar (src/app/apps.rs):
// webhooks, slash commands and my MCP keys on the team server, and Add apps,
// which leads to where each kind is made.

extension SideApp.Kind {
    var systemImage: String {
        switch self {
        case .incoming: "arrow.down.message"
        case .outgoing: "arrow.up.message"
        case .command: "bolt"
        case .mcp: "point.3.connected.trianglepath.dotted"
        }
    }
}

/// The channel a new webhook goes in first: the first one I can see.
@MainActor
func firstAppChannel(_ client: SyncClient) -> UInt64? {
    client.view.visibleChannels(me: client.me ?? 0).first { $0.kind == .channel }?.id
}

/// Where an app is set up: its channel's Integrations, or MCP connections.
struct AppDestination: View {
    @Environment(SyncClient.self) private var client
    let kind: SideApp.Kind
    let channel: UInt64?

    var body: some View {
        if kind == .mcp {
            McpKeysView()
        } else if let ch = channel ?? firstAppChannel(client) {
            IntegrationsView(channelId: ch, pickChannel: true)
        } else {
            EmptyNote(title: "Make a channel first.", systemImage: "number")
        }
    }
}

/// One app in Chat's list.
struct AppRow: View {
    let app: SideApp

    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: app.kind.systemImage)
                .frame(width: 28)
                .foregroundStyle(.secondary)
            VStack(alignment: .leading, spacing: 1) {
                Text(verbatim: app.name).foregroundStyle(.primary)
                if let c = app.channelName {
                    Text(verbatim: "#" + c).font(.caption).foregroundStyle(.secondary)
                } else if app.kind == .mcp {
                    Text(verbatim: "MCP").font(.caption).foregroundStyle(.secondary)
                }
            }
        }
    }
}

/// The kinds of app to connect, like the Mac's Add apps window.
struct AddAppsSheet: View {
    @Environment(SyncClient.self) private var client
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        let manages = client.myRole?.manages ?? false
        NavigationStack {
            List {
                Section {
                    item(.incoming, "Incoming webhook", "Another service posts messages to a channel", enabled: manages, id: "addAppIncoming")
                    item(.outgoing, "Outgoing webhook", "A channel's messages go to another service", enabled: manages, id: "addAppOutgoing")
                    item(.command, "Slash command", "\"/name\" in any message box asks another service", enabled: manages, id: "addAppCommand")
                    item(.mcp, "Claude Code (MCP)", "Let an AI tool use this workspace as you", enabled: true, id: "addAppMcp")
                } header: {
                    Text("Connect other services and tools to this workspace.").textCase(nil)
                } footer: {
                    if !manages {
                        Text("Webhooks and slash commands are set up by an owner or admin of a team server.")
                    }
                }
            }
            .navigationTitle("Add apps")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { CancelButton { dismiss() } }
        }
    }

    @ViewBuilder
    func item(_ kind: SideApp.Kind, _ title: LocalizedStringKey, _ note: LocalizedStringKey, enabled: Bool, id: String) -> some View {
        NavigationLink {
            AppDestination(kind: kind, channel: nil)
        } label: {
            HStack(spacing: 12) {
                Image(systemName: kind.systemImage).frame(width: 28)
                VStack(alignment: .leading, spacing: 2) {
                    Text(title)
                    Text(note).font(.caption).foregroundStyle(.secondary)
                }
            }
        }
        .disabled(!enabled)
        .accessibilityIdentifier(id)
    }
}
