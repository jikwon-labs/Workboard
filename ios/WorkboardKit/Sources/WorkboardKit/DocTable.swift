// Tables in a doc. The Mac keeps them as Markdown table lines in the doc's
// text ("| a | b |", a "| --- | --- |" line under the header) and draws
// each run of lines starting with "|" (outside ``` blocks) as one table
// (src/app/docs.rs line_kinds, draw_table, TABLE_TEMPLATE). The iPhone
// reads and writes the same lines; its table editor changes cells, rows
// and columns and writes the run back in their place.

import Foundation

public struct DocTable: Hashable, Sendable {
    /// The cells, row by row; every row has `columns` cells.
    public var rows: [[String]]
    /// The first row is a header (a "| --- |" line under it).
    public var header: Bool

    public init(rows: [[String]], header: Bool = true) {
        self.rows = rows
        self.header = header
        pad()
    }

    /// The Mac's "Add new > Table": an empty three-column table.
    public static let template = "| Column 1 | Column 2 | Column 3 |\n| --- | --- | --- |\n|  |  |  |"

    public var columns: Int { rows.map(\.count).max() ?? 0 }

    /// Reads a run of table lines as the Mac draws them: the cells between
    /// the "|"s, trimmed; a line of only dashes and colons is the header's
    /// underline (a header when it is the second line) and no row.
    public init(lines: [String]) {
        var rows: [[String]] = []
        var header = false
        for (i, line) in lines.enumerated() {
            let cells = Self.cells(line)
            if cells.allSatisfy({ !$0.isEmpty && $0.allSatisfy { $0 == "-" || $0 == ":" } }) {
                if i == 1 { header = true }
                continue
            }
            rows.append(cells)
        }
        self.init(rows: rows, header: header)
    }

    /// One line's cells: what is between its "|"s (the outer ones dropped).
    static func cells(_ line: String) -> [String] {
        var t = Substring(line.trimmingCharacters(in: .whitespaces))
        while t.first == "|" { t = t.dropFirst() }
        while t.last == "|" { t = t.dropLast() }
        return t.split(separator: "|", omittingEmptySubsequences: false).map { $0.trimmingCharacters(in: .whitespaces) }
    }

    private mutating func pad() {
        let n = columns
        for r in rows.indices where rows[r].count < n {
            rows[r] += Array(repeating: "", count: n - rows[r].count)
        }
    }

    /// The table as Markdown lines, the way the Mac writes them: "| a | b |"
    /// with "|  |" for an empty cell, the header underlined "| --- |". A
    /// "|" or line break typed in a cell would split it, so they become
    /// "｜" and a space.
    public var markdown: String {
        func line(_ cells: [String]) -> String {
            "| " + cells.map(Self.clean).joined(separator: " | ") + " |"
        }
        var out: [String] = []
        for (i, r) in rows.enumerated() {
            out.append(line(r))
            if i == 0 && header { out.append(line(Array(repeating: "---", count: columns))) }
        }
        return out.joined(separator: "\n")
    }

    static func clean(_ cell: String) -> String {
        cell.replacingOccurrences(of: "|", with: "\u{FF5C}")
            .components(separatedBy: .newlines).joined(separator: " ")
            .trimmingCharacters(in: .whitespaces)
    }

    // MARK: changes

    public mutating func set(_ row: Int, _ col: Int, _ text: String) {
        guard rows.indices.contains(row), rows[row].indices.contains(col) else { return }
        rows[row][col] = text
    }

    /// An empty row put in at `at` (the row count: at the end).
    public mutating func addRow(at: Int) {
        let i = min(max(at, 0), rows.count)
        rows.insert(Array(repeating: "", count: max(columns, 1)), at: i)
    }

    /// Takes row `at` out; the last row stays (a table has one at least).
    public mutating func removeRow(_ at: Int) {
        guard rows.count > 1, rows.indices.contains(at) else { return }
        rows.remove(at: at)
    }

    /// An empty column put in at `at` (the column count: at the right).
    /// A header row names it "Column N", as the Mac's new table does.
    public mutating func addColumn(at: Int) {
        let i = min(max(at, 0), columns)
        let n = columns + 1
        for r in rows.indices {
            rows[r].insert(r == 0 && header ? "Column \(n)" : "", at: i)
        }
    }

    /// Takes column `at` out; the last column stays.
    public mutating func removeColumn(_ at: Int) {
        guard columns > 1, at >= 0, at < columns else { return }
        for r in rows.indices { rows[r].remove(at: at) }
    }

    // MARK: tables in a doc's text

    /// A table in a doc's text: its lines (indexes of the text's lines,
    /// split at "\n") and what they say.
    public struct Block: Hashable, Sendable {
        public let lines: Range<Int>
        public let table: DocTable
    }

    /// Whether each line of `text` is a table line, as the Mac's line_kinds
    /// tells: outside ``` blocks, starting with "|" (spaces before it
    /// allowed), and not a heading or quote.
    static func tableLines(_ lines: [String]) -> [Bool] {
        var inCode = false
        return lines.map { line in
            let t = line.drop { $0 == " " || $0 == "\t" }
            if t.hasPrefix("```") { inCode.toggle(); return false }
            if inCode { return false }
            if line.hasPrefix("# ") || line.hasPrefix("## ") || line.hasPrefix("### ") || line.hasPrefix("> ") { return false }
            return t.hasPrefix("|")
        }
    }

    /// The tables in a doc's text, top to bottom.
    public static func blocks(in text: String) -> [Block] {
        let lines = text.components(separatedBy: "\n")
        let marks = tableLines(lines)
        var out: [Block] = []
        var i = 0
        while i < lines.count {
            guard marks[i] else { i += 1; continue }
            var j = i
            while j < lines.count && marks[j] { j += 1 }
            out.append(Block(lines: i..<j, table: DocTable(lines: Array(lines[i..<j]))))
            i = j
        }
        return out
    }

    /// The table holding the character at UTF-16 offset `at` (where a
    /// UITextView's cursor is), if any.
    public static func block(in text: String, atUTF16 at: Int) -> Block? {
        let ns = text as NSString
        let upTo = ns.substring(to: min(max(at, 0), ns.length))
        let line = upTo.components(separatedBy: "\n").count - 1
        return blocks(in: text).first { $0.lines.contains(line) }
    }

    /// `text` with the lines `lines` swapped for `table`'s Markdown.
    public static func replacing(_ lines: Range<Int>, in text: String, with table: DocTable) -> String {
        var all = text.components(separatedBy: "\n")
        guard lines.lowerBound >= 0, lines.upperBound <= all.count else { return text }
        all.replaceSubrange(lines, with: table.markdown.components(separatedBy: "\n"))
        return all.joined(separator: "\n")
    }

    /// `text` without the lines `lines` (a table taken out).
    public static func removing(_ lines: Range<Int>, in text: String) -> String {
        var all = text.components(separatedBy: "\n")
        guard lines.lowerBound >= 0, lines.upperBound <= all.count else { return text }
        all.removeSubrange(lines)
        return all.joined(separator: "\n")
    }

    /// Where table `block` is in `text` now (the doc may have changed while
    /// it was being edited): its lines when they still hold it, else the
    /// first table that reads the same; nil when it is gone or changed.
    public static func find(_ block: Block, in text: String) -> Range<Int>? {
        let now = blocks(in: text)
        if now.contains(block) { return block.lines }
        return now.first { $0.table == block.table }?.lines
    }

    /// `text` with a new table (the template) on lines of its own at UTF-16
    /// offset `at`: a line break goes before it unless it starts a line,
    /// and after it unless the text goes on with one. Returns the new text
    /// and the table's lines.
    public static func inserting(in text: String, atUTF16 at: Int) -> (text: String, lines: Range<Int>) {
        let ns = text as NSString
        let c = min(max(at, 0), ns.length)
        let before = ns.substring(to: c)
        let after = ns.substring(from: c)
        let lead = before.isEmpty || before.hasSuffix("\n") ? "" : "\n"
        let tail = after.isEmpty || after.hasPrefix("\n") ? "" : "\n"
        let first = (before + lead).components(separatedBy: "\n").count - 1
        let n = template.components(separatedBy: "\n").count
        return (before + lead + template + tail + after, first..<(first + n))
    }
}
