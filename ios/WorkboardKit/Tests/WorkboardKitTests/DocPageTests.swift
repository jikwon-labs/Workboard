import XCTest
@testable import WorkboardKit

final class DocPageEditTests: XCTestCase {
    /// A doc 1 with pages 2 and 3 under it and 4 under 3, and a doc 5.
    func sample() -> JSON {
        func d(_ id: UInt64, _ parent: UInt64?, space: UInt64? = 9) -> JSON {
            ["id": .id(id), "parent": parent.map { .id($0) } ?? .null, "space": space.map { .id($0) } ?? .null, "title": .string("D\(id)"), "body": "", "updated": 1]
        }
        return ["docs": [d(1, nil), d(2, 1), d(3, 1), d(4, 3), d(5, nil, space: nil)]]
    }

    func ids(_ data: JSON) -> [UInt64] { (data["docs"]?.array ?? []).compactMap { $0["id"]?.uint } }

    func testWordsAndHeadingsAsTheMacCountsThem() {
        XCTAssertEqual(Edits.docWordCount("one two\nthree  four\t five"), 5)
        XCTAssertEqual(Edits.docWordCount("  "), 0)
        let body = "# Plan\ntext\n## Who \n```\n# not a heading\n```\n### \n#tag\n### Last"
        let h = Edits.docHeadings(body)
        XCTAssertEqual(h.map(\.level), [1, 2, 3])
        XCTAssertEqual(h.map(\.text), ["Plan", "Who", "Last"])
        XCTAssertEqual(h.map(\.line), [0, 2, 8])
    }

    func testTagsGoOnAndOffInTheMacsFormat() {
        var data = sample()
        XCTAssertTrue(Edits.addDocTag(&data, doc: 1, tag: " launch ", ts: 50))
        XCTAssertFalse(Edits.addDocTag(&data, doc: 1, tag: "launch", ts: 60), "once")
        XCTAssertFalse(Edits.addDocTag(&data, doc: 1, tag: "  ", ts: 60))
        Edits.addDocTag(&data, doc: 5, tag: "Alpha", ts: 50)
        XCTAssertEqual(data["docs"]?.array?[0]["tags"], ["launch"])
        XCTAssertEqual(data["docs"]?.array?[0]["updated"], .int(50))
        XCTAssertEqual(Edits.docTags(data), ["Alpha", "launch"])
        XCTAssertTrue(Edits.removeDocTag(&data, doc: 1, tag: "launch"))
        XCTAssertNil(data["docs"]?.array?[0]["tags"], "left out when none, as the Mac writes it")
        XCTAssertFalse(Edits.removeDocTag(&data, doc: 1, tag: "launch"))
    }

    func testMoveToSpaceTakesTheWholeDoc() {
        var data = sample()
        XCTAssertEqual(Edits.docRoot(data, 4), 1)
        XCTAssertTrue(Edits.moveDocToSpace(&data, doc: 3, space: 7, ts: 80))
        let docs = data["docs"]!.array!
        XCTAssertEqual(docs.prefix(4).map { $0["space"]?.uint }, [7, 7, 7, 7])
        XCTAssertNil(docs[4]["space"]?.uint)
        Edits.moveDocToSpace(&data, doc: 1, space: nil, ts: 90)
        XCTAssertEqual(data["docs"]?.array?[0]["space"], .null, "no space is written as null, as the Mac's Option")
    }

    func testMeetingNoteAndWikiMarks() {
        var data = sample()
        XCTAssertTrue(Edits.setDocMeetingNote(&data, doc: 1, true))
        XCTAssertFalse(Edits.setDocMeetingNote(&data, doc: 1, true))
        XCTAssertTrue(Edits.setDocWiki(&data, doc: 1, true))
        XCTAssertTrue(Edits.setDocWiki(&data, doc: 1, false))
        XCTAssertEqual(data["docs"]?.array?[0]["wiki"], .bool(false), "unmarking writes false")
        let v = DocView(data["docs"]!.array![0])
        XCTAssertTrue(v.meetingNote)
        XCTAssertFalse(v.wiki)
    }

    func testPagesMoveUpDownAndUnderAnotherPage() {
        var data = sample()
        XCTAssertTrue(Edits.shiftPage(&data, doc: 3, up: true))
        XCTAssertEqual(ids(data), [1, 3, 2, 4, 5])
        XCTAssertFalse(Edits.shiftPage(&data, doc: 3, up: true), "first already")
        XCTAssertTrue(Edits.shiftPage(&data, doc: 3, up: false))
        XCTAssertEqual(ids(data), [1, 2, 3, 4, 5])
        XCTAssertEqual(Edits.pageTargets(data, page: 3), [1, 2])
        XCTAssertFalse(Edits.movePage(&data, page: 3, under: 4, ts: 5), "not under a page under it")
        XCTAssertTrue(Edits.movePage(&data, page: 4, under: 2, ts: 5))
        XCTAssertEqual(data["docs"]?.array?[3]["parent"]?.uint, 2)
    }

    func testOpensCountForPopularWikis() {
        var data = sample()
        let now: Int64 = 100 * 86_400
        var next: UInt64 = 900
        func newId() -> UInt64 { next += 1; return next }
        Edits.countDocView(&data, doc: 1, me: 3, now: now - 40 * 86_400, newId: newId)
        Edits.countDocView(&data, doc: 1, me: 3, now: now, newId: newId)
        Edits.countDocView(&data, doc: 1, me: 4, now: now, newId: newId)
        let views = data["docs"]!.array![0]["views"]!.array!
        XCTAssertEqual(views.count, 2, "one entry per person")
        XCTAssertEqual(views[0]["at"], [.int(now)], "an open older than 30 days goes")
        Edits.setDocWiki(&data, doc: 1, true)
        Edits.setDocWiki(&data, doc: 2, true)
        let docs = data["docs"]!.array!.map(DocView.init)
        let popular = Edits.popularWikis(docs, now: now)
        XCTAssertEqual(popular.map(\.doc.id), [1, 2])
        XCTAssertEqual(popular.map(\.opens), [2, 0])
    }

    func testDocsFiltersAsTheMacs() {
        func d(_ j: JSON) -> DocView { DocView(j) }
        let mine = d(["id": 1, "owner": 1, "title": "a", "body": ""])
        let theirs = d(["id": 2, "owner": 2, "title": "b", "body": "", "meeting_note": true])
        let secret = d(["id": 3, "owner": 1, "private": true, "title": "c", "body": "", "wiki": true])
        let old = d(["id": 4, "owner": 1, "archived": true, "title": "d", "body": ""])
        let page = d(["id": 5, "owner": 2, "parent": 2, "title": "e", "body": ""])
        let all = [mine, theirs, secret, old, page]
        func list(_ f: DocFilter) -> [UInt64] { all.filter { f.lists($0, me: 1, starred: ["doc:5"]) }.map(\.id) }
        XCTAssertEqual(list(.all), [1, 2, 3])
        XCTAssertEqual(list(.mine), [1, 3])
        XCTAssertEqual(list(.shared), [2])
        XCTAssertEqual(list(.privateDocs), [3])
        XCTAssertEqual(list(.meetings), [2])
        XCTAssertEqual(list(.wikis), [3])
        XCTAssertEqual(list(.archived), [4])
        XCTAssertEqual(list(.favorites), [5], "a starred page is listed by itself")
        XCTAssertEqual(Edits.archivedDocs(["docs": [["id": 4, "archived": true], ["id": 6]]]).map { $0.id }, [4])
    }

    func testLinkTaskPutsTheMarkAtTheCursor() {
        let (t, c) = DocFormat.insertTaskMark("see  now", at: 4, task: 201)
        XCTAssertEqual(t, "see [task:201] now")
        XCTAssertEqual(c, 14)
    }
}
