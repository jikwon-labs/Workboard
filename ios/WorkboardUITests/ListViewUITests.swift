// UI tests for a list's List view: grouping, sorting, the condition filter
// and saved filters, the fields a row shows, and changing several tasks at
// once. Needs the open fake server:
//   swift run wb-fake-server --port 18787

import XCTest

final class ListViewUITests: WorkboardUITestCase {
    /// Website (111): "Write the launch post" (201) and "Check pricing page copy" (202).
    func openList() -> XCUIApplication {
        let a = launchFresh(["-wbOpen", "list:100:111"])
        XCTAssertTrue(a.buttons["listOptions"].waitForExistence(timeout: 10))
        return a
    }

    func option(_ a: XCUIApplication, _ path: String...) {
        a.buttons["listOptions"].tap()
        for p in path {
            let item = a.buttons[p]
            XCTAssertTrue(item.waitForExistence(timeout: 5), "menu row \(p)")
            item.tap()
        }
    }

    func testGroupingAndSortingChangeTheGroups() {
        let a = openList()
        XCTAssertTrue(a.buttons["group-s:in progress"].waitForExistence(timeout: 5), "grouped by status at first")
        option(a, "groupMenu", "Priority")
        XCTAssertTrue(a.buttons["group-p:1"].waitForExistence(timeout: 5), "Urgent: the pricing page")
        XCTAssertTrue(a.buttons["group-p:2"].exists)
        option(a, "groupMenu", "None")
        XCTAssertTrue(a.buttons["group-all"].waitForExistence(timeout: 5))
        option(a, "sortMenu", "Task name")
        let check = a.buttons["task-202"], write = a.buttons["task-201"]
        XCTAssertTrue(check.waitForExistence(timeout: 5))
        XCTAssertLessThan(check.frame.minY, write.frame.minY, "Check before Write")
        option(a, "sortMenu", "Descending")
        XCTAssertGreaterThan(a.buttons["task-202"].frame.minY, a.buttons["task-201"].frame.minY)
        // put back for the other tests
        option(a, "sortMenu", "Manual")
        option(a, "groupMenu", "Status")
    }

    func testAConditionFiltersAndIsSavedByName() {
        let a = openList()
        option(a, "filterButton")
        a.buttons["addFilter"].tap()
        let field = a.buttons["conditionField"]
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        field.tap()
        a.buttons["Priority"].tap()
        a.buttons["conditionValue-1"].tap()
        a.navigationBars.buttons.element(boundBy: 0).tap()
        let name = a.textFields["savedFilterName"]
        XCTAssertTrue(name.waitForExistence(timeout: 5))
        type(name, "Urgent only")
        a.buttons["saveFilter"].tap()
        XCTAssertTrue(a.buttons["savedFilter-Urgent only"].waitForExistence(timeout: 5))
        a.buttons["filterDone"].tap()
        XCTAssertTrue(a.buttons["task-202"].waitForExistence(timeout: 5))
        XCTAssertFalse(a.buttons["task-201"].exists, "High is filtered out")
        XCTAssertTrue(a.buttons["filterSummary"].exists)
        a.buttons["clearFilters"].tap()
        XCTAssertTrue(a.buttons["task-201"].waitForExistence(timeout: 5))
        // the saved one brings the condition back
        option(a, "filterButton")
        a.buttons["savedFilter-Urgent only"].tap()
        a.buttons["filterDone"].tap()
        XCTAssertFalse(a.buttons["task-201"].waitForExistence(timeout: 2))
        a.buttons["clearFilters"].tap()
    }

    func testAGroupOfConditionsIsRemoved() {
        let a = openList()
        option(a, "filterButton")
        a.buttons["addFilterGroup"].tap()
        XCTAssertTrue(a.buttons["conditionField"].waitForExistence(timeout: 5), "a new group opens its first condition")
        a.navigationBars.buttons.element(boundBy: 0).tap()
        a.buttons["addGroupFilter-0"].tap()
        XCTAssertTrue(a.buttons["conditionField"].waitForExistence(timeout: 5))
        a.navigationBars.buttons.element(boundBy: 0).tap()
        let join = a.descendants(matching: .any)["groupJoin-0"]
        XCTAssertTrue(join.waitForExistence(timeout: 5), "two conditions: And or Or")
        // the group's And/Or was bound to its place, gone once it is removed (this crashed)
        a.buttons["removeFilterGroup-0"].tap()
        XCTAssertFalse(join.waitForExistence(timeout: 2))
        XCTAssertTrue(a.buttons["filterDone"].exists)
        a.buttons["filterDone"].tap()
        XCTAssertTrue(a.buttons["task-201"].waitForExistence(timeout: 5))
    }

    func testFieldsChooseWhatARowShows() {
        let a = openList()
        option(a, "fieldsButton")
        let tags = a.switches["field-Date created"]
        XCTAssertTrue(tags.waitForExistence(timeout: 5))
        flip(tags)
        a.buttons["fieldsDone"].tap()
        let row = a.buttons["task-201"]
        XCTAssertTrue(row.waitForExistence(timeout: 5))
        waitLabel(row, contains: "Date created")
        option(a, "fieldsButton")
        flip(a.switches["field-Date created"])
        a.buttons["fieldsDone"].tap()
    }

    func testSelectingSeveralTasksChangesThemAtOnce() {
        let a = openList()
        option(a, "selectTasks")
        a.buttons["task-201"].tap()
        a.buttons["task-202"].tap()
        waitLabel(a.staticTexts["selectedCount"], contains: "2")
        a.buttons["bulkActions"].tap()
        a.buttons["Priority"].tap()
        a.buttons["Low"].tap()
        a.buttons["selectDone"].tap()
        option(a, "groupMenu", "Priority")
        XCTAssertTrue(a.buttons["group-p:4"].waitForExistence(timeout: 5), "both are Low now")
        XCTAssertFalse(a.buttons["group-p:1"].exists)
        option(a, "groupMenu", "Status")
    }

    func testDraggingATaskOntoAnotherGroupTakesItsStatus() {
        let a = openList()
        let row = a.buttons["task-202"], header = a.buttons["group-s:in progress"]
        XCTAssertTrue(row.waitForExistence(timeout: 5))
        XCTAssertTrue(header.exists)
        // on iOS 27 a one-second hold opens the row's menu instead of
        // lifting it: start moving at half a second, slowly, and rest on
        // the header before letting go
        row.press(forDuration: 0.5, thenDragTo: header, withVelocity: .slow, thenHoldForDuration: 0.6)
        // it now heads the In progress group, above the launch post, and
        // To do, left empty, is gone
        XCTAssertTrue(a.buttons["group-s:to do"].waitForNonExistence(timeout: 5), "To do is empty")
        option(a, "groupMenu", "None")
        option(a, "groupMenu", "Status")
        let moved = a.buttons["task-202"], launch = a.buttons["task-201"]
        XCTAssertTrue(moved.waitForExistence(timeout: 5))
        XCTAssertLessThan(moved.frame.minY, launch.frame.minY)
        XCTAssertGreaterThan(moved.frame.minY, a.buttons["group-s:in progress"].frame.minY, "under the In progress header")
        putBackInToDo(a)
    }

    func testDraggingATaskOntoARowOfAnotherGroupPutsItThere() {
        let a = openList()
        let row = a.buttons["task-202"], launch = a.buttons["task-201"]
        XCTAssertTrue(row.waitForExistence(timeout: 5))
        XCTAssertTrue(launch.exists)
        // onto the lower half of the launch post: after it, in In progress
        row.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
            .press(forDuration: 0.5, thenDragTo: launch.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.8)),
                   withVelocity: .slow, thenHoldForDuration: 0.6)
        XCTAssertTrue(a.buttons["group-s:to do"].waitForNonExistence(timeout: 5), "To do is empty")
        let moved = a.buttons["task-202"]
        XCTAssertGreaterThan(moved.frame.minY, a.buttons["task-201"].frame.minY, "after the launch post")
        XCTAssertGreaterThan(moved.frame.minY, a.buttons["group-s:in progress"].frame.minY)
        putBackInToDo(a)
    }

    func testDraggingASubtaskReordersItsParentsSubtasks() {
        let a = openList()
        let parent = a.buttons["task-201"]
        XCTAssertTrue(parent.waitForExistence(timeout: 5))
        // two new subtasks of the launch post, named apart from other runs'
        let run = UUID().uuidString.prefix(4)
        parent.press(forDuration: 1.0)
        a.buttons["Add subtask"].tap()
        let field = a.textFields["newSubtaskField"]
        type(field, "First \(run)\n")
        type(field, "Second \(run)\n")
        func sub(_ name: String) -> XCUIElement { a.buttons.matching(NSPredicate(format: "label CONTAINS %@", "\(name) \(run)")).firstMatch }
        let first = sub("First"), second = sub("Second")
        XCTAssertTrue(second.waitForExistence(timeout: 5))
        XCTAssertGreaterThan(second.frame.minY, first.frame.minY)
        // Return on the empty field closes it and the keyboard, so the rows
        // hold still
        type(field, "\n")
        XCTAssertTrue(field.waitForNonExistence(timeout: 5))
        // the second onto the upper half of the first: before it
        second.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
            .press(forDuration: 0.5, thenDragTo: first.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.2)),
                   withVelocity: .slow, thenHoldForDuration: 0.6)
        let swapped = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in second.frame.minY < first.frame.minY }, object: nil)
        XCTAssertEqual(XCTWaiter().wait(for: [swapped], timeout: 5), .completed, "the second subtask is first now")
        XCTAssertGreaterThan(first.frame.minY, parent.frame.minY, "both still under their parent")
    }

    /// Task 202 back in To do, as the other tests expect, from Select mode:
    /// the empty To do group has no header to drop it on.
    func putBackInToDo(_ a: XCUIApplication) {
        option(a, "selectTasks")
        a.buttons["task-202"].tap()
        a.buttons["bulkActions"].tap()
        a.buttons["Status"].tap()
        a.buttons["to do"].tap()
        a.buttons["selectDone"].tap()
        XCTAssertTrue(a.buttons["group-s:to do"].waitForExistence(timeout: 5), "back in To do")
    }

    func testATasksMenuRenamesItAndAddsASubtask() {
        let a = openList()
        let row = a.buttons["task-201"]
        XCTAssertTrue(row.waitForExistence(timeout: 5))
        row.press(forDuration: 1.0)
        a.buttons["Add subtask"].tap()
        let field = a.textFields["newSubtaskField"]
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        type(field, "Proofread\n")
        XCTAssertTrue(a.buttons.matching(NSPredicate(format: "label CONTAINS 'Proofread'")).firstMatch.waitForExistence(timeout: 5))
        a.buttons["task-201"].press(forDuration: 1.0)
        a.buttons["Rename"].tap()
        let name = alertField(a, "renameTaskField")
        XCTAssertTrue(name.waitForExistence(timeout: 5))
        name.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 30) + "Launch post")
        a.alerts.buttons["Save"].tap()
        waitLabel(a.buttons["task-201"], contains: "Launch post")
    }

    func testArrowKeysPickARowAndReturnOpensIt() {
        let a = openList()
        XCTAssertTrue(a.buttons["task-202"].waitForExistence(timeout: 5))
        // a hardware keyboard: Down from nothing highlights the first row shown
        a.typeKey(.downArrow, modifierFlags: [])
        a.typeKey(.downArrow, modifierFlags: [])
        a.typeKey(.upArrow, modifierFlags: [])
        a.typeKey(returnKey, modifierFlags: [])
        // the highlighted one, the pricing page (the timer is far down the
        // task's page, below the screen: its name is at the top)
        let name = a.descendants(matching: .any)["taskName"].firstMatch
        XCTAssertTrue(name.waitForExistence(timeout: 5), "the task opened")
        XCTAssertEqual(name.value as? String, "Check pricing page copy")
    }

    func testATasksMenuMakesItASubtaskAndSavesATemplate() {
        let a = openList()
        let row = a.buttons["task-202"]
        XCTAssertTrue(row.waitForExistence(timeout: 5))
        row.press(forDuration: 1.0)
        longMenuRow(a, "Save as template").tap()
        XCTAssertTrue(a.staticTexts["Saved as a template"].waitForExistence(timeout: 3))
        a.buttons["task-202"].press(forDuration: 1.0)
        longMenuRow(a, "Remind me").tap()
        XCTAssertTrue(a.textFields["reminderText"].waitForExistence(timeout: 5))
        a.buttons["Cancel"].tap()
        a.buttons["task-202"].press(forDuration: 1.0)
        longMenuRow(a, "Make subtask of...").tap()
        // the row reads "Write the launch post, Website": by its identifier
        a.buttons["pick-201"].tap()
        // now under the launch post, not a row of its own
        XCTAssertFalse(a.buttons["task-202"].waitForExistence(timeout: 2))
        XCTAssertTrue(a.buttons["subtasks-201"].waitForExistence(timeout: 5))
        // put it back for the other tests (they need it as a row of its
        // own), from its page: quicker than another long-press menu
        a.terminate()
        let b = launchFresh(["-wbOpen", "task:202"])
        let more = b.buttons["taskMoreMenu"]
        waitEnabled(more)
        more.tap()
        b.buttons["makeTopLevelButton"].tap()
        // the menu offers it no more once the change is made (and sent)
        more.tap()
        XCTAssertFalse(b.buttons["makeTopLevelButton"].waitForExistence(timeout: 2))
        b.terminate()
        XCTAssertTrue(openList().buttons["task-202"].waitForExistence(timeout: 10), "a row of its own again")
    }

    func testAWideListShowsTheFieldsAsColumns() throws {
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .pad, "columns need the width of an iPad")
        XCUIDevice.shared.orientation = .landscapeLeft
        let a = openList()
        XCTAssertTrue(a.otherElements["listColumnsHeader"].waitForExistence(timeout: 5) || a.staticTexts["Name"].exists)
        let status = a.buttons["cell-Status-202"]
        XCTAssertTrue(status.waitForExistence(timeout: 5))
        // the menu's row, not the other task's cell saying the same
        func row(_ label: String) -> XCUIElement {
            a.buttons.matching(NSPredicate(format: "label == %@ AND NOT (identifier BEGINSWITH 'cell-')", label)).firstMatch
        }
        status.tap()
        row("IN PROGRESS").tap()
        waitLabel(a.buttons["cell-Status-202"], contains: "IN PROGRESS")
        a.buttons["cell-Status-202"].tap()
        row("TO DO").tap()
        waitLabel(a.buttons["cell-Status-202"], contains: "TO DO")
        XCUIDevice.shared.orientation = .portrait
    }

    func testDeletingSelectedTasksCanBeUndone() {
        let a = openList()
        option(a, "selectTasks")
        a.buttons["task-202"].tap()
        a.buttons["bulkActions"].tap()
        a.buttons["Delete"].tap()
        // iOS 27 shows the dialog's button inside a button of the same name
        a.buttons["confirmBulkDelete"].firstMatch.tap()
        XCTAssertFalse(a.buttons["task-202"].waitForExistence(timeout: 2))
        let undo = a.buttons["undoDelete"]
        XCTAssertTrue(undo.waitForExistence(timeout: 5))
        undo.tap()
        XCTAssertTrue(a.buttons["task-202"].waitForExistence(timeout: 5), "back from Trash")
    }
}
