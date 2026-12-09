// Goals: a goal's targets and progress (More tab).

import SwiftUI
import WorkboardKit

struct GoalsView: View {
    @Environment(SyncClient.self) private var client
    @Environment(Nav.self) private var nav

    var body: some View {
        let v = client.view
        let goals = client.data.map { v.goals($0) } ?? []
        List {
            if goals.isEmpty {
                EmptyNote(title: "Make your goals a reality", systemImage: "target", detail: "Set a goal and track it with numbers, yes/no targets or tasks.")
                    .listRowBackground(Color.clear)
            }
            ForEach(goals) { g in
                NavigationLink(value: Nav.Route.goal(g.id)) {
                    VStack(alignment: .leading, spacing: 6) {
                        HStack {
                            Circle().fill(Color(rgb: g.color)).frame(width: 10, height: 10)
                            Text(g.name).fontWeight(.medium)
                            Spacer()
                            Text("\(v.percent(of: g))%").monospacedDigit().foregroundStyle(.secondary)
                        }
                        ProgressView(value: v.progress(of: g)).tint(Color(rgb: g.color))
                        if let due = g.due { Text("Due \(Fmt.due(due))").font(.caption).foregroundStyle(.secondary) }
                    }
                }
                .accessibilityIdentifier("goal-\(g.id)")
                .contextMenu { ItemMenuItems(route: .goal(g.id)) }
                .sidebarPicked(.goal(g.id))
            }
        }
        .navigationTitle("Goals")
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                AddButton("New goal", id: "newGoalButton") {
                    let id = client.newId()
                    if client.edit({ d, me in Edits.addGoal(&d, name: "New goal", me: me, id: id) }) { nav.path.append(.goal(id)) }
                }
            }
        }
    }
}

struct GoalDetailView: View {
    @Environment(SyncClient.self) private var client
    @Environment(\.dismiss) private var dismiss
    let goalId: UInt64
    @State private var name = ""
    @State private var addingTarget = false
    @State private var pickingTasks: TargetRef?
    @FocusState private var nameFocused: Bool

    var body: some View {
        let v = client.view
        if let data = client.data, let g = v.goals(data).first(where: { $0.id == goalId }) {
            let can = client.canEdit
            Form {
                Section {
                    TextField("Goal name", text: $name)
                        .font(.title3.weight(.semibold))
                        .focused($nameFocused)
                        .onSubmit { client.edit { d, _ in Edits.renameGoal(&d, goal: g.id, to: name) } }
                        .accessibilityIdentifier("goalName")
                    LabeledContent("Progress") {
                        Text("\(v.percent(of: g))%").monospacedDigit().accessibilityIdentifier("goalProgress")
                    }
                    if let due = g.due {
                        DatePicker("Due", selection: Binding(get: { DayFormat.date(fromDay: due) ?? Date() }, set: { new in client.edit { d, _ in Edits.setGoalDue(&d, goal: g.id, to: dayString(new)) } }), displayedComponents: .date)
                        Button("Remove due date") { client.edit { d, _ in Edits.setGoalDue(&d, goal: g.id, to: nil) } }
                    } else {
                        Button("Set a due date") { client.edit { d, _ in Edits.setGoalDue(&d, goal: g.id, to: dayString(Date().addingTimeInterval(86400 * 30))) } }
                            .disabled(!can)
                    }
                }
                Section("Targets") {
                    // by the target's id: a row's typing stays with its
                    // target when a teammate removes one above it
                    ForEach(Array(g.targets.enumerated()).map { TargetRef(goal: g.id, target: $1, index: $0) }) { ref in
                        let t = g.targets[ref.index]
                        TargetRow(ref: ref, target: t, pickTasks: { pickingTasks = ref })
                            .disabled(!can)
                            .deleteSwipe(can) {
                                guard let (at, _) = ref.find(client) else { return }
                                client.edit { d, _ in Edits.removeTarget(&d, goal: g.id, index: at) }
                            }
                    }
                    Button { addingTarget = true } label: { Label("Add target", systemImage: "plus") }
                        .disabled(!can)
                        .accessibilityIdentifier("addTargetButton")
                        .quickSheet(isPresented: $addingTarget, width: 400, height: 420) { NewTargetView(goal: g.id) }
                }
            }
            .navigationTitle("Goal")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Menu {
                        Button(role: .destructive) {
                            if client.edit({ d, _ in Edits.deleteGoal(&d, goal: g.id) }) { dismiss() }
                        } label: { Label("Delete goal", systemImage: "trash") }
                    } label: { Image(systemName: "ellipsis.circle") }
                        .disabled(!can)
                        .accessibilityLabel("More")
                        .accessibilityIdentifier("goalMoreMenu")
                }
            }
            .onAppear { name = g.name }
            .onChange(of: g.name) { if !nameFocused { name = g.name } }
            .onChange(of: nameFocused) { _, now in if !now { client.edit { d, _ in Edits.renameGoal(&d, goal: g.id, to: name) } } }
            .sheet(item: $pickingTasks) { ref in
                if let (_, t) = ref.find(client), case .tasks(let ids) = t.kind {
                    TasksTargetPicker(ref: ref, name: t.name, chosen: ids)
                }
            }
        } else {
            EmptyNote(title: "This goal is gone", systemImage: "target")
        }
    }

}

/// A goal's target, held by its id while a row, sheet or keyboard edits
/// it: by the time it is saved a teammate may have removed a target
/// before it, and the place it had is another target's.
struct TargetRef: Identifiable, Hashable {
    let goal: UInt64
    /// 0: not given an id yet (then found by its place and name)
    let target: UInt64
    let name: String
    let index: Int

    init(goal: UInt64, target t: GoalTargetView, index: Int) {
        self.goal = goal
        self.target = t.id
        self.name = t.name
        self.index = index
    }

    /// its id, or for one without an id its place
    var id: String { target != 0 ? "id-\(target)" : "at-\(index)" }

    /// Where the target is now and what it holds; nil when it is gone.
    @MainActor
    func find(_ client: SyncClient) -> (Int, GoalTargetView)? {
        guard let data = client.data, let g = client.view.goals(data).first(where: { $0.id == goal }) else { return nil }
        if target != 0 { return g.targets.firstIndex { $0.id == target }.map { ($0, g.targets[$0]) } }
        guard let t = g.targets[safe: index], t.id == 0, t.name == name else { return nil }
        return (index, t)
    }

    /// Change the target, wherever it is now; nothing when it is gone.
    @MainActor
    @discardableResult
    func set(_ client: SyncClient, _ change: (GoalTargetView) -> GoalTargetView.Kind) -> Bool {
        guard let (at, now) = find(client) else { return false }
        let new = GoalTargetView(name: now.name, kind: change(now))
        return client.edit { d, _ in Edits.setTarget(&d, goal: goal, index: at, to: new) }
    }
}

private struct TargetRow: View {
    @Environment(SyncClient.self) private var client
    let ref: TargetRef
    let target: GoalTargetView
    let pickTasks: () -> Void
    @State private var current = ""

    var body: some View {
        switch target.kind {
        case .number(let s, let t, let c, let unit):
            VStack(alignment: .leading, spacing: 6) {
                HStack {
                    Text(target.name)
                    Spacer()
                    TextField("0", text: $current)
                        .keyboardType(.decimalPad)
                        .multilineTextAlignment(.trailing)
                        .frame(width: 80)
                        .onSubmit { save(s, t, unit) }
                        .accessibilityIdentifier("targetCurrent-\(ref.index)")
                    Text("/ \(Self.num(t)) \(unit)").foregroundStyle(.secondary)
                }
                ProgressView(value: abs(t - s) < .ulpOfOne ? 1 : min(1, max(0, (c - s) / (t - s))))
            }
            .onAppear { current = Self.num(c) }
            .onChange(of: c) { current = Self.num(c) }
            .toolbar {
                ToolbarItemGroup(placement: .keyboard) {
                    Spacer()
                    Button("Save") { save(s, t, unit) }
                }
            }
        case .trueFalse(let done):
            Toggle(target.name, isOn: Binding(get: { done }, set: { on in
                ref.set(client) { _ in .trueFalse(done: on) }
            }))
            .accessibilityIdentifier("targetDone-\(ref.index)")
        case .tasks(let ids):
            Button(action: pickTasks) {
                let n = client.view.goalTaskCounts(ids)
                LabeledContent(target.name, value: "\(n.done) of \(n.total) done")
            }
            .foregroundStyle(.primary)
        }
    }

    func save(_ s: Double, _ t: Double, _ unit: String) {
        guard let c = Double(current.replacingOccurrences(of: ",", with: ".")) else { return }
        ref.set(client) { now in
            // its start, target and unit as they are now
            if case .number(let s, let t, _, let unit) = now.kind { return .number(start: s, target: t, current: c, unit: unit) }
            return .number(start: s, target: t, current: c, unit: unit)
        }
    }

    static func num(_ d: Double) -> String { d == d.rounded() ? String(Int(d)) : String(d) }
}

private struct NewTargetView: View {
    @Environment(SyncClient.self) private var client
    @Environment(\.dismiss) private var dismiss
    let goal: UInt64
    @State private var name = ""
    @State private var kind = 0
    @State private var start = "0"
    @State private var target = "100"
    @State private var unit = ""

    /// The target as filled in so far.
    private var made: GoalTargetView {
        let k: GoalTargetView.Kind
        switch kind {
        case 0:
            let s = Double(start) ?? 0
            k = .number(start: s, target: Double(target) ?? 100, current: s, unit: unit)
        case 1: k = .trueFalse(done: false)
        default: k = .tasks(ids: [])
        }
        return GoalTargetView(name: name, kind: k)
    }

    var body: some View {
        NavigationStack {
            Form {
                TextField("Target name", text: $name).accessibilityIdentifier("targetName")
                Picker("Kind", selection: $kind) {
                    Text("Number").tag(0)
                    Text("Yes or no").tag(1)
                    Text("Tasks").tag(2)
                }
                .pickerStyle(.segmented)
                if kind == 0 {
                    LabeledContent("Start") { TextField("0", text: $start).keyboardType(.decimalPad).multilineTextAlignment(.trailing) }
                    LabeledContent("Target") { TextField("100", text: $target).keyboardType(.decimalPad).multilineTextAlignment(.trailing) }
                    LabeledContent("Unit") { TextField("e.g. users", text: $unit).multilineTextAlignment(.trailing) }
                    if made.startsWhereItEnds {
                        Text("The start and target values are the same").font(.footnote).foregroundStyle(.red)
                    }
                }
            }
            .navigationTitle("New target")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                CancelButton { dismiss() }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Add") {
                        let t = made
                        client.edit { d, _ in Edits.addTarget(&d, goal: goal, t) }
                        dismiss()
                    }
                    .disabled(name.isBlank || made.startsWhereItEnds)
                    .accessibilityIdentifier("targetAdd")
                }
            }
        }
    }
}

private struct TasksTargetPicker: View {
    @Environment(SyncClient.self) private var client
    @Environment(\.dismiss) private var dismiss
    let ref: TargetRef
    let name: String
    @State var chosen: [UInt64]
    @State private var query = ""

    var body: some View {
        NavigationStack {
            List(client.view.tasks.filter { query.isEmpty || $0.name.localizedCaseInsensitiveContains(query) }) { t in
                Button {
                    if let i = chosen.firstIndex(of: t.id) { chosen.remove(at: i) } else { chosen.append(t.id) }
                } label: {
                    HStack {
                        TaskRow(task: t)
                        Spacer()
                        if chosen.contains(t.id) { Image(systemName: "checkmark").foregroundStyle(Color.accentColor) }
                    }
                }
                .foregroundStyle(.primary)
            }
            .searchable(text: $query)
            .navigationTitle(name)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                CancelButton { dismiss() }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") {
                        // (removed meanwhile: nothing to save)
                        ref.set(client) { _ in .tasks(ids: chosen) }
                        dismiss()
                    }
                }
            }
        }
    }
}
