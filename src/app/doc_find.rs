// Find in a doc's page (Cmd+F): the bar over the page is the one a
// conversation has (chat.rs `find_bar`).
//
// It finds the words as the page shows them, in View and in Edit: in the
// title, the text, lists, tables and code, also across bold or a link. The
// hits are stretches of the title or the body, in characters. The page is
// drawn as ever, and the words found are painted over it where they were
// laid out, so lighting them up moves nothing.

use super::chat::{find_bar, find_spans, FOUND_AT_BG, FOUND_BG, FOUND_TEXT};
use super::docs::{inline_spans, line_kinds, table_cells, LineKind, Span};
use super::*;
use egui::{Galley, Pos2};
use std::borrow::Cow;
use std::rc::Rc;
use std::sync::Arc;

/// Words found: characters `a..b` of the title, or of the body.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Hit {
    pub title: bool,
    pub a: usize,
    pub b: usize,
}

impl Hit {
    /// Its place on the page: the title comes before the body.
    fn place(&self) -> (bool, usize) {
        (!self.title, self.a)
    }
}

/// The find bar of the open doc's page (not saved).
#[derive(Default)]
pub(super) struct DocFind {
    /// The page it is open on, and what is typed in it.
    pub open: Option<(u64, String)>,
    hits: Rc<Vec<Hit>>,
    /// Which of `hits` it is at.
    at: Option<usize>,
    /// What `hits` were found for: the page's text and mode, and the words.
    key: Option<u64>,
    words: String,
    /// Where finding starts from: where the page was scrolled to when the
    /// bar opened, then the hit gone to.
    from: (bool, usize),
    /// `from` is still to be taken from what is in sight.
    from_sight: bool,
    /// The hit it is at still has to be brought into sight.
    reveal: bool,
}

impl DocFind {
    /// The hit the bar is at.
    fn current(&self) -> Option<Hit> {
        self.hits.get(self.at?).copied()
    }

    /// New hits for the words `q`. Other words go to the first hit from
    /// where the page is; the same ones stay at the hit they were at (the
    /// page was written in, or View and Edit switched).
    fn set(&mut self, hits: Vec<Hit>, q: &str) {
        let same = self.words == q;
        let kept = self.at.filter(|_| same && hits.len() == self.hits.len());
        let next = || hits.iter().position(|h| h.place() >= self.from);
        self.at = if hits.is_empty() {
            None
        } else {
            kept.or_else(next).or(Some(0))
        };
        self.hits = Rc::new(hits);
        if !same {
            self.words = q.to_string();
            self.reveal = true;
        } else if let Some(h) = self.current().filter(|_| kept.is_some()) {
            self.from = h.place();
        }
    }

    /// To the next hit (1) or the one before (-1), round past either end.
    fn step(&mut self, by: isize) {
        let n = self.hits.len() as isize;
        if let Some(i) = self.at.filter(|_| n > 0) {
            self.at = Some((i as isize + by).rem_euclid(n) as usize);
            self.reveal = true;
            if let Some(h) = self.current() {
                self.from = h.place();
            }
        }
    }
}

/// A part of a laid-out text: `shown` characters of it from `skip` are the
/// `len` characters of the body from `start`. A task link shows the task's
/// name for its "[task:ID]" (`whole`): found as one piece.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Part {
    skip: usize,
    shown: usize,
    start: usize,
    len: usize,
    whole: bool,
}

/// A text of the page as it was laid out, and what of the body it shows.
pub(super) struct Drawn {
    galley: Arc<Galley>,
    pos: Pos2,
    parts: Vec<Part>,
}

impl Drawn {
    /// A text that is the body's (or the title's) own from character `start`.
    pub fn plain(galley: Arc<Galley>, pos: Pos2, start: usize) -> Drawn {
        let n = galley.job.text.chars().count();
        let part = Part {
            skip: 0,
            shown: n,
            start,
            len: n,
            whole: false,
        };
        Drawn {
            galley,
            pos,
            parts: vec![part],
        }
    }

    /// The characters of the laid-out text that show `h`.
    fn shows(&self, h: &Hit) -> impl Iterator<Item = (usize, usize)> + '_ {
        let h = *h;
        self.parts.iter().filter_map(move |p| {
            let (lo, hi) = (h.a.max(p.start), h.b.min(p.start + p.len));
            (lo < hi).then(|| {
                if p.whole {
                    (p.skip, p.skip + p.shown)
                } else {
                    (p.skip + lo - p.start, p.skip + hi - p.start)
                }
            })
        })
    }

    /// Where `h` is on screen: each row it is on and the rect there.
    fn rects(&self, h: &Hit) -> Vec<(usize, Rect)> {
        let mut out = vec![];
        for (a, b) in self.shows(h) {
            let mut at = 0;
            for (i, row) in self.galley.rows.iter().enumerate() {
                if at >= b {
                    break;
                }
                let (lo, hi) = (a.max(at), b.min(at + row.char_count_excluding_newline()));
                if lo < hi {
                    let r = Rect::from_min_max(
                        pos2(row.x_offset(lo - at), row.min_y()),
                        pos2(row.x_offset(hi - at), row.max_y()),
                    );
                    out.push((i, r.translate(self.pos.to_vec2())));
                }
                at += row.char_count_including_newline();
            }
        }
        out
    }

    /// Row `i` alone, its letters without what is drawn behind them (code's
    /// shade covered the colour of a word found in it).
    fn letters(&self, i: usize) -> Galley {
        let mut row = self.galley.rows[i].clone();
        let letters = row.visuals.glyph_vertex_range.clone();
        for (k, v) in row.visuals.mesh.vertices.iter_mut().enumerate() {
            if !letters.contains(&k) {
                v.color = Color32::TRANSPARENT;
            }
        }
        Galley {
            job: self.galley.job.clone(),
            elided: self.galley.elided,
            rect: self.galley.rect,
            mesh_bounds: self.galley.mesh_bounds,
            num_vertices: row.visuals.mesh.vertices.len(),
            num_indices: row.visuals.mesh.indices.len(),
            pixels_per_point: self.galley.pixels_per_point,
            rows: vec![row],
        }
    }

    /// The characters of the body in its rows between `top` and `bottom`.
    fn in_sight(&self, top: f32, bottom: f32) -> Option<(usize, usize)> {
        let mut at = 0;
        let mut seen: Option<(usize, usize)> = None;
        for row in &self.galley.rows {
            let next = at + row.char_count_including_newline();
            if self.pos.y + row.max_y() > top && self.pos.y + row.min_y() < bottom {
                seen = Some((seen.map_or(at, |s| s.0), next));
            }
            at = next;
        }
        let (lo, hi) = seen?;
        let mut out: Option<(usize, usize)> = None;
        for p in &self.parts {
            if p.skip >= hi || p.skip + p.shown <= lo {
                continue;
            }
            let (a, b) = if p.whole {
                (p.start, p.start + p.len)
            } else {
                (
                    p.start + lo.saturating_sub(p.skip),
                    p.start + (hi - p.skip).min(p.shown),
                )
            };
            out = Some(out.map_or((a, b), |o| (o.0.min(a), o.1.max(b))));
        }
        out
    }
}

thread_local! {
    /// The links, task links and table cells drawn while a page with its
    /// find bar open is read (None: nothing is kept). Its plain runs are
    /// docs.rs `MdRun`s.
    static DRAWN: std::cell::RefCell<Option<Vec<Drawn>>> = const { std::cell::RefCell::new(None) };
}

/// Starts keeping what `note` is told, when `on`.
pub(super) fn note_start(on: bool) {
    DRAWN.with(|d| *d.borrow_mut() = on.then(Vec::new));
}

/// What was noted since `note_start`, and no more kept.
pub(super) fn note_take() -> Vec<Drawn> {
    DRAWN.with(|d| d.borrow_mut().take()).unwrap_or_default()
}

/// Whether what is drawn is being kept.
pub(super) fn noting() -> bool {
    DRAWN.with(|d| d.borrow().is_some())
}

/// Keeps a text of the page laid out as `galley` at `pos`.
pub(super) fn note(galley: &Arc<Galley>, pos: Pos2, parts: Vec<Part>) {
    DRAWN.with(|d| {
        if let Some(v) = d.borrow_mut().as_mut() {
            v.push(Drawn {
                galley: galley.clone(),
                pos,
                parts,
            });
        }
    });
}

/// Keeps a link's text, the body's own from `start`.
pub(super) fn note_plain(galley: &Arc<Galley>, pos: Pos2, start: usize) {
    note(galley, pos, Drawn::plain(galley.clone(), pos, start).parts);
}

/// Keeps a task link's text, shown for `len` characters from `start`.
pub(super) fn note_whole(galley: &Arc<Galley>, pos: Pos2, start: usize, len: usize) {
    let part = Part {
        skip: 0,
        shown: galley.job.text.chars().count(),
        start,
        len,
        whole: true,
    };
    note(galley, pos, vec![part]);
}

/// A piece of the text a line shows, and the characters of the body it is.
struct Piece<'a> {
    text: Cow<'a, str>,
    start: usize,
    len: usize,
    whole: bool,
}

/// The character of the body `part` (a slice of `line`) starts at, when
/// `line` starts at `line_start`.
pub(super) fn char_at(line: &str, line_start: usize, part: &str) -> Option<usize> {
    let off = (part.as_ptr() as usize).checked_sub(line.as_ptr() as usize)?;
    (off <= line.len() && line.is_char_boundary(off))
        .then(|| line_start + line[..off].chars().count())
}

/// `s` (a part of `line`) as it shows: without its Markdown marks.
fn inline_pieces<'a>(s: &'a str, line: &'a str, line_start: usize, out: &mut Vec<Piece<'a>>) {
    for (span, text) in inline_spans(s) {
        if span == Span::Marker {
            continue;
        }
        // a link or `code` inside **bold** shows without its marks too
        if matches!(span, Span::Bold | Span::Italic | Span::Strike | Span::Link) {
            inline_pieces(text, line, line_start, out);
            continue;
        }
        if let Some(start) = char_at(line, line_start, text) {
            out.push(Piece {
                text: text.into(),
                start,
                len: text.chars().count(),
                whole: false,
            });
        }
    }
}

/// A table cell (a part of `line`) as it shows, and the parts of the body
/// its text is.
pub(super) fn cell_text(cell: &str, line: &str, line_start: usize) -> (String, Vec<Part>) {
    let mut pieces = vec![];
    inline_pieces(cell, line, line_start, &mut pieces);
    let mut text = String::new();
    let mut parts = vec![];
    let mut skip = 0;
    for p in pieces {
        text.push_str(&p.text);
        parts.push(Part {
            skip,
            shown: p.len,
            start: p.start,
            len: p.len,
            whole: false,
        });
        skip += p.len;
    }
    (text, parts)
}

/// The texts `body` shows, one for each line or table cell: words are found
/// within one of them. `task_name` is for View, which shows a task link as
/// the task's name; Edit shows it, and a code block's fence, as written.
fn shown_texts<'a>(
    body: &'a str,
    task_name: Option<&dyn Fn(u64) -> String>,
) -> Vec<Vec<Piece<'a>>> {
    let mut out = vec![];
    for (line, (kind, start, pre)) in body.split('\n').zip(line_kinds(body)) {
        let mut pieces = vec![];
        match kind {
            LineKind::Divider => continue,
            LineKind::Fence if task_name.is_some() => continue,
            LineKind::Fence | LineKind::Code => pieces.push(Piece {
                text: line.into(),
                start,
                len: line.chars().count(),
                whole: false,
            }),
            LineKind::Table => {
                let (cells, rule) = table_cells(line);
                if !rule {
                    for c in cells {
                        let mut cell = vec![];
                        inline_pieces(c, line, start, &mut cell);
                        out.push(cell);
                    }
                }
                continue;
            }
            _ => {
                let from = line.char_indices().nth(pre).map_or(line.len(), |c| c.0);
                let mut s = &line[from..];
                if let Some(name) = task_name {
                    // a box drawn for an older checklist line
                    if matches!(kind, LineKind::Plain | LineKind::Heading(_)) {
                        for mark in ["[ ] ", "[x] ", "[X] "] {
                            if let Some(r) = s.strip_prefix(mark) {
                                s = r;
                                break;
                            }
                        }
                    }
                    while let Some(i) = s.find("[task:") {
                        let Some(j) = s[i..].find(']') else { break };
                        inline_pieces(&s[..i], line, start, &mut pieces);
                        let link = &s[i..i + j + 1];
                        pieces.push(Piece {
                            text: name(link[6..j].parse().unwrap_or(0)).into(),
                            start: char_at(line, start, link).unwrap_or(start),
                            len: link.chars().count(),
                            whole: true,
                        });
                        s = &s[i + j + 1..];
                    }
                }
                inline_pieces(s, line, start, &mut pieces);
            }
        }
        out.push(pieces);
    }
    out
}

/// Every place `words` are on the page, from its title down, whatever the
/// case of their letters. `task_name`: as for `shown_texts`.
pub(super) fn find_in_page(
    title: &str,
    body: &str,
    words: &str,
    task_name: Option<&dyn Fn(u64) -> String>,
) -> Vec<Hit> {
    let q = words.to_lowercase();
    if q.trim().is_empty() {
        return vec![];
    }
    let mut out: Vec<Hit> = find_spans(title, &q)
        .into_iter()
        .map(|(a, b)| Hit {
            title: true,
            a: title[..a].chars().count(),
            b: title[..b].chars().count(),
        })
        .collect();
    for pieces in shown_texts(body, task_name) {
        let text: String = pieces.iter().map(|p| &*p.text).collect();
        // the body's character at byte `at` of `text`; `end`: just after it
        let place = |at: usize, end: bool| -> usize {
            let mut from = 0;
            for p in &pieces {
                let to = from + p.text.len();
                if at < to || (end && at == to) {
                    return match (p.whole, end) {
                        (true, false) => p.start,
                        (true, true) => p.start + p.len,
                        _ => p.start + p.text[..at - from].chars().count(),
                    };
                }
                from = to;
            }
            0
        };
        for (a, b) in find_spans(&text, &q) {
            let h = Hit {
                title: false,
                a: place(a, false),
                b: place(b, true),
            };
            // twice in one task's name: the link is found once
            if out.last() != Some(&h) {
                out.push(h);
            }
        }
    }
    out
}

impl App {
    /// Cmd+F on a page, and its find bar while it is open: to be called
    /// where the bar goes, over the page. Gives back the room it took.
    pub(super) fn doc_find_bar(&mut self, ui: &mut Ui, idx: usize) -> f32 {
        let did = self.data.docs[idx].id;
        // another page opened: the bar was for the one left
        if self.doc_find.open.as_ref().is_some_and(|o| o.0 != did) {
            self.doc_find = DocFind::default();
        }
        let id = egui::Id::new(("doc_find", did));
        // not under a dialog or the task window (a page in a window of its
        // own has neither over it)
        let free = self.in_popout()
            || (self.modal.is_none()
                && self.palette.is_none()
                && self.open_task.is_none()
                && self.viewer.is_none()
                && self.file_view.is_none()
                && self.quick_add.is_none());
        if free && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::F)) {
            // the cursor in the bar, its words selected so typing replaces them
            let f = &mut self.doc_find;
            let (_, q) = f.open.get_or_insert_with(|| (did, String::new()));
            let mut st = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
            st.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                egui::text::CCursor::new(0),
                egui::text::CCursor::new(q.chars().count()),
            )));
            st.store(ui.ctx(), id);
            ui.memory_mut(|m| m.request_focus(id));
            f.from_sight = true;
        }
        if self.doc_find.open.is_none() {
            return 0.0;
        }
        self.doc_find_words(idx);
        let t = self.t();
        let top = ui.cursor().top();
        let f = &mut self.doc_find;
        let Some((_, mut q)) = f.open.take() else {
            return 0.0;
        };
        let was = q.clone();
        let count = (!q.trim().is_empty()).then_some((f.at, f.hits.len()));
        let (step, close) = ui
            .horizontal(|ui| find_bar(ui, &t, id, &mut q, count, tr("Find in this page"), None))
            .inner;
        ui.add_space(6.0);
        if close {
            *f = DocFind::default();
            // that Escape was for the bar, not for a comment's card too
            ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
            ui.ctx().request_repaint();
            return ui.cursor().top() - top;
        }
        let typed = q != was;
        f.open = Some((did, q));
        if let Some(s) = step {
            f.step(s);
        }
        if typed {
            self.doc_find_words(idx);
        }
        if typed || step.is_some() {
            // the count in the bar was drawn before
            ui.ctx().request_repaint();
        }
        ui.cursor().top() - top
    }

    /// Finds the bar's words again when they, the page or its mode changed.
    fn doc_find_words(&mut self, idx: usize) {
        use std::hash::{Hash, Hasher};
        let Some((_, q)) = self.doc_find.open.clone() else {
            return;
        };
        let d = &self.data.docs[idx];
        let view = self.doc_preview;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (&d.title, &d.body, &q, view).hash(&mut h);
        // (the tasks a page links to can be renamed: found anew each time)
        let names = view && d.body.contains("[task:");
        let key = (!names).then(|| h.finish());
        if key.is_some() && key == self.doc_find.key {
            return;
        }
        let name: &dyn Fn(u64) -> String = &|id| self.linked_task_name(id);
        let hits = find_in_page(&d.title, &d.body, &q, view.then_some(name));
        self.doc_find.key = key;
        self.doc_find.set(hits, &q);
    }

    /// The line of the body the bar is going to, which has to be laid out
    /// to be scrolled to even when it is out of sight.
    pub(super) fn doc_find_line(&self, idx: usize) -> Option<usize> {
        let f = &self.doc_find;
        let h = f.current().filter(|h| f.reveal && !h.title)?;
        let before = self.data.docs[idx].body.chars().take(h.a);
        Some(before.filter(|c| *c == '\n').count())
    }

    /// After the page is drawn: lights up the words found on the title and
    /// the body (as drawn), and brings the one the bar is at into sight.
    pub(super) fn doc_find_paint(&mut self, ui: &mut Ui, title: &Drawn, body: &[Drawn]) {
        let f = &mut self.doc_find;
        if f.open.is_none() {
            return;
        }
        let clip = ui.clip_rect();
        let on_title = title.pos.y + title.galley.size().y > clip.top();
        if std::mem::take(&mut f.from_sight) {
            let first = body
                .iter()
                .filter_map(|d| d.in_sight(clip.top(), clip.bottom()))
                .map(|s| s.0)
                .min();
            f.from = if on_title {
                (false, 0)
            } else {
                (true, first.unwrap_or(0))
            };
        }
        let light = |d: &Drawn, of_title: bool| {
            let Some((lo, hi)) = d.in_sight(clip.top(), clip.bottom()) else {
                return;
            };
            // the hits are in the page's order, the title's first: the ones
            // in sight
            let n = f.hits.partition_point(|h| h.title);
            let (base, hits) = if of_title {
                (0, &f.hits[..n])
            } else {
                (n, &f.hits[n..])
            };
            let from = hits.partition_point(|h| h.b <= lo);
            for (i, h) in hits.iter().enumerate().skip(from) {
                if h.a >= hi {
                    break;
                }
                let fill = if f.at == Some(base + i) {
                    FOUND_AT_BG
                } else {
                    FOUND_BG
                };
                for (row, r) in d.rects(h) {
                    if !clip.intersects(r) {
                        continue;
                    }
                    ui.painter().rect_filled(r, 0.0, fill);
                    // the words again on it, dark in both themes
                    ui.painter().with_clip_rect(r.intersect(clip)).add(
                        egui::epaint::TextShape::new(d.pos, Arc::new(d.letters(row)), FOUND_TEXT)
                            .with_override_text_color(FOUND_TEXT),
                    );
                }
            }
        };
        light(title, true);
        for d in body {
            light(d, false);
        }
        if std::mem::take(&mut f.reveal) {
            if let Some(h) = f.current() {
                let drawn = if h.title {
                    std::slice::from_ref(title)
                } else {
                    body
                };
                let rect = drawn
                    .iter()
                    .flat_map(|d| d.rects(&h))
                    .map(|(_, r)| r)
                    .reduce(|a, b| a.union(b));
                if let Some(r) =
                    rect.filter(|r| r.top() < clip.top() + 8.0 || r.bottom() > clip.bottom() - 8.0)
                {
                    ui.scroll_to_rect(r, Some(Align::Center));
                }
            }
        }
    }
}
