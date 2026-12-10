import XCTest
@testable import WorkboardKit

// The quick ways of working things out give exactly what the plain ways
// give: who a text mentions, the stamps of an edit, the Inbox kept between
// changes.

final class QuickPathTests: XCTestCase {
    /// Mentions.ids as it was before names were made ready once: the whole
    /// text before each "@" decoded, every name turned into bytes per text.
    static func plainIds(in text: String, members: [(id: UInt64, name: String)], picked: [UInt64] = []) -> [UInt64] {
        let t = Array(text.utf8)
        let people = members.map { (id: $0.id, name: Array($0.name.utf8)) }
        func alnum(_ b: UInt8) -> Bool { (b >= 0x30 && b <= 0x39) || (b >= 0x41 && b <= 0x5A) || (b >= 0x61 && b <= 0x7A) }
        var out: [UInt64] = []
        for i in t.indices where t[i] == UInt8(ascii: "@") {
            if i > 0 {
                let before = String(decoding: t[..<i], as: UTF8.self)
                guard before.unicodeScalars.last?.properties.isWhitespace == true else { continue }
            }
            let rest = t[(i + 1)...]
            func fits(_ name: [UInt8]) -> Bool {
                guard !name.isEmpty, rest.starts(with: name) else { return false }
                let next = rest.startIndex + name.count
                let runsOn = next < rest.endIndex && alnum(rest[next])
                return !(alnum(name[name.count - 1]) && runsOn)
            }
            guard let best = people.filter({ fits($0.name) }).map(\.name.count).max() else { continue }
            let named = people.filter { $0.name.count == best && fits($0.name) }.map(\.id)
            let chosen = named.filter { picked.contains($0) }
            for id in chosen.isEmpty ? named : chosen where !out.contains(id) { out.append(id) }
        }
        return out
    }

    func testMentionsAreTheSameAsThePlainWay() {
        let members: [(id: UInt64, name: String)] = [
            (1, "Alex"), (2, "Alex Kim"), (3, "지원"), (4, "Bo"), (5, "Bo"), (6, "🎉 party"), (7, ""), (8, "Ünal"), (9, "a"),
        ]
        let pieces = ["@Alex", "@Alex Kim", "@Alexander", "@지원님", "@Bo", "@🎉 party", "@Ünal!", "@a1", "@a.", "@", "@@Bo",
                      "x@Bo", "\u{3000}@Bo", "\u{00A0}@Alex", "\n@지원", "é@Bo", "한@Bo", "👍🏽@Bo", "👍🏽 @Bo", "\t@Alex Kim,", "plain", " ", "@Alex Kimchi"]
        var r = Rand(s: 7)
        let names = Mentions.names(members)
        for _ in 0..<3000 {
            let text = (0..<(1 + r.below(5))).map { _ in pieces[r.below(pieces.count)] }.joined(separator: r.below(3) == 0 ? "" : " ")
            let picked: [UInt64] = r.below(3) == 0 ? [5] : []
            let want = Self.plainIds(in: text, members: members, picked: picked)
            XCTAssertEqual(Mentions.ids(in: text, names: names, picked: picked), want, text)
            XCTAssertEqual(Mentions.ids(in: text, members: members, picked: picked), want, text)
        }
    }

    /// Stamping each edit from the items the kept fingerprints worked out
    /// again gives the bookkeeping stamping the whole copy gives: edits,
    /// new items, deletes (with what was inside them), moves, a restore, a
    /// change of nothing, and fingerprints from before fields were split.
    func testStampingOnlyTheChangedItemsIsTheSame() {
        let cache = FingerprintCache()
        // the copy as the app keeps it: only the shared bookkeeping in the tree
        var (d, quick) = Sync.split(bigWorkspace(tasks: 60, channels: 3, messages: 25))
        var whole = quick
        var now: Int64 = 1_800_000_000_000
        func step(_ why: String, _ change: (inout JSON) -> Void) {
            change(&d)
            Sync.fillActivityIds(&d)
            now += 1000
            let old = quick
            let touched = Sync.stamp(d, &quick, now: now, cache: cache)
            Sync.stamp(d, &whole, now: now)
            XCTAssertEqual(quick, whole, why)
            // written back to the tree from the stamped items alone: the same
            var all = d
            Sync.patchShared(&d, old: old, new: quick, touched: touched)
            Sync.patchShared(&all, old: old, new: quick)
            XCTAssertEqual(d, all, why)
            XCTAssertEqual(d.at("extra.sync"), .object(quick.sharedJSON), why)
        }
        let tasks = d["tasks"]!.array!.compactMap { $0["id"]?.uint }
        let ch = d["channels"]![0]!["id"]!.uint!
        let msg = d["channels"]![0]!["messages"]![3]!["id"]!.uint!
        let list = d["spaces"]![0]!["lists"]![0]!["id"]!.uint!
        step("first, with an empty cache") { _ in }
        step("nothing") { _ in }
        step("done") { _ = Edits.setDone(&$0, task: tasks[5], done: true, me: 1, ts: 1) }
        step("comment") { _ = Edits.addComment(&$0, task: tasks[6], text: "hi @Ann", me: 2, ts: 2) }
        step("new task") { Edits.addTask(&$0, list: list, name: "new", assignees: [2], me: 1, id: 77_000_001, ts: 3) }
        step("subtask") { Edits.addTask(&$0, list: list, name: "sub", assignees: [], parent: 77_000_001, me: 1, id: 77_000_002, ts: 4) }
        step("message") { _ = Edits.sendMessage(&$0, channel: ch, text: "m", me: 1, id: 77_000_003, ts: 5) }
        step("reply") { _ = Edits.sendReply(&$0, channel: ch, to: msg, text: "r", me: 1, id: 77_000_004, ts: 6) }
        step("time entry") { _ = Edits.addTimeEntry(&$0, task: tasks[7], minutes: 30, yesterday: false, me: 1, ts: 7) }
        step("moved to another list") { _ = Edits.moveTasks(&$0, ids: [tasks[8]], to: list, me: 1, ts: 8) }
        let kept = d["tasks"]!.array!.first { $0["id"]?.uint == 77_000_001 }!
        step("deleted with its subtask") { _ = Edits.deleteTask(&$0, task: 77_000_001) }
        step("restored") { d in
            var all = d["tasks"]!.array!
            all.append(kept)
            d["tasks"] = .array(all)
        }
        step("a list into the next space") { d in
            var spaces = d["spaces"]!.array!
            var from = spaces[0]["lists"]!.array!
            let l = from.removeLast()
            spaces[0]["lists"] = .array(from)
            var to = spaces[1]["lists"]!.array!
            to.append(l)
            spaces[1]["lists"] = .array(to)
            d["spaces"] = .array(spaces)
        }
        step("a message into a thread") { d in
            var chs = d["channels"]!.array!
            var msgs = chs[1]["messages"]!.array!
            let m = msgs.removeLast()
            var replies = msgs[0]["replies"]?.array ?? []
            replies.append(m)
            msgs[0]["replies"] = .array(replies)
            chs[1]["messages"] = .array(msgs)
            d["channels"] = .array(chs)
        }
        step("workspace color") { $0.set("extra.workspace_color", "#112233") }
        // a task's time entries fingerprinted whole, as before they were split
        let t9 = tasks[9]
        quick.fieldHashes[t9]?["time_entries"] = 1
        whole.fieldHashes[t9]?["time_entries"] = 1
        step("an edit to a task with an old whole fingerprint") { _ = Edits.rename(&$0, task: t9, to: "again", ts: 9) }
        step("after it") { _ = Edits.rename(&$0, task: tasks[10], to: "next", ts: 10) }
    }

    /// Giving ids only to tasks that differ from ones that have them
    /// already gives what giving them everywhere gives.
    func testFillingOnlyChangedTasksIsTheSame() {
        var d = bigWorkspace(tasks: 30, channels: 1, messages: 2)
        Sync.fillActivityIds(&d)
        let filled = d["tasks"]!.array!
        var tasks = filled
        // lines without ids: on a changed task, and a repeat of an id
        tasks[3]["activity"] = [["ts": 1, "author": 2, "text": "new", "comment": true]]
        tasks[4]["activity"] = [["id": 5, "ts": 1, "author": 2, "text": "a", "comment": true], ["id": 5, "ts": 2, "author": 2, "text": "b", "comment": true]]
        tasks.append(["id": 99_000_001, "name": "new", "activity": [["ts": 3, "author": 1, "text": "created this task"]]])
        d["tasks"] = .array(tasks)
        var quick = d, all = d
        XCTAssertTrue(Sync.fillActivityIds(&quick, filled: filled))
        XCTAssertTrue(Sync.fillActivityIds(&all))
        XCTAssertEqual(quick, all)
        XCTAssertFalse(Sync.fillActivityIds(&quick, filled: quick["tasks"]!.array!))
        // fewer tasks than before: each still compared at its place
        var fewer = all
        fewer["tasks"] = .array(Array(all["tasks"]!.array!.dropFirst()))
        var f2 = fewer
        XCTAssertEqual(Sync.fillActivityIds(&fewer, filled: filled), Sync.fillActivityIds(&f2))
        XCTAssertEqual(fewer, f2)
    }

    /// The editor restyles only the lines a keystroke touched: the runs of
    /// those lines, started in or out of a code block as `inCodeBlock` says,
    /// are the runs of the whole text there.
    func testRunsOfSomeLinesAreTheRunsOfTheWholeText() {
        let pieces = ["# Title", "## Sub **b**", "- item *it*", "- [ ] todo", "- [x] done", "1. one", "> quote", "```", "  ```swift", "code `x`",
                      "---", "| a | b |", "plain [l](https://x.y) ~~s~~", "", "   ", "한글 *기울임*", "a\u{2028}```", "\t```", "x ``` y", "`` `"]
        var r = Rand(s: 3)
        for _ in 0..<60 {
            let text = (0..<(5 + r.below(30))).map { _ in pieces[r.below(pieces.count)] }.joined(separator: "\n") + (r.below(2) == 0 ? "\n" : "")
            let ns = text as NSString
            let all = DocFormat.runs(text)
            // where each line starts, and whether it is in a code block
            var starts: [Int] = [0]
            for i in 0..<ns.length where ns.character(at: i) == 10 { starts.append(i + 1) }
            for (k, loc) in starts.enumerated() {
                let prefix = ns.substring(to: loc)
                var inCode = false
                for line in prefix.components(separatedBy: "\n").dropLast() where line.trimmingCharacters(in: .whitespaces).hasPrefix("```") { inCode.toggle() }
                XCTAssertEqual(DocFormat.inCodeBlock(ns, at: loc), inCode, "line \(k) of \(text.debugDescription)")
            }
            for _ in 0..<10 {
                let a = r.below(ns.length + 1), b = min(ns.length, a + r.below(12))
                let region = DocFormat.lineRange(ns, NSRange(location: a, length: b - a))
                let sub = ns.substring(with: region)
                guard !sub.contains("```") else { continue }
                let part = DocFormat.runs(sub, inCode: DocFormat.inCodeBlock(ns, at: region.location))
                    .filter { $0.range.length > 0 }
                    .map { DocFormat.Run($0.style, NSRange(location: $0.range.location + region.location, length: $0.range.length)) }
                let want = all.filter { $0.range.length > 0 && $0.range.location >= region.location && NSMaxRange($0.range) <= NSMaxRange(region) }
                XCTAssertEqual(part, want, text.debugDescription)
            }
        }
    }
}

