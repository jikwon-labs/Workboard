import CoreGraphics
import XCTest
@testable import WorkboardKit
import WorkboardFakeServer

/// Pictures and PDF pages on a whiteboard, as the Mac app puts them there
/// (src/app/more/wb_images.rs and its tests).
final class WhiteboardPictureTests: XCTestCase {
    private let board: UInt64 = 850
    private let sha = String(repeating: "ab", count: 32)

    private func data() -> JSON {
        var d = SampleWorkspace.make()
        Edits.addWhiteboard(&d, me: 1, id: board)
        return d
    }

    private func view(_ d: JSON) -> WhiteboardView { WorkspaceView(d).whiteboards(d).first { $0.id == board }! }

    func testABigPictureIsFitAndASmallOneKeepsItsSize() {
        XCTAssertEqual(WhiteboardPictures.size(w: 4000, h: 3000, fit: 480), [480, 360])
        XCTAssertEqual(WhiteboardPictures.size(w: 1000, h: 2000, fit: 480), [240, 480])
        XCTAssertEqual(WhiteboardPictures.size(w: 200, h: 100, fit: 480), [200, 100])
        XCTAssertEqual(WhiteboardPictures.size(w: 4000, h: 10, fit: 480), [480, 24])
        XCTAssertEqual(WhiteboardPictures.size(w: 0, h: 0, fit: 480), [288, 216])
    }

    func testPicturesGoOnAsImageShapesLaidOutFromThePoint() {
        var d = data()
        let pics = [
            BoardPicture(file: sha, name: "Plan 1.png", w: 1600, h: 800, page: true),
            BoardPicture(file: String(repeating: "cd", count: 32), name: "Plan 2.png", w: 800, h: 1600, page: true),
        ]
        XCTAssertTrue(Edits.addPictures(&d, board: board, pictures: pics, ids: [901, 902], at: [300, 250]))
        let shapes = view(d).shapes
        XCTAssertEqual(shapes.map(\.kind), [.image, .image])
        XCTAssertEqual(shapes.map(\.text), ["Plan 1.png", "Plan 2.png"], "the names, for older apps")
        XCTAssertEqual(shapes[0].file, sha)
        XCTAssertTrue(shapes[0].isPicture)
        XCTAssertEqual(shapes[0].size, [560, 280], "a page goes on a little larger")
        XCTAssertEqual(shapes[0].pos, [300 - 280, 250 - 140], "the first one's middle on the point")
        XCTAssertEqual(shapes[1].pos, [300 - 280 + 560 + 24, 250 - 140], "the next beside it")
        // the saved shape is the Mac's WbShape
        let saved = WhiteboardView.json(d, board)!["shapes"]!.array![0]
        XCTAssertEqual(saved["kind"]?.string, "image")
        XCTAssertEqual(saved["file"]?.string, sha)
    }

    func testAFullRowStartsAnother() {
        let sizes = Array(repeating: [100.0, 50.0], count: 6)
        let places = WhiteboardPictures.layout(sizes, anchor: [0, 0])
        XCTAssertEqual(places[4], [-50 + 4 * 124, -25])
        XCTAssertEqual(places[5], [-50, -25 + 50 + 24], "the sixth under the first")
    }

    func testAPictureKeepsItsShapeWhenResized() {
        var d = data()
        Edits.addPictures(&d, board: board, pictures: [BoardPicture(file: sha, name: "a.png", w: 400, h: 200)], ids: [901], at: [200, 100])
        let s = view(d).shapes[0]
        // the bottom right corner pulled right and a little down
        let r = WhiteboardShapes.resized(s, corner: 2, to: CGPoint(x: s.rect.maxX + 100, y: s.rect.maxY + 10))
        XCTAssertEqual(r.origin, s.rect.origin, "the opposite corner stays")
        XCTAssertEqual(r.width / r.height, 2, accuracy: 0.001)
        XCTAssertEqual(r.width, 500, accuracy: 0.001)
    }

    func testThePlusOnAPictureAddsABoxNotAnotherPicture() {
        var d = data()
        Edits.addPictures(&d, board: board, pictures: [BoardPicture(file: sha, name: "a.png", w: 400, h: 200)], ids: [901], at: [200, 100])
        XCTAssertTrue(Edits.grow(&d, board: board, shape: 901, dir: 1, id: 902, lineId: 903))
        let added = view(d).shapes.first { $0.id == 902 }!
        XCTAssertEqual(added.kind, .rect)
        XCTAssertEqual(added.file, "")
        XCTAssertEqual(view(d).lines.count, 1, "joined to the picture")
    }

    func testAFileNameThatIsNotAShaIsNotFetched() {
        var d = data()
        Edits.addPictures(&d, board: board, pictures: [BoardPicture(file: "../../etc/passwd", name: "x.png", w: 1, h: 1)], ids: [901], at: [0, 0])
        XCTAssertEqual(view(d).shapes[0].file, "")
        XCTAssertFalse(view(d).shapes[0].isPicture)
    }

    func testOnlyPicturesAndPdfsGoOnABoard() {
        XCTAssertTrue(WhiteboardPictures.takes("Plan.PDF"))
        XCTAssertTrue(WhiteboardPictures.takes("IMG_1.HEIC"))
        XCTAssertFalse(WhiteboardPictures.takes("notes.docx"))
        XCTAssertFalse(BoardShape.Kind.drawable.contains(.image), "the Shape tool doesn't offer pictures")
    }
}
