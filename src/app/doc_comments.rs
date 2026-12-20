// Comments on a doc's text, and emoji reactions to the doc (the model is in
// src/model/doc_comments.rs).
//
// Dragging over some of the text, in View or Edit, offers Comment beside it.
// The card it opens sits at the top right of the page; once the comment is
// posted the stretch shows highlighted and underlined, and a click on it
// opens its card again, with the replies under it and a box to reply. What I
// wrote I can change there. A click outside the card closes it; what was typed
// and not sent is there again when it is next opened. Each box takes
// @mentions: "@" (typed, or its button) lists the people, and the ones named
// hear of it. The doc's owner hears of a new comment (nav.rs
// `build_inbox_items`, and the team server's push in server/src/news.rs). Under the title, a row of the
// doc's reactions with a button to add one.

use super::icons::icon_button;
use super::*;
use crate::app::chat::{emoji_grid, QUICK_REACTIONS};
use crate::app::comments::toggle_reaction;
use crate::model::{doc_anchor, DocComment, DOC_QUOTE_MAX};
use egui::Pos2;

/// The card's width.
const CARD_W: f32 = 300.0;

/// The comment being written or read on the open doc (not saved).
#[derive(Default)]
pub(crate) struct DocTalk {
    /// The comment whose card is open: (doc, comment).
    pub open: Option<(u64, u64)>,
    /// A comment being written on a stretch: (doc, first character, end).
    pub draft: Option<(u64, usize, usize)>,
    pub text: String,
    /// The reply being typed on the open card.
    pub reply: String,
    /// The card listing every comment of this doc is open.
    pub list: Option<u64>,
    /// The stretch dragged over just now, that Comment would comment on.
    pub picked: Option<(u64, usize, usize)>,
    /// Where the Comment button beside it was last frame: pressing it ends
    /// the selection, and the stretch is kept while the pointer is on it.
    pub bubble: Option<Rect>,
    /// Where the card was last frame: a click on it is not on the page.
    pub card: Option<Rect>,
    /// The text box still has to take the typing.
    pub focus: bool,
    /// The open comment's stretch still has to be scrolled into view.
    pub reveal: bool,
    /// The comment or reply of mine being changed, and its new text.
    pub edit: Option<(u64, String)>,
    /// What `text` was typed for: the doc.
    pub text_of: Option<u64>,
    /// What `reply` and `edit` were typed on: (doc, comment).
    pub reply_of: Option<(u64, u64)>,
    /// The click of this frame opened what the card shows: it is no click
    /// outside it.
    pub opened: bool,
    /// The people picked from an @ list for what is being typed: of several
    /// with the same name, they are the ones meant (`mentioned_ids`).
    pub named: Vec<u64>,
}

impl DocTalk {
    /// Opens comment `cid` of doc `did`, with the reply or change being
    /// typed on it when that is where it was left.
    fn show(&mut self, did: u64, cid: u64) {
        self.open = Some((did, cid));
        self.draft = None;
        self.list = None;
        if self.reply_of != self.open {
            self.reply.clear();
            self.edit = None;
            self.reply_of = self.open;
        }
    }

    /// Closes the card; what was being typed stays for the next time.
    fn close(&mut self) {
        self.open = None;
        self.draft = None;
        self.list = None;
        self.card = None;
    }

    /// Closes the card and lets go of what was being typed.
    fn discard(&mut self) {
        self.close();
        self.text.clear();
        self.reply.clear();
        self.edit = None;
        self.named.clear();
    }
}

/// What the card asks for.
enum DocAct {
    Open(u64),
    List,
    Close,
    Post,
    Reply,
    Delete(u64),
    /// Change this comment or reply of mine.
    Edit(u64),
    SaveEdit,
    CancelEdit,
}

/// The highlight behind a commented stretch, and the line under it.
pub(super) fn mark_colors(t: &Theme, lit: bool) -> (Color32, Color32) {
    let fill = match (t.dark, lit) {
        (false, false) => Color32::from_rgba_unmultiplied(255, 214, 10, 56),
        (false, true) => Color32::from_rgba_unmultiplied(255, 200, 0, 120),
        (true, false) => Color32::from_rgba_unmultiplied(255, 204, 0, 40),
        (true, true) => Color32::from_rgba_unmultiplied(255, 204, 0, 92),
    };
    (fill, Color32::from_rgb(230, 160, 0))
}

/// Where characters `a..b` of the body are in a galley laid out at `pos`
/// whose first character is the body's character `start`: one rect for each
/// row they are on.
pub(super) fn range_rects(
    galley: &egui::Galley,
    pos: Pos2,
    start: usize,
    a: usize,
    b: usize,
) -> Vec<Rect> {
    let mut out = vec![];
    let mut at = start;
    for row in &galley.rows {
        if at >= b {
            break;
        }
        let n = row.char_count_excluding_newline();
        let (lo, hi) = (a.max(at), b.min(at + n));
        if lo < hi {
            out.push(Rect::from_min_max(
                pos2(pos.x + row.x_offset(lo - at), pos.y + row.min_y()),
                pos2(pos.x + row.x_offset(hi - at), pos.y + row.max_y()),
            ));
        }
        at += row.char_count_including_newline();
    }
    out
}

/// Where characters `a..b` of the body are among the labels a read doc was
/// drawn as (`docs::md_label`).
pub(super) fn runs_rects(runs: &[super::docs::MdRun], a: usize, b: usize) -> Vec<Rect> {
    runs.iter()
        .filter(|r| r.start < b && r.start + r.galley.text().chars().count() > a)
        .flat_map(|r| range_rects(&r.galley, r.pos, r.start, a, b))
        .collect()
}

/// The stretch of the body selected across a read doc's labels, from the
/// two ends of egui's label selection; None when an end is in no run.
pub(super) fn runs_selection(
    ctx: &egui::Context,
    runs: &[super::docs::MdRun],
) -> Option<(usize, usize)> {
    let (x, y) = egui::text_selection::LabelSelectionState::load(ctx).selection_ends()?;
    let at = |(id, i): (egui::Id, usize)| {
        runs.iter()
            .find(|r| r.id == id)
            .map(|r| r.start + i.min(r.galley.text().chars().count()))
    };
    let (a, b) = (at(x)?, at(y)?);
    Some((a.min(b), a.max(b)))
}

/// The text of a quote on the card: its first lines, cut short.
fn quote_shown(q: &str) -> String {
    let one: String = q
        .split('\n')
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let mut s: String = one.chars().take(140).collect();
    if one.chars().count() > 140 {
        s.push('\u{2026}');
    }
    s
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

/// A face in the card's rows.
fn face(ui: &mut Ui, t: &Theme, m: Option<&Member>, r: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(r * 2.0 + 2.0, r * 2.0 + 2.0), Sense::hover());
    match m {
        Some(m) => paint_avatar(ui.painter(), rect.center(), r, m, t.bg),
        None => paint_empty_avatar(ui.painter(), rect.center(), r, t.text3),
    }
}

/// Who the card's boxes can @mention, and the names that are tinted.
struct Who {
    /// Everyone's names, longest first (`kept_people_names`).
    names: std::rc::Rc<Vec<String>>,
    /// The people an @ list offers: everyone but me and those still invited.
    people: Vec<Member>,
}

/// What a box did this frame.
struct BoxSaid {
    /// Enter was pressed on something to send.
    send: bool,
    /// Its text changed.
    changed: bool,
    /// the keys its open @ list took (`mention_button`)
    keys: ListKeys,
}

/// A box for a comment or reply, its @mentions tinted as they will be once
/// sent. Enter sends it (Shift+Enter starts a new line).
fn talk_box(
    ui: &mut Ui,
    t: &Theme,
    text: &mut String,
    id: egui::Id,
    hint: &str,
    name: &str,
    who: &Who,
) -> BoxSaid {
    let mut lay = |ui: &Ui, s: &str, w: f32| super::chat::mention_layout(ui, s, w, &who.names, t);
    // Up, Down and Enter go to an open @ list before the box
    let keys = list_keys(ui, mention_list(id), id);
    let resp = ui.add(
        egui::TextEdit::multiline(text)
            .id(id)
            .hint_text(hint)
            .desired_rows(2)
            .return_key(egui::KeyboardShortcut::new(
                egui::Modifiers::SHIFT,
                egui::Key::Enter,
            ))
            .desired_width(f32::INFINITY)
            .layouter(&mut lay),
    );
    name_field(&resp, name);
    BoxSaid {
        send: resp.has_focus()
            && ui.input(|i| i.key_pressed(egui::Key::Enter) && !i.modifiers.shift)
            && !text.trim().is_empty(),
        changed: resp.changed(),
        keys,
    }
}

/// The id of the @ list of box `box_id`.
fn mention_list(box_id: egui::Id) -> egui::Id {
    box_id.with("mention_list")
}

/// The "@" at the end of a box's row of buttons and the people it lists.
/// Typing "@" at the start of a word in the box opens the list too, and the
/// letters after it narrow it (Escape closes it, not the card); the person picked goes in at the cursor as
/// "@name ", in place of what was typed for them.
fn mention_button(
    ui: &mut Ui,
    t: &Theme,
    box_id: egui::Id,
    text: &mut String,
    said: &BoxSaid,
    who: &Who,
    picked: &mut Vec<u64>,
) {
    let (changed, keys) = (said.changed, said.keys);
    let list = mention_list(box_id);
    let typed = super::chat::mention_at_cursor(ui.ctx(), box_id, text).map(|m| m.1.to_lowercase());
    // typing a name opens it; a space after the name (no name being typed
    // any more) closes it
    if changed {
        match typed {
            Some(_) => ui.memory_mut(|m| m.open_popup(list)),
            None if ui.memory(|m| m.is_popup_open(list)) => close_popup(ui),
            None => {}
        }
    }
    let q = typed.unwrap_or_default();
    let at = ui
        .add(ghost(
            egui::Button::new(RichText::new("@").color(t.text2)).min_size(vec2(24.0, 24.0)),
        ))
        .on_hover_text(tr("Mention someone"));
    name_it(&at, "Mention someone");
    let mut pick: Option<(u64, String)> = None;
    popup(ui, &at, list, 220.0, |ui| {
        let shown: Vec<&Member> = who
            .people
            .iter()
            .filter(|m| m.any_name(|n| n.to_lowercase().starts_with(&q)))
            .collect();
        if shown.is_empty() {
            ui.label(RichText::new(tr("No one by that name")).color(t.text3));
        }
        keys.count(ui, shown.len());
        for (i, m) in shown.into_iter().enumerate() {
            if menu_row(ui, t, m.shown(), keys.lit(i), |p, c| {
                paint_avatar(p, c, 8.0, m, t.card)
            })
            .clicked()
                || keys.picked(i)
            {
                pick = Some((m.id, m.shown().to_string()));
                close_popup(ui);
            }
        }
    });
    if let Some((id, name)) = pick {
        super::chat::put_mention(ui.ctx(), box_id, text, &format!("@{} ", name));
        if !picked.contains(&id) {
            picked.push(id);
        }
    }
}

/// A comment's or reply's text on the card, its @mentions tinted.
fn said_label(ui: &mut Ui, t: &Theme, text: &str, size: f32, names: &[String]) {
    let plain = egui::TextFormat::simple(egui::FontId::proportional(size), t.text);
    let (fg, bg) = t.mention();
    let mut job = egui::text::LayoutJob::default();
    let mut at = 0;
    for (a, b) in super::chat::mention_spans(text, names) {
        if at < a {
            job.append(&text[at..a], 0.0, plain.clone());
        }
        job.append(
            &text[a..b],
            0.0,
            egui::TextFormat {
                color: fg,
                background: bg,
                ..plain.clone()
            },
        );
        at = b;
    }
    if at < text.len() || job.sections.is_empty() {
        job.append(&text[at..], 0.0, plain);
    }
    ui.add(egui::Label::new(job).wrap());
}

/// The box a comment or reply of mine is changed in, in its text's place.
fn edit_box(ui: &mut Ui, t: &Theme, talk: &mut DocTalk, who: &Who, acts: &mut Vec<DocAct>) {
    let Some((id, text)) = &mut talk.edit else {
        return;
    };
    let box_id = egui::Id::new(("doc_comment_edit", *id));
    if std::mem::take(&mut talk.focus) {
        // the cursor after what it says
        super::docs::set_cursor(ui.ctx(), box_id, text.chars().count());
    }
    let said = talk_box(
        ui,
        t,
        text,
        box_id,
        tr("Edit comment"),
        "Edit doc comment",
        who,
    );
    if said.send {
        acts.push(DocAct::SaveEdit);
    }
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let ready = !text.trim().is_empty();
        let save = ui.add_enabled(ready, crate::widgets::primary_btn(t, tr("Save")));
        name_it(&save, "Save doc comment");
        if save.clicked() {
            acts.push(DocAct::SaveEdit);
        }
        let cancel = crate::widgets::secondary_button(ui, tr("Cancel"));
        name_it(&cancel, "Cancel editing");
        if cancel.clicked() {
            acts.push(DocAct::CancelEdit);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            mention_button(ui, t, box_id, text, &said, who, &mut talk.named);
        });
    });
}

impl App {
    /// The doc's reactions under its title: each emoji with how many left
    /// it (mine lit, a click takes mine back or adds it), then a button to
    /// add one. Someone who may not edit the doc sees them but can't react.
    pub(super) fn doc_reactions_row(&mut self, ui: &mut Ui, idx: usize) {
        let t = self.t();
        let me = self.data.me;
        let did = self.data.docs[idx].id;
        let can = self.doc_level(did) >= crate::sync::Level::Edit;
        if !can && self.data.docs[idx].reactions.is_empty() {
            return;
        }
        let mut pick: Option<String> = None;
        let data = &self.data;
        let name = |id: u64| {
            data.member(id)
                .map_or_else(|| tr("Someone").to_string(), |m| m.shown().to_string())
        };
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for rc in &data.docs[idx].reactions {
                let on = rc.users.contains(&me);
                let b = ui.add_enabled(
                    can,
                    Tint(
                        egui::Button::new(
                            RichText::new(format!("{} {}", rc.emoji, rc.users.len())).size(13.0),
                        )
                        .fill(if on { t.selected_bg } else { t.hover })
                        .stroke(Stroke::new(1.0_f32, if on { t.primary } else { t.border }))
                        .corner_radius(12)
                        .min_size(vec2(0.0, 26.0)),
                    ),
                );
                name_it(&b, &format!("Doc reaction {}", rc.emoji));
                let who: Vec<String> = rc.users.iter().map(|u| name(*u)).collect();
                if b.on_hover_text(who.join(", ")).clicked() {
                    pick = Some(rc.emoji.clone());
                }
            }
            if can {
                let add = icon_button(ui, &t, Icon::Smile, "", "Add reaction to doc", false)
                    .on_hover_text(tr("Add reaction"));
                popup(ui, &add, egui::Id::new(("doc_emoji", did)), 248.0, |ui| {
                    ui.horizontal(|ui| {
                        for e in QUICK_REACTIONS {
                            let b = ui.add(ghost(
                                egui::Button::new(RichText::new(e).size(18.0))
                                    .min_size(vec2(28.0, 28.0)),
                            ));
                            name_it(&b, e);
                            if b.clicked() {
                                pick = Some(e.to_string());
                                close_popup(ui);
                            }
                        }
                    });
                    ui.separator();
                    if let Some(e) = emoji_grid(ui) {
                        pick = Some(e.to_string());
                        close_popup(ui);
                    }
                });
            }
        });
        if let Some(e) = pick.filter(|_| can) {
            toggle_reaction(&mut self.data.docs[idx].reactions, &e, me);
            self.dirty = true;
        }
        ui.add_space(4.0);
    }

    /// The format bar's Comments button: how many comments the page has;
    /// a click opens the card listing them.
    pub(super) fn doc_comments_button(&mut self, ui: &mut Ui, idx: usize) {
        let t = self.t();
        let did = self.data.docs[idx].id;
        let n = self.data.docs[idx].comment_threads().len();
        let on = self.doc_talk.list == Some(did);
        let label = if n == 0 {
            tr("Comments").to_string()
        } else {
            format!("{} {}", tr("Comments"), n)
        };
        let b = icon_button(ui, &t, Icon::Chat, &label, "Doc comments", on)
            .on_hover_text(tr("All comments on this page"));
        if b.clicked() {
            let talk = &mut self.doc_talk;
            talk.opened = true;
            if on {
                talk.list = None;
            } else {
                talk.list = Some(did);
                talk.open = None;
                talk.draft = None;
            }
        }
    }

    /// After the page's text is drawn: paints the commented stretches
    /// behind it (into `back`), opens a comment clicked on (`click`), and
    /// offers Comment beside the stretch selected (`sel`). `rects` says
    /// where a stretch of the body is on screen.
    pub(super) fn doc_marks(
        &mut self,
        ui: &mut Ui,
        idx: usize,
        back: egui::layers::ShapeIdx,
        rects: &dyn Fn(usize, usize) -> Vec<Rect>,
        sel: Option<(usize, usize)>,
        click: Option<Pos2>,
    ) {
        let t = self.t();
        let doc = &self.data.docs[idx];
        let did = doc.id;
        let level = self.doc_level(did);
        let talk = &mut self.doc_talk;
        let open = talk.open.filter(|o| o.0 == did).map(|o| o.1);
        let mut marks: Vec<(Option<u64>, usize, usize)> = doc
            .comment_marks()
            .into_iter()
            .map(|(id, a, b)| (Some(id), a, b))
            .collect();
        if let Some((_, a, b)) = talk.draft.filter(|d| d.0 == did) {
            marks.push((None, a, b));
        }
        let mut shapes = vec![];
        let mut hit: Option<u64> = None;
        let pointer = ui.ctx().pointer_hover_pos();
        let mut hovered = false;
        let clip = ui.clip_rect();
        for (id, a, b) in &marks {
            let lit = id.is_none() || *id == open;
            let (fill, line) = mark_colors(&t, lit);
            let rs = rects(*a, *b);
            for r in &rs {
                if !clip.intersects(*r) {
                    continue;
                }
                shapes.push(egui::Shape::rect_filled(*r, 2.0, fill));
                shapes.push(egui::Shape::line_segment(
                    [r.left_bottom(), r.right_bottom()],
                    Stroke::new(1.5_f32, line),
                ));
                if let Some(id) = id {
                    if click.is_some_and(|p| r.contains(p)) {
                        // of two on the same spot, the newer (drawn last)
                        hit = Some(*id);
                    }
                    hovered |= pointer.is_some_and(|p| r.contains(p));
                }
            }
            if talk.reveal && *id == open {
                if let Some(first) = rs.first() {
                    ui.scroll_to_rect(first.expand(40.0), Some(Align::Center));
                }
                talk.reveal = false;
            }
        }
        ui.painter().set(back, egui::Shape::Vec(shapes));
        if hovered && sel.is_none_or(|(a, b)| a == b) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        // a click on a comment's stretch (a drag over it is no click) opens it
        let on_card = |p: Pos2| talk.card.is_some_and(|c| c.contains(p));
        if let (Some(id), Some(p)) = (hit, click) {
            if !on_card(p) {
                talk.show(did, id);
                talk.opened = true;
                self.doc_read_thread(did, id);
            }
        }
        // the stretch selected: Comment beside it (for someone who may comment)
        let talk = &mut self.doc_talk;
        let on_bubble = talk
            .bubble
            .is_some_and(|r| pointer.is_some_and(|p| r.contains(p)));
        match sel {
            Some((a, b)) if a < b && level >= crate::sync::Level::Comment => {
                talk.picked = Some((did, a, b));
            }
            _ if !on_bubble => talk.picked = None,
            _ => {}
        }
        let Some((_, a, b)) = talk.picked.filter(|p| p.0 == did) else {
            talk.bubble = None;
            return;
        };
        let Some(last) = rects(a, b).last().copied() else {
            talk.bubble = None;
            return;
        };
        let at = pos2(
            (last.right() - 40.0).clamp(clip.left(), (clip.right() - 110.0).max(clip.left())),
            (last.bottom() + 6.0).min(clip.bottom() - 34.0),
        );
        let mut start = false;
        let shown = egui::Area::new(egui::Id::new(("doc_comment_bubble", did)))
            .order(egui::Order::Foreground)
            .fixed_pos(at)
            .show(ui.ctx(), |ui| {
                egui::Frame::new()
                    .fill(t.bg)
                    .stroke(Stroke::new(1.0_f32, t.border))
                    .corner_radius(8)
                    .inner_margin(egui::Margin::symmetric(4, 2))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 2],
                        blur: 10,
                        spread: 0,
                        color: Color32::from_black_alpha(if t.dark { 80 } else { 30 }),
                    })
                    .show(ui, |ui| {
                        let b = icon_button(ui, &t, Icon::Chat, tr("Comment"), "Comment", false);
                        if b.clicked() {
                            start = true;
                        }
                    });
            });
        let talk = &mut self.doc_talk;
        talk.bubble = Some(shown.response.rect);
        if start {
            talk.draft = Some((did, a, b));
            talk.picked = None;
            talk.bubble = None;
            talk.open = None;
            talk.list = None;
            if talk.text_of != Some(did) {
                talk.text.clear();
                talk.text_of = Some(did);
            }
            talk.focus = true;
            talk.opened = true;
            let ctx = ui.ctx();
            let mut st = egui::text_selection::LabelSelectionState::load(ctx);
            st.clear_selection();
            st.store(ctx);
        }
    }

    /// The card at the top right of the page `main`: the comment being
    /// written, the one open, or the list of all of them.
    pub(super) fn doc_talk_card(&mut self, ui: &mut Ui, main: Rect, idx: usize) {
        let t = self.t();
        let me = self.data.me;
        let did = self.data.docs[idx].id;
        let talk = &mut self.doc_talk;
        // what was for another doc closes
        if talk.open.is_some_and(|o| o.0 != did) {
            talk.open = None;
        }
        if talk.draft.is_some_and(|d| d.0 != did) {
            talk.draft = None;
        }
        if talk.list.is_some_and(|l| l != did) {
            talk.list = None;
        }
        // a comment deleted (here or elsewhere) closes
        let doc = &self.data.docs[idx];
        if let Some((_, c)) = talk.open {
            if !doc
                .comments
                .iter()
                .any(|x| x.id == c && x.reply_to.is_none())
            {
                talk.open = None;
            }
        }
        if talk.open.is_none() && talk.draft.is_none() && talk.list.is_none() {
            talk.card = None;
            return;
        }
        // (Escape or a click with an @ list open is for the list)
        let list_open = self.menu_was_open;
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) && !list_open {
            // out of changing a comment first, then the card closes
            if talk.open.is_none() || talk.edit.take().is_none() {
                talk.discard();
                return;
            }
        }
        // a click outside it closes it (not the one that opened it)
        let opened = std::mem::take(&mut talk.opened);
        let outside = talk.card.is_some_and(|card| {
            ui.input(|i| {
                i.pointer.primary_clicked()
                    && i.pointer.interact_pos().is_some_and(|p| !card.contains(p))
            })
        });
        if outside && !opened && !list_open {
            talk.close();
            return;
        }
        let level = self.doc_level(did);
        let can_comment = level >= crate::sync::Level::Comment;
        let mut acts: Vec<DocAct> = vec![];
        let data = &self.data;
        let name = |id: u64| {
            data.member(id)
                .map_or_else(|| tr("Someone").to_string(), |m| m.shown().to_string())
        };
        let who = Who {
            names: self.kept_people_names(),
            people: data
                .members
                .iter()
                .filter(|m| m.id != me && !m.invited)
                .cloned()
                .collect(),
        };
        let doc = &data.docs[idx];
        let pos = pos2(main.right() - CARD_W - 24.0 - 24.0, main.top() + 48.0);
        let area = egui::Area::new(egui::Id::new(("doc_comment_card", did)))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .constrain_to(main.shrink(8.0));
        let talk = &mut self.doc_talk;
        let quote_block = |ui: &mut Ui, q: Option<&str>| {
            ui.horizontal(|ui| {
                let (bar, _) = ui.allocate_exact_size(vec2(3.0, 18.0), Sense::hover());
                ui.painter().rect_filled(bar, 1.0, mark_colors(&t, true).1);
                ui.add_space(4.0);
                let text = match q {
                    Some(q) => RichText::new(quote_shown(q)).size(12.0).color(t.text2),
                    None => RichText::new(tr("The commented text was removed"))
                        .size(12.0)
                        .italics()
                        .color(t.text3),
                };
                ui.add(egui::Label::new(text).wrap());
            });
        };
        let shown = area.show(ui.ctx(), |ui| {
            card_frame(&t).show(ui, |ui| {
                ui.set_width(CARD_W);
                if let Some((_, a, b)) = talk.draft {
                    // ---- a new comment on the stretch dragged over
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(tr("Comment"))
                                .font(crate::app::bold_font(ui.ctx(), 14.0))
                                .color(t.text),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let x = icon_button(ui, &t, Icon::Close, "", "Close comment", false)
                                .on_hover_text(tr("Close"));
                            if x.clicked() {
                                acts.push(DocAct::Close);
                            }
                        });
                    });
                    ui.add_space(4.0);
                    let q: String = doc.body.chars().skip(a).take(b - a).collect();
                    quote_block(ui, Some(&q));
                    ui.add_space(8.0);
                    let box_id = egui::Id::new(("doc_comment_draft", did));
                    let said = talk_box(
                        ui,
                        &t,
                        &mut talk.text,
                        box_id,
                        tr("Add a comment"),
                        "New doc comment",
                        &who,
                    );
                    if said.send {
                        acts.push(DocAct::Post);
                    }
                    if std::mem::take(&mut talk.focus) {
                        ui.memory_mut(|m| m.request_focus(box_id));
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let ready = !talk.text.trim().is_empty();
                        let post =
                            ui.add_enabled(ready, crate::widgets::primary_btn(&t, tr("Comment")));
                        name_it(&post, "Post doc comment");
                        if post.clicked() {
                            acts.push(DocAct::Post);
                        }
                        let cancel = crate::widgets::secondary_button(ui, tr("Cancel"));
                        name_it(&cancel, "Cancel doc comment");
                        if cancel.clicked() {
                            acts.push(DocAct::Close);
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            mention_button(
                                ui,
                                &t,
                                box_id,
                                &mut talk.text,
                                &said,
                                &who,
                                &mut talk.named,
                            );
                        });
                    });
                } else if let Some((_, cid)) = talk.open {
                    // ---- an open comment with its replies
                    let Some(c) = doc.comments.iter().find(|c| c.id == cid) else {
                        return;
                    };
                    let may_delete = |x: &DocComment| x.author == me || doc.owner == me;
                    let may_edit = |x: &DocComment| x.author == me && can_comment;
                    let when = |x: &DocComment| {
                        let ago = fmt_ago(x.ts);
                        if x.edited.is_some() {
                            format!("{} {}", ago, tr("(edited)"))
                        } else {
                            ago
                        }
                    };
                    let replies = doc.comment_replies(c.id);
                    // the one being changed was deleted elsewhere, or is
                    // not mine to change any more
                    if talk.edit.as_ref().is_some_and(|(id, _)| {
                        !std::iter::once(&c)
                            .chain(&replies)
                            .any(|x| x.id == *id && may_edit(x))
                    }) {
                        talk.edit = None;
                    }
                    ui.horizontal(|ui| {
                        face(ui, &t, data.member(c.author), 12.0);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            // the buttons on the right keep their room
                            ui.set_max_width((ui.available_width() - 136.0).max(60.0));
                            ui.add(
                                egui::Label::new(
                                    RichText::new(name(c.author))
                                        .font(crate::app::bold_font(ui.ctx(), 13.0))
                                        .color(t.text),
                                )
                                .truncate(),
                            );
                            ui.label(RichText::new(when(c)).size(11.0).color(t.text3));
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let x = icon_button(ui, &t, Icon::Close, "", "Close comment", false)
                                .on_hover_text(tr("Close"));
                            if x.clicked() {
                                acts.push(DocAct::Close);
                            }
                            if may_delete(c) {
                                let d =
                                    icon_button(ui, &t, Icon::Trash, "", "Delete comment", false)
                                        .on_hover_text(tr("Delete comment"));
                                if d.clicked() {
                                    acts.push(DocAct::Delete(c.id));
                                }
                            }
                            if may_edit(c) {
                                let e = icon_button(ui, &t, Icon::Edit, "", "Edit comment", false)
                                    .on_hover_text(tr("Edit comment"));
                                if e.clicked() {
                                    acts.push(DocAct::Edit(c.id));
                                }
                            }
                            let all = icon_button(ui, &t, Icon::List, "", "All comments", false)
                                .on_hover_text(tr("All comments on this page"));
                            if all.clicked() {
                                acts.push(DocAct::List);
                            }
                        });
                    });
                    ui.add_space(6.0);
                    let anchored = doc_anchor(&doc.body, &c.quote, c.at).is_some();
                    quote_block(ui, anchored.then_some(c.quote.as_str()));
                    ui.add_space(6.0);
                    if talk.edit.as_ref().is_some_and(|e| e.0 == c.id) {
                        edit_box(ui, &t, talk, &who, &mut acts);
                    } else {
                        said_label(ui, &t, &c.text, 14.0, &who.names);
                    }
                    if !replies.is_empty() {
                        ui.add_space(6.0);
                        ui.separator();
                        egui::ScrollArea::vertical()
                            .id_salt(("doc_comment_replies", did, c.id))
                            .max_height(240.0)
                            .show(ui, |ui| {
                                for (i, r) in replies.iter().enumerate() {
                                    ui.horizontal(|ui| {
                                        face(ui, &t, data.member(r.author), 9.0);
                                        ui.label(
                                            RichText::new(name(r.author))
                                                .font(crate::app::bold_font(ui.ctx(), 12.0))
                                                .color(t.text),
                                        );
                                        ui.label(RichText::new(when(r)).size(11.0).color(t.text3));
                                        if may_delete(r) {
                                            ui.with_layout(
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    let d = icon_button(
                                                        ui,
                                                        &t,
                                                        Icon::Trash,
                                                        "",
                                                        &format!("Delete reply {}", i + 1),
                                                        false,
                                                    )
                                                    .on_hover_text(tr("Delete reply"));
                                                    if d.clicked() {
                                                        acts.push(DocAct::Delete(r.id));
                                                    }
                                                    if !may_edit(r) {
                                                        return;
                                                    }
                                                    let e = icon_button(
                                                        ui,
                                                        &t,
                                                        Icon::Edit,
                                                        "",
                                                        &format!("Edit reply {}", i + 1),
                                                        false,
                                                    )
                                                    .on_hover_text(tr("Edit reply"));
                                                    if e.clicked() {
                                                        acts.push(DocAct::Edit(r.id));
                                                    }
                                                },
                                            );
                                        }
                                    });
                                    if talk.edit.as_ref().is_some_and(|e| e.0 == r.id) {
                                        edit_box(ui, &t, talk, &who, &mut acts);
                                    } else {
                                        said_label(ui, &t, &r.text, 13.0, &who.names);
                                    }
                                    ui.add_space(4.0);
                                }
                            });
                    }
                    // (no second box while one of them is being changed)
                    if can_comment && talk.edit.is_none() {
                        ui.add_space(4.0);
                        ui.separator();
                        let reply_id = egui::Id::new(("doc_comment_reply", did, c.id));
                        let said = talk_box(
                            ui,
                            &t,
                            &mut talk.reply,
                            reply_id,
                            tr("Reply"),
                            "Reply to doc comment",
                            &who,
                        );
                        if said.send {
                            acts.push(DocAct::Reply);
                        }
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            let ready = !talk.reply.trim().is_empty();
                            let b =
                                ui.add_enabled(ready, crate::widgets::primary_btn(&t, tr("Reply")));
                            name_it(&b, "Send doc reply");
                            if b.clicked() {
                                acts.push(DocAct::Reply);
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                mention_button(
                                    ui,
                                    &t,
                                    reply_id,
                                    &mut talk.reply,
                                    &said,
                                    &who,
                                    &mut talk.named,
                                );
                            });
                        });
                    }
                } else {
                    // ---- every comment on the page
                    let threads = doc.comment_threads();
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(tr("Comments"))
                                .font(crate::app::bold_font(ui.ctx(), 14.0))
                                .color(t.text),
                        );
                        ui.label(
                            RichText::new(threads.len().to_string())
                                .size(12.0)
                                .color(t.text3),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let x = icon_button(ui, &t, Icon::Close, "", "Close comments", false)
                                .on_hover_text(tr("Close"));
                            if x.clicked() {
                                acts.push(DocAct::Close);
                            }
                        });
                    });
                    ui.add_space(4.0);
                    if threads.is_empty() {
                        ui.label(
                            RichText::new(tr(
                                "No comments yet. Select some text and choose Comment.",
                            ))
                            .size(12.0)
                            .color(t.text3),
                        );
                    }
                    egui::ScrollArea::vertical()
                        .id_salt(("doc_comment_list", did))
                        .max_height(420.0)
                        .show(ui, |ui| {
                            for c in &threads {
                                let anchored = doc_anchor(&doc.body, &c.quote, c.at).is_some();
                                let n = doc.comment_replies(c.id).len();
                                let r = egui::Frame::new().inner_margin(6).corner_radius(8).show(
                                    ui,
                                    |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            face(ui, &t, data.member(c.author), 8.0);
                                            ui.label(
                                                RichText::new(name(c.author))
                                                    .font(crate::app::bold_font(ui.ctx(), 12.0))
                                                    .color(t.text),
                                            );
                                            ui.label(
                                                RichText::new(fmt_ago(c.ts))
                                                    .size(11.0)
                                                    .color(t.text3),
                                            );
                                        });
                                        quote_block(ui, anchored.then_some(c.quote.as_str()));
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(quote_shown(&c.text))
                                                    .size(13.0)
                                                    .color(t.text),
                                            )
                                            .wrap()
                                            .selectable(false),
                                        );
                                        if n > 0 {
                                            ui.label(
                                                RichText::new(if n == 1 {
                                                    tr("1 reply").to_string()
                                                } else {
                                                    trf!("{} replies", n)
                                                })
                                                .size(11.0)
                                                .color(t.primary),
                                            );
                                        }
                                    },
                                );
                                let resp = ui.interact(
                                    r.response.rect,
                                    egui::Id::new(("doc_comment_row", did, c.id)),
                                    Sense::click(),
                                );
                                if resp.hovered() {
                                    ui.painter().rect_filled(r.response.rect, 8.0, t.hover);
                                }
                                name_it(&resp, &format!("Comment by {}", name(c.author)));
                                if resp.clicked() {
                                    acts.push(DocAct::Open(c.id));
                                }
                            }
                        });
                }
            });
        });
        self.doc_talk.card = Some(shown.response.rect);
        self.doc_talk_apply(idx, acts);
    }

    fn doc_talk_apply(&mut self, idx: usize, acts: Vec<DocAct>) {
        let me = self.data.me;
        let did = self.data.docs[idx].id;
        for act in acts {
            match act {
                DocAct::Open(id) => {
                    self.doc_talk.show(did, id);
                    self.doc_talk.reveal = true;
                    self.doc_read_thread(did, id);
                }
                DocAct::List => {
                    let talk = &mut self.doc_talk;
                    talk.list = Some(did);
                    talk.open = None;
                }
                DocAct::Close => self.doc_talk.discard(),
                DocAct::Post => {
                    let Some((_, a, b)) = self.doc_talk.draft.filter(|d| d.0 == did) else {
                        continue;
                    };
                    let text = self.doc_talk.text.trim().to_string();
                    if text.is_empty() {
                        continue;
                    }
                    let doc = &self.data.docs[idx];
                    let quote: String =
                        doc.body.chars().skip(a).take(b.saturating_sub(a)).collect();
                    let quote: String = quote.chars().take(DOC_QUOTE_MAX).collect();
                    if quote.is_empty() {
                        continue;
                    }
                    let id = self.data.new_id();
                    let mentions = crate::model::mentioned_ids(
                        &text,
                        &self.data.members,
                        &self.doc_talk.named,
                    );
                    self.data.docs[idx].comments.push(DocComment {
                        id,
                        author: me,
                        quote,
                        at: a,
                        text,
                        ts: now_ts(),
                        reply_to: None,
                        edited: None,
                        mentions,
                    });
                    let talk = &mut self.doc_talk;
                    talk.text.clear();
                    talk.named.clear();
                    // it opens, so the replies are there
                    talk.show(did, id);
                    self.dirty = true;
                }
                DocAct::Reply => {
                    let text = self.doc_talk.reply.trim().to_string();
                    let Some(cid) = self
                        .doc_talk
                        .open
                        .filter(|o| o.0 == did && !text.is_empty())
                        .map(|o| o.1)
                    else {
                        continue;
                    };
                    let id = self.data.new_id();
                    let mentions = crate::model::mentioned_ids(
                        &text,
                        &self.data.members,
                        &self.doc_talk.named,
                    );
                    self.data.docs[idx].comments.push(DocComment {
                        id,
                        author: me,
                        text,
                        ts: now_ts(),
                        reply_to: Some(cid),
                        mentions,
                        ..Default::default()
                    });
                    self.doc_talk.reply.clear();
                    self.doc_talk.named.clear();
                    self.dirty = true;
                }
                DocAct::Edit(id) => {
                    let c = self.data.docs[idx].comments.iter().find(|c| c.id == id);
                    if let Some(c) = c.filter(|c| c.author == me) {
                        self.doc_talk.edit = Some((id, c.text.clone()));
                        self.doc_talk.focus = true;
                    }
                }
                DocAct::CancelEdit => {
                    self.doc_talk.edit = None;
                    self.doc_talk.named.clear();
                }
                DocAct::SaveEdit => {
                    let Some((id, text)) = self.doc_talk.edit.take() else {
                        continue;
                    };
                    let text = text.trim();
                    let picked = std::mem::take(&mut self.doc_talk.named);
                    let members = &self.data.members;
                    let doc = &mut self.data.docs[idx];
                    let c = doc.comments.iter_mut().find(|c| c.id == id);
                    // only my own, and only when it says something else now
                    if let Some(c) =
                        c.filter(|c| c.author == me && !text.is_empty() && c.text != text)
                    {
                        // the ones it named before stay meant, with the picks
                        let meant: Vec<u64> = c.mentions.iter().chain(&picked).copied().collect();
                        c.mentions = crate::model::mentioned_ids(text, members, &meant);
                        c.text = text.to_string();
                        c.edited = Some(now_ts());
                        self.dirty = true;
                    }
                }
                DocAct::Delete(id) => {
                    let doc = &mut self.data.docs[idx];
                    let owner = doc.owner == me;
                    let Some(c) = doc.comments.iter().find(|c| c.id == id) else {
                        continue;
                    };
                    if !(c.author == me || owner) {
                        continue;
                    }
                    let root = c.reply_to.is_none();
                    doc.remove_comment(id);
                    if root {
                        self.doc_talk.open = None;
                    }
                    self.dirty = true;
                }
            }
        }
    }

    /// Marks a comment and the replies under it read (the Inbox's dot and
    /// badge).
    pub(super) fn doc_read_thread(&mut self, did: u64, cid: u64) {
        let me = self.data.me;
        let Some(doc) = self.data.docs.iter().find(|d| d.id == did) else {
            return;
        };
        let keys: Vec<String> = doc
            .comments
            .iter()
            .filter(|c| (c.id == cid || c.reply_to == Some(cid)) && c.author != me)
            .map(|c| crate::app::nav::doc_comment_key(did, c.id))
            .filter(|k| !self.data.extra.replies_read.contains(k))
            .collect();
        if !keys.is_empty() {
            self.data.extra.replies_read.extend(keys);
            self.dirty = true;
        }
    }

    /// Shows a doc with one of its comments open (and its stretch in view),
    /// and marks it and its replies read.
    pub(super) fn open_doc_comment(&mut self, did: u64, cid: u64) {
        let Some(doc) = self.data.docs.iter().find(|d| d.id == did) else {
            return;
        };
        // a reply opens the comment it is under
        let root = doc
            .comments
            .iter()
            .find(|c| c.id == cid)
            .map(|c| c.reply_to.unwrap_or(c.id));
        self.open_task = None;
        self.section = Section::Docs;
        self.doc_open = Some(did);
        if let Some(root) = root {
            let talk = &mut self.doc_talk;
            talk.show(did, root);
            talk.reveal = true;
            talk.opened = true;
            self.doc_read_thread(did, root);
        }
    }
}
