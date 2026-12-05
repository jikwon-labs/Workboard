// The Table view's columns and sorting, as the Mac app has them (TableCol,
// sort_table and table_view in src/app.rs): #, Name, then Status, Assignee,
// Due date, Priority, Tags, Time tracked, Date created and a column per
// custom field. All but # and Name can be hidden; columns of ClickApps that
// are off take no room. Which columns are hidden is the device's own choice
// (the Mac keeps it in its settings, not in the workspace), under the same
// keys the Mac uses.

import Foundation

public enum TaskTableColumn: Hashable, Sendable, Identifiable {
    case num, name, status, assignee, due, priority, tags, tracked, created
    case field(UInt64)

    public var id: String { key }

    /// The columns that can be hidden, in their order (custom fields follow).
    public static let fixed: [TaskTableColumn] = [.status, .assignee, .due, .priority, .tags, .tracked, .created]

    /// The header's words (a custom field's is its name).
    public var label: String {
        switch self {
        case .num: return "#"
        case .name: return "Name"
        case .status: return "Status"
        case .assignee: return "Assignee"
        case .due: return "Due date"
        case .priority: return "Priority"
        case .tags: return "Tags"
        case .tracked: return "Time tracked"
        case .created: return "Date created"
        case .field: return ""
        }
    }

    /// Its entry among the hidden columns (kept apart from the List's).
    public var key: String {
        if case .field(let id) = self { return "table:field:\(id)" }
        return "table:\(label)"
    }

    /// The next order after the header of `tapped` is tapped: by it, then
    /// the other way round, then none.
    public static func nextSort(_ sort: (column: TaskTableColumn, desc: Bool)?, tapped: TaskTableColumn) -> (column: TaskTableColumn, desc: Bool)? {
        guard let sort, sort.column == tapped else { return (tapped, false) }
        return sort.desc ? nil : (tapped, true)
    }
}

extension WorkspaceView {
    /// The custom fields the table shows columns for (none while the
    /// Custom Fields ClickApp is off), shown or hidden.
    public var tableFields: [CustomFieldView] { apps.customFields ? fields : [] }

    /// The columns that can be shown or hidden here, in order.
    public var tableChoices: [TaskTableColumn] {
        TaskTableColumn.fixed.filter { !appOff($0) } + tableFields.map { .field($0.id) }
    }

    /// The table's columns with `hidden` (their keys) left out.
    public func tableColumns(hidden: Set<String>) -> [TaskTableColumn] {
        [.num, .name] + tableChoices.filter { !hidden.contains($0.key) }
    }

    func appOff(_ c: TaskTableColumn) -> Bool {
        switch c {
        case .priority: return !apps.priorities
        case .tags: return !apps.tags
        case .tracked: return !apps.timeTracking
        default: return false
        }
    }

    /// sort_table: the rows in the order of a column (`desc`: turned
    /// round); empty cells stay at the bottom either way, and rows that are
    /// even keep their order.
    public func sortTable(_ tasks: [TaskView], by col: TaskTableColumn, desc: Bool, now: Int64) -> [TaskView] {
        let numeric = fields.contains { f in
            if case .field(let id) = col { return f.id == id && f.kind == "number" }
            return false
        }
        let keyed = tasks.enumerated().map { (i: $0.offset, task: $0.element, key: tableKey($0.element, col, numeric: numeric, now: now)) }
        return keyed.sorted { l, r in
            let (o, fixed) = SortKey.order(l.key, r.key)
            let d = desc && !fixed ? -o : o
            return d != 0 ? d < 0 : l.i < r.i
        }
        .map(\.task)
    }

    /// What a row is sorted by in `col`: nil for an empty cell.
    func tableKey(_ t: TaskView, _ col: TaskTableColumn, numeric: Bool, now: Int64) -> SortKey? {
        switch col {
        case .num, .created: return .number(Double(t.created))
        case .name: return .text(t.name.lowercased())
        case .status:
            let sts = statuses(forList: t.listId)
            return .number(Double(sts.firstIndex { $0.name == t.status } ?? Int.max))
        case .assignee: return t.assignees.first.flatMap { member($0)?.name.lowercased() }.map(SortKey.text)
        case .due: return t.due.map(SortKey.text)
        case .priority: return t.priority == 0 ? nil : .number(Double(t.priority))
        case .tags: return t.tags.first.map { .text($0.lowercased()) }
        case .tracked: return .number(Double(trackedSecs(t, now: now)))
        case .field(let id):
            guard let v = t.custom[id], !v.isEmpty else { return nil }
            return numeric ? .number(Double(v) ?? 0) : .text(v.lowercased())
        }
    }
}

/// A table cell's value as it sorts.
enum SortKey {
    case number(Double)
    case text(String)

    /// (ordering, whether it stands whatever the direction): empty cells
    /// stay at the bottom.
    static func order(_ a: SortKey?, _ b: SortKey?) -> (Int, Bool) {
        switch (a, b) {
        case (nil, nil): return (0, true)
        case (nil, _): return (1, true)
        case (_, nil): return (-1, true)
        case let (.number(x)?, .number(y)?): return (x < y ? -1 : x > y ? 1 : 0, false)
        case let (.text(x)?, .text(y)?): return (x < y ? -1 : x > y ? 1 : 0, false)
        default: return (0, false)
        }
    }
}
