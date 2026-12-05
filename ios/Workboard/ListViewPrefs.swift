import SwiftUI
import WorkboardKit

/// A list's view settings (ListPrefsStore) for the Table, Gantt and
/// Timeline, kept up to date while they show: they take their tasks as the
/// Mac's filtered() does for every view, so Show closed (off by default),
/// the filter and the order are the List view's.
struct ListViewPrefs: DynamicProperty {
    @AppStorage private var text: String

    init(_ list: UInt64) {
        _text = AppStorage(wrappedValue: "", ListPrefsStore.key(list))
    }

    var prefs: ListPrefs {
        get { (try? JSON(parsing: text)).map(ListPrefs.init) ?? ListPrefs() }
        nonmutating set { text = newValue.json.serialized() }
    }

    var showClosed: Binding<Bool> {
        Binding(get: { prefs.showClosed }, set: { on in
            var p = prefs
            p.showClosed = on
            prefs = p
        })
    }

    /// The list's tasks these views show: top level, filtered and sorted
    /// as the List view would, closed ones only with Show closed on.
    @MainActor func tasks(_ client: SyncClient, list: UInt64) -> [TaskView] {
        let m = ListMoment(Date(), mondayWeek: ListMoment.mondayWeek(client.data))
        return TaskList.shown(client.view, list: list, prefs: prefs, me: client.me ?? 0, at: m)
    }
}
