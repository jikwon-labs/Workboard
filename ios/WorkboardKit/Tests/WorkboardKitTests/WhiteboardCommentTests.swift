import XCTest
@testable import WorkboardKit
import WorkboardFakeServer

/// Comments on a whiteboard, as the Mac writes and reads them
/// (src/app/more/wb_comments.rs, WbComment in src/model/extra.rs).
final class WhiteboardCommentTests: XCTestCase {
    private let board: UInt64 = 900

    private func data() -> JSON {
        var d = SampleWorkspace.make()
        Edits.addWhiteboard(&d, me: 1, id: board)
        return d
    }

    private func comments(_ d: JSON) -> [BoardComment] { WorkspaceView(d).whiteboard(d, id: board)!.comments }

    func testACommentIsHeldTo30CharactersAndReadBack() {
        var d = data()
        XCTAssertFalse(Edits.addBoardComment(&d, board: board, id: 901, me: 1, at: [10, 20], text: "   ", ts: 5), "nothing to say")
        XCTAssertTrue(Edits.addBoardComment(&d, board: board, id: 901, me: 1, at: [10, 20], text: " Move the login box up a little, please ", ts: 5))
        let c = comments(d)
        XCTAssertEqual(c.count, 1)
        XCTAssertEqual(c[0].text, "Move the login box up a little")
        XCTAssertEqual(c[0].text.count, BoardComments.maxLength)
        XCTAssertEqual(c[0].pos, [10, 20])
        XCTAssertEqual(c[0].author, 1)
        XCTAssertEqual(c[0].ts, 5)
        // written with every field the Mac's struct needs, and nothing empty
        let raw = WhiteboardView.json(d, board)!["comments"]!.array![0]
        XCTAssertEqual(Set(raw.object!.keys), ["id", "author", "pos", "text", "ts"])
    }

    func testReactionsToggleAndRepliesComeAndGo() {
        var d = data()
        Edits.addBoardComment(&d, board: board, id: 901, me: 1, at: [0, 0], text: "Look", ts: 5)
        Edits.toggleBoardCommentReaction(&d, board: board, comment: 901, emoji: "👍", me: 1)
        Edits.toggleBoardCommentReaction(&d, board: board, comment: 901, emoji: "👍", me: 2)
        XCTAssertEqual(comments(d)[0].reactions, [ReactionView(emoji: "👍", users: [1, 2])])
        Edits.toggleBoardCommentReaction(&d, board: board, comment: 901, emoji: "👍", me: 1)
        Edits.toggleBoardCommentReaction(&d, board: board, comment: 901, emoji: "👍", me: 2)
        XCTAssertTrue(comments(d)[0].reactions.isEmpty)
        XCTAssertNil(WhiteboardView.json(d, board)!["comments"]!.array![0]["reactions"], "left out when empty, as the Mac writes it")

        XCTAssertTrue(Edits.replyToBoardComment(&d, board: board, comment: 901, id: 902, me: 2, text: "On it", ts: 6))
        XCTAssertFalse(Edits.replyToBoardComment(&d, board: board, comment: 999, id: 903, me: 2, text: "Lost", ts: 6))
        XCTAssertEqual(comments(d)[0].replies.map(\.text), ["On it"])
        XCTAssertFalse(Edits.deleteBoardReply(&d, board: board, comment: 901, reply: 902, me: 1), "only its author deletes a reply")
        XCTAssertTrue(Edits.deleteBoardReply(&d, board: board, comment: 901, reply: 902, me: 2))
        XCTAssertTrue(comments(d)[0].replies.isEmpty)

        XCTAssertFalse(Edits.deleteBoardComment(&d, board: board, comment: 901, me: 2), "only its author deletes a comment")
        XCTAssertTrue(Edits.deleteBoardComment(&d, board: board, comment: 901, me: 1))
        XCTAssertTrue(comments(d).isEmpty)
    }

    func testABoardFromTheMacWithCommentsReads() {
        let d: JSON = ["extra": ["whiteboards": [["id": .id(board), "name": "B", "strokes": [], "notes": [],
                                                  "comments": [["id": .id(5), "author": .id(3), "pos": [.double(1.5), .double(2)], "text": "Hi", "ts": .int(9),
                                                                "reactions": [["emoji": "🎉", "users": [.id(3)]]],
                                                                "replies": [["id": .id(6), "author": .id(1), "text": "Yo", "ts": .int(10)]]]]]]]]
        let c = WorkspaceView.empty.whiteboard(d, id: board)!.comments
        XCTAssertEqual(c.first?.pos, [1.5, 2])
        XCTAssertEqual(c.first?.reactions.first?.emoji, "🎉")
        XCTAssertEqual(c.first?.replies.first?.text, "Yo")
    }
}
