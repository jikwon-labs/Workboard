import XCTest
@testable import WorkboardKit

/// Who a message notification is from (MessageSender.swift), as the
/// server's pushes say it (server/src/push.rs, `sender_card`).
final class MessageSenderTests: XCTestCase {
    let sha = String(repeating: "a", count: 64)

    func testAChannelMessageFromAMemberWithAPhoto() throws {
        let info: [AnyHashable: Any] = [
            "aps": ["alert": ["title": "Bo in #general", "body": "hi"], "mutable-content": 1],
            "channel": NSNumber(value: 301), "ws": "team.example.com",
            "from": ["id": NSNumber(value: 2), "name": "Bo", "photo": sha], "place": "#general",
        ]
        let s = try XCTUnwrap(MessageSender(userInfo: info))
        XCTAssertEqual(s, MessageSender(member: 2, name: "Bo", photo: sha, place: "#general", channel: 301, workspace: "team.example.com"))
        XCTAssertEqual(s.conversation, "team.example.com/ch-301")
        XCTAssertEqual(s.person, "team.example.com/member-2")
        let folder = URL(fileURLWithPath: "/tmp/Avatars")
        XCTAssertEqual(s.avatarFile(in: folder)?.lastPathComponent, sha + ".png")
    }

    func testADirectMessageHasNoPlaceAndABotHasNoPhoto() throws {
        let dm = try XCTUnwrap(MessageSender(userInfo: ["channel": 9, "from": ["id": "4", "name": "Dee"]]))
        XCTAssertNil(dm.place)
        XCTAssertEqual(dm.member, 4)
        XCTAssertNil(dm.avatarFile(in: URL(fileURLWithPath: "/tmp")))
        let bot = try XCTUnwrap(MessageSender(userInfo: ["channel": 10, "place": "#deploys", "from": ["name": "Deploy bot"]]))
        XCTAssertNil(bot.member)
        XCTAssertEqual(bot.person, "/bot-Deploy bot")
        XCTAssertEqual(bot.pictures(in: URL(fileURLWithPath: "/tmp")), [])
    }

    /// GitHub's push shows its mark, the workspace's bot the icon its owner
    /// chose, else (or until that is here) the app's.
    func testABotSaysItsPicture() throws {
        let folder = URL(fileURLWithPath: "/tmp/Avatars")
        let names = { (from: [String: Any]) in
            try XCTUnwrap(MessageSender(userInfo: ["channel": 10, "from": from])).pictures(in: folder).map(\.lastPathComponent)
        }
        XCTAssertEqual(try names(["name": "GitHub", "icon": "github"]), ["github.png"])
        XCTAssertEqual(try names(["name": "Workboard", "icon": "workboard"]), ["workboard.png"])
        XCTAssertEqual(try names(["name": "Workboard", "icon": "workboard", "photo": sha]), [sha + ".png", "workboard.png"])
        XCTAssertEqual(try names(["name": "GitHub"]), [], "an older server's")
        XCTAssertEqual(try names(["name": "X", "icon": "../../secret"]), [], "never a path")
    }

    func testOnlyMessagesFromSomeoneAndOnlyFileNamesAsPhotos() {
        // a call, a task, a summary: no "from"
        XCTAssertNil(MessageSender(userInfo: ["kind": "huddle", "channel": 10]))
        XCTAssertNil(MessageSender(userInfo: ["from": ["id": 2, "name": "  "]]))
        // a photo that isn't a file's name is never a path
        let s = MessageSender(userInfo: ["from": ["id": 2, "name": "Bo", "photo": "../../secret"]])
        XCTAssertNil(s?.photo)
    }
}
