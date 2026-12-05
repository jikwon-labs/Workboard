import XCTest
@testable import WorkboardKit
import WorkboardFakeServer

/// Recording a huddle into AI meeting notes, as the Mac does
/// (huddle_record in src/app/huddle.rs, server/src/notes.rs).
final class HuddleRecordStateTests: XCTestCase {
    func testTheRecordButtonFollowsTheServersRecorder() {
        var r = RecordState()
        XCTAssertFalse(r.shows, "the server never offered it")
        r = RecordState(canRecord: true)
        XCTAssertTrue(r.shows)
        XCTAssertFalse(r.isOn)
        let t0 = Date(timeIntervalSince1970: 1000)
        r.press(true, now: t0)
        XCTAssertTrue(r.isOn, "pressed: on at once")
        r.tick(now: t0.addingTimeInterval(5))
        XCTAssertTrue(r.isOn)
        r.heard(identities: ["1", "wb-recorder"])
        XCTAssertTrue(r.recording)
        XCTAssertNil(r.want, "the recorder came")
        r.press(false, now: t0.addingTimeInterval(20))
        XCTAssertFalse(r.isOn)
        r.tick(now: t0.addingTimeInterval(36))
        XCTAssertTrue(r.isOn, "the recorder never went: shows as it is again")
        r.heard(identities: ["1"])
        XCTAssertFalse(r.isOn)
        // anyone in a recorded huddle may stop it, even where the server doesn't offer Record
        var other = RecordState(canRecord: false)
        other.heard(identities: ["2", HuddleRecord.recorderIdentity])
        XCTAssertTrue(other.shows)
    }

    func testWritingNotesIsAmongTheLastMessages() {
        var d = SampleWorkspace.make()
        XCTAssertFalse(HuddleRecord.writingNotes(d, channel: 301))
        d.updateItem(at: "channels", id: 301) { c in
            var msgs = c["messages"]?.array ?? []
            msgs[0]["event"] = "writing_notes"
            c["messages"] = .array(msgs)
        }
        XCTAssertTrue(HuddleRecord.writingNotes(d, channel: 301))
        d.updateItem(at: "channels", id: 301) { c in
            var msgs = c["messages"]?.array ?? []
            for i in 0..<60 { msgs.append(Edits.message(id: UInt64(9000 + i), author: 2, text: "x", ts: 1)) }
            c["messages"] = .array(msgs)
        }
        XCTAssertFalse(HuddleRecord.writingNotes(d, channel: 301), "only the last 50 count")
        XCTAssertEqual(HuddleRecord.lang(["ko-KR", "en"]), "ko")
        XCTAssertEqual(HuddleRecord.lang(["en-US"]), "en")
        XCTAssertEqual(HuddleRecord.lang([]), "en")
    }

    func testCallRecordAndTheTokensRecordAreTheMacsShape() throws {
        XCTAssertEqual(ClientMessage.callRecord(channel: 301, on: true, lang: "ko").json, ["type": "call_record", "channel": 301, "on": true, "lang": "ko"])
        let m = try XCTUnwrap(ServerMessage(text: #"{"type":"call_token","channel":301,"url":"ws://x","token":"t","record":true}"#))
        guard case let .callToken(ch, _, _, record) = m else { return XCTFail("\(m)") }
        XCTAssertEqual(ch, 301)
        XCTAssertTrue(record)
    }
}

@MainActor
final class HuddleRecordTests: FakeServerTestCase {
    func testStopRecordingBringsTheMeetingNotesDoc() async throws {
        let server = FakeServer(snapshot: SampleWorkspace.make(), livekit: .dev)
        server.recordsHuddles = true
        server.notesDelay = 0.3
        let port = try await server.start(port: 0)
        defer { server.stop() }
        let c = SyncClient(storage: storage(), tokens: MemoryTokenStore())
        c.setMe(1)
        c.setServer("ws://127.0.0.1:\(port)")
        await until("connected") { c.state.isConnected && c.data != nil }
        let grant = try await c.requestCall(channel: 301)
        XCTAssertTrue(grant.record, "the server can record it")

        XCTAssertTrue(c.recordHuddle(channel: 301, on: true, lang: "en"))
        XCTAssertTrue(c.recordHuddle(channel: 301, on: false, lang: "en"))
        await until("writing") { HuddleRecord.writingNotes(c.data, channel: 301) }
        await until("the notes") {
            !HuddleRecord.writingNotes(c.data, channel: 301) && c.view.docs.contains { $0.title.hasPrefix("Meeting notes: #general, ") }
        }
        let doc = try XCTUnwrap(c.view.docs.first { $0.title.hasPrefix("Meeting notes: ") })
        let last = try XCTUnwrap(c.view.channels.first { $0.id == 301 }?.messages.last)
        XCTAssertTrue(last.text.hasPrefix("Meeting notes: [\(doc.title)](workboard://doc/\(doc.id))"), last.text)
        XCTAssertTrue(last.workboardBot)
        XCTAssertNil(c.notice)
    }

    func testAServerThatCantRecordSaysWhy() async throws {
        let server = FakeServer(snapshot: SampleWorkspace.make(), livekit: .dev)
        let port = try await server.start(port: 0)
        defer { server.stop() }
        let c = SyncClient(storage: storage(), tokens: MemoryTokenStore())
        c.setMe(1)
        c.setServer("ws://127.0.0.1:\(port)")
        await until("connected") { c.state.isConnected }
        let grant = try await c.requestCall(channel: 301)
        XCTAssertFalse(grant.record)
        c.recordHuddle(channel: 301, on: true, lang: "en")
        await until("turned down") { c.notice != nil }
        XCTAssertTrue(c.state.isConnected, "the call goes on")
    }
}
