// Whiteboards: pen, eraser, sticky notes, and the Mac app's shapes and
// lines (WhiteboardShapeViews.swift) (More tab).

import SwiftUI
import WorkboardKit

struct WhiteboardsView: View {
    @Environment(SyncClient.self) private var client

    var body: some View {
        let boards = client.data.map { client.view.whiteboards($0) } ?? []
        List {
            if boards.isEmpty {
                EmptyNote(title: "No whiteboards yet", systemImage: "scribble").listRowBackground(Color.clear)
            }
            ForEach(boards) { b in
                NavigationLink(value: Nav.Route.whiteboard(b.id)) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(b.name).fontWeight(.medium)
                        Group {
                            if b.shapeCount > 0 {
                                Text("\(b.strokes.count) strokes · \(b.notes.count) notes · \(b.shapeCount) shapes")
                            } else {
                                Text("\(b.strokes.count) strokes · \(b.notes.count) notes")
                            }
                        }
                        .font(.caption).foregroundStyle(.secondary)
                    }
                }
                .deleteSwipe(client.canEdit) { client.edit { d, _ in Edits.deleteWhiteboard(&d, board: b.id) } }
                .contextMenu { ItemMenuItems(route: .whiteboard(b.id)) }
                .windowDrag(.whiteboard(b.id))
                .sidebarPicked(.whiteboard(b.id))
                .accessibilityIdentifier("board-\(b.id)")
            }
        }
        .navigationTitle("Whiteboards")
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                AddButton("New whiteboard", id: "newBoardButton") {
                    let id = client.newId()
                    client.edit { d, me in Edits.addWhiteboard(&d, me: me, id: id) }
                }
            }
        }
    }
}

struct WhiteboardCanvas: View {
    @Environment(SyncClient.self) private var client
    let boardId: UInt64
    enum Tool: String, CaseIterable { case pen = "Pen", eraser = "Eraser", note = "Sticky note", shape = "Shape", line = "Line", move = "Move" }
    @State private var tool: Tool = .pen
    @Environment(\.colorScheme) private var scheme
    /// What the Shape tool puts down.
    @State private var kind: BoardShape.Kind = .rect
    /// A shape being moved with the Move tool, and how far.
    @State private var movingShape: UInt64?
    @State private var moved = CGSize.zero
    /// The Line tool's drag: where it started and where the finger is.
    @State private var linking: (from: CGPoint, to: CGPoint)?
    @State private var editingShape: BoardShape?
    @State private var editingLine: BoardLine?
    @State private var lineText = ""
    @State private var color = WhiteboardView.colors[0]
    @State private var drawing: [[Double]] = []
    /// Where the board's top left corner is on screen.
    @State private var offset = CGSize.zero
    @State private var panStart: CGSize?
    @State private var dragging: (id: UInt64, start: [Double])?
    @State private var editing: StickyView?
    @State private var noteText = ""
    @State private var confirmClear = false
    /// "Link copied" shows for a moment after Copy link.
    @State private var linkCopied = false
    /// Who else is on the board, their pointers (HereViews.swift).
    @State private var hereLens = HereLens(.canvas)

    var body: some View {
        let board = client.data.flatMap { client.view.whiteboards($0).first { $0.id == boardId } }
        VStack(spacing: 0) {
            toolbar
            GeometryReader { _ in
                ZStack(alignment: .topLeading) {
                    Color(.systemBackground)
                    Canvas { ctx, _ in
                        let p = BoardPainter(ctx: ctx, dark: scheme == .dark, offset: offset)
                        let shapes = movedShapes(board)
                        for l in board?.lines ?? [] { p.line(l, shapes, picked: l.id == editingLine?.id) }
                        for sh in shapes { p.shape(sh) }
                        for s in board?.strokes ?? [] { draw(ctx, s.points, s.color, s.width) }
                        draw(ctx, drawing, color, 2.5)
                        if let (a, b) = linking {
                            ctx.stroke(p.polyline([p.screen(a), p.screen(b)]), with: .color(Color(rgb: color)), style: StrokeStyle(lineWidth: 2, dash: [6, 4]))
                        }
                    }
                    .accessibilityElement()
                    .accessibilityLabel("Whiteboard canvas")
                    .accessibilityValue("\(board?.shapes.count ?? 0) shapes, \(board?.lines.count ?? 0) lines")
                    .accessibilityIdentifier("boardCanvas")
                    ForEach(board?.notes ?? []) { n in
                        Text(n.text.isEmpty ? " " : n.text)
                            .font(.callout)
                            .padding(10)
                            .frame(width: n.size[0], height: n.size[1], alignment: .topLeading)
                            .background(RoundedRectangle(cornerRadius: 4).fill(Color(rgb: n.color).opacity(0.85)))
                            .offset(x: n.pos[0] + offset.width + (dragging?.id == n.id ? 0 : 0), y: n.pos[1] + offset.height)
                            .onTapGesture { if tool != .move { noteText = n.text; editing = n } }
                            .accessibilityIdentifier("note-\(n.id)")
                    }
                }
                .contentShape(Rectangle())
                .gesture(drag(board))
                .clipped()
            }
            // which shape the Shape tool puts down, over the board's top so
            // the board doesn't move when it shows
            .overlay(alignment: .top) {
                if tool == .shape {
                    Picker("Shape", selection: $kind) {
                        ForEach(BoardShape.Kind.allCases, id: \.self) { k in
                            Image(systemName: k.systemImage).tag(k).accessibilityLabel(k.title)
                        }
                    }
                    .pickerStyle(.segmented)
                    .padding(6)
                    .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 12))
                    .padding(.horizontal)
                    .padding(.top, 8)
                    .accessibilityIdentifier("boardShapeKind")
                }
            }
            .hereSurface(.whiteboard(boardId), lens: hereLens)
        }
        .hereEnter(.whiteboard(boardId))
        .onChange(of: offset, initial: true) { hereLens.pan = CGPoint(x: offset.width, y: offset.height) }
        .onAppear {
            // following someone: the board glides to their pointer
            hereLens.panTo = { p in withAnimation(.easeInOut(duration: 0.35)) { offset = CGSize(width: p.x, height: p.y) } }
        }
        .overlay(alignment: .bottom) {
            if linkCopied {
                Text("Link copied")
                    .font(.callout)
                    .padding(.horizontal, 14)
                    .padding(.vertical, 8)
                    .background(.regularMaterial, in: Capsule())
                    .padding(.bottom, 24)
                    .accessibilityIdentifier("linkCopied")
            }
        }
        .navigationTitle(board?.name ?? "Whiteboard")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                Button { copyLink() } label: { Image(systemName: "link") }
                    .accessibilityLabel("Copy link")
                    .accessibilityIdentifier("boardCopyLink")
            }
        }
        .alert("Note", isPresented: Binding(isPresent: $editing)) {
            TextField("Text", text: $noteText)
            Button("Delete", role: .destructive) {
                if let n = editing { client.edit { d, _ in Edits.deleteNote(&d, board: boardId, note: n.id) } }
                editing = nil
            }
            Button("Save") {
                if let n = editing { client.edit { d, _ in Edits.updateNote(&d, board: boardId, note: n.id, text: noteText) } }
                editing = nil
            }
        }
        .sheet(item: $editingShape) { s in ShapeEditor(boardId: boardId, shape: s) }
        .alert("Words on the line", isPresented: Binding(isPresent: $editingLine)) {
            TextField("Text", text: $lineText)
            Button("Delete", role: .destructive) {
                if let l = editingLine { client.edit { d, _ in Edits.deleteLine(&d, board: boardId, line: l.id) } }
                editingLine = nil
            }
            Button("Save") {
                let t = lineText
                if let l = editingLine { client.edit { d, _ in Edits.updateLine(&d, board: boardId, line: l.id, text: t) } }
                editingLine = nil
            }
        }
        .confirmationDialog("Clear the whole board?", isPresented: $confirmClear, titleVisibility: .visible) {
            Button("Clear", role: .destructive) { client.edit { d, _ in Edits.clearWhiteboard(&d, board: boardId) } }
        }
    }

    var toolbar: some View {
        HStack(spacing: 12) {
            Picker("Tool", selection: $tool) {
                Image(systemName: "pencil.tip").tag(Tool.pen).accessibilityLabel("Pen")
                Image(systemName: "eraser").tag(Tool.eraser).accessibilityLabel("Eraser")
                Image(systemName: "note.text").tag(Tool.note).accessibilityLabel("Sticky note")
                Image(systemName: "square.on.circle").tag(Tool.shape).accessibilityLabel("Shape")
                Image(systemName: "arrow.up.right").tag(Tool.line).accessibilityLabel("Line")
                Image(systemName: "hand.draw").tag(Tool.move).accessibilityLabel("Move")
            }
            .pickerStyle(.segmented)
            .frame(maxWidth: 300)
            .accessibilityIdentifier("boardTool")
            Menu {
                Picker("Color", selection: $color) {
                    ForEach(WhiteboardView.colors, id: \.self) { c in
                        Label { Text(verbatim: "") } icon: { Image(systemName: "circle.fill").foregroundStyle(Color(rgb: c)) }.tag(c)
                    }
                }
                .pickerStyle(.palette)
            } label: {
                Circle().fill(Color(rgb: color)).frame(width: 22, height: 22)
                    .overlay(Circle().stroke(Color.primary.opacity(0.3), lineWidth: 1))
            }
            .accessibilityLabel("Color")
            .accessibilityIdentifier("boardColor")
            Spacer(minLength: 0)
            Button { confirmClear = true } label: { Image(systemName: "trash") }
                .disabled(!client.canEdit)
                .accessibilityLabel("Clear board")
        }
        .padding(.horizontal)
        .padding(.vertical, 8)
        .background(.bar)
    }

    /// The board's shapes, the one being moved where the finger has it (its
    /// lines follow it as they are drawn).
    func movedShapes(_ b: WhiteboardView?) -> [BoardShape] {
        guard let b, let id = movingShape else { return b?.shapes ?? [] }
        return b.shapes.map { $0.id == id ? $0.moved(by: moved) : $0 }
    }

    /// The board's link on the clipboard, the same the Mac copies: tapped in
    /// a message or opened on another device, it opens this board.
    func copyLink() {
        UIPasteboard.general.string = ItemLink.whiteboard(boardId).url
        linkCopied = true
        Task {
            try? await Task.sleep(for: .seconds(3))
            linkCopied = false
        }
    }

    func draw(_ ctx: GraphicsContext, _ pts: [[Double]], _ c: [Int], _ w: Double) {
        guard let first = pts.first else { return }
        var p = Path()
        p.move(to: CGPoint(x: first[0] + offset.width, y: first[1] + offset.height))
        if pts.count == 1 { p.addLine(to: CGPoint(x: first[0] + offset.width + 0.1, y: first[1] + offset.height)) }
        for q in pts.dropFirst() { p.addLine(to: CGPoint(x: q[0] + offset.width, y: q[1] + offset.height)) }
        ctx.stroke(p, with: .color(Color(rgb: c)), style: StrokeStyle(lineWidth: w, lineCap: .round, lineJoin: .round))
    }

    /// Board coordinates of a point on screen.
    func board(_ p: CGPoint) -> [Double] { [Double(p.x - offset.width), Double(p.y - offset.height)] }

    func drag(_ b: WhiteboardView?) -> some Gesture {
        DragGesture(minimumDistance: 0)
            .onChanged { g in
                // the others on the board see my finger as my pointer
                let at = board(g.location)
                client.here.point(HerePoint(at[0], at[1]))
                guard client.canEdit || tool == .move else { return }
                switch tool {
                case .pen: drawing.append(board(g.location))
                case .line:
                    let a = board(g.startLocation)
                    linking = (CGPoint(x: a[0], y: a[1]), CGPoint(x: at[0], y: at[1]))
                case .move:
                    // a note or shape under the finger moves; otherwise the board does
                    let start = board(g.startLocation)
                    if dragging == nil, panStart == nil, movingShape == nil {
                        if client.canEdit, b?.notes.contains(where: { hits($0, start) }) != true,
                           let s = b.flatMap({ WhiteboardShapes.shape(at: CGPoint(x: start[0], y: start[1]), in: $0.shapes) }) {
                            movingShape = s.id
                        } else if let n = b?.notes.last(where: { start[0] >= $0.pos[0] && start[0] <= $0.pos[0] + $0.size[0] && start[1] >= $0.pos[1] && start[1] <= $0.pos[1] + $0.size[1] }) {
                            dragging = (n.id, n.pos)
                        } else {
                            panStart = offset
                        }
                    }
                    if let p = panStart {
                        offset = CGSize(width: p.width + g.translation.width, height: p.height + g.translation.height)
                    }
                    if movingShape != nil { moved = g.translation }
                default: break
                }
            }
            .onEnded { g in
                client.here.point(nil)
                switch tool {
                case .pen:
                    let pts = drawing
                    drawing = []
                    client.edit { d, _ in Edits.addStroke(&d, board: boardId, points: pts, color: color, width: 2.5) }
                case .eraser:
                    let p = board(g.location)
                    // the stroke passing nearest the finger
                    if let s = b?.strokes.min(by: { dist($0, p) < dist($1, p) }), dist(s, p) < 24 {
                        client.edit { d, _ in Edits.eraseStroke(&d, board: boardId, stroke: s.id) }
                    }
                case .note:
                    let p = board(g.location)
                    client.edit { d, _ in Edits.addNote(&d, board: boardId, at: p, color: color) }
                case .shape:
                    // put down where tapped, then its words (as the Mac opens them)
                    let p = board(g.location)
                    let (id, k, c) = (client.newId(), kind, color)
                    client.edit { d, _ in Edits.addShape(&d, board: boardId, id: id, kind: k, at: p, color: c) }
                    tool = .move
                    if let s = client.data.flatMap({ client.view.whiteboards($0).first { $0.id == boardId } })?.shapes.first(where: { $0.id == id }) {
                        editingShape = s
                    }
                case .line:
                    linking = nil
                    addLine(b, from: board(g.startLocation), to: board(g.location))
                case .move:
                    let tapped = hypot(g.translation.width, g.translation.height) < 6
                    if let id = movingShape {
                        if tapped {
                            editingShape = b?.shapes.first { $0.id == id }
                        } else if let s = b?.shapes.first(where: { $0.id == id }) {
                            let pos = [s.pos[0] + g.translation.width, s.pos[1] + g.translation.height]
                            client.edit { d, _ in Edits.updateShape(&d, board: boardId, shape: id, pos: pos) }
                        }
                        movingShape = nil
                        moved = .zero
                    } else if tapped, dragging == nil, let l = lineNear(b, board(g.location)) {
                        lineText = l.text
                        editingLine = l
                    }
                    if let (id, start) = dragging {
                        let pos = [start[0] + g.translation.width, start[1] + g.translation.height]
                        client.edit { d, _ in Edits.updateNote(&d, board: boardId, note: id, pos: pos) }
                    }
                    dragging = nil
                    panStart = nil
                }
            }
    }

    func hits(_ n: StickyView, _ p: [Double]) -> Bool {
        p[0] >= n.pos[0] && p[0] <= n.pos[0] + n.size[0] && p[1] >= n.pos[1] && p[1] <= n.pos[1] + n.size[1]
    }

    /// The Line tool's drag: from the shape (and table row) it starts on to
    /// the one it ends on, or loose ends; nothing for a drag that stays
    /// inside one shape or barely moves.
    func addLine(_ b: WhiteboardView?, from: [Double], to: [Double]) {
        guard let b else { return }
        let (pa, pb) = (CGPoint(x: from[0], y: from[1]), CGPoint(x: to[0], y: to[1]))
        let sa = WhiteboardShapes.shape(at: pa, in: b.shapes)
        let sb = WhiteboardShapes.shape(at: pb, in: b.shapes)
        if let sa, sa.id == sb?.id { return }
        if sb == nil, hypot(pb.x - pa.x, pb.y - pa.y) < 12 { return }
        let f = (sa?.id ?? 0, sa.map { WhiteboardShapes.rowAt($0, pa) } ?? 0)
        let t = (sb?.id ?? 0, sb.map { WhiteboardShapes.rowAt($0, pb) } ?? 0)
        let (id, c) = (client.newId(), color)
        client.edit { d, _ in Edits.addLine(&d, board: boardId, id: id, from: f, to: t, a: from, b: to, color: c) }
    }

    func lineNear(_ b: WhiteboardView?, _ p: [Double]) -> BoardLine? {
        guard let b else { return nil }
        let q = CGPoint(x: p[0], y: p[1])
        return b.lines.last { WhiteboardShapes.distance(q, to: WhiteboardShapes.linePath($0, b.shapes)) < 14 }
    }

    func dist(_ s: StrokeView, _ p: [Double]) -> Double {
        s.points.map { hypot($0[0] - p[0], $0[1] - p[1]) }.min() ?? .infinity
    }
}
