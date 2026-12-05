import SwiftUI
import UIKit
import WorkboardKit

// The Gantt and Timeline views, as on the Mac (gantt_view in src/app.rs,
// src/app/timeline.rs, src/app/timebar.rs): tasks as bars on a day axis at
// the Day, Week or Month scale. The Gantt has a row per task (subtasks
// under it once it is opened, tasks without dates in rows of their own: tap
// a day there to schedule one); the Timeline has swimlanes by assignee,
// status, priority or list, bars sharing rows where they don't overlap, and
// a tray of the tasks without dates. Drag a bar to move its dates, drag one
// of its ends to change one date; tap a bar to open the task. Pinch to zoom.

struct BarsView: View {
    @Environment(SyncClient.self) private var client
    @Environment(Nav.self) private var nav
    @Environment(\.horizontalSizeClass) private var sizeClass
    let listId: UInt64
    let lanes: Bool
    // the zoom and the lane choice last for the visit, as the Mac's do for
    // the session; nothing here is saved in the workspace
    @State private var zoom: TimeBars.Zoom = .day
    @State private var laneBy: LaneBy = .assignee
    @State private var expanded: Set<UInt64> = []
    @State private var tray = false
    @State private var drag: BarDrag?
    @State private var adding = false
    @State private var newName = ""
    @State private var jump = 0
    @State private var viewWidth: CGFloat = 0
    @State private var spot = ScrollSpot()

    static let rowHeight: CGFloat = 36
    static let head: CGFloat = 44
    static let lanePad: CGFloat = 4
    static let nameFont = UIFont.systemFont(ofSize: 11.5, weight: .medium)

    var body: some View {
        let v = client.view
        let tasks = v.tasks(inList: listId)
        let today = dayString()
        let sc = TimeBars.Scale(zoom: zoom, today: today)
        let undated = tasks.filter { TimeBars.range($0) == nil }
        let rows = lanes ? [] : ganttRows(tasks)
        let laneList = lanes ? v.timelineLanes(tasks, by: laneBy) { t, r in
            sc.reach(r, nameWidth: min(Self.textWidth(t.name), TimeBars.besideNameMax))
        } : []
        VStack(spacing: 0) {
            toolbar(undated: undated.count)
            if lanes && tray && !undated.isEmpty { trayRow(undated) }
            Divider()
            ScrollView(.vertical) {
                HStack(alignment: .top, spacing: 0) {
                    if lanes { laneNames(laneList) } else { ganttNames(rows) }
                    Divider()
                    ScrollView(.horizontal, showsIndicators: true) {
                        canvas(sc, today: today, rows: rows, lanes: laneList)
                    }
                    .coordinateSpace(name: "barsH")
                    // today a little left of the middle (today_offset); a
                    // new zoom or Today starts the scroller again there
                    .defaultScrollAnchor(UnitPoint(x: todayAnchor(sc, today: today), y: 0))
                    .id("\(zoom.rawValue)-\(jump)")
                    .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { viewWidth = $0 }
                    .overlay(alignment: .topLeading) {
                        EdgeDates(spot: spot, rows: edgeRows(sc, rows: rows, lanes: laneList))
                            .allowsHitTesting(false)
                    }
                }
            }
            .simultaneousGesture(
                MagnifyGesture().onEnded { g in
                    if g.magnification > 1.25, let z = zoom.in { zoom = z }
                    if g.magnification < 0.8, let z = zoom.out { zoom = z }
                }
            )
        }
        .alert("New task", isPresented: $adding) {
            TextField("Task name", text: $newName).accessibilityIdentifier("ganttNewTaskField")
            Button("Cancel", role: .cancel) { newName = "" }
            Button("Add") { add() }
        }
    }

    /// The unit point of the axis that puts today where the Mac does: an
    /// anchor at x lines the axis' point x up with the view's point x.
    func todayAnchor(_ sc: TimeBars.Scale, today: String) -> CGFloat {
        let w = viewWidth > 0 ? viewWidth : 240
        let room = sc.width - w
        return room > 0 ? min(1, CGFloat(sc.todayOffset(today, viewWidth: w)) / room) : 0
    }

    static func textWidth(_ s: String) -> Double {
        Double((s as NSString).size(withAttributes: [.font: nameFont]).width)
    }

    var nameWidth: CGFloat {
        let wide = sizeClass == .regular
        return lanes ? (wide ? 200 : 124) : (wide ? 260 : 140)
    }

    // MARK: the bar above

    func toolbar(undated: Int) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 10) {
                Button("Today") { jump += 1 }
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                    .accessibilityIdentifier("barsToday")
                Picker("Zoom", selection: $zoom) {
                    ForEach(TimeBars.Zoom.allCases) { z in Text(L(z.rawValue)).tag(z) }
                }
                .pickerStyle(.segmented)
                .frame(maxWidth: 220)
                .accessibilityIdentifier("barsZoom")
                Spacer(minLength: 0)
                if lanes {
                    Menu {
                        Picker("Lanes", selection: $laneBy) {
                            ForEach(LaneBy.allCases) { by in
                                Label(L(by.rawValue), systemImage: Self.icon(by)).tag(by)
                            }
                        }
                    } label: {
                        Image(systemName: Self.icon(laneBy))
                            .font(.body)
                            .frame(width: 36, height: 30)
                            .contentShape(Rectangle())
                    }
                    .accessibilityLabel(String(localized: "Lanes by \(String(localized: String.LocalizationValue(laneBy.rawValue)))"))
                    .accessibilityIdentifier("barsLanes")
                }
            }
            if undated > 0 {
                if lanes {
                    Button { withAnimation { tray.toggle() } } label: {
                        Label("\(undated) without dates", systemImage: tray ? "chevron.down" : "chevron.right")
                            .font(.footnote)
                    }
                    .buttonStyle(.plain)
                    .foregroundStyle(.secondary)
                    .accessibilityHint("Show the tasks that have no start or due date")
                    .accessibilityIdentifier("barsUndated")
                } else {
                    Text("\(undated) without dates").font(.footnote).foregroundStyle(.secondary)
                }
            }
        }
        .padding(.horizontal)
        .padding(.vertical, 8)
    }

    static func icon(_ by: LaneBy) -> String {
        switch by {
        case .assignee: return "person"
        case .status: return "circle.dashed"
        case .priority: return "flag"
        case .list: return "list.bullet"
        }
    }

    func trayRow(_ undated: [TaskView]) -> some View {
        let v = client.view
        return ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 6) {
                ForEach(undated) { t in
                    NavigationLink(value: Nav.Route.task(t.id)) {
                        HStack(spacing: 6) {
                            StatusDot(status: v.status(of: t), size: 9)
                            Text(t.name).font(.footnote).lineLimit(1)
                        }
                        .padding(.horizontal, 10)
                        .frame(height: 28)
                        .background(RoundedRectangle(cornerRadius: 7, style: .continuous).strokeBorder(Color(.separator)))
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("undated-\(t.id)")
                }
            }
            .padding(.horizontal)
            .padding(.bottom, 8)
        }
    }

    // MARK: the names on the left

    /// The Gantt's rows: each task, and its subtasks once it is opened
    /// (task, depth, how many subtasks).
    func ganttRows(_ tasks: [TaskView]) -> [(task: TaskView, depth: Int, subs: Int)] {
        let v = client.view
        var out: [(TaskView, Int, Int)] = []
        for t in tasks {
            let subs = v.subtasks(of: t.id)
            out.append((t, 0, subs.count))
            if expanded.contains(t.id) { out += subs.map { ($0, 1, 0) } }
        }
        return out
    }

    func ganttNames(_ rows: [(task: TaskView, depth: Int, subs: Int)]) -> some View {
        let v = client.view
        return VStack(alignment: .leading, spacing: 0) {
            Text("Name").font(.caption).foregroundStyle(.secondary)
                .padding(.horizontal, 8)
                .frame(width: nameWidth, height: Self.head, alignment: .leading)
                .overlay(alignment: .bottom) { Divider() }
            ForEach(rows, id: \.task.id) { r in
                HStack(spacing: 4) {
                    if r.subs > 0 {
                        Button {
                            if expanded.contains(r.task.id) { expanded.remove(r.task.id) } else { expanded.insert(r.task.id) }
                        } label: {
                            Image(systemName: expanded.contains(r.task.id) ? "chevron.down" : "chevron.right")
                                .font(.caption2.weight(.bold))
                                .foregroundStyle(.secondary)
                                .frame(width: 22, height: Self.rowHeight)
                                .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel(String(localized: "Subtasks of \(r.task.name)"))
                        .accessibilityIdentifier("ganttExpand-\(r.task.id)")
                    } else {
                        Color.clear.frame(width: 22)
                    }
                    NavigationLink(value: Nav.Route.task(r.task.id)) {
                        HStack(spacing: 5) {
                            StatusDot(status: v.status(of: r.task), size: 9)
                            Text(r.task.name).font(.footnote).foregroundStyle(.primary).lineLimit(1)
                            Spacer(minLength: 0)
                            if r.subs > 0 {
                                Text("\(r.subs)").font(.caption2).foregroundStyle(.tertiary)
                            }
                        }
                        .frame(maxHeight: .infinity)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("ganttName-\(r.task.id)")
                }
                .padding(.leading, CGFloat(r.depth) * 14)
                .padding(.trailing, 6)
                .frame(width: nameWidth, height: Self.rowHeight)
                .overlay(alignment: .bottom) { Divider().opacity(0.5) }
            }
            if client.canEdit(list: listId) {
                Button { adding = true } label: {
                    Label("Add task", systemImage: "plus").font(.footnote).foregroundStyle(.secondary)
                        .padding(.horizontal, 8)
                        .frame(width: nameWidth, height: Self.rowHeight, alignment: .leading)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("ganttAddTask")
            }
            if rows.isEmpty {
                Text("No tasks here yet. Add one, then tap a day in its row to give it dates.")
                    .font(.caption).foregroundStyle(.secondary)
                    .padding(8)
                    .frame(width: nameWidth, alignment: .leading)
            }
        }
        .frame(width: nameWidth)
    }

    func laneHeight(_ l: Lane) -> CGFloat { CGFloat(l.rows) * Self.rowHeight + Self.lanePad * 2 }

    func laneNames(_ lanes: [Lane]) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(L(laneBy.rawValue)).font(.caption).foregroundStyle(.secondary)
                .padding(.horizontal, 8)
                .frame(width: nameWidth, height: Self.head, alignment: .leading)
                .overlay(alignment: .bottom) { Divider() }
            ForEach(lanes) { l in
                HStack(spacing: 6) {
                    Circle().fill(laneColor(l)).frame(width: 9, height: 9)
                    Text(verbatim: laneLabel(l)).font(.caption.weight(.semibold)).lineLimit(1)
                    Text("\(l.bars.count)").font(.caption2).foregroundStyle(.tertiary)
                    Spacer(minLength: 0)
                }
                .padding(.horizontal, 8)
                .frame(height: Self.rowHeight)
                .padding(.top, Self.lanePad)
                .frame(width: nameWidth, height: laneHeight(l), alignment: .top)
                .overlay(alignment: .bottom) { Divider() }
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("lane-\(l.id)")
            }
            if lanes.isEmpty {
                Text("No tasks with dates in this view yet").font(.caption).foregroundStyle(.secondary).padding(8)
            }
        }
        .frame(width: nameWidth)
    }

    func laneLabel(_ l: Lane) -> String {
        let v = client.view
        switch l.group {
        case .assignee(let m): return m.flatMap { v.member($0)?.name } ?? String(localized: "Unassigned")
        case .status(let s): return s.name.uppercased()
        case .priority(let p): return String(localized: String.LocalizationValue(Edits.priorityLabels[min(max(p, 0), 4)]))
        case .list(let id): return v.list(id)?.name ?? ""
        }
    }

    func laneColor(_ l: Lane) -> Color {
        let v = client.view
        switch l.group {
        case .assignee(let m): return m.flatMap { v.member($0) }.map { Color(rgb: $0.color) } ?? .secondary
        case .status(let s): return Color(rgb: s.color)
        case .priority(let p): return p == 1 ? .red : p == 2 ? .orange : p == 3 ? .blue : .secondary
        case .list: return .secondary
        }
    }

    // MARK: the axis and the bars

    /// Every bar drawn: its task, days and the top of its row.
    struct Placed: Identifiable {
        let task: TaskView
        let range: (String, String)
        let y: CGFloat
        /// The lane it is in ("g" in the Gantt): a task in several lanes
        /// has a bar in each.
        let key: String
        var id: String { "\(key)-\(task.id)" }
    }

    func placed(rows: [(task: TaskView, depth: Int, subs: Int)], lanes: [Lane]) -> [Placed] {
        let v = client.view
        if !self.lanes {
            return rows.enumerated().compactMap { k, r in
                TimeBars.range(r.task).map { Placed(task: r.task, range: $0, y: Self.head + CGFloat(k) * Self.rowHeight, key: "g") }
            }
        }
        var out: [Placed] = []
        var y = Self.head
        let byId = Dictionary(v.tasks.map { ($0.id, $0) }, uniquingKeysWith: { a, _ in a })
        for l in lanes {
            for b in l.bars {
                if let t = byId[b.task] {
                    out.append(Placed(task: t, range: (b.start, b.end), y: y + Self.lanePad + CGFloat(b.row) * Self.rowHeight, key: l.id))
                }
            }
            y += laneHeight(l)
        }
        return out
    }

    func canvas(_ sc: TimeBars.Scale, today: String, rows: [(task: TaskView, depth: Int, subs: Int)], lanes: [Lane]) -> some View {
        let height: CGFloat = lanes.isEmpty && self.lanes
            ? Self.head + Self.rowHeight
            : Self.head + (self.lanes ? lanes.reduce(0) { $0 + laneHeight($1) } : CGFloat(rows.count + 1) * Self.rowHeight)
        let lines: [CGFloat] = self.lanes
            ? lanes.reduce(into: [CGFloat]()) { acc, l in acc.append((acc.last ?? Self.head) + laneHeight(l)) }
            : rows.indices.map { Self.head + CGFloat($0 + 1) * Self.rowHeight }
        let can = client.canEdit(list: listId)
        return ZStack(alignment: .topLeading) {
            AxisCanvas(scale: sc, today: today, lines: lines, strongLines: self.lanes)
                .frame(width: sc.width, height: height)
            if !self.lanes {
                ForEach(Array(rows.enumerated()), id: \.element.task.id) { k, r in
                    if TimeBars.range(r.task) == nil && can && client.canEdit(task: r.task) {
                        scheduleRow(r.task, sc: sc)
                            .offset(y: Self.head + CGFloat(k) * Self.rowHeight)
                    }
                }
            }
            ForEach(placed(rows: rows, lanes: lanes)) { p in
                BarView(task: p.task, range: p.range, scale: sc, drag: $drag, key: p.key, can: can && client.canEdit(task: p.task)) {
                    nav.path.append(.task(p.task.id))
                }
                .offset(y: p.y)
            }
        }
        .frame(width: sc.width, height: height, alignment: .topLeading)
        .background(
            GeometryReader { g in
                Color.clear.onChange(of: g.frame(in: .named("barsH")).minX, initial: true) { _, x in spot.x = -x }
            }
        )
    }

    /// A Gantt row without dates: tap a day to make it the due date.
    func scheduleRow(_ t: TaskView, sc: TimeBars.Scale) -> some View {
        Color.clear
            .frame(width: sc.width, height: Self.rowHeight)
            .contentShape(Rectangle())
            .onTapGesture(coordinateSpace: .local) { p in
                let day = sc.day(at: p.x)
                client.edit { d, me in Edits.schedule(&d, task: t.id, from: day, to: day, me: me, ts: nowTs()) }
            }
            .accessibilityElement()
            .accessibilityAddTraits(.isButton)
            .accessibilityLabel(String(localized: "Schedule \(t.name)"))
            .accessibilityHint("Gives it today as its due date")
            .accessibilityAction {
                let day = dayString()
                client.edit { d, me in Edits.schedule(&d, task: t.id, from: day, to: day, me: me, ts: nowTs()) }
            }
            .accessibilityIdentifier("schedule-\(t.id)")
    }

    /// Each row's bars, for the dates shown at the edges when a bar is out
    /// of sight.
    func edgeRows(_ sc: TimeBars.Scale, rows: [(task: TaskView, depth: Int, subs: Int)], lanes: [Lane]) -> [EdgeDates.Row] {
        let today = dayString()
        let v = client.view
        var byRow: [CGFloat: [EdgeDates.Bar]] = [:]
        for p in placed(rows: rows, lanes: lanes) {
            let x0 = sc.x(of: p.range.0) + 1
            let overdue = p.task.isOverdue(today: today, now: timeString()) && !v.status(of: p.task).isClosed
            byRow[p.y, default: []].append(.init(start: p.range.0, end: p.range.1, x0: x0, x1: x0 + sc.barWidth(p.range), overdue: overdue))
        }
        return byRow.map { EdgeDates.Row(y: $0.key, bars: $0.value) }
    }

    func add() {
        let name = newName.trimmed
        newName = ""
        guard !name.isEmpty else { return }
        client.edit { d, me in Edits.addTask(&d, list: listId, name: name, assignees: [me], me: me, id: client.newId(), ts: nowTs()) }
    }
}

/// A bar being dragged: which task, which part, how far.
struct BarDrag: Equatable {
    let task: UInt64
    let key: String
    let part: TimeBars.Part
    var dx: CGFloat
}

/// How far the bars are scrolled sideways, apart from the view so only the
/// dates at the edges follow every scroll step.
@Observable final class ScrollSpot {
    var x: CGFloat = 0
}

/// The day grid (paint_axis): weekend shading at Day, week or month lines
/// with their labels, day numbers at Day with today circled, the rows'
/// lines and the today line.
private struct AxisCanvas: View {
    let scale: TimeBars.Scale
    let today: String
    let lines: [CGFloat]
    let strongLines: Bool

    var body: some View {
        Canvas { ctx, size in
            let cw = scale.dayWidth
            let head = BarsView.head
            let sep = Color(.separator)
            for i in 0..<scale.days {
                let d = scale.day(i)
                let x = cw * Double(i)
                if scale.zoom == .day && Days.fromMonday(d) >= 5 {
                    ctx.fill(Path(CGRect(x: x, y: head, width: cw, height: size.height - head)), with: .color(Color(.secondarySystemBackground)))
                }
                if scale.ticks(d) {
                    ctx.stroke(Path { p in p.move(to: CGPoint(x: x, y: 0)); p.addLine(to: CGPoint(x: x, y: size.height)) }, with: .color(sep), lineWidth: 0.5)
                    let date = DayFormat.date(fromDay: d) ?? Date()
                    let label = scale.zoom == .month ? date.formatted(.dateTime.month(.abbreviated).year()) : date.formatted(.dateTime.month(.abbreviated).day())
                    ctx.draw(Text(label).font(.system(size: 11)).foregroundStyle(.secondary), at: CGPoint(x: x + 4, y: 12), anchor: .leading)
                }
                if scale.zoom == .day {
                    let c = CGPoint(x: x + cw / 2, y: 31)
                    if d == today {
                        ctx.fill(Path(ellipseIn: CGRect(x: c.x - 9, y: c.y - 9, width: 18, height: 18)), with: .color(.red))
                    }
                    ctx.draw(Text("\(Days.dayOfMonth(d))").font(.system(size: 11)).foregroundStyle(d == today ? Color.white : Color.secondary), at: c)
                }
            }
            ctx.stroke(Path { p in p.move(to: CGPoint(x: 0, y: head)); p.addLine(to: CGPoint(x: size.width, y: head)) }, with: .color(sep), lineWidth: 1)
            for y in lines {
                ctx.stroke(Path { p in p.move(to: CGPoint(x: 0, y: y)); p.addLine(to: CGPoint(x: size.width, y: y)) }, with: .color(sep.opacity(strongLines ? 1 : 0.5)), lineWidth: strongLines ? 1 : 0.5)
            }
            let tx = scale.x(of: today) + cw / 2
            ctx.stroke(Path { p in p.move(to: CGPoint(x: tx, y: head)); p.addLine(to: CGPoint(x: tx, y: size.height)) }, with: .color(.red), lineWidth: 1.5)
        }
        .accessibilityHidden(true)
    }
}

/// One task's bar (date_bar): drag it to move both dates, drag an end to
/// change that date, tap to open the task. Overdue bars are red, as the
/// date is in the list and calendar.
private struct BarView: View {
    @Environment(SyncClient.self) private var client
    let task: TaskView
    let range: (String, String)
    let scale: TimeBars.Scale
    @Binding var drag: BarDrag?
    let key: String
    let can: Bool
    let open: () -> Void

    static let handle: CGFloat = 22

    var body: some View {
        let mine = drag.flatMap { $0.task == task.id && $0.key == key ? $0 : nil }
        let days = mine.map { Int(($0.dx / scale.dayWidth).rounded()) } ?? 0
        let shown = mine.map { TimeBars.dragged(range, part: $0.part, days: days) } ?? range
        let x0 = scale.x(of: shown.0) + 1
        let w = scale.barWidth(shown)
        let v = client.view
        let overdue = task.isOverdue(today: dayString(), now: timeString()) && !v.status(of: task).isClosed
        let color = overdue ? Color.red : Color(rgb: v.status(of: task).color)
        let inside = w > TimeBars.nameInsideWidth
        let handles = can && w >= 28
        ZStack(alignment: .topLeading) {
            RoundedRectangle(cornerRadius: 5, style: .continuous)
                .fill(color.opacity(mine == nil ? 0.85 : 1))
                .overlay(alignment: .leading) {
                    if inside {
                        HStack(spacing: 3) {
                            if task.milestone { Image(systemName: "diamond.fill").font(.system(size: 7)) }
                            Text(task.name).font(.system(size: 11.5, weight: .medium)).lineLimit(1)
                        }
                        .foregroundStyle(.white)
                        .padding(.horizontal, 6)
                    }
                }
                .overlay {
                    if handles {
                        HStack {
                            grip
                            Spacer(minLength: 0)
                            grip
                        }
                        .padding(.horizontal, 3)
                    }
                }
                .frame(width: w, height: BarsView.rowHeight - 14)
                .offset(x: x0, y: 7)
            if !inside {
                // beside a short bar, on the page colour so the today line
                // doesn't run through the letters
                Text(task.name)
                    .font(.system(size: 11.5))
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                    .frame(maxWidth: TimeBars.besideNameMax, alignment: .leading)
                    .fixedSize()
                    .padding(.horizontal, 2)
                    .background(Color(.systemBackground).opacity(0.9), in: RoundedRectangle(cornerRadius: 3))
                    .offset(x: x0 + w + 6, y: (BarsView.rowHeight - 16) / 2)
                    .allowsHitTesting(false)
            }
        }
        .frame(width: scale.width, height: BarsView.rowHeight, alignment: .topLeading)
        .overlay(alignment: .topLeading) {
            // what takes the touches: the bar, then its two ends over it
            ZStack(alignment: .topLeading) {
                Color.clear
                    .frame(width: max(w, 24), height: BarsView.rowHeight)
                    .contentShape(Rectangle())
                    .offset(x: x0 - max(0, 24 - w) / 2)
                    .onTapGesture(perform: open)
                    .highPriorityGesture(dragging(.move))
                    .accessibilityElement()
                    .accessibilityAddTraits(.isButton)
                    .accessibilityLabel(Text(verbatim: task.name))
                    .accessibilityValue(Text(verbatim: "\(Fmt.due(range.0)) – \(Fmt.due(range.1))"))
                    .accessibilityAction { open() }
                    .accessibilityAction(named: "Move a day earlier") { if can { move(.move, -1) } }
                    .accessibilityAction(named: "Move a day later") { if can { move(.move, 1) } }
                    .accessibilityIdentifier("bar-\(task.id)")
                if handles {
                    end(.start).offset(x: x0 - Self.handle / 2)
                    end(.end).offset(x: x0 + w - Self.handle / 2)
                }
            }
        }
    }

    var grip: some View {
        Capsule().fill(Color.white.opacity(0.75)).frame(width: 2, height: BarsView.rowHeight - 26)
    }

    /// One end of the bar: dragged sideways it changes that date.
    func end(_ part: TimeBars.Part) -> some View {
        Color.clear
            .frame(width: Self.handle, height: BarsView.rowHeight)
            .contentShape(Rectangle())
            .onTapGesture(perform: open)
            .highPriorityGesture(dragging(part))
            .accessibilityElement()
            .accessibilityLabel(part == .start ? String(localized: "Start of \(task.name)") : String(localized: "End of \(task.name)"))
            .accessibilityValue(Text(verbatim: Fmt.due(part == .start ? range.0 : range.1)))
            .accessibilityAdjustableAction { dir in
                move(part, dir == .increment ? 1 : -1)
            }
            .accessibilityIdentifier(part == .start ? "barStart-\(task.id)" : "barEnd-\(task.id)")
    }

    func dragging(_ part: TimeBars.Part) -> some Gesture {
        DragGesture(minimumDistance: 8)
            .onChanged { g in
                guard can else { return }
                drag = BarDrag(task: task.id, key: key, part: part, dx: g.translation.width)
            }
            .onEnded { g in
                let days = Int((g.translation.width / scale.dayWidth).rounded())
                drag = nil
                if can { move(part, days) }
            }
    }

    func move(_ part: TimeBars.Part, _ days: Int) {
        guard days != 0 else { return }
        client.edit { d, me in Edits.dragBar(&d, task: task.id, part: part, days: days, me: me, ts: nowTs()) }
    }
}

/// "‹ Mar 3" at the left edge for a bar out of sight before, "Mar 9 ›" at
/// the right for one after, so a row doesn't look like a task without
/// dates. One at each edge of a row, for the nearest bar, and none where a
/// bar in view already reaches that edge.
struct EdgeDates: View {
    struct Bar {
        let start: String
        let end: String
        let x0: CGFloat
        let x1: CGFloat
        let overdue: Bool
    }

    struct Row {
        let y: CGFloat
        let bars: [Bar]
    }

    let spot: ScrollSpot
    let rows: [Row]

    var body: some View {
        GeometryReader { g in
            let left = spot.x, right = spot.x + g.size.width
            ZStack(alignment: .topLeading) {
                ForEach(rows.indices, id: \.self) { i in
                    let r = rows[i]
                    let shown = r.bars.filter { $0.x1 >= left && $0.x0 <= right }
                    let nearLeft = shown.contains { $0.x0 < left + 90 }
                    let nearRight = shown.contains { $0.x1 + 160 > right - 90 }
                    if !nearLeft, let b = r.bars.filter({ $0.x1 < left }).max(by: { $0.end < $1.end }) {
                        label("\u{2039} \(Fmt.due(b.end))", overdue: b.overdue)
                            .offset(x: 6, y: r.y + 10)
                    }
                    if !nearRight, let b = r.bars.filter({ $0.x0 > right }).min(by: { $0.start < $1.start }) {
                        label("\(Fmt.due(b.start)) \u{203a}", overdue: b.overdue)
                            .frame(width: g.size.width - 6, alignment: .trailing)
                            .offset(y: r.y + 10)
                    }
                }
            }
        }
    }

    func label(_ s: String, overdue: Bool) -> some View {
        Text(verbatim: s)
            .font(.system(size: 11.5))
            .foregroundStyle(overdue ? Color.red : Color.secondary)
            .padding(.horizontal, 3)
            .background(Color(.systemBackground), in: RoundedRectangle(cornerRadius: 4))
            .fixedSize()
    }
}
