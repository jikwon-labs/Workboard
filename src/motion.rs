//! Short movements that keep the app from looking still: hover fills that
//! fade, a switch knob that slides, a page or panel that rises into place
//! as it opens and slides away as it closes. egui draws each frame from the
//! state of that moment, so anything that should move between two states
//! has to be eased here.
//!
//! Off in tests and `--screenshot` runs (they read the picture of one
//! frame), and when the system asks for reduced motion.

use egui::{epaint::ClippedShape, Color32, Id, Rect, Response, Ui, Vec2};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

static ON: AtomicBool = AtomicBool::new(!cfg!(test));

/// How long a hover fill takes to come and go.
pub const HOVER: f32 = 0.12;
/// How long a page, panel or popup takes to settle in.
pub const ENTER: f32 = 0.22;
/// How long a switch knob or a tick takes to move.
pub const TOGGLE: f32 = 0.16;

pub fn set_enabled(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

pub fn enabled() -> bool {
    ON.load(Ordering::Relaxed)
}

/// Fast at first, gentle at the end, like the system's own animations.
pub fn ease_out(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u
}

/// How far the pointer has come onto `resp`, from 0 (away) to 1 (on it or
/// pressing it), eased in both directions.
pub fn hover(resp: &Response) -> f32 {
    let on = resp.enabled() && (resp.hovered() || resp.is_pointer_button_down_on());
    if !enabled() {
        return if on { 1.0 } else { 0.0 };
    }
    resp.ctx
        .animate_bool_with_time(resp.id.with("wb_hover"), on, HOVER)
}

/// `fill` as strong as the pointer is on `resp`: transparent away from it,
/// fading in and out. A press makes it half as strong again.
pub fn hover_fill(resp: &Response, fill: Color32) -> Option<Color32> {
    let k = hover(resp);
    if k <= 0.0 {
        return None;
    }
    let fill = if resp.is_pointer_button_down_on() {
        fill.gamma_multiply(1.5)
    } else {
        fill
    };
    Some(fill.gamma_multiply(k))
}

/// `on` as a number from 0 to 1 that slides over `secs` when it changes.
pub fn toggle(ctx: &egui::Context, id: Id, on: bool, secs: f32) -> f32 {
    if !enabled() {
        return if on { 1.0 } else { 0.0 };
    }
    ctx.animate_bool_with_time_and_easing(id, on, secs, egui::emath::easing::cubic_out)
}

/// From 0 to 1 (eased) over `secs` since what is shown under `id` came up:
/// since `key` changed, or since it is shown again after a pass without it
/// (a panel that opens). 1 in the app's first passes, so nothing moves as
/// the window comes up.
pub fn since_change(ctx: &egui::Context, id: Id, key: u64, secs: f32) -> f32 {
    if !enabled() {
        return 1.0;
    }
    let now = ctx.input(|i| i.time);
    let pass = ctx.cumulative_pass_nr();
    let start = ctx.data_mut(|d| {
        let start = match d.get_temp::<(u64, u64, f64)>(id) {
            Some((k, seen, start)) if k == key && seen + 1 >= pass => start,
            _ if pass < 3 => f64::NEG_INFINITY,
            _ => now,
        };
        d.insert_temp(id, (key, pass, start));
        start
    });
    let t = ((now - start) as f32 / secs).clamp(0.0, 1.0);
    if t < 1.0 {
        ctx.request_repaint();
    }
    ease_out(t)
}

/// What `add` paints moves into place by `from` (it starts that far off)
/// and fades in, over `ENTER` after it comes up (`since_change`): a new
/// page, a panel that opens. Only the picture moves; clicks land where
/// things will settle.
pub fn enter<R>(ui: &mut Ui, id: Id, key: u64, from: Vec2, add: impl FnOnce(&mut Ui) -> R) -> R {
    let t = since_change(ui.ctx(), id, key, ENTER);
    let layer = ui.layer_id();
    let start = ui.ctx().graphics_mut(|g| g.entry(layer).next_idx().0);
    let out = add(ui);
    if t < 1.0 {
        move_shapes(ui.ctx(), layer, start, from * (1.0 - t), t);
    }
    out
}

/// What a panel painted in the last pass it was shown, kept by `kept` so
/// `leave` can slide that picture away once the panel is gone.
#[derive(Clone)]
struct Kept {
    shapes: Arc<Vec<ClippedShape>>,
    viewport: egui::ViewportId,
    /// The last pass the panel was shown in, and the pass `shapes` were
    /// copied in.
    pass: u64,
    copied: u64,
    /// How many shapes the panel painted when they were copied, and the
    /// font atlas their text points into (`copy_due`).
    count: usize,
    fonts: crate::fonts_stamp::FontsStamp,
}

/// Passes a kept picture is used for at most before it is copied again
/// (see `copy_due`).
const KEEP_PASSES: u64 = 30;

/// Whether `kept` copies what the panel painted in this pass. A panel
/// closes on a click or a key (or an action from the accessibility
/// tree), in the pass that takes it: only then is a fresh picture needed,
/// and copying every shape of a busy panel on every other frame (each
/// hover, each animation step) cost more than drawing it. Copied too when
/// there's none from the pass before, when the panel painted another
/// number of shapes (what it shows changed: a message came or went, a
/// picture finished loading), and now and then, so a panel closed some
/// other way (its message deleted elsewhere) slides away as it looked.
/// And when egui made its font atlas anew: the kept text points into the
/// old one.
fn copy_due(
    ctx: &egui::Context,
    old: Option<&Kept>,
    count: usize,
    fonts: &crate::fonts_stamp::FontsStamp,
) -> bool {
    let pass = ctx.cumulative_pass_nr();
    let Some(k) = old else {
        return true;
    };
    if k.pass + 1 < pass
        || k.copied + KEEP_PASSES <= pass
        || k.viewport != ctx.viewport_id()
        || k.count != count
        || k.fonts != *fonts
    {
        return true;
    }
    ctx.input(|i| {
        i.events.iter().any(|e| {
            !matches!(
                e,
                egui::Event::PointerMoved(_)
                    | egui::Event::MouseMoved(_)
                    | egui::Event::PointerGone
                    | egui::Event::MouseWheel { .. }
                    | egui::Event::Zoom(_)
                    | egui::Event::WindowFocused(_)
            )
        })
    })
}

/// A picture sliding away (`leave`): when it set off and which way.
#[derive(Clone)]
struct Leaving {
    shapes: Arc<Vec<ClippedShape>>,
    viewport: egui::ViewportId,
    start: f64,
    to: Vec2,
}

fn leaving_id() -> Id {
    Id::new("wb_motion_leaving")
}

/// Shows `add` as usual and keeps a copy of what it paints under `id`, for
/// `leave` (nothing is kept while motion is off).
pub fn kept<R>(ui: &mut Ui, id: Id, add: impl FnOnce(&mut Ui) -> R) -> R {
    if !enabled() {
        return add(ui);
    }
    let layer = ui.layer_id();
    let start = ui.ctx().graphics_mut(|g| g.entry(layer).next_idx().0);
    let out = add(ui);
    let ctx = ui.ctx().clone();
    let pass = ctx.cumulative_pass_nr();
    let old = ctx.data(|d| d.get_temp::<Kept>(id));
    let count = ctx.graphics_mut(|g| g.entry(layer).next_idx().0) - start;
    let fonts = crate::fonts_stamp::FontsStamp::now(&ctx);
    let kept = match old {
        Some(k) if !copy_due(&ctx, Some(&k), count, &fonts) => Kept { pass, ..k },
        _ => {
            let shapes: Vec<ClippedShape> =
                ctx.graphics_mut(|g| g.entry(layer).all_entries().skip(start).cloned().collect());
            Kept {
                shapes: Arc::new(shapes),
                viewport: ctx.viewport_id(),
                pass,
                copied: pass,
                count,
                fonts,
            }
        }
    };
    ctx.data_mut(|d| d.insert_temp(id, kept));
    out
}

/// The panel kept under `id` (`kept`) is closing: what it showed last
/// slides `to` and fades out over `ENTER`, over whatever takes its place,
/// without taking clicks. Nothing happens if it wasn't on screen just now.
pub fn leave(ctx: &egui::Context, id: Id, to: Vec2) {
    if !enabled() {
        return;
    }
    let pass = ctx.cumulative_pass_nr();
    let Some(k) = ctx.data_mut(|d| {
        let k = d.get_temp::<Kept>(id);
        d.remove::<Kept>(id);
        k
    }) else {
        return;
    };
    if k.pass + 1 < pass {
        return;
    }
    let now = ctx.input(|i| i.time);
    ctx.data_mut(|d| {
        let list = d.get_temp_mut_or_default::<Vec<Leaving>>(leaving_id());
        list.push(Leaving {
            shapes: k.shapes,
            viewport: k.viewport,
            start: now,
            to,
        });
    });
    ctx.request_repaint();
}

/// Closes asked for where there's no `egui::Context` at hand (`leave_soon`).
static SOON: std::sync::Mutex<Vec<(Id, Vec2)>> = std::sync::Mutex::new(Vec::new());

/// `leave`, from code that has no `egui::Context`: it starts at the next
/// `paint_leaving`, which comes before the panel would be drawn again.
pub fn leave_soon(id: Id, to: Vec2) {
    if enabled() {
        SOON.lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((id, to));
    }
}

/// Paints the pictures sliding away (`leave`); call once a pass, before the
/// panels are drawn.
pub fn paint_leaving(ctx: &egui::Context) {
    let soon = std::mem::take(&mut *SOON.lock().unwrap_or_else(|e| e.into_inner()));
    for (id, to) in soon {
        leave(ctx, id, to);
    }
    let list = ctx.data(|d| d.get_temp::<Vec<Leaving>>(leaving_id()));
    let Some(list) = list.filter(|l| !l.is_empty()) else {
        return;
    };
    let now = ctx.input(|i| i.time);
    let here = ctx.viewport_id();
    let layer = egui::LayerId::new(egui::Order::Middle, leaving_id());
    let mut left = vec![];
    for l in list {
        let t = ((now - l.start) as f32 / ENTER).clamp(0.0, 1.0);
        if t >= 1.0 {
            continue;
        }
        if l.viewport == here {
            let k = ease_out(t);
            let by = l.to * k;
            let opacity = 1.0 - k;
            ctx.graphics_mut(|g| {
                let list = g.entry(layer);
                for c in l.shapes.iter() {
                    let mut shape = c.shape.clone();
                    shape.translate(by);
                    egui::epaint::shape_transform::adjust_colors(&mut shape, move |c| {
                        if *c != Color32::PLACEHOLDER {
                            *c = c.gamma_multiply(opacity);
                        }
                    });
                    list.add(c.clip_rect.translate(by), shape);
                }
            });
        }
        left.push(l);
    }
    if !left.is_empty() {
        ctx.request_repaint();
    }
    ctx.data_mut(|d| d.insert_temp(leaving_id(), left));
}

/// Moves the shapes from `start` on in `layer` by `by` and fades them to
/// `opacity`.
fn move_shapes(ctx: &egui::Context, layer: egui::LayerId, start: usize, by: Vec2, opacity: f32) {
    let opacity = opacity.clamp(0.0, 1.0);
    ctx.graphics_mut(|g| {
        let list = g.entry(layer).shapes_mut();
        for clipped in list.iter_mut().skip(start) {
            if by != Vec2::ZERO {
                clipped.shape.translate(by);
            }
            if opacity < 1.0 {
                egui::epaint::shape_transform::adjust_colors(&mut clipped.shape, move |c| {
                    if *c != Color32::PLACEHOLDER {
                        *c = c.gamma_multiply(opacity);
                    }
                });
            }
        }
    });
}

/// A rectangle that glides to `target` over `secs` when it changes (eased):
/// the line under the chosen tab moving to the new one.
pub fn glide_rect(ctx: &egui::Context, id: Id, target: Rect, secs: f32) -> Rect {
    if !enabled() {
        return target;
    }
    let now = ctx.input(|i| i.time);
    // (where it set off from, where it is going, when it set off)
    let (from, to, start) = ctx.data_mut(|d| {
        let mut st =
            d.get_temp::<(Rect, Rect, f64)>(id)
                .unwrap_or((target, target, f64::NEG_INFINITY));
        if st.1 != target {
            let t = ease_out(((now - st.2) as f32 / secs).clamp(0.0, 1.0));
            let here = lerp_rect(st.0, st.1, t);
            st = (here, target, now);
        }
        d.insert_temp(id, st);
        st
    });
    let t = ((now - start) as f32 / secs).clamp(0.0, 1.0);
    if t < 1.0 {
        ctx.request_repaint();
    }
    lerp_rect(from, to, ease_out(t))
}

fn lerp_rect(a: Rect, b: Rect, t: f32) -> Rect {
    Rect::from_min_max(a.min + (b.min - a.min) * t, a.max + (b.max - a.max) * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ease_out_starts_fast_and_ends_at_one() {
        assert_eq!(ease_out(0.0), 0.0);
        assert_eq!(ease_out(1.0), 1.0);
        assert!(ease_out(0.5) > 0.8);
        assert_eq!(ease_out(2.0), 1.0);
    }

    #[test]
    fn off_in_tests_so_frames_show_the_final_state() {
        assert!(!enabled());
        let ctx = egui::Context::default();
        assert_eq!(since_change(&ctx, Id::new("x"), 1, ENTER), 1.0);
        assert_eq!(since_change(&ctx, Id::new("x"), 2, ENTER), 1.0);
        assert_eq!(toggle(&ctx, Id::new("y"), true, TOGGLE), 1.0);
    }

    #[test]
    fn a_panels_picture_is_copied_when_a_click_or_key_could_close_it() {
        let ctx = egui::Context::default();
        let run = |events: Vec<egui::Event>| {
            let mut due = false;
            let _ = ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    let pass = ctx.cumulative_pass_nr();
                    let fonts = crate::fonts_stamp::FontsStamp::now(ctx);
                    let k = Kept {
                        shapes: Arc::new(vec![]),
                        viewport: ctx.viewport_id(),
                        pass: pass.saturating_sub(1),
                        copied: pass.saturating_sub(1),
                        count: 5,
                        fonts: fonts.clone(),
                    };
                    let due_now = |k: &Kept| copy_due(ctx, Some(k), 5, &fonts);
                    due = due_now(&k);
                    assert!(copy_due(ctx, None, 5, &fonts), "none kept yet");
                    let old = Kept {
                        copied: 0,
                        ..k.clone()
                    };
                    if pass >= KEEP_PASSES {
                        assert!(due_now(&old), "kept too long");
                    }
                    let away = Kept {
                        pass: 0,
                        ..k.clone()
                    };
                    if pass > 1 {
                        assert!(due_now(&away), "not shown just now");
                    }
                    // what the panel shows changed without a click (a
                    // teammate's message came or went)
                    assert!(copy_due(ctx, Some(&k), 6, &fonts), "other content");
                    let other_atlas = Kept {
                        fonts: Default::default(),
                        ..k
                    };
                    assert!(due_now(&other_atlas), "a new font atlas");
                },
            );
            due
        };
        for _ in 0..3 {
            run(vec![]);
        }
        assert!(!run(vec![]), "nothing happened: the picture from before");
        assert!(!run(vec![egui::Event::PointerMoved(egui::pos2(1.0, 1.0))]));
        assert!(run(vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        }]));
        assert!(run(vec![egui::Event::PointerButton {
            pos: egui::pos2(1.0, 1.0),
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: Default::default(),
        }]));
    }

    #[test]
    fn a_closing_panel_leaves_nothing_behind_while_motion_is_off() {
        let ctx = egui::Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                kept(ui, Id::new("p"), |ui| ui.label("hello"));
            });
            leave(ctx, Id::new("p"), Vec2::new(28.0, 0.0));
            paint_leaving(ctx);
        });
        assert!(ctx
            .data(|d| d.get_temp::<Vec<Leaving>>(leaving_id()))
            .is_none());
    }
}
