// A doc's ⋯ menu rows that read or copy it, as on the Mac: Copy link
// (nav::doc_link), Export as Markdown (export_doc in src/app/together.rs)
// and Duplicate (duplicate_doc in src/app/docs.rs).

import Foundation

extension WorkspaceView {
    /// A page and every page under it, the page first (doc_subtree).
    public func docSubtree(_ id: UInt64) -> [UInt64] {
        Edits.docSubtree(docs.map { ($0.id, $0.parent) }, id)
    }

    /// export_doc's text: the page under its title, who owns it and when it
    /// was last changed (local time), then its sub pages as sections, one
    /// heading level down per level. Nil when the doc is gone.
    public func docMarkdown(_ id: UInt64, timeZone: TimeZone = .current) -> String? {
        guard let d = docs.first(where: { $0.id == id }) else { return nil }
        let author = member(d.owner)?.name ?? ""
        let f = DateFormatter()
        f.locale = Locale(identifier: "en_US_POSIX")
        f.timeZone = timeZone
        f.dateFormat = "yyyy-MM-dd HH:mm"
        let when = f.string(from: Date(timeIntervalSince1970: TimeInterval(d.updated)))
        var text = "# \(d.title)\n\n_\(author) \u{2022} last updated \(when)_\n\n\(d.body)\n"
        var seen: [UInt64] = [d.id]
        func subs(_ parent: UInt64, _ level: Int) {
            for c in docs where c.parent == parent {
                if seen.contains(c.id) { continue }
                seen.append(c.id)
                text += "\n\(String(repeating: "#", count: min(level, 6))) \(c.title)\n\n\(c.body)\n"
                subs(c.id, level + 1)
            }
        }
        subs(d.id, 2)
        return text
    }

    /// The exported file's name, as the Mac names it in its Docs archive:
    /// "Title (12345).md", the title's other characters made "_".
    public func docExportName(_ id: UInt64) -> String? {
        guard let d = docs.first(where: { $0.id == id }) else { return nil }
        // char by char as Rust's is_alphanumeric sees them
        var scalars = String.UnicodeScalarView()
        for s in d.title.unicodeScalars {
            let keep = s.properties.isAlphabetic || s.properties.numericType != nil || s == " " || s == "-" || s == "_"
            scalars.append(keep ? s : "_")
        }
        let safe = String(scalars).trimmingCharacters(in: .whitespaces)
        return "\(safe.isEmpty ? "Untitled" : safe) (\(d.id % 100_000)).md"
    }
}

extension Edits {
    static func docSubtree(_ docs: [(id: UInt64, parent: UInt64?)], _ id: UInt64) -> [UInt64] {
        var out = [id]
        var i = 0
        while i < out.count {
            let cur = out[i]
            for d in docs where d.parent == cur && !out.contains(d.id) { out.append(d.id) }
            i += 1
        }
        return out
    }

    /// duplicate_doc: copies a page with all its sub pages, right after the
    /// original. The copy of the page is "Title (copy)", its sub pages keep
    /// their titles under it; all are mine, made now, unread and with no
    /// Version history of their own. `newIds` gives one id per page (the
    /// page's subtree, page first). Returns the copy's id.
    @discardableResult
    public static func duplicateDoc(_ data: inout JSON, doc: UInt64, newIds: [UInt64], me: UInt64, ts: Int64) -> UInt64? {
        var docs = data["docs"]?.array ?? []
        let ids = docSubtree(docs.map { ($0["id"]?.uint ?? 0, $0["parent"]?.uint) }, doc)
        let olds = ids.compactMap { i in docs.first { $0["id"]?.uint == i } }
        guard !olds.isEmpty, newIds.count >= ids.count else { return nil }
        var map: [UInt64: UInt64] = [:]
        for (old, new) in zip(ids, newIds) { map[old] = new }
        let copies: [JSON] = olds.map { o in
            var d = o
            let id = o["id"]?.uint ?? 0
            if id == doc {
                d["title"] = .string("\(o["title"]?.string ?? "") (copy)")
            } else {
                d["parent"] = o["parent"]?.uint.flatMap { map[$0] }.map(JSON.id) ?? .null
            }
            d["id"] = .id(map[id] ?? 0)
            d["owner"] = .id(me)
            d["created"] = .int(ts)
            d["updated"] = .int(ts)
            // a copy starts unread (the view entries' ids are the original's)
            // and with no history (nor are the versions' ids its own); the
            // Mac leaves both out when empty
            d["views"] = nil
            d["versions"] = nil
            return d
        }
        let at = docs.firstIndex { $0["id"]?.uint == doc }.map { $0 + 1 } ?? docs.count
        docs.insert(contentsOf: copies, at: at)
        data["docs"] = .array(docs)
        return map[doc]
    }
}
