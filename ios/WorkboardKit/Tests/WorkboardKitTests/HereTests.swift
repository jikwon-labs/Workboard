import XCTest
@testable import WorkboardKit
import WorkboardFakeServer

/// Seeing each other on a page (Here.swift), as on the Mac (src/app/live.rs).
@MainActor
final class HereTests: FakeServerTestCase {
    let t0 = Date(timeIntervalSince1970: 1_800_000_000)
    func at(_ secs: TimeInterval) -> Date { t0.addingTimeInterval(secs) }

    func testHereMessagesHaveTheRealServersShape() {
        XCTAssertEqual(ClientMessage.here(page: .doc(401), at: HerePoint(10, 20.5), say: "Hi").json,
                       ["type": "here", "page": ["kind": "doc", "id": 401], "at": [10.0, 20.5], "say": "Hi"])
        XCTAssertEqual(ClientMessage.here(page: nil).json, ["type": "here"])
        XCTAssertEqual(ClientMessage(text: #"{"type":"here","page":{"kind":"board","id":111}}"#), .here(page: .board(111)))
        XCTAssertEqual(ClientMessage(text: #"{"type":"here"}"#), .here(page: nil))
        XCTAssertEqual(ServerMessage(text: #"{"type":"here","member":2,"page":{"kind":"dashboard","id":5},"at":[1,2]}"#),
                       .here(member: 2, page: .dashboard(5), at: HerePoint(1, 2)))
        XCTAssertEqual(ServerMessage(text: #"{"type":"here","member":2}"#), .here(member: 2, page: nil))
        XCTAssertEqual(ServerMessage(text: #"{"type":"here"}"#), .unknown("here without member"))
        // a pointer that isn't two numbers is no pointer
        XCTAssertEqual(ServerMessage(text: #"{"type":"here","member":2,"page":{"kind":"doc","id":1},"at":[1]}"#),
                       .here(member: 2, page: .doc(1)))
    }

    func testABubbleIsTrimmedAndCutAtThirtyCharactersAsRustCountsThem() {
        XCTAssertEqual(HereAPI.cut("  hello \n"), "hello")
        XCTAssertEqual(HereAPI.cut(String(repeating: "가", count: 40)), String(repeating: "가", count: 30))
        // Rust counts Unicode scalars: a flag is two
        let flags = String(repeating: "🇰🇷", count: 20)
        XCTAssertEqual(HereAPI.cut(flags).unicodeScalars.count, 30)
        XCTAssertEqual(HereAPI.limit("short"), "short")
        XCTAssertEqual(HereAPI.limit(String(repeating: "a", count: 31)).count, 30)
    }

    func testWhereIAmGoesWhenItChangesAndAgainEveryFewSeconds() {
        var r = HereRoom()
        let doc = HereTold(page: .doc(401))
        // a new page goes at once
        var (m, next) = r.send(doc, now: at(0))
        XCTAssertEqual(m, .here(page: .doc(401)))
        XCTAssertEqual(next, HereAPI.again)
        // a pointer moving right after waits for HereAPI.every
        var moved = doc
        moved.at = HerePoint(10, 10)
        (m, next) = r.send(moved, now: at(0.02))
        XCTAssertNil(m)
        XCTAssertEqual(next!, 0.03, accuracy: 0.0001)
        (m, _) = r.send(moved, now: at(0.051))
        XCTAssertEqual(m, .here(page: .doc(401), at: HerePoint(10, 10)))
        // a bubble goes at once, however soon
        var saying = moved
        saying.say = "Hi"
        (m, _) = r.send(saying, now: at(0.06))
        XCTAssertEqual(m, .here(page: .doc(401), at: HerePoint(10, 10), say: "Hi"))
        // nothing new: again after HereAPI.again
        (m, next) = r.send(saying, now: at(1))
        XCTAssertNil(m)
        XCTAssertEqual(next!, HereAPI.again - 0.94, accuracy: 0.0001)
        (m, _) = r.send(saying, now: at(3.1))
        XCTAssertEqual(m, .here(page: .doc(401), at: HerePoint(10, 10), say: "Hi"))
        // someone came to my page: at once
        r.heard(member: 2, page: .doc(401), at: nil, say: nil, me: 1, now: at(3.11))
        XCTAssertTrue(r.again)
        (m, _) = r.send(saying, now: at(3.12))
        XCTAssertNotNil(m)
        XCTAssertFalse(r.again)
        // left: said once
        (m, next) = r.send(nil, now: at(4))
        XCTAssertEqual(m, .here(page: nil))
        XCTAssertNil(next)
        (m, _) = r.send(nil, now: at(5))
        XCTAssertNil(m)
        // the connection went: the page goes again at once when back
        _ = r.send(doc, now: at(6))
        r.lost()
        (m, _) = r.send(doc, now: at(6.01))
        XCTAssertEqual(m, .here(page: .doc(401)))
    }

    func testOthersComeMoveAndGo() {
        var r = HereRoom()
        r.heard(member: 1, page: .doc(401), at: nil, say: nil, me: 1, now: at(0))
        XCTAssertEqual(r.peers, [], "never myself")
        r.heard(member: 2, page: .doc(401), at: HerePoint(5, 6), say: "  hi  ", me: 1, now: at(0))
        r.heard(member: 3, page: .whiteboard(9), at: nil, say: "   ", me: 1, now: at(0))
        r.heard(member: 4, page: .doc(401), at: nil, say: nil, me: 1, now: at(1))
        XCTAssertEqual(r.here(on: .doc(401)), [2, 4])
        XCTAssertEqual(r.peer(2)?.say, "hi")
        XCTAssertNil(r.peer(3)?.say, "a bubble of spaces is none")
        XCTAssertFalse(r.again, "not on a page myself")
        // someone goes to another page; another leaves
        r.heard(member: 2, page: .whiteboard(9), at: nil, say: nil, me: 1, now: at(2))
        r.heard(member: 4, page: nil, at: nil, say: nil, me: 1, now: at(2))
        XCTAssertEqual(r.here(on: .doc(401)), [])
        XCTAssertEqual(r.here(on: .whiteboard(9)), [2, 3], "in the order they first came")
        // not heard from for HereAPI.gone: gone; nor someone not connected
        r.forget(now: at(HereAPI.gone + 0.5), online: [])
        XCTAssertEqual(r.here(on: .whiteboard(9)), [2])
        r.forget(now: at(3), online: [1, 3])
        XCTAssertEqual(r.peers, [])
    }

    func testFollowingOpensTheirPagesUntilTheyLeaveOrIGoElsewhere() {
        var r = HereRoom()
        r.heard(member: 2, page: .doc(401), at: HerePoint(10, 900), say: nil, me: 1, now: at(0))
        r.toggleFollow(2)
        XCTAssertEqual(r.follow?.took, .doc(401))
        XCTAssertEqual(r.followAt(.doc(401)), HerePoint(10, 900))
        XCTAssertNil(r.followAt(.doc(402)))
        var opened: [HerePage] = []
        XCTAssertNil(r.followStep(myPage: .doc(401), now: at(0)) { opened.append($0); return true })
        XCTAssertEqual(opened, [])
        // they go to another page: it opens
        r.heard(member: 2, page: .whiteboard(9), at: nil, say: nil, me: 1, now: at(1))
        XCTAssertNil(r.followStep(myPage: .doc(401), now: at(1)) { opened.append($0); return true })
        XCTAssertEqual(opened, [.whiteboard(9)])
        // the page before still shows for a moment: still following
        XCTAssertNil(r.followStep(myPage: .doc(401), now: at(1.5)) { _ in true })
        XCTAssertNil(r.followStep(myPage: .whiteboard(9), now: at(1.6)) { _ in true })
        XCTAssertNil(r.follow?.openedAt)
        // I go back myself: done, with nothing to say
        let end = r.followStep(myPage: .doc(401), now: at(2)) { _ in true }
        XCTAssertEqual(end?.member, 2)
        XCTAssertEqual(end?.why, .wentElsewhere)
        XCTAssertNil(r.follow)

        // a page this phone doesn't open (a space's board)
        r.toggleFollow(2)
        r.heard(member: 2, page: HerePage(kind: "board", id: 100), at: nil, say: nil, me: 1, now: at(3))
        XCTAssertEqual(r.followStep(myPage: .whiteboard(9), now: at(3)) { _ in false }?.why, .cantOpen)

        // they leave
        r.heard(member: 2, page: .whiteboard(9), at: nil, say: nil, me: 1, now: at(4))
        r.toggleFollow(2)
        r.toggleFollow(2)
        XCTAssertNil(r.follow, "a second tap stops")
        r.toggleFollow(2)
        r.heard(member: 2, page: nil, at: nil, say: nil, me: 1, now: at(5))
        XCTAssertEqual(r.followStep(myPage: .whiteboard(9), now: at(5)) { _ in true }?.why, .left)
    }

    func testASpotCarriesOverToTheMacsPage() {
        // a whiteboard: board coordinates, whatever the pan and zoom
        let c = HereMap.Canvas(pan: CGPoint(x: 100, y: -50), zoom: 2)
        XCTAssertEqual(c.toPage(CGPoint(x: 140, y: 50)), HerePoint(20, 50))
        XCTAssertEqual(c.toPhone(HerePoint(20, 50)), CGPoint(x: 140, y: 50))

        // a doc page: the left edge of the text is the Mac's, as is the right
        let d = HereMap.Column.doc(width: 400)
        XCTAssertEqual(d.toPage(CGPoint(x: 20, y: 20)), HerePoint(60, 24))
        XCTAssertEqual(d.toPage(CGPoint(x: 380, y: 520)), HerePoint(860, 524))
        XCTAssertEqual(d.toPhone(HerePoint(460, 300)).x, 200, accuracy: 0.001)
        XCTAssertEqual(d.toPhone(d.toPage(CGPoint(x: 123, y: 456))).y, 456, accuracy: 0.001)

        // a board: the third column here is the Mac's third
        let b = HereMap.Columns()
        let third = b.toPage(CGPoint(x: 16 + 2 * 292 + 140, y: 200))
        XCTAssertEqual(third.x, 2 * 264 + 126, accuracy: 0.001)
        XCTAssertEqual(third.y, 200)
        let back = b.toPhone(third)
        XCTAssertEqual(back.x, 16 + 2 * 292 + 140, accuracy: 0.001)
        // in the gap after a column: its edge
        XCTAssertEqual(b.toPage(CGPoint(x: 16 + 285, y: 0)).x, 252, accuracy: 0.001)
        XCTAssertEqual(b.toPage(CGPoint(x: 0, y: 0)).x, 0, accuracy: 0.001)

        // following: the page moves once their pointer leaves the middle half
        let visible = CGRect(x: 0, y: 1000, width: 400, height: 800)
        XCTAssertNil(HereMap.reveal(CGPoint(x: 200, y: 1400), visible: visible))
        XCTAssertEqual(HereMap.reveal(CGPoint(x: 200, y: 1900), visible: visible), CGVector(dx: 0, dy: 500))
    }

    // MARK: on the fake server

    func signedIn(_ server: FakeServer, _ url: String, member: UInt64) async -> SyncClient {
        let c = device(url)
        await until("sign-in screen") { c.needsSignIn }
        c.signIn(.invite(code: server.invite(member: member), email: nil, newPassword: nil))
        await until("signed in as \(member)") { c.canEdit && c.state.isConnected && c.me == member }
        return c
    }

    func testOthersSeeMyFacePointerAndBubbleOnThePage() async throws {
        let server = FakeServer(snapshot: SampleWorkspace.make(), requireSignIn: true)
        let url = try await start(server)
        defer { server.stop() }
        let a = await signedIn(server, url, member: 1)
        let b = await signedIn(server, url, member: 2)

        a.here.enter(.doc(401))
        await until("B sees A on the doc") { b.here.here(on: .doc(401)) == [1] }
        XCTAssertEqual(a.here.here(on: .doc(401)), [], "A doesn't see itself")

        // A's finger on the page
        a.here.point(HerePoint(120.04, 48.26))
        await until("B sees A's pointer") { b.here.peers.first?.at == HerePoint(120, 48.3) }

        // A opens a bubble and types: B sees it as it's typed
        a.here.openBubble(at: HerePoint(10, 10))
        a.here.typeBubble("Lo")
        await until("B sees the start") { b.here.peers.first?.say == "Lo" }
        a.here.typeBubble("Look here")
        await until("B sees the rest") { b.here.peers.first?.say == "Look here" }
        // sent: up for a while, then gone; the pointer stays while the finger does
        a.here.sendBubble()
        XCTAssertNotNil(a.here.bubble?.sent)
        a.here.now = { Date().addingTimeInterval(HereAPI.sayShows) }
        a.here.pump()
        XCTAssertNil(a.here.bubble)
        await until("B sees the bubble go") { b.here.peers.first?.say == nil }
        // finger lifted: no pointer (A's clock stays ahead from here on)
        a.here.point(nil)
        await until("B sees the pointer go") { b.here.peers.first != nil && b.here.peers.first?.at == nil }

        // B comes to the same page: A says it's there at once (not in a few seconds)
        let before = a.here.sent.count
        b.here.enter(.doc(401))
        await until("A sees B") { a.here.here(on: .doc(401)) == [2] }
        await until("A said where it is again", timeout: 1) { a.here.sent.count > before }

        // A goes to another page: B sees A there instead
        a.here.enter(.whiteboard(9001))
        await until("A on the whiteboard") { b.here.here(on: .whiteboard(9001)) == [1] }
        XCTAssertEqual(b.here.here(on: .doc(401)), [])

        // A leaves the pages: B hears it in a moment
        a.here.leave(.whiteboard(9001))
        await until("A gone from B's pages") { b.here.peers.isEmpty }

        // A's app goes away while on a page: the server says A left
        a.here.enter(.doc(401))
        await until("A back") { b.here.here(on: .doc(401)) == [1] }
        a.disconnect()
        await until("the server says A left") { b.here.peers.isEmpty }
        XCTAssertEqual(server.lastHere(from: a.settings.device), .here(page: .doc(401)))
    }

    func testFollowingSomeoneOpensThePageTheyGoTo() async throws {
        let server = FakeServer(snapshot: SampleWorkspace.make(), requireSignIn: true)
        let url = try await start(server)
        defer { server.stop() }
        let a = await signedIn(server, url, member: 1)
        let b = await signedIn(server, url, member: 2)
        var opened: [HerePage] = []
        b.here.opener = { page in
            opened.append(page)
            // a space's board isn't on the phone; the rest open as a screen would
            if page.kind == HerePage.boardKind { return false }
            b.here.enter(page)
            return true
        }

        a.here.enter(.doc(401))
        b.here.enter(.doc(401))
        await until("B sees A") { b.here.here(on: .doc(401)) == [1] }
        b.here.toggleFollow(1)
        XCTAssertEqual(b.here.follow?.member, 1)

        a.here.enter(.whiteboard(9001))
        await until("B opened A's whiteboard") { opened == [.whiteboard(9001)] }
        XCTAssertEqual(b.here.page, .whiteboard(9001))
        XCTAssertEqual(b.here.follow?.took, .whiteboard(9001))

        // somewhere B can't go: following ends, and B is told why
        a.here.enter(.board(100))
        await until("following ended") { b.here.follow == nil }
        XCTAssertEqual(b.here.ended?.why, .cantOpen)
        XCTAssertEqual(b.here.ended?.member, 1)

        // following again, then A leaves
        a.here.enter(.whiteboard(9001))
        await until("A back on the whiteboard") { b.here.here(on: .whiteboard(9001)) == [1] }
        b.here.toggleFollow(1)
        XCTAssertNil(b.here.ended)
        a.here.leave(.whiteboard(9001))
        await until("following ended when A left") { b.here.follow == nil }
        XCTAssertEqual(b.here.ended?.why, .left)
    }

    func testSomeoneTheTestServerPutsOnAPageShowsAndStays() async throws {
        let server = FakeServer(snapshot: SampleWorkspace.make(), requireSignIn: true)
        server.adminHTTP = true
        let url = try await start(server)
        defer { server.stop() }
        let a = await signedIn(server, url, member: 1)
        let port = URL(string: url)!.port!
        func admin(_ q: String) async throws {
            var req = URLRequest(url: URL(string: "http://127.0.0.1:\(port)/admin/\(q)")!)
            req.httpMethod = "POST"
            _ = try await URLSession.shared.data(for: req)
        }
        try await admin("here?member=3&kind=doc&id=401&x=200&y=120&say=Over%20here")
        await until("Sam is on the doc") { a.here.here(on: .doc(401)) == [3] }
        XCTAssertEqual(a.here.peers.first?.at, HerePoint(200, 120))
        XCTAssertEqual(a.here.peers.first?.say, "Over here")
        try await admin("here?member=3&leave=1")
        await until("Sam left") { a.here.peers.isEmpty }
    }
}
