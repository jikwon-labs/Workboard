// The bars and pictures around a whiteboard: the bar over what the Select
// tool picked (colour, fill, alignment, a line's ends and style, lining
// shapes up, copy, delete; the Mac's in src/app/more/wb_shapes.rs
// wb_pick_bar), the Line tool's style, the templates' cards with their
// pictures, a board's small picture in the list, and the two fingers that
// move and zoom the board.

import SwiftUI
import UIKit
import WorkboardKit

/// The bar over the things picked with the Select tool.
struct PickBar: View {
    let board: WhiteboardView
    let pick: BoardPick
    let actions: Actions

    struct Actions {
        var colour: ([Int]) -> Void
        var fill: (UInt64, Bool) -> Void
        var align: (UInt64, String) -> Void
        var copySQL: (BoardShape) -> Void
        var lineStyle: (UInt64, Bool?, Bool?) -> Void
        var lineEnd: (UInt64, Int, String) -> Void
        var lineUp: (Int) -> Void
        var edit: () -> Void
        var copy: () -> Void
        var cut: () -> Void
        var duplicate: () -> Void
        var delete: () -> Void
    }

    /// A note's colours (WB_COLORS but black, then every other of the
    /// Mac's status colours from the sixth).
    static let noteColours: [[Int]] = Array(WhiteboardView.colors.dropFirst()) +
        [[0x3d, 0xb8, 0x8b], [0xf8, 0xae, 0x00], [0xd3, 0x3d, 0x44], [0xb6, 0x60, 0xe0], [0x65, 0x6f, 0x7d]]

    /// ALIGNS in wb_shapes.rs: (saved, name, picture).
    static let aligns: [(String, LocalizedStringKey, String)] = [
        ("left", "Align left", "text.alignleft"), ("", "Align centre", "text.aligncenter"), ("right", "Align right", "text.alignright"),
    ]

    /// LINE_UPS in wb_shapes.rs: (name, picture).
    static let lineUps: [(LocalizedStringKey, String)] = [
        ("Align left", "align.horizontal.left"), ("Align centre", "align.horizontal.center"), ("Align right", "align.horizontal.right"),
        ("Align top", "align.vertical.top"), ("Align middle", "align.vertical.center"), ("Align bottom", "align.vertical.bottom"),
    ]

    /// ENDS in wb_erd.rs: the names of the ends a line can have.
    static let endNames: [String: LocalizedStringKey] = [
        "": "None", "arrow": "Arrow", "one": "One", "only_one": "Only one", "zero_one": "Zero or one",
        "many": "Many", "one_many": "One or many", "zero_many": "Zero or many",
    ]

    var body: some View {
        HStack(spacing: 2) {
            if let id = pick.note, let n = board.notes.first(where: { $0.id == id }) {
                colourMenu(n.color, Self.noteColours)
                button("Edit text", "pencil", id: "pickEdit", actions.edit)
            } else if let id = pick.shape, let s = board.shapes.first(where: { $0.id == id }), s.kind == .image {
                // a picture has no colour, fill or words to set
                moreMenu
            } else if let id = pick.shape, let s = board.shapes.first(where: { $0.id == id }) {
                colourMenu(s.color, WhiteboardView.colors)
                if s.kind != .text {
                    toggle("Fill", Image(systemName: s.filled ? "square.fill" : "square"), on: s.filled, id: "pickFill") { actions.fill(id, !s.filled) }
                }
                if s.kind == .table {
                    Button { actions.copySQL(s) } label: {
                        Text(verbatim: "SQL").font(.system(size: 13, weight: .bold)).frame(width: 40, height: 36).contentShape(Rectangle())
                    }
                    .foregroundStyle(.primary)
                    .accessibilityLabel("Copy as SQL")
                    .accessibilityIdentifier("pickSQL")
                } else {
                    alignMenu(s)
                }
                button("Edit text", "pencil", id: "pickEdit", actions.edit)
                moreMenu
            } else if let id = pick.line, let l = board.lines.first(where: { $0.id == id }) {
                colourMenu(l.color, WhiteboardView.colors)
                toggle("Turn at right angles", Image(uiImage: BoardIcons.elbow), on: l.elbow, id: "pickElbow") { actions.lineStyle(id, !l.elbow, nil) }
                toggle("Dashed", Image(uiImage: BoardIcons.dashed), on: l.dashed, id: "pickDashed") { actions.lineStyle(id, nil, !l.dashed) }
                endMenu(l, side: 0)
                endMenu(l, side: 1)
                button("Write on the line", "textformat", id: "pickEdit", actions.edit)
            } else {
                let first = board.shapes.first { pick.shapes.contains($0.id) }?.color ?? board.lines.first { pick.lines.contains($0.id) }?.color
                colourMenu(first ?? WhiteboardView.colors[0], WhiteboardView.colors)
                if pick.shapes.count >= 2 { lineUpMenu }
                moreMenu
                Text(verbatim: "\(pick.count)")
                    .font(.footnote.monospacedDigit().weight(.semibold))
                    .foregroundStyle(.secondary)
                    .frame(minWidth: 24)
                    .accessibilityLabel(Text("\(pick.count) picked"))
            }
            Button(role: .destructive) { actions.delete() } label: {
                Image(systemName: "trash").frame(width: 40, height: 36).contentShape(Rectangle())
            }
            .foregroundStyle(.red)
            .keyboardShortcut(.delete, modifiers: [])
            .accessibilityLabel("Delete")
            .accessibilityIdentifier("pickDelete")
        }
        .font(.system(size: 17))
        .padding(.horizontal, 4)
        .padding(.vertical, 2)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 14))
        .overlay(RoundedRectangle(cornerRadius: 14).stroke(Color.primary.opacity(0.08)))
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("pickBar")
    }

    func button(_ name: LocalizedStringKey, _ image: String, id: String, _ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: image).frame(width: 40, height: 36).contentShape(Rectangle())
        }
        .foregroundStyle(.primary)
        .accessibilityLabel(name)
        .accessibilityIdentifier(id)
    }

    func toggle(_ name: LocalizedStringKey, _ image: Image, on: Bool, id: String, _ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            image
                .frame(width: 40, height: 36)
                .background(on ? Color.wbAccent.opacity(0.16) : .clear, in: RoundedRectangle(cornerRadius: 8))
                .contentShape(Rectangle())
        }
        .foregroundStyle(on ? Color.wbAccent : .primary)
        .accessibilityLabel(name)
        .accessibilityAddTraits(on ? .isSelected : [])
        .accessibilityIdentifier(id)
    }

    func colourMenu(_ now: [Int], _ choices: [[Int]]) -> some View {
        Menu {
            Picker("Color", selection: Binding(get: { now }, set: { actions.colour($0) })) {
                ForEach(choices, id: \.self) { c in
                    Label { Text(verbatim: "") } icon: { Image(systemName: "circle.fill").foregroundStyle(Color(rgb: c)) }.tag(c)
                }
            }
            .pickerStyle(.palette)
        } label: {
            Circle().fill(Color(rgb: now)).frame(width: 22, height: 22)
                .overlay(Circle().stroke(Color.primary.opacity(0.3), lineWidth: 1))
                .frame(width: 40, height: 36)
                .contentShape(Rectangle())
        }
        .accessibilityLabel("Color")
        .accessibilityIdentifier("pickColor")
    }

    func alignMenu(_ s: BoardShape) -> some View {
        let now = Self.aligns.first { $0.0 == s.align } ?? Self.aligns[1]
        return Menu {
            Picker("Align text", selection: Binding(get: { s.align }, set: { actions.align(s.id, $0) })) {
                ForEach(Self.aligns, id: \.0) { a in Label(a.1, systemImage: a.2).tag(a.0) }
            }
        } label: {
            Image(systemName: now.2).frame(width: 40, height: 36).contentShape(Rectangle())
        }
        .foregroundStyle(.primary)
        .accessibilityLabel("Align text")
        .accessibilityIdentifier("pickAlign")
    }

    var lineUpMenu: some View {
        Menu {
            ForEach(Self.lineUps.indices, id: \.self) { k in
                Button { actions.lineUp(k) } label: { Label(Self.lineUps[k].0, systemImage: Self.lineUps[k].1) }
                if k == 2 { Divider() }
            }
        } label: {
            Image(systemName: "align.horizontal.left").frame(width: 40, height: 36).contentShape(Rectangle())
        }
        .foregroundStyle(.primary)
        .accessibilityLabel("Align shapes")
        .accessibilityIdentifier("pickLineUp")
    }

    func endMenu(_ l: BoardLine, side: Int) -> some View {
        let now = side == 0 ? l.startLook : l.endLook
        return Menu {
            Picker(side == 0 ? "How the line starts" : "How the line ends", selection: Binding(get: { now }, set: { actions.lineEnd(l.id, side, $0) })) {
                ForEach(WhiteboardShapes.ends, id: \.self) { key in
                    Label { Text(Self.endNames[key] ?? "None") } icon: { Image(uiImage: BoardIcons.end(key, start: side == 0)) }.tag(key)
                }
            }
        } label: {
            Image(uiImage: BoardIcons.end(now, start: side == 0)).frame(width: 40, height: 36).contentShape(Rectangle())
        }
        .foregroundStyle(.primary)
        .accessibilityLabel(side == 0 ? "How the line starts" : "How the line ends")
        .accessibilityIdentifier(side == 0 ? "pickStart" : "pickEnd")
    }

    var moreMenu: some View {
        Menu {
            Button { actions.copy() } label: { Label("Copy", systemImage: "doc.on.doc") }
                .accessibilityIdentifier("pickCopy")
            Button { actions.cut() } label: { Label("Cut", systemImage: "scissors") }
            Button { actions.duplicate() } label: { Label("Duplicate", systemImage: "plus.square.on.square") }
                .accessibilityIdentifier("pickDuplicate")
        } label: {
            Image(systemName: "ellipsis").frame(width: 40, height: 36).contentShape(Rectangle())
        }
        .foregroundStyle(.primary)
        .accessibilityLabel("More")
        .accessibilityIdentifier("pickMore")
    }
}

/// The Line tool's style: elbow, dashed and an arrow at the end (the Mac's
/// STYLE_TOGGLES).
struct LineStyleBar: View {
    @Binding var style: BoardLineStyle

    var body: some View {
        HStack(spacing: 2) {
            toggle("Turn at right angles", BoardIcons.elbow, on: style.elbow, id: "lineElbow") { style.elbow.toggle() }
            toggle("Dashed", BoardIcons.dashed, on: style.dashed, id: "lineDashed") { style.dashed.toggle() }
            toggle("Arrow at the end", BoardIcons.arrow, on: style.arrow, id: "lineArrow") {
                style.arrow.toggle()
                style.end = ""
            }
        }
        .padding(.horizontal, 4)
        .padding(.vertical, 2)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 14))
        .overlay(RoundedRectangle(cornerRadius: 14).stroke(Color.primary.opacity(0.08)))
    }

    func toggle(_ name: LocalizedStringKey, _ image: UIImage, on: Bool, id: String, _ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(uiImage: image)
                .frame(width: 44, height: 36)
                .background(on ? Color.wbAccent.opacity(0.16) : .clear, in: RoundedRectangle(cornerRadius: 8))
                .contentShape(Rectangle())
        }
        .foregroundStyle(on ? Color.wbAccent : .primary)
        .accessibilityLabel(name)
        .accessibilityAddTraits(on ? .isSelected : [])
        .accessibilityIdentifier(id)
    }
}

/// The Select tool's hint while nothing is picked.
struct SelectHint: View {
    var body: some View {
        Text("Touch and hold, then drag, to pick several.")
            .font(.footnote)
            .foregroundStyle(.secondary)
            .multilineTextAlignment(.center)
            .padding(.horizontal, 12)
            .padding(.vertical, 6)
            .background(.regularMaterial, in: Capsule())
            .allowsHitTesting(false)
    }
}

// MARK: templates

/// A template's card in the list of boards: its picture, name and what it
/// is for (nil: a blank board).
struct TemplateCard: View {
    let template: BoardTemplate?
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            VStack(alignment: .leading, spacing: 4) {
                ZStack {
                    RoundedRectangle(cornerRadius: 10)
                        .fill(template.map { Color(rgb: $0.color).opacity(0.1) } ?? Color(.secondarySystemBackground))
                    if let template {
                        TemplatePreview(template: template).padding(10)
                    } else {
                        RoundedRectangle(cornerRadius: 6)
                            .strokeBorder(Color.secondary, style: StrokeStyle(lineWidth: 1.5, dash: [4, 3]))
                            .frame(width: 36, height: 36)
                            .overlay(Image(systemName: "plus").foregroundStyle(.secondary))
                    }
                }
                .frame(width: 150, height: 84)
                Text(LocalizedStringKey(template?.name ?? "Start from scratch"))
                    .font(.subheadline.weight(.semibold))
                    .lineLimit(1)
                Text(LocalizedStringKey(template?.blurb ?? "A blank board"))
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(2, reservesSpace: true)
                    .multilineTextAlignment(.leading)
            }
            .frame(width: 150, alignment: .leading)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("template-\(template?.name ?? "blank")")
    }
}

/// A template's shapes and lines drawn small, in its colour.
struct TemplatePreview: View {
    let template: BoardTemplate
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        let (shapes, lines) = template.preview
        BoardMiniature(shapes: shapes, lines: lines, strokes: [], notes: [], dark: scheme == .dark)
    }
}

/// The templates to fill a board with (the board's menu, "Add a template").
struct TemplatePicker: View {
    @Environment(\.dismiss) private var dismiss
    let pick: (BoardTemplate) -> Void

    var body: some View {
        NavigationStack {
            List(BoardTemplate.all) { t in
                Button {
                    pick(t)
                    dismiss()
                } label: {
                    HStack(spacing: 12) {
                        TemplatePreview(template: t)
                            .padding(6)
                            .frame(width: 84, height: 56)
                            .background(Color(rgb: t.color).opacity(0.1), in: RoundedRectangle(cornerRadius: 8))
                        VStack(alignment: .leading, spacing: 2) {
                            Text(LocalizedStringKey(t.name)).fontWeight(.medium)
                            Text(LocalizedStringKey(t.blurb)).font(.caption).foregroundStyle(.secondary)
                        }
                    }
                }
                .foregroundStyle(.primary)
                .accessibilityIdentifier("template-\(t.name)")
            }
            .navigationTitle("Add a template")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
            }
        }
        .presentationDetents([.medium, .large])
    }
}

/// A board's small picture for its row in the list.
struct BoardThumbnail: View {
    let board: WhiteboardView
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        BoardMiniature(shapes: board.shapes, lines: board.lines, strokes: board.strokes, notes: board.notes, dark: scheme == .dark)
            .padding(5)
            .background(Color(.secondarySystemBackground), in: RoundedRectangle(cornerRadius: 6))
            .accessibilityHidden(true)
    }
}

/// Everything on a board scaled to fit (paint_thumbnail in wb_library.rs).
struct BoardMiniature: View {
    let shapes: [BoardShape]
    let lines: [BoardLine]
    let strokes: [StrokeView]
    let notes: [StickyView]
    let dark: Bool

    var body: some View {
        Canvas { ctx, size in
            var bb: CGRect?
            func add(_ r: CGRect) { bb = bb.map { $0.union(r) } ?? r }
            for s in shapes { add(s.rect) }
            for n in notes { add(n.rect) }
            for s in strokes { for p in s.points { add(CGRect(x: p[0], y: p[1], width: 0, height: 0)) } }
            for l in lines { for p in WhiteboardShapes.linePath(l, shapes) { add(CGRect(origin: p, size: .zero)) } }
            guard let bb, bb.width > 0 || bb.height > 0 else { return }
            let k = min(size.width / max(bb.width, 1), size.height / max(bb.height, 1), 1)
            var c = ctx
            c.translateBy(x: (size.width - bb.width * k) / 2 - bb.minX * k, y: (size.height - bb.height * k) / 2 - bb.minY * k)
            c.scaleBy(x: k, y: k)
            let p = BoardPainter(ctx: c, dark: dark)
            for n in notes { c.fill(Path(roundedRect: n.rect, cornerRadius: 4), with: .color(Color(rgb: n.color).opacity(0.85))) }
            // pictures as where they are (a card doesn't fetch them)
            for s in shapes where s.kind == .image { p.picture(s, nil) }
            for l in lines { p.line(l, shapes) }
            for s in shapes { p.shape(s) }
            for s in strokes { p.stroke(s.points, s.color, s.width) }
        }
    }
}

// MARK: pictures

/// Small line pictures for the bars and menus (the Mac's paint_end_icon,
/// paint_style_icon), as template images that take the tint.
enum BoardIcons {
    private static func draw(_ size: CGSize = CGSize(width: 26, height: 20), _ f: (CGContext) -> Void) -> UIImage {
        UIGraphicsImageRenderer(size: size).image { r in
            let c = r.cgContext
            c.setStrokeColor(UIColor.black.cgColor)
            c.setFillColor(UIColor.black.cgColor)
            c.setLineWidth(1.5)
            c.setLineCap(.round)
            f(c)
        }
        .withRenderingMode(.alwaysTemplate)
    }

    static let elbow = draw { c in
        c.addLines(between: [CGPoint(x: 6, y: 4), CGPoint(x: 13, y: 4), CGPoint(x: 13, y: 16), CGPoint(x: 20, y: 16)])
        c.strokePath()
    }

    static let dashed = draw { c in
        for x in [4.0, 10, 16] {
            c.move(to: CGPoint(x: x, y: 10))
            c.addLine(to: CGPoint(x: x + 4, y: 10))
        }
        c.strokePath()
    }

    static let arrow = draw { c in
        c.move(to: CGPoint(x: 4, y: 10))
        c.addLine(to: CGPoint(x: 16, y: 10))
        c.strokePath()
        c.addLines(between: [CGPoint(x: 22, y: 10), CGPoint(x: 15, y: 5.5), CGPoint(x: 15, y: 14.5)])
        c.fillPath()
    }

    /// A pen width: a level line that thick.
    static func width(_ w: Double) -> UIImage {
        draw(CGSize(width: 26, height: 20)) { c in
            c.setLineWidth(min(w, 12))
            c.move(to: CGPoint(x: 6, y: 10))
            c.addLine(to: CGPoint(x: 20, y: 10))
            c.strokePath()
        }
    }

    private static var ends: [String: UIImage] = [:]

    /// A line with end `key` (ENDS) at its right, or at its left for a
    /// line's start.
    static func end(_ key: String, start: Bool) -> UIImage {
        let k = key + (start ? "<" : ">")
        if let i = ends[k] { return i }
        let i = draw { c in
            let mid = CGPoint(x: 13, y: 10)
            let dx: CGFloat = start ? -1 : 1
            let tip = CGPoint(x: mid.x + dx * 9, y: mid.y)
            let tail = CGPoint(x: mid.x - dx * 9, y: mid.y)
            let s: CGFloat = 10
            func at(_ back: CGFloat, _ side: CGFloat = 0) -> CGPoint { CGPoint(x: tip.x - dx * back, y: tip.y + side) }
            func seg(_ a: CGPoint, _ b: CGPoint) {
                c.move(to: a)
                c.addLine(to: b)
                c.strokePath()
            }
            func bar(_ b: CGFloat) { seg(at(b, s * 0.5), at(b, -s * 0.5)) }
            func ring(_ b: CGFloat) {
                let m = at(b)
                let r = CGRect(x: m.x - s * 0.3, y: m.y - s * 0.3, width: s * 0.6, height: s * 0.6)
                c.setBlendMode(.clear)
                c.fillEllipse(in: r)
                c.setBlendMode(.normal)
                c.strokeEllipse(in: r)
            }
            func crow() {
                seg(at(s), at(0, s * 0.55))
                seg(at(s), at(0, -s * 0.55))
            }
            var stop = tip
            switch key {
            case "arrow":
                let head: CGFloat = 7
                c.addLines(between: [tip, at(head, head * 0.5), at(head, -head * 0.5)])
                c.fillPath()
                stop = at(head * 0.8)
            case "one": bar(s * 0.6)
            case "only_one": bar(s * 0.45); bar(s * 0.9)
            case "zero_one": bar(s * 0.45)
            case "many": crow()
            case "one_many": crow(); bar(s * 1.2)
            case "zero_many": crow()
            default: break
            }
            // the line, then the rings over it
            let ringAt: CGFloat? = key == "zero_one" ? s * 1.15 : key == "zero_many" ? s * 1.5 : nil
            seg(tail, stop)
            if let ringAt { ring(ringAt) }
        }
        ends[k] = i
        return i
    }
}

// MARK: two fingers

/// Two fingers on the board: where they are between them and how far
/// apart, to move and zoom it. The fingers are watched from the window
/// without taking any touches, so a finger's drawing or dragging still gets
/// them (and stops when the second finger comes down).
struct TwoFingers: UIViewRepresentable {
    enum Phase { case began, changed, ended }
    let report: (Phase, CGPoint, CGFloat) -> Void

    func makeUIView(context: Context) -> Area {
        let v = Area()
        v.isUserInteractionEnabled = false
        v.spy.report = report
        return v
    }

    func updateUIView(_ v: Area, context: Context) { v.spy.report = report }

    final class Area: UIView {
        let spy = TwoFingerSpy()

        override func didMoveToWindow() {
            super.didMoveToWindow()
            spy.view?.removeGestureRecognizer(spy)
            spy.area = self
            window?.addGestureRecognizer(spy)
        }
    }
}

final class TwoFingerSpy: UIGestureRecognizer, UIGestureRecognizerDelegate {
    var report: (TwoFingers.Phase, CGPoint, CGFloat) -> Void = { _, _, _ in }
    weak var area: UIView?
    private var fingers: [UITouch] = []
    private var on = false

    init() {
        super.init(target: nil, action: nil)
        cancelsTouchesInView = false
        delaysTouchesBegan = false
        delaysTouchesEnded = false
        delegate = self
    }

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) {
        guard let area else { return }
        for t in touches where fingers.count < 2 && area.bounds.contains(t.location(in: area)) { fingers.append(t) }
        if fingers.count == 2, !on {
            on = true
            send(.began)
        }
    }

    override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent) {
        if on { send(.changed) }
    }

    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent) { lifted(touches) }
    override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent) { lifted(touches) }

    private func lifted(_ touches: Set<UITouch>) {
        if on, fingers.contains(where: { touches.contains($0) }) {
            on = false
            send(.ended)
        }
        fingers.removeAll { touches.contains($0) }
        if fingers.isEmpty { state = .failed }
    }

    private func send(_ phase: TwoFingers.Phase) {
        guard let area, fingers.count == 2 || phase == .ended else { return }
        let ps = fingers.map { $0.location(in: area) }
        guard ps.count == 2 else { return report(.ended, .zero, 0) }
        report(phase, CGPoint(x: (ps[0].x + ps[1].x) / 2, y: (ps[0].y + ps[1].y) / 2), hypot(ps[0].x - ps[1].x, ps[0].y - ps[1].y))
    }

    override func reset() {
        if on { report(.ended, .zero, 0) }
        on = false
        fingers = []
    }

    override func canPrevent(_ preventedGestureRecognizer: UIGestureRecognizer) -> Bool { false }
    override func canBePrevented(by preventingGestureRecognizer: UIGestureRecognizer) -> Bool { false }
    func gestureRecognizer(_ g: UIGestureRecognizer, shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer) -> Bool { true }
}
