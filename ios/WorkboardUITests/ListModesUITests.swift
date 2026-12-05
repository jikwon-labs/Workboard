// UI tests for a list's Board, Calendar, Table, Gantt and Timeline views and
// the Planner. Needs the open fake server:
//   swift run wb-fake-server --port 18787

import XCTest

final class ListModesUITests: WorkboardUITestCase {
    func openList() -> XCUIApplication {
        let a = launchFresh(["-wbOpen", "list:100:112"])
        let menu = a.buttons["viewModeMenu"]
        XCTAssertTrue(menu.waitForExistence(timeout: 10))
        return a
    }

    func pick(_ mode: String, in a: XCUIApplication) {
        a.buttons["viewModeMenu"].tap()
        let item = a.buttons[mode]
        XCTAssertTrue(item.waitForExistence(timeout: 5))
        item.tap()
    }

    /// Drags the Table sideways until `e` is on screen (XCUITest doesn't
    /// scroll a two-way ScrollView to a cell by itself).
    func scrollSideways(to e: XCUIElement, in a: XCUIApplication) {
        XCTAssertTrue(e.waitForExistence(timeout: 5))
        func shown() -> Bool { e.frame.minX >= 0 && e.frame.maxX <= a.frame.maxX }
        for _ in 0..<6 where !shown() {
            // past the right edge: bring it left; past the left: back right
            let (from, to): (CGFloat, CGFloat) = e.frame.maxX > a.frame.maxX ? (0.8, 0.4) : (0.2, 0.6)
            a.coordinate(withNormalizedOffset: CGVector(dx: from, dy: 0.5))
                .press(forDuration: 0.05, thenDragTo: a.coordinate(withNormalizedOffset: CGVector(dx: to, dy: 0.5)))
        }
        // let the scroll come to rest, or the tap lands where the cell was
        usleep(500_000)
        XCTAssertTrue(shown(), "\(e) on screen")
    }

    func day(_ offset: Int) -> String {
        let f = DateFormatter()
        f.calendar = Calendar(identifier: .gregorian)
        f.locale = Locale(identifier: "en_US_POSIX")
        f.dateFormat = "yyyy-MM-dd"
        return f.string(from: Date().addingTimeInterval(Double(offset) * 86400))
    }

    func testBoardMovesACardAndAddsToAColumn() {
        let a = openList()
        pick("Board", in: a)
        defer { pick("List", in: a) }
        // a card of its own in the first column (other tests move the sample tasks)
        let tag = "\(Int.random(in: 100000...999999))"
        let add = a.buttons["boardAdd-to do"]
        XCTAssertTrue(add.waitForExistence(timeout: 10))
        add.tap()
        let field = a.alerts.textFields.firstMatch
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        field.typeText("Board \(tag)")
        a.alerts.buttons["Add"].tap()
        let card = a.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'card-' AND label CONTAINS %@", "Board \(tag)")).firstMatch
        XCTAssertTrue(card.waitForExistence(timeout: 5))
        let id = card.identifier.replacingOccurrences(of: "card-", with: "")

        a.buttons["cardMenu-\(id)"].tap()
        let inProgress = a.buttons["IN PROGRESS"]
        XCTAssertTrue(inProgress.waitForExistence(timeout: 5))
        inProgress.tap()
        card.tap()
        let status = a.buttons["statusMenu"]
        XCTAssertTrue(status.waitForExistence(timeout: 5))
        let moved = expectation(for: NSPredicate(format: "label CONTAINS 'IN PROGRESS'"), evaluatedWith: status)
        wait(for: [moved], timeout: 5)
        a.navigationBars.buttons.element(boundBy: 0).tap()
    }

    func testCalendarShowsADaysTasksAndAddsOne() {
        let a = openList()
        pick("Calendar", in: a)
        defer { pick("List", in: a) }
        let tomorrow = a.descendants(matching: .any)["day-\(day(1))"].firstMatch
        if !tomorrow.waitForExistence(timeout: 5) {
            a.buttons["nextMonth"].tap() // today is the month's last day
        }
        XCTAssertTrue(tomorrow.waitForExistence(timeout: 5))
        tomorrow.tap()
        XCTAssertTrue(a.staticTexts["Tomorrow"].waitForExistence(timeout: 5))
        XCTAssertTrue(a.buttons["task-203"].waitForExistence(timeout: 5), "Fix login crash is due tomorrow")

        let tag = "\(Int.random(in: 100000...999999))"
        let field = a.textFields["calendarNewTaskField"]
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        field.tap()
        field.typeText("Cal \(tag)\n")
        let row = a.buttons.matching(NSPredicate(format: "label CONTAINS %@", "Cal \(tag)")).firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 5), "the new task is on the chosen day")
    }

    func testTableGanttAndTimelineShowTheListsTasks() {
        let a = openList()
        defer { pick("List", in: a) }
        pick("Table", in: a)
        XCTAssertTrue(a.buttons["tableRow-203"].waitForExistence(timeout: 10), "Fix login crash is a row")
        pick("Gantt", in: a)
        let bar = a.buttons["bar-203"]
        XCTAssertTrue(bar.waitForExistence(timeout: 10), "a dated task is a bar")
        pick("Timeline", in: a)
        XCTAssertTrue(a.descendants(matching: .any)["lane-a:2"].waitForExistence(timeout: 5), "Alex's lane")
        XCTAssertTrue(a.buttons["bar-203"].waitForExistence(timeout: 5))
        a.buttons["bar-203"].tap()
        XCTAssertTrue(a.buttons["statusMenu"].waitForExistence(timeout: 5), "a bar opens its task")
        a.navigationBars.buttons.element(boundBy: 0).tap()
    }

    /// Tapping row numbers picks rows, as the Mac's box over the number;
    /// the bar at the bottom changes them all, then Done lets them go.
    func testTableRowsArePickedAndChangedTogether() {
        let a = openList()
        pick("Table", in: a)
        defer { pick("List", in: a) }
        let first = a.buttons["tableSelect-203"]
        XCTAssertTrue(first.waitForExistence(timeout: 10))
        first.tap()
        a.buttons["tableSelect-204"].tap()
        waitLabel(a.staticTexts["tableSelectedCount"], contains: "2")
        a.buttons["tableBulkActions"].tap()
        longMenuRow(a, "Priority").tap()
        longMenuRow(a, "Urgent").tap()
        waitLabel(a.buttons["tablePriority-203"], contains: "Urgent")
        waitLabel(a.buttons["tablePriority-204"], contains: "Urgent")
        a.buttons["tableSelectDone"].tap()
        XCTAssertFalse(a.staticTexts["tableSelectedCount"].waitForExistence(timeout: 2), "the bar is gone")
    }

    func testTableChangesCellsSortsAndHidesColumns() {
        let a = openList()
        pick("Table", in: a)
        defer { pick("List", in: a) }
        let status = a.buttons["tableStatus-204"]
        XCTAssertTrue(status.waitForExistence(timeout: 10))
        status.tap()
        // the menu's row, not 203's cell that says REVIEW too
        let review = longMenuRow(a, "REVIEW")
        XCTAssertTrue(review.exists)
        review.tap()
        waitLabel(status, contains: "REVIEW")
        // priority right in its cell, further right
        scrollSideways(to: a.buttons["tablePriority-204"], in: a)
        a.buttons["tablePriority-204"].tap()
        let urgent = longMenuRow(a, "Urgent")
        XCTAssertTrue(urgent.exists)
        urgent.tap()
        waitLabel(a.buttons["tablePriority-204"], contains: "Urgent")
        // sorting by priority puts Urgent first
        a.buttons["tableSort-table:Priority"].tap()
        let rows = a.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'tableRow-'"))
        XCTAssertTrue(rows.firstMatch.waitForExistence(timeout: 5))
        XCTAssertEqual(rows.element(boundBy: 0).identifier, "tableRow-204")
        // the + hides a column
        scrollSideways(to: a.buttons["tableColumns"], in: a)
        a.buttons["tableColumns"].tap()
        let tags = a.switches["tableColumn-table:Tags"]
        XCTAssertTrue(tags.waitForExistence(timeout: 5))
        flip(tags)
        a.navigationBars.buttons["Done"].tap()
        XCTAssertFalse(a.buttons["tableSort-table:Tags"].waitForExistence(timeout: 2))
        a.buttons["tableColumns"].tap()
        flip(a.switches["tableColumn-table:Tags"])
        a.navigationBars.buttons["Done"].tap()
    }

    func testTableDueCellSetsADayAndAddsARow() {
        let a = openList()
        pick("Table", in: a)
        defer { pick("List", in: a) }
        let due = a.buttons["tableDue-204"]
        XCTAssertTrue(due.waitForExistence(timeout: 10))
        // the Due column is past the right edge of a phone
        scrollSideways(to: due, in: a)
        due.tap()
        let set = a.buttons["tableDueSet"]
        XCTAssertTrue(set.waitForExistence(timeout: 5))
        set.tap()
        let tag = "\(Int.random(in: 100000...999999))"
        // back to the left edge, where the row to add one is
        scrollSideways(to: a.buttons["tableAddTask"], in: a)
        a.buttons["tableAddTask"].tap()
        let field = a.alerts.textFields.firstMatch
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        field.typeText("Row \(tag)")
        a.alerts.buttons["Add"].tap()
        let row = a.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'tableRow-' AND label CONTAINS %@", "Row \(tag)")).firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 5), "the new task is a row")
    }

    func testGanttBarEndsChangeOneDate() {
        let a = openList()
        pick("Gantt", in: a)
        defer { pick("List", in: a) }
        let end = a.descendants(matching: .any)["barEnd-204"]
        XCTAssertTrue(end.waitForExistence(timeout: 10))
        let before = end.value as? String
        // two day columns (30 points each) to the right
        let from = end.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
        from.press(forDuration: 0.1, thenDragTo: from.withOffset(CGVector(dx: 62, dy: 0)))
        let moved = expectation(for: NSPredicate(format: "value != %@", before ?? ""), evaluatedWith: end)
        wait(for: [moved], timeout: 5)
    }

    func testTimelineLanesByStatusAndTheTrayOfTasksWithoutDates() {
        let a = openList()
        pick("Timeline", in: a)
        defer { pick("List", in: a) }
        let lanes = a.buttons["barsLanes"]
        XCTAssertTrue(lanes.waitForExistence(timeout: 10))
        lanes.tap()
        let status = a.buttons["Status"]
        XCTAssertTrue(status.waitForExistence(timeout: 5))
        status.tap()
        XCTAssertTrue(a.descendants(matching: .any)["lane-s:review"].waitForExistence(timeout: 5))
    }

    func testGanttHoldAndDragAcrossAnEmptyRowSetsADateRange() {
        let a = launchFresh(["-wbOpen", "list:100:120"])
        XCTAssertTrue(a.buttons["viewModeMenu"].waitForExistence(timeout: 10))
        pick("Gantt", in: a)
        defer { pick("List", in: a) }
        // Dark mode for settings (205) has no dates: hold, then drag three day columns
        let row = a.descendants(matching: .any)["schedule-205"]
        XCTAssertTrue(row.waitForExistence(timeout: 10))
        let from = row.coordinate(withNormalizedOffset: CGVector(dx: 0.3, dy: 0.5))
        from.press(forDuration: 0.6, thenDragTo: from.withOffset(CGVector(dx: 92, dy: 0)))
        let bar = a.buttons["bar-205"]
        XCTAssertTrue(bar.waitForExistence(timeout: 5), "the row became a bar")
        XCTAssertTrue((bar.value as? String ?? "").contains("–"), "from a start to a due date: \(bar.value ?? "")")
    }

    func testGanttExportsItsTasksAsCsv() {
        let a = openList()
        pick("Gantt", in: a)
        defer { pick("List", in: a) }
        let export = a.buttons["ganttExportCsv"]
        XCTAssertTrue(export.waitForExistence(timeout: 10))
        export.tap()
        // the Files sheet to save tasks-YYYY-MM-DD.csv
        let cancel = a.buttons["Cancel"]
        XCTAssertTrue(cancel.waitForExistence(timeout: 10))
        cancel.tap()
    }

    func testTheTableHidesClosedTasksUntilShowClosed() {
        let a = launchFresh(["-wbOpen", "list:100:120"])
        XCTAssertTrue(a.buttons["viewModeMenu"].waitForExistence(timeout: 10))
        pick("Table", in: a)
        defer { pick("List", in: a) }
        XCTAssertTrue(a.buttons["tableRow-205"].waitForExistence(timeout: 10))
        XCTAssertFalse(a.buttons["tableRow-206"].exists, "Old onboarding flow is complete")
        a.buttons["listMenu"].tap()
        // a Toggle in a menu is a row with a check, a button to iOS 27
        let toggle = a.buttons["viewShowClosed"]
        XCTAssertTrue(toggle.waitForExistence(timeout: 5))
        toggle.tap()
        XCTAssertTrue(a.buttons["tableRow-206"].waitForExistence(timeout: 5))
        a.buttons["listMenu"].tap()
        a.buttons["viewShowClosed"].tap()
        XCTAssertFalse(a.buttons["tableRow-206"].waitForExistence(timeout: 2))
    }

    func testATableRowsTaskMenuSetsPriorityAndDueDate() {
        let a = openList()
        pick("Table", in: a)
        defer { pick("List", in: a) }
        let row = a.buttons["tableRow-204"]
        XCTAssertTrue(row.waitForExistence(timeout: 10))
        row.press(forDuration: 1.0)
        let priority = longMenuRow(a, "Priority")
        XCTAssertTrue(priority.exists)
        priority.tap()
        let low = longMenuRow(a, "Low")
        XCTAssertTrue(low.exists)
        low.tap()
        waitLabel(a.buttons["tablePriority-204"], contains: "Low")
        row.press(forDuration: 1.0)
        longMenuRow(a, "Due date").tap()
        let today = a.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Today'")).firstMatch
        XCTAssertTrue(today.waitForExistence(timeout: 5))
        today.tap()
        waitLabel(a.buttons["tableDue-204"], contains: "Today")
    }

    func testPlannerMovesMyTaskToADayAndBack() {
        let a = launchFresh(["-wbOpen", "app:planner"])
        let chip = a.buttons["planTask-201"]
        XCTAssertTrue(chip.waitForExistence(timeout: 10), "my task due today")
        chip.press(forDuration: 1.0)
        let off = a.buttons["To schedule"]
        XCTAssertTrue(off.waitForExistence(timeout: 5))
        off.tap()
        let box = a.descendants(matching: .any)["plannerToSchedule"]
        XCTAssertTrue(box.buttons["planTask-201"].waitForExistence(timeout: 5), "without a date now")
        a.buttons["planTask-201"].press(forDuration: 1.0)
        // the menu names the days as "Saturday, Dec 5"
        let f = DateFormatter()
        f.locale = Locale(identifier: "en_US")
        f.setLocalizedDateFormatFromTemplate("EEEEMMMd")
        let back = a.buttons[f.string(from: Date())]
        XCTAssertTrue(back.waitForExistence(timeout: 5))
        back.tap()
        XCTAssertTrue(a.descendants(matching: .any)["plannerDay-\(day(0))"].buttons["planTask-201"].waitForExistence(timeout: 5))
    }
}
