// Frame-time measurements for a big workspace (not run by `cargo test`):
//   cargo test --release -p workboard --bin workboard perf_ -- --ignored --nocapture --test-threads=1
// Sizes: WB_PERF_TASKS (default 5000), WB_PERF_MSGS (default 50000).

use super::harness::*;
use super::*;
use std::time::Instant;

fn env_n(k: &str, d: usize) -> usize {
    std::env::var(k)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(d)
}

/// The seed with many tasks (each with some activity and a description)
/// and one channel with many messages.
fn big() -> Data {
    let mut d = Data::seed();
    let tasks = env_n("WB_PERF_TASKS", 5000);
    let msgs = env_n("WB_PERF_MSGS", 50000);
    let base: Vec<Task> = d
        .tasks
        .iter()
        .filter(|t| t.parent.is_none())
        .cloned()
        .collect();
    let act = d
        .tasks
        .iter()
        .flat_map(|t| t.activity.iter().cloned())
        .next();
    for i in 0..tasks {
        let mut t = base[i % base.len()].clone();
        t.id = 1_000_000 + i as u64;
        t.name = format!("Generated task {i}");
        t.description = "Some longer description of the work. ".repeat(20);
        if let Some(a) = &act {
            t.activity = (0..30)
                .map(|k| {
                    let mut a = a.clone();
                    a.id = k;
                    a
                })
                .collect();
        }
        t.order = i as i64;
        d.tasks.push(t);
    }
    let ch = &mut d.channels[0];
    for i in 0..msgs {
        ch.messages.push(crate::app::slack::new_message(
            5_000_000 + i as u64,
            1 + (i as u64 % 2),
            format!("Message number {i} with a few more words in it"),
            1_700_000_000 + i as i64 * 30,
        ));
    }
    ch.messages.sort_by_key(|m| m.ts);
    d
}

fn time_frames(h: &mut Ui1, n: usize, moving: bool) -> f64 {
    for _ in 0..5 {
        h.frame(vec![]);
    }
    let t = Instant::now();
    for i in 0..n {
        let ev = if moving {
            vec![egui::Event::PointerMoved(pos2(
                700.0 + (i % 40) as f32,
                450.0,
            ))]
        } else {
            vec![]
        };
        h.frame(ev);
    }
    t.elapsed().as_secs_f64() * 1e6 / n as f64
}

/// Frames drawn while nobody touches the window for `secs` seconds of real
/// time, waiting between frames as long as each frame asked (as eframe
/// does). Under 16 ms counts as 16 ms (one display refresh).
fn idle_frames(h: &mut Ui1, secs: f64) -> usize {
    use std::time::Duration;
    let start = Instant::now();
    let t0 = h.time;
    let mut n = 0;
    loop {
        let d = h.repaint_delay.max(Duration::from_millis(16));
        if start.elapsed().as_secs_f64() + d.as_secs_f64().min(1e9) > secs {
            break;
        }
        std::thread::sleep(d);
        h.time = t0 + start.elapsed().as_secs_f64() - 0.05;
        h.frame(vec![]);
        n += 1;
    }
    n
}

fn report(name: &str, h: &mut Ui1) {
    let us = time_frames(h, 200, true);
    h.settle();
    eprintln!(
        "PERF {name}: {:.0} us/frame, next repaint asked in {:?}",
        us, h.repaint_delay
    );
}

/// `report`, then how many frames the view draws when left alone.
fn report_idle(name: &str, h: &mut Ui1) {
    report(name, h);
    let secs = env_n("WB_PERF_IDLE_SECS", 2) as f64;
    let n = idle_frames(h, secs);
    eprintln!("PERF {name} idle: {n} frames in {secs} s");
}

/// A window like `Ui1::with_data` but with no accessibility tree (no
/// screen reader or test reading the window), as the app runs for most
/// people.
fn without_accesskit(data: Data) -> Ui1 {
    let mut h = Ui1 {
        ctx: egui::Context::default(),
        app: App::build(None, Some(data)),
        time: 0.0,
        tree: vec![],
        nodes: vec![],
        ax: vec![],
        size: vec2(1440.0, 900.0),
        shapes: vec![],
        dropped: vec![],
        hovering: vec![],
        cursor: egui::CursorIcon::Default,
        repaint_delay: std::time::Duration::MAX,
        focused: true,
        commands: vec![],
        copied: None,
        opened: None,
        close_next: false,
        ppp: 1.0,
        textures: None,
    };
    h.app.notify_rt.last_clock = i64::MAX;
    h.frame(vec![]);
    h.frame(vec![]);
    h
}

/// A long doc: headings, lists, code and paragraphs, `lines` lines.
fn long_body(lines: usize) -> String {
    let mut s = String::new();
    for i in 0..lines {
        match i % 10 {
            0 => s.push_str(&format!("## Section {i}\n")),
            1 | 2 => s.push_str(&format!("- point {i} with **bold** and `code`\n")),
            3 => s.push_str("```\nlet x = 1;\n```\n"),
            _ => s.push_str(&format!(
                "Paragraph {i}: some ordinary words that wrap across the page once \
                 the window is narrow enough, with a [link](https://example.com).\n"
            )),
        }
    }
    s
}

#[test]
#[ignore]
fn perf_list_board_chat() {
    let d = big();
    eprintln!(
        "PERF data: {} tasks, {} messages",
        d.tasks.len(),
        d.channels.iter().map(|c| c.messages.len()).sum::<usize>()
    );

    // the task views show in Home with a place chosen (Section::Planner
    // is the Planner page, the same whatever the view)
    let mut h = Ui1::with_data(d.clone());
    h.app.section = Section::Home;
    h.app.loc = Location::Everything;
    h.app.view = ViewKind::List;
    report("list", &mut h);

    h.app.view = ViewKind::Board;
    report("board", &mut h);

    let mut h = Ui1::with_data(d);
    let cid = h.app.data.channels[0].id;
    h.app.section = Section::Chat;
    h.app.chat.open = Some(cid);
    report("chat", &mut h);
}

/// More views of the big workspace, each also left alone for a while to
/// count the frames it draws when idle.
#[test]
#[ignore]
fn perf_views() {
    let d = big();
    let planner = |h: &mut Ui1, view: ViewKind| {
        h.app.section = Section::Home;
        h.app.loc = Location::Everything;
        h.app.view = view;
    };

    let mut h = Ui1::with_data(d.clone());
    for (name, view) in [
        ("list", ViewKind::List),
        ("board", ViewKind::Board),
        ("table", ViewKind::Table),
        ("calendar", ViewKind::Calendar),
    ] {
        planner(&mut h, view);
        report_idle(name, &mut h);
    }

    // grouped by assignee, then sorted by assignee
    planner(&mut h, ViewKind::List);
    h.app.prefs.group_by = GroupBy::Assignee;
    report_idle("list by assignee", &mut h);
    h.app.prefs.group_by = GroupBy::Status;
    h.app.prefs.sort_by = SortBy::Assignee;
    report_idle("list sorted by assignee", &mut h);
    h.app.prefs.sort_by = SortBy::Manual;

    // a search typed in the header
    h.app.search = "task 4".into();
    report_idle("list searched", &mut h);
    h.app.search.clear();

    // the search palette with a query over every task and message
    h.app.palette = Some("number 4".into());
    report("palette", &mut h);
    h.app.palette = None;

    // a long doc, read and then edited
    let mut d2 = d.clone();
    let doc = d2.docs[0].id;
    d2.docs[0].body = long_body(3000);
    let mut h = Ui1::with_data(d2);
    h.app.section = Section::Docs;
    h.app.doc_open = Some(doc);
    h.settle();
    h.app.doc_preview = true;
    report_idle("doc preview", &mut h);
    h.app.doc_preview = false;
    report_idle("doc editor", &mut h);

    // the chat with 20 direct messages of many messages each in the sidebar
    let mut d3 = d.clone();
    let me = d3.me;
    let others: Vec<u64> = d3
        .members
        .iter()
        .map(|m| m.id)
        .filter(|id| *id != me)
        .collect();
    for k in 0..20u64 {
        let other = others[k as usize % others.len()];
        let id = 9_000_000 + k;
        let messages = (0..2000u64)
            .map(|i| {
                crate::app::slack::new_message(
                    id * 10_000 + i,
                    if i % 2 == 0 { me } else { other },
                    format!("Direct message {i}"),
                    1_700_000_000 + (i * 60 + k) as i64,
                )
            })
            .collect();
        d3.channels.push(Channel {
            id,
            kind: ChannelKind::Direct,
            members: vec![me, other],
            messages,
            ..Default::default()
        });
    }
    let mut h = Ui1::with_data(d3);
    let cid = h.app.data.channels[0].id;
    h.app.section = Section::Chat;
    h.app.chat.open = Some(cid);
    report_idle("chat with 20 dms", &mut h);

    // the same views with no accessibility tree
    let mut h = without_accesskit(d.clone());
    for (name, view) in [("list", ViewKind::List), ("board", ViewKind::Board)] {
        planner(&mut h, view);
        report_idle(&format!("{name} no accesskit"), &mut h);
    }
    let mut h = without_accesskit(d);
    let cid = h.app.data.channels[0].id;
    h.app.section = Section::Chat;
    h.app.chat.open = Some(cid);
    report_idle("chat no accesskit", &mut h);
}

// ---------------------------------------------------------------- wave 2
// Other screens of the big workspace:
//   cargo test --release -p workboard --bin workboard perf_w2 -- --ignored --nocapture --test-threads=1

/// `report` for `n` frames, each first changed by `step` (frame number).
fn report_steps(name: &str, h: &mut Ui1, n: usize, mut step: impl FnMut(&mut Ui1, usize)) {
    for i in 0..5 {
        step(h, i);
        h.frame(vec![]);
    }
    let t = Instant::now();
    for i in 0..n {
        step(h, i);
        h.frame(vec![]);
    }
    let us = t.elapsed().as_secs_f64() * 1e6 / n as f64;
    eprintln!("PERF {name}: {:.0} us/frame", us);
}

/// The id of the seed's general channel (the first one).
fn first_channel(h: &Ui1) -> u64 {
    h.app.data.channels[0].id
}

/// Every top-level task of `big` given a start and a due date over a few
/// months around today.
fn dated(mut d: Data) -> Data {
    let day = today();
    for (i, t) in d.tasks.iter_mut().enumerate() {
        let s = day + chrono::Duration::days((i % 90) as i64 - 45);
        t.start = Some(s);
        t.due = Some(s + chrono::Duration::days(3 + (i % 11) as i64));
    }
    d
}

#[test]
#[ignore]
fn perf_w2_timeline() {
    let d = dated(big());
    let mut h = without_accesskit(d.clone());
    h.app.section = Section::Home;
    h.app.loc = Location::Everything;
    h.app.view = ViewKind::Timeline;
    report_idle("w2 timeline", &mut h);
    h.app.view = ViewKind::Gantt;
    report_idle("w2 gantt", &mut h);
    let mut h = Ui1::with_data(d);
    h.app.section = Section::Home;
    h.app.loc = Location::Everything;
    h.app.view = ViewKind::Timeline;
    report("w2 timeline accesskit", &mut h);
}

/// A whiteboard with `n` shapes in a grid and `n` lines joining each to
/// the next; open on the Whiteboards page.
fn board_with(h: &mut Ui1, n: usize) -> u64 {
    h.app.new_whiteboard();
    h.app.section = Section::Whiteboards;
    h.app.sweep.wb.new = None;
    let wid = h.app.sweep.wb.open.unwrap();
    let wb = h
        .app
        .data
        .extra
        .whiteboards
        .iter_mut()
        .find(|w| w.id == wid)
        .unwrap();
    for i in 0..n {
        let (x, y) = ((i % 40) as f32 * 140.0, (i / 40) as f32 * 90.0);
        wb.shapes.push(WbShape {
            id: 7_000_000 + i as u64,
            kind: if i % 3 == 0 { "rect" } else { "pill" }.into(),
            pos: [x, y],
            size: [100.0, 50.0],
            text: format!("Step {i}"),
            color: [8, 128, 234],
            ..Default::default()
        });
    }
    for i in 0..n {
        wb.lines.push(WbLine {
            id: 8_000_000 + i as u64,
            from: 7_000_000 + i as u64,
            to: 7_000_000 + ((i + 1) % n) as u64,
            color: [32, 32, 32],
            arrow: true,
            text: if i % 10 == 0 {
                format!("line {i}")
            } else {
                String::new()
            },
            ..Default::default()
        });
    }
    wid
}

#[test]
#[ignore]
fn perf_w2_whiteboard() {
    let n = env_n("WB_PERF_SHAPES", 1000);
    // where the canvas is, read from a window with an accessibility tree
    let mut probe = Ui1::with_data(big());
    board_with(&mut probe, 0);
    probe.settle();
    let canvas = probe.rect("Whiteboard canvas").min;
    drop(probe);

    let mut h = without_accesskit(big());
    let wid = board_with(&mut h, n);
    h.app.sweep.wb.tool = crate::app::more::WbTool::Select;
    report_idle("w2 whiteboard shapes+lines", &mut h);

    // everything picked, then dragged by the first shape
    let shapes: Vec<u64> = (0..n).map(|i| 7_000_000 + i as u64).collect();
    let lines: Vec<u64> = (0..n).map(|i| 8_000_000 + i as u64).collect();
    h.app.sweep.wb.group = Some((wid, shapes, lines));
    report("w2 whiteboard all picked", &mut h);
    let grab = canvas + crate::app::more::WB_ORIGIN + vec2(50.0, 25.0);
    let press = |pos: Pos2, pressed: bool| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    h.frame(vec![egui::Event::PointerMoved(grab), press(grab, true)]);
    let frames = 100;
    let t = Instant::now();
    for i in 0..frames {
        let p = grab + vec2(i as f32 * 2.0 + 10.0, (i % 7) as f32);
        h.frame(vec![egui::Event::PointerMoved(p)]);
    }
    let us = t.elapsed().as_secs_f64() * 1e6 / frames as f64;
    let dragging = h.app.sweep.wb.shape_drag.is_some();
    h.frame(vec![press(grab + vec2(210.0, 0.0), false)]);
    eprintln!("PERF w2 whiteboard drag all: {us:.0} us/frame (dragging: {dragging})");

    // zoomed out on an empty board: the dot grid at its finest
    let mut h = without_accesskit(big());
    let wid = board_with(&mut h, 0);
    h.app.sweep.wb.view.insert(
        wid,
        crate::app::more::WbView {
            pan: egui::Vec2::ZERO,
            zoom: 0.25,
        },
    );
    report("w2 whiteboard dot grid zoomed out", &mut h);
}

/// The AI page showing a kept chat of `turns` answers, each citing `cites`
/// tasks and messages.
fn ai_page(mut d: Data, turns: usize, cites: usize) -> Ui1 {
    // (the chat is in the workspace before the app opens it)
    d.extra.shared = Some(crate::sync::SharedCfg {
        folder: String::new(),
        device: "dev1".into(),
        tag: 5,
        server: Some("127.0.0.1:1".into()),
    });
    let ch = d.channels[0].id;
    let msgs: Vec<u64> = d.channels[0].messages.iter().map(|m| m.id).collect();
    let tasks: Vec<u64> = d.tasks.iter().map(|t| t.id).collect();
    let me = d.me;
    let turns = (0..turns)
        .map(|k| {
            let mut answer = String::from("Here is what I found:\n");
            for c in 0..cites {
                let n = k * cites + c;
                if c % 2 == 0 {
                    let id = tasks[(n * 37) % tasks.len()];
                    answer.push_str(&format!("- a task to look at [task:{id}]\n"));
                } else {
                    let id = msgs[(n * 4999) % msgs.len()];
                    answer.push_str(&format!("- said in the channel [msg:{ch}:{id}]\n"));
                }
            }
            crate::model::AiChatTurn {
                id: 9_100_000 + k as u64,
                question: format!("Question {k} about the work this week"),
                answer,
                ts: 1_700_000_000 + k as i64,
            }
        })
        .collect();
    d.extra.ai_chats.push(crate::model::AiChat {
        id: 9_000_001,
        title: "A long chat".into(),
        by: me,
        created: 1,
        turns,
        personal: false,
    });
    let mut h = without_accesskit(d);
    h.app.ai_ready_now("m".into());
    h.app.ai.open = Some(9_000_001);
    h.app.section = Section::Ai;
    h.settle();
    assert_eq!(h.app.ai.open, Some(9_000_001), "the chat shows");
    h
}

#[test]
#[ignore]
fn perf_w2_ai() {
    let mut h = ai_page(big(), 20, 10);
    report_idle("w2 ai 20 turns x 10 citations", &mut h);

    // an answer coming in a few words a frame, below the kept turns
    let job = 9_200_000;
    h.app.ai.chat.push(crate::app::ai::AiQuestion {
        question: "And what is left?".into(),
        job,
        chat: 9_000_001,
    });
    h.app.ai.jobs.insert(
        job,
        crate::app::ai::AiJob {
            ask: wb_net::AiAsk::SummarizeChannel { channel: 0 },
            text: String::new(),
            state: crate::app::ai::AiState::Going,
        },
    );
    let tasks: Vec<u64> = h.app.data.tasks.iter().map(|t| t.id).collect();
    report_steps("w2 ai streaming answer", &mut h, 300, |h, i| {
        if let Some(j) = h.app.ai.jobs.get_mut(&job) {
            j.text.push_str(&format!(
                "word{i} {}",
                if i % 10 == 0 {
                    format!("[task:{}] ", tasks[i % tasks.len()])
                } else {
                    String::new()
                }
            ));
        }
    });
}

#[test]
#[ignore]
fn perf_w2_chat_find() {
    let mut d = big();
    // a link in every 50th message, a file in every 25th
    for (i, m) in d.channels[0].messages.iter_mut().enumerate() {
        if i % 50 == 0 {
            m.text
                .push_str(&format!(" see https://example.com/page/{i}"));
        }
        if i % 25 == 0 {
            m.attachments.push(Attachment {
                file: format!("{:064x}", i),
                name: format!("file-{i}.pdf"),
                kind: Default::default(),
                bytes: 1000,
                w: 0,
                h: 0,
                secs: 0.0,
                thumb: None,
            });
        }
    }
    let mut h = without_accesskit(d);
    let cid = first_channel(&h);
    h.app.section = Section::Chat;
    h.app.chat.open = Some(cid);
    h.settle();
    report_idle("w2 chat open (matching)", &mut h);

    let qs = ["number 4", "number 45", "number 4", "number 456"];
    report_steps("w2 chat find typing", &mut h, 100, |h, i| {
        h.app.channel_find = Some(qs[i % qs.len()].into());
    });
    h.app.channel_find = Some("number 45".into());
    report_idle("w2 chat find held", &mut h);
    h.app.channel_find = Some("has:link".into());
    report_idle("w2 chat find has:link", &mut h);
    h.app.channel_find = None;
    h.app.channel_panel = crate::app::chat::ChannelPanel::Files;
    report_idle("w2 chat files panel", &mut h);
    h.app.channel_panel = Default::default();
}

#[test]
#[ignore]
fn perf_w2_goals() {
    let d = big();
    let mut h = without_accesskit(d);
    let a = &mut h.app;
    let me = a.data.me;
    let ids: Vec<u64> = a
        .data
        .tasks
        .iter()
        .filter(|t| t.parent.is_none())
        .take(500)
        .map(|t| t.id)
        .collect();
    let day = today();
    for k in 0..200u64 {
        a.data.extra.goals.push(Goal {
            id: 9_300_000 + k,
            name: format!("Goal {k}: grow the thing"),
            color: [0x5f, 0x55, 0xee],
            due: Some(day + chrono::Duration::days(20)),
            owner: me,
            start: Some(day - chrono::Duration::days(40)),
            targets: vec![
                GoalTarget {
                    id: 1,
                    name: "Customers".into(),
                    kind: TargetKind::Number {
                        start: 0.0,
                        target: 300.0,
                        current: 138.0,
                        unit: "people".into(),
                    },
                },
                GoalTarget {
                    id: 2,
                    name: "Tasks".into(),
                    kind: TargetKind::Tasks { ids: ids.clone() },
                },
            ],
            ..Default::default()
        });
    }
    a.section = Section::Goals;
    a.goal.open = None;
    report_idle("w2 goals cards", &mut h);
    h.app.data.extra.goals_view = "list".into();
    report_idle("w2 goals list", &mut h);
    h.app.goal.open = Some(9_300_000);
    report_idle("w2 goal page with tasks target", &mut h);
}

#[test]
#[ignore]
fn perf_w2_form_answers() {
    let mut h = without_accesskit(big());
    h.app.section = Section::Forms;
    h.app.new_form_from(None);
    h.settle();
    let fid = h.app.form.open.unwrap();
    for t in h.app.data.tasks.iter_mut() {
        t.form = Some(fid);
    }
    h.app.data_changed();
    h.app.form.tab = crate::app::more::FormTab::Answers;
    report_idle("w2 form answers", &mut h);
}

#[test]
#[ignore]
fn perf_w2_chat_bits() {
    // the small window on the big channel
    let mut h = without_accesskit(big());
    let cid = first_channel(&h);
    h.app.open_mini(cid);
    report_idle("w2 mini window", &mut h);
    h.app.close_mini();

    // the notification scan after each of 50 remote messages
    let other = h
        .app
        .data
        .members
        .iter()
        .find(|m| m.id != h.app.data.me)
        .unwrap()
        .id;
    h.app.notify_scan();
    let t = Instant::now();
    for i in 0..50u64 {
        let m =
            crate::app::slack::new_message(9_400_000 + i, other, format!("Remote {i}"), now_ts());
        h.app.data.channels[0].messages.push(m);
        h.app.data_changed();
        h.app.notify_scan();
    }
    eprintln!(
        "PERF w2 notify_scan: {:.0} us/scan",
        t.elapsed().as_secs_f64() * 1e6 / 50.0
    );

    // the search palette as a query is typed
    let qs = [
        "n",
        "nu",
        "num",
        "numb",
        "numbe",
        "number",
        "number ",
        "number 1",
        "number 12",
    ];
    report_steps("w2 palette typing", &mut h, 90, |h, i| {
        h.app.palette = Some(qs[i % qs.len()].into());
    });
    h.app.palette = None;

    // scheduled messages over the big channel
    for k in 0..20u64 {
        h.app.data.extra.scheduled.push(wb_net::ScheduledMsg {
            id: 9_500_000 + k,
            channel: cid,
            parent: None,
            text: format!("later {k}"),
            at: now_ts() + 3600 + k as i64,
            mentions: vec![],
        });
    }
    h.app.modal = Some(Modal::Scheduled);
    report_idle("w2 scheduled messages", &mut h);
    h.app.modal = None;

    // the Inbox's Primary tab
    h.app.section = Section::Home;
    h.app.loc = Location::Inbox;
    h.app.inbox_tab = crate::app::nav::InboxTab::Primary;
    report_idle("w2 inbox primary", &mut h);
}

#[test]
#[ignore]
fn perf_w2_task_and_hubs() {
    // a task with 200 comments, a third of them replies
    let mut d = big();
    let me = d.me;
    let id = d.tasks.last().unwrap().id;
    let t = d.tasks.last_mut().unwrap();
    t.activity = (0..200u64)
        .map(|k| Activity {
            ts: 1_700_000_000 + k as i64 * 60,
            author: me,
            text: format!("Comment {k} with some words about the work"),
            comment: true,
            id: 9_600_000 + k,
            parent: (k % 3 == 2).then(|| 9_600_000 + k - 1),
            ..Default::default()
        })
        .collect();
    let mut h = without_accesskit(d);
    h.app.section = Section::Home;
    h.app.loc = Location::Everything;
    h.app.view = ViewKind::List;
    h.app.open_task = Some(id);
    report_idle("w2 task window 200 comments", &mut h);
    h.app.open_task = None;

    // a team of everyone
    let members: Vec<u64> = h.app.data.members.iter().map(|m| m.id).collect();
    h.app.section = Section::Teams;
    h.app.new_team();
    h.app.data.extra.teams.last_mut().unwrap().members = members;
    report_idle("w2 team page", &mut h);

    // timesheets with time on every task this week
    let now = now_ts();
    let people: Vec<u64> = h.app.data.members.iter().map(|m| m.id).collect();
    for (i, t) in h.app.data.tasks.iter_mut().enumerate() {
        let start = now - (i as i64 % 5) * 86_400 - 3600;
        t.time_entries.push(TimeEntry {
            start,
            end: start + 1800,
            member: people[i % people.len()],
        });
    }
    h.app.data_changed();
    h.app.section = Section::Timesheets;
    report_idle("w2 timesheets mine", &mut h);
    h.app.hub.sheets = SheetsTab::All;
    report_idle("w2 timesheets all", &mut h);
}

#[test]
#[ignore]
fn perf_w2_font_atlas() {
    let mut d = big();
    let day = today();
    let me = d.me;
    d.extra.goals.push(Goal {
        id: 9_700_000,
        name: "Revenue".into(),
        color: [0x5f, 0x55, 0xee],
        due: Some(day + chrono::Duration::days(20)),
        owner: me,
        start: Some(day - chrono::Duration::days(40)),
        targets: vec![GoalTarget {
            id: 1,
            name: "Revenue this year".into(),
            kind: TargetKind::Number {
                start: 0.0,
                target: 123_456_789_012.0,
                current: 98_765_432_101.0,
                unit: "won".into(),
            },
        }],
        ..Default::default()
    });
    let mut h = Ui1::real(1200.0, 800.0, d);
    h.app.section = Section::Goals;
    h.app.goal.open = Some(9_700_000);
    h.settle();
    let fill = |h: &Ui1| {
        h.ctx
            .fonts(|f| (f.font_atlas_fill_ratio(), f.font_image_size()))
    };
    let before = fill(&h);
    let t = Instant::now();
    for w in 0..300 {
        h.size = vec2(500.0 + w as f32 * 3.0, 800.0);
        h.frame(vec![]);
    }
    let us = t.elapsed().as_secs_f64() * 1e6 / 300.0;
    let after = fill(&h);
    eprintln!(
        "PERF w2 font atlas: {:.0} us/frame resizing; fill {:.3} -> {:.3}, image {:?} -> {:?}",
        us, before.0, after.0, before.1, after.1
    );
}
