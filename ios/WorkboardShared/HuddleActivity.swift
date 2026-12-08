// The huddle on the Lock Screen and in the Dynamic Island (a Live Activity).
//
// The app starts it once it is in a huddle's call and ends it when it leaves
// (HuddleLiveActivity.swift); the widget extension draws it
// (ios/WorkboardWidgets/HuddleActivityView.swift). Its Mute and Leave
// buttons run these intents in the app (LiveActivityIntent), which hands them
// to the huddle through `HuddleControls`.

import ActivityKit
import AppIntents
import Foundation

struct HuddleAttributes: ActivityAttributes {
    struct ContentState: Codable, Hashable {
        /// people in the call, me included
        var people: Int
        var muted: Bool
    }

    var channel: UInt64
    /// "# general", or the other person's name
    var title: String
    /// when I joined: the timer counts from here, as the huddle bar's does
    var started: Date
}

/// What the Live Activity's buttons do, set by the app (CallManager).
@MainActor
final class HuddleControls {
    static let shared = HuddleControls()
    var toggleMute: () async -> Void = {}
    var leave: () async -> Void = {}
}

struct HuddleMuteIntent: LiveActivityIntent {
    static let title: LocalizedStringResource = "Mute or unmute"
    static let isDiscoverable = false

    init() {}

    func perform() async throws -> some IntentResult {
        await HuddleControls.shared.toggleMute()
        return .result()
    }
}

struct HuddleLeaveIntent: LiveActivityIntent {
    static let title: LocalizedStringResource = "Leave huddle"
    static let isDiscoverable = false

    init() {}

    func perform() async throws -> some IntentResult {
        await HuddleControls.shared.leave()
        return .result()
    }
}
