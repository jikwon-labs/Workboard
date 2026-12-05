import XCTest
@testable import WorkboardKit

/// Shared screens in a huddle laid out by the Mac app's rules
/// (src/app/huddle.rs, src/app/huddle/panel.rs).
final class HuddleScreensTests: XCTestCase {
    func testKeysMatchTheMacApp() {
        // screen_key / screen_owner in crates/wb-voice/src/lib.rs
        XCTAssertEqual(HuddleScreens.key("2-mac"), "2-mac#screen")
        XCTAssertEqual(HuddleScreens.owner(ofKey: "2-mac#screen"), "2-mac")
        XCTAssertEqual(HuddleScreens.owner(ofKey: HuddleScreens.key(HuddleSignals.me)), HuddleSignals.me)
        XCTAssertNil(HuddleScreens.owner(ofKey: "2-mac"), "a camera's key is no screen")
    }

    func testOthersScreensComeFirstAndYoursLast() {
        XCTAssertEqual(HuddleScreens.order(["3-pc", HuddleSignals.me, "2-mac"]), ["2-mac", "3-pc", HuddleSignals.me])
        XCTAssertEqual(HuddleScreens.order(["5-a", "12-b"]), ["12-b", "5-a"], "by identity, as the Mac sorts its keys")
        XCTAssertEqual(HuddleScreens.order(["7-me", "2-mac"], me: "7-me"), ["2-mac", "7-me"])
        XCTAssertEqual(HuddleScreens.order([]), [])
    }

    func testAPictureIsWideUntilItsSizeIsKnown() {
        XCTAssertEqual(HuddleScreens.aspect(width: nil, height: nil), 9.0 / 16.0)
        XCTAssertEqual(HuddleScreens.aspect(width: 0, height: 1080), 9.0 / 16.0)
        XCTAssertEqual(HuddleScreens.aspect(width: 1920, height: 1200), 0.625)
        XCTAssertEqual(HuddleScreens.aspect(width: 1179, height: 2556), 2556.0 / 1179.0, accuracy: 1e-9)
    }

    func testOneScreenFillsTheWidthWhenThereIsRoom() {
        // a wide screen on a phone held upright: as wide as the stage
        let s = HuddleScreens.sizes(aspects: [9.0 / 16.0], width: 360, height: 500, label: 18, gap: 8)
        XCTAssertEqual(s.count, 1)
        XCTAssertEqual(s[0].width, 360)
        XCTAssertEqual(s[0].height, 202.5)
    }

    func testATallScreenIsAsTallAsTheStageLetsIt() {
        // another iPhone's screen: its height decides, narrower than the stage
        let s = HuddleScreens.sizes(aspects: [2.0], width: 360, height: 500, label: 18, gap: 8)
        XCTAssertEqual(s[0].height, 482)
        XCTAssertEqual(s[0].width, 241)
    }

    func testScreensShareTheHeightEqually() {
        let s = HuddleScreens.sizes(aspects: [9.0 / 16.0, 9.0 / 16.0], width: 360, height: 300, label: 18, gap: 8)
        // (300 - 8) / 2 - 18 = 128 high each
        XCTAssertEqual(s.map(\.height), [128, 128])
        XCTAssertEqual(s[0].width, 128 * 16.0 / 9.0, accuracy: 1e-9)
        let total = s.reduce(0) { $0 + $1.height + 18 } + 8
        XCTAssertLessThanOrEqual(total, 300)
    }

    func testAScreenNeverShrinksAway() {
        // many screens in little room still get a picture 40 high
        let s = HuddleScreens.sizes(aspects: Array(repeating: 0.5625, count: 6), width: 360, height: 120, label: 18, gap: 8)
        XCTAssertTrue(s.allSatisfy { $0.height == 40 })
        XCTAssertTrue(HuddleScreens.sizes(aspects: [], width: 360, height: 500, label: 18, gap: 8).isEmpty)
        XCTAssertTrue(HuddleScreens.sizes(aspects: [0.5625], width: 0, height: 500, label: 18, gap: 8).isEmpty)
    }

    func testTheLargeViewFollowsTheScreensThatAreLeft() {
        let a = HuddleScreens.key("2-mac"), b = HuddleScreens.key("3-pc")
        XCTAssertEqual(HuddleScreens.shown(b, among: [a, b]), b, "still shared: stays")
        XCTAssertEqual(HuddleScreens.shown(a, among: [b]), b, "ended: the next one")
        XCTAssertNil(HuddleScreens.shown(a, among: []), "none left: the large view closes")
        XCTAssertEqual(HuddleScreens.shown(nil, among: [a, b]), a, "opened without a choice: the first")
    }
}
