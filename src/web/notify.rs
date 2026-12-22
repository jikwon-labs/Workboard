//! Notifications in a browser: its own banners (asked for the first time
//! one is needed), the unread count by the tab's name, and a short chime.
//! The browser's side is web/media.js. A closed tab gets nothing: there is
//! no push to a browser yet.

use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = WbMedia, js_name = setWake)]
    fn set_wake(f: &js_sys::Function);
    #[wasm_bindgen(js_namespace = WbMedia)]
    fn notify(title: &str, body: &str, target: &str, sound: bool);
    #[wasm_bindgen(js_namespace = WbMedia, js_name = askNotify)]
    fn ask_notify();
    #[wasm_bindgen(js_namespace = WbMedia, js_name = notifyState)]
    fn notify_state() -> String;
    #[wasm_bindgen(js_namespace = WbMedia, js_name = takeClicked)]
    fn take_clicked_js() -> js_sys::Array;
    #[wasm_bindgen(js_namespace = WbMedia)]
    fn badge(label: &str);
    #[wasm_bindgen(js_namespace = WbMedia)]
    fn ding();
}

/// Redraw when the browser has news for the app (a banner was clicked).
pub fn start() {
    let wake = Closure::<dyn FnMut()>::new(super::repaint);
    set_wake(wake.as_ref().unchecked_ref());
    wake.forget();
}

pub fn post(title: &str, body: &str, target: &str, sound: bool) {
    notify(title, body, target, sound);
}

/// Have the browser ask whether this page may show banners (it asks only
/// when it hasn't been answered yet).
pub fn ask() {
    ask_notify();
}

/// Whether the browser shows banners for this page: Some(false) when the
/// person said no (or the browser has none), None when not asked yet.
pub fn allowed() -> Option<bool> {
    match notify_state().as_str() {
        "granted" => Some(true),
        "default" => None,
        _ => Some(false),
    }
}

/// What the banners clicked are about. A link the page (or a second tab)
/// was opened with comes the same way and goes on with the other links.
pub fn take_clicked() -> Vec<String> {
    let (links, targets): (Vec<String>, Vec<String>) = take_clicked_js()
        .iter()
        .filter_map(|t| t.as_string())
        .partition(|t| t.contains("://"));
    links.into_iter().for_each(crate::links::arrived);
    targets
}

pub fn set_badge(label: &str) {
    badge(label);
}

pub fn play_sound() {
    ding();
}
