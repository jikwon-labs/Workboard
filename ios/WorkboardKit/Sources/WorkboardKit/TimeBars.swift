// The Gantt and Timeline views' rules, as the Mac app has them
// (src/app/timebar.rs, src/app/timeline.rs, gantt_view in src/app.rs): the
// days a task's bar covers, the Day / Week / Month scales, dragging a bar or
// one of its ends by whole days, scheduling a task without dates from its
// empty row, and the Timeline's swimlanes with bars packed into rows that
// don't overlap. Days are "YYYY-MM-DD" strings as the workspace keeps them.

import Foundation

/// Whole-day arithmetic on "YYYY-MM-DD" days, in the device's time zone.
public enum Days {
    static let calendar: Calendar = {
        var c = Calendar(identifier: .gregorian)
        c.timeZone = DayFormat.timeZone
        return c
    }()

    /// `day` moved by `n` days (the day itself when it isn't one).
    public static func add(_ day: String, _ n: Int) -> String {
        guard n != 0, let d = DayFormat.date(fromDay: day), let e = calendar.date(byAdding: .day, value: n, to: d) else { return day }
        return DayFormat.day(e)
    }

    /// The days from `a` to `b` (negative when `b` comes first).
    public static func between(_ a: String, _ b: String) -> Int {
        guard let x = DayFormat.date(fromDay: a), let y = DayFormat.date(fromDay: b) else { return 0 }
        return calendar.dateComponents([.day], from: x, to: y).day ?? 0
    }

    /// 0 for Monday up to 6 for Sunday (chrono's num_days_from_monday).
    public static func fromMonday(_ day: String) -> Int {
        guard let d = DayFormat.date(fromDay: day) else { return 0 }
        return (calendar.component(.weekday, from: d) + 5) % 7
    }

    /// The day of the month, 1 to 31.
    public static func dayOfMonth(_ day: String) -> Int { Int(day.suffix(2)) ?? 1 }
}

public enum TimeBars {
    /// bar_range: the days a task's bar covers, start to due, or a single
    /// day when only one of them is set; a start after the due date still
    /// draws forwards. nil when it has no dates.
    public static func range(start: String?, due: String?) -> (String, String)? {
        switch (start, due) {
        case let (s?, e?): return (min(s, e), max(s, e))
        case let (nil, e?): return (e, e)
        case let (s?, nil): return (s, s)
        default: return nil
        }
    }

    public static func range(_ t: TaskView) -> (String, String)? { range(start: t.start, due: t.due) }

    /// pack_rows: a row for each range so that ranges sharing a row don't
    /// overlap. Each goes, in order of first day, into the first row free by
    /// then. The row of each range (in the order given) and how many rows.
    public static func packRows(_ ranges: [(String, String)]) -> (rows: [Int], count: Int) {
        let order = ranges.indices.sorted { a, b in
            ranges[a] != ranges[b] ? ranges[a] < ranges[b] : a < b
        }
        var rowEnd: [String] = []
        var rows = [Int](repeating: 0, count: ranges.count)
        for i in order {
            let (s, e) = ranges[i]
            let k: Int
            if let free = rowEnd.firstIndex(where: { $0 < s }) {
                k = free
            } else {
                rowEnd.append(e)
                k = rowEnd.count - 1
            }
            rowEnd[k] = e
            rows[i] = k
        }
        return (rows, rowEnd.count)
    }

    // MARK: the axis

    /// The axis's scale: a column for each day at Day, narrower at Week and
    /// Month.
    public enum Zoom: String, CaseIterable, Identifiable, Sendable {
        case day = "Day", week = "Week", month = "Month"
        public var id: Self { self }

        /// One step out (Day to Week to Month), or nil at Month.
        public var out: Zoom? { self == .day ? .week : self == .week ? .month : nil }
        /// One step in, or nil at Day.
        public var `in`: Zoom? { self == .month ? .week : self == .week ? .day : nil }
    }

    /// Bars wider than this show the task name inside; narrower ones write
    /// it to the right of the bar.
    public static let nameInsideWidth = 60.0
    /// A name written beside a narrow bar is shortened to at most this wide.
    public static let besideNameMax = 200.0

    /// Where each day sits on the axis at one zoom level (DayScale).
    public struct Scale: Sendable, Equatable {
        public let zoom: Zoom
        /// The first day drawn.
        public let start: String
        /// How many days are drawn.
        public let days: Int
        /// Width of one day in points.
        public let dayWidth: Double

        public init(zoom: Zoom, today: String) {
            // day columns get narrower as you zoom out
            let (cw, days, back): (Double, Int, Int) = switch zoom {
            case .day: (30, 70, 14)
            case .week: (12, 182, 35)
            case .month: (4, 548, 120)
            }
            self.zoom = zoom
            start = Days.add(today, -(Days.fromMonday(today) + back))
            self.days = days
            dayWidth = cw
        }

        public var width: Double { dayWidth * Double(days) }

        /// The day drawn `i` columns from the start.
        public func day(_ i: Int) -> String { Days.add(start, i) }

        /// Left edge of `day`, measured from the axis' left edge.
        public func x(of day: String) -> Double { dayWidth * Double(Days.between(start, day)) }

        /// The day under `x` points from the axis' left edge.
        public func day(at x: Double) -> String { Days.add(start, Int((x / dayWidth).rounded(.down))) }

        /// Horizontal scroll offset that puts today a little left of the middle.
        public func todayOffset(_ today: String, viewWidth: Double) -> Double {
            max(0, x(of: today) - viewWidth * 0.3)
        }

        /// Width of the bar drawn for the days `r.0...r.1`.
        public func barWidth(_ r: (String, String)) -> Double {
            max(8, dayWidth * Double(Days.between(r.0, r.1) + 1) - 2)
        }

        /// The last day a bar for `r` takes up on screen. A bar too narrow
        /// for its name writes the name to its right (`nameWidth` points
        /// wide), so it reaches past its due date by the days the name and a
        /// gap cover.
        public func reach(_ r: (String, String), nameWidth: Double) -> String {
            if barWidth(r) > TimeBars.nameInsideWidth { return r.1 }
            // the name starts 5 points past the bar's day column; keep 6 clear
            return Days.add(r.1, Int(((5 + nameWidth + 6) / dayWidth).rounded(.up)))
        }

        /// Whether `day` starts a labelled stretch: a week (Monday) at Day
        /// and Week, a month at Month.
        public func ticks(_ day: String) -> Bool {
            zoom == .month ? Days.dayOfMonth(day) == 1 : Days.fromMonday(day) == 0
        }
    }

    // MARK: dragging

    /// What a drag holds: the whole bar, or one of its ends.
    public enum Part: Sendable, Equatable { case move, start, end }

    /// The whole days a drag of `days` moves `part` of the bar for `r`: an
    /// end can't be pulled past the other end.
    public static func shift(_ r: (String, String), part: Part, days: Int) -> Int {
        let span = Days.between(r.0, r.1)
        switch part {
        case .move: return days
        case .start: return min(days, span)
        case .end: return max(days, -span)
        }
    }

    /// The days the outline covers while a finger drags across an empty
    /// Gantt row from the day `from` to the day `at` (either way round).
    public static func ghost(from: String, at: String) -> (String, String) { (min(from, at), max(from, at)) }

    /// The days the bar for `r` covers while `part` is dragged `days`.
    public static func dragged(_ r: (String, String), part: Part, days: Int) -> (String, String) {
        let k = shift(r, part: part, days: days)
        switch part {
        case .move: return (Days.add(r.0, k), Days.add(r.1, k))
        case .start: return (Days.add(r.0, k), r.1)
        case .end: return (r.0, Days.add(r.1, k))
        }
    }
}

// MARK: the Timeline's swimlanes

/// The groupings the Timeline offers for its lanes (LANES in timeline.rs).
public enum LaneBy: String, CaseIterable, Identifiable, Sendable {
    case assignee = "Assignee", status = "Status", priority = "Priority", list = "List"
    public var id: Self { self }
}

/// One swimlane: its group and the bars in it, each in a row of the lane.
public struct Lane: Identifiable, Sendable {
    public enum Group: Hashable, Sendable {
        /// A person, or nil for the Unassigned lane.
        case assignee(UInt64?)
        case status(StatusView)
        case priority(Int)
        case list(UInt64)
    }

    public struct Bar: Hashable, Sendable {
        public let task: UInt64
        public let start: String
        public let end: String
        public let row: Int
    }

    public let group: Group
    public let bars: [Bar]
    /// Rows the lane needs (at least one, so an empty lane still shows).
    public let rows: Int

    /// The Mac's group key: a:1, a:none, s:to do, p:1, l:111.
    public var id: String {
        switch group {
        case .assignee(let m): return "a:" + (m.map(String.init) ?? "none")
        case .status(let s): return "s:" + s.name
        case .priority(let p): return "p:\(p)"
        case .list(let l): return "l:\(l)"
        }
    }
}

extension StatusKind {
    /// location_statuses: closed statuses go last.
    var laneOrder: Int {
        switch self {
        case .open: return 0
        case .custom: return 1
        case .done: return 2
        case .closed: return 3
        }
    }
}

extension WorkspaceView {
    /// timeline_lanes_with: the lanes for `tasks` grouped `by`, holding the
    /// tasks that have dates, in the order of groups_by. By assignee there
    /// is always an Unassigned lane, and a task with several assignees is in
    /// each of their lanes. Rows are packed by the last day each bar takes
    /// up on screen (`reach`; its due date when no name is written beside it).
    public func timelineLanes(_ tasks: [TaskView], by: LaneBy, reach: (TaskView, (String, String)) -> String = { $1.1 }) -> [Lane] {
        let dated = tasks.filter { TimeBars.range($0) != nil }
        var groups: [(Lane.Group, [TaskView])] = []
        switch by {
        case .assignee:
            for m in members {
                let ts = dated.filter { $0.assignees.contains(m.id) }
                if !ts.isEmpty { groups.append((.assignee(m.id), ts)) }
            }
            groups.append((.assignee(nil), dated.filter { $0.assignees.isEmpty }))
        case .status:
            // the statuses of the tasks' lists, closed ones last; a status
            // nobody's task has gets no lane
            var order: [StatusView] = []
            for t in tasks {
                for st in statuses(forList: t.listId) where !order.contains(where: { $0.name == st.name }) {
                    order.append(st)
                }
            }
            let sorted = order.enumerated().sorted { a, b in
                a.element.kind.laneOrder != b.element.kind.laneOrder ? a.element.kind.laneOrder < b.element.kind.laneOrder : a.offset < b.offset
            }
            for (_, st) in sorted {
                let ts = dated.filter { status(of: $0).name == st.name }
                if !ts.isEmpty { groups.append((.status(st), ts)) }
            }
        case .priority:
            for p in [1, 2, 3, 4, 0] {
                let ts = dated.filter { $0.priority == p }
                if !ts.isEmpty { groups.append((.priority(p), ts)) }
            }
        case .list:
            var lists: [UInt64] = []
            for t in dated where !lists.contains(t.listId) { lists.append(t.listId) }
            for l in lists { groups.append((.list(l), dated.filter { $0.listId == l })) }
        }
        return groups.map { g, ts in
            let ranges = ts.map { TimeBars.range($0)! }
            let taken = zip(ts, ranges).map { t, r in (r.0, max(reach(t, r), r.1)) }
            let (rows, n) = TimeBars.packRows(taken)
            let bars = ts.indices.map { i in Lane.Bar(task: ts[i].id, start: ranges[i].0, end: ranges[i].1, row: rows[i]) }
            return Lane(group: g, bars: bars, rows: max(n, 1))
        }
    }

    /// A lane's name as groups_by writes it, in capitals: the person, the
    /// status, the priority or the list, and UNASSIGNED for the lane of
    /// tasks nobody has. `tr` translates the Mac's own words (UNASSIGNED,
    /// the priority names and, as status_text does, the built-in statuses
    /// "to do", "in progress" and "complete"); people's, statuses' and
    /// lists' own names stay as typed.
    public func laneLabel(_ l: Lane, tr: (String) -> String = { $0 }) -> String {
        switch l.group {
        case .assignee(let m): return m.flatMap { member($0)?.name }.map { $0.uppercased() } ?? tr("UNASSIGNED")
        case .status(let s): return (StatusView.builtInNames.contains(s.name) ? tr(s.name) : s.name).uppercased()
        case .priority(let p): return tr(Edits.priorityLabels[min(max(p, 0), 4)]).uppercased()
        case .list(let id): return (list(id)?.name ?? "").uppercased()
        }
    }

    /// The colour of a lane's dot: the person's, the status's, the
    /// priority's or the list's own; nil for the theme's grey (Unassigned,
    /// no priority, a list without a colour).
    public func laneColor(_ l: Lane) -> [Int]? {
        switch l.group {
        case .assignee(let m): return m.flatMap { member($0)?.color }
        case .status(let s): return s.color
        case .priority(let p): return TaskList.priorityColor(p)
        case .list(let id): return list(id)?.color
        }
    }
}

extension StatusView {
    /// The statuses the Mac translates when it shows them (status_text).
    public static let builtInNames: Set<String> = ["to do", "in progress", "complete"]
}

// MARK: changing dates from the bars

extension Edits {
    /// What dropping a dragged bar does (date_bar): the whole bar moves both
    /// dates; an end sets that day and fills in the other from the bar, so a
    /// task with only a due date gets a start too. An end can't pass the
    /// other end. Times of day stay.
    @discardableResult
    public static func dragBar(_ data: inout JSON, task: UInt64, part: TimeBars.Part, days: Int, me: UInt64, ts: Int64, today: Date = Date()) -> Bool {
        guard let t = (data["tasks"]?.array ?? []).first(where: { $0["id"]?.uint == task }),
              let r = TimeBars.range(start: t["start"]?.string, due: t["due"]?.string) else { return false }
        let k = TimeBars.shift(r, part: part, days: days)
        guard k != 0 else { return false }
        if part == .move { return shiftDates(&data, task: task, days: k, me: me, ts: ts, today: today) }
        let (s, e) = TimeBars.dragged(r, part: part, days: days)
        var changed = setStart(&data, task: task, to: s, me: me, ts: ts, today: today)
        changed = setDue(&data, task: task, to: e, me: me, ts: ts, today: today) || changed
        return changed
    }

    /// A Gantt row without dates, tapped on a day or dragged across days
    /// (gantt_view): one day becomes the due date; several, the start and
    /// the due date.
    @discardableResult
    public static func schedule(_ data: inout JSON, task: UInt64, from a: String, to b: String, me: UInt64, ts: Int64, today: Date = Date()) -> Bool {
        let (s, e) = (min(a, b), max(a, b))
        var changed = setStart(&data, task: task, to: s < e ? s : nil, me: me, ts: ts, today: today)
        changed = setDue(&data, task: task, to: e, me: me, ts: ts, today: today) || changed
        return changed
    }
}
