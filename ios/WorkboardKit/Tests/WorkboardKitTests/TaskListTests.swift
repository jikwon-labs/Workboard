import XCTest
@testable import WorkboardKit
import WorkboardFakeServer

/// A list's List view as the Mac's: view settings in the shape of
/// listview::ViewPrefs, the condition filter of filter_model.rs, saved
/// filters (src/filters.rs), App::sort, App::groups_by, App::move_to_group,
/// App::reorder_task and the bulk bar (src/app/parity/bulk.rs).
final class TaskListTests: XCTestCase {
    // a Wednesday at noon UTC
    let now = ISO8601DateFormatter().date(from: "2026-11-18T12:00:00Z")!
    var m: ListMoment { ListMoment(now) }

    /// The sample with more tasks in Website (111): tags, a subtask, an
    /// archived one, start dates and estimates.
    func sample() -> JSON {
        var d = SampleWorkspace.make(now: now)
        var tasks = d["tasks"]!.array!
        func add(_ id: Int64, _ name: String, _ status: String, order: Int64, extra: [String: JSON] = [:]) {
            var t = tasks[0]
            t["id"] = .int(id)
            t["name"] = .string(name)
            t["status"] = .string(status)
            t["order"] = .int(order)
            t["assignees"] = []
            t["due"] = .null
            t["priority"] = 0
            for (k, v) in extra { t[k] = v }
            tasks.append(t)
        }
        add(207, "Ship it", "complete", order: 50, extra: ["tags": ["launch"], "priority": 3])
        add(208, "Banner art", "to do", order: 30, extra: ["tags": ["Design", "launch"], "assignees": [3], "start": .string(dayString(now)), "estimate_min": 90])
        add(209, "Banner sub", "to do", order: 1, extra: ["parent": 208])
        add(210, "Old idea", "to do", order: 60, extra: ["archived": true])
        tasks[0]["tags"] = ["launch"]
        d["tasks"] = .array(tasks)
        return d
    }

    func names(_ ts: [TaskView]) -> [String] { ts.map(\.name) }

    func testViewPrefsKeepTheMacsShapeAndUnknownKeys() {
        let mac: JSON = [
            "group_by": "Priority", "sort_by": "DueDate", "sort_desc": true, "show_closed": true, "subtasks_open": false,
            "hidden_cols": ["Comments", "Date created", "field:9"],
            "filter_rows": [["field": "Status", "not": false, "values": ["to do"]], ["field": "FutureField", "not": true, "values": ["x"]]],
            "filter_join": "Or",
            "filter_groups": [["join": "Or", "rows": [["field": "Tags", "not": false, "values": ["launch"]]]]],
            "archived": false, "newer_setting": 3,
        ]
        let p = ListPrefs(mac)
        XCTAssertEqual(p.groupBy, .priority)
        XCTAssertEqual(p.sortBy, .dueDate)
        XCTAssertTrue(p.sortDesc && p.showClosed)
        XCTAssertFalse(p.shows("Comments"))
        XCTAssertTrue(p.shows("Status"))
        XCTAssertEqual(p.filter.join, .or)
        XCTAssertEqual(p.filter.conditions, 2, "the row with a field this app doesn't know doesn't count")
        XCTAssertNil(p.filter.rows[1].field)
        // written back as read: the unknown field and setting stay
        XCTAssertEqual(p.json, mac)
        XCTAssertEqual(ListPrefs(p.json), p)
        // a place never changed: Status, Manual, closed hidden, the
        // properties and Date created hidden (ViewPrefs::new)
        let fresh = ListPrefs()
        XCTAssertEqual(fresh.groupBy, .status)
        XCTAssertEqual(fresh.sortBy, .manual)
        XCTAssertFalse(fresh.shows("Date created"))
        XCTAssertFalse(fresh.shows("Tags"))
        XCTAssertTrue(fresh.shows("Assignee"))
        XCTAssertNil(fresh.json["filter_join"], "And is left out")
        XCTAssertNil(fresh.json["filter_groups"], "no groups are left out")
        XCTAssertEqual(fresh.json["hidden_cols"]?.array?.first, "Created by", "written in name order")
    }

    func testTheListShowsTopLevelOpenTasksInManualOrder() {
        let d = sample()
        let v = WorkspaceView(d)
        var p = ListPrefs()
        XCTAssertEqual(names(TaskList.shown(v, list: 111, prefs: p, me: 1, at: m)), ["Banner art", "Write the launch post", "Check pricing page copy"])
        p.showClosed = true
        XCTAssertEqual(names(TaskList.shown(v, list: 111, prefs: p, me: 1, at: m)), ["Banner art", "Ship it", "Write the launch post", "Check pricing page copy"])
        // archived only, and only them, with Archived on (closed ones too)
        p.filter.archived = true
        XCTAssertEqual(names(TaskList.shown(v, list: 111, prefs: p, me: 1, at: m)), ["Old idea"])
        // a search finds subtasks too, by name or tag
        XCTAssertEqual(names(TaskList.shown(v, list: 111, prefs: ListPrefs(), look: .init(search: "banner"), me: 1, at: m)), ["Banner sub", "Banner art"])
        XCTAssertEqual(names(TaskList.shown(v, list: 111, prefs: ListPrefs(), look: .init(search: "DESIGN"), me: 1, at: m)), ["Banner art"])
        // only my tasks, and someone's
        XCTAssertEqual(names(TaskList.shown(v, list: 111, prefs: ListPrefs(), look: .init(meMode: true), me: 1, at: m)), ["Write the launch post", "Check pricing page copy"])
        XCTAssertEqual(names(TaskList.shown(v, list: 111, prefs: ListPrefs(), look: .init(assignee: 3), me: 1, at: m)), ["Banner art"])
    }

    func testConditionRowsGroupsAndJoins() {
        let v = WorkspaceView(sample())
        func shown(_ f: TaskFilter) -> [String] {
            var p = ListPrefs()
            p.filter = f
            return names(TaskList.shown(v, list: 111, prefs: p, me: 1, at: m))
        }
        var f = TaskFilter()
        f.rows = [FilterRow(field: .priority, values: ["1", "2"])]
        XCTAssertEqual(shown(f), ["Write the launch post", "Check pricing page copy"])
        f.rows[0].not = true
        XCTAssertEqual(shown(f), ["Banner art"])
        // an unfinished row doesn't count
        f.rows = [FilterRow(field: .tags)]
        XCTAssertEqual(f.conditions, 0)
        XCTAssertEqual(shown(f).count, 3)
        // Or at the top, and a group with its own And
        f.rows = [FilterRow(field: .assignee, values: ["3"]), FilterRow(field: .dueDate, values: ["1"])]
        f.join = .or
        XCTAssertEqual(shown(f), ["Banner art", "Check pricing page copy"], "Sam's or overdue")
        f.rows = [FilterRow(field: .assignee, values: ["2"])]
        f.groups = [FilterGroup(rows: [FilterRow(field: .tags, values: ["launch"]), FilterRow(field: .startDate, values: ["2"])])]
        XCTAssertEqual(shown(f), ["Banner art", "Check pricing page copy"], "Alex's, or tagged launch and starting today")
        // the date choices: due today, this week (Sunday to Saturday), none
        let one = { (field: FilterField, value: String) -> [String] in
            var g = TaskFilter()
            g.rows = [FilterRow(field: field, values: [value])]
            return shown(g)
        }
        XCTAssertEqual(one(.dueDate, "2"), ["Write the launch post"])
        XCTAssertEqual(one(.dueDate, "3"), ["Write the launch post", "Check pricing page copy"])
        XCTAssertEqual(one(.dueDate, "5"), ["Banner art"])
        XCTAssertEqual(one(.created, "3"), ["Banner art", "Write the launch post", "Check pricing page copy"], "made three days ago")
        XCTAssertEqual(one(.created, "1"), [])
        XCTAssertEqual(one(.updated, "2"), ["Banner art", "Write the launch post", "Check pricing page copy"], "changed yesterday")
        XCTAssertEqual(one(.createdBy, "1").count, 3)
        XCTAssertEqual(one(.hasSubtasks, "yes"), ["Banner art"])
        XCTAssertEqual(one(.status, "in progress"), ["Write the launch post"])
        // a week from Monday with the Labs option
        XCTAssertEqual(ListMoment(now).weekStart, "2026-11-15")
        XCTAssertEqual(ListMoment(now, mondayWeek: true).weekStart, "2026-11-16")
    }

    func testSortsAsTheMacDoes() {
        let v = WorkspaceView(sample())
        func sorted(_ by: SortBy, desc: Bool = false) -> [String] {
            var p = ListPrefs()
            p.sortBy = by
            p.sortDesc = desc
            return names(TaskList.shown(v, list: 111, prefs: p, me: 1, at: m))
        }
        XCTAssertEqual(sorted(.priority), ["Check pricing page copy", "Write the launch post", "Banner art"], "no priority last")
        XCTAssertEqual(sorted(.dueDate), ["Check pricing page copy", "Write the launch post", "Banner art"], "no date last")
        XCTAssertEqual(sorted(.name), ["Banner art", "Check pricing page copy", "Write the launch post"])
        XCTAssertEqual(sorted(.name, desc: true), ["Write the launch post", "Check pricing page copy", "Banner art"])
        XCTAssertEqual(sorted(.status), ["Banner art", "Check pricing page copy", "Write the launch post"], "to do before in progress, then manual order")
        XCTAssertEqual(sorted(.assignee), ["Check pricing page copy", "Write the launch post", "Banner art"], "Alex (the first by name), Jamie, Sam")
        XCTAssertEqual(sorted(.estimate).first, "Banner art", "a task with an estimate first")
        XCTAssertEqual(sorted(.startDate).first, "Banner art")
        XCTAssertEqual(sorted(.manual, desc: true), sorted(.manual), "Manual has no direction")
    }

    /// A priority number the app doesn't know (from a newer app or a bad
    /// edit) reads as No Priority, so the label lookups can't crash.
    func testAPriorityTheAppDoesNotKnowReadsAsNone() {
        var d = sample()
        var tasks = d["tasks"]!.array!
        tasks[0]["priority"] = 9
        tasks[1]["priority"] = -1
        d["tasks"] = .array(tasks)
        let v = WorkspaceView(d)
        let id0 = tasks[0]["id"]!.uint!, id1 = tasks[1]["id"]!.uint!
        XCTAssertEqual(v.tasks.first { $0.id == id0 }?.priority, 0)
        XCTAssertEqual(v.tasks.first { $0.id == id1 }?.priority, 0)
        var p = ListPrefs()
        p.groupBy = .priority
        let keys = TaskList.groups(v, list: 111, tasks: TaskList.shown(v, list: 111, prefs: p, me: 1, at: m), prefs: p, at: m).map(\.key)
        XCTAssertFalse(keys.contains("p:9"))
    }

    func testGroupsEveryWayTheMacDoes() {
        let v = WorkspaceView(sample())
        var p = ListPrefs()
        p.showClosed = true
        func groups(_ by: GroupBy) -> [TaskGroup] {
            p.groupBy = by
            return TaskList.groups(v, list: 111, tasks: TaskList.shown(v, list: 111, prefs: p, me: 1, at: m), prefs: p, at: m)
        }
        XCTAssertEqual(groups(.status).map(\.key), ["s:to do", "s:in progress", "s:complete"])
        XCTAssertEqual(groups(.priority).map(\.key), ["p:1", "p:2", "p:3", "p:0"])
        XCTAssertEqual(groups(.assignee).map(\.key), ["a:1", "a:2", "a:3", "a:none"])
        XCTAssertEqual(groups(.assignee)[0].tasks, [201, 202])
        XCTAssertEqual(groups(.dueDate).map(\.key), ["d:-1", "d:0", "d:null", "d:done"])
        XCTAssertEqual(groups(.dueDate)[0].due, "2026-11-17", "put in Overdue: due yesterday")
        XCTAssertEqual(groups(.tags).map(\.key), ["t:Design", "t:launch", "t:"], "a task with two tags is in both")
        XCTAssertEqual(groups(.tags)[1].tasks, [208, 207, 201])
        XCTAssertEqual(groups(.list).map(\.key), ["l:111"])
        XCTAssertEqual(groups(.none).map(\.key), ["all"])
        // closed groups go while closed tasks are hidden
        p.showClosed = false
        XCTAssertEqual(groups(.status).map(\.key), ["s:to do", "s:in progress"])
        XCTAssertFalse(groups(.dueDate).map(\.key).contains("d:done"))
        // days after tomorrow are weekdays until a week out
        XCTAssertEqual(TaskList.dueKey(WorkspaceView(sample()).tasks.first { $0.id == 204 }!, v, m), "3")
    }

    func testPuttingATaskInAnotherGroupTakesItsValue() {
        var d = sample()
        let v = WorkspaceView(d)
        var p = ListPrefs()
        p.showClosed = true
        func group(_ by: GroupBy, _ key: String) -> TaskGroup {
            p.groupBy = by
            return TaskList.groups(v, list: 111, tasks: TaskList.shown(v, list: 111, prefs: p, me: 1, at: m), prefs: p, at: m).first { $0.key == key }!
        }
        XCTAssertTrue(Edits.moveToGroup(&d, task: 208, group: group(.status, "s:in progress"), by: .status, me: 1, ts: 10, today: now))
        XCTAssertEqual(task(d, 208)["status"], "in progress")
        XCTAssertTrue(Edits.moveToGroup(&d, task: 208, group: group(.priority, "p:1"), by: .priority, me: 1, ts: 11))
        XCTAssertEqual(task(d, 208)["priority"], 1)
        XCTAssertTrue(Edits.moveToGroup(&d, task: 208, group: group(.assignee, "a:1"), by: .assignee, me: 1, ts: 12))
        XCTAssertEqual(task(d, 208)["assignees"], [1], "the group's person in place of the others")
        XCTAssertTrue(Edits.moveToGroup(&d, task: 208, group: group(.dueDate, "d:-1"), by: .dueDate, me: 1, ts: 13, today: now))
        XCTAssertEqual(task(d, 208)["due"], "2026-11-17")
        XCTAssertTrue(Edits.moveToGroup(&d, task: 201, group: group(.tags, "t:Design"), by: .tags, me: 1, ts: 14))
        XCTAssertEqual(task(d, 201)["tags"], ["launch", "design"])
        XCTAssertTrue(Edits.moveToGroup(&d, task: 201, group: group(.tags, "t:"), by: .tags, me: 1, ts: 15))
        XCTAssertEqual(task(d, 201)["tags"], [], "No tags takes them all off")
        XCTAssertFalse(Edits.moveToGroup(&d, task: 201, group: group(.none, "all"), by: .none, me: 1, ts: 16))
        // a task added under a group has its value (App::add_from_group)
        Edits.addTask(&d, in: group(.tags, "t:launch"), list: 111, name: "Tagged", me: 1, id: 950, ts: 17)
        XCTAssertEqual(task(d, 950)["tags"], ["launch"])
        XCTAssertEqual(task(d, 950)["priority"], 3, "Normal, as a new task")
        XCTAssertEqual(task(d, 950)["assignees"], [], "nobody but the group's person")
        Edits.addTask(&d, in: group(.priority, "p:0"), list: 111, name: "No priority", me: 1, id: 951, ts: 18)
        XCTAssertEqual(task(d, 951)["priority"], 0)
        Edits.addTask(&d, in: group(.assignee, "a:2"), list: 111, name: "Alex's", me: 1, id: 952, ts: 19)
        XCTAssertEqual(task(d, 952)["assignees"], [2])
        let lines = task(d, 208)["activity"]!.array!.map { $0["text"]!.string! }
        XCTAssertTrue(lines.contains("assigned to Jamie Park"))
        XCTAssertTrue(lines.contains("removed assignee Sam Lee"))
    }

    func testDraggingIntoAManualOrderReusesTheOrderValues() {
        var d = sample()
        // Website's top-level tasks by order: Banner art 30, Write 201, Check 202
        XCTAssertTrue(Edits.reorderTask(&d, dragged: 202, target: 208, after: false, lists: [111], ts: 50))
        let v = WorkspaceView(d)
        XCTAssertEqual(names(TaskList.shown(v, list: 111, prefs: ListPrefs(), me: 1, at: m)), ["Check pricing page copy", "Banner art", "Write the launch post"])
        // the moved block takes the values it already used (Ship it, 50, and
        // the archived Old idea, 60, are in the same list and keep theirs)
        XCTAssertEqual(task(d, 202)["order"], 30)
        XCTAssertEqual(task(d, 208)["order"], 50)
        XCTAssertEqual(task(d, 207)["order"], 60)
        XCTAssertEqual(task(d, 202)["updated"], 50)
        // a subtask moves only among its parent's subtasks
        XCTAssertFalse(Edits.reorderTask(&d, dragged: 209, target: 201, after: true, lists: [111], ts: 51))
        // equal values are pulled apart so the order is clear
        var e = sample()
        e.updateItem(at: "tasks", id: 201) { $0["order"] = 30 }
        XCTAssertTrue(Edits.reorderTask(&e, dragged: 202, target: 208, after: true, lists: [111], ts: 52))
        let orders = [201, 208, 202].map { task(e, UInt64($0))["order"]!.int! }
        XCTAssertEqual(orders, orders.sorted())
        XCTAssertEqual(Set(orders).count, 3)
    }

    func testDroppingARowAsTheMacDoes() {
        var d = sample()
        var p = ListPrefs()
        func group(_ key: String, _ d: JSON) -> TaskGroup {
            let v = WorkspaceView(d)
            return TaskList.groups(v, list: 111, tasks: TaskList.shown(v, list: 111, prefs: p, me: 1, at: m), prefs: p, at: m).first { $0.key == key }!
        }
        // into another group with Sort: Manual: the group's status and the place
        XCTAssertEqual(Edits.dropTask(&d, dragged: 202, onto: 201, after: true, group: group("s:in progress", d), by: .status,
                                      manual: true, lists: [111], me: 1, ts: 20, today: now), .moved)
        XCTAssertEqual(task(d, 202)["status"], "in progress")
        XCTAssertEqual(group("s:in progress", d).tasks, [201, 202])
        // sorted by name: a drop in its own group changes nothing and says so
        p.sortBy = .name
        let before = d
        XCTAssertEqual(Edits.dropTask(&d, dragged: 202, onto: 201, after: false, group: group("s:in progress", d), by: .status,
                                      manual: false, lists: [111], me: 1, ts: 21, today: now), .needsManual)
        XCTAssertEqual(d, before)
        // ...but another group still takes its value, without a new order
        XCTAssertEqual(Edits.dropTask(&d, dragged: 202, onto: 208, after: false, group: group("s:to do", d), by: .status,
                                      manual: false, lists: [111], me: 1, ts: 22, today: now), .moved)
        XCTAssertEqual(task(d, 202)["status"], "to do")
        XCTAssertEqual(task(d, 202)["order"], task(before, 202)["order"])
        // on a group's header with Sort: Manual: its value and the top of it
        p.sortBy = .manual
        XCTAssertEqual(Edits.dropTask(&d, dragged: 201, onto: nil, after: false, group: group("s:to do", d), by: .status,
                                      manual: true, lists: [111], me: 1, ts: 23, today: now), .moved)
        XCTAssertEqual(task(d, 201)["status"], "to do")
        XCTAssertEqual(group("s:to do", d).tasks.first, 201)
        // subtasks move among their parent's subtasks only
        var tasks = d["tasks"]!.array!
        var sub = tasks.first { $0["id"]?.uint == 209 }!
        sub["id"] = 211
        sub["name"] = "Second sub"
        sub["order"] = 2
        tasks.append(sub)
        d["tasks"] = .array(tasks)
        XCTAssertEqual(Edits.dropTask(&d, dragged: 211, onto: 209, after: false, group: group("s:to do", d), by: .status,
                                      manual: true, lists: [111], me: 1, ts: 24, today: now), .moved)
        XCTAssertEqual(WorkspaceView(d).subtasks(of: 208).map(\.id), [211, 209])
        XCTAssertEqual(Edits.dropTask(&d, dragged: 209, onto: 201, after: false, group: group("s:to do", d), by: .status,
                                      manual: true, lists: [111], me: 1, ts: 25, today: now), .refused)
        XCTAssertEqual(Edits.dropTask(&d, dragged: 209, onto: nil, after: false, group: group("s:to do", d), by: .status,
                                      manual: true, lists: [111], me: 1, ts: 26, today: now), .refused, "a subtask isn't put in a group")
        XCTAssertEqual(Edits.dropTask(&d, dragged: 201, onto: 201, after: false, group: group("s:to do", d), by: .status,
                                      manual: true, lists: [111], me: 1, ts: 27, today: now), .refused)
    }

    func testArrowKeysStepThroughTheRowsAsOnTheMac() {
        let rows = ["a", "b", "c"]
        XCTAssertEqual(Edits.stepRow(rows, from: nil, down: true), "a")
        XCTAssertEqual(Edits.stepRow(rows, from: nil, down: false), "c")
        XCTAssertEqual(Edits.stepRow(rows, from: "a", down: true), "b")
        XCTAssertEqual(Edits.stepRow(rows, from: "c", down: true), "c", "stays on the last")
        XCTAssertEqual(Edits.stepRow(rows, from: "a", down: false), "a", "stays on the first")
        XCTAssertEqual(Edits.stepRow(rows, from: "gone", down: true), "a", "a row no longer shown starts over")
        XCTAssertNil(Edits.stepRow([String](), from: nil, down: true))
    }

    func testATaskSavedAsATemplateKeepsWhatTheMacKeeps() {
        var d = sample()
        d.updateItem(at: "tasks", id: 208) { j in
            j["description"] = "Hero art"
            j["checklist"] = [["text": "Sketch", "done": true], ["text": "Export", "done": false]]
            j["priority"] = 2
        }
        XCTAssertTrue(Edits.saveTaskAsTemplate(&d, task: 208, id: 990))
        let t = d.at("extra.templates")!.array!.last!
        XCTAssertEqual(t["id"]?.uint, 990)
        XCTAssertEqual(t["name"], "Banner art")
        XCTAssertEqual(t["task_name"], "Banner art")
        XCTAssertEqual(t["description"], "Hero art")
        XCTAssertEqual(t["checklist"], ["Sketch", "Export"])
        XCTAssertEqual(t["tags"], ["Design", "launch"])
        XCTAssertEqual(t["priority"], 2)
        XCTAssertNil(t["kind"], "a task template has no kind, as the Mac writes it")
        XCTAssertFalse(Edits.saveTaskAsTemplate(&d, task: 4242, id: 991))
    }

    func testColumnsFitTheRowAsOnTheMac() {
        let hidden = ListColumns.defaultHidden
        func keys(_ w: Double, hidden: Set<String> = ListColumns.defaultHidden, pr: Bool = true, fields: [UInt64] = []) -> [String] {
            ListColumns.layout(width: w, hidden: hidden, priorities: pr, fields: fields).map(\.key)
        }
        // wide: Assignee, Due date, Priority, Status, Comments from the right edge less 40
        let wide = ListColumns.layout(width: 1200, hidden: hidden, priorities: true, fields: [])
        XCTAssertEqual(wide.map(\.key), ["Assignee", "Due date", "Priority", "Status", "Comments"])
        XCTAssertEqual(wide.last!.x + wide.last!.width, 1160)
        XCTAssertEqual(wide.first!.x, 1160 - 520)
        // narrow: once one doesn't fit, the rest are dropped too (least important last)
        XCTAssertEqual(keys(600), ["Assignee", "Due date", "Priority"])
        XCTAssertEqual(keys(600, pr: false), ["Assignee", "Due date", "Status"], "no Priorities: room for Status")
        XCTAssertEqual(keys(250), [])
        // custom fields and properties while the name keeps 300
        var shown = hidden
        shown.remove("Tags")
        XCTAssertEqual(keys(1200, hidden: shown, fields: [7]), ["Tags", "field:7", "Assignee", "Due date", "Priority", "Status", "Comments"])
        XCTAssertEqual(keys(900, hidden: shown, fields: [7]), ["Assignee", "Due date", "Priority", "Status", "Comments"])
        XCTAssertEqual(keys(1200, hidden: shown.union(["field:7"]), fields: [7]), ["Tags", "Assignee", "Due date", "Priority", "Status", "Comments"])
    }

    func testBulkChanges() {
        var d = sample()
        let ids: [UInt64] = [201, 202, 208]
        // Jamie is on 201 and 202 only: added to 208
        XCTAssertTrue(Edits.bulkAssignee(&d, tasks: ids, member: 1, multiple: true, me: 1, ts: 10))
        XCTAssertEqual(task(d, 208)["assignees"], [3, 1])
        // now everyone has Jamie: taken off all
        XCTAssertTrue(Edits.bulkAssignee(&d, tasks: ids, member: 1, multiple: true, me: 1, ts: 11))
        XCTAssertEqual(task(d, 202)["assignees"], [2])
        // one assignee each when the app allows only one
        XCTAssertTrue(Edits.bulkAssignee(&d, tasks: ids, member: 3, multiple: false, me: 1, ts: 12))
        XCTAssertEqual(task(d, 202)["assignees"], [3])
        // tags: launch was on 201 and 208; ticking off launch, on ux
        XCTAssertTrue(Edits.bulkTags(&d, tasks: [201, 208], common: ["launch"], to: ["ux"], me: 1, ts: 13))
        XCTAssertEqual(task(d, 201)["tags"], ["ux"])
        XCTAssertEqual(task(d, 208)["tags"], ["Design", "ux"])
        // a status only where the list has it
        XCTAssertTrue(Edits.bulkStatus(&d, tasks: ids, to: "review", me: 1, ts: 14, today: now))
        XCTAssertEqual(ids.map { task(d, $0)["status"]!.string! }, ["review", "review", "review"])
        XCTAssertFalse(Edits.bulkStatus(&d, tasks: ids, to: "nope", me: 1, ts: 15, today: now))
    }

    func testSavedFiltersStayMineAndKeepTheirShape() {
        var d = sample()
        var f = TaskFilter()
        XCTAssertNil(SavedFilters.save(&d, name: "Empty", filter: f, id: 900), "a condition first")
        f.rows = [FilterRow(field: .priority, values: ["1"])]
        f.join = .or
        XCTAssertEqual(SavedFilters.save(&d, name: " Urgent ", filter: f, id: 900), 900)
        XCTAssertEqual(d.at("extra.saved_filters"), [["id": 900, "name": "Urgent", "join": "Or", "rows": [["field": "Priority", "not": false, "values": ["1"]]]]])
        // the same name takes the new conditions and keeps its id and
        // anything a newer Mac added
        d.updateItem(at: "extra.saved_filters", id: 900) { $0["pinned"] = true }
        f.join = .and
        f.groups = [FilterGroup(rows: [FilterRow(field: .tags, values: ["launch"])])]
        XCTAssertEqual(SavedFilters.save(&d, name: "Urgent", filter: f, id: 901), 900)
        let saved = SavedFilters.all(d)
        XCTAssertEqual(saved.count, 1)
        XCTAssertNil(d.at("extra.saved_filters")?[0]?["join"], "And is left out")
        XCTAssertEqual(d.at("extra.saved_filters")?[0]?["pinned"], true)
        XCTAssertTrue(saved[0].isShown(f))
        var other = TaskFilter()
        other.archived = true
        saved[0].apply(to: &other)
        XCTAssertEqual(other.rows, f.rows)
        XCTAssertTrue(other.archived, "Archived stays as it was")
        XCTAssertTrue(SavedFilters.rename(&d, id: 900, to: "Hot"))
        XCTAssertEqual(SavedFilters.all(d)[0].name, "Hot")
        // never sent to the team, and a teammate's copy doesn't replace them
        XCTAssertNil(Sync.outgoing(d).at("extra.saved_filters"))
        var theirs = SampleWorkspace.make(now: now)
        theirs.set("extra.saved_filters", [["id": 5, "name": "Theirs"]])
        Sync.merge(&d, [theirs])
        XCTAssertEqual(SavedFilters.all(d).map(\.name), ["Hot"])
        XCTAssertTrue(SavedFilters.delete(&d, id: 900))
        XCTAssertEqual(SavedFilters.all(d).count, 0)
    }

    /// What goes to the server leaves out my notepad, reminders, Inbox and
    /// trash, as the Mac's copy does (wb_sync::make_shareable): the team's
    /// copy has them empty.
    func testMyNotepadRemindersAndInboxStayOffTheServer() {
        var d: JSON = ["extra": ["notepad": "my secret", "reminders": [["id": 1, "text": "dentist"]],
                                 "inbox_cleared": ["a"], "inbox_later": ["b"], "trash": [["id": 2]], "bookmarks": [["id": 6]]]]
        let out = Sync.outgoing(d)
        XCTAssertEqual(out.at("extra.notepad"), "")
        for k in ["reminders", "inbox_cleared", "inbox_later", "trash"] { XCTAssertEqual(out.at("extra." + k), .array([]), k) }
        XCTAssertEqual(out.at("extra.bookmarks"), [["id": 6]], "the team's part stays")
        XCTAssertFalse(out.serialized().contains("dentist"))
        Sync.forgetPersonal(&d)
        XCTAssertEqual(d.at("extra.trash"), .array([]))
    }

    func testColumnsShowWhatTheMacsDo() {
        var d = sample()
        Edits.addComment(&d, task: 208, text: "Looks\ngreat", me: 2, ts: 100)
        d.set("extra.fields", [["id": 9, "name": "Size", "kind": "text", "options": []]])
        d.updateItem(at: "tasks", id: 208) { $0["custom"] = ["9": "L"] }
        let v = WorkspaceView(d)
        let t = v.tasks.first { $0.id == 208 }!
        let at = Int64(now.timeIntervalSince1970)
        XCTAssertEqual(ListColumns.value("Comments", t, v, now: at), .text("1"))
        XCTAssertEqual(ListColumns.value("Latest comment", t, v, now: at), .text("Looks great"))
        XCTAssertEqual(ListColumns.value("Created by", t, v, now: at), .text("Jamie Park"))
        XCTAssertEqual(ListColumns.value("Subtasks", t, v, now: at), .text("1"))
        XCTAssertEqual(ListColumns.value("Time estimate", t, v, now: at), .text("1h 30m"))
        XCTAssertEqual(ListColumns.value("Start date", t, v, now: at), .day(dayString(now)))
        XCTAssertEqual(ListColumns.value("Tags", t, v, now: at), .text("Design, launch"))
        XCTAssertEqual(ListColumns.value(ListColumns.fieldKey(9), t, v, now: at), .text("L"))
        XCTAssertEqual(ListColumns.value("Date closed", t, v, now: at), .none)
        XCTAssertEqual(ListColumns.value("Time tracked", t, v, now: at), .none)
    }

    func testQuickDaysAreTheMacsDateMenu() {
        // Wednesday: this weekend is Saturday, next week Monday
        XCTAssertEqual(m.quickDays.map(\.day), ["2026-11-18", "2026-11-19", "2026-11-21", "2026-11-23", "2026-12-02", "2026-12-16", "2027-01-13"])
    }
}
