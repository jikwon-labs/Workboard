// This week: my tasks due from today to six days on, under a heading for
// each day (the overdue ones first), for the large size. A tap on a task
// opens it (workboard://task/ID); anywhere else opens Today.

import SwiftUI
import WidgetKit
#if canImport(WorkboardKit)
import WorkboardKit
#endif

struct WeekWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "week", provider: SnapshotProvider()) { entry in
            WeekView(entry: entry)
                .containerBackground(.fill.tertiary, for: .widget)
        }
        .configurationDisplayName("This week")
        .description("Your tasks due this week, day by day, overdue ones first.")
        #if os(macOS)
        .supportedFamilies([.systemLarge, .systemExtraLarge])
        #else
        .supportedFamilies([.systemLarge])
        #endif
    }
}

struct WeekView: View {
    let entry: SnapshotEntry
    @Environment(\.widgetFamily) private var family

    /// A heading or a task, as the list draws them one under the other.
    enum Line: Identifiable {
        case heading(String?)
        case task(WidgetSnapshot.Item)

        var id: String {
            switch self {
            case .heading(let d): return "day:\(d ?? "overdue")"
            case .task(let t): return "task:\(t.id)"
            }
        }
    }

    var groups: [WidgetSnapshot.Group] { entry.snapshot.week(day: entry.day) }
    var count: Int { groups.reduce(0) { $0 + $1.items.count } }

    /// Lines a column has room for under the title.
    static let perColumn = 11

    var columns: Int { family == .systemLarge ? 1 : 2 }

    var lines: [Line] {
        groups.flatMap { g in [Line.heading(g.day)] + g.items.map(Line.task) }
    }

    var body: some View {
        Group {
            if !entry.snapshot.signedIn {
                SignInNote()
            } else {
                list
            }
        }
        .widgetURL(WidgetLink.today)
    }

    var list: some View {
        let all = lines
        let room = Self.perColumn * columns
        // a heading is never left at the bottom of a column without a task
        var shown = Array(all.prefix(room))
        if case .heading = shown.last { shown.removeLast() }
        let left = all.dropFirst(shown.count).filter { if case .task = $0 { return true } else { return false } }.count
        let split = columns == 1 ? [shown] : [Array(shown.prefix(Self.perColumn)), Array(shown.dropFirst(Self.perColumn))]
        return VStack(alignment: .leading, spacing: 6) {
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                Text("This week").font(.headline)
                Text("\(count)").font(.headline).monospacedDigit().foregroundStyle(.secondary)
                Spacer(minLength: 0)
            }
            if all.isEmpty {
                Spacer()
                Text("Nothing due this week").font(.subheadline).foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity)
                Spacer()
            } else {
                HStack(alignment: .top, spacing: 16) {
                    ForEach(split.indices, id: \.self) { i in
                        VStack(alignment: .leading, spacing: 4) {
                            ForEach(split[i]) { line in
                                switch line {
                                case .heading(let d): heading(d)
                                case .task(let t): Link(destination: WidgetLink.task(t.id)) { row(t) }
                                }
                            }
                        }
                        .frame(maxWidth: .infinity, alignment: .topLeading)
                    }
                }
                Spacer(minLength: 0)
                if left > 0 {
                    Text("\(left) more").font(.caption2).foregroundStyle(.secondary)
                }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }

    func heading(_ day: String?) -> some View {
        Text(title(day))
            .font(.caption.weight(.semibold))
            .foregroundStyle(day == nil ? Color.red : Color.secondary)
            .padding(.top, 2)
    }

    /// "Overdue", "Today", "Tomorrow", or the day itself ("Sat, Dec 12").
    func title(_ day: String?) -> String {
        guard let day else { return String(localized: "Overdue") }
        if day == entry.day { return String(localized: "Today") }
        let date = DayFormat.date(fromDay: day)
        if let date, Calendar.current.isDate(date, inSameDayAs: entry.date.addingTimeInterval(86400)) {
            return String(localized: "Tomorrow")
        }
        return date?.formatted(.dateTime.weekday(.abbreviated).month(.abbreviated).day()) ?? day
    }

    func row(_ t: WidgetSnapshot.Item) -> some View {
        let late = t.isOverdue(day: entry.day, now: entry.time)
        return HStack(spacing: 6) {
            Circle()
                .strokeBorder(late ? Color.red : Color.secondary, lineWidth: 1.5)
                .frame(width: 11, height: 11)
            Text(t.name).font(.subheadline).lineLimit(1)
            Spacer(minLength: 0)
            if let time = t.time {
                Text(DayFormat.macTime(time)).font(.caption2).foregroundStyle(late ? .red : .secondary)
            }
        }
    }
}

#Preview(as: .systemLarge) {
    WeekWidget()
} timeline: {
    SnapshotEntry(date: Date(), snapshot: .preview)
}
