// UI tests for comments on a doc's text and reactions to a doc
// (DocCommentViews.swift): select some of the text, comment on it, see its
// stretch highlighted, tap it to open the comment's card, and react to the
// doc with the button under its title. Needs the open fake server: swift
// run wb-fake-server --port 18787
//
// With WB_SHOTS (TEST_RUNNER_WB_SHOTS=<folder>) the screens are also saved
// there as PNG files.

import XCTest

final class DocCommentsUITests: WorkboardUITestCase {
    /// Keeps a screenshot with the test's results (and in WB_SHOTS).
    func shot(_ a: XCUIApplication, _ name: String) {
        let s = a.screenshot()
        let att = XCTAttachment(screenshot: s)
        att.name = name
        att.lifetime = .keepAlways
        add(att)
        if let dir = ProcessInfo.processInfo.environment["WB_SHOTS"] {
            try? s.pngRepresentation.write(to: URL(fileURLWithPath: dir).appendingPathComponent("\(name).png"))
        }
    }

    /// The Comment row of the menu that is open over selected text.
    func commentRow(_ a: XCUIApplication) -> XCUIElement? {
        for _ in 0..<10 {
            for e in [a.menuItems["Comment"], a.buttons["docCommentAction"], a.buttons["Comment"]] where e.exists && e.isHittable {
                return e
            }
            usleep(300_000)
        }
        return nil
    }

    /// A text box by its identifier (a field that grows is a text view).
    func box(_ a: XCUIApplication, _ id: String) -> XCUIElement {
        a.textFields[id].exists ? a.textFields[id] : a.textViews[id]
    }

    /// Doc 402 open, its first word selected and Comment chosen: the new
    /// comment's box, or nil when the menu didn't come.
    func newCommentBox(_ a: XCUIApplication) -> XCUIElement? {
        let body = a.staticTexts["docBody"]
        XCTAssertTrue(body.waitForExistence(timeout: 10))
        waitEnabled(a.buttons["docAddReaction"])

        // a long press on the text switches to text that selects
        body.press(forDuration: 1.0)
        let reader = a.textViews["docReader"]
        XCTAssertTrue(reader.waitForExistence(timeout: 5), "the doc's text to select")
        // the first word ("Weekly"), and Comment in its menu
        let word = reader.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: 40, dy: 22))
        word.doubleTap()
        var row = commentRow(a)
        if row == nil {
            word.press(forDuration: 1.0)
            row = commentRow(a)
        }
        guard let row else { return nil }
        row.tap()
        let field = box(a, "docCommentField")
        XCTAssertTrue(field.waitForExistence(timeout: 5), "the new comment's card")
        return field
    }

    /// "@" in the comment's box offers the people; the one picked is
    /// mentioned. My comment changes with the pencil and says "(edited)";
    /// a reply takes a mention too.
    func testMentionInACommentThenChangeIt() {
        let a = launchFresh(["-wbOpen", "doc:402"])
        guard let field = newCommentBox(a) else { return XCTFail("Comment in the menu of the selection") }
        // (the keyboard may not be on it yet)
        field.tap()
        field.typeText("@Sa")
        let sam = a.buttons["mention-3"]
        XCTAssertTrue(sam.waitForExistence(timeout: 5), "the people whose name starts so")
        XCTAssertFalse(a.buttons["mention-group-here"].exists, "no groups in a doc comment")
        shot(a, "4-mention-list")
        sam.tap()
        field.typeText("can you check?")
        a.buttons["docCommentSend"].tap()
        let text = a.staticTexts["docCommentText"]
        XCTAssertTrue(text.waitForExistence(timeout: 5))
        XCTAssertEqual(text.label, "@Sam Lee can you check?")

        // changed with the pencil
        a.buttons["docCommentEdit"].tap()
        let edit = box(a, "docCommentEditField")
        XCTAssertTrue(edit.waitForExistence(timeout: 5), "the box to change it in")
        // (at its end, so the cursor stays after the text)
        edit.coordinate(withNormalizedOffset: CGVector(dx: 0.97, dy: 0.5)).tap()
        edit.typeText(" Today")
        shot(a, "5-editing")
        a.buttons["docCommentEditSave"].tap()
        XCTAssertTrue(text.waitForExistence(timeout: 5))
        XCTAssertEqual(text.label, "@Sam Lee can you check? Today")
        XCTAssertTrue(a.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", "(edited)")).firstMatch.exists, "said to be changed")

        // a reply with a mention
        let reply = box(a, "docCommentReply")
        reply.tap()
        reply.typeText("@Al")
        let alex = a.buttons["mention-2"]
        XCTAssertTrue(alex.waitForExistence(timeout: 5))
        alex.tap()
        reply.typeText("too")
        a.buttons["docCommentReplySend"].tap()
        XCTAssertTrue(a.staticTexts["@Alex Kim too"].waitForExistence(timeout: 5), "the reply shows")
        shot(a, "6-reply-mention")
    }

    func testCommentOnSelectedTextThenOpenItFromItsHighlightAndReact() {
        let a = launchFresh(["-wbOpen", "doc:402"])
        let body = a.staticTexts["docBody"]
        guard let field = newCommentBox(a) else { return XCTFail("Comment in the menu of the selection") }
        let text = "Which week? \(Int.random(in: 1000...9999))"
        field.typeText(text)
        a.buttons["docCommentSend"].tap()
        XCTAssertTrue(a.staticTexts["docCommentText"].waitForExistence(timeout: 5), "the comment shows in its card")
        a.buttons["docCommentClose"].tap()
        a.buttons["docSelectDone"].tap()

        // reading again: the stretch is a highlighted link; a tap opens the card
        XCTAssertTrue(body.waitForExistence(timeout: 5))
        let card = a.staticTexts["docCommentText"]
        XCTAssertFalse(card.exists)
        body.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: 20, dy: 10)).tap()
        XCTAssertTrue(card.waitForExistence(timeout: 5), "a tap on the highlight opens the comment")
        // (the newest of the comments on "Weekly", from a run before, may be another)
        XCTAssertTrue(a.otherElements["docCommentCard"].exists || a.descendants(matching: .any)["docCommentCard"].exists)
        shot(a, "2-comment-card")
        a.buttons["docCommentClose"].tap()
        XCTAssertTrue(card.waitForNonExistence(timeout: 5))

        // the list of comments has it, with the text it is on
        a.buttons["docCommentsButton"].tap()
        let listed = a.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'docCommentRow-' AND label CONTAINS %@", text)).firstMatch
        XCTAssertTrue(listed.waitForExistence(timeout: 5), "listed with the doc's comments")
        listed.tap()
        XCTAssertTrue(card.waitForExistence(timeout: 5), "and opens its card")
        XCTAssertEqual(card.label, text)
        a.buttons["docCommentClose"].tap()

        // a reaction from the button under the title
        let party = "\u{1F389}"
        let had = a.buttons["docReaction-\(party)"].exists
        a.buttons["docAddReaction"].tap()
        let pick = a.buttons["docEmoji-\(party)"]
        XCTAssertTrue(pick.waitForExistence(timeout: 5), "the emoji to pick from")
        shot(a, "3-emoji-picker")
        pick.tap()
        let chip = a.buttons["docReaction-\(party)"]
        XCTAssertTrue(chip.waitForExistence(timeout: 5), "the reaction shows under the title")
        XCTAssertTrue(chip.label.contains("yours"), chip.label)
        shot(a, "1-highlight-and-reactions")
        // a tap on my chip takes it back (when it was only mine)
        if !had {
            chip.tap()
            XCTAssertTrue(chip.waitForNonExistence(timeout: 5))
        }
    }
}
