// Pages in windows of their own: a doc, a whiteboard, a meeting, a task or
// a huddle's shared screens, moved out of the main window so they stay in
// sight beside a conversation (before, keeping up with a chat meant going
// back and forth between the page and the chat).
//
// Each is a separate window of the system, moved and sized on its own, with
// a bar on top whose "Back to main window" puts the page back where it came
// from; closing the window just closes it. While a page is in its window the
// main window doesn't show the same one: opening it there brings its window
// to the front instead.
//
// Where the app has only one window (the iPad, and the click tests) the page
// goes beside the main page instead, splitting the screen: the main page on
// the left, the moved page on the right (the line between them drags), tabs
// on its bar when more than one page moved out, and a close button. A window
// too narrow for both sides gives the moved page all of it.

use super::icons::icon_button;
use super::*;
use egui::ViewportCommand;

/// What a window of its own shows.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum Pop {
    Doc(u64),
    Board(u64),
    Meeting(u64),
    Task(u64),
    /// The shared screens of the huddle you are in.
    Screen,
}

/// One page's window.
pub(super) struct PopWin {
    pub what: Pop,
    /// Where it opens (the screen's points); kept as it was so the window
    /// isn't moved back there every frame.
    at: Option<egui::Pos2>,
    ime: super::ime::ImeFix,
    /// To be brought to the front in the next frame.
    raise: bool,
    /// The doc's Edit / View switch in this window, and the doc it was
    /// chosen for (App's `doc_mode_for`).
    doc_preview: bool,
    doc_mode_for: Option<u64>,
    /// The doc's find bar in this window.
    doc_find: super::doc_find::DocFind,
    /// The board's pick, drags and the like in this window.
    wb: more::WbMoment,
}

#[derive(Default)]
pub(super) struct PopUi {
    pub wins: Vec<PopWin>,
    /// The window being drawn now (None: the main window).
    pub inside: Option<Pop>,
    /// Asked this frame: move this page out to a window of its own.
    pub out: Option<Pop>,
    /// Asked from inside a window this frame: put its page back in the
    /// main window.
    pub back: bool,
    /// The page shown beside the main one where the screen is split.
    pub active: Option<Pop>,
    /// How wide the split's right side was last frame (0: no split): the
    /// main page lays out for what is left.
    pub split_w: f32,
}

/// Below this width the screen isn't split: the moved page takes it all.
const SPLIT_FROM: f32 = 680.0;

/// What a window asked for while it was drawn.
#[derive(Default)]
struct PopOut {
    close: bool,
    back: bool,
}

impl App {
    /// The page `what` is in a window of its own.
    pub(super) fn popped(&self, what: Pop) -> bool {
        self.pop.wins.iter().any(|w| w.what == what)
    }

    /// Drawing inside one of the pages' windows now.
    pub(super) fn in_popout(&self) -> bool {
        self.pop.inside.is_some()
    }

    /// The "Open in new window" button of a page, at `ui`'s next place:
    /// asks for `what` to move out.
    pub(super) fn pop_out_button(&mut self, ui: &mut Ui, what: Pop) {
        if self.in_popout() {
            return;
        }
        let t = self.t();
        let b = icon_button(ui, &t, Icon::PopOut, "", "Open in new window", false)
            .on_hover_text(tr("Open in new window"));
        if b.clicked() {
            self.pop.out = Some(what);
        }
    }

    /// Before the main window is drawn: a page that is in its own window
    /// isn't shown there too; asking for it there brings its window up.
    pub(super) fn popout_guard(&mut self) {
        for w in &mut self.pop.wins {
            let shown_here = match w.what {
                Pop::Doc(id) => self.doc_open == Some(id),
                Pop::Board(id) => self.sweep.wb.open == Some(id),
                Pop::Meeting(id) => self.meeting_open == Some(id),
                Pop::Task(id) => self.open_task == Some(id),
                Pop::Screen => false,
            };
            if !shown_here {
                continue;
            }
            match w.what {
                Pop::Doc(_) => self.doc_open = None,
                Pop::Board(_) => self.sweep.wb.open = None,
                Pop::Meeting(_) => self.meeting_open = None,
                Pop::Task(_) => self.open_task = None,
                Pop::Screen => {}
            }
            w.raise = true;
        }
    }

    /// Moves the page `what` out of the main window into one of its own
    /// (or brings its window up when it has one already).
    pub(super) fn pop_out(&mut self, what: Pop, ctx: &egui::Context) {
        if let Some(w) = self.pop.wins.iter_mut().find(|w| w.what == what) {
            w.raise = true;
            return;
        }
        // a little in from the main window's top left
        let at = ctx
            .input(|i| i.viewport().inner_rect)
            .map(|r| r.min + vec2(60.0, 50.0));
        let mut w = PopWin {
            what,
            at,
            ime: Default::default(),
            raise: false,
            doc_preview: false,
            doc_mode_for: None,
            doc_find: Default::default(),
            wb: Default::default(),
        };
        match what {
            Pop::Doc(id) => {
                if self.doc_open == Some(id) {
                    w.doc_preview = self.doc_preview;
                    w.doc_mode_for = self.doc_mode_for.take();
                    w.doc_find = std::mem::take(&mut self.doc_find);
                    self.doc_open = None;
                    self.doc_preview = false;
                }
            }
            Pop::Board(id) => {
                if self.sweep.wb.open == Some(id) {
                    // its pick and the rest go with it
                    self.sweep.wb.swap_moment(&mut w.wb);
                } else {
                    w.wb.open = Some(id);
                }
            }
            Pop::Meeting(id) => {
                if self.meeting_open == Some(id) {
                    self.meeting_open = None;
                }
            }
            Pop::Task(id) => {
                if self.open_task == Some(id) {
                    self.open_task = None;
                }
            }
            Pop::Screen => {}
        }
        self.pop.wins.push(w);
    }

    /// Puts the page of a window back in the main window, as it was before
    /// it moved out, and brings the main window up.
    fn pop_back(&mut self, w: &mut PopWin, ctx: &egui::Context) {
        match w.what {
            Pop::Doc(id) => {
                self.section = Section::Docs;
                self.doc_open = Some(id);
                self.doc_preview = w.doc_preview;
                self.doc_mode_for = w.doc_mode_for;
                self.doc_find = std::mem::take(&mut w.doc_find);
            }
            Pop::Board(id) => {
                self.section = Section::Whiteboards;
                w.wb.open = Some(id);
                self.sweep.wb.swap_moment(&mut w.wb);
            }
            Pop::Meeting(id) => {
                self.section = Section::Meetings;
                self.meeting_open = Some(id);
            }
            Pop::Task(id) => self.open_task = Some(id),
            Pop::Screen => {}
        }
        ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, ViewportCommand::Focus);
    }

    /// The window's title, or None when its page is gone (deleted, taken
    /// out of reach, the huddle over): the window then closes.
    fn pop_title(&self, what: Pop) -> Option<String> {
        let or = |name: &str, none: &str| -> String {
            if name.trim().is_empty() {
                tr(none).to_string()
            } else {
                name.to_string()
            }
        };
        match what {
            Pop::Doc(id) => self
                .data
                .docs
                .iter()
                .find(|d| d.id == id)
                .map(|d| or(&d.title, "Untitled")),
            Pop::Board(id) => self
                .data
                .extra
                .whiteboards
                .iter()
                .find(|w| w.id == id)
                .map(|w| or(&w.name, "Untitled whiteboard")),
            Pop::Meeting(id) => self
                .data
                .extra
                .meetings
                .iter()
                .find(|m| m.id == id)
                .map(|m| or(&m.title, "Meeting")),
            Pop::Task(id) => self.task(id).map(|t| or(&t.name, "Task")),
            Pop::Screen => {
                let ch = self.huddle.channel?;
                self.huddle_has_others_screen()
                    .then(|| format!("{} \u{00B7} {}", tr("Shared screen"), self.huddle_place(ch)))
            }
        }
    }

    /// Once a frame: the pages' windows, and the page asked to move out.
    pub(super) fn popout_windows(&mut self, ctx: &egui::Context) {
        if ctx.embed_viewports() {
            // one window: the pages go beside the main page (popout_split)
            if let Some(what) = self.pop.out.take() {
                self.pop_out(what, ctx);
                self.pop.active = Some(what);
                ctx.request_repaint();
            }
            return;
        }
        let wins = std::mem::take(&mut self.pop.wins);
        let mut keep: Vec<PopWin> = vec![];
        for mut w in wins {
            if self.popout_window(ctx, &mut w) && !keep.iter().any(|k| k.what == w.what) {
                keep.push(w);
            }
        }
        // asked from inside a window (a task opened from a doc's link and
        // moved out, say): opened from the next frame on
        let more = std::mem::take(&mut self.pop.wins);
        self.pop.wins = keep;
        for w in more {
            if !self.popped(w.what) {
                self.pop.wins.push(w);
            }
        }
        // the page was drawn in the main window this frame: its window
        // shows it from the next frame on
        if let Some(what) = self.pop.out.take() {
            self.pop_out(what, ctx);
            ctx.request_repaint();
        }
    }

    /// One page's window; false once it closed.
    fn popout_window(&mut self, ctx: &egui::Context, w: &mut PopWin) -> bool {
        let Some(title) = self.pop_title(w.what) else {
            return false;
        };
        let (min, size) = match w.what {
            Pop::Doc(_) => ([420.0, 360.0], [900.0, 760.0]),
            Pop::Board(_) => ([480.0, 360.0], [1040.0, 740.0]),
            Pop::Meeting(_) => ([380.0, 360.0], [720.0, 760.0]),
            Pop::Task(_) => ([480.0, 420.0], [960.0, 760.0]),
            Pop::Screen => ([360.0, 240.0], [1120.0, 720.0]),
        };
        let mut builder = egui::ViewportBuilder::default()
            .with_title(title)
            .with_min_inner_size(min)
            .with_inner_size(size);
        if let Some(at) = w.at {
            builder = builder.with_position(at);
        }
        let id = egui::ViewportId::from_hash_of(("popout", w.what));
        if std::mem::take(&mut w.raise) {
            ctx.send_viewport_cmd_to(id, ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd_to(id, ViewportCommand::Focus);
        }
        let t = self.t();
        let mut out = PopOut::default();
        let fill = if w.what == Pop::Screen {
            super::huddle::PANEL_BG
        } else {
            t.bg
        };
        ctx.show_viewport_immediate(id, builder, |ctx, class| {
            if class == egui::ViewportClass::Embedded {
                // drawn beside the main page instead (popout_split)
                return;
            }
            super::ime::fix_window_input(&mut w.ime, ctx);
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(fill))
                .show(ctx, |ui| self.popout_body(ui, w, &[], &mut out));
            // pictures and videos dragged in from Finder attach to the task
            if let Pop::Task(tid) = w.what {
                for f in ctx.input(|i| {
                    i.raw
                        .dropped_files
                        .iter()
                        .filter_map(|f| f.path.clone())
                        .collect::<Vec<_>>()
                }) {
                    self.add_task_file(tid, f);
                }
            }
            out.close |= ctx.input(|i| i.viewport().close_requested());
        });
        if out.back {
            self.pop_back(w, ctx);
            return false;
        }
        !out.close
    }

    /// Inside a page's window: the bar on top and the page under it.
    /// `tabs`: where the screen is split, every page moved out (the bar
    /// shows them as tabs when there are several, and a close button).
    fn popout_body(
        &mut self,
        ui: &mut Ui,
        w: &mut PopWin,
        tabs: &[(Pop, String)],
        out: &mut PopOut,
    ) {
        let t = self.t();
        let was_tier = self.tier;
        // laid out for this window's width, not the main one's
        self.tier = super::shell::Tier::of(ui.max_rect().width());
        self.pop.inside = Some(w.what);
        let what = w.what;
        ui.push_id(("popout", what), |ui| {
            let screen = what == Pop::Screen;
            egui::TopBottomPanel::top(egui::Id::new(("popout_bar", what)))
                .frame(
                    egui::Frame::new()
                        .fill(if screen {
                            super::huddle::PANEL_BG
                        } else {
                            t.sidebar
                        })
                        .inner_margin(egui::Margin::symmetric(10, 6)),
                )
                .show_separator_line(!screen)
                .show_inside(ui, |ui| {
                    ui.horizontal(|ui| {
                        let kind = match what {
                            Pop::Doc(_) => "Doc",
                            Pop::Board(_) => "Whiteboard",
                            Pop::Meeting(_) => "Meeting",
                            Pop::Task(_) => "Task",
                            Pop::Screen => "Shared screen",
                        };
                        let fg = if screen {
                            Color32::from_gray(0xab)
                        } else {
                            t.text3
                        };
                        let split = ui.ctx().embed_viewports();
                        if tabs.len() > 1 {
                            for (p, name) in tabs {
                                let shown = fit_text(
                                    ui.painter(),
                                    name,
                                    &FontId::proportional(13.0),
                                    140.0,
                                );
                                let r = ui.selectable_label(*p == what, shown);
                                name_it(&r, &format!("Split tab {}", name));
                                if r.clicked() && *p != what {
                                    self.pop.active = Some(*p);
                                }
                            }
                        } else {
                            ui.label(RichText::new(tr(kind)).small().color(fg));
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if split {
                                let c = icon_button(ui, &t, Icon::Close, "", "Close window", false)
                                    .on_hover_text(tr("Close"));
                                if c.clicked() {
                                    out.close = true;
                                }
                            }
                            let b = ui
                                .add(ghost(egui::Button::new(
                                    RichText::new(tr("Back to main window")).color(fg),
                                )))
                                .on_hover_text(tr("Show it in the main window again"));
                            name_it(&b, "Back to main window");
                            if b.clicked() {
                                out.back = true;
                            }
                        });
                    });
                });
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(if screen {
                    super::huddle::PANEL_BG
                } else {
                    t.bg
                }))
                .show_inside(ui, |ui| match what {
                    Pop::Doc(id) => {
                        let main = (self.doc_open, self.doc_preview, self.doc_mode_for);
                        self.doc_open = Some(id);
                        self.doc_preview = w.doc_preview;
                        self.doc_mode_for = w.doc_mode_for;
                        std::mem::swap(&mut self.doc_find, &mut w.doc_find);
                        self.doc_editor(ui);
                        std::mem::swap(&mut self.doc_find, &mut w.doc_find);
                        let now = self.doc_open;
                        w.doc_preview = self.doc_preview;
                        w.doc_mode_for = self.doc_mode_for;
                        (self.doc_open, self.doc_preview, self.doc_mode_for) = main;
                        match now {
                            // another page of the doc picked in its Pages panel
                            Some(n) => w.what = Pop::Doc(n),
                            None => out.close = true,
                        }
                    }
                    Pop::Board(id) => {
                        w.wb.open = Some(id);
                        self.sweep.wb.swap_moment(&mut w.wb);
                        self.whiteboard_canvas(ui);
                        self.sweep.wb.swap_moment(&mut w.wb);
                        if w.wb.open != Some(id) {
                            out.close = true;
                        }
                    }
                    Pop::Meeting(id) => {
                        let main = self.meeting_open;
                        self.meeting_open = Some(id);
                        self.meeting_body(ui, false);
                        let now = self.meeting_open;
                        self.meeting_open = main;
                        if now != Some(id) {
                            out.close = true;
                        }
                    }
                    Pop::Task(id) => {
                        let main = self.open_task;
                        self.open_task = Some(id);
                        let closed = self.task_popout_body(ui, id);
                        let now = self.open_task;
                        self.open_task = main;
                        match now {
                            // previous / next, or a subtask opened from it
                            Some(n) if !closed => w.what = Pop::Task(n),
                            _ => out.close = true,
                        }
                    }
                    Pop::Screen => self.screen_window_body(ui),
                });
        });
        self.pop.inside = None;
        self.tier = was_tier;
        if std::mem::take(&mut self.pop.back) {
            out.back = true;
        }
    }

    /// Where the app has one window (the iPad, the click tests): before the
    /// main page, the moved-out page on the right of the screen, beside it.
    pub(super) fn popout_split(&mut self, ctx: &egui::Context) {
        let gone: Vec<Pop> = self
            .pop
            .wins
            .iter()
            .map(|w| w.what)
            .filter(|p| self.pop_title(*p).is_none())
            .collect();
        self.pop.wins.retain(|w| !gone.contains(&w.what));
        if !ctx.embed_viewports() || self.pop.wins.is_empty() {
            self.pop.split_w = 0.0;
            self.pop.active = None;
            return;
        }
        let tabs: Vec<(Pop, String)> = self
            .pop
            .wins
            .iter()
            .filter_map(|w| self.pop_title(w.what).map(|n| (w.what, n)))
            .collect();
        let i = self
            .pop
            .active
            .and_then(|a| self.pop.wins.iter().position(|w| w.what == a))
            .unwrap_or(self.pop.wins.len() - 1);
        let mut w = self.pop.wins.remove(i);
        self.pop.active = Some(w.what);
        let t = self.t();
        let room = ctx.available_rect().width();
        let mut panel = egui::SidePanel::right("popout_split")
            .frame(egui::Frame::new().fill(if w.what == Pop::Screen {
                super::huddle::PANEL_BG
            } else {
                t.bg
            }))
            .show_separator_line(true);
        panel = if room < SPLIT_FROM {
            panel.resizable(false).exact_width(room)
        } else {
            panel
                .resizable(true)
                // half, but the main page keeps a medium window's width
                // where it can (the rail and the page beside each other)
                .default_width(
                    (room * 0.5)
                        .min(room - super::shell::Tier::MEDIUM_FROM)
                        .max(320.0)
                        .round(),
                )
                .width_range(320.0..=room - 360.0)
        };
        let mut out = PopOut::default();
        let shown = panel.show(ctx, |ui| {
            self.popout_body(ui, &mut w, &tabs, &mut out);
        });
        self.pop.split_w = shown.response.rect.width();
        if out.back {
            self.pop_back(&mut w, ctx);
        } else if !out.close {
            let at = i.min(self.pop.wins.len());
            self.pop.wins.insert(at, w);
        }
        if out.back || out.close {
            // the next page moved out, if any, takes its place
            self.pop.active = None;
            ctx.request_repaint();
        }
    }

    /// The docs whose editing version history follows (doc_versions.rs):
    /// the main window's and those in windows of their own.
    pub(super) fn docs_being_edited(&self) -> Vec<u64> {
        let mut v: Vec<u64> = self.doc_open.into_iter().collect();
        for w in &self.pop.wins {
            if let Pop::Doc(id) = w.what {
                if !v.contains(&id) {
                    v.push(id);
                }
            }
        }
        v
    }
}
