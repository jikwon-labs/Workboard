// The Mac's task menu (right click on a table row, a Gantt name or a
// Timeline bar; task_menu_items in src/app/parity/context_menus.rs) where
// it does more than one plain edit: picking a person under Assignees, the
// Due date choices, and Save as template.

import Foundation

public enum TaskMenu {
    /// The Priority submenu's order: Urgent, High, Normal, Low, then Clear.
    public static let priorities = [1, 2, 3, 4, 0]

    /// The Due date submenu: Today, Tomorrow, Next week (the coming
    /// Monday), 2 weeks, and Clear (nil).
    public static func dueChoices(today: String) -> [(label: String, day: String?)] {
        let wd = Days.fromMonday(today)
        return [
            ("Today", today),
            ("Tomorrow", Days.add(today, 1)),
            ("Next week", Days.add(today, 7 - wd)),
            ("2 weeks", Days.add(today, 14)),
            ("Clear", nil),
        ]
    }

    /// The assignees after picking `member` under Assignees (and in the
    /// table's Assignee cell, assignee_menu): someone assigned is taken
    /// off; someone else is added, or with the Multiple Assignees app off
    /// replaces whoever was assigned.
    public static func picked(_ now: [UInt64], member: UInt64, multiple: Bool) -> [UInt64] {
        if now.contains(member) { return now.filter { $0 != member } }
        return multiple ? now + [member] : [member]
    }
}

extension Edits {
    /// Picks `member` under the task menu's Assignees. Logged as the Mac
    /// logs a replaced task (log_changes): "assigned to" for each person
    /// added, then "removed assignee" for each taken off.
    @discardableResult
    public static func pickAssignee(_ data: inout JSON, task: UInt64, member: UInt64, multiple: Bool, me: UInt64, ts: Int64) -> Bool {
        guard let t = (data["tasks"]?.array ?? []).first(where: { $0["id"]?.uint == task }) else { return false }
        let now = (t["assignees"]?.array ?? []).compactMap(\.uint)
        let next = TaskMenu.picked(now, member: member, multiple: multiple)
        var changed = false
        for a in next where !now.contains(a) { changed = toggleAssignee(&data, task: task, member: a, me: me, ts: ts) || changed }
        for a in now where !next.contains(a) { changed = toggleAssignee(&data, task: task, member: a, me: me, ts: ts) || changed }
        return changed
    }

    /// Save as template (task menu): a team template that makes this task,
    /// with its name, description, checklist items, tags and priority, in
    /// the Mac's TaskTemplate shape.
    @discardableResult
    public static func saveTaskAsTemplate(_ data: inout JSON, task: UInt64, id: UInt64) -> Bool {
        guard let t = (data["tasks"]?.array ?? []).first(where: { $0["id"]?.uint == task }) else { return false }
        let name = t["name"]?.string ?? ""
        let checklist = (t["checklist"]?.array ?? []).compactMap { $0["text"]?.string }
        var ts = data.at("extra.templates")?.array ?? []
        ts.append(["id": .id(id), "name": .string(name), "task_name": .string(name), "description": .string(t["description"]?.string ?? ""),
                   "checklist": .array(checklist.map(JSON.string)), "tags": t["tags"] ?? [], "priority": .int(t["priority"]?.int ?? 0)])
        data.set("extra.templates", .array(ts))
        return true
    }
}
