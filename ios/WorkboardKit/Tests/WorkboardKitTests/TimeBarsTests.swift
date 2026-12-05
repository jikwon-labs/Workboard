import XCTest
@testable import WorkboardKit
import WorkboardFakeServer

// The Gantt and Timeline rules against the Mac's own tests
// (src/app/timeline.rs, src/app/ui_tests/views.rs gantt_bar_ends_resize...).

final class TimeBarsTests: XCTestCase {
    /// 2026-03-02 (a Monday) moved by `n` days, as the Mac tests' d(n).
    func d(_ n: Int) -> String { Days.add("2026-03-02", n) }

    func testDaysAddAndCount() {
        XCTAssertEqual(Days.add("2026-02-27", 2), "2026-03-01")
        XCTAssertEqual(Days.add("2026-03-01", -1), "2026-02-28")
        XCTAssertEqual(Days.between("2026-03-02", "2026-03-09"), 7)
        XCTAssertEqual(Days.between("2026-03-09", "2026-03-02"), -7)
        XCTAssertEqual(Days.fromMonday("2026-03-02"), 0)
        XCTAssertEqual(Days.fromMonday("2026-03-08"), 6, "Sunday")
        // across a daylight saving change (Europe and America move in March)
        XCTAssertEqual(Days.add("2026-03-28", 2), "2026-03-30")
        XCTAssertEqual(Days.between("2026-03-07", "2026-03-09"), 2)
    }

    func testBarRangeCoversStartToDueOrOneDay() {
        XCTAssertTrue(TimeBars.range(start: d(0), due: d(3))! == (d(0), d(3)))
        XCTAssertTrue(TimeBars.range(start: nil, due: d(3))! == (d(3), d(3)))
        XCTAssertTrue(TimeBars.range(start: d(1), due: nil)! == (d(1), d(1)))
        // a start after the due date still draws forwards
        XCTAssertTrue(TimeBars.range(start: d(5), due: d(2))! == (d(2), d(5)))
        XCTAssertNil(TimeBars.range(start: nil, due: nil))
    }

    func testPackRowsSharesRowsOnlyWithoutOverlap() {
        XCTAssertEqual(TimeBars.packRows([]).count, 0)
        // 0-2 and 3-4 fit one row; 1-5 overlaps both
        var p = TimeBars.packRows([(d(0), d(2)), (d(1), d(5)), (d(3), d(4))])
        XCTAssertEqual(p.rows, [0, 1, 0])
        XCTAssertEqual(p.count, 2)
        // a bar ending on the day another starts shares that day: new row
        p = TimeBars.packRows([(d(0), d(2)), (d(2), d(2))])
        XCTAssertEqual(p.rows, [0, 1])
        // the order given doesn't matter, rows follow first days
        p = TimeBars.packRows([(d(6), d(7)), (d(0), d(1)), (d(3), d(4))])
        XCTAssertEqual(p.rows, [0, 0, 0])
        XCTAssertEqual(p.count, 1)
    }

    func testTheScaleStartsOnAMondayBeforeToday() {
        let s = TimeBars.Scale(zoom: .day, today: d(2))
        XCTAssertEqual(s.start, d(-14), "two weeks before this week's Monday")
        XCTAssertEqual(s.days, 70)
        XCTAssertEqual(s.x(of: d(0)), 14 * 30)
        XCTAssertEqual(s.day(at: 14 * 30 + 29), d(0))
        XCTAssertEqual(s.day(at: 14 * 30 + 30), d(1))
        XCTAssertEqual(s.todayOffset(d(2), viewWidth: 100), 16 * 30 - 30)
        XCTAssertTrue(s.ticks(d(7)))
        XCTAssertFalse(s.ticks(d(8)))
        let m = TimeBars.Scale(zoom: .month, today: d(2))
        XCTAssertEqual(m.start, d(-120))
        XCTAssertTrue(m.ticks("2026-04-01"))
        XCTAssertEqual(TimeBars.Zoom.day.out, .week)
        XCTAssertNil(TimeBars.Zoom.month.out)
        XCTAssertEqual(TimeBars.Zoom.month.in, .week)
    }

    func testANameBesideANarrowBarCountsAsTaken() {
        // Day scale: 30 points a day
        let s = TimeBars.Scale(zoom: .day, today: d(0))
        // a three-day bar (88 points) holds its name: it reaches its due date
        XCTAssertEqual(s.reach((d(0), d(2)), nameWidth: 300), d(2))
        // a one-day bar writes a 100-point name to its right: 5 + 100 + 6
        // points cover 4 more day columns
        XCTAssertEqual(s.reach((d(0), d(0)), nameWidth: 100), d(4))
        // at the Month scale (4 points a day) the same name covers 28 days
        XCTAssertEqual(TimeBars.Scale(zoom: .month, today: d(0)).reach((d(0), d(0)), nameWidth: 100), d(28))
    }

    func testAnEndCantBePulledPastTheOtherEnd() {
        let r = (d(0), d(3))
        XCTAssertTrue(TimeBars.dragged(r, part: .move, days: 2) == (d(2), d(5)))
        XCTAssertTrue(TimeBars.dragged(r, part: .start, days: -2) == (d(-2), d(3)))
        XCTAssertTrue(TimeBars.dragged(r, part: .start, days: 9) == (d(3), d(3)), "start stops at the end")
        XCTAssertTrue(TimeBars.dragged(r, part: .end, days: 2) == (d(0), d(5)))
        XCTAssertTrue(TimeBars.dragged(r, part: .end, days: -9) == (d(0), d(0)), "end stops at the start")
    }

    // MARK: edits

    func sample() -> JSON {
        var data = SampleWorkspace.make()
        Edits.setDue(&data, task: 204, to: d(3), me: 1, ts: 1)
        Edits.setStart(&data, task: 204, to: d(1), me: 1, ts: 1)
        return data
    }

    func testDraggingAnEndChangesOneDate() {
        var data = sample()
        // the right end two days on: start stays, due moves
        XCTAssertTrue(Edits.dragBar(&data, task: 204, part: .end, days: 2, me: 1, ts: 2))
        XCTAssertEqual(task(data, 204)["start"], .string(d(1)))
        XCTAssertEqual(task(data, 204)["due"], .string(d(5)))
        // the left end a day back
        XCTAssertTrue(Edits.dragBar(&data, task: 204, part: .start, days: -1, me: 1, ts: 3))
        XCTAssertEqual(task(data, 204)["start"], .string(d(0)))
        XCTAssertEqual(task(data, 204)["due"], .string(d(5)))
        // the whole bar three days back
        XCTAssertTrue(Edits.dragBar(&data, task: 204, part: .move, days: -3, me: 1, ts: 4))
        XCTAssertEqual(task(data, 204)["start"], .string(d(-3)))
        XCTAssertEqual(task(data, 204)["due"], .string(d(2)))
        XCTAssertEqual(task(data, 204)["mac_only_task_field"], ["kept": true], "fields the iPhone doesn't know stay")
        // nothing moves for no whole day
        XCTAssertFalse(Edits.dragBar(&data, task: 204, part: .end, days: 0, me: 1, ts: 5))
    }

    func testPullingTheStartOfADueOnlyTaskGivesItAStart() {
        var data = SampleWorkspace.make()
        let due = task(data, 203)["due"]!.string!
        XCTAssertTrue(task(data, 203)["start"]!.isNull)
        // a one-day bar: its start can only go back
        XCTAssertFalse(Edits.dragBar(&data, task: 203, part: .start, days: 2, me: 1, ts: 2))
        XCTAssertTrue(Edits.dragBar(&data, task: 203, part: .start, days: -2, me: 1, ts: 2))
        XCTAssertEqual(task(data, 203)["start"], .string(Days.add(due, -2)))
        XCTAssertEqual(task(data, 203)["due"], .string(due))
        let lines = task(data, 203)["activity"]!.array!.compactMap { $0["text"]?.string }
        XCTAssertTrue(lines.contains { $0.hasPrefix("changed start date to ") }, "logged as on the Mac: \(lines)")
    }

    func testAnEmptyRowSchedulesOneDayOrSeveral() {
        var data = SampleWorkspace.make()
        // one day: the due date only
        XCTAssertTrue(Edits.schedule(&data, task: 205, from: d(4), to: d(4), me: 1, ts: 2))
        XCTAssertTrue(task(data, 205)["start"]!.isNull)
        XCTAssertEqual(task(data, 205)["due"], .string(d(4)))
        // dragged backwards across days: start and due in order
        var other = SampleWorkspace.make()
        XCTAssertTrue(Edits.schedule(&other, task: 205, from: d(6), to: d(2), me: 1, ts: 2))
        XCTAssertEqual(task(other, 205)["start"], .string(d(2)))
        XCTAssertEqual(task(other, 205)["due"], .string(d(6)))
    }

    func testDraggingAcrossAnEmptyRowOutlinesTheDaysAndSetsBoth() {
        // gantt_view: the outline covers min(from, at)..max(from, at)
        XCTAssertTrue(TimeBars.ghost(from: d(5), at: d(2)) == (d(2), d(5)))
        XCTAssertTrue(TimeBars.ghost(from: d(2), at: d(2)) == (d(2), d(2)))
        // on release: start = a0 when a0 < a1, due = a1
        var data = SampleWorkspace.make()
        let (a0, a1) = TimeBars.ghost(from: d(3), at: d(1))
        XCTAssertTrue(Edits.schedule(&data, task: 205, from: a0, to: a1, me: 1, ts: 2))
        XCTAssertEqual(task(data, 205)["start"], .string(d(1)))
        XCTAssertEqual(task(data, 205)["due"], .string(d(3)))
        let lines = task(data, 205)["activity"]!.array!.compactMap { $0["text"]?.string }
        XCTAssertTrue(lines.contains { $0.hasPrefix("changed start date to ") } && lines.contains { $0.hasPrefix("changed due date to ") }, "\(lines)")
    }

    /// The Table, Gantt and Timeline take the tasks the Mac's filtered()
    /// gives: top level, closed ones only with Show closed on.
    func testTheViewsHideClosedTasksUnlessShowClosed() {
        let v = WorkspaceView(SampleWorkspace.make())
        var p = ListPrefs()
        XCTAssertFalse(p.showClosed, "off by default, as prefs.show_closed")
        XCTAssertEqual(TaskList.shown(v, list: 120, prefs: p, me: 1, at: ListMoment()).map(\.id), [205])
        p.showClosed = true
        XCTAssertEqual(Set(TaskList.shown(v, list: 120, prefs: p, me: 1, at: ListMoment()).map(\.id)), [205, 206])
    }

    func testGanttExportsTheViewsTasksInTheMacsCsv() {
        var data = SampleWorkspace.make()
        Edits.rename(&data, task: 205, to: "Dark \"mode\", settings", ts: 2)
        let v = WorkspaceView(data)
        let shown = TaskList.shown(v, list: 120, prefs: ListPrefs(), me: 1, at: ListMoment())
        let csv = Csv.text(shown, view: v)
        XCTAssertEqual(csv, "name,status,priority,due,assignee,list\n\"Dark \"\"mode\"\", settings\",\"to do\",\"Low\",\"\",\"\",\"Backlog\"\n")
        XCTAssertEqual(Csv.fileName(today: "2026-12-05"), "tasks-2026-12-05.csv")
    }

    // MARK: lanes

    /// (lane id, task ids) for the sample's tasks with these changes.
    func lanes(_ data: JSON, by: LaneBy, list: UInt64? = nil) -> [(String, [UInt64])] {
        let v = WorkspaceView(data)
        let tasks = list.map { v.tasks(inList: $0) } ?? v.tasks
        return v.timelineLanes(tasks, by: by).map { ($0.id, $0.bars.map(\.task)) }
    }

    func testLanesByAssigneeRepeatSharedTasksAndKeepUnassigned() {
        let data = SampleWorkspace.make()
        let l = lanes(data, by: .assignee)
        // Sam has no dated task: no lane; Unassigned is there though empty
        XCTAssertEqual(l.map(\.0), ["a:1", "a:2", "a:none"])
        XCTAssertTrue(l[0].1.contains(202) && l[1].1.contains(202), "a shared task is in both lanes")
        XCTAssertEqual(l[2].1, [], "205 has no dates")
        let lane = WorkspaceView(data).timelineLanes([], by: .assignee)
        XCTAssertEqual(lane.map(\.id), ["a:none"])
        XCTAssertEqual(lane[0].rows, 1, "an empty lane keeps one row")
    }

    func testLanesByStatusPriorityAndList() {
        let data = SampleWorkspace.make()
        // statuses in the space's order, closed last, empty ones left out
        XCTAssertEqual(lanes(data, by: .status).map(\.0), ["s:to do", "s:in progress", "s:review", "s:complete"])
        XCTAssertEqual(lanes(data, by: .status, list: 112).map(\.0), ["s:to do", "s:review"])
        // Urgent, High, Normal, Low, then no priority
        XCTAssertEqual(lanes(data, by: .priority).map(\.0), ["p:1", "p:2", "p:0"])
        let lists = lanes(data, by: .list)
        XCTAssertEqual(lists.map(\.0), ["l:111", "l:112", "l:120"])
        XCTAssertEqual(lists.flatMap(\.1).count, 5, "every dated task in exactly one list lane")
    }

    func testBarsNextToEachOtherSplitRowsWhenANameWouldOverlap() {
        var data = SampleWorkspace.make()
        Edits.setDue(&data, task: 201, to: d(0), me: 1, ts: 1)
        Edits.setDue(&data, task: 204, to: d(1), me: 1, ts: 1)
        let v = WorkspaceView(data)
        let mine = v.tasks.filter { $0.id == 201 || $0.id == 204 }
        // by dates alone the two one-day bars share a row
        var lane = v.timelineLanes(mine, by: .assignee)[0]
        XCTAssertEqual(lane.bars[0].row, lane.bars[1].row)
        // with the first bar's name written beside it, they don't
        let s = TimeBars.Scale(zoom: .day, today: d(0))
        lane = v.timelineLanes(mine, by: .assignee) { _, r in s.reach(r, nameWidth: 100) }[0]
        XCTAssertNotEqual(lane.bars[0].row, lane.bars[1].row)
        XCTAssertEqual(lane.rows, 2)
    }

    func testLaneNamesAreInCapitalsWithTheMacsColours() {
        var data = SampleWorkspace.make()
        // a list colour as the Mac's List menu > Color saves it
        data.updateItem(at: "spaces", id: 100) { s in
            var lists = s["lists"]!.array!
            lists[0]["color"] = [16, 144, 224]
            s["lists"] = .array(lists)
        }
        let v = WorkspaceView(data)
        let ko = ["UNASSIGNED": "담당자 없음", "to do": "할 일", "Urgent": "긴급"]
        let tr = { (s: String) in ko[s] ?? s }
        let byA = v.timelineLanes(v.tasks, by: .assignee)
        XCTAssertEqual(byA.map { v.laneLabel($0) }, ["JAMIE PARK", "ALEX KIM", "UNASSIGNED"])
        XCTAssertEqual(v.laneLabel(byA[2], tr: tr), "담당자 없음")
        XCTAssertEqual(v.laneColor(byA[0]), [95, 85, 238])
        XCTAssertNil(v.laneColor(byA[2]), "the theme's grey")
        let byS = v.timelineLanes(v.tasks, by: .status)
        XCTAssertEqual(byS.map { v.laneLabel($0) }, ["TO DO", "IN PROGRESS", "REVIEW", "COMPLETE"])
        XCTAssertEqual(v.laneLabel(byS[0], tr: tr), "할 일", "status_text translates the built-in statuses")
        XCTAssertEqual(v.laneLabel(byS[2], tr: { _ in "x" }), "REVIEW", "a status of the team's own stays")
        XCTAssertEqual(v.laneColor(byS[1]), [8, 128, 234])
        let byP = v.timelineLanes(v.tasks, by: .priority)
        XCTAssertEqual(byP.map { v.laneLabel($0) }, ["URGENT", "HIGH", "NO PRIORITY"])
        XCTAssertEqual(v.laneLabel(byP[0], tr: tr), "긴급")
        XCTAssertEqual(byP.map { v.laneColor($0) }, [[0xf5, 0, 0], [0xff, 0xcc, 0], nil])
        let byL = v.timelineLanes(v.tasks, by: .list)
        XCTAssertEqual(byL.map { v.laneLabel($0) }, ["WEBSITE", "APP", "BACKLOG"])
        XCTAssertEqual(byL.map { v.laneColor($0) }, [nil, nil, [16, 144, 224]])
        XCTAssertEqual(v.list(120)?.color, [16, 144, 224])
        XCTAssertNil(v.list(111)?.color, "null: no colour")
    }
}

// The task menu against the Mac's (task_menu_items in
// src/app/parity/context_menus.rs, assignee_menu in src/widgets/menu.rs).
final class TaskMenuTests: XCTestCase {
    func testPickingSomeoneAddsOrReplacesByTheMultipleAssigneesApp() {
        XCTAssertEqual(TaskMenu.picked([1], member: 2, multiple: true), [1, 2])
        XCTAssertEqual(TaskMenu.picked([1], member: 2, multiple: false), [2])
        XCTAssertEqual(TaskMenu.picked([1, 2], member: 1, multiple: false), [2], "someone assigned is taken off")
        XCTAssertEqual(TaskMenu.priorities, [1, 2, 3, 4, 0])
    }

    func testReplacingTheAssigneeLogsTheAddedOneFirst() {
        var data = SampleWorkspace.make()
        let before = task(data, 203)["activity"]?.array?.count ?? 0
        XCTAssertTrue(Edits.pickAssignee(&data, task: 203, member: 1, multiple: false, me: 1, ts: 5))
        XCTAssertEqual(task(data, 203)["assignees"], [1])
        let lines = task(data, 203)["activity"]!.array!.dropFirst(before).compactMap { $0["text"]?.string }
        XCTAssertEqual(lines, ["assigned to Jamie Park", "removed assignee Alex Kim"], "as log_changes writes a replaced task")
        // picked again: taken off
        XCTAssertTrue(Edits.pickAssignee(&data, task: 203, member: 1, multiple: false, me: 1, ts: 6))
        XCTAssertEqual(task(data, 203)["assignees"], [])
        XCTAssertFalse(Edits.pickAssignee(&data, task: 999, member: 1, multiple: true, me: 1, ts: 7))
    }

    func testDueChoicesAreTheMacs() {
        // 2026-03-04 is a Wednesday: next week is the coming Monday
        let c = TaskMenu.dueChoices(today: "2026-03-04")
        XCTAssertEqual(c.map(\.label), ["Today", "Tomorrow", "Next week", "2 weeks", "Clear"])
        XCTAssertEqual(c.map(\.day), ["2026-03-04", "2026-03-05", "2026-03-09", "2026-03-18", nil])
        // on a Monday, next week is a week on
        XCTAssertEqual(TaskMenu.dueChoices(today: "2026-03-02")[2].day, "2026-03-09")
    }

    func testSaveAsTemplateKeepsTheTasksParts() {
        var data = SampleWorkspace.make()
        Edits.addCheckItem(&data, task: 201, text: "Outline", ts: 2)
        Edits.addTag(&data, task: 201, tag: "blog", me: 1, ts: 2)
        XCTAssertTrue(Edits.saveTaskAsTemplate(&data, task: 201, id: 900))
        let t = data.at("extra.templates")!.array!.last!
        XCTAssertEqual(t["id"], 900)
        XCTAssertEqual(t["name"], "Write the launch post")
        XCTAssertEqual(t["task_name"], "Write the launch post")
        XCTAssertEqual(t["description"], "Draft for the blog and the newsletter.")
        XCTAssertEqual(t["checklist"], ["Outline"])
        XCTAssertEqual(t["tags"], ["blog"])
        XCTAssertEqual(t["priority"], 2)
        XCTAssertNil(t["kind"], "a task template has no kind, as the Mac skips an empty one")
        let made = WorkspaceView(data).templates(data).first { $0.teamId == 900 }
        XCTAssertEqual(made?.kind, "")
        XCTAssertEqual(made?.checklist, ["Outline"])
    }
}

private func == (a: (String, String), b: (String, String)) -> Bool { a.0 == b.0 && a.1 == b.1 }

final class TaskTableTests: XCTestCase {
    func testColumnsFollowTheClickAppsAndTheHiddenOnes() {
        var data = SampleWorkspace.make()
        Edits.addCustomField(&data, name: "Budget", kind: .number, options: "", id: 900)
        let v = WorkspaceView(data)
        XCTAssertEqual(v.tableColumns(hidden: []), [.num, .name, .status, .assignee, .due, .priority, .tags, .tracked, .created, .field(900)])
        XCTAssertEqual(v.tableColumns(hidden: ["table:Tags", "table:field:900"]), [.num, .name, .status, .assignee, .due, .priority, .tracked, .created])
        XCTAssertEqual(TaskTableColumn.due.key, "table:Due date", "the Mac's key")
        data.set("extra.apps", ["priorities": false, "time_tracking": false])
        XCTAssertEqual(WorkspaceView(data).tableChoices, [.status, .assignee, .due, .tags, .created, .field(900)])
    }

    func testTappingAHeaderSortsThenTurnsRoundThenStops() {
        var s = TaskTableColumn.nextSort(nil, tapped: .due)
        XCTAssertEqual(s?.column, .due)
        XCTAssertEqual(s?.desc, false)
        s = TaskTableColumn.nextSort(s, tapped: .due)
        XCTAssertEqual(s?.desc, true)
        XCTAssertNil(TaskTableColumn.nextSort(s, tapped: .due))
        XCTAssertEqual(TaskTableColumn.nextSort(s, tapped: .name)?.column, .name)
    }

    func testSortingKeepsEmptyCellsLast() {
        var data = SampleWorkspace.make()
        Edits.addCustomField(&data, name: "Budget", kind: .number, options: "", id: 900)
        Edits.setCustom(&data, task: 201, field: 900, to: "10", ts: 1)
        Edits.setCustom(&data, task: 202, field: 900, to: "9", ts: 1)
        Edits.setCustom(&data, task: 203, field: 900, to: "100", ts: 1)
        let v = WorkspaceView(data)
        let ids = { (c: TaskTableColumn, desc: Bool) in v.sortTable(v.tasks, by: c, desc: desc, now: 0).map(\.id) }
        // numbers as numbers, not as text
        XCTAssertEqual(ids(.field(900), false), [202, 201, 203, 204, 205, 206])
        XCTAssertEqual(ids(.field(900), true), [203, 201, 202, 204, 205, 206])
        // no due date last either way
        XCTAssertEqual(ids(.due, false).last, 205)
        XCTAssertEqual(ids(.due, true).last, 205)
        XCTAssertEqual(ids(.due, true).first, 204)
        // no priority last; Urgent first
        XCTAssertEqual(ids(.priority, false), [202, 201, 205, 203, 204, 206])
        // by the first assignee's name: Alex, Jamie..., nobody last
        XCTAssertEqual(ids(.assignee, false), [203, 201, 202, 204, 206, 205])
        // statuses in the space's order
        XCTAssertEqual(ids(.status, false), [202, 204, 205, 201, 203, 206])
        XCTAssertEqual(ids(.name, false).first, 204, "App Store screenshots")
    }
}

final class PlannerTests: XCTestCase {
    func testTheWeekStartsOnSundayOrMondayWithTheLabsOption() {
        // Sunday 22 Nov 2026, Wednesday 25 Nov 2026
        XCTAssertEqual(Planner.weekStart("2026-11-22", monday: false), "2026-11-22")
        XCTAssertEqual(Planner.weekStart("2026-11-25", monday: false), "2026-11-22")
        XCTAssertEqual(Planner.weekStart("2026-11-22", monday: true), "2026-11-16", "a Sunday ends the week")
        XCTAssertEqual(Planner.weekStart("2026-11-25", monday: true), "2026-11-23")
        var data = SampleWorkspace.make()
        XCTAssertFalse(Planner.mondayWeeks(data))
        data.set("extra.labs", ["from_a_newer_app", "week_monday"])
        XCTAssertTrue(Planner.mondayWeeks(data))
    }

    func testMyOpenTasksGoOnTheirDaysAndOverdueOnesOnToday() {
        let now = Date()
        let today = dayString(now)
        var data = SampleWorkspace.make(now: now)
        Edits.setDueTime(&data, task: 204, to: "09:00", me: 1, ts: 1)
        Edits.setDue(&data, task: 204, to: today, me: 1, ts: 1)
        Edits.setDue(&data, task: 205, to: nil, me: 1, ts: 1)
        Edits.toggleAssignee(&data, task: 205, member: 1, me: 1, ts: 1)
        let v = WorkspaceView(data)
        let start = Planner.weekStart(today, monday: false)
        let w = Planner.week(v, me: 1, start: start, today: today)
        XCTAssertEqual(w.days.map(\.day).first, start)
        XCTAssertEqual(w.days.count, 7)
        XCTAssertEqual(w.toSchedule.map(\.id), [205], "mine without a due date")
        let onToday = w.days.first { $0.day == today }!.tasks.map(\.id)
        // 204 at 9:00 before 201 (no time); 202 is two days overdue: on
        // today only when that was before this week
        XCTAssertEqual(Array(onToday.filter { $0 != 202 }), [204, 201])
        let overdue = Days.add(today, -2)
        if overdue < start {
            XCTAssertEqual(onToday.first, 202, "carried over to today, earliest first")
        } else {
            XCTAssertTrue(w.days.first { $0.day == overdue }!.tasks.contains { $0.id == 202 })
        }
        let all = w.days.flatMap { $0.tasks.map(\.id) }
        XCTAssertFalse(all.contains(203), "Alex's")
        XCTAssertFalse(all.contains(206), "closed")
    }

    func testDroppingOnADaySetsTheDueDateAndToScheduleTakesItOff() {
        var data = SampleWorkspace.make()
        Edits.setDueTime(&data, task: 201, to: "15:00", me: 1, ts: 1)
        let day = Days.add(dayString(), 2)
        XCTAssertTrue(Edits.setDue(&data, task: 201, to: day, me: 1, ts: 2))
        XCTAssertEqual(task(data, 201)["due_time"], "15:00", "the time of day stays")
        XCTAssertTrue(Edits.setDue(&data, task: 201, to: nil, me: 1, ts: 3))
        XCTAssertTrue(task(data, 201)["due"]!.isNull)
        XCTAssertTrue(task(data, 201)["due_time"]!.isNull, "goes with the date")
    }
}
