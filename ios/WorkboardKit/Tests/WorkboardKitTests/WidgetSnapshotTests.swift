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
}
