// UI tests for Settings' workspace pages the Mac has too: Custom fields,
// Tag manager and Workspace bot.
// Needs the open fake server (member 1 is the workspace's owner):
//   swift run wb-fake-server --port 18787

import XCTest

final class WorkspaceAdminUITests: WorkboardUITestCase {
    /// Opens a Settings link, scrolling down to it.
    func openSettingsLink(_ a: XCUIApplication, _ id: String) {
        let link = a.buttons[id]
        for _ in 0..<6 where !link.isHittable { a.swipeUp() }
        XCTAssertTrue(link.waitForExistence(timeout: 10), "\(id) in Settings")
        link.tap()
    }

    /// A dropdown field with its options, listed with them; deleting it
    /// asks first.
    func testAddADropdownFieldAndDeleteIt() {
        let a = launchFresh(["-wbOpen", "settings"])
        openSettingsLink(a, "customFieldsLink")
        let add = a.buttons["addCustomFieldButton"]
        waitEnabled(add)
        add.tap()
        let tag = "\(Int.random(in: 100000...999999))"
        type(a.textFields["customFieldName"], "Sprint \(tag)")
        a.buttons["customFieldKind-dropdown"].tap()
        type(a.textFields["customFieldOptions"], "One, , Two ,Three")
        a.buttons["customFieldAdd"].tap()
        let row = a.descendants(matching: .any).matching(NSPredicate(format: "identifier BEGINSWITH 'customField-' AND label CONTAINS %@", "Sprint \(tag)")).firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 5), "listed")
        XCTAssertTrue(row.label.contains("Dropdown"))
        XCTAssertTrue(row.label.contains("One, Two, Three"), "options trimmed, the empty one dropped")

        row.swipeLeft()
        a.buttons["Delete"].tap()
        let confirm = a.buttons["confirmDeleteCustomField"].firstMatch // (iOS 27 shows a dialog button twice)
        XCTAssertTrue(confirm.waitForExistence(timeout: 5), "asks first")
        confirm.tap()
        let gone = expectation(for: NSPredicate(format: "exists == false"), evaluatedWith: row)
        wait(for: [gone], timeout: 5)
    }

    /// Two tags on a task; renaming one onto the other's name (in capitals)
    /// merges them, and Delete takes the tag off.
    func testRenameATagOntoAnotherThenDeleteIt() {
        let n = "\(Int.random(in: 100000...999999))"
        let t = launchFresh(["-wbOpen", "task:204"])
        XCTAssertTrue(t.descendants(matching: .any)["taskName"].firstMatch.waitForExistence(timeout: 10))
        waitEnabled(t.buttons["taskMoreMenu"])
        showTaskDetails(t)
        for tag in ["m\(n)", "n\(n)"] {
            let addTag = t.buttons["addTagButton"]
            scrollTo(addTag, in: t)
            addTag.tap()
            let field = t.textFields["newTagField"]
            XCTAssertTrue(field.waitForExistence(timeout: 5))
            field.tap()
            field.typeText("\(tag)\n")
            XCTAssertTrue(t.buttons["tag-\(tag)"].waitForExistence(timeout: 5))
        }

        let a = launchFresh(["-wbOpen", "settings"])
        openSettingsLink(a, "tagManagerLink")
        let second = a.buttons["tagRow-n\(n)"]
        XCTAssertTrue(second.waitForExistence(timeout: 5))
        second.tap()
        a.buttons["renameTagButton"].tap()
        type(alertField(a, "tagNewName"), "M\(n)")
        a.buttons["tagRenameSave"].firstMatch.tap() // (iOS 27 shows an alert button twice)
        let gone = expectation(for: NSPredicate(format: "exists == false"), evaluatedWith: second)
        wait(for: [gone], timeout: 5)
        let first = a.buttons["tagRow-m\(n)"]
        XCTAssertTrue(first.waitForExistence(timeout: 5))
        XCTAssertTrue(first.label.contains("1 task"), "merged: the task has it once")

        first.tap()
        a.buttons["deleteTagButton"].tap()
        let confirm = a.buttons["confirmDeleteTag"].firstMatch // (iOS 27 shows a dialog button twice)
        XCTAssertTrue(confirm.waitForExistence(timeout: 5), "asks first")
        confirm.tap()
        let deleted = expectation(for: NSPredicate(format: "exists == false"), evaluatedWith: first)
        wait(for: [deleted], timeout: 5)
    }

    /// The owner names the bot; the preview follows the typing, and the
    /// name is there when the page opens again.
    func testTheOwnerNamesTheBot() {
        let a = launchFresh(["-wbOpen", "settings"])
        openSettingsLink(a, "botSettingsLink")
        let name = "Robo \(Int.random(in: 100000...999999))"
        let field = a.textFields["botNameField"]
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        type(field, name)
        XCTAssertTrue(a.staticTexts[name].waitForExistence(timeout: 5), "the preview shows it")
        a.buttons["saveBotButton"].tap()
        openSettingsLink(a, "botSettingsLink")
        let again = a.textFields["botNameField"]
        XCTAssertTrue(again.waitForExistence(timeout: 5))
        XCTAssertEqual(again.value as? String, name)
    }

    /// A member doesn't see the workspace's admin pages.
    func testAMemberDoesNotSeeCustomFields() {
        let a = launchApp(["-wbReset", "YES", "-wbServer", openServer, "-wbMe", "2", "-wbOpen", "settings"])
        let trash = a.buttons["trashLink"]
        for _ in 0..<6 where !trash.isHittable { a.swipeUp() }
        XCTAssertTrue(trash.waitForExistence(timeout: 10))
        XCTAssertFalse(a.buttons["customFieldsLink"].exists)
        XCTAssertFalse(a.buttons["tagManagerLink"].exists)
        XCTAssertFalse(a.buttons["botSettingsLink"].exists)
    }
}
