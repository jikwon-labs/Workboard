// The app's side of the connection: a thread that signs in, keeps the
// line alive, sends what the app queues and hands back what the server says.

#[cfg(not(target_arch = "wasm32"))]
use crate::bell::Bell;
use crate::*;
use serde_json::Value;
#[cfg(not(target_arch = "wasm32"))]
use std::io::ErrorKind;
use std::sync::mpsc::Sender;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
#[cfg(not(target_arch = "wasm32"))]
use tungstenite::protocol::WebSocketConfig;
#[cfg(not(target_arch = "wasm32"))]
use tungstenite::{Message, WebSocket};
// (std's clock, or the browser's in the web app)
use web_time::{Duration, Instant};

// the web app's connection: the browser's WebSocket (web_client.rs)
#[cfg(target_arch = "wasm32")]
#[path = "web_client.rs"]
mod web;
#[cfg(target_arch = "wasm32")]
pub use web::Client;

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Connecting,
    Connected,
    /// Lost or couldn't reach the server; trying again. Holds why.
    Reconnecting(String),
    /// The server won't let this computer in (no or bad invite, access
    /// removed). Not trying again.
    Refused(String),
    /// The workspace was deleted from the server. Not trying again.
    Gone(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Status(Status),
    Welcome {
        tag: u16,
        snapshot: Option<Value>,
        rev: u64,
        member: u64,
        role: Role,
        token: Option<String>,
        email: Option<String>,
        hidden: Vec<u64>,
        /// A reconnect the server answered with only what changed since the
        /// copy this app had (`snapshot` is None then): merge it like an
        /// update. What came in while away, as a snapshot would be.
        part: Option<Value>,
    },
    Update {
        data: Value,
        rev: u64,
        hidden: Vec<u64>,
    },
    Invite {
        member: u64,
        code: String,
        emailed: Option<String>,
        mail_error: Option<String>,
    },
    /// A code that signs a phone in as this person (`Msg::LinkCode`).
    LinkCode {
        code: String,
        seconds: u64,
    },
    /// The account is set up or its password changed.
    Account(String),
    Access {
        people: Vec<Person>,
        role: Role,
    },
    /// A request was turned down; the connection stays.
    Denied(String),
    /// A request made while not connected was dropped: more were waiting
    /// than are kept (`QUEUE_FULL`, see `Msg::waits_for_connection`).
    Dropped(String),
    /// Changes in the copy this app sent were turned down (a space shared
    /// with it at a level that doesn't allow them); the team's version of
    /// them comes back with the next update.
    PutBack(String),
    /// The huddle of this conversation was turned down (not in it, voice
    /// not set up...); the connection stays.
    CallDenied {
        channel: u64,
        why: String,
    },
    CallToken {
        channel: u64,
        url: String,
        token: String,
        /// The server can record this huddle into meeting notes.
        record: bool,
    },
    Backups(Vec<Backup>),
    Restored(String),
    /// The members connected to the server right now.
    Presence(Vec<u64>),
    /// The huddles going on and who is in them (`Msg::Calls`).
    Calls(Vec<LiveCall>),
    /// `member` is typing in `channel`, in the thread of message `thread`
    /// when there is one (see `Msg::Typing`).
    Typing {
        channel: u64,
        member: u64,
        thread: Option<u64>,
    },
    /// `member` is on `page` (None: left it), pointing at `at` with `say`
    /// in a bubble (see `Msg::Here`).
    Here {
        member: u64,
        page: Option<HerePage>,
        at: Option<[f32; 2]>,
        say: Option<String>,
    },
    /// My scheduled messages (the answer to schedule, unschedule and
    /// scheduled_list).
    Scheduled(Vec<ScheduledMsg>),
    /// My reading state and notification choices as the server keeps them
    /// (`Msg::Mine`).
    Mine(Value),
    /// What changed in them (`Msg::MinePart`).
    MinePart(Value),
    /// The webhooks (owners and admins) and slash commands.
    Integrations {
        hooks: Vec<HookInfo>,
        commands: Vec<CommandInfo>,
    },
    /// GitHub as the workspace has it (`Msg::Github`).
    Github(GithubInfo),
    /// The GitHub page to connect accounts on (`Msg::GithubLink`).
    GithubLink(String),
    /// My MCP keys, and the secret of one just made (`Msg::McpKeyList`).
    McpKeys {
        keys: Vec<McpKeyInfo>,
        token: Option<String>,
    },
    /// The server has the crash report with this id (`Msg::CrashKept`).
    CrashKept(String),
    /// The crashes the workspace's apps had (`Msg::CrashList`).
    Crashes(Vec<crate::CrashGroup>),
    /// The latest reports of crash `id` (`Msg::CrashDetail`).
    CrashDetail {
        id: String,
        reports: Vec<crate::CrashReport>,
    },
    /// The server can ask an AI, with this model (`Msg::AiReady`).
    AiReady(String),
    /// The AI was turned off (`Msg::AiOff`).
    AiOff,
    /// The workspace's AI key as the owner sees it (`Msg::AiKey`).
    AiKey(Option<String>),
    /// More of the answer to AI request `id`.
    AiText {
        id: u64,
        text: String,
    },
    /// AI request `id` is answered, or failed with `error`.
    AiDone {
        id: u64,
        error: Option<String>,
    },
}

/// How this computer signs in.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SignIn {
    pub device: String,
    pub tag: Option<u16>,
    pub token: Option<String>,
    pub invite: Option<String>,
    pub claim: Option<u64>,
    pub email: Option<String>,
    pub password: Option<String>,
    pub new_password: Option<String>,
    pub reset_code: Option<String>,
    /// A code another device of the same person showed (`Msg::Hello::link_code`).
    pub link_code: Option<String>,
    /// The app's version and sync format, sent in hello.
    pub app: Option<String>,
    pub sync: Option<u32>,
    /// Ask for whole copies every time, like apps from before deltas (tests).
    pub full_copies: bool,
    /// Only notifications (see Msg::Hello::watch).
    pub watch: bool,
    /// With `watch`: the team's copy too (see Msg::Hello::follow).
    pub follow: bool,
    /// The team's copy this computer has from the server (set by the
    /// connection itself on a reconnect; see Msg::Hello::have).
    pub have: Option<Have>,
    /// The app takes `mine_part` messages.
    pub mine_parts: bool,
}

/// The hello a computer signs in with.
impl From<&SignIn> for Msg {
    fn from(s: &SignIn) -> Msg {
        Msg::Hello {
            device: s.device.clone(),
            tag: s.tag,
            token: s.token.clone(),
            invite: s.invite.clone(),
            claim: s.claim,
            email: s.email.clone(),
            password: s.password.clone(),
            new_password: s.new_password.clone(),
            reset_code: s.reset_code.clone(),
            link_code: s.link_code.clone(),
            app: s.app.clone(),
            sync: s.sync,
            deltas: !s.full_copies,
            watch: s.watch,
            follow: s.follow,
            have: s.have,
            mine_parts: s.mine_parts,
        }
    }
}

/// How a hello signs in (the server's side). Any other message comes back
/// as the error.
impl TryFrom<Msg> for SignIn {
    type Error = Msg;

    fn try_from(m: Msg) -> Result<SignIn, Msg> {
        match m {
            Msg::Hello {
                device,
                tag,
                token,
                invite,
                claim,
                email,
                password,
                new_password,
                reset_code,
                link_code,
                app,
                sync,
                deltas,
                watch,
                follow,
                have,
                mine_parts,
            } => Ok(SignIn {
                device,
                tag,
                token,
                invite,
                claim,
                email,
                password,
                new_password,
                reset_code,
                link_code,
                app,
                sync,
                full_copies: !deltas,
                watch,
                follow,
                have,
                mine_parts,
            }),
            m => Err(m),
        }
    }
}

impl SignIn {
    /// After a welcome: sign in with the token next time, not with the
    /// password or a code that is used up now.
    pub fn forget_secrets(&mut self) {
        self.invite = None;
        self.claim = None;
        self.email = None;
        self.password = None;
        self.new_password = None;
        self.reset_code = None;
        self.link_code = None;
    }
}

#[cfg(not(target_arch = "wasm32"))]
enum Cmd {
    Push(Value),
    Send(Msg),
    Stop,
    /// The server sent something on the connection of this bell (bell.rs).
    Readable(u64),
    /// The app has taken in this many welcomes and updates: what the server
    /// has sent, if that is all of them (`Client::known`).
    Known(u64),
}

/// The app's connection. Dropping it closes the connection and ends the thread.
#[cfg(not(target_arch = "wasm32"))]
pub struct Client {
    tx: Sender<Cmd>,
    rx: Receiver<Event>,
    /// the answer to `known`, until taken
    known: Arc<std::sync::Mutex<Option<(u64, Known)>>>,
}

/// Where the connection leaves the answer to `Client::known`.
type KnownSlot = Arc<std::sync::Mutex<Option<(u64, Known)>>>;

pub type Wake = Arc<dyn Fn() + Send + Sync>;

#[cfg(not(target_arch = "wasm32"))]
impl Client {
    /// Start connecting in the background. `wake` is called after each event
    /// so the window can redraw. Reconnects by itself until dropped or refused.
    pub fn start(addr: &str, sign_in: SignIn, wake: Wake) -> Client {
        Client::start_from(addr, sign_in, None, wake)
    }

    /// `start`, for a workspace whose team copy came from its watcher
    /// (`Watcher::take_copy`): the first connection asks for only what
    /// changed since that copy, as a reconnect does.
    pub fn resume(addr: &str, sign_in: SignIn, known: Known, wake: Wake) -> Client {
        Client::start_from(addr, sign_in, Some(known), wake)
    }

    fn start_from(addr: &str, sign_in: SignIn, known: Option<Known>, wake: Wake) -> Client {
        let (tx, crx) = mpsc::channel();
        let (etx, rx) = mpsc::channel();
        let addr = addr.to_string();
        let ring = tx.clone();
        let away_ring = tx.clone();
        let rung = crate::away::ring_me(Box::new(move || {
            away_ring.send(Cmd::Readable(u64::MAX)).is_ok()
        }));
        let slot = KnownSlot::default();
        let answer = slot.clone();
        std::thread::Builder::new()
            .name("workboard-net".into())
            .spawn(move || {
                // (the bell goes with the thread)
                let _rung = rung;
                run(addr, sign_in, known, crx, ring, etx, wake, answer)
            })
            .expect("start network thread");
        Client {
            tx,
            rx,
            known: slot,
        }
    }

    /// Ask for the team's copy as the server has sent it, to keep for the
    /// next run (`take_known`): answered only when connected and when
    /// `seen`, the welcomes and updates the app has taken in, is all of
    /// them. One the app couldn't take in must not be counted.
    pub fn known(&self, seen: u64) {
        let _ = self.tx.send(Cmd::Known(seen));
    }

    /// The answer to `known`, once it came: how many welcomes and updates
    /// it goes with, and the copy.
    pub fn take_known(&self) -> Option<(u64, Known)> {
        self.known.lock().unwrap_or_else(|e| e.into_inner()).take()
    }

    /// Send our whole shared copy (sent once connected if not yet).
    pub fn push(&self, data: Value) {
        let _ = self.tx.send(Cmd::Push(data));
    }

    /// Send a request (access requests, call_join). While (re)connecting it
    /// waits and goes once the server lets this computer in.
    pub fn send(&self, msg: Msg) {
        let _ = self.tx.send(Cmd::Send(msg));
    }

    /// Everything that happened since the last call.
    pub fn events(&self) -> Vec<Event> {
        self.rx.try_iter().collect()
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.tx.send(Cmd::Stop);
    }
}

struct Line {
    tx: Sender<Event>,
    wake: Wake,
    /// welcomes and updates told the app so far (`Client::known`)
    told: std::cell::Cell<u64>,
    /// where the answer to `Client::known` goes
    known: KnownSlot,
}

impl Line {
    fn emit(&self, e: Event) -> bool {
        if matches!(e, Event::Welcome { .. } | Event::Update { .. }) {
            self.told.set(self.told.get() + 1);
        }
        let ok = self.tx.send(e).is_ok();
        (self.wake)();
        ok
    }
}

/// How long a send may make no progress before the connection counts as
/// lost: after a network change a big push could otherwise sit in a send
/// for minutes, with no pings and the app still showing it connected.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) const WRITE_TIMEOUT: Duration = if cfg!(test) {
    Duration::from_secs(2)
} else {
    Duration::from_secs(15)
};

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn connect(addr: &str) -> Result<WebSocket<Conn>, End> {
    let (host, port, url) = server_url(addr).map_err(End::Lost)?;
    let mut stream =
        conn::dial(&host, port, is_secure(&url), Duration::from_secs(5)).map_err(End::Lost)?;
    stream
        .tcp()
        .set_read_timeout(Some(Duration::from_secs(10)))
        .map_err(|e| End::Lost(e.to_string()))?;
    // (kept for the whole connection: a send that times out ends it)
    stream
        .tcp()
        .set_write_timeout(Some(WRITE_TIMEOUT))
        .map_err(|e| End::Lost(e.to_string()))?;
    // and the same limit where that timeout doesn't end a blocked send
    stream
        .watch_sends(WRITE_TIMEOUT)
        .map_err(|e| End::Lost(e.to_string()))?;
    let cfg = WebSocketConfig::default()
        .max_message_size(Some(MAX_MESSAGE))
        .max_frame_size(Some(MAX_MESSAGE));
    let (ws, _) = tungstenite::client::client_with_config(url.as_str(), stream, Some(cfg))
        .map_err(|e| match e {
            tungstenite::HandshakeError::Failure(e) => e,
            tungstenite::HandshakeError::Interrupted(_) => {
                tungstenite::Error::Io(ErrorKind::TimedOut.into())
            }
        })
        .map_err(|e| match e {
            // the workspace was deleted (410 Gone): stop trying
            tungstenite::Error::Http(r) if r.status().as_u16() == 410 => {
                End::Gone(WORKSPACE_GONE.to_string())
            }
            // rustls reports a certificate it doesn't trust as InvalidData
            tungstenite::Error::Io(e) if e.kind() == ErrorKind::InvalidData => {
                End::Lost(format!("The secure connection to {} failed: {}", host, e))
            }
            tungstenite::Error::Io(e) => End::Lost(format!("Can't reach {}:{}: {}", host, port, e)),
            e => End::Lost(format!("The server didn't answer like Workboard: {}", e)),
        })?;
    ws.get_ref()
        .tcp()
        .set_read_timeout(Some(Duration::from_millis(100)))
        .map_err(|e| End::Lost(e.to_string()))?;
    Ok(ws)
}

/// Said when the connection broke while sending a request that isn't sent
/// twice by itself (see Msg::safe_to_resend).
pub const UNSURE_SEND: &str = "The connection broke while sending that, so it may not have reached the server. Check whether it happened, then try again.";

/// Requests kept while not connected; older ones beyond this are dropped
/// (and the app hears so, `Event::Dropped`).
pub(crate) const MAX_QUEUED: usize = 32;

/// Said when a request made while not connected was dropped, as more were
/// waiting than are kept (`MAX_QUEUED`).
pub const QUEUE_FULL: &str = "Too many things were waiting for the connection, so the oldest was dropped. Once connected again, check what you did while offline and do it again if it's missing.";

/// Keep a request for after the next welcome. The event to tell the app
/// when that dropped the oldest one.
#[must_use]
pub(crate) fn queue(queued: &mut Vec<Msg>, m: Msg) -> Option<Event> {
    if !m.waits_for_connection() {
        return None;
    }
    queued.push(m);
    (queued.len() > MAX_QUEUED).then(|| {
        queued.remove(0);
        Event::Dropped(QUEUE_FULL.into())
    })
}

/// Sending `m` failed, though it may have reached the server anyway: try it
/// again after reconnecting when doing it twice doesn't matter, else say so.
pub(crate) fn send_failed(m: Msg, queued: &mut Vec<Msg>) -> Option<Event> {
    if m.safe_to_resend() {
        queued.insert(0, m);
        None
    } else {
        m.waits_for_connection()
            .then(|| Event::Denied(UNSURE_SEND.into()))
    }
}

/// The longest wait between tries to reach the server.
pub(crate) const MAX_RETRY_SECS: u64 = 60;

/// How long a connection must stay up after its welcome before the waits
/// between tries start over from the shortest: one that dies right after
/// every welcome (each sending the whole copy again) keeps waiting longer.
pub(crate) const STEADY_SECS: u64 = 30;

/// How long to wait before try number `tries` + 1 (`tries` failed in a
/// row): twice as long each time, up to MAX_RETRY_SECS, and a random part
/// of that, so the computers of a team that lost the server at the same
/// moment (it restarted) don't all come back at the same moment. `luck` is
/// any number (random); the wait is between half and all of the step.
pub(crate) fn retry_wait(tries: u64, luck: u64) -> Duration {
    let step_ms = (1000u64 << tries.saturating_sub(1).min(16)).min(MAX_RETRY_SECS * 1000);
    let half = step_ms / 2;
    Duration::from_millis(half + luck % (half + 1))
}

/// A random number (for retry_wait).
fn luck() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(
        web_time::SystemTime::now()
            .duration_since(web_time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
    );
    h.finish()
}

/// Wait before trying again; false when the app asked to stop.
#[cfg(not(target_arch = "wasm32"))]
fn wait(
    line: &Line,
    crx: &Receiver<Cmd>,
    pending: &mut Option<Value>,
    queued: &mut Vec<Msg>,
    pause: Duration,
) -> bool {
    wait_until(line, crx, pending, queued, Instant::now() + pause)
}

/// While the app is away (away.rs): false when the app asked to stop.
#[cfg(not(target_arch = "wasm32"))]
fn wait_back(
    line: &Line,
    crx: &Receiver<Cmd>,
    pending: &mut Option<Value>,
    queued: &mut Vec<Msg>,
) -> bool {
    while crate::away::is_away() {
        if !wait(line, crx, pending, queued, Duration::from_secs(1)) {
            return false;
        }
    }
    true
}

#[cfg(not(target_arch = "wasm32"))]
fn wait_until(
    line: &Line,
    crx: &Receiver<Cmd>,
    pending: &mut Option<Value>,
    queued: &mut Vec<Msg>,
    until: Instant,
) -> bool {
    loop {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return true;
        }
        match crx.recv_timeout(left) {
            Ok(Cmd::Push(v)) => *pending = Some(v),
            Ok(Cmd::Send(m)) => {
                if let Some(e) = queue(queued, m) {
                    line.emit(e);
                }
            }
            // the bell of a connection that is over
            Ok(Cmd::Readable(_)) => {}
            // asked again once connected
            Ok(Cmd::Known(_)) => {}
            Ok(Cmd::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => return false,
            Err(mpsc::RecvTimeoutError::Timeout) => return true,
        }
    }
}

#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) enum End {
    Stop,
    /// the app went away (away.rs): hang up until it is back
    Away,
    Lost(String),
    Refused(String),
    Gone(String),
}

#[allow(clippy::too_many_arguments)]
#[cfg(not(target_arch = "wasm32"))]
fn run(
    addr: String,
    mut sign_in: SignIn,
    mut known: Option<Known>,
    crx: Receiver<Cmd>,
    ring: Sender<Cmd>,
    etx: Sender<Event>,
    wake: Wake,
    answer: KnownSlot,
) {
    let line = Line {
        tx: etx,
        wake,
        told: Default::default(),
        known: answer,
    };
    let mut pending: Option<Value> = None;
    let mut queued: Vec<Msg> = vec![];
    let mut tries: u64 = 0;
    // what the server had of the team's copy when the last connection
    // ended (or the watcher's copy, `resume`): the next one asks for only
    // what changed since
    line.emit(Event::Status(Status::Connecting));
    loop {
        // away: no connection until the app is back
        if crate::away::is_away() && !wait_back(&line, &crx, &mut pending, &mut queued) {
            return;
        }
        let end = match connect(&addr) {
            Ok(mut ws) => {
                let end = session(
                    &mut ws,
                    &line,
                    &crx,
                    &ring,
                    &mut sign_in,
                    &mut pending,
                    &mut queued,
                    &mut tries,
                    &mut known,
                );
                let _ = ws.close(None);
                let _ = ws.flush();
                // what was waiting to go and is only about this moment
                // (typing, a pointer) is over; requests wait for the next
                queued.retain(|m| m.waits_for_connection());
                end
            }
            Err(e) => e,
        };
        let gave_up = match end {
            End::Stop => return,
            End::Away => {
                // straight back once the app is (wait_back at the top)
                tries = 0;
                continue;
            }
            End::Refused(why) => Some(Status::Refused(why)),
            End::Gone(why) => Some(Status::Gone(why)),
            End::Lost(why) => {
                if !line.emit(Event::Status(Status::Reconnecting(why))) {
                    return;
                }
                None
            }
        };
        if let Some(status) = gave_up {
            line.emit(Event::Status(status));
            // stay until the app lets go, so it can read the status
            while let Ok(c) = crx.recv() {
                if matches!(c, Cmd::Stop) {
                    return;
                }
            }
            return;
        }
        // about 1, 2, 4, 8... seconds, up to a minute
        tries += 1;
        if !wait(
            &line,
            &crx,
            &mut pending,
            &mut queued,
            retry_wait(tries, luck()),
        ) {
            return;
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn session(
    ws: &mut WebSocket<Conn>,
    line: &Line,
    crx: &Receiver<Cmd>,
    ring: &Sender<Cmd>,
    sign_in: &mut SignIn,
    pending: &mut Option<Value>,
    queued: &mut Vec<Msg>,
    tries: &mut u64,
    known: &mut Option<Known>,
) -> End {
    let bell = match Bell::start(ws.get_ref(), ring.clone(), Cmd::Readable) {
        Ok(b) => b,
        Err(e) => return End::Lost(e.to_string()),
    };
    sign_in.have = known
        .as_ref()
        .filter(|_| !sign_in.full_copies)
        .map(|k| Have {
            epoch: k.epoch,
            rev: k.rev,
        });
    let hello = Msg::from(&*sign_in);
    if let Err(e) = send(ws, &hello) {
        return End::Lost(e);
    }
    let mut st = Synced {
        known: known.take(),
        ..Default::default()
    };
    let end = session_on(ws, line, crx, &bell, sign_in, pending, queued, &mut st);
    // what the server had when this connection ended, for the next one
    *known = st.known_now();
    if st
        .welcomed_at
        .is_some_and(|t| t.elapsed() >= Duration::from_secs(STEADY_SECS))
    {
        *tries = 0;
    }
    end
}

#[allow(clippy::too_many_arguments)]
#[cfg(not(target_arch = "wasm32"))]
fn session_on(
    ws: &mut WebSocket<Conn>,
    line: &Line,
    crx: &Receiver<Cmd>,
    bell: &Bell,
    sign_in: &mut SignIn,
    pending: &mut Option<Value>,
    queued: &mut Vec<Msg>,
    st: &mut Synced,
) -> End {
    let mut last_heard = Instant::now();
    let mut last_ping = Instant::now();
    // the app let go: what it pushed or sent just before still goes, then the
    // connection closes (logging out or quitting right after a change)
    let mut stopping = false;
    // the server may have sent something not read yet (the bell rang)
    let mut readable = true;
    loop {
        // with nothing to read or send: sleep until the server or the app
        // has something, or a ping is due
        let to_send = st.welcomed && (pending.is_some() || !queued.is_empty());
        let mut first = None;
        if !readable && !to_send {
            let due = (last_ping + Duration::from_secs(PING_SECS))
                .min(last_heard + Duration::from_secs(SILENT_SECS));
            match crx.recv_timeout(due.saturating_duration_since(Instant::now())) {
                Ok(c) => first = Some(c),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => stopping = true,
            }
        }
        let mut next = first;
        while !stopping {
            let c = match next.take() {
                Some(c) => c,
                None => match crx.try_recv() {
                    Ok(c) => c,
                    Err(TryRecvError::Disconnected) => {
                        stopping = true;
                        break;
                    }
                    Err(TryRecvError::Empty) => break,
                },
            };
            match c {
                Cmd::Push(v) => *pending = Some(v),
                Cmd::Send(m) if st.welcomed => queued.push(m),
                Cmd::Send(m) => {
                    if let Some(e) = queue(queued, m) {
                        line.emit(e);
                    }
                }
                Cmd::Stop => stopping = true,
                Cmd::Readable(id) if id == bell.id && !readable => {
                    readable = true;
                    bell.reading();
                }
                // an old bell's, or rung twice
                Cmd::Readable(_) => {}
                Cmd::Known(seen) => {
                    if seen == line.told.get() {
                        if let Some(known) = st.known_here() {
                            *line.known.lock().unwrap_or_else(|e| e.into_inner()) =
                                Some((seen, known));
                            (line.wake)();
                        }
                    }
                }
            }
        }
        if stopping && !st.welcomed {
            return End::Stop;
        }
        if st.welcomed {
            // the copy first, so a conversation made a moment ago is on the
            // server before a call_join for it
            if let Some(v) = pending.take() {
                let push = match st.summary.as_mut() {
                    // only what the server doesn't have yet (nothing: no push)
                    Some(s) => wb_sync::delta(s, &v).inspect(|d| s.absorb(d)),
                    None => {
                        if st.deltas {
                            st.summary = Some(wb_sync::Summary::of(&v));
                        }
                        Some(v)
                    }
                };
                if let Some(data) = push {
                    if let Err(e) = send(ws, &Msg::Push { data }) {
                        return End::Lost(e);
                    }
                }
            }
            while !queued.is_empty() {
                let m = queued.remove(0);
                if let Err(e) = send(ws, &m) {
                    if let Some(ev) = send_failed(m, queued) {
                        line.emit(ev);
                    }
                    return End::Lost(e);
                }
            }
        }
        if stopping {
            return End::Stop;
        }
        // (after sending what was waiting: the last changes go up first)
        if crate::away::is_away() {
            return End::Away;
        }
        if last_ping.elapsed() >= Duration::from_secs(PING_SECS) {
            last_ping = Instant::now();
            if let Err(e) = send(ws, &Msg::Ping) {
                return End::Lost(e);
            }
        }
        if last_heard.elapsed() >= Duration::from_secs(SILENT_SECS) {
            return End::Lost("The server stopped answering.".into());
        }
        if !readable {
            continue;
        }
        let res: Result<(), End> = match ws.read() {
            Ok(Message::Text(t)) => {
                last_heard = Instant::now();
                on_server_msg(
                    Msg::parse(t.as_str()),
                    &mut |m| send(ws, m),
                    line,
                    sign_in,
                    st,
                )
            }
            Ok(Message::Close(_)) => Err(End::Lost("The server closed the connection.".into())),
            Ok(_) => {
                last_heard = Instant::now();
                Ok(())
            }
            // nothing more there for now: the bell waits for the next
            Err(tungstenite::Error::Io(e))
                if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) =>
            {
                readable = false;
                bell.idle();
                Ok(())
            }
            Err(e) => Err(End::Lost(e.to_string())),
        };
        if let Err(end) = res {
            return end;
        }
    }
}

/// Send a message to the server.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn send(ws: &mut WebSocket<Conn>, m: &Msg) -> Result<(), String> {
    ws.send(Message::text(m.to_json()))
        .map_err(|e| e.to_string())
}

/// What a session knows of the server.
#[derive(Default)]
struct Synced {
    welcomed: bool,
    /// when the welcome came (see `STEADY_SECS`)
    welcomed_at: Option<Instant>,
    /// what the server has of our copy, when it takes deltas (else None)
    summary: Option<wb_sync::Summary>,
    deltas: bool,
    rev: u64,
    /// this run of the server (`Welcome::epoch`)
    epoch: Option<u64>,
    /// what the server has sent of the team's copy: `summary` without our
    /// pushes, which may not have reached it when the connection broke
    server: Option<wb_sync::Summary>,
    /// what the last connection left (`Known`), until the welcome
    known: Option<Known>,
}

/// The team's copy as a server had sent it when a connection ended: a
/// reconnect to the same run of it asks for only what changed since.
/// A following watcher leaves one with its copy (`Client::resume`).
#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Known {
    pub(crate) epoch: u64,
    pub(crate) rev: u64,
    pub(crate) server: wb_sync::Summary,
}

impl std::fmt::Debug for Known {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Known")
            .field("epoch", &self.epoch)
            .field("rev", &self.rev)
            .finish_non_exhaustive()
    }
}

impl Known {
    /// The revision of the copy it stands for.
    pub fn rev(&self) -> u64 {
        self.rev
    }
}

impl Synced {
    /// What this connection leaves for the next (`Known`): nothing before a
    /// welcome from a server that tells its run, or without deltas, or
    /// while a revision is missing (`server` is None then).
    fn known_now(&mut self) -> Option<Known> {
        if !self.welcomed {
            return self.known.take();
        }
        Some(Known {
            epoch: self.epoch?,
            rev: self.rev,
            server: self.server.take().filter(|_| self.deltas)?,
        })
    }

    /// `known_now` without ending the connection: a copy of it.
    fn known_here(&self) -> Option<Known> {
        if !self.welcomed || !self.deltas {
            return None;
        }
        Some(Known {
            epoch: self.epoch?,
            rev: self.rev,
            server: self.server.clone()?,
        })
    }

    /// The server sent a whole copy (welcome, update).
    fn whole(&mut self, data: &Value) {
        if self.deltas {
            let s = wb_sync::Summary::of(data);
            self.server = Some(s.clone());
            self.summary = Some(s);
        } else {
            self.server = None;
            self.summary = None;
        }
    }
}

/// Act on a message from the server: tell the app, answer it, or end the
/// session.
fn on_server_msg(
    m: Option<Msg>,
    // sends a message to the server
    out: &mut dyn FnMut(&Msg) -> Result<(), String>,
    line: &Line,
    sign_in: &mut SignIn,
    st: &mut Synced,
) -> Result<(), End> {
    let emit = |e: Event| -> Result<(), End> {
        // an app that let go of the connection doesn't hear it, but this goes
        // on: its Stop is waiting behind the last changes, which are sent
        // first (ending here lost what was written right before logging out)
        line.emit(e);
        Ok(())
    };
    match m {
        Some(Msg::Welcome {
            tag,
            snapshot,
            rev: r,
            member,
            role,
            token,
            email,
            hidden,
            deltas: server_deltas,
            epoch,
            since,
            part,
        }) => {
            st.deltas = server_deltas && !sign_in.full_copies;
            st.rev = r;
            st.epoch = epoch;
            let known = st.known.take();
            // only what changed since the copy we had: what the server had
            // then, with that
            let mut part = part;
            let caught_up = match (since, &part, known) {
                (Some(since), Some(p), Some(k))
                    if st.deltas && since == k.rev && epoch == Some(k.epoch) =>
                {
                    let mut s = k.server;
                    s.absorb(p);
                    st.server = Some(s.clone());
                    st.summary = Some(s);
                    true
                }
                _ => false,
            };
            if !caught_up {
                match &snapshot {
                    Some(data) => st.whole(data),
                    None => {
                        st.server = None;
                        st.summary = None;
                    }
                }
                if since.is_some() {
                    // a part for a copy this connection didn't ask about:
                    // the whole copy instead
                    part = None;
                    out(&Msg::Resync).map_err(End::Lost)?;
                }
            }
            // sign in the same way next time: with the token, not the password
            sign_in.tag = Some(tag);
            if let Some(t) = &token {
                sign_in.token = Some(t.clone());
            }
            sign_in.forget_secrets();
            st.welcomed = true;
            st.welcomed_at = Some(Instant::now());
            emit(Event::Status(Status::Connected)).and_then(|_| {
                emit(Event::Welcome {
                    tag,
                    snapshot,
                    rev: r,
                    member,
                    role,
                    token,
                    email,
                    hidden,
                    part,
                })
            })
        }
        Some(Msg::Update {
            data,
            rev: r,
            hidden,
        }) => {
            st.whole(&data);
            st.rev = r;
            emit(Event::Update {
                data,
                rev: r,
                hidden,
            })
        }
        Some(Msg::Delta {
            data,
            rev: r,
            base,
            hidden,
        }) => {
            // a revision went missing: ask for the whole copy
            // (this part still merges fine meanwhile)
            let missing = base > st.rev;
            let asked = if missing {
                out(&Msg::Resync).map_err(End::Lost)
            } else {
                Ok(())
            };
            if missing {
                // what went missing isn't in what the server sent: until
                // the whole copy comes, the next connection mustn't say it
                // has this revision (the missing one would never come), so
                // it asks for the whole copy too (as watch.rs does)
                st.server = None;
            }
            if let Some(s) = st.summary.as_mut() {
                s.absorb(&data);
            }
            if let Some(s) = st.server.as_mut() {
                s.absorb(&data);
            }
            st.rev = st.rev.max(r);
            asked.and_then(|_| {
                emit(Event::Update {
                    data,
                    rev: r,
                    hidden,
                })
            })
        }
        Some(Msg::Invite {
            member,
            code,
            emailed,
            mail_error,
        }) => emit(Event::Invite {
            member,
            code,
            emailed,
            mail_error,
        }),
        Some(Msg::LinkCode { code, seconds }) => emit(Event::LinkCode { code, seconds }),
        Some(Msg::Account { email }) => emit(Event::Account(email)),
        Some(Msg::Access { people, role, .. }) => emit(Event::Access { people, role }),
        Some(Msg::CallToken {
            channel,
            url,
            token,
            record,
        }) => emit(Event::CallToken {
            channel,
            url,
            token,
            record,
        }),
        Some(Msg::Backups { backups }) => emit(Event::Backups(backups)),
        Some(Msg::Restored { name }) => emit(Event::Restored(name)),
        Some(Msg::Presence { online }) => emit(Event::Presence(online)),
        Some(Msg::Calls { calls }) => emit(Event::Calls(calls)),
        Some(Msg::Scheduled { items }) => emit(Event::Scheduled(items)),
        Some(Msg::Mine { data }) => emit(Event::Mine(data)),
        Some(Msg::MinePart { data }) => emit(Event::MinePart(data)),
        Some(Msg::IntegrationList { hooks, commands }) => {
            emit(Event::Integrations { hooks, commands })
        }
        Some(Msg::McpKeyList { keys, token }) => emit(Event::McpKeys { keys, token }),
        Some(Msg::Github { info }) => emit(Event::Github(info)),
        Some(Msg::GithubLink { url }) => emit(Event::GithubLink(url)),
        Some(Msg::CrashKept { id }) => emit(Event::CrashKept(id)),
        Some(Msg::CrashList { crashes }) => emit(Event::Crashes(crashes)),
        Some(Msg::CrashDetail { id, reports }) => emit(Event::CrashDetail { id, reports }),
        Some(Msg::AiReady { model }) => emit(Event::AiReady(model)),
        Some(Msg::AiOff) => emit(Event::AiOff),
        Some(Msg::AiKey { hint }) => emit(Event::AiKey(hint)),
        Some(Msg::AiText { id, text }) => emit(Event::AiText { id, text }),
        Some(Msg::AiDone { id, error }) => emit(Event::AiDone { id, error }),
        Some(Msg::Typing {
            channel,
            member: Some(member),
            thread,
        }) => emit(Event::Typing {
            channel,
            member,
            thread,
        }),
        Some(Msg::Here {
            member: Some(member),
            page,
            at,
            say,
        }) => emit(Event::Here {
            member,
            page,
            at,
            say,
        }),
        Some(Msg::Ping) => out(&Msg::Pong).map_err(End::Lost),
        Some(Msg::Error {
            message,
            code,
            channel,
            put_back,
            gone,
        }) => match code.as_deref() {
            Some(CODE_AUTH) if gone => Err(End::Gone(message)),
            Some(CODE_AUTH) => Err(End::Refused(message)),
            Some(CODE_DENIED) if put_back => emit(Event::PutBack(message)),
            Some(CODE_DENIED) => match channel {
                Some(channel) => emit(Event::CallDenied {
                    channel,
                    why: message,
                }),
                None => emit(Event::Denied(message)),
            },
            _ => Err(End::Lost(message)),
        },
        _ => Ok(()),
    }
}
