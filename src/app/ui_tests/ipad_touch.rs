// A finger on an iPad reaches what a mouse reaches on the Mac: the
// buttons a mouse shows over a row (src/app/touch.rs keeps the pointer
// where the last tap was) and right-click menus (a long press).

use super::sign_in::finger;
use super::*;
use egui::TouchPhase::*;

fn ipad() -> Ui1 {
    let mut h = Ui1::sized(1133.0, 744.0);
    h.app.touch.enabled = true;
    h
}

fn tap(h: &mut Ui1, p: Pos2) {
    h.frame(finger(Start, p));
    h.frame(finger(End, p));
    h.settle();
}

/// A finger held still until the menu opens (half a second, at 0.05 s a
/// frame), then lifted.
fn long_press(h: &mut Ui1, p: Pos2) {
    h.frame(finger(Start, p));
    for _ in 0..12 {
        h.frame(vec![]);
    }
    h.frame(finger(End, p));
    h.settle();
}

/// A message's reactions, Reply in thread and the rest show over it for
/// a mouse only. A tap on the message shows them, and the next tap
/// presses one.
#[test]
fn a_tap_on_a_message_shows_its_buttons_for_the_next_tap() {
    let mut h = ipad();
    h.click("general");
    h.send_message("tap me for the toolbar");
    let cid = h.app.chat.open.unwrap();
    let msg = h
        .app
        .data
        .channels
        .iter()
        .find(|c| c.id == cid)
        .unwrap()
        .messages
        .last()
        .unwrap()
        .id;
    // no pointer on the window (as after a swipe): no toolbar
    h.frame(vec![egui::Event::PointerGone]);
    h.settle();
    assert!(!h.has("Reply in thread"), "no toolbar before the tap");
    let text = h.find("tap me for the toolbar").unwrap();
    tap(&mut h, text);
    assert!(h.has("Reply in thread"), "the toolbar stays after the tap");
    let reply = h.rect("Reply in thread").center();
    tap(&mut h, reply);
    assert_eq!(h.app.chat.thread_open, Some(msg), "the thread opened");
}

/// A long press is a right-click: a channel's menu opens, and a tap on
/// one of its rows does it.
#[test]
fn a_long_press_opens_a_channels_menu() {
    let mut d = Data::seed();
    d.channels.push(Channel {
        id: 9001,
        name: "design".into(),
        kind: ChannelKind::Channel,
        members: vec![1, 2, 3, 4],
        last_read: now_ts(),
        ..Default::default()
    });
    // an iPad on its side is 744 high; the rows reach further down
    let mut h = Ui1::sized_with(1133.0, 1194.0, d);
    h.app.touch.enabled = true;
    h.settle();
    let design = |h: &Ui1| -> Rect {
        h.tree
            .iter()
            .filter(|(n, r)| n == "design" && r.left() < 400.0)
            .map(|(_, r)| *r)
            .next()
            .unwrap()
    };
    let row = design(&h);
    let before = h.app.loc.clone();
    long_press(&mut h, row.center());
    assert!(h.has("Move up"), "the channel's menu is open");
    assert_eq!(h.app.loc, before, "and nothing else happened");
    let up = h.rect("Move up").center();
    tap(&mut h, up);
    assert!(!h.has("Move up"), "the menu closed");
    assert!(design(&h).top() < row.top() - 10.0, "design moved up");
}

/// An iPad's hardware keyboard (src/os.rs `hid_*`): Cmd is the command
/// key as on the Mac, Return sends, Escape closes, Cmd+V pastes what the
/// iPad's clipboard holds.
#[test]
fn an_ipad_keyboard_works_as_the_macs() {
    const CMD: i64 = 1 << 20;
    const K: i64 = 0x0E;
    const V: i64 = 0x19;
    const RETURN: i64 = 0x28;
    const ESCAPE: i64 = 0x29;
    let mut h = ipad();
    h.click("general");
    crate::os::fake_presses(K, CMD, None);
    h.settle();
    assert!(h.app.palette.is_some(), "Cmd+K opened quick find");
    crate::os::fake_presses(ESCAPE, 0, None);
    h.settle();
    assert!(h.app.palette.is_none(), "Escape closed it");
    h.click("Message composer");
    h.type_text("typed, ");
    crate::os::fake_presses(V, CMD, Some("then pasted"));
    h.settle();
    crate::os::fake_presses(RETURN, 0, None);
    h.settle();
    let cid = h.app.chat.open.unwrap();
    let last = h
        .app
        .data
        .channels
        .iter()
        .find(|c| c.id == cid)
        .unwrap()
        .messages
        .last()
        .unwrap()
        .text
        .clone();
    assert_eq!(last, "typed, then pasted", "Return sent the message");
}

/// A finger held still sends nothing more, so the frame itself must ask
/// for the next one in time to turn the hold into a drag or a menu.
/// (Asked for before the frame, eframe dropped it as stale and a held
/// finger waited for the next event.)
#[test]
fn a_held_finger_wakes_the_app_on_its_own() {
    let mut h = ipad();
    h.settle();
    h.frame(finger(Start, pos2(600.0, 400.0)));
    assert!(
        h.repaint_delay <= std::time::Duration::from_millis(400),
        "next frame in {:?}",
        h.repaint_delay
    );
    for _ in 0..8 {
        h.frame(vec![]);
    }
    // now waiting for the menu
    assert!(
        h.repaint_delay <= std::time::Duration::from_millis(200),
        "next frame in {:?}",
        h.repaint_delay
    );
    h.frame(finger(End, pos2(600.0, 400.0)));
}

/// An iPad picker answers after it closes, not when it opens: what was
/// chosen goes where the picker was opened for, on the frame it arrives.
#[test]
fn files_chosen_on_ipad_arrive_where_they_were_asked_for() {
    let mut h = ipad();
    h.settle();
    let f = std::env::temp_dir().join(format!("wb-ipad-pick-{}.txt", std::process::id()));
    std::fs::write(&f, "notes").unwrap();
    // the + button was pressed: the picker is open
    h.app.picking = Some(crate::app::picking::Then::Chat { thread: false });
    h.frame(vec![]);
    assert!(h.app.picking.is_some(), "still waiting while it's open");
    assert!(h.app.chat.composer_mut(false).files.is_empty());
    crate::os::fake_picked(vec![f.clone()]);
    h.frame(vec![]);
    assert!(h.app.picking.is_none());
    assert_eq!(
        h.app.chat.composer_mut(false).files.len(),
        1,
        "in the message box"
    );
    // cancelled: nothing more, and the next pick starts afresh
    h.app.picking = Some(crate::app::picking::Then::Chat { thread: false });
    crate::os::fake_picked(vec![]);
    h.frame(vec![]);
    assert!(h.app.picking.is_none());
    assert_eq!(h.app.chat.composer_mut(false).files.len(), 1);
    let _ = std::fs::remove_file(&f);
}

fn finger_n(n: u64, phase: egui::TouchPhase, p: Pos2) -> egui::Event {
    egui::Event::Touch {
        device_id: egui::TouchDeviceId(1),
        id: egui::TouchId(n),
        phase,
        pos: p,
        force: None,
    }
}

/// Spreading two fingers on a whiteboard zooms in; the first finger
/// doesn't also scroll the board or draw.
#[test]
fn two_fingers_zoom_a_whiteboard() {
    let mut h = ipad();
    h.app.new_whiteboard();
    h.app.section = Section::Whiteboards;
    let wid = h.app.sweep.wb.open.unwrap();
    h.settle();
    let view = |h: &Ui1| h.app.sweep.wb.view.get(&wid).copied().unwrap_or_default();
    let strokes = |h: &Ui1| {
        h.app
            .data
            .extra
            .whiteboards
            .iter()
            .find(|w| w.id == wid)
            .map_or(0, |w| w.strokes.len())
    };
    h.app.sweep.wb.tool = crate::app::more::WbTool::Pen;
    let c = h.rect("Whiteboard canvas").center();
    let (n, before) = (strokes(&h), view(&h));
    h.frame(vec![finger_n(1, Start, c - vec2(40.0, 0.0))]);
    h.frame(vec![finger_n(2, Start, c + vec2(40.0, 0.0))]);
    for i in 1..=10 {
        let d = 40.0 + 12.0 * i as f32;
        h.frame(vec![
            finger_n(1, Move, c - vec2(d, 0.0)),
            finger_n(2, Move, c + vec2(d, 0.0)),
        ]);
    }
    h.frame(vec![finger_n(2, End, c + vec2(160.0, 0.0))]);
    h.frame(vec![finger_n(1, End, c - vec2(160.0, 0.0))]);
    h.settle();
    let v = view(&h);
    assert!(
        v.zoom > before.zoom * 1.5,
        "zoomed in: {} -> {}",
        before.zoom,
        v.zoom
    );
    assert_eq!(strokes(&h), n, "the pinch drew nothing");
}
