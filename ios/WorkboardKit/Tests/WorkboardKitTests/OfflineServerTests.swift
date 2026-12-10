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
