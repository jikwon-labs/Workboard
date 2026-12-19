// Comments on a doc's text and emoji reactions to the doc (DocComment and
// doc_anchor in src/model/doc_comments.rs).
//
// Someone selects some of a doc's text and comments on it: the comment
// keeps the text selected (`quote`, as the Markdown body had it, marks
// included) and where it started (`at`, in Unicode scalars, as Rust counts
// chars). As the doc is edited the stretch is found again by its text
// (`anchor`), the copy nearest where it was; once that text is gone the
// comment stays in the doc's list with its quote.
//
// A comment or reply keeps who it @mentions (`mentions`, Mentions.swift),
// and its writer may change its text (`edited`: when).
//
// Replies sit in the same `comments` list as the comment they answer
// (`reply_to`), each an item with its own id, so two people replying at
// once both keep theirs, and someone who may only comment in a space may
// add and delete their own (SpaceGuard.swift, server/src/spaces.rs).

import Foundation

/// A comment on a stretch of a doc's text, or a reply under one.
public struct DocCommentView: Identifiable, Hashable, Sendable {
    public let id: UInt64
    public let author: UInt64
    public let text: String
    public let ts: Int64
    /// The text selected, as the body had it then. Empty in a reply.
    public let quote: String
    /// Where `quote` started in the body then, in Unicode scalars.
    public let at: Int
    /// The comment this one answers; nil for a comment on the text.
    public let replyTo: UInt64?
    /// The people it @mentions.
    public let mentions: [UInt64]
    /// When its writer last changed its text; nil if never.
    public let edited: Int64?

    init(_ j: JSON) {
        id = j["id"]?.uint ?? 0
        author = j["author"]?.uint ?? 0
        text = j["text"]?.string ?? ""
        ts = j["ts"]?.int ?? 0
        quote = j["quote"]?.string ?? ""
        at = Int(j["at"]?.int ?? 0)
        replyTo = j["reply_to"]?.uint
        mentions = (j["mentions"]?.array ?? []).compactMap(\.uint)
        edited = j["edited"]?.int
    }
}

/// Where a comment's stretch is in a body now.
public struct DocCommentMark: Hashable, Sendable {
    public let id: UInt64
    /// In Unicode scalars.
    public let range: Range<Int>
    public init(id: UInt64, range: Range<Int>) {
        self.id = id
        self.range = range
    }
}

public enum DocComments {
    /// DOC_QUOTE_MAX: the most a quote keeps of the text selected.
    public static let quoteMax = 2000

    /// The emoji grid behind a doc's "Add reaction" (EMOJIS in
    /// src/app/chat.rs, the Mac's grid).
    public static let emojis: [String] = [
        "\u{1F44D}", "\u{1F44E}", "\u{2705}", "\u{1F440}", "\u{1F389}", "\u{2764}", "\u{1F525}", "\u{1F64F}",
        "\u{1F604}", "\u{1F602}", "\u{1F60D}", "\u{1F615}", "\u{1F62E}", "\u{1F622}", "\u{1F621}", "\u{1F60E}",
        "\u{1F44F}", "\u{1F64C}", "\u{1F4AA}", "\u{1F44B}", "\u{1F44A}", "\u{1F449}", "\u{270C}", "\u{1F44C}",
        "\u{1F680}", "\u{1F4AF}", "\u{2B50}", "\u{1F4A1}", "\u{1F4CC}", "\u{1F4C5}", "\u{23F0}", "\u{1F6A7}",
        "\u{2757}", "\u{2753}", "\u{274C}", "\u{2714}", "\u{1F3AF}", "\u{1F381}", "\u{2615}", "\u{1F355}",
    ]

    /// doc_anchor: where `quote` sits in `body` now, in Unicode scalars:
    /// the copy whose start is nearest `at` (the earlier of two as near).
    /// Nil when the quote is empty or no longer in the body.
    public static func anchor(_ body: String, quote: String, at: Int) -> Range<Int>? {
        anchor(Array(body.unicodeScalars), quote: quote, at: at)
    }

    static func anchor(_ b: [Unicode.Scalar], quote: String, at: Int) -> Range<Int>? {
        let q = Array(quote.unicodeScalars)
        guard let first = q.first, q.count <= b.count else { return nil }
        var best: Int?
        var i = 0
        while i + q.count <= b.count {
            if b[i] == first && b[i..<(i + q.count)].elementsEqual(q) {
                if best.map({ abs(i - at) < abs($0 - at) }) ?? true { best = i }
                // later copies are only further away
                if i >= at { break }
            }
            i += 1
        }
        return best.map { $0..<($0 + q.count) }
    }

    /// The comments on the text (not the replies), oldest first.
    public static func threads(_ all: [DocCommentView]) -> [DocCommentView] {
        all.filter { $0.replyTo == nil }.sorted { ($0.ts, $0.id) < ($1.ts, $1.id) }
    }

    /// The replies under comment `id`, oldest first.
    public static func replies(_ all: [DocCommentView], to id: UInt64) -> [DocCommentView] {
        all.filter { $0.replyTo == id }.sorted { ($0.ts, $0.id) < ($1.ts, $1.id) }
    }

    /// comment_marks: where each comment's stretch is in `body` now,
    /// oldest comment first; comments whose text is gone are left out.
    public static func marks(_ body: String, _ all: [DocCommentView]) -> [DocCommentMark] {
        let threads = threads(all).filter { !$0.quote.isEmpty }
        guard !threads.isEmpty else { return [] }
        let b = Array(body.unicodeScalars)
        return threads.compactMap { c in anchor(b, quote: c.quote, at: c.at).map { DocCommentMark(id: c.id, range: $0) } }
    }

    /// The same, as UTF-16 ranges for a text view.
    public static func marksUTF16(_ body: String, _ all: [DocCommentView]) -> [(id: UInt64, range: NSRange)] {
        let m = marks(body, all)
        guard !m.isEmpty else { return [] }
        let at = utf16Offsets(body, Set(m.flatMap { [$0.range.lowerBound, $0.range.upperBound] }))
        return m.compactMap { mark in
            guard let lo = at[mark.range.lowerBound], let hi = at[mark.range.upperBound] else { return nil }
            return (mark.id, NSRange(location: lo, length: hi - lo))
        }
    }

    /// The UTF-16 offset of each of `scalars` (offsets in Unicode scalars)
    /// in `text`, worked out in one pass.
    public static func utf16Offsets(_ text: String, _ scalars: Set<Int>) -> [Int: Int] {
        var out: [Int: Int] = [:]
        guard let last = scalars.max() else { return out }
        var u = 0
        var i = 0
        for s in text.unicodeScalars {
            if i > last { break }
            if scalars.contains(i) { out[i] = u }
            u += s.utf16.count
            i += 1
        }
        if scalars.contains(i) && out[i] == nil { out[i] = u }
        return out
    }

    /// The comment a selection in a text view makes: the text selected
    /// (cut to `quoteMax`) and where it starts in Unicode scalars. Nil when
    /// nothing but blanks is selected.
    public static func quote(_ text: String, utf16 range: NSRange) -> (quote: String, at: Int)? {
        guard range.length > 0, let r = Range(range, in: text) else { return nil }
        let picked = text[r]
        guard picked.contains(where: { !$0.isWhitespace }) else { return nil }
        let at = text[..<r.lowerBound].unicodeScalars.count
        var q = String.UnicodeScalarView()
        q.append(contentsOf: picked.unicodeScalars.prefix(quoteMax))
        return (String(q), at)
    }

    /// Whether `me` may change comment or reply `c`: only its author.
    public static func mayEdit(_ c: DocCommentView, me: UInt64) -> Bool {
        c.author == me
    }

    /// Whether `me` may delete comment or reply `c` of a doc owned by
    /// `owner`: its author, or the doc's owner.
    public static func mayDelete(_ c: DocCommentView, owner: UInt64, me: UInt64) -> Bool {
        c.author == me || owner == me
    }

    /// The Inbox key of a comment or reply (doccomment:<doc>:<comment>).
    public static func inboxKey(doc: UInt64, comment: UInt64) -> String { "doccomment:\(doc):\(comment)" }

    /// Where a notification of comment or reply `c` opens: the comment on
    /// the text (a reply's `reply_to`), as "doc:<doc>:<comment>".
    public static func target(doc: UInt64, root: UInt64) -> String { "doc:\(doc):\(root)" }
}

extension Edits {
    private static func changeDocComments(_ data: inout JSON, doc: UInt64, _ change: (inout [JSON], _ owner: UInt64) -> Bool) -> Bool {
        data.tryUpdateItem(at: "docs", id: doc) { d in
            var cs = d["comments"]?.array ?? []
            guard change(&cs, d["owner"]?.uint ?? 0) else { return false }
            // left out when empty, as the Mac writes it
            d["comments"] = cs.isEmpty ? nil : .array(cs)
            return true
        }
    }

    /// A comment of mine on `quote` (the text selected, starting at `at`
    /// in Unicode scalars). The quote is cut to DocComments.quoteMax.
    /// `picked`: the people chosen from the @ list (of several with one
    /// name, the ones meant).
    @discardableResult
    public static func addDocComment(_ data: inout JSON, doc: UInt64, id: UInt64, me: UInt64, quote: String, at: Int, text: String, picked: [UInt64] = [], ts: Int64) -> Bool {
        let t = text.trimmingCharacters(in: .whitespacesAndNewlines)
        var q = String.UnicodeScalarView()
        q.append(contentsOf: quote.unicodeScalars.prefix(DocComments.quoteMax))
        guard !t.isEmpty, !q.isEmpty else { return false }
        let mentions = Mentions.ids(in: t, data: data, picked: picked)
        return changeDocComments(&data, doc: doc) { cs, _ in
            var c: JSON = ["id": .id(id), "author": .id(me), "quote": .string(String(q)), "text": .string(t), "ts": .int(ts)]
            if at > 0 { c["at"] = .int(Int64(at)) }
            Mentions.put(mentions, on: &c)
            cs.append(c)
            return true
        }
    }

    /// A reply of mine under comment `comment` (flat in the same list).
    @discardableResult
    public static func replyToDocComment(_ data: inout JSON, doc: UInt64, comment: UInt64, id: UInt64, me: UInt64, text: String, picked: [UInt64] = [], ts: Int64) -> Bool {
        let t = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !t.isEmpty else { return false }
        let mentions = Mentions.ids(in: t, data: data, picked: picked)
        return changeDocComments(&data, doc: doc) { cs, _ in
            guard cs.contains(where: { $0["id"]?.uint == comment }) else { return false }
            var r: JSON = ["id": .id(id), "author": .id(me), "text": .string(t), "ts": .int(ts), "reply_to": .id(comment)]
            Mentions.put(mentions, on: &r)
            cs.append(r)
            return true
        }
    }

    /// New text for a comment or reply of mine (only its author may), with
    /// who it @mentions worked out again: the ones it named before stay
    /// meant, with those `picked` now. Nothing when the text is empty or
    /// the same.
    @discardableResult
    public static func editDocComment(_ data: inout JSON, doc: UInt64, comment: UInt64, me: UInt64, text: String, picked: [UInt64] = [], ts: Int64) -> Bool {
        let t = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !t.isEmpty else { return false }
        let people = Mentions.members(of: data)
        return changeDocComments(&data, doc: doc) { cs, _ in
            guard let i = cs.firstIndex(where: { $0["id"]?.uint == comment }), cs[i]["author"]?.uint == me,
                  cs[i]["text"]?.string != t else { return false }
            let before = (cs[i]["mentions"]?.array ?? []).compactMap(\.uint)
            cs[i]["text"] = .string(t)
            cs[i]["edited"] = .int(ts)
            Mentions.put(Mentions.ids(in: t, members: people, picked: before + picked), on: &cs[i])
            return true
        }
    }

    /// Deletes a comment with the replies under it, or a reply: only its
    /// author or the doc's owner may.
    @discardableResult
    public static func deleteDocComment(_ data: inout JSON, doc: UInt64, comment: UInt64, me: UInt64) -> Bool {
        changeDocComments(&data, doc: doc) { cs, owner in
            guard let c = cs.first(where: { $0["id"]?.uint == comment }), c["author"]?.uint == me || owner == me else { return false }
            cs.removeAll { $0["id"]?.uint == comment || $0["reply_to"]?.uint == comment }
            return true
        }
    }

    /// My reaction `emoji` on the doc, or taken back (toggle_reaction).
    @discardableResult
    public static func toggleDocReaction(_ data: inout JSON, doc: UInt64, emoji: String, me: UInt64) -> Bool {
        guard !emoji.isEmpty else { return false }
        return data.tryUpdateItem(at: "docs", id: doc) { d in
            var rs = d["reactions"]?.array ?? []
            if let i = rs.firstIndex(where: { $0["emoji"]?.string == emoji }) {
                var users = (rs[i]["users"]?.array ?? []).compactMap(\.uint)
                if let j = users.firstIndex(of: me) { users.remove(at: j) } else { users.append(me) }
                if users.isEmpty { rs.remove(at: i) } else { rs[i]["users"] = .array(users.map(JSON.id)) }
            } else {
                rs.append(["emoji": .string(emoji), "users": [.id(me)]])
            }
            // left out when empty, as the Mac writes it
            d["reactions"] = rs.isEmpty ? nil : .array(rs)
            return true
        }
    }

    /// Marks a doc comment and every reply under it read
    /// (`extra.replies_read`, its card is open), others' only.
    public static func markDocCommentRead(_ data: inout JSON, doc: UInt64, comment: UInt64, me: UInt64) {
        guard let d = (data["docs"]?.array ?? []).first(where: { $0["id"]?.uint == doc }) else { return }
        let before = (data.at("extra.replies_read")?.array ?? []).compactMap(\.string)
        var read = before
        var have = Set(read)
        for c in d["comments"]?.array ?? [] where c["author"]?.uint != me {
            guard let id = c["id"]?.uint, id == comment || c["reply_to"]?.uint == comment else { continue }
            let k = DocComments.inboxKey(doc: doc, comment: id)
            if have.insert(k).inserted { read.append(k) }
        }
        if read.count != before.count { data.set("extra.replies_read", .array(read.map(JSON.string))) }
    }
}
