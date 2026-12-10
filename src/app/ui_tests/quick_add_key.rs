// Quick add from anywhere, clicked through: the shortcut set in Settings >
// Keyboard shortcuts (on and off, recorded keys, keys that can't be used
// or are taken), and a press from another app opening Create Task and
// stepping back once it closes.

use super::*;
use crate::hotkey::{registered, Problem, Shortcut, DEFAULT};

const ON: &str = "Open Create Task with a shortcut from any app";
const KEYS: &str = "Quick add shortcut";

fn mods(ctrl: bool, alt: bool, shift: bool, cmd: bool) -> egui::Modifiers {
    egui::Modifiers {
        ctrl,
        alt,
        shift,
        mac_cmd: cmd,
        command: cmd,
    }
}

fn shortcut(key: egui::Key, m: egui::Modifiers) -> Shortcut {
    Shortcut::from_press(key, m)
}

/// Whether the last frame painted exactly this text.
fn shows(h: &Ui1, text: &str) -> bool {
    h.texts().iter().any(|t| t == text)
}

fn open_settings() -> Ui1 {
    let mut h = Ui1::new();
    h.app.open_settings("My settings");
    h.settle();
    h.click("Settings Keyboard shortcuts");
    assert!(h.has(KEYS), "{:?}", h.texts());
    h
}

#[test]
fn the_shortcut_is_on_from_the_start_and_turns_off() {
    let mut h = open_settings();
    assert_eq!(
        registered(),
        Some(DEFAULT),
        "listening from the first frame"
    );
    assert!(shows(&h, &DEFAULT.label()), "{:?}", h.texts());
    h.click(ON);
    assert!(!h.app.quick_add_key.setting.on);
    assert_eq!(registered(), None, "off: the system has nothing");
    assert!(!h.has(KEYS), "no keys to change while off");
    h.click(ON);
    assert!(h.app.quick_add_key.setting.on);
    assert_eq!(registered(), Some(DEFAULT));
}

#[test]
fn new_keys_are_recorded_and_bad_ones_say_why() {
    let mut h = open_settings();
    h.click(KEYS);
    assert!(h.app.quick_add_key.recording);
    assert_eq!(registered(), None, "the old keys can be pressed again");
    assert!(
        shows(&h, "Press the new shortcut\u{2026}"),
        "{:?}",
        h.texts()
    );
    // a plain key would take a letter from typing
    h.key(egui::Key::T);
    assert!(h.app.quick_add_key.recording, "still waiting");
    assert!(matches!(
        h.app.quick_add_key.problem,
        Some((Problem::NeedsModifier, _))
    ));
    assert!(shows(&h, "Hold Control, Option or Command with the key."));
    // Command+N is the app's own Create Task: the recorder takes it, nothing opens
    h.key_with(egui::Key::N, mods(false, false, false, true));
    assert!(h.app.quick_add.is_none(), "the recorder keeps the key");
    assert!(matches!(
        h.app.quick_add_key.problem,
        Some((Problem::CommandOnly, _))
    ));
    // a good one
    let m = mods(true, false, true, false);
    h.key_with(egui::Key::K, m);
    let new = shortcut(egui::Key::K, m);
    assert!(!h.app.quick_add_key.recording);
    assert_eq!(h.app.quick_add_key.problem, None);
    assert_eq!(h.app.quick_add_key.setting.shortcut, new);
    assert_eq!(registered(), Some(new));
    assert!(shows(&h, &new.label()), "{:?}", h.texts());
    // back to the default in one click
    h.click("Use the default shortcut");
    assert_eq!(h.app.quick_add_key.setting.shortcut, DEFAULT);
    assert_eq!(registered(), Some(DEFAULT));
    assert!(!h.has("Use the default shortcut"), "already the default");
}

#[test]
fn a_shortcut_someone_else_has_keeps_the_one_before() {
    let mut h = open_settings();
    let m = mods(true, true, false, false);
    let taken = shortcut(egui::Key::J, m);
    crate::hotkey::fake_taken(Some(taken));
    h.click(KEYS);
    h.key_with(egui::Key::J, m);
    assert_eq!(h.app.quick_add_key.setting.shortcut, DEFAULT, "kept");
    assert_eq!(registered(), Some(DEFAULT), "and still working");
    assert_eq!(h.app.quick_add_key.problem, Some((Problem::Taken, taken)));
    let msg = crate::trf!(
        "{} is already used by macOS or another app. Pick another shortcut.",
        taken.label()
    );
    assert!(shows(&h, &msg), "{:?}", h.texts());
    crate::hotkey::fake_taken(None);
}

#[test]
fn escape_stops_recording_and_keeps_the_keys() {
    let mut h = open_settings();
    h.click(KEYS);
    h.key(egui::Key::Escape);
    assert!(!h.app.quick_add_key.recording);
    assert_eq!(h.app.quick_add_key.setting.shortcut, DEFAULT);
    assert_eq!(registered(), Some(DEFAULT), "listening again");
    assert_eq!(
        h.app.section,
        Section::Settings,
        "Esc didn't leave Settings"
    );
}

#[test]
fn a_press_from_another_app_opens_create_task_and_steps_back() {
    let mut h = Ui1::new();
    let before = h.app.data.tasks.len();
    crate::hotkey::pressed(false);
    h.settle();
    assert!(h.app.quick_add.is_some(), "Create Task is open");
    assert!(
        h.commands.contains(&egui::ViewportCommand::Focus),
        "{:?}",
        h.commands
    );
    assert!(h.app.quick_add_key.summoned);
    // ready to type: the name box has the keys
    h.type_text("Call the bank");
    h.key(egui::Key::Enter);
    assert!(h.app.quick_add.is_none());
    assert_eq!(h.app.data.tasks.len(), before + 1);
    assert!(h.app.data.tasks.iter().any(|t| t.name == "Call the bank"));
    assert!(!h.app.quick_add_key.summoned, "stepped back");
    // Esc closes it the same way
    crate::hotkey::pressed(false);
    h.settle();
    assert!(h.app.quick_add_key.summoned);
    h.key(egui::Key::Escape);
    assert!(h.app.quick_add.is_none());
    assert!(!h.app.quick_add_key.summoned);
    // pressed while Workboard is in front: it stays in front afterwards
    crate::hotkey::pressed(true);
    h.settle();
    assert!(h.app.quick_add.is_some());
    assert!(!h.app.quick_add_key.summoned);
}
