// Changing what is on a whiteboard the way the Mac app's Select tool does
// (src/app/more/wb_shapes.rs, whiteboard.rs): resizing shapes and notes,
// lining shapes up, the + that adds a shape joined to one, a table's new
// column, a line's ends and style, picking what a drag covers, and where a
// dragged shape or note lines up with the ones around it.

import CoreGraphics
import Foundation

/// How the Line tool draws (WbLineStyle in wb_shapes.rs).
public struct BoardLineStyle: Equatable, Sendable {
    public var elbow = false
    public var dashed = false
    public var arrow = true
    /// The ends last picked on a line (`WhiteboardShapes.ends` keys); empty
    /// keeps the arrow toggle's end.
    public var start = ""
    public var end = ""
    public init(elbow: Bool = false, dashed: Bool = false, arrow: Bool = true, start: String = "", end: String = "") {
        self.elbow = elbow
        self.dashed = dashed
        self.arrow = arrow
        self.start = start
        self.end = end
    }
}

/// A dashed line shown while a dragged shape or note lines up with others
/// (NoteGuide in whiteboard.rs).
public struct BoardGuide: Equatable, Sendable {
    /// 0: an upright line at x = `at`; 1: a level line at y = `at`.
    public var axis: Int
    public var at: Double
    /// Where it starts and ends along the other axis.
    public var from: Double
    public var to: Double
    public init(axis: Int, at: Double, from: Double, to: Double) {
        self.axis = axis
        self.at = at
        self.from = from
        self.to = to
    }
}

extension BoardShape {
    /// The same shape at `r` on the board, while a finger moves or resizes it.
    public func placed(_ r: CGRect) -> BoardShape {
        var s = self
        s.pos = [r.minX, r.minY]
        s.size = [r.width, r.height]
        return s
    }
}

extension BoardLine {
    /// The same line with loose end `side` (0 `a`, 1 `b`) at `p`, while a
    /// finger moves it.
    public func withEnd(_ side: Int, at p: CGPoint) -> BoardLine {
        var l = self
        if side == 0 { l.a = [p.x, p.y] } else { l.b = [p.x, p.y] }
        return l
    }
}

extension StickyView {
    public var rect: CGRect { CGRect(x: pos[0], y: pos[1], width: size[0], height: size[1]) }
}

extension WhiteboardShapes {
    /// MIN_SIZE in wb_shapes.rs: the smallest a shape is resized to.
    public static let minSize = CGSize(width: 40, height: 24)
    /// GAP in wb_shapes.rs: between a shape and one its + adds.
    public static let gap = 60.0
    /// The sizes a note can be given (whiteboard.rs, its resize corner).
    public static let noteMin = CGSize(width: 100, height: 70)
    public static let noteMax = CGSize(width: 800, height: 800)

    /// Corner `k` (0 top left, 1 top right, 2 bottom right, 3 bottom left)
    /// of `s` dragged to board point `q`: the opposite corner stays put. A
    /// table only gets wider or narrower (its rows set its height); a
    /// picture keeps its shape.
    public static func resized(_ s: BoardShape, corner k: Int, to q: CGPoint) -> CGRect {
        let br = s.rect
        let fixed = [CGPoint(x: br.maxX, y: br.maxY), CGPoint(x: br.minX, y: br.maxY),
                     CGPoint(x: br.minX, y: br.minY), CGPoint(x: br.maxX, y: br.minY)][k]
        let sx: CGFloat = k == 0 || k == 3 ? -1 : 1
        let sy: CGFloat = k < 2 ? -1 : 1
        let table = s.kind == .table
        var w = max((q.x - fixed.x) * sx, max(minSize.width, table ? 120 : 0))
        var h = max((q.y - fixed.y) * sy, minSize.height)
        if s.kind == .image, s.size[0] > 0, s.size[1] > 0 {
            // a picture keeps its shape: the side pulled further sets the size
            let ratio = s.size[0] / s.size[1]
            if w / ratio >= h { h = w / ratio } else { w = h * ratio }
        }
        let x0 = sx < 0 ? fixed.x - w : fixed.x
        var y0 = sy < 0 ? fixed.y - h : fixed.y
        if table {
            y0 = s.pos[1]
            h = s.size[1]
        }
        return CGRect(x: x0, y: y0, width: w, height: h)
    }

    /// A note's bottom right corner moved by `d` from `size`.
    public static func noteResized(_ size: [Double], by d: CGSize) -> [Double] {
        [min(max(size[0] + d.width, noteMin.width), noteMax.width), min(max(size[1] + d.height, noteMin.height), noteMax.height)]
    }

    /// Where the + on side `dir` (0 up, 1 right, 2 down, 3 left) of `s`
    /// puts a new shape: a gap away, moved along past any shape already
    /// there (next_spot in wb_shapes.rs).
    public static func nextSpot(_ shapes: [BoardShape], _ s: BoardShape, _ dir: Int) -> CGRect {
        let r = s.rect
        let (w, h) = (r.width, r.height)
        let (step, along): (CGSize, CGSize) = switch dir {
        case 0: (CGSize(width: 0, height: -(h + gap)), CGSize(width: w + gap, height: 0))
        case 1: (CGSize(width: w + gap, height: 0), CGSize(width: 0, height: h + gap))
        case 2: (CGSize(width: 0, height: h + gap), CGSize(width: w + gap, height: 0))
        default: (CGSize(width: -(w + gap), height: 0), CGSize(width: 0, height: h + gap))
        }
        var at = r.offsetBy(dx: step.width, dy: step.height)
        for _ in 0..<40 {
            // egui's Rect::intersects counts touching edges
            if !shapes.contains(where: { touches($0.rect.insetBy(dx: -8, dy: -8), at) }) { break }
            at = at.offsetBy(dx: along.width, dy: along.height)
        }
        return at
    }

    static func touches(_ a: CGRect, _ b: CGRect) -> Bool {
        a.minX <= b.maxX && b.minX <= a.maxX && a.minY <= b.maxY && b.minY <= a.maxY
    }

    /// Where shapes lined up `k` go (LINE_UPS in wb_shapes.rs: left edges,
    /// centres, right edges, tops, middles, bottoms), on the outermost one
    /// (the middle of them all for the middles): each shape's new top left.
    public static func linedUp(_ shapes: [BoardShape], _ k: Int) -> [UInt64: [Double]] {
        guard let first = shapes.first else { return [:] }
        let bb = shapes.dropFirst().reduce(first.rect) { $0.union($1.rect) }
        var out: [UInt64: [Double]] = [:]
        for s in shapes {
            var p = s.pos
            switch k {
            case 0: p[0] = bb.minX
            case 1: p[0] = bb.midX - s.size[0] / 2
            case 2: p[0] = bb.maxX - s.size[0]
            case 3: p[1] = bb.minY
            case 4: p[1] = bb.midY - s.size[1] / 2
            default: p[1] = bb.maxY - s.size[1]
            }
            if p != s.pos { out[s.id] = p }
        }
        return out
    }

    /// What a drag over the empty board from `a` to `b` picks
    /// (wb_marquee_pick): the shapes it touches and the lines whose ends are
    /// tied to them or inside it.
    public static func picked(in r: CGRect, _ shapes: [BoardShape], _ lines: [BoardLine]) -> (shapes: [UInt64], lines: [UInt64]) {
        let ss = shapes.filter { touches($0.rect, r) }.map(\.id)
        let ls = lines.filter { l in
            func tied(_ id: UInt64) -> Bool { id != 0 && ss.contains(id) }
            let path = linePath(l, shapes)
            guard let p0 = path.first, let p1 = path.last else { return false }
            return (tied(l.from) || r.contains(p0) || onEdge(r, p0)) && (tied(l.to) || r.contains(p1) || onEdge(r, p1))
        }.map(\.id)
        return (ss, ls)
    }

    /// CGRect.contains leaves out the far edges; egui's doesn't.
    static func onEdge(_ r: CGRect, _ p: CGPoint) -> Bool {
        p.x >= r.minX && p.x <= r.maxX && p.y >= r.minY && p.y <= r.maxY
    }

    /// Where something `size` big dragged to `at` settles among `others`
    /// (their top left corners and sizes), and the lines it lines up on
    /// (snap_note in whiteboard.rs): on each axis, within `reach` of
    /// another's middle it takes that middle, within reach of an edge that
    /// edge; the nearest wins.
    public static func snap(_ at: [Double], size: [Double], others: [([Double], [Double])], reach: Double) -> ([Double], [BoardGuide]) {
        func lines(_ s: Double) -> [(Double, Bool)] { [(0, false), (s / 2, true), (s, false)] }
        var pos = at
        for axis in 0..<2 {
            var best: Double?
            for (o, os) in others {
                for (a, am) in lines(size[axis]) {
                    for (b, bm) in lines(os[axis]) {
                        let d = o[axis] + b - (at[axis] + a)
                        if am == bm, abs(d) <= reach, best.map({ abs(d) < abs($0) }) ?? true { best = d }
                    }
                }
            }
            pos[axis] += best ?? 0
        }
        func on(_ x: Double, _ y: Double) -> Bool { abs(x - y) < 0.01 }
        var guides: [BoardGuide] = []
        for axis in 0..<2 {
            let (s, k) = (size[axis], 1 - axis)
            func add(_ at: Double, _ with: [([Double], [Double])]) {
                guard !with.isEmpty else { return }
                let from = with.map { $0.0[k] }.reduce(pos[k], min)
                let to = with.map { $0.0[k] + $0.1[k] }.reduce(pos[k] + size[k], max)
                guides.append(BoardGuide(axis: axis, at: at, from: from, to: to))
            }
            let mid = pos[axis] + s / 2
            func inLine(_ o: ([Double], [Double])) -> Bool { on(o.0[axis] + o.1[axis] / 2, mid) }
            add(mid, others.filter(inLine))
            for edge in [pos[axis], pos[axis] + s] {
                add(edge, others.filter { !inLine($0) && (on($0.0[axis], edge) || on($0.0[axis] + $0.1[axis], edge)) })
            }
        }
        return (pos, guides)
    }

    /// Whether the eraser going from `a` to `b` comes within `reach` of the
    /// stroke anywhere along it (stroke_hit in whiteboard.rs).
    public static func strokeHit(_ points: [[Double]], _ a: CGPoint, _ b: CGPoint, reach: Double) -> Bool {
        let pts = points.map { CGPoint(x: $0[0], y: $0[1]) }
        switch pts.count {
        case 0: return false
        case 1: return segDist(a, b, pts[0], pts[0]) < reach
        default: return zip(pts, pts.dropFirst()).contains { segDist(a, b, $0, $1) < reach }
        }
    }

    /// The shortest distance between segments p0-p1 and q0-q1.
    static func segDist(_ p0: CGPoint, _ p1: CGPoint, _ q0: CGPoint, _ q1: CGPoint) -> Double {
        func side(_ o: CGPoint, _ a: CGPoint, _ c: CGPoint) -> Double {
            let (u, v) = (CGPoint(x: a.x - o.x, y: a.y - o.y), CGPoint(x: c.x - o.x, y: c.y - o.y))
            return u.x * v.y - u.y * v.x
        }
        func apart(_ x: Double, _ y: Double) -> Bool { (x > 0 && y < 0) || (x < 0 && y > 0) }
        if apart(side(q0, q1, p0), side(q0, q1, p1)), apart(side(p0, p1, q0), side(p0, p1, q1)) { return 0 }
        func toSeg(_ p: CGPoint, _ a: CGPoint, _ c: CGPoint) -> Double {
            let (dx, dy) = (c.x - a.x, c.y - a.y)
            let l2 = dx * dx + dy * dy
            let k = l2 > 0 ? max(0, min(1, ((p.x - a.x) * dx + (p.y - a.y) * dy) / l2)) : 0
            return hypot(a.x + dx * k - p.x, a.y + dy * k - p.y)
        }
        return min(toSeg(p0, q0, q1), toSeg(p1, q0, q1), toSeg(q0, p0, p1), toSeg(q1, p0, p1))
    }

    /// Turns "->", "<-" and "<->" into arrows (arrows_in in wb_erd.rs).
    public static func arrowsIn(_ text: String) -> String {
        let swaps = [("<->", "\u{2194}"), ("\u{2190}>", "\u{2194}"), ("<\u{2192}", "\u{2194}"), ("->", "\u{2192}"), ("<-", "\u{2190}")]
        var t = text
        var again = true
        while again {
            again = false
            for (from, to) in swaps {
                if let r = t.range(of: from) {
                    t.replaceSubrange(r, with: to)
                    again = true
                    break
                }
            }
        }
        return t
    }

    /// The line a shape's + joins a new shape with: like the ones already
    /// on it (its colour and style), else an arrow in the shape's colour
    /// (like_line in wb_shapes.rs).
    static func likeLine(_ board: JSON, _ s: UInt64, color: JSON?) -> JSON {
        let ls = board["lines"]?.array ?? []
        let l = ls.first { $0["from"]?.uint == s } ?? ls.first { $0["to"]?.uint == s }
        var out: JSON = ["color": l?["color"] ?? color ?? [32, 32, 32]]
        guard let l else {
            out["arrow"] = true
            return out
        }
        for k in ["elbow", "dashed", "arrow"] where l[k]?.bool == true { out[k] = true }
        for k in ["start", "end"] { if let v = l[k]?.string, !v.isEmpty { out[k] = .string(v) } }
        return out
    }
}

extension WhiteboardView {
    /// A board's own JSON in the workspace copy.
    public static func json(_ data: JSON, _ id: UInt64) -> JSON? {
        data.at("extra.whiteboards")?.array?.first { $0["id"]?.uint == id }
    }
}

extension Edits {
    private static func changeBoardList(_ data: inout JSON, _ board: UInt64, _ change: (inout JSON) -> Bool) -> Bool {
        data.tryUpdateItem(at: "extra.whiteboards", id: board, change)
    }

    private static func nums(_ v: [Double]) -> JSON { .array(v.map(JSON.double)) }
    private static func colour(_ c: [Int]) -> JSON { .array(c.map { .int(Int64($0)) }) }

    /// A shape's place and size (resized with its corners, or moved).
    @discardableResult
    public static func placeShape(_ data: inout JSON, board: UInt64, shape: UInt64, rect: CGRect) -> Bool {
        changeBoardList(&data, board) { b in
            b.updateItem(at: "shapes", id: shape) { s in
                s["pos"] = nums([rect.minX, rect.minY])
                s["size"] = nums([rect.width, rect.height])
            }
        }
    }

    /// A shape's colour, words' alignment ("left", "right", "" the middle)
    /// or fill.
    @discardableResult
    public static func styleShape(_ data: inout JSON, board: UInt64, shape: UInt64, color: [Int]? = nil, align: String? = nil, filled: Bool? = nil) -> Bool {
        changeBoardList(&data, board) { b in
            b.updateItem(at: "shapes", id: shape) { s in
                if let color { s["color"] = colour(color) }
                if let align { s["align"] = align.isEmpty ? nil : .string(align) }
                if let filled { s["filled"] = filled ? .bool(true) : nil }
            }
        }
    }

    /// Several shapes and notes moved at once (a drag, a line-up): each
    /// one's new top left corner.
    @discardableResult
    public static func moveItems(_ data: inout JSON, board: UInt64, shapes: [UInt64: [Double]], notes: [UInt64: [Double]] = [:]) -> Bool {
        guard !shapes.isEmpty || !notes.isEmpty else { return false }
        return changeBoardList(&data, board) { b in
            for (id, p) in shapes { b.updateItem(at: "shapes", id: id) { $0["pos"] = nums(p) } }
            for (id, p) in notes { b.updateItem(at: "notes", id: id) { $0["pos"] = nums(p) } }
            return true
        }
    }

    /// Lines shapes up (`WhiteboardShapes.linedUp`).
    @discardableResult
    public static func lineUp(_ data: inout JSON, board: UInt64, shapes ids: [UInt64], _ k: Int) -> Bool {
        guard let b = WhiteboardView.json(data, board) else { return false }
        let (shapes, _) = WhiteboardView.shapesAndLines(b)
        return moveItems(&data, board: board, shapes: WhiteboardShapes.linedUp(shapes.filter { ids.contains($0.id) }, k))
    }

    /// Colours several shapes and lines at once.
    @discardableResult
    public static func colourItems(_ data: inout JSON, board: UInt64, shapes: [UInt64], lines: [UInt64], color: [Int]) -> Bool {
        changeBoardList(&data, board) { b in
            for id in shapes { b.updateItem(at: "shapes", id: id) { $0["color"] = colour(color) } }
            for id in lines { b.updateItem(at: "lines", id: id) { $0["color"] = colour(color) } }
            return true
        }
    }

    /// A line's colour, elbow or dashes.
    @discardableResult
    public static func styleLine(_ data: inout JSON, board: UInt64, line: UInt64, color: [Int]? = nil, elbow: Bool? = nil, dashed: Bool? = nil) -> Bool {
        changeBoardList(&data, board) { b in
            b.updateItem(at: "lines", id: line) { l in
                if let color { l["color"] = colour(color) }
                if let elbow { l["elbow"] = elbow ? .bool(true) : nil }
                if let dashed { l["dashed"] = dashed ? .bool(true) : nil }
            }
        }
    }

    /// How one end of a line looks (side 0 its start, 1 its end), from
    /// `WhiteboardShapes.ends`. An arrow at the end is kept as older apps
    /// keep it, in `arrow`.
    @discardableResult
    public static func setLineEnd(_ data: inout JSON, board: UInt64, line: UInt64, side: Int, key: String) -> Bool {
        let key = WhiteboardShapes.endKey(key)
        return changeBoardList(&data, board) { b in
            b.updateItem(at: "lines", id: line) { l in
                if side == 0 {
                    l["start"] = key.isEmpty ? nil : .string(key)
                } else {
                    l["arrow"] = key == "arrow" ? .bool(true) : nil
                    l["end"] = key.isEmpty || key == "arrow" ? nil : .string(key)
                }
            }
        }
    }

    /// A loose end of a line (side 0 `a`, 1 `b`) moved to `at`.
    @discardableResult
    public static func moveLineEnd(_ data: inout JSON, board: UInt64, line: UInt64, side: Int, to at: [Double]) -> Bool {
        changeBoardList(&data, board) { b in
            b.updateItem(at: "lines", id: line) { $0[side == 0 ? "a" : "b"] = nums(at) }
        }
    }

    /// A note's size (Sticky::size) or colour.
    @discardableResult
    public static func changeNote(_ data: inout JSON, board: UInt64, note: UInt64, size: [Double]? = nil, color: [Int]? = nil) -> Bool {
        changeBoardList(&data, board) { b in
            b.updateItem(at: "notes", id: note) { n in
                if let size { n["size"] = nums(size) }
                if let color { n["color"] = colour(color) }
            }
        }
    }

    /// What is picked goes: a shape takes the lines tied to it along
    /// (wb_delete_pick).
    @discardableResult
    public static func deleteItems(_ data: inout JSON, board: UInt64, shapes: [UInt64], lines: [UInt64], notes: [UInt64] = []) -> Bool {
        changeBoardList(&data, board) { b in
            var ss = b["shapes"]?.array ?? []
            var ls = b["lines"]?.array ?? []
            var ns = b["notes"]?.array ?? []
            let before = ss.count + ls.count + ns.count
            ss.removeAll { shapes.contains($0["id"]?.uint ?? 0) }
            ls.removeAll { l in
                lines.contains(l["id"]?.uint ?? 0) || shapes.contains(l["from"]?.uint ?? 0) || shapes.contains(l["to"]?.uint ?? 0)
            }
            ns.removeAll { notes.contains($0["id"]?.uint ?? 0) }
            guard ss.count + ls.count + ns.count != before else { return false }
            b["shapes"] = ss.isEmpty ? nil : .array(ss)
            b["lines"] = ls.isEmpty ? nil : .array(ls)
            if b["notes"] != nil { b["notes"] = .array(ns) }
            return true
        }
    }

    /// A shape like `shape` with its middle at `at` (empty, not filled; a
    /// table starts as a new one), joined to it by a line like the ones
    /// already on it (wb_add_joined).
    @discardableResult
    public static func addJoined(_ data: inout JSON, board: UInt64, to shape: UInt64, at: CGPoint, id: UInt64, lineId: UInt64) -> Bool {
        changeBoardList(&data, board) { b in
            guard let sj = b["shapes"]?.array?.first(where: { $0["id"]?.uint == shape }) else { return false }
            let s = BoardShape(sj)
            let table = s.kind == .table
            // from a picture: a box to write about it in
            let image = s.kind == .image
            let text = table ? WhiteboardShapes.newTable : ""
            let size = table ? [s.size[0], WhiteboardShapes.tableHeight(text)]
                : image ? [BoardShape.Kind.rect.newSize.width, BoardShape.Kind.rect.newSize.height] : s.size
            var n: JSON = ["id": .id(id), "kind": image ? "rect" : sj["kind"] ?? "rect",
                           "pos": nums([at.x - size[0] / 2, at.y - size[1] / 2]), "size": nums(size),
                           "text": .string(text), "color": sj["color"] ?? colour(s.color)]
            if !s.align.isEmpty { n["align"] = .string(s.align) }
            var l = WhiteboardShapes.likeLine(b, shape, color: sj["color"])
            l["id"] = .id(lineId)
            l["from"] = .id(shape)
            l["to"] = .id(id)
            l["a"] = nums([s.rect.midX, s.rect.midY])
            l["b"] = nums([at.x, at.y])
            b.append(at: "shapes", n)
            b.append(at: "lines", l)
            return true
        }
    }

    /// The + on side `dir` of a shape tapped: a shape joined to it at
    /// `WhiteboardShapes.nextSpot` (wb_grow).
    @discardableResult
    public static func grow(_ data: inout JSON, board: UInt64, shape: UInt64, dir: Int, id: UInt64, lineId: UInt64) -> Bool {
        guard let b = WhiteboardView.json(data, board) else { return false }
        let (shapes, _) = WhiteboardView.shapesAndLines(b)
        guard let s = shapes.first(where: { $0.id == shape }) else { return false }
        let spot = WhiteboardShapes.nextSpot(shapes, s, dir)
        return addJoined(&data, board: board, to: shape, at: CGPoint(x: spot.midX, y: spot.midY), id: id, lineId: lineId)
    }

    /// What dropping a + dragged from `shape` at `at` does (wb_grow_drop):
    /// over the shape itself, nothing; on another shape, a line to it (to
    /// the column row there on a table); on the empty board, a new shape
    /// there joined to it. Returns the new shape's id when one was made.
    public enum GrowDrop: Equatable, Sendable { case nothing, line, shape }

    @discardableResult
    public static func growDrop(_ data: inout JSON, board: UInt64, shape: UInt64, at: CGPoint, id: UInt64, lineId: UInt64) -> GrowDrop {
        guard let b = WhiteboardView.json(data, board) else { return .nothing }
        let (shapes, _) = WhiteboardView.shapesAndLines(b)
        guard let s = shapes.first(where: { $0.id == shape }) else { return .nothing }
        if WhiteboardShapes.onEdge(s.rect.insetBy(dx: -4, dy: -4), at) { return .nothing }
        guard let to = WhiteboardShapes.shape(at: at, in: shapes) else {
            return addJoined(&data, board: board, to: shape, at: at, id: id, lineId: lineId) ? .shape : .nothing
        }
        let row = WhiteboardShapes.rowAt(to, at)
        let ok = changeBoardList(&data, board) { b in
            let sj = b["shapes"]?.array?.first { $0["id"]?.uint == shape }
            var l = WhiteboardShapes.likeLine(b, shape, color: sj?["color"])
            l["id"] = .id(lineId)
            l["from"] = .id(shape)
            l["to"] = .id(to.id)
            if row > 0 { l["to_row"] = .int(Int64(row)) }
            l["a"] = nums([s.rect.midX, s.rect.midY])
            l["b"] = nums([at.x, at.y])
            b.append(at: "lines", l)
            return true
        }
        return ok ? .line : .nothing
    }

    /// A new empty column at the end of a table (wb_add_column); its height
    /// follows. Returns the new column's row (1 = first).
    @discardableResult
    public static func addColumn(_ data: inout JSON, board: UInt64, shape: UInt64) -> Int? {
        var row: Int?
        _ = changeBoardList(&data, board) { b in
            b.updateItem(at: "shapes", id: shape) { s in
                let text = (s["text"]?.string ?? "") + "\n"
                s["text"] = .string(text)
                if let w = s["size"]?.array?.first { s["size"] = [w, .double(WhiteboardShapes.tableHeight(text))] }
                row = WhiteboardShapes.tableColumns(text).count
            }
        }
        return row
    }
}
