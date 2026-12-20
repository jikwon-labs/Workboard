// The Doc editor body: a pages panel (pages and sub pages), a formatting
// bar, "/" commands and a rendered view. Doc text is kept as Markdown so
// Export and the shared-folder copy stay plain text.

use super::doc_find::Drawn;
use super::icons::icon_button_ex;
use super::parity::close_any;
use super::*;

/// "/" commands and formatting choices: (label, line prefix, wrap).
const BLOCKS: [(&str, &str, &str); 13] = [
    ("Heading 1", "# ", ""),
    ("Heading 2", "## ", ""),
    ("Heading 3", "### ", ""),
    ("Bulleted list", "- ", ""),
    ("Numbered list", "1. ", ""),
    ("Checklist", "- [ ] ", ""),
    ("Quote", "> ", ""),
    ("Code block", "```\n", "\n```"),
    ("Divider", "---\n", ""),
    ("Bold", "", "**"),
    ("Italic", "", "*"),
    ("Strikethrough", "", "~~"),
    ("Inline code", "", "`"),
];

/// What the "/" menu offers, filtered by the word typed after the "/".
const SLASH: [&str; 11] = [
    "Heading 1",
    "Heading 2",
    "Heading 3",
    "Bulleted list",
    "Numbered list",
    "Checklist",
    "Quote",
    "Code block",
    "Divider",
    "Table",
    "Sub page",
];

/// A row of the "/" menu: a small tile showing the kind of block (its
/// level for a heading, a line icon for the others) and the block's name,
/// lit when the pointer is over it or the arrow keys picked it.
fn slash_row(ui: &mut Ui, t: &Theme, label: &str, picked: bool) -> egui::Response {
    use super::icons::line_icon;
    let w = ui.available_width().max(190.0);
    let (r, resp) = ui.allocate_exact_size(vec2(w, 30.0), Sense::click());
    name_it(&resp, tr(label));
    let p = ui.painter();
    if picked || resp.hovered() {
        p.rect_filled(r, 6.0, t.hover);
    }
    let c = r.left_center() + vec2(17.0, 0.0);
    let tile = Rect::from_center_size(c, vec2(22.0, 22.0));
    p.rect_filled(tile, 5.0, t.bg);
    p.rect_stroke(
        tile,
        5.0,
        Stroke::new(1.0_f32, t.border),
        egui::StrokeKind::Inside,
    );
    let glyph = |s: &str| {
        p.text(
            c,
            Align2::CENTER_CENTER,
            s,
            FontId::proportional(10.5),
            t.text2,
        );
    };
    let s = Stroke::new(1.3_f32, t.text2);
    match label {
        "Heading 1" => glyph("H1"),
        "Heading 2" => glyph("H2"),
        "Heading 3" => glyph("H3"),
        "Numbered list" => glyph("1."),
        "Code block" => glyph("</>"),
        "Quote" => {
            // a bar at the left of two lines of text
            p.line_segment([c + vec2(-5.0, -5.0), c + vec2(-5.0, 5.0)], s);
            p.line_segment([c + vec2(-1.5, -2.5), c + vec2(5.0, -2.5)], s);
            p.line_segment([c + vec2(-1.5, 2.5), c + vec2(3.5, 2.5)], s);
        }
        "Divider" => {
            p.line_segment([c + vec2(-6.0, 0.0), c + vec2(6.0, 0.0)], s);
        }
        "Bulleted list" => {
            for y in [-3.5, 0.0, 3.5] {
                p.circle_filled(c + vec2(-4.5, y), 1.1, t.text2);
                p.line_segment([c + vec2(-1.5, y), c + vec2(5.5, y)], s);
            }
        }
        "Checklist" => line_icon(p, Icon::ChecklistSmall, c, t.text2),
        "Table" => super::icons::line_icon_scaled(p, Icon::Table, c, t.text2, 0.75),
        _ => super::icons::line_icon_scaled(p, Icon::Docs, c, t.text2, 0.75),
    }
    p.text(
        r.left_center() + vec2(36.0, 0.0),
        Align2::LEFT_CENTER,
        tr(label),
        FontId::proportional(14.0),
        t.text,
    );
    resp
}

/// Byte offset of the `ci`-th character.
fn byte_at(s: &str, ci: usize) -> usize {
    s.char_indices().nth(ci).map(|(b, _)| b).unwrap_or(s.len())
}

/// Applies a block or wrap at the cursor (character index); returns the new cursor.
pub(super) fn apply_block(body: &mut String, cursor: usize, sel_end: usize, label: &str) -> usize {
    let Some((_, prefix, wrap)) = BLOCKS.iter().find(|b| b.0 == label) else {
        return cursor;
    };
    let (a, b) = (cursor.min(sel_end), cursor.max(sel_end));
    if prefix.is_empty() {
        // wrap the selection (or insert a pair) with ** or *
        let ba = byte_at(body, a);
        let bb = byte_at(body, b);
        body.insert_str(bb, wrap);
        body.insert_str(ba, wrap);
        return b + wrap.chars().count() * if a == b { 1 } else { 2 };
    }
    let ba = byte_at(body, a);
    let line_start = body[..ba].rfind('\n').map(|i| i + 1).unwrap_or(0);
    // replace an existing block prefix on this line
    let line = &body[line_start..];
    let mut strip = 0;
    for (_, p, _) in BLOCKS.iter() {
        if !p.is_empty() && !p.ends_with('\n') && line.starts_with(p) && p.len() > strip {
            strip = p.len();
        }
    }
    body.replace_range(line_start..line_start + strip, "");
    body.insert_str(line_start, prefix);
    // block prefixes are ASCII, so bytes and characters agree
    let c = (a + prefix.chars().count()).saturating_sub(strip);
    if !wrap.is_empty() {
        let at = byte_at(body, c);
        body.insert_str(at, wrap);
    }
    c
}

impl App {
    /// The top page of the Doc a page belongs to.
    pub(super) fn doc_root(&self, id: u64) -> u64 {
        let mut cur = id;
        for _ in 0..32 {
            match self
                .data
                .docs
                .iter()
                .find(|d| d.id == cur)
                .and_then(|d| d.parent)
            {
                Some(p) if self.data.docs.iter().any(|d| d.id == p) => cur = p,
                _ => break,
            }
        }
        cur
    }

    pub(super) fn add_page(&mut self, parent: u64) -> u64 {
        let id = self.data.new_id();
        let now = now_ts();
        let (space, private) = self
            .data
            .docs
            .iter()
            .find(|d| d.id == parent)
            .map(|d| (d.space, d.private))
            .unwrap_or((None, false));
        let n = self
            .data
            .docs
            .iter()
            .filter(|d| d.parent == Some(parent))
            .count()
            + 1;
        self.data.docs.push(Doc {
            id,
            space,
            owner: self.data.me,
            private,
            archived: false,
            meeting_note: false,
            wiki: None,
            views: vec![],
            versions: vec![],
            ai: String::new(),
            comments: vec![],
            reactions: vec![],
            folder: None,
            rank: None,
            parent: Some(parent),
            title: trf!("Page {}", n),
            body: String::new(),
            created: now,
            updated: now,
            tags: vec![],
        });
        self.doc_open = Some(id);
        self.doc_title_select = Some(id);
        // a new page is for writing: open it in Edit, not the last page's View
        self.doc_preview = false;
        self.dirty = true;
        id
    }

    /// The pages under `parent`, each with its sub pages; `can_edit`: with
    /// the + that adds a sub page.
    fn page_rows(&mut self, ui: &mut Ui, parent: u64, depth: usize, can_edit: bool) {
        let t = self.t();
        let kids: Vec<(u64, String, bool)> = self
            .data
            .docs
            .iter()
            .filter(|d| d.parent == Some(parent))
            .map(|d| (d.id, d.title.clone(), self.doc_unseen(d)))
            .collect();
        for (id, title, unseen) in kids {
            let sel = self.doc_open == Some(id);
            let w = ui.available_width();
            let (r, resp) = ui.allocate_exact_size(vec2(w, 28.0), Sense::click());
            name_it(&resp, &format!("Page {}", title));
            if sel {
                ui.painter().rect_filled(r, 6.0, t.selected_bg);
            } else if resp.hovered() {
                ui.painter().rect_filled(r, 6.0, t.hover);
            }
            let x = r.left() + 10.0 + depth as f32 * 14.0;
            // changed since I last saw it: bold, with a dot where the +
            // shows under the pointer
            if unseen && !ui.rect_contains_pointer(r) {
                super::hubs::doc_folders::unseen_dot(
                    ui,
                    &t,
                    r.translate(vec2(2.0, 0.0)),
                    &format!("Page {} has unseen changes", title),
                );
            }
            // a long name ends in "…" before the + on the right
            let g = elided(
                ui.painter(),
                if title.is_empty() {
                    tr("Untitled")
                } else {
                    &title
                },
                if unseen {
                    crate::app::bold_font(ui.ctx(), 13.0)
                } else {
                    FontId::proportional(13.0)
                },
                if sel { t.selected_text } else { t.text },
                (r.right() - 24.0 - x).max(0.0),
            );
            ui.painter()
                .galley(pos2(x, r.center().y - g.size().y / 2.0), g, t.text);
            let plus = Rect::from_center_size(r.right_center() - vec2(12.0, 0.0), vec2(18.0, 18.0));
            let add = can_edit.then(|| {
                let pr = ui.interact(plus, ui.id().with(("subpage", id)), Sense::click());
                name_it(&pr, &format!("Add sub page to {}", title));
                if resp.hovered() || pr.hovered() {
                    crate::app::icons::paint_plus(ui.painter(), plus.center(), 14.0, t.text2);
                }
                pr.on_hover_text(tr("Add sub page")).clicked()
            });
            if add == Some(true) {
                self.add_page(id);
            } else if resp.clicked() {
                self.doc_open = Some(id);
            }
            resp.context_menu(|ui| self.page_menu(ui, id));
            if !self.data.docs.iter().any(|d| d.id == id) {
                // deleted from its menu just now
                return;
            }
            self.page_rows(ui, id, depth + 1, can_edit);
        }
    }

    /// Pages panel, formatting bar and the editable / rendered body.
    pub(super) fn doc_body(&mut self, ui: &mut Ui, idx: usize) {
        let t = self.t();
        let id = self.data.docs[idx].id;
        let root = self.doc_root(id);
        let full = ui.available_rect_before_wrap();
        // a compact window: the page alone (its sub pages are linked in it)
        let compact = self.tier == super::shell::Tier::Compact;
        let pages_w = if compact { 0.0 } else { 220.0 };
        let pages = Rect::from_min_max(full.min, pos2(full.left() + pages_w, full.bottom()));
        let main = Rect::from_min_max(pos2(full.left() + pages_w, full.top()), full.max);
        if !compact {
            ui.painter().rect_filled(pages, 0.0, t.sidebar);
            ui.painter().vline(
                pages.right(),
                pages.y_range(),
                Stroke::new(1.0_f32, t.border),
            );
            self.doc_pages_panel(ui, pages, root);
        }
        // the open page may have been deleted from a menu above
        if !self
            .doc_open
            .is_some_and(|d| self.data.docs.iter().any(|x| x.id == d))
        {
            return;
        }
        // the page may have changed above
        let Some(idx) = self
            .doc_open
            .and_then(|d| self.data.docs.iter().position(|x| x.id == d))
            .or(Some(idx))
        else {
            return;
        };
        let mut mui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(main)
                .layout(Layout::top_down(Align::Min)),
        );
        let ui = &mut mui;
        // a doc opens to read, and Edit is a click away: clicking into a
        // meeting's notes put the cursor in them. An empty page opens ready
        // to write, and the doc's other pages keep the mode it is in
        let root = self.doc_root(self.data.docs[idx].id);
        if self.doc_mode_for != Some(root) {
            self.doc_mode_for = Some(root);
            self.doc_preview = !self.data.docs[idx].body.is_empty();
        }
        // in a space shared with me to view or comment, the page only reads
        let level = self.doc_level(self.data.docs[idx].id);
        if level < crate::sync::Level::Edit {
            self.doc_preview = true;
        }
        // formatting bar
        let body_id = egui::Id::new(("doc_body", self.data.docs[idx].id));
        let mut pick = self.doc_format_bar(ui, idx, level, body_id);
        // Cmd+F: the find bar, under it
        let find_h = self.doc_find_bar(ui, idx);
        let r = ui.available_rect_before_wrap();
        ui.painter()
            .hline(r.x_range(), r.top(), Stroke::new(1.0_f32, t.border));
        let focused = ui.memory(|m| m.has_focus(body_id));
        let mut slash_enter = false;
        if focused && !self.doc_preview {
            slash_enter = self.doc_keys(ui, idx, body_id, &mut pick);
        }
        if let Some(label) = pick {
            self.doc_apply_format(ui, idx, body_id, label);
        }
        let page = PageBody {
            idx,
            id: body_id,
            focused,
            slash_enter,
        };
        // a heading picked in "On this page": scroll to its line
        let jump_id = egui::Id::new(("doc_jump", self.data.docs[idx].id));
        let jump: Option<usize> = ui.data_mut(|m| m.remove_temp(jump_id));
        let here = wb_net::HerePage {
            kind: wb_net::HERE_DOC.into(),
            id: self.data.docs[idx].id,
        };
        egui::ScrollArea::vertical()
            .id_salt(("doc_scroll", self.data.docs[idx].id))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // a scroll area draws a little past its edges: the text
                // scrolled up showed over the line above the page
                let mut inside = ui.clip_rect();
                inside.min.y = inside.min.y.max(r.top() + 1.0);
                ui.set_clip_rect(inside);
                // pointers go by the page's top left corner, wherever it
                // is scrolled to (live.rs)
                let origin = ui.max_rect().min;
                let clip = ui.clip_rect();
                self.live_follow_scroll(ui, &here, origin, 1.0);
                self.live_mark(
                    ui,
                    here,
                    clip,
                    origin,
                    1.0,
                    clip.right_bottom() - vec2(16.0, 52.0),
                );
                // a compact window: the page has nearly all the width
                let side = if self.tier == super::shell::Tier::Compact {
                    16
                } else {
                    60
                };
                egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(side, 24))
                    .show(ui, |ui| self.doc_page(ui, page, jump));
            });
        // the comment being written or read, at the page's top right
        if let Some(idx) = self
            .doc_open
            .and_then(|d| self.data.docs.iter().position(|x| x.id == d))
        {
            // (under the find bar while that is open)
            let mut page = main;
            page.min.y += find_h;
            self.doc_talk_card(ui, page, idx);
        }
    }

    /// The Pages panel down the left: the doc and its pages, and the open
    /// page's headings ("On this page").
    fn doc_pages_panel(&mut self, ui: &mut Ui, pages: Rect, root: u64) {
        let t = self.t();
        let mut pui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(pages.shrink(8.0))
                .layout(Layout::top_down(Align::Min)),
        );
        // shared with me to view or comment: no new pages (the server
        // would take them back), as the pages' menus offer none
        let can_edit = self.doc_level(root) >= crate::sync::Level::Edit;
        pui.horizontal(|ui| {
            ui.label(RichText::new(tr("Pages")).strong());
            if can_edit {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let add = crate::app::icons::sign_button(ui, false, "Add page");
                    if add.clicked() {
                        self.add_page(root);
                    }
                });
            }
        });
        pui.add_space(4.0);
        egui::ScrollArea::vertical()
            .id_salt("doc_pages")
            .auto_shrink([false, false])
            .show(&mut pui, |ui| {
                let title = self
                    .data
                    .docs
                    .iter()
                    .find(|d| d.id == root)
                    .map(|d| d.title.clone())
                    .unwrap_or_default();
                let sel = self.doc_open == Some(root);
                let unseen = self
                    .data
                    .docs
                    .iter()
                    .find(|d| d.id == root)
                    .is_some_and(|d| self.doc_unseen(d));
                let w = ui.available_width();
                let (r, resp) = ui.allocate_exact_size(vec2(w, 28.0), Sense::click());
                let right = if unseen {
                    super::hubs::doc_folders::unseen_dot(
                        ui,
                        &t,
                        r.translate(vec2(2.0, 0.0)),
                        &format!("Page {} has unseen changes", title),
                    ) - r.left()
                } else {
                    r.width() - 8.0
                };
                if sel {
                    ui.painter().rect_filled(r, 6.0, t.selected_bg);
                } else if resp.hovered() {
                    ui.painter().rect_filled(r, 6.0, t.hover);
                }
                let g = elided(
                    ui.painter(),
                    &format!(
                        "\u{1F4C4} {}",
                        if title.is_empty() {
                            tr("Untitled")
                        } else {
                            &title
                        }
                    ),
                    if unseen {
                        crate::app::bold_font(ui.ctx(), 13.0)
                    } else {
                        FontId::proportional(13.0)
                    },
                    if sel { t.selected_text } else { t.text },
                    (right - 10.0).max(0.0),
                );
                ui.painter().galley(
                    pos2(r.left() + 10.0, r.center().y - g.size().y / 2.0),
                    g,
                    t.text,
                );
                name_it(&resp, &format!("Page {}", title));
                if resp.clicked() {
                    self.doc_open = Some(root);
                }
                resp.context_menu(|ui| self.doc_menu(ui, root, false));
                if !self.data.docs.iter().any(|d| d.id == root) {
                    return;
                }
                self.page_rows(ui, root, 1, can_edit);
                ui.add_space(6.0);
                if can_edit
                    && ui
                        .add(ghost(egui::Button::new(
                            RichText::new(tr("+  Add page")).color(t.text2),
                        )))
                        .clicked()
                {
                    self.add_page(root);
                }
                // table of contents: the open page's headings
                let open = self.doc_open.unwrap_or(root);
                let heads: Vec<(u8, String, usize)> = self
                    .data
                    .docs
                    .iter()
                    .find(|d| d.id == open)
                    .map(|d| doc_headings(&d.body))
                    .unwrap_or_default();
                if !heads.is_empty() {
                    ui.add_space(12.0);
                    ui.label(RichText::new(tr("On this page")).small().color(t.text3));
                    for (level, text, line) in heads {
                        // one line each: a long heading ends in "…" at the
                        // panel's edge (it ran over the page) and shows in
                        // full on hover
                        let w = ui.available_width();
                        let (r, resp) = ui.allocate_exact_size(vec2(w, 26.0), Sense::click());
                        if resp.hovered() {
                            ui.painter().rect_filled(r, 6.0, t.hover);
                        }
                        let x = r.left() + 8.0 + (level as f32 - 1.0) * 12.0;
                        let max_w = (r.right() - 6.0 - x).max(0.0);
                        let font = FontId::proportional(12.5);
                        let cut = ui.fonts(|f| {
                            f.layout_no_wrap(text.clone(), font.clone(), t.text2)
                                .size()
                                .x
                        }) > max_w;
                        let g = elided(ui.painter(), &text, font, t.text2, max_w);
                        ui.painter()
                            .galley(pos2(x, r.center().y - g.size().y / 2.0), g, t.text2);
                        name_it(&resp, &format!("Contents {}", text));
                        let resp = if cut { resp.on_hover_text(&text) } else { resp };
                        if resp.clicked() {
                            ui.data_mut(|m| m.insert_temp(egui::Id::new(("doc_jump", open)), line));
                        }
                    }
                }
            });
    }

    /// The bar over the page: Edit / View, the formatting buttons, Link
    /// task, AI and the word count. Returns the formatting button pressed.
    fn doc_format_bar(
        &mut self,
        ui: &mut Ui,
        idx: usize,
        level: crate::sync::Level,
        body_id: egui::Id,
    ) -> Option<&'static str> {
        let t = self.t();
        let mut pick: Option<&'static str> = None;
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(16, 6))
            .show(ui, |ui| {
                // wraps in a narrow window: on one row the buttons ran past
                // the right edge
                ui.horizontal_wrapped(|ui| {
                    // shared with me to view or comment: View only (Edit
                    // let the page be typed in for a frame)
                    let er = ui.add_enabled(
                        level >= crate::sync::Level::Edit,
                        egui::SelectableLabel::new(!self.doc_preview, tr("Edit")),
                    );
                    name_it(&er, "Edit");
                    if er.clicked() {
                        self.doc_preview = false;
                    }
                    let vr = ui.selectable_label(self.doc_preview, tr("View"));
                    name_it(&vr, "View");
                    if vr.clicked() {
                        self.doc_preview = true;
                    }
                    self.level_note(ui, &t, level);
                    self.doc_comments_button(ui, idx);
                    ui.separator();
                    if !self.doc_preview {
                        for (short, label) in [
                            ("H1", "Heading 1"),
                            ("H2", "Heading 2"),
                            ("H3", "Heading 3"),
                            ("B", "Bold"),
                            ("I", "Italic"),
                            ("S", "Strikethrough"),
                            ("`", "Inline code"),
                            ("link", "Link"),
                            ("\u{2022}", "Bulleted list"),
                            ("1.", "Numbered list"),
                            ("task", "Checklist"),
                            ("\u{201C}", "Quote"),
                            ("</>", "Code block"),
                            ("\u{2014}", "Divider"),
                        ] {
                            // link and checklist are line icons; the rest characters
                            let icon = match short {
                                "link" => Some(Icon::Link),
                                "task" => Some(Icon::Task),
                                _ => None,
                            };
                            let txt = match short {
                                "B" => RichText::new(short).strong(),
                                "I" => RichText::new(short).italics(),
                                "S" => RichText::new(short).strikethrough(),
                                _ if icon.is_some() => RichText::new(""),
                                _ => RichText::new(short),
                            };
                            let b =
                                ui.add(ghost(egui::Button::new(txt).min_size(vec2(26.0, 24.0))));
                            if let Some(icon) = icon {
                                super::icons::line_icon(
                                    ui.painter(),
                                    icon,
                                    b.rect.center(),
                                    t.text,
                                );
                                name_it(&b, label);
                            }
                            if b.on_hover_text(tr(label)).clicked() {
                                pick = Some(label);
                            }
                        }
                        ui.separator();
                        let lr = ui.add(ghost(egui::Button::new(tr("Link task"))));
                        let tasks: Vec<(u64, String)> = self
                            .data
                            .tasks
                            .iter()
                            .filter(|t| t.parent.is_none() && !t.archived)
                            .map(|t| (t.id, t.name.clone()))
                            .collect();
                        popup(ui, &lr, ui.id().with("link_task"), 260.0, |ui| {
                            egui::ScrollArea::vertical()
                                .max_height(260.0)
                                .show(ui, |ui| {
                                    tighten(ui);
                                    for (tid, name) in tasks {
                                        if menu_item(ui, &t, Icon::Task, &name).clicked() {
                                            let d = &mut self.data.docs[idx];
                                            let cur: usize = ui
                                                .data(|m| m.get_temp(body_id.with("cursor")))
                                                .unwrap_or(d.body.chars().count());
                                            let at = byte_at(&d.body, cur);
                                            d.body.insert_str(at, &format!("[task:{}]", tid));
                                            d.updated = now_ts();
                                            self.dirty = true;
                                            close_popup(ui);
                                        }
                                    }
                                });
                        });
                        if self.ai_offered() {
                            let ar = icon_button_ex(
                                ui,
                                &t,
                                Icon::Sparkle,
                                tr("AI"),
                                "Doc AI",
                                false,
                                0.0,
                                t.text,
                                super::ai::AI_VIOLET,
                            )
                            .on_hover_text(tr(
                                "Improve, shorten, translate or continue the writing with AI",
                            ));
                            popup(ui, &ar, ui.id().with("doc_ai"), 240.0, |ui| {
                                self.doc_ai_menu(ui, idx, body_id);
                            });
                        }
                    }
                    let d = &self.data.docs[idx];
                    let words_text = trf!(
                        "{} \u{00B7} {} words",
                        self.data
                            .member(d.owner)
                            .map(|m| m.shown().to_string())
                            .unwrap_or_default(),
                        d.body.split_whitespace().count()
                    );
                    let w = ui
                        .painter()
                        .layout_no_wrap(words_text, FontId::proportional(11.0), t.text3)
                        .size()
                        .x;
                    crate::widgets::wrap_unless_room(ui, w + 12.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let d = &self.data.docs[idx];
                        let words = d.body.split_whitespace().count();
                        let author = self
                            .data
                            .member(d.owner)
                            .map(|m| m.shown().to_string())
                            .unwrap_or_default();
                        ui.label(
                            RichText::new(trf!("{} \u{00B7} {} words", author, words))
                                .small()
                                .color(t.text3),
                        );
                    });
                });
            });
        pick
    }

    /// The keys the body takes while it is being typed in: Cmd+B, I and E
    /// format (into `pick`), the arrows and Enter move in the "/" menu, Tab
    /// and Shift+Tab indent. Returns whether Enter was for the "/" menu.
    fn doc_keys(
        &mut self,
        ui: &mut Ui,
        idx: usize,
        body_id: egui::Id,
        pick: &mut Option<&'static str>,
    ) -> bool {
        let arm_id = body_id.with("slash_at");
        let slash_sel_id = body_id.with("slash_sel");
        let mut slash_enter = false;
        let cmd = |k| egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, k);
        let (b, i, e) = ui.input_mut(|inp| {
            (
                inp.consume_shortcut(&cmd(egui::Key::B)),
                inp.consume_shortcut(&cmd(egui::Key::I)),
                inp.consume_shortcut(&cmd(egui::Key::E)),
            )
        });
        if b {
            *pick = Some("Bold");
        } else if i {
            *pick = Some("Italic");
        } else if e {
            *pick = Some("Inline code");
        }
        if ui.data(|m| m.get_temp::<usize>(arm_id)).is_some() {
            // the "/" menu takes the arrow keys and Enter while it is open
            let (up, down, enter) = ui.input_mut(|inp| {
                (
                    inp.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                    inp.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                    inp.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
                )
            });
            let sel: usize = ui.data(|m| m.get_temp(slash_sel_id)).unwrap_or(0);
            let sel = if down {
                sel + 1
            } else if up {
                sel.saturating_sub(1)
            } else {
                sel
            };
            ui.data_mut(|m| m.insert_temp(slash_sel_id, sel));
            slash_enter = enter;
        }
        // Tab and Shift+Tab indent and outdent the line (the field keeps
        // focus on Tab, see lock_focus below)
        let (shift_tab, tab) = ui.input_mut(|inp| {
            (
                inp.consume_key(egui::Modifiers::SHIFT, egui::Key::Tab),
                inp.consume_key(egui::Modifiers::NONE, egui::Key::Tab),
            )
        });
        if tab || shift_tab {
            let d = &mut self.data.docs[idx];
            let n = d.body.chars().count();
            let cur: usize = ui
                .data(|m| m.get_temp(body_id.with("cursor")))
                .unwrap_or(n)
                .min(n);
            let c = indent_line(&mut d.body, cur, tab);
            d.updated = now_ts();
            self.dirty = true;
            set_cursor(ui.ctx(), body_id, c);
        }
        slash_enter
    }

    /// Applies a formatting button (or its shortcut) at the cursor.
    fn doc_apply_format(&mut self, ui: &mut Ui, idx: usize, body_id: egui::Id, label: &str) {
        let d = &mut self.data.docs[idx];
        let n = d.body.chars().count();
        let cur: usize = ui
            .data(|m| m.get_temp(body_id.with("cursor")))
            .unwrap_or(n)
            .min(n);
        let sel_end: usize = ui
            .data(|m| m.get_temp(body_id.with("sel")))
            .unwrap_or(cur)
            .min(n);
        let c = if label == "Link" {
            apply_link(&mut d.body, cur, sel_end)
        } else {
            apply_block(&mut d.body, cur, sel_end, label)
        };
        d.updated = now_ts();
        self.dirty = true;
        set_cursor(ui.ctx(), body_id, c);
    }

    /// The page itself: its title and tags, and the body (rendered, or
    /// being edited with its marks, the "/" menu and its sub pages).
    fn doc_page(&mut self, ui: &mut Ui, page: PageBody, jump: Option<usize>) {
        let t = self.t();
        let PageBody {
            idx,
            id: body_id,
            focused,
            ..
        } = page;
        // the title is the page's heading already: a "# " typed or pasted
        // in front of it showed as a "#" even in View, so it comes off
        let can_edit = self.doc_level(self.data.docs[idx].id) >= crate::sync::Level::Edit;
        let d = &mut self.data.docs[idx];
        if can_edit {
            if let Some(bare) = title_without_heading_mark(&d.title) {
                d.title = bare;
                d.updated = now_ts();
                self.doc_dirty = true;
            }
        }
        let d = &mut self.data.docs[idx];
        let title_id = egui::Id::new(("doc_title", d.id));
        // in View the title reads like the rest of the page. A long title
        // wraps onto more lines instead of being cut at the right; Enter
        // still finishes it as it did when the title was one line
        let title_out = egui::TextEdit::multiline(&mut d.title)
            .id(title_id)
            .interactive(can_edit && !self.doc_preview)
            .font(FontId::proportional(
                if self.tier == super::shell::Tier::Compact {
                    24.0
                } else {
                    32.0
                },
            ))
            .frame(false)
            .hint_text(tr("Untitled"))
            .desired_rows(1)
            .return_key(None)
            .desired_width(f32::INFINITY)
            .show(ui);
        let title_drawn = Drawn::plain(title_out.galley, title_out.galley_pos, 0);
        let r1 = title_out.response;
        if r1.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            r1.surrender_focus();
        }
        // a title is one line: one pasted with line breaks gets spaces
        if r1.changed() && d.title.contains(['\n', '\r']) {
            d.title = d.title.replace("\r\n", " ").replace(['\n', '\r'], " ");
        }
        name_field(&r1, "Doc title");
        // the name a new doc or page starts with is a stand-in: when the
        // title gets the cursor (made just now, or clicked), select it all
        // so typing replaces it instead of going into the middle of it
        let fresh = self.doc_title_select == Some(d.id);
        if fresh {
            self.doc_title_select = None;
        }
        if (fresh || r1.gained_focus()) && is_stand_in_title(&d.title) {
            let n = d.title.chars().count();
            let mut st = egui::TextEdit::load_state(ui.ctx(), title_id).unwrap_or_default();
            st.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                egui::text::CCursor::new(0),
                egui::text::CCursor::new(n),
            )));
            st.store(ui.ctx(), title_id);
            ui.memory_mut(|m| m.request_focus(title_id));
        }
        if r1.changed() {
            d.updated = now_ts();
            // typing in a doc: saved and sent like any change, but what's
            // worked out from tasks and chat stays (`doc_dirty`)
            self.doc_dirty = true;
        }
        // emoji reactions to the doc, and a button to add one
        self.doc_reactions_row(ui, idx);
        if self.data.docs[idx].parent.is_none() {
            ui.add_enabled_ui(can_edit, |ui| self.doc_tags_row(ui, idx));
        }
        ui.add_space(10.0);
        if self.doc_preview {
            self.render_markdown(ui, idx, jump, &title_drawn);
            return;
        }
        let d = &mut self.data.docs[idx];
        let empty = d.body.is_empty();
        // Markdown markers show only on the cursor's lines
        let shown = if focused {
            let a: usize = ui
                .data(|m| m.get_temp(body_id.with("cursor")))
                .unwrap_or_else(|| d.body.chars().count());
            let b: usize = ui.data(|m| m.get_temp(body_id.with("sel"))).unwrap_or(a);
            cursor_lines(&d.body, a, b)
        } else {
            0..0
        };
        // the layout is made again only when the text, the width, the
        // lines showing their markers or the colours change: building it
        // reads every line of the doc, and egui asks on every frame. Kept
        // as the finished layout with the text it was made from, so a
        // frame with nothing new costs one comparison of the text (not a
        // hash of it, a copy of the job and egui's own hash of that). Made
        // again too when egui makes its font atlas anew (another screen
        // scale, or the atlas full): the layout points into it
        let job_id = body_id.with("job");
        let look = (t.dark, t.text, t.text2, t.text3, t.column_bg);
        let mut layouter = |ui: &Ui, s: &str, wrap: f32| {
            let key = (wrap.to_bits(), shown.start, shown.end, look);
            let fonts = crate::fonts_stamp::FontsStamp::now(ui.ctx());
            let kept = ui.data_mut(|m| {
                let k = m.get_temp_mut_or_default::<BodyLayout>(job_id);
                k.galley
                    .clone()
                    .filter(|_| k.key == Some(key) && k.fonts == fonts && k.text == s)
            });
            if let Some(g) = kept {
                return g;
            }
            let g = ui.fonts(|f| f.layout_job(doc_layout_job_live(s, &t, wrap, shown.clone())));
            ui.data_mut(|m| {
                let k = m.get_temp_mut_or_default::<BodyLayout>(job_id);
                k.text.clear();
                k.text.push_str(s);
                k.key = Some(key);
                k.fonts = fonts.clone();
                k.galley = Some(g.clone());
            });
            g
        };
        // the commented stretches are painted behind the text (doc_marks)
        let back = ui.painter().add(egui::Shape::Noop);
        let out = egui::TextEdit::multiline(&mut d.body)
            .id(body_id)
            .frame(false)
            .lock_focus(true)
            .hint_text(tr("Start writing, or type '/' for commands"))
            .font(FontId::proportional(16.0))
            .desired_width(f32::INFINITY)
            .desired_rows(if empty { 3 } else { 24 })
            .layouter(&mut layouter)
            .show(ui);
        name_field(&out.response, "Doc body");
        if out.response.changed() {
            d.updated = now_ts();
            self.doc_dirty = true;
        }
        // painted marks over the hidden Markdown markers: bullets,
        // checkboxes (click to tick), quote bars and dividers
        let click = if out.response.clicked() {
            ui.input(|i| i.pointer.interact_pos())
        } else {
            None
        };
        let tick = paint_line_marks(ui, &t, &out, &d.body, click, body_id.with("marks"));
        if let Some(line) = jump {
            if let Some((_, start, _)) = line_kinds(&d.body).get(line) {
                let row = out
                    .galley
                    .pos_from_cursor(&out.galley.from_ccursor(egui::text::CCursor::new(*start)));
                ui.scroll_to_rect(
                    row.translate(out.galley_pos.to_vec2()).expand(4.0),
                    Some(Align::TOP),
                );
            }
        }
        if let Some(start) = tick {
            toggle_check_at(&mut d.body, start);
            d.updated = now_ts();
            self.dirty = true;
        }
        // Enter on a list item starts the next item (or ends an empty one)
        let mut cursor_now = out
            .cursor_range
            .map(|cr| (cr.primary.ccursor.index, cr.secondary.ccursor.index));
        if out.response.changed()
            && ui.input(|i| i.key_pressed(egui::Key::Enter) && !i.modifiers.shift)
        {
            if let Some((a, _)) = cursor_now.filter(|(a, b)| a == b) {
                if let Some(c) = continue_list(&mut d.body, a) {
                    set_cursor(ui.ctx(), body_id, c);
                    cursor_now = Some((c, c));
                }
            }
        }
        // a new, empty page offers how to start, as in the original
        if empty && self.doc_start_offer(ui, idx, body_id) {
            return;
        }
        let d = &mut self.data.docs[idx];
        // the cursor moved to other lines (or the field gained or
        // lost focus): draw again so the markers follow it
        let shown_next = match cursor_now {
            Some((a, b)) if out.response.has_focus() => cursor_lines(&d.body, a, b),
            _ if out.response.has_focus() => shown.clone(),
            _ => 0..0,
        };
        if shown_next != shown {
            ui.ctx().request_repaint();
        }
        if let Some((a, b)) = cursor_now {
            keep_cursor(ui, body_id, &d.body, out.response.has_focus(), a, b);
        }
        // comments: their stretches, a click on one, Comment beside a selection
        let sel = cursor_now
            .filter(|_| out.response.has_focus())
            .map(|(a, b)| (a.min(b), a.max(b)));
        let click = if out.response.clicked() {
            ui.input(|i| i.pointer.interact_pos())
        } else {
            None
        };
        let (galley, gpos) = (out.galley.clone(), out.galley_pos);
        self.doc_find_paint(ui, &title_drawn, &[Drawn::plain(galley.clone(), gpos, 0)]);
        self.doc_marks(
            ui,
            idx,
            back,
            &|a, b| super::doc_comments::range_rects(&galley, gpos, 0, a, b),
            sel,
            click,
        );
        if self.doc_slash_menu(ui, page, &out) {
            return;
        }
        // sub pages listed under the text, as in the original
        self.doc_sub_pages(ui, idx);
    }

    /// Under an empty page: Start writing, and a table or a subpage to add.
    /// Returns true when a subpage was added (and opened).
    fn doc_start_offer(&mut self, ui: &mut Ui, idx: usize, body_id: egui::Id) -> bool {
        let t = self.t();
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui
                .add(ghost(egui::Button::new(
                    RichText::new(tr("Start writing")).color(t.text2),
                )))
                .clicked()
            {
                set_cursor(ui.ctx(), body_id, 0);
            }
        });
        ui.add_space(6.0);
        ui.label(RichText::new(tr("Add new")).small().color(t.text3));
        let mut add_table = false;
        let mut add_sub = false;
        ui.horizontal(|ui| {
            if super::icons::icon_button(ui, &t, Icon::Table, tr("Table"), "Table", true).clicked()
            {
                add_table = true;
            }
            if super::icons::icon_button(ui, &t, Icon::Docs, tr("Subpage"), "Subpage", true)
                .clicked()
            {
                add_sub = true;
            }
        });
        if add_table {
            let d = &mut self.data.docs[idx];
            d.body.push_str(TABLE_TEMPLATE);
            d.updated = now_ts();
            self.dirty = true;
        }
        if add_sub {
            let pid = self.data.docs[idx].id;
            self.add_page(pid);
            return true;
        }
        false
    }

    /// The "/" command menu under the cursor while it is open, and what
    /// picking from it does. Returns true when it added (and opened) a sub
    /// page.
    fn doc_slash_menu(
        &mut self,
        ui: &mut Ui,
        page: PageBody,
        out: &egui::text_edit::TextEditOutput,
    ) -> bool {
        let t = self.t();
        let PageBody {
            idx,
            id: body_id,
            slash_enter,
            ..
        } = page;
        let arm_id = body_id.with("slash_at");
        let slash_sel_id = body_id.with("slash_sel");
        let d = &mut self.data.docs[idx];
        // the body's characters only while the menu may be open: copying
        // a long doc's characters on every frame cost more than the rest
        let armed: Option<usize> = ui.data(|m| m.get_temp(arm_id));
        let chars: Vec<char> = if armed.is_some() {
            d.body.chars().collect()
        } else {
            vec![]
        };
        let armed = armed.filter(|a: &usize| *a > 0 && chars.get(*a - 1) == Some(&'/'));
        if let Some(a) = armed {
            let cur: usize = ui
                .data(|m| m.get_temp(body_id.with("cursor")))
                .unwrap_or(a)
                .clamp(a, chars.len());
            let query: String = chars[a..cur]
                .iter()
                .collect::<String>()
                .trim()
                .to_lowercase();
            let items: Vec<&'static str> = SLASH
                .iter()
                .copied()
                .filter(|l| l.to_lowercase().contains(&query))
                .collect();
            let sel: usize = ui
                .data(|m| m.get_temp(slash_sel_id))
                .unwrap_or(0)
                .min(items.len().saturating_sub(1));
            let ccur = egui::text::CCursor::new(a);
            let pos = out.galley_pos
                + out
                    .galley
                    .pos_from_cursor(&out.galley.from_ccursor(ccur))
                    .left_bottom()
                    .to_vec2()
                + vec2(0.0, 4.0);
            let mut chosen: Option<&'static str> = if slash_enter {
                items.get(sel).copied()
            } else {
                None
            };
            let area = egui::Area::new(body_id.with("slash"))
                .order(egui::Order::Foreground)
                .fixed_pos(pos)
                .show(ui.ctx(), |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.set_width(200.0);
                        ui.label(RichText::new(tr("Basic blocks")).small().color(t.text3));
                        if items.is_empty() {
                            ui.label(RichText::new(tr("No matching blocks")).color(t.text3));
                        }
                        ui.spacing_mut().item_spacing.y = crate::widgets::MENU_GAP;
                        for (i, label) in items.iter().enumerate() {
                            if slash_row(ui, &t, label, i == sel).clicked() {
                                chosen = Some(label);
                            }
                        }
                    });
                });
            let pressed_elsewhere = ui.input(|i| i.pointer.any_pressed())
                && !ui.ctx().pointer_hover_pos().map_or(false, |p| {
                    area.response.rect.contains(p) || out.response.rect.contains(p)
                });
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) || pressed_elsewhere {
                ui.data_mut(|m| m.remove::<usize>(arm_id));
            }
            if slash_enter && items.is_empty() {
                // nothing to pick: Enter is a plain line break again
                let at = byte_at(&d.body, cur);
                d.body.insert(at, '\n');
                ui.data_mut(|m| m.remove::<usize>(arm_id));
                set_cursor(ui.ctx(), body_id, cur + 1);
            }
            if let Some(label) = chosen {
                // drop the "/" and the filter word, then apply the block
                let from = byte_at(&d.body, a - 1);
                let to = byte_at(&d.body, cur);
                d.body.replace_range(from..to, "");
                d.updated = now_ts();
                self.dirty = true;
                ui.data_mut(|m| m.remove::<usize>(arm_id));
                match label {
                    "Table" => {
                        d.body.insert_str(from, TABLE_TEMPLATE);
                        set_cursor(ui.ctx(), body_id, a - 1 + 2);
                    }
                    "Sub page" => {
                        let pid = d.id;
                        self.add_page(pid);
                        return true;
                    }
                    _ => {
                        let c = apply_block(&mut d.body, a - 1, a - 1, label);
                        set_cursor(ui.ctx(), body_id, c);
                    }
                }
            }
        }
        false
    }

    /// Links to the page's sub pages, under its text.
    fn doc_sub_pages(&mut self, ui: &mut Ui, idx: usize) {
        let t = self.t();
        let kids: Vec<(u64, String)> = self
            .data
            .docs
            .iter()
            .filter(|x| x.parent == Some(self.data.docs[idx].id))
            .map(|x| (x.id, x.title.clone()))
            .collect();
        if !kids.is_empty() {
            ui.add_space(16.0);
            ui.label(RichText::new(tr("Sub pages")).small().color(t.text3));
            for (kid, title) in kids {
                if ui.link(format!("\u{1F4C4} {}", title)).clicked() {
                    self.doc_open = Some(kid);
                }
            }
        }
    }

    /// What a "[task:ID]" in a Doc shows: the task's name.
    pub(super) fn linked_task_name(&self, id: u64) -> String {
        self.task(id)
            .map(|t| t.name.clone())
            .unwrap_or_else(|| tr("missing task").into())
    }

    /// Draws the Doc's Markdown (see `draw_markdown`); a checklist click
    /// ticks the line and a task link opens the task.
    /// `title` is the page's title as drawn, for its find bar.
    fn render_markdown(&mut self, ui: &mut Ui, idx: usize, jump: Option<usize>, title: &Drawn) {
        let t = self.t();
        let body = self.data.docs[idx].body.clone();
        let task_name = |id: u64| self.linked_task_name(id);
        // shared with me to view or comment: the boxes don't tick (one
        // ticked here only came back unticked from the server)
        let can_edit = self.doc_level(self.data.docs[idx].id) >= crate::sync::Level::Edit;
        // the commented stretches are painted behind the text, found by the
        // labels it was drawn as (doc_comments.rs)
        let back = ui.painter().add(egui::Shape::Noop);
        md_runs_start();
        doc_find::note_start(self.doc_find.open.is_some());
        let going = self.doc_find_line(idx);
        let clicks = draw_markdown(ui, &t, &body, jump, going, Some(&task_name), can_edit);
        let runs = md_runs_take();
        let mut drawn = doc_find::note_take();
        if self.doc_find.open.is_some() {
            drawn.extend(
                runs.iter()
                    .map(|r| Drawn::plain(r.galley.clone(), r.pos, r.start)),
            );
            self.doc_find_paint(ui, title, &drawn);
        }
        let sel = super::doc_comments::runs_selection(ui.ctx(), &runs);
        let clip = ui.clip_rect();
        let click = ui
            .input(|i| {
                i.pointer
                    .primary_clicked()
                    .then(|| i.pointer.interact_pos())
                    .flatten()
            })
            .filter(|p| clip.contains(*p));
        self.doc_marks(
            ui,
            idx,
            back,
            &|a, b| super::doc_comments::runs_rects(&runs, a, b),
            sel,
            click,
        );
        let d = &mut self.data.docs[idx];
        if can_edit && apply_checks(&mut d.body, &clicks) {
            d.updated = now_ts();
            self.dirty = true;
        }
        if let Some(id) = clicks.open_task {
            if self.task(id).is_some() {
                self.actions.push(Action::Open(id));
            }
        }
    }
}

/// What a click in drawn Markdown asks for: a checklist line ticked (by
/// where it starts, or by line for an older "[ ] " one) or a task opened.
#[derive(Default)]
pub(super) struct MdClicks {
    pub toggle: Option<usize>,
    pub old_toggle: Option<usize>,
    pub open_task: Option<u64>,
}

/// Ticks or unticks the checklist line a click asked for. True when one changed.
pub(super) fn apply_checks(body: &mut String, clicks: &MdClicks) -> bool {
    if let Some(start) = clicks.toggle {
        toggle_check_at(body, start);
        return true;
    }
    if let Some(ln) = clicks.old_toggle {
        // the box sits after the line's heading marks ("# [ ] x"), as drawn
        let Some(&(_, _, pre)) = line_kinds(body).get(ln) else {
            return false;
        };
        let lines: Vec<String> = body
            .split('\n')
            .enumerate()
            .map(|(i, l)| {
                if i != ln {
                    return l.to_string();
                }
                let (head, rest) = l.split_at(byte_at(l, pre));
                if let Some(r) = rest.strip_prefix("[ ] ") {
                    format!("{head}[x] {r}")
                } else if let Some(r) = rest
                    .strip_prefix("[x] ")
                    .or_else(|| rest.strip_prefix("[X] "))
                {
                    format!("{head}[ ] {r}")
                } else {
                    l.to_string()
                }
            })
            .collect();
        *body = lines.join("\n");
        return true;
    }
    false
}

/// Draws Markdown: headings, lists (indented too), checklists, quotes, code,
/// dividers, tables, inline styles, links and, with `task_name`, task links
/// (without it "[task:ID]" stays text). `jump` is a line to scroll to (from
/// "On this page"), `going` one the find bar scrolls to itself: laid out even
/// out of view. Without `ticks` the checkboxes show but can't be
/// clicked (a doc shared with me to view or comment).
pub(super) fn draw_markdown(
    ui: &mut Ui,
    t: &Theme,
    body: &str,
    jump: Option<usize>,
    going: Option<usize>,
    task_name: Option<&dyn Fn(u64) -> String>,
    ticks: bool,
) -> MdClicks {
    let mut toggle: Option<usize> = None;
    let mut old_toggle: Option<usize> = None;
    let mut open_task: Option<u64> = None;
    let kinds = line_kinds(body);
    // where each line went when it was last drawn, to hold the place of a
    // line out of view instead of laying it out (a long doc laid out every
    // line on every frame). Only for the same text at the same width, and
    // not while the accessibility tree is built: it reads every line.
    let places_id = ui.id().with("md_places");
    let places_key = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        body.hash(&mut h);
        ui.available_width().to_bits().hash(&mut h);
        ui.ctx().pixels_per_point().to_bits().hash(&mut h);
        h.finish()
    };
    let kept: Option<std::sync::Arc<MdPlaces>> = (!crate::widgets::accesskit_on(ui.ctx()))
        .then(|| ui.data(|d| d.get_temp::<std::sync::Arc<MdPlaces>>(places_id)))
        .flatten()
        .filter(|p| p.key == places_key && p.lines.len() == kinds.len());
    let mut places = MdPlaces {
        key: places_key,
        lines: vec![None; kinds.len()],
    };
    for (ln, line) in body.split('\n').enumerate() {
        let (kind, start, pre) = kinds[ln];
        let top = ui.cursor().top();
        // a line of code or text out of view: the room it took, and the
        // ids its frame or row took, so what follows is placed and named
        // as when it is drawn ([task:] links are left alone: their names
        // can change)
        let holdable = match kind {
            LineKind::Code => true,
            LineKind::Fence | LineKind::Divider | LineKind::Table => false,
            _ => !line.trim().is_empty() && !line.contains("[task:"),
        } && jump != Some(ln)
            && going != Some(ln);
        if holdable {
            if let Some((off, size)) = kept.as_ref().and_then(|k| k.lines[ln]) {
                let rect = Rect::from_min_size(ui.cursor().min + off, size);
                if !ui.is_rect_visible(rect) {
                    if kind == LineKind::Code {
                        // a Frame takes two: its inside and its room
                        ui.skip_ahead_auto_ids(1);
                    }
                    ui.advance_cursor_after_rect(rect);
                    places.lines[ln] = Some((off, size));
                    continue;
                }
            }
        }
        let at = ui.cursor().min;
        let mut drawn: Option<Rect> = None;
        match kind {
            LineKind::Fence => continue,
            LineKind::Code => {
                let r = egui::Frame::new()
                    .fill(t.column_bg)
                    .inner_margin(egui::Margin::symmetric(8, 2))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        md_label(ui, RichText::new(line).monospace(), Some(start));
                    });
                drawn = Some(r.response.rect);
            }
            LineKind::Divider => {
                ui.separator();
            }
            LineKind::Table => {
                // the whole run of table lines is drawn at its first line
                if ln > 0 && kinds[ln - 1].0 == LineKind::Table {
                    continue;
                }
                let run: Vec<(&str, usize)> = body
                    .split('\n')
                    .skip(ln)
                    .zip(&kinds[ln..])
                    .take_while(|(_, k)| k.0 == LineKind::Table)
                    .map(|(l, k)| (l, k.1))
                    .collect();
                draw_table(ui, t, &run);
            }
            _ if line.trim().is_empty() => {
                ui.add_space(8.0);
            }
            _ => {
                let (size, strong) = match kind {
                    LineKind::Heading(1) => (28.0, true),
                    LineKind::Heading(2) => (22.0, true),
                    LineKind::Heading(3) => (18.0, true),
                    _ => (16.0, false),
                };
                let text = &line[byte_at(line, pre)..];
                let r = ui.horizontal_wrapped(|ui| {
                    // runs of text sit right next to each other
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let mut rest = text;
                    match kind {
                        LineKind::Check(done) => {
                            ui.add_space(indent_of(line) as f32 * 8.0);
                            let mut on = done;
                            if ui
                                .add_enabled_ui(ticks, |ui| check(ui, &mut on, ""))
                                .inner
                                .clicked()
                            {
                                toggle = Some(start);
                            }
                            ui.add_space(4.0);
                        }
                        LineKind::Bullet => {
                            ui.add_space(indent_of(line) as f32 * 8.0);
                            ui.label(RichText::new("  \u{2022}  ").size(size));
                        }
                        LineKind::Numbered => {
                            ui.add_space(indent_of(line) as f32 * 8.0);
                            let num: String = line
                                .trim_start()
                                .chars()
                                .take_while(|c| c.is_ascii_digit())
                                .collect();
                            ui.label(RichText::new(format!("  {}.  ", num)).size(size));
                        }
                        LineKind::Quote => {
                            let (bar, _) =
                                ui.allocate_exact_size(vec2(3.0, size + 4.0), Sense::hover());
                            ui.painter().rect_filled(bar, 1.0, t.border);
                            ui.add_space(8.0);
                        }
                        _ => {
                            // checklist lines from older Meeting Notes ("[ ] " with no dash)
                            for (mark, on) in [("[ ] ", false), ("[x] ", true), ("[X] ", true)] {
                                if let Some(r) = rest.strip_prefix(mark) {
                                    let mut on = on;
                                    if ui
                                        .add_enabled_ui(ticks, |ui| check(ui, &mut on, ""))
                                        .inner
                                        .clicked()
                                    {
                                        old_toggle = Some(ln);
                                    }
                                    ui.add_space(4.0);
                                    rest = r;
                                    break;
                                }
                            }
                        }
                    }
                    // inline: [task:ID], then styles and links
                    let mut s = rest;
                    while !s.is_empty() {
                        if let (Some(i), Some(task_name)) = (s.find("[task:"), task_name) {
                            if let Some(j) = s[i..].find(']') {
                                inline(ui, &s[..i], size, strong, (line, start));
                                let id: u64 = s[i + 6..i + j].parse().unwrap_or(0);
                                let name = task_name(id);
                                let label = RichText::new(format!("\u{2611} {}", name)).size(size);
                                let from = doc_find::char_at(line, start, &s[i..]);
                                // (its name, for the whole "[task:ID]")
                                let len = Some(s[i..i + j + 1].chars().count());
                                if md_link(ui, label, from, len).clicked() {
                                    open_task = Some(id);
                                }
                                s = &s[i + j + 1..];
                                continue;
                            }
                        }
                        inline(ui, s, size, strong, (line, start));
                        break;
                    }
                });
                drawn = Some(r.response.rect);
            }
        }
        if let (true, Some(r)) = (holdable, drawn) {
            places.lines[ln] = Some((r.min - at, r.size()));
        }
        if jump == Some(ln) {
            let r = Rect::from_min_max(
                pos2(ui.min_rect().left(), top),
                pos2(ui.min_rect().right(), ui.cursor().top().max(top + 20.0)),
            );
            ui.scroll_to_rect(r, Some(Align::TOP));
        }
    }
    ui.data_mut(|d| d.insert_temp(places_id, std::sync::Arc::new(places)));
    MdClicks {
        toggle,
        old_toggle,
        open_task,
    }
}

/// Where the lines of drawn Markdown went (see `draw_markdown`): for each
/// line that can be held in place, its offset from where it started and its
/// size.
struct MdPlaces {
    /// The text, width and pixel size they were measured at.
    key: u64,
    lines: Vec<Option<(egui::Vec2, egui::Vec2)>>,
}

/// Whether a doc title is still the name it was made with: "Untitled"
/// (in English or the app's language) or a new page's "Page 2".
pub(super) fn is_stand_in_title(title: &str) -> bool {
    let page = |p: &str| {
        p.strip_prefix(title.trim_end_matches(|c: char| c.is_ascii_digit()))
            .is_some_and(|rest| rest == "{}")
            && title.ends_with(|c: char| c.is_ascii_digit())
    };
    title == "Untitled" || title == tr("Untitled") || page("Page {}") || page(tr("Page {}"))
}

/// Moves the text cursor of a text field and gives it focus.
pub(super) fn set_cursor(ctx: &egui::Context, id: egui::Id, c: usize) {
    let mut st = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
    st.cursor.set_char_range(Some(egui::text::CCursorRange::one(
        egui::text::CCursor::new(c),
    )));
    st.store(ctx, id);
    ctx.memory_mut(|m| m.request_focus(id));
}

/// One run of text drawn as a label while a doc is read: the label, the
/// character of the body its text starts at, and where its text was laid
/// out. A comment's stretch is found on screen by them, and a selection
/// across the labels in the body (doc_comments.rs).
#[derive(Clone)]
pub(super) struct MdRun {
    pub id: egui::Id,
    pub start: usize,
    pub pos: egui::Pos2,
    pub galley: std::sync::Arc<egui::Galley>,
}

thread_local! {
    /// The runs `md_label` drew while a doc page is read (`render_markdown`
    /// collects them; elsewhere it is None and nothing is kept).
    static MD_RUNS: std::cell::RefCell<Option<Vec<MdRun>>> = const { std::cell::RefCell::new(None) };
}

/// A label of read Markdown whose text starts at character `start` of the
/// body. While a doc page collects its runs it is drawn as `egui::Label`
/// does, and kept as an `MdRun`.
fn md_label(ui: &mut Ui, text: RichText, start: Option<usize>) {
    let collecting = MD_RUNS.with(|r| r.borrow().is_some());
    let Some(start) = start.filter(|_| collecting) else {
        ui.label(text);
        return;
    };
    let (pos, galley, response) = egui::Label::new(text).layout_in_ui(ui);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Label, ui.is_enabled(), galley.text())
    });
    if ui.is_rect_visible(response.rect) {
        let color = ui.style().visuals.text_color();
        if ui.style().interaction.selectable_labels {
            egui::text_selection::LabelSelectionState::label_text_selection(
                ui,
                &response,
                pos,
                galley.clone(),
                color,
                Stroke::NONE,
            );
        } else {
            ui.painter().galley(pos, galley.clone(), color);
        }
    }
    MD_RUNS.with(|r| {
        if let Some(v) = r.borrow_mut().as_mut() {
            v.push(MdRun {
                id: response.id,
                start,
                pos,
                galley,
            });
        }
    });
}

/// A link of read Markdown. While the page's find bar is open it is drawn
/// as `egui::Link` does, and where its text went is noted: it is the body's
/// own from character `start`, or stands for `whole` characters of it.
fn md_link(
    ui: &mut Ui,
    text: RichText,
    start: Option<usize>,
    whole: Option<usize>,
) -> egui::Response {
    let Some(start) = start.filter(|_| doc_find::noting()) else {
        return ui.link(text);
    };
    let (pos, galley, response) = egui::Label::new(text)
        .sense(Sense::click())
        .layout_in_ui(ui);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Link, ui.is_enabled(), galley.text())
    });
    if ui.is_rect_visible(response.rect) {
        let color = ui.visuals().hyperlink_color;
        let underline = if response.hovered() || response.has_focus() {
            Stroke::new(ui.style().interact(&response).fg_stroke.width, color)
        } else {
            Stroke::NONE
        };
        if ui.style().interaction.selectable_labels {
            egui::text_selection::LabelSelectionState::label_text_selection(
                ui,
                &response,
                pos,
                galley.clone(),
                color,
                underline,
            );
        } else {
            ui.painter().add(
                egui::epaint::TextShape::new(pos, galley.clone(), color).with_underline(underline),
            );
        }
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
    }
    match whole {
        Some(len) => doc_find::note_whole(&galley, pos, start, len),
        None => doc_find::note_plain(&galley, pos, start),
    }
    response
}

/// A link of read Markdown to a web address, opened as
/// `Ui::hyperlink_to` does.
fn md_web_link(ui: &mut Ui, text: RichText, url: &str, start: Option<usize>) {
    if !doc_find::noting() {
        ui.hyperlink_to(text, url);
        return;
    }
    let r = md_link(ui, text, start, None);
    let new_tab = ui.input(|i| i.modifiers.any()) || r.middle_clicked();
    if r.clicked() || r.middle_clicked() {
        ui.ctx().open_url(egui::OpenUrl {
            url: url.to_string(),
            new_tab,
        });
    }
    if ui.style().url_in_tooltip {
        r.on_hover_text(url);
    }
}

/// Starts keeping the runs `md_label` draws.
pub(super) fn md_runs_start() {
    MD_RUNS.with(|r| *r.borrow_mut() = Some(vec![]));
}

/// The runs drawn since `md_runs_start`, and no more kept.
pub(super) fn md_runs_take() -> Vec<MdRun> {
    MD_RUNS.with(|r| r.borrow_mut().take()).unwrap_or_default()
}

/// Text with its inline styles and clickable links (read view). `at`: the
/// line `s` is part of and the character of the body the line starts at.
fn inline(ui: &mut Ui, s: &str, size: f32, strong: bool, at: (&str, usize)) {
    let look = Look {
        bold: strong,
        ..Look::default()
    };
    inline_in(ui, s, size, look, None, at);
}

/// The styles a run of a Doc's line is drawn with, nested ones added up.
#[derive(Clone, Copy, Default)]
struct Look {
    bold: bool,
    italic: bool,
    strike: bool,
}

/// `inline` with `look` on every run, each going to `url` when it is a
/// link's text. The text of a style or a link is read for marks again: a
/// link or `code` in **bold** shows as one, as it does outside it.
fn inline_in(ui: &mut Ui, s: &str, size: f32, look: Look, url: Option<&str>, at: (&str, usize)) {
    let runs = inline_spans(s);
    // the character of the body a run (a part of the line) starts at
    let (line, line_start) = at;
    let start_of = |text: &str| doc_find::char_at(line, line_start, text);
    for (i, (span, text)) in runs.iter().enumerate() {
        let mut r = RichText::new(*text).size(size);
        if look.bold {
            r = r.strong();
        }
        if look.italic {
            r = r.italics();
        }
        if look.strike {
            r = r.strikethrough();
        }
        match span {
            Span::Marker => {}
            Span::Bold | Span::Italic | Span::Strike => {
                let mut inner = look;
                inner.bold |= *span == Span::Bold;
                inner.italic |= *span == Span::Italic;
                inner.strike |= *span == Span::Strike;
                inline_in(ui, text, size, inner, url, at);
            }
            Span::Link => {
                // the url is in the marker run after the text: "](url)"
                let to = runs
                    .get(i + 1)
                    .map(|m| m.1)
                    .filter(|m| m.len() > 3)
                    .map(|m| &m[2..m.len() - 1])
                    .unwrap_or("");
                inline_in(ui, text, size, look, Some(to), at);
            }
            Span::Url => md_web_link(ui, r, url.unwrap_or(text), start_of(text)),
            Span::Text | Span::Code => {
                let r = if *span == Span::Code { r.code() } else { r };
                match url {
                    Some(u) => md_web_link(ui, r, u, start_of(text)),
                    None => md_label(ui, r, start_of(text)),
                }
            }
        }
    }
}

/// How a run of a line's inline text is drawn.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Span {
    Text,
    Bold,
    Italic,
    Strike,
    Code,
    /// the text of a [text](url) link; the marker run after it holds the url
    Link,
    /// a bare web address
    Url,
    /// Markdown punctuation: drawn faint while editing, hidden when reading
    Marker,
}

/// Splits a line into inline runs: **bold**, *italic*, ~~strike~~, `code`,
/// [text](url) links and bare http(s) addresses. The runs cover the line
/// exactly, so the edit view can lay out the stored text unchanged.
pub(super) fn inline_spans(s: &str) -> Vec<(Span, &str)> {
    let mut out: Vec<(Span, &str)> = vec![];
    let mut plain_from = 0;
    let mut i = 0;
    while i < s.len() {
        let rest = &s[i..];
        let mut hit: Option<(usize, Vec<(Span, &str)>)> = None;
        for (mk, span) in [
            ("`", Span::Code),
            ("**", Span::Bold),
            ("~~", Span::Strike),
            ("*", Span::Italic),
        ] {
            if let Some(after) = rest.strip_prefix(mk) {
                if let Some(j) = after.find(mk) {
                    if j > 0 {
                        let n = mk.len();
                        hit = Some((
                            2 * n + j,
                            vec![
                                (Span::Marker, &rest[..n]),
                                (span, &rest[n..n + j]),
                                (Span::Marker, &rest[n + j..2 * n + j]),
                            ],
                        ));
                    }
                }
                break;
            }
        }
        if hit.is_none() && rest.starts_with('[') {
            if let Some(close) = rest.find("](") {
                if close > 1 && !rest[1..close].contains(['[', ']']) {
                    if let Some(end) = rest[close + 2..].find(')') {
                        let url = &rest[close + 2..close + 2 + end];
                        if !url.is_empty() && !url.contains(char::is_whitespace) {
                            hit = Some((
                                close + 3 + end,
                                vec![
                                    (Span::Marker, &rest[..1]),
                                    (Span::Link, &rest[1..close]),
                                    (Span::Marker, &rest[close..close + 3 + end]),
                                ],
                            ));
                        }
                    }
                }
            }
        }
        if hit.is_none()
            && (rest.starts_with("http://") || rest.starts_with("https://"))
            && (i == 0 || s[..i].ends_with(char::is_whitespace))
        {
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            let url = rest[..end].trim_end_matches(['.', ',', ')', ';', ':', '!', '?']);
            hit = Some((url.len(), vec![(Span::Url, url)]));
        }
        match hit {
            Some((n, runs)) => {
                if i > plain_from {
                    out.push((Span::Text, &s[plain_from..i]));
                }
                out.extend(runs);
                i += n;
                plain_from = i;
            }
            None => i += rest.chars().next().map_or(1, |c| c.len_utf8()),
        }
    }
    if s.len() > plain_from {
        out.push((Span::Text, &s[plain_from..]));
    }
    out
}

/// What a line of a Doc is, judged by its Markdown prefix.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum LineKind {
    Plain,
    Heading(u8),
    Bullet,
    Numbered,
    Check(bool),
    Quote,
    Code,
    Fence,
    Divider,
    Table,
}

/// Each line of `text` with its kind, its first character's index and the
/// length (in characters) of its Markdown prefix.
pub(super) fn line_kinds(text: &str) -> Vec<(LineKind, usize, usize)> {
    let mut out = vec![];
    let mut in_code = false;
    let mut start = 0usize;
    for line in text.split('\n') {
        let n = line.chars().count();
        let (kind, pre) = if line.trim_start().starts_with("```") {
            in_code = !in_code;
            (LineKind::Fence, n)
        } else if in_code {
            (LineKind::Code, 0)
        } else if line.trim() == "---" {
            (LineKind::Divider, n)
        } else if line.starts_with("### ") {
            (LineKind::Heading(3), 4)
        } else if line.starts_with("## ") {
            (LineKind::Heading(2), 3)
        } else if line.starts_with("# ") {
            (LineKind::Heading(1), 2)
        } else if line.starts_with("> ") {
            (LineKind::Quote, 2)
        } else if line.trim_start().starts_with('|') {
            (LineKind::Table, 0)
        } else {
            // list items may be indented (Tab) to nest them
            let ind = indent_of(line);
            let l = &line[ind..];
            let digits = l.chars().take_while(|c| c.is_ascii_digit()).count();
            if l.starts_with("- [ ] ") {
                (LineKind::Check(false), ind + 6)
            } else if l.starts_with("- [x] ") || l.starts_with("- [X] ") {
                (LineKind::Check(true), ind + 6)
            } else if l.starts_with("- ") || l.starts_with("* ") {
                (LineKind::Bullet, ind + 2)
            } else if digits > 0 && l[digits..].starts_with(". ") {
                (LineKind::Numbered, ind + digits + 2)
            } else {
                (LineKind::Plain, 0)
            }
        };
        out.push((kind, start, pre));
        start += n + 1;
    }
    out
}

/// Lays out Doc text with its formatting shown while editing: big headings,
/// grey quotes, struck-through done items, code in monospace, **bold** and
/// *italic*. Markdown markers stay in the text (the file format is
/// unchanged) but are drawn faint, or hidden where a painted mark replaces
/// them (bullets, checkboxes, quote bars).
pub(super) fn doc_layout_job(text: &str, t: &Theme, wrap: f32) -> egui::text::LayoutJob {
    doc_layout_job_live(text, t, wrap, 0..usize::MAX)
}

/// The lines (by index) holding the cursor or selection, from character
/// positions `a` and `b`: the lines whose Markdown markers stay visible.
pub(super) fn cursor_lines(text: &str, a: usize, b: usize) -> std::ops::Range<usize> {
    let line_of = |c: usize| text.chars().take(c).filter(|&ch| ch == '\n').count();
    let (la, lb) = (line_of(a.min(b)), line_of(a.max(b)));
    la..lb + 1
}

/// As [`doc_layout_job`], but the Markdown markers (`# `, `**`, `*`, `~~`,
/// backticks, a link's brackets and address, `---`) are drawn only on the
/// lines in `shown`, where the cursor is. Everywhere else they shrink to
/// nothing, so the page reads as it will look, and they come back as soon
/// as the cursor moves onto their line to edit them.
pub(super) fn doc_layout_job_live(
    text: &str,
    t: &Theme,
    wrap: f32,
    shown: std::ops::Range<usize>,
) -> egui::text::LayoutJob {
    use egui::text::{LayoutJob, TextFormat};
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap;
    let kinds = line_kinds(text);
    let lines: Vec<&str> = text.split('\n').collect();
    // the smallest size the fonts allow: the marker takes no visible room
    let gone = TextFormat {
        font_id: FontId::proportional(0.1),
        color: Color32::TRANSPARENT,
        ..Default::default()
    };
    for (i, line) in lines.iter().enumerate() {
        let (kind, _, pre) = kinds[i];
        let live = shown.contains(&i);
        let size = match kind {
            LineKind::Heading(1) => 28.0,
            LineKind::Heading(2) => 22.0,
            LineKind::Heading(3) => 18.0,
            _ => 16.0,
        };
        let base = TextFormat {
            font_id: FontId::proportional(size),
            color: match kind {
                LineKind::Quote => t.text2,
                LineKind::Check(true) => t.text3,
                LineKind::Heading(_) => t.text,
                _ => t.text,
            },
            italics: kind == LineKind::Quote,
            strikethrough: if kind == LineKind::Check(true) {
                Stroke::new(1.0_f32, t.text3)
            } else {
                Stroke::NONE
            },
            ..Default::default()
        };
        let faint = TextFormat {
            font_id: FontId::proportional(size),
            color: t.text3.gamma_multiply(0.6),
            ..Default::default()
        };
        let hidden = TextFormat {
            font_id: FontId::proportional(size),
            color: Color32::TRANSPARENT,
            ..Default::default()
        };
        let mono = TextFormat {
            font_id: FontId::monospace(14.0),
            color: t.text,
            background: t.column_bg,
            ..Default::default()
        };
        let pb = byte_at(line, pre);
        match kind {
            LineKind::Code | LineKind::Table => job.append(line, 0.0, mono),
            LineKind::Fence => job.append(
                line,
                0.0,
                TextFormat {
                    font_id: FontId::monospace(12.0),
                    color: t.text3,
                    ..Default::default()
                },
            ),
            // the painted line stands in for "---" off the cursor's line
            LineKind::Divider if !live => job.append(line, 0.0, hidden),
            LineKind::Divider => job.append(line, 0.0, faint),
            _ => {
                let has_text = !line[pb..].trim().is_empty();
                let marker = match kind {
                    LineKind::Bullet | LineKind::Check(_) | LineKind::Quote => hidden,
                    LineKind::Numbered => base.clone(),
                    // an empty heading keeps its "# " so the line keeps its height
                    LineKind::Heading(_) if !live && has_text => gone.clone(),
                    _ => faint.clone(),
                };
                job.append(&line[..pb], 0.0, marker);
                let inline_marker = if live { &faint } else { &gone };
                append_inline(&mut job, &line[pb..], &base, inline_marker, t);
            }
        }
        if i + 1 < lines.len() {
            job.append("\n", 0.0, base_plain(t));
        }
    }
    job
}

fn base_plain(t: &Theme) -> egui::text::TextFormat {
    egui::text::TextFormat {
        font_id: FontId::proportional(16.0),
        color: t.text,
        ..Default::default()
    }
}

/// Appends a line's text with its inline styles shown and the Markdown
/// punctuation drawn faint. The text of a style or a link is read for marks
/// again, so a link in **bold** shows as one there too.
fn append_inline(
    job: &mut egui::text::LayoutJob,
    s: &str,
    base: &egui::text::TextFormat,
    faint: &egui::text::TextFormat,
    t: &Theme,
) {
    let link = Color32::from_rgb(16, 144, 224);
    for (span, text) in inline_spans(s) {
        let f = match span {
            Span::Text => base.clone(),
            Span::Marker => faint.clone(),
            Span::Bold => egui::text::TextFormat {
                color: if t.dark {
                    Color32::WHITE
                } else {
                    Color32::BLACK
                },
                ..base.clone()
            },
            Span::Italic => egui::text::TextFormat {
                italics: true,
                ..base.clone()
            },
            Span::Strike => egui::text::TextFormat {
                strikethrough: Stroke::new(1.0_f32, base.color),
                ..base.clone()
            },
            Span::Code => egui::text::TextFormat {
                font_id: FontId::monospace(base.font_id.size * 0.88),
                background: t.column_bg,
                ..base.clone()
            },
            Span::Link | Span::Url => egui::text::TextFormat {
                color: link,
                underline: Stroke::new(1.0_f32, link),
                ..base.clone()
            },
        };
        match span {
            Span::Bold | Span::Italic | Span::Strike | Span::Link => {
                append_inline(job, text, &f, faint, t)
            }
            _ => job.append(text, 0.0, f),
        }
    }
}

/// The cells of a Markdown table's line, and whether it is the
/// "| --- | --- |" line under the header.
pub(super) fn table_cells(line: &str) -> (Vec<&str>, bool) {
    let cells: Vec<&str> = line
        .trim()
        .trim_matches('|')
        .split('|')
        .map(str::trim)
        .collect();
    let rule = cells
        .iter()
        .all(|c| !c.is_empty() && c.chars().all(|ch| ch == '-' || ch == ':'));
    (cells, rule)
}

/// Draws a run of Markdown table lines: each column as wide as its
/// widest text (the widest ones give way first when the page is too
/// narrow, and their text wraps), the header row shaded and bold, and the
/// rows right against each other.
/// `lines`: each with the character of the body it starts at.
fn draw_table(ui: &mut Ui, t: &Theme, lines: &[(&str, usize)]) {
    const PAD_X: f32 = 10.0;
    const PAD_Y: f32 = 7.0;
    let mut rows: Vec<Vec<String>> = vec![];
    // the parts of the body each cell's text is, for the find bar
    let mut parts: Vec<Vec<Vec<doc_find::Part>>> = vec![];
    let mut header = false;
    for (i, (line, start)) in lines.iter().enumerate() {
        let (cells, rule) = table_cells(line);
        if rule {
            header |= i == 1; // the | --- | row under the header
            continue;
        }
        let (texts, of): (Vec<_>, Vec<_>) = cells
            .into_iter()
            .map(|c| doc_find::cell_text(c, line, *start))
            .unzip();
        rows.push(texts);
        parts.push(of);
    }
    let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
    if cols == 0 {
        return;
    }
    let body_font = FontId::proportional(14.0);
    let head_font = crate::app::bold_font(ui.ctx(), 14.0);
    let font = |r: usize| {
        if header && r == 0 {
            head_font.clone()
        } else {
            body_font.clone()
        }
    };
    let natural: Vec<f32> = (0..cols)
        .map(|c| {
            let widest = rows
                .iter()
                .enumerate()
                .filter_map(|(r, row)| row.get(c).map(|s| (r, s)))
                .map(|(r, s)| ui.fonts(|f| f.layout_no_wrap(s.clone(), font(r), t.text).size().x))
                .fold(0.0, f32::max);
            widest + 2.0 * PAD_X
        })
        .collect();
    let widths = fit_columns(&natural, ui.available_width(), 2.0 * PAD_X + 40.0);
    let total: f32 = widths.iter().sum();
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.add_space(4.0);
        for (r, row) in rows.iter().enumerate() {
            let galleys: Vec<_> = widths
                .iter()
                .enumerate()
                .map(|(c, w)| {
                    let s = row.get(c).cloned().unwrap_or_default();
                    ui.fonts(|f| f.layout(s, font(r), t.text, w - 2.0 * PAD_X))
                })
                .collect();
            let h = galleys.iter().map(|g| g.size().y).fold(0.0, f32::max) + 2.0 * PAD_Y;
            let (rect, _) = ui.allocate_exact_size(vec2(total, h), Sense::hover());
            if header && r == 0 {
                ui.painter().rect_filled(rect, 0.0, t.column_bg);
            }
            let mut x = rect.left();
            for (c, (w, g)) in widths.iter().zip(galleys).enumerate() {
                let cell = Rect::from_min_size(pos2(x, rect.top()), vec2(*w, h));
                // Middle: neighbours share one line instead of drawing two
                ui.painter().rect_stroke(
                    cell,
                    0.0,
                    Stroke::new(1.0_f32, t.border),
                    egui::StrokeKind::Middle,
                );
                let at = cell.min + vec2(PAD_X, PAD_Y);
                if let Some(of) = parts[r].get_mut(c) {
                    doc_find::note(&g, at, std::mem::take(of));
                }
                ui.painter().galley(at, g, t.text);
                x += w;
            }
        }
        ui.add_space(4.0);
    });
}

/// Column widths for a table whose columns would like `natural` widths in
/// `avail`: all of them when they fit, else the narrow columns keep theirs
/// and the rest share what is left evenly (never under `min`).
pub(super) fn fit_columns(natural: &[f32], avail: f32, min: f32) -> Vec<f32> {
    if natural.iter().sum::<f32>() <= avail {
        return natural.to_vec();
    }
    let mut order: Vec<usize> = (0..natural.len()).collect();
    order.sort_by(|a, b| natural[*a].total_cmp(&natural[*b]));
    let mut out = natural.to_vec();
    let mut left = avail;
    for (k, &i) in order.iter().enumerate() {
        let share = left / (natural.len() - k) as f32;
        out[i] = natural[i].min(share.max(min));
        left -= out[i];
    }
    out
}

/// An empty three-column table, inserted by "Add new > Table".
pub(super) const TABLE_TEMPLATE: &str =
    "| Column 1 | Column 2 | Column 3 |\n| --- | --- | --- |\n|  |  |  |";

/// Ticks or unticks the checklist item on the line starting at character `start`.
pub(super) fn toggle_check_at(body: &mut String, start: usize) {
    let b = byte_at(body, start);
    let line_end = body[b..].find('\n').map(|i| b + i).unwrap_or(body.len());
    let line = &body[b..line_end];
    let ind = indent_of(line);
    let (pad, line) = line.split_at(ind);
    let new = if line.starts_with("- [ ] ") {
        format!("{}{}", pad, line.replacen("- [ ] ", "- [x] ", 1))
    } else if line.starts_with("- [x] ") || line.starts_with("- [X] ") {
        format!("{}- [ ] {}", pad, &line[6..])
    } else {
        return;
    };
    body.replace_range(b..line_end, &new);
}

/// Leading spaces of a line (list nesting).
pub(super) fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

/// Indents (or outdents) the line holding character `cursor` by two
/// spaces; returns the new cursor.
pub(super) fn indent_line(body: &mut String, cursor: usize, indent: bool) -> usize {
    let b = byte_at(body, cursor);
    let ls = body[..b].rfind('\n').map(|i| i + 1).unwrap_or(0);
    if indent {
        body.insert_str(ls, "  ");
        return cursor + 2;
    }
    let n = indent_of(&body[ls..]).min(2);
    body.replace_range(ls..ls + n, "");
    cursor.saturating_sub(n).max(body[..ls].chars().count())
}

/// After Enter put a line break just before character `cursor`: a list
/// item's marker is carried onto the new line (numbers count up), and an
/// empty item ends the list instead. Returns the new cursor when it acted.
pub(super) fn continue_list(body: &mut String, cursor: usize) -> Option<usize> {
    let bc = byte_at(body, cursor);
    if bc == 0 || body.as_bytes()[bc - 1] != b'\n' {
        return None;
    }
    let nl = bc - 1;
    let ps = body[..nl].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let prev = &body[ps..nl];
    let (kind, _, pre) = line_kinds(prev).first().copied()?;
    let ind = indent_of(prev);
    let marker = match kind {
        LineKind::Check(_) => "- [ ] ".to_string(),
        LineKind::Bullet => prev[ind..ind + 2].to_string(),
        LineKind::Quote => "> ".to_string(),
        LineKind::Numbered => {
            let n: u64 = prev[ind..]
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect::<String>()
                .parse()
                .ok()?;
            format!("{}. ", n + 1)
        }
        _ => return None,
    };
    if prev[byte_at(prev, pre)..].trim().is_empty() {
        // Enter on an empty item: drop its marker and stay on that line
        body.replace_range(ps..bc, "");
        return Some(body[..ps].chars().count());
    }
    let ins = if kind == LineKind::Quote {
        marker
    } else {
        format!("{}{}", " ".repeat(ind), marker)
    };
    body.insert_str(bc, &ins);
    Some(cursor + ins.chars().count())
}

/// Wraps the selection as a Markdown link, "[text](https://)", with the
/// cursor where the address goes (or inside the brackets when nothing was
/// selected). Returns the new cursor.
pub(super) fn apply_link(body: &mut String, cursor: usize, sel_end: usize) -> usize {
    let (a, b) = (cursor.min(sel_end), cursor.max(sel_end));
    let (ba, bb) = (byte_at(body, a), byte_at(body, b));
    if a == b {
        body.insert_str(ba, "[](https://)");
        return a + 1;
    }
    body.insert_str(bb, "](https://)");
    body.insert(ba, '[');
    b + 1 + 2 + "https://".len()
}

/// `title` without the Markdown heading mark ("# ", "## " ...) in front of
/// it, or `None` when it has none. "#1 pick" keeps its "#".
pub(super) fn title_without_heading_mark(title: &str) -> Option<String> {
    let t = title.trim_start();
    let hashes = t.len() - t.trim_start_matches('#').len();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let rest = &t[hashes..];
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }
    Some(rest.trim_start().to_string())
}

/// `text` on one line, cut with "…" to fit `max_w`.
fn elided(
    p: &egui::Painter,
    text: &str,
    font: FontId,
    color: Color32,
    max_w: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font, color);
    job.wrap = egui::text::TextWrapping {
        max_width: max_w,
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('\u{2026}'),
    };
    p.layout_job(job)
}

/// The page's headings for "On this page": (level, text, line index).
pub(super) fn doc_headings(body: &str) -> Vec<(u8, String, usize)> {
    line_kinds(body)
        .into_iter()
        .zip(body.split('\n'))
        .enumerate()
        .filter_map(|(i, ((kind, _, pre), line))| match kind {
            LineKind::Heading(n) if !line[pre..].trim().is_empty() => {
                Some((n, line[pre..].trim().to_string(), i))
            }
            _ => None,
        })
        .collect()
}

// ------------------------------------------------------------ doc actions
// Shared by the Docs list, the doc header, the pages panel and the sidebar.

impl App {
    /// A page and every page under it, the page first.
    pub(super) fn doc_subtree(&self, id: u64) -> Vec<u64> {
        let mut out = vec![id];
        let mut i = 0;
        while i < out.len() {
            let cur = out[i];
            for d in self.data.docs.iter().filter(|d| d.parent == Some(cur)) {
                if !out.contains(&d.id) {
                    out.push(d.id);
                }
            }
            i += 1;
        }
        out
    }

    /// Copies a page with all its sub pages, right after the original;
    /// returns the copy's id.
    pub(super) fn duplicate_doc(&mut self, id: u64) -> Option<u64> {
        let ids = self.doc_subtree(id);
        let olds: Vec<Doc> = ids
            .iter()
            .filter_map(|i| self.data.docs.iter().find(|d| d.id == *i).cloned())
            .collect();
        if olds.is_empty() {
            return None;
        }
        let now = now_ts();
        let mut map: HashMap<u64, u64> = HashMap::new();
        for d in &olds {
            map.insert(d.id, self.data.new_id());
        }
        let copies: Vec<Doc> = olds
            .into_iter()
            .map(|mut d| {
                if d.id == id {
                    d.title = format!("{} (copy)", d.title);
                } else {
                    d.parent = d.parent.and_then(|p| map.get(&p).copied());
                }
                d.id = map[&d.id];
                d.owner = self.data.me;
                d.created = now;
                d.updated = now;
                // a copy starts unread (and the view entries' ids are the original's)
                d.views.clear();
                // and with no history of its own (the versions' ids are the original's)
                d.versions.clear();
                // nor the original's comments and reactions (their ids are
                // the original's, and they were about that doc)
                d.comments.clear();
                d.reactions.clear();
                d
            })
            .collect();
        let at = self
            .data
            .docs
            .iter()
            .position(|d| d.id == id)
            .map_or(self.data.docs.len(), |p| p + 1);
        let new_id = map[&id];
        self.data.docs.splice(at..at, copies);
        self.dirty = true;
        Some(new_id)
    }

    /// Moves a page and its sub pages to Trash as one item, so restoring
    /// brings the whole tree back.
    pub(super) fn trash_doc(&mut self, id: u64) {
        let ids = self.doc_subtree(id);
        let pages: Vec<Doc> = ids
            .iter()
            .filter_map(|i| self.data.docs.iter().find(|d| d.id == *i).cloned())
            .collect();
        let Some(root) = pages.first().cloned() else {
            return;
        };
        let tid = self.data.new_id();
        self.data.extra.trash.push(TrashItem {
            id: tid,
            kind: "Doc".into(),
            title: root.title.clone(),
            deleted: now_ts(),
            payload: serde_json::to_string(&pages).unwrap_or_default(),
        });
        self.data.docs.retain(|d| !ids.contains(&d.id));
        if self.doc_open.is_some_and(|o| ids.contains(&o)) {
            self.doc_open = root.parent;
        }
        self.dirty = true;
    }

    /// Puts a whole doc (all its pages) in another Space, or the Workspace.
    pub(super) fn move_doc_to_space(&mut self, id: u64, space: Option<u64>) {
        // a doc shared with me to view or comment, or a Space I may only
        // view: the server would put it back (the menus offer neither)
        if self.doc_level(id) < crate::sync::Level::Edit
            || space.is_some_and(|s| self.space_level(s) < crate::sync::Level::Edit)
        {
            return;
        }
        let ids = self.doc_subtree(self.doc_root(id));
        for d in self.data.docs.iter_mut().filter(|d| ids.contains(&d.id)) {
            d.space = space;
            d.updated = now_ts();
        }
        self.dirty = true;
    }

    /// Hangs a page under another page of the same doc.
    pub(super) fn move_page(&mut self, id: u64, parent: u64) {
        if self.doc_subtree(id).contains(&parent) {
            return;
        }
        if let Some(d) = self.data.docs.iter_mut().find(|d| d.id == id) {
            d.parent = Some(parent);
            d.updated = now_ts();
            self.dirty = true;
        }
    }

    /// Swaps a page with the sibling above (`up`) or below it.
    pub(super) fn shift_page(&mut self, id: u64, up: bool) {
        let Some(parent) = self.data.docs.iter().find(|d| d.id == id).map(|d| d.parent) else {
            return;
        };
        let sibs: Vec<usize> = self
            .data
            .docs
            .iter()
            .enumerate()
            .filter(|(_, d)| d.parent == parent)
            .map(|(i, _)| i)
            .collect();
        let Some(k) = sibs.iter().position(|&i| self.data.docs[i].id == id) else {
            return;
        };
        let other = if up {
            k.checked_sub(1)
        } else {
            Some(k + 1).filter(|j| *j < sibs.len())
        };
        if let Some(j) = other {
            self.data.docs.swap(sibs[k], sibs[j]);
            self.dirty = true;
        }
    }

    /// Every tag used on any doc, sorted.
    pub(super) fn doc_tags(&self) -> Vec<String> {
        let mut tags: Vec<String> = self
            .data
            .docs
            .iter()
            .flat_map(|d| d.tags.iter().cloned())
            .collect();
        tags.sort_by_key(|g| g.to_lowercase());
        tags.dedup();
        tags
    }

    /// The doc's menu (right click in the Docs list, the sidebar and the
    /// pages panel; the header's "..." button). `rename` adds a title field.
    pub(super) fn doc_menu(&mut self, ui: &mut Ui, id: u64, rename: bool) {
        // taller than the window: it scrolls instead of running off it
        crate::widgets::menu_fits(ui, |ui| self.doc_menu_items(ui, id, rename));
    }

    fn doc_menu_items(&mut self, ui: &mut Ui, id: u64, rename: bool) {
        let Some(d) = self.data.docs.iter().find(|d| d.id == id).cloned() else {
            return;
        };
        let t = self.t();
        ui.set_min_width(210.0);
        // shared with me to view or comment: only what doesn't change the
        // doc (the server would put it back), and Delete on what I made
        let can_edit = self.doc_level(id) >= crate::sync::Level::Edit;
        if rename && can_edit {
            let mut title = d.title.clone();
            let r = ui.add(
                field(&mut title)
                    .hint_text(tr("Doc name"))
                    .desired_width(190.0),
            );
            name_field(&r, "Rename doc");
            if r.changed() {
                if let Some(x) = self.data.docs.iter_mut().find(|x| x.id == id) {
                    x.title = title;
                    x.updated = now_ts();
                }
                self.dirty = true;
            }
            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                close_any(ui);
            }
            ui.separator();
        }
        // the open doc's header ⋯: it is open already
        let open_here = self.section == Section::Docs && self.doc_open == Some(id);
        if !open_here && menu_item(ui, &t, Icon::PopOut, tr("Open")).clicked() {
            self.doc_open = Some(id);
            self.section = Section::Docs;
            close_any(ui);
        }
        let key = format!("doc:{}", id);
        let starred = self.data.extra.starred.contains(&key);
        let fav_label = tr(if starred {
            "Remove from Favorites"
        } else {
            "Add to Favorites"
        });
        if menu_item(ui, &t, Icon::Star, fav_label).clicked() {
            if starred {
                self.data.extra.starred.retain(|s| s != &key);
            } else {
                self.data.extra.starred.push(key);
            }
            self.dirty = true;
            close_any(ui);
        }
        if menu_item(ui, &t, Icon::Link, tr("Copy link")).clicked() {
            self.copy_link(ui, nav::doc_link(id));
            close_any(ui);
        }
        let vr = menu_item(ui, &t, Icon::Clock, tr("Version history"));
        name_it(&vr, "Version history");
        if vr.clicked() {
            self.open_doc_versions(id);
            close_any(ui);
        }
        let er = menu_item(ui, &t, Icon::Download, tr("Export as Markdown"));
        name_it(&er, "Export as Markdown");
        if er.on_hover_text(tr("Save as a Markdown file")).clicked() {
            let msg = match self.export_doc(id) {
                Some(p) => trf!("Saved {}", p.display()),
                None => tr("Couldn't save the file").into(),
            };
            self.toast(msg);
            close_any(ui);
        }
        if can_edit {
            self.doc_edit_items(ui, &d);
        }
        if self.may_delete_doc(id) {
            ui.separator();
            if menu_item_danger(ui, &t, Icon::Trash, tr("Delete")).clicked() {
                self.trash_doc(id);
                close_any(ui);
            }
        }
    }

    /// The doc menu's rows that change the doc.
    fn doc_edit_items(&mut self, ui: &mut Ui, d: &Doc) {
        let t = self.t();
        let id = d.id;
        ui.separator();
        if menu_item(ui, &t, Icon::Copy, tr("Duplicate")).clicked() {
            if let Some(n) = self.duplicate_doc(id) {
                self.toast(tr("Doc duplicated"));
                if self.doc_open.is_some() {
                    self.doc_open = Some(n);
                }
            }
            close_any(ui);
        }
        if self.may_manage() && menu_item(ui, &t, Icon::Templates, tr("Save as template")).clicked()
        {
            if self.save_doc_as_template(id).is_some() {
                self.toast(tr("Saved as a template"));
            }
            close_any(ui);
        }
        menu_sub(ui, &t, Icon::ArrowRight, tr("Move to Space"), |ui| {
            let mut spaces: Vec<(Option<u64>, String)> =
                vec![(None, tr("Workspace (no Space)").into())];
            spaces.extend(
                self.open_spaces()
                    .iter()
                    .filter(|s| self.space_level(s.id) >= crate::sync::Level::Edit)
                    .map(|s| (Some(s.id), s.name.clone())),
            );
            for (sid, name) in spaces {
                let icon = if sid.is_some() {
                    Icon::Space
                } else {
                    Icon::Building
                };
                if menu_pick(ui, &t, Some(icon), &name, d.space == sid, "").clicked() {
                    self.move_doc_to_space(id, sid);
                    close_any(ui);
                }
            }
        });
        if d.parent.is_none() {
            self.doc_folder_sub(ui, d);
        }
        let meeting_label = tr(if d.meeting_note {
            "Unmark as Meeting Note"
        } else {
            "Mark as Meeting Note"
        });
        if menu_item(ui, &t, Icon::Notebook, meeting_label).clicked() {
            if let Some(x) = self.data.docs.iter_mut().find(|x| x.id == id) {
                x.meeting_note = !x.meeting_note;
            }
            self.dirty = true;
            close_any(ui);
        }
        let wiki_label = tr(if d.is_wiki() {
            "Unmark as Wiki"
        } else {
            "Mark as Wiki"
        });
        let wr = menu_item(ui, &t, Icon::Bookmark, wiki_label);
        name_it(
            &wr,
            if d.is_wiki() {
                "Unmark as Wiki"
            } else {
                "Mark as Wiki"
            },
        );
        if wr.clicked() {
            if let Some(x) = self.data.docs.iter_mut().find(|x| x.id == id) {
                x.wiki = Some(!x.is_wiki());
            }
            self.dirty = true;
            close_any(ui);
        }
        ui.separator();
        let (arch_icon, arch_label) = if d.archived {
            (Icon::Undo, tr("Unarchive"))
        } else {
            (Icon::Archive, tr("Archive"))
        };
        if menu_item(ui, &t, arch_icon, arch_label).clicked() {
            self.toggle_archive(id);
            close_any(ui);
        }
    }

    /// A sub page's menu in the pages panel.
    fn page_menu(&mut self, ui: &mut Ui, id: u64) {
        // taller than the window: it scrolls instead of running off it
        crate::widgets::menu_fits(ui, |ui| self.page_menu_items(ui, id));
    }

    fn page_menu_items(&mut self, ui: &mut Ui, id: u64) {
        let t = self.t();
        ui.set_min_width(200.0);
        if menu_item(ui, &t, Icon::PopOut, tr("Open")).clicked() {
            self.doc_open = Some(id);
            close_any(ui);
        }
        // shared with me to view or comment: Open, and Delete on what I made
        if self.doc_level(id) >= crate::sync::Level::Edit {
            self.page_edit_items(ui, id);
        }
        if self.may_delete_doc(id) {
            ui.separator();
            if menu_item_danger(ui, &t, Icon::Trash, tr("Delete")).clicked() {
                self.trash_doc(id);
                close_any(ui);
            }
        }
    }

    /// The sub page menu's rows that change the doc.
    fn page_edit_items(&mut self, ui: &mut Ui, id: u64) {
        let t = self.t();
        if menu_item(ui, &t, Icon::Plus, tr("Add sub page")).clicked() {
            self.add_page(id);
            close_any(ui);
        }
        if menu_item(ui, &t, Icon::Copy, tr("Duplicate")).clicked() {
            if let Some(n) = self.duplicate_doc(id) {
                self.doc_open = Some(n);
            }
            close_any(ui);
        }
        ui.separator();
        if menu_item(ui, &t, Icon::ArrowUp, tr("Move up")).clicked() {
            self.shift_page(id, true);
            close_any(ui);
        }
        if menu_item(ui, &t, Icon::ArrowDown, tr("Move down")).clicked() {
            self.shift_page(id, false);
            close_any(ui);
        }
        menu_sub(ui, &t, Icon::ArrowRight, tr("Move to"), |ui| {
            // any page of this doc that is not this page or under it
            let root = self.doc_root(id);
            let skip = self.doc_subtree(id);
            let cur = self
                .data
                .docs
                .iter()
                .find(|d| d.id == id)
                .and_then(|d| d.parent);
            let targets: Vec<(u64, String)> = self
                .doc_subtree(root)
                .into_iter()
                .filter(|p| !skip.contains(p))
                .filter_map(|p| {
                    self.data.docs.iter().find(|d| d.id == p).map(|d| {
                        (
                            p,
                            if d.title.is_empty() {
                                tr("Untitled").to_string()
                            } else {
                                d.title.clone()
                            },
                        )
                    })
                })
                .collect();
            for (p, title) in targets {
                if menu_pick(ui, &t, Some(Icon::Docs), &title, cur == Some(p), "").clicked() {
                    self.move_page(id, p);
                    close_any(ui);
                }
            }
        });
    }

    /// The doc's tags under its title: chips (click to remove) and "+ Tag".
    fn doc_tags_row(&mut self, ui: &mut Ui, idx: usize) {
        let t = self.t();
        let id = self.data.docs[idx].id;
        let tags = self.data.docs[idx].tags.clone();
        let mut remove: Option<String> = None;
        let mut add: Option<String> = None;
        ui.horizontal_wrapped(|ui| {
            for g in &tags {
                let r = chip(ui, &format!("{}  \u{00D7}", g), tag_color(g))
                    .on_hover_text(tr("Remove tag"));
                name_it(&r, &format!("Remove tag {}", g));
                if r.clicked() {
                    remove = Some(g.clone());
                }
            }
            let r = ui.add(ghost(egui::Button::new(
                RichText::new(tr("+ Tag")).small().color(t.text3),
            )));
            name_it(&r, "Add tag");
            let known: Vec<String> = self
                .doc_tags()
                .into_iter()
                .filter(|g| !tags.contains(g))
                .collect();
            popup(ui, &r, ui.id().with(("doc_tag_add", id)), 200.0, |ui| {
                let nid = egui::Id::new(("doc_tag_new", id));
                let mut s: String = ui.data(|m| m.get_temp(nid)).unwrap_or_default();
                let te = ui.add(field(&mut s).hint_text(tr("New tag")).desired_width(180.0));
                name_field(&te, "New tag");
                focus_once(ui, &te);
                if te.lost_focus()
                    && ui.input(|i| i.key_pressed(egui::Key::Enter))
                    && !s.trim().is_empty()
                {
                    add = Some(s.trim().to_string());
                    s.clear();
                    close_popup(ui);
                }
                ui.data_mut(|m| m.insert_temp(nid, s));
                for g in known {
                    if ui
                        .add(ghost(egui::Button::new(
                            RichText::new(&g).color(tag_color(&g)),
                        )))
                        .clicked()
                    {
                        add = Some(g);
                        close_popup(ui);
                    }
                }
            });
        });
        if let Some(g) = remove {
            self.data.docs[idx].tags.retain(|x| x != &g);
            self.dirty = true;
        }
        if let Some(g) = add {
            let d = &mut self.data.docs[idx];
            if !d.tags.contains(&g) {
                d.tags.push(g);
                d.updated = now_ts();
                self.dirty = true;
            }
        }
    }
}

impl App {
    /// Puts a doc's pages back from Trash. A page whose parent is gone now
    /// becomes a doc of its own, so it still shows in the Docs list.
    pub(super) fn restore_doc_pages(&mut self, pages: Vec<Doc>) {
        let ids: Vec<u64> = pages.iter().map(|d| d.id).collect();
        for mut d in pages {
            if d.parent
                .is_some_and(|p| !ids.contains(&p) && !self.data.docs.iter().any(|x| x.id == p))
            {
                d.parent = None;
            }
            if !self.data.docs.iter().any(|x| x.id == d.id) {
                self.data.docs.push(d);
            }
        }
        self.dirty = true;
    }
}

/// The open page's body this frame, for the steps that edit it.
#[derive(Clone, Copy)]
struct PageBody {
    /// The page's place in `data.docs`.
    idx: usize,
    /// The body field's id; its cursor and selection are kept under it.
    id: egui::Id,
    focused: bool,
    /// Enter was pressed for the "/" menu.
    slash_enter: bool,
}

/// Paints the marks over the hidden Markdown markers in the body field
/// `out` shows: bullets, checkboxes, quote bars and dividers. Returns where
/// the line starts whose checkbox `click` hit.
fn paint_line_marks(
    ui: &Ui,
    t: &Theme,
    out: &egui::text_edit::TextEditOutput,
    body: &str,
    click: Option<egui::Pos2>,
    marks_id: egui::Id,
) -> Option<usize> {
    let mut tick: Option<usize> = None;
    let galley = &out.galley;
    // the lines with a mark and where they start, worked out once for the
    // layout (kept with it, see `BodyMarks`)
    let marks = ui.data_mut(|m| {
        let k = m.get_temp_mut_or_default::<BodyMarks>(marks_id);
        if !k
            .galley
            .as_ref()
            .is_some_and(|g| std::sync::Arc::ptr_eq(g, galley))
        {
            *k = BodyMarks::of(galley, body);
        }
        k.lines.clone()
    });
    // where character `col` of line `i` (starting at character `start`)
    // is: the same as the galley's `pos_from_cursor(from_ccursor(..))`
    let pos = |first: Option<usize>, start: usize, col: usize| -> Rect {
        if let Some(row) = first.map(|ri| &galley.rows[ri]) {
            if col <= row.char_count_excluding_newline() {
                let x = row.x_offset(col);
                return Rect::from_min_max(pos2(x, row.min_y()), pos2(x, row.max_y()));
            }
        }
        galley.pos_from_cursor(&galley.from_ccursor(egui::text::CCursor::new(start + col)))
    };
    // only the lines in sight get their marks (a long doc's thousands of
    // bullets were painted on every frame)
    let clip = ui.clip_rect();
    for &MarkLine {
        kind,
        start,
        indent: ind,
        first,
    } in marks.iter()
    {
        let row = pos(first, start, 0);
        let row_y = row.y_range();
        let top = out.galley_pos.y + row_y.min;
        if top > clip.bottom() {
            break;
        }
        if out.galley_pos.y + row_y.max < clip.top() {
            continue;
        }
        let at = out.galley_pos + pos(first, start, ind).min.to_vec2();
        let h = row.height();
        let mid = at.y + h / 2.0;
        let p = ui.painter();
        match kind {
            LineKind::Bullet => {
                p.circle_filled(pos2(at.x + 5.0, mid), 2.6, t.text);
            }
            LineKind::Check(done) => {
                let bx = Rect::from_min_size(pos2(at.x + 2.0, mid - 7.5), vec2(15.0, 15.0));
                if done {
                    p.rect_filled(bx, 3.0, t.primary);
                    p.line_segment(
                        [
                            bx.left_center() + vec2(3.5, 0.0),
                            bx.center_bottom() + vec2(-1.0, -4.0),
                        ],
                        Stroke::new(1.8_f32, t.on_primary),
                    );
                    p.line_segment(
                        [
                            bx.center_bottom() + vec2(-1.0, -4.0),
                            bx.right_top() + vec2(-3.5, 4.0),
                        ],
                        Stroke::new(1.8_f32, t.on_primary),
                    );
                } else {
                    p.rect_stroke(
                        bx,
                        3.0,
                        Stroke::new(1.3_f32, t.text3),
                        egui::StrokeKind::Inside,
                    );
                }
                if click.is_some_and(|c| bx.expand(2.0).contains(c)) {
                    tick = Some(start);
                }
            }
            LineKind::Quote => {
                p.rect_filled(
                    Rect::from_min_size(pos2(at.x + 1.0, at.y + 1.0), vec2(3.0, h - 2.0)),
                    1.0,
                    t.border,
                );
            }
            LineKind::Divider => {
                p.hline(
                    at.x..=out.response.rect.right(),
                    mid,
                    Stroke::new(1.0_f32, t.border),
                );
            }
            _ => {}
        }
    }
    tick
}

/// The doc body's layout as last made in the editor (see its layouter):
/// the text it was made from, what else it depends on (width, the lines
/// showing their markers, the colours, the font atlas) and the layout.
#[derive(Clone, Default)]
struct BodyLayout {
    text: String,
    fonts: crate::fonts_stamp::FontsStamp,
    #[allow(clippy::type_complexity)]
    key: Option<(
        u32,
        usize,
        usize,
        (bool, Color32, Color32, Color32, Color32),
    )>,
    galley: Option<std::sync::Arc<egui::Galley>>,
}

/// The editor's kept layout of doc `doc`'s body, if any (tests).
#[cfg(test)]
pub(super) fn body_layout(ctx: &egui::Context, doc: u64) -> Option<std::sync::Arc<egui::Galley>> {
    let job_id = egui::Id::new(("doc_body", doc)).with("job");
    ctx.data(|m| m.get_temp::<BodyLayout>(job_id))
        .and_then(|k| k.galley)
}

/// A line of the doc body that gets a painted mark (bullet, checkbox,
/// quote bar, divider): its kind, its first character, where its marker
/// sits (list items may be indented) and its first row in the layout.
#[derive(Clone, Copy)]
struct MarkLine {
    kind: LineKind,
    start: usize,
    indent: usize,
    first: Option<usize>,
}

/// The lines with marks for one layout of the body (`paint_line_marks`).
#[derive(Clone, Default)]
struct BodyMarks {
    galley: Option<std::sync::Arc<egui::Galley>>,
    lines: std::sync::Arc<Vec<MarkLine>>,
}

impl BodyMarks {
    fn of(galley: &std::sync::Arc<egui::Galley>, body: &str) -> BodyMarks {
        // the first row of each line, found in one walk over the rows
        // (asking the galley for each line walks all rows before it every
        // time, which made a long doc slow to edit)
        let mut firsts: Vec<usize> = vec![];
        let mut starts_line = true;
        for (ri, row) in galley.rows.iter().enumerate() {
            if starts_line {
                firsts.push(ri);
            }
            starts_line = row.ends_with_newline;
        }
        let kinds = line_kinds(body);
        if firsts.len() != kinds.len() {
            // not one row start per line (never expected): ask the galley
            firsts.clear();
        }
        let lines = kinds
            .into_iter()
            .zip(body.split('\n'))
            .enumerate()
            .filter(|(_, ((kind, _, _), _))| {
                matches!(
                    kind,
                    LineKind::Bullet | LineKind::Check(_) | LineKind::Quote | LineKind::Divider
                )
            })
            .map(|(i, ((kind, start, _), line))| MarkLine {
                kind,
                start,
                // the mark sits at the marker
                indent: if matches!(kind, LineKind::Bullet | LineKind::Check(_)) {
                    indent_of(line)
                } else {
                    0
                },
                first: firsts.get(i).copied(),
            })
            .collect();
        BodyMarks {
            galley: Some(galley.clone()),
            lines: std::sync::Arc::new(lines),
        }
    }
}

/// Keeps the body's cursor and selection (`a`, `b`) for the next frame, and
/// opens or closes the "/" command menu: "/" typed at the start of a line
/// opens it; it stays open while a filter word is typed after it, and
/// while the menu is clicked (the click takes focus away).
fn keep_cursor(ui: &Ui, body_id: egui::Id, body: &str, has_focus: bool, a: usize, b: usize) {
    let arm_id = body_id.with("slash_at");
    let slash_sel_id = body_id.with("slash_sel");
    ui.data_mut(|m| {
        m.insert_temp(body_id.with("cursor"), a);
        m.insert_temp(body_id.with("sel"), b);
    });
    // only the characters just before the cursor are looked at (the "/"
    // and what is typed after it), not a copy of the whole body
    const BACK: usize = 26;
    let from = a.saturating_sub(BACK);
    let near: Vec<char> = body.chars().skip(from).take(a - from).collect();
    // the cursor is inside the body (the body has `a` characters at least)
    let inside = near.len() == a - from;
    let at = |i: usize| -> Option<char> {
        (i >= from && i < a)
            .then(|| near.get(i - from).copied())
            .flatten()
    };
    let slash_here =
        a > 0 && a == b && at(a - 1) == Some('/') && (a == 1 || at(a - 2) == Some('\n'));
    if has_focus {
        let prev: Option<usize> = ui.data(|m| m.get_temp(arm_id));
        let keep = prev.filter(|s| {
            a == b
                && *s > 0
                && a >= *s
                && inside
                && a - *s <= 24
                && at(*s - 1) == Some('/')
                && !(*s..a).any(|i| at(i) == Some('\n'))
        });
        let next = if slash_here { Some(a) } else { keep };
        ui.data_mut(|m| match next {
            Some(s) => {
                if prev != Some(s) && slash_here {
                    m.insert_temp(slash_sel_id, 0usize);
                }
                m.insert_temp(arm_id, s);
            }
            None => {
                m.remove::<usize>(arm_id);
                m.remove::<usize>(slash_sel_id);
            }
        });
    }
}
