import XCTest
@testable import WorkboardKit
import WorkboardFakeServer

/// A zip made by hand, for archives the zip tools on a Mac don't make: ZIP64
/// records on a small archive, unsafe names, damage.
enum TestZip {
    static func le16(_ v: Int) -> [UInt8] { [UInt8(v & 0xFF), UInt8((v >> 8) & 0xFF)] }
    static func le32(_ v: UInt32) -> [UInt8] { (0..<4).map { UInt8((v >> (8 * $0)) & 0xFF) } }
    static func le64(_ v: UInt64) -> [UInt8] { (0..<8).map { UInt8((v >> (8 * UInt64($0))) & 0xFF) } }

    /// Stored entries; `zip64` writes every size, offset and count as ZIP64.
    static func make(_ entries: [(String, Data)], zip64: Bool = false) -> Data {
        var out = [UInt8]()
        var central = [UInt8]()
        for (name, body) in entries {
            let n = Array(name.utf8)
            let crc = ZipReader.crc32(body)
            let offset = UInt64(out.count)
            let size = UInt64(body.count)
            out += le32(0x0403_4b50) + le16(zip64 ? 45 : 20) + le16(0x800) + le16(0) + le16(0) + le16(0) + le32(crc)
            if zip64 {
                let extra = le16(1) + le16(16) + le64(size) + le64(size)
                out += le32(0xFFFF_FFFF) + le32(0xFFFF_FFFF) + le16(n.count) + le16(extra.count) + n + extra
            } else {
                out += le32(UInt32(size)) + le32(UInt32(size)) + le16(n.count) + le16(0) + n
            }
            out += [UInt8](body)
            central += le32(0x0201_4b50) + le16(45) + le16(zip64 ? 45 : 20) + le16(0x800) + le16(0) + le16(0) + le16(0) + le32(crc)
            if zip64 {
                let extra = le16(1) + le16(24) + le64(size) + le64(size) + le64(offset)
                central += le32(0xFFFF_FFFF) + le32(0xFFFF_FFFF) + le16(n.count) + le16(extra.count) + le16(0) + le16(0) + le16(0)
                    + le32(0) + le32(0xFFFF_FFFF) + n + extra
            } else {
                central += le32(UInt32(size)) + le32(UInt32(size)) + le16(n.count) + le16(0) + le16(0) + le16(0) + le16(0)
                    + le32(0) + le32(UInt32(offset)) + n
            }
        }
        let cdOffset = UInt64(out.count)
        out += central
        if zip64 {
            let recAt = UInt64(out.count)
            out += le32(0x0606_4b50) + le64(44) + le16(45) + le16(45) + le32(0) + le32(0)
                + le64(UInt64(entries.count)) + le64(UInt64(entries.count)) + le64(UInt64(central.count)) + le64(cdOffset)
            out += le32(0x0706_4b50) + le32(0) + le64(recAt) + le32(1)
            out += le32(0x0605_4b50) + le16(0) + le16(0) + le16(0xFFFF) + le16(0xFFFF) + le32(0xFFFF_FFFF) + le32(0xFFFF_FFFF) + le16(0)
        } else {
            out += le32(0x0605_4b50) + le16(0) + le16(0) + le16(entries.count) + le16(entries.count)
                + le32(UInt32(central.count)) + le32(UInt32(cdOffset)) + le16(0)
        }
        return Data(out)
    }
}

/// Import from Slack (SlackImport.swift), as src/app/tests/slack.rs checks
/// it on the Mac; SlackGoldenTests compares the two on one fixed export.
final class SlackImportTests: XCTestCase {
    var temp: [URL] = []

    override func tearDown() {
        for t in temp { try? FileManager.default.removeItem(at: t) }
    }

    func file(_ data: Data, _ name: String = "x.zip") throws -> URL {
        let d = FileManager.default.temporaryDirectory.appendingPathComponent("wb-slack-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: d, withIntermediateDirectories: true)
        temp.append(d)
        let u = d.appendingPathComponent(name)
        try data.write(to: u)
        return u
    }

    func j(_ v: JSON) -> Data { v.data() }

    /// The Mac test's small export (slack_export in src/app/tests/slack.rs):
    /// two people, #general with a thread and a file, and #random.
    func smallExport(top: String = "") -> [(String, Data)] {
        [
            (top + "users.json", j([
                ["id": "U1", "name": "mia", "real_name": "Mia Park", "profile": ["email": "MIA@example.com", "display_name": "mia"]],
                ["id": "U2", "name": "ghost", "real_name": "Casper Ghost", "profile": ["email": "casper@example.com"]],
            ])),
            (top + "channels.json", j([
                ["id": "C1", "name": "general", "members": ["U1", "U2"], "topic": ["value": "Everything"]],
                ["id": "C2", "name": "random", "members": ["U1"]],
            ])),
            (top + "general/2023-11-14.json", j([
                ["type": "message", "subtype": "channel_join", "user": "U2", "text": "<@U2> has joined the channel", "ts": "1699999000.000100"],
                ["type": "message", "user": "U1", "text": "Plan for <#C2|random> &amp; <https://example.com|the site>, cc <@U2>", "ts": "1700000000.000200", "thread_ts": "1700000000.000200"],
                ["type": "message", "user": "U2", "text": "on it", "ts": "1700000100.000300", "thread_ts": "1700000000.000200"],
                ["type": "message", "user": "U2", "text": "", "ts": "1700000200.000400", "files": [["name": "spec.pdf", "permalink": "https://slack.example/spec"]]],
            ])),
            (top + "random/2023-11-15.json", j([["type": "message", "user": "U1", "text": "hello random", "ts": "1700086400.000000"]])),
        ]
    }

    /// A workspace with me (member 1, the owner) and Someone Else, whose
    /// email is Mia's.
    func workspace() -> JSON {
        var w = ws([], [["id": 4, "name": "general", "kind": "Channel", "topic": "", "members": [1], "messages": [], "last_read": 0, "private": false]])
        w["members"] = [
            ["id": 1, "name": "Me", "color": [1, 2, 3], "email": "me@example.com", "role": "Owner"],
            ["id": 2, "name": "Someone Else", "color": [1, 2, 3], "email": "mia@example.com", "role": "Member"],
        ]
        w["next_id"] = 100
        return w
    }

    func counter(_ start: UInt64 = 1000) -> () -> UInt64 {
        var n = start
        return {
            n += 1
            return n
        }
    }

    func channel(_ d: JSON, _ name: String) -> JSON? { d["channels"]?.array?.first { $0["name"]?.string == name } }

    // MARK: reading

    func testSlackMarkupBecomesPlainText() {
        let names = ["U1": "Mia Park"]
        XCTAssertEqual(
            SlackImport.plainText("hi <@U1> see <#C9|dev> and <https://a.b|docs> or <https://c.d> &lt;3 <!here>", names: names),
            "hi @Mia Park see #dev and docs (https://a.b) or https://c.d <3 @here")
        XCTAssertEqual(SlackImport.plainText("<mailto:x@y.z|x@y.z> <@U7>", names: names), "x@y.z @U7")
        XCTAssertEqual(SlackImport.plainText("a <b", names: names), "a <b", "an unclosed < stays")
        XCTAssertEqual(SlackImport.plainText("<!subteam^S1|@leads> <!channel> &amp;lt;", names: names), "@@leads @channel &lt;")
        XCTAssertEqual(SlackImport.tsSecs("1700000000.000200"), 1_700_000_000)
        XCTAssertEqual(SlackImport.tsSecs("17"), 17)
        XCTAssertEqual(SlackImport.tsSecs("x"), 0)
    }

    func testAnExportZipOpensAndAnythingElseSaysWhy() throws {
        // as Slack zips it, and as Finder does (one folder at the top)
        for top in ["", "My Slack export/"] {
            let r = try SlackImport.read(zip: try file(TestZip.make(smallExport(top: top))))
            XCTAssertEqual(r.users.map(\.id), ["U1", "U2"])
            XCTAssertEqual(r.channels.map(\.name), ["general", "random"])
            XCTAssertEqual(r.channels[0].messages.count, 3, "the join notice isn't a message")
            XCTAssertEqual(r.channels[0].topic, "Everything")
        }
        XCTAssertThrowsError(try SlackImport.read(zip: try file(Data("not a zip".utf8)))) { e in
            XCTAssertEqual(e as? SlackExportError, .notZip)
        }
        XCTAssertThrowsError(try SlackImport.read(zip: try file(TestZip.make([("readme.txt", Data("hi".utf8))])))) { e in
            XCTAssertEqual(e as? SlackExportError, .noChannelsFile)
        }
        XCTAssertThrowsError(try SlackImport.read(zip: try file(TestZip.make([("channels.json", j([["name": "../up"]]))])))) { e in
            XCTAssertEqual(e as? SlackExportError, .noChannels)
        }
        // a name that would land outside the folder: the whole zip is refused
        let unsafe = TestZip.make(smallExport() + [("../evil.json", Data("[]".utf8))])
        XCTAssertThrowsError(try SlackImport.read(zip: try file(unsafe))) { e in
            XCTAssertEqual(e as? SlackExportError, .notZip)
        }
        // cut short
        let whole = TestZip.make(smallExport())
        XCTAssertThrowsError(try SlackImport.read(zip: try file(whole.prefix(whole.count - 30)))) { e in
            XCTAssertEqual(e as? SlackExportError, .notZip)
        }
        XCTAssertEqual(SlackExportError.notZip.message, "That file couldn't be opened as a .zip.")
    }

    func testZip64RecordsAndChecksumsAreRead() throws {
        let entries = smallExport()
        let z = try ZipReader(url: try file(TestZip.make(entries, zip64: true)))
        XCTAssertEqual(z.entries.map(\.name), entries.map(\.0))
        for (e, (_, body)) in zip(z.entries, entries) {
            XCTAssertEqual(try z.data(e), body)
        }
        let r = try SlackImport.read(zip: try file(TestZip.make(entries, zip64: true)))
        XCTAssertEqual(r.channels.map(\.name), ["general", "random"])

        // a changed byte fails the checksum
        var bad = TestZip.make([("a.txt", Data("hello".utf8))])
        bad[30 + 5] = UInt8(ascii: "j")
        let zb = try ZipReader(url: try file(bad))
        XCTAssertThrowsError(try zb.data(zb.entries[0]))
    }

    func testDamagedZip64NumbersAreRefusedNotCrashed() throws {
        // one stored "a.txt" ("hello") with ZIP64 records; patch a number
        let good = TestZip.make([("a.txt", Data("hello".utf8))], zip64: true)
        func patched(_ at: Int, _ v: UInt64) -> Data {
            var d = good
            d.replaceSubrange(at..<at + 8, with: TestZip.le64(v))
            return d
        }
        let n = good.count
        let central = 30 + 5 + 20 + 5 // local header, name, ZIP64 extra, body
        let extra = central + 46 + 5 + 4 // its sizes and offset
        func refused(_ d: Data, _ what: String) {
            XCTAssertThrowsError(try ZipReader(url: try file(d)), what) { XCTAssertTrue($0 is ZipError, what) }
        }
        func unreadable(_ d: Data, _ what: String) throws {
            let z = try ZipReader(url: try file(d))
            XCTAssertThrowsError(try z.data(z.entries[0]), what) { XCTAssertTrue($0 is ZipError, what) }
        }
        let z = try ZipReader(url: try file(good))
        XCTAssertEqual(try z.data(z.entries[0]), Data("hello".utf8))
        refused(patched(n - 34, UInt64.max - 10), "ZIP64 end record offset")
        refused(patched(n - 50, UInt64.max - 1), "central directory offset")
        try unreadable(patched(extra + 16, UInt64.max - 5), "local header offset")
        try unreadable(patched(extra + 8, UInt64.max), "compressed size")
        try unreadable(patched(extra + 16, UInt64.max - 40), "offset plus header")
    }

    func testABigDeflatedEntryInflatesAcrossChunks() throws {
        // several megabytes, compressed by /usr/bin/zip: read a megabyte at a time
        var text = ""
        for i in 0..<120_000 { text += "line \(i) of a long Slack day file\n" }
        let d = FileManager.default.temporaryDirectory.appendingPathComponent("wb-slack-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: d, withIntermediateDirectories: true)
        temp.append(d)
        try Data(text.utf8).write(to: d.appendingPathComponent("big.txt"))
        let p = Process()
        p.executableURL = URL(fileURLWithPath: "/usr/bin/zip")
        p.arguments = ["-q", "-X", "big.zip", "big.txt"]
        p.currentDirectoryURL = d
        try p.run()
        p.waitUntilExit()
        let z = try ZipReader(url: d.appendingPathComponent("big.zip"))
        let e = try XCTUnwrap(z.entry("big.txt"))
        XCTAssertEqual(e.method, 8)
        XCTAssertLessThan(e.compressedSize, e.size / 3)
        XCTAssertEqual(try z.data(e), Data(text.utf8))
        XCTAssertThrowsError(try z.data(e, limit: 1000), "bigger than it may be")
    }

    // MARK: importing

    func testASlackExportComesInAsChannelsWithThreadsAndTimes() throws {
        var d = workspace()
        let (users, channels) = try SlackImport.read(zip: try file(TestZip.make(smallExport())))
        let plan = SlackImport.plan(d, me: 1, users: users, channels: channels)
        XCTAssertEqual(plan.matched("U1"), 2, "matched by email")
        XCTAssertEqual(plan.unmatched, ["U2"])
        XCTAssertEqual(plan.messageCount, 4, "the join notice isn't a message")
        let r = SlackImport.run(&d, plan: plan, me: 1, now: 1_800_000_000, newId: counter())
        XCTAssertEqual(r.channels, 2)
        XCTAssertEqual(r.messages, 4)
        let casper = try XCTUnwrap(d["members"]?.array?.first { $0["name"]?.string == "Casper Ghost" })
        XCTAssertEqual(casper["email"]?.string, "casper@example.com")
        XCTAssertEqual(casper["role"]?.string, "Member")
        XCTAssertEqual(casper["invited"]?.bool, false)
        let general = try XCTUnwrap(channel(d, "general"))
        let planMsg = try XCTUnwrap(general["messages"]?.array?.first { $0["ts"]?.int == 1_700_000_000 })
        XCTAssertEqual(planMsg["author"]?.uint, 2)
        XCTAssertEqual(planMsg["text"]?.string, "Plan for #random & the site (https://example.com), cc @Casper Ghost")
        XCTAssertEqual(planMsg["imported"]?.string, "slack:general:1700000000.000200")
        XCTAssertEqual(planMsg["replies"]?.array?.count, 1, "the reply is in its thread")
        XCTAssertEqual(planMsg["replies"]?[0]?["author"]?.uint, casper["id"]?.uint)
        XCTAssertEqual(planMsg["replies"]?[0]?["ts"]?.int, 1_700_000_100)
        let fileMsg = try XCTUnwrap(general["messages"]?.array?.first { $0["ts"]?.int == 1_700_000_200 })
        XCTAssertEqual(fileMsg["text"]?.string, "[spec.pdf] https://slack.example/spec", "files as links")
        XCTAssertEqual(general["last_read"]?.int, 1_800_000_000, "old messages coming in aren't unread")
        let random = try XCTUnwrap(channel(d, "random"))
        XCTAssertEqual(random["topic"]?.string, "")
        XCTAssertEqual(random["members"]?.array?.compactMap(\.uint), [2, 1])
        XCTAssertEqual(random["creator"]?.uint, 1)
        // the same export again adds nothing
        let again = SlackImport.plan(d, me: 1, users: users, channels: channels)
        XCTAssertTrue(again.unmatched.isEmpty, "Casper is a member now")
        let r2 = SlackImport.run(&d, plan: again, me: 1, newId: counter(5000))
        XCTAssertEqual(r2.channels, 0)
        XCTAssertEqual(r2.messages, 0)
    }

    func testPeopleNotAddedComeInUnderMyName() throws {
        var d = workspace()
        let (users, channels) = try SlackImport.read(zip: try file(TestZip.make(smallExport())))
        var plan = SlackImport.plan(d, me: 1, users: users, channels: channels)
        plan.assign["U1"] = .me
        plan.assign["U2"] = .me
        let before = d["members"]?.array?.count
        _ = SlackImport.run(&d, plan: plan, me: 1, newId: counter())
        XCTAssertEqual(d["members"]?.array?.count, before, "no one is added")
        let general = try XCTUnwrap(channel(d, "general"))
        let planMsg = try XCTUnwrap(general["messages"]?.array?.first { $0["ts"]?.int == 1_700_000_000 })
        XCTAssertEqual(planMsg["author"]?.uint, 1)
        XCTAssertTrue(planMsg["text"]?.string?.hasPrefix("Mia Park: Plan for") == true)
        XCTAssertEqual(d.at("extra.slack_under_me"), ["U1", "U2"], "my own choice")
        XCTAssertFalse(Sync.outgoing(d).serialized().contains("slack_under_me"), "and it stays on this device")
        // next time they are under my name again
        let again = SlackImport.plan(d, me: 1, users: users, channels: channels)
        XCTAssertEqual(again.assign["U1"], .me)
    }

    func testAPrivateChannelNeverPoursIntoAPublicOneOrGoesToEveryone() throws {
        var d = workspace()
        let users = [SlackUser(id: "U9", handle: "x", realName: "Xavier")]
        let channels = [
            SlackChannel(name: "general", isPrivate: true, members: ["U9"], messages: [SlackMsg(user: "U9", text: "secret", ts: "1700000000.000100")]),
        ]
        var plan = SlackImport.plan(d, me: 1, users: users, channels: channels)
        plan.assign["U9"] = .me
        let r = SlackImport.run(&d, plan: plan, me: 1, newId: counter())
        XCTAssertEqual(r.alone, ["general"])
        let made = try XCTUnwrap(d["channels"]?.array?.first { $0["private"]?.bool == true })
        XCTAssertEqual(made["name"]?.string, "general-private", "the public #general keeps its name")
        XCTAssertEqual(made["members"], [1], "only me")
        XCTAssertEqual(channel(d, "general")?["messages"]?.array?.count, 0, "nothing poured into the public one")
    }

    func testPeopleAreNotMergedByNameAndSameSecondMessagesAllComeIn() {
        var d = workspace()
        d["members"] = [
            ["id": 1, "name": "Me", "color": [1, 2, 3], "role": "Owner"],
            ["id": 5, "name": "Alex Kim", "color": [1, 2, 3], "role": "Member"],
            ["id": 6, "name": "Alex Kim", "color": [1, 2, 3], "role": "Admin"],
        ]
        let users = [SlackUser(id: "UA", realName: "Alex Kim"), SlackUser(id: "UB", realName: "Alex Kim")]
        let channels = [SlackChannel(name: "general", messages: [
            SlackMsg(user: "UA", text: "ok", ts: "1700000000.000100"),
            SlackMsg(user: "UB", text: "ok", ts: "1700000000.000200"),
        ])]
        let plan = SlackImport.plan(d, me: 1, users: users, channels: channels)
        XCTAssertEqual(plan.unmatched, ["UA", "UB"], "two members with that name: can't tell which")
        let r = SlackImport.run(&d, plan: plan, me: 1, newId: counter())
        XCTAssertEqual(r.messages, 2, "same second, both come in")
        XCTAssertEqual(d["members"]?.array?.count, 5)
        XCTAssertEqual(SlackImport.memberChoices(d["members"]?.array ?? []).map(\.label),
                       ["Me", "Alex Kim (Member) #0005", "Alex Kim (Admin)", "Alex Kim (Member) #1001", "Alex Kim (Member) #1003"])
    }

    func testAChangedMatchSticksAndADecisionIsStampedButAMatchIsNot() throws {
        var d = workspace()
        var meta = SyncMeta()
        Sync.stamp(d, &meta, now: 1_700_000_000_000)
        let (users, channels) = try SlackImport.read(zip: try file(TestZip.make(smallExport())))
        var plan = SlackImport.plan(d, me: 1, users: users, channels: channels)
        plan.assign["U2"] = .member(1)
        let r = SlackImport.run(&d, plan: plan, me: 1, newId: counter())
        XCTAssertEqual(d.at("extra.slack_map"), ["U1": 2, "U2": 1])
        XCTAssertEqual(r.carried, ["U1": 2], "matched by email: nobody's decision")
        XCTAssertEqual(d.at("extra.slack_carried"), ["U1"])
        // stamping after the import: the decision is stamped, the match isn't
        Sync.carryMapEntry(&meta, SlackImport.mapPath, "U1", .id(2))
        Sync.stamp(d, &meta, now: 1_700_000_001_000)
        XCTAssertNotNil(meta.values["extra.slack_map/U2"])
        XCTAssertNil(meta.values["extra.slack_map/U1"])
        let again = SlackImport.plan(d, me: 1, users: users, channels: channels)
        XCTAssertEqual(again.assign["U2"], .member(1), "the change sticks")
    }

    func testATeammatesStampedDecisionWinsOverMatching() {
        var d = workspace()
        d.set("extra.slack_map", ["U1": 1])
        d.set("extra.sync", ["values": ["extra.slack_map/U1": 1_700_000_000_000]])
        let users = [SlackUser(id: "U1", realName: "Mia Park", email: "mia@example.com")]
        let channels = [SlackChannel(name: "general", messages: [SlackMsg(user: "U1", text: "hi", ts: "1700000000.000100")])]
        let plan = SlackImport.plan(d, me: 1, users: users, channels: channels)
        XCTAssertEqual(plan.assign["U1"], .member(1), "not Someone Else, whose email it is")
        // an entry nobody decided is noted as carried when an import starts
        var e = workspace()
        e.set("extra.slack_map", ["U7": 2])
        SlackImport.noteCarried(&e)
        XCTAssertEqual(e.at("extra.slack_carried"), ["U7"])
        SlackImport.noteCarried(&d)
        XCTAssertNil(d.at("extra.slack_carried"))
    }

    func testMatchesFromAnOlderMacMoveIntoTheMap() {
        var d = workspace()
        d["members"] = [
            ["id": 1, "name": "Me", "color": [1, 2, 3], "role": "Owner", "slack_mine": ["UM"]],
            ["id": 2, "name": "Old", "color": [1, 2, 3], "role": "Member", "slack": ["UO", "UT"]],
            ["id": 3, "name": "Other", "color": [1, 2, 3], "role": "Member", "slack": ["UT"]],
        ]
        let users = [SlackUser(id: "UO", realName: "O"), SlackUser(id: "UM", realName: "M"), SlackUser(id: "UT", realName: "T")]
        let channels = [SlackChannel(name: "general", messages: [
            SlackMsg(user: "UO", text: "o", ts: "1"), SlackMsg(user: "UM", text: "m", ts: "2"), SlackMsg(user: "UT", text: "t", ts: "3"),
        ])]
        let plan = SlackImport.plan(d, me: 1, users: users, channels: channels)
        XCTAssertEqual(plan.assign["UO"], .member(2))
        XCTAssertEqual(plan.assign["UM"], .me, "an older version's under my name")
        XCTAssertEqual(plan.assign["UT"], .member(2), "the first list it is on")
        let r = SlackImport.run(&d, plan: plan, me: 1, newId: counter())
        XCTAssertEqual(d.at("extra.slack_map"), ["UO": 2], "one on two lists stays out of the map")
        XCTAssertEqual(r.carried, ["UO": 2])
        XCTAssertEqual(d.at("extra.slack_under_me"), ["UM"])
        XCTAssertEqual(channel(d, "general")?["messages"]?.array?.compactMap { $0["text"]?.string }, ["o", "M: m", "t"])
    }

    func testABigExportComesInAndAgainQuickly() {
        var d = workspace()
        let users = (0..<50).map { SlackUser(id: "U\($0)", realName: "Person \($0)") }
        var messages: [SlackMsg] = []
        var thread = ""
        for n in 0..<20_000 {
            let ts = "\(1_700_000_000 + n).000100"
            let reply = n % 4 == 3
            if !reply { thread = ts }
            messages.append(SlackMsg(user: "U\(n % 50)", text: "message \(n)", ts: ts, thread: reply ? thread : nil))
        }
        let channels = [SlackChannel(name: "big", members: users.map(\.id), messages: messages)]
        let started = Date()
        let first = SlackImport.plan(d, me: 1, users: users, channels: channels)
        let r = SlackImport.run(&d, plan: first, me: 1, newId: counter())
        XCTAssertEqual(r.messages, 20_000)
        let big = channel(d, "big")
        XCTAssertEqual(big?["messages"]?.array?.count, 15_000)
        XCTAssertEqual(big?["messages"]?[2]?["replies"]?[0]?["text"]?.string, "message 3")
        let members = d["members"]?.array?.count
        let again = SlackImport.plan(d, me: 1, users: users, channels: channels)
        let r2 = SlackImport.run(&d, plan: again, me: 1, newId: counter(1 << 40))
        XCTAssertEqual(r2.messages, 0)
        XCTAssertEqual(d["members"]?.array?.count, members)
        XCTAssertLessThan(Date().timeIntervalSince(started), 30, "two imports of 20,000 messages")
    }
}

/// The import through the client: only owners and admins, one edit, and
/// what reaches the server.
@MainActor
final class SlackClientTests: FakeServerTestCase {
    func testAnOwnerImportsAndItReachesTheServerWithMatchesUnstamped() async throws {
        var w = SampleWorkspace.make()
        w["members"] = [
            ["id": 1, "name": "Owner", "color": [1, 2, 3], "email": "owner@example.com", "role": "Owner"],
            ["id": 2, "name": "Mia", "color": [1, 2, 3], "email": "mia@example.com", "role": "Member"],
        ]
        let server = FakeServer(snapshot: w)
        let url = try await start(server)
        defer { server.stop() }
        let c = client(url, me: 1)
        await until("connected") { c.canEdit && c.state.isConnected }
        XCTAssertTrue(c.mayImportFromSlack)
        let users = [SlackUser(id: "U1", realName: "Mia Park", email: "MIA@example.com"), SlackUser(id: "U2", realName: "New Person")]
        let channels = [SlackChannel(name: "imported-here", members: ["U1", "U2"], messages: [
            SlackMsg(user: "U1", text: "hello", ts: "1700000000.000100"),
            SlackMsg(user: "U2", text: "hi", ts: "1700000001.000100", thread: "1700000000.000100"),
        ])]
        var plan = try XCTUnwrap(c.slackPlan(users: users, channels: channels))
        XCTAssertEqual(plan.matched("U1"), 2)
        plan.assign["U2"] = .new
        let lastId = c.settings.lastId
        let r = try XCTUnwrap(c.importSlack(plan))
        XCTAssertEqual(r.messages, 2)
        XCTAssertGreaterThan(c.settings.lastId, lastId, "the ids used are remembered")
        // matched by email: noted, not stamped; a new member made: noted too
        XCTAssertNil(c.syncMeta.values["extra.slack_map/U1"])
        XCTAssertNotNil(c.syncMeta.valueHashes["extra.slack_map/U1"])
        await until("pushed") {
            server.current.map { s in (s["channels"]?.array ?? []).contains { $0["name"]?.string == "imported-here" } } ?? false
        }
        let up = try XCTUnwrap(server.current)
        let ch = try XCTUnwrap(up["channels"]?.array?.first { $0["name"]?.string == "imported-here" })
        XCTAssertEqual(ch["messages"]?[0]?["imported"]?.string, "slack:imported-here:1700000000.000100")
        XCTAssertEqual(ch["messages"]?[0]?["replies"]?.array?.count, 1)
        XCTAssertEqual(up.at("extra.slack_map")?["U1"]?.uint, 2, "the match is shared")
        XCTAssertNil(up.at("extra.slack_carried"), "which matches were carried stays on this phone")
    }

    func testAMemberMayNotImport() async throws {
        var w = SampleWorkspace.make()
        w["members"] = [
            ["id": 1, "name": "Owner", "color": [1, 2, 3], "role": "Owner"],
            ["id": 2, "name": "Mia", "color": [1, 2, 3], "role": "Member"],
        ]
        let server = FakeServer(snapshot: w)
        let url = try await start(server)
        defer { server.stop() }
        let c = client(url, me: 2)
        await until("connected") { c.canEdit && c.state.isConnected }
        XCTAssertFalse(c.mayImportFromSlack)
        let plan = try XCTUnwrap(c.slackPlan(users: [], channels: [SlackChannel(name: "x", messages: [SlackMsg(user: "", text: "t", ts: "1")])]))
        XCTAssertNil(c.importSlack(plan))
        XCTAssertNil(c.data?["channels"]?.array?.first { $0["name"]?.string == "x" })
    }
}
