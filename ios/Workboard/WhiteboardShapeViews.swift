// Drawing a whiteboard's shapes and lines as the Mac app does
// (src/app/more/wb_shapes.rs paint_shape_body, paint_line; wb_erd.rs
// paint_table_body, paint_table_text, paint_end), and the sheet that
// changes a shape's words.

import SwiftUI
import WorkboardKit

struct BoardPainter {
    let ctx: GraphicsContext
    let dark: Bool
    /// Where the board's top left corner is on screen (zero when the
    /// context is already moved and zoomed to the board).
    var offset: CGSize = .zero

    func screen(_ p: CGPoint) -> CGPoint { CGPoint(x: p.x + offset.width, y: p.y + offset.height) }
    func screen(_ r: CGRect) -> CGRect { r.offsetBy(dx: offset.width, dy: offset.height) }

    /// A dark pen colour shows as the text colour on a dark page (ink in
    /// src/widgets/paint.rs).
    func ink(_ c: [Int]) -> Color { dark && c.allSatisfy { $0 < 64 } ? .primary : Color(rgb: c) }

    var page: Color { Color(.systemBackground) }

    func shape(_ s: BoardShape, moved: CGSize = .zero) {
        let r = screen(s.rect).offsetBy(dx: moved.width, dy: moved.height)
        let col = ink(s.color)
        let fill: Color = s.filled ? col.opacity(0.28) : page
        let st = StrokeStyle(lineWidth: 2)
        func body(_ p: Path) {
            ctx.fill(p, with: .color(page))
            ctx.fill(p, with: .color(fill))
            ctx.stroke(p, with: .color(col), style: st)
        }
        switch s.kind {
        case .table:
            table(s, r, col)
            return
        case .image:
            // drawn under the strokes with its picture (`picture`)
            return
        case .text:
            if s.filled {
                ctx.fill(Path(roundedRect: r, cornerRadius: 4), with: .color(fill))
            } else if s.text.isEmpty {
                // an empty label would not show at all
                ctx.stroke(Path(r), with: .color(.secondary), style: StrokeStyle(lineWidth: 1, dash: [4, 3]))
            }
        case .pill: body(Path(roundedRect: r, cornerRadius: min(r.width, r.height) / 2))
        case .diamond:
            var p = Path()
            p.addLines([CGPoint(x: r.midX, y: r.minY), CGPoint(x: r.maxX, y: r.midY), CGPoint(x: r.midX, y: r.maxY), CGPoint(x: r.minX, y: r.midY)])
            p.closeSubpath()
            body(p)
        case .ellipse: body(Path(ellipseIn: r))
        case .rect: body(Path(roundedRect: r, cornerRadius: min(min(r.width, r.height) * 0.12, 10)))
        }
        guard !s.text.isEmpty else { return }
        let area: CGRect = switch s.kind {
        case .diamond: r.insetBy(dx: r.width * 0.19, dy: r.height * 0.25)
        case .ellipse: r.insetBy(dx: r.width * 0.14, dy: r.height * 0.14)
        case .pill: r.insetBy(dx: r.height * 0.3 + 6, dy: 6)
        case .text: r.insetBy(dx: 4, dy: 2)
        default: r.insetBy(dx: 10, dy: 10)
        }
        let font: Font = s.kind == .text ? .system(size: 15, weight: .bold) : .system(size: 14)
        let align: TextAlignment = s.align == "left" ? .leading : s.align == "right" ? .trailing : .center
        let t = ctx.resolve(Text(s.text).font(font).foregroundStyle(.primary))
        let size = t.measure(in: CGSize(width: max(area.width, 1), height: .infinity))
        let x: CGFloat = switch align {
        case .leading: area.minX
        case .trailing: area.maxX - size.width
        default: area.midX - size.width / 2
        }
        var c = ctx
        c.clip(to: Path(r))
        c.draw(t, in: CGRect(x: x, y: area.midY - size.height / 2, width: size.width, height: size.height))
    }

    func table(_ s: BoardShape, _ r: CGRect, _ col: Color) {
        let k = r.height / WhiteboardShapes.tableHeight(s.text)
        let rad = min(6 * k, 8)
        let outline = Path(roundedRect: r, cornerRadius: rad)
        ctx.fill(outline, with: .color(page))
        if s.filled { ctx.fill(outline, with: .color(col.opacity(0.12))) }
        let head = CGRect(x: r.minX, y: r.minY, width: r.width, height: WhiteboardShapes.tableHead * k)
        let band = Path(roundedRect: head, cornerRadii: RectangleCornerRadii(topLeading: rad, topTrailing: rad))
        ctx.fill(band, with: .color(col.opacity(s.filled ? 0.45 : 0.28)))
        var hl = Path()
        hl.move(to: CGPoint(x: r.minX, y: head.maxY))
        hl.addLine(to: CGPoint(x: r.maxX, y: head.maxY))
        ctx.stroke(hl, with: .color(col), lineWidth: 2)
        let cols = WhiteboardShapes.tableColumns(s.text)
        for i in 1..<max(cols.count, 1) {
            let y = head.maxY + Double(i) * WhiteboardShapes.tableRow * k
            var p = Path()
            p.move(to: CGPoint(x: r.minX + 1, y: y))
            p.addLine(to: CGPoint(x: r.maxX - 1, y: y))
            ctx.stroke(p, with: .color(col.opacity(0.25)), lineWidth: 1)
        }
        ctx.stroke(outline, with: .color(col), lineWidth: 2)
        var c = ctx
        c.clip(to: Path(r))
        let pad = 10.0
        let name = c.resolve(Text(WhiteboardShapes.tableName(s.text)).font(.system(size: 14, weight: .bold)).foregroundStyle(.primary))
        c.draw(name, at: CGPoint(x: head.minX + pad, y: head.midY), anchor: .leading)
        for (i, line) in cols.enumerated() {
            let row = CGRect(x: r.minX, y: head.maxY + Double(i) * WhiteboardShapes.tableRow * k, width: r.width, height: WhiteboardShapes.tableRow * k)
            let col = WhiteboardShapes.parseColumn(line)
            var x = row.minX + pad
            let badge: (String, Color)? = col.pk ? ("PK", Color(rgb: [0xd9, 0x8e, 0x04])) : col.fk ? ("FK", Color(rgb: [0x1f, 0x7a, 0xe0])) : col.unique ? ("UK", Color(rgb: [0x7a, 0x5a, 0xf8])) : nil
            if let (label, bc) = badge {
                let br = CGRect(x: x, y: row.midY - 8, width: 20, height: 16)
                c.fill(Path(roundedRect: br, cornerRadius: 4), with: .color(bc.opacity(0.16)))
                c.draw(Text(label).font(.system(size: 10, weight: .bold)).foregroundStyle(bc), at: CGPoint(x: br.midX, y: br.midY))
            }
            x += 26
            let n = c.resolve(Text(col.name).font(.system(size: 13, weight: col.pk ? .bold : .regular)).foregroundStyle(.primary))
            let nameEnd = x + n.measure(in: row.size).width
            c.draw(n, at: CGPoint(x: x, y: row.midY), anchor: .leading)
            if !col.rest.isEmpty {
                let t = c.resolve(Text(col.rest).font(.system(size: 12)).foregroundStyle(.secondary))
                let tx = max(row.maxX - pad - t.measure(in: row.size).width, nameEnd + 8)
                c.draw(t, at: CGPoint(x: tx, y: row.midY), anchor: .leading)
            }
        }
    }

    func line(_ l: BoardLine, _ shapes: [BoardShape], picked: Bool = false) {
        var pts = WhiteboardShapes.linePath(l, shapes).map(screen)
        guard pts.count >= 2 else { return }
        let w = 2.0
        let col = ink(l.color)
        if picked {
            ctx.stroke(polyline(pts), with: .color(Color.wbAccent.opacity(0.25)), lineWidth: w + 8)
        }
        let room = max(w * 5, 10) * 1.6
        // each end points along the last stretch before it with any length
        func dir(_ rev: Bool) -> (CGPoint, CGVector)? {
            let tip = rev ? pts[pts.count - 1] : pts[0]
            let rest = rev ? Array(pts.reversed().dropFirst()) : Array(pts.dropFirst())
            guard let back = rest.first(where: { hypot(tip.x - $0.x, tip.y - $0.y) > 0.5 }) else { return nil }
            let n = hypot(tip.x - back.x, tip.y - back.y)
            guard n > min(room, max(n, 8)) * 0.99 || n > room else { return nil }
            return (tip, CGVector(dx: (tip.x - back.x) / n, dy: (tip.y - back.y) / n))
        }
        let ends = [(l.startLook, dir(false)), (l.endLook, dir(true))]
        for (k, (key, at)) in ends.enumerated() {
            guard !key.isEmpty, let (tip, d) = at else { continue }
            let stop = end(key, tip, d, w, col)
            if k == 0 { pts[0] = stop } else { pts[pts.count - 1] = stop }
        }
        ctx.stroke(polyline(pts), with: .color(col), style: StrokeStyle(lineWidth: w, lineCap: .round, lineJoin: .round, dash: l.dashed ? [w * 4, w * 3] : []))
        if !l.text.isEmpty {
            let mid = WhiteboardShapes.pathMiddle(pts)
            let t = ctx.resolve(Text(l.text).font(.system(size: 13)).foregroundStyle(.primary))
            let s = t.measure(in: CGSize(width: 400, height: 100))
            let r = CGRect(x: mid.x - s.width / 2 - 5, y: mid.y - s.height / 2 - 2, width: s.width + 10, height: s.height + 4)
            ctx.fill(Path(roundedRect: r, cornerRadius: 4), with: .color(Color(.secondarySystemBackground)))
            ctx.draw(t, at: mid)
        }
    }

    /// A pen stroke; a single point shows as a dot.
    func stroke(_ pts: [[Double]], _ c: [Int], _ w: Double) {
        guard let first = pts.first else { return }
        var p = Path()
        p.move(to: screen(CGPoint(x: first[0], y: first[1])))
        if pts.count == 1 { p.addLine(to: screen(CGPoint(x: first[0] + 0.1, y: first[1]))) }
        for q in pts.dropFirst() { p.addLine(to: screen(CGPoint(x: q[0], y: q[1]))) }
        ctx.stroke(p, with: .color(ink(c)), style: StrokeStyle(lineWidth: w, lineCap: .round, lineJoin: .round))
    }

    func polyline(_ pts: [CGPoint]) -> Path {
        var p = Path()
        p.addLines(pts)
        return p
    }

    /// End `key` at `tip`, the line coming in along `d`; returns where the
    /// line itself stops (short of an arrow head).
    func end(_ key: String, _ tip: CGPoint, _ d: CGVector, _ w: Double, _ col: Color) -> CGPoint {
        let s = max(w * 5, 10)
        let n = CGVector(dx: -d.dy, dy: d.dx)
        func at(_ back: Double, _ side: Double = 0) -> CGPoint {
            CGPoint(x: tip.x - d.dx * back + n.dx * side, y: tip.y - d.dy * back + n.dy * side)
        }
        func seg(_ a: CGPoint, _ b: CGPoint) {
            var p = Path()
            p.move(to: a)
            p.addLine(to: b)
            ctx.stroke(p, with: .color(col), lineWidth: w)
        }
        func bar(_ b: Double) { seg(at(b, s * 0.5), at(b, -s * 0.5)) }
        func ring(_ b: Double) {
            let m = at(b)
            let c = Path(ellipseIn: CGRect(x: m.x - s * 0.3, y: m.y - s * 0.3, width: s * 0.6, height: s * 0.6))
            ctx.fill(c, with: .color(page))
            ctx.stroke(c, with: .color(col), lineWidth: w)
        }
        func crow() {
            seg(at(s), at(0, s * 0.55))
            seg(at(s), at(0, -s * 0.55))
        }
        switch key {
        case "arrow":
            let head = max(w * 4, 7)
            var p = Path()
            p.addLines([tip, at(head, head * 0.5), at(head, -head * 0.5)])
            p.closeSubpath()
            ctx.fill(p, with: .color(col))
            return at(head * 0.8)
        case "one": bar(s * 0.6)
        case "only_one": bar(s * 0.45); bar(s * 0.9)
        case "zero_one": bar(s * 0.45); ring(s * 1.15)
        case "many": crow()
        case "one_many": crow(); bar(s * 1.2)
        case "zero_many": crow(); ring(s * 1.5)
        default: break
        }
        return tip
    }
}

extension BoardShape.Kind {
    /// SHAPE_KINDS' names in src/app/more/wb_shapes.rs.
    var title: LocalizedStringKey {
        switch self {
        case .rect: "Rectangle"
        case .pill: "Rounded rectangle"
        case .diamond: "Diamond"
        case .ellipse: "Circle"
        case .text: "Text"
        case .table: "Database table"
        case .image: "Picture"
        }
    }

    var systemImage: String {
        switch self {
        case .rect: "rectangle"
        case .pill: "capsule"
        case .diamond: "diamond"
        case .ellipse: "circle"
        case .text: "textformat"
        case .table: "tablecells"
        case .image: "photo"
        }
    }
}

/// A shape's words (a table: its name, then a column per line), Fill and
/// Delete. "->" typed becomes an arrow, and a label grows to hold its words,
/// as on the Mac.
struct ShapeEditor: View {
    @Environment(\.dismiss) private var dismiss
    let shape: BoardShape
    /// The words, the fill, and a label's new size (nil: as it was).
    let save: (String, Bool, CGSize?) -> Void
    let delete: () -> Void
    @State private var text = ""
    @State private var filled = false

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    TextEditor(text: $text)
                        .font(shape.kind == .table ? .body.monospaced() : .body)
                        .frame(minHeight: 120)
                        .accessibilityIdentifier("shapeText")
                } footer: {
                    if shape.kind == .table {
                        Text("The first line is the table's name; each line after it is a column, like \"team_id bigint FK -> teams.id\".")
                    }
                }
                Toggle("Fill", isOn: $filled).accessibilityIdentifier("shapeFill")
                Button("Delete", role: .destructive) {
                    delete()
                    dismiss()
                }
                .accessibilityIdentifier("shapeDelete")
            }
            .navigationTitle(shape.kind.title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Save") {
                        let t = WhiteboardShapes.arrowsIn(text)
                        var size: CGSize?
                        if shape.kind == .text {
                            let now = CGSize(width: shape.size[0], height: shape.size[1])
                            let fit = Self.labelSize(t, atLeast: now)
                            if fit != now { size = fit }
                        }
                        save(t, filled, size)
                        dismiss()
                    }
                    .accessibilityIdentifier("shapeSave")
                }
            }
            .onAppear {
                text = shape.text
                filled = shape.filled
            }
        }
        .presentationDetents([.medium, .large])
    }

    /// How big a label is to hold `text` (fit_label in wb_shapes.rs): as
    /// wide as its longest line (up to 600), then as tall as its wrapped
    /// lines; never smaller than `atLeast`.
    static func labelSize(_ text: String, atLeast: CGSize = CGSize(width: 40, height: 32)) -> CGSize {
        let attrs: [NSAttributedString.Key: Any] = [.font: UIFont.boldSystemFont(ofSize: 15)]
        let s = text as NSString
        let huge = CGFloat.greatestFiniteMagnitude
        let one = s.boundingRect(with: CGSize(width: huge, height: huge), options: [.usesLineFragmentOrigin], attributes: attrs, context: nil)
        let w = max(atLeast.width, min(ceil(one.width) + 14, 600))
        let wrapped = s.boundingRect(with: CGSize(width: max(w - 8, 1), height: huge), options: [.usesLineFragmentOrigin], attributes: attrs, context: nil)
        return CGSize(width: w, height: max(atLeast.height, ceil(wrapped.height) + 8))
    }
}
