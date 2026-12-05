// UI tests for shared screens in a huddle: someone's screen fills the
// stage with their name under it, opens full screen, turns on its side and
// closes again. They need a real LiveKit server and someone sharing, so they
// run only when asked (TEST_RUNNER_WB_SCREEN_SHARE=1 on xcodebuild test):
//
//   livekit-server --dev --bind 127.0.0.1 --bind <LAN address> --node-ip <LAN address>
//                    (the simulator can't reach media on 127.0.0.1; signalling stays there)
//   swift run wb-fake-server --port 18790 --livekit-dev       (from ios/WorkboardKit)
//   cargo run -p wb-voice --example screen_sharer -- --url ws://127.0.0.1:7880 \
//       --secret secret --room wb-301 --identity 2-mac --name "Alex Kim"
//
// Sharing from the iPhone goes through iOS's broadcast picker, which a UI
// test can't press; docs/ios-design.md says how that was checked.

import XCTest

final class ScreenShareUITests: WorkboardUITestCase {
    let server = "ws://127.0.0.1:18790"

    override func setUpWithError() throws {
        try XCTSkipUnless(ProcessInfo.processInfo.environment["WB_SCREEN_SHARE"] != nil, "needs livekit-server and the screen sharer (see the top of this file)")
        continueAfterFailure = false
    }

    func testSharedScreenFillsTheStageAndOpensFullScreen() {
        let a = launchFresh(["-wbOpen", "channel:301"], server: server)
        let huddle = a.buttons["huddleButton"]
        waitEnabled(huddle)
        huddle.tap()

        // Alex's screen on the stage, with the tiles in a strip under it
        let screen = a.descendants(matching: .any)["sharedScreen"]
        XCTAssertTrue(screen.waitForExistence(timeout: 30), "the shared screen is on the stage")
        XCTAssertEqual(screen.label, "Alex Kim's screen", "named after the sharer, as under it")
        XCTAssertTrue(a.descendants(matching: .any)["huddleTileStrip"].exists)

        // full screen, on its side and back
        a.buttons["openScreen"].firstMatch.tap()
        let large = a.descendants(matching: .any)["largeScreen"]
        XCTAssertTrue(large.waitForExistence(timeout: 5))
        XCTAssertTrue(a.navigationBars.staticTexts["Alex Kim's screen"].exists)
        a.buttons["rotateScreen"].tap()
        let wide = expectation(for: NSPredicate(format: "frame.size.width > frame.size.height"), evaluatedWith: large)
        wait(for: [wide], timeout: 5)
        a.buttons["screenDone"].tap()
        XCTAssertTrue(screen.waitForExistence(timeout: 5), "back on the huddle screen")
        XCTAssertTrue(a.buttons["callLeave"].isHittable, "upright again")

        // sharing your own screen starts from here (iOS's sheet takes it from there)
        XCTAssertEqual(a.buttons["callShareScreen"].label, "Share screen")
        XCTAssertFalse(a.descendants(matching: .any)["sharingScreen"].exists)

        a.buttons["callLeave"].tap()
    }
}
