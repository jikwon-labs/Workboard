// What the Home Screen and Lock Screen widgets show (ios/WorkboardWidgets).
//
// The widgets can't open the workspace themselves: the app writes this small
// summary to the folder it shares with them (the app group, AppGroup.swift
// in ios/WorkboardShared) whenever its copy changes, and asks WidgetKit to
// draw them again when the summary is different.
//
// It holds my open tasks due within the next week (and the overdue ones),
// so the widget can work out "today" by itself when the day turns over
// before the app runs again; the unread count the app's icon shows; and the
// conversations, for the Shortcuts "Join huddle" action to pick from.
//
// This file needs nothing but Foundation: the Mac's widget extension
// (scripts/bundle.sh) compiles it on its own, without the rest of
// WorkboardKit. Making the summary from a workspace is in
// WidgetSnapshot+Make.swift; the Mac app writes the same file from Rust
// (src/app/widget_feed.rs).

import Foundation

public struct WidgetSnapshot: Codable, Equatable, Sendable {
    public struct Item: Codable, Equatable, Sendable, Identifiable {
        public var id: UInt64
        public var name: String
        /// "2026-12-08"
        public var due: String
        /// "14:30", when it has a time
        public var time: String?

        public init(id: UInt64, name: String, due: String, time: String? = nil) {
            self.id = id; self.name = name; self.due = due; self.time = time
        }

        /// Past its day, or its time today.
        public func isOverdue(day: String, now: String) -> Bool {
            due < day || (due == day && time.map { $0 <= now } ?? false)
        }
    }

    public struct Conversation: Codable, Equatable, Sendable, Identifiable {
        public var id: UInt64
        /// "# general", or the other person's name for a direct message
        public var name: String

        public init(id: UInt64, name: String) {
            self.id = id; self.name = name
        }
    }

    public var workspace: String
    /// My open tasks due by a week from the day it was made, overdue first.
    public var tasks: [Item]
    /// The unread count the app's icon shows (Notify.badge).
    public var unread: Int
    public var conversations: [Conversation]
    /// Signed in to a workspace: without one the widgets say to open the app.
    public var signedIn: Bool

    public init(workspace: String, tasks: [Item], unread: Int, conversations: [Conversation], signedIn: Bool = true) {
        self.workspace = workspace; self.tasks = tasks; self.unread = unread
        self.conversations = conversations; self.signedIn = signedIn
    }

    /// Shown before the app ever wrote one.
    public static let empty = WidgetSnapshot(workspace: "", tasks: [], unread: 0, conversations: [], signedIn: false)

    /// How many tasks it keeps (a large widget shows up to about eight).
    public static let maxTasks = 30

    /// Due on `day` or before, as the widget works it out when it draws:
    /// overdue first, then by time.
    public func today(day: String) -> [Item] {
        tasks.filter { $0.due <= day }
    }

    public func overdue(day: String, now: String) -> Int {
        tasks.filter { $0.isOverdue(day: day, now: now) }.count
    }

    /// One heading of the week widget and the tasks under it.
    public struct Group: Equatable, Sendable {
        /// The day ("2026-12-08"), or nil for the overdue ones before it.
        public var day: String?
        public var items: [Item]
    }

    /// The week from `day` as the week widget lists it: the ones past their
    /// day first, then each day up to six days on that has tasks, in the
    /// order they were written (by day and time).
    public func week(day: String) -> [Group] {
        let last = Self.day(after: day, days: 6)
        var groups: [Group] = []
        let late = tasks.filter { $0.due < day }
        if !late.isEmpty { groups.append(Group(day: nil, items: late)) }
        for t in tasks where t.due >= day && t.due <= last {
            if groups.last?.day == t.due {
                groups[groups.count - 1].items.append(t)
            } else {
                groups.append(Group(day: t.due, items: [t]))
            }
        }
        return groups
    }

    /// "2026-12-08" plus `days`.
    static func day(after day: String, days: Int) -> String {
        let f = DateFormatter()
        f.calendar = Calendar(identifier: .gregorian)
        f.locale = Locale(identifier: "en_US_POSIX")
        f.timeZone = TimeZone(identifier: "UTC")
        f.dateFormat = "yyyy-MM-dd"
        guard let d = f.date(from: day) else { return day }
        return f.string(from: d.addingTimeInterval(TimeInterval(days * 86400)))
    }

    // MARK: the file in the shared folder

    public static let fileName = "widget.json"

    public func write(to folder: URL) throws {
        let e = JSONEncoder()
        e.outputFormatting = .sortedKeys
        try e.encode(self).write(to: folder.appendingPathComponent(Self.fileName), options: .atomic)
    }

    public static func read(from folder: URL) -> WidgetSnapshot? {
        guard let d = try? Data(contentsOf: folder.appendingPathComponent(fileName)) else { return nil }
        return try? JSONDecoder().decode(WidgetSnapshot.self, from: d)
    }
}
