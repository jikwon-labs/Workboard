// UI tests for a space's Color & Icon, as on the Mac. Needs the open fake
// server:
//   swift run wb-fake-server --port 18787

import XCTest

final class SpaceLookUITests: WorkboardUITestCase {
    /// From the space's menu: a symbol and a colour take at once, and the
    /// letter comes back.
    func testPickAnIconAndAColourForASpace() {
        let a = launchFresh([])
        let header = a.buttons["space-100"]
        XCTAssertTrue(header.waitForExistence(timeout: 10))
        header.tap()
        let menu = a.buttons["spaceMenu"]
        waitEnabled(menu)
        menu.tap()
        a.buttons["spaceLookButton"].tap()

        let heart = a.buttons["spaceIcon-5"]
        XCTAssertTrue(heart.waitForExistence(timeout: 5))
        heart.tap()
        let picked = expectation(for: NSPredicate(format: "isSelected == true"), evaluatedWith: heart)
        wait(for: [picked], timeout: 5)
        let green = a.buttons["spaceColor-5"]
        green.tap()
        let coloured = expectation(for: NSPredicate(format: "isSelected == true"), evaluatedWith: green)
        wait(for: [coloured], timeout: 5)

        let letter = a.buttons["spaceIcon-0"]
        letter.tap()
        let back = expectation(for: NSPredicate(format: "isSelected == true"), evaluatedWith: letter)
        wait(for: [back], timeout: 5)
        XCTAssertFalse(heart.isSelected)
        a.buttons["spaceLookDone"].tap()
        XCTAssertTrue(menu.waitForExistence(timeout: 5), "back on the space")
    }
}
