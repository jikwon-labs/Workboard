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

fn report(name: &str, h: &mut Ui1) {
    let us = time_frames(h, 200, true);
    h.settle();
    eprintln!(
        "PERF {name}: {:.0} us/frame, next repaint asked in {:?}",
        us, h.repaint_delay
    );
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

    let mut h = Ui1::with_data(d.clone());
    h.app.section = Section::Planner;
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
