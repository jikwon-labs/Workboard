// Pictures and videos for chat attachments, through the system's own
// frameworks so every format macOS knows works (HEIC, ProRes, ...):
//   ImageIO          picture sizes and downscaled pictures
//   AVFoundation     video length and size, a still from the video, playback
//   AppKit           the file picker and the clipboard
// Pixels come back as premultiplied RGBA, ready for an egui texture.
// Everything that isn't macOS reads pictures with the `image` crate (PNG,
// JPEG, GIF, WebP, BMP, TIFF; not HEIC), the clipboard with `arboard` and,
// on Windows, picks files with `rfd`. Videos there are sent as they are,
// without a size, length or still, and nothing plays inside the app.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use wb_fs::PathFs;

/// Picture, video or any other file (stored in each attachment).
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum MediaKind {
    #[default]
    Image,
    Video,
    /// A sound: a voice message recorded in the message box, or an audio
    /// file. Plays inside the app where it can (`crate::os::plays_audio`),
    /// else it is shown and saved like any other file. Apps from before
    /// read it as `File`.
    Audio,
    /// Any other file (a PDF, a Markdown note...): sent as it is, shown by
    /// its name and size, saved to Downloads when clicked. A kind a newer
    /// app adds is read as this too, so it can't make the team's data
    /// unreadable here.
    #[serde(other)]
    File,
}

impl MediaKind {
    /// A picture or a video: shown as a tile and opened large. Sounds and
    /// other files are shown as a card instead.
    pub fn is_visual(self) -> bool {
        matches!(self, MediaKind::Image | MediaKind::Video)
    }
}

/// Premultiplied RGBA pixels.
#[derive(Clone)]
pub struct Rgba {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
}

impl Rgba {
    pub fn to_color_image(&self) -> egui::ColorImage {
        egui::ColorImage::from_rgba_premultiplied([self.w as usize, self.h as usize], &self.px)
    }

    /// `to_color_image` for pixels that aren't needed after: the same
    /// bytes become the image's pixels, nothing copied (a video frame at
    /// 1280 px was 3.7 MB copied on the screen's thread every frame).
    pub fn into_color_image(self) -> egui::ColorImage {
        let size = [self.w as usize, self.h as usize];
        if self.px.len() != size[0] * size[1] * 4 {
            return self.to_color_image();
        }
        // a pixel is 4 bytes (premultiplied RGBA, as here) with no
        // alignment of its own: only a buffer whose capacity isn't a whole
        // number of pixels has to be copied
        match bytemuck::allocation::try_cast_vec::<u8, egui::Color32>(self.px) {
            Ok(pixels) => egui::ColorImage { size, pixels },
            Err((_, px)) => egui::ColorImage::from_rgba_premultiplied(size, &px),
        }
    }
}

/// One video frame as the decoder hands it over (BGRA rows `row` bytes
/// apart) into `out` as opaque RGBA, moved as the video's turn says,
/// `[a, b, c, d]` of its transform (each -1, 0 or 1): a source pixel (x, y)
/// lands at (a·x + c·y, b·x + d·y), shifted back into the picture. A quarter
/// turn swaps width and height. One pass, into `out`'s own pixels when it
/// has room: a frame at 1280 px is 3.7 MB, and it was made anew, converted
/// and, for a phone video, copied once more for every frame.
pub fn bgra_frame_into(
    src: &[u8],
    w: usize,
    h: usize,
    row: usize,
    [a, b, c, d]: [i8; 4],
    out: &mut egui::ColorImage,
) {
    let (ow, oh) = if a == 0 { (h, w) } else { (w, h) };
    out.size = [ow, oh];
    out.pixels.resize(ow * oh, egui::Color32::BLACK);
    if w == 0 || h == 0 || row < w * 4 || src.len() < row * (h - 1) + w * 4 {
        out.pixels.fill(egui::Color32::BLACK);
        return;
    }
    let px = |s: &[u8]| egui::Color32::from_rgba_premultiplied(s[2], s[1], s[0], 255);
    if [a, b, c, d] == [1, 0, 0, 1] {
        for (y, dst) in out.pixels.chunks_exact_mut(w).enumerate() {
            let line = &src[y * row..y * row + w * 4];
            for (d, s) in dst.iter_mut().zip(line.chunks_exact(4)) {
                *d = px(s);
            }
        }
        return;
    }
    let (w, h, ow, oh) = (w as i64, h as i64, ow as i64, oh as i64);
    let (a, b, c, d) = (a as i64, b as i64, c as i64, d as i64);
    let ox = if a < 0 { w - 1 } else { 0 } + if c < 0 { h - 1 } else { 0 };
    let oy = if b < 0 { w - 1 } else { 0 } + if d < 0 { h - 1 } else { 0 };
    for y in 0..h {
        let line = &src[y as usize * row..y as usize * row + w as usize * 4];
        for (x, s) in (0..w).zip(line.chunks_exact(4)) {
            let (nx, ny) = (a * x + c * y + ox, b * x + d * y + oy);
            if !(0..ow).contains(&nx) || !(0..oh).contains(&ny) {
                continue;
            }
            out.pixels[(ny * ow + nx) as usize] = px(s);
        }
    }
}

/// How long until a video playing at `fps` shows its next frame, `t`
/// seconds in: the window is drawn again then, not at every display
/// refresh (a 30 fps video drew it 66 times a second). A little after the
/// frame's time so it is ready; no oftener than 60 times a second.
///
/// `shown` is the video time the last frame was handed out at. A phone
/// video's frames don't all come on the beat its frame rate says: when
/// none has come since the last beat, it is looked for again in a few
/// milliseconds for the first half of the frame instead of a whole frame
/// later (which showed it late, a stutter).
pub fn until_next_frame(t: f64, fps: f32, shown: Option<f64>) -> std::time::Duration {
    let step = 1.0 / fps.clamp(1.0, 60.0) as f64;
    let t = t.max(0.0);
    let beat = (t / step).floor() * step;
    let next = beat + step;
    let wait = (next - t + 0.002).clamp(0.004, 0.25);
    let late = shown.is_none_or(|s| s < beat) && t - beat < step / 2.0;
    std::time::Duration::from_secs_f64(if late { wait.min(LATE_LOOK) } else { wait })
}

/// How soon a frame that didn't come on its beat is looked for again
/// (`until_next_frame`).
const LATE_LOOK: f64 = 0.005;

/// A video track's transform as whole steps, `[a, b, c, d]` each -1, 0 or 1
/// (what bgra_frame_into takes). Anything not a quarter turn or flip is taken
/// as no turn at all.
pub fn quarter_turn(a: f64, b: f64, c: f64, d: f64) -> [i8; 4] {
    let s = |v: f64| {
        if v > 0.5 {
            1
        } else if v < -0.5 {
            -1
        } else {
            0
        }
    };
    let t = [s(a), s(b), s(c), s(d)];
    let axis = (t[1] == 0 && t[2] == 0 && t[0] != 0 && t[3] != 0)
        || (t[0] == 0 && t[3] == 0 && t[1] != 0 && t[2] != 0);
    if axis {
        t
    } else {
        [1, 0, 0, 1]
    }
}

/// File name endings taken as pictures, and as videos (the file picker
/// offers exactly these).
pub const IMAGE_EXTS: [&str; 10] = [
    "jpg", "jpeg", "png", "gif", "heic", "heif", "webp", "tif", "tiff", "bmp",
];
pub const VIDEO_EXTS: [&str; 4] = ["mov", "mp4", "m4v", "3gp"];
/// File name endings taken as sounds. A voice message is an AAC ".m4a"
/// (what the Mac and iPhone apps record); the test recorder makes ".wav".
pub const AUDIO_EXTS: [&str; 5] = ["m4a", "mp3", "wav", "aac", "caf"];
/// The longest voice message the record button takes; it stops by itself then.
pub const VOICE_MAX_SECS: f32 = 300.0;
/// File name endings a profile photo can have: the photo picker offers only
/// these, and both ImageIO (macOS) and the `image` crate (elsewhere) open them.
pub const PHOTO_EXTS: [&str; 4] = ["jpg", "jpeg", "png", "webp"];

/// Whether the file at `path` can be used as a profile photo, from its name.
pub fn photo_file(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    PHOTO_EXTS.contains(&ext.as_str())
}

/// What a file is, from its name: a picture or a video AVFoundation can
/// play, else a plain file.
pub fn kind_of(path: &Path) -> MediaKind {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    if IMAGE_EXTS.contains(&ext.as_str()) {
        MediaKind::Image
    } else if VIDEO_EXTS.contains(&ext.as_str()) {
        MediaKind::Video
    } else if AUDIO_EXTS.contains(&ext.as_str()) {
        MediaKind::Audio
    } else {
        MediaKind::File
    }
}

/// The content type sent with an upload.
pub fn content_type(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .as_deref()
    {
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("png") => "image/png",
        Some("gif") => "image/gif",
        Some("heic") => "image/heic",
        Some("heif") => "image/heif",
        Some("webp") => "image/webp",
        Some("tif" | "tiff") => "image/tiff",
        Some("bmp") => "image/bmp",
        Some("mov") => "video/quicktime",
        Some("mp4") => "video/mp4",
        Some("m4v") => "video/x-m4v",
        Some("3gp") => "video/3gpp",
        Some("m4a") => "audio/mp4",
        Some("mp3") => "audio/mpeg",
        Some("wav") => "audio/wav",
        Some("aac") => "audio/aac",
        Some("caf") => "audio/x-caf",
        _ => "application/octet-stream",
    }
}

/// Picture endings sent as a JPEG (a PNG when see-through) instead: not
/// every device opens them (Windows and Linux can't show a HEIC). Every
/// other picture goes as it is.
pub const CONVERTED_EXTS: [&str; 5] = ["heic", "heif", "tif", "tiff", "bmp"];
/// Longer side of a converted picture (the iPhone app sends the same).
pub const CONVERTED_MAX: u32 = 4096;

/// The picture at `path` as JPEG or PNG bytes and that ending ("jpg" or
/// "png"), turned upright and no larger than CONVERTED_MAX, when its ending
/// is one of CONVERTED_EXTS. None for any other file, and for one that
/// can't be read here (a HEIC outside macOS): that goes as it is.
pub fn converted_for_sending(path: &Path) -> Option<(Vec<u8>, &'static str)> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    if !CONVERTED_EXTS.contains(&ext.as_str()) {
        return None;
    }
    converted(path, CONVERTED_MAX)
}

/// A picture (RGBA, row after row) as a 24-bit BMP file: how a photo from
/// the camera is kept on its way into a message, where it then goes as a
/// JPEG like any BMP (CONVERTED_EXTS). See-through pixels come out solid.
pub fn bmp_from_rgba(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    let (w, h) = (w as usize, h as usize);
    // each row is padded to whole 4 bytes
    let row = (w * 3 + 3) & !3;
    let size = 54 + row * h;
    let mut out = Vec::with_capacity(size);
    // the file header, then BITMAPINFOHEADER: one plane, 24 bits a pixel,
    // no compression, 72 dpi, the bottom row first (a positive height)
    out.extend_from_slice(b"BM");
    let words = |out: &mut Vec<u8>, vs: &[u32]| {
        for v in vs {
            out.extend_from_slice(&v.to_le_bytes());
        }
    };
    words(&mut out, &[size as u32, 0, 54, 40, w as u32, h as u32]);
    out.extend_from_slice(&[1, 0, 24, 0]);
    words(&mut out, &[0, (row * h) as u32, 2835, 2835, 0, 0]);
    for y in (0..h).rev() {
        let start = out.len();
        for px in rgba[y * w * 4..(y + 1) * w * 4].chunks_exact(4) {
            out.extend_from_slice(&[px[2], px[1], px[0]]);
        }
        out.resize(start + row, 0);
    }
    out
}

/// "1:05", "12:30", "1:02:03".
pub fn clock(secs: f32) -> String {
    let s = secs.max(0.0).round() as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// How long a WAV file plays, from its header (None when it isn't one).
// (the test recorder and the players outside macOS and iPad)
#[cfg_attr(any(target_os = "macos", target_os = "ios"), allow(dead_code))]
pub fn wav_secs(b: &[u8]) -> Option<f32> {
    if b.len() < 12 || &b[0..4] != b"RIFF" || &b[8..12] != b"WAVE" {
        return None;
    }
    let (mut at, mut rate, mut data) = (12, 0u32, None);
    while at + 8 <= b.len() {
        let id = &b[at..at + 4];
        let len = u32::from_le_bytes(b[at + 4..at + 8].try_into().ok()?) as usize;
        if id == b"fmt " && at + 20 <= b.len() {
            // bytes per second
            rate = u32::from_le_bytes(b[at + 16..at + 20].try_into().ok()?);
        } else if id == b"data" {
            data = Some(len.min(b.len().saturating_sub(at + 8)));
            break;
        }
        at += 8 + len + (len & 1);
    }
    (rate > 0).then(|| data.unwrap_or(0) as f32 / rate as f32)
}

/// `secs` of silence as a 16-bit mono 8 kHz WAV file (the test recorder's
/// voice message).
// (the test recorder and the players outside macOS and iPad)
#[cfg_attr(any(target_os = "macos", target_os = "ios"), allow(dead_code))]
pub fn silent_wav(secs: f32) -> Vec<u8> {
    let rate = 8000u32;
    let n = (secs.max(0.1) * rate as f32) as u32 * 2;
    let mut out = Vec::with_capacity(44 + n as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + n).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&n.to_le_bytes());
    out.resize(44 + n as usize, 0);
    out
}

/// Marks a picture the clipboard had only as pixels (`clipboard_pixels`).
const PIXELS: &[u8; 8] = b"\0WBRGBA\0";

/// What a paste hands the message box for a picture the clipboard has only
/// as straight RGBA pixels (outside macOS, through arboard): the pixels as
/// they are, marked with their size. They are made a PNG when the
/// attachment is prepared (`png_from_pixels`), on the media thread: a big
/// one took a moment, and the window froze. None when the pixels don't
/// fill the size.
#[cfg_attr(any(target_os = "macos", target_os = "ios"), allow(dead_code))]
pub fn clipboard_pixels(w: u32, h: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    let n = (w as usize).checked_mul(h as usize)?.checked_mul(4)?;
    let rgba = rgba.get(..n)?;
    let mut out = Vec::with_capacity(PIXELS.len() + 8 + n);
    out.extend_from_slice(PIXELS);
    out.extend_from_slice(&w.to_le_bytes());
    out.extend_from_slice(&h.to_le_bytes());
    out.extend_from_slice(rgba);
    Some(out)
}

/// Whether `bytes` are pixels from `clipboard_pixels`.
pub fn is_pixels(bytes: &[u8]) -> bool {
    bytes.starts_with(PIXELS)
}

/// Pixels from `clipboard_pixels` as a PNG file's bytes. Any thread.
pub fn png_from_pixels(bytes: &[u8]) -> Option<Vec<u8>> {
    let rest = bytes.strip_prefix(PIXELS)?;
    let w = u32::from_le_bytes(rest.get(..4)?.try_into().ok()?);
    let h = u32::from_le_bytes(rest.get(4..8)?.try_into().ok()?);
    png_of(w, h, &rest[8..])
}

/// Straight RGBA pixels as a PNG file's bytes.
pub(crate) fn png_of(w: u32, h: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    let n = (w as usize).checked_mul(h as usize)?.checked_mul(4)?;
    if w == 0 || h == 0 || rgba.len() < n {
        return None;
    }
    let mut out = vec![];
    image::ImageEncoder::write_image(
        image::codecs::png::PngEncoder::new(&mut out),
        &rgba[..n],
        w,
        h,
        image::ExtendedColorType::Rgba8,
    )
    .ok()?;
    Some(out)
}

/// The name a voice message recorded now goes by ("Voice message
/// 2026-11-24 15.04.09.m4a"): what apps that can't play it show and save.
pub fn voice_name(ext: &str) -> String {
    format!(
        "Voice message {}.{}",
        chrono::Local::now().format("%Y-%m-%d %H.%M.%S"),
        ext
    )
}

/// Whether the microphone may be used for a voice message.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MicAccess {
    Granted,
    /// The system is asking the person now; press record again after.
    Asking,
    /// Turned off for this app in System Settings.
    Denied,
}

#[cfg(all(any(target_os = "macos", target_os = "ios"), not(test)))]
pub use mac::{mic_access, Recorder};
#[cfg(not(any(target_os = "macos", target_os = "ios", target_arch = "wasm32", test)))]
pub use no_mic::{mic_access, Recorder};
// the web app records with the browser's microphone
#[cfg(all(target_arch = "wasm32", not(test)))]
pub use crate::web::play::{mic_access, Recorder};
#[cfg(test)]
pub use test_mic::{mic_access, Recorder};

/// No recording here: the record button isn't shown (`crate::os::records_audio`).
#[cfg(not(any(target_os = "macos", target_os = "ios", target_arch = "wasm32", test)))]
mod no_mic {
    use super::*;
    pub fn mic_access() -> MicAccess {
        MicAccess::Denied
    }
    pub struct Recorder;
    impl Recorder {
        pub fn start(_: &Path) -> Result<Recorder, String> {
            Err("Recording isn't available on this computer.".into())
        }
        pub fn secs(&self) -> f32 {
            0.0
        }
        pub fn level(&self) -> f32 {
            0.0
        }
        pub fn stop(self) -> Option<PathBuf> {
            None
        }
        pub fn cancel(self) {}
    }
}

#[cfg(test)]
thread_local! {
    /// How long the test recorder says it has been recording (None: as
    /// long as it really has), and what `mic_access` answers in tests.
    pub static REC_SECS: std::cell::Cell<Option<f32>> = const { std::cell::Cell::new(None) };
    pub static MIC: std::cell::Cell<MicAccess> = const { std::cell::Cell::new(MicAccess::Granted) };
}

/// A recorder for tests: no microphone, and on stop a silent WAV as long as
/// it recorded.
#[cfg(test)]
mod test_mic {
    use super::*;
    pub fn mic_access() -> MicAccess {
        MIC.with(|m| m.get())
    }
    pub struct Recorder {
        dir: PathBuf,
        started: web_time::Instant,
    }
    impl Recorder {
        pub fn start(dir: &Path) -> Result<Recorder, String> {
            wb_fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            Ok(Recorder {
                dir: dir.to_path_buf(),
                started: web_time::Instant::now(),
            })
        }
        pub fn secs(&self) -> f32 {
            REC_SECS
                .with(|s| s.get())
                .unwrap_or_else(|| self.started.elapsed().as_secs_f32())
        }
        pub fn level(&self) -> f32 {
            0.3
        }
        pub fn stop(self) -> Option<PathBuf> {
            // a folder of its own: tests running together record in the
            // same second, under the same name
            let dir = self.dir.join(format!("{:x}", wb_sync::random_u64()));
            wb_fs::create_dir_all(&dir).ok()?;
            let path = dir.join(voice_name("wav"));
            wb_fs::write(&path, silent_wav(self.secs())).ok()?;
            Some(path)
        }
        pub fn cancel(self) {}
    }
}

/// What was on the clipboard when the person pasted.
#[derive(Default, Debug, Clone)]
pub struct Pasted {
    /// files copied in Finder
    pub files: Vec<PathBuf>,
    /// a picture (a screenshot, an image copied from a page), as PNG
    pub png: Option<Vec<u8>>,
}

#[cfg(all(any(target_os = "macos", target_os = "ios"), not(test)))]
pub use mac::pick_picture;
#[cfg(all(any(target_os = "macos", target_os = "ios"), not(test)))]
pub use mac::pick_zip;
#[cfg(all(not(any(target_os = "macos", target_os = "ios")), not(test)))]
pub use other::pick_picture;

#[cfg(test)]
thread_local! {
    /// What the next `pick_picture` returns in tests (no file panel there).
    pub static PICKED_PICTURE: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
thread_local! {
    /// What the whiteboard's file picker returns in tests.
    pub static PICKED_BOARD_FILES: std::cell::Cell<Vec<PathBuf>> = const { std::cell::Cell::new(vec![]) };
}

/// In tests: the picture a test chose with `PICKED_PICTURE`.
#[cfg(test)]
pub fn pick_picture(_message: &str) -> Option<PathBuf> {
    PICKED_PICTURE.with(|p| p.borrow_mut().take())
}
#[cfg(all(target_os = "macos", test))]
pub use mac::clipboard_tiff;
#[cfg(target_os = "macos")]
pub use mac::png_from_tiff;

/// Whether `bytes` are a TIFF file (either byte order).
#[cfg(target_os = "macos")]
pub fn is_tiff(bytes: &[u8]) -> bool {
    bytes.starts_with(b"II*\0") || bytes.starts_with(b"MM\0*")
}
#[cfg(all(any(target_os = "macos", target_os = "ios"), not(test)))]
pub use mac::pasteboard;
#[cfg(any(target_os = "macos", target_os = "ios"))]
pub use mac::{converted, pick_files, picture_file, probe, thumbnail, video_still_jpeg, Player};
// tests choose with PICKED_BOARD_FILES instead
#[cfg(all(any(target_os = "macos", target_os = "ios"), not(test)))]
pub use mac::pick_board_files;
#[cfg(all(not(any(target_os = "macos", target_os = "ios")), not(test)))]
pub use other::pasteboard;

#[cfg(test)]
thread_local! {
    /// What `pasteboard` finds in tests, so they never read (or depend on)
    /// the real clipboard.
    pub static CLIPBOARD: std::cell::RefCell<Pasted> = std::cell::RefCell::new(Pasted::default());
}

/// In tests: what a test put on `CLIPBOARD`.
#[cfg(test)]
pub fn pasteboard() -> Pasted {
    CLIPBOARD.with(|c| c.borrow().clone())
}

/// Longer side of the still sent along with a video.
pub const STILL: u32 = 480;

// iPad uses the Mac's code below (AVFoundation and ImageIO are the same
// there); only the pickers and the clipboard differ.
#[cfg(not(any(target_os = "macos", target_os = "ios")))]
mod other {
    use super::*;
    use image::ImageDecoder;

    /// The picture as the camera meant it to be seen (EXIF turns applied).
    fn open(path: &Path) -> Option<image::DynamicImage> {
        let mut dec = reader(path)
            .ok()?
            .with_guessed_format()
            .ok()?
            .into_decoder()
            .ok()?;
        let turn = dec.orientation().ok();
        let mut img = image::DynamicImage::from_decoder(dec).ok()?;
        if let Some(t) = turn {
            img.apply_orientation(t);
        }
        Some(img)
    }

    /// The picture file at `path`, ready to be read (from the app's own
    /// files: the browser's in the web app).
    fn reader(path: &Path) -> std::io::Result<image::ImageReader<std::io::BufReader<wb_fs::File>>> {
        Ok(image::ImageReader::new(std::io::BufReader::new(
            wb_fs::File::open(path)?,
        )))
    }

    /// Width, height (as shown, after rotation) and length in seconds. A
    /// video's size and length aren't known here: 0 for each.
    pub fn probe(path: &Path, kind: MediaKind) -> Result<(u32, u32, f32), String> {
        match kind {
            MediaKind::File => Ok((0, 0, 0.0)),
            MediaKind::Video => {
                wb_fs::File::open(path).map_err(|_| "That video can't be opened.")?;
                Ok((0, 0, 0.0))
            }
            MediaKind::Audio => {
                let bytes = wb_fs::read(path).map_err(|_| "That sound can't be opened.")?;
                Ok((0, 0, super::wav_secs(&bytes).unwrap_or(0.0)))
            }
            MediaKind::Image => {
                let err = || "That picture can't be opened.".to_string();
                let mut dec = reader(path)
                    .map_err(|_| err())?
                    .with_guessed_format()
                    .map_err(|_| err())?
                    .into_decoder()
                    .map_err(|_| err())?;
                let (w, h) = dec.dimensions();
                if w == 0 || h == 0 {
                    return Err(err());
                }
                use image::metadata::Orientation::*;
                Ok(match dec.orientation() {
                    Ok(Rotate90 | Rotate270 | Rotate90FlipH | Rotate270FlipH) => (h, w, 0.0),
                    _ => (w, h, 0.0),
                })
            }
        }
    }

    /// A JPEG larger than `max` decoded at the smallest of 1/2, 1/4 or 1/8
    /// of its size that still covers `max`, the scaling done while
    /// decoding, and turned upright: a 48 MP photo was 144 MB of pixels
    /// (twice that while turned) before being shrunk, on each of the two
    /// decoder threads. None for anything else, and for a JPEG this
    /// decoder doesn't read (CMYK, 16 bit): `open` reads it whole.
    pub(super) fn small_jpeg(path: &Path, max: u32) -> Option<image::DynamicImage> {
        use std::io::{Read, Seek};
        let mut f = wb_fs::File::open(path).ok()?;
        let mut magic = [0u8; 3];
        f.read_exact(&mut magic).ok()?;
        if magic != [0xFF, 0xD8, 0xFF] {
            return None;
        }
        f.rewind().ok()?;
        let mut dec = jpeg_decoder::Decoder::new(std::io::BufReader::new(f));
        dec.read_info().ok()?;
        let info = dec.info()?;
        if (info.width as u32) <= max && (info.height as u32) <= max {
            return None;
        }
        // the longer side decides (either side reaching `max` will do)
        let m = max.clamp(1, u16::MAX as u32) as u16;
        let (w, h) = dec.scale(m, m).ok()?;
        type Make = fn(u32, u32, Vec<u8>) -> Option<image::DynamicImage>;
        let make: Make = match info.pixel_format {
            jpeg_decoder::PixelFormat::RGB24 => {
                |w, h, px| image::RgbImage::from_raw(w, h, px).map(image::DynamicImage::ImageRgb8)
            }
            jpeg_decoder::PixelFormat::L8 => {
                |w, h, px| image::GrayImage::from_raw(w, h, px).map(image::DynamicImage::ImageLuma8)
            }
            _ => return None,
        };
        let px = dec.decode().ok()?;
        let mut img = make(w as u32, h as u32, px)?;
        if img.width() > max || img.height() > max {
            img = img.thumbnail(max, max);
        }
        if let Some(t) = dec
            .exif_data()
            .and_then(image::metadata::Orientation::from_exif_chunk)
        {
            img.apply_orientation(t);
        }
        Some(img)
    }

    /// A picture no larger than `max` on its longer side (never enlarged).
    /// None for a video: no still can be taken from one here.
    pub fn thumbnail(path: &Path, kind: MediaKind, max: u32) -> Option<Rgba> {
        if kind != MediaKind::Image {
            return None;
        }
        if let Some(img) = small_jpeg(path, max) {
            return Some(premultiplied(img.into_rgba8()));
        }
        let mut img = open(path)?;
        if img.width() > max || img.height() > max {
            img = img.thumbnail(max, max);
        }
        Some(premultiplied(img.into_rgba8()))
    }

    /// The picture upright, no larger than `max` on its longer side, as a
    /// PNG when any of it is see-through, else a JPEG. None when it can't be
    /// read (a HEIC: the `image` crate has no decoder for it).
    pub fn converted(path: &Path, max: u32) -> Option<(Vec<u8>, &'static str)> {
        let mut img = open(path)?;
        if img.width() > max || img.height() > max {
            img = img.thumbnail(max, max);
        }
        let mut out = Vec::new();
        if img.color().has_alpha() && img.to_rgba8().pixels().any(|p| p[3] < 255) {
            img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
                .ok()?;
            Some((out, "png"))
        } else {
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 85)
                .encode_image(&img.to_rgb8())
                .ok()?;
            Some((out, "jpg"))
        }
    }

    /// Decoded pixels written as a file again: a JPEG, or a PNG when any of
    /// them is see-through. What the chat keeps of a picture decoded for
    /// the screen (files.rs, `kept_path`).
    pub fn picture_file(img: &Rgba) -> Option<Vec<u8>> {
        if img.w == 0 || img.h == 0 || img.px.len() != img.w as usize * img.h as usize * 4 {
            return None;
        }
        if img.px.chunks_exact(4).all(|p| p[3] == 255) {
            let rgb: Vec<u8> = img
                .px
                .chunks_exact(4)
                .flat_map(|p| [p[0], p[1], p[2]])
                .collect();
            let mut out = Vec::new();
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90)
                .encode(&rgb, img.w, img.h, image::ExtendedColorType::Rgb8)
                .ok()?;
            return Some(out);
        }
        // a PNG holds colours not yet multiplied by their alpha
        let mut px = img.px.clone();
        for p in px.chunks_exact_mut(4) {
            let a = p[3] as u32;
            if a > 0 && a < 255 {
                for c in &mut p[..3] {
                    *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
                }
            }
        }
        super::png_of(img.w, img.h, &px)
    }

    fn premultiplied(img: image::RgbaImage) -> Rgba {
        let (w, h) = img.dimensions();
        let mut px = img.into_raw();
        for p in px.chunks_exact_mut(4) {
            let a = p[3] as u32;
            if a < 255 {
                for c in &mut p[..3] {
                    *c = ((*c as u32 * a + 127) / 255) as u8;
                }
            }
        }
        Rgba { w, h, px }
    }

    pub fn video_still_jpeg(_: &Path, _: u32) -> Option<Vec<u8>> {
        None
    }

    /// The system file picker for files to send (several at once, any
    /// kind). Blocks until the person chooses or cancels. Main thread only.
    #[cfg(windows)]
    pub fn pick_files() -> Vec<PathBuf> {
        rfd::FileDialog::new()
            .set_title(crate::i18n::tr("Choose files to send"))
            .pick_files()
            .unwrap_or_default()
    }
    #[cfg(not(windows))]
    pub fn pick_files() -> Vec<PathBuf> {
        vec![]
    }

    /// The file picker for pictures and PDFs to put on a whiteboard.
    #[cfg(windows)]
    #[cfg_attr(test, allow(dead_code))]
    pub fn pick_board_files() -> Vec<PathBuf> {
        let mut exts: Vec<&str> = super::IMAGE_EXTS.to_vec();
        exts.push("pdf");
        rfd::FileDialog::new()
            .set_title(crate::i18n::tr("Choose pictures or PDFs"))
            .add_filter(crate::i18n::tr("Pictures and PDFs"), &exts)
            .pick_files()
            .unwrap_or_default()
    }
    #[cfg(not(windows))]
    #[cfg_attr(test, allow(dead_code))]
    pub fn pick_board_files() -> Vec<PathBuf> {
        vec![]
    }

    /// One picture (a profile photo, the bot's icon); `message` is the
    /// panel's title, translated.
    #[cfg(windows)]
    #[cfg_attr(test, allow(dead_code))]
    pub fn pick_picture(message: &str) -> Option<PathBuf> {
        rfd::FileDialog::new()
            .set_title(message)
            .add_filter(crate::i18n::tr("Pictures"), &PHOTO_EXTS)
            .pick_file()
    }
    #[cfg(not(windows))]
    #[cfg_attr(test, allow(dead_code))]
    pub fn pick_picture(_message: &str) -> Option<PathBuf> {
        None
    }

    /// The system file picker for one .zip file (a Slack export).
    #[cfg(windows)]
    #[cfg_attr(test, allow(dead_code))]
    pub fn pick_zip(message: &str) -> Option<PathBuf> {
        rfd::FileDialog::new()
            .set_title(message)
            .add_filter("zip", &["zip"])
            .pick_file()
    }
    #[cfg(not(windows))]
    #[cfg_attr(test, allow(dead_code))]
    pub fn pick_zip(_: &str) -> Option<PathBuf> {
        None
    }

    /// Files or a picture on the clipboard (files copied in File Explorer,
    /// a screenshot, a picture copied from a page).
    #[cfg_attr(test, allow(dead_code))]
    #[cfg(target_arch = "wasm32")]
    pub fn pasteboard() -> Pasted {
        // (a browser hands a pasted picture to the page itself: web.rs)
        crate::web::files::take_pasted()
    }

    /// Files or a picture on the clipboard (files copied in File Explorer,
    /// a screenshot, a picture copied from a page).
    #[cfg(not(target_arch = "wasm32"))]
    #[cfg_attr(test, allow(dead_code))]
    pub fn pasteboard() -> Pasted {
        let mut out = Pasted::default();
        let Ok(mut cb) = arboard::Clipboard::new() else {
            return out;
        };
        out.files = cb.get().file_list().unwrap_or_default();
        if !out.files.is_empty() {
            return out;
        }
        if let Ok(img) = cb.get_image() {
            // made a PNG on the media thread (clipboard_pixels)
            out.png = clipboard_pixels(img.width as u32, img.height as u32, &img.bytes);
        }
        out
    }

    // the web app plays with the browser's own player
    #[cfg(target_arch = "wasm32")]
    pub use crate::web::play::Player;

    /// Nothing plays inside the app here: the viewer offers the system's
    /// own player instead.
    #[cfg(not(target_arch = "wasm32"))]
    pub struct Player;
    #[cfg(not(target_arch = "wasm32"))]
    impl Player {
        pub fn new(_: &Path, _: u32, _: u32) -> Option<Player> {
            None
        }
        pub fn frame(&mut self) -> Option<std::sync::Arc<egui::ColorImage>> {
            None
        }
        pub fn next_frame_in(&self) -> Option<std::time::Duration> {
            None
        }
        pub fn play(&mut self) {}
        pub fn pause(&mut self) {}
        pub fn playing(&self) -> bool {
            false
        }
        pub fn position(&self) -> f32 {
            0.0
        }
        pub fn duration(&self) -> f32 {
            0.0
        }
        pub fn seek(&mut self, _: f32) {}
        pub fn set_muted(&mut self, _: bool) {}
        pub fn muted(&self) -> bool {
            false
        }
        pub fn failed(&self) -> bool {
            false
        }
    }
}
#[cfg(all(not(any(target_os = "macos", target_os = "ios")), not(test)))]
pub use other::pick_board_files;
#[cfg(not(any(target_os = "macos", target_os = "ios")))]
pub use other::{
    converted, pick_files, pick_zip, picture_file, probe, thumbnail, video_still_jpeg, Player,
};

#[cfg(any(target_os = "macos", target_os = "ios"))]
mod mac {
    use super::*;
    use objc::rc::autoreleasepool;
    use objc::runtime::{Object, BOOL, NO, YES};
    use objc::{class, msg_send, sel, sel_impl};
    use std::ffi::{c_void, CStr, CString};
    use std::ptr::{null, null_mut};

    type CFRef = *const c_void;

    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    struct CGPoint {
        x: f64,
        y: f64,
    }
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    struct CGSize {
        w: f64,
        h: f64,
    }
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    struct CGRect {
        origin: CGPoint,
        size: CGSize,
    }
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    struct CGAffineTransform {
        a: f64,
        b: f64,
        c: f64,
        d: f64,
        tx: f64,
        ty: f64,
    }
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    struct CMTime {
        value: i64,
        timescale: i32,
        flags: u32,
        epoch: i64,
    }

    const CMTIME_VALID: u32 = 1;
    const CMTIME_INDEFINITE: u32 = 1 << 4;

    impl CMTime {
        fn secs(s: f32) -> CMTime {
            CMTime {
                value: (s.max(0.0) as f64 * 600.0) as i64,
                timescale: 600,
                flags: CMTIME_VALID,
                epoch: 0,
            }
        }
        fn zero() -> CMTime {
            CMTime {
                value: 0,
                timescale: 1,
                flags: CMTIME_VALID,
                epoch: 0,
            }
        }
        fn to_secs(self) -> Option<f32> {
            if self.flags & CMTIME_VALID == 0
                || self.flags & CMTIME_INDEFINITE != 0
                || self.timescale == 0
            {
                return None;
            }
            Some((self.value as f64 / self.timescale as f64) as f32)
        }
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFRelease(cf: CFRef);
    }
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGImageGetWidth(img: CFRef) -> usize;
        fn CGImageGetHeight(img: CFRef) -> usize;
        fn CGImageGetAlphaInfo(img: CFRef) -> u32;
        fn CGColorSpaceCreateDeviceRGB() -> CFRef;
        fn CGBitmapContextCreate(
            data: *mut c_void,
            w: usize,
            h: usize,
            bits: usize,
            row: usize,
            space: CFRef,
            info: u32,
        ) -> CFRef;
        fn CGContextDrawImage(ctx: CFRef, rect: CGRect, img: CFRef);
        fn CGBitmapContextCreateImage(ctx: CFRef) -> CFRef;
    }
    #[link(name = "ImageIO", kind = "framework")]
    extern "C" {
        fn CGImageSourceCreateWithURL(url: CFRef, options: CFRef) -> CFRef;
        fn CGImageSourceCreateThumbnailAtIndex(src: CFRef, index: usize, options: CFRef) -> CFRef;
        fn CGImageSourceCopyPropertiesAtIndex(src: CFRef, index: usize, options: CFRef) -> CFRef;
        static kCGImageSourceCreateThumbnailFromImageAlways: CFRef;
        static kCGImageSourceCreateThumbnailWithTransform: CFRef;
        static kCGImageSourceThumbnailMaxPixelSize: CFRef;
        static kCGImagePropertyPixelWidth: CFRef;
        static kCGImagePropertyPixelHeight: CFRef;
        static kCGImagePropertyOrientation: CFRef;
        fn CGImageDestinationCreateWithData(
            data: CFRef,
            kind: CFRef,
            count: usize,
            options: CFRef,
        ) -> CFRef;
        fn CGImageDestinationAddImage(dest: CFRef, img: CFRef, props: CFRef);
        fn CGImageDestinationFinalize(dest: CFRef) -> bool;
        static kCGImageDestinationLossyCompressionQuality: CFRef;
    }
    #[link(name = "AVFoundation", kind = "framework")]
    extern "C" {
        static AVMediaTypeVideo: *mut Object;
        static AVMediaTypeAudio: *mut Object;
        static AVFormatIDKey: *mut Object;
        static AVSampleRateKey: *mut Object;
        static AVNumberOfChannelsKey: *mut Object;
        static AVEncoderBitRateKey: *mut Object;
    }
    #[cfg(target_os = "ios")]
    #[link(name = "AVFoundation", kind = "framework")]
    extern "C" {
        static AVAudioSessionCategoryPlayAndRecord: *mut Object;
    }
    #[link(name = "CoreMedia", kind = "framework")]
    extern "C" {}
    #[link(name = "CoreVideo", kind = "framework")]
    extern "C" {
        static kCVPixelBufferPixelFormatTypeKey: CFRef;
        static kCVPixelBufferWidthKey: CFRef;
        static kCVPixelBufferHeightKey: CFRef;
        fn CVPixelBufferLockBaseAddress(pb: CFRef, flags: u64) -> i32;
        fn CVPixelBufferUnlockBaseAddress(pb: CFRef, flags: u64) -> i32;
        fn CVPixelBufferGetBaseAddress(pb: CFRef) -> *const u8;
        fn CVPixelBufferGetBytesPerRow(pb: CFRef) -> usize;
        fn CVPixelBufferGetWidth(pb: CFRef) -> usize;
        fn CVPixelBufferGetHeight(pb: CFRef) -> usize;
        fn CVBufferRelease(pb: CFRef);
    }
    #[link(name = "QuartzCore", kind = "framework")]
    extern "C" {
        fn CACurrentMediaTime() -> f64;
    }
    #[cfg(target_os = "macos")]
    #[link(name = "AppKit", kind = "framework")]
    extern "C" {
        static NSPasteboardTypePNG: *mut Object;
        static NSPasteboardTypeTIFF: *mut Object;
        static NSPasteboardURLReadingFileURLsOnlyKey: *mut Object;
    }
    #[link(name = "UniformTypeIdentifiers", kind = "framework")]
    extern "C" {}

    const BGRA: u32 = u32::from_be_bytes(*b"BGRA");

    unsafe fn ns(s: &str) -> *mut Object {
        let c = CString::new(s.replace('\0', "")).unwrap_or_default();
        msg_send![class!(NSString), stringWithUTF8String: c.as_ptr()]
    }

    #[cfg_attr(target_os = "ios", allow(dead_code))]
    unsafe fn from_ns(s: *mut Object) -> Option<String> {
        if s.is_null() {
            return None;
        }
        let p: *const std::os::raw::c_char = msg_send![s, UTF8String];
        if p.is_null() {
            return None;
        }
        Some(CStr::from_ptr(p).to_string_lossy().into_owned())
    }

    unsafe fn file_url(path: &Path) -> *mut Object {
        msg_send![class!(NSURL), fileURLWithPath: ns(&path.to_string_lossy())]
    }

    unsafe fn number(n: i64) -> *mut Object {
        msg_send![class!(NSNumber), numberWithLongLong: n]
    }

    unsafe fn yes() -> *mut Object {
        msg_send![class!(NSNumber), numberWithBool: YES]
    }

    unsafe fn dict(pairs: &[(*const c_void, *mut Object)]) -> *mut Object {
        let keys: Vec<*const c_void> = pairs.iter().map(|p| p.0).collect();
        let vals: Vec<*mut Object> = pairs.iter().map(|p| p.1).collect();
        msg_send![class!(NSDictionary), dictionaryWithObjects: vals.as_ptr() forKeys: keys.as_ptr() count: pairs.len()]
    }

    #[cfg_attr(target_os = "ios", allow(dead_code))]
    unsafe fn array(items: &[*mut Object]) -> *mut Object {
        msg_send![class!(NSArray), arrayWithObjects: items.as_ptr() count: items.len()]
    }

    /// Draw a CGImage into premultiplied RGBA memory (top row first).
    unsafe fn pixels(img: CFRef) -> Option<Rgba> {
        let (w, h) = (CGImageGetWidth(img), CGImageGetHeight(img));
        if w == 0 || h == 0 {
            return None;
        }
        let mut px = vec![0u8; w * h * 4];
        let space = CGColorSpaceCreateDeviceRGB();
        // kCGImageAlphaPremultipliedLast, default (big-endian) byte order: R G B A
        let ctx = CGBitmapContextCreate(px.as_mut_ptr() as *mut c_void, w, h, 8, w * 4, space, 1);
        CFRelease(space);
        if ctx.is_null() {
            return None;
        }
        CGContextDrawImage(
            ctx,
            CGRect {
                origin: CGPoint::default(),
                size: CGSize {
                    w: w as f64,
                    h: h as f64,
                },
            },
            img,
        );
        CFRelease(ctx);
        Some(Rgba {
            w: w as u32,
            h: h as u32,
            px,
        })
    }

    unsafe fn image_source(path: &Path) -> Option<CFRef> {
        let src = CGImageSourceCreateWithURL(file_url(path) as CFRef, null());
        (!src.is_null()).then_some(src)
    }

    unsafe fn video_track(asset: *mut Object) -> *mut Object {
        let tracks: *mut Object = msg_send![asset, tracksWithMediaType: AVMediaTypeVideo];
        if tracks.is_null() {
            return null_mut();
        }
        msg_send![tracks, firstObject]
    }

    /// Width, height (as shown, after rotation) and length in seconds.
    pub fn probe(path: &Path, kind: MediaKind) -> Result<(u32, u32, f32), String> {
        autoreleasepool(|| unsafe {
            match kind {
                MediaKind::File => Ok((0, 0, 0.0)),
                MediaKind::Audio => {
                    let asset: *mut Object = msg_send![class!(AVURLAsset), URLAssetWithURL: file_url(path) options: null_mut::<Object>()];
                    if asset.is_null() {
                        return Err("That sound can't be opened.".into());
                    }
                    let dur: CMTime = msg_send![asset, duration];
                    Ok((0, 0, dur.to_secs().unwrap_or(0.0)))
                }
                MediaKind::Image => {
                    let src = image_source(path).ok_or("That picture can't be opened.")?;
                    let props = CGImageSourceCopyPropertiesAtIndex(src, 0, null());
                    CFRelease(src);
                    if props.is_null() {
                        return Err("That picture can't be opened.".into());
                    }
                    let d = props as *mut Object;
                    let get = |k: CFRef| -> i64 {
                        let n: *mut Object = msg_send![d, objectForKey: k];
                        if n.is_null() {
                            0
                        } else {
                            msg_send![n, longLongValue]
                        }
                    };
                    let (w, h, orient) = (
                        get(kCGImagePropertyPixelWidth),
                        get(kCGImagePropertyPixelHeight),
                        get(kCGImagePropertyOrientation),
                    );
                    CFRelease(props);
                    if w <= 0 || h <= 0 {
                        return Err("That picture can't be opened.".into());
                    }
                    // EXIF orientations 5-8 are turned a quarter
                    Ok(if (5..=8).contains(&orient) {
                        (h as u32, w as u32, 0.0)
                    } else {
                        (w as u32, h as u32, 0.0)
                    })
                }
                MediaKind::Video => {
                    let asset: *mut Object = msg_send![class!(AVURLAsset), URLAssetWithURL: file_url(path) options: null_mut::<Object>()];
                    if asset.is_null() {
                        return Err("That video can't be opened.".into());
                    }
                    let playable: BOOL = msg_send![asset, isPlayable];
                    let track = video_track(asset);
                    if playable == NO || track.is_null() {
                        return Err("That video can't be played on this Mac.".into());
                    }
                    let dur: CMTime = msg_send![asset, duration];
                    let size: CGSize = msg_send![track, naturalSize];
                    let t: CGAffineTransform = msg_send![track, preferredTransform];
                    let turned = t.b.abs() > 0.5 && t.c.abs() > 0.5;
                    let (w, h) = (size.w.abs().round() as u32, size.h.abs().round() as u32);
                    Ok(if turned {
                        (h, w, dur.to_secs().unwrap_or(0.0))
                    } else {
                        (w, h, dur.to_secs().unwrap_or(0.0))
                    })
                }
            }
        })
    }

    /// A picture no larger than `max` on its longer side: the picture itself,
    /// or a still from early in the video.
    pub fn thumbnail(path: &Path, kind: MediaKind, max: u32) -> Option<Rgba> {
        autoreleasepool(|| unsafe {
            match kind {
                MediaKind::File | MediaKind::Audio => None,
                MediaKind::Image => {
                    let src = image_source(path)?;
                    let opts = dict(&[
                        (kCGImageSourceCreateThumbnailFromImageAlways, yes()),
                        (kCGImageSourceCreateThumbnailWithTransform, yes()),
                        (kCGImageSourceThumbnailMaxPixelSize, number(max as i64)),
                    ]);
                    let img = CGImageSourceCreateThumbnailAtIndex(src, 0, opts as CFRef);
                    CFRelease(src);
                    if img.is_null() {
                        return None;
                    }
                    let out = pixels(img);
                    CFRelease(img);
                    out
                }
                MediaKind::Video => {
                    let asset: *mut Object = msg_send![class!(AVURLAsset), URLAssetWithURL: file_url(path) options: null_mut::<Object>()];
                    if asset.is_null() {
                        return None;
                    }
                    let gen: *mut Object = msg_send![class!(AVAssetImageGenerator), assetImageGeneratorWithAsset: asset];
                    let _: () = msg_send![gen, setAppliesPreferredTrackTransform: YES];
                    let _: () =
                        msg_send![gen, setMaximumSize: CGSize { w: max as f64, h: max as f64 }];
                    let dur: CMTime = msg_send![asset, duration];
                    // a little way in: the very first frame is often black
                    let at = (dur.to_secs().unwrap_or(0.0) / 10.0).min(1.0);
                    let mut err: *mut Object = null_mut();
                    let img: CFRef = msg_send![gen, copyCGImageAtTime: CMTime::secs(at) actualTime: null_mut::<CMTime>() error: &mut err];
                    if img.is_null() {
                        return None;
                    }
                    let out = pixels(img);
                    CFRelease(img);
                    out
                }
            }
        })
    }

    /// A still from early in a video as a JPEG no larger than `max` on its
    /// longer side: sent with the video so others can show it without
    /// fetching the whole file.
    pub fn video_still_jpeg(path: &Path, max: u32) -> Option<Vec<u8>> {
        autoreleasepool(|| unsafe {
            let asset: *mut Object = msg_send![class!(AVURLAsset), URLAssetWithURL: file_url(path) options: null_mut::<Object>()];
            if asset.is_null() {
                return None;
            }
            let gen: *mut Object =
                msg_send![class!(AVAssetImageGenerator), assetImageGeneratorWithAsset: asset];
            let _: () = msg_send![gen, setAppliesPreferredTrackTransform: YES];
            let _: () = msg_send![gen, setMaximumSize: CGSize { w: max as f64, h: max as f64 }];
            let dur: CMTime = msg_send![asset, duration];
            // a little way in: the very first frame is often black
            let at = (dur.to_secs().unwrap_or(0.0) / 10.0).min(1.0);
            let mut err: *mut Object = null_mut();
            let img: CFRef = msg_send![gen, copyCGImageAtTime: CMTime::secs(at) actualTime: null_mut::<CMTime>() error: &mut err];
            if img.is_null() {
                return None;
            }
            let out = encode(img, "public.jpeg", Some(0.75));
            CFRelease(img);
            out
        })
    }

    /// The picture upright, no larger than `max` on its longer side, as a
    /// PNG when any of it is see-through, else a JPEG. Nothing of the
    /// original's metadata (where it was taken, the camera) is carried over;
    /// its colour profile is.
    pub fn converted(path: &Path, max: u32) -> Option<(Vec<u8>, &'static str)> {
        autoreleasepool(|| unsafe {
            let src = image_source(path)?;
            let opts = dict(&[
                (kCGImageSourceCreateThumbnailFromImageAlways, yes()),
                (kCGImageSourceCreateThumbnailWithTransform, yes()),
                (kCGImageSourceThumbnailMaxPixelSize, number(max as i64)),
            ]);
            let img = CGImageSourceCreateThumbnailAtIndex(src, 0, opts as CFRef);
            CFRelease(src);
            if img.is_null() {
                return None;
            }
            let out = if see_through(img) {
                encode(img, "public.png", None).map(|b| (b, "png"))
            } else {
                encode(img, "public.jpeg", Some(0.85)).map(|b| (b, "jpg"))
            };
            CFRelease(img);
            out
        })
    }

    /// Whether any pixel of the picture is (partly) see-through: one with an
    /// alpha channel is often fully solid all the same.
    /// Decoded pixels written as a file again: a JPEG, or a PNG when any of
    /// them is see-through. What the chat keeps of a picture decoded for
    /// the screen (files.rs, `kept_path`).
    pub fn picture_file(img: &Rgba) -> Option<Vec<u8>> {
        let (w, h) = (img.w as usize, img.h as usize);
        if w == 0 || h == 0 || img.px.len() != w * h * 4 {
            return None;
        }
        autoreleasepool(|| unsafe {
            let space = CGColorSpaceCreateDeviceRGB();
            // kCGImageAlphaPremultipliedLast, as `pixels` makes them; the
            // context only reads them
            let ctx =
                CGBitmapContextCreate(img.px.as_ptr() as *mut c_void, w, h, 8, w * 4, space, 1);
            CFRelease(space);
            if ctx.is_null() {
                return None;
            }
            let cg = CGBitmapContextCreateImage(ctx);
            CFRelease(ctx);
            if cg.is_null() {
                return None;
            }
            let out = if img.px.chunks_exact(4).all(|p| p[3] == 255) {
                encode(cg, "public.jpeg", Some(0.9))
            } else {
                encode(cg, "public.png", None)
            };
            CFRelease(cg);
            out
        })
    }

    unsafe fn see_through(img: CFRef) -> bool {
        // kCGImageAlphaPremultipliedLast/First, Last, First, Only
        if !matches!(CGImageGetAlphaInfo(img), 1..=4 | 7) {
            return false;
        }
        pixels(img).is_some_and(|p| p.px.chunks_exact(4).any(|c| c[3] < 255))
    }

    /// The picture written as `uti` ("public.jpeg", "public.png"), with
    /// that lossy quality when given.
    unsafe fn encode(img: CFRef, uti: &str, quality: Option<f64>) -> Option<Vec<u8>> {
        let data: *mut Object = msg_send![class!(NSMutableData), data];
        let dest = CGImageDestinationCreateWithData(data as CFRef, ns(uti) as CFRef, 1, null());
        if dest.is_null() {
            return None;
        }
        let props = match quality {
            Some(q) => {
                let q: *mut Object = msg_send![class!(NSNumber), numberWithDouble: q];
                dict(&[(kCGImageDestinationLossyCompressionQuality, q)]) as CFRef
            }
            None => null(),
        };
        CGImageDestinationAddImage(dest, img, props);
        let ok = CGImageDestinationFinalize(dest);
        CFRelease(dest);
        if !ok {
            return None;
        }
        let len: usize = msg_send![data, length];
        let bytes: *const u8 = msg_send![data, bytes];
        if bytes.is_null() || len == 0 {
            return None;
        }
        Some(std::slice::from_raw_parts(bytes, len).to_vec())
    }

    /// A voice message being recorded with AVAudioRecorder, as AAC in an
    /// ".m4a" file.
    #[cfg_attr(test, allow(dead_code))]
    pub struct Recorder {
        rec: *mut Object,
        path: PathBuf,
        started: web_time::Instant,
    }

    /// Whether the microphone may be used. The first time, the system asks
    /// the person (the answer counts from the next press).
    #[cfg_attr(test, allow(dead_code))]
    pub fn mic_access() -> MicAccess {
        unsafe {
            let st: isize = msg_send![class!(AVCaptureDevice), authorizationStatusForMediaType: AVMediaTypeAudio];
            match st {
                3 => MicAccess::Granted,
                0 => {
                    let done = block::ConcreteBlock::new(|_: BOOL| {}).copy();
                    let _: () = msg_send![class!(AVCaptureDevice), requestAccessForMediaType: AVMediaTypeAudio completionHandler: &*done];
                    MicAccess::Asking
                }
                _ => MicAccess::Denied,
            }
        }
    }

    #[cfg_attr(test, allow(dead_code))]
    impl Recorder {
        /// Start recording into a new file in `dir`.
        pub fn start(dir: &Path) -> Result<Recorder, String> {
            wb_fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            let path = dir.join(voice_name("m4a"));
            // iPad: the app's sound has to be allowed to record first (and
            // still come out of the speaker, not the earpiece)
            #[cfg(target_os = "ios")]
            unsafe {
                let session: *mut Object = msg_send![class!(AVAudioSession), sharedInstance];
                let mut err: *mut Object = null_mut();
                // DefaultToSpeaker | AllowBluetooth
                let _: BOOL = msg_send![session, setCategory: AVAudioSessionCategoryPlayAndRecord withOptions: 0x8usize | 0x4 error: &mut err];
                let _: BOOL = msg_send![session, setActive: YES error: &mut err];
            }
            autoreleasepool(|| unsafe {
                const AAC: i64 = u32::from_be_bytes(*b"aac ") as i64;
                let settings = dict(&[
                    (AVFormatIDKey as CFRef, number(AAC)),
                    (AVSampleRateKey as CFRef, number(44100)),
                    (AVNumberOfChannelsKey as CFRef, number(1)),
                    (AVEncoderBitRateKey as CFRef, number(64000)),
                ]);
                let rec: *mut Object = msg_send![class!(AVAudioRecorder), alloc];
                let mut err: *mut Object = null_mut();
                let rec: *mut Object =
                    msg_send![rec, initWithURL: file_url(&path) settings: settings error: &mut err];
                if rec.is_null() {
                    return Err("The microphone can't be used.".into());
                }
                let _: () = msg_send![rec, setMeteringEnabled: YES];
                // it stops by itself at the longest a voice message can be,
                // even when the app isn't drawing (a hidden window) to stop it
                let ok: BOOL = msg_send![rec, recordForDuration: super::VOICE_MAX_SECS as f64];
                if ok == NO {
                    let _: () = msg_send![rec, release];
                    return Err("The microphone can't be used.".into());
                }
                Ok(Recorder {
                    rec,
                    path,
                    started: web_time::Instant::now(),
                })
            })
        }

        /// How long it has been recording. (Once it stopped by itself at
        /// VOICE_MAX_SECS the recorder says 0: then as long as it ran.)
        pub fn secs(&self) -> f32 {
            let (on, t): (BOOL, f64) = unsafe {
                (
                    msg_send![self.rec, isRecording],
                    msg_send![self.rec, currentTime],
                )
            };
            if on == NO {
                return self
                    .started
                    .elapsed()
                    .as_secs_f32()
                    .min(super::VOICE_MAX_SECS);
            }
            t as f32
        }

        /// How loud it is now, 0..1.
        pub fn level(&self) -> f32 {
            unsafe {
                let _: () = msg_send![self.rec, updateMeters];
                let db: f32 = msg_send![self.rec, averagePowerForChannel: 0usize];
                ((db + 50.0) / 50.0).clamp(0.0, 1.0)
            }
        }

        /// Stop and give the finished file.
        pub fn stop(self) -> Option<PathBuf> {
            unsafe {
                let _: () = msg_send![self.rec, stop];
            }
            self.path.fs_exists().then(|| self.path.clone())
        }

        /// Stop and throw the recording away.
        pub fn cancel(self) {
            unsafe {
                let _: () = msg_send![self.rec, stop];
                let _: BOOL = msg_send![self.rec, deleteRecording];
            }
            let _ = wb_fs::remove_file(&self.path);
        }
    }

    impl Drop for Recorder {
        fn drop(&mut self) {
            unsafe {
                let _: () = msg_send![self.rec, release];
            }
        }
    }

    #[cfg(all(target_os = "macos", not(test)))]
    /// The system file picker for one .zip file (a Slack export). Blocks
    /// until the person chooses or cancels. Main thread only.
    pub fn pick_zip(message: &str) -> Option<PathBuf> {
        autoreleasepool(|| unsafe {
            let panel: *mut Object = msg_send![class!(NSOpenPanel), openPanel];
            let _: () = msg_send![panel, setAllowsMultipleSelection: NO];
            let _: () = msg_send![panel, setCanChooseDirectories: NO];
            let _: () = msg_send![panel, setCanChooseFiles: YES];
            let _: () = msg_send![panel, setMessage: ns(message)];
            let t: *mut Object = msg_send![class!(UTType), typeWithFilenameExtension: ns("zip")];
            if !t.is_null() {
                let _: () = msg_send![panel, setAllowedContentTypes: array(&[t])];
            }
            let r: isize = msg_send![panel, runModal];
            if r != 1 {
                return None;
            }
            let urls: *mut Object = msg_send![panel, URLs];
            let n: usize = msg_send![urls, count];
            if n == 0 {
                return None;
            }
            let u: *mut Object = msg_send![urls, objectAtIndex: 0usize];
            from_ns(msg_send![u, path]).map(PathBuf::from)
        })
    }

    /// The system file picker for files to send (several at once, any
    /// kind). Blocks until the person chooses or cancels. Main thread only.
    #[cfg(target_os = "macos")]
    pub fn pick_files() -> Vec<PathBuf> {
        autoreleasepool(|| unsafe {
            let panel: *mut Object = msg_send![class!(NSOpenPanel), openPanel];
            let _: () = msg_send![panel, setAllowsMultipleSelection: YES];
            let _: () = msg_send![panel, setCanChooseDirectories: NO];
            let _: () = msg_send![panel, setCanChooseFiles: YES];
            let _: () = msg_send![panel, setMessage: ns(crate::i18n::tr("Choose files to send"))];
            let r: isize = msg_send![panel, runModal];
            if r != 1 {
                return vec![];
            }
            let urls: *mut Object = msg_send![panel, URLs];
            let n: usize = msg_send![urls, count];
            (0..n)
                .filter_map(|i| {
                    let u: *mut Object = msg_send![urls, objectAtIndex: i];
                    from_ns(msg_send![u, path]).map(PathBuf::from)
                })
                .collect()
        })
    }

    /// The file picker for pictures and PDFs to put on a whiteboard
    /// (several at once). Blocks like `pick_files`.
    #[cfg(target_os = "macos")]
    #[cfg_attr(test, allow(dead_code))]
    pub fn pick_board_files() -> Vec<PathBuf> {
        autoreleasepool(|| unsafe {
            let panel: *mut Object = msg_send![class!(NSOpenPanel), openPanel];
            let _: () = msg_send![panel, setAllowsMultipleSelection: YES];
            let _: () = msg_send![panel, setCanChooseDirectories: NO];
            let _: () = msg_send![panel, setCanChooseFiles: YES];
            let _: () =
                msg_send![panel, setMessage: ns(crate::i18n::tr("Choose pictures or PDFs"))];
            let types: Vec<*mut Object> = super::IMAGE_EXTS
                .iter()
                .chain(std::iter::once(&"pdf"))
                .map(|e| msg_send![class!(UTType), typeWithFilenameExtension: ns(e)])
                .filter(|t: &*mut Object| !t.is_null())
                .collect();
            if !types.is_empty() {
                let _: () = msg_send![panel, setAllowedContentTypes: array(&types)];
            }
            let r: isize = msg_send![panel, runModal];
            if r != 1 {
                return vec![];
            }
            let urls: *mut Object = msg_send![panel, URLs];
            let n: usize = msg_send![urls, count];
            (0..n)
                .filter_map(|i| {
                    let u: *mut Object = msg_send![urls, objectAtIndex: i];
                    from_ns(msg_send![u, path]).map(PathBuf::from)
                })
                .collect()
        })
    }

    /// One picture (a profile photo, the bot's icon); `message` is the
    /// panel's message, translated.
    #[cfg(all(target_os = "macos", not(test)))]
    pub fn pick_picture(message: &str) -> Option<PathBuf> {
        autoreleasepool(|| unsafe {
            let panel: *mut Object = msg_send![class!(NSOpenPanel), openPanel];
            let _: () = msg_send![panel, setAllowsMultipleSelection: NO];
            let _: () = msg_send![panel, setCanChooseDirectories: NO];
            let _: () = msg_send![panel, setCanChooseFiles: YES];
            let _: () = msg_send![panel, setMessage: ns(message)];
            let types: Vec<*mut Object> = PHOTO_EXTS
                .iter()
                .map(|e| msg_send![class!(UTType), typeWithFilenameExtension: ns(e)])
                .filter(|t: &*mut Object| !t.is_null())
                .collect();
            if !types.is_empty() {
                let _: () = msg_send![panel, setAllowedContentTypes: array(&types)];
            }
            let r: isize = msg_send![panel, runModal];
            if r != 1 {
                return None;
            }
            let urls: *mut Object = msg_send![panel, URLs];
            let n: usize = msg_send![urls, count];
            if n == 0 {
                return None;
            }
            let u: *mut Object = msg_send![urls, objectAtIndex: 0usize];
            from_ns(msg_send![u, path]).map(PathBuf::from)
        })
    }

    // iPad: its pickers open over the app and answer later
    // (`crate::os::start_pick`), so these are never asked
    #[cfg(target_os = "ios")]
    pub fn pick_files() -> Vec<PathBuf> {
        vec![]
    }
    #[cfg(target_os = "ios")]
    pub fn pick_board_files() -> Vec<PathBuf> {
        vec![]
    }
    #[cfg(all(target_os = "ios", not(test)))]
    pub fn pick_picture(_message: &str) -> Option<PathBuf> {
        None
    }
    #[cfg(all(target_os = "ios", not(test)))]
    pub fn pick_zip(_message: &str) -> Option<PathBuf> {
        None
    }

    #[cfg(target_os = "ios")]
    #[link(name = "UIKit", kind = "framework")]
    extern "C" {
        fn UIImagePNGRepresentation(image: *mut Object) -> *mut Object;
    }

    /// iPad: a picture on the clipboard (a screenshot, a photo copied in
    /// Photos or Safari), or else files copied in Files. Reading it may
    /// make iOS ask once whether the app may paste from the other app.
    #[cfg(target_os = "ios")]
    #[cfg_attr(test, allow(dead_code))]
    pub fn pasteboard() -> Pasted {
        autoreleasepool(|| unsafe {
            let mut out = Pasted::default();
            let pb: *mut Object = msg_send![class!(UIPasteboard), generalPasteboard];
            // (asking whether there is one doesn't make iOS ask)
            let has: BOOL = msg_send![pb, hasImages];
            if has == NO {
                out.files = crate::os::pasteboard_files();
                return out;
            }
            let img: *mut Object = msg_send![pb, image];
            if img.is_null() {
                return out;
            }
            let data = UIImagePNGRepresentation(img);
            if !data.is_null() {
                let len: usize = msg_send![data, length];
                let bytes: *const u8 = msg_send![data, bytes];
                if len > 0 && !bytes.is_null() {
                    out.png = Some(std::slice::from_raw_parts(bytes, len).to_vec());
                }
            }
            out
        })
    }

    /// Files or a picture on the clipboard.
    #[cfg(target_os = "macos")]
    #[cfg_attr(test, allow(dead_code))]
    pub fn pasteboard() -> Pasted {
        autoreleasepool(|| unsafe {
            let mut out = Pasted::default();
            let pb: *mut Object = msg_send![class!(NSPasteboard), generalPasteboard];
            let classes = array(&[class!(NSURL) as *const _ as *mut Object]);
            let opts = dict(&[(NSPasteboardURLReadingFileURLsOnlyKey as CFRef, yes())]);
            let urls: *mut Object = msg_send![pb, readObjectsForClasses: classes options: opts];
            if !urls.is_null() {
                let n: usize = msg_send![urls, count];
                for i in 0..n {
                    let u: *mut Object = msg_send![urls, objectAtIndex: i];
                    if let Some(p) = from_ns(msg_send![u, path]) {
                        out.files.push(PathBuf::from(p));
                    }
                }
            }
            if !out.files.is_empty() {
                return out;
            }
            let data: *mut Object = msg_send![pb, dataForType: NSPasteboardTypePNG];
            if !data.is_null() {
                out.png = data_bytes(data);
            } else {
                let tiff: *mut Object = msg_send![pb, dataForType: NSPasteboardTypeTIFF];
                if !tiff.is_null() {
                    out.png = data_bytes(tiff).and_then(clipboard_tiff);
                }
            }
            out
        })
    }

    /// An NSData's bytes; None when it's empty.
    #[cfg(target_os = "macos")]
    unsafe fn data_bytes(data: *mut Object) -> Option<Vec<u8>> {
        let len: usize = msg_send![data, length];
        let bytes: *const u8 = msg_send![data, bytes];
        (len > 0 && !bytes.is_null()).then(|| std::slice::from_raw_parts(bytes, len).to_vec())
    }

    /// What a paste hands the message box for a TIFF picture on the
    /// clipboard (some apps copy only that): the TIFF as it is. It is made
    /// a PNG when the attachment is prepared (`png_from_tiff`), on the
    /// media thread: a big one took a moment, and the window froze.
    #[cfg(target_os = "macos")]
    pub fn clipboard_tiff(tiff: Vec<u8>) -> Option<Vec<u8>> {
        (!tiff.is_empty()).then_some(tiff)
    }

    /// A TIFF picture as a PNG. Any thread.
    #[cfg(target_os = "macos")]
    pub fn png_from_tiff(tiff: &[u8]) -> Option<Vec<u8>> {
        autoreleasepool(|| unsafe {
            let data: *mut Object =
                msg_send![class!(NSData), dataWithBytes: tiff.as_ptr() length: tiff.len()];
            if data.is_null() {
                return None;
            }
            let rep: *mut Object = msg_send![class!(NSBitmapImageRep), imageRepWithData: data];
            if rep.is_null() {
                return None;
            }
            // NSBitmapImageFileTypePNG
            let png: *mut Object =
                msg_send![rep, representationUsingType: 4usize properties: dict(&[])];
            if png.is_null() {
                return None;
            }
            data_bytes(png)
        })
    }

    /// A video playing inside the app: AVPlayer makes the sound, and frames
    /// are copied out for an egui texture. Main thread.
    pub struct Player {
        player: *mut Object,
        item: *mut Object,
        output: *mut Object,
        muted: bool,
        /// The track's turn: the output hands frames over as they were
        /// stored, so a phone video filmed turned is turned upright here.
        turn: [i8; 4],
        /// frames a second as the track says (0 when it doesn't)
        fps: f32,
        /// the last frame handed out: its pixels are written over for the
        /// next one once egui has let go of it
        frame: std::sync::Arc<egui::ColorImage>,
        /// the video time `frame` was handed out at (`next_frame_in`)
        shown: Option<f64>,
    }

    impl Player {
        /// `w`×`h` is the size frames come out at, upright (keep the
        /// video's shape as shown). None when there's nothing AVFoundation
        /// can play in the file.
        pub fn new(path: &Path, w: u32, h: u32) -> Option<Player> {
            autoreleasepool(|| unsafe {
                let asset: *mut Object = msg_send![class!(AVURLAsset), URLAssetWithURL: file_url(path) options: null_mut::<Object>()];
                if asset.is_null() {
                    return None;
                }
                let playable: BOOL = msg_send![asset, isPlayable];
                if playable == NO {
                    return None;
                }
                let item: *mut Object = msg_send![class!(AVPlayerItem), playerItemWithAsset: asset];
                if item.is_null() {
                    return None;
                }
                let _: *mut Object = msg_send![item, retain];
                let track = video_track(asset);
                let (turn, fps) = if track.is_null() {
                    ([1, 0, 0, 1], 0.0)
                } else {
                    let t: CGAffineTransform = msg_send![track, preferredTransform];
                    let fps: f32 = msg_send![track, nominalFrameRate];
                    (super::quarter_turn(t.a, t.b, t.c, t.d), fps)
                };
                // frames are scaled before they're turned: a quarter turn
                // asks for the stored shape
                let (w, h) = if turn[0] == 0 { (h, w) } else { (w, h) };
                let attrs = dict(&[
                    (kCVPixelBufferPixelFormatTypeKey, number(BGRA as i64)),
                    (kCVPixelBufferWidthKey, number(w.max(2) as i64)),
                    (kCVPixelBufferHeightKey, number(h.max(2) as i64)),
                ]);
                let output: *mut Object = msg_send![class!(AVPlayerItemVideoOutput), alloc];
                let output: *mut Object = msg_send![output, initWithPixelBufferAttributes: attrs];
                let _: () = msg_send![item, addOutput: output];
                let player: *mut Object = msg_send![class!(AVPlayer), alloc];
                let player: *mut Object = msg_send![player, initWithPlayerItem: item];
                Some(Player {
                    player,
                    item,
                    output,
                    muted: false,
                    turn,
                    fps,
                    frame: Default::default(),
                    shown: None,
                })
            })
        }

        /// The newest frame, when one is due that hasn't been handed out
        /// yet. Its pixels are the last frame's, written over, when that
        /// one is no longer held anywhere.
        pub fn frame(&mut self) -> Option<std::sync::Arc<egui::ColorImage>> {
            autoreleasepool(|| unsafe {
                let t: CMTime = msg_send![self.output, itemTimeForHostTime: CACurrentMediaTime()];
                let due: BOOL = msg_send![self.output, hasNewPixelBufferForItemTime: t];
                if due == NO {
                    return None;
                }
                let pb: CFRef = msg_send![self.output, copyPixelBufferForItemTime: t itemTimeForDisplay: null_mut::<CMTime>()];
                if pb.is_null() {
                    return None;
                }
                CVPixelBufferLockBaseAddress(pb, 1);
                let (w, h, row) = (
                    CVPixelBufferGetWidth(pb),
                    CVPixelBufferGetHeight(pb),
                    CVPixelBufferGetBytesPerRow(pb),
                );
                let base = CVPixelBufferGetBaseAddress(pb);
                let src: &[u8] = if base.is_null() || w == 0 || h == 0 {
                    &[]
                } else {
                    std::slice::from_raw_parts(base, row * (h - 1) + w * 4)
                };
                // the texture still holds the last frame: a new buffer
                if std::sync::Arc::get_mut(&mut self.frame).is_none() {
                    self.frame = Default::default();
                }
                if let Some(out) = std::sync::Arc::get_mut(&mut self.frame) {
                    super::bgra_frame_into(src, w, h, row, self.turn, out);
                }
                CVPixelBufferUnlockBaseAddress(pb, 1);
                CVBufferRelease(pb);
                self.shown = t.to_secs().map(f64::from);
                Some(self.frame.clone())
            })
        }

        /// How long until the next frame is due while it plays; None when
        /// the video doesn't say its frame rate.
        pub fn next_frame_in(&self) -> Option<std::time::Duration> {
            if self.fps <= 0.0 {
                return None;
            }
            let t: CMTime =
                unsafe { msg_send![self.output, itemTimeForHostTime: CACurrentMediaTime()] };
            Some(super::until_next_frame(
                t.to_secs()? as f64,
                self.fps,
                self.shown,
            ))
        }

        pub fn play(&mut self) {
            unsafe {
                // at the end, start over
                if self.duration() > 0.0 && self.position() >= self.duration() - 0.05 {
                    self.seek(0.0);
                }
                let _: () = msg_send![self.player, play];
            }
        }

        pub fn pause(&mut self) {
            unsafe {
                let _: () = msg_send![self.player, pause];
            }
        }

        pub fn playing(&self) -> bool {
            let rate: f32 = unsafe { msg_send![self.player, rate] };
            rate != 0.0
        }

        pub fn position(&self) -> f32 {
            let t: CMTime = unsafe { msg_send![self.player, currentTime] };
            t.to_secs().unwrap_or(0.0)
        }

        /// 0 until the video has loaded.
        pub fn duration(&self) -> f32 {
            let t: CMTime = unsafe { msg_send![self.item, duration] };
            t.to_secs().unwrap_or(0.0)
        }

        pub fn seek(&mut self, secs: f32) {
            unsafe {
                let _: () = msg_send![self.player, seekToTime: CMTime::secs(secs) toleranceBefore: CMTime::zero() toleranceAfter: CMTime::zero()];
            }
        }

        pub fn set_muted(&mut self, muted: bool) {
            self.muted = muted;
            unsafe {
                let _: () = msg_send![self.player, setMuted: if muted { YES } else { NO }];
            }
        }

        pub fn muted(&self) -> bool {
            self.muted
        }

        /// The video turned out not to play (AVPlayerItemStatusFailed).
        pub fn failed(&self) -> bool {
            let status: isize = unsafe { msg_send![self.item, status] };
            status == 2
        }
    }

    impl Drop for Player {
        fn drop(&mut self) {
            unsafe {
                let _: () = msg_send![self.player, pause];
                let _: () =
                    msg_send![self.player, replaceCurrentItemWithPlayerItem: null_mut::<Object>()];
                let _: () = msg_send![self.player, release];
                let _: () = msg_send![self.output, release];
                let _: () = msg_send![self.item, release];
            }
        }
    }
}

/// A frame handed over without copying is the same picture as a copy of
/// it, also when its buffer has room past the pixels.
#[cfg(test)]
#[test]
fn a_frame_handed_over_is_the_same_picture() {
    let px: Vec<u8> = (0..3 * 2 * 4).map(|i| (i * 7) as u8).collect();
    let frame = Rgba { w: 3, h: 2, px };
    let want = frame.to_color_image();
    let ptr = frame.px.as_ptr();
    let got = frame.into_color_image();
    assert_eq!(got, want);
    assert_eq!(got.pixels.as_ptr() as *const u8, ptr, "nothing copied");
    // capacity not a whole number of pixels: copied, still the same
    let mut px = Vec::with_capacity(3 * 2 * 4 + 1);
    px.extend((0..3 * 2 * 4).map(|i| (i * 7) as u8));
    assert_eq!(Rgba { w: 3, h: 2, px }.into_color_image(), want);
}

/// A video frame stored turned comes out upright, for each turn a phone or
/// an editor writes, and a transform that isn't a whole turn is left alone.
/// The decoder's BGRA becomes RGBA, rows padded past the picture are
/// skipped, and the same buffer is used again when it is the right size.
#[cfg(test)]
#[test]
fn video_frames_are_turned_upright() {
    // 3×2 BGRA with rows 16 bytes apart, one value per pixel in the red
    // byte (and its double in the blue):
    //   1 2 3
    //   4 5 6
    let src: Vec<u8> = [[1u8, 2, 3], [4, 5, 6]]
        .iter()
        .flat_map(|r| {
            let mut line: Vec<u8> = r.iter().flat_map(|&v| [v * 2, 0, v, 0]).collect();
            line.extend([9; 4]);
            line
        })
        .collect();
    let rows = |r: &egui::ColorImage| -> Vec<Vec<u8>> {
        r.pixels
            .chunks(r.size[0])
            .map(|row| row.iter().map(|p| p.r()).collect())
            .collect()
    };
    // AVFoundation's transforms (a, b, c, d) as phones write them
    let cases: [((f64, f64, f64, f64), Vec<Vec<u8>>); 5] = [
        ((1.0, 0.0, 0.0, 1.0), vec![vec![1, 2, 3], vec![4, 5, 6]]),
        // a quarter turn clockwise: an iPhone held upright
        (
            (0.0, 1.0, -1.0, 0.0),
            vec![vec![4, 1], vec![5, 2], vec![6, 3]],
        ),
        ((-1.0, 0.0, 0.0, -1.0), vec![vec![6, 5, 4], vec![3, 2, 1]]),
        (
            (0.0, -1.0, 1.0, 0.0),
            vec![vec![3, 6], vec![2, 5], vec![1, 4]],
        ),
        // mirrored left to right
        ((-1.0, 0.0, 0.0, 1.0), vec![vec![3, 2, 1], vec![6, 5, 4]]),
    ];
    let mut out = egui::ColorImage::default();
    for ((a, b, c, d), want) in cases {
        bgra_frame_into(&src, 3, 2, 16, quarter_turn(a, b, c, d), &mut out);
        assert_eq!(rows(&out), want, "transform {:?}", (a, b, c, d));
        assert_eq!(out.pixels.len(), 6);
        assert!(
            out.pixels
                .iter()
                .all(|p| p.b() == p.r() * 2 && p.g() == 0 && p.a() == 255),
            "BGRA read as opaque RGBA"
        );
    }
    let ptr = out.pixels.as_ptr();
    bgra_frame_into(&src, 3, 2, 16, [1, 0, 0, 1], &mut out);
    assert_eq!(out.pixels.as_ptr(), ptr, "the same buffer again");
    // a frame with no pixels comes out black, not garbage
    bgra_frame_into(&[], 3, 2, 16, [1, 0, 0, 1], &mut out);
    assert!(out.pixels.iter().all(|p| *p == egui::Color32::BLACK));
    assert_eq!(quarter_turn(0.7, 0.7, -0.7, 0.7), [1, 0, 0, 1]);
}

/// The window is drawn again when a video's next frame is due: a 30 fps
/// video about every 33 ms, a 240 fps one no oftener than 60 times a second.
#[cfg(test)]
#[test]
fn the_next_video_frame_is_waited_for() {
    let ms = |d: std::time::Duration| d.as_secs_f64() * 1000.0;
    // the frame of this beat already shown
    let on_time = |t: f64| Some(t);
    assert!((ms(until_next_frame(0.0, 30.0, on_time(0.0))) - 35.33).abs() < 0.1);
    // 10 ms into a frame: the rest of it
    assert!((ms(until_next_frame(1.010, 30.0, on_time(1.005))) - 25.33).abs() < 0.1);
    assert!(ms(until_next_frame(5.0, 240.0, on_time(5.0))) >= 16.6);
    assert!(ms(until_next_frame(0.0333, 30.0, on_time(0.0333))) >= 4.0);
    // a phone video's frame not there on its beat: looked for again soon,
    // not a whole frame later
    let beat = 1.0 + 1.0 / 30.0;
    let late = ms(until_next_frame(beat + 0.002, 30.0, Some(beat - 0.03)));
    assert!((4.0..=6.0).contains(&late), "{late}");
    assert!(
        ms(until_next_frame(0.002, 30.0, None)) <= 6.0,
        "no frame yet"
    );
    // half a frame late it waits for the next beat again
    let given_up = ms(until_next_frame(beat + 0.020, 30.0, Some(beat - 0.03)));
    assert!((given_up - 15.33).abs() < 0.1, "{given_up}");
}

/// A picture decoded for the screen, written as a file again, reads back
/// at its size and colours: a JPEG when solid, a PNG (colours kept) when
/// any of it is see-through. The file has no ending.
#[cfg(test)]
#[test]
fn a_decoded_picture_written_again_reads_back() {
    let dir = std::env::temp_dir().join(format!("wb-picture-file-{}", std::process::id()));
    wb_fs::create_dir_all(&dir).unwrap();
    let (w, h) = (40u32, 30u32);
    let solid = Rgba {
        w,
        h,
        px: (0..w * h).flat_map(|_| [200u8, 60, 20, 255]).collect(),
    };
    let bytes = picture_file(&solid).expect("written");
    assert_eq!(&bytes[..2], &[0xFF, 0xD8], "a JPEG");
    let p = dir.join("solid");
    wb_fs::write(&p, &bytes).unwrap();
    let back = thumbnail(&p, MediaKind::Image, 720).expect("read back");
    assert_eq!((back.w, back.h), (w, h), "not enlarged");
    let c = &back.px[(15 * w as usize + 20) * 4..][..4];
    assert!(
        c[0].abs_diff(200) < 8 && c[1].abs_diff(60) < 8 && c[2].abs_diff(20) < 8 && c[3] == 255,
        "{c:?}"
    );
    // half see-through red, premultiplied
    let clear = Rgba {
        w,
        h,
        px: (0..w * h).flat_map(|_| [128u8, 0, 0, 128]).collect(),
    };
    let bytes = picture_file(&clear).expect("written");
    assert_eq!(&bytes[1..4], b"PNG");
    let p = dir.join("clear");
    wb_fs::write(&p, &bytes).unwrap();
    let back = thumbnail(&p, MediaKind::Image, 720).expect("read back");
    let c = &back.px[..4];
    assert!(c[0].abs_diff(128) <= 2 && c[3].abs_diff(128) <= 2, "{c:?}");
    let _ = wb_fs::remove_dir_all(&dir);
}

/// A photo from the camera goes as a JPEG of the same size, whatever the
/// system (ImageIO on macOS, the `image` crate elsewhere).
#[cfg(test)]
#[test]
fn a_camera_photo_becomes_a_jpeg_of_its_size() {
    let (w, h) = (62u32, 40u32);
    let rgba: Vec<u8> = (0..w * h)
        .flat_map(|i| {
            if i % w < w / 2 && i / w < h / 2 {
                [220, 20, 20, 255]
            } else {
                [20, 20, 220, 255]
            }
        })
        .collect();
    let bmp = bmp_from_rgba(w, h, &rgba);
    // three bytes a pixel, rows padded to 188 bytes
    assert_eq!(bmp.len(), 54 + 188 * 40);
    let dir = std::env::temp_dir().join(format!("wb-media-bmp-{:x}", wb_sync::random_u64()));
    wb_fs::create_dir_all(&dir).unwrap();
    let p = dir.join("Photo.bmp");
    wb_fs::write(&p, &bmp).unwrap();
    let (jpeg, ext) = converted_for_sending(&p).expect("converted");
    assert_eq!(ext, "jpg");
    let j = dir.join("Photo.jpg");
    wb_fs::write(&j, jpeg).unwrap();
    assert_eq!(probe(&j, MediaKind::Image).unwrap(), (w, h, 0.0));
    // red at the top left only: neither upside down nor mirrored
    let t = thumbnail(&j, MediaKind::Image, w).unwrap();
    let at = |x: u32, y: u32| &t.px[((y * t.w + x) * 4) as usize..][..3];
    assert!(at(5, 5)[0] > 170 && at(5, 5)[2] < 90, "{:?}", at(5, 5));
    for (x, y) in [(5, 35), (55, 5), (55, 35)] {
        assert!(at(x, y)[2] > 170 && at(x, y)[0] < 90, "{:?}", at(x, y));
    }
    let _ = wb_fs::remove_dir_all(&dir);
}

#[cfg(all(test, not(target_os = "macos")))]
mod other_tests {
    use super::*;

    fn temp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("wb-media-{}-{:x}", tag, wb_sync::random_u64()));
        wb_fs::create_dir_all(&d).unwrap();
        d
    }

    /// A 400×300 picture: red on the left half, blue on the right.
    fn picture() -> image::RgbaImage {
        let mut img = image::RgbaImage::new(400, 300);
        for (x, _, p) in img.enumerate_pixels_mut() {
            *p = if x < 200 {
                image::Rgba([220, 20, 20, 255])
            } else {
                image::Rgba([20, 20, 220, 255])
            };
        }
        img
    }

    #[test]
    fn pictures_of_each_kind_are_measured_and_shrunk() {
        let dir = temp("pic");
        let rgb = image::DynamicImage::ImageRgba8(picture()).into_rgb8();
        for name in ["pic.png", "pic.jpg", "pic.gif", "pic.bmp", "pic.tiff"] {
            let p = dir.join(name);
            if name.ends_with(".png") {
                picture().save(&p).unwrap();
            } else {
                rgb.save(&p).unwrap();
            }
            assert_eq!(kind_of(&p), MediaKind::Image);
            assert_eq!(
                probe(&p, MediaKind::Image).unwrap(),
                (400, 300, 0.0),
                "{}",
                name
            );
            let t = thumbnail(&p, MediaKind::Image, 100).unwrap();
            assert_eq!((t.w, t.h), (100, 75), "{}", name);
            assert_eq!(t.px.len(), 100 * 75 * 4);
            // left is red, right is blue, the top row first
            let at = |x: u32, y: u32| {
                &t.px[((y * t.w + x) * 4) as usize..((y * t.w + x) * 4 + 4) as usize]
            };
            assert!(
                at(10, 10)[0] > 180 && at(10, 10)[2] < 60,
                "{} {:?}",
                name,
                at(10, 10)
            );
            assert!(
                at(90, 60)[2] > 180 && at(90, 60)[0] < 60,
                "{} {:?}",
                name,
                at(90, 60)
            );
            // never made larger than it is
            let big = thumbnail(&p, MediaKind::Image, 1000).unwrap();
            assert_eq!((big.w, big.h), (400, 300), "{}", name);
        }
        // the contents decide, not the name
        let named_wrong = dir.join("really-a-png.jpg");
        picture()
            .save_with_format(&named_wrong, image::ImageFormat::Png)
            .unwrap();
        assert_eq!(
            probe(&named_wrong, MediaKind::Image).unwrap(),
            (400, 300, 0.0)
        );
        // not a picture at all
        let bad = dir.join("bad.png");
        wb_fs::write(&bad, b"not a picture").unwrap();
        assert!(probe(&bad, MediaKind::Image).is_err());
        assert!(thumbnail(&bad, MediaKind::Image, 100).is_none());
        let _ = wb_fs::remove_dir_all(&dir);
    }

    /// `jpeg` with an Exif block saying how it is turned (`o`, 1 to 8).
    fn with_orientation(jpeg: &[u8], o: u16) -> Vec<u8> {
        let mut tiff = b"II*\0".to_vec();
        tiff.extend(8u32.to_le_bytes());
        tiff.extend(1u16.to_le_bytes());
        tiff.extend(0x0112u16.to_le_bytes());
        tiff.extend(3u16.to_le_bytes());
        tiff.extend(1u32.to_le_bytes());
        tiff.extend(o.to_le_bytes());
        tiff.extend([0, 0]);
        tiff.extend(0u32.to_le_bytes());
        let mut app1 = b"Exif\0\0".to_vec();
        app1.extend(tiff);
        let mut out = jpeg[..2].to_vec();
        out.extend([0xFF, 0xE1]);
        out.extend(((app1.len() + 2) as u16).to_be_bytes());
        out.extend(app1);
        out.extend(&jpeg[2..]);
        out
    }

    /// A big JPEG is decoded at a fraction of its size and still comes out
    /// upright at the size asked for; a PNG and a small JPEG are read whole.
    #[test]
    fn a_big_jpeg_is_shrunk_while_decoded_and_turned_upright() {
        let dir = temp("bigjpeg");
        // 1600×1200: red on the left half, blue on the right
        let img = image::RgbImage::from_fn(1600, 1200, |x, _| {
            if x < 800 {
                image::Rgb([220, 20, 20])
            } else {
                image::Rgb([20, 20, 220])
            }
        });
        let mut jpeg = vec![];
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 90)
            .encode(&img, 1600, 1200, image::ExtendedColorType::Rgb8)
            .unwrap();
        let plain = dir.join("plain.jpg");
        wb_fs::write(&plain, &jpeg).unwrap();
        let small = other::small_jpeg(&plain, 200).expect("decoded small");
        assert_eq!((small.width(), small.height()), (200, 150));
        let t = thumbnail(&plain, MediaKind::Image, 200).unwrap();
        assert_eq!((t.w, t.h), (200, 150));
        let at = |t: &Rgba, x: u32, y: u32| {
            let i = ((y * t.w + x) * 4) as usize;
            [t.px[i], t.px[i + 1], t.px[i + 2], t.px[i + 3]]
        };
        assert!(at(&t, 20, 75)[0] > 180 && at(&t, 180, 75)[2] > 180);
        // filmed turned (Exif 6: turn a quarter clockwise to show it)
        let turned = dir.join("turned.jpg");
        wb_fs::write(&turned, with_orientation(&jpeg, 6)).unwrap();
        assert_eq!(probe(&turned, MediaKind::Image).unwrap(), (1200, 1600, 0.0));
        let t = thumbnail(&turned, MediaKind::Image, 200).unwrap();
        assert_eq!((t.w, t.h), (150, 200), "upright");
        // the left half is now on top
        let (top, bottom) = (at(&t, 75, 20), at(&t, 75, 180));
        assert!(top[0] > 180 && top[2] < 60, "{top:?}");
        assert!(bottom[2] > 180 && bottom[0] < 60, "{bottom:?}");
        // at its size or larger: read whole, as before
        assert!(other::small_jpeg(&plain, 1600).is_none());
        let png = dir.join("pic.png");
        img.save(&png).unwrap();
        assert!(other::small_jpeg(&png, 200).is_none());
        let _ = wb_fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_bmp_or_tiff_is_converted_and_a_png_is_not() {
        let dir = temp("convert");
        let mut img = image::RgbaImage::from_pixel(5000, 100, image::Rgba([200, 100, 50, 255]));
        let bmp = dir.join("wide.bmp");
        image::DynamicImage::ImageRgba8(img.clone())
            .to_rgb8()
            .save(&bmp)
            .unwrap();
        let (bytes, ext) = converted_for_sending(&bmp).unwrap();
        assert_eq!(ext, "jpg");
        let out = image::load_from_memory(&bytes).unwrap();
        assert_eq!(out.width(), CONVERTED_MAX);
        assert!((81..=82).contains(&out.height()), "{}", out.height());
        // see-through stays see-through, as a PNG
        img.put_pixel(0, 0, image::Rgba([0, 0, 0, 0]));
        let tiff = dir.join("clear.tiff");
        img.save(&tiff).unwrap();
        assert_eq!(converted_for_sending(&tiff).unwrap().1, "png");
        let png = dir.join("clear.png");
        img.save(&png).unwrap();
        assert!(converted_for_sending(&png).is_none());
        let _ = wb_fs::remove_dir_all(&dir);
    }

    #[test]
    fn see_through_pixels_come_out_premultiplied() {
        let dir = temp("alpha");
        let p = dir.join("half.png");
        image::RgbaImage::from_pixel(4, 4, image::Rgba([200, 100, 50, 128]))
            .save(&p)
            .unwrap();
        let t = thumbnail(&p, MediaKind::Image, 64).unwrap();
        assert_eq!(&t.px[..4], &[100, 50, 25, 128]);
        let _ = wb_fs::remove_dir_all(&dir);
    }

    #[test]
    fn videos_go_as_they_are_without_a_size_or_still() {
        let dir = temp("vid");
        let v = dir.join("clip.mp4");
        wb_fs::write(&v, b"any video bytes").unwrap();
        assert_eq!(kind_of(&v), MediaKind::Video);
        assert_eq!(probe(&v, MediaKind::Video).unwrap(), (0, 0, 0.0));
        assert!(thumbnail(&v, MediaKind::Video, 100).is_none());
        assert!(video_still_jpeg(&v, STILL).is_none());
        assert!(Player::new(&v, 160, 120).is_none());
        assert!(probe(&dir.join("gone.mp4"), MediaKind::Video).is_err());
        let _ = wb_fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_clipboard_picture_becomes_a_png() {
        let px: Vec<u8> = (0..2 * 3)
            .flat_map(|i| [i as u8 * 40, 10, 20, 255])
            .collect();
        let png = super::png_of(2, 3, &px).unwrap();
        let back = image::load_from_memory_with_format(&png, image::ImageFormat::Png)
            .unwrap()
            .into_rgba8();
        assert_eq!(back.dimensions(), (2, 3));
        assert_eq!(back.into_raw(), px);
        assert!(super::png_of(5, 5, &[0; 4]).is_none(), "too few pixels");
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    fn temp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("wb-media-{}-{:x}", tag, wb_sync::random_u64()));
        wb_fs::create_dir_all(&d).unwrap();
        d
    }

    /// A 400×300 picture: red on the left half, blue on the right.
    fn picture(dir: &Path) -> PathBuf {
        let mut img = image::RgbaImage::new(400, 300);
        for (x, _, p) in img.enumerate_pixels_mut() {
            *p = if x < 200 {
                image::Rgba([220, 20, 20, 255])
            } else {
                image::Rgba([20, 20, 220, 255])
            };
        }
        let p = dir.join("pic.png");
        img.save(&p).unwrap();
        p
    }

    #[test]
    fn pictures_are_measured_and_shrunk() {
        let dir = temp("pic");
        let png = picture(&dir);
        assert_eq!(kind_of(&png), MediaKind::Image);
        assert_eq!(probe(&png, MediaKind::Image).unwrap(), (400, 300, 0.0));
        let t = thumbnail(&png, MediaKind::Image, 100).unwrap();
        assert_eq!((t.w, t.h), (100, 75));
        assert_eq!(t.px.len(), 100 * 75 * 4);
        // left is red, right is blue, the top row first
        let at =
            |x: u32, y: u32| &t.px[((y * t.w + x) * 4) as usize..((y * t.w + x) * 4 + 4) as usize];
        assert!(
            at(10, 10)[0] > 180 && at(10, 10)[2] < 60,
            "{:?}",
            at(10, 10)
        );
        assert!(
            at(90, 60)[2] > 180 && at(90, 60)[0] < 60,
            "{:?}",
            at(90, 60)
        );
        // a JPEG made by the system tools reads the same way
        let jpg = dir.join("pic.jpg");
        let ok = std::process::Command::new("sips")
            .args(["-s", "format", "jpeg"])
            .arg(&png)
            .arg("--out")
            .arg(&jpg)
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok);
        assert_eq!(probe(&jpg, MediaKind::Image).unwrap(), (400, 300, 0.0));
        // not a picture at all
        let bad = dir.join("bad.png");
        wb_fs::write(&bad, b"not a picture").unwrap();
        assert!(probe(&bad, MediaKind::Image).is_err());
        let _ = wb_fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_heic_is_converted_to_a_jpeg_and_others_are_not() {
        let dir = temp("convert");
        let png = picture(&dir);
        let heic = dir.join("pic.heic");
        let ok = std::process::Command::new("sips")
            .args(["-s", "format", "heic"])
            .arg(&png)
            .arg("--out")
            .arg(&heic)
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok, "sips made the HEIC");
        let (bytes, ext) = converted_for_sending(&heic).unwrap();
        assert_eq!(ext, "jpg");
        assert!(bytes.starts_with(&[0xFF, 0xD8, 0xFF]));
        let jpg = dir.join("out.jpg");
        wb_fs::write(&jpg, &bytes).unwrap();
        assert_eq!(probe(&jpg, MediaKind::Image).unwrap(), (400, 300, 0.0));
        let t = thumbnail(&jpg, MediaKind::Image, 100).unwrap();
        let at =
            |x: u32, y: u32| &t.px[((y * t.w + x) * 4) as usize..((y * t.w + x) * 4 + 4) as usize];
        assert!(at(10, 10)[0] > 180 && at(90, 60)[2] > 180, "same picture");
        // above, a small one wasn't enlarged; a big one comes out no larger
        // than asked
        let (small, _) = converted(&heic, 100).unwrap();
        let s = dir.join("small.jpg");
        wb_fs::write(&s, small).unwrap();
        let (w, h, _) = probe(&s, MediaKind::Image).unwrap();
        assert!(w == 100 && (75..=76).contains(&h), "{}x{}", w, h);
        // PNG, JPEG, GIF and WebP go as they are
        assert!(converted_for_sending(&png).is_none());
        assert!(converted_for_sending(&jpg).is_none());
        let _ = wb_fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_see_through_picture_is_converted_to_a_png() {
        let dir = temp("convert-alpha");
        let p = dir.join("half.png");
        let mut img = image::RgbaImage::from_pixel(40, 30, image::Rgba([200, 100, 50, 255]));
        img.put_pixel(3, 3, image::Rgba([0, 0, 0, 0]));
        img.save(&p).unwrap();
        assert_eq!(converted(&p, 4096).unwrap().1, "png");
        // an alpha channel that is solid everywhere makes a JPEG
        let solid = dir.join("solid.png");
        image::RgbaImage::from_pixel(40, 30, image::Rgba([200, 100, 50, 255]))
            .save(&solid)
            .unwrap();
        assert_eq!(converted(&solid, 4096).unwrap().1, "jpg");
        let _ = wb_fs::remove_dir_all(&dir);
    }

    #[test]
    fn videos_are_measured_with_a_still() {
        let Ok(ffmpeg) = which("ffmpeg") else {
            eprintln!("skipped: ffmpeg isn't installed (brew install ffmpeg)");
            return;
        };
        let dir = temp("vid");
        let mp4 = dir.join("clip.mp4");
        // 2 seconds of a test pattern at 320x240, H.264
        let ok = std::process::Command::new(ffmpeg)
            .args([
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=duration=2:size=320x240:rate=30",
                "-pix_fmt",
                "yuv420p",
                "-c:v",
                "libx264",
            ])
            .arg(&mp4)
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok, "ffmpeg made the clip");
        assert_eq!(kind_of(&mp4), MediaKind::Video);
        let (w, h, secs) = probe(&mp4, MediaKind::Video).unwrap();
        assert_eq!((w, h), (320, 240));
        assert!((secs - 2.0).abs() < 0.1, "{}", secs);
        let t = thumbnail(&mp4, MediaKind::Video, 160).unwrap();
        assert_eq!((t.w, t.h), (160, 120));
        assert!(
            t.px.chunks(4)
                .any(|p| p[0] > 100 || p[1] > 100 || p[2] > 100),
            "the still isn't black"
        );
        // playback is checked in examples/player.rs: AVPlayer needs the main thread
        // something AVFoundation can't read
        let bad = dir.join("bad.mp4");
        wb_fs::write(&bad, b"not a video").unwrap();
        assert!(probe(&bad, MediaKind::Video).is_err());
        let _ = wb_fs::remove_dir_all(&dir);
    }

    fn which(name: &str) -> Result<PathBuf, ()> {
        ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"]
            .iter()
            .map(|d| Path::new(d).join(name))
            .find(|p| p.fs_exists())
            .ok_or(())
    }

    #[test]
    fn kinds_types_and_clock() {
        assert_eq!(kind_of(Path::new("a/IMG_0001.HEIC")), MediaKind::Image);
        assert_eq!(kind_of(Path::new("screen.mov")), MediaKind::Video);
        assert_eq!(kind_of(Path::new("notes.pdf")), MediaKind::File);
        assert_eq!(kind_of(Path::new("plan.MD")), MediaKind::File);
        assert_eq!(kind_of(Path::new("noext")), MediaKind::File);
        assert_eq!(content_type(Path::new("x.JPG")), "image/jpeg");
        assert_eq!(content_type(Path::new("x.mov")), "video/quicktime");
        assert_eq!(clock(65.4), "1:05");
        assert_eq!(clock(3723.0), "1:02:03");
    }

    #[test]
    fn a_kind_from_a_newer_app_reads_as_a_file() {
        let k: MediaKind = serde_json::from_str("\"File\"").unwrap();
        assert_eq!(k, MediaKind::File);
        assert_eq!(serde_json::to_string(&k).unwrap(), "\"File\"");
        let k: MediaKind = serde_json::from_str("\"Sticker\"").unwrap();
        assert_eq!(
            k,
            MediaKind::File,
            "unknown kinds don't fail the whole read"
        );
        let k: MediaKind = serde_json::from_str("\"Video\"").unwrap();
        assert_eq!(k, MediaKind::Video);
        let k: MediaKind = serde_json::from_str("\"Audio\"").unwrap();
        assert_eq!(k, MediaKind::Audio);
    }

    #[test]
    fn sounds_are_known_by_their_ending_and_wav_lengths_are_read() {
        assert_eq!(kind_of(Path::new("Voice message.m4a")), MediaKind::Audio);
        assert_eq!(kind_of(Path::new("song.MP3")), MediaKind::Audio);
        assert_eq!(content_type(Path::new("x.m4a")), "audio/mp4");
        assert!(!MediaKind::Audio.is_visual() && MediaKind::Video.is_visual());
        let secs = wav_secs(&silent_wav(2.5)).unwrap();
        assert!((secs - 2.5).abs() < 0.01, "{}", secs);
        assert_eq!(wav_secs(b"not a wav file at all"), None);
    }
}
