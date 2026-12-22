// Task comments in the task window: the comment cards with their checklist
// items, @mentions and workboard:// links, reactions, replies, editing,
// deleting, assigning and resolving, and the per-task unsent drafts.

use super::nav::Link;
use super::*;

/// Reactions offered on a comment.
pub(super) const REACTIONS: [&str; 12] = [
    "\u{1F44D}",
    "\u{1F389}",
    "\u{2705}",
    "\u{1F440}",
    "\u{1F525}",
    "\u{1F64F}",
    "\u{1F604}",
    "\u{2764}",
    "\u{1F680}",
    "\u{1F615}",
    "\u{1F4AF}",
    "\u{1F44F}",
];

const UNCHECKED: &str = "\u{2610} ";
const CHECKED: &str = "\u{2611} ";

/// A piece of one comment line.
#[derive(Debug, PartialEq)]
pub(super) enum Seg<'a> {
    Text(&'a str),
    Mention(&'a str),
    Link(&'a str, Link),
}

/// Reads a link to a place here (any kind `nav::parse_link` knows) at the
/// start of `s`; returns where it points and how many bytes it takes
/// (trailing punctuation such as "," or "." is not part of it).
pub(super) fn parse_link(s: &str) -> Option<(Link, usize)> {
    if !s.starts_with("workboard://") && !s.starts_with("http") {
        return None;
    }
    let word = &s[..s.find(char::is_whitespace).unwrap_or(s.len())];
    let clean =
        word.trim_end_matches(|c: char| matches!(c, '/' | '.' | ',' | ')' | '>' | '"' | '\''));
    super::nav::parse_link(clean).map(|l| (l, clean.len()))
}

/// Splits a line into plain text, @mentions of the given people (longest
/// name first, so "@Alex Kim" wins over "@Alex"; a Latin name running on
/// into more letters isn't one) and workboard:// links.
pub(super) fn segments<'a>(line: &'a str, names: &[String]) -> Vec<Seg<'a>> {
    let mut out = vec![];
    let mut plain = 0;
    let mut i = 0;
    while i < line.len() {
        let rest = &line[i..];
        let mut hit: Option<(Seg<'a>, usize)> = None;
        if let Some((to, n)) = parse_link(rest) {
            hit = Some((Seg::Link(&line[i..i + n], to), n));
        } else if rest.starts_with('@') && (i == 0 || line[..i].ends_with(char::is_whitespace)) {
            // by the rule that decides who is told ("@Alexander" isn't Alex)
            let best = wb_sync::mentions::name_at(&rest[1..], names.iter().map(String::as_str));
            if let Some(n) = best {
                hit = Some((Seg::Mention(&line[i..i + 1 + n]), 1 + n));
            }
        }
        match hit {
            Some((seg, n)) => {
                if plain < i {
                    out.push(Seg::Text(&line[plain..i]));
                }
                out.push(seg);
                i += n;
                plain = i;
            }
            None => i += rest.chars().next().map_or(1, |c| c.len_utf8()),
        }
    }
    if plain < line.len() {
        out.push(Seg::Text(&line[plain..]));
    }
    out
}

/// Ticks or unticks the checklist item on line `line` of a comment.
pub(super) fn toggle_comment_check(text: &str, line: usize) -> String {
    text.split('\n')
        .enumerate()
        .map(|(i, l)| {
            if i != line {
                l.to_string()
            } else if let Some(r) = l.strip_prefix(UNCHECKED) {
                format!("{}{}", CHECKED, r)
            } else if let Some(r) = l.strip_prefix(CHECKED) {
                format!("{}{}", UNCHECKED, r)
            } else {
                l.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Adds my reaction, or takes it back.
pub(super) fn toggle_reaction(rs: &mut Vec<Reaction>, emoji: &str, me: u64) {
    if let Some(i) = rs.iter().position(|r| r.emoji == emoji) {
        let r = &mut rs[i];
        if let Some(p) = r.users.iter().position(|u| *u == me) {
            r.users.remove(p);
            if r.users.is_empty() {
                rs.remove(i);
            }
        } else {
            r.users.push(me);
        }
    } else {
        rs.push(Reaction {
            emoji: emoji.to_string(),
            users: vec![me],
        });
    }
}

/// The rows of the doc list a "[[" opens (in a comment or a message): the
/// docs offered (`App::doc_choices`). Returns the one clicked.
pub(super) fn doc_rows(ui: &mut Ui, t: &Theme, docs: &[(u64, String)]) -> Option<u64> {
    if docs.is_empty() {
        ui.label(RichText::new(tr("No docs by that name")).color(t.text3));
    }
    let mut out = None;
    for (id, title) in docs {
        let row = menu_row(ui, t, title, false, |p, c| {
            super::icons::line_icon_scaled(p, Icon::Docs, c, t.text2, 0.8)
        });
        if row.clicked() {
            out = Some(*id);
        }
    }
    out
}

/// What a click in a comment asked for; applied after the comments are drawn.
enum Act {
    Check { id: u64, line: usize },
    Link(Link),
    React { id: u64, emoji: String },
    Reply(u64),
    SendReply { parent: u64, text: String },
    Edit(u64),
    SaveEdit { id: u64, text: String },
    CancelEdit,
    Delete(u64),
    Assign { id: u64, to: Option<u64> },
    Resolve { id: u64, done: bool },
}

/// How a task's feed is made of its history (`App::feed_index`): the
/// lines shown at the top level (all but comments' replies) and each
/// comment's replies in order, as places in `activity`.
pub(super) struct FeedIndex {
    top: Vec<usize>,
    replies: HashMap<u64, Vec<usize>>,
    /// What it was worked out from: each line's (id, parent, comment).
    from: Vec<(u64, Option<u64>, bool)>,
}

impl FeedIndex {
    fn of(task: &Task) -> FeedIndex {
        let ids: HashSet<u64> = task
            .activity
            .iter()
            .filter(|a| a.comment)
            .map(|a| a.id)
            .collect();
        let is_reply = |a: &Activity| a.parent.is_some_and(|p| p != a.id && ids.contains(&p));
        let mut top = vec![];
        let mut replies: HashMap<u64, Vec<usize>> = HashMap::new();
        for (i, a) in task.activity.iter().enumerate() {
            if !is_reply(a) {
                top.push(i);
            }
            if a.comment {
                if let Some(p) = a.parent.filter(|p| *p != a.id) {
                    replies.entry(p).or_default().push(i);
                }
            }
        }
        FeedIndex {
            top,
            replies,
            from: Self::shape(task).collect(),
        }
    }

    fn shape(task: &Task) -> impl Iterator<Item = (u64, Option<u64>, bool)> + '_ {
        task.activity.iter().map(|a| (a.id, a.parent, a.comment))
    }

    /// Made from this history as it is now.
    fn fits(&self, task: &Task) -> bool {
        self.from.len() == task.activity.len() && self.from.iter().copied().eq(Self::shape(task))
    }
}

impl App {
    /// The feed of `task` (`FeedIndex`), kept while its history keeps its
    /// lines (checked line by line, no hashing): the task window asks on
    /// every frame.
    fn feed_index(&self, task: &Task) -> std::rc::Rc<FeedIndex> {
        if let Some((id, f)) = &*self.kept.feed.borrow() {
            if *id == task.id && f.fits(task) {
                return f.clone();
            }
        }
        let f = std::rc::Rc::new(FeedIndex::of(task));
        *self.kept.feed.borrow_mut() = Some((task.id, f.clone()));
        f
    }

    /// Each task keeps its own unsent comment: put the box's text away for
    /// the task it was typed in and bring back what was typed for `id`.
    pub(super) fn swap_comment_draft(&mut self, id: u64) {
        if self.comment.for_task == Some(id) {
            return;
        }
        let text = std::mem::take(&mut self.comment.text);
        if let Some(prev) = self.comment.for_task {
            if text.trim().is_empty() {
                self.comment.drafts.remove(&prev);
            } else {
                self.comment.drafts.insert(prev, text);
            }
        }
        self.comment.text = self.comment.drafts.remove(&id).unwrap_or_default();
        self.comment.for_task = Some(id);
    }

    /// The task window's comments and activity lines, oldest first.
    /// `q` keeps only comments containing it; `only_comments` hides the
    /// activity lines.
    /// `rows`: the feed's lines and comments out of sight only hold their
    /// place (see `LazyRows`).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn comment_feed(
        &mut self,
        ui: &mut Ui,
        task: &mut Task,
        q: Option<&str>,
        only_comments: bool,
        win_id: egui::Id,
        rows: &mut crate::widgets::LazyRows,
    ) {
        let t = self.t();
        let me = self.data.me;
        // the comment being edited or replied to is this task's, in this
        // workspace: ids repeat between workspaces, and the window's id is
        // the same for every task
        let scope = win_id.with(("comments", self.ws_file.as_str(), task.id));
        let edit_id = scope.with("comment_edit");
        let reply_id = scope.with("comment_reply");
        let mut editing: Option<(u64, String)> = ui.data(|d| d.get_temp(edit_id)).unwrap_or(None);
        let mut replying: Option<(u64, String)> = ui.data(|d| d.get_temp(reply_id)).unwrap_or(None);
        let names = self.kept_people_names();
        // which lines are comments' replies and each comment's replies, in
        // order: kept for the history as it is (not worked out on every frame)
        let feed = self.feed_index(task);
        let mut acts: Vec<Act> = vec![];
        let mut shown = 0;
        // with a menu open everything is drawn: its line may scroll away
        let all = any_menu_was_open(ui.ctx());
        for &i in &feed.top {
            let a = &task.activity[i];
            if let Some(q) = q {
                if !a.comment || !a.text.to_lowercase().contains(q) {
                    continue;
                }
            }
            if !a.comment && only_comments {
                continue;
            }
            shown += 1;
            let replies: Vec<&Activity> = feed
                .replies
                .get(&a.id)
                .map_or(vec![], |v| v.iter().map(|&r| &task.activity[r]).collect());
            let reply_open = replying.as_ref().is_some_and(|(p, _)| *p == a.id);
            let busy = all
                || reply_open
                || editing
                    .as_ref()
                    .is_some_and(|(e, _)| *e == a.id || replies.iter().any(|r| r.id == *e));
            let row_id = win_id.with(("feed_row", a.id, a.ts));
            if !busy && rows.skip(ui, row_id, || a.text.clone()) {
                continue;
            }
            let top = ui.cursor().top();
            if !a.comment {
                let who = self.who(a.author);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "\u{2022} {}",
                            crate::i18n::history_line(&who, &a.text)
                        ))
                        .small()
                        .color(t.text2),
                    );
                    ui.label(RichText::new(fmt_ago(a.ts)).small().color(t.text3));
                });
                rows.measured(ui, row_id, top);
                continue;
            }
            self.comment_card(ui, &t, a, &names, scope, &mut editing, &mut acts);
            if !replies.is_empty() || reply_open {
                ui.horizontal(|ui| {
                    ui.add_space(24.0);
                    ui.vertical(|ui| {
                        for r in &replies {
                            self.comment_card(ui, &t, r, &names, scope, &mut editing, &mut acts);
                        }
                        if let Some((_, text)) = replying.as_mut().filter(|(p, _)| *p == a.id) {
                            // Enter (or Cmd+Enter) sends, Shift+Enter is a new line
                            let send_key = super::chat::take_enter(ui, reply_id)
                                || (ui.memory(|m| m.has_focus(reply_id))
                                    && ui.input_mut(|i| {
                                        i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter)
                                    }));
                            let r = ui.add(
                                field_multi(text)
                                    .id(reply_id)
                                    .hint_text(tr("Reply..."))
                                    .desired_rows(2)
                                    .desired_width(f32::INFINITY),
                            );
                            name_field(&r, "Reply box");
                            focus_once(ui, &r);
                            ui.horizontal(|ui| {
                                let send = primary_button(ui, &t, tr("Reply"));
                                name_it(&send, "Send reply");
                                if (send.clicked() || send_key) && !text.trim().is_empty() {
                                    acts.push(Act::SendReply {
                                        parent: a.id,
                                        text: text.trim().to_string(),
                                    });
                                }
                                if ui.button(tr("Cancel")).clicked() {
                                    acts.push(Act::Reply(0));
                                }
                            });
                        }
                    });
                });
                ui.add_space(6.0);
            }
            rows.measured(ui, row_id, top);
        }
        if q.is_some() && shown == 0 {
            ui.label(RichText::new(tr("No comments match")).color(t.text3));
        }
        // only my own comments are edited or deleted
        let mine = |task: &Task, id: u64| {
            task.activity
                .iter()
                .any(|a| a.id == id && a.comment && a.author == me)
        };
        for act in acts {
            let find = |task: &mut Task, id: u64| task.activity.iter().position(|a| a.id == id);
            match act {
                Act::Check { id, line } => {
                    if let Some(i) = find(task, id) {
                        task.activity[i].text = toggle_comment_check(&task.activity[i].text, line);
                    }
                }
                Act::Link(to) => {
                    self.open_link_to(Some(to));
                }
                Act::React { id, emoji } => {
                    if let Some(i) = find(task, id) {
                        toggle_reaction(&mut task.activity[i].reactions, &emoji, me);
                    }
                }
                Act::Reply(id) => replying = (id != 0).then(|| (id, String::new())),
                Act::SendReply { parent, text } => {
                    let id = self.data.new_id();
                    let mentions = self.data.mentions_in(&text);
                    task.activity.push(Activity {
                        ts: now_ts(),
                        author: me,
                        text,
                        comment: true,
                        id,
                        parent: Some(parent),
                        mentions,
                        ..Default::default()
                    });
                    replying = None;
                }
                Act::Edit(id) => {
                    editing = task
                        .activity
                        .iter()
                        .find(|a| a.id == id && mine(task, id))
                        .map(|a| (id, a.text.clone()));
                }
                Act::SaveEdit { id, text } => {
                    if let Some(i) = find(task, id).filter(|_| mine(task, id)) {
                        if task.activity[i].text != text {
                            task.activity[i].mentions = crate::model::mentioned_ids(
                                &text,
                                &self.data.members,
                                &task.activity[i].mentions,
                            );
                            task.activity[i].text = text;
                            task.activity[i].edited = Some(now_ts());
                        }
                    }
                    editing = None;
                }
                Act::CancelEdit => editing = None,
                Act::Delete(id) if !mine(task, id) => {}
                Act::Delete(id) => {
                    task.activity.retain(|a| a.id != id && a.parent != Some(id));
                    if editing.as_ref().is_some_and(|(e, _)| *e == id) {
                        editing = None;
                    }
                    self.toast(tr("Comment deleted"));
                }
                Act::Assign { id, to } => {
                    if let Some(i) = find(task, id) {
                        task.activity[i].assignee = to;
                        task.activity[i].resolved = false;
                    }
                }
                Act::Resolve { id, done } => {
                    if let Some(i) = find(task, id) {
                        task.activity[i].resolved = done;
                    }
                }
            }
        }
        ui.data_mut(|d| {
            d.insert_temp(edit_id, editing);
            d.insert_temp(reply_id, replying);
        });
    }

    /// One comment (or reply) card.
    fn comment_card(
        &self,
        ui: &mut Ui,
        t: &Theme,
        a: &Activity,
        names: &[String],
        scope: egui::Id,
        editing: &mut Option<(u64, String)>,
        acts: &mut Vec<Act>,
    ) {
        let me = self.data.me;
        let mine = a.author == me;
        let who = self.who(a.author);
        let fill = if a.post { t.accent_bg } else { t.card };
        egui::Frame::new()
            .fill(fill)
            .stroke(Stroke::new(1.0_f32, t.border))
            .corner_radius(8)
            .inner_margin(egui::Margin::same(10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    if let Some(m) = self.data.member(a.author) {
                        let (r, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
                        paint_avatar(ui.painter(), r.center(), 10.0, m, fill);
                    }
                    ui.label(RichText::new(&who).strong());
                    if a.post {
                        chip(
                            ui,
                            tr("Post"),
                            if t.dark { t.accent_text } else { t.primary },
                        );
                    }
                    ui.label(RichText::new(fmt_ago(a.ts)).small().color(t.text3));
                    if a.edited.is_some() {
                        ui.label(RichText::new(tr("(edited)")).small().color(t.text3));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let more = super::icons::icon_button(
                            ui,
                            &t,
                            Icon::Dots,
                            "",
                            "Comment actions",
                            false,
                        );
                        click_menu(&more, |ui| {
                            tighten(ui);
                            ui.set_min_width(200.0);
                            if a.parent.is_none()
                                && menu_item(ui, &t, Icon::Reply, tr("Reply")).clicked()
                            {
                                acts.push(Act::Reply(a.id));
                                ui.close_menu();
                            }
                            if mine && menu_item(ui, &t, Icon::Edit, tr("Edit")).clicked() {
                                acts.push(Act::Edit(a.id));
                                ui.close_menu();
                            }
                            menu_sub(ui, &t, Icon::PersonPlus, tr("Assign comment"), |ui| {
                                ui.set_max_width(240.0);
                                for m in self.data.members.iter().filter(|m| !m.invited) {
                                    let ring = t.card;
                                    if menu_pick_painted(
                                        ui,
                                        &t,
                                        m.shown(),
                                        a.assignee == Some(m.id),
                                        |p, c| paint_avatar(p, c, 9.0, m, ring),
                                    )
                                    .clicked()
                                    {
                                        acts.push(Act::Assign {
                                            id: a.id,
                                            to: Some(m.id),
                                        });
                                        ui.close_menu();
                                    }
                                }
                                if a.assignee.is_some()
                                    && menu_item(ui, &t, Icon::Close, tr("Unassign")).clicked()
                                {
                                    acts.push(Act::Assign { id: a.id, to: None });
                                    ui.close_menu();
                                }
                            });
                            let (done_icon, done_label) = if a.resolved {
                                (Icon::Undo, tr("Reopen"))
                            } else {
                                (Icon::Check, tr("Resolve"))
                            };
                            if menu_item(ui, &t, done_icon, done_label).clicked() {
                                acts.push(Act::Resolve {
                                    id: a.id,
                                    done: !a.resolved,
                                });
                                ui.close_menu();
                            }
                            if menu_item(ui, &t, Icon::Copy, tr("Copy text")).clicked() {
                                ui.ctx().copy_text(a.text.clone());
                                ui.close_menu();
                            }
                            if mine {
                                ui.separator();
                                if menu_item_danger(ui, &t, Icon::Trash, tr("Delete comment"))
                                    .clicked()
                                {
                                    acts.push(Act::Delete(a.id));
                                    ui.close_menu();
                                }
                            }
                        });
                        let react = super::icons::icon_button(
                            ui,
                            &t,
                            Icon::Smile,
                            "",
                            "Add reaction",
                            false,
                        );
                        popup(ui, &react, ui.id().with(("react", a.id)), 180.0, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                for e in REACTIONS {
                                    if ui
                                        .add(ghost(egui::Button::new(RichText::new(e).size(18.0))))
                                        .clicked()
                                    {
                                        acts.push(Act::React {
                                            id: a.id,
                                            emoji: e.to_string(),
                                        });
                                        close_popup(ui);
                                    }
                                }
                            });
                        });
                    });
                });
                // assigned: who, and the tick that resolves it
                if let Some(to) = a.assignee {
                    ui.horizontal(|ui| {
                        let name = self
                            .data
                            .member(to)
                            .map(|m| m.shown().to_string())
                            .unwrap_or_else(|| tr("someone").into());
                        // the same check box as everywhere else
                        let mut on = a.resolved;
                        let tick = crate::widgets::check(ui, &mut on, "");
                        name_it(
                            &tick,
                            if a.resolved {
                                "Reopen comment"
                            } else {
                                "Resolve comment"
                            },
                        );
                        if tick.clicked() {
                            acts.push(Act::Resolve {
                                id: a.id,
                                done: !a.resolved,
                            });
                        }
                        let label = if a.resolved {
                            trf!("Resolved \u{00B7} assigned to {}", name)
                        } else {
                            trf!("Assigned to {}", name)
                        };
                        ui.label(RichText::new(label).small().color(if a.resolved {
                            t.text3
                        } else {
                            t.text2
                        }));
                    });
                } else if a.resolved {
                    ui.label(RichText::new(tr("Resolved")).small().color(t.text3));
                }
                match editing.as_mut().filter(|(id, _)| *id == a.id && mine) {
                    Some((_, text)) => {
                        let edit_box = ui.id().with("comment_edit_box");
                        // Enter (or Cmd+Enter) saves, Shift+Enter is a new line
                        let save_key = super::chat::take_enter(ui, edit_box)
                            || (ui.memory(|m| m.has_focus(edit_box))
                                && ui.input_mut(|i| {
                                    i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter)
                                }));
                        let r = ui.add(
                            field_multi(text)
                                .id(edit_box)
                                .desired_rows(2)
                                .desired_width(f32::INFINITY),
                        );
                        name_field(&r, "Edit comment box");
                        focus_once(ui, &r);
                        // emptied: saving deletes the comment instead of doing
                        // nothing; the first Save only asks, a second one deletes
                        let deletes = text.trim().is_empty();
                        let arm_id = scope.with(("comment_empty_delete", a.id));
                        let armed = deletes && ui.data(|d| d.get_temp(arm_id)).unwrap_or(false);
                        if !deletes {
                            ui.data_mut(|d| d.remove::<bool>(arm_id));
                        }
                        ui.horizontal(|ui| {
                            let name = if armed {
                                "Click again to delete"
                            } else if deletes {
                                "Delete comment"
                            } else {
                                "Save"
                            };
                            let save = primary_button(ui, t, tr(name));
                            name_it(
                                &save,
                                if armed {
                                    "Click again to delete"
                                } else if deletes {
                                    "Delete comment"
                                } else {
                                    "Save comment"
                                },
                            );
                            if (save.clicked() || save_key) && armed {
                                ui.data_mut(|d| d.remove::<bool>(arm_id));
                                acts.push(Act::Delete(a.id));
                            } else if (save.clicked() || save_key) && deletes {
                                ui.data_mut(|d| d.insert_temp(arm_id, true));
                            } else if save.clicked() || save_key {
                                acts.push(Act::SaveEdit {
                                    id: a.id,
                                    text: text.trim().to_string(),
                                });
                            }
                            if ui.button(tr("Cancel")).clicked() {
                                ui.data_mut(|d| d.remove::<bool>(arm_id));
                                acts.push(Act::CancelEdit);
                            }
                        });
                    }
                    None => self.comment_body(ui, t, a, names, acts),
                }
                if !a.reactions.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        for rc in &a.reactions {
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
                            let who: Vec<String> = rc
                                .users
                                .iter()
                                .filter_map(|u| self.data.member(*u))
                                .map(|m| m.shown().to_string())
                                .collect();
                            if ui.add(b).on_hover_text(who.join(", ")).clicked() {
                                acts.push(Act::React {
                                    id: a.id,
                                    emoji: rc.emoji.clone(),
                                });
                            }
                        }
                    });
                }
            });
        ui.add_space(6.0);
    }

    /// A comment's text: checklist items tick, @mentions stand out, and
    /// workboard:// links show the name of what they point to and open it.
    fn comment_body(
        &self,
        ui: &mut Ui,
        t: &Theme,
        a: &Activity,
        names: &[String],
        acts: &mut Vec<Act>,
    ) {
        let (link, link_hover) = if t.dark {
            (t.accent_text, t.text)
        } else {
            (t.primary, t.accent_text)
        };
        for (li, line) in a.text.split('\n').enumerate() {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let mut rest = line;
                let check = if let Some(r) = line.strip_prefix(UNCHECKED) {
                    Some((false, r))
                } else {
                    line.strip_prefix(CHECKED).map(|r| (true, r))
                };
                if let Some((done, r)) = check {
                    rest = r;
                    let mut on = done;
                    let b = crate::widgets::check(ui, &mut on, "");
                    name_it(&b, &format!("Tick {}", r.trim()));
                    if b.clicked() {
                        acts.push(Act::Check { id: a.id, line: li });
                    }
                    ui.add_space(4.0);
                }
                if rest.is_empty() {
                    ui.label(" ");
                }
                for seg in segments(rest, names) {
                    match seg {
                        Seg::Text(s) => {
                            let mut rt = RichText::new(s).color(t.text);
                            if check.is_some_and(|(done, _)| done) {
                                rt = rt.strikethrough().color(t.text3);
                            }
                            ui.add(egui::Label::new(rt).wrap());
                        }
                        Seg::Mention(s) => {
                            let (fg, bg) = t.mention();
                            ui.label(RichText::new(s).color(fg).background_color(bg).strong());
                        }
                        Seg::Link(s, to) => {
                            // shown by the name of what it points to; the
                            // address itself when that isn't here to name
                            let title = self.link_title(to);
                            let shown = title.as_deref().unwrap_or(s);
                            let r = ui.add(
                                egui::Label::new(RichText::new(shown).color(link).underline())
                                    .sense(Sense::click()),
                            );
                            let r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
                            let r = if title.is_some() {
                                r.on_hover_text(s)
                            } else {
                                r
                            };
                            name_it(&r, shown);
                            if r.hovered() {
                                ui.painter().hline(
                                    r.rect.x_range(),
                                    r.rect.bottom(),
                                    Stroke::new(1.0_f32, link_hover),
                                );
                            }
                            if r.clicked() {
                                acts.push(Act::Link(to));
                            }
                        }
                    }
                }
            });
        }
    }
}
