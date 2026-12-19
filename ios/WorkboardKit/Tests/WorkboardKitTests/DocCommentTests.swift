import XCTest
@testable import WorkboardKit
import WorkboardFakeServer

/// Comments on a doc's text and reactions to a doc, as the Mac writes and
/// reads them (src/model/doc_comments.rs).
final class DocCommentTests: XCTestCase {
    /// "Launch plan", Jamie's (member 1).
    private let doc: UInt64 = 401

    private func comments(_ d: JSON) -> [DocCommentView] { WorkspaceView(d).docs.first { $0.id == doc }!.comments }
    private func raw(_ d: JSON) -> JSON { (d["docs"]?.array ?? []).first { $0["id"]?.uint == doc }! }

    /// doc_anchor's tests on the Mac: the copy nearest where it was, the
    /// earlier of two as near, counted in characters (Unicode scalars).
    func testAQuoteIsFoundAgainNearestWhereItWas() {
        let body = "one two one two one"
        XCTAssertEqual(DocComments.anchor(body, quote: "one", at: 0), 0..<3)
        XCTAssertEqual(DocComments.anchor(body, quote: "one", at: 9), 8..<11)
        XCTAssertEqual(DocComments.anchor(body, quote: "one", at: 30), 16..<19)
        // text added before it moves it along
        XCTAssertEqual(DocComments.anchor("Hi. " + body, quote: "two", at: 4), 8..<11)
        XCTAssertNil(DocComments.anchor(body, quote: "three", at: 0))
        XCTAssertNil(DocComments.anchor(body, quote: "", at: 0))
        XCTAssertEqual(DocComments.anchor("가나다 라마", quote: "라마", at: 4), 4..<6)
        // a tie goes to the earlier copy
        XCTAssertEqual(DocComments.anchor("ab ab", quote: "ab", at: 1), 0..<2)
        // an emoji is one scalar here but two UTF-16 units in a text view
        let e = "\u{1F44D} ok \u{1F44D} ok"
        // ("ok" at 2 and 7 in scalars; 7 is nearer 5)
        XCTAssertEqual(DocComments.anchor(e, quote: "ok", at: 5), 7..<9)
        let c = [DocCommentView(["id": 1, "author": 2, "text": "x", "ts": 1, "quote": "ok", "at": 5])]
        XCTAssertEqual(DocComments.marksUTF16(e, c).map(\.range), [NSRange(location: 9, length: 2)])
    }

    /// What a selection in a text view becomes: its text and where it
    /// starts in scalars; blanks alone are no comment.
    func testASelectionBecomesAQuote() {
        let text = "\u{1F44D} **bold** 가나"
        let ns = text as NSString
        let q = DocComments.quote(text, utf16: ns.range(of: "**bold**"))
        XCTAssertEqual(q?.quote, "**bold**")
        XCTAssertEqual(q?.at, 2)
        XCTAssertEqual(DocComments.quote(text, utf16: ns.range(of: "가나"))?.at, 11)
        XCTAssertNil(DocComments.quote(text, utf16: NSRange(location: 2, length: 1)), "a space alone")
        XCTAssertNil(DocComments.quote(text, utf16: NSRange(location: 0, length: 0)))
    }

    /// A comment keeps its quote and start (left out at 0), a reply sits
    /// flat in the same list with `reply_to`, and deleting the comment takes
    /// its replies: only its author or the doc's owner may.
    func testCommentsRepliesAndDeleting() {
        var d = SampleWorkspace.make()
        XCTAssertFalse(Edits.addDocComment(&d, doc: doc, id: 1001, me: 2, quote: "Goals", at: 0, text: "  ", ts: 10), "nothing said")
        XCTAssertFalse(Edits.addDocComment(&d, doc: doc, id: 1001, me: 2, quote: "", at: 0, text: "Hi", ts: 10), "nothing quoted")
        XCTAssertTrue(Edits.addDocComment(&d, doc: doc, id: 1001, me: 2, quote: "Goals", at: 0, text: " Which ones? ", ts: 10))
        XCTAssertTrue(Edits.addDocComment(&d, doc: doc, id: 1002, me: 3, quote: "blog", at: 40, text: "Which blog?", ts: 11))
        XCTAssertTrue(Edits.replyToDocComment(&d, doc: doc, comment: 1001, id: 1003, me: 1, text: "All of them", ts: 12))
        XCTAssertFalse(Edits.replyToDocComment(&d, doc: doc, comment: 999, id: 1004, me: 1, text: "Lost", ts: 12), "no such comment")
        let first = raw(d)["comments"]!.array![0]
        XCTAssertEqual(first, ["id": 1001, "author": 2, "quote": "Goals", "text": "Which ones?", "ts": 10], "no at when 0")
        XCTAssertEqual(raw(d)["comments"]!.array![1]["at"], 40)
        XCTAssertEqual(raw(d)["comments"]!.array![2], ["id": 1003, "author": 1, "text": "All of them", "ts": 12, "reply_to": 1001])
        let all = comments(d)
        XCTAssertEqual(DocComments.threads(all).map(\.id), [1001, 1002])
        XCTAssertEqual(DocComments.replies(all, to: 1001).map(\.id), [1003])
        // where they show in the body ("blog" is gone from 40 but found again)
        let body = WorkspaceView(d).docs.first { $0.id == doc }!.body
        let marks = DocComments.marks(body, all)
        XCTAssertEqual(marks.map(\.id), [1001, 1002])
        XCTAssertEqual(marks[0].range, 0..<5)

        // a long quote is cut to 2000 characters
        XCTAssertTrue(Edits.addDocComment(&d, doc: doc, id: 1005, me: 2, quote: String(repeating: "가", count: 2500), at: 3, text: "Long", ts: 13))
        XCTAssertEqual(comments(d).first { $0.id == 1005 }?.quote.unicodeScalars.count, DocComments.quoteMax)

        // Sam may not delete Alex's comment; Alex may, and its reply goes with it
        XCTAssertFalse(Edits.deleteDocComment(&d, doc: doc, comment: 1001, me: 3))
        XCTAssertTrue(Edits.deleteDocComment(&d, doc: doc, comment: 1001, me: 2))
        XCTAssertEqual(comments(d).map(\.id), [1002, 1005])
        // the doc's owner may delete anyone's
        XCTAssertTrue(Edits.deleteDocComment(&d, doc: doc, comment: 1002, me: 1))
        XCTAssertTrue(Edits.deleteDocComment(&d, doc: doc, comment: 1005, me: 2))
        XCTAssertNil(raw(d)["comments"], "left out once empty")
    }

    /// My reaction goes on and comes off; an emoji nobody is on is gone.
    func testAReactionGoesOnAndComesOff() {
        var d = SampleWorkspace.make()
        Edits.toggleDocReaction(&d, doc: doc, emoji: "x", me: 1)
        Edits.toggleDocReaction(&d, doc: doc, emoji: "x", me: 2)
        Edits.toggleDocReaction(&d, doc: doc, emoji: "y", me: 1)
        XCTAssertEqual(raw(d)["reactions"], [["emoji": "x", "users": [1, 2]], ["emoji": "y", "users": [1]]])
        Edits.toggleDocReaction(&d, doc: doc, emoji: "x", me: 1)
        Edits.toggleDocReaction(&d, doc: doc, emoji: "x", me: 2)
        XCTAssertEqual(WorkspaceView(d).docs.first { $0.id == doc }!.reactions, [ReactionView(emoji: "y", users: [1])])
        Edits.toggleDocReaction(&d, doc: doc, emoji: "y", me: 1)
        XCTAssertNil(raw(d)["reactions"], "left out once empty")
    }

    /// A copy of a doc starts with none of the original's comments or reactions.
    func testADuplicateLeavesCommentsBehind() {
        var d = SampleWorkspace.make()
        Edits.addDocComment(&d, doc: doc, id: 1001, me: 2, quote: "Goals", at: 0, text: "Hi", ts: 10)
        Edits.toggleDocReaction(&d, doc: doc, emoji: "x", me: 2)
        var next: UInt64 = 5000
        let copy = Edits.duplicateDoc(&d, doc: doc, me: 1, ts: 20) { next += 1; return next }!
        let c = (d["docs"]?.array ?? []).first { $0["id"]?.uint == copy }!
        XCTAssertNil(c["comments"])
        XCTAssertNil(c["reactions"])
    }

    /// Who an Inbox row goes to: the doc's owner for a comment on its
    /// text; for a reply, the owner, the comment's writer and whoever
    /// replied under it before. Keyed doccomment:<doc>:<id>, opened on the
    /// comment on the text; marking the comment read takes them all.
    func testInboxRowsGoToTheOwnerAndThoseInTheThread() {
        var d = SampleWorkspace.make()
        Edits.addDocComment(&d, doc: doc, id: 1001, me: 2, quote: "Goals", at: 0, text: "Which ones?", ts: 100)
        Edits.replyToDocComment(&d, doc: doc, comment: 1001, id: 1002, me: 3, text: "All", ts: 101)
        Edits.replyToDocComment(&d, doc: doc, comment: 1001, id: 1003, me: 4, text: "Me too", ts: 102)
        Edits.addDocComment(&d, doc: doc, id: 1004, me: 1, quote: "blog", at: 40, text: "Mine", ts: 103)
        Edits.replyToDocComment(&d, doc: doc, comment: 1004, id: 1005, me: 2, text: "Ok", ts: 104)

        func keys(_ me: UInt64) -> [String] { Inbox.items(d, me: me).filter(\.isDoc).map(\.key) }
        // Jamie owns the doc: every comment and reply by someone else
        XCTAssertEqual(keys(1), ["doccomment:401:1005", "doccomment:401:1003", "doccomment:401:1002", "doccomment:401:1001"])
        // Alex wrote 1001: its replies, but not Jamie's comment
        XCTAssertEqual(keys(2), ["doccomment:401:1003", "doccomment:401:1002"])
        // Sam replied first: only the replies after his
        XCTAssertEqual(keys(3), ["doccomment:401:1003"])
        // Kim replied last: nothing after
        XCTAssertEqual(keys(4), [])

        let rows = Inbox.items(d, me: 1).filter(\.isDoc)
        let comment = rows.first { $0.key == "doccomment:401:1001" }!
        let reply = rows.first { $0.key == "doccomment:401:1002" }!
        XCTAssertEqual(comment.source, .doc(401, comment: 1001))
        XCTAssertEqual(reply.source, .doc(401, comment: 1001), "a reply opens the comment it answers")
        XCTAssertEqual(comment.title, "Launch plan")
        XCTAssertEqual(comment.tab, .primary)
        XCTAssertFalse(comment.reply)
        XCTAssertTrue(reply.reply)
        XCTAssertEqual(Inbox.line(comment, author: "Alex Kim"), "Alex Kim commented: Which ones?")
        XCTAssertEqual(Inbox.line(reply, author: "Sam Lee"), "Sam Lee replied: All")

        // the comments setting off: to Other
        d.set("extra.notify", ["comments": false])
        XCTAssertEqual(Inbox.items(d, me: 1).first { $0.key == "doccomment:401:1001" }?.tab, .other)

        // the card open: the comment and its replies are read, the other comment's aren't
        Edits.markDocCommentRead(&d, doc: doc, comment: 1001, me: 1)
        XCTAssertEqual(d.at("extra.replies_read"), ["doccomment:401:1001", "doccomment:401:1002", "doccomment:401:1003"])
        // the Inbox's input changes with the comments, not with the body
        var e = d
        Edits.setDocBody(&e, doc: doc, to: "Changed", ts: 200)
        XCTAssertEqual(Inbox.Inputs(d), Inbox.Inputs(e))
        Edits.replyToDocComment(&e, doc: doc, comment: 1001, id: 1006, me: 2, text: "More", ts: 201)
        XCTAssertNotEqual(Inbox.Inputs(d), Inbox.Inputs(e))
    }

    /// A comment or reply keeps who it @mentions (the one picked of two
    /// with one name); its writer may change its text, which works its
    /// mentions out again and says when it was changed. No one else may.
    func testMentionsAndChangingMyOwn() {
        var d = SampleWorkspace.make()
        XCTAssertTrue(Edits.addDocComment(&d, doc: doc, id: 1001, me: 2, quote: "Goals", at: 0, text: "@Sam Lee which ones?", ts: 10))
        XCTAssertEqual(raw(d)["comments"]?.array?[0]["mentions"], [3])
        XCTAssertTrue(Edits.replyToDocComment(&d, doc: doc, comment: 1001, id: 1002, me: 3, text: "Ask @Jamie Park", ts: 11))
        XCTAssertEqual(comments(d).first { $0.id == 1002 }?.mentions, [1])
        XCTAssertTrue(Edits.replyToDocComment(&d, doc: doc, comment: 1001, id: 1003, me: 3, text: "plain", ts: 12))
        XCTAssertNil(raw(d)["comments"]?.array?[2]["mentions"], "left out when no one")

        // only Alex may change Alex's comment
        XCTAssertFalse(Edits.editDocComment(&d, doc: doc, comment: 1001, me: 1, text: "Hijacked", ts: 20))
        XCTAssertFalse(Edits.editDocComment(&d, doc: doc, comment: 1001, me: 2, text: " @Sam Lee which ones? ", ts: 20), "the same text")
        XCTAssertFalse(Edits.editDocComment(&d, doc: doc, comment: 1001, me: 2, text: "  ", ts: 20))
        XCTAssertNil(comments(d).first { $0.id == 1001 }?.edited)
        XCTAssertTrue(Edits.editDocComment(&d, doc: doc, comment: 1001, me: 2, text: "@Sam Lee and @Jamie Park, which?", ts: 21))
        let c = comments(d).first { $0.id == 1001 }!
        XCTAssertEqual(c.text, "@Sam Lee and @Jamie Park, which?")
        XCTAssertEqual(c.edited, 21)
        XCTAssertEqual(c.ts, 10, "when it was written stays")
        XCTAssertEqual(c.mentions, [3, 1])
        XCTAssertEqual(c.quote, "Goals")
        // a reply too, and a mention taken out goes
        XCTAssertTrue(Edits.editDocComment(&d, doc: doc, comment: 1002, me: 3, text: "Never mind", ts: 22))
        XCTAssertNil(raw(d)["comments"]?.array?[1]["mentions"])
        XCTAssertTrue(DocComments.mayEdit(c, me: 2))
        XCTAssertFalse(DocComments.mayEdit(c, me: 1), "not even the doc's owner")

        // of two Sam Lees, the one picked
        var two = d
        var people = two["members"]?.array ?? []
        people.append(["id": 9, "name": "Sam Lee", "color": [1, 2, 3]])
        two["members"] = .array(people)
        Edits.addDocComment(&two, doc: doc, id: 1004, me: 2, quote: "blog", at: 40, text: "@Sam Lee here", picked: [9], ts: 30)
        XCTAssertEqual(comments(two).first { $0.id == 1004 }?.mentions, [9])
    }

    /// A doc comment or reply that @mentions me is in my Inbox and told as
    /// a mention, though the doc isn't mine and I'm not in its thread.
    func testADocCommentThatMentionsMeIsMine() {
        var d = SampleWorkspace.make()
        Edits.addDocComment(&d, doc: doc, id: 1001, me: 2, quote: "Goals", at: 0, text: "Which ones?", ts: nowTs() - 10)
        Edits.replyToDocComment(&d, doc: doc, comment: 1001, id: 1002, me: 1, text: "@Sam Lee can you say?", ts: nowTs() - 5)
        // Sam (3) is neither the owner nor in the thread
        let rows = Inbox.items(d, me: 3).filter(\.isDoc)
        XCTAssertEqual(rows.map(\.key), ["doccomment:401:1002"])
        XCTAssertTrue(rows[0].mention)
        XCTAssertEqual(rows[0].tab, .primary)
        XCTAssertEqual(rows[0].source, .doc(401, comment: 1001))
        XCTAssertEqual(Inbox.line(rows[0], author: "Jamie Park"), "Jamie Park mentioned you: @Sam Lee can you say?")
        let n = Notify.candidates(d, prefs: NotifyPrefs(), me: 3, manager: false).first { $0.key == "doccomment:401:1002" }
        XCTAssertEqual(n?.kind, .mention)
        XCTAssertEqual(n?.target, .doc(401, comment: 1001))
        XCTAssertTrue(n?.title.hasSuffix("mentioned you in Launch plan") ?? false, n?.title ?? "")
        var off = NotifyPrefs()
        off.mentions = false
        XCTAssertFalse(Notify.candidates(d, prefs: off, me: 3, manager: false).contains { $0.key == "doccomment:401:1002" })
    }

    /// A comment on my doc and a reply are told by the comments choice,
    /// with the doc's title, and open the doc with the comment.
    func testACommentOnMyDocIsTold() {
        var d = SampleWorkspace.make()
        Edits.addDocComment(&d, doc: doc, id: 1001, me: 2, quote: "Goals", at: 0, text: "Which ones?", ts: nowTs() - 10)
        Edits.replyToDocComment(&d, doc: doc, comment: 1001, id: 1002, me: 3, text: "All", ts: nowTs() - 5)
        let notes = Notify.candidates(d, prefs: NotifyPrefs(), me: 1, manager: false)
        let c = notes.first { $0.key == "doccomment:401:1001" }
        XCTAssertEqual(c?.kind, .docComment)
        XCTAssertEqual(c?.target, .doc(401, comment: 1001))
        XCTAssertEqual(c?.body, "Which ones?")
        XCTAssertEqual(c?.subject, "Launch plan")
        XCTAssertTrue(c?.title.hasSuffix("commented on Launch plan") ?? false, c?.title ?? "")
        let r = notes.first { $0.key == "doccomment:401:1002" }
        XCTAssertEqual(r?.kind, .docReply)
        XCTAssertEqual(r?.target, .doc(401, comment: 1001))
        XCTAssertTrue(r?.title.hasSuffix("replied to a comment on Launch plan") ?? false, r?.title ?? "")
        var off = NotifyPrefs()
        off.comments = false
        XCTAssertFalse(Notify.candidates(d, prefs: off, me: 1, manager: false).contains { $0.kind == .docComment || $0.kind == .docReply })
        // nothing for my own
        XCTAssertFalse(Notify.candidates(d, prefs: NotifyPrefs(), me: 2, manager: false).contains { $0.key == "doccomment:401:1001" })
    }

    /// The server's push says "doc:<doc>:<comment>"; it goes away once the
    /// comment and its replies are read, here or on the Mac, or it is deleted.
    func testADocCommentPushOpensTheCommentAndGoesOnceRead() {
        XCTAssertEqual(PushTarget(target: "doc:40:41", task: nil, channel: nil, parent: nil), .doc(40, comment: 41))
        XCTAssertEqual(PushTarget(target: "doc:40", task: nil, channel: nil, parent: nil), PushTarget.none)
        XCTAssertEqual(PushTarget(target: "doc:x:41", task: nil, channel: nil, parent: nil), PushTarget.none)

        var d = SampleWorkspace.make()
        Edits.addDocComment(&d, doc: doc, id: 1001, me: 2, quote: "Goals", at: 0, text: "Which ones?", ts: 100)
        Edits.replyToDocComment(&d, doc: doc, comment: 1001, id: 1002, me: 3, text: "All", ts: 101)
        Edits.replyToDocComment(&d, doc: doc, comment: 1001, id: 1003, me: 1, text: "Thanks", ts: 102)
        let shown = [
            Notify.Shown(id: "push", channel: nil, message: nil, thread: nil, ts: nil, shownAt: 200, kind: "doc_comment", target: "doc:401:1001"),
            Notify.Shown(id: "gone", channel: nil, message: nil, thread: nil, ts: nil, shownAt: 200, kind: "doc_comment", target: "doc:401:1999"),
        ]
        XCTAssertEqual(Notify.readOnes(shown, data: d, me: 1), ["gone"])
        Edits.markDocCommentRead(&d, doc: doc, comment: 1001, me: 1)
        XCTAssertEqual(Notify.readOnes(shown, data: d, me: 1), ["push", "gone"])
        // read rows don't count on the app icon
        let view = WorkspaceView(d)
        XCTAssertFalse(Inbox.items(d, me: 1).filter { $0.isDoc && $0.tab == .primary }.isEmpty)
        let before = Notify.badge(SampleWorkspace.make(), view: WorkspaceView(SampleWorkspace.make()), me: 1)
        XCTAssertEqual(Notify.badge(d, view: view, me: 1), before)
    }
}
