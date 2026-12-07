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
