// Sharing a screen (or one window) in a huddle.
//
// On macOS 12.3 and later the picture comes from ScreenCaptureKit, called
// through the Objective-C runtime like src/media.rs does: SCShareableContent
// lists the displays and windows, an SCStream delivers frames (scaled by the
// system to the size we send, NV12) to a small Objective-C object declared
// here, and libyuv turns them into I420 for the encoder. ScreenCaptureKit is
// loaded with dlopen, so the app still starts on macOS 11, where libwebrtc's
// own capturer (CGDisplayStream) is used instead.
//
// A screen only sends frames when something on it changes, so the last
// picture is sent again every STILL_AGAIN: someone who joins later, or a
// layer the server switches to, still gets a picture of a still screen.
//
// Capturing needs the Screen Recording permission (System Settings > Privacy
// & Security > Screen & System Audio Recording). `allowed` checks it without
// asking, `ask` shows macOS's request (once), `open_settings` opens the page.
//
// On Windows the displays, the windows and the picture come from libwebrtc's
// own capturer, which LiveKit already links in: Windows Graphics Capture,
// falling back to DXGI desktop duplication and GDI. Windows has no
// permission for this, so `allowed` and `ask` are always true and
// `open_settings` does nothing.

use crate::quality;
use crate::video::{self, Feed, Limits, Picture};
use livekit::webrtc::native::yuv_helper;
use livekit::webrtc::prelude::I420Buffer;
use livekit::webrtc::video_source::native::NativeVideoSource;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// What to share.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Share {
    /// A whole display (CGDirectDisplayID).
    Display(u32),
    /// One window (CGWindowID).
    Window(u32),
    /// A solid color with a moving bar; tests use it.
    Pattern([u8; 3]),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceKind {
    Display,
    Window,
}

/// A display or window that can be shared.
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    pub kind: SourceKind,
    pub id: u32,
    /// "Built-in Retina Display", "Safari: Workboard docs".
    pub name: String,
    pub main: bool,
}

impl Source {
    pub fn share(&self) -> Share {
        match self.kind {
            SourceKind::Display => Share::Display(self.id),
            SourceKind::Window => Share::Window(self.id),
        }
    }
}

/// Why sharing stopped (or couldn't start).
#[derive(Clone, Debug, PartialEq)]
pub enum ScreenTrouble {
    /// No Screen Recording permission.
    NotAllowed,
    /// The display was unplugged or the window closed.
    Gone,
    Failed(String),
}

/// Whether Workboard may record the screen (asks nothing).
pub fn allowed() -> bool {
    imp::allowed()
}

/// Ask for the Screen Recording permission. macOS shows its window only the
/// first time; after that the person has to turn it on in System Settings
/// (and reopen the app).
pub fn ask() -> bool {
    imp::ask()
}

/// Open System Settings at the Screen Recording page (macOS; elsewhere there
/// is no such setting, and it does nothing).
pub fn open_settings() {
    // waited for on a thread, or it stays behind as a zombie process
    #[cfg(target_os = "macos")]
    std::thread::spawn(|| {
        let _ = std::process::Command::new("open")
            .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture")
            .status();
    });
}

/// The displays (main one first) and windows that can be shared.
pub fn sources() -> Result<Vec<Source>, ScreenTrouble> {
    if !allowed() {
        return Err(ScreenTrouble::NotAllowed);
    }
    imp::sources()
}

/// A captured picture as I420, passed from the capture thread: the frame
/// the encoder is handed (no further copy), or made smaller for it.
pub(crate) struct Planes {
    w: u32,
    h: u32,
    buf: I420Buffer,
}

impl Planes {
    fn empty(w: u32, h: u32) -> Planes {
        let (w, h) = (w & !1, h & !1);
        Planes {
            w,
            h,
            buf: I420Buffer::new(w, h),
        }
    }

    /// From NV12 (a Y plane, then U and V interleaved at half size).
    #[allow(dead_code)]
    pub(crate) fn from_nv12(y: &[u8], sy: u32, uv: &[u8], suv: u32, w: u32, h: u32) -> Planes {
        let mut p = Planes::empty(w, h);
        let (pw, ph) = (p.w, p.h);
        let (dsy, dsu, dsv) = p.buf.strides();
        let (dy, du, dv) = p.buf.data_mut();
        yuv_helper::nv12_to_i420(
            y, sy, uv, suv, dy, dsy, du, dsu, dv, dsv, pw as i32, ph as i32,
        );
        p
    }

    /// From BGRA (libwebrtc's desktop frames; libyuv calls it ARGB).
    pub(crate) fn from_bgra(src: &[u8], stride: u32, w: u32, h: u32) -> Planes {
        let mut p = Planes::empty(w, h);
        let (pw, ph) = (p.w, p.h);
        let (dsy, dsu, dsv) = p.buf.strides();
        let (dy, du, dv) = p.buf.data_mut();
        yuv_helper::argb_to_i420(src, stride, dy, dsy, du, dsu, dv, dsv, pw as i32, ph as i32);
        p
    }

    /// A smaller copy to send when it is wider than `max`; None when it
    /// fits as it is.
    fn smaller(&mut self, max: u32) -> Option<I420Buffer> {
        (self.w > max).then(|| {
            let (ow, oh) = video::send_size(self.w, self.h, max);
            self.buf.scale(ow as i32, oh as i32)
        })
    }

    /// The picture that would be sent at most `max` wide.
    #[cfg(test)]
    fn picture(&mut self, max: u32) -> Picture {
        match self.smaller(max) {
            Some(b) => video::i420_to_picture(&b),
            None => video::i420_to_picture(&self.buf),
        }
    }
}

/// Between the capture callbacks and the sending loop.
#[derive(Default)]
pub(crate) struct Shared {
    /// The newest picture, taken by the sending loop.
    latest: Mutex<Option<Planes>>,
    /// Or the newest picture still to be made (decoded), at most the
    /// given width: made by the sending loop, so pictures that are
    /// replaced before it sends cost nothing.
    #[allow(clippy::type_complexity)]
    later: Mutex<Option<Box<dyn FnOnce(u32) -> Option<Planes> + Send>>>,
    /// Set when capture ended by itself: why (None: the person stopped it
    /// from macOS's own menu).
    ended: Mutex<Option<Option<ScreenTrouble>>>,
}

/// Your own shared screen is shown at most this wide (a copy of what is sent).
pub const PREVIEW_WIDTH: u32 = 960;

/// Where each shared picture goes: the encoder, and a smaller copy to the
/// window so the sharer sees what the others see.
pub(crate) struct Out {
    source: NativeVideoSource,
    preview: Box<dyn Fn(Option<Picture>) + Send>,
    convert: Mutex<video::Converter>,
}

impl Out {
    fn send(&self, mut buf: I420Buffer, started: Instant) {
        self.show(&mut buf);
        video::push(&self.source, buf, started);
    }

    /// Show the sharer a smaller copy of `buf`.
    fn show(&self, buf: &mut I420Buffer) {
        let pic = self.convert.lock().unwrap().small(buf, PREVIEW_WIDTH);
        (self.preview)(Some(pic));
    }
}

/// Start sharing. `preview` gets a copy of each picture sent (at most
/// PREVIEW_WIDTH wide, to show the sharer), and None when sharing ends.
/// `ended` is called when sharing stops without being asked to (with why,
/// or None when it was stopped from macOS's own controls); it isn't called
/// when the returned Feed is dropped.
pub fn start_screen(
    share: Share,
    source: NativeVideoSource,
    limits: Arc<Limits>,
    preview: impl Fn(Option<Picture>) + Send + 'static,
    ended: impl Fn(Option<ScreenTrouble>) + Send + 'static,
) -> Feed {
    let (feed, stop, finished) = Feed::new();
    std::thread::Builder::new()
        .name("workboard-screen".into())
        .spawn(move || {
            let out = Out {
                source,
                preview: Box::new(preview),
                convert: Default::default(),
            };
            let r = match share {
                Share::Pattern(rgb) => {
                    video::run_pattern(
                        rgb,
                        quality::SCREEN_WIDTH,
                        &limits,
                        &stop,
                        |buf, started| out.send(buf, started),
                    );
                    Ok(())
                }
                _ => {
                    eprintln!("workboard screen: starting");
                    imp::capture(share, &out, &limits, &stop)
                }
            };
            if let Err(e) = &r {
                eprintln!("workboard screen: {:?}", e);
            }
            // last, so no picture sent just before stopping stays on screen
            (out.preview)(None);
            finished.store(true, Ordering::Relaxed);
            if !stop.load(Ordering::Relaxed) {
                ended(r.err());
            }
        })
        .expect("start screen thread");
    feed
}

/// How often the last picture of a still screen is sent again.
pub(crate) const STILL_AGAIN: Duration = Duration::from_secs(1);

/// Whether to send the last picture now: a new one came, or the screen has
/// been still for STILL_AGAIN since the last one was sent.
pub(crate) fn send_now(new: bool, last_sent: Option<Instant>, now: Instant) -> bool {
    new || last_sent.is_some_and(|t| now.duration_since(t) >= STILL_AGAIN)
}

/// Send each new picture at most at the frame rate (and the last one again
/// while the screen is still) until stopped or capture ends; `each` runs
/// once a round (to ask for a frame).
fn pump(
    out: &Out,
    limits: &Limits,
    stop: &AtomicBool,
    shared: &Shared,
    mut each: impl FnMut(),
) -> Result<(), ScreenTrouble> {
    let started = Instant::now();
    let mut last: Option<Planes> = None;
    // the smaller copy of `last` sent, and the width it was made for
    let mut smaller: Option<(u32, I420Buffer)> = None;
    let mut last_sent: Option<Instant> = None;
    while !stop.load(Ordering::Relaxed) {
        each();
        let later = shared.later.lock().unwrap().take();
        let newest = match shared.latest.lock().unwrap().take() {
            Some(p) => Some(p),
            None => later.and_then(|make| make(limits.width())),
        };
        let new = match newest {
            Some(p) => {
                last = Some(p);
                smaller = None;
                true
            }
            None => false,
        };
        if let Some(why) = shared.ended.lock().unwrap().take() {
            return why.map_or(Ok(()), Err);
        }
        let now = Instant::now();
        if let Some(p) = last.as_mut().filter(|_| send_now(new, last_sent, now)) {
            // a still screen goes again as it was sent (the encoder holds
            // its own reference; nothing is copied or shown again), unless
            // the size to send changed meanwhile
            let max = limits.width();
            let mut made = new;
            if smaller.as_ref().map(|(m, _)| *m) != Some(max) {
                let fresh = p.smaller(max).map(|b| (max, b));
                made |= fresh.is_some() || smaller.is_some();
                smaller = fresh;
            }
            let buf = match smaller.as_mut() {
                Some((_, b)) => b,
                None => &mut p.buf,
            };
            if made {
                out.show(buf);
            }
            video::push_ref(&out.source, buf, started);
            last_sent = Some(now);
        }
        std::thread::sleep(limits.gap());
    }
    Ok(())
}

#[cfg(not(target_os = "ios"))]
/// libwebrtc's capturer, started on `share`: on macOS CGDisplayStream for
/// displays (where ScreenCaptureKit isn't there) and CGWindowList for
/// windows; on Windows Windows Graphics Capture (or DXGI, or GDI). Frames
/// arrive in the returned `Shared` each time `capture_frame` is called.
fn open_webrtc(
    share: Share,
) -> Result<
    (
        livekit::webrtc::desktop_capturer::DesktopCapturer,
        Arc<Shared>,
    ),
    ScreenTrouble,
> {
    use livekit::webrtc::desktop_capturer::{
        CaptureError, DesktopCaptureSourceType, DesktopCapturer, DesktopCapturerOptions,
    };
    let (ty, id) = match share {
        Share::Display(id) => (DesktopCaptureSourceType::Screen, id),
        Share::Window(id) => (DesktopCaptureSourceType::Window, id),
        Share::Pattern(_) => unreachable!(),
    };
    let mut opts = DesktopCapturerOptions::new(ty);
    opts.set_include_cursor(true);
    #[cfg(target_os = "macos")]
    opts.set_sck_system_picker(false);
    let mut cap = DesktopCapturer::new(opts)
        .ok_or_else(|| ScreenTrouble::Failed("Couldn't start capturing the screen.".into()))?;
    // (a Windows window id is a handle, which only uses its low 32 bits)
    let pick = cap
        .get_source_list()
        .into_iter()
        .find(|s| s.id() as u32 == id);
    if pick.is_none() && matches!(share, Share::Window(_)) {
        return Err(ScreenTrouble::Gone);
    }
    let shared = Arc::new(Shared::default());
    let s = shared.clone();
    cap.start_capture(pick, move |r| match r {
        Ok(f) if f.width() >= 2 && f.height() >= 2 => {
            let p = Planes::from_bgra(f.data(), f.stride(), f.width() as u32, f.height() as u32);
            *s.latest.lock().unwrap() = Some(p);
        }
        Ok(_) | Err(CaptureError::Temporary) => {}
        Err(CaptureError::Permanent) => {
            *s.ended.lock().unwrap() = Some(Some(if allowed() {
                ScreenTrouble::Failed("Screen capture stopped.".into())
            } else {
                ScreenTrouble::NotAllowed
            }));
        }
    });
    Ok((cap, shared))
}

/// Share through libwebrtc's capturer until stopped.
#[cfg(not(target_os = "ios"))]
fn run_webrtc(
    share: Share,
    out: &Out,
    limits: &Limits,
    stop: &AtomicBool,
) -> Result<(), ScreenTrouble> {
    let (mut cap, shared) = open_webrtc(share)?;
    pump(out, limits, stop, &shared, || cap.capture_frame())
}

/// BGRA rows turned `deg` degrees clockwise (0, 90, 180, 270), so the
/// picture stands as the iPad is held. (The iPad turns its pictures while
/// decoding them, screen/broadcast.rs; this checks it.)
#[cfg(test)]
pub(crate) fn turn_bgra(src: Vec<u8>, w: u32, h: u32, deg: i64) -> (Vec<u8>, u32, u32) {
    let (w, h) = (w as usize, h as usize);
    let px = |x: usize, y: usize| &src[(y * w + x) * 4..(y * w + x) * 4 + 4];
    match deg {
        90 | 270 => {
            let mut out = vec![0u8; w * h * 4];
            // the new picture is h wide and w high
            for y in 0..w {
                for x in 0..h {
                    let (sx, sy) = if deg == 90 {
                        (y, h - 1 - x)
                    } else {
                        (w - 1 - y, x)
                    };
                    out[(y * h + x) * 4..(y * h + x) * 4 + 4].copy_from_slice(px(sx, sy));
                }
            }
            (out, h as u32, w as u32)
        }
        180 => {
            let mut out = vec![0u8; w * h * 4];
            for y in 0..h {
                for x in 0..w {
                    out[(y * w + x) * 4..(y * w + x) * 4 + 4]
                        .copy_from_slice(px(w - 1 - x, h - 1 - y));
                }
            }
            (out, w as u32, h as u32)
        }
        _ => (src, w as u32, h as u32),
    }
}

/// The iPad's broadcast extension's messages (and the Mac's tests of them).
#[cfg(any(target_os = "ios", all(test, target_os = "macos")))]
#[path = "screen/broadcast.rs"]
mod broadcast;

/// iPad: libwebrtc has no screen capturer there; iOS's screen broadcast
/// extension sends the pictures instead.
#[cfg(target_os = "ios")]
#[path = "screen/ios.rs"]
mod imp;

/// Windows and other systems: everything through libwebrtc's capturer.
#[cfg(not(any(target_os = "macos", target_os = "ios")))]
#[path = "screen/windows.rs"]
mod imp;

/// The little of Windows itself that sharing needs.
#[cfg(windows)]
pub(crate) mod os {
    use std::ffi::c_void;

    #[repr(C)]
    struct DisplayDevice {
        cb: u32,
        name: [u16; 32],
        string: [u16; 128],
        flags: u32,
        id: [u16; 128],
        key: [u16; 128],
    }

    const ACTIVE: u32 = 0x1;
    const PRIMARY: u32 = 0x4;

    #[link(name = "user32")]
    extern "system" {
        fn EnumDisplayDevicesW(
            device: *const u16,
            n: u32,
            dd: *mut DisplayDevice,
            flags: u32,
        ) -> i32;
    }

    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(reserved: *mut c_void, coinit: u32) -> i32;
        fn CoUninitialize();
    }

    /// The display device number of the main display (libwebrtc's screen id).
    pub fn primary_screen() -> Option<u32> {
        for n in 0..64 {
            let mut d: DisplayDevice = unsafe { std::mem::zeroed() };
            d.cb = std::mem::size_of::<DisplayDevice>() as u32;
            if unsafe { EnumDisplayDevicesW(std::ptr::null(), n, &mut d, 0) } == 0 {
                break;
            }
            if d.flags & (ACTIVE | PRIMARY) == ACTIVE | PRIMARY {
                return Some(n);
            }
        }
        None
    }

    /// COM (and WinRT, which Windows Graphics Capture uses) on this thread
    /// while it lives.
    pub struct Com(bool);

    impl Com {
        /// `sta`: single-threaded, as Media Foundation in nokhwa asks for.
        fn start(sta: bool) -> Com {
            const MULTITHREADED: u32 = 0x0;
            const APARTMENT_THREADED: u32 = 0x2;
            const DISABLE_OLE1DDE: u32 = 0x4;
            let mode = if sta {
                APARTMENT_THREADED | DISABLE_OLE1DDE
            } else {
                MULTITHREADED
            };
            Com(unsafe { CoInitializeEx(std::ptr::null_mut(), mode) } >= 0)
        }

        pub fn init() -> Com {
            Com::start(false)
        }

        pub fn init_sta() -> Com {
            Com::start(true)
        }
    }

    impl Drop for Com {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() }
            }
        }
    }
}

#[cfg(not(windows))]
#[allow(dead_code)]
pub(crate) mod os {
    pub fn primary_screen() -> Option<u32> {
        None
    }

    pub struct Com;

    impl Com {
        pub fn init() -> Com {
            Com
        }

        pub fn init_sta() -> Com {
            Com
        }
    }
}

// objc 0.2's macros check a cfg this crate doesn't declare
#[cfg(target_os = "macos")]
#[allow(unexpected_cfgs)]
#[path = "screen/macos.rs"]
mod imp;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_turn_clockwise() {
        // 2x1: red, blue (BGRA)
        let src = vec![0, 0, 255, 255, 255, 0, 0, 255];
        let (out, w, h) = turn_bgra(src.clone(), 2, 1, 90);
        assert_eq!((w, h), (1, 2));
        // clockwise: the left (red) goes on top
        assert_eq!(&out[0..4], &[0, 0, 255, 255]);
        let (out, w, h) = turn_bgra(src.clone(), 2, 1, 270);
        assert_eq!((w, h), (1, 2));
        assert_eq!(&out[0..4], &[255, 0, 0, 255]);
        let (out, _, _) = turn_bgra(src, 2, 1, 180);
        assert_eq!(&out[0..4], &[255, 0, 0, 255]);
    }
    use crate::quality::Kind;

    #[test]
    fn a_still_screen_is_sent_again_once_a_second_not_at_the_frame_rate() {
        let t0 = Instant::now();
        // a new picture goes at once
        assert!(send_now(true, None, t0));
        assert!(send_now(true, Some(t0), t0));
        // nothing new: not again within the second
        assert!(!send_now(false, None, t0));
        assert!(!send_now(false, Some(t0), t0 + Duration::from_millis(100)));
        assert!(!send_now(false, Some(t0), t0 + Duration::from_millis(999)));
        // then again
        assert!(send_now(false, Some(t0), t0 + STILL_AGAIN));
    }

    #[test]
    fn frames_convert_and_scale_to_the_limit() {
        // a blue BGRA picture, 64x36
        let (w, h) = (64u32, 36u32);
        let px: Vec<u8> = std::iter::repeat([220u8, 40, 30, 255])
            .take((w * h) as usize)
            .flatten()
            .collect();
        let mut p = Planes::from_bgra(&px, w * 4, w, h);
        let pic = p.picture(1920);
        assert_eq!((pic.width, pic.height), (64, 36));
        let a = pic.average();
        assert!(a[2] > 180 && a[0] < 70, "{:?}", a);
        // scaled down to the limit
        let small = p.picture(32);
        assert_eq!((small.width, small.height), (32, 18));
        // NV12 too (odd sizes are cut to even)
        let (y, u, v) = (81u8, 90u8, 240u8); // red
        let y_plane = vec![y; 65 * 37];
        let uv: Vec<u8> = std::iter::repeat([u, v]).take(33 * 19).flatten().collect();
        let mut p = Planes::from_nv12(&y_plane, 65, &uv, 66, 65, 37);
        let pic = p.picture(1920);
        assert_eq!((pic.width, pic.height), (64, 36));
        assert!(pic.average()[0] > 200, "{:?}", pic.average());
    }

    /// A still screen goes out again once a second without being shown
    /// to the sharer again; a new size to send makes it again (and shows it).
    #[test]
    fn a_still_screen_is_sent_again_without_a_new_preview() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let _in_rt = rt.enter();
        let source = NativeVideoSource::new(
            livekit::webrtc::video_source::VideoResolution {
                width: 1920,
                height: 1080,
            },
            true,
        );
        let track = livekit::prelude::LocalVideoTrack::create_video_track(
            "screen",
            livekit::webrtc::prelude::RtcVideoSource::Native(source.clone()),
        );
        let mut stream =
            livekit::webrtc::video_stream::native::NativeVideoStream::new(track.rtc_track());
        let shown = Arc::new(Mutex::new(vec![]));
        let s2 = shown.clone();
        let out = Out {
            source,
            preview: Box::new(move |p: Option<Picture>| {
                if let Some(p) = p {
                    s2.lock().unwrap().push(p.width);
                }
            }),
            convert: Default::default(),
        };
        let shared = Shared::default();
        let (w, h) = (1920u32, 1080u32);
        let px: Vec<u8> = std::iter::repeat([220u8, 40, 30, 255])
            .take((w * h) as usize)
            .flatten()
            .collect();
        *shared.latest.lock().unwrap() = Some(Planes::from_bgra(&px, w * 4, w, h));
        let limits = Limits::new(Kind::Screen);
        let stop = AtomicBool::new(false);
        let sizes = std::thread::scope(|sc| {
            let (l, st, sh) = (&limits, &stop, &shared);
            sc.spawn(move || pump(&out, l, st, sh, || {}).unwrap());
            let sizes = rt.block_on(async {
                use futures_util::StreamExt;
                let mut sizes = vec![];
                let until = tokio::time::Instant::now() + Duration::from_millis(3500);
                while let Ok(Some(f)) = tokio::time::timeout_at(until, stream.next()).await {
                    sizes.push(f.buffer.width());
                    if sizes.len() == 2 {
                        // the connection got poor: smaller from now on
                        limits.set((640, 10));
                    }
                }
                sizes
            });
            stop.store(true, Ordering::Relaxed);
            sizes
        });
        // the picture, again a second later, then again smaller
        assert!(sizes.len() >= 3, "{:?}", sizes);
        assert_eq!(&sizes[..2], &[1920, 1920]);
        assert!(sizes[2..].iter().all(|w| *w == 640), "{:?}", sizes);
        // shown when new and when made smaller, not when only sent again
        assert_eq!(*shown.lock().unwrap(), vec![PREVIEW_WIDTH, 640]);
    }

    /// Capture `share` for real and give the size of the first picture with
    /// something on it.
    fn capture_one(share: Share) -> (u32, u32) {
        use livekit::webrtc::prelude::VideoBuffer;
        let rt = tokio::runtime::Runtime::new().unwrap();
        let _in_rt = rt.enter();
        let source = NativeVideoSource::new(
            livekit::webrtc::video_source::VideoResolution {
                width: 1920,
                height: 1080,
            },
            true,
        );
        let track = livekit::prelude::LocalVideoTrack::create_video_track(
            "screen",
            livekit::webrtc::prelude::RtcVideoSource::Native(source.clone()),
        );
        let mut stream =
            livekit::webrtc::video_stream::native::NativeVideoStream::new(track.rtc_track());
        let ended = Arc::new(Mutex::new(None));
        let e = ended.clone();
        let feed = start_screen(
            share,
            source,
            Limits::new(Kind::Screen),
            |_| {},
            move |why| *e.lock().unwrap() = Some(why),
        );
        // the first frames can be the source's black keep-alive pictures:
        // wait for one with something on it
        let got = rt.block_on(async {
            use futures_util::StreamExt;
            tokio::time::timeout(std::time::Duration::from_secs(10), async {
                while let Some(f) = stream.next().await {
                    let b = f.buffer.to_i420();
                    let (y, _, _) = b.data();
                    let avg = y.iter().map(|v| *v as u64).sum::<u64>() / y.len().max(1) as u64;
                    if avg > 20 {
                        return Some((b.width(), b.height()));
                    }
                }
                None
            })
            .await
        });
        drop(feed);
        assert!(
            ended.lock().unwrap().is_none(),
            "{:?}",
            ended.lock().unwrap()
        );
        got.expect("a frame within 10 s").expect("stream open")
    }

    /// Windows: the displays are listed (main one first) and libwebrtc's
    /// capturer gives a picture of the main one, the way sharing does.
    #[test]
    #[cfg(windows)]
    fn windows_lists_and_captures_the_main_display() {
        let list = sources().expect("sources");
        eprintln!("{:?}", list);
        let main = list.first().expect("a display");
        assert!(main.main && main.kind == SourceKind::Display, "{:?}", list);
        let _com = os::Com::init();
        let (mut cap, shared) = open_webrtc(main.share()).expect("start capturing");
        let until = Instant::now() + std::time::Duration::from_secs(10);
        let mut p = loop {
            cap.capture_frame();
            if let Some(p) = shared.latest.lock().unwrap().take() {
                break p;
            }
            if let Some(why) = shared.ended.lock().unwrap().take() {
                panic!("capture ended: {:?}", why);
            }
            assert!(Instant::now() < until, "no picture in 10 s");
            std::thread::sleep(std::time::Duration::from_millis(50));
        };
        eprintln!("main display: {}x{}", p.w, p.h);
        assert!(p.w >= 320 && p.h >= 200, "{}x{}", p.w, p.h);
        // and it can be sent
        let pic = p.picture(quality::SCREEN_WIDTH);
        assert!(pic.width <= quality::SCREEN_WIDTH);
    }

    /// Real capture of this computer's main display and of a window, for a
    /// hands-on check: `cargo test -p wb-voice real_ -- --ignored --nocapture`.
    /// Needs the Screen Recording permission for the terminal.
    #[test]
    #[ignore]
    fn real_screen_and_window_capture_send_frames() {
        assert!(allowed(), "no Screen Recording permission");
        let list = sources().expect("sources");
        let displays = list
            .iter()
            .filter(|s| s.kind == SourceKind::Display)
            .count();
        eprintln!("{} displays, {} windows", displays, list.len() - displays);
        let main = list.iter().find(|s| s.main).expect("a main display");
        let (w, h) = capture_one(main.share());
        eprintln!("display: {}x{}", w, h);
        assert!(w >= 640 && w <= quality::SCREEN_WIDTH, "{}x{}", w, h);
        if let Some(win) = list.iter().find(|s| s.kind == SourceKind::Window) {
            let (w, h) = capture_one(win.share());
            eprintln!("window: {}x{}", w, h);
            assert!(w >= 100 && w <= quality::SCREEN_WIDTH, "{}x{}", w, h);
        }
    }
}
