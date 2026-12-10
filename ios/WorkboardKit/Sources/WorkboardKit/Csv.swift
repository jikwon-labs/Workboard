// Tasks to and from CSV files, with the Mac's columns and rules
// (import_csv, csv_text and parse_csv in src/app/menus.rs):
//
//   name,status,priority,due,assignee,list
//
// Export quotes every field, so names keep their commas, quotes and line
// breaks; import reads the first five columns back (a header row starting
// with "name" is skipped), matching status, priority and the person by name
// without case, and the date as YYYY-MM-DD.

import Foundation

public enum Csv {
    public static let header = "name,status,priority,due,assignee,list"

    /// parse_csv: rows of fields. A quoted field may hold commas, line
    /// breaks and doubled quotes (""); unquoted fields are trimmed, and
    /// anything after a closing quote, before the comma, is dropped.
    public static func parse(_ text: String) -> [[String]] {
        var rows: [[String]] = []
        var row: [String] = []
        var field = ""
        var quoted = false, wasQuoted = false
        func finish() {
            row.append(wasQuoted ? field : field.trimmingCharacters(in: .whitespaces))
            field = ""
            wasQuoted = false
        }
        // by Unicode scalars, so "\r\n" is two characters as in Rust
        var it = Array(text.unicodeScalars)[...]
        // the byte order mark Excel and Numbers put before a UTF-8 file, or
        // it sticks to the header's first field
        if it.first == "\u{FEFF}" { it.removeFirst() }
        while let c = it.popFirst() {
            if quoted {
                if c == "\"" {
                    if it.first == "\"" {
                        it.removeFirst()
                        field.unicodeScalars.append("\"")
                    } else {
                        quoted = false
                    }
                } else {
                    field.unicodeScalars.append(c)
                }
                continue
            }
            switch c {
            case ",":
                finish()
            case "\n":
                finish()
                rows.append(row)
                row = []
            case "\r":
                break
            case "\"" where !wasQuoted && field.trimmingCharacters(in: .whitespaces).isEmpty:
                field = ""
                quoted = true
                wasQuoted = true
            default:
                if !wasQuoted { field.unicodeScalars.append(c) }
            }
        }
        if !field.isEmpty || wasQuoted || !row.isEmpty {
            finish()
            rows.append(row)
        }
        return rows
    }

    /// One field as csv_text writes it: always quoted, quotes doubled.
    public static func quote(_ s: String) -> String { "\"" + s.replacingOccurrences(of: "\"", with: "\"\"") + "\"" }

    /// csv_text: the tasks given, one row each under the header.
    public static func text(_ tasks: [TaskView], view: WorkspaceView) -> String {
        var out = header + "\n"
        for t in tasks {
            let who = t.assignees.first.flatMap { view.member($0)?.name } ?? ""
            let p = Edits.priorityLabels.indices.contains(t.priority) ? Edits.priorityLabels[t.priority] : Edits.priorityLabels[0]
            let row = [t.name, t.status, p, t.due ?? "", who, view.list(t.listId)?.name ?? ""]
            out += row.map(quote).joined(separator: ",") + "\n"
        }
        return out
    }

    /// The tasks of a list as Export to CSV takes them: not archived, in
    /// the list's order, each task followed by its subtasks.
    public static func tasks(inList list: UInt64, view: WorkspaceView) -> [TaskView] {
        let all = view.tasks.filter { $0.listId == list && !$0.archived }.sorted { ($0.order, $0.id) < ($1.order, $1.id) }
        var out: [TaskView] = []
        func add(_ parent: UInt64?) {
            for t in all where t.parent == parent {
                out.append(t)
                add(t.id)
            }
        }
        add(nil)
        // a subtask whose parent is in another list or gone still goes out
        let have = Set(out.map(\.id))
        out += all.filter { !have.contains($0.id) }
        return out
    }

    /// The file name export_csv saves under ("tasks-2026-12-05.csv").
    public static func fileName(today: String) -> String { "tasks-\(today).csv" }

    /// import_csv: a task for each row with a name, into `list`. How many.
    @discardableResult
    public static func importTasks(_ data: inout JSON, text: String, list: UInt64, me: UInt64, ts: Int64, newId: () -> UInt64) -> Int {
        let view = WorkspaceView(data)
        let statuses = view.statuses(forList: list)
        var n = 0
        for (i, cols) in parse(text).enumerated() {
            guard let name = cols.first, !name.isEmpty else { continue }
            if i == 0 && name.caseInsensitiveCompare("name") == .orderedSame { continue }
            let status = cols.count > 1 ? statuses.first { $0.name.caseInsensitiveCompare(cols[1]) == .orderedSame }?.name : nil
            let priority = cols.count > 2 ? Edits.priorityLabels.firstIndex { $0.caseInsensitiveCompare(cols[2]) == .orderedSame } ?? 0 : 0
            let due = cols.count > 3 ? day(cols[3]) : nil
            let who: [UInt64] = cols.count > 4 ? view.members.first { m in
                [m.fullName, m.displayName].contains { !$0.isEmpty && $0.caseInsensitiveCompare(cols[4]) == .orderedSame }
            }.map { [$0.id] } ?? [] : []
            let id = newId()
            Edits.addTask(&data, list: list, name: name, assignees: who, status: status, due: due, me: me, id: id, ts: ts)
            data.updateItem(at: "tasks", id: id) { $0["priority"] = .int(Int64(priority)) }
            n += 1
        }
        return n
    }

    /// YYYY-MM-DD as chrono's "%Y-%m-%d" reads it (a real day), written
    /// back as the Mac saves a date.
    static func day(_ s: String) -> String? {
        let p = s.split(separator: "-", omittingEmptySubsequences: false)
        guard p.count == 3, let y = Int(p[0]), let m = Int(p[1]), let d = Int(p[2]), y > 0 else { return nil }
        var c = DateComponents()
        c.year = y
        c.month = m
        c.day = d
        let cal = Calendar(identifier: .gregorian)
        guard let date = cal.date(from: c) else { return nil }
        let back = cal.dateComponents([.year, .month, .day], from: date)
        guard back.year == y && back.month == m && back.day == d else { return nil }
        return String(format: "%04d-%02d-%02d", y, m, d)
    }
}
