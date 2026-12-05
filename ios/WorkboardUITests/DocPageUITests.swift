// UI tests for the rest of a doc's page: tags, the wiki mark and the Docs
// filters, Link task in the editor, Unarchive, and the empty page's Add
// new. Needs the open fake server: swift run wb-fake-server --port 18787

import XCTest

final class DocPageUITests: WorkboardUITestCase {
    func testATagAndTheWikiMarkShowInTheDocsFilters() {
        let a = launchFresh(["-wbOpen", "doc:401"])
        let add = a.buttons["docAddTag"]
        waitEnabled(add)
        add.tap()
        // with known tags "+ Tag" is a menu; its last row names a new one
        let new = a.buttons["docNewTag"]
        if new.waitForExistence(timeout: 2) { new.tap() }
        let tag = "t\(Int.random(in: 10000...99999))"
        let field = alertField(a, "docNewTagField")
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        field.typeText(tag)
        // (by name: iOS 27 puts Cancel first, and shows a button twice)
        a.alerts.buttons["Add"].firstMatch.tap()
        XCTAssertTrue(a.buttons["docTag-\(tag)"].waitForExistence(timeout: 5), "the tag shows under the title")
        let more = a.buttons["docMoreMenu"]
        more.tap()
        let wiki = menuRow(a, "docWikiButton", label: "Mark as Wiki")
        XCTAssertTrue(wiki.waitForExistence(timeout: 5))
        wiki.tap()
        // read again from the server
        sleep(1)
        let b = launchFresh(["-wbOpen", "docs:wikis"])
        XCTAssertTrue(b.buttons["doc-401"].waitForExistence(timeout: 8), "a doc marked as a wiki is in Wikis")
    }

    func testLinkTaskPutsTheTasksMarkInTheEditor() {
        let a = launchFresh(["-wbOpen", "doc:402"])
        let edit = a.buttons["docEdit"]
        waitEnabled(edit)
        edit.tap()
        let editor = a.textViews["docEditor"]
        XCTAssertTrue(editor.waitForExistence(timeout: 5))
        editor.tap()
        let link = a.buttons["fmt-linkTask"]
        XCTAssertTrue(link.waitForExistence(timeout: 5))
        link.tap()
        let pick = a.buttons["pick-201"]
        XCTAssertTrue(pick.waitForExistence(timeout: 5), "the tasks to link are listed")
        pick.tap()
        let text = editor.value as? String ?? ""
        XCTAssertTrue(text.contains("[task:201]"), text)
    }

    func testAnArchivedDocComesBackWithUnarchive() {
        let a = launchFresh(["-wbOpen", "doc:402"])
        let more = a.buttons["docMoreMenu"]
        waitEnabled(more)
        more.tap()
        menuRow(a, "archiveDocButton", label: "Archive").tap()
        sleep(1)
        let b = launchFresh(["-wbOpen", "docs:archived"])
        let menu = b.buttons["archivedDocMenu-402"]
        XCTAssertTrue(menu.waitForExistence(timeout: 8), "the archived doc is listed")
        menu.tap()
        b.buttons["unarchiveDoc-402"].tap()
        XCTAssertTrue(menu.waitForNonExistence(timeout: 5), "and leaves Archived")
    }

    func testAnEmptyPageOffersATable() {
        let a = launchFresh(["-wbOpen", "docs"])
        let newDoc = a.buttons["newDocButton"]
        waitEnabled(newDoc)
        newDoc.tap()
        // under an empty page, as on the Mac: Add new > Table or Subpage
        let table = a.buttons["docAddNew-table"]
        XCTAssertTrue(table.waitForExistence(timeout: 5))
        XCTAssertTrue(a.buttons["docAddNew-subpage"].exists)
        table.tap()
        let done = a.buttons["tableDone"]
        XCTAssertTrue(done.waitForExistence(timeout: 5), "the new table opens to edit")
        done.tap()
        let text = a.textViews["docEditor"].value as? String ?? ""
        XCTAssertTrue(text.contains("| Column 1 | Column 2 | Column 3 |"), text)
        XCTAssertFalse(table.exists, "the offer goes once the page has text")
    }

    func testAnEmptyPageOffersASubpage() {
        let a = launchFresh(["-wbOpen", "docs"])
        let newDoc = a.buttons["newDocButton"]
        waitEnabled(newDoc)
        newDoc.tap()
        let sub = a.buttons["docAddNew-subpage"]
        XCTAssertTrue(sub.waitForExistence(timeout: 5))
        sub.tap()
        // the new page opens to write in, titled as the Mac titles it
        let title = a.textFields["docTitleField"]
        let named = expectation(for: NSPredicate(format: "value BEGINSWITH 'Page '"), evaluatedWith: title)
        wait(for: [named], timeout: 5)
    }
}
