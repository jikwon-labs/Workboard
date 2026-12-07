import XCTest
@testable import WorkboardKit

/// How long stamping, merging and pushing take on a big workspace. Only
/// with WB_PERF=1 (it prints; nothing is checked). The size comes from
/// WB_PERF_TASKS, WB_PERF_CHANNELS, WB_PERF_MESSAGES (per channel),
/// WB_PERF_DOCS and WB_PERF_MEMBERS; WB_PERF_BIG=1 starts from 5,000 tasks,
/// 20 channels of 2,500 messages, 300 docs and 60 people.
@MainActor
final class SyncTimingTests: XCTestCase {
    /// The workspace to time, as the environment asks.
    static func perfWorkspace() -> JSON {
        let env = ProcessInfo.processInfo.environment
        let big = env["WB_PERF_BIG"] == "1"
        func n(_ key: String, _ normal: Int, _ bigger: Int) -> Int { env[key].flatMap(Int.init) ?? (big ? bigger : normal) }
        let w = bigWorkspace(tasks: n("WB_PERF_TASKS", 2_000, 5_000), channels: n("WB_PERF_CHANNELS", 20, 20), messages: n("WB_PERF_MESSAGES", 1_000, 2_500),
                             docs: n("WB_PERF_DOCS", 5, 300), members: n("WB_PERF_MEMBERS", 3, 60))
        print("PERF workspace:", w["tasks"]?.array?.count ?? 0, "tasks,", (w["channels"]?.array ?? []).reduce(0) { $0 + ($1["messages"]?.array?.count ?? 0) }, "messages,",
              w["docs"]?.array?.count ?? 0, "docs,", w["members"]?.array?.count ?? 0, "members")
        return w
    }

    /// The median of `runs` timings of `f(i)`.
    static func median(_ runs: Int = 10, _ f: (Int) -> Double) -> Double {
        (0..<runs).map(f).sorted()[runs / 2]
    }

    func testTimings() throws {
        try XCTSkipUnless(ProcessInfo.processInfo.environment["WB_PERF"] == "1", "WB_PERF=1 to time")
        var w = Self.perfWorkspace()
        print("size", w.serialized().utf8.count / 1024, "KB")
        print("fingerprints", timed { _ = Sync.fingerprints(w) })
        print("partHashes", timed { _ = Sync.partHashes(w) })
        print("meta parse", timed { _ = SyncMeta(of: w) })
        let meta = SyncMeta(of: w)
        print("meta json", timed { _ = meta.json })
        // one edit: a new message in channel 0
        var edited = w
        var chs = edited["channels"]!.array!
        var msgs = chs[0]["messages"]!.array!
        msgs.append(["id": 99_999_999, "author": 1, "text": "new", "ts": 1_800_000_000])
        chs[0]["messages"] = .array(msgs)
        edited["channels"] = .array(chs)
        var m2 = meta
        print("stamp", timed { Sync.stamp(edited, &m2, now: 1_800_000_000_000) })
        edited.set("extra.sync", m2.json)
        // the server's delta with that message, merged into the old copy
        let summary = SyncSummary(of: w)
        var part: JSON?
        print("delta", timed { part = Sync.delta(since: summary, Sync.outgoing(edited)) })
        let unmerged = w
        print("merge delta", timed { Sync.merge(&w, [part!]) })
        print("view", timed { _ = WorkspaceView(w) })
        // the view made again after one change, reusing the one before
        let v0 = WorkspaceView(unmerged)
        print("PERF view after message edit:", timed { _ = WorkspaceView(w, reusing: (unmerged, v0)) })
        var renamed = unmerged
        var tasks = renamed["tasks"]!.array!
        tasks[tasks.count / 2]["name"] = "renamed"
        renamed["tasks"] = .array(tasks)
        print("PERF view after task edit:", timed { _ = WorkspaceView(renamed, reusing: (unmerged, v0)) })
        print("PERF view after no change:", timed { _ = WorkspaceView(unmerged, reusing: (unmerged, v0)) })
    }

    /// A teammate's new message in `channel` (an index), as the server's
    /// delta against what `c` has, and the teammate's whole copy.
    static func teammateMessage(_ c: SyncClient, channel: Int, id: Int64, ts: Int64) -> (part: JSON, whole: JSON) {
        var theirs = Sync.joined(c.data!, c.syncMeta)
        var chs = theirs["channels"]!.array!
        var msgs = chs[channel]["messages"]!.array!
        msgs.append(["id": .int(id), "author": 2, "text": "from a teammate", "ts": .int(ts)])
        chs[channel]["messages"] = .array(msgs)
        theirs["channels"] = .array(chs)
        var tm = SyncMeta(of: theirs)
        Sync.stamp(theirs, &tm, now: ts * 1000)
        theirs.set("extra.sync", tm.json)
        return (Sync.delta(since: SyncSummary(of: Sync.outgoing(c.data!)), Sync.outgoing(theirs))!, Sync.outgoing(theirs))
    }

    func testClientTimings() async throws {
        try XCTSkipUnless(ProcessInfo.processInfo.environment["WB_PERF"] == "1", "WB_PERF=1 to time")
        let w = Self.perfWorkspace()
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("wbperf-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: dir) }
        let s = Storage(folder: dir)
        s.save(snapshot: w)
        var c: SyncClient!
        print("open", timed { c = SyncClient(storage: s, tokens: MemoryTokenStore()) })
        c.setMe(1)
        let ch = c.view.channels[0].id
        print("first edit", timed { c.edit { d, me in Edits.sendMessage(&d, channel: ch, text: "warm", me: me, id: 90_000_001, ts: 1_800_000_000) } })
        var times: [Double] = []
        for i in 0..<10 {
            times.append(timed { c.edit { d, me in Edits.sendMessage(&d, channel: ch, text: "msg \(i)", me: me, id: 90_000_100 + UInt64(i), ts: 1_800_000_001 + Int64(i)) } })
        }
        print("edit (median of 10)", times.sorted()[5])
        print("PERF message edit (median of 10):", times.sorted()[5])
        let task = c.view.tasks[c.view.tasks.count / 2].id
        print("PERF task edit (median of 10):", Self.median { i in
            timed { c.edit { d, me in _ = Edits.rename(&d, task: task, to: "name \(i)", me: me, ts: 1_800_000_050 + Int64(i)) } }
        })
        print("PERF tick a task done (median of 10):", Self.median { i in
            timed { c.edit { d, me in _ = Edits.setDone(&d, task: task, done: i % 2 == 0, me: me, ts: 1_800_000_070 + Int64(i)) } }
        })
        // refresh() alone, after one task changed in the copy
        print("PERF refresh after one edit (median of 10):", Self.median { i in
            var d = c.data!
            var ts = d["tasks"]!.array!
            let at = ts.firstIndex { $0["id"]?.uint == task }!
            ts[at]["name"] = .string("local \(i)")
            d["tasks"] = .array(ts)
            c.data = d
            return timed { c.refresh() }
        })
        // a teammate's message comes in as a delta
        var theirs = Sync.joined(c.data!, c.syncMeta)
        var chs = theirs["channels"]!.array!
        var msgs = chs[1]["messages"]!.array!
        msgs.append(["id": 91_000_000, "author": 2, "text": "from a teammate", "ts": 1_800_000_100])
        chs[1]["messages"] = .array(msgs)
        theirs["channels"] = .array(chs)
        var tm = SyncMeta(of: theirs)
        Sync.stamp(theirs, &tm, now: 1_800_000_100_000)
        theirs.set("extra.sync", tm.json)
        let part = Sync.delta(since: SyncSummary(of: Sync.outgoing(c.data!)), Sync.outgoing(theirs))!
        do {
            var local = c.data!
            var meta = c.syncMeta
            let cache = c.prints
            print(" merge only", timed { Sync.merge(&local, meta: &meta, [part], cache: cache) })
            var l2 = c.data!
            var m2 = c.syncMeta
            print(" merge again", timed { Sync.merge(&l2, meta: &m2, [part], cache: cache) })
            var l3 = c.data!
            print(" fills", timed { Sync.fillActivityIds(&l3); Sync.fillBoardIds(&l3); Sync.fillGoalIds(&l3) })
            print(" cache update", timed { cache.update(c.data!) })
            print(" view", timed { _ = WorkspaceView(c.data!) })
            print(" mine", timed { c.sendMineIfChanged() })
        }
        let deltaIn = timed { c.receiveForTests(.delta(data: part, rev: 1, base: 0, hidden: [])) }
        print("delta in", deltaIn)
        print("PERF delta in:", deltaIn)
        // how long the main thread is held by a teammate's change coming in
        // (what is worked out off the main thread not counted)
        let second = Self.teammateMessage(c, channel: 2, id: 91_000_100, ts: 1_800_000_200)
        print("PERF delta in (main thread):", await c.receiveTimedForTests(.delta(data: second.part, rev: 2, base: 1, hidden: [])))
        let third = Self.teammateMessage(c, channel: 3, id: 91_000_200, ts: 1_800_000_300)
        print("PERF update in (main thread):", await c.receiveTimedForTests(.update(data: third.whole, rev: 3, hidden: [])))
        print("flush", timed { c.flushSnapshot() })
    }
}
