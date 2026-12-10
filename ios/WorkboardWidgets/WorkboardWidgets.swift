// The widget extension: Today, This week and Unread on the Home Screen and
// Lock Screen, and the huddle's Live Activity.
//
// The Mac app has the same widgets (without the Live Activity) for the
// desktop and Notification Center: scripts/bundle.sh compiles these files
// with swiftc into Workboard.app/Contents/PlugIns/WorkboardWidgets.appex,
// with the Shortcuts actions of MacShortcuts.swift. The Mac app writes the
// summary from Rust (src/app/widget_feed.rs).
//
// The widgets read the summary the app writes to the shared folder
// (WidgetSnapshot in WorkboardKit, AppGroup.swift); they never talk to the
// server. A tap opens the app at that place (workboard://open/today,
// workboard://open/inbox, workboard://task/ID; Nav.openURL).

import SwiftUI
import WidgetKit
// (on the Mac the summary's file is compiled into the extension itself,
// scripts/bundle.sh)
#if canImport(WorkboardKit)
import WorkboardKit
#endif

@main
struct WorkboardWidgets: WidgetBundle {
    var body: some Widget {
        TodayWidget()
        WeekWidget()
        UnreadWidget()
        #if os(iOS)
        HuddleLiveActivity()
        #endif
    }
}

struct SnapshotEntry: TimelineEntry {
    let date: Date
    let snapshot: WidgetSnapshot

    var day: String { dayString(date) }
    var time: String { timeString(date) }
    var today: [WidgetSnapshot.Item] { snapshot.today(day: day) }
    var overdue: Int { snapshot.overdue(day: day, now: time) }
}

/// The summary as the app wrote it last, drawn now and again at midnight
/// (when "today" moves on without the app) and at each task's time today
/// (when it becomes overdue).
struct SnapshotProvider: TimelineProvider {
    func placeholder(in context: Context) -> SnapshotEntry {
        SnapshotEntry(date: Date(), snapshot: .preview)
    }

    func getSnapshot(in context: Context, completion: @escaping (SnapshotEntry) -> Void) {
        let s = context.isPreview ? .preview : current()
        completion(SnapshotEntry(date: Date(), snapshot: s))
    }

    func getTimeline(in context: Context, completion: @escaping (Timeline<SnapshotEntry>) -> Void) {
        let s = current()
        let now = Date()
        let cal = Calendar.current
        let midnight = cal.startOfDay(for: now.addingTimeInterval(86400))
        let day = dayString(now)
        // each time a task is due today, still to come
        let times = s.tasks.filter { $0.due == day }.compactMap(\.time).compactMap { t -> Date? in
            let p = t.split(separator: ":").compactMap { Int($0) }
            guard p.count == 2 else { return nil }
            return cal.date(bySettingHour: p[0], minute: p[1], second: 0, of: now)
        }.filter { $0 > now && $0 < midnight }
        let dates = [now] + Set(times).sorted() + [midnight]
        completion(Timeline(entries: dates.map { SnapshotEntry(date: $0, snapshot: s) }, policy: .after(midnight)))
    }

    func current() -> WidgetSnapshot {
        AppGroup.folder.flatMap(WidgetSnapshot.read(from:)) ?? .empty
    }
}

extension WidgetSnapshot {
    /// The widget gallery's example.
    static var preview: WidgetSnapshot {
        let d = dayString()
        return WidgetSnapshot(
            workspace: "Workboard",
            tasks: [
                Item(id: 1, name: String(localized: "Check pricing page copy"), due: d, time: "10:00"),
                Item(id: 2, name: String(localized: "Write the launch post"), due: d),
                Item(id: 3, name: String(localized: "App Store screenshots"), due: d),
            ],
            unread: 3,
            conversations: []
        )
    }
}

/// Words and links the widgets share.
enum WidgetLink {
    static let today = URL(string: "workboard://open/today")!
    static let inbox = URL(string: "workboard://open/inbox")!
    static func task(_ id: UInt64) -> URL { URL(string: "workboard://task/\(id)")! }
}

/// "Open Workboard to sign in", for widgets before the app has a workspace.
struct SignInNote: View {
    var body: some View {
        Text("Open Workboard to sign in")
            .font(.caption)
            .foregroundStyle(.secondary)
            .multilineTextAlignment(.center)
    }
}
