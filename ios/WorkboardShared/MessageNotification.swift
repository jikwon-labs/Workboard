// A message's notification as Slack shows it (a communication notification):
// the sender's profile photo as its picture with the app's icon in the
// corner, their name on top and, for a channel, "#general" under it.
// Used by the notification extension for the server's pushes
// (ios/WorkboardNotifications) and by the app for its own notifications
// (Notifier.post). Who it's from: MessageSender (WorkboardKit).
//
// The Mac app's notification extension is built from this file too
// (scripts/bundle.sh), without WorkboardKit: MessageSender comes along.
//
// The photo comes from the folder the app shares with its extensions
// (`avatars`), where the app keeps a small copy of each teammate's photo and
// the pictures of bots, GitHub's mark say (AvatarBridge); the extension never
// goes to the server for it.
//
// iOS shows a notification this way only when the app has the
// Communication Notifications capability (Config/Workboard.entitlements)
// and lists INSendMessageIntent under NSUserActivityTypes (Config/Info.plist);
// otherwise `updating(from:)` throws and the plain notification stays.

import Foundation
import Intents
import UserNotifications
#if canImport(WorkboardKit)
import WorkboardKit
#endif

enum MessageNotification {
    /// The shared copies of teammates' photos; nil without the app group.
    static var avatars: URL? {
        AppGroup.folder?.appendingPathComponent("Avatars", isDirectory: true)
    }

    /// `content` shown as a message from `sender`, or `content` as it was
    /// when iOS won't (no capability, an older iOS).
    static func styled(_ content: UNNotificationContent, from sender: MessageSender) async -> UNNotificationContent {
        let image = avatars.map { sender.pictures(in: $0) }?
            .lazy.compactMap { try? Data(contentsOf: $0) }.first
            .map { INImage(imageData: $0) }
        let person = INPerson(personHandle: INPersonHandle(value: sender.person, type: .unknown), nameComponents: nil,
                              displayName: sender.name, image: image, contactIdentifier: nil, customIdentifier: sender.person)
        var recipients: [INPerson]?
        var group: INSpeakableString?
        let base = (content.mutableCopy() as? UNMutableNotificationContent) ?? UNMutableNotificationContent()
        #if os(macOS)
        // macOS can't give a group conversation the sender's picture (it has
        // no setImage(_:forParameterNamed:)): a channel's message shows as
        // the sender's own, with the channel on the line under their name
        if let place = sender.place { base.subtitle = place }
        #else
        if let place = sender.place {
            // a channel: iOS makes it a group conversation (its name under the
            // sender's) only with more than one recipient
            let me = INPerson(personHandle: INPersonHandle(value: "\(sender.workspace)/me", type: .unknown), nameComponents: nil,
                              displayName: nil, image: nil, contactIdentifier: nil, customIdentifier: nil, isMe: true)
            recipients = [me, person]
            group = INSpeakableString(spokenPhrase: place)
        }
        #endif
        let intent = INSendMessageIntent(recipients: recipients, outgoingMessageType: .outgoingMessageText, content: content.body,
                                         speakableGroupName: group, conversationIdentifier: sender.conversation,
                                         serviceName: nil, sender: person, attachments: nil)
        #if !os(macOS)
        // a group shows the group's picture: the sender's, as Slack does
        if group != nil, let image { intent.setImage(image, forParameterNamed: \.speakableGroupName) }
        #endif
        let interaction = INInteraction(intent: intent, response: nil)
        interaction.direction = .incoming
        try? await interaction.donate()
        // the sender's name on top (not "Bo in #general": the channel is
        // already under it)
        base.title = sender.name
        do {
            return try base.updating(from: intent)
        } catch {
            return content
        }
    }
}
