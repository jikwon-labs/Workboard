// The iPad's wide layout, kept apart from the screens so it can be tested:
//
// - SplitPath: one stack of screens (the iPhone's NavigationStack path) shown
//   as the three columns of a wide window: the sidebar picks the first
//   screen, the middle column shows the lists (Chat, a space, a list...), and
//   the right column shows what was opened from them (a conversation, a
//   task, a doc) and what was opened from that. The same path drives both
//   layouts, so a window that goes narrow (Split View, Slide Over) keeps its
//   place.
// - RouteHistory: what Back took away, for Forward (the Mac's Cmd+] ).
// - KeyCommands: the Mac's keyboard shortcuts table (shortcuts_body in
//   src/app/menus/prefs.rs) as far as the iPad has the same actions.
// - HuddleTiles: how many huddle tiles go side by side in a given width.

import Foundation

/// Which part of a window a screen is in.
public enum NavColumn: Sendable {
    /// The iPhone (or a narrow iPad window): one stack.
    case single
    /// The wide window's left column (Home's places and spaces).
    case sidebar
    /// The wide window's middle column: the lists.
    case content
    /// The wide window's right column: what was opened from a list.
    case detail
}

public struct SplitPath<Route: Hashable> {
    /// Screens that list things and go in the middle column.
    public let isList: (Route) -> Bool
    /// The middle column's screen when the path has no list in it (a
    /// window that just opened, or a path that starts with a task).
    public let fallback: Route

    public init(fallback: Route, isList: @escaping (Route) -> Bool) {
        self.fallback = fallback
        self.isList = isList
    }

    /// The path as the wide window shows it: with a list first.
    public func normalized(_ path: [Route]) -> [Route] {
        guard let first = path.first, isList(first) else { return [fallback] + path }
        return path
    }

    /// The lists at the start of the path (never empty), and the rest.
    public func split(_ path: [Route]) -> (list: [Route], detail: [Route]) {
        let p = normalized(path)
        let n = p.firstIndex { !isList($0) } ?? p.count
        return (Array(p[..<n]), Array(p[n...]))
    }

    /// The path after `route` is opened from a screen in `column`: the
    /// sidebar starts over, a list replaces what the right column showed,
    /// and the right column (or the iPhone) goes one step deeper.
    public func push(_ route: Route, from column: NavColumn, onto path: [Route]) -> [Route] {
        switch column {
        case .single, .detail: return path + [route]
        case .sidebar: return [route]
        case .content: return split(path).list + [route]
        }
    }

    /// The middle column's stack changed to `tail` (the lists after its
    /// first one): a back button there, or a link that pushed a screen. A
    /// list stays in the middle; anything else goes to the right column in
    /// place of what it showed.
    public func settingContent(_ tail: [Route], in path: [Route]) -> [Route] {
        let (list, detail) = split(path)
        let n = tail.firstIndex { !isList($0) } ?? tail.count
        let lists = [list[0]] + tail[..<n]
        let rest = Array(tail[n...])
        if !rest.isEmpty { return lists + rest }
        // the same lists again (SwiftUI sets what it already has): keep the right column
        return lists == list ? list + detail : lists
    }

    /// The right column's stack changed to `detail`.
    public func settingDetail(_ detail: [Route], in path: [Route]) -> [Route] {
        split(path).list + detail
    }
}

/// What Back took away, so Forward can bring it back, as in a web browser.
public struct RouteHistory<Route: Equatable> {
    /// The screens Forward opens next, nearest first.
    public private(set) var forward: [Route] = []

    public init() {}

    /// Note a change of the path: going back keeps what was left for
    /// Forward; going somewhere new forgets it.
    public mutating func changed(from old: [Route], to new: [Route]) {
        if new.count < old.count, Array(old.prefix(new.count)) == new {
            forward = Array(old[new.count...]) + forward
            if forward.count > 50 { forward.removeLast(forward.count - 50) }
        } else if new.count > old.count, Array(new.prefix(old.count)) == old {
            let added = Array(new[old.count...])
            if forward.starts(with: added) { forward.removeFirst(added.count) } else { forward = [] }
        } else if new != old {
            forward = []
        }
    }

    /// The path Forward goes to, if there is somewhere to go.
    public func forwardPath(from path: [Route]) -> [Route]? {
        forward.first.map { path + [$0] }
    }
}

/// A hardware keyboard shortcut on the iPad, from the Mac's table.
public struct KeyCommand: Hashable, Sendable {
    public enum Action: Hashable, Sendable {
        case quickFind, newTask, newMessage, newWindow
        case toggleSidebar, back, forward, settings
        case newReminder, notepad
        /// the find bar in the open conversation
        case find
        /// the left bar's n-th place (from 0)
        case place(Int)
        /// set the open task's priority 1-4; 0 clears it
        case priority(Int)
    }

    public struct Modifiers: OptionSet, Hashable, Sendable {
        public let rawValue: Int
        public init(rawValue: Int) { self.rawValue = rawValue }
        public static let command = Modifiers(rawValue: 1)
        public static let shift = Modifiers(rawValue: 2)
        public static let option = Modifiers(rawValue: 4)
        public static let control = Modifiers(rawValue: 8)
    }

    public let action: Action
    /// The key: one character.
    public let key: Character
    public let modifiers: Modifiers
    /// The words in the menu and the iPad's Cmd-hold list (the Mac's).
    public let title: String

    public init(_ action: Action, _ key: Character, _ modifiers: Modifiers, _ title: String) {
        self.action = action
        self.key = key
        self.modifiers = modifiers
        self.title = title
    }
}

public enum KeyCommands {
    /// The Mac's shortcuts that do the same on the iPad. Left out:
    /// Cmd+arrows (they move the cursor in text) and Cmd+1-9 for
    /// workspaces (the iPad's Cmd+1-4 set an open task's priority, as on
    /// the Mac). The keys that type a letter are in `letters`.
    public static let all: [KeyCommand] = [
        KeyCommand(.quickFind, "k", .command, "Search"),
        KeyCommand(.quickFind, "j", .command, "Search"),
        KeyCommand(.newTask, "n", .command, "Create task"),
        KeyCommand(.newMessage, "g", .command, "New message"),
        KeyCommand(.newWindow, "n", [.command, .option], "New Window"),
        KeyCommand(.toggleSidebar, "\\", .command, "Show or hide the sidebar"),
        KeyCommand(.back, "[", .command, "Back"),
        KeyCommand(.forward, "]", .command, "Forward"),
        KeyCommand(.settings, ",", .command, "Settings"),
        KeyCommand(.find, "f", .command, "Find in a conversation"),
    ]
        + (1...9).map { KeyCommand(.place($0 - 1), Character("\($0)"), .control, "Go to a left bar item") }
        + (1...4).map { KeyCommand(.priority($0), Character("\($0)"), .command, "Set priority") }
        + [KeyCommand(.priority(0), "0", .command, "Clear priority")]

    /// The Mac's shortcuts that are a key which would otherwise type
    /// something (T, R, N, P, Option+T): they act only while nothing is
    /// taking text, so typing in a box is never taken over.
    public static let letters: [KeyCommand] = [
        KeyCommand(.newTask, "t", [], "Create task"),
        KeyCommand(.newTask, "t", .option, "Create task"),
        KeyCommand(.newReminder, "r", [], "Create reminder"),
        KeyCommand(.notepad, "n", [], "Open or close the notepad"),
        KeyCommand(.notepad, "p", [], "Open or close the notepad"),
    ]

    /// Whether a key types a character when a text box has it: anything
    /// without Cmd or Ctrl (a letter, Shift+letter, Option+letter).
    public static func types(_ c: KeyCommand) -> Bool {
        !c.modifiers.contains(.command) && !c.modifiers.contains(.control)
    }

    /// The shortcuts that may act now. `typing`: a text box (a field, a
    /// message box, a doc) is the keyboard's first responder.
    public static func active(typing: Bool) -> [KeyCommand] {
        (all + letters).filter { !typing || !types($0) }
    }

    /// The shortcut for an action (its first, when it has two).
    public static func command(for action: KeyCommand.Action) -> KeyCommand? {
        (all + letters).first { $0.action == action }
    }

    /// The path after the notepad key (N or P): the notepad opens on top
    /// of what is open, or closes when it is what is open, as the Mac's
    /// notepad panel comes and goes.
    public static func togglingNotepad<Route: Equatable>(_ notepad: Route, in path: [Route]) -> [Route] {
        path.last == notepad ? Array(path.dropLast()) : path + [notepad]
    }
}

/// How the huddle's tiles fit the width they have.
public enum HuddleTiles {
    /// The narrowest a tile gets before the row has one fewer.
    public static let minTile = 150.0

    /// How many tiles side by side, and how wide each is (tiles are 3:4),
    /// for `count` people in a `width` by `height` area with `gap` between
    /// tiles. At least two side by side where two fit (the iPhone's grid),
    /// more as the width allows, never more than there are people; and
    /// no taller than the height lets them be (down to 200 points), so a
    /// wide window doesn't make one or two tiles taller than the screen.
    public static func layout(count: Int, width: Double, height: Double, gap: Double) -> (columns: Int, tile: Double) {
        let fit = max(1, Int((width + gap) / (minTile + gap)))
        let columns = max(min(2, fit), min(fit, max(count, 1)))
        var tile = (width - gap * Double(columns - 1)) / Double(columns)
        let rows = Double((max(count, 1) + columns - 1) / columns)
        if height > 0 {
            let byHeight = (height - gap * (rows - 1)) / rows * 3 / 4
            tile = min(tile, max(byHeight, 200))
        }
        return (columns, max(1, tile))
    }
}
