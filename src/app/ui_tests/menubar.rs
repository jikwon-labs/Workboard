// The Mac's menu bar icon (src/menubar.rs, src/app/menubar.rs): what its
// menu lists, what a pick in it does, that it is handed over only when it
// changed, and its switch in Settings > Notifications.

use super::*;
use crate::menubar::Pick;

/// A clean workspace whose first two tasks are mine: one overdue since
/// yesterday, one due today; the rest due later or not mine.
fn with_due_tasks() -> (Ui1, u64, u64) {
    let mut h = Ui1::new();
    let me = h.app.data.me;
    let today = today();
    let open: Vec<u64> = h
        .app
        .data
        .tasks
        .iter()
        .filter(|t| !t.archived && !h.app.data.is_closed(t))
        .map(|t| t.id)
        .take(2)
        .collect();
    let (late, now) = (open[0], open[1]);
    for t in h.app.data.tasks.iter_mut() {
        if t.id == late || t.id == now {
            t.assignees = vec![me];
            t.due = Some(if t.id == late {
                today - Duration::days(1)
            } else {
                today
            });
            t.set_due_time(None);
        } else {
            t.due = Some(today + Duration::days(30));
        }
    }
    h.app.data_changed();
    h.settle();
    (h, late, now)
}

fn menu(h: &Ui1) -> crate::menubar::Menu {
    h.app.menubar.shown.clone().expect("the icon is shown")
}

#[test]
fn the_menu_lists_my_tasks_due_today_and_overdue() {
    let (h, late, now) = with_due_tasks();
    let m = menu(&h);
    let ids: Vec<(u64, bool)> = m.due.iter().map(|t| (t.id, t.overdue)).collect();
    assert_eq!(ids, vec![(late, true), (now, false)], "overdue first");
    assert_eq!(m.more_due, 0);
    assert!(m.huddle.is_none());
    assert_eq!(m.unread, h.app.dock_count(), "the Dock badge's count");
}

#[test]
fn picking_a_task_opens_it_and_the_inbox_opens_the_inbox() {
    let (mut h, late, _) = with_due_tasks();
    h.app.menubar_pick(Pick::OpenTask(late), None);
    h.settle();
    assert_eq!(h.app.open_task, Some(late));
    h.app.open_task = None;
    h.app.menubar_pick(Pick::OpenInbox, None);
    h.settle();
    assert_eq!(h.app.loc, Location::Inbox);
    h.app.menubar_pick(Pick::OpenToday, None);
    h.settle();
    assert_eq!(h.app.loc, Location::TodayOverdue);
}

#[test]
fn the_huddle_shows_in_the_menu_and_mutes_and_leaves_from_it() {
    let mut h = Ui1::new();
    let general = h.channel_id("general");
    // in-app huddles are on a team server
    h.app.data.extra.shared = Some(crate::sync::SharedCfg {
        folder: String::new(),
        device: "dev1".into(),
        tag: 5,
        server: Some("127.0.0.1:1".into()),
    });
    h.app.huddle.channel = Some(general);
    h.app.huddle.joined = true;
    h.settle();
    let row = menu(&h).huddle.expect("the huddle is in the menu");
    assert_eq!(row.place, "#general");
    assert!(!row.muted);
    h.app.menubar_pick(Pick::SetMuted(true), None);
    h.settle();
    assert!(h.app.huddle.muted);
    assert!(menu(&h).huddle.unwrap().muted, "the menu now says Unmute");
    h.app.menubar_pick(Pick::LeaveHuddle, None);
    h.settle();
    assert_eq!(h.app.huddle.channel, None);
    assert!(menu(&h).huddle.is_none());
}

#[test]
fn settings_in_the_menu_opens_my_settings_like_cmd_comma() {
    let mut h = Ui1::new();
    h.click("Inbox");
    h.app.menubar_pick(Pick::OpenSettings, None);
    h.settle();
    assert_eq!(h.app.section, Section::Settings);
    assert_eq!(
        h.app.settings_tab,
        crate::app::settings::SettingsTab::MySettings
    );
}

#[test]
fn quit_in_the_menu_asks_first_like_cmd_q() {
    let mut h = Ui1::new();
    h.app.menubar_pick(Pick::Quit, None);
    h.frame(vec![]);
    assert!(h.app.quit.wanted, "the Quit Workboard? alert opens");
}

#[test]
fn the_menu_is_handed_over_only_when_it_changes() {
    let (mut h, late, _) = with_due_tasks();
    let handed = h.app.menubar.handed;
    for _ in 0..5 {
        h.frame(vec![]);
    }
    assert_eq!(h.app.menubar.handed, handed, "nothing changed");
    h.app
        .data
        .tasks
        .iter_mut()
        .find(|t| t.id == late)
        .unwrap()
        .due = Some(today() + Duration::days(3));
    h.app.data_changed();
    h.frame(vec![]);
    assert_eq!(h.app.menubar.handed, handed + 1);
    assert_eq!(menu(&h).due.len(), 1, "the task due later left the menu");
}

#[test]
#[cfg_attr(not(target_os = "macos"), ignore = "the row shows on the Mac only")]
fn the_menu_bar_switch_hides_and_shows_the_icon() {
    let mut h = Ui1::new();
    assert!(h.app.menubar.on, "on at first");
    assert!(h.app.menubar.shown.is_some());
    h.click("Inbox");
    h.click("Notification settings");
    h.scroll_dialog_to("Show Workboard in the menu bar");
    h.click("Show Workboard in the menu bar");
    assert!(!h.app.menubar.on);
    h.settle();
    assert!(h.app.menubar.shown.is_none(), "the icon is taken away");
    h.click("Show Workboard in the menu bar");
    assert!(h.app.menubar.on, "a second click turns it back on");
    h.settle();
    assert!(h.app.menubar.shown.is_some());
    assert!(matches!(h.app.modal, Some(Modal::Notifications)));
}
