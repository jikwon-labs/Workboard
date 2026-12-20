// Comments on a whiteboard, as in Figma: the Comment tool (the speech
// bubble down the left) pins a short comment to a spot, shown there as its
// author's face. A click on a face opens a card with the whole comment, its
// reactions and its replies, where anyone can react or reply.

use super::*;
use crate::app::chat::{emoji_grid, QUICK_REACTIONS};
use crate::app::comments::toggle_reaction;
use crate::model::{wb_comment_text, WbComment, WbReply, WB_COMMENT_MAX};
use egui::Pos2;

/// A pin's size on screen (it stays this size at any zoom).
const PIN: f32 = 30.0;
/// The card's width.
const CARD_W: f32 = 272.0;

/// The comment being written or read on the board shown (not saved).
#[derive(Default)]
pub struct WbTalk {
    /// A comment being written: (board, the spot it points at).
    pub draft: Option<(u64, [f32; 2])>,
    pub text: String,
    /// The comment whose card is open: (board, comment).
    pub open: Option<(u64, u64)>,
    /// The reply being typed on the open card.
    pub reply: String,
    /// The text box still has to take the typing.
    pub focus: bool,
    /// Where the card was on screen last frame: the wheel over it is not
    /// for the board.
    pub card: Option<Rect>,
    /// The pins on screen this frame: the pen's pencil gives way to the
    /// pointing hand over them.
    pub pins: Vec<Rect>,
}

enum TalkAct {
    Open(u64),
    Close,
    Post,
    Reply,
    React(String),
    Delete,
    DeleteReply(u64),
}

/// A pin with its bottom left corner at `tip`: a round bubble with one
/// sharp corner pointing at the spot.
fn pin_rect(tip: Pos2) -> Rect {
    Rect::from_min_max(pos2(tip.x, tip.y - PIN), pos2(tip.x + PIN, tip.y))
}

fn paint_pin(p: &egui::Painter, t: &Theme, r: Rect, face: Option<&Member>, lit: bool) {
    let corners = egui::CornerRadius {
        nw: (PIN / 2.0) as u8,
        ne: (PIN / 2.0) as u8,
        se: (PIN / 2.0) as u8,
        sw: 2,
    };
    let shadow = egui::epaint::Shadow {
        offset: [0, 2],
        blur: 8,
        spread: 0,
        color: Color32::from_black_alpha(if t.dark { 90 } else { 40 }),
    };
    p.add(shadow.as_shape(r, corners));
    p.rect_filled(r, corners, if lit { t.primary } else { t.bg });
    p.rect_stroke(
        r,
        corners,
        Stroke::new(1.0_f32, if lit { t.primary } else { t.border }),
        egui::StrokeKind::Inside,
    );
    let c = r.center();
    match face {
        Some(m) => paint_avatar(p, c, PIN / 2.0 - 4.0, m, if lit { t.primary } else { t.bg }),
        None => paint_empty_avatar(p, c, PIN / 2.0 - 4.0, t.text3),
    }
}

/// A face in the card's rows.
fn face(ui: &mut Ui, t: &Theme, m: Option<&Member>, r: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(r * 2.0 + 2.0, r * 2.0 + 2.0), Sense::hover());
    match m {
        Some(m) => paint_avatar(ui.painter(), rect.center(), r, m, t.bg),
        None => paint_empty_avatar(ui.painter(), rect.center(), r, t.text3),
    }
}

/// A one-line box for a comment or reply, held to `WB_COMMENT_MAX`
/// characters, with how many are used beside it. True when Enter sent it.
fn short_box(
    ui: &mut Ui,
    t: &Theme,
    text: &mut String,
    id: egui::Id,
    hint: &str,
    name: &str,
) -> bool {
    let used = text.chars().count();
    let w = ui.available_width() - 44.0;
    let resp = ui.add(
        egui::TextEdit::singleline(text)
            .id(id)
            .char_limit(WB_COMMENT_MAX)
            .hint_text(hint)
            .desired_width(w),
    );
    name_field(&resp, name);
    ui.label(
        RichText::new(format!("{}/{}", used, WB_COMMENT_MAX))
            .size(11.0)
            .color(if used >= WB_COMMENT_MAX {
                t.danger
            } else {
                t.text3
            }),
    );
    resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
}

impl App {
    /// A click on the board with the Comment tool: a card open closes, else
    /// a new comment starts there (or the one being written moves there).
    pub(super) fn wb_comment_click(&mut self, wid: u64, at: [f32; 2]) {
        let talk = &mut self.sweep.wb.talk;
        if talk.open.take().is_some() {
            return;
        }
        if talk.draft.is_none_or(|d| d.0 != wid) {
            talk.text.clear();
        }
        talk.draft = Some((wid, at));
        talk.focus = true;
    }

    /// The comment pins on the board, and the card of the comment open or
    /// being written.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn wb_comments_layer(
        &mut self,
        ui: &mut Ui,
        t: &Theme,
        rect: Rect,
        origin: Pos2,
        view: WbView,
        wi: usize,
        space: bool,
        board_clicked: bool,
    ) {
        let wid = self.data.extra.whiteboards[wi].id;
        let me = self.data.me;
        // a click on the board with another tool puts the card away
        if board_clicked && !space && self.sweep.wb.tool != WbTool::Comment {
            self.sweep.wb.talk.open = None;
            self.sweep.wb.talk.draft = None;
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape))
            && (self.sweep.wb.talk.open.is_some() || self.sweep.wb.talk.draft.is_some())
        {
            self.sweep.wb.talk.open = None;
            self.sweep.wb.talk.draft = None;
        }
        // a comment deleted (here or by its author elsewhere) closes
        let open = self.sweep.wb.talk.open.filter(|o| o.0 == wid).map(|o| o.1);
        if open.is_some_and(|c| {
            !self.data.extra.whiteboards[wi]
                .comments
                .iter()
                .any(|x| x.id == c)
        }) {
            self.sweep.wb.talk.open = None;
        }
        let open = self.sweep.wb.talk.open.filter(|o| o.0 == wid).map(|o| o.1);
        let draft = self.sweep.wb.talk.draft.filter(|d| d.0 == wid).map(|d| d.1);
        let mut acts = vec![];
        let p = ui.painter_at(rect);
        let mut open_pin = None;
        let mut pins = vec![];
        for (i, c) in self.data.extra.whiteboards[wi].comments.iter().enumerate() {
            let pr = pin_rect(view.to_screen(origin, c.pos));
            if !pr.intersects(rect) {
                continue;
            }
            let lit = open == Some(c.id);
            let author = self.data.member(c.author);
            paint_pin(&p, t, pr, author, lit);
            if !c.replies.is_empty() {
                let bc = pr.right_top() + vec2(-2.0, 2.0);
                p.circle_filled(bc, 7.5, t.text);
                p.text(
                    bc,
                    Align2::CENTER_CENTER,
                    c.replies.len().min(99).to_string(),
                    FontId::proportional(9.0),
                    t.bg,
                );
            }
            if lit {
                open_pin = Some(pr);
            }
            if space || !rect.contains_rect(pr) {
                continue;
            }
            pins.push(pr);
            let r = ui.interact(
                pr,
                ui.id().with(("wb_comment_pin", wid, c.id)),
                Sense::click(),
            );
            name_it(&r, &format!("Comment {}", i + 1));
            if r.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            let who = author.map_or_else(|| tr("Someone").to_string(), |m| m.shown().to_string());
            if r.on_hover_text(format!("{}: {}", who, c.text)).clicked() {
                acts.push(if lit {
                    TalkAct::Close
                } else {
                    TalkAct::Open(c.id)
                });
            }
        }
        let mut card = None;
        if let Some(at) = draft {
            let pr = pin_rect(view.to_screen(origin, at));
            paint_pin(&p, t, pr, self.data.member(me), true);
            card = Some(self.wb_draft_card(ui, t, rect, pr, wid, &mut acts));
        } else if let (Some(cid), Some(pr)) = (open, open_pin) {
            if let Some(c) = self.data.extra.whiteboards[wi]
                .comments
                .iter()
                .find(|c| c.id == cid)
            {
                let c = c.clone();
                card = Some(self.wb_comment_card(ui, t, rect, pr, wid, &c, &mut acts));
            }
        }
        // replies under the comment open are read
        if let Some(cid) = open.filter(|_| card.is_some()) {
            self.wb_read_replies(wid, cid);
        }
        self.sweep.wb.talk.card = card;
        self.sweep.wb.talk.pins = pins;
        self.wb_talk_apply(wi, acts);
    }

    /// Where a card next to the pin `pin` goes: to its right, or to its
    /// left where the right runs off the board.
    fn card_area(&self, rect: Rect, pin: Rect, id: egui::Id) -> egui::Area {
        let x = if pin.right() + 8.0 + CARD_W + 26.0 > rect.right() {
            pin.left() - 8.0 - CARD_W - 26.0
        } else {
            pin.right() + 8.0
        };
        egui::Area::new(id)
            .fixed_pos(pos2(x, pin.top()))
            .constrain_to(rect.shrink(8.0))
            .order(egui::Order::Middle)
    }

    fn card_frame(t: &Theme) -> egui::Frame {
        egui::Frame::new()
            .fill(t.bg)
            .stroke(Stroke::new(1.0_f32, t.border))
            .corner_radius(12)
            .inner_margin(12)
            .shadow(egui::epaint::Shadow {
                offset: [0, 4],
                blur: 18,
                spread: 0,
                color: Color32::from_black_alpha(if t.dark { 80 } else { 28 }),
            })
    }

    /// The card a new comment is written in.
    fn wb_draft_card(
        &mut self,
        ui: &mut Ui,
        t: &Theme,
        rect: Rect,
        pin: Rect,
        wid: u64,
        acts: &mut Vec<TalkAct>,
    ) -> Rect {
        let area = self.card_area(rect, pin, egui::Id::new(("wb_comment_draft_card", wid)));
        let box_id = egui::Id::new(("wb_comment_draft", wid));
        let talk = &mut self.sweep.wb.talk;
        let shown = area.show(ui.ctx(), |ui| {
            Self::card_frame(t).show(ui, |ui| {
                ui.set_width(CARD_W);
                ui.horizontal(|ui| {
                    if short_box(
                        ui,
                        t,
                        &mut talk.text,
                        box_id,
                        tr("Add a comment"),
                        "New comment",
                    ) {
                        acts.push(TalkAct::Post);
                    }
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let ready = !talk.text.trim().is_empty();
                    let post = ui.add_enabled(ready, crate::widgets::primary_btn(t, tr("Post")));
                    name_it(&post, "Post comment");
                    if post.clicked() {
                        acts.push(TalkAct::Post);
                    }
                    let cancel = crate::widgets::secondary_button(ui, tr("Cancel"));
                    name_it(&cancel, "Cancel comment");
                    if cancel.clicked() {
                        acts.push(TalkAct::Close);
                    }
                });
            });
        });
        if std::mem::take(&mut talk.focus) {
            ui.memory_mut(|m| m.request_focus(box_id));
        }
        shown.response.rect
    }

    /// The card of an open comment: who wrote it and when, the whole text,
    /// its reactions, its replies and a box to reply.
    #[allow(clippy::too_many_arguments)]
    fn wb_comment_card(
        &mut self,
        ui: &mut Ui,
        t: &Theme,
        rect: Rect,
        pin: Rect,
        wid: u64,
        c: &WbComment,
        acts: &mut Vec<TalkAct>,
    ) -> Rect {
        let me = self.data.me;
        let area = self.card_area(rect, pin, egui::Id::new(("wb_comment_card", wid)));
        let reply_id = egui::Id::new(("wb_comment_reply", wid, c.id));
        let data = &self.data;
        let talk = &mut self.sweep.wb.talk;
        let name = |id: u64| {
            data.member(id)
                .map_or_else(|| tr("Someone").to_string(), |m| m.shown().to_string())
        };
        let shown = area.show(ui.ctx(), |ui| {
            Self::card_frame(t).show(ui, |ui| {
                ui.set_width(CARD_W);
                ui.horizontal(|ui| {
                    face(ui, t, data.member(c.author), 12.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.label(
                            RichText::new(name(c.author))
                                .font(crate::app::bold_font(ui.ctx(), 13.0))
                                .color(t.text),
                        );
                        ui.label(RichText::new(fmt_ago(c.ts)).size(11.0).color(t.text3));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let x = icon_button(ui, t, Icon::Close, "", "Close comment", false)
                            .on_hover_text(tr("Close"));
                        if x.clicked() {
                            acts.push(TalkAct::Close);
                        }
                        if c.author == me {
                            let d = icon_button(ui, t, Icon::Trash, "", "Delete comment", false)
                                .on_hover_text(tr("Delete comment"));
                            if d.clicked() {
                                acts.push(TalkAct::Delete);
                            }
                        }
                    });
                });
                ui.add_space(6.0);
                ui.add(egui::Label::new(RichText::new(&c.text).size(14.0).color(t.text)).wrap());
                ui.add_space(6.0);
                // reactions: each one's count (mine lit), then a button to add one
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                    for rc in &c.reactions {
                        let on = rc.users.contains(&me);
                        let b = Tint(
                            egui::Button::new(
                                RichText::new(format!("{} {}", rc.emoji, rc.users.len()))
                                    .size(12.0),
                            )
                            .fill(if on { t.selected_bg } else { t.hover })
                            .stroke(Stroke::new(1.0_f32, if on { t.primary } else { t.border }))
                            .corner_radius(10),
                        );
                        let who: Vec<String> = rc.users.iter().map(|u| name(*u)).collect();
                        let b = ui.add(b);
                        name_it(&b, &format!("Reaction {}", rc.emoji));
                        if b.on_hover_text(who.join(", ")).clicked() {
                            acts.push(TalkAct::React(rc.emoji.clone()));
                        }
                    }
                    let add = icon_button(ui, t, Icon::Smile, "", "Add reaction", false)
                        .on_hover_text(tr("Add reaction"));
                    popup(
                        ui,
                        &add,
                        egui::Id::new(("wb_comment_emoji", wid, c.id)),
                        248.0,
                        |ui| {
                            ui.horizontal(|ui| {
                                for e in QUICK_REACTIONS {
                                    let b = ui.add(ghost(
                                        egui::Button::new(RichText::new(e).size(18.0))
                                            .min_size(vec2(28.0, 28.0)),
                                    ));
                                    name_it(&b, e);
                                    if b.clicked() {
                                        acts.push(TalkAct::React(e.to_string()));
                                        close_popup(ui);
                                    }
                                }
                            });
                            ui.separator();
                            if let Some(e) = emoji_grid(ui) {
                                acts.push(TalkAct::React(e.to_string()));
                                close_popup(ui);
                            }
                        },
                    );
                });
                if !c.replies.is_empty() {
                    ui.add_space(4.0);
                    ui.separator();
                    egui::ScrollArea::vertical()
                        .id_salt(("wb_comment_replies", wid, c.id))
                        .max_height(220.0)
                        .show(ui, |ui| {
                            for (i, r) in c.replies.iter().enumerate() {
                                ui.horizontal(|ui| {
                                    face(ui, t, data.member(r.author), 9.0);
                                    ui.label(
                                        RichText::new(name(r.author))
                                            .font(crate::app::bold_font(ui.ctx(), 12.0))
                                            .color(t.text),
                                    );
                                    ui.label(
                                        RichText::new(fmt_ago(r.ts)).size(11.0).color(t.text3),
                                    );
                                    if r.author == me {
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                let d = icon_button(
                                                    ui,
                                                    t,
                                                    Icon::Trash,
                                                    "",
                                                    &format!("Delete reply {}", i + 1),
                                                    false,
                                                )
                                                .on_hover_text(tr("Delete reply"));
                                                if d.clicked() {
                                                    acts.push(TalkAct::DeleteReply(r.id));
                                                }
                                            },
                                        );
                                    }
                                });
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&r.text).size(13.0).color(t.text),
                                    )
                                    .wrap(),
                                );
                                ui.add_space(4.0);
                            }
                        });
                }
                ui.add_space(4.0);
                ui.separator();
                ui.horizontal(|ui| {
                    face(ui, t, data.member(me), 9.0);
                    if short_box(
                        ui,
                        t,
                        &mut talk.reply,
                        reply_id,
                        tr("Reply"),
                        "Reply to comment",
                    ) {
                        acts.push(TalkAct::Reply);
                    }
                });
            });
        });
        shown.response.rect
    }

    /// Marks the replies under a comment read (the Inbox's dot and badge).
    fn wb_read_replies(&mut self, wid: u64, cid: u64) {
        let me = self.data.me;
        let Some(c) = self
            .data
            .extra
            .whiteboards
            .iter()
            .find(|w| w.id == wid)
            .and_then(|w| w.comments.iter().find(|c| c.id == cid))
        else {
            return;
        };
        let keys: Vec<String> = c
            .replies
            .iter()
            .filter(|r| r.author != me)
            .map(|r| crate::app::nav::board_reply_key(wid, r.id))
            .filter(|k| !self.data.extra.replies_read.contains(k))
            .collect();
        if !keys.is_empty() {
            self.data.extra.replies_read.extend(keys);
            self.dirty = true;
        }
    }

    /// Moves the board's view so a comment's spot is in its middle.
    pub(crate) fn wb_show_comment(&mut self, wid: u64, cid: u64) {
        let Some(pos) = self
            .data
            .extra
            .whiteboards
            .iter()
            .find(|w| w.id == wid)
            .and_then(|w| w.comments.iter().find(|c| c.id == cid))
            .map(|c| c.pos)
        else {
            return;
        };
        let mut view = self.sweep.wb.view.get(&wid).copied().unwrap_or_default();
        // the board point in the middle of the view when it was last shown;
        // before it ever was, about the middle of a window
        let mid = self.sweep.wb.center.get(&wid).copied().unwrap_or_else(|| {
            let v = (vec2(420.0, 300.0) - view.pan) / view.zoom;
            [v.x, v.y]
        });
        view.pan += vec2(mid[0] - pos[0], mid[1] - pos[1]) * view.zoom;
        self.set_wb_view(wid, view);
    }

    fn wb_talk_apply(&mut self, wi: usize, acts: Vec<TalkAct>) {
        let me = self.data.me;
        let wid = self.data.extra.whiteboards[wi].id;
        let open = self.sweep.wb.talk.open.filter(|o| o.0 == wid).map(|o| o.1);
        for act in acts {
            match act {
                TalkAct::Open(id) => {
                    let talk = &mut self.sweep.wb.talk;
                    talk.open = Some((wid, id));
                    talk.draft = None;
                    talk.reply.clear();
                }
                TalkAct::Close => {
                    self.sweep.wb.talk.open = None;
                    self.sweep.wb.talk.draft = None;
                }
                TalkAct::Post => {
                    let Some((_, pos)) = self.sweep.wb.talk.draft.filter(|d| d.0 == wid) else {
                        continue;
                    };
                    let text = wb_comment_text(&self.sweep.wb.talk.text);
                    if text.is_empty() {
                        continue;
                    }
                    let id = self.data.new_id();
                    self.data.extra.whiteboards[wi].comments.push(WbComment {
                        id,
                        author: me,
                        pos,
                        text,
                        ts: now_ts(),
                        ..Default::default()
                    });
                    let talk = &mut self.sweep.wb.talk;
                    talk.draft = None;
                    talk.text.clear();
                    // it opens, so the reactions and replies are there
                    talk.open = Some((wid, id));
                    talk.reply.clear();
                    self.dirty = true;
                }
                TalkAct::Reply => {
                    let text = wb_comment_text(&self.sweep.wb.talk.reply);
                    let Some(cid) = open.filter(|_| !text.is_empty()) else {
                        continue;
                    };
                    let id = self.data.new_id();
                    let wb = &mut self.data.extra.whiteboards[wi];
                    if let Some(c) = wb.comments.iter_mut().find(|c| c.id == cid) {
                        c.replies.push(WbReply {
                            id,
                            author: me,
                            text,
                            ts: now_ts(),
                        });
                        self.sweep.wb.talk.reply.clear();
                        self.dirty = true;
                    }
                }
                TalkAct::React(emoji) => {
                    let wb = &mut self.data.extra.whiteboards[wi];
                    if let Some(c) =
                        open.and_then(|cid| wb.comments.iter_mut().find(|c| c.id == cid))
                    {
                        toggle_reaction(&mut c.reactions, &emoji, me);
                        self.dirty = true;
                    }
                }
                TalkAct::Delete => {
                    let wb = &mut self.data.extra.whiteboards[wi];
                    let before = wb.comments.len();
                    wb.comments
                        .retain(|c| !(Some(c.id) == open && c.author == me));
                    if wb.comments.len() != before {
                        self.sweep.wb.talk.open = None;
                        self.dirty = true;
                    }
                }
                TalkAct::DeleteReply(rid) => {
                    let wb = &mut self.data.extra.whiteboards[wi];
                    if let Some(c) =
                        open.and_then(|cid| wb.comments.iter_mut().find(|c| c.id == cid))
                    {
                        let before = c.replies.len();
                        c.replies.retain(|r| !(r.id == rid && r.author == me));
                        if c.replies.len() != before {
                            self.dirty = true;
                        }
                    }
                }
            }
        }
    }
}
