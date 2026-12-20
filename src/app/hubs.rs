// App "hubs" as the person's ClickUp shows them: each app (Docs, Dashboards,
// Whiteboards, Teams) has its own sidebar (All / My / Shared / Private,
// Favorites, laid out as Forms' in hubs/side.rs) and a template gallery
// (Forms has its own, in more/forms); Goals has a start page; Timesheets has
// tabs (My timesheet, All timesheets) and editable hours.

pub(crate) mod doc_folders;
pub(crate) mod filter;
pub(crate) mod side;

use super::icons::{icon_button, icon_button_ex, icon_button_width, line_icon, line_icon_scaled};
use super::*;
pub(crate) use filter::{DocFilter, HubFilters, OwnFilter, SheetsTab, TeamsPage};
use side::{
    side_empty, side_heading, side_row, side_row_text, side_rule, side_search, FilterIcon,
    SideFilter,
};

/// `dash_open` for the built-in Workspace overview (not a saved dashboard).
pub(super) const WORKSPACE_OVERVIEW: u64 = 0;

/// What a hub's sidebar holds; `hub_sidebar` lays it out.
struct HubSide<'a> {
    /// "docs", "dash", "wb" or "teams": which items its list holds.
    id: &'static str,
    /// The hub's name, translated.
    title: &'a str,
    /// The search's name for screen readers and tests, and its hint
    /// (translated).
    find: (&'a str, &'a str),
    filters: &'a [SideFilter<'a>],
    /// The filter shown; none while an item is open.
    selected: Option<u8>,
    /// The heading over the items (translated) and, when this person may
    /// make one, its + (name, translated tip).
    heading: &'a str,
    add: Option<(&'a str, &'a str)>,
}

/// The Docs filters in the sidebar's order: (filter, icon, name).
const DOC_FILTERS: [(DocFilter, FilterIcon, &str); 8] = [
    (DocFilter::All, FilterIcon::Line(Icon::Docs), "All Docs"),
    (DocFilter::Mine, FilterIcon::Me, "My Docs"),
    (DocFilter::Favorites, FilterIcon::Star, "Favorites"),
    (
        DocFilter::Shared,
        FilterIcon::Line(Icon::Teams),
        "Shared with me",
    ),
    (DocFilter::Private, FilterIcon::Line(Icon::Lock), "Private"),
    (
        DocFilter::Meetings,
        FilterIcon::Line(Icon::Edit),
        "Meeting Notes",
    ),
    (DocFilter::Wikis, FilterIcon::Line(Icon::Notebook), "Wikis"),
    (
        DocFilter::Archived,
        FilterIcon::Line(Icon::Archive),
        "Archived",
    ),
];

/// A template card as in the galleries: round coloured icon (a "+" for
/// none), title, description.
fn gallery_card(
    ui: &mut Ui,
    t: &Theme,
    w: f32,
    color: [u8; 3],
    glyph: Option<Icon>,
    title: &str,
    sub: &str,
    ai: bool,
) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(w, 142.0), Sense::click());
    name_it(&resp, title);
    ui.painter()
        .rect_filled(r, 10.0, if resp.hovered() { t.sidebar } else { t.card });
    ui.painter().rect_stroke(
        r,
        10.0,
        Stroke::new(1.0_f32, t.border),
        egui::StrokeKind::Inside,
    );
    let c = r.left_top() + vec2(38.0, 36.0);
    if let Some(glyph) = glyph {
        // a pale tile of the colour with the icon in the full colour (the
        // emoji sat on a tile of nearly its own colour and hardly showed)
        ui.painter()
            .circle_filled(c, 18.0, rgb(color).gamma_multiply(0.14));
        line_icon_scaled(ui.painter(), glyph, c, rgb(color), 1.15);
    } else {
        ui.painter().circle_filled(c, 18.0, t.hover);
        crate::app::icons::paint_plus(ui.painter(), c, 22.0, t.text2);
    }
    let tc = if ai {
        Color32::from_rgb(0x9b, 0x2d, 0xd6)
    } else {
        t.text
    };
    ui.painter().text(
        r.left_top() + vec2(20.0, 82.0),
        Align2::LEFT_CENTER,
        tr(title),
        FontId::proportional(15.0),
        tc,
    );
    let g = ui.painter().layout(
        tr(sub).to_string(),
        FontId::proportional(13.0),
        t.text2,
        w - 40.0,
    );
    ui.painter()
        .galley(r.left_top() + vec2(20.0, 96.0), g, t.text2);
    resp
}

/// The small "Wiki" label after a doc's title.
/// How far a Wiki badge reaches past the text it follows.
fn wiki_badge_width(p: &egui::Painter) -> f32 {
    let g = p.layout_no_wrap(
        tr("Wiki").to_string(),
        FontId::proportional(11.0),
        Color32::WHITE,
    );
    8.0 + g.size().x + 12.0
}

/// Where the Docs list's columns start, from its left edge, with the right
/// edge last: Date updated and Sharing as wide as their longest text (a
/// share of the width cut a long date over the avatar), and Name, Location
/// and Tags share what is left. A compact window shows Name and Date updated
/// only. Each cell's text starts 30 points into its column.
fn docs_cols(ui: &Ui, w: f32, compact: bool, heads: &[&str; 5]) -> [f32; 6] {
    let width = |s: &str, size: f32| {
        ui.painter()
            .layout_no_wrap(s.to_string(), FontId::proportional(size), Color32::WHITE)
            .size()
            .x
    };
    let date = fmt_ago_longest()
        .iter()
        .map(|s| width(s, 14.0))
        .fold(width(tr(heads[3]), 13.0), f32::max);
    let date_w = 30.0 + date + 16.0;
    if compact {
        let d = (w - date_w).max(w * 0.5);
        return [0.0, d, d, d, w, w];
    }
    // the avatar is 22 points wide, 31 points into its column
    let share_w = (30.0 + width(tr(heads[4]), 13.0) + 12.0).max(31.0 + 22.0 + 12.0);
    let rest = (w - date_w - share_w).max(0.0);
    let (name, loc) = (rest * 0.55, rest * 0.81);
    [0.0, name, loc, rest, rest + date_w, w]
}

pub(super) fn wiki_badge(p: &egui::Painter, t: &Theme, left_center: egui::Pos2) {
    let c = Color32::from_rgb(0x44, 0x66, 0xff);
    let g = p.layout_no_wrap(tr("Wiki").to_string(), FontId::proportional(11.0), c);
    let r = Rect::from_min_size(
        pos2(left_center.x + 8.0, left_center.y - 9.0),
        vec2(g.size().x + 12.0, 18.0),
    );
    p.rect_filled(r, 4.0, c.gamma_multiply(if t.dark { 0.3 } else { 0.14 }));
    p.galley(r.center() - g.size() / 2.0, g, c);
}

impl App {
    /// The Wikis I can see, most popular first: views in the last 30 days,
    /// then the latest edit. (id, title, views)
    pub(super) fn popular_wikis(&self, now: i64) -> Vec<(u64, String, usize)> {
        let since = now - DOC_VIEW_DAYS * 86_400;
        let mut v: Vec<(u64, String, usize, i64)> = self
            .data
            .docs
            .iter()
            .filter(|d| d.is_wiki() && self.doc_shown(d))
            .map(|d| (d.id, d.title.clone(), d.views_since(since), d.updated))
            .collect();
        v.sort_by(|a, b| b.2.cmp(&a.2).then(b.3.cmp(&a.3)).then(a.0.cmp(&b.0)));
        v.into_iter().map(|(id, t, n, _)| (id, t, n)).collect()
    }

    /// Counts an open of a doc by me (for Popular Wikis), once each time it
    /// is opened, not every frame. Opens older than 30 days are dropped.
    pub(super) fn count_doc_view(&mut self, id: u64, now: i64) {
        let me = self.data.me;
        let fresh = if self
            .data
            .docs
            .iter()
            .any(|d| d.id == id && d.views.iter().all(|v| v.member != me))
        {
            Some(self.data.new_id())
        } else {
            None
        };
        let Some(d) = self.data.docs.iter_mut().find(|d| d.id == id) else {
            return;
        };
        if let Some(nid) = fresh {
            d.views.push(DocViews {
                id: nid,
                member: me,
                at: vec![],
                seen: 0,
            });
        }
        if let Some(v) = d.views.iter_mut().find(|v| v.member == me) {
            let since = now - DOC_VIEW_DAYS * 86_400;
            v.at.retain(|t| *t >= since);
            v.at.push(now);
        }
        self.dirty = true;
    }

    /// Notes that I have seen doc `id` as it is at `now` (I left it, or
    /// changed it myself): its sidebar dot goes. Written only when the doc
    /// changed since I last saw it, so it costs nothing otherwise.
    pub(super) fn saw_doc(&mut self, id: u64, now: i64) {
        let me = self.data.me;
        let Some(d) = self.data.docs.iter().find(|d| d.id == id) else {
            return;
        };
        if d.seen_by(me).is_some_and(|s| s >= d.updated) {
            return;
        }
        let at = now.max(d.updated);
        let nid = d
            .views
            .iter()
            .all(|v| v.member != me)
            .then(|| self.data.new_id());
        let Some(d) = self.data.docs.iter_mut().find(|d| d.id == id) else {
            return;
        };
        if let Some(nid) = nid {
            d.views.push(DocViews {
                id: nid,
                member: me,
                at: vec![],
                seen: at,
            });
        } else if let Some(v) = d.views.iter_mut().find(|v| v.member == me) {
            v.seen = v.seen.max(at);
        }
        // only a doc changed, so the rest worked out from tasks and chat
        // stays, as when typing in one
        self.doc_dirty = true;
    }

    /// Changed by someone else since I last saw it, and not open now: the
    /// Docs sidebar marks it.
    pub(super) fn doc_unseen(&self, d: &Doc) -> bool {
        self.doc_open != Some(d.id) && d.unseen_by(self.data.me, DOC_UNSEEN_SINCE)
    }

    /// The top pages of the docs with a page I haven't seen (`doc_unseen`).
    pub(super) fn unseen_doc_roots(&self) -> std::collections::HashSet<u64> {
        let parent: HashMap<u64, Option<u64>> =
            self.data.docs.iter().map(|d| (d.id, d.parent)).collect();
        let mut out = std::collections::HashSet::new();
        for d in self.data.docs.iter().filter(|d| self.doc_unseen(d)) {
            let mut cur = d.id;
            for _ in 0..32 {
                match parent.get(&cur).copied().flatten() {
                    Some(p) if parent.contains_key(&p) => cur = p,
                    _ => break,
                }
            }
            out.insert(cur);
        }
        out
    }

    /// Each doc's `updated`, to tell afterwards which ones I changed
    /// (`saw_my_doc_edits`).
    pub(super) fn doc_times(&self) -> Vec<(u64, i64)> {
        self.data.docs.iter().map(|d| (d.id, d.updated)).collect()
    }

    /// The docs changed since `before` (`doc_times`, taken earlier in this
    /// pass, before any sync): I changed them, so they aren't news to me.
    /// The open one is left until I leave it (`docs_hub`), so typing in it
    /// writes nothing more.
    pub(super) fn saw_my_doc_edits(&mut self, before: &[(u64, i64)]) {
        if !self.dirty && !self.doc_dirty {
            return;
        }
        let now = now_ts();
        let was: HashMap<u64, i64> = before.iter().copied().collect();
        let open = self.doc_viewed;
        let changed: Vec<u64> = self
            .data
            .docs
            .iter()
            .filter(|d| Some(d.id) != open)
            // (only docs there before: a workspace switched to in this
            // pass brings all new ones, none of them mine)
            .filter(|d| was.get(&d.id).is_some_and(|w| d.updated > *w))
            .map(|d| d.id)
            .collect();
        for id in changed {
            self.saw_doc(id, now);
        }
    }

    /// The sidebar of Docs, Dashboards, Whiteboards and Teams, laid out as
    /// Forms' (hubs/side.rs): the name and «, a search, the filters with
    /// counts, a line, then a heading with + over every item, narrowed by
    /// the search. Returns (the filter clicked, the + clicked). Closed (its
    /// "«", or Cmd+\), it leaves the same "»" strip as Home's.
    fn hub_sidebar(&mut self, ui: &mut Ui, s: HubSide) -> (Option<u8>, bool) {
        let mut clicked = None;
        let mut add = false;
        self.hub_side_panel(ui, |app, ui| {
            let t = app.t();
            app.side_title(ui, s.title);
            let mut q = app.sweep.side_find.remove(s.id).unwrap_or_default();
            side_search(ui, &t, &mut q, s.find.1, s.find.0);
            clicked = app.side_filters(ui, s.filters, s.selected);
            side_rule(ui, &t);
            add = if s.id == "docs" {
                // its + makes a doc or a folder (hubs/doc_folders.rs)
                app.docs_side_heading(ui, &t, s.heading, s.add);
                false
            } else {
                side_heading(ui, &t, s.heading, s.add)
            };
            let ql = q.trim().to_lowercase();
            egui::ScrollArea::vertical()
                .id_salt(("hub_side_list", s.id))
                .auto_shrink([false, true])
                .show(ui, |ui| match s.id {
                    "docs" => app.docs_side_list(ui, &t, &ql),
                    "dash" => app.dash_side_list(ui, &t, &ql),
                    "wb" => app.wb_sidebar_boards(ui, &t, &ql),
                    _ => app.teams_side_list(ui, &t, &ql),
                });
            app.sweep.side_find.insert(s.id, q);
        });
        (clicked, add)
    }

    /// The Dashboards sidebar's list: every dashboard I can see.
    fn dash_side_list(&mut self, ui: &mut Ui, t: &Theme, q: &str) {
        let rows: Vec<(u64, String)> = self
            .data
            .extra
            .dashboards
            .iter()
            .filter(|d| self.dash_shown(d))
            .filter(|d| q.is_empty() || d.name.to_lowercase().contains(q))
            .map(|d| (d.id, d.name.clone()))
            .collect();
        if rows.is_empty() {
            side_empty(
                ui,
                t,
                if q.is_empty() {
                    tr("No dashboards yet")
                } else {
                    tr("No dashboard has that name")
                },
            );
        }
        for (id, name) in rows {
            let sel = self.dash_open == Some(id);
            let (r, resp) = side_row(ui, t, &format!("Open dashboard {}", name), sel, 30.0);
            line_icon(
                ui.painter(),
                Icon::Dashboards,
                r.left_center() + vec2(16.0, 0.0),
                t.text2,
            );
            side_row_text(ui, t, r, &name, sel, r.right() - 8.0);
            if resp.clicked() {
                self.dash_open = Some(id);
            }
        }
    }

    /// The Teams sidebar's list: every team, with its colour.
    fn teams_side_list(&mut self, ui: &mut Ui, t: &Theme, q: &str) {
        let teams: Vec<Team> = self
            .data
            .extra
            .teams
            .iter()
            .filter(|tm| q.is_empty() || tm.name.to_lowercase().contains(q))
            .cloned()
            .collect();
        if teams.is_empty() {
            side_empty(
                ui,
                t,
                if q.is_empty() {
                    tr("No teams yet")
                } else {
                    tr("No team has that name")
                },
            );
        }
        for tm in teams {
            let sel = self.hub.teams == TeamsPage::Team && self.team_open == Some(tm.id);
            let (r, resp) = side_row(ui, t, &format!("Open team {}", tm.name), sel, 30.0);
            ui.painter().rect_filled(
                Rect::from_center_size(r.left_center() + vec2(16.0, 0.0), vec2(14.0, 14.0)),
                3.5,
                rgb(tm.color),
            );
            side_row_text(ui, t, r, &tm.name, sel, r.right() - 8.0);
            if resp.clicked() {
                self.team_open = Some(tm.id);
                self.hub.teams = TeamsPage::Team;
            }
        }
    }

    pub(super) fn page_bar(
        &mut self,
        ui: &mut Ui,
        title: &str,
        right: impl FnOnce(&mut Self, &mut Ui),
    ) {
        self.page_bar_shown(ui, tr(title), right);
    }

    /// `page_bar` with its title as given (translated already, or a name
    /// someone chose).
    pub(super) fn page_bar_shown(
        &mut self,
        ui: &mut Ui,
        title: &str,
        right: impl FnOnce(&mut Self, &mut Ui),
    ) {
        let t = self.t();
        egui::Frame::new()
            .inner_margin(egui::Margin {
                left: 16,
                right: 12,
                top: 8,
                bottom: 8,
            })
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.set_height(28.0);
                    ui.label(RichText::new(title).size(15.5).color(t.text));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| right(self, ui));
                });
            });
        let r = ui.available_rect_before_wrap();
        ui.painter()
            .hline(r.x_range(), r.top(), Stroke::new(1.0_f32, t.border));
    }

    // ---------------------------------------------------------------- docs

    /// Whether a doc is under a Docs filter: someone's
    /// Private docs are for them alone, and docs in archived spaces or other
    /// people's Personal spaces stay out, as in the sidebar.
    pub(super) fn doc_in_filter(&self, d: &Doc, filter: DocFilter) -> bool {
        let me = self.data.me;
        let fits = match filter {
            DocFilter::Mine => d.owner == me && !d.archived,
            DocFilter::Shared => d.owner != me && !d.private && !d.archived,
            DocFilter::Private => d.private && !d.archived,
            DocFilter::Meetings => d.meeting_note && !d.archived,
            DocFilter::Wikis => d.is_wiki() && !d.archived,
            DocFilter::Archived => d.archived,
            DocFilter::Favorites => {
                !d.archived && self.data.extra.starred.contains(&format!("doc:{}", d.id))
            }
            DocFilter::All => !d.archived,
        };
        fits && self.doc_reachable(d)
    }

    /// Whether a doc gets a line of its own in a Docs filter's list: top
    /// level docs, their sub pages being counted with them, except in
    /// Favorites, where a starred sub page is listed by itself (it can be
    /// starred from its own page and would be found nowhere else).
    pub(super) fn doc_listed(&self, d: &Doc, filter: DocFilter) -> bool {
        (d.parent.is_none() || filter == DocFilter::Favorites) && self.doc_in_filter(d, filter)
    }

    /// A Docs filter's count: the docs its list shows.
    pub(super) fn docs_count(&self, filter: DocFilter) -> usize {
        self.data
            .docs
            .iter()
            .filter(|d| self.doc_listed(d, filter))
            .count()
    }

    pub(super) fn docs_hub(&mut self, ui: &mut Ui) {
        let t = self.t();
        let me = self.data.me;
        let filters: Vec<SideFilter> = DOC_FILTERS
            .iter()
            .map(|&(f, icon, label)| SideFilter {
                key: f.key(),
                icon,
                label,
                count: Some(self.docs_count(f)),
            })
            .collect();
        let folder = self.doc_folder_page();
        let sel = (self.doc_open.is_none() && folder.is_none()).then_some(self.hub.docs.key());
        if self.doc_open != self.doc_viewed {
            let now = now_ts();
            // the doc left was in front of me up to now: changes made to
            // it while it was open are seen
            if let Some(left) = self.doc_viewed {
                self.saw_doc(left, now);
            }
            self.doc_viewed = self.doc_open;
            if let Some(id) = self.doc_open {
                self.count_doc_view(id, now);
                // (a change stamped by a clock ahead of mine is seen too)
                self.saw_doc(id, now);
            }
        }
        let (clicked, plus) = self.hub_sidebar(
            ui,
            HubSide {
                id: "docs",
                title: tr("Docs"),
                find: ("Find a doc", tr("Find a doc")),
                filters: &filters,
                selected: sel,
                heading: tr("Docs"),
                add: Some(("Add a doc", tr("New Doc or folder"))),
            },
        );
        if let Some(i) = clicked {
            self.hub.docs = DocFilter::from_key(i);
            self.hub.doc_folder = None;
            self.doc_open = None;
        }
        if plus {
            self.new_doc(self.current_space());
        }
        // the compact window's sidebar fills it: no page under it
        if self.page_covered() {
            return;
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(t.bg))
            .show_inside(ui, |ui| {
                if self.doc_open.is_some() {
                    self.doc_editor(ui);
                    return;
                }
                // back on the list: the next doc opened, this one too,
                // starts in View
                self.doc_mode_for = None;
                self.doc_find = Default::default();
                // a folder's page is titled by its name (not translated)
                let folder = self.doc_folder_page();
                let folder_name = folder.and_then(|f| self.doc_folder_name(f));
                let title = folder_name.clone().unwrap_or_else(|| {
                    tr(DOC_FILTERS
                        .iter()
                        .find(|f| f.0 == self.hub.docs)
                        .map_or("All Docs", |f| f.2))
                    .to_string()
                });
                self.page_bar_shown(ui, &title, |s, ui| {
                    let tt = s.t();
                    if primary_button(ui, &tt, tr("New Doc")).clicked() {
                        match folder {
                            Some(f) => s.new_doc_in_folder(f),
                            None => s.new_doc(s.current_space()),
                        }
                    }
                    // no Import here: the only importer reads tasks from a CSV
                    // into a List, which is not what a Docs page promises
                });
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        egui::Frame::new()
                            .inner_margin(egui::Margin::symmetric(16, 12))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(tr("Templates")).color(t.text2));
                                    if ui
                                        .add(ghost(egui::Button::new(
                                            RichText::new(tr("Browse all templates"))
                                                .color(t.text2),
                                        )))
                                        .clicked()
                                    {
                                        self.open_templates(super::templates::Category::Docs, None);
                                    }
                                });
                                ui.add_space(4.0);
                                let w = ui.available_width();
                                let gap = ui.spacing().item_spacing.x;
                                let cw = ((w - 2.0 * gap) / 3.0).floor().min(430.0);
                                ui.horizontal(|ui| {
                                    for b in super::templates::builtins()
                                        .into_iter()
                                        .filter(|b| b.tpl.kind == super::templates::KIND_DOC)
                                    {
                                        let (color, glyph, name) = (b.color, b.glyph, b.en);
                                        let (r, resp) =
                                            ui.allocate_exact_size(vec2(cw, 70.0), Sense::click());
                                        name_it(&resp, &format!("Template {}", name));
                                        ui.painter().rect_filled(
                                            r,
                                            10.0,
                                            if resp.hovered() { t.sidebar } else { t.card },
                                        );
                                        ui.painter().rect_stroke(
                                            r,
                                            10.0,
                                            Stroke::new(1.0_f32, t.border),
                                            egui::StrokeKind::Inside,
                                        );
                                        let c = r.left_center() + vec2(32.0, 0.0);
                                        ui.painter().circle_filled(
                                            c,
                                            18.0,
                                            rgb(color).gamma_multiply(0.14),
                                        );
                                        line_icon_scaled(ui.painter(), glyph, c, rgb(color), 1.15);
                                        // shortened with an ellipsis in a narrow card
                                        paint_fit(
                                            ui,
                                            r.left_center() + vec2(62.0, -10.0),
                                            Align2::LEFT_CENTER,
                                            &b.tpl.name,
                                            FontId::proportional(15.0),
                                            t.text,
                                            cw - 62.0 - 10.0,
                                        );
                                        paint_fit(
                                            ui,
                                            r.left_center() + vec2(62.0, 12.0),
                                            Align2::LEFT_CENTER,
                                            b.about,
                                            FontId::proportional(12.5),
                                            t.text2,
                                            cw - 62.0 - 10.0,
                                        );
                                        if resp.clicked() {
                                            self.use_builtin_doc(b.key, self.current_space());
                                        }
                                    }
                                });
                                ui.add_space(16.0);
                                // a compact window: the buttons show their icons only
                                let icons_only = self.tier == super::shell::Tier::Compact;
                                ui.horizontal(|ui| {
                                    let r = icon_button(
                                        ui,
                                        &t,
                                        Icon::Filter,
                                        if icons_only {
                                            ""
                                        } else if self.docs.mine {
                                            tr("Filters \u{2022} 1")
                                        } else {
                                            tr("Filters")
                                        },
                                        "Docs filters",
                                        true,
                                    );
                                    popup(ui, &r, ui.id().with("docs_filters"), 200.0, |ui| {
                                        check(ui, &mut self.docs.mine, tr("Only Docs I created"));
                                    });
                                    let sort_text = trf!(
                                        "Sort: {}",
                                        tr(["Date updated", "Name", "Date created"]
                                            [self.docs.sort as usize % 3])
                                    );
                                    let sr = icon_button(
                                        ui,
                                        &t,
                                        Icon::Sort,
                                        if icons_only { "" } else { &sort_text },
                                        "Docs sort",
                                        true,
                                    );
                                    popup(ui, &sr, ui.id().with("docs_sort"), 180.0, |ui| {
                                        tighten(ui);
                                        for (i, (icon, l)) in [
                                            (Icon::Refresh, "Date updated"),
                                            (Icon::Docs, "Name"),
                                            (Icon::Clock, "Date created"),
                                        ]
                                        .iter()
                                        .enumerate()
                                        {
                                            let on = self.docs.sort == i as u8;
                                            if menu_pick(ui, &t, Some(*icon), tr(l), on, "")
                                                .clicked()
                                            {
                                                self.docs.sort = i as u8;
                                                close_popup(ui);
                                            }
                                        }
                                    });
                                    let tag_label = match &self.docs.tag {
                                        Some(g) => trf!("Tags: {}", g),
                                        None => tr("Tags").to_string(),
                                    };
                                    let tagr = icon_button(
                                        ui,
                                        &t,
                                        Icon::Tag,
                                        if icons_only { "" } else { &tag_label },
                                        "Docs tag filter",
                                        true,
                                    );
                                    let all_tags = self.doc_tags();
                                    popup(ui, &tagr, ui.id().with("docs_tags"), 180.0, |ui| {
                                        if all_tags.is_empty() {
                                            ui.label(
                                                RichText::new(tr(
                                                    "No tags yet. Add tags under a Doc's title.",
                                                ))
                                                .color(t.text3),
                                            );
                                        }
                                        tighten(ui);
                                        let any = self.docs.tag.is_none();
                                        if menu_pick(
                                            ui,
                                            &t,
                                            Some(Icon::Tag),
                                            tr("Any tag"),
                                            any,
                                            "",
                                        )
                                        .clicked()
                                        {
                                            self.docs.tag = None;
                                            close_popup(ui);
                                        }
                                        for g in all_tags {
                                            let on = self.docs.tag.as_ref() == Some(&g);
                                            let col = tag_color(&g);
                                            if menu_pick_painted(ui, &t, &g, on, |p, c| {
                                                p.circle_filled(c, 4.5, col);
                                            })
                                            .clicked()
                                            {
                                                self.docs.tag = Some(g);
                                                close_popup(ui);
                                            }
                                        }
                                    });
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        let r = ui.add(
                                            field(&mut self.docs.search)
                                                .hint_text(tr("Search"))
                                                .desired_width(if icons_only {
                                                    120.0
                                                } else {
                                                    160.0
                                                }),
                                        );
                                        name_field(&r, "Search Docs");
                                    });
                                });
                                ui.add_space(8.0);
                                let w = ui.available_width();
                                let heads = ["Name", "Location", "Tags", "Date updated", "Sharing"];
                                let cols = docs_cols(ui, w, icons_only, &heads);
                                let (hr, _) = ui.allocate_exact_size(vec2(w, 30.0), Sense::hover());
                                for (i, h) in heads.iter().enumerate() {
                                    if icons_only && i != 0 && i != 3 {
                                        continue;
                                    }
                                    paint_fit(
                                        ui,
                                        pos2(hr.left() + cols[i] + 30.0, hr.center().y),
                                        Align2::LEFT_CENTER,
                                        tr(h),
                                        FontId::proportional(13.0),
                                        t.text2,
                                        cols[i + 1] - cols[i] - 34.0,
                                    );
                                }
                                ui.painter().hline(
                                    hr.x_range(),
                                    hr.bottom(),
                                    Stroke::new(1.0_f32, t.border),
                                );
                                let q = self.docs.search.to_lowercase();
                                let tag = self.docs.tag.clone();
                                let filter = self.hub.docs;
                                let mine_only = self.docs.mine;
                                let sort = self.docs.sort;
                                // borrowed to sort, then by id: a doc (body and
                                // all) is copied only for a row in sight
                                let docs: Vec<u64> =
                                    {
                                        let mut docs: Vec<(usize, &Doc)> = self
                                            .data
                                            .docs
                                            .iter()
                                            .enumerate()
                                            .filter(|(_, d)| match folder {
                                                // a folder's page: its docs
                                                Some(f) => {
                                                    d.parent.is_none()
                                                        && self.doc_shown(d)
                                                        && self.doc_folder_of(d) == Some(f)
                                                }
                                                None => self.doc_listed(d, filter),
                                            })
                                            .filter(|(_, d)| {
                                                q.is_empty() || d.title.to_lowercase().contains(&q)
                                            })
                                            .filter(|(_, d)| !mine_only || d.owner == me)
                                            .filter(|(_, d)| {
                                                tag.as_ref().is_none_or(|g| d.tags.contains(g))
                                            })
                                            .collect();
                                        match sort {
                                            1 => docs.sort_by_cached_key(|(_, d)| {
                                                d.title.to_lowercase()
                                            }),
                                            2 => docs
                                                .sort_by_key(|(_, d)| std::cmp::Reverse(d.created)),
                                            _ => docs
                                                .sort_by_key(|(_, d)| std::cmp::Reverse(d.updated)),
                                        }
                                        docs.into_iter().map(|(_, d)| d.id).collect()
                                    };
                                if docs.is_empty() {
                                    ui.add_space(20.0);
                                    ui.vertical_centered(|ui| {
                                        ui.label(
                                            RichText::new(tr("No Docs here yet")).color(t.text3),
                                        )
                                    });
                                }
                                for doc_id in docs {
                                    let (r, resp) =
                                        ui.allocate_exact_size(vec2(w, 40.0), Sense::click());
                                    if !ui.is_rect_visible(r) {
                                        continue;
                                    }
                                    let Some(d) =
                                        self.data.docs.iter().find(|d| d.id == doc_id).cloned()
                                    else {
                                        continue;
                                    };
                                    if resp.hovered() {
                                        ui.painter().rect_filled(r, 0.0, t.hover);
                                    }
                                    ui.painter().hline(
                                        r.x_range(),
                                        r.bottom(),
                                        Stroke::new(0.5_f32, t.border),
                                    );
                                    let ic = Rect::from_center_size(
                                        r.left_center() + vec2(44.0, 0.0),
                                        vec2(12.0, 15.0),
                                    );
                                    ui.painter().rect_filled(
                                        ic,
                                        2.0,
                                        Color32::from_rgb(16, 144, 224),
                                    );
                                    // shortened to leave room for its Wiki badge
                                    let badge = if d.is_wiki() {
                                        wiki_badge_width(ui.painter())
                                    } else {
                                        0.0
                                    };
                                    let tr_ = paint_fit(
                                        ui,
                                        r.left_center() + vec2(60.0, 0.0),
                                        Align2::LEFT_CENTER,
                                        &d.title,
                                        FontId::proportional(14.5),
                                        t.text,
                                        cols[1] - 60.0 - 8.0 - badge,
                                    );
                                    if d.is_wiki() {
                                        wiki_badge(ui.painter(), &t, tr_.right_center());
                                    }
                                    let loc = d
                                        .space
                                        .and_then(|sid| {
                                            self.data.spaces.iter().find(|s| s.id == sid)
                                        })
                                        .map(|s| (s.name.clone(), s.color));
                                    if icons_only {
                                    } else if let Some((n, c)) = loc {
                                        let lr = Rect::from_center_size(
                                            pos2(r.left() + cols[1] + 38.0, r.center().y),
                                            vec2(16.0, 16.0),
                                        );
                                        ui.painter().rect_filled(lr, 4.0, rgb(c));
                                        paint_fit(
                                            ui,
                                            pos2(r.left() + cols[1] + 52.0, r.center().y),
                                            Align2::LEFT_CENTER,
                                            &n,
                                            FontId::proportional(14.0),
                                            t.text2,
                                            cols[2] - cols[1] - 56.0,
                                        );
                                    } else {
                                        paint_fit(
                                            ui,
                                            pos2(r.left() + cols[1] + 30.0, r.center().y),
                                            Align2::LEFT_CENTER,
                                            tr("Workspace"),
                                            FontId::proportional(14.0),
                                            t.text2,
                                            cols[2] - cols[1] - 34.0,
                                        );
                                    }
                                    if icons_only {
                                    } else if d.tags.is_empty() {
                                        ui.painter().text(
                                            pos2(r.left() + cols[2] + 30.0, r.center().y),
                                            Align2::LEFT_CENTER,
                                            "\u{2013}",
                                            FontId::proportional(14.0),
                                            t.text3,
                                        );
                                    } else {
                                        // tag chips, clipped to the column
                                        let col = Rect::from_min_max(
                                            pos2(r.left() + cols[2] + 30.0, r.top()),
                                            pos2(r.left() + cols[3] + 24.0, r.bottom()),
                                        );
                                        let p = ui.painter().with_clip_rect(col);
                                        let mut x = col.left();
                                        for g in &d.tags {
                                            let c = tag_color(g);
                                            let gal = p.layout_no_wrap(
                                                g.clone(),
                                                FontId::proportional(11.0),
                                                c,
                                            );
                                            let cr = Rect::from_min_size(
                                                pos2(x, r.center().y - 9.0),
                                                vec2(gal.size().x + 12.0, 18.0),
                                            );
                                            p.rect_filled(cr, 4.0, c.gamma_multiply(0.16));
                                            p.galley(cr.center() - gal.size() / 2.0, gal, c);
                                            x = cr.right() + 4.0;
                                        }
                                    }
                                    paint_fit(
                                        ui,
                                        pos2(r.left() + cols[3] + 30.0, r.center().y),
                                        Align2::LEFT_CENTER,
                                        &fmt_ago(d.updated),
                                        FontId::proportional(14.0),
                                        t.text2,
                                        cols[4] - cols[3] - 34.0,
                                    );
                                    if let Some(m) = self
                                        .data
                                        .member(d.owner)
                                        .or_else(|| self.data.member(me))
                                        .filter(|_| !icons_only)
                                    {
                                        paint_avatar(
                                            ui.painter(),
                                            pos2(r.left() + cols[4] + 42.0, r.center().y),
                                            11.0,
                                            m,
                                            t.bg,
                                        );
                                    }
                                    name_it(&resp, &format!("Doc {}", d.title));
                                    if resp.clicked() {
                                        self.doc_open = Some(d.id);
                                    }
                                    resp.context_menu(|ui| self.doc_menu(ui, d.id, true));
                                }
                            });
                    });
            });
    }

    pub(super) fn doc_editor(&mut self, ui: &mut Ui) {
        let t = self.t();
        let Some(idx) = self
            .doc_open
            .and_then(|id| self.data.docs.iter().position(|d| d.id == id))
        else {
            self.doc_open = None;
            return;
        };
        let id = self.data.docs[idx].id;
        let key = format!("doc:{}", id);
        let starred = self.data.extra.starred.contains(&key);
        egui::Frame::new()
            .inner_margin(egui::Margin {
                left: 16,
                right: 12,
                top: 8,
                bottom: 8,
            })
            .show(ui, |ui| {
                // a compact window: its top bar's Back is the way to All Docs
                let compact = self.tier == super::shell::Tier::Compact;
                ui.horizontal(|ui| {
                    // in its own window: no list of docs to go back to
                    if !compact
                        && !self.in_popout()
                        && ui
                            .add(ghost(egui::Button::new(
                                RichText::new(tr("\u{2190}  All Docs")).color(t.text2),
                            )))
                            .clicked()
                    {
                        self.doc_open = None;
                    }
                    let loc = self.data.docs[idx]
                        .space
                        .and_then(|sid| self.data.spaces.iter().find(|s| s.id == sid))
                        .map(|s| s.name.clone())
                        .unwrap_or_else(|| tr("Workspace").into());
                    // the buttons always on the right, measured: the path
                    // gets what they leave (it was cut to a fixed 90 and
                    // the star and Shared were drawn over it), Shared
                    // keeping only its icon when even that is too little
                    let sp = ui.spacing().item_spacing.x;
                    let pad = ui.spacing().button_padding.x * 2.0;
                    let font = egui::TextStyle::Button.resolve(ui.style());
                    let text_w = |s: &str, f: &FontId| {
                        ui.painter()
                            .layout_no_wrap(s.to_string(), f.clone(), t.text)
                            .size()
                            .x
                    };
                    let shared_label = if self.data.docs[idx].private {
                        "Private"
                    } else {
                        "Shared"
                    };
                    let mut right = icon_button_width(ui, "")
                        + sp
                        + text_w("\u{2606}", &FontId::proportional(16.0))
                        + pad
                        + sp;
                    if !self.in_popout() {
                        right += icon_button_width(ui, "") + sp;
                    }
                    if self.data.docs[idx].is_wiki() {
                        right += 44.0 + sp;
                    }
                    if self.data.docs[idx].meeting_note {
                        right += 16.0
                            + sp
                            + text_w(
                                tr("Meeting Note"),
                                &egui::TextStyle::Small.resolve(ui.style()),
                            )
                            + sp;
                    }
                    // the path's "/  " and "  ▾" around the name
                    let frame = text_w("/    \u{25BE}", &font) + pad + sp;
                    let with_words = icon_button_width(ui, tr(shared_label)) + sp;
                    let room = ui.available_width() - right - frame;
                    let shared_words = room - with_words >= 60.0;
                    let name_room = room
                        - if shared_words {
                            with_words
                        } else {
                            icon_button_width(ui, "") + sp
                        };
                    let loc = fit_text(ui.painter(), &loc, &font, name_room.max(24.0));
                    // the location moves the doc to another Space; shared
                    // with me to view or comment it only says where it is
                    // (the server would put a move back), as in the ⋯ menu
                    let can_move = self.doc_level(id) >= crate::sync::Level::Edit;
                    let lr = ui.add_enabled(
                        can_move,
                        ghost(egui::Button::new(
                            RichText::new(format!("/  {}  \u{25BE}", loc)).color(t.text3),
                        )),
                    );
                    let lr = if can_move {
                        lr.on_hover_text(tr("Move to another Space"))
                    } else {
                        lr
                    };
                    name_it(&lr, "Doc location");
                    let cur_space = self.data.docs[idx].space;
                    // only Spaces I may put things in, as the ⋯ menu offers
                    let mut spaces: Vec<(Option<u64>, String)> =
                        vec![(None, tr("Workspace (no Space)").into())];
                    spaces.extend(
                        self.open_spaces()
                            .iter()
                            .filter(|s| self.space_level(s.id) >= crate::sync::Level::Edit)
                            .map(|s| (Some(s.id), s.name.clone())),
                    );
                    popup(ui, &lr, ui.id().with(("doc_move", id)), 200.0, |ui| {
                        tighten(ui);
                        ui.label(RichText::new(tr("Move to")).small().color(t.text3));
                        for (sid, name) in spaces {
                            let icon = if sid.is_some() {
                                Icon::Space
                            } else {
                                Icon::Building
                            };
                            if menu_pick(ui, &t, Some(icon), &name, cur_space == sid, "").clicked()
                            {
                                self.move_doc_to_space(id, sid);
                                close_popup(ui);
                            }
                        }
                    });
                    if self.data.docs[idx].is_wiki() {
                        let (r, br) = ui.allocate_exact_size(vec2(44.0, 18.0), Sense::hover());
                        name_it(&br, "Wiki badge");
                        wiki_badge(ui.painter(), &t, r.left_center() - vec2(8.0, 0.0));
                    }
                    if self.data.docs[idx].meeting_note {
                        let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                        line_icon(ui.painter(), Icon::Edit, r.center(), t.text3);
                        ui.label(RichText::new(tr("Meeting Note")).small().color(t.text3));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        // shared with me to view or comment: no buttons that
                        // change the doc (the server would put it back)
                        let can_edit = self.doc_level(id) >= crate::sync::Level::Edit;
                        let mr = icon_button(ui, &t, Icon::Dots, "", "Doc options", false)
                            .on_hover_text(tr("More"));
                        click_menu(&mr, |ui| self.doc_menu(ui, id, false));
                        self.pop_out_button(ui, super::popout::Pop::Doc(id));
                        // Copy link, Duplicate, Export, Archive and Delete
                        // are in the ⋯ menu: a row of words beside the star
                        // and Shared looked cluttered
                        // what's left of the row after the path on the left:
                        // a narrow window drops Last updated instead of
                        // drawing it over the path
                        let room = |ui: &Ui, text: &str| {
                            let w = ui
                                .painter()
                                .layout_no_wrap(
                                    text.to_string(),
                                    egui::TextStyle::Small.resolve(ui.style()),
                                    t.text,
                                )
                                .size()
                                .x;
                            ui.available_width() >= w + 16.0
                        };
                        let Some(idx) = self.data.docs.iter().position(|d| d.id == id) else {
                            return;
                        };
                        let d = &mut self.data.docs[idx];
                        let (kind, label) = if d.private {
                            (Icon::Lock, "Private")
                        } else {
                            (Icon::Teams, "Shared")
                        };
                        let clicked = ui
                            .add_enabled_ui(can_edit, |ui| {
                                icon_button_ex(
                                    ui,
                                    &t,
                                    kind,
                                    if shared_words { tr(label) } else { "" },
                                    label,
                                    false,
                                    0.0,
                                    t.text,
                                    t.text2,
                                )
                                .on_hover_text(tr("Who can see this Doc"))
                                .clicked()
                            })
                            .inner;
                        if clicked {
                            d.private = !d.private;
                            self.dirty = true;
                        }
                        let star = RichText::new(if starred { "\u{2605}" } else { "\u{2606}" })
                            .size(16.0)
                            .color(if starred { STAR_YELLOW } else { t.text2 });
                        if ui.add(ghost(egui::Button::new(star))).clicked() {
                            if starred {
                                self.data.extra.starred.retain(|s| s != &key);
                            } else {
                                self.data.extra.starred.push(key.clone());
                            }
                            self.dirty = true;
                        }
                        let updated = self
                            .data
                            .docs
                            .iter()
                            .find(|d| d.id == id)
                            .map(|d| trf!("Last updated {}", fmt_ago(d.updated)));
                        if let Some(d) = updated
                            .filter(|u| room(ui, u))
                            .and(self.data.docs.iter().find(|d| d.id == id))
                        {
                            ui.label(
                                RichText::new(trf!("Last updated {}", fmt_ago(d.updated)))
                                    .small()
                                    .color(t.text3),
                            );
                        }
                    });
                });
            });
        let r = ui.available_rect_before_wrap();
        ui.painter()
            .hline(r.x_range(), r.top(), Stroke::new(1.0_f32, t.border));
        // the header's ⋯ menu may have opened a copy or deleted this doc
        let Some(idx) = self
            .doc_open
            .and_then(|o| self.data.docs.iter().position(|d| d.id == o))
        else {
            return;
        };
        self.doc_body(ui, idx);
    }

    // ---------------------------------------------------------------- dashboards

    /// Whether a dashboard I can see is under a Dashboards filter: 1 the ones
    /// I made (older ones without a maker show in both), 2 the starred ones.
    fn dash_in_filter(&self, d: &Dashboard, filter: OwnFilter) -> bool {
        self.dash_shown(d)
            && match filter {
                OwnFilter::Mine => d.owner == self.data.me || d.owner == 0,
                OwnFilter::Favorites => self.data.extra.starred.contains(&format!("dash:{}", d.id)),
                OwnFilter::All => true,
            }
    }

    pub(super) fn dashboards_hub(&mut self, ui: &mut Ui) {
        let t = self.t();
        let n = |f: u8| {
            let dashes = &self.data.extra.dashboards;
            let f = OwnFilter::from_key(f);
            Some(dashes.iter().filter(|d| self.dash_in_filter(d, f)).count())
        };
        let filters = [
            SideFilter {
                key: 0,
                icon: FilterIcon::Line(Icon::Dashboards),
                label: "All Dashboards",
                count: n(0),
            },
            SideFilter {
                key: 1,
                icon: FilterIcon::Me,
                label: "My Dashboards",
                count: n(1),
            },
            SideFilter {
                key: 2,
                icon: FilterIcon::Star,
                label: "Favorites",
                count: n(2),
            },
        ];
        let sel = self.dash_open.is_none().then_some(self.hub.dash.key());
        let (clicked, plus) = self.hub_sidebar(
            ui,
            HubSide {
                id: "dash",
                title: tr("Dashboards"),
                find: ("Find a dashboard", tr("Find a dashboard")),
                filters: &filters,
                selected: sel,
                heading: tr("Dashboards"),
                add: Some(("Add a dashboard", tr("New Dashboard"))),
            },
        );
        if let Some(i) = clicked {
            self.hub.dash = OwnFilter::from_key(i);
            self.dash_open = None;
        }
        if plus {
            self.modal = Some(Modal::NewDashboard {
                name: tr("New Dashboard").into(),
            });
        }
        let me = self.data.me;
        let filter = self.hub.dash;
        // the compact window's sidebar fills it: no page under it
        if self.page_covered() {
            return;
        }
        egui::CentralPanel::default().frame(egui::Frame::new().fill(t.bg)).show_inside(ui, |ui| {
            if self.dash_open.is_some() {
                self.dashboard_content(ui);
                return;
            }
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                if !self.data.extra.dashboards.is_empty() {
                    egui::Frame::new().inner_margin(egui::Margin::symmetric(24, 16)).show(ui, |ui| {
                        ui.label(RichText::new(tr("Your Dashboards")).size(15.0));
                        // someone else's private dashboard stays out of the list
                        let shown: Vec<Dashboard> = self.data.extra.dashboards.iter().filter(|d| self.dash_in_filter(d, filter)).cloned().collect();
                        for d in shown {
                            ui.horizontal(|ui| {
                                self.star_toggle(ui, format!("dash:{}", d.id));
                                if icon_button_ex(ui, &t, Icon::Dashboards, &d.name, &d.name, false, 0.0, t.text, t.text2).clicked() {
                                    self.dash_open = Some(d.id);
                                }
                            });
                        }
                        if icon_button_ex(ui, &t, Icon::Dashboards, tr("Workspace overview"), "Workspace overview", false, 0.0, t.text, t.text2).clicked() {
                            self.dash_open = Some(WORKSPACE_OVERVIEW);
                        }
                    });
                }
                let choice = self.gallery(ui, tr("Choose a Dashboard template"), tr("Get started with a Dashboard template or create a custom Dashboard\nto fit your exact needs."), &[
                    ([0x44, 0x66, 0xff], Icon::Dashboards, "Simple Dashboard", "Manage and prioritize tasks", false),
                    ([0xb6, 0x60, 0xe0], Icon::Sparkle, "AI Team Center", "View team activity with AI", true),
                    ([0x0f, 0x9d, 0x9f], Icon::Clock, "Time Tracking", "View and report on time tracking metrics", false),
                    ([0x10, 0x90, 0xe0], Icon::List, "Project Management", "Analyze project progress and metrics", false),
                    ([0xb6, 0x60, 0xe0], Icon::Sparkle, "AI Personal Center", "Improve your performance and career with AI cards", true),
                ]);
                if let Some(name) = choice {
                    if name.starts_with("AI ") {
                        self.modal = Some(super::menus::unavailable(tr(&name)));
                    } else {
                        let id = self.data.new_id();
                        // each template shows its own set of cards; scratch shows them all
                        let kind = match name.as_str() {
                            "Simple Dashboard" => "simple",
                            "Time Tracking" => "time",
                            "Project Management" => "project",
                            _ => "",
                        };
                        let n = if name == "Start from scratch" { tr("New Dashboard").to_string() } else { tr(&name).to_string() };
                        self.data.extra.dashboards.push(Dashboard { id, name: n, space: None, owner: me, kind: kind.into(), ..Default::default() });
                        self.dash_open = Some(id);
                        self.dirty = true;
                    }
                }
            });
        });
    }

    /// A star that adds the item ("dash:ID", "wb:ID", "form:ID") to the
    /// sidebar's Favorites, or takes it off.
    pub(super) fn star_toggle(&mut self, ui: &mut Ui, key: String) {
        let t = self.t();
        let starred = self.data.extra.starred.contains(&key);
        let star = RichText::new(if starred { "\u{2605}" } else { "\u{2606}" })
            .size(16.0)
            .color(if starred { STAR_YELLOW } else { t.text2 });
        let r = ui
            .add(ghost(egui::Button::new(star)))
            .on_hover_text(if starred {
                tr("Remove from Favorites")
            } else {
                tr("Add to Favorites")
            });
        name_it(&r, &format!("Star {}", key));
        if r.clicked() {
            if starred {
                self.data.extra.starred.retain(|s| s != &key);
            } else {
                self.data.extra.starred.push(key);
            }
            self.dirty = true;
        }
    }

    /// Template gallery with a "Start from scratch" card; returns the chosen title.
    fn gallery(
        &mut self,
        ui: &mut Ui,
        title: &str,
        sub: &str,
        cards: &[([u8; 3], Icon, &str, &str, bool)],
    ) -> Option<String> {
        let t = self.t();
        let mut out = None;
        ui.add_space(60.0);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new(title).size(22.0).color(t.text));
            ui.add_space(6.0);
            ui.label(RichText::new(sub).size(15.0).color(t.text2));
        });
        ui.add_space(24.0);
        // three cards a row where they fit at 200 points or more, else two
        // (or one): three of 245 ran past a small window's right edge
        let w = ui.available_width();
        let (gap, margin) = (14.0, 24.0);
        let cols = (((w - 2.0 * margin + gap) / (200.0 + gap)).floor() as usize).clamp(1, 3);
        let cw = ((w - 2.0 * margin - gap * (cols - 1) as f32) / cols as f32).min(245.0);
        let total = cw * cols as f32 + gap * (cols - 1) as f32;
        let mut all: Vec<([u8; 3], Option<Icon>, &str, &str, bool)> = cards
            .iter()
            .map(|c| (c.0, Some(c.1), c.2, c.3, c.4))
            .collect();
        all.push(([0, 0, 0], None, "Start from scratch", "", false));
        for row in all.chunks(cols) {
            ui.horizontal(|ui| {
                ui.add_space(((w - total) / 2.0).max(0.0));
                ui.spacing_mut().item_spacing.x = gap;
                for (color, glyph, name, desc, ai) in row {
                    if gallery_card(ui, &t, cw, *color, *glyph, name, desc, *ai).clicked() {
                        out = Some(name.to_string());
                    }
                }
            });
            ui.add_space(14.0);
        }
        out
    }

    // ---------------------------------------------------------------- whiteboards

    /// Whether a whiteboard is under a Whiteboards filter: 1 the ones I made
    /// (older ones without a maker count as mine too), 2 the starred ones.
    pub(super) fn wb_in_filter(&self, w: &Whiteboard, filter: OwnFilter) -> bool {
        match filter {
            OwnFilter::Mine => w.owner == self.data.me || w.owner == 0,
            OwnFilter::Favorites => self.data.extra.starred.contains(&format!("wb:{}", w.id)),
            OwnFilter::All => true,
        }
    }

    pub(super) fn whiteboards_hub(&mut self, ui: &mut Ui) {
        let t = self.t();
        // the open board was deleted meanwhile (by a teammate): back to the
        // list, not an empty page
        let boards = &self.data.extra.whiteboards;
        if self
            .sweep
            .wb
            .open
            .is_some_and(|id| !boards.iter().any(|w| w.id == id))
        {
            self.sweep.wb.open = None;
        }
        let n = |f: u8| {
            let boards = &self.data.extra.whiteboards;
            let f = OwnFilter::from_key(f);
            Some(boards.iter().filter(|w| self.wb_in_filter(w, f)).count())
        };
        let filters = [
            SideFilter {
                key: 0,
                icon: FilterIcon::Line(Icon::Whiteboards),
                label: "All Whiteboards",
                count: n(0),
            },
            SideFilter {
                key: 1,
                icon: FilterIcon::Me,
                label: "My Whiteboards",
                count: n(1),
            },
            SideFilter {
                key: 2,
                icon: FilterIcon::Star,
                label: "Favorites",
                count: n(2),
            },
        ];
        let sel = self.sweep.wb.open.is_none().then_some(self.hub.wb.key());
        let (clicked, plus) = self.hub_sidebar(
            ui,
            HubSide {
                id: "wb",
                title: tr("Whiteboards"),
                find: ("Find a whiteboard", tr("Find a whiteboard")),
                filters: &filters,
                selected: sel,
                heading: tr("Boards"),
                add: Some(("Add a whiteboard", tr("New whiteboard"))),
            },
        );
        if let Some(i) = clicked {
            self.hub.wb = OwnFilter::from_key(i);
            self.sweep.wb.open = None;
        }
        if plus {
            self.new_whiteboard();
        }
        // the compact window's sidebar fills it: no page under it
        if self.page_covered() {
            return;
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(t.bg))
            .show_inside(ui, |ui| {
                if self.sweep.wb.open.is_some() {
                    self.whiteboard_canvas(ui);
                } else {
                    self.wb_library(ui);
                }
            });
    }

    // ---------------------------------------------------------------- goals

    pub(super) fn goals_hub(&mut self, ui: &mut Ui) {
        if self.data.extra.goals.is_empty() {
            self.goals_empty(ui);
        } else {
            self.goals_page(ui);
        }
    }

    // ---------------------------------------------------------------- teams

    pub(super) fn teams_hub(&mut self, ui: &mut Ui) {
        let t = self.t();
        let people = self.data.members.len();
        let mine = self
            .data
            .extra
            .teams
            .iter()
            .filter(|x| x.members.contains(&self.data.me))
            .count();
        let filters = [
            SideFilter {
                key: 0,
                icon: FilterIcon::Line(Icon::Teams),
                label: "All Teams",
                count: Some(self.data.extra.teams.len()),
            },
            SideFilter {
                key: 1,
                icon: FilterIcon::Line(Icon::Person),
                label: "All People",
                count: Some(people),
            },
            SideFilter {
                key: 2,
                icon: FilterIcon::Line(Icon::Subtasks),
                label: "Org Chart",
                count: None,
            },
            SideFilter {
                key: 3,
                icon: FilterIcon::Line(Icon::Chart),
                label: "Analytics",
                count: None,
            },
            SideFilter {
                key: 4,
                icon: FilterIcon::Me,
                label: "My Teams",
                count: Some(mine),
            },
        ];
        let sel = self.hub.teams.key();
        // teams are made and changed by the owner and admins on a server,
        // so the + is theirs alone
        let may = self.may_manage();
        let (clicked, plus) = self.hub_sidebar(
            ui,
            HubSide {
                id: "teams",
                title: tr("Teams"),
                find: ("Find a team", tr("Find a team")),
                filters: &filters,
                selected: sel,
                heading: tr("Teams"),
                add: may.then_some(("Add a team", tr("New team"))),
            },
        );
        if let Some(i) = clicked {
            self.hub.teams = TeamsPage::from_key(i);
            self.team_open = None;
        }
        if plus && may {
            self.new_team();
        }
        // the compact window's sidebar fills it: no page under it
        if self.page_covered() {
            return;
        }
        if self.hub.teams == TeamsPage::People {
            self.people_profile_panel(ui);
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(t.bg))
            .show_inside(ui, |ui| match self.hub.teams {
                TeamsPage::People => self.people_page(ui),
                TeamsPage::OrgChart => self.org_chart(ui),
                TeamsPage::Analytics => self.teams_workload(ui),
                TeamsPage::Mine => self.all_teams(ui, true),
                TeamsPage::Team => self.team_detail(ui),
                TeamsPage::All => self.all_teams(ui, false),
            });
    }

    pub(super) fn new_team(&mut self) {
        let id = self.data.new_id();
        let n = self.data.extra.teams.len();
        self.data.extra.teams.push(Team {
            id,
            name: crate::trf!("Team {}", n + 1),
            members: vec![self.data.me],
            color: STATUS_PALETTE[1 + (n * 3) % 13],
        });
        self.team_open = Some(id);
        self.hub.teams = TeamsPage::Team;
        self.dirty = true;
    }

    fn all_teams(&mut self, ui: &mut Ui, mine: bool) {
        let t = self.t();
        self.page_bar(ui, if mine { "My Teams" } else { "All Teams" }, |s, ui| {
            let tt = s.t();
            if s.may_manage() && primary_button(ui, &tt, tr("Create team")).clicked() {
                s.new_team();
            }
        });
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            egui::Frame::new().inner_margin(egui::Margin::symmetric(24, 16)).show(ui, |ui| {
                let me = self.data.me;
                let teams: Vec<Team> = self.data.extra.teams.iter().filter(|x| !mine || x.members.contains(&me)).cloned().collect();
                if teams.is_empty() && mine && !self.data.extra.teams.is_empty() {
                    ui.label(RichText::new(tr("You're not in any team yet")).color(t.text3));
                } else if teams.is_empty() && self.data.solo() && self.may_manage() {
                    // alone: a team of one means nothing yet, so invite first;
                    // Create team stays in the bar above
                    ui.add_space(60.0);
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new(tr("Invite people to make teams")).size(24.0));
                        ui.label(RichText::new(tr("You're the only one in this workspace. Invite the people you work with, then group them into teams.")).color(t.text2));
                        ui.add_space(12.0);
                        if primary_button(ui, &t, tr("Invite people")).clicked() {
                            self.modal = Some(Modal::Invite { emails: String::new(), role: "Member".into() });
                        }
                    });
                } else if teams.is_empty() {
                    ui.add_space(60.0);
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new(tr("Manage teams and see their work")).size(24.0));
                        ui.label(RichText::new(tr("Coordinate teams, organize members and see the details of their work.")).color(t.text2));
                        ui.add_space(12.0);
                        if self.may_manage() && primary_button(ui, &t, tr("Create team")).clicked() {
                            self.new_team();
                        }
                    });
                }
                for tm in teams {
                    let resp = egui::Frame::new().fill(t.card).stroke(Stroke::new(1.0_f32, t.border)).corner_radius(10).inner_margin(egui::Margin::same(14)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
                            ui.painter().rect_filled(r, 5.0, rgb(tm.color));
                            ui.label(RichText::new(&tm.name).size(16.0));
                            ui.label(RichText::new(if tm.members.len() == 1 { tr("1 member").to_string() } else { trf!("{} members", tm.members.len()) }).color(t.text2));
                            let (r, _) = ui.allocate_exact_size(vec2(90.0, 22.0), Sense::hover());
                            paint_avatars(ui.painter(), r.left_center(), 10.0, &tm.members, &self.data, t.card);
                        });
                    });
                    let card = ui.interact(resp.response.rect, ui.id().with(("team", tm.id)), Sense::click());
                    name_it(&card, &format!("Team {}", tm.name));
                    hover_bg(ui, &card, card.rect, 8.0);
                    if card.clicked() {
                        self.team_open = Some(tm.id);
                        self.hub.teams = TeamsPage::Team;
                    }
                    ui.add_space(8.0);
                }
            });
        });
    }

    fn team_detail(&mut self, ui: &mut Ui) {
        let t = self.t();
        let Some(ti) = self
            .team_open
            .and_then(|id| self.data.extra.teams.iter().position(|x| x.id == id))
        else {
            self.hub.teams = TeamsPage::All;
            return;
        };
        let members = self.data.members.clone();
        // a plain member on a server sees the team but doesn't change it
        let may = self.may_manage();
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(24, 16))
            .show(ui, |ui| {
                if !may {
                    ui.disable();
                }
                let tm = &mut self.data.extra.teams[ti];
                let name = ui.add(
                    egui::TextEdit::singleline(&mut tm.name)
                        .font(FontId::proportional(24.0))
                        .frame(false)
                        .desired_width(400.0f32.min(ui.available_width())),
                );
                name_field(&name, "Team name");
                if name.changed() {
                    self.dirty = true;
                }
                // the colours wrap in a narrow window
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(tr("Color")).color(t.text2));
                    for (i, c) in STATUS_PALETTE.iter().skip(1).enumerate() {
                        let (r, resp) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::click());
                        name_it(&resp, &format!("Team color {}", i + 1));
                        ui.painter().rect_filled(r.shrink(2.0), 4.0, rgb(*c));
                        hover_ring(ui, &resp, r.shrink(1.0), 5.0);
                        if tm.color == *c {
                            ui.painter().rect_stroke(
                                r,
                                5.0,
                                Stroke::new(1.5_f32, t.text),
                                egui::StrokeKind::Inside,
                            );
                        }
                        if resp.clicked() {
                            tm.color = *c;
                            self.dirty = true;
                        }
                    }
                });
                ui.label(RichText::new(tr("Members")).color(t.text2));
                ui.horizontal_wrapped(|ui| {
                    for m in &members {
                        let mut on = tm.members.contains(&m.id);
                        let label = if m.invited {
                            trf!("{} (invited)", m.shown())
                        } else {
                            m.shown().to_string()
                        };
                        if check(ui, &mut on, label).changed() {
                            if on {
                                tm.members.push(m.id);
                            } else {
                                tm.members.retain(|x| *x != m.id);
                            }
                            self.dirty = true;
                        }
                    }
                });
                ui.add_space(4.0);
                // a framed button like Delete on dashboards and whiteboards
                if may
                    && ui
                        .button(RichText::new(tr("Delete team")).color(t.danger))
                        .clicked()
                {
                    self.modal = Some(Modal::ConfirmRemove {
                        kind: "team",
                        id: tm.id,
                        name: tm.name.clone(),
                    });
                }
            });
        ui.separator();
        let ids = self.data.extra.teams[ti].members.clone();
        // each person's open tasks: how many, and the first six by name
        // (the tasks themselves aren't copied, and are looked through once)
        let live: Vec<&Task> = self
            .data
            .tasks
            .iter()
            .filter(|x| !self.data.is_closed(x) && self.data.task_live(x))
            .collect();
        let rows: Vec<(Member, usize, Vec<(u64, String)>)> = ids
            .iter()
            .filter_map(|id| {
                let m = self.data.member(*id)?.clone();
                let mut open: Vec<&Task> = live
                    .iter()
                    .copied()
                    .filter(|x| x.assignees.contains(id))
                    .collect();
                // the soonest due first (overdue on top), undated last
                open.sort_by_key(|x| (x.due.is_none(), x.due_moment()));
                let first = open
                    .iter()
                    .take(6)
                    .map(|x| (x.id, x.name.clone()))
                    .collect();
                Some((m, open.len(), first))
            })
            .collect();
        drop(live);
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(24, 8))
                    .show(ui, |ui| {
                        ui.label(RichText::new(tr("What the team is working on")).size(15.0));
                        for (m, n_open, first) in rows {
                            ui.horizontal(|ui| {
                                let (r, _) =
                                    ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
                                paint_avatar(ui.painter(), r.center(), 11.0, &m, t.bg);
                                ui.label(RichText::new(m.shown()).strong());
                                ui.label(
                                    RichText::new(if n_open == 1 {
                                        tr("1 open task").to_string()
                                    } else {
                                        trf!("{} open tasks", n_open)
                                    })
                                    .color(t.text2),
                                );
                            });
                            for (id, name) in &first {
                                if ui.link(format!("      {}", name)).clicked() {
                                    self.actions.push(Action::Open(*id));
                                }
                            }
                            if n_open > 6 {
                                ui.label(
                                    RichText::new(format!(
                                        "      {}",
                                        trf!("+{} more", n_open - 6)
                                    ))
                                    .small()
                                    .color(t.text3),
                                );
                            }
                            ui.add_space(6.0);
                        }
                    });
            });
    }

    fn org_chart(&mut self, ui: &mut Ui) {
        let t = self.t();
        // titled like People and Analytics beside it (it had the smaller
        // page bar with a line under it)
        egui::ScrollArea::both()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(24, 16))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(tr("Org Chart")).size(20.0));
                        });
                        ui.add_space(8.0);
                        for role in ["Owner", "Admin", "Member", "Guest"] {
                            let people: Vec<Member> = self
                                .data
                                .members
                                .iter()
                                .filter(|m| m.role.counted().name() == role)
                                .cloned()
                                .collect();
                            if people.is_empty() {
                                continue;
                            }
                            let heading = match role {
                                "Owner" => tr("Owners"),
                                "Admin" => tr("Admins"),
                                "Guest" => tr("Guests"),
                                _ => tr("Members"),
                            };
                            ui.label(RichText::new(heading).color(t.text2));
                            // cards line up at the top (a wrapped row centres
                            // each on the row so far, which stepped them down)
                            ui.with_layout(
                                Layout::left_to_right(Align::Min).with_main_wrap(true),
                                |ui| {
                                    for m in people {
                                        // a framed card isn't wrapped by egui: one
                                        // that doesn't fit starts the next row (they
                                        // ran off the right edge in one row)
                                        crate::widgets::wrap_unless_room(ui, 170.0 + 26.0);
                                        egui::Frame::new()
                                            .fill(t.card)
                                            .stroke(Stroke::new(1.0_f32, t.border))
                                            .corner_radius(10)
                                            .inner_margin(egui::Margin::same(12))
                                            .show(ui, |ui| {
                                                ui.set_width(170.0);
                                                ui.horizontal(|ui| {
                                                    let (r, _) = ui.allocate_exact_size(
                                                        vec2(30.0, 30.0),
                                                        Sense::hover(),
                                                    );
                                                    paint_avatar(
                                                        ui.painter(),
                                                        r.center(),
                                                        13.0,
                                                        &m,
                                                        t.card,
                                                    );
                                                    ui.vertical(|ui| {
                                                        ui.add(
                                                            egui::Label::new(
                                                                RichText::new(m.shown()).strong(),
                                                            )
                                                            .truncate(),
                                                        );
                                                        ui.label(
                                                            RichText::new(if m.invited {
                                                                tr("Invited")
                                                            } else {
                                                                tr(role)
                                                            })
                                                            .small()
                                                            .color(t.text3),
                                                        );
                                                    });
                                                });
                                            });
                                    }
                                },
                            );
                            ui.add_space(12.0);
                        }
                    });
            });
    }

    // ---------------------------------------------------------------- timesheets

    pub(super) fn timesheets_hub(&mut self, ui: &mut Ui) {
        let t = self.t();
        let ws = self.sheet_week;
        let me = self.data.me;
        // tabs bar
        egui::Frame::new()
            .inner_margin(egui::Margin {
                left: 20,
                right: 12,
                top: 6,
                bottom: 0,
            })
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.set_height(40.0);
                    // a compact window: the tabs alone (Back names the hub)
                    if self.tier != super::shell::Tier::Compact {
                        let (r, _) = ui.allocate_exact_size(vec2(16.0, 20.0), Sense::hover());
                        line_icon(ui.painter(), Icon::Timesheets, r.center(), t.text2);
                        ui.label(RichText::new(tr("Timesheets")).size(15.5));
                        ui.separator();
                    }
                    // no Approvals tab: submitting a week for approval isn't built
                    for (tab, label) in [
                        (SheetsTab::Mine, "My timesheet"),
                        (SheetsTab::All, "All timesheets"),
                    ] {
                        let sel = self.hub.sheets == tab;
                        let g = ui.painter().layout_no_wrap(
                            tr(label).to_string(),
                            FontId::proportional(15.0),
                            if sel { t.text } else { t.text3 },
                        );
                        let (r, resp) =
                            ui.allocate_exact_size(vec2(g.size().x + 16.0, 40.0), Sense::click());
                        name_it(&resp, label);
                        hover_bg(ui, &resp, r.shrink2(vec2(0.0, 6.0)), 6.0);
                        ui.painter().galley(
                            r.center() - g.size() / 2.0,
                            g,
                            if sel { t.text } else { t.text3 },
                        );
                        if sel {
                            ui.painter().rect_filled(
                                Rect::from_min_max(pos2(r.left(), r.bottom() - 2.0), r.max),
                                1.0,
                                t.text,
                            );
                        }
                        if resp.clicked() {
                            self.hub.sheets = tab;
                        }
                    }
                });
            });
        let r = ui.available_rect_before_wrap();
        ui.painter()
            .hline(r.x_range(), r.top(), Stroke::new(1.0_f32, t.border));
        // the theme's panel grey (a fixed light grey hid the dark theme's text)
        let bg = t.sidebar;
        ui.painter().rect_filled(
            Rect::from_min_max(r.min + vec2(0.0, 1.0), r.max),
            egui::CornerRadius {
                nw: 0,
                ne: 0,
                sw: 8,
                se: 8,
            },
            bg,
        );
        let compact = self.tier == super::shell::Tier::Compact;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            egui::Frame::new().inner_margin(egui::Margin::symmetric(if compact { 12 } else { 24 }, 18)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (back, fwd) = super::icons::period_arrows(ui, &t);
                    if back {
                        self.sheet_week = ws - Duration::days(7);
                    }
                    if fwd {
                        self.sheet_week = ws + Duration::days(7);
                    }
                    let r = ui.add(ghost(egui::Button::new(RichText::new(format!("{} - {}  \u{25BE}", ws.text("%b %-d"), (ws + Duration::days(6)).text("%b %-d"))).size(if compact { 15.0 } else { 20.0 }))));
                    name_it(&r, "Pick a week");
                    // a calendar: the week of the picked day opens
                    let mut d = Some(ws);
                    if let Some(true) = popup(ui, &r, ui.id().with("sheet_week_pick"), DATE_MENU_W, |ui| date_menu(ui, &t, ui.id().with("sheet_week_cal"), &mut d)) {
                        let d = d.unwrap_or_else(today);
                        self.sheet_week = sunday_week_start(d);
                    }
                    if self.hub.sheets == SheetsTab::Mine {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            // the view shown is outlined, like the composer's tabs
                            for (on, kind, label, hint) in [
                                (true, Icon::List, "Time entries", "Each piece of time you tracked this week, newest first"),
                                (false, Icon::Table, "Timesheet", "Your time on each task for each day of the week"),
                            ] {
                                let sel = self.sheet_entries == on;
                                if icon_button_ex(ui, &t, kind, if compact { "" } else { tr(label) }, label, sel, 0.0, if sel { t.text } else { t.text2 }, t.text2).on_hover_text(tr(hint)).clicked() {
                                    self.sheet_entries = on;
                                }
                            }
                        });
                    }
                });
                ui.add_space(14.0);
                match self.hub.sheets {
                    SheetsTab::All => self.all_timesheets(ui, ws),
                    _ => {
                        self.close_gone_entry_edit();
                        let has_any = self.data.tasks.iter().any(|x| x.time_entries.iter().any(|e| { let i = (local_date(e.start) - ws).num_days(); (0..7).contains(&i) && self.data.is_my_entry(x, e) }) || self.data.is_my_timer(x)) || !self.my_sheet_rows(ws).is_empty() || self.sheet_force;
                        if !has_any {
                            egui::Frame::new().fill(t.card).stroke(Stroke::new(1.0_f32, t.border)).corner_radius(12).inner_margin(egui::Margin::symmetric(30, 40)).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.vertical_centered(|ui| {
                                    let (r, _) = ui.allocate_exact_size(vec2(48.0, 48.0), Sense::hover());
                                    line_icon_scaled(ui.painter(), Icon::Timesheets, r.center(), t.text3, 2.6);
                                    ui.label(RichText::new(tr("Add entries to this week's timesheet")).size(17.0));
                                    ui.add_space(4.0);
                                    // what a timesheet is for: nothing else on the page says it
                                    ui.label(RichText::new(tr("Write down how long you worked on each task, day by day. Time from a task's timer is filled in for you.")).size(13.5).color(t.text2));
                                    ui.add_space(14.0);
                                });
                                let w = ui.available_width();
                                let cw = 200.0;
                                ui.horizontal(|ui| {
                                    ui.add_space(((w - 4.0 * cw - 30.0) / 2.0).max(0.0));
                                    for (icon, label) in [(Icon::Teams, "All assigned tasks"), (Icon::Table, "Last week's tasks"), (Icon::CheckPlus, "Individual tasks"), (Icon::Clock, "Track time")] {
                                        let (r, resp) = ui.allocate_exact_size(vec2(cw, 84.0), Sense::click());
                                        name_it(&resp, label);
                                        ui.painter().rect_filled(r, 10.0, if resp.hovered() { t.sidebar } else { t.card });
                                        ui.painter().rect_stroke(r, 10.0, Stroke::new(1.0_f32, t.border), egui::StrokeKind::Inside);
                                        let ib = Rect::from_min_size(r.min + vec2(14.0, 14.0), vec2(28.0, 28.0));
                                        ui.painter().rect_filled(ib, 6.0, t.hover);
                                        line_icon(ui.painter(), icon, ib.center(), t.text2);
                                        ui.painter().text(r.left_top() + vec2(14.0, 62.0), Align2::LEFT_CENTER, tr(label), FontId::proportional(13.5), t.text);
                                        if resp.clicked() {
                                            match label {
                                                "All assigned tasks" => {
                                                    let rows: Vec<u64> = self.data.tasks.iter().filter(|x| x.assignees.contains(&me) && !self.data.is_closed(x) && self.data.task_live(x)).map(|x| x.id).collect();
                                                    let none = rows.is_empty();
                                                    self.add_sheet_rows(ws, rows);
                                                    if none {
                                                        self.toast(tr("No open tasks are assigned to you"));
                                                    }
                                                }
                                                "Last week's tasks" => {
                                                    let lw = ws - Duration::days(7);
                                                    let rows: Vec<u64> = self.data.tasks.iter().filter(|x| x.time_entries.iter().any(|e| { let i = (local_date(e.start) - lw).num_days(); (0..7).contains(&i) && self.data.is_my_entry(x, e) })).map(|x| x.id).collect();
                                                    let none = rows.is_empty();
                                                    self.add_sheet_rows(ws, rows);
                                                    if none {
                                                        self.toast(tr("No time was tracked last week"));
                                                    }
                                                }
                                                "Individual tasks" => {
                                                    // show the grid; pick tasks with "+ Add task"
                                                    self.sheet_force = true;
                                                }
                                                // nothing to pick from: say why instead of an empty list
                                                _ if !self.data.tasks.iter().any(|x| self.task_visible(x)) => {
                                                    self.toast(tr("Make a task first: time is tracked on tasks"));
                                                    self.new_sheet_task(ws);
                                                }
                                                _ => {
                                                    let first = self.data.tasks.iter().find(|x| x.assignees.contains(&me) && self.task_visible(x)).map(|x| x.id).unwrap_or(0);
                                                    self.modal = Some(Modal::TrackTime { task: first });
                                                }
                                            }
                                        }
                                    }
                                });
                            });
                        } else if self.sheet_entries {
                            self.time_entries_list(ui, ws);
                        } else {
                            self.timesheet_grid(ui, ws);
                        }
                    }
                }
            });
        });
    }

    fn timesheet_grid(&mut self, ui: &mut Ui, ws: NaiveDate) {
        let t = self.t();
        let now = now_ts();
        let mut ids: Vec<u64> = self.my_sheet_rows(ws);
        let week = WeekOf::new(ws);
        let mut listed: HashSet<u64> = ids.iter().copied().collect();
        for x in &self.data.tasks {
            let any = x
                .time_entries
                .iter()
                .any(|e| week.day(e.start).is_some() && self.data.is_my_entry(x, e))
                || self.data.is_my_timer(x);
            if any && listed.insert(x.id) {
                ids.push(x.id);
            }
        }
        egui::Frame::new()
            .fill(t.card)
            .stroke(Stroke::new(1.0_f32, t.border))
            .corner_radius(10)
            .inner_margin(egui::Margin::same(12))
            .show(ui, |ui| {
                // a narrow window: the week keeps readable columns and
                // scrolls sideways
                let compact = self.tier != super::shell::Tier::Wide;
                let mut grid = |ui: &mut Ui| {
                let w = if compact {
                    ui.available_width().max(720.0)
                } else {
                    ui.available_width()
                };
                // the day columns narrow before the names go under 200 (in
                // the smallest window the grid ran past the right edge)
                let col = ((w - 200.0) / 8.0).clamp(60.0, 92.0);
                let name_w = (w - col * 8.0).max(120.0);
                let (hr, _) = ui.allocate_exact_size(vec2(w, 30.0), Sense::hover());
                ui.painter().text(
                    hr.left_center() + vec2(8.0, 0.0),
                    Align2::LEFT_CENTER,
                    tr("Task"),
                    FontId::proportional(13.0),
                    t.text2,
                );
                for i in 0..7 {
                    let d = ws + Duration::days(i);
                    let x = hr.left() + name_w + col * i as f32 + col / 2.0;
                    ui.painter().text(
                        pos2(x, hr.center().y),
                        Align2::CENTER_CENTER,
                        d.text("%a %-d"),
                        FontId::proportional(12.5),
                        if d == today() { t.danger } else { t.text2 },
                    );
                }
                ui.painter().text(
                    pos2(hr.left() + name_w + col * 7.5, hr.center().y),
                    Align2::CENTER_CENTER,
                    tr("Total"),
                    FontId::proportional(12.5),
                    t.text2,
                );
                ui.painter()
                    .hline(hr.x_range(), hr.bottom(), Stroke::new(1.0_f32, t.border));
                let mut totals = [0i64; 7];
                let mut drop_row = None;
                // rows out of sight are widgets only for the accessibility
                // tree or an open menu; otherwise they only hold their place
                // (their time still counts in the totals)
                let named = accesskit_on(ui.ctx()) || any_menu_was_open(ui.ctx());
                for id in &ids {
                    let Some(task) = self.task(*id) else {
                        continue;
                    };
                    let mut per = [0i64; 7];
                    // my time only: teammates' entries on the same task aren't mine to edit
                    for e in task
                        .time_entries
                        .iter()
                        .filter(|e| self.data.is_my_entry(task, e))
                    {
                        if let Some(i) = week.day(e.start) {
                            per[i] += e.end - e.start;
                        }
                    }
                    if let Some(st) = self.data.my_timer_start(task) {
                        if let Some(i) = week.day(st) {
                            per[i] += now - st;
                        }
                    }
                    let next = Rect::from_min_size(ui.cursor().min, vec2(w, 34.0));
                    if !named && !ui.is_rect_visible(next) {
                        for i in 0..7 {
                            totals[i] += per[i];
                        }
                        ui.allocate_space(vec2(w, 34.0));
                        continue;
                    }
                    let name = task.name.clone();
                    // time on an archived task still counts: mark the row so
                    let archived = !self.data.task_live(task);
                    let shown = if archived {
                        trf!("{} (archived)", name)
                    } else {
                        name.clone()
                    };
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        let (nr, nresp) =
                            ui.allocate_exact_size(vec2(name_w, 34.0), Sense::click());
                        name_it(&nresp, &format!("Task {}", name));
                        // shortened with an ellipsis before the row's ×
                        let font = FontId::proportional(14.0);
                        let fit = fit_text(ui.painter(), &shown, &font, name_w - 34.0);
                        ui.painter().text(
                            nr.left_center() + vec2(8.0, 0.0),
                            Align2::LEFT_CENTER,
                            fit,
                            font,
                            if archived { t.text3 } else { t.text },
                        );
                        // take the row off (and my time on it this week)
                        let xr = Rect::from_center_size(
                            nr.right_center() - vec2(14.0, 0.0),
                            vec2(20.0, 20.0),
                        );
                        let x = ui.interact(xr, ui.id().with(("sheet_x", *id)), Sense::click());
                        name_it(&x, &format!("Remove row {}", name));
                        if nresp.hovered() || x.hovered() {
                            ui.painter().text(
                                xr.center(),
                                Align2::CENTER_CENTER,
                                "\u{00D7}",
                                FontId::proportional(10.0),
                                if x.hovered() { t.danger } else { t.text3 },
                            );
                        }
                        if x.clicked() {
                            drop_row = Some(*id);
                        } else if nresp.clicked() {
                            self.actions.push(Action::Open(*id));
                        }
                        let mut sum = 0;
                        for i in 0..7 {
                            totals[i] += per[i];
                            sum += per[i];
                            let before = per[i] as f64 / 3600.0;
                            let mut hours = before;
                            // never clamp what is already there: a day over 24h
                            // (entries from elsewhere) would be cut just by drawing
                            let r = ui
                                .add_sized(
                                    [col - 8.0, 26.0],
                                    egui::DragValue::new(&mut hours)
                                        .range(0.0..=24.0)
                                        .clamp_existing_to_range(false)
                                        .speed(0.05)
                                        .custom_formatter(
                                            |h, _| fmt_hm((h * 3600.0).round() as i64),
                                        )
                                        .custom_parser(|s| {
                                            if s.trim() == "-" {
                                                return Some(0.0);
                                            }
                                            super::taskfields::parse_estimate(s)
                                                .map(|m| m as f64 / 60.0)
                                        }),
                                )
                                .on_hover_text(tr(
                                    "Type the time, like 1h 30m, or drag left and right",
                                ));
                            name_it(&r, &format!("Time on {} day {}", name, i + 1));
                            ui.add_space(8.0);
                            if r.changed() && hours != before {
                                self.set_day_time(*id, ws + Duration::days(i as i64), hours);
                            }
                        }
                        let (tr, _) = ui.allocate_exact_size(vec2(col, 34.0), Sense::hover());
                        ui.painter().text(
                            tr.center(),
                            Align2::CENTER_CENTER,
                            fmt_hm(sum),
                            FontId::proportional(13.0),
                            t.text,
                        );
                    });
                }
                // no rows yet: say how the grid is filled in instead of a blank gap
                if !ids.iter().any(|id| self.task(*id).is_some()) {
                    let (hr, _) = ui.allocate_exact_size(vec2(w, 44.0), Sense::hover());
                    ui.painter().text(
                        hr.left_center() + vec2(8.0, 0.0),
                        Align2::LEFT_CENTER,
                        tr("Add a task you worked on below, then type how long you spent under each day."),
                        FontId::proportional(13.5),
                        t.text3,
                    );
                }
                if let Some(id) = drop_row {
                    self.drop_sheet_row(ws, id);
                    if let Some(ti) = self.data.tasks.iter().position(|x| x.id == id) {
                        let task = &self.data.tasks[ti];
                        let keep: Vec<bool> = task
                            .time_entries
                            .iter()
                            .map(|e| {
                                !((0..7).contains(&(local_date(e.start) - ws).num_days())
                                    && self.data.is_my_entry(task, e))
                            })
                            .collect();
                        if keep.iter().any(|k| !k) {
                            let task = &mut self.data.tasks[ti];
                            let mut it = keep.iter();
                            task.time_entries.retain(|_| *it.next().unwrap_or(&true));
                            self.dirty = true;
                            self.toast =
                                Some((trf!("Removed this week's time on {}", task.name), now_ts()));
                        }
                    }
                }
                let (fr, _) = ui.allocate_exact_size(vec2(w, 32.0), Sense::hover());
                ui.painter()
                    .hline(fr.x_range(), fr.top(), Stroke::new(1.0_f32, t.border));
                ui.painter().text(
                    fr.left_center() + vec2(8.0, 0.0),
                    Align2::LEFT_CENTER,
                    tr("Total"),
                    FontId::proportional(13.5),
                    t.text,
                );
                let mut all = 0;
                for (i, v) in totals.iter().enumerate() {
                    all += v;
                    ui.painter().text(
                        pos2(
                            fr.left() + name_w + col * i as f32 + col / 2.0 - 4.0,
                            fr.center().y,
                        ),
                        Align2::CENTER_CENTER,
                        fmt_hm(*v),
                        FontId::proportional(12.5),
                        t.text2,
                    );
                }
                ui.painter().text(
                    pos2(fr.left() + name_w + col * 7.5, fr.center().y),
                    Align2::CENTER_CENTER,
                    fmt_hm(all),
                    FontId::proportional(13.0),
                    t.text,
                );
                ui.horizontal(|ui| {
                    let tasks: Vec<(u64, String)> = self
                        .data
                        .tasks
                        .iter()
                        .filter(|x| !ids.contains(&x.id) && self.data.task_live(x))
                        .map(|x| (x.id, x.name.clone()))
                        .collect();
                    let any_task = self.data.tasks.iter().any(|x| self.data.task_live(x));
                    ui.menu_button(tr("+ Add task"), |ui| {
                        // an empty menu showed as a bare dot: say why there is nothing
                        if tasks.is_empty() {
                            ui.add(
                                egui::Label::new(RichText::new(tr(if any_task {
                                    "Every task is already on this week's timesheet"
                                } else {
                                    "No tasks yet: time is tracked on tasks"
                                }))
                                .color(t.text2))
                                .wrap_mode(egui::TextWrapMode::Extend),
                            );
                        }
                        egui::ScrollArea::vertical()
                            .max_height(420.0)
                            .show(ui, |ui| {
                                tighten(ui);
                                for (id, n) in &tasks {
                                    if menu_item(ui, &t, Icon::Task, n).clicked() {
                                        self.add_sheet_rows(ws, vec![*id]);
                                        ui.close_menu();
                                    }
                                }
                            });
                        // a task can be made right here: saying "make one first"
                        // left people asking where
                        ui.separator();
                        let nt = menu_item(ui, &t, Icon::Plus, tr("New task"));
                        name_it(&nt, "+ New task");
                        if nt.clicked() {
                            self.new_sheet_task(ws);
                            ui.close_menu();
                        }
                    });
                });
                };
                if compact {
                    egui::ScrollArea::horizontal()
                        .id_salt("sheet_grid")
                        .show(ui, |ui| grid(ui));
                } else {
                    grid(ui);
                }
            });
    }

    /// The tasks I added to the timesheet of the week starting `ws` with
    /// "+ Add task" (kept per person). Rows added before rows had a week
    /// show in every week until removed.
    pub(super) fn my_sheet_rows(&self, ws: NaiveDate) -> Vec<u64> {
        let me = self.data.me;
        let wk = sheet_week_key(ws);
        let mut ids: Vec<u64> = self
            .data
            .extra
            .sheet_rows
            .iter()
            .filter(|r| r[0] == me)
            .map(|r| r[1])
            .collect();
        for r in &self.data.extra.sheet_week_rows {
            if r[0] == me && r[2] == wk && !ids.contains(&r[1]) {
                ids.push(r[1]);
            }
        }
        ids.retain(|id| self.task(*id).is_some_and(|x| self.data.task_live(x)));
        ids
    }

    /// The Create Task window for a task of mine that goes on the timesheet
    /// of the week starting `ws` once made. With no List to put it in, the
    /// New List (or New Space) dialog opens instead and says why.
    fn new_sheet_task(&mut self, ws: NaiveDate) {
        self.open_quick_add(None);
        let me = self.data.me;
        if let Some(qa) = self.quick_add.as_mut() {
            qa.sheet_week = Some(ws);
            if !qa.assignees.contains(&me) {
                qa.assignees.push(me);
            }
        }
    }

    /// Adds rows to my timesheet for the week starting `ws` only.
    pub(super) fn add_sheet_rows(&mut self, ws: NaiveDate, ids: Vec<u64>) {
        let me = self.data.me;
        let wk = sheet_week_key(ws);
        for id in ids {
            if !self.data.extra.sheet_week_rows.contains(&[me, id, wk]) {
                self.data.extra.sheet_week_rows.push([me, id, wk]);
            }
        }
        self.dirty = true;
    }

    /// Takes a row off my timesheet for that week (an old row without a
    /// week goes from every week).
    pub(super) fn drop_sheet_row(&mut self, ws: NaiveDate, id: u64) {
        let me = self.data.me;
        let wk = sheet_week_key(ws);
        self.data.extra.sheet_rows.retain(|r| *r != [me, id]);
        self.data
            .extra
            .sheet_week_rows
            .retain(|r| *r != [me, id, wk]);
        self.dirty = true;
    }

    /// Sets my time on one task and day to `hours` (as the grid shows it, my
    /// running timer included) by adding or taking away the difference from
    /// my entries that day. Teammates' entries are never touched.
    pub(super) fn set_day_time(&mut self, task_id: u64, day: NaiveDate, hours: f64) {
        let now = now_ts();
        let me = self.data.me;
        let Some(ti) = self.data.tasks.iter().position(|x| x.id == task_id) else {
            return;
        };
        let task = &self.data.tasks[ti];
        let running = self
            .data
            .my_timer_start(task)
            .filter(|st| local_date(*st) == day)
            .map(|st| now - st)
            .unwrap_or(0);
        let mine: Vec<usize> = task
            .time_entries
            .iter()
            .enumerate()
            .filter(|(_, e)| local_date(e.start) == day && self.data.is_my_entry(task, e))
            .map(|(k, _)| k)
            .collect();
        let have: i64 = mine
            .iter()
            .map(|k| task.time_entries[*k].end - task.time_entries[*k].start)
            .sum();
        let want = ((hours * 3600.0).round() as i64 - running).max(0);
        let task = &mut self.data.tasks[ti];
        if want > have {
            let start = local_ts(day, nine_am()).unwrap_or(now);
            // one entry typed in the grid per day: grow it instead of adding
            // a new one on every step of a drag
            if let Some(e) = task
                .time_entries
                .iter_mut()
                .rev()
                .find(|e| e.start == start && e.member == me)
            {
                e.end += want - have;
            } else {
                task.time_entries.push(TimeEntry {
                    start,
                    end: start + (want - have),
                    member: me,
                });
            }
        } else if want < have {
            // take it off my latest entries first
            let mut cut = have - want;
            let mut gone = vec![];
            for k in mine.into_iter().rev() {
                let e = &mut task.time_entries[k];
                let len = e.end - e.start;
                if len <= cut {
                    cut -= len;
                    gone.push(k);
                } else {
                    e.end -= cut;
                    cut = 0;
                }
                if cut == 0 {
                    break;
                }
            }
            gone.sort_unstable();
            for k in gone.into_iter().rev() {
                task.time_entries.remove(k);
            }
        }
        self.dirty = true;
    }

    /// The entry being changed is found again by whose it is and when it
    /// starts: a merge since the last frame may have moved it in the list,
    /// changed it or taken it away. Checked before the page is drawn: with
    /// the week's last entry gone the page shows no list to close it in.
    fn close_gone_entry_edit(&mut self) {
        if let Some(ed) = &self.sweep.entry_edit {
            let there = self
                .data
                .tasks
                .iter()
                .find(|x| x.id == ed.task)
                .is_some_and(|x| {
                    x.time_entries
                        .iter()
                        .any(|e| e.member == ed.member && e.start == ed.start)
                });
            if !there {
                self.sweep.entry_edit = None;
                self.toast(tr("The time entry you were changing was changed somewhere else, so it was closed without saving."));
            }
        }
    }

    fn time_entries_list(&mut self, ui: &mut Ui, ws: NaiveDate) {
        let t = self.t();
        // (start, end, task name, task, whose as saved)
        let mut rows: Vec<(i64, i64, String, u64, u64)> = vec![];
        let week = WeekOf::new(ws);
        for x in &self.data.tasks {
            for e in &x.time_entries {
                if week.day(e.start).is_some() && self.data.is_my_entry(x, e) {
                    // time on an archived task still counts: mark the entry so
                    let name = if self.data.task_live(x) {
                        x.name.clone()
                    } else {
                        trf!("{} (archived)", x.name)
                    };
                    rows.push((e.start, e.end, name, x.id, e.member));
                }
            }
        }
        rows.sort_by_key(|r| std::cmp::Reverse(r.0));
        egui::Frame::new()
            .fill(t.card)
            .stroke(Stroke::new(1.0_f32, t.border))
            .corner_radius(10)
            .inner_margin(egui::Margin::same(12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                // (task, whose, start) of the entry to take away
                let mut remove = None;
                // (task, whose, old start, new start, hours)
                let mut save = None;
                // a narrow card puts the date over the task, which then has
                // the row beside its time and buttons
                let stacked = ui.available_width() < 480.0;
                for (i, (s, e, name, id, member)) in rows.iter().enumerate() {
                    let local = local(*s);
                    let when = local
                        .map(|d| d.text("%a %b %-d, %-I:%M %p"))
                        .unwrap_or_default();
                    let editing = self
                        .sweep
                        .entry_edit
                        .as_ref()
                        .is_some_and(|x| x.task == *id && x.member == *member && x.start == *s);
                    if stacked && i > 0 {
                        ui.add_space(6.0);
                    }
                    if stacked && !editing {
                        ui.label(RichText::new(&when).color(t.text2));
                    }
                    // the editing row wraps in a narrow card
                    let row = |ui: &mut Ui, f: &mut dyn FnMut(&mut Ui)| {
                        if editing {
                            ui.horizontal_wrapped(|ui| f(ui));
                        } else {
                            ui.horizontal(|ui| f(ui));
                        }
                    };
                    row(ui, &mut |ui: &mut Ui| {
                        if let Some(ed) = self
                            .sweep
                            .entry_edit
                            .as_mut()
                            .filter(|x| x.task == *id && x.member == *member && x.start == *s)
                        {
                            ui.label(
                                RichText::new(
                                    local.map(|d| d.text("%a %b %-d")).unwrap_or_default(),
                                )
                                .color(t.text2),
                            );
                            let st =
                                ui.add(field(&mut ed.at).hint_text("09:00").desired_width(54.0));
                            name_field(&st, "Entry start");
                            let hr = ui.add(
                                egui::DragValue::new(&mut ed.hours)
                                    .range(0.0..=24.0)
                                    .speed(0.05)
                                    .max_decimals(2)
                                    .suffix("h"),
                            );
                            name_it(&hr, "Entry hours");
                            ui.label(name.as_str());
                            if ui.button(tr("Save")).clicked() {
                                let day = local.map(|d| d.date_naive()).unwrap_or_else(today);
                                save = Some((*id, *member, *s, reminder_ts(day, &ed.at), ed.hours));
                            }
                            if ui.button(tr("Cancel")).clicked() {
                                self.sweep.entry_edit = None;
                            }
                            return;
                        }
                        if !stacked {
                            ui.label(RichText::new(&when).color(t.text2));
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let x = ui.add(ghost(egui::Button::new(
                                RichText::new("\u{00D7}").color(t.text3),
                            )));
                            name_it(&x, &format!("Remove time entry {}", when));
                            if x.clicked() {
                                remove = Some((*id, *member, *s));
                            }
                            let ed =
                                ui.add(ghost(egui::Button::new(RichText::new(tr("Edit")).small())));
                            name_it(&ed, &format!("Edit entry {}", name));
                            if ed.clicked() {
                                let at = local
                                    .map(|d| d.format("%H:%M").to_string())
                                    .unwrap_or_else(|| "09:00".into());
                                self.sweep.entry_edit = Some(super::more::EntryEdit {
                                    task: *id,
                                    member: *member,
                                    start: *s,
                                    at,
                                    hours: (e - s) as f64 / 3600.0,
                                });
                            }
                            ui.label(fmt_duration(e - s));
                            // the task's name gets what is left, shortened
                            // with "…" before the time
                            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                                if ui.link(name).clicked() {
                                    self.actions.push(Action::Open(*id));
                                }
                            });
                        });
                    });
                }
                if rows.is_empty() {
                    ui.label(RichText::new(tr("No time entries this week")).color(t.text3));
                }
                if let Some((id, member, old, start, hours)) = save {
                    if let Some(e) = self
                        .data
                        .tasks
                        .iter_mut()
                        .find(|x| x.id == id)
                        .and_then(|x| {
                            x.time_entries
                                .iter_mut()
                                .find(|e| e.member == member && e.start == old)
                        })
                    {
                        e.start = start;
                        e.end = start + (hours * 3600.0).round() as i64;
                        self.dirty = true;
                    }
                    self.sweep.entry_edit = None;
                }
                if let Some((id, member, start)) = remove {
                    if let Some(task) = self.data.tasks.iter_mut().find(|x| x.id == id) {
                        if let Some(k) = task
                            .time_entries
                            .iter()
                            .position(|e| e.member == member && e.start == start)
                        {
                            task.time_entries.remove(k);
                            self.sweep.entry_edit = None;
                            self.dirty = true;
                        }
                    }
                }
            });
    }

    fn all_timesheets(&mut self, ui: &mut Ui, ws: NaiveDate) {
        let t = self.t();
        egui::Frame::new()
            .fill(t.card)
            .stroke(Stroke::new(1.0_f32, t.border))
            .corner_radius(10)
            .inner_margin(egui::Margin::same(12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                // by whose time it is, not by who the task is assigned to
                let me = self.data.me;
                let solo = self.data.solo();
                let week = WeekOf::new(ws);
                let mut per: std::collections::HashMap<u64, i64> = std::collections::HashMap::new();
                for x in &self.data.tasks {
                    for e in &x.time_entries {
                        if week.day(e.start).is_some() {
                            let owner = match x.entry_owner(e) {
                                0 if solo => me,
                                o => o,
                            };
                            *per.entry(owner).or_default() += e.end - e.start;
                        }
                    }
                }
                for m in self.data.members.clone() {
                    let total = per.remove(&m.id).unwrap_or(0);
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
                        paint_avatar(ui.painter(), r.center(), 11.0, &m, t.card);
                        ui.label(m.shown());
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(if total > 0 {
                                fmt_duration(total)
                            } else {
                                "-".into()
                            });
                        });
                    });
                }
                // old entries on unassigned tasks, and people no longer here
                let rest: i64 = per.values().sum();
                if rest > 0 {
                    ui.horizontal(|ui| {
                        ui.add_space(30.0);
                        ui.label(RichText::new(tr("Unknown")).color(t.text2));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(fmt_duration(rest));
                        });
                    });
                }
            });
    }
}

/// Which day of the week starting on `ws` a moment is on (0 its first),
/// as `local_date` says; moments days away from the week are known to be
/// outside it without looking up the time zone for each.
struct WeekOf {
    ws: NaiveDate,
    lo: i64,
    hi: i64,
}

impl WeekOf {
    fn new(ws: NaiveDate) -> WeekOf {
        // two days to spare either side, for any change of the clocks
        let midnight = chrono::NaiveTime::MIN;
        WeekOf {
            ws,
            lo: local_ts(ws, midnight).map_or(i64::MIN, |t| t - 2 * 86_400),
            hi: local_ts(ws + Duration::days(7), midnight).map_or(i64::MAX, |t| t + 2 * 86_400),
        }
    }

    fn day(&self, ts: i64) -> Option<usize> {
        if ts < self.lo || ts > self.hi {
            return None;
        }
        let i = (local_date(ts) - self.ws).num_days();
        (0..7).contains(&i).then_some(i as usize)
    }
}

/// How a week is stored with a timesheet row: its first day, counted in days.
fn sheet_week_key(ws: NaiveDate) -> u64 {
    ws.num_days_from_ce().max(0) as u64
}
