// Making the widgets' summary (WidgetSnapshot.swift) from a workspace:
// apart from the summary itself so the Mac's widget extension can compile
// that without the rest of WorkboardKit.

import Foundation

extension WidgetSnapshot {
    /// The summary of `view` for me.
    public static func make(view: WorkspaceView, data: JSON, me: UInt64, workspace: String, inbox: [InboxItem]? = nil, day: String, now: Int64 = nowTs()) -> WidgetSnapshot {
        let horizon = Self.day(after: day, days: 7)
        let key = { (t: TaskView) in (t.due ?? "") + (t.dueTime ?? "99:99") }
        let tasks = view.myTasks(me: me)
            .filter { ($0.due ?? "9999") <= horizon }
            .sorted { (key($0), $0.id) < (key($1), $1.id) }
            .prefix(maxTasks)
            .map { Item(id: $0.id, name: $0.name, due: $0.due ?? day, time: $0.dueTime) }
        let conversations = view.visibleChannels(me: me)
            .map { Conversation(id: $0.id, name: $0.kind == .direct ? view.title(of: $0, me: me) : "# \($0.name)") }
        return WidgetSnapshot(
            workspace: workspace,
            tasks: Array(tasks),
            unread: Notify.badge(data, view: view, me: me, inbox: inbox, now: now),
            conversations: conversations
        )
    }
}
