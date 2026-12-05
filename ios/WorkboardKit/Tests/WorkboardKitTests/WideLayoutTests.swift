import XCTest
@testable import WorkboardKit

final class WideLayoutTests: XCTestCase {
    /// Lists are upper case, what opens from them lower case.
    let split = SplitPath<String>(fallback: "INBOX") { $0 == $0.uppercased() }

    func testSplitPutsListsInTheMiddleAndTheRestOnTheRight() {
        XCTAssertEqual(split.split(["CHATS", "channel", "thread"]).list, ["CHATS"])
        XCTAssertEqual(split.split(["CHATS", "channel", "thread"]).detail, ["channel", "thread"])
        XCTAssertEqual(split.split(["SPACE", "LIST", "task"]).list, ["SPACE", "LIST"])
        // a list opened from a task stays on the right
        XCTAssertEqual(split.split(["SPACE", "task", "LIST"]).detail, ["task", "LIST"])
        // nothing open, or a task alone: the fallback list in the middle
        XCTAssertEqual(split.split([]).list, ["INBOX"])
        XCTAssertEqual(split.split([]).detail, [])
        XCTAssertEqual(split.split(["task"]).list, ["INBOX"])
        XCTAssertEqual(split.split(["task"]).detail, ["task"])
    }

    func testPushingDependsOnTheColumn() {
        let path = ["CHATS", "channel", "thread"]
        // the iPhone and the right column go one deeper
        XCTAssertEqual(split.push("task", from: .single, onto: path), path + ["task"])
        XCTAssertEqual(split.push("task", from: .detail, onto: path), path + ["task"])
        // a row in the middle replaces the right column
        XCTAssertEqual(split.push("other", from: .content, onto: path), ["CHATS", "other"])
        // a list from the middle stacks in the middle and clears the right
        XCTAssertEqual(split.push("LIST", from: .content, onto: ["SPACE", "task"]), ["SPACE", "LIST"])
        // the sidebar starts over
        XCTAssertEqual(split.push("DOCS", from: .sidebar, onto: path), ["DOCS"])
        // from the fallback list
        XCTAssertEqual(split.push("task", from: .content, onto: []), ["INBOX", "task"])
    }

    func testTheMiddleColumnsStack() {
        // a link in the middle to a conversation: it replaces the right column
        XCTAssertEqual(split.settingContent(["channel2"], in: ["CHATS", "channel", "thread"]), ["CHATS", "channel2"])
        // a link to a list: pushed in the middle, the right column cleared
        XCTAssertEqual(split.settingContent(["LIST"], in: ["SPACE", "task"]), ["SPACE", "LIST"])
        // back in the middle
        XCTAssertEqual(split.settingContent([], in: ["SPACE", "LIST", "task"]), ["SPACE"])
        // the same stack set again keeps the right column
        XCTAssertEqual(split.settingContent(["LIST"], in: ["SPACE", "LIST", "task"]), ["SPACE", "LIST", "task"])
        // a list link and a task at once (one set)
        XCTAssertEqual(split.settingContent(["LIST", "task"], in: ["SPACE"]), ["SPACE", "LIST", "task"])
    }

    func testTheRightColumnsStack() {
        XCTAssertEqual(split.settingDetail(["channel", "thread"], in: ["CHATS", "channel"]), ["CHATS", "channel", "thread"])
        XCTAssertEqual(split.settingDetail([], in: ["CHATS", "channel"]), ["CHATS"])
        XCTAssertEqual(split.settingDetail(["task"], in: []), ["INBOX", "task"])
    }

    func testForwardBringsBackWhatBackTook() {
        var h = RouteHistory<String>()
        h.changed(from: ["a", "b", "c"], to: ["a", "b"])
        h.changed(from: ["a", "b"], to: ["a"])
        XCTAssertEqual(h.forward, ["b", "c"])
        XCTAssertEqual(h.forwardPath(from: ["a"]), ["a", "b"])
        // going forward uses it up
        h.changed(from: ["a"], to: ["a", "b"])
        XCTAssertEqual(h.forward, ["c"])
        // going somewhere else forgets it
        h.changed(from: ["a", "b"], to: ["a", "b", "x"])
        XCTAssertEqual(h.forward, [])
        XCTAssertNil(h.forwardPath(from: ["a"]))
        // a jump (a notification) forgets it too
        h.changed(from: ["a", "b", "x"], to: ["a", "b"])
        h.changed(from: ["a", "b"], to: ["q"])
        XCTAssertEqual(h.forward, [])
    }

    func testTheShortcutsAreTheMacs() {
        let all = KeyCommands.all
        // no key does two things
        let combos = all.map { "\($0.modifiers.rawValue)-\($0.key)" }
        XCTAssertEqual(Set(combos).count, combos.count)
        func has(_ key: Character, _ m: KeyCommand.Modifiers, _ a: KeyCommand.Action) {
            XCTAssertTrue(all.contains { $0.key == key && $0.modifiers == m && $0.action == a }, "\(m.rawValue) \(key)")
        }
        // the Mac's table (src/app/menus/prefs.rs shortcuts_body)
        has("k", .command, .quickFind)
        has("j", .command, .quickFind)
        has("n", .command, .newTask)
        has("g", .command, .newMessage)
        has("\\", .command, .toggleSidebar)
        has("[", .command, .back)
        has("]", .command, .forward)
        has(",", .command, .settings)
        has("1", .control, .place(0))
        has("9", .control, .place(8))
        has("1", .command, .priority(1))
        has("4", .command, .priority(4))
        has("0", .command, .priority(0))
        has("f", .command, .find)
        XCTAssertEqual(KeyCommands.command(for: .quickFind)?.key, "k")
    }

    func testLettersActOnlyWhenNothingTakesText() {
        let all = KeyCommands.all + KeyCommands.letters
        let combos = all.map { "\($0.modifiers.rawValue)-\($0.key)" }
        XCTAssertEqual(Set(combos).count, combos.count)
        // the Mac's single keys: T, Option+T, R, N, P
        func letter(_ key: Character, _ m: KeyCommand.Modifiers, _ a: KeyCommand.Action) {
            XCTAssertTrue(KeyCommands.letters.contains { $0.key == key && $0.modifiers == m && $0.action == a }, "\(key)")
        }
        letter("t", [], .newTask)
        letter("t", .option, .newTask)
        letter("r", [], .newReminder)
        letter("n", [], .notepad)
        letter("p", [], .notepad)
        // nothing taking text: all of them
        XCTAssertEqual(KeyCommands.active(typing: false).count, all.count)
        // typing in a box: no key that types a character is taken
        let typing = KeyCommands.active(typing: true)
        XCTAssertFalse(typing.contains { $0.modifiers.isEmpty || $0.modifiers == .option || $0.modifiers == .shift })
        XCTAssertTrue(typing.allSatisfy { $0.modifiers.contains(.command) || $0.modifiers.contains(.control) })
        // Cmd and Ctrl shortcuts still work while typing
        XCTAssertTrue(typing.contains { $0.action == .newTask && $0.key == "n" })
        XCTAssertTrue(typing.contains { $0.action == .place(0) })
        XCTAssertTrue(typing.contains { $0.action == .find })
        XCTAssertFalse(typing.contains { $0.action == .newReminder || $0.action == .notepad })
        // the Cmd+N task comes first for the menu's title
        XCTAssertEqual(KeyCommands.command(for: .newTask)?.key, "n")
        XCTAssertEqual(KeyCommands.command(for: .notepad)?.key, "n")
    }

    func testTheNotepadKeyOpensAndCloses() {
        XCTAssertEqual(KeyCommands.togglingNotepad("NOTE", in: ["CHATS", "channel"]), ["CHATS", "channel", "NOTE"])
        XCTAssertEqual(KeyCommands.togglingNotepad("NOTE", in: ["CHATS", "channel", "NOTE"]), ["CHATS", "channel"])
        XCTAssertEqual(KeyCommands.togglingNotepad("NOTE", in: []), ["NOTE"])
    }

    func testHuddleTilesFitTheWidth() {
        // an iPhone: two side by side, as before, however many people
        XCTAssertEqual(HuddleTiles.layout(count: 1, width: 358, height: 500, gap: 12).columns, 2)
        XCTAssertEqual(HuddleTiles.layout(count: 6, width: 358, height: 500, gap: 12).columns, 2)
        XCTAssertEqual(HuddleTiles.layout(count: 6, width: 358, height: 500, gap: 12).tile, 173, accuracy: 0.5)
        // a wide window: as many as fit, no more than there are people
        XCTAssertEqual(HuddleTiles.layout(count: 3, width: 1000, height: 0, gap: 12).columns, 3)
        XCTAssertEqual(HuddleTiles.layout(count: 12, width: 1000, height: 0, gap: 12).columns, 6)
        // two people in a wide, short window: no taller than the window
        let two = HuddleTiles.layout(count: 2, width: 1100, height: 600, gap: 12)
        XCTAssertEqual(two.columns, 2)
        XCTAssertEqual(two.tile, 450, accuracy: 0.5)
        // a very narrow panel: one column
        XCTAssertEqual(HuddleTiles.layout(count: 3, width: 200, height: 0, gap: 12).columns, 1)
    }
}
