import SwiftUI
import UIKit
import WorkboardKit

/// Settings > MCP connections, as on the Mac (src/app/mcp_keys.rs): keys
/// that let an AI tool such as Claude Code use this workspace as me. A key
/// reads, or also writes; nothing can be deleted through it. The secret
/// shows once, right after it is made, with the Claude Code line and the
/// Codex settings.
struct McpKeysView: View {
    @Environment(SyncClient.self) private var client
    @State private var name = ""
    @State private var write = false
    @State private var copied: String?
    @FocusState private var naming: Bool

    var body: some View {
        @Bindable var client = client
        Form {
            Section {
                Text("Let an AI tool such as Claude Code use this workspace as you. It sees what you see. A key that may write can make and change tasks, messages, docs and whiteboards. Nothing can be deleted through it.")
                    .font(.footnote).foregroundStyle(.secondary)
                LabeledContent("Server address") {
                    Text(verbatim: client.mcpAddress).font(.footnote.monospaced()).textSelection(.enabled)
                }
                Button("Copy address") { copy(client.mcpAddress, "address") }
                    .accessibilityIdentifier("mcpCopyAddress")
            }
            if let secret = client.mcpSecret {
                Section {
                    Text(verbatim: breakable(secret)).font(.footnote.monospaced())
                        .accessibilityIdentifier("mcpNewKey")
                    Button("Copy key") { copy(secret, "key") }
                        .accessibilityIdentifier("mcpCopyKey")
                    Text(verbatim: breakable(McpKeys.claudeCommand(address: client.mcpAddress, key: secret)))
                        .font(.caption.monospaced())
                    Button("Copy Claude Code command") { copy(McpKeys.claudeCommand(address: client.mcpAddress, key: secret), "command") }
                        .accessibilityIdentifier("mcpCopyCommand")
                    Text("To add it to Codex, put this in ~/.codex/config.toml:")
                        .font(.footnote).foregroundStyle(.secondary)
                    Text(verbatim: breakable(McpKeys.codexSettings(address: client.mcpAddress, key: secret)))
                        .font(.caption.monospaced())
                    Button("Copy Codex settings") { copy(McpKeys.codexSettings(address: client.mcpAddress, key: secret), "settings") }
                        .accessibilityIdentifier("mcpCopyCodex")
                    Button("Done") { client.mcpSecret = nil }
                        .accessibilityIdentifier("mcpHideKey")
                } header: {
                    Text("Copy this key now. It won't be shown again.")
                } footer: {
                    Text("Run the command in a terminal on the computer with Claude Code.")
                }
            }
            Section {
                TextField("Name, like Claude Code on my MacBook", text: $name)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .focused($naming)
                    .accessibilityIdentifier("mcpKeyName")
                Picker("Access", selection: $write) {
                    Text("Reads only").tag(false)
                    Text("Read and write").tag(true)
                }
                .pickerStyle(.segmented)
                .accessibilityIdentifier("mcpKeyAccess")
                Button("Create key") {
                    naming = false
                    if client.addMcpKey(name: name, write: write) {
                        name = ""
                        write = false
                    }
                }
                .disabled(!client.state.isConnected)
                .accessibilityIdentifier("mcpCreateKey")
            } header: {
                Text("New key")
            }
            Section {
                if let keys = client.mcpKeys {
                    if keys.isEmpty {
                        Text("No keys yet.").foregroundStyle(.secondary)
                    }
                    ForEach(keys) { k in
                        VStack(alignment: .leading, spacing: 2) {
                            Text(verbatim: k.name)
                            Text(k.write ? "Read and write" : "Reads only")
                                .font(.caption).foregroundStyle(.secondary)
                            Text(usedText(k)).font(.caption).foregroundStyle(.secondary)
                        }
                        .accessibilityElement(children: .combine)
                        .accessibilityIdentifier("mcpKey-\(k.name)")
                        .swipeActions {
                            Button("Turn off", role: .destructive) { client.removeMcpKey(k.id) }
                                .accessibilityIdentifier("mcpTurnOff-\(k.name)")
                        }
                    }
                } else {
                    Text("Asking the server... If nothing shows up, the server may need an update.")
                        .foregroundStyle(.secondary)
                }
            } header: {
                Text("Your keys")
            } footer: {
                if client.mcpKeys?.isEmpty == false {
                    Text("Swipe a key to turn it off. It stops working at once.")
                }
            }
        }
        .scrollContentBackground(.hidden)
        .background(Calm.page)
        .navigationTitle("MCP connections")
        .navigationBarTitleDisplayMode(.inline)
        .onAppear { client.askMcpKeys() }
        .overlay(alignment: .bottom) {
            if let copied {
                Text(copied).font(.footnote).padding(.horizontal, 14).padding(.vertical, 8)
                    .background(.thinMaterial, in: Capsule())
                    .padding(.bottom, 16)
                    .accessibilityIdentifier("mcpCopied")
            }
        }
    }

    /// Long words (the key) may break anywhere without the hyphen iOS adds,
    /// which would read as part of the key. Only for showing: the copy
    /// buttons take the real text, and these texts aren't selectable (a
    /// selection would carry the invisible break points).
    func breakable(_ s: String) -> String {
        s.split(separator: " ", omittingEmptySubsequences: false).map { w in
            w.count <= 16 ? String(w) : stride(from: 0, to: w.count, by: 8).map { i in
                String(w.dropFirst(i).prefix(8))
            }.joined(separator: "\u{200B}")
        }.joined(separator: " ")
    }

    func usedText(_ k: McpKeyItem) -> String {
        guard let used = k.used else { return String(localized: "Never used") }
        let when = Date(timeIntervalSince1970: TimeInterval(used) / 1000)
        return String(localized: "Last used \(when.formatted(.relative(presentation: .named)))")
    }

    func copy(_ text: String, _ what: String) {
        UIPasteboard.general.string = text
        copied = String(localized: "Copied")
        Task {
            try? await Task.sleep(for: .seconds(1.5))
            copied = nil
        }
    }
}
