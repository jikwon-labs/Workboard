// Video for huddles (stage 4): pictures to send (the camera, or a test
// pattern) and pictures received, as RGBA the window can draw.
//
// The camera is sent at up to quality::CAMERA_WIDTH (1280) pixels wide, which
// becomes the top simulcast layer; when the connection is poor the feed sends
// smaller pictures, fewer a second (`Limits`, set from quality::limits).
// Camera colors are converted here (BT.601, the usual for webcams) rather
// than through libwebrtc's helpers, so the byte order is never a guess,
// except NV12, which libyuv takes apart; making the picture smaller and
// received pictures (I420 to RGBA bytes, checked by the round-trip test
// below) go through libyuv too.

use crate::quality::{self, Kind};
use epaint::{Color32, ColorImage};
use livekit::webrtc::native::yuv_helper;
use livekit::webrtc::prelude::{I420Buffer, VideoBuffer, VideoFrame, VideoRotation};
use livekit::webrtc::video_source::native::NativeVideoSource;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// At most this many received pictures a second go to the window.
pub const FPS: u64 = 15;
/// Your own camera picture (the preview) is made this small.
pub const PREVIEW_WIDTH: u32 = 320;

/// How large and how often to send, changed while sending (the network).
pub struct Limits {
    width: AtomicU32,
    fps: AtomicU32,
}

impl Limits {
    pub fn new(kind: Kind) -> Arc<Limits> {
        let (w, f) = quality::limits(kind, quality::Network::Good);
        Arc::new(Limits {
            width: AtomicU32::new(w),
            fps: AtomicU32::new(f),
        })
    }

    pub fn set(&self, (width, fps): (u32, u32)) {
        self.width.store(width.max(2), Ordering::Relaxed);
        self.fps.store(fps.max(1), Ordering::Relaxed);
    }

    pub fn width(&self) -> u32 {
        self.width.load(Ordering::Relaxed)
    }

    pub fn fps(&self) -> u32 {
        self.fps.load(Ordering::Relaxed)
    }

    pub fn gap(&self) -> Duration {
        Duration::from_millis(1000 / self.fps() as u64)
    }
}

/// A picture to draw: RGBA, row after row, in the form the window's
/// textures take (every picture made here is opaque, where premultiplied
/// and not are the same). Shared, so putting it on a texture copies no
/// pixels.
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

fn clamp(v: i32) -> u8 {
    v.clamp(0, 255) as u8
}

fn rgb_to_yuv(r: u8, g: u8, b: u8) -> (u8, u8, u8) {
    let (r, g, b) = (r as i32, g as i32, b as i32);
    let y = ((66 * r + 129 * g + 25 * b + 128) >> 8) + 16;
    let u = ((-38 * r - 74 * g + 112 * b + 128) >> 8) + 128;
    let v = ((112 * r - 94 * g - 18 * b + 128) >> 8) + 128;
    (clamp(y), clamp(u), clamp(v))
}

/// The size to send a `w` x `h` picture at (even numbers, at most `max` wide).
pub fn send_size(w: u32, h: u32, max: u32) -> (u32, u32) {
    let (w, h) = (w.max(2), h.max(2));
    let (ow, oh) = if w > max {
        (max, (h as u64 * max as u64 / w as u64) as u32)
    } else {
        (w, h)
    };
    (ow & !1, oh.max(2) & !1)
}

/// The size to send a `w` x `h` picture at to fit in `max_w` x `max_h`
/// (even numbers, never larger than it is).
pub fn fit_size(w: u32, h: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    let (w, h) = (w.max(2), h.max(2));
    let by_h = (w as u64 * max_h as u64 / h as u64) as u32;
    send_size(w, h, max_w.min(by_h.max(2)))
}

/// `buf` made at most `max` wide (libyuv's scaler, which averages: smoother
/// than picking pixels, and much faster than doing it here).
fn fit(mut buf: I420Buffer, max: u32) -> I420Buffer {
    let (w, h) = (buf.width(), buf.height());
    let (ow, oh) = send_size(w, h, max);
    if (ow, oh) == (w, h) {
        buf
    } else {
        buf.scale(ow as i32, oh as i32)
    }
}

/// An I420 frame `w` x `h` (made even) filled row by row: `row(y, ys, us,
/// vs)` fills row `y` of Y and, on even rows, the row of U and V.
#[cfg(not(target_os = "macos"))]
fn fill_i420(
    w: u32,
    h: u32,
    mut row: impl FnMut(usize, &mut [u8], &mut [u8], &mut [u8]),
) -> I420Buffer {
    let (w, h) = (w.max(2) & !1, h.max(2) & !1);
    let mut buf = I420Buffer::new(w, h);
    let (sy, su, sv) = buf.strides();
    let (sy, su, sv) = (sy as usize, su as usize, sv as usize);
    let (dy, du, dv) = buf.data_mut();
    let (w, cw) = (w as usize, w as usize / 2);
    for y in 0..h as usize {
        let c = y / 2;
        row(
            y,
            &mut dy[y * sy..y * sy + w],
            &mut du[c * su..c * su + cw],
            &mut dv[c * sv..c * sv + cw],
        );
    }
    buf
}

/// libyuv's packed-pixel converters, linked into libwebrtc but not in
/// LiveKit's helpers (checked there on macOS; elsewhere the camera's
/// pictures are converted here as before). Not MJPGToI420: it calls a
/// libjpeg the app links twice (mozjpeg too), so which one it gets is a
/// guess.
#[cfg(target_os = "macos")]
mod libyuv {
    extern "C" {
        #[allow(clippy::too_many_arguments)]
        pub fn YUY2ToI420(
            src: *const u8,
            src_stride: i32,
            y: *mut u8,
            stride_y: i32,
            u: *mut u8,
            stride_u: i32,
            v: *mut u8,
            stride_v: i32,
            width: i32,
            height: i32,
        ) -> i32;
        /// RAW: R, G, B in memory.
        #[allow(clippy::too_many_arguments)]
        pub fn RAWToI420(
            src: *const u8,
            src_stride: i32,
            y: *mut u8,
            stride_y: i32,
            u: *mut u8,
            stride_u: i32,
            v: *mut u8,
            stride_v: i32,
            width: i32,
            height: i32,
        ) -> i32;
    }
}

/// An I420 frame `w` x `h` (made even) from packed pixels (`bpp` bytes
/// each, `src` holding at least `w` x `h` of them) through libyuv's
/// `convert`.
#[cfg(target_os = "macos")]
fn packed_to_i420(
    src: &[u8],
    w: u32,
    h: u32,
    bpp: usize,
    convert: unsafe extern "C" fn(
        *const u8,
        i32,
        *mut u8,
        i32,
        *mut u8,
        i32,
        *mut u8,
        i32,
        i32,
        i32,
    ) -> i32,
) -> I420Buffer {
    let (ew, eh) = (w.max(2) & !1, h.max(2) & !1);
    let mut buf = I420Buffer::new(ew, eh);
    let (sy, su, sv) = buf.strides();
    let (dy, du, dv) = buf.data_mut();
    let stride = w as usize * bpp;
    assert!(src.len() >= stride * eh as usize, "picture too short");
    assert!(w >= 2 && h >= 2);
    // SAFETY: the source holds eh rows of `stride` bytes (checked above),
    // and the planes are the buffer's own, ew x eh with its strides
    unsafe {
        convert(
            src.as_ptr(),
            stride as i32,
            dy.as_mut_ptr(),
            sy as i32,
            du.as_mut_ptr(),
            su as i32,
            dv.as_mut_ptr(),
            sv as i32,
            ew as i32,
            eh as i32,
        );
    }
    buf
}

/// I420 from packed RGB (3 bytes a pixel), at most `max` wide.
#[cfg(target_os = "macos")]
pub fn rgb_to_i420(rgb: &[u8], w: u32, h: u32, max: u32) -> I420Buffer {
    fit(packed_to_i420(rgb, w, h, 3, libyuv::RAWToI420), max)
}

/// I420 from packed RGB (3 bytes a pixel), at most `max` wide.
#[cfg(not(target_os = "macos"))]
pub fn rgb_to_i420(rgb: &[u8], w: u32, h: u32, max: u32) -> I420Buffer {
    let stride = w as usize * 3;
    let buf = fill_i420(w, h, |y, ys, us, vs| {
        let src = &rgb[y * stride..];
        for (x, out) in ys.iter_mut().enumerate() {
            let p = &src[x * 3..x * 3 + 3];
            let (yy, uu, vv) = rgb_to_yuv(p[0], p[1], p[2]);
            *out = yy;
            // U and V from the top left pixel of each 2 x 2
            if y % 2 == 0 && x % 2 == 0 {
                us[x / 2] = uu;
                vs[x / 2] = vv;
            }
        }
    });
    fit(buf, max)
}

/// I420 from YUYV (YUY2), what many cameras send, at most `max` wide.
#[cfg(target_os = "macos")]
pub fn yuyv_to_i420(src: &[u8], w: u32, h: u32, max: u32) -> I420Buffer {
    fit(packed_to_i420(src, w, h, 2, libyuv::YUY2ToI420), max)
}

/// I420 from YUYV (YUY2), what many cameras send, at most `max` wide.
#[cfg(not(target_os = "macos"))]
pub fn yuyv_to_i420(src: &[u8], w: u32, h: u32, max: u32) -> I420Buffer {
    let stride = w as usize * 2;
    let buf = fill_i420(w, h, |y, ys, us, vs| {
        let row = &src[y * stride..];
        // two pixels share U and V: Y0 U Y1 V
        for (i, px) in row.chunks_exact(4).take(ys.len() / 2).enumerate() {
            ys[2 * i] = px[0];
            ys[2 * i + 1] = px[2];
            if y % 2 == 0 {
                us[i] = px[1];
                vs[i] = px[3];
            }
        }
    });
    fit(buf, max)
}

/// I420 from NV12 (a Y plane, then interleaved U and V at half size), at
/// most `max` wide.
pub fn nv12_to_i420(src: &[u8], w: u32, h: u32, max: u32) -> I420Buffer {
    let (ew, eh) = (w.max(2) & !1, h.max(2) & !1);
    let mut buf = I420Buffer::new(ew, eh);
    let (sy, su, sv) = buf.strides();
    let (dy, du, dv) = buf.data_mut();
    let (y_plane, uv) = src.split_at((w * h) as usize);
    yuv_helper::nv12_to_i420(
        y_plane, w, uv, w, dy, sy, du, su, dv, sv, ew as i32, eh as i32,
    );
    fit(buf, max)
}

/// I420 planes into RGBA bytes (`dst`, tight rows). (libyuv's "ABGR" is
/// R, G, B, A in memory.)
fn i420_into(buf: &I420Buffer, dst: &mut [u8]) {
    let (w, h) = (buf.width(), buf.height());
    let (sy, su, sv) = buf.strides();
    let (dy, du, dv) = buf.data();
    yuv_helper::i420_to_abgr(dy, sy, du, su, dv, sv, dst, w * 4, w as i32, h as i32);
}

/// RGBA from an I420 frame.
pub fn i420_to_picture(buf: &I420Buffer) -> Picture {
    Converter::new().picture(buf)
}

/// Pixel buffers handed out in pictures, filled again once nobody holds
/// them (the window lets go of a picture when the next one is on its
/// texture): no new allocation, and no fresh pages, per frame.
#[derive(Default)]
struct Pool {
    kept: Vec<Arc<ColorImage>>,
}

impl Pool {
    /// Enough for the picture the call holds, the one the window holds and
    /// one on its way to the screen.
    const KEEP: usize = 4;

    /// A `w` x `h` image to fill, held by nobody else.
    fn take(&mut self, w: u32, h: u32) -> Arc<ColorImage> {
        let size = [w as usize, h as usize];
        // a picture of another size is not coming back
        self.kept.retain(|a| a.size == size);
        match self
            .kept
            .iter()
            .position(|a| Arc::strong_count(a) == 1 && Arc::weak_count(a) == 0)
        {
            Some(i) => self.kept.remove(i),
            None => Arc::new(ColorImage::new(size, Color32::BLACK)),
        }
    }

    /// Keep a handed-out image to fill again later.
    fn keep(&mut self, image: &Arc<ColorImage>) {
        self.kept.push(image.clone());
        if self.kept.len() > Self::KEEP {
            self.kept.remove(0);
        }
    }

    /// A picture `w` x `h` filled by `fill` (with its RGBA bytes).
    fn picture(&mut self, w: u32, h: u32, fill: impl FnOnce(&mut [u8])) -> Picture {
        let mut image = self.take(w, h);
        // nobody else holds it (take), so this is the only reference
        fill(Arc::get_mut(&mut image).expect("unshared").as_raw_mut());
        self.keep(&image);
        Picture {
            width: w,
            height: h,
            image,
        }
    }
}

/// Turns frames (received ones, whatever buffer the decoder gave, or your
/// own previews) into pictures, refilling the pixels of pictures nobody
/// holds any more. One per stream of pictures.
#[derive(Default)]
pub struct Converter {
    pool: Pool,
}

impl Converter {
    pub fn new() -> Converter {
        Converter::default()
    }

    /// The picture of a frame. I420 and NV12 (what the decoders give) are
    /// read where they are; anything else is made I420 first.
    pub fn picture(&mut self, buf: &dyn VideoBuffer) -> Picture {
        if let Some(b) = buf.as_i420() {
            return self
                .pool
                .picture(b.width(), b.height(), |dst| i420_into(b, dst));
        }
        if let Some(b) = buf.as_nv12() {
            let (w, h) = (b.width(), b.height());
            let (sy, suv) = b.strides();
            let (dy, duv) = b.data();
            return self.pool.picture(w, h, |dst| {
                yuv_helper::nv12_to_abgr(dy, sy, duv, suv, dst, w * 4, w as i32, h as i32)
            });
        }
        let b = buf.to_i420();
        self.pool
            .picture(b.width(), b.height(), |dst| i420_into(&b, dst))
    }

    /// A smaller copy of a frame to show (at most `max` wide); the frame
    /// itself when it is small already.
    pub fn small(&mut self, buf: &mut I420Buffer, max: u32) -> Picture {
        let (w, h) = (buf.width(), buf.height());
        if w <= max {
            return self.picture(buf);
        }
        let (ow, oh) = send_size(w, h, max);
        self.picture(&buf.scale(ow as i32, oh as i32))
    }
}

/// A smaller copy of a frame to show (at most `max` wide); the frame itself
/// when it is small already.
pub fn small_picture(buf: &mut I420Buffer, max: u32) -> Picture {
    Converter::new().small(buf, max)
}

/// A solid `w` x `h` picture with a light vertical bar at `bar` (test pictures).
pub fn pattern_i420(w: u32, h: u32, rgb: [u8; 3], bar: u32) -> I420Buffer {
    let mut buf = I420Buffer::new(w, h);
    let (sy, su, _) = buf.strides();
    let (y0, u0, v0) = rgb_to_yuv(rgb[0], rgb[1], rgb[2]);
    let (y1, u1, v1) = rgb_to_yuv(255, 255, 255);
    let bar_w = (w / 40).max(2) & !1;
    let bar = bar & !1;
    let (dy, du, dv) = buf.data_mut();
    dy.fill(y0);
    du.fill(u0);
    dv.fill(v0);
    for row in 0..h {
        let r = (row * sy) as usize;
        for x in bar..(bar + bar_w).min(w) {
            dy[r + x as usize] = y1;
        }
    }
    for row in 0..h.div_ceil(2) {
        let r = (row * su) as usize;
        for x in bar / 2..((bar + bar_w) / 2).min(w.div_ceil(2)) {
            du[r + x as usize] = u1;
            dv[r + x as usize] = v1;
        }
    }
    buf
}

/// Where the pictures this computer sends come from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Video {
    /// The computer's camera (and its screens, when shared).
    Camera,
    /// A solid color with a moving bar instead of the camera, and another
    /// color instead of a shared screen; tests use it.
    Pattern([u8; 3]),
}

/// Something that feeds pictures into a video source until stopped.
pub struct Feed {
    stop: Arc<AtomicBool>,
    finished: Arc<AtomicBool>,
}

impl Feed {
    /// A feed, the flag that asks it to stop, and the flag it sets when its
    /// thread is over.
    pub(crate) fn new() -> (Feed, Arc<AtomicBool>, Arc<AtomicBool>) {
        let stop = Arc::new(AtomicBool::new(false));
        let finished = Arc::new(AtomicBool::new(false));
        (
            Feed {
                stop: stop.clone(),
                finished: finished.clone(),
            },
            stop,
            finished,
        )
    }

    /// Sending ended by itself (the camera or screen capture stopped).
    pub fn stopped(&self) -> bool {
        self.finished.load(Ordering::Relaxed)
    }
}

impl Drop for Feed {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Start sending pictures. `preview` gets a small copy of each one sent (to
/// show yourself), and None when sending ends; `trouble` gets a message when
/// the camera can't be used.
pub fn start_feed(
    video: Video,
    camera: Option<String>,
    source: NativeVideoSource,
    limits: Arc<Limits>,
    preview: impl Fn(Option<Picture>) + Send + 'static,
    trouble: impl Fn(String) + Send + 'static,
) -> Feed {
    let (feed, s, finished) = Feed::new();
    std::thread::Builder::new()
        .name("workboard-video".into())
        .spawn(move || {
            let convert = std::cell::RefCell::new(Converter::new());
            let show = |buf: &mut I420Buffer| {
                preview(Some(convert.borrow_mut().small(buf, PREVIEW_WIDTH)))
            };
            match video {
                // the camera's size
                Video::Pattern(rgb) => {
                    run_pattern(rgb, quality::CAMERA_WIDTH, &limits, &s, |buf, started| {
                        send(&source, buf, started, &show)
                    })
                }
                Video::Camera => {
                    eprintln!("workboard camera: starting");
                    let started = Instant::now();
                    let out = |buf| send(&source, buf, started, &show);
                    match read_camera(camera.as_deref(), quality::CAMERA_WIDTH, &limits, &s, out) {
                        Ok(()) => eprintln!("workboard camera: stopped"),
                        Err(e) => {
                            eprintln!("workboard camera: {}", e);
                            if !s.load(Ordering::Relaxed) {
                                trouble(e);
                            }
                        }
                    }
                }
            }
            // last, so no picture sent just before stopping stays on screen
            preview(None);
            finished.store(true, Ordering::Relaxed);
        })
        .expect("start video thread");
    feed
}

/// Hand a frame to the encoder.
pub(crate) fn push(source: &NativeVideoSource, buf: I420Buffer, started: Instant) {
    let mut frame = VideoFrame::new(VideoRotation::VideoRotation0, buf);
    frame.timestamp_us = started.elapsed().as_micros() as i64;
    source.capture_frame(&frame);
}

/// Hand a frame to the encoder, keeping it (to send again: the encoder
/// takes its own reference and never changes it).
pub(crate) fn push_ref(source: &NativeVideoSource, buf: &I420Buffer, started: Instant) {
    let mut frame = VideoFrame::new(VideoRotation::VideoRotation0, buf);
    frame.timestamp_us = started.elapsed().as_micros() as i64;
    source.capture_frame(&frame);
}

fn send(
    source: &NativeVideoSource,
    mut buf: I420Buffer,
    started: Instant,
    preview: &impl Fn(&mut I420Buffer),
) {
    preview(&mut buf);
    push(source, buf, started);
}

/// Send a test pattern of colour `rgb` until stopped, to `out` with the
/// time it started: `width` wide (or less on a poor connection), 16:9, with
/// a light bar moving across so frames differ like real video.
pub(crate) fn run_pattern(
    rgb: [u8; 3],
    width: u32,
    limits: &Limits,
    stop: &AtomicBool,
    mut out: impl FnMut(I420Buffer, Instant),
) {
    let started = Instant::now();
    let mut n = 0u32;
    while !stop.load(Ordering::Relaxed) {
        let (w, h) = send_size(width, width * 9 / 16, limits.width());
        let bar = (n * w / 40) % w;
        out(pattern_i420(w, h, rgb, bar), started);
        n += 1;
        std::thread::sleep(limits.gap());
    }
}

/// iPad: its own camera reader (nokhwa's is macOS only).
#[cfg(target_os = "ios")]
#[path = "video/ios_camera.rs"]
mod ios_camera;
#[cfg(target_os = "ios")]
pub(crate) use ios_camera::camera_names;
#[cfg(target_os = "ios")]
use ios_camera::read_camera;

/// Ask macOS for the camera (the first time it shows the permission window).
#[cfg(not(target_os = "ios"))]
fn camera_allowed() -> Result<(), String> {
    let (tx, rx) = mpsc::channel();
    nokhwa::nokhwa_initialize(move |ok| {
        let _ = tx.send(ok);
    });
    match rx.recv_timeout(Duration::from_secs(60)) {
        Ok(true) => Ok(()),
        Ok(false) => Err("Workboard isn't allowed to use the camera. Turn it on in System Settings > Privacy & Security > Camera.".into()),
        Err(_) => Err("The camera didn't answer (no permission was given).".into()),
    }
}

/// Where Windows turns the camera off for apps (macOS asks in camera_allowed).
#[cfg(not(target_os = "ios"))]
const PRIVACY_HINT: &str = if cfg!(windows) {
    " (Check that camera access is on in Settings > Privacy & security > Camera.)"
} else {
    ""
};

/// The camera on its own, outside a call (a photo for a message): `show`
/// gets each picture, at most `width` wide and about FPS a second, then
/// None when it stops; `trouble` gets a message when the camera can't be
/// used. It runs until the Feed is dropped.
pub fn start_preview(
    video: Video,
    width: u32,
    show: impl Fn(Option<Picture>) + Send + 'static,
    trouble: impl Fn(String) + Send + 'static,
) -> Feed {
    let (feed, s, finished) = Feed::new();
    std::thread::Builder::new()
        .name("workboard-camera".into())
        .spawn(move || {
            let limits = Limits::new(Kind::Camera);
            limits.set((width, FPS as u32));
            let convert = std::cell::RefCell::new(Converter::new());
            let out = |buf: I420Buffer| show(Some(convert.borrow_mut().picture(&buf)));
            match video {
                Video::Pattern(rgb) => run_pattern(rgb, width, &limits, &s, |buf, _| out(buf)),
                Video::Camera => {
                    if let Err(e) = read_camera(None, width, &limits, &s, out) {
                        eprintln!("workboard camera: {}", e);
                        if !s.load(Ordering::Relaxed) {
                            trouble(e);
                        }
                    }
                }
            }
            show(None);
            finished.store(true, Ordering::Relaxed);
        })
        .expect("start camera thread");
    feed
}

/// The cameras' names (none when they can't be listed).
#[cfg(not(target_os = "ios"))]
pub(crate) fn camera_names() -> Vec<String> {
    let _com = crate::screen::os::Com::init_sta();
    nokhwa::query(nokhwa::utils::ApiBackend::Auto)
        .map(|cams| cams.iter().map(|c| c.human_name()).collect())
        .unwrap_or_default()
}

/// Read the camera until stopped: each picture goes to `out`, at most
/// `limits.width()` wide and no more often than `limits.gap()`. The
/// camera is set to the smallest picture at least `width` wide.
#[cfg(not(target_os = "ios"))]
fn read_camera(
    name: Option<&str>,
    width: u32,
    limits: &Limits,
    stop: &AtomicBool,
    mut out: impl FnMut(I420Buffer),
) -> Result<(), String> {
    use nokhwa::pixel_format::RgbFormat;
    use nokhwa::utils::{ApiBackend, FrameFormat, RequestedFormat, RequestedFormatType};
    // Windows: Media Foundation wants COM on this thread (nokhwa sets it up
    // only on the first thread that uses the camera)
    let _com = crate::screen::os::Com::init_sta();
    camera_allowed()?;
    let cams =
        nokhwa::query(ApiBackend::Auto).map_err(|e| format!("Couldn't look for cameras: {}", e))?;
    // the camera asked for by name, else the first
    let first = cams
        .iter()
        .find(|c| Some(c.human_name().as_str()) == name)
        .or(cams.first())
        .ok_or("No camera found on this computer.")?;
    // frame_raw, not frame: frame() reconfigures the camera on every call.
    // (The camera lock nokhwa leaked is fixed in third_party/nokhwa-bindings-macos.)
    let want = RequestedFormat::new::<RgbFormat>(RequestedFormatType::AbsoluteHighestFrameRate);
    let mut cam = nokhwa::Camera::new(first.index().clone(), want)
        .map_err(|e| format!("Couldn't open the camera: {}{}", e, PRIVACY_HINT))?;
    // the smallest picture at least `width` wide (else the
    // widest there is), at the fewest frames a second that still covers
    // what is sent: it's scaled to fit, and frames beyond CAMERA_FPS would
    // only be read and thrown away
    if let Ok(formats) = cam.compatible_camera_formats() {
        let usual: Vec<_> = formats
            .iter()
            .filter(|f| f.frame_rate() >= quality::CAMERA_FPS)
            .collect();
        let pick = usual
            .iter()
            .filter(|f| f.resolution().width() >= width)
            .min_by_key(|f| (f.resolution().width(), f.frame_rate()))
            .or_else(|| {
                usual
                    .iter()
                    .max_by_key(|f| (f.resolution().width(), u32::MAX - f.frame_rate()))
            });
        if let Some(f) = pick {
            let _ = cam.set_camera_requset(RequestedFormat::new::<RgbFormat>(
                RequestedFormatType::Exact(**f),
            ));
        }
    }
    cam.open_stream()
        .map_err(|e| format!("Couldn't start the camera: {}{}", e, PRIVACY_HINT))?;
    let fmt = cam.camera_format();
    let (w, h) = (fmt.resolution().width(), fmt.resolution().height());
    let mut last = Instant::now() - limits.gap();
    while !stop.load(Ordering::Relaxed) {
        let raw = cam
            .frame_raw()
            .map_err(|e| format!("The camera stopped: {}", e))?;
        if last.elapsed() < limits.gap() {
            continue;
        }
        last = Instant::now();
        let max = limits.width();
        let buf = match fmt.format() {
            FrameFormat::YUYV if raw.len() >= (w * h * 2) as usize => yuyv_to_i420(&raw, w, h, max),
            FrameFormat::NV12 if raw.len() >= (w * h * 3 / 2) as usize => {
                nv12_to_i420(&raw, w, h, max)
            }
            FrameFormat::RAWRGB if raw.len() >= (w * h * 3) as usize => {
                rgb_to_i420(&raw, w, h, max)
            }
            other => {
                let frame = nokhwa::Buffer::new(fmt.resolution(), &raw, other);
                let img = frame
                    .decode_image::<RgbFormat>()
                    .map_err(|e| format!("Couldn't read the camera picture: {}", e))?;
                rgb_to_i420(img.as_raw(), img.width(), img.height(), max)
            }
        };
        out(buf);
    }
    let _ = cam.stop_stream();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_survive_the_round_trip() {
        for rgb in [
            [200u8, 30, 40],
            [20, 180, 60],
            [30, 60, 210],
            [128, 128, 128],
        ] {
            let px: Vec<u8> = std::iter::repeat(rgb).take(16 * 8).flatten().collect();
            let p = i420_to_picture(&rgb_to_i420(&px, 16, 8, 640));
            let a = p.average();
            for i in 0..3 {
                assert!(
                    (a[i] as i32 - rgb[i] as i32).abs() <= 4,
                    "{:?} came back as {:?}",
                    rgb,
                    a
                );
            }
        }
    }

    #[test]
    fn camera_formats_convert_and_scale_down() {
        assert_eq!(send_size(1920, 1080, 640), (640, 360));
        assert_eq!(send_size(1920, 1080, 1280), (1280, 720));
        assert_eq!(send_size(320, 181, 640), (320, 180));
        assert_eq!(fit_size(3024, 1964, 1920, 1080), (1662, 1078));
        assert_eq!(fit_size(1200, 1300, 1920, 1080), (996, 1078));
        assert_eq!(fit_size(800, 600, 1920, 1080), (800, 600));
        // YUYV: two pixels share U and V
        let (y, u, v) = rgb_to_yuv(250, 20, 20);
        let yuyv: Vec<u8> = std::iter::repeat([y, u, y, v])
            .take(1280 * 720 / 2)
            .flatten()
            .collect();
        let p = i420_to_picture(&yuyv_to_i420(&yuyv, 1280, 720, 640));
        assert_eq!((p.width, p.height), (640, 360));
        assert!(p.average()[0] > 200 && p.average()[1] < 60);
        let mut nv12 = vec![y; 64 * 32];
        nv12.extend(std::iter::repeat([u, v]).take(64 * 32 / 4).flatten());
        assert!(i420_to_picture(&nv12_to_i420(&nv12, 64, 32, 640)).average()[0] > 200);
    }

    /// Received frames become the same picture by any path, and pixels the
    /// window let go of are filled again instead of new ones.
    #[test]
    fn received_frames_convert_in_place_and_reuse_pixels() {
        use livekit::webrtc::prelude::NV12Buffer;
        let src = pattern_i420(64, 36, [200, 30, 40], 10);
        let mut c = Converter::new();
        let a = c.picture(&src);
        // the old way (a copy, then RGBA) gives the same
        assert_eq!(
            a.rgba(),
            i420_to_picture(&(&src as &dyn VideoBuffer).to_i420()).rgba()
        );
        let held = a.image.clone();
        drop(a);
        // still held (by the window): another one
        let b = c.picture(&src);
        assert!(!Arc::ptr_eq(&b.image, &held));
        drop(held);
        drop(b);
        // nobody holds them any more: filled again
        let kept: Vec<*const ColorImage> = c.pool.kept.iter().map(Arc::as_ptr).collect();
        let d = c.picture(&pattern_i420(64, 36, [30, 60, 210], 10));
        assert!(kept.contains(&Arc::as_ptr(&d.image)));
        assert!(d.average()[2] > 170, "{:?}", d.average());
        // another size: new pixels, the old ones forgotten
        let e = c.picture(&pattern_i420(32, 18, [30, 60, 210], 10));
        assert_eq!(e.image.size, [32, 18]);
        assert!(c.pool.kept.iter().all(|k| k.size == [32, 18]));
        // NV12 (a hardware decoder's) is read where it is
        let (y, u, v) = rgb_to_yuv(250, 20, 20);
        let mut nv = NV12Buffer::new(64, 36);
        let (_, suv) = nv.strides();
        let (dy, duv) = nv.data_mut();
        dy.fill(y);
        for row in duv.chunks_mut(suv as usize) {
            for px in row.chunks_exact_mut(2) {
                px[0] = u;
                px[1] = v;
            }
        }
        let p = c.picture(&nv);
        assert_eq!((p.width, p.height), (64, 36));
        let via_i420 = i420_to_picture(&(&nv as &dyn VideoBuffer).to_i420());
        assert_eq!(p.rgba(), via_i420.rgba());
        assert!(p.average()[0] > 200, "{:?}", p.average());
    }

    /// The camera backend is built in (Media Foundation on Windows): looking
    /// for cameras works, even on a computer that has none.
    #[test]
    #[cfg(windows)]
    fn windows_looks_for_cameras_through_media_foundation() {
        let _com = crate::screen::os::Com::init_sta();
        let cams = nokhwa::query(nokhwa::utils::ApiBackend::Auto).expect("look for cameras");
        eprintln!("{} cameras: {:?}", cams.len(), cams);
    }

    #[test]
    fn test_pictures_previews_and_limits() {
        let mut p = pattern_i420(1280, 720, [200, 30, 40], 100);
        let full = i420_to_picture(&p);
        assert_eq!((full.width, full.height), (1280, 720));
        let a = full.average();
        assert!(a[0] > 170 && a[1] < 80, "{:?}", a);
        // the bar is white
        let i = ((10 * 1280 + 102) * 4) as usize;
        assert!(full.rgba()[i..i + 3].iter().all(|c| *c > 230));
        // the preview is small
        let small = small_picture(&mut p, PREVIEW_WIDTH);
        assert_eq!((small.width, small.height), (320, 180));
        // limits follow the network
        let l = Limits::new(Kind::Camera);
        assert_eq!(l.width(), quality::CAMERA_WIDTH);
        l.set(quality::limits(Kind::Camera, quality::Network::Poor));
        assert_eq!((l.width(), l.fps()), (640, 10));
        assert_eq!(l.gap(), Duration::from_millis(100));
    }

    /// The camera outside a call (a photo): its pictures come at the width
    /// asked for, and stop (with a last None) once the feed is dropped.
    #[test]
    fn a_preview_without_a_call_shows_pictures_until_dropped() {
        let (tx, rx) = mpsc::channel();
        let feed = start_preview(
            Video::Pattern([30, 60, 210]),
            640,
            move |p| {
                let _ = tx.send(p);
            },
            |e| panic!("{}", e),
        );
        let wait = Duration::from_secs(5);
        let p = rx.recv_timeout(wait).unwrap().expect("a picture");
        assert_eq!((p.width, p.height), (640, 360));
        assert!(p.average()[2] > 170, "{:?}", p.average());
        drop(feed);
        while let Some(p) = rx.recv_timeout(wait).expect("the preview stops") {
            assert_eq!(p.width, 640);
        }
    }
}
