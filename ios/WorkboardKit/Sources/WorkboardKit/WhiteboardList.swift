// The Mac's whiteboard library page (src/app/more/wb_library.rs) and its
// sidebar (wb_in_filter in src/app/hubs.rs): which boards show, picked by
// All / My / Favorites and narrowed by a name search.
//
// A starred board is "wb:<id>" in the person's extra.starred, the same key
// the Mac writes, so a star on one device shows on the other.

import Foundation

/// The library's filter (the Mac's OwnFilter).
public enum BoardFilter: String, CaseIterable, Sendable {
    case all, mine, favorites

    /// The page's title for it, as on the Mac.
    public var title: String {
        switch self {
        case .all: return "All Whiteboards"
        case .mine: return "My Whiteboards"
        case .favorites: return "Favorites"
        }
    }

    /// The key a starred board has in extra.starred.
    public static func starKey(_ board: UInt64) -> String { "wb:\(board)" }

    /// Whether board `b` is in this filter (wb_in_filter): mine counts
    /// boards with no owner, as the Mac does.
    public func fits(_ b: WhiteboardView, me: UInt64, starred: Set<String>) -> Bool {
        switch self {
        case .all: return true
        case .mine: return b.owner == me || b.owner == 0
        case .favorites: return starred.contains(Self.starKey(b.id))
        }
    }

    /// The boards to show, in their stored order: in the filter and with
    /// `query` (trimmed, any case) in the name.
    public func shown(_ boards: [WhiteboardView], query: String, me: UInt64, starred: Set<String>) -> [WhiteboardView] {
        let q = query.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        return boards.filter { b in
            fits(b, me: me, starred: starred) && (q.isEmpty || b.name.lowercased().contains(q))
        }
    }

    /// What an empty list says (wb_library / wb_sidebar_boards).
    public func emptyText(searching: Bool) -> String {
        if searching { return "No whiteboard has that name" }
        return self == .favorites ? "Star a whiteboard to see it here" : "No whiteboards yet"
    }
}
