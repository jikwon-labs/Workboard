// Today: how many of my tasks are due today (overdue ones included), and the
// first few, as the app's Today screen lists them.

import SwiftUI
import WidgetKit
import WorkboardKit

struct TodayWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "today", provider: SnapshotProvider()) { entry in
            TodayView(entry: entry)
                .containerBackground(.fill.tertiary, for: .widget)
        }
        .configurationDisplayName("Today")
        .description("Your tasks due today, overdue ones first.")
        .supportedFamilies([.systemSmall, .systemMedium, .systemLarge, .accessoryRectangular, .accessoryCircular, .accessoryInline])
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

    var inline: some View {
        Label(count == 0 ? String(localized: "Nothing due today") : String(localized: "\(count) due today"), systemImage: "checklist")
    }

    var circular: some View {
        VStack(spacing: 0) {
            Image(systemName: "checklist").font(.caption2)
            Text("\(count)").font(.title2.weight(.semibold)).monospacedDigit()
        }
        .accessibilityLabel(Text("\(count) due today"))
    }

    var rectangular: some View {
        VStack(alignment: .leading, spacing: 1) {
            Text(count == 0 ? String(localized: "Nothing due today") : String(localized: "\(count) due today"))
                .font(.headline)
                .widgetAccentable()
            ForEach(entry.today.prefix(2)) { t in
                Text(t.name).font(.caption).lineLimit(1)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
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
            HStack(alignment: .firstTextBaseline) {
                Text("Today").font(.headline)
                Spacer()
                Text("\(count)").font(.title3.weight(.semibold)).monospacedDigit().foregroundStyle(.secondary)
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
                Text(Edits.macTime(time)).font(.caption2).foregroundStyle(late ? .red : .secondary)
            }
        }
    }
}

#Preview(as: .systemMedium) {
    TodayWidget()
} timeline: {
    SnapshotEntry(date: Date(), snapshot: .preview)
}
