// Whiteboard shapes and lines (WbShape, WbLine in src/model/extra.rs): the
// boxes, diamonds, circles, labels and database tables the Mac app's Shape
// tool and templates put down, and the lines tied to them. Where a line
// meets its shapes and how a table's rows sit are worked out here as the
// Mac app does (src/app/more/wb_shapes.rs `line_path`, wb_erd.rs), so a
// board drawn on the Mac looks the same on the phone.

import CoreGraphics
import Foundation

public struct BoardShape: Identifiable, Hashable, Sendable {
    /// ShapeKind in src/model/extra.rs; anything else is drawn as `.rect`.
    public enum Kind: String, CaseIterable, Sendable {
        case rect, pill, diamond, ellipse, text, table
        /// A picture (or a PDF's page) put on the board: `BoardShape.file`.
        case image

        /// What the Shape tool puts down (a picture comes from the picker).
        public static let drawable: [Kind] = [.rect, .pill, .diamond, .ellipse, .text, .table]

        /// SHAPE_KINDS in src/app/more/wb_shapes.rs: a new shape's size.
        public var newSize: CGSize {
            switch self {
            case .rect: CGSize(width: 160, height: 80)
            case .pill: CGSize(width: 160, height: 64)
            case .diamond: CGSize(width: 150, height: 110)
            case .ellipse: CGSize(width: 120, height: 120)
            case .text: CGSize(width: 160, height: 40)
            case .table: CGSize(width: WhiteboardShapes.tableWidth, height: WhiteboardShapes.tableHeight(WhiteboardShapes.newTable))
            case .image: CGSize(width: 288, height: 216)
            }
        }
    }

    public let id: UInt64
    public let kind: Kind
    public internal(set) var pos: [Double]
    public internal(set) var size: [Double]
    public let text: String
    public let color: [Int]
    public let filled: Bool
    /// "left", "right", or "" for the middle.
    public let align: String
    /// A picture's file (its sha256, fetched like a chat picture); `text`
    /// is then the file's name.
    public let file: String

    init(_ j: JSON) {
        id = j["id"]?.uint ?? 0
        kind = Kind(rawValue: j["kind"]?.string ?? "") ?? .rect
        let p = (j["pos"]?.array ?? []).compactMap(\.double)
        pos = p.count == 2 ? p : [0, 0]
        let s = (j["size"]?.array ?? []).compactMap(\.double)
        size = s.count == 2 ? s : [160, 80]
        text = j["text"]?.string ?? ""
        color = (j["color"]?.array ?? []).compactMap { $0.int.map(Int.init) }
        filled = j["filled"]?.bool ?? false
        align = j["align"]?.string ?? ""
        let f = j["file"]?.string ?? ""
        file = FileAPI.isFileName(f) ? f : ""
    }

    /// A picture the phone can fetch and show.
    public var isPicture: Bool { kind == .image && !file.isEmpty }

    /// The same shape `d` further along, while a finger moves it.
    public func moved(by d: CGSize) -> BoardShape {
        var s = self
        s.pos = [pos[0] + d.width, pos[1] + d.height]
        return s
    }

    /// Its place on the board.
    public var rect: CGRect { CGRect(x: pos[0], y: pos[1], width: size[0], height: size[1]) }
}

public struct BoardLine: Identifiable, Hashable, Sendable {
    public let id: UInt64
    /// The shapes its ends are tied to (0: loose, at `a` / `b`).
    public let from: UInt64
    public let to: UInt64
    public internal(set) var a: [Double]
    public internal(set) var b: [Double]
    public let color: [Int]
    public let elbow: Bool
    public let dashed: Bool
    public let arrow: Bool
    /// The table column row each end is tied to (1 = first column).
    public let fromRow: Int
    public let toRow: Int
    /// The ends' looks (`WhiteboardShapes.ends`).
    public let start: String
    public let end: String
    public let text: String

    init(_ j: JSON) {
        func pt(_ k: String) -> [Double] {
            let p = (j[k]?.array ?? []).compactMap(\.double)
            return p.count == 2 ? p : [0, 0]
        }
        id = j["id"]?.uint ?? 0
        from = j["from"]?.uint ?? 0
        to = j["to"]?.uint ?? 0
        a = pt("a")
        b = pt("b")
        color = (j["color"]?.array ?? []).compactMap { $0.int.map(Int.init) }
        elbow = j["elbow"]?.bool ?? false
        dashed = j["dashed"]?.bool ?? false
        arrow = j["arrow"]?.bool ?? false
        fromRow = Int(j["from_row"]?.int ?? 0)
        toRow = Int(j["to_row"]?.int ?? 0)
        start = j["start"]?.string ?? ""
        end = j["end"]?.string ?? ""
        text = j["text"]?.string ?? ""
    }

    /// What the `b` end looks like: its own end, else the arrow older apps draw.
    public var endLook: String { WhiteboardShapes.endKey(!end.isEmpty ? end : arrow ? "arrow" : "") }
    public var startLook: String { WhiteboardShapes.endKey(start) }
}

/// A database table's column line read for drawing (wb_erd.rs `Column`).
public struct TableColumn: Equatable, Sendable {
    public var name = ""
    /// Everything after the name but the key words.
    public var rest = ""
    /// The SQL type: the rest up to a reference.
    public var kind = ""
    public var pk = false
    public var fk = false
    public var unique = false
    public var notNull = false
    /// "teams" and "id" from "-> teams.id" (or "\u{2192} teams.id").
    public var refersTable: String?
    public var refersColumn: String?
}

public enum WhiteboardShapes {
    /// TABLE_HEAD, TABLE_ROW, TABLE_W, NEW_TABLE in src/app/more/wb_erd.rs.
    public static let tableHead = 36.0
    public static let tableRow = 28.0
    public static let tableWidth = 240.0
    public static let newTable = "table_name\nid bigint PK"

    /// ENDS in wb_erd.rs: the keys a line end can have ("" is plain).
    public static let ends = ["", "arrow", "one", "only_one", "zero_one", "many", "one_many", "zero_many"]

    /// The key a saved end stands for ("" for one this app doesn't know).
    public static func endKey(_ s: String) -> String { ends.contains(s) ? s : "" }

    public static func tableName(_ text: String) -> String {
        String(text.split(separator: "\n", omittingEmptySubsequences: false).first ?? "")
    }

    public static func tableColumns(_ text: String) -> [String] {
        text.split(separator: "\n", omittingEmptySubsequences: false).dropFirst().map(String.init)
    }

    /// Its name band and a row per column (one empty row when it has none).
    public static func tableHeight(_ text: String) -> Double {
        tableHead + Double(max(tableColumns(text).count, 1)) * tableRow
    }

    /// The middle of column row `row` (1 = first) of a table, up and down.
    public static func rowMidY(_ s: BoardShape, _ row: Int) -> Double? {
        let n = tableColumns(s.text).count
        guard s.kind == .table, row >= 1, row <= n else { return nil }
        return s.pos[1] + tableHead + (Double(row) - 0.5) * tableRow
    }

    /// The column row of table `s` at board point `p` (0: none).
    public static func rowAt(_ s: BoardShape, _ p: CGPoint) -> Int {
        guard s.kind == .table else { return 0 }
        let y = p.y - s.pos[1] - tableHead
        guard y >= 0, p.x >= s.pos[0], p.x <= s.pos[0] + s.size[0] else { return 0 }
        let row = Int(y / tableRow) + 1
        return row <= tableColumns(s.text).count ? row : 0
    }

    /// "team_id bigint FK -> teams.id": name, the rest, and its keys.
    public static func parseColumn(_ line: String) -> TableColumn {
        let words = line.replacingOccurrences(of: "->", with: " \u{2192} ").split(whereSeparator: \.isWhitespace).map(String.init)
        var c = TableColumn(name: words.first ?? "")
        var rest: [String] = []
        var kind: [String] = []
        var afterArrow = false
        for w in words.dropFirst() {
            let bare = w.trimmingCharacters(in: CharacterSet(charactersIn: "(),"))
            switch bare.uppercased() {
            case "PK": c.pk = true
            case "FK": c.fk = true
            case "UK", "UQ", "UNIQUE": c.unique = true
            case "NN": c.notNull = true
            default:
                rest.append(w)
                if w == "\u{2192}" {
                    afterArrow = true
                } else if afterArrow {
                    if c.refersTable == nil {
                        let parts = bare.split(separator: ".", maxSplits: 1, omittingEmptySubsequences: false).map(String.init)
                        c.refersTable = parts[0]
                        c.refersColumn = parts.count > 1 ? parts[1] : "id"
                    }
                } else {
                    kind.append(w)
                }
            }
        }
        c.rest = rest.joined(separator: " ")
        c.kind = kind.joined(separator: " ")
        return c
    }

    /// The topmost shape at board point `p`.
    public static func shape(at p: CGPoint, in shapes: [BoardShape]) -> BoardShape? {
        shapes.last { $0.rect.contains(p) }
    }

    /// The points a line goes through on the board, from `a` to `b`
    /// (line_path in src/app/more/wb_shapes.rs, step for step).
    public static func linePath(_ l: BoardLine, _ shapes: [BoardShape]) -> [CGPoint] {
        func find(_ id: UInt64) -> BoardShape? { id == 0 ? nil : shapes.first { $0.id == id } }
        let (sa, sb) = (find(l.from), find(l.to))
        let (ra, rb) = (sa?.rect, sb?.rect)
        let ya = sa.flatMap { rowMidY($0, l.fromRow) }
        let yb = sb.flatMap { rowMidY($0, l.toRow) }
        let a0 = ra.map { CGPoint(x: $0.midX, y: ya ?? $0.midY) } ?? CGPoint(x: l.a[0], y: l.a[1])
        let b0 = rb.map { CGPoint(x: $0.midX, y: yb ?? $0.midY) } ?? CGPoint(x: l.b[0], y: l.b[1])
        let d = CGPoint(x: b0.x - a0.x, y: b0.y - a0.y)
        func gap(_ lo: (CGRect) -> CGFloat, _ hi: (CGRect) -> CGFloat) -> Bool? {
            guard let x = ra, let y = rb else { return nil }
            return lo(y) >= hi(x) || lo(x) >= hi(y)
        }
        let above = gap(\.minY, \.maxY)
        let beside = gap(\.minX, \.maxX)
        let rows = ya != nil || yb != nil
        if rows, beside == false, let ra, let rb {
            // tables one above the other, joined at rows: out of both
            // right sides and round
            let out = max(ra.maxX, rb.maxX) + 30
            let a = CGPoint(x: ra.maxX, y: a0.y)
            let b = CGPoint(x: rb.maxX, y: b0.y)
            return [a, CGPoint(x: out, y: a.y), CGPoint(x: out, y: b.y), b]
        }
        let upright: Bool
        if rows {
            upright = false
        } else if above == true {
            upright = true
        } else if beside == true {
            upright = false
        } else {
            let half = (ra ?? rb).map { CGSize(width: $0.width / 2, height: $0.height / 2) } ?? CGSize(width: 1, height: 1)
            upright = abs(d.y) / max(half.height, 1) >= abs(d.x) / max(half.width, 1)
        }
        let a: CGPoint
        let b: CGPoint
        if upright {
            let down = d.y >= 0
            a = ra.map { CGPoint(x: $0.midX, y: down ? $0.maxY : $0.minY) } ?? a0
            b = rb.map { CGPoint(x: $0.midX, y: down ? $0.minY : $0.maxY) } ?? b0
        } else {
            let right = d.x >= 0
            a = ra.map { CGPoint(x: right ? $0.maxX : $0.minX, y: a0.y) } ?? a0
            b = rb.map { CGPoint(x: right ? $0.minX : $0.maxX, y: b0.y) } ?? b0
        }
        if !l.elbow { return [a, b] }
        if upright {
            let my = (a.y + b.y) / 2
            return [a, CGPoint(x: a.x, y: my), CGPoint(x: b.x, y: my), b]
        }
        let mx = (a.x + b.x) / 2
        return [a, CGPoint(x: mx, y: a.y), CGPoint(x: mx, y: b.y), b]
    }

    /// The point halfway along `pts`, for a line's words.
    public static func pathMiddle(_ pts: [CGPoint]) -> CGPoint {
        func len(_ p: CGPoint, _ q: CGPoint) -> CGFloat { hypot(q.x - p.x, q.y - p.y) }
        let total = zip(pts, pts.dropFirst()).map(len).reduce(0, +)
        var left = total / 2
        for (p, q) in zip(pts, pts.dropFirst()) {
            let n = len(p, q)
            if n >= left, n > 0 { return CGPoint(x: p.x + (q.x - p.x) * left / n, y: p.y + (q.y - p.y) * left / n) }
            left -= n
        }
        return pts.first ?? .zero
    }

    /// How far board point `p` is from the path.
    public static func distance(_ p: CGPoint, to pts: [CGPoint]) -> CGFloat {
        zip(pts, pts.dropFirst()).map { a, b in
            let (dx, dy) = (b.x - a.x, b.y - a.y)
            let l2 = dx * dx + dy * dy
            let t = l2 == 0 ? 0 : max(0, min(1, ((p.x - a.x) * dx + (p.y - a.y) * dy) / l2))
            return hypot(p.x - (a.x + t * dx), p.y - (a.y + t * dy))
        }.min() ?? .infinity
    }
}

extension WhiteboardView {
    static func shapesAndLines(_ j: JSON) -> ([BoardShape], [BoardLine]) {
        ((j["shapes"]?.array ?? []).map(BoardShape.init), (j["lines"]?.array ?? []).map(BoardLine.init))
    }
}

extension Edits {
    private static func changeBoardItems(_ data: inout JSON, _ board: UInt64, _ change: (inout JSON) -> Bool) -> Bool {
        data.tryUpdateItem(at: "extra.whiteboards", id: board, change)
    }

    /// A shape of `kind` centred on `at` (wb_put_shape): a table starts
    /// with a name and an id column.
    @discardableResult
    public static func addShape(_ data: inout JSON, board: UInt64, id: UInt64, kind: BoardShape.Kind, at: [Double], color: [Int]) -> Bool {
        let size = kind.newSize
        let text = kind == .table ? WhiteboardShapes.newTable : ""
        return changeBoardItems(&data, board) { b in
            b.append(at: "shapes", [
                "id": .id(id), "kind": .string(kind.rawValue),
                "pos": [.double(at[0] - size.width / 2), .double(at[1] - size.height / 2)],
                "size": [.double(size.width), .double(size.height)],
                "text": .string(text), "color": .array(color.map { .int(Int64($0)) }),
            ])
            return true
        }
    }

    /// A table's height follows its column lines, as on the Mac.
    @discardableResult
    public static func updateShape(_ data: inout JSON, board: UInt64, shape: UInt64, text: String? = nil, pos: [Double]? = nil, filled: Bool? = nil) -> Bool {
        changeBoardItems(&data, board) { b in
            b.updateItem(at: "shapes", id: shape) { s in
                if let text {
                    s["text"] = .string(text)
                    if s["kind"]?.string == "table", let w = s["size"]?.array?.first {
                        s["size"] = [w, .double(WhiteboardShapes.tableHeight(text))]
                    }
                }
                if let pos { s["pos"] = .array(pos.map(JSON.double)) }
                if let filled { s["filled"] = filled ? .bool(true) : nil }
            }
        }
    }

    /// The shape and every line tied to it go.
    @discardableResult
    public static func deleteShape(_ data: inout JSON, board: UInt64, shape: UInt64) -> Bool {
        changeBoardItems(&data, board) { b in
            var ss = b["shapes"]?.array ?? []
            let n = ss.count
            ss.removeAll { $0["id"]?.uint == shape }
            guard ss.count != n else { return false }
            b["shapes"] = ss.isEmpty ? nil : .array(ss)
            var ls = b["lines"]?.array ?? []
            ls.removeAll { $0["from"]?.uint == shape || $0["to"]?.uint == shape }
            b["lines"] = ls.isEmpty ? nil : .array(ls)
            return true
        }
    }

    /// The Line tool's drag (wb_link_drag, styled_line): a line in `style`
    /// from the shape it starts on (or `a`) to the shape it ends on (or
    /// `b`); between two table rows, a "many to one" line with no arrow.
    @discardableResult
    public static func addLine(_ data: inout JSON, board: UInt64, id: UInt64, from: (shape: UInt64, row: Int), to: (shape: UInt64, row: Int), a: [Double], b: [Double], color: [Int], style: BoardLineStyle = BoardLineStyle()) -> Bool {
        var l: JSON = ["id": .id(id), "a": .array(a.map(JSON.double)), "b": .array(b.map(JSON.double)), "color": .array(color.map { .int(Int64($0)) })]
        if from.shape != 0 { l["from"] = .id(from.shape) }
        if to.shape != 0 { l["to"] = .id(to.shape) }
        if from.row > 0 { l["from_row"] = .int(Int64(from.row)) }
        if to.row > 0 { l["to_row"] = .int(Int64(to.row)) }
        // styled_line: from one table's column to another's with no ends
        // picked yet says "many to one"
        if from.row > 0, to.row > 0, style.start.isEmpty, style.end.isEmpty {
            l["start"] = "many"
            l["end"] = "one"
        } else {
            if style.arrow { l["arrow"] = .bool(true) }
            if !style.start.isEmpty { l["start"] = .string(style.start) }
            if !style.end.isEmpty { l["end"] = .string(style.end) }
        }
        if style.elbow { l["elbow"] = .bool(true) }
        if style.dashed { l["dashed"] = .bool(true) }
        return changeBoardItems(&data, board) { b in
            b.append(at: "lines", l)
            return true
        }
    }

    @discardableResult
    public static func updateLine(_ data: inout JSON, board: UInt64, line: UInt64, text: String) -> Bool {
        changeBoardItems(&data, board) { b in
            b.updateItem(at: "lines", id: line) { $0["text"] = text.isEmpty ? nil : .string(text) }
        }
    }

    @discardableResult
    public static func deleteLine(_ data: inout JSON, board: UInt64, line: UInt64) -> Bool {
        changeBoardItems(&data, board) { b in
            var ls = b["lines"]?.array ?? []
            let n = ls.count
            ls.removeAll { $0["id"]?.uint == line }
            guard ls.count != n else { return false }
            b["lines"] = ls.isEmpty ? nil : .array(ls)
            return true
        }
    }
}
