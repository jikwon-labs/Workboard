// Seeing who else is on a page (HereViews.swift): their faces, pointers and
// bubbles, my own bubble, and following someone. The others are made up by
// the fake server's test-only HTTP:
//   swift run wb-fake-server --port 18789 --admin-http

import XCTest

final class HereUITests: WorkboardUITestCase {
    override func tearDown() {
        // the made-up people stay on the server until they leave
        admin(port: adminPort, "here?member=2&leave=1")
        admin(port: adminPort, "here?member=3&leave=1")
        super.tearDown()
    }

    func testOthersOnADocShowAsFacesPointersAndBubbles() {
        let a = launchFresh(["-wbOpen", "doc:401"], server: adminServer)
        let faces = a.descendants(matching: .any)["hereFaces"]
        XCTAssertTrue(a.navigationBars.buttons["Edit"].waitForExistence(timeout: 10))
        XCTAssertFalse(faces.exists, "nobody else is here yet")

        // Alex comes to the page and points at a line
        admin(port: adminPort, "here?member=2&kind=doc&id=401&x=300&y=200")
        XCTAssertTrue(faces.waitForExistence(timeout: 8))
        waitLabel(faces, contains: "Alex Kim")
        let alex = a.descendants(matching: .any)["herePointer-2"]
        XCTAssertTrue(alex.waitForExistence(timeout: 5))
        XCTAssertEqual(alex.label, "Alex Kim")
        XCTAssertTrue(a.buttons["hereFace-2"].exists)

        // Sam too, saying something by his pointer
        admin(port: adminPort, "here?member=3&kind=doc&id=401&x=500&y=320&say=Look%20here")
        let sam = a.descendants(matching: .any)["herePointer-3"]
        XCTAssertTrue(sam.waitForExistence(timeout: 5))
        waitLabel(sam, contains: "Sam Lee: Look here")
        waitLabel(faces, contains: "Alex Kim, Sam Lee")

        // Alex leaves: his face and pointer go
        admin(port: adminPort, "here?member=2&leave=1")
        let gone = expectation(for: NSPredicate(format: "exists == false"), evaluatedWith: alex)
        wait(for: [gone], timeout: 5)
        XCTAssertFalse(a.buttons["hereFace-2"].exists)
    }

    func testMyBubbleGoesOutAsItIsTypedAndStaysAfterSend() {
        admin(port: adminPort, "here?member=2&kind=doc&id=401&x=300&y=200")
        let a = launchFresh(["-wbOpen", "doc:401"], server: adminServer)
        let say = a.buttons["hereSay"]
        waitEnabled(say)
        say.tap()

        let field = a.textFields["hereSayField"]
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        field.typeText("On my way")
        // the others see it while it's typed
        let live = NSPredicate { _, _ in
            let m = self.admin(port: adminPort, "here-seen")["message"] as? [String: Any]
            return m?["say"] as? String == "On my way"
        }
        wait(for: [XCTNSPredicateExpectation(predicate: live, object: nil)], timeout: 5)
        XCTAssertTrue(a.descendants(matching: .any)["hereMyBubble"].exists)

        a.buttons["hereSaySend"].tap()
        // the box closes, the bubble stays a while, then goes
        XCTAssertTrue(say.waitForExistence(timeout: 5))
        let bubble = a.descendants(matching: .any)["hereMyBubble"]
        XCTAssertTrue(bubble.exists)
        let gone = expectation(for: NSPredicate(format: "exists == false"), evaluatedWith: bubble)
        wait(for: [gone], timeout: 10)
    }

    func testFollowingOpensTheirPageAndEndsWhenTheyLeave() {
        admin(port: adminPort, "here?member=3&kind=doc&id=401&x=300&y=200")
        let a = launchFresh(["-wbOpen", "doc:401"], server: adminServer)
        let face = a.buttons["hereFace-3"]
        waitEnabled(face)
        XCTAssertEqual(face.label, "Follow Sam Lee")
        face.tap()

        let following = a.buttons["hereFollowing"]
        XCTAssertTrue(following.waitForExistence(timeout: 5))
        XCTAssertEqual(following.label, "Stop following Sam Lee")

        // Sam goes to the Website list's board: it opens here too
        admin(port: adminPort, "here?member=3&kind=board&id=111&x=130&y=60")
        XCTAssertTrue(a.navigationBars["Website"].waitForExistence(timeout: 8))
        XCTAssertTrue(following.waitForExistence(timeout: 5))
        XCTAssertTrue(a.descendants(matching: .any)["herePointer-3"].waitForExistence(timeout: 5))

        // he leaves: following ends and says why
        admin(port: adminPort, "here?member=3&leave=1")
        let ended = a.descendants(matching: .any)["hereFollowEnded"]
        XCTAssertTrue(ended.waitForExistence(timeout: 5))
        waitLabel(ended, contains: "they left the page")
        XCTAssertFalse(following.exists)
    }

    func testTappingTheFollowingLabelStopsFollowing() {
        admin(port: adminPort, "here?member=2&kind=doc&id=401&x=300&y=200")
        let a = launchFresh(["-wbOpen", "doc:401"], server: adminServer)
        let face = a.buttons["hereFace-2"]
        waitEnabled(face)
        face.tap()
        let following = a.buttons["hereFollowing"]
        XCTAssertTrue(following.waitForExistence(timeout: 5))
        XCTAssertEqual(face.label, "Stop following Alex Kim")

        following.tap()
        let gone = expectation(for: NSPredicate(format: "exists == false"), evaluatedWith: following)
        wait(for: [gone], timeout: 5)
        XCTAssertEqual(face.label, "Follow Alex Kim")
        // stopping on purpose says nothing
        XCTAssertFalse(a.descendants(matching: .any)["hereFollowEnded"].exists)
    }
}
