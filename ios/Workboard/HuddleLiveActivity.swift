// The huddle I'm in, on the Lock Screen and in the Dynamic Island (the
// Live Activity in HuddleActivity.swift, drawn by the widget extension).
// CallManager starts it once in the call, tells it when the number of
// people or my microphone changes, and ends it on leaving. Updates are made
// here while the app runs (a huddle keeps it running in the background for
// its audio), so no push is needed.

import ActivityKit
import Foundation

@MainActor
final class HuddleLiveActivity {
    private var activity: Activity<HuddleAttributes>?
    private var state: HuddleAttributes.ContentState?

    func start(channel: UInt64, title: String, people: Int, muted: Bool) {
        end()
        guard ActivityAuthorizationInfo().areActivitiesEnabled else { return }
        let s = HuddleAttributes.ContentState(people: people, muted: muted)
        let attributes = HuddleAttributes(channel: channel, title: title, started: Date())
        activity = try? Activity.request(attributes: attributes, content: .init(state: s, staleDate: nil))
        state = s
    }

    func update(people: Int, muted: Bool) {
        guard let activity else { return }
        let s = HuddleAttributes.ContentState(people: people, muted: muted)
        guard s != state else { return }
        state = s
        Task { await activity.update(.init(state: s, staleDate: nil)) }
    }

    func end() {
        guard let a = activity else { return }
        activity = nil
        state = nil
        Task { await a.end(nil, dismissalPolicy: .immediate) }
    }

    /// One left over from a run that ended without leaving (the app was
    /// stopped mid-huddle): nobody is in that call from here any more.
    static func endLeftovers() {
        for a in Activity<HuddleAttributes>.activities {
            Task { await a.end(nil, dismissalPolicy: .immediate) }
        }
    }
}
