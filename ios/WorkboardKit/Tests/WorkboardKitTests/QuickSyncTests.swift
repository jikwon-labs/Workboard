import XCTest
@testable import WorkboardKit

/// The quick ways of fingerprinting, stamping and merging give exactly what
/// the plain ways give.
final class QuickSyncTests: XCTestCase {
    /// Fingerprints as they were taken before: the written text, hashed.
    func oldOwnHash(_ obj: [String: JSON]) -> UInt64 {
        var own: [String: JSON] = [:]
        for (k, v) in obj {
            if Sync.localKeys.contains(k) { continue }
            if let a = v.array, a.isEmpty { continue }
            if Sync.isIdArray(v) {
                let loose = Sync.looseEntries(v)
                if !loose.isEmpty { own[k] = .array(loose) }
                continue
            }
            own[k] = v
        }
        return Sync.fnv(JSON.object(own).serialized().utf8)
    }

    func testFingerprintsAreTheWrittenTextsHash() {
        let values: [JSON] = [
            .null, true, false, 0, -1, .int(Int64.min), .int(Int64.max), .uint(UInt64.max), 1.5, -0.25, 1e300, .double(.infinity),
            "", "a", "quote \" back \\ /", "\n\r\t\u{08}\u{0C}\u{00}\u{01}\u{1F}\u{7F}", "한글", "🎉👍🏽", [], [1, "x", [nil]], [:],
            ["b": 1, "a": ["z": [1, 2], "A": "x"], "é": true, "e": false, "": nil],
        ]
        for v in values {
            XCTAssertEqual(v.fingerprint, Sync.fnv(v.serialized().utf8), "\(v.serialized())")
        }
        for t in oddTexts {
            let v: JSON = ["text": .string(t)]
            XCTAssertEqual(v.fingerprint, Sync.fnv(v.serialized().utf8), t)
        }
    }

    func testItemFingerprintsAreUnchanged() {
        let w = bigWorkspace(tasks: 60, channels: 3, messages: 40)
        var n = 0
        Sync.visit(w) { _, _, obj in
            XCTAssertEqual(Sync.ownHash(obj), self.oldOwnHash(obj))
            n += 1
        }
        XCTAssertGreaterThan(n, 200)
    }

    // MARK: merging

    /// A copy changed the way people change things: a new message, a reply,
    /// a reaction, an edited and a deleted task, a list moved to another
    /// space, a new doc. Stamped at `now`.
    func changed(_ w: JSON, seed: UInt64, now: Int64) -> JSON {
        var r = Rand(s: seed)
        var d = w
        var chs = d["channels"]!.array!
        let c = r.below(chs.count)
        var msgs = chs[c]["messages"]!.array!
        msgs.append(["id": .int(Int64(50_000_000 + seed)), "author": 2, "text": "new from elsewhere", "ts": .int(now / 1000)])
        let m = r.below(msgs.count - 1)
        var replies = msgs[m]["replies"]?.array ?? []
        replies.append(["id": .int(Int64(60_000_000 + seed)), "author": 3, "text": "a reply", "ts": .int(now / 1000)])
        msgs[m]["replies"] = .array(replies)
        let m2 = r.below(msgs.count - 1)
        msgs[m2]["reactions"] = [["emoji": "🎉", "users": [3]]]
        chs[c]["messages"] = .array(msgs)
        d["channels"] = .array(chs)
        var tasks = d["tasks"]!.array!
        let t = r.below(tasks.count)
        tasks[t]["name"] = .string("renamed \(seed)")
        tasks.remove(at: (t + 1) % tasks.count)
        d["tasks"] = .array(tasks)
        var spaces = d["spaces"]!.array!
        // from the space with the most lists to the next one
        let s = spaces.indices.max { (spaces[$0]["lists"]?.array?.count ?? 0) < (spaces[$1]["lists"]?.array?.count ?? 0) }!
        var from = spaces[s]["lists"]!.array!
        let moved = from.removeLast()
        spaces[s]["lists"] = .array(from)
        let t2 = (s + 1) % spaces.count
        var to = spaces[t2]["lists"]!.array!
        to.append(moved)
        spaces[t2]["lists"] = .array(to)
        d["spaces"] = .array(spaces)
        var docs = d["docs"]!.array!
        docs.append(["id": .int(Int64(70_000_000 + seed)), "title": "new doc", "body": "", "parent": nil])
        d["docs"] = .array(docs)
        var meta = SyncMeta(of: d)
        Sync.stamp(d, &meta, now: now)
        d.set("extra.sync", meta.json)
        return d
    }

    /// The copy as a full merge writes it (with nothing else to merge).
    func normal(_ v: JSON) -> JSON {
        let was = Sync.quickMerge
        Sync.quickMerge = false
        defer { Sync.quickMerge = was }
        var v = v
        Sync.merge(&v, [])
        return v
    }

    func merged(_ local: JSON, _ others: [JSON], quick: Bool) -> JSON {
        let was = Sync.quickMerge
        Sync.quickMerge = quick
        defer { Sync.quickMerge = was }
        var l = local
        Sync.merge(&l, others)
        return l
    }

    func assertSameMerge(_ local: JSON, _ others: [JSON], file: StaticString = #filePath, line: UInt = #line) {
        let quick = normal(merged(local, others, quick: true))
        let full = normal(merged(local, others, quick: false))
        XCTAssertEqual(Sync.stripSync(quick).serialized(), Sync.stripSync(full).serialized(), "the copies", file: file, line: line)
        XCTAssertEqual(SyncMeta(of: quick), SyncMeta(of: full), "the bookkeeping", file: file, line: line)
    }

    func testAQuickMergeOfADeltaIsTheFullMerge() {
        let base = bigWorkspace(tasks: 80, channels: 4, messages: 60)
        for seed in UInt64(1)...6 {
            let theirs = changed(base, seed: seed, now: 1_800_000_000_000 + Int64(seed))
            let part = Sync.delta(since: SyncSummary(of: base), Sync.outgoing(theirs))!
            // and this device changed something of its own meanwhile
            let mine = changed(base, seed: seed + 100, now: 1_800_000_000_500)
            assertSameMerge(base, [part])
            assertSameMerge(mine, [part])
            assertSameMerge(mine, [Sync.outgoing(theirs)])
            assertSameMerge(mine, [part, Sync.outgoing(changed(theirs, seed: seed + 200, now: 1_800_000_001_000))])
            // a copy a merge wrote comes out byte for byte the same
            let tidy = normal(mine)
            XCTAssertEqual(merged(tidy, [part], quick: true).serialized(), merged(tidy, [part], quick: false).serialized())
        }
    }

    func testAQuickMergeDropsWhatAnotherCopyDeleted() {
        let base = bigWorkspace(tasks: 30, channels: 2, messages: 20)
        var theirs = base
        // a channel and a message deleted elsewhere
        var chs = theirs["channels"]!.array!
        chs.removeFirst()
        var msgs = chs[0]["messages"]!.array!
        msgs.remove(at: 3)
        chs[0]["messages"] = .array(msgs)
        theirs["channels"] = .array(chs)
        var meta = SyncMeta(of: theirs)
        Sync.stamp(theirs, &meta, now: 1_800_000_000_000)
        theirs.set("extra.sync", meta.json)
        let part = Sync.delta(since: SyncSummary(of: base), Sync.outgoing(theirs))!
        assertSameMerge(base, [part])
        let got = merged(base, [part], quick: true)
        XCTAssertEqual(got["channels"]?.array?.count, 1)
        XCTAssertEqual(got["channels"]?[0]?["messages"]?.array?.count, 19)
    }

    // MARK: fingerprints kept between changes

    func assertCacheIsFull(_ cache: FingerprintCache, _ d: JSON, file: StaticString = #filePath, line: UInt = #line) {
        cache.update(d)
        XCTAssertEqual(cache.hashes, Sync.fingerprints(d), "fingerprints", file: file, line: line)
        XCTAssertEqual(cache.parts, Sync.partHashes(d), "field fingerprints", file: file, line: line)
        XCTAssertEqual(cache.parents, Sync.parentsOf(d), "places", file: file, line: line)
    }

    func testKeptFingerprintsFollowEveryChange() {
        let cache = FingerprintCache()
        var d = bigWorkspace(tasks: 50, channels: 3, messages: 30)
        assertCacheIsFull(cache, d)
        for seed in UInt64(1)...5 {
            // edits: new message and reply, a reaction, renamed and deleted
            // tasks, a list moved to another space, a new doc
            d = changed(d, seed: seed, now: 1_800_000_000_000 + Int64(seed))
            assertCacheIsFull(cache, d)
            // a merge builds the copy anew: equal items in new storage
            let other = changed(d, seed: seed + 50, now: 1_800_000_000_100 + Int64(seed))
            Sync.merge(&d, [Sync.delta(since: SyncSummary(of: d), Sync.outgoing(other))!], cache: cache)
            assertCacheIsFull(cache, d)
        }
        // a whole channel goes, then comes back elsewhere in the list
        var chs = d["channels"]!.array!
        let gone = chs.removeFirst()
        d["channels"] = .array(chs)
        assertCacheIsFull(cache, d)
        chs.append(gone)
        d["channels"] = .array(chs)
        assertCacheIsFull(cache, d)
        // a message moves into a thread as a reply, a list into a folder
        var msgs = chs[0]["messages"]!.array!
        let m = msgs.removeLast()
        var replies = msgs[0]["replies"]?.array ?? []
        replies.append(m)
        msgs[0]["replies"] = .array(replies)
        chs[0]["messages"] = .array(msgs)
        d["channels"] = .array(chs)
        assertCacheIsFull(cache, d)
        // everything gone, then back
        assertCacheIsFull(cache, ws([], []))
        assertCacheIsFull(cache, d)
    }

    func testStampingWithKeptFingerprintsIsTheSame() {
        let cache = FingerprintCache()
        var a = bigWorkspace(tasks: 40, channels: 2, messages: 20)
        var b = a
        var ma = SyncMeta(of: a), mb = ma
        for seed in UInt64(1)...4 {
            let next = changed(a, seed: seed, now: 1_800_000_000_000)
            a = next
            b = next
            Sync.stamp(a, &ma, now: 1_800_000_000_000 + Int64(seed), cache: cache)
            Sync.stamp(b, &mb, now: 1_800_000_000_000 + Int64(seed))
            XCTAssertEqual(ma, mb)
        }
    }

    // MARK: views made from the last one

    func assertSameView(_ a: WorkspaceView, _ b: WorkspaceView, file: StaticString = #filePath, line: UInt = #line) {
        XCTAssertEqual(a.channels, b.channels, "conversations", file: file, line: line)
        XCTAssertEqual(a.tasks, b.tasks, "tasks", file: file, line: line)
        XCTAssertEqual(a.allTasks, b.allTasks, "all tasks", file: file, line: line)
        XCTAssertEqual(a.members, b.members, file: file, line: line)
        XCTAssertEqual(a.topTasks, b.topTasks, "tasks by list", file: file, line: line)
        XCTAssertEqual(a.subtasksOf, b.subtasksOf, "subtasks", file: file, line: line)
        XCTAssertEqual(a.goalTaskClosed, b.goalTaskClosed, file: file, line: line)
        XCTAssertEqual(a.spaces, b.spaces, "spaces", file: file, line: line)
        XCTAssertEqual(a.allSpaces, b.allSpaces, "all spaces", file: file, line: line)
        XCTAssertEqual(a.docs, b.docs, "docs", file: file, line: line)
        XCTAssertEqual(a.allDocs, b.allDocs, "all docs", file: file, line: line)
        XCTAssertEqual(a.memberAt, b.memberAt, file: file, line: line)
        XCTAssertEqual(a.taskAt, b.taskAt, "tasks by id", file: file, line: line)
        for t in b.allTasks { XCTAssertEqual(a.task(t.id), b.tasks.first { $0.id == t.id }, file: file, line: line) }
        XCTAssertEqual(a.spaceAt, b.spaceAt, file: file, line: line)
        XCTAssertEqual(a.rules.listSpace, b.rules.listSpace, file: file, line: line)
        XCTAssertEqual(a.rules.spaces.mapValues(\.space), b.rules.spaces.mapValues(\.space), file: file, line: line)
        XCTAssertEqual(a.fields, b.fields, file: file, line: line)
        XCTAssertEqual(a.automations, b.automations, file: file, line: line)
        XCTAssertEqual(a.apps, b.apps, file: file, line: line)
        XCTAssertEqual(a.docFolders, b.docFolders, file: file, line: line)
        XCTAssertEqual(a.compactRows, b.compactRows, file: file, line: line)
        for c in b.channels { XCTAssertEqual(c.afterRead, ChannelView.Later.list(c), file: file, line: line) }
    }

    /// The view edits look tasks up in, made from the last one asked for,
    /// is the same as one made afresh, whatever copy comes next.
    func testTheViewWithoutConversationsIsTheSameAsAFreshOne() {
        func fresh(_ d: JSON) -> WorkspaceView {
            guard case .object(var o) = d else { return WorkspaceView(d) }
            o["channels"] = nil
            o["docs"] = nil
            return WorkspaceView(.object(o))
        }
        var d = bigWorkspace(tasks: 40, channels: 2, messages: 10)
        assertSameView(WorkspaceView.withoutConversations(d), fresh(d))
        let other = bigWorkspace(tasks: 30, channels: 1, messages: 5, seed: 9)
        for seed in UInt64(1)...4 {
            d = changed(d, seed: seed, now: 1_800_000_000_000 + Int64(seed))
            _ = Edits.setDone(&d, task: d["tasks"]![Int(seed)]!["id"]!.uint!, done: true, me: 1, ts: Int64(seed))
            assertSameView(WorkspaceView.withoutConversations(d), fresh(d))
            assertSameView(WorkspaceView.withoutConversations(d), fresh(d))
            assertSameView(WorkspaceView.withoutConversations(other), fresh(other))
        }
    }

    func testAViewMadeFromTheLastOneIsTheSame() {
        var d = bigWorkspace(tasks: 40, channels: 3, messages: 30)
        var v = WorkspaceView(d)
        for seed in UInt64(1)...5 {
            let next = changed(d, seed: seed, now: 1_800_000_000_000 + Int64(seed))
            // and reading: the read position moves
            var n2 = next
            n2.set("channels", .array(n2["channels"]!.array!.map { c in var c = c; c["last_read"] = .int(1_700_000_000 + Int64(seed) * 7); return c }))
            for x in [next, n2] {
                let reused = WorkspaceView(x, reusing: (d, v))
                assertSameView(reused, WorkspaceView(x))
                d = x
                v = reused
            }
        }
        // tasks and conversations in another order, some gone
        var x = d
        x["tasks"] = .array(Array(d["tasks"]!.array!.reversed().dropFirst(3)))
        x["channels"] = .array(Array(d["channels"]!.array!.reversed().dropFirst()))
        assertSameView(WorkspaceView(x, reusing: (d, v)), WorkspaceView(x))
    }

    func testAViewKeepsDocsPeopleAndSpacesOnlyWhileTheyAreTheSame() {
        var d = bigWorkspace(tasks: 30, channels: 2, messages: 10, docs: 12, members: 6)
        var v = WorkspaceView(d)
        func step(_ change: (inout JSON) -> Void) {
            var x = d
            change(&x)
            let reused = WorkspaceView(x, reusing: (d, v))
            assertSameView(reused, WorkspaceView(x))
            d = x
            v = reused
        }
        func edit(_ path: String, at i: Int, _ f: @escaping (inout JSON) -> Void) -> (inout JSON) -> Void {
            { x in
                var a = x[path]!.array!
                f(&a[i])
                x[path] = .array(a)
            }
        }
        step(edit("docs", at: 3) { $0["title"] = "Renamed" })
        step(edit("docs", at: 5) { $0["archived"] = true })
        step { x in x["docs"] = .array(Array(x["docs"]!.array!.reversed().dropFirst())) }
        step(edit("members", at: 2) { $0["name"] = "New name" })
        step { x in x["members"] = .array(x["members"]!.array! + [["id": 99, "name": "Zed"]]) }
        step(edit("spaces", at: 1) { $0["name"] = "Other" })
        step(edit("spaces", at: 2) { $0["archived"] = true })
        step(edit("spaces", at: 0) { $0["private_owner"] = 2 })
        step { x in x["spaces"] = .array(Array(x["spaces"]!.array!.reversed())) }
        step { x in Lab.set(&x, .compact, on: true) }
        step { x in x.set("extra.fields", [["id": 7, "name": "Size", "kind": "Text"]]) }
        step { x in x.set("extra.doc_folders", [["id": 8, "name": "Folder", "docs": []]]) }
        step(edit("tasks", at: 4) { $0["archived"] = true })
        // tasks changed where they are: lookups patched
        step(edit("tasks", at: 6) { $0["status"] = "done" })
        step(edit("tasks", at: 9) { $0["name"] = "Renamed task" })
        let parent = d["tasks"]![2]!["id"]!
        step(edit("tasks", at: 7) { $0["parent"] = parent })
        step(edit("tasks", at: 7) { $0["status"] = "done"; $0["name"] = "A subtask" })
        step(edit("tasks", at: 8) { $0["order"] = 5 })
        step(edit("tasks", at: 10) { $0["list"] = d["tasks"]![11]!["list"]! })
        // two tasks with one id: made again, never patched
        step { x in var a = x["tasks"]!.array!; a[12]["id"] = a[13]["id"]!; x["tasks"] = .array(a) }
        step(edit("tasks", at: 13) { $0["status"] = "done" })
        XCTAssertFalse(v.uniqueTaskIds)
        // nothing changed: everything kept
        step { _ in }
        XCTAssertTrue(v.compactRows)
    }

    func testUnreadCountsAreTheMessagesAfterTheReadLine() {
        let d = bigWorkspace(tasks: 1, channels: 1, messages: 50)
        var c = d["channels"]![0]!
        c["last_read"] = .int(1_700_000_030)
        let v = ChannelView(c)
        for me in UInt64(1)...3 {
            XCTAssertEqual(v.unread(me: me), v.messages.filter { !$0.isWritten(by: me) && !$0.imported && $0.ts > v.lastRead }.count)
            XCTAssertEqual(v.firstUnread(me: me), v.messages.first { !$0.isWritten(by: me) && !$0.imported && $0.ts > v.lastRead }?.id)
        }
        XCTAssertGreaterThan(v.unread(me: 1), 0)
    }
}

extension ChannelView.Later {
    /// As ChannelView works it out, from scratch.
    static func list(_ c: ChannelView) -> [ChannelView.Later] {
        c.messages.filter { !$0.imported && $0.ts > c.lastRead }.map { .init(author: $0.author, fromBot: $0.isFromBot, id: $0.id, isCopy: $0.threadOf != nil) }
    }
}

/// Changes from the team merged off the main thread (with the view made
/// there too) leave the phone exactly as merging them on it does.
@MainActor
final class OffMainMergeTests: XCTestCase {
    func phone(_ w: JSON) -> (SyncClient, URL) {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("wboffmain-\(UUID().uuidString)")
        let s = Storage(folder: dir)
        s.save(snapshot: w)
        let c = SyncClient(storage: s, tokens: MemoryTokenStore())
        c.setMe(1)
        return (c, dir)
    }

    func assertSame(_ a: SyncClient, _ b: SyncClient, file: StaticString = #filePath, line: UInt = #line) {
        XCTAssertEqual(a.data, b.data, "copy", file: file, line: line)
        XCTAssertEqual(a.syncMeta.json, b.syncMeta.json, "bookkeeping", file: file, line: line)
        XCTAssertEqual(a.prints.hashes, b.prints.hashes, "fingerprints", file: file, line: line)
        XCTAssertEqual(a.prints.parts, b.prints.parts, file: file, line: line)
        XCTAssertEqual(a.prints.parents, b.prints.parents, file: file, line: line)
        XCTAssertEqual(b.prints.hashes, Sync.fingerprints(b.data!), "the cache matches the copy", file: file, line: line)
        let fresh = WorkspaceView(b.data!)
        for v in [a.view, b.view] {
            XCTAssertEqual(v.channels, fresh.channels, file: file, line: line)
            XCTAssertEqual(v.allTasks, fresh.allTasks, file: file, line: line)
            XCTAssertEqual(v.tasks, fresh.tasks, file: file, line: line)
            XCTAssertEqual(v.topTasks, fresh.topTasks, file: file, line: line)
            XCTAssertEqual(v.allDocs, fresh.allDocs, file: file, line: line)
            XCTAssertEqual(v.members, fresh.members, file: file, line: line)
            XCTAssertEqual(v.spaces, fresh.spaces, file: file, line: line)
        }
        XCTAssertEqual(a.updatesReceived, b.updatesReceived, file: file, line: line)
    }

    func testTeamChangesMergedOffTheMainThreadAreTheSame() async {
        let w = bigWorkspace(tasks: 60, channels: 3, messages: 40, docs: 8, members: 5)
        let (a, da) = phone(w), (b, db) = phone(w)
        defer { try? FileManager.default.removeItem(at: da); try? FileManager.default.removeItem(at: db) }
        // a teammate's message as a delta
        let first = SyncTimingTests.teammateMessage(a, channel: 1, id: 91_000_000, ts: 1_800_000_100)
        a.receiveForTests(.delta(data: first.part, rev: 1, base: 0, hidden: []))
        _ = await b.receiveTimedForTests(.delta(data: first.part, rev: 1, base: 0, hidden: []))
        assertSame(a, b)
        // then the teammate's whole copy (as an older server sends it)
        let second = SyncTimingTests.teammateMessage(a, channel: 2, id: 91_000_100, ts: 1_800_000_200)
        a.receiveForTests(.update(data: second.whole, rev: 2, hidden: []))
        _ = await b.receiveTimedForTests(.update(data: second.whole, rev: 2, hidden: []))
        assertSame(a, b)
        // a delta that hides something from this phone
        let third = SyncTimingTests.teammateMessage(a, channel: 0, id: 91_000_200, ts: 1_800_000_300)
        let hidden = [a.view.tasks[5].id]
        a.receiveForTests(.delta(data: third.part, rev: 3, base: 2, hidden: hidden))
        _ = await b.receiveTimedForTests(.delta(data: third.part, rev: 3, base: 2, hidden: hidden))
        assertSame(a, b)
        XCTAssertNil(b.view.allTasks.first { $0.id == hidden[0] })
    }
}
