import SwiftUI
import WorkboardKit

// The Docs folders, as the Mac's Docs sidebar has them
// (src/app/hubs/doc_folders.rs; rules in WorkboardKit DocFolders.swift):
// Docs lists the folders by name, a folder opens as a page of its docs with
// a + for a new doc in it, and its ⋯ menu renames or deletes it. A doc's ⋯
// menu files it in a folder or takes it out (Move to folder). Reorder in a
// folder's menu puts the folders, or a folder's docs, in an order by hand,
// as dragging does on the Mac.

/// What a folder name prompt is for.
enum DocFolderPrompt: Identifiable, Equatable {
    /// a new folder; `doc`: a doc to put in it
    case new(doc: UInt64?)
    case rename(UInt64)

    var id: String {
        switch self {
        case .new(let d): return "newDocFolder-\(d ?? 0)"
        case .rename(let f): return "renameDocFolder-\(f)"
        }
    }
}

/// Asks for a folder's name and makes or renames it.
struct DocFolderPromptModifier: ViewModifier {
    @Environment(SyncClient.self) private var client
    @Binding var prompt: DocFolderPrompt?
    @State private var text = ""

    func body(content: Content) -> some View {
        content.alert(title, isPresented: Binding(isPresent: $prompt)) {
            TextField("For example: Meeting notes", text: $text)
                .accessibilityIdentifier("docFolderNameField")
            Button("Cancel", role: .cancel) { prompt = nil }
            Button(isNew ? "Create folder" : "Save") { apply() }
                .disabled(text.trimmed.isEmpty)
                .accessibilityIdentifier("docFolderSave")
        } message: {
            if isNew { Text("Everyone in the workspace sees the folder.") }
        }
        .onChange(of: prompt) { _, p in
            if case .rename(let f)? = p { text = client.view.docFolder(f)?.name ?? "" } else { text = "" }
        }
    }

    var isNew: Bool {
        if case .new? = prompt { return true }
        return false
    }

    var title: LocalizedStringKey { isNew ? "New folder" : "Rename folder" }

    func apply() {
        guard let p = prompt else { return }
        let name = text
        prompt = nil
        guard !name.trimmed.isEmpty else { return }
        switch p {
        case .new(let doc):
            let id = client.newId()
            client.edit { d, me in
                Edits.newDocFolder(&d, name: name, me: me, id: id, ts: nowTs())
                if let doc { Edits.fileDoc(&d, doc: doc, folder: id) }
            }
        case .rename(let f):
            client.edit { d, _ in Edits.renameDocFolder(&d, folder: f, to: name) }
        }
    }
}

extension View {
    func docFolderPrompt(_ prompt: Binding<DocFolderPrompt?>) -> some View { modifier(DocFolderPromptModifier(prompt: prompt)) }

    /// Asks before deleting folder `folder` for everyone (it goes to this
    /// iPhone's Trash; its docs stay, in no folder).
    func confirmDeleteDocFolder(_ folder: Binding<UInt64?>, deleted: @escaping () -> Void = {}) -> some View {
        modifier(DeleteDocFolderModifier(folder: folder, deleted: deleted))
    }
}

private struct DeleteDocFolderModifier: ViewModifier {
    @Environment(SyncClient.self) private var client
    @Binding var folder: UInt64?
    let deleted: () -> Void

    func body(content: Content) -> some View {
        let name = folder.flatMap { client.view.docFolder($0) }.map(folderName) ?? ""
        content.confirmationDialog("Delete folder", isPresented: Binding(isPresent: $folder), titleVisibility: .visible, presenting: folder) { f in
            Button("Delete", role: .destructive) {
                if client.trashDocFolder(f) { deleted() }
            }
            .accessibilityIdentifier("confirmDeleteDocFolder")
        } message: { _ in
            Text("Delete the folder \"\(name)\" for everyone? It goes to Trash. Its docs stay, in no folder.")
        }
    }
}

/// A folder's name as shown: "Untitled" while it has none.
func folderName(_ f: DocFolderView) -> String { f.isUntitled ? String(localized: "Untitled") : f.name }

/// Docs' Folders section: each folder with how many docs it holds, and New
/// folder. While `reordering`, the folders are dragged into an order.
struct DocFoldersSection: View {
    @Environment(SyncClient.self) private var client
    @Binding var prompt: DocFolderPrompt?
    @Binding var deleting: UInt64?
    @Binding var reordering: EditMode

    var body: some View {
        let v = client.view
        let folders = v.docFoldersInOrder
        if !folders.isEmpty || client.canEdit {
            Section {
                ForEach(folders) { f in
                    let n = topDocs(client).filter { v.folder(of: $0) == f.id }.count
                    NavigationLink(value: Nav.Route.docFolder(f.id)) {
                        HStack(spacing: 14) {
                            Image(systemName: "folder").font(.system(size: 17)).foregroundStyle(.secondary).frame(width: 26)
                            Text(verbatim: folderName(f)).font(.system(size: 16)).lineLimit(1)
                            Spacer()
                            if n > 0 { Text("\(n)").font(.system(size: 15)).foregroundStyle(.secondary).monospacedDigit() }
                        }
                        .frame(minHeight: 32)
                    }
                    .accessibilityIdentifier("docFolder-\(f.id)")
                    .contextMenu {
                        if client.canEdit {
                            DocFolderMenuItems(folder: f.id, prompt: $prompt, deleting: $deleting)
                            if folders.count > 1 {
                                Button { withAnimation { reordering = .active } } label: {
                                    Label("Reorder folders", systemImage: "arrow.up.arrow.down")
                                }
                                .accessibilityIdentifier("reorderDocFoldersButton")
                            }
                        }
                    }
                }
                .onMove { from, to in
                    guard client.canEdit, let i = from.first else { return }
                    var ids = folders.map(\.id)
                    ids.move(fromOffsets: from, toOffset: to)
                    client.edit { d, _ in Edits.placeDocFolder(&d, order: ids, moved: folders[i].id) }
                }
                if client.canEdit && !reordering.isEditing {
                    Button { prompt = .new(doc: nil) } label: {
                        HStack(spacing: 14) {
                            Image(systemName: "folder.badge.plus").font(.system(size: 17)).frame(width: 26)
                            Text("New folder").font(.system(size: 16))
                        }
                        .frame(minHeight: 32)
                    }
                    .accessibilityIdentifier("newDocFolderButton")
                }
            } header: {
                CalmHeader("Folders")
            }
        }
    }
}

/// A folder's menu rows: Rename folder, New doc in it, Delete folder.
struct DocFolderMenuItems: View {
    @Environment(SyncClient.self) private var client
    @Environment(Nav.self) private var nav
    let folder: UInt64
    @Binding var prompt: DocFolderPrompt?
    @Binding var deleting: UInt64?

    var body: some View {
        Button { prompt = .rename(folder) } label: { Label("Rename folder", systemImage: "pencil") }
            .accessibilityIdentifier("renameDocFolderButton")
        Button { newDoc(inFolder: folder, client: client, nav: nav) } label: { Label("New doc", systemImage: "doc.badge.plus") }
            .accessibilityIdentifier("newDocInFolderMenuButton")
        Button(role: .destructive) { deleting = folder } label: { Label("Delete folder", systemImage: "trash") }
            .accessibilityIdentifier("deleteDocFolderButton")
    }
}

/// A new doc in `folder` (new_doc_in_folder), open for writing.
@MainActor
func newDoc(inFolder folder: UInt64, client: SyncClient, nav: Nav) {
    let id = client.newId()
    let space = client.editableSpaces.first { $0.privateOwner == nil }?.id
    guard client.edit({ d, me in Edits.addDoc(&d, inFolder: folder, space: space, me: me, id: id, ts: nowTs()) }) else { return }
    nav.newDoc = id
    nav.path.append(.doc(id))
}

/// A folder's page: its docs in the sidebar's order (put in order by hand,
/// else last edited first), and + for a new one. Reorder docs in its menu
/// gives them drag handles.
struct DocsInFolderView: View {
    @Environment(SyncClient.self) private var client
    @Environment(Nav.self) private var nav
    @Environment(\.dismiss) private var dismiss
    let folderId: UInt64
    @State private var prompt: DocFolderPrompt?
    @State private var deleting: UInt64?
    @State private var reordering: EditMode = .inactive

    var body: some View {
        let v = client.view
        if let f = v.docFolder(folderId) {
            let docs = v.inSideOrder(topDocs(client).filter { v.folder(of: $0) == folderId })
            List {
                CalmTitle(verbatim: folderName(f), icon: Image(systemName: "folder").font(.system(size: 24, weight: .semibold)).foregroundStyle(.secondary))
                if docs.isEmpty {
                    EmptyNote(title: "No docs in this folder", systemImage: "folder",
                              detail: "Make one with +, or move a doc here from its ⋯ menu.")
                        .listRowBackground(Color.clear)
                } else {
                    Section {
                        ForEach(docs) { d in DocRow(doc: d) }
                            .onMove { from, to in
                                guard let i = from.first else { return }
                                var ids = docs.map(\.id)
                                ids.move(fromOffsets: from, toOffset: to)
                                let editable = Set(ids.filter { client.canEdit(doc: $0) })
                                client.edit { d, _ in
                                    Edits.placeDoc(&d, order: ids, moved: docs[i].id, editable: { editable.contains($0) })
                                }
                            }
                    }
                }
            }
            .environment(\.editMode, $reordering)
            .calmList()
            .calmBar(folderName(f))
            .floatingAdd("New doc", id: "newDocInFolderButton", allowed: !reordering.isEditing) {
                newDoc(inFolder: folderId, client: client, nav: nav)
            }
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    if reordering.isEditing {
                        Button("Done") { withAnimation { reordering = .inactive } }
                            .accessibilityIdentifier("reorderDone")
                    } else {
                        Menu {
                            DocFolderMenuItems(folder: folderId, prompt: $prompt, deleting: $deleting)
                            if docs.count > 1 {
                                Button { withAnimation { reordering = .active } } label: {
                                    Label("Reorder docs", systemImage: "arrow.up.arrow.down")
                                }
                                .accessibilityIdentifier("reorderDocsButton")
                            }
                        } label: {
                            Image(systemName: "ellipsis.circle")
                        }
                        .disabled(!client.canEdit)
                        .accessibilityLabel("Folder options")
                        .accessibilityIdentifier("docFolderMenu")
                    }
                }
            }
            .docFolderPrompt($prompt)
            .confirmDeleteDocFolder($deleting) { dismiss() }
        } else {
            EmptyNote(title: "This folder is gone", systemImage: "folder")
        }
    }
}

/// A doc's Move to folder (top level docs only; a sub page goes with its
/// page): no folder, each folder (the one it is in checked) and a new one.
struct MoveToFolderMenu: View {
    @Environment(SyncClient.self) private var client
    let doc: DocView
    @Binding var prompt: DocFolderPrompt?

    var body: some View {
        let v = client.view
        let now = v.folder(of: doc)
        Menu {
            Button {
                client.edit { d, _ in Edits.fileDoc(&d, doc: doc.id, folder: nil) }
            } label: { CheckedLabel("No folder", checked: now == nil) }
                .accessibilityIdentifier("noDocFolderButton")
            ForEach(v.docFoldersInOrder) { f in
                Button {
                    client.edit { d, _ in Edits.fileDoc(&d, doc: doc.id, folder: f.id) }
                } label: { CheckedLabel(folderName(f), checked: now == f.id) }
                    .accessibilityIdentifier("intoDocFolder-\(f.id)")
            }
            Divider()
            Button { prompt = .new(doc: doc.id) } label: { Label("New folder", systemImage: "folder.badge.plus") }
                .accessibilityIdentifier("intoNewDocFolderButton")
        } label: {
            Label("Move to folder", systemImage: "folder")
        }
        .accessibilityIdentifier("moveToFolderMenu")
    }
}
