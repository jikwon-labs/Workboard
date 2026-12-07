// What a List view shows and what dragging and the bulk bar change, as on
// the Mac: the tasks a list shows (App::filter_tasks and App::sort in
// src/app.rs), matching the condition filter (filter_model.rs), the groups
// (App::groups_by), giving a task the value of the group it is put in
// (App::move_to_group), dragging into a manual order (App::reorder_task in
// src/app/listview.rs) and the bulk bar's changes (src/app/parity/bulk.rs).

import Foundation

/// The moment filters and groups are worked out for.
public struct ListMoment: Sendable {
    /// "YYYY-MM-DD" and "HH:mm" now.
    public let today: String
    public let time: String
    /// Seconds now.
    public let ts: Int64
    /// The first day of this week ("YYYY-MM-DD"): Sunday, or Monday with
    /// the Mac's Labs option (Data::week_start).
    public let weekStart: String

    public init(_ now: Date = Date(), mondayWeek: Bool = false) {
        today = DayFormat.day(now)
        time = DayFormat.time(now)
        ts = Int64(now.timeIntervalSince1970)
        var cal = Calendar(identifier: .gregorian)
        cal.timeZone = DayFormat.timeZone
        let d = DayFormat.date(fromDay: today) ?? now
        let wd = cal.component(.weekday, from: d) // 1 = Sunday
        let back = mondayWeek ? (wd + 5) % 7 : wd - 1
        weekStart = DayFormat.day(cal.date(byAdding: .day, value: -back, to: d) ?? d)
    }

    /// Whether the Mac's "Week starts on Monday" Labs option is on in `data`.
    public static func mondayWeek(_ data: JSON?) -> Bool {
        (data?.at("extra.labs")?.array ?? []).contains { $0.string == "week_monday" }
    }

    /// `day` moved by `n` days.
    public static func add(_ n: Int, to day: String) -> String {
        guard let d = DayFormat.date(fromDay: day) else { return day }
        var cal = Calendar(identifier: .gregorian)
        cal.timeZone = DayFormat.timeZone
        return DayFormat.day(cal.date(byAdding: .day, value: n, to: d) ?? d)
    }

    /// Days from `a` to `b`.
    static func days(_ a: String, _ b: String) -> Int {
        guard let x = DayFormat.date(fromDay: a), let y = DayFormat.date(fromDay: b) else { return 0 }
        return Int((y.timeIntervalSince(x) / 86400).rounded())
    }

    /// The date menu's quick picks (src/widgets/date_picker.rs): Today,
    /// Tomorrow, This weekend, Next week, 2, 4 and 8 weeks.
    public var quickDays: [(label: String, day: String)] {
        var cal = Calendar(identifier: .gregorian)
        cal.timeZone = DayFormat.timeZone
        // days from Monday (weekday 1 is Sunday)
        let wd = ((DayFormat.date(fromDay: today).map { cal.component(.weekday, from: $0) } ?? 2) + 5) % 7
        return [
            ("Today", today),
            ("Tomorrow", Self.add(1, to: today)),
            ("This weekend", Self.add(max(0, 5 - wd), to: today)),
            ("Next week", Self.add(7 - wd, to: today)),
            ("2 weeks", Self.add(14, to: today)),
            ("4 weeks", Self.add(28, to: today)),
            ("8 weeks", Self.add(56, to: today)),
        ]
    }
}

// MARK: matching

extension FilterRow {
    /// The row's result, or nil while it doesn't count yet.
    public func test(_ t: TaskView, _ v: WorkspaceView, _ m: ListMoment) -> Bool? {
        active ? matches(t, v, m) : nil
    }

    public func matches(_ t: TaskView, _ v: WorkspaceView, _ m: ListMoment) -> Bool {
        guard let f = field, !values.isEmpty else { return true }
        let choice = { (s: String) in Int(s) ?? 0 }
        let hit: Bool
        switch f {
        case .status: hit = values.contains(v.status(of: t).name)
        case .priority: hit = values.contains { Int($0) == t.priority }
        case .assignee: hit = values.contains { $0 == "none" ? t.assignees.isEmpty : UInt64($0).map(t.assignees.contains) ?? false }
        case .dueDate: hit = values.contains { TaskList.dueMatches(choice($0), t, v, m) }
        case .tags: hit = values.contains(where: t.tags.contains)
        case .startDate: hit = values.contains { TaskList.startMatches(choice($0), t.start, m) }
        case .created: hit = values.contains { TaskList.ageMatches(choice($0), t.created, m) }
        case .updated: hit = values.contains { TaskList.ageMatches(choice($0), t.updated, m) }
        // the creator wrote the first activity line ("created this task")
        case .createdBy: hit = values.contains { UInt64($0) == t.activity.first?.author }
        case .hasSubtasks:
            let has = !v.subtasks(of: t.id).isEmpty
            hit = values.contains { ($0 == "yes") == has }
        }
        return hit != not
    }
}

extension FilterGroup {
    public func test(_ t: TaskView, _ v: WorkspaceView, _ m: ListMoment) -> Bool? {
        count > 0 ? join.combine(rows.map { $0.test(t, v, m) }) : nil
    }
}

extension TaskFilter {
    /// TaskFilter::matches: archived ones only with Archived on (and only
    /// they), then the rows and groups.
    public func matches(_ t: TaskView, _ v: WorkspaceView, _ m: ListMoment) -> Bool {
        guard t.archived == archived else { return false }
        return join.combine(rows.map { $0.test(t, v, m) } + groups.map { $0.test(t, v, m) })
    }
}

// MARK: the tasks shown

/// One group of the List (Group in src/app.rs).
public struct TaskGroup: Identifiable, Equatable, Sendable {
    public enum Label: Equatable, Sendable {
        case status(String), priority(Int), member(String), unassigned
        case overdue, today, tomorrow, weekday(String), future, noDueDate, done
        case tag(String), noTags, list(String), all
    }

    /// "s:<status>", "p:<n>", "a:<id>" / "a:none", "d:<n>", "t:<tag>" /
    /// "t:", "l:<id>", "all": as the Mac names them.
    public let key: String
    public let label: Label
    /// Its colour; nil for the quiet grey ones.
    public let color: [Int]?
    public var status: String?
    public var priority: Int?
    public var assignee: UInt64?
    /// The day a task put in it gets (Due date groups).
    public var due: String?
    public var tasks: [UInt64]

    public var id: String { key }

    init(key: String, label: Label, color: [Int]?, tasks: [UInt64]) {
        self.key = key
        self.label = label
        self.color = color
        self.tasks = tasks
    }

    /// The list a List group stands for.
    public var list: UInt64? { key.hasPrefix("l:") ? UInt64(key.dropFirst(2)) : nil }
    /// The tag a Tags group stands for ("" for No tags).
    public var tag: String? { key.hasPrefix("t:") ? String(key.dropFirst(2)) : nil }
}

public enum TaskList {
    /// Who looks and how (App's search, me_mode and assignee_filter).
    public struct Look: Sendable {
        public var search = ""
        public var meMode = false
        public var assignee: UInt64?
        public init(search: String = "", meMode: Bool = false, assignee: UInt64? = nil) {
            self.search = search
            self.meMode = meMode
            self.assignee = assignee
        }
    }

    /// The tasks a List shows, sorted (App::filter_tasks for Location::List):
    /// top-level ones, plus archived subtasks of a task that isn't archived
    /// with Archived on, and subtasks a search finds.
    public static func shown(_ v: WorkspaceView, list: UInt64, prefs p: ListPrefs, look: Look = Look(), me: UInt64, at m: ListMoment) -> [TaskView] {
        let q = look.search.lowercased()
        let byId = Dictionary(v.allTasks.map { ($0.id, $0) }, uniquingKeysWith: { a, _ in a })
        let out = v.allTasks.filter { t in
            guard t.listId == list else { return false }
            if let parent = t.parent {
                let archivedSub = p.filter.archived && t.archived && !(byId[parent]?.archived ?? false)
                if !archivedSub && q.isEmpty { return false }
            }
            if !q.isEmpty && !t.name.lowercased().contains(q) && !t.tags.contains(where: { $0.lowercased().contains(q) }) { return false }
            if look.meMode && !t.assignees.contains(me) { return false }
            if let a = look.assignee, !t.assignees.contains(a) { return false }
            if !p.showClosed && !p.filter.archived && v.status(of: t).isClosed { return false }
            return p.filter.matches(t, v, m)
        }
        return sort(out, v, list: list, by: p.sortBy, desc: p.sortDesc)
    }

    /// The statuses of a list as its List shows them: open first, closed
    /// last (App::location_statuses).
    public static func statuses(_ v: WorkspaceView, list: UInt64) -> [StatusView] {
        let rank: [StatusKind: Int] = [.open: 0, .custom: 1, .done: 2, .closed: 3]
        return v.statuses(forList: list).enumerated().sorted { a, b in
            let (x, y) = (rank[a.element.kind] ?? 1, rank[b.element.kind] ?? 1)
            return x != y ? x < y : a.offset < b.offset
        }.map(\.element)
    }

    /// App::sort. Each key ends on the manual order, as the Mac's stable sort does.
    public static func sort(_ tasks: [TaskView], _ v: WorkspaceView, list: UInt64, by: SortBy, desc: Bool) -> [TaskView] {
        // the manual order first, so ties keep it
        var out = tasks.enumerated().sorted { a, b in a.element.order != b.element.order ? a.element.order < b.element.order : a.offset < b.offset }.map(\.element)
        /// A stable sort by keys compared in turn (nil-last flags first).
        func keyed(_ key: (TaskView) -> [String]) {
            out = out.enumerated().map { ($0.offset, $0.element, key($0.element)) }
                .sorted { a, b in
                    for (x, y) in zip(a.2, b.2) where x != y { return x < y }
                    return a.0 < b.0
                }.map(\.1)
        }
        /// Numbers as keys that sort as text.
        func num(_ n: Int64) -> String { String(format: "%020lld", n &+ Int64.max / 2) }
        switch by {
        case .manual: break
        // by day, then by time within it (a day without one last)
        case .dueDate: keyed { t in [t.due == nil ? "1" : "0", t.due ?? "", t.dueTime == nil ? "1" : "0", t.dueTime ?? ""] }
        case .priority: keyed { [num(Int64($0.priority == 0 ? 9 : $0.priority))] }
        case .name: keyed { [$0.name.lowercased()] }
        case .created: keyed { [num(-$0.created)] }
        case .updated: keyed { [num(-$0.updated)] }
        // a day without a time first (it starts with the day), then by time
        case .startDate: keyed { t in [t.start == nil ? "1" : "0", t.start ?? "", t.startTime == nil ? "0" : "1", t.startTime ?? ""] }
        case .estimate: keyed { t in [t.estimateMin == nil ? "1" : "0", num(Int64(t.estimateMin ?? 0))] }
        case .status:
            let order = statuses(v, list: list).map(\.name)
            keyed { [num(Int64(order.firstIndex(of: v.status(of: $0).name) ?? Int(Int32.max)))] }
        case .assignee:
            // by the first assignee's name; unassigned last
            keyed { t in
                guard let n = t.assignees.compactMap({ v.member($0)?.name.lowercased() }).min() else { return ["1", ""] }
                return ["0", n]
            }
        }
        if desc && by != .manual { out.reverse() }
        return out
    }

    /// App::groups_by: the groups `tasks` fall into, in order; empty ones
    /// left out, and closed ones while closed tasks are hidden.
    public static func groups(_ v: WorkspaceView, list: UInt64, tasks: [TaskView], prefs p: ListPrefs, at m: ListMoment) -> [TaskGroup] {
        var out: [TaskGroup] = []
        switch p.groupBy {
        case .status:
            var by: [String: [UInt64]] = [:]
            for t in tasks { by[v.status(of: t).name, default: []].append(t.id) }
            for st in statuses(v, list: list) {
                if !p.showClosed && st.isClosed { continue }
                guard let ids = by[st.name], !ids.isEmpty else { continue }
                var g = TaskGroup(key: "s:\(st.name)", label: .status(st.name), color: st.color, tasks: ids)
                g.status = st.name
                out.append(g)
            }
        case .priority:
            for pr in [1, 2, 3, 4, 0] {
                let ids = tasks.filter { $0.priority == pr }.map(\.id)
                guard !ids.isEmpty else { continue }
                var g = TaskGroup(key: "p:\(pr)", label: .priority(pr), color: priorityColor(pr), tasks: ids)
                g.priority = pr
                out.append(g)
            }
        case .assignee:
            for mem in v.members {
                let ids = tasks.filter { $0.assignees.contains(mem.id) }.map(\.id)
                guard !ids.isEmpty else { continue }
                var g = TaskGroup(key: "a:\(mem.id)", label: .member(mem.name), color: mem.color, tasks: ids)
                g.assignee = mem.id
                out.append(g)
            }
            let none = tasks.filter { $0.assignees.isEmpty }.map(\.id)
            if !none.isEmpty { out.append(TaskGroup(key: "a:none", label: .unassigned, color: nil, tasks: none)) }
        case .dueDate:
            // closed -> done, no date -> no due date, a past day -> overdue,
            // else the days from today, 7 and later together as future
            var keys = ["-1"] + (0..<dueCap).map { "\($0)" } + ["+\(dueCap)", "null"]
            if p.showClosed { keys.append("done") }
            let taskKeys = tasks.map { dueKey($0, v, m) }
            for k in keys {
                let ids = zip(tasks, taskKeys).filter { $0.1 == k }.map(\.0.id)
                guard !ids.isEmpty else { continue }
                let label: TaskGroup.Label, color: [Int]?, due: String?
                switch k {
                case "-1": (label, color, due) = (.overdue, [0xe5, 0x48, 0x4d], ListMoment.add(-1, to: m.today))
                case "0": (label, color, due) = (.today, [0xe1, 0x6b, 0x16], m.today)
                case "1": (label, color, due) = (.tomorrow, [0x10, 0x90, 0xe0], ListMoment.add(1, to: m.today))
                case "null": (label, color, due) = (.noDueDate, nil, nil)
                case "done": (label, color, due) = (.done, [0x00, 0x88, 0x44], nil)
                case "+\(dueCap)": (label, color, due) = (.future, [0x5f, 0x55, 0xee], ListMoment.add(dueCap, to: m.today))
                default:
                    let d = ListMoment.add(Int(k) ?? 2, to: m.today)
                    (label, color, due) = (.weekday(d), [0x44, 0x66, 0xff], d)
                }
                var g = TaskGroup(key: "d:\(k)", label: label, color: color, tasks: ids)
                g.due = due
                out.append(g)
            }
        case .tags:
            // a task with several tags shows under each of them
            var tags = tasks.flatMap(\.tags).enumerated().sorted { a, b in
                let (x, y) = (a.element.lowercased(), b.element.lowercased())
                return x != y ? x < y : a.offset < b.offset
            }.map(\.element)
            tags = tags.enumerated().filter { $0.offset == 0 || tags[$0.offset - 1] != $0.element }.map(\.element)
            for tag in tags {
                out.append(TaskGroup(key: "t:\(tag)", label: .tag(tag), color: Edits.tagColor(tag), tasks: tasks.filter { $0.tags.contains(tag) }.map(\.id)))
            }
            let none = tasks.filter { $0.tags.isEmpty }.map(\.id)
            if !none.isEmpty { out.append(TaskGroup(key: "t:", label: .noTags, color: nil, tasks: none)) }
        case .list:
            var lists = [list]
            for t in tasks where !lists.contains(t.listId) { lists.append(t.listId) }
            for l in lists {
                let ids = tasks.filter { $0.listId == l }.map(\.id)
                guard !ids.isEmpty else { continue }
                out.append(TaskGroup(key: "l:\(l)", label: .list(v.list(l)?.name ?? ""), color: nil, tasks: ids))
            }
        case .none:
            out.append(TaskGroup(key: "all", label: .all, color: nil, tasks: tasks.map(\.id)))
        }
        return out
    }

    /// DUE_GROUP_CAP in src/app.rs.
    static let dueCap = 7

    /// due_group_key in src/app.rs.
    static func dueKey(_ t: TaskView, _ v: WorkspaceView, _ m: ListMoment) -> String {
        if v.status(of: t).isClosed { return "done" }
        guard let due = t.due else { return "null" }
        let i = ListMoment.days(m.today, due)
        if i == 0 { return "0" }
        if i > 0 { return i >= dueCap ? "+\(dueCap)" : "\(i)" }
        return "-1"
    }

    /// priority_color in src/widgets/paint.rs (the light theme's).
    public static func priorityColor(_ p: Int) -> [Int]? {
        switch p {
        case 1: return [0xf5, 0x00, 0x00]
        case 2: return [0xff, 0xcc, 0x00]
        case 3: return [0x6f, 0xdd, 0xff]
        case 4: return [0xb0, 0xb0, 0xb0]
        default: return nil
        }
    }

    // MARK: date filters (due_matches, start_matches, age_matches)

    static func dueMatches(_ which: Int, _ t: TaskView, _ v: WorkspaceView, _ m: ListMoment) -> Bool {
        let next = ListMoment.add(7, to: m.weekStart), after = ListMoment.add(14, to: m.weekStart)
        switch which {
        case 1: return t.isOverdue(today: m.today, now: m.time) && !v.status(of: t).isClosed
        case 2: return t.due == m.today
        case 3: return t.due.map { $0 >= m.weekStart && $0 < next } ?? false
        case 4: return t.due.map { $0 >= next && $0 < after } ?? false
        case 5: return t.due == nil
        default: return true
        }
    }

    static func startMatches(_ which: Int, _ start: String?, _ m: ListMoment) -> Bool {
        let next = ListMoment.add(7, to: m.weekStart), after = ListMoment.add(14, to: m.weekStart)
        switch which {
        case 1: return start.map { $0 <= m.today } ?? false
        case 2: return start == m.today
        case 3: return start.map { $0 >= m.weekStart && $0 < next } ?? false
        case 4: return start.map { $0 >= next && $0 < after } ?? false
        case 5: return start == nil
        default: return true
        }
    }

    static func ageMatches(_ which: Int, _ ts: Int64, _ m: ListMoment) -> Bool {
        let age = ListMoment.days(DayFormat.day(Date(timeIntervalSince1970: TimeInterval(ts))), m.today)
        switch which {
        case 1: return age == 0
        case 2: return age == 1
        case 3: return age < 7
        case 4: return age < 30
        default: return true
        }
    }
}

// MARK: changes

extension Edits {
    /// The assignees set to exactly `to`, each change logged like the Mac.
    @discardableResult
    public static func setAssignees(_ data: inout JSON, task: UInt64, to: [UInt64], me: UInt64, ts: Int64) -> Bool {
        guard let t = (data["tasks"]?.array ?? []).first(where: { $0["id"]?.uint == task }) else { return false }
        let now = (t["assignees"]?.array ?? []).compactMap(\.uint)
        var changed = false
        for a in now where !to.contains(a) { changed = toggleAssignee(&data, task: task, member: a, me: me, ts: ts) || changed }
        for a in to where !now.contains(a) { changed = toggleAssignee(&data, task: task, member: a, me: me, ts: ts) || changed }
        return changed
    }

    /// App::move_to_group: a task put in a group takes the group's value.
    @discardableResult
    public static func moveToGroup(_ data: inout JSON, task: UInt64, group g: TaskGroup, by: GroupBy, me: UInt64, ts: Int64, today: Date = Date()) -> Bool {
        guard let t = (data["tasks"]?.array ?? []).first(where: { $0["id"]?.uint == task }) else { return false }
        switch by {
        case .status:
            guard let st = g.status, let list = t["list_id"]?.uint,
                  WorkspaceView.withoutConversations(data).statuses(forList: list).contains(where: { $0.name == st }) else { return false }
            return setStatus(&data, task: task, to: st, me: me, ts: ts, today: today)
        case .priority: return setPriority(&data, task: task, to: g.priority ?? 0, me: me, ts: ts)
        case .assignee: return setAssignees(&data, task: task, to: g.assignee.map { [$0] } ?? [], me: me, ts: ts)
        case .dueDate: return setDue(&data, task: task, to: g.due, me: me, ts: ts, today: today)
        case .tags:
            guard let tag = g.tag else { return false }
            if tag.isEmpty {
                var changed = false
                for old in (t["tags"]?.array ?? []).compactMap(\.string) { changed = removeTag(&data, task: task, tag: old, me: me, ts: ts) || changed }
                return changed
            }
            return addTag(&data, task: task, tag: tag, me: me, ts: ts)
        case .list:
            guard let l = g.list else { return false }
            return moveTasks(&data, ids: [task], to: l, me: me, ts: ts)
        case .none: return false
        }
    }

    /// App::add_from_group: a task added under a group has the group's
    /// value (its status, priority, person, day, tag or list).
    public static func addTask(_ data: inout JSON, in g: TaskGroup, list: UInt64, name: String, me: UInt64, id: UInt64, ts: Int64) {
        addTask(&data, list: g.list ?? list, name: name, assignees: g.assignee.map { [$0] } ?? [], status: g.status, due: g.due, me: me, id: id, ts: ts)
        data.updateItem(at: "tasks", id: id) { j in
            j["priority"] = .int(Int64(g.priority ?? defaultPriority))
            if let tag = g.tag, !tag.isEmpty { j["tags"] = [.string(tag)] }
        }
    }

    /// App::reorder_task: `dragged` goes just before or after `target`
    /// among tasks with the same parent (top-level: those of `lists`), by
    /// handing the moved block the `order` values it already used, kept
    /// strictly increasing.
    @discardableResult
    public static func reorderTask(_ data: inout JSON, dragged: UInt64, target: UInt64, after: Bool, lists: [UInt64]?, ts: Int64) -> Bool {
        guard dragged != target, var tasks = data["tasks"]?.array,
              let d = tasks.first(where: { $0["id"]?.uint == dragged }),
              let tg = tasks.first(where: { $0["id"]?.uint == target }),
              d["parent"]?.uint == tg["parent"]?.uint else { return false }
        let parent = tg["parent"]?.uint
        let lists = parent == nil ? lists : nil
        let seq = tasks.enumerated().compactMap { i, t -> (Int, UInt64, Int64)? in
            guard let id = t["id"]?.uint, t["parent"]?.uint == parent else { return nil }
            if let lists, !lists.contains(t["list_id"]?.uint ?? 0) && id != dragged { return nil }
            return (i, id, t["order"]?.int ?? 0)
        }.sorted { $0.2 != $1.2 ? $0.2 < $1.2 : $0.0 < $1.0 }
        var slots = seq.map(\.2)
        var ids = seq.map(\.1).filter { $0 != dragged }
        guard let ti = ids.firstIndex(of: target) else { return false }
        ids.insert(dragged, at: after ? ti + 1 : ti)
        for i in slots.indices.dropFirst() where slots[i] <= slots[i - 1] { slots[i] = slots[i - 1] + 1 }
        let at = Dictionary(seq.map { ($0.1, $0.0) }, uniquingKeysWith: { a, _ in a })
        var changed = false
        for (id, ord) in zip(ids, slots) {
            guard let i = at[id], tasks[i]["order"]?.int != ord else { continue }
            tasks[i]["order"] = .int(ord)
            tasks[i]["updated"] = .int(ts)
            changed = true
        }
        if changed { data["tasks"] = .array(tasks) }
        return changed
    }

    /// list_keys' Up / Down: the row highlighted next among `order` (rows
    /// as shown). Down with none goes to the first, Up with none to the
    /// last; the ends stay put.
    public static func stepRow<T: Equatable>(_ order: [T], from: T?, down: Bool) -> T? {
        guard !order.isEmpty else { return nil }
        guard let at = from.flatMap({ order.firstIndex(of: $0) }) else { return down ? order.first : order.last }
        return order[down ? min(at + 1, order.count - 1) : max(at - 1, 0)]
    }

    /// What dropping a dragged row did.
    public enum Drop: Equatable, Sendable {
        /// The order or the group's value changed.
        case moved
        /// Dropped in its own group while sorted by something else: the
        /// Mac says "Sort by Manual to drag tasks into your own order".
        case needsManual
        /// Not a place it can go (a subtask under another parent, or onto
        /// itself).
        case refused
    }

    /// App::drop_row: a row dropped on the row `target` (before it, or
    /// after it) of group `g`. Rows with the same parent only; with Sort:
    /// Manual the order changes; a top-level task dropped into another
    /// group takes that group's value. `target` nil is a drop on the
    /// group's header: to the top of the group (Sort: Manual) and its value.
    @discardableResult
    public static func dropTask(_ data: inout JSON, dragged: UInt64, onto target: UInt64?, after: Bool, group g: TaskGroup?, by: GroupBy,
                                manual: Bool, lists: [UInt64]?, me: UInt64, ts: Int64, today: Date = Date()) -> Drop {
        let tasks = data["tasks"]?.array ?? []
        guard let d = tasks.first(where: { $0["id"]?.uint == dragged }) else { return .refused }
        let parent = d["parent"]?.uint
        var reorder: (UInt64, Bool)?
        if let target {
            guard target != dragged, let tg = tasks.first(where: { $0["id"]?.uint == target }),
                  tg["parent"]?.uint == parent else { return .refused }
            reorder = (target, after)
        } else {
            guard parent == nil, let g else { return .refused }
            if let first = g.tasks.first(where: { $0 != dragged }), g.tasks.first != dragged { reorder = (first, false) }
        }
        var changed = false
        if manual, let (t, a) = reorder {
            changed = reorderTask(&data, dragged: dragged, target: t, after: a, lists: lists, ts: ts)
        }
        if parent == nil, by != .none, let g, !g.tasks.contains(dragged) {
            // after the reorder so the new order goes along
            return moveToGroup(&data, task: dragged, group: g, by: by, me: me, ts: ts, today: today) || changed ? .moved : .refused
        }
        if !manual { return .needsManual }
        return changed ? .moved : .refused
    }

    /// Several tasks at once, as the bulk bar's Assignees menu: a member
    /// every one of them has is taken off all; otherwise added to each (in
    /// place of the one they have when a task has a single assignee).
    @discardableResult
    public static func bulkAssignee(_ data: inout JSON, tasks ids: [UInt64], member: UInt64, multiple: Bool, me: UInt64, ts: Int64) -> Bool {
        let all = (data["tasks"]?.array ?? []).filter { ids.contains($0["id"]?.uint ?? 0) }
        let everyone = !all.isEmpty && all.allSatisfy { ($0["assignees"]?.array ?? []).compactMap(\.uint).contains(member) }
        var changed = false
        for t in all {
            guard let id = t["id"]?.uint else { continue }
            let now = (t["assignees"]?.array ?? []).compactMap(\.uint)
            if everyone {
                changed = setAssignees(&data, task: id, to: now.filter { $0 != member }, me: me, ts: ts) || changed
            } else if !multiple {
                changed = setAssignees(&data, task: id, to: [member], me: me, ts: ts) || changed
            } else if !now.contains(member) {
                changed = setAssignees(&data, task: id, to: now + [member], me: me, ts: ts) || changed
            }
        }
        return changed
    }

    /// The bulk bar's Tags menu: the tags ticked are on every task, those
    /// ticked off (that all had) are taken off every task.
    @discardableResult
    public static func bulkTags(_ data: inout JSON, tasks ids: [UInt64], common before: [String], to after: [String], me: UInt64, ts: Int64) -> Bool {
        var changed = false
        for id in ids {
            for g in after { changed = addTag(&data, task: id, tag: g, me: me, ts: ts) || changed }
            for g in before where !after.contains(g) { changed = removeTag(&data, task: id, tag: g, me: me, ts: ts) || changed }
        }
        return changed
    }

    /// The bulk bar's Status menu: tasks whose list has the status take it.
    @discardableResult
    public static func bulkStatus(_ data: inout JSON, tasks ids: [UInt64], to status: String, me: UInt64, ts: Int64, today: Date = Date()) -> Bool {
        let v = WorkspaceView.withoutConversations(data)
        var changed = false
        for t in v.allTasks where ids.contains(t.id) && v.statuses(forList: t.listId).contains(where: { $0.name == status }) {
            changed = setStatus(&data, task: t.id, to: status, me: me, ts: ts, today: today) || changed
        }
        return changed
    }
}
