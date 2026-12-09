import SwiftUI
import WorkboardKit

// The List view's sheets and menus: changing several tasks at once (the
// Mac's bulk bar, src/app/parity/bulk.rs), the condition filter and saved
// filters (src/app/parity/filter_panel.rs), and which fields a row shows
// (the Mac's Fields panel).

enum ListSheet: Identifiable {
    case filter, fields
    case move([UInt64]), tags([UInt64]), due([UInt64]), start([UInt64])

    var id: String {
        switch self {
        case .filter: return "filter"
        case .fields: return "fields"
        case .move(let ids): return "move\(ids)"
        case .tags(let ids): return "tags\(ids)"
        case .due(let ids): return "due\(ids)"
        case .start(let ids): return "start\(ids)"
        }
    }
}

/// What the bulk actions are doing: asking before deleting, and the
/// deleted tasks' Trash items for Undo.
struct BulkState {
    var deleting: [UInt64] = []
    var confirmDelete = false
    var deleted: [UInt64] = []
    var deletedCount = 0
    /// Changes when something is deleted, so the Undo bar starts over.
    var deletedAt = 0
    /// Set when a change ends the selection (moved, duplicated, archived, deleted).
    var done = 0
}

/// The actions on the tasks picked (or the one long-pressed): the Mac's
/// bulk bar as menu rows.
struct BulkMenuItems: View {
    @Environment(SyncClient.self) private var client
    let ids: [UInt64]
    @Binding var state: BulkState
    @Binding var sheet: ListSheet?

    var body: some View {
        let v = client.view
        let tasks = v.allTasks.filter { ids.contains($0.id) }
        let statuses = tasks.first.map { v.statuses(forList: $0.listId) } ?? StatusView.defaults
        let m = ListMoment(Date(), mondayWeek: ListMoment.mondayWeek(client.data))
        Menu {
            ForEach(statuses, id: \.name) { st in
                Button {
                    client.edit { d, me in Edits.bulkStatus(&d, tasks: ids, to: st.name, me: me, ts: nowTs()) }
                } label: { Label(st.name, systemImage: st.isClosed ? "checkmark.circle" : "circle") }
            }
        } label: { Label("Status", systemImage: "circle.dashed") }
        Menu {
            // ticked when every task has them: picking takes them off
            ForEach(v.members) { mem in
                let all = !tasks.isEmpty && tasks.allSatisfy { $0.assignees.contains(mem.id) }
                Button {
                    client.edit { d, me in Edits.bulkAssignee(&d, tasks: ids, member: mem.id, multiple: v.apps.multipleAssignees, me: me, ts: nowTs()) }
                } label: { Label(mem.name, systemImage: all ? "checkmark" : "person") }
            }
            Divider()
            Button {
                client.edit { d, me in for id in ids { Edits.setAssignees(&d, task: id, to: [], me: me, ts: nowTs()) } }
            } label: { Label("Unassign all", systemImage: "person.slash") }
        } label: { Label("Assignees", systemImage: "person") }
        Button { sheet = .tags(ids) } label: { Label("Tags", systemImage: "tag") }
        dateMenu("Due date", icon: "calendar", m: m, pick: .due(ids)) { day in
            client.edit { d, me in for id in ids { Edits.setDue(&d, task: id, to: day, me: me, ts: nowTs()) } }
        }
        dateMenu("Start date", icon: "calendar.badge.clock", m: m, pick: .start(ids)) { day in
            client.edit { d, me in for id in ids { Edits.setStart(&d, task: id, to: day, me: me, ts: nowTs()) } }
        }
        Menu {
            ForEach([("", "Never"), ("daily", "Daily"), ("weekly", "Weekly"), ("monthly", "Monthly"), ("yearly", "Yearly")], id: \.0) { rule, label in
                Button {
                    client.edit { d, me in for id in ids { Edits.setRecur(&d, task: id, to: rule.isEmpty ? nil : rule, me: me, ts: nowTs()) } }
                } label: { Label(L(label), systemImage: rule.isEmpty ? "xmark" : "repeat") }
            }
        } label: { Label("Repeat", systemImage: "repeat") }
        if v.apps.priorities {
            Menu {
                ForEach([1, 2, 3, 4, 0], id: \.self) { p in
                    Button {
                        client.edit { d, me in for id in ids { Edits.setPriority(&d, task: id, to: p, me: me, ts: nowTs()) } }
                    } label: { Label(p == 0 ? String(localized: "No priority") : String(localized: String.LocalizationValue(Edits.priorityLabels[p])), systemImage: p == 0 ? "flag.slash" : "flag") }
                }
            } label: { Label("Priority", systemImage: "flag") }
        }
        Section {
            Button { sheet = .move(ids) } label: { Label("Move to...", systemImage: "arrow.right.square") }
            Button {
                client.edit { d, me in for id in ids { Edits.duplicateTask(&d, task: id, me: me, ts: nowTs()) { client.newId() } } }
                state.done += 1
            } label: { Label("Duplicate", systemImage: "plus.square.on.square") }
            // archived ones (Show archived tasks only) can be brought back
            let allArchived = !tasks.isEmpty && tasks.allSatisfy(\.archived)
            Button {
                client.edit { d, me in for id in ids { Edits.setArchived(&d, task: id, !allArchived, me: me, ts: nowTs()) } }
                state.done += 1
            } label: { Label(allArchived ? "Unarchive" : "Archive", systemImage: allArchived ? "arrow.uturn.backward" : "archivebox") }
        }
        if !tasks.isEmpty && tasks.allSatisfy({ client.canDelete(task: $0) }) {
            Button(role: .destructive) {
                state.deleting = ids
                state.confirmDelete = true
            } label: { Label("Delete", systemImage: "trash") }
        }
    }

    /// The date menu's quick picks, a calendar, and no date.
    func dateMenu(_ title: LocalizedStringKey, icon: String, m: ListMoment, pick: ListSheet, set: @escaping (String?) -> Void) -> some View {
        Menu {
            ForEach(m.quickDays, id: \.label) { q in
                Button { set(q.day) } label: { Label(L(q.label), systemImage: "calendar") }
            }
            Button { sheet = pick } label: { Label("Pick a date...", systemImage: "calendar.badge.plus") }
            Button(role: .destructive) { set(nil) } label: { Label("Remove date", systemImage: "calendar.badge.minus") }
        } label: { Label(title, systemImage: icon) }
    }
}

extension View {
    /// The List view's sheets and the delete question.
    func bulkSheets(state: Binding<BulkState>, sheet: Binding<ListSheet?>, prefs: Binding<ListPrefs>, meMode: Binding<Bool>, assignee: Binding<UInt64?>, listId: UInt64, done: @escaping () -> Void) -> some View {
        modifier(BulkSheets(state: state, sheet: sheet, prefs: prefs, meMode: meMode, assignee: assignee, listId: listId, done: done))
    }
}

private struct BulkSheets: ViewModifier {
    @Environment(SyncClient.self) private var client
    @Binding var state: BulkState
    @Binding var sheet: ListSheet?
    @Binding var prefs: ListPrefs
    @Binding var meMode: Bool
    @Binding var assignee: UInt64?
    let listId: UInt64
    let done: () -> Void

    func body(content: Content) -> some View {
        let n = state.deleting.count
        content
            .sheet(item: $sheet) { which in
                switch which {
                case .filter: FilterSheet(listId: listId, filter: $prefs.filter, meMode: $meMode, assignee: $assignee)
                case .fields: FieldsSheet(prefs: $prefs)
                case .move(let ids):
                    ListPickerSheet(current: listId) { list in
                        client.edit { d, me in Edits.moveTasks(&d, ids: ids, to: list, me: me, ts: nowTs()) }
                        done()
                    }
                case .tags(let ids): BulkTagsSheet(ids: ids)
                case .due(let ids): BulkDateSheet(ids: ids, start: false)
                case .start(let ids): BulkDateSheet(ids: ids, start: true)
                }
            }
            .confirmationDialog(n == 1 ? String(localized: "Delete 1 task?") : String(localized: "Delete \(n) tasks?"),
                                isPresented: $state.confirmDelete, titleVisibility: .visible) {
                Button("Delete", role: .destructive) { delete() }
                    .accessibilityIdentifier("confirmBulkDelete")
                Button("Cancel", role: .cancel) {}
            } message: {
                // only mention subtasks when some of these tasks have them
                let subs = state.deleting.contains { !client.view.subtasks(of: $0).isEmpty }
                Text(subs ? "Their subtasks go too. You can undo right after, or restore them from Trash."
                     : n == 1 ? "You can undo right after, or restore it from Trash." : "You can undo right after, or restore them from Trash.")
            }
            .onChange(of: state.done) { done() }
    }

    func delete() {
        var items: [UInt64] = []
        for id in state.deleting where client.trashTask(id) {
            if let item = client.trash.last?.id { items.append(item) }
        }
        state.deleted = items
        state.deletedCount = items.count
        state.deletedAt += 1
        state.deleting = []
        done()
    }
}

/// "3 tasks deleted - Undo" at the bottom for a few seconds after deleting.
struct UndoDeleteBar: View {
    @Environment(SyncClient.self) private var client
    @Binding var state: BulkState

    var body: some View {
        if !state.deleted.isEmpty {
            HStack(spacing: 14) {
                Text(state.deletedCount == 1 ? String(localized: "Task deleted") : String(localized: "\(state.deletedCount) tasks deleted"))
                    .foregroundStyle(.white)
                Button("Undo") {
                    for item in state.deleted.reversed() { _ = client.restoreFromTrash(item) }
                    state.deleted = []
                }
                .fontWeight(.semibold)
                .foregroundStyle(Color(rgb: [140, 170, 255]))
                .accessibilityIdentifier("undoDelete")
            }
            .font(.subheadline)
            .padding(.horizontal, 18)
            .padding(.vertical, 12)
            .background(Capsule().fill(Color(white: 0.13)))
            .padding(.bottom, 24)
            .task(id: state.deletedAt) {
                try? await Task.sleep(nanoseconds: 8_000_000_000)
                state.deleted = []
            }
        }
    }
}

/// A calendar to set the due or start date of several tasks.
struct BulkDateSheet: View {
    @Environment(SyncClient.self) private var client
    @Environment(\.dismiss) private var dismiss
    let ids: [UInt64]
    let start: Bool
    @State private var date = Date()

    var body: some View {
        NavigationStack {
            DatePicker(start ? "Start date" : "Due date", selection: $date, displayedComponents: .date)
                .datePickerStyle(.graphical)
                .padding(.horizontal)
                .navigationTitle(start ? "Start date" : "Due date")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    CancelButton { dismiss() }
                    ToolbarItem(placement: .confirmationAction) {
                        Button("Set") {
                            let day = dayString(date)
                            client.edit { d, me in
                                for id in ids {
                                    if start { Edits.setStart(&d, task: id, to: day, me: me, ts: nowTs()) } else { Edits.setDue(&d, task: id, to: day, me: me, ts: nowTs()) }
                                }
                            }
                            dismiss()
                        }
                        .accessibilityIdentifier("bulkDateSet")
                    }
                }
        }
        .presentationDetents([.medium, .large])
    }
}

/// Tags for several tasks: the tags all of them have are ticked; ticking
/// one adds it to every task, unticking one takes it off every task.
struct BulkTagsSheet: View {
    @Environment(SyncClient.self) private var client
    @Environment(\.dismiss) private var dismiss
    let ids: [UInt64]
    @State private var picked: Set<String> = []
    @State private var common: [String] = []
    @State private var extra: [String] = []
    @State private var text = ""

    var body: some View {
        let v = client.view
        var all = Array(Set(v.allTasks.flatMap(\.tags))).sorted { $0.lowercased() < $1.lowercased() }
        all += extra.filter { !all.contains($0) }
        let q = text.trimmed.lowercased()
        return NavigationStack {
            List {
                Section {
                    TextField("Search or add tags...", text: $text)
                        .textInputAutocapitalization(.never)
                        .submitLabel(.done)
                        .onSubmit(addTyped)
                        .accessibilityIdentifier("bulkTagField")
                    if !q.isEmpty && !all.contains(where: { $0.lowercased() == q }) {
                        Button { addTyped() } label: { Label("Add tag \"\(text.trimmed.lowercased())\"", systemImage: "plus") }
                    }
                }
                Section {
                    ForEach(all.filter { q.isEmpty || $0.lowercased().contains(q) }, id: \.self) { tag in
                        Button {
                            if picked.contains(tag) { picked.remove(tag) } else { picked.insert(tag) }
                        } label: {
                            HStack {
                                Circle().fill(Color(rgb: Edits.tagColor(tag))).frame(width: 8, height: 8)
                                Text(verbatim: tag).foregroundStyle(Color.primary)
                                Spacer()
                                if picked.contains(tag) { Image(systemName: "checkmark").foregroundStyle(Color.wbAccent) }
                            }
                        }
                        .accessibilityIdentifier("bulkTag-\(tag)")
                    }
                }
            }
            .navigationTitle("Tags")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                CancelButton { dismiss() }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") {
                        let after = all.filter(picked.contains)
                        client.edit { d, me in Edits.bulkTags(&d, tasks: ids, common: common, to: after, me: me, ts: nowTs()) }
                        dismiss()
                    }
                    .accessibilityIdentifier("bulkTagsDone")
                }
            }
            .onAppear {
                let tasks = v.allTasks.filter { ids.contains($0.id) }
                common = Array(Set(v.allTasks.flatMap(\.tags))).filter { g in !tasks.isEmpty && tasks.allSatisfy { $0.tags.contains(g) } }
                picked = Set(common)
            }
        }
    }

    func addTyped() {
        let tag = text.trimmed.lowercased()
        guard !tag.isEmpty else { return }
        if !extra.contains(tag) { extra.append(tag) }
        picked.insert(tag)
        text = ""
    }
}

/// Which fields the List's rows show (the Mac's Fields panel).
struct FieldsSheet: View {
    @Environment(SyncClient.self) private var client
    @Environment(\.dismiss) private var dismiss
    @Binding var prefs: ListPrefs

    var body: some View {
        let v = client.view
        NavigationStack {
            Form {
                Section("Columns") {
                    ForEach(ListColumns.builtIn.filter { $0 != "Priority" || v.apps.priorities }, id: \.self) { c in toggle(c, L(c)) }
                }
                Section("Properties") {
                    ForEach(ListColumns.properties, id: \.self) { c in toggle(c, L(c)) }
                }
                if v.apps.customFields && (!v.fields.isEmpty || client.mayManage) {
                    Section("Custom fields") {
                        ForEach(v.fields) { f in toggle(ListColumns.fieldKey(f.id), LocalizedStringKey(stringLiteral: f.name), verbatim: f.name) }
                        // the Mac's "+" at the end of the column titles
                        if client.canEdit && client.mayManage {
                            NavigationLink { CustomFieldsView() } label: {
                                Label("Add a column (Custom Field)", systemImage: "plus")
                            }
                            .accessibilityIdentifier("manageCustomFields")
                        }
                    }
                }
            }
            .navigationTitle("Fields")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() }.accessibilityIdentifier("fieldsDone") }
            }
        }
    }

    func toggle(_ col: String, _ title: LocalizedStringKey, verbatim: String? = nil) -> some View {
        Toggle(isOn: Binding(get: { prefs.shows(col) }, set: { on in
            if on { prefs.hiddenCols.remove(col) } else { prefs.hiddenCols.insert(col) }
        })) {
            if let verbatim { Text(verbatim: verbatim) } else { Text(title) }
        }
        .accessibilityIdentifier("field-\(col)")
    }
}

// MARK: filter

/// The Filter sheet: only my tasks, someone's, archived ones; condition
/// rows and groups combined with And or Or; and filters saved by name.
struct FilterSheet: View {
    @Environment(SyncClient.self) private var client
    @Environment(\.dismiss) private var dismiss
    let listId: UInt64
    @Binding var filter: TaskFilter
    @Binding var meMode: Bool
    @Binding var assignee: UInt64?
    @State private var path: [RowRef] = []
    @State private var name = ""
    @State private var renaming: SavedFilter?
    @State private var renameText = ""

    /// A condition row: at the top level (group nil) or in a group.
    struct RowRef: Hashable {
        let group: Int?
        let index: Int
    }

    var body: some View {
        let v = client.view
        let saved = SavedFilters.all(client.data ?? [:])
        NavigationStack(path: $path) {
            Form {
                Section {
                    Toggle("Only my tasks", isOn: $meMode).accessibilityIdentifier("filterMine")
                    Picker("Assignee", selection: $assignee) {
                        Text("Everyone").tag(UInt64?.none)
                        ForEach(v.members) { m in Text(verbatim: m.name).tag(UInt64?.some(m.id)) }
                    }
                    .accessibilityIdentifier("filterAssignee")
                    Toggle("Show archived tasks only", isOn: $filter.archived).accessibilityIdentifier("filterArchived")
                }
                Section {
                    if filter.rows.count + filter.groups.count > 1 { joinPicker($filter.join, id: "filterJoin") }
                    ForEach(filter.rows.indices, id: \.self) { i in
                        NavigationLink(value: RowRef(group: nil, index: i)) { summary(filter.rows[i], v) }
                            .accessibilityIdentifier("filterRow-\(i)")
                    }
                    .onDelete { filter.rows.remove(atOffsets: $0) }
                    Button {
                        filter.rows.append(FilterRow())
                        path = [RowRef(group: nil, index: filter.rows.count - 1)]
                    } label: { Label("Add filter", systemImage: "plus") }
                        .accessibilityIdentifier("addFilter")
                    Button {
                        filter.groups.append(FilterGroup())
                        path = [RowRef(group: filter.groups.count - 1, index: 0)]
                    } label: { Label("Add group", systemImage: "plus.square.on.square") }
                        .accessibilityIdentifier("addFilterGroup")
                } header: {
                    Text("Filters")
                }
                ForEach(filter.groups.indices, id: \.self) { gi in
                    Section {
                        if filter.groups[gi].rows.count > 1 { joinPicker(groupJoin(gi), id: "groupJoin-\(gi)") }
                        ForEach(filter.groups[gi].rows.indices, id: \.self) { i in
                            NavigationLink(value: RowRef(group: gi, index: i)) { summary(filter.groups[gi].rows[i], v) }
                        }
                        .onDelete { if filter.groups.indices.contains(gi) { filter.groups[gi].rows.remove(atOffsets: $0) } }
                        Button {
                            filter.groups[gi].rows.append(FilterRow())
                            path = [RowRef(group: gi, index: filter.groups[gi].rows.count - 1)]
                        } label: { Label("Add filter", systemImage: "plus") }
                            .accessibilityIdentifier("addGroupFilter-\(gi)")
                        Button(role: .destructive) {
                            // the condition open from it closes first
                            path.removeAll { $0.group == gi }
                            if filter.groups.indices.contains(gi) { filter.groups.remove(at: gi) }
                        } label: { Label("Remove group", systemImage: "trash") }
                            .accessibilityIdentifier("removeFilterGroup-\(gi)")
                    } header: {
                        Text("Group \(gi + 1)")
                    }
                }
                Section {
                    ForEach(saved) { s in
                        Button { s.apply(to: &filter) } label: {
                            HStack {
                                Label { Text(verbatim: s.name) } icon: { Image(systemName: "line.3.horizontal.decrease.circle") }
                                    .foregroundStyle(Color.primary)
                                Spacer()
                                if s.isShown(filter) { Image(systemName: "checkmark").foregroundStyle(Color.wbAccent) }
                            }
                        }
                        .accessibilityIdentifier("savedFilter-\(s.name)")
                        .swipeActions {
                            Button(role: .destructive) { client.editLocal { d in SavedFilters.delete(&d, id: s.id) } } label: { Label("Delete", systemImage: "trash") }
                            Button { renameText = s.name; renaming = s } label: { Label("Rename", systemImage: "pencil") }
                        }
                        .contextMenu {
                            Button { renameText = s.name; renaming = s } label: { Label("Rename", systemImage: "pencil") }
                            Button(role: .destructive) { client.editLocal { d in SavedFilters.delete(&d, id: s.id) } } label: { Label("Delete", systemImage: "trash") }
                        }
                    }
                    HStack {
                        TextField("Name this filter", text: $name)
                            .submitLabel(.done)
                            .onSubmit(save)
                            .accessibilityIdentifier("savedFilterName")
                        Button("Save filter", action: save)
                            .buttonStyle(.borderless)
                            .disabled(name.isBlank || filter.conditions == 0)
                            .accessibilityIdentifier("saveFilter")
                    }
                } header: {
                    Text("Saved filters")
                } footer: {
                    if filter.conditions == 0 { Text("Pick a condition and type a name first") }
                }
            }
            .tint(Color.wbAccent)
            .navigationTitle("Filter")
            .navigationBarTitleDisplayMode(.inline)
            .navigationDestination(for: RowRef.self) { ref in
                ConditionEditor(listId: listId, row: binding(ref))
            }
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Clear all") {
                        filter = TaskFilter()
                        meMode = false
                        assignee = nil
                    }
                    .accessibilityIdentifier("filterClearAll")
                }
                ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() }.accessibilityIdentifier("filterDone") }
            }
            .alert("Rename filter", isPresented: Binding(get: { renaming != nil }, set: { if !$0 { renaming = nil } })) {
                TextField("Name", text: $renameText)
                Button("Cancel", role: .cancel) { renaming = nil }
                Button("Save") {
                    if let s = renaming { client.editLocal { d in SavedFilters.rename(&d, id: s.id, to: renameText) } }
                    renaming = nil
                }
            }
        }
    }

    func save() {
        guard !name.isBlank, filter.conditions > 0 else { return }
        let id = client.newId()
        let f = filter
        let n = name
        client.editLocal { d in SavedFilters.save(&d, name: n, filter: f, id: id) }
        name = ""
    }

    func joinPicker(_ join: Binding<FilterJoin>, id: String) -> some View {
        Picker("Match", selection: join) {
            Text("And").tag(FilterJoin.and)
            Text("Or").tag(FilterJoin.or)
        }
        .pickerStyle(.segmented)
        .accessibilityIdentifier(id)
    }

    /// Group `gi`'s And/Or, safe to read after the group is removed (the
    /// row being taken away may still be drawn once more).
    func groupJoin(_ gi: Int) -> Binding<FilterJoin> {
        Binding(get: { filter.groups[safe: gi]?.join ?? .and }, set: { j in
            if filter.groups.indices.contains(gi) { filter.groups[gi].join = j }
        })
    }

    func binding(_ ref: RowRef) -> Binding<FilterRow> {
        Binding(get: {
            if let g = ref.group { return filter.groups[safe: g]?.rows[safe: ref.index] ?? FilterRow() }
            return filter.rows[safe: ref.index] ?? FilterRow()
        }, set: { row in
            if let g = ref.group {
                if filter.groups.indices.contains(g), filter.groups[g].rows.indices.contains(ref.index) { filter.groups[g].rows[ref.index] = row }
            } else if filter.rows.indices.contains(ref.index) {
                filter.rows[ref.index] = row
            }
        })
    }

    /// "Status · is · to do, review".
    func summary(_ row: FilterRow, _ v: WorkspaceView) -> some View {
        let choices = FilterChoices.of(row.field, listId: listId, v)
        let values = row.values.map { val in choices.first { $0.value == val }?.label ?? val }
        return VStack(alignment: .leading, spacing: 2) {
            Text(row.field.map { L($0.label) } ?? "Select filter")
                .foregroundStyle(row.field == nil ? .secondary : .primary)
            if row.field != nil {
                let picked = values.isEmpty ? String(localized: "Select option") : values.joined(separator: ", ")
                Text(row.not ? String(localized: "is not \(picked)") : String(localized: "is \(picked)"))
                    .font(.footnote).foregroundStyle(.secondary).lineLimit(2)
            }
        }
    }
}

/// The values a condition can pick (App::filter_choices).
enum FilterChoices {
    static func of(_ f: FilterField?, listId: UInt64, _ v: WorkspaceView) -> [(value: String, label: String)] {
        guard let f else { return [] }
        if let dates = f.dateChoices {
            return dates.enumerated().dropFirst().map { ("\($0.offset)", String(localized: String.LocalizationValue($0.element))) }
        }
        switch f {
        case .status: return TaskList.statuses(v, list: listId).map { ($0.name, $0.name) }
        case .priority:
            return [1, 2, 3, 4, 0].map { p in ("\(p)", p == 0 ? String(localized: "No priority") : String(localized: String.LocalizationValue(Edits.priorityLabels[p]))) }
        case .assignee: return v.members.map { ("\($0.id)", $0.name) } + [("none", String(localized: "Unassigned"))]
        case .tags: return Array(Set(v.allTasks.flatMap(\.tags))).sorted().map { ($0, $0) }
        case .createdBy: return v.members.map { ("\($0.id)", $0.name) }
        case .hasSubtasks: return [("yes", String(localized: "Has subtasks")), ("no", String(localized: "No subtasks"))]
        default: return []
        }
    }
}

/// One condition: its field, is / is not, and the values picked.
struct ConditionEditor: View {
    @Environment(SyncClient.self) private var client
    let listId: UInt64
    @Binding var row: FilterRow

    var body: some View {
        let choices = FilterChoices.of(row.field, listId: listId, client.view)
        Form {
            Section {
                Picker("Field", selection: Binding(get: { row.field }, set: { f in
                    guard f != row.field else { return }
                    row.field = f
                    row.values = []
                })) {
                    Text("Select filter").tag(FilterField?.none)
                    ForEach(FilterField.allCases, id: \.self) { f in Text(L(f.label)).tag(FilterField?.some(f)) }
                }
                .accessibilityIdentifier("conditionField")
                Picker("Condition", selection: $row.not) {
                    Text("is").tag(false)
                    Text("is not").tag(true)
                }
                .pickerStyle(.segmented)
                .accessibilityIdentifier("conditionNot")
            }
            if row.field != nil {
                Section("Values") {
                    if choices.isEmpty { Text("Nothing to pick").foregroundStyle(.secondary) }
                    ForEach(choices, id: \.value) { c in
                        Button {
                            if row.values.contains(c.value) {
                                row.values.removeAll { $0 == c.value }
                            } else if row.field?.single == true {
                                row.values = [c.value]
                            } else {
                                row.values.append(c.value)
                            }
                        } label: {
                            HStack {
                                Text(verbatim: c.label).foregroundStyle(Color.primary)
                                Spacer()
                                if row.values.contains(c.value) { Image(systemName: "checkmark").foregroundStyle(Color.wbAccent) }
                            }
                        }
                        .accessibilityIdentifier("conditionValue-\(c.value)")
                    }
                }
            }
        }
        .navigationTitle(row.field.map { L($0.label) } ?? "Select filter")
        .navigationBarTitleDisplayMode(.inline)
    }
}
