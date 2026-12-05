// A conversation's find bar, as the Mac's (channel_find in src/app/chat.rs):
// it finds without hiding anything, as a web browser's does. Every place
// the words are found is a match, oldest first; the bar is at one of them
// ("3/10") and its arrows go to the one above or the next, round the ends.
// "has:file", "has:link" and "from:name" say which messages it looks in
// (SearchQuery, the Mac's MsgQuery); with only those, each such message is
// one match.

import Foundation

public struct FindHit: Hashable, Sendable {
    /// The message it is in.
    public let message: UInt64
    /// Which place in that message (0 for the first).
    public let k: Int
}

public enum ConversationFind {
    /// Whether what's typed finds anything at all (words, or has:/from:).
    public static func finding(_ raw: String) -> Bool {
        let q = SearchQuery(raw)
        return !q.text.isEmpty || q.hasOperators
    }

    /// How many times `q` (lowercased) is in `text`, whatever the case of
    /// its letters, one after another (find_spans).
    public static func count(_ text: String, _ q: String) -> Int {
        guard !q.isEmpty else { return 0 }
        let low = text.lowercased()
        var n = 0
        var from = low.startIndex
        while let r = low.range(of: q, range: from..<low.endIndex) {
            n += 1
            from = r.upperBound
        }
        return n
    }

    /// found_count: the places a message has the words, in its post title
    /// and its text as shown (formatting marks left out); 1 with no words.
    public static func places(in m: MessageView, _ q: String) -> Int {
        guard !q.isEmpty else { return 1 }
        // a title typed for the post (not the one a post sent without one gets)
        let title = m.hasDefaultPostTitle ? 0 : m.postTitle.map { count($0, q) } ?? 0
        return title + count(ChatFormat.plain(m.text), q)
    }

    /// Every match in `messages` (the conversation's, oldest first).
    public static func hits(_ raw: String, in messages: [MessageView], members: [MemberView], me: UInt64, botName: String = Edits.defaultBotName) -> [FindHit] {
        var query = SearchQuery(raw)
        let q = query.text.lowercased()
        guard !q.isEmpty || query.hasOperators else { return [] }
        // the words are counted below; the query only narrows the messages
        query.text = ""
        var out: [FindHit] = []
        for m in messages where query.matches(m, members: members, me: me, botName: botName) {
            for k in 0..<places(in: m, q) { out.append(FindHit(message: m.id, k: k)) }
        }
        return out
    }

    /// The match the bar is at: the one it was at while that's still found,
    /// else the newest (the list starts at its bottom).
    public static func current(_ hits: [FindHit], was: FindHit?) -> Int? {
        if let w = was, let i = hits.firstIndex(of: w) { return i }
        return hits.isEmpty ? nil : hits.count - 1
    }

    /// The arrows: `step` -1 to the match above, 1 to the next, round the ends.
    public static func step(_ at: Int?, by step: Int, count: Int) -> Int? {
        guard count > 0 else { return nil }
        guard let at else { return step < 0 ? count - 1 : 0 }
        return ((at + step) % count + count) % count
    }

    /// "3/10", "0/0" when nothing is found, "" before anything is typed.
    public static func counter(_ at: Int?, count: Int, finding: Bool) -> String {
        guard finding else { return "" }
        guard let at, count > 0 else { return "0/0" }
        return "\(at + 1)/\(count)"
    }
}
