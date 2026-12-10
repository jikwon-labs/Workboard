// Reading and writing a shared folder's copies off the screen's thread: a
// copy is a whole workspace, and writing one (made to reach the disk) or
// reading and parsing a teammate's takes long enough to be felt.

use super::*;
use std::sync::{Condvar, Mutex, OnceLock};

/// This computer's copy waiting to be written to a shared folder.
struct Job {
    folder: PathBuf,
    device: String,
    data: serde_json::Value,
}

#[derive(Default)]
struct State {
    /// the copies not written yet, the newest for each file (an older one
    /// waiting for the same file is replaced)
    waiting: Vec<Job>,
    writing: bool,
    /// the last write failed (told on the next frame)
    failed: bool,
}

struct Writer {
    state: Mutex<State>,
    changed: Condvar,
}

fn writer() -> &'static Writer {
    static W: OnceLock<&'static Writer> = OnceLock::new();
    W.get_or_init(|| {
        let w: &'static Writer = Box::leak(Box::new(Writer {
            state: Mutex::new(State::default()),
            changed: Condvar::new(),
        }));
        std::thread::Builder::new()
            .name("workboard-folder".into())
            .spawn(move || loop {
                let job = {
                    let mut g = w.state.lock().unwrap_or_else(|e| e.into_inner());
                    while g.waiting.is_empty() {
                        g = w.changed.wait(g).unwrap_or_else(|e| e.into_inner());
                    }
                    g.writing = true;
                    g.waiting.remove(0)
                };
                let ok = std::panic::catch_unwind(|| {
                    sync::write_mine(&job.folder, &job.device, &job.data, APP_VERSION).is_ok()
                })
                .unwrap_or(false);
                let mut g = w.state.lock().unwrap_or_else(|e| e.into_inner());
                g.writing = false;
                g.failed |= !ok;
                drop(g);
                w.changed.notify_all();
            })
            .expect("start the shared folder thread");
        w
    })
}

/// Write this computer's copy to the shared folder, off the screen's
/// thread; a newer copy of the same file before it is written takes its
/// place.
pub(super) fn write(folder: &str, device: &str, data: serde_json::Value) {
    let w = writer();
    let mut g = w.state.lock().unwrap_or_else(|e| e.into_inner());
    let job = Job {
        folder: PathBuf::from(folder),
        device: device.to_string(),
        data,
    };
    match g
        .waiting
        .iter_mut()
        .find(|j| j.folder == job.folder && j.device == job.device)
    {
        Some(slot) => *slot = job,
        None => g.waiting.push(job),
    }
    drop(g);
    w.changed.notify_all();
}

/// Wait until the copy handed to `write` is written (quitting, or reading
/// the folder right after writing to it).
pub(super) fn flush() {
    let w = writer();
    let mut g = w.state.lock().unwrap_or_else(|e| e.into_inner());
    while !g.waiting.is_empty() || g.writing {
        g = w.changed.wait(g).unwrap_or_else(|e| e.into_inner());
    }
}

/// Whether a write failed since this was last asked.
pub(super) fn failed() -> bool {
    let w = writer();
    std::mem::take(&mut w.state.lock().unwrap_or_else(|e| e.into_inner()).failed)
}

/// Teammates' copies in the shared folder, read on a thread of its own:
/// the ones in `files` (path, when last changed).
/// `ctx` is woken when they are.
pub(super) fn read(
    files: Vec<PathBuf>,
    ctx: egui::Context,
) -> std::sync::mpsc::Receiver<Vec<serde_json::Value>> {
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = std::thread::Builder::new()
        .name("workboard-folder-read".into())
        .spawn(move || {
            let copies = files.iter().filter_map(|p| sync::read_json(p)).collect();
            let _ = tx.send(copies);
            ctx.request_repaint();
        });
    rx
}
