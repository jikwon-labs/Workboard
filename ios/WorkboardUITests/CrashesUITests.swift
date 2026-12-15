import XCTest

/// Settings > Crashes: a report kept on this phone goes to the server, shows
/// in the owner's list with its calls, and goes when marked as fixed (the
/// Mac's src/app/crashes.rs).
final class CrashesUITests: WorkboardUITestCase {
    func testACrashShowsInSettingsAndGoesWhenFixed() {
        let a = launchApp(["-wbReset", "YES", "-wbServer", signInServer, "-wbCrash", "YES"])
        join(a, member: 1, email: "crash-owner@example.test", password: "crash-password-1")
        a.buttons["settingsButton"].tap()
        let link = a.buttons["crashesLink"]
        XCTAssertTrue(reveal(link, in: a))
        link.tap()
        let row = a.buttons["crash-EXC_BREAKPOINT (SIGTRAP)"]
        XCTAssertTrue(row.waitForExistence(timeout: 10), "the report reached the server's list")
        XCTAssertTrue(row.label.contains("iPhone 0.0.1"), row.label)
        shot(a, "crashes")
        row.tap()
        let place = a.descendants(matching: .any)["crashPlace"].firstMatch
        XCTAssertTrue(place.waitForExistence(timeout: 5))
        XCTAssertTrue(place.label.contains("Workboard +0x5678"), place.label)
        XCTAssertTrue(a.descendants(matching: .any)["crashStack"].firstMatch.waitForExistence(timeout: 10), "its calls")
        shot(a, "crash-detail")
        let fix = a.buttons["fixCrash"]
        XCTAssertTrue(fix.waitForExistence(timeout: 5))
        fix.tap()
        XCTAssertTrue(a.staticTexts["noCrashes"].waitForExistence(timeout: 10), "off the list")
    }

    func shot(_ a: XCUIApplication, _ name: String) {
        let s = XCTAttachment(screenshot: a.screenshot())
        s.name = name
        s.lifetime = .keepAlways
        add(s)
    }
}
