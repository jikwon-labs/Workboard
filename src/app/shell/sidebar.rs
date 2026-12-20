// The Home sidebar: its top row, the fixed rows (Inbox, Replies, My Tasks...),
// Favorites, Spaces, Channels, Direct Messages and Apps, and the Personal
// List.

use super::*;

// ---------------------------------------------------------------- sidebar

impl App {
    pub(crate) fn count_open(&self, list: u64) -> usize {
        // every List row asks: all Lists counted in one go, and again only
        // when the workspace changes (inside a pass, with no change waiting,
        // as `filtered`)
        let key = self
            .kept
            .pass()
            .filter(|_| !self.dirty)
            .map(|_| (self.data_gen.get(), self.data.tasks.len()));
        let kept = match (key, &*self.kept.open_counts.borrow()) {
            (Some(k), Some((kk, counts))) if k == *kk => Some(counts.clone()),
            _ => None,
        };
        let counts = kept.unwrap_or_else(|| {
            let info = list_infos(&self.data);
            let mut counts: HashMap<u64, usize> = HashMap::new();
            for t in &self.data.tasks {
                if t.parent.is_none() && !t.archived && !closed_in(&info, t) {
                    *counts.entry(t.list_id).or_default() += 1;
                }
            }
            let counts = std::rc::Rc::new(counts);
            if let Some(k) = key {
                *self.kept.open_counts.borrow_mut() = Some((k, counts.clone()));
            }
            counts
        });
        counts.get(&list).copied().unwrap_or(0)
    }

    /// The thin strip a closed sidebar leaves (Home and the app hubs alike):
    /// its "»" opens the sidebar again, as Cmd+\ does.
    pub(crate) fn collapsed_sidebar(&mut self, ui: &mut Ui) {
        let t = self.t();
        egui::SidePanel::left("sidebar_c")
            .exact_width(40.0)
            .resizable(false)
            .frame(side_panel_frame(&t, egui::Margin::same(6)))
            .show_inside(ui, |ui| {
                // a square across the strip, its "»" drawn as two chevrons
                // in the middle (the character sat high and to the left, in
                // a button narrower than tall)
                let w = ui.available_width();
                let (br, r) = ui.allocate_exact_size(vec2(w, w), Sense::click());
                if r.hovered() || r.is_pointer_button_down_on() {
                    let fill = crate::widgets::hover_fill(ui);
                    let fill = if r.is_pointer_button_down_on() {
                        fill.gamma_multiply(1.5)
                    } else {
                        fill
                    };
                    ui.painter().rect_filled(br, 6.0, fill);
                }
                let s = Stroke::new(1.5_f32, if r.hovered() { t.text } else { t.text2 });
                for dx in [-2.5, 2.5] {
                    let c = br.center() + vec2(dx, 0.0);
                    ui.painter().line(
                        vec![
                            c + vec2(-2.0, -4.0),
                            c + vec2(2.0, 0.0),
                            c + vec2(-2.0, 4.0),
                        ],
                        s,
                    );
                }
                let r = r.on_hover_text(tr("Open sidebar"));
                name_it(&r, "Open sidebar");
                if r.clicked() {
                    self.sidebar_collapsed = false;
                }
            });
    }

    pub(crate) fn sidebar(&mut self, ui: &mut Ui) {
        // App hubs (hubs.rs) share the panel, so they keep the same width.
        self.side_panel(ui, egui::Margin::symmetric(8, 6), true, |app, ui| {
            app.sidebar_body(ui)
        });
    }

    fn sidebar_body(&mut self, ui: &mut Ui) {
        let t = self.t();
        {
            {
                // header: Home, (hover) search / filter / close, + Create
                self.sidebar_top(ui, t);
                ui.add_space(4.0);
                let filter = self.side.filter.unwrap_or("");
                self.side.unread_rows.clear();
                let mut area = egui::ScrollArea::vertical().auto_shrink([false, false]);
                if let Some(y) = self.side.scroll_to.take() {
                    area = area.vertical_scroll_offset(y);
                }
                let out = area.show(ui, |ui| {
                    let tc = t.text2;
                    if filter.is_empty() {
                        if self.tier == Tier::Compact {
                            // the rail's apps, which a compact window hides
                            self.compact_apps(ui, tc);
                        }
                        self.sidebar_nav(ui, t, tc);
                        ui.add_space(6.0);
                        let r = ui.available_rect_before_wrap();
                        ui.painter().hline(
                            r.left() + 6.0..=r.right() - 6.0,
                            r.top(),
                            Stroke::new(1.0_f32, t.border),
                        );

                        if !self.hidden("AI Chats") {
                            self.sidebar_ai_chats(ui);
                        }

                        self.sidebar_favorites(ui);
                    }

                    let ws = self.data.workspace.clone();
                    self.sidebar_spaces(ui, tc, filter, &ws);

                    // Channels
                    self.sidebar_channels(ui, t, tc, filter, &ws);

                    // Direct Messages
                    self.sidebar_dms(ui, t, filter);
                    // Apps: webhooks, slash commands, MCP keys
                    self.sidebar_apps(ui, tc, filter);
                    // room under the last row once the list is taller than
                    // the sidebar, so its end scrolls clear of the edge and
                    // the unread pill; a list that fits gets none, or the
                    // gap alone made it scroll
                    if ui.min_rect().height() > ui.clip_rect().height() {
                        ui.add_space(20.0);
                    }
                });
                self.unread_below(ui, &out);
            }
        }
    }

    /// A red "Unread messages" pill at the bottom of the sidebar while a
    /// channel or DM with an unread count is scrolled out of view below;
    /// clicking it scrolls that row into the middle.
    fn unread_below(&mut self, ui: &mut Ui, out: &egui::scroll_area::ScrollAreaOutput<()>) {
        let view = out.inner_rect;
        let h = 26.0;
        // a row behind the pill counts as out of view
        let Some(first) = self
            .side
            .unread_rows
            .iter()
            .filter(|r| r.center().y > view.bottom() - h - 8.0)
            .min_by(|a, b| a.top().total_cmp(&b.top()))
            .copied()
        else {
            return;
        };
        let label = format!("{} \u{2193}", tr("Unread messages"));
        let g =
            ui.painter()
                .layout_no_wrap(label.clone(), FontId::proportional(13.0), Color32::WHITE);
        let pill = Rect::from_center_size(
            pos2(view.center().x, view.bottom() - 8.0 - h / 2.0),
            vec2(g.size().x + 24.0, h),
        );
        let resp = ui.interact(pill, ui.id().with("unread_below"), Sense::click());
        name_it(&resp, &label);
        let t = self.t();
        let fill = if resp.hovered() {
            t.danger.gamma_multiply(0.85)
        } else {
            t.danger
        };
        ui.painter().rect_filled(pill, h / 2.0, fill);
        ui.painter()
            .galley(pill.center() - g.size() / 2.0, g, Color32::WHITE);
        if resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            let y = out.state.offset.y + first.center().y - view.center().y;
            self.side.scroll_to = Some(y.max(0.0));
            ui.ctx().request_repaint();
        }
    }

    /// The sidebar's top: Home, the search, filter and close buttons shown on
    /// hover, + Create, and the search field and filter chips when open.
    fn sidebar_top(&mut self, ui: &mut Ui, t: Theme) {
        let w = ui.available_width();
        let (hr, _) = ui.allocate_exact_size(vec2(w, 34.0), Sense::hover());
        let hovered = ui.rect_contains_pointer(hr);
        ui.painter().text(
            hr.left_center() + vec2(6.0, 0.0),
            Align2::LEFT_CENTER,
            tr("Home"),
            FontId::proportional(17.0),
            t.text,
        );
        let create_r = Rect::from_min_size(
            pos2(hr.right() - 80.0, hr.center().y - 14.0),
            vec2(80.0, 28.0),
        );
        let cresp = ui.interact(create_r, ui.id().with("side_create"), Sense::click());
        name_it(&cresp, "Create");
        ui.painter().rect_filled(
            create_r,
            7.0,
            if cresp.hovered() {
                t.primary_hover
            } else {
                t.primary
            },
        );
        ui.painter().text(
            create_r.center(),
            Align2::CENTER_CENTER,
            tr("+  Create"),
            FontId::proportional(14.0),
            t.on_primary,
        );
        if self.force_menu.as_deref() == Some("create") {
            let pid = ui.id().with("create_pop");
            ui.memory_mut(|m| m.open_popup(pid));
        }
        popup(ui, &cresp, ui.id().with("create_pop"), 400.0, |ui| {
            self.create_menu(ui)
        });
        let icons: [(&str, &str); 3] = [
            ("search", "Search your sidebar"),
            ("filter", "Filter your sidebar"),
            ("\u{00AB}", "Close sidebar"),
        ];
        // the home screen of a compact window has nothing under it to show
        let n = if self.tier == Tier::Compact { 2 } else { 3 };
        for (i, (glyph, tip)) in icons.iter().take(n).enumerate() {
            let br = Rect::from_center_size(
                pos2(
                    create_r.left() - 90.0 + i as f32 * 29.0 + 14.0,
                    hr.center().y,
                ),
                vec2(26.0, 26.0),
            );
            let resp = ui.interact(br, ui.id().with(("side_ic", i)), Sense::click());
            name_it(&resp, tip);
            let active =
                (i == 0 && self.side.search.is_some()) || (i == 1 && self.side.filter.is_some());
            if resp.hovered() || active {
                ui.painter().rect_filled(br, 6.0, t.row_selected);
            }
            if let Some(icon) = Icon::named(glyph).filter(|_| hovered || active) {
                line_icon(ui.painter(), icon, br.center(), t.text2);
            } else if hovered || active {
                ui.painter().text(
                    br.center(),
                    Align2::CENTER_CENTER,
                    *glyph,
                    FontId::proportional(16.0),
                    t.text2,
                );
            }
            if resp.on_hover_text(tr(tip)).clicked() {
                match i {
                    0 => {
                        self.side.search = if self.side.search.is_some() {
                            None
                        } else {
                            Some(String::new())
                        };
                        self.side.search_focus = self.side.search.is_some();
                    }
                    1 => {
                        self.side.filter = if self.side.filter.is_some() {
                            None
                        } else {
                            Some("")
                        }
                    }
                    _ => self.close_sidebar(),
                }
            }
        }
        if let Some(mut q) = self.side.search.take() {
            let r = ui.add(
                field(&mut q)
                    .hint_text(tr("Search the sidebar"))
                    .desired_width(f32::INFINITY),
            );
            name_field(&r, "Sidebar search");
            if std::mem::take(&mut self.side.search_focus) {
                r.request_focus();
            }
            self.side.search = Some(q);
        }
        if let Some(f) = self.side.filter {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for (key, label) in [("space", "Space"), ("unread", "Unread"), ("dms", "DMs")] {
                    let on = f == key;
                    let g = ui.painter().layout_no_wrap(
                        tr(label).to_string(),
                        FontId::proportional(13.0),
                        if on { Color32::WHITE } else { t.text2 },
                    );
                    let (r, resp) =
                        ui.allocate_exact_size(vec2(g.size().x + 20.0, 24.0), Sense::click());
                    name_it(&resp, &format!("Sidebar filter {}", label));
                    ui.painter().rect_filled(
                        r,
                        12.0,
                        if on {
                            t.primary
                        } else if resp.hovered() {
                            t.hover
                        } else {
                            t.bg
                        },
                    );
                    ui.painter().rect_stroke(
                        r,
                        12.0,
                        Stroke::new(1.0_f32, t.border),
                        egui::StrokeKind::Inside,
                    );
                    ui.painter().galley(
                        r.center() - g.size() / 2.0,
                        g,
                        if on { t.on_primary } else { t.text2 },
                    );
                    if resp.clicked() {
                        self.side.filter = Some(if on { "" } else { key });
                    }
                }
            });
        }
    }

    /// The fixed rows at the top of the sidebar: Inbox, Replies, Assigned
    /// Comments, Posts and the rest, with My Tasks and its three items.
    fn sidebar_nav(&mut self, ui: &mut Ui, t: Theme, tc: Color32) {
        let inbox_n = self.inbox_badge();
        let replies_n = if self.hidden("Replies") {
            0
        } else {
            self.unread_replies()
        };
        let nav: [&str; 9] = [
            "Inbox",
            "Replies",
            "Assigned Comments",
            "Posts",
            "Skills",
            "Artifacts",
            "Meetings",
            "My Tasks",
            "More",
        ];
        for label in nav {
            if self.hidden(label) || !self.matches_search(label) {
                continue;
            }
            let sel = match label {
                "Inbox" => self.section == Section::Home && self.loc == Location::Inbox,
                "Replies" => self.section == Section::Home && self.loc == Location::Replies,
                "Assigned Comments" => {
                    self.section == Section::Home && self.loc == Location::Assigned
                }
                "My Tasks" => self.section == Section::Home && self.loc == Location::MyTasks,
                "Posts" => self.section == Section::Posts,
                "Meetings" => self.section == Section::Meetings,
                "Skills" => self.section == Section::Skills,
                "Artifacts" => self.section == Section::Artifacts,
                _ => false,
            };
            let unread = match label {
                "Inbox" => inbox_n,
                "Replies" => replies_n,
                _ => 0,
            };
            let kind = match label {
                "Inbox" => Icon::Inbox,
                "Replies" => Icon::Reply,
                "Assigned Comments" => Icon::PersonComment,
                "Posts" => Icon::Megaphone,
                "Skills" => Icon::Bolt,
                "Artifacts" => Icon::Heart,
                "Meetings" => Icon::Phone,
                "My Tasks" => Icon::Person,
                _ => Icon::Dots,
            };
            let r = self.side_row_tr(
                ui,
                0.0,
                sel,
                |p, c| line_icon(p, kind, c, tc),
                label,
                None,
                None,
                true,
            );
            self.unread_pill(ui, r.rect, unread);
            match label {
                "More" => {
                    popup(ui, &r, ui.id().with("side_more"), 220.0, |ui| {
                        for (l, ic) in [
                            ("Overview", Icon::Home),
                            ("Docs", Icon::Docs),
                            ("Dashboards", Icon::Dashboards),
                            ("Whiteboards", Icon::Whiteboards),
                            ("Forms", Icon::Forms),
                            ("Goals", Icon::Goals),
                            ("Timesheets", Icon::Timesheets),
                            ("People", Icon::Teams),
                        ] {
                            if menu_row(ui, &t, tr(l), false, |p, c| {
                                line_icon(p, ic, c, t.text2);
                            })
                            .clicked()
                            {
                                match l {
                                    "Overview" => self.actions.push(Action::Go(Location::Home)),
                                    "People" => self.section = Section::People,
                                    other => self.open_app(other),
                                }
                                close_popup(ui);
                            }
                        }
                        ui.separator();
                        if menu_row(ui, &t, tr("Customize your sidebar"), false, |p, c| {
                            line_icon(p, Icon::Sidebar, c, t.text2);
                        })
                        .clicked()
                        {
                            self.modal = Some(Modal::CustomizeSidebar);
                            close_popup(ui);
                        }
                    });
                }
                "My Tasks" if self.my_tasks_open => {
                    // its two items stay open; the row itself is the
                    // "Assigned to me" page, so there is no row for that
                    if r.clicked() {
                        self.actions.push(Action::Go(Location::MyTasks));
                    }
                    let me = self.data.me;
                    // the clock read once, not once per task
                    let day = today();
                    let td = self
                        .data
                        .tasks
                        .iter()
                        .filter(|x| {
                            x.assignees.contains(&me)
                                && x.due.map(|d| d <= day).unwrap_or(false)
                                && self.task_visible(x)
                                && !self.data.is_closed(x)
                        })
                        .count();
                    let pl = self.personal_list_id();
                    let subs: [(&str, Location, Option<String>); 2] = [
                        (
                            "Today & Overdue",
                            Location::TodayOverdue,
                            if td > 0 {
                                Some(format!("\u{2611} {}", td))
                            } else {
                                None
                            },
                        ),
                        (
                            "Personal List",
                            pl.map(Location::List).unwrap_or(Location::MyTasks),
                            None,
                        ),
                    ];
                    for (sl, loc, badge) in subs {
                        let sel = self.section == Section::Home
                            && self.loc == loc
                            && !(sl == "Personal List" && pl.is_none());
                        let r2 = self.side_row_tr(
                            ui,
                            14.0,
                            sel,
                            |p, c| match sl {
                                "Today & Overdue" => line_icon(p, Icon::CalendarSmall, c, tc),
                                _ => line_icon(p, Icon::PersonSmall, c, tc),
                            },
                            sl,
                            None,
                            badge,
                            false,
                        );
                        if r2.clicked() {
                            if sl == "Personal List" && pl.is_none() {
                                let id = self.create_personal_list();
                                self.actions.push(Action::Go(Location::List(id)));
                            } else {
                                self.actions.push(Action::Go(loc));
                            }
                        }
                    }
                }
                _ => {
                    if r.clicked() {
                        match label {
                            "Inbox" => self.actions.push(Action::Go(Location::Inbox)),
                            "Replies" => self.actions.push(Action::Go(Location::Replies)),
                            "Assigned Comments" => {
                                self.actions.push(Action::Go(Location::Assigned))
                            }
                            "My Tasks" => {
                                self.my_tasks_open = !self.my_tasks_open;
                                self.actions.push(Action::Go(Location::MyTasks));
                            }
                            "Posts" => self.section = Section::Posts,
                            "Meetings" => self.section = Section::Meetings,
                            "Skills" => self.section = Section::Skills,
                            _ => self.section = Section::Artifacts,
                        }
                    }
                }
            }
        }
    }

    /// Favorites: the favourite places, then the favourite tasks.
    /// AI Chats: the row that starts a new chat (the one way in; a "..."
    /// on the heading opened the same page), then the chats, newest first:
    /// mine, kept on this computer, and the ones teammates shared. A new
    /// chat whose first answer is still coming is listed on top; a chat
    /// being answered shows a spinner in place of its bubble.
    fn sidebar_ai_chats(&mut self, ui: &mut Ui) {
        const FEW: usize = 5;
        let (folded, _) = self.side_header(ui, "AI Chats", &[], 0);
        if !self.fold_shows(folded, "") {
            return;
        }
        if !self.side_searching() && self.add_row(ui, "Ask, Build, Create").clicked() {
            self.ai_open_chat(None);
        }
        let me = self.data.me;
        let answering = self.ai_chats_answering();
        let mut chats: Vec<(u64, String, Option<String>)> = answering
            .iter()
            .filter(|(id, title)| self.ai_chat(*id).is_none() && self.matches_search(title))
            .map(|(id, title)| (*id, title.clone(), None))
            .collect();
        chats.extend(
            self.ai_chats_listed()
                .into_iter()
                .filter(|c| self.matches_search(&c.title))
                .map(|c| {
                    let note = if c.by != me {
                        Some(
                            self.data
                                .member(c.by)
                                .map_or(String::new(), |m| m.shown().to_string()),
                        )
                    } else if !c.personal {
                        Some(tr("Shared").to_string())
                    } else {
                        None
                    };
                    (c.id, c.title.clone(), note)
                }),
        );
        let all = self.side.ai_all || self.side_searching();
        let t = self.t();
        let n = chats.len();
        for (id, title, note) in chats.into_iter().take(if all { usize::MAX } else { FEW }) {
            let sel = self.section == Section::Ai && self.ai.open == Some(id);
            let col = t.text3;
            let busy = answering.iter().any(|a| a.0 == id);
            let r = self.side_row(
                ui,
                0.0,
                sel,
                |p, c| {
                    if !busy {
                        super::icons::line_icon_scaled(p, Icon::Chat, c, col, 0.8)
                    }
                },
                &title,
                note.as_deref(),
                None,
                true,
            );
            if busy {
                // where the bubble goes (`side_row_at`); it asks for the
                // next frame itself, so it turns while the answer comes
                let c = pos2(r.rect.left() + 16.0, r.rect.center().y);
                egui::Spinner::new()
                    .size(14.0)
                    .color(col)
                    .paint_at(ui, Rect::from_center_size(c, vec2(14.0, 14.0)));
            }
            if r.clicked() {
                self.ai_open_chat(Some(id));
            }
        }
        if n > FEW && !self.side_searching() {
            let label = if self.side.ai_all {
                "Show fewer"
            } else {
                "Show all"
            };
            let col = t.text3;
            let r = self.side_row_tr(
                ui,
                0.0,
                false,
                |p, c| super::icons::line_icon_scaled(p, Icon::Dots, c, col, 0.8),
                label,
                None,
                None,
                true,
            );
            if r.clicked() {
                self.side.ai_all = !self.side.ai_all;
            }
        }
    }

    fn sidebar_favorites(&mut self, ui: &mut Ui) {
        // (while searching, the heading only shows with a match under it)
        let fav_tasks: Vec<(u64, String)> = self.favorite_tasks();
        // an archived Space, Folder or List leaves Favorites
        // until it is restored; one that isn't here (deleted, or starred
        // on another device before it arrived) doesn't show
        let favs: Vec<Location> = self
            .data
            .favorites
            .iter()
            .copied()
            .filter(|f| !self.data.location_archived(*f) && self.data.location_exists(*f))
            .collect();
        let fav_match = favs
            .iter()
            .any(|f| self.matches_search(&self.data.location_name(*f)))
            || fav_tasks.iter().any(|(_, n)| self.matches_search(n));
        if fav_match && !self.hidden("Favorites") {
            let (folded, _) = self.side_header(ui, "Favorites", &[], 0);
            if !self.fold_shows(folded, "") {
                return;
            }
            for f in favs {
                let name = self.data.location_name(f);
                if !self.matches_search(&name) {
                    continue;
                }
                let sel = self.section == Section::Home && self.loc == f;
                let r = self.side_row(
                    ui,
                    0.0,
                    sel,
                    |p, c| {
                        p.text(
                            c,
                            Align2::CENTER_CENTER,
                            "\u{2605}",
                            FontId::proportional(12.0),
                            STAR_YELLOW,
                        );
                    },
                    &name,
                    None,
                    None,
                    false,
                );
                if r.clicked() {
                    self.actions.push(Action::Go(f));
                }
                // the same menu as the item has where it lives
                r.context_menu(|ui| match f {
                    Location::List(id) => self.list_menu(ui, id, true),
                    Location::Folder(id) => self.folder_menu(ui, id, true),
                    Location::Space(id) => self.space_menu(ui, id, true),
                    _ => {
                        let t = self.t();
                        if menu_item(ui, &t, Icon::Star, tr("Remove from Favorites")).clicked() {
                            self.actions.push(Action::ToggleFavorite(f));
                            ui.close_menu();
                        }
                    }
                });
            }
            for (tid, name) in fav_tasks {
                if !self.matches_search(&name) {
                    continue;
                }
                let sel = self.open_task == Some(tid);
                let r = self.side_row(
                    ui,
                    0.0,
                    sel,
                    |p, c| {
                        p.text(
                            c,
                            Align2::CENTER_CENTER,
                            "\u{2605}",
                            FontId::proportional(12.0),
                            STAR_YELLOW,
                        );
                    },
                    &name,
                    None,
                    None,
                    false,
                );
                if r.clicked() {
                    self.actions.push(Action::Open(tid));
                }
                r.context_menu(|ui| self.task_menu(ui, tid));
            }
        }
    }

    /// Spaces: the heading with its menu and "+", All Tasks and each
    /// Space's tree.
    fn sidebar_spaces(&mut self, ui: &mut Ui, tc: Color32, filter: &str, ws: &str) {
        if filter.is_empty() || filter == "space" {
            // the "+" beside the heading is the one way to add a Space (no
            // "New Space" row under the list too)
            let (folded, hs) = self.side_header(
                ui,
                "Spaces",
                &[("\u{22EF}", "Spaces settings"), ("+", "Create Space")],
                0,
            );
            name_it(&hs[0], "Spaces settings");
            if hs[1].clicked() {
                self.modal = Some(Modal::NewSpace {
                    name: String::new(),
                    color: STATUS_PALETTE[1 + (self.data.spaces.len() * 3) % 13],
                });
            }
            click_menu(&hs[0], |ui| {
                let t = self.t();
                tighten(ui);
                ui.set_min_width(180.0);
                if menu_item(ui, &t, Icon::Unfold, tr("Expand all")).clicked() {
                    for s in &mut self.data.spaces {
                        s.expanded = true;
                    }
                    self.dirty = true;
                    ui.close_menu();
                }
                if menu_item(ui, &t, Icon::Fold, tr("Collapse all")).clicked() {
                    for s in &mut self.data.spaces {
                        s.expanded = false;
                    }
                    self.dirty = true;
                    ui.close_menu();
                }
            });
            if !self.fold_shows(folded, filter) {
                return;
            }
            let sub = format!("- {}", ws);
            if self.matches_search("All Tasks") {
                let sel = self.section == Section::Home && self.loc == Location::Everything;
                let r = self.side_row_tr(
                    ui,
                    0.0,
                    sel,
                    |p, c| {
                        p.rect_stroke(
                            Rect::from_center_size(c, vec2(16.0, 16.0)),
                            4.0,
                            Stroke::new(1.0_f32, tc),
                            egui::StrokeKind::Inside,
                        );
                        p.text(
                            c,
                            Align2::CENTER_CENTER,
                            "\u{2731}",
                            FontId::proportional(9.0),
                            tc,
                        );
                    },
                    "All Tasks",
                    Some(&sub),
                    None,
                    false,
                );
                if r.clicked() {
                    self.actions.push(Action::Go(Location::Everything));
                }
            }
            let spaces: Vec<Space> = self
                .data
                .spaces
                .iter()
                .filter(|s| s.private_owner.is_none() && !s.archived && !s.hidden)
                .cloned()
                .collect();
            for s in &spaces {
                if !self.space_matches_search(s) {
                    continue;
                }
                self.space_rows(ui, s);
            }
        }
    }

    /// Direct Messages: a row per conversation with the other person's
    /// avatar and presence, and New message.
    fn sidebar_dms(&mut self, ui: &mut Ui, t: Theme, filter: &str) {
        if (filter.is_empty() || filter == "dms" || filter == "unread")
            && !self.hidden("Direct Messages")
        {
            let me = self.data.me;
            let mut dms: Vec<(u64, Option<Member>, usize, i64)> = self
                .data
                .channels
                .iter()
                .filter(|c| c.kind == ChannelKind::Direct && self.listed(c))
                .map(|c| {
                    (
                        c.id,
                        c.members
                            .iter()
                            .find(|m| **m != me)
                            .and_then(|m| self.data.member(*m))
                            .cloned(),
                        self.unread_count(c),
                        self.conversation_newest_ts(c),
                    )
                })
                .collect();
            // the conversation with the newest message (from either side)
            // first; ones without any keep their order at the end
            dms.sort_by_key(|d| std::cmp::Reverse(d.3));
            let total = dms.iter().map(|d| d.2).sum();
            // the heading's "+" starts one (no "New message" row at the end
            // too: two buttons for the same thing)
            let (folded, hs) =
                self.side_header(ui, "Direct Messages", &[("+", "New message")], total);
            if hs[0].clicked() {
                self.new_message_open = true;
            }
            if !self.fold_shows(folded, filter) {
                return;
            }
            for (id, other, real_unread, _) in dms {
                let unread = real_unread;
                let (name, sub) = match &other {
                    Some(m) => (m.shown().to_string(), None),
                    None => (
                        self.data
                            .member(me)
                            .map(|m| m.shown().to_string())
                            .unwrap_or_default(),
                        Some(tr("\u{2014} You").to_string()),
                    ),
                };
                if (filter == "unread" && real_unread == 0) || !self.matches_search(&name) {
                    continue;
                }
                let sel = self.section == Section::Chat && self.chat.open == Some(id);
                let who = other.clone().or_else(|| self.data.member(me).cloned());
                let bg = t.sidebar;
                let grey = t.text3;
                // a dot only when the server says who is online
                let online = who.as_ref().and_then(|m| self.is_online(m.id));
                // in a huddle (this conversation's or one elsewhere), or one
                // going on here: headphones on the right, where on hover
                let here = self.huddle_members_in(id);
                let tip = match who.as_ref().and_then(|m| self.huddle_of(m.id)) {
                    Some(Some(ch)) if ch != id => {
                        Some(trf!("In a huddle in {}", self.huddle_place(ch)))
                    }
                    Some(None) => Some(tr("In a huddle").to_string()),
                    _ if !here.is_empty() => Some(self.huddle_tip(&here)),
                    _ => None,
                };
                let room = self.huddle_room(ui, unread, tip.is_some());
                let r = self.side_row_room(
                    ui,
                    0.0,
                    sel,
                    |p, c| {
                        if let Some(m) = &who {
                            paint_avatar(p, c, 9.0, m, bg);
                            if let Some(on) = online {
                                crate::widgets::paint_presence(
                                    p,
                                    c + vec2(7.0, 7.0),
                                    2.2,
                                    on,
                                    bg,
                                    grey,
                                );
                            }
                        }
                    },
                    &name,
                    sub.as_deref(),
                    Ink::chat(unread, false),
                    room,
                );
                // the other person writing: moving dots right after their name
                // (their name measured only then)
                if let Some(c) = self
                    .data
                    .channels
                    .iter()
                    .find(|c| c.id == id)
                    .filter(|c| self.typing_in_dm(c))
                {
                    let (_, font) = Ink::chat(unread, false).look(ui.ctx(), &t, sel);
                    let name_w = ui
                        .painter()
                        .layout_no_wrap(name.clone(), font, t.text)
                        .size()
                        .x;
                    let left = (r.rect.left() + 34.0 + name_w).min(r.rect.right() - room - 26.0);
                    let dots =
                        Rect::from_min_size(pos2(left, r.rect.center().y - 8.0), vec2(26.0, 16.0));
                    self.typing_dots(ui, c, dots);
                }
                self.unread_pill(ui, r.rect, unread);
                let r = match tip {
                    Some(tip) => {
                        self.huddle_mark(ui, r.rect, unread);
                        r.on_hover_text(tip)
                    }
                    None => r,
                };
                if unread > 0 {
                    self.side.unread_rows.push(r.rect);
                }
                let sr = Rect::from_center_size(
                    r.rect.right_center() - vec2(14.0, 0.0),
                    vec2(20.0, 20.0),
                );
                let sresp = ui.interact(sr, ui.id().with(("dmset", id)), Sense::click());
                name_it(&sresp, &format!("DM settings {}", name));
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
                if sresp.on_hover_text(tr("DM Settings")).clicked() {
                    self.modal = Some(Modal::ChannelSettings(id));
                } else if r.clicked() {
                    self.section = Section::Chat;
                    self.chat.open = Some(id);
                    self.leave_thread();
                }
            }
        }
    }

    pub(crate) fn on_personal_list(&self) -> bool {
        matches!(self.loc, Location::List(id) if Some(id) == self.personal_list_id())
    }

    /// The Personal List opens with Group: None, the Date created column and
    /// only Board / List views; the earlier settings come back on leaving.
    pub(crate) fn personal_list_defaults(&mut self) {
        let on = self.section == Section::Home && self.on_personal_list();
        match (on, self.personal_saved) {
            (true, None) => {
                self.personal_saved = Some((
                    self.prefs.group_by,
                    self.prefs.hidden_cols.contains("Date created"),
                ));
                self.prefs.group_by = GroupBy::None;
                self.prefs.hidden_cols.remove("Date created");
            }
            (false, Some((g, hid))) => {
                self.prefs.group_by = g;
                if hid {
                    self.prefs.hidden_cols.insert("Date created".into());
                }
                self.personal_saved = None;
            }
            _ => {}
        }
        if on && !matches!(self.view, ViewKind::Board | ViewKind::List) {
            self.view = ViewKind::List;
        }
    }

    pub(crate) fn personal_list_id(&self) -> Option<u64> {
        let me = self.data.me;
        self.data
            .spaces
            .iter()
            .find(|s| s.private_owner == Some(me))
            .and_then(|s| s.lists.first())
            .map(|l| l.id)
    }

    pub(crate) fn create_personal_list(&mut self) -> u64 {
        if let Some(id) = self.personal_list_id() {
            return id;
        }
        let me = self.data.me;
        let sid = self.data.new_id();
        let lid = self.data.new_id();
        self.data.spaces.push(Space {
            id: sid,
            name: tr("Personal").into(),
            color: [100, 100, 100],
            statuses: default_statuses(),
            folders: vec![],
            lists: vec![ListItem {
                id: lid,
                name: tr("Personal List").into(),
                ..Default::default()
            }],
            expanded: true,
            private_owner: Some(me),
            ..Default::default()
        });
        self.dirty = true;
        lid
    }

    /// The red count at the right end of a sidebar row, when something in
    /// it hasn't been seen.
    pub(super) fn unread_pill(&self, ui: &Ui, row: Rect, n: usize) {
        if n > 0 {
            paint_unread_badge(
                ui.painter(),
                self.t().danger,
                row.right_center() - vec2(8.0, 0.0),
                Align2::RIGHT_CENTER,
                n,
            );
        }
    }

    /// The room the name of a sidebar row with `unread` shown leaves on its
    /// right (`side_row_room`): with a `huddle` mark, for it and the count.
    pub(super) fn huddle_room(&self, ui: &Ui, unread: usize, huddle: bool) -> f32 {
        if !huddle {
            return 28.0;
        }
        (8.0 + pill_room(ui, unread) + 16.0 + 4.0).max(28.0)
    }

    /// The headphones of a huddle on the right of sidebar row `row`, left of
    /// its unread count. Its "..." covers them while the row is pointed at,
    /// as it does the count; the row's tip says who is in it.
    pub(super) fn huddle_mark(&self, ui: &Ui, row: Rect, unread: usize) {
        let x = row.right() - 8.0 - pill_room(ui, unread) - 8.0;
        crate::app::huddle::paint_headphones(
            ui.painter(),
            pos2(x, row.center().y - 1.0),
            crate::app::huddle::HUDDLE_GREEN,
        );
    }

    /// The tip of a conversation's row with a huddle going on: who is in it.
    pub(super) fn huddle_tip(&self, members: &[u64]) -> String {
        let names: Vec<String> = members
            .iter()
            .filter_map(|m| self.data.member(*m))
            .map(|m| m.shown().to_string())
            .collect();
        trf!("Huddle going on: {}", names.join(", "))
    }

    /// A channel set to notify about nothing: dimmed, no count.
    pub(in crate::app) fn quiet_channel(&self, c: &Channel) -> bool {
        c.kind == ChannelKind::Channel && self.data.extra.notify.channel_mode(c.id) == "nothing"
    }

    /// Unread messages in the channels and direct messages the sidebar
    /// lists, for the Chat badge on the rail.
    pub(in crate::app) fn chat_unread_total(&self) -> usize {
        self.data
            .channels
            .iter()
            .filter(|c| self.listed(c) && !self.quiet_channel(c))
            .map(|c| self.unread_count(c))
            .sum()
    }

    pub(in crate::app) fn unread_count(&self, c: &Channel) -> usize {
        if !self.data.extra.notify.chat || self.reading_now(c) {
            return 0;
        }
        self.unread(c)
    }

    /// Tasks starred with "Add to Favorites", for the Favorites section.
    fn favorite_tasks(&self) -> Vec<(u64, String)> {
        self.data
            .extra
            .starred
            .iter()
            .filter_map(|s| s.strip_prefix("task:")?.parse::<u64>().ok())
            .filter_map(|id| self.task(id))
            .filter(|t| self.data.task_live(t))
            .map(|t| (t.id, t.name.clone()))
            .collect()
    }
}

/// The width of a row's unread count and the gap before it (0: none shown).
fn pill_room(ui: &Ui, unread: usize) -> f32 {
    if unread > 0 {
        unread_badge_width(ui.painter(), unread) + 6.0
    } else {
        0.0
    }
}
