// Who a message notification is from, for showing it as Slack does: their
// profile photo as the notification's picture and their name on top, with
// "#general" under it for a channel (a communication notification; the app's
// MessageNotification in ios/WorkboardShared does the iOS part).
//
// The server's pushes carry it (server/src/push.rs, `sender_card`):
//   {"aps": {..., "mutable-content": 1}, "channel": 301, "ws": "...",
//    "from": {"id": 2, "name": "Bo", "photo": "<sha256>"}, "place": "#general"}
// "id" is left out for a bot, "place" in a direct message. A bot the apps
// show with a picture of their own says which in "icon": "github" (GitHub's
// mark) or "workboard" (the app's icon, for the workspace's bot; the icon
// its owner chose is its "photo"). The app's own notifications make the same
// from the note (Notifier.post).
//
// The photo is never fetched by the notification extension: the app keeps a
// small copy of each teammate's photo in the folder it shares with its
// extensions (`avatarFile`), and a push whose photo isn't there yet shows the
// name's initials.
//
// This file stands on its own (Foundation only): the Mac app's notification
// extension is compiled from it without the rest of WorkboardKit
// (scripts/bundle.sh, mac/WorkboardNotifications).

import Foundation

public struct MessageSender: Equatable, Sendable {
    /// The member who wrote it; nil for a bot.
    public var member: UInt64?
    public var name: String
    /// Their profile photo's file (a sha256), when they have one.
    public var photo: String?
    /// "#general" for a channel; nil in a direct message.
    public var place: String?
    public var channel: UInt64?
    /// The workspace's name on this iPhone ("ws", SyncClient.pushKey).
    public var workspace: String
    /// The picture a bot shows while it has no photo.
    public var icon: Icon?

    /// Pictures the apps have in them, kept in the avatars folder too
    /// (AvatarBridge; src/app/bot_photo.rs on the Mac).
    public enum Icon: String, CaseIterable, Sendable {
        case github, workboard
    }

    public init(member: UInt64?, name: String, photo: String?, place: String?, channel: UInt64?, workspace: String, icon: Icon? = nil) {
        self.member = member
        self.name = name
        self.photo = photo.flatMap { Self.isFileName($0) ? $0 : nil }
        self.place = place.flatMap { $0.isEmpty ? nil : $0 }
        self.channel = channel
        self.workspace = workspace
        self.icon = icon
    }

    /// From a push's payload; nil for anything but a message from someone
    /// (a call, a task, a summary).
    public init?(userInfo info: [AnyHashable: Any]) {
        guard let from = info["from"] as? [AnyHashable: Any],
              let name = (from["name"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines), !name.isEmpty
        else { return nil }
        self.init(member: Self.number(from["id"]), name: name, photo: from["photo"] as? String,
                  place: info["place"] as? String, channel: Self.number(info["channel"]),
                  workspace: info["ws"] as? String ?? "",
                  icon: (from["icon"] as? String).flatMap(Icon.init(rawValue:)))
    }

    /// The same conversation in one workspace is one thread of
    /// notifications, and one name to Siri and the Share sheet.
    public var conversation: String { "\(workspace)/ch-\(channel.map(String.init) ?? "?")" }

    /// The same person each time: a member by id, a bot by its name.
    public var person: String { member.map { "\(workspace)/member-\($0)" } ?? "\(workspace)/bot-\(name)" }

    /// Where the app keeps the small copy of the photo, in `folder` (the
    /// avatars folder it shares with its extensions).
    public func avatarFile(in folder: URL) -> URL? {
        photo.map { Self.avatarFile($0, in: folder) }
    }

    public static func avatarFile(_ photo: String, in folder: URL) -> URL {
        folder.appendingPathComponent(photo + ".png")
    }

    /// The pictures to show it with in `folder`, best first: the photo, and
    /// a bot's own picture where that isn't there (yet).
    public func pictures(in folder: URL) -> [URL] {
        [avatarFile(in: folder), icon.map { Self.iconFile($0, in: folder) }].compactMap { $0 }
    }

    public static func iconFile(_ icon: Icon, in folder: URL) -> URL {
        folder.appendingPathComponent(icon.rawValue + ".png")
    }

    /// How large the shared copy of a photo is (pixels a side): the
    /// notification draws it at about 40 points.
    public static let avatarSide = 180

    /// A file's name on the server: a sha256 in lowercase hex
    /// (FileAPI.isFileName), so never a path.
    static func isFileName(_ s: String) -> Bool {
        s.count == 64 && s.allSatisfy { ("0"..."9").contains($0) || ("a"..."f").contains($0) }
    }

    static func number(_ v: Any?) -> UInt64? {
        if let n = v as? NSNumber { return n.uint64Value }
        if let s = v as? String { return UInt64(s) }
        return nil
    }
}
