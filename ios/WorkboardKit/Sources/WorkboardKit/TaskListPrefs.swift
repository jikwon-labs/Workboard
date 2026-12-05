// A List view's settings and its condition filter, in the Mac's shapes:
//
//   view settings   listview::ViewPrefs in src/app/listview.rs, kept per
//                   location on this device only (the Mac's
//                   view-settings.json): group_by, sort_by, sort_desc,
//                   show_closed, subtasks_open, hidden_cols and the filter
//                   under filter_rows, filter_join, filter_groups, archived
//   filter          src/filters.rs (FilterRow, FilterGroup, Join) and
//                   src/app/parity/filter_model.rs (matching)
//   saved filters   `extra.saved_filters`, each person's own: never sent to
//                   the team (wb_sync::shareable) and never merged
//
// Keys this app doesn't know pass along untouched.

import Foundation

/// GroupBy in src/app.rs, in the order of the Mac's Group menu.
public enum GroupBy: String, CaseIterable, Sendable {
    case status = "Status", priority = "Priority", assignee = "Assignee", dueDate = "DueDate", tags = "Tags", list = "List", none = "None"

    public var label: String {
        switch self {
        case .status: return "Status"
        case .priority: return "Priority"
        case .assignee: return "Assignee"
        case .dueDate: return "Due date"
        case .tags: return "Tags"
        case .list: return "List"
        case .none: return "None"
        }
    }
}

/// SortBy in src/app.rs, in the order of the Mac's Sort menu.
public enum SortBy: String, CaseIterable, Sendable {
    case manual = "Manual", status = "Status", name = "Name", assignee = "Assignee", priority = "Priority"
    case dueDate = "DueDate", startDate = "StartDate", created = "Created", updated = "Updated", estimate = "Estimate"

    public var label: String {
        switch self {
        case .manual: return "Manual"
        case .status: return "Status"
        case .name: return "Task name"
        case .assignee: return "Assignee"
        case .priority: return "Priority"
        case .dueDate: return "Due date"
        case .startDate: return "Start date"
        case .created: return "Date created"
        case .updated: return "Date updated"
        case .estimate: return "Time estimate"
        }
    }
}

/// FilterField in src/filters.rs.
public enum FilterField: String, CaseIterable, Sendable {
    case status = "Status", priority = "Priority", assignee = "Assignee", dueDate = "DueDate", tags = "Tags"
    case startDate = "StartDate", created = "Created", updated = "Updated", createdBy = "CreatedBy", hasSubtasks = "HasSubtasks"

    public var label: String {
        switch self {
        case .status: return "Status"
        case .priority: return "Priority"
        case .assignee: return "Assignee"
        case .dueDate: return "Due date"
        case .tags: return "Tags"
        case .startDate: return "Start date"
        case .created: return "Date created"
        case .updated: return "Date updated"
        case .createdBy: return "Created by"
        case .hasSubtasks: return "Subtasks"
        }
    }

    /// Fields whose values exclude each other (one pick, not several).
    public var single: Bool {
        switch self {
        case .dueDate, .startDate, .created, .updated, .hasSubtasks: return true
        default: return false
        }
    }

    /// The date choices of a date field, saved as their place ("1", "2",
    /// ...; 0 is Any time and isn't offered), as date_choices! does.
    public var dateChoices: [String]? {
        switch self {
        case .dueDate: return ["Any time", "Overdue", "Today", "This week", "Next week", "No due date"]
        case .startDate: return ["Any time", "Started", "Today", "This week", "Next week", "No start date"]
        case .created, .updated: return ["Any time", "Today", "Yesterday", "Last 7 days", "Last 30 days"]
        default: return nil
        }
    }
}

/// Join in src/filters.rs: all of the conditions, or any of them.
public enum FilterJoin: String, Sendable {
    case and = "And", or = "Or"

    public var flipped: FilterJoin { self == .and ? .or : .and }

    /// Join::combine: the results that count (nil is an unfinished row or
    /// an empty group); with none, everything matches.
    public func combine(_ results: [Bool?]) -> Bool {
        let counted = results.compactMap { $0 }
        if counted.isEmpty { return true }
        return self == .and ? counted.allSatisfy { $0 } : counted.contains(true)
    }

    init(_ j: JSON?) { self = FilterJoin(rawValue: j?.string ?? "") ?? .and }
}

/// One condition (FilterRow): a field, is / is not, and the values picked
/// (any of them matches). The field is kept as written, so one a newer
/// Mac knows comes back unchanged.
public struct FilterRow: Equatable, Sendable {
    public var fieldName: String?
    public var not: Bool
    public var values: [String]

    public init(field: FilterField? = nil, not: Bool = false, values: [String] = []) {
        fieldName = field?.rawValue
        self.not = not
        self.values = values
    }

    public init(_ j: JSON) {
        fieldName = j["field"]?.string
        not = j["not"]?.bool ?? false
        values = (j["values"]?.array ?? []).compactMap(\.string)
    }

    public var field: FilterField? {
        get { fieldName.flatMap(FilterField.init(rawValue:)) }
        set { fieldName = newValue?.rawValue }
    }

    /// A field and at least one value.
    public var active: Bool { field != nil && !values.isEmpty }

    public var json: JSON {
        ["field": fieldName.map(JSON.string) ?? .null, "not": .bool(not), "values": .array(values.map(JSON.string))]
    }
}

/// Rows combined with their own And / Or, standing as one condition.
public struct FilterGroup: Equatable, Sendable {
    public var join: FilterJoin
    public var rows: [FilterRow]

    public init(join: FilterJoin = .and, rows: [FilterRow] = [FilterRow()]) {
        self.join = join
        self.rows = rows
    }

    public init(_ j: JSON) {
        join = FilterJoin(j["join"])
        rows = (j["rows"]?.array ?? []).map(FilterRow.init)
    }

    public var count: Int { rows.filter(\.active).count }

    public var json: JSON {
        var o: [String: JSON] = ["rows": .array(rows.map(\.json))]
        if join == .or { o["join"] = "Or" }
        return .object(o)
    }
}

/// The Filter panel's conditions (TaskFilter, the part that is saved).
public struct TaskFilter: Equatable, Sendable {
    public var rows: [FilterRow] = []
    public var join: FilterJoin = .and
    public var groups: [FilterGroup] = []
    /// Show archived tasks only.
    public var archived = false

    public init() {}

    /// Conditions that count: rows, including those in groups.
    public var conditions: Int { rows.filter(\.active).count + groups.map(\.count).reduce(0, +) }

    /// What the Filter button counts: the conditions and Archived.
    public var count: Int { conditions + (archived ? 1 : 0) }
}

/// The List's view settings for one place, as the Mac keeps them.
public struct ListPrefs: Equatable, Sendable {
    public var groupBy: GroupBy = .status
    public var sortBy: SortBy = .manual
    public var sortDesc = false
    public var showClosed = false
    public var subtasksOpen = false
    /// The columns hidden: built-in ones by name, custom fields as "field:<id>".
    public var hiddenCols: Set<String> = ListColumns.defaultHidden
    public var filter = TaskFilter()
    /// What was read, so keys this app doesn't know are written back.
    var raw: [String: JSON] = [:]

    public init() {}

    public init(_ j: JSON) {
        guard let o = j.object else { return }
        raw = o
        groupBy = GroupBy(rawValue: o["group_by"]?.string ?? "") ?? .status
        sortBy = SortBy(rawValue: o["sort_by"]?.string ?? "") ?? .manual
        sortDesc = o["sort_desc"]?.bool ?? false
        showClosed = o["show_closed"]?.bool ?? false
        subtasksOpen = o["subtasks_open"]?.bool ?? false
        hiddenCols = Set((o["hidden_cols"]?.array ?? []).compactMap(\.string))
        filter.rows = (o["filter_rows"]?.array ?? []).map(FilterRow.init)
        filter.join = FilterJoin(o["filter_join"])
        filter.groups = (o["filter_groups"]?.array ?? []).map(FilterGroup.init)
        filter.archived = o["archived"]?.bool ?? false
    }

    public var json: JSON {
        var o = raw
        o["group_by"] = .string(groupBy.rawValue)
        o["sort_by"] = .string(sortBy.rawValue)
        o["sort_desc"] = .bool(sortDesc)
        o["show_closed"] = .bool(showClosed)
        o["subtasks_open"] = .bool(subtasksOpen)
        // written in name order, as the Mac's BTreeSet
        o["hidden_cols"] = .array(hiddenCols.sorted(by: Sync.utf8Less).map(JSON.string))
        o["filter_rows"] = .array(filter.rows.map(\.json))
        o["filter_join"] = filter.join == .or ? "Or" : nil
        o["filter_groups"] = filter.groups.isEmpty ? nil : .array(filter.groups.map(\.json))
        o["archived"] = .bool(filter.archived)
        return .object(o)
    }

    /// Whether `col` shows (App::col_on).
    public func shows(_ col: String) -> Bool { !hiddenCols.contains(col) }

    public static func == (a: ListPrefs, b: ListPrefs) -> Bool {
        a.groupBy == b.groupBy && a.sortBy == b.sortBy && a.sortDesc == b.sortDesc && a.showClosed == b.showClosed
            && a.subtasksOpen == b.subtasksOpen && a.hiddenCols == b.hiddenCols && a.filter == b.filter
    }
}

// MARK: saved filters

/// A filter kept under a name (SavedFilter in src/filters.rs).
public struct SavedFilter: Identifiable, Equatable, Sendable {
    public let id: UInt64
    public let name: String
    public let join: FilterJoin
    public let rows: [FilterRow]
    public let groups: [FilterGroup]

    init(_ j: JSON) {
        id = j["id"]?.uint ?? 0
        name = j["name"]?.string ?? ""
        join = FilterJoin(j["join"])
        rows = (j["rows"]?.array ?? []).map(FilterRow.init)
        groups = (j["groups"]?.array ?? []).map(FilterGroup.init)
    }

    /// Whether the filter shows exactly this one (SavedFilter::is_shown).
    public func isShown(_ f: TaskFilter) -> Bool { join == f.join && rows == f.rows && groups == f.groups }

    /// Puts its conditions in `f`; Archived stays (SavedFilter::apply_to).
    public func apply(to f: inout TaskFilter) {
        f.join = join
        f.rows = rows
        f.groups = groups
    }
}

public enum SavedFilters {
    /// My saved filters, as kept in this copy (SyncClient.editLocal changes
    /// them: they never go to the team).
    public static func all(_ data: JSON) -> [SavedFilter] {
        (data.at("extra.saved_filters")?.array ?? []).map(SavedFilter.init)
    }

    /// App::save_filter: the conditions under `name`; one with the same
    /// name takes the new conditions. Returns the saved filter's id, or nil
    /// without a name or a condition.
    @discardableResult
    public static func save(_ data: inout JSON, name: String, filter f: TaskFilter, id: UInt64) -> UInt64? {
        let name = name.trimmed
        guard !name.isEmpty, f.conditions > 0 else { return nil }
        var list = data.at("extra.saved_filters")?.array ?? []
        var entry: JSON = ["id": .id(id), "name": .string(name)]
        if let i = list.firstIndex(where: { $0["name"]?.string == name }) {
            entry = list[i]
        }
        entry["join"] = f.join == .or ? "Or" : nil
        entry["rows"] = f.rows.isEmpty ? nil : .array(f.rows.map(\.json))
        entry["groups"] = f.groups.isEmpty ? nil : .array(f.groups.map(\.json))
        if let i = list.firstIndex(where: { $0["name"]?.string == name }) {
            list[i] = entry
        } else {
            list.append(entry)
        }
        data.set("extra.saved_filters", .array(list))
        return entry["id"]?.uint
    }

    @discardableResult
    public static func rename(_ data: inout JSON, id: UInt64, to name: String) -> Bool {
        let name = name.trimmed
        guard !name.isEmpty else { return false }
        var changed = false
        data.updateItem(at: "extra.saved_filters", id: id) { j in
            guard j["name"]?.string != name else { return }
            j["name"] = .string(name)
            changed = true
        }
        return changed
    }

    @discardableResult
    public static func delete(_ data: inout JSON, id: UInt64) -> Bool {
        var list = data.at("extra.saved_filters")?.array ?? []
        let n = list.count
        list.removeAll { $0["id"]?.uint == id }
        guard list.count != n else { return false }
        data.set("extra.saved_filters", .array(list))
        return true
    }
}

// MARK: columns

/// The List's columns (parity::COLUMNS and PROPERTIES in src/app/parity.rs)
/// and what each shows for a task (App::prop_text).
public enum ListColumns {
    public static let builtIn = ["Assignee", "Due date", "Priority", "Status", "Comments", "Date created"]
    public static let properties = [
        "Created by", "Date closed", "Date done", "Date updated", "Start date",
        "Time estimate", "Time tracked", "Tags", "Latest comment", "Subtasks",
    ]
    /// Hidden until someone turns them on (ViewPrefs::new).
    public static let defaultHidden: Set<String> = Set(["Date created"] + properties)

    /// field_col_key: a custom field's column.
    public static func fieldKey(_ id: UInt64) -> String { "field:\(id)" }

    /// prop_width (src/app/parity.rs): an extra property column's width.
    public static func propWidth(_ name: String) -> Double {
        switch name {
        case "Latest comment": return 180
        case "Tags": return 140
        case "Created by": return 120
        default: return 105
        }
    }

    /// FIELD_COL_W: a custom field column's width.
    public static let fieldWidth: Double = 130

    /// A column placed in a row: its key ("Assignee", "Tags", "field:7"),
    /// left edge from the row's left and width.
    public struct Placed: Equatable, Sendable {
        public let key: String
        public let x: Double
        public let width: Double
    }

    /// col_layout_with (src/app/listview/columns.rs): the columns that fit a
    /// row `width` wide, left to right. The built-in columns are taken from
    /// the right (Comments, Status, Priority, Due date, Assignee, Date
    /// created) while the name keeps 220 px, dropping those that do not fit
    /// (least important first); then custom fields and properties while the
    /// name keeps 300 px. `trailing` is the room kept at the right (the
    /// Mac's 40 px for the row's "..." button).
    public static func layout(width: Double, hidden: Set<String>, priorities: Bool, fields: [UInt64], trailing: Double = 40) -> [Placed] {
        let builtins: [(String, Double)] = [
            ("Assignee", 100), ("Due date", 100), ("Priority", 100),
            ("Status", 130), ("Comments", 90), ("Date created", 110),
        ]
        func off(_ name: String) -> Bool { hidden.contains(name) || (name == "Priority" && !priorities) }
        var budget = width - trailing - 220
        var dropped: Set<String> = []
        for (name, w) in builtins where !off(name) {
            if w <= budget {
                budget -= w
            } else {
                budget = -1
                dropped.insert(name)
            }
        }
        var x = width - trailing
        var out: [Placed] = []
        for (name, w) in [("Comments", 90.0), ("Status", 130), ("Priority", 100), ("Due date", 100), ("Assignee", 100), ("Date created", 110)] {
            guard !off(name), !dropped.contains(name) else { continue }
            x -= w
            out.append(Placed(key: name, x: x, width: w))
        }
        let minName = 300.0
        for id in fields {
            let key = fieldKey(id), w = fieldWidth
            if !hidden.contains(key) && x - w >= minName {
                x -= w
                out.append(Placed(key: key, x: x, width: w))
            }
        }
        for p in properties {
            let w = propWidth(p)
            if !hidden.contains(p) && x - w >= minName {
                x -= w
                out.append(Placed(key: p, x: x, width: w))
            }
        }
        return out.sorted { $0.x < $1.x }
    }

    /// What a column shows for a task: the built-in columns besides
    /// Assignee, Due date, Priority and Status (drawn as avatars, a tag, a
    /// flag and a dot), the properties and custom fields.
    public enum Value: Equatable, Sendable {
        case none
        case text(String)
        /// A "YYYY-MM-DD" day, shown in the phone's words.
        case day(String)
    }

    /// App::prop_text (and the Comments and Date created cells).
    public static func value(_ col: String, _ t: TaskView, _ v: WorkspaceView, now: Int64) -> Value {
        let day = { (ts: Int64) -> Value in .day(dayString(Date(timeIntervalSince1970: TimeInterval(ts)))) }
        let text = { (s: String) -> Value in s.isEmpty ? .none : .text(s) }
        switch col {
        case "Comments":
            let n = t.activity.filter(\.comment).count
            return n > 0 ? .text("\(n)") : .none
        case "Date created": return t.created > 0 ? day(t.created) : .none
        case "Created by": return text(t.activity.first.flatMap { v.member($0.author)?.name } ?? "")
        case "Date closed": return t.closedAt.map(day) ?? .none
        case "Date done": return t.doneAt.map(day) ?? .none
        case "Date updated": return day(t.updated)
        case "Start date": return t.start.map(Value.day) ?? .none
        case "Time estimate": return t.estimateMin.map { .text(Edits.fmtEstimate($0)) } ?? .none
        case "Time tracked":
            let s = v.trackedSecs(t, now: now)
            return s > 0 ? .text(Edits.fmtDuration(s)) : .none
        case "Tags": return text(t.tags.joined(separator: ", "))
        case "Latest comment":
            return text(t.activity.last(where: \.comment)?.text.replacingOccurrences(of: "\n", with: " ") ?? "")
        case "Subtasks":
            let n = v.subtasks(of: t.id).count
            return n > 0 ? .text("\(n)") : .none
        default:
            if col.hasPrefix("field:"), let id = UInt64(col.dropFirst(6)) { return text(t.custom[id] ?? "") }
            return .none
        }
    }
}
