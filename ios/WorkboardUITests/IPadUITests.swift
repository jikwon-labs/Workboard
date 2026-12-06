// UI tests for the iPad's wide window (WideViews.swift): Home as a sidebar,
// the lists in the middle and what was opened from them on the right; the
// rows' menus; the huddle in a panel beside the work. They run on an iPad
// simulator, held in landscape so all three columns show (the fake servers
// as in UITestSupport.swift), and skip on an iPhone, whose one stack the
// other tests cover.

import UIKit
import XCTest

final class IPadUITests: WorkboardUITestCase {
    override func setUpWithError() throws {
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .pad, "the wide window is an iPad's")
        continueAfterFailure = false
        XCUIDevice.shared.orientation = .landscapeLeft
    }

    override func tearDown() {
        XCUIDevice.shared.orientation = .portrait
    }

    func testSidebarListAndConversationSideBySide() {
        let a = launchFresh(["-wbOpen", "chats"])
        // the sidebar (Home's places), the list, and nothing open yet
        XCTAssertTrue(a.buttons["place-chats"].waitForExistence(timeout: 10))
        XCTAssertTrue(a.descendants(matching: .any)["nothingOpen"].exists)
        let general = a.buttons["channel-301"]
        waitEnabled(general)
        general.tap()
        // the conversation on the right, the list and the sidebar still there
        XCTAssertTrue(a.textViews["composer"].waitForExistence(timeout: 5) || a.textFields["composer"].exists)
        XCTAssertFalse(a.descendants(matching: .any)["nothingOpen"].exists)
        XCTAssertTrue(a.buttons["channel-302"].isHittable, "the list stays beside it")
        XCTAssertTrue(a.buttons["place-chats"].isHittable, "and the sidebar")
        // another row replaces it: nothing to go back to on the right
        a.buttons["channel-302"].tap()
        XCTAssertTrue(a.navigationBars.staticTexts["#design"].waitForExistence(timeout: 5))
        XCTAssertFalse(a.navigationBars.staticTexts["#general"].exists)
        // a place in the sidebar starts over in the middle
        a.buttons["place-docs"].tap()
        XCTAssertTrue(a.buttons["doc-401"].waitForExistence(timeout: 5))
        XCTAssertTrue(a.descendants(matching: .any)["nothingOpen"].waitForExistence(timeout: 5))
    }

    func testTaskOpenedAloneShowsItsListBesideIt() {
        // a reminder or a link opens a task by itself
        let a = launchFresh(["-wbOpen", "task:203"])
        XCTAssertTrue(a.buttons["task-203"].waitForExistence(timeout: 10), "its list in the middle")
        XCTAssertTrue(a.buttons["task-204"].exists)
        XCTAssertTrue(a.buttons["statusMenu"].exists, "the task on the right")
    }

    func testAListAloneHasTheRoomUntilATaskOpens() {
        let a = launchFresh(["-wbOpen", "list:100:111"])
        // nothing open from it: the list takes the right column's room too,
        // wide enough for its fields as columns, the sidebar beside it
        XCTAssertTrue(a.buttons["cell-Status-202"].waitForExistence(timeout: 10))
        XCTAssertFalse(a.descendants(matching: .any)["nothingOpen"].exists)
        XCTAssertTrue(a.buttons["place-chats"].isHittable)
        a.buttons["task-202"].tap()
        // a task opened from it: three columns again, the list in the middle
        XCTAssertTrue(a.buttons["statusMenu"].waitForExistence(timeout: 5), "the task on the right")
        XCTAssertTrue(a.buttons["task-201"].isHittable, "its list beside it")
        XCTAssertTrue(a.buttons["place-chats"].isHittable, "and the sidebar")
        XCTAssertFalse(a.buttons["cell-Status-202"].exists, "the middle column is too narrow for columns")
    }

    func testTaskRowMenuChangesItWithoutOpeningIt() {
        let a = launchFresh(["-wbOpen", "today"])
        let row = a.buttons["task-202"]
        waitEnabled(row)
        row.press(forDuration: 1)
        // the Mac's right-click menu: status, priority, due date, complete...
        XCTAssertTrue(a.buttons["Open in New Window"].waitForExistence(timeout: 5))
        XCTAssertTrue(a.buttons["Copy link"].exists)
        a.buttons["Priority"].tap()
        a.buttons["Low"].tap()
        // still in the list, nothing opened
        XCTAssertTrue(a.descendants(matching: .any)["nothingOpen"].waitForExistence(timeout: 5))
        row.press(forDuration: 1)
        a.buttons["Copy link"].tap()
        // iOS 27 doesn't let the test read what the app copied ("Operation
        // not authorized"): the app pastes it into its own search field
        a.buttons["quickFind"].tap()
        let field = a.searchFields.firstMatch
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        field.tap()
        field.press(forDuration: 1.2)
        let paste = a.menuItems["Paste"].exists ? a.menuItems["Paste"] : a.buttons["Paste"]
        XCTAssertTrue(paste.waitForExistence(timeout: 5), "edit menu")
        paste.tap()
        let pasted = XCTNSPredicateExpectation(predicate: NSPredicate(format: "value == %@", "workboard://task/202"), object: field)
        XCTAssertEqual(XCTWaiter().wait(for: [pasted], timeout: 5), .completed, "copied \(field.value ?? "nil")")
    }

    func testConversationRowMenu() {
        let a = launchFresh(["-wbOpen", "chats"])
        let row = a.buttons["channel-301"]
        waitEnabled(row)
        row.press(forDuration: 1)
        XCTAssertTrue(a.buttons["Open in New Window"].waitForExistence(timeout: 5))
    }

    func testDocOpensInANewWindow() {
        let a = launchFresh(["-wbOpen", "docs"])
        let row = a.buttons["doc-401"]
        waitEnabled(row)
        row.press(forDuration: 1)
        a.buttons["Open in New Window"].tap()
        // the new window shows the doc alone (its sidebar and list a tap away)
        let windows = expectation(for: NSPredicate(format: "count >= 2"), evaluatedWith: a.windows)
        wait(for: [windows], timeout: 10)
    }

    func testNewItemIsAPopoverByTheButton() {
        let a = launchFresh(["-wbOpen", "today"])
        let plus = a.buttons["newItemButton"]
        waitEnabled(plus)
        plus.tap()
        let name = a.textViews["newItemName"].exists ? a.textViews["newItemName"] : a.textFields["newItemName"]
        XCTAssertTrue(name.waitForExistence(timeout: 5))
        XCTAssertTrue(a.popovers.firstMatch.exists, "a popover, not a sheet over the whole window")
    }

    func testTaskPickersArePopoversByTheirButtons() {
        let a = launchFresh(["-wbOpen", "task:203"])
        let more = a.buttons["taskMoreMenu"]
        waitEnabled(more)
        more.tap()
        a.buttons["moveTaskButton"].tap()
        XCTAssertTrue(a.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'pickList-'")).firstMatch.waitForExistence(timeout: 5))
        XCTAssertTrue(a.popovers.firstMatch.exists, "Move to by the More button, not a sheet")
        a.buttons["Cancel"].firstMatch.tap()
        wait(for: [expectation(for: NSPredicate(format: "exists == false"), evaluatedWith: a.popovers.firstMatch)], timeout: 5)
        // the due date's calendar by its row
        a.buttons["dueButton"].tap()
        XCTAssertTrue(a.buttons["dueSet"].waitForExistence(timeout: 5))
        XCTAssertTrue(a.popovers.firstMatch.exists)
    }

    func testHuddleSitsBesideTheWork() {
        // a server with calls but no LiveKit: joining fails, in the panel
        let a = launchApp(["-wbReset", "YES", "-wbServer", signInServer])
        join(a, member: 2, email: "alex@example.test", password: "alex-password-1")
        a.buttons["place-chats"].tap()
        a.buttons["channel-301"].tap()
        let huddle = a.buttons["huddleButton"]
        _ = huddle.waitForExistence(timeout: 5)
        huddle.tap()
        XCTAssertTrue(a.descendants(matching: .any)["callFailed"].waitForExistence(timeout: 30))
        // the work stays usable beside it: the list and the conversation (the
        // panel leaves less than all three columns need, so the sidebar is
        // a tap away as in portrait)
        XCTAssertTrue(a.buttons["channel-302"].isHittable)
        XCTAssertTrue(a.textViews["composer"].exists || a.textFields["composer"].exists)
        XCTAssertTrue(a.buttons["huddleNewWindow"].exists, "it can have a window of its own")
        a.buttons["callClose"].tap()
    }
}
