// Pictures and PDFs on a whiteboard, to talk over and draw on (in a huddle,
// say). A picture is an "image" shape (`WbShape::file`): it moves, resizes
// (keeping its shape), joins lines, goes with Undo and syncs like any
// other shape, and its file is fetched and cached like a chat picture
// (files.rs). It is drawn under the pen strokes, so what is drawn over it
// shows. A PDF goes on as one picture per page, drawn on a worker thread.
//
// Pictures come from the tool bar's button (the file picker), from files
// dropped on the board and from a picture or files pasted with Cmd+V. Each
// lot is laid out from where it was dropped (or the middle of the view),
// left to right, PER_ROW to a row.

use super::whiteboard::{WbUndo, WB_COLORS};
use super::*;
use crate::app::files::{Pending, Remote, Transfer, FULL, GALLERY, THUMB};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};

/// The most room a picture takes on the board when it goes on (board
/// units); a smaller one keeps its own size.
const PICTURE_FIT: f32 = 480.0;
/// A PDF page's room: a little more, so its words can be read.
const PAGE_FIT: f32 = 560.0;
/// How wide a PDF page is drawn (pixels): sharp at twice its size on a
/// Retina screen.
const PAGE_PX: u32 = 1600;
/// The most pages of one PDF put on a board.
pub(crate) const MAX_PAGES: usize = 30;
/// Pictures in a row before the next row starts.
const PER_ROW: usize = 5;
/// Space between pictures added together.
const SPACING: f32 = 24.0;

/// Where the pictures added together go on their board.
struct Lot {
    wid: u64,
    /// The middle of the first picture.
    anchor: [f32; 2],
    /// The next picture's top left corner (None before the first).
    next: Option<[f32; 2]>,
    /// Where rows start, and how tall the row so far is.
    left: f32,
    row_h: f32,
    in_row: usize,
}

/// A PDF's pages, as the worker thread draws them.
enum PageMsg {
    Page {
        lot: u64,
        png: Vec<u8>,
        name: String,
    },
    /// The PDF is done: whether pages were left out (past MAX_PAGES), or
    /// why it couldn't be read.
    Done {
        lot: u64,
        cut: bool,
        error: Option<String>,
    },
}

/// A file being checked and copied for a board.
struct Waiting {
    lot: u64,
    file: Pending,
    /// A PDF's page (it goes on a little larger).
    page: bool,
}

/// Pictures on their way onto a board.
pub(in crate::app) struct WbAdding {
    lots: HashMap<u64, Lot>,
    next_lot: u64,
    /// Files being checked and copied into the cache.
    waiting: Vec<Waiting>,
    /// PDFs still being drawn, by lot.
    drawing: HashMap<u64, usize>,
    to_ui: Sender<PageMsg>,
    from_worker: Receiver<PageMsg>,
}

impl Default for WbAdding {
    fn default() -> Self {
        let (to_ui, from_worker) = channel();
        WbAdding {
            lots: HashMap::new(),
            next_lot: 1,
            waiting: vec![],
            drawing: HashMap::new(),
            to_ui,
            from_worker,
        }
    }
}

impl WbAdding {
    /// Something is still on its way (the board is drawn again soon).
    pub fn busy(&self) -> bool {
        !self.waiting.is_empty() || !self.drawing.is_empty()
    }
}

/// What a file dropped or chosen for a board is.
#[derive(Debug, PartialEq)]
enum BoardFile {
    Picture,
    Pdf,
    Other,
}

fn board_file(path: &std::path::Path) -> BoardFile {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    if ext == "pdf" {
        BoardFile::Pdf
    } else if crate::media::IMAGE_EXTS.contains(&ext.as_str()) {
        BoardFile::Picture
    } else {
        BoardFile::Other
    }
}

/// How big a picture `w` x `h` pixels goes on the board: no larger than
/// `fit` either way, and no smaller than it is (at one board unit a pixel).
pub(crate) fn picture_size(w: u32, h: u32, fit: f32) -> [f32; 2] {
    if w == 0 || h == 0 {
        return [fit * 0.6, fit * 0.45];
    }
    let (w, h) = (w as f32, h as f32);
    let k = (fit / w.max(h)).min(1.0);
    [(w * k).max(24.0), (h * k).max(24.0)]
}

/// The decoded size to show a picture `px` pixels wide on screen at.
fn decode_size(px: f32) -> u32 {
    if px <= GALLERY as f32 {
        GALLERY
    } else if px <= THUMB as f32 {
        THUMB
    } else {
        FULL
    }
}

/// The attachment a picture on a board stands for, to fetch and show it.
pub(crate) fn shape_attachment(s: &WbShape) -> Attachment {
    Attachment {
        file: s.file.clone(),
        name: s.text.clone(),
        kind: crate::media::MediaKind::Image,
        ..Default::default()
    }
}

/// Draws each page of the PDF at `path` and sends it to the board's lot.
fn draw_pdf(path: PathBuf, lot: u64, to: Sender<PageMsg>) {
    let stem = path
        .file_stem()
        .map(|s| crate::hangul::compose(&s.to_string_lossy()).into_owned())
        .unwrap_or_else(|| "PDF".into());
    let doc = match crate::preview::PageDoc::open(&path, crate::preview::Kind::Pdf) {
        Ok(d) => d,
        Err(e) => {
            let _ = to.send(PageMsg::Done {
                lot,
                cut: false,
                error: Some(e),
            });
            return;
        }
    };
    let mut sent = 0;
    let mut cut = false;
    for i in 0.. {
        let Some(page) = doc.page(i, PAGE_PX) else {
            break;
        };
        if i >= MAX_PAGES {
            cut = true;
            break;
        }
        let Some(png) = crate::media::png_of(page.w, page.h, &page.px) else {
            break;
        };
        let name = format!("{} {}.png", stem, i + 1);
        if to.send(PageMsg::Page { lot, png, name }).is_err() {
            return;
        }
        sent += 1;
    }
    let _ = to.send(PageMsg::Done {
        lot,
        cut,
        error: (sent == 0).then(|| "This PDF has no pages that can be shown.".to_string()),
    });
}

impl App {
    /// Puts pictures and PDFs on board `wid`, laid out from `at` (board
    /// units; else the middle of the view). Anything else is left out, and
    /// a note says so.
    pub(crate) fn wb_add_files(&mut self, wid: u64, paths: Vec<PathBuf>, at: Option<[f32; 2]>) {
        let lot = self.wb_new_lot(wid, at);
        let remote = self.media_remote();
        let mut others = 0;
        for path in paths {
            match board_file(&path) {
                BoardFile::Picture => {
                    let file = self.files.add(Some(path), None, &remote);
                    self.wb_adding.waiting.push(Waiting {
                        lot,
                        file,
                        page: false,
                    });
                }
                BoardFile::Pdf => {
                    *self.wb_adding.drawing.entry(lot).or_default() += 1;
                    let to = self.wb_adding.to_ui.clone();
                    let _ = std::thread::Builder::new()
                        .name("workboard-pdf".into())
                        .spawn(move || draw_pdf(path, lot, to));
                }
                BoardFile::Other => others += 1,
            }
        }
        if others > 0 {
            self.toast(tr("Only pictures and PDFs can go on a whiteboard."));
        }
        self.wb_drop_lot_if_done(lot);
    }

    /// Puts a pasted picture (PNG bytes) on board `wid` at the middle of
    /// the view.
    pub(crate) fn wb_add_png(&mut self, wid: u64, png: Vec<u8>) {
        let lot = self.wb_new_lot(wid, None);
        let remote = self.media_remote();
        let file = self.files.add(None, Some(png), &remote);
        self.wb_adding.waiting.push(Waiting {
            lot,
            file,
            page: false,
        });
    }

    fn wb_new_lot(&mut self, wid: u64, at: Option<[f32; 2]>) -> u64 {
        let anchor = at
            .or_else(|| self.sweep.wb.center.get(&wid).copied())
            .unwrap_or([300.0, 200.0]);
        let id = self.wb_adding.next_lot;
        self.wb_adding.next_lot += 1;
        self.wb_adding.lots.insert(
            id,
            Lot {
                wid,
                anchor,
                next: None,
                left: 0.0,
                row_h: 0.0,
                in_row: 0,
            },
        );
        id
    }

    /// A lot with nothing more on its way is let go.
    fn wb_drop_lot_if_done(&mut self, lot: u64) {
        let a = &mut self.wb_adding;
        if !a.drawing.contains_key(&lot) && !a.waiting.iter().any(|w| w.lot == lot) {
            a.lots.remove(&lot);
        }
    }

    /// Once a frame (files_tick): the PDF pages drawn since go to be
    /// checked and copied like any picture.
    pub(crate) fn wb_adding_tick(&mut self) {
        let msgs: Vec<PageMsg> = self.wb_adding.from_worker.try_iter().collect();
        if msgs.is_empty() {
            return;
        }
        let remote = self.media_remote();
        for m in msgs {
            match m {
                PageMsg::Page { lot, png, name } => {
                    let file = self.files.add_bytes(png, &name, &remote);
                    self.wb_adding.waiting.push(Waiting {
                        lot,
                        file,
                        page: true,
                    });
                }
                PageMsg::Done { lot, cut, error } => {
                    let left = self.wb_adding.drawing.get_mut(&lot).map(|n| {
                        *n -= 1;
                        *n
                    });
                    if left == Some(0) {
                        self.wb_adding.drawing.remove(&lot);
                    }
                    if let Some(e) = error {
                        self.toast(App::error_text(&e));
                    } else if cut {
                        self.toast(trf!(
                            "Only the first {} pages of a PDF go on a whiteboard.",
                            MAX_PAGES
                        ));
                    }
                    self.wb_drop_lot_if_done(lot);
                }
            }
        }
    }

    /// A file got ready (files_tick): one for a board goes up to the team
    /// and onto the board. Returns whether it was one.
    pub(in crate::app) fn wb_prepared(
        &mut self,
        local: u64,
        result: &Result<Attachment, String>,
        remote: &Remote,
    ) -> bool {
        let Some(i) = self
            .wb_adding
            .waiting
            .iter()
            .position(|w| w.file.local == local)
        else {
            return false;
        };
        let Waiting { lot, page, .. } = self.wb_adding.waiting.remove(i);
        match result {
            Ok(a) if a.kind == crate::media::MediaKind::Image => {
                // into the backlog too: tried again after a failure, carried
                // on after a restart, sent once there's a sign-in
                self.files.upload(a, remote);
                self.files.upload_soon(a, remote);
                self.wb_place(lot, a, page);
            }
            Ok(_) => self.toast(tr("Only pictures and PDFs can go on a whiteboard.")),
            Err(e) => self.toast(App::error_text(e)),
        }
        self.wb_drop_lot_if_done(lot);
        true
    }

    /// Puts a ready picture on its lot's board, next to the ones before it.
    fn wb_place(&mut self, lot: u64, a: &Attachment, page: bool) {
        let Some(l) = self.wb_adding.lots.get_mut(&lot) else {
            return;
        };
        let wid = l.wid;
        let Some(wi) = self.data.extra.whiteboards.iter().position(|w| w.id == wid) else {
            return;
        };
        let size = picture_size(a.w, a.h, if page { PAGE_FIT } else { PICTURE_FIT });
        let pos = match l.next {
            None => {
                let p = [l.anchor[0] - size[0] / 2.0, l.anchor[1] - size[1] / 2.0];
                l.left = p[0];
                p
            }
            Some(n) if l.in_row >= PER_ROW => {
                l.in_row = 0;
                let p = [l.left, n[1] + l.row_h + SPACING];
                l.row_h = 0.0;
                p
            }
            Some(n) => n,
        };
        l.next = Some([pos[0] + size[0] + SPACING, pos[1]]);
        l.row_h = l.row_h.max(size[1]);
        l.in_row += 1;
        let id = self.data.new_id();
        self.data.extra.whiteboards[wi].shapes.push(WbShape {
            id,
            kind: ShapeKind::Image.key().to_string(),
            pos,
            size,
            text: a.name.clone(),
            color: WB_COLORS[0],
            file: a.file.clone(),
            ..Default::default()
        });
        self.sweep.wb.did(wid, WbUndo::Added(vec![id], vec![]));
        self.close_wb_start(wid);
        self.dirty = true;
    }

    /// The board's pictures, under the pen strokes (so what is drawn on
    /// them shows), each decoded at about the size it is on screen.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn wb_paint_images(
        &self,
        ui: &Ui,
        p: &egui::Painter,
        t: &Theme,
        rect: Rect,
        origin: egui::Pos2,
        view: WbView,
        wi: usize,
    ) {
        if self.wb_adding.busy() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
        let ppp = ui.ctx().pixels_per_point();
        for s in &self.data.extra.whiteboards[wi].shapes {
            if s.shape_kind() != ShapeKind::Image {
                continue;
            }
            let r = Rect::from_min_size(
                view.to_screen(origin, s.pos),
                vec2(s.size[0], s.size[1]) * view.zoom,
            );
            if !r.intersects(rect) {
                continue;
            }
            let a = shape_attachment(s);
            let max = decode_size(r.width().max(r.height()) * ppp);
            self.files.want(&a, max);
            // a smaller one already decoded, while this size is
            let tex = [max, THUMB, GALLERY, FULL]
                .into_iter()
                .find_map(|m| self.files.texture(&a.file, m));
            match tex {
                Some(tex) => {
                    p.add(
                        egui::epaint::RectShape::filled(r, 0.0, Color32::WHITE).with_texture(
                            tex.id(),
                            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                        ),
                    );
                    p.rect_stroke(
                        r,
                        0.0,
                        Stroke::new(1.0_f32, t.border),
                        egui::StrokeKind::Outside,
                    );
                }
                None => {
                    p.rect_filled(r, 2.0, t.hover);
                    super::wb_shapes::paint_picture_icon(p, r.center(), t.text3);
                    let status = match self.files.state(&a.file) {
                        Some(Transfer::Down(f)) => trf!("Loading {}%", (f * 100.0) as u32),
                        Some(Transfer::Failed(e)) if !crate::app::files::waits_for_server(&e) => {
                            App::error_text(&e)
                        }
                        _ if self.files.broken(&a.file, max) => {
                            tr("Can't show this file").to_string()
                        }
                        _ => tr("Loading...").to_string(),
                    };
                    if r.height() > 60.0 {
                        p.with_clip_rect(r.intersect(rect)).text(
                            r.center() + vec2(0.0, 22.0),
                            Align2::CENTER_CENTER,
                            status,
                            FontId::proportional(12.0),
                            t.text3,
                        );
                    }
                }
            }
            // mine, still going up: how far
            if let Some(Transfer::Up(f)) = self.files.state(&a.file) {
                let bar = Rect::from_min_size(
                    pos2(r.left(), r.bottom() - 4.0),
                    vec2(r.width() * f.clamp(0.0, 1.0), 4.0),
                );
                p.rect_filled(bar.intersect(rect), 0.0, t.primary);
            }
        }
    }

    /// Files dropped on the board this frame go on it where they were let go.
    pub(crate) fn wb_take_dropped(
        &mut self,
        ui: &Ui,
        wid: u64,
        rect: Rect,
        origin: egui::Pos2,
        view: WbView,
    ) {
        let dropped: Vec<PathBuf> = ui.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        // over an open task they belong to the task (see task_window)
        if dropped.is_empty() || self.open_task.is_some() {
            return;
        }
        let at = crate::app::files::drag_pointer(ui.ctx())
            .filter(|p| rect.contains(*p))
            .map(|p| view.to_board(origin, p));
        self.wb_add_files(wid, dropped, at);
    }

    /// A Cmd+V on the board with a picture or files on the clipboard (a
    /// screenshot, say): onto the board open in the window last drawn.
    pub(crate) fn wb_paste_pictures(&mut self, p: crate::media::Pasted) {
        let Some(wid) = self.sweep.wb.pasting_into.take() else {
            return;
        };
        if !p.files.is_empty() {
            self.wb_add_files(wid, p.files, None);
        } else if let Some(png) = p.png {
            self.wb_add_png(wid, png);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_big_picture_is_fit_and_a_small_one_keeps_its_size() {
        assert_eq!(picture_size(4000, 3000, 480.0), [480.0, 360.0]);
        assert_eq!(picture_size(1000, 2000, 480.0), [240.0, 480.0]);
        assert_eq!(picture_size(200, 100, 480.0), [200.0, 100.0]);
        // a sliver still has something to take hold of
        assert_eq!(picture_size(4000, 10, 480.0), [480.0, 24.0]);
        assert_eq!(picture_size(0, 0, 480.0), [288.0, 216.0]);
    }

    #[test]
    fn only_pictures_and_pdfs_go_on_a_board() {
        use std::path::Path;
        assert_eq!(board_file(Path::new("a/Plan.PDF")), BoardFile::Pdf);
        assert_eq!(board_file(Path::new("shot.png")), BoardFile::Picture);
        assert_eq!(board_file(Path::new("IMG_1.HEIC")), BoardFile::Picture);
        assert_eq!(board_file(Path::new("notes.docx")), BoardFile::Other);
        assert_eq!(board_file(Path::new("clip.mov")), BoardFile::Other);
    }

    #[test]
    fn a_picture_is_decoded_at_about_its_size_on_screen() {
        assert_eq!(decode_size(120.0), GALLERY);
        assert_eq!(decode_size(600.0), THUMB);
        assert_eq!(decode_size(1500.0), FULL);
    }
}
