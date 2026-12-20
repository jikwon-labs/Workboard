// Notifications from a workspace that isn't open on this computer.
//
// A `Watcher` keeps a small connection of its own to one team workspace,
// signed in with that workspace's device token: hello with `watch`, the
// server answers `watching`, then sends a `note` for each new message the
// person should hear about (the same ones an iPhone gets a push for: DMs,
// mentions, replies in their threads). No copy of the workspace travels and
// the device doesn't show as online there.
//
// It reconnects by itself (waiting longer each time, up to a minute). A
// server from before `watch` answers `welcome` instead; the watcher hangs up
// and asks again every OLD_SERVER_SECS, so it starts working once that server
// is updated. Signed out there (`auth` error) or the workspace deleted: it
// says so once and stops.
//
// The Mac's push token for that workspace (`set_push`) goes on it after each
// `watching`, so the workspace can notify the Mac while the app is quit.
//
// A following watcher (`Watcher::follow`) gets the team's copy too: after
// `watching` the server sends the copy as it is now, then each change, as to
// an open app (still without counting the device online or taking changes).
// It keeps them (`Held`), folding the changes into the copy now and then,
// and the app takes them when it opens the workspace (`take_copy`): what was
// said there meanwhile shows at once, and the workspace's connection asks
// for only what changed since (`Client::resume`). Each (re)connect starts
// over from a whole copy. A server from before `follow` sends only notes.

use super::*;
#[cfg(not(target_arch = "wasm32"))]
use crate::bell::Bell;
use crate::client::Known;
#[cfg(not(target_arch = "wasm32"))]
use crate::client::{connect, send, End, STEADY_SECS};
use serde_json::Value;
#[cfg(not(target_arch = "wasm32"))]
use std::io::ErrorKind;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::mpsc::{self, TryRecvError};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
#[cfg(not(target_arch = "wasm32"))]
use tungstenite::{Message, WebSocket};
#[cfg(not(target_arch = "wasm32"))]
use web_time::{Duration, Instant};

// the web app's watcher: the browser's WebSocket (web_watch.rs)
#[cfg(target_arch = "wasm32")]
#[path = "web_watch.rs"]
mod web;
#[cfg(target_arch = "wasm32")]
pub use web::Watcher;

/// How long to wait before asking a server from before `watch` again.
const OLD_SERVER_SECS: u64 = 10 * 60;
/// The longest wait between tries.
const MAX_BACKOFF_SECS: u64 = 60;
/// How many changes a following watcher keeps apart before folding them
/// into its copy (each fold goes over the whole copy).
const FOLD_AT: usize = 64;

/// The team's copy a following watcher keeps. The app's window reads it
/// (`Watcher::copy_rev`, `take_copy`), so nothing slow is done holding its
/// lock: the whole copy is fingerprinted, and changes folded into it,
/// outside (`whole_copy`, `take_part`), shared as `Arc`s meanwhile.
#[derive(Default)]
struct Held {
    /// the last whole copy, with the changes before `parts` folded in
    base: Option<Arc<Value>>,
    /// the changes since, oldest first
    parts: Vec<Arc<Value>>,
    /// what the server keeps from this person, as of the last of them
    hidden: Vec<u64>,
    /// the server's run (`Msg::Watching`) and the revision of the copy
    epoch: Option<u64>,
    rev: u64,
    /// what the server has sent of it, for the next connection's `have`
    server: Option<wb_sync::Summary>,
    /// the app took it: nothing more is kept
    taken: bool,
}

/// Changes to fold into the copy they came after (`Held::part`), done
/// without holding the lock (`take_part`).
struct Fold {
    base: Arc<Value>,
    parts: Vec<Arc<Value>>,
}

impl Fold {
    /// The copy with the changes in it.
    fn merged(&self) -> Value {
        let mut copy = (*self.base).clone();
        let parts: Vec<Value> = self.parts.iter().map(|p| (**p).clone()).collect();
        wb_sync::merge_unhashed(&mut copy, &parts);
        copy
    }
}

/// What an `Arc` holds, moved out when nothing else holds it.
fn unshare(v: Arc<Value>) -> Value {
    Arc::try_unwrap(v).unwrap_or_else(|v| (*v).clone())
}

impl Held {
    /// The server sent the whole copy (after `watching`, or when a change
    /// goes whole), with its fingerprints (`server`).
    fn whole(&mut self, data: Value, server: wb_sync::Summary, rev: u64, hidden: Vec<u64>) {
        if self.taken {
            return;
        }
        self.server = Some(server);
        self.base = Some(Arc::new(data));
        self.parts.clear();
        self.rev = rev;
        self.hidden = hidden;
    }

    /// A change (`Msg::Delta`). False when one went missing before it (the
    /// whole copy is asked for again). With the changes to fold into the
    /// copy when there are enough (`folded` takes the result).
    fn part(&mut self, data: Value, rev: u64, base: u64, hidden: Vec<u64>) -> (bool, Option<Fold>) {
        if self.taken {
            return (true, None);
        }
        let Some(copy) = self.base.as_ref() else {
            // no copy to put it on yet (one is on its way)
            return (true, None);
        };
        let copy = copy.clone();
        if let Some(s) = self.server.as_mut() {
            s.absorb(&data);
        }
        self.parts.push(Arc::new(data));
        let fold = (self.parts.len() >= FOLD_AT).then(|| Fold {
            base: copy,
            parts: self.parts.clone(),
        });
        let followed = base <= self.rev;
        if !followed {
            // what went missing isn't in the copy: until the whole one comes
            // again, the workspace opened from it asks for the whole one too
            self.server = None;
        }
        self.rev = self.rev.max(rev);
        self.hidden = hidden;
        (followed, fold)
    }

    /// A fold `part` asked for is done: the copy it went over, unless that
    /// was taken or replaced meanwhile, becomes `merged`.
    fn folded(&mut self, fold: Fold, merged: Value) {
        if self.taken
            || !self
                .base
                .as_ref()
                .is_some_and(|b| Arc::ptr_eq(b, &fold.base))
        {
            return;
        }
        let n = fold.parts.len().min(self.parts.len());
        drop(fold);
        self.base = Some(Arc::new(merged));
        self.parts.drain(..n);
    }
}

/// The whole copy came (`Held::whole`): fingerprinted outside the lock.
fn whole_copy(held: &Mutex<Held>, data: Value, rev: u64, hidden: Vec<u64>) {
    let lock = || held.lock().unwrap_or_else(|e| e.into_inner());
    if lock().taken {
        return;
    }
    let server = wb_sync::Summary::of(&data);
    lock().whole(data, server, rev, hidden);
}

/// A change came (`Held::part`), folded into the copy outside the lock
/// when it is time.
fn take_part(held: &Mutex<Held>, data: Value, rev: u64, base: u64, hidden: Vec<u64>) -> bool {
    let lock = || held.lock().unwrap_or_else(|e| e.into_inner());
    let (followed, fold) = lock().part(data, rev, base, hidden);
    if let Some(fold) = fold {
        let merged = fold.merged();
        lock().folded(fold, merged);
    }
    followed
}

/// What a following watcher heard of the team's copy (`Watcher::take_copy`).
#[derive(Debug)]
pub struct Caught {
    /// The copy and the changes after it, oldest first: merge them all.
    pub parts: Vec<Value>,
    /// What the server keeps from this person, as of the last of them
    /// (`wb_sync::hide`).
    pub hidden: Vec<u64>,
    /// For the workspace's connection to ask for only what changed since
    /// (`Client::resume`). None from a server that doesn't say its run.
    pub known: Option<Known>,
}

/// What a watcher heard.
#[derive(Clone, Debug, PartialEq)]
pub enum Watch {
    /// Signed in and listening (after each connect).
    Started,
    /// A new message for this person.
    Note {
        title: String,
        body: String,
        channel: Option<u64>,
        parent: Option<u64>,
    },
    /// This device isn't signed in there any more (it stopped).
    Refused(String),
    /// The workspace was deleted (it stopped).
    Gone(String),
}

/// What the watch thread is told.
#[cfg(not(target_arch = "wasm32"))]
enum Ctl {
    Stop,
    /// Send this `push_token` now and after each connect.
    Push(Msg),
    /// The server sent something on the connection of this bell (bell.rs).
    Readable(u64),
}

/// A watch connection on its own thread. Dropping it hangs up.
#[cfg(not(target_arch = "wasm32"))]
pub struct Watcher {
    stop: Sender<Ctl>,
    rx: Receiver<Watch>,
    held: Arc<Mutex<Held>>,
}

#[cfg(not(target_arch = "wasm32"))]
impl Watcher {
    /// Start watching the workspace at `addr` as `device` (signed in with
    /// `token`). `wake` is called after each event.
    pub fn start(
        addr: &str,
        device: &str,
        token: &str,
        app: Option<String>,
        wake: Wake,
    ) -> Watcher {
        Watcher::start_with(addr, device, token, app, false, wake)
    }

    /// `start`, keeping the team's copy too (`take_copy`).
    pub fn follow(
        addr: &str,
        device: &str,
        token: &str,
        app: Option<String>,
        wake: Wake,
    ) -> Watcher {
        Watcher::start_with(addr, device, token, app, true, wake)
    }

    fn start_with(
        addr: &str,
        device: &str,
        token: &str,
        app: Option<String>,
        follow: bool,
        wake: Wake,
    ) -> Watcher {
        let (stop, srx) = mpsc::channel();
        let (etx, rx) = mpsc::channel();
        let addr = addr.to_string();
        let sign_in = SignIn {
            device: device.to_string(),
            token: Some(token.to_string()),
            app,
            watch: true,
            follow,
            ..Default::default()
        };
        let ring = stop.clone();
        let away_ring = stop.clone();
        let rung = crate::away::ring_me(Box::new(move || {
            away_ring.send(Ctl::Readable(u64::MAX)).is_ok()
        }));
        let held = Arc::new(Mutex::new(Held::default()));
        let line = Heard {
            tx: etx,
            wake,
            held: held.clone(),
        };
        std::thread::Builder::new()
            .name("workboard-watch".into())
            .spawn(move || {
                // (the bell goes with the thread)
                let _rung = rung;
                watch_run(addr, sign_in, srx, ring, line)
            })
            .expect("start watch thread");
        Watcher { stop, rx, held }
    }

    /// The team's copy a following watcher has (None before it came, from
    /// a server from before `follow`, or once taken), with the changes after
    /// it. Taking it ends the keeping: the workspace opens with it.
    pub fn take_copy(&self) -> Option<Caught> {
        let (base, rest, hidden, known) = {
            let mut h = self.held.lock().unwrap_or_else(|e| e.into_inner());
            if h.taken {
                return None;
            }
            let base = h.base.take()?;
            h.taken = true;
            let known = match (h.epoch, h.server.take()) {
                (Some(epoch), Some(server)) => Some(Known {
                    epoch,
                    rev: h.rev,
                    server,
                }),
                _ => None,
            };
            (
                base,
                std::mem::take(&mut h.parts),
                std::mem::take(&mut h.hidden),
                known,
            )
        };
        // (copied only when a fold still has them: not holding the lock)
        let mut parts = vec![unshare(base)];
        parts.extend(rest.into_iter().map(unshare));
        Some(Caught {
            parts,
            hidden,
            known,
        })
    }

    /// The revision of the copy kept (None before it came).
    pub fn copy_rev(&self) -> Option<u64> {
        let h = self.held.lock().unwrap_or_else(|e| e.into_inner());
        h.base.as_ref().map(|_| h.rev)
    }

    /// This device's `push_token` for the workspace: sent once signed in,
    /// and again after each reconnect.
    pub fn set_push(&self, msg: Msg) {
        let _ = self.stop.send(Ctl::Push(msg));
    }

    /// Everything heard since the last call.
    pub fn events(&self) -> Vec<Watch> {
        self.rx.try_iter().collect()
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Drop for Watcher {
    fn drop(&mut self) {
        let _ = self.stop.send(Ctl::Stop);
    }
}

/// Where a watcher's events go, and the copy it keeps.
struct Heard {
    tx: Sender<Watch>,
    wake: Wake,
    held: Arc<Mutex<Held>>,
}

impl Heard {
    fn held(&self) -> std::sync::MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn emit(&self, w: Watch) -> bool {
        let ok = self.tx.send(w).is_ok();
        (self.wake)();
        ok
    }
}

/// How one watch session ended.
#[cfg(not(target_arch = "wasm32"))]
enum Ended {
    Stop,
    /// try again after this many seconds (None: the usual backoff)
    Again(Option<u64>),
    /// for good, telling the app this
    Done(Watch),
}

/// Wait `secs`; false when asked to stop.
#[cfg(not(target_arch = "wasm32"))]
fn pause(srx: &Receiver<Ctl>, secs: u64, push: &mut Option<Msg>) -> bool {
    let until = Instant::now() + Duration::from_secs(secs);
    loop {
        match srx.recv_timeout(until.saturating_duration_since(Instant::now())) {
            Err(mpsc::RecvTimeoutError::Timeout) => return true,
            // the bell of a connection that is over
            Ok(Ctl::Readable(_)) => {}
            Ok(Ctl::Push(m)) => *push = Some(m),
            Ok(Ctl::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => return false,
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn watch_run(addr: String, sign_in: SignIn, srx: Receiver<Ctl>, ring: Sender<Ctl>, line: Heard) {
    let mut tries: u32 = 0;
    let mut push = None;
    loop {
        // away (away.rs): no connection until the app is back
        while crate::away::is_away() {
            if !pause(&srx, 1, &mut push) {
                return;
            }
        }
        let ended = match connect(&addr) {
            Ok(mut ws) => {
                let mut watching_at = None;
                let e = watch_session(
                    &mut ws,
                    &sign_in,
                    &srx,
                    &ring,
                    &line,
                    &mut tries,
                    &mut push,
                    &mut watching_at,
                );
                let _ = ws.close(None);
                let _ = ws.flush();
                // the waits between tries start over only once it stayed
                // up a while (see `STEADY_SECS`)
                if watching_at
                    .is_some_and(|t: Instant| t.elapsed() >= Duration::from_secs(STEADY_SECS))
                {
                    tries = 0;
                }
                e
            }
            Err(End::Gone(why)) => Ended::Done(Watch::Gone(why)),
            Err(_) => Ended::Again(None),
        };
        let secs = match ended {
            Ended::Stop => return,
            Ended::Done(w) => {
                line.emit(w);
                // stay until let go
                while let Ok(Ctl::Readable(_) | Ctl::Push(_)) = srx.recv() {}
                return;
            }
            Ended::Again(Some(s)) => s,
            Ended::Again(None) => {
                tries = tries.saturating_add(1);
                (1u64 << tries.min(6)).min(MAX_BACKOFF_SECS)
            }
        };
        if !pause(&srx, secs, &mut push) {
            return;
        }
    }
}

/// One connection; `watching_at` says when the server answered `watching`.
#[allow(clippy::too_many_arguments)]
#[cfg(not(target_arch = "wasm32"))]
fn watch_session(
    ws: &mut WebSocket<Conn>,
    sign_in: &SignIn,
    srx: &Receiver<Ctl>,
    ring: &Sender<Ctl>,
    line: &Heard,
    tries: &mut u32,
    push: &mut Option<Msg>,
    watching_at: &mut Option<Instant>,
) -> Ended {
    let Ok(bell) = Bell::start(ws.get_ref(), ring.clone(), Ctl::Readable) else {
        return Ended::Again(None);
    };
    if send(ws, &Msg::from(sign_in)).is_err() {
        return Ended::Again(None);
    }
    let mut watching = false;
    let mut last_heard = Instant::now();
    let mut last_ping = Instant::now();
    // the server may have sent something not read yet (the bell rang)
    let mut readable = true;
    loop {
        // with nothing to read: sleep until the server sends something, a
        // ping is due or the app lets go
        let mut first = None;
        if !readable {
            let mut due = last_heard + Duration::from_secs(SILENT_SECS);
            if watching {
                due = due.min(last_ping + Duration::from_secs(PING_SECS));
            }
            match srx.recv_timeout(due.saturating_duration_since(Instant::now())) {
                Ok(c) => first = Some(c),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return Ended::Stop,
            }
        }
        let mut next = first;
        loop {
            let c = match next.take() {
                Some(c) => c,
                None => match srx.try_recv() {
                    Ok(c) => c,
                    Err(TryRecvError::Disconnected) => return Ended::Stop,
                    Err(TryRecvError::Empty) => break,
                },
            };
            match c {
                Ctl::Stop => return Ended::Stop,
                Ctl::Readable(id) if id == bell.id && !readable => {
                    readable = true;
                    bell.reading();
                }
                Ctl::Readable(_) => {}
                Ctl::Push(m) => {
                    if watching && send(ws, &m).is_err() {
                        return Ended::Again(None);
                    }
                    *push = Some(m);
                }
            }
        }
        if crate::away::is_away() {
            // straight back once the app is (watch_run)
            *tries = 0;
            return Ended::Again(Some(0));
        }
        if watching && last_ping.elapsed() >= Duration::from_secs(PING_SECS) {
            last_ping = Instant::now();
            if send(ws, &Msg::Ping).is_err() {
                return Ended::Again(None);
            }
        }
        if last_heard.elapsed() >= Duration::from_secs(SILENT_SECS) {
            return Ended::Again(None);
        }
        if !readable {
            continue;
        }
        let text = match ws.read() {
            Ok(Message::Text(t)) => t,
            Ok(Message::Close(_)) => return Ended::Again(None),
            Ok(_) => {
                last_heard = Instant::now();
                continue;
            }
            // nothing more there for now: the bell waits for the next
            Err(tungstenite::Error::Io(e))
                if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) =>
            {
                readable = false;
                bell.idle();
                continue;
            }
            Err(_) => return Ended::Again(None),
        };
        last_heard = Instant::now();
        match Msg::parse(text.as_str()) {
            Some(Msg::Watching { epoch }) => {
                watching = true;
                *watching_at = Some(Instant::now());
                if epoch.is_some() {
                    let mut h = line.held();
                    // another run of the server: the copy kept can't be
                    // caught up from any more (a new one comes next)
                    if h.epoch != epoch {
                        let taken = h.taken;
                        *h = Held {
                            epoch,
                            taken,
                            ..Default::default()
                        };
                    }
                }
                if let Some(m) = push.as_ref() {
                    if send(ws, m).is_err() {
                        return Ended::Again(None);
                    }
                }
                if !line.emit(Watch::Started) {
                    return Ended::Stop;
                }
            }
            // a server from before watch connections: it sent the whole copy
            Some(Msg::Welcome { .. }) => return Ended::Again(Some(OLD_SERVER_SECS)),
            // following: the team's copy, then its changes
            Some(Msg::Update { data, rev, hidden }) if watching => {
                whole_copy(&line.held, data, rev, hidden);
            }
            Some(Msg::Delta {
                data,
                rev,
                base,
                hidden,
            }) if watching => {
                let followed = take_part(&line.held, data, rev, base, hidden);
                // a revision went missing: the whole copy again
                if !followed && send(ws, &Msg::Resync).is_err() {
                    return Ended::Again(None);
                }
            }
            Some(Msg::Note {
                title,
                body,
                channel,
                parent,
            }) => {
                if !line.emit(Watch::Note {
                    title,
                    body,
                    channel,
                    parent,
                }) {
                    return Ended::Stop;
                }
            }
            Some(Msg::Ping) => {
                if send(ws, &Msg::Pong).is_err() {
                    return Ended::Again(None);
                }
            }
            Some(Msg::Error {
                message,
                code,
                gone,
                ..
            }) if code.as_deref() == Some(CODE_AUTH) => {
                return Ended::Done(if gone {
                    Watch::Gone(message)
                } else {
                    Watch::Refused(message)
                })
            }
            Some(Msg::Error { .. }) => return Ended::Again(None),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn texts(d: &Value) -> Vec<String> {
        let mut t: Vec<String> = d["channels"][0]["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["text"].as_str().unwrap().to_string())
            .collect();
        t.sort();
        t
    }

    /// Many changes are folded into the copy now and then; merging what is
    /// handed over gives the same as merging every change.
    #[test]
    fn changes_fold_into_the_copy() {
        // (ids are the workspace's: none the same as the channel's)
        let msg =
            |n: u64| json!({"id": 100 + n, "author": 2, "text": format!("m{:03}", n), "ts": n});
        let held = Mutex::new(Held::default());
        let h = || held.lock().unwrap();
        whole_copy(
            &held,
            json!({"channels": [{"id": 10, "name": "general", "messages": [msg(1)]}]}),
            1,
            vec![],
        );
        let n = FOLD_AT as u64 + 6;
        for i in 0..n {
            let part = json!({"channels": [{"id": 10, "messages": [msg(i + 2)]}]});
            assert!(take_part(&held, part, i + 2, i + 1, vec![]));
        }
        assert_eq!(h().parts.len(), 6, "folded after {}", FOLD_AT);
        assert_eq!(h().rev, n + 1);
        let mut d = (**h().base.as_ref().unwrap()).clone();
        let parts: Vec<Value> = h().parts.iter().map(|p| (**p).clone()).collect();
        wb_sync::merge(&mut d, &parts);
        let want: Vec<String> = (1..=n + 1).map(|i| format!("m{:03}", i)).collect();
        assert_eq!(texts(&d), want);
        assert!(h().server.is_some());
        // a fold over a copy replaced meanwhile is dropped
        let (_, fold) = h().part(json!({}), n + 2, n + 1, vec![]);
        assert!(fold.is_none());
        let stale = Fold {
            base: Arc::new(json!({"channels": []})),
            parts: vec![],
        };
        let before = h().base.clone().unwrap();
        h().folded(stale, json!({"stale": true}));
        assert!(Arc::ptr_eq(h().base.as_ref().unwrap(), &before));
        // a change that skips a revision says so, and the copy can't be
        // caught up from until the whole one comes again
        let part = json!({"channels": [{"id": 10, "messages": [msg(999)]}]});
        assert!(!take_part(&held, part, n + 5, n + 4, vec![]));
        assert!(h().server.is_none());
        whole_copy(&held, json!({"channels": []}), n + 6, vec![]);
        assert!(h().server.is_some());
    }
}
