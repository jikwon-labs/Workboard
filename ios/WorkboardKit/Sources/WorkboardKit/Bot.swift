// The workspace's own bot, as on the Mac: what the team server posts in a
// conversation for someone (huddle recording started, meeting notes ready)
// is marked `workboard_bot` and goes under the bot's name and icon, which
// the owner sets in Settings (extra.bot_name, extra.bot_icon; bot_icon_row
// in src/app/menus/workspace.rs, bot_name in crates/wb-net/src/protocol.rs).
// The server keeps both to the owner.

import Foundation

extension Edits {
    /// The name the bot goes by until its owner names it (wb_net::BOT_NAME).
    public static let defaultBotName = "Workboard"
    /// The longest name the bot may have, in characters (MAX_BOT_NAME).
    public static let maxBotName = 40
    /// The name an uploaded bot icon goes under (as the Mac names it).
    public static let botIconName = "Bot icon.png"

    /// wb_net::bot_name: the bot's name from extra.bot_name, the default
    /// while it has none, cut to `maxBotName` characters.
    public static func botName(_ set: String) -> String {
        let n = set.trimmed
        return n.isEmpty ? defaultBotName : String(n.prefix(maxBotName))
    }

    /// Settings' Save: the bot's name (trimmed and cut to `maxBotName`; the
    /// default's own name is kept as none, "", like the Mac) and its icon
    /// (an Attachment, as FileAPI.attachment makes it, or nil for the app's
    /// icon, written as null so going back reaches everyone). Writes only
    /// what changed; false when nothing did.
    @discardableResult
    public static func setBot(_ data: inout JSON, name: String, icon: JSON?) -> Bool {
        var n = String(name.trimmed.prefix(maxBotName))
        if n == defaultBotName { n = "" }
        var changed = false
        if (data.at("extra.bot_name")?.string ?? "") != n {
            data.set("extra.bot_name", .string(n))
            changed = true
        }
        let new = icon ?? .null
        if (data.at("extra.bot_icon") ?? .null) != new {
            data.set("extra.bot_icon", new)
            changed = true
        }
        return changed
    }
}

extension MessageView {
    /// Who a message is shown under, for running messages one after another
    /// together (run_key on the Mac): its author, or a bot as itself. A bot
    /// posts for someone but isn't them, so their own message right after a
    /// bot's starts a new run, and the other way round.
    public var runKey: String {
        if workboardBot { return "bot" }
        if let bot { return "bot:" + bot }
        return String(author)
    }

    /// The name the team server posts GitHub's messages under
    /// (server/src/github.rs `BOT`).
    public static let gitHubBot = "GitHub"

    /// One of GitHub's: a subscription's pull request, issue or review, or
    /// the answer to "/github". It shows GitHub's mark in place of the
    /// subscriber's photo (is_github on the Mac).
    public var isGitHub: Bool { !workboardBot && bot == Self.gitHubBot }
}

extension WorkspaceView {
    /// Data::bot_of: the name a bot's message shows in place of its
    /// author's, the workspace's own bot's or a webhook's; nil for a
    /// person's.
    public func botOf(_ m: MessageView) -> String? {
        m.workboardBot ? botName : m.bot
    }
}
