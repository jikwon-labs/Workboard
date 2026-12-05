import XCTest
@testable import WorkboardKit
import WorkboardFakeServer

/// A space's Color & Icon, as on the Mac (SPACE_ICONS, space_glyph).
final class SpaceLookTests: XCTestCase {
    func space(_ d: JSON, _ id: UInt64) -> SpaceView { WorkspaceView(d).spaces.first { $0.id == id }! }

    func testTheChoicesAreTheMacs() {
        XCTAssertEqual(Edits.spaceIcons.count, 12)
        XCTAssertEqual(Edits.spaceIcons.first, "", "the letter first")
        XCTAssertEqual(Edits.spaceIcons[1], "★")
        XCTAssertEqual(Edits.spaceIcons.last, "■")
        XCTAssertEqual(Edits.spaceColors.count, Edits.statusPalette.count - 1)
        XCTAssertFalse(Edits.spaceColors.contains(Edits.statusPalette[0]), "not grey")
    }

    func testASpaceShowsItsSymbolElseItsFirstLetter() {
        XCTAssertEqual(Edits.spaceGlyph(name: "marketing", icon: ""), "M")
        XCTAssertEqual(Edits.spaceGlyph(name: "élan", icon: ""), "É")
        XCTAssertEqual(Edits.spaceGlyph(name: "", icon: ""), "S")
        XCTAssertEqual(Edits.spaceGlyph(name: "marketing", icon: "★"), "★")
    }

    func testPickingAnIconAndTheLetterAgain() {
        var d = SampleWorkspace.make()
        let id = WorkspaceView(d).spaces.first { $0.privateOwner == nil }!.id
        let name = space(d, id).name
        XCTAssertEqual(space(d, id).glyph, String(name.first!).uppercased())
        XCTAssertTrue(Edits.setSpaceIcon(&d, space: id, to: "♥"))
        XCTAssertEqual(space(d, id).icon, "♥")
        XCTAssertEqual(space(d, id).glyph, "♥")
        XCTAssertTrue(Edits.setSpaceIcon(&d, space: id, to: ""))
        XCTAssertEqual(d["spaces"]?.array?.first { $0["id"]?.uint == id }?["icon"], .string(""), "written as the Mac writes no icon")
        XCTAssertEqual(space(d, id).glyph, String(name.first!).uppercased())
        XCTAssertFalse(Edits.setSpaceIcon(&d, space: 999_999, to: "★"), "no such space")
    }
}
