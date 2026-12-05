// UI tests for the AI tools (the Mac's src/app/ai*.rs): asking the
// workspace AI and stopping an answer, a channel summary, suggested subtasks
// and the description's writing help, Skills, Settings > AI, and the tools
// staying hidden while the server's AI is off. Needs the admin fake server:
//   swift run wb-fake-server --port 18789 --admin-http
// Its AI starts off; each test turns it on or off with /admin/ai and back off
// after, so the other tests see the screens without AI tools.

import XCTest

final class AIUITests: WorkboardUITestCase {
    /// The fake server's AI on (`key`) or off (empty), its answers coming
    /// in pieces `gap` seconds apart; off again once the test is done.
    func setAI(_ key: String, gap: Double = 0.02) {
        func call(_ key: String, _ gap: Double) {
            var c = URLComponents(string: "http://127.0.0.1:\(adminPort)/admin/ai")!
            c.queryItems = [.init(name: "key", value: key), .init(name: "gap", value: "\(gap)")]
            var req = URLRequest(url: c.url!)
            req.httpMethod = "POST"
            let done = DispatchSemaphore(value: 0)
            URLSession.shared.dataTask(with: req) { _, _, _ in done.signal() }.resume()
            _ = done.wait(timeout: .now() + 10)
        }
        call(key, gap)
        addTeardownBlock { call("", 0.03) }
    }

    func element(_ a: XCUIApplication, _ id: String) -> XCUIElement {
        a.descendants(matching: .any)[id].firstMatch
    }

    func testAskTheWorkspaceAndOpenALink() {
        setAI("sk-ant-uitest-0001")
        let a = launchFresh(server: adminServer)
        openPlace(a, "ai")
        let welcome = a.staticTexts["aiWelcome"]
        XCTAssertTrue(welcome.waitForExistence(timeout: 10))
        waitLabel(welcome, contains: "What can I help with?")
        XCTAssertTrue(a.buttons["aiSuggestion-0"].exists, "suggested questions")
        type(element(a, "aiQuestionField"), "What's due this week?")
        a.buttons["aiSend"].tap()
        let question = element(a, "aiQuestion-0")
        XCTAssertTrue(question.waitForExistence(timeout: 5))
        let answer = element(a, "aiAnswer-0")
        XCTAssertTrue(answer.waitForExistence(timeout: 10), "the answer comes in")
        XCTAssertTrue(a.buttons["aiCopy-0"].waitForExistence(timeout: 10), "Copy once it is done")
        // the chat is kept: it is in AI Chats
        a.buttons["aiChatsButton"].tap()
        XCTAssertTrue(a.buttons.matching(NSPredicate(format: "label CONTAINS %@", "What's due this week?")).firstMatch.waitForExistence(timeout: 5))
        a.buttons["Done"].tap()
        // a cited doc, task or message opens from the answer
        let link = answer.links.firstMatch
        XCTAssertTrue(link.waitForExistence(timeout: 5), "the answer cites what it used")
        link.tap()
        XCTAssertTrue(element(a, "aiQuestionField").waitForNonExistence(timeout: 5), "the link opened its page")
    }

    func testStopAnAnswer() {
        setAI("sk-ant-uitest-0002", gap: 0.5)
        let a = launchFresh(["-wbOpen", "ai"], server: adminServer)
        let suggestion = a.buttons["aiSuggestion-0"]
        waitEnabled(suggestion)
        suggestion.tap()
        let stop = a.buttons["aiStop"]
        XCTAssertTrue(stop.waitForExistence(timeout: 5), "Stop while it answers")
        stop.tap()
        let stopped = element(a, "aiError-0")
        XCTAssertTrue(stopped.waitForExistence(timeout: 5))
        waitLabel(stopped, contains: "You stopped this answer.")
        XCTAssertTrue(a.buttons["aiTryAgain"].exists)
        XCTAssertTrue(a.buttons["aiSend"].waitForExistence(timeout: 5), "the composer is back")
    }

    func testSummarizeAConversation() {
        setAI("sk-ant-uitest-0003")
        let a = launchFresh(["-wbOpen", "channel:301"], server: adminServer)
        let more = a.buttons["conversationMoreMenu"]
        waitEnabled(more)
        more.tap()
        a.buttons["summarizeButton"].tap()
        let result = element(a, "aiResult")
        XCTAssertTrue(result.waitForExistence(timeout: 10))
        waitLabel(result, contains: "Summary")
        let main = a.buttons["aiResultMain"]
        XCTAssertTrue(main.waitForExistence(timeout: 10))
        XCTAssertEqual(main.label, "Copy")
        a.buttons["aiResultClose"].tap()
        XCTAssertTrue(result.waitForNonExistence(timeout: 5))
        // the person.2 button now sits in the ⋯ menu
        more.tap()
        XCTAssertTrue(a.buttons["channelSettingsButton"].waitForExistence(timeout: 5))
    }

    func testSuggestSubtasksAndImproveTheDescription() {
        setAI("sk-ant-uitest-0004")
        let a = launchFresh(["-wbOpen", "task:201"], server: adminServer)
        let tag = "\(Int.random(in: 100000...999999))"
        let desc = element(a, "taskDescription")
        XCTAssertTrue(desc.waitForExistence(timeout: 10))
        type(desc, "notes \(tag)")
        let write = a.buttons["descriptionAI"]
        waitEnabled(write)
        write.tap()
        a.buttons["aiWrite-improve"].tap()
        let main = a.buttons["aiResultMain"]
        XCTAssertTrue(main.waitForExistence(timeout: 10))
        waitLabel(main, contains: "Replace")
        main.tap()
        XCTAssertTrue(main.waitForNonExistence(timeout: 5))
        let better = XCTNSPredicateExpectation(predicate: NSPredicate(format: "value CONTAINS %@", "Better: notes \(tag)"), object: desc)
        XCTAssertEqual(XCTWaiter().wait(for: [better], timeout: 8), .completed, "the description is the answer now")

        let suggest = a.buttons["suggestSubtasks"]
        scrollTo(suggest, in: a)
        suggest.tap()
        XCTAssertTrue(a.buttons["aiSubtask-0"].waitForExistence(timeout: 10), "suggestions to pick from")
        XCTAssertEqual(a.buttons["aiSubtask-0"].value as? String, "Selected")
        a.buttons["aiSubtask-2"].tap()
        waitLabel(main, contains: "Add 2 subtasks")
        main.tap()
        XCTAssertTrue(main.waitForNonExistence(timeout: 5))
        XCTAssertTrue(a.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'subtask-'")).firstMatch.waitForExistence(timeout: 5))
    }

    func testMakeRunAndDeleteASkill() {
        setAI("sk-ant-uitest-0005")
        let a = launchFresh(["-wbOpen", "app:skills"], server: adminServer)
        let name = "Standup \(Int.random(in: 100000...999999))"
        let add = a.buttons["newSkill"]
        waitEnabled(add)
        add.tap()
        type(a.textFields["skillName"], name)
        let prompt = element(a, "skillPrompt")
        type(prompt, "List what each person did yesterday.")
        a.buttons["saveSkill"].tap()
        let run = a.buttons["Run \(name)"]
        XCTAssertTrue(run.waitForExistence(timeout: 10), "the new skill, with Run")
        run.tap()
        let question = element(a, "aiQuestion-0")
        XCTAssertTrue(question.waitForExistence(timeout: 10), "a new AI chat asks its instructions")
        waitLabel(question, contains: "List what each person did yesterday.")
        a.navigationBars.buttons.element(boundBy: 0).tap()
        XCTAssertTrue(run.waitForExistence(timeout: 5))
        let row = a.staticTexts[name]
        row.swipeLeft()
        a.buttons["Delete skill"].tap()
        // iOS 27 puts a confirmation dialog's button inside another of the
        // same name: the outer one is the button
        a.buttons["confirmDeleteSkill"].firstMatch.tap()
        XCTAssertTrue(run.waitForNonExistence(timeout: 5), "deleted")
    }

    func testSetAndRemoveTheKey() {
        setAI("")
        let a = launchFresh(["-wbOpen", "settings"], server: adminServer)
        let link = a.buttons["aiSettingsLink"]
        XCTAssertTrue(reveal(link, in: a, timeout: 10))
        link.tap()
        let field = a.secureTextFields["aiKeyField"]
        XCTAssertTrue(field.waitForExistence(timeout: 10), "no key yet: a field to add one")
        type(field, "not-a-key")
        a.buttons["aiSaveKey"].tap()
        let error = element(a, "aiKeyError")
        XCTAssertTrue(error.waitForExistence(timeout: 5))
        waitLabel(error, contains: "doesn't look like an Anthropic API key")
        type(field, "sk-ant-uitest-key-7788")
        a.buttons["aiSaveKey"].tap()
        let state = element(a, "aiKeyState")
        XCTAssertTrue(state.waitForExistence(timeout: 10))
        waitLabel(state, contains: "AI is on")
        waitLabel(element(a, "aiKeyHint"), contains: "7788")
        a.buttons["aiRemoveKey"].tap()
        a.buttons["aiConfirmRemoveKey"].firstMatch.tap() // nested twice in iOS 27
        // the same row says so, as before the key went in
        waitLabel(state, contains: "AI is off", timeout: 10)
    }

    func testNoAIToolsWhileTheAIIsOff() {
        setAI("")
        let a = launchFresh(["-wbOpen", "channel:301"], server: adminServer)
        waitEnabled(a.buttons["channelSettingsButton"])
        XCTAssertFalse(a.buttons["conversationMoreMenu"].exists, "no Summarize")
        let b = launchFresh(["-wbOpen", "task:201"], server: adminServer)
        XCTAssertTrue(element(b, "taskName").waitForExistence(timeout: 10))
        XCTAssertFalse(b.buttons["descriptionAI"].exists)
        XCTAssertFalse(b.buttons["suggestSubtasks"].exists)
        let c = launchFresh(["-wbOpen", "ai"], server: adminServer)
        let welcome = c.staticTexts["aiWelcome"]
        XCTAssertTrue(welcome.waitForExistence(timeout: 10))
        waitLabel(welcome, contains: "AI for this workspace")
        XCTAssertFalse(c.buttons["aiSend"].isEnabled, "nothing to ask")
    }
}
