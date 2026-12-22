// workboard-server: keeps the team's copy of a Workboard workspace, keeps
// every connected app in step with it (see wb_net for the messages), decides
// who may sign in, and keeps backups.
//
// Files in the server folder:
//   workspace.json        the team's copy
//   server.json           devices (hashed tokens, member, id tag), roles,
//                         open invites, accounts (email, salted password
//                         hash), iPhone push tokens, revision number
//   mine.json             each person's reading state and notification
//                         choices (older servers kept it in server.json)
//   resume.json           which run of the server and revision
//                         workspace.json is the copy of, so apps catch up
//                         across a restart (see store.rs `Resume`)
//   mail.json             how to send email (see mail.rs); optional
//   apns.json             how to reach Apple's push service, for
//                         notifications on iPhones (see push.rs); optional
//   ai-key.json           the Anthropic API key the workspace's owner set
//                         for the apps' AI tools (see ai.rs); optional
//   outbox/               mails written here instead of sent (mail.json
//                         "transport": "folder")
//   backups/              hourly-YYYYMMDD-HH.json (48 kept),
//                         daily-YYYYMMDD.json (30 kept), before-restore-*.json
//                         (20 kept)
//   admin-request.json    a request from the `workboard-server` admin
//   admin-result.json     commands, picked up within a second (see admin)
//   updates/              app updates: appcast.xml and the Workboard-*.zip it
//                         lists, served at /updates/<file> for Sparkle; the
//                         newest app is also at /download/mac (-arm64.dmg,
//                         else -arm64.zip) and /download/windows
//                         (-windows-x64.zip) (scripts/publish-update.sh puts
//                         them here)
//   files/                pictures and videos for chat messages, named by
//                         the sha256 of their contents (see files.rs)
//   whisper.json          the whisper.cpp command and model that write down
//                         huddle recordings for meeting notes (notes.rs);
//                         optional
//   recordings/           huddles being recorded or written down (notes.rs)
//   github.json           the server's GitHub App, for /github in channels
//                         (see github.rs, docs/github.md); optional
// Everything is written to a temporary file first and then renamed, at most
// a second after a change, and once more when the server stops.
//
// Signing in: the first app to reach an empty server claims it and its
// person becomes the owner. Everyone else needs a one-time invite code made
// by the owner or an admin, which signs that computer in as one member of
// the workspace and gives it a token for later. Owners and admins can also
// change roles and remove someone's access.
//
// Accounts: joining with an invite code (or setting up an empty server) can
// also choose a password (someone who already has one keeps it); the
// account's email is the one on the person's member record. With it the person signs in on any other computer or phone
// without a new code. When mail.json is set up the server emails invite codes
// (with a link to /join) and password-reset codes (POST /auth/forgot).
// Removing someone's access also deletes their account.

use axum::extract::State;
use axum::http::{header, Method, StatusCode, Version};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use futures_util::{SinkExt, StreamExt};
use hyper_util::rt::TokioIo;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{broadcast, watch};
use tokio_tungstenite::tungstenite::protocol::{Role as WsRole, WebSocketConfig};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::WebSocketStream;
use wb_net::{Backup, Msg, Person, Role, SignIn, CODE_AUTH, CODE_DENIED, MIN_PASSWORD};

pub mod ai;
mod files;
pub mod github;
pub use files::{collect_garbage, file_name_ok, parse_range, FILES_DIR, FILE_KEEP_DAYS, MAX_FILE};
pub mod mail;
pub mod mcp;
pub use mail::{load_mail, MailCfg, MAIL_FILE, OUTBOX_DIR};
pub mod push;
pub use push::{load_apns, ApnsCfg, APNS_FILE};
pub mod registry;
pub mod spaces;
#[cfg(feature = "testing")]
pub mod testing;

pub const WORKSPACE_FILE: &str = "workspace.json";
pub const STATE_FILE: &str = "server.json";
/// Each member's reading state (`Saved::mine`); older servers kept it in server.json.
pub const MINE_FILE: &str = "mine.json";
/// Which run and revision workspace.json is the copy of (`store::Resume`).
pub const RESUME_FILE: &str = "resume.json";
pub const BACKUP_DIR: &str = "backups";
pub const UPDATES_DIR: &str = "updates";
/// The folder (in the server's) the web app is served from (/app/).
pub const WEB_DIR: &str = "web";
pub const REQUEST_FILE: &str = "admin-request.json";
pub const RESULT_FILE: &str = "admin-result.json";
/// Kept locked while the server runs, so a command can tell a busy server
/// from one that is off.
pub const RUNNING_FILE: &str = "running.lock";
/// LiveKit address and keys for voice huddles (written by deploy/use-livekit-cloud.sh).
pub const LIVEKIT_FILE: &str = "livekit.json";
/// How long a call token lets someone into a huddle. Apps ask for one
/// each time they join and use it at once; once in, LiveKit gives them
/// fresh ones itself, so a long huddle (or the recorder in it) stays. Kept
/// short so a token someone keeps after they may no longer be in the
/// huddle (left a private channel, access removed) soon lets nobody in.
pub const CALL_TOKEN_SECS: i64 = 15 * 60;
pub const KEEP_HOURLY: usize = 48;
pub const KEEP_DAILY: usize = 30;
/// Invite codes stop working after this long.
pub const INVITE_DAYS: i64 = 7;
/// Password-reset codes stop working after this long.
pub const RESET_MINUTES: i64 = 30;
/// A code that signs a phone in (`create_link_code`) works this long...
pub const LINK_SECS: i64 = 5 * 60;
/// ...and at most this many wrong ones are taken a minute in a workspace.
/// With 31^6 possible codes that leaves no real chance of guessing one.
pub const LINK_TRIES_A_MINUTE: u32 = 20;
/// At most this many link codes wait at once in a workspace.
const MAX_LINKS: usize = 1_000;
/// Wrong passwords or reset codes in a row before an email is locked...
pub const MAX_TRIES: u32 = 5;
/// ...for this long.
pub const LOCK_MINUTES: i64 = 15;
/// At most this many emails' wrong tries are kept in memory.
const MAX_FAIL_ENTRIES: usize = 10_000;
/// PBKDF2-HMAC-SHA256 rounds for new password hashes.
const PBKDF2_ROUNDS: u32 = 100_000;
/// before-restore-*.json copies kept (the newest ones).
pub const KEEP_BEFORE_RESTORE: usize = 20;
/// A claim on an empty server that never brought its workspace (the app quit
/// right after) gives way to another claim after this long.
pub const CLAIM_WAIT_SECS: u64 = 60;
/// The largest first message (hello) before someone has signed in.
pub const MAX_HELLO: usize = 64 << 10;

mod admin;
mod auth;
mod canon;
pub mod crash;
mod curl;
pub mod hooks;
mod jobs;
pub mod joins;
mod livekit;
mod mine;
pub mod news;
pub mod notes;
mod notify;
mod routes;
mod schedule;
mod state;
mod store;
mod util;
mod ws;

pub use admin::*;
pub use canon::*;
pub use livekit::*;
pub use routes::*;
pub use state::*;
pub use store::*;
pub use util::*;
use ws::*;

// --------------------------------------------------------------------- hub

struct Inner {
    canon: Option<Arc<Value>>,
    saved: Saved,
    dirty: bool,
    /// Someone's own reading state changed (mine.rs): mine.json is written
    /// once this time comes (MINE_WAIT after the first change not written),
    /// server.json and the team's copy keep their own pace.
    mine_due: Option<std::time::Instant>,
    /// The team's copy changed and isn't on disk yet: when the first and the
    /// latest of those changes were made (see `Hub::save`).
    canon_due: Option<(std::time::Instant, std::time::Instant)>,
    /// email (normalized) -> (reset code, when made); kept in memory only
    resets: std::collections::HashMap<String, (String, i64)>,
    /// email (normalized) -> (wrong tries in a row, time of the last one)
    fails: std::collections::HashMap<String, (u32, i64)>,
    /// email (normalized) -> when a reset code was last mailed to it
    mailed: std::collections::HashMap<String, i64>,
    /// codes that sign a phone in as the person whose computer showed them
    /// (`create_link_code`); kept in memory only
    links: std::collections::HashMap<String, LinkRec>,
    /// wrong link codes typed in this workspace: (how many, when the first
    /// of the current minute came)
    link_fails: (u32, i64),
    /// the revision and hour of the last backup check (`backup_now`), which
    /// found the backups up to date
    backed_up: Option<(u64, String)>,
    /// when `Saved::graves` and `Saved::trashed` last let go of what is
    /// older than GRAVE_DAYS (ms; 0 at start): at most once an hour, not
    /// on every change (notify.rs)
    graves_pruned: i64,
    /// what the pushes merged since the last revision changed in the
    /// team's copy, while they can tell (`MergedSince`)
    merged: Option<MergedSince>,
    /// resume.json may be on disk, saying this run's number and the
    /// revision the copy on disk is of. The next revision takes it away
    /// before anyone gets that revision (`Hub::next_revision`): a run that
    /// ends without saving (a panic, a power cut) then starts a new run,
    /// instead of numbering its revisions again from the saved one with
    /// different contents under the same numbers apps already have.
    resume_on_disk: bool,
}

/// What the pushes merged into the team's copy since a revision changed
/// (`wb_sync::Touched`), for making that revision's successor's update
/// from those items only (`Order::send`). Copies are told apart by their
/// `Arc`: every change to the team's copy goes through `Arc::make_mut` or
/// a new `Arc`, which, with these (weak) handles on it, gives it a new
/// place. Anything changed some other way breaks the chain and the update
/// is made from the whole copy, as always.
struct MergedSince {
    /// the copy of the revision
    sent: std::sync::Weak<Value>,
    /// the copy after the last merge counted here
    now: std::sync::Weak<Value>,
    /// what those merges changed
    touched: wb_sync::Touched,
}

/// The updates the connections are sent, made one revision after another
/// (`Hub::order`). Locked after `Inner` (never the other way round): a
/// revision takes it before letting go of `Inner`, so each goes out in
/// turn, and a merge can let go of `Inner` while its update is made.
#[derive(Default)]
struct Order {
    /// what the team's copy held at the last broadcast, to send apps only
    /// what changed since (`wb_sync::delta`)
    summary: Option<wb_sync::Summary>,
    /// that copy (to tell whether `NewRevision::merged` is about it)
    last: std::sync::Weak<Value>,
    /// what the recent revisions changed, for apps that reconnect
    catchup: Catchup,
}

/// In tests, every update made from what merges touched is checked
/// against the one made from the whole copy (`Order::send`), except in the
/// timing tests (`testing::perf_workspace`), where it would be timed too.
#[cfg(test)]
static CHECK_QUICK_UPDATES: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(true);

/// A new revision of the team's copy whose update isn't made yet
/// (`Hub::next_revision`, `Order::send`).
struct NewRevision {
    rev: u64,
    /// the copy of that revision (None: no copy yet)
    data: Option<Arc<Value>>,
    /// it goes whole (a restore)
    whole: bool,
    /// owners and admins then
    managers: Vec<u64>,
    /// what it changed since the copy of an earlier revision, when only
    /// merges did (`MergedSince`)
    merged: Option<(std::sync::Weak<Value>, wb_sync::Touched)>,
}

impl Order {
    /// Make the update for `new` (what changed since the last one, unless
    /// it goes whole) and send it to every connection.
    fn send(&mut self, new: NewRevision, updates: &broadcast::Sender<Arc<Canon>>) {
        let Some(c) = new.data else {
            self.catchup.note(new.rev, None);
            return;
        };
        let (delta, changes) = match self.summary.as_mut() {
            Some(s) if !new.whole => {
                // from what the merges since the last update touched, when
                // that update was of the copy they started from
                let quick = match &new.merged {
                    Some((sent, t)) if sent.ptr_eq(&self.last) => {
                        #[cfg(test)]
                        let before = s.clone();
                        let quick = wb_sync::delta_advance_touched(s, &c, t);
                        // (in tests, always checked against the whole way)
                        #[cfg(test)]
                        if let Some(q) = quick.as_ref().filter(|_| {
                            CHECK_QUICK_UPDATES.load(std::sync::atomic::Ordering::Relaxed)
                        }) {
                            let mut whole = before;
                            assert_eq!(wb_sync::delta_advance(&mut whole, &c), *q);
                            assert!(whole == *s);
                        }
                        quick
                    }
                    _ => None,
                };
                let (d, ch) = quick.unwrap_or_else(|| wb_sync::delta_advance(s, &c));
                (Some(d.unwrap_or_else(|| serde_json::json!({}))), Some(ch))
            }
            _ => {
                self.summary = Some(wb_sync::Summary::of(&c));
                (None, None)
            }
        };
        self.last = Arc::downgrade(&c);
        self.catchup.note(new.rev, changes);
        let _ = updates.send(Arc::new(Canon::new(c, new.rev, delta, new.managers)));
    }
}

/// The most revisions `Catchup` keeps, and the most ids in them together:
/// an app away for longer gets the whole copy.
const CATCHUP_REVS: usize = 5000;
const CATCHUP_SIZE: usize = 200_000;

/// What each recent revision changed (`wb_sync::Changes`): an app that
/// reconnects with the copy of a revision still in here gets one part with
/// all of it (`Hub::catch_up`) instead of the whole workspace.
#[derive(Default)]
struct Catchup {
    /// the oldest revision an app can catch up from (None: none)
    from: Option<u64>,
    /// the revisions after `from`, in order, each with what it changed
    revs: std::collections::VecDeque<(u64, wb_sync::Changes)>,
    /// how many things they name together (`Changes::len`)
    size: usize,
}

impl Catchup {
    /// After revision `rev`: what it changed, or None when it went whole
    /// (a restore, the first after starting), which nothing before it can
    /// catch up across.
    fn note(&mut self, rev: u64, changes: Option<wb_sync::Changes>) {
        let follows = self.revs.back().map(|(r, _)| *r).or(self.from) == Some(rev - 1);
        match changes {
            Some(ch) if follows => {
                self.size += ch.len();
                self.revs.push_back((rev, ch));
                while self.revs.len() > CATCHUP_REVS || self.size > CATCHUP_SIZE {
                    let Some((r, ch)) = self.revs.pop_front() else {
                        break;
                    };
                    self.size -= ch.len();
                    self.from = Some(r);
                }
            }
            _ => {
                self.revs.clear();
                self.size = 0;
                self.from = Some(rev);
            }
        }
    }

    /// Everything changed after revision `since`, when it can say (`since`
    /// is `newest` or one of the revisions it keeps, or the one before).
    fn since(&self, since: u64, newest: u64) -> Option<wb_sync::Changes> {
        let from = self.from?;
        if since < from || since > newest {
            return None;
        }
        let mut all = wb_sync::Changes::default();
        for (r, ch) in &self.revs {
            if *r > since {
                all.add(ch);
            }
        }
        Some(all)
    }
}

/// The copies a connection last sent its app (`Hub::seen`): their
/// revisions and what each left out (`left_out`), newest last.
#[derive(Default)]
pub(crate) struct Seen {
    member: u64,
    sent: std::collections::VecDeque<(u64, Arc<Vec<u64>>)>,
}

/// How many of them `Seen` keeps: an app that lost more than this many on
/// the way when its connection broke gets the whole copy.
const SEEN_KEPT: usize = 16;

impl Seen {
    pub(crate) fn sent(&mut self, rev: u64, left_out: &Arc<Vec<u64>>) {
        self.sent.push_back((rev, left_out.clone()));
        while self.sent.len() > SEEN_KEPT {
            self.sent.pop_front();
        }
    }
}

impl Inner {
    /// Refuse while an email has had too many wrong tries.
    fn locked(&self, email: &str) -> Option<String> {
        let (n, last) = self.fails.get(&norm_email(email)).copied()?;
        (n >= MAX_TRIES && now_ms() - last < LOCK_MINUTES * 60_000).then(|| {
            format!(
                "Too many wrong tries. Wait {} minutes and try again, or use Forgot password.",
                LOCK_MINUTES
            )
        })
    }

    /// Take back one wrong try counted for an email (it proved right).
    fn unfail(&mut self, email: &str) {
        let key = norm_email(email);
        if let Some(e) = self.fails.get_mut(&key) {
            e.0 = e.0.saturating_sub(1);
            if e.0 == 0 {
                self.fails.remove(&key);
            }
        }
    }

    fn failed(&mut self, email: &str) {
        let now = now_ms();
        if self.fails.len() >= MAX_FAIL_ENTRIES {
            self.prune_fails(now);
        }
        let e = self.fails.entry(norm_email(email)).or_insert((0, now));
        if now - e.1 >= LOCK_MINUTES * 60_000 {
            e.0 = 0;
        }
        e.0 += 1;
        e.1 = now;
    }

    /// Forget wrong tries that no longer count (older than LOCK_MINUTES).
    /// When that isn't enough (someone typing many different emails), drop
    /// the oldest emails that aren't locked; locked ones stay until they expire.
    fn prune_fails(&mut self, now: i64) {
        self.fails
            .retain(|_, (_, last)| now - *last < LOCK_MINUTES * 60_000);
        if self.fails.len() >= MAX_FAIL_ENTRIES {
            let mut open: Vec<(i64, String)> = self
                .fails
                .iter()
                .filter(|(_, (n, _))| *n < MAX_TRIES)
                // made-up emails go first: tries at a real account's
                // password stay counted however many others come
                .filter(|(e, _)| self.saved.account_member(e).is_none())
                .map(|(e, (_, last))| (*last, e.clone()))
                .collect();
            open.sort();
            let extra = self.fails.len() + 1 - MAX_FAIL_ENTRIES / 2;
            for (_, e) in open.into_iter().take(extra) {
                self.fails.remove(&e);
            }
        }
    }
}

/// A turn at working out a password hash (100 000 rounds). Anyone on the
/// internet can ask for one with a made-up email, so only a few run at
/// once per workspace; more are turned away instead of taking every core
/// and holding up syncing for everyone.
struct HashSlot<'a>(&'a AtomicUsize);

impl<'a> HashSlot<'a> {
    fn take(running: &'a AtomicUsize) -> Result<HashSlot<'a>, String> {
        let most = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4)
            .max(2);
        if running.fetch_add(1, Ordering::SeqCst) >= most {
            running.fetch_sub(1, Ordering::SeqCst);
            return Err("The server is busy. Try again in a moment.".into());
        }
        Ok(HashSlot(running))
    }
}

impl Drop for HashSlot<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// A link code waiting to be typed or scanned on a phone.
#[derive(Clone, Debug)]
struct LinkRec {
    member: u64,
    /// the computer that showed it: it must still be signed in as `member`
    device: String,
    made: i64,
}

/// The key wrong reset codes for `email` are counted under in `fails`.
fn reset_tries(email: &str) -> String {
    format!("reset code {}", norm_email(email))
}

/// What a hello asked for: how the app signs in, as wb_net reads it from
/// the message (`SignIn::try_from`).
type Hello = SignIn;

fn given(s: &Option<String>) -> Option<&str> {
    s.as_deref().filter(|v| !v.trim().is_empty())
}

/// What a request from an app turned into.
enum Reply {
    To(Msg),
    Denied(String),
}

/// Someone's reading state is written this long after it first changed
/// (mine.json), not every second while people read: a crash loses at most
/// this much of it, and their apps keep theirs and send it again.
const MINE_WAIT: Duration = Duration::from_secs(10);

/// The team's copy is written once its changes stop for this long...
const SAVE_QUIET: Duration = Duration::from_secs(3);
/// ...or this long after the first change not written, while they go on.
/// Each write is the whole copy (megabytes, flushed to disk), and what a
/// crash loses comes back from the apps' own copies, so not more often.
const SAVE_AT_MOST: Duration = Duration::from_secs(60);

/// What an app hears when changes in its copy were turned down: a space
/// shared with its person at a level that doesn't allow them (spaces.rs).
const PUT_BACK: &str =
    "Some changes were put back because that space is shared with you at a level that doesn't allow them.";
/// How long after telling that a connection isn't told again.
const PUT_BACK_QUIET_SECS: u64 = 10;

/// A message made for one revision and what it left out (`left_out`).
type Made = Arc<std::sync::OnceLock<(String, Vec<u64>)>>;

/// The team's copy of one revision written out, for each set of hidden
/// items (`Hub::snapshot`): everyone who sees the same gets the same text,
/// written once. Emptied whenever the copy changes.
#[derive(Default)]
struct Snapshots {
    rev: u64,
    made: std::collections::HashMap<Vec<u64>, Arc<std::sync::OnceLock<Snapshot>>>,
}

/// What people may see of one team's copy (`copy_for`), for each set of
/// hidden items (`Hub::view_for`): everyone who sees the same reads the
/// same, copied once. Emptied when the team's copy is another one (every
/// change makes another: see `Inner::canon`).
#[derive(Default)]
struct Views {
    /// the team's copy these are of (held weakly: its address isn't reused
    /// while this lasts, so the same address is the same copy)
    of: std::sync::Weak<Value>,
    made: std::collections::HashMap<Vec<u64>, Arc<std::sync::OnceLock<Arc<Value>>>>,
}

/// At most this many views of a revision are kept.
const VIEWS_KEPT: usize = 8;

/// A copy written out (`Snapshots`) and what it leaves out (`left_out`).
type Snapshot = (Arc<serde_json::value::RawValue>, Arc<Vec<u64>>);

/// A new team copy for every connection; each one sends what its person may see.
struct Canon {
    /// shared with the hub's state, not copied: the next change copies it
    /// only if a connection still holds this revision (`Arc::make_mut`)
    data: Arc<Value>,
    rev: u64,
    /// the whole copy as an update message, for people nothing is hidden
    /// from; made the first time one needs it (apps that take changes only
    /// never do)
    json: std::sync::OnceLock<String>,
    /// what changed since the last revision (None: send the whole copy)
    delta: Option<Value>,
    /// owners and admins when it was made (they see every shared space)
    managers: Vec<u64>,
    /// the messages already made for people something is hidden from, by
    /// (a change?, what is hidden, what comes back whole): people who see
    /// the same get the same message, made once
    made: Mutex<std::collections::HashMap<(bool, Vec<u64>, Vec<u64>), Made>>,
    /// what is left out for each set of hidden items (`left_out`), worked
    /// out once for everyone who sees the same
    gone: Mutex<std::collections::HashMap<Vec<u64>, Arc<std::sync::OnceLock<Vec<u64>>>>>,
    /// what is hidden from each member (`wb_sync::hidden_from`), worked out
    /// once for all their connections
    hidden: Mutex<std::collections::HashMap<u64, Arc<std::sync::OnceLock<Vec<u64>>>>>,
}

impl Canon {
    fn new(data: Arc<Value>, rev: u64, delta: Option<Value>, managers: Vec<u64>) -> Canon {
        Canon {
            json: std::sync::OnceLock::new(),
            data,
            rev,
            delta,
            managers,
            made: Mutex::new(std::collections::HashMap::new()),
            gone: Mutex::new(std::collections::HashMap::new()),
            hidden: Mutex::new(std::collections::HashMap::new()),
        }
    }

    /// What is hidden from `member` in this revision, made once.
    fn hidden_from(&self, member: u64) -> Vec<u64> {
        let cell = self.hidden.locked().entry(member).or_default().clone();
        cell.get_or_init(|| {
            wb_sync::hidden_from(&self.data, member, self.managers.contains(&member))
        })
        .clone()
    }

    /// The message for `key`, made with `make` by the first connection
    /// that needs it. Others that need the same wait for it rather than
    /// make it again; different ones are made side by side.
    fn made(
        &self,
        key: (bool, Vec<u64>, Vec<u64>),
        make: impl FnOnce() -> (String, Vec<u64>),
    ) -> (String, Vec<u64>) {
        let cell = self.made.locked().entry(key).or_default().clone();
        cell.get_or_init(make).clone()
    }

    /// What is left out for `hidden` (`left_out`), made once.
    fn left_out(&self, hidden: &[u64]) -> Vec<u64> {
        if hidden.is_empty() {
            return vec![];
        }
        let cell = self
            .gone
            .locked()
            .entry(hidden.to_vec())
            .or_default()
            .clone();
        cell.get_or_init(|| left_out(&self.data, hidden)).clone()
    }

    /// The whole copy `member` gets, and what is left out of it (`left_out`).
    fn update_for(&self, member: u64) -> (String, Vec<u64>) {
        // (copy_for, made once for each set of hidden items)
        let hidden = self.hidden_from(member);
        if hidden.is_empty() {
            return (self.whole_json().to_string(), vec![]);
        }
        self.made((false, hidden.clone(), vec![]), || {
            let mut data = (*self.data).clone();
            wb_sync::hide(&mut data, &hidden);
            let gone = self.left_out(&hidden);
            (update_json(&data, self.rev, &hidden), gone)
        })
    }

    /// The whole copy as an update message (`json`).
    fn whole_json(&self) -> &str {
        self.json
            .get_or_init(|| update_json(&*self.data, self.rev, &[]))
    }

    /// What changed for `member`, whose last copy left out `was_hidden`
    /// (`left_out`): the change without what they may not see, and whole
    /// (with everything inside) the items they may see now, top-level or
    /// not: a folder moved out of a space closed to them comes with its
    /// lists, which didn't change and so aren't in the change. None when
    /// this revision goes whole.
    fn delta_for(&self, member: u64, was_hidden: &[u64]) -> Option<(String, Vec<u64>)> {
        let delta = self.delta.as_ref()?;
        let hidden = self.hidden_from(member);
        let gone = self.left_out(&hidden);
        let still: std::collections::HashSet<u64> = gone.iter().copied().collect();
        let back: Vec<u64> = was_hidden
            .iter()
            .filter(|i| !still.contains(i))
            .copied()
            .collect();
        Some(self.made((true, hidden.clone(), back.clone()), || {
            let mut d = delta.clone();
            wb_sync::hide(&mut d, &hidden);
            wb_sync::include_whole(&mut d, &self.data, &back);
            (
                Msg::Delta {
                    data: d,
                    rev: self.rev,
                    base: self.rev - 1,
                    hidden,
                }
                .to_json(),
                gone,
            )
        }))
    }
}

/// `Msg::Update` for `data`, written from a borrowed copy: the same message
/// without copying the whole workspace first.
/// (`data` may also be a copy written out already, `Hub::snapshot`.)
fn update_json<T: Serialize + ?Sized>(data: &T, rev: u64, hidden: &[u64]) -> String {
    #[derive(Serialize)]
    #[serde(tag = "type", rename = "update")]
    struct Update<'a, T: ?Sized> {
        data: &'a T,
        rev: u64,
        #[serde(skip_serializing_if = "<[u64]>::is_empty")]
        hidden: &'a [u64],
    }
    serde_json::to_string(&Update { data, rev, hidden }).unwrap_or_default()
}

/// `Msg::Welcome`, with the copy written out already (`Hub::snapshot`).
#[allow(clippy::too_many_arguments)]
fn welcome_json(
    tag: u16,
    snapshot: Option<&serde_json::value::RawValue>,
    rev: u64,
    member: u64,
    role: Role,
    token: Option<String>,
    email: Option<String>,
    hidden: &[u64],
    epoch: u64,
    caught_up: Option<(u64, &Value)>,
) -> String {
    #[derive(Serialize)]
    #[serde(tag = "type", rename = "welcome")]
    struct Welcome<'a> {
        tag: u16,
        snapshot: Option<&'a serde_json::value::RawValue>,
        rev: u64,
        member: u64,
        role: Role,
        #[serde(skip_serializing_if = "Option::is_none")]
        token: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        email: Option<String>,
        #[serde(skip_serializing_if = "<[u64]>::is_empty")]
        hidden: &'a [u64],
        deltas: bool,
        epoch: u64,
        #[serde(skip_serializing_if = "Option::is_none")]
        since: Option<u64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        part: Option<&'a Value>,
    }
    serde_json::to_string(&Welcome {
        tag,
        snapshot,
        rev,
        member,
        role,
        token,
        email,
        hidden,
        deltas: true,
        epoch,
        since: caught_up.map(|(r, _)| r),
        part: caught_up.map(|(_, p)| p),
    })
    .unwrap_or_default()
}

struct Hub {
    home: PathBuf,
    /// the apps' crash reports (crash.rs); held while their files change
    crashes: Mutex<crash::Crashes>,
    /// The server folder; the same as `home` for the first workspace. Setup
    /// files (mail.json, apns.json, livekit.json) missing from `home` come from here.
    root: PathBuf,
    /// None for the server's first workspace, else its id: it lives in
    /// root/workspaces/<id> and apps reach it at /w/<id> (see registry.rs).
    id: Option<String>,
    /// Serialize disk snapshots with the email-invite commit (lock before inner).
    persistence: Mutex<()>,
    inner: Mutex<Inner>,
    /// the updates made in turn (see `Order`)
    order: Mutex<Order>,
    updates: broadcast::Sender<Arc<Canon>>,
    /// device ids whose access was just removed
    kicks: broadcast::Sender<Arc<Vec<String>>>,
    /// the notifications a merge called for, to the watch connections
    /// (each picks out its member's; ws.rs)
    notes: broadcast::Sender<Arc<Vec<push::Note>>>,
    /// roles or invites changed: each connection re-sends access info,
    /// except the connection whose request made the change (its answer
    /// already says it); `EVERYONE` when no connection's request did
    access: broadcast::Sender<u64>,
    stop: watch::Receiver<bool>,
    connections: AtomicUsize,
    /// password hashes being worked out (see HashSlot)
    hashing: AtomicUsize,
    /// the largest file /files takes
    max_file: u64,
    claim_wait: Duration,
    /// sends iPhone and Mac notifications; None when push isn't set up
    pusher: Option<Arc<dyn push::Sender>>,
    /// sends outgoing webhooks and slash commands (hooks.rs)
    poster: Arc<dyn hooks::Poster>,
    /// the server's GitHub App; None when it isn't set up (github.rs)
    github: Option<Arc<github::GithubSetup>>,
    /// Connect GitHub sign-ins under way: state -> (member, when)
    github_states: Mutex<std::collections::HashMap<String, (u64, std::time::Instant)>>,
    /// asks the AI for the apps' AI tools; None while the workspace has no
    /// key (its owner sets one in Settings > AI)
    ai: Mutex<Option<ai::AiSetup>>,
    /// what answers in place of Anthropic's API (tests); None: the API
    ai_service: Option<ai::AiSetup>,
    /// the model while the AI is on, None while it is off: each connection
    /// tells its app when it changes
    ai_on: watch::Sender<Option<String>>,
    /// how much each person asks the AI (ai.rs)
    ai_allowance: Arc<ai::Allowance>,
    /// device id -> its open connections (connected devices get no pushes)
    online: Mutex<std::collections::HashMap<String, usize>>,
    /// device id -> its open watch connections (no pushes either, but not
    /// counted online)
    watching: Mutex<std::collections::HashMap<String, usize>>,
    /// member id -> their open connections in this workspace
    members_online: Mutex<BTreeMap<u64, usize>>,
    /// who has the app open in any workspace of this server, shared by
    /// every hub: each connection tells its app when this workspace's
    /// green dots change (`Hub::online_members`)
    everyone: Arc<Everyone>,
    /// someone typing in a conversation: each connection passes it on to
    /// its app when that member can see the conversation (ws.rs)
    typing: broadcast::Sender<Typing>,
    /// someone's pointer on a page people look at together (`Msg::Here`):
    /// each connection passes it on when that member can see the page
    here: broadcast::Sender<ws::Here>,
    /// who is in which huddle, as their apps say (`Msg::CallIn`): each
    /// connection tells its app the huddles it can see when this changes
    in_calls: ws::InCalls,
    /// a member's own reading state changed (mine.rs): their connections
    /// send it to their apps
    mines: broadcast::Sender<(u64, Arc<Value>, Option<Arc<Value>>)>,
    /// true once the workspace is deleted (registry.rs): its connections
    /// end, telling their apps, and nothing more is written to its folder
    closed: watch::Sender<bool>,
    /// this run of the server (`Welcome::epoch`): revisions are numbered
    /// again from what was saved after a restart, so an app's copy from an
    /// earlier run can't be caught up from its revision
    epoch: u64,
    /// device id -> the copies its connection sent last (newest connection
    /// of each device), for catching it up when it reconnects
    seen: Mutex<std::collections::HashMap<String, Arc<Mutex<Seen>>>>,
    /// when this run goes on from an earlier one's copy (`store::Resume`):
    /// what that copy left out for each person, for their apps that had it
    /// (no connection of this run sent it to them)
    resumed: Option<Resumed>,
    /// the team's copy written out for welcomes and whole updates
    /// (`Hub::snapshot`)
    snapshots: Mutex<Snapshots>,
    /// what people may see of the team's copy, for the MCP tools and the
    /// AI (`Hub::view_for`)
    views: Mutex<Views>,
    /// member id -> reading state changed and not yet pushed to their
    /// iPhones (notify.rs, read_push_tick)
    read_pending: Mutex<BTreeMap<u64, notify::ReadPending>>,
    /// notifications waiting to go to APNs, each device's in order, and
    /// whether a job is sending them (notify.rs, send_pushes)
    pushes_waiting: Mutex<notify::PushesWaiting>,
    /// how long that waits for a quiet moment (Options::read_push_quiet)
    read_quiet: Duration,
    /// MCP key id -> (the minute, calls in it) (mcp.rs)
    mcp_calls: Mutex<std::collections::HashMap<u64, (i64, u32)>>,
    /// channel id -> its huddle being recorded for meeting notes (notes.rs)
    recordings: Mutex<std::collections::HashMap<u64, Arc<notes::Recording>>>,
    /// how long a recording goes on with nobody else in the call
    record_alone: Duration,
}

/// The copy this run of the server started from, as an earlier run of the
/// same number sent it (`Hub::resumed`).
struct Resumed {
    rev: u64,
    /// member -> what their copies of it left out (`left_out`)
    left_out: std::collections::HashMap<u64, Arc<Vec<u64>>>,
    /// device -> the member it was signed in as then: a device signed in
    /// as someone else since had another person's copy
    devices: std::collections::HashMap<String, u64>,
}

impl Resumed {
    /// What `canon`, the copy of `rev`, left out for each member that
    /// `devices` (device -> member) were signed in as, with `managers` the
    /// owners and admins then.
    fn of(
        canon: &Value,
        rev: u64,
        devices: std::collections::HashMap<String, u64>,
        managers: &[u64],
    ) -> Resumed {
        let members: std::collections::BTreeSet<u64> = devices.values().copied().collect();
        // (worked out once for everyone who sees the same)
        let mut made: std::collections::HashMap<Vec<u64>, Arc<Vec<u64>>> = Default::default();
        let left_out = members
            .iter()
            .map(|m| {
                let hidden = wb_sync::hidden_from(canon, *m, managers.contains(m));
                let gone = made
                    .entry(hidden)
                    .or_insert_with_key(|h| Arc::new(left_out(canon, h)))
                    .clone();
                (*m, gone)
            })
            .collect();
        Resumed {
            rev,
            left_out,
            devices,
        }
    }
}

/// A number for a run of the server (`Hub::epoch`): random, and under
/// 2^53 so every app reads it exactly (the iPhone's JSON numbers).
fn new_epoch() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
    );
    (h.finish() & ((1 << 53) - 1)).max(1)
}

impl Hub {
    /// A workspace's hub, its copy and state read from `home`.
    fn open(
        home: PathBuf,
        root: PathBuf,
        id: Option<String>,
        options: &Options,
        pusher: Option<Arc<dyn push::Sender>>,
        stop: watch::Receiver<bool>,
        everyone: Arc<Everyone>,
    ) -> std::io::Result<Hub> {
        std::fs::create_dir_all(&home)?;
        notes::clear_leftovers(&home);
        // (one that can't be read keeps the workspace shut, with a copy kept)
        let canon_path = home.join(WORKSPACE_FILE);
        let (text, canon) = read_workspace(&home).map_err(|e| keep_unreadable(&canon_path, e))?;
        let mut saved = load_saved(&home)?;
        // reading state read from an older server's server.json (or merged
        // from both files) goes to mine.json, and out of server.json, now
        let moved = !saved.mine.is_empty();
        // GitHub subscriptions made before the current defaults get them
        let upgraded = saved.github.upgrade();
        // what people who no longer manage it set up as admins goes
        let upgraded = saved.drop_unmanaged_setups() || upgraded;
        let rev = saved.rev;
        // the copy on disk is the one an earlier run sent as `rev`: this run
        // goes on with its number, so apps that had it catch up from there
        let resume = read_resume(&home, text.as_deref(), rev);
        let epoch = resume.as_ref().map_or_else(new_epoch, |r| r.epoch);
        let canon = canon.map(Arc::new);
        let resumed = match (&resume, &canon) {
            (Some(r), Some(c)) => {
                let devices = saved
                    .devices
                    .iter()
                    .map(|(d, rec)| (d.clone(), rec.member))
                    .collect();
                Some(Resumed::of(c, rev, devices, &r.managers))
            }
            _ => None,
        };
        // and from now on the copy on disk is this run's `rev`
        if let Some(t) = &text {
            let managers = match resume {
                Some(r) => r.managers,
                None => managers_of(&saved),
            };
            write_resume(
                &home,
                &Resume {
                    epoch,
                    rev,
                    sha256: hash_token(t),
                    managers,
                },
            );
        }
        let resume_on_disk = text.is_some();
        drop(text);
        let ai = ai::read_key(&home).map(|key| match &options.ai {
            Some(s) => s.clone(),
            None => ai::AiSetup::anthropic(key),
        });
        Ok(Hub {
            home,
            crashes: Mutex::new(Default::default()),
            root,
            id,
            persistence: Mutex::new(()),
            inner: Mutex::new(Inner {
                // (the first revision's update can then come from what
                // merges touch, see next_revision)
                merged: canon.as_ref().map(|c| MergedSince {
                    sent: Arc::downgrade(c),
                    now: Arc::downgrade(c),
                    touched: Default::default(),
                }),
                canon: canon.clone(),
                saved,
                dirty: moved || upgraded,
                mine_due: moved.then(std::time::Instant::now),
                canon_due: None,
                resets: Default::default(),
                mailed: Default::default(),
                fails: Default::default(),
                links: Default::default(),
                link_fails: (0, 0),
                backed_up: None,
                graves_pruned: 0,
                resume_on_disk,
            }),
            // what the apps have of the copy now, so the first change after
            // starting goes out as a change too, not as the whole copy
            order: Mutex::new(Order {
                summary: canon.as_deref().map(wb_sync::Summary::of),
                last: canon.as_ref().map(Arc::downgrade).unwrap_or_default(),
                catchup: Catchup {
                    from: Some(rev),
                    ..Default::default()
                },
            }),
            epoch,
            resumed,
            seen: Mutex::new(Default::default()),
            snapshots: Mutex::new(Default::default()),
            views: Mutex::new(Default::default()),
            updates: broadcast::channel(64).0,
            kicks: broadcast::channel(16).0,
            notes: broadcast::channel(64).0,
            access: broadcast::channel(16).0,
            stop,
            connections: AtomicUsize::new(0),
            hashing: AtomicUsize::new(0),
            max_file: options.max_file,
            claim_wait: options.claim_wait,
            pusher,
            poster: options
                .poster
                .clone()
                .unwrap_or_else(|| Arc::new(hooks::Curl)),
            github: options.github.clone(),
            github_states: Mutex::new(Default::default()),
            ai: Mutex::new(ai.clone()),
            ai_service: options.ai.clone(),
            ai_on: watch::channel(ai.as_ref().map(|a| a.model.clone())).0,
            ai_allowance: Default::default(),
            online: Mutex::new(Default::default()),
            watching: Mutex::new(Default::default()),
            members_online: Mutex::new(Default::default()),
            everyone,
            typing: broadcast::channel(64).0,
            here: broadcast::channel(256).0,
            in_calls: Default::default(),
            mines: broadcast::channel(64).0,
            closed: watch::channel(false).0,
            read_pending: Mutex::new(Default::default()),
            pushes_waiting: Mutex::new(Default::default()),
            read_quiet: options.read_push_quiet,
            mcp_calls: Mutex::new(Default::default()),
            recordings: Mutex::new(Default::default()),
            record_alone: options.record_alone,
        })
    }

    /// The workspace's state, locked (see `Locked`). A merge on a big
    /// workspace holds it for a while; a connection's task waiting for it
    /// then hands its worker thread's other connections to another thread
    /// (`block_in_place`) instead of stalling them all.
    fn state(&self) -> std::sync::MutexGuard<'_, Inner> {
        match self.inner.try_lock() {
            Ok(g) => g,
            Err(std::sync::TryLockError::Poisoned(p)) => p.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) if on_async_worker() => {
                tokio::task::block_in_place(|| self.inner.locked())
            }
            Err(std::sync::TryLockError::WouldBlock) => self.inner.locked(),
        }
    }

    /// Where apps reach this workspace below the server's address: "" for
    /// the first workspace, "/w/<id>" for the others.
    fn prefix(&self) -> String {
        self.id
            .as_ref()
            .map(|id| format!("/w/{}", id))
            .unwrap_or_default()
    }

    /// The folder a setup file is read from: this workspace's folder when it
    /// has its own, else the server folder.
    fn setup_home(&self, file: &str) -> &Path {
        if self.home.join(file).exists() {
            &self.home
        } else {
            &self.root
        }
    }

    /// The huddle room of a channel or DM in this workspace (channel ids
    /// repeat between workspaces that share a LiveKit server).
    fn room(&self, channel: u64) -> String {
        match &self.id {
            Some(id) => format!("wb-{}-{}", id, channel),
            None => room_name(channel),
        }
    }

    /// The workspace's name, as its copy says.
    fn name(&self) -> String {
        let g = self.state();
        g.canon
            .as_deref()
            .and_then(|c| c.get("workspace"))
            .and_then(|w| w.as_str())
            .unwrap_or("")
            .to_string()
    }

    /// Write everything not on disk yet, now (stopping, a workspace made or
    /// deleted).
    fn flush(&self) {
        self.save(true);
    }

    /// Once a second: write what changed, the team's copy once its changes
    /// settle (see `save`).
    fn save_tick(&self) {
        self.save(false);
    }

    /// Write what changed, each file on its own: server.json when people,
    /// devices or settings changed (`dirty`), at once; mine.json when only
    /// someone's reading state did, MINE_WAIT after it first did
    /// (`mine_due`); the team's copy once its
    /// changes settle. Those come several a second while people work and
    /// each write is the whole copy, so it waits until they stop for
    /// SAVE_QUIET (or SAVE_AT_MOST after the first one), unless `now`; the
    /// very first copy goes at once. server.json goes with it, for its
    /// revision number. Apps keep their own copy, so changes a crash loses
    /// meanwhile come back with their next push. The files are made after
    /// the lock is let go.
    fn save(&self, now: bool) {
        let _persistence = self.persistence.locked();
        if *self.closed.borrow() {
            return;
        }
        let first_copy = !self.home.join(WORKSPACE_FILE).exists();
        let (canon, saved, mine) = {
            let mut g = self.state();
            let settled = g.canon_due.is_some_and(|(first, last)| {
                now || first_copy || last.elapsed() >= SAVE_QUIET || first.elapsed() >= SAVE_AT_MOST
            });
            let canon_too = settled || (g.dirty && first_copy);
            let mine_too = g
                .mine_due
                .is_some_and(|due| now || std::time::Instant::now() >= due);
            if !g.dirty && !canon_too && !mine_too {
                return;
            }
            // (written out after the lock is let go: it keeps a year of
            // deleted messages' marks)
            let saved = (g.dirty || canon_too).then(|| g.saved.clone());
            let mine = mine_too.then(|| g.saved.mine.clone());
            g.dirty = false;
            if mine_too {
                g.mine_due = None;
            }
            let canon = if canon_too {
                g.canon_due
                    .take()
                    .map(|due| (g.canon.clone(), due, g.saved.rev, managers_of(&g.saved)))
            } else {
                None
            };
            (canon, saved, mine)
        };
        let write = |file: &str, bytes: &str| {
            write_atomic(&self.home.join(file), bytes)
                .map_err(|e| eprintln!("couldn't save {}: {}", file, e))
                .is_ok()
        };
        // which run and revision the copy on disk is, written once both
        // files are (and taken away before the copy is replaced)
        let mut resume = None;
        if let Some((Some(c), due, rev, managers)) = canon {
            {
                let mut g = self.state();
                if g.resume_on_disk {
                    remove_resume(&self.home);
                    g.resume_on_disk = false;
                }
            }
            let text = serde_json::to_string(&*c).unwrap_or_default();
            drop(c);
            if write(WORKSPACE_FILE, &text) {
                resume = Some(Resume {
                    epoch: self.epoch,
                    rev,
                    sha256: hash_token(&text),
                    managers,
                });
            } else {
                // tried again on the next tick
                let mut g = self.state();
                let first = g.canon_due.map_or(due.0, |(f, _)| f.min(due.0));
                g.canon_due = Some((first, std::time::Instant::now() - SAVE_QUIET));
            }
        }
        if let Some(saved) = saved {
            if !write(
                STATE_FILE,
                &serde_json::to_string(&saved).unwrap_or_default(),
            ) {
                self.state().dirty = true;
                resume = None;
            }
        }
        if let Some(r) = resume {
            // only while no later revision went out since the copy was
            // taken (that one took resume.json away, or found it gone):
            // the lock keeps the next one from going out meanwhile
            let mut g = self.state();
            if g.saved.rev == r.rev && !*self.closed.borrow() {
                write_resume(&self.home, &r);
                g.resume_on_disk = true;
            }
        }
        if let Some(mine) = mine {
            if !write(MINE_FILE, &mine_file_json(&mine)) {
                // tried again on the next tick
                self.state()
                    .mine_due
                    .get_or_insert_with(std::time::Instant::now);
            }
        }
    }

    fn backup_now(&self) {
        if *self.closed.borrow() {
            return;
        }
        let now = chrono::Local::now().naive_local();
        let hour = now.format("%Y%m%d-%H").to_string();
        let (canon, rev) = {
            let g = self.state();
            // nothing changed since the last one this hour: nothing to write
            if g.backed_up.as_ref() == Some(&(g.saved.rev, hour.clone())) {
                return;
            }
            (g.canon.clone(), g.saved.rev)
        };
        // this hour's and day's are there: nothing to write until the next hour
        if canon.is_some() && backed_up_at(&self.home, now) {
            self.state().backed_up = Some((rev, hour));
            return;
        }
        let Some(c) = canon.map(|c| serde_json::to_string(&*c).unwrap_or_default()) else {
            return;
        };
        match backup(&self.home, &c, now) {
            Ok(_) => self.state().backed_up = Some((rev, hour)),
            Err(e) => eprintln!("couldn't make a backup: {}", e),
        }
    }

    /// Daily: delete chat files nothing names anymore (see collect_garbage),
    /// and forget wrong sign-in tries that no longer count.
    fn clean_up(&self) {
        let canon = {
            let mut g = self.state();
            g.prune_fails(now_ms());
            g.canon.clone()
        }
        .map(|c| serde_json::to_string(&*c).unwrap_or_default());
        let gone = collect_garbage(&self.home, canon.as_deref(), std::time::SystemTime::now());
        if !gone.is_empty() {
            eprintln!("deleted {} file(s) no message names anymore", gone.len());
        }
        self.tidy_crashes();
    }

    /// What the copy of revision `rev` the last connection of `device` sent
    /// (as `member`) left out, when it sent one of late (`Seen`).
    fn seen_at(&self, device: &str, member: u64, rev: u64) -> Option<Arc<Vec<u64>>> {
        let Some(s) = self.seen.locked().get(device).cloned() else {
            // not connected in this run: the copy this run started from, as
            // the earlier run sent it, when it had that
            let r = self.resumed.as_ref().filter(|r| r.rev == rev)?;
            if r.devices.get(device) != Some(&member) {
                return None;
            }
            return r.left_out.get(&member).cloned();
        };
        let s = s.locked();
        if s.member != member {
            return None;
        }
        s.sent
            .iter()
            .rev()
            .find(|(r, _)| *r == rev)
            .map(|(_, h)| h.clone())
    }

    /// A new connection of `device`: what it sends is kept from now on
    /// (in place of its earlier connection's).
    fn seen_for(&self, device: &str, member: u64) -> Arc<Mutex<Seen>> {
        let s = Arc::new(Mutex::new(Seen {
            member,
            ..Default::default()
        }));
        let mut all = self.seen.locked();
        all.insert(device.to_string(), s.clone());
        // devices whose access was removed don't stay in it for good
        if all.len() > 64 {
            drop(all);
            let devices: std::collections::HashSet<String> =
                self.state().saved.devices.keys().cloned().collect();
            self.seen.locked().retain(|d, _| devices.contains(d));
        }
        s
    }

    /// `canon` (the team's copy of revision `rev`) without `hidden`, written
    /// out, and what it leaves out (`left_out`): made once for everyone who
    /// sees the same, until the copy changes. After a restart every app
    /// comes back at once for the whole copy; it is written once for each
    /// set of hidden items instead of once each.
    fn snapshot(&self, canon: &Value, rev: u64, hidden: &[u64]) -> Snapshot {
        let make = || -> Snapshot {
            let raw = |v: &Value| {
                serde_json::value::to_raw_value(v)
                    .map(Arc::from)
                    .unwrap_or_else(|_| Arc::from(serde_json::value::to_raw_value(&()).unwrap()))
            };
            if hidden.is_empty() {
                return (raw(canon), Arc::new(vec![]));
            }
            let mut copy = canon.clone();
            wb_sync::hide(&mut copy, hidden);
            (raw(&copy), Arc::new(left_out(canon, hidden)))
        };
        let cell = {
            let mut s = self.snapshots.locked();
            if rev > s.rev {
                s.rev = rev;
                s.made.clear();
            }
            // (an older revision than the newest asked for: not kept)
            (rev == s.rev).then(|| s.made.entry(hidden.to_vec()).or_default().clone())
        };
        match cell {
            Some(cell) => cell.get_or_init(make).clone(),
            None => make(),
        }
    }

    /// What `member` may see of the team's copy (`copy_for`), and whether
    /// they are an owner or admin: the team's copy itself when nothing is
    /// hidden from them, else a copy without it made once for everyone who
    /// sees the same, until the copy changes. The MCP tools and the AI
    /// read it for each request. None while there is no copy.
    pub(crate) fn view_for(&self, member: u64) -> Option<(Arc<Value>, bool)> {
        let (canon, manages) = {
            let g = self.state();
            (g.canon.clone()?, g.saved.role_of(member).manages())
        };
        let hidden = wb_sync::hidden_from(&canon, member, manages);
        if hidden.is_empty() {
            return Some((canon, manages));
        }
        let make = || {
            let mut copy = (*canon).clone();
            wb_sync::hide(&mut copy, &hidden);
            Arc::new(copy)
        };
        let cell = {
            let mut v = self.views.locked();
            if v.of.as_ptr() != Arc::as_ptr(&canon) {
                v.of = Arc::downgrade(&canon);
                v.made.clear();
            }
            if v.made.len() >= VIEWS_KEPT && !v.made.contains_key(&hidden) {
                v.made.clear();
            }
            v.made.entry(hidden.clone()).or_default().clone()
        };
        // (made out of the views' lock: others asking for the same wait for
        // it, others asking for other views don't)
        Some((cell.get_or_init(make).clone(), manages))
    }

    /// Tell every connection the team's copy changed: apps that take deltas
    /// get what changed since the last revision, unless `whole` (a restore,
    /// after which apps send their whole copy back).
    fn broadcast_canon(&self, g: &mut Inner, whole: bool) {
        let new = self.next_revision(g, whole);
        self.order().send(new, &self.updates);
    }

    /// The team's copy changed: its next revision, whose update is made by
    /// `Order::send` (with `order` taken before `g` is let go).
    fn next_revision(&self, g: &mut Inner, whole: bool) -> NewRevision {
        // resume.json says the copy on disk is the last revision: gone
        // before anyone gets this one, so a run that ends before saving it
        // starts a new run (once each time the copy is saved, not for every
        // revision)
        if g.resume_on_disk {
            remove_resume(&self.home);
            g.resume_on_disk = false;
        }
        g.saved.rev += 1;
        // the copies written out are of the last revision
        *self.snapshots.locked() = Snapshots::default();
        let now = std::time::Instant::now();
        let first = g.canon_due.map_or(now, |(first, _)| first);
        g.canon_due = Some((first, now));
        // what merges changed since the last revision, if that's all that
        // changed; this revision starts the next count
        let merged = g.merged.take().and_then(|m| {
            let now = g.canon.as_ref()?;
            (m.now.as_ptr() == Arc::as_ptr(now)).then_some((m.sent, m.touched))
        });
        g.merged = g.canon.as_ref().map(|c| MergedSince {
            sent: Arc::downgrade(c),
            now: Arc::downgrade(c),
            touched: Default::default(),
        });
        NewRevision {
            merged,
            rev: g.saved.rev,
            data: g.canon.clone(),
            whole,
            managers: managers_of(&g.saved),
        }
    }

    /// The updates made in turn, locked (see `Order`; like `state`, a
    /// connection's task waiting for it lets the others on its thread go on).
    fn order(&self) -> std::sync::MutexGuard<'_, Order> {
        match self.order.try_lock() {
            Ok(o) => o,
            Err(std::sync::TryLockError::Poisoned(p)) => p.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) if on_async_worker() => {
                tokio::task::block_in_place(|| self.order.locked())
            }
            Err(std::sync::TryLockError::WouldBlock) => self.order.locked(),
        }
    }
}

/// The owners and admins.
fn managers_of(saved: &Saved) -> Vec<u64> {
    saved
        .roles
        .iter()
        .filter(|(_, r)| r.manages())
        .map(|(m, _)| *m)
        .collect()
}

/// Settings that tests change; `Options::default()` is what the real server uses.
#[derive(Clone, Debug)]
pub struct Options {
    /// The largest picture or video an app may upload.
    pub max_file: u64,
    /// How long a claim on an empty server holds without its workspace.
    pub claim_wait: Duration,
    /// What sends iPhone and Mac notifications. None: APNs as apns.json or WB_APNS_*
    /// say (or nothing when they don't).
    pub push: Option<Arc<dyn push::Sender>>,
    /// What sends outgoing webhooks and slash commands. None: curl.
    pub poster: Option<Arc<dyn hooks::Poster>>,
    /// The server's GitHub App and what asks GitHub for it. None: as
    /// github.json in the server folder says (or no GitHub without one).
    pub github: Option<Arc<github::GithubSetup>>,
    /// What answers the apps' AI requests in a workspace whose owner set an
    /// AI key, in place of Anthropic's API (tests). None: Anthropic's API
    /// with that key. Either way a workspace without a key has no AI.
    pub ai: Option<ai::AiSetup>,
    /// How long someone's reading state stays the same before their iPhones
    /// that aren't connected are told of it (a quiet push).
    pub read_push_quiet: Duration,
    /// How long a huddle recording goes on with nobody else in the call.
    pub record_alone: Duration,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            max_file: MAX_FILE,
            claim_wait: Duration::from_secs(CLAIM_WAIT_SECS),
            push: None,
            poster: None,
            github: None,
            ai: None,
            read_push_quiet: notify::READ_PUSH_QUIET,
            record_alone: Duration::from_secs(notes::ALONE_SECS),
        }
    }
}

/// APNs from the server folder's setup; None (said once) when it isn't set up.
fn apns_sender(home: &Path) -> Option<Arc<dyn push::Sender>> {
    match push::load_apns(home).and_then(push::Apns::new) {
        Ok(a) => {
            println!(
                "iPhone, Mac and iPad notifications on (APNs, topics {}, {} and {})",
                a.topic("ios"),
                a.topic("macos"),
                a.topic("ipados")
            );
            Some(Arc::new(a))
        }
        Err(why) => {
            println!("iPhone and Mac notifications off: {}", why);
            None
        }
    }
}

/// Serve on `listener` until `shutdown` finishes, keeping the copy in `home`.
pub async fn serve(
    listener: tokio::net::TcpListener,
    home: PathBuf,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    serve_with(listener, home, Options::default(), shutdown).await
}

/// `serve` with other settings.
pub async fn serve_with(
    listener: tokio::net::TcpListener,
    home: PathBuf,
    options: Options,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    serve_on(vec![listener], home, options, shutdown).await
}

/// `serve_with` on several addresses at once, one team (for example
/// 127.0.0.1 for Cloudflare Tunnel's connector and a LAN address).
pub async fn serve_on(
    listeners: Vec<tokio::net::TcpListener>,
    home: PathBuf,
    options: Options,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    let (stop_tx, stop_rx) = watch::channel(false);
    let stopping = stop_rx.clone();
    // held until this returns
    let _running = admin::hold_running(&home);
    let registry = Arc::new(registry::Registry::open(home, options, stop_rx)?);
    let hub = registry.first();
    // requests left while the server was off
    for h in registry.all() {
        h.admin_file();
    }
    let worker = {
        let registry = registry.clone();
        tokio::spawn(async move {
            let mut tick: u64 = 0;
            loop {
                tokio::time::sleep(Duration::from_secs(1)).await;
                tick += 1;
                let registry = registry.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    for hub in registry.all() {
                        hub.save_tick();
                        hub.post_due();
                        hub.read_push_tick();
                        hub.admin_file();
                        if tick % 60 == 1 {
                            hub.backup_now();
                        }
                        // ten minutes after starting (after a backup), then
                        // daily; on its own thread: it reads every backup,
                        // which would hold up the saves and posts of this tick
                        if tick % 86_400 == 600 {
                            let hub = hub.clone();
                            let _ = std::thread::Builder::new()
                                .name("wb-clean-up".into())
                                .spawn(move || hub.clean_up());
                        }
                    }
                    registry.admin_file();
                    if tick % 3600 == 900 {
                        for id in registry.clean_up() {
                            println!("removed workspace {}: nobody set it up", id);
                        }
                        for id in registry.purge() {
                            println!(
                                "removed deleted workspace {} for good after {} days",
                                id,
                                registry::KEEP_DELETED_DAYS
                            );
                        }
                    }
                })
                .await;
            }
        })
    };
    let app = Router::new()
        .route(wb_net::PATH, get(ws_route))
        .route("/health", get(health))
        .route("/updates/{file}", get(update_route))
        .route("/download/{os}", get(download_route))
        // the web app: the same app in a browser (docs/web.md)
        .route("/", get(root_route))
        .route("/app", get(web_bare_route))
        .route("/app/", get(web_index_route))
        .route("/app/{*file}", get(web_route))
        // get() also answers HEAD. Uploads are read as a stream, which axum's
        // body limit doesn't cover; put_file enforces max_file itself.
        .route("/files/{file}", get(files::get_file).put(files::put_file))
        .route("/auth/forgot", axum::routing::post(forgot_route))
        .route("/hooks/{token}", axum::routing::post(hook_route))
        .route(
            "/mcp",
            axum::routing::post(mcp::mcp_route)
                .get(mcp::mcp_other_route)
                .delete(mcp::mcp_other_route),
        )
        .route("/join", get(join_route))
        .route("/open/{*path}", get(open_route))
        .route("/privacy", get(privacy_route))
        .with_state(hub.clone())
        .merge(registry::routes(registry.clone()))
        .merge(github::routes(registry.clone()));
    tokio::spawn(async move {
        shutdown.await;
        // open connections end themselves when they see this
        let _ = stop_tx.send(true);
    });
    let serving = listeners.into_iter().map(|listener| {
        let mut stopping = stopping.clone();
        std::future::IntoFuture::into_future(
            axum::serve(listener, app.clone()).with_graceful_shutdown(async move {
                let _ = stopping.wait_for(|s| *s).await;
            }),
        )
    });
    let res = futures_util::future::try_join_all(serving)
        .await
        .map(|_| ());
    worker.abort();
    for hub in registry.all() {
        hub.flush();
        hub.backup_now();
    }
    res
}

#[cfg(test)]
mod tests;
