// A workspace made on the iPhone: setting up a team server that has none
// yet from the sign-in screen, then another workspace on it from
// Settings > Workspaces > Create workspace. Needs the sign-in fake server:
//   swift run wb-fake-server --port 18788 --sign-in --admin-http --livekit-dev
// It is emptied for the test (/admin/empty) and gets the sample workspace
// back afterwards (/admin/sample) for the tests that come after.

import XCTest

final class NewWorkspaceUITests: WorkboardUITestCase {
    func testSetUpAnEmptyServerThenCreateAnotherWorkspaceOnIt() {
        admin("empty")
        addTeardownBlock { self.admin("sample") }
        let a = launchApp(["-wbReset", "YES", "-wbServer", signInServer])

        // nothing to sign in to: the screen offers to set the server up
        let name = a.textFields["setUpNameField"]
        XCTAssertTrue(name.waitForExistence(timeout: 10), "set-up form on an empty server")
        type(name, "Sam Lee")
        type(a.textFields["setUpEmailField"], "sam.owner@example.test")
        type(a.secureTextFields["setUpPasswordField"], "owner-password-1")
        type(a.secureTextFields["setUpConfirmField"], "owner-password-1")
        a.buttons["setUpButton"].tap()
        XCTAssertTrue(a.buttons["quickFind"].waitForExistence(timeout: 15), "the new workspace opens")

        let first = admin("workspace")
        XCTAssertEqual(first["name"] as? String, "My Workspace")
        XCTAssertEqual(first["members"] as? [String], ["Sam Lee"])
        XCTAssertEqual(first["owners"] as? [Int], [1], "the person who set it up owns it")

        // the owner of the server's first workspace makes another one
        let gear = a.buttons["settingsButton"]
        XCTAssertTrue(gear.waitForExistence(timeout: 10))
        gear.tap()
        let link = a.buttons["createWorkspaceLink"]
        XCTAssertTrue(reveal(link, in: a), "offered to the owner")
        link.tap()
        type(a.textFields["newWorkspaceName"], "Design Team")
        type(a.textFields["newWorkspaceEmails"], "dana.cho@example.test")
        let create = a.buttons["createWorkspaceButton"]
        XCTAssertEqual(create.label, "Create and invite")
        create.tap()

        // Settings closes on the new workspace, with me in it as its owner
        XCTAssertTrue(a.buttons["quickFind"].waitForExistence(timeout: 15))
        let made = { (self.admin("workspace")["made"] as? [[String: Any]]) ?? [] }
        let deadline = Date().addingTimeInterval(10)
        while made().first?["name"] as? String != "Design Team" && Date() < deadline {
            Thread.sleep(forTimeInterval: 0.5)
        }
        XCTAssertEqual(made().map { $0["name"] as? String }, ["Design Team"], "made on the team server")
        gear.tap()
        waitLabel(a.descendants(matching: .any)["currentWorkspace"].firstMatch, contains: "Design Team")
    }
}
