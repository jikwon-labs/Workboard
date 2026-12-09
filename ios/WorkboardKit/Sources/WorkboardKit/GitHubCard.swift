// A GitHub message's card, as the team server posts it for a channel's
// subscription (server/src/github.rs `Note::card`, GithubCard on the Mac):
// drawn as Slack's GitHub app draws it, in place of the text that apps
// from before cards show.

import Foundation

public struct GitHubCardView: Hashable, Sendable {
    /// "opened", "merged", "closed", "approved", "changes_requested" or
    /// "commented"
    public let kind: String
    /// "pull" or "issue"
    public let item: String
    public let repo: String
    public let number: UInt64
    public let title: String
    public let url: String
    /// Who did it: their GitHub login.
    public let by: String
    /// An opened one's description, cut short by the server.
    public let body: String

    init?(_ j: JSON) {
        guard let kind = j["kind"]?.string, let url = j["url"]?.string, url.hasPrefix("https://") else { return nil }
        self.kind = kind
        item = j["item"]?.string ?? "pull"
        repo = j["repo"]?.string ?? ""
        number = j["number"]?.uint ?? 0
        title = j["title"]?.string ?? ""
        self.url = url
        by = j["by"]?.string ?? ""
        body = j["body"]?.string ?? ""
    }

    /// The colour of the bar down its left, as on the Mac (card_color):
    /// opened green, merged and a finished issue purple, a pull request
    /// closed without merging red.
    public enum Tone: Sendable { case green, purple, red, gray }

    public var tone: Tone {
        switch (item, kind) {
        case (_, "opened"), (_, "approved"): .green
        case (_, "merged"), ("issue", "closed"): .purple
        case (_, "closed"), (_, "changes_requested"): .red
        default: .gray
        }
    }

    /// The first line's words before they are put in the reader's language
    /// (the Localizable key, "%@" for who): card_head on the Mac.
    public var headKey: String {
        switch (item, kind) {
        case ("issue", "opened"): "Issue opened by %@"
        case ("issue", "closed"): "Issue closed by %@"
        case (_, "opened"): "Pull request opened by %@"
        case (_, "merged"): "Pull request merged by %@"
        case (_, "closed"): "Pull request closed by %@"
        case (_, "approved"): "Pull request approved by %@"
        case (_, "changes_requested"): "Changes requested by %@"
        default: "Pull request reviewed by %@"
        }
    }

    /// "#42 Tidy the sign-in page"
    public var heading: String { "#\(number) \(title)" }
}
