// The web app's connection (see client.rs for the same thing on a thread):
// signs in, keeps the line alive, sends what the app queues and hands back
// what the server says, all from the browser's callbacks.

use super::*;
use crate::web::{Sock, SockEvent, Ticker};
use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::sync::mpsc::{self, Receiver};

/// How long the browser may take to open the connection.
const DIAL_SECS: u64 = 15;

/// The app's connection. Dropping it closes the connection.
pub struct Client {
    inner: Rc<RefCell<Inner>>,
    rx: Receiver<Event>,
    known: KnownSlot,
    _tick: Ticker,
}

struct Inner {
    me: Weak<RefCell<Inner>>,
    addr: String,
    sign_in: SignIn,
    known: Option<Known>,
    line: Line,
    pending: Option<Value>,
    queued: Vec<Msg>,
    tries: u64,
    /// the connection (opening or open), and which one it is: a callback
    /// of an older one is ignored
    sock: Option<Sock>,
    turn: u64,
    /// ones that are over, dropped at the next tick (never inside their
    /// own callback)
    dead: Vec<Sock>,
    /// the hello went out
    open: bool,
    st: Synced,
    dialed_at: Instant,
    last_heard: Instant,
    last_ping: Instant,
    /// when to try again
    retry_at: Option<Instant>,
    /// refused or gone: not trying again
    over: bool,
}

impl Client {
    /// Start connecting. `wake` is called after each event so the window
    /// can redraw. Reconnects by itself until dropped or refused.
    pub fn start(addr: &str, sign_in: SignIn, wake: Wake) -> Client {
        Client::start_from(addr, sign_in, None, wake)
    }

    /// `start`, for a workspace whose team copy came from its watcher
    /// (`Watcher::take_copy`).
    pub fn resume(addr: &str, sign_in: SignIn, known: Known, wake: Wake) -> Client {
        Client::start_from(addr, sign_in, Some(known), wake)
    }

    fn start_from(addr: &str, sign_in: SignIn, known: Option<Known>, wake: Wake) -> Client {
        let (etx, rx) = mpsc::channel();
        let slot = KnownSlot::default();
        let now = Instant::now();
        let inner = Rc::new_cyclic(|me| {
            RefCell::new(Inner {
                me: me.clone(),
                addr: addr.to_string(),
                sign_in,
                known,
                line: Line {
                    tx: etx,
                    wake,
                    told: Default::default(),
                    known: slot.clone(),
                },
                pending: None,
                queued: vec![],
                tries: 0,
                sock: None,
                turn: 0,
                dead: vec![],
                open: false,
                st: Synced::default(),
                dialed_at: now,
                last_heard: now,
                last_ping: now,
                retry_at: None,
                over: false,
            })
        });
        {
            let mut i = inner.borrow_mut();
            i.line.emit(Event::Status(Status::Connecting));
            i.dial();
        }
        let weak = Rc::downgrade(&inner);
        let tick = Ticker::every(500, move || {
            if let Some(i) = weak.upgrade() {
                // (the app is in the middle of a call: the next tick)
                if let Ok(mut i) = i.try_borrow_mut() {
                    i.tick();
                }
            }
        });
        Client {
            inner,
            rx,
            known: slot,
            _tick: tick,
        }
    }

    /// Ask for the team's copy as the server has sent it (`take_known`).
    pub fn known(&self, seen: u64) {
        let i = self.inner.borrow();
        if i.open && seen == i.line.told.get() {
            if let Some(known) = i.st.known_here() {
                *i.line.known.lock().unwrap_or_else(|e| e.into_inner()) = Some((seen, known));
                (i.line.wake)();
            }
        }
    }

    /// The answer to `known`, once it came.
    pub fn take_known(&self) -> Option<(u64, Known)> {
        self.known.lock().unwrap_or_else(|e| e.into_inner()).take()
    }

    /// Send our whole shared copy (sent once connected if not yet).
    pub fn push(&self, data: Value) {
        let mut i = self.inner.borrow_mut();
        i.pending = Some(data);
        i.flush();
    }

    /// Send a request. While (re)connecting it waits and goes once the
    /// server lets this browser in.
    pub fn send(&self, msg: Msg) {
        let mut i = self.inner.borrow_mut();
        if i.open && i.st.welcomed {
            i.queued.push(msg);
        } else if let Some(e) = queue(&mut i.queued, msg) {
            i.line.emit(e);
        }
        i.flush();
    }

    /// Everything that happened since the last call.
    pub fn events(&self) -> Vec<Event> {
        self.rx.try_iter().collect()
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        // what was pushed or sent just before still goes; dropping the
        // socket closes it after that
        if let Ok(mut i) = self.inner.try_borrow_mut() {
            i.flush();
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
        let url = match server_url(&self.addr) {
            Ok((_, _, url)) => url,
            Err(e) => return self.ended(End::Lost(e)),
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
        self.dialed_at = Instant::now();
        match Sock::open(&url, on) {
            Ok(s) => self.sock = Some(s),
            Err(e) => self.ended(End::Lost(e)),
        }
    }

    fn heard(&mut self, e: SockEvent) {
        match e {
            SockEvent::Open => {
                self.sign_in.have = self
                    .known
                    .as_ref()
                    .filter(|_| !self.sign_in.full_copies)
                    .map(|k| Have {
                        epoch: k.epoch,
                        rev: k.rev,
                    });
                let hello = Msg::from(&self.sign_in);
                self.st = Synced {
                    known: self.known.take(),
                    ..Default::default()
                };
                self.open = true;
                self.last_heard = Instant::now();
                self.last_ping = Instant::now();
                if let Err(e) = self.say(&hello) {
                    self.ended(End::Lost(e));
                }
            }
            SockEvent::Text(t) => {
                self.last_heard = Instant::now();
                let Some(sock) = self.sock.as_ref() else {
                    return;
                };
                let res = on_server_msg(
                    Msg::parse(&t),
                    &mut |m| sock.send(m),
                    &self.line,
                    &mut self.sign_in,
                    &mut self.st,
                );
                match res {
                    Ok(()) => self.flush(),
                    Err(end) => self.ended(end),
                }
            }
            SockEvent::Closed => {
                let why = if self.open {
                    "The server closed the connection.".to_string()
                } else {
                    self.unreachable()
                };
                self.ended(End::Lost(why));
            }
        }
    }

    fn unreachable(&self) -> String {
        match server_url(&self.addr) {
            Ok((host, port, _)) => format!("Can't reach {}:{}", host, port),
            Err(e) => e,
        }
    }

    fn say(&self, m: &Msg) -> Result<(), String> {
        match self.sock.as_ref() {
            Some(s) => s.send(m),
            None => Err("The connection is closed.".into()),
        }
    }

    /// Send what is waiting, once the server let us in.
    fn flush(&mut self) {
        if !self.open || !self.st.welcomed || self.sock.is_none() {
            return;
        }
        // the copy first, so a conversation made a moment ago is on the
        // server before a call_join for it
        if let Some(v) = self.pending.take() {
            let push = match self.st.summary.as_mut() {
                Some(s) => wb_sync::delta(s, &v).inspect(|d| s.absorb(d)),
                None => {
                    if self.st.deltas {
                        self.st.summary = Some(wb_sync::Summary::of(&v));
                    }
                    Some(v)
                }
            };
            if let Some(data) = push {
                if let Err(e) = self.say(&Msg::Push { data }) {
                    return self.ended(End::Lost(e));
                }
            }
        }
        while !self.queued.is_empty() {
            let m = self.queued.remove(0);
            if let Err(e) = self.say(&m) {
                if let Some(ev) = send_failed(m, &mut self.queued) {
                    self.line.emit(ev);
                }
                return self.ended(End::Lost(e));
            }
        }
    }

    /// The connection (or the try to make one) ended.
    fn ended(&mut self, end: End) {
        if self.open {
            // what the server had when this connection ended, for the next
            self.known = self.st.known_now();
            if self
                .st
                .welcomed_at
                .is_some_and(|t| t.elapsed() >= Duration::from_secs(STEADY_SECS))
            {
                self.tries = 0;
            }
            // what was waiting to go and is only about this moment is over
            self.queued.retain(|m| m.waits_for_connection());
        }
        self.open = false;
        self.st = Synced::default();
        // (this may be its own callback: dropped at the next tick)
        if let Some(s) = self.sock.take() {
            self.dead.push(s);
        }
        self.turn += 1;
        match end {
            End::Stop => self.over = true,
            End::Away => {
                self.tries = 0;
                self.retry_at = Some(Instant::now());
            }
            End::Refused(why) => {
                self.over = true;
                self.line.emit(Event::Status(Status::Refused(why)));
            }
            End::Gone(why) => {
                self.over = true;
                self.line.emit(Event::Status(Status::Gone(why)));
            }
            End::Lost(why) => {
                self.line.emit(Event::Status(Status::Reconnecting(why)));
                // about 1, 2, 4, 8... seconds, up to a minute
                self.tries += 1;
                self.retry_at = Some(Instant::now() + retry_wait(self.tries, luck()));
            }
        }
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
                let why = self.unreachable();
                self.ended(End::Lost(why));
            }
            return;
        }
        if crate::away::is_away() {
            return self.ended(End::Away);
        }
        if self.last_ping.elapsed() >= Duration::from_secs(PING_SECS) {
            self.last_ping = Instant::now();
            if let Err(e) = self.say(&Msg::Ping) {
                return self.ended(End::Lost(e));
            }
        }
        if self.last_heard.elapsed() >= Duration::from_secs(SILENT_SECS) {
            self.ended(End::Lost("The server stopped answering.".into()));
        }
    }
}
