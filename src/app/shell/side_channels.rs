// The sidebar's Channels section: the team's channels in their order, the
// same for everyone, and my own categories of them (model/channel_order.rs).
//
// Only the workspace's owner changes the order (on a team server; anyone
// alone or in a shared folder): by dragging a channel onto another, or with
// Move up / Move down in its right-click menu. Anyone sorts channels into
// categories of their own with Move to category in that menu, or by
// dragging a channel onto a category's name (onto the Channels heading
// takes it out again). A category's name folds it; its "..." renames,
// moves or deletes it.

use super::*;
use crate::app::parity::close_any;

/// A channel row being dragged in the sidebar.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct ChannelDrag(u64);

/// One channel row: its id, name and real unread count.
type Row = (u64, String, usize);

/// What a field for a category's name came to this frame.
enum NameField {
    Typing,
    Cancelled,
    Done(String),
}

impl App {
    /// Channels: each channel I can see (with its unread count and settings
    /// button), the ones in none of my categories first, then each category
    /// with its own; and the fields for a new category and a new channel.
    /// The heading's "+" is the only add button here (no "Add Channel" row
    /// under the list too).
    pub(super) fn sidebar_channels(
        &mut self,
        ui: &mut Ui,
        t: Theme,
        tc: Color32,
        filter: &str,
        ws: &str,
    ) {
        if !(filter.is_empty() || filter == "unread") || self.hidden("Channels") {
            return;
        }
        // the Unread filter uses the real count; a quiet channel only hides the badge
        let rows: Vec<Row> = self
            .data
            .channels_in_order()
            .into_iter()
            .filter(|c| self.listed(c))
            .map(|c| (c.id, c.name.clone(), self.unread_count(c)))
            .collect();
        // folded, the heading counts what the rows would: not quiet
        let total = rows
            .iter()
            .filter(|c| !self.quiet_id(c.0))
            .map(|c| c.2)
            .sum();
        let head = Rect::from_min_size(
            ui.cursor().left_top() + vec2(0.0, 10.0),
            vec2(ui.available_width(), 26.0),
        );
        let (mut folded, hs) = self.side_header(
            ui,
            "Channels",
            &[
                ("edit", "Drafts"),
                ("clock", "Scheduled messages"),
                ("bookmark", "Saved messages"),
                ("+", "Add Channel"),
            ],
            total,
        );
        // a channel dropped on the heading leaves its category
        if let Some(c) = self.channel_drop_on(ui, head, None) {
            if self.data.extra.set_channel_group(c, None) {
                self.dirty = true;
            }
        }
        if hs[3].clicked() {
            // the name field sits at the end of the list: open it up
            self.new_channel = Some(String::new());
            if folded {
                self.data.extra.folded_nav.retain(|x| x != "Channels");
                self.dirty = true;
                folded = false;
            }
        }
        name_it(&hs[0], "Drafts");
        if hs[0].clicked() {
            self.modal = Some(Modal::Drafts);
        }
        name_it(&hs[1], "Scheduled messages");
        if hs[1].clicked() {
            if let Some(net) = &self.sync_rt.net {
                net.send(wb_net::Msg::ScheduledList);
            }
            self.modal = Some(Modal::Scheduled);
        }
        name_it(&hs[2], "Saved messages");
        if hs[2].clicked() {
            self.modal = Some(Modal::SavedMessages);
        }
        if !self.fold_shows(folded, filter) {
            return;
        }
        // searching or filtering, a category shows only when one of its
        // channels does, and shows them even when folded
        let searching = !filter.is_empty() || self.side_searching();
        let groups = self.data.extra.channel_groups.clone();
        let mut group_of: HashMap<u64, u64> = HashMap::new();
        for g in &groups {
            for c in &g.channels {
                group_of.entry(*c).or_insert(g.id);
            }
        }
        let shows = |r: &Row| !(filter == "unread" && r.2 == 0) && self.matches_search(&r.1);
        let loose: Vec<Row> = rows
            .iter()
            .filter(|r| !group_of.contains_key(&r.0) && shows(r))
            .cloned()
            .collect();
        let grouped: Vec<(Vec<Row>, usize)> = groups
            .iter()
            .map(|g| {
                let all = rows.iter().filter(|r| group_of.get(&r.0) == Some(&g.id));
                let unread = all
                    .clone()
                    .filter(|r| !self.quiet_id(r.0))
                    .map(|r| r.2)
                    .sum();
                (all.filter(|r| shows(r)).cloned().collect(), unread)
            })
            .collect();
        self.channel_rows(ui, t, tc, ws, &loose, None);
        for (g, (mine, unread)) in groups.iter().zip(grouped) {
            if searching && mine.is_empty() {
                continue;
            }
            if self.channel_group_header(ui, t, g, unread, searching) {
                self.channel_rows(ui, t, tc, ws, &mine, Some(g.id));
            }
        }
        if let Some((mut name, channel)) = self.side.new_group.take() {
            match category_name_field(ui, "new_group_input", &mut name) {
                NameField::Typing => self.side.new_group = Some((name, channel)),
                NameField::Done(name) => {
                    self.data.add_channel_group(&name, channel);
                    self.dirty = true;
                }
                NameField::Cancelled => {}
            }
        }
        if let Some(mut name) = self.new_channel.take() {
            let mut keep = true;
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                let r = ui.add(
                    field(&mut name)
                        .id(egui::Id::new("new_channel_input"))
                        .hint_text(tr("channel-name"))
                        .desired_width(170.0),
                );
                name_field(&r, "New channel name");
                // focus once when the field appears, not every frame,
                // and bring it into view: it sits at the end of the
                // channel list, often below the bottom of the sidebar
                // (for a few passes: egui can discard the first one)
                let nr = ui.ctx().cumulative_pass_nr();
                let shown_id = r.id.with("appeared");
                if focus_once(ui, &r) {
                    ui.data_mut(|d| d.insert_temp(shown_id, nr));
                }
                let appeared: u64 = ui.data(|d| d.get_temp(shown_id)).unwrap_or(0);
                if nr <= appeared + 3 && !ui.clip_rect().contains_rect(r.rect) {
                    r.scroll_to_me(Some(Align::Center));
                }
                if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    r.surrender_focus();
                    keep = false;
                } else if r.lost_focus() {
                    if ui.input(|i| i.key_pressed(egui::Key::Enter)) && !name.trim().is_empty() {
                        let id = self.data.new_id();
                        let clean = name.trim().to_lowercase().replace(' ', "-");
                        let members = self.data.members.iter().map(|m| m.id).collect();
                        self.data.channels.push(Channel {
                            id,
                            name: clean,
                            kind: ChannelKind::Channel,
                            topic: String::new(),
                            members,
                            messages: vec![],
                            last_read: now_ts(),
                            creator: self.data.me,
                            ..Default::default()
                        });
                        self.section = Section::Chat;
                        self.chat.open = Some(id);
                        self.dirty = true;
                    }
                    keep = false;
                }
            });
            if keep {
                self.new_channel = Some(name);
            }
        }
    }

    fn quiet_id(&self, channel: u64) -> bool {
        self.data.extra.notify.channel_mode(channel) == "nothing"
    }

    /// The rows of these channels, all in no category or all in `group`.
    fn channel_rows(
        &mut self,
        ui: &mut Ui,
        t: Theme,
        tc: Color32,
        ws: &str,
        rows: &[Row],
        group: Option<u64>,
    ) {
        for (i, row) in rows.iter().enumerate() {
            let prev = i.checked_sub(1).map(|j| rows[j].0);
            let next = rows.get(i + 1).map(|r| r.0);
            self.channel_row(ui, t, tc, ws, row, group, (prev, next));
        }
    }

    /// One channel's row. `around`: the rows just above and below it in
    /// the same place, where Move up and Move down put it.
    #[allow(clippy::too_many_arguments)]
    fn channel_row(
        &mut self,
        ui: &mut Ui,
        t: Theme,
        tc: Color32,
        ws: &str,
        row: &Row,
        group: Option<u64>,
        around: (Option<u64>, Option<u64>),
    ) {
        let (id, ref name, real_unread) = *row;
        // a channel set to notify about nothing is quiet: dimmed, no count
        let quiet = self.quiet_id(id);
        let unread = if quiet { 0 } else { real_unread };
        let sel = self.section == Section::Chat && self.chat.open == Some(id);
        let sub = if name == "general" {
            Some(format!("- {}", ws))
        } else {
            None
        };
        // a huddle going on here: headphones on the right, who is in it on hover
        let huddle = self.huddle_members_in(id);
        let room = self.huddle_room(ui, unread, !huddle.is_empty());
        let r = self.side_row_room(
            ui,
            0.0,
            sel,
            |p, c| {
                p.text(
                    c,
                    Align2::CENTER_CENTER,
                    "#",
                    FontId::proportional(15.0),
                    if unread > 0 { t.text } else { tc },
                );
            },
            name,
            sub.as_deref(),
            Ink::chat(unread, quiet),
            room,
        );
        self.unread_pill(ui, r.rect, unread);
        if !huddle.is_empty() {
            self.huddle_mark(ui, r.rect, unread);
        }
        if unread > 0 {
            self.side.unread_rows.push(r.rect);
        }
        let sr = Rect::from_center_size(r.rect.right_center() - vec2(14.0, 0.0), vec2(20.0, 20.0));
        let sresp = ui.interact(sr, ui.id().with(("chset", id)), Sense::click());
        name_it(&sresp, &format!("Channel settings {}", name));
        if r.hovered() || sresp.hovered() {
            ui.painter().rect_filled(
                sr,
                5.0,
                if sresp.hovered() {
                    t.border
                } else {
                    t.row_selected
                },
            );
            ui.painter().text(
                sr.center(),
                Align2::CENTER_CENTER,
                "\u{22EF}",
                FontId::proportional(13.0),
                t.text2,
            );
        }
        // dragged onto another channel (or a category's name) to move it
        let r = r.interact(Sense::click_and_drag());
        let r = if huddle.is_empty() {
            r
        } else {
            r.on_hover_text(self.huddle_tip(&huddle))
        };
        if r.drag_started() {
            egui::DragAndDrop::set_payload(ui.ctx(), ChannelDrag(id));
        }
        if let Some((dragged, after)) = self.channel_drop_on_row(ui, r.rect, id, group) {
            let mut changed = self.data.extra.set_channel_group(dragged, group);
            if self.has_owner_rights() {
                changed |= self.data.place_channel(dragged, id, after);
            }
            if changed {
                self.dirty = true;
            }
        }
        r.context_menu(|ui| self.channel_menu(ui, id, group, around));
        if sresp.on_hover_text(tr("Channel settings")).clicked() {
            self.modal = Some(Modal::ChannelSettings(id));
        } else if r.clicked() {
            self.section = Section::Chat;
            self.chat.open = Some(id);
            self.leave_thread();
        }
    }

    /// A channel's right-click menu: Move up and Move down (the owner's),
    /// Move to category, Remove from category, Channel settings.
    fn channel_menu(
        &mut self,
        ui: &mut Ui,
        id: u64,
        group: Option<u64>,
        (prev, next): (Option<u64>, Option<u64>),
    ) {
        ui.set_min_width(200.0);
        let owner = self.has_owner_rights();
        for (label, to, after) in [("Move up", prev, false), ("Move down", next, true)] {
            let b = ui.add_enabled(owner && to.is_some(), egui::Button::new(tr(label)));
            let b = if owner {
                b
            } else {
                b.on_disabled_hover_text(tr(
                    "Only the owner of this workspace can change the order of channels.",
                ))
            };
            if b.clicked() {
                if let Some(to) = to {
                    if self.data.place_channel(id, to, after) {
                        self.dirty = true;
                    }
                }
                close_any(ui);
            }
        }
        ui.separator();
        let groups: Vec<(u64, String)> = self
            .data
            .extra
            .channel_groups
            .iter()
            .filter(|g| Some(g.id) != group)
            .map(|g| (g.id, g.name.clone()))
            .collect();
        ui.menu_button(tr("Move to category"), |ui| {
            ui.set_min_width(180.0);
            for (gid, name) in &groups {
                if ui.button(name).clicked() {
                    self.data.extra.set_channel_group(id, Some(*gid));
                    self.dirty = true;
                    close_any(ui);
                }
            }
            if !groups.is_empty() {
                ui.separator();
            }
            if ui.button(tr("New category")).clicked() {
                self.side.new_group = Some((String::new(), Some(id)));
                close_any(ui);
            }
        });
        if group.is_some() && ui.button(tr("Remove from category")).clicked() {
            self.data.extra.set_channel_group(id, None);
            self.dirty = true;
            close_any(ui);
        }
        ui.separator();
        if ui.button(tr("Channel settings")).clicked() {
            self.modal = Some(Modal::ChannelSettings(id));
            close_any(ui);
        }
    }

    /// A category's heading: its name, which folds it, the unread count of
    /// its channels while folded, and "..." for its menu (also on a right
    /// click). Or the field renaming it. Whether its channels show.
    fn channel_group_header(
        &mut self,
        ui: &mut Ui,
        t: Theme,
        g: &ChannelGroup,
        unread: usize,
        searching: bool,
    ) -> bool {
        let open = !g.folded || searching;
        if let Some((gid, mut name)) = self.side.renaming_group.take() {
            if gid == g.id {
                match category_name_field(ui, "rename_group_input", &mut name) {
                    NameField::Typing => self.side.renaming_group = Some((gid, name)),
                    NameField::Done(name) => {
                        if let Some(x) = self.group_mut(gid) {
                            x.name = name;
                        }
                        self.dirty = true;
                    }
                    NameField::Cancelled => {}
                }
                return open;
            }
            self.side.renaming_group = Some((gid, name));
        }
        ui.add_space(4.0);
        let w = ui.available_width();
        let (rect, resp) = ui.allocate_exact_size(vec2(w, 26.0), Sense::click());
        name_it(&resp, &g.name);
        if let Some(fill) = crate::motion::hover_fill(&resp, t.hover) {
            ui.painter().rect_filled(rect, 7.0, fill);
        }
        let x = rect.left() + 8.0;
        crate::widgets::paint_triangle(ui.painter(), pos2(x + 8.0, rect.center().y), open, t.text3);
        paint_fit(
            ui,
            pos2(x + 20.0, rect.center().y),
            Align2::LEFT_CENTER,
            &g.name,
            FontId::proportional(13.0),
            t.text2,
            rect.right() - 28.0 - (x + 20.0),
        );
        if !open && unread > 0 {
            self.unread_pill(ui, rect, unread);
            self.side.unread_rows.push(rect);
        }
        let dots = Rect::from_center_size(rect.right_center() - vec2(14.0, 0.0), vec2(20.0, 20.0));
        let dr = ui.interact(dots, ui.id().with(("cgdots", g.id)), Sense::click());
        name_it(&dr, &format!("Category options {}", g.name));
        if resp.hovered() || dr.hovered() {
            if dr.hovered() {
                ui.painter().rect_filled(dots, 5.0, t.border);
            }
            ui.painter().text(
                dots.center(),
                Align2::CENTER_CENTER,
                "\u{22EF}",
                FontId::proportional(13.0),
                t.text2,
            );
        }
        let gid = g.id;
        click_menu(&dr, |ui| self.channel_group_menu(ui, gid));
        resp.context_menu(|ui| self.channel_group_menu(ui, gid));
        if let Some(c) = self.channel_drop_on(ui, rect, Some(gid)) {
            self.data.extra.set_channel_group(c, Some(gid));
            self.dirty = true;
        }
        if resp.clicked() && !searching {
            if let Some(x) = self.group_mut(gid) {
                x.folded = !x.folded;
            }
            self.dirty = true;
            return !open;
        }
        open
    }

    fn group_mut(&mut self, gid: u64) -> Option<&mut ChannelGroup> {
        self.data
            .extra
            .channel_groups
            .iter_mut()
            .find(|g| g.id == gid)
    }

    /// A category's menu: Rename category, Move up, Move down, Delete
    /// category (its channels go back under Channels).
    fn channel_group_menu(&mut self, ui: &mut Ui, gid: u64) {
        ui.set_min_width(200.0);
        let groups = &self.data.extra.channel_groups;
        let Some(i) = groups.iter().position(|g| g.id == gid) else {
            return;
        };
        let (name, last) = (groups[i].name.clone(), groups.len() - 1);
        if ui.button(tr("Rename category")).clicked() {
            self.side.renaming_group = Some((gid, name));
            close_any(ui);
        }
        for (label, up, can) in [("Move up", true, i > 0), ("Move down", false, i < last)] {
            if ui.add_enabled(can, egui::Button::new(tr(label))).clicked() {
                self.data.extra.move_channel_group(gid, up);
                self.dirty = true;
                close_any(ui);
            }
        }
        ui.separator();
        if ui.button(tr("Delete category")).clicked() {
            self.data.extra.remove_channel_group(gid);
            self.dirty = true;
            close_any(ui);
        }
    }

    /// While a channel is dragged over `rect`, a category's heading (`group`;
    /// None: the Channels heading) it isn't in: marks it, and hands back the
    /// channel when it is let go there.
    fn channel_drop_on(&self, ui: &Ui, rect: Rect, group: Option<u64>) -> Option<u64> {
        let d = egui::DragAndDrop::payload::<ChannelDrag>(ui.ctx())?;
        if !ui.rect_contains_pointer(rect) || self.data.extra.channel_group_of(d.0) == group {
            return None;
        }
        ui.painter().rect_stroke(
            rect,
            7.0,
            Stroke::new(1.5_f32, self.t().accent_text),
            egui::StrokeKind::Inside,
        );
        if !ui.input(|i| i.pointer.any_released()) {
            return None;
        }
        egui::DragAndDrop::take_payload::<ChannelDrag>(ui.ctx()).map(|d| d.0)
    }

    /// While a channel is dragged over another's row (`target`, in `group`):
    /// for the owner a line where it would go (above the row, or below it
    /// over the row's lower half); for anyone else, when it would change
    /// category, the row marked. When it is let go: the channel and whether
    /// it goes below.
    fn channel_drop_on_row(
        &self,
        ui: &Ui,
        rect: Rect,
        target: u64,
        group: Option<u64>,
    ) -> Option<(u64, bool)> {
        let d = egui::DragAndDrop::payload::<ChannelDrag>(ui.ctx())?;
        if d.0 == target || !ui.rect_contains_pointer(rect) {
            return None;
        }
        let owner = self.has_owner_rights();
        if !owner && self.data.extra.channel_group_of(d.0) == group {
            return None;
        }
        let after = ui
            .ctx()
            .pointer_hover_pos()
            .is_some_and(|p| p.y > rect.center().y);
        let accent = self.t().accent_text;
        if owner {
            let y = if after { rect.bottom() } else { rect.top() };
            ui.painter()
                .hline(rect.x_range(), y, Stroke::new(2.0_f32, accent));
        } else {
            ui.painter().rect_stroke(
                rect,
                7.0,
                Stroke::new(1.5_f32, accent),
                egui::StrokeKind::Inside,
            );
        }
        if !ui.input(|i| i.pointer.any_released()) {
            return None;
        }
        egui::DragAndDrop::take_payload::<ChannelDrag>(ui.ctx()).map(|d| (d.0, after))
    }
}

/// The field for a category's name, where its heading goes: focused when it
/// appears; Enter keeps a name that isn't blank, Escape or clicking away
/// drops it.
fn category_name_field(ui: &mut Ui, id: &str, name: &mut String) -> NameField {
    let mut out = NameField::Typing;
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        let r = ui.add(
            field(name)
                .id(egui::Id::new(id))
                .hint_text(tr("category-name"))
                .desired_width(170.0),
        );
        name_field(&r, "Category name");
        if focus_once(ui, &r) && !ui.clip_rect().contains_rect(r.rect) {
            r.scroll_to_me(Some(Align::Center));
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            r.surrender_focus();
            out = NameField::Cancelled;
        } else if r.lost_focus() {
            let entered = ui.input(|i| i.key_pressed(egui::Key::Enter));
            out = match name.trim() {
                n if entered && !n.is_empty() => NameField::Done(n.to_string()),
                _ => NameField::Cancelled,
            };
        }
    });
    out
}
