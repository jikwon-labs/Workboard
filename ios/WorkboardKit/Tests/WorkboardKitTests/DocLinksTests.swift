import XCTest
@testable import WorkboardKit

final class DocLinksTests: XCTestCase {
    // the Mac's doc_word_reads_the_title_being_typed_after_two_brackets
    func testWordReadsTheTitleBeingTypedAfterTwoBrackets() {
        XCTAssertEqual(DocLinks.word("see [["), "")
        XCTAssertEqual(DocLinks.word("see [[Proj"), "Proj")
        XCTAssertEqual(DocLinks.word("see [[Project brief"), "Project brief")
        XCTAssertNil(DocLinks.word("see [[Plan]] done"))
        XCTAssertNil(DocLinks.word("[[a\nb"))
        XCTAssertNil(DocLinks.word("see [x](y)"))
        XCTAssertEqual(DocLinks.word("[[문서"), "문서")
    }

    func testPutSwapsWhatWasTypedForTheLinkAndASpace() {
        XCTAssertEqual(DocLinks.put("see [[Pro", doc: 7), "see workboard://doc/7 ")
        XCTAssertEqual(DocLinks.put("see [[", doc: 7), "see workboard://doc/7 ")
        XCTAssertEqual(DocLinks.put("기획 [[기획", doc: 12), "기획 workboard://doc/12 ")
    }

    func doc(_ id: UInt64, _ title: String, updated: Int64, archived: Bool = false) -> DocView {
        DocView(["id": .int(Int64(id)), "title": .string(title), "updated": .int(updated), "archived": .bool(archived)])
    }

    func testChoicesAreTitlesWithTheWordsNewestFirst() {
        let docs = [doc(1, "Project brief", updated: 10), doc(2, "Roadmap", updated: 30), doc(3, "project plan", updated: 20),
                    doc(4, "Project old", updated: 99, archived: true), doc(5, "  ", updated: 5)]
        XCTAssertEqual(DocLinks.choices(docs, query: "proj").map(\.id), [3, 1])
        XCTAssertEqual(DocLinks.choices(docs, query: "").map(\.id), [2, 3, 1, 5])
        XCTAssertEqual(DocLinks.choices(docs, query: "", max: 2).map(\.id), [2, 3])
        XCTAssertEqual(DocLinks.choices(docs, query: "", untitled: "제목 없음").last?.title, "제목 없음")
        XCTAssertTrue(DocLinks.choices(docs, query: "nothing").isEmpty)
    }

    // the Mac's comment_lines_split_into_mentions_and_links and find_links
    func testFindReadsLinksAndLeavesTrailingPunctuation() {
        let s = "hi see workboard://task/42, ok (workboard://doc/3) and workboard://whiteboard/9."
        let found = DocLinks.find(s)
        XCTAssertEqual(found.map(\.link), [.task(42), .doc(3), .whiteboard(9)])
        XCTAssertEqual(found.map { String(s[$0.range]) }, ["workboard://task/42", "workboard://doc/3", "workboard://whiteboard/9"])
        XCTAssertTrue(DocLinks.find("workboard://task/ and workboard://join?code=1").isEmpty)
        XCTAssertFalse(DocLinks.has("no links"))
    }

    // the Mac's a_link_swapped_for_its_name_moves_what_comes_after
    func testNamedShowsTheTitleAsALinkAndKeepsTheRest() {
        let a = ChatFormat.inline("**hi** é workboard://doc/2 and **bye** workboard://doc/9")
        let out = DocLinks.named(a, title: { $0 == .doc(2) ? "Plan" : nil })
        XCTAssertEqual(String(out.characters), "hi é Plan and bye workboard://doc/9")
        let runs = out.runs.filter { $0.link != nil }
        XCTAssertEqual(runs.map { String(out[$0.range].characters) }, ["Plan", "workboard://doc/9"])
        XCTAssertEqual(runs.first?.link?.absoluteString, "workboard://doc/2")
        // what came after the swapped link keeps its bold
        let bye = out.runs.first { String(out[$0.range].characters) == "bye" }
        XCTAssertEqual(bye?.inlinePresentationIntent, .stronglyEmphasized)
    }

    func testTaskMarksInADocReadAsTaskLinks() {
        let s = "Do [task:5] then [task:x] and [task:7"
        XCTAssertEqual(DocLinks.taskMarks(s).map(\.task), [5, 0])
        let out = DocLinks.named(AttributedString(s), title: { _ in nil }, mark: { $0 == 5 ? "\u{2611} Ship it" : "missing task" })
        XCTAssertEqual(String(out.characters), "Do \u{2611} Ship it then missing task and [task:7")
        XCTAssertEqual(out.runs.compactMap(\.link).map(\.absoluteString), ["workboard://task/5", "workboard://task/0"])
    }
}
