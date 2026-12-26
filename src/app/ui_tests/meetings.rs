// The Meetings page: the agenda and notes stay reachable with many
// attendees in a small window, times typed loosely are tidied and ordered by
// the clock, and a meeting whose name was cleared still has a row.

use super::*;

const NOTES_HINT: &str = "Meeting notes";

fn many_people(h: &mut Ui1) {
    for k in 0..24u64 {
        h.app.data.members.push(Member {
            id: 900 + k,
            name: format!("Teammate number {}", k),
            color: [120, 80, 200],
            email: format!("t{}@example.com", k),
            role: "Member".into(),
            ..Default::default()
        });
    }
}

fn open_meetings(h: &mut Ui1) {
    h.app.section = Section::Meetings;
    h.settle();
}

/// Many attendees in the smallest window push the notes below the window:
/// the page scrolls to them and they take typing.
#[test]
fn meeting_notes_scroll_into_reach_with_many_attendees() {
    let mut h = Ui1::sized(960.0, 560.0);
    many_people(&mut h);
    open_meetings(&mut h);
    h.click("Add a meeting");
    let below = |h: &Ui1| h.find(NOTES_HINT).is_none_or(|p| p.y > h.size.y);
    assert!(below(&h), "the notes start below the window");
    // the mouse wheel over the meeting brings them up
    for _ in 0..20 {
        if !below(&h) {
            break;
        }
        h.frame(vec![egui::Event::PointerMoved(pos2(760.0, 300.0))]);
        h.frame(vec![egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, -120.0),
            modifiers: Default::default(),
        }]);
        h.settle();
    }
    assert!(!below(&h), "the notes scroll into the window");
    h.click(NOTES_HINT);
    h.type_text("Decide the launch date");
    let m = h.app.data.extra.meetings.last().unwrap();
    assert_eq!(m.notes, "Decide the launch date");
}

/// "9" typed for the time becomes 09:00 once the field is left, and that
/// meeting is listed before one at 10:00 the same day.
#[test]
fn meeting_time_is_tidied_and_ordered_by_the_clock() {
    let mut h = Ui1::new();
    open_meetings(&mut h);
    h.click("Add a meeting");
    h.click("Add a meeting");
    let second = h.app.meeting_open.unwrap();
    h.click("Meeting time");
    h.key_with(egui::Key::A, egui::Modifiers::COMMAND);
    h.type_text("9");
    h.key(egui::Key::Tab);
    h.settle();
    let m = h
        .app
        .data
        .extra
        .meetings
        .iter()
        .find(|m| m.id == second)
        .unwrap();
    assert_eq!(m.time, "09:00");
    // both are "New meeting": the 09:00 one's row comes first
    let rows: Vec<f32> = h
        .tree
        .iter()
        .filter(|(n, _)| n == "Open meeting New meeting")
        .map(|(_, r)| r.center().y)
        .collect();
    assert_eq!(rows.len(), 2);
    let times: Vec<f32> = ["09:00", "10:00"]
        .iter()
        .map(|t| {
            h.painted_text(&format!("{} \u{2022} {}", fmt_date(today()), t))[0]
                .0
                .center()
                .y
        })
        .collect();
    assert!(times[0] < times[1], "09:00 above 10:00: {:?}", times);
}

/// A time that can't be read says how to write one.
#[test]
fn meeting_time_that_is_not_a_time_says_so() {
    let mut h = Ui1::new();
    open_meetings(&mut h);
    h.click("Add a meeting");
    h.click("Meeting time");
    h.key_with(egui::Key::A, egui::Modifiers::COMMAND);
    h.type_text("soon");
    h.key(egui::Key::Tab);
    h.settle();
    assert!(!h.painted_text("Use a time like 14:30").is_empty());
}

/// Clearing a meeting's name leaves "Untitled" in its row, not a blank.
#[test]
fn meeting_without_a_name_is_untitled_in_the_list() {
    let mut h = Ui1::new();
    open_meetings(&mut h);
    h.click("Add a meeting");
    let id = h.app.meeting_open.unwrap();
    if let Some(m) = h.app.data.extra.meetings.iter_mut().find(|m| m.id == id) {
        m.title.clear();
    }
    h.settle();
    assert!(!h.painted_text("Untitled").is_empty());
}

/// With the Delete dialog up, typing doesn't go on in the notes behind it.
/// Delete is pressed the way a screen reader or the keyboard does, which
/// leaves the notes focused (a mouse click elsewhere would end the editing).
#[test]
fn typing_with_a_dialog_up_does_not_reach_the_page_behind() {
    let mut h = Ui1::new();
    open_meetings(&mut h);
    h.click("Add a meeting");
    h.click(NOTES_HINT);
    h.type_text("Agreed");
    h.accessibility_click("Delete");
    h.settle();
    assert!(h.app.modal.is_some());
    h.type_text("zz");
    let m = h.app.data.extra.meetings.last().unwrap();
    assert_eq!(m.notes, "Agreed");
}

/// One action item: the button says one task, not "1 tasks".
#[test]
fn one_action_item_makes_a_task() {
    let mut h = Ui1::new();
    open_meetings(&mut h);
    h.click("Add a meeting");
    h.click(NOTES_HINT);
    h.type_text("[ ] Book the room");
    h.settle();
    assert!(h
        .painted_text("Create 1 tasks from action items")
        .is_empty());
    h.click("Create a task from the action item");
    assert!(h.app.data.tasks.iter().any(|x| x.name == "Book the room"));
}

/// Below a wide window the Meetings page is one column: the meeting open
/// takes the page (a way back leads to the list) instead of a sliver beside
/// the list. A long name wraps instead of being cut, and a time that can't
/// be read says so under the row, clear of Delete and the field.
#[test]
fn meeting_page_fits_every_window_size() {
    use crate::i18n::{set_lang, Lang};
    const LONG: &str =
        "Weekly product planning meeting about the launch dates and the work still left";
    for (w, hh) in [
        (1440.0, 900.0),
        (960.0, 560.0),
        (700.0, 640.0),
        (460.0, 640.0),
        (360.0, 640.0),
    ] {
        for lang in [Lang::En, Lang::Ko] {
            set_lang(lang);
            let mut h = Ui1::sized(w, hh);
            open_meetings(&mut h);
            h.click("Add a meeting");
            let id = h.app.meeting_open.unwrap();
            let m = h.app.data.extra.meetings.last_mut().unwrap();
            m.title = LONG.into();
            m.time = "abc".into();
            h.settle();
            let at = format!("{}x{} {:?}", w, hh, lang);
            let one_column = w < 960.0;
            assert_eq!(
                h.has(&format!("Open meeting {}", LONG)),
                !one_column,
                "{}: the list beside the meeting",
                at
            );
            // the meeting has the page's width
            let agenda = h.rect("Meeting agenda");
            let room = if one_column { w - 130.0 } else { 250.0 };
            assert!(agenda.width() >= room, "{}: agenda {:?}", at, agenda);
            let page = Rect::from_min_max(pos2(agenda.left() - 4.0, 40.0), h.size.to_pos2());
            let cut = h.cut_texts(page);
            assert!(cut.is_empty(), "{}: cut {:?}", at, cut);
            let over = layout_tests::overlapping(&h.texts_in(page, Seen::Visible));
            assert!(over.is_empty(), "{}: overlapping {:?}", at, over);
            // Delete is clear of the time field and the warning
            let del = h.rect_in(tr("Delete"), page);
            let time = h.rect("Meeting time");
            assert!(!del.intersects(time), "{}: {:?} over {:?}", at, del, time);
            for (r, _) in h.painted_text(tr("Use a time like 14:30")) {
                assert!(!del.intersects(r), "{}: {:?} over {:?}", at, del, r);
                assert!(r.right() <= agenda.right() + 1.0, "{}: {:?}", at, r);
            }
            assert!(
                h.past_right_edge().is_empty(),
                "{}: {:?}",
                at,
                h.past_right_edge()
            );
            if one_column {
                // back to the list, which then has the page
                h.click("Back to all meetings");
                assert_eq!(h.app.meeting_open, None, "{}", at);
                let row = h.rect(&format!("Open meeting {}", LONG));
                assert!(
                    row.right() <= w && row.width() >= w - 140.0,
                    "{}: {:?}",
                    at,
                    row
                );
                h.click(&format!("Open meeting {}", LONG));
                assert_eq!(h.app.meeting_open, Some(id), "{}", at);
            }
        }
    }
    set_lang(Lang::En);
}

// ---- repeating, what was left open, owners, the huddle and docs

use crate::app::more::meeting_series::{
    next_meeting, next_title, occurrence_id, tick_line, unticked_lines, Left, LineOf,
};

fn day(s: &str) -> NaiveDate {
    s.parse().unwrap()
}

fn at(d: &str, h: u32, m: u32) -> i64 {
    local_ts(day(d), chrono::NaiveTime::from_hms_opt(h, m, 0).unwrap()).unwrap()
}

/// A weekly meeting on Saturday 2026-12-12 at 14:00, alone in the workspace.
fn weekly(h: &mut Ui1) -> u64 {
    let ms = &mut h.app.data.extra.meetings;
    ms.clear();
    ms.push(Meeting {
        id: 7000,
        title: "2회차 정기 미팅".into(),
        date: day("2026-12-12"),
        time: "14:00".into(),
        attendees: vec![1, 2],
        agenda: "지난주 확인".into(),
        notes: "[ ] Book the room\n[x] Sent".into(),
        recur: Some("weekly".into()),
        series: Some(7000),
        channel: Some(10),
        docs: Some(vec![1]),
        ..Default::default()
    });
    7000
}

fn meeting(h: &Ui1, id: u64) -> Meeting {
    let ms = &h.app.data.extra.meetings;
    ms.iter().find(|m| m.id == id).unwrap().clone()
}

#[test]
fn a_counted_name_counts_on_and_others_stay() {
    for (a, b) in [
        ("2회차 정기 미팅", "3회차 정기 미팅"),
        ("정기 미팅 9 회차", "정기 미팅 10 회차"),
        ("2026년 1차 회의", "2026년 2차 회의"),
        ("제3회 운영위", "제4회 운영위"),
        ("Sync #4", "Sync #5"),
        ("3차원 모델 회의", "3차원 모델 회의"),
        ("2026 plan", "2026 plan"),
        ("Weekly sync", "Weekly sync"),
    ] {
        assert_eq!(next_title(a), b);
    }
}

/// An hour after it starts the next one is there, once, with the people,
/// agenda and channel but not the notes, docs or tasks.
#[test]
fn a_repeating_meeting_makes_the_next_one() {
    let mut h = Ui1::new();
    let id = weekly(&mut h);
    h.app.roll_meetings(at("2026-12-12", 14, 59));
    assert_eq!(h.app.data.extra.meetings.len(), 1, "not yet an hour in");
    h.app.roll_meetings(at("2026-12-12", 15, 0));
    h.app.roll_meetings(at("2026-12-12", 15, 1));
    assert_eq!(h.app.data.extra.meetings.len(), 2, "made once");
    let next = meeting(&h, occurrence_id(id, day("2026-12-19")));
    assert_eq!(next.title, "3회차 정기 미팅");
    assert_eq!(
        (next.date, next.time.as_str()),
        (day("2026-12-19"), "14:00")
    );
    assert_eq!(next.attendees, vec![1, 2]);
    assert_eq!(next.agenda, "지난주 확인");
    assert_eq!(next.channel, Some(10));
    assert_eq!(next.repeats(), Some("weekly"));
    assert!(next.notes.is_empty() && next.docs.is_none() && next.tasks.is_none());
    assert_eq!(meeting(&h, id).repeats(), None, "it went on to the next");
    // the next one deleted: the series is over
    h.app.remove_item("meeting", next.id);
    h.app.roll_meetings(at("2027-02-01", 9, 0));
    assert_eq!(h.app.data.extra.meetings.len(), 1);
}

/// Nobody opened the app for weeks: one meeting on the next day to come,
/// not one for every week missed. A monthly 31st keeps its day.
#[test]
fn weeks_missed_make_one_meeting() {
    let mut h = Ui1::new();
    weekly(&mut h);
    let mut m = h.app.data.extra.meetings[0].clone();
    let next = next_meeting(&m, at("2027-01-06", 9, 0)).unwrap();
    assert_eq!(next.date, day("2027-01-09"));
    m.recur = Some("monthly".into());
    m.date = day("2027-01-31");
    let feb = next_meeting(&m, at("2027-01-31", 15, 0)).unwrap();
    assert_eq!(feb.date, day("2027-02-28"));
    let mar = next_meeting(&feb, at("2027-02-28", 15, 0)).unwrap();
    assert_eq!(mar.date, day("2027-03-31"));
    m.recur = Some("fortnightly".into());
    assert!(next_meeting(&m, 0).is_none(), "a newer app's repeat");
}

/// Two computers make the next meeting at the same moment and then share:
/// one next meeting, and the first doesn't start repeating again.
#[test]
fn two_computers_make_the_same_next_meeting() {
    let mut a = Ui1::new();
    let id = weekly(&mut a);
    let now = at("2026-12-12", 15, 0);
    let mut meta = crate::sync::SyncMeta::default();
    let json = |h: &Ui1| serde_json::to_value(&h.app.data).unwrap();
    let mut first = json(&a);
    crate::sync::stamp(&first, &mut meta, 1000);
    a.app.roll_meetings(now);
    let copy = |at: i64| {
        let mut v = json(&a);
        let mut m = meta.clone();
        crate::sync::stamp(&v, &mut m, at);
        crate::sync::json::set_meta(&mut v, &m);
        v
    };
    let (mut one, two) = (copy(2000), copy(2001));
    crate::sync::merge(&mut one, std::slice::from_ref(&two));
    // a third that hadn't made it yet gets both changes
    crate::sync::json::set_meta(&mut first, &meta);
    crate::sync::merge(&mut first, &[two]);
    for v in [&one, &first] {
        let ms = v["extra"]["meetings"].as_array().unwrap();
        assert_eq!(ms.len(), 2, "{:?}", ms);
        let old = ms.iter().find(|m| m["id"] == id).unwrap();
        assert_eq!(old["recur"], "", "stays taken back: {}", old);
    }
}

/// Repeat is picked from its menu; Skip this one moves the meeting on a
/// week under the same number.
#[test]
fn repeat_is_picked_and_one_can_be_skipped() {
    let mut h = Ui1::new();
    open_meetings(&mut h);
    h.click("Add a meeting");
    let id = h.app.meeting_open.unwrap();
    assert!(!h.has("Skip this meeting"));
    h.click("Meeting repeat");
    h.click("Weekly");
    let m = meeting(&h, id);
    assert_eq!((m.repeats(), m.series), (Some("weekly"), Some(id)));
    h.click("Skip this meeting");
    assert_eq!(meeting(&h, id).date, m.date + Duration::days(7));
    h.click("Meeting repeat");
    h.click("Never");
    assert_eq!(meeting(&h, id).recur.as_deref(), Some(""));
    assert!(!h.has("Skip this meeting"));
}

#[test]
fn unticked_lines_are_found_and_ticked_where_they_stand() {
    let mut t = "Talked\n[ ] One\n  - [ ] Two\n[ ]  \n[x] Old".to_string();
    assert_eq!(
        unticked_lines(&t),
        vec![(1, "One".to_string()), (2, "Two".to_string())]
    );
    assert!(!tick_line(&mut t, 1, "Two"), "the line changed meanwhile");
    assert!(tick_line(&mut t, 2, "Two"));
    assert_eq!(t, "Talked\n[ ] One\n  - [x] Two\n[ ]  \n[x] Old");
}

/// The next meeting lists what the one before left open: lines not ticked in
/// its notes and docs, and its tasks not done. Done, they go from the list.
#[test]
fn the_next_meeting_shows_what_was_left_open() {
    let mut h = Ui1::new();
    let id = weekly(&mut h);
    let task = h.app.data.tasks[0].id;
    h.app.data.tasks[0].name = "Write the recap".into();
    let closed = h.app.data.is_closed(&h.app.data.tasks[0]);
    assert!(!closed, "the sample's first task is open");
    let mut doc = h.app.data.docs[0].clone();
    doc.id = 7100;
    doc.space = None;
    doc.private = false;
    doc.archived = false;
    doc.body = "## To do\n- [ ] Call the printer".into();
    let mut hidden = doc.clone();
    hidden.id = 7101;
    hidden.private = true;
    hidden.owner = 2;
    hidden.body = "- [ ] A secret".into();
    h.app.data.docs.extend([doc, hidden]);
    let m = &mut h.app.data.extra.meetings[0];
    m.docs = Some(vec![7100, 7101]);
    m.tasks = Some(vec![task]);
    h.app.roll_meetings(at("2026-12-12", 15, 0));
    let next = occurrence_id(id, day("2026-12-19"));
    let left = h.app.meeting_left(&meeting(&h, next));
    assert_eq!(
        left,
        vec![
            Left::Task(task),
            Left::Line {
                from: LineOf::Notes(id),
                at: 0,
                text: "Book the room".into()
            },
            Left::Line {
                from: LineOf::Doc(7100),
                at: 1,
                text: "Call the printer".into()
            },
        ],
        "and nothing of the doc I can't open"
    );
    open_meetings(&mut h);
    h.app.meeting_open = Some(next);
    h.settle();
    h.click("Book the room");
    assert!(meeting(&h, id).notes.starts_with("[x] Book the room"));
    h.click("Call the printer");
    let d = h.app.data.docs.iter().find(|d| d.id == 7100).unwrap();
    assert!(d.body.ends_with("- [x] Call the printer"));
    h.click("Done Write the recap");
    h.settle();
    assert!(h.app.meeting_left(&meeting(&h, next)).is_empty());
    assert!(h
        .painted_text("Still open from earlier meetings")
        .is_empty());
    // the earlier one leads to the next
    h.app.meeting_open = Some(id);
    h.settle();
    h.click("Next meeting");
    assert_eq!(h.app.meeting_open, Some(next));
}

/// "[ ] Name: ..." is that person's; a line naming nobody is everyone's.
#[test]
fn an_action_item_goes_to_the_person_it_names() {
    let mut h = Ui1::new();
    open_meetings(&mut h);
    h.click("Add a meeting");
    let id = h.app.meeting_open.unwrap();
    let name = |h: &Ui1, m: u64| h.app.data.member(m).unwrap().shown().to_string();
    let (one, two) = (name(&h, 1), name(&h, 2));
    let m = h.app.data.extra.meetings.last_mut().unwrap();
    m.attendees = vec![1, 2];
    m.notes = format!(
        "[ ] {}: Write the recap\n[ ] @{}님, {}: Plan it\n[ ] Book the room\n[ ] Budget: ask again",
        two, one, two
    );
    h.settle();
    h.click("Create 4 tasks from action items");
    let who = |n: &str| {
        let t = h.app.data.tasks.iter().find(|t| t.name == n);
        t.unwrap_or_else(|| panic!("no task {}", n))
            .assignees
            .clone()
    };
    assert_eq!(who("Write the recap"), vec![2]);
    assert_eq!(who("Plan it"), vec![1, 2]);
    assert_eq!(who("Book the room"), vec![1, 2]);
    assert_eq!(who("Budget: ask again"), vec![1, 2]);
    let m = meeting(&h, id);
    assert_eq!(m.tasks.map(|t| t.len()), Some(4));
    assert!(!m.notes.contains("[ ]"));
}

/// The channel and a doc are picked on the page; taken off, the doc stays.
#[test]
fn a_meeting_has_a_channel_and_docs() {
    let mut h = Ui1::new();
    let general = h.channel_id("general");
    open_meetings(&mut h);
    h.click("Add a meeting");
    let id = h.app.meeting_open.unwrap();
    assert!(!h.has("Meeting huddle"));
    h.click("Meeting channel");
    h.click("# general");
    assert_eq!(meeting(&h, id).channel, Some(general));
    assert!(h.has("Meeting huddle"));
    let d = h.app.data.docs.iter_mut().find(|d| !d.private).unwrap();
    d.title = "Launch plan".into();
    let doc = d.id;
    let docs = h.app.data.docs.len();
    h.settle();
    h.click("Link a doc");
    h.click("Find a doc to link");
    h.type_text("launch");
    h.click("Link Launch plan");
    assert_eq!(meeting(&h, id).docs, Some(vec![doc]));
    h.click("Unlink Launch plan");
    assert_eq!(meeting(&h, id).docs, Some(vec![]));
    assert_eq!(h.app.data.docs.len(), docs);
    h.click("Meeting channel");
    h.click("None");
    assert_eq!(meeting(&h, id).channel, Some(0));
    assert!(!h.has("Meeting huddle"));
}

#[test]
fn the_phone_makes_the_same_ids() {
    // the iPhone test (testTheMacMakesTheSameIds) checks the same value
    assert_eq!(occurrence_id(7000, day("2026-12-19")), 1707555814102285);
}

/// Screenshots for a look by eye:
/// `WB_SHOTS=<folder> cargo test --bin workboard meeting_screenshots -- --ignored`
#[test]
#[ignore = "writes screenshots when asked"]
fn meeting_screenshots() {
    use super::layout_audit::Canvas;
    let Ok(dir) = std::env::var("WB_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    for (name, dark, w) in [("dark", true, 1200.0), ("light-narrow", false, 460.0)] {
        let mut h = Ui1::real(w, 900.0, Data::seed());
        crate::i18n::set_lang(crate::i18n::Lang::Ko);
        h.app.data.dark = dark;
        let id = weekly(&mut h);
        let general = h.channel_id("general");
        h.app.new_doc(None);
        let doc = h.app.doc_open.unwrap();
        let d = h.app.data.docs.iter_mut().find(|d| d.id == doc).unwrap();
        d.title = "회의록: #general, 2026-12-12 14:03".into();
        d.body = "## 할 일\n- [ ] 인쇄소에 전화하기".into();
        d.private = false;
        let task = h.app.data.tasks[0].id;
        let m = &mut h.app.data.extra.meetings[0];
        m.docs = Some(vec![doc]);
        m.channel = Some(general);
        m.tasks = Some(vec![task]);
        m.notes = "[ ] 회의실 예약하기".into();
        h.app.roll_meetings(at("2026-12-12", 15, 0));
        let next = occurrence_id(id, day("2026-12-19"));
        let ms = &mut h.app.data.extra.meetings;
        let m = ms.iter_mut().find(|m| m.id == next).unwrap();
        m.docs = Some(vec![doc]);
        m.notes = "[ ] 견적서 다시 받기".into();
        open_meetings(&mut h);
        h.app.meeting_open = Some(next);
        h.settle();
        Canvas::paint(&h).save(&dir.join(format!("meeting-{name}.png")), &[], h.ppp);
    }
    crate::i18n::set_lang(crate::i18n::Lang::En);
}
