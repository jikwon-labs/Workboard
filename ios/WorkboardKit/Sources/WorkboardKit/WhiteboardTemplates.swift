// The Mac app's whiteboard templates (src/app/more/wb_library.rs TEMPLATES,
// template_items, wb_fill_template), laid out at the same places so a board
// started on either looks the same on both; database tables copied out as
// SQL (wb_erd.rs table_sql, board_sql); and shapes and lines on the
// clipboard in the Mac's format (CLIP_HEAD, clip_text, read_clip, wb_paste),
// so either app pastes what the other copied.

import CoreGraphics
import Foundation

public struct BoardTemplate: Identifiable, Hashable, Sendable {
    public var id: String { name }
    /// Its English name (the Mac's key); shown translated.
    public let name: String
    public let blurb: String
    public let color: [Int]

    /// A shape it lays out: kind, words in English, top left, size, filled.
    struct Shape {
        let kind: BoardShape.Kind
        let text: String
        let pos: [Double]
        let size: [Double]
        let filled: Bool
    }

    /// A line: from and to shapes (their place in the list; nil leaves that
    /// end loose at `at`), elbow, dashed, arrow, and the table rows and
    /// ends (from row, to row, start, end).
    struct Line {
        let from: Int?
        let to: Int?
        var at: [Double] = [0, 0]
        var elbow = false
        var dashed = false
        var arrow = false
        var rows = (0, 0)
        var ends = ("", "")
    }

    /// TEMPLATES in wb_library.rs, in order.
    public static let all: [BoardTemplate] = [
        BoardTemplate(name: "Organizational Chart", blurb: "Visualize your team structure", color: [0xb6, 0x60, 0xe0]),
        BoardTemplate(name: "Action Plan", blurb: "Turn goals into actionable steps", color: [0x0f, 0x9d, 0x9f]),
        BoardTemplate(name: "Customer Journey Map", blurb: "Optimize every customer touchpoint", color: [0x10, 0x90, 0xe0]),
        BoardTemplate(name: "Flow Chart", blurb: "Structure and communicate processes and workflows", color: [0xee, 0x5e, 0x99]),
        BoardTemplate(name: "Root Cause Analysis", blurb: "Analyze issues using the Ishikawa Fishbone diagram", color: [0xe1, 0x6b, 0x16]),
        BoardTemplate(name: "Database Diagram", blurb: "Draw tables, their columns and how they relate", color: [0x2f, 0x6f, 0xeb]),
    ]

    /// The database diagram's tables; names in a database, not translated.
    static let erdTables: [(String, [Double])] = [
        ("users\nid bigint PK\nemail varchar(255) UK NN\nname varchar(100)\ncreated_at timestamp", [40, 40]),
        ("team_members\nid bigint PK\nteam_id bigint FK\nuser_id bigint FK\nrole varchar(20)", [380, 40]),
        ("teams\nid bigint PK\nname varchar(100) NN\ncreated_at timestamp", [720, 40]),
    ]

    /// template_items in wb_library.rs.
    var items: ([Shape], [Line]) {
        let org = [160.0, 64.0], step = [180.0, 110.0], dot = [130.0, 130.0], label = [150.0, 36.0]
        switch name {
        case "Organizational Chart":
            return ([
                Shape(kind: .rect, text: "CEO", pos: [260, 40], size: org, filled: true),
                Shape(kind: .rect, text: "CTO", pos: [40, 164], size: org, filled: false),
                Shape(kind: .rect, text: "COO", pos: [260, 164], size: org, filled: false),
                Shape(kind: .rect, text: "CMO", pos: [480, 164], size: org, filled: false),
            ], (1..<4).map { Line(from: 0, to: $0, elbow: true) })
        case "Action Plan":
            return ([
                Shape(kind: .rect, text: "Goal", pos: [40, 40], size: step, filled: true),
                Shape(kind: .rect, text: "Step 1", pos: [280, 40], size: step, filled: false),
                Shape(kind: .rect, text: "Step 2", pos: [520, 40], size: step, filled: false),
                Shape(kind: .rect, text: "Step 3", pos: [760, 40], size: step, filled: false),
                Shape(kind: .rect, text: "Owner / due date", pos: [40, 210], size: [420, 90], filled: false),
            ], [])
        case "Customer Journey Map":
            let words = ["Awareness", "Consideration", "Purchase", "Retention", "Advocacy"]
            let cys = [240.0, 100, 268, 114, 142]
            return (words.indices.map { k in
                Shape(kind: .ellipse, text: words[k], pos: [40 + Double(k) * (dot[0] + WhiteboardShapes.gap), cys[k] - dot[1] / 2], size: dot, filled: k == 0)
            }, (0..<4).map { Line(from: $0, to: $0 + 1, dashed: true) })
        case "Flow Chart":
            return ([
                Shape(kind: .pill, text: "Start", pos: [40, 120], size: [150, 64], filled: true),
                Shape(kind: .diamond, text: "Decision?", pos: [250, 92], size: [150, 120], filled: false),
                Shape(kind: .rect, text: "Step", pos: [460, 120], size: [150, 64], filled: false),
            ], [Line(from: 0, to: 1, arrow: true), Line(from: 1, to: 2, arrow: true)])
        case "Root Cause Analysis":
            return ([
                Shape(kind: .rect, text: "Problem", pos: [640, 160], size: [170, 80], filled: true),
                Shape(kind: .text, text: "People", pos: [55, 34], size: label, filled: false),
                Shape(kind: .text, text: "Process", pos: [295, 34], size: label, filled: false),
                Shape(kind: .text, text: "Tools", pos: [55, 330], size: label, filled: false),
                Shape(kind: .text, text: "Environment", pos: [295, 330], size: label, filled: false),
            ], [
                Line(from: nil, to: 0, at: [20, 200]),
                Line(from: 1, to: nil, at: [250, 200]),
                Line(from: 2, to: nil, at: [490, 200]),
                Line(from: 3, to: nil, at: [250, 200]),
                Line(from: 4, to: nil, at: [490, 200]),
            ])
        case "Database Diagram":
            return (Self.erdTables.map { t in
                Shape(kind: .table, text: t.0, pos: t.1, size: [WhiteboardShapes.tableWidth, WhiteboardShapes.tableHeight(t.0)], filled: false)
            }, [
                Line(from: 1, to: 2, elbow: true, rows: (2, 1), ends: ("many", "one")),
                Line(from: 1, to: 0, elbow: true, rows: (3, 1), ends: ("many", "one")),
            ])
        default:
            return ([], [])
        }
    }

    /// How many ids filling a board with it takes.
    public var idsNeeded: Int {
        let (s, l) = items
        return s.count + l.count
    }

    /// Its shapes and lines as saved, with these ids (shapes first, then
    /// lines) and words in the language `translate` gives (a table's are
    /// names in a database: as written).
    public func json(ids: [UInt64], translate: (String) -> String) -> (shapes: [JSON], lines: [JSON]) {
        let (shapes, lines) = items
        guard ids.count >= shapes.count + lines.count else { return ([], []) }
        let col: JSON = .array(color.map { .int(Int64($0)) })
        func nums(_ v: [Double]) -> JSON { .array(v.map(JSON.double)) }
        let ss: [JSON] = shapes.enumerated().map { k, s in
            var j: JSON = ["id": .id(ids[k]), "kind": .string(s.kind.rawValue), "pos": nums(s.pos), "size": nums(s.size),
                           "text": .string(s.kind == .table ? s.text : translate(s.text)), "color": col]
            if s.filled { j["filled"] = true }
            return j
        }
        func centre(_ k: Int?, _ at: [Double]) -> [Double] {
            guard let k else { return at }
            let s = shapes[k]
            return [s.pos[0] + s.size[0] / 2, s.pos[1] + s.size[1] / 2]
        }
        let ls: [JSON] = lines.enumerated().map { k, l in
            var j: JSON = ["id": .id(ids[shapes.count + k]), "a": nums(centre(l.from, l.at)), "b": nums(centre(l.to, l.at)), "color": col]
            if let f = l.from { j["from"] = .id(ids[f]) }
            if let t = l.to { j["to"] = .id(ids[t]) }
            if l.elbow { j["elbow"] = true }
            if l.dashed { j["dashed"] = true }
            if l.arrow { j["arrow"] = true }
            if l.rows.0 > 0 { j["from_row"] = .int(Int64(l.rows.0)) }
            if l.rows.1 > 0 { j["to_row"] = .int(Int64(l.rows.1)) }
            if !l.ends.0.isEmpty { j["start"] = .string(l.ends.0) }
            if !l.ends.1.isEmpty { j["end"] = .string(l.ends.1) }
            return j
        }
        return (ss, ls)
    }

    /// Its picture, for its card: the shapes and lines it lays out.
    public var preview: ([BoardShape], [BoardLine]) {
        let (s, l) = json(ids: (1...UInt64(max(idsNeeded, 1))).map { $0 }, translate: { $0 })
        return (s.map(BoardShape.init), l.map(BoardLine.init))
    }
}

extension Edits {
    /// Lays a template's picture out on a board (wb_fill_template): `ids`
    /// from `BoardTemplate.idsNeeded`.
    @discardableResult
    public static func fillTemplate(_ data: inout JSON, board: UInt64, template: BoardTemplate, ids: [UInt64], translate: (String) -> String) -> Bool {
        let (shapes, lines) = template.json(ids: ids, translate: translate)
        guard !shapes.isEmpty else { return false }
        return data.tryUpdateItem(at: "extra.whiteboards", id: board) { b in
            for l in lines { b.append(at: "lines", l) }
            for s in shapes { b.append(at: "shapes", s) }
            return true
        }
    }

    /// A new board started from a template, named after it in the maker's
    /// language.
    @discardableResult
    public static func addWhiteboard(_ data: inout JSON, me: UInt64, id: UInt64, template: BoardTemplate, ids: [UInt64], translate: (String) -> String) -> Bool {
        addWhiteboard(&data, me: me, id: id)
        _ = data.tryUpdateItem(at: "extra.whiteboards", id: id) { b in
            b["name"] = .string(translate(template.name))
            return true
        }
        return fillTemplate(&data, board: id, template: template, ids: ids, translate: translate)
    }
}

// MARK: SQL (wb_erd.rs)

extension WhiteboardShapes {
    /// A table as SQL (table_sql): lines from one of its rows to a row of
    /// another table, in either direction, make that column refer to it.
    public static func tableSQL(_ s: BoardShape, shapes: [BoardShape], lines: [BoardLine]) -> String {
        let name = tableName(s.text).trimmingCharacters(in: .whitespacesAndNewlines)
        let cols = tableColumns(s.text).map(parseColumn).filter { !$0.name.isEmpty }
        func joined(_ k: Int) -> (String, String)? {
            let row = k + 1
            for l in lines {
                let other: UInt64, orow: Int
                if l.from == s.id, l.fromRow == row {
                    (other, orow) = (l.to, l.toRow)
                } else if l.to == s.id, l.toRow == row {
                    (other, orow) = (l.from, l.fromRow)
                } else {
                    continue
                }
                guard let o = shapes.first(where: { $0.id == other && $0.id != s.id }), orow >= 1 else { continue }
                let ocols = tableColumns(o.text)
                guard orow <= ocols.count else { continue }
                return (tableName(o.text).trimmingCharacters(in: .whitespacesAndNewlines), parseColumn(ocols[orow - 1]).name)
            }
            return nil
        }
        let pks = cols.filter(\.pk).map(\.name)
        var out: [String] = []
        for (k, c) in cols.enumerated() {
            var def = "  \(c.name) \(c.kind.isEmpty ? "text" : c.kind)"
            if c.pk, pks.count == 1 { def += " PRIMARY KEY" }
            if c.unique { def += " UNIQUE" }
            if c.notNull { def += " NOT NULL" }
            let own = c.refersTable.map { ($0, c.refersColumn ?? "id") }
            if let (t, col) = own ?? ((c.fk || !c.pk) ? joined(k) : nil) {
                def += " REFERENCES \(t)(\(col))"
            }
            out.append(def)
        }
        if pks.count > 1 { out.append("  PRIMARY KEY (\(pks.joined(separator: ", ")))") }
        return "CREATE TABLE \(name.isEmpty ? "table_name" : name) (\n\(out.joined(separator: ",\n"))\n);"
    }

    /// Every table on the board as SQL, top to bottom and left to right
    /// (board_sql); empty when there are none.
    public static func boardSQL(shapes: [BoardShape], lines: [BoardLine]) -> String {
        let tables = shapes.enumerated().filter { $0.element.kind == .table }.sorted { a, b in
            let (p, q) = (a.element.pos, b.element.pos)
            return (p[1], p[0], a.offset) < (q[1], q[0], b.offset)
        }
        return tables.map { tableSQL($0.element, shapes: shapes, lines: lines) }.joined(separator: "\n\n")
    }
}

// MARK: the clipboard (wb_erd.rs)

/// Shapes and lines copied from a board, as saved.
public struct BoardClip: Equatable, Sendable {
    public var shapes: [JSON]
    public var lines: [JSON]

    /// CLIP_HEAD: what Copy puts first; the rest is the items as JSON.
    public static let head = "workboard/whiteboard-items\n"

    /// The shapes with these ids, and the lines picked or joining two of
    /// them (clip_text): a picked line whose shape isn't copied keeps that
    /// end where it is now, loose.
    public init(board: JSON, shapes ids: [UInt64], lines lids: [UInt64]) {
        let (all, lines) = WhiteboardView.shapesAndLines(board)
        shapes = (board["shapes"]?.array ?? []).filter { ids.contains($0["id"]?.uint ?? 0) }.map { Self.complete($0) }
        var ls: [JSON] = []
        for (j, l) in zip(board["lines"]?.array ?? [], lines) {
            let both = ids.contains(l.from) && ids.contains(l.to)
            guard both || lids.contains(l.id) else { continue }
            var c = Self.complete(line: j)
            let path = WhiteboardShapes.linePath(l, all)
            if !ids.contains(l.from), let q = path.first {
                c["from"] = nil
                c["from_row"] = nil
                c["a"] = [.double(q.x), .double(q.y)]
            }
            if !ids.contains(l.to), let q = path.last {
                c["to"] = nil
                c["to_row"] = nil
                c["b"] = [.double(q.x), .double(q.y)]
            }
            ls.append(c)
        }
        self.lines = ls
    }

    public init(shapes: [JSON], lines: [JSON]) {
        self.shapes = shapes
        self.lines = lines
    }

    /// The fields the Mac needs to read a shape (kind, pos, size, colour).
    static func complete(_ s: JSON) -> JSON {
        var s = s
        if s["kind"]?.string == nil { s["kind"] = "rect" }
        if s["pos"]?.array?.count != 2 { s["pos"] = [0.0, 0.0] }
        if s["size"]?.array?.count != 2 { s["size"] = [160.0, 80.0] }
        if s["color"]?.array?.count != 3 { s["color"] = [32, 32, 32] }
        return s
    }

    static func complete(line l: JSON) -> JSON {
        var l = l
        for k in ["a", "b"] where l[k]?.array?.count != 2 { l[k] = [0.0, 0.0] }
        if l["color"]?.array?.count != 3 { l["color"] = [32, 32, 32] }
        return l
    }

    public var isEmpty: Bool { shapes.isEmpty && lines.isEmpty }

    /// As clipboard text.
    public var text: String {
        let j: JSON = ["shapes": .array(shapes), "lines": .array(lines)]
        return Self.head + j.serialized()
    }

    /// The items in clipboard text from either app (read_clip); nil for
    /// anything else.
    public init?(text: String) {
        guard text.hasPrefix(Self.head), let j = try? JSON(parsing: String(text.dropFirst(Self.head.count))), j.object != nil else { return nil }
        shapes = (j["shapes"]?.array ?? []).filter { $0.object != nil }
        lines = (j["lines"]?.array ?? []).filter { $0.object != nil }
    }

    /// Where the items sit on the board, all together (clip_bounds).
    public var bounds: CGRect? {
        var bb: CGRect?
        func add(_ r: CGRect) { bb = bb.map { $0.union(r) } ?? r }
        for s in shapes.map(BoardShape.init) { add(s.rect) }
        for l in lines.map(BoardLine.init) {
            if l.from == 0 { add(CGRect(x: l.a[0], y: l.a[1], width: 0, height: 0)) }
            if l.to == 0 { add(CGRect(x: l.b[0], y: l.b[1], width: 0, height: 0)) }
        }
        return bb
    }
}

extension Edits {
    /// Puts copied items on a board with new ids (wb_paste): their middle
    /// at `at`, else a little down and right of where they were. `newId`
    /// makes each id. Returns the new shapes' and lines' ids.
    @discardableResult
    public static func paste(_ data: inout JSON, board: UInt64, clip: BoardClip, at: CGPoint?, newId: () -> UInt64) -> (shapes: [UInt64], lines: [UInt64]) {
        guard let bb = clip.bounds else { return ([], []) }
        let off = at.map { CGSize(width: $0.x - bb.midX, height: $0.y - bb.midY) } ?? CGSize(width: 24, height: 24)
        func moved(_ v: JSON?) -> JSON {
            let p = (v?.array ?? []).compactMap(\.double)
            guard p.count == 2 else { return [0.0, 0.0] }
            return [.double(p[0] + off.width), .double(p[1] + off.height)]
        }
        var ids: [UInt64: UInt64] = [:]
        var shapes: [JSON] = []
        for var s in clip.shapes {
            let id = newId()
            if let old = s["id"]?.uint { ids[old] = id }
            s["id"] = .id(id)
            s["pos"] = moved(s["pos"])
            shapes.append(s)
        }
        var lines: [JSON] = []
        for var l in clip.lines {
            l["id"] = .id(newId())
            for (end, row) in [("from", "from_row"), ("to", "to_row")] {
                if let n = (l[end]?.uint).flatMap({ ids[$0] }) {
                    l[end] = .id(n)
                } else {
                    l[end] = nil
                    l[row] = nil
                }
            }
            l["a"] = moved(l["a"])
            l["b"] = moved(l["b"])
            lines.append(l)
        }
        let ok = data.tryUpdateItem(at: "extra.whiteboards", id: board) { b in
            for s in shapes { b.append(at: "shapes", s) }
            for l in lines { b.append(at: "lines", l) }
            return !shapes.isEmpty || !lines.isEmpty
        }
        guard ok else { return ([], []) }
        return (shapes.compactMap { $0["id"]?.uint }, lines.compactMap { $0["id"]?.uint })
    }

    /// Words pasted on a board: a label (a text shape) `size` big with its
    /// middle at `at`, as the Mac makes one.
    @discardableResult
    public static func addLabel(_ data: inout JSON, board: UInt64, id: UInt64, text: String, at: CGPoint, size: CGSize, color: [Int]) -> Bool {
        data.tryUpdateItem(at: "extra.whiteboards", id: board) { b in
            b.append(at: "shapes", [
                "id": .id(id), "kind": "text",
                "pos": [.double(at.x - size.width / 2), .double(at.y - size.height / 2)],
                "size": [.double(size.width), .double(size.height)],
                "text": .string(text), "color": .array(color.map { .int(Int64($0)) }),
            ])
            return true
        }
    }
}
