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
