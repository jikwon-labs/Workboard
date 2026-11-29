// The rows of the app's menus (a right click, a "..." button, a crumb's
// menu): a line icon, the label and, for a submenu, an arrow at the right.
// They stand in for plain egui buttons, which drew a framed box for every
// row in a popup and a bare word in a menu, with nothing to tell the rows
// apart at a glance.

use super::icons::{line_icon, line_icon_scaled};
use super::*;
use egui::{Pos2, Response};

/// How tall a menu row is.
pub(super) const ROW_H: f32 = 28.0;
/// Where a row's text starts: after the icon, which is centred at 16.
const TEXT_X: f32 = 32.0;
/// A row grows to fit its label, up to this wide; a longer name (a Space,
/// a person) is shortened with an ellipsis.
const MAX_W: f32 = 340.0;

/// A menu row with `icon` before `label`.
pub(super) fn menu_item(ui: &mut Ui, t: &Theme, icon: Icon, label: &str) -> Response {
    Row::new(Some(icon), label).show(ui, t)
}

/// A menu row with a hint at its right: a shortcut ("Cmd+K"), or where
/// something lives.
pub(super) fn menu_item_hint(
    ui: &mut Ui,
    t: &Theme,
    icon: Icon,
    label: &str,
    right: &str,
) -> Response {
    Row {
        right,
        ..Row::new(Some(icon), label)
    }
    .show(ui, t)
}

/// A menu row that deletes or removes something: its icon and label red,
/// as is its hover fill.
pub(super) fn menu_item_danger(ui: &mut Ui, t: &Theme, icon: Icon, label: &str) -> Response {
    Row {
        tone: Tone::Danger,
        ..Row::new(Some(icon), label)
    }
    .show(ui, t)
}

/// A row of a list to pick one from (a Space to move to, how often a task
/// repeats): `icon` before it when given, a tick at its right when it is
/// the one picked, otherwise `right` as a hint there.
pub(super) fn menu_pick(
    ui: &mut Ui,
    t: &Theme,
    icon: Option<Icon>,
    label: &str,
    picked: bool,
    right: &str,
) -> Response {
    Row {
        picked,
        right,
        ..Row::new(icon, label)
    }
    .show(ui, t)
}

/// `menu_pick` with something painted before the label instead of an icon
/// (a person's avatar, a status's circle, a tag's colour): `lead` gets the
/// painter and the centre of the icon's place.
pub(super) fn menu_pick_painted(
    ui: &mut Ui,
    t: &Theme,
    label: &str,
    picked: bool,
    lead: impl FnOnce(&egui::Painter, Pos2),
) -> Response {
    Row {
        picked,
        lead: Lead::Paint(Box::new(lead)),
        ..Row::new(None, label)
    }
    .show(ui, t)
}

/// A row that opens a submenu beside the menu when the pointer is over it
/// (an arrow at its right says so); `add` fills the submenu.
pub(super) fn menu_sub<R>(
    ui: &mut Ui,
    t: &Theme,
    icon: Icon,
    label: &str,
    add: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    ui.menu_drawn(
        |ui, open| {
            Row {
                sub: true,
                tone: if open { Tone::Open } else { Tone::Plain },
                ..Row::new(Some(icon), label)
            }
            .show(ui, t)
        },
        |ui| {
            tighten(ui);
            add(ui)
        },
    )
    .inner
}

/// A row with an arrow at its right like `menu_sub`'s, for a flyout the
/// caller places itself; `open` keeps it lit while the flyout shows.
pub(super) fn menu_item_arrow(
    ui: &mut Ui,
    t: &Theme,
    icon: Icon,
    label: &str,
    open: bool,
) -> Response {
    Row {
        sub: true,
        tone: if open { Tone::Open } else { Tone::Plain },
        ..Row::new(Some(icon), label)
    }
    .show(ui, t)
}

/// Rows of a menu sit close together, as in `menu_fits` (call it first in
/// a menu that is not drawn by it).
pub(super) fn tighten(ui: &mut Ui) {
    ui.spacing_mut().item_spacing.y = crate::widgets::MENU_GAP;
}

#[derive(Clone, Copy, PartialEq)]
enum Tone {
    Plain,
    /// its submenu is open: lit as under the pointer
    Open,
    Danger,
}

/// What a row shows before its label.
enum Lead<'a> {
    None,
    Icon(Icon),
    Paint(Box<dyn FnOnce(&egui::Painter, Pos2) + 'a>),
}

struct Row<'a> {
    lead: Lead<'a>,
    label: &'a str,
    tone: Tone,
    right: &'a str,
    sub: bool,
    picked: bool,
}

impl<'a> Row<'a> {
    fn new(icon: Option<Icon>, label: &'a str) -> Self {
        Row {
            lead: icon.map_or(Lead::None, Lead::Icon),
            label,
            tone: Tone::Plain,
            right: "",
            sub: false,
            picked: false,
        }
    }

    fn show(self, ui: &mut Ui, t: &Theme) -> Response {
        let enabled = ui.is_enabled();
        let (text_c, icon_c) = match self.tone {
            _ if !enabled => (t.text3, t.text3),
            Tone::Danger => (t.danger, t.danger),
            _ => (t.text, t.text2),
        };
        let font = FontId::proportional(14.0);
        let hint_font = FontId::proportional(12.0);
        let hint = (!self.right.is_empty() && !self.picked).then(|| crate::os::keys(self.right));
        let width_of = |s: &str, f: &FontId| {
            ui.painter()
                .layout_no_wrap(s.to_string(), f.clone(), text_c)
                .size()
                .x
        };
        let mut tail = 12.0;
        if let Some(h) = &hint {
            tail += width_of(h, &hint_font) + 16.0;
        }
        if self.sub {
            tail += 18.0;
        }
        if self.picked {
            tail += 22.0;
        }
        let lead = if matches!(self.lead, Lead::None) {
            12.0
        } else {
            TEXT_X
        };
        let need = (lead + width_of(self.label, &font) + tail).min(MAX_W);
        let w = crate::widgets::menu_row_width(ui, need);
        let (r, resp) = ui.allocate_exact_size(vec2(w, ROW_H), Sense::click());
        name_it(&resp, self.label);
        if !ui.is_rect_visible(r) {
            return resp;
        }
        let p = ui.painter();
        if self.tone == Tone::Open || (enabled && resp.hovered()) {
            let fill = if self.tone == Tone::Danger {
                t.danger.gamma_multiply(if t.dark { 0.18 } else { 0.1 })
            } else {
                t.hover
            };
            p.rect_filled(r, 6.0, fill);
        }
        let at = r.left_center() + vec2(16.0, 0.0);
        match self.lead {
            Lead::None => {}
            Lead::Icon(icon) => line_icon(p, icon, at, icon_c),
            Lead::Paint(paint) => paint(p, at),
        }
        p.text(
            r.left_center() + vec2(lead, 0.0),
            Align2::LEFT_CENTER,
            fit_text(p, self.label, &font, r.width() - lead - tail),
            font,
            text_c,
        );
        let mut x = r.right() - 10.0;
        if self.sub {
            let c = pos2(r.right() - 13.0, r.center().y);
            line_icon_scaled(p, Icon::ChevronRight, c, t.text3, 0.8);
            x -= 18.0;
        }
        if self.picked {
            // a drawn tick (the glyph came from the emoji font)
            let c = pos2(r.right() - 16.0, r.center().y);
            p.add(egui::Shape::line(
                vec![
                    c + vec2(-4.5, 0.3),
                    c + vec2(-1.5, 3.3),
                    c + vec2(4.8, -3.2),
                ],
                Stroke::new(1.5_f32, t.accent_text),
            ));
        }
        if let Some(h) = hint {
            p.text(
                pos2(x, r.center().y),
                Align2::RIGHT_CENTER,
                h,
                hint_font,
                t.text3,
            );
        }
        resp
    }
}
