// Data model for the workspace: spaces, folders, lists, tasks and members.
// Default statuses and priorities follow the values recorded in MECHANICS.md.
//
// Here: the workspace (`Data`) and the thread that writes it to disk. In
// model/: the shapes (types.rs, task.rs, extra.rs), a task's history lines
// (history.rs), a doc's earlier texts (doc_versions.rs), loading and saving
// (persist.rs), lookups (query.rs), the order and my categories of channels
// (channel_order.rs) and the example workspace (demo.rs). All of
// it is reachable as `crate::model::*`.

use chrono::{Datelike, Duration, Local, NaiveDate, NaiveDateTime, NaiveTime, Timelike};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

mod channel_order;
mod demo;
mod doc_versions;
mod extra;
mod history;
mod persist;
mod query;
mod task;
mod types;

pub use doc_versions::*;
pub use extra::*;
pub use query::ListPlace;
pub use task::*;
pub use types::*;

/// Where `Extra::slack_map` sits in the saved workspace (one of
/// `sync::SHARED_MAPS`).
pub const SLACK_MAP: &str = "extra.slack_map";

/// See `Data::take_unreadable`.
static UNREADABLE: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

/// A workspace as the app wrote it before fields left at their default were
/// left out of the file (time entries' `member`, forms', whiteboards' and
/// dashboards' `owner`, dashboards' `kind`), for `sync::carry_hashes`.
pub(crate) fn legacy_shape(v: &serde_json::Value) -> serde_json::Value {
    let mut v = v.clone();
    let fill = |items: Option<&mut serde_json::Value>, keys: &[(&str, serde_json::Value)]| {
        for it in items.and_then(|a| a.as_array_mut()).into_iter().flatten() {
            if let Some(o) = it.as_object_mut() {
                for (k, d) in keys {
                    o.entry(k.to_string()).or_insert_with(|| d.clone());
                }
            }
        }
    };
    for t in v
        .get_mut("tasks")
        .and_then(|a| a.as_array_mut())
        .into_iter()
        .flatten()
    {
        fill(t.get_mut("time_entries"), &[("member", 0.into())]);
    }
    if let Some(e) = v.get_mut("extra") {
        fill(e.get_mut("forms"), &[("owner", 0.into())]);
        fill(e.get_mut("whiteboards"), &[("owner", 0.into())]);
        fill(
            e.get_mut("dashboards"),
            &[("owner", 0.into()), ("kind", "".into())],
        );
    }
    v
}

/// Stamp a workspace's change bookkeeping (`meta`) for its content as JSON
/// (`v`; any bookkeeping in it isn't read), as of `at` (milliseconds).
/// (anything noted, whether `meta`'s fingerprints are then exactly what
/// `v` gives).
pub(crate) fn stamp_value(
    meta: &mut crate::sync::SyncMeta,
    v: &serde_json::Value,
    at: i64,
) -> (bool, bool) {
    if meta.v == 1 {
        // fingerprints from before fields left at their default were
        // left out of the file: the new shape alone isn't an edit
        crate::sync::carry_hashes(meta, &legacy_shape(v), v);
    }
    crate::sync::stamp_checked(v, meta, at)
}

/// Writes workspace files off the screen's thread. Saving a large workspace
/// (turning it into text and writing it) takes long enough to be felt when
/// it happens on every key press, so the app hands a copy to this writer
/// instead and goes on drawing. Writes to one file keep their order: a newer
/// copy waiting for the same file replaces the older one. A copy whose
/// changes aren't stamped yet comes with when they were made, and is stamped
/// here, off the screen's thread too.
mod writer {
    use super::Data;
    use std::io::Write;
    use std::path::{Path, PathBuf};
    use std::sync::{Condvar, Mutex, OnceLock};

    /// A copy to write: where, and when its changes not stamped yet were made.
    struct Job {
        path: PathBuf,
        data: Data,
        stamp_at: Option<i64>,
    }

    #[derive(Default)]
    struct State {
        waiting: Vec<Job>,
        /// the files being written now
        writing: Vec<PathBuf>,
    }

    struct Writer {
        state: Mutex<State>,
        changed: Condvar,
    }

    static WRITER: OnceLock<&'static Writer> = OnceLock::new();

    fn writer() -> &'static Writer {
        WRITER.get_or_init(|| {
            let w: &'static Writer = Box::leak(Box::new(Writer {
                state: Mutex::new(State::default()),
                changed: Condvar::new(),
            }));
            std::thread::Builder::new()
                .name("workboard-save".into())
                .spawn(move || run(w))
                .expect("start the save thread");
            w
        })
    }

    fn run(w: &'static Writer) {
        loop {
            let batch = {
                let mut g = w.state.lock().unwrap_or_else(|e| e.into_inner());
                while g.waiting.is_empty() {
                    g = w.changed.wait(g).unwrap_or_else(|e| e.into_inner());
                }
                let batch = std::mem::take(&mut g.waiting);
                g.writing = batch.iter().map(|j| j.path.clone()).collect();
                batch
            };
            for j in batch {
                write_owned(j.data, j.stamp_at, &j.path);
            }
            w.state
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .writing
                .clear();
            w.changed.notify_all();
        }
    }

    pub(super) fn queue(path: PathBuf, data: Data, stamp_at: Option<i64>) {
        let w = writer();
        let mut g = w.state.lock().unwrap_or_else(|e| e.into_inner());
        let job = Job {
            path,
            data,
            stamp_at,
        };
        match g.waiting.iter_mut().find(|j| j.path == job.path) {
            Some(slot) => *slot = job,
            None => g.waiting.push(job),
        }
        drop(g);
        w.changed.notify_all();
    }

    /// Wait until nothing is queued or being written (without starting the
    /// writer when nothing ever was).
    pub(super) fn flush() {
        let Some(w) = WRITER.get() else {
            return;
        };
        let mut g = w.state.lock().unwrap_or_else(|e| e.into_inner());
        while !g.waiting.is_empty() || !g.writing.is_empty() {
            g = w.changed.wait(g).unwrap_or_else(|e| e.into_inner());
        }
    }

    /// Wait until nothing for the file `p` is queued or being written:
    /// before reading it, so a copy on its way isn't read as it was before.
    pub(super) fn flush_path(p: &Path) {
        let Some(w) = WRITER.get() else {
            return;
        };
        let mut g = w.state.lock().unwrap_or_else(|e| e.into_inner());
        while g.waiting.iter().any(|j| j.path == p) || g.writing.iter().any(|q| q == p) {
            g = w.changed.wait(g).unwrap_or_else(|e| e.into_inner());
        }
    }

    /// The whole file at once: written beside it, then moved over it, so a
    /// crash midway leaves the last whole copy. Compact text (no
    /// indentation) is smaller and quicker to write and to read back, and
    /// this computer's sync fingerprints are left out when opening the file
    /// can work them out again (`leave_out_hashes`).
    pub(super) fn write(d: &Data, p: &Path) {
        let Ok(mut v) = serde_json::to_value(d) else {
            return;
        };
        // the bookkeeping as it is, not read back out of the JSON
        if crate::sync::hashes_current(&d.extra.sync, &v) {
            if let Some(m) = v.pointer_mut("/extra/sync") {
                crate::sync::leave_out_meta_hashes(m);
            }
        }
        put(&v, p);
    }

    /// `write` for a copy of its own, first stamped as of `stamp_at` when
    /// that is given (as `App::stamp_now` would stamp it). The bookkeeping
    /// goes into the JSON last, without the fingerprints when they are left
    /// out, and is fingerprinted only once.
    pub(super) fn write_owned(mut d: Data, stamp_at: Option<i64>, p: &Path) {
        let mut meta = std::mem::take(&mut d.extra.sync);
        let Ok(mut v) = serde_json::to_value(&d) else {
            return;
        };
        drop(d);
        let current = match stamp_at {
            Some(at) => super::stamp_value(&mut meta, &v, at).1,
            None => crate::sync::hashes_current(&meta, &v),
        };
        if current {
            meta.hashes.clear();
            meta.field_hashes.clear();
            meta.parents.clear();
            meta.value_hashes.clear();
        }
        let Ok(mut m) = serde_json::to_value(&meta) else {
            return;
        };
        if current {
            crate::sync::leave_out_meta_hashes(&mut m);
        }
        if let Some(e) = v.get_mut("extra").and_then(|e| e.as_object_mut()) {
            e.insert("sync".into(), m);
        }
        put(&v, p);
    }

    fn put(v: &serde_json::Value, p: &Path) {
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let tmp = p.with_extension("json.tmp");
        let written = std::fs::File::create(&tmp).ok().and_then(|f| {
            let mut out = std::io::BufWriter::with_capacity(1 << 16, f);
            serde_json::to_writer(&mut out, v).ok()?;
            out.flush().ok()
        });
        if written.is_some() {
            let _ = std::fs::rename(&tmp, p);
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Data {
    pub workspace: String,
    pub spaces: Vec<Space>,
    pub tasks: Vec<Task>,
    pub members: Vec<Member>,
    pub me: u64,
    pub next_id: u64,
    pub favorites: Vec<Location>,
    #[serde(default)]
    pub dark: bool,
    #[serde(default)]
    pub docs: Vec<Doc>,
    #[serde(default)]
    pub channels: Vec<Channel>,
    #[serde(default)]
    pub extra: Extra,
}

pub fn now_ts() -> i64 {
    Local::now().timestamp()
}

pub fn today() -> NaiveDate {
    Local::now().date_naive()
}

/// The Sunday that starts the week of `d`, whatever the Labs option says:
/// the Calendar grid, the date picker and Timesheets (whose saved rows are
/// keyed by this day) always begin on Sunday. See `Data::week_start`.
pub fn sunday_week_start(d: NaiveDate) -> NaiveDate {
    d - Duration::days(d.weekday().num_days_from_sunday() as i64)
}

/// A Labs option. They are saved as their `key` strings in `Extra::labs`,
/// which can also hold options from newer apps.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lab {
    /// Compact list rows.
    Compact,
    /// Weeks start on Monday ("this week" in the Planner, filters and
    /// dashboard cards).
    WeekMonday,
    /// Confetti when a task is completed.
    Confetti,
}

impl Lab {
    pub fn key(self) -> &'static str {
        match self {
            Lab::Compact => "compact",
            Lab::WeekMonday => "week_monday",
            Lab::Confetti => "confetti",
        }
    }
}

impl Data {
    /// Whether a Labs option is on.
    pub fn lab(&self, lab: Lab) -> bool {
        self.extra.labs.iter().any(|l| l == lab.key())
    }

    /// Turns a Labs option on or off, keeping any options this app doesn't know.
    pub fn set_lab(&mut self, lab: Lab, on: bool) {
        self.extra.labs.retain(|l| l != lab.key());
        if on {
            self.extra.labs.push(lab.key().to_string());
        }
    }

    /// The first day of the week of `d` as the workspace counts weeks:
    /// Sunday, or Monday with the Labs option. "This week" is
    /// `week_start(today())`.
    pub fn week_start(&self, d: NaiveDate) -> NaiveDate {
        if self.lab(Lab::WeekMonday) {
            d - Duration::days(d.weekday().num_days_from_monday() as i64)
        } else {
            sunday_week_start(d)
        }
    }
}

impl Data {
    pub fn new_id(&mut self) -> u64 {
        if let Some(tag) = self.extra.shared.as_ref().map(|s| s.tag as u64 % 1024) {
            // shared: ids end in this computer's tag, so nobody else makes the same one
            let ms = chrono::Utc::now().timestamp_millis().max(0) as u64;
            let mut id = ms * 1024 + tag;
            if id <= self.next_id {
                id = (self.next_id / 1024 + 1) * 1024 + tag;
            }
            self.next_id = id;
            return id;
        }
        self.next_id += 1;
        self.next_id
    }
}
