// The web app's line to the server: the browser's WebSocket, and a timer.
// A browser page has one thread and nothing in it may wait, so instead of a
// thread that sleeps on a socket (client.rs, watch.rs) the connection is a
// set of callbacks: the socket opened, a message came, it closed, the timer
// ticked.

use std::rc::Rc;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{CloseEvent, MessageEvent, WebSocket};

pub(crate) enum SockEvent {
    Open,
    Text(String),
    /// Closed, or never opened.
    Closed,
}

/// An open (or opening) WebSocket. Dropping it closes it and ends its
/// callbacks. Never dropped from inside its own callback: the connection
/// keeps one that is over until its next tick.
pub(crate) struct Sock {
    ws: WebSocket,
    _open: Closure<dyn FnMut()>,
    _text: Closure<dyn FnMut(MessageEvent)>,
    _closed: Closure<dyn FnMut(CloseEvent)>,
}

impl Sock {
    pub(crate) fn open(url: &str, on: Rc<dyn Fn(SockEvent)>) -> Result<Sock, String> {
        let ws = WebSocket::new(url).map_err(|_| format!("Can't connect to {}", url))?;
        let f = on.clone();
        let open = Closure::<dyn FnMut()>::new(move || f(SockEvent::Open));
        let f = on.clone();
        let text = Closure::<dyn FnMut(MessageEvent)>::new(move |e: MessageEvent| {
            if let Some(t) = e.data().as_string() {
                f(SockEvent::Text(t));
            }
        });
        let f = on;
        let closed = Closure::<dyn FnMut(CloseEvent)>::new(move |_| f(SockEvent::Closed));
        ws.set_onopen(Some(open.as_ref().unchecked_ref()));
        ws.set_onmessage(Some(text.as_ref().unchecked_ref()));
        ws.set_onclose(Some(closed.as_ref().unchecked_ref()));
        Ok(Sock {
            ws,
            _open: open,
            _text: text,
            _closed: closed,
        })
    }

    pub(crate) fn send(&self, m: &crate::Msg) -> Result<(), String> {
        if self.ws.ready_state() != WebSocket::OPEN {
            return Err("The connection is closed.".into());
        }
        self.ws
            .send_with_str(&m.to_json())
            .map_err(|_| "The connection is closed.".to_string())
    }
}

impl Drop for Sock {
    fn drop(&mut self) {
        self.ws.set_onopen(None);
        self.ws.set_onmessage(None);
        self.ws.set_onclose(None);
        // (what was sent before still goes out first)
        let _ = self.ws.close();
    }
}

/// Calls back every `ms` until dropped.
pub(crate) struct Ticker {
    id: Option<i32>,
    _f: Closure<dyn FnMut()>,
}

impl Ticker {
    pub(crate) fn every(ms: i32, f: impl FnMut() + 'static) -> Ticker {
        let f = Closure::<dyn FnMut()>::new(f);
        let id = web_sys::window().and_then(|w| {
            w.set_interval_with_callback_and_timeout_and_arguments_0(f.as_ref().unchecked_ref(), ms)
                .ok()
        });
        Ticker { id, _f: f }
    }
}

impl Drop for Ticker {
    fn drop(&mut self) {
        if let (Some(id), Some(w)) = (self.id, web_sys::window()) {
            w.clear_interval_with_handle(id);
        }
    }
}
