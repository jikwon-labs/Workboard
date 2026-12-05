import XCTest
@testable import WorkboardKit

/// The whiteboard library's All / My / Favorites and its name search, as
/// the Mac's wb_in_filter and wb_sidebar_boards pick boards.
final class WhiteboardListTests: XCTestCase {
    private func boards() -> [WhiteboardView] {
        let j: JSON = ["extra": ["whiteboards": [
            ["id": .id(1), "name": "Roadmap", "strokes": [], "notes": [], "owner": .id(7)],
            ["id": .id(2), "name": "Team retro", "strokes": [], "notes": [], "owner": .id(8)],
            ["id": .id(3), "name": "Old sketch", "strokes": [], "notes": []],
        ]]]
        return (j.at("extra.whiteboards")?.array ?? []).map(WhiteboardView.init)
    }

    func testMineCountsBoardsWithNoOwner() {
        let shown = BoardFilter.mine.shown(boards(), query: "", me: 7, starred: [])
        XCTAssertEqual(shown.map(\.id), [1, 3])
        XCTAssertEqual(BoardFilter.all.shown(boards(), query: "", me: 7, starred: []).map(\.id), [1, 2, 3])
    }

    func testFavoritesUseTheMacsStarKey() {
        XCTAssertEqual(BoardFilter.starKey(2), "wb:2")
        // a doc starred with the same id isn't a starred board
        let shown = BoardFilter.favorites.shown(boards(), query: "", me: 7, starred: ["wb:2", "doc:1"])
        XCTAssertEqual(shown.map(\.id), [2])
    }

    func testSearchIsAnyCaseAndTrimmed() {
        XCTAssertEqual(BoardFilter.all.shown(boards(), query: "  RETRO ", me: 7, starred: []).map(\.id), [2])
        XCTAssertEqual(BoardFilter.mine.shown(boards(), query: "retro", me: 7, starred: []).map(\.id), [])
        XCTAssertEqual(BoardFilter.all.emptyText(searching: true), "No whiteboard has that name")
        XCTAssertEqual(BoardFilter.all.emptyText(searching: false), "No whiteboards yet")
    }
}
