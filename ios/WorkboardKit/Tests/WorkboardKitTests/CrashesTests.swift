import XCTest
@testable import WorkboardKit
import WorkboardFakeServer

/// Crash reports: read from MetricKit, kept until the server has them, and
/// listed for owners and admins (crates/wb-net/src/crash.rs, server/src/crash.rs).
final class CrashesTests: FakeServerTestCase {
    func testTheWireMatchesTheServer() {
        for m: ClientMessage in [.crash(report: ["id": "a"]), .crashes, .crashGet(id: "a"), .crashRemove(id: "a")] {
            XCTAssertEqual(ClientMessage(text: m.text), m)
        }
        XCTAssertEqual(ClientMessage.crashRemove(id: "a").json, ["type": "crash_remove", "id": "a"])
        // as wb_net writes it
        let list = ServerMessage(text: #"{"type":"crash_list","crashes":[{"id":"0123456789abcdef","platform":"windows","version":"0.1.51","os":"Windows 11 (26100)","device":"x86_64","survived":false,"reason":"r","place":"p","count":3,"people":2,"first":5,"last":9}]}"#)
        guard case let .crashList(crashes) = list else { return XCTFail(list.text) }
        let g = CrashGroup(crashes[0])
        XCTAssertEqual(g?.count, 3)
        XCTAssertEqual(g?.people, 2)
        XCTAssertEqual(g?.last, 9)
        XCTAssertEqual(ServerMessage(text: #"{"type":"crash_kept","id":"a"}"#), .crashKept(id: "a"))
    }

    func testWhatPeopleWroteNeverGoesWithAnError() {
        XCTAssertEqual(CrashScrub.scrub(#"key "월급 "7%" 인상" isn't there"#), "key \"\u{2026}\" isn't there")
        XCTAssertEqual(CrashScrub.scrub("-[__NSCFString foo]: unrecognized selector"), "-[__NSCFString foo]: unrecognized selector")
        XCTAssertEqual(CrashScrub.scrub("no answer from https://wb.example.com for ann@team.io"), "no answer from \u{2026} for \u{2026}")
        XCTAssertEqual(CrashScrub.scrub("can't open /var/mobile/Containers/pay 2026.pdf"), "can't open ~/\u{2026}")
        XCTAssertEqual(CrashScrub.scrub("bad name 'secret pl"), "bad name '\u{2026}")
    }

    /// The document MetricKit gives for a crash.
    static let diagnostic = #"""
    {"version":"1.0.0","callStackTree":{"callStackPerThread":true,"callStacks":[
      {"threadAttributed":false,"callStackRootFrames":[{"binaryName":"libsystem_kernel.dylib","offsetIntoBinaryTextSegment":1}]},
      {"threadAttributed":true,"callStackRootFrames":[{"binaryUUID":"70B89F27-1634-3580-A695-57CDB41D7743","offsetIntoBinaryTextSegment":4660,"sampleCount":1,"binaryName":"libswiftCore.dylib","address":7170766264,
        "subFrames":[{"offsetIntoBinaryTextSegment":22136,"binaryName":"Workboard","address":1,
          "subFrames":[{"offsetIntoBinaryTextSegment":255,"binaryName":"Workboard","address":2}]}]}]}]},
     "diagnosticMetaData":{"appBuildVersion":"900","appVersion":"0.1.51","exceptionType":6,"exceptionCode":1,"signal":5,
       "osVersion":"iPhone OS 27.1 (24B91)","deviceType":"iPhone18,1","terminationReason":"Namespace SIGNAL, Code 5",
       "bundleIdentifier":"com.seojigwon.workboard","platformArchitecture":"arm64e"}}
    """#

    func testAReportFromMetricKit() throws {
        let data = Data(Self.diagnostic.utf8)
        let r = try XCTUnwrap(CrashReport(metricKit: data, at: Date(timeIntervalSince1970: 1_800_000_000)))
        XCTAssertEqual(r.reason, "EXC_BREAKPOINT (SIGTRAP)")
        XCTAssertEqual(r.place, "Workboard +0x5678")
        XCTAssertEqual(r.stack, "libswiftCore.dylib +0x1234\nWorkboard +0x5678\nWorkboard +0xff\n")
        XCTAssertEqual([r.platform, r.version, r.os, r.device], ["ios", "0.1.51", "iOS 27.1", "iPhone18,1"])
        XCTAssertEqual(r.at, 1_800_000_000_000)
        XCTAssertEqual(r.id.count, 16)
        XCTAssertEqual(CrashReport(metricKit: data, at: Date())?.id, r.id, "given twice, it is the same one")
        XCTAssertEqual(CrashReport(r.json), r)

        let thrown = Self.diagnostic.replacingOccurrences(of: #""signal":5,"#, with: #""signal":6,"objectiveCexceptionReason":{"exceptionName":"NSInvalidArgumentException","composedMessage":"no row 'Fire Bo'"},"#)
        XCTAssertEqual(CrashReport(metricKit: Data(thrown.utf8), at: Date())?.reason,
                       "EXC_BREAKPOINT (SIGABRT): NSInvalidArgumentException: no row '\u{2026}'")
        XCTAssertNil(CrashReport(metricKit: Data("nothing".utf8), at: Date()))
    }

    func testReportsWaitInAFileEach() {
        let store = CrashStore(storage: storage())
        XCTAssertEqual(store.waiting(), [])
        for i in 0..<25 { store.keep(CrashReport(id: "c\(i)", reason: "r", at: Int64(i))) }
        store.keep(CrashReport(id: "../x", at: 99))
        XCTAssertEqual(store.waiting().map(\.id), (5..<25).map { "c\($0)" }, "the newest")
        store.sent("c7")
        XCTAssertEqual(store.waiting().count, 19)
    }

    /// One that waited goes up at the welcome and leaves this phone; the
    /// owner sees it, opens it, and takes it off.
    func testACrashReachesTheOwnersList() async throws {
        let server = FakeServer(snapshot: SampleWorkspace.make())
        let url = try await start(server)
        defer { server.stop() }
        let s = storage()
        CrashStore(storage: s).keep(CrashReport(id: "one", version: "0.1.51", reason: "EXC_BREAKPOINT (SIGTRAP)", place: "Workboard +0x1", stack: "Workboard +0x1\n", at: 5))
        let a = SyncClient(storage: s, tokens: MemoryTokenStore())
        a.setMe(1)
        a.setServer(url)
        await until("the server has it") { server.crashReports.map(\.id) == ["one"] && a.crashStore.waiting().isEmpty }
        // (sent again, it counts once)
        a.crashStore.keep(CrashReport(id: "one", at: 5))
        a.sendCrashes()
        await until("let go again") { a.crashStore.waiting().isEmpty }
        XCTAssertEqual(server.crashReports.count, 1)
        a.askCrashes()
        await until("the list") { a.crashes?.count == 1 }
        let g = try XCTUnwrap(a.crashes?.first)
        XCTAssertEqual(g.reason, "EXC_BREAKPOINT (SIGTRAP)")
        a.askCrash(g.id)
        await until("its reports") { a.crashReports[g.id]?.count == 1 }
        XCTAssertTrue(g.text(a.crashReports[g.id] ?? []).contains("Workboard +0x1\n"))
        a.removeCrash(g.id)
        await until("taken off") { a.crashes == [] && server.crashReports.isEmpty }
    }
}
