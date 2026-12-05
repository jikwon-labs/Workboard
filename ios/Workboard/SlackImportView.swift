// Settings > Workspace > Import from Slack (owners and admins), the Mac's
// Import from Slack (src/app/slack.rs): choose the export .zip in Files, see
// who goes where, Import. Reading, matching and importing are WorkboardKit's
// SlackImport, the Mac's rules step for step.

import SwiftUI
import UniformTypeIdentifiers
import WorkboardKit

/// A Slack export chosen in Files (or named by -wbSlackZip in UI tests).
struct PickedZip: Identifiable {
    let id = UUID()
    let url: URL
    /// From the file picker: read inside its security scope.
    let scoped: Bool
}

/// The row that starts an import: the file picker, then the import sheet.
struct SlackImportRow: View {
    @State private var choosing = false
    @State private var file: PickedZip?

    var body: some View {
        Button {
            if let path = UserDefaults.standard.string(forKey: "wbSlackZip") {
                file = PickedZip(url: URL(fileURLWithPath: path), scoped: false)
            } else {
                choosing = true
            }
        } label: {
            Label {
                Text("Import from Slack").foregroundStyle(Color.primary)
            } icon: {
                Image(systemName: "square.and.arrow.down")
            }
        }
        .accessibilityIdentifier("slackImportButton")
        .fileImporter(isPresented: $choosing, allowedContentTypes: [.zip]) { result in
            if case .success(let url) = result { file = PickedZip(url: url, scoped: true) }
        }
        .sheet(item: $file) { f in SlackImportView(file: f) }
    }
}

/// Reading the export, then the Mac dialog's questions: whose messages go
/// where, Import, and what came in.
struct SlackImportView: View {
    @Environment(SyncClient.self) private var client
    @Environment(\.dismiss) private var dismiss
    let file: PickedZip
    @State private var plan: SlackPlan?
    @State private var error: String?
    @State private var done: SlackImportResult?

    var body: some View {
        NavigationStack {
            content
                .navigationTitle("Import from Slack")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    if done != nil {
                        ToolbarItem(placement: .confirmationAction) {
                            Button("Done") { dismiss() }.accessibilityIdentifier("slackDoneButton")
                        }
                    } else {
                        ToolbarItem(placement: .cancellationAction) {
                            Button("Cancel") { dismiss() }.accessibilityIdentifier("slackCancelButton")
                        }
                        if plan != nil {
                            ToolbarItem(placement: .confirmationAction) {
                                Button("Import", action: importNow)
                                    .disabled(!client.canEdit)
                                    .accessibilityIdentifier("slackImportNow")
                            }
                        }
                    }
                }
        }
        .task { await read() }
    }

    @ViewBuilder var content: some View {
        if let done {
            DoneNote(result: done)
        } else if let error {
            ContentUnavailableView {
                Label(error, systemImage: "exclamationmark.triangle")
            }
            .accessibilityIdentifier("slackError")
        } else if plan != nil {
            planForm
        } else {
            ProgressView("Reading the Slack export...")
                .accessibilityIdentifier("slackReading")
        }
    }

    // MARK: the questions

    var planForm: some View {
        let p = plan!
        let choices = client.slackMemberChoices { String(localized: String.LocalizationValue($0)) }
            .sorted { $0.label.lowercased() < $1.label.lowercased() }
        let matched = p.people.filter { p.matched($0) != nil }.count
        return Form {
            Section {
                Text("\(p.channels.count) channels and \(p.messageCount) messages in this export.")
                    .accessibilityIdentifier("slackCounts")
                Text("\(matched) people are already members here (matched by email or name).")
                    .foregroundStyle(.secondary)
            }
            if !p.people.isEmpty {
                Section {
                    ForEach(p.people, id: \.self) { sid in
                        NavigationLink {
                            SlackChoiceList(name: p.shown(sid), choices: choices, selection: assign(sid))
                        } label: {
                            PersonRow(name: p.shown(sid), detail: detail(p, sid), choice: short(p.assign[sid] ?? .new, choices))
                        }
                        .accessibilityIdentifier("slackPerson-\(sid)")
                    }
                } header: {
                    Text("Whose messages go where:")
                } footer: {
                    VStack(alignment: .leading, spacing: 8) {
                        ForEach(p.sharedMembers, id: \.member) { s in
                            Label("\(s.people.map { p.shown($0) }.joined(separator: ", ")) all go to \(memberName(s.member)): their messages will look like one person's.",
                                  systemImage: "person.2")
                                .accessibilityIdentifier("slackShared-\(s.member)")
                        }
                        Text("Messages keep their dates and thread replies stay in their threads. Files come in as links to Slack. Old mentions and replies don't show up as new in anyone's Inbox.")
                    }
                }
            } else {
                Section {} footer: {
                    Text("Messages keep their dates and thread replies stay in their threads. Files come in as links to Slack. Old mentions and replies don't show up as new in anyone's Inbox.")
                }
            }
        }
    }

    /// Their email, else their Slack handle: what tells two of one name apart.
    func detail(_ p: SlackPlan, _ sid: String) -> String? {
        guard let u = p.user(sid) else { return nil }
        if !u.email.trimmed.isEmpty { return u.email.trimmed }
        if !u.handle.trimmed.isEmpty { return "@" + u.handle.trimmed }
        return nil
    }

    func label(_ a: SlackAssign, _ choices: [(id: UInt64, label: String)]) -> String {
        switch a {
        case .new: return String(localized: "New member")
        case .me: return String(localized: "Import under my name")
        case .member(let m): return choices.first { $0.id == m }?.label ?? ""
        }
    }

    /// What the row shows: a member's name, or their whole label when
    /// another member has that name too.
    func short(_ a: SlackAssign, _ choices: [(id: UInt64, label: String)]) -> String {
        guard case .member(let m) = a else { return label(a, choices) }
        let name = memberName(m).trimmed
        let same = client.view.members.filter { $0.name.trimmed.lowercased() == name.lowercased() }.count
        return name.isEmpty || same > 1 ? label(a, choices) : name
    }

    func memberName(_ id: UInt64) -> String { client.view.member(id)?.name ?? "" }

    func assign(_ sid: String) -> Binding<SlackAssign> {
        Binding(get: { plan?.assign[sid] ?? .new }, set: { plan?.assign[sid] = $0 })
    }

    // MARK: reading and importing

    func read() async {
        guard plan == nil, error == nil, done == nil else { return }
        let f = file
        let got = await Task.detached(priority: .userInitiated) { () -> Result<([SlackUser], [SlackChannel]), Error> in
            let scoped = f.scoped && f.url.startAccessingSecurityScopedResource()
            defer { if scoped { f.url.stopAccessingSecurityScopedResource() } }
            return Result { try SlackImport.read(zip: f.url) }
        }.value
        switch got {
        case .success(let (users, channels)):
            plan = client.slackPlan(users: users, channels: channels)
        case .failure(let e):
            let why = String(localized: String.LocalizationValue((e as? SlackExportError)?.message ?? SlackExportError.notZip.message))
            error = String(localized: "Couldn't read the Slack export: \(why)")
        }
    }

    func importNow() {
        guard let plan else { return }
        if let r = client.importSlack(plan) {
            done = r
        } else {
            self.plan = nil
            error = String(localized: "Only the owner or an admin of this workspace can import from Slack.")
        }
    }
}

/// One Slack person: their name (and email or handle) and where their
/// messages go.
private struct PersonRow: View {
    let name: String
    let detail: String?
    let choice: String

    var body: some View {
        HStack(spacing: 12) {
            VStack(alignment: .leading, spacing: 2) {
                Text(verbatim: name).lineLimit(1)
                if let detail {
                    Text(verbatim: detail).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                }
            }
            .layoutPriority(1)
            Spacer(minLength: 8)
            Text(verbatim: choice)
                .foregroundStyle(.secondary)
                .lineLimit(1)
        }
        .accessibilityElement(children: .combine)
    }
}

/// Where one person's messages go: a new member, under my name, or a member
/// here (the Mac's list, with a check on the one chosen).
private struct SlackChoiceList: View {
    @Environment(\.dismiss) private var dismiss
    let name: String
    let choices: [(id: UInt64, label: String)]
    @Binding var selection: SlackAssign

    var body: some View {
        List {
            Section {
                row(.new, String(localized: "New member"), id: "slackChoice-new")
                row(.me, String(localized: "Import under my name"), id: "slackChoice-me")
            }
            Section {
                ForEach(choices, id: \.id) { c in
                    row(.member(c.id), c.label, id: "slackChoice-\(c.id)")
                }
            }
        }
        .navigationTitle(name)
        .navigationBarTitleDisplayMode(.inline)
    }

    func row(_ a: SlackAssign, _ text: String, id: String) -> some View {
        Button {
            selection = a
            dismiss()
        } label: {
            HStack {
                Text(verbatim: text).foregroundStyle(Color.primary)
                Spacer()
                if selection == a { Image(systemName: "checkmark").foregroundStyle(.tint) }
            }
        }
        .accessibilityAddTraits(selection == a ? .isSelected : [])
        .accessibilityIdentifier(id)
    }
}

/// What came in.
private struct DoneNote: View {
    let result: SlackImportResult

    var body: some View {
        ContentUnavailableView {
            Label("Imported \(result.messages) messages into \(result.channels) channels.", systemImage: "checkmark.circle")
        } description: {
            if !result.alone.isEmpty {
                Text("No one in these private channels is a member here, so only you are in them for now: \(result.alone.map { "#" + $0 }.joined(separator: ", "))")
            }
        }
        .accessibilityIdentifier("slackDone")
    }
}
