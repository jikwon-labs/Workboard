// The rest of the Mac's doc page and Docs hub, for the iPhone: the word
// count, the page's headings (its table of contents), a doc's tags, moving
// a doc to another space, marking it as a meeting note or a wiki, putting a
// sub page up, down or under another page, linking a task, the Docs
// filters and Popular Wikis with the opens they count (src/app/docs.rs
// doc_format_bar, doc_headings, doc_tags_row, doc_edit_items, page_edit_items,
// move_doc_to_space, shift_page, move_page; src/app/hubs.rs DOC_FILTERS,
// doc_in_filter, popular_wikis, count_doc_view). Written in the Mac's format.

import Foundation

extension Edits {
    /// The Mac's word count under a doc: its words split at white space.
    public static func docWordCount(_ body: String) -> Int {
        body.split(whereSeparator: { $0.isWhitespace }).count
    }

    /// The page's headings for its table of contents (doc_headings): level,
    /// text and the line it is on (from 0). "# " to "### " at the start of
    /// a line, outside ``` blocks, with words after the marks.
    public static func docHeadings(_ body: String) -> [(level: Int, text: String, line: Int)] {
        var out: [(Int, String, Int)] = []
        var inCode = false
        for (i, line) in body.components(separatedBy: "\n").enumerated() {
            if line.drop(while: { $0 == " " || $0 == "\t" }).hasPrefix("```") {
                inCode.toggle()
                continue
            }
            if inCode { continue }
            for (mark, level) in [("### ", 3), ("## ", 2), ("# ", 1)] where line.hasPrefix(mark) {
                let text = line.dropFirst(mark.count).trimmingCharacters(in: .whitespaces)
                if !text.isEmpty { out.append((level, text, i)) }
                break
            }
        }
        return out
    }

    // MARK: tags

    /// Every tag on the workspace's docs, sorted whatever their case
    /// (doc_tags): what "+ Tag" offers and the Docs tag filter lists.
    public static func docTags(_ data: JSON) -> [String] {
        let all = (data["docs"]?.array ?? []).flatMap { ($0["tags"]?.array ?? []).compactMap(\.string) }
        var out: [String] = []
        for t in all.sorted(by: { $0.lowercased() < $1.lowercased() }) where out.last != t { out.append(t) }
        return out
    }

    /// Puts a tag on a doc (trimmed; one it has already isn't added twice).
    @discardableResult
    public static func addDocTag(_ data: inout JSON, doc: UInt64, tag: String, ts: Int64) -> Bool {
        let t = tag.trimmed
        guard !t.isEmpty else { return false }
        return data.tryUpdateItem(at: "docs", id: doc) { j in
            var tags = (j["tags"]?.array ?? []).compactMap(\.string)
            guard !tags.contains(t) else { return false }
            tags.append(t)
            j["tags"] = .array(tags.map { .string($0) })
            j["updated"] = .int(ts)
            return true
        }
    }

    /// Takes a tag off a doc. The Mac leaves "tags" out when there are none.
    @discardableResult
    public static func removeDocTag(_ data: inout JSON, doc: UInt64, tag: String) -> Bool {
        data.tryUpdateItem(at: "docs", id: doc) { j in
            var tags = (j["tags"]?.array ?? []).compactMap(\.string)
            guard tags.contains(tag) else { return false }
            tags.removeAll { $0 == tag }
            j["tags"] = tags.isEmpty ? nil : .array(tags.map { .string($0) })
            return true
        }
    }

    // MARK: where a doc is

    /// The top page of the doc a page belongs to (doc_root).
    public static func docRoot(_ data: JSON, _ id: UInt64) -> UInt64 {
        let parents = Dictionary((data["docs"]?.array ?? []).map { ($0["id"]?.uint ?? 0, $0["parent"]?.uint) }, uniquingKeysWith: { a, _ in a })
        var cur = id
        var seen: Set<UInt64> = [id]
        while let p = parents[cur] ?? nil, parents[p] != nil, seen.insert(p).inserted { cur = p }
        return cur
    }

    /// Moves a doc, with all its pages, to a space (nil: the workspace, in
    /// no space), as the Mac's Move to Space.
    @discardableResult
    public static func moveDocToSpace(_ data: inout JSON, doc: UInt64, space: UInt64?, ts: Int64) -> Bool {
        let ids = Set(docSubtree(data, docRoot(data, doc)))
        guard var docs = data["docs"]?.array else { return false }
        var changed = false
        for i in docs.indices where ids.contains(docs[i]["id"]?.uint ?? 0) {
            docs[i]["space"] = space.map { .id($0) } ?? .null
            docs[i]["updated"] = .int(ts)
            changed = true
        }
        if changed { data["docs"] = .array(docs) }
        return changed
    }

    /// Mark (or unmark) as Meeting Note.
    @discardableResult
    public static func setDocMeetingNote(_ data: inout JSON, doc: UInt64, _ on: Bool) -> Bool {
        data.tryUpdateItem(at: "docs", id: doc) { j in
            guard (j["meeting_note"]?.bool ?? false) != on else { return false }
            j["meeting_note"] = .bool(on)
            return true
        }
    }

    /// Mark (or unmark) as Wiki. Unmarking writes false, as the Mac does.
    @discardableResult
    public static func setDocWiki(_ data: inout JSON, doc: UInt64, _ on: Bool) -> Bool {
        data.tryUpdateItem(at: "docs", id: doc) { j in
            guard (j["wiki"]?.bool ?? false) != on else { return false }
            j["wiki"] = .bool(on)
            return true
        }
    }

    // MARK: sub pages

    /// Move up / Move down: the page swaps places with the page before or
    /// after it under the same parent, in the docs' order (shift_page).
    @discardableResult
    public static func shiftPage(_ data: inout JSON, doc: UInt64, up: Bool) -> Bool {
        guard var docs = data["docs"]?.array, let me = docs.firstIndex(where: { $0["id"]?.uint == doc }) else { return false }
        let parent = docs[me]["parent"]?.uint
        let sibs = docs.indices.filter { docs[$0]["parent"]?.uint == parent }
        guard let k = sibs.firstIndex(of: me) else { return false }
        let j = up ? k - 1 : k + 1
        guard sibs.indices.contains(j) else { return false }
        docs.swapAt(sibs[k], sibs[j])
        data["docs"] = .array(docs)
        return true
    }

    /// The pages a page may move under (Move to): the pages of its doc that
    /// are not it or under it, in the order the Mac lists them.
    public static func pageTargets(_ data: JSON, page: UInt64) -> [UInt64] {
        let skip = Set(docSubtree(data, page))
        return docSubtree(data, docRoot(data, page)).filter { !skip.contains($0) }
    }

    /// Puts a page under another page of its doc (move_page); never under
    /// itself or a page under it.
    @discardableResult
    public static func movePage(_ data: inout JSON, page: UInt64, under parent: UInt64, ts: Int64) -> Bool {
        guard !docSubtree(data, page).contains(parent) else { return false }
        return data.tryUpdateItem(at: "docs", id: page) { j in
            guard j["parent"]?.uint != parent else { return false }
            j["parent"] = .id(parent)
            j["updated"] = .int(ts)
            return true
        }
    }

    // MARK: opens (Popular Wikis)

    /// How far back Popular Wikis counts opens (DOC_VIEW_DAYS).
    public static let docViewDays: Int64 = 30

    /// Counts an open of a doc by me (count_doc_view): my entry in its
    /// "views" gets the time, opens older than 30 days dropped.
    @discardableResult
    public static func countDocView(_ data: inout JSON, doc: UInt64, me: UInt64, now: Int64, newId: () -> UInt64) -> Bool {
        data.tryUpdateItem(at: "docs", id: doc) { j in
            var views = j["views"]?.array ?? []
            let since = now - docViewDays * 86_400
            if let i = views.firstIndex(where: { $0["member"]?.uint == me }) {
                var at = (views[i]["at"]?.array ?? []).compactMap(\.int).filter { $0 >= since }
                at.append(now)
                views[i]["at"] = .array(at.map { .int($0) })
            } else {
                views.append(["id": .id(newId()), "member": .id(me), "at": [.int(now)]])
            }
            j["views"] = .array(views)
            return true
        }
    }

    /// The Wikis among `docs`, most popular first: opens in the last 30
    /// days, then the latest edit, then the id (popular_wikis).
    public static func popularWikis(_ docs: [DocView], now: Int64) -> [(doc: DocView, opens: Int)] {
        let since = now - docViewDays * 86_400
        return docs.filter(\.wiki)
            .map { ($0, $0.opens.filter { $0 >= since }.count) }
            .sorted { a, b in
                if a.1 != b.1 { return a.1 > b.1 }
                if a.0.updated != b.0.updated { return a.0.updated > b.0.updated }
                return a.0.id < b.0.id
            }
    }
}

extension Edits {
    /// The archived docs (Docs > Archived), which the workspace view leaves out.
    public static func archivedDocs(_ data: JSON) -> [DocView] {
        (data["docs"]?.array ?? []).map(DocView.init).filter(\.archived)
    }
}

// MARK: the Docs filters

/// The Docs hub's filters, in the Mac's order (DOC_FILTERS).
public enum DocFilter: String, CaseIterable, Sendable {
    case all, mine, favorites, shared, privateDocs, meetings, wikis, archived

    /// The Mac's name for it (the app shows it translated).
    public var label: String {
        switch self {
        case .all: return "All Docs"
        case .mine: return "My Docs"
        case .favorites: return "Favorites"
        case .shared: return "Shared with me"
        case .privateDocs: return "Private"
        case .meetings: return "Meeting Notes"
        case .wikis: return "Wikis"
        case .archived: return "Archived"
        }
    }

    /// Whether doc `d` is in this filter (doc_in_filter); `starred` is the
    /// workspace's extra.starred ("doc:ID").
    public func fits(_ d: DocView, me: UInt64, starred: Set<String> = []) -> Bool {
        switch self {
        case .all: return !d.archived
        case .mine: return d.owner == me && !d.archived
        case .favorites: return !d.archived && starred.contains("doc:\(d.id)")
        case .shared: return d.owner != me && !d.isPrivate && !d.archived
        case .privateDocs: return d.isPrivate && !d.archived
        case .meetings: return d.meetingNote && !d.archived
        case .wikis: return d.wiki && !d.archived
        case .archived: return d.archived
        }
    }

    /// Whether it gets a line of its own in this filter's list (doc_listed):
    /// top level docs, except in Favorites, where a starred page is listed.
    public func lists(_ d: DocView, me: UInt64, starred: Set<String> = []) -> Bool {
        (d.parent == nil || self == .favorites) && fits(d, me: me, starred: starred)
    }
}

extension DocFormat {
    /// Link task: the task's "[task:ID]" mark put in at UTF-16 offset `at`
    /// (the Mac puts it at the cursor as is). Returns the text and the
    /// cursor after the mark.
    public static func insertTaskMark(_ text: String, at: Int, task: UInt64) -> (text: String, cursor: Int) {
        let s = NSMutableString(string: text)
        let c = min(max(at, 0), s.length)
        let mark = "[task:\(task)]"
        s.insert(mark, at: c)
        return (s as String, c + (mark as NSString).length)
    }
}
