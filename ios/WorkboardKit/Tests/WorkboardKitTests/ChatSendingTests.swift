import XCTest
@testable import WorkboardKit
import WorkboardFakeServer

/// Forwarding, "Also send to the channel" and scheduled messages, as the
/// Mac app does them.
final class ChatSendingTests: XCTestCase {
    func channel(_ d: JSON, _ id: UInt64) -> ChannelView { WorkspaceView(d).channels.first { $0.id == id }! }

    func testForwardCarriesTheOriginalAndAForwardedForwardCarriesTheFirst() {
        var d = SampleWorkspace.make()
        Edits.sendMessage(&d, channel: 301, text: "the numbers are in", me: 2, id: 900, ts: 10)
        XCTAssertTrue(Edits.forward(&d, from: 301, message: 900, to: 302, note: " FYI @Alex Kim ", me: 1, id: 901, ts: 11))
        let f = channel(d, 302).messages.last!
        XCTAssertEqual(f.text, "FYI @Alex Kim")
        XCTAssertEqual(f.forwarded?.text, "the numbers are in")
        XCTAssertEqual(f.forwarded?.author, 2)
        XCTAssertEqual(f.forwarded?.channel, 301)
        XCTAssertTrue(Edits.forward(&d, from: 302, message: 901, to: 303, note: "", me: 1, id: 902, ts: 12))
        XCTAssertEqual(channel(d, 303).messages.last?.forwarded?.message, 900, "the first message, not the forward")
    }

    func testAReplyAlsoInTheChannelIsMarkedAndNotToldTwice() {
        var d = SampleWorkspace.make()
        Edits.sendMessage(&d, channel: 301, text: "plan", me: 2, id: 900, ts: 10)
        Edits.sendReply(&d, channel: 301, to: 900, text: "@Alex Kim done", me: 1, id: 901, ts: 11)
        XCTAssertTrue(Edits.copyReplyToChannel(&d, channel: 301, thread: 900, reply: 901, me: 1, id: 902))
        let copy = channel(d, 301).messages.last!
        XCTAssertEqual(copy.text, "@Alex Kim done")
        XCTAssertEqual(copy.threadOf, 900)
        XCTAssertFalse(Edits.copyReplyToChannel(&d, channel: 301, thread: 900, reply: 901, me: 2, id: 903), "only my own reply")
        let inbox = Inbox.items(d, me: 2).filter { $0.text == "@Alex Kim done" }
        XCTAssertEqual(inbox.count, 1, "the reply, not its copy")
    }

    func raw(_ d: JSON, _ ch: UInt64, _ id: UInt64) -> JSON? {
        (d["channels"]?.array ?? []).first { $0["id"]?.uint == ch }.flatMap { c in
            (c["messages"]?.array ?? []).flatMap { [$0] + ($0["replies"]?.array ?? []) }.first { $0["id"]?.uint == id }
        }
    }

    /// The channel's copy records the reply it copies, and editing or
    /// deleting either one changes both (src/app/chat.rs reply_twin).
    func testAReplyAndItsChannelCopyChangeTogether() {
        var d = SampleWorkspace.make()
        Edits.sendMessage(&d, channel: 301, text: "plan", me: 2, id: 900, ts: 10)
        Edits.sendReply(&d, channel: 301, to: 900, text: "done", me: 1, id: 901, ts: 11)
        Edits.copyReplyToChannel(&d, channel: 301, thread: 900, reply: 901, me: 1, id: 902)
        XCTAssertEqual(raw(d, 301, 902)?["copy_of"]?.uint, 901)
        // the reply edited: the copy says the same (and keeps copy_of)
        XCTAssertTrue(Edits.editMessage(&d, channel: 301, message: 901, text: "done now", me: 1, ts: 20))
        XCTAssertEqual(raw(d, 301, 902)?["text"]?.string, "done now")
        XCTAssertEqual(raw(d, 301, 902)?["edited"]?.int, 20)
        XCTAssertEqual(raw(d, 301, 902)?["copy_of"]?.uint, 901)
        // the copy edited: the reply says the same
        XCTAssertTrue(Edits.editMessage(&d, channel: 301, message: 902, text: "all done", me: 1, ts: 21))
        XCTAssertEqual(raw(d, 301, 901)?["text"]?.string, "all done")
        // and it survives a trip through the text the server sends
        d = try! JSON(parsing: d.serialized())
        XCTAssertEqual(raw(d, 301, 902)?["copy_of"]?.uint, 901)
        // someone else's edit changes neither
        XCTAssertFalse(Edits.editMessage(&d, channel: 301, message: 901, text: "mine", me: 2, ts: 22))
        XCTAssertEqual(raw(d, 301, 902)?["text"]?.string, "all done")
        // the reply deleted: the copy goes too
        XCTAssertTrue(Edits.deleteMessage(&d, channel: 301, message: 901, me: 1))
        XCTAssertNil(raw(d, 301, 901))
        XCTAssertNil(raw(d, 301, 902))
        XCTAssertNotNil(raw(d, 301, 900), "the thread stays")
    }

    /// Copies from before copy_of (older iPhone apps) are found by author,
    /// time and text; another reply that says the same isn't touched.
    func testAnOldChannelCopyIsFoundByAuthorTimeAndText() {
        var d = SampleWorkspace.make()
        Edits.sendMessage(&d, channel: 301, text: "plan", me: 2, id: 900, ts: 10)
        Edits.sendReply(&d, channel: 301, to: 900, text: "ok", me: 1, id: 901, ts: 11)
        Edits.sendReply(&d, channel: 301, to: 900, text: "ok", me: 1, id: 903, ts: 12)
        Edits.copyReplyToChannel(&d, channel: 301, thread: 900, reply: 901, me: 1, id: 902)
        d.updateItem(at: "channels", id: 301) { c in
            c.updateItem(at: "messages", id: 902) { $0["copy_of"] = nil }
        }
        XCTAssertNil(raw(d, 301, 902)?["copy_of"]?.uint)
        // deleting the copy takes its reply, not the other "ok"
        XCTAssertTrue(Edits.deleteMessage(&d, channel: 301, message: 902, me: 1))
        XCTAssertNil(raw(d, 301, 901))
        XCTAssertEqual(raw(d, 301, 903)?["text"]?.string, "ok")
        // a reply with no copy deletes alone
        XCTAssertTrue(Edits.deleteMessage(&d, channel: 301, message: 903, me: 1))
        XCTAssertNotNil(raw(d, 301, 900))
    }

    /// Send now of a scheduled reply whose thread was deleted posts it in
    /// the conversation, as the Mac app and the server do.
    func testAScheduledReplyWhoseThreadIsGonePostsInTheConversation() {
        var d = SampleWorkspace.make()
        let reply = ScheduledItem(id: 960, channel: 301, parent: 12345, text: "late answer", at: 99)
        XCTAssertTrue(Edits.postScheduled(&d, reply, me: 1, ts: 100))
        XCTAssertEqual(channel(d, 301).messages.last?.id, 960)
        XCTAssertEqual(channel(d, 301).messages.last?.text, "late answer")
        XCTAssertFalse(Edits.postScheduled(&d, ScheduledItem(id: 961, channel: 999, parent: 1, text: "x", at: 99), me: 1, ts: 100))
    }

    func testScheduledItemsPostAndTravel() {
        var d = SampleWorkspace.make()
        let item = ScheduledItem(id: 950, channel: 301, text: "good morning", at: 99, mentions: [2])
        XCTAssertEqual(ScheduledItem(item.json), item)
        XCTAssertEqual(ClientMessage(text: ClientMessage.schedule(item: item.json).text), .schedule(item: item.json))
        XCTAssertEqual(ClientMessage(text: ClientMessage.unschedule(id: 950).text), .unschedule(id: 950))
        XCTAssertEqual(ClientMessage(text: ClientMessage.scheduledList.text), .scheduledList)
        XCTAssertEqual(ServerMessage(text: ServerMessage.scheduled([item.json]).text), .scheduled([item.json]))
        XCTAssertEqual(ClientMessage.schedule(item: item.json).json,
                       ["type": "schedule", "item": ["id": 950, "channel": 301, "text": "good morning", "at": 99, "mentions": [2]]])
        Edits.postScheduled(&d, item, me: 1, ts: 100)
        let m = channel(d, 301).messages.last!
        XCTAssertEqual(m.id, 950)
        XCTAssertEqual(m.text, "good morning")
        let reply = ScheduledItem(id: 951, channel: 301, parent: 950, text: "and you", at: 99)
        Edits.postScheduled(&d, reply, me: 2, ts: 101)
        XCTAssertEqual(channel(d, 301).messages.last?.replies.last?.text, "and you")
    }

    func testTheClockOffersAnHourTomorrowAndMonday() {
        var cal = Calendar(identifier: .gregorian)
        cal.timeZone = TimeZone(identifier: "Asia/Seoul")!
        // Wednesday 2026-11-18 15:00 in Seoul
        let wed = cal.date(from: DateComponents(year: 2026, month: 11, day: 18, hour: 15))!
        let c = ScheduleTimes.choices(now: wed, calendar: cal)
        XCTAssertEqual(c.map(\.0), ["In 1 hour", "Tomorrow at 9:00 AM", "Monday at 9:00 AM"])
        XCTAssertEqual(c[0].1, Int64(wed.timeIntervalSince1970) + 3600)
        let mon = Date(timeIntervalSince1970: TimeInterval(c[2].1))
        XCTAssertEqual(cal.component(.weekday, from: mon), 2)
        XCTAssertEqual(cal.component(.day, from: mon), 23)
        XCTAssertEqual(cal.component(.hour, from: mon), 9)
    }
}

final class AlbumRowsTests: XCTestCase {
    func testAnAlbumNeverLeavesOnePictureAloneOnARow() {
        XCTAssertEqual(albumRows(0), [])
        XCTAssertEqual(albumRows(1), [1])
        XCTAssertEqual(albumRows(2), [2])
        XCTAssertEqual(albumRows(3), [3])
        XCTAssertEqual(albumRows(4), [2, 2])
        XCTAssertEqual(albumRows(5), [3, 2])
        XCTAssertEqual(albumRows(7), [3, 2, 2])
        XCTAssertEqual(albumRows(10), [3, 3, 2, 2])
        for n in 2...30 {
            let rows = albumRows(n)
            XCTAssertEqual(rows.reduce(0, +), n)
            XCTAssertTrue(rows.allSatisfy { $0 == 2 || $0 == 3 }, "\(n): \(rows)")
        }
    }
}
