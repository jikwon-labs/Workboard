import XCTest
@testable import WorkboardKit
import WorkboardFakeServer

/// MCP keys as the Mac app's Settings > MCP connections has them
/// (src/app/mcp_keys.rs, server/src/mcp.rs).
final class McpKeysTests: FakeServerTestCase {
    func testTheWireMatchesTheServer() {
        for m: ClientMessage in [.mcpKeys, .mcpKeyAdd(name: "Claude Code", write: true), .mcpKeyRemove(id: 7)] {
            XCTAssertEqual(ClientMessage(text: m.text), m)
        }
        XCTAssertEqual(ClientMessage.mcpKeyAdd(name: "C", write: false).json, ["type": "mcp_key_add", "name": "C", "write": false])
        XCTAssertEqual(ClientMessage.mcpKeyRemove(id: 7).json, ["type": "mcp_key_remove", "id": 7])
        let list = ServerMessage.mcpKeyList(keys: [["id": 3, "name": "C", "write": true, "created": 5]], token: "wbm_x")
        XCTAssertEqual(ServerMessage(text: list.text), list)
        // as wb_net writes it: no token when none was just made, used only once used
        let read = ServerMessage(text: #"{"type":"mcp_key_list","keys":[{"id":3,"name":"C","write":false,"created":5,"used":9}]}"#)
        XCTAssertEqual(read, .mcpKeyList(keys: [["id": 3, "name": "C", "write": false, "created": 5, "used": 9]], token: nil))
        let k = McpKeyItem(["id": 3, "name": "C", "created": 5])
        XCTAssertEqual(k, McpKeyItem(id: 3, name: "C", write: false, created: 5, used: nil))
    }

    func testTheAddressAndTheClaudeCodeLine() {
        XCTAssertEqual(ServerAddress.httpAddress("https://wb.example.com/w/ab12", path: "/mcp"), "https://wb.example.com/w/ab12/mcp")
        XCTAssertEqual(McpKeys.claudeCommand(address: "https://wb.example.com/mcp", key: "wbm_1"),
                       #"claude mcp add --transport http workboard https://wb.example.com/mcp --header "Authorization: Bearer wbm_1""#)
    }

    func testTheCodexSettings() {
        XCTAssertEqual(McpKeys.codexSettings(address: "https://wb.example.com/mcp", key: "wbm_1"),
                       "[mcp_servers.workboard]\nurl = \"https://wb.example.com/mcp\"\nhttp_headers = { Authorization = \"Bearer wbm_1\" }")
    }

    /// Asked for after welcome; a new key's secret comes once; turning one off takes it away.
    func testKeysAreMadeAndTurnedOff() async throws {
        let server = FakeServer(snapshot: SampleWorkspace.make())
        let url = try await start(server)
        defer { server.stop() }
        let a = client(url, me: 1)
        await until("the keys list") { a.mcpKeys != nil }
        XCTAssertEqual(a.mcpKeys, [])
        XCTAssertTrue(a.addMcpKey(name: " Claude Code ", write: true))
        await until("the new key") { a.mcpSecret != nil }
        XCTAssertTrue(a.mcpSecret?.hasPrefix("wbm_") ?? false)
        XCTAssertEqual(a.mcpKeys?.map(\.name), ["Claude Code"])
        XCTAssertEqual(a.mcpKeys?.first?.write, true)
        let id = try XCTUnwrap(a.mcpKeys?.first?.id)
        a.mcpSecret = nil
        a.removeMcpKey(id)
        XCTAssertEqual(a.mcpKeys, [], "gone at once")
        a.askMcpKeys()
        await until("the server's empty list") { a.mcpKeys == [] && !server.mcpKeys.isEmpty && server.mcpKeys.values.allSatisfy(\.isEmpty) }
        XCTAssertNil(a.mcpSecret, "a list without a new key keeps none")
    }
}
