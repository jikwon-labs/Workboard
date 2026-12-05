import SwiftUI
import WorkboardKit

// The Planner (Tools), as on the Mac (planner in src/app/pages.rs): my open
// tasks over one week, a box a day, and "To schedule" for those without a
// due date. Hold a task and drag it onto a day to make that its due date, or
// onto "To schedule" to take the date off; each task's menu does the same
// without dragging. Overdue tasks from before the week show on today. "Add
// task" under a day adds a task for me due that day. On a phone the boxes go
// one under another; on a wide iPad they stand side by side like the Mac's.

struct PlannerView: View {
    @Environment(SyncClient.self) private var client
    @Environment(\.horizontalSizeClass) private var sizeClass
    @State private var week = dayString()
    @State private var jump = 0
    @State private var addingOn: String?
    @State private var newName = ""
    @State private var noList = false
    @FocusState private var nameFocused: Bool
    @AppStorage("newTask.list") private var lastList = 0

    var body: some View {
        let v = client.view
        let monday = client.data.map(Planner.mondayWeeks) ?? false
        // the week that overlaps most stays when the Labs option changes:
        // its middle day is in both
        let start = Planner.weekStart(Days.add(Planner.weekStart(week, monday: monday), 3), monday: monday)
        let today = dayString()
        let plan = Planner.week(v, me: client.me ?? 0, start: start, today: today)
        let wide = sizeClass == .regular
        ScrollViewReader { proxy in
        ScrollView {
            VStack(alignment: .leading, spacing: 12) {
                header(start: start)
                if wide {
                    HStack(alignment: .top, spacing: 8) {
                        toSchedule(plan.toSchedule, days: plan.days.map(\.day)).frame(width: 220)
                        ForEach(plan.days, id: \.day) { d in
                            day(d.day, d.tasks, today: today, days: plan.days.map(\.day)).frame(maxWidth: .infinity)
                        }
                    }
                } else {
                    toSchedule(plan.toSchedule, days: plan.days.map(\.day))
                    ForEach(plan.days, id: \.day) { d in
                        day(d.day, d.tasks, today: today, days: plan.days.map(\.day)).id(d.day)
                    }
                }
            }
            .padding(.horizontal)
            .padding(.bottom, 24)
        }
        // stacked, Today brings today's box into view (overdue tasks pile
        // up there); on opening, "To schedule" stays on top
        .onChange(of: jump) { if !wide { withAnimation { proxy.scrollTo(today, anchor: .top) } } }
        }
        .background(Color(.systemGroupedBackground))
        .navigationTitle("Planner")
        .alert("Tasks live in a List. Make one first.", isPresented: $noList) {
            Button("OK", role: .cancel) {}
        }
    }

    func header(start: String) -> some View {
        let s = DayFormat.date(fromDay: start) ?? Date()
        let e = DayFormat.date(fromDay: Days.add(start, 6)) ?? Date()
        let range = Text(verbatim: "\(s.formatted(.dateTime.month(.abbreviated).day())) – \(e.formatted(.dateTime.month(.abbreviated).day().year()))")
            .font(.headline)
            .lineLimit(1)
            .accessibilityIdentifier("plannerWeek")
        let buttons = HStack(spacing: 10) {
            Button("Today") {
                week = dayString()
                jump += 1
            }
            .buttonStyle(.bordered)
            .controlSize(.small)
            .accessibilityIdentifier("plannerToday")
            Button { week = Days.add(start, -7) } label: {
                Image(systemName: "chevron.left").frame(width: 30, height: 30).contentShape(Rectangle())
            }
            .buttonStyle(.borderless)
            .accessibilityLabel("Previous week").accessibilityIdentifier("plannerPrev")
            Button { week = Days.add(start, 7) } label: {
                Image(systemName: "chevron.right").frame(width: 30, height: 30).contentShape(Rectangle())
            }
            .buttonStyle(.borderless)
            .accessibilityLabel("Next week").accessibilityIdentifier("plannerNext")
        }
        // the week's dates go under the buttons on a narrow phone
        return ViewThatFits(in: .horizontal) {
            HStack(spacing: 10) {
                buttons
                range
                Spacer(minLength: 0)
            }
            VStack(alignment: .leading, spacing: 6) {
                buttons
                range
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.top, 8)
    }

    // MARK: the boxes

    func toSchedule(_ tasks: [TaskView], days: [String]) -> some View {
        PlanBox(title: Text("To schedule"), today: false, drop: { set($0, to: nil) }) {
            Text("Your tasks without a due date. Drag one onto a day.")
                .font(.caption).foregroundStyle(.secondary)
            ForEach(tasks) { t in chip(t, days: days) }
            if tasks.isEmpty {
                Text("Nothing to schedule. Every task of yours has a day, or drag one here to take its date off.")
                    .font(.caption).foregroundStyle(.tertiary)
                    .padding(.vertical, 6)
            }
        }
        // a box of its own, so its name doesn't replace its chips' (iOS 27
        // gave every chip in it the box's identifier)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("plannerToSchedule")
    }

    func day(_ d: String, _ tasks: [TaskView], today: String, days: [String]) -> some View {
        let date = DayFormat.date(fromDay: d) ?? Date()
        let title = HStack(spacing: 6) {
            Text(date.formatted(.dateTime.weekday(.abbreviated))).foregroundStyle(.secondary)
            Text("\(Days.dayOfMonth(d))").fontWeight(.semibold).foregroundStyle(d == today ? Color.red : Color.primary)
        }
        return PlanBox(title: title, today: d == today, drop: { set($0, to: d) }) {
            ForEach(tasks) { t in chip(t, days: days) }
            addRow(d)
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("plannerDay-\(d)")
    }

    func chip(_ t: TaskView, days: [String]) -> some View {
        let can = client.canEdit(task: t)
        return NavigationLink(value: Nav.Route.task(t.id)) { PlanChip(task: t) }
            .buttonStyle(.plain)
            .draggableIf(can, String(t.id))
            .contextMenu {
                if can {
                    Section("Move to") {
                        ForEach(days, id: \.self) { d in
                            Button {
                                set(String(t.id), to: d)
                            } label: {
                                Label(DayFormat.date(fromDay: d)?.formatted(.dateTime.weekday(.wide).month(.abbreviated).day()) ?? d,
                                      systemImage: t.due == d ? "checkmark" : "calendar")
                            }
                        }
                        Button { set(String(t.id), to: nil) } label: { Label("To schedule", systemImage: "tray") }
                            .disabled(t.due == nil)
                    }
                }
            }
            .accessibilityIdentifier("planTask-\(t.id)")
    }

    @ViewBuilder func addRow(_ d: String) -> some View {
        if addingOn == d {
            TextField("Task name", text: $newName)
                .font(.subheadline)
                .padding(.horizontal, 10)
                .frame(height: 36)
                .background(RoundedRectangle(cornerRadius: 8, style: .continuous).fill(Color(.secondarySystemGroupedBackground)))
                .focused($nameFocused)
                .submitLabel(.done)
                .onSubmit { add(on: d) }
                .onChange(of: nameFocused) { _, now in if !now && addingOn == d { addingOn = nil; newName = "" } }
                .accessibilityIdentifier("plannerNewTask-\(d)")
        } else if client.canEdit {
            Button {
                newName = ""
                addingOn = d
                nameFocused = true
            } label: {
                Label("Add task", systemImage: "plus")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, minHeight: 32, alignment: .leading)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(String(localized: "Add task on \(DayFormat.date(fromDay: d)?.formatted(.dateTime.weekday(.wide).day()) ?? d)"))
            .accessibilityIdentifier("plannerAdd-\(d)")
        }
    }

    // MARK: changes

    /// A task dropped on a day (or on "To schedule": no day) gets it as its
    /// due date; its time of day stays, and goes with the date.
    @discardableResult
    func set(_ payload: String, to day: String?) -> Bool {
        guard let id = UInt64(payload), let t = client.view.tasks.first(where: { $0.id == id }), client.canEdit(task: t), t.due != day else { return false }
        return client.edit { d, me in Edits.setDue(&d, task: id, to: day, me: me, ts: nowTs()) }
    }

    /// The list a new task goes in: the one last used for a new task, else
    /// the first I may add to.
    var defaultList: UInt64? {
        let lists = client.editableSpaces.flatMap { $0.allListIds }
        if lists.contains(UInt64(lastList)) { return UInt64(lastList) }
        return lists.first
    }

    func add(on d: String) {
        let name = newName.trimmed
        guard !name.isEmpty else { addingOn = nil; return }
        guard let list = defaultList else { noList = true; return }
        if client.edit({ data, me in Edits.addTask(&data, list: list, name: name, assignees: [me], due: d, me: me, id: client.newId(), ts: nowTs()) }) {
            // ready for the next one, as the Mac's field stays open
            newName = ""
            nameFocused = true
        }
    }
}

/// A box of the Planner that takes dropped tasks.
private struct PlanBox<Title: View, Content: View>: View {
    let title: Title
    let today: Bool
    let drop: (String) -> Bool
    @ViewBuilder let content: Content
    @State private var targeted = false

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            title.font(.subheadline.weight(.semibold))
            content
        }
        .padding(10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .fill(targeted ? Color.accentColor.opacity(0.12) : today ? Color.accentColor.opacity(0.06) : Color(.systemBackground))
        )
        .overlay(
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .strokeBorder(targeted ? Color.accentColor : Color(.separator), lineWidth: targeted ? 1.5 : 0.5)
        )
        .dropDestination(for: String.self) { items, _ in
            guard let first = items.first else { return false }
            return drop(first)
        } isTargeted: { targeted = $0 }
    }
}

/// A task in the Planner (plan_chip): its status and name, then its list,
/// priority flag, due time and "Overdue" on one line.
private struct PlanChip: View {
    @Environment(SyncClient.self) private var client
    let task: TaskView

    var body: some View {
        let v = client.view
        let overdue = task.isOverdue(today: dayString(), now: timeString())
        VStack(alignment: .leading, spacing: 3) {
            HStack(spacing: 6) {
                StatusDot(status: v.status(of: task), size: 9)
                Text(task.name).font(.subheadline).foregroundStyle(.primary).lineLimit(1)
            }
            HStack(spacing: 6) {
                Text(verbatim: v.list(task.listId)?.name ?? "").lineLimit(1).foregroundStyle(.secondary)
                Spacer(minLength: 0)
                if task.priority > 0 {
                    Image(systemName: "flag.fill").font(.caption2)
                        .foregroundStyle(task.priority == 1 ? .red : task.priority == 2 ? .orange : task.priority == 3 ? .blue : .secondary)
                }
                if let t = task.dueTime { Text(Fmt.clock(t)).foregroundStyle(.secondary).fixedSize() }
                if overdue { Text("Overdue").foregroundStyle(.red).fixedSize() }
            }
            .font(.caption)
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 8)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(RoundedRectangle(cornerRadius: 8, style: .continuous).fill(Color(.secondarySystemBackground)))
        .contentShape(RoundedRectangle(cornerRadius: 8))
    }
}
