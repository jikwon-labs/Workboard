// Whiteboards: the canvas with its pen, sticky notes, pan and zoom, and
// Undo. The bars floating over it are in wb_panels.rs, the list of boards
// and the templates in wb_library.rs, shapes and lines in wb_shapes.rs.

use super::*;

/// A whiteboard just made on this screen: its row in the sidebar lights up,
/// its name field takes the typing focus (the name selected, so typing
/// replaces it), and while it is empty a card in its middle says it was made
/// and offers ways to start. Before, a new board was an empty grey box and
/// people were not sure their click had done anything.
#[derive(Clone, Debug)]
pub struct WbNew {
    pub id: u64,
    /// Input time of the first frame it was on screen (the light fades from there).
    pub since: Option<f64>,
    /// The name field still has to take the focus.
    pub focus: bool,
    /// The "how to start" card is still up.
    pub start: bool,
    /// The name it was made with: a template renames it only if untouched.
    pub name: String,
    /// "More templates" was pressed: the card lists every template, and the
    /// one picked fills this board (it used to go to the list of boards,
    /// where a template made another board and left this one empty).
    pub all_templates: bool,
    /// A template renamed it: if the name field still has the focus, its
    /// selection is put over the whole new name (it covered the old one,
    /// and typing would have left the end of the new name behind).
    pub renamed: bool,
}

/// Where the board's 0,0 sits in the canvas at the starting view: clear of
/// the tool bar down the left and the name bar at the top, which float over
/// the board.
pub const WB_ORIGIN: egui::Vec2 = egui::Vec2::new(88.0, 84.0);

/// A sticky note's paper: its colour as a tint of the page, so the dark
/// text on it reads (a full blue or green behind black text did not).
pub(crate) fn note_fill(t: &Theme, c: [u8; 3]) -> Color32 {
    mix(t.bg, rgb(c), if t.dark { 0.42 } else { 0.32 })
}

/// Which fields of a shape or line one undo step changed (bits).
pub type Fields = u16;

/// What the whiteboard's Undo takes back, newest last. Only my own actions
/// are kept here, by the id of the stroke or note, so a teammate's stroke
/// or note merged in meanwhile is never the one taken back.
pub enum WbUndo {
    /// I drew this stroke.
    Stroke(u64),
    /// I added this note.
    Note(u64),
    /// I deleted this note; it sat at this place in the list.
    NoteGone(usize, Sticky),
    /// I erased this stroke; it sat at this place in the list.
    StrokeGone(usize, WbStroke),
    /// I dragged this note away from this spot.
    NoteMoved(u64, [f32; 2]),
    /// I resized this note from this size.
    NoteResized(u64, [f32; 2]),
    /// I gave this note another colour; this is the one it had.
    NoteColour(u64, [u8; 3]),
    /// I added these shapes and lines (by id).
    Added(Vec<u64>, Vec<u64>),
    /// I deleted these shapes and lines; each sat at this place in its
    /// list when it was taken out.
    Removed(Vec<(usize, WbShape)>, Vec<(usize, WbLine)>),
    /// I moved, resized or restyled this shape; this is how it was, and
    /// which of its fields the step changed (`wb_shapes::SH_*`): Undo puts
    /// back only those.
    ShapeWas(WbShape, Fields),
    /// I moved an end of or restyled this line; this is how it was, and
    /// which fields the step changed (`wb_shapes::LN_*`).
    LineWas(WbLine, Fields),
    /// Several steps taken at once (shapes moved together, recoloured
    /// together); Undo takes them all back.
    Many(Vec<WbUndo>),
}

/// How a whiteboard is shown: board coordinates (where strokes and notes
/// are stored) map to the screen as `origin + pan + board * zoom`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WbView {
    pub pan: egui::Vec2,
    pub zoom: f32,
}

impl Default for WbView {
    fn default() -> Self {
        WbView {
            pan: egui::Vec2::ZERO,
            zoom: 1.0,
        }
    }
}

/// A whiteboard tool, chosen in the tool bar down the left.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum WbTool {
    #[default]
    Pen,
    Sticky,
    Select,
    Eraser,
    Shape,
    Line,
    /// Writes words straight on the board (a label with no outline).
    Text,
    /// Pins a short comment to a spot on the board (wb_comments.rs).
    Comment,
}

/// Several shapes and lines picked together on one board (a drag over the
/// empty board, Select all, Shift+click or a paste): (board, shapes, lines).
pub type WbGroup = (u64, Vec<u64>, Vec<u64>);

/// Screen state of the whiteboard pages (not saved).
pub struct WhiteboardUi {
    /// The board open on the page.
    pub open: Option<u64>,
    pub tool: WbTool,
    /// The pen's (and a new note's) colour.
    pub color: [u8; 3],
    /// Pen width (0 = the standard 2.5).
    pub width: f32,
    pub undo: Vec<(u64, WbUndo)>,
    /// What Redo puts back: the steps Undo took back, newest last. A new
    /// step on that board forgets them.
    pub redo: Vec<(u64, WbUndo)>,
    /// The pen stroke being drawn: (whiteboard, stroke id).
    pub drawing: Option<(u64, u64)>,
    /// The note being dragged: (whiteboard, note id, where it was when the
    /// drag began). Its place follows the pointer from there, so lining up
    /// with another note can let go again as the pointer moves on.
    pub note_drag: Option<(u64, u64, [f32; 2])>,
    /// Each whiteboard's pan and zoom on screen.
    pub view: HashMap<u64, WbView>,
    /// The whiteboard just made here, shown as new for a moment.
    pub new: Option<WbNew>,
    /// The shape or line the Select tool has picked: (whiteboard, pick).
    pub sel: Option<(u64, WbSel)>,
    /// The shape being typed in: (whiteboard, shape, still to take the focus).
    pub edit: Option<(u64, u64, bool)>,
    /// The row of the table being typed in (0 its name, 1 its first column).
    pub row: usize,
    /// The line whose words are being typed: (whiteboard, line, still to
    /// take the focus).
    pub line_edit: Option<(u64, u64, bool)>,
    /// Shapes and lines picked together (then `sel` is None).
    pub group: Option<WbGroup>,
    /// A drag over the empty board picking what it covers: (whiteboard,
    /// where it started on the board).
    pub marquee: Option<(u64, [f32; 2])>,
    /// Shapes being dragged: (whiteboard, each shape and where it was when
    /// the drag began). They follow the pointer from there, lining up with
    /// the shapes and notes around them.
    pub shape_drag: Option<(u64, Vec<(u64, [f32; 2])>)>,
    /// The Shape tool's shape.
    pub kind: ShapeKind,
    /// How the Line tool draws.
    pub line_style: WbLineStyle,
    /// The line being dragged out with the Line tool.
    pub link: Option<WbLink>,
    /// Where the floating bars were on screen last frame: a middle-button
    /// drag that starts on one doesn't move the board.
    pub bars: Vec<egui::Rect>,
    /// The board point in the middle of each board's view, where pictures
    /// chosen or pasted go.
    pub center: HashMap<u64, [f32; 2]>,
    /// The board drawn last, and the pass it was drawn in: a Cmd+V with a
    /// picture on the clipboard puts it there while it is on screen.
    pub shown: Option<(u64, u64)>,
    /// A picture pasted just now goes onto this board (`wb_paste_pictures`).
    pub pasting_into: Option<u64>,
    /// The comment being written or read (wb_comments.rs).
    pub talk: super::wb_comments::WbTalk,
}

impl Default for WhiteboardUi {
    fn default() -> Self {
        WhiteboardUi {
            open: None,
            tool: WbTool::default(),
            color: WB_COLORS[0],
            width: 0.0,
            undo: vec![],
            redo: vec![],
            drawing: None,
            note_drag: None,
            view: HashMap::new(),
            new: None,
            sel: None,
            edit: None,
            row: 0,
            line_edit: None,
            group: None,
            marquee: None,
            shape_drag: None,
            kind: ShapeKind::Rect,
            line_style: WbLineStyle::default(),
            link: None,
            bars: vec![],
            center: HashMap::new(),
            shown: None,
            pasting_into: None,
            talk: Default::default(),
        }
    }
}

/// What a board's page holds only while it is on screen: the board open,
/// the stroke or drag under way, the pick and the bars' places. Each window
/// that shows a board (popout.rs) keeps its own, so a pick or a drag in one
/// stays there; the tool, its colours, Undo and each board's view are shared.
#[derive(Default)]
pub struct WbMoment {
    pub open: Option<u64>,
    drawing: Option<(u64, u64)>,
    note_drag: Option<(u64, u64, [f32; 2])>,
    new: Option<WbNew>,
    sel: Option<(u64, WbSel)>,
    edit: Option<(u64, u64, bool)>,
    row: usize,
    line_edit: Option<(u64, u64, bool)>,
    group: Option<WbGroup>,
    marquee: Option<(u64, [f32; 2])>,
    shape_drag: Option<(u64, Vec<(u64, [f32; 2])>)>,
    link: Option<WbLink>,
    bars: Vec<egui::Rect>,
    talk: super::wb_comments::WbTalk,
}

impl WhiteboardUi {
    /// Trades this page's moment for `m` (and back again with a second call).
    pub fn swap_moment(&mut self, m: &mut WbMoment) {
        std::mem::swap(&mut self.open, &mut m.open);
        std::mem::swap(&mut self.drawing, &mut m.drawing);
        std::mem::swap(&mut self.note_drag, &mut m.note_drag);
        std::mem::swap(&mut self.new, &mut m.new);
        std::mem::swap(&mut self.sel, &mut m.sel);
        std::mem::swap(&mut self.edit, &mut m.edit);
        std::mem::swap(&mut self.row, &mut m.row);
        std::mem::swap(&mut self.line_edit, &mut m.line_edit);
        std::mem::swap(&mut self.group, &mut m.group);
        std::mem::swap(&mut self.marquee, &mut m.marquee);
        std::mem::swap(&mut self.shape_drag, &mut m.shape_drag);
        std::mem::swap(&mut self.link, &mut m.link);
        std::mem::swap(&mut self.bars, &mut m.bars);
        std::mem::swap(&mut self.talk, &mut m.talk);
    }
}

/// The Undo steps kept for each whiteboard.
pub const WB_UNDO_MAX: usize = 200;

impl WhiteboardUi {
    /// Keeps a step I took on board `wid` for Undo. Redo can no longer
    /// put back what Undo took there, as in any editor.
    pub fn did(&mut self, wid: u64, op: WbUndo) {
        self.undo.push((wid, op));
        self.redo.retain(|u| u.0 != wid);
        // the oldest steps go past WB_UNDO_MAX (they hold erased strokes
        // and shapes, kept for as long as the app runs)
        if self.undo.iter().filter(|u| u.0 == wid).count() > WB_UNDO_MAX {
            if let Some(i) = self.undo.iter().position(|u| u.0 == wid) {
                self.undo.remove(i);
            }
        }
    }
}

impl WbView {
    pub const MIN_ZOOM: f32 = 0.2;
    pub const MAX_ZOOM: f32 = 4.0;

    pub fn to_screen(&self, origin: egui::Pos2, b: [f32; 2]) -> egui::Pos2 {
        origin + self.pan + vec2(b[0], b[1]) * self.zoom
    }

    pub fn to_board(&self, origin: egui::Pos2, p: egui::Pos2) -> [f32; 2] {
        let v = (p - origin - self.pan) / self.zoom;
        [v.x, v.y]
    }

    /// Zooms by `factor`, keeping the board point under `anchor` in place.
    pub fn zoom_at(&mut self, origin: egui::Pos2, anchor: egui::Pos2, factor: f32) {
        let before = self.to_board(origin, anchor);
        self.zoom = (self.zoom * factor).clamp(Self::MIN_ZOOM, Self::MAX_ZOOM);
        let after = self.to_screen(origin, before);
        self.pan += anchor - after;
    }
}

/// Height of a note's top strip (its colour dot and x sit on it): taken
/// there, a note moves whatever the tool.
const NOTE_GRIP: f32 = 18.0;
/// The smallest zoom a note can be typed in at (below it, its text is only
/// drawn).
const TYPABLE_ZOOM: f32 = 0.45;
/// How near, on screen, a dragged note has to come to lining up with
/// another before it snaps there.
const SNAP_REACH: f32 = 6.0;
/// The dashed lines a dragged note shows when it lines up with others.
pub(crate) const GUIDE: Color32 = Color32::from_rgb(0xe8, 0x3e, 0x8c);

/// A dashed line shown while a dragged note lines up with others.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct NoteGuide {
    /// 0: an upright line at x = `at`; 1: a level line at y = `at`.
    pub axis: usize,
    pub at: f32,
    /// Where it starts and ends along the other axis.
    pub from: f32,
    pub to: f32,
}

/// Where a note `size` big dragged to `at` settles among `others` (their
/// top-left corners and sizes, in board units), and the lines it lines up
/// on. On each axis, within `reach` of another note's middle it takes that
/// middle, and within reach of an edge it takes that edge (flush with it,
/// or just touching it); the nearest wins.
pub(crate) fn snap_note(
    at: [f32; 2],
    size: [f32; 2],
    others: &[([f32; 2], [f32; 2])],
    reach: f32,
) -> ([f32; 2], Vec<NoteGuide>) {
    // a note's lines on an axis: (offset from its corner, the middle?)
    let lines = |s: f32| [(0.0, false), (s / 2.0, true), (s, false)];
    let mut pos = at;
    for axis in 0..2 {
        let mut best: Option<f32> = None;
        for (o, os) in others {
            for (a, am) in lines(size[axis]) {
                for (b, bm) in lines(os[axis]) {
                    let d = o[axis] + b - (at[axis] + a);
                    if am == bm && d.abs() <= reach && best.is_none_or(|x| d.abs() < x.abs()) {
                        best = Some(d);
                    }
                }
            }
        }
        pos[axis] += best.unwrap_or(0.0);
    }
    let on = |x: f32, y: f32| (x - y).abs() < 0.01;
    let mut guides = vec![];
    for axis in 0..2 {
        let (s, k) = (size[axis], 1 - axis);
        let mut add = |at: f32, with: Vec<&([f32; 2], [f32; 2])>| {
            if with.is_empty() {
                return;
            }
            let from = with.iter().map(|(o, _)| o[k]).fold(pos[k], f32::min);
            let to = with
                .iter()
                .map(|(o, os)| o[k] + os[k])
                .fold(pos[k] + size[k], f32::max);
            guides.push(NoteGuide { axis, at, from, to });
        };
        // middles in line: one line through them
        let mid = pos[axis] + s / 2.0;
        let in_line = |o: &&([f32; 2], [f32; 2])| on(o.0[axis] + o.1[axis] / 2.0, mid);
        add(mid, others.iter().filter(in_line).collect());
        // a note edge to edge with it
        for edge in [pos[axis], pos[axis] + s] {
            add(
                edge,
                others
                    .iter()
                    .filter(|o| {
                        !in_line(o) && (on(o.0[axis], edge) || on(o.0[axis] + o.1[axis], edge))
                    })
                    .collect(),
            );
        }
    }
    (pos, guides)
}

/// Whether the eraser going from `a` to `b` (board units) comes within
/// `reach` of the stroke `s` anywhere along it.
fn stroke_hit(s: &WbStroke, a: [f32; 2], b: [f32; 2], reach: f32) -> bool {
    let (a, b) = (pos2(a[0], a[1]), pos2(b[0], b[1]));
    let at = |q: &[f32; 2]| pos2(q[0], q[1]);
    // nowhere near the stroke as a whole: none of its pieces is either
    let mut bb = Rect::NOTHING;
    for q in &s.points {
        bb.extend_with(at(q));
    }
    if !bb.expand(reach).intersects(Rect::from_two_pos(a, b)) {
        return false;
    }
    match s.points.as_slice() {
        [] => false,
        [q] => seg_dist(a, b, at(q), at(q)) < reach,
        pts => pts
            .windows(2)
            .any(|w| seg_dist(a, b, at(&w[0]), at(&w[1])) < reach),
    }
}

/// The shortest distance between the segments `p0`-`p1` and `q0`-`q1`.
fn seg_dist(p0: egui::Pos2, p1: egui::Pos2, q0: egui::Pos2, q1: egui::Pos2) -> f32 {
    let side = |o: egui::Pos2, a: egui::Pos2, c: egui::Pos2| {
        let (u, v) = (a - o, c - o);
        u.x * v.y - u.y * v.x
    };
    let apart = |x: f32, y: f32| (x > 0.0 && y < 0.0) || (x < 0.0 && y > 0.0);
    // crossing each other
    if apart(side(q0, q1, p0), side(q0, q1, p1)) && apart(side(p0, p1, q0), side(p0, p1, q1)) {
        return 0.0;
    }
    let to_seg = |p: egui::Pos2, a: egui::Pos2, c: egui::Pos2| {
        let ac = c - a;
        let k = if ac.length_sq() > 0.0 {
            ((p - a).dot(ac) / ac.length_sq()).clamp(0.0, 1.0)
        } else {
            0.0
        };
        (a + ac * k - p).length()
    };
    to_seg(p0, q0, q1)
        .min(to_seg(p1, q0, q1))
        .min(to_seg(q0, p0, p1))
        .min(to_seg(q1, p0, p1))
}

/// The pointer while drawing with the pen: a pencil, its tip (in the pen's
/// colour) where the line starts. egui has no pencil among its cursors, so
/// the real one is hidden and this is painted at its place.
fn paint_pencil(p: &egui::Painter, tip: egui::Pos2, ink: Color32) {
    let u = vec2(1.0, -1.0).normalized();
    let v = vec2(1.0, 1.0).normalized();
    let at = |along: f32, side: f32| tip + u * along + v * side;
    let line = Stroke::new(1.2_f32, Color32::from_gray(40));
    let (cone, end) = (6.5, 20.0);
    p.add(egui::Shape::convex_polygon(
        vec![at(cone, -3.5), at(cone, 3.5), at(end, 3.5), at(end, -3.5)],
        Color32::WHITE,
        line,
    ));
    p.add(egui::Shape::convex_polygon(
        vec![tip, at(cone, 3.5), at(cone, -3.5)],
        Color32::from_rgb(0xf3, 0xdc, 0xb8),
        line,
    ));
    p.add(egui::Shape::convex_polygon(
        vec![tip, at(2.6, 1.4), at(2.6, -1.4)],
        ink,
        Stroke::new(0.8_f32, ink),
    ));
    p.line_segment([at(end - 4.0, -3.5), at(end - 4.0, 3.5)], line);
}

/// Pen and note colours on a whiteboard.
pub const WB_COLORS: [[u8; 3]; 6] = [
    [32, 32, 32],
    [0xd3, 0x3d, 0x44],
    [8, 128, 234],
    [41, 151, 100],
    [0xf8, 0xae, 0x00],
    [0x5f, 0x55, 0xee],
];

/// Where the open board is on screen this frame, for the steps that draw it.
#[derive(Clone, Copy)]
struct OnScreen {
    wid: u64,
    /// Its place in `extra.whiteboards`.
    wi: usize,
    rect: Rect,
    origin: egui::Pos2,
    view: WbView,
}

/// What `wb_pan_zoom` found this frame.
struct Pan {
    view: WbView,
    /// Space is held (a left drag pans).
    space: bool,
    middle_down: bool,
    /// The view is being dragged.
    panning: bool,
}

/// The dot grid, moving with the board.
fn paint_dot_grid(p: &egui::Painter, t: &Theme, rect: Rect, view: WbView) {
    let z = view.zoom;
    // dot grid, moving with the board
    let step = 24.0 * z;
    if step >= 6.0 {
        let off = WB_ORIGIN + view.pan;
        let first = |lo: f32, o: f32| lo + (o.rem_euclid(step));
        let mut y = first(rect.top(), off.y);
        while y < rect.bottom() {
            let mut x = first(rect.left(), off.x);
            while x < rect.right() {
                p.circle_filled(pos2(x, y), 1.0, t.border);
                x += step;
            }
            y += step;
        }
    }
}

fn paint_strokes(p: &egui::Painter, t: &Theme, wb: &Whiteboard, origin: egui::Pos2, view: WbView) {
    let z = view.zoom;
    let clip = p.clip_rect();
    for s in &wb.strokes {
        // a stroke wholly out of sight isn't drawn
        let Some(&first) = s.points.first() else {
            continue;
        };
        let (mut lo, mut hi) = (first, first);
        for q in &s.points {
            lo = [lo[0].min(q[0]), lo[1].min(q[1])];
            hi = [hi[0].max(q[0]), hi[1].max(q[1])];
        }
        let reach = Rect::from_two_pos(view.to_screen(origin, lo), view.to_screen(origin, hi))
            .expand(s.width * z + 2.0);
        if !clip.intersects(reach) {
            continue;
        }
        let pts: Vec<egui::Pos2> = s
            .points
            .iter()
            .map(|q| view.to_screen(origin, *q))
            .collect();
        p.add(egui::Shape::line(
            pts,
            Stroke::new(s.width * z, ink(&t, s.color)),
        ));
    }
}

/// The lines a dragged note lines up on, over the notes.
fn paint_guides(p: &egui::Painter, guides: &[NoteGuide], origin: egui::Pos2, view: WbView) {
    // the lines the dragged note lines up on, over the notes
    for g in guides {
        let (a, b, ext) = if g.axis == 0 {
            ([g.at, g.from], [g.at, g.to], vec2(0.0, 12.0))
        } else {
            ([g.from, g.at], [g.to, g.at], vec2(12.0, 0.0))
        };
        p.extend(egui::Shape::dashed_line(
            &[
                view.to_screen(origin, a) - ext,
                view.to_screen(origin, b) + ext,
            ],
            Stroke::new(1.0_f32, GUIDE),
            4.0,
            3.0,
        ));
    }
}

// ---------------------------------------------------------------- whiteboards

impl App {
    pub(crate) fn whiteboard_canvas(&mut self, ui: &mut Ui) {
        let t = self.t();
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(t.column_bg))
            .show_inside(ui, |ui| {
                let Some(wi) = self
                    .sweep
                    .wb
                    .open
                    .and_then(|id| self.data.extra.whiteboards.iter().position(|w| w.id == id))
                else {
                    ui.label(
                        RichText::new(tr(
                            "Create a whiteboard to sketch ideas and add sticky notes.",
                        ))
                        .color(t.text2),
                    );
                    return;
                };
                let wid = self.data.extra.whiteboards[wi].id;
                self.wb_undo_keys(ui, wid);
                if self.sweep.wb.width <= 0.0 {
                    self.sweep.wb.width = 2.5;
                }
                // the board fills the whole page; its bars float over it
                let (rect, resp) =
                    ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
                name_it(&resp, "Whiteboard canvas");
                crate::widgets::no_pointer(&resp);
                let origin = rect.min + WB_ORIGIN;
                let here = wb_net::HerePage {
                    kind: wb_net::HERE_WHITEBOARD.into(),
                    id: wid,
                };
                self.wb_follow(ui, wid, rect, origin, &here);
                let pan = self.wb_pan_zoom(ui, wid, rect, origin, &resp);
                let (view, space) = (pan.view, pan.space);
                self.live_mark(
                    ui,
                    here,
                    rect,
                    origin + view.pan,
                    view.zoom,
                    super::wb_panels::wb_faces_at(rect),
                );
                let at = OnScreen {
                    wid,
                    wi,
                    rect,
                    origin,
                    view,
                };
                let p = ui.painter_at(rect);
                p.rect_filled(rect, 0.0, t.column_bg);
                paint_dot_grid(&p, &t, rect, view);
                // strokes and notes put in without an id (an older copy)
                // get theirs before anything goes by id
                self.data.fix_board_ids();
                // pictures go where the view is, and a paste onto the board
                // shown last
                self.sweep
                    .wb
                    .center
                    .insert(wid, view.to_board(origin, rect.center()));
                self.sweep.wb.shown = Some((wid, ui.ctx().cumulative_pass_nr()));
                self.wb_take_dropped(ui, wid, rect, origin, view);
                // pictures under the pen, so what is drawn on them shows
                self.wb_paint_images(ui, &p, &t, rect, origin, view, wi);
                paint_strokes(&p, &t, &self.data.extra.whiteboards[wi], origin, view);
                // shapes and their lines, under the notes
                let shape_guides =
                    self.wb_shapes_layer(ui, &t, rect, origin, view, wi, space, resp.hovered());
                let mut guides = self.wb_note_drag_step(ui, at);
                guides.extend(shape_guides);
                let hover = ui.input(|i| i.pointer.hover_pos());
                self.wb_notes_layer(ui, &t, at, space, pan.middle_down);
                // the lines the dragged note lines up on, over the notes
                paint_guides(&p, &guides, origin, view);
                // the tools draw with the left button, in board coordinates;
                // a pan (Space or the middle button) never draws
                let primary = resp.dragged_by(egui::PointerButton::Primary)
                    || resp.drag_started_by(egui::PointerButton::Primary)
                    || resp.drag_stopped_by(egui::PointerButton::Primary)
                    || resp.clicked();
                // over the notes: the pick's handles and bar, and the box a
                // drag over the empty board is picking with
                self.wb_pick_layer(ui, &t, rect, origin, view, wi);
                self.wb_marquee_layer(ui, &t, rect, origin, view, wid);
                self.wb_clip_keys(ui, rect, origin, view, wi);
                // comment pins over everything on the board, and the card
                // of the one open (or being written)
                self.wb_comments_layer(ui, &t, rect, origin, view, wi, space, resp.clicked());
                if let Some(pos) = resp.interact_pointer_pos().filter(|_| primary && !space) {
                    self.wb_tool_input(ui, &resp, at, pos);
                }
                if !resp.dragged() {
                    // a Line tool drag (or a pick box) that ended off the board
                    self.sweep.wb.link = None;
                    if !ui.input(|i| i.pointer.primary_down()) {
                        self.sweep.wb.marquee = None;
                    }
                }
                self.wb_pen_cursor(ui, &t, &resp, rect, hover, space || pan.panning);
                // drawn last, so they sit on top of the board and take the
                // clicks over them
                self.wb_panels(ui, rect, origin, wi);
            });
    }

    /// Following someone on the board (live.rs): the view glides to bring
    /// their pointer back to the middle once it nears an edge.
    fn wb_follow(
        &mut self,
        ui: &Ui,
        wid: u64,
        rect: egui::Rect,
        origin: egui::Pos2,
        here: &wb_net::HerePage,
    ) {
        let Some(at) = self.live_follow_at(here) else {
            return;
        };
        let view = self.sweep.wb.view.entry(wid).or_default();
        let tip = view.to_screen(origin, at);
        let gliding = egui::Id::new(("wb_follow_glide", wid));
        let inner = rect.shrink2(rect.size() * 0.25);
        let mut glide = ui.data(|d| d.get_temp(gliding)).unwrap_or(false);
        glide |= !inner.contains(tip);
        if glide {
            let centred = rect.center() - origin - vec2(at[0], at[1]) * view.zoom;
            let step = centred - view.pan;
            if step.length() < 1.0 {
                view.pan = centred;
                glide = false;
            } else {
                view.pan += step * 0.2;
                ui.ctx().request_repaint();
            }
        }
        ui.data_mut(|d| d.insert_temp(gliding, glide));
    }

    /// Cmd+Z and Redo's keys on the open board.
    fn wb_undo_keys(&mut self, ui: &mut Ui, wid: u64) {
        // Cmd+Z takes back my last change on the board, as the Undo
        // button does, and Cmd+Shift+Z (Ctrl+Y too on Windows) puts
        // it back, as Redo does; typing in a note or the board's
        // name, they act on the typing instead.
        // They wait while a button is held: in the middle of dragging
        // a note or a shape Cmd+Z took back the move before the drag
        // ended, and the move could not be undone after
        if self.modal.is_none()
            && !ui.ctx().wants_keyboard_input()
            && !ui.input(|i| i.pointer.any_down())
        {
            let (undo, redo) = ui.input_mut(|i| {
                let redo = crate::os::take_redo(i);
                let undo = !redo && i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z);
                (undo, redo)
            });
            if undo {
                self.wb_undo(wid);
            } else if redo {
                self.wb_redo(wid);
            }
        }
    }

    /// Pan and zoom from this frame's input. Returns the view to draw with
    /// and what the pointer and keys are doing to it.
    fn wb_pan_zoom(
        &mut self,
        ui: &mut Ui,
        wid: u64,
        rect: Rect,
        origin: egui::Pos2,
        resp: &egui::Response,
    ) -> Pan {
        // pan and zoom: Space or middle-button drag and two-finger
        // scroll move the view; pinch, Cmd+scroll and the buttons zoom
        let mut view = self.sweep.wb.view.get(&wid).copied().unwrap_or_default();
        let space = !ui.ctx().wants_keyboard_input() && ui.input(|i| i.key_down(egui::Key::Space));
        // the middle button moves the view from wherever on the board
        // its drag starts, a shape, a note or a handle too (which
        // took the drag: a shape moved instead), but not from a
        // floating bar, a menu or a dialog
        let bars = std::mem::take(&mut self.sweep.wb.bars);
        let middle_down = ui.input(|i| i.pointer.button_down(egui::PointerButton::Middle));
        let middle = middle_down
            && self.modal.is_none()
            && !ui.memory(|m| m.any_popup_open())
            && ui
                .input(|i| i.pointer.press_origin())
                .is_some_and(|o| rect.contains(o) && !bars.iter().any(|b| b.contains(o)));
        let panning = middle || (space && resp.dragged_by(egui::PointerButton::Primary));
        if middle {
            view.pan += ui.input(|i| i.pointer.delta());
        } else if panning {
            let started = resp.drag_started_by(egui::PointerButton::Primary);
            // the first step counts from where the button went down
            let from_press = ui.input(|i| {
                i.pointer
                    .press_origin()
                    .zip(i.pointer.interact_pos())
                    .map(|(o, p)| p - o)
            });
            view.pan += match from_press {
                Some(d) if started => d,
                _ => resp.drag_delta(),
            };
        }
        // over a comment's card the wheel is the card's
        let over_card = ui
            .input(|i| i.pointer.hover_pos())
            .is_some_and(|q| self.sweep.wb.talk.card.is_some_and(|c| c.contains(q)));
        if ui.rect_contains_pointer(rect) && !over_card {
            let (zoom, scroll, at) =
                ui.input(|i| (i.zoom_delta(), i.smooth_scroll_delta, i.pointer.hover_pos()));
            if zoom != 1.0 {
                if let Some(at) = at {
                    view.zoom_at(origin, at, zoom);
                }
            } else if scroll != egui::Vec2::ZERO {
                view.pan += scroll;
            }
        }
        if (space || middle) && ui.rect_contains_pointer(rect) {
            ui.ctx().set_cursor_icon(if panning {
                egui::CursorIcon::Grabbing
            } else {
                egui::CursorIcon::Grab
            });
        }
        self.set_wb_view(wid, view);
        Pan {
            view,
            space,
            middle_down,
            panning,
        }
    }

    /// A note being dragged follows the pointer from where it was taken,
    /// lining up with the notes in view as it nears them. Returns the lines
    /// it lines up on.
    fn wb_note_drag_step(&mut self, ui: &mut Ui, at: OnScreen) -> Vec<NoteGuide> {
        let OnScreen {
            wid,
            wi,
            rect,
            origin,
            view,
        } = at;
        let z = view.zoom;
        let wb = &mut self.data.extra.whiteboards[wi];
        let mut guides = vec![];
        if let Some((_, nid, start)) = self.sweep.wb.note_drag.filter(|d| d.0 == wid) {
            let ni = wb.notes.iter().position(|n| n.id == nid);
            let moved = ui.input(|i| {
                i.pointer
                    .press_origin()
                    .zip(i.pointer.interact_pos())
                    .filter(|_| i.pointer.primary_down())
                    .map(|(o, q)| (q - o) / z)
            });
            match (ni, moved) {
                (Some(ni), Some(d)) => {
                    let in_view: Vec<([f32; 2], [f32; 2])> = wb
                        .notes
                        .iter()
                        .filter(|n| n.id != nid)
                        .map(|n| (n.pos, n.wh()))
                        .chain(wb.shapes.iter().map(|s| (s.pos, s.size)))
                        .filter(|(pos, wh)| {
                            Rect::from_min_size(
                                view.to_screen(origin, *pos),
                                vec2(wh[0], wh[1]) * z,
                            )
                            .intersects(rect)
                        })
                        .collect();
                    let (at, lines) = snap_note(
                        [start[0] + d.x, start[1] + d.y],
                        wb.notes[ni].wh(),
                        &in_view,
                        SNAP_REACH / z,
                    );
                    if wb.notes[ni].pos != at {
                        wb.notes[ni].pos = at;
                        self.dirty = true;
                    }
                    guides = lines;
                }
                _ => {
                    // let go; a drag that left it where it was is
                    // nothing to undo
                    self.sweep.wb.note_drag = None;
                    let back = ni.is_some_and(|ni| wb.notes[ni].pos == start);
                    if back
                        && matches!(self.sweep.wb.undo.last(),
                                    Some((w, WbUndo::NoteMoved(id, _))) if *w == wid && *id == nid)
                    {
                        self.sweep.wb.undo.pop();
                    }
                }
            }
        }
        guides
    }

    /// The sticky notes: their paper and text, and the strip, colour dot,
    /// x and corner that move, recolour, delete and resize them.
    fn wb_notes_layer(
        &mut self,
        ui: &mut Ui,
        t: &Theme,
        at: OnScreen,
        space: bool,
        middle_down: bool,
    ) {
        let OnScreen {
            wid,
            wi,
            rect,
            origin,
            view,
        } = at;
        let z = view.zoom;
        let p = ui.painter_at(rect);
        let wb = &mut self.data.extra.whiteboards[wi];
        let mut move_from = None;
        let mut size_from = None;
        let mut size_note = None;
        let mut drop_note = None;
        let mut recolor = None;
        let mut type_in = None;
        let hover = ui.input(|i| i.pointer.hover_pos());
        for (i, n) in wb.notes.iter_mut().enumerate() {
            // every widget of a note takes its id from the note, so
            // notes skipped off screen don't hand their ids (and the
            // typing focus) to another note
            let key = if n.id != 0 {
                n.id
            } else {
                (1 << 63) | i as u64
            };
            let wh = n.wh();
            let r = Rect::from_min_size(view.to_screen(origin, n.pos), vec2(wh[0], wh[1]) * z);
            // notes off the visible part of the board are not drawn
            if !r.intersects(rect) {
                continue;
            }
            p.rect_filled(
                r.translate(vec2(2.0, 3.0) * z),
                4.0 * z,
                Color32::from_black_alpha(25),
            );
            p.rect_filled(r, 4.0 * z, note_fill(&t, n.color));
            let inner =
                Rect::from_min_max(r.min + vec2(8.0, NOTE_GRIP) * z, r.max - vec2(8.0, 8.0) * z);
            let text_id = egui::Id::new(("wb_note_text", wid, key));
            let typable = z >= TYPABLE_ZOOM;
            // a click anywhere on the note is for typing in it (with
            // the sticky note tool it made another note on top); a
            // drag from its margins still draws or erases
            let body = ui.interact(
                r.intersect(rect),
                ui.id().with(("note_body", wid, key)),
                Sense::click(),
            );
            crate::widgets::no_pointer(&body);
            if body.clicked() && typable && !space {
                type_in = Some((text_id, n.text.chars().count()));
            }
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt(("wb_note", wid, key))
                    .max_rect(inner),
            );
            child.set_clip_rect(inner.intersect(rect));
            if typable {
                let note = child.add(
                    egui::TextEdit::multiline(&mut n.text)
                        .id(text_id)
                        .frame(false)
                        .font(FontId::proportional(13.0 * z))
                        .desired_width((wh[0] - 16.0) * z)
                        .desired_rows((((wh[1] - 26.0) / 18.0) as usize).max(1))
                        // with Space or the middle button down a
                        // drag over the text moves the board
                        .interactive(!space && !middle_down),
                );
                name_field(&note, "Note text");
                if note.changed() {
                    self.dirty = true;
                }
            }
            if !typable {
                // too small to type in: the text is only drawn
                p.with_clip_rect(inner.intersect(rect)).text(
                    inner.left_top(),
                    Align2::LEFT_TOP,
                    &n.text,
                    FontId::proportional(13.0 * z),
                    t.text,
                );
            }
            // a note moves taken by its top strip, whatever the
            // tool, or with the move tool anywhere on it. A click
            // there is for typing; once typing, the move tool too
            // moves it by the strip only, so the text can be
            // clicked into and selected
            let editing = typable && ui.memory(|m| m.has_focus(text_id));
            let grip = Rect::from_min_size(r.min, vec2(r.width(), NOTE_GRIP * z));
            if !space {
                let area = if self.sweep.wb.tool == WbTool::Select && !editing {
                    r
                } else {
                    grip
                };
                let h = ui.interact(
                    area.intersect(rect),
                    ui.id().with(("note", wid, key)),
                    Sense::click_and_drag(),
                );
                crate::widgets::no_pointer(&h);
                if h.drag_started_by(egui::PointerButton::Primary) {
                    move_from = Some((n.id, n.pos));
                }
                if h.clicked() && typable {
                    type_in = Some((text_id, n.text.chars().count()));
                }
                let moving = self
                    .sweep
                    .wb
                    .note_drag
                    .is_some_and(|d| d.0 == wid && d.1 == n.id);
                if h.dragged() || moving {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                } else if h.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                }
            }
            // dots on the strip show where to take it, while the
            // pointer is on the note or it is being typed in
            let pointed = hover.is_some_and(|q| r.contains(q) && rect.contains(q));
            if typable && (pointed || editing) {
                let k = z.min(1.5);
                for dx in [-5.0, 0.0, 5.0] {
                    for dy in [-2.0, 2.0] {
                        p.circle_filled(
                            grip.center() + vec2(dx, dy) * k,
                            1.2 * k,
                            Color32::from_black_alpha(80),
                        );
                    }
                }
            }
            // a colour dot along the note's top edge recolours it
            let dot = Rect::from_center_size(r.left_top() + vec2(12.0, 10.0) * z, vec2(14.0, 14.0));
            if rect.contains_rect(dot) {
                let dr = ui.interact(dot, ui.id().with(("note_color", wid, key)), Sense::click());
                name_it(&dr, &format!("Note colour {}", i + 1));
                if dr.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                p.circle_filled(dot.center(), 5.0, rgb(n.color));
                hover_ring(ui, &dr, dot.shrink(1.0), 6.0);
                p.circle_stroke(
                    dot.center(),
                    5.0,
                    Stroke::new(1.0_f32, Color32::from_black_alpha(60)),
                );
                popup(
                    ui,
                    &dr,
                    ui.id().with(("note_color_pop", wid, key)),
                    150.0,
                    |ui| {
                        ui.horizontal_wrapped(|ui| {
                            for c in WB_COLORS
                                .iter()
                                .skip(1)
                                .chain(STATUS_PALETTE.iter().skip(5).step_by(2))
                            {
                                let (cr, cresp) =
                                    ui.allocate_exact_size(vec2(20.0, 20.0), Sense::click());
                                name_it(
                                    &cresp,
                                    &format!(
                                        "Pick note colour {:02x}{:02x}{:02x}",
                                        c[0], c[1], c[2]
                                    ),
                                );
                                ui.painter().circle_filled(cr.center(), 8.0, rgb(*c));
                                hover_ring(ui, &cresp, cr.shrink(1.0), 9.0);
                                if *c == n.color {
                                    ui.painter().circle_stroke(
                                        cr.center(),
                                        10.0,
                                        Stroke::new(1.5_f32, t.text),
                                    );
                                }
                                if cresp.clicked() {
                                    recolor = Some((i, *c));
                                    close_popup(ui);
                                }
                            }
                        });
                    },
                );
            }
            // a small x on the corner deletes just this note
            let xr = Rect::from_center_size(r.right_top() + vec2(-9.0, 9.0) * z, vec2(16.0, 16.0));
            if rect.contains_rect(xr) {
                let x = ui.interact(xr, ui.id().with(("note_x", wid, key)), Sense::click());
                hover_bg(ui, &x, xr, 4.0);
                p.text(
                    xr.center(),
                    Align2::CENTER_CENTER,
                    "\u{00D7}",
                    FontId::proportional(9.0),
                    if x.hovered() { t.text } else { t.text3 },
                );
                if x.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                let x = x.on_hover_text(tr("Delete note"));
                name_it(&x, &format!("Delete note {}", i));
                if x.clicked() {
                    drop_note = Some(i);
                }
            }
            // the bottom right corner resizes it, whatever the tool
            let gr = Rect::from_min_max(r.right_bottom() - vec2(16.0, 16.0), r.right_bottom());
            if typable && !space && rect.contains_rect(gr) {
                let g = ui.interact(gr, ui.id().with(("note_size", wid, key)), Sense::drag());
                name_it(&g, &format!("Resize note {}", i));
                let on = g.hovered() || g.dragged();
                if on {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeNwSe);
                }
                if on || pointed || editing {
                    let k = gr.right_bottom() - vec2(4.0, 4.0);
                    for d in [5.0, 9.0] {
                        p.line_segment(
                            [k - vec2(d, 0.0), k - vec2(0.0, d)],
                            Stroke::new(
                                1.2_f32,
                                Color32::from_black_alpha(if on { 150 } else { 80 }),
                            ),
                        );
                    }
                }
                // the size follows the pointer from where the drag
                // began, so the corner stays under it (adding up each
                // step's move left it behind once the note was at its
                // smallest or largest)
                if g.drag_started_by(egui::PointerButton::Primary) {
                    size_from = Some((n.id, n.size));
                    ui.data_mut(|d| d.insert_temp(g.id, wh));
                }
                if g.dragged_by(egui::PointerButton::Primary) {
                    let start: [f32; 2] = ui.data(|d| d.get_temp(g.id)).unwrap_or(wh);
                    let moved = ui.input(|i| {
                        i.pointer
                            .press_origin()
                            .zip(i.pointer.interact_pos())
                            .map_or(egui::Vec2::ZERO, |(o, q)| (q - o) / z)
                    });
                    size_note = Some((i, [start[0] + moved.x, start[1] + moved.y]));
                }
            }
        }
        if let Some((id, was)) = size_from {
            self.sweep.wb.did(wid, WbUndo::NoteResized(id, was));
        }
        if let Some((i, wh)) = size_note {
            let size = [wh[0].clamp(100.0, 800.0), wh[1].clamp(70.0, 800.0)];
            if wb.notes[i].size != size {
                wb.notes[i].size = size;
                self.dirty = true;
            }
        }
        if let Some((i, c)) = recolor {
            let n = &mut wb.notes[i];
            if n.color != c {
                self.sweep.wb.did(wid, WbUndo::NoteColour(n.id, n.color));
                n.color = c;
                self.dirty = true;
            }
        }
        if let Some(i) = drop_note {
            // Undo brings it back
            let n = wb.notes.remove(i);
            self.sweep.wb.did(wid, WbUndo::NoteGone(i, n));
            self.dirty = true;
        }
        if let Some((id, at)) = move_from {
            self.sweep.wb.did(wid, WbUndo::NoteMoved(id, at));
            self.sweep.wb.note_drag = Some((wid, id, at));
            ui.ctx().request_repaint();
        }
        if let Some((id, len)) = type_in {
            // the caret goes after the text, ready to add to it
            ui.memory_mut(|m| m.request_focus(id));
            let mut st = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
            st.cursor.set_char_range(Some(egui::text::CCursorRange::one(
                egui::text::CCursor::new(len),
            )));
            st.store(ui.ctx(), id);
        }
    }

    /// What the chosen tool does with a press, drag or click at `pos`.
    fn wb_tool_input(&mut self, ui: &mut Ui, resp: &egui::Response, at: OnScreen, pos: egui::Pos2) {
        let OnScreen {
            wid,
            wi,
            origin,
            view,
            ..
        } = at;
        let z = view.zoom;
        let b = view.to_board(origin, pos);
        let local = vec2(b[0], b[1]);
        match self.sweep.wb.tool {
            WbTool::Pen => {
                if resp.drag_started() {
                    // the line starts where the button went down
                    let start = ui
                        .input(|i| i.pointer.press_origin())
                        .map(|o| view.to_board(origin, o));
                    let mut points: Vec<[f32; 2]> = start.into_iter().collect();
                    points.push([local.x, local.y]);
                    // a real id from the first point on: a merge
                    // while the button is still down must see a
                    // board whose every item has one (see
                    // wb_sync::is_id_array)
                    let id = self.data.new_id();
                    self.data.extra.whiteboards[wi].strokes.push(WbStroke {
                        id,
                        color: self.sweep.wb.color,
                        width: self.sweep.wb.width,
                        points,
                    });
                    self.sweep.wb.drawing = Some((wid, id));
                    self.sweep.wb.did(wid, WbUndo::Stroke(id));
                    self.dirty = true;
                } else if resp.dragged() {
                    // the stroke being drawn, wherever a merge put
                    // it (a teammate's strokes can come after it)
                    let drawing = self.sweep.wb.drawing.filter(|d| d.0 == wid);
                    if let Some(s) = drawing.and_then(|(_, sid)| {
                        self.data.extra.whiteboards[wi]
                            .strokes
                            .iter_mut()
                            .find(|s| s.id == sid)
                    }) {
                        // a point only where the pen moved (half a pixel or
                        // more): a held drag asks on every frame
                        let far = s
                            .points
                            .last()
                            .is_none_or(|q| (vec2(q[0], q[1]) - local).length() * z >= 0.5);
                        if far {
                            s.points.push([local.x, local.y]);
                        }
                    }
                }
                if resp.drag_stopped() {
                    self.sweep.wb.drawing = None;
                    self.dirty = true;
                }
            }
            WbTool::Sticky => {
                if resp.clicked() {
                    let id = self.data.new_id();
                    self.data.extra.whiteboards[wi].notes.push(Sticky {
                        id,
                        pos: [local.x - 80.0, local.y - 60.0],
                        text: String::new(),
                        color: super::wb_panels::sticky_color(self.sweep.wb.color),
                        ..Default::default()
                    });
                    self.sweep.wb.did(wid, WbUndo::Note(id));
                    self.dirty = true;
                    // it takes the typing, as a shape put down
                    // does (what was typed right after went nowhere)
                    if z >= TYPABLE_ZOOM {
                        let text = egui::Id::new(("wb_note_text", wid, id));
                        ui.memory_mut(|m| m.request_focus(text));
                    }
                }
            }
            WbTool::Eraser => {
                // the eraser takes away whole strokes it touches
                // anywhere along them, all the way the pointer
                // went since the last frame (it only looked near
                // their points, where the pointer was: a line
                // drawn fast, or a fast swipe, slipped through)
                if resp.dragged() || resp.clicked() {
                    let from = if resp.drag_started() {
                        ui.input(|i| i.pointer.press_origin())
                            .map(|o| view.to_board(origin, o))
                    } else if resp.dragged() {
                        let d = ui.input(|i| i.pointer.delta());
                        Some(view.to_board(origin, pos - d))
                    } else {
                        None
                    }
                    .unwrap_or(b);
                    let hit = |s: &WbStroke| stroke_hit(s, from, b, s.width + 6.0 / z);
                    let wb = &mut self.data.extra.whiteboards[wi];
                    while let Some(i) = wb.strokes.iter().position(hit) {
                        let s = wb.strokes.remove(i);
                        self.sweep.wb.did(wid, WbUndo::StrokeGone(i, s));
                        self.dirty = true;
                    }
                }
            }
            WbTool::Select => {
                if resp.double_clicked() {
                    self.wb_double_click_board(wid, wi, origin, view, pos);
                } else if resp.clicked() {
                    let shift = ui.input(|i| i.modifiers.shift);
                    self.wb_click_board(wid, wi, origin, view, pos, shift);
                }
                // a drag over the empty board picks what it covers
                if resp.drag_started_by(egui::PointerButton::Primary) {
                    let from = ui
                        .input(|i| i.pointer.press_origin())
                        .map_or(b, |o| view.to_board(origin, o));
                    self.sweep.wb.marquee = Some((wid, from));
                }
                if resp.drag_stopped() {
                    self.wb_marquee_pick(wid, wi, b, ui.input(|i| i.modifiers.shift));
                }
            }
            WbTool::Shape => {
                if resp.clicked() {
                    self.wb_place_shape(wid, wi, b);
                }
            }
            WbTool::Text => {
                if resp.clicked() {
                    self.wb_place_text(wid, wi, b);
                }
            }
            WbTool::Comment => {
                if resp.clicked() {
                    self.wb_comment_click(wid, b);
                }
            }
            WbTool::Line => {
                let press = ui
                    .input(|i| i.pointer.press_origin())
                    .map(|o| view.to_board(origin, o));
                self.wb_link_drag(&resp, wid, wi, b, press);
            }
        }
    }

    /// The pen's pointer is a pencil on the board (on a note's text it stays
    /// the I-beam, on its top strip the hand).
    fn wb_pen_cursor(
        &self,
        ui: &mut Ui,
        t: &Theme,
        resp: &egui::Response,
        rect: Rect,
        hover: Option<egui::Pos2>,
        panning: bool,
    ) {
        let drawing = resp.dragged_by(egui::PointerButton::Primary);
        // over a comment's pin or card the pointer is not drawing
        let talk = &self.sweep.wb.talk;
        let on_talk = hover.is_some_and(|q| {
            talk.pins.iter().any(|r| r.contains(q)) || talk.card.is_some_and(|c| c.contains(q))
        });
        if on_talk && !drawing {
            return;
        }
        if self.sweep.wb.tool == WbTool::Pen && !panning && (resp.hovered() || drawing) {
            if let Some(at) = hover.filter(|q| rect.contains(*q)) {
                ui.ctx().set_cursor_icon(egui::CursorIcon::None);
                let top = egui::LayerId::new(egui::Order::Tooltip, ui.id().with("wb_pencil"));
                paint_pencil(
                    &ui.ctx().layer_painter(top),
                    at,
                    ink(t, self.sweep.wb.color),
                );
            }
        }
    }

    /// Keeps a board's view, forgetting it when it is the starting one.
    pub(crate) fn set_wb_view(&mut self, wid: u64, view: WbView) {
        if view == WbView::default() {
            self.sweep.wb.view.remove(&wid);
        } else {
            self.sweep.wb.view.insert(wid, view);
        }
    }

    /// Takes back my last step on a board: a stroke, note, shape or line
    /// added, deleted, moved, resized or restyled, or an erasing. Redo can
    /// put it back.
    pub(crate) fn wb_undo(&mut self, wid: u64) {
        let Some(k) = self.sweep.wb.undo.iter().rposition(|u| u.0 == wid) else {
            return;
        };
        let (_, op) = self.sweep.wb.undo.remove(k);
        if let Some(back) = self.wb_apply(wid, op) {
            self.sweep.wb.redo.push((wid, back));
        }
    }

    /// Puts back the last step Undo took back on a board; Undo can take it
    /// back again.
    pub(crate) fn wb_redo(&mut self, wid: u64) {
        let Some(k) = self.sweep.wb.redo.iter().rposition(|u| u.0 == wid) else {
            return;
        };
        let (_, op) = self.sweep.wb.redo.remove(k);
        if let Some(back) = self.wb_apply(wid, op) {
            self.sweep.wb.undo.push((wid, back));
        }
    }

    /// Turns a board back by one step and gives the step that turns it
    /// forward again (Undo and Redo are each other's opposite), or None
    /// when nothing changed.
    fn wb_apply(&mut self, wid: u64, op: WbUndo) -> Option<WbUndo> {
        if let WbUndo::Many(ops) = op {
            // the opposite steps in the opposite order
            let backs: Vec<WbUndo> = ops
                .into_iter()
                .rev()
                .filter_map(|op| self.wb_apply(wid, op))
                .collect();
            return (!backs.is_empty()).then_some(WbUndo::Many(backs));
        }
        let wb = self
            .data
            .extra
            .whiteboards
            .iter_mut()
            .find(|w| w.id == wid)?;
        // by id: a stroke or note a teammate took away meanwhile is left
        // alone (nothing happens), and theirs are never touched
        let back = match op {
            WbUndo::Stroke(id) => {
                let i = wb.strokes.iter().position(|s| s.id == id)?;
                Some(WbUndo::StrokeGone(i, wb.strokes.remove(i)))
            }
            WbUndo::Note(id) => {
                let i = wb.notes.iter().position(|n| n.id == id)?;
                Some(WbUndo::NoteGone(i, wb.notes.remove(i)))
            }
            WbUndo::NoteGone(i, n) => {
                if wb.notes.iter().any(|x| x.id == n.id) {
                    return None;
                }
                let id = n.id;
                wb.notes.insert(i.min(wb.notes.len()), n);
                Some(WbUndo::Note(id))
            }
            WbUndo::StrokeGone(i, s) => {
                if wb.strokes.iter().any(|x| x.id == s.id) {
                    return None;
                }
                let id = s.id;
                wb.strokes.insert(i.min(wb.strokes.len()), s);
                Some(WbUndo::Stroke(id))
            }
            WbUndo::NoteMoved(id, at) => {
                let n = wb.notes.iter_mut().find(|n| n.id == id)?;
                Some(WbUndo::NoteMoved(id, std::mem::replace(&mut n.pos, at)))
            }
            WbUndo::NoteColour(id, c) => {
                let n = wb.notes.iter_mut().find(|n| n.id == id)?;
                Some(WbUndo::NoteColour(id, std::mem::replace(&mut n.color, c)))
            }
            op => super::wb_shapes::undo_shapes(wb, op),
        };
        if back.is_some() {
            self.dirty = true;
        }
        back
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_eraser_hits_a_stroke_along_its_segments() {
        let s = WbStroke {
            id: 1,
            color: [0, 0, 0],
            width: 2.0,
            points: vec![[0.0, 0.0], [100.0, 0.0]],
        };
        // a click between the two points, and one too far off
        assert!(stroke_hit(&s, [50.0, 3.0], [50.0, 3.0], 4.0));
        assert!(!stroke_hit(&s, [50.0, 5.0], [50.0, 5.0], 4.0));
        // a swipe across it whose ends are both far from it
        assert!(stroke_hit(&s, [50.0, -40.0], [60.0, 40.0], 4.0));
        // one alongside it, out of reach, and one that stops short
        assert!(!stroke_hit(&s, [0.0, 10.0], [100.0, 10.0], 4.0));
        assert!(!stroke_hit(&s, [50.0, -40.0], [50.0, -10.0], 4.0));
        // past its end
        assert!(stroke_hit(&s, [102.0, 0.0], [102.0, 0.0], 4.0));
        assert!(!stroke_hit(&s, [110.0, 0.0], [110.0, 0.0], 4.0));
        // a dot (one point)
        let dot = WbStroke {
            points: vec![[10.0, 10.0]],
            ..s.clone()
        };
        assert!(stroke_hit(&dot, [0.0, 10.0], [20.0, 10.0], 4.0));
        assert!(!stroke_hit(&dot, [0.0, 20.0], [20.0, 20.0], 4.0));
    }

    #[test]
    fn a_dragged_note_lines_up_with_a_note_near_it() {
        let a = ([0.0, 0.0], Sticky::SIZE);
        let sz = Sticky::SIZE;
        // 4 under the other's middle line: it takes the line, on both axes
        let (at, lines) = snap_note([300.0, 4.0], sz, &[a], 6.0);
        assert_eq!(at, [300.0, 0.0]);
        assert_eq!(
            lines,
            vec![NoteGuide {
                axis: 1,
                at: 60.0,
                from: 0.0,
                to: 460.0
            }],
            "one level line through both middles, from one note's far side to the other's"
        );
        // under it, 5 off its middle: an upright line
        let (at, lines) = snap_note([5.0, 300.0], sz, &[a], 6.0);
        assert_eq!(at, [0.0, 300.0]);
        assert_eq!(lines.len(), 1);
        assert_eq!((lines[0].axis, lines[0].at), (0, 80.0));
        // just right of it, 3 apart: the edges meet
        let (at, lines) = snap_note([163.0, 200.0], sz, &[a], 6.0);
        assert_eq!(at, [160.0, 200.0]);
        assert_eq!((lines[0].axis, lines[0].at), (0, 160.0));
        // too far off: it stays where it is put, with no lines
        let (at, lines) = snap_note([310.0, 9.0], sz, &[a], 6.0);
        assert_eq!(at, [310.0, 9.0]);
        assert!(lines.is_empty());
        // the nearer of two wins
        let (at, _) = snap_note([300.0, 4.0], sz, &[a, ([600.0, 2.0], sz)], 6.0);
        assert_eq!(at, [300.0, 2.0]);
        // a note made bigger lines up by its own middle and edges
        let big = ([0.0, 0.0], [320.0, 200.0]);
        let (at, lines) = snap_note([400.0, 43.0], sz, &[big], 6.0);
        assert_eq!(at, [400.0, 40.0], "middles in line: 100 = 40 + 120 / 2");
        assert_eq!((lines[0].axis, lines[0].at, lines[0].to), (1, 100.0, 560.0));
        let (at, _) = snap_note([323.0, 300.0], sz, &[big], 6.0);
        assert_eq!(at[0], 320.0, "touching its right edge");
    }
}
