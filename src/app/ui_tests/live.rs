// Click-through tests for seeing each other on a shared page (live.rs):
// teammates' faces and pointers, my bubble on "/" and Cmd+/, and following
// someone from their face.

use super::*;
use wb_net::HerePage;

/// On a team server and connected (no real server: what the server says is
/// handed to the app as it would come).
fn connected(h: &mut Ui1) {
    h.app.data.extra.shared = Some(crate::sync::SharedCfg {
        folder: String::new(),
        device: "dev1".into(),
        tag: 5,
        server: Some("127.0.0.1:1".into()),
    });
    h.app.sync_rt.net_status = Some(wb_net::Status::Connected);
    h.app.sync_rt.role = Some(wb_net::Role::Member);
}

/// A new whiteboard, open.
fn open_board(h: &mut Ui1) -> HerePage {
    h.app.new_whiteboard();
    h.app.section = Section::Whiteboards;
    h.settle();
    board_page(h.app.sweep.wb.open.unwrap())
}

fn board_page(id: u64) -> HerePage {
    HerePage {
        kind: wb_net::HERE_WHITEBOARD.into(),
        id,
    }
}

/// Two teammates: (id, name shown).
fn teammates(h: &Ui1) -> [(u64, String); 2] {
    let me = h.app.data.me;
    let o: Vec<(u64, String)> = h
        .app
        .data
        .members
        .iter()
        .filter(|m| m.id != me)
        .map(|m| (m.id, m.shown().to_string()))
        .take(2)
        .collect();
    [o[0].clone(), o[1].clone()]
}

fn here(member: u64, page: Option<HerePage>, at: [f32; 2], say: Option<&str>) -> wb_net::Event {
    wb_net::Event::Here {
        member,
        page,
        at: Some(at),
        say: say.map(String::from),
    }
}

fn press_slash(h: &mut Ui1) {
    h.frame(vec![
        egui::Event::Key {
            key: egui::Key::Slash,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        },
        egui::Event::Text("/".into()),
    ]);
    h.settle();
}

#[test]
fn teammates_on_the_board_show_their_faces_and_pointers() {
    let mut h = Ui1::new();
    connected(&mut h);
    let wb = open_board(&mut h);
    let [(a, an), (b, bn)] = teammates(&h);
    // I say I'm on the board
    assert_eq!(h.app.live.told.as_ref().map(|t| &t.page), Some(&wb));
    assert!(!h.texts().iter().any(|t| t.starts_with("Viewing now")));

    // one teammate comes, pointing somewhere on the board
    h.app
        .take_net_events(vec![here(a, Some(wb.clone()), [200.0, 150.0], None)]);
    h.settle();
    assert!(h.has(&format!("Viewing now: {}", an)), "{:?}", h.texts());
    assert!(h.has(&format!("Follow {}", an)));
    assert!(!h.painted_text(&an).is_empty(), "their name by the pointer");
    let canvas = h.rect("Whiteboard canvas");
    let (tag, _) = h.painted_text(&an)[0];
    assert!(
        canvas.contains(tag.min),
        "the tag is on the board: {:?}",
        tag
    );
    // the faces sit under the zoom bar, in the board's top right corner
    let faces = h.rect(&format!("Viewing now: {}", an));
    assert!(faces.right() <= canvas.right() && faces.right() > canvas.right() - 40.0);
    assert!(faces.top() > canvas.top() + 40.0);

    // their bubble shows by their pointer
    h.app.take_net_events(vec![here(
        a,
        Some(wb.clone()),
        [200.0, 150.0],
        Some("look here"),
    )]);
    h.settle();
    assert!(!h.painted_text("look here").is_empty());

    // someone on another page isn't here
    let other = board_page(h.app.data.new_id());
    h.app
        .take_net_events(vec![here(b, Some(other), [0.0, 0.0], None)]);
    h.settle();
    assert!(h.has(&format!("Viewing now: {}", an)));
    assert!(h.painted_text(&bn).is_empty());

    // my own word from another computer never shows
    let me = h.app.data.me;
    h.app
        .take_net_events(vec![here(me, Some(wb.clone()), [10.0, 10.0], None)]);
    assert!(h.app.live.peers.iter().all(|p| p.member != me));

    // they leave: gone at once
    h.app.take_net_events(vec![wb_net::Event::Here {
        member: a,
        page: None,
        at: None,
        say: None,
    }]);
    h.settle();
    assert!(!h.texts().iter().any(|t| t.starts_with("Viewing now")));
    assert!(h.painted_text(&an).is_empty());

    // leaving the board says so: nothing more is told
    h.app.section = Section::Home;
    h.settle();
    assert!(h.app.live.told.is_none());
}

#[test]
fn slash_opens_my_bubble_which_others_see_as_i_type() {
    let mut h = Ui1::new();
    connected(&mut h);
    let wb = open_board(&mut h);
    let canvas = h.rect("Whiteboard canvas");
    h.hover(canvas.center());
    // a new board's name has the cursor: "/" is typed into it
    press_slash(&mut h);
    assert!(h.app.live.bubble.is_none());
    h.ctx.memory_mut(|m| {
        if let Some(f) = m.focused() {
            m.surrender_focus(f)
        }
    });
    press_slash(&mut h);
    assert!(h.has("Cursor chat"), "the bubble opens by the pointer");
    let bubble = h.rect("Cursor chat");
    assert!(
        bubble.left() > canvas.center().x && bubble.top() > canvas.center().y,
        "below and right of the pointer: {:?}",
        bubble
    );
    assert!(h
        .ctx
        .memory(|m| m.has_focus(egui::Id::new(crate::app::live::BUBBLE_ID))));

    // what I type goes as I type it, cut at 30 characters
    h.type_text("안녕 hi");
    let told = h.app.live.told.clone().unwrap();
    assert_eq!(
        (told.page, told.say.as_deref()),
        (wb.clone(), Some("안녕 hi"))
    );
    h.type_text(&"x".repeat(40));
    let say = h.app.live.told.clone().unwrap().say.unwrap();
    assert_eq!(say.chars().count(), wb_net::SAY_MAX, "{}", say);

    // Enter: no longer typed in, but still up
    h.key(egui::Key::Enter);
    let b = h.app.live.bubble.clone().expect("still up");
    assert!(b.sent.is_some());
    assert!(!h.has("Cursor chat"));
    assert!(!h.painted_text(&b.text).is_empty());
    assert!(h.app.live.told.as_ref().unwrap().say.is_some());

    // Esc takes it away, and the others are told
    h.key(egui::Key::Escape);
    assert!(h.app.live.bubble.is_none());
    assert_eq!(h.app.live.told.as_ref().unwrap().say, None);
    assert_eq!(h.app.sweep.wb.open, Some(wb.id), "the board stays open");

    // Esc while typing closes it too; Enter with nothing typed as well
    press_slash(&mut h);
    h.type_text("bye");
    h.key(egui::Key::Escape);
    assert!(h.app.live.bubble.is_none());
    press_slash(&mut h);
    h.key(egui::Key::Enter);
    assert!(h.app.live.bubble.is_none());
}

#[test]
fn in_a_doc_slash_stays_the_command_menu_and_cmd_slash_opens_the_bubble() {
    let mut h = Ui1::new();
    connected(&mut h);
    let id = h.new_doc_focused();
    let page = HerePage {
        kind: wb_net::HERE_DOC.into(),
        id,
    };
    assert_eq!(h.app.live.told.as_ref().map(|t| &t.page), Some(&page));
    // typing in the page: "/" is the page's own
    h.type_text("/");
    assert!(h.app.live.bubble.is_none());
    assert!(h.doc_body(id).contains('/'), "typed into the page");
    // Cmd+/ opens the bubble all the same
    h.key_with(egui::Key::Slash, egui::Modifiers::COMMAND);
    assert!(h.app.live.bubble.is_some());
    assert!(h.has("Cursor chat"));
    h.type_text("here");
    assert_eq!(
        h.app.live.told.as_ref().unwrap().say.as_deref(),
        Some("here")
    );
    assert!(!h.doc_body(id).contains("here"), "not typed into the page");
}

#[test]
fn a_board_of_tasks_and_a_dashboard_are_shared_pages_too() {
    let mut h = Ui1::new();
    connected(&mut h);
    let list = h.app.data.first_list().unwrap();
    h.app.section = Section::Home;
    h.app.loc = Location::List(list);
    h.app.view = ViewKind::Board;
    h.settle();
    let board = HerePage {
        kind: wb_net::HERE_BOARD.into(),
        id: list,
    };
    assert_eq!(h.app.live.told.as_ref().map(|t| &t.page), Some(&board));
    let [(a, an), _] = teammates(&h);
    h.app
        .take_net_events(vec![here(a, Some(board), [40.0, 60.0], None)]);
    h.settle();
    assert!(h.has(&format!("Viewing now: {}", an)));
    // my own list of tasks isn't one
    h.app.loc = Location::MyTasks;
    h.settle();
    assert!(h.app.live.told.is_none());

    h.app.section = Section::Dashboards;
    h.app.dash_open = Some(super::super::hubs::WORKSPACE_OVERVIEW);
    h.settle();
    assert_eq!(
        h.app.live.told.as_ref().map(|t| t.page.kind.as_str()),
        Some(wb_net::HERE_DASHBOARD)
    );
}

#[test]
fn a_click_on_a_face_follows_them_from_page_to_page_until_esc() {
    let mut h = Ui1::new();
    connected(&mut h);
    let first = open_board(&mut h);
    let second = open_board(&mut h);
    h.app.sweep.wb.open = Some(first.id);
    h.settle();
    let [(a, an), _] = teammates(&h);
    h.app
        .take_net_events(vec![here(a, Some(first.clone()), [100.0, 100.0], None)]);
    h.settle();
    h.click(&format!("Follow {}", an));
    assert!(h.has(&format!("Following {} \u{b7} Esc to stop", an)));
    assert!(h.has(&format!("Stop following {}", an)));

    // they point far off: the board glides to bring their pointer back
    h.app
        .take_net_events(vec![here(a, Some(first.clone()), [6000.0, 4000.0], None)]);
    h.settle();
    for _ in 0..60 {
        h.frame(vec![]);
    }
    let canvas = h.rect("Whiteboard canvas");
    let view = h.app.sweep.wb.view[&first.id];
    let tip = view.to_screen(canvas.min + crate::app::more::WB_ORIGIN, [6000.0, 4000.0]);
    assert!(
        canvas.contains(tip),
        "their pointer is in view: {:?} in {:?}",
        tip,
        canvas
    );

    // they go to the other board: it opens here too
    h.app
        .take_net_events(vec![here(a, Some(second.clone()), [50.0, 50.0], None)]);
    h.settle();
    assert_eq!(h.app.sweep.wb.open, Some(second.id));
    assert!(h.app.live.follow.is_some());
    // then to a doc page
    h.app.new_doc(None);
    let doc = h.app.doc_open.unwrap();
    h.app.section = Section::Whiteboards;
    h.settle();
    h.app.take_net_events(vec![here(
        a,
        Some(HerePage {
            kind: wb_net::HERE_DOC.into(),
            id: doc,
        }),
        [30.0, 30.0],
        None,
    )]);
    h.settle();
    assert_eq!((h.app.section, h.app.doc_open), (Section::Docs, Some(doc)));
    assert!(h.has(&format!("Following {} \u{b7} Esc to stop", an)));

    // Esc ends it; the page stays
    h.key(egui::Key::Escape);
    assert!(h.app.live.follow.is_none());
    assert!(!h.has(&format!("Following {} \u{b7} Esc to stop", an)));
    assert_eq!(h.app.doc_open, Some(doc));

    // following again, then they close the app: it ends, and says why
    h.click(&format!("Follow {}", an));
    assert!(h.app.live.follow.is_some());
    h.app.take_net_events(vec![wb_net::Event::Here {
        member: a,
        page: None,
        at: None,
        say: None,
    }]);
    h.settle();
    assert!(h.app.live.follow.is_none());
    // going to another page myself ends it too
    h.app
        .take_net_events(vec![here(a, Some(first.clone()), [1.0, 1.0], None)]);
    h.app.section = Section::Whiteboards;
    h.app.sweep.wb.open = Some(first.id);
    h.settle();
    h.click(&format!("Follow {}", an));
    h.app.sweep.wb.open = Some(second.id);
    h.settle();
    assert!(h.app.live.follow.is_none());
    // and a click on the label
    h.app.sweep.wb.open = Some(first.id);
    h.settle();
    h.click(&format!("Follow {}", an));
    h.click(&format!("Following {} \u{b7} Esc to stop", an));
    assert!(h.app.live.follow.is_none());
}

/// A picture of teammates on a board: faces, pointers, a bubble, mine being
/// typed, and following one of them, for looking at by eye:
/// `WB_SHOT=<file.png> cargo test --bin workboard live_picture -- --ignored`.
#[test]
#[ignore = "writes a picture to look at; run by hand"]
fn live_picture() {
    let out = std::env::var("WB_SHOT").unwrap_or_else(|_| "live.png".into());
    let mut h = Ui1::real(1200.0, 760.0, Data::seed());
    connected(&mut h);
    let wb = open_board(&mut h);
    h.ctx.memory_mut(|m| {
        if let Some(f) = m.focused() {
            m.surrender_focus(f)
        }
    });
    let [(a, an), (b, _)] = teammates(&h);
    h.app.take_net_events(vec![
        here(a, Some(wb.clone()), [260.0, 160.0], None),
        here(
            b,
            Some(wb.clone()),
            [520.0, 300.0],
            Some("이 부분 같이 봐요"),
        ),
    ]);
    h.settle();
    h.click(&format!("Follow {}", an));
    let canvas = h.rect("Whiteboard canvas");
    h.hover(canvas.center() + vec2(-60.0, 120.0));
    press_slash(&mut h);
    h.type_text("좋아요");
    h.hover(canvas.center() + vec2(-60.0, 120.0));
    for _ in 0..10 {
        h.frame(vec![]);
    }
    let c = super::layout_audit::Canvas::paint(&h);
    c.save(std::path::Path::new(&out), &[], h.ppp);
}
