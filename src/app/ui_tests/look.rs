// Click-through tests for how controls look and respond: themes and
// contrast, hover fills and the hand cursor, control sizes, menus that stay
// on screen and Korean names.

use super::*;

#[test]
fn dots_menus_open_submenus_beside_the_parent() {
    let mut h = Ui1::new();
    // sidebar space "..." > Color & Icon
    h.hover(h.find("Team Space").unwrap());
    h.click("Space options Team Space");
    let parent = h.rect("Color & Icon");
    h.hover(parent.center());
    let sub = h.rect("Space color 5f55ee");
    assert!(
        sub.left() >= parent.right() - 2.0,
        "Color & Icon opens to the right: parent {:?} sub {:?}",
        parent,
        sub
    );
    assert!(h.has("Task statuses"), "the parent menu stays open");
    h.key(egui::Key::Escape);

    // list row "..." > Status
    h.hover(h.find("Task Set up analytics dashboard").unwrap());
    h.click("Task options Set up analytics dashboard");
    let parent = h.rect("Status");
    h.hover(parent.center());
    let sub = h.rect("IN PROGRESS");
    // the row's "..." is at the right edge of the window, so its menu hangs
    // from the button and the submenu opens to the left
    assert!(
        sub.right() <= parent.left() + 2.0,
        "Status opens to the left at the right edge: parent {:?} sub {:?}",
        parent,
        sub
    );
    h.click("IN PROGRESS");
    let t = task_named(&h, "Set up analytics dashboard");
    assert_eq!(t.status, "in progress", "picking from the submenu works");
}

/// The shapes of a line icon painted in the icon place of a menu row (16 pt
/// from its left edge).
fn icon_marks(h: &Ui1, row: Rect) -> usize {
    let slot = Rect::from_center_size(row.left_center() + vec2(16.0, 0.0), vec2(20.0, 20.0));
    h.shapes_where(|s| match s {
        egui::Shape::LineSegment { points, .. } => {
            points.iter().all(|p| slot.contains(*p)).then_some(())
        }
        egui::Shape::Path(p) => {
            (!p.points.is_empty() && p.points.iter().all(|q| slot.contains(*q))).then_some(())
        }
        egui::Shape::Circle(c) => slot.contains(c.center).then_some(()),
        egui::Shape::Rect(r) => slot.contains_rect(r.rect).then_some(()),
        _ => None,
    })
    .len()
}

#[test]
fn menu_rows_have_an_icon_and_no_frame() {
    let mut h = Ui1::new();
    let sid = h
        .app
        .data
        .spaces
        .iter()
        .find(|s| s.name == "Team Space")
        .expect("the sample Team Space")
        .id;
    h.app.apply(Action::Go(Location::Space(sid)));
    h.settle();
    // the Space crumb's menu was a popup of framed buttons, words only
    h.click("Space menu");
    let rows = [
        "Add to Favorites",
        "Rename",
        "Copy link",
        "Share & permissions",
        "Color & Icon",
        "Task statuses",
        "Duplicate",
        "Hide Space",
        "Archive",
        "Delete",
    ];
    for name in rows {
        let row = h.rect(name);
        assert!(icon_marks(&h, row) > 0, "{} has an icon before it", name);
        let framed = h.shapes_where(|s| match s {
            egui::Shape::Rect(r)
                if r.stroke.width > 0.0 && (r.rect.center() - row.center()).length() < 4.0 =>
            {
                Some(())
            }
            _ => None,
        });
        assert!(framed.is_empty(), "{} has no frame of its own", name);
    }
    // the rows sit close together, not 6 pt apart like buttons
    let (a, b) = (h.rect("Rename"), h.rect("Copy link"));
    assert!(
        b.top() - a.bottom() <= 3.0,
        "rows {:?} and {:?} are close",
        a,
        b
    );
    // Delete is red: icon and word
    let del = h.rect("Delete");
    let danger = h.app.t().danger;
    assert!(
        h.painted_text(tr("Delete"))
            .iter()
            .any(|(r, c)| del.contains(r.center()) && *c == danger),
        "Delete is written in red"
    );
    // the crumb's menu is a real menu now: Color & Icon opens beside it
    let parent = h.rect("Color & Icon");
    h.hover(parent.center());
    let sub = h.rect("Space color 5f55ee");
    assert!(
        sub.left() >= parent.right() - 2.0,
        "the submenu opens beside the row: parent {:?} sub {:?}",
        parent,
        sub
    );
    assert!(h.has("Task statuses"), "the menu stays open");
    h.click("Space color 5f55ee");
    let color = h
        .app
        .data
        .spaces
        .iter()
        .find(|s| s.id == sid)
        .unwrap()
        .color;
    assert_eq!(color, [0x5f, 0x55, 0xee], "picking from the submenu works");
}

#[test]
fn task_menu_due_dates_show_the_day_and_pick_rows_a_tick() {
    let mut h = Ui1::new();
    h.hover(h.find("Task Set up analytics dashboard").unwrap());
    h.click("Task options Set up analytics dashboard");
    for name in [
        "Open",
        "Copy link",
        "Copy ID",
        "Rename",
        "Remind me",
        "Delete",
    ] {
        let row = h.rect(name);
        assert!(icon_marks(&h, row) > 0, "{} has an icon before it", name);
    }
    let due = h.rect("Due date");
    h.hover(due.center());
    // each quick date says which day it is at its right
    let tomorrow = today() + Duration::days(1);
    let day = crate::i18n::DateText::text(&tomorrow, "%b %-d");
    let row = h.rect("Tomorrow");
    assert!(
        h.painted_text(&day)
            .iter()
            .any(|(r, _)| row.contains(r.center()) && r.center().x > row.center().x),
        "Tomorrow shows {} at its right",
        day
    );
    h.click("Tomorrow");
    let t = task_named(&h, "Set up analytics dashboard");
    assert_eq!(t.due, Some(tomorrow), "the due date is set");
}

#[test]
fn profile_mute_flyout_does_not_cover_the_menu() {
    let mut h = Ui1::new();
    h.click("Profile menu");
    let row = h.rect("Mute notifications");
    h.hover(row.center());
    let item = h.rect("For 1 hour");
    let settings = h.rect("Settings");
    assert!(
        item.right() <= settings.left() || item.left() >= settings.right(),
        "flyout {:?} sits beside the menu row {:?}",
        item,
        settings
    );
    // walk the pointer from the row to the flyout; it must stay open
    let to = item.center();
    for i in 1..=8 {
        let p = row.center() + (to - row.center()) * (i as f32 / 8.0);
        h.frame(vec![egui::Event::PointerMoved(p)]);
    }
    h.settle();
    h.click("For 1 hour");
    assert!(
        h.app.data.extra.muted_until > now_ts(),
        "muted from the flyout"
    );
}

#[test]
fn shortcut_symbols_have_glyphs() {
    if !std::path::Path::new("/System/Library/Fonts/SFNS.ttf").exists() {
        return; // the system font is only on macOS
    }
    let ctx = egui::Context::default();
    crate::app::setup_fonts(&ctx);
    let _ = ctx.run(egui::RawInput::default(), |_| {});
    for c in ['\u{2325}', '\u{2318}', '\u{21E7}'] {
        for f in [FontId::monospace(13.0), FontId::proportional(13.0)] {
            assert!(
                ctx.fonts(|x| x.has_glyph(&f, c)),
                "{:?} has a glyph in {:?}",
                c,
                f
            );
        }
    }
}

/// Korean and Latin in one line sit on one baseline: the Korean font's
/// glyphs used to float about a point above the system font's
/// ("Yongsu에도 보내기", "Yongsu에 메시지 쓰기").
#[test]
fn korean_sits_on_the_latin_baseline() {
    let ctx = egui::Context::default();
    // a Retina screen, where a point's error shows as two pixels
    ctx.set_pixels_per_point(2.0);
    crate::app::setup_fonts(&ctx);
    let _ = ctx.run(egui::RawInput::default(), |_| {});
    for f in [
        FontId::proportional(12.0),
        FontId::proportional(13.0),
        FontId::proportional(14.0),
        FontId::proportional(20.0),
        FontId::monospace(13.0),
    ] {
        if !ctx.fonts(|x| x.has_glyph(&f, '\u{C5D0}')) {
            return; // no Korean font on this machine
        }
        let g =
            ctx.fonts(|x| x.layout_no_wrap("Yongsu\u{C5D0}x".into(), f.clone(), Color32::WHITE));
        let ys: Vec<f32> = g.rows[0].glyphs.iter().map(|g| g.pos.y).collect();
        let latin = ys[0];
        let korean = ys[6];
        assert!(
            (latin - korean).abs() <= 0.5,
            "{:?}: Latin baseline {} and Korean baseline {}",
            f,
            latin,
            korean
        );
    }
}

#[test]
fn short_window_profile_menu_scrolls_to_trash_and_switch_person() {
    let mut h = Ui1::sized(960.0, 560.0);
    h.click("Profile menu");
    h.settle();
    let menu_top = h.rect("Settings").top();
    // the menu does not run off the window: its bottom row is reached by
    // scrolling inside the menu
    for name in ["Trash", "Switch person"] {
        h.scroll_into_view(name);
        let r = h.rect(name);
        assert!(
            r.top() >= menu_top - 400.0 && r.bottom() <= 560.0,
            "{} is on screen after scrolling the menu: {:?}",
            name,
            r
        );
    }
    h.click("Switch person");
    assert!(
        matches!(h.app.modal, Some(Modal::SwitchUser)),
        "the bottom row of the menu works"
    );
    // in the tall window the menu still works as before
    h.key(egui::Key::Escape);
    let mut w = Ui1::new();
    w.click("Profile menu");
    w.click("Trash");
    assert!(matches!(w.app.modal, Some(Modal::Trash)));
}

#[test]
fn add_column_plus_and_reply_link_read_in_both_themes() {
    for dark in [false, true] {
        let mut h = Ui1::new();
        h.app.data.dark = dark;
        h.settle();
        let t = h.app.t();
        // the "+" at the right end of the list column header, in the middle
        // of its circle
        let circles: Vec<Pos2> = h
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Circle(c) if c.radius > 5.0 => Some(c.center),
                _ => None,
            })
            .collect();
        let plus = circles
            .iter()
            .find_map(|c| h.plus_in(Rect::from_center_size(*c, vec2(16.0, 16.0))))
            .unwrap_or_else(|| panic!("dark {}: no + on a circle", dark));
        let fill = h
            .circle_fill_at(plus.0.center())
            .unwrap_or_else(|| panic!("dark {}: + is off the middle of its circle", dark));
        assert_ne!(
            plus.1, fill,
            "dark {}: + is not drawn in the circle's color",
            dark
        );
        assert!(
            contrast(plus.1, fill) >= 4.5,
            "dark {}: + on circle contrast {:.1}",
            dark,
            contrast(plus.1, fill)
        );
        // the "1 reply" link under a threaded message in #general
        h.click("general");
        let reply = h.painted_text("1 reply");
        assert!(!reply.is_empty(), "dark {}: a thread link is shown", dark);
        for (_, c) in reply {
            assert!(
                contrast(c, t.bg) >= 4.5,
                "dark {}: 1 reply contrast {:.1}",
                dark,
                contrast(c, t.bg)
            );
        }
    }
}

#[test]
fn dark_theme_post_chip_and_ai_hint_read() {
    let mut h = Ui1::new();
    h.app.data.dark = true;
    h.settle();
    let t = h.app.t();
    let bgs = [t.bg, t.card, t.column_bg];
    let best = |c: Color32| bgs.iter().map(|b| contrast(c, *b)).fold(0.0f32, f32::max);
    // a post in the task activity carries a "Post" chip
    h.click_left("Task Write copy for landing page", 120.0);
    h.click("Post");
    h.click("Comment box");
    h.type_text("Shipped");
    h.click("Send Post");
    let chips: Vec<_> = h.painted_text("Post");
    assert!(!chips.is_empty());
    for (r, c) in chips {
        // the comment box's Post button is the theme colour, which is light
        // with dark text in the black theme: that label reads on its fill
        let on = if c == t.on_primary {
            contrast(c, t.primary)
        } else {
            best(c)
        };
        assert!(on >= 3.0, "Post at {:?} contrast {:.1}", r, on);
    }
    h.key(egui::Key::Escape);
    h.key(egui::Key::Escape);
    // the AI page hint
    h.click("Rail AI");
    let hint = h.painted_text("Ask anything about this workspace…");
    assert!(!hint.is_empty(), "the hint is shown");
    for (_, c) in &hint {
        assert!(best(*c) >= 3.0, "AI hint contrast {:.1}", best(*c));
    }
    // the hint has room inside its box rather than sitting in the corner
    let (hr, _) = hint[0];
    let frame = h
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Rect(r) if r.stroke.width > 0.0 && r.rect.contains_rect(hr) => {
                Some(r.rect)
            }
            _ => None,
        })
        .min_by(|a, b| a.area().total_cmp(&b.area()))
        .expect("the hint's box");
    assert!(
        hr.left() - frame.left() >= 8.0 && hr.top() - frame.top() >= 6.0,
        "AI hint at {:?} is in the corner of its box {:?}",
        hr,
        frame
    );
}

#[test]
fn frameless_buttons_show_the_hand_and_a_hover_fill() {
    let mut h = Ui1::new();
    let g = h.channel_id("general");
    h.app.section = Section::Chat;
    h.app.chat.open = Some(g);
    h.settle();
    // the channel header's bell, like Ask and Integrate next to it
    let bell = h.find("Channel notifications").unwrap();
    h.hover(pos2(bell.x, bell.y + 200.0));
    assert!(
        !h.hover_fill_at(bell),
        "no fill while the pointer is elsewhere"
    );
    h.hover(bell);
    assert_eq!(h.cursor, egui::CursorIcon::PointingHand);
    assert!(h.hover_fill_at(bell), "a fill appears under the pointer");
}

#[test]
fn reaction_bar_buttons_show_which_one_is_under_the_pointer() {
    let (mut h, _) = general_with_my_message("hover the bar");
    let thumbs = h.find("\u{1F44D}").unwrap();
    h.hover(thumbs);
    assert_eq!(h.cursor, egui::CursorIcon::PointingHand);
    assert!(h.hover_fill_at(thumbs));
    // only the button under the pointer is lit
    let other = h.find("More reactions").unwrap();
    assert!(!h.hover_fill_at(other));
}

#[test]
fn painted_controls_get_the_hand_but_fields_and_backdrops_do_not() {
    let mut h = Ui1::new();
    h.app.section = Section::Teams;
    h.settle();
    h.click_side("Create team", true);
    // a colour swatch is painted by hand, not an egui button
    let sw = h.find("Team color 3").unwrap();
    h.hover(sw);
    assert_eq!(h.cursor, egui::CursorIcon::PointingHand);

    // a text field keeps its I-beam
    let mut h = Ui1::new();
    h.click("general");
    let field = h.find("Message composer").unwrap();
    h.hover(field);
    assert_eq!(h.cursor, egui::CursorIcon::Text);

    // the dim backdrop behind an open task is clickable (it closes the task)
    // but is not a control
    let mut h = Ui1::new();
    h.open_clean_task();
    h.hover(pos2(6.0, 450.0));
    assert!(h.app.open_task.is_some());
    assert_eq!(h.cursor, egui::CursorIcon::Default);
}

#[test]
fn filled_buttons_tint_on_hover() {
    let mut h = Ui1::new();
    h.click("general");
    h.click("Message composer");
    h.type_text("ready to send");
    // the channel composer's send arrow turns solid once there is text
    let send = h.find("Send").unwrap();
    h.hover(pos2(send.x, send.y + 200.0));
    assert!(!h.hover_fill_at(send));
    h.hover(send);
    assert_eq!(h.cursor, egui::CursorIcon::PointingHand);
    assert!(
        h.hover_fill_at(send),
        "a tint goes over the button's own fill"
    );
}

/// The channel composer's send button is a circle, not a rounded square.
#[test]
fn send_button_is_a_circle() {
    let mut h = Ui1::new();
    h.click("general");
    h.click("Message composer");
    h.type_text("ready to send");
    let send = h.rect("Send");
    assert!(
        (send.width() - send.height()).abs() < 0.5,
        "send button {send:?} should be as wide as it is tall"
    );
    let primary = h.app.t().primary;
    let fill = h
        .shapes
        .iter()
        .find_map(|c| match &c.shape {
            egui::Shape::Rect(r) if r.fill == primary && r.rect.contains(send.center()) => Some(r),
            _ => None,
        })
        .expect("the send button's solid fill");
    let radius = fill.corner_radius.nw as f32;
    assert!(
        radius >= fill.rect.height() / 2.0 - 0.5,
        "corner radius {radius} on a {} pt button is not round",
        fill.rect.height()
    );
}

/// A text field, the buttons and drop-downs beside it are one height, and
/// sit on one line (the fields used to be 20 pt next to 28 pt buttons).
#[test]
fn fields_buttons_and_drop_downs_in_a_dialog_are_one_height() {
    let mut h = Ui1::new();
    h.app.modal = Some(Modal::SetStatus {
        text: String::new(),
    });
    h.settle();
    // a text field reports the box its text sits in: add the field's
    // 5 pt top and bottom margin for its frame
    let framed = |r: Rect| r.expand2(vec2(0.0, 5.0));
    let field = framed(h.rect("Status text"));
    let save = h.rect("Save");
    let clear = h.rect("Clear status");
    assert!(
        field.height() >= save.height() - 0.5,
        "status field {} vs Save {}",
        field.height(),
        save.height()
    );
    assert!(
        (save.height() - clear.height()).abs() < 0.5,
        "Save and Clear status"
    );

    h.app.modal = Some(Modal::Reminder {
        text: String::new(),
        date: Some(today()),
        time: "09:00".into(),
    });
    h.settle();
    let day = h.rect("Reminder date");
    let time = framed(h.rect("Reminder time"));
    assert!(
        (day.height() - time.height()).abs() < 0.5,
        "Today and the time"
    );
    assert!((day.center().y - time.center().y).abs() < 0.5);

    h.app.modal = Some(Modal::CustomFields {
        name: String::new(),
        kind: "text".into(),
        opts: String::new(),
    });
    h.settle();
    let name = framed(h.rect("Field name"));
    let kind = h.rect("Field type");
    assert!(
        (name.height() - kind.height()).abs() < 0.5,
        "field and drop-down"
    );
    assert!(
        (name.top() - kind.top()).abs() < 0.5,
        "the drop-down sits on the field's line: {} vs {}",
        name.top(),
        kind.top()
    );
}

/// Check boxes are small squares, filled when on, outlined when off (egui's
/// own took the widgets' 6 pt corners and came out as circles).
#[test]
fn check_boxes_are_squares_that_fill_when_ticked() {
    let mut h = Ui1::new();
    h.app.modal = Some(Modal::CustomizeNav);
    h.settle();
    let found = h.shapes_where(|s| match s {
        egui::Shape::Rect(r)
            if (r.rect.width() - 15.0).abs() < 0.1 && (r.rect.height() - 15.0).abs() < 0.1 =>
        {
            Some(r.clone())
        }
        _ => None,
    });
    assert!(found.len() >= 4, "a box per app: {}", found.len());
    for b in &found {
        assert!(b.corner_radius.nw <= 4, "square corners, not a circle");
    }
    let filled = found
        .iter()
        .filter(|b| {
            b.fill != h.app.t().bg && b.fill != Color32::TRANSPARENT && b.stroke.width == 0.0
        })
        .count();
    let outlined = found.iter().filter(|b| b.stroke.width > 0.0).count();
    assert!(
        filled > 0 && outlined > 0,
        "ticked boxes filled ({}), the others outlined ({})",
        filled,
        outlined
    );
}

/// What the app names a whiteboard, form, team or workspace when it makes
/// one is saved in the language of the person who made it.
#[test]
fn things_the_app_names_are_named_in_korean() {
    let mut h = Ui1::new();
    crate::i18n::set_lang(crate::i18n::Lang::Ko);
    h.app.new_whiteboard();
    h.app.new_form();
    h.app.new_team();
    let fresh = Data::fresh();
    crate::i18n::set_lang(crate::i18n::Lang::En);
    let d = &h.app.data.extra;
    assert_eq!(d.whiteboards.last().unwrap().name, "화이트보드 1");
    let f = d.forms.last().unwrap();
    assert_eq!(f.name, "새 양식");
    assert_eq!(f.fields[0].label, "제목");
    assert!(d.teams.last().unwrap().name.starts_with("팀 "));
    assert_eq!(fresh.workspace, "내 워크스페이스");
    assert_eq!(fresh.spaces[0].name, "기본 스페이스");
    assert_eq!(fresh.spaces[0].lists[0].name, "목록");
    // and in English, as before
    h.app.new_whiteboard();
    assert_eq!(
        h.app.data.extra.whiteboards.last().unwrap().name,
        "Whiteboard 2"
    );
}

/// A call message is saved in English for every device and shown in the
/// reader's language; a member who joined is "활성", not the task status.
#[test]
fn call_messages_and_member_state_read_in_korean() {
    let mut h = Ui1::new();
    let ch = h.app.data.channels[0].id;
    h.app.start_call(None, ch, "https://meet.example/x");
    let m = h.app.data.channels[0].messages.last().unwrap().clone();
    assert_eq!(m.text, "Started a call", "saved as before");
    crate::i18n::set_lang(crate::i18n::Lang::Ko);
    assert_eq!(crate::app::chat::shown_text(&m), "통화를 시작했습니다");
    assert_eq!(crate::i18n::tr_ctx("Active (member)", "Active"), "활성");
    assert_eq!(
        crate::i18n::tr("Active"),
        "진행",
        "the task status keeps its word"
    );
    crate::i18n::set_lang(crate::i18n::Lang::En);
    assert_eq!(crate::app::chat::shown_text(&m), "Started a call");
}

/// The profile menu, opened at the right end of the top bar, keeps a margin
/// from the window's edge instead of touching it.
#[test]
fn profile_menu_keeps_off_the_window_edge() {
    let mut h = Ui1::new();
    h.click("Profile menu");
    h.settle();
    let r = h.rect("Set status");
    // 8 pt of margin outside the menu's own frame (about 7 pt)
    assert!(
        r.right() <= h.size.x - 14.0,
        "Set status ends at {}",
        r.right()
    );
}

/// Radio buttons that are off have a ring that shows on the page (egui's
/// own was border grey on the page colour and vanished in the dark theme).
#[test]
fn radio_buttons_that_are_off_have_a_visible_ring() {
    let mut h = Ui1::new();
    h.app.data.dark = true;
    // Settings > Language: three choices at the top of the page
    h.app.open_settings("Language");
    h.settle();
    let found = h.shapes_where(|s| match s {
        // grey rings of the radio size (status icons are coloured)
        egui::Shape::Circle(c)
            if (c.radius - 6.9).abs() < 0.2
                && c.stroke.color.r() == c.stroke.color.g()
                && c.stroke.color.g() == c.stroke.color.b() =>
        {
            Some(*c)
        }
        _ => None,
    });
    assert!(found.len() >= 2, "the choices that are off draw rings");
    let page = h.app.t().bg;
    for r in &found {
        assert!(r.stroke.width >= 1.0);
        let d = (r.stroke.color.r() as i32 - page.r() as i32).abs();
        assert!(
            d >= 50,
            "the ring stands out from the page: {:?}",
            r.stroke.color
        );
    }
}

#[test]
fn black_theme_primary_button_reads_as_enabled_in_dark_mode() {
    let mut h = Ui1::new();
    h.app.data.dark = true;
    h.app.data.extra.accent = "black".into();
    h.click("Rail More");
    h.click("Goals");
    h.settle();
    let t = h.app.t();
    let (r, text) = h.painted_text("+ New goal")[0];
    // the button's own fill under its label
    let found = h.shapes_where(|s| match s {
        egui::Shape::Rect(b) if b.rect.contains(r.center()) && b.rect.width() < 300.0 => {
            Some(b.fill)
        }
        _ => None,
    });
    assert!(
        found.contains(&t.primary),
        "the button is filled: {found:?}"
    );
    // a mid-grey fill with white text looked like a disabled button: the
    // fill now stands out from the page and the label reads on it
    assert!(
        contrast(t.primary, t.bg) >= 3.0,
        "the button stands out from the page"
    );
    assert!(
        contrast(text, t.primary) >= 4.5,
        "the label reads: {text:?}"
    );
    // the other colours keep white text on their own fill
    h.app.data.extra.accent = "purple".into();
    let t = h.app.t();
    assert_eq!(t.on_primary, Color32::WHITE);
    assert!(contrast(t.on_primary, t.primary) >= 4.5);
}

#[test]
fn plus_buttons_draw_the_plus_in_their_middle() {
    // the "+" character sits low in its line, so these are drawn as lines
    let mut h = Ui1::new();
    // the "+" on a Space and a List row shows on hover
    for name in ["Create in Team Space", "Create in Marketing"] {
        let c = h.rect(name).center();
        h.hover(c);
        h.assert_plus_centered(name);
    }
    // the reply box's attach button
    h.click("general");
    h.assert_plus_centered("Add files");
}

/// The message boxes' text tools (+, @, B, I, S, </>) are as big as the
/// emoji button beside them, and their hover fill covers that square: a
/// frameless button is only as wide as its text, so the "+" lit up as a
/// tall, thin bar.
#[test]
fn message_box_tools_are_squares_like_the_emoji_button() {
    let mut h = Ui1::new();
    h.click("general");
    let emoji = h.rect("Emoji");
    for name in [
        "Add files",
        "Mention someone",
        "Bold",
        "Italic",
        "Strikethrough",
        "Code",
    ] {
        let r = h.rect(name);
        assert_eq!(r.size(), emoji.size(), "{name}");
        assert!(
            (r.center().y - emoji.center().y).abs() < 0.5,
            "{name} {r:?} in a row with the emoji button {emoji:?}"
        );
    }
    let plus = h.rect("Add files");
    h.hover(plus.center());
    for edge in [
        plus.left_center() + vec2(1.0, 0.0),
        plus.right_center() - vec2(1.0, 0.0),
        plus.center_top() + vec2(0.0, 1.0),
        plus.center_bottom() - vec2(0.0, 1.0),
    ] {
        assert!(
            h.hover_fill_at(edge),
            "the fill reaches {edge:?} of {plus:?}"
        );
    }
    h.assert_plus_centered("Add files");

    // the reply box's tools, in the thread beside the conversation
    h.send_message("A question for the thread");
    let msg = h
        .app
        .data
        .channels
        .iter()
        .find(|c| c.name == "general")
        .and_then(|c| c.messages.last())
        .map(|m| m.id)
        .unwrap();
    h.app.chat.thread_open = Some(msg);
    h.settle();
    let at = h.rect("Mention someone in the reply");
    for name in ["Add files to the reply", "reply Bold", "reply Code"] {
        let r = h.rect(name);
        assert_eq!(r.size(), emoji.size(), "{name}");
        assert!((r.center().y - at.center().y).abs() < 0.5, "{name} {r:?}");
    }
    assert_eq!(at.size(), emoji.size());
    h.assert_plus_centered("Add files to the reply");
}

/// Buttons with one glyph in them (the bulk bar's "x", a Space's "..." in
/// Settings, the Timeline's zoom "-" and "+") are square: a button is as
/// wide as its text plus the side padding, so these came out wider than
/// tall.
#[test]
fn one_glyph_buttons_are_square() {
    let square = |r: Rect, what: &str| {
        assert!(
            (r.width() - r.height()).abs() < 0.5,
            "{what}: {:?}",
            r.size()
        );
    };
    let mut h = Ui1::new();
    h.hover(h.find("Task Write copy for landing page").unwrap());
    h.click("Select Write copy for landing page");
    square(h.rect("Clear selection"), "Clear selection");
    assert_eq!(
        h.rect("Clear selection").height(),
        crate::widgets::CONTROL_H
    );
    h.click("Clear selection");
    assert!(h.app.selected.is_empty());

    h.app.open_settings("Spaces");
    h.settle();
    let main = Rect::from_min_max(pos2(400.0, 0.0), h.size.to_pos2());
    let dots = h.rect_in("Space options Team Space", main);
    square(dots, "Space options");
    h.click_at(dots.center());
    assert!(h.has("Color & Icon"), "the Space menu opens");
}

/// The small "make one thing" dialogs label their fields and end with Cancel
/// and the main button at the right edge; the main button waits for what it
/// needs, and Enter in the field does the same.
#[test]
fn small_dialogs_label_fields_and_put_cancel_and_the_button_at_the_right() {
    let mut h = Ui1::new();
    let n = h.app.data.extra.bookmarks.len();
    h.app.modal = Some(Modal::Bookmark {
        title: String::new(),
        url: String::new(),
        channel: None,
    });
    h.settle();
    assert!(h.has("Link") && h.has("Name (optional)"));
    let win = h.modal_rect();
    // the dialog's title says "Add bookmark" too: the button is the lower one
    let add = h
        .tree
        .iter()
        .filter(|(n, _)| n == "Add bookmark")
        .map(|(_, r)| *r)
        .max_by(|a, b| a.top().total_cmp(&b.top()))
        .unwrap();
    let cancel = h.rect("Cancel");
    assert!(
        win.right() - add.right() < 40.0 && cancel.right() < add.left(),
        "Cancel then Add bookmark at the right: {:?} {:?} in {:?}",
        cancel,
        add,
        win
    );
    assert!((add.center().y - cancel.center().y).abs() < 1.0);
    // nothing to add without a link
    h.click_at(add.center());
    assert_eq!(h.app.data.extra.bookmarks.len(), n);
    h.click("Bookmark link");
    h.type_text("https://example.com");
    h.key(egui::Key::Enter);
    h.settle();
    assert_eq!(h.app.data.extra.bookmarks.len(), n + 1);
    assert_eq!(
        h.app.data.extra.bookmarks.last().unwrap().title,
        "https://example.com"
    );
    assert!(h.app.modal.is_none());

    // Cancel closes without making anything
    for modal in [
        Modal::NewDashboard {
            name: String::new(),
        },
        Modal::Reminder {
            text: String::new(),
            date: Some(today()),
            time: "09:00".into(),
        },
        Modal::SetStatus {
            text: String::new(),
        },
    ] {
        h.app.modal = Some(modal);
        h.settle();
        let win = h.modal_rect();
        let cancel = h.rect("Cancel");
        assert!(cancel.center().x > win.center().x, "Cancel sits right");
        h.click("Cancel");
        h.settle();
        assert!(h.app.modal.is_none());
    }
}
