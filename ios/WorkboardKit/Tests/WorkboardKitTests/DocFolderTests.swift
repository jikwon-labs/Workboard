import XCTest
@testable import WorkboardKit
import WorkboardFakeServer

/// The Docs folders, made, filed into and deleted the way the Mac's Docs
/// sidebar does (src/app/hubs/doc_folders.rs).
final class DocFolderTests: XCTestCase {
    func folders(_ d: JSON) -> [JSON] { d.at("extra.doc_folders")?.array ?? [] }
    func doc(_ d: JSON, _ id: UInt64) -> JSON { d["docs"]!.array!.first { $0["id"]?.uint == id }! }

    func testFoldersAreMadeRenamedAndListedByName() {
        var d = SampleWorkspace.make()
        XCTAssertNil(d.at("extra.doc_folders"), "a workspace from before folders")
        Edits.newDocFolder(&d, name: " Plans ", me: 2, id: 701, ts: 50)
        Edits.newDocFolder(&d, name: "money", me: 1, id: 702, ts: 51)
        Edits.newDocFolder(&d, name: "", me: 1, id: 703, ts: 52)
        // every field the Mac's DocFolder has
        XCTAssertEqual(folders(d)[0], ["id": 701, "name": "Plans", "by": 2, "created": 50])
        var v = WorkspaceView(d)
        XCTAssertEqual(v.docFoldersInOrder.map(\.id), [702, 701, 703], "by name, ignoring case; an unnamed one as Untitled")
        XCTAssertTrue(v.docFolder(703)!.isUntitled)
        XCTAssertTrue(Edits.renameDocFolder(&d, folder: 702, to: " Budget "))
        XCTAssertFalse(Edits.renameDocFolder(&d, folder: 702, to: "Budget"), "no change")
        XCTAssertFalse(Edits.renameDocFolder(&d, folder: 702, to: "  "), "nothing typed keeps the name")
        XCTAssertFalse(Edits.renameDocFolder(&d, folder: 999, to: "X"))
        v = WorkspaceView(d)
        XCTAssertEqual(v.docFolder(702)?.name, "Budget")
    }

    /// Docs put in order by hand (the Mac's drag, the iPhone's Reorder):
    /// the moved one goes between its neighbours and the rest are held
    /// where they were, so a later change doesn't move one to the top.
    func testDocsArePutInOrderByHand() {
        var d = SampleWorkspace.make()
        Edits.addDoc(&d, title: "Budget", space: nil, me: 1, id: 403, ts: 10)
        for (id, ts) in [(401, 1000), (402, 1001), (403, 1002)] as [(UInt64, Int64)] {
            d.updateItem(at: "docs", id: id) { $0["updated"] = .int(ts) }
        }
        var v = WorkspaceView(d)
        XCTAssertEqual(v.inSideOrder(v.docs).map(\.id), [403, 402, 401], "newest first while none was moved")
        // 401 to the top
        XCTAssertTrue(Edits.placeDoc(&d, order: [401, 403, 402], moved: 401, editable: { _ in true }))
        XCTAssertEqual(doc(d, 401)["rank"]?.double, -1003)
        XCTAssertEqual(doc(d, 403)["rank"]?.double, -1002, "held where it was")
        v = WorkspaceView(d)
        XCTAssertEqual(v.inSideOrder(v.docs).map(\.id), [401, 403, 402])
        // 403 between 402 and nothing: last
        Edits.placeDoc(&d, order: [401, 402, 403], moved: 403, editable: { _ in true })
        d.updateItem(at: "docs", id: 403) { $0["updated"] = .int(9999) }
        v = WorkspaceView(d)
        XCTAssertEqual(v.inSideOrder(v.docs).map(\.id), [401, 402, 403], "a change no longer moves it")
        // one I may only view is left as it is
        var e = SampleWorkspace.make()
        XCTAssertFalse(Edits.placeDoc(&e, order: [402, 401], moved: 402, editable: { $0 != 402 }))
        Edits.placeDoc(&e, order: [402, 401], moved: 401, editable: { $0 != 402 })
        XCTAssertNil(doc(e, 402)["rank"])
        XCTAssertNotNil(doc(e, 401)["rank"])
    }

    /// Folders are listed by name until put in order by hand; the first
    /// time they are all numbered, after that only the moved one changes,
    /// and a folder made later comes after the ranked ones.
    func testFoldersArePutInOrderByHand() {
        var d = SampleWorkspace.make()
        Edits.newDocFolder(&d, name: "Alpha", me: 1, id: 701, ts: 50)
        Edits.newDocFolder(&d, name: "Beta", me: 1, id: 702, ts: 51)
        Edits.newDocFolder(&d, name: "Gamma", me: 1, id: 703, ts: 52)
        XCTAssertTrue(Edits.placeDocFolder(&d, order: [703, 701, 702], moved: 703))
        XCTAssertEqual(folders(d).map { $0["rank"]?.double }, [1, 2, 0])
        var v = WorkspaceView(d)
        XCTAssertEqual(v.docFoldersInOrder.map(\.id), [703, 701, 702])
        Edits.placeDocFolder(&d, order: [703, 702, 701], moved: 701)
        XCTAssertEqual(folders(d)[0]["rank"]?.double, 3, "after Beta")
        XCTAssertEqual(folders(d)[1]["rank"]?.double, 2, "the others stay")
        Edits.newDocFolder(&d, name: "Delta", me: 1, id: 704, ts: 53)
        v = WorkspaceView(d)
        XCTAssertEqual(v.docFoldersInOrder.map(\.id), [703, 702, 701, 704], "a new one after the ranked")
        // moving it numbers them all again, in the order shown
        Edits.placeDocFolder(&d, order: [703, 704, 702, 701], moved: 704)
        v = WorkspaceView(d)
        XCTAssertEqual(v.docFoldersInOrder.map(\.id), [703, 704, 702, 701])
    }

    func testTopLevelDocsAreFiledAndTakenOut() {
        var d = SampleWorkspace.make()
        Edits.newDocFolder(&d, name: "Plans", me: 1, id: 701, ts: 50)
        XCTAssertTrue(Edits.fileDoc(&d, doc: 401, folder: 701))
        XCTAssertFalse(Edits.fileDoc(&d, doc: 401, folder: 701), "already there")
        XCTAssertEqual(doc(d, 401)["folder"], 701)
        var v = WorkspaceView(d)
        XCTAssertEqual(v.folder(of: v.docs.first { $0.id == 401 }!), 701)
        XCTAssertNil(v.folder(of: v.docs.first { $0.id == 402 }!))
        // out of the folder is written as 0, never left out again
        XCTAssertTrue(Edits.fileDoc(&d, doc: 401, folder: nil))
        XCTAssertEqual(doc(d, 401)["folder"], 0)
        v = WorkspaceView(d)
        XCTAssertNil(v.docs.first { $0.id == 401 }!.folder)
        XCTAssertFalse(Edits.fileDoc(&d, doc: 401, folder: nil))
        // a sub page goes with its page
        XCTAssertTrue(Edits.addPage(&d, parent: 401, me: 1, id: 801, ts: 60))
        XCTAssertFalse(Edits.fileDoc(&d, doc: 801, folder: 701))
        XCTAssertNil(doc(d, 801)["folder"])
        // a new doc made in a folder
        Edits.addDoc(&d, inFolder: 701, space: 100, me: 1, id: 802, ts: 70)
        XCTAssertEqual(doc(d, 802)["folder"], 701)
        XCTAssertEqual(doc(d, 802)["title"], "Untitled")
    }

    func testDeletingAFolderLeavesItsDocsAndRestoringPutsThemBack() {
        var d = SampleWorkspace.make()
        Edits.newDocFolder(&d, name: "Plans", me: 1, id: 701, ts: 50)
        Edits.fileDoc(&d, doc: 401, folder: 701)
        let item = Edits.deleteDocFolder(&d, folder: 701, trashId: 900, ts: 99)!
        XCTAssertEqual(item.kind, "Doc folder", "the Mac's Trash kind, so the Mac restores it too")
        XCTAssertEqual(item.title, "Plans")
        XCTAssertTrue(folders(d).isEmpty)
        XCTAssertNil(Edits.deleteDocFolder(&d, folder: 701, trashId: 901, ts: 99))
        var v = WorkspaceView(d)
        XCTAssertEqual(doc(d, 401)["folder"], 701, "the doc still says it is the folder's")
        XCTAssertNil(v.folder(of: v.docs.first { $0.id == 401 }!), "but is in no folder while it is gone")
        XCTAssertEqual(Edits.restore(&d, item, me: 1, ts: 120), .restored)
        XCTAssertEqual(Edits.restore(&d, item, me: 1, ts: 121), .restored)
        XCTAssertEqual(folders(d), [["id": 701, "name": "Plans", "by": 1, "created": 50]], "back once, as it was")
        v = WorkspaceView(d)
        XCTAssertEqual(v.folder(of: v.docs.first { $0.id == 401 }!), 701)
    }

    /// The Mac's own test (doc_folders_and_where_docs_are_filed_are_the_teams
    /// in crates/wb-sync): folders and where a doc is filed reach the other
    /// copy, and an older copy that knows neither takes nothing away.
    func testFoldersAndFilingAreTheTeams() {
        let base: JSON = ["workspace": "W", "spaces": [], "tasks": [], "members": [], "me": 1, "next_id": 1, "favorites": [], "channels": [],
                          "docs": [["id": 401, "space": nil, "owner": 1, "private": false, "archived": false, "meeting_note": false, "parent": nil,
                                    "title": "Plan", "body": "text", "created": 1, "updated": 1]],
                          "extra": ["doc_folders": []]]
        var ma = SyncMeta()
        var a = base
        Sync.stamp(a, &ma, now: 10)
        a.set("extra.sync", ma.json)
        // an older app's copy as it read the workspace then: no folders, no folder on the doc
        var old = a
        old["extra"] = ["sync": ma.json]
        Edits.newDocFolder(&a, name: "Meeting notes", me: 1, id: 8, ts: 20)
        Edits.fileDoc(&a, doc: 401, folder: 8)
        Sync.stamp(a, &ma, now: 20)
        a.set("extra.sync", ma.json)
        var b = base
        b["docs"] = []
        b.set("extra.sync", SyncMeta().json)
        Sync.merge(&b, [Sync.outgoing(a)])
        XCTAssertEqual(b.at("extra.doc_folders")?[0]?["name"], "Meeting notes")
        XCTAssertEqual(b["docs"]?[0]?["folder"], 8)
        // the older app's copy, merged later, keeps both
        var mo = SyncMeta(of: old)
        old["docs"] = [["id": 401, "space": nil, "owner": 1, "private": false, "archived": false, "meeting_note": false, "parent": nil,
                        "title": "Plan", "body": "edited in an older app", "created": 1, "updated": 30]]
        Sync.stamp(old, &mo, now: 30)
        old.set("extra.sync", mo.json)
        Sync.merge(&b, [old])
        XCTAssertEqual(b["docs"]?[0]?["body"], "edited in an older app")
        XCTAssertEqual(b["docs"]?[0]?["folder"], 8, "still filed")
        XCTAssertEqual(b.at("extra.doc_folders")?.array?.count, 1)
        // taken out of the folder (written as 0), it is out there too
        Edits.fileDoc(&a, doc: 401, folder: nil)
        Sync.stamp(a, &ma, now: 40)
        a.set("extra.sync", ma.json)
        Sync.merge(&b, [Sync.outgoing(a)])
        XCTAssertEqual(b["docs"]?[0]?["folder"], 0)
        // the folder deleted here goes there too
        _ = Edits.deleteDocFolder(&a, folder: 8, trashId: 9, ts: 50)
        Sync.stamp(a, &ma, now: 50)
        a.set("extra.sync", ma.json)
        Sync.merge(&b, [Sync.outgoing(a)])
        XCTAssertEqual(b.at("extra.doc_folders")?.array?.count, 0)
    }
}
