// Today: how many of my tasks are due today (overdue ones included), and the
// first few, as the app's Today screen lists them; with the unread count
// beside them when something is waiting (the Unread widget's number).

import SwiftUI
import WidgetKit
// (on the Mac the summary's file is compiled into the extension itself,
// scripts/bundle.sh)
#if canImport(WorkboardKit)
import WorkboardKit
#endif

struct TodayWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "today", provider: SnapshotProvider()) { entry in
            TodayView(entry: entry)
                .containerBackground(.fill.tertiary, for: .widget)
        }
        .configurationDisplayName("Today's tasks")
        .description("Your tasks due today, overdue ones first, and what's unread.")
        #if os(iOS)
        .supportedFamilies([.systemSmall, .systemMedium, .systemLarge, .accessoryRectangular, .accessoryCircular, .accessoryInline])
        #else
        .supportedFamilies([.systemSmall, .systemMedium, .systemLarge])
        #endif
    }
}

struct TodayView: View {
    let entry: SnapshotEntry
    @Environment(\.widgetFamily) private var family

    var body: some View {
        Group {
            if !entry.snapshot.signedIn {
                SignInNote()
            } else {
                switch family {
                case .accessoryInline: inline
                case .accessoryCircular: circular
                case .accessoryRectangular: rectangular
                default: list
                }
            }
        }
        .widgetURL(WidgetLink.today)
    }

    var count: Int { entry.today.count }
    var unread: Int { entry.snapshot.unread }
    var due: String { count == 0 ? String(localized: "Nothing due today") : String(localized: "\(count) due today") }

    var inline: some View {
        Label(unread > 0 ? "\(due) · \(String(localized: "\(unread) unread"))" : due, systemImage: "checklist")
    }

    var circular: some View {
        VStack(spacing: 0) {
            Image(systemName: "checklist").font(.caption2)
            Text("\(count)").font(.title3.weight(.semibold)).monospacedDigit()
            if unread > 0 {
                Label("\(unread)", systemImage: "tray.fill")
                    .font(.system(size: 9, weight: .semibold))
                    .labelStyle(.titleAndIcon)
                    .widgetAccentable()
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(unread > 0 ? "\(due), \(String(localized: "\(unread) unread"))" : due))
    }

    var rectangular: some View {
        VStack(alignment: .leading, spacing: 1) {
            HStack(spacing: 6) {
                Text(due).font(.headline).widgetAccentable()
                if unread > 0 {
                    Label("\(unread)", systemImage: "tray.fill")
                        .font(.caption.weight(.semibold))
                        .accessibilityLabel(Text("\(unread) unread"))
                }
            }
            ForEach(entry.today.prefix(2)) { t in
                Text(t.name).font(.caption).lineLimit(1)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    /// "2 unread", opening the Inbox: next to the count when something waits.
    @ViewBuilder var unreadPill: some View {
        if unread > 0 {
            Link(destination: WidgetLink.inbox) {
                // a small widget has room for the number only
                Label(family == .systemSmall ? "\(unread)" : String(localized: "\(unread) unread"), systemImage: "tray.fill")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.white)
                    .padding(.horizontal, 7)
                    .padding(.vertical, 2)
                    .background(Capsule().fill(Color.accentColor))
            }
            .accessibilityLabel(Text("\(unread) unread"))
        }
    }

    var shown: Int {
        switch family {
        case .systemSmall: return 3
        case .systemMedium: return 4
        default: return 9
        }
    }

    var list: some View {
        VStack(alignment: .leading, spacing: family == .systemSmall ? 4 : 6) {
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                Text("Today").font(.headline)
                Text("\(count)").font(.headline).monospacedDigit().foregroundStyle(.secondary)
                Spacer(minLength: 0)
                unreadPill
            }
            if entry.overdue > 0 {
                Text("\(entry.overdue) overdue").font(.caption.weight(.medium)).foregroundStyle(.red)
            }
            if entry.today.isEmpty {
                Spacer()
                Text("Nothing due today").font(.subheadline).foregroundStyle(.secondary)
                Spacer()
            } else {
                ForEach(entry.today.prefix(shown)) { t in
                    Link(destination: WidgetLink.task(t.id)) { row(t) }
                }
                Spacer(minLength: 0)
                if count > shown {
                    Text("\(count - shown) more").font(.caption2).foregroundStyle(.secondary)
                }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }

    func row(_ t: WidgetSnapshot.Item) -> some View {
        let late = t.isOverdue(day: entry.day, now: entry.time)
        return HStack(spacing: 6) {
            Circle()
                .strokeBorder(late ? Color.red : Color.secondary, lineWidth: 1.5)
                .frame(width: 11, height: 11)
            Text(t.name).font(.subheadline).lineLimit(1)
            Spacer(minLength: 0)
            if family != .systemSmall, let time = t.time, t.due == entry.day {
                Text(DayFormat.macTime(time)).font(.caption2).foregroundStyle(late ? .red : .secondary)
            }
        }
    }
}

#Preview(as: .systemMedium) {
    TodayWidget()
} timeline: {
    SnapshotEntry(date: Date(), snapshot: .preview)
}
