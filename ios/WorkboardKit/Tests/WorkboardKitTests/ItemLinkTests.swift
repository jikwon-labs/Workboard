import XCTest
@testable import WorkboardKit

final class ItemLinkTests: XCTestCase {
    func testAWhiteboardLinkIsReadBackAsTheMacWritesIt() {
        XCTAssertEqual(ItemLink.parse("workboard://whiteboard/42"), .whiteboard(42))
        XCTAssertEqual(ItemLink.parse("  WORKBOARD://Whiteboard/7/  "), .whiteboard(7))
        XCTAssertEqual(ItemLink.parse("workboard://whiteboard/8."), .whiteboard(8))
        XCTAssertEqual(ItemLink.whiteboard(1838994293429845).url, "workboard://whiteboard/1838994293429845")
        XCTAssertEqual(ItemLink.parse(ItemLink.whiteboard(9).url), .whiteboard(9))
    }

    func testOtherTextIsNotAnItemLink() {
        XCTAssertNil(ItemLink.parse("workboard://whiteboard"))
        XCTAssertNil(ItemLink.parse("workboard://whiteboard/abc"))
        XCTAssertNil(ItemLink.parse("workboard://whiteboard/1/2"))
        XCTAssertNil(ItemLink.parse("https://whiteboard/1"))
        XCTAssertNil(ItemLink.parse("workboard://join?server=a&code=AB12"))
        // and an item link is not an invite
        XCTAssertNil(InviteLink.parse("workboard://whiteboard/1"))
    }
}
