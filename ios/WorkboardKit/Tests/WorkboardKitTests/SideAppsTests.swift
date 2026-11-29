import XCTest
@testable import WorkboardKit

/// Chat's Apps list, in the Mac sidebar's order (src/app/apps.rs).
final class SideAppsTests: XCTestCase {
    func testWebhooksThenCommandsThenKeys() {
        let general = ChannelView(["id": 301, "name": "general", "kind": "Channel", "members": [1], "messages": []])
        let hooks = [
            HookItem(["token": "t2", "kind": "out", "channel": 301, "name": "deploys"])!,
            HookItem(["token": "t1", "kind": "in", "channel": 301, "name": "CI"])!,
            HookItem(["token": "t3", "kind": "in", "channel": 999, "name": "Gone"])!,
        ]
        let commands = [CommandItem(["name": "weather"])!, CommandItem(["name": "deploy"])!]
        let keys = [McpKeyItem(id: 1, name: "Laptop", write: false, created: 0)]
        let apps = SideApps.list(hooks: hooks, commands: commands, keys: keys, channels: [general])
        XCTAssertEqual(apps.map(\.name), ["CI", "deploys", "/deploy", "/weather", "Laptop"])
        XCTAssertEqual(apps.map(\.kind), [.incoming, .outgoing, .command, .command, .mcp])
        XCTAssertEqual(apps[0].channel, 301)
        XCTAssertEqual(apps[0].channelName, "general")
        XCTAssertEqual(Set(apps.map(\.id)).count, apps.count)
    }
}
