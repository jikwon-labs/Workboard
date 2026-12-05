// Links to docs (and tasks and whiteboards) written into messages, task
// comments and task descriptions, the same as the Mac: typing "[[" lists the
// docs, and the one picked goes in as its workboard://doc/ID link followed
// by a space (src/app/chat.rs put_doc_link, nav.rs doc_word, doc_choices).
// Shown, a link reads as the name of what it points to; one this workspace
// doesn't have (or I can't see) shows as typed (nav.rs find_links,
// kept.rs shown_text, comments.rs comment_body).

import Foundation

public enum DocLinks {
    /// The doc name being typed after a "[[" at the end of `text`: what
    /// follows the last "[[", as long as no "]]" or new line came after it.
    public static func word(_ text: String) -> String? {
        guard let at = text.range(of: "[[", options: .backwards) else { return nil }
        let w = text[at.upperBound...]
        return w.contains("]]") || w.contains("\n") ? nil : String(w)
    }

    /// `text` with the "[[" being typed at its end (and the title typed
    /// after it) replaced by the link of doc `id` and a space.
    public static func put(_ text: String, doc id: UInt64) -> String {
        var t = text
        if let w = word(text) {
            t.removeLast(w.count + 2)
        }
        return t + ItemLink.doc(id).url + " "
    }

    /// The docs a "[[" offers: those in `docs` (the ones I can see) whose
    /// title has `query` in it, any case, most recently changed first, at
    /// most `max`, each with the name it shows by ("Untitled" for none).
    public static func choices(_ docs: [DocView], query: String, max: Int = 8, untitled: String = "Untitled") -> [(id: UInt64, title: String)] {
        let q = query.trimmingCharacters(in: .whitespaces).lowercased()
        return docs
            .filter { !$0.archived && (q.isEmpty || $0.title.lowercased().contains(q)) }
            .sorted { $0.updated > $1.updated }
            .prefix(max)
            .map { d in
                let t = d.title.trimmingCharacters(in: .whitespaces)
                return (d.id, t.isEmpty ? untitled : t)
            }
    }

    /// The workboard:// links in `text` that `ItemLink.parse` reads, in
    /// order, with the characters each takes (trailing punctuation such as
    /// "," or "." is not part of it), as the Mac's find_links.
    public static func find(_ text: String) -> [(range: Range<String.Index>, link: ItemLink)] {
        guard text.contains("workboard://") else { return [] }
        var out: [(Range<String.Index>, ItemLink)] = []
        var i = text.startIndex
        while i < text.endIndex {
            // one word at a time
            guard let start = text[i...].firstIndex(where: { !$0.isWhitespace }) else { break }
            let end = text[start...].firstIndex(where: \.isWhitespace) ?? text.endIndex
            let word = text[start..<end]
            if let at = word.range(of: "workboard://") {
                var clean = word[at.lowerBound...]
                while let last = clean.last, "/.,)>\"'".contains(last) { clean = clean.dropLast() }
                if let link = ItemLink.parse(String(clean)) {
                    out.append((clean.startIndex..<clean.endIndex, link))
                }
            }
            i = end
        }
        return out
    }

    /// A doc's "[task:ID]" marks (the Mac's Link task, src/app/docs.rs
    /// render_markdown), in order, with the characters each takes.
    public static func taskMarks(_ text: String) -> [(range: Range<String.Index>, task: UInt64)] {
        var out: [(Range<String.Index>, UInt64)] = []
        var from = text.startIndex
        while let open = text.range(of: "[task:", range: from..<text.endIndex) {
            guard let close = text[open.upperBound...].firstIndex(of: "]") else { break }
            out.append((open.lowerBound..<text.index(after: close), UInt64(text[open.upperBound..<close]) ?? 0))
            from = text.index(after: close)
        }
        return out
    }

    /// `text` with each link `find` reads named by `title` (nil: shown as
    /// typed) and made a link to open, keeping the look of the characters
    /// it replaces. With `mark`, a doc's "[task:ID]" marks too, named by it.
    public static func named(_ text: AttributedString, title: (ItemLink) -> String?, mark: ((UInt64) -> String)? = nil) -> AttributedString {
        let s = String(text.characters)
        var found: [(Range<String.Index>, ItemLink, String?)] = find(s).map { ($0.range, $0.link, title($0.link)) }
        if let mark {
            found += taskMarks(s).map { ($0.range, ItemLink.task($0.task), mark($0.task)) }
            found.sort { $0.0.lowerBound < $1.0.lowerBound }
        }
        guard !found.isEmpty else { return text }
        var out = text
        for (r, link, name) in found.reversed() {
            let lo = s.distance(from: s.startIndex, to: r.lowerBound)
            let n = s.distance(from: r.lowerBound, to: r.upperBound)
            let chars = out.characters
            guard lo + n <= chars.count else { continue }
            let a = chars.index(chars.startIndex, offsetBy: lo)
            let b = chars.index(a, offsetBy: n)
            let url = URL(string: link.url)
            guard let name else {
                out[a..<b].link = url
                continue
            }
            var shown = AttributedString(name)
            if let first = out[a..<b].runs.first {
                shown.mergeAttributes(first.attributes)
            }
            shown.link = url
            out.replaceSubrange(a..<b, with: shown)
        }
        return out
    }

    /// `named` on plain text.
    public static func named(_ text: String, title: (ItemLink) -> String?) -> AttributedString {
        named(AttributedString(text), title: title)
    }

    /// Whether `text` has a link `find` reads.
    public static func has(_ text: String) -> Bool { !find(text).isEmpty }
}
