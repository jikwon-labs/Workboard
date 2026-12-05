import SwiftUI
import WorkboardKit

// Settings > Tag manager, as on the Mac (tag_manager_body in
// src/app/menus/fields.rs): every tag on the workspace's tasks, in its
// colour, with how many tasks have it. The owner and admins rename one on
// every task (onto another tag's name: the two merge) or delete it.

struct TagManagerView: View {
    @Environment(SyncClient.self) private var client
    @State private var renaming: String?
    @State private var newName = ""
    @State private var deleting: String?

    var can: Bool { client.canEdit && client.mayManage }

    var body: some View {
        let counts = client.view.tagCounts
        List {
            if counts.isEmpty {
                EmptyNote(title: "No tags yet", systemImage: "tag", detail: "Add tags from a task.")
                    .listRowBackground(Color.clear)
            } else {
                Section {
                    ForEach(counts, id: \.tag) { c in row(c.tag, c.count) }
                } footer: {
                    if can { Text("Rename a tag to another tag's name to merge the two.") }
                }
            }
        }
        .navigationTitle("Tag manager")
        .navigationBarTitleDisplayMode(.inline)
        .alert(renameTitle, isPresented: renamingShown) {
            TextField("Tag", text: $newName)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .accessibilityIdentifier("tagNewName")
            Button("Cancel", role: .cancel) {}
            Button("Save") {
                if let from = renaming { client.edit { d, _ in Edits.renameTag(&d, from: from, to: newName) } }
            }
            .disabled(newName.trimmingCharacters(in: .whitespaces).isEmpty)
            .accessibilityIdentifier("tagRenameSave")
        }
        .confirmationDialog(deleteTitle, isPresented: deletingShown, titleVisibility: .visible) {
            Button("Delete", role: .destructive) {
                if let tag = deleting { client.edit { d, _ in Edits.deleteTag(&d, tag) } }
            }
            .accessibilityIdentifier("confirmDeleteTag")
        } message: {
            Text("It comes off every task.")
        }
    }

    /// The tag in its colour and how many tasks have it; a tap offers
    /// Rename and Delete.
    @ViewBuilder
    func row(_ tag: String, _ n: Int) -> some View {
        let content = HStack {
            TagPill(tag: tag)
            Spacer()
            Text(n == 1 ? String(localized: "1 task") : String(localized: "\(n) tasks"))
                .font(.subheadline)
                .foregroundStyle(Color.secondary)
        }
        .contentShape(Rectangle())
        if can {
            Menu {
                Button { rename(tag) } label: { Label("Rename", systemImage: "pencil") }
                    .accessibilityIdentifier("renameTagButton")
                Button(role: .destructive) { deleting = tag } label: { Label("Delete", systemImage: "trash") }
                    .accessibilityIdentifier("deleteTagButton")
            } label: {
                content
            }
            .swipeActions {
                Button(role: .destructive) { deleting = tag } label: { Label("Delete", systemImage: "trash") }
                Button { rename(tag) } label: { Label("Rename", systemImage: "pencil") }
            }
            .accessibilityIdentifier("tagRow-\(tag)")
        } else {
            content
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("tagRow-\(tag)")
        }
    }

    func rename(_ tag: String) {
        newName = tag
        renaming = tag
    }

    var renameTitle: Text { Text("Rename \"\(renaming ?? "")\" to") }
    var deleteTitle: Text { Text("Delete the tag \"\(deleting ?? "")\"?") }

    var renamingShown: Binding<Bool> {
        Binding(get: { renaming != nil }, set: { if !$0 { renaming = nil } })
    }

    var deletingShown: Binding<Bool> {
        Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } })
    }
}

/// A tag in the colour the Mac draws it in (tag_color): its words in the
/// colour on a light tint of it.
struct TagPill: View {
    @Environment(\.colorScheme) private var scheme
    let tag: String

    var body: some View {
        let rgb = Edits.tagColor(tag)
        Text(verbatim: tag)
            .font(.caption.weight(.medium))
            .foregroundStyle(Color(rgb: scheme == .dark ? Edits.chipTextOnDark(rgb) : rgb))
            .padding(.horizontal, 8)
            .padding(.vertical, 4)
            .background(Capsule().fill(Color(rgb: rgb).opacity(0.16)))
    }
}
