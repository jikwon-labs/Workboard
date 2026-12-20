//! Files that come into the page from outside it: chosen in the browser's
//! file dialog, pasted, or dropped on the window. The app works with files
//! by path, so each is copied into the app's own (in-memory) files first.

use crate::media::Pasted;
use crate::os::PickKind;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;

thread_local! {
    /// what the file dialog gave, once it has closed
    static PICKED: RefCell<Option<Vec<PathBuf>>> = const { RefCell::new(None) };
    /// a pasted picture or files, read and waiting for the next frame
    static ARRIVED: RefCell<Option<Pasted>> = const { RefCell::new(None) };
    /// the same, for the frame that saw it arrive
    static READY: RefCell<Option<Pasted>> = const { RefCell::new(None) };
    static SEQ: Cell<u32> = const { Cell::new(0) };
}

/// Where files from outside are copied (not kept between visits).
fn inbox() -> PathBuf {
    crate::os::temp_dir().join("in")
}

/// A copy of these bytes among the app's files, under `name`.
fn keep(name: &str, bytes: &[u8]) -> Option<PathBuf> {
    let n = SEQ.with(|s| {
        s.set(s.get() + 1);
        s.get()
    });
    // (a name is one part of a path)
    let name: String = name
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\' | '\0') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let name = if name.trim().is_empty() {
        "file".to_string()
    } else {
        name
    };
    let dir = inbox().join(n.to_string());
    wb_fs::create_dir_all(&dir).ok()?;
    let path = dir.join(name);
    wb_fs::write(&path, bytes).ok()?;
    Some(path)
}

async fn bytes_of(file: &web_sys::File) -> Option<Vec<u8>> {
    let buf = wasm_bindgen_futures::JsFuture::from(file.array_buffer())
        .await
        .ok()?;
    Some(js_sys::Uint8Array::new(&buf).to_vec())
}

fn files_of(list: Option<web_sys::FileList>) -> Vec<web_sys::File> {
    let Some(list) = list else {
        return Vec::new();
    };
    (0..list.length()).filter_map(|i| list.get(i)).collect()
}

/// Open the browser's file dialog; its choice comes from `take_picked`.
pub fn start_pick(kind: PickKind) {
    let Some(document) = web_sys::window().and_then(|w| w.document()) else {
        return give_picked(Vec::new());
    };
    let Some(input) = document
        .create_element("input")
        .ok()
        .and_then(|e| e.dyn_into::<web_sys::HtmlInputElement>().ok())
    else {
        return give_picked(Vec::new());
    };
    input.set_type("file");
    match kind {
        PickKind::Files => input.set_multiple(true),
        PickKind::Picture => input.set_accept(
            &crate::media::PHOTO_EXTS
                .iter()
                .map(|e| format!(".{e}"))
                .collect::<Vec<_>>()
                .join(","),
        ),
        PickKind::Zip => input.set_accept(".zip"),
    }
    let _ = input.style().set_property("display", "none");
    if let Some(body) = document.body() {
        let _ = body.append_child(&input);
    }
    let chosen = {
        let input = input.clone();
        Closure::once_into_js(move || {
            let files = files_of(input.files());
            input.remove();
            wasm_bindgen_futures::spawn_local(async move {
                let mut paths = Vec::new();
                for f in files {
                    if let Some(bytes) = bytes_of(&f).await {
                        paths.extend(keep(&f.name(), &bytes));
                    }
                }
                give_picked(paths);
            });
        })
    };
    let cancelled = {
        let input = input.clone();
        Closure::once_into_js(move || {
            input.remove();
            give_picked(Vec::new());
        })
    };
    let _ = input.add_event_listener_with_callback("change", chosen.unchecked_ref());
    let _ = input.add_event_listener_with_callback("cancel", cancelled.unchecked_ref());
    input.click();
}

fn give_picked(paths: Vec<PathBuf>) {
    PICKED.with(|p| *p.borrow_mut() = Some(paths));
    super::repaint();
}

/// What the file dialog gave, once (empty when it was cancelled). None
/// while it is open.
pub fn take_picked() -> Option<Vec<PathBuf>> {
    PICKED.with(|p| p.borrow_mut().take())
}

/// Whether a pasted file is a picture that was on the clipboard as a
/// picture (a screenshot, "Copy image"): browsers hand it over as a file
/// they name image.png.
fn is_bitmap(f: &web_sys::File) -> bool {
    f.type_() == "image/png" && f.name() == "image.png"
}

/// Listen for pastes that carry a picture or files. The browser gives
/// their bytes a moment later, so they reach the app in a later frame
/// (`paste_arrived`). A paste of text is left to egui; as on the Mac, a
/// picture that comes with text loses to the text, and files copied in
/// the file manager win over their names.
pub fn watch_paste() {
    let Some(window) = web_sys::window() else {
        return;
    };
    let on_paste = Closure::<dyn FnMut(web_sys::ClipboardEvent)>::new(
        move |event: web_sys::ClipboardEvent| {
            let Some(data) = event.clipboard_data() else {
                return;
            };
            let files = files_of(data.files());
            if files.is_empty() {
                return;
            }
            let text = data.get_data("text").unwrap_or_default();
            let bitmaps = files.iter().all(is_bitmap);
            if bitmaps && !text.trim().is_empty() {
                return;
            }
            // ours: egui doesn't paste the files' names as text
            event.prevent_default();
            event.stop_immediate_propagation();
            wasm_bindgen_futures::spawn_local(async move {
                let mut pasted = Pasted::default();
                if bitmaps {
                    if let Some(f) = files.first() {
                        pasted.png = bytes_of(f).await;
                    }
                } else {
                    for f in &files {
                        if let Some(bytes) = bytes_of(f).await {
                            pasted.files.extend(keep(&f.name(), &bytes));
                        }
                    }
                }
                if pasted.png.is_some() || !pasted.files.is_empty() {
                    ARRIVED.with(|a| *a.borrow_mut() = Some(pasted));
                    super::repaint();
                }
            });
        },
    );
    let options = web_sys::AddEventListenerOptions::new();
    options.set_capture(true);
    let _ = window.add_event_listener_with_callback_and_add_event_listener_options(
        "paste",
        on_paste.as_ref().unchecked_ref(),
        &options,
    );
    on_paste.forget();
}

/// Once a frame: whether a pasted picture or files have just come. They
/// are `take_pasted`'s for this frame only.
pub fn paste_arrived() -> bool {
    let arrived = ARRIVED.with(|a| a.borrow_mut().take());
    let came = arrived.is_some();
    READY.with(|r| *r.borrow_mut() = arrived);
    came
}

/// The picture or files of the paste that arrived this frame.
pub fn take_pasted() -> Pasted {
    READY.with(|r| r.borrow_mut().take()).unwrap_or_default()
}

/// Files dropped on the page come as bytes: give each a path among the
/// app's files, as a drop on the Mac has.
pub fn keep_dropped(raw: &mut egui::RawInput) {
    for f in &mut raw.dropped_files {
        if f.path.is_some() {
            continue;
        }
        if let Some(bytes) = f.bytes.as_deref() {
            f.path = keep(&f.name, bytes);
        }
    }
}
