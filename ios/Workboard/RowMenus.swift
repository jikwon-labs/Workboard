import SwiftUI
import UIKit
import WorkboardKit

// What a long press (or the iPad's pointer right-click) on a row offers,
// as the Mac's right-click menus (src/app/parity/context_menus.rs): the
// common changes without opening the thing, a window of its own (iPad),
// and its link. Every row has a line icon (SF Symbols).

/// Open in New Window and Copy link, for a row that opens one thing.
struct ItemMenuItems: View {
    let route: Nav.Route

    var body: some View {
        NewWindowButton(route: route)
        if let link = route.itemLink {
            Button { UIPasteboard.general.string = link.url } label: { Label("Copy link", systemImage: "link") }
        }
    }
}

/// A task row's menu: status, priority, due date, complete, archive, as
/// the Mac's task menu.
struct TaskMenuItems: View {
    @Environment(SyncClient.self) private var client
    let task: TaskView

    var body: some View {
        let v = client.view
        let t = task
        let can = client.canEdit(task: t)
        let closed = v.status(of: t).isClosed
        ItemMenuItems(route: .task(t.id))
        Button { UIPasteboard.general.string = "\(t.id)" } label: { Label("Copy ID", systemImage: "number") }
        if can {
            Divider()
            Button {
                client.edit { d, me in Edits.setDone(&d, task: t.id, done: !closed, me: me, ts: nowTs()) }
            } label: {
                Label(closed ? "Reopen" : "Mark complete", systemImage: closed ? "arrow.uturn.backward.circle" : "checkmark.circle")
            }
            Menu {
                ForEach(v.statuses(forList: t.listId), id: \.name) { st in
                    Button {
                        client.edit { d, me in Edits.setStatus(&d, task: t.id, to: st.name, me: me, ts: nowTs()) }
                    } label: {
                        CheckedLabel(st.name.uppercased(), checked: st.name == t.status)
                    }
                }
            } label: { Label("Status", systemImage: "circle.dashed") }
            if v.apps.priorities {
                Menu {
                    ForEach([1, 2, 3, 4, 0], id: \.self) { p in
                        Button {
                            client.edit { d, me in Edits.setPriority(&d, task: t.id, to: p, me: me, ts: nowTs()) }
                        } label: {
                            CheckedLabel(L(Edits.priorityLabels[p]), checked: t.priority == p)
                        }
                    }
                } label: { Label("Priority", systemImage: "flag") }
            }
            Menu {
                due("Today", days: 0)
                due("Tomorrow", days: 1)
                due("Next week", days: 7)
                Button {
                    client.edit { d, me in Edits.setDue(&d, task: t.id, to: nil, me: me, ts: nowTs()) }
                } label: { CheckedLabel("No date", checked: t.due == nil) }
            } label: { Label("Due date", systemImage: "calendar") }
            Divider()
            Button {
                client.edit { d, me in Edits.setArchived(&d, task: t.id, true, me: me, ts: nowTs()) }
            } label: { Label("Archive", systemImage: "archivebox") }
        }
    }

    func due(_ title: LocalizedStringKey, days: Int) -> some View {
        let day = dayString(Date().addingTimeInterval(Double(days) * 86400))
        return Button {
            client.edit { d, me in Edits.setDue(&d, task: task.id, to: day, me: me, ts: nowTs()) }
        } label: { CheckedLabel(title, checked: task.due == day) }
    }
}

/// A conversation row's menu.
struct ChannelMenuItems: View {
    @Environment(SyncClient.self) private var client
    let channel: ChannelView

    var body: some View {
        NewWindowButton(route: .channel(channel.id))
        if channel.unread(me: client.me ?? 0) > 0 {
            Button {
                let c = channel
                guard let last = c.messages.last?.ts else { return }
                client.editLocal { d in Edits.markRead(&d, channel: c.id, ts: max(last, nowTs())) }
            } label: { Label("Mark as read", systemImage: "envelope.open") }
        }
    }
}
