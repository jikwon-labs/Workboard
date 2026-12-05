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

/// Files dragged in from another app (Files, Photos, Safari beside the
/// app) reach the app through a UIDropInteraction (src/os.rs `drag_over`,
/// `drag_dropped`): over the conversation they light it up, and let go
/// over the thread they wait in the reply box, as files from Finder do on
/// the Mac (media.rs `files_dragged_over_an_open_thread_*`).
#[test]
fn files_dragged_from_another_app_drop_where_they_do_on_the_mac() {
    let mut h = ipad();
    h.click("general");
    let cid = h.app.chat.open.unwrap();
    let parent = h
        .app
        .data
        .channels
        .iter()
        .find(|c| c.id == cid)
        .unwrap()
        .messages[0]
        .id;
    h.app.chat.thread_open = Some(parent);
    h.settle();
    let reply_box = h.rect("Reply composer");
    let message_box = h.rect("Message composer");
    // a drag over the conversation: the box saying where they go
    let over_chat = (message_box.center().x, 300.0);
    crate::os::drag_over(1, over_chat);
    h.frame(vec![]);
    h.frame(vec![]);
    assert_eq!(h.painted_text("Drop files to send").len(), 1);
    // it leaves without a drop: nothing lit, nothing added
    crate::os::drag_ended(false);
    h.frame(vec![]);
    assert!(h.painted_text("Drop files to send").is_empty());
    assert!(h.app.chat.channel.files.is_empty());
    // over the thread, then let go: the hint goes at once, and the
    // picture lands in the reply box once iOS has handed it over
    let over_thread = (reply_box.center().x, 300.0);
    crate::os::drag_over(1, over_thread);
    h.frame(vec![]);
    h.frame(vec![]);
    assert_eq!(h.painted_text("Drop files to reply").len(), 1);
    crate::os::drag_ended(true);
    h.frame(vec![]);
    assert!(h.painted_text("Drop files to reply").is_empty());
    let pic = crate::app::tests::test_picture("ipad-drop.png", 60, 40);
    crate::os::drag_dropped(vec![pic], over_thread);
    h.frame(vec![]);
    assert_eq!(h.app.chat.thread.files.len(), 1, "in the reply box");
    assert!(h.app.chat.channel.files.is_empty(), "not the channel's");
}

/// VoiceOver on iPad reads egui's accessibility tree through the app's
/// own bridge (src/os.rs `a11y_items`, shown to iOS as accessibility
/// elements): every control with words, in the order of the screen. A
/// double-tap clicks a button, or puts the cursor in a text box, which
/// then takes typing; what was typed is read back as the box's value.
#[test]
fn voiceover_reads_the_screen_and_presses_and_types_on_ipad() {
    use crate::os::{a11y_ask, A11yAsk, A11yItem, A11yKind};
    let mut h = ipad();
    let read: std::sync::Arc<std::sync::Mutex<Vec<A11yItem>>> = Default::default();
    let seen = read.clone();
    let window = Rect::from_min_size(pos2(0.0, 0.0), h.size);
    h.ctx.set_accesskit_sink(Some(std::sync::Arc::new(move |u| {
        *seen.lock().unwrap() = crate::os::a11y_items(u, window);
    })));
    h.settle();
    let items = read.lock().unwrap().clone();
    assert!(items.len() > 10, "the screen is read: {items:?}");
    for i in &items {
        assert!(
            !i.label.is_empty() || i.kind == A11yKind::TextField,
            "only what has words: {i:?}"
        );
        assert!(i.rect.intersects(window), "on screen: {i:?}");
    }
    // the sidebar's rows (Inbox, Replies...) in the order they are on screen
    let is_row = |i: &A11yItem| {
        i.kind == A11yKind::Button && i.rect.left() < 100.0 && i.rect.width() > 200.0
    };
    let rows: Vec<&A11yItem> = items.iter().filter(|i| is_row(i)).collect();
    assert!(rows.len() > 5, "sidebar rows: {rows:?}");
    assert_eq!(rows[0].label, "Inbox");
    assert!(
        rows.windows(2).all(|w| w[0].rect.top() < w[1].rect.top()),
        "top to bottom: {:?}",
        rows.iter().map(|r| &r.label).collect::<Vec<_>>()
    );
    // three fingers up over the sidebar scroll it to the channels below
    let general = || {
        read.lock()
            .unwrap()
            .iter()
            .find(|i| i.label == "general" && is_row(i) && i.rect.bottom() < 700.0)
            .cloned()
    };
    let inbox = rows[0].rect.center();
    for _ in 0..8 {
        if general().is_some() {
            break;
        }
        a11y_ask(A11yAsk::Scroll {
            at: inbox,
            by: vec2(0.0, -400.0),
        });
        h.settle();
    }
    // a double-tap on a channel opens it
    let general = general().expect("scrolled to general");
    assert!(h.app.chat.open.is_none());
    a11y_ask(A11yAsk::Activate {
        node: general.node,
        focus: general.kind.focuses(),
    });
    h.settle();
    assert!(h.app.chat.open.is_some(), "the channel opened");
    // its message box is a text field: a double-tap puts the cursor in it
    let composer = read
        .lock()
        .unwrap()
        .iter()
        .find(|i| i.label == "Message composer")
        .cloned()
        .expect("the message box is read");
    assert_eq!(composer.kind, A11yKind::TextField);
    a11y_ask(A11yAsk::Activate {
        node: composer.node,
        focus: composer.kind.focuses(),
    });
    h.settle();
    h.type_text("read aloud");
    let value = read
        .lock()
        .unwrap()
        .iter()
        .find(|i| i.node == composer.node)
        .and_then(|i| i.value.clone());
    assert_eq!(value.as_deref(), Some("read aloud"), "typed into the box");
    h.key(egui::Key::Enter);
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
    assert_eq!(last, "read aloud", "sent");
}
