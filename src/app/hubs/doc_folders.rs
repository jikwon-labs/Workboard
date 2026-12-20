// The Docs sidebar's folders (`Extra::doc_folders`), the team's: its top
// level docs are filed in them (`Doc::folder`). The sidebar lists the
// folders (by name until one is dragged into place, `DocFolder::rank`),
// each with its docs, over the docs in no folder. A
// folder's row works as a Folder's on Home: its icon folds it, the rest of
// the row opens it as a page of its docs, and "..." and "+" show under the
// pointer. A doc dragged onto a folder goes into it, onto the heading it
// comes out; dragged above or below another doc it goes there, in that
// doc's folder (`Doc::rank`); a folder dragged above or below another goes
// there. A doc's menu has Move to folder too.

use super::*;
use crate::app::parity::close_any;
use crate::sync::Level;

/// A doc being dragged in the Docs sidebar (its id).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct DocDrag(pub u64);

/// A folder being dragged in the Docs sidebar (its id).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct FolderDrag(pub u64);

/// A top level doc's line in the Docs sidebar.
struct SideDoc {
    id: u64,
    /// as shown ("Untitled" for none)
    title: String,
    wiki: bool,
    /// its title has what the sidebar's search holds
    hit: bool,
    /// it, or one of its pages, changed since I last saw it (bold, a dot)
    unseen: bool,
}

/// While something other than `id` (a `P`, whose id `of` tells) is dragged
/// over `id`'s row `rect`: a line above or below the row, by which half the
/// mouse is in, where it would go; when the mouse is let go there, hands
/// back the dragged id and whether below.
fn drop_line<P: Clone + Send + Sync + 'static>(
    ui: &Ui,
    t: &Theme,
    rect: Rect,
    of: impl Fn(&P) -> u64,
    id: u64,
) -> Option<(u64, bool)> {
    let dragged = of(&*egui::DragAndDrop::payload::<P>(ui.ctx())?);
    if dragged == id || !ui.rect_contains_pointer(rect) {
        return None;
    }
    let at = ui.ctx().pointer_interact_pos()?;
    let below = at.y > rect.center().y;
    let y = if below { rect.bottom() } else { rect.top() };
    let x0 = rect.left() + 8.0;
    let stroke = Stroke::new(2.0_f32, t.accent_text);
    ui.painter()
        .line_segment([pos2(x0, y), pos2(rect.right() - 4.0, y)], stroke);
    ui.painter().circle_stroke(pos2(x0, y), 3.0, stroke);
    if !ui.input(|i| i.pointer.any_released()) {
        return None;
    }
    egui::DragAndDrop::take_payload::<P>(ui.ctx()).map(|_| (dragged, below))
}

/// Where a folder's folded state is kept (my own, in `folded_nav`).
fn fold_key(id: u64) -> String {
    format!("doc_folder:{}", id)
}

/// A folder's name as shown: "Untitled" while it has none.
fn shown_name(name: &str) -> String {
    if name.trim().is_empty() {
        tr("Untitled").to_string()
    } else {
        name.to_string()
    }
}

impl App {
    /// The Docs folders as the sidebar lists them: (id, name as shown).
    /// Those dragged into place (`DocFolder::rank`) come first in that
    /// order, then the rest by name; before any folder was dragged, all by
    /// name.
    pub(crate) fn doc_folders_in_order(&self) -> Vec<(u64, String)> {
        let mut v: Vec<(Option<f64>, u64, String)> = self
            .data
            .extra
            .doc_folders
            .iter()
            .map(|f| (f.rank, f.id, shown_name(&f.name)))
            .collect();
        v.sort_by(|a, b| match (a.0, b.0) {
            (Some(x), Some(y)) => x.total_cmp(&y).then(a.1.cmp(&b.1)),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => (a.2.to_lowercase(), a.1).cmp(&(b.2.to_lowercase(), b.1)),
        });
        v.into_iter().map(|(_, id, n)| (id, n)).collect()
    }

    /// Folder `folder` let go just above (or `below`) folder `target`'s
    /// row: put in that place. The first time, every folder is given its
    /// place as listed, so the others stay where they were.
    pub(crate) fn place_doc_folder(&mut self, folder: u64, target: u64, below: bool) {
        if folder == target {
            return;
        }
        let mut order: Vec<u64> = self
            .doc_folders_in_order()
            .into_iter()
            .map(|(id, _)| id)
            .filter(|id| *id != folder)
            .collect();
        let Some(i) = order.iter().position(|id| *id == target) else {
            return;
        };
        order.insert(if below { i + 1 } else { i }, folder);
        let fs = &mut self.data.extra.doc_folders;
        let rank_of =
            |fs: &Vec<DocFolder>, id: u64| fs.iter().find(|f| f.id == id).and_then(|f| f.rank);
        let at = order.iter().position(|id| *id == folder).unwrap();
        let unranked = order
            .iter()
            .any(|id| *id != folder && rank_of(fs, *id).is_none());
        if unranked {
            // the first drag (or a folder made since): number them all
            for f in fs.iter_mut() {
                f.rank = order.iter().position(|id| *id == f.id).map(|i| i as f64);
            }
        } else {
            let above = at.checked_sub(1).and_then(|j| rank_of(fs, order[j]));
            let under = order.get(at + 1).and_then(|id| rank_of(fs, *id));
            let rank = match (above, under) {
                (Some(a), Some(b)) => (a + b) / 2.0,
                (Some(a), None) => a + 1.0,
                (None, Some(b)) => b - 1.0,
                (None, None) => 0.0,
            };
            if let Some(f) = fs.iter_mut().find(|f| f.id == folder) {
                f.rank = Some(rank);
            }
        }
        self.dirty = true;
    }

    /// The folder doc `d` is listed under: the one it is filed in, while
    /// that folder is there.
    pub(crate) fn doc_folder_of(&self, d: &Doc) -> Option<u64> {
        let f = d.folder_id()?;
        self.data
            .extra
            .doc_folders
            .iter()
            .any(|x| x.id == f)
            .then_some(f)
    }

    /// Folder `id`'s name as shown, while it is there.
    pub(crate) fn doc_folder_name(&self, id: u64) -> Option<String> {
        self.data
            .extra
            .doc_folders
            .iter()
            .find(|f| f.id == id)
            .map(|f| shown_name(&f.name))
    }

    /// The folder whose page the Docs hub shows, while it is there.
    pub(crate) fn doc_folder_page(&self) -> Option<u64> {
        self.hub
            .doc_folder
            .filter(|f| self.data.extra.doc_folders.iter().any(|x| x.id == *f))
    }

    /// Makes a Docs folder named `name` for everyone; returns its id.
    pub(crate) fn new_doc_folder(&mut self, name: &str) -> u64 {
        let id = self.data.new_id();
        self.data.extra.doc_folders.push(DocFolder {
            id,
            name: name.trim().to_string(),
            by: self.data.me,
            created: now_ts(),
            rank: None,
        });
        self.dirty = true;
        id
    }

    pub(crate) fn rename_doc_folder(&mut self, id: u64, name: &str) {
        if let Some(f) = self.data.extra.doc_folders.iter_mut().find(|f| f.id == id) {
            if f.name != name {
                f.name = name.to_string();
                self.dirty = true;
            }
        }
    }

    /// Deletes folder `id` into Trash. Its docs stay where they are, in no
    /// folder, and are back in it when it is restored.
    pub(crate) fn delete_doc_folder(&mut self, id: u64) {
        let Some(i) = self.data.extra.doc_folders.iter().position(|f| f.id == id) else {
            return;
        };
        let f = self.data.extra.doc_folders.remove(i);
        if let Ok(payload) = serde_json::to_string(&f) {
            let tid = self.data.new_id();
            self.data.extra.trash.push(TrashItem {
                id: tid,
                kind: "Doc folder".into(),
                title: shown_name(&f.name),
                deleted: now_ts(),
                payload,
            });
        }
        let key = fold_key(id);
        self.data.extra.folded_nav.retain(|k| k != &key);
        if self.hub.doc_folder == Some(id) {
            self.hub.doc_folder = None;
        }
        self.dirty = true;
    }

    /// A folder back from Trash (its docs still say it is theirs).
    pub(crate) fn restore_doc_folder(&mut self, payload: &str) {
        if let Ok(f) = serde_json::from_str::<DocFolder>(payload) {
            if !self.data.extra.doc_folders.iter().any(|x| x.id == f.id) {
                self.data.extra.doc_folders.push(f);
            }
        }
    }

    /// Files top level doc `doc` in `folder`, or takes it out of its folder
    /// (none). A sub page goes with its page and is left as it is.
    pub(crate) fn file_doc(&mut self, doc: u64, folder: Option<u64>) {
        let Some(d) = self
            .data
            .docs
            .iter_mut()
            .find(|d| d.id == doc && d.parent.is_none())
        else {
            return;
        };
        if d.folder_id() == folder {
            return;
        }
        // out of a folder is written as 0 (see `Doc::folder`)
        d.folder = Some(folder.unwrap_or(0));
        self.dirty = true;
    }

    /// A doc let go over a folder (or out of one): filed there when I may
    /// change it.
    fn drop_doc(&mut self, doc: u64, folder: Option<u64>) {
        if self.doc_level(doc) < Level::Edit {
            self.toast(tr("You can only view this doc"));
            return;
        }
        self.file_doc(doc, folder);
    }

    /// A doc let go just above (or `below`) doc `target`'s row in folder
    /// `folder` (none: the docs in no folder): filed there and put in that
    /// place. The others in the folder are held where they are, so a later
    /// change to one of them doesn't move it to the top.
    fn place_doc(&mut self, doc: u64, folder: Option<u64>, target: u64, below: bool) {
        if doc == target {
            return;
        }
        if self.doc_level(doc) < Level::Edit {
            self.toast(tr("You can only view this doc"));
            return;
        }
        self.file_doc(doc, folder);
        // the folder's docs as the sidebar lists them, the dragged one out
        let mut group: Vec<(u64, f64)> = self
            .data
            .docs
            .iter()
            .filter(|d| {
                d.parent.is_none()
                    && d.id != doc
                    && self.doc_shown(d)
                    && self.doc_folder_of(d) == folder
            })
            .map(|d| (d.id, d.side_key()))
            .collect();
        group.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
        let Some(i) = group.iter().position(|g| g.0 == target) else {
            return;
        };
        let (above, under) = if below {
            (Some(group[i].1), group.get(i + 1).map(|g| g.1))
        } else {
            (i.checked_sub(1).map(|j| group[j].1), Some(group[i].1))
        };
        let rank = match (above, under) {
            (Some(a), Some(b)) => (a + b) / 2.0,
            (Some(a), None) => a + 1.0,
            (None, Some(b)) => b - 1.0,
            (None, None) => 0.0,
        };
        let hold: Vec<u64> = group
            .iter()
            .map(|g| g.0)
            .filter(|id| self.doc_level(*id) >= Level::Edit)
            .collect();
        for d in self.data.docs.iter_mut() {
            if d.id == doc {
                d.rank = Some(rank);
            } else if d.rank.is_none() && hold.contains(&d.id) {
                d.rank = Some(d.side_key());
            }
        }
        self.dirty = true;
    }

    /// A new doc in folder `folder`, open with its title ready to type.
    pub(crate) fn new_doc_in_folder(&mut self, folder: u64) {
        self.new_doc(self.current_space());
        if let Some(id) = self.doc_open {
            self.file_doc(id, Some(folder));
        }
    }

    fn doc_folder_folded(&self, id: u64) -> bool {
        let key = fold_key(id);
        self.data.extra.folded_nav.iter().any(|k| *k == key)
    }

    fn fold_doc_folder(&mut self, id: u64, folded: bool) {
        let key = fold_key(id);
        let f = &mut self.data.extra.folded_nav;
        f.retain(|k| *k != key);
        if folded {
            f.push(key);
        }
        self.dirty = true;
    }

    /// The heading over the Docs sidebar's list, its + a menu that makes a
    /// doc or a folder (`add`: the +'s name and tip). A doc let go over the
    /// heading comes out of its folder.
    pub(super) fn docs_side_heading(
        &mut self,
        ui: &mut Ui,
        t: &Theme,
        heading: &str,
        add: Option<(&str, &str)>,
    ) {
        let (rect, plus) = side::side_heading_ex(ui, t, heading, add);
        if let Some(plus) = plus {
            click_menu(&plus, |ui| {
                ui.set_min_width(180.0);
                ui.label(RichText::new(tr("Create")).small().color(t.text3));
                if menu_row_named(ui, t, "Doc", tr("Doc"), false, |p, c| {
                    line_icon(p, Icon::Docs, c, t.text2);
                })
                .clicked()
                {
                    self.new_doc(self.current_space());
                    close_any(ui);
                }
                if menu_row_named(ui, t, "Folder", tr("Folder"), false, |p, c| {
                    line_icon(p, Icon::Folder, c, t.text2);
                })
                .clicked()
                {
                    self.modal = Some(Modal::NewDocFolder {
                        name: String::new(),
                        doc: None,
                    });
                    close_any(ui);
                }
            });
        }
        if let Some(doc) = self.doc_drop(ui, t, rect) {
            self.drop_doc(doc, None);
        }
    }

    /// The Docs sidebar's list: the folders by name, each with its docs,
    /// then the docs in no folder, last edited first; then the Popular
    /// Wikis. A search shows the folders whose name has it with all their
    /// docs, and in the others (folded or not) the docs whose title has it.
    pub(super) fn docs_side_list(&mut self, ui: &mut Ui, t: &Theme, q: &str) {
        let mut docs: Vec<&Doc> = self
            .data
            .docs
            .iter()
            .filter(|d| d.parent.is_none() && self.doc_shown(d))
            .collect();
        docs.sort_by(|a, b| a.side_key().total_cmp(&b.side_key()).then(a.id.cmp(&b.id)));
        let unseen = self.unseen_doc_roots();
        let mut filed: std::collections::HashMap<u64, Vec<SideDoc>> = Default::default();
        let mut loose = vec![];
        for d in docs {
            let row = SideDoc {
                id: d.id,
                title: if d.title.is_empty() {
                    tr("Untitled").to_string()
                } else {
                    d.title.clone()
                },
                wiki: d.is_wiki(),
                hit: q.is_empty() || d.title.to_lowercase().contains(q),
                unseen: unseen.contains(&d.id),
            };
            match self.doc_folder_of(d) {
                Some(f) => filed.entry(f).or_default().push(row),
                None => loose.push(row),
            }
        }
        let mut any = false;
        for (fid, name) in self.doc_folders_in_order() {
            let all = filed.remove(&fid).unwrap_or_default();
            let count = all.len();
            let name_hit = q.is_empty() || name.to_lowercase().contains(q);
            let shown: Vec<SideDoc> = if name_hit {
                all
            } else {
                all.into_iter().filter(|d| d.hit).collect()
            };
            if !name_hit && shown.is_empty() {
                continue;
            }
            any = true;
            let open = !q.is_empty() || !self.doc_folder_folded(fid);
            // folded, it carries the dot of the docs in it
            let dot = !open && shown.iter().any(|d| d.unseen);
            self.doc_folder_row(ui, t, fid, &name, count, open, dot);
            if open {
                for d in &shown {
                    self.side_doc_row(ui, t, d, Some(fid), 18.0);
                }
                if count == 0 {
                    // how an empty folder gets its docs; a doc let go
                    // over the line goes in, as onto the folder
                    let w = ui.available_width();
                    let (r, _) = ui.allocate_exact_size(vec2(w, 24.0), Sense::hover());
                    let font = FontId::proportional(12.5);
                    // lined up with the icons of the docs in a folder
                    let left = r.left() + 16.0 + 18.0 - 7.0;
                    let hint = fit_text(
                        ui.painter(),
                        tr("Drag docs here"),
                        &font,
                        (r.right() - 8.0 - left).max(10.0),
                    );
                    ui.painter().text(
                        pos2(left, r.center().y),
                        Align2::LEFT_CENTER,
                        hint,
                        font,
                        t.text3,
                    );
                    if let Some(doc) = self.doc_drop(ui, t, r) {
                        self.drop_doc(doc, Some(fid));
                    }
                }
            }
        }
        loose.retain(|d| d.hit);
        if !any && loose.is_empty() {
            side_empty(
                ui,
                t,
                if q.is_empty() {
                    tr("No docs yet")
                } else {
                    tr("No doc has that name")
                },
            );
        }
        for d in &loose {
            self.side_doc_row(ui, t, d, None, 0.0);
        }
        self.doc_drag_ghost(ui, t);
        ui.add_space(10.0);
        side_heading(ui, t, tr("Popular Wikis"), None);
        let wikis = self.popular_wikis(now_ts());
        if wikis.is_empty() {
            side_empty(ui, t, tr("Most viewed and active Wikis appear here"));
        }
        for (wid, title, views) in wikis.into_iter().take(5) {
            let sel = self.doc_open == Some(wid);
            let (r, resp) = side_row(ui, t, &format!("Popular Wiki {}", title), sel, 30.0);
            line_icon(
                ui.painter(),
                Icon::Notebook,
                r.left_center() + vec2(16.0, 0.0),
                t.text2,
            );
            side_row_text(ui, t, r, &title, sel, r.right() - 40.0);
            ui.painter().text(
                r.right_center() - vec2(10.0, 0.0),
                Align2::RIGHT_CENTER,
                views.to_string(),
                FontId::proportional(12.0),
                t.text3,
            );
            let resp = resp.on_hover_text(trf!("{} views in the last 30 days", views));
            if resp.clicked() {
                self.doc_open = Some(wid);
            }
        }
    }

    /// A folder's row: its icon (the fold arrow under the pointer), name and
    /// how many docs it holds (and `dot`: a doc in it changed since I last
    /// saw it), or "..." and "+" under the pointer.
    #[allow(clippy::too_many_arguments)]
    fn doc_folder_row(
        &mut self,
        ui: &mut Ui,
        t: &Theme,
        fid: u64,
        name: &str,
        count: usize,
        open: bool,
        dot: bool,
    ) {
        let sel = self.doc_open.is_none() && self.hub.doc_folder == Some(fid);
        let (r, resp) = side_row(ui, t, &format!("Doc folder {}", name), sel, 30.0);
        let icon = Rect::from_center_size(r.left_center() + vec2(16.0, 0.0), vec2(20.0, 20.0));
        let ir = ui.interact(icon, ui.id().with(("doc_folder_fold", fid)), Sense::click());
        name_it(
            &ir,
            &format!("{} folder {}", if open { "Fold" } else { "Unfold" }, name),
        );
        if ir.hovered() {
            ui.painter().rect_filled(icon, 5.0, t.sidebar);
            paint_triangle(ui.painter(), icon.center(), open, t.text2);
        } else {
            line_icon(ui.painter(), Icon::Folder, icon.center(), t.text2);
        }
        let dots = Rect::from_center_size(r.right_center() - vec2(36.0, 0.0), vec2(20.0, 20.0));
        let plus = Rect::from_center_size(r.right_center() - vec2(14.0, 0.0), vec2(20.0, 20.0));
        let dr = ui.interact(dots, ui.id().with(("doc_folder_dots", fid)), Sense::click());
        let pr = ui.interact(plus, ui.id().with(("doc_folder_plus", fid)), Sense::click());
        name_it(&dr, &format!("Folder options {}", name));
        name_it(&pr, &format!("Add a doc to {}", name));
        let pr = pr.on_hover_text(tr("New Doc"));
        let hot = resp.hovered() || ir.hovered() || dr.hovered() || pr.hovered();
        // the dot comes off under the pointer, for the buttons
        let dot_r = if dot && !hot {
            unseen_dot(ui, t, r, &format!("Folder {} has unseen changes", name))
        } else {
            r.right()
        };
        let right = if hot {
            for (rr, hov, is_plus) in [(dots, dr.hovered(), false), (plus, pr.hovered(), true)] {
                ui.painter()
                    .rect_filled(rr, 5.0, if hov { t.border } else { t.hover });
                if is_plus {
                    crate::app::icons::paint_plus(ui.painter(), rr.center(), 14.0, t.text2);
                } else {
                    ui.painter().text(
                        rr.center(),
                        Align2::CENTER_CENTER,
                        "\u{22EF}",
                        FontId::proportional(14.0),
                        t.text2,
                    );
                }
            }
            dots.left() - 4.0
        } else if count > 0 {
            let g = ui.painter().text(
                pos2(dot_r - 10.0, r.center().y),
                Align2::RIGHT_CENTER,
                count.to_string(),
                FontId::proportional(12.0),
                t.text3,
            );
            g.left() - 6.0
        } else {
            dot_r - 8.0
        };
        side_row_text(ui, t, r, name, sel, right);
        let on_button = resp
            .interact_pointer_pos()
            .is_some_and(|p| dots.contains(p) || plus.contains(p) || icon.contains(p));
        if ir.clicked() {
            self.fold_doc_folder(fid, open);
        } else if pr.clicked() {
            self.new_doc_in_folder(fid);
        } else if resp.clicked() && !on_button {
            self.hub.doc_folder = Some(fid);
            self.doc_open = None;
            if self.doc_folder_folded(fid) {
                self.fold_doc_folder(fid, false);
            }
        }
        click_menu(&dr, |ui| self.doc_folder_menu(ui, fid));
        resp.context_menu(|ui| self.doc_folder_menu(ui, fid));
        if let Some(doc) = self.doc_drop(ui, t, r) {
            self.drop_doc(doc, Some(fid));
        }
        // dragged above or below another folder, it goes there
        let resp = resp.interact(Sense::click_and_drag());
        if resp.drag_started() && !on_button {
            egui::DragAndDrop::set_payload(ui.ctx(), FolderDrag(fid));
        }
        if let Some((f, below)) = drop_line::<FolderDrag>(ui, t, r, |d| d.0, fid) {
            self.place_doc_folder(f, fid, below);
        }
    }

    /// A doc's row, `indent` further in inside a folder; it can be dragged
    /// onto a folder, and a doc let go over it joins its folder (`folder`)
    /// just above or below it.
    fn side_doc_row(
        &mut self,
        ui: &mut Ui,
        t: &Theme,
        d: &SideDoc,
        folder: Option<u64>,
        indent: f32,
    ) {
        let sel = self.doc_open == Some(d.id);
        let (r, resp) = side_row(ui, t, &format!("Open doc {}", d.title), sel, 30.0);
        line_icon(
            ui.painter(),
            if d.wiki { Icon::Notebook } else { Icon::Docs },
            r.left_center() + vec2(16.0 + indent, 0.0),
            t.text2,
        );
        // changed since I last saw it: bold, bright, and a dot at the end
        let font = if d.unseen {
            crate::app::bold_font(ui.ctx(), 14.0)
        } else {
            FontId::proportional(14.0)
        };
        let right = if d.unseen {
            unseen_dot(ui, t, r, &format!("Doc {} has unseen changes", d.title))
        } else {
            r.right()
        };
        let left = r.left() + 34.0 + indent;
        let shown = fit_text(
            ui.painter(),
            &d.title,
            &font,
            (right - 8.0 - left).max(10.0),
        );
        ui.painter().text(
            pos2(left, r.center().y),
            Align2::LEFT_CENTER,
            shown,
            font,
            if sel || d.unseen { t.text } else { t.text2 },
        );
        if resp.clicked() {
            self.doc_open = Some(d.id);
        }
        let id = d.id;
        resp.context_menu(|ui| self.doc_menu(ui, id, true));
        let resp = resp.interact(Sense::click_and_drag());
        if resp.drag_started() {
            egui::DragAndDrop::set_payload(ui.ctx(), DocDrag(id));
        }
        if let Some((doc, below)) = drop_line::<DocDrag>(ui, t, r, |d| d.0, id) {
            self.place_doc(doc, folder, id, below);
        }
    }

    /// While a doc is dragged over `rect`: rings it and, when the mouse is
    /// let go there, hands back the doc.
    fn doc_drop(&self, ui: &Ui, t: &Theme, rect: Rect) -> Option<u64> {
        if !egui::DragAndDrop::has_payload_of_type::<DocDrag>(ui.ctx())
            || !ui.rect_contains_pointer(rect)
        {
            return None;
        }
        ui.painter().rect_stroke(
            rect,
            7.0,
            Stroke::new(1.5_f32, t.accent_text),
            egui::StrokeKind::Inside,
        );
        if !ui.input(|i| i.pointer.any_released()) {
            return None;
        }
        egui::DragAndDrop::take_payload::<DocDrag>(ui.ctx()).map(|d| d.0)
    }

    /// The dragged doc's (or folder's) name by the pointer, over everything.
    fn doc_drag_ghost(&self, ui: &Ui, t: &Theme) {
        let doc = egui::DragAndDrop::payload::<DocDrag>(ui.ctx()).and_then(|d| {
            let doc = self.data.docs.iter().find(|x| x.id == d.0)?;
            Some(if doc.title.is_empty() {
                tr("Untitled").to_string()
            } else {
                doc.title.clone()
            })
        });
        let folder = egui::DragAndDrop::payload::<FolderDrag>(ui.ctx())
            .and_then(|f| self.doc_folder_name(f.0));
        let (icon, title) = match (doc, folder) {
            (Some(t), _) => (Icon::Docs, t),
            (None, Some(n)) => (Icon::Folder, n),
            (None, None) => return,
        };
        let Some(at) = ui.ctx().pointer_interact_pos() else {
            return;
        };
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        let p = ui.ctx().layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            egui::Id::new("doc_drag_ghost"),
        ));
        let font = FontId::proportional(13.0);
        let text = fit_text(&p, &title, &font, 200.0);
        let g = p.layout_no_wrap(text, font, t.text);
        let r = Rect::from_min_size(at + vec2(12.0, 6.0), vec2(g.size().x + 40.0, 28.0));
        p.rect_filled(r, 7.0, t.card);
        p.rect_stroke(
            r,
            7.0,
            Stroke::new(1.0_f32, t.border),
            egui::StrokeKind::Inside,
        );
        line_icon(&p, icon, r.left_center() + vec2(15.0, 0.0), t.text2);
        p.galley(
            pos2(r.left() + 28.0, r.center().y - g.size().y / 2.0),
            g,
            t.text,
        );
    }

    /// A folder's menu (its "..." and a right click): its name to change,
    /// a new doc in it, and Delete.
    fn doc_folder_menu(&mut self, ui: &mut Ui, fid: u64) {
        let Some(f) = self.data.extra.doc_folders.iter().find(|f| f.id == fid) else {
            return;
        };
        let mut name = f.name.clone();
        let t = self.t();
        ui.set_min_width(210.0);
        let r = ui.add(
            field(&mut name)
                .hint_text(tr("Folder name"))
                .desired_width(190.0),
        );
        name_field(&r, "Rename folder");
        if r.changed() {
            self.rename_doc_folder(fid, &name);
        }
        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            close_any(ui);
        }
        ui.separator();
        tighten(ui);
        let nr = menu_item(ui, &t, Icon::Docs, tr("New Doc"));
        name_it(&nr, "New doc in folder");
        if nr.clicked() {
            self.new_doc_in_folder(fid);
            close_any(ui);
        }
        ui.separator();
        let dr = menu_item_danger(ui, &t, Icon::Trash, tr("Delete folder"));
        name_it(&dr, "Delete folder");
        if dr.clicked() {
            self.modal = Some(Modal::ConfirmRemove {
                kind: "doc_folder",
                id: fid,
                name: shown_name(&name),
            });
            close_any(ui);
        }
    }

    /// The doc menu's Move to folder: no folder, each folder, and a new one
    /// to put it in. Top level docs only (a sub page goes with its page).
    pub(crate) fn doc_folder_sub(&mut self, ui: &mut Ui, d: &Doc) {
        let t = self.t();
        let now = self.doc_folder_of(d);
        let id = d.id;
        menu_sub(ui, &t, Icon::Folder, tr("Move to folder"), |ui| {
            if menu_pick(ui, &t, Some(Icon::Docs), tr("No folder"), now.is_none(), "").clicked() {
                self.file_doc(id, None);
                close_any(ui);
            }
            for (fid, name) in self.doc_folders_in_order() {
                let pr = menu_pick(ui, &t, Some(Icon::Folder), &name, now == Some(fid), "");
                name_it(&pr, &format!("Into folder {}", name));
                if pr.clicked() {
                    self.file_doc(id, Some(fid));
                    close_any(ui);
                }
            }
            ui.separator();
            let nr = menu_item(ui, &t, Icon::Plus, tr("New folder"));
            name_it(&nr, "Into a new folder");
            if nr.clicked() {
                self.modal = Some(Modal::NewDocFolder {
                    name: String::new(),
                    doc: Some(id),
                });
                close_any(ui);
            }
        });
    }

    /// The New folder dialog (`doc`: a doc to put in it). True closes it.
    pub(crate) fn new_doc_folder_body(
        &mut self,
        ui: &mut Ui,
        t: &Theme,
        name: &mut String,
        doc: Option<u64>,
    ) -> bool {
        field_label(ui, t, tr("Folder name"));
        let r = ui.add(
            field(name)
                .hint_text(tr("For example: Meeting notes"))
                .desired_width(f32::INFINITY),
        );
        name_field(&r, "Folder name entry");
        focus_once(ui, &r);
        ui.add_space(4.0);
        ui.label(
            RichText::new(tr("Everyone in the workspace sees the folder."))
                .small()
                .color(t.text2),
        );
        let named = !name.trim().is_empty();
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let (create, cancel) = dialog_footer(ui, t, tr("Create folder"), named);
        if (create || enter) && named {
            let fid = self.new_doc_folder(name);
            if let Some(d) = doc {
                self.file_doc(d, Some(fid));
            }
            return true;
        }
        cancel
    }
}

/// The dot at the right end of a sidebar row `r` for a doc (or a folded
/// folder of docs) changed since I last saw it, named `name` for screen
/// readers and tests. Returns where it starts, for what goes left of it.
pub(crate) fn unseen_dot(ui: &Ui, t: &Theme, r: Rect, name: &str) -> f32 {
    let c = pos2(r.right() - 14.0, r.center().y);
    ui.painter().circle_filled(c, 4.0, t.accent_text);
    let dr = Rect::from_center_size(c, vec2(8.0, 8.0));
    let resp = ui.interact(dr, ui.id().with(("unseen_dot", name)), Sense::hover());
    let l = name.to_string();
    resp.widget_info(move || egui::WidgetInfo::labeled(egui::WidgetType::Label, true, l.clone()));
    dr.left() - 2.0
}
