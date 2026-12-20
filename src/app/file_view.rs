// A file opened inside the app, as Slack shows one: clicking a PDF, an SVG
// drawing, a Markdown or text file, a CSV, an Excel workbook, a Word or 한글
// document, a presentation or a zip in a message (or on a task) opens it
// over the window, read by src/preview.rs on a worker thread. Its header
// can save it to Downloads and show it in Finder; a web page's also opens
// it in the browser. Files the app can't show are saved as before.
//
// Saving a file shows the downloads card at the bottom right: one file is a
// card with its name, "Show in Finder" and X; more files make it a short
// list, each row with its own Finder button. The list lasts until X.

use super::files::{ext_label, size_text, Transfer};
use super::icons::{glyph_button, icon_button, line_icon};
use super::*;
use crate::media::Rgba;
use crate::preview::{self, is_web_page, Block, Content, Entry, Kind, Sheet};
use egui::TextureHandle;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};

/// Widest a document's text column gets, and a PDF page at 100%.
const READ_W: f32 = 760.0;
const PAGE_W: f32 = 900.0;
/// PDF zoom steps' limits.
const MIN_ZOOM: f32 = 0.5;
const MAX_ZOOM: f32 = 3.0;
/// Rows of a table: height, and the header's.
const ROW_H: f32 = 26.0;
/// Width of the downloads card.
const TRAY_W: f32 = 320.0;
/// Files closed lately kept read. Their PDF pages are let go of (each
/// view's could be 100 MB of the graphics card's memory) and drawn again
/// when the file is opened again.
const KEPT_VIEWS: usize = 4;
/// Files up to this size are fetched when hovered.
const PREFETCH_MAX: u64 = 50 << 20;

/// What the worker sends back.
enum Msg {
    Loaded(Result<Content, String>),
    Page(usize, u32, Option<Rgba>),
}

/// The thread that reads the file and draws PDF pages; it ends when the
/// preview closes (its sender is dropped).
struct Worker {
    pages: crate::bg::Sender<(usize, u32)>,
    rx: Receiver<Msg>,
}

impl Worker {
    /// The web app: the file is read, and each page drawn, between frames.
    #[cfg(target_arch = "wasm32")]
    fn start(path: PathBuf, kind: Kind, ctx: egui::Context) -> Worker {
        let (pages, asked) = crate::bg::channel::<(usize, u32)>();
        let (tx, rx) = mpsc::channel();
        {
            let (path, tx, ctx) = (path.clone(), tx.clone(), ctx.clone());
            crate::bg::spawn("workboard-preview", move || {
                let _ = tx.send(Msg::Loaded(preview::load(&path, kind)));
                ctx.request_repaint();
            });
        }
        // the PDF or drawing, opened when its first page is asked for
        let doc: std::cell::RefCell<Option<Option<preview::PageDoc>>> = Default::default();
        crate::bg::workers("workboard-preview", 1, asked, move |(i, w)| {
            let mut doc = doc.borrow_mut();
            let doc = doc.get_or_insert_with(|| preview::PageDoc::open(&path, kind).ok());
            let img = doc.as_ref().and_then(|d| d.page(i, w));
            let _ = tx.send(Msg::Page(i, w, img));
            ctx.request_repaint();
            async {}
        });
        Worker { pages, rx }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn start(path: PathBuf, kind: Kind, ctx: egui::Context) -> Worker {
        let (pages, asked) = mpsc::channel::<(usize, u32)>();
        let (tx, rx) = mpsc::channel();
        let _ = std::thread::Builder::new()
            .name("workboard-preview".into())
            .spawn(move || {
                // a file from someone else may be anything: a reader that
                // trips over it says so instead of taking the app down
                let loaded = std::panic::catch_unwind(|| preview::load(&path, kind))
                    .unwrap_or_else(|_| Err("Can't preview this file.".into()));
                let ok = loaded.is_ok();
                let _ = tx.send(Msg::Loaded(loaded));
                ctx.request_repaint();
                if !matches!(kind, Kind::Pdf | Kind::Svg) || !ok {
                    return;
                }
                // the PDF or drawing stays open while pages are asked for;
                // one that won't open again says no to each page (left
                // unanswered, they showed Loading for ever)
                let Ok(doc) = preview::PageDoc::open(&path, kind) else {
                    while let Ok((i, w)) = asked.recv() {
                        if tx.send(Msg::Page(i, w, None)).is_err() {
                            return;
                        }
                        ctx.request_repaint();
                    }
                    return;
                };
                // pages wanted, the latest asked last: those are the ones in
                // view now, so they're drawn first
                let mut wanted: Vec<(usize, u32)> = vec![];
                loop {
                    if wanted.is_empty() {
                        match asked.recv() {
                            Ok(p) => wanted.push(p),
                            Err(_) => return,
                        }
                    }
                    while let Ok(p) = asked.try_recv() {
                        wanted.retain(|w| w.0 != p.0);
                        wanted.push(p);
                    }
                    let Some((i, w)) = wanted.pop() else {
                        continue;
                    };
                    let img =
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| doc.page(i, w)))
                            .ok()
                            .flatten();
                    if tx.send(Msg::Page(i, w, img)).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            });
        Worker { pages, rx }
    }
}

/// A file open over the window.
pub(super) struct FileView {
    pub att: Attachment,
    pub kind: Kind,
    /// What was read; None while it's read (or the file is downloaded).
    pub content: Option<Result<Content, String>>,
    worker: Option<Worker>,
    /// PDF pages drawn: index -> (width in pixels, texture).
    pages: HashMap<usize, (u32, TextureHandle)>,
    /// Pages asked of the worker and not back yet: index -> width.
    asked: HashMap<usize, u32>,
    /// Pages the worker couldn't draw: not asked again (every frame, as
    /// they were) until the file is opened again.
    failed: HashSet<usize>,
    /// The PDF page at the top of the view (for "3 / 10").
    pub page_now: usize,
    /// PDF zoom, 1 the page's width up to PAGE_W.
    pub zoom: f32,
    /// The workbook's sheet shown.
    pub sheet: usize,
    /// Each sheet's column widths, measured once.
    widths: HashMap<usize, Vec<f32>>,
    /// The file in the cache under its ending, once it's there.
    path: Option<PathBuf>,
    /// A text file laid out, with the width, colour and font atlas
    /// (screen scale) it was laid out for: up to 1 MB of text was copied
    /// and hashed by egui every frame to find the same layout again.
    #[allow(clippy::type_complexity)]
    text_galley: Option<(
        (u32, Color32, crate::fonts_stamp::FontsStamp),
        std::sync::Arc<egui::Galley>,
    )>,
}

impl FileView {
    pub fn new(att: Attachment, kind: Kind) -> FileView {
        FileView {
            att,
            kind,
            content: None,
            worker: None,
            pages: HashMap::new(),
            asked: HashMap::new(),
            failed: HashSet::new(),
            page_now: 0,
            zoom: 1.0,
            sheet: 0,
            widths: HashMap::new(),
            path: None,
            text_galley: None,
        }
    }

    /// The text file's layout kept between frames, if any.
    #[cfg(test)]
    pub fn text_layout(&self) -> Option<std::sync::Arc<egui::Galley>> {
        self.text_galley.as_ref().map(|(_, g)| g.clone())
    }

    /// How many PDF pages are drawn now.
    pub fn pages_drawn(&self) -> usize {
        self.pages.len()
    }

    /// Closed and kept: what was read stays, the drawn pages and the
    /// worker go.
    fn put_away(&mut self) {
        self.worker = None;
        self.asked.clear();
        self.pages.clear();
        self.text_galley = None;
        // tried again when it's opened again
        self.failed.clear();
    }

    /// Put in a worker that can't draw any page (as on Windows, where PDF
    /// pages aren't drawn), counting the pages it is asked for (tests).
    #[cfg(test)]
    pub fn fail_pages(
        &mut self,
        ctx: &egui::Context,
    ) -> std::sync::Arc<std::sync::atomic::AtomicUsize> {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let (pages, asked) = mpsc::channel::<(usize, u32)>();
        let (tx, rx) = mpsc::channel();
        let n = std::sync::Arc::new(AtomicUsize::new(0));
        let (count, ctx) = (n.clone(), ctx.clone());
        std::thread::spawn(move || {
            while let Ok((i, w)) = asked.recv() {
                count.fetch_add(1, Ordering::SeqCst);
                if tx.send(Msg::Page(i, w, None)).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        });
        self.worker = Some(Worker { pages, rx });
        self.pages.clear();
        self.asked.clear();
        self.failed.clear();
        n
    }

    /// What the worker has sent since the last frame.
    fn take_news(&mut self, ctx: &egui::Context) {
        let Some(w) = &self.worker else {
            return;
        };
        while let Ok(m) = w.rx.try_recv() {
            match m {
                Msg::Loaded(c) => self.content = Some(c),
                Msg::Page(i, px, img) => {
                    self.asked.remove(&i);
                    match img {
                        Some(img) => {
                            let tex = ctx.load_texture(
                                format!("pdf-page-{}", i),
                                img.into_color_image(),
                                egui::TextureOptions::LINEAR,
                            );
                            self.pages.insert(i, (px, tex));
                        }
                        None => {
                            self.failed.insert(i);
                        }
                    }
                }
            }
        }
    }

    /// Page `i` should be drawn about `px` pixels wide: asked for unless
    /// it's there at near that width, on its way, or couldn't be drawn.
    fn want_page(&mut self, i: usize, px: u32) {
        let near = |have: u32| (have as f32 - px as f32).abs() <= px as f32 * 0.25;
        if self.pages.get(&i).is_some_and(|(w, _)| near(*w))
            || self.asked.contains_key(&i)
            || self.failed.contains(&i)
        {
            return;
        }
        if let Some(w) = &self.worker {
            if w.pages.send((i, px)).is_ok() {
                self.asked.insert(i, px);
            }
        }
    }
}

/// A file saved to Downloads this session, for the downloads card.
#[derive(Clone, Debug)]
pub(super) struct Saved {
    pub name: String,
    pub path: PathBuf,
}

/// The downloads card: the files saved since it was last closed (newest
/// first) and whether it's up.
#[derive(Default)]
pub(super) struct Downloads {
    pub items: Vec<Saved>,
    pub open: bool,
}

impl Downloads {
    pub fn add(&mut self, path: PathBuf) {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        self.items.retain(|s| s.path != path);
        self.items.insert(0, Saved { name, path });
        self.open = true;
    }
}

/// The badge colour of a file's kind (as the Office apps and Acrobat use).
pub(super) fn kind_color(name: &str, t: &Theme) -> (Color32, Color32) {
    let ext = Path::new(name)
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let c = match ext.as_str() {
        "pdf" => Color32::from_rgb(214, 64, 52),
        "xlsx" | "xlsm" | "xls" | "csv" | "tsv" | "numbers" => Color32::from_rgb(30, 124, 69),
        "docx" | "doc" | "pages" | "rtf" => Color32::from_rgb(43, 87, 154),
        "pptx" | "ppt" | "key" => Color32::from_rgb(200, 75, 40),
        "hwp" | "hwpx" => Color32::from_rgb(0, 132, 199),
        "zip" | "gz" | "7z" | "rar" => Color32::from_rgb(110, 110, 118),
        _ => return (t.accent_bg, t.accent_text),
    };
    (c, Color32::WHITE)
}

/// A file kind's badge: its ending in a coloured square.
pub(super) fn paint_badge(p: &egui::Painter, rect: Rect, name: &str, t: &Theme) {
    let (bg, fg) = kind_color(name, t);
    p.rect_filled(rect, 6.0, bg);
    let label = ext_label(name);
    let size = crate::widgets::font_size(
        if label.len() > 3 { 9.5 } else { 11.0 } * (rect.width() / 36.0).clamp(0.8, 1.4),
    );
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(size),
        fg,
    );
}

/// Whether a file gets a Quick Look button and opens in Quick Look.
fn can_look(name: &str) -> bool {
    crate::os::has_quick_look() && preview::system_shows(name)
}

fn reveal_label() -> &'static str {
    crate::os::mac_pc_or_ipad(
        tr("Show in Finder"),
        tr("Show in File Explorer"),
        tr("Share"),
    )
}

/// What a sheet's cell looks like a number (shown at the cell's right).
fn numberish(s: &str) -> bool {
    let s = s.trim();
    !s.is_empty()
        && s.chars().any(|c| c.is_ascii_digit())
        && s.chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '-' | '%' | '+' | ' '))
}

/// "A", "B", ... "Z", "AA": a column's letters.
fn column_name(mut c: usize) -> String {
    let mut s = String::new();
    loop {
        s.insert(0, (b'A' + (c % 26) as u8) as char);
        if c < 26 {
            break;
        }
        c = c / 26 - 1;
    }
    s
}

impl App {
    /// A file in a message or on a task was clicked: shown in the app when
    /// it can be, else saved to Downloads (pictures and videos open in the
    /// media viewer, elsewhere).
    pub(super) fn open_file(&mut self, a: &Attachment) {
        let Some(kind) = preview::kind_of(&a.name).filter(|_| !a.kind.is_visual()) else {
            if can_look(&a.name) && !a.kind.is_visual() && !self.file_looks.contains(&a.file) {
                self.file_looks.push(a.file.clone());
            }
            self.save_file(a);
            return;
        };
        if matches!(self.files.state(&a.file), Some(Transfer::Failed(_))) {
            self.files.retry(&a.file);
        }
        if self.files.local(&a.file).is_none() {
            self.files.fetch(a);
        }
        // opened again: as it was left (read, pages drawn, sheet, ticks)
        let kept = self
            .file_view_kept
            .iter()
            .position(|v| v.att.file == a.file && v.att.name == a.name)
            .map(|i| self.file_view_kept.remove(i));
        self.file_view = Some(kept.unwrap_or_else(|| FileView::new(a.clone(), kind)));
    }

    /// A file hovered in a message: fetched now so a click shows it at once.
    pub(super) fn prefetch_file(&self, a: &Attachment) {
        if a.bytes <= PREFETCH_MAX
            && preview::kind_of(&a.name).is_some()
            && self.files.local(&a.file).is_none()
            && self.files.state(&a.file).is_none()
            && !self.files.on_its_way(&a.file)
        {
            self.files.fetch(a);
        }
    }

    /// The open file, over everything.
    pub(super) fn file_view_ui(&mut self, ctx: &egui::Context) {
        let Some(mut v) = self.file_view.take() else {
            return;
        };
        let t = self.t();
        // looked up until it's there, then kept (no file system work each frame)
        if v.path.is_none() {
            v.path = self.files.named(&v.att);
        }
        let local = v.path.clone();
        // a file read before needs the worker again only for PDF pages
        if v.worker.is_none() && (v.content.is_none() || matches!(v.kind, Kind::Pdf | Kind::Svg)) {
            if let Some(path) = &local {
                v.worker = Some(Worker::start(path.clone(), v.kind, ctx.clone()));
            } else {
                // still downloading: the download is what it waits for
                self.files.fetch(&v.att);
                ctx.request_repaint_after(std::time::Duration::from_millis(200));
            }
        }
        v.take_news(ctx);
        let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let mut save = false;
        let screen = ctx.screen_rect();
        // macOS keeps the window buttons at the top left over everything
        let top = if cfg!(target_os = "macos") {
            40.0
        } else {
            24.0
        };
        let side = if screen.width() < 700.0 { 12.0 } else { 32.0 };
        let panel = Rect::from_min_max(
            pos2(
                screen.center().x - ((screen.width() - side * 2.0).min(1120.0)) / 2.0,
                screen.top() + top,
            ),
            pos2(
                screen.center().x + ((screen.width() - side * 2.0).min(1120.0)) / 2.0,
                screen.bottom() - 24.0,
            ),
        );
        egui::Area::new(egui::Id::new("file_view"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (bg, bg_resp) = ui.allocate_exact_size(screen.size(), Sense::click());
                no_pointer(&bg_resp);
                ui.painter()
                    .rect_filled(bg, 0.0, Color32::from_black_alpha(150));
                if bg_resp.clicked()
                    && !panel.contains(bg_resp.interact_pointer_pos().unwrap_or(panel.center()))
                {
                    close = true;
                }
                // the panel takes the clicks inside it
                let pr = ui.interact(panel, ui.id().with("file_view_panel"), Sense::click());
                no_pointer(&pr);
                ui.painter().rect_filled(panel, 10.0, t.card);
                ui.painter().rect_stroke(
                    panel,
                    10.0,
                    Stroke::new(1.0_f32, t.border),
                    egui::StrokeKind::Inside,
                );
                // header: badge, name and what it is, then the buttons
                let head = Rect::from_min_size(panel.min, vec2(panel.width(), 60.0));
                paint_badge(
                    ui.painter(),
                    Rect::from_min_size(head.min + vec2(16.0, 12.0), vec2(36.0, 36.0)),
                    &v.att.name,
                    &t,
                );
                ui.painter().line_segment(
                    [
                        pos2(panel.left(), head.bottom()),
                        pos2(panel.right(), head.bottom()),
                    ],
                    Stroke::new(1.0_f32, t.border),
                );
                ui.allocate_new_ui(
                    egui::UiBuilder::new()
                        .max_rect(Rect::from_min_max(
                            pos2(head.left() + 64.0, head.top()),
                            pos2(head.right() - 12.0, head.bottom()),
                        ))
                        .layout(Layout::right_to_left(Align::Center)),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if icon_button(ui, &t, Icon::Close, "", "Close preview", false)
                            .on_hover_text(format!("{} (Esc)", tr("Close")))
                            .clicked()
                        {
                            close = true;
                        }
                        if let Some(path) = local.as_ref().filter(|_| crate::os::can_reveal()) {
                            if icon_button(ui, &t, Icon::Folder, "", "Show in Finder", false)
                                .on_hover_text(reveal_label())
                                .clicked()
                            {
                                crate::os::reveal_path(path);
                            }
                        }
                        let save_label = crate::os::mac_pc_or_ipad(
                            tr("Save to Downloads"),
                            tr("Save to Downloads"),
                            tr("Save to Files"),
                        );
                        if icon_button(ui, &t, Icon::Download, "", "Download", false)
                            .on_hover_text(save_label)
                            .clicked()
                        {
                            save = true;
                        }
                        // a web page is drawn by the browser (on iPad, the
                        // system's preview); here only its code is shown
                        if let Some(path) = local.as_ref().filter(|_| is_web_page(&v.att.name)) {
                            let label = crate::os::mac_pc_or_ipad(
                                tr("Open in browser"),
                                tr("Open in browser"),
                                tr("Open"),
                            );
                            if icon_button(ui, &t, Icon::External, label, "Open in browser", false)
                                .clicked()
                            {
                                crate::os::open_path(path);
                            }
                        }
                        if let Some(Ok(Content::Pdf { pages })) = &v.content {
                            let n = pages.len();
                            ui.add_space(8.0);
                            let zin = glyph_button(ui, "+", "Zoom in").on_hover_text(tr("Zoom in"));
                            if zin.clicked() {
                                v.zoom = (v.zoom * 1.25).min(MAX_ZOOM);
                            }
                            let pct = ui
                                .add(ghost(egui::Button::new(
                                    RichText::new(format!("{}%", (v.zoom * 100.0).round()))
                                        .size(13.0)
                                        .color(t.text2),
                                )))
                                .on_hover_text(tr("Fit to window"));
                            name_it(&pct, "Fit to window");
                            if pct.clicked() {
                                v.zoom = 1.0;
                            }
                            let zout = glyph_button(ui, "\u{2212}", "Zoom out")
                                .on_hover_text(tr("Zoom out"));
                            if zout.clicked() {
                                v.zoom = (v.zoom / 1.25).max(MIN_ZOOM);
                            }
                            if v.kind == Kind::Pdf {
                                ui.add_space(8.0);
                                ui.label(
                                    RichText::new(format!("{} / {}", v.page_now + 1, n))
                                        .size(13.0)
                                        .color(t.text3),
                                );
                            }
                        }
                        ui.add_space(8.0);
                        ui.with_layout(Layout::top_down(Align::Min), |ui| {
                            ui.add_space(12.0);
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&v.att.name).strong().size(14.0).color(t.text),
                                )
                                .truncate(),
                            );
                            let mut about = vec![ext_label(&v.att.name), size_text(v.att.bytes)];
                            match &v.content {
                                Some(Ok(Content::Pdf { pages })) if v.kind == Kind::Pdf => {
                                    about.push(trf!("{} pages", pages.len()));
                                }
                                Some(Ok(Content::Pdf { pages })) => {
                                    about.push(format!(
                                        "{} \u{00D7} {}",
                                        pages[0].0.round(),
                                        pages[0].1.round()
                                    ));
                                }
                                _ => {}
                            }
                            ui.add(
                                egui::Label::new(
                                    RichText::new(about.join(" \u{00B7} "))
                                        .size(12.0)
                                        .color(t.text3),
                                )
                                .truncate(),
                            );
                        });
                    },
                );
                let body = Rect::from_min_max(pos2(panel.left(), head.bottom() + 1.0), panel.max)
                    .shrink2(vec2(1.0, 1.0));
                ui.allocate_new_ui(
                    egui::UiBuilder::new()
                        .max_rect(body)
                        .layout(Layout::top_down(Align::Min)),
                    |ui| {
                        ui.set_clip_rect(body);
                        self.file_view_body(ui, &mut v, body);
                    },
                );
            });
        if save {
            let a = v.att.clone();
            self.save_file(&a);
        }
        if close {
            // kept a while, so opening it again is instant
            v.put_away();
            self.file_view_kept.retain(|k| k.att.file != v.att.file);
            self.file_view_kept.insert(0, v);
            self.file_view_kept.truncate(KEPT_VIEWS);
        } else {
            self.file_view = Some(v);
        }
    }

    /// The preview's body: how the download or reading is going, why it
    /// can't be shown, or the file.
    fn file_view_body(&mut self, ui: &mut Ui, v: &mut FileView, body: Rect) {
        let t = self.t();
        let centred = |ui: &mut Ui, text: String, color: Color32| {
            ui.allocate_new_ui(
                egui::UiBuilder::new()
                    .max_rect(body)
                    .layout(Layout::centered_and_justified(egui::Direction::TopDown)),
                |ui| {
                    ui.label(RichText::new(text).size(14.0).color(color));
                },
            );
        };
        let Some(content) = v.content.take() else {
            let failed = match self.files.state(&v.att.file) {
                Some(Transfer::Failed(e)) => Some(App::error_text(&e)),
                _ => None,
            };
            if let Some(e) = failed {
                ui.allocate_new_ui(
                    egui::UiBuilder::new()
                        .max_rect(body)
                        .layout(Layout::top_down(Align::Center)),
                    |ui| {
                        ui.add_space(body.height() / 2.0 - 30.0);
                        ui.label(RichText::new(e).color(t.danger));
                        ui.add_space(8.0);
                        if ui.button(tr("Try again")).clicked() {
                            self.files.retry(&v.att.file);
                        }
                    },
                );
            } else {
                let status = match self.files.state(&v.att.file) {
                    Some(Transfer::Down(f)) => trf!("Loading {}%", (f * 100.0) as u32),
                    _ => tr("Loading...").to_string(),
                };
                centred(ui, status, t.text3);
            }
            return;
        };
        // taken out while drawn (put back below): no copy of a whole
        // workbook or text each frame
        let mut content = content;
        match &mut content {
            Err(e) => centred(
                ui,
                format!("{}\n{}", tr(e), tr("You can still download it.")),
                t.text2,
            ),
            Ok(Content::Pdf { pages }) => {
                self.pdf_pages(ui, v, body, pages);
            }
            Ok(Content::Text { text, cut }) => {
                let cut = *cut;
                let markdown = v.kind == Kind::Markdown;
                egui::ScrollArea::vertical()
                    .id_salt(("file_text", &v.att.file))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        reading_column(ui, body, |ui| {
                            if markdown {
                                // a checklist can be ticked here: the
                                // preview's copy changes, not the file
                                let clicks = docs::draw_markdown(ui, &t, text, None, None, None, true);
                                docs::apply_checks(text, &clicks);
                            } else {
                                let key = (
                                    ui.available_width().to_bits(),
                                    t.text,
                                    crate::fonts_stamp::FontsStamp::now(ui.ctx()),
                                );
                                let galley = match &v.text_galley {
                                    Some((k, g)) if *k == key => g.clone(),
                                    _ => {
                                        let rich = RichText::new(text.as_str())
                                            .monospace()
                                            .size(13.0)
                                            .color(t.text);
                                        let mut job = egui::WidgetText::from(rich)
                                            .into_layout_job(
                                                ui.style(),
                                                egui::FontSelection::Default,
                                                ui.text_valign(),
                                            );
                                        job.wrap.max_width = ui.available_width();
                                        job.halign = ui.layout().horizontal_placement();
                                        job.justify = ui.layout().horizontal_justify();
                                        let g = ui.fonts(|f| f.layout_job(job));
                                        v.text_galley = Some((key, g.clone()));
                                        g
                                    }
                                };
                                ui.add(egui::Label::new(galley));
                            }
                            if cut {
                                ui.add_space(12.0);
                                ui.label(
                                    RichText::new(tr(
                                        "Only the start of this file is shown. Download it to see all of it.",
                                    ))
                                    .color(t.text3),
                                );
                            }
                        });
                    });
            }
            Ok(Content::Sheets(sheets)) => {
                sheet_view(ui, &t, v, body, sheets);
            }
            Ok(Content::Blocks(blocks)) => {
                egui::ScrollArea::vertical()
                    .id_salt(("file_blocks", &v.att.file))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        reading_column(ui, body, |ui| draw_blocks(ui, &t, blocks));
                    });
            }
            Ok(Content::Archive {
                entries,
                files,
                bytes,
                cut,
            }) => {
                egui::ScrollArea::vertical()
                    .id_salt(("file_archive", &v.att.file))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        reading_column(ui, body, |ui| {
                            archive_list(ui, &t, entries, *files, *bytes, *cut)
                        });
                    });
            }
        }
        v.content = Some(content);
    }

    /// A PDF's pages one under another, each drawn by the worker once it
    /// comes into view (pages far from view let their pictures go).
    fn pdf_pages(&mut self, ui: &mut Ui, v: &mut FileView, body: Rect, pages: &[(f32, f32)]) {
        let gap = 16.0;
        ui.painter().rect_filled(body, 0.0, self.t().column_bg);
        let ppp = ui.ctx().pixels_per_point();
        // a drawing at its own size (a small icon not blown up to the
        // window's width), at most the window's width at 100%
        let fit = if v.kind == Kind::Svg {
            pages.first().map_or(PAGE_W, |p| {
                p.0.max(160.0).min((body.width() - 48.0).max(160.0))
            })
        } else {
            (body.width() - 48.0).min(PAGE_W)
        };
        let w = (fit * v.zoom).max(120.0);
        let heights: Vec<f32> = pages.iter().map(|(pw, ph)| w * ph / pw).collect();
        let total: f32 = heights.iter().sum::<f32>() + gap * (pages.len() + 1) as f32;
        let content_w = (w + 48.0).max(body.width() - 2.0);
        // Cmd+scroll or a pinch zooms
        let pinch = ui.input(|i| i.zoom_delta());
        if pinch != 1.0 && ui.rect_contains_pointer(body) {
            v.zoom = (v.zoom * pinch).clamp(MIN_ZOOM, MAX_ZOOM);
        }
        let px = (((w * ppp) / 128.0).ceil() * 128.0).clamp(128.0, 4096.0) as u32;
        egui::ScrollArea::both()
            .id_salt(("file_pdf", &v.att.file))
            .auto_shrink([false, false])
            .show_viewport(ui, |ui, view| {
                ui.set_min_size(vec2(content_w, total));
                let origin = ui.min_rect().min;
                let left = origin.x + (content_w - w) / 2.0;
                let mut y = gap;
                let mut top_page = None;
                let mut keep = vec![];
                for (i, h) in heights.iter().enumerate() {
                    let near = y + h > view.min.y - view.height() && y < view.max.y + view.height();
                    if top_page.is_none() && y + h > view.min.y + 40.0 {
                        top_page = Some(i);
                    }
                    let r = Rect::from_min_size(pos2(left, origin.y + y), vec2(w, *h));
                    if near {
                        keep.push(i);
                        v.want_page(i, px);
                        ui.painter().rect_filled(
                            r.translate(vec2(0.0, 2.0)),
                            2.0,
                            Color32::from_black_alpha(30),
                        );
                        match v.pages.get(&i) {
                            Some((_, tex)) => {
                                ui.painter().image(
                                    tex.id(),
                                    r,
                                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                                    Color32::WHITE,
                                );
                            }
                            None => {
                                ui.painter().rect_filled(r, 2.0, Color32::WHITE);
                                let says = if v.failed.contains(&i) {
                                    if v.kind == Kind::Svg {
                                        tr("Can't show this drawing.")
                                    } else {
                                        tr("Can't show this page.")
                                    }
                                } else {
                                    tr("Loading...")
                                };
                                ui.painter().text(
                                    r.center(),
                                    Align2::CENTER_CENTER,
                                    says,
                                    FontId::proportional(13.0),
                                    Color32::from_gray(150),
                                );
                            }
                        }
                        let resp = ui.interact(r, ui.id().with(("pdf_page", i)), Sense::hover());
                        let name = if v.kind == Kind::Svg {
                            "Drawing".to_string()
                        } else {
                            format!("Page {}", i + 1)
                        };
                        resp.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::WidgetType::Image, true, &name)
                        });
                    }
                    y += h + gap;
                }
                v.page_now = top_page.unwrap_or(0);
                v.pages.retain(|i, _| keep.contains(i));
            });
    }

    /// A message box was drawn from `top` to the cursor: the downloads card
    /// stays above it rather than over its Send button.
    pub(super) fn note_message_box(&mut self, ui: &Ui, top: f32) {
        let pass = ui.ctx().cumulative_pass_nr();
        let r = Rect::from_min_max(
            pos2(ui.max_rect().left(), top),
            pos2(ui.max_rect().right(), ui.cursor().top()),
        );
        self.message_boxes.retain(|(p, _)| *p == pass);
        self.message_boxes.push((pass, r));
    }

    /// The downloads card at the bottom right.
    pub(super) fn downloads_ui(&mut self, ctx: &egui::Context) {
        let open = self.downloads.open && !self.downloads.items.is_empty();
        let shown = ctx.animate_bool_with_time(egui::Id::new("downloads_tray"), open, 0.18);
        if shown <= 0.0 {
            if !open {
                self.downloads.items.clear();
            }
            return;
        }
        let t = self.t();
        let mut close = false;
        let mut reveal: Option<PathBuf> = None;
        let mut look: Option<PathBuf> = None;
        let items = self.downloads.items.clone();
        let screen = ctx.screen_rect();
        let w = TRAY_W.min(screen.width() - 32.0);
        // above a message box drawn under where the card goes (no preview
        // over it): its Send button stays in reach
        let pass = ctx.cumulative_pass_nr();
        let left = screen.right() - 16.0 - w;
        let lift = if self.file_view.is_some() {
            0.0
        } else {
            self.message_boxes
                .iter()
                .filter(|(p, r)| {
                    *p == pass && r.right() > left && r.bottom() > screen.bottom() - 240.0
                })
                .map(|(_, r)| screen.bottom() - r.top() - 4.0)
                .fold(0.0_f32, f32::max)
        };
        egui::Area::new(egui::Id::new("downloads_tray_area"))
            .order(egui::Order::Foreground)
            .anchor(
                Align2::RIGHT_BOTTOM,
                [-16.0, -16.0 - lift + (1.0 - shown) * 40.0],
            )
            .show(ctx, |ui| {
                ui.set_opacity(shown);
                egui::Frame::new()
                    .fill(t.card)
                    .stroke(Stroke::new(1.0_f32, t.border))
                    .corner_radius(10)
                    .inner_margin(egui::Margin::same(12))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 4],
                        blur: 18,
                        spread: 0,
                        color: Color32::from_black_alpha(45),
                    })
                    .show(ui, |ui| {
                        ui.set_width(w - 24.0);
                        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                        let saved_in = crate::os::mac_pc_or_ipad(
                            tr("Saved in Downloads"),
                            tr("Saved in Downloads"),
                            tr("Saved in Files"),
                        );
                        if items.len() > 1 {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(trf!("{} files downloaded", items.len()))
                                        .strong()
                                        .color(t.text),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if icon_button(
                                        ui,
                                        &t,
                                        Icon::Close,
                                        "",
                                        "Close downloads",
                                        false,
                                    )
                                    .on_hover_text(tr("Close"))
                                    .clicked()
                                    {
                                        close = true;
                                    }
                                });
                            });
                            ui.label(RichText::new(saved_in).size(12.0).color(t.text3));
                            ui.add_space(2.0);
                            egui::ScrollArea::vertical()
                                .id_salt("downloads_list")
                                .max_height(5.0 * 44.0)
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    for s in &items {
                                        match tray_row(ui, &t, s, None) {
                                            Some(Tray::Reveal) => reveal = Some(s.path.clone()),
                                            Some(Tray::Look) => look = Some(s.path.clone()),
                                            None => {}
                                        }
                                    }
                                });
                        } else if let Some(s) = items.first() {
                            match tray_row(ui, &t, s, Some((saved_in, &mut close))) {
                                Some(Tray::Reveal) => reveal = Some(s.path.clone()),
                                Some(Tray::Look) => look = Some(s.path.clone()),
                                None => {}
                            }
                        }
                    });
            });
        if let Some(p) = reveal {
            if !cfg!(test) {
                crate::os::reveal_path(&p);
            }
            self.downloads_revealed = Some(p);
        }
        if let Some(p) = look {
            crate::os::quick_look(&p);
        }
        if close {
            self.downloads.open = false;
        }
        if shown < 1.0 {
            ctx.request_repaint();
        }
    }
}

/// What a row of the downloads card was asked for.
enum Tray {
    Reveal,
    Look,
}

/// One saved file in the downloads card: badge, name (and, alone, where it
/// went with an X), a Quick Look button for a file the system shows, and a
/// Finder button.
fn tray_row(ui: &mut Ui, t: &Theme, s: &Saved, single: Option<(&str, &mut bool)>) -> Option<Tray> {
    let mut asked = None;
    let h = if single.is_some() { 40.0 } else { 38.0 };
    let look = can_look(&s.name);
    ui.horizontal(|ui| {
        ui.set_height(h);
        let (badge, _) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::hover());
        paint_badge(ui.painter(), badge, &s.name, t);
        let buttons = (1 + usize::from(single.is_some()) + usize::from(look)) as f32 * 32.0;
        let text_w = (ui.available_width() - buttons - 8.0).max(40.0);
        let sub = single.as_ref().map(|(s, _)| s.to_string());
        ui.allocate_ui_with_layout(vec2(text_w, h), Layout::top_down(Align::Min), |ui| {
            ui.set_width(text_w);
            ui.spacing_mut().item_spacing.y = 1.0;
            if sub.is_none() {
                ui.add_space(9.0);
            }
            ui.add(egui::Label::new(RichText::new(&s.name).size(13.5).color(t.text)).truncate());
            if let Some(sub) = sub {
                ui.label(RichText::new(sub).size(12.0).color(t.text3));
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if let Some((_, close)) = single {
                if icon_button(ui, t, Icon::Close, "", "Close downloads", false)
                    .on_hover_text(tr("Close"))
                    .clicked()
                {
                    *close = true;
                }
            }
            if crate::os::can_reveal()
                && icon_button(
                    ui,
                    t,
                    Icon::Folder,
                    "",
                    &format!("Show {} in Finder", s.name),
                    false,
                )
                .on_hover_text(reveal_label())
                .clicked()
            {
                asked = Some(Tray::Reveal);
            }
            if look
                && icon_button(
                    ui,
                    t,
                    Icon::Eye,
                    "",
                    &format!("Quick Look {}", s.name),
                    false,
                )
                .on_hover_text(tr("Quick Look"))
                .clicked()
            {
                asked = Some(Tray::Look);
            }
        });
    });
    asked
}

/// A column READ_W wide at most, in the middle of `body`, with room around.
fn reading_column(ui: &mut Ui, body: Rect, add: impl FnOnce(&mut Ui)) {
    let w = (body.width() - 48.0).min(READ_W).max(200.0);
    let pad = ((body.width() - w) / 2.0).max(16.0);
    egui::Frame::new()
        .inner_margin(egui::Margin {
            left: pad as i8,
            right: 0,
            top: 24,
            bottom: 32,
        })
        .show(ui, |ui| {
            ui.set_width(w);
            ui.set_max_width(w);
            add(ui);
        });
}

/// A Word document's or a presentation's text: headings, paragraphs, list
/// items and tables; each slide on a card of its own.
fn draw_blocks(ui: &mut Ui, t: &Theme, blocks: &[Block]) {
    if blocks.is_empty() {
        ui.label(RichText::new(tr("This file has no text.")).color(t.text3));
        return;
    }
    let slides = blocks.iter().any(|b| matches!(b, Block::Slide(_)));
    if !slides {
        for b in blocks {
            draw_block(ui, t, b);
        }
        return;
    }
    // a slide: from its marker to the next
    let mut i = 0;
    while i < blocks.len() {
        let Block::Slide(n) = blocks[i] else {
            draw_block(ui, t, &blocks[i]);
            i += 1;
            continue;
        };
        let end = blocks[i + 1..]
            .iter()
            .position(|b| matches!(b, Block::Slide(_)))
            .map_or(blocks.len(), |p| i + 1 + p);
        ui.label(RichText::new(trf!("Slide {}", n)).size(12.0).color(t.text3));
        egui::Frame::new()
            .fill(t.bg)
            .stroke(Stroke::new(1.0_f32, t.border))
            .corner_radius(8)
            .inner_margin(egui::Margin::symmetric(28, 22))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_min_height(ui.available_width() * 9.0 / 16.0 - 44.0);
                for b in &blocks[i + 1..end] {
                    draw_block(ui, t, b);
                }
            });
        ui.add_space(16.0);
        i = end;
    }
}

fn draw_block(ui: &mut Ui, t: &Theme, b: &Block) {
    match b {
        Block::Heading(level, s) => {
            ui.add_space(if *level == 1 { 10.0 } else { 6.0 });
            let size = match level {
                1 => 24.0,
                2 => 20.0,
                _ => 17.0,
            };
            ui.add(egui::Label::new(RichText::new(s).size(size).strong().color(t.text)).wrap());
            ui.add_space(4.0);
        }
        Block::Para(s) if s.is_empty() => {
            ui.add_space(8.0);
        }
        Block::Para(s) => {
            ui.add(egui::Label::new(RichText::new(s).size(15.0).color(t.text)).wrap());
        }
        Block::Bullet(level, s) => {
            ui.horizontal_top(|ui| {
                ui.add_space(8.0 + *level as f32 * 18.0);
                ui.label(RichText::new("\u{2022}").size(15.0).color(t.text2));
                ui.add(egui::Label::new(RichText::new(s).size(15.0).color(t.text)).wrap());
            });
        }
        Block::Table(rows) => {
            ui.add_space(4.0);
            egui::Frame::new()
                .stroke(Stroke::new(1.0_f32, t.border))
                .corner_radius(4)
                .show(ui, |ui| {
                    egui::Grid::new(ui.id().with(("doc_table", rows.len())))
                        .striped(true)
                        .spacing(vec2(16.0, 6.0))
                        .show(ui, |ui| {
                            for row in rows {
                                for cell in row {
                                    ui.label(RichText::new(cell).size(14.0).color(t.text));
                                }
                                ui.end_row();
                            }
                        });
                });
            ui.add_space(6.0);
        }
        Block::Slide(_) => {}
    }
}

/// A zip archive's folders and files, indented under their folders, each
/// file's size at the right.
fn archive_list(ui: &mut Ui, t: &Theme, entries: &[Entry], files: usize, bytes: u64, cut: bool) {
    ui.label(
        RichText::new(trf!("{} files, {} unpacked", files, size_text(bytes)))
            .size(13.0)
            .color(t.text3),
    );
    ui.add_space(10.0);
    if entries.is_empty() {
        ui.label(RichText::new(tr("This archive is empty.")).color(t.text3));
        return;
    }
    let w = ui.available_width();
    for e in entries {
        let (row, _) = ui.allocate_exact_size(vec2(w, 28.0), Sense::hover());
        let p = ui.painter();
        let left = row.left() + 4.0 + e.depth as f32 * 20.0;
        let icon = if e.size.is_none() {
            Icon::Folder
        } else {
            Icon::Docs
        };
        line_icon(p, icon, pos2(left + 8.0, row.center().y), t.text2);
        let size = e.size.map(size_text).unwrap_or_default();
        let size_w = if size.is_empty() {
            0.0
        } else {
            p.text(
                pos2(row.right() - 4.0, row.center().y),
                Align2::RIGHT_CENTER,
                &size,
                FontId::proportional(13.0),
                t.text3,
            )
            .width()
                + 12.0
        };
        let font = FontId::proportional(14.0);
        let room = row.right() - 4.0 - size_w - (left + 24.0);
        let shown = fit_text(p, &e.name, &font, room);
        let r = p.text(
            pos2(left + 24.0, row.center().y),
            Align2::LEFT_CENTER,
            &shown,
            font,
            if e.size.is_none() { t.text } else { t.text2 },
        );
        if shown != e.name {
            ui.interact(
                r,
                ui.id().with(("zip_name", &e.name, e.depth)),
                Sense::hover(),
            )
            .on_hover_text(&e.name);
        }
    }
    if cut {
        ui.add_space(12.0);
        ui.label(RichText::new(tr("Only the first part of the list is shown.")).color(t.text3));
    }
}

/// A table (a CSV, or an Excel sheet with its tabs below): column letters
/// and row numbers stay in view while the cells scroll; a cut-off cell
/// shows all of its text on hover.
fn sheet_view(ui: &mut Ui, t: &Theme, v: &mut FileView, body: Rect, sheets: &[Sheet]) {
    if sheets.is_empty() {
        return;
    }
    v.sheet = v.sheet.min(sheets.len() - 1);
    let tabs_h = if sheets.len() > 1 { 36.0 } else { 0.0 };
    let grid = Rect::from_min_max(body.min, pos2(body.right(), body.bottom() - tabs_h));
    let sheet = &sheets[v.sheet];
    let cols = sheet.rows.iter().map(|r| r.len()).max().unwrap_or(0);
    let font = FontId::proportional(13.0);
    let widths = v
        .widths
        .entry(v.sheet)
        .or_insert_with(|| {
            let mut w = vec![64.0_f32; cols];
            ui.fonts(|f| {
                for r in sheet.rows.iter().take(300) {
                    for (c, cell) in r.iter().enumerate() {
                        if cell.is_empty() {
                            continue;
                        }
                        let one = cell.lines().next().unwrap_or("");
                        let g = f.layout_no_wrap(one.to_string(), font.clone(), Color32::WHITE);
                        w[c] = w[c].max((g.size().x + 16.0).min(320.0));
                    }
                }
            });
            w
        })
        .clone();
    let num_w = 18.0 + 8.0 * (sheet.rows.len().max(1) as f32).log10().floor().max(1.0);
    let head_h = 24.0;
    let total = vec2(
        num_w + widths.iter().sum::<f32>(),
        head_h + sheet.rows.len() as f32 * ROW_H,
    );
    ui.allocate_new_ui(
        egui::UiBuilder::new()
            .max_rect(grid)
            .layout(Layout::top_down(Align::Min)),
        |ui| {
            ui.set_clip_rect(grid);
            ui.painter().rect_filled(grid, 0.0, t.bg);
            if sheet.rows.is_empty() {
                ui.allocate_new_ui(
                    egui::UiBuilder::new()
                        .max_rect(grid)
                        .layout(Layout::centered_and_justified(egui::Direction::TopDown)),
                    |ui| {
                        ui.label(RichText::new(tr("This sheet is empty.")).color(t.text3));
                    },
                );
                return;
            }
            egui::ScrollArea::both()
                .id_salt(("file_sheet", &v.att.file, v.sheet))
                .auto_shrink([false, false])
                .show_viewport(ui, |ui, view| {
                    ui.set_min_size(total + vec2(0.0, if sheet.cut { 40.0 } else { 0.0 }));
                    let o = ui.min_rect().min;
                    let p = ui.painter().clone();
                    let line = Stroke::new(1.0_f32, t.border);
                    let first = ((view.min.y - head_h) / ROW_H).floor().max(0.0) as usize;
                    let last =
                        (((view.max.y - head_h) / ROW_H).ceil() as usize + 1).min(sheet.rows.len());
                    // column lefts
                    let mut lefts = Vec::with_capacity(cols + 1);
                    let mut x = num_w;
                    for w in &widths {
                        lefts.push(x);
                        x += w;
                    }
                    lefts.push(x);
                    let hover = ui.input(|i| i.pointer.hover_pos());
                    let mut tip: Option<String> = None;
                    for r in first..last {
                        let y = o.y + head_h + r as f32 * ROW_H;
                        for c in 0..cols {
                            let cell = Rect::from_min_size(
                                pos2(o.x + lefts[c], y),
                                vec2(widths[c], ROW_H),
                            );
                            if cell.right() < o.x + view.min.x || cell.left() > o.x + view.max.x {
                                continue;
                            }
                            p.line_segment([cell.right_top(), cell.right_bottom()], line);
                            let Some(text) = sheet.rows[r].get(c).filter(|s| !s.is_empty()) else {
                                continue;
                            };
                            let one = text.lines().next().unwrap_or("");
                            let shown = fit_text(&p, one, &font, widths[c] - 12.0);
                            if (shown != *text)
                                && hover.is_some_and(|h| cell.contains(h) && grid.contains(h))
                            {
                                tip = Some(text.clone());
                            }
                            let (pos, align) = if numberish(text) {
                                (
                                    pos2(cell.right() - 6.0, cell.center().y),
                                    Align2::RIGHT_CENTER,
                                )
                            } else {
                                (
                                    pos2(cell.left() + 6.0, cell.center().y),
                                    Align2::LEFT_CENTER,
                                )
                            };
                            p.text(pos, align, shown, font.clone(), t.text);
                        }
                        p.line_segment(
                            [pos2(o.x + num_w, y + ROW_H), pos2(o.x + total.x, y + ROW_H)],
                            line,
                        );
                    }
                    // column letters along the top, row numbers down the left
                    let head_bg = t.column_bg;
                    let top = o.y + view.min.y;
                    let left = o.x + view.min.x;
                    p.rect_filled(
                        Rect::from_min_size(
                            pos2(o.x, top),
                            vec2(total.x.max(view.width()), head_h),
                        ),
                        0.0,
                        head_bg,
                    );
                    for c in 0..cols {
                        let r =
                            Rect::from_min_size(pos2(o.x + lefts[c], top), vec2(widths[c], head_h));
                        p.line_segment([r.right_top(), r.right_bottom()], line);
                        p.text(
                            r.center(),
                            Align2::CENTER_CENTER,
                            column_name(c),
                            FontId::proportional(11.5),
                            t.text3,
                        );
                    }
                    p.line_segment(
                        [
                            pos2(o.x, top + head_h),
                            pos2(o.x + total.x.max(view.width()), top + head_h),
                        ],
                        line,
                    );
                    p.rect_filled(
                        Rect::from_min_size(pos2(left, top + head_h), vec2(num_w, view.height())),
                        0.0,
                        head_bg,
                    );
                    for r in first..last {
                        let y = o.y + head_h + r as f32 * ROW_H;
                        if y + ROW_H < top + head_h {
                            continue;
                        }
                        p.text(
                            pos2(left + num_w - 6.0, y + ROW_H / 2.0),
                            Align2::RIGHT_CENTER,
                            (r + 1).to_string(),
                            FontId::proportional(11.5),
                            t.text3,
                        );
                    }
                    p.line_segment(
                        [
                            pos2(left + num_w, top),
                            pos2(left + num_w, top + view.height()),
                        ],
                        line,
                    );
                    p.rect_filled(
                        Rect::from_min_size(pos2(left, top), vec2(num_w, head_h)),
                        0.0,
                        head_bg,
                    );
                    if sheet.cut && last == sheet.rows.len() {
                        p.text(
                            pos2(o.x + num_w + 8.0, o.y + total.y + 20.0),
                            Align2::LEFT_CENTER,
                            tr("Only part of this sheet is shown. Download it to see all of it."),
                            FontId::proportional(13.0),
                            t.text3,
                        );
                    }
                    if let Some(tip) = tip {
                        egui::show_tooltip_at_pointer(
                            ui.ctx(),
                            ui.layer_id(),
                            egui::Id::new("sheet_cell_tip"),
                            |ui| {
                                ui.set_max_width(360.0);
                                ui.label(tip);
                            },
                        );
                    }
                });
        },
    );
    // the sheets' tabs, Excel-style, under the grid
    if sheets.len() > 1 {
        let bar = Rect::from_min_max(pos2(body.left(), grid.bottom()), body.max);
        ui.painter().rect_filled(bar, 0.0, t.column_bg);
        ui.painter().line_segment(
            [bar.left_top(), bar.right_top()],
            Stroke::new(1.0_f32, t.border),
        );
        ui.allocate_new_ui(
            egui::UiBuilder::new()
                .max_rect(bar.shrink2(vec2(10.0, 4.0)))
                .layout(Layout::left_to_right(Align::Center)),
            |ui| {
                egui::ScrollArea::horizontal()
                    .id_salt(("sheet_tabs", &v.att.file))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        for (i, s) in sheets.iter().enumerate() {
                            let on = i == v.sheet;
                            let g = ui.painter().layout_no_wrap(
                                s.name.clone(),
                                FontId::proportional(13.0),
                                if on { t.text } else { t.text2 },
                            );
                            let (r, resp) = ui
                                .allocate_exact_size(vec2(g.size().x + 24.0, 28.0), Sense::click());
                            name_it(&resp, &format!("Sheet {}", s.name));
                            if on {
                                ui.painter().rect_filled(r, 4.0, t.bg);
                                ui.painter().rect_filled(
                                    Rect::from_min_max(
                                        pos2(r.left() + 6.0, r.bottom() - 2.0),
                                        pos2(r.right() - 6.0, r.bottom()),
                                    ),
                                    1.0,
                                    Color32::from_rgb(30, 124, 69),
                                );
                            } else if resp.hovered() {
                                ui.painter().rect_filled(r, 4.0, t.hover);
                            }
                            ui.painter().galley(r.center() - g.size() / 2.0, g, t.text);
                            if resp.clicked() {
                                v.sheet = i;
                            }
                        }
                    });
            },
        );
    }
}
