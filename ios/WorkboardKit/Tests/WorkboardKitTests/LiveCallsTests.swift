import XCTest
@testable import WorkboardKit
import WorkboardFakeServer

/// Who is in which huddle (LiveCalls.swift): the phone tells the server its
/// huddle, hears everyone's, and a huddle I'm already in doesn't ring.
@MainActor
final class LiveCallsTests: FakeServerTestCase {
    func signedIn(_ server: FakeServer, _ url: String, member: UInt64) async -> SyncClient {
        let c = device(url)
        await until("sign-in screen") { c.needsSignIn }
        c.signIn(.invite(code: server.invite(member: member), email: nil, newPassword: nil))
        await until("signed in as \(member)") { c.canEdit && c.state.isConnected && c.me == member }
        return c
    }

    func testTheMessagesHaveTheServersShape() {
        XCTAssertEqual(ClientMessage.callIn(channel: 301).json, ["type": "call_in", "channel": 301])
        XCTAssertEqual(ClientMessage.callIn(channel: nil).json, ["type": "call_in"])
        XCTAssertEqual(ClientMessage(text: #"{"type":"call_in"}"#), .callIn(channel: nil))
        XCTAssertEqual(
            ServerMessage(text: #"{"type":"calls","calls":[{"channel":301,"members":[1,2]},{"members":[3]}]}"#),
            .calls([LiveCall(channel: 301, members: [1, 2]), LiveCall(channel: nil, members: [3])])
        )
    }

    func testEveryoneHearsWhoIsInAHuddle() async throws {
        let server = FakeServer(snapshot: SampleWorkspace.make(), requireSignIn: true)
        let url = "ws://127.0.0.1:\(try await server.start(port: 0))"
        defer { server.stop() }
        let a = await signedIn(server, url, member: 1)
        let b = await signedIn(server, url, member: 2)
        XCTAssertEqual(b.huddleMembers(in: 301), [])
        await until("B hears that no huddle is going on") { b.huddleEmpty(in: 301) }

        a.callIn(301)
        await until("B hears A in #general's huddle") { b.huddleMembers(in: 301) == [1] }
        XCTAssertFalse(b.huddleEmpty(in: 301))
        b.callIn(301)
        await until("A hears both") { a.huddleMembers(in: 301) == [1, 2] }

        a.callIn(nil)
        await until("B hears A left") { b.huddleMembers(in: 301) == [2] }
        b.callIn(nil)
        await until("both hear it ended") { a.huddleEmpty(in: 301) && b.huddleEmpty(in: 301) }
    }

    func testAHuddleCardIsOverWhenNobodyIsLeftOrALaterOneStarted() {
        var d = SampleWorkspace.make()
        XCTAssertTrue(Edits.postHuddle(&d, channel: 301, me: 1, id: 9001, ts: 60))
        XCTAssertTrue(Edits.postHuddle(&d, channel: 301, me: 2, id: 9002, ts: 90))
        let messages = WorkspaceView(d).channels.first { $0.id == 301 }!.messages
        XCTAssertFalse(HuddleCard.isNewest(9001, channel: 301, in: messages))
        XCTAssertTrue(HuddleCard.isNewest(9002, channel: 301, in: messages))

        let over = { (newest: Bool, empty: Bool, here: Bool, now: Int64) in
            HuddleCard.isOver(newest: newest, empty: empty, here: here, ts: 90, now: now)
        }
        XCTAssertTrue(over(true, true, false, 500), "nobody is left")
        XCTAssertFalse(over(true, false, false, 500), "someone is in it, or it isn't known")
        XCTAssertFalse(over(true, true, true, 500), "I'm in it here")
        XCTAssertFalse(over(true, true, false, 92), "just started")
        XCTAssertTrue(over(false, false, true, 500), "a later huddle is the one going on")
    }

    func testAHuddleImInAlreadyDoesNotRing() {
        let huddle = { (ch: UInt64, key: String) in
            Note(key: key, kind: .huddle, title: "Bo started a huddle", body: "", target: .channel(ch, thread: nil), ts: 1)
        }
        let dm = Note(key: "dm", kind: .direct, title: "Bo", body: "hi", target: .channel(301, thread: nil), ts: 1)
        let notes = [huddle(301, "h301"), huddle(302, "h302"), dm]
        let keys = { (n: [Note]) in n.map(\.key) }
        // in #general's huddle on my Mac
        let onMac = [LiveCall(channel: 301, members: [1, 2])]
        XCTAssertEqual(keys(Notify.withoutJoinedCalls(notes, calls: onMac, me: 1, here: nil)), ["h302", "dm"])
        // someone else's huddle there doesn't hide mine
        XCTAssertEqual(keys(Notify.withoutJoinedCalls(notes, calls: onMac, me: 3, here: nil)), ["h301", "h302", "dm"])
        // in a huddle on this phone (the server may not have heard yet)
        XCTAssertEqual(keys(Notify.withoutJoinedCalls(notes, calls: [], me: 1, here: 302)), ["h301", "dm"])
    }
}
