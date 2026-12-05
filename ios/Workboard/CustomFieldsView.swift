import SwiftUI
import WorkboardKit

// Settings > Custom fields, as on the Mac (custom_fields_body in
// src/app/menus/fields.rs): the workspace's own task columns, like Budget,
// Client or Sprint, on every task. Its owner and admins add and delete them.

struct CustomFieldsView: View {
    @Environment(SyncClient.self) private var client
    @State private var adding = false
    @State private var deleting: CustomFieldView?

    var can: Bool { client.canEdit && client.mayManage }

    var body: some View {
        List {
            if client.view.fields.isEmpty {
                EmptyNote(title: "No custom fields yet", systemImage: "rectangle.and.pencil.and.ellipsis",
                          detail: "Add your own columns to tasks, like Budget, Client or Sprint. They show on every task and in the Table view.")
                    .listRowBackground(Color.clear)
            } else {
                Section {
                    ForEach(client.view.fields) { f in row(f) }
                } footer: {
                    Text("They show on every task and in the Table view.")
                }
            }
            if !client.mayManage {
                Section {} footer: {
                    Text("Only the workspace's owner and admins can change them.")
                }
            }
        }
        .navigationTitle("Custom fields")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            if can {
                ToolbarItem(placement: .topBarTrailing) {
                    AddButton("Add field", id: "addCustomFieldButton") { adding = true }
                }
            }
        }
        .sheet(isPresented: $adding) { NewCustomFieldView() }
        .confirmationDialog("Delete this field?", isPresented: deletingShown, titleVisibility: .visible, presenting: deleting) { f in
            Button("Delete", role: .destructive) {
                client.edit { d, _ in Edits.deleteCustomField(&d, field: f.id) }
            }
            .accessibilityIdentifier("confirmDeleteCustomField")
        } message: { _ in
            Text("It goes from every task, with the values filled in.")
        }
    }

    var deletingShown: Binding<Bool> {
        Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } })
    }

    /// The field's name over its type (and a dropdown's options).
    func row(_ f: CustomFieldView) -> some View {
        HStack(spacing: 12) {
            Image(systemName: Self.icon(f.kind))
                .foregroundStyle(.secondary)
                .frame(width: 24)
            VStack(alignment: .leading, spacing: 2) {
                Text(verbatim: f.name)
                kindLine(f)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(2)
            }
        }
        .accessibilityElement(children: .combine)
        .deleteSwipe(can) { deleting = f }
        .contextMenu {
            if can {
                Button(role: .destructive) { deleting = f } label: { Label("Delete", systemImage: "trash") }
            }
        }
        .accessibilityIdentifier("customField-\(f.id)")
    }

    /// "Dropdown · Low, Medium, High"
    func kindLine(_ f: CustomFieldView) -> Text {
        let kind = Text(L(CustomFieldKind.label(of: f.kind)))
        return f.options.isEmpty ? kind : kind + Text(verbatim: " · " + f.options.joined(separator: ", "))
    }

    static func icon(_ kind: String) -> String {
        switch CustomFieldKind(rawValue: kind) {
        case .number: return "number"
        case .dropdown: return "chevron.up.chevron.down"
        case .checkbox: return "checkmark.square"
        case .date: return "calendar"
        default: return "textformat"
        }
    }
}

/// A new custom field: its name, its type (each with what it holds, as the
/// Mac says it) and, for a dropdown, its options.
struct NewCustomFieldView: View {
    @Environment(SyncClient.self) private var client
    @Environment(\.dismiss) private var dismiss
    @State private var name = ""
    @State private var kind = CustomFieldKind.text
    @State private var options = ""

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    TextField("Field name, e.g. Budget", text: $name)
                        .accessibilityIdentifier("customFieldName")
                }
                Section("Type") {
                    Picker("Type", selection: $kind) {
                        ForEach(CustomFieldKind.allCases) { k in
                            HStack(spacing: 12) {
                                Image(systemName: CustomFieldsView.icon(k.rawValue))
                                    .foregroundStyle(.secondary)
                                    .frame(width: 24)
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(L(k.label))
                                    Text(L(k.detail)).font(.caption).foregroundStyle(.secondary)
                                }
                            }
                            // one element for the row: iOS 27 joins the
                            // identifiers of an inline picker row's parts
                            // ("customFieldKind-text-customFieldKind-text-...")
                            .accessibilityElement(children: .combine)
                            .tag(k)
                            .accessibilityIdentifier("customFieldKind-\(k.rawValue)")
                        }
                    }
                    .pickerStyle(.inline)
                    .labelsHidden()
                }
                if kind == .dropdown {
                    Section("Options") {
                        TextField("Options, comma separated: Low, Medium, High", text: $options, axis: .vertical)
                            .accessibilityIdentifier("customFieldOptions")
                    }
                }
            }
            .navigationTitle("New field")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                CancelButton { dismiss() }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Add") {
                        let id = client.newId()
                        client.edit { d, _ in Edits.addCustomField(&d, name: name, kind: kind, options: options, id: id) }
                        dismiss()
                    }
                    .disabled(name.trimmingCharacters(in: .whitespaces).isEmpty)
                    .accessibilityIdentifier("customFieldAdd")
                }
            }
        }
    }
}
