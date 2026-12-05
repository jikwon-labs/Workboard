// The Docs folders, as the Mac's Docs sidebar has them
// (src/app/hubs/doc_folders.rs): extra.doc_folders is the team's list of
// folders ({id, name, by, created}, DocFolder in src/model/extra.rs) and a
// top level doc says which one it is filed in (Doc::folder). Taking a doc out
// of its folder writes 0 rather than leaving the field out, so it never goes
// back to missing. A folder that was deleted counts as none; its docs stay
// where they are and are back in it when the folder is restored from Trash.
// Anyone who may make docs adds, renames or deletes a folder (the sync shares
// the list item by item, like the Mac's).

import Foundation

/// A Docs folder (DocFolder in src/model/extra.rs).
public struct DocFolderView: Identifiable, Hashable, Sendable {
    public let id: UInt64
    /// As typed; empty for none (shown as "Untitled").
    public let name: String
    /// Who made it.
    public let by: UInt64
    public let created: Int64

    init(_ j: JSON) {
        id = j["id"]?.uint ?? 0
        name = j["name"]?.string ?? ""
        by = j["by"]?.uint ?? 0
        created = j["created"]?.int ?? 0
    }

    /// No name to show ("Untitled" in its place).
    public var isUntitled: Bool { name.trimmed.isEmpty }
}

extension WorkspaceView {
    /// The folders by name, as the Mac lists them (doc_folders_by_name):
    /// ignoring case, the older first for the same name.
    public var docFoldersByName: [DocFolderView] {
        docFolders.sorted { a, b in
            let x = a.isUntitled ? "untitled" : a.name.lowercased()
            let y = b.isUntitled ? "untitled" : b.name.lowercased()
            return x != y ? x < y : a.id < b.id
        }
    }

    public func docFolder(_ id: UInt64) -> DocFolderView? { docFolders.first { $0.id == id } }

    /// The folder `doc` is listed under (doc_folder_of): the one it is filed
    /// in, while that folder is there. Sub pages go with their page and are
    /// in none themselves.
    public func folder(of doc: DocView) -> UInt64? {
        guard doc.parent == nil, let f = doc.folder, docFolders.contains(where: { $0.id == f }) else { return nil }
        return f
    }
}

extension Edits {
    /// new_doc_folder: a folder for everyone, named `name` (trimmed).
    public static func newDocFolder(_ data: inout JSON, name: String, me: UInt64, id: UInt64, ts: Int64) {
        data.append(at: "extra.doc_folders", ["id": .id(id), "name": .string(name.trimmed), "by": .id(me), "created": .int(ts)])
    }

    /// rename_doc_folder. An empty name keeps the one it has (the iPhone asks
    /// in a prompt, where nothing typed means no change).
    @discardableResult
    public static func renameDocFolder(_ data: inout JSON, folder: UInt64, to name: String) -> Bool {
        let clean = name.trimmed
        guard !clean.isEmpty else { return false }
        return data.tryUpdateItem(at: "extra.doc_folders", id: folder) { f in
            guard f["name"]?.string != clean else { return false }
            f["name"] = .string(clean)
            return true
        }
    }

    /// delete_doc_folder: the folder leaves the list for everyone and comes
    /// back as a Trash item ("Doc folder", its JSON as the payload). Its docs
    /// keep saying it is theirs, so they are back in it when it is restored.
    public static func deleteDocFolder(_ data: inout JSON, folder: UInt64, trashId: UInt64, ts: Int64) -> TrashItem? {
        var all = data.at("extra.doc_folders")?.array ?? []
        guard let i = all.firstIndex(where: { $0["id"]?.uint == folder }) else { return nil }
        let f = all.remove(at: i)
        data.set("extra.doc_folders", .array(all))
        // an unnamed one is titled "Untitled" in Trash, in the phone's language
        return TrashItem(id: trashId, kind: "Doc folder", title: (f["name"]?.string ?? "").trimmed, deleted: ts, payload: f.serialized())
    }

    /// restore_doc_folder: a folder back from Trash (unless it is there).
    static func restoreDocFolder(_ data: inout JSON, _ item: TrashItem) {
        guard let f = try? JSON(parsing: Data(item.payload.utf8)), let id = f["id"]?.uint else { return }
        guard !(data.at("extra.doc_folders")?.array ?? []).contains(where: { $0["id"]?.uint == id }) else { return }
        data.append(at: "extra.doc_folders", f)
    }

    /// A new doc filed in `folder` (new_doc_in_folder): like the New button
    /// makes one, then into the folder.
    public static func addDoc(_ data: inout JSON, inFolder folder: UInt64, space: UInt64?, me: UInt64, id: UInt64, ts: Int64) {
        addDoc(&data, title: "Untitled", space: space, me: me, id: id, ts: ts)
        fileDoc(&data, doc: id, folder: folder)
    }

    /// file_doc: files top level doc `doc` in `folder`, or takes it out of
    /// its folder (nil, written as 0). A sub page goes with its page and is
    /// left as it is. False when nothing changed.
    @discardableResult
    public static func fileDoc(_ data: inout JSON, doc: UInt64, folder: UInt64?) -> Bool {
        data.tryUpdateItem(at: "docs", id: doc) { d in
            guard d["parent"]?.uint == nil else { return false }
            let now = d["folder"]?.uint.flatMap { $0 == 0 ? nil : $0 }
            guard now != folder else { return false }
            d["folder"] = .id(folder ?? 0)
            return true
        }
    }
}

extension SyncClient {
    /// Delete a Docs folder for everyone, keeping it in this iPhone's Trash
    /// (its docs stay, in no folder). False when editing isn't allowed.
    @discardableResult
    public func trashDocFolder(_ folder: UInt64) -> Bool {
        let id = newId()
        var item: TrashItem?
        let ok = edit { d, _ in item = Edits.deleteDocFolder(&d, folder: folder, trashId: id, ts: nowTs()) }
        guard ok, let item else { return false }
        addToTrash(item)
        return true
    }
}
