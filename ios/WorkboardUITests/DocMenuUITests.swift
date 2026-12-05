// UI tests for a doc's ⋯ menu rows the Mac has too: Copy link, Export as
// Markdown and Duplicate, and an empty page opening for writing. Needs the
// open fake server:
//   swift run wb-fake-server --port 18787

import XCTest

final class DocMenuUITests: WorkboardUITestCase {
    func openMenu(_ a: XCUIApplication) {
        let more = a.buttons["docMoreMenu"]
        waitEnabled(more)
        more.tap()
    }

    /// Duplicate opens "… (copy)" in the doc's place, with a note; back goes
    /// to Docs, which lists both.
    func testDuplicateOpensTheCopy() {
        let a = launchFresh(["-wbOpen", "doc:402"])
        openMenu(a)
        menuRow(a, "duplicateDocButton", label: "Duplicate").tap()
        XCTAssertTrue(a.staticTexts["noticeToast"].waitForExistence(timeout: 5), "Doc duplicated")
        XCTAssertTrue(a.staticTexts["Meeting notes (copy)"].waitForExistence(timeout: 5), "the copy opens")
        XCTAssertTrue(a.staticTexts["docBody"].label.contains("Decided to move the beta by one week."))
        a.navigationBars.buttons.element(boundBy: 0).tap()
        let copies = a.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'doc-' AND label CONTAINS 'Meeting notes (copy)'"))
        XCTAssertTrue(copies.firstMatch.waitForExistence(timeout: 5), "listed in Docs")
        XCTAssertTrue(a.buttons["doc-402"].exists, "the original stays")
    }

    /// Copy link says so (the link is workboard://doc/ID, as on the Mac).
    func testCopyLinkSaysItCopied() {
        let a = launchFresh(["-wbOpen", "doc:401"])
        openMenu(a)
        menuRow(a, "copyDocLinkButton", label: "Copy link").tap()
        let note = a.staticTexts["noticeToast"]
        XCTAssertTrue(note.waitForExistence(timeout: 5))
        XCTAssertEqual(note.label, "Link copied")
    }

    /// Export as Markdown hands "Launch plan (401).md" to the share sheet.
    func testExportOpensTheShareSheetWithTheFile() {
        let a = launchFresh(["-wbOpen", "doc:401"])
        openMenu(a)
        menuRow(a, "exportDocButton", label: "Export as Markdown").tap()
        // (iOS 27's share sheet names the file in its header, not a static text)
        let named = a.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS 'Launch plan (401)'")).firstMatch
        XCTAssertTrue(named.waitForExistence(timeout: 10), "the share sheet shows the file")
    }

    /// A page left empty opens ready to write the next time, as on the Mac;
    /// one with words opens to read.
    func testAnEmptyPageOpensForWriting() {
        let a = launchFresh(["-wbOpen", "doc:402"])
        openMenu(a)
        menuRow(a, "addPageButton", label: "Add sub page").tap()
        let title = a.textFields["docTitleField"]
        XCTAssertTrue(title.waitForExistence(timeout: 5))
        a.buttons["docDone"].tap()
        XCTAssertTrue(a.staticTexts["This doc is empty."].waitForExistence(timeout: 5), "Done reads it")
        a.navigationBars.buttons.element(boundBy: 0).tap()
        let page = a.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'page-'")).firstMatch
        XCTAssertTrue(page.waitForExistence(timeout: 5))
        page.tap()
        XCTAssertTrue(title.waitForExistence(timeout: 5), "empty: open for writing")
        a.buttons["docDone"].tap()
        a.navigationBars.buttons.element(boundBy: 0).tap()
        a.navigationBars.buttons.element(boundBy: 0).tap()
        a.buttons["doc-402"].tap()
        XCTAssertTrue(a.staticTexts["docBody"].waitForExistence(timeout: 5), "with words: open to read")
        XCTAssertFalse(title.exists)
    }
}
