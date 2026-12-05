import XCTest
@testable import WorkboardKit
import WorkboardFakeServer

/// The AI tools as the Mac app has them (src/app/ai.rs, src/app/ai/library.rs,
/// server/src/ai.rs): the wire, the text helpers (with the Mac's own test
/// cases), my chats kept in step through `mine`, and the client against the
/// fake server's made-up answers.
final class AITests: FakeServerTestCase {
    // MARK: the wire (crates/wb-net/src/tests.rs ai_messages_on_the_wire)

    func testTheWireMatchesTheServer() throws {
        let ask = ClientMessage.ai(id: 7, ask: .summarizeThread(channel: 3, message: 9), lang: "ko")
        XCTAssertEqual(ask.json, ["type": "ai", "id": 7, "lang": "ko", "ask": ["kind": "summarize_thread", "channel": 3, "message": 9]])
        XCTAssertEqual(ClientMessage(text: ask.text), ask)
        XCTAssertEqual(ClientMessage(text: #"{"type":"ai","id":1,"ask":{"kind":"question","question":"Who?"}}"#),
                       .ai(id: 1, ask: .question(question: "Who?", history: []), lang: ""))
        let w = ClientMessage.ai(id: 2, ask: .write(how: "fix", text: "teh", title: ""), lang: "")
        XCTAssertFalse(w.text.contains("title") || w.text.contains("lang"))
        XCTAssertEqual(ClientMessage.ai(id: 3, ask: .subtasks(name: "N", description: ""), lang: "en").json["ask"],
                       ["kind": "subtasks", "name": "N", "description": ""], "the description always goes")
        let q = ClientMessage.ai(id: 4, ask: .question(question: "Q", history: [AiTurn(question: "a", answer: "b")]), lang: "")
        XCTAssertEqual(q.json["ask"], ["kind": "question", "question": "Q", "history": [["question": "a", "answer": "b"]]])
        XCTAssertEqual(ClientMessage(text: q.text), q)
        for m: ClientMessage in [.aiStop(id: 9), .aiKeyGet, .setAiKey(key: "")] { XCTAssertEqual(ClientMessage(text: m.text), m) }
        XCTAssertEqual(ClientMessage.aiStop(id: 9).json, ["type": "ai_stop", "id": 9])
        XCTAssertEqual(ClientMessage.setAiKey(key: "k").json, ["type": "set_ai_key", "key": "k"])

        XCTAssertEqual(try JSON(parsing: ServerMessage.aiDone(id: 2, error: nil).text), try JSON(parsing: #"{"type":"ai_done","id":2}"#))
        XCTAssertEqual(try JSON(parsing: ServerMessage.aiText(id: 2, text: "the").text), try JSON(parsing: #"{"type":"ai_text","id":2,"text":"the"}"#))
        XCTAssertEqual(ServerMessage(text: #"{"type":"ai_ready","model":"m"}"#), .aiReady(model: "m"))
        XCTAssertEqual(ServerMessage(text: #"{"type":"ai_off"}"#), .aiOff)
        XCTAssertEqual(ServerMessage(text: #"{"type":"ai_key"}"#), .aiKey(hint: nil))
        XCTAssertEqual(ServerMessage(text: #"{"type":"ai_key","hint":"sk-ant-…abcd"}"#), .aiKey(hint: "sk-ant-…abcd"))
        XCTAssertEqual(ServerMessage(text: #"{"type":"ai_done","id":5,"error":"stopped"}"#), .aiDone(id: 5, error: "stopped"))
    }

    // MARK: text (the tests in src/app/ai.rs)

    func testAnAnswerGoesBackWhereItsTextStillIs() {
        let body = "One.\nTwo words here.\nThree."
        XCTAssertEqual(AI.findAgain(body, range: 5..<19, was: "Two words here"), 5..<19)
        XCTAssertEqual(AI.findAgain("Zero.\n" + body, range: 5..<19, was: "Two words here"), 11..<25)
        XCTAssertNil(AI.findAgain("One.\nThree.", range: 5..<19, was: "Two words here"))
        let twice = "TODO: write\nmiddle\nTODO: write"
        XCTAssertEqual(AI.findAgain(twice, range: 19..<30, was: "TODO: write"), 19..<30)
        XCTAssertNil(AI.findAgain("New line on top\n" + twice, range: 19..<30, was: "TODO: write"))
        XCTAssertEqual(AI.findAgain("abc", range: 1..<1, was: ""), 1..<1)
        XCTAssertEqual(AI.findAgain(body, range: nil, was: body), 0..<27)
        XCTAssertNil(AI.findAgain("changed", range: nil, was: body))
        XCTAssertEqual(AI.findAgain("가나다라", range: 1..<3, was: "나다"), 1..<3)
        XCTAssertEqual(AI.findAgain("가나다라", range: 0..<2, was: "다라"), 2..<4)
    }

    func testAnswersReplaceTheTextOrGoBelowIt() {
        func splice(_ b: String, _ r: Range<Int>, _ n: String, _ rep: Bool) -> String { AI.splice(b, at: r, new: n, replace: rep).text }
        XCTAssertEqual(splice("a b c", 2..<3, "B", true), "a B c")
        XCTAssertEqual(splice("가나다", 1..<2, "\nX\n", true), "가X다")
        XCTAssertEqual(splice("Intro\nBody", 0..<5, "Summary", false), "Intro\n\nSummary\n\nBody")
        XCTAssertEqual(splice("Intro\n\nBody", 0..<5, "Summary", false), "Intro\n\nSummary\n\nBody")
        XCTAssertEqual(splice("a\nb\nc", 2..<3, "B2", false), "a\nb\n\nB2\n\nc")
        XCTAssertEqual(splice("Text", 0..<4, "More", false), "Text\n\nMore")
        XCTAssertEqual(splice("Text\n", 0..<5, "More", false), "Text\n\nMore")
        XCTAssertEqual(splice("", 0..<0, "Draft", true), "Draft")
        XCTAssertEqual(splice("", 0..<0, "Draft", false), "Draft")
        XCTAssertEqual(AI.splice("Intro\nBody", at: 0..<5, new: "Summary", replace: false).end, 14)
        XCTAssertEqual(AI.splice("a b c", at: 2..<3, new: "BB", replace: true).end, 4)
    }

    func testSubtasksAreReadFromTheAnswer() {
        XCTAssertEqual(AI.subtasks(in: #"{"subtasks": ["Book a room", " Send   invites ", "", "Book a room"]}"#), ["Book a room", "Send invites"])
        XCTAssertEqual(AI.subtasks(in: "```json\n{\"subtasks\": [\"A\"]}\n```"), ["A"])
        XCTAssertNil(AI.subtasks(in: "Sure! Here are some"))
        XCTAssertNil(AI.subtasks(in: #"{"subtasks": "A"}"#))
        let many = (0..<30).map { "\"T\($0)\"" }.joined(separator: ",")
        XCTAssertEqual(AI.subtasks(in: "{\"subtasks\": [\(many)]}")?.count, 20)
    }

    static let names: (String, UInt64, UInt64) -> String? = { kind, a, b in
        switch (kind, a, b) {
        case ("task", 1, _): return "Design [v2]"
        case ("doc", 2, _): return "Plan"
        case ("msg", 3, 4): return "#general"
        default: return nil
        }
    }

    func testADocKeepsTheMarkdownAndNamesCitedMessages() {
        let name: (String, UInt64, UInt64) -> String? = { kind, a, b in
            switch (kind, a, b) {
            case ("task", 1, _): return "Design"
            case ("doc", 2, _): return "Plan"
            case ("msg", 3, 4): return "#general"
            default: return nil
            }
        }
        XCTAssertEqual(AI.docLinked("## Status\n- [ ] Bora does [task:1]\n  - [x] see [doc:2]\nSaid in [msg:3:4]. Gone [task:9].", name: name),
                       "## Status\n- [ ] Bora does [Design](workboard://task/1)\n  - [x] see [Plan](workboard://doc/2)\nSaid in #general. Gone.")
        XCTAssertEqual(AI.docLinked("[site](https://a.io) and #tag", name: name), "[site](https://a.io) and #tag")
    }

    func testCitationsBecomeLinksAndHeadingsBoldLines() {
        let name = Self.names
        XCTAssertEqual(AI.linked("## Status\n- Bora does it [task:1] (see [doc:2]).", name: name),
                       "**Status**\n- Bora does it [Design  v2](workboard://task/1) (see [Plan](workboard://doc/2)).")
        XCTAssertEqual(AI.linked("Said in [msg:3:4].", name: name), "Said in [#general](workboard://ai-msg/3/4).")
        XCTAssertEqual(AI.linked("- **Plan** [doc:2] is done; \u{201C}Plan\u{201D} [doc:2]; Plan[doc:2]", name: name),
                       "- [Plan](workboard://doc/2) is done; [Plan](workboard://doc/2); [Plan](workboard://doc/2)")
        XCTAssertEqual(AI.linked("Design [v2] [task:1]", name: name), "[Design  v2](workboard://task/1)")
        XCTAssertEqual(AI.linked("## Plan\n[doc:2] is done", name: name), "**Plan**\n[Plan](workboard://doc/2) is done")
        XCTAssertEqual(AI.linked("MyPlan [doc:2]", name: name), "MyPlan [Plan](workboard://doc/2)")
        XCTAssertEqual(AI.linked("Gone [task:9].", name: name), "Gone.")
        XCTAssertEqual(AI.linked("[x] done, [task:abc], [link](https://a.b)", name: name), "[x] done, [task:abc], [link](https://a.b)")
        XCTAssertEqual(AI.linked("a [ b", name: name), "a [ b")
        XCTAssertEqual(AI.linked("#hashtag stays", name: name), "#hashtag stays")
        XCTAssertEqual(AI.linked("- [ ] Book\n  - [x] Room", name: name), "\u{2610} Book\n  \u{2611} Room")
    }

    func testChatTitlesAndLinks() {
        XCTAssertEqual(AI.chatTitle("  What's   due\nthis week? "), "What's due this week?")
        let long = String(repeating: "word ", count: 20)
        let t = AI.chatTitle(long)
        XCTAssertTrue(t.hasSuffix("…"))
        XCTAssertEqual(t.unicodeScalars.count, 60)
        XCTAssertFalse(t.dropLast().hasSuffix(" "))
        XCTAssertEqual(AI.link("workboard://task/5"), .task(5))
        XCTAssertEqual(AI.link("workboard://doc/6"), .doc(6))
        XCTAssertEqual(AI.link("workboard://ai-msg/3/4"), .message(channel: 3, id: 4))
        XCTAssertNil(AI.link("https://a.io"))
        XCTAssertEqual(ItemLink.parse("workboard://task/5"), .task(5))
        XCTAssertEqual(ItemLink.parse("workboard://doc/6/"), .doc(6))
        XCTAssertEqual(AI.actionLabel("draft"), "Write a first draft")
        XCTAssertEqual(AI.descriptionActions("x"), ["improve", "fix", "shorter", "longer", "korean", "english"])
        XCTAssertEqual(AI.descriptionActions(" "), ["draft"])
        XCTAssertEqual(AI.docActions(text: "", title: ""), [])
        XCTAssertEqual(AI.docActions(text: "\n", title: "Plan"), ["draft"])
        XCTAssertEqual(AI.docActions(text: "x", title: "").count, 8)
    }

    // MARK: my chats on my other devices (crates/wb-sync/src/mine.rs tests)

    func chat(_ id: UInt64, _ turns: [String]) -> JSON {
        ["id": .id(id), "title": "t", "by": 1, "created": 1, "personal": true,
         "turns": .array(turns.map { ["id": 1, "question": .string($0), "answer": "a", "ts": 1] })]
    }

    func testMyAiChatsReachMyOtherDeviceAndADeletedOneStaysGone() {
        let agreed: JSON = ["replies_seen": 0]
        var mac = MineView()
        mac.aiChats = [7: chat(7, ["q1"])]
        let macKnown = Mine.collect(mac, known: agreed, now: 1000)
        var server: JSON = [:]
        XCTAssertTrue(Mine.merge(&server, macKnown))
        var other = Mine.collect(MineView(), known: agreed, now: 1500)
        Mine.merge(&other, server)
        XCTAssertEqual(Mine.resolve(other).aiChats?[7], chat(7, ["q1"]))
        let otherKnown = other
        var there = Mine.resolve(otherKnown)
        there.aiChats?[7] = chat(7, ["q1", "q2"])
        Mine.merge(&server, Mine.collect(there, known: otherKnown, now: 2000))
        XCTAssertEqual(Mine.resolve(server).aiChats?[7], chat(7, ["q1", "q2"]))
        mac.aiChats = [:]
        let sent = Mine.collect(mac, known: macKnown, now: 3000)
        XCTAssertEqual(sent.at("ai_chats.7"), ["gone": true, "at": 3000])
        Mine.merge(&server, sent)
        XCTAssertEqual(Mine.resolve(server).aiChats, [:])
        Mine.merge(&server, Mine.collect(there, known: otherKnown, now: 2500))
        XCTAssertEqual(Mine.resolve(server).aiChats, [:], "not brought back")
        mac.aiChats = [7: chat(7, ["q1"])]
        Mine.merge(&server, Mine.collect(mac, known: sent, now: 4000))
        XCTAssertNotNil(Mine.resolve(server).aiChats?[7])
    }

    func testNoAiChatsLeaveTheShapeAsItWas() {
        var v = MineView()
        v.read[1] = 10
        let known = Mine.collect(v, known: ["replies_seen": 0], now: 1000)
        XCTAssertNil(known["ai_chats"])
        var server = known
        XCTAssertFalse(Mine.merge(&server, known))
        XCTAssertFalse(Mine.merge(&server, ["ai_chats": [:]]))
        XCTAssertNil(server["ai_chats"])
        // not knowing who I am: nothing sent, nothing marked gone
        var unknown = MineView()
        unknown.aiChats = nil
        let had = Mine.collect(unknown, known: ["replies_seen": 0, "ai_chats": ["7": ["chat": chat(7, ["q"]), "at": 5]]], now: 9000)
        XCTAssertEqual(had.at("ai_chats.7.at"), 5)
    }

    func testOnlyMyOwnUnsharedChatsAreKeptInStep() {
        var shared = chat(2, ["q"])
        shared["personal"] = false
        var theirs = chat(3, ["q"])
        theirs["by"] = 9
        let data: JSON = ["extra": ["ai_chats": [chat(1, ["q"]), shared, theirs]]]
        XCTAssertEqual(Mine.view(of: data, me: 1).aiChats.map { Array($0.keys) }, [1])
        XCTAssertNil(Mine.view(of: data).aiChats)
        // taken in: mine replaced or added, one gone elsewhere removed, others kept
        var d = data
        Mine.apply({ var v = MineView(); v.aiChats = [5: chat(5, ["new"])]; return v }(), to: &d, me: 1)
        XCTAssertEqual((d.at("extra.ai_chats")?.array ?? []).compactMap { $0["id"]?.uint }, [2, 3, 5])
    }

    func testABigStateGoesInPiecesThatMergeLikeTheWhole() {
        let long = String(repeating: "x", count: 400)
        var v = MineView()
        v.read[1] = 10
        v.settings["muted_until"] = 0
        v.aiChats = Dictionary(uniqueKeysWithValues: (0..<20).map { (UInt64($0), chat(UInt64($0), [long])) })
        let kept = Mine.collect(v, known: ["replies_seen": 0], now: 1000)
        // what stays on the device never goes
        let state = Mine.sendable(kept)
        XCTAssertNil(state["collected"])
        XCTAssertEqual(Mine.split(kept, max: 1 << 20), [state])
        XCTAssertEqual(Mine.split(state, max: 1 << 20), [state])
        XCTAssertEqual(Mine.split(["collected": ["starred"]], max: 1 << 20), [])
        let pieces = Mine.split(state, max: 2000)
        XCTAssertGreaterThan(pieces.count, 3)
        XCTAssertNil(pieces[0]["ai_chats"])
        XCTAssertTrue(pieces.dropFirst().allSatisfy { ($0.object?.count ?? 0) == 1 && $0.serialized().utf8.count <= 2000 })
        var whole: JSON = [:]
        Mine.merge(&whole, state)
        var partly: JSON = [:]
        for p in pieces { Mine.merge(&partly, p) }
        XCTAssertEqual(whole, partly)
    }

    // MARK: against the fake server

    func aiServer(on: Bool = true, signIn: Bool = false) async throws -> (FakeServer, String) {
        let server = FakeServer(snapshot: SampleWorkspace.make(), requireSignIn: signIn)
        server.aiGap = 0.01
        if on { server.setAiKey("sk-ant-api03-test-key-abcd") }
        return (server, try await start(server))
    }

    /// A device signed in as `member` (each person keeps their own state on
    /// the server only with sign-in; without it everyone shares one).
    func signedIn(_ url: String, _ server: FakeServer, _ member: UInt64) async -> SyncClient {
        let c = device(url)
        c.pushDelay = 0.05
        await until("asked to sign in") { c.state == .signIn }
        c.signIn(.link(code: server.linkCode(member: member)))
        await until("signed in") { c.state.isConnected && c.me == member }
        return c
    }

    func done(_ c: SyncClient, _ job: UInt64) -> Bool { c.ai.jobs[job].map { $0.state != .going } ?? false }

    /// Off until the server says it has an AI; off again when its owner
    /// removes the key; shown while a dropped connection comes back.
    func testTheToolsShowOnlyWhenTheServerHasAnAI() async throws {
        let (server, url) = try await aiServer(on: false)
        defer { server.stop() }
        let a = client(url, me: 1)
        await until("connected") { a.state.isConnected }
        XCTAssertFalse(a.aiOffered)
        let early = a.aiAsk(.summarizeChannel(channel: 301))
        XCTAssertEqual(a.ai.jobs[early]?.state, .failed(AI.notReady), "fails at once without an AI")
        server.setAiKey("sk-ant-api03-test-key-abcd")
        await until("ai_ready") { a.aiOffered && a.aiReachable }
        XCTAssertEqual(a.ai.model, "claude-opus-5-5")
        // a dropped connection: the tools stay; what was coming fails
        server.aiGap = 0.5
        let job = a.aiAsk(.question(question: "Q", history: []))
        server.goOffline(for: 0.4)
        await until("dropped") { !a.state.isConnected }
        XCTAssertTrue(a.aiOffered, "shown while it comes back")
        XCTAssertFalse(a.aiReachable)
        XCTAssertEqual(a.ai.jobs[job]?.state, .failed(AI.broke))
        await until("back with its AI", timeout: 10) { a.aiReachable }
        server.setAiKey(nil)
        await until("ai_off") { !a.aiOffered }
        XCTAssertNil(a.ai.model)
    }

    /// A question on the AI page: streamed, kept as a turn of a chat of my
    /// own, its citations linked; the next one takes the chat along.
    func testQuestionsAreAnsweredAndKeptAsMyChat() async throws {
        let (server, url) = try await aiServer()
        defer { server.stop() }
        let a = client(url, me: 1)
        await until("AI") { a.aiOffered }
        let chat = try XCTUnwrap(a.aiAskQuestion("  What's due this week? ", in: nil))
        XCTAssertEqual(a.aiChatsComing.map(\.title), ["What's due this week?"], "listed from the question on")
        XCTAssertTrue(a.aiAnswering(in: chat))
        XCTAssertNil(a.aiAskQuestion("another", in: chat), "one at a time in a chat")
        await until("kept") { a.aiChat(chat)?.turns.count == 1 }
        XCTAssertTrue(a.aiLive(in: chat).isEmpty)
        XCTAssertTrue(a.aiChatsComing.isEmpty)
        let c = try XCTUnwrap(a.aiChat(chat))
        XCTAssertEqual(c.title, "What's due this week?")
        XCTAssertEqual(c.by, 1)
        XCTAssertTrue(c.personal)
        XCTAssertEqual(c.turns[0].question, "What's due this week?")
        XCTAssertTrue(c.turns[0].answer.contains("[doc:401]"))
        let shown = a.aiLinked(c.turns[0].answer)
        XCTAssertTrue(shown.contains("[Launch plan](workboard://doc/401)"), shown)
        XCTAssertTrue(shown.contains("](workboard://task/"), shown)
        XCTAssertTrue(shown.contains("[#general](workboard://ai-msg/301/311)"), shown)
        XCTAssertEqual(server.aiAsked.last?.lang, "en")
        // the next question takes the earlier turns along
        XCTAssertEqual(a.aiAskQuestion("And next week?", in: chat), chat)
        await until("second turn") { a.aiChat(chat)?.turns.count == 2 }
        guard case let .question(_, history)? = server.aiAsked.last?.ask else { return XCTFail("not a question") }
        XCTAssertEqual(history, [AiTurn(question: "What's due this week?", answer: c.turns[0].answer)])
        // mine only: not on the server, and nothing left waiting for it
        await until("nothing waiting") { a.waitingCount == 0 }
        XCTAssertFalse((server.current?.at("extra.ai_chats")?.array ?? []).contains { $0["id"]?.uint == chat })
    }

    /// My chats reach my other devices through `mine`; a deleted one goes there too.
    func testMyChatsReachMyOtherDevice() async throws {
        let (server, url) = try await aiServer()
        defer { server.stop() }
        let a = client(url, me: 1)
        let b = client(url, me: 1)
        await until("AI") { a.aiOffered && b.aiOffered }
        let chat = try XCTUnwrap(a.aiAskQuestion("Summarize my open tasks", in: nil))
        await until("on my other device") { b.aiChat(chat)?.turns.count == 1 }
        XCTAssertTrue(b.aiChat(chat)?.personal ?? false)
        XCTAssertTrue(a.aiDeleteChat(chat))
        await until("gone there too") { b.aiChat(chat) == nil }
    }

    /// Shared, a chat reaches the team; taken back, it leaves them and
    /// stays mine under a new id. A teammate's question goes on in a copy.
    func testSharingAChat() async throws {
        let (server, url) = try await aiServer(signIn: true)
        defer { server.stop() }
        let a = await signedIn(url, server, 1)
        let alex = await signedIn(url, server, 2)
        await until("AI") { a.aiOffered && alex.aiOffered }
        let chat = try XCTUnwrap(a.aiAskQuestion("Which tasks are overdue?", in: nil))
        await until("kept") { a.aiChat(chat) != nil }
        XCTAssertFalse(alex.aiShareChat(chat), "not theirs")
        XCTAssertTrue(a.aiShareChat(chat))
        XCTAssertFalse(a.aiChat(chat)?.personal ?? true)
        await until("the team has it") { alex.aiChat(chat)?.turns.count == 1 }
        XCTAssertFalse(alex.aiDeleteChat(chat), "only who asked deletes it")
        // Alex asks on: a chat of their own
        let theirs = try XCTUnwrap(alex.aiAskQuestion("Tell me more", in: chat))
        XCTAssertNotEqual(theirs, chat)
        await until("Alex's copy answered") { alex.aiChat(theirs)?.turns.count == 2 }
        XCTAssertEqual(alex.aiChat(theirs)?.by, 2)
        XCTAssertTrue(alex.aiChat(theirs)?.personal ?? false)
        XCTAssertEqual(a.aiChat(chat)?.turns.count, 1, "the shared one is as it was")
        // taken back
        let back = try XCTUnwrap(a.aiUnshareChat(chat))
        XCTAssertNotEqual(back, chat)
        XCTAssertNil(a.aiChat(chat))
        XCTAssertTrue(a.aiChat(back)?.personal ?? false)
        XCTAssertEqual(a.aiChat(back)?.turns.first?.question, "Which tasks are overdue?")
        await until("gone for the team") { alex.aiChat(chat) == nil }
        await until("nothing waiting") { a.waitingCount == 0 && alex.waitingCount == 0 }
    }

    /// Stop on the AI page; a sheet that closes drops its request; a failed
    /// question goes when another is asked; the server's error is kept.
    func testStoppingAndFailing() async throws {
        let (server, url) = try await aiServer()
        defer { server.stop() }
        let a = client(url, me: 1)
        await until("AI") { a.aiOffered }
        server.aiGap = 0.3
        let chat = try XCTUnwrap(a.aiAskQuestion("What did I miss in chat lately?", in: nil))
        let job = try XCTUnwrap(a.aiLive(in: chat).first?.job)
        await until("the answer started") { !(a.ai.jobs[job]?.text ?? "").isEmpty }
        a.aiStopAnswer(job)
        XCTAssertEqual(a.ai.jobs[job]?.state, .failed(AI.stopped))
        XCTAssertFalse(a.aiAnswering(in: chat))
        await until("stopped on the server") { server.aiGoing == 0 }
        XCTAssertNil(a.aiChat(chat), "a stopped answer isn't kept")
        // asked again: it takes the stopped one's place
        server.aiGap = 0.01
        XCTAssertEqual(a.aiAskQuestion("What did I miss in chat lately?", in: chat, retry: job), chat)
        XCTAssertEqual(a.aiLive(in: chat).count, 1)
        await until("kept") { a.aiChat(chat)?.turns.count == 1 }
        // a sheet closed while its answer comes: stopped there
        server.aiGap = 0.3
        let s = a.aiAsk(.summarizeChannel(channel: 301))
        await until("going") { server.aiGoing == 1 }
        a.aiDrop(s)
        XCTAssertNil(a.ai.jobs[s])
        await until("dropped") { server.aiGoing == 0 }
        // the server's refusal
        server.failNextAi(FakeServer.aiBusyText)
        let f = a.aiAsk(.summarizeChannel(channel: 301))
        await until("failed") { self.done(a, f) }
        XCTAssertEqual(a.ai.jobs[f]?.state, .failed(FakeServer.aiBusyText))
        let g = a.aiAsk(.summarizeChannel(channel: 999))
        await until("not found") { self.done(a, g) }
        XCTAssertEqual(a.ai.jobs[g]?.state, .failed(FakeServer.aiNotFoundText))
    }

    /// Summaries, writing put back into a doc and a description, subtasks added.
    func testSummariesWritingAndSubtasks() async throws {
        let (server, url) = try await aiServer()
        defer { server.stop() }
        let a = client(url, me: 1)
        await until("AI") { a.aiOffered && a.data != nil }
        let sum = a.aiAsk(.summarizeChannel(channel: 301))
        let thread = a.aiAsk(.summarizeThread(channel: 301, message: 311))
        await until("summaries") { self.done(a, sum) && self.done(a, thread) }
        XCTAssertTrue(a.ai.jobs[sum]?.text.contains("[msg:301:") ?? false)
        XCTAssertTrue(a.aiLinked(a.ai.jobs[thread]?.text ?? "").contains("[#general](workboard://ai-msg/301/312)"))
        XCTAssertEqual(a.aiThread(of: 312, in: 301), 311)
        XCTAssertNil(a.aiThread(of: 311, in: 301))

        // the whole doc page, replaced (its text before kept as a version)
        let doc = try XCTUnwrap(a.view.docs.first { $0.id == 401 })
        let w = a.aiAsk(.write(how: "improve", text: doc.body, title: doc.title))
        await until("written") { self.done(a, w) }
        let answer = try XCTUnwrap(a.ai.jobs[w]?.text)
        XCTAssertNil(a.aiPutIn(.doc(401, range: nil, was: doc.body), answer: answer, replace: true))
        XCTAssertEqual(a.view.docs.first { $0.id == 401 }?.body, "Better: " + doc.body.trimmed)
        XCTAssertFalse(a.view.docs.first { $0.id == 401 }?.versions.isEmpty ?? true)
        // changed meanwhile: not put in
        XCTAssertEqual(a.aiPutIn(.doc(401, range: nil, was: doc.body), answer: answer, replace: true), AI.changed)
        // a part of it, below
        let now = try XCTUnwrap(a.view.docs.first { $0.id == 401 }?.body)
        XCTAssertNil(a.aiPutIn(.doc(401, range: 0..<6, was: "Better"), answer: "Added", replace: false))
        XCTAssertEqual(a.view.docs.first { $0.id == 401 }?.body, "Better\n\nAdded\n\n" + now.dropFirst(6).drop { $0 == " " })
        XCTAssertEqual(a.aiPutIn(.doc(999, range: nil, was: ""), answer: "x", replace: true), AI.pageGone)

        // a task's empty description: a first draft
        let t = try XCTUnwrap(a.view.tasks.first { $0.id == 202 })
        let d = a.aiAsk(.write(how: "draft", text: t.description, title: t.name))
        await until("drafted") { self.done(a, d) }
        XCTAssertNil(a.aiPutIn(.description(202, was: t.description), answer: a.ai.jobs[d]!.text, replace: true))
        XCTAssertTrue(a.view.tasks.first { $0.id == 202 }?.description.hasPrefix("# \(t.name)") ?? false)
        XCTAssertEqual(a.aiPutIn(.description(999, was: ""), answer: "x", replace: true), AI.taskGone)

        // subtasks
        let s = a.aiAsk(.subtasks(name: "Launch", description: ""))
        await until("suggested") { self.done(a, s) }
        let names = try XCTUnwrap(AI.subtasks(in: a.ai.jobs[s]!.text))
        XCTAssertEqual(names, ["Plan Launch", "Draft Launch", "Review Launch"])
        XCTAssertTrue(a.aiAddSubtasks(Array(names.prefix(2)), to: 201))
        XCTAssertEqual(a.view.subtasks(of: 201).map(\.name).suffix(2), ["Plan Launch", "Draft Launch"])
        XCTAssertFalse(a.aiAddSubtasks(["x"], to: 999))
        await until("on the server") { (server.current?["tasks"]?.array ?? []).filter { $0["parent"]?.uint == 201 }.count >= 2 }
    }

    /// Skills and Artifacts: a chat saved as a private doc lists there.
    func testSkillsAndArtifacts() async throws {
        let (server, url) = try await aiServer(signIn: true)
        defer { server.stop() }
        let a = await signedIn(url, server, 1)
        let alex = await signedIn(url, server, 2)
        await until("AI") { a.aiOffered && alex.aiOffered }
        XCTAssertFalse(a.aiSaveSkill(nil, name: " ", prompt: "x"))
        XCTAssertTrue(a.aiSaveSkill(nil, name: " Weekly report ", prompt: "Write it."))
        XCTAssertTrue(a.aiSaveSkill(nil, name: "catch me up", prompt: "Sum up."))
        XCTAssertEqual(a.aiSkills.map(\.name), ["catch me up", "Weekly report"])
        let skill = try XCTUnwrap(a.aiSkills.last)
        await until("the team has them") { alex.aiSkills.count == 2 }
        XCTAssertTrue(a.aiCanChange(skill))
        XCTAssertFalse(alex.aiCanChange(skill), "theirs, and Alex is a member")
        XCTAssertTrue(a.aiSaveSkill(skill.id, name: "Weekly report", prompt: "Shorter."))
        await until("changed for the team") { alex.aiSkills.first { $0.id == skill.id }?.prompt == "Shorter." }
        XCTAssertTrue(a.aiDeleteSkill(skill.id))
        await until("deleted for the team") { alex.aiSkills.count == 1 }

        let chat = try XCTUnwrap(a.aiAskQuestion("What's due this week?", in: nil))
        await until("kept") { a.aiChat(chat) != nil }
        let doc = try XCTUnwrap(a.aiChatToDoc(chat))
        let made = try XCTUnwrap(a.view.docs.first { $0.id == doc })
        XCTAssertTrue(made.isPrivate)
        XCTAssertEqual(made.title, "What's due this week?")
        XCTAssertTrue(made.body.hasPrefix("## What's due this week?\n\n"))
        XCTAssertTrue(made.body.contains("[Launch plan](workboard://doc/401)"))
        XCTAssertTrue(made.body.contains("said so in #general."), made.body)
        XCTAssertEqual(a.aiArtifacts.map(\.id), [doc])
        XCTAssertEqual(a.aiArtifacts.first?.kind, "chat")
        await until("on the server") { (server.current?["docs"]?.array ?? []).contains { $0["id"]?.uint == doc } }
        XCTAssertTrue(alex.aiArtifacts.isEmpty, "private to me")
    }

    /// Settings > AI: the owner adds, replaces and removes the key; the
    /// server says whether it's on to everyone; someone else is turned down.
    func testTheOwnerSetsTheKey() async throws {
        let server = FakeServer(snapshot: SampleWorkspace.make(), requireSignIn: true)
        let url = try await start(server)
        defer { server.stop() }
        let owner = device(url)
        await until("asked to sign in") { owner.state == .signIn }
        owner.signIn(.link(code: server.linkCode(member: 1)))
        let sam = device(url)
        await until("asked to sign in") { sam.state == .signIn }
        sam.signIn(.link(code: server.linkCode(member: 3)))
        await until("both in") { owner.state.isConnected && sam.state.isConnected && owner.myRole == .owner }
        XCTAssertTrue(owner.aiOwnerRights)
        XCTAssertFalse(sam.aiOwnerRights)
        owner.aiAskKey()
        await until("the hint") { owner.ai.keyHint != nil }
        XCTAssertEqual(owner.ai.keyHint, .some(nil), "no key yet")
        XCTAssertTrue(owner.aiSetKey("not-a-key"))
        await until("turned down") { owner.ai.keyError != nil }
        XCTAssertEqual(owner.ai.keyError, FakeServer.keyBadText)
        XCTAssertFalse(owner.ai.keySending)
        XCTAssertTrue(owner.aiSetKey(" sk-ant-api03-abcdefghij1234 "))
        XCTAssertTrue(owner.ai.keySending)
        await until("saved") { owner.ai.keyHint == .some("sk-ant-…1234") }
        XCTAssertEqual(owner.ai.keyNotice, "Key saved. AI is on for everyone in this workspace.")
        XCTAssertNil(owner.ai.keyError)
        await until("on for everyone") { owner.aiOffered && sam.aiOffered }
        owner.aiClearKeyNotice()
        XCTAssertNil(owner.ai.keyNotice)
        // someone else
        sam.aiSetKey("sk-ant-api03-zzzzzzzzzz9999")
        await until("refused") { sam.ai.keyError != nil }
        XCTAssertEqual(sam.ai.keyError, FakeServer.keyOwnerOnlyText)
        XCTAssertNil(sam.notice, "the refusal is the key's, not a notice")
        // removed
        owner.aiSetKey("")
        await until("removed") { owner.ai.keyHint == .some(nil) }
        XCTAssertEqual(owner.ai.keyNotice, "Key removed. AI is off in this workspace.")
        await until("off for everyone") { !owner.aiOffered && !sam.aiOffered }
    }

    /// A personal item's changes never wait for the server, which never
    /// shows them back.
    func testPersonalChatsAreNotWaitedFor() {
        let d: JSON = ["extra": ["ai_chats": [["id": 5, "personal": true, "turns": [["id": 50, "question": "q"]]], ["id": 6, "turns": [["id": 60]]]]]]
        XCTAssertEqual(Sync.personalIds(d), [5, 50])
    }
}
