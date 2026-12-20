//! Playing a message's video or sound, and recording a voice message, in
//! a browser: its own player and microphone, driven from web/media.js.
//! The same calls as the Mac's `media::Player` and `media::Recorder`.

use crate::media::MicAccess;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    type JsPlayer;

    #[wasm_bindgen(js_namespace = WbMedia, js_name = player)]
    fn new_player(bytes: &[u8], mime: &str, width: u32, wake: &js_sys::Function) -> JsPlayer;
    #[wasm_bindgen(method)]
    fn play(this: &JsPlayer);
    #[wasm_bindgen(method)]
    fn pause(this: &JsPlayer);
    #[wasm_bindgen(method)]
    fn playing(this: &JsPlayer) -> bool;
    #[wasm_bindgen(method)]
    fn position(this: &JsPlayer) -> f64;
    #[wasm_bindgen(method)]
    fn duration(this: &JsPlayer) -> f64;
    #[wasm_bindgen(method)]
    fn seek(this: &JsPlayer, to: f64);
    #[wasm_bindgen(method, js_name = setMuted)]
    fn set_muted(this: &JsPlayer, muted: bool);
    #[wasm_bindgen(method)]
    fn muted(this: &JsPlayer) -> bool;
    #[wasm_bindgen(method)]
    fn failed(this: &JsPlayer) -> bool;
    #[wasm_bindgen(method, js_name = takeFrame)]
    fn take_frame(this: &JsPlayer) -> JsValue;
    #[wasm_bindgen(method)]
    fn drop(this: &JsPlayer);

    #[wasm_bindgen(js_namespace = WbMedia, js_name = micState)]
    fn mic_state() -> String;
    #[wasm_bindgen(js_namespace = WbMedia, js_name = askMic)]
    fn ask_mic();
    #[wasm_bindgen(js_namespace = WbMedia, js_name = canRecord)]
    fn can_record() -> bool;

    type JsRecorder;

    #[wasm_bindgen(js_namespace = WbMedia, js_name = recorder)]
    fn new_recorder() -> JsRecorder;
    #[wasm_bindgen(method)]
    fn secs(this: &JsRecorder) -> f64;
    #[wasm_bindgen(method)]
    fn level(this: &JsRecorder) -> f64;
    #[wasm_bindgen(method)]
    fn stop(this: &JsRecorder) -> JsValue;
    #[wasm_bindgen(method)]
    fn cancel(this: &JsRecorder);
}

/// A video or sound playing: its pictures as frames, its sound from the
/// page.
pub struct Player {
    js: JsPlayer,
    _wake: Closure<dyn FnMut()>,
}

impl Player {
    /// Frames come out no wider than `w`, in the video's own shape. None
    /// when the file can't be read.
    pub fn new(path: &Path, w: u32, _h: u32) -> Option<Player> {
        let bytes = wb_fs::read(path).ok()?;
        // (a .mov is the same kind of file as an .mp4, and a browser that
        // can play it only does when it is called that)
        let mime = match super::mime_of(&path.to_string_lossy()) {
            "video/quicktime" => "video/mp4",
            m => m,
        };
        let wake = Closure::<dyn FnMut()>::new(super::repaint);
        let js = new_player(&bytes, mime, w.max(2), wake.as_ref().unchecked_ref());
        Some(Player { js, _wake: wake })
    }

    /// The newest picture, when there is one not handed out yet.
    pub fn frame(&mut self) -> Option<Arc<egui::ColorImage>> {
        let frame = self.js.take_frame();
        if frame.is_null() || frame.is_undefined() {
            return None;
        }
        let parts = js_sys::Array::from(&frame);
        let w = parts.get(0).as_f64()? as usize;
        let h = parts.get(1).as_f64()? as usize;
        let rgba = js_sys::Uint8Array::new(&parts.get(2)).to_vec();
        (w > 0 && h > 0 && rgba.len() == w * h * 4)
            .then(|| Arc::new(egui::ColorImage::from_rgba_premultiplied([w, h], &rgba)))
    }

    /// When to look for the next picture (the page also says when one
    /// has come).
    pub fn next_frame_in(&self) -> Option<std::time::Duration> {
        self.playing().then(|| std::time::Duration::from_millis(33))
    }

    pub fn play(&mut self) {
        self.js.play();
    }

    pub fn pause(&mut self) {
        self.js.pause();
    }

    pub fn playing(&self) -> bool {
        self.js.playing()
    }

    pub fn position(&self) -> f32 {
        self.js.position() as f32
    }

    pub fn duration(&self) -> f32 {
        self.js.duration() as f32
    }

    pub fn seek(&mut self, to: f32) {
        self.js.seek(to as f64);
    }

    pub fn set_muted(&mut self, muted: bool) {
        self.js.set_muted(muted);
    }

    pub fn muted(&self) -> bool {
        self.js.muted()
    }

    pub fn failed(&self) -> bool {
        self.js.failed()
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        // (the page must not call `_wake` once it is gone)
        self.js.drop();
    }
}

/// Whether recording works in this browser at all.
pub fn records() -> bool {
    can_record()
}

/// Whether the browser lets the page use the microphone. Not answered
/// yet: the browser asks now, and the person presses record again.
pub fn mic_access() -> MicAccess {
    match mic_state().as_str() {
        "granted" => MicAccess::Granted,
        "denied" => MicAccess::Denied,
        _ => {
            ask_mic();
            MicAccess::Asking
        }
    }
}

/// A voice message being recorded.
pub struct Recorder {
    js: JsRecorder,
    dir: PathBuf,
}

impl Recorder {
    /// Start recording; the file goes into `dir` when it stops.
    pub fn start(dir: &Path) -> Result<Recorder, String> {
        if !can_record() {
            return Err("Recording isn't available on this computer.".into());
        }
        wb_fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        Ok(Recorder {
            js: new_recorder(),
            dir: dir.to_path_buf(),
        })
    }

    pub fn secs(&self) -> f32 {
        self.js.secs() as f32
    }

    /// How loud the microphone hears right now, 0..1.
    pub fn level(&self) -> f32 {
        self.js.level() as f32
    }

    /// Stop and keep the recording: its file, or None when nothing was
    /// recorded.
    pub fn stop(self) -> Option<PathBuf> {
        let wav = self.js.stop();
        if wav.is_null() || wav.is_undefined() {
            return None;
        }
        let path = self.dir.join(crate::media::voice_name("wav"));
        wb_fs::write(&path, js_sys::Uint8Array::new(&wav).to_vec()).ok()?;
        Some(path)
    }

    pub fn cancel(self) {
        self.js.cancel();
    }
}
