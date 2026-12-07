import SwiftUI
import WorkboardKit

// A list's List view as on the Mac (src/app/listview.rs): grouped by any
// field, sorted, filtered by conditions (and filters saved under a name),
// with the fields each row shows chosen, several tasks changed at once and
// tasks dragged into their own order. The settings are kept per list on
// this phone in the Mac's view settings shape (TaskListPrefs.swift).

/// The view settings of each list, kept on this phone (the Mac keeps its
/// own in view-settings.json: they are personal and not synced).
enum ListPrefsStore {
    static func key(_ list: UInt64) -> String { "listPrefs-\(list)" }

    static func load(_ list: UInt64) -> ListPrefs {
        guard let s = UserDefaults.standard.string(forKey: key(list)), let j = try? JSON(parsing: s) else { return ListPrefs() }
        return ListPrefs(j)
    }

    static func save(_ p: ListPrefs, list: UInt64) {
        UserDefaults.standard.set(p.json.serialized(), forKey: key(list))
    }

    /// For -wbReset: every list back to its List view (ListTasksView's
    /// "listMode-"), grouped by status, sorted by hand, with every Table
    /// column shown. A list left on its Board by an earlier run opened on
    /// the Board again after a reset.
    static func removeAll() {
        let d = UserDefaults.standard
        for k in d.dictionaryRepresentation().keys where k.hasPrefix("listPrefs-") || k.hasPrefix("listMode-") {
            d.removeObject(forKey: k)
        }
        d.removeObject(forKey: "table.hiddenColumns")
    }
}

/// A row of the List: a task under a group (a task with several tags or
/// people is in several groups), or one of its subtasks.
struct ListRow: Identifiable, Hashable {
    let group: String
    let task: UInt64
    let parent: UInt64?
    var id: String { "\(group)|\(task)" }

    static func taskId(_ rowId: String) -> UInt64? { rowId.split(separator: "|").last.flatMap { UInt64($0) } }
}

struct TaskListBody: View {
    @Environment(SyncClient.self) private var client
    @Environment(Nav.self) private var nav
    @Environment(\.navColumn) private var column
    let listId: UInt64
    @State private var prefs = ListPrefs()
    /// The row the arrow keys highlight (the Mac's row focus).
    @State private var keyRow: String?
    /// "Make subtask of..." and "Remind me" from a task's menu.
    @State private var parentPicking: TaskView?
    @State private var reminding: TaskView?
    @State private var loaded = false
    @State private var search = ""
    @State private var meMode = false
    @State private var assignee: UInt64?
    @State private var collapsed: Set<String> = []
    @State private var expanded: Set<UInt64> = []
    @State private var editMode: EditMode = .inactive
    @State private var selection: Set<String> = []
    /// The new task field: under a group (its key), or "" at the top.
    @State private var adding: String?
    @State private var newName = ""
    @FocusState private var newFocused: Bool
    @State private var sheet: ListSheet?
    @State private var bulk = BulkState()
    /// The list's width: columns from listColumnsWidth on.
    @State private var width: CGFloat = 0
    /// Renaming a task from its menu.
    @State private var renaming: TaskView?
    @State private var renameText = ""
    /// The new subtask field under this task (the Mac's "Add subtask").
    @State private var subAdding: UInt64?
    @State private var subName = ""
    @FocusState private var subFocused: Bool
    /// A short note at the bottom ("Sort by Manual to drag...").
    @State private var note: String?
    /// Rows dragged onto other rows and headers (ListRowDrops.swift), and
    /// the place a dragged row is over.
    @State private var drops = ListDrops()
    @State private var dropOver: ListDrops.Spot?

    var editing: Bool { editMode.isEditing }

    var body: some View {
        let v = client.view
        let m = ListMoment(Date(), mondayWeek: ListMoment.mondayWeek(client.data))
        let look = TaskList.Look(search: search, meMode: meMode, assignee: assignee)
        let me = client.me ?? 0
        let tasks = TaskList.shown(v, list: listId, prefs: prefs, look: look, me: me, at: m)
        let groups = TaskList.groups(v, list: listId, tasks: tasks, prefs: prefs, at: m)
        let byId = Dictionary(tasks.map { ($0.id, $0) }, uniquingKeysWith: { a, _ in a })
        let level = client.level(ofList: listId)
        let can = client.canEdit(list: listId)
        let all = v.tasks(inList: listId)
        let top = all.filter { $0.parent == nil }
        let space = v.space(ofList: listId)
        // a row is the list less its inset card and the row's own padding
        let columns: [ListColumns.Placed]? = width >= listColumnsWidth ? ListColumns.placed(width: width - 72, prefs: prefs, v: v) : nil
        // closed tasks the List hides now (the Mac's "Show N closed tasks")
        let hiddenClosed: Int = {
            guard !prefs.showClosed, !prefs.filter.archived else { return 0 }
            var p = prefs
            p.showClosed = true
            return TaskList.shown(v, list: listId, prefs: p, look: look, me: me, at: m).count - tasks.count
        }()
        // the rows as shown, for the arrow keys
        let keyOrder = groups.filter { !collapsed.contains($0.key) }.flatMap { rows(of: $0, byId: byId, v: v) }.map(\.id)
        wireDrops(groups)
        return ScrollViewReader { proxy in List(selection: $selection) {
            CalmTitle(verbatim: v.list(listId)?.name ?? "",
                      detail: space.map { $0.privateOwner != nil ? String(localized: "Personal") : $0.name },
                      level: level,
                      icon: ProgressRing(done: top.isEmpty ? 0 : Double(top.filter { v.status(of: $0).isClosed }.count) / Double(top.count), color: .wbAccent, size: 24))
            if let note = lookNote {
                Section {
                    HStack {
                        Button { sheet = .filter } label: { Label(note, systemImage: "line.3.horizontal.decrease.circle.fill") }
                            .accessibilityIdentifier("filterSummary")
                        Spacer()
                        Button("Clear") { clearLook() }.accessibilityIdentifier("clearFilters")
                    }
                    .font(.system(size: 15, weight: .medium))
                    .buttonStyle(.borderless)
                }
            }
            if let columns, !tasks.isEmpty {
                Section { ListColumnsHeader(columns: columns).listRowBackground(Color.clear) }
            }
            if adding == "" {
                Section {
                    TextField("Task name", text: $newName)
                        .focused($newFocused)
                        .submitLabel(.done)
                        .onSubmit(add)
                        .accessibilityIdentifier("newTaskField")
                }
            }
            ForEach(groups) { g in
                let rows = rows(of: g, byId: byId, v: v)
                Section {
                    if !collapsed.contains(g.key) {
                        ForEach(rows) { r in
                            if let t = byId[r.task] ?? v.allTasks.first(where: { $0.id == r.task }) {
                                ListTaskRow(task: t, subtask: r.parent != nil, prefs: prefs, editing: editing,
                                            subtasks: r.parent == nil ? v.subtasks(of: t.id).filter { byId[$0.id] == nil }.count : 0,
                                            open: prefs.subtasksOpen || expanded.contains(t.id),
                                            columns: columns, can: can, sheet: $sheet) {
                                    if expanded.contains(t.id) { expanded.remove(t.id) } else { expanded.insert(t.id) }
                                } menu: {
                                    taskMenu(t, row: r, groups: groups, v: v, can: can)
                                }
                                .tag(r.id)
                                .swipeActions(edge: .leading) {
                                    if can && !editing {
                                        let closed = v.status(of: t).isClosed
                                        Button(closed ? "Reopen" : "Complete") {
                                            client.edit { d, me in Edits.setDone(&d, task: t.id, done: !closed, me: me, ts: nowTs()) }
                                        }
                                        .tint(closed ? .gray : .green)
                                    }
                                }
                                .contextMenu { if !editing { taskMenu(t, row: r, groups: groups, v: v, can: can) } }
                                .overlay {
                                    if keyRow == r.id && !editing {
                                        RoundedRectangle(cornerRadius: 8).stroke(Color.wbAccent, lineWidth: 1.5).padding(-6)
                                            .accessibilityHidden(true)
                                    }
                                }
                                .modifier(RowDrag(task: t.id, group: g.key, drops: can ? drops : nil,
                                                  targeted: dropOver == .row(group: g.key, task: t.id)))
                                // after the task's last subtask shown
                                if let p = subAdding, r.id == rows.last(where: { $0.task == p || $0.parent == p })?.id,
                                   let t = v.allTasks.first(where: { $0.id == p }) {
                                    TextField("Add subtask", text: $subName)
                                        .focused($subFocused)
                                        .submitLabel(.done)
                                        .onSubmit { addSubtask(t) }
                                        .padding(.leading, 64)
                                        .accessibilityIdentifier("newSubtaskField")
                                }
                            }
                        }
                        if adding == g.key {
                            TextField("Task Name", text: $newName)
                                .focused($newFocused)
                                .submitLabel(.done)
                                .onSubmit { addIn(g) }
                                .accessibilityIdentifier("groupNewTaskField")
                        } else if can && !editing && adding == nil {
                            // the Mac's "+ Add task" row under each group
                            Button { groupAction(.add, g, groups) } label: {
                                Label("Add task", systemImage: "plus")
                                    .font(.system(size: 15))
                                    .foregroundStyle(Color.secondary)
                            }
                            .buttonStyle(.plain)
                            .accessibilityIdentifier("addTaskIn-\(g.key)")
                        }
                    }
                } header: {
                    GroupHeader(listId: listId, group: g, title: groupTitle(g, v), collapsed: collapsed.contains(g.key), canAdd: can,
                                drops: can && prefs.groupBy != .none ? drops : nil, targeted: dropOver == .header(g.key)) { action in
                        groupAction(action, g, groups)
                    }
                }
            }
            if hiddenClosed > 0 || (prefs.showClosed && !all.filter({ v.status(of: $0).isClosed }).isEmpty) {
                if !(tasks.isEmpty && hiddenClosed > 0) {
                    Section {
                        Button(prefs.showClosed ? String(localized: "Hide completed tasks") : String(localized: "Show \(hiddenClosed) completed")) {
                            withAnimation { prefs.showClosed.toggle() }
                        }
                        .font(.system(size: 15, weight: .medium))
                        .foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity)
                        .accessibilityIdentifier("showCompleted")
                    }
                }
            }
            if tasks.isEmpty && adding == nil {
                emptyState(hiddenClosed: hiddenClosed, v: v, m: m, look: look)
                    .listRowBackground(Color.clear)
            }
        }
        .calmList()
        .background { arrowKeys(keyOrder, proxy: proxy) }
        }
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
        .environment(\.editMode, $editMode)
        .searchable(text: $search, prompt: Text("Search tasks..."))
        .floatingAdd("New task", id: "addTaskButton", allowed: level >= .edit && !editing) {
            if adding == "" { add() } else {
                adding = ""
                newFocused = true
            }
        }
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                if adding != nil {
                    Button("Add") { if let g = groups.first(where: { $0.key == adding }) { addIn(g) } else { add() } }
                        .disabled(newName.isBlank)
                        .accessibilityIdentifier("addTaskDone")
                } else if editing {
                    Button("Done") { endSelecting() }.accessibilityIdentifier("selectDone")
                } else {
                    optionsMenu(v)
                }
            }
            if editing {
                ToolbarItemGroup(placement: .bottomBar) {
                    let shownRows = groups.filter { !collapsed.contains($0.key) }.flatMap { rows(of: $0, byId: byId, v: v) }.map(\.id)
                    let allPicked = !shownRows.isEmpty && Set(shownRows).isSubset(of: selection)
                    Button(allPicked ? String(localized: "Deselect all") : String(localized: "Select all")) {
                        selection = allPicked ? [] : Set(shownRows)
                    }
                    .keyboardShortcut("a", modifiers: .command)
                    .accessibilityIdentifier("selectAll")
                    Spacer()
                    let n = pickedIds.count
                    Text(n == 1 ? String(localized: "1 task selected") : String(localized: "\(n) tasks selected"))
                        .font(.subheadline.weight(.semibold))
                        .accessibilityIdentifier("selectedCount")
                    Spacer()
                    Menu {
                        if can { BulkMenuItems(ids: pickedIds, state: $bulk, sheet: $sheet) }
                    } label: {
                        Label("Actions", systemImage: "ellipsis.circle")
                    }
                    .disabled(pickedIds.isEmpty || !can)
                    .accessibilityIdentifier("bulkActions")
                }
            }
        }
        .bulkSheets(state: $bulk, sheet: $sheet, prefs: $prefs, meMode: $meMode, assignee: $assignee, listId: listId) { endSelecting() }
        .overlay(alignment: .bottom) { UndoDeleteBar(state: $bulk) }
        .overlay(alignment: .bottom) {
            if let note {
                Text(note)
                    .font(.footnote)
                    .padding(.horizontal, 14)
                    .padding(.vertical, 10)
                    .background(.regularMaterial, in: Capsule())
                    .padding(.bottom, 96)
                    .padding(.horizontal, 20)
                    .onTapGesture { self.note = nil }
                    .accessibilityIdentifier("listNote")
                    .task(id: note) {
                        try? await Task.sleep(nanoseconds: 3_000_000_000)
                        if self.note == note { self.note = nil }
                    }
            }
        }
        .sheet(item: $parentPicking) { t in
            TaskPickerSheet(title: String(localized: "Make subtask of"), tasks: client.view.parentCandidates(for: t.id)) { p in
                client.edit { d, me in Edits.setParent(&d, task: t.id, to: p, me: me, ts: nowTs()) }
            }
        }
        .sheet(item: $reminding) { t in NewReminderView(task: t) }
        .alert("Rename", isPresented: Binding(get: { renaming != nil }, set: { if !$0 { renaming = nil } })) {
            TextField("Task name", text: $renameText).accessibilityIdentifier("renameTaskField")
            Button("Cancel", role: .cancel) { renaming = nil }
            Button("Save") {
                if let t = renaming, !renameText.isBlank {
                    client.edit { d, me in Edits.rename(&d, task: t.id, to: renameText.trimmed, me: me, ts: nowTs()) }
                }
                renaming = nil
            }
        }
        .background {
            // Delete deletes the selection after asking, as the Mac's List
            if editing && can && !pickedIds.isEmpty && client.view.allTasks.filter({ pickedIds.contains($0.id) }).allSatisfy({ client.canDelete(task: $0) }) {
                Button("Delete") {
                    bulk.deleting = pickedIds
                    bulk.confirmDelete = true
                }
                .keyboardShortcut(.delete, modifiers: [])
                .hidden()
            }
        }
        .onAppear {
            guard !loaded else { return }
            prefs = ListPrefsStore.load(listId)
            loaded = true
        }
        .onChange(of: prefs) { if loaded { ListPrefsStore.save(prefs, list: listId) } }
        .onChange(of: client.view.allTasks.count) { selection = selection.filter { id in ListRow.taskId(id).map { tid in client.view.allTasks.contains { $0.id == tid } } ?? false } }
    }

    /// The tasks picked, each once.
    var pickedIds: [UInt64] {
        var seen = Set<UInt64>()
        return selection.compactMap(ListRow.taskId).filter { seen.insert($0).inserted }.sorted()
    }

    /// What the filter shows now, when it isn't everything ("Filter · 2").
    var lookNote: String? {
        let n = prefs.filter.count + (meMode ? 1 : 0) + (assignee == nil ? 0 : 1)
        return n > 0 ? String(localized: "Filter · \(n)") : nil
    }

    func clearLook() {
        prefs.filter = TaskFilter()
        meMode = false
        assignee = nil
    }

    func endSelecting() {
        withAnimation { editMode = .inactive }
        selection = []
    }

    /// A group's rows: its tasks and, under each, its subtasks when shown
    /// (a subtask that is a row of its own here isn't shown twice).
    func rows(of g: TaskGroup, byId: [UInt64: TaskView], v: WorkspaceView) -> [ListRow] {
        var out: [ListRow] = []
        for id in g.tasks {
            out.append(ListRow(group: g.key, task: id, parent: nil))
            if prefs.subtasksOpen || expanded.contains(id) {
                for s in v.subtasks(of: id) where byId[s.id] == nil {
                    out.append(ListRow(group: g.key, task: s.id, parent: id))
                }
            }
        }
        return out
    }

    /// The list's rules for a dragged row, as App::drop_row: over a row of
    /// a group (dropped before or after it) or a group's header (to the top
    /// of the group). It may drop where Edits.dropTask would take it.
    func wireDrops(_ groups: [TaskGroup]) {
        func place(_ s: ListDrops.Spot) -> (UInt64?, TaskGroup)? {
            switch s {
            case .row(let key, let task): return groups.first { $0.key == key }.map { (task, $0) }
            case .header(let key): return groups.first { $0.key == key }.map { (nil, $0) }
            }
        }
        let (by, manual, list) = (prefs.groupBy, prefs.sortBy == .manual, listId)
        drops.allows = { [client] task, spot, after in
            guard let (target, g) = place(spot), var d = client.data else { return false }
            return Edits.dropTask(&d, dragged: task, onto: target, after: after, group: g, by: by, manual: manual,
                                  lists: [list], me: client.me ?? 0, ts: nowTs()) != .refused
        }
        drops.perform = { task, spot, after in
            guard let (target, g) = place(spot) else { return }
            drop(task, onto: target, in: g, after: after)
        }
        drops.over = { dropOver = $0 }
    }

    /// A task row dropped on a row of group `g` (before or after it), or on
    /// the group's header (`target` nil), as App::drop_row: a new place with
    /// Sort: Manual, and the group's value when it comes from another group.
    func drop(_ id: UInt64, onto target: UInt64?, in g: TaskGroup, after: Bool) {
        var out = Edits.Drop.refused
        client.edit { d, me in
            out = Edits.dropTask(&d, dragged: id, onto: target, after: after, group: g, by: prefs.groupBy,
                                 manual: prefs.sortBy == .manual, lists: [listId], me: me, ts: nowTs())
        }
        if out == .needsManual { note = String(localized: "Sort by Manual to drag tasks into your own order") }
    }

    /// A task's menu (long press, or "..." on a wide row): the Mac's task
    /// menu and bulk actions for this one task.
    @ViewBuilder func taskMenu(_ t: TaskView, row r: ListRow, groups: [TaskGroup], v: WorkspaceView, can: Bool) -> some View {
        ItemMenuItems(route: .task(t.id))
        Button { UIPasteboard.general.string = "\(t.id)" } label: { Label("Copy ID", systemImage: "number") }
        Button {
            selection = [r.id]
            withAnimation { editMode = .active }
        } label: { Label("Select", systemImage: "checkmark.circle") }
        if can {
            Section {
                Button {
                    renameText = t.name
                    renaming = t
                } label: { Label("Rename", systemImage: "pencil") }
                if t.parent == nil {
                    Button {
                        expanded.insert(t.id)
                        subName = ""
                        subAdding = t.id
                        subFocused = true
                    } label: { Label("Add subtask", systemImage: "arrow.turn.down.right") }
                } else {
                    Button {
                        client.edit { d, me in Edits.setParent(&d, task: t.id, to: nil, me: me, ts: nowTs()) }
                    } label: { Label("Make top-level task", systemImage: "arrow.turn.left.up") }
                }
                Button { parentPicking = t } label: { Label("Make subtask of...", systemImage: "arrow.turn.down.right") }
                let mine = t.timers.contains { $0.member == client.me }
                Button {
                    client.edit { d, me in
                        if mine { Edits.stopTimer(&d, task: t.id, me: me, ts: nowTs()) } else { Edits.startTimer(&d, task: t.id, me: me, ts: nowTs()) }
                    }
                } label: { Label(mine ? "Stop timer" : "Start timer", systemImage: mine ? "stop.circle" : "play.circle") }
                if prefs.groupBy != .none && r.parent == nil && groups.count > 1 {
                    Menu {
                        ForEach(groups.filter { !$0.tasks.contains(t.id) }) { other in
                            Button(groupTitle(other, v)) {
                                client.edit { d, me in Edits.moveToGroup(&d, task: t.id, group: other, by: prefs.groupBy, me: me, ts: nowTs()) }
                            }
                        }
                    } label: { Label("Move to group", systemImage: "rectangle.stack") }
                }
            }
            Section { BulkMenuItems(ids: [t.id], state: $bulk, sheet: $sheet) }
        }
        Section {
            Button { reminding = t } label: { Label("Remind me", systemImage: "alarm") }
            if client.canEdit && client.mayManage {
                Button {
                    let id = client.newId()
                    if client.edit({ d, _ in Edits.saveTaskAsTemplate(&d, task: t.id, id: id) }) {
                        note = String(localized: "Saved as a template")
                    }
                } label: { Label("Save as template", systemImage: "square.on.square") }
            }
        }
    }

    /// The Mac List's keys (list_keys) with a hardware keyboard while no
    /// text box has it: Up / Down move a highlight over the rows shown,
    /// Return opens the highlighted task.
    @ViewBuilder func arrowKeys(_ order: [String], proxy: ScrollViewProxy) -> some View {
        if !KeyFocus.shared.typing && !editing && !order.isEmpty {
            ZStack {
                ForEach([true, false], id: \.self) { down in
                    Button(down ? "Next task" : "Previous task") {
                        keyRow = Edits.stepRow(order, from: keyRow, down: down)
                        if let k = keyRow { withAnimation { proxy.scrollTo(k) } }
                    }
                    .keyboardShortcut(down ? .downArrow : .upArrow, modifiers: [])
                }
                if let k = keyRow, order.contains(k), let id = ListRow.taskId(k) {
                    Button("Open") { nav.push(.task(id), from: column) }
                        .keyboardShortcut(.return, modifiers: [])
                }
            }
            .frame(width: 0, height: 0)
            .opacity(0)
            .accessibilityHidden(true)
        }
    }

    /// Like the Mac's "Add subtask" from a row: under it, in its list; the
    /// field stays for the next one.
    func addSubtask(_ t: TaskView) {
        let n = subName.trimmed
        guard !n.isEmpty else { subAdding = nil; return }
        if client.edit({ d, me in Edits.addTask(&d, list: t.listId, name: n, assignees: [], parent: t.id, me: me, id: client.newId(), ts: nowTs()) }) {
            subName = ""
            subFocused = true
        }
    }

    func groupTitle(_ g: TaskGroup, _ v: WorkspaceView) -> String {
        switch g.label {
        case .status(let s), .member(let s), .tag(let s), .list(let s): return s
        case .priority(let p): return p == 0 ? String(localized: "No priority") : String(localized: String.LocalizationValue(Edits.priorityLabels[p]))
        case .unassigned: return String(localized: "Unassigned")
        case .overdue: return String(localized: "Overdue")
        case .today: return String(localized: "Today")
        case .tomorrow: return String(localized: "Tomorrow")
        case .weekday(let day): return DayFormat.date(fromDay: day)?.formatted(.dateTime.weekday(.wide)) ?? day
        case .future: return String(localized: "Future")
        case .noDueDate: return String(localized: "No due date")
        case .done: return String(localized: "Done")
        case .noTags: return String(localized: "No tags")
        case .all: return String(localized: "All tasks")
        }
    }

    func groupAction(_ a: GroupHeader.Action, _ g: TaskGroup, _ groups: [TaskGroup]) {
        switch a {
        case .toggle:
            withAnimation { if collapsed.contains(g.key) { collapsed.remove(g.key) } else { collapsed.insert(g.key) } }
        case .collapseAll: withAnimation { collapsed = Set(groups.map(\.key)) }
        case .expandAll: withAnimation { collapsed = [] }
        case .selectAll:
            selection.formUnion(g.tasks.map { ListRow(group: g.key, task: $0, parent: nil).id })
            collapsed.remove(g.key)
            withAnimation { editMode = .active }
        case .add:
            collapsed.remove(g.key)
            adding = g.key
            newName = ""
            newFocused = true
        }
    }

    @ViewBuilder func emptyState(hiddenClosed: Int, v: WorkspaceView, m: ListMoment, look: TaskList.Look) -> some View {
        // archived ones are hidden too: say how many
        let archived: Int = {
            guard hiddenClosed == 0, !prefs.filter.archived else { return 0 }
            var p = prefs
            p.filter.archived = true
            return TaskList.shown(v, list: listId, prefs: p, look: look, me: client.me ?? 0, at: m).count
        }()
        if hiddenClosed > 0 {
            VStack(spacing: 12) {
                Text(hiddenClosed == 1 ? String(localized: "All tasks here are done") : String(localized: "All \(hiddenClosed) tasks here are done"))
                    .font(.headline).foregroundStyle(.secondary)
                Button(hiddenClosed == 1 ? String(localized: "Show 1 closed task") : String(localized: "Show \(hiddenClosed) closed tasks")) {
                    prefs.showClosed = true
                }
                .buttonStyle(.bordered)
                .accessibilityIdentifier("showClosedTasks")
            }
            .frame(maxWidth: .infinity)
            .padding(.vertical, 24)
        } else if archived > 0 && lookNote == nil {
            VStack(spacing: 12) {
                Text(archived == 1 ? String(localized: "The 1 task here is archived") : String(localized: "All \(archived) tasks here are archived"))
                    .font(.headline).foregroundStyle(.secondary)
                Button("Show archived tasks") { prefs.filter.archived = true }
                    .buttonStyle(.bordered)
                    .accessibilityIdentifier("showArchivedTasks")
            }
            .frame(maxWidth: .infinity)
            .padding(.vertical, 24)
        } else if lookNote != nil || !search.isEmpty {
            EmptyNote(title: "No matching tasks", systemImage: "line.3.horizontal.decrease.circle")
        } else {
            EmptyNote(title: "No tasks yet", systemImage: "checklist")
        }
    }

    /// The view settings menu at the top right.
    func optionsMenu(_ v: WorkspaceView) -> some View {
        Menu {
            Button { withAnimation { editMode = .active } } label: { Label("Select tasks", systemImage: "checkmark.circle") }
                .accessibilityIdentifier("selectTasks")
            // Dividers rather than Sections: iOS 27 drops the accessibility
            // identifiers of the rows inside a menu's Section
            Divider()
            Menu {
                Picker("Group", selection: $prefs.groupBy) {
                    ForEach(GroupBy.allCases, id: \.self) { g in Label(L(g.label), systemImage: groupIcon(g)).tag(g) }
                }
            } label: {
                Label { Text("Group: \(String(localized: String.LocalizationValue(prefs.groupBy.label)))") } icon: { Image(systemName: "square.stack.3d.up") }
            }
            .accessibilityIdentifier("groupMenu")
            Menu {
                Picker("Sort", selection: $prefs.sortBy) {
                    ForEach(SortBy.allCases, id: \.self) { s in Label(L(s.label), systemImage: sortIcon(s)).tag(s) }
                }
                if prefs.sortBy != .manual {
                    Picker("Order", selection: $prefs.sortDesc) {
                        Label("Ascending", systemImage: "arrow.up").tag(false)
                        Label("Descending", systemImage: "arrow.down").tag(true)
                    }
                }
            } label: {
                Label { Text("Sort: \(String(localized: String.LocalizationValue(prefs.sortBy.label)))") } icon: { Image(systemName: "arrow.up.arrow.down") }
            }
            .accessibilityIdentifier("sortMenu")
            Button { sheet = .filter } label: {
                Label(lookNote ?? String(localized: "Filter"), systemImage: "line.3.horizontal.decrease.circle")
            }
            .accessibilityIdentifier("filterButton")
            Button { sheet = .fields } label: { Label("Fields", systemImage: "list.bullet.rectangle") }
                .accessibilityIdentifier("fieldsButton")
            Divider()
            Toggle(isOn: $prefs.showClosed) { Label("Show closed tasks", systemImage: "checkmark.circle") }
                .accessibilityIdentifier("showClosedToggle")
            Toggle(isOn: $prefs.subtasksOpen) { Label("Show all subtasks", systemImage: "arrow.turn.down.right") }
                .accessibilityIdentifier("subtasksToggle")
        } label: {
            Image(systemName: lookNote == nil ? "line.3.horizontal.decrease.circle" : "line.3.horizontal.decrease.circle.fill")
        }
        .accessibilityLabel("View options")
        .accessibilityIdentifier("listOptions")
    }

    func groupIcon(_ g: GroupBy) -> String {
        switch g {
        case .status: return "circle.dashed"
        case .priority: return "flag"
        case .assignee: return "person"
        case .dueDate: return "calendar"
        case .tags: return "tag"
        case .list: return "list.bullet"
        case .none: return "xmark"
        }
    }

    func sortIcon(_ s: SortBy) -> String {
        switch s {
        case .manual: return "hand.draw"
        case .status: return "circle.dashed"
        case .name: return "textformat"
        case .assignee: return "person"
        case .priority: return "flag"
        case .dueDate: return "calendar"
        case .startDate: return "play"
        case .created: return "clock"
        case .updated: return "arrow.clockwise"
        case .estimate: return "hourglass"
        }
    }

    func add() {
        let name = newName.trimmed
        guard !name.isEmpty else { adding = nil; return }
        let ok = client.edit { d, me in
            Edits.addTask(&d, list: listId, name: name, assignees: [me], me: me, id: client.newId(), ts: nowTs())
        }
        if ok {
            newName = ""
            adding = nil
        }
    }

    /// "+ Add task" under a group: the task has the group's value, and the
    /// field stays for the next one.
    func addIn(_ g: TaskGroup) {
        let name = newName.trimmed
        guard !name.isEmpty else { adding = nil; return }
        if client.edit({ d, me in Edits.addTask(&d, in: g, list: listId, name: name, me: me, id: client.newId(), ts: nowTs()) }) {
            newName = ""
            newFocused = true
        }
    }
}

/// A group's title, its count, and its menu.
struct GroupHeader: View {
    enum Action { case toggle, collapseAll, expandAll, selectAll, add }
    @Environment(SyncClient.self) private var client
    let listId: UInt64
    let group: TaskGroup
    let title: String
    let collapsed: Bool
    let canAdd: Bool
    /// Tasks dragged onto the header go into this group (nil: no drops).
    var drops: ListDrops?
    /// A dragged task is over it.
    var targeted = false
    let act: (Action) -> Void

    var body: some View {
        if let drops {
            header
                .padding(.vertical, 2)
                .background(targeted ? Color.wbAccent.opacity(0.14) : .clear, in: RoundedRectangle(cornerRadius: 8))
                .background { DropMarker(spot: .header(group.key), drops: drops) }
        } else {
            header
        }
    }

    var header: some View {
        HStack(spacing: 6) {
            Button { act(.toggle) } label: {
                HStack(spacing: 6) {
                    Image(systemName: "chevron.right")
                        .font(.system(size: 11, weight: .bold))
                        .rotationEffect(.degrees(collapsed ? 0 : 90))
                        .foregroundStyle(.tertiary)
                        .frame(width: 12)
                    mark
                    CalmHeader(verbatim: title).lineLimit(1)
                    Text("\(group.tasks.count)").font(.system(size: 13)).foregroundStyle(.tertiary)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(Text(verbatim: "\(title), \(group.tasks.count)"))
            .accessibilityHint(collapsed ? Text("Expand group") : Text("Collapse group"))
            .accessibilityIdentifier("group-\(group.key)")
            Spacer(minLength: 8)
            Menu {
                Button { act(.toggle) } label: {
                    collapsed ? Label("Expand group", systemImage: "chevron.down") : Label("Collapse group", systemImage: "chevron.right")
                }
                Button { act(.collapseAll) } label: { Label("Collapse all groups", systemImage: "rectangle.compress.vertical") }
                Button { act(.expandAll) } label: { Label("Expand all groups", systemImage: "rectangle.expand.vertical") }
                Section {
                    Button { act(.selectAll) } label: { Label("Select all in group", systemImage: "checkmark.circle") }
                    if canAdd {
                        Button { act(.add) } label: { Label("Add task", systemImage: "plus") }
                            .accessibilityIdentifier("groupAdd-\(group.key)")
                    }
                }
            } label: {
                Image(systemName: "ellipsis")
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(.secondary)
                    .frame(width: 32, height: 24)
                    .contentShape(Rectangle())
            }
            .accessibilityLabel(Text("Group options \(title)"))
            .accessibilityIdentifier("groupMenu-\(group.key)")
        }
    }

    @ViewBuilder var mark: some View {
        switch group.label {
        case .status(let name):
            if let st = client.view.statuses(forList: listId).first(where: { $0.name == name }) { StatusDot(status: st, size: 9) }
        case .member:
            if let id = group.assignee { Avatar(member: client.view.member(id), size: 16) }
        default:
            Circle().fill(group.color.map { Color(rgb: $0) } ?? Color(.tertiaryLabel)).frame(width: 8, height: 8)
        }
    }
}

/// A task in the List: tick box, name with its tags and checklist count,
/// and the fields chosen: in columns where the width allows (`columns`),
/// otherwise in a line under the name. A count of its subtasks opens them.
struct ListTaskRow<Menu: View>: View {
    @Environment(SyncClient.self) private var client
    let task: TaskView
    let subtask: Bool
    let prefs: ListPrefs
    let editing: Bool
    /// Subtasks to open under it (0: none, or it is a subtask).
    let subtasks: Int
    let open: Bool
    /// The columns of a wide list, nil on a narrow one.
    let columns: [ListColumns.Placed]?
    let can: Bool
    @Binding var sheet: ListSheet?
    let toggle: () -> Void
    @ViewBuilder let menu: () -> Menu

    var body: some View {
        let v = client.view
        let st = v.status(of: task)
        let closed = st.isClosed
        if let columns {
            HStack(spacing: 0) {
                HStack(spacing: 10) {
                    lead
                    VStack(alignment: .leading, spacing: 2) {
                        HStack(spacing: 6) {
                            // the name first; its tags in what is left (the
                            // first ones, then "+N"), as the Mac's row
                            name(closed).layoutPriority(1)
                                // the row's button (the link behind the row opens it)
                                .accessibilityAddTraits(.isButton)
                                .accessibilityIdentifier("task-\(task.id)")
                            if hasChips(v) {
                                ViewThatFits(in: .horizontal) {
                                    chips(v, max: 3)
                                    chips(v, max: 2)
                                    chips(v, max: 1)
                                    chips(v, max: 0)
                                }
                            }
                            checklist
                            subtaskButton
                        }
                        // fields chosen that did not fit a column
                        if let meta = meta(v, st, except: Set(columns.map(\.key))) {
                            Text(meta).font(.system(size: 12)).foregroundStyle(.secondary).lineLimit(1)
                        }
                    }
                    Spacer(minLength: 8)
                }
                ForEach(columns, id: \.key) { c in
                    ListCell(key: c.key, task: task, can: can && !editing, sheet: $sheet)
                        .frame(width: CGFloat(c.width), alignment: .leading)
                }
                SwiftUI.Menu { menu() } label: {
                    Image(systemName: "ellipsis")
                        .font(.system(size: 13, weight: .semibold))
                        .foregroundStyle(.secondary)
                        .frame(width: listRowMenuWidth, height: 32)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.borderless)
                .accessibilityLabel(Text("Task options \(task.name)"))
                .accessibilityIdentifier("taskMenu-\(task.id)")
            }
            .padding(.vertical, compact ? 0 : 6)
            .background { NavigationLink(value: Nav.Route.task(task.id)) { EmptyView() }.opacity(0) }
            // the cells keep their own identifiers: iOS 27 puts a row's
            // identifier on every control in it (the name has it instead)
            .accessibilityElement(children: .contain)
            .alignmentGuide(.listRowSeparatorLeading) { d in d[.leading] + (subtask ? 64 : 40) }
            .listRowInsets(compact ? EdgeInsets(top: 3, leading: 16, bottom: 3, trailing: 16) : nil)
        } else {
            HStack(spacing: 10) {
                lead
                NavigationLink(value: Nav.Route.task(task.id)) {
                    HStack(spacing: 8) {
                        VStack(alignment: .leading, spacing: 2) {
                            name(closed)
                            let meta = meta(v, st, except: [])
                            if meta != nil || hasChips(v) || !task.checklist.isEmpty {
                                HStack(spacing: 6) {
                                    chips(v, max: 2)
                                    checklist
                                    if let meta { Text(meta).font(.system(size: 13)).foregroundStyle(.secondary).lineLimit(1) }
                                }
                            }
                        }
                        Spacer(minLength: 0)
                        if prefs.shows("Priority") && v.apps.priorities && (task.priority == 1 || task.priority == 2) {
                            Image(systemName: "flag.fill")
                                .font(.caption)
                                .foregroundStyle(task.priority == 1 ? .red : .orange)
                                .accessibilityLabel(task.priority == 1 ? "Urgent" : "High")
                        }
                        if prefs.shows("Due date") && !closed, let tag = DueTag(task, style: .full) { TagChip(tag: tag) }
                        if prefs.shows("Assignee") && !task.assignees.isEmpty {
                            HStack(spacing: -6) {
                                ForEach(task.assignees.prefix(3), id: \.self) { id in
                                    Avatar(member: v.member(id), size: 22)
                                        .overlay(Circle().stroke(Calm.card, lineWidth: 1.5))
                                }
                            }
                        }
                        subtaskButton
                    }
                    .padding(.vertical, compact ? 0 : 4)
                }
                .accessibilityIdentifier("task-\(task.id)")
            }
            .alignmentGuide(.listRowSeparatorLeading) { d in d[.leading] + (subtask ? 64 : 40) }
            .listRowInsets(compact ? EdgeInsets(top: 3, leading: 16, bottom: 3, trailing: 16) : nil)
        }
    }

    @ViewBuilder var lead: some View {
        if subtask { Color.clear.frame(width: 14) }
        if !editing { TaskCheck(task: task) }
    }

    /// Labs > Compact list rows (Mac row height 30 instead of 36), read
    /// once per change in the view rather than from the copy in every row.
    var compact: Bool { client.view.compactRows }

    func name(_ closed: Bool) -> some View {
        Text(task.name)
            .font(.system(size: subtask || compact ? 15 : 17))
            .strikethrough(closed)
            .foregroundStyle(closed ? .secondary : .primary)
            .lineLimit(columns == nil && !compact ? 2 : 1)
    }

    /// The subtasks open under it (src/app/listview/row.rs's triangle).
    @ViewBuilder var subtaskButton: some View {
        if subtasks > 0 && !prefs.subtasksOpen {
            Button(action: toggle) {
                HStack(spacing: 2) {
                    Image(systemName: open ? "chevron.down" : "arrow.turn.down.right")
                    Text("\(subtasks)")
                }
                .font(.caption.weight(.medium))
                .foregroundStyle(.secondary)
                .frame(minWidth: 32, minHeight: 32)
                .contentShape(Rectangle())
            }
            .buttonStyle(.borderless)
            .accessibilityLabel(open ? Text("Hide subtasks") : Text("Show \(subtasks) subtasks"))
            .accessibilityIdentifier("subtasks-\(task.id)")
        }
    }

    func hasChips(_ v: WorkspaceView) -> Bool { v.apps.tags && !task.tags.isEmpty && prefs.groupBy != .tags }

    /// The task's tags after its name, as the Mac's row: the first few, then "+N".
    @ViewBuilder func chips(_ v: WorkspaceView, max: Int) -> some View {
        if hasChips(v) {
            HStack(spacing: 4) {
                ForEach(task.tags.prefix(max), id: \.self) { tag in
                    let c = Color(rgb: Edits.tagColor(tag))
                    Text(verbatim: tag)
                        .font(.system(size: 11.5, weight: .medium))
                        .lineLimit(1)
                        .padding(.horizontal, 6)
                        .padding(.vertical, 1)
                        .foregroundStyle(c)
                        .background(c.opacity(0.16), in: Capsule())
                }
                if task.tags.count > max {
                    Text(verbatim: "+\(task.tags.count - max)")
                        .font(.system(size: 11.5, weight: .medium))
                        .padding(.horizontal, 6)
                        .padding(.vertical, 1)
                        .foregroundStyle(.secondary)
                        .background(Color(.tertiarySystemFill), in: Capsule())
                }
            }
            .fixedSize()
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(Text(verbatim: task.tags.joined(separator: ", ")))
        }
    }

    /// "2/5": the checklist items done (the Mac's count after the name).
    @ViewBuilder var checklist: some View {
        if !task.checklist.isEmpty {
            HStack(spacing: 2) {
                Image(systemName: "checklist")
                Text(verbatim: "\(task.checklist.filter(\.done).count)/\(task.checklist.count)")
            }
            .font(.system(size: 12))
            .foregroundStyle(.secondary)
            .fixedSize()
        }
    }

    /// The other fields turned on, in a line under the name: the status
    /// (when not grouped by it), comments, dates, properties, custom fields;
    /// on a wide list only those that did not fit a column.
    func meta(_ v: WorkspaceView, _ st: StatusView, except placed: Set<String>) -> String? {
        let wide = columns != nil
        var parts: [String] = []
        if prefs.shows("Status") && (wide || prefs.groupBy != .status) && !placed.contains("Status") { parts.append(st.name) }
        if wide {
            if prefs.shows("Assignee") && !placed.contains("Assignee"), !task.assignees.isEmpty {
                parts.append(task.assignees.compactMap { v.member($0)?.name }.joined(separator: ", "))
            }
            if prefs.shows("Due date") && !placed.contains("Due date"), let d = task.due { parts.append(Fmt.due(d)) }
            if prefs.shows("Priority") && v.apps.priorities && !placed.contains("Priority") && task.priority > 0 {
                parts.append(String(localized: String.LocalizationValue(Edits.priorityLabels[task.priority])))
            }
        }
        let now = nowTs()
        let cols = ["Comments", "Date created"] + ListColumns.properties + (v.apps.customFields ? v.fields.map { ListColumns.fieldKey($0.id) } : [])
        for c in cols where prefs.shows(c) && !placed.contains(c) {
            // tags in the group's name or the chips already say it
            if c == "Tags" && (prefs.groupBy == .tags || hasChips(v)) { continue }
            let label: String
            if c.hasPrefix("field:") {
                label = v.fields.first { ListColumns.fieldKey($0.id) == c }?.name ?? ""
            } else if c == "Comments" {
                label = ""
            } else {
                label = String(localized: String.LocalizationValue(c))
            }
            switch ListColumns.value(c, task, v, now: now) {
            case .none: continue
            case .text(let s): parts.append(c != "Comments" ? "\(label) \(s)" : s == "1" ? String(localized: "1 comment") : String(localized: "\(s) comments"))
            case .day(let d): parts.append("\(label) \(Fmt.due(d))")
            }
        }
        return parts.isEmpty ? nil : parts.joined(separator: " · ")
    }
}

/// Dragging a List row and dropping one on it (src/app/listview.rs's row
/// drag, dropped by ListDropTaker): a drop on the lower half of a row goes
/// after it. The row is outlined while a dragged row is over it.
struct RowDrag: ViewModifier {
    let task: UInt64
    let group: String
    /// nil: the list can't be changed, no drags.
    let drops: ListDrops?
    let targeted: Bool

    func body(content: Content) -> some View {
        if let drops {
            content
                // a drag needs a payload; the drop knows the row by its marker
                .draggable("workboard-task:\(task)")
                .background { DropMarker(spot: .row(group: group, task: task), drops: drops) }
                .overlay {
                    if targeted {
                        RoundedRectangle(cornerRadius: 8).stroke(Color.wbAccent, lineWidth: 2).padding(-6)
                    }
                }
        } else {
            content
        }
    }
}
