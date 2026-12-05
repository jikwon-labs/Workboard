import SwiftUI
import WorkboardKit

// The List view's columns where the width allows (iPad, a phone on its
// side), as the Mac's (src/app/listview/columns.rs): the fields chosen
// sit in columns of the Mac's widths, laid out by ListColumns.layout, and
// a cell changes its field in place (status, priority, people, due date,
// a checkbox or dropdown custom field). A narrow phone keeps one line.

/// The list is wide enough for columns from this width on (points).
let listColumnsWidth: CGFloat = 700

/// Room kept at a row's right end for its "..." menu (the Mac's 40 px).
let listRowMenuWidth: CGFloat = 40

extension ListColumns {
    /// A column's title: the Mac's names, a custom field's own name.
    static func title(_ key: String, _ v: WorkspaceView) -> String {
        if key.hasPrefix("field:") { return v.fields.first { fieldKey($0.id) == key }?.name ?? "" }
        return String(localized: String.LocalizationValue(key))
    }

    /// The columns of a row `width` wide with these settings.
    static func placed(width: CGFloat, prefs: ListPrefs, v: WorkspaceView) -> [Placed] {
        layout(width: Double(width), hidden: prefs.hiddenCols, priorities: v.apps.priorities,
               fields: v.apps.customFields ? v.fields.map(\.id) : [])
    }
}

/// The column titles over the rows: "Name", then each column.
struct ListColumnsHeader: View {
    @Environment(SyncClient.self) private var client
    let columns: [ListColumns.Placed]

    var body: some View {
        let v = client.view
        HStack(spacing: 0) {
            Text("Name").padding(.leading, 34)
            Spacer(minLength: 8)
            ForEach(columns, id: \.key) { c in
                Text(verbatim: ListColumns.title(c.key, v))
                    .lineLimit(1)
                    .frame(width: CGFloat(c.width), alignment: .leading)
            }
            Color.clear.frame(width: listRowMenuWidth)
        }
        .font(.system(size: 13))
        .foregroundStyle(.secondary)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("listColumnsHeader")
    }
}

/// A task's cell in a column: what the field holds, and a menu to change
/// it where the Mac changes it in place.
struct ListCell: View {
    @Environment(SyncClient.self) private var client
    let key: String
    let task: TaskView
    let can: Bool
    @Binding var sheet: ListSheet?

    var body: some View {
        let v = client.view
        Group {
            switch key {
            case "Status": status(v)
            case "Priority": priority(v)
            case "Assignee": assignee(v)
            case "Due date": due(v)
            default:
                if key.hasPrefix("field:"), let f = v.fields.first(where: { ListColumns.fieldKey($0.id) == key }) {
                    field(f, v)
                } else {
                    plain(v)
                }
            }
        }
        .font(.system(size: 14))
        .lineLimit(1)
        .accessibilityIdentifier("cell-\(key)-\(task.id)")
    }

    func menu(@ViewBuilder _ items: () -> some View, @ViewBuilder label: () -> some View) -> some View {
        Menu { items() } label: { label().frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle()) }
            .buttonStyle(.borderless)
            .disabled(!can)
    }

    func status(_ v: WorkspaceView) -> some View {
        let st = v.status(of: task)
        return menu {
            ForEach(v.statuses(forList: task.listId), id: \.name) { s in
                Button {
                    client.edit { d, me in Edits.setStatus(&d, task: task.id, to: s.name, me: me, ts: nowTs()) }
                } label: { CheckedLabel(s.name.uppercased(), checked: s.name == task.status) }
            }
        } label: {
            HStack(spacing: 6) {
                StatusDot(status: st, size: 9)
                Text(verbatim: st.name.uppercased()).font(.system(size: 12, weight: .semibold)).foregroundStyle(Color.secondary)
            }
        }
    }

    func priority(_ v: WorkspaceView) -> some View {
        menu {
            ForEach([1, 2, 3, 4, 0], id: \.self) { p in
                Button {
                    client.edit { d, me in Edits.setPriority(&d, task: task.id, to: p, me: me, ts: nowTs()) }
                } label: { CheckedLabel(L(Edits.priorityLabels[p]), checked: task.priority == p) }
            }
        } label: {
            if task.priority > 0 {
                HStack(spacing: 4) {
                    Image(systemName: "flag.fill").font(.caption).foregroundStyle(Color(rgb: TaskList.priorityColor(task.priority) ?? [128, 128, 128]))
                    Text(L(Edits.priorityLabels[task.priority])).foregroundStyle(Color.secondary)
                }
            } else {
                Image(systemName: "flag").font(.caption).foregroundStyle(Color(.tertiaryLabel))
            }
        }
    }

    func assignee(_ v: WorkspaceView) -> some View {
        menu {
            ForEach(v.members) { mem in
                Button {
                    client.edit { d, me in Edits.bulkAssignee(&d, tasks: [task.id], member: mem.id, multiple: v.apps.multipleAssignees, me: me, ts: nowTs()) }
                } label: { CheckedLabel(mem.name, checked: task.assignees.contains(mem.id)) }
            }
            if !task.assignees.isEmpty {
                Divider()
                Button {
                    client.edit { d, me in Edits.setAssignees(&d, task: task.id, to: [], me: me, ts: nowTs()) }
                } label: { Label("Unassign all", systemImage: "person.slash") }
            }
        } label: {
            if task.assignees.isEmpty {
                Image(systemName: "person.crop.circle.badge.plus").foregroundStyle(Color(.tertiaryLabel))
            } else {
                HStack(spacing: -6) {
                    ForEach(task.assignees.prefix(3), id: \.self) { id in
                        Avatar(member: v.member(id), size: 22).overlay(Circle().stroke(Calm.card, lineWidth: 1.5))
                    }
                }
            }
        }
    }

    func due(_ v: WorkspaceView) -> some View {
        let m = ListMoment(Date(), mondayWeek: ListMoment.mondayWeek(client.data))
        return menu {
            ForEach(m.quickDays, id: \.label) { q in
                Button {
                    client.edit { d, me in Edits.setDue(&d, task: task.id, to: q.day, me: me, ts: nowTs()) }
                } label: { Label(L(q.label), systemImage: "calendar") }
            }
            Button { sheet = .due([task.id]) } label: { Label("Pick a date...", systemImage: "calendar.badge.plus") }
            if task.due != nil {
                Button(role: .destructive) {
                    client.edit { d, me in Edits.setDue(&d, task: task.id, to: nil, me: me, ts: nowTs()) }
                } label: { Label("Remove date", systemImage: "calendar.badge.minus") }
            }
        } label: {
            if let tag = DueTag(task, style: .full), !v.status(of: task).isClosed {
                TagChip(tag: tag)
            } else if let d = task.due {
                Text(Fmt.due(d)).foregroundStyle(Color.secondary)
            } else {
                Image(systemName: "calendar").font(.caption).foregroundStyle(Color(.tertiaryLabel))
            }
        }
    }

    @ViewBuilder func field(_ f: CustomFieldView, _ v: WorkspaceView) -> some View {
        let value = task.custom[f.id] ?? ""
        switch f.kind {
        case "checkbox":
            Button {
                client.edit { d, _ in Edits.setCustom(&d, task: task.id, field: f.id, to: value == "true" ? "" : "true", ts: nowTs()) }
            } label: {
                Image(systemName: value == "true" ? "checkmark.square.fill" : "square")
                    .foregroundStyle(value == "true" ? Color.wbAccent : Color.secondary)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.borderless)
            .disabled(!can)
            .accessibilityLabel(Text(verbatim: "\(f.name) of \(task.name)"))
        case "dropdown":
            menu {
                Button {
                    client.edit { d, _ in Edits.setCustom(&d, task: task.id, field: f.id, to: "", ts: nowTs()) }
                } label: { CheckedLabel("Empty", checked: value.isEmpty) }
                ForEach(f.options, id: \.self) { o in
                    Button {
                        client.edit { d, _ in Edits.setCustom(&d, task: task.id, field: f.id, to: o, ts: nowTs()) }
                    } label: { CheckedLabel(o, checked: value == o) }
                }
            } label: {
                Text(verbatim: value).foregroundStyle(Color.primary)
            }
        default:
            plain(v)
        }
    }

    @ViewBuilder func plain(_ v: WorkspaceView) -> some View {
        switch ListColumns.value(key, task, v, now: nowTs()) {
        case .none: Text(verbatim: "")
        case .text(let s):
            if key == "Comments" {
                Label(s, systemImage: "bubble.left").labelStyle(.titleAndIcon).foregroundStyle(.secondary)
            } else {
                Text(verbatim: s).foregroundStyle(.secondary)
            }
        case .day(let d): Text(Fmt.due(d)).foregroundStyle(Color.secondary)
        }
    }
}
