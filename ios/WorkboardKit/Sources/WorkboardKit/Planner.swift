// The Planner (planner in src/app/pages.rs): my open tasks over one week,
// a column a day, and "To schedule" for those without a due date. Dragging a
// task onto a day sets its due date to that day; onto "To schedule" takes the
// date off. Overdue tasks from before the week show on today. The week
// starts on Sunday, or on Monday with the Labs option (Data::week_start).

import Foundation

public enum Planner {
    /// The Labs option "week_monday" (Lab::WeekMonday in src/model.rs).
    public static func mondayWeeks(_ data: JSON) -> Bool {
        (data.at("extra.labs")?.array ?? []).contains { $0.string == "week_monday" }
    }

    /// The first day of the week `day` is in.
    public static func weekStart(_ day: String, monday: Bool) -> String {
        let back = monday ? Days.fromMonday(day) : (Days.fromMonday(day) + 1) % 7
        return Days.add(day, -back)
    }

    public struct Week: Sendable {
        /// The week's first day.
        public let start: String
        /// My tasks without a due date.
        public let toSchedule: [TaskView]
        /// The seven days and each one's tasks, in the order of their due
        /// times (those without a time after).
        public let days: [(day: String, tasks: [TaskView])]
    }

    /// The week from `start`: tasks assigned to `me` that are open and not
    /// archived (or in an archived list), subtasks too.
    public static func week(_ v: WorkspaceView, me: UInt64, start: String, today: String) -> Week {
        let mine = v.tasks.filter { t in
            t.assignees.contains(me) && !v.status(of: t).isClosed && v.list(t.listId) != nil
        }
        let days = (0..<7).map { i -> (day: String, tasks: [TaskView]) in
            let d = Days.add(start, i)
            // overdue tasks from before this week are shown on today's column
            let on = mine.enumerated().filter { _, t in
                t.due == d || (d == today && (t.due.map { $0 < start } ?? false))
            }
            // due_moment: the day and its time, a day without one at its end
            let moment = { (t: TaskView) in t.dueTime.map { "\(t.due ?? "") \($0)" } ?? "\(Days.add(t.due ?? "", 1)) 00:00" }
            let sorted = on.sorted { a, b in
                let (x, y) = (moment(a.element), moment(b.element))
                return x != y ? x < y : a.offset < b.offset
            }
            return (d, sorted.map(\.element))
        }
        return Week(start: start, toSchedule: mine.filter { $0.due == nil }, days: days)
    }
}
