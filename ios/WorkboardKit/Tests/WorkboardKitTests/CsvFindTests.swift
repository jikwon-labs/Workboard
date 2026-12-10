import XCTest
@testable import WorkboardKit
import WorkboardFakeServer

/// CSV import and export of tasks (src/app/menus.rs import_csv, csv_text,
/// parse_csv) and a conversation's find bar (channel_find in src/app/chat.rs).
final class CsvFindTests: XCTestCase {
    func testParsingQuotedFieldsCommasLineBreaksAndDoubledQuotes() {
        XCTAssertEqual(Csv.parse("a,b\nc,d\n"), [["a", "b"], ["c", "d"]])
        XCTAssertEqual(Csv.parse("\"x, y\",\"say \"\"hi\"\"\"\n"), [["x, y", "say \"hi\""]])
        XCTAssertEqual(Csv.parse("\"two\nlines\",z"), [["two\nlines", "z"]], "no line break at the end")
        XCTAssertEqual(Csv.parse("  spaced  , \" kept \" \r\n"), [["spaced", " kept "]], "unquoted trimmed, quoted kept, \\r dropped")
        XCTAssertEqual(Csv.parse("\"a\"junk,b"), [["a", "b"]], "after a closing quote, dropped")
        XCTAssertEqual(Csv.parse("a,,c"), [["a", "", "c"]])
        XCTAssertEqual(Csv.parse(""), [])
        XCTAssertEqual(Csv.parse("\u{FEFF}name,status\nx,y\n"), [["name", "status"], ["x", "y"]], "a byte order mark is dropped")
    }

    func testExportQuotesEveryFieldWithTheMacsColumns() {
        var d = SampleWorkspace.make()
        d.updateItem(at: "tasks", id: 201) { $0["name"] = "Post, \"v2\"\nfinal" }
        let v = WorkspaceView(d)
        let tasks = Csv.tasks(inList: 111, view: v)
        XCTAssertEqual(tasks.map(\.id), [201, 202])
        let text = Csv.text(tasks, view: v)
        let lines = text.split(separator: "\n", omittingEmptySubsequences: false)
        XCTAssertEqual(lines[0], "name,status,priority,due,assignee,list")
        XCTAssertTrue(text.contains("\"Post, \"\"v2\"\"\nfinal\",\"in progress\",\"High\","), text)
        XCTAssertTrue(text.contains(",\"Jamie Park\",\"Website\"\n"), "the first person on it and the list")
        XCTAssertTrue(text.hasSuffix("\n"))
        XCTAssertEqual(Csv.fileName(today: "2026-12-05"), "tasks-2026-12-05.csv")
    }

    func testImportReadsTheExportBack() {
        var d = SampleWorkspace.make()
        let text = Csv.text(Csv.tasks(inList: 111, view: WorkspaceView(d)), view: WorkspaceView(d))
        var next: UInt64 = 5000
        let n = Csv.importTasks(&d, text: text, list: 120, me: 1, ts: 100) { next += 1; return next }
        XCTAssertEqual(n, 2, "the header row is skipped")
        let v = WorkspaceView(d)
        let a = v.tasks.first { $0.id == 5001 }!, b = v.tasks.first { $0.id == 5002 }!
        let orig = v.tasks.first { $0.id == 201 }!
        XCTAssertEqual(a.name, orig.name)
        XCTAssertEqual(a.status, "in progress")
        XCTAssertEqual(a.priority, 2)
        XCTAssertEqual(a.due, orig.due)
        XCTAssertEqual(a.assignees, [1])
        XCTAssertEqual(a.listId, 120)
        XCTAssertEqual(b.priority, 1, "Urgent")
    }

    func testImportMatchesWithoutCaseAndFallsBack() {
        var d = SampleWorkspace.make()
        let text = """
        Plan,REVIEW,urgent,2026-1-5,alex kim
        Other,nope,whatever,2026-02-30,Nobody
        ,skipped,,,
        Last
        """
        var next: UInt64 = 7000
        XCTAssertEqual(Csv.importTasks(&d, text: text, list: 120, me: 1, ts: 1) { next += 1; return next }, 3)
        let v = WorkspaceView(d)
        let plan = v.tasks.first { $0.id == 7001 }!, other = v.tasks.first { $0.id == 7002 }!, last = v.tasks.first { $0.id == 7003 }!
        XCTAssertEqual(plan.status, "review")
        XCTAssertEqual(plan.priority, 1)
        XCTAssertEqual(plan.due, "2026-01-05", "written as the Mac saves a date")
        XCTAssertEqual(plan.assignees, [2])
        XCTAssertEqual(other.status, "to do", "a status the list doesn't have: its first")
        XCTAssertEqual(other.priority, 0, "No Priority")
        XCTAssertNil(other.due, "not a real day")
        XCTAssertEqual(other.assignees, [])
        XCTAssertEqual(last.name, "Last")
        XCTAssertEqual(last.priority, 0)
    }

    func messages(_ texts: [(UInt64, UInt64, String)]) -> [MessageView] {
        let d: JSON = ["channels": [["id": 1, "kind": "Channel", "members": [], "messages": .array(texts.map { id, author, text in
            Edits.message(id: id, author: author, text: text, ts: Int64(id))
        })]], "members": [["id": 1, "name": "Jamie Park"], ["id": 2, "name": "Alex Kim", "display_name": "Lex"]]]
        return WorkspaceView(d).channels[0].messages
    }

    func testFindCountsEveryPlaceWhateverTheCase() {
        let ms = messages([(1, 1, "Spec is ready"), (2, 2, "spec, SPEC and **spec**"), (3, 1, "nothing here")])
        let v = WorkspaceView(["members": [["id": 1, "name": "Jamie Park"], ["id": 2, "name": "Alex Kim"]]])
        let hits = ConversationFind.hits("SPEC", in: ms, members: v.members, me: 1)
        XCTAssertEqual(hits.map(\.message), [1, 2, 2, 2], "formatting marks aren't searched")
        XCTAssertEqual(hits.map(\.k), [0, 0, 1, 2])
        XCTAssertEqual(ConversationFind.hits("", in: ms, members: v.members, me: 1), [])
        XCTAssertFalse(ConversationFind.finding("  "))
    }

    func testFromAndHasNarrowTheMessages() {
        let ms = messages([(1, 1, "spec one"), (2, 2, "spec two https://example.com"), (3, 2, "hello")])
        let v = WorkspaceView(["members": [["id": 1, "name": "Jamie Park"], ["id": 2, "name": "Alex Kim"]]])
        XCTAssertEqual(ConversationFind.hits("spec from:alex", in: ms, members: v.members, me: 1).map(\.message), [2])
        XCTAssertEqual(ConversationFind.hits("from:me", in: ms, members: v.members, me: 1).map(\.message), [1], "each message once")
        XCTAssertEqual(ConversationFind.hits("has:link", in: ms, members: v.members, me: 1).map(\.message), [2])
        XCTAssertTrue(ConversationFind.finding("from:alex"))
    }

    func testTheBarStartsAtTheNewestAndGoesRoundTheEnds() {
        let hits = [FindHit(message: 1, k: 0), FindHit(message: 2, k: 0), FindHit(message: 2, k: 1)]
        XCTAssertEqual(ConversationFind.current(hits, was: nil), 2)
        XCTAssertEqual(ConversationFind.current(hits, was: FindHit(message: 1, k: 0)), 0, "stays where it was")
        XCTAssertEqual(ConversationFind.current(hits, was: FindHit(message: 9, k: 0)), 2)
        XCTAssertNil(ConversationFind.current([], was: nil))
        XCTAssertEqual(ConversationFind.step(2, by: 1, count: 3), 0)
        XCTAssertEqual(ConversationFind.step(0, by: -1, count: 3), 2)
        XCTAssertNil(ConversationFind.step(nil, by: 1, count: 0))
        XCTAssertEqual(ConversationFind.counter(2, count: 3, finding: true), "3/3")
        XCTAssertEqual(ConversationFind.counter(nil, count: 0, finding: true), "0/0")
        XCTAssertEqual(ConversationFind.counter(nil, count: 0, finding: false), "")
    }
}
