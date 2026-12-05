// Screen sharing on iPad (see screen.rs). An iPad app can't capture other
// apps itself: iOS runs the screen broadcast extension the iPhone app has
// (ios/WorkboardBroadcast, LiveKit's LKSampleHandler), built into this app
// as <bundle id>.broadcast. Sharing here opens a socket in the app group's
// folder (group.<bundle id>/rtc_SSFD, the place LiveKit's extension looks),
// shows iOS's broadcast sheet, and takes the frames the extension sends
// while the person is anywhere on the iPad.
//
// The extension's messages, as LiveKit writes them (its IPCChannel and
// BroadcastIPCHeader): a little-endian u32 of the message's size and one of
// its payload's, then a property list header, then the payload. A picture's
// header is {"image": {"_0": {"width", "height"}, "_1": rotation}} and its
// payload a JPEG.

use super::broadcast::read_frames;
use super::*;
use objc::runtime::Object;
use objc::{class, msg_send, sel, sel_impl};
use std::ffi::{c_char, c_void, CString};
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::ptr::null_mut;

type CFRef = *const c_void;

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFNotificationCenterGetDarwinNotifyCenter() -> CFRef;
    fn CFNotificationCenterPostNotification(
        center: CFRef,
        name: CFRef,
        object: CFRef,
        info: CFRef,
        now: u8,
    );
}
#[link(name = "ReplayKit", kind = "framework")]
extern "C" {}
extern "C" {
    static _dispatch_main_q: c_void;
    fn dispatch_async_f(queue: *const c_void, ctx: *mut c_void, work: extern "C" fn(*mut c_void));
}

/// What the extension's socket is called (LiveKit's BroadcastBundleInfo).
const SOCKET: &str = "rtc_SSFD";
/// How long the broadcast sheet may stay open before sharing gives up.
const START_WAIT: Duration = Duration::from_secs(90);

unsafe fn ns(s: &str) -> *mut Object {
    let c = CString::new(s).unwrap_or_default();
    msg_send![class!(NSString), stringWithUTF8String: c.as_ptr()]
}

unsafe fn rust(s: *mut Object) -> Option<String> {
    if s.is_null() {
        return None;
    }
    let p: *const c_char = msg_send![s, UTF8String];
    (!p.is_null()).then(|| std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned())
}

fn bundle_id() -> Option<String> {
    // SAFETY: NSBundle, read only
    unsafe {
        let b: *mut Object = msg_send![class!(NSBundle), mainBundle];
        rust(msg_send![b, bundleIdentifier])
    }
}

/// The socket's place in the app group's folder; None when the app has no
/// app group (a build signed without it).
fn socket_path() -> Option<PathBuf> {
    let group = format!("group.{}", bundle_id()?);
    // SAFETY: NSFileManager, read only
    unsafe {
        let fm: *mut Object = msg_send![class!(NSFileManager), defaultManager];
        let url: *mut Object =
            msg_send![fm, containerURLForSecurityApplicationGroupIdentifier: ns(&group)];
        if url.is_null() {
            return None;
        }
        rust(msg_send![url, path]).map(|p| PathBuf::from(p).join(SOCKET))
    }
}

pub fn allowed() -> bool {
    true
}
pub fn ask() -> bool {
    true
}

/// One thing to share: the whole iPad screen (iOS shares nothing smaller).
pub fn sources() -> Result<Vec<Source>, ScreenTrouble> {
    Ok(vec![Source {
        kind: SourceKind::Display,
        id: 0,
        name: "iPad screen".into(),
        main: true,
    }])
}

/// iOS's broadcast sheet with this app's extension chosen, opened on the
/// main thread (RPSystemBroadcastPickerView's own button, pressed for the
/// person, as LiveKit does).
fn show_broadcast_sheet() {
    extern "C" fn on_main(_: *mut c_void) {
        // SAFETY: UIKit on the main thread
        unsafe {
            let picker: *mut Object = msg_send![class!(RPSystemBroadcastPickerView), new];
            if picker.is_null() {
                return;
            }
            if let Some(b) = bundle_id() {
                let _: () = msg_send![picker, setPreferredExtension: ns(&format!("{b}.broadcast"))];
            }
            let _: () = msg_send![picker, setShowsMicrophoneButton: false];
            let views: *mut Object = msg_send![picker, subviews];
            let n: usize = msg_send![views, count];
            for i in 0..n {
                let v: *mut Object = msg_send![views, objectAtIndex: i];
                let button: bool = msg_send![v, isKindOfClass: class!(UIButton)];
                if button {
                    // UIControlEventTouchUpInside
                    let _: () = msg_send![v, sendActionsForControlEvents: 1usize << 6];
                    break;
                }
            }
            let _: () = msg_send![picker, release];
        }
    }
    // SAFETY: the main queue, with a plain function and no context
    unsafe { dispatch_async_f(&_dispatch_main_q, null_mut(), on_main) }
}

/// Tell the extension to end the broadcast (LiveKit's Darwin notification).
fn request_stop() {
    // SAFETY: the Darwin notify center and a constant name
    unsafe {
        let name = ns("iOS_BroadcastRequestStop");
        CFNotificationCenterPostNotification(
            CFNotificationCenterGetDarwinNotifyCenter(),
            name as CFRef,
            std::ptr::null(),
            std::ptr::null(),
            1,
        );
    }
}

pub fn capture(
    _share: Share,
    out: &Out,
    limits: &Limits,
    stop: &AtomicBool,
) -> Result<(), ScreenTrouble> {
    let path = socket_path().ok_or_else(|| {
        ScreenTrouble::Failed(
            "Screen sharing needs the App Store or TestFlight version of Workboard Desk.".into(),
        )
    })?;
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(&path)
        .map_err(|e| ScreenTrouble::Failed(format!("Couldn't get ready to share: {e}")))?;
    listener
        .set_nonblocking(true)
        .map_err(|e| ScreenTrouble::Failed(e.to_string()))?;
    show_broadcast_sheet();
    // the extension connects once the person taps Start Broadcast
    let asked = Instant::now();
    let stream = loop {
        if stop.load(Ordering::Relaxed) {
            let _ = std::fs::remove_file(&path);
            return Ok(());
        }
        match listener.accept() {
            Ok((s, _)) => break s,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                if asked.elapsed() > START_WAIT {
                    let _ = std::fs::remove_file(&path);
                    return Err(ScreenTrouble::Failed(
                        "The screen broadcast didn't start.".into(),
                    ));
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(e) => {
                let _ = std::fs::remove_file(&path);
                return Err(ScreenTrouble::Failed(e.to_string()));
            }
        }
    };
    let _ = std::fs::remove_file(&path);
    let _ = stream.set_nonblocking(false);
    let shared = Arc::new(Shared::default());
    let reader = stream.try_clone().ok();
    let s2 = shared.clone();
    let read = std::thread::Builder::new()
        .name("workboard-broadcast".into())
        .spawn(move || {
            if let Some(r) = reader {
                read_frames(r, &s2);
            }
            // ended from iOS's own controls (the red status bar)
            *s2.ended.lock().unwrap() = Some(None);
        })
        .map_err(|e| ScreenTrouble::Failed(e.to_string()))?;
    let result = pump(out, limits, stop, &shared, || {});
    // stopped here (or by iOS): the extension ends its broadcast
    request_stop();
    let _ = stream.shutdown(std::net::Shutdown::Both);
    let _ = read.join();
    result
}
