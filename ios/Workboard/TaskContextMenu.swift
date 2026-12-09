import SwiftUI
import UIKit
import WorkboardKit

// The Mac's task menu (task_menu_items in src/app/parity/context_menus.rs)
// on a long press (or the iPad's right-click) of a table row, a Gantt name
// or bar and a Timeline bar: Open, Copy link, Copy ID, Rename, Favorites,
// Status, Priority, Assignees, Due date, Repeat, Add subtask, Move to...,
// Make subtask of..., Duplicate, Remind me, the timer, Save as template,
// Archive and Delete, each with a line icon. What needs a name, a place
// or a yes is asked by `taskAsks` on the screen.

/// What a task menu row asks before it acts.
enum TaskAsk: Identifiable {
    case rename(TaskView), subtask(TaskView), move(TaskView), parent(TaskView), remind(TaskView), delete(TaskView)

    var id: String {
        switch self {
        case .rename(let t): return "rename\(t.id)"
        case .subtask(let t): return "subtask\(t.id)"
        case .move(let t): return "move\(t.id)"
        case .parent(let t): return "parent\(t.id)"
        case .remind(let t): return "remind\(t.id)"
        case .delete(let t): return "delete\(t.id)"
        }
    }

    var task: TaskView {
        switch self {
        case .rename(let t), .subtask(let t), .move(let t), .parent(let t), .remind(let t), .delete(let t): return t
        }
    }
}

/// A built-in status as the Mac shows it (status_text): "to do", "in
/// progress" and "complete" translated, a team's own as typed.
func statusText(_ name: String) -> String {
    StatusView.builtInNames.contains(name) ? String(localized: String.LocalizationValue(name)) : name
}

struct TaskContextMenu: View {
    @Environment(SyncClient.self) private var client
    @Environment(Nav.self) private var nav
    let task: TaskView
    @Binding var ask: TaskAsk?

    var body: some View {
        let v = client.view
        let t = task
        let can = client.canEdit(task: t)
        // the Mac's "Open" ("Open" alone is already the open-tasks count here)
        Button { nav.path.append(.task(t.id)) } label: { Label("Open task", systemImage: "arrow.up.forward.square") }
        ItemMenuItems(route: .task(t.id))
        Button { UIPasteboard.general.string = "\(t.id)" } label: { Label("Copy ID", systemImage: "number") }
        Divider()
        if can {
            Button { ask = .rename(t) } label: { Label("Rename", systemImage: "pencil") }
        }
        StarButton(key: Favorites.taskKey(t.id))
        if can {
            Divider()
            Menu {
                ForEach(v.statuses(forList: t.listId), id: \.name) { st in
                    Button {
                        client.edit { d, me in Edits.setStatus(&d, task: t.id, to: st.name, me: me, ts: nowTs()) }
                    } label: { CheckedLabel(statusText(st.name).uppercased(), checked: st.name == t.status) }
                }
            } label: { Label("Status", systemImage: "circle.dashed") }
            if v.apps.priorities {
                Menu {
                    ForEach(TaskMenu.priorities, id: \.self) { p in
                        Button {
                            client.edit { d, me in Edits.setPriority(&d, task: t.id, to: p, me: me, ts: nowTs()) }
                        } label: {
                            if t.priority == p {
                                Label(L(p == 0 ? "Clear" : Edits.priorityLabels[p]), systemImage: "checkmark")
                            } else {
                                Label(L(p == 0 ? "Clear" : Edits.priorityLabels[p]), systemImage: p == 0 ? "xmark" : "flag")
                            }
                        }
                    }
                } label: { Label("Priority", systemImage: "flag") }
            }
            Menu {
                ForEach(v.activeMembers) { m in
                    Button {
                        client.edit { d, me in Edits.pickAssignee(&d, task: t.id, member: m.id, multiple: v.apps.multipleAssignees, me: me, ts: nowTs()) }
                    } label: {
                        CheckedLabel(m.id == client.me ? String(localized: "\(m.name) (you)") : m.name, checked: t.assignees.contains(m.id))
                    }
                }
            } label: { Label("Assignees", systemImage: "person") }
            Menu {
                ForEach(TaskMenu.dueChoices(today: dayString()), id: \.label) { c in
                    Button {
                        client.edit { d, me in Edits.setDue(&d, task: t.id, to: c.day, me: me, ts: nowTs()) }
                    } label: {
                        if let day = c.day {
                            // the day it is, under the choice, as the Mac writes it at the right
                            Label { Text(L(c.label)); Text(verbatim: Fmt.due(day)) } icon: { Image(systemName: t.due == day ? "checkmark" : "calendar") }
                        } else {
                            Label(L(c.label), systemImage: "xmark")
                        }
                    }
                }
            } label: { Label("Due date", systemImage: "calendar") }
            Menu {
                ForEach([("", "Never"), ("daily", "Daily"), ("weekly", "Weekly"), ("monthly", "Monthly"), ("yearly", "Yearly")], id: \.0) { rule, label in
                    Button {
                        client.edit { d, me in Edits.setRecur(&d, task: t.id, to: rule.isEmpty ? nil : rule, me: me, ts: nowTs()) }
                    } label: { CheckedLabel(L(label), checked: (t.recur ?? "") == rule) }
                }
            } label: { Label("Repeat", systemImage: "repeat") }
            Divider()
            Button { ask = .subtask(t) } label: { Label("Add subtask", systemImage: "arrow.turn.down.right") }
            Button { ask = .move(t) } label: { Label("Move to...", systemImage: "arrow.right.square") }
            Button { ask = .parent(t) } label: { Label("Make subtask of...", systemImage: "arrow.turn.down.right") }
            if t.parent != nil {
                Button {
                    client.edit { d, me in Edits.setParent(&d, task: t.id, to: nil, me: me, ts: nowTs()) }
                } label: { Label("Make top-level task", systemImage: "arrow.turn.left.up") }
            }
            Button {
                client.edit { d, me in Edits.duplicateTask(&d, task: t.id, me: me, ts: nowTs()) { client.newId() } }
            } label: { Label("Duplicate", systemImage: "plus.square.on.square") }
        }
        Button { ask = .remind(t) } label: { Label("Remind me", systemImage: "alarm") }
        if can {
            let mine = t.timers.contains { $0.member == client.me }
            Button {
                client.edit { d, me in
                    if mine { Edits.stopTimer(&d, task: t.id, me: me, ts: nowTs()) } else { Edits.startTimer(&d, task: t.id, me: me, ts: nowTs()) }
                }
            } label: { Label(mine ? "Stop timer" : "Start timer", systemImage: mine ? "stop.circle" : "play.circle") }
            if client.mayManage {
                Button {
                    let id = client.newId()
                    client.edit { d, _ in Edits.saveTaskAsTemplate(&d, task: t.id, id: id) }
                } label: { Label("Save as template", systemImage: "square.on.square") }
            }
            Divider()
            Button {
                client.edit { d, me in Edits.setArchived(&d, task: t.id, !t.archived, me: me, ts: nowTs()) }
            } label: { Label(t.archived ? "Unarchive" : "Archive", systemImage: t.archived ? "arrow.uturn.backward" : "archivebox") }
        }
        if client.canDelete(task: t) {
            Button(role: .destructive) { ask = .delete(t) } label: { Label("Delete", systemImage: "trash") }
        }
    }
}

extension View {
    /// The questions the task menu's rows ask: a new name, a subtask's
    /// name, the list to move to, the parent, a reminder, and whether to
    /// delete.
    func taskAsks(_ ask: Binding<TaskAsk?>) -> some View {
        modifier(TaskAsks(ask: ask))
    }
}

private struct TaskAsks: ViewModifier {
    @Environment(SyncClient.self) private var client
    @Binding var ask: TaskAsk?
    @State private var text = ""
    /// The last ask, kept while its alert's buttons run (the alert lets
    /// `ask` go as it closes).
    @State private var held: TaskAsk?

    func body(content: Content) -> some View {
        content
            .alert("Rename task", isPresented: shows { if case .rename = $0 { return true }; return false }) {
                TextField("Task name", text: $text).accessibilityIdentifier("menuRenameField")
                Button("Cancel", role: .cancel) {}
                Button("Rename") {
                    guard case .rename(let t) = held else { return }
                    let name = text.trimmed
                    if !name.isEmpty && name != t.name {
                        client.edit { d, me in Edits.rename(&d, task: t.id, to: name, me: me, ts: nowTs()) }
                    }
                }
            }
            .alert("Add subtask", isPresented: shows { if case .subtask = $0 { return true }; return false }) {
                TextField("Task name", text: $text).accessibilityIdentifier("menuSubtaskField")
                Button("Cancel", role: .cancel) {}
                Button("Add") {
                    guard case .subtask(let t) = held else { return }
                    let name = text.trimmed
                    guard !name.isEmpty else { return }
                    client.edit { d, me in Edits.addTask(&d, list: t.listId, name: name, assignees: [], parent: t.id, me: me, id: client.newId(), ts: nowTs()) }
                }
            }
            .sheet(item: Binding(get: { sheetAsk }, set: { if $0 == nil { ask = nil } })) { which in
                switch which {
                case .move(let t):
                    ListPickerSheet(current: t.listId) { list in
                        client.edit { d, me in Edits.moveTasks(&d, ids: [t.id], to: list, me: me, ts: nowTs()) }
                    }
                case .parent(let t):
                    TaskPickerSheet(title: String(localized: "Make subtask of"), tasks: client.view.parentCandidates(for: t.id)) { p in
                        client.edit { d, me in Edits.setParent(&d, task: t.id, to: p, me: me, ts: nowTs()) }
                    }
                default:
                    NewReminderView(task: which.task)
                }
            }
            .confirmationDialog("Delete this task?", isPresented: shows { if case .delete = $0 { return true }; return false }, titleVisibility: .visible) {
                Button("Delete", role: .destructive) {
                    if case .delete(let t) = held { _ = client.trashTask(t.id) }
                }
                .accessibilityIdentifier("menuConfirmDelete")
            } message: {
                Text(ask.map { client.view.subtasks(of: $0.task.id).isEmpty } ?? true
                    ? "It's removed for everyone. You can restore it from Trash in Settings."
                    : "It's removed for everyone, with its subtasks. You can restore it from Trash in Settings.")
            }
            .onChange(of: ask?.id) {
                if ask != nil { held = ask }
                switch ask {
                case .rename(let t): text = t.name
                case .subtask: text = ""
                default: break
                }
            }
    }

    /// The ask while it is one shown as a sheet.
    var sheetAsk: TaskAsk? {
        switch ask {
        case .move, .parent, .remind: return ask
        default: return nil
        }
    }

    /// Up while `ask` is of the kind `is` matches; letting it go clears it.
    func shows(_ kind: @escaping (TaskAsk) -> Bool) -> Binding<Bool> {
        Binding(get: { ask.map(kind) ?? false }, set: { if !$0 { ask = nil } })
    }
}
