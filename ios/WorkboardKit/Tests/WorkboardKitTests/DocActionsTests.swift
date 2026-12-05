import XCTest
@testable import WorkboardKit
import WorkboardFakeServer

/// A doc's Copy link, Export as Markdown and Duplicate, giving what the Mac
/// gives (nav::doc_link, export_doc, duplicate_doc).
final class DocActionsTests: XCTestCase {
    func docs(_ d: JSON) -> [JSON] { d["docs"]!.array! }
    func doc(_ d: JSON, _ id: UInt64) -> JSON { docs(d).first { $0["id"]?.uint == id }! }

    /// 401 with pages 501 ("Scope") > 502 ("Details"), and 503 ("Risks").
    func withPages() -> JSON {
        var d = SampleWorkspace.make()
        XCTAssertTrue(Edits.addPage(&d, parent: 401, me: 2, id: 501, ts: 10))
        XCTAssertTrue(Edits.addPage(&d, parent: 501, me: 2, id: 502, ts: 11))
        XCTAssertTrue(Edits.addPage(&d, parent: 401, me: 2, id: 503, ts: 12))
        Edits.setDocTitle(&d, doc: 501, to: "Scope", ts: 13)
        Edits.setDocBody(&d, doc: 501, to: "Only the website.", ts: 13)
        Edits.setDocTitle(&d, doc: 502, to: "Details", ts: 14)
        Edits.setDocTitle(&d, doc: 503, to: "Risks", ts: 15)
        Edits.setDocBody(&d, doc: 503, to: "Rain.", ts: 15)
        return d
    }

    func testADocLinkIsTheMacs() {
        XCTAssertEqual(ItemLink.doc(401).url, "workboard://doc/401")
        XCTAssertEqual(ItemLink.parse("workboard://doc/401"), .doc(401))
        XCTAssertEqual(ItemLink.parse(" Workboard://DOC/7/ "), .doc(7))
        XCTAssertNil(ItemLink.parse("workboard://doc/"))
        XCTAssertNil(InviteLink.parse("workboard://doc/1"))
    }

    func testExportIsTheMacsMarkdownWithItsPagesAsSections() {
        var d = withPages()
        d.updateItem(at: "docs", id: 401) { $0["updated"] = .int(1_764_900_000) }
        let utc = TimeZone(identifier: "UTC")!
        XCTAssertEqual(Edits.docSubtree(d, 401), [401, 501, 503, 502])
        XCTAssertEqual(Edits.docMarkdown(d, doc: 401, timeZone: utc), """
        # Launch plan

        _Jamie Park \u{2022} last updated 2025-12-05 02:00_

        Goals

        - Ship the website on Friday
        - Post on the blog

        Owners: Jamie, Alex

        ## Scope

        Only the website.

        ### Details



        ## Risks

        Rain.

        """)
        // a page exports with its own pages only
        XCTAssertEqual(Edits.docMarkdown(d, doc: 501, timeZone: utc)?.hasSuffix("\n\n## Details\n\n\n"), true)
        XCTAssertNil(Edits.docMarkdown(d, doc: 999))
        XCTAssertEqual(Edits.docExportName(d, doc: 401), "Launch plan (401).md")
        // an archived page is in it too, as on the Mac
        Edits.setDocArchived(&d, doc: 503, true, ts: 20)
        XCTAssertEqual(Edits.docMarkdown(d, doc: 401, timeZone: utc)?.hasSuffix("\n## Risks\n\nRain.\n"), true)
    }

    func testTheExportedFileIsNamedLikeTheMacsArchive() {
        var d = SampleWorkspace.make()
        Edits.addDoc(&d, title: "Q3: budget/plan?", space: nil, me: 1, id: 1_838_994_293_429_845, ts: 1)
        Edits.addDoc(&d, title: "x", space: nil, me: 1, id: 900, ts: 1)
        Edits.setDocTitle(&d, doc: 900, to: " ** ", ts: 2)
        Edits.addDoc(&d, title: "x", space: nil, me: 1, id: 901, ts: 1)
        Edits.setDocTitle(&d, doc: 901, to: "회의록 12월", ts: 2)
        XCTAssertEqual(Edits.docExportName(d, doc: 1_838_994_293_429_845), "Q3_ budget_plan_ (29845).md")
        XCTAssertEqual(Edits.docExportName(d, doc: 900), "__ (900).md", "only spaces trimmed, as the Mac trims")
        XCTAssertEqual(Edits.docExportName(d, doc: 901), "회의록 12월 (901).md")
    }

    func testDuplicateCopiesThePageAndItsPagesRightAfterIt() {
        var d = withPages()
        // the original has a version, views, a folder and tags
        d.updateItem(at: "docs", id: 401) {
            $0["versions"] = [["id": 801, "at": 5, "by": 1, "title": "Launch plan", "body": "old"]]
            $0["views"] = [["id": 802, "member": 2, "at": [5]]]
            $0["folder"] = 701
            $0["tags"] = ["q3"]
        }
        let order = docs(d).map { $0["id"]!.uint! }
        var ids: [UInt64] = [901, 902, 903, 904]
        XCTAssertEqual(Edits.duplicateDoc(&d, doc: 401, me: 3, ts: 99) { ids.removeFirst() }, 901)
        XCTAssertTrue(ids.isEmpty, "one id per page")
        let at = order.firstIndex(of: 401)! + 1
        XCTAssertEqual(docs(d).map { $0["id"]!.uint! }, Array(order[..<at]) + [901, 902, 903, 904] + Array(order[at...]),
                       "right after the original, the page first")
        let copy = doc(d, 901)
        XCTAssertEqual(copy["title"], "Launch plan (copy)")
        XCTAssertEqual(copy["body"], doc(d, 401)["body"])
        XCTAssertEqual(copy["owner"], 3)
        XCTAssertEqual(copy["created"], 99)
        XCTAssertEqual(copy["updated"], 99)
        XCTAssertNil(copy["versions"], "no history of its own")
        XCTAssertNil(copy["views"], "starts unread")
        XCTAssertEqual(copy["folder"], 701, "everything else as the original")
        XCTAssertEqual(copy["tags"], ["q3"])
        XCTAssertEqual(copy["parent"], .null)
        // its pages keep their titles, under the copies
        XCTAssertEqual(doc(d, 902)["title"], "Scope")
        XCTAssertEqual(doc(d, 902)["parent"], 901)
        XCTAssertEqual(doc(d, 903)["title"], "Risks")
        XCTAssertEqual(doc(d, 903)["parent"], 901)
        XCTAssertEqual(doc(d, 904)["title"], "Details")
        XCTAssertEqual(doc(d, 904)["parent"], 902)
        XCTAssertEqual(doc(d, 904)["owner"], 3)
        // the original is untouched
        XCTAssertEqual(doc(d, 502)["parent"], 501)
        XCTAssertEqual(doc(d, 401)["title"], "Launch plan")
    }

    func testDuplicatingASubPageKeepsItUnderTheSameParent() {
        var d = withPages()
        var ids: [UInt64] = [911, 912]
        XCTAssertEqual(Edits.duplicateDoc(&d, doc: 501, me: 1, ts: 99) { ids.removeFirst() }, 911)
        XCTAssertEqual(doc(d, 911)["title"], "Scope (copy)")
        XCTAssertEqual(doc(d, 911)["parent"], 401, "beside the original")
        XCTAssertEqual(doc(d, 912)["parent"], 911)
        XCTAssertNil(Edits.duplicateDoc(&d, doc: 999, me: 1, ts: 99) { 1 })
    }
}
