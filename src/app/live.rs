// Seeing each other on a page people look at together, on a team server:
// who else has it open (their faces in a corner), their pointers moving
// with their names, and a short line in a bubble by a pointer. "/" while no
// text field has the cursor, or Cmd+/ (Ctrl+/ off the Mac) anywhere, opens
// my bubble; what I type shows to the others as I type it, up to
// wb_net::SAY_MAX characters; Enter leaves it up for SAY_SHOWS, Esc takes
// it away. On whiteboards, doc pages, boards of tasks and dashboards.
// A click on someone's face follows them: their page opens and the page
// moves to keep their pointer in view, with a frame in their colour round
// it saying whom I follow; Esc (or a click on the face or the label) ends
// it, as does going to another page myself.
// Nothing is saved: the server only passes it on (`wb_net::Msg::Here`).
//
// Each page says where it is while it's drawn (`live_mark`): which page,
// the part of the window it shows in, where its own (0, 0) is on the
// screen and how big its units are, so a pointer lands on the same spot of
// the page however the page is scrolled, panned or zoomed. After the pages
// `live_tick` sends where my pointer is and draws everyone else's. Only
// the main window's page counts (not one opened in a window of its own).

use super::*;
use egui::Pos2;
use std::time::{Duration, Instant};
use wb_net::{HerePage, Msg, SAY_MAX};

/// How long a bubble stays up after Enter.
pub(super) const SAY_SHOWS: Duration = Duration::from_secs(5);
/// Someone not heard from for this long has gone (they say they're there
/// every HERE_AGAIN_SECS).
pub(super) const HERE_GONE: Duration = Duration::from_secs(10);
const HERE_EVERY: Duration = Duration::from_millis(wb_net::HERE_EVERY_MS);
const HERE_AGAIN: Duration = Duration::from_secs(wb_net::HERE_AGAIN_SECS);
/// The text box of my bubble.
pub(super) const BUBBLE_ID: &str = "live_bubble_text";

/// Where this frame's page is on the screen (see `live_mark`).
#[derive(Clone, Debug)]
pub(super) struct LiveFrame {
    pub(super) page: HerePage,
    /// the part of the window the page shows in
    pub(super) clip: Rect,
    /// where the page's (0, 0) is on the screen
    pub(super) origin: Pos2,
    /// screen points to one page unit
    pub(super) scale: f32,
    /// the top right corner of the faces of the others here
    pub(super) faces: Pos2,
}

impl LiveFrame {
    fn to_page(&self, p: Pos2) -> [f32; 2] {
        let v = (p - self.origin) / self.scale;
        [v.x, v.y]
    }
    fn to_screen(&self, a: [f32; 2]) -> Pos2 {
        self.origin + vec2(a[0], a[1]) * self.scale
    }
}

/// What I last told the server.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Told {
    pub(super) page: HerePage,
    pub(super) at: Option<[f32; 2]>,
    pub(super) say: Option<String>,
}

/// Someone else on a page.
#[derive(Clone, Debug)]
pub(super) struct Peer {
    pub(super) member: u64,
    pub(super) page: HerePage,
    /// their pointer, in page units, as they last said
    pub(super) at: Option<[f32; 2]>,
    /// where it is drawn: on its way to `at`, so it glides between words
    shown: Option<[f32; 2]>,
    pub(super) say: Option<String>,
    heard: Instant,
}

/// My bubble.
#[derive(Clone, Debug)]
pub(super) struct Bubble {
    pub(super) text: String,
    /// where it sits, in page units (with my pointer while it's on the page)
    at: [f32; 2],
    /// when Enter was pressed (it is no longer typed in then)
    pub(super) sent: Option<Instant>,
    /// the text box should take the keyboard
    focus: bool,
}

/// Following someone (a click on their face).
#[derive(Clone, Debug)]
pub(super) struct Follow {
    pub(super) member: u64,
    /// their page I last opened
    took: Option<HerePage>,
    /// frames to wait for that page to show before going by what shows
    wait: u8,
}

#[derive(Default)]
pub struct Live {
    pub(super) follow: Option<Follow>,
    /// the page drawn this frame (`live_mark`)
    pub(super) frame: Option<LiveFrame>,
    /// what I last told the server, and when
    pub(super) told: Option<Told>,
    told_at: Option<Instant>,
    /// say where I am on the next frame (someone new came to my page)
    again: bool,
    pub(super) peers: Vec<Peer>,
    pub(super) bubble: Option<Bubble>,
    last_tick: Option<Instant>,
}

impl App {
    /// The page `page` is being drawn in `clip`, with its (0, 0) at `origin`
    /// on the screen and `scale` points to its unit; the faces of the
    /// others there go with their top right corner at `faces`. Only on a
    /// team server, in the main window.
    pub(super) fn live_mark(
        &mut self,
        ui: &Ui,
        page: HerePage,
        clip: Rect,
        origin: Pos2,
        scale: f32,
        faces: Pos2,
    ) {
        if !self.on_server() || ui.ctx().viewport_id() != egui::ViewportId::ROOT {
            return;
        }
        let clip = clip.intersect(ui.clip_rect());
        if clip.width() <= 0.0 || clip.height() <= 0.0 || scale <= 0.0 {
            return;
        }
        self.live.frame = Some(LiveFrame {
            page,
            clip,
            origin,
            scale,
            faces,
        });
    }

    /// The server says `member` is on `page` (None: left it), pointing at
    /// `at`, with `say` in a bubble.
    pub(super) fn heard_here(
        &mut self,
        member: u64,
        page: Option<HerePage>,
        at: Option<[f32; 2]>,
        say: Option<String>,
    ) {
        if member == self.data.me {
            return;
        }
        let live = &mut self.live;
        let Some(page) = page else {
            live.peers.retain(|p| p.member != member);
            return;
        };
        let say = say
            .map(|s| wb_net::say_cut(s.trim()))
            .filter(|s| !s.is_empty());
        let mine = live.told.as_ref().is_some_and(|t| t.page == page);
        match live.peers.iter_mut().find(|p| p.member == member) {
            Some(p) => {
                if p.page != page {
                    // came to my page from another: tell them I'm here
                    live.again |= mine;
                    p.page = page;
                    p.shown = None;
                }
                p.at = at;
                p.say = say;
                p.heard = Instant::now();
            }
            None => {
                live.again |= mine;
                live.peers.push(Peer {
                    member,
                    page,
                    at,
                    shown: None,
                    say,
                    heard: Instant::now(),
                });
            }
        }
    }

    /// The others on `page`, each once, in the order they came.
    pub(super) fn live_here(&self, page: &HerePage) -> Vec<u64> {
        let mut out: Vec<u64> = vec![];
        for p in &self.live.peers {
            if &p.page == page && !out.contains(&p.member) {
                out.push(p.member);
            }
        }
        out
    }

    /// Before the pages: Esc takes my bubble away (before anything else
    /// takes the Esc, such as closing the page).
    /// Esc then ends following someone.
    pub(super) fn live_keys(&mut self, ctx: &egui::Context) {
        if self.live.bubble.is_none() && self.live.follow.is_none() || self.modal.is_some() {
            return;
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            if self.live.bubble.take().is_some() {
                ctx.memory_mut(|m| m.surrender_focus(egui::Id::new(BUBBLE_ID)));
            } else {
                self.live.follow = None;
            }
        }
    }

    /// Start following `member`, or stop when I already do.
    pub(super) fn live_follow(&mut self, member: u64) {
        if self
            .live
            .follow
            .as_ref()
            .is_some_and(|f| f.member == member)
        {
            self.live.follow = None;
            return;
        }
        // their page is the one I'm on (I clicked their face there)
        let took = self
            .live
            .peers
            .iter()
            .find(|p| p.member == member)
            .map(|p| p.page.clone());
        self.live.follow = Some(Follow {
            member,
            took,
            wait: 0,
        });
    }

    /// Whose pointer I follow on `page`, where it is (page units): the page
    /// moves to keep it in view.
    pub(super) fn live_follow_at(&self, page: &HerePage) -> Option<[f32; 2]> {
        let f = self.live.follow.as_ref()?;
        let p = self
            .live
            .peers
            .iter()
            .find(|p| p.member == f.member && &p.page == page)?;
        p.at
    }

    /// Open `page` (someone I follow went there). False when it isn't here
    /// for me.
    fn live_go(&mut self, page: &HerePage) -> bool {
        use super::nav::NavSpot;
        let id = page.id;
        let spot = |section| NavSpot {
            section,
            loc: self.loc,
            item: Some(id),
        };
        let s = match page.kind.as_str() {
            wb_net::HERE_WHITEBOARD => spot(Section::Whiteboards),
            wb_net::HERE_DOC => spot(Section::Docs),
            wb_net::HERE_DASHBOARD => spot(Section::Dashboards),
            wb_net::HERE_BOARD => {
                let loc = if id == 0 {
                    Some(Location::Everything)
                } else {
                    [
                        Location::List(id),
                        Location::Folder(id),
                        Location::Space(id),
                    ]
                    .into_iter()
                    .find(|l| self.data.location_exists(*l))
                };
                let Some(loc) = loc else { return false };
                NavSpot {
                    section: Section::Home,
                    loc,
                    item: None,
                }
            }
            _ => return false,
        };
        if !self.nav_spot_exists(&s) {
            return false;
        }
        self.show_nav_spot(s);
        if page.kind == wb_net::HERE_BOARD {
            self.view = ViewKind::Board;
        }
        true
    }

    /// Following someone: open the page they go to; stop when they leave,
    /// or when I go to another page myself.
    fn live_follow_step(&mut self, ctx: &egui::Context, frame: Option<&LiveFrame>) {
        let Some(fo) = self.live.follow.clone() else {
            return;
        };
        let name = self
            .data
            .member(fo.member)
            .map_or_else(|| tr("Someone").to_string(), |m| m.shown().to_string());
        let Some(page) = self
            .live
            .peers
            .iter()
            .find(|p| p.member == fo.member)
            .map(|p| p.page.clone())
        else {
            self.live.follow = None;
            self.toast(trf!("Stopped following {}: they left the page", name));
            return;
        };
        if fo.took.as_ref() != Some(&page) {
            if self.live_go(&page) {
                self.live.follow = Some(Follow {
                    took: Some(page),
                    wait: 3,
                    ..fo
                });
                ctx.request_repaint();
            } else {
                self.live.follow = None;
                self.toast(trf!(
                    "Stopped following {}: you can't open their page",
                    name
                ));
            }
            return;
        }
        if fo.wait > 0 {
            if let Some(f) = &mut self.live.follow {
                f.wait -= 1;
            }
            ctx.request_repaint();
            return;
        }
        if frame.is_none_or(|f| f.page != page) {
            // I went somewhere else
            self.live.follow = None;
        }
    }

    /// While following: a frame in their colour round the page, and at its
    /// top "Following Bo · Esc to stop" (a click on it stops too).
    fn live_follow_frame(&mut self, ctx: &egui::Context, f: &LiveFrame) {
        let Some(m) = self
            .live
            .follow
            .as_ref()
            .and_then(|fo| self.data.member(fo.member))
        else {
            return;
        };
        let color = rgb(m.color);
        let ink = ink_on(color);
        let text = trf!("Following {} \u{b7} Esc to stop", m.shown());
        ctx.layer_painter(egui::LayerId::new(
            egui::Order::Middle,
            egui::Id::new("live_follow_frame"),
        ))
        .rect_stroke(
            f.clip.shrink(1.5),
            0.0,
            Stroke::new(3.0_f32, color),
            egui::StrokeKind::Inside,
        );
        let mut stop = false;
        egui::Area::new(egui::Id::new("live_follow_label"))
            .order(egui::Order::Middle)
            .fixed_pos(pos2(f.clip.center().x, f.clip.top()))
            .pivot(Align2::CENTER_TOP)
            .show(ctx, |ui| {
                let g = ui
                    .painter()
                    .layout_no_wrap(text.clone(), FontId::proportional(12.5), ink);
                let pad = vec2(12.0, 5.0);
                let (r, resp) = ui.allocate_exact_size(g.size() + pad * 2.0, Sense::click());
                ui.painter().rect_filled(
                    r,
                    egui::CornerRadius {
                        nw: 0,
                        ne: 0,
                        sw: 8,
                        se: 8,
                    },
                    color,
                );
                ui.painter().galley(r.min + pad, g, ink);
                resp.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &text)
                });
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                stop = resp.clicked();
            });
        if stop {
            self.live.follow = None;
        }
    }

    /// Following someone on a page that scrolls: scroll it (`ui` is inside
    /// its scroll area) so their pointer stays clear of the edges.
    pub(super) fn live_follow_scroll(&self, ui: &Ui, page: &HerePage, origin: Pos2, scale: f32) {
        let Some(at) = self.live_follow_at(page) else {
            return;
        };
        let clip = ui.clip_rect();
        let tip = origin + vec2(at[0], at[1]) * scale;
        let inner = clip.shrink2(clip.size() * 0.25);
        if !inner.contains(tip) {
            ui.scroll_to_rect(Rect::from_center_size(tip, clip.size() * 0.5), None);
        }
    }

    /// After the pages: open my bubble on its keys, say where my pointer is,
    /// and draw the others' pointers and faces on the page.
    pub(super) fn live_tick(&mut self, ctx: &egui::Context) {
        let frame = self.live.frame.take();
        let now = Instant::now();
        let dt = self
            .live
            .last_tick
            .replace(now)
            .map_or(0.0, |t| now.duration_since(t).as_secs_f32().min(0.2));
        let connected = self.sync_rt.net_status == Some(wb_net::Status::Connected);
        if !connected {
            // nobody hears me, and what I knew may be old; once back, my
            // page goes again at once
            self.live.peers.clear();
        }
        let online = self.sync_rt.online.clone();
        self.live.peers.retain(|p| {
            p.heard.elapsed() < HERE_GONE && online.as_ref().is_none_or(|o| o.contains(&p.member))
        });
        self.live_follow_step(ctx, frame.as_ref());
        let Some(f) = frame else {
            self.live.bubble = None;
            self.live_send(ctx, None, now, connected);
            return;
        };
        if self
            .live
            .bubble
            .as_ref()
            .is_some_and(|b| b.sent.is_some_and(|t| t.elapsed() >= SAY_SHOWS))
        {
            self.live.bubble = None;
        }
        let pointer = ctx
            .input(|i| i.pointer.hover_pos())
            .filter(|p| f.clip.contains(*p));
        if self.live.bubble.is_none() && self.wants_bubble(ctx) {
            let at = pointer.map_or_else(|| f.to_page(f.clip.center()), |p| f.to_page(p));
            self.live.bubble = Some(Bubble {
                text: String::new(),
                at,
                sent: None,
                focus: true,
            });
        }
        if let (Some(b), Some(p)) = (&mut self.live.bubble, pointer) {
            b.at = f.to_page(p);
        }
        self.live_bubble(ctx, &f);
        let bubble = self.live.bubble.as_ref();
        let want = Told {
            page: f.page.clone(),
            at: pointer.map(|p| f.to_page(p)).or(bubble.map(|b| b.at)),
            say: bubble
                .map(|b| wb_net::say_cut(b.text.trim()))
                .filter(|s| !s.is_empty()),
        };
        self.live_send(ctx, Some(want), now, connected);
        self.live_pointers(ctx, &f, dt);
        self.live_faces(ctx, &f);
        self.live_follow_frame(ctx, &f);
        if let Some(left) = self
            .live
            .bubble
            .as_ref()
            .and_then(|b| b.sent)
            .map(|t| SAY_SHOWS.saturating_sub(t.elapsed()))
        {
            ctx.request_repaint_after(left);
        }
    }

    /// My bubble's keys: Cmd+/ anywhere, "/" while no text field has the
    /// cursor (as in Figma), not under a dialog or the task window.
    fn wants_bubble(&mut self, ctx: &egui::Context) -> bool {
        if self.modal.is_some() || self.open_task.is_some() || self.touch.enabled {
            return false;
        }
        let in_field = ctx
            .memory(|m| m.focused())
            .is_some_and(|f| egui::TextEdit::load_state(ctx, f).is_some());
        ctx.input_mut(|i| {
            if i.consume_key(egui::Modifiers::COMMAND, egui::Key::Slash) {
                return true;
            }
            if in_field {
                return false;
            }
            let key = i.consume_key(egui::Modifiers::NONE, egui::Key::Slash);
            let typed = i
                .events
                .iter()
                .any(|e| matches!(e, egui::Event::Text(s) if s == "/"));
            if typed {
                // nothing else types it
                i.events
                    .retain(|e| !matches!(e, egui::Event::Text(s) if s == "/"));
            }
            key || typed
        })
    }

    /// Tell the server where I am when it changed (a moving pointer at most
    /// every HERE_EVERY), again every HERE_AGAIN, and that I left.
    fn live_send(
        &mut self,
        ctx: &egui::Context,
        want: Option<Told>,
        now: Instant,
        connected: bool,
    ) {
        let live = &mut self.live;
        if !connected {
            live.told = None;
            live.told_at = None;
            return;
        }
        // (no connection in tests: what would go is kept all the same)
        let net = self.sync_rt.net.as_ref();
        let Some(want) = want else {
            if let (Some(_), Some(net)) = (live.told.take(), net) {
                net.send(Msg::Here {
                    member: None,
                    page: None,
                    at: None,
                    say: None,
                });
            }
            return;
        };
        let since = live
            .told_at
            .map_or(Duration::MAX, |t| now.duration_since(t));
        let changed = live.told.as_ref() != Some(&want);
        let new_page = live.told.as_ref().is_none_or(|t| t.page != want.page);
        let new_say = live.told.as_ref().is_none_or(|t| t.say != want.say);
        let due = new_page
            || live.again
            || (changed && (since >= HERE_EVERY || new_say))
            || since >= HERE_AGAIN;
        if due {
            if let Some(net) = net {
                net.send(Msg::Here {
                    member: None,
                    page: Some(want.page.clone()),
                    at: want.at,
                    say: want.say.clone(),
                });
            }
            live.told = Some(want);
            live.told_at = Some(now);
            live.again = false;
            ctx.request_repaint_after(HERE_AGAIN);
        } else if changed {
            ctx.request_repaint_after(HERE_EVERY.saturating_sub(since));
        } else {
            ctx.request_repaint_after(HERE_AGAIN.saturating_sub(since));
        }
    }

    /// My bubble by my pointer: a text box while I type, then the line.
    fn live_bubble(&mut self, ctx: &egui::Context, f: &LiveFrame) {
        let Some(mut b) = self.live.bubble.take() else {
            return;
        };
        let color = self
            .data
            .member(self.data.me)
            .map_or(self.t().primary, |m| rgb(m.color));
        let ink = ink_on(color);
        let at = f.to_screen(b.at) + vec2(14.0, 18.0);
        let id = egui::Id::new(BUBBLE_ID);
        let mut keep = true;
        egui::Area::new(egui::Id::new("live_bubble"))
            .order(egui::Order::Foreground)
            .fixed_pos(at)
            .constrain_to(f.clip)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(color)
                    .corner_radius(egui::CornerRadius {
                        nw: 2,
                        ne: 14,
                        sw: 14,
                        se: 14,
                    })
                    .inner_margin(egui::Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        let font = FontId::proportional(13.5);
                        if b.sent.is_some() {
                            ui.label(RichText::new(&b.text).font(font).color(ink));
                            return;
                        }
                        let hint = tr("Say something");
                        let w = ui.fonts(|fo| {
                            let shown = if b.text.is_empty() {
                                hint
                            } else {
                                b.text.as_str()
                            };
                            fo.layout_no_wrap(shown.to_string(), font.clone(), ink)
                                .size()
                                .x
                        });
                        let r = ui.add(
                            egui::TextEdit::singleline(&mut b.text)
                                .id(id)
                                .char_limit(SAY_MAX)
                                .frame(false)
                                .font(font)
                                .text_color(ink)
                                .hint_text(RichText::new(hint).color(ink.gamma_multiply(0.7)))
                                .desired_width((w + 6.0).clamp(60.0, 260.0)),
                        );
                        name_field(&r, "Cursor chat");
                        if std::mem::take(&mut b.focus) {
                            r.request_focus();
                        } else if r.lost_focus() {
                            // Enter, or a click somewhere else: up for a
                            // while, or gone when nothing was typed
                            if b.text.trim().is_empty() {
                                keep = false;
                            } else {
                                b.sent = Some(Instant::now());
                            }
                        }
                    });
            });
        if keep {
            self.live.bubble = Some(b);
        }
    }

    /// The others' pointers on the page, each with their name (or their
    /// bubble) in their colour.
    fn live_pointers(&mut self, ctx: &egui::Context, f: &LiveFrame, dt: f32) {
        let p = ctx
            .layer_painter(egui::LayerId::new(
                egui::Order::Middle,
                egui::Id::new("live_pointers"),
            ))
            .with_clip_rect(f.clip);
        // a quick glide: most of the way in a tenth of a second
        let k = 1.0 - (-dt * 22.0).exp();
        let mut moving = false;
        let mut drawn: Vec<u64> = vec![];
        for peer in self.live.peers.iter_mut().filter(|x| x.page == f.page) {
            let Some(at) = peer.at else {
                peer.shown = None;
                continue;
            };
            if drawn.contains(&peer.member) {
                continue;
            }
            drawn.push(peer.member);
            let shown = match peer.shown {
                Some(s) => {
                    let n = [s[0] + (at[0] - s[0]) * k, s[1] + (at[1] - s[1]) * k];
                    let left = ((at[0] - n[0]).powi(2) + (at[1] - n[1]).powi(2)).sqrt() * f.scale;
                    if left > 0.3 {
                        moving = true;
                        n
                    } else {
                        at
                    }
                }
                None => at,
            };
            peer.shown = Some(shown);
            let Some(m) = self.data.member(peer.member) else {
                continue;
            };
            let tip = f.to_screen(shown);
            if !f.clip.expand(4.0).contains(tip) {
                continue;
            }
            paint_pointer(&p, tip, rgb(m.color), m.shown(), peer.say.as_deref());
        }
        if moving {
            ctx.request_repaint();
        }
    }

    /// The faces of the others on the page, in a corner of it, with their
    /// names on hover; a click on one follows them (again: stops).
    fn live_faces(&mut self, ctx: &egui::Context, f: &LiveFrame) {
        let here: Vec<u64> = self
            .live_here(&f.page)
            .into_iter()
            .filter(|m| self.data.member(*m).is_some())
            .collect();
        if here.is_empty() {
            return;
        }
        let t = self.t();
        const R: f32 = 12.0;
        const STEP: f32 = R * 1.75;
        const MAX: usize = 4;
        let n = here.len().min(MAX);
        let more = here.len().saturating_sub(MAX);
        let w = 2.0 * (R + 3.0) + (n as f32 - 1.0) * STEP + if more > 0 { 26.0 } else { 0.0 };
        let names: Vec<String> = here
            .iter()
            .filter_map(|m| self.data.member(*m))
            .map(|m| m.shown().to_string())
            .collect();
        let label = trf!("Viewing now: {}", names.join(", "));
        let following = self.live.follow.as_ref().map(|fo| fo.member);
        let mut clicked = None;
        egui::Area::new(egui::Id::new("live_faces"))
            .order(egui::Order::Middle)
            .fixed_pos(f.faces)
            .pivot(Align2::RIGHT_TOP)
            .show(ctx, |ui| {
                let (r, resp) =
                    ui.allocate_exact_size(vec2(w + 8.0, 2.0 * (R + 3.0) + 8.0), Sense::hover());
                resp.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &label)
                });
                if more > 0 {
                    resp.on_hover_text(names.join("\n"));
                }
                let p = ui.painter();
                p.rect(
                    r,
                    egui::CornerRadius::same(255),
                    t.bg,
                    Stroke::new(1.0_f32, t.border),
                    egui::StrokeKind::Inside,
                );
                let mut x = r.left() + 4.0 + R + 3.0;
                for id in here.iter().take(MAX) {
                    let Some(m) = self.data.member(*id) else {
                        continue;
                    };
                    let c = pos2(x, r.center().y);
                    if following == Some(*id) {
                        p.circle_stroke(c, R + 4.5, Stroke::new(1.5_f32, t.text));
                    }
                    p.circle_filled(c, R + 3.0, rgb(m.color));
                    crate::widgets::paint_avatar(p, c, R, m, t.bg);
                    let face = Rect::from_center_size(c, vec2(STEP, 2.0 * (R + 3.0)));
                    let fr = ui.interact(face, ui.id().with(("live_face", *id)), Sense::click());
                    let what = if following == Some(*id) {
                        trf!("Stop following {}", m.shown())
                    } else {
                        trf!("Follow {}", m.shown())
                    };
                    fr.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &what)
                    });
                    if fr.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if fr.on_hover_text(what.clone()).clicked() {
                        clicked = Some(*id);
                    }
                    x += STEP;
                }
                if more > 0 {
                    p.text(
                        pos2(x + 2.0 - R * 0.6, r.center().y),
                        Align2::LEFT_CENTER,
                        format!("+{}", more),
                        FontId::proportional(11.5),
                        t.text2,
                    );
                }
            });
        if let Some(m) = clicked {
            self.live_follow(m);
        }
    }
}

/// Black or white, whichever reads better on `c`.
pub(super) fn ink_on(c: Color32) -> Color32 {
    let l = 0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32;
    if l > 170.0 {
        Color32::from_rgb(0x1a, 0x1a, 0x1a)
    } else {
        Color32::WHITE
    }
}

/// An arrow pointer with its tip at `tip` in `color`, and next to it a tag
/// with `name`, or a bubble with `say` and the name small above it.
fn paint_pointer(p: &egui::Painter, tip: Pos2, color: Color32, name: &str, say: Option<&str>) {
    let arrow: Vec<Pos2> = [
        (0.0, 0.0),
        (0.0, 16.0),
        (4.2, 12.4),
        (7.0, 18.6),
        (9.6, 17.4),
        (6.9, 11.4),
        (12.2, 11.2),
    ]
    .iter()
    .map(|(x, y)| tip + vec2(*x, *y))
    .collect();
    p.add(egui::Shape::convex_polygon(
        arrow,
        color,
        Stroke::new(1.3_f32, Color32::WHITE),
    ));
    let ink = ink_on(color);
    let at = tip + vec2(12.0, 17.0);
    let pad = vec2(8.0, 4.0);
    let corners = egui::CornerRadius {
        nw: 2,
        ne: 10,
        sw: 10,
        se: 10,
    };
    match say {
        None => {
            let g = p.layout_no_wrap(name.to_string(), FontId::proportional(11.5), ink);
            let r = Rect::from_min_size(at, g.size() + pad * 2.0);
            p.rect_filled(r, corners, color);
            p.galley(r.min + pad, g, ink);
        }
        Some(say) => {
            let small = p.layout_no_wrap(
                name.to_string(),
                FontId::proportional(10.0),
                ink.gamma_multiply(0.8),
            );
            let line = p.layout_no_wrap(say.to_string(), FontId::proportional(13.5), ink);
            let pad = vec2(10.0, 6.0);
            let w = small.size().x.max(line.size().x);
            let h = small.size().y + 1.0 + line.size().y;
            let r = Rect::from_min_size(at, vec2(w, h) + pad * 2.0);
            p.rect_filled(
                r,
                egui::CornerRadius {
                    ne: 14,
                    sw: 14,
                    se: 14,
                    nw: 2,
                },
                color,
            );
            p.galley(r.min + pad, small.clone(), ink);
            p.galley(r.min + pad + vec2(0.0, small.size().y + 1.0), line, ink);
        }
    }
}
