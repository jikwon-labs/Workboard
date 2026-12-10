// Quick add from anywhere: a shortcut pressed in any app brings Workboard
// forward with Create Task open and ready to type; once the task is added
// (or Esc), the app steps back and the app used before is in front again.
// The keys are this computer's own (Settings > Keyboard shortcuts); the
// system side is src/hotkey.rs.

use super::*;
use crate::hotkey::{Problem, Setting, Shortcut};

#[derive(Default)]
pub(super) struct QuickAddKey {
    started: bool,
    pub(super) setting: Setting,
    /// Why the last shortcut asked for isn't in use, and which one it was.
    pub(super) problem: Option<(Problem, Shortcut)>,
    /// Waiting for the new keys to be pressed.
    pub(super) recording: bool,
    /// Create Task was opened by the shortcut from another app: go back
    /// there once it closes.
    pub(super) summoned: bool,
}

impl App {
    /// Once a frame, before the app's own shortcuts: start listening, take
    /// keys being recorded, and open (or step back from) quick add.
    pub(super) fn quick_add_key_tick(&mut self, ctx: &egui::Context) {
        if !crate::hotkey::SUPPORTED {
            return;
        }
        if !self.quick_add_key.started {
            self.quick_add_key.started = true;
            if self.persist {
                self.quick_add_key.setting = Setting::load();
            }
            crate::hotkey::wake(ctx);
            self.apply_quick_add_key();
        }
        if self.quick_add_key.recording {
            self.record_quick_add_key(ctx);
        }
        if let Some(front) = crate::hotkey::take() {
            if self.login.is_some() {
                return;
            }
            crate::hotkey::bring_forward();
            ctx.send_viewport_cmd_to(
                egui::ViewportId::ROOT,
                egui::ViewportCommand::Minimized(false),
            );
            ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
            if self.quick_add.is_none() {
                self.open_quick_add(None);
                self.quick_add_key.summoned = self.quick_add.is_some() && !front;
            }
        } else if self.quick_add_key.summoned && self.quick_add.is_none() {
            self.quick_add_key.summoned = false;
            crate::hotkey::go_back();
        }
    }

    /// Give the system the shortcut as set now (none while off or while
    /// new keys are being recorded, so pressing the old ones records them).
    fn apply_quick_add_key(&mut self) {
        let s = self.quick_add_key.setting;
        let want = (s.on && !self.quick_add_key.recording).then_some(s.shortcut);
        self.quick_add_key.problem = crate::hotkey::register(want).err().map(|p| (p, s.shortcut));
    }

    fn save_quick_add_key(&self) {
        if self.persist {
            self.quick_add_key.setting.save();
        }
    }

    /// The first key pressed while recording: Esc stops, a usable shortcut
    /// becomes the new one, any other says why not and waits for another.
    fn record_quick_add_key(&mut self, ctx: &egui::Context) {
        let press = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Key {
                    key,
                    physical_key,
                    pressed: true,
                    modifiers,
                    ..
                } => Some((*key, physical_key.unwrap_or(*key), *modifiers)),
                _ => None,
            })
        });
        let Some((logical, key, mods)) = press else {
            return;
        };
        // the key is the recorder's: nothing else in the app acts on it
        ctx.input_mut(|i| i.consume_key(mods, logical));
        if key == egui::Key::Escape && !(mods.ctrl || mods.alt || mods.mac_cmd || mods.shift) {
            self.stop_recording_quick_add_key();
            return;
        }
        let sc = Shortcut::from_press(key, mods);
        if let Some(p) = sc.problem() {
            self.quick_add_key.problem = Some((p, sc));
            return;
        }
        self.quick_add_key.recording = false;
        let before = self.quick_add_key.setting;
        self.quick_add_key.setting = Setting {
            on: true,
            shortcut: sc,
        };
        self.apply_quick_add_key();
        if self.quick_add_key.problem.is_some() {
            // taken: the one before stays, and says so
            let problem = self.quick_add_key.problem;
            self.quick_add_key.setting = before;
            self.apply_quick_add_key();
            self.quick_add_key.problem = problem;
        } else {
            self.save_quick_add_key();
        }
    }

    fn stop_recording_quick_add_key(&mut self) {
        self.quick_add_key.recording = false;
        self.apply_quick_add_key();
    }

    /// Settings > Keyboard shortcuts: the quick add shortcut, on or off and
    /// which keys.
    pub(super) fn quick_add_key_settings(&mut self, ui: &mut Ui, t: &Theme) {
        if !crate::hotkey::SUPPORTED {
            return;
        }
        ui.label(RichText::new(tr("Quick add from anywhere")).strong());
        ui.add(
            egui::Label::new(
                RichText::new(tr(
                    "Press the shortcut in any app to add a task without switching to Workboard. Once the task is added, you are back where you were.",
                ))
                .small()
                .color(t.text2),
            )
            .wrap(),
        );
        ui.add_space(4.0);
        let mut on = self.quick_add_key.setting.on;
        if check(
            ui,
            &mut on,
            tr("Open Create Task with a shortcut from any app"),
        )
        .changed()
        {
            self.quick_add_key.setting.on = on;
            self.quick_add_key.recording = false;
            self.apply_quick_add_key();
            self.save_quick_add_key();
        }
        if on {
            ui.horizontal_wrapped(|ui| {
                ui.label(tr("Shortcut"));
                let text = if self.quick_add_key.recording {
                    tr("Press the new shortcut\u{2026}").to_string()
                } else {
                    self.quick_add_key.setting.shortcut.label()
                };
                let r = ui.add(
                    egui::Button::new(RichText::new(text).strong())
                        .selected(self.quick_add_key.recording),
                );
                name_it(&r, "Quick add shortcut");
                if r.clicked() {
                    if self.quick_add_key.recording {
                        self.stop_recording_quick_add_key();
                    } else {
                        self.quick_add_key.recording = true;
                        self.quick_add_key.problem = None;
                        // the old keys are free to be pressed again
                        self.apply_quick_add_key();
                    }
                }
                if self.quick_add_key.recording {
                    ui.label(
                        RichText::new(tr("Esc to keep the current one"))
                            .small()
                            .color(t.text3),
                    );
                } else if self.quick_add_key.setting.shortcut != crate::hotkey::DEFAULT {
                    let r = ui.add(ghost(egui::Button::new(tr("Use the default"))));
                    name_it(&r, "Use the default shortcut");
                    if r.clicked() {
                        self.quick_add_key.setting.shortcut = crate::hotkey::DEFAULT;
                        self.apply_quick_add_key();
                        self.save_quick_add_key();
                    }
                }
            });
            if let Some((p, sc)) = self.quick_add_key.problem {
                let msg = match p {
                    Problem::Taken => crate::trf!(
                        "{} is already used by macOS or another app. Pick another shortcut.",
                        sc.label()
                    ),
                    Problem::NeedsModifier => {
                        tr("Hold Control, Option or Command with the key.").to_string()
                    }
                    Problem::CommandOnly => {
                        tr("Most apps use Command with one key. Add Control or Option.").to_string()
                    }
                    Problem::Unsupported => {
                        tr("That key can't be used for a shortcut. Pick another.").to_string()
                    }
                };
                ui.add(egui::Label::new(RichText::new(msg).color(t.danger)).wrap());
            }
        }
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(4.0);
    }
}
