// UI tests for the More tab's apps: Goals and Meetings. Needs the open fake
// server:
//   swift run wb-fake-server --port 18787

import XCTest

final class MoreAppsUITests: WorkboardUITestCase {
    func launch(_ app: String) -> XCUIApplication {
        let a = launchFresh(["-wbOpen", "app:\(app)"])
        return a
    }

    func testAGoalWithAYesNoTargetGoesToAHundred() {
        let a = launch("goals")
        let new = a.buttons["newGoalButton"]
        waitEnabled(new)
        new.tap()
        let progress = a.staticTexts["goalProgress"]
        XCTAssertTrue(progress.waitForExistence(timeout: 5))
        XCTAssertTrue(progress.label.hasSuffix(" 0%") || progress.label == "0%", progress.label)
        a.buttons["addTargetButton"].tap()
        let name = a.textFields["targetName"]
        XCTAssertTrue(name.waitForExistence(timeout: 5))
        name.tap()
        name.typeText("Press release")
        a.buttons["Yes or no"].tap()
        a.buttons["targetAdd"].tap()
        let done = a.switches["targetDone-0"]
        XCTAssertTrue(done.waitForExistence(timeout: 5))
        done.switches.firstMatch.tap()
        let full = expectation(for: NSPredicate(format: "label ENDSWITH '100%'"), evaluatedWith: progress)
        wait(for: [full], timeout: 5)
        // clean up
        a.buttons["goalMoreMenu"].tap()
        a.buttons["Delete goal"].tap()
    }

    func testAMeetingsActionItemsBecomeTasks() {
        let a = launch("meetings")
        let new = a.buttons["newMeetingButton"]
        waitEnabled(new)
        new.tap()
        XCTAssertTrue(a.textFields["meetingTitle"].waitForExistence(timeout: 5))
        let notes = a.descendants(matching: .any).matching(NSPredicate(format: "identifier == 'meetingNotes'")).firstMatch
        scrollTo(notes, in: a)
        notes.tap()
        let tag = "\(Int.random(in: 100000...999999))"
        notes.typeText("Agreed on it\n[ ] Recap \(tag)")
        let make = a.buttons["meetingMakeTasks"]
        XCTAssertTrue(make.waitForExistence(timeout: 5))
        make.tap()
        let list = a.buttons["pickList-120"]
        XCTAssertTrue(list.waitForExistence(timeout: 5))
        list.tap()
        XCTAssertTrue(a.staticTexts["Made 1 task in Backlog."].waitForExistence(timeout: 5))
        XCTAssertFalse(make.exists, "the action item was ticked off")
    }

    func testAMeetingRepeatsAndHasAChannelAndDocs() {
        let a = launch("meetings")
        let new = a.buttons["newMeetingButton"]
        waitEnabled(new)
        new.tap()
        let rule = a.buttons["meetingRepeat"]
        XCTAssertTrue(rule.waitForExistence(timeout: 5))
        XCTAssertFalse(a.buttons["meetingSkip"].exists)
        rule.tap()
        a.buttons["Weekly"].tap()
        XCTAssertTrue(a.buttons["meetingSkip"].waitForExistence(timeout: 5))
        let channel = a.buttons["meetingChannel"]
        scrollTo(channel, in: a)
        channel.tap()
        a.buttons["# general"].tap()
        XCTAssertTrue(a.buttons["meetingHuddle"].waitForExistence(timeout: 5))
        let link = a.buttons["meetingLinkDoc"]
        scrollTo(link, in: a)
        link.tap()
        let doc = a.buttons["linkDoc-402"]
        XCTAssertTrue(doc.waitForExistence(timeout: 5))
        doc.tap()
        XCTAssertTrue(a.buttons["Meeting notes"].waitForExistence(timeout: 5))
        let shot = XCTAttachment(screenshot: a.screenshot())
        shot.lifetime = .keepAlways
        add(shot)
    }

    func testAReminderIsAddedTickedAndTheNotepadKeepsText() {
        let a = launch("reminders")
        let new = a.buttons["newReminderButton"]
        waitEnabled(new)
        new.tap()
        let text = a.textFields["reminderText"]
        XCTAssertTrue(text.waitForExistence(timeout: 5))
        text.tap()
        let tag = "\(Int.random(in: 100000...999999))"
        text.typeText("Call back \(tag)")
        a.buttons["reminderAdd"].tap()
        // the permission prompt may come up once
        let allow = XCUIApplication(bundleIdentifier: "com.apple.springboard").buttons["Allow"]
        if allow.waitForExistence(timeout: 3) { allow.tap() }
        let row = a.staticTexts["Call back \(tag)"]
        XCTAssertTrue(row.waitForExistence(timeout: 5))
        let done = a.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'reminderDone-'")).firstMatch
        done.tap()
        XCTAssertTrue(a.staticTexts["Done"].waitForExistence(timeout: 5), "it moves under Done")

        a.navigationBars.buttons.element(boundBy: 0).tap()
        a.buttons["app-notepad"].tap()
        let pad = a.textViews["notepad"]
        XCTAssertTrue(pad.waitForExistence(timeout: 5))
        pad.tap()
        pad.typeText(" jot \(tag)")
        a.navigationBars.buttons.element(boundBy: 0).tap()
        a.buttons["app-notepad"].tap()
        XCTAssertTrue((a.textViews["notepad"].value as? String ?? "").contains("jot \(tag)"))
    }

    func testTimeAddedFromTheTimesheetShowsInMyWeekAndEveryones() {
        let a = launch("timesheets")
        let add = a.buttons["sheetAddTime"]
        waitEnabled(add)
        add.tap()
        let pick = a.buttons["sheetPick-205"]
        XCTAssertTrue(pick.waitForExistence(timeout: 5))
        pick.tap()
        let half = a.buttons["addTime-30"]
        XCTAssertTrue(half.waitForExistence(timeout: 5))
        half.tap()
        a.buttons["addTimeConfirm"].tap()
        XCTAssertTrue(a.buttons["sheetRow-205"].waitForExistence(timeout: 5))
        a.segmentedControls["timesheetTabs"].buttons["All timesheets"].tap()
        let me = a.descendants(matching: .any)["sheetPerson-1"].firstMatch
        XCTAssertTrue(me.waitForExistence(timeout: 5))
        XCTAssertFalse(me.label.hasSuffix("-"), "my time is counted")
    }

    func testTheWorkspaceOverviewAndANewDashboardShowCards() {
        let a = launch("dashboards")
        let overview = a.buttons["dashboard-overview"]
        XCTAssertTrue(overview.waitForExistence(timeout: 10))
        overview.tap()
        XCTAssertTrue(a.staticTexts["Task totals"].waitForExistence(timeout: 5))
        XCTAssertTrue(a.staticTexts["Overdue tasks"].exists || a.swipeUpAndFind(a.staticTexts["Overdue tasks"]))
        a.navigationBars.buttons.element(boundBy: 0).tap()
        let new = a.buttons["newDashboardButton"]
        let enabled = expectation(for: NSPredicate(format: "isEnabled == true"), evaluatedWith: new)
        wait(for: [enabled], timeout: 10)
        // one made by an earlier run may be there too: the new one is last
        let made = a.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'dashboard-' AND label CONTAINS 'Time Tracking'"))
        let before = made.count
        new.tap()
        a.buttons["newDashboard-time"].tap()
        wait(for: [expectation(for: NSPredicate(format: "count == %d", before + 1), evaluatedWith: made)], timeout: 5)
        made.element(boundBy: before).tap()
        XCTAssertTrue(a.staticTexts["Time tracked this week"].waitForExistence(timeout: 5))
        XCTAssertFalse(a.staticTexts["Task totals"].exists, "the time template has only time cards")
    }

    func testFillingAFormMakesATask() {
        let a = launch("forms")
        let new = a.buttons["newFormButton"]
        waitEnabled(new)
        let before = a.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'form-'")).count
        new.tap()
        let rows = a.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'form-'"))
        let more = expectation(for: NSPredicate(format: "count == %d", before + 1), evaluatedWith: rows)
        wait(for: [more], timeout: 5)
        rows.element(boundBy: before).tap()
        let title = a.textFields["formAnswer-0"]
        XCTAssertTrue(title.waitForExistence(timeout: 5))
        title.tap()
        let tag = "\(Int.random(in: 100000...999999))"
        title.typeText("From the form \(tag)")
        a.buttons["formSubmit"].tap()
        let msg = a.staticTexts["formMessage"]
        XCTAssertTrue(msg.waitForExistence(timeout: 5))
        XCTAssertTrue(msg.label.hasPrefix("Submitted."), msg.label)
    }

    func testDrawAStrokeAndAddANoteOnAWhiteboard() {
        let a = launch("whiteboards")
        let new = a.buttons["newBoardButton"]
        waitEnabled(new)
        let rows = a.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'board-'"))
        let before = rows.count
        new.tap()
        let more = expectation(for: NSPredicate(format: "count == %d", before + 1), evaluatedWith: rows)
        wait(for: [more], timeout: 5)
        let board = rows.element(boundBy: before)
        board.tap()
        let canvas = a.windows.firstMatch
        let from = canvas.coordinate(withNormalizedOffset: CGVector(dx: 0.3, dy: 0.4))
        let to = canvas.coordinate(withNormalizedOffset: CGVector(dx: 0.6, dy: 0.5))
        from.press(forDuration: 0.1, thenDragTo: to)
        a.segmentedControls["boardTool"].buttons["Sticky note"].tap()
        canvas.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.7)).tap()
        let note = a.descendants(matching: .any).matching(NSPredicate(format: "identifier BEGINSWITH 'note-'")).firstMatch
        XCTAssertTrue(note.waitForExistence(timeout: 5))
        a.navigationBars.buttons.element(boundBy: 0).tap()
        XCTAssertTrue(board.waitForExistence(timeout: 5))
        XCTAssertTrue(board.label.contains("1 strokes") && board.label.contains("1 notes"), board.label)
    }

    /// The Comment tool pins a comment (held to 30 characters) where the
    /// board is tapped; a tap on its pin opens it, to react and reply.
    func testACommentIsPinnedAndTakesAReactionAndAReply() {
        let a = launch("whiteboards")
        let new = a.buttons["newBoardButton"]
        waitEnabled(new)
        let rows = a.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'board-'"))
        let before = rows.count
        new.tap()
        let more = expectation(for: NSPredicate(format: "count == %d", before + 1), evaluatedWith: rows)
        wait(for: [more], timeout: 5)
        rows.element(boundBy: before).tap()
        let canvas = a.windows.firstMatch
        a.segmentedControls["boardTool"].buttons["Comment"].tap()
        canvas.coordinate(withNormalizedOffset: CGVector(dx: 0.4, dy: 0.5)).tap()
        let field = a.textFields["newBoardComment"]
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        field.typeText("Move the login box up a little, please")
        XCTAssertEqual(field.value as? String, "Move the login box up a little", "held to 30 characters")
        a.buttons["postBoardComment"].tap()
        // posting opens it
        let text = a.staticTexts["boardCommentText"]
        XCTAssertTrue(text.waitForExistence(timeout: 5))
        XCTAssertEqual(text.label, "Move the login box up a little")
        let thumbs = a.buttons["React 👍"]
        XCTAssertTrue(thumbs.waitForExistence(timeout: 5))
        thumbs.tap()
        XCTAssertTrue(a.buttons["👍 1, yours"].waitForExistence(timeout: 5))
        let reply = a.textFields["boardCommentReply"]
        reply.tap()
        reply.typeText("On it")
        a.buttons["sendBoardCommentReply"].tap()
        XCTAssertTrue(a.staticTexts["On it"].waitForExistence(timeout: 5))
        a.buttons["Done"].tap()
        // its pin opens it again, whatever the tool
        a.segmentedControls["boardTool"].buttons["Pen"].tap()
        let pin = a.descendants(matching: .any).matching(NSPredicate(format: "identifier BEGINSWITH 'comment-'")).firstMatch
        XCTAssertTrue(pin.waitForExistence(timeout: 5))
        pin.tap()
        XCTAssertTrue(text.waitForExistence(timeout: 5))
        a.buttons["deleteBoardComment"].tap()
        XCTAssertFalse(pin.waitForExistence(timeout: 2), "its author deleted it")
    }

    /// One swipe of the eraser over two strokes takes both off the board
    /// (they stay off after leaving it), and one Undo brings both back.
    func testOneEraserSwipeErasesStrokesInOneUndoStep() {
        let a = launch("whiteboards")
        let new = a.buttons["newBoardButton"]
        waitEnabled(new)
        let rows = a.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'board-'"))
        let before = rows.count
        new.tap()
        let more = expectation(for: NSPredicate(format: "count == %d", before + 1), evaluatedWith: rows)
        wait(for: [more], timeout: 5)
        let board = rows.element(boundBy: before)
        board.tap()
        let canvas = a.windows.firstMatch
        func at(_ x: CGFloat, _ y: CGFloat) -> XCUICoordinate { canvas.coordinate(withNormalizedOffset: CGVector(dx: x, dy: y)) }
        at(0.3, 0.45).press(forDuration: 0.1, thenDragTo: at(0.7, 0.45))
        at(0.3, 0.55).press(forDuration: 0.1, thenDragTo: at(0.7, 0.55))
        a.segmentedControls["boardTool"].buttons["Eraser"].tap()
        at(0.5, 0.38).press(forDuration: 0.1, thenDragTo: at(0.5, 0.65))
        let back = a.navigationBars.buttons.element(boundBy: 0)
        back.tap()
        XCTAssertTrue(board.waitForExistence(timeout: 5))
        XCTAssertTrue(board.label.contains("0 strokes"), board.label)
        board.tap()
        let undo = a.buttons["boardUndo"]
        waitEnabled(undo)
        undo.tap()
        back.tap()
        XCTAssertTrue(board.waitForExistence(timeout: 5))
        XCTAssertTrue(board.label.contains("2 strokes"), board.label)
    }

    /// The Mac app's shapes and lines: a shape put down and named, a line
    /// dragged from it to a second one, the first moved, then deleted with
    /// its line.
    func testShapesAndLinesOnAWhiteboard() {
        let a = launch("whiteboards")
        let new = a.buttons["newBoardButton"]
        waitEnabled(new)
        let rows = a.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'board-'"))
        let before = rows.count
        new.tap()
        wait(for: [expectation(for: NSPredicate(format: "count == %d", before + 1), evaluatedWith: rows)], timeout: 5)
        rows.element(boundBy: before).tap()
        let canvas = a.otherElements["boardCanvas"]
        XCTAssertTrue(canvas.waitForExistence(timeout: 5))
        let at = { (x: Double, y: Double) in canvas.coordinate(withNormalizedOffset: CGVector(dx: x, dy: y)) }
        // a diamond, named in the sheet that opens
        a.segmentedControls["boardTool"].buttons["Shape"].tap()
        a.segmentedControls["boardShapeKind"].buttons["Diamond"].tap()
        at(0.3, 0.3).tap()
        let text = a.textViews["shapeText"]
        XCTAssertTrue(text.waitForExistence(timeout: 5))
        text.tap()
        text.typeText("Valid?")
        a.buttons["shapeSave"].tap()
        // a box below it, then a line from the diamond to the box
        a.segmentedControls["boardTool"].buttons["Shape"].tap()
        a.segmentedControls["boardShapeKind"].buttons["Rectangle"].tap()
        at(0.3, 0.7).tap()
        XCTAssertTrue(a.buttons["shapeSave"].waitForExistence(timeout: 5))
        a.buttons["shapeSave"].tap()
        a.segmentedControls["boardTool"].buttons["Line"].tap()
        at(0.3, 0.3).press(forDuration: 0.1, thenDragTo: at(0.3, 0.7))
        XCTAssertEqual(canvas.value as? String, "2 shapes, 1 lines")
        // moved with the Select tool, which leaves it picked with its bar;
        // a tap on it then opens it again, and Delete takes its line
        a.segmentedControls["boardTool"].buttons["Select"].tap()
        at(0.3, 0.3).press(forDuration: 0.1, thenDragTo: at(0.7, 0.3))
        XCTAssertTrue(a.otherElements["pickBar"].waitForExistence(timeout: 5))
        at(0.7, 0.3).tap()
        XCTAssertTrue(a.buttons["shapeDelete"].waitForExistence(timeout: 5))
        XCTAssertEqual(text.value as? String, "Valid?")
        a.buttons["shapeDelete"].tap()
        let after = NSPredicate(format: "value == %@", "1 shapes, 0 lines")
        wait(for: [expectation(for: after, evaluatedWith: canvas)], timeout: 5)
    }

    func testABoardsCopiedLinkOpensIt() {
        let a = launch("whiteboards")
        let new = a.buttons["newBoardButton"]
        waitEnabled(new)
        let rows = a.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'board-'"))
        let before = rows.count
        new.tap()
        let more = expectation(for: NSPredicate(format: "count == %d", before + 1), evaluatedWith: rows)
        wait(for: [more], timeout: 5)
        let board = rows.element(boundBy: before)
        let id = String(board.identifier.dropFirst("board-".count))
        board.tap()
        let menu = a.buttons["boardMenu"]
        XCTAssertTrue(menu.waitForExistence(timeout: 5))
        menu.tap()
        let copy = a.buttons["boardCopyLink"]
        XCTAssertTrue(copy.waitForExistence(timeout: 5))
        copy.tap()
        XCTAssertTrue(a.staticTexts["Link copied"].waitForExistence(timeout: 3))
        // the link, opened from outside the app, brings the same board up
        // with Whiteboards under it
        a.terminate()
        let b = launchFresh(["-wbOpenURL", "workboard://whiteboard/\(id)"])
        XCTAssertTrue(b.segmentedControls["boardTool"].waitForExistence(timeout: 10))
        XCTAssertTrue(b.buttons["boardMenu"].exists)
        b.navigationBars.buttons.element(boundBy: 0).tap()
        XCTAssertTrue(b.buttons["board-\(id)"].waitForExistence(timeout: 10))
    }

    /// A shape put down, made bigger by its corner, then both taken back
    /// with Undo and one put back with Redo.
    func testResizingAShapeThenUndoAndRedo() {
        let a = launch("whiteboards")
        let new = a.buttons["newBoardButton"]
        waitEnabled(new)
        let rows = a.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'board-'"))
        let before = rows.count
        new.tap()
        wait(for: [expectation(for: NSPredicate(format: "count == %d", before + 1), evaluatedWith: rows)], timeout: 5)
        rows.element(boundBy: before).tap()
        let canvas = a.otherElements["boardCanvas"]
        XCTAssertTrue(canvas.waitForExistence(timeout: 5))
        let mid = canvas.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.45))
        a.segmentedControls["boardTool"].buttons["Shape"].tap()
        a.segmentedControls["boardShapeKind"].buttons["Rectangle"].tap()
        mid.tap()
        XCTAssertTrue(a.buttons["shapeSave"].waitForExistence(timeout: 5))
        a.buttons["shapeSave"].tap()
        XCTAssertEqual(canvas.value as? String, "1 shapes, 0 lines")
        // picked, then its lower right corner (a 150 x 64 box) pulled out
        a.segmentedControls["boardTool"].buttons["Select"].tap()
        mid.tap()
        XCTAssertTrue(a.otherElements["pickBar"].waitForExistence(timeout: 5))
        mid.withOffset(CGVector(dx: 75, dy: 32)).press(forDuration: 0.1, thenDragTo: mid.withOffset(CGVector(dx: 130, dy: 80)))
        let undo = a.buttons["boardUndo"]
        undo.tap()
        XCTAssertEqual(canvas.value as? String, "1 shapes, 0 lines")
        undo.tap()
        wait(for: [expectation(for: NSPredicate(format: "value == %@", "0 shapes, 0 lines"), evaluatedWith: canvas)], timeout: 5)
        XCTAssertFalse(undo.isEnabled)
        a.buttons["boardRedo"].tap()
        wait(for: [expectation(for: NSPredicate(format: "value == %@", "1 shapes, 0 lines"), evaluatedWith: canvas)], timeout: 5)
    }

    /// A board started from the Mac's Organizational Chart template, everything on it
    /// picked from the board's menu, then deleted together.
    func testATemplateBoardPickedAndDeletedTogether() {
        let a = launch("whiteboards")
        let card = a.buttons["template-Organizational Chart"]
        XCTAssertTrue(card.waitForExistence(timeout: 10))
        card.tap()
        let canvas = a.otherElements["boardCanvas"]
        XCTAssertTrue(canvas.waitForExistence(timeout: 5))
        XCTAssertEqual(canvas.value as? String, "4 shapes, 3 lines")
        a.segmentedControls["boardTool"].buttons["Select"].tap()
        a.buttons["boardMenu"].tap()
        a.buttons["Select all"].tap()
        let delete = a.buttons["pickDelete"]
        XCTAssertTrue(delete.waitForExistence(timeout: 5))
        delete.tap()
        wait(for: [expectation(for: NSPredicate(format: "value == %@", "0 shapes, 0 lines"), evaluatedWith: canvas)], timeout: 5)
        // one Undo brings all of it back
        a.buttons["boardUndo"].tap()
        wait(for: [expectation(for: NSPredicate(format: "value == %@", "4 shapes, 3 lines"), evaluatedWith: canvas)], timeout: 5)
    }

    /// Two boards made, one starred from its row's swipe, then found by
    /// Favorites and by name, as in the Mac's whiteboard library.
    func testWhiteboardsStarredShowInFavoritesAndSearchByName() {
        let a = launch("whiteboards")
        let new = a.buttons["newBoardButton"]
        waitEnabled(new)
        let rows = a.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'board-'"))
        let before = rows.count
        new.tap()
        new.tap()
        wait(for: [expectation(for: NSPredicate(format: "count == %d", before + 2), evaluatedWith: rows)], timeout: 5)
        let first = rows.element(boundBy: before)
        let second = rows.element(boundBy: before + 1)
        let starredId = first.identifier
        let secondName = second.label.components(separatedBy: ",").first ?? ""
        // read now: once a filter or the search narrows the list, the row at
        // this index is another one or none
        let secondId = second.identifier
        first.swipeRight()
        a.buttons["Add to Favorites"].tap()
        // Favorites keeps only the starred one
        a.buttons["boardFilter"].tap()
        a.buttons["Favorites"].tap()
        let shown = expectation(for: NSPredicate(format: "count == 1"), evaluatedWith: rows)
        wait(for: [shown], timeout: 5)
        XCTAssertEqual(rows.firstMatch.identifier, starredId)
        // All again, then the other one by part of its name, any case
        a.buttons["boardFilter"].tap()
        a.buttons["All Whiteboards"].tap()
        let field = a.searchFields.firstMatch
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        field.tap()
        field.typeText(secondName.uppercased())
        let found = NSPredicate(format: "identifier == %@", secondId)
        XCTAssertTrue(rows.matching(found).firstMatch.waitForExistence(timeout: 5))
        field.typeText("zzz")
        XCTAssertTrue(a.staticTexts["No whiteboard has that name"].waitForExistence(timeout: 5))
    }

    func testATaskTemplateMakesATaskWithItsChecklist() {
        let a = launch("templates")
        let tp = a.buttons["template-builtin:bug-report"]
        waitEnabled(tp)
        tp.tap()
        let name = a.textFields["templateName"]
        XCTAssertTrue(name.waitForExistence(timeout: 5))
        name.tap()
        let tag = "\(Int.random(in: 100000...999999))"
        name.typeText("Crash \(tag)")
        a.buttons["templateUse"].tap()
        let title = a.descendants(matching: .any)["taskName"].firstMatch
        let named = expectation(for: NSPredicate(format: "value == %@", "Crash \(tag)"), evaluatedWith: title)
        wait(for: [named], timeout: 10)
        let count = a.staticTexts["checklistCount"]
        for _ in 0..<8 where !count.exists { a.swipeUp() }
        XCTAssertEqual(count.label, "0/4")
    }
}

extension XCUIApplication {
    func swipeUpAndFind(_ e: XCUIElement) -> Bool {
        for _ in 0..<6 where !e.exists { swipeUp() }
        return e.exists
    }
}
