// Keeping the web app's files between visits: the browser's IndexedDB, one
// record per file (its path, its bytes). `load` reads them all into memory
// before the app starts; after that every change is written a moment later
// (`save_soon`), many changes in one go.

use crate::mem::{clean, disk, Node};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use web_sys::{IdbDatabase, IdbRequest, IdbTransactionMode};

const DB: &str = "workboard";
const STORE: &str = "files";

thread_local! {
    static OPEN: RefCell<Option<IdbDatabase>> = const { RefCell::new(None) };
    static WAITING: Cell<bool> = const { Cell::new(false) };
    /// folders whose files aren't kept (`forget_below`)
    static UNKEPT: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
}

/// Files below `dir` stay in memory only: gone when the page is closed
/// (what can be fetched again, like the pictures of a conversation).
pub fn forget_below(dir: impl AsRef<Path>) {
    let dir = clean(dir.as_ref());
    UNKEPT.with(|u| u.borrow_mut().push(dir));
}

fn kept(p: &Path) -> bool {
    UNKEPT.with(|u| !u.borrow().iter().any(|dir| p.starts_with(dir)))
}

/// What a request answers, once it has.
fn answer(req: &IdbRequest) -> JsFuture {
    let promise = js_sys::Promise::new(&mut |yes, no| {
        let r = req.clone();
        let ok = Closure::once_into_js(move || {
            let _ = yes.call1(&JsValue::NULL, &r.result().unwrap_or(JsValue::NULL));
        });
        let failed = Closure::once_into_js(move || {
            let _ = no.call1(&JsValue::NULL, &JsValue::from_str("the browser's storage"));
        });
        req.set_onsuccess(Some(ok.unchecked_ref()));
        req.set_onerror(Some(failed.unchecked_ref()));
    });
    JsFuture::from(promise)
}

fn say(e: JsValue) -> String {
    e.as_string()
        .or_else(|| {
            e.dyn_ref::<js_sys::Error>()
                .map(|e| String::from(e.message()))
        })
        .or_else(|| e.dyn_ref::<web_sys::DomException>().map(|e| e.message()))
        .unwrap_or_else(|| "The browser's storage didn't answer.".into())
}

/// Read every kept file into memory. Called once, before anything reads a
/// file. An error (a private window that keeps nothing, storage turned
/// off) leaves the app working with files that last until the page closes.
pub async fn load() -> Result<(), String> {
    let window = web_sys::window().ok_or("no window")?;
    let factory = window
        .indexed_db()
        .map_err(say)?
        .ok_or("This browser keeps no storage for the page.")?;
    let open = factory.open_with_u32(DB, 1).map_err(say)?;
    let o = open.clone();
    let upgrade = Closure::once_into_js(move || {
        if let Ok(db) = o.result().map(|r| r.unchecked_into::<IdbDatabase>()) {
            let _ = db.create_object_store(STORE);
        }
    });
    open.set_onupgradeneeded(Some(upgrade.unchecked_ref()));
    let db: IdbDatabase = answer(&open).await.map_err(say)?.unchecked_into();
    let tx = db
        .transaction_with_str_and_mode(STORE, IdbTransactionMode::Readonly)
        .map_err(say)?;
    let store = tx.object_store(STORE).map_err(say)?;
    let keys = store.get_all_keys().map_err(say)?;
    let values = store.get_all().map_err(say)?;
    let keys: js_sys::Array = answer(&keys).await.map_err(say)?.unchecked_into();
    let values: js_sys::Array = answer(&values).await.map_err(say)?.unchecked_into();
    {
        let mut d = disk();
        for (k, v) in keys.iter().zip(values.iter()) {
            let (Some(k), Ok(v)) = (k.as_string(), v.dyn_into::<js_sys::Uint8Array>()) else {
                continue;
            };
            let p = clean(Path::new(&k));
            let mut dir = PathBuf::from("/");
            if let Some(parent) = p.parent() {
                for c in parent.components().skip(1) {
                    dir.push(c);
                    d.nodes.entry(dir.clone()).or_insert(Node::Dir);
                }
            }
            d.nodes.insert(
                p,
                Node::File {
                    data: Arc::new(v.to_vec()),
                    at: web_time::SystemTime::now(),
                },
            );
        }
    }
    OPEN.with(|o| *o.borrow_mut() = Some(db));
    // what was written before the storage opened
    save_soon();
    Ok(())
}

/// Write what changed, a moment from now (so a run of changes goes at once).
pub fn save_soon() {
    if OPEN.with(|o| o.borrow().is_none()) || WAITING.with(|w| w.replace(true)) {
        return;
    }
    let Some(window) = web_sys::window() else {
        WAITING.with(|w| w.set(false));
        save_now();
        return;
    };
    let run = Closure::once_into_js(move || {
        WAITING.with(|w| w.set(false));
        save_now();
    });
    if window
        .set_timeout_with_callback_and_timeout_and_arguments_0(run.unchecked_ref(), 100)
        .is_err()
    {
        WAITING.with(|w| w.set(false));
        save_now();
    }
}

/// Write what changed now (the page is being closed).
pub fn save_now() {
    let Some(db) = OPEN.with(|o| o.borrow().clone()) else {
        return;
    };
    let changed: Vec<(PathBuf, Option<Arc<Vec<u8>>>)> = {
        let mut d = disk();
        let dirty = std::mem::take(&mut d.dirty);
        dirty
            .into_iter()
            .map(|p| {
                let data = match d.nodes.get(&p) {
                    Some(Node::File { data, .. }) if kept(&p) => Some(data.clone()),
                    _ => None,
                };
                (p, data)
            })
            .collect()
    };
    if changed.is_empty() {
        return;
    }
    let Ok(tx) = db.transaction_with_str_and_mode(STORE, IdbTransactionMode::Readwrite) else {
        return;
    };
    let Ok(store) = tx.object_store(STORE) else {
        return;
    };
    for (p, data) in changed {
        let key = JsValue::from_str(&p.to_string_lossy());
        match data {
            Some(data) => {
                let bytes = js_sys::Uint8Array::from(data.as_slice());
                let _ = store.put_with_key(&bytes, &key);
            }
            None => {
                let _ = store.delete(&key);
            }
        }
    }
}
