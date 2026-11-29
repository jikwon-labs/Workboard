// Click-through tests for asking before the app quits. The question itself
// is the system's own alert (`os::ask_quit`), which a test can't draw; its
// answer is handed in here as the alert would.

use super::*;

/// What the open alert answers.
fn answer(h: &mut Ui1, quit: bool) {
    let (tx, rx) = std::sync::mpsc::channel();
    tx.send(quit).unwrap();
    h.app.quit.wanted = false;
    h.app.quit.reply = Some(rx);
    h.settle();
}

#[test]
fn closing_the_window_asks_before_quitting() {
    use egui::ViewportCommand::{CancelClose, Close};
    let mut h = Ui1::new();
    // the close button: the window stays and the app asks
    h.close_window();
    assert!(h.commands.contains(&CancelClose), "{:?}", h.commands);
    assert!(h.app.quit.wanted);

    // Cancel keeps the app open
    answer(&mut h, false);
    assert!(h.app.quit.reply.is_none());
    assert!(!h.commands.contains(&Close));

    // Quit closes the window, and that close is let through
    h.close_window();
    assert!(h.app.quit.wanted);
    answer(&mut h, true);
    assert!(h.commands.contains(&Close), "{:?}", h.commands);
    h.close_window();
    assert!(!h.commands.contains(&CancelClose), "{:?}", h.commands);
    assert!(!h.app.quit.wanted);
}

#[test]
fn closing_again_while_the_alert_is_open_asks_once() {
    let mut h = Ui1::new();
    h.close_window();
    // the alert is open, no answer yet
    let (_tx, rx) = std::sync::mpsc::channel();
    h.app.quit.wanted = false;
    h.app.quit.reply = Some(rx);
    h.close_window();
    assert!(
        h.commands.contains(&egui::ViewportCommand::CancelClose),
        "{:?}",
        h.commands
    );
    assert!(!h.app.quit.wanted);
    assert!(h.app.quit.reply.is_some());
}

/// What the alert says: notifications still come once quit while a team
/// server pushes them to this computer, and nothing comes otherwise.
#[test]
fn the_alert_says_whether_notifications_come_once_quit() {
    const STILL: &str = "You'll still get notifications while Workboard is quit. You can turn this off in Settings > Notifications.";
    const NONE: &str = "You won't get new messages or notifications once you quit.";
    let mut h = Ui1::new();
    // no team server: nothing to push
    assert_eq!(h.app.quit_note(true), NONE);
    h.app.data.extra.shared = Some(crate::sync::SharedCfg {
        folder: String::new(),
        device: "dev1".into(),
        tag: 5,
        server: Some("127.0.0.1:1".into()),
    });
    assert_eq!(h.app.quit_note(true), STILL);
    // run without a token from Apple (not the installed app): no pushes
    assert_eq!(h.app.quit_note(false), NONE);
    // banners off
    h.app.data.extra.notify.desktop = false;
    assert_eq!(h.app.quit_note(true), NONE);
    h.app.data.extra.notify.desktop = true;
    // "Notify me while Workboard is quit" off
    h.app.set_push_while_quit(false);
    assert_eq!(h.app.quit_note(true), NONE);
    h.app.set_push_while_quit(true);
    assert_eq!(h.app.quit_note(true), STILL);
}
