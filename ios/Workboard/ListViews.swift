import SwiftUI
import WorkboardKit

// A list's Board and Calendar views, as on the Mac: the Board has a column
// per status (drag a card to another column, or use its menu), the Calendar
// a month with each task on the days from its start to its due date, the
// day's tasks below it, and the tasks without a date. The Table is in
// TableViews.swift, the Gantt and Timeline in TimeBarViews.swift.

enum ListMode: String, CaseIterable, Identifiable {
    case list = "List", board = "Board", calendar = "Calendar", gantt = "Gantt", timeline = "Timeline", table = "Table"
    var id: Self { self }
    var icon: String {
        switch self {
        case .list: return "list.bullet"
        case .board: return "rectangle.split.3x1"
        case .calendar: return "calendar"
        case .gantt: return "chart.bar.doc.horizontal"
        case .timeline: return "timeline.selection"
        case .table: return "tablecells"
        }
    }
}

struct BoardView: View {
    @Environment(SyncClient.self) private var client
    let listId: UInt64
    /// Who else looks at the board, their pointers (HereViews.swift).
    @State private var hereLens = HereLens(.board)

    var body: some View {
        let v = client.view
        let tasks = v.tasks(inList: listId)
        ScrollView(.horizontal) {
            // (columns 280 wide, 12 apart, 16 in and 8 down: HereMap.Columns)
            LazyHStack(alignment: .top, spacing: 12) {
                ForEach(v.statuses(forList: listId), id: \.name) { st in
                    BoardColumn(listId: listId, status: st, tasks: tasks.filter { v.status(of: $0).name == st.name })
                }
            }
            .padding(.horizontal)
            .padding(.vertical, 8)
            .background(HereProbe(lens: hereLens))
        }
        .background(Color(.systemGroupedBackground))
        .hereSurface(.board(listId), lens: hereLens)
        .hereEnter(.board(listId))
    }
}

struct BoardColumn: View {
    @Environment(SyncClient.self) private var client
    let listId: UInt64
    let status: StatusView
    let tasks: [TaskView]
    @State private var adding = false
    @State private var newName = ""
    @State private var targeted = false

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 6) {
                StatusDot(status: status, size: 10)
                Text(status.name.uppercased()).font(.caption.weight(.bold))
                Text("\(tasks.count)").font(.caption).foregroundStyle(.secondary)
                Spacer()
                if client.level(ofList: listId) >= .edit {
                    AddButton("Add task to \(status.name)", id: "boardAdd-\(status.name)") { adding = true }
                }
            }
            .padding(.horizontal, 4)
            ScrollView {
                LazyVStack(spacing: 8) {
                    let can = client.canEdit(list: listId)
                    ForEach(tasks) { t in
                        NavigationLink(value: Nav.Route.task(t.id)) { BoardCard(task: t) }
                            .buttonStyle(.plain)
                            .draggableIf(can, String(t.id))
                            .accessibilityIdentifier("card-\(t.id)")
                            .overlay(alignment: .topTrailing) {
                                if can { statusMenu(t) }
                            }
                    }
                    if tasks.isEmpty {
                        Text("No tasks").font(.footnote).foregroundStyle(.tertiary).frame(maxWidth: .infinity).padding(.vertical, 24)
                    }
                }
                .padding(.bottom, 12)
            }
        }
        .padding(10)
        .frame(width: 280)
        .background(RoundedRectangle(cornerRadius: 14, style: .continuous).fill(Color(rgb: status.color).opacity(targeted ? 0.22 : 0.08)))
        .dropDestination(for: String.self) { items, _ in
            guard let id = items.first.flatMap(UInt64.init), client.canEdit(list: listId) else { return false }
            return client.edit { d, me in Edits.setStatus(&d, task: id, to: status.name, me: me, ts: nowTs()) }
        } isTargeted: { targeted = $0 }
        .alert("New task in \(status.name.uppercased())", isPresented: $adding) {
            TextField("Task name", text: $newName).accessibilityIdentifier("boardNewTaskField")
            Button("Cancel", role: .cancel) { newName = "" }
            Button("Add") {
                let name = newName
                newName = ""
                guard !name.isBlank else { return }
                client.edit { d, me in Edits.addTask(&d, list: listId, name: name, assignees: [me], status: status.name, me: me, id: client.newId(), ts: nowTs()) }
            }
        }
    }

    /// The card's status, changed without dragging.
    func statusMenu(_ t: TaskView) -> some View {
        Menu {
            Section("Move to") {
                ForEach(client.view.statuses(forList: listId), id: \.name) { st in
                    Button(st.name.uppercased()) {
                        client.edit { d, me in Edits.setStatus(&d, task: t.id, to: st.name, me: me, ts: nowTs()) }
                    }
                    .disabled(st.name == t.status)
                }
            }
        } label: {
            Image(systemName: "ellipsis").font(.caption.weight(.semibold)).foregroundStyle(.secondary)
                .frame(width: 32, height: 28).contentShape(Rectangle())
        }
        .accessibilityLabel("Move \(t.name)")
        .accessibilityIdentifier("cardMenu-\(t.id)")
    }
}

struct BoardCard: View {
    @Environment(SyncClient.self) private var client
    let task: TaskView

    var body: some View {
        let v = client.view
        VStack(alignment: .leading, spacing: 6) {
            HStack(alignment: .top, spacing: 6) {
                if task.milestone { Image(systemName: "diamond.fill").font(.caption2).foregroundStyle(.secondary) }
                Text(task.name).font(.subheadline.weight(.medium)).foregroundStyle(.primary).multilineTextAlignment(.leading)
                Spacer(minLength: 24)
            }
            if !task.tags.isEmpty {
                Text(task.tags.joined(separator: " · ")).font(.caption2).foregroundStyle(.secondary).lineLimit(1)
            }
            HStack(spacing: 6) {
                ForEach(task.assignees.prefix(3), id: \.self) { a in Avatar(member: v.member(a), size: 18) }
                Spacer()
                if task.priority > 0 {
                    Image(systemName: "flag.fill").font(.caption2).foregroundStyle(task.priority == 1 ? .red : task.priority == 2 ? .orange : task.priority == 3 ? .blue : .secondary)
                }
                if let due = Fmt.due(task) {
                    Text(due).font(.caption2)
                        .foregroundStyle(task.isOverdue(today: dayString(), now: timeString()) && !v.status(of: task).isClosed ? .red : .secondary)
                }
                let subs = v.subtasks(of: task.id).count
                if subs > 0 { Label("\(subs)", systemImage: "arrow.turn.down.right").font(.caption2).foregroundStyle(.secondary) }
            }
        }
        .padding(10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(Color(.secondarySystemGroupedBackground)))
    }
}

/// The days a task covers on a calendar: start to due, or just its due day.
func calendarSpan(_ t: TaskView) -> (String, String)? {
    guard let due = t.due else { return nil }
    if let s = t.start, s <= due { return (s, due) }
    return (due, due)
}

struct CalendarListView: View {
    @Environment(SyncClient.self) private var client
    let listId: UInt64
    @State private var month = CalendarListView.firstOfMonth(Date())
    @State private var selected = dayString()
    @State private var newName = ""
    @FocusState private var adding: Bool

    static func firstOfMonth(_ d: Date) -> Date {
        let cal = Calendar(identifier: .gregorian)
        return cal.date(from: cal.dateComponents([.year, .month], from: d)) ?? d
    }

    var body: some View {
        let v = client.view
        let tasks = v.tasks(inList: listId)
        let cal = Calendar(identifier: .gregorian)
        let lead = cal.component(.weekday, from: month) - 1 // Sunday first, as on the Mac
        let days = cal.range(of: .day, in: .month, for: month)?.count ?? 30
        let cells: [String?] = Array(repeating: nil, count: lead) + (0..<days).map { dayString(cal.date(byAdding: .day, value: $0, to: month)!) }
        let onDay = { (day: String) in tasks.filter { t in calendarSpan(t).map { $0.0 <= day && day <= $0.1 } ?? false } }
        List {
            Section {
                VStack(spacing: 8) {
                    HStack {
                        Button { month = cal.date(byAdding: .month, value: -1, to: month)! } label: { Image(systemName: "chevron.left") }
                            .accessibilityLabel("Previous month").accessibilityIdentifier("prevMonth")
                        Spacer()
                        Text(month.formatted(.dateTime.year().month(.wide))).font(.headline).accessibilityIdentifier("monthTitle")
                        Spacer()
                        Button { month = cal.date(byAdding: .month, value: 1, to: month)! } label: { Image(systemName: "chevron.right") }
                            .accessibilityLabel("Next month").accessibilityIdentifier("nextMonth")
                    }
                    .buttonStyle(.borderless)
                    LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 2), count: 7), spacing: 4) {
                        ForEach(["S", "M", "T", "W", "T", "F", "S"].indices, id: \.self) { i in
                            Text(["S", "M", "T", "W", "T", "F", "S"][i]).font(.caption2.weight(.semibold)).foregroundStyle(.secondary)
                        }
                        ForEach(cells.indices, id: \.self) { i in
                            if let day = cells[i] {
                                DayCell(day: day, tasks: onDay(day), selected: day == selected, today: day == dayString())
                                    .onTapGesture { selected = day }
                                    .accessibilityAddTraits(.isButton)
                                    .accessibilityIdentifier("day-\(day)")
                            } else {
                                Color.clear.frame(height: 40)
                            }
                        }
                    }
                }
                .padding(.vertical, 4)
            }
            Section {
                ForEach(onDay(selected)) { t in
                    NavigationLink(value: Nav.Route.task(t.id)) { TaskRow(task: t) }
                        .accessibilityIdentifier("task-\(t.id)")
                }
                if client.canEdit(list: listId) {
                    TextField("Add task on this day", text: $newName)
                        .focused($adding)
                        .submitLabel(.done)
                        .onSubmit(add)
                        .accessibilityIdentifier("calendarNewTaskField")
                }
            } header: {
                Text(Fmt.due(selected)).accessibilityIdentifier("selectedDay")
            }
            let undated = tasks.filter { $0.due == nil }
            if !undated.isEmpty {
                Section("No date") {
                    ForEach(undated) { t in
                        NavigationLink(value: Nav.Route.task(t.id)) { TaskRow(task: t) }
                            .swipeActions(edge: .leading) {
                                if client.canEdit(list: listId) {
                                    Button("Due \(Fmt.due(selected))") {
                                        client.edit { d, me in Edits.setDue(&d, task: t.id, to: selected, me: me, ts: nowTs()) }
                                    }
                                    .tint(.orange)
                                }
                            }
                    }
                }
            }
        }
    }

    func add() {
        let name = newName.trimmed
        guard !name.isEmpty else { adding = false; return }
        let day = selected
        if client.edit({ d, me in Edits.addTask(&d, list: listId, name: name, assignees: [me], due: day, me: me, id: client.newId(), ts: nowTs()) }) {
            newName = ""
            adding = true
        }
    }
}

private struct DayCell: View {
    @Environment(SyncClient.self) private var client
    let day: String
    let tasks: [TaskView]
    let selected: Bool
    let today: Bool

    var body: some View {
        VStack(spacing: 3) {
            Text(String(Int(day.suffix(2)) ?? 0))
                .font(.subheadline.weight(today ? .bold : .regular))
                .foregroundStyle(selected ? Color.white : today ? Color.accentColor : Color.primary)
                .frame(width: 30, height: 30)
                .background(Circle().fill(selected ? Color.accentColor : Color.clear))
            HStack(spacing: 2) {
                ForEach(tasks.prefix(3)) { t in
                    Circle().fill(Color(rgb: client.view.status(of: t).color)).frame(width: 5, height: 5)
                }
            }
            .frame(height: 5)
        }
        .frame(maxWidth: .infinity, minHeight: 40)
        .contentShape(Rectangle())
        .accessibilityLabel("\(day), \(tasks.count) tasks")
    }
}

extension View {
    /// Dragged to another place only where it may be changed.
    @ViewBuilder func draggableIf(_ on: Bool, _ payload: String) -> some View {
        if on { draggable(payload) } else { self }
    }
}
