// Pictures of a call in the web app, in the form the window's textures take.

use epaint::ColorImage;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use wasm_bindgen::prelude::*;

/// A picture to draw: RGBA, row after row. Shared, so putting it on a
/// texture copies no pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub image: Arc<ColorImage>,
}

impl Picture {
    /// A picture of premultiplied RGBA bytes, row after row.
    pub fn from_rgba(width: u32, height: u32, rgba: &[u8]) -> Picture {
        Picture {
            width,
            height,
            image: Arc::new(ColorImage::from_rgba_premultiplied(
                [width as usize, height as usize],
                rgba,
            )),
        }
    }

    /// Its RGBA bytes, row after row.
    pub fn rgba(&self) -> &[u8] {
        self.image.as_raw()
    }

    /// Average color, for tests.
    pub fn average(&self) -> [u8; 3] {
        let n = (self.width * self.height).max(1) as u64;
        let mut s = [0u64; 3];
        for px in self.rgba().chunks_exact(4) {
            for i in 0..3 {
                s[i] += px[i] as u64;
            }
        }
        [(s[0] / n) as u8, (s[1] / n) as u8, (s[2] / n) as u8]
    }
}

/// Where the pictures this computer sends come from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Video {
    /// The computer's camera (and its screens, when shared).
    Camera,
    /// A solid color with a moving bar instead of the camera; tests use it.
    Pattern([u8; 3]),
}

#[wasm_bindgen]
extern "C" {
    /// The camera on its own, in web/media.js.
    type Preview;

    #[wasm_bindgen(js_namespace = WbMedia, js_name = preview)]
    fn new_preview(width: u32, wake: &js_sys::Function) -> Preview;
    #[wasm_bindgen(method, js_name = takeTrouble)]
    fn take_trouble(this: &Preview) -> Option<String>;
    #[wasm_bindgen(method, js_name = takeFrame)]
    fn take_frame(this: &Preview) -> JsValue;
    #[wasm_bindgen(method, js_name = isFinished)]
    fn is_finished(this: &Preview) -> bool;
    #[wasm_bindgen(method)]
    fn stop(this: &Preview);

    #[wasm_bindgen(js_namespace = WbMedia, js_name = cameraNames)]
    fn camera_names_js() -> js_sys::Array;
}

/// Something that feeds pictures until stopped (dropped).
pub struct Feed {
    js: Rc<RefCell<Option<Preview>>>,
    _wake: Closure<dyn FnMut()>,
}

impl Feed {
    /// Sending ended by itself (the camera stopped).
    pub fn stopped(&self) -> bool {
        self.js.borrow().as_ref().is_none_or(|p| p.is_finished())
    }
}

impl Drop for Feed {
    fn drop(&mut self) {
        if let Some(p) = self.js.borrow_mut().take() {
            p.stop();
        }
    }
}

/// The cameras the browser has named so far (it names them once the
/// camera has been allowed).
pub(crate) fn camera_names() -> Vec<String> {
    camera_names_js()
        .iter()
        .filter_map(|n| n.as_string())
        .collect()
}

/// The camera on its own, outside a call (a photo for a message): `show`
/// gets each picture, then None when it stops; `trouble` gets a message
/// when the camera can't be used. It runs until the Feed is dropped.
pub fn start_preview(
    _video: Video,
    width: u32,
    show: impl Fn(Option<Picture>) + Send + 'static,
    trouble: impl Fn(String) + Send + 'static,
) -> Feed {
    let js: Rc<RefCell<Option<Preview>>> = Rc::new(RefCell::new(None));
    let held = js.clone();
    let mut said_stopped = false;
    let woken = Closure::<dyn FnMut()>::new(move || {
        let held = held.borrow();
        let Some(p) = held.as_ref() else {
            return;
        };
        if let Some(why) = p.take_trouble() {
            trouble(why);
        }
        let frame = p.take_frame();
        if !frame.is_null() && !frame.is_undefined() {
            if let Some(pic) = crate::picture_of(&js_sys::Array::from(&frame), 0) {
                show(Some(pic));
            }
        }
        if p.is_finished() && !said_stopped {
            said_stopped = true;
            show(None);
        }
    });
    let preview = new_preview(width, woken.as_ref().unchecked_ref());
    *js.borrow_mut() = Some(preview);
    Feed { js, _wake: woken }
}

/// What web/media.js says when the camera can't be used, kept here too so
/// the app's translation check (src/i18n.rs) finds the words it
/// translates. Change both together.
pub const CAMERA_NOT_ALLOWED: &str =
    "The browser isn't allowed to use the camera. Allow it for this page in the browser's settings.";
