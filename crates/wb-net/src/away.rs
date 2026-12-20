// The app is away: the iPad's desktop app went to the background, where
// iOS soon stops it and it draws no frames (so it tells nothing itself).
// Every connection hangs up meanwhile, so the server sees the device as not
// connected and pushes its notifications through Apple instead (it pushes
// only to devices that aren't connected); they come back by themselves when
// the app does. The app's iOS code sets it (src/os.rs); nothing else does.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;

static AWAY: AtomicBool = AtomicBool::new(false);

/// Each connection thread's bell, rung when `AWAY` changes; false once
/// that thread is gone (it is forgotten then). Each under its number
/// (`Rung`), which takes it away when the thread ends: on a computer that
/// never goes away nothing rings them, and every connection the app ever
/// made would stay in the list.
type Ring = Box<dyn Fn() -> bool + Send>;
static RINGS: Mutex<Vec<(u64, Ring)>> = Mutex::new(Vec::new());
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
static NEXT_RING: AtomicU64 = AtomicU64::new(0);

/// A bell in `RINGS`, taken out when this is dropped (its thread ended).
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) struct Rung(pub(crate) u64);

impl Drop for Rung {
    fn drop(&mut self) {
        let mut rings = RINGS.lock().unwrap_or_else(|e| e.into_inner());
        rings.retain(|(id, _)| *id != self.0);
    }
}

/// Say the app went away (true) or came back (false).
pub fn set_away(away: bool) {
    if AWAY.swap(away, Ordering::SeqCst) == away {
        return;
    }
    let mut rings = RINGS.lock().unwrap_or_else(|e| e.into_inner());
    rings.retain(|(_, ring)| ring());
}

/// Whether the app is away.
pub fn is_away() -> bool {
    AWAY.load(Ordering::SeqCst)
}

/// A connection thread's bell (it wakes the thread to look at `is_away`),
/// until the thread drops what this gives back.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) fn ring_me(ring: Ring) -> Rung {
    let id = NEXT_RING.fetch_add(1, Ordering::Relaxed);
    RINGS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push((id, ring));
    Rung(id)
}

/// Whether the bell `id` is in the list (tests).
#[cfg(test)]
pub(crate) fn ringing(id: u64) -> bool {
    RINGS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .any(|(i, _)| *i == id)
}
