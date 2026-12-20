// Pictures of a call in the web app, in the form the window's textures take.

use epaint::ColorImage;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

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

/// Something that feeds pictures until stopped (dropped).
pub struct Feed {
    stop: Arc<AtomicBool>,
    finished: Arc<AtomicBool>,
}

impl Feed {
    /// Sending ended by itself (the camera stopped).
    pub fn stopped(&self) -> bool {
        self.finished.load(Ordering::Relaxed)
    }
}

impl Drop for Feed {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

pub(crate) fn camera_names() -> Vec<String> {
    vec![]
}

/// The camera on its own, outside a call (a photo for a message): `show`
/// gets each picture, then None when it stops; `trouble` gets a message
/// when the camera can't be used. It runs until the Feed is dropped.
pub fn start_preview(
    _video: Video,
    _width: u32,
    show: impl Fn(Option<Picture>) + Send + 'static,
    trouble: impl Fn(String) + Send + 'static,
) -> Feed {
    let feed = Feed {
        stop: Arc::new(AtomicBool::new(false)),
        finished: Arc::new(AtomicBool::new(true)),
    };
    trouble("The camera isn't in the web app yet.".to_string());
    show(None);
    feed
}
