import XCTest
@testable import WorkboardKit
import WorkboardFakeServer

/// The workspace's own bot, as on the Mac: its name and icon from Settings
/// (extra.bot_name, extra.bot_icon) and its messages (`workboard_bot`)
/// shown, run together, searched and told under it.
final class BotTests: XCTestCase {
    /// A message in #general (301) from member 2: the bot's (posted for
    /// them), a webhook's, or their own.
    func post(_ d: inout JSON, _ id: UInt64, workboardBot: Bool = false, bot: String? = nil, author: UInt64 = 2, ts: Int64 = 100) {
        var m: [String: JSON] = ["id": .int(Int64(id)), "author": .int(Int64(author)), "text": .string("Recording started"), "ts": .int(ts)]
        if workboardBot { m["workboard_bot"] = true }
        if let bot { m["bot"] = .string(bot) }
        d.updateItem(at: "channels", id: 301) { c in
            c["messages"] = .array((c["messages"]?.array ?? []) + [.object(m)])
        }
    }

    func message(_ d: JSON, _ id: UInt64) -> MessageView {
        WorkspaceView(d).channels.first { $0.id == 301 }!.messages.first { $0.id == id }!
    }

    func testGitHubsMessagesAreToldApart() {
        var d = SampleWorkspace.make()
        post(&d, 9001, bot: "GitHub")
        post(&d, 9002, bot: "Deploy Bot")
        post(&d, 9003, workboardBot: true)
        post(&d, 9004)
        XCTAssertTrue(message(d, 9001).isGitHub)
        XCTAssertFalse(message(d, 9002).isGitHub, "another app's")
        XCTAssertFalse(message(d, 9003).isGitHub, "the workspace's own bot")
        XCTAssertFalse(message(d, 9004).isGitHub, "a person's")
    }

    func testAGitHubCardIsReadAsTheServerPostsIt() {
        var d = SampleWorkspace.make()
        post(&d, 9101, bot: "GitHub")
        d.updateItem(at: "channels", id: 301) { c in
            var ms = c["messages"]?.array ?? []
            if var last = ms.popLast()?.object {
                last["github"] = .object([
                    "kind": "merged", "item": "pull", "repo": "chagok-teams/web", "number": 42,
                    "title": "Tidy the sign-in page", "url": "https://github.com/chagok-teams/web/pull/42",
                    "by": "octocat",
                ])
                ms.append(.object(last))
            }
            c["messages"] = .array(ms)
        }
        let card = message(d, 9101).github
        XCTAssertEqual(card?.heading, "#42 Tidy the sign-in page")
        XCTAssertEqual(card?.headKey, "Pull request merged by %@")
        XCTAssertEqual(card?.tone, .purple)
        XCTAssertEqual(card?.body, "")
    }

    func testGitHubCardsAreColouredAndHeadedByWhatHappened() {
        func card(_ kind: String, _ item: String) -> GitHubCardView {
            GitHubCardView(JSON.object(["kind": .string(kind), "item": .string(item), "url": "https://github.com/a/b/pull/1"]))!
        }
        XCTAssertEqual(card("opened", "pull").tone, .green)
        XCTAssertEqual(card("closed", "pull").tone, .red, "closed without merging")
        XCTAssertEqual(card("closed", "issue").tone, .purple, "a finished issue")
        XCTAssertEqual(card("opened", "issue").headKey, "Issue opened by %@")
        XCTAssertEqual(card("closed", "pull").headKey, "Pull request closed by %@")
        XCTAssertNil(GitHubCardView(JSON.object(["kind": "opened", "url": "javascript:alert(1)"])), "only a web address opens")
    }

    func testTheBotsNameIsTheDefaultUntilItHasOne() {
        XCTAssertEqual(Edits.botName(""), "Workboard")
        XCTAssertEqual(Edits.botName("  Chagok bot "), "Chagok bot")
        XCTAssertEqual(Edits.botName(String(repeating: "가", count: 50)).count, 40, "40 characters at most")
        XCTAssertEqual(WorkspaceView(SampleWorkspace.make()).botName, "Workboard")
        XCTAssertNil(WorkspaceView(SampleWorkspace.make()).botIcon, "the app's icon")
    }

    func testSaveWritesTheNameAndIconAsTheMacDoes() {
        var d = SampleWorkspace.make()
        XCTAssertTrue(Edits.setBot(&d, name: " Chagok bot ", icon: nil))
        XCTAssertEqual(d.at("extra.bot_name")?.string, "Chagok bot")
        XCTAssertEqual(d.at("extra.bot_icon") ?? .null, .null)
        XCTAssertFalse(Edits.setBot(&d, name: "Chagok bot", icon: nil), "nothing changed")

        let icon = FileAPI.attachment(sha: String(repeating: "a", count: 64), name: Edits.botIconName, isVideo: false, bytes: 10, w: 512, h: 512, secs: 0)
        XCTAssertTrue(Edits.setBot(&d, name: "Chagok bot", icon: icon))
        let v = WorkspaceView(d)
        XCTAssertEqual(v.botName, "Chagok bot")
        XCTAssertEqual(v.botIcon?.file, String(repeating: "a", count: 64))
        XCTAssertEqual(v.botIcon?.name, "Bot icon.png")

        XCTAssertTrue(Edits.setBot(&d, name: "Workboard", icon: nil))
        XCTAssertEqual(d.at("extra.bot_name")?.string, "", "the default's own name is the default")
        XCTAssertEqual(d.at("extra.bot_icon"), .null, "none is written as null, so going back reaches everyone")
        XCTAssertNil(WorkspaceView(d).botIcon)
        XCTAssertTrue(Edits.setBot(&d, name: String(repeating: "x", count: 60), icon: nil))
        XCTAssertEqual(d.at("extra.bot_name")?.string?.count, 40)
    }

    func testTheBotsMessagesGoUnderItsNameNotTheirAuthors() {
        var d = SampleWorkspace.make()
        Edits.setBot(&d, name: "Chagok bot", icon: nil)
        post(&d, 901, workboardBot: true)
        post(&d, 902, bot: "GitHub")
        post(&d, 903)
        let v = WorkspaceView(d)
        XCTAssertEqual(v.botOf(message(d, 901)), "Chagok bot")
        XCTAssertEqual(v.botOf(message(d, 902)), "GitHub")
        XCTAssertNil(v.botOf(message(d, 903)))
        // three runs: the bot, the webhook, then the person they posted for
        XCTAssertEqual(Set([901, 902, 903].map { message(d, $0).runKey }).count, 3)
    }

    func testABotsWordsAreMineToDeleteNotToEdit() {
        var d = SampleWorkspace.make()
        post(&d, 901, workboardBot: true, author: 1)
        post(&d, 902, bot: "GitHub", author: 1)
        post(&d, 903, author: 1)
        XCTAssertFalse(message(d, 901).isEditable(by: 1))
        XCTAssertFalse(message(d, 902).isEditable(by: 1))
        XCTAssertTrue(message(d, 903).isEditable(by: 1))
    }

    func testFromFindsTheBotByItsName() {
        var d = SampleWorkspace.make()
        Edits.setBot(&d, name: "Chagok bot", icon: nil)
        post(&d, 901, workboardBot: true)
        let v = WorkspaceView(d)
        let q = SearchQuery("from:chagok")
        XCTAssertTrue(q.matches(message(d, 901), members: v.members, me: 1, botName: v.botName))
        XCTAssertFalse(SearchQuery("from:alex").matches(message(d, 901), members: v.members, me: 1, botName: v.botName), "not its author's")
    }

    func testNoticesOfTheBotsMessagesNameTheBot() {
        var d = SampleWorkspace.make()
        Edits.setBot(&d, name: "Chagok bot", icon: nil)
        post(&d, 901, workboardBot: true)
        post(&d, 902, bot: "GitHub")
        var all = NotifyPrefs()
        all.setChannelMode(301, "all")
        let notes = Notify.candidates(d, prefs: all, me: 1, manager: false)
        XCTAssertEqual(notes.first { $0.key == "chat:301:901" }?.who, "Chagok bot")
        XCTAssertEqual(notes.first { $0.key == "chat:301:902" }?.who, "GitHub")
    }

    /// What a bot posted for me is somebody else's message: told, unread and
    /// in the Inbox as a person's would be.
    func testWhatABotPostedForMeIsNews() {
        let before = SampleWorkspace.make()
        var d = before
        let ts = nowTs()
        let unread = { (d: JSON) in WorkspaceView(d).channels.first { $0.id == 301 }!.unread(me: 1) }
        let had = unread(d)
        post(&d, 901, workboardBot: true, author: 1, ts: ts)
        post(&d, 902, bot: "GitHub", author: 1, ts: ts)
        post(&d, 903, author: 1, ts: ts)
        d.updateItem(at: "channels", id: 301) { c in
            c["messages"] = .array((c["messages"]?.array ?? []).map { m in
                var m = m
                if m["id"]?.uint == 902 { m["mentions"] = [1] }
                return m
            })
        }
        var all = NotifyPrefs()
        all.setChannelMode(301, "all")
        let keys = Set(Notify.candidates(d, prefs: all, me: 1, manager: false).map(\.key))
        XCTAssertTrue(keys.isSuperset(of: ["chat:301:901", "chat:301:902"]))
        XCTAssertFalse(keys.contains("chat:301:903"), "my own")
        let mention = Notify.candidates(d, prefs: NotifyPrefs(), me: 1, manager: false).first { $0.key == "chat:301:902" }
        XCTAssertEqual(mention?.who, "GitHub")
        XCTAssertNil(mention?.author)
        XCTAssertEqual(unread(d) - had, 2)
        XCTAssertEqual(Inbox.items(d, me: 1).first { $0.key == "chat:301:902" }?.bot, "GitHub")
        XCTAssertEqual(SyncClient.newMessages(before: before, after: d, me: 1, now: ts).map(\.id), [901, 902])
    }
}
