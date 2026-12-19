// Settings > Workspaces > Create workspace: a new workspace on the team
// server (POST /workspaces), as the Mac's Create Workspace makes one "on the
// team server": its name, then who to invite and as what. It opens at once
// with this person as its owner, and the workspace open now stays on this
// iPhone to switch back to (SyncClient.createWorkspace). The iPhone keeps
// no workspace of its own, so there is no "this device only" choice, and
// no left-bar apps step either (those are each computer's own).

import SwiftUI
import WorkboardKit

struct CreateWorkspaceView: View {
    @Environment(SyncClient.self) private var client
    /// The new workspace is open: close Settings.
    let onCreated: () -> Void
    @State private var name = ""
    @State private var emails = ""
    @State private var role: Role = .member
    @State private var making = false
    @State private var error: String?
    @FocusState private var nameFocused: Bool

    var invite: [String] { NewWorkspace.emails(in: emails) }

    var body: some View {
        Form {
            Section {
                TextField("e.g. Acme Inc.", text: $name)
                    .focused($nameFocused)
                    .submitLabel(.next)
                    .accessibilityIdentifier("newWorkspaceName")
            } header: {
                Text("Name your workspace")
            } footer: {
                VStack(alignment: .leading, spacing: 6) {
                    if let error {
                        Label(error, systemImage: "exclamationmark.triangle")
                            .foregroundStyle(.red)
                            .accessibilityElement(children: .combine)
                            .accessibilityIdentifier("newWorkspaceError")
                    }
                    Text("You'll be its Owner. Your team signs in to it on the same server, with their own invite.")
                }
            }
            Section {
                TextField("Enter email, comma or space separated", text: $emails, axis: .vertical)
                    .lineLimit(1...4)
                    .keyboardType(.emailAddress)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .accessibilityIdentifier("newWorkspaceEmails")
                Picker("Invite as", selection: $role) {
                    Text("Member").tag(Role.member)
                    Text("Admin").tag(Role.admin)
                }
                .accessibilityIdentifier("newWorkspaceRole")
            } header: {
                Text("Invite people to your workspace")
            } footer: {
                Text("The server emails each of them an invite code once the workspace is up.")
            }
            if making {
                Section {
                    HStack(spacing: 10) {
                        ProgressView()
                        Text("Making the workspace on the team server...").foregroundStyle(.secondary)
                    }
                    .accessibilityElement(children: .combine)
                    .accessibilityIdentifier("newWorkspaceMaking")
                }
            }
        }
        .disabled(making)
        .navigationTitle("Create workspace")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .confirmationAction) {
                Button(invite.isEmpty ? "Create" : "Create and invite", action: create)
                    .disabled(making || name.trimmed.isEmpty)
                    .accessibilityIdentifier("createWorkspaceButton")
            }
        }
        .onAppear { nameFocused = true }
    }

    func create() {
        guard !making, !name.trimmed.isEmpty else { return }
        making = true
        error = nil
        Task {
            // named in the language the screen is in, as the Mac names them
            let problem = await client.createWorkspace(name: name, invite: invite, role: role,
                                                       spaceName: String(localized: "Main space"),
                                                       listName: String(localized: "List"))
            making = false
            switch problem {
            case nil: onCreated()
            case .signInAgain: error = String(localized: "Sign in to the team server again, then make the workspace.")
            case .server(let why):
                // the server's own words, in Korean when the table has them
                let said = String(localized: String.LocalizationValue(why))
                error = String(localized: "Couldn't make the workspace: \(said)")
            }
        }
    }
}
