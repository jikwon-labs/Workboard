import XCTest
@testable import WorkboardKit
import WorkboardFakeServer

/// The summary the app writes for its widgets (WidgetSnapshot.swift).
final class WidgetSnapshotTests: XCTestCase {
    let now = Date(timeIntervalSince1970: 1_765_180_800) // a fixed day
    var day: String { dayString(now) }
    func later(_ days: Int) -> String { dayString(now.addingTimeInterval(Double(days) * 86400)) }

    func snapshot(_ d: JSON) -> WidgetSnapshot {
        WidgetSnapshot.make(view: WorkspaceView(d), data: d, me: 1, workspace: "Acme", day: day, now: Int64(now.timeIntervalSince1970))
    }

    func testMyOpenTasksDueThisWeekOverdueFirst() {
        let s = snapshot(SampleWorkspace.make(now: now))
        // 202 two days late, 201 today, 204 in three days; not 203 (not mine)
        // nor 206 (complete)
        XCTAssertEqual(s.tasks.map(\.id), [202, 201, 204])
        XCTAssertEqual(s.today(day: day).map(\.id), [202, 201])
        XCTAssertEqual(s.overdue(day: day, now: "09:00"), 1)
        XCTAssertEqual(s.workspace, "Acme")
        XCTAssertTrue(s.signedIn)
    }

    func testTheWidgetWorksOutTodayWhenTheDayTurnsOver() {
        let s = snapshot(SampleWorkspace.make(now: now))
        // three days on, without the app running: everything is due by then
        XCTAssertEqual(s.today(day: later(3)).map(\.id), [202, 201, 204])
        XCTAssertEqual(s.overdue(day: later(3), now: "09:00"), 2)
    }

    func testATimeTodayIsOverdueOnceItPasses() {
        let t = WidgetSnapshot.Item(id: 1, name: "Standup notes", due: day, time: "14:30")
        XCTAssertFalse(t.isOverdue(day: day, now: "14:29"))
        XCTAssertTrue(t.isOverdue(day: day, now: "14:30"))
        XCTAssertFalse(WidgetSnapshot.Item(id: 2, name: "x", due: day).isOverdue(day: day, now: "23:59"), "no time: due all day")
    }

    func testTasksBeyondAWeekAndUndatedAreLeftOut() {
        var d = SampleWorkspace.make(now: now)
        var tasks = d["tasks"]!.array!
        tasks[0]["due"] = .string(later(8))
        tasks[3]["due"] = .null
        d["tasks"] = .array(tasks)
        let ids = snapshot(d).tasks.map(\.id)
        XCTAssertFalse(ids.contains(tasks[0]["id"]!.uint!))
        XCTAssertFalse(ids.contains(tasks[3]["id"]!.uint!))
    }

    func testUnreadIsTheIconsNumberAndConversationsAreNamed() {
        var d = SampleWorkspace.make(now: now)
        let before = snapshot(d).unread
        // Alex's message comes in (sendMessage would also mark it read)
        _ = d.updateItem(at: "channels", id: 303) { c in
            c["messages"] = .array((c["messages"]?.array ?? []) + [["id": 900, "author": 2, "text": "are you there?", "ts": .int(Int64(now.timeIntervalSince1970))]])
        }
        let s = snapshot(d)
        XCTAssertEqual(s.unread, before + 1, "a direct message counts, as on the icon")
        XCTAssertEqual(s.unread, Notify.badge(d, view: WorkspaceView(d), me: 1, now: Int64(now.timeIntervalSince1970)))
        XCTAssertTrue(s.conversations.contains { $0.id == 301 && $0.name == "# general" })
        XCTAssertTrue(s.conversations.contains { $0.id == 303 && !$0.name.hasPrefix("#") }, "a direct message by the person's name")
    }

    func testItGoesThroughTheSharedFolder() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("widget-\(UUID())")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        XCTAssertNil(WidgetSnapshot.read(from: dir))
        let s = snapshot(SampleWorkspace.make(now: now))
        try s.write(to: dir)
        XCTAssertEqual(WidgetSnapshot.read(from: dir), s)
        XCTAssertFalse(WidgetSnapshot.empty.signedIn)
    }
    func testTheWeekListsOverdueThenEachDay() {
        let d = "2026-12-10"
        let s = WidgetSnapshot(workspace: "Acme", tasks: [
            .init(id: 1, name: "late", due: "2026-12-08"),
            .init(id: 2, name: "today", due: d, time: "09:00"),
            .init(id: 3, name: "today too", due: d),
            .init(id: 4, name: "Saturday", due: "2026-12-12"),
            .init(id: 5, name: "next Thursday", due: "2026-12-17"),
        ], unread: 0, conversations: [])
        let w = s.week(day: d)
        XCTAssertEqual(w.map(\.day), [nil, d, "2026-12-12"], "a week is today and six days on")
        XCTAssertEqual(w.map { $0.items.map(\.id) }, [[1], [2, 3], [4]])
        XCTAssertEqual(WidgetSnapshot.empty.week(day: d), [])
    }

    /// The Mac app writes the file from Rust (src/app/widget_feed.rs,
    /// whose test checks it writes exactly this): the widgets read it.
    func testItReadsWhatTheMacAppWrites() throws {
        let json = ##"{"conversations":[{"id":301,"name":"# general"}],"signedIn":true,"tasks":[{"due":"2026-12-08","id":202,"name":"Late","time":"14:30"},{"due":"2026-12-10","id":201,"name":"Today"}],"unread":2,"workspace":"Acme"}"##
        let s = try JSONDecoder().decode(WidgetSnapshot.self, from: Data(json.utf8))
        XCTAssertEqual(s, WidgetSnapshot(
            workspace: "Acme",
            tasks: [.init(id: 202, name: "Late", due: "2026-12-08", time: "14:30"), .init(id: 201, name: "Today", due: "2026-12-10")],
            unread: 2,
            conversations: [.init(id: 301, name: "# general")]
        ))
        let e = JSONEncoder()
        e.outputFormatting = .sortedKeys
        XCTAssertEqual(String(decoding: try e.encode(s), as: UTF8.self), json, "and writes it the same way")
    }

    func testMacTime() {
        XCTAssertEqual(DayFormat.macTime("14:30"), "2:30 PM")
        XCTAssertEqual(DayFormat.macTime("00:05"), "12:05 AM")
        XCTAssertEqual(Edits.macTime("12:00"), "12:00 PM")
    }
}
