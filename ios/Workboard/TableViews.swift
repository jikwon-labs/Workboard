import SwiftUI
import WorkboardKit

// The list as a table, as on the Mac (table_view in src/app.rs): a row per
// task and a column per field, scrolled sideways. Tapping a header sorts by
// it (again: the other way round, a third time: back to the list's order);
// the + at the end of the header shows or hides columns. Status, Assignee,
// Due date, Priority and the custom fields change right in their cells; the
// name opens the task, and a long press on it (or the row's number) gives
// the Mac's task menu. "Add task" at the bottom adds a row. Closed tasks
// show only with Show closed tasks on (the list's "..." menu). Tapping a
// row's number picks it, as the Mac's box over the number does; with rows
// picked, a bar at the bottom changes them all (the List view's bulk
// actions).

struct TableListView: View {
    @Environment(SyncClient.self) private var client
    @Environment(\.horizontalSizeClass) private var sizeClass
    let listId: UInt64
    /// The column sorted by and whether it is turned round, for this visit
    /// (the Mac keeps it for the session too).
    @State private var sortCol: TaskTableColumn?
    @State private var sortDesc = false
    /// Hidden columns' keys, one a line: this phone's choice, like the Mac's
    /// own setting.
    @AppStorage("table.hiddenColumns") private var hiddenText = ""
    @State private var choosing = false
    @State private var adding = false
    @State private var newName = ""
    @State private var dating: TaskView?
    @State private var dateField: (task: TaskView, field: CustomFieldView)?
    @State private var typing: (task: TaskView, field: CustomFieldView)?
    @State private var typed = ""
    /// What the task menu asks before it acts.
    @State private var ask: TaskAsk?
    /// The rows picked for changing together, and what the bulk actions
    /// are doing (shared with the List view, TaskListSheets.swift).
    @State private var picked: Set<UInt64> = []
    @State private var bulk = BulkState()
    @State private var sheet: ListSheet?
    /// Unused here (the List view's filter and fields sheets), but the bulk
    /// sheets take them.
    @State private var unusedPrefs = ListPrefs()
    @State private var unusedMe = false
    @State private var unusedAssignee: UInt64?
    private let viewPrefs: ListViewPrefs

    init(listId: UInt64) {
        self.listId = listId
        viewPrefs = ListViewPrefs(listId)
    }

    var hidden: Set<String> { Set(hiddenText.split(separator: "\n").map(String.init)) }

    var body: some View {
        let v = client.view
        let cols = v.tableColumns(hidden: hidden)
        // the Mac's filtered(): closed tasks only with Show closed on
        let base = viewPrefs.tasks(client, list: listId)
        let tasks = sortCol.map { v.sortTable(base, by: $0, desc: sortDesc, now: nowTs()) } ?? base
        let can = client.canEdit(list: listId)
        GeometryReader { g in
        ScrollView([.horizontal, .vertical]) {
            LazyVStack(alignment: .leading, spacing: 0, pinnedViews: [.sectionHeaders]) {
                Section {
                    ForEach(Array(tasks.enumerated()), id: \.element.id) { n, t in
                        row(t, number: n + 1, cols: cols, can: can)
                        Divider()
                    }
                    if can {
                        Button { adding = true } label: {
                            Label("Add task", systemImage: "plus")
                                .font(.subheadline)
                                .foregroundStyle(.secondary)
                                .frame(height: 44)
                                .padding(.horizontal, 12)
                                .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityIdentifier("tableAddTask")
                    }
                } header: {
                    header(cols)
                }
            }
            .padding(.bottom, 24)
            // a short or narrow table starts at the top left, not in the middle
            .frame(minWidth: g.size.width, minHeight: g.size.height, alignment: .topLeading)
        }
        }
        .overlay { if base.isEmpty && !can { EmptyNote(title: "No tasks yet", systemImage: "tablecells") } }
        .taskAsks($ask)
        .safeAreaInset(edge: .bottom) { if !picked.isEmpty { pickBar(tasks, can: can) } }
        .bulkSheets(state: $bulk, sheet: $sheet, prefs: $unusedPrefs, meMode: $unusedMe, assignee: $unusedAssignee, listId: listId) { picked = [] }
        .overlay(alignment: .bottom) { UndoDeleteBar(state: $bulk) }
        .onChange(of: client.view.allTasks.count) { picked = picked.filter { id in client.view.allTasks.contains { $0.id == id } } }
        .sheet(isPresented: $choosing) { columnsSheet.presentationDetents([.medium, .large]) }
        .sheet(item: $dating) { t in TableDueSheet(task: t).presentationDetents([.large]) }
        .sheet(isPresented: Binding(get: { dateField != nil }, set: { if !$0 { dateField = nil } })) {
            if let df = dateField { FieldDateSheet(task: df.task, field: df.field).presentationDetents([.medium, .large]) }
        }
        .alert("New task", isPresented: $adding) {
            TextField("Task name", text: $newName).accessibilityIdentifier("tableNewTaskField")
            Button("Cancel", role: .cancel) { newName = "" }
            Button("Add") { add() }
        }
        .alert(typing?.field.name ?? "", isPresented: Binding(get: { typing != nil }, set: { if !$0 { typing = nil } })) {
            TextField(typing?.field.kind == "number" ? "0" : "Empty", text: $typed)
                .keyboardType(typing?.field.kind == "number" ? .decimalPad : .default)
                .accessibilityIdentifier("tableFieldText")
            Button("Cancel", role: .cancel) {}
            Button("Save") {
                guard let t = typing?.task, let f = typing?.field else { return }
                let text = typed.trimmingCharacters(in: .whitespaces)
                // a number field keeps only numbers, as in the task window
                if f.kind == "number" && !text.isEmpty && Double(text) == nil { return }
                client.edit { d, _ in Edits.setCustom(&d, task: t.id, field: f.id, to: text, ts: nowTs()) }
            }
        }
    }

    // MARK: header

    func width(_ c: TaskTableColumn) -> CGFloat {
        switch c {
        case .num: return 40
        case .name: return sizeClass == .regular ? 280 : 200
        case .status: return 130
        case .tags: return 150
        case .tracked: return 100
        case .field: return 140
        default: return 116
        }
    }

    func title(_ c: TaskTableColumn) -> String {
        if case .field(let id) = c { return client.view.fields.first { $0.id == id }?.name ?? "" }
        return String(localized: String.LocalizationValue(c.label))
    }

    func header(_ cols: [TaskTableColumn]) -> some View {
        HStack(spacing: 0) {
            ForEach(cols) { c in
                Button {
                    let next = TaskTableColumn.nextSort(sortCol.map { ($0, sortDesc) }, tapped: c)
                    sortCol = next?.column
                    sortDesc = next?.desc ?? false
                } label: {
                    HStack(spacing: 3) {
                        Text(verbatim: title(c)).lineLimit(1)
                        if sortCol == c { Image(systemName: sortDesc ? "arrow.down" : "arrow.up").font(.caption2.weight(.bold)) }
                    }
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(sortCol == c ? Color.primary : Color.secondary)
                    .padding(.horizontal, 8)
                    .frame(width: width(c), height: 36, alignment: c == .num ? .center : .leading)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(String(localized: "Sort by \(title(c))"))
                .accessibilityIdentifier("tableSort-\(c.key)")
            }
            Button { choosing = true } label: {
                Image(systemName: "plus").font(.subheadline.weight(.semibold)).foregroundStyle(.secondary)
                    .frame(width: 44, height: 36).contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Table columns")
            .accessibilityIdentifier("tableColumns")
        }
        .background(.bar)
        .overlay(alignment: .bottom) { Divider() }
    }

    var columnsSheet: some View {
        let v = client.view
        return NavigationStack {
            List {
                Section {
                    ForEach(v.tableChoices) { c in
                        Toggle(title(c), isOn: Binding(get: { !hidden.contains(c.key) }, set: { on in
                            var h = hidden
                            if on { h.remove(c.key) } else { h.insert(c.key) }
                            hiddenText = h.sorted().joined(separator: "\n")
                        }))
                        .accessibilityIdentifier("tableColumn-\(c.key)")
                    }
                } footer: {
                    if v.tableFields.isEmpty { Text("Custom Fields you add show here too.") }
                }
            }
            .navigationTitle("Columns")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) { Button("Done") { choosing = false } }
            }
        }
    }

    // MARK: rows

    func row(_ t: TaskView, number: Int, cols: [TaskTableColumn], can: Bool) -> some View {
        HStack(spacing: 0) {
            ForEach(cols) { c in
                cell(c, t, number: number, can: can)
                    .frame(width: width(c), height: 44, alignment: c == .num ? .center : .leading)
                    .clipped()
            }
        }
        .background(picked.contains(t.id) ? Color.accentColor.opacity(0.12) : .clear)
    }

    /// With rows picked: pick all or none, how many, the bulk actions, Done.
    func pickBar(_ tasks: [TaskView], can: Bool) -> some View {
        let ids = picked.sorted()
        let all = !tasks.isEmpty && Set(tasks.map(\.id)).isSubset(of: picked)
        return HStack(spacing: 14) {
            Button(all ? String(localized: "Deselect all") : String(localized: "Select all")) {
                picked = all ? [] : Set(tasks.map(\.id))
            }
            .accessibilityIdentifier("tableSelectAll")
            Spacer(minLength: 0)
            Text(ids.count == 1 ? String(localized: "1 task selected") : String(localized: "\(ids.count) tasks selected"))
                .font(.subheadline.weight(.semibold))
                .lineLimit(1)
                .accessibilityIdentifier("tableSelectedCount")
            Spacer(minLength: 0)
            Menu {
                if can { BulkMenuItems(ids: ids, state: $bulk, sheet: $sheet) }
            } label: {
                Image(systemName: "ellipsis.circle").imageScale(.large)
            }
            .disabled(!can)
            .accessibilityLabel("Actions")
            .accessibilityIdentifier("tableBulkActions")
            Button("Done") { picked = [] }.accessibilityIdentifier("tableSelectDone")
        }
        .padding(.horizontal)
        .padding(.vertical, 10)
        .background(.bar)
    }

    @ViewBuilder func cell(_ c: TaskTableColumn, _ t: TaskView, number: Int, can: Bool) -> some View {
        let v = client.view
        switch c {
        case .num:
            // the number, or the pick box once any row is picked
            let on = picked.contains(t.id)
            Group {
                if picked.isEmpty {
                    Text("\(number)").font(.caption).foregroundStyle(.tertiary).monospacedDigit()
                } else {
                    Image(systemName: on ? "checkmark.circle.fill" : "circle")
                        .foregroundStyle(on ? Color.accentColor : .secondary)
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .contentShape(Rectangle())
            .onTapGesture { if on { picked.remove(t.id) } else { picked.insert(t.id) } }
            .accessibilityElement()
            .accessibilityLabel(on ? "Selected" : "Select")
            .accessibilityValue(t.name)
            .accessibilityAddTraits(.isButton)
            .accessibilityIdentifier("tableSelect-\(t.id)")
            .contextMenu { TaskContextMenu(task: t, ask: $ask) }
        case .name:
            NavigationLink(value: Nav.Route.task(t.id)) {
                HStack(spacing: 6) {
                    if t.milestone { Image(systemName: "diamond.fill").font(.caption2).foregroundStyle(.secondary) }
                    Text(t.name).font(.subheadline).foregroundStyle(.primary).lineLimit(1)
                    let subs = v.subtasks(of: t.id).count
                    if subs > 0 { Label("\(subs)", systemImage: "arrow.turn.down.right").font(.caption2).foregroundStyle(.secondary).labelStyle(.titleAndIcon) }
                    Spacer(minLength: 0)
                }
                .padding(.horizontal, 8)
                .frame(maxHeight: .infinity)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            // the Mac's right-click task menu on a row
            .contextMenu { TaskContextMenu(task: t, ask: $ask) }
            .accessibilityIdentifier("tableRow-\(t.id)")
        case .status:
            let st = v.status(of: t)
            Menu {
                ForEach(v.statuses(forList: t.listId), id: \.name) { s in
                    Button {
                        client.edit { d, me in Edits.setStatus(&d, task: t.id, to: s.name, me: me, ts: nowTs()) }
                    } label: { CheckedLabel(statusText(s.name).uppercased(), checked: s.name == t.status) }
                }
            } label: {
                HStack(spacing: 5) {
                    StatusDot(status: st, size: 9)
                    // status_pill: a built-in status translated
                    Text(statusText(st.name).uppercased()).font(.caption.weight(.semibold)).foregroundStyle(Color(rgb: st.color)).lineLimit(1)
                }
                .cellPad()
            }
            .disabled(!can)
            .accessibilityIdentifier("tableStatus-\(t.id)")
        case .assignee:
            Menu {
                // assignee_menu: with Multiple Assignees off, someone picked
                // replaces whoever was assigned
                ForEach(v.activeMembers) { m in
                    Button {
                        client.edit { d, me in Edits.pickAssignee(&d, task: t.id, member: m.id, multiple: v.apps.multipleAssignees, me: me, ts: nowTs()) }
                    } label: { CheckedLabel(m.id == client.me ? String(localized: "\(m.name) (you)") : m.name, checked: t.assignees.contains(m.id)) }
                }
            } label: {
                HStack(spacing: -5) {
                    ForEach(t.assignees.prefix(3), id: \.self) { a in
                        Avatar(member: v.member(a), size: 22).overlay(Circle().stroke(Color(.systemBackground), lineWidth: 1.5))
                    }
                    if t.assignees.count > 3 {
                        Text("+\(t.assignees.count - 3)").font(.caption2).foregroundStyle(.secondary).padding(.leading, 8)
                    }
                    if t.assignees.isEmpty { Image(systemName: "person.crop.circle.badge.plus").foregroundStyle(.tertiary) }
                }
                .cellPad()
            }
            .disabled(!can)
            .accessibilityLabel(t.assignees.isEmpty ? String(localized: "No assignee") : t.assignees.compactMap { v.member($0)?.name }.joined(separator: ", "))
            .accessibilityIdentifier("tableAssignee-\(t.id)")
        case .due:
            Button { dating = t } label: {
                Text(Fmt.due(t) ?? "")
                    .font(.subheadline)
                    .foregroundStyle(t.isOverdue(today: dayString(), now: timeString()) && !v.status(of: t).isClosed ? .red : .primary)
                    .lineLimit(1)
                    .cellPad()
            }
            .buttonStyle(.plain)
            .disabled(!can)
            .accessibilityLabel(Fmt.due(t) ?? String(localized: "No date"))
            .accessibilityIdentifier("tableDue-\(t.id)")
        case .priority:
            Menu {
                // priority_menu: Urgent, High, Normal, Low, then Clear
                Section("Task Priority") {
                    ForEach([1, 2, 3, 4], id: \.self) { p in
                        Button {
                            client.edit { d, me in Edits.setPriority(&d, task: t.id, to: p, me: me, ts: nowTs()) }
                        } label: { CheckedLabel(L(Edits.priorityLabels[p]), checked: t.priority == p) }
                    }
                }
                Button {
                    client.edit { d, me in Edits.setPriority(&d, task: t.id, to: 0, me: me, ts: nowTs()) }
                } label: { Label("Clear", systemImage: "xmark") }
            } label: {
                HStack(spacing: 5) {
                    if t.priority > 0 {
                        Image(systemName: "flag.fill").font(.caption)
                        Text(L(Edits.priorityLabels[min(t.priority, 4)])).font(.subheadline).lineLimit(1)
                    }
                }
                .foregroundStyle(priorityColor(t.priority))
                .cellPad()
            }
            .disabled(!can)
            .accessibilityLabel(L(Edits.priorityLabels[min(max(t.priority, 0), 4)]))
            .accessibilityIdentifier("tablePriority-\(t.id)")
        case .tags:
            HStack(spacing: 4) {
                ForEach(t.tags.prefix(2), id: \.self) { TagPill(tag: $0).lineLimit(1) }
                if t.tags.count > 2 { Text("+\(t.tags.count - 2)").font(.caption2).foregroundStyle(.secondary) }
            }
            .padding(.horizontal, 8)
        case .tracked:
            let secs = v.trackedSecs(t, now: nowTs())
            Text(secs > 0 ? TimeSection.hm(secs) : "").font(.subheadline).foregroundStyle(.secondary).padding(.horizontal, 8)
        case .created:
            Text(Fmt.due(dayString(Date(timeIntervalSince1970: TimeInterval(t.created))))).font(.subheadline).foregroundStyle(.secondary).padding(.horizontal, 8)
        case .field(let id):
            if let f = v.fields.first(where: { $0.id == id }) {
                fieldCell(f, t, can: can)
            }
        }
    }

    @ViewBuilder func fieldCell(_ f: CustomFieldView, _ t: TaskView, can: Bool) -> some View {
        let value = t.custom[f.id] ?? ""
        let set = { (s: String) -> Void in
            _ = client.edit { d, _ in Edits.setCustom(&d, task: t.id, field: f.id, to: s, ts: nowTs()) }
        }
        Group {
            switch f.kind {
            case "checkbox":
                Button { set(value == "true" ? "" : "true") } label: {
                    Image(systemName: value == "true" ? "checkmark.square.fill" : "square")
                        .font(.body)
                        .foregroundStyle(value == "true" ? Color.accentColor : Color.secondary)
                        .cellPad()
                }
                .buttonStyle(.plain)
                .accessibilityValue(value == "true" ? Text("On") : Text("Off"))
            case "dropdown":
                Menu {
                    Button { set("") } label: { CheckedLabel(String(localized: "Empty"), checked: value.isEmpty) }
                    ForEach(f.options, id: \.self) { o in
                        Button { set(o) } label: { CheckedLabel(o, checked: value == o) }
                    }
                } label: {
                    Text(verbatim: value).font(.subheadline).foregroundStyle(.primary).lineLimit(1).cellPad()
                }
                .tint(.primary)
            case "date":
                Button { dateField = (t, f) } label: {
                    Text(value.isEmpty ? "" : Fmt.due(value)).font(.subheadline).foregroundStyle(.primary).lineLimit(1).cellPad()
                }
                .buttonStyle(.plain)
            default:
                Button {
                    typed = value
                    typing = (t, f)
                } label: {
                    Text(verbatim: value).font(.subheadline).foregroundStyle(.primary).lineLimit(1).cellPad()
                }
                .buttonStyle(.plain)
            }
        }
        .disabled(!can)
        .accessibilityLabel(Text(verbatim: "\(f.name) \(value)"))
        .accessibilityIdentifier("tableField-\(f.id)-\(t.id)")
    }

    func priorityColor(_ p: Int) -> Color {
        switch p {
        case 1: return .red
        case 2: return .orange
        case 3: return .blue
        default: return .secondary
        }
    }

    func add() {
        let name = newName.trimmed
        newName = ""
        guard !name.isEmpty else { return }
        client.edit { d, me in Edits.addTask(&d, list: listId, name: name, assignees: [me], me: me, id: client.newId(), ts: nowTs()) }
    }
}

private extension View {
    /// A cell's content filling the cell, so the whole cell takes the tap.
    func cellPad() -> some View {
        padding(.horizontal, 8)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
            .contentShape(Rectangle())
    }
}

/// The table's Due date cell: a day and, if wanted, a time of day (the
/// Mac's date_time_menu).
struct TableDueSheet: View {
    @Environment(SyncClient.self) private var client
    @Environment(\.dismiss) private var dismiss
    let task: TaskView
    @State private var date = Date()
    @State private var timed = false
    @State private var time = Date()

    var body: some View {
        NavigationStack {
            Form {
                DatePicker("Due date", selection: $date, displayedComponents: .date)
                    .datePickerStyle(.graphical)
                Toggle("Time", isOn: $timed.animation()).accessibilityIdentifier("tableDueTimeToggle")
                if timed {
                    DatePicker("Due time", selection: $time, displayedComponents: .hourAndMinute)
                }
            }
            .navigationTitle("Due date")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("No date") { set(nil) }.disabled(task.due == nil)
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Set") { set(date) }.accessibilityIdentifier("tableDueSet")
                }
            }
            .onAppear {
                if let d = task.due.flatMap(DayFormat.date(fromDay:)) { date = d }
                timed = task.dueTime != nil
                let parts = task.dueTime.flatMap(DayFormat.date(fromTime:)).map { Calendar.current.dateComponents([.hour, .minute], from: $0) }
                time = Calendar.current.date(bySettingHour: parts?.hour ?? 9, minute: parts?.minute ?? 0, second: 0, of: Date()) ?? Date()
            }
        }
    }

    func set(_ d: Date?) {
        let day = d.map { dayString($0) }
        let hhmm = timed && d != nil ? timeString(time) : nil
        client.edit { data, me in
            Edits.setDue(&data, task: task.id, to: day, me: me, ts: nowTs())
            if day != nil { Edits.setDueTime(&data, task: task.id, to: hhmm, me: me, ts: nowTs()) }
        }
        dismiss()
    }
}

/// A date custom field's cell.
private struct FieldDateSheet: View {
    @Environment(SyncClient.self) private var client
    @Environment(\.dismiss) private var dismiss
    let task: TaskView
    let field: CustomFieldView
    @State private var date = Date()

    var body: some View {
        NavigationStack {
            DatePicker(field.name, selection: $date, displayedComponents: .date)
                .datePickerStyle(.graphical)
                .padding(.horizontal)
                .navigationTitle(Text(verbatim: field.name))
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button("No date") { set("") }.disabled((task.custom[field.id] ?? "").isEmpty)
                    }
                    ToolbarItem(placement: .confirmationAction) {
                        Button("Set") { set(dayString(date)) }.accessibilityIdentifier("fieldDateSet")
                    }
                }
                .onAppear {
                    if let d = task.custom[field.id].flatMap(DayFormat.date(fromDay:)) { date = d }
                }
        }
    }

    func set(_ v: String) {
        client.edit { d, _ in Edits.setCustom(&d, task: task.id, field: field.id, to: v, ts: nowTs()) }
        dismiss()
    }
}
