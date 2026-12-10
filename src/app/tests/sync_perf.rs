// Ignored benchmarks for keeping a big synced workspace: stamping and
// sending a change, taking in a teammate's message, handing the workspace
// to the writer and opening it again. Each prints PERF lines. Run:
//
//   cargo test --release -p workboard sync_perf -- --ignored --nocapture --test-threads=1
//
// The workspace is made up (no real data): WB_PERF_TASKS tasks (default
// 5000) and WB_PERF_MSGS messages (default 12000) over 4 channels, every
// tenth message with two replies and a reaction.

use super::*;
use std::time::{Duration, Instant};

fn env_n(name: &str, default: usize) -> usize {
    std::env::var(name)
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(default)
}

/// A made-up workspace with `tasks` tasks and `msgs` messages over four
/// channels, built from the example workspace's own items.
pub(super) fn big_data(tasks: usize, msgs: usize) -> Data {
    let seed = Data::seed();
    let mut v = serde_json::to_value(&seed).unwrap();
    let task = v["tasks"][0].clone();
    let list = task["list_id"].clone();
    let mut msg = None;
    for c in v["channels"].as_array().unwrap() {
        if let Some(m) = c["messages"].as_array().and_then(|m| m.first()) {
            msg = Some(m.clone());
            break;
        }
    }
    let msg = msg.unwrap();
    let mut id = 50_000_000u64;
    let mut next = || {
        id += 1024;
        id
    };
    let ts = v["tasks"].as_array_mut().unwrap();
    for i in 0..tasks {
        let mut t = task.clone();
        t["id"] = next().into();
        t["list_id"] = list.clone();
        t["name"] = format!("Task number {} with a longer name", i).into();
        t["description"] = format!("Some words about task {}. ", i).repeat(4).into();
        ts.push(t);
    }
    let chans = v["channels"].as_array_mut().unwrap();
    let per = msgs / 4;
    for (c, ch) in chans.iter_mut().take(4).enumerate() {
        let arr = ch["messages"].as_array_mut().unwrap();
        for i in 0..per {
            let mut m = msg.clone();
            m["id"] = next().into();
            m["ts"] = (1_700_000_000 + (c * per + i) as i64).into();
            m["text"] = format!(
                "Message {} in channel {}: hello there, how is it going?",
                i, c
            )
            .into();
            m["replies"] = serde_json::json!([]);
            m["reactions"] = serde_json::json!([]);
            if i % 10 == 0 {
                let mut r = msg.clone();
                r["replies"] = serde_json::json!([]);
                r["reactions"] = serde_json::json!([]);
                let mut rs = vec![];
                for k in 0..2 {
                    r["id"] = next().into();
                    r["ts"] = (1_700_000_000 + (c * per + i) as i64 + k + 1).into();
                    r["text"] = format!("Reply {} to {}", k, i).into();
                    rs.push(r.clone());
                }
                m["replies"] = serde_json::Value::Array(rs);
                m["reactions"] = serde_json::json!([{"emoji": "👍", "users": [2, 3]}]);
            }
            arr.push(m);
        }
    }
    serde_json::from_value(v).unwrap()
}

/// `big_data` as a workspace on a (made-up) team server, stamped once.
pub(super) fn big_app() -> App {
    // timed as the app runs: without the tests' checks
    super::super::together::CHECK_PARTS.with(|c| c.set(false));
    let d = big_data(env_n("WB_PERF_TASKS", 5000), env_n("WB_PERF_MSGS", 12000));
    let mut a = App::build(None, Some(d));
    a.data.extra.shared = Some(crate::sync::SharedCfg {
        folder: String::new(),
        device: "perf".into(),
        tag: 1,
        server: Some("127.0.0.1:1".into()),
    });
    a.sync_note_change();
    // a connection that never gets anywhere: what is pushed waits in it
    a.sync_rt.net = Some(wb_net::Client::start(
        "127.0.0.1:1",
        Default::default(),
        std::sync::Arc::new(|| {}),
    ));
    a
}

/// The median of `n` runs of `f`, in milliseconds.
pub(super) fn time_ms(n: usize, mut f: impl FnMut()) -> f64 {
    let mut ts: Vec<Duration> = (0..n)
        .map(|_| {
            let t = Instant::now();
            f();
            t.elapsed()
        })
        .collect();
    ts.sort();
    ts[n / 2].as_secs_f64() * 1000.0
}

fn perf(what: &str, ms: f64) {
    println!("PERF {:<48} {:>9.2} ms", what, ms);
}

/// The general channel (the first one with messages).
fn busy_channel(a: &App) -> u64 {
    a.data
        .channels
        .iter()
        .max_by_key(|c| c.messages.len())
        .unwrap()
        .id
}

#[test]
#[ignore]
fn sync_perf_big_channels() {
    let mut a = big_app();
    let file = serde_json::to_vec(&a.data).unwrap();
    println!(
        "PERF workspace: {} tasks, {} messages, {:.1} MB",
        a.data.tasks.len(),
        a.data
            .channels
            .iter()
            .map(|c| c.messages.len())
            .sum::<usize>(),
        file.len() as f64 / 1e6
    );

    // 1. a one-field edit going out: stamped and handed to the connection
    let t0 = a.data.tasks[3].id;
    let mut n = 0;
    perf(
        "edit: write_shared (stamp + push copy)",
        time_ms(7, || {
            n += 1;
            a.data.tasks.iter_mut().find(|t| t.id == t0).unwrap().name = format!("Renamed {}", n);
            a.sync_mark_change();
            a.write_shared();
        }),
    );
    // what the connection then does with the copy: the part to send
    let mut shared = serde_json::to_value(&a.data).unwrap();
    crate::sync::make_shareable(&mut shared);
    let summary = crate::sync::Summary::of(&shared);
    perf(
        "edit: net thread delta(summary, copy)",
        time_ms(7, || {
            let _ = crate::sync::delta(&summary, &shared);
        }),
    );

    // 2. a teammate's one new message coming in
    let ch = busy_channel(&a);
    let mut b = App::build(None, Some(a.data.clone()));
    let mut parts = vec![];
    for i in 0..7 {
        let mut before = serde_json::to_value(&b.data).unwrap();
        crate::sync::make_shareable(&mut before);
        let s = crate::sync::Summary::of(&before);
        let id = b.data.new_id();
        let c = b.data.channels.iter_mut().find(|c| c.id == ch).unwrap();
        let mut m = c.messages[0].clone();
        m.id = id;
        m.ts = 1_800_000_000 + i;
        m.text = format!("New message {}", i);
        m.replies.clear();
        m.reactions.clear();
        c.messages.push(m);
        b.sync_note_change();
        let mut after = serde_json::to_value(&b.data).unwrap();
        crate::sync::make_shareable(&mut after);
        parts.push(crate::sync::delta(&s, &after).unwrap());
    }
    let mut parts = parts.into_iter();
    perf(
        "merge_in: one new message (delta)",
        time_ms(7, || {
            assert!(a.merge_in(&[parts.next().unwrap()], &[]));
        }),
    );
    // and a reaction on an old message deep in the channel
    let mut parts = vec![];
    for i in 0..7 {
        let mut before = serde_json::to_value(&b.data).unwrap();
        crate::sync::make_shareable(&mut before);
        let s = crate::sync::Summary::of(&before);
        let c = b.data.channels.iter_mut().find(|c| c.id == ch).unwrap();
        c.messages[100 + i].reactions.push(Reaction {
            emoji: "🎉".into(),
            users: vec![2],
        });
        b.sync_note_change();
        let mut after = serde_json::to_value(&b.data).unwrap();
        crate::sync::make_shareable(&mut after);
        parts.push(crate::sync::delta(&s, &after).unwrap());
    }
    let mut parts = parts.into_iter();
    perf(
        "merge_in: a reaction on an old message",
        time_ms(7, || {
            assert!(a.merge_in(&[parts.next().unwrap()], &[]));
        }),
    );

    // 3. handing the workspace to the writer
    perf(
        "save: data_to_save (UI thread)",
        time_ms(7, || {
            let _ = a.data_to_save();
        }),
    );

    // 4. opening it: parse and the fingerprints left out of the file
    let _home = HOME_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let home = temp_home("home-sync-perf");
    std::fs::create_dir_all(&home).unwrap();
    super::point_home(&home);
    a.persist = true;
    a.ws_file = "workspace-perf.json".into();
    perf(
        "save: save_now (writer, waited for)",
        time_ms(5, || a.save_now()),
    );
    let bytes = std::fs::metadata(Data::file_path("workspace-perf.json"))
        .unwrap()
        .len();
    println!("PERF saved file: {:.1} MB", bytes as f64 / 1e6);
    perf(
        "open: Data::load_file",
        time_ms(5, || {
            let d = Data::load_file("workspace-perf.json").unwrap();
            assert!(!d.extra.sync.hashes.is_empty());
        }),
    );
    let text = std::fs::read_to_string(Data::file_path("workspace-perf.json")).unwrap();
    perf(
        "open: parse only",
        time_ms(5, || {
            let _: Data = serde_json::from_str(&text).unwrap();
        }),
    );
    let d = Data::load_file("workspace-perf.json").unwrap();
    perf(
        "open: App::build",
        time_ms(3, || {
            let _ = App::build(None, Some(d.clone()));
        }),
    );
}

#[test]
#[ignore]
fn sync_perf_breakdown() {
    let a = big_app();
    let mut d = a.data.clone();
    let meta = std::mem::take(&mut d.extra.sync);
    perf(
        "to_value(Data) without sync",
        time_ms(7, || {
            let _ = serde_json::to_value(&d).unwrap();
        }),
    );
    let v = serde_json::to_value(&d).unwrap();
    perf(
        "fingerprints(v)",
        time_ms(7, || {
            let _ = crate::sync::fingerprints(&v);
        }),
    );
    perf(
        "part_hashes(v)",
        time_ms(7, || {
            let _ = crate::sync::part_hashes(&v);
        }),
    );
    perf(
        "value_hashes(v)",
        time_ms(7, || {
            let _ = crate::sync::value_hashes(&v);
        }),
    );
    let mut m = meta.clone();
    perf(
        "stamp(v) nothing changed",
        time_ms(7, || {
            crate::sync::stamp(&v, &mut m, 1);
        }),
    );
    let mut cache = None;
    let mut m = meta.clone();
    crate::sync::stamp_cached(&v, &mut m, 1, &mut cache);
    perf(
        "stamp_cached(v) nothing changed",
        time_ms(7, || {
            crate::sync::stamp_cached(&v, &mut m, 1, &mut cache);
        }),
    );
    perf(
        "clone Value",
        time_ms(7, || {
            let _ = v.clone();
        }),
    );
    perf(
        "clone SyncMeta",
        time_ms(7, || {
            let _ = meta.clone();
        }),
    );
    perf(
        "to_value(SyncMeta)",
        time_ms(7, || {
            let _ = serde_json::to_value(&meta).unwrap();
        }),
    );
    perf(
        "from_value Data",
        time_ms(5, || {
            let _: Data = serde_json::from_value(v.clone()).unwrap();
        }),
    );
    perf(
        "deserialize(&v) Data",
        time_ms(5, || {
            let _: Data = serde::Deserialize::deserialize(&v).unwrap();
        }),
    );
    perf(
        "stamps_of-ish to_value meta",
        time_ms(5, || {
            let mut s = v.clone();
            crate::sync::make_shareable(&mut s);
        }),
    );
}

#[test]
#[ignore]
fn sync_perf_sig() {
    let a = big_app();
    let mut d = a.data.clone();
    let _ = std::mem::take(&mut d.extra.sync);
    perf(
        "to_writer(sink) Data",
        time_ms(7, || {
            serde_json::to_writer(std::io::sink(), &d).unwrap();
        }),
    );
    perf(
        "to_vec Data",
        time_ms(7, || {
            let _ = serde_json::to_vec(&d).unwrap();
        }),
    );
    perf(
        "clone Data w/o meta",
        time_ms(7, || {
            let _ = d.clone();
        }),
    );
}

/// For a profiler: many teammate messages and own edits in a row.
#[test]
#[ignore]
fn sync_perf_loop() {
    let mut a = big_app();
    let ch = busy_channel(&a);
    let mut b = App::build(None, Some(a.data.clone()));
    let mut parts = vec![];
    for i in 0..40 {
        let mut before = serde_json::to_value(&b.data).unwrap();
        crate::sync::make_shareable(&mut before);
        let s = crate::sync::Summary::of(&before);
        let id = b.data.new_id();
        let c = b.data.channels.iter_mut().find(|c| c.id == ch).unwrap();
        let mut m = c.messages[0].clone();
        m.id = id;
        m.ts = 1_800_000_000 + i;
        m.text = format!("New message {}", i);
        m.replies.clear();
        m.reactions.clear();
        c.messages.push(m);
        b.sync_note_change();
        let mut after = serde_json::to_value(&b.data).unwrap();
        crate::sync::make_shareable(&mut after);
        parts.push(crate::sync::delta(&s, &after).unwrap());
    }
    let what = std::env::var("WB_PERF_WHAT").unwrap_or_default();
    let t = Instant::now();
    if what != "write" {
        for p in parts {
            a.merge_in(&[p], &[]);
        }
    }
    if what != "merge" {
        let t0 = a.data.tasks[3].id;
        for n in 0..40 {
            a.data.tasks.iter_mut().find(|t| t.id == t0).unwrap().name = format!("R {}", n);
            a.sync_mark_change();
            a.write_shared();
        }
    }
    println!("PERF loop {:?}", t.elapsed());
}
