import XCTest
@testable import WorkboardKit
import WorkboardFakeServer

/// Settings > Tag manager and tag colours, as on the Mac (tag_manager_body
/// in src/app/menus/fields.rs, tag_color in src/widgets/paint.rs).
final class TagTests: XCTestCase {
    func tags(_ d: JSON, _ id: UInt64) -> [String] { (task(d, id)["tags"]?.array ?? []).compactMap(\.string) }

    func setTags(_ d: inout JSON, _ id: UInt64, _ tags: [String]) {
        d.updateItem(at: "tasks", id: id) { $0["tags"] = .array(tags.map { .string($0) }) }
    }

    /// 201: bug, ui; 202: ui, Urgent; 203 (archived): bug.
    func sample() -> JSON {
        var d = SampleWorkspace.make()
        setTags(&d, 201, ["bug", "ui"])
        setTags(&d, 202, ["ui", "urgent"])
        setTags(&d, 203, ["bug"])
        d.updateItem(at: "tasks", id: 203) { $0["archived"] = true }
        return d
    }

    func testTagsAreCountedOnEveryTaskAndListedByName() {
        let v = WorkspaceView(sample())
        XCTAssertEqual(v.tagCounts.map(\.tag), ["bug", "ui", "urgent"])
        XCTAssertEqual(v.tagCounts.map(\.count), [2, 2, 1], "an archived task's tags count too")
    }

    func testRenamingOntoAnotherTagMergesThem() {
        var d = sample()
        XCTAssertTrue(Edits.renameTag(&d, from: "urgent", to: "  Bug "))
        XCTAssertEqual(tags(d, 202), ["ui", "bug"], "lower case, trimmed")
        XCTAssertTrue(Edits.renameTag(&d, from: "ui", to: "bug"))
        XCTAssertEqual(tags(d, 201), ["bug"], "kept once, where it came first")
        XCTAssertEqual(tags(d, 202), ["bug"])
        XCTAssertEqual(WorkspaceView(d).tagCounts.map(\.tag), ["bug"])
        XCTAssertFalse(Edits.renameTag(&d, from: "bug", to: "   "), "a tag needs a name")
        XCTAssertFalse(Edits.renameTag(&d, from: "gone", to: "x"), "no task has it")
        XCTAssertFalse(Edits.renameTag(&d, from: "bug", to: "bug"))
    }

    func testDeletingATagTakesItFromEveryTask() {
        var d = sample()
        XCTAssertTrue(Edits.deleteTag(&d, "bug"))
        XCTAssertEqual(tags(d, 201), ["ui"])
        XCTAssertEqual(tags(d, 203), [], "the archived task's too")
        XCTAssertFalse(Edits.deleteTag(&d, "bug"))
    }

    func testTagColoursAreTheMacs() {
        XCTAssertEqual(Edits.tagColor("bug"), [0x00, 0x88, 0x44])
        XCTAssertEqual(Edits.tagColor("design"), [0x5f, 0x55, 0xee])
        XCTAssertEqual(Edits.tagColor("긴급"), [0xe1, 0x6b, 0x16], "by its UTF-8 bytes")
        XCTAssertEqual(Edits.tagColor("a very long tag name that wraps the hash around"), [0x0f, 0x9d, 0x9f])
        XCTAssertEqual(Edits.chipTextOnDark([0, 136, 68]), [127, 195, 161])
    }
}
