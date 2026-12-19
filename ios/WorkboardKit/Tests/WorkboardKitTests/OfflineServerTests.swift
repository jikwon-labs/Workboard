import XCTest
@testable import WorkboardKit
import WorkboardFakeServer

/// The fake server going away at the same address (what the offline UI test uses).
@MainActor
final class OfflineServerTests: FakeServerTestCase {
    func testAnEditMadeWhileTheServerIsAwayGoesUpWhenItIsBack() async throws {
        let server = FakeServer(snapshot: SampleWorkspace.make())
        let url = "ws://127.0.0.1:\(try await server.start(port: 0))"
        defer { server.stop() }
        let c = SyncClient(storage: storage(), tokens: MemoryTokenStore())
        c.maxRetryDelay = 0.3
        c.setMe(1)
        c.setServer(url)
        await until("connected", timeout: 8) { c.state.isConnected && c.canEdit }
        server.goOffline(for: 30)
        await until("offline", timeout: 8) { if case .waiting = c.state { return true } else { return false } }
        try await Task.sleep(nanoseconds: 700_000_000)
        XCTAssertFalse(c.state.isConnected, "turned away while offline")
        c.edit { d, me in Edits.sendMessage(&d, channel: 302, text: "Written on the train", me: me, id: c.newId(), ts: nowTs()) }
        XCTAssertEqual(c.waitingCount, 1)
        server.goOnline()
        await until("sent and shown back", timeout: 8) { c.state.isConnected && c.waitingCount == 0 }
        XCTAssertTrue(server.current!.serialized().contains("Written on the train"))
    }

    /// iOS cuts the connection of an app that is away, often without
    /// either end noticing. Coming back, the quiet connection is asked
    /// and, with no answer, replaced at once: a message written meanwhile
    /// goes up without waiting for the pings to find out (75 seconds).
    func testComingBackToACutConnectionMakesANewOneAtOnce() async throws {
        let server = FakeServer(snapshot: SampleWorkspace.make())
        let url = "ws://127.0.0.1:\(try await server.start(port: 0))"
        defer { server.stop() }
        let c = SyncClient(storage: storage(), tokens: MemoryTokenStore())
        c.pushDelay = 0.05
        c.quietBeforeCheck = 0
        c.comebackAnswer = 0.3
        c.setMe(1)
        c.setServer(url)
        await until("connected", timeout: 8) { c.state.isConnected && c.canEdit }
        // the answers to what goes after the welcome are in
        await until("settled", timeout: 3) { c.scheduled != nil }
        try await Task.sleep(nanoseconds: 300_000_000)
        server.deafenConnections()
        c.edit { d, me in Edits.sendMessage(&d, channel: 302, text: "Written on coming back", me: me, id: c.newId(), ts: nowTs()) }
        c.cameBack()
        await until("on the server", timeout: 3) { c.state.isConnected && c.waitingCount == 0 }
        XCTAssertTrue(server.current!.serialized().contains("Written on coming back"))
        XCTAssertEqual(server.arrivals.filter { $0 == "hello" }.count, 2, "a new connection")
    }

    /// A connection that answers is kept: coming back costs one ping.
    func testComingBackToAWorkingConnectionKeepsIt() async throws {
        let server = FakeServer(snapshot: SampleWorkspace.make())
        let url = "ws://127.0.0.1:\(try await server.start(port: 0))"
        defer { server.stop() }
        let c = SyncClient(storage: storage(), tokens: MemoryTokenStore())
        c.quietBeforeCheck = 0
        c.comebackAnswer = 0.3
        c.setMe(1)
        c.setServer(url)
        await until("connected", timeout: 8) { c.state.isConnected && c.canEdit }
        c.cameBack()
        await until("asked", timeout: 3) { server.arrivals.contains("ping") }
        try await Task.sleep(nanoseconds: 700_000_000)
        XCTAssertTrue(c.state.isConnected)
        XCTAssertEqual(server.arrivals.filter { $0 == "hello" }.count, 1, "the same connection: \(server.arrivals)")
    }

    /// Waiting out a retry delay, coming back tries again right away.
    func testComingBackWhileWaitingToRetryTriesAtOnce() async throws {
        let server = FakeServer(snapshot: SampleWorkspace.make())
        let url = "ws://127.0.0.1:\(try await server.start(port: 0))"
        defer { server.stop() }
        let c = SyncClient(storage: storage(), tokens: MemoryTokenStore())
        c.setMe(1)
        c.setServer(url)
        await until("connected", timeout: 8) { c.state.isConnected && c.canEdit }
        server.goOffline(for: 60)
        await until("waiting a while", timeout: 12) {
            if case let .waiting(_, attempt) = c.state { return attempt >= 3 } else { return false }
        }
        server.goOnline()
        c.cameBack()
        await until("back without waiting 4 seconds", timeout: 1.5) { c.state.isConnected }
    }

    /// Requests made while reconnecting wait for the connection and go
    /// after the welcome, instead of being dropped while the screen says
    /// they went (wb-net client.rs, Msg::waits_for_connection).
    func testRequestsMadeWhileReconnectingGoWhenTheServerIsBack() async throws {
        let server = FakeServer(snapshot: SampleWorkspace.make())
        let url = "ws://127.0.0.1:\(try await server.start(port: 0))"
        defer { server.stop() }
        let c = SyncClient(storage: storage(), tokens: MemoryTokenStore())
        c.maxRetryDelay = 0.3
        c.setMe(1)
        c.setServer(url)
        await until("connected", timeout: 8) { c.state.isConnected && c.canEdit }
        XCTAssertTrue(c.addMcpKey(name: "laptop", write: false))
        await until("key made", timeout: 8) { c.mcpKeys?.count == 1 }
        let key = c.mcpKeys![0].id
        server.goOffline(for: 30)
        await until("offline", timeout: 8) { if case .waiting = c.state { return true } else { return false } }
        XCTAssertTrue(c.schedule(channel: 302, text: "good morning", at: nowTs() + 3600), "kept for the connection")
        XCTAssertEqual(c.scheduled?.count, 1)
        let id = c.scheduled![0].id
        XCTAssertTrue(c.unschedule(id))
        c.removeMcpKey(key)
        c.addHook(kind: "in", channel: 302, name: "CI")
        XCTAssertTrue(c.runCommand("deploy", text: "now", channel: 302))
        c.typingNow(channel: 302)
        server.goOnline()
        await until("all went", timeout: 8) { server.requestsTaken.count >= 6 }
        let after = Array(server.requestsTaken.dropFirst())
        XCTAssertEqual(after.count, 5, "\(after)")
        guard after.count == 5 else { return }
        if case .schedule = after[0] {} else { XCTFail("schedule first: \(after)") }
        XCTAssertEqual(after[1], .unschedule(id: id))
        XCTAssertEqual(after[2], .mcpKeyRemove(id: key))
        if case .hookAdd = after[3] {} else { XCTFail("then the webhook: \(after)") }
        XCTAssertEqual(after[4], .command(channel: 302, parent: nil, name: "deploy", text: "now"))
        await until("key gone on the server", timeout: 8) { c.mcpKeys?.isEmpty == true }
    }

    /// The server brings change times more than five minutes past its own
    /// clock down to that. From an iPhone whose clock is an hour fast every
    /// change came back earlier than made and "changes waiting" never went;
    /// with the server's clock known from its Date, it goes once the server
    /// has the change.
    func testAChangeFromAFastClockStopsWaitingOnceTheServerHasIt() async throws {
        let server = FakeServer(snapshot: SampleWorkspace.make())
        server.clockOffset = -3600
        let url = "ws://127.0.0.1:\(try await server.start(port: 0))"
        defer { server.stop() }
        let c = SyncClient(storage: storage(), tokens: MemoryTokenStore())
        c.pushDelay = 0.05
        c.setMe(1)
        c.setServer(url)
        await until("connected", timeout: 8) { c.state.isConnected && c.canEdit }
        let ahead = try XCTUnwrap(c.serverClockAhead)
        XCTAssertTrue((-3_602_000 ... -3_598_000).contains(ahead), "\(ahead)")
        c.edit { d, me in Edits.sendMessage(&d, channel: 302, text: "From a fast clock", me: me, id: c.newId(), ts: nowTs()) }
        XCTAssertEqual(c.waitingCount, 1)
        await until("shown back", timeout: 8) { c.waitingCount == 0 }
        XCTAssertTrue(server.current!.serialized().contains("From a fast clock"))
    }

    func testTheTimeAChangeShowsBackAtTheLeast() {
        let t: Int64 = 1_800_000_000_000
        XCTAssertEqual(SyncClient.shownBack(t, serverAhead: nil), t, "server clock not known: as made")
        XCTAssertEqual(SyncClient.shownBack(t, serverAhead: 0), t)
        XCTAssertEqual(SyncClient.shownBack(t, serverAhead: -60_000), t, "a minute fast is within what the server takes")
        XCTAssertEqual(SyncClient.shownBack(t, serverAhead: -3_600_000), t - 3_600_000 + SyncClient.futureSkewMs - 1000)
        XCTAssertEqual(SyncClient.httpDate("Thu, 10 Dec 2026 09:30:00 GMT"), ISO8601DateFormatter().date(from: "2026-12-10T09:30:00Z"))
        XCTAssertNil(SyncClient.httpDate("yesterday"))
    }

    /// After a reconnect the copy goes up before the requests that waited,
    /// as wb-net's client sends it: a conversation made offline is on the
    /// server before a message scheduled in it, which the server would
    /// otherwise turn down (and the message would be lost).
    func testTheCopyGoesUpBeforeRequestsThatWaited() async throws {
        let server = FakeServer(snapshot: SampleWorkspace.make())
        let url = "ws://127.0.0.1:\(try await server.start(port: 0))"
        defer { server.stop() }
        let c = SyncClient(storage: storage(), tokens: MemoryTokenStore())
        c.maxRetryDelay = 0.3
        c.setMe(1)
        c.setServer(url)
        await until("connected", timeout: 8) { c.state.isConnected && c.canEdit }
        server.goOffline(for: 30)
        await until("offline", timeout: 8) { if case .waiting = c.state { return true } else { return false } }
        let ch = c.newId()
        XCTAssertTrue(c.edit { d, me in Edits.createChannel(&d, name: "made-offline", isPrivate: true, me: me, id: ch, ts: nowTs()) })
        XCTAssertTrue(c.schedule(channel: ch, text: "tomorrow", at: nowTs() + 3600))
        server.goOnline()
        await until("the schedule went", timeout: 8) { server.requestsTaken.contains { if case .schedule = $0 { return true } else { return false } } }
        let log = server.arrivals
        let since = Array(log[(log.lastIndex(of: "hello") ?? 0)...])
        guard let push = since.firstIndex(of: "push"), let schedule = since.firstIndex(of: "schedule") else {
            return XCTFail("both went: \(since)")
        }
        XCTAssertLessThan(push, schedule, "the copy first: \(since)")
    }

    /// A request cut off on its way goes again when twice does no harm;
    /// otherwise the person is told it may not have reached the server.
    func testABrokenSendIsRepeatedOnlyWhenTwiceDoesNoHarm() {
        let c = SyncClient(storage: storage(), tokens: MemoryTokenStore())
        for m: ClientMessage in [.unschedule(id: 3), .hookRemove(token: "h"), .mcpKeyRemove(id: 5), .schedule(item: ["id": 1]),
                                 .callRecord(channel: 1, on: true)] {
            c.sendFailed(m)
            XCTAssertEqual(c.queued.first, m, "goes again first thing after reconnecting")
            XCTAssertNil(c.notice)
        }
        c.queued = []
        for m: ClientMessage in [.mcpKeyAdd(name: "k", write: false), .hookAdd(hook: [:]),
                                 .command(channel: 1, parent: nil, name: "x", text: ""), .restore(name: "b")] {
            c.notice = nil
            c.sendFailed(m)
            XCTAssertTrue(c.queued.isEmpty, "\(m) isn't sent twice by itself")
            XCTAssertEqual(c.notice, SyncClient.unsureSend)
        }
        c.notice = nil
        for m: ClientMessage in [.typing(channel: 1), .ping, .scheduledList, .push(data: [:]), .aiStop(id: 1)] {
            c.sendFailed(m)
            XCTAssertFalse(m.waitsForConnection)
        }
        XCTAssertTrue(c.queued.isEmpty)
        XCTAssertNil(c.notice, "what is only about the moment goes quietly")
        // while away, requests wait; ended on purpose, they're dropped
        XCTAssertTrue(c.request(.unschedule(id: 9)))
        XCTAssertFalse(c.request(.typing(channel: 1)))
        XCTAssertEqual(c.queued, [.unschedule(id: 9)])
        for i in 0..<40 { c.request(.unschedule(id: UInt64(100 + i))) }
        XCTAssertEqual(c.queued.count, 32, "a limit on what waits")
        XCTAssertEqual(c.queued.last, .unschedule(id: 139), "the newest kept")
        c.disconnect()
        XCTAssertTrue(c.queued.isEmpty)
    }
}
