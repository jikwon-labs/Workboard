// The AI's two pages under Home. Artifacts lists the docs the AI made: AI
// chats saved as docs, and the meeting notes the team server writes from a
// recorded huddle (`Doc::ai`). Skills are instructions the team saved for
// the AI with a name (`Extra::ai_skills`); Run asks one on the AI page as a
// new chat.

use super::*;
use crate::model::AiSkill;

/// The skill dialog's fields: a new skill (`id` None) or the one being
/// changed.
#[derive(Clone, Debug, Default)]
pub(crate) struct SkillDraft {
    pub id: Option<u64>,
    pub name: String,
    pub prompt: String,
}

/// Skills to start from on an empty Skills page: (name, instructions).
const EXAMPLES: [(&str, &str); 3] = [
    (
        "Weekly report",
        "Write a short report of this week: what the team finished, what is in progress and what is overdue, grouped by person.",
    ),
    (
        "Standup notes",
        "From my tasks and messages, list what I finished yesterday, what I'm doing today and anything blocking me.",
    ),
    (
        "Catch me up",
        "Sum up the important messages and decisions of the last two days in the channels I'm in.",
    ),
];

impl App {
    // ------------------------------------------------------------ artifacts

    /// The docs the Artifacts page lists: made by the AI and open to me,
    /// newest first.
    pub(in crate::app) fn artifacts(&self) -> Vec<&Doc> {
        let mut v: Vec<&Doc> = self
            .data
            .docs
            .iter()
            .filter(|d| !d.ai.is_empty() && self.doc_shown(d))
            .collect();
        v.sort_by_key(|d| std::cmp::Reverse(d.created));
        v
    }

    /// The Artifacts page: what the AI made, a row per doc that opens it.
    pub(in crate::app) fn artifacts_page(&mut self, ui: &mut Ui) {
        let t = self.t();
        self.page_bar(ui, "Artifacts", |s, ui| {
            let tt = s.t();
            if icon_button(
                ui,
                &tt,
                Icon::Sparkle,
                tr("New AI chat"),
                "New AI chat",
                true,
            )
            .clicked()
            {
                s.ai_open_chat(None);
            }
        });
        let rows: Vec<(u64, String, String, bool, String, i64)> = self
            .artifacts()
            .into_iter()
            .map(|d| {
                let owner = self
                    .data
                    .member(d.owner)
                    .map_or(String::new(), |m| m.shown().to_string());
                (
                    d.id,
                    d.title.clone(),
                    d.ai.clone(),
                    d.private,
                    owner,
                    d.created,
                )
            })
            .collect();
        let mut open = None;
        egui::ScrollArea::vertical()
            .id_salt("artifacts")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let (pad, cw) = column(ui);
                ui.add_space(18.0);
                self.ai_page_intro(
                    ui,
                    &t,
                    pad,
                    cw,
                    tr("What the AI made in this workspace: AI chats saved as docs, and meeting notes from recorded huddles. Only the ones you can open are here."),
                );
                if rows.is_empty() {
                    empty_state(
                        ui,
                        &t,
                        Icon::Heart,
                        tr("Nothing made by AI yet"),
                        tr("Save an AI chat as a doc, or record a huddle, and what the AI made shows here."),
                    );
                    return;
                }
                for (id, title, ai, private, owner, created) in &rows {
                    let r = row_rect(ui, pad, cw, 64.0);
                    let resp = ui.interact(r, ui.id().with(("artifact", id)), Sense::click());
                    name_it(&resp, &format!("Artifact {}", title));
                    row_card(ui, &t, r, resp.hovered());
                    let tile = Rect::from_center_size(
                        pos2(r.left() + 32.0, r.center().y),
                        vec2(32.0, 32.0),
                    );
                    gradient_square(ui.painter(), tile, 9.0);
                    line_icon(
                        ui.painter(),
                        if ai == "notes" {
                            Icon::Phone
                        } else {
                            Icon::Docs
                        },
                        tile.center(),
                        Color32::WHITE,
                    );
                    let x = r.left() + 60.0;
                    let room = r.right() - x - 16.0;
                    let title = if title.trim().is_empty() {
                        tr("Untitled")
                    } else {
                        title.as_str()
                    };
                    paint_fit(
                        ui,
                        pos2(x, r.top() + 22.0),
                        Align2::LEFT_CENTER,
                        title,
                        FontId::proportional(14.5),
                        t.text,
                        room,
                    );
                    let what = if ai == "notes" {
                        tr("Meeting notes from a huddle")
                    } else {
                        tr("From an AI chat")
                    };
                    let mut parts = vec![what.to_string()];
                    if !owner.is_empty() {
                        parts.push(owner.clone());
                    }
                    parts.push(fmt_ago(*created));
                    if *private {
                        parts.push(tr("Private").to_string());
                    }
                    paint_fit(
                        ui,
                        pos2(x, r.top() + 43.0),
                        Align2::LEFT_CENTER,
                        &parts.join(" \u{2022} "),
                        FontId::proportional(12.0),
                        t.text3,
                        room,
                    );
                    if resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if resp.clicked() {
                        open = Some(*id);
                    }
                    ui.add_space(8.0);
                }
                ui.add_space(20.0);
            });
        if let Some(id) = open {
            self.open_task = None;
            self.section = Section::Docs;
            self.doc_open = Some(id);
            // read first, its links ready to click, as a chat saved as a doc
            self.doc_preview = true;
        }
    }

    // --------------------------------------------------------------- skills

    /// Whether I may change or delete skill `s`: who made it, and on a
    /// team server its owners and admins (alone or in a shared folder,
    /// everyone).
    fn can_change_skill(&self, s: &AiSkill) -> bool {
        s.by == self.data.me || !self.on_server() || self.sync_rt.role.is_some_and(|r| r.manages())
    }

    /// Asks skill `id` on the AI page, as a new chat. Without the AI it
    /// waits in the box there, where the page says how to turn AI on.
    pub(in crate::app) fn run_skill(&mut self, id: u64) {
        let Some(prompt) = self
            .data
            .extra
            .ai_skills
            .iter()
            .find(|s| s.id == id)
            .map(|s| s.prompt.clone())
        else {
            return;
        };
        self.ai_open_chat(None);
        if self.ai_offered() {
            self.ai_ask_question(prompt);
        } else {
            self.ai.draft = prompt;
        }
    }

    /// The Skills page: the team's saved instructions, each with Run, and
    /// for who may change it, Edit and Delete.
    pub(in crate::app) fn skills_page(&mut self, ui: &mut Ui) {
        let t = self.t();
        let offered = self.ai_offered();
        self.page_bar(ui, "Skills", |s, ui| {
            let tt = s.t();
            if primary_button(ui, &tt, tr("New skill")).clicked() {
                s.modal = Some(Modal::AiSkill(SkillDraft::default()));
            }
        });
        let mut skills: Vec<(AiSkill, bool, String)> = self
            .data
            .extra
            .ai_skills
            .iter()
            .map(|s| {
                let by = self
                    .data
                    .member(s.by)
                    .map_or(String::new(), |m| m.shown().to_string());
                (s.clone(), self.can_change_skill(s), by)
            })
            .collect();
        skills.sort_by_key(|(s, ..)| s.name.to_lowercase());
        let mut run = None;
        let mut edit = None;
        let mut delete = None;
        let mut start = None;
        egui::ScrollArea::vertical()
            .id_salt("skills")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let (pad, cw) = column(ui);
                ui.add_space(18.0);
                self.ai_page_intro(
                    ui,
                    &t,
                    pad,
                    cw,
                    tr("Save instructions you give the AI often, and run them with a click. Everyone in this workspace can use them, and each answer uses only what the person running it can see."),
                );
                if !offered {
                    let note = self.ai_note(false);
                    ui.horizontal(|ui| {
                        ui.add_space(pad);
                        ui.vertical(|ui| {
                            ui.set_width(cw);
                            ui.add(
                                egui::Label::new(RichText::new(note).size(13.0).color(t.text3))
                                    .wrap(),
                            );
                        });
                    });
                    ui.add_space(12.0);
                }
                if skills.is_empty() {
                    empty_state(
                        ui,
                        &t,
                        Icon::Bolt,
                        tr("No skills yet"),
                        tr("Start with one your team asks for again and again:"),
                    );
                    ui.add_space(12.0);
                    for (name, prompt) in EXAMPLES {
                        let r = row_rect(ui, pad, cw, 52.0);
                        let resp = ui.interact(r, ui.id().with(("example", name)), Sense::click());
                        name_it(&resp, &format!("Example skill {}", name));
                        row_card(ui, &t, r, resp.hovered());
                        let ic = pos2(r.left() + 26.0, r.center().y);
                        ui.painter().circle_filled(ic, 14.0, t.accent_bg);
                        line_icon(ui.painter(), Icon::Plus, ic, AI_VIOLET);
                        paint_fit(
                            ui,
                            pos2(r.left() + 50.0, r.center().y),
                            Align2::LEFT_CENTER,
                            tr(name),
                            FontId::proportional(14.0),
                            t.text,
                            r.width() - 66.0,
                        );
                        if resp.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if resp.clicked() {
                            start = Some(SkillDraft {
                                id: None,
                                name: tr(name).to_string(),
                                prompt: tr(prompt).to_string(),
                            });
                        }
                        ui.add_space(8.0);
                    }
                    return;
                }
                for (s, can, by) in &skills {
                    let r = row_rect(ui, pad, cw, 74.0);
                    let resp = ui.interact(r, ui.id().with(("skill", s.id)), Sense::click());
                    name_it(&resp, &format!("Skill {}", s.name));
                    row_card(ui, &t, r, resp.hovered());
                    // the buttons at the right, then the words in what is
                    // left; Run stands in the same place on every row
                    let br = Rect::from_min_max(
                        pos2(r.right() - 150.0 - 12.0, r.top()),
                        pos2(r.right() - 12.0, r.bottom()),
                    );
                    ui.scope_builder(
                        egui::UiBuilder::new()
                            .max_rect(br)
                            .layout(Layout::right_to_left(Align::Center)),
                        |ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            if *can {
                                if icon_button(ui, &t, Icon::Trash, "", "Delete skill", false)
                                    .on_hover_text(tr("Delete skill"))
                                    .clicked()
                                {
                                    delete = Some((s.id, s.name.clone()));
                                }
                                if icon_button(ui, &t, Icon::Edit, "", "Edit skill", false)
                                    .on_hover_text(tr("Edit skill"))
                                    .clicked()
                                {
                                    edit = Some(s.clone());
                                }
                            } else {
                                // where Edit and Delete are on the rows I may change
                                ui.allocate_exact_size(
                                    vec2(28.0 * 2.0 + 4.0, crate::widgets::CONTROL_H),
                                    Sense::hover(),
                                );
                            }
                            let b = ui.add_enabled_ui(offered, |ui| {
                                icon_button(
                                    ui,
                                    &t,
                                    Icon::Play,
                                    tr("Run"),
                                    &format!("Run {}", s.name),
                                    true,
                                )
                            });
                            let b = b.inner.on_disabled_hover_text(tr(
                                "Skills run once AI is turned on in this workspace.",
                            ));
                            if b.clicked() {
                                run = Some(s.id);
                            }
                        },
                    );
                    let x = r.left() + 16.0;
                    let room = br.left() - x - 8.0;
                    paint_fit(
                        ui,
                        pos2(x, r.top() + 20.0),
                        Align2::LEFT_CENTER,
                        &s.name,
                        FontId::proportional(14.5),
                        t.text,
                        room,
                    );
                    let one_line = s.prompt.split_whitespace().collect::<Vec<_>>().join(" ");
                    paint_fit(
                        ui,
                        pos2(x, r.top() + 39.0),
                        Align2::LEFT_CENTER,
                        &one_line,
                        FontId::proportional(13.0),
                        t.text2,
                        room,
                    );
                    if !by.is_empty() {
                        paint_fit(
                            ui,
                            pos2(x, r.top() + 57.0),
                            Align2::LEFT_CENTER,
                            &trf!("Added by {}", by),
                            FontId::proportional(11.5),
                            t.text3,
                            room,
                        );
                    }
                    // the whole instruction on hover; a click changes it
                    let resp = resp.on_hover_text(s.prompt.as_str());
                    if resp.clicked() && *can {
                        edit = Some(s.clone());
                    }
                    ui.add_space(8.0);
                }
                ui.add_space(20.0);
            });
        if let Some(id) = run {
            self.run_skill(id);
        }
        if let Some(s) = edit {
            self.modal = Some(Modal::AiSkill(SkillDraft {
                id: Some(s.id),
                name: s.name,
                prompt: s.prompt,
            }));
        }
        if let Some((id, name)) = delete {
            self.modal = Some(Modal::ConfirmRemove {
                kind: "ai_skill",
                id,
                name,
            });
        }
        if let Some(d) = start {
            self.modal = Some(Modal::AiSkill(d));
        }
    }

    /// The New skill / Edit skill dialog. Returns true when it should close.
    pub(in crate::app) fn skill_body(
        &mut self,
        ui: &mut Ui,
        t: &Theme,
        d: &mut SkillDraft,
    ) -> bool {
        let mut close = false;
        ui.label(
            RichText::new(tr(
                "Running a skill asks the AI these instructions on the AI page, as a new chat.",
            ))
            .color(t.text2),
        );
        ui.add_space(10.0);
        field_label(ui, t, tr("Name"));
        let r = ui.add(
            field(&mut d.name)
                .hint_text(tr("Weekly report"))
                .desired_width(f32::INFINITY),
        );
        name_field(&r, "Skill name");
        focus_once(ui, &r);
        ui.add_space(8.0);
        field_label(ui, t, tr("Instructions"));
        let r = ui.add(
            field_multi(&mut d.prompt)
                .hint_text(tr("What should the AI do? For example: list what the team finished this week, by person."))
                .desired_rows(5)
                .desired_width(f32::INFINITY),
        );
        name_field(&r, "Skill instructions");
        let ok = !d.name.trim().is_empty() && !d.prompt.trim().is_empty();
        let label = if d.id.is_some() {
            tr("Save")
        } else {
            tr("Create skill")
        };
        let (save, cancel) = dialog_footer(ui, t, label, ok);
        close |= cancel;
        if save && ok {
            let name = d.name.trim().to_string();
            let prompt = d.prompt.trim().to_string();
            match d
                .id
                .and_then(|id| self.data.extra.ai_skills.iter_mut().find(|s| s.id == id))
            {
                Some(s) => {
                    s.name = name;
                    s.prompt = prompt;
                }
                None => {
                    let id = self.data.new_id();
                    self.data.extra.ai_skills.push(AiSkill {
                        id,
                        name,
                        prompt,
                        by: self.data.me,
                        created: crate::model::now_ts(),
                    });
                }
            }
            self.dirty = true;
            close = true;
        }
        close
    }

    /// Deletes skill `id` for everyone, once confirmed.
    pub(in crate::app) fn delete_skill(&mut self, id: u64) {
        let before = self.data.extra.ai_skills.len();
        self.data.extra.ai_skills.retain(|s| s.id != id);
        if self.data.extra.ai_skills.len() != before {
            self.dirty = true;
        }
    }

    /// The line under a page's bar that says what the page is for.
    fn ai_page_intro(&self, ui: &mut Ui, t: &Theme, pad: f32, cw: f32, text: &str) {
        ui.horizontal(|ui| {
            ui.add_space(pad);
            ui.vertical(|ui| {
                ui.set_width(cw);
                ui.add(egui::Label::new(RichText::new(text).size(13.5).color(t.text2)).wrap());
            });
        });
        ui.add_space(16.0);
    }
}

/// The page's centred column: (left margin, width).
fn column(ui: &Ui) -> (f32, f32) {
    let w = ui.available_width();
    let cw = (w - 32.0).clamp(240.0, 760.0);
    (((w - cw) / 2.0).max(0.0), cw)
}

/// Room for a row of the column, `h` tall.
fn row_rect(ui: &mut Ui, pad: f32, cw: f32, h: f32) -> Rect {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    Rect::from_min_size(pos2(r.left() + pad, r.top()), vec2(cw, h))
}

/// A row's card: outlined, filled on hover.
fn row_card(ui: &Ui, t: &Theme, r: Rect, hovered: bool) {
    ui.painter()
        .rect_filled(r, 10.0, if hovered { t.hover } else { t.card });
    ui.painter().rect_stroke(
        r,
        10.0,
        Stroke::new(1.0_f32, t.border),
        egui::StrokeKind::Inside,
    );
}

/// An empty page's picture, title and line.
fn empty_state(ui: &mut Ui, t: &Theme, icon: Icon, title: &str, line: &str) {
    ui.add_space(36.0);
    ui.vertical_centered(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(56.0, 56.0), Sense::hover());
        ui.painter().rect_stroke(
            r.shrink(2.0),
            14.0,
            Stroke::new(1.5_f32, t.border),
            egui::StrokeKind::Inside,
        );
        line_icon_scaled(ui.painter(), icon, r.center(), t.text2, 1.5);
        ui.add_space(10.0);
        ui.label(RichText::new(title).size(17.0).color(t.text));
        ui.add_space(4.0);
        ui.add(
            egui::Label::new(RichText::new(line).size(13.5).color(t.text2))
                .wrap()
                .halign(Align::Center),
        );
    });
}
