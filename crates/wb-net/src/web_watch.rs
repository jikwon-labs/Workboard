// The web app's watcher (see watch.rs for the same thing on a thread).

use super::*;
use crate::client::STEADY_SECS;
use crate::web::{Sock, SockEvent, Ticker};
use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::sync::mpsc;
use web_time::{Duration, Instant};

/// How long the browser may take to open the connection.
const DIAL_SECS: u64 = 15;

/// A watch connection. Dropping it hangs up.
pub struct Watcher {
    inner: Rc<RefCell<Inner>>,
    rx: Receiver<Watch>,
    held: Arc<Mutex<Held>>,
    _tick: Ticker,
}

struct Inner {
    me: Weak<RefCell<Inner>>,
    addr: String,
    sign_in: SignIn,
    line: Heard,
    tries: u32,
    push: Option<Msg>,
    sock: Option<Sock>,
    turn: u64,
    dead: Vec<Sock>,
    open: bool,
    watching: bool,
    watching_at: Option<Instant>,
    dialed_at: Instant,
    last_heard: Instant,
    last_ping: Instant,
    retry_at: Option<Instant>,
    over: bool,
}

/// How a connection ended.
enum Ended {
    /// try again after this many seconds (None: the usual backoff)
    Again(Option<u64>),
    /// for good, telling the app this
    Done(Watch),
}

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
        let (etx, rx) = mpsc::channel();
        let held = Arc::new(Mutex::new(Held::default()));
        let now = Instant::now();
        let inner = Rc::new_cyclic(|me| {
            RefCell::new(Inner {
                me: me.clone(),
                addr: addr.to_string(),
                sign_in: SignIn {
                    device: device.to_string(),
                    token: Some(token.to_string()),
                    app,
                    watch: true,
                    follow,
                    ..Default::default()
                },
                line: Heard {
                    tx: etx,
                    wake,
                    held: held.clone(),
                },
                tries: 0,
                push: None,
                sock: None,
                turn: 0,
                dead: vec![],
                open: false,
                watching: false,
                watching_at: None,
                dialed_at: now,
                last_heard: now,
                last_ping: now,
                retry_at: None,
                over: false,
            })
        });
        inner.borrow_mut().dial();
        let weak = Rc::downgrade(&inner);
        let tick = Ticker::every(1000, move || {
            if let Some(i) = weak.upgrade() {
                if let Ok(mut i) = i.try_borrow_mut() {
                    i.tick();
                }
            }
        });
        Watcher {
            inner,
            rx,
            held,
            _tick: tick,
        }
    }

    /// The team's copy a following watcher has (None before it came, from
    /// a server from before `follow`, or once taken), with the changes after
    /// it. Taking it ends the keeping: the workspace opens with it.
    pub fn take_copy(&self) -> Option<Caught> {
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
        let mut parts = vec![unshare(base)];
        parts.extend(std::mem::take(&mut h.parts).into_iter().map(unshare));
        Some(Caught {
            parts,
            hidden: std::mem::take(&mut h.hidden),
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
        let mut i = self.inner.borrow_mut();
        if i.watching && i.say(&msg).is_err() {
            i.ended(Ended::Again(None));
        }
        i.push = Some(msg);
    }

    /// Everything heard since the last call.
    pub fn events(&self) -> Vec<Watch> {
        self.rx.try_iter().collect()
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        if let Ok(mut i) = self.inner.try_borrow_mut() {
            i.over = true;
            i.sock = None;
            i.dead.clear();
        }
    }
}

impl Inner {
    fn dial(&mut self) {
        self.retry_at = None;
        if crate::away::is_away() {
            self.retry_at = Some(Instant::now() + Duration::from_secs(1));
            return;
        }
        let Ok((_, _, url)) = server_url(&self.addr) else {
            return self.ended(Ended::Again(None));
        };
        self.turn += 1;
        let turn = self.turn;
        let me = self.me.clone();
        let on = Rc::new(move |e: SockEvent| {
            let Some(i) = me.upgrade() else { return };
            let Ok(mut i) = i.try_borrow_mut() else {
                return;
            };
            if i.turn == turn {
                i.heard(e);
            }
        });
        self.open = false;
        self.watching = false;
        self.watching_at = None;
        self.dialed_at = Instant::now();
        match Sock::open(&url, on) {
            Ok(s) => self.sock = Some(s),
            Err(_) => self.ended(Ended::Again(None)),
        }
    }

    fn say(&self, m: &Msg) -> Result<(), String> {
        match self.sock.as_ref() {
            Some(s) => s.send(m),
            None => Err("The connection is closed.".into()),
        }
    }

    fn heard(&mut self, e: SockEvent) {
        let text = match e {
            SockEvent::Open => {
                self.open = true;
                self.last_heard = Instant::now();
                self.last_ping = Instant::now();
                if self.say(&Msg::from(&self.sign_in)).is_err() {
                    self.ended(Ended::Again(None));
                }
                return;
            }
            SockEvent::Closed => return self.ended(Ended::Again(None)),
            SockEvent::Text(t) => t,
        };
        self.last_heard = Instant::now();
        let end = match Msg::parse(&text) {
            Some(Msg::Watching { epoch }) => {
                self.watching = true;
                self.watching_at = Some(Instant::now());
                if epoch.is_some() {
                    let mut h = self.line.held();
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
                let sent = match self.push.as_ref() {
                    Some(m) => self.say(m),
                    None => Ok(()),
                };
                self.line.emit(Watch::Started);
                sent.is_err().then_some(Ended::Again(None))
            }
            // a server from before watch connections: it sent the whole copy
            Some(Msg::Welcome { .. }) => Some(Ended::Again(Some(OLD_SERVER_SECS))),
            // following: the team's copy, then its changes
            Some(Msg::Update { data, rev, hidden }) if self.watching => {
                whole_copy(&self.line.held, data, rev, hidden);
                None
            }
            Some(Msg::Delta {
                data,
                rev,
                base,
                hidden,
            }) if self.watching => {
                let followed = take_part(&self.line.held, data, rev, base, hidden);
                // a revision went missing: the whole copy again
                (!followed && self.say(&Msg::Resync).is_err()).then_some(Ended::Again(None))
            }
            Some(Msg::Note {
                title,
                body,
                channel,
                parent,
            }) => {
                self.line.emit(Watch::Note {
                    title,
                    body,
                    channel,
                    parent,
                });
                None
            }
            Some(Msg::Ping) => self.say(&Msg::Pong).is_err().then_some(Ended::Again(None)),
            Some(Msg::Error {
                message,
                code,
                gone,
                ..
            }) if code.as_deref() == Some(CODE_AUTH) => Some(Ended::Done(if gone {
                Watch::Gone(message)
            } else {
                Watch::Refused(message)
            })),
            Some(Msg::Error { .. }) => Some(Ended::Again(None)),
            _ => None,
        };
        if let Some(end) = end {
            self.ended(end);
        }
    }

    fn ended(&mut self, end: Ended) {
        // the waits between tries start over only once it stayed up a while
        if self
            .watching_at
            .is_some_and(|t| t.elapsed() >= Duration::from_secs(STEADY_SECS))
        {
            self.tries = 0;
        }
        self.open = false;
        self.watching = false;
        self.watching_at = None;
        if let Some(s) = self.sock.take() {
            self.dead.push(s);
        }
        self.turn += 1;
        let secs = match end {
            Ended::Done(w) => {
                self.over = true;
                self.line.emit(w);
                return;
            }
            Ended::Again(Some(s)) => s,
            Ended::Again(None) => {
                self.tries = self.tries.saturating_add(1);
                (1u64 << self.tries.min(6)).min(MAX_BACKOFF_SECS)
            }
        };
        self.retry_at = Some(Instant::now() + Duration::from_secs(secs));
    }

    fn tick(&mut self) {
        self.dead.clear();
        if self.over {
            return;
        }
        if self.sock.is_none() {
            if self.retry_at.is_some_and(|t| Instant::now() >= t) {
                self.dial();
            }
            return;
        }
        if !self.open {
            if self.dialed_at.elapsed() >= Duration::from_secs(DIAL_SECS) {
                self.ended(Ended::Again(None));
            }
            return;
        }
        if crate::away::is_away() {
            // straight back once the app is
            self.tries = 0;
            return self.ended(Ended::Again(Some(0)));
        }
        if self.watching && self.last_ping.elapsed() >= Duration::from_secs(PING_SECS) {
            self.last_ping = Instant::now();
            if self.say(&Msg::Ping).is_err() {
                return self.ended(Ended::Again(None));
            }
        }
        if self.last_heard.elapsed() >= Duration::from_secs(SILENT_SECS) {
            self.ended(Ended::Again(None));
        }
    }
}
