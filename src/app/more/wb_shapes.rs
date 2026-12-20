// Shapes and lines on a whiteboard: drawing them, picking one with the
// Select tool (its corners resize it, the + on each side adds a shape tied
// to it, the bar above it recolours, fills, restyles or deletes it), the
// Shape and Line tools, and undoing all of it.
//
// Before, a template laid out sticky notes standing in for the boxes of its
// picture; now it lays out the picture itself, and people grow it from there.

use super::wb_erd::{self, row_mid_y, TABLE_W};
use super::wb_panels::{bar_sep, card};
use super::whiteboard::{snap_note, Fields, NoteGuide, WbUndo, WbView, WB_COLORS};
use super::*;
use crate::app::icons::paint_plus;
use egui::{Pos2, Response};

/// The shapes the Shape tool puts down: (kind, name, size on the board).
pub(crate) const SHAPE_KINDS: [(ShapeKind, &str, [f32; 2]); 6] = [
    (ShapeKind::Rect, "Rectangle", [160.0, 80.0]),
    (ShapeKind::Pill, "Rounded rectangle", [160.0, 64.0]),
    (ShapeKind::Diamond, "Diamond", [150.0, 110.0]),
    (ShapeKind::Ellipse, "Circle", [120.0, 120.0]),
    (ShapeKind::Text, "Text", [160.0, 40.0]),
    // as tall as its name band and one column (`wb_erd::table_height`)
    (ShapeKind::Table, "Database table", [TABLE_W, 64.0]),
];

/// How near, on screen, a dragged shape has to come to lining up with
/// another before it snaps there (as notes do).
const SNAP_REACH: f32 = 6.0;

/// Space between a shape and one its + adds; the templates are laid out
/// with it, so what the + adds lines up with what was there.
pub(crate) const GAP: f32 = 60.0;

/// The smallest a shape is resized to.
const MIN_SIZE: [f32; 2] = [40.0, 24.0];

/// What the Select tool has picked on a board.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WbSel {
    Shape(u64),
    Line(u64),
}

/// How the Line tool draws.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WbLineStyle {
    pub elbow: bool,
    pub dashed: bool,
    pub arrow: bool,
    /// The ends last picked on a line (`wb_erd::ENDS` keys); empty keeps
    /// the arrow toggle's end.
    pub start: &'static str,
    pub end: &'static str,
}

impl Default for WbLineStyle {
    fn default() -> Self {
        WbLineStyle {
            elbow: false,
            dashed: false,
            arrow: true,
            start: "",
            end: "",
        }
    }
}

/// A line being dragged out with the Line tool: from a shape (or 0), the
/// table row it started on (or 0) and the board point the press was at.
#[derive(Clone, Copy, Debug)]
pub struct WbLink {
    pub wid: u64,
    pub from: u64,
    pub from_row: u32,
    pub a: [f32; 2],
}

fn bpos(p: [f32; 2]) -> Pos2 {
    pos2(p[0], p[1])
}

/// A shape's place on the board.
pub(crate) fn shape_rect(s: &WbShape) -> Rect {
    Rect::from_min_size(bpos(s.pos), vec2(s.size[0], s.size[1]))
}

/// The points a line goes through on the board, from its `a` end to its
/// `b` end. A tied end meets its shape at the middle of the side facing the
/// other end (top, right, bottom or left, which every kind of shape has on
/// its outline); an elbow line turns at right angles between them. An end
/// tied to a table's column row meets the table's left or right side at
/// that row, so a line shows which column refers to which.
pub(crate) fn line_path(l: &WbLine, shapes: &[WbShape]) -> Vec<Pos2> {
    line_path_by(l, |id| shapes.iter().find(|s| s.id == id))
}

/// Where each shape of a board is in its list, by id (the first of any
/// with the same id, as a search from the start finds): for finding the
/// shapes every line is tied to without searching the list for each.
pub(crate) fn shape_index(shapes: &[WbShape]) -> HashMap<u64, usize> {
    let mut ix = HashMap::with_capacity(shapes.len());
    for (i, s) in shapes.iter().enumerate() {
        ix.entry(s.id).or_insert(i);
    }
    ix
}

/// `line_path` with the shapes found through `shape_index`.
pub(crate) fn line_path_in(l: &WbLine, shapes: &[WbShape], ix: &HashMap<u64, usize>) -> Vec<Pos2> {
    line_path_by(l, |id| ix.get(&id).and_then(|&i| shapes.get(i)))
}

/// `line_path`, the shape with an id found by `shape`.
fn line_path_by<'a>(l: &WbLine, shape: impl Fn(u64) -> Option<&'a WbShape>) -> Vec<Pos2> {
    let find = |id: u64| (id != 0).then(|| shape(id))?;
    let (sa, sb) = (find(l.from), find(l.to));
    let (ra, rb) = (sa.map(shape_rect), sb.map(shape_rect));
    // the row's height on a table, when the end is tied to one of its rows
    let ya = sa.and_then(|s| row_mid_y(s, l.from_row));
    let yb = sb.and_then(|s| row_mid_y(s, l.to_row));
    let a0 = ra.map_or(bpos(l.a), |r| {
        pos2(r.center().x, ya.unwrap_or(r.center().y))
    });
    let b0 = rb.map_or(bpos(l.b), |r| {
        pos2(r.center().x, yb.unwrap_or(r.center().y))
    });
    let d = b0 - a0;
    // up and down when one shape is wholly above the other (an org chart's
    // boxes, however far apart sideways), across when they sit side by
    // side; else the side the way from one middle to the other leaves
    // through (a loose end toward a wide box meets its left or right)
    let gap = |lo: fn(&Rect) -> f32, hi: fn(&Rect) -> f32| match (ra, rb) {
        (Some(x), Some(y)) => Some(lo(&y) >= hi(&x) || lo(&x) >= hi(&y)),
        _ => None,
    };
    let above = gap(|r| r.top(), |r| r.bottom());
    let beside = gap(|r| r.left(), |r| r.right());
    let rows = ya.is_some() || yb.is_some();
    if rows && beside == Some(false) {
        // tables one above the other, joined at rows: out of both right
        // sides and round, not through either table
        let (ra, rb) = (ra.unwrap(), rb.unwrap());
        let out = ra.right().max(rb.right()) + 30.0;
        let a = pos2(ra.right(), a0.y);
        let b = pos2(rb.right(), b0.y);
        return vec![a, pos2(out, a.y), pos2(out, b.y), b];
    }
    let upright = !rows
        && match (above, beside) {
            (Some(true), _) => true,
            (_, Some(true)) => false,
            _ => {
                let half = ra.or(rb).map_or(vec2(1.0, 1.0), |r| r.size() / 2.0);
                d.y.abs() / half.y.max(1.0) >= d.x.abs() / half.x.max(1.0)
            }
        };
    let (a, b) = if upright {
        let down = d.y >= 0.0;
        let a = ra.map_or(a0, |r| {
            if down {
                r.center_bottom()
            } else {
                r.center_top()
            }
        });
        let b = rb.map_or(b0, |r| {
            if down {
                r.center_top()
            } else {
                r.center_bottom()
            }
        });
        (a, b)
    } else {
        let right = d.x >= 0.0;
        let a = ra.map_or(a0, |r| pos2(if right { r.right() } else { r.left() }, a0.y));
        let b = rb.map_or(b0, |r| pos2(if right { r.left() } else { r.right() }, b0.y));
        (a, b)
    };
    if !l.elbow {
        vec![a, b]
    } else if upright {
        let my = (a.y + b.y) / 2.0;
        vec![a, pos2(a.x, my), pos2(b.x, my), b]
    } else {
        let mx = (a.x + b.x) / 2.0;
        vec![a, pos2(mx, a.y), pos2(mx, b.y), b]
    }
}

/// The topmost shape at board point `at`.
fn shape_at(shapes: &[WbShape], at: Pos2) -> Option<u64> {
    shapes
        .iter()
        .rev()
        .find(|s| shape_rect(s).contains(at))
        .map(|s| s.id)
}

/// How far `q` is from the line through `path`.
fn dist_to_path(path: &[Pos2], q: Pos2) -> f32 {
    path.windows(2)
        .map(|w| {
            let ab = w[1] - w[0];
            let k = if ab.length_sq() > 0.0 {
                ((q - w[0]).dot(ab) / ab.length_sq()).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (w[0] + ab * k - q).length()
        })
        .fold(f32::INFINITY, f32::min)
}

/// Where the + on side `dir` (0 up, 1 right, 2 down, 3 left) of `s` puts a
/// new shape: a gap away, moved along past any shape already there (the
/// next box in an org chart's row).
fn next_spot(shapes: &[WbShape], s: &WbShape, dir: usize) -> Rect {
    let r = shape_rect(s);
    let (w, h) = (r.width(), r.height());
    let (step, along) = match dir {
        0 => (vec2(0.0, -(h + GAP)), vec2(w + GAP, 0.0)),
        1 => (vec2(w + GAP, 0.0), vec2(0.0, h + GAP)),
        2 => (vec2(0.0, h + GAP), vec2(w + GAP, 0.0)),
        _ => (vec2(-(w + GAP), 0.0), vec2(0.0, h + GAP)),
    };
    let mut at = r.translate(step);
    for _ in 0..40 {
        if !shapes
            .iter()
            .any(|o| shape_rect(o).expand(8.0).intersects(at))
        {
            break;
        }
        at = at.translate(along);
    }
    at
}

/// The inside of a shape: a tint of its colour when filled.
fn shape_fill(t: &Theme, s: &WbShape) -> Color32 {
    if s.filled {
        mix(t.bg, ink(t, s.color), 0.28)
    } else {
        t.bg
    }
}

/// Draws a shape's inside and outline in `r` (on screen), lines `w` wide.
pub(crate) fn paint_shape_body(p: &egui::Painter, t: &Theme, s: &WbShape, r: Rect, w: f32) {
    let st = Stroke::new(w, ink(t, s.color));
    let fill = shape_fill(t, s);
    match s.shape_kind() {
        ShapeKind::Table => wb_erd::paint_table_body(p, t, s, r, w),
        ShapeKind::Text => {
            if s.filled {
                p.rect_filled(r, 4.0, fill);
            } else if s.text.is_empty() {
                // an empty label would not show at all
                let pts = [
                    r.left_top(),
                    r.right_top(),
                    r.right_bottom(),
                    r.left_bottom(),
                    r.left_top(),
                ];
                p.extend(egui::Shape::dashed_line(
                    &pts,
                    Stroke::new(1.0_f32, t.text3),
                    4.0,
                    3.0,
                ));
            }
        }
        ShapeKind::Pill => {
            let rad = r.height().min(r.width()) / 2.0;
            p.rect_filled(r, rad, fill);
            p.rect_stroke(r, rad, st, egui::StrokeKind::Middle);
        }
        ShapeKind::Diamond => {
            let pts = vec![
                r.center_top(),
                r.right_center(),
                r.center_bottom(),
                r.left_center(),
            ];
            p.add(egui::Shape::convex_polygon(pts, fill, st));
        }
        ShapeKind::Ellipse => {
            // as many points as it is big (egui's own ellipse showed its corners)
            let (rx, ry) = (r.width() / 2.0, r.height() / 2.0);
            let n = ((rx + ry) * 0.8).clamp(24.0, 240.0) as usize;
            let pts: Vec<Pos2> = (0..n)
                .map(|i| {
                    let a = std::f32::consts::TAU * i as f32 / n as f32;
                    r.center() + vec2(a.cos() * rx, a.sin() * ry)
                })
                .collect();
            p.add(egui::Shape::convex_polygon(pts, fill, st));
        }
        ShapeKind::Rect => {
            let rad = (r.height().min(r.width()) * 0.12).min(10.0);
            p.rect_filled(r, rad, fill);
            p.rect_stroke(r, rad, st, egui::StrokeKind::Middle);
        }
        // the picture itself is drawn under the pen (`wb_paint_images`);
        // here only where it is, for a board's small preview
        ShapeKind::Image => {
            p.rect_filled(r, 2.0, t.hover);
            paint_picture_icon(p, r.center(), t.text3);
        }
    }
}

/// A small picture of a picture (a frame with a hill and a sun): the
/// "Add a picture or PDF" tool, and a board's picture not loaded yet.
pub(crate) fn paint_picture_icon(p: &egui::Painter, c: Pos2, col: Color32) {
    let s = Stroke::new(1.5_f32, col);
    let r = Rect::from_center_size(c, vec2(18.0, 14.0));
    p.rect_stroke(r, 2.0, s, egui::StrokeKind::Middle);
    p.add(egui::Shape::line(
        vec![
            pos2(r.left() + 2.0, r.bottom() - 2.5),
            pos2(r.left() + 7.0, r.center().y),
            pos2(r.left() + 10.5, r.bottom() - 4.5),
            pos2(r.left() + 12.5, r.bottom() - 6.5),
            pos2(r.right() - 2.0, r.bottom() - 2.5),
        ],
        s,
    ));
    p.circle_filled(pos2(r.right() - 4.5, r.top() + 4.0), 1.6, col);
}

/// Draws a line through `pts` (on screen), `w` wide, with its dashes and
/// its ends (an arrow head, a crow's foot); `bg` fills the rings of the
/// "zero" ends.
pub(crate) fn paint_line(
    p: &egui::Painter,
    l: &WbLine,
    pts: &[Pos2],
    w: f32,
    col: Color32,
    bg: Color32,
) {
    if pts.len() < 2 {
        return;
    }
    let st = Stroke::new(w, col);
    let mut pts = pts.to_vec();
    // each end points along the last stretch before it that has any
    // length, and is drawn only when that stretch is longer than it
    let room = (w * 5.0).max(10.0) * 1.6;
    let end_dir = |pts: &[Pos2], rev: bool| {
        let tip = if rev { pts[pts.len() - 1] } else { pts[0] };
        let it: Box<dyn Iterator<Item = &Pos2>> = if rev {
            Box::new(pts.iter().rev().skip(1))
        } else {
            Box::new(pts.iter().skip(1))
        };
        let back = it.copied().find(|q| (tip - *q).length() > 0.5)?;
        ((tip - back).length() > room.min((tip - back).length().max(8.0)) * 0.99
            || (tip - back).length() > room)
            .then(|| (tip, (tip - back).normalized()))
    };
    let ends = [
        (wb_erd::end_key(&l.start), end_dir(&pts, false)),
        (wb_erd::end_key(wb_erd::end_of(l)), end_dir(&pts, true)),
    ];
    for (k, (key, at)) in ends.iter().enumerate() {
        if let (false, Some((tip, d))) = (key.is_empty(), at) {
            let stop = wb_erd::paint_end(p, key, *tip, *d, w, col, bg);
            let n = pts.len();
            if k == 0 {
                pts[0] = stop;
            } else {
                pts[n - 1] = stop;
            }
        }
    }
    if l.dashed {
        p.extend(egui::Shape::dashed_line(&pts, st, w * 4.0, w * 3.0));
    } else {
        p.add(egui::Shape::line(pts, st));
    }
}

/// A line's words at its middle (on screen), on a patch of the page so the
/// line doesn't cross them.
fn paint_line_text(p: &egui::Painter, t: &Theme, l: &WbLine, pts: &[Pos2], z: f32) -> Rect {
    let mid = wb_erd::path_middle(pts);
    let g = p.layout_no_wrap(l.text.clone(), FontId::proportional(13.0 * z), t.text);
    let r = Rect::from_center_size(mid, g.size() + vec2(10.0, 4.0) * z);
    p.rect_filled(r, 4.0 * z, t.column_bg);
    p.galley(r.center() - g.size() / 2.0, g, t.text);
    r
}

/// Where a shape's text sits inside `r`.
fn text_area(kind: ShapeKind, r: Rect, z: f32) -> Rect {
    match kind {
        ShapeKind::Diamond => Rect::from_center_size(r.center(), r.size() * vec2(0.62, 0.5)),
        ShapeKind::Ellipse => Rect::from_center_size(r.center(), r.size() * 0.72),
        ShapeKind::Pill => r.shrink2(vec2(r.height() * 0.3 + 6.0 * z, 6.0 * z)),
        ShapeKind::Text => r.shrink2(vec2(4.0 * z, 2.0 * z)),
        ShapeKind::Rect | ShapeKind::Table | ShapeKind::Image => r.shrink(10.0 * z),
    }
}

fn shape_font(ctx: &egui::Context, kind: ShapeKind, z: f32) -> FontId {
    if kind == ShapeKind::Text {
        crate::app::bold_font(ctx, 15.0 * z)
    } else {
        FontId::proportional(14.0 * z)
    }
}

fn aligned(
    text: &str,
    font: FontId,
    color: Color32,
    width: f32,
    align: egui::Align,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::simple(text.to_string(), font, color, width.max(1.0));
    job.halign = align;
    job
}

/// How a shape's words line up.
pub(crate) fn shape_align(s: &WbShape) -> egui::Align {
    match s.align.as_str() {
        "left" => egui::Align::LEFT,
        "right" => egui::Align::RIGHT,
        _ => egui::Align::Center,
    }
}

/// Where in `area` a galley lined up `align` is put, across.
fn align_x(area: Rect, align: egui::Align) -> f32 {
    match align {
        egui::Align::Min => area.left(),
        egui::Align::Max => area.right(),
        _ => area.center().x,
    }
}

/// The text alignments on a shape's bar: (saved, name, tip).
pub(super) const ALIGNS: [(&str, &str, &str); 3] = [
    ("left", "Align text left", "Align left"),
    ("", "Align text centre", "Align centre"),
    ("right", "Align text right", "Align right"),
];

/// A small picture of lines of text lined up left (0), centre (1) or
/// right (2).
fn paint_align_icon(p: &egui::Painter, k: usize, c: Pos2, col: Color32) {
    let s = Stroke::new(1.5_f32, col);
    for (i, w) in [14.0, 9.0, 12.0, 7.0].iter().enumerate() {
        let y = c.y - 6.0 + i as f32 * 4.0;
        let (x0, x1) = match k {
            0 => (c.x - 7.0, c.x - 7.0 + w),
            1 => (c.x - w / 2.0, c.x + w / 2.0),
            _ => (c.x + 7.0 - w, c.x + 7.0),
        };
        p.line_segment([pos2(x0, y), pos2(x1, y)], s);
    }
}

/// Puts the typing focus in text box `id` with chars `from`..`to` selected.
fn focus_with(ctx: &egui::Context, id: egui::Id, from: usize, to: usize) {
    ctx.memory_mut(|m| m.request_focus(id));
    let mut st = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
    st.cursor.set_char_range(Some(egui::text::CCursorRange::two(
        egui::text::CCursor::new(from),
        egui::text::CCursor::new(to),
    )));
    st.store(ctx, id);
}

/// A label grows to hold what is typed in it: as wide as its longest line
/// (up to 600), then as tall as its wrapped lines. It never shrinks.
fn fit_label(ctx: &egui::Context, s: &mut WbShape) {
    let font = crate::app::bold_font(ctx, 15.0);
    let g = ctx.fonts(|f| f.layout_no_wrap(s.text.clone(), font.clone(), Color32::WHITE));
    let w = (g.size().x + 14.0).min(600.0);
    if w > s.size[0] {
        s.size[0] = w;
    }
    let g = ctx.fonts(|f| {
        f.layout_job(egui::text::LayoutJob::simple(
            s.text.clone(),
            font,
            Color32::WHITE,
            (s.size[0] - 8.0).max(1.0),
        ))
    });
    let h = g.size().y + 8.0;
    if h > s.size[1] {
        s.size[1] = h;
    }
}

/// A small picture of a shape kind, for the Shape tool's choices.
pub(super) fn paint_kind_icon(p: &egui::Painter, kind: ShapeKind, c: Pos2, col: Color32) {
    let s = Stroke::new(1.5_f32, col);
    match kind {
        ShapeKind::Pill => {
            let r = Rect::from_center_size(c, vec2(18.0, 10.0));
            p.rect_stroke(r, 5.0, s, egui::StrokeKind::Middle);
        }
        ShapeKind::Diamond => {
            let pts = vec![
                c + vec2(0.0, -7.5),
                c + vec2(8.5, 0.0),
                c + vec2(0.0, 7.5),
                c + vec2(-8.5, 0.0),
            ];
            p.add(egui::Shape::closed_line(pts, s));
        }
        ShapeKind::Ellipse => {
            p.circle_stroke(c, 7.0, s);
        }
        ShapeKind::Text => {
            p.line_segment([c + vec2(-6.0, -6.5), c + vec2(6.0, -6.5)], s);
            p.line_segment([c + vec2(0.0, -6.5), c + vec2(0.0, 7.0)], s);
        }
        ShapeKind::Rect => {
            let r = Rect::from_center_size(c, vec2(16.0, 12.0));
            p.rect_stroke(r, 2.0, s, egui::StrokeKind::Middle);
        }
        ShapeKind::Image => paint_picture_icon(p, c, col),
        ShapeKind::Table => {
            let r = Rect::from_center_size(c, vec2(18.0, 14.0));
            p.rect_filled(
                Rect::from_min_size(r.min, vec2(r.width(), 4.5)),
                2.0,
                col.gamma_multiply(0.45),
            );
            p.rect_stroke(r, 2.0, s, egui::StrokeKind::Middle);
            for y in [r.top() + 4.5, r.top() + 9.25] {
                p.hline(r.x_range(), y, Stroke::new(1.0_f32, col));
            }
        }
    }
}

/// The line style toggles: (name, what it does, icon).
pub(super) const STYLE_TOGGLES: [(&str, &str); 3] = [
    ("Elbow line", "Turn at right angles"),
    ("Dashed line", "Dashed"),
    ("Arrow", "Arrow at the end"),
];

pub(super) fn paint_style_icon(p: &egui::Painter, k: usize, c: Pos2, col: Color32) {
    let s = Stroke::new(1.5_f32, col);
    match k {
        0 => {
            let pts = vec![
                c + vec2(-7.0, -6.0),
                c + vec2(0.0, -6.0),
                c + vec2(0.0, 6.0),
                c + vec2(7.0, 6.0),
            ];
            p.add(egui::Shape::line(pts, s));
        }
        1 => {
            for x in [-8.0, -2.0, 4.0] {
                p.line_segment([c + vec2(x, 0.0), c + vec2(x + 3.5, 0.0)], s);
            }
        }
        _ => {
            p.line_segment([c + vec2(-8.0, 0.0), c + vec2(3.0, 0.0)], s);
            p.add(egui::Shape::convex_polygon(
                vec![c + vec2(8.0, 0.0), c + vec2(2.0, -4.0), c + vec2(2.0, 4.0)],
                col,
                Stroke::NONE,
            ));
        }
    }
}

fn paint_fill_icon(p: &egui::Painter, c: Pos2, col: Color32, tint: Color32) {
    let r = Rect::from_center_size(c, vec2(14.0, 14.0));
    p.rect_filled(r, 3.0, tint);
    p.rect_stroke(r, 3.0, Stroke::new(1.5_f32, col), egui::StrokeKind::Middle);
}

/// A square button on the bars here; `on` marks a toggle that is on.
fn small_button(
    ui: &Ui,
    t: &Theme,
    r: Rect,
    id: egui::Id,
    name: &str,
    tip: &str,
    on: bool,
) -> Response {
    let resp = ui.interact(r, id, Sense::click());
    name_it(&resp, name);
    let p = ui.painter();
    if on {
        p.rect_filled(r, 6.0, t.primary.gamma_multiply(0.16));
    } else if resp.hovered() {
        p.rect_filled(r, 6.0, t.hover);
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.on_hover_text(tip)
}

/// Space is held for moving the board (not typed into a text box).
fn space_down(ui: &Ui) -> bool {
    !ui.ctx().wants_keyboard_input() && ui.input(|i| i.key_down(egui::Key::Space))
}

/// What was pressed on the bar over a pick.
enum BarHit {
    Colour([u8; 3]),
    Toggle(usize),
    Delete,
}

/// Width of a colour dot and a button on the bars here.
const DOT: f32 = 26.0;
const SMALL: f32 = 30.0;

impl App {
    /// The lines and shapes of the board at `wi`, drawn under its notes.
    /// With the Select tool a shape is picked by a click, moved by a drag
    /// (with the others picked with it, lining up with the shapes and notes
    /// around it) and typed in after a double click (or Enter). Returns the
    /// lines a dragged shape lines up on.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn wb_shapes_layer(
        &mut self,
        ui: &mut Ui,
        t: &Theme,
        rect: Rect,
        origin: Pos2,
        view: WbView,
        wi: usize,
        space: bool,
        board_hovered: bool,
    ) -> Vec<NoteGuide> {
        let z = view.zoom;
        let wid = self.data.extra.whiteboards[wi].id;
        let p = ui.painter_at(rect);
        let lw = (2.0 * z).max(1.0);
        let selecting = self.sweep.wb.tool == WbTool::Select && !space;
        let picked = self
            .sweep
            .wb
            .sel
            .filter(|s| s.0 == wid && self.sweep.wb.tool == WbTool::Select)
            .map(|s| s.1);
        let group = self
            .sweep
            .wb
            .group
            .clone()
            .filter(|g| g.0 == wid && self.sweep.wb.tool == WbTool::Select);
        let hover = ui
            .input(|i| i.pointer.hover_pos())
            .filter(|_| board_hovered);
        let to_screen = |q: &Pos2| view.to_screen(origin, [q.x, q.y]);
        // each table as tall as its rows (a column typed in or taken out, or
        // a table from an app that let it be resized up and down)
        let mut grew = false;
        for s in self.data.extra.whiteboards[wi].shapes.iter_mut() {
            if s.shape_kind() == ShapeKind::Table {
                let h = wb_erd::table_height(&s.text);
                if s.size[1] != h {
                    s.size[1] = h;
                    grew = true;
                }
            }
        }
        if grew {
            self.dirty = true;
        }
        let line_edit = self.sweep.wb.line_edit.filter(|e| e.0 == wid).map(|e| e.1);
        // what is picked together, to look up for each shape and line
        let group_shapes: HashSet<u64> = group.iter().flat_map(|g| g.1.iter().copied()).collect();
        let group_lines: HashSet<u64> = group.iter().flat_map(|g| g.2.iter().copied()).collect();
        {
            let wb = &self.data.extra.whiteboards[wi];
            let ix = shape_index(&wb.shapes);
            // room round a line's points for its width, ends and light
            let reach = 30.0 * z.max(1.0) + lw * 3.0 + 6.0;
            for l in &wb.lines {
                let pts: Vec<Pos2> = line_path_in(l, &wb.shapes, &ix)
                    .iter()
                    .map(to_screen)
                    .collect();
                // a line wholly out of sight isn't drawn (one with words on
                // it always is: they can reach far past its ends)
                if l.text.is_empty() && !Rect::from_points(&pts).expand(reach).intersects(rect) {
                    continue;
                }
                let near = hover.is_some_and(|h| dist_to_path(&pts, h) < 6.0);
                let grouped = group_lines.contains(&l.id);
                if picked == Some(WbSel::Line(l.id)) || grouped || (selecting && near) {
                    p.add(egui::Shape::line(
                        pts.clone(),
                        Stroke::new(lw + 6.0, t.primary.gamma_multiply(0.22)),
                    ));
                }
                if selecting && near {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                paint_line(&p, l, &pts, lw, ink(t, l.color), t.column_bg);
                if !l.text.is_empty() && line_edit != Some(l.id) {
                    paint_line_text(&p, t, l, &pts, z);
                }
            }
        }
        // the line being dragged out (with the Line tool, or from a picked
        // shape's +), and the shape (or table row) it will be tied to
        if let Some(link) = self.sweep.wb.link.filter(|k| k.wid == wid) {
            if let Some(at) = ui.input(|i| i.pointer.interact_pos()) {
                let wb = &self.data.extra.whiteboards[wi];
                let b = view.to_board(origin, at);
                let to = shape_at(&wb.shapes, bpos(b)).filter(|&s| s != link.from);
                let to_row = to
                    .and_then(|id| wb.shapes.iter().find(|s| s.id == id))
                    .map_or(0, |s| wb_erd::row_at(s, bpos(b)));
                let style = self.sweep.wb.line_style;
                let l = styled_line(
                    0,
                    (link.from, link.from_row),
                    (to.unwrap_or(0), to_row),
                    link.a,
                    b,
                    self.sweep.wb.color,
                    style,
                );
                for (id, row) in [(link.from, link.from_row)]
                    .into_iter()
                    .chain(to.map(|t| (t, to_row)))
                {
                    if let Some(s) = wb.shapes.iter().find(|s| s.id == id) {
                        let r = Rect::from_min_size(
                            view.to_screen(origin, s.pos),
                            vec2(s.size[0], s.size[1]) * z,
                        );
                        let mark = if row > 0 {
                            wb_erd::table_row_rect(s, r, row as usize)
                        } else {
                            r
                        };
                        p.rect_stroke(
                            mark.expand(4.0),
                            4.0,
                            Stroke::new(1.5_f32, t.primary),
                            egui::StrokeKind::Middle,
                        );
                    }
                }
                // back over the shape it started from, letting go draws
                // nothing, so no line shows
                let home = link.from != 0 && shape_at(&wb.shapes, bpos(b)) == Some(link.from);
                if !home {
                    let pts: Vec<Pos2> = line_path(&l, &wb.shapes).iter().map(to_screen).collect();
                    paint_line(&p, &l, &pts, lw, ink(t, l.color), t.column_bg);
                }
            }
        }

        // (a shape a teammate took away meanwhile is not typed in, nor a
        // picture, whose text is only its file's name)
        let mut editing = self.sweep.wb.edit.filter(|e| {
            e.0 == wid
                && self.data.extra.whiteboards[wi]
                    .shapes
                    .iter()
                    .any(|s| s.id == e.1 && s.shape_kind() != ShapeKind::Image)
        });
        let shift = ui.input(|i| i.modifiers.shift);
        let mut grab: Option<Vec<u64>> = None;
        let mut pick = None;
        let mut edit = None;
        let mut edit_row = self.sweep.wb.row;
        let mut row_shift: Option<(u64, u32, i32)> = None;
        let mut drop_empty = None;
        let ctx = ui.ctx().clone();
        let wb = &mut self.data.extra.whiteboards[wi];
        let mut changed = false;
        for (i, s) in wb.shapes.iter_mut().enumerate() {
            let r = Rect::from_min_size(
                view.to_screen(origin, s.pos),
                vec2(s.size[0], s.size[1]) * z,
            );
            if !r.intersects(rect) {
                continue;
            }
            let kind = s.shape_kind();
            // a picture was drawn under the pen already (`wb_paint_images`)
            if kind != ShapeKind::Image {
                paint_shape_body(&p, t, s, r, lw);
            }
            // picked, moved and opened for typing with the Select tool, also
            // while typed in (a shape just put down is): before its text box,
            // which stays on top for clicks on the text
            if selecting {
                let h = ui.interact(
                    r.intersect(rect),
                    ui.id().with(("wb_shape", wid, s.id)),
                    Sense::click_and_drag(),
                );
                let label = if s.text.is_empty() {
                    (i + 1).to_string()
                } else if kind == ShapeKind::Table {
                    wb_erd::table_name(&s.text).to_string()
                } else {
                    s.text.clone()
                };
                if kind == ShapeKind::Image {
                    name_it(&h, &format!("Picture {}", label));
                } else {
                    name_it(&h, &format!("Shape {}", label));
                }
                if h.hovered() && !h.dragged() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Move);
                }
                // only the left button moves it (the middle one moves
                // the board); with the others picked with it, all of them
                let left = egui::PointerButton::Primary;
                let in_group = group.as_ref().filter(|_| group_shapes.contains(&s.id));
                if h.drag_started_by(left) {
                    grab = Some(in_group.map_or(vec![s.id], |g| g.1.clone()));
                }
                if h.clicked() || (h.drag_started_by(left) && in_group.is_none()) {
                    pick = Some(s.id);
                }
                if h.double_clicked() {
                    edit = Some(s.id);
                    edit_row = h
                        .interact_pointer_pos()
                        .map_or(0, |q| wb_erd::row_at(s, bpos(view.to_board(origin, q))))
                        as usize;
                }
            }
            if kind == ShapeKind::Image {
                continue;
            }
            let area = text_area(kind, r, z);
            let font = shape_font(ui.ctx(), kind, z);
            if kind == ShapeKind::Table {
                let typing = editing.as_mut().filter(|e| e.1 == s.id);
                let Some(e) = typing else {
                    wb_erd::paint_table_text(&p, &ctx, t, s, r, z, None);
                    continue;
                };
                // one row typed in at a time, in its place: Enter adds a
                // column under it, Backspace in an empty one takes it out,
                // the arrow keys go up and down
                let mut lines: Vec<String> = s.text.split('\n').map(String::from).collect();
                let row = edit_row.min(lines.len() - 1);
                wb_erd::paint_table_text(&p, &ctx, t, s, r, z, Some(row));
                let rr = wb_erd::table_row_rect(s, r, row);
                let pad = 10.0 * z;
                let lead = if row == 0 { pad } else { pad + 26.0 * z };
                let font = if row == 0 {
                    crate::app::bold_font(&ctx, 14.0 * z)
                } else {
                    FontId::proportional(13.0 * z)
                };
                let fh = ctx.fonts(|f| f.row_height(&font));
                let er = Rect::from_min_max(
                    pos2(rr.left() + lead, rr.center().y - fh / 2.0),
                    pos2(rr.right() - pad, rr.center().y + fh / 2.0),
                );
                let id = egui::Id::new(("wb_table_row", wid, s.id));
                let was_empty = lines[row].is_empty();
                let mut child = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt(("wb_table_edit", wid, s.id))
                        .max_rect(er),
                );
                child.set_clip_rect(r.expand(2.0).intersect(rect));
                let te = child.add(
                    egui::TextEdit::singleline(&mut lines[row])
                        .id(id)
                        .frame(false)
                        .font(font)
                        .text_color(t.text)
                        .margin(egui::Margin::ZERO)
                        .desired_width(er.width()),
                );
                name_field(&te, "Table row");
                let mut text_changed = te.changed();
                if text_changed {
                    wb_erd::type_arrows(&ctx, id, &mut lines[row]);
                }
                let (enter, up, down, back) = ui.input(|i| {
                    (
                        i.key_pressed(egui::Key::Enter),
                        i.key_pressed(egui::Key::ArrowUp),
                        i.key_pressed(egui::Key::ArrowDown),
                        i.key_pressed(egui::Key::Backspace),
                    )
                });
                let mut go = None;
                if te.lost_focus() && enter && row == 0 && lines.len() > 1 {
                    // from the name on to the first column
                    go = Some(1);
                } else if te.lost_focus() && enter {
                    lines.insert(row + 1, String::new());
                    row_shift = Some((s.id, row as u32 + 1, 1));
                    text_changed = true;
                    go = Some(row + 1);
                } else if te.has_focus() && back && was_empty && row >= 1 {
                    lines.remove(row);
                    row_shift = Some((s.id, row as u32, -1));
                    text_changed = true;
                    go = Some(row - 1);
                } else if te.has_focus() && up && row > 0 {
                    go = Some(row - 1);
                } else if te.has_focus() && down && row + 1 < lines.len() {
                    go = Some(row + 1);
                }
                if text_changed {
                    s.text = lines.join("\n");
                    changed = true;
                }
                if let Some(to) = go {
                    edit_row = to;
                    let len = lines[to].chars().count();
                    focus_with(&ctx, id, 0, len);
                } else if e.2 {
                    // what is there selected, so typing replaces it
                    focus_with(&ctx, id, 0, lines[row].chars().count());
                    e.2 = false;
                } else if !te.has_focus() {
                    e.1 = 0;
                }
                continue;
            }
            if let Some(e) = editing.as_mut().filter(|e| e.1 == s.id) {
                // typed in place, in the middle like the text it stands for
                let al = shape_align(s);
                let g = p.layout_job(aligned(
                    if s.text.is_empty() { " " } else { &s.text },
                    font.clone(),
                    t.text,
                    area.width(),
                    al,
                ));
                let er = Rect::from_center_size(area.center(), vec2(area.width(), g.size().y));
                let mut child = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt(("wb_shape_edit", wid, s.id))
                        .max_rect(er),
                );
                child.set_clip_rect(r.expand(2.0).intersect(rect));
                let text_id = egui::Id::new(("wb_shape_text", wid, s.id));
                let te = child.add(
                    egui::TextEdit::multiline(&mut s.text)
                        .id(text_id)
                        .frame(false)
                        .font(font)
                        .text_color(t.text)
                        .horizontal_align(al)
                        .margin(egui::Margin::ZERO)
                        .desired_width(area.width())
                        .desired_rows(1),
                );
                name_field(&te, "Shape text");
                if te.changed() {
                    wb_erd::type_arrows(&ctx, text_id, &mut s.text);
                    if kind == ShapeKind::Text {
                        fit_label(&ctx, s);
                    }
                    changed = true;
                }
                if e.2 {
                    te.request_focus();
                    e.2 = false;
                } else if !te.has_focus() {
                    // a click elsewhere (or Escape) ends the typing; a label
                    // left with no words goes (there is nothing to see)
                    e.1 = 0;
                    if kind == ShapeKind::Text && s.text.trim().is_empty() {
                        drop_empty = Some(s.id);
                    }
                }
            } else if !s.text.is_empty() {
                let al = shape_align(s);
                let g = p.layout_job(aligned(&s.text, font, t.text, area.width(), al));
                let y = (area.center().y - g.size().y / 2.0).max(r.top());
                p.with_clip_rect(r.intersect(rect))
                    .galley(pos2(align_x(area, al), y), g, t.text);
            }
        }
        // the lines tied to rows under a column added or taken out keep
        // their columns
        if let Some((sid, at, delta)) = row_shift {
            for l in wb.lines.iter_mut() {
                for (id, row) in [(l.from, &mut l.from_row), (l.to, &mut l.to_row)] {
                    if id != sid || *row < at {
                        continue;
                    }
                    if delta < 0 && *row == at {
                        // its column is gone: tied to the table as a whole
                        *row = 0;
                    } else {
                        *row = (*row as i32 + delta).max(0) as u32;
                    }
                }
            }
        }
        if let Some(id) = drop_empty {
            wb.shapes.retain(|s| s.id != id);
            wb.lines.retain(|l| l.from != id && l.to != id);
            if matches!(self.sweep.wb.undo.last(),
                        Some((w, WbUndo::Added(s, _))) if *w == wid && s == &vec![id])
            {
                self.sweep.wb.undo.pop();
            }
            if self.sweep.wb.sel == Some((wid, WbSel::Shape(id))) {
                self.sweep.wb.sel = None;
            }
            changed = true;
        }
        if changed {
            self.dirty = true;
        }
        self.sweep.wb.row = edit_row;
        if let Some(ids) = grab {
            let wb = &self.data.extra.whiteboards[wi];
            let mut was: Vec<WbUndo> = wb
                .shapes
                .iter()
                .filter(|s| ids.contains(&s.id))
                .map(|s| WbUndo::ShapeWas(s.clone(), SH_POS))
                .collect();
            let starts = wb
                .shapes
                .iter()
                .filter(|s| ids.contains(&s.id))
                .map(|s| (s.id, s.pos))
                .collect();
            let op = if was.len() == 1 {
                was.pop().unwrap()
            } else {
                WbUndo::Many(was)
            };
            self.sweep.wb.did(wid, op);
            self.sweep.wb.shape_drag = Some((wid, starts));
        }
        let guides = self.wb_shape_drag_step(ui, rect, origin, view, wi);
        self.sweep.wb.edit = editing.filter(|e| e.1 != 0);
        if let Some(id) = pick {
            if shift {
                self.wb_toggle_in_group(wid, WbSel::Shape(id));
            } else {
                self.sweep.wb.group = None;
                self.sweep.wb.sel = Some((wid, WbSel::Shape(id)));
            }
        }
        if let Some(id) = edit {
            self.sweep.wb.group = None;
            self.sweep.wb.sel = Some((wid, WbSel::Shape(id)));
            self.sweep.wb.edit = Some((wid, id, true));
            self.sweep.wb.row = edit_row;
        }
        guides
    }

    /// The shapes being dragged follow the pointer from where the drag
    /// began, all together, lining up (on their outside edges and middle)
    /// with the shapes and notes in view as they near them. Returns the
    /// lines they line up on.
    fn wb_shape_drag_step(
        &mut self,
        ui: &Ui,
        rect: Rect,
        origin: Pos2,
        view: WbView,
        wi: usize,
    ) -> Vec<NoteGuide> {
        let z = view.zoom;
        let wid = self.data.extra.whiteboards[wi].id;
        let Some((_, starts)) = self.sweep.wb.shape_drag.clone().filter(|d| d.0 == wid) else {
            return vec![];
        };
        let moved = ui.input(|i| {
            i.pointer
                .press_origin()
                .zip(i.pointer.interact_pos())
                .filter(|_| i.pointer.primary_down())
                .map(|(o, q)| (q - o) / z)
        });
        let wb = &mut self.data.extra.whiteboards[wi];
        // (looked up by id: many shapes can be dragged at once)
        let ids: HashSet<u64> = starts.iter().map(|s| s.0).collect();
        let ix = shape_index(&wb.shapes);
        let Some(d) = moved else {
            // let go; a drag that left them where they were is nothing to
            // undo
            self.sweep.wb.shape_drag = None;
            let still = starts.iter().all(|(id, p0)| {
                ix.get(id)
                    .and_then(|&i| wb.shapes.get(i))
                    .is_none_or(|s| s.pos == *p0)
            });
            if still
                && matches!(self.sweep.wb.undo.last(),
                            Some((w, WbUndo::ShapeWas(..) | WbUndo::Many(_))) if *w == wid)
            {
                self.sweep.wb.undo.pop();
            }
            return vec![];
        };
        // where they all were, together
        let mut bb = Rect::NOTHING;
        for (id, p0) in &starts {
            if let Some(s) = ix.get(id).and_then(|&i| wb.shapes.get(i)) {
                bb = bb.union(Rect::from_min_size(bpos(*p0), vec2(s.size[0], s.size[1])));
            }
        }
        if !bb.is_finite() {
            self.sweep.wb.shape_drag = None;
            return vec![];
        }
        let seen = |pos: [f32; 2], size: [f32; 2]| {
            Rect::from_min_size(view.to_screen(origin, pos), vec2(size[0], size[1]) * z)
                .intersects(rect)
        };
        let others: Vec<([f32; 2], [f32; 2])> = wb
            .shapes
            .iter()
            .filter(|s| !ids.contains(&s.id))
            .map(|s| (s.pos, s.size))
            .chain(wb.notes.iter().map(|n| (n.pos, n.wh())))
            .filter(|(p, s)| seen(*p, *s))
            .collect();
        let (at, lines) = snap_note(
            [bb.min.x + d.x, bb.min.y + d.y],
            [bb.width(), bb.height()],
            &others,
            SNAP_REACH / z,
        );
        let off = vec2(at[0] - bb.min.x, at[1] - bb.min.y);
        let mut moved_any = false;
        for (id, p0) in &starts {
            if let Some(s) = ix.get(id).and_then(|&i| wb.shapes.get_mut(i)) {
                let np = [p0[0] + off.x, p0[1] + off.y];
                if s.pos != np {
                    s.pos = np;
                    moved_any = true;
                }
            }
        }
        if moved_any {
            self.dirty = true;
        }
        lines
    }

    /// With the Select tool, over everything else: the picked shape's
    /// frame, its corners (drag to resize), a + on each side (adds a shape
    /// joined to it) and the bar above it; or the picked line's bar and
    /// loose ends. Delete takes the pick away and Escape lets it go.
    pub(crate) fn wb_pick_layer(
        &mut self,
        ui: &mut Ui,
        t: &Theme,
        rect: Rect,
        origin: Pos2,
        view: WbView,
        wi: usize,
    ) {
        let wid = self.data.extra.whiteboards[wi].id;
        if self.sweep.wb.tool != WbTool::Select {
            return;
        }
        // the keys are for a dialog or menu open over the board (a Delete
        // there took the pick away out of sight)
        let over = self.modal.is_some() || ui.memory(|m| m.any_popup_open());
        // nor for a key that just ended typing: the Escape that ends typing
        // in a shape keeps it picked (the same key let it go too)
        let typed = self.focus_was.is_some();
        let keys = !over && !typed && !ui.ctx().wants_keyboard_input();
        let (del, esc, enter) = ui.input(|i| {
            (
                keys && (i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace)),
                keys && i.key_pressed(egui::Key::Escape),
                keys && i.key_pressed(egui::Key::Enter),
            )
        });
        if let Some(g) = self.sweep.wb.group.clone().filter(|g| g.0 == wid) {
            // what is still there (Undo or a teammate took some away)
            let wb = &self.data.extra.whiteboards[wi];
            let there_s: HashSet<u64> = wb.shapes.iter().map(|s| s.id).collect();
            let there_l: HashSet<u64> = wb.lines.iter().map(|l| l.id).collect();
            let shapes: Vec<u64> = g.1.into_iter().filter(|id| there_s.contains(id)).collect();
            let lines: Vec<u64> = g.2.into_iter().filter(|id| there_l.contains(id)).collect();
            self.wb_set_picks(wid, shapes.clone(), lines.clone());
            if self.sweep.wb.group.is_none() {
                return self.wb_pick_layer(ui, t, rect, origin, view, wi);
            }
            if del {
                self.wb_delete_pick(wid);
            } else if esc {
                self.sweep.wb.group = None;
            } else {
                self.wb_group_handles(ui, t, rect, origin, view, wi, &shapes, &lines);
            }
            return;
        }
        let Some(sel) = self.sweep.wb.sel.filter(|s| s.0 == wid).map(|s| s.1) else {
            return;
        };
        let wb = &self.data.extra.whiteboards[wi];
        let there = match sel {
            WbSel::Shape(id) => wb.shapes.iter().any(|s| s.id == id),
            WbSel::Line(id) => wb.lines.iter().any(|l| l.id == id),
        };
        // taken away meanwhile (Undo, or a teammate)
        if !there {
            self.sweep.wb.sel = None;
            return;
        }
        if del {
            self.wb_delete_pick(wid);
            return;
        }
        if esc {
            self.sweep.wb.sel = None;
            return;
        }
        if enter {
            match sel {
                WbSel::Shape(id) => {
                    self.sweep.wb.edit = Some((wid, id, true));
                    self.sweep.wb.row = 0;
                }
                WbSel::Line(id) => self.sweep.wb.line_edit = Some((wid, id, true)),
            }
        }
        match sel {
            WbSel::Shape(id) => self.wb_shape_handles(ui, t, rect, origin, view, wi, id),
            WbSel::Line(id) => self.wb_line_handles(ui, t, rect, origin, view, wi, id),
        }
    }

    /// Several things picked together: a frame round each shape, the lines
    /// lit, and a bar that recolours them, lines the shapes up and deletes
    /// them all.
    #[allow(clippy::too_many_arguments)]
    fn wb_group_handles(
        &mut self,
        ui: &mut Ui,
        t: &Theme,
        rect: Rect,
        origin: Pos2,
        view: WbView,
        wi: usize,
        shapes: &[u64],
        lines: &[u64],
    ) {
        let wid = self.data.extra.whiteboards[wi].id;
        let z = view.zoom;
        let p = ui.painter_at(rect);
        let wb = &self.data.extra.whiteboards[wi];
        let mut bb = Rect::NOTHING;
        let (shape_set, line_set): (HashSet<u64>, HashSet<u64>) = (
            shapes.iter().copied().collect(),
            lines.iter().copied().collect(),
        );
        let ix = shape_index(&wb.shapes);
        for s in wb.shapes.iter().filter(|s| shape_set.contains(&s.id)) {
            let r = Rect::from_min_size(
                view.to_screen(origin, s.pos),
                vec2(s.size[0], s.size[1]) * z,
            );
            p.rect_stroke(
                r.expand(3.0),
                4.0,
                Stroke::new(1.5_f32, t.primary),
                egui::StrokeKind::Middle,
            );
            bb = bb.union(r);
        }
        for l in wb.lines.iter().filter(|l| line_set.contains(&l.id)) {
            for q in line_path_in(l, &wb.shapes, &ix) {
                bb.extend_with(view.to_screen(origin, [q.x, q.y]));
            }
        }
        if !bb.is_finite() {
            return;
        }
        let colour = wb
            .shapes
            .iter()
            .find(|s| shape_set.contains(&s.id))
            .map(|s| s.color)
            .or_else(|| {
                wb.lines
                    .iter()
                    .find(|l| line_set.contains(&l.id))
                    .map(|l| l.color)
            })
            .unwrap_or(WB_COLORS[0]);
        let toggles: Vec<(&str, &str, bool, usize)> = if shapes.len() >= 2 {
            LINE_UPS
                .iter()
                .enumerate()
                .map(|(k, (name, tip))| (*name, *tip, false, 20 + k))
                .collect()
        } else {
            vec![]
        };
        let (hit, _) = self.wb_pick_bar(
            ui,
            t,
            rect,
            bb,
            wid,
            Some(colour),
            &toggles,
            "Delete picked",
            |p, k, c, fg| paint_line_up_icon(p, k - 20, c, fg),
        );
        match hit {
            Some(BarHit::Colour(c)) => {
                let wb = &mut self.data.extra.whiteboards[wi];
                let mut was = vec![];
                for s in wb.shapes.iter_mut().filter(|s| shape_set.contains(&s.id)) {
                    was.push(WbUndo::ShapeWas(s.clone(), SH_COLOR));
                    s.color = c;
                }
                for l in wb.lines.iter_mut().filter(|l| line_set.contains(&l.id)) {
                    was.push(WbUndo::LineWas(l.clone(), LN_COLOR));
                    l.color = c;
                }
                self.sweep.wb.did(wid, WbUndo::Many(was));
                self.dirty = true;
            }
            Some(BarHit::Toggle(k)) => self.wb_line_up(wid, wi, shapes, k),
            Some(BarHit::Delete) => self.wb_delete_pick(wid),
            None => {}
        }
    }

    /// Lines the shapes up (`LINE_UPS`): their left edges, middles or right
    /// edges, then their tops, middles or bottoms, on the outermost one (the
    /// middle of them all for the middles).
    fn wb_line_up(&mut self, wid: u64, wi: usize, ids: &[u64], k: usize) {
        let wb = &mut self.data.extra.whiteboards[wi];
        let picked: Vec<&WbShape> = wb.shapes.iter().filter(|s| ids.contains(&s.id)).collect();
        let bb = picked
            .iter()
            .fold(Rect::NOTHING, |b, s| b.union(shape_rect(s)));
        if !bb.is_finite() {
            return;
        }
        let mut was = vec![];
        for s in wb.shapes.iter_mut().filter(|s| ids.contains(&s.id)) {
            let old = s.pos;
            match k {
                0 => s.pos[0] = bb.left(),
                1 => s.pos[0] = bb.center().x - s.size[0] / 2.0,
                2 => s.pos[0] = bb.right() - s.size[0],
                3 => s.pos[1] = bb.top(),
                4 => s.pos[1] = bb.center().y - s.size[1] / 2.0,
                _ => s.pos[1] = bb.bottom() - s.size[1],
            }
            if s.pos != old {
                was.push(WbUndo::ShapeWas(
                    WbShape {
                        pos: old,
                        ..s.clone()
                    },
                    SH_POS,
                ));
            }
        }
        if !was.is_empty() {
            self.sweep.wb.did(wid, WbUndo::Many(was));
            self.dirty = true;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn wb_shape_handles(
        &mut self,
        ui: &mut Ui,
        t: &Theme,
        rect: Rect,
        origin: Pos2,
        view: WbView,
        wi: usize,
        id: u64,
    ) {
        let wid = self.data.extra.whiteboards[wi].id;
        let z = view.zoom;
        // with Space down a drag on a handle moves the board
        let space = space_down(ui);
        let shapes = &self.data.extra.whiteboards[wi].shapes;
        let Some(si) = shapes.iter().position(|s| s.id == id) else {
            return;
        };
        let s = shapes[si].clone();
        let table = s.shape_kind() == ShapeKind::Table;
        let image = s.shape_kind() == ShapeKind::Image;
        let r = Rect::from_min_size(
            view.to_screen(origin, s.pos),
            vec2(s.size[0], s.size[1]) * z,
        );
        let p = ui.painter_at(rect);
        p.rect_stroke(
            r.expand(3.0),
            4.0,
            Stroke::new(1.5_f32, t.primary),
            egui::StrokeKind::Middle,
        );

        // a + on each side adds a shape like it there, joined by a line
        // (hovering shows where it goes); dragged, it draws a line from
        // this shape to the one it is let go on, or to a new shape there.
        // Under a table it adds a column.
        let mut add = None;
        let mut drop = None;
        let dragging = self.sweep.wb.link.is_some_and(|k| k.wid == wid);
        for (dir, name, off) in [
            (0, "Add shape above", vec2(0.0, -1.0)),
            (1, "Add shape right", vec2(1.0, 0.0)),
            (
                2,
                if table {
                    "Add column"
                } else {
                    "Add shape below"
                },
                vec2(0.0, 1.0),
            ),
            (3, "Add shape left", vec2(-1.0, 0.0)),
        ] {
            let side = match dir {
                0 => r.center_top(),
                1 => r.right_center(),
                2 => r.center_bottom(),
                _ => r.left_center(),
            };
            let c = side + off * 24.0;
            let br = Rect::from_center_size(c, vec2(22.0, 22.0));
            if !rect.contains_rect(br) {
                continue;
            }
            let h = ui.interact(
                br,
                ui.id().with(("wb_grow", wid, id, dir)),
                Sense::click_and_drag(),
            );
            name_it(&h, name);
            let hovered = h.hovered() || h.dragged();
            if h.hovered() && !dragging && !(table && dir == 2) {
                let spot = next_spot(&self.data.extra.whiteboards[wi].shapes, &s, dir);
                let sr = Rect::from_min_max(
                    view.to_screen(origin, [spot.min.x, spot.min.y]),
                    view.to_screen(origin, [spot.max.x, spot.max.y]),
                );
                let pts = [
                    sr.left_top(),
                    sr.right_top(),
                    sr.right_bottom(),
                    sr.left_bottom(),
                    sr.left_top(),
                ];
                p.extend(egui::Shape::dashed_line(
                    &pts,
                    Stroke::new(1.5_f32, t.primary),
                    6.0,
                    4.0,
                ));
            }
            if h.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            p.circle_filled(c, 10.0, if hovered { t.primary } else { t.bg });
            p.circle_stroke(c, 10.0, Stroke::new(1.5_f32, t.primary));
            paint_plus(&p, c, 11.0, if hovered { t.on_primary } else { t.primary });
            if h.drag_started_by(egui::PointerButton::Primary) {
                let ctr = shape_rect(&s).center();
                self.sweep.wb.link = Some(WbLink {
                    wid,
                    from: id,
                    from_row: 0,
                    a: [ctr.x, ctr.y],
                });
            }
            if h.drag_stopped() {
                self.sweep.wb.link = None;
                drop = h.interact_pointer_pos().map(|q| view.to_board(origin, q));
            }
            let tip = if table && dir == 2 {
                tr("Add a column")
            } else {
                tr("Add a shape joined to this one, or drag to join one")
            };
            if h.on_hover_text(tip).clicked() {
                add = Some(dir);
            }
        }

        // the corners resize it; the opposite corner stays put (a table
        // only gets wider or narrower: its rows set its height)
        let mut resized = None;
        for (k, corner) in [
            r.left_top(),
            r.right_top(),
            r.right_bottom(),
            r.left_bottom(),
        ]
        .into_iter()
        .enumerate()
        {
            let hr = Rect::from_center_size(corner, vec2(10.0, 10.0));
            if !rect.contains_rect(hr) || space {
                continue;
            }
            // taken mostly outside the shape: a drag that starts on the
            // shape just inside its corner moves it (it took the corner and
            // resized it, so a shape grabbed near its edge changed size)
            let out = corner - r.center();
            let h = ui.interact(
                Rect::from_center_size(
                    corner + vec2(out.x.signum(), out.y.signum()) * 4.0,
                    vec2(16.0, 16.0),
                ),
                ui.id().with(("wb_corner", wid, id, k)),
                Sense::drag(),
            );
            name_it(&h, &format!("Resize shape {}", k + 1));
            p.rect_filled(hr, 2.0, t.bg);
            p.rect_stroke(
                hr,
                2.0,
                Stroke::new(1.5_f32, t.primary),
                egui::StrokeKind::Middle,
            );
            if h.hovered() || h.dragged() {
                ui.ctx().set_cursor_icon(if table {
                    egui::CursorIcon::ResizeHorizontal
                } else if k % 2 == 0 {
                    egui::CursorIcon::ResizeNwSe
                } else {
                    egui::CursorIcon::ResizeNeSw
                });
            }
            // the corner follows the pointer from where the drag took it
            // (the handle is a little off the corner)
            if h.drag_started_by(egui::PointerButton::Primary) {
                self.sweep
                    .wb
                    .did(wid, WbUndo::ShapeWas(s.clone(), SH_POS | SH_SIZE));
                let from = ui.input(|i| i.pointer.press_origin()).unwrap_or(corner);
                ui.data_mut(|d| d.insert_temp(h.id, from - corner));
            }
            if h.dragged_by(egui::PointerButton::Primary) {
                if let Some(at) = h.interact_pointer_pos() {
                    let off: egui::Vec2 = ui.data(|d| d.get_temp(h.id)).unwrap_or_default();
                    resized = Some((k, view.to_board(origin, at - off)));
                }
            }
        }
        if let Some((k, q)) = resized {
            let br = shape_rect(&s);
            let fixed = [
                br.right_bottom(),
                br.left_bottom(),
                br.left_top(),
                br.right_top(),
            ][k];
            let sx = if k == 0 || k == 3 { -1.0 } else { 1.0 };
            let sy = if k < 2 { -1.0 } else { 1.0 };
            let mut w =
                ((q[0] - fixed.x) * sx).max(MIN_SIZE[0].max(if table { 120.0 } else { 0.0 }));
            let mut h = ((q[1] - fixed.y) * sy).max(MIN_SIZE[1]);
            if image && s.size[0] > 0.0 && s.size[1] > 0.0 {
                // a picture keeps its shape: the side pulled further sets the size
                let ratio = s.size[0] / s.size[1];
                if w / ratio >= h {
                    h = w / ratio;
                } else {
                    w = h * ratio;
                }
            }
            let x0 = if sx < 0.0 { fixed.x - w } else { fixed.x };
            let mut y0 = if sy < 0.0 { fixed.y - h } else { fixed.y };
            if table {
                y0 = s.pos[1];
                h = s.size[1];
            }
            let sh = &mut self.data.extra.whiteboards[wi].shapes[si];
            sh.pos = [x0, y0];
            sh.size = [w, h];
            self.dirty = true;
        }

        // the bar above it
        let mut toggles: Vec<(&str, &str, bool, usize)> = vec![];
        if image {
            // a picture has no outline, fill or words to set
        } else if s.shape_kind() != ShapeKind::Text {
            toggles.push(("Fill shape", "Fill", s.filled, 9));
        }
        if image {
        } else if table {
            toggles.push(("Copy as SQL", "Copy as SQL", false, 10));
        } else {
            for (k, (key, name, tip)) in ALIGNS.iter().enumerate() {
                toggles.push((name, tip, s.align == *key, 11 + k));
            }
        }
        let tint = mix(t.bg, ink(t, s.color), 0.28);
        let (hit, _) = self.wb_pick_bar(
            ui,
            t,
            rect,
            r,
            wid,
            (!image).then_some(s.color),
            &toggles,
            if image {
                "Delete picture"
            } else {
                "Delete shape"
            },
            |p, k, c, fg| match k {
                9 => paint_fill_icon(p, c, fg, tint),
                10 => line_icon(p, Icon::Copy, c, fg),
                _ => paint_align_icon(p, k - 11, c, fg),
            },
        );
        match hit {
            Some(BarHit::Colour(c)) => self.wb_change_shape(wid, wi, id, |x| x.color = c),
            Some(BarHit::Toggle(k)) => match toggles[k].3 {
                9 => self.wb_change_shape(wid, wi, id, |x| x.filled = !x.filled),
                10 => {
                    let wb = &self.data.extra.whiteboards[wi];
                    let sql = wb_erd::table_sql(wb, &s);
                    ui.ctx().copy_text(sql);
                    self.toast(tr("Copied the table as SQL"));
                }
                n => {
                    let key = ALIGNS[n - 11].0.to_string();
                    self.wb_change_shape(wid, wi, id, |x| x.align = key);
                }
            },
            Some(BarHit::Delete) => self.wb_delete_pick(wid),
            None => {}
        }
        if let Some(at) = drop {
            self.wb_grow_drop(wid, wi, id, at);
        } else if let Some(dir) = add {
            if table && dir == 2 {
                self.wb_add_column(wid, wi, id);
            } else {
                self.wb_grow(wid, wi, id, dir);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn wb_line_handles(
        &mut self,
        ui: &mut Ui,
        t: &Theme,
        rect: Rect,
        origin: Pos2,
        view: WbView,
        wi: usize,
        id: u64,
    ) {
        let wid = self.data.extra.whiteboards[wi].id;
        let z = view.zoom;
        let space = space_down(ui);
        let wb = &self.data.extra.whiteboards[wi];
        let Some(li) = wb.lines.iter().position(|l| l.id == id) else {
            return;
        };
        let l = wb.lines[li].clone();
        let pts: Vec<Pos2> = line_path(&l, &wb.shapes)
            .iter()
            .map(|q| view.to_screen(origin, [q.x, q.y]))
            .collect();
        let p = ui.painter_at(rect);
        // an end tied to no shape can be dragged
        let mut moved = None;
        for (k, free) in [(0usize, l.from == 0), (1, l.to == 0)] {
            let c = if k == 0 { pts[0] } else { pts[pts.len() - 1] };
            let hr = Rect::from_center_size(c, vec2(14.0, 14.0));
            if !free || !rect.contains_rect(hr) || space {
                continue;
            }
            let h = ui.interact(hr, ui.id().with(("wb_line_end", wid, id, k)), Sense::drag());
            name_it(&h, &format!("Line end {}", k + 1));
            p.circle_filled(c, 5.0, t.bg);
            p.circle_stroke(c, 5.0, Stroke::new(1.5_f32, t.primary));
            if h.hovered() || h.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
            }
            if h.drag_started_by(egui::PointerButton::Primary) {
                self.sweep.wb.did(wid, WbUndo::LineWas(l.clone(), LN_ENDS));
            }
            if h.dragged_by(egui::PointerButton::Primary) {
                if let Some(at) = h.interact_pointer_pos() {
                    moved = Some((k, view.to_board(origin, at)));
                }
            }
        }
        if let Some((k, q)) = moved {
            let ln = &mut self.data.extra.whiteboards[wi].lines[li];
            if k == 0 {
                ln.a = q;
            } else {
                ln.b = q;
            }
            self.dirty = true;
        }

        // its words, typed in at its middle
        let typing = self.sweep.wb.line_edit.filter(|e| e.0 == wid && e.1 == id);
        if let Some(e) = typing {
            let mid = wb_erd::path_middle(&pts);
            let font = FontId::proportional(13.0 * z);
            let tid = egui::Id::new(("wb_line_text", wid, id));
            let w = ui
                .fonts(|f| f.layout_no_wrap(l.text.clone(), font.clone(), t.text))
                .size()
                .x
                .max(80.0)
                + 24.0;
            let er = Rect::from_center_size(mid, vec2(w, 24.0));
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt(("wb_line_edit", wid, id))
                    .max_rect(er),
            );
            let mut text = l.text.clone();
            let te = child.add(
                egui::TextEdit::singleline(&mut text)
                    .id(tid)
                    .font(font)
                    .desired_width(w - 12.0)
                    .hint_text(tr("Words on the line")),
            );
            name_field(&te, "Line words");
            if te.changed() {
                wb_erd::type_arrows(ui.ctx(), tid, &mut text);
                self.data.extra.whiteboards[wi].lines[li].text = text;
                self.dirty = true;
            }
            if e.2 {
                focus_with(ui.ctx(), tid, 0, l.text.chars().count());
                self.sweep.wb.line_edit = Some((wid, id, false));
            } else if !te.has_focus() {
                self.sweep.wb.line_edit = None;
            }
        }

        let bb = Rect::from_points(&pts);
        let mut toggles: Vec<(&str, &str, bool, usize)> = STYLE_TOGGLES
            .iter()
            .enumerate()
            .map(|(k, (name, tip))| {
                let on = [l.elbow, l.dashed, wb_erd::end_of(&l) == "arrow"][k];
                (*name, *tip, on, k)
            })
            .collect();
        toggles.push(("Line text", "Write on the line", !l.text.is_empty(), 3));
        toggles.push(("Start of line", "How the line starts", false, 4));
        toggles.push(("End of line", "How the line ends", false, 5));
        let (start, end) = (
            wb_erd::end_key(&l.start),
            wb_erd::end_key(wb_erd::end_of(&l)),
        );
        let (hit, resps) = self.wb_pick_bar(
            ui,
            t,
            rect,
            bb,
            wid,
            Some(l.color),
            &toggles,
            "Delete line",
            |p, k, c, fg| match k {
                3 => paint_kind_icon(p, ShapeKind::Text, c, fg),
                4 => wb_erd::paint_end_icon(p, start, c, fg, t.bg, true),
                5 => wb_erd::paint_end_icon(p, end, c, fg, t.bg, false),
                _ => paint_style_icon(p, k, c, fg),
            },
        );
        // the ends' menus
        let mut pick_end = None;
        for (side, k) in [(0usize, 4usize), (1, 5)] {
            let Some(resp) = resps.get(k) else {
                continue;
            };
            let now = if side == 0 { start } else { end };
            popup(
                ui,
                resp,
                ui.id().with(("wb_line_end_menu", wid, side)),
                200.0,
                |ui| {
                    for (key, name) in wb_erd::ENDS {
                        if menu_row_named(ui, t, name, tr(name), now == key, |p, c| {
                            wb_erd::paint_end_icon(p, key, c, t.text2, t.bg, side == 0);
                        })
                        .clicked()
                        {
                            pick_end = Some((side, key));
                            close_popup(ui);
                        }
                    }
                },
            );
        }
        if let Some((side, key)) = pick_end {
            self.wb_change_line(wid, wi, id, |x| {
                if side == 0 {
                    x.start = key.to_string();
                } else {
                    // an arrow is kept as older apps keep it
                    x.arrow = key == "arrow";
                    x.end = if key == "arrow" {
                        String::new()
                    } else {
                        key.to_string()
                    };
                }
            });
        }
        match hit {
            Some(BarHit::Colour(c)) => self.wb_change_line(wid, wi, id, move |x| x.color = c),
            Some(BarHit::Toggle(0)) => self.wb_change_line(wid, wi, id, |x| x.elbow = !x.elbow),
            Some(BarHit::Toggle(1)) => self.wb_change_line(wid, wi, id, |x| x.dashed = !x.dashed),
            Some(BarHit::Toggle(2)) => self.wb_change_line(wid, wi, id, |x| {
                let on = wb_erd::end_of(x) == "arrow";
                x.arrow = !on;
                x.end = String::new();
            }),
            Some(BarHit::Toggle(3)) => self.sweep.wb.line_edit = Some((wid, id, true)),
            Some(BarHit::Delete) => self.wb_delete_pick(wid),
            _ => {}
        }
    }

    /// The bar over a pick (`over`, on screen): its colours (none for a
    /// picture, with no colour to set), its toggles
    /// (name, tip, on, icon number for `icon`), then Delete. Returns what
    /// was pressed and each toggle's button (a menu opens under one).
    #[allow(clippy::too_many_arguments)]
    fn wb_pick_bar(
        &mut self,
        ui: &mut Ui,
        t: &Theme,
        rect: Rect,
        over: Rect,
        wid: u64,
        colour: Option<[u8; 3]>,
        toggles: &[(&str, &str, bool, usize)],
        delete: &str,
        icon: impl Fn(&egui::Painter, usize, Pos2, Color32),
    ) -> (Option<BarHit>, Vec<Response>) {
        const H: f32 = 40.0;
        // a pick scrolled off the page takes its bar along (it stayed at
        // the page's edge, over nothing)
        if !over.intersects(rect) {
            return (None, vec![]);
        }
        let colours = if colour.is_some() { WB_COLORS.len() } else { 0 };
        let mut w = 8.0;
        if colours > 0 {
            w += colours as f32 * DOT + 9.0;
        }
        if !toggles.is_empty() {
            w += toggles.len() as f32 * SMALL + 9.0;
        }
        w += SMALL + 8.0;
        // above the + over the top; under the shape when that would run off
        // the page or under the name bar (top left) or the zoom bar (top
        // right), as wide as they can be
        let left = (over.center().x - w / 2.0).clamp(
            rect.left() + 8.0,
            (rect.right() - w - 8.0).max(rect.left() + 8.0),
        );
        let mut top = over.top() - 46.0 - H;
        let under_bars = top < rect.top() + 68.0
            && (left < rect.left() + 400.0 || left + w > rect.right() - 190.0);
        if top < rect.top() + 8.0 || under_bars {
            top = over.bottom() + 46.0;
        }
        // a pick taller than the page: over it, above the bar along the
        // bottom, rather than off the page (out of reach)
        let lowest = rect.bottom() - 16.0 - 48.0 - 12.0 - H;
        top = top.min(lowest).max(rect.top() + 8.0);
        let bar = Rect::from_min_size(pos2(left, top), vec2(w, H));
        card(ui, t, bar, 10.0, ui.id().with(("wb_pick_bar", wid)));
        self.sweep.wb.bars.push(bar);
        let p = ui.painter().clone();
        let cy = bar.center().y;
        let mut x = bar.left() + 8.0;
        let mut hit = None;
        let mut resps = vec![];
        for (i, c) in WB_COLORS.iter().take(colours).enumerate() {
            let r = Rect::from_min_size(pos2(x, cy - DOT / 2.0), vec2(DOT, DOT));
            let resp = ui.interact(r, ui.id().with(("wb_pick_colour", wid, i)), Sense::click());
            name_it(&resp, &format!("Pick colour {}", i + 1));
            p.circle_filled(r.center(), 8.0, ink(t, *c));
            if Some(*c) == colour {
                p.circle_stroke(r.center(), 11.0, Stroke::new(2.0_f32, t.text));
            } else {
                hover_ring(
                    ui,
                    &resp,
                    Rect::from_center_size(r.center(), vec2(22.0, 22.0)),
                    11.0,
                );
            }
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if resp.clicked() {
                hit = Some(BarHit::Colour(*c));
            }
            x += DOT;
        }
        if colours > 0 {
            bar_sep(&p, t, x + 4.5, cy);
            x += 9.0;
        }
        if !toggles.is_empty() {
            for (k, (name, tip, on, ic)) in toggles.iter().enumerate() {
                let r = Rect::from_min_size(pos2(x, cy - SMALL / 2.0), vec2(SMALL, SMALL));
                let resp = small_button(
                    ui,
                    t,
                    r,
                    ui.id().with(("wb_pick_toggle", wid, k)),
                    name,
                    tr(tip),
                    *on,
                );
                icon(&p, *ic, r.center(), if *on { t.primary } else { t.text2 });
                if resp.clicked() {
                    hit = Some(BarHit::Toggle(k));
                }
                resps.push(resp);
                x += SMALL;
            }
            bar_sep(&p, t, x + 4.5, cy);
            x += 9.0;
        }
        let r = Rect::from_min_size(pos2(x, cy - SMALL / 2.0), vec2(SMALL, SMALL));
        let resp = small_button(
            ui,
            t,
            r,
            ui.id().with(("wb_pick_delete", wid)),
            delete,
            tr("Delete"),
            false,
        );
        line_icon(
            &p,
            Icon::Trash,
            r.center(),
            if resp.hovered() { t.danger } else { t.text2 },
        );
        if resp.clicked() {
            hit = Some(BarHit::Delete);
        }
        (hit, resps)
    }

    /// Changes a shape, keeping how it was for Undo.
    fn wb_change_shape(&mut self, wid: u64, wi: usize, id: u64, f: impl FnOnce(&mut WbShape)) {
        if let Some(s) = self.data.extra.whiteboards[wi]
            .shapes
            .iter_mut()
            .find(|s| s.id == id)
        {
            let was = s.clone();
            f(s);
            let changed = shape_fields(&was, s);
            if changed != 0 {
                self.sweep.wb.did(wid, WbUndo::ShapeWas(was, changed));
            }
            self.dirty = true;
        }
    }

    /// Changes a line, keeping how it was for Undo.
    fn wb_change_line(&mut self, wid: u64, wi: usize, id: u64, f: impl FnOnce(&mut WbLine)) {
        if let Some(l) = self.data.extra.whiteboards[wi]
            .lines
            .iter_mut()
            .find(|l| l.id == id)
        {
            let was = l.clone();
            f(l);
            let changed = line_fields(&was, l);
            if changed != 0 {
                self.sweep.wb.did(wid, WbUndo::LineWas(was, changed));
            }
            // what the next line drawn with the Line tool looks like
            self.sweep.wb.line_style = WbLineStyle {
                elbow: l.elbow,
                dashed: l.dashed,
                arrow: l.arrow,
                start: wb_erd::end_key(&l.start),
                end: wb_erd::end_key(&l.end),
            };
            self.dirty = true;
        }
    }

    /// The + on side `dir` of shape `id`: a shape like it (empty, not
    /// filled) a gap away, joined by a line like the ones already on it,
    /// picked and ready to type in.
    pub(crate) fn wb_grow(&mut self, wid: u64, wi: usize, id: u64, dir: usize) {
        let wb = &self.data.extra.whiteboards[wi];
        let Some(s) = wb.shapes.iter().find(|s| s.id == id).cloned() else {
            return;
        };
        let spot = next_spot(&wb.shapes, &s, dir);
        self.wb_add_joined(wid, wi, &s, spot.center());
    }

    /// A shape like `s` with its middle at `at`, joined to `s` by a line
    /// like the ones already on it, picked and ready to type in.
    fn wb_add_joined(&mut self, wid: u64, wi: usize, s: &WbShape, at: Pos2) {
        let new_id = self.data.new_id();
        let line_id = self.data.new_id();
        let wb = &mut self.data.extra.whiteboards[wi];
        let like = like_line(wb, s);
        let table = s.shape_kind() == ShapeKind::Table;
        // from a picture: a box to write about it in
        let image = s.shape_kind() == ShapeKind::Image;
        let text = if table {
            wb_erd::NEW_TABLE.to_string()
        } else {
            String::new()
        };
        let size = if table {
            [s.size[0], wb_erd::table_height(&text)]
        } else if image {
            SHAPE_KINDS[0].2
        } else {
            s.size
        };
        let kind = if image {
            ShapeKind::Rect.key().to_string()
        } else {
            s.kind.clone()
        };
        wb.shapes.push(WbShape {
            id: new_id,
            kind,
            pos: [at.x - size[0] / 2.0, at.y - size[1] / 2.0],
            size,
            text,
            color: s.color,
            filled: false,
            align: s.align.clone(),
            file: String::new(),
        });
        let c = shape_rect(s).center();
        wb.lines.push(WbLine {
            id: line_id,
            from: s.id,
            to: new_id,
            a: [c.x, c.y],
            b: [at.x, at.y],
            ..like
        });
        self.sweep
            .wb
            .did(wid, WbUndo::Added(vec![new_id], vec![line_id]));
        self.sweep.wb.group = None;
        self.sweep.wb.sel = Some((wid, WbSel::Shape(new_id)));
        self.sweep.wb.edit = Some((wid, new_id, true));
        self.sweep.wb.row = 0;
        self.dirty = true;
    }

    /// A + dragged from shape `id` and let go at `at`: on another shape, a
    /// line to it (to the column row there on a table); on the empty board,
    /// a new shape there joined to it. Let go over the shape itself,
    /// nothing.
    pub(crate) fn wb_grow_drop(&mut self, wid: u64, wi: usize, id: u64, at: [f32; 2]) {
        let wb = &self.data.extra.whiteboards[wi];
        let Some(s) = wb.shapes.iter().find(|s| s.id == id).cloned() else {
            return;
        };
        if shape_rect(&s).expand(4.0).contains(bpos(at)) {
            return;
        }
        let Some(to) = shape_at(&wb.shapes, bpos(at)) else {
            return self.wb_add_joined(wid, wi, &s, bpos(at));
        };
        let to_row = wb
            .shapes
            .iter()
            .find(|x| x.id == to)
            .map_or(0, |x| wb_erd::row_at(x, bpos(at)));
        let like = like_line(wb, &s);
        let c = shape_rect(&s).center();
        let line_id = self.data.new_id();
        self.data.extra.whiteboards[wi].lines.push(WbLine {
            id: line_id,
            from: id,
            to,
            to_row,
            a: [c.x, c.y],
            b: at,
            ..like
        });
        self.sweep.wb.did(wid, WbUndo::Added(vec![], vec![line_id]));
        self.dirty = true;
    }

    /// A new empty column at the end of table `id`, ready to type in.
    fn wb_add_column(&mut self, wid: u64, wi: usize, id: u64) {
        let Some(s) = self.data.extra.whiteboards[wi]
            .shapes
            .iter_mut()
            .find(|s| s.id == id)
        else {
            return;
        };
        let was = s.clone();
        s.text.push('\n');
        s.size[1] = wb_erd::table_height(&s.text);
        let changed = shape_fields(&was, s);
        if changed != 0 {
            self.sweep.wb.did(wid, WbUndo::ShapeWas(was, changed));
        }
        let row = wb_erd::table_columns(&s.text).len();
        self.sweep.wb.edit = Some((wid, id, true));
        self.sweep.wb.row = row;
        self.dirty = true;
    }

    /// The Shape tool's click: the chosen shape, centred where it was
    /// clicked, picked and ready to type in (the tool goes back to Select).
    /// A table starts with a name and an id column.
    pub(crate) fn wb_place_shape(&mut self, wid: u64, wi: usize, at: [f32; 2]) {
        let kind = self.sweep.wb.kind;
        let size = SHAPE_KINDS
            .iter()
            .find(|k| k.0 == kind)
            .map_or([160.0, 80.0], |k| k.2);
        let text = if kind == ShapeKind::Table {
            wb_erd::NEW_TABLE.to_string()
        } else {
            String::new()
        };
        self.wb_put_shape(wid, wi, kind, at, size, text);
    }

    /// The Text tool's click (or a double click on the empty board): words
    /// with no outline where it was clicked, ready to type.
    pub(crate) fn wb_place_text(&mut self, wid: u64, wi: usize, at: [f32; 2]) {
        self.wb_put_shape(wid, wi, ShapeKind::Text, at, [160.0, 40.0], String::new());
    }

    fn wb_put_shape(
        &mut self,
        wid: u64,
        wi: usize,
        kind: ShapeKind,
        at: [f32; 2],
        size: [f32; 2],
        text: String,
    ) {
        let id = self.data.new_id();
        self.data.extra.whiteboards[wi].shapes.push(WbShape {
            id,
            kind: kind.key().to_string(),
            pos: [at[0] - size[0] / 2.0, at[1] - size[1] / 2.0],
            size,
            text,
            color: self.sweep.wb.color,
            ..Default::default()
        });
        self.sweep.wb.did(wid, WbUndo::Added(vec![id], vec![]));
        self.sweep.wb.tool = WbTool::Select;
        self.sweep.wb.group = None;
        self.sweep.wb.sel = Some((wid, WbSel::Shape(id)));
        self.sweep.wb.edit = Some((wid, id, true));
        self.sweep.wb.row = 0;
        self.dirty = true;
    }

    /// The Line tool's drag: from the shape it starts on (or the board) to
    /// the shape it ends on (or where it ends). On a table it starts and
    /// ends at the column row under the pointer.
    pub(crate) fn wb_link_drag(
        &mut self,
        resp: &Response,
        wid: u64,
        wi: usize,
        at: [f32; 2],
        press: Option<[f32; 2]>,
    ) {
        let wb = &self.data.extra.whiteboards[wi];
        let row_of = |id: u64, q: [f32; 2]| {
            wb.shapes
                .iter()
                .find(|s| s.id == id)
                .map_or(0, |s| wb_erd::row_at(s, bpos(q)))
        };
        if resp.drag_started() {
            let a = press.unwrap_or(at);
            let from = shape_at(&wb.shapes, bpos(a)).unwrap_or(0);
            let from_row = row_of(from, a);
            self.sweep.wb.link = Some(WbLink {
                wid,
                from,
                from_row,
                a,
            });
        }
        if !resp.drag_stopped() {
            return;
        }
        let Some(link) = self.sweep.wb.link.take().filter(|k| k.wid == wid) else {
            return;
        };
        let on = shape_at(&wb.shapes, bpos(at));
        // let go on the shape it started from: no line (it made a short
        // one stuck inside the shape)
        if link.from != 0 && on == Some(link.from) {
            return;
        }
        let to = on.unwrap_or(0);
        if to == 0 && (bpos(at) - bpos(link.a)).length() < 12.0 {
            return;
        }
        let to_row = row_of(to, at);
        let id = self.data.new_id();
        let l = styled_line(
            id,
            (link.from, link.from_row),
            (to, to_row),
            link.a,
            at,
            self.sweep.wb.color,
            self.sweep.wb.line_style,
        );
        self.data.extra.whiteboards[wi].lines.push(l);
        self.sweep.wb.did(wid, WbUndo::Added(vec![], vec![id]));
        self.dirty = true;
    }

    /// The line under board point `at` (on screen), if any.
    fn wb_line_at(&self, wi: usize, origin: Pos2, view: WbView, at: Pos2) -> Option<u64> {
        let wb = &self.data.extra.whiteboards[wi];
        let ix = shape_index(&wb.shapes);
        wb.lines
            .iter()
            .rev()
            .find(|l| {
                let pts: Vec<Pos2> = line_path_in(l, &wb.shapes, &ix)
                    .iter()
                    .map(|q| view.to_screen(origin, [q.x, q.y]))
                    .collect();
                dist_to_path(&pts, at) < 6.0
            })
            .map(|l| l.id)
    }

    /// A click on the board with the Select tool: picks the line under it,
    /// or lets the pick go. With Shift the line joins the things picked
    /// (or leaves them), and a click on nothing keeps them.
    pub(crate) fn wb_click_board(
        &mut self,
        wid: u64,
        wi: usize,
        origin: Pos2,
        view: WbView,
        at: Pos2,
        shift: bool,
    ) {
        let hit = self.wb_line_at(wi, origin, view, at);
        self.sweep.wb.edit = None;
        self.sweep.wb.line_edit = None;
        match (hit, shift) {
            (Some(id), true) => self.wb_toggle_in_group(wid, WbSel::Line(id)),
            (_, true) => {}
            (hit, false) => {
                self.sweep.wb.group = None;
                self.sweep.wb.sel = hit.map(|id| (wid, WbSel::Line(id)));
            }
        }
    }

    /// A double click on the board with the Select tool: on a line, writes
    /// on it; on the empty board, puts words there.
    pub(crate) fn wb_double_click_board(
        &mut self,
        wid: u64,
        wi: usize,
        origin: Pos2,
        view: WbView,
        at: Pos2,
    ) {
        if let Some(id) = self.wb_line_at(wi, origin, view, at) {
            self.sweep.wb.group = None;
            self.sweep.wb.sel = Some((wid, WbSel::Line(id)));
            self.sweep.wb.line_edit = Some((wid, id, true));
        } else {
            self.wb_place_text(wid, wi, view.to_board(origin, at));
        }
    }

    /// Picks these shapes and lines on board `wid`: one alone the usual way
    /// (with its handles), more as a group, none lets the pick go.
    pub(crate) fn wb_set_picks(&mut self, wid: u64, shapes: Vec<u64>, lines: Vec<u64>) {
        let wb = &mut self.sweep.wb;
        wb.edit = None;
        wb.line_edit = None;
        wb.group = None;
        wb.sel = match (shapes.len(), lines.len()) {
            (0, 0) => None,
            (1, 0) => Some((wid, WbSel::Shape(shapes[0]))),
            (0, 1) => Some((wid, WbSel::Line(lines[0]))),
            _ => {
                wb.group = Some((wid, shapes, lines));
                None
            }
        };
    }

    /// The things picked on board `wid`: (shapes, lines).
    fn wb_picks(&self, wid: u64) -> (Vec<u64>, Vec<u64>) {
        if let Some(g) = self.sweep.wb.group.as_ref().filter(|g| g.0 == wid) {
            return (g.1.clone(), g.2.clone());
        }
        match self.sweep.wb.sel.filter(|s| s.0 == wid).map(|s| s.1) {
            Some(WbSel::Shape(id)) => (vec![id], vec![]),
            Some(WbSel::Line(id)) => (vec![], vec![id]),
            None => (vec![], vec![]),
        }
    }

    /// Shift+click: `item` joins the things picked, or leaves them.
    fn wb_toggle_in_group(&mut self, wid: u64, item: WbSel) {
        let (mut shapes, mut lines) = self.wb_picks(wid);
        let list = match item {
            WbSel::Shape(id) => (&mut shapes, id),
            WbSel::Line(id) => (&mut lines, id),
        };
        if let Some(i) = list.0.iter().position(|x| *x == list.1) {
            list.0.remove(i);
        } else {
            list.0.push(list.1);
        }
        self.wb_set_picks(wid, shapes, lines);
    }

    /// The box a drag over the empty board is picking with.
    pub(crate) fn wb_marquee_layer(
        &mut self,
        ui: &mut Ui,
        t: &Theme,
        rect: Rect,
        origin: Pos2,
        view: WbView,
        wid: u64,
    ) {
        let Some((_, from)) = self.sweep.wb.marquee.filter(|m| m.0 == wid) else {
            return;
        };
        let Some(at) = ui.input(|i| i.pointer.interact_pos()) else {
            return;
        };
        let r = Rect::from_two_pos(view.to_screen(origin, from), at);
        let p = ui.painter_at(rect);
        p.rect_filled(r, 2.0, t.primary.gamma_multiply(0.08));
        p.rect_stroke(
            r,
            2.0,
            Stroke::new(1.0_f32, t.primary),
            egui::StrokeKind::Middle,
        );
    }

    /// The drag over the empty board ended at `at`: picks the shapes it
    /// touched and the lines between them (or wholly inside it). With
    /// Shift they are added to what was picked.
    pub(crate) fn wb_marquee_pick(&mut self, wid: u64, wi: usize, at: [f32; 2], shift: bool) {
        let Some((_, from)) = self.sweep.wb.marquee.take().filter(|m| m.0 == wid) else {
            return;
        };
        let r = Rect::from_two_pos(bpos(from), bpos(at));
        let wb = &self.data.extra.whiteboards[wi];
        let mut shapes: Vec<u64> = wb
            .shapes
            .iter()
            .filter(|s| shape_rect(s).intersects(r))
            .map(|s| s.id)
            .collect();
        let picked: HashSet<u64> = shapes.iter().copied().collect();
        let ix = shape_index(&wb.shapes);
        let mut lines: Vec<u64> = wb
            .lines
            .iter()
            .filter(|l| {
                let tied = |id: u64| id != 0 && picked.contains(&id);
                let path = line_path_in(l, &wb.shapes, &ix);
                (tied(l.from) || r.contains(path[0]))
                    && (tied(l.to) || r.contains(path[path.len() - 1]))
            })
            .map(|l| l.id)
            .collect();
        if shift {
            let (s0, l0) = self.wb_picks(wid);
            for id in s0 {
                if !shapes.contains(&id) {
                    shapes.push(id);
                }
            }
            for id in l0 {
                if !lines.contains(&id) {
                    lines.push(id);
                }
            }
        }
        self.wb_set_picks(wid, shapes, lines);
    }

    /// Copy, Cut, Paste and Select all on the board, when no text box has
    /// the keys. What is copied goes on the clipboard as text, so it can be
    /// pasted on another board, in another window too; words pasted on the
    /// board become a label.
    pub(crate) fn wb_clip_keys(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        origin: Pos2,
        view: WbView,
        wi: usize,
    ) {
        if self.modal.is_some()
            || ui.ctx().wants_keyboard_input()
            || ui.memory(|m| m.any_popup_open())
        {
            return;
        }
        let wid = self.data.extra.whiteboards[wi].id;
        let (copy, cut, paste, all) = ui.input_mut(|i| {
            let copy = i.events.iter().any(|e| matches!(e, egui::Event::Copy));
            let cut = i.events.iter().any(|e| matches!(e, egui::Event::Cut));
            let paste = i.events.iter().find_map(|e| match e {
                egui::Event::Paste(s) => Some(s.clone()),
                _ => None,
            });
            let all = i.consume_key(egui::Modifiers::COMMAND, egui::Key::A);
            (copy, cut, paste, all)
        });
        if all {
            let wb = &self.data.extra.whiteboards[wi];
            let shapes = wb.shapes.iter().map(|s| s.id).collect();
            let lines = wb.lines.iter().map(|l| l.id).collect();
            self.sweep.wb.tool = WbTool::Select;
            self.wb_set_picks(wid, shapes, lines);
        }
        if copy || cut {
            let (shapes, lines) = self.wb_picks(wid);
            if !shapes.is_empty() || !lines.is_empty() {
                let text = wb_erd::clip_text(&self.data.extra.whiteboards[wi], &shapes, &lines);
                ui.ctx().copy_text(text);
                if cut {
                    self.wb_delete_pick(wid);
                }
            }
        }
        if let Some(text) = paste {
            let at = ui
                .input(|i| i.pointer.hover_pos())
                .filter(|q| rect.contains(*q))
                .map(|q| view.to_board(origin, q));
            if let Some(clip) = wb_erd::read_clip(&text) {
                self.wb_paste(wid, wi, clip, at);
            } else if !text.trim().is_empty() {
                let at = at.unwrap_or_else(|| view.to_board(origin, rect.center()));
                let id = self.data.new_id();
                let mut s = WbShape {
                    id,
                    kind: ShapeKind::Text.key().to_string(),
                    size: [40.0, 32.0],
                    text: text.trim_end().to_string(),
                    color: self.sweep.wb.color,
                    ..Default::default()
                };
                fit_label(ui.ctx(), &mut s);
                s.pos = [at[0] - s.size[0] / 2.0, at[1] - s.size[1] / 2.0];
                self.data.extra.whiteboards[wi].shapes.push(s);
                self.sweep.wb.did(wid, WbUndo::Added(vec![id], vec![]));
                self.sweep.wb.tool = WbTool::Select;
                self.wb_set_picks(wid, vec![id], vec![]);
                self.dirty = true;
            }
        }
    }

    /// Puts copied shapes and lines on board `wi` with new ids: their middle
    /// at `at` (the pointer), else a little down and right of where they
    /// were. They are picked after.
    pub(crate) fn wb_paste(
        &mut self,
        wid: u64,
        wi: usize,
        clip: wb_erd::Clip,
        at: Option<[f32; 2]>,
    ) {
        let bb = wb_erd::clip_bounds(&clip);
        if !bb.is_finite() {
            return;
        }
        let off = at.map_or(vec2(24.0, 24.0), |q| bpos(q) - bb.center());
        let mut ids = std::collections::HashMap::new();
        let mut shapes = vec![];
        for mut s in clip.shapes {
            let id = self.data.new_id();
            ids.insert(s.id, id);
            s.id = id;
            s.pos = [s.pos[0] + off.x, s.pos[1] + off.y];
            shapes.push(s);
        }
        let mut lines = vec![];
        for mut l in clip.lines {
            l.id = self.data.new_id();
            let new_of = |old: u64| ids.get(&old).copied().unwrap_or(0);
            l.from = new_of(l.from);
            l.to = new_of(l.to);
            if l.from == 0 {
                l.from_row = 0;
            }
            if l.to == 0 {
                l.to_row = 0;
            }
            l.a = [l.a[0] + off.x, l.a[1] + off.y];
            l.b = [l.b[0] + off.x, l.b[1] + off.y];
            lines.push(l);
        }
        let sids: Vec<u64> = shapes.iter().map(|s| s.id).collect();
        let lids: Vec<u64> = lines.iter().map(|l| l.id).collect();
        let wb = &mut self.data.extra.whiteboards[wi];
        wb.shapes.extend(shapes);
        wb.lines.extend(lines);
        self.sweep
            .wb
            .did(wid, WbUndo::Added(sids.clone(), lids.clone()));
        self.sweep.wb.tool = WbTool::Select;
        self.wb_set_picks(wid, sids, lids);
        self.dirty = true;
    }

    /// Deletes what is picked: a shape takes the lines tied to it along.
    /// Undo brings them back.
    pub(crate) fn wb_delete_pick(&mut self, wid: u64) {
        let (ids, line_ids) = self.wb_picks(wid);
        self.sweep.wb.sel = None;
        self.sweep.wb.group = None;
        self.sweep.wb.edit = None;
        self.sweep.wb.line_edit = None;
        let Some(wb) = self.data.extra.whiteboards.iter_mut().find(|w| w.id == wid) else {
            return;
        };
        let mut shapes = vec![];
        let mut lines = vec![];
        let mut i = 0;
        while i < wb.shapes.len() {
            if ids.contains(&wb.shapes[i].id) {
                shapes.push((i, wb.shapes.remove(i)));
            } else {
                i += 1;
            }
        }
        let mut i = 0;
        while i < wb.lines.len() {
            let l = &wb.lines[i];
            if line_ids.contains(&l.id) || ids.contains(&l.from) || ids.contains(&l.to) {
                lines.push((i, wb.lines.remove(i)));
            } else {
                i += 1;
            }
        }
        if !shapes.is_empty() || !lines.is_empty() {
            self.sweep.wb.did(wid, WbUndo::Removed(shapes, lines));
            self.dirty = true;
        }
    }
}

/// The ways the bar over several shapes lines them up: (name, tip).
const LINE_UPS: [(&str, &str); 6] = [
    ("Line up left edges", "Align left"),
    ("Line up centres", "Align centre"),
    ("Line up right edges", "Align right"),
    ("Line up tops", "Align top"),
    ("Line up middles", "Align middle"),
    ("Line up bottoms", "Align bottom"),
];

/// A small picture of shapes lined up (`LINE_UPS` order): a line, and two
/// bars of different lengths against it.
fn paint_line_up_icon(p: &egui::Painter, k: usize, c: Pos2, col: Color32) {
    let s = Stroke::new(1.5_f32, col);
    let bar = |r: Rect| p.rect_filled(r, 1.5, col);
    let (long, short) = (14.0, 8.0);
    if k < 3 {
        // an upright line, bars across it
        let x = c.x + [-7.0, 0.0, 7.0][k];
        p.line_segment([pos2(x, c.y - 8.0), pos2(x, c.y + 8.0)], s);
        for (y, w) in [(c.y - 3.5, long), (c.y + 3.5, short)] {
            let x0 = match k {
                0 => x,
                1 => x - w / 2.0,
                _ => x - w,
            };
            bar(Rect::from_min_size(pos2(x0, y - 2.0), vec2(w, 4.0)));
        }
    } else {
        let y = c.y + [-7.0, 0.0, 7.0][k - 3];
        p.line_segment([pos2(c.x - 8.0, y), pos2(c.x + 8.0, y)], s);
        for (x, h) in [(c.x - 3.5, long), (c.x + 3.5, short)] {
            let y0 = match k - 3 {
                0 => y,
                1 => y - h / 2.0,
                _ => y - h,
            };
            bar(Rect::from_min_size(pos2(x - 2.0, y0), vec2(4.0, h)));
        }
    }
}

/// A line like the ones already on shape `s` (its colour and style), for
/// the shapes its + joins to it.
fn like_line(wb: &Whiteboard, s: &WbShape) -> WbLine {
    let l = wb
        .lines
        .iter()
        .find(|l| l.from == s.id)
        .or_else(|| wb.lines.iter().find(|l| l.to == s.id))
        .cloned()
        .unwrap_or(WbLine {
            color: s.color,
            arrow: true,
            ..Default::default()
        });
    WbLine {
        color: l.color,
        elbow: l.elbow,
        dashed: l.dashed,
        arrow: l.arrow,
        start: l.start,
        end: l.end,
        ..Default::default()
    }
}

/// A line drawn in `style` between two ends (shape, table row). One from a
/// table's column to another table's column with no ends picked yet says
/// "many to one", as a column that refers to another usually does.
pub(crate) fn styled_line(
    id: u64,
    from: (u64, u32),
    to: (u64, u32),
    a: [f32; 2],
    b: [f32; 2],
    color: [u8; 3],
    style: WbLineStyle,
) -> WbLine {
    let mut l = WbLine {
        id,
        from: from.0,
        from_row: from.1,
        to: to.0,
        to_row: to.1,
        a,
        b,
        color,
        elbow: style.elbow,
        dashed: style.dashed,
        arrow: style.arrow,
        start: style.start.to_string(),
        end: style.end.to_string(),
        ..Default::default()
    };
    if from.1 > 0 && to.1 > 0 && style.start.is_empty() && style.end.is_empty() {
        l.start = "many".into();
        l.end = "one".into();
        l.arrow = false;
    }
    l
}

// The fields of a shape (SH_*) and of a line (LN_*) an undo step can put
// back. Their words never are: the text typed since stays (typing isn't a
// step of its own).
pub(crate) const SH_POS: Fields = 1;
pub(crate) const SH_SIZE: Fields = 1 << 1;
pub(crate) const SH_KIND: Fields = 1 << 2;
pub(crate) const SH_COLOR: Fields = 1 << 3;
pub(crate) const SH_FILLED: Fields = 1 << 4;
pub(crate) const SH_ALIGN: Fields = 1 << 5;
/// Where its two ends are.
pub(crate) const LN_ENDS: Fields = 1;
/// The shapes (and table rows) its ends are tied to.
pub(crate) const LN_TIES: Fields = 1 << 1;
pub(crate) const LN_COLOR: Fields = 1 << 2;
pub(crate) const LN_ELBOW: Fields = 1 << 3;
pub(crate) const LN_DASHED: Fields = 1 << 4;
pub(crate) const LN_ARROW: Fields = 1 << 5;
/// How it starts and ends.
pub(crate) const LN_CAPS: Fields = 1 << 6;

/// The fields that differ between two versions of a shape.
pub(crate) fn shape_fields(a: &WbShape, b: &WbShape) -> Fields {
    [
        (a.pos != b.pos, SH_POS),
        (a.size != b.size, SH_SIZE),
        (a.kind != b.kind, SH_KIND),
        (a.color != b.color, SH_COLOR),
        (a.filled != b.filled, SH_FILLED),
        (a.align != b.align, SH_ALIGN),
    ]
    .into_iter()
    .filter(|(d, _)| *d)
    .fold(0, |f, (_, bit)| f | bit)
}

/// Fields `f` of `from` into `s`; the rest of `s` stays.
fn put_shape_fields(s: &mut WbShape, from: &WbShape, f: Fields) {
    if f & SH_POS != 0 {
        s.pos = from.pos;
    }
    if f & SH_SIZE != 0 {
        s.size = from.size;
    }
    if f & SH_KIND != 0 {
        s.kind = from.kind.clone();
    }
    if f & SH_COLOR != 0 {
        s.color = from.color;
    }
    if f & SH_FILLED != 0 {
        s.filled = from.filled;
    }
    if f & SH_ALIGN != 0 {
        s.align = from.align.clone();
    }
}

/// The fields that differ between two versions of a line.
pub(crate) fn line_fields(a: &WbLine, b: &WbLine) -> Fields {
    [
        (a.a != b.a || a.b != b.b, LN_ENDS),
        (
            (a.from, a.to, a.from_row, a.to_row) != (b.from, b.to, b.from_row, b.to_row),
            LN_TIES,
        ),
        (a.color != b.color, LN_COLOR),
        (a.elbow != b.elbow, LN_ELBOW),
        (a.dashed != b.dashed, LN_DASHED),
        (a.arrow != b.arrow, LN_ARROW),
        (a.start != b.start || a.end != b.end, LN_CAPS),
    ]
    .into_iter()
    .filter(|(d, _)| *d)
    .fold(0, |f, (_, bit)| f | bit)
}

/// Fields `f` of `from` into `l`; the rest of `l` stays.
fn put_line_fields(l: &mut WbLine, from: &WbLine, f: Fields) {
    if f & LN_ENDS != 0 {
        (l.a, l.b) = (from.a, from.b);
    }
    if f & LN_TIES != 0 {
        (l.from, l.to, l.from_row, l.to_row) = (from.from, from.to, from.from_row, from.to_row);
    }
    if f & LN_COLOR != 0 {
        l.color = from.color;
    }
    if f & LN_ELBOW != 0 {
        l.elbow = from.elbow;
    }
    if f & LN_DASHED != 0 {
        l.dashed = from.dashed;
    }
    if f & LN_ARROW != 0 {
        l.arrow = from.arrow;
    }
    if f & LN_CAPS != 0 {
        l.start = from.start.clone();
        l.end = from.end.clone();
    }
}

/// Takes back one of the shape and line steps on `wb`, giving the step that
/// puts it back again, or None when nothing changed. By id, like the rest of
/// the board's Undo: what a teammate changed or took away meanwhile is left
/// alone.
pub(crate) fn undo_shapes(wb: &mut Whiteboard, op: WbUndo) -> Option<WbUndo> {
    match op {
        WbUndo::Added(shapes, lines) => {
            // each kept with its place at the moment it was taken out, so
            // putting them back in the opposite order lands each where it was
            let mut gone_s = Vec::new();
            while let Some(i) = wb.shapes.iter().position(|s| shapes.contains(&s.id)) {
                gone_s.push((i, wb.shapes.remove(i)));
            }
            let mut gone_l = Vec::new();
            while let Some(i) = wb.lines.iter().position(|l| lines.contains(&l.id)) {
                gone_l.push((i, wb.lines.remove(i)));
            }
            (!gone_s.is_empty() || !gone_l.is_empty()).then(|| WbUndo::Removed(gone_s, gone_l))
        }
        WbUndo::Removed(shapes, lines) => {
            let (mut back_s, mut back_l) = (Vec::new(), Vec::new());
            // put back in the opposite order they were taken out, so each
            // lands where it was
            for (i, s) in shapes.into_iter().rev() {
                if !wb.shapes.iter().any(|x| x.id == s.id) {
                    back_s.push(s.id);
                    wb.shapes.insert(i.min(wb.shapes.len()), s);
                }
            }
            for (i, l) in lines.into_iter().rev() {
                if !wb.lines.iter().any(|x| x.id == l.id) {
                    back_l.push(l.id);
                    wb.lines.insert(i.min(wb.lines.len()), l);
                }
            }
            (!back_s.is_empty() || !back_l.is_empty()).then(|| WbUndo::Added(back_s, back_l))
        }
        WbUndo::ShapeWas(old, f) => {
            let s = wb.shapes.iter_mut().find(|s| s.id == old.id)?;
            let now = s.clone();
            put_shape_fields(s, &old, f);
            Some(WbUndo::ShapeWas(now, f))
        }
        WbUndo::LineWas(old, f) => {
            let l = wb.lines.iter_mut().find(|l| l.id == old.id)?;
            let now = l.clone();
            put_line_fields(l, &old, f);
            Some(WbUndo::LineWas(now, f))
        }
        WbUndo::NoteResized(id, size) => {
            let n = wb.notes.iter_mut().find(|n| n.id == id)?;
            Some(WbUndo::NoteResized(
                id,
                std::mem::replace(&mut n.size, size),
            ))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(id: u64, kind: &str, pos: [f32; 2]) -> WbShape {
        WbShape {
            id,
            kind: kind.into(),
            pos,
            size: [160.0, 80.0],
            ..Default::default()
        }
    }

    /// The saved kind strings read back as the same kind; one from a newer
    /// app is drawn as a rectangle and stays as it was in the file.
    #[test]
    fn shape_kinds_keep_their_saved_strings() {
        for (k, _, _) in SHAPE_KINDS {
            assert_eq!(ShapeKind::of(k.key()), k);
        }
        let s = shape(1, "hexagon", [0.0, 0.0]);
        assert_eq!(s.shape_kind(), ShapeKind::Rect);
        assert_eq!(s.kind, "hexagon");
    }

    /// A line meets a shape at the middle of its top, right, bottom or left,
    /// whatever its kind and wherever the other end is. It met the outline
    /// wherever the way between the two middles crossed it.
    #[test]
    fn a_line_meets_a_shape_at_the_middle_of_a_side() {
        let a = shape(1, "rect", [0.0, 0.0]);
        let mut l = WbLine {
            from: 1,
            to: 2,
            ..Default::default()
        };
        let ends = |l: &WbLine, b: &WbShape| {
            let p = line_path(l, &[a.clone(), b.clone()]);
            (p[0], p[p.len() - 1])
        };
        for kind in ["rect", "pill", "diamond", "ellipse", "text"] {
            // below and off to the right: bottom to top
            let b = shape(2, kind, [300.0, 200.0]);
            for elbow in [false, true] {
                l.elbow = elbow;
                assert_eq!(ends(&l, &b), (pos2(80.0, 80.0), pos2(380.0, 200.0)));
            }
            // beside and a little lower: right to left
            let b = shape(2, kind, [300.0, 40.0]);
            for elbow in [false, true] {
                l.elbow = elbow;
                assert_eq!(ends(&l, &b), (pos2(160.0, 40.0), pos2(300.0, 80.0)));
            }
            // above and to the left: top to bottom
            let b = shape(2, kind, [-250.0, -200.0]);
            l.elbow = false;
            assert_eq!(ends(&l, &b), (pos2(80.0, 0.0), pos2(-170.0, -120.0)));
        }
        // a loose end meets the side facing it
        let loose = |at: [f32; 2]| {
            let l = WbLine {
                from: 1,
                b: at,
                ..Default::default()
            };
            line_path(&l, &[a.clone()])[0]
        };
        assert_eq!(loose([400.0, 60.0]), pos2(160.0, 40.0));
        assert_eq!(loose([-200.0, 30.0]), pos2(0.0, 40.0));
        assert_eq!(loose([90.0, 300.0]), pos2(80.0, 80.0));
        assert_eq!(loose([60.0, -300.0]), pos2(80.0, 0.0));
    }
}
