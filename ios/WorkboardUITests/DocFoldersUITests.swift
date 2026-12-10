// UI tests for the Docs folders (DocFolderViews.swift). Needs the open fake
// server:
//   swift run wb-fake-server --port 18787

import XCTest

final class DocFoldersUITests: WorkboardUITestCase {
    func folderRow(_ a: XCUIApplication, _ name: String) -> XCUIElement {
        a.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'docFolder-' AND label CONTAINS %@", name)).firstMatch
    }

    /// Makes a folder from Docs' New folder.
    func makeFolder(_ a: XCUIApplication, _ name: String) -> XCUIElement {
        let newFolder = a.buttons["newDocFolderButton"]
        XCTAssertTrue(reveal(newFolder, in: a))
        waitEnabled(newFolder)
        newFolder.tap()
        type(alertField(a, "docFolderNameField"), name)
        a.buttons["docFolderSave"].firstMatch.tap() // (iOS 27 shows an alert button twice)
        let row = folderRow(a, name)
        XCTAssertTrue(row.waitForExistence(timeout: 5), "listed under Folders")
        return row
    }

    /// New folder from Docs, a doc moved into it and out again from its ⋯
    /// menu, the folder's page, then renamed and deleted: its doc stays.
    func testMakeAFolderFileADocRenameAndDeleteIt() {
        let a = launchFresh(["-wbOpen", "docs"])
        let tag = "\(Int.random(in: 100000...999999))"
        let row = makeFolder(a, "Plans \(tag)")

        // Meeting notes into it, from the doc's ⋯ menu
        let doc = a.buttons["doc-402"]
        XCTAssertTrue(reveal(doc, in: a))
        doc.tap()
        let more = a.buttons["docMoreMenu"]
        waitEnabled(more)
        more.tap()
        menuRow(a, "moveToFolderMenu", label: "Move to folder").tap()
        // (no identifier in a navigation bar menu on iOS 27: see menuRow)
        let into = a.buttons.matching(NSPredicate(format: "(identifier BEGINSWITH 'intoDocFolder-' OR identifier == '') AND label CONTAINS %@", "Plans \(tag)")).firstMatch
        XCTAssertTrue(into.waitForExistence(timeout: 5))
        into.tap()
        a.navigationBars.buttons.element(boundBy: 0).tap()

        // the folder's page lists it
        XCTAssertTrue(reveal(row, in: a))
        waitLabel(row, contains: "1")
        row.tap()
        XCTAssertTrue(a.buttons["doc-402"].waitForExistence(timeout: 5))

        // out again: the folder is empty
        a.buttons["doc-402"].tap()
        waitEnabled(more)
        more.tap()
        menuRow(a, "moveToFolderMenu", label: "Move to folder").tap()
        menuRow(a, "noDocFolderButton", label: "No folder").tap()
        a.navigationBars.buttons.element(boundBy: 0).tap()
        XCTAssertTrue(a.staticTexts["No docs in this folder"].waitForExistence(timeout: 5))

        // renamed from its ⋯ menu
        a.buttons["docFolderMenu"].tap()
        menuRow(a, "renameDocFolderButton", label: "Rename folder").tap()
        type(alertField(a, "docFolderNameField"), "Roadmaps \(tag)")
        a.buttons["docFolderSave"].firstMatch.tap() // (iOS 27 shows an alert button twice)
        XCTAssertTrue(a.staticTexts["Roadmaps \(tag)"].waitForExistence(timeout: 5))

        // deleted: back on Docs without it
        a.buttons["docFolderMenu"].tap()
        menuRow(a, "deleteDocFolderButton", label: "Delete folder").tap()
        let confirm = a.buttons["confirmDeleteDocFolder"].firstMatch // (iOS 27 shows a dialog button twice)
        XCTAssertTrue(confirm.waitForExistence(timeout: 5))
        confirm.tap()
        XCTAssertTrue(a.buttons["newDocFolderButton"].waitForExistence(timeout: 5), "back on Docs")
        XCTAssertFalse(folderRow(a, "Roadmaps \(tag)").exists)
        XCTAssertTrue(reveal(a.buttons["doc-402"], in: a), "its doc stays")
    }

    /// The + on a folder's page makes a doc filed in it, open for writing.
    func testANewDocFromAFolderGoesIntoIt() {
        let a = launchFresh(["-wbOpen", "docs"])
        let tag = "\(Int.random(in: 100000...999999))"
        makeFolder(a, "Notes \(tag)").tap()
        a.buttons["newDocInFolderButton"].tap()
        let title = a.textFields["docTitleField"]
        XCTAssertTrue(title.waitForExistence(timeout: 5), "the new doc opens for writing")
        type(title, "In folder \(tag)")
        a.buttons["docDone"].tap()
        a.navigationBars.buttons.element(boundBy: 0).tap()
        let listed = a.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'doc-' AND label CONTAINS %@", "In folder \(tag)")).firstMatch
        XCTAssertTrue(listed.waitForExistence(timeout: 5), "listed on the folder's page")
    }

    /// A doc row's place on the screen, by its title.
    func docRow(_ a: XCUIApplication, _ title: String) -> XCUIElement {
        a.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'doc-' AND label CONTAINS %@", title)).firstMatch
    }

    /// The drag handle on the same line as `row` (Reorder shows one per row).
    func handle(_ a: XCUIApplication, by row: XCUIElement) -> XCUIElement {
        let handles = a.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Reorder'")).allElementsBoundByIndex
        let y = row.frame.midY
        return handles.min { abs($0.frame.midY - y) < abs($1.frame.midY - y) }!
    }

    /// Reorder docs on a folder's page and Reorder folders on Docs give the
    /// rows drag handles; a row dragged up stays there after Done, in the
    /// order the Mac's sidebar shows too.
    func testDocsAndFoldersAreReorderedByHand() {
        let a = launchFresh(["-wbOpen", "docs"])
        let tag = "\(Int.random(in: 100000...999999))"
        makeFolder(a, "Order \(tag)").tap()
        for name in ["First \(tag)", "Second \(tag)"] {
            a.buttons["newDocInFolderButton"].tap()
            let title = a.textFields["docTitleField"]
            XCTAssertTrue(title.waitForExistence(timeout: 5))
            type(title, name)
            a.buttons["docDone"].tap()
            a.navigationBars.buttons.element(boundBy: 0).tap()
        }
        let first = docRow(a, "First \(tag)"), second = docRow(a, "Second \(tag)")
        XCTAssertTrue(second.waitForExistence(timeout: 5))
        XCTAssertLessThan(second.frame.minY, first.frame.minY, "newest first before any reordering")

        // Second dragged below First
        a.buttons["docFolderMenu"].tap()
        menuRow(a, "reorderDocsButton", label: "Reorder docs").tap()
        XCTAssertTrue(a.buttons["reorderDone"].waitForExistence(timeout: 5))
        let from = handle(a, by: second)
        let below = first.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 1.4))
        from.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).press(forDuration: 0.6, thenDragTo: below)
        a.buttons["reorderDone"].tap()
        XCTAssertTrue(a.buttons["docFolderMenu"].waitForExistence(timeout: 5), "the menu is back after Done")
        XCTAssertLessThan(first.frame.minY, second.frame.minY, "First is on top now")

        // and it stays after leaving the page and coming back
        a.navigationBars.buttons.element(boundBy: 0).tap()
        let row = folderRow(a, "Order \(tag)")
        XCTAssertTrue(reveal(row, in: a))
        row.tap()
        XCTAssertTrue(first.waitForExistence(timeout: 5))
        XCTAssertLessThan(first.frame.minY, second.frame.minY)
        a.navigationBars.buttons.element(boundBy: 0).tap()

        // the folder dragged to the top of the Folders list
        let other = makeFolder(a, "Another \(tag)")
        XCTAssertTrue(reveal(row, in: a))
        row.press(forDuration: 1.0)
        menuRow(a, "reorderDocFoldersButton", label: "Reorder folders").tap()
        XCTAssertTrue(a.buttons["reorderDone"].waitForExistence(timeout: 5))
        let top = a.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'docFolder-'")).allElementsBoundByIndex
            .min { $0.frame.minY < $1.frame.minY }!
        if top.label != row.label {
            handle(a, by: row).coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).press(forDuration: 0.6, thenDragTo: top.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.1)))
        }
        a.buttons["reorderDone"].tap()
        let folders = a.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'docFolder-'")).allElementsBoundByIndex
            .sorted { $0.frame.minY < $1.frame.minY }
        XCTAssertEqual(folders.first?.label, row.label, "first in the list")
        XCTAssertTrue(other.exists)
    }
}
