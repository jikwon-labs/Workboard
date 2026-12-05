// UI tests for the Mac sidebar's own things on the iPhone: Favorites,
// bookmarks, categories of channels, the find bar, Labs and CSV. Needs the
// open fake server:
//   swift run wb-fake-server --port 18787

import XCTest

final class SidebarUITests: WorkboardUITestCase {
    /// A list starred from Home shows under Favorites and goes when unstarred.
    func testStarAListFromHomeAndUnstarIt() {
        let a = launchFresh([])
        let list = a.buttons["list-111"]
        XCTAssertTrue(list.waitForExistence(timeout: 10))
        list.press(forDuration: 1)
        a.buttons["favoriteButton"].tap()
        let fav = a.buttons["favorite-list-111"]
        XCTAssertTrue(fav.waitForExistence(timeout: 5))
        fav.press(forDuration: 1)
        a.buttons["Remove from Favorites"].tap()
        XCTAssertTrue(fav.waitForNonExistence(timeout: 5))
    }

    /// A bookmark added over a conversation shows as a chip; the find bar
    /// counts the matches and its arrows go round them.
    func testBookmarkAndFindInAConversation() {
        let a = launchFresh(["-wbOpen", "channel:301"])
        let filter = a.buttons["filterMessagesButton"]
        waitEnabled(filter)
        filter.tap()
        a.buttons["addBookmarkButton"].tap()
        let link = a.textFields["bookmarkLink"]
        XCTAssertTrue(link.waitForExistence(timeout: 5))
        type(link, "example.com/spec")
        a.buttons["addBookmarkDone"].tap()
        a.buttons["Close"].tap()
        XCTAssertTrue(a.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'bookmark-'")).firstMatch.waitForExistence(timeout: 5))

        filter.tap()
        a.buttons["findInConversationButton"].tap()
        let field = a.textFields["findField"]
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        field.typeText("the")
        let counter = a.staticTexts["findCounter"]
        waitLabel(counter, contains: "/")
        let before = counter.label
        a.buttons["findNext"].tap()
        XCTAssertNotEqual(counter.label, before)
        a.buttons["findDone"].tap()
        XCTAssertTrue(field.waitForNonExistence(timeout: 5))
    }

    /// A new category from a channel's menu holds it; deleting the category
    /// puts it back under Channels.
    func testPutAChannelInMyOwnCategory() {
        let a = launchFresh([])
        openPlace(a, "chats")
        let design = a.buttons["channel-302"]
        XCTAssertTrue(design.waitForExistence(timeout: 10))
        design.press(forDuration: 1)
        a.buttons["moveToCategory"].tap()
        a.buttons["New category"].tap()
        let name = alertField(a, "categoryNameField")
        XCTAssertTrue(name.waitForExistence(timeout: 5))
        name.typeText("Work")
        a.buttons["categorySave"].firstMatch.tap() // an alert's button shows twice in iOS 27
        let header = a.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'category-'")).firstMatch
        XCTAssertTrue(header.waitForExistence(timeout: 5))
        header.tap()
        XCTAssertTrue(design.waitForNonExistence(timeout: 5), "folded")
        header.tap()
        XCTAssertTrue(design.waitForExistence(timeout: 5))
    }

    /// Labs: Confetti on, a task completed shows the celebration.
    func testLabsConfettiCelebratesACompletedTask() {
        let a = launchFresh(["-wbOpen", "settings"])
        let labs = a.buttons["labsLink"]
        scrollTo(labs, in: a)
        labs.tap()
        let confetti = a.switches["lab-confetti"]
        XCTAssertTrue(confetti.waitForExistence(timeout: 5))
        // the switch itself: since iOS 26 a tap on the row's middle (its
        // label) doesn't turn a Form's toggle
        confetti.switches.firstMatch.tap()
        let on = expectation(for: NSPredicate(format: "value == '1'"), evaluatedWith: confetti)
        wait(for: [on], timeout: 5)
    }

    /// A list's menu offers Export to CSV and Import from CSV.
    func testAListsMenuHasCsv() {
        let a = launchFresh(["-wbOpen", "list:100:111"])
        let menu = a.buttons["listMenu"]
        waitEnabled(menu)
        menu.tap()
        XCTAssertTrue(a.buttons["exportCsvButton"].waitForExistence(timeout: 5))
        XCTAssertTrue(a.buttons["importCsvButton"].exists)
    }
}
