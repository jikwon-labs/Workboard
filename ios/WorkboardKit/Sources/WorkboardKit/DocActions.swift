// A doc's ⋯ menu rows that read or copy it, as on the Mac: Copy link
// (nav::doc_link), Export as Markdown (export_doc in src/app/together.rs)
// and Duplicate (duplicate_doc in src/app/docs.rs). They read the copy's
// docs as the Mac does, archived pages too.

import Foundation

extension Edits {
    /// A page and every page under it, the page first (doc_subtree).
    public static func docSubtree(_ data: JSON, _ id: UInt64) -> [UInt64] {
        let docs = (data["docs"]?.array ?? []).map { ($0["id"]?.uint ?? 0, $0["parent"]?.uint) }
        var out = [id]
        var i = 0
        while i < out.count {
            let cur = out[i]
            for d in docs where d.1 == cur && !out.contains(d.0) { out.append(d.0) }
            i += 1
        }
        return out
    }

    /// export_doc's text: the page under its title, who owns it and when it
    /// was last changed (local time), then its sub pages as sections, one
    /// heading level down per level. Nil when the doc is gone.
    public static func docMarkdown(_ data: JSON, doc id: UInt64, timeZone: TimeZone = .current) -> String? {
        let docs = data["docs"]?.array ?? []
        guard let d = docs.first(where: { $0["id"]?.uint == id }) else { return nil }
        let owner = d["owner"]?.uint ?? 0
        let author = (data["members"]?.array ?? []).first { $0["id"]?.uint == owner }.map { MemberView($0).name } ?? ""
        let f = DateFormatter()
        f.locale = Locale(identifier: "en_US_POSIX")
        f.timeZone = timeZone
        f.dateFormat = "yyyy-MM-dd HH:mm"
        let when = f.string(from: Date(timeIntervalSince1970: TimeInterval(d["updated"]?.int ?? 0)))
        func title(_ j: JSON) -> String { j["title"]?.string ?? "" }
        func body(_ j: JSON) -> String { j["body"]?.string ?? "" }
        var text = "# \(title(d))\n\n_\(author) \u{2022} last updated \(when)_\n\n\(body(d))\n"
        var seen: [UInt64] = [id]
        func subs(_ parent: UInt64, _ level: Int) {
            for c in docs where c["parent"]?.uint == parent {
                let cid = c["id"]?.uint ?? 0
                if seen.contains(cid) { continue }
                seen.append(cid)
                text += "\n\(String(repeating: "#", count: min(level, 6))) \(title(c))\n\n\(body(c))\n"
                subs(cid, level + 1)
            }
        }
        subs(id, 2)
        return text
    }

    /// The exported file's name, as the Mac names it in its Docs archive:
    /// "Title (12345).md", the title's other characters made "_".
    public static func docExportName(_ data: JSON, doc id: UInt64) -> String? {
        guard let d = (data["docs"]?.array ?? []).first(where: { $0["id"]?.uint == id }) else { return nil }
        // char by char as Rust's is_alphanumeric sees them
        var scalars = String.UnicodeScalarView()
        for s in (d["title"]?.string ?? "").unicodeScalars {
            let keep = s.properties.isAlphabetic || s.properties.numericType != nil || s == " " || s == "-" || s == "_"
            scalars.append(keep ? s : "_")
        }
        let safe = String(scalars).trimmingCharacters(in: .whitespaces)
        return "\(safe.isEmpty ? "Untitled" : safe) (\(id % 100_000)).md"
    }

    /// duplicate_doc: copies a page with all its sub pages, right after the
    /// original. The copy of the page is "Title (copy)", its sub pages keep
    /// their titles under it; all are mine, made now, unread and with no
    /// Version history of their own. `newId` gives each copy its id.
    /// Returns the copy's id.
    @discardableResult
    public static func duplicateDoc(_ data: inout JSON, doc: UInt64, me: UInt64, ts: Int64, newId: () -> UInt64) -> UInt64? {
        var docs = data["docs"]?.array ?? []
        let olds = docSubtree(data, doc).compactMap { i in docs.first { $0["id"]?.uint == i } }
        guard !olds.isEmpty else { return nil }
        var map: [UInt64: UInt64] = [:]
        for o in olds { map[o["id"]?.uint ?? 0] = newId() }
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
            // nor the original's comments (their ids are the original's)
            // and reactions
            d["comments"] = nil
            d["reactions"] = nil
            return d
        }
        let at = docs.firstIndex { $0["id"]?.uint == doc }.map { $0 + 1 } ?? docs.count
        docs.insert(contentsOf: copies, at: at)
        data["docs"] = .array(docs)
        return map[doc]
    }
}
