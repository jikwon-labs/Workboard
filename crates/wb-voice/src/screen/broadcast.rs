// The messages LiveKit's screen broadcast extension sends (see
// screen/ios.rs): pictures for an iPad's shared screen. Apart so the Mac's
// tests can read made-up ones (Foundation and ImageIO are on both).

use super::*;
use objc::rc::autoreleasepool;
use objc::runtime::Object;
use objc::{class, msg_send, sel, sel_impl};
use std::ffi::{c_void, CString};
use std::io::Read;
use std::ptr::null_mut;

type CFRef = *const c_void;

#[repr(C)]
#[derive(Clone, Copy)]
struct CGRect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFRelease(r: CFRef);
}
#[link(name = "ImageIO", kind = "framework")]
extern "C" {
    fn CGImageSourceCreateWithData(data: CFRef, options: CFRef) -> CFRef;
    fn CGImageSourceCreateImageAtIndex(src: CFRef, i: usize, options: CFRef) -> CFRef;
}
#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGImageGetWidth(img: CFRef) -> usize;
    fn CGImageGetHeight(img: CFRef) -> usize;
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
    fn CGContextTranslateCTM(ctx: CFRef, tx: f64, ty: f64);
    fn CGContextRotateCTM(ctx: CFRef, angle: f64);
}
/// kCGImageAlphaNoneSkipFirst | kCGBitmapByteOrder32Little: BGRA in memory
const BGRX: u32 = 6 | (2 << 12);

unsafe fn ns(s: &str) -> *mut Object {
    let c = CString::new(s).unwrap_or_default();
    msg_send![class!(NSString), stringWithUTF8String: c.as_ptr()]
}

/// A JPEG as BGRA rows (4 bytes a pixel, rows packed tight), turned `turn`
/// degrees clockwise (0, 90, 180, 270) so it stands as the iPad is held,
/// and made at most `max` wide (after turning): all in one CoreGraphics
/// drawing, without a full-size picture in between.
/// Runs on the sending loop's thread, which has no autorelease pool of its
/// own: the NSData made for each picture goes with this one, not when the
/// thread ends (it would hold every frame of the share).
fn jpeg_to_bgra(jpeg: &[u8], turn: i64, max: u32) -> Option<(Vec<u8>, u32, u32)> {
    // SAFETY: CoreGraphics objects made and released here
    autoreleasepool(|| unsafe {
        let data: *mut Object = msg_send![class!(NSData), dataWithBytes: jpeg.as_ptr() as *const c_void length: jpeg.len()];
        let src = CGImageSourceCreateWithData(data as CFRef, std::ptr::null());
        if src.is_null() {
            return None;
        }
        let img = CGImageSourceCreateImageAtIndex(src, 0, std::ptr::null());
        CFRelease(src);
        if img.is_null() {
            return None;
        }
        let (w, h) = (CGImageGetWidth(img) as u32, CGImageGetHeight(img) as u32);
        let sideways = matches!(turn, 90 | 270);
        // its size turned, then made to fit
        let (tw, th) = if sideways { (h, w) } else { (w, h) };
        let (ow, oh) = if tw > max {
            video::send_size(tw, th, max)
        } else {
            (tw, th)
        };
        // the picture's own size, drawn turned into ow x oh
        let (dw, dh) = if sideways { (oh, ow) } else { (ow, oh) };
        let (ow, oh) = (ow as usize, oh as usize);
        let mut buf = vec![0u8; ow * oh * 4];
        let space = CGColorSpaceCreateDeviceRGB();
        let ctx = CGBitmapContextCreate(
            buf.as_mut_ptr() as *mut c_void,
            ow,
            oh,
            8,
            ow * 4,
            space,
            BGRX,
        );
        CFRelease(space);
        if ctx.is_null() || w < 2 || h < 2 {
            if !ctx.is_null() {
                CFRelease(ctx);
            }
            CFRelease(img);
            return None;
        }
        // (CoreGraphics' y goes up: a turn clockwise on screen is a
        // negative angle)
        let half = std::f64::consts::FRAC_PI_2;
        match turn {
            90 => {
                CGContextTranslateCTM(ctx, 0.0, oh as f64);
                CGContextRotateCTM(ctx, -half);
            }
            270 => {
                CGContextTranslateCTM(ctx, ow as f64, 0.0);
                CGContextRotateCTM(ctx, half);
            }
            180 => {
                CGContextTranslateCTM(ctx, ow as f64, oh as f64);
                CGContextRotateCTM(ctx, 2.0 * half);
            }
            _ => {}
        }
        let rect = CGRect {
            x: 0.0,
            y: 0.0,
            w: dw as f64,
            h: dh as f64,
        };
        CGContextDrawImage(ctx, rect, img);
        CFRelease(ctx);
        CFRelease(img);
        Some((buf, ow as u32, oh as u32))
    })
}

/// A picture message's rotation, from its property list header; None for
/// any other message (sound). In its own autorelease pool, as
/// `jpeg_to_bgra`: the reading thread has none, and the NSData, property
/// list and strings of every message would pile up until the share ends.
fn picture_turn(header: &[u8]) -> Option<i64> {
    // SAFETY: Foundation's property list reader on bytes we own
    autoreleasepool(|| unsafe {
        let data: *mut Object = msg_send![class!(NSData), dataWithBytes: header.as_ptr() as *const c_void length: header.len()];
        let mut err: *mut Object = null_mut();
        let plist: *mut Object = msg_send![class!(NSPropertyListSerialization), propertyListWithData: data options: 0usize format: null_mut::<usize>() error: &mut err];
        if plist.is_null() {
            return None;
        }
        let is_dict: bool = msg_send![plist, isKindOfClass: class!(NSDictionary)];
        if !is_dict {
            return None;
        }
        let image: *mut Object = msg_send![plist, objectForKey: ns("image")];
        if image.is_null() {
            return None;
        }
        let turn: *mut Object = msg_send![image, objectForKey: ns("_1")];
        Some(if turn.is_null() {
            0
        } else {
            msg_send![turn, longLongValue]
        })
    })
}

/// Read the extension's messages until it goes away: each picture goes to
/// `shared` as the newest, decoded only if the sending loop takes it.
pub(crate) fn read_frames(mut s: impl Read, shared: &Shared) {
    let mut head = [0u8; 8];
    loop {
        if s.read_exact(&mut head).is_err() {
            break;
        }
        let total = u32::from_le_bytes(head[0..4].try_into().unwrap()) as usize;
        let payload = u32::from_le_bytes(head[4..8].try_into().unwrap()) as usize;
        // (a 4K screen's JPEG is a few MB; anything far beyond is garbage)
        if payload > total || total > 64 << 20 {
            break;
        }
        let mut msg = vec![0u8; total];
        if s.read_exact(&mut msg).is_err() {
            break;
        }
        let Some(turn) = picture_turn(&msg[..total - payload]) else {
            continue;
        };
        *shared.later.lock().unwrap() = Some(Box::new(move |max| {
            let (bgra, w, h) = jpeg_to_bgra(&msg[total - payload..], turn, max)?;
            Some(Planes::from_bgra(&bgra, w * 4, w, h))
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A message as LiveKit's extension frames it.
    fn message(header: &str, payload: &[u8]) -> Vec<u8> {
        let mut m = vec![];
        m.extend(((header.len() + payload.len()) as u32).to_le_bytes());
        m.extend((payload.len() as u32).to_le_bytes());
        m.extend(header.as_bytes());
        m.extend(payload);
        m
    }

    fn plist(body: &str) -> String {
        format!(r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0">{body}</plist>"#)
    }

    #[test]
    fn a_broadcast_picture_becomes_the_shared_screen_turned_upright() {
        // 8x4, from an iPad held sideways: it comes turned 90 degrees
        let jpeg = include_bytes!("testdata/8x4.jpg");
        let picture = plist(
            "<dict><key>image</key><dict><key>_0</key><dict><key>width</key><integer>8</integer>\
             <key>height</key><integer>4</integer></dict><key>_1</key><integer>90</integer></dict></dict>",
        );
        let sound = plist("<dict><key>audio</key><dict/></dict>");
        let mut bytes = message(&sound, b"pcm");
        bytes.extend(message(&picture, jpeg));
        let shared = Shared::default();
        read_frames(std::io::Cursor::new(bytes), &shared);
        let make = shared.later.lock().unwrap().take().expect("a picture");
        let p = make(1920).expect("decoded");
        assert_eq!((p.w, p.h), (4, 8), "stood up");
    }

    /// Turned while decoding, a picture is the one decoded and then turned
    /// pixel by pixel; made smaller, it keeps its shape.
    #[test]
    fn pictures_turn_and_shrink_while_decoding() {
        // 16x8: red, green over blue, white
        let jpeg = include_bytes!("testdata/quadrants.jpg");
        let (upright, w, h) = jpeg_to_bgra(jpeg, 0, 1920).unwrap();
        assert_eq!((w, h), (16, 8));
        // top left red (BGRA)
        assert!(upright[2] > 180 && upright[1] < 60, "{:?}", &upright[..4]);
        // the test picture isn't one color, so a wrong turn shows
        assert!(upright.chunks(4).any(|p| p[..3] != upright[..3]));
        for turn in [90, 180, 270] {
            let (want, ww, wh) = turn_bgra(upright.clone(), w, h, turn);
            let (got, gw, gh) = jpeg_to_bgra(jpeg, turn, 1920).unwrap();
            assert_eq!((gw, gh), (ww, wh), "{}", turn);
            let off = want
                .iter()
                .zip(&got)
                .map(|(a, b)| (*a as i32 - *b as i32).abs())
                .max()
                .unwrap();
            assert!(off <= 3, "turned {}: off by {}", turn, off);
        }
        // at most 4 wide after turning sideways: 4 x 8
        let (_, gw, gh) = jpeg_to_bgra(jpeg, 90, 4).unwrap();
        assert_eq!((gw, gh), (4, 8));
    }

    #[test]
    fn garbage_ends_the_reading() {
        let shared = Shared::default();
        let mut bytes = vec![];
        bytes.extend(u32::MAX.to_le_bytes());
        bytes.extend(0u32.to_le_bytes());
        read_frames(std::io::Cursor::new(bytes), &shared);
        assert!(shared.latest.lock().unwrap().is_none());
    }
}
