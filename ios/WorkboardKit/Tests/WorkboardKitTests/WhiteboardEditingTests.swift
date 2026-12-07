import CoreGraphics
import XCTest
@testable import WorkboardKit
import WorkboardFakeServer

/// Resizing, lining up, the + handle, templates, SQL, the clipboard and Undo
/// on a whiteboard, as the Mac app does them (src/app/more/whiteboard.rs,
/// wb_shapes.rs, wb_library.rs, wb_erd.rs; the cases of their Rust tests).
final class WhiteboardEditingTests: XCTestCase {
    private let board: UInt64 = 840

    private func shape(_ id: UInt64, _ kind: String, _ x: Double, _ y: Double, _ w: Double = 160, _ h: Double = 80, _ text: String = "") -> JSON {
        ["id": .id(id), "kind": .string(kind), "pos": [.double(x), .double(y)], "size": [.double(w), .double(h)],
         "text": .string(text), "color": [.int(32), .int(32), .int(32)]]
    }

    private func line(_ id: UInt64, _ from: UInt64, _ to: UInt64, rows: (Int, Int) = (0, 0)) -> JSON {
        var l: JSON = ["id": .id(id), "a": [.double(0), .double(0)], "b": [.double(0), .double(0)], "color": [.int(8), .int(128), .int(234)]]
        if from != 0 { l["from"] = .id(from) }
        if to != 0 { l["to"] = .id(to) }
        if rows.0 > 0 { l["from_row"] = .int(Int64(rows.0)) }
        if rows.1 > 0 { l["to_row"] = .int(Int64(rows.1)) }
        return l
    }

    private func data(_ shapes: [JSON], _ lines: [JSON] = [], notes: [JSON] = []) -> JSON {
        var d = SampleWorkspace.make()
        Edits.addWhiteboard(&d, me: 1, id: board)
        var bs = d.at("extra.whiteboards")!.array!
        let i = bs.firstIndex { $0["id"]?.uint == board }!
        if !shapes.isEmpty { bs[i]["shapes"] = .array(shapes) }
        if !lines.isEmpty { bs[i]["lines"] = .array(lines) }
        if !notes.isEmpty { bs[i]["notes"] = .array(notes) }
        d.set("extra.whiteboards", .array(bs))
        return d
    }

    private func view(_ d: JSON) -> WhiteboardView { WorkspaceView(d).whiteboards(d).first { $0.id == board }! }
    private func bj(_ d: JSON) -> JSON { WhiteboardView.json(d, board)! }

    // MARK: geometry

    func testTheOpenBoardIsMadeAgainOnlyWhenItChanges() {
        var d: JSON = ["extra": [:]]
        Edits.addWhiteboard(&d, me: 1, id: 10)
        Edits.addWhiteboard(&d, me: 1, id: 20)
        Edits.addStroke(&d, board: 20, points: [[0, 0], [5, 5]], color: [0, 0, 0], width: 2)
        let v = WorkspaceView.empty
        let memo = BoardMemo()
        for id: UInt64 in [10, 20, 30] {
            XCTAssertEqual(v.whiteboard(d, id: id), v.whiteboards(d).first { $0.id == id })
            XCTAssertEqual(memo.board(d, id: id), v.whiteboards(d).first { $0.id == id })
        }
        XCTAssertEqual(memo.board(d, id: 20), memo.board(d, id: 20))
        Edits.addNote(&d, board: 20, at: [1, 1], color: [255, 255, 0])
        XCTAssertEqual(memo.board(d, id: 20)?.notes.count, 1, "a change shows")
        Edits.addNote(&d, board: 10, at: [1, 1], color: [255, 255, 0])
        XCTAssertEqual(memo.board(d, id: 20), v.whiteboards(d).first { $0.id == 20 })
        XCTAssertNil(memo.board(nil, id: 20))
    }

    func testADraggedThingLinesUpWithOneNearIt() {
        // a_dragged_note_lines_up_with_a_note_near_it
        let sz = [160.0, 120.0]
        let a = ([0.0, 0.0], sz)
        var (at, lines) = WhiteboardShapes.snap([300, 4], size: sz, others: [a], reach: 6)
        XCTAssertEqual(at, [300, 0])
        XCTAssertEqual(lines, [BoardGuide(axis: 1, at: 60, from: 0, to: 460)], "one level line through both middles")
        (at, lines) = WhiteboardShapes.snap([5, 300], size: sz, others: [a], reach: 6)
        XCTAssertEqual(at, [0, 300])
        XCTAssertEqual(lines.count, 1)
        XCTAssertEqual(lines[0].axis, 0)
        XCTAssertEqual(lines[0].at, 80)
        (at, lines) = WhiteboardShapes.snap([163, 200], size: sz, others: [a], reach: 6)
        XCTAssertEqual(at, [160, 200], "the edges meet")
        XCTAssertEqual(lines[0].axis, 0)
        XCTAssertEqual(lines[0].at, 160)
        (at, lines) = WhiteboardShapes.snap([310, 9], size: sz, others: [a], reach: 6)
        XCTAssertEqual(at, [310, 9], "too far off: it stays")
        XCTAssertTrue(lines.isEmpty)
        (at, _) = WhiteboardShapes.snap([300, 4], size: sz, others: [a, ([600, 2], sz)], reach: 6)
        XCTAssertEqual(at, [300, 2], "the nearer of two wins")
        let big = ([0.0, 0.0], [320.0, 200.0])
        (at, lines) = WhiteboardShapes.snap([400, 43], size: sz, others: [big], reach: 6)
        XCTAssertEqual(at, [400, 40], "middles in line: 100 = 40 + 120 / 2")
        XCTAssertEqual(lines[0].axis, 1)
        XCTAssertEqual(lines[0].at, 100)
        XCTAssertEqual(lines[0].to, 560)
        (at, _) = WhiteboardShapes.snap([323, 300], size: sz, others: [big], reach: 6)
        XCTAssertEqual(at[0], 320, "touching its right edge")
    }

    func testTheEraserHitsAStrokeAlongItsSegments() {
        // the_eraser_hits_a_stroke_along_its_segments
        let s = [[0.0, 0.0], [100, 0]]
        func hit(_ a: [Double], _ b: [Double], _ pts: [[Double]] = [[0.0, 0.0], [100, 0]]) -> Bool {
            WhiteboardShapes.strokeHit(pts, CGPoint(x: a[0], y: a[1]), CGPoint(x: b[0], y: b[1]), reach: 4)
        }
        XCTAssertTrue(hit([50, 3], [50, 3], s))
        XCTAssertFalse(hit([50, 5], [50, 5]))
        XCTAssertTrue(hit([50, -40], [60, 40]), "a swipe across it")
        XCTAssertFalse(hit([0, 10], [100, 10]), "alongside it, out of reach")
        XCTAssertFalse(hit([50, -40], [50, -10]), "stops short")
        XCTAssertTrue(hit([102, 0], [102, 0]))
        XCTAssertFalse(hit([110, 0], [110, 0]))
        XCTAssertTrue(hit([0, 10], [20, 10], [[10, 10]]), "a dot")
        XCTAssertFalse(hit([0, 20], [20, 20], [[10, 10]]))
    }

    func testCornersResizeAShapeAndATableOnlyGetsWider() {
        let d = data([shape(1, "rect", 100, 100, 160, 80), shape(2, "table", 0, 0, 240, 64, "t\nid bigint PK")])
        let b = view(d)
        // the bottom right corner dragged out: the top left stays
        XCTAssertEqual(WhiteboardShapes.resized(b.shapes[0], corner: 2, to: CGPoint(x: 300, y: 250)), CGRect(x: 100, y: 100, width: 200, height: 150))
        // the top left dragged past the other corner: the smallest size
        XCTAssertEqual(WhiteboardShapes.resized(b.shapes[0], corner: 0, to: CGPoint(x: 400, y: 400)), CGRect(x: 220, y: 156, width: 40, height: 24))
        // a table: its width only, at least 120
        XCTAssertEqual(WhiteboardShapes.resized(b.shapes[1], corner: 1, to: CGPoint(x: 50, y: -300)), CGRect(x: 0, y: 0, width: 120, height: 64))
        XCTAssertEqual(WhiteboardShapes.resized(b.shapes[1], corner: 3, to: CGPoint(x: -100, y: 900)), CGRect(x: -100, y: 0, width: 340, height: 64))
        XCTAssertEqual(WhiteboardShapes.noteResized([160, 120], by: CGSize(width: -200, height: 900)), [100, 800])
    }

    func testThePlusFindsTheNextFreeSpot() {
        let b = view(data([shape(1, "rect", 0, 0), shape(2, "rect", 0, 140)]))
        // below is taken by 2: moved along to the right
        XCTAssertEqual(WhiteboardShapes.nextSpot(b.shapes, b.shapes[0], 2), CGRect(x: 220, y: 140, width: 160, height: 80))
        XCTAssertEqual(WhiteboardShapes.nextSpot(b.shapes, b.shapes[0], 1), CGRect(x: 220, y: 0, width: 160, height: 80))
        XCTAssertEqual(WhiteboardShapes.nextSpot(b.shapes, b.shapes[0], 0), CGRect(x: 0, y: -140, width: 160, height: 80))
    }

    func testShapesLineUpOnTheOutermostOne() {
        let b = view(data([shape(1, "rect", 0, 0, 100, 50), shape(2, "rect", 50, 200, 200, 100)]))
        XCTAssertEqual(WhiteboardShapes.linedUp(b.shapes, 0), [2: [0, 200]])
        XCTAssertEqual(WhiteboardShapes.linedUp(b.shapes, 1), [1: [75, 0], 2: [25, 200]])
        XCTAssertEqual(WhiteboardShapes.linedUp(b.shapes, 2), [1: [150, 0]])
        XCTAssertEqual(WhiteboardShapes.linedUp(b.shapes, 5), [1: [0, 250]])
        var d = data([shape(1, "rect", 0, 0, 100, 50), shape(2, "rect", 50, 200, 200, 100)])
        Edits.lineUp(&d, board: board, shapes: [1, 2], 3)
        XCTAssertEqual(view(d).shapes.map(\.pos), [[0, 0], [50, 0]])
    }

    func testADragOverTheBoardPicksWhatItTouches() {
        var loose = line(9, 1, 0)
        loose["b"] = [.double(900), .double(900)]
        let b = view(data([shape(1, "rect", 0, 0), shape(2, "rect", 300, 0), shape(3, "rect", 0, 400)],
                          [line(8, 1, 2), loose, line(7, 1, 3)]))
        let p = WhiteboardShapes.picked(in: CGRect(x: 100, y: 10, width: 250, height: 20), b.shapes, b.lines)
        XCTAssertEqual(p.shapes, [1, 2])
        XCTAssertEqual(p.lines, [8], "the line between them; not the loose one or the one to 3")
    }

    func testTypedArrowsBecomeArrowMarks() {
        XCTAssertEqual(WhiteboardShapes.arrowsIn("FK ->"), "FK \u{2192}")
        XCTAssertEqual(WhiteboardShapes.arrowsIn("a <- b"), "a \u{2190} b")
        XCTAssertEqual(WhiteboardShapes.arrowsIn("a <-> b"), "a \u{2194} b")
        XCTAssertEqual(WhiteboardShapes.arrowsIn("a \u{2190}>"), "a \u{2194}")
        XCTAssertEqual(WhiteboardShapes.arrowsIn("no arrows - here > there"), "no arrows - here > there")
    }

    // MARK: edits

    func testShapesAndLinesAreRestyled() {
        var d = data([shape(1, "rect", 0, 0)], [line(9, 1, 0)])
        Edits.placeShape(&d, board: board, shape: 1, rect: CGRect(x: 5, y: 6, width: 70, height: 80))
        Edits.styleShape(&d, board: board, shape: 1, color: [8, 128, 234], align: "right", filled: true)
        var s = bj(d)["shapes"]![0]!
        XCTAssertEqual(s["pos"], [5.0, 6.0])
        XCTAssertEqual(s["size"], [70.0, 80.0])
        XCTAssertEqual(s["align"], "right")
        XCTAssertEqual(s["filled"], true)
        Edits.styleShape(&d, board: board, shape: 1, align: "", filled: false)
        s = bj(d)["shapes"]![0]!
        XCTAssertNil(s["align"], "the middle is left out, as the Mac leaves it")
        XCTAssertNil(s["filled"])
        // ends: an arrow at the end is kept in `arrow`, as older apps keep it
        Edits.setLineEnd(&d, board: board, line: 9, side: 1, key: "arrow")
        var l = bj(d)["lines"]![0]!
        XCTAssertEqual(l["arrow"], true)
        XCTAssertNil(l["end"])
        Edits.setLineEnd(&d, board: board, line: 9, side: 1, key: "zero_many")
        Edits.setLineEnd(&d, board: board, line: 9, side: 0, key: "only_one")
        Edits.styleLine(&d, board: board, line: 9, elbow: true, dashed: true)
        l = bj(d)["lines"]![0]!
        XCTAssertNil(l["arrow"])
        XCTAssertEqual(l["end"], "zero_many")
        XCTAssertEqual(l["start"], "only_one")
        XCTAssertEqual(l["elbow"], true)
        XCTAssertEqual(view(d).lines[0].endLook, "zero_many")
        Edits.setLineEnd(&d, board: board, line: 9, side: 0, key: "")
        Edits.moveLineEnd(&d, board: board, line: 9, side: 1, to: [40, 50])
        l = bj(d)["lines"]![0]!
        XCTAssertNil(l["start"])
        XCTAssertEqual(l["b"], [40.0, 50.0])
    }

    func testTheLineToolDrawsInItsStyle() {
        var d = data([shape(1, "table", 0, 0, 240, 92, "a\nid\nb_id"), shape(2, "table", 400, 0, 240, 64, "b\nid")])
        Edits.addLine(&d, board: board, id: 9, from: (1, 2), to: (2, 1), a: [0, 0], b: [1, 1], color: [32, 32, 32],
                      style: BoardLineStyle(elbow: true, dashed: true, arrow: true))
        var l = bj(d)["lines"]![0]!
        XCTAssertEqual(l["start"], "many", "between table rows with no ends picked: many to one")
        XCTAssertEqual(l["end"], "one")
        XCTAssertNil(l["arrow"])
        XCTAssertEqual(l["elbow"], true)
        XCTAssertEqual(l["dashed"], true)
        Edits.addLine(&d, board: board, id: 10, from: (1, 0), to: (2, 0), a: [0, 0], b: [1, 1], color: [32, 32, 32],
                      style: BoardLineStyle(arrow: false, start: "one", end: "many"))
        l = bj(d)["lines"]![1]!
        XCTAssertEqual(l["start"], "one")
        XCTAssertEqual(l["end"], "many")
        XCTAssertNil(l["arrow"])
    }

    func testThePlusAddsAShapeJoinedLikeTheOthers() {
        var styled = line(9, 1, 2)
        styled["elbow"] = true
        styled["end"] = "many"
        var s1 = shape(1, "pill", 0, 0, 150, 64)
        s1["align"] = "left"
        s1["filled"] = true
        var d = data([s1, shape(2, "rect", 0, 200)], [styled])
        XCTAssertTrue(Edits.grow(&d, board: board, shape: 1, dir: 1, id: 20, lineId: 21))
        let b = view(d)
        let n = b.shapes.last!
        XCTAssertEqual(n.id, 20)
        XCTAssertEqual(n.kind, .pill)
        XCTAssertEqual(n.rect, CGRect(x: 210, y: 0, width: 150, height: 64), "a gap to the right, as big")
        XCTAssertFalse(n.filled, "empty, not filled")
        XCTAssertEqual(n.align, "left")
        let l = bj(d)["lines"]!.array!.last!
        XCTAssertEqual(l["from"]?.uint, 1)
        XCTAssertEqual(l["to"]?.uint, 20)
        XCTAssertEqual(l["elbow"], true, "like the line already on it")
        XCTAssertEqual(l["end"], "many")
        XCTAssertEqual(l["color"], [8, 128, 234])
        // with no line on it: an arrow in its colour
        var e = data([shape(1, "rect", 0, 0)])
        Edits.grow(&e, board: board, shape: 1, dir: 2, id: 20, lineId: 21)
        let el = bj(e)["lines"]![0]!
        XCTAssertEqual(el["arrow"], true)
        XCTAssertEqual(el["color"], [32, 32, 32])
        // a table's + adds a new table
        var t = data([shape(1, "table", 0, 0, 300, 92, "a\nid\nname")])
        Edits.grow(&t, board: board, shape: 1, dir: 1, id: 20, lineId: 21)
        XCTAssertEqual(view(t).shapes[1].text, WhiteboardShapes.newTable)
        XCTAssertEqual(view(t).shapes[1].size, [300, 64])
    }

    func testADroppedPlusJoinsTheShapeItIsLetGoOn() {
        var d = data([shape(1, "rect", 0, 0), shape(2, "table", 400, 0, 240, 92, "t\nid\nname")])
        XCTAssertEqual(Edits.growDrop(&d, board: board, shape: 1, at: CGPoint(x: 80, y: 40), id: 20, lineId: 21), .nothing, "over itself")
        XCTAssertEqual(Edits.growDrop(&d, board: board, shape: 1, at: CGPoint(x: 450, y: 36 + 28 + 5), id: 20, lineId: 21), .line)
        let l = bj(d)["lines"]![0]!
        XCTAssertEqual(l["to"]?.uint, 2)
        XCTAssertEqual(l["to_row"], 2, "the column row there")
        XCTAssertEqual(Edits.growDrop(&d, board: board, shape: 1, at: CGPoint(x: 100, y: 400), id: 22, lineId: 23), .shape)
        XCTAssertEqual(view(d).shapes.last!.rect, CGRect(x: 20, y: 360, width: 160, height: 80), "a new shape there")
    }

    func testANewColumnMakesATableTaller() {
        var d = data([shape(1, "table", 0, 0, 240, 64, "t\nid bigint PK")])
        XCTAssertEqual(Edits.addColumn(&d, board: board, shape: 1), 2)
        XCTAssertEqual(view(d).shapes[0].text, "t\nid bigint PK\n")
        XCTAssertEqual(view(d).shapes[0].size, [240, 92])
    }

    func testPickedThingsGoWithTheirLines() {
        let note: JSON = ["id": 50, "pos": [0.0, 0.0], "text": "n", "color": [1, 2, 3]]
        var d = data([shape(1, "rect", 0, 0), shape(2, "rect", 300, 0), shape(3, "rect", 600, 0)], [line(8, 1, 2), line(9, 2, 3)], notes: [note])
        Edits.deleteItems(&d, board: board, shapes: [1], lines: [9], notes: [50])
        XCTAssertEqual(view(d).shapes.map(\.id), [2, 3])
        XCTAssertTrue(view(d).lines.isEmpty)
        XCTAssertNil(bj(d)["lines"], "an empty list is left out")
        XCTAssertEqual(bj(d)["notes"], [])
        Edits.changeNote(&d, board: board, note: 50, size: [1, 1])
        XCTAssertEqual(view(d).notes.count, 0)
    }

    // MARK: templates

    func testTemplatesLayOutWhatTheMacLaysOut() {
        XCTAssertEqual(BoardTemplate.all.map(\.name), ["Organizational Chart", "Action Plan", "Customer Journey Map", "Flow Chart", "Root Cause Analysis", "Database Diagram"])
        var d = data([])
        let erd = BoardTemplate.all[5]
        let ids = (100..<UInt64(100 + erd.idsNeeded)).map { $0 }
        XCTAssertTrue(Edits.fillTemplate(&d, board: board, template: erd, ids: ids, translate: { "x" + $0 }))
        let b = view(d)
        XCTAssertEqual(b.shapes.map(\.kind), [.table, .table, .table])
        XCTAssertEqual(b.shapes[0].text.split(separator: "\n").first, "users", "names in a database are not translated")
        XCTAssertEqual(b.shapes[1].rect, CGRect(x: 380, y: 40, width: 240, height: 36 + 4 * 28))
        XCTAssertEqual(b.shapes[0].color, [0x2f, 0x6f, 0xeb])
        XCTAssertEqual(b.lines.map(\.from), [101, 101])
        XCTAssertEqual(b.lines.map(\.to), [102, 100])
        XCTAssertEqual(b.lines.map(\.fromRow), [2, 3])
        XCTAssertEqual(b.lines.map(\.toRow), [1, 1])
        XCTAssertEqual(b.lines.map(\.start), ["many", "many"])
        XCTAssertTrue(b.lines[0].elbow)
        // the fishbone: loose ends where the Mac puts them, labels translated
        var f = data([])
        let fish = BoardTemplate.all[4]
        Edits.fillTemplate(&f, board: board, template: fish, ids: (1...UInt64(fish.idsNeeded)).map { $0 }, translate: { "x" + $0 })
        let fb = view(f)
        XCTAssertEqual(fb.shapes[1].text, "xPeople")
        XCTAssertEqual(fb.shapes[1].kind, .text)
        XCTAssertEqual(fb.lines[0].from, 0)
        XCTAssertEqual(fb.lines[0].a, [20, 200])
        XCTAssertEqual(fb.lines[0].b, [725, 200], "the head's middle")
        XCTAssertEqual(fb.lines[1].b, [250, 200])
        XCTAssertTrue(fb.shapes[0].filled)
        // the journey: circles up and down a gap apart
        let (js, jl) = BoardTemplate.all[2].preview
        XCTAssertEqual(js.map(\.pos), [[40, 175], [230, 35], [420, 203], [610, 49], [800, 77]])
        XCTAssertTrue(jl.allSatisfy(\.dashed))
        // a new board from one is named after it
        var n = SampleWorkspace.make()
        let flow = BoardTemplate.all[3]
        Edits.addWhiteboard(&n, me: 1, id: 77, template: flow, ids: (1...UInt64(flow.idsNeeded)).map { $0 }, translate: { $0 == "Flow Chart" ? "순서도" : $0 })
        let nb = WorkspaceView(n).whiteboards(n).first { $0.id == 77 }!
        XCTAssertEqual(nb.name, "순서도")
        XCTAssertEqual(nb.shapes.map(\.kind), [.pill, .diamond, .rect])
        XCTAssertTrue(nb.lines.allSatisfy { $0.endLook == "arrow" })
    }

    // MARK: SQL

    func testAColumnLineReadsItsNameTypeAndKeys() {
        var c = WhiteboardShapes.parseColumn("team_id bigint FK -> teams.id")
        XCTAssertEqual(c.name, "team_id")
        XCTAssertEqual(c.kind, "bigint")
        XCTAssertTrue(c.fk && !c.pk)
        XCTAssertEqual(c.refersTable, "teams")
        XCTAssertEqual(c.refersColumn, "id")
        c = WhiteboardShapes.parseColumn("id uuid PK")
        XCTAssertTrue(c.pk)
        XCTAssertEqual(c.rest, "uuid")
        c = WhiteboardShapes.parseColumn("email varchar(255) UK NN")
        XCTAssertTrue(c.unique && c.notNull)
        XCTAssertEqual(c.kind, "varchar(255)")
        c = WhiteboardShapes.parseColumn("\u{AC15}\u{C0AC}_id (FK \u{2192} \u{AC15}\u{C0AC})")
        XCTAssertTrue(c.fk)
        XCTAssertEqual(c.refersTable, "\u{AC15}\u{C0AC}")
    }

    func testATableIsWrittenAsSQLWithItsJoinedColumns() {
        var members = shape(2, "table", 0, 0, 240, 120, "team_members\nuser_id bigint PK\nteam_id bigint PK FK\nrole")
        members["pos"] = [0.0, 0.0]
        let d = data([shape(1, "table", 400, 0, 240, 92, "teams\nid bigint PK\nname text NN"), members],
                     [line(3, 2, 1, rows: (2, 1))])
        let b = view(d)
        XCTAssertEqual(WhiteboardShapes.tableSQL(b.shapes[1], shapes: b.shapes, lines: b.lines),
                       "CREATE TABLE team_members (\n  user_id bigint,\n  team_id bigint REFERENCES teams(id),\n  role text,\n  PRIMARY KEY (user_id, team_id)\n);")
        XCTAssertEqual(WhiteboardShapes.tableSQL(b.shapes[0], shapes: b.shapes, lines: b.lines),
                       "CREATE TABLE teams (\n  id bigint PRIMARY KEY,\n  name text NOT NULL\n);", "the primary key end refers to nothing")
        XCTAssertTrue(WhiteboardShapes.boardSQL(shapes: b.shapes, lines: b.lines).hasPrefix("CREATE TABLE team_members"), "top first, then left")
        XCTAssertEqual(WhiteboardShapes.boardSQL(shapes: view(data([shape(1, "rect", 0, 0)])).shapes, lines: []), "")
    }

    // MARK: the clipboard

    func testCopiedItemsReadBack() {
        var a = shape(1, "rect", 0, 0, 100, 50, "A")
        a["future"] = "kept"
        let d = data([a, shape(2, "rect", 300, 0, 100, 50)], [line(9, 1, 2)])
        let clip = BoardClip(board: bj(d), shapes: [1], lines: [9])
        let c = BoardClip(text: clip.text)!
        XCTAssertTrue(clip.text.hasPrefix("workboard/whiteboard-items\n"))
        XCTAssertEqual(c.shapes.count, 1)
        XCTAssertEqual(c.shapes[0]["future"], "kept", "fields this app doesn't know go along")
        XCTAssertEqual(c.lines[0]["from"]?.uint, 1)
        XCTAssertNil(c.lines[0]["to"], "loose at 2")
        XCTAssertEqual(c.lines[0]["b"], [300.0, 25.0])
        XCTAssertNil(BoardClip(text: "plain words"))
    }

    func testWhatTheMacCopiedIsPastedWithNewIds() {
        // clip_text's output as the Mac writes it (serde, its fields' order)
        let mac = "workboard/whiteboard-items\n{\"shapes\":[{\"id\":5,\"kind\":\"table\",\"pos\":[0.0,0.0],\"size\":[240.0,64.0],\"text\":\"t\\nid bigint PK\",\"color\":[32,32,32]},{\"id\":6,\"kind\":\"rect\",\"pos\":[300.0,0.0],\"size\":[100.0,64.0],\"text\":\"\",\"color\":[8,128,234],\"filled\":true}],\"lines\":[{\"id\":7,\"from\":5,\"to\":6,\"a\":[0.0,0.0],\"b\":[0.0,0.0],\"color\":[32,32,32],\"from_row\":1,\"end\":\"many\"},{\"id\":8,\"from\":5,\"a\":[0.0,0.0],\"b\":[500.0,100.0],\"color\":[32,32,32],\"from_row\":1}]}"
        let clip = BoardClip(text: mac)!
        XCTAssertEqual(clip.bounds, CGRect(x: 0, y: 0, width: 500, height: 100))
        var d = data([shape(1, "rect", 0, 0)])
        var next: UInt64 = 100
        let (ss, ls) = Edits.paste(&d, board: board, clip: clip, at: CGPoint(x: 1000, y: 1000)) { next += 1; return next }
        XCTAssertEqual(ss, [101, 102])
        XCTAssertEqual(ls, [103, 104])
        let b = view(d)
        XCTAssertEqual(b.shapes[1].pos, [750, 950], "their middle where it was put")
        XCTAssertTrue(b.shapes[2].filled)
        XCTAssertEqual(b.lines[0].from, 101)
        XCTAssertEqual(b.lines[0].to, 102)
        XCTAssertEqual(b.lines[0].fromRow, 1)
        XCTAssertEqual(b.lines[0].endLook, "many")
        XCTAssertEqual(b.lines[1].to, 0)
        XCTAssertEqual(b.lines[1].b, [1250, 1050])
        // pasted again with no place: a little down and right of where they were
        Edits.paste(&d, board: board, clip: clip, at: nil) { next += 1; return next }
        XCTAssertEqual(view(d).shapes.last!.pos, [324, 24])
        // what this app writes, the Mac's fields all there
        let back = BoardClip(board: bj(d), shapes: [101, 102], lines: [103]).text
        for key in ["\"kind\":\"table\"", "\"size\":[240.0,64.0]", "\"from_row\":1", "\"color\":[32,32,32]"] {
            XCTAssertTrue(back.contains(key), key)
        }
    }

    // MARK: Undo

    func testUndoTakesBackMyStepsByIdAndRedoPutsThemBack() {
        var d = data([shape(1, "rect", 0, 0), shape(2, "rect", 300, 0)], [line(9, 1, 2)])
        var h = BoardUndo()
        func step(_ change: (inout JSON) -> Void) {
            let before = bj(d)
            change(&d)
            h.record(board, BoardUndo.diff(before: before, after: bj(d)))
        }
        func undo() { h.undone(board, Edits.applyBoardStep(&d, board: board, h.takeUndo(board) ?? [])) }
        func redo() { h.redone(board, Edits.applyBoardStep(&d, board: board, h.takeRedo(board) ?? [])) }
        step { Edits.placeShape(&$0, board: board, shape: 1, rect: CGRect(x: 10, y: 20, width: 200, height: 90)) }
        step { Edits.deleteItems(&$0, board: board, shapes: [2], lines: []) }
        step { Edits.addShape(&$0, board: board, id: 3, kind: .ellipse, at: [0, 0], color: [32, 32, 32]) }
        XCTAssertEqual(view(d).shapes.map(\.id), [1, 3])
        XCTAssertTrue(view(d).lines.isEmpty)
        undo()
        XCTAssertEqual(view(d).shapes.map(\.id), [1])
        undo()
        XCTAssertEqual(view(d).shapes.map(\.id), [1, 2], "the deleted shape back where it was")
        XCTAssertEqual(view(d).lines.map(\.id), [9], "with its line")
        // a teammate writes in shape 1 meanwhile: Undo of my resize keeps it
        _ = d.tryUpdateItem(at: "extra.whiteboards", id: board) { b in b.updateItem(at: "shapes", id: 1) { $0["text"] = "theirs" }; return true }
        undo()
        XCTAssertEqual(view(d).shapes[0].rect, CGRect(x: 0, y: 0, width: 160, height: 80))
        XCTAssertEqual(view(d).shapes[0].text, "theirs")
        XCTAssertFalse(h.canUndo(board))
        redo()
        redo()
        XCTAssertEqual(view(d).shapes[0].rect, CGRect(x: 10, y: 20, width: 200, height: 90))
        XCTAssertEqual(view(d).shapes.map(\.id), [1])
        // a new step forgets what Redo could put back
        step { Edits.styleShape(&$0, board: board, shape: 1, filled: true) }
        XCTAssertFalse(h.canRedo(board))
        // a thing a teammate took away stays away
        step { Edits.styleShape(&$0, board: board, shape: 1, color: [8, 128, 234]) }
        Edits.deleteShape(&d, board: board, shape: 1)
        undo()
        XCTAssertTrue(view(d).shapes.isEmpty)
        XCTAssertFalse(h.canRedo(board), "nothing changed, nothing to redo")
    }

    func testAnEraserSwipeIsOneStepAndStrokesComeBackInPlace() {
        var d = data([])
        for k in 0..<3 { Edits.addStroke(&d, board: board, points: [[Double(k), 0]], color: [32, 32, 32], width: 2.5) }
        Sync.fillBoardIds(&d)
        let ids = view(d).strokes.map(\.id)
        var h = BoardUndo()
        for (n, id) in [ids[0], ids[2]].enumerated() {
            let before = bj(d)
            Edits.eraseStroke(&d, board: board, stroke: id)
            h.record(board, BoardUndo.diff(before: before, after: bj(d)), merge: n > 0)
        }
        XCTAssertEqual(view(d).strokes.map(\.id), [ids[1]])
        h.undone(board, Edits.applyBoardStep(&d, board: board, h.takeUndo(board)!))
        XCTAssertEqual(view(d).strokes.map(\.id), ids, "both back, each in its place")
        XCTAssertFalse(h.canUndo(board))
        h.redone(board, Edits.applyBoardStep(&d, board: board, h.takeRedo(board)!))
        XCTAssertEqual(view(d).strokes.map(\.id), [ids[1]])
    }

    func testOnlyTheLastStepsAreKept() {
        var h = BoardUndo()
        for k in 0..<(BoardUndo.max + 5) { h.record(board, [.remove(list: "shapes", id: UInt64(k + 1))]) }
        h.record(1, [.remove(list: "shapes", id: 9)])
        XCTAssertEqual(h.undo.filter { $0.board == board }.count, BoardUndo.max)
        XCTAssertEqual(h.undo.first?.step, [.remove(list: "shapes", id: 6)])
        h.forget(board)
        XCTAssertEqual(h.undo.count, 1)
    }
}
