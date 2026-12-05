// Settings > Workspace > Import from Slack: an owner picks a Slack export,
// points one person at "Import under my name", imports, and the messages are
// on the server. Files can't be picked from a UI test (the picker is another
// app), so the export is written here and named with -wbSlackZip.
// Needs the fake server with test-only HTTP:
//   swift run wb-fake-server --port 18789 --admin-http

import XCTest
import zlib

final class SlackImportUITests: WorkboardUITestCase {
    /// A Slack export, zipped as Slack does (stored entries): Sam Lee is a
    /// member here by email, Dana Cho isn't.
    func exportZip() throws -> URL {
        func json(_ v: Any) -> Data { try! JSONSerialization.data(withJSONObject: v) }
        let entries: [(String, Data)] = [
            ("users.json", json([
                ["id": "U1", "name": "sam", "real_name": "Sam Lee", "profile": ["email": "sam@example.com"]],
                ["id": "U2", "name": "dana", "real_name": "Dana Cho", "profile": ["email": "dana@example.com"]],
            ])),
            ("channels.json", json([
                ["id": "C1", "name": "general", "members": ["U1", "U2"]],
                ["id": "C2", "name": "slack-launch", "members": ["U1", "U2"]],
            ])),
            ("general/2024-10-27.json", json([
                ["type": "message", "user": "U1", "text": "Imported hello from Sam", "ts": "1730000000.000100"],
            ])),
            ("slack-launch/2024-10-28.json", json([
                ["type": "message", "user": "U2", "text": "Imported launch plan", "ts": "1730086400.000100"],
                ["type": "message", "user": "U1", "text": "Imported reply", "ts": "1730086500.000100", "thread_ts": "1730086400.000100"],
            ])),
        ]
        var out = Data(), central = Data()
        func le16(_ v: Int) -> Data { Data([UInt8(v & 0xFF), UInt8(v >> 8 & 0xFF)]) }
        func le32(_ v: UInt32) -> Data { Data((0..<4).map { UInt8(v >> (8 * $0) & 0xFF) }) }
        func add(_ to: inout Data, _ parts: [Data]) { for p in parts { to.append(p) } }
        for (name, body) in entries {
            let n = Data(name.utf8)
            let crc = body.withUnsafeBytes { UInt32(zlib.crc32(0, $0.bindMemory(to: Bytef.self).baseAddress, uInt($0.count))) }
            let offset = UInt32(out.count)
            let size = le32(UInt32(body.count))
            add(&out, [le32(0x0403_4b50), le16(20), le16(0x800), le16(0), le16(0), le16(0), le32(crc)])
            add(&out, [size, size, le16(n.count), le16(0), n, body])
            add(&central, [le32(0x0201_4b50), le16(20), le16(20), le16(0x800), le16(0), le16(0), le16(0), le32(crc)])
            add(&central, [size, size, le16(n.count), le16(0), le16(0), le16(0), le16(0), le32(0), le32(offset), n])
        }
        let cd = UInt32(out.count)
        out.append(central)
        add(&out, [le32(0x0605_4b50), le16(0), le16(0), le16(entries.count), le16(entries.count)])
        add(&out, [le32(UInt32(central.count)), le32(cd), le16(0)])
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("slack-export-\(UUID().uuidString).zip")
        try out.write(to: url)
        return url
    }

    func testAnOwnerImportsASlackExportFromSettings() throws {
        let zip = try exportZip()
        let a = launchApp(["-wbReset", "YES", "-wbServer", adminServer, "-wbMe", "1", "-wbOpen", "settings", "-wbSlackZip", zip.path])
        let start = a.buttons["slackImportButton"]
        XCTAssertTrue(reveal(start, in: a), "owners and admins see Import from Slack")
        start.tap()

        let counts = a.staticTexts["slackCounts"]
        XCTAssertTrue(counts.waitForExistence(timeout: 10), "the export is read")
        waitLabel(counts, contains: "2 channels and 3 messages")
        let sam = a.buttons["slackPerson-U1"]
        XCTAssertTrue(sam.waitForExistence(timeout: 5))
        waitLabel(sam, contains: "Sam Lee", timeout: 3)
        let dana = a.buttons["slackPerson-U2"]
        waitLabel(dana, contains: "New member", timeout: 3)

        // Dana's messages under my name instead
        dana.tap()
        let me = a.buttons["slackChoice-me"]
        XCTAssertTrue(me.waitForExistence(timeout: 5))
        XCTAssertTrue(a.buttons["slackChoice-new"].isSelected, "a new member was proposed")
        me.tap()
        waitLabel(a.buttons["slackPerson-U2"], contains: "Import under my name")

        a.buttons["slackImportNow"].tap()
        let done = a.descendants(matching: .any)["slackDone"].firstMatch
        XCTAssertTrue(done.waitForExistence(timeout: 10))
        waitLabel(done, contains: "Imported 3 messages into 2 channels.")
        a.buttons["slackDoneButton"].tap()

        // on the server: Sam's own message, Dana's under my name with hers in front
        let found = { (t: String) in self.admin(port: adminPort, "find?text=\(t.addingPercentEncoding(withAllowedCharacters: .alphanumerics)!)")["found"] as? Bool }
        let up = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in found("Imported hello from Sam") == true }, object: nil)
        XCTAssertEqual(XCTWaiter().wait(for: [up], timeout: 10), .completed)
        XCTAssertEqual(found("Dana Cho: Imported launch plan"), true)
        XCTAssertEqual(found("Imported reply"), true)
    }
}
