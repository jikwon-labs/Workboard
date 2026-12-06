// What every UI test shares: the fake servers' addresses, the launch
// arguments, a base class that launches the app and waits for controls, and
// helpers for the test-only admin HTTP and the sign-in screens.

import ObjectiveC
import XCTest

/// The fake servers from docs/ios-design.md (start them from ios/WorkboardKit).
/// They sit on three ports in a row from 18787, or from WB_UI_PORT
/// (`TEST_RUNNER_WB_UI_PORT=18797 xcodebuild test ...`), so two test runs
/// on two simulators each have their own servers.
let openPort = ProcessInfo.processInfo.environment["WB_UI_PORT"].flatMap { Int($0) } ?? 18787
/// swift run wb-fake-server --port 18787
let openServer = "ws://127.0.0.1:\(openPort)"
/// swift run wb-fake-server --port 18788 --sign-in --admin-http --livekit-dev
let signInPort = openPort + 1
let signInServer = "ws://127.0.0.1:\(signInPort)"
/// swift run wb-fake-server --port 18789 --admin-http
let adminPort = openPort + 2
let adminServer = "ws://127.0.0.1:\(adminPort)"

/// Added to every launch: no saved or strong passwords offered, so iOS's
/// "Use Strong Password" sheet never takes over the keyboard mid-typing.
/// Every UI test runs the app in English, whatever language the simulator
/// is set to (KoreanUITests checks the Korean screens).
let testArgs = ["-wbNoPasswordAutoFill", "YES", "-AppleLanguages", "(en)", "-AppleLocale", "en_US"]

/// Waits for a row of a long form (Settings), scrolling down to it: rows
/// below the screen aren't made until they come into view.
func reveal(_ e: XCUIElement, in a: XCUIApplication, timeout: TimeInterval = 5) -> Bool {
    // clear of the bars at the top and the bottom
    let top = a.frame.height * 0.15, bottom = a.frame.height * 0.9
    func shown() -> Bool {
        e.exists && e.isHittable && e.frame.minY > top && e.frame.maxY < bottom
    }
    if e.waitForExistence(timeout: timeout) && shown() { return true }
    // short drags: a whole swipe flung rows past the screen and the next
    // one past it the other way (Settings' Sign out button)
    func drag(_ from: CGFloat, _ to: CGFloat) {
        a.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: from))
            .press(forDuration: 0.05, thenDragTo: a.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: to)))
    }
    for i in 0..<30 where !shown() {
        if e.exists && e.frame.minY <= top {
            drag(0.4, 0.6) // above: back up
        } else if e.exists || i < 15 {
            drag(0.75, 0.45) // below, or not made yet: further down
        } else {
            drag(0.4, 0.7) // not found going down: further up
        }
    }
    // let the scroll come to rest, or a tap lands where the row was
    usleep(800_000)
    return shown()
}

/// The hardware keyboard's Return key, for typeKey. XCTest on iOS 27 sends
/// nothing at all for XCUIKeyboardKey.return ("\r"); "\n" reaches the app
/// as the Return key a real keyboard sends (key code 40, characters "\r").
let returnKey = "\n"

/// A row of the menu that is open, by its identifier. iOS 27 drops the
/// identifiers of the rows of a menu opened from the navigation bar (a
/// toolbar Menu, and the menus inside it); a row there has none, so it is
/// found by its label instead (the UI tests run in English).
func menuRow(_ a: XCUIApplication, _ id: String, label: String) -> XCUIElement {
    a.buttons.matching(NSPredicate(format: "identifier == %@ OR (identifier == '' AND label == %@)", id, label)).firstMatch
}

/// The text field of the alert that is open, by its identifier. iOS 27
/// drops the identifier of a TextField in an .alert, so there it is the
/// alert's field without one.
func alertField(_ a: XCUIApplication, _ id: String) -> XCUIElement {
    a.alerts.textFields.matching(NSPredicate(format: "identifier == %@ OR identifier == ''", id)).firstMatch
}

/// A row of the menu that is open, by its label, scrolled to: iOS 27's
/// menus have taller rows, so the last rows of a long one (a task's menu)
/// are below the screen and not made until the menu scrolls. Only the
/// menu's rows count, not a button of the same name behind it (a Table cell
/// saying "REVIEW"). For a row with an identifier, use menuRow.
func longMenuRow(_ a: XCUIApplication, _ label: String, timeout: TimeInterval = 5) -> XCUIElement {
    let row = a.collectionViews.buttons.matching(NSPredicate(format: "label == %@", label)).firstMatch
    if row.waitForExistence(timeout: timeout) && row.isHittable { return row }
    // the open menu's rows are the last collection view on screen
    let menu = a.collectionViews.element(boundBy: max(a.collectionViews.count - 1, 0))
    for _ in 0..<6 where !(row.exists && row.isHittable) {
        menu.swipeUp()
    }
    return row
}

/// Turns a Toggle over. On iOS 27 a tap in the middle of a form row's
/// switch lands on its label, which does nothing: tap the switch itself.
func flip(_ s: XCUIElement) {
    let inner = s.switches.firstMatch
    if inner.exists {
        inner.tap()
    } else {
        s.coordinate(withNormalizedOffset: CGVector(dx: 0.95, dy: 0.5)).tap()
    }
}

extension XCTestCase {
    /// Test-only admin call on the sign-in server (blocking; UI tests run on the main thread).
    @discardableResult
    func admin(_ path: String) -> [String: Any] { admin(port: signInPort, path) }

    /// Test-only admin call on a fake server started with --admin-http.
    @discardableResult
    func admin(port: Int, _ path: String) -> [String: Any] {
        var req = URLRequest(url: URL(string: "http://127.0.0.1:\(port)/admin/\(path)")!)
        req.httpMethod = "POST"
        var out: [String: Any] = [:]
        let done = expectation(description: "admin \(path)")
        URLSession.shared.dataTask(with: req) { data, _, _ in
            out = data.flatMap { try? JSONSerialization.jsonObject(with: $0) as? [String: Any] } ?? [:]
            done.fulfill()
        }.resume()
        wait(for: [done], timeout: 10)
        return out
    }

    /// A message from someone else (test-only HTTP on the 18789 server).
    func say(_ text: String, channel: Int, author: Int = 2) {
        var c = URLComponents(string: "http://127.0.0.1:\(adminPort)/admin/say")!
        c.queryItems = [.init(name: "channel", value: "\(channel)"), .init(name: "author", value: "\(author)"), .init(name: "text", value: text)]
        var req = URLRequest(url: c.url!)
        req.httpMethod = "POST"
        let done = expectation(description: "say")
        URLSession.shared.dataTask(with: req) { _, _, _ in done.fulfill() }.resume()
        wait(for: [done], timeout: 10)
    }

    func waitLabel(_ e: XCUIElement, contains s: String, timeout: TimeInterval = 8, file: StaticString = #filePath, line: UInt = #line) {
        let ok = XCTWaiter().wait(for: [XCTNSPredicateExpectation(predicate: NSPredicate(format: "label CONTAINS %@", s), object: e)], timeout: timeout)
        XCTAssertEqual(ok, .completed, "\"\(s)\" not in \"\(e.exists ? e.label : "(missing)")\"", file: file, line: line)
    }

    func type(_ field: XCUIElement, _ text: String) {
        XCTAssertTrue(field.waitForExistence(timeout: 5), "\(field) missing")
        field.tap()
        if let old = field.value as? String, !old.isEmpty, old != field.placeholderValue {
            field.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: old.count))
        }
        guard field.elementType == .secureTextField, !text.isEmpty else {
            field.typeText(text)
            return
        }
        // launched with -wbNoPasswordAutoFill (testArgs), the app asks for
        // no strong password, so the typing lands whole; wait until the
        // field shows every character. Should iOS still offer one, close it
        // once it is up and type again.
        field.typeText(text)
        let app = XCUIApplication()
        func count() -> Int { ((field.value as? String).flatMap { $0 == field.placeholderValue ? nil : $0 } ?? "").count }
        let full = NSPredicate { _, _ in count() == text.count }
        for _ in 0..<3 {
            if XCTWaiter().wait(for: [XCTNSPredicateExpectation(predicate: full, object: field)], timeout: 3) == .completed { return }
            let offer = app.buttons["GenerateStrongPasswordButton"]
            if offer.exists {
                app.buttons["xmark"].tap()
                let closed = XCTNSPredicateExpectation(predicate: NSPredicate(format: "exists == false"), object: offer)
                _ = XCTWaiter().wait(for: [closed], timeout: 3)
            }
            if !((field.value(forKey: "hasKeyboardFocus") as? Bool) ?? false) { field.tap() }
            field.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: max(count(), 1)) + text)
        }
        XCTFail("could not type into \(field)")
    }

    /// Join with a fresh invite code from the sign-in screen, choosing a password.
    func join(_ a: XCUIApplication, member: Int, email: String? = nil, password: String) {
        let code = admin("invite?member=\(member)")["code"] as! String
        let toInvite = a.buttons["inviteModeButton"]
        XCTAssertTrue(toInvite.waitForExistence(timeout: 10), "sign-in screen")
        toInvite.tap()
        type(a.textFields["inviteField"], code)
        if let email { type(a.textFields["inviteEmailField"], email) }
        type(a.secureTextFields["newPasswordField"], password)
        type(a.secureTextFields["confirmPasswordField"], password)
        a.buttons["joinButton"].tap()
        XCTAssertTrue(a.buttons["quickFind"].waitForExistence(timeout: 10), "signed in")
    }

    /// Taps Allow on a system permission alert (microphone, Photos) if one
    /// is up, in English or Korean: the alert is the simulator's language,
    /// not the app's. iOS 27 shows its buttons twice, one inside the other.
    @discardableResult
    func allowSystemAlert(timeout: TimeInterval = 0) -> Bool {
        let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
        let allow = springboard.alerts.buttons.matching(NSPredicate(format: "label IN {'Allow', 'OK', '허용', '확인'}")).firstMatch
        guard allow.waitForExistence(timeout: timeout) else { return false }
        allow.tap()
        return true
    }

    func signOut(_ a: XCUIApplication) {
        a.buttons["settingsButton"].tap()
        let out = a.buttons["signOutButton"]
        XCTAssertTrue(reveal(out, in: a))
        out.tap()
        XCTAssertTrue(a.textFields["emailField"].waitForExistence(timeout: 10), "back on the sign-in screen")
    }
}

/// A test that stops at its first failure, with helpers to launch the app.
/// iOS 27 never reports the app idle while a long-press menu is open on a
/// row that can be dragged (List rows, Planner chips, chat rows), and XCTest
/// waits up to 60 seconds for idle before and after every step: one menu
/// test took 11 minutes. So while the menu a long press opened is up, XCTest
/// doesn't wait for idle (the steps there find the menu's rows with
/// waitForExistence as everywhere else). The first tap after it, the one
/// that picks a row and closes the menu, waits for idle again once it is
/// done, so what follows sees the screen the row's action left. A tap on a
/// row that opens a menu of its own (a ">" at its end) leaves a menu open.
enum IdleWait {
    private enum State { case normal, pressing, menuOpen, tapping }
    nonisolated(unsafe) private static var state = State.normal
    /// A menu left open (the test moved on another way) stops counting then.
    nonisolated(unsafe) private static var openSince = Date.distantPast
    nonisolated(unsafe) private static var done = false

    /// Whether XCTest's wait for idle before (pre) or after an event is skipped.
    private static func skip(pre: Bool) -> Bool {
        if state != .normal && Date().timeIntervalSince(openSince) > 30 { state = .normal }
        switch state {
        case .normal: return false
        case .pressing: return true
        case .menuOpen: return true
        case .tapping:
            if pre { return true }
            state = .normal
            return false
        }
    }

    static func install() {
        guard !done else { return }
        done = true
        // XCTest's own wait for idle (private, so looked up by name: if a
        // newer Xcode renames it nothing changes and the waits stay)
        if let cls = NSClassFromString("XCUIApplicationProcess") {
            let one = NSSelectorFromString("waitForQuiescenceIncludingAnimationsIdle:")
            if let m = class_getInstanceMethod(cls, one) {
                typealias F = @convention(c) (AnyObject, Selector, Bool) -> Void
                let orig = unsafeBitCast(method_getImplementation(m), to: F.self)
                let b: @convention(block) (AnyObject, Bool) -> Void = { me, anim in
                    if !skip(pre: false) { orig(me, one, anim) }
                }
                method_setImplementation(m, imp_implementationWithBlock(b))
            }
            let two = NSSelectorFromString("waitForQuiescenceIncludingAnimationsIdle:isPreEvent:")
            if let m = class_getInstanceMethod(cls, two) {
                typealias F = @convention(c) (AnyObject, Selector, Bool, Bool) -> Void
                let orig = unsafeBitCast(method_getImplementation(m), to: F.self)
                let b: @convention(block) (AnyObject, Bool, Bool) -> Void = { me, anim, pre in
                    if !skip(pre: pre) { orig(me, two, anim, pre) }
                }
                method_setImplementation(m, imp_implementationWithBlock(b))
            }
        }
        // a long press (one that only presses, not one that drags) opens a menu
        let press = #selector(XCUIElement.press(forDuration:))
        if let m = class_getInstanceMethod(XCUIElement.self, press) {
            typealias F = @convention(c) (AnyObject, Selector, TimeInterval) -> Void
            let orig = unsafeBitCast(method_getImplementation(m), to: F.self)
            let b: @convention(block) (AnyObject, TimeInterval) -> Void = { me, d in
                guard d >= 0.8 else { return orig(me, press, d) }
                state = .pressing
                openSince = Date()
                orig(me, press, d)
                state = .menuOpen
            }
            method_setImplementation(m, imp_implementationWithBlock(b))
        }
        // the tap that picks a row closes the menu
        let tap = NSSelectorFromString("tap")
        if let m = class_getInstanceMethod(XCUIElement.self, tap) {
            typealias F = @convention(c) (AnyObject, Selector) -> Void
            let orig = unsafeBitCast(method_getImplementation(m), to: F.self)
            let b: @convention(block) (AnyObject) -> Void = { me in
                if state == .menuOpen {
                    // a row with a ">" (Priority, Status) opens its own
                    // menu in place: still a menu after the tap
                    if (me as? XCUIElement)?.images["chevron.forward"].exists == true {
                        openSince = Date()
                    } else {
                        state = .tapping
                    }
                }
                orig(me, tap)
                if state == .tapping { state = .normal }
            }
            method_setImplementation(m, imp_implementationWithBlock(b))
        }
    }
}

class WorkboardUITestCase: XCTestCase {
    /// Back to Home, one "<" at a time.
    func goHome(_ a: XCUIApplication) {
        let home = a.buttons["quickFind"]
        for _ in 0..<6 where !home.waitForExistence(timeout: 1) {
            a.navigationBars.buttons.element(boundBy: 0).tap()
        }
        XCTAssertTrue(home.waitForExistence(timeout: 5), "on Home")
    }

    /// Opens a place (inbox, today, upcoming, chats, docs, tools) from Home.
    func openPlace(_ a: XCUIApplication, _ place: String) {
        goHome(a)
        let row = a.buttons["place-\(place)"]
        XCTAssertTrue(row.waitForExistence(timeout: 5))
        row.tap()
    }

    /// Unfolds a task's More details (tags, dates, fields, links, files, time).
    func showTaskDetails(_ a: XCUIApplication) {
        let toggle = a.buttons["taskDetailsToggle"]
        scrollTo(toggle, in: a)
        if toggle.value as? String != "Shown" { toggle.tap() }
        XCTAssertTrue(wait(for: toggle, value: "Shown"))
    }

    private func wait(for e: XCUIElement, value: String) -> Bool {
        let done = expectation(for: NSPredicate(format: "value == %@", value), evaluatedWith: e)
        return XCTWaiter().wait(for: [done], timeout: 5) == .completed
    }

    override func setUp() {
        continueAfterFailure = false
        IdleWait.install()
    }

    /// Launches the app with these arguments (and `testArgs`).
    func launchApp(_ args: [String]) -> XCUIApplication {
        let a = XCUIApplication()
        a.launchArguments = args + testArgs
        a.launch()
        return a
    }

    /// Launches the app from a fresh start on `server`, as member 1.
    func launchFresh(_ extra: [String] = [], server: String = openServer) -> XCUIApplication {
        launchApp(["-wbReset", "YES", "-wbServer", server, "-wbMe", "1"] + extra)
    }

    /// Waits for `e` to be there and enabled (buttons wait for the first sync).
    func waitEnabled(_ e: XCUIElement) {
        XCTAssertTrue(e.waitForExistence(timeout: 10))
        let enabled = expectation(for: NSPredicate(format: "isEnabled == true"), evaluatedWith: e)
        wait(for: [enabled], timeout: 10)
    }

    /// Scrolls the form up until `e` is there (rows below the fold aren't made yet).
    func scrollTo(_ e: XCUIElement, in a: XCUIApplication) {
        var swiped = false
        // a row scrolled under the navigation bar still counts as hittable,
        // but a tap on it lands on the bar (the Repeat menu never opened)
        let bar = a.navigationBars.firstMatch
        let top = bar.exists ? bar.frame.maxY : 0
        // until it is below the bar and well clear of the comment box at the
        // bottom; once it is on screen, small drags, so a whole swipe doesn't
        // carry it past the top
        for i in 0..<24 where !(e.exists && e.isHittable && e.frame.minY >= top && e.frame.maxY < a.frame.height * 0.7) {
            if e.exists && (e.frame.minY < top || e.frame.maxY < a.frame.height * 0.15) {
                // above: back down a little
                let from = a.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.4))
                from.press(forDuration: 0.05, thenDragTo: a.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.6)))
            } else if !e.exists && i >= 10 {
                // not found going down: it is further up
                a.swipeDown()
            } else if e.exists && e.frame.minY > 0 && e.frame.minY < a.frame.height {
                let from = a.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.75))
                from.press(forDuration: 0.05, thenDragTo: a.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.55)))
            } else {
                a.swipeUp()
            }
            swiped = true
        }
        XCTAssertTrue(e.waitForExistence(timeout: 5))
        // let the scroll come to rest, or a tap lands where the row was
        if swiped { usleep(800_000) }
    }
}
