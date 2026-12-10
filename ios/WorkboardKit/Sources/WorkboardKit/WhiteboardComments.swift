// Comments pinned to spots on a whiteboard (WbComment and WbReply in
// src/model/extra.rs; the Mac's tool is in src/app/more/wb_comments.rs).
// A comment says at most 30 characters, shows as its author's face at its
// spot, and takes emoji reactions and replies. Comments and replies are
// written with their ids, so they merge one by one like messages.

import Foundation

public struct BoardReply: Identifiable, Hashable, Sendable {
    public let id: UInt64
    public let author: UInt64
    public let text: String
    public let ts: Int64

    init(_ j: JSON) {
        id = j["id"]?.uint ?? 0
        author = j["author"]?.uint ?? 0
        text = j["text"]?.string ?? ""
        ts = j["ts"]?.int ?? 0
    }
}

public struct BoardComment: Identifiable, Hashable, Sendable {
    public let id: UInt64
    public let author: UInt64
    /// The spot it points at, in board points: the pin's bottom left corner.
    public let pos: [Double]
    public let text: String
    public let ts: Int64
    public let reactions: [ReactionView]
    public let replies: [BoardReply]

    init(_ j: JSON) {
        id = j["id"]?.uint ?? 0
        author = j["author"]?.uint ?? 0
        let p = (j["pos"]?.array ?? []).compactMap(\.double)
        pos = p.count == 2 ? p : [0, 0]
        text = j["text"]?.string ?? ""
        ts = j["ts"]?.int ?? 0
        reactions = (j["reactions"]?.array ?? []).map { r in
            ReactionView(emoji: r["emoji"]?.string ?? "", users: (r["users"]?.array ?? []).compactMap(\.uint))
        }
        replies = (j["replies"]?.array ?? []).map(BoardReply.init)
    }
}

public enum BoardComments {
    /// WB_COMMENT_MAX in src/model/extra.rs.
    public static let maxLength = 30

    /// `text` cut to what a comment or reply can say (wb_comment_text).
    public static func clip(_ text: String) -> String {
        String(text.trimmingCharacters(in: .whitespacesAndNewlines).prefix(maxLength))
    }
}

extension Edits {
    private static func changeComment(_ data: inout JSON, board: UInt64, comment: UInt64, _ change: (inout JSON) -> Bool) -> Bool {
        data.tryUpdateItem(at: "extra.whiteboards", id: board) { b in
            var cs = b["comments"]?.array ?? []
            guard let i = cs.firstIndex(where: { $0["id"]?.uint == comment }), change(&cs[i]) else { return false }
            b["comments"] = .array(cs)
            return true
        }
    }

    /// A comment of mine at `at` (board points), held to 30 characters.
    @discardableResult
    public static func addBoardComment(_ data: inout JSON, board: UInt64, id: UInt64, me: UInt64, at: [Double], text: String, ts: Int64) -> Bool {
        let t = BoardComments.clip(text)
        guard !t.isEmpty, at.count == 2 else { return false }
        return data.tryUpdateItem(at: "extra.whiteboards", id: board) { b in
            b.append(at: "comments", ["id": .id(id), "author": .id(me), "pos": .array(at.map(JSON.double)), "text": .string(t), "ts": .int(ts)])
            return true
        }
    }

    @discardableResult
    public static func replyToBoardComment(_ data: inout JSON, board: UInt64, comment: UInt64, id: UInt64, me: UInt64, text: String, ts: Int64) -> Bool {
        let t = BoardComments.clip(text)
        guard !t.isEmpty else { return false }
        return changeComment(&data, board: board, comment: comment) { c in
            c.append(at: "replies", ["id": .id(id), "author": .id(me), "text": .string(t), "ts": .int(ts)])
            return true
        }
    }

    /// My reaction on the comment, or taken back (toggle_reaction).
    @discardableResult
    public static func toggleBoardCommentReaction(_ data: inout JSON, board: UInt64, comment: UInt64, emoji: String, me: UInt64) -> Bool {
        changeComment(&data, board: board, comment: comment) { c in
            var rs = c["reactions"]?.array ?? []
            if let i = rs.firstIndex(where: { $0["emoji"]?.string == emoji }) {
                var users = (rs[i]["users"]?.array ?? []).compactMap(\.uint)
                if let j = users.firstIndex(of: me) { users.remove(at: j) } else { users.append(me) }
                if users.isEmpty { rs.remove(at: i) } else { rs[i]["users"] = .array(users.map(JSON.id)) }
            } else {
                rs.append(["emoji": .string(emoji), "users": [.id(me)]])
            }
            // left out when empty, as the Mac writes it
            c["reactions"] = rs.isEmpty ? nil : .array(rs)
            return true
        }
    }

    /// Only its author deletes a comment.
    @discardableResult
    public static func deleteBoardComment(_ data: inout JSON, board: UInt64, comment: UInt64, me: UInt64) -> Bool {
        data.tryUpdateItem(at: "extra.whiteboards", id: board) { b in
            var cs = b["comments"]?.array ?? []
            let n = cs.count
            cs.removeAll { $0["id"]?.uint == comment && $0["author"]?.uint == me }
            guard cs.count != n else { return false }
            b["comments"] = cs.isEmpty ? nil : .array(cs)
            return true
        }
    }

    /// Only its author deletes a reply.
    @discardableResult
    public static func deleteBoardReply(_ data: inout JSON, board: UInt64, comment: UInt64, reply: UInt64, me: UInt64) -> Bool {
        changeComment(&data, board: board, comment: comment) { c in
            var rs = c["replies"]?.array ?? []
            let n = rs.count
            rs.removeAll { $0["id"]?.uint == reply && $0["author"]?.uint == me }
            guard rs.count != n else { return false }
            c["replies"] = rs.isEmpty ? nil : .array(rs)
            return true
        }
    }
}

extension Edits {
    /// Marks the others' replies under a whiteboard comment read
    /// (`extra.replies_read`, as the Mac does while its card is open).
    public static func markBoardRepliesRead(_ data: inout JSON, board: UInt64, comment: UInt64, me: UInt64) {
        guard let b = (data.at("extra.whiteboards")?.array ?? []).first(where: { $0["id"]?.uint == board }),
              let c = (b["comments"]?.array ?? []).first(where: { $0["id"]?.uint == comment }) else { return }
        let before = (data.at("extra.replies_read")?.array ?? []).compactMap(\.string)
        var read = before
        var have = Set(read)
        for r in c["replies"]?.array ?? [] where r["author"]?.uint != me {
            guard let id = r["id"]?.uint else { continue }
            let k = Inbox.boardReplyKey(board: board, reply: id)
            if have.insert(k).inserted { read.append(k) }
        }
        if read.count != before.count { data.set("extra.replies_read", .array(read.map(JSON.string))) }
    }
}
