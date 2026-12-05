// The camera on iPad (see video.rs). nokhwa's AVFoundation backend only
// works on macOS, so the iPad reads AVCaptureSession itself: frames come as
// NV12 on a queue of AVFoundation's, are copied out, and the camera thread
// turns them into I420 like the Mac's.

use super::*;
use objc::declare::ClassDecl;
use objc::runtime::{Class, Object, Sel, BOOL, YES};
use objc::{class, msg_send, sel, sel_impl};
use std::ffi::{c_char, c_void, CString};
use std::ptr::null_mut;
use std::sync::mpsc::{sync_channel, SyncSender};
use std::sync::OnceLock;

#[link(name = "AVFoundation", kind = "framework")]
extern "C" {
    static AVMediaTypeVideo: *mut Object;
    static AVCaptureDeviceTypeBuiltInWideAngleCamera: *mut Object;
    static AVCaptureSessionPreset640x480: *mut Object;
    static AVCaptureSessionPreset1280x720: *mut Object;
}
#[link(name = "CoreMedia", kind = "framework")]
extern "C" {
    fn CMSampleBufferGetImageBuffer(sample: *mut c_void) -> *mut c_void;
}
#[link(name = "CoreVideo", kind = "framework")]
extern "C" {
    static kCVPixelBufferPixelFormatTypeKey: *mut Object;
    fn CVPixelBufferLockBaseAddress(pb: *mut c_void, flags: u64) -> i32;
    fn CVPixelBufferUnlockBaseAddress(pb: *mut c_void, flags: u64) -> i32;
    fn CVPixelBufferGetWidth(pb: *mut c_void) -> usize;
    fn CVPixelBufferGetHeight(pb: *mut c_void) -> usize;
    fn CVPixelBufferGetPlaneCount(pb: *mut c_void) -> usize;
    fn CVPixelBufferGetBaseAddressOfPlane(pb: *mut c_void, plane: usize) -> *const u8;
    fn CVPixelBufferGetBytesPerRowOfPlane(pb: *mut c_void, plane: usize) -> usize;
}
extern "C" {
    fn dispatch_queue_create(label: *const c_char, attr: *mut c_void) -> *mut c_void;
}

/// kCVPixelFormatType_420YpCbCr8BiPlanarFullRange ('420f'): NV12
const NV12: i64 = u32::from_be_bytes(*b"420f") as i64;
/// AVCaptureDevicePosition
const FRONT: isize = 2;
/// kCVPixelBufferLock_ReadOnly
const READ_ONLY: u64 = 1;

/// One picture from the camera: NV12 rows packed tight.
type Frame = (Vec<u8>, u32, u32);

unsafe fn rust(s: *mut Object) -> String {
    if s.is_null() {
        return String::new();
    }
    let p: *const c_char = msg_send![s, UTF8String];
    if p.is_null() {
        return String::new();
    }
    std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned()
}

/// Ask iPadOS for the camera (the first time it shows the permission window).
fn allowed() -> Result<(), String> {
    const DENIED: &str =
        "Workboard Desk isn't allowed to use the camera. Turn it on in Settings > Workboard Desk.";
    // SAFETY: AVCaptureDevice's class methods, from any thread
    unsafe {
        let st: isize =
            msg_send![class!(AVCaptureDevice), authorizationStatusForMediaType: AVMediaTypeVideo];
        match st {
            3 => Ok(()),
            0 => {
                let (tx, rx) = mpsc::channel();
                let done = block::ConcreteBlock::new(move |ok: BOOL| {
                    let _ = tx.send(ok == YES);
                })
                .copy();
                let _: () = msg_send![class!(AVCaptureDevice), requestAccessForMediaType: AVMediaTypeVideo completionHandler: &*done];
                match rx.recv_timeout(Duration::from_secs(60)) {
                    Ok(true) => Ok(()),
                    Ok(false) => Err(DENIED.into()),
                    Err(_) => Err("The camera didn't answer (no permission was given).".into()),
                }
            }
            _ => Err(DENIED.into()),
        }
    }
}

/// The iPad's cameras, the front one first.
unsafe fn devices() -> Vec<*mut Object> {
    let types: *mut Object =
        msg_send![class!(NSArray), arrayWithObject: AVCaptureDeviceTypeBuiltInWideAngleCamera];
    let found: *mut Object = msg_send![class!(AVCaptureDeviceDiscoverySession), discoverySessionWithDeviceTypes: types mediaType: AVMediaTypeVideo position: 0isize];
    if found.is_null() {
        return vec![];
    }
    let list: *mut Object = msg_send![found, devices];
    let n: usize = msg_send![list, count];
    let mut out: Vec<*mut Object> = (0..n).map(|i| msg_send![list, objectAtIndex: i]).collect();
    out.sort_by_key(|d| {
        let pos: isize = msg_send![*d, position];
        pos != FRONT
    });
    out
}

/// The cameras' names ("Front Camera", "Back Camera").
pub(crate) fn camera_names() -> Vec<String> {
    // SAFETY: AVFoundation objects, read only
    unsafe {
        devices()
            .into_iter()
            .map(|d| rust(msg_send![d, localizedName]))
            .collect()
    }
}

/// The class AVFoundation hands frames to; each object keeps a boxed
/// SyncSender in its `wbTx`.
fn sink_class() -> &'static Class {
    static CLASS: OnceLock<usize> = OnceLock::new();
    let c = *CLASS.get_or_init(|| {
        let mut decl = ClassDecl::new("WBCameraSink", class!(NSObject)).expect("WBCameraSink");
        decl.add_ivar::<*mut c_void>("wbTx");
        extern "C" fn frame(
            this: &Object,
            _: Sel,
            _out: *mut Object,
            sample: *mut c_void,
            _c: *mut Object,
        ) {
            // SAFETY: the sample buffer AVFoundation gives for this call,
            // and the sender `read` boxed and keeps until the sink is gone
            unsafe {
                let tx = *this.get_ivar::<*mut c_void>("wbTx") as *const SyncSender<Frame>;
                if tx.is_null() {
                    return;
                }
                if let Some(f) = copy_nv12(CMSampleBufferGetImageBuffer(sample)) {
                    // the camera thread is behind: this one is dropped
                    let _ = (*tx).try_send(f);
                }
            }
        }
        // SAFETY: the method's types match its selector
        unsafe {
            decl.add_method(
                sel!(captureOutput:didOutputSampleBuffer:fromConnection:),
                frame as extern "C" fn(&Object, Sel, *mut Object, *mut c_void, *mut Object),
            );
        }
        decl.register() as *const Class as usize
    });
    // SAFETY: registered above and never freed
    unsafe { &*(c as *const Class) }
}

/// The picture in an NV12 pixel buffer, rows packed tight.
unsafe fn copy_nv12(pb: *mut c_void) -> Option<Frame> {
    if pb.is_null() || CVPixelBufferLockBaseAddress(pb, READ_ONLY) != 0 {
        return None;
    }
    let (w, h) = (CVPixelBufferGetWidth(pb), CVPixelBufferGetHeight(pb));
    let mut out = None;
    if CVPixelBufferGetPlaneCount(pb) == 2 && w >= 2 && h >= 2 {
        let mut buf = Vec::with_capacity(w * h * 3 / 2);
        for (plane, rows) in [(0, h), (1, h / 2)] {
            let base = CVPixelBufferGetBaseAddressOfPlane(pb, plane);
            let stride = CVPixelBufferGetBytesPerRowOfPlane(pb, plane);
            if base.is_null() || stride < w {
                buf.clear();
                break;
            }
            for r in 0..rows {
                buf.extend_from_slice(std::slice::from_raw_parts(base.add(r * stride), w));
            }
        }
        if buf.len() == w * h + w * (h / 2) {
            out = Some((buf, w as u32, h as u32));
        }
    }
    CVPixelBufferUnlockBaseAddress(pb, READ_ONLY);
    out
}

/// Which way up the iPad is, as AVCaptureVideoOrientation (UIDevice's
/// 1-4 are the same numbers); None lying flat.
unsafe fn device_turn() -> Option<isize> {
    let dev: *mut Object = msg_send![class!(UIDevice), currentDevice];
    let o: isize = msg_send![dev, orientation];
    (1..=4).contains(&o).then_some(o)
}

/// Read the camera until stopped (see read_camera in video.rs).
pub(super) fn read_camera(
    name: Option<&str>,
    width: u32,
    limits: &Limits,
    stop: &AtomicBool,
    mut out: impl FnMut(I420Buffer),
) -> Result<(), String> {
    allowed()?;
    let (tx, rx) = sync_channel::<Frame>(1);
    // SAFETY: AVFoundation set up and torn down on this thread; the sink's
    // sender is freed only after the session has stopped and let go of it
    unsafe {
        let all = devices();
        let dev = all
            .iter()
            .find(|d| Some(rust(msg_send![**d, localizedName]).as_str()) == name)
            .or(all.first())
            .copied()
            .ok_or("No camera found on this iPad.")?;
        let session: *mut Object = msg_send![class!(AVCaptureSession), new];
        let preset = if width <= 640 {
            AVCaptureSessionPreset640x480
        } else {
            AVCaptureSessionPreset1280x720
        };
        let ok: BOOL = msg_send![session, canSetSessionPreset: preset];
        if ok == YES {
            let _: () = msg_send![session, setSessionPreset: preset];
        }
        let mut err: *mut Object = null_mut();
        let input: *mut Object =
            msg_send![class!(AVCaptureDeviceInput), deviceInputWithDevice: dev error: &mut err];
        let can: BOOL = if input.is_null() {
            objc::runtime::NO
        } else {
            msg_send![session, canAddInput: input]
        };
        if can != YES {
            let _: () = msg_send![session, release];
            return Err("Couldn't open the camera (another app may be using it).".into());
        }
        let _: () = msg_send![session, addInput: input];
        let output: *mut Object = msg_send![class!(AVCaptureVideoDataOutput), new];
        let fmt: *mut Object = msg_send![class!(NSNumber), numberWithLongLong: NV12];
        let settings: *mut Object = msg_send![class!(NSDictionary), dictionaryWithObject: fmt forKey: kCVPixelBufferPixelFormatTypeKey];
        let _: () = msg_send![output, setVideoSettings: settings];
        let _: () = msg_send![output, setAlwaysDiscardsLateVideoFrames: YES];
        let sink: *mut Object = msg_send![sink_class(), new];
        let boxed = Box::into_raw(Box::new(tx));
        (*sink).set_ivar::<*mut c_void>("wbTx", boxed as *mut c_void);
        let label = CString::new("workboard.camera").unwrap();
        let queue = dispatch_queue_create(label.as_ptr(), null_mut());
        let _: () = msg_send![output, setSampleBufferDelegate: sink queue: queue];
        let _: () = msg_send![session, addOutput: output];
        let conn: *mut Object = msg_send![output, connectionWithMediaType: AVMediaTypeVideo];
        // (UIDevice only keeps `orientation` up to date once asked to)
        let dev_obj: *mut Object = msg_send![class!(UIDevice), currentDevice];
        let _: () = msg_send![dev_obj, beginGeneratingDeviceOrientationNotifications];
        let mut turn = None;
        let turn_to = |turn: &mut Option<isize>| {
            let now = device_turn().or(*turn).unwrap_or(3);
            let supported: BOOL = if conn.is_null() {
                objc::runtime::NO
            } else {
                msg_send![conn, isVideoOrientationSupported]
            };
            if Some(now) != *turn && supported == YES {
                let _: () = msg_send![conn, setVideoOrientation: now];
            }
            *turn = Some(now);
        };
        turn_to(&mut turn);
        let _: () = msg_send![session, startRunning];
        let mut last = Instant::now() - limits.gap();
        let mut checked = Instant::now();
        let mut result = Ok(());
        let mut waited = Duration::ZERO;
        while !stop.load(Ordering::Relaxed) {
            if checked.elapsed() >= Duration::from_millis(500) {
                // the picture turns with the iPad
                turn_to(&mut turn);
                checked = Instant::now();
            }
            let Ok((buf, w, h)) = rx.recv_timeout(Duration::from_millis(250)) else {
                waited += Duration::from_millis(250);
                // in Split View, or taken by another app: iOS pauses it
                let running: BOOL = msg_send![session, isRunning];
                if running != YES && waited > Duration::from_secs(10) {
                    result = Err("The camera stopped.".into());
                    break;
                }
                continue;
            };
            waited = Duration::ZERO;
            if last.elapsed() < limits.gap() {
                continue;
            }
            last = Instant::now();
            out(nv12_to_i420(&buf, w, h, limits.width()));
        }
        let _: () = msg_send![session, stopRunning];
        let _: () = msg_send![output, setSampleBufferDelegate: null_mut::<Object>() queue: null_mut::<c_void>()];
        let _: () = msg_send![dev_obj, endGeneratingDeviceOrientationNotifications];
        let _: () = msg_send![session, release];
        let _: () = msg_send![output, release];
        // a frame handed over just before may still be running
        std::thread::sleep(Duration::from_millis(100));
        (*sink).set_ivar::<*mut c_void>("wbTx", null_mut());
        let _: () = msg_send![sink, release];
        drop(Box::from_raw(boxed));
        result
    }
}
