import XCTest
@testable import WorkboardKit

/// The Mac app and the iPhone make the same thing of the same Slack export:
/// src/app/tests/slack.rs (slack_import_matches_the_golden) imports
/// src/app/tests/slack_golden/export into workspace.json for each of
/// scenarios.json and keeps what came out in expected.json. Here the same
/// folder is zipped (as Slack does, as Finder's Compress does, and as a
/// ZIP64 archive), read, matched and imported the iPhone's way, and every
/// part must come out the same: what was read, the matching, the channels,
/// messages, threads, members and new ids, the shared and personal match
/// lists, and a second import of the same export.
final class SlackGoldenTests: XCTestCase {
    var dir: URL {
        URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent()  // WorkboardKitTests
            .deletingLastPathComponent()  // Tests
            .deletingLastPathComponent()  // WorkboardKit
            .deletingLastPathComponent()  // ios
            .deletingLastPathComponent()  // repo
            .appendingPathComponent("src/app/tests/slack_golden")
    }

    var temp: [URL] = []

    override func tearDown() {
        for t in temp { try? FileManager.default.removeItem(at: t) }
    }

    func read(_ name: String) throws -> JSON {
        try JSON(parsing: Data(contentsOf: dir.appendingPathComponent(name)))
    }

    func tempDir() -> URL {
        let d = FileManager.default.temporaryDirectory.appendingPathComponent("wb-slack-\(UUID().uuidString)")
        try? FileManager.default.createDirectory(at: d, withIntermediateDirectories: true)
        temp.append(d)
        return d
    }

    // MARK: projections (the same fields as the Rust test writes)

    static func assignString(_ a: SlackAssign) -> String {
        switch a {
        case .member(let m): return "member:\(m)"
        case .new: return "new"
        case .me: return "me"
        }
    }

    static func planJSON(_ p: SlackPlan) -> JSON {
        func assigns(_ m: [String: SlackAssign]) -> JSON { .object(m.mapValues { .string(assignString($0)) }) }
        return [
            "people": .array(p.people.map(JSON.string)),
            "assign": assigns(p.assign),
            "proposed": assigns(p.proposed),
            "unmatched": .array(p.unmatched.map(JSON.string)),
            "shared": .array(p.sharedMembers.map { [.id($0.member), .array($0.people.map(JSON.string))] }),
            "messages": .int(Int64(p.messageCount)),
        ]
    }

    static func messageJSON(_ m: JSON) -> JSON {
        [
            "id": m["id"] ?? nil, "author": m["author"] ?? nil, "text": m["text"] ?? nil, "ts": m["ts"] ?? nil,
            "imported": m["imported"] ?? nil,
            "replies": .array((m["replies"]?.array ?? []).map(messageJSON)),
        ]
    }

    static func workspaceJSON(_ d: JSON) -> JSON {
        func list(_ path: String) -> JSON { .array((d.at(path)?.array ?? []).filter { $0.string != nil }) }
        return [
            "channels": .array((d["channels"]?.array ?? []).map { c in
                let msgs = c["messages"]?.array ?? []
                let newest = msgs.compactMap { $0["ts"]?.int }.max() ?? 0
                return [
                    "id": c["id"] ?? nil, "name": c["name"] ?? nil, "kind": c["kind"] ?? nil, "topic": c["topic"] ?? nil,
                    "private": .bool(c["private"]?.bool ?? false), "members": c["members"] ?? [],
                    "creator": .id(c["creator"]?.uint ?? 0), "read": .bool((c["last_read"]?.int ?? 0) >= newest),
                    "messages": .array(msgs.map(messageJSON)),
                ]
            }),
            "members": .array((d["members"]?.array ?? []).map { m in
                [
                    "id": m["id"] ?? nil, "name": m["name"] ?? nil, "display_name": .string(m["display_name"]?.string ?? ""),
                    "email": .string(m["email"]?.string ?? ""), "role": .string(m["role"]?.string ?? ""),
                    "invited": .bool(m["invited"]?.bool ?? false), "color": m["color"] ?? nil,
                ]
            }),
            "slack_map": d.at("extra.slack_map") ?? .object([:]),
            "slack_under_me": list("extra.slack_under_me"),
            "slack_not_under_me": list("extra.slack_not_under_me"),
            "slack_carried": list("extra.slack_carried"),
        ]
    }

    // MARK: zips of the export

    @discardableResult
    func run(_ tool: String, _ args: [String], in cwd: URL) throws -> Int32 {
        let p = Process()
        p.executableURL = URL(fileURLWithPath: tool)
        p.arguments = args
        p.currentDirectoryURL = cwd
        p.standardOutput = FileHandle.nullDevice
        p.standardError = FileHandle.nullDevice
        try p.run()
        p.waitUntilExit()
        return p.terminationStatus
    }

    /// The export as Slack zips it: its files at the top, deflated.
    func slackZip() throws -> URL {
        let out = tempDir().appendingPathComponent("slack.zip")
        XCTAssertEqual(try run("/usr/bin/zip", ["-r", "-X", "-q", out.path, "."], in: dir.appendingPathComponent("export")), 0)
        return out
    }

    // MARK: the test

    func testTheIPhoneImportsTheGoldenExportAsTheMacDoes() throws {
        let want = try read("expected.json")
        let start = try read("workspace.json")
        let scenarios = try read("scenarios.json").array ?? []
        let (users, channels) = try SlackImport.read(zip: try slackZip())

        let usersJSON: JSON = .array(users.map {
            ["id": .string($0.id), "handle": .string($0.handle), "real_name": .string($0.realName), "display": .string($0.display),
             "email": .string($0.email), "shown": .string($0.shown)]
        })
        XCTAssertEqual(usersJSON.serialized(), want["users"]?.serialized())
        let readJSON: JSON = .array(channels.map { c in
            ["name": .string(c.name), "topic": .string(c.topic), "private": .bool(c.isPrivate), "members": .array(c.members.map(JSON.string)),
             "messages": .array(c.messages.map { m in
                 ["user": .string(m.user), "name": .string(m.name), "text": .string(m.text), "ts": .string(m.ts),
                  "thread": m.thread.map(JSON.string) ?? .null,
                  "files": .array(m.files.map { [.string($0.name), .string($0.link)] })]
             })]
        })
        XCTAssertEqual(readJSON.array?.count, want["channels_read"]?.array?.count)
        for (got, exp) in zip(readJSON.array ?? [], want["channels_read"]?.array ?? []) {
            XCTAssertEqual(got.serialized(), exp.serialized(), "read #\(exp["name"]?.string ?? "")")
        }
        let choices: JSON = .array(SlackImport.memberChoices(start["members"]?.array ?? []).map { [.id($0.id), .string($0.label)] })
        XCTAssertEqual(choices.serialized(), want["member_choices"]?.serialized())

        let expected = want["scenarios"]?.array ?? []
        XCTAssertEqual(expected.count, scenarios.count)
        XCTAssertGreaterThan(expected.count, 1)
        for (s, exp) in zip(scenarios, expected) {
            let name = s["name"]?.string ?? ""
            var data = start
            let me = data["me"]?.uint ?? 0
            // ids as the Mac makes them in a workspace of its own: next_id + 1
            var next = data["next_id"]?.uint ?? 0
            let newId = { () -> UInt64 in
                next += 1
                return next
            }
            var plan = SlackImport.plan(data, me: me, users: users, channels: channels)
            for (sid, to) in s["assign"]?.object ?? [:] {
                switch to.string ?? "" {
                case "new": plan.assign[sid] = .new
                case "me": plan.assign[sid] = .me
                case let m: plan.assign[sid] = .member(UInt64(m.replacingOccurrences(of: "member:", with: ""))!)
                }
            }
            XCTAssertEqual(Self.planJSON(plan).serialized(), exp["plan"]?.serialized(), "\(name): plan")
            let r = SlackImport.run(&data, plan: plan, me: me, newId: newId)
            let result: JSON = ["channels": .int(Int64(r.channels)), "messages": .int(Int64(r.messages)), "alone": .array(r.alone.map(JSON.string))]
            XCTAssertEqual(result.serialized(), exp["result"]?.serialized(), "\(name): result")
            let got = Self.workspaceJSON(data)
            let wantWs = exp["workspace"] ?? nil
            for key in ["members", "slack_map", "slack_under_me", "slack_not_under_me", "slack_carried"] {
                XCTAssertEqual(got[key]?.serialized(), wantWs[key]?.serialized(), "\(name): \(key)")
            }
            XCTAssertEqual(got["channels"]?.array?.count, wantWs["channels"]?.array?.count, "\(name): channels")
            for (g, w) in zip(got["channels"]?.array ?? [], wantWs["channels"]?.array ?? []) {
                XCTAssertEqual(g.serialized(), w.serialized(), "\(name): #\(w["name"]?.string ?? "")")
            }
            // the same export again: matched by what the first import kept, nothing new
            let again = SlackImport.plan(data, me: me, users: users, channels: channels)
            XCTAssertEqual(Self.planJSON(again).serialized(), exp.at("again.plan")?.serialized(), "\(name): plan again")
            let r2 = SlackImport.run(&data, plan: again, me: me, newId: newId)
            let result2: JSON = [
                "plan": exp.at("again.plan") ?? nil,
                "channels": .int(Int64(r2.channels)), "messages": .int(Int64(r2.messages)), "alone": .array(r2.alone.map(JSON.string)),
            ]
            XCTAssertEqual(result2.serialized(), exp["again"]?.serialized(), "\(name): again")
        }
    }

    /// Finder's Compress puts the export in a folder of its own and adds
    /// __MACOSX; a ZIP64 archive and one with nothing compressed read the
    /// same as Slack's own zip.
    func testEveryKindOfZipOfTheExportReadsTheSame() throws {
        let want = try SlackImport.read(zip: try slackZip())
        XCTAssertFalse(want.channels.isEmpty)

        // Finder: "Slack export/..." with extended attributes kept in __MACOSX
        let parent = tempDir()
        let copy = parent.appendingPathComponent("Slack export")
        try FileManager.default.copyItem(at: dir.appendingPathComponent("export"), to: copy)
        XCTAssertEqual(try run("/usr/bin/xattr", ["-w", "com.apple.metadata:kMDItemWhereFroms", "slack", "users.json"], in: copy), 0)
        let finder = tempDir().appendingPathComponent("finder.zip")
        XCTAssertEqual(try run("/usr/bin/ditto", ["-c", "-k", "--sequesterRsrc", "--keepParent", copy.path, finder.path], in: parent), 0)
        let names = try ZipReader(url: finder).entries.map(\.name)
        XCTAssertTrue(names.contains("Slack export/users.json"))
        XCTAssertTrue(names.contains { $0.hasPrefix("__MACOSX/") }, "ditto kept the attributes aside")
        let fromFinder = try SlackImport.read(zip: finder)
        XCTAssertEqual(fromFinder.users, want.users)
        XCTAssertEqual(fromFinder.channels, want.channels)

        // ZIP64 records throughout, and stored (not compressed) entries
        let z64 = tempDir().appendingPathComponent("zip64.zip")
        XCTAssertEqual(try run("/usr/bin/zip", ["-r", "-X", "-q", "-fz", z64.path, "."], in: dir.appendingPathComponent("export")), 0)
        let stored = tempDir().appendingPathComponent("stored.zip")
        XCTAssertEqual(try run("/usr/bin/zip", ["-r", "-X", "-q", "-0", stored.path, "."], in: dir.appendingPathComponent("export")), 0)
        XCTAssertTrue(try ZipReader(url: stored).entries.allSatisfy { $0.method == 0 })
        for z in [z64, stored] {
            let got = try SlackImport.read(zip: z)
            XCTAssertEqual(got.users, want.users, z.lastPathComponent)
            XCTAssertEqual(got.channels, want.channels, z.lastPathComponent)
        }
    }
}
