import XCTest
@testable import WorkboardKit

final class DocTableTests: XCTestCase {
    func testTheMacsTemplateReadsAndWritesBackTheSame() {
        let t = DocTable(lines: DocTable.template.components(separatedBy: "\n"))
        XCTAssertTrue(t.header)
        XCTAssertEqual(t.rows, [["Column 1", "Column 2", "Column 3"], ["", "", ""]])
        XCTAssertEqual(t.markdown, DocTable.template)
    }

    func testLinesReadAsTheMacDrawsThem() {
        // outer pipes optional, cells trimmed, short rows filled in, an
        // underline only below the first line makes a header
        let t = DocTable(lines: ["| Name | Owner |", "|:---|---:|", "Plan | Sam", "| Ship |"])
        XCTAssertTrue(t.header)
        XCTAssertEqual(t.rows, [["Name", "Owner"], ["Plan", "Sam"], ["Ship", ""]])
        let plain = DocTable(lines: ["| a | b |", "| c | d |"])
        XCTAssertFalse(plain.header)
        XCTAssertEqual(plain.markdown, "| a | b |\n| c | d |")
    }

    func testRowsAndColumnsComeAndGo() {
        var t = DocTable(lines: DocTable.template.components(separatedBy: "\n"))
        t.set(1, 0, "Plan")
        t.addRow(at: 2)
        t.set(2, 1, "Sam")
        t.addColumn(at: 3)
        XCTAssertEqual(t.rows[0], ["Column 1", "Column 2", "Column 3", "Column 4"])
        XCTAssertEqual(t.markdown, "| Column 1 | Column 2 | Column 3 | Column 4 |\n| --- | --- | --- | --- |\n| Plan |  |  |  |\n|  | Sam |  |  |")
        t.removeColumn(1)
        t.removeRow(2)
        XCTAssertEqual(t.rows, [["Column 1", "Column 3", "Column 4"], ["Plan", "", ""]])
        t.addRow(at: 0)
        XCTAssertEqual(t.rows[0], ["", "", ""])
        // the last row and column stay
        var one = DocTable(rows: [["x"]])
        one.removeRow(0)
        one.removeColumn(0)
        XCTAssertEqual(one.rows, [["x"]])
    }

    func testAPipeOrLineBreakTypedInACellDoesNotSplitIt() {
        var t = DocTable(rows: [["a", "b"]], header: false)
        t.set(0, 0, "x | y\nz")
        XCTAssertEqual(t.markdown, "| x \u{FF5C} y z | b |")
        XCTAssertEqual(DocTable(lines: [t.markdown]).rows, [["x \u{FF5C} y z", "b"]])
    }

    func testBlocksAreRunsOfTableLinesOutsideCode() {
        let text = "# Plan\n| a | b |\n| --- | --- |\n| 1 | 2 |\n\n```\n| not | a table |\n```\n> | quote\n  | c |"
        let blocks = DocTable.blocks(in: text)
        XCTAssertEqual(blocks.map(\.lines), [1..<4, 9..<10])
        XCTAssertEqual(blocks[0].table.rows, [["a", "b"], ["1", "2"]])
        XCTAssertEqual(DocTable.block(in: text, atUTF16: 10)?.lines, 1..<4)
        XCTAssertNil(DocTable.block(in: text, atUTF16: 2))
        var t = blocks[0].table
        t.addRow(at: 2)
        XCTAssertEqual(DocTable.replacing(blocks[0].lines, in: text, with: t).components(separatedBy: "\n")[1...4],
                       ["| a | b |", "| --- | --- |", "| 1 | 2 |", "|  |  |"])
    }

    func testATableEditedIsFoundAgainAfterTheDocChanged() {
        let text = "a\n| x | y |\n| --- | --- |\nb"
        let block = DocTable.blocks(in: text)[0]
        XCTAssertEqual(DocTable.find(block, in: text), 1..<3)
        XCTAssertEqual(DocTable.find(block, in: "new line\n" + text), 2..<4, "moved down by a line written above it")
        XCTAssertNil(DocTable.find(block, in: "a\n| x | z |\n| --- | --- |\nb"), "changed meanwhile")
        XCTAssertEqual(DocTable.removing(1..<3, in: text), "a\nb")
    }

    func testANewTableGoesOnLinesOfItsOwn() {
        let (t1, l1) = DocTable.inserting(in: "intro", atUTF16: 5)
        XCTAssertEqual(t1, "intro\n" + DocTable.template)
        XCTAssertEqual(l1, 1..<4)
        let (t2, l2) = DocTable.inserting(in: "a\nb", atUTF16: 2)
        XCTAssertEqual(t2, "a\n" + DocTable.template + "\nb")
        XCTAssertEqual(l2, 1..<4)
        XCTAssertEqual(DocTable.blocks(in: t2).first?.table.markdown, DocTable.template)
    }

    // the "/" menu (src/app/docs.rs SLASH, keep_cursor, doc_slash_menu)
    func testSlashAtTheStartOfALineOpensTheMenuAndFilters() {
        XCTAssertEqual(DocFormat.slash(in: "intro\n/he", cursor: 9)?.at, 6)
        XCTAssertEqual(DocFormat.slash(in: "intro\n/he", cursor: 9)?.query, "he")
        XCTAssertNil(DocFormat.slash(in: "and/or", cursor: 6), "only at the start of a line")
        XCTAssertNil(DocFormat.slash(in: "/" + String(repeating: "x", count: 25), cursor: 26))
        XCTAssertEqual(DocFormat.slashChoices("").count, 11)
        XCTAssertEqual(DocFormat.slashChoices("head"), [.heading1, .heading2, .heading3])
        XCTAssertEqual(DocFormat.slashChoices("LIST"), [.bullet, .numbered, .checklist])
        XCTAssertEqual(DocFormat.slashChoices("표", name: { $0 == .table ? "표" : $0.label }), [.table])
        XCTAssertTrue(DocFormat.slashChoices("zzz").isEmpty)
    }

    func testPickingACommandDropsWhatWasTyped() {
        let (t1, s1, tb1) = DocFormat.applySlash(.heading2, to: "intro\n/hea", at: 6, cursor: 10)
        XCTAssertEqual(t1, "intro\n## ")
        XCTAssertEqual(s1, NSRange(location: 9, length: 0))
        XCTAssertNil(tb1)
        XCTAssertEqual(DocFormat.applySlash(.checklist, to: "/", at: 0, cursor: 1).text, "- [ ] ")
        XCTAssertEqual(DocFormat.applySlash(.divider, to: "/div\nend", at: 0, cursor: 4).text, "---\n\nend")
        let (t2, _, tb2) = DocFormat.applySlash(.table, to: "intro\n/table", at: 6, cursor: 12)
        XCTAssertEqual(t2, "intro\n" + DocTable.template)
        XCTAssertEqual(tb2, 1..<4)
        XCTAssertEqual(DocFormat.applySlash(.subPage, to: "a\n/sub", at: 2, cursor: 6).text, "a\n")
    }

    func testTickingInTheReaderChangesOnlyThatLine() {
        let text = "- [ ] one\n  - [X] two\n[ ] old\nplain"
        XCTAssertEqual(DocFormat.toggleCheck(text, line: 0), "- [x] one\n  - [X] two\n[ ] old\nplain")
        XCTAssertEqual(DocFormat.toggleCheck(text, line: 1), "- [ ] one\n  - [ ] two\n[ ] old\nplain")
        XCTAssertEqual(DocFormat.toggleCheck(text, line: 2), "- [ ] one\n  - [X] two\n[x] old\nplain")
        XCTAssertEqual(DocFormat.toggleCheck(text, line: 3), text)
        XCTAssertEqual(DocFormat.toggleCheck(text, line: 9), text)
    }

    func testTableLinesAreDrawnInACodeFontWhileEditing() {
        let runs = DocFormat.runs("x\n| a | b |")
        XCTAssertTrue(runs.contains(DocFormat.Run(.table, NSRange(location: 2, length: 9))))
    }
}
