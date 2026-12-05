import CoreGraphics
import XCTest
@testable import WorkboardKit
import WorkboardFakeServer

/// Shapes and lines read and laid out as the Mac app does
/// (src/app/more/wb_shapes.rs `line_path`, wb_erd.rs).
final class WhiteboardShapeTests: XCTestCase {
    private func shape(_ id: UInt64, _ kind: String, _ x: Double, _ y: Double, _ w: Double, _ h: Double, _ text: String = "") -> JSON {
        ["id": .id(id), "kind": .string(kind), "pos": [.double(x), .double(y)], "size": [.double(w), .double(h)],
         "text": .string(text), "color": [.int(32), .int(32), .int(32)]]
    }

    private func line(_ id: UInt64, _ from: UInt64, _ to: UInt64, elbow: Bool = false, rows: (Int, Int) = (0, 0)) -> JSON {
        var l: JSON = ["id": .id(id), "from": .id(from), "to": .id(to), "a": [.double(0), .double(0)],
                       "b": [.double(500), .double(500)], "color": [.int(32), .int(32), .int(32)], "elbow": .bool(elbow)]
        if rows.0 > 0 { l["from_row"] = .int(Int64(rows.0)) }
        if rows.1 > 0 { l["to_row"] = .int(Int64(rows.1)) }
        return l
    }

    private func board(_ shapes: [JSON], _ lines: [JSON]) -> WhiteboardView {
        var d = SampleWorkspace.make()
        Edits.addWhiteboard(&d, me: 1, id: 840)
        var bs = d.at("extra.whiteboards")!.array!
        bs[0]["shapes"] = .array(shapes)
        bs[0]["lines"] = .array(lines)
        d.set("extra.whiteboards", .array(bs))
        return WorkspaceView(d).whiteboards(d)[0]
    }

    private func pts(_ p: [CGPoint]) -> [[Double]] { p.map { [Double($0.x), Double($0.y)] } }

    func testShapesAndLinesAreReadWithEveryField() {
        var t = shape(3, "table", 0, 0, 240, 92, "users\nid bigint PK\nteam_id bigint FK -> teams.id")
        t["filled"] = true
        t["align"] = "left"
        var l = line(9, 3, 4)
        l["dashed"] = true
        l["end"] = "many"
        l["text"] = "has"
        let b = board([t, shape(4, "hexagon", 400, 0, 100, 50)], [l])
        XCTAssertEqual(b.shapes.map(\.kind), [.table, .rect], "an unknown kind is drawn as a box")
        XCTAssertTrue(b.shapes[0].filled)
        XCTAssertEqual(b.shapes[0].align, "left")
        XCTAssertEqual(b.lines[0].endLook, "many")
        XCTAssertEqual(b.lines[0].startLook, "")
        XCTAssertTrue(b.lines[0].dashed)
        XCTAssertEqual(b.lines[0].text, "has")
        XCTAssertEqual(b.shapeCount, 2)
    }

    func testLinesMeetTheSidesFacingEachOther() {
        // side by side: right side to left side, at the middles' height
        let side = board([shape(1, "rect", 0, 0, 100, 60), shape(2, "rect", 300, 0, 100, 60)], [line(9, 1, 2)])
        XCTAssertEqual(pts(WhiteboardShapes.linePath(side.lines[0], side.shapes)), [[100, 30], [300, 30]])
        // one wholly above the other, however far sideways: bottom to top
        let org = board([shape(1, "rect", 0, 0, 100, 60), shape(2, "rect", 400, 160, 100, 60)], [line(9, 1, 2, elbow: true)])
        XCTAssertEqual(pts(WhiteboardShapes.linePath(org.lines[0], org.shapes)), [[50, 60], [50, 110], [450, 110], [450, 160]],
                       "an elbow line turns halfway down")
        // going up
        let up = board([shape(1, "rect", 0, 300, 100, 60), shape(2, "rect", 0, 0, 100, 60)], [line(9, 1, 2)])
        XCTAssertEqual(pts(WhiteboardShapes.linePath(up.lines[0], up.shapes)), [[50, 300], [50, 60]])
        // a loose end: its own point
        var loose = line(9, 1, 0)
        loose["b"] = [.double(400), .double(30)]
        let l = board([shape(1, "rect", 0, 0, 100, 60)], [loose])
        XCTAssertEqual(pts(WhiteboardShapes.linePath(l.lines[0], l.shapes)), [[100, 30], [400, 30]])
    }

    func testLinesBetweenTableRowsMeetTheRows() {
        let users = "users\nid bigint PK\nteam_id bigint FK"
        let teams = "teams\nid bigint PK"
        // side by side: from row 2 of users to row 1 of teams
        let b = board([shape(1, "table", 0, 0, 240, 92, users), shape(2, "table", 400, 0, 240, 64, teams)],
                      [line(9, 1, 2, rows: (2, 1))])
        XCTAssertEqual(pts(WhiteboardShapes.linePath(b.lines[0], b.shapes)), [[240, 78], [400, 50]])
        // one above the other: out of both right sides and round
        let s = board([shape(1, "table", 0, 0, 240, 92, users), shape(2, "table", 0, 200, 240, 64, teams)],
                      [line(9, 1, 2, rows: (2, 1))])
        XCTAssertEqual(pts(WhiteboardShapes.linePath(s.lines[0], s.shapes)), [[240, 78], [270, 78], [270, 250], [240, 250]])
        XCTAssertEqual(WhiteboardShapes.rowAt(b.shapes[0], CGPoint(x: 10, y: 70)), 2)
        XCTAssertEqual(WhiteboardShapes.rowAt(b.shapes[0], CGPoint(x: 10, y: 20)), 0, "the name band")
        XCTAssertEqual(WhiteboardShapes.tableHeight(users), 92)
        XCTAssertEqual(WhiteboardShapes.tableHeight("empty"), 64, "one empty row")
    }

    func testAColumnLineReadsItsNameAndKeys() {
        let c = WhiteboardShapes.parseColumn("team_id bigint FK NN -> teams.id")
        XCTAssertEqual(c.name, "team_id")
        XCTAssertTrue(c.fk)
        XCTAssertFalse(c.pk)
        XCTAssertEqual(c.rest, "bigint \u{2192} teams.id")
        XCTAssertTrue(WhiteboardShapes.parseColumn("email text unique").unique)
    }

    func testThePathsMiddleIsHalfwayAlongIt() {
        let m = WhiteboardShapes.pathMiddle([CGPoint(x: 0, y: 0), CGPoint(x: 0, y: 100), CGPoint(x: 100, y: 100)])
        XCTAssertEqual([m.x, m.y], [0, 100])
        XCTAssertEqual(WhiteboardShapes.distance(CGPoint(x: 50, y: 10), to: [CGPoint(x: 0, y: 0), CGPoint(x: 100, y: 0)]), 10)
    }

    func testShapesAndLinesAreAddedChangedAndDeleted() {
        var d = SampleWorkspace.make()
        Edits.addWhiteboard(&d, me: 1, id: 840)
        XCTAssertTrue(Edits.addShape(&d, board: 840, id: 701, kind: .diamond, at: [100, 100], color: [8, 128, 234]))
        XCTAssertTrue(Edits.addShape(&d, board: 840, id: 702, kind: .table, at: [400, 100], color: [8, 128, 234]))
        var b = WorkspaceView(d).whiteboards(d)[0]
        XCTAssertEqual(b.shapes[0].rect, CGRect(x: 25, y: 45, width: 150, height: 110), "centred where it was put")
        XCTAssertEqual(b.shapes[1].text, "table_name\nid bigint PK")
        XCTAssertEqual(b.shapes[1].size, [240, 64])
        // a table grows with its columns
        XCTAssertTrue(Edits.updateShape(&d, board: 840, shape: 702, text: "users\nid bigint PK\nname text"))
        XCTAssertTrue(Edits.updateShape(&d, board: 840, shape: 701, pos: [0, 0], filled: true))
        b = WorkspaceView(d).whiteboards(d)[0]
        XCTAssertEqual(b.shapes[1].size, [240, 92])
        XCTAssertEqual(b.shapes[0].pos, [0, 0])
        XCTAssertTrue(b.shapes[0].filled)
        // a line between two table rows is "many to one"; otherwise an arrow
        XCTAssertTrue(Edits.addLine(&d, board: 840, id: 703, from: (701, 0), to: (702, 0), a: [0, 0], b: [0, 0], color: [32, 32, 32]))
        XCTAssertTrue(Edits.addShape(&d, board: 840, id: 704, kind: .table, at: [400, 400], color: [32, 32, 32]))
        XCTAssertTrue(Edits.addLine(&d, board: 840, id: 705, from: (702, 2), to: (704, 1), a: [0, 0], b: [0, 0], color: [32, 32, 32]))
        XCTAssertTrue(Edits.updateLine(&d, board: 840, line: 703, text: "yes"))
        b = WorkspaceView(d).whiteboards(d)[0]
        XCTAssertEqual(b.lines.map(\.endLook), ["arrow", "one"])
        XCTAssertEqual(b.lines[1].startLook, "many")
        XCTAssertEqual(b.lines[0].text, "yes")
        // deleting a shape takes its lines with it
        XCTAssertTrue(Edits.deleteShape(&d, board: 840, shape: 702))
        b = WorkspaceView(d).whiteboards(d)[0]
        XCTAssertEqual(b.shapes.map(\.id), [701, 704])
        XCTAssertTrue(b.lines.isEmpty)
        XCTAssertNil(d.at("extra.whiteboards")!.array![0]["lines"], "left out when empty, as the Mac app writes it")
        XCTAssertFalse(Edits.deleteLine(&d, board: 840, line: 703))
    }
}
