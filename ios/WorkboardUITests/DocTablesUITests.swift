// UI tests for tables in docs, the "/" menu and "[[" doc links. Needs the
// open fake server: swift run wb-fake-server --port 18787

import XCTest

final class DocTablesUITests: WorkboardUITestCase {
    func testSlashMenuPutsInATableAndItsEditorAddsARow() {
        let a = launchFresh(["-wbOpen", "doc:402"])
        let edit = a.buttons["docEdit"]
        waitEnabled(edit)
        edit.tap()
        let editor = a.textViews["docEditor"]
        XCTAssertTrue(editor.waitForExistence(timeout: 5))
        // "/" at the start of a line opens the menu; the word after it filters it
        editor.typeText("\n\n/tab")
        let table = a.buttons["slash-table"]
        XCTAssertTrue(table.waitForExistence(timeout: 5), "the / menu lists Table")
        XCTAssertFalse(a.buttons["slash-heading1"].exists, "filtered by what was typed")
        table.tap()
        // the new table opens to edit
        let addRow = a.buttons["tableAddRow"]
        XCTAssertTrue(addRow.waitForExistence(timeout: 5))
        addRow.tap()
        let tag = "cell\(Int.random(in: 100000...999999))"
        let cell = a.textFields["tableCell-2-0"]
        XCTAssertTrue(cell.waitForExistence(timeout: 5))
        cell.tap()
        cell.typeText(tag)
        a.buttons["tableDone"].tap()
        let text = editor.value as? String ?? ""
        XCTAssertTrue(text.contains("| Column 1 | Column 2 | Column 3 |\n| --- | --- | --- |\n|  |  |  |\n| \(tag) |  |  |"), text)
        a.buttons["docDone"].tap()
        // read as a table, which a tap opens to edit again
        // (any kind of element: iOS 27 no longer reports it as "other")
        let shown = a.descendants(matching: .any).matching(NSPredicate(format: "identifier BEGINSWITH 'docTable-'")).firstMatch
        XCTAssertTrue(shown.waitForExistence(timeout: 5))
        shown.tap()
        XCTAssertTrue(a.buttons["tableAddColumn"].waitForExistence(timeout: 5))
        a.buttons["tableAddColumn"].tap()
        a.buttons["tableDone"].tap()
        let body = a.staticTexts["docBody"]
        XCTAssertTrue(body.waitForExistence(timeout: 5))
        XCTAssertTrue(body.label.contains("| Column 1 | Column 2 | Column 3 | Column 4 |"), body.label)
    }

    func testADocLinkTypedInAMessageReadsAsItsTitleAndOpensIt() {
        let a = launchFresh(["-wbOpen", "channel:301"])
        let box = a.textFields["composer"]
        waitEnabled(box)
        box.tap()
        box.typeText("plan: [[Launch")
        let pick = a.buttons["docLink-401"]
        XCTAssertTrue(pick.waitForExistence(timeout: 5), "[[ lists the docs")
        pick.tap()
        XCTAssertEqual(box.value as? String, "plan: workboard://doc/401 ")
        a.buttons["sendButton"].tap()
        let link = a.links["Launch plan"]
        XCTAssertTrue(link.waitForExistence(timeout: 8), "the link reads as the doc's title")
        link.tap()
        XCTAssertTrue(a.buttons["docEdit"].waitForExistence(timeout: 5), "and opens the doc")
    }

    func testADocLinkInATaskDescription() {
        let a = launchFresh(["-wbOpen", "task:201"])
        let desc = a.textFields["taskDescription"]
        waitEnabled(desc)
        // at its end, after the words already there (iOS 27 puts the cursor
        // where the field is tapped, and a tap in its middle typed mid-text)
        desc.coordinate(withNormalizedOffset: CGVector(dx: 0.98, dy: 0.9)).tap()
        desc.typeText(" [[Launch")
        let pick = a.buttons["docLink-401"]
        XCTAssertTrue(pick.waitForExistence(timeout: 5))
        pick.tap()
        a.buttons["taskDone"].tap()
        let shown = a.staticTexts["taskDescriptionText"]
        XCTAssertTrue(shown.waitForExistence(timeout: 5))
        XCTAssertTrue(shown.label.contains("Launch plan"), shown.label)
        a.links["Launch plan"].tap()
        XCTAssertTrue(a.buttons["docEdit"].waitForExistence(timeout: 5))
    }
}
