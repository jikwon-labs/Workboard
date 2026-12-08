// Who is in which huddle (wb_net::Msg::CallIn / Msg::Calls).
//
// The phone tells the server the huddle it is in (`callIn`) on joining and
// leaving, and again after every welcome, since the server forgets a
// connection's huddle when the connection ends. The server sends everyone
// the huddles going on (`calls`) after welcome and whenever they change.
//
// What it is used for here:
// - joining a huddle already going on doesn't post another "Started a
//   huddle" card (which would ring everyone in the conversation again);
// - a huddle I'm already in, here or on my Mac, doesn't make a notification
//   (`Notify.withoutJoinedCalls`); the server leaves it out of my phone's
//   pushes the same way (server/src/notify.rs).

import Foundation

/// A huddle going on: its conversation (nil: one I can't see) and the
/// people in it.
public struct LiveCall: Equatable, Sendable {
    public var channel: UInt64?
    public var members: [UInt64]

    public init(channel: UInt64?, members: [UInt64]) {
        self.channel = channel
        self.members = members
    }

    init?(_ j: JSON) {
        guard j.object != nil else { return nil }
        channel = j["channel"]?.uint
        members = (j["members"]?.array ?? []).compactMap(\.uint)
    }

    var json: JSON {
        var o: [String: JSON] = ["members": .array(members.map(JSON.id))]
        if let channel { o["channel"] = .id(channel) }
        return .object(o)
    }
}

extension SyncClient {
    /// Tell the server this phone is in the huddle of `channel` now (nil:
    /// left it). Kept and told again after each welcome.
    public func callIn(_ channel: UInt64?) {
        callWant = channel
        if state.isConnected, let ws = socket {
            send(.callIn(channel: channel), on: ws)
        }
    }

    /// Who is in the huddle of conversation `ch` now, as the server says.
    public func huddleMembers(in ch: UInt64) -> [UInt64] {
        calls.first { $0.channel == ch }?.members ?? []
    }
}

extension Notify {
    /// `notes` without the huddles I'm in already: on this phone (`here`,
    /// the conversation of its huddle) or on another app of mine (`calls`).
    public static func withoutJoinedCalls(_ notes: [Note], calls: [LiveCall], me: UInt64, here: UInt64?) -> [Note] {
        notes.filter { n in
            guard n.kind == .huddle, case .channel(let ch, _) = n.target else { return true }
            if ch == here { return false }
            return !calls.contains { $0.channel == ch && $0.members.contains(me) }
        }
    }
}
