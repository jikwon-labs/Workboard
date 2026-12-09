// Keeps the widgets (ios/WorkboardWidgets) up to date: after each look at
// the workspace (Notifier.scan) the summary they show is written to the
// shared folder, and WidgetKit is asked to draw them again when it changed.

import Foundation
import WidgetKit
import WorkboardKit

@MainActor
enum WidgetBridge {
    /// What was written last, so an unchanged summary costs nothing.
    private static var last: WidgetSnapshot?

    static func update(client: SyncClient, inbox: [InboxItem]?) {
        if !client.needsSignIn, let data = client.data, let me = client.me {
            write(WidgetSnapshot.make(view: client.view, data: data, me: me, workspace: workspaceName(client), inbox: inbox, day: dayString()))
        } else {
            write(.empty)
        }
    }

    /// Signed out: the widgets (and Shortcuts' list of conversations) show
    /// nothing of the account that was here.
    static func clear() {
        write(.empty)
    }

    private static func write(_ s: WidgetSnapshot) {
        guard let folder = AppGroup.folder else { return }
        if s == last { return }
        last = s
        do {
            try s.write(to: folder)
            WidgetCenter.shared.reloadAllTimelines()
        } catch {
            last = nil
        }
    }

    static func workspaceName(_ client: SyncClient) -> String {
        client.view.name.isEmpty ? "Workboard" : client.view.name
    }
}
