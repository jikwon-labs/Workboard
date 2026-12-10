import XCTest

/// Settings > MCP connections: making a key, seeing it once with the Claude
/// Code line and the Codex settings, and turning it off (the Mac's src/app/mcp_keys.rs).
final class McpKeysUITests: WorkboardUITestCase {
    func testMakeAKeyAndTurnItOff() {
        let a = launchApp(["-wbReset", "YES", "-wbServer", signInServer])
        join(a, member: 2, email: "mcp@example.test", password: "mcp-password-1")
        a.buttons["settingsButton"].tap()
        let link = a.buttons["mcpLink"]
        XCTAssertTrue(reveal(link, in: a))
        link.tap()
        XCTAssertTrue(a.buttons["mcpCopyAddress"].waitForExistence(timeout: 10))
        XCTAssertTrue(a.staticTexts["No keys yet."].waitForExistence(timeout: 10), "the server's empty list")
        type(a.textFields["mcpKeyName"], "Claude Code")
        a.segmentedControls["mcpKeyAccess"].buttons["Read and write"].tap()
        a.buttons["mcpCreateKey"].tap()
        let key = a.staticTexts["mcpNewKey"]
        XCTAssertTrue(key.waitForExistence(timeout: 10), "the new key, shown once")
        XCTAssertTrue(key.label.hasPrefix("wbm_"), key.label)
        XCTAssertFalse(a.keyboards.firstMatch.exists, "the keyboard goes away")
        XCTAssertTrue(a.buttons["mcpCopyCommand"].exists)
        shot(a, "mcp-new-key")
        a.buttons["mcpCopyKey"].tap()
        XCTAssertTrue(a.staticTexts["mcpCopied"].waitForExistence(timeout: 5))
        // the Codex settings and Done sit under the Claude Code line
        let codex = a.buttons["mcpCopyCodex"]
        XCTAssertTrue(reveal(codex, in: a))
        shot(a, "mcp-codex-settings")
        let done = a.buttons["mcpHideKey"]
        XCTAssertTrue(reveal(done, in: a))
        done.tap()
        XCTAssertFalse(key.waitForExistence(timeout: 1), "hidden after Done")
        // the list sits under the new key's box: down to it
        let row = a.descendants(matching: .any)["mcpKey-Claude Code"]
        XCTAssertTrue(reveal(row, in: a, timeout: 10))
        XCTAssertTrue(row.label.contains("Read and write"), row.label)
        shot(a, "mcp-keys")
        row.swipeLeft()
        a.buttons["mcpTurnOff-Claude Code"].tap()
        XCTAssertTrue(a.staticTexts["No keys yet."].waitForExistence(timeout: 10), "turned off")
    }

    func shot(_ a: XCUIApplication, _ name: String) {
        let s = XCTAttachment(screenshot: a.screenshot())
        s.name = name
        s.lifetime = .keepAlways
        add(s)
    }
}
