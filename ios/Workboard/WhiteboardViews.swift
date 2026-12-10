// Whiteboards (More tab): the list with the Mac app's templates, and a
// board's canvas with its pen, eraser, sticky notes and the Mac app's shapes
// and lines. The Select tool picks things to move, resize, restyle, copy or
// delete (the bar over them is in WhiteboardPickViews.swift); two fingers
// move and zoom the board; Undo and Redo take back this iPhone's steps.

import PhotosUI
import SwiftUI
import UIKit
import WorkboardKit

struct WhiteboardsView: View {
    @Environment(SyncClient.self) private var client
    @Environment(Nav.self) private var nav
    /// The Mac library's All / My / Favorites, and its name search.
    @State private var filter = BoardFilter.all
    @State private var query = ""

    var body: some View {
        let all = client.data.map { client.view.whiteboards($0) } ?? []
        let starred = Set(client.data.map { Favorites.starred($0) } ?? [])
        let searching = !query.trimmingCharacters(in: .whitespaces).isEmpty
        let boards = filter.shown(all, query: query, me: client.me ?? 0, starred: starred)
        List {
            if client.canEdit, !searching, filter == .all {
                Section {
                    ScrollView(.horizontal, showsIndicators: false) {
                        HStack(alignment: .top, spacing: 12) {
                            TemplateCard(template: nil) { make(nil) }
                            ForEach(BoardTemplate.all) { t in TemplateCard(template: t) { make(t) } }
                        }
                        .padding(.horizontal, 16)
                        .padding(.vertical, 6)
                    }
                    .listRowInsets(EdgeInsets())
                    .listRowBackground(Color.clear)
                } header: {
                    Text("Start from a template")
                }
            }
            Section {
                if boards.isEmpty {
                    EmptyNote(title: LocalizedStringKey(filter.emptyText(searching: searching)),
                              systemImage: searching ? "magnifyingglass" : filter == .favorites ? "star" : "scribble")
                        .listRowBackground(Color.clear)
                }
                ForEach(boards) { b in
                    NavigationLink(value: Nav.Route.whiteboard(b.id)) {
                        HStack(spacing: 12) {
                            BoardThumbnail(board: b)
                                .frame(width: 64, height: 44)
                            VStack(alignment: .leading, spacing: 2) {
                                HStack(spacing: 4) {
                                    Text(b.name).fontWeight(.medium)
                                    if starred.contains(BoardFilter.starKey(b.id)) {
                                        Image(systemName: "star.fill")
                                            .font(.caption2)
                                            .foregroundStyle(.yellow)
                                            .accessibilityLabel("Favorites")
                                    }
                                }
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
                    }
                    .deleteSwipe(client.canEdit) {
                        client.edit { d, _ in Edits.deleteWhiteboard(&d, board: b.id) }
                        BoardHistory.shared.steps.forget(b.id)
                    }
                    .swipeActions(edge: .leading) {
                        let on = starred.contains(BoardFilter.starKey(b.id))
                        Button {
                            client.editLocal { Favorites.toggleStar(&$0, BoardFilter.starKey(b.id)) }
                        } label: {
                            Label(on ? "Remove from Favorites" : "Add to Favorites", systemImage: on ? "star.slash" : "star")
                        }
                        .tint(.yellow)
                    }
                    .contextMenu {
                        StarButton(key: BoardFilter.starKey(b.id))
                        ItemMenuItems(route: .whiteboard(b.id))
                    }
                    .windowDrag(.whiteboard(b.id))
                    .sidebarPicked(.whiteboard(b.id))
                    .accessibilityIdentifier("board-\(b.id)")
                }
            } header: {
                if client.canEdit, !searching, filter == .all { Text("Boards") }
            }
        }
        .navigationTitle(filter == .all ? "Whiteboards" : LocalizedStringKey(filter.title))
        .searchable(text: $query, prompt: Text("Find a whiteboard"))
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                Menu {
                    Picker("Show", selection: $filter) {
                        ForEach(BoardFilter.allCases, id: \.self) { f in
                            Text(LocalizedStringKey(f.title)).tag(f)
                        }
                    }
                } label: {
                    Label("Filter", systemImage: filter == .all ? "line.3.horizontal.decrease.circle" : "line.3.horizontal.decrease.circle.fill")
                }
                .accessibilityIdentifier("boardFilter")
            }
            ToolbarItem(placement: .topBarTrailing) {
                AddButton("New whiteboard", id: "newBoardButton") {
                    let id = client.newId()
                    client.edit { d, me in Edits.addWhiteboard(&d, me: me, id: id) }
                }
            }
        }
    }

    /// A board started blank or from a template (named after it), opened.
    func make(_ t: BoardTemplate?) {
        let id = client.newId()
        let ids = (0..<(t?.idsNeeded ?? 0)).map { _ in client.newId() }
        let ok = client.edit { d, me in
            if let t {
                Edits.addWhiteboard(&d, me: me, id: id, template: t, ids: ids, translate: localized)
            } else {
                Edits.addWhiteboard(&d, me: me, id: id)
            }
        }
        if ok { nav.path.append(.whiteboard(id)) }
    }
}

/// A template's words in the language of whoever makes the board, as the
/// Mac app makes them.
func localized(_ s: String) -> String { String(localized: String.LocalizationValue(s)) }

/// This iPhone's Undo and Redo steps for each board, kept while the app runs
/// (the Mac keeps them the same way).
@MainActor
@Observable
final class BoardHistory {
    static let shared = BoardHistory()
    var steps = BoardUndo()
}

/// What the Select tool has picked: one or more shapes and lines, or a note.
struct BoardPick: Equatable {
    var shapes: [UInt64] = []
    var lines: [UInt64] = []
    var note: UInt64?

    var isEmpty: Bool { shapes.isEmpty && lines.isEmpty && note == nil }
    var count: Int { shapes.count + lines.count + (note == nil ? 0 : 1) }
    var shape: UInt64? { shapes.count == 1 && lines.isEmpty ? shapes[0] : nil }
    var line: UInt64? { lines.count == 1 && shapes.isEmpty ? lines[0] : nil }
    var isGroup: Bool { shapes.count + lines.count > 1 }

    /// What of it is still on the board (Undo or a teammate took the rest).
    func kept(_ b: WhiteboardView?) -> BoardPick {
        guard let b else { return BoardPick() }
        return BoardPick(shapes: shapes.filter { id in b.shapes.contains { $0.id == id } },
                         lines: lines.filter { id in b.lines.contains { $0.id == id } },
                         note: note.flatMap { id in b.notes.contains { $0.id == id } ? id : nil })
    }
}

struct WhiteboardCanvas: View {
    @Environment(SyncClient.self) private var client
    @Environment(Nav.self) private var nav
    @Environment(\.colorScheme) private var scheme
    @Environment(\.scenePhase) private var scenePhase
    let boardId: UInt64

    enum Tool: String, CaseIterable { case select = "Select", pen = "Pen", eraser = "Eraser", note = "Sticky note", shape = "Shape", line = "Line", comment = "Comment" }
    @State private var tool: Tool = .pen
    /// What the Shape tool puts down, and how the Line tool draws.
    @State private var kind: BoardShape.Kind = .rect
    @State private var lineStyle = BoardLineStyle()
    @State private var color = WhiteboardView.colors[0]
    /// The pen's width (the Mac's standard 2.5, up to 16).
    @State private var penWidth = 2.5
    /// The board's (0, 0) on screen, and points to a board unit.
    @State private var offset = CGSize.zero
    @State private var zoom: CGFloat = 1
    @State private var size = CGSize.zero
    @State private var pick = BoardPick()
    /// The spot (board points) a new comment is being written for, and the
    /// comment whose sheet is open (WhiteboardCommentViews.swift).
    @State private var commentSpot: CGPoint?
    @State private var openComment: UInt64?
    @State private var postedComment: UInt64?

    /// What a finger took hold of.
    enum Grab: Equatable {
        case corner(UInt64, Int)
        case plus(UInt64, Int)
        case lineEnd(UInt64, Int)
        case noteCorner(UInt64)
        case shapes([UInt64: [Double]])
        case note(UInt64, [Double])
        /// The empty board: a pan, or after a touch and hold, a box picking
        /// what it covers.
        case press
        case pan(CGSize)
        case marquee(CGPoint)
        /// Two fingers came down: this finger does nothing more.
        case ignored
    }

    @State private var grab: Grab?
    @State private var dragging = false
    /// The touch and hold that turns a drag over the empty board into a box.
    @State private var armed = false
    @State private var holdTask: Task<Void, Never>?
    /// Where shapes and notes are while a finger moves or resizes them.
    @State private var shapePreview: [UInt64: CGRect] = [:]
    @State private var notePreview: [UInt64: CGRect] = [:]
    @State private var endPreview: (line: UInt64, side: Int, at: CGPoint)?
    @State private var guides: [BoardGuide] = []
    @State private var marquee: CGRect?
    @State private var drawing: [[Double]] = []
    /// The Line tool's (and a dragged +'s) line: from and to, board points.
    @State private var linking: (from: CGPoint, to: CGPoint)?
    /// The eraser's last spot in a swipe (nil before its first).
    @State private var erasedFrom: CGPoint?
    /// The strokes the eraser's swipe has touched: hidden at once, taken
    /// off the board in one change when the swipe stops (eraseTouched).
    @State private var erasing: Set<UInt64> = []
    /// True while a finger is on the board. SwiftUI puts it back to false
    /// however the drag stops, also when it is cancelled (a call comes in,
    /// the app goes to the background) and never reaches onEnded.
    @GestureState private var touching = false
    /// Two fingers: the view when they came down.
    @State private var pinchStart: (offset: CGSize, zoom: CGFloat, centre: CGPoint, distance: CGFloat)?

    @State private var editingShape: BoardShape?
    @State private var editingLine: BoardLine?
    @State private var lineText = ""
    @State private var editing: StickyView?
    @State private var noteText = ""
    @State private var confirmClear = false
    @State private var showTemplates = false
    /// A word for a moment at the bottom ("Link copied").
    @State private var toast: LocalizedStringKey?
    @State private var toastId = 0
    /// Who else is on the board, their pointers (HereViews.swift).
    @State private var hereLens = HereLens(.canvas)
    /// The board as last made, kept while it doesn't change.
    @State private var memo = BoardMemo()
    /// The board's pictures, fetched and decoded (WhiteboardPictureViews.swift).
    @State private var pictures = BoardPictureLoader()
    /// Adding pictures: asking where from, the two pickers, and how many
    /// are still going up.
    @State private var askSource = false
    @State private var choosingPhotos = false
    @State private var importing = false
    @State private var photoItems: [PhotosPickerItem] = []
    @State private var adding = 0

    var history: BoardUndo { BoardHistory.shared.steps }

    var body: some View {
        let board = memo.board(client.data, id: boardId)
        VStack(spacing: 0) {
            toolbar
            GeometryReader { geo in
                ZStack(alignment: .topLeading) {
                    Color(.systemBackground)
                    canvas(board)
                    notes(board)
                    comments(board)
                    Canvas { ctx, _ in picks(ctx, board) }
                        .allowsHitTesting(false)
                        .accessibilityHidden(true)
                }
                .contentShape(Rectangle())
                .gesture(drag(board))
                .background(TwoFingers { phase, centre, distance in pinched(phase, centre, distance) })
                .clipped()
                .onAppear { size = geo.size }
                .onChange(of: geo.size) { size = geo.size }
            }
            .overlay(alignment: .top) { topBar(board) }
            .hereSurface(.whiteboard(boardId), lens: hereLens)
        }
        .hereEnter(.whiteboard(boardId))
        .background { pictureSources(board) }
        // pictures and PDFs dragged in from another app beside it (iPad)
        .fileDrop(enabled: client.canEdit && client.state.isConnected) { url in addFiles([url]) }
        .onChange(of: offset, initial: true) { hereLens.pan = CGPoint(x: offset.width, y: offset.height) }
        .onChange(of: zoom, initial: true) { hereLens.zoom = zoom }
        .onChange(of: board) { pick = pick.kept(board) }
        .onChange(of: tool) {
            if tool != .select { pick = BoardPick() }
            eraseTouched()
        }
        // strokes the eraser hid come off the board whenever the swipe stops,
        // not only when onEnded runs: otherwise they come back
        .onChange(of: touching) {
            guard !touching else { return }
            erasedFrom = nil
            eraseTouched()
        }
        .onChange(of: scenePhase) { if scenePhase != .active { eraseTouched() } }
        // a notification of a reply opens its comment, in the middle of the screen
        .onChange(of: nav.boardComment, initial: true) { showAskedComment(board) }
        .onChange(of: size) { showAskedComment(board) }
        .onAppear {
            // following someone: the board glides to their pointer
            hereLens.panTo = { p in withAnimation(.easeInOut(duration: 0.35)) { offset = CGSize(width: p.x, height: p.y) } }
        }
        .overlay(alignment: .bottom) {
            if let toast {
                Text(toast)
                    .font(.callout)
                    .padding(.horizontal, 14)
                    .padding(.vertical, 8)
                    .background(.regularMaterial, in: Capsule())
                    .padding(.bottom, 24)
                    .accessibilityIdentifier("boardToast")
            } else if pinchStart != nil {
                Text(verbatim: "\(Int((zoom * 100).rounded()))%")
                    .font(.callout.monospacedDigit())
                    .padding(.horizontal, 14)
                    .padding(.vertical, 8)
                    .background(.regularMaterial, in: Capsule())
                    .padding(.bottom, 24)
            }
        }
        .navigationTitle(board?.name ?? "Whiteboard")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItemGroup(placement: .topBarTrailing) {
                Button { undo() } label: { Image(systemName: "arrow.uturn.backward") }
                    .disabled(!client.canEdit || !history.canUndo(boardId))
                    .keyboardShortcut("z", modifiers: .command)
                    .accessibilityLabel("Undo")
                    .accessibilityIdentifier("boardUndo")
                Button { redo() } label: { Image(systemName: "arrow.uturn.forward") }
                    .disabled(!client.canEdit || !history.canRedo(boardId))
                    .keyboardShortcut("z", modifiers: [.command, .shift])
                    .accessibilityLabel("Redo")
                    .accessibilityIdentifier("boardRedo")
                boardMenu(board)
            }
        }
        .alert("Note", isPresented: Binding(isPresent: $editing)) {
            TextField("Text", text: $noteText)
            Button("Delete", role: .destructive) {
                if let n = editing { change { Edits.deleteNote(&$0, board: boardId, note: n.id) } }
                editing = nil
            }
            Button("Save") {
                let t = noteText
                if let n = editing { change { Edits.updateNote(&$0, board: boardId, note: n.id, text: t) } }
                editing = nil
            }
        }
        .sheet(item: $editingShape) { s in
            ShapeEditor(shape: s) { text, filled, size in
                change { d in
                    Edits.updateShape(&d, board: boardId, shape: s.id, text: text, filled: filled)
                    if let size { Edits.placeShape(&d, board: boardId, shape: s.id, rect: CGRect(origin: s.rect.origin, size: size)) }
                }
            } delete: {
                change { Edits.deleteShape(&$0, board: boardId, shape: s.id) }
            }
        }
        .alert("Words on the line", isPresented: Binding(isPresent: $editingLine)) {
            TextField("Text", text: $lineText)
            Button("Delete", role: .destructive) {
                if let l = editingLine { change { Edits.deleteLine(&$0, board: boardId, line: l.id) } }
                editingLine = nil
            }
            Button("Save") {
                let t = WhiteboardShapes.arrowsIn(lineText)
                if let l = editingLine { change { Edits.updateLine(&$0, board: boardId, line: l.id, text: t) } }
                editingLine = nil
            }
        }
        .confirmationDialog("Clear the whole board?", isPresented: $confirmClear, titleVisibility: .visible) {
            Button("Clear", role: .destructive) {
                pick = BoardPick()
                change { Edits.clearWhiteboard(&$0, board: boardId) }
            }
        } message: {
            Text("Everything on it is removed.")
        }
        .sheet(isPresented: $showTemplates) {
            TemplatePicker { t in fill(t, board) }
        }
        .sheet(isPresented: Binding(isPresent: $commentSpot)) {
            NewBoardCommentSheet { text in
                guard let at = commentSpot else { return }
                let (id, ts) = (client.newId(), Int64(Date().timeIntervalSince1970))
                if client.edit({ d, me in Edits.addBoardComment(&d, board: boardId, id: id, me: me, at: [at.x, at.y], text: text, ts: ts) }) {
                    // it opens once this sheet is down, so the reactions
                    // and replies are there
                    postedComment = id
                }
            }
        }
        .onChange(of: commentSpot) {
            if commentSpot == nil, let id = postedComment {
                postedComment = nil
                openComment = id
            }
        }
        .sheet(item: Binding(get: { openComment.map(CommentRef.init) }, set: { openComment = $0?.id })) { c in
            BoardCommentSheet(boardId: boardId, commentId: c.id)
        }
    }

    /// The comment a notification or Inbox row asked for (Nav.boardComment):
    /// the board moves it to the middle and its sheet opens.
    func showAskedComment(_ board: WhiteboardView?) {
        guard let ask = nav.boardComment, ask.board == boardId, size != .zero else { return }
        nav.boardComment = nil
        if let c = board?.comments.first(where: { $0.id == ask.comment }) {
            offset = CGSize(width: size.width / 2 - c.pos[0] * zoom, height: size.height / 2 - c.pos[1] * zoom)
        }
        openComment = ask.comment
    }

    // MARK: drawing

    func canvas(_ board: WhiteboardView?) -> some View {
        ZStack(alignment: .topLeading) {
            // what is on the board, drawn again only when it (or the view
            // of it) changes, not with each move of the pen
            BoardLayer(strokes: board?.strokes ?? [], shapes: shownShapes(board), lines: shownLines(board), pickedLines: pick.lines,
                       erasing: erasing, offset: offset, zoom: zoom, dark: scheme == .dark, pictures: pictures.images)
                .equatable()
            // the stroke being drawn and the line being dragged
            Canvas { ctx, _ in
                var c = ctx
                c.translateBy(x: offset.width, y: offset.height)
                c.scaleBy(x: zoom, y: zoom)
                let p = BoardPainter(ctx: c, dark: scheme == .dark)
                p.stroke(drawing, color, penWidth)
                if let (a, b) = linking {
                    c.stroke(p.polyline([a, b]), with: .color(Color(rgb: color)), style: StrokeStyle(lineWidth: 2 / zoom, dash: [6 / zoom, 4 / zoom]))
                }
            }
        }
        .accessibilityElement()
        .accessibilityLabel("Whiteboard canvas")
        .accessibilityValue("\(board?.shapes.count ?? 0) shapes, \(board?.lines.count ?? 0) lines")
        .accessibilityIdentifier("boardCanvas")
    }

    func notes(_ board: WhiteboardView?) -> some View {
        ForEach(board?.notes ?? []) { n in
            let r = notePreview[n.id] ?? n.rect
            Text(n.text.isEmpty ? " " : n.text)
                .font(.callout)
                .padding(10)
                .frame(width: r.width, height: r.height, alignment: .topLeading)
                .background(RoundedRectangle(cornerRadius: 4).fill(Color(rgb: n.color).opacity(0.85)))
                .scaleEffect(zoom, anchor: .topLeading)
                .offset(x: offset.width + r.minX * zoom, y: offset.height + r.minY * zoom)
                .accessibilityAddTraits(.isButton)
                .accessibilityAction { edit(n) }
                .accessibilityIdentifier("note-\(n.id)")
        }
    }

    /// The comments' pins, each with its bottom left corner at its spot.
    /// They take no touches themselves: a tap on one reaches the board's
    /// gesture, which opens it (`commentAt`), whatever the tool.
    func comments(_ board: WhiteboardView?) -> some View {
        ForEach(board?.comments ?? []) { c in
            let p = screen(CGPoint(x: c.pos[0], y: c.pos[1]))
            CommentPin(member: client.view.member(c.author), lit: openComment == c.id, replies: c.replies.count)
                .position(x: p.x + CommentPin.side / 2, y: p.y - CommentPin.side / 2)
                .accessibilityElement()
                .accessibilityLabel(Text(verbatim: "\(client.view.member(c.author)?.name ?? "") \(c.text)"))
                .accessibilityAddTraits(.isButton)
                .accessibilityAction { openComment = c.id }
                .accessibilityIdentifier("comment-\(c.id)")
        }
    }

    /// The topmost comment pin at screen point `p`.
    func commentAt(_ b: WhiteboardView?, _ p: CGPoint) -> BoardComment? {
        b?.comments.last { c in
            let s = screen(CGPoint(x: c.pos[0], y: c.pos[1]))
            return CGRect(x: s.x, y: s.y - CommentPin.side, width: CommentPin.side, height: CommentPin.side).insetBy(dx: -4, dy: -4).contains(p)
        }
    }

    /// The pick's frames and handles, the lines things line up on and the
    /// box being dragged, over the notes (screen points).
    func picks(_ ctx: GraphicsContext, _ board: WhiteboardView?) {
        let accent = Color.wbAccent
        let page = Color(.systemBackground)
        let shapes = shownShapes(board)
        for g in guides {
            let (a, b) = g.axis == 0
                ? (screen(CGPoint(x: g.at, y: g.from)), screen(CGPoint(x: g.at, y: g.to)))
                : (screen(CGPoint(x: g.from, y: g.at)), screen(CGPoint(x: g.to, y: g.at)))
            var p = Path()
            p.move(to: g.axis == 0 ? CGPoint(x: a.x, y: a.y - 12) : CGPoint(x: a.x - 12, y: a.y))
            p.addLine(to: g.axis == 0 ? CGPoint(x: b.x, y: b.y + 12) : CGPoint(x: b.x + 12, y: b.y))
            ctx.stroke(p, with: .color(Color(rgb: [0xe8, 0x3e, 0x8c])), style: StrokeStyle(lineWidth: 1, dash: [4, 3]))
        }
        if let m = marquee {
            let r = screen(m)
            ctx.fill(Path(roundedRect: r, cornerRadius: 2), with: .color(accent.opacity(0.08)))
            ctx.stroke(Path(roundedRect: r, cornerRadius: 2), with: .color(accent), lineWidth: 1)
        }
        for s in shapes where pick.shapes.contains(s.id) {
            ctx.stroke(Path(roundedRect: screen(s.rect).insetBy(dx: -3, dy: -3), cornerRadius: 4), with: .color(accent), lineWidth: 1.5)
        }
        if let id = pick.note, let n = board?.notes.first(where: { $0.id == id }) {
            let r = screen(notePreview[id] ?? n.rect)
            ctx.stroke(Path(roundedRect: r.insetBy(dx: -3, dy: -3), cornerRadius: 6), with: .color(accent), lineWidth: 1.5)
            square(ctx, CGPoint(x: r.maxX, y: r.maxY), page, accent)
        }
        guard grab.map({ if case .shapes = $0 { return false }; return true }) ?? true else { return }
        if let id = pick.shape, let s = shapes.first(where: { $0.id == id }) {
            let r = screen(s.rect)
            for c in corners(r) { square(ctx, c, page, accent) }
            for (dir, c) in pluses(r).enumerated() {
                let on: Bool = if case .plus(_, dir) = grab { true } else { false }
                let disc = Path(ellipseIn: CGRect(x: c.x - 11, y: c.y - 11, width: 22, height: 22))
                ctx.fill(disc, with: .color(on ? accent : page))
                ctx.stroke(disc, with: .color(accent), lineWidth: 1.5)
                var plus = Path()
                plus.move(to: CGPoint(x: c.x - 5, y: c.y))
                plus.addLine(to: CGPoint(x: c.x + 5, y: c.y))
                plus.move(to: CGPoint(x: c.x, y: c.y - 5))
                plus.addLine(to: CGPoint(x: c.x, y: c.y + 5))
                ctx.stroke(plus, with: .color(on ? page : accent), style: StrokeStyle(lineWidth: 1.75, lineCap: .round))
            }
        }
        if let id = pick.line, let l = shownLines(board).first(where: { $0.id == id }) {
            for (side, c) in lineEnds(l, shapes) {
                let disc = Path(ellipseIn: CGRect(x: c.x - 6, y: c.y - 6, width: 12, height: 12))
                ctx.fill(disc, with: .color(page))
                ctx.stroke(disc, with: .color(accent), lineWidth: 1.5)
                _ = side
            }
        }
    }

    func square(_ ctx: GraphicsContext, _ c: CGPoint, _ fill: Color, _ edge: Color) {
        let r = Path(roundedRect: CGRect(x: c.x - 5, y: c.y - 5, width: 10, height: 10), cornerRadius: 2)
        ctx.fill(r, with: .color(fill))
        ctx.stroke(r, with: .color(edge), lineWidth: 1.5)
    }

    /// The board's shapes where a finger has them now (lines follow).
    func shownShapes(_ b: WhiteboardView?) -> [BoardShape] {
        guard let b else { return [] }
        if shapePreview.isEmpty { return b.shapes }
        return b.shapes.map { s in shapePreview[s.id].map { s.placed($0) } ?? s }
    }

    /// The board's lines, a loose end where a finger has it now.
    func shownLines(_ b: WhiteboardView?) -> [BoardLine] {
        guard let b else { return [] }
        guard let e = endPreview else { return b.lines }
        return b.lines.map { $0.id == e.line ? $0.withEnd(e.side, at: e.at) : $0 }
    }

    // MARK: places on screen

    func screen(_ p: CGPoint) -> CGPoint { CGPoint(x: offset.width + p.x * zoom, y: offset.height + p.y * zoom) }
    func screen(_ r: CGRect) -> CGRect {
        CGRect(x: offset.width + r.minX * zoom, y: offset.height + r.minY * zoom, width: r.width * zoom, height: r.height * zoom)
    }
    func toBoard(_ p: CGPoint) -> CGPoint { CGPoint(x: (p.x - offset.width) / zoom, y: (p.y - offset.height) / zoom) }
    func corners(_ r: CGRect) -> [CGPoint] {
        [CGPoint(x: r.minX, y: r.minY), CGPoint(x: r.maxX, y: r.minY), CGPoint(x: r.maxX, y: r.maxY), CGPoint(x: r.minX, y: r.maxY)]
    }
    /// The + on each side (up, right, down, left), a little off it.
    func pluses(_ r: CGRect) -> [CGPoint] {
        [CGPoint(x: r.midX, y: r.minY - 26), CGPoint(x: r.maxX + 26, y: r.midY), CGPoint(x: r.midX, y: r.maxY + 26), CGPoint(x: r.minX - 26, y: r.midY)]
    }
    /// A picked line's loose ends on screen: (side, place).
    func lineEnds(_ l: BoardLine, _ shapes: [BoardShape]) -> [(Int, CGPoint)] {
        let path = WhiteboardShapes.linePath(l, shapes)
        guard let a = path.first, let b = path.last else { return [] }
        return (l.from == 0 ? [(0, screen(a))] : []) + (l.to == 0 ? [(1, screen(b))] : [])
    }

    // MARK: the bars

    var toolbar: some View {
        HStack(spacing: 12) {
            Picker("Tool", selection: $tool) {
                Image(systemName: "cursorarrow").tag(Tool.select).accessibilityLabel("Select")
                Image(systemName: "pencil.tip").tag(Tool.pen).accessibilityLabel("Pen")
                Image(systemName: "eraser").tag(Tool.eraser).accessibilityLabel("Eraser")
                Image(systemName: "note.text").tag(Tool.note).accessibilityLabel("Sticky note")
                Image(systemName: "square.on.circle").tag(Tool.shape).accessibilityLabel("Shape")
                Image(systemName: "arrow.up.right").tag(Tool.line).accessibilityLabel("Line")
                Image(systemName: "bubble.left").tag(Tool.comment).accessibilityLabel("Comment")
            }
            .pickerStyle(.segmented)
            .accessibilityIdentifier("boardTool")
            Menu {
                Picker("Color", selection: $color) {
                    ForEach(WhiteboardView.colors, id: \.self) { c in
                        Label { Text(verbatim: "") } icon: { Image(systemName: "circle.fill").foregroundStyle(Color(rgb: c)) }.tag(c)
                    }
                }
                .pickerStyle(.palette)
                if tool == .pen {
                    Picker("Width", selection: $penWidth) {
                        ForEach([1.0, 2.5, 4, 6, 10, 16], id: \.self) { w in
                            Label { Text(verbatim: String(format: "%g", w)) } icon: { Image(uiImage: BoardIcons.width(w)) }.tag(w)
                        }
                    }
                    .pickerStyle(.palette)
                }
            } label: {
                Circle().fill(Color(rgb: color)).frame(width: 24, height: 24)
                    .overlay(Circle().stroke(Color.primary.opacity(0.3), lineWidth: 1))
                    .frame(width: 32, height: 32)
                    .contentShape(Rectangle())
            }
            .accessibilityLabel("Color")
            .accessibilityIdentifier("boardColor")
            Button { askSource = true } label: {
                Group {
                    if adding > 0 { ProgressView() } else { Image(systemName: "photo.badge.plus").font(.system(size: 19)) }
                }
                .frame(width: 32, height: 32)
                .contentShape(Rectangle())
            }
            .disabled(!client.canEdit || !client.state.isConnected)
            .accessibilityLabel("Add a picture or PDF")
            .accessibilityIdentifier("boardAddPicture")
        }
        .padding(.horizontal)
        .padding(.vertical, 8)
        .background(.bar)
    }

    /// Over the board's top: the picked things' bar, or the Shape tool's
    /// kinds, or the Line tool's style. Laid over the board so it doesn't
    /// move when one shows.
    @ViewBuilder
    func topBar(_ board: WhiteboardView?) -> some View {
        Group {
            if tool == .select, !pick.isEmpty, grab == nil || grab == .press, let board {
                PickBar(board: board, pick: pick, actions: pickActions(board))
                    .padding(.top, barTop(board) - 8)
            } else if tool == .select, pick.isEmpty, grab == nil {
                SelectHint()
            } else if tool == .shape {
                Picker("Shape", selection: $kind) {
                    ForEach(BoardShape.Kind.drawable, id: \.self) { k in
                        Image(systemName: k.systemImage).tag(k).accessibilityLabel(k.title)
                    }
                }
                .pickerStyle(.segmented)
                .padding(6)
                .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 12))
                .accessibilityIdentifier("boardShapeKind")
            } else if tool == .line {
                LineStyleBar(style: $lineStyle)
            } else if tool == .comment {
                Text("Tap the board to leave a comment")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 12)
                    .padding(.vertical, 6)
                    .background(.regularMaterial, in: Capsule())
                    .allowsHitTesting(false)
            }
        }
        .padding(.horizontal)
        .padding(.top, 8)
    }

    /// Where the pick's bar goes, down from the board's top: above the
    /// things picked when there is room (clear of their + handles), else
    /// under them, else at the top.
    func barTop(_ b: WhiteboardView) -> CGFloat {
        var bb: CGRect?
        func add(_ r: CGRect) { bb = bb.map { $0.union(r) } ?? r }
        for s in b.shapes where pick.shapes.contains(s.id) { add(screen(s.rect)) }
        for l in b.lines where pick.lines.contains(l.id) {
            for p in WhiteboardShapes.linePath(l, b.shapes) { add(CGRect(origin: screen(p), size: .zero)) }
        }
        if let id = pick.note, let n = b.notes.first(where: { $0.id == id }) { add(screen(n.rect)) }
        guard let bb else { return 8 }
        let room: CGFloat = pick.shape != nil ? 40 : 10
        let h: CGFloat = 44
        if bb.minY - room - h >= 8 { return bb.minY - room - h }
        if bb.maxY + room + h <= size.height - 8 { return bb.maxY + room }
        return 8
    }

    func boardMenu(_ board: WhiteboardView?) -> some View {
        let sql = board.map { WhiteboardShapes.boardSQL(shapes: $0.shapes, lines: $0.lines) } ?? ""
        return Menu {
            // Dividers, not Sections: iOS 27 drops the identifiers of the
            // buttons in a menu's Section, and UI tests find them by those
            Button { selectAll(board) } label: { Label("Select all", systemImage: "checkmark.circle") }
                .disabled(board.map { $0.shapes.isEmpty && $0.lines.isEmpty } ?? true)
            Button { paste(board) } label: { Label("Paste", systemImage: "doc.on.clipboard") }
                .disabled(!client.canEdit || !UIPasteboard.general.hasStrings)
                .accessibilityIdentifier("boardPaste")
            Button { showTemplates = true } label: { Label("Add a template", systemImage: "square.grid.2x2") }
                .disabled(!client.canEdit)
                .accessibilityIdentifier("boardTemplates")
            if !sql.isEmpty {
                Button {
                    UIPasteboard.general.string = sql
                    say("Copied the tables as SQL")
                } label: { Label("Copy tables as SQL", systemImage: "tablecells") }
            }
            Divider()
            Button { resetView() } label: { Label("Reset view", systemImage: "arrow.up.left.and.arrow.down.right") }
            Button { copyLink() } label: { Label("Copy link", systemImage: "link") }
                .accessibilityIdentifier("boardCopyLink")
            Divider()
            Button(role: .destructive) { confirmClear = true } label: { Label("Clear board", systemImage: "trash") }
                .disabled(!client.canEdit)
        } label: {
            Image(systemName: "ellipsis.circle")
        }
        .accessibilityLabel("Board menu")
        .accessibilityIdentifier("boardMenu")
    }

    // MARK: changing the board

    /// Changes the board and keeps the step for Undo.
    @discardableResult
    func change(_ f: (inout JSON) -> Void) -> Bool {
        let before = client.data.flatMap { WhiteboardView.json($0, boardId) }
        guard client.edit({ d, _ in f(&d) }) else { return false }
        let after = client.data.flatMap { WhiteboardView.json($0, boardId) }
        BoardHistory.shared.steps.record(boardId, BoardUndo.diff(before: before, after: after), merge: false)
        return true
    }

    var currentBoard: WhiteboardView? {
        memo.board(client.data, id: boardId)
    }

    func undo() {
        guard client.canEdit, let step = BoardHistory.shared.steps.takeUndo(boardId) else { return }
        var back: [BoardChange] = []
        client.edit { d, _ in back = Edits.applyBoardStep(&d, board: boardId, step) }
        BoardHistory.shared.steps.undone(boardId, back)
        pick = pick.kept(currentBoard)
    }

    func redo() {
        guard client.canEdit, let step = BoardHistory.shared.steps.takeRedo(boardId) else { return }
        var back: [BoardChange] = []
        client.edit { d, _ in back = Edits.applyBoardStep(&d, board: boardId, step) }
        BoardHistory.shared.steps.redone(boardId, back)
        pick = pick.kept(currentBoard)
    }

    /// Up as long as the app's other notices (NoticeToast, 4 s): a shorter
    /// one was gone before it could be read after the menu closed.
    func say(_ s: LocalizedStringKey) {
        toast = s
        toastId += 1
        let n = toastId
        Task {
            try? await Task.sleep(for: .seconds(4))
            if toastId == n { toast = nil }
        }
    }

    /// The board's link on the clipboard, the same the Mac copies: tapped in
    /// a message or opened on another device, it opens this board.
    func copyLink() {
        UIPasteboard.general.string = ItemLink.whiteboard(boardId).url
        say("Link copied")
    }

    func resetView() {
        withAnimation(.easeInOut(duration: 0.25)) {
            offset = .zero
            zoom = 1
        }
    }

    func selectAll(_ b: WhiteboardView?) {
        guard let b else { return }
        tool = .select
        pick = BoardPick(shapes: b.shapes.map(\.id), lines: b.lines.map(\.id))
    }

    /// The middle of what shows, on the board.
    var middle: CGPoint { toBoard(CGPoint(x: size.width / 2, y: size.height / 2)) }

    /// Shapes and lines copied on either app go on the board in the middle
    /// of what shows, picked; words become a label.
    func paste(_ b: WhiteboardView?) {
        guard let text = UIPasteboard.general.string else { return }
        let at = middle
        if let clip = BoardClip(text: text) {
            var made: (shapes: [UInt64], lines: [UInt64]) = ([], [])
            change { d in made = Edits.paste(&d, board: boardId, clip: clip, at: at, newId: client.newId) }
            tool = .select
            pick = BoardPick(shapes: made.shapes, lines: made.lines)
        } else if !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            let words = String(text.reversed().drop(while: \.isWhitespace).reversed())
            let id = client.newId()
            let size = ShapeEditor.labelSize(words)
            let c = color
            change { Edits.addLabel(&$0, board: boardId, id: id, text: words, at: at, size: size, color: c) }
            tool = .select
            pick = BoardPick(shapes: [id])
        }
    }

    func copy(_ b: WhiteboardView, cut: Bool) {
        guard let j = client.data.flatMap({ WhiteboardView.json($0, boardId) }) else { return }
        let clip = BoardClip(board: j, shapes: pick.shapes, lines: pick.lines)
        guard !clip.isEmpty else { return }
        UIPasteboard.general.string = clip.text
        if cut { deletePick() }
    }

    func duplicate(_ b: WhiteboardView) {
        guard let j = client.data.flatMap({ WhiteboardView.json($0, boardId) }) else { return }
        let clip = BoardClip(board: j, shapes: pick.shapes, lines: pick.lines)
        var made: (shapes: [UInt64], lines: [UInt64]) = ([], [])
        change { d in made = Edits.paste(&d, board: boardId, clip: clip, at: nil, newId: client.newId) }
        pick = BoardPick(shapes: made.shapes, lines: made.lines)
    }

    func deletePick() {
        let p = pick
        pick = BoardPick()
        change { Edits.deleteItems(&$0, board: boardId, shapes: p.shapes, lines: p.lines, notes: p.note.map { [$0] } ?? []) }
    }

    /// A template laid out on this board; an empty board still named as it
    /// was made takes the template's name, as on the Mac.
    func fill(_ t: BoardTemplate, _ b: WhiteboardView?) {
        let ids = (0..<t.idsNeeded).map { _ in client.newId() }
        let rename = b.map { $0.strokes.isEmpty && $0.notes.isEmpty && $0.shapes.isEmpty && $0.lines.isEmpty && $0.name.wholeMatch(of: /Whiteboard \d+/) != nil } ?? false
        change { d in
            Edits.fillTemplate(&d, board: boardId, template: t, ids: ids, translate: localized)
            if rename { Edits.renameWhiteboard(&d, board: boardId, to: localized(t.name)) }
        }
        tool = .select
        pick = BoardPick(shapes: ids, lines: ids).kept(currentBoard)
    }

    func edit(_ n: StickyView) {
        noteText = n.text
        editing = n
    }

    func editShape(_ id: UInt64) {
        // a picture's text is only its file's name
        editingShape = currentBoard?.shapes.first { $0.id == id && $0.kind != .image }
    }

    // MARK: pictures

    /// Fetching the board's pictures, and the pickers that add more
    /// (hung on an empty view: the body was too long to type-check).
    func pictureSources(_ board: WhiteboardView?) -> some View {
        Color.clear
            .task(id: board?.shapes.filter(\.isPicture).map(\.file) ?? []) {
                await pictures.load(board?.shapes ?? [], client: client)
            }
            .onChange(of: client.state.isConnected) { if client.state.isConnected { pictures.retry() } }
            .confirmationDialog("Add a picture or PDF", isPresented: $askSource, titleVisibility: .visible) {
                Button("Photos") { choosingPhotos = true }
                Button("Files") { importing = true }
            }
            .photosPicker(isPresented: $choosingPhotos, selection: $photoItems, maxSelectionCount: 10, matching: .images)
            .onChange(of: photoItems) {
                let items = photoItems
                photoItems = []
                if !items.isEmpty { addPhotos(items) }
            }
            .fileImporter(isPresented: $importing, allowedContentTypes: [.image, .pdf], allowsMultipleSelection: true) { result in
                guard case .success(let urls) = result else { return }
                addFiles(urls)
            }
    }

    /// The board point in the middle of the view: where added pictures go.
    var viewMiddle: [Double] {
        let c = toBoard(CGPoint(x: size.width / 2, y: size.height / 2))
        return [c.x, c.y]
    }

    func addPhotos(_ items: [PhotosPickerItem]) {
        let (server, auth, at) = (client.settings.server, client.fileAuth, viewMiddle)
        adding += 1
        Task {
            var made: [BoardPicture] = []
            var failure: String?
            for item in items {
                do { made.append(try await BoardPictureMaker.photo(item, server: server, auth: auth)) } catch { failure = error.localizedDescription }
            }
            putOn(made, at: at, failure: failure, cut: false)
        }
    }

    func addFiles(_ urls: [URL]) {
        let (server, auth, at) = (client.settings.server, client.fileAuth, viewMiddle)
        adding += 1
        Task {
            var made: [BoardPicture] = []
            var failure: String?
            var cut = false
            for url in urls {
                do {
                    let got = try await BoardPictureMaker.file(url, server: server, auth: auth)
                    made += got.pictures
                    cut = cut || got.cut
                } catch let e as FileError {
                    failure = e.explanation
                } catch {
                    failure = error.localizedDescription
                }
            }
            putOn(made, at: at, failure: failure, cut: cut)
        }
    }

    /// Pictures that went up go on the board, laid out from `at`, as one
    /// step for Undo.
    func putOn(_ made: [BoardPicture], at: [Double], failure: String?, cut: Bool) {
        adding -= 1
        if !made.isEmpty {
            let ids = made.map { _ in client.newId() }
            change { Edits.addPictures(&$0, board: boardId, pictures: made, ids: ids, at: at) }
        }
        if let failure {
            say("\(failure)")
        } else if cut {
            say("Only the first \(WhiteboardPictures.maxPages) pages of a PDF go on a whiteboard.")
        }
    }

    func pickActions(_ b: WhiteboardView) -> PickBar.Actions {
        PickBar.Actions(
            colour: { c in
                if let n = pick.note {
                    change { Edits.changeNote(&$0, board: boardId, note: n, color: c) }
                } else {
                    let p = pick
                    change { Edits.colourItems(&$0, board: boardId, shapes: p.shapes, lines: p.lines, color: c) }
                }
            },
            fill: { id, on in change { Edits.styleShape(&$0, board: boardId, shape: id, filled: on) } },
            align: { id, a in change { Edits.styleShape(&$0, board: boardId, shape: id, align: a) } },
            copySQL: { s in
                UIPasteboard.general.string = WhiteboardShapes.tableSQL(s, shapes: b.shapes, lines: b.lines)
                say("Copied the table as SQL")
            },
            lineStyle: { id, elbow, dashed in
                change { Edits.styleLine(&$0, board: boardId, line: id, elbow: elbow, dashed: dashed) }
                rememberStyle(id)
            },
            lineEnd: { id, side, key in
                change { Edits.setLineEnd(&$0, board: boardId, line: id, side: side, key: key) }
                rememberStyle(id)
            },
            lineUp: { k in
                let ids = pick.shapes
                change { Edits.lineUp(&$0, board: boardId, shapes: ids, k) }
            },
            edit: {
                if let n = pick.note, let note = b.notes.first(where: { $0.id == n }) {
                    edit(note)
                } else if let id = pick.shape {
                    editShape(id)
                } else if let id = pick.line, let l = b.lines.first(where: { $0.id == id }) {
                    lineText = l.text
                    editingLine = l
                }
            },
            copy: { copy(b, cut: false) },
            cut: { copy(b, cut: true) },
            duplicate: { duplicate(b) },
            delete: { deletePick() }
        )
    }

    /// The next line drawn with the Line tool looks like the one just
    /// changed (wb_change_line).
    func rememberStyle(_ id: UInt64) {
        guard let l = currentBoard?.lines.first(where: { $0.id == id }) else { return }
        lineStyle = BoardLineStyle(elbow: l.elbow, dashed: l.dashed, arrow: l.arrow, start: l.startLook, end: l.end)
    }

    // MARK: fingers

    /// Two fingers move and zoom the board, keeping the board point between
    /// them under them; whatever one finger had begun stops.
    func pinched(_ phase: TwoFingers.Phase, _ centre: CGPoint, _ distance: CGFloat) {
        switch phase {
        case .began:
            holdTask?.cancel()
            // the eraser's swipe stops here; what it touched stays erased
            eraseTouched()
            drawing = []
            linking = nil
            marquee = nil
            shapePreview = [:]
            notePreview = [:]
            endPreview = nil
            guides = []
            grab = .ignored
            pinchStart = (offset, zoom, centre, max(distance, 1))
        case .changed:
            guard let s = pinchStart else { return }
            let z = min(max(s.zoom * distance / s.distance, 0.2), 4)
            let b = CGPoint(x: (s.centre.x - s.offset.width) / s.zoom, y: (s.centre.y - s.offset.height) / s.zoom)
            zoom = z
            offset = CGSize(width: centre.x - b.x * z, height: centre.y - b.y * z)
        case .ended:
            pinchStart = nil
            if !dragging { grab = nil }
        }
    }

    func drag(_ b: WhiteboardView?) -> some Gesture {
        DragGesture(minimumDistance: 0)
            .updating($touching) { _, on, _ in on = true }
            .onChanged { g in
                dragging = true
                if grab == .ignored { return }
                // the others on the board see my finger as my pointer
                let at = toBoard(g.location)
                client.here.point(HerePoint(at.x, at.y))
                switch tool {
                case .select: selectMoved(g, b)
                case .pen:
                    guard client.canEdit else { return }
                    drawing.append([at.x, at.y])
                case .eraser:
                    guard client.canEdit, let b else { return }
                    erase(from: erasedFrom ?? toBoard(g.startLocation), to: at, b)
                    erasedFrom = at
                case .line:
                    guard client.canEdit else { return }
                    linking = (toBoard(g.startLocation), at)
                default: break
                }
            }
            .onEnded { g in
                dragging = false
                client.here.point(nil)
                defer {
                    grab = nil
                    erasedFrom = nil
                    eraseTouched()
                }
                if grab == .ignored { return }
                let at = toBoard(g.location)
                let tapped = hypot(g.translation.width, g.translation.height) < 6
                // a tap on a comment's pin opens it, whatever the tool
                if tapped, let c = commentAt(b, g.location) {
                    drawing = []
                    linking = nil
                    openComment = c.id
                    return
                }
                let note = tapped ? noteAt(b, g.location) : nil
                switch tool {
                case .select:
                    selectEnded(g, b)
                case .pen:
                    let pts = drawing
                    drawing = []
                    if let note {
                        edit(note)
                    } else if client.canEdit {
                        let (c, w) = (color, penWidth)
                        change { Edits.addStroke(&$0, board: boardId, points: pts, color: c, width: w) }
                    }
                case .eraser:
                    eraseTouched()
                    if let note { edit(note) }
                case .note:
                    if let note {
                        edit(note)
                    } else {
                        let c = color
                        change { Edits.addNote(&$0, board: boardId, at: [at.x, at.y], color: c) }
                    }
                case .shape:
                    if let note { edit(note); return }
                    // put down where tapped, then its words (as the Mac opens them)
                    let (id, k, c) = (client.newId(), kind, color)
                    guard change({ Edits.addShape(&$0, board: boardId, id: id, kind: k, at: [at.x, at.y], color: c) }) else { return }
                    tool = .select
                    pick = BoardPick(shapes: [id])
                    editShape(id)
                case .line:
                    linking = nil
                    if let note { edit(note); return }
                    addLine(b, from: toBoard(g.startLocation), to: at)
                case .comment:
                    guard client.canEdit, tapped else { return }
                    commentSpot = at
                }
            }
    }

    /// The topmost note at screen point `p`.
    func noteAt(_ b: WhiteboardView?, _ p: CGPoint) -> StickyView? {
        b?.notes.last { screen($0.rect).contains(p) }
    }

    func near(_ p: CGPoint, _ q: CGPoint, _ r: CGFloat = 22) -> Bool { hypot(p.x - q.x, p.y - q.y) <= r }

    /// What a finger coming down at screen point `p` takes with the Select
    /// tool: a handle of the pick, a note, a shape, or the board.
    func grabAt(_ p: CGPoint, _ b: WhiteboardView) -> Grab {
        let editable = client.canEdit
        if editable, let id = pick.shape, let s = b.shapes.first(where: { $0.id == id }) {
            let r = screen(s.rect)
            // a corner's handle sits a little outside it: a drag just
            // inside the corner moves the shape
            for (k, c) in corners(r).enumerated() {
                let out = CGPoint(x: c.x + (c.x < r.midX ? -6 : 6), y: c.y + (c.y < r.midY ? -6 : 6))
                if near(p, out, 18) { return .corner(id, k) }
            }
            for (dir, c) in pluses(r).enumerated() where near(p, c) { return .plus(id, dir) }
        }
        if editable, let id = pick.line, let l = b.lines.first(where: { $0.id == id }) {
            for (side, c) in lineEnds(l, b.shapes) where near(p, c) { return .lineEnd(id, side) }
        }
        if editable, let id = pick.note, let n = b.notes.first(where: { $0.id == id }) {
            let r = screen(n.rect)
            if near(p, CGPoint(x: r.maxX, y: r.maxY), 20) { return .noteCorner(id) }
        }
        if let n = noteAt(b, p) { return .note(n.id, n.pos) }
        if let s = WhiteboardShapes.shape(at: toBoard(p), in: b.shapes) {
            let ids = pick.shapes.contains(s.id) && pick.isGroup ? pick.shapes : [s.id]
            var starts: [UInt64: [Double]] = [:]
            for sh in b.shapes where ids.contains(sh.id) { starts[sh.id] = sh.pos }
            return .shapes(starts)
        }
        return .press
    }

    func selectMoved(_ g: DragGesture.Value, _ b: WhiteboardView?) {
        guard let b else { return }
        if grab == nil {
            grab = grabAt(g.startLocation, b)
            if grab == .press {
                // a touch and hold on the empty board, then a drag, picks
                // what the box covers
                holdTask?.cancel()
                holdTask = Task {
                    try? await Task.sleep(for: .seconds(0.4))
                    guard !Task.isCancelled, grab == .press else { return }
                    armed = true
                    UIImpactFeedbackGenerator(style: .medium).impactOccurred()
                }
            }
        }
        let moved = hypot(g.translation.width, g.translation.height) >= 6
        let d = CGSize(width: g.translation.width / zoom, height: g.translation.height / zoom)
        let at = toBoard(g.location)
        switch grab {
        case let .corner(id, k):
            guard let s = b.shapes.first(where: { $0.id == id }) else { return }
            shapePreview = [id: WhiteboardShapes.resized(s, corner: k, to: at)]
        case let .plus(id, _):
            guard moved, let s = b.shapes.first(where: { $0.id == id }) else { return }
            linking = (CGPoint(x: s.rect.midX, y: s.rect.midY), at)
        case let .lineEnd(id, side):
            endPreview = (id, side, at)
        case let .noteCorner(id):
            guard let n = b.notes.first(where: { $0.id == id }) else { return }
            let s = WhiteboardShapes.noteResized(n.size, by: d)
            notePreview = [id: CGRect(x: n.pos[0], y: n.pos[1], width: s[0], height: s[1])]
        case let .shapes(starts):
            guard moved, client.canEdit else { return }
            let sizes = Dictionary(uniqueKeysWithValues: b.shapes.filter { starts[$0.id] != nil }.map { ($0.id, $0.size) })
            var bb: CGRect?
            for (id, p) in starts {
                let r = CGRect(x: p[0], y: p[1], width: sizes[id]?[0] ?? 0, height: sizes[id]?[1] ?? 0)
                bb = bb.map { $0.union(r) } ?? r
            }
            guard let bb else { return }
            let others = b.shapes.filter { starts[$0.id] == nil }.map { ($0.pos, $0.size) } + b.notes.map { ($0.pos, $0.size) }
            let (to, lines) = WhiteboardShapes.snap([bb.minX + d.width, bb.minY + d.height], size: [bb.width, bb.height], others: seen(others), reach: 6 / zoom)
            let off = CGSize(width: to[0] - bb.minX, height: to[1] - bb.minY)
            var preview: [UInt64: CGRect] = [:]
            for (id, p) in starts {
                preview[id] = CGRect(x: p[0] + off.width, y: p[1] + off.height, width: sizes[id]?[0] ?? 0, height: sizes[id]?[1] ?? 0)
            }
            shapePreview = preview
            guides = lines
        case let .note(id, start):
            guard moved, client.canEdit, let n = b.notes.first(where: { $0.id == id }) else { return }
            let others = b.notes.filter { $0.id != id }.map { ($0.pos, $0.size) } + b.shapes.map { ($0.pos, $0.size) }
            let (to, lines) = WhiteboardShapes.snap([start[0] + d.width, start[1] + d.height], size: n.size, others: seen(others), reach: 6 / zoom)
            notePreview = [id: CGRect(x: to[0], y: to[1], width: n.size[0], height: n.size[1])]
            guides = lines
        case .press:
            guard moved else { return }
            holdTask?.cancel()
            grab = armed ? .marquee(toBoard(g.startLocation)) : .pan(offset)
            selectMoved(g, b)
        case let .pan(start):
            offset = CGSize(width: start.width + g.translation.width, height: start.height + g.translation.height)
        case let .marquee(a):
            marquee = CGRect(x: min(a.x, at.x), y: min(a.y, at.y), width: abs(at.x - a.x), height: abs(at.y - a.y))
        case .ignored, nil: break
        }
    }

    /// Of these, the ones on screen: a dragged shape lines up only with
    /// what can be seen.
    func seen(_ items: [([Double], [Double])]) -> [([Double], [Double])] {
        let view = CGRect(origin: .zero, size: size)
        return items.filter { screen(CGRect(x: $0.0[0], y: $0.0[1], width: $0.1[0], height: $0.1[1])).intersects(view) }
    }

    func selectEnded(_ g: DragGesture.Value, _ b: WhiteboardView?) {
        holdTask?.cancel()
        defer {
            armed = false
            shapePreview = [:]
            notePreview = [:]
            endPreview = nil
            guides = []
            marquee = nil
            linking = nil
        }
        guard let b else { return }
        let tapped = hypot(g.translation.width, g.translation.height) < 6
        let at = toBoard(g.location)
        switch grab ?? grabAt(g.startLocation, b) {
        case let .corner(id, _):
            if let r = shapePreview[id], let s = b.shapes.first(where: { $0.id == id }), r != s.rect {
                change { Edits.placeShape(&$0, board: boardId, shape: id, rect: r) }
            }
        case let .plus(id, dir):
            guard let s = b.shapes.first(where: { $0.id == id }) else { return }
            let (nid, lid) = (client.newId(), client.newId())
            if tapped, s.kind == .table, dir == 2 {
                change { Edits.addColumn(&$0, board: boardId, shape: id) }
                editShape(id)
            } else if tapped {
                guard change({ Edits.grow(&$0, board: boardId, shape: id, dir: dir, id: nid, lineId: lid) }) else { return }
                pick = BoardPick(shapes: [nid])
                editShape(nid)
            } else {
                var made = Edits.GrowDrop.nothing
                change { made = Edits.growDrop(&$0, board: boardId, shape: id, at: at, id: nid, lineId: lid) }
                if made == .shape {
                    pick = BoardPick(shapes: [nid])
                    editShape(nid)
                }
            }
        case let .lineEnd(id, side):
            if !tapped { change { Edits.moveLineEnd(&$0, board: boardId, line: id, side: side, to: [at.x, at.y]) } }
        case let .noteCorner(id):
            if let r = notePreview[id], !tapped { change { Edits.changeNote(&$0, board: boardId, note: id, size: [r.width, r.height]) } }
        case let .shapes(starts):
            if tapped {
                guard let id = WhiteboardShapes.shape(at: toBoard(g.startLocation), in: b.shapes)?.id else { return }
                // a tap on the one picked writes in it
                if pick.shape == id {
                    editShape(id)
                } else {
                    pick = BoardPick(shapes: [id])
                }
            } else {
                var to: [UInt64: [Double]] = [:]
                for (id, p) in starts {
                    if let r = shapePreview[id], [r.minX, r.minY] != p { to[id] = [r.minX, r.minY] }
                }
                if !to.isEmpty { change { Edits.moveItems(&$0, board: boardId, shapes: to) } }
                if starts.count == 1, let id = starts.keys.first, !pick.shapes.contains(id) { pick = BoardPick(shapes: [id]) }
            }
        case let .note(id, start):
            if tapped {
                if pick.note == id, let n = b.notes.first(where: { $0.id == id }) {
                    edit(n)
                } else {
                    pick = BoardPick(note: id)
                }
            } else if let r = notePreview[id], [r.minX, r.minY] != start {
                change { Edits.moveItems(&$0, board: boardId, shapes: [:], notes: [id: [r.minX, r.minY]]) }
                pick = BoardPick(note: id)
            }
        case .press:
            // a tap on a line picks it (a second tap writes on it); on
            // nothing, lets the pick go
            if let l = lineNear(b, at) {
                if pick.line == l.id {
                    lineText = l.text
                    editingLine = l
                } else {
                    pick = BoardPick(lines: [l.id])
                }
            } else {
                pick = BoardPick()
            }
        case .marquee:
            if let m = marquee {
                let p = WhiteboardShapes.picked(in: m, b.shapes, b.lines)
                pick = BoardPick(shapes: p.shapes, lines: p.lines)
            }
        case .pan, .ignored: break
        }
    }

    /// The eraser's swipe from `a` to `b` touches these strokes: they go
    /// from sight now, and off the board when the finger lifts.
    func erase(from a: CGPoint, to p: CGPoint, _ b: WhiteboardView) {
        for s in b.strokes where !erasing.contains(s.id) && WhiteboardShapes.strokeHit(s.points, a, p, reach: s.width + 14 / zoom) {
            erasing.insert(s.id)
        }
    }

    /// The strokes the swipe touched come off the board, in one change and
    /// one Undo step. Called whenever the swipe stops
    /// (finger lifted, a second finger, the drag cancelled, another tool,
    /// the app leaving the screen); a second call does nothing.
    func eraseTouched() {
        guard !erasing.isEmpty else { return }
        let hit = erasing
        erasing = []
        change { d in for id in hit { Edits.eraseStroke(&d, board: boardId, stroke: id) } }
    }

    /// The Line tool's drag: from the shape (and table row) it starts on to
    /// the one it ends on, or loose ends; nothing for a drag that stays
    /// inside one shape or barely moves.
    func addLine(_ b: WhiteboardView?, from pa: CGPoint, to pb: CGPoint) {
        guard let b else { return }
        let sa = WhiteboardShapes.shape(at: pa, in: b.shapes)
        let sb = WhiteboardShapes.shape(at: pb, in: b.shapes)
        if let sa, sa.id == sb?.id { return }
        if sb == nil, hypot(pb.x - pa.x, pb.y - pa.y) < 12 { return }
        let f = (sa?.id ?? 0, sa.map { WhiteboardShapes.rowAt($0, pa) } ?? 0)
        let t = (sb?.id ?? 0, sb.map { WhiteboardShapes.rowAt($0, pb) } ?? 0)
        let (id, c, st) = (client.newId(), color, lineStyle)
        change { Edits.addLine(&$0, board: boardId, id: id, from: f, to: t, a: [pa.x, pa.y], b: [pb.x, pb.y], color: c, style: st) }
    }

    func lineNear(_ b: WhiteboardView, _ q: CGPoint) -> BoardLine? {
        b.lines.last { WhiteboardShapes.distance(q, to: WhiteboardShapes.linePath($0, b.shapes)) < 14 / zoom }
    }
}

/// What is on a whiteboard (the grid, pictures, lines, shapes and strokes), drawn on
/// a layer of its own: compared by what it shows, so the stroke being drawn
/// over it doesn't draw every stroke again with each move of the pen.
struct BoardLayer: View, Equatable {
    let strokes: [StrokeView]
    let shapes: [BoardShape]
    let lines: [BoardLine]
    let pickedLines: [UInt64]
    /// Strokes an eraser swipe is taking (not drawn).
    let erasing: Set<UInt64>
    let offset: CGSize
    let zoom: CGFloat
    let dark: Bool
    /// The pictures decoded so far (by file).
    var pictures = BoardImages()

    var body: some View {
        Canvas { ctx, size in
            dots(ctx, size)
            var c = ctx
            c.translateBy(x: offset.width, y: offset.height)
            c.scaleBy(x: zoom, y: zoom)
            let p = BoardPainter(ctx: c, dark: dark)
            // pictures under everything, so what is drawn on them shows
            for sh in shapes where sh.kind == .image { p.picture(sh, pictures.byFile[sh.file]) }
            for l in lines { p.line(l, shapes, picked: pickedLines.contains(l.id)) }
            for sh in shapes { p.shape(sh) }
            for s in strokes where !erasing.contains(s.id) { p.stroke(s.points, s.color, s.width) }
        }
    }

    /// The Mac's dot grid, moving and zooming with the board.
    func dots(_ ctx: GraphicsContext, _ size: CGSize) {
        let step = 24 * zoom
        guard step >= 6 else { return }
        func first(_ o: CGFloat) -> CGFloat { o - (o / step).rounded(.down) * step }
        var path = Path()
        var y = first(offset.height)
        while y < size.height {
            var x = first(offset.width)
            while x < size.width {
                path.addEllipse(in: CGRect(x: x - 1, y: y - 1, width: 2, height: 2))
                x += step
            }
            y += step
        }
        ctx.fill(path, with: .color(Color(.separator).opacity(0.6)))
    }
}

/// An open comment's id, for `.sheet(item:)`.
struct CommentRef: Identifiable {
    let id: UInt64
}
