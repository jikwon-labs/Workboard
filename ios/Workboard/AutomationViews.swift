import SwiftUI
import WorkboardKit

// Workspace > Automations, as on the Mac: "When status changes to X, then
// assign / set priority / comment / move", everywhere or in one space or
// list. They run on every device when a task's status changes.

struct AutomationsView: View {
    @Environment(SyncClient.self) private var client
    @State private var adding = false

    var rules: [AutomationView] { client.view.automations }

    var body: some View {
        List {
            if rules.isEmpty {
                EmptyNote(title: "No automations yet", systemImage: "bolt").listRowBackground(Color.clear)
            }
            ForEach(rules) { r in
                Toggle(isOn: Binding(get: { r.enabled }, set: { on in
                    client.edit { d, _ in Edits.setAutomationEnabled(&d, automation: r.id, on) }
                })) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("When status is \(r.triggerStatus.uppercased())").font(.subheadline.weight(.semibold))
                        Text(describe(r)).font(.subheadline)
                        Text(scope(r.list)).font(.caption).foregroundStyle(.secondary)
                    }
                }
                .disabled(!client.canEdit)
                .deleteSwipe(client.canEdit) {
                    client.edit { d, _ in Edits.deleteAutomation(&d, automation: r.id) }
                }
                .accessibilityIdentifier("automation-\(r.id)")
            }
        }
        .navigationTitle("Automations")
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                AddButton("Add automation", id: "addAutomationButton") { adding = true }
            }
        }
        .sheet(isPresented: $adding) { NewAutomationView() }
    }

    /// describe_action in src/app.rs.
    func describe(_ r: AutomationView) -> String {
        let v = client.view
        switch r.action {
        // (shown with Text(String): localized here)
        case "assign": return String(localized: "Assign to \(UInt64(r.value).flatMap { v.member($0)?.name } ?? "")")
        case "priority":
            let label = Int(r.value).flatMap { $0 >= 0 && $0 < 5 ? Edits.priorityLabels[$0] : nil }.map { NSLocalizedString($0, comment: "") } ?? ""
            return String(localized: "Set priority to \(label)")
        case "move": return String(localized: "Move to \(UInt64(r.value).flatMap { v.list($0)?.name } ?? String(localized: "List"))")
        default: return String(localized: "Comment \"\(r.value)\"")
        }
    }

    func scope(_ id: UInt64?) -> String {
        guard let id else { return String(localized: "Everywhere") }
        let v = client.view
        if let s = v.spaces.first(where: { $0.id == id }) { return String(localized: "In \(s.name)") }
        if let l = v.list(id) { return String(localized: "In \(l.name)") }
        return String(localized: "In a List that is gone")
    }
}

struct NewAutomationView: View {
    @Environment(SyncClient.self) private var client
    @Environment(\.dismiss) private var dismiss
    @State private var trigger = ""
    @State private var action = "assign"
    @State private var value = ""
    @State private var scope: UInt64 = 0

    var body: some View {
        let v = client.view
        var statusNames: [String] = []
        let _ = v.spaces.flatMap { $0.statuses.map(\.name) }.forEach { if !statusNames.contains($0) { statusNames.append($0) } }
        let chosen = trigger.isEmpty ? (statusNames.first ?? "") : trigger
        NavigationStack {
            Form {
                Section("When status changes to") {
                    Picker("Status", selection: Binding(get: { chosen }, set: { trigger = $0 })) {
                        ForEach(statusNames, id: \.self) { Text($0.uppercased()).tag($0) }
                    }
                    .accessibilityIdentifier("automationTrigger")
                }
                Section("Then") {
                    Picker("Action", selection: $action) {
                        ForEach(Edits.automationActions, id: \.value) { Text(L($0.label)).tag($0.value) }
                    }
                    .onChange(of: action) { value = "" }
                    .accessibilityIdentifier("automationAction")
                    switch action {
                    case "assign":
                        Picker("Person", selection: $value) {
                            Text("Choose").tag("")
                            ForEach(v.activeMembers) { Text($0.name).tag(String($0.id)) }
                        }
                    case "priority":
                        Picker("Priority", selection: $value) {
                            Text("Choose").tag("")
                            ForEach(0..<5) { Text(L(Edits.priorityLabels[$0])).tag(String($0)) }
                        }
                    case "move":
                        Picker("List", selection: $value) {
                            Text("Choose").tag("")
                            ForEach(v.spaces.flatMap { $0.lists + $0.folders.flatMap(\.lists) }) { Text($0.name).tag(String($0.id)) }
                        }
                    default:
                        TextField("Comment", text: $value, axis: .vertical).accessibilityIdentifier("automationComment")
                    }
                }
                Section("Where") {
                    Picker("Runs in", selection: $scope) {
                        Text("Everywhere").tag(UInt64(0))
                        ForEach(v.visibleSpaces(me: client.me ?? 0).filter { $0.privateOwner == nil }) { s in
                            Text(s.name).tag(s.id)
                            ForEach(s.lists + s.folders.flatMap(\.lists)) { l in Text("  \(l.name)").tag(l.id) }
                        }
                    }
                }
            }
            .navigationTitle("New automation")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                CancelButton { dismiss() }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Add") {
                        let id = client.newId()
                        let s = scope == 0 ? nil : scope
                        client.edit { d, _ in Edits.addAutomation(&d, trigger: chosen, action: action, value: value, list: s, id: id) }
                        dismiss()
                    }
                    .disabled(chosen.isEmpty || value.trimmingCharacters(in: .whitespaces).isEmpty)
                    .accessibilityIdentifier("automationAdd")
                }
            }
        }
    }
}
