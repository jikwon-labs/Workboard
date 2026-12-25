// The Inbox, worked out from the workspace the way the Mac app does
// (inbox_items in src/app/nav.rs): comments on tasks I'm assigned to or
// made, @mentions of me in task comments and chat, tasks assigned to me, and
// chat replies in threads I started or wrote in, replies under my
// whiteboard comments or ones I replied to, and comments on my docs' text
// with the replies to them (and replies under a doc comment I wrote or
// replied to, and doc comments and replies that @mention me). My own actions are left
// out. Rows go to Primary, Other, Later or Cleared; Later and Cleared are
// my own (`extra.inbox_later`, `extra.inbox_cleared`, never shared with the
// team), kept in step with my other devices (Mine.swift) and keyed like the
// Mac's rows so the keys mean the same thing.

import Foundation

public struct InboxItem: Identifiable, Hashable, Sendable {
    public enum Source: Hashable, Sendable {
        case task(UInt64)
        case chat(channel: UInt64, message: UInt64, thread: UInt64?)
        /// a reply under a whiteboard comment (its title is "" for a board
        /// without a name)
        case board(UInt64, comment: UInt64)
        /// a comment on a doc's text, or a reply under one: the doc and the
        /// comment on the text (a reply's `reply_to`). Its title is "" for
        /// a doc without one.
        case doc(UInt64, comment: UInt64)
    }

    public enum Tab: Int, CaseIterable, Sendable {
        case primary = 0, other, later, cleared
        public var title: String { ["Primary", "Other", "Later", "Cleared"][rawValue] }
    }

    public let key: String
    public let ts: Int64
    public let author: UInt64
    /// The name of the bot that posted it (for `author`), shown in place of
    /// theirs.
    public var bot: String? = nil
    /// By the workspace's own bot: it shows the bot's icon.
    public var workboardBot = false
    public let title: String
    public let text: String
    public let source: Source
    public let comment: Bool
    public let mention: Bool
    public let assigned: Bool
    public let reply: Bool
    public let tab: Tab
    public var id: String { key }
    /// A reply under a whiteboard comment.
    public var isBoard: Bool { if case .board = source { return true } else { return false } }
    /// A comment or reply on a doc's text.
    public var isDoc: Bool { if case .doc = source { return true } else { return false } }
}

public enum Inbox {
    /// Task::watched_by in src/model/task.rs (my_task in src/app/nav.rs):
    /// a task whose comments and changes are for me.
    static func watches(_ t: JSON, me: UInt64) -> Bool {
        if (t["unwatched"]?.array ?? []).contains(where: { $0.uint == me }) { return false }
        if (t["watchers"]?.array ?? []).contains(where: { $0.uint == me }) { return true }
        return isMine(t, me: me)
    }

    /// One I'm assigned to, or one I made (new or as a copy): I get its
    /// updates until I turn them off.
    static func isMine(_ t: JSON, me: UInt64) -> Bool {
        if (t["assignees"]?.array ?? []).contains(where: { $0.uint == me }) { return true }
        return (t["activity"]?.array ?? []).contains { a in
            a["author"]?.uint == me && a["comment"]?.bool != true
                && ((a["text"]?.string ?? "") == "created this task" || (a["text"]?.string ?? "").hasPrefix("duplicated this task from "))
        }
    }

    /// Everything of a copy that `items` reads: two copies with equal
    /// inputs have the same Inbox. A change to my read position, a draft or
    /// anything else the Inbox doesn't show leaves them equal. Comparing
    /// parts that still share their storage costs next to nothing.
    public struct Inputs: Equatable, Sendable {
        let tasks: JSON?
        let members: JSON?
        let cleared: JSON?
        let later: JSON?
        let notify: JSON?
        let boards: JSON?
        /// Each doc's id, owner, title and comments.
        let docs: [[JSON?]]
        /// Each conversation's id, kind, members, privacy, name and messages.
        let channels: [[JSON?]]

        public init(_ data: JSON) {
            tasks = data["tasks"]
            members = data["members"]
            cleared = data.at("extra.inbox_cleared")
            later = data.at("extra.inbox_later")
            notify = data.at("extra.notify")
            boards = data.at("extra.whiteboards")
            docs = (data["docs"]?.array ?? []).map { d in [d["id"], d["owner"], d["title"], d["comments"]] }
            channels = (data["channels"]?.array ?? []).map { c in
                [c["id"], c["kind"], c["members"], c["private"], c["name"], c["messages"]]
            }
        }
    }

    /// Every Inbox row, newest first.
    public static func items(_ data: JSON, me: UInt64) -> [InboxItem] {
        let members = Mentions.members(of: data)
        let myName = members.first { $0.id == me }?.name ?? ""
        let cleared = Set((data.at("extra.inbox_cleared")?.array ?? []).compactMap(\.string))
        let later = Set((data.at("extra.inbox_later")?.array ?? []).compactMap(\.string))
        func tab(_ key: String, primary: Bool) -> InboxItem.Tab {
            cleared.contains(key) ? .cleared : later.contains(key) ? .later : primary ? .primary : .other
        }
        // imported history starts out cleared for everyone, unless saved for later
        func importedTab(_ key: String) -> InboxItem.Tab { later.contains(key) ? .later : .cleared }
        // my notification settings (kept in step with the Mac) decide what is
        // Primary; one the Mac hasn't sent is on, as its defaults are
        let notify = data.at("extra.notify")
        func on(_ k: String) -> Bool { notify?[k]?.bool ?? true }
        let (commentsOn, mentionsOn, assignedOn) = (on("comments"), on("mentions"), on("assigned"))
        // the names made ready once for every message and comment
        let names = Mentions.names(members)
        func mentions(_ text: String, _ ids: [UInt64]) -> Bool {
            ids.isEmpty ? Mentions.ids(in: text, names: names).contains(me) : ids.contains(me)
        }
        var out: [InboxItem] = []
        for t in data["tasks"]?.array ?? [] {
            guard let tid = t["id"]?.uint else { continue }
            let mine = watches(t, me: me)
            for a in t["activity"]?.array ?? [] {
                let author = a["author"]?.uint ?? 0
                guard author != me else { continue }
                let comment = a["comment"]?.bool ?? false
                let text = a["text"]?.string ?? ""
                let mention = comment && mentions(text, (a["mentions"]?.array ?? []).compactMap(\.uint))
                let assigned: Bool
                if comment { assigned = false } else if let who = a["target"]?.uint { assigned = who == me && text.hasPrefix("assigned to ") } else { assigned = !myName.isEmpty && text == "assigned to \(myName)" }
                let primary = (comment && mine && commentsOn) || (mention && mentionsOn) || (assigned && assignedOn)
                let ts = a["ts"]?.int ?? 0
                let key = "\(tid):\(ts):\(author)"
                out.append(InboxItem(key: key, ts: ts, author: author, title: t["name"]?.string ?? "", text: text, source: .task(tid),
                                     comment: comment, mention: mention, assigned: assigned, reply: false, tab: tab(key, primary: primary)))
            }
        }
        // the name a bot's message goes under (WorkspaceView.botOf)
        let botName = Edits.botName(data.at("extra.bot_name")?.string ?? "")
        func botOf(_ m: JSON) -> String? { m["workboard_bot"]?.bool == true ? botName : MessageView.isFromBot(m) ? m["bot"]?.string : nil }
        for c in data["channels"]?.array ?? [] {
            guard let cid = c["id"]?.uint else { continue }
            let direct = c["kind"]?.string == "Direct"
            let members_ = (c["members"]?.array ?? []).compactMap(\.uint)
            if (direct || c["private"]?.bool == true) && !members_.contains(me) { continue }
            let title = direct ? (members.first { $0.id == (members_.first { $0 != me } ?? me) }?.name ?? "") : "#\(c["name"]?.string ?? "")"
            for m in c["messages"]?.array ?? [] {
                guard let mid = m["id"]?.uint else { continue }
                let author = m["author"]?.uint ?? 0
                let imported = MessageView.isImported(m)
                // (the channel's copy of a thread reply: the reply is in the Inbox)
                if !MessageView.isWritten(m, by: me), m["thread_of"]?.uint == nil, mentions(m["text"]?.string ?? "", (m["mentions"]?.array ?? []).compactMap(\.uint)) {
                    let key = "chat:\(cid):\(mid)"
                    out.append(InboxItem(key: key, ts: m["ts"]?.int ?? 0, author: author, bot: botOf(m), workboardBot: m["workboard_bot"]?.bool == true, title: title, text: m["text"]?.string ?? "",
                                         source: .chat(channel: cid, message: mid, thread: nil), comment: true, mention: true, assigned: false, reply: false,
                                         tab: imported ? importedTab(key) : tab(key, primary: mentionsOn)))
                }
                let replies = m["replies"]?.array ?? []
                // whether I wrote in the thread before this reply
                var wroteBefore = false
                for r in replies {
                    let ra = r["author"]?.uint ?? 0
                    defer { if ra == me { wroteBefore = true } }
                    guard !MessageView.isWritten(r, by: me), let rid = r["id"]?.uint else { continue }
                    let mention = mentions(r["text"]?.string ?? "", (r["mentions"]?.array ?? []).compactMap(\.uint))
                    let reply = author == me || wroteBefore
                    guard mention || reply else { continue }
                    let key = "chat:\(cid):\(rid)"
                    out.append(InboxItem(key: key, ts: r["ts"]?.int ?? 0, author: ra, bot: botOf(r), workboardBot: r["workboard_bot"]?.bool == true, title: title, text: r["text"]?.string ?? "",
                                         source: .chat(channel: cid, message: rid, thread: mid), comment: true, mention: mention, assigned: false, reply: reply,
                                         tab: MessageView.isImported(r) ? importedTab(key) : tab(key, primary: (mention && mentionsOn) || reply)))
                }
            }
        }
        // replies under my whiteboard comments, or ones I replied to (always Primary)
        for b in data.at("extra.whiteboards")?.array ?? [] {
            guard let bid = b["id"]?.uint else { continue }
            for c in b["comments"]?.array ?? [] {
                guard let cid = c["id"]?.uint else { continue }
                var mine = c["author"]?.uint == me
                for r in c["replies"]?.array ?? [] {
                    let ra = r["author"]?.uint ?? 0
                    defer { if ra == me { mine = true } }
                    guard ra != me, mine, let rid = r["id"]?.uint else { continue }
                    let key = boardReplyKey(board: bid, reply: rid)
                    out.append(InboxItem(key: key, ts: r["ts"]?.int ?? 0, author: ra, title: b["name"]?.string ?? "", text: r["text"]?.string ?? "",
                                         source: .board(bid, comment: cid), comment: true, mention: false, assigned: false, reply: true,
                                         tab: tab(key, primary: true)))
                }
            }
        }
        // comments on my docs' text, replies for me under doc comments
        // (Primary as comments on my tasks are), and doc comments and
        // replies that @mention me (Primary as mentions are)
        for d in data["docs"]?.array ?? [] {
            guard let did = d["id"]?.uint, let cs = d["comments"]?.array, !cs.isEmpty else { continue }
            let all = cs.map(DocCommentView.init)
            let ownDoc = d["owner"]?.uint == me
            let title = d["title"]?.string ?? ""
            let roots = Dictionary(all.filter { $0.replyTo == nil }.map { ($0.id, $0) }, uniquingKeysWith: { a, _ in a })
            for c in all where c.author != me {
                let forMe: Bool
                if let r = c.replyTo {
                    // the doc is mine, or I wrote the comment, or a reply under it before this one
                    forMe = ownDoc || roots[r]?.author == me
                        || all.contains { $0.replyTo == r && $0.author == me && ($0.ts, $0.id) < (c.ts, c.id) }
                } else {
                    forMe = ownDoc
                }
                let mention = mentions(c.text, c.mentions)
                guard forMe || mention else { continue }
                let key = DocComments.inboxKey(doc: did, comment: c.id)
                out.append(InboxItem(key: key, ts: c.ts, author: c.author, title: title, text: c.text,
                                     source: .doc(did, comment: c.replyTo ?? c.id), comment: true, mention: mention, assigned: false,
                                     reply: c.replyTo != nil, tab: tab(key, primary: (forMe && commentsOn) || (mention && mentionsOn))))
            }
        }
        return out.sorted { $0.ts > $1.ts }
    }

    /// A whiteboard reply's row key (board_reply_key in src/app/nav.rs).
    public static func boardReplyKey(board: UInt64, reply: UInt64) -> String { "wb:\(board):\(reply)" }

    /// The row's text under its title (inbox_line).
    public static func line(_ item: InboxItem, author: String) -> String {
        switch item.source {
        case .chat(_, _, let thread) where thread != nil && !item.mention: return "\(author) replied: \(item.text)"
        case .chat: return "\(author) mentioned you: \(item.text)"
        case .task where item.comment: return "\(author) commented: \(item.text)"
        case .task: return "\(author) \(item.text)"
        case .board: return "\(author) replied to your comment: \(item.text)"
        case .doc where item.mention: return "\(author) mentioned you: \(item.text)"
        case .doc where item.reply: return "\(author) replied: \(item.text)"
        case .doc: return "\(author) commented: \(item.text)"
        }
    }

    /// Moves rows to Later or Cleared, or back to where they belong (nil).
    /// My own: changed with `SyncClient.editLocal`, which sends it to my
    /// other devices (Mine.swift).
    public static func move(_ data: inout JSON, keys: [String], to tab: InboxItem.Tab?) {
        var cleared = (data.at("extra.inbox_cleared")?.array ?? []).compactMap(\.string)
        var later = (data.at("extra.inbox_later")?.array ?? []).compactMap(\.string)
        cleared.removeAll { keys.contains($0) }
        later.removeAll { keys.contains($0) }
        if tab == .cleared { cleared += keys }
        if tab == .later { later += keys }
        data.set("extra.inbox_cleared", .array(cleared.map(JSON.string)))
        data.set("extra.inbox_later", .array(later.map(JSON.string)))
    }
}
