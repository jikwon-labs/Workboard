// Click-through tests for huddles (calls): starting one, the call bar,
// screen sharing and why a call is not offered.

use super::*;

#[test]
fn click_huddle_starts_a_call_in_general() {
    let mut h = Ui1::new();
    h.click("Huddle");
    assert!(matches!(h.app.modal, Some(Modal::Call { .. })));
    h.click("Start call");
    assert!(h.app.modal.is_none());
    assert_eq!(h.app.section, Section::Chat);
    let ch = h.app.chat.open.unwrap();
    let m = h
        .app
        .data
        .channels
        .iter()
        .find(|c| c.id == ch)
        .unwrap()
        .messages
        .last()
        .unwrap()
        .clone();
    assert!(m.call.is_some(), "a call message with a Join button");
    assert!(h.has("Join call"));
}

#[test]
fn calls_say_why_there_is_no_huddle_when_the_server_is_down_and_when_nobody_else_is_there() {
    let alone_note = "You're the only one in this conversation, so nobody else gets the Join button. Invite people first.";
    let down_note = "The team's server can't be reached, so a huddle in the app isn't available. This call opens in the browser instead, and the others see its Join button once you're connected again.";
    let mut h = Ui1::new();
    let general = h.channel_id("general");
    h.app.section = Section::Chat;
    h.app.chat.open = Some(general);
    // a team in #general, no server: the browser call, no extra words
    h.app.open_call_dialog();
    h.settle();
    assert!(matches!(h.app.modal, Some(Modal::Call { .. })));
    assert!(!h.has(alone_note) && !h.has(down_note));
    h.key(egui::Key::Escape);
    // the server is set up but down: says why it's a browser call
    server_down(&mut h);
    h.app.open_call_dialog();
    h.settle();
    assert!(matches!(h.app.modal, Some(Modal::Call { .. })));
    assert!(h.has(down_note));
    h.key(egui::Key::Escape);
    // joining someone's huddle: not "huddles need a server" when there is one
    h.app.join_huddle(general);
    assert_eq!(
        h.app.toast.as_ref().map(|t| t.0.as_str()),
        Some("Huddles go through the team's server, and it can't be reached right now. Try again once it's connected.")
    );
    // alone in the conversation: nobody else gets the Join button
    let mut solo = Ui1::new();
    let me = solo.app.data.me;
    solo.app.data.members.retain(|m| m.id == me);
    for c in &mut solo.app.data.channels {
        c.members.retain(|id| *id == me);
    }
    solo.app.section = Section::Chat;
    solo.app.chat.open = Some(general);
    solo.app.open_call_dialog();
    solo.settle();
    assert!(solo.has(alone_note));
}

#[test]
fn huddle_bar_shows_people_mute_and_leave() {
    let mut h = Ui1::new();
    let ch = h.app.data.channels[0].id;
    let me = h.app.data.me;
    let other = h
        .app
        .data
        .members
        .iter()
        .find(|m| m.id != me)
        .unwrap()
        .clone();
    let my_name = h.app.data.member(me).unwrap().name.clone();
    // a huddle message in chat has a Join button
    let id = h.app.data.new_id();
    h.app.data.channels[0].messages.push(Message {
        goal: None,
        github: None,
        event: None,
        poll: None,
        votes: Default::default(),
        edited: None,
        imported: None,
        preview: None,
        forwarded: None,
        thread_of: None,
        copy_of: None,
        bot: None,
        workboard_bot: false,
        mentions: vec![],
        attachments: vec![],
        id,
        author: other.id,
        text: "Started a huddle".into(),
        ts: now_ts(),
        reactions: vec![],
        replies: vec![],
        saved: false,
        task: None,
        post_title: None,
        post_type: String::new(),
        pinned: false,
        call: Some(format!("{}{}", crate::app::huddle::HUDDLE_PREFIX, ch)),
    });
    h.app.section = Section::Chat;
    h.app.chat.open = Some(ch);
    h.settle();
    h.click("Join huddle");
    assert!(
        h.app.huddle.channel.is_none(),
        "not on a server: no in-app huddle"
    );
    assert!(h.app.toast.as_ref().is_some_and(|t| t.0.contains("server")));

    // in a huddle (on a server): the bar shows who is there and who is speaking
    h.app.data.extra.shared = Some(crate::sync::SharedCfg {
        folder: String::new(),
        device: "dev1".into(),
        tag: 5,
        server: Some("127.0.0.1:1".into()),
    });
    h.app.huddle.channel = Some(ch);
    h.app.huddle.joined = true;
    h.app.huddle.people = vec![
        wb_voice::Person {
            identity: format!("{}-dev1", me),
            name: String::new(),
            me: true,
            speaking: false,
            muted: false,
            heard: 0.0,
            camera: false,
            screen: false,
            hand: false,
        },
        wb_voice::Person {
            identity: format!("{}-dev2", other.id),
            name: String::new(),
            me: false,
            speaking: true,
            muted: false,
            heard: 0.3,
            camera: true,
            screen: false,
            hand: false,
        },
    ];
    h.settle();
    assert!(h.has(&format!("{} (you), listening", my_name)));
    assert!(h.has(&format!("{}, speaking", other.name)));
    assert!(h.has("2 people"));
    assert!(
        !h.has("Join huddle"),
        "no Join button for the huddle you're in"
    );
    h.click("Mute");
    assert!(h.app.huddle.muted);
    assert!(h.has("Unmute"));
    // video: the other person's picture shows with their name, the Video button toggles
    let pic = wb_voice::Picture::from_rgba(32, 18, &vec![200u8; 32 * 18 * 4]);
    h.app.huddle.pictures.insert(
        format!("{}-dev2", other.id),
        (std::sync::Arc::new(pic.clone()), true),
    );
    h.settle();
    assert!(h.has(&format!("Video of {}", other.name)));
    // clicking a video makes it large, clicking again makes it small
    let small = h.rect(&format!("Video of {}", other.name));
    h.click(&format!("Video of {}", other.name));
    assert_eq!(
        h.app.huddle.focus.as_deref(),
        Some(format!("{}-dev2", other.id).as_str())
    );
    let large = h.rect(&format!("Video of {}", other.name));
    assert!(
        large.width() > small.width() * 1.5,
        "{:?} -> {:?}",
        small,
        large
    );
    h.click(&format!("Video of {}", other.name));
    assert!(h.app.huddle.focus.is_none());
    h.click("Video");
    assert!(h.app.huddle.camera);
    h.app
        .huddle
        .pictures
        .insert(wb_voice::ME.to_string(), (std::sync::Arc::new(pic), true));
    h.settle();
    assert!(h.has("Video of You") && h.has("Stop video"));
    h.click("Stop video");
    assert!(!h.app.huddle.camera);
    h.click("Leave");
    assert!(h.app.huddle.channel.is_none());
    assert!(!h.has("Unmute"));
}

#[test]
fn huddle_shares_a_screen_and_shows_others_screens_large() {
    let mut h = Ui1::new();
    let ch = h.app.data.channels[0].id;
    let me = h.app.data.me;
    let other = h
        .app
        .data
        .members
        .iter()
        .find(|m| m.id != me)
        .unwrap()
        .clone();
    h.app.data.extra.shared = Some(crate::sync::SharedCfg {
        folder: String::new(),
        device: "dev1".into(),
        tag: 5,
        server: Some("127.0.0.1:1".into()),
    });
    let person = |id: u64, dev: &str, me: bool, screen: bool| wb_voice::Person {
        identity: format!("{}-{}", id, dev),
        name: String::new(),
        me,
        speaking: false,
        muted: false,
        heard: 0.0,
        camera: true,
        screen,
        hand: false,
    };
    h.app.huddle.channel = Some(ch);
    h.app.huddle.joined = true;
    h.app.huddle.people = vec![person(me, "dev1", true, false)];
    h.settle();

    // Share screen offers the displays and the windows
    h.click("Share screen");
    assert!(h.app.huddle.share_menu);
    assert!(h.has("Share Test display") && h.has("Share Notes: Plan"));
    h.click("Share Notes: Plan");
    assert_eq!(h.app.huddle.screen, Some(wb_voice::Share::Window(7)));
    assert!(!h.app.huddle.share_menu);
    assert!(h.has("Stop sharing screen") && h.has("Sharing your screen"));
    h.click("Stop sharing screen");
    assert!(h.app.huddle.screen.is_none());
    h.click("Share screen");
    h.click("Share Test display");
    assert_eq!(h.app.huddle.screen, Some(wb_voice::Share::Display(1)));
    // you see your own screen as it is sent, under "Your screen"
    let mine = wb_voice::screen_key(wb_voice::ME);
    let own = wb_voice::Picture::from_rgba(192, 108, &vec![90u8; 192 * 108 * 4]);
    h.app
        .huddle
        .pictures
        .insert(mine.clone(), (std::sync::Arc::new(own), true));
    h.settle();
    assert!(h.has("Your screen"));
    assert!(
        !h.app.huddle.views.contains_key(&mine),
        "your own screen asks the server for nothing"
    );
    h.click("Stop sharing screen");
    h.app.huddle.drop_picture(&mine);
    h.settle();
    assert!(!h.has("Your screen"));

    // without the Screen Recording permission: how to turn it on
    h.app.huddle.screen_env = crate::app::huddle::ScreenEnv::Fake {
        allowed: false,
        sources: vec![],
    };
    h.click("Share screen");
    assert!(h.has("Workboard needs the Screen Recording permission to share your screen."));
    assert!(!h.has("Share Test display"));
    h.click("Open System Settings");
    assert!(h.app.huddle.opened_settings);
    h.click("Cancel");
    assert!(!h.app.huddle.share_menu);
    // capture refused once sharing started: the same guidance comes up
    h.app.huddle.screen = Some(wb_voice::Share::Display(1));
    h.app.huddle.screen_problem = Some(wb_voice::ScreenTrouble::NotAllowed);
    h.app.huddle.share_menu = true;
    h.settle();
    assert!(h.has("Open System Settings"));
    h.click("Cancel");

    // someone else shares: their screen shows large with their name, their
    // camera small, and each picture asks for the layer that fits its size
    let them = person(other.id, "dev2", false, true);
    h.app.huddle.people.push(them.clone());
    let pic =
        |w: u32, hh: u32| wb_voice::Picture::from_rgba(w, hh, &vec![120u8; (w * hh * 4) as usize]);
    let screen = wb_voice::screen_key(&them.identity);
    h.app
        .huddle
        .pictures
        .insert(screen.clone(), (std::sync::Arc::new(pic(192, 108)), true));
    h.app.huddle.pictures.insert(
        them.identity.clone(),
        (std::sync::Arc::new(pic(64, 36)), true),
    );
    h.settle();
    assert!(h.has(&format!("Screen of {}", other.name)));
    assert!(h.has(&format!("{}'s screen", other.name)));
    let big = h.rect(&format!("Screen of {}", other.name));
    let small = h.rect(&format!("Video of {}", other.name));
    assert!(big.width() > small.width() * 3.0, "{:?} {:?}", big, small);
    // the buttons stay under the stage, clear of the screen and of the
    // people's tiles under it
    let mute = h.rect("Mute");
    assert!(small.top() >= big.bottom(), "{:?} {:?}", small, big);
    assert!(mute.top() >= small.bottom(), "{:?} {:?}", mute, small);
    let views = h.app.huddle.views.clone();
    assert_eq!(views.len(), 2, "{:?}", views);
    assert_eq!(
        wb_voice::quality::layer_for(views[&them.identity]),
        wb_voice::quality::VideoQuality::Low
    );
    assert!(wb_voice::quality::layer_for(views[&screen]) != wb_voice::quality::VideoQuality::Low);
    // the screen share ends: back to normal-sized video
    h.app.huddle.drop_picture(&screen);
    h.settle();
    assert!(!h.has(&format!("Screen of {}", other.name)));
    assert!(h.rect(&format!("Video of {}", other.name)).width() > small.width() * 1.5);
    assert_eq!(h.app.huddle.views.len(), 1);
}

/// In a huddle in #general on a server, with two others there.
fn in_huddle(h: &mut Ui1) {
    h.app.data.extra.shared = Some(crate::sync::SharedCfg {
        folder: String::new(),
        device: "dev1".into(),
        tag: 5,
        server: Some("127.0.0.1:1".into()),
    });
    let me = h.app.data.me;
    let others: Vec<u64> = h
        .app
        .data
        .members
        .iter()
        .filter(|m| m.id != me)
        .map(|m| m.id)
        .take(2)
        .collect();
    let general = h.channel_id("general");
    h.app.huddle.channel = Some(general);
    h.app.huddle.joined = true;
    // on for over an hour: the timer at its widest ("1:02:03")
    h.app.huddle.since = Some(std::time::Instant::now() - std::time::Duration::from_secs(3723));
    let person = |id: u64, dev: &str, me: bool| wb_voice::Person {
        identity: format!("{}-{}", id, dev),
        name: String::new(),
        me,
        speaking: !me,
        muted: false,
        heard: 0.0,
        camera: false,
        screen: false,
        hand: false,
    };
    h.app.huddle.people = vec![person(me, "dev1", true)];
    for (i, id) in others.iter().enumerate() {
        h.app
            .huddle
            .people
            .push(person(*id, &format!("dev{}", i + 2), false));
    }
    h.app.section = Section::Chat;
    h.app.chat.open = Some(general);
    h.settle();
}

/// The huddle bar sits over the message box, clear of its Message / Post /
/// Ask tabs and of the sidebar, inside the window however narrow (it
/// covered the top of the tabs, the sidebar's "Today & Overdue" beside a
/// narrow page, and ran past both edges of a compact window); the screen
/// chooser and its no-permission note fit the window too (they started left
/// of it).
#[test]
fn huddle_bar_and_screen_chooser_fit_the_window() {
    use crate::i18n::{set_lang, Lang};
    for lang in [Lang::En, Lang::Ko] {
        for (w, hh) in [
            (1440.0, 900.0),
            (960.0, 560.0),
            (700.0, 640.0),
            (460.0, 640.0),
            (360.0, 640.0),
        ] {
            for chooser in [None, Some(false), Some(true)] {
                let mut h = Ui1::sized(w, hh);
                set_lang(lang);
                in_huddle(&mut h);
                if let Some(denied) = chooser {
                    h.app.huddle.share_menu = true;
                    if denied {
                        h.app.huddle.screen_problem = Some(wb_voice::ScreenTrouble::NotAllowed);
                    }
                    h.settle();
                }
                let what = format!("{:?} {}x{} chooser {:?}", lang, w, hh, chooser);
                let window = Rect::from_min_max(pos2(0.0, 0.0), h.size.to_pos2());
                let bar = h
                    .ctx
                    .memory(|m| m.area_rect(egui::Id::new("huddle_bar")))
                    .unwrap_or_else(|| panic!("{}: the bar", what));
                // (the message box's tabs, not the header's Ask button)
                let tabs: Vec<Rect> = ["Message", "Post", "Ask"]
                    .iter()
                    .map(|n| h.rect(n))
                    .filter(|r| r.center().y > h.size.y / 2.0)
                    .collect();
                let today = h
                    .has(tr("Today & Overdue"))
                    .then(|| h.rect(tr("Today & Overdue")));
                let menu = h
                    .ctx
                    .memory(|m| m.area_rect(egui::Id::new("huddle_share_menu")));
                let buttons: Vec<(&str, Rect)> = [
                    "Mute",
                    "Microphone and speaker",
                    "Turn off sound",
                    "Video",
                    "Choose a camera",
                    "Share screen",
                    "Raise hand",
                    "Reactions",
                    "Open the huddle's conversation",
                    "Leave",
                    "Huddle in a small window",
                ]
                .iter()
                .map(|n| (*n, h.rect(n)))
                .collect();
                let cut = h.cut_texts(window);
                let clock = h
                    .tree
                    .iter()
                    .find(|(n, _)| n.starts_with("Huddle time 1:02:0"))
                    .map(|(_, r)| *r)
                    .unwrap_or_else(|| panic!("{}: the timer", what));
                let status = h.painted_text(&h.app.huddle_status())[0].0;
                set_lang(Lang::En);
                // the timer in the title row, clear of who is there and the
                // small window's button
                assert!(bar.contains_rect(clock), "{}: timer {:?}", what, clock);
                for (n, r) in [
                    ("status", status),
                    ("button", h.rect("Huddle in a small window")),
                ] {
                    assert!(
                        !clock.intersects(r),
                        "{}: timer {:?} over the {} {:?}",
                        what,
                        clock,
                        n,
                        r
                    );
                }
                assert!(window.contains_rect(bar), "{}: bar {:?}", what, bar);
                // every button inside the card (more rows when narrow)
                for (n, r) in &buttons {
                    assert!(
                        bar.contains_rect(*r),
                        "{}: {} {:?} outside the card {:?}",
                        what,
                        n,
                        r,
                        bar
                    );
                }
                for t in &tabs {
                    assert!(
                        !bar.intersects(*t),
                        "{}: bar {:?} over a tab {:?}",
                        what,
                        bar,
                        t
                    );
                }
                if let Some(r) = today {
                    assert!(
                        !bar.intersects(r),
                        "{}: bar {:?} over the sidebar {:?}",
                        what,
                        bar,
                        r
                    );
                }
                if chooser.is_some() {
                    let m = menu.unwrap_or_else(|| panic!("{}: the chooser", what));
                    assert!(window.contains_rect(m), "{}: chooser {:?}", what, m);
                    assert!(
                        !m.intersects(bar),
                        "{}: chooser {:?} over the bar {:?}",
                        what,
                        m,
                        bar
                    );
                }
                assert!(cut.is_empty(), "{}: cut {:?}", what, cut);
            }
        }
    }
}

/// The huddle bar is dragged out of the way with the mouse (it came up over
/// the middle of the page and stayed there): it follows the pointer from its
/// title row or from a button pressed and moved (which then doesn't press),
/// the spot it was picked up by stays under the pointer (it trailed by the
/// first few points of a slow drag), its buttons still click where it went,
/// it stays on the page clear of the rail, the top bar and the window's
/// edges (it sat on slivers of them in a corner), and the next huddle comes
/// up where it was left.
#[test]
fn huddle_bar_moves_where_it_is_dragged() {
    let mut h = Ui1::new();
    in_huddle(&mut h);
    let bar = |h: &Ui1| {
        h.ctx
            .memory(|m| m.area_rect(egui::Id::new("huddle_bar")))
            .expect("the bar")
    };
    let start = bar(&h);
    // the title row: an open hand over it (the pointer is on the window, as
    // it is for a person)
    let title = pos2(start.left() + 120.0, start.top() + 23.0);
    h.hover(title);
    assert_eq!(h.cursor, egui::CursorIcon::Grab);
    h.drag_by(title, title + vec2(-400.0, -200.0));
    let moved = bar(&h);
    assert!(
        (moved.min - (start.min + vec2(-400.0, -200.0))).length() < 1.5,
        "follows the pointer: {:?} -> {:?}",
        start,
        moved
    );
    assert_eq!(moved.size(), start.size(), "as large as before");
    // its buttons still work where it went
    h.click("Mute");
    assert!(h.app.huddle.muted);
    // a button pressed and moved moves the card and isn't pressed
    let leave = h.rect("Leave").center();
    h.drag_by(leave, leave + vec2(150.0, 60.0));
    assert!(h.app.huddle.channel.is_some(), "still in the huddle");
    let moved = bar(&h);
    assert!(h.rect("Leave").contains(leave + vec2(150.0, 60.0)));
    // press, then move through these points a frame each, then let go
    let drag_through = |h: &mut Ui1, points: &[Pos2]| {
        h.frame(vec![egui::Event::PointerMoved(points[0])]);
        h.frame(vec![egui::Event::PointerButton {
            pos: points[0],
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Default::default(),
        }]);
        for p in &points[1..] {
            h.frame(vec![egui::Event::PointerMoved(*p)]);
        }
        h.frame(vec![egui::Event::PointerButton {
            pos: *points.last().unwrap(),
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: Default::default(),
        }]);
        h.settle();
    };
    // a slow start, two points a frame: none of it is lost
    let title = pos2(moved.left() + 120.0, moved.top() + 23.0);
    let slow: Vec<Pos2> = (0..=15)
        .map(|i| title + vec2(2.0 * i as f32, 0.0))
        .collect();
    drag_through(&mut h, &slow);
    let slowed = bar(&h);
    assert!(
        (slowed.min - (moved.min + vec2(30.0, 0.0))).length() < 0.5,
        "all 30 points: {:?} -> {:?}",
        moved,
        slowed
    );
    // past the window's corner and back in one drag: it stops at the
    // page's edges, and the spot it was picked up by comes back under the
    // pointer
    let window = Rect::from_min_max(pos2(0.0, 0.0), h.size.to_pos2());
    let title = pos2(slowed.left() + 120.0, slowed.top() + 23.0);
    let far = title + vec2(3000.0, 3000.0);
    let mut there: Vec<Pos2> = (0..=12)
        .map(|i| title + (far - title) * (i as f32 / 12.0))
        .collect();
    there.extend((1..=12).map(|i| far + (title + vec2(-50.0, 0.0) - far) * (i as f32 / 12.0)));
    let mut seen = None;
    for (i, p) in there.iter().enumerate() {
        if i == 0 {
            h.frame(vec![egui::Event::PointerMoved(*p)]);
            h.frame(vec![egui::Event::PointerButton {
                pos: *p,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Default::default(),
            }]);
        } else {
            h.frame(vec![egui::Event::PointerMoved(*p)]);
        }
        if i == 12 {
            seen = Some(bar(&h));
        }
    }
    h.frame(vec![egui::Event::PointerButton {
        pos: *there.last().unwrap(),
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: Default::default(),
    }]);
    h.settle();
    let corner = seen.unwrap();
    assert!(
        (corner.right() - (window.right() - 6.0)).abs() < 0.5
            && (corner.bottom() - (window.bottom() - 6.0)).abs() < 0.5,
        "6 points from the window's corner, as the rail is: {:?}",
        corner
    );
    let back = bar(&h);
    assert!(
        (back.min - (slowed.min + vec2(-50.0, 0.0))).length() < 0.5,
        "picked-up spot under the pointer: {:?} -> {:?}",
        slowed,
        back
    );
    // the other corner: clear of the rail (58 wide) and the top bar (40 high)
    let title = pos2(back.left() + 120.0, back.top() + 23.0);
    h.drag_by(title, title + vec2(-3000.0, -3000.0));
    let top_left = bar(&h);
    assert!(
        (top_left.left() - (58.0 + 6.0)).abs() < 0.5 && (top_left.top() - (40.0 + 6.0)).abs() < 0.5,
        "beside the rail, under the top bar: {:?}",
        top_left
    );
    // at the top, the screen chooser still fits above it
    h.click("Share screen");
    assert!(h.app.huddle.share_menu);
    let menu = h
        .ctx
        .memory(|m| m.area_rect(egui::Id::new("huddle_share_menu")))
        .expect("the chooser");
    assert!(window.contains_rect(menu), "chooser {:?}", menu);
    assert!(
        !menu.intersects(bar(&h)),
        "chooser {:?} over the bar {:?}",
        menu,
        bar(&h)
    );
    // closed, it goes back up where it was put
    h.app.huddle.share_menu = false;
    h.settle();
    let back = bar(&h);
    assert!(
        (back.min - top_left.min).length() < 0.5,
        "back at the top: {:?}",
        back
    );
    // the next huddle comes up there too
    h.app.leave_huddle();
    h.settle();
    in_huddle(&mut h);
    assert!((bar(&h).min - back.min).length() < 1.5);
}

/// Turn off sound, beside the microphone: the others' sound goes off and the
/// microphone with it (no one's answer would be heard); turning it back on
/// puts the microphone back as it was, and unmuting while the sound is off
/// turns the sound back on.
#[test]
fn huddle_turns_off_the_others_sound_and_the_microphone_with_it() {
    let mut h = Ui1::new();
    in_huddle(&mut h);
    // the pointer is on the window, as it is for a person
    h.hover(pos2(900.0, 450.0));
    let mic = h.rect("Mute");
    let sound = h.rect("Turn off sound");
    assert!(
        (sound.center().y - mic.center().y).abs() < 1.0 && sound.left() > mic.right(),
        "right of the microphone: {:?} {:?}",
        mic,
        sound
    );

    // the microphone was on: off with the sound, back on with it
    h.click("Turn off sound");
    assert!(h.app.huddle.deafened && h.app.huddle.muted);
    assert!(h.has("Turn on sound") && h.has("Unmute"));
    h.click("Turn on sound");
    assert!(!h.app.huddle.deafened && !h.app.huddle.muted);
    assert!(h.has("Turn off sound") && h.has("Mute"));

    // muted before: still muted when the sound comes back
    h.click("Mute");
    h.click("Turn off sound");
    h.click("Turn on sound");
    assert!(!h.app.huddle.deafened && h.app.huddle.muted);

    // unmuting with the sound off: talking means hearing, the sound comes back
    h.click("Turn off sound");
    h.click("Unmute");
    assert!(!h.app.huddle.deafened && !h.app.huddle.muted);
    assert!(h.has("Turn off sound"));

    // a new huddle starts with the sound on
    h.click("Turn off sound");
    h.app.leave_huddle();
    assert!(!h.app.huddle.deafened && !h.app.huddle.muted);
}

/// Raise hand, reactions and the microphone, speaker and camera menus: the
/// hand shows on your tile and the button turns to Lower hand, a reaction
/// picked (or one that comes from someone else) floats over the sender's
/// tile, and a device picked in its menu is the one used.
#[test]
fn huddle_raises_a_hand_reacts_and_picks_devices() {
    let mut h = Ui1::new();
    in_huddle(&mut h);
    let me = h.app.data.me;
    let my_name = h.app.data.member(me).unwrap().name.clone();
    let mine = format!("{} (you), listening", my_name);
    assert!(h.has(&mine));

    // the hand goes up on your tile, and down again
    h.click("Raise hand");
    assert!(h.app.huddle.hand);
    assert!(h.has(&format!("{}, hand raised", mine)));
    h.click("Lower hand");
    assert!(!h.app.huddle.hand);
    assert!(h.has(&mine));
    // someone else's raised hand shows on theirs
    h.app.huddle.people[1].hand = true;
    let them = h.app.huddle.people[1].clone();
    let their_name = h
        .app
        .data
        .member(them.member().unwrap())
        .unwrap()
        .name
        .clone();
    h.settle();
    assert!(h.has(&format!("{}, speaking, hand raised", their_name)));

    // reactions: the menu opens above its button, a pick closes it and the
    // reaction floats over your tile
    h.click("Reactions");
    assert_eq!(
        h.app.huddle.menu,
        Some(crate::app::huddle::HuddleMenu::Reactions)
    );
    let clap = "\u{1F44F}";
    assert!(h.rect(&format!("React {}", clap)).bottom() < h.rect("Reactions").top());
    h.click(&format!("React {}", clap));
    assert!(h.app.huddle.menu.is_none());
    assert!(h
        .app
        .huddle
        .reactions
        .iter()
        .any(|(who, e, _)| who == wb_voice::ME && e == clap));
    // it rises at 30 frames a second, not with a redraw asked for at
    // once every frame
    h.settle();
    assert!(
        h.repaint_delay > std::time::Duration::ZERO
            && h.repaint_delay <= std::time::Duration::from_millis(40),
        "{:?}",
        h.repaint_delay
    );
    // and they go after a few seconds
    let long_ago = std::time::Instant::now() - std::time::Duration::from_secs(10);
    for r in h.app.huddle.reactions.iter_mut() {
        r.2 = long_ago;
    }
    h.settle();
    assert!(h.app.huddle.reactions.is_empty());

    // the microphone's arrow lists the microphones and speakers; the first
    // is checked until another is picked
    h.app.huddle.mics = vec![
        wb_voice::Device {
            id: "m1".into(),
            name: "MacBook Microphone".into(),
        },
        wb_voice::Device {
            id: "m2".into(),
            name: "USB Microphone".into(),
        },
    ];
    h.app.huddle.speakers = vec![wb_voice::Device {
        id: "s1".into(),
        name: "MacBook Speakers".into(),
    }];
    h.click("Microphone and speaker");
    assert_eq!(
        h.app.huddle.menu,
        Some(crate::app::huddle::HuddleMenu::Devices)
    );
    assert!(h.has("MacBook Microphone") && h.has("MacBook Speakers"));
    h.click("USB Microphone");
    assert_eq!(h.app.huddle.mic.as_deref(), Some("m2"));
    assert!(h.app.huddle.menu.is_none());
    // a click elsewhere closes a menu without picking
    h.click("Microphone and speaker");
    assert!(h.app.huddle.menu.is_some());
    let away = h.rect("Message").center();
    h.click_at(away);
    assert!(h.app.huddle.menu.is_none());
    assert_eq!(h.app.huddle.mic.as_deref(), Some("m2"));

    // Noise reduction is on until turned off; the menu stays open to show it
    assert!(h.app.huddle.noise_reduction);
    h.click("Microphone and speaker");
    h.click("Noise reduction");
    assert!(!h.app.huddle.noise_reduction);
    assert!(h.app.huddle.menu.is_some());
    h.click_at(away);

    // the camera's arrow lists the cameras
    h.click("Choose a camera");
    assert!(h.has("Test camera"));
    h.click("Test camera");
    assert_eq!(h.app.huddle.camera_pick.as_deref(), Some("Test camera"));
    // the picks stay for the next huddle
    h.app.leave_huddle();
    assert_eq!(h.app.huddle.mic.as_deref(), Some("m2"));
    assert_eq!(h.app.huddle.camera_pick.as_deref(), Some("Test camera"));
    assert!(!h.app.huddle.noise_reduction);
}

/// Recording a huddle for meeting notes: Record shows only when the
/// server's call token said it can record; pressing it asks the server
/// (not connected here: it says so and Record goes back to off after a
/// while); the server's recorder in the call shows as "Recording" in the
/// title, not as a tile, and Stop recording replaces Record (for anyone in
/// the call, even when this computer's token didn't offer recording).
#[test]
fn huddle_records_for_meeting_notes() {
    let mut h = Ui1::new();
    in_huddle(&mut h);
    assert!(h.has("Raise hand"));
    assert!(
        !h.has("Record"),
        "no Record without the server saying it can"
    );

    h.app.huddle.can_record = true;
    h.settle();
    h.click("Record");
    assert!(h.app.huddle.record_want.is_some_and(|(on, _)| on));
    assert_eq!(
        h.app.toast.as_ref().map(|t| t.0.as_str()),
        Some("Not connected to the server right now.")
    );
    // shown as pressed until the recorder comes (or a while passes)
    assert!(h.has("Stop recording"));
    h.app.huddle.record_want = Some((
        true,
        std::time::Instant::now() - std::time::Duration::from_secs(60),
    ));
    h.settle();
    assert!(h.app.huddle.record_want.is_none());
    assert!(h.has("Record"));

    // the recorder joins: "Recording" in the title, no tile for it
    let mut people = h.app.huddle.people.clone();
    let tiles_before = people.len();
    people.push(wb_voice::Person {
        identity: wb_net::RECORDER_IDENTITY.into(),
        name: "Recording".into(),
        me: false,
        speaking: false,
        muted: true,
        heard: 0.0,
        camera: false,
        screen: false,
        hand: false,
    });
    h.app.huddle.can_record = false;
    h.app.huddle_people(people);
    h.settle();
    assert!(h.app.huddle.recording);
    assert_eq!(h.app.huddle.people.len(), tiles_before);
    assert!(
        h.has(&format!("Recording \u{00B7} {} people", tiles_before)),
        "the title says it is recorded"
    );
    assert!(h.has("Stop recording"), "anyone in the call may stop it");
    h.click("Stop recording");
    assert!(h.app.huddle.record_want.is_some_and(|(on, _)| !on));

    // the recorder leaves: back to before
    let people: Vec<_> = h
        .app
        .huddle
        .people
        .iter()
        .filter(|p| !wb_net::is_recorder(&p.identity))
        .cloned()
        .collect();
    h.app.huddle_people(people);
    h.settle();
    assert!(!h.app.huddle.recording && h.app.huddle.record_want.is_none());
    assert!(h.has(&format!("{} people", tiles_before)));
    assert!(!h.has("Stop recording") && !h.has("Record"));

    // the server says it is writing the notes: the title and the message
    // say so, the message turning
    fn general_of(h: &mut Ui1) -> &mut crate::model::Channel {
        let id = h.channel_id("general");
        h.app.data.channels.iter_mut().find(|c| c.id == id).unwrap()
    }
    let me = h.app.data.me;
    let said = "Recording ended. Writing the meeting notes; this takes a few minutes.";
    let writing: crate::model::Message = serde_json::from_value(serde_json::json!({
        "id": 9_001, "author": me, "text": said,
        "ts": crate::model::now_ts(), "event": "writing_notes",
    }))
    .unwrap();
    general_of(&mut h).messages.push(writing);
    h.settle();
    let status = format!(
        "Writing meeting notes\u{2026} \u{00B7} {} people",
        tiles_before
    );
    assert!(h.has(&status), "the title says the notes are coming");
    assert!(h.has("Writing meeting notes"), "the message turns");
    assert!(!h.painted_text(said).is_empty());

    // the notes are done: that message links them, nothing turns
    let m = general_of(&mut h)
        .messages
        .iter_mut()
        .find(|m| m.id == 9_001)
        .unwrap();
    m.text = "Meeting notes: [Meeting notes: #general](workboard://doc/1)".into();
    m.event = None;
    h.settle();
    assert!(h.has(&format!("{} people", tiles_before)));
    assert!(!h.has(&status) && !h.has("Writing meeting notes"));
}

/// Who makes the join sound play: someone else who comes in after you, not
/// those already there, you, or someone whose connection only dropped.
#[test]
fn huddle_sounds_when_someone_comes_in() {
    use std::time::{Duration, Instant};
    let person = |id: &str, me: bool| wb_voice::Person {
        identity: id.into(),
        name: String::new(),
        me,
        speaking: false,
        muted: false,
        heard: 0.0,
        camera: false,
        screen: false,
        hand: false,
    };
    let (me, a, b) = (person("1", true), person("2", false), person("3", false));
    let mut rt = crate::app::huddle::HuddleRt::default();
    let t = Instant::now();
    let at = |s: u64| t + Duration::from_secs(s);
    assert!(
        !rt.take_people(vec![me.clone(), a.clone()], t),
        "there already"
    );
    assert!(rt.take_people(vec![me.clone(), a.clone(), b.clone()], at(1)));
    let mut talking = b.clone();
    talking.speaking = true;
    assert!(!rt.take_people(vec![me.clone(), a.clone(), talking], at(2)));
    // my own connection drops: everyone goes and is back
    assert!(!rt.take_people(vec![me.clone()], at(3)));
    assert!(!rt.take_people(vec![me.clone(), a.clone(), b.clone()], at(6)));
    // left for good, then in again
    assert!(!rt.take_people(vec![me.clone(), a.clone()], at(10)));
    assert!(rt.take_people(vec![me, a, b], at(60)));
}

/// The same in Korean: the title and the button's tip read in Korean.
#[test]
fn huddle_recording_reads_in_korean() {
    let mut h = Ui1::new();
    crate::i18n::set_lang(crate::i18n::Lang::Ko);
    in_huddle(&mut h);
    h.app.huddle.can_record = true;
    h.settle();
    assert!(h.has("Record"), "the button's access name stays English");
    let mut people = h.app.huddle.people.clone();
    people.push(wb_voice::Person {
        identity: wb_net::RECORDER_IDENTITY.into(),
        name: "녹음 중".into(),
        me: false,
        speaking: false,
        muted: true,
        heard: 0.0,
        camera: false,
        screen: false,
        hand: false,
    });
    h.app.huddle_people(people);
    h.settle();
    assert!(h.app.huddle_status().starts_with("녹음 중 \u{00B7} "));
    assert!(!h.painted_text(&h.app.huddle_status()).is_empty());
    crate::i18n::set_lang(crate::i18n::Lang::En);
}

/// The huddle's timer: how long it has gone on, counted from when its room
/// began on the server (so everyone in it sees the same), at the right of
/// the title row and in the small window; none while connecting.
#[test]
fn huddle_shows_how_long_it_has_gone_on() {
    use crate::app::huddle::{began_at, call_clock};
    use std::time::{Duration, Instant};
    assert_eq!(call_clock(5), "00:05");
    assert_eq!(call_clock(754), "12:34");
    assert_eq!(call_clock(3723), "1:02:03");
    // from the room's start on the server's clock; from now when the server
    // doesn't say, or when its clock is ahead of this computer's
    let now = Instant::now();
    let now_ms = 1_800_000_000_000;
    let ago = |t: Instant| now.duration_since(t).as_secs();
    assert_eq!(ago(began_at(Some(now_ms - 90_000), now_ms, now)), 90);
    assert_eq!(ago(began_at(None, now_ms, now)), 0);
    assert_eq!(ago(began_at(Some(now_ms + 5_000), now_ms, now)), 0);

    let mut h = Ui1::new();
    in_huddle(&mut h);
    let timer = |h: &Ui1| {
        h.tree
            .iter()
            .find(|(n, _)| n.starts_with("Huddle time"))
            .map(|(n, r)| (n.clone(), *r))
    };
    // connecting: no timer yet
    h.app.huddle.joined = false;
    h.app.huddle.since = None;
    h.settle();
    assert!(timer(&h).is_none());
    // in it, 65 seconds after the huddle began (a slow test runner may
    // see a few seconds more)
    h.app.huddle.joined = true;
    h.app.huddle.since = Some(Instant::now() - Duration::from_secs(65));
    h.settle();
    let (name, clock) = timer(&h).expect("the timer");
    assert!(name.starts_with("Huddle time 01:0"), "{}", name);
    let shown = name.trim_start_matches("Huddle time ");
    assert!(!h.painted_text(shown).is_empty());
    let pop = h.rect("Huddle in a small window");
    assert!(
        clock.right() <= pop.left() && (clock.center().y - pop.center().y).abs() < 3.0,
        "at the right of the title row, before the button: {:?} {:?}",
        clock,
        pop
    );
    // it moves on by itself: a frame is asked for by the next second (seen
    // on a window of its own: in the app a blinking caret asks for more)
    let asks = |app: &App| {
        let ctx = egui::Context::default();
        // (egui asks for a second frame after the first)
        let _ = ctx.run(Default::default(), |_| {});
        let out = ctx.run(Default::default(), |ctx| app.huddle_clock_repaint(ctx));
        out.viewport_output[&egui::ViewportId::ROOT].repaint_delay
    };
    assert!(asks(&h.app) <= Duration::from_secs(1), "{:?}", asks(&h.app));
    h.app.huddle.joined = false;
    assert_eq!(
        asks(&h.app),
        Duration::MAX,
        "nothing to move while connecting"
    );
    h.app.huddle.joined = true;

    // in the small window too, inside it
    h.click("Huddle in a small window");
    assert!(h.app.mini_has_huddle());
    let (name, clock) = timer(&h).expect("the timer in the small window");
    assert!(name.starts_with("Huddle time 01:0"), "{}", name);
    assert!(h.rect("mini_window").contains_rect(clock));
}

/// The headphones drawn in `row`, if any: the box their two green ear
/// cups fill.
fn headphones_in(h: &Ui1, row: Rect) -> Option<Rect> {
    let green = crate::app::huddle::HUDDLE_GREEN;
    let cups = h.shapes_where(|s| match s {
        egui::Shape::Rect(r) if r.fill == green && row.contains_rect(r.rect) => Some(r.rect),
        _ => None,
    });
    (cups.len() == 2).then(|| cups[0].union(cups[1]))
}

/// The sidebar's row with this name.
fn side_row(h: &Ui1, name: &str) -> Rect {
    h.tree
        .iter()
        .find(|(n, r)| n == name && r.left() < 400.0 && (r.height() - 30.0).abs() < 1.0)
        .map(|(_, r)| *r)
        .unwrap_or_else(|| panic!("no sidebar row {name:?}"))
}

/// Whether resting the pointer on `row` brings up a tip saying `text`.
fn row_tip(h: &mut Ui1, row: Rect, text: &str) -> bool {
    h.hover(pos2(row.left() + 40.0, row.center().y));
    for _ in 0..30 {
        h.frame(vec![]);
    }
    let shown = !h.painted_text(text).is_empty();
    h.hover(pos2(900.0, 450.0));
    shown
}

/// A huddle going on shows as green headphones in the sidebar: by its
/// channel, with who is in it on hover, and by the DM of each person in a
/// huddle, with where it is; left of an unread count, not over it, and
/// not over the name. They go when it ends or the server can't be reached.
#[test]
fn the_sidebar_marks_huddles_going_on_and_the_people_in_them() {
    // tall enough for every channel and DM without scrolling
    let mut h = Ui1::sized(1440.0, 1500.0);
    // on a team server (huddles go through it)
    h.app.data.extra.shared = Some(crate::sync::SharedCfg {
        folder: String::new(),
        device: "dev1".into(),
        tag: 5,
        server: Some("127.0.0.1:1".into()),
    });
    // the pointer is on the window, as it is for a person
    h.hover(pos2(900.0, 450.0));
    let general = h.channel_id("general");
    let redesign = h.channel_id("website-redesign");
    let names = ["general", "website-redesign", "Alex Kim", "Sam Lee"];
    let marked = |h: &Ui1| names.map(|n| headphones_in(h, side_row(h, n)).is_some());
    assert_eq!(marked(&h), [false; 4], "no huddle going on");

    // the server says: Alex is in #general's huddle, Sam in one I can't see
    let calls = |general: Option<u64>| {
        let mut c = vec![wb_net::LiveCall {
            channel: None,
            members: vec![3],
        }];
        c.extend(general.map(|g| wb_net::LiveCall {
            channel: Some(g),
            members: vec![2],
        }));
        wb_net::Event::Calls(c)
    };
    h.app.take_net_events(vec![calls(Some(general))]);
    h.settle();
    assert_eq!(marked(&h), [true, false, true, true]);
    let row = side_row(&h, "general");
    assert!(row_tip(&mut h, row, "Huddle going on: Alex Kim"));
    let row = side_row(&h, "Alex Kim");
    assert!(row_tip(&mut h, row, "In a huddle in #general"));
    let row = side_row(&h, "Sam Lee");
    assert!(row_tip(&mut h, row, "In a huddle"));

    // Alex's DM has an unread message: the headphones sit left of its count
    let alex = side_row(&h, "Alex Kim");
    let phones = headphones_in(&h, alex).unwrap();
    let danger = h.app.t().danger;
    let pill = h.shapes_where(|s| match s {
        egui::Shape::Rect(r) if r.fill == danger && alex.contains_rect(r.rect) => Some(r.rect),
        _ => None,
    });
    assert_eq!(pill.len(), 1, "the unread count shows");
    assert!(
        phones.right() + 4.0 <= pill[0].left(),
        "{phones:?} {:?}",
        pill[0]
    );
    // and right of the name
    let name = h.painted_text("Alex Kim");
    assert!(name
        .iter()
        .any(|(r, _)| alex.contains_rect(*r) && r.right() < phones.left()));

    // I'm in #website-redesign's huddle: it shows there too, with me in it
    h.app.huddle.channel = Some(redesign);
    h.app.huddle.joined = true;
    h.settle();
    assert_eq!(marked(&h), [true, true, true, true]);
    let row = side_row(&h, "website-redesign");
    assert!(row_tip(&mut h, row, "Huddle going on: Me"));

    // I leave, Alex's ends: only Sam's (somewhere I can't see) is left
    h.app.leave_huddle();
    h.app.take_net_events(vec![calls(None)]);
    h.settle();
    assert_eq!(marked(&h), [false, false, false, true]);

    // the connection drops: nothing is known about huddles any more
    h.app
        .take_net_events(vec![wb_net::Event::Status(wb_net::Status::Reconnecting(
            "gone".into(),
        ))]);
    h.settle();
    assert_eq!(marked(&h), [false; 4]);
}

/// In a huddle, the app tells the server once, and again on each new
/// connection; leaving, that it left.
#[test]
fn the_app_tells_the_server_which_huddle_it_is_in() {
    let mut h = Ui1::new();
    let general = h.channel_id("general");
    h.app.sync_rt.net_status = Some(wb_net::Status::Connected);
    h.app.huddle.channel = Some(general);
    h.app.call_in_tick();
    assert_eq!(h.app.sync_rt.call_told, None, "still joining: not yet");
    h.app.huddle.joined = true;
    h.app.call_in_tick();
    assert_eq!(h.app.sync_rt.call_told, Some(general));
    // a new connection knows nothing of it: told again once connected
    h.app
        .take_net_events(vec![wb_net::Event::Status(wb_net::Status::Reconnecting(
            "gone".into(),
        ))]);
    h.app.call_in_tick();
    assert_eq!(h.app.sync_rt.call_told, None);
    h.app
        .take_net_events(vec![wb_net::Event::Status(wb_net::Status::Connected)]);
    h.app.call_in_tick();
    assert_eq!(h.app.sync_rt.call_told, Some(general));
    h.app.leave_huddle();
    h.app.call_in_tick();
    assert_eq!(h.app.sync_rt.call_told, None);
}

/// What the team server posts for someone (a huddle being recorded, its
/// meeting notes) comes from the workspace's own bot: its name and APP,
/// not the person's name. Their own message right after starts under their
/// name again, and Up edits their message, not the bot's after it. Only the
/// owner names the bot (Settings > General, on a team server), and its
/// messages, earlier ones too, go by the new name.
#[test]
fn the_workspace_bot_posts_under_its_name_and_only_the_owner_renames_it() {
    let mut h = Ui1::new();
    let cid = h.channel_id("general");
    let me = h.app.data.me;
    let my_name = h.app.who(me);
    let now = now_ts();
    let msg = |id: u64, text: &str, ts: i64, bot: bool| -> Message {
        let mut m: Message = serde_json::from_value(
            serde_json::json!({"id": id, "author": me, "text": text, "ts": ts}),
        )
        .unwrap();
        if bot {
            m.bot = Some(wb_net::BOT_NAME.into());
            m.workboard_bot = true;
        }
        m
    };
    // posted for me: the bot's "recording", my own words, the bot's notes
    let c = h
        .app
        .data
        .channels
        .iter_mut()
        .find(|c| c.id == cid)
        .unwrap();
    c.messages.push(msg(
        91_001,
        "Started recording this huddle.",
        now - 60,
        true,
    ));
    c.messages.push(msg(91_002, "Sounds good", now - 50, false));
    c.messages
        .push(msg(91_003, "Meeting notes: Kickoff", now - 40, true));
    h.app.section = Section::Chat;
    h.app.chat.open = Some(cid);
    h.settle();
    // `name` heads the row of `text` (just above it, lined up with it)
    let heads = |h: &Ui1, name: &str, text: &str| -> bool {
        let t = h.rect(text);
        h.tree.iter().any(|(n, r)| {
            n == name
                && r.bottom() <= t.top() + 2.0
                && t.top() - r.bottom() < 30.0
                && (r.left() - t.left()).abs() < 4.0
        })
    };
    assert!(heads(&h, "Workboard", "Started recording this huddle."));
    assert!(heads(&h, "Workboard", "Meeting notes: Kickoff"));
    assert!(!heads(&h, &my_name, "Started recording this huddle."));
    assert!(
        heads(&h, &my_name, "Sounds good"),
        "my own words start under my name again"
    );
    // and says it's an app, which my row doesn't
    let app_on_row = |h: &Ui1, text: &str| -> bool {
        let t = h.rect(text);
        h.tree
            .iter()
            .any(|(n, r)| n == "APP" && r.bottom() <= t.top() + 2.0 && t.top() - r.bottom() < 30.0)
    };
    assert!(app_on_row(&h, "Started recording this huddle."));
    assert!(app_on_row(&h, "Meeting notes: Kickoff"));
    assert!(!app_on_row(&h, "Sounds good"));
    // Up in the empty box: my words, not the bot's notes after them
    let p = h.find("Message composer").unwrap();
    h.hover(p);
    h.click("Message composer");
    h.key(egui::Key::ArrowUp);
    assert_eq!(h.app.chat.edit.as_ref().map(|e| e.1), Some(91_002));
    h.key(egui::Key::Escape);

    // the owner, on the team server, names the bot
    h.app.data.extra.shared = Some(crate::sync::SharedCfg {
        folder: String::new(),
        device: "dev1".into(),
        tag: 5,
        server: Some("127.0.0.1:1".into()),
    });
    h.app.sync_rt.net_status = Some(wb_net::Status::Connected);
    h.app.sync_rt.role = Some(wb_net::Role::Owner);
    h.app.open_settings("General");
    h.settle();
    assert!(h.has("Bot name"));
    h.click("Workspace bot name");
    h.type_text("Chagok bot");
    h.click("Save");
    assert_eq!(h.app.data.extra.bot_name, "Chagok bot");
    h.app.section = Section::Chat;
    h.settle();
    assert!(
        heads(&h, "Chagok bot", "Started recording this huddle."),
        "earlier messages go by the new name"
    );
    assert!(heads(&h, "Chagok bot", "Meeting notes: Kickoff"));
    // an admin doesn't see it (General is the owner's)
    h.app.sync_rt.role = Some(wb_net::Role::Admin);
    h.app.open_settings("General");
    h.settle();
    assert!(!h.has("Workspace bot name"));
    // without a team server there is no bot to name
    let mut local = Ui1::new();
    local.app.open_settings("General");
    local.settle();
    assert!(local.has("Workspace name") && !local.has("Workspace bot name"));
}

/// The owner gives the bot an icon of their own (Settings > General): the
/// picture's middle square, kept like a profile photo, drawn by the bot's
/// messages in place of the app's icon. Nothing changes before Save, a
/// picture chosen then cancelled is dropped, and Use app icon goes back.
#[test]
fn the_owner_gives_the_bot_an_icon_and_its_messages_show_it() {
    let mut h = Ui1::new();
    let cid = h.channel_id("general");
    let me = h.app.data.me;
    let mut m: Message = serde_json::from_value(serde_json::json!(
        {"id": 92_001, "author": me, "text": "Started recording this huddle.", "ts": now_ts() - 60}
    ))
    .unwrap();
    m.bot = Some(wb_net::BOT_NAME.into());
    m.workboard_bot = true;
    let c = h
        .app
        .data
        .channels
        .iter_mut()
        .find(|c| c.id == cid)
        .unwrap();
    c.messages.push(m);
    h.app.data.extra.shared = Some(crate::sync::SharedCfg {
        folder: String::new(),
        device: "dev1".into(),
        tag: 5,
        server: Some("127.0.0.1:1".into()),
    });
    h.app.sync_rt.net_status = Some(wb_net::Status::Connected);
    h.app.sync_rt.role = Some(wb_net::Role::Owner);
    h.app.open_settings("General");
    h.settle();
    for s in ["Bot icon", "Bot icon preview", "Upload icon"] {
        assert!(h.has(s), "General shows {}", s);
    }
    assert!(!h.has("Use app icon"), "it's the app's icon already");
    // chosen, then cancelled: dropped
    crate::media::PICKED_PICTURE
        .with(|p| *p.borrow_mut() = Some(crate::app::tests::test_picture("bot.png", 300, 200)));
    h.click("Upload icon");
    h.until("the icon is ready", |h| {
        h.app
            .bot_icon_pick
            .as_ref()
            .is_some_and(|p| p.att.is_some())
    });
    h.settle();
    assert!(h.has("Use app icon"));
    assert!(
        h.app.data.extra.bot_icon.is_none(),
        "nothing changes before Save"
    );
    h.click("Cancel");
    assert!(h.app.bot_icon_pick.is_none(), "the chosen icon is dropped");
    assert!(h.app.data.extra.bot_icon.is_none());
    // chosen and saved
    h.app.open_settings("General");
    h.settle();
    assert!(
        !h.has("Use app icon"),
        "the cancelled icon doesn't come back"
    );
    crate::media::PICKED_PICTURE
        .with(|p| *p.borrow_mut() = Some(crate::app::tests::test_picture("bot.png", 300, 200)));
    h.click("Upload icon");
    h.until("the icon is ready", |h| {
        h.app
            .bot_icon_pick
            .as_ref()
            .is_some_and(|p| p.att.is_some())
    });
    h.settle();
    h.click("Save");
    let icon = h.app.data.extra.bot_icon.clone().expect("the bot's icon");
    assert!(h.app.bot_icon_pick.is_none());
    let path = h.app.files.local(&icon.file).expect("in the cache");
    let img = image::load_from_memory(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!((img.width(), img.height()), (200, 200), "its middle square");
    // the bot's message shows it, left of the bot's name
    h.app.section = Section::Chat;
    h.app.chat.open = Some(cid);
    h.until("the icon is decoded", |h| {
        crate::widgets::avatar_texture(&h.ctx, &icon.file).is_some()
    });
    h.settle();
    let tex = crate::widgets::avatar_texture(&h.ctx, &icon.file).unwrap();
    let painted: Vec<egui::Rect> = h
        .shapes
        .iter()
        .filter_map(|c| match &c.shape {
            egui::Shape::Rect(r) if r.brush.as_ref().is_some_and(|b| b.fill_texture_id == tex) => {
                Some(r.rect)
            }
            _ => None,
        })
        .collect();
    let text = h.rect("Started recording this huddle.");
    assert!(
        painted
            .iter()
            .any(|r| r.right() < text.left() && (r.top() - text.top()).abs() < 40.0),
        "the icon by the bot's message: {:?} (text {:?})",
        painted,
        text
    );
    // Use app icon goes back to the app's
    h.app.open_settings("General");
    h.settle();
    h.click("Use app icon");
    h.settle();
    assert!(!h.has("Use app icon"));
    h.click("Save");
    assert!(h.app.data.extra.bot_icon.is_none());
}

/// How long the window takes to put received pictures on its textures
/// (not run by `cargo test`):
///   cargo test --release -p workboard --bin workboard perf_huddle -- --ignored --nocapture
#[test]
#[ignore]
fn perf_huddle_textures() {
    let mut h = Ui1::new();
    let n = 100;
    for (w, hh) in [(1280u32, 720u32), (1920, 1080)] {
        let src = wb_voice::video::pattern_i420(w, hh, [200, 60, 60], 100);
        // four videos, each with a new picture every frame
        let keys = ["a", "b", "c", wb_voice::ME];
        let mut spent = std::time::Duration::ZERO;
        for i in 0..=n {
            for k in keys {
                let pic = std::sync::Arc::new(wb_voice::video::i420_to_picture(&src));
                h.app.huddle.pictures.insert(k.to_string(), (pic, true));
            }
            let t = std::time::Instant::now();
            h.app.huddle_textures(&h.ctx.clone());
            // (the first round makes the textures)
            if i > 0 {
                spent += t.elapsed();
            }
        }
        eprintln!(
            "PERF huddle textures {}x{}: {:.3} ms/picture ({} frames x {} pictures)",
            w,
            hh,
            spent.as_secs_f64() * 1000.0 / (n * keys.len()) as f64,
            n,
            keys.len()
        );
    }
}

/// A huddle's card says it ended once nobody is in it, with no Join button;
/// a later huddle in the conversation has its own card, and the earlier one
/// stays ended.
#[test]
fn a_huddle_card_says_it_ended_when_nobody_is_left() {
    let mut h = Ui1::new();
    let ch = h.app.data.channels[0].id;
    let post = |h: &mut Ui1, ts: i64| {
        let id = h.app.data.new_id();
        h.app.data.channels[0].messages.push(Message {
            goal: None,
            github: None,
            event: None,
            poll: None,
            votes: Default::default(),
            edited: None,
            imported: None,
            preview: None,
            forwarded: None,
            thread_of: None,
            copy_of: None,
            bot: None,
            workboard_bot: false,
            mentions: vec![],
            attachments: vec![],
            id,
            author: 2,
            text: "Started a huddle".into(),
            ts,
            reactions: vec![],
            replies: vec![],
            saved: false,
            task: None,
            post_title: None,
            post_type: String::new(),
            pinned: false,
            call: Some(format!("{}{}", crate::app::huddle::HUDDLE_PREFIX, ch)),
        });
    };
    let calls = |members: Vec<u64>| {
        let going = !members.is_empty();
        let one = wb_net::LiveCall {
            channel: Some(ch),
            members,
        };
        wb_net::Event::Calls(if going { vec![one] } else { vec![] })
    };
    let ended = |h: &Ui1| h.painted_text("Ended").len();
    // on a team server (huddles go through it)
    h.app.data.extra.shared = Some(crate::sync::SharedCfg {
        folder: String::new(),
        device: "dev1".into(),
        tag: 5,
        server: Some("127.0.0.1:1".into()),
    });
    h.app.section = Section::Chat;
    h.app.chat.open = Some(ch);
    post(&mut h, now_ts() - 600);
    h.settle();
    assert!(h.has("Join huddle"), "not known to be over");
    assert_eq!(ended(&h), 0);

    h.app.take_net_events(vec![calls(vec![2])]);
    h.settle();
    assert!(h.has("Join huddle"), "someone is in it");
    assert_eq!(ended(&h), 0);

    h.app.take_net_events(vec![calls(vec![])]);
    h.settle();
    assert!(!h.has("Join huddle"), "nobody is left");
    assert_eq!(ended(&h), 1);

    // another one starts: its card can come before word of who is in it
    post(&mut h, now_ts());
    h.settle();
    assert!(h.has("Join huddle"));
    assert_eq!(ended(&h), 1, "only the earlier card");

    // I'm in the new one: the earlier card still says it ended
    h.app.huddle.channel = Some(ch);
    h.app.huddle.joined = true;
    h.settle();
    assert_eq!(h.painted_text("You're in it").len(), 1);
    assert_eq!(ended(&h), 1);
}
