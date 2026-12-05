// Links to one thing in the workspace, the same ones the Mac app's Copy link
// puts on the clipboard: workboard://whiteboard/ID, workboard://doc/ID, and
// the task links an AI chat saved as a doc has (workboard://task/ID;
// src/app/nav.rs parse_link). Pasted into a message or
// opened from outside, they open that thing here.

import Foundation

public enum ItemLink: Equatable, Sendable {
    case whiteboard(UInt64)
    case task(UInt64)
    case doc(UInt64)

    /// Reads one link. Spaces around it and a trailing slash or punctuation
    /// are ignored, as on the Mac. Nil for any other text (invite links
    /// included: `InviteLink` reads those).
    public static func parse(_ s: String) -> ItemLink? {
        let trail = CharacterSet(charactersIn: "/.,)>\"'")
        var t = s.trimmingCharacters(in: .whitespacesAndNewlines)
        while let last = t.unicodeScalars.last, trail.contains(last) { t.removeLast() }
        guard t.lowercased().hasPrefix("workboard://") else { return nil }
        let parts = t.dropFirst("workboard://".count).split(separator: "/", omittingEmptySubsequences: false)
        guard parts.count == 2, let id = UInt64(parts[1]) else { return nil }
        switch parts[0].lowercased() {
        case "whiteboard": return .whiteboard(id)
        case "task": return .task(id)
        case "doc": return .doc(id)
        default: return nil
        }
    }

    /// The link as text (read back by `parse`).
    public var url: String {
        switch self {
        case .whiteboard(let id): return "workboard://whiteboard/\(id)"
        case .task(let id): return "workboard://task/\(id)"
        case .doc(let id): return "workboard://doc/\(id)"
        }
    }
}
