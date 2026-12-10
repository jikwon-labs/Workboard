import SwiftUI
import UniformTypeIdentifiers
import WorkboardKit

/// A space's lists and folders, and its menu (statuses, rename, colour,
/// archive, Share & permissions). Where the space is shared with me at less
/// than Full the menu holds what I may still do (limited_space_menu).
struct SpaceDetailView: View {
    @Environment(SyncClient.self) private var client
    @Environment(\.dismiss) private var dismiss
    let spaceId: UInt64
    @State private var prompt: NamePrompt?
    @State private var sharing = false
    /// Color & Icon is open.
    @State private var styling: UInt64?

    var body: some View {
        let v = client.view
        if let s = v.spaces.first(where: { $0.id == spaceId }) {
            let level = client.level(ofSpace: s.id)
            let canEdit = client.canEdit && level >= .edit
            List {
                if level < .edit {
                    Section {
                        LevelBadge(level: level)
                    }
                    .listRowBackground(Color.clear)
                    .listRowInsets(EdgeInsets(top: 0, leading: 8, bottom: 0, trailing: 8))
                }
                SpaceOverviewCards(space: s)
                if !s.lists.isEmpty && cards("Lists") {
                    Section {
                        ForEach(s.lists) { l in listLink(l) }
                    } header: {
                        CalmHeader("Lists")
                    }
                }
                ForEach(cards("Folders") ? s.folders : []) { f in
                    Section {
                        ForEach(f.lists) { l in listLink(l) }
                    } header: {
                        HStack {
                            Label { CalmHeader(verbatim: f.name) } icon: { Image(systemName: "folder") }
                                .foregroundStyle(.secondary)
                            Spacer()
                            Menu {
                                FavoriteButton(place: .folder(f.id))
                                if canEdit {
                                    Button { prompt = .newList(space: s.id, folder: f.id) } label: { Label("New list", systemImage: "plus") }
                                    Button { prompt = .renameFolder(f.id) } label: { Label("Rename", systemImage: "pencil") }
                                    Button(role: .destructive) {
                                        client.edit { d, _ in Edits.setFolderArchived(&d, folder: f.id, true) }
                                    } label: { Label("Archive", systemImage: "archivebox") }
                                }
                            } label: {
                                Image(systemName: "ellipsis")
                            }
                            .accessibilityLabel("Folder \(f.name)")
                            .accessibilityIdentifier("folderMenu-\(f.id)")
                        }
                    }
                }
                if s.lists.isEmpty && s.folders.allSatisfy({ $0.lists.isEmpty }) {
                    EmptyNote(title: "No lists in this space", systemImage: "list.bullet").listRowBackground(Color.clear)
                }
                if level == .edit {
                    Section {
                    } footer: {
                        Text(LevelBadge.editNote).accessibilityIdentifier("spaceLevelNote")
                    }
                }
            }
            .calmList()
            .navigationTitle(s.privateOwner != nil ? String(localized: "Personal") : s.name)
            .toolbarRole(.editor)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Menu {
                        FavoriteButton(place: .space(s.id))
                        OverviewCardsMenu()
                        if level >= .edit {
                            Button { prompt = .newList(space: s.id, folder: nil) } label: { Label("New list", systemImage: "list.bullet") }
                                .accessibilityIdentifier("newListButton")
                            Button { prompt = .newFolder(s.id) } label: { Label("New folder", systemImage: "folder.badge.plus") }
                                .accessibilityIdentifier("newFolderButton")
                        }
                        if level >= .full {
                            NavigationLink(value: Nav.Route.statuses(s.id)) { Label("Edit statuses", systemImage: "circle.dashed") }
                                .accessibilityIdentifier("editStatusesButton")
                        }
                        if s.privateOwner == nil {
                            if level >= .full {
                                Button { prompt = .renameSpace(s.id) } label: { Label("Rename space", systemImage: "pencil") }
                                Button { styling = s.id } label: { Label("Color & Icon", systemImage: "paintpalette") }
                                    .accessibilityIdentifier("spaceLookButton")
                            }
                            Button { sharing = true } label: { Label("Share & permissions", systemImage: "person.2") }
                                .accessibilityIdentifier("shareSpaceButton")
                            if level >= .full {
                                Button(role: .destructive) {
                                    if client.edit({ d, _ in Edits.setSpaceArchived(&d, space: s.id, true) }) { dismiss() }
                                } label: { Label("Archive space", systemImage: "archivebox") }
                            }
                        }
                    } label: {
                        Image(systemName: "ellipsis.circle")
                    }
                    .accessibilityLabel("Space menu")
                    .accessibilityIdentifier("spaceMenu")
                }
            }
            .namePrompt($prompt)
            .sheet(isPresented: $sharing) { SpaceSharingView(spaceId: s.id) }
            .spaceLookSheet($styling)
        } else {
            EmptyNote(title: "This space is gone", systemImage: "square.grid.2x2")
        }
    }

    /// Whether an Overview card is on (Customize in the space's menu).
    func cards(_ card: String) -> Bool { client.data.map { OverviewCards.shows($0, card) } ?? true }

    func listLink(_ l: ListView) -> some View {
        NavigationLink(value: Nav.Route.list(l.id)) {
            let tasks = client.view.tasks(inList: l.id).filter { $0.parent == nil }
            let open = tasks.filter { !client.view.status(of: $0).isClosed }.count
            HStack(spacing: 14) {
                ProgressRing(done: tasks.isEmpty ? 0 : Double(tasks.count - open) / Double(tasks.count)).frame(width: 26)
                Text(l.name).font(.system(size: 17))
                Spacer()
                Text("\(open)").foregroundStyle(.secondary).monospacedDigit()
            }
            .frame(minHeight: 30)
        }
        .accessibilityIdentifier("list-\(l.id)")
        .contextMenu {
            FavoriteButton(place: .list(l.id))
            if client.canEdit(list: l.id) {
                Button { prompt = .renameList(l.id) } label: { Label("Rename", systemImage: "pencil") }
                Button {
                    let id = client.newId()
                    client.edit { d, _ in Edits.saveListAsTemplate(&d, list: l.id, id: id) }
                } label: { Label("Save as template", systemImage: "square.on.square") }
                Button(role: .destructive) {
                    client.edit { d, _ in Edits.setListArchived(&d, list: l.id, true) }
                } label: { Label("Archive", systemImage: "archivebox") }
            }
        }
    }
}

struct ListTasksView: View {
    @Environment(SyncClient.self) private var client
    let listId: UInt64
    /// List, Board or Calendar, remembered per list on this phone.
    @State private var mode: ListMode = .list
    /// The CSV file being saved (Export to CSV), while the Files sheet is up.
    @State private var exporting: CsvFile?
    @State private var importing = false
    /// "Imported 3 tasks into Website", or why nothing was.
    @State private var imported: String?
    /// The list's view settings, for Show closed tasks in the Table, Gantt
    /// and Timeline (the List view has its own in its options).
    private let viewPrefs: ListViewPrefs

    init(listId: UInt64) {
        self.listId = listId
        viewPrefs = ListViewPrefs(listId)
    }

    var body: some View {
        let name = client.view.list(listId)?.name ?? String(localized: "List")
        titled(name)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Menu {
                        Picker("View", selection: $mode) {
                            ForEach(ListMode.allCases) { m in Label(L(m.rawValue), systemImage: m.icon).tag(m) }
                        }
                    } label: {
                        Image(systemName: mode.icon)
                    }
                    .accessibilityLabel("View")
                    .accessibilityIdentifier("viewModeMenu")
                }
                ToolbarItem(placement: .topBarTrailing) {
                    Menu {
                        FavoriteButton(place: .list(listId))
                        // the Mac's "Closed" chip over every view (prefs.show_closed)
                        if [.table, .gantt, .timeline].contains(mode) {
                            Toggle(isOn: viewPrefs.showClosed) { Label("Show closed tasks", systemImage: "checkmark.circle") }
                                .accessibilityIdentifier("viewShowClosed")
                        }
                        Button { exporting = CsvFile(text: Csv.text(Csv.tasks(inList: listId, view: client.view), view: client.view)) } label: {
                            Label("Export to CSV", systemImage: "square.and.arrow.up")
                        }
                        .accessibilityIdentifier("exportCsvButton")
                        Button { importing = true } label: { Label("Import from CSV", systemImage: "square.and.arrow.down") }
                            .disabled(!client.canEdit(list: listId))
                            .accessibilityIdentifier("importCsvButton")
                    } label: {
                        Image(systemName: "ellipsis.circle")
                    }
                    .accessibilityLabel("List menu")
                    .accessibilityIdentifier("listMenu")
                }
            }
            .notesRecent(client, "list:\(listId)")
            .fileExporter(isPresented: Binding(isPresent: $exporting), document: exporting, contentType: .commaSeparatedText, defaultFilename: Csv.fileName(today: dayString())) { _ in exporting = nil }
            .fileImporter(isPresented: $importing, allowedContentTypes: [.commaSeparatedText, .plainText]) { result in importCsv(result) }
            .alert(imported ?? "", isPresented: Binding(isPresent: $imported)) { Button("OK") {} }
            .onAppear { mode = ListMode(rawValue: UserDefaults.standard.string(forKey: "listMode-\(listId)") ?? "") ?? .list }
            .onChange(of: mode) { UserDefaults.standard.set(mode.rawValue, forKey: "listMode-\(listId)") }
            // following someone onto this list's board (HereViews.swift) switches to it
            .onReceive(NotificationCenter.default.publisher(for: .hereShowBoard)) { n in
                if n.object as? UInt64 == listId { mode = .board }
            }
    }

    /// The list view draws its title in the page; the others keep it in the bar.
    @ViewBuilder func titled(_ name: String) -> some View {
        if mode == .list {
            TaskListBody(listId: listId).calmBar(name)
        } else {
            let level = client.level(ofList: listId)
            content.navigationTitle(name).navigationBarTitleDisplayMode(.inline).toolbarRole(.editor)
                .safeAreaInset(edge: .top, spacing: 0) {
                    if level < .edit {
                        HStack {
                            LevelBadge(level: level)
                            Spacer()
                        }
                        .padding(.horizontal, 16)
                        .padding(.vertical, 6)
                        .background(.bar)
                    }
                }
        }
    }

    @ViewBuilder var content: some View {
        switch mode {
        case .list: TaskListBody(listId: listId)
        case .board: BoardView(listId: listId)
        case .calendar: CalendarListView(listId: listId)
        case .gantt: BarsView(listId: listId, lanes: false)
        case .timeline: BarsView(listId: listId, lanes: true)
        case .table: TableListView(listId: listId)
        }
    }

    /// Import from CSV (import_csv): the file's rows become tasks in this list.
    func importCsv(_ result: Result<URL, Error>) {
        guard case .success(let url) = result else { return }
        let opened = url.startAccessingSecurityScopedResource()
        defer { if opened { url.stopAccessingSecurityScopedResource() } }
        guard let data = try? Data(contentsOf: url), let text = String(data: data, encoding: .utf8) ?? String(data: data, encoding: .isoLatin1) else {
            imported = String(localized: "Couldn't read \(url.lastPathComponent)")
            return
        }
        var n = 0
        client.edit { d, me in n = Csv.importTasks(&d, text: text, list: listId, me: me, ts: nowTs()) { client.newId() } }
        imported = String(localized: "Imported \(n) tasks into \(client.view.list(listId)?.name ?? "")")
    }
}

struct TaskDetailView: View {
    @Environment(SyncClient.self) private var client
    @Environment(\.dismiss) private var dismiss
    let taskId: UInt64
    @State private var confirmDelete = false
    @State private var name = ""
    @State private var desc = ""
    @State private var loaded = false
    @State private var newSubtask = ""
    @State private var newCheck = ""
    /// Counts comments sent here, to bring the newest into view (the
    /// subtask and checklist sections can push Activity below the fold).
    @State private var commented = 0
    @FocusState private var focus: Field?
    @State private var sheet: Sheet?
    /// The checklist item being renamed: its place and text when Rename was picked.
    @State private var renaming: CheckRef?
    @State private var renameText = ""
    /// The AI writing the description or suggesting subtasks, while it shows.
    @State private var aiRequest: AIRequest?
    /// More details (tags, dates, custom fields, links, files, time) open,
    /// remembered on this phone.
    @AppStorage("task.detailsOpen") private var detailsOpen = false
    /// The description was tapped to write in it (it read with its links
    /// named until then).
    @State private var editingDesc = false

    enum Sheet: Identifiable { case move, parent, remind; var id: Self { self } }

    enum Field { case name, desc, subtask, check }

    var body: some View {
        let v = client.view
        if let t = v.tasks.first(where: { $0.id == taskId }) {
            let level = client.level(ofList: t.listId)
            let can = client.canEdit && level >= .edit
            ScrollViewReader { proxy in
                Form {
                    // the name and its notes
                    Section {
                        HStack(alignment: .top, spacing: 8) {
                            TaskCheck(task: t)
                                .padding(.top, -6)
                            TextField("Task name", text: $name, axis: .vertical)
                                .font(.system(size: 22, weight: .bold))
                                .focused($focus, equals: .name)
                                .disabled(!can)
                                .submitLabel(.done)
                                .onChange(of: name) {
                                    // a return key ends the edit, like the Mac app's one-line name
                                    if name.contains("\n") {
                                        name = name.replacingOccurrences(of: "\n", with: "")
                                        focus = nil
                                    }
                                }
                                .accessibilityIdentifier("taskName")
                        }
                        if !editingDesc && focus != .desc && DocLinks.has(desc) {
                            // links to docs (typed with "[[") read as the doc's
                            // name and open it; a tap elsewhere writes in it
                            LinkedText(text: desc)
                                .font(.system(size: 15))
                                .frame(maxWidth: .infinity, minHeight: 40, alignment: .topLeading)
                                .padding(.leading, 38)
                                .contentShape(Rectangle())
                                .onTapGesture { if can { editingDesc = true } }
                                .accessibilityIdentifier("taskDescriptionText")
                        } else {
                            TextField("Add a description", text: $desc, axis: .vertical)
                                .font(.system(size: 15))
                                .lineLimit(2...)
                                .padding(.leading, 38)
                                .focused($focus, equals: .desc)
                                .disabled(!can)
                                .accessibilityIdentifier("taskDescription")
                                .onAppear { if editingDesc { DispatchQueue.main.async { focus = .desc } } }
                                .onChange(of: focus) { if focus != .desc { editingDesc = false } }
                        }
                        if focus == .desc {
                            // "[[" lists the docs to link
                            DocLinkSuggestions(text: $desc)
                                .padding(.leading, 34)
                        }
                        if can && client.aiOffered {
                            Menu {
                                AIWriteRows(actions: AI.descriptionActions(desc)) { how in
                                    save(t)
                                    focus = nil
                                    aiRequest = AIRequest(ask: .write(how: how, text: desc, title: name.trimmed.isEmpty ? t.name : name.trimmed),
                                                          title: NSLocalizedString(AI.actionLabel(how), comment: ""),
                                                          use: .description(t.id, was: desc, how: how, done: {}))
                                }
                            } label: {
                                Label("Write with AI", systemImage: "sparkles")
                                    .font(.subheadline.weight(.medium))
                                    .foregroundStyle(AIColors.violet)
                                    // the whole row opens it: since iOS 27 a
                                    // menu in a list row answers only on its label
                                    .frame(maxWidth: .infinity, alignment: .leading)
                                    .contentShape(Rectangle())
                            }
                            .accessibilityHint("Improve, shorten, translate or continue the writing with AI")
                            .accessibilityIdentifier("descriptionAI")
                        }
                    } header: {
                        if level < .edit { LevelBadge(level: level).textCase(nil) }
                    }
                    // when, where, who, how urgent
                    TaskPropertiesSection(task: t, can: can)
                    if !t.checklist.isEmpty || can {
                        Section {
                            ChecklistRows(task: t, can: can) { i, text in renameText = text; renaming = CheckRef(index: i, text: text) }
                            if can {
                                TextField(t.checklist.isEmpty ? "Create checklist" : "Add item", text: $newCheck)
                                    .focused($focus, equals: .check)
                                    .submitLabel(.done)
                                    .onSubmit { addCheck(t) }
                                    .accessibilityIdentifier("newCheckItemField")
                            }
                        } header: {
                            HStack {
                                CalmHeader("Checklist")
                                if !t.checklist.isEmpty {
                                    Text("\(t.checklist.filter(\.done).count)/\(t.checklist.count)")
                                        .font(.system(size: 13, weight: .semibold))
                                        .foregroundStyle(.secondary)
                                        .monospacedDigit()
                                        .accessibilityIdentifier("checklistCount")
                                }
                            }
                        }
                    }
                    let subs = v.subtasks(of: t.id)
                    if !subs.isEmpty || can {
                        Section {
                            ForEach(subs) { s in
                                NavigationLink(value: Nav.Route.task(s.id)) { TaskRow(task: s) }
                                    .accessibilityIdentifier("subtask-\(s.id)")
                            }
                            if can {
                                TextField("Add subtask", text: $newSubtask)
                                    .focused($focus, equals: .subtask)
                                    .submitLabel(.done)
                                    .onSubmit { addSubtask(t) }
                                    .accessibilityIdentifier("newSubtaskField")
                                if client.aiOffered {
                                    Button {
                                        save(t)
                                        focus = nil
                                        aiRequest = AIRequest(ask: .subtasks(name: name.trimmed.isEmpty ? t.name : name.trimmed, description: desc),
                                                              title: String(localized: "Suggested subtasks"), use: .subtasks(t.id))
                                    } label: {
                                        Label("Suggest subtasks", systemImage: "sparkles")
                                            .foregroundStyle(AIColors.violet)
                                    }
                                    .accessibilityIdentifier("suggestSubtasks")
                                }
                            }
                        } header: {
                            CalmHeader("Subtasks")
                        }
                    }
                    // the rest, folded away until asked for
                    Section {
                        Button {
                            withAnimation(.easeOut(duration: 0.15)) { detailsOpen.toggle() }
                        } label: {
                            HStack {
                                Text("More details").foregroundStyle(.primary)
                                Spacer()
                                if !detailsOpen, let sum = detailsSummary(t) {
                                    Text(verbatim: sum).font(.system(size: 14)).foregroundStyle(.secondary).lineLimit(1)
                                }
                                Image(systemName: "chevron.right")
                                    .font(.system(size: 12, weight: .bold))
                                    .foregroundStyle(.secondary)
                                    .rotationEffect(.degrees(detailsOpen ? 90 : 0))
                            }
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityValue(detailsOpen ? "Shown" : "Hidden")
                        .accessibilityIdentifier("taskDetailsToggle")
                    } footer: {
                        if !detailsOpen { Text("Tags, dates, custom fields, links, files and time") }
                    }
                    if detailsOpen {
                        TaskDetailsSection(task: t, can: can)
                        CustomFieldsSection(task: t, can: can)
                        RelationshipsSection(task: t, can: can)
                        TaskAttachmentsSection(task: t, can: can)
                        if v.apps.timeTracking {
                            TimeSection(task: t, can: can)
                        }
                    }
                    TaskActivitySection(task: t)
                }
                .scrollContentBackground(.hidden)
                .background(Calm.page)
                .onChange(of: commented) {
                    withAnimation { proxy.scrollTo("latestActivity", anchor: .top) }
                }
            }
            .safeAreaInset(edge: .bottom, spacing: 0) {
                // (shared with me to view only: no comments either)
                if level >= .comment {
                    Composer(placeholder: "Comment") { text, picked in
                        let ok = client.edit { d, me in Edits.addComment(&d, task: t.id, text: text, picked: picked, me: me, ts: nowTs()) }
                        if ok { commented += 1 }
                        return ok
                    }
                }
            }
            .calmBar(String(localized: "Task"))
            .notesRecent(client, "task:\(taskId)")
            .toolbar {
                if focus != nil {
                    ToolbarItem(placement: .topBarTrailing) {
                        Button("Done") { focus = nil }.accessibilityIdentifier("taskDone")
                    }
                } else {
                    ToolbarItem(placement: .topBarTrailing) {
                        Menu {
                            StarButton(key: Favorites.taskKey(t.id))
                            if can {
                                Button {
                                    client.edit { d, me in Edits.duplicateTask(&d, task: t.id, me: me, ts: nowTs()) { client.newId() } }
                                } label: { Label("Duplicate", systemImage: "plus.square.on.square") }
                                    .accessibilityIdentifier("duplicateTaskButton")
                            }
                            Button { sheet = .remind } label: { Label("Remind me", systemImage: "alarm") }
                                .accessibilityIdentifier("remindTaskButton")
                            if can {
                                Button { sheet = .move } label: { Label("Move to...", systemImage: "arrow.right.square") }
                                    .accessibilityIdentifier("moveTaskButton")
                                Button { sheet = .parent } label: { Label("Make subtask of...", systemImage: "arrow.turn.down.right") }
                                    .accessibilityIdentifier("makeSubtaskButton")
                                if t.parent != nil {
                                    Button {
                                        client.edit { d, me in Edits.setParent(&d, task: t.id, to: nil, me: me, ts: nowTs()) }
                                    } label: { Label("Make top-level task", systemImage: "arrow.turn.left.up") }
                                        .accessibilityIdentifier("makeTopLevelButton")
                                }
                                Button {
                                    loaded = false
                                    if client.edit({ d, me in Edits.setArchived(&d, task: t.id, true, me: me, ts: nowTs()) }) { dismiss() }
                                } label: { Label("Archive", systemImage: "archivebox") }
                                    .accessibilityIdentifier("archiveTaskButton")
                            }
                            // (one I made I may delete wherever I see it)
                            if client.canDelete(task: t) {
                                Button(role: .destructive) { confirmDelete = true } label: { Label("Delete task", systemImage: "trash") }
                                    .accessibilityIdentifier("deleteTaskButton")
                            }
                        } label: {
                            Image(systemName: "ellipsis")
                        }
                        .disabled(!client.canEdit)
                        .accessibilityLabel("More")
                        .accessibilityIdentifier("taskMoreMenu")
                        // by the More button on an iPad
                        .quickSheet(item: $sheet, width: 380, height: sheet == .remind ? 165 : sheet == .move ? ListPickerSheet.height(client) : 520) { which in
                            switch which {
                            case .move:
                                ListPickerSheet(current: t.listId) { list in
                                    client.edit { d, me in Edits.moveTasks(&d, ids: [t.id], to: list, me: me, ts: nowTs()) }
                                }
                            case .parent:
                                TaskPickerSheet(title: String(localized: "Make subtask of"), tasks: v.parentCandidates(for: t.id)) { p in
                                    client.edit { d, me in Edits.setParent(&d, task: t.id, to: p, me: me, ts: nowTs()) }
                                }
                            case .remind:
                                NewReminderView(task: t)
                            }
                        }
                    }
                }
            }
            // files dragged in from another app beside it (iPad) join the task
            .fileDrop(enabled: can && client.state.isConnected) { url in attachFile(url, toTask: t.id, client: client) }
            .sheet(item: $aiRequest) { AIResultSheet(request: $0) }
            .alert("Rename item", isPresented: Binding(isPresent: $renaming)) {
                TextField("Item", text: $renameText).accessibilityIdentifier("renameCheckField")
                Button("Cancel", role: .cancel) { renaming = nil }
                Button("Save") {
                    // the item where it is now (gone meanwhile: nothing to rename)
                    if let i = renaming?.find(in: client.view.tasks.first { $0.id == t.id }?.checklist ?? []) {
                        client.edit { d, _ in Edits.renameCheckItem(&d, task: t.id, index: i, to: renameText, ts: nowTs()) }
                    }
                    renaming = nil
                }
            }
            .confirmationDialog("Delete this task?", isPresented: $confirmDelete, titleVisibility: .visible) {
                Button("Delete", role: .destructive) {
                    loaded = false // nothing left to save
                    if client.trashTask(t.id) { dismiss() }
                }
                .accessibilityIdentifier("confirmDeleteTask")
            } message: {
                Text(client.view.subtasks(of: t.id).isEmpty ? "It's removed for everyone. You can restore it from Trash in Settings." : "It's removed for everyone, with its subtasks. You can restore it from Trash in Settings.")
            }
            .onAppear {
                if !loaded { name = t.name; desc = t.description; loaded = true }
            }
            .onChange(of: focus) { old, _ in
                // save when leaving a field
                if old == .name { save(t) }
                if old == .desc { save(t) }
            }
            .onChange(of: t.name) { if focus != .name { name = t.name } }
            .onChange(of: t.description) { if focus != .desc { desc = t.description } }
            .onDisappear { save(t) }
            .saveOnLeavingApp(client) { save(t) }
        } else {
            EmptyNote(title: "This task is gone", systemImage: "checklist")
        }
    }

    /// What More details holds, while it is folded: "2 files · 1h 20m".
    func detailsSummary(_ t: TaskView) -> String? {
        var parts: [String] = []
        if !t.tags.isEmpty { parts.append(t.tags.count == 1 ? String(localized: "1 tag") : String(localized: "\(t.tags.count) tags")) }
        let links = t.linked.count + t.waitingOn.count
        if links > 0 { parts.append(links == 1 ? String(localized: "1 link") : String(localized: "\(links) links")) }
        if !t.attachments.isEmpty { parts.append(t.attachments.count == 1 ? String(localized: "1 file") : String(localized: "\(t.attachments.count) files")) }
        let mins = t.timeEntries.reduce(0) { $0 + Int(max(0, $1.end - $1.start) / 60) }
        if mins > 0 { parts.append(Duration.seconds(mins * 60).formatted(.units(allowed: [.hours, .minutes], width: .abbreviated))) }
        return parts.isEmpty ? nil : parts.joined(separator: " · ")
    }

    /// Like the Mac app's "Add subtask": in the parent's list, under it.
    func addSubtask(_ t: TaskView) {
        let n = newSubtask.trimmed
        guard !n.isEmpty else { focus = nil; return }
        let id = client.newId()
        if client.edit({ d, me in Edits.addTask(&d, list: t.listId, name: n, assignees: [], parent: t.id, me: me, id: id, ts: nowTs()) }) {
            newSubtask = ""
            focus = .subtask // keep typing the next one
        }
    }

    func addCheck(_ t: TaskView) {
        guard !newCheck.isBlank else { focus = nil; return }
        if client.edit({ d, _ in Edits.addCheckItem(&d, task: t.id, text: newCheck, ts: nowTs()) }) {
            newCheck = ""
            focus = .check
        }
    }

    @discardableResult
    func save(_ t: TaskView) -> Bool {
        guard loaded else { return false }
        let n = name.trimmed
        let nameChanged = !n.isEmpty && n != t.name
        let descChanged = desc != t.description
        guard nameChanged || descChanged else { return false }
        let ok = client.edit { d, me in
            if nameChanged { Edits.rename(&d, task: t.id, to: n, me: me, ts: nowTs()) }
            if descChanged { Edits.setDescription(&d, task: t.id, to: desc, me: me, ts: nowTs()) }
        }
        if !ok {
            name = t.name
            desc = t.description
        }
        return ok
    }
}

/// A task's status, Mark complete, assignees, due date and priority.
struct TaskPropertiesSection: View {
    @Environment(SyncClient.self) private var client
    let task: TaskView
    let can: Bool

    var body: some View {
        let v = client.view
        let t = task
        let status = v.status(of: t)
        Section {
            Menu {
                ForEach(v.statuses(forList: t.listId), id: \.name) { st in
                    Button {
                        client.edit { d, me in Edits.setStatus(&d, task: t.id, to: st.name, me: me, ts: nowTs()) }
                    } label: {
                        CheckedLabel(st.name.uppercased(), checked: st.name == t.status)
                    }
                }
            } label: {
                LabeledContent("Status") {
                    HStack(spacing: 6) {
                        StatusDot(status: status, size: 10)
                        Text(status.name.uppercased()).font(.subheadline.weight(.semibold)).foregroundStyle(Color(rgb: status.color))
                    }
                }
            }
            .disabled(!can)
            .accessibilityIdentifier("statusMenu")
            Button {
                client.edit { d, me in Edits.setDone(&d, task: t.id, done: !status.isClosed, me: me, ts: nowTs()) }
            } label: {
                Label(status.isClosed ? "Reopen" : "Mark complete", systemImage: status.isClosed ? "arrow.uturn.backward.circle" : "checkmark.circle")
            }
            .disabled(!can)
            .accessibilityIdentifier("completeButton")
            Menu {
                ForEach(v.activeMembers) { m in
                    Button {
                        client.edit { d, me in Edits.toggleAssignee(&d, task: t.id, member: m.id, me: me, ts: nowTs()) }
                    } label: {
                        CheckedLabel(m.name, checked: t.assignees.contains(m.id))
                    }
                }
            } label: {
                LabeledContent("Assignees") {
                    Text(t.assignees.isEmpty ? String(localized: "None") : t.assignees.compactMap { v.member($0)?.name }.joined(separator: ", "))
                        .lineLimit(1)
                }
            }
            .disabled(!can)
            .accessibilityIdentifier("assigneeMenu")
            DueRow(task: t, enabled: can)
            if let l = v.list(t.listId) {
                let sp = v.space(ofList: l.id)
                LabeledContent("List") {
                    Text(verbatim: sp.map { "\($0.privateOwner != nil ? String(localized: "Personal") : $0.name) · \(l.name)" } ?? l.name).lineLimit(1)
                }
            }
            if v.apps.priorities {
            Menu {
                ForEach(0..<5) { p in
                    Button {
                        client.edit { d, me in Edits.setPriority(&d, task: t.id, to: p, me: me, ts: nowTs()) }
                    } label: {
                        CheckedLabel(L(Edits.priorityLabels[p]), checked: t.priority == p)
                    }
                }
            } label: {
                LabeledContent("Priority") {
                    // not a Label: in a menu row it made the row run on far below its text
                    HStack(spacing: 6) {
                        Image(systemName: t.priority == 0 ? "flag" : "flag.fill")
                        Text(L(Edits.priorityLabels[min(max(t.priority, 0), 4)]))
                    }
                    .foregroundStyle(priorityColor(t.priority))
                }
            }
            .disabled(!can)
            .accessibilityIdentifier("priorityMenu")
            }
        }
    }

    func priorityColor(_ p: Int) -> Color {
        switch p {
        case 1: return .red
        case 2: return .orange
        case 3: return .blue
        default: return .secondary
        }
    }
}

/// A task's checklist items: tap to tick, long-press to rename, assign or
/// turn into a subtask, swipe to delete.
struct ChecklistRows: View {
    @Environment(SyncClient.self) private var client
    let task: TaskView
    let can: Bool
    /// Rename item `i` (its text now).
    let rename: (Int, String) -> Void

    /// Change item `i` as drawn (`text`), found again first: a teammate may
    /// have removed an item before it while its menu or swipe showed, and
    /// its place is another item's by now. Nothing when it is gone.
    func change(_ i: Int, _ text: String, _ edit: @escaping (inout JSON, _ at: Int, _ now: CheckItemView, _ me: UInt64) -> Void) {
        let ref = CheckRef(index: i, text: text)
        client.edit { d, me in
            guard let (at, now) = Edits.checkItem(d, task: task.id, ref) else { return }
            edit(&d, at, now, me)
        }
    }

    var body: some View {
        let v = client.view
        let t = task
        ForEach(Array(t.checklist.enumerated()), id: \.offset) { i, item in
            Button {
                change(i, item.text) { d, at, now, _ in Edits.setCheckItem(&d, task: t.id, index: at, done: !now.done, ts: nowTs()) }
            } label: {
                HStack(spacing: 10) {
                    Image(systemName: item.done ? "checkmark.circle.fill" : "circle")
                        .foregroundStyle(item.done ? Color.green : Color.secondary)
                    Text(item.text)
                        .strikethrough(item.done)
                        .foregroundStyle(item.done ? .secondary : .primary)
                    Spacer(minLength: 0)
                    if let who = item.assignee, let m = v.member(who) {
                        Avatar(member: m, size: 20)
                    }
                }
            }
            .disabled(!can)
            .accessibilityLabel(item.text)
            .accessibilityValue(item.done ? "Done" : "Not done")
            .accessibilityIdentifier("checkItem-\(i)")
            .contextMenu {
                if can {
                    Button { rename(i, item.text) } label: { Label("Rename", systemImage: "pencil") }
                    Menu {
                        Button("Nobody") { change(i, item.text) { d, at, _, _ in Edits.setCheckAssignee(&d, task: t.id, index: at, to: nil, ts: nowTs()) } }
                        ForEach(v.activeMembers) { m in
                            Button {
                                change(i, item.text) { d, at, _, _ in Edits.setCheckAssignee(&d, task: t.id, index: at, to: m.id, ts: nowTs()) }
                            } label: {
                                CheckedLabel(m.name, checked: item.assignee == m.id)
                            }
                        }
                    } label: { Label("Assign", systemImage: "person") }
                    Button {
                        let id = client.newId()
                        change(i, item.text) { d, at, _, me in Edits.checkItemToSubtask(&d, task: t.id, index: at, me: me, id: id, ts: nowTs()) }
                    } label: { Label("Convert to subtask", systemImage: "arrow.turn.down.right") }
                }
            }
            .deleteSwipe(can) {
                change(i, item.text) { d, at, _, _ in Edits.removeCheckItem(&d, task: t.id, index: at, ts: nowTs()) }
            }
        }
    }
}

/// The newest 30 lines of a task's activity, newest first.
struct TaskActivitySection: View {
    @Environment(SyncClient.self) private var client
    let task: TaskView

    var body: some View {
        let v = client.view
        let t = task
        Section {
            ForEach(Array(t.activity.suffix(30).reversed().enumerated()), id: \.offset) { i, a in
                HStack(alignment: .top, spacing: 10) {
                    Avatar(member: v.member(a.author), size: 22)
                    VStack(alignment: .leading, spacing: 2) {
                        if a.comment {
                            Text(v.member(a.author)?.name ?? String(localized: "Someone")).font(.caption.weight(.semibold))
                        }
                        // a comment's links read as what they point to and open it
                        Group {
                            if a.comment { LinkedText(text: a.text) } else { Text(verbatim: History.line(who: v.member(a.author)?.name ?? String(localized: "Someone"), text: a.text)) }
                        }
                            .font(.subheadline)
                            .foregroundStyle(a.comment ? .primary : .secondary)
                        Text(Fmt.relative(a.ts)).font(.caption2).foregroundStyle(.tertiary)
                    }
                }
                .id(i == 0 ? "latestActivity" : "activity-\(i)")
            }
        } header: {
            CalmHeader("Comments and activity")
        }
    }
}

/// Due date: a date picker plus "No date".
struct DueRow: View {
    @Environment(SyncClient.self) private var client
    let task: TaskView
    let enabled: Bool
    @State private var picking = false

    var body: some View {
        Button { picking = true } label: {
            LabeledContent("Due") {
                Text(Fmt.due(task) ?? String(localized: "None"))
                    .foregroundStyle(task.isOverdue(today: dayString(), now: timeString()) ? .red : .secondary)
            }
        }
        .foregroundStyle(.primary)
        .disabled(!enabled)
        .accessibilityIdentifier("dueButton")
        .quickSheet(isPresented: $picking, width: 360, height: 405) {
            DuePicker(task: task).presentationDetents([.medium, .large])
        }
    }
}

private struct DuePicker: View {
    @Environment(SyncClient.self) private var client
    @Environment(\.dismiss) private var dismiss
    let task: TaskView
    @State private var date = Date()

    var body: some View {
        NavigationStack {
            DatePicker("Due", selection: $date, displayedComponents: .date)
                .datePickerStyle(.graphical)
                .padding(.horizontal)
                .navigationTitle("Due date")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button("No date") { set(nil) }.disabled(task.due == nil)
                    }
                    ToolbarItem(placement: .confirmationAction) {
                        Button("Set") { set(dayString(date)) }.accessibilityIdentifier("dueSet")
                    }
                }
                .onAppear {
                    if let d = task.due.flatMap(DayFormat.date(fromDay:)) { date = d }
                }
        }
    }

    func set(_ day: String?) {
        client.edit { d, me in Edits.setDue(&d, task: task.id, to: day, me: me, ts: nowTs()) }
        dismiss()
    }
}
