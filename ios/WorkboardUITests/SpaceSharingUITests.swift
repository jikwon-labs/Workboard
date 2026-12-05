// Sharing a space with chosen people, and what someone it is shared with
// to view or to comment may do on the iPhone (as on the Mac:
// src/app/sharing.rs; the team server's rules are server/src/spaces.rs).
// Needs the sign-in fake server, where sharing is enforced:
//   swift run wb-fake-server --port 18788 --sign-in --admin-http --livekit-dev

import XCTest

final class SpaceSharingUITests: WorkboardUITestCase {
    /// A fresh start signed in as `member` with a computer's link code.
    func signIn(_ member: Int) -> XCUIApplication {
        let code = admin("link-code?member=\(member)")["code"] as! String
        let a = launchApp(["-wbReset", "YES", "-wbOpenURL", "workboard://link?server=127.0.0.1:\(signInPort)&code=\(code)"])
        XCTAssertTrue(a.buttons["quickFind"].waitForExistence(timeout: 15), "signed in as member \(member)")
        return a
    }

    func open(space name: String, in a: XCUIApplication) {
        goHome(a)
        let row = a.buttons.matching(NSPredicate(format: "label CONTAINS %@", name)).firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 10), "\(name) on Home")
        row.tap()
        XCTAssertTrue(a.buttons["spaceMenu"].waitForExistence(timeout: 5), "in \(name)")
    }

    /// From the space to its one list (a new space has one, called List) and its task.
    func openTask(_ name: String, in a: XCUIApplication) {
        let list = a.buttons.matching(NSPredicate(format: "label BEGINSWITH 'List'")).firstMatch
        XCTAssertTrue(list.waitForExistence(timeout: 5))
        list.tap()
        let task = a.staticTexts[name]
        XCTAssertTrue(task.waitForExistence(timeout: 10), "\(name) in the list")
        XCTAssertFalse(a.buttons["addTaskButton"].exists, "no + where I may not edit")
        task.tap()
        XCTAssertTrue(a.buttons["statusMenu"].waitForExistence(timeout: 5), "on \(name)")
    }

    func testAViewerOnlyReadsASharedSpaceAndACommenterComments() {
        let tag = "\(Int.random(in: 100000...999999))"
        let space = "Shared \(tag)"
        let taskName = "Read me \(tag)"

        // the owner makes a space with a task in it, and shares it with
        // Alex to view and Sam to comment
        var a = signIn(1)
        let new = a.buttons["newSpaceButton"]
        waitEnabled(new)
        new.tap()
        let nameField = a.alerts.textFields.firstMatch
        XCTAssertTrue(nameField.waitForExistence(timeout: 5))
        nameField.typeText(space)
        a.alerts.buttons["Create"].tap()
        open(space: space, in: a)
        let list = a.buttons.matching(NSPredicate(format: "label BEGINSWITH 'List'")).firstMatch
        XCTAssertTrue(list.waitForExistence(timeout: 5))
        list.tap()
        a.buttons["addTaskButton"].tap()
        let taskField = a.textFields["newTaskField"]
        XCTAssertTrue(taskField.waitForExistence(timeout: 5))
        taskField.typeText(taskName + "\n")
        XCTAssertTrue(a.staticTexts[taskName].waitForExistence(timeout: 5))
        a.navigationBars.buttons.element(boundBy: 0).tap()

        let menu = a.buttons["spaceMenu"]
        waitEnabled(menu)
        menu.tap()
        a.buttons["shareSpaceButton"].tap()
        let chosen = a.buttons["shareChosen"]
        XCTAssertTrue(chosen.waitForExistence(timeout: 5))
        XCTAssertFalse(a.staticTexts["sharingNotEnforced"].exists, "kept on a server with sign-in")
        chosen.tap()
        for (member, level, shown) in [(2, "view", "View"), (3, "comment", "Comment")] {
            let add = a.buttons["addPersonMenu"]
            XCTAssertTrue(add.waitForExistence(timeout: 5))
            add.tap()
            a.buttons["addPerson-\(member)"].tap()
            let levelMenu = a.buttons["levelMenu-\(member)"]
            XCTAssertTrue(levelMenu.waitForExistence(timeout: 5))
            XCTAssertEqual(levelMenu.value as? String, "Edit", "someone added can edit, as on the Mac")
            levelMenu.tap()
            a.buttons["level-\(member)-\(level)"].tap()
            let set = expectation(for: NSPredicate(format: "value == %@", shown), evaluatedWith: levelMenu)
            wait(for: [set], timeout: 5)
        }
        a.buttons["saveSharing"].tap()
        waitEnabled(menu)
        // time for the change to reach the server before the next sign-in
        sleep(3)

        // Alex: a note says View only; the space menu has no New list or
        // statuses, only who it is shared with, which Alex can't change
        a = signIn(2)
        open(space: space, in: a)
        let note = a.buttons["levelNote"]
        XCTAssertTrue(note.waitForExistence(timeout: 10))
        waitLabel(note, contains: "View only")
        // on the badge itself: the element is as wide as its row, and since
        // iOS 27 a tap on the empty part of the row misses the button
        note.staticTexts.firstMatch.tap()
        let detail = a.staticTexts["levelNoteDetail"]
        XCTAssertTrue(detail.waitForExistence(timeout: 5))
        waitLabel(detail, contains: "shared with you to read")
        a.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.9)).tap()
        let viewerMenu = a.buttons["spaceMenu"]
        waitEnabled(viewerMenu)
        viewerMenu.tap()
        let share = a.buttons["shareSpaceButton"]
        XCTAssertTrue(share.waitForExistence(timeout: 5))
        XCTAssertFalse(a.buttons["newListButton"].exists)
        XCTAssertFalse(a.buttons["editStatusesButton"].exists)
        share.tap()
        let close = a.buttons["closeSharing"]
        XCTAssertTrue(close.waitForExistence(timeout: 5))
        XCTAssertFalse(a.buttons["saveSharing"].exists)
        XCTAssertFalse(a.buttons["shareEveryone"].isEnabled)
        XCTAssertTrue(a.staticTexts["sharingReadOnly"].exists)
        close.tap()
        // the task: nothing to change and no comment box
        openTask(taskName, in: a)
        XCTAssertFalse(a.buttons["statusMenu"].isEnabled)
        XCTAssertFalse(a.buttons["completeButton"].isEnabled)
        XCTAssertFalse(a.buttons["assigneeMenu"].isEnabled)
        XCTAssertFalse(a.textFields["composer"].exists, "no comments when shared to view")

        // Sam: the same, but comments go in
        a = signIn(3)
        open(space: space, in: a)
        waitLabel(a.buttons["levelNote"], contains: "Can comment")
        openTask(taskName, in: a)
        XCTAssertFalse(a.buttons["statusMenu"].isEnabled)
        let box = a.textFields["composer"]
        XCTAssertTrue(box.waitForExistence(timeout: 5), "comments when shared to comment")
        let comment = "Looks good \(tag)"
        box.tap()
        box.typeText(comment)
        a.buttons["sendButton"].tap()
        XCTAssertTrue(a.staticTexts[comment].waitForExistence(timeout: 5))
    }
}
