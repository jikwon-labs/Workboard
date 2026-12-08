// Code built into both the app and its widget extension (ios/WorkboardWidgets).
//
// The folder the app shares with its extensions: the app group
// group.<bundle id> (Config/Workboard.entitlements and
// Config/WorkboardWidgets.entitlements). Each Info.plist names it under
// WBAppGroup, so the same code finds it in the app and in the widget.

import Foundation

enum AppGroup {
    static var id: String? { Bundle.main.object(forInfoDictionaryKey: "WBAppGroup") as? String }

    /// Nil where the group isn't set up (an unsigned build).
    static var folder: URL? {
        id.flatMap { FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: $0) }
    }
}
