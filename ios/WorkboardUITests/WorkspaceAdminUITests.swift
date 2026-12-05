// UI tests for Settings' workspace pages the Mac has too: Custom fields.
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
        let confirm = a.buttons["confirmDeleteCustomField"]
        XCTAssertTrue(confirm.waitForExistence(timeout: 5), "asks first")
        confirm.tap()
        let gone = expectation(for: NSPredicate(format: "exists == false"), evaluatedWith: row)
        wait(for: [gone], timeout: 5)
    }

    /// A member doesn't see the workspace's admin pages.
    func testAMemberDoesNotSeeCustomFields() {
        let a = launchApp(["-wbReset", "YES", "-wbServer", openServer, "-wbMe", "2", "-wbOpen", "settings"])
        let trash = a.buttons["trashLink"]
        for _ in 0..<6 where !trash.isHittable { a.swipeUp() }
        XCTAssertTrue(trash.waitForExistence(timeout: 10))
        XCTAssertFalse(a.buttons["customFieldsLink"].exists)
    }
}
