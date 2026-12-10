import XCTest

/// Chat's Apps under Direct messages (the Mac sidebar's Apps, src/app/apps.rs):
/// Add apps leads to MCP connections, the new key shows in Apps, and its row
/// leads back to where it is turned off.
final class SidebarAppsUITests: WorkboardUITestCase {
    func testAddAnMcpKeyFromApps() {
        let a = launchApp(["-wbReset", "YES", "-wbServer", signInServer])
        join(a, member: 2, email: "apps@example.test", password: "apps-password-1")
        openPlace(a, "chats")
        let add = a.buttons["addAppsButton"]
        XCTAssertTrue(reveal(add, in: a, timeout: 10))
        add.tap()
        // webhooks and commands are for owners and admins
        XCTAssertTrue(a.buttons["addAppIncoming"].waitForExistence(timeout: 5))
        XCTAssertFalse(a.buttons["addAppIncoming"].isEnabled)
        shot(a, "add-apps")
        a.buttons["addAppMcp"].tap()
        XCTAssertTrue(a.buttons["mcpCopyAddress"].waitForExistence(timeout: 10))
        let name = "Apps \(Int.random(in: 1000...9999))"
        type(a.textFields["mcpKeyName"], name)
        a.buttons["mcpCreateKey"].tap()
        XCTAssertTrue(a.staticTexts["mcpNewKey"].waitForExistence(timeout: 10))
        let done = a.buttons["mcpHideKey"]
        XCTAssertTrue(reveal(done, in: a))
        done.tap()
        a.navigationBars.buttons.element(boundBy: 0).tap()
        a.buttons["Cancel"].firstMatch.tap()
        // the key is one of the apps now
        let row = a.buttons["app-\(name)"]
        XCTAssertTrue(reveal(row, in: a, timeout: 10))
        shot(a, "chat-apps")
        row.tap()
        let key = a.descendants(matching: .any)["mcpKey-\(name)"]
        XCTAssertTrue(reveal(key, in: a, timeout: 10))
        key.swipeLeft()
        a.buttons["mcpTurnOff-\(name)"].tap()
        XCTAssertFalse(key.waitForExistence(timeout: 3), "turned off")
    }

    func shot(_ a: XCUIApplication, _ name: String) {
        let s = XCTAttachment(screenshot: a.screenshot())
        s.name = name
        s.lifetime = .keepAlways
        add(s)
    }
}
