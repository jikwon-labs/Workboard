import XCTest
@testable import WorkboardKit
import WorkboardFakeServer

/// Spaces shared with chosen people (Share & permissions): each person's
/// level as wb_sync::space_level works it out, the edits the team server
/// puts back (server/src/spaces.rs) turned down here first, and the sharing
/// written the way the Mac app writes it.
final class SpaceSharingTests: XCTestCase {
    // MARK: levels (wb_sync tests: spaces_shared_with_chosen_people_are_hidden_from_everyone_else)

    func testLevelsFollowTheSpacesSharing() {
        func shared(_ people: JSON, everyone: Bool) -> JSON {
            ["id": 70, "name": "Plans", "folders": [["id": 73, "name": "F", "lists": [["id": 74, "name": "In folder"]]]], "lists": [["id": 71, "name": "L"]],
             "sharing": ["everyone": .bool(everyone), "people": people]]
        }
        let people: JSON = [["member": 2, "level": "view"], ["member": 3, "level": "comment"], ["member": 4, "level": "edit"], ["member": 5, "level": "full"], ["member": 6, "level": "someday"]]
        let s = shared(people, everyone: false)
        XCTAssertTrue(SpaceAccess.chosenOnly(s))
        let lv = { (m: UInt64, manages: Bool) in SpaceAccess.level(space: s, member: m, manages: manages) }
        XCTAssertEqual(lv(2, false), .view)
        XCTAssertEqual(lv(3, false), .comment)
        XCTAssertEqual(lv(4, false), .edit)
        XCTAssertEqual(lv(5, false), .full)
        XCTAssertEqual(lv(6, false), .view, "an unknown level gives the least")
        XCTAssertNil(lv(7, false))
        XCTAssertEqual(lv(7, true), .full, "owners and admins see every shared space")
        // back to everyone (the people stay for next time), and spaces from before sharing
        let open = shared(people, everyone: true)
        XCTAssertFalse(SpaceAccess.chosenOnly(open))
        XCTAssertEqual(SpaceAccess.level(space: open, member: 7, manages: false), .full)
        XCTAssertEqual(SpaceAccess.level(space: ["id": 1, "name": "Old"], member: 7, manages: false), .full)
        // sharing without "everyone" is chosen people only, as serde reads it
        XCTAssertTrue(SpaceAccess.chosenOnly(["id": 1, "sharing": ["people": []]]))
        XCTAssertFalse(SpaceAccess.chosenOnly(["id": 1, "sharing": nil]))
        // a Personal space stays its owner's, even for admins
        let personal: JSON = ["id": 1, "private_owner": 2]
        XCTAssertNil(SpaceAccess.level(space: personal, member: 1, manages: true))
        XCTAssertEqual(SpaceAccess.level(space: personal, member: 2, manages: false), .full)
        XCTAssertEqual(SpaceLevel.shown.map(\.word), ["full", "edit", "comment", "view"])
        XCTAssertLessThan(SpaceLevel.comment, SpaceLevel.edit)
    }

    func testTheViewGivesEachListTaskAndDocItsSpacesLevel() {
        let d = SharingFixture.make()
        let v = WorkspaceView(d)
        let alex = SpaceRights(enforced: true, me: 2, manages: false)
        XCTAssertEqual(v.level(ofSpace: 100, alex), .view)
        XCTAssertEqual(v.level(ofList: 111, alex), .view, "a list in a folder")
        XCTAssertEqual(v.level(ofList: 120, alex), .view)
        XCTAssertEqual(v.level(ofList: 501, alex), .full, "a space for everyone")
        XCTAssertEqual(v.level(ofDoc: 404, alex), .view, "a sub page goes by its top page's space")
        XCTAssertEqual(v.level(ofSpace: 999, alex), .full, "a space this copy doesn't have")
        XCTAssertEqual(v.level(ofSpace: 100, SpaceRights(enforced: false, me: 2, manages: false)), .full, "nothing is enforced without sign-in")
        XCTAssertEqual(v.level(ofSpace: 100, SpaceRights(enforced: true, me: 1, manages: true)), .full)
        XCTAssertEqual(v.level(ofSpace: 100, SpaceRights(enforced: true, me: 3, manages: false)), .comment)
        XCTAssertEqual(v.level(ofSpace: 100, SpaceRights(enforced: true, me: 6, manages: false)), .view, "left out: the least, as the Mac's space_level")
        // archived spaces keep their sharing (the Mac finds a list's space among all of them)
        var a = d
        Edits.setSpaceArchived(&a, space: 100, true)
        XCTAssertEqual(WorkspaceView(a).level(ofList: 120, alex), .view)
        // what someone made they may delete
        XCTAssertTrue(v.madeByMe(task: 210, me: 2))
        XCTAssertTrue(v.madeByMe(task: 211, me: 2), "a subtask of theirs")
        XCTAssertFalse(v.madeByMe(task: 201, me: 2))
        XCTAssertTrue(v.mayDelete(doc: 404, alex), "a sub page of their doc")
        XCTAssertFalse(v.mayDelete(doc: 401, alex))
        XCTAssertTrue(v.mayDelete(doc: 401, SpaceRights(enforced: true, me: 4, manages: false)), "Edit may delete")
        XCTAssertEqual(v.spaces.first { $0.id == 100 }?.sharing?.level(of: 3), .comment)
        XCTAssertNil(v.spaces.first { $0.id == 500 }?.sharing, "never shared")
    }

    // MARK: edits the team server puts back

    /// One edit by one person, and whether the team server turns it down
    /// (`PutBack::refused` from server/src/spaces.rs `guard`, checked with
    /// these same copies against the Rust code).
    struct GuardCase {
        let name: String
        let member: UInt64
        var manages = false
        let refused: Bool
        /// Done to the team's copy first (this person deleted something).
        var before: ((inout JSON) -> Void)?
        /// Ids coming back from Trash.
        var restoring: Set<UInt64> = []
        let edit: (inout JSON, UInt64) -> Void
    }

    static let ts: Int64 = 1_900_000_000

    static var cases: [GuardCase] {
        let ts = Self.ts
        let alexsTasks = { (d: JSON) in (d["tasks"]?.array ?? []).filter { [210, 211].contains($0["id"]?.uint ?? 0) } }
        let alexsItem = TrashItem(id: 1, kind: "Task", title: "", deleted: 0, payload: JSON.array(alexsTasks(SharingFixture.make())).serialized())
        func comment(_ d: inout JSON, task: UInt64, author: UInt64, _ change: (inout JSON?) -> Void) {
            d.updateItem(at: "tasks", id: task) { t in
                var acts = t["activity"]?.array ?? []
                guard let i = acts.firstIndex(where: { $0["comment"]?.bool == true && $0["author"]?.uint == author }) else { return }
                var a: JSON? = acts[i]
                change(&a)
                if let a { acts[i] = a } else { acts.remove(at: i) }
                t["activity"] = .array(acts)
            }
        }
        return [
            // View (Alex, 2)
            GuardCase(name: "view rename task", member: 2, refused: true) { d, me in Edits.rename(&d, task: 201, to: "New", me: me, ts: ts) },
            GuardCase(name: "view comment", member: 2, refused: true) { d, me in Edits.addComment(&d, task: 201, text: "hi", me: me, ts: ts) },
            GuardCase(name: "view status", member: 2, refused: true) { d, me in Edits.setStatus(&d, task: 202, to: "complete", me: me, ts: ts) },
            GuardCase(name: "view new task", member: 2, refused: true) { d, me in Edits.addTask(&d, list: 120, name: "Mine", assignees: [], me: me, id: 9001, ts: ts) },
            GuardCase(name: "view new subtask", member: 2, refused: true) { d, me in Edits.addTask(&d, list: 120, name: "Under mine", assignees: [], parent: 210, me: me, id: 9002, ts: ts) },
            GuardCase(name: "view delete someone's task", member: 2, refused: true) { d, _ in Edits.deleteTask(&d, task: 201) },
            GuardCase(name: "view delete own task", member: 2, refused: false) { d, _ in Edits.deleteTask(&d, task: 210) },
            GuardCase(name: "view delete own subtask", member: 2, refused: false) { d, _ in Edits.deleteTask(&d, task: 211) },
            GuardCase(name: "view delete own doc", member: 2, refused: false) { d, _ in Edits.deleteDoc(&d, doc: 403) },
            GuardCase(name: "view delete someone's doc", member: 2, refused: true) { d, _ in Edits.deleteDoc(&d, doc: 401) },
            GuardCase(name: "view edit doc", member: 2, refused: true) { d, _ in Edits.setDocBody(&d, doc: 401, to: "Changed", ts: ts) },
            GuardCase(name: "view edit own doc", member: 2, refused: true) { d, _ in Edits.setDocBody(&d, doc: 403, to: "Changed", ts: ts) },
            GuardCase(name: "view new doc", member: 2, refused: true) { d, me in Edits.addDoc(&d, title: "Mine", space: 100, me: me, id: 9003, ts: ts) },
            GuardCase(name: "view rename space", member: 2, refused: true) { d, _ in Edits.renameSpace(&d, space: 100, to: "Mine") },
            GuardCase(name: "view new list", member: 2, refused: true) { d, _ in Edits.createList(&d, space: 100, folder: nil, name: "Mine", id: 9004) },
            GuardCase(name: "view rename list", member: 2, refused: true) { d, _ in Edits.renameList(&d, list: 120, to: "Mine") },
            GuardCase(name: "view sharing", member: 2, refused: true) { d, _ in Edits.setSharing(&d, space: 100, to: SpaceSharing(everyone: true)) },
            GuardCase(name: "view folder open", member: 2, refused: false) { d, _ in
                d.updateItem(at: "spaces", id: 100) { s in s["folders"] = .array((s["folders"]?.array ?? []).map { var f = $0; f["expanded"] = false; return f }) }
            },
            GuardCase(name: "view task in open space", member: 2, refused: false) { d, me in Edits.rename(&d, task: 502, to: "New", me: me, ts: ts) },
            GuardCase(name: "view new task in open space", member: 2, refused: false) { d, me in Edits.addTask(&d, list: 501, name: "Mine", assignees: [], me: me, id: 9005, ts: ts) },
            GuardCase(name: "view own personal space", member: 2, refused: false) { d, _ in Edits.renameSpace(&d, space: 700, to: "Me") },
            GuardCase(name: "view move task in", member: 2, refused: true) { d, me in Edits.moveTasks(&d, ids: [502], to: 120, me: me, ts: ts) },
            GuardCase(name: "view move task out", member: 2, refused: true) { d, me in Edits.moveTasks(&d, ids: [201], to: 501, me: me, ts: ts) },
            GuardCase(name: "view move own task out", member: 2, refused: true) { d, me in Edits.moveTasks(&d, ids: [210], to: 501, me: me, ts: ts) },
            GuardCase(name: "view dashboard", member: 2, refused: true) { d, _ in Edits.renameDashboard(&d, dashboard: 600, to: "Mine") },
            GuardCase(name: "view form", member: 2, refused: true) { d, _ in Edits.updateForm(&d, form: 610, name: "Mine") },
            GuardCase(name: "view restore own task", member: 2, refused: false, before: { d in Edits.deleteTask(&d, task: 210) }, restoring: [210, 211]) { d, me in
                _ = Edits.restore(&d, alexsItem, me: me, ts: ts)
            },
            GuardCase(name: "view restore not from trash", member: 2, refused: true, before: { d in Edits.deleteTask(&d, task: 210) }) { d, me in
                _ = Edits.restore(&d, alexsItem, me: me, ts: ts)
            },
            // Comment (Sam, 3)
            GuardCase(name: "comment comment", member: 3, refused: false) { d, me in Edits.addComment(&d, task: 201, text: "Looks good", me: me, ts: ts) },
            GuardCase(name: "comment reply", member: 3, refused: false) { d, me in Edits.addComment(&d, task: 212, text: "Thanks @Alex", me: me, ts: ts) },
            GuardCase(name: "comment rename task", member: 3, refused: true) { d, me in Edits.rename(&d, task: 201, to: "New", me: me, ts: ts) },
            GuardCase(name: "comment priority", member: 3, refused: true) { d, me in Edits.setPriority(&d, task: 201, to: 1, me: me, ts: ts) },
            GuardCase(name: "comment edit own comment", member: 3, refused: false) { d, _ in comment(&d, task: 212, author: 3) { $0?["text"] = "Edited" } },
            GuardCase(name: "comment delete own comment", member: 3, refused: false) { d, _ in comment(&d, task: 212, author: 3) { $0 = nil } },
            GuardCase(name: "comment edit someone's comment", member: 3, refused: true) { d, _ in comment(&d, task: 212, author: 2) { $0?["text"] = "Edited" } },
            GuardCase(name: "comment delete someone's comment", member: 3, refused: true) { d, _ in comment(&d, task: 212, author: 2) { $0 = nil } },
            GuardCase(name: "comment delete own task", member: 3, refused: false) { d, _ in Edits.deleteTask(&d, task: 212) },
            GuardCase(name: "comment new task", member: 3, refused: true) { d, me in Edits.addTask(&d, list: 112, name: "Mine", assignees: [], me: me, id: 9006, ts: ts) },
            // comments on a doc's text (DocComments.swift): their own only, and no reactions
            GuardCase(name: "comment doc comment", member: 3, refused: false) { d, me in
                Edits.addDocComment(&d, doc: 401, id: 9020, me: me, quote: "Goals", at: 0, text: "Which ones?", ts: ts)
            },
            GuardCase(name: "comment doc reply", member: 3, refused: false,
                      before: { d in Edits.addDocComment(&d, doc: 401, id: 9021, me: 1, quote: "Goals", at: 0, text: "Read this", ts: ts) }) { d, me in
                Edits.replyToDocComment(&d, doc: 401, comment: 9021, id: 9022, me: me, text: "Done", ts: ts)
            },
            GuardCase(name: "comment delete own doc comment", member: 3, refused: false,
                      before: { d in Edits.addDocComment(&d, doc: 401, id: 9023, me: 3, quote: "Goals", at: 0, text: "Mine", ts: ts) }) { d, me in
                Edits.deleteDocComment(&d, doc: 401, comment: 9023, me: me)
            },
            GuardCase(name: "comment delete someone's doc comment", member: 3, refused: true,
                      before: { d in Edits.addDocComment(&d, doc: 401, id: 9024, me: 1, quote: "Goals", at: 0, text: "Theirs", ts: ts) }) { d, _ in
                Edits.deleteDocComment(&d, doc: 401, comment: 9024, me: 1)
            },
            GuardCase(name: "comment doc reaction", member: 3, refused: true) { d, me in Edits.toggleDocReaction(&d, doc: 401, emoji: "\u{1F44D}", me: me) },
            GuardCase(name: "view doc comment", member: 2, refused: true) { d, me in
                Edits.addDocComment(&d, doc: 401, id: 9025, me: me, quote: "Goals", at: 0, text: "Which ones?", ts: ts)
            },
            // Edit (Kim, 4)
            GuardCase(name: "edit rename task", member: 4, refused: false) { d, me in Edits.rename(&d, task: 201, to: "New", me: me, ts: ts) },
            GuardCase(name: "edit new task", member: 4, refused: false) { d, me in Edits.addTask(&d, list: 120, name: "Mine", assignees: [], me: me, id: 9007, ts: ts) },
            GuardCase(name: "edit delete task", member: 4, refused: false) { d, _ in Edits.deleteTask(&d, task: 201) },
            GuardCase(name: "edit new list", member: 4, refused: false) { d, _ in Edits.createList(&d, space: 100, folder: 110, name: "Mine", id: 9008) },
            GuardCase(name: "edit rename list", member: 4, refused: false) { d, _ in Edits.renameList(&d, list: 120, to: "Mine") },
            GuardCase(name: "edit new doc", member: 4, refused: false) { d, me in Edits.addDoc(&d, title: "Mine", space: 100, me: me, id: 9009, ts: ts) },
            GuardCase(name: "edit rename space", member: 4, refused: true) { d, _ in Edits.renameSpace(&d, space: 100, to: "Mine") },
            GuardCase(name: "edit colour", member: 4, refused: true) { d, _ in Edits.setSpaceColor(&d, space: 100, to: [1, 2, 3]) },
            GuardCase(name: "edit archive space", member: 4, refused: true) { d, _ in Edits.setSpaceArchived(&d, space: 100, true) },
            GuardCase(name: "edit statuses", member: 4, refused: true) { d, _ in Edits.renameStatus(&d, space: 100, index: 2, to: "checking", ts: ts) },
            GuardCase(name: "edit sharing", member: 4, refused: true) { d, _ in
                var s = SharingFixture.sharing
                s.set(4, to: .full)
                Edits.setSharing(&d, space: 100, to: s)
            },
            // Full (Lee, 5), an owner (Jamie, 1), someone left out (6)
            GuardCase(name: "full rename space", member: 5, refused: false) { d, _ in Edits.renameSpace(&d, space: 100, to: "Mine") },
            GuardCase(name: "full sharing", member: 5, refused: false) { d, _ in Edits.setSharing(&d, space: 100, to: SpaceSharing(everyone: true)) },
            GuardCase(name: "owner sharing", member: 1, manages: true, refused: false) { d, _ in Edits.setSharing(&d, space: 100, to: SpaceSharing(everyone: true)) },
            GuardCase(name: "left out edit", member: 6, refused: true) { d, me in Edits.rename(&d, task: 201, to: "New", me: me, ts: ts) },
            // into Alex's Personal space (700): the team's things stay out
            // (keep_visible; server test only_owners_and_admins_move_the_teams_work_into_a_personal_space)
            GuardCase(name: "personal team task in", member: 2, refused: true) { d, me in Edits.moveTasks(&d, ids: [502], to: 701, me: me, ts: ts) },
            GuardCase(name: "personal team list in", member: 2, refused: true) { d, _ in
                guard let l = d.at("spaces")?.array?.first(where: { $0["id"]?.uint == 500 })?["lists"]?[0] else { return }
                d.updateItem(at: "spaces", id: 500) { $0["lists"] = [] }
                d.updateItem(at: "spaces", id: 700) { $0["lists"] = .array(($0["lists"]?.array ?? []) + [l]) }
            },
            GuardCase(name: "personal someone's doc in", member: 2, refused: true,
                      before: { d in d.updateItem(at: "docs", id: 401) { $0["space"] = 500 } }) { d, _ in Edits.moveDocToSpace(&d, doc: 401, space: 700, ts: ts) },
            GuardCase(name: "personal own doc in", member: 2, refused: false,
                      before: { d in d.updateItem(at: "docs", id: 403) { $0["space"] = 500 } }) { d, _ in Edits.moveDocToSpace(&d, doc: 403, space: 700, ts: ts) },
            GuardCase(name: "personal own task out", member: 2, refused: false) { d, me in Edits.moveTasks(&d, ids: [702], to: 501, me: me, ts: ts) },
            GuardCase(name: "personal new task", member: 2, refused: false) { d, me in Edits.addTask(&d, list: 701, name: "Mine", assignees: [], me: me, id: 9010, ts: ts) },
            GuardCase(name: "personal admin task in", member: 2, manages: true, refused: false) { d, me in Edits.moveTasks(&d, ids: [502], to: 701, me: me, ts: ts) },
        ]
    }

    /// The team's copy before and this person's after the edit, stamped as
    /// SyncClient.edit stamps them.
    static func copies(_ c: GuardCase) -> (team: JSON, theirs: JSON) {
        var team = SharingFixture.make()
        var meta = SyncMeta()
        Sync.stamp(team, &meta, now: 1_000_000)
        Sync.patchShared(&team, old: SyncMeta(), new: meta)
        if let before = c.before {
            before(&team)
            let old = meta
            Sync.stamp(team, &meta, now: 1_500_000)
            Sync.patchShared(&team, old: old, new: meta)
        }
        var theirs = team
        c.edit(&theirs, c.member)
        Sync.fillActivityIds(&theirs)
        let old = meta
        Sync.stamp(theirs, &meta, now: 2_000_000)
        Sync.patchShared(&theirs, old: old, new: meta)
        return (team, theirs)
    }

    func testEditsTheTeamServerWouldPutBackAreTurnedDown() {
        for c in Self.cases {
            let (team, theirs) = Self.copies(c)
            XCTAssertNotEqual(team, theirs, "\(c.name): the edit changes something")
            let why = SpaceGuard(me: c.member, manages: c.manages, restoring: c.restoring).refusal(old: team, new: theirs)
            XCTAssertEqual(why != nil, c.refused, "\(c.name): \(why ?? "allowed")")
        }
    }

    func testTheReasonSaysWhatTheLevelAllows() {
        let reason = { (name: String) -> String? in
            let c = Self.cases.first { $0.name == name }!
            let (team, theirs) = Self.copies(c)
            return SpaceGuard(me: c.member, manages: c.manages).refusal(old: team, new: theirs)
        }
        XCTAssertEqual(reason("view rename task"), "You can only view this space.")
        XCTAssertEqual(reason("comment rename task"), "You can only view and comment in this space.")
        XCTAssertEqual(reason("edit rename space"), "Only people with Full access can change the space itself.")
        XCTAssertEqual(reason("left out edit"), SpaceAccess.viewOnly)
        XCTAssertEqual(reason("personal team task in"), SpaceAccess.personalOnly)
    }

    /// Move to... and Move to Space offer only what the server keeps: no
    /// Personal space for the team's things of a plain member, but for
    /// what is in it already and their own doc; owners and admins, and
    /// workspaces where nothing is enforced, get it all.
    func testMovesOfferAPersonalSpaceOnlyWhereTheServerKeepsThem() {
        let v = WorkspaceView(SharingFixture.make())
        let alex = SpaceRights(enforced: true, me: 2, manages: false)
        let ids = { (s: [SpaceView]) in s.map(\.id) }
        XCTAssertEqual(ids(v.moveSpaces(fromList: 501, alex)), [500], "not Product (View), not Personal")
        XCTAssertEqual(ids(v.moveSpaces(fromList: 701, alex)), [500, 700], "out of Personal, or within it")
        XCTAssertEqual(ids(v.moveSpaces(fromList: 0, alex)), [500], "a form without a List")
        XCTAssertEqual(ids(v.moveSpaces(fromList: 501, SpaceRights(enforced: true, me: 2, manages: true))), [100, 500, 700])
        XCTAssertEqual(ids(v.moveSpaces(fromList: 501, SpaceRights(enforced: false, me: 2, manages: false))), [100, 500, 700])
        // docs: their own goes in, with its pages; someone else's doesn't
        XCTAssertEqual(ids(v.moveSpaces(forDoc: 404, alex)), [500, 700], "a page of Alex's doc")
        XCTAssertEqual(ids(v.moveSpaces(forDoc: 401, alex)), [500])
    }

    // MARK: Share & permissions

    func testSharingIsWrittenAsTheMacWritesIt() {
        var d = SampleWorkspace.make()
        // a space for everyone saved as it is stays without sharing
        XCTAssertTrue(Edits.setSharing(&d, space: 100, to: SpaceSharing()))
        XCTAssertNil(d["spaces"]![0]!["sharing"])
        var s = SpaceSharing()
        s.chooseChosen(me: 2, manages: false)
        XCTAssertEqual(s.people, [SpaceGrant(member: 2, level: .full)], "whoever closes it keeps it")
        s.add(3)
        s.add(3)
        s.set(3, to: .comment)
        Edits.setSharing(&d, space: 100, to: s)
        XCTAssertEqual(d["spaces"]![0]!["sharing"], ["everyone": false, "people": [["member": 2, "level": "full"], ["member": 3, "level": "comment"]]])
        XCTAssertEqual(WorkspaceView(d).spaces[0].sharing, s)
        // back to everyone: the people stay for next time, and sharing stays written
        s.everyone = true
        Edits.setSharing(&d, space: 100, to: s)
        XCTAssertEqual(d["spaces"]![0]!["sharing"]?["everyone"], true)
        XCTAssertEqual(d["spaces"]![0]!["sharing"]?["people"]?.array?.count, 2)
        // an owner or admin closing a space doesn't need to be on the list
        var a = SpaceSharing()
        a.chooseChosen(me: 1, manages: true)
        XCTAssertTrue(a.people.isEmpty)
        // a level from a newer app survives a save here
        let newer = SpaceSharing(["everyone": false, "people": [["member": 3, "level": "someday"]]])!
        XCTAssertEqual(newer.people[0].level, .view)
        XCTAssertEqual(newer.json["people"]?[0]?["level"], "someday")
        a.remove(5)
        s.remove(3)
        XCTAssertEqual(s.people.map(\.member), [2])
    }
}

/// Product (100) shared with chosen people: Alex (2) View, Sam (3)
/// Comment, Kim (4) Edit, Lee (5) Full; Pat (6) is left out. Open (500) is
/// everyone's; Personal (700) is Alex's. In Product: Alex's task 210 with
/// Jamie's subtask 211, Sam's task 212 with a comment of Sam's and one of
/// Alex's, Alex's doc 403 with Jamie's sub page 404, a dashboard and a form.
enum SharingFixture {
    static let sharing = SpaceSharing(everyone: false, people: [
        SpaceGrant(member: 2, level: .view), SpaceGrant(member: 3, level: .comment),
        SpaceGrant(member: 4, level: .edit), SpaceGrant(member: 5, level: .full),
    ])

    static func make() -> JSON {
        var d = SampleWorkspace.make(now: Date(timeIntervalSince1970: 1_800_000_000))
        func task(_ id: Int64, _ list: Int64, _ name: String, by author: Int64, parent: Int64? = nil, comments: [(Int64, String)] = []) -> JSON {
            var acts: [JSON] = [["ts": 1_700_000_000, "author": .int(author), "text": "created this task", "comment": false, "post": false]]
            for (n, (who, text)) in comments.enumerated() {
                acts.append(["ts": .int(1_700_000_100 + Int64(n)), "author": .int(who), "text": .string(text), "comment": true, "post": false])
            }
            return [
                "id": .int(id), "list_id": .int(list), "parent": parent.map { .int($0) } ?? .null, "name": .string(name), "description": "",
                "status": "to do", "priority": 0, "assignees": [], "start": nil, "due": nil, "tags": [], "checklist": [],
                "activity": .array(acts), "time_entries": [], "timer_started": nil, "estimate_min": nil,
                "created": 1_700_000_000, "updated": 1_700_000_000, "order": .int(id), "custom": [:], "recur": nil, "archived": false,
            ]
        }
        func member(_ id: Int64, _ name: String) -> JSON {
            ["id": .int(id), "name": .string(name), "color": [100, 100, 100], "email": "", "role": "Member", "invited": false, "status_text": ""]
        }
        func list(_ id: Int64, _ name: String) -> JSON {
            ["id": .int(id), "name": .string(name), "color": nil, "start": nil, "end": nil, "priority": 0, "owner": nil, "description": "", "archived": false]
        }
        let statuses = d["spaces"]![0]!["statuses"]!
        d.updateItem(at: "spaces", id: 100) { $0["sharing"] = sharing.json }
        d.append(at: "spaces", ["id": 500, "name": "Open", "color": [1, 2, 3], "statuses": statuses, "folders": [], "lists": [list(501, "Ideas")],
                                "expanded": true, "private_owner": nil, "archived": false, "hidden": false, "icon": ""])
        d.append(at: "spaces", ["id": 700, "name": "Personal", "color": [1, 2, 3], "statuses": statuses, "folders": [], "lists": [list(701, "Mine")],
                                "expanded": true, "private_owner": 2, "archived": false, "hidden": false, "icon": ""])
        for m in [member(4, "Kim Cho"), member(5, "Lee Han"), member(6, "Pat Yoo")] { d.append(at: "members", m) }
        for t in [
            task(210, 120, "Alex's idea", by: 2), task(211, 120, "Part of it", by: 1, parent: 210),
            task(212, 112, "Sam's question", by: 3, comments: [(3, "What do you think?"), (2, "Fine by me")]),
            task(502, 501, "Open task", by: 1), task(702, 701, "Alex's own", by: 2),
        ] { d.append(at: "tasks", t) }
        for doc: JSON in [
            ["id": 403, "space": 100, "owner": 2, "private": false, "archived": false, "meeting_note": false, "parent": nil, "title": "Alex's notes", "body": "Notes", "created": 1_700_000_000, "updated": 1_700_000_000],
            ["id": 404, "space": nil, "owner": 1, "private": false, "archived": false, "meeting_note": false, "parent": 403, "title": "More", "body": "More", "created": 1_700_000_000, "updated": 1_700_000_000],
        ] { d.append(at: "docs", doc) }
        d.set("extra.dashboards", [["id": 600, "name": "Board", "space": 100, "owner": 1, "private": false, "cards": []]])
        d.set("extra.forms", [["id": 610, "name": "Bugs", "description": "", "list_id": 120, "fields": []]])
        Sync.fillActivityIds(&d)
        return d
    }
}

/// The client on a team server that signs people in: edits the server
/// would put back don't happen, and the reason shows.
@MainActor
final class SpaceSharingClientTests: FakeServerTestCase {
    override var devicePushDelay: TimeInterval? { 0.05 }

    func signedIn(_ server: FakeServer, _ url: String, member: UInt64) async -> SyncClient {
        let c = device(url)
        await until("sign-in screen") { c.needsSignIn }
        c.signIn(.invite(code: server.invite(member: member), email: nil, newPassword: nil))
        await until("signed in as \(member)") { c.canEdit && c.state.isConnected && c.me == member && c.data != nil }
        return c
    }

    func testAViewerCanReadButNotChangeASharedSpace() async throws {
        let server = FakeServer(snapshot: SharingFixture.make(), requireSignIn: true)
        let url = try await start(server)
        let alex = await signedIn(server, url, member: 2)
        XCTAssertTrue(alex.sharingEnforced)
        XCTAssertEqual(alex.level(ofSpace: 100), .view)
        XCTAssertFalse(alex.canEdit(list: 120))
        XCTAssertFalse(alex.canChange(space: 100))
        XCTAssertTrue(alex.canEdit(list: 501))
        let t201 = alex.view.allTasks.first { $0.id == 201 }!
        let t210 = alex.view.allTasks.first { $0.id == 210 }!
        XCTAssertFalse(alex.canComment(task: t201))
        XCTAssertFalse(alex.canDelete(task: t201))
        XCTAssertTrue(alex.canDelete(task: t210), "made by Alex")
        XCTAssertTrue(alex.canDelete(doc: 403))
        XCTAssertFalse(alex.canDelete(doc: 401))
        XCTAssertEqual(alex.editableSpaces.map(\.id), [500, 700])

        let before = alex.data
        XCTAssertFalse(alex.edit { d, me in Edits.rename(&d, task: 201, to: "Mine", me: me, ts: nowTs()) })
        XCTAssertEqual(alex.notice, SpaceAccess.viewOnly)
        XCTAssertEqual(alex.data, before, "nothing changed")
        XCTAssertTrue(alex.trashTask(210), "their own task goes to their Trash")
        XCTAssertNil(alex.view.allTasks.first { $0.id == 211 }, "with its subtask")
        XCTAssertNotNil(alex.restoreFromTrash(alex.trash[0].id), "and comes back")
        XCTAssertNotNil(alex.view.allTasks.first { $0.id == 211 })
        XCTAssertTrue(alex.edit { d, me in Edits.rename(&d, task: 502, to: "Open to all", me: me, ts: nowTs()) })
        await until("pushed") { server.current.flatMap { WorkspaceView($0).allTasks.first { $0.id == 502 }?.name } == "Open to all" }
        XCTAssertEqual(server.current.flatMap { WorkspaceView($0).allTasks.first { $0.id == 201 }?.name }, "Write the launch post")
    }

    func testACommenterCommentsAndTheOwnerSharesTheSpace() async throws {
        let server = FakeServer(snapshot: SharingFixture.make(), requireSignIn: true)
        let url = try await start(server)
        let sam = await signedIn(server, url, member: 3)
        let t201 = sam.view.allTasks.first { $0.id == 201 }!
        XCTAssertTrue(sam.canComment(task: t201))
        XCTAssertFalse(sam.canEdit(task: t201))
        XCTAssertTrue(sam.edit { d, me in Edits.addComment(&d, task: 201, text: "Looks good", me: me, ts: nowTs()) })
        XCTAssertFalse(sam.edit { d, me in Edits.setPriority(&d, task: 201, to: 1, me: me, ts: nowTs()) })
        XCTAssertEqual(sam.notice, SpaceAccess.commentOnly)

        // the owner opens the space to everyone: Sam may edit as soon as the change comes in
        let jamie = await signedIn(server, url, member: 1)
        XCTAssertEqual(jamie.myRole, .owner)
        XCTAssertTrue(jamie.canChange(space: 100))
        var s = jamie.view.spaces.first { $0.id == 100 }!.sharing!
        s.everyone = true
        XCTAssertTrue(jamie.setSharing(space: 100, to: s))
        await until("Sam hears") { sam.level(ofSpace: 100) == .full }
        XCTAssertTrue(sam.edit { d, me in Edits.setPriority(&d, task: 201, to: 1, me: me, ts: nowTs()) })
    }

    func testWithoutSignInNothingIsEnforced() async throws {
        let server = FakeServer(snapshot: SharingFixture.make())
        let url = try await start(server)
        let alex = client(url, me: 2)
        await until("connected") { alex.state.isConnected && alex.data != nil }
        XCTAssertFalse(alex.sharingEnforced)
        XCTAssertEqual(alex.level(ofSpace: 100), .full)
        XCTAssertTrue(alex.edit { d, me in Edits.rename(&d, task: 201, to: "Mine", me: me, ts: nowTs()) })
    }
}
