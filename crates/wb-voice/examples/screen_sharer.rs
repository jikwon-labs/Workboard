// Someone in a huddle who shares a screen, without a Mac app: joins a
// LiveKit room and sends a screen-share video (the same layers as the Mac
// app's, quality::screen_options), and a camera too with --camera. For
// seeing another person's shared screen on the iPhone simulator, which has
// no second participant of its own (docs/ios-design.md, "화면 공유").
//
//   /opt/homebrew/bin/livekit-server --dev --port 17880 --bind 127.0.0.1
//   swift run --package-path ios/WorkboardKit wb-fake-server --port 19200 --livekit-url ws://127.0.0.1:17880
//   cargo run -p wb-voice --example screen_sharer -- --url ws://127.0.0.1:17880 --room wb-301 --identity 2-mac --name "Alex Kim"
//
// Options:
//   --url U --key K --secret S   the LiveKit server (livekit-server --dev: devkey / secret)
//   --room R                     the huddle room: wb-<channel> (CallAPI.room in the iPhone app)
//   --identity I --name N        who: "<member id>-<device>", the name the others see
//   --picture FILE --size WxH    the screen: raw RGB (3 bytes a pixel), W x H; otherwise a
//                                made-up desktop of --size (default 1920x1080)
//   --color R,G,B                the made-up desktop's color
//   --camera R,G,B               also send a camera (a solid color with a moving bar)
//   --secs N                     stop sharing after N seconds (the screen ends; the
//                                person stays 3 more seconds), else run until stopped

use livekit::prelude::*;
use livekit::webrtc::prelude::{I420Buffer, RtcVideoSource, VideoFrame, VideoRotation};
use livekit::webrtc::video_source::native::NativeVideoSource;
use livekit::webrtc::video_source::VideoResolution;
use std::time::{Duration, Instant};
use wb_voice::quality;
use wb_voice::video;

struct Args {
    url: String,
    key: String,
    secret: String,
    room: String,
    identity: String,
    name: String,
    picture: Option<String>,
    size: (u32, u32),
    color: [u8; 3],
    camera: Option<[u8; 3]>,
    secs: Option<u64>,
}

fn parse_rgb(s: &str) -> [u8; 3] {
    let v: Vec<u8> = s.split(',').filter_map(|p| p.trim().parse().ok()).collect();
    assert!(v.len() == 3, "a color is R,G,B: {}", s);
    [v[0], v[1], v[2]]
}

fn args() -> Args {
    let mut a = Args {
        url: "ws://127.0.0.1:17880".into(),
        key: "devkey".into(),
        secret: "secret".into(),
        room: "wb-301".into(),
        identity: "2-mac".into(),
        name: "Alex Kim".into(),
        picture: None,
        size: (1920, 1080),
        color: [0x2d, 0x5b, 0xd7],
        camera: None,
        secs: None,
    };
    let mut it = std::env::args().skip(1);
    while let Some(k) = it.next() {
        let mut v = || it.next().unwrap_or_else(|| panic!("{} needs a value", k));
        match k.as_str() {
            "--url" => a.url = v(),
            "--key" => a.key = v(),
            "--secret" => a.secret = v(),
            "--room" => a.room = v(),
            "--identity" => a.identity = v(),
            "--name" => a.name = v(),
            "--picture" => a.picture = Some(v()),
            "--size" => {
                let s = v();
                let (w, h) = s.split_once('x').expect("--size WxH");
                a.size = (w.parse().expect("width"), h.parse().expect("height"));
            }
            "--color" => a.color = parse_rgb(&v()),
            "--camera" => a.camera = Some(parse_rgb(&v())),
            "--secs" => a.secs = Some(v().parse().expect("seconds")),
            other => panic!("unknown option {}", other),
        }
    }
    a
}

/// A made-up desktop: a window with a sidebar, a title bar, rows of
/// "text" and a fine grid (to see that zooming in stays sharp), on `color`.
fn desktop(w: u32, h: u32, color: [u8; 3]) -> Vec<u8> {
    let (w, h) = (w as usize, h as usize);
    let mut rgb = vec![0u8; w * h * 3];
    let unit = (w.min(h) / 60).max(2);
    let (wx0, wy0, wx1, wy1) = (unit * 3, unit * 3, w - unit * 3, h - unit * 3);
    let side = wx0 + (wx1 - wx0) / 5;
    for y in 0..h {
        for x in 0..w {
            let inside = x >= wx0 && x < wx1 && y >= wy0 && y < wy1;
            let c: [u8; 3] = if !inside {
                color
            } else if y < wy0 + unit * 2 {
                [0xe4, 0xe4, 0xe8] // title bar
            } else if x < side {
                [0x2b, 0x2d, 0x35] // sidebar
            } else {
                let row = (y - wy0) / (unit * 2);
                let in_line = (y - wy0) % (unit * 2) < unit;
                let line_end = side + unit * 2 + ((row * 7919) % 11 + 5) * (wx1 - side) / 18;
                if row >= 2 && in_line && x > side + unit * 2 && x < line_end.min(wx1 - unit * 2) {
                    [0x44, 0x46, 0x50] // a line of text
                } else if (x - side) % unit == 0 || (y - wy0) % unit == 0 {
                    [0xee, 0xef, 0xf3] // the fine grid
                } else {
                    [0xff, 0xff, 0xff]
                }
            };
            rgb[(y * w + x) * 3..(y * w + x) * 3 + 3].copy_from_slice(&c);
        }
    }
    rgb
}

fn send(source: &NativeVideoSource, buf: I420Buffer, started: Instant) {
    let mut frame = VideoFrame::new(VideoRotation::VideoRotation0, buf);
    frame.timestamp_us = started.elapsed().as_micros() as i64;
    source.capture_frame(&frame);
}

#[tokio::main]
async fn main() {
    let a = args();
    let (w, h) = a.size;
    let rgb = match &a.picture {
        Some(path) => {
            let bytes = std::fs::read(path).expect("read the picture");
            assert_eq!(
                bytes.len(),
                (w * h * 3) as usize,
                "{} is not {}x{} RGB",
                path,
                w,
                h
            );
            bytes
        }
        None => desktop(w, h, a.color),
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let cfg = workboard_server::LiveKitCfg {
        url: a.url.clone(),
        key: a.key.clone(),
        secret: a.secret.clone(),
    };
    let token = workboard_server::call_token(&cfg, &a.room, &a.identity, &a.name, now);
    let (room, mut events) = Room::connect(&a.url, &token, RoomOptions::default())
        .await
        .expect("join the LiveKit room");
    println!("in {} as {} ({})", a.room, a.identity, a.name);
    tokio::spawn(async move {
        while let Some(e) = events.recv().await {
            if let RoomEvent::ParticipantConnected(p) = e {
                println!("{} joined", p.identity());
            }
        }
    });

    let (sw, sh) = video::send_size(w, h, quality::SCREEN_WIDTH);
    let screen = NativeVideoSource::new(
        VideoResolution {
            width: sw,
            height: sh,
        },
        true,
    );
    let track =
        LocalVideoTrack::create_video_track("screen", RtcVideoSource::Native(screen.clone()));
    let screen_pub = room
        .local_participant()
        .publish_track(LocalTrack::Video(track), quality::screen_options())
        .await
        .expect("share the screen");
    println!("sharing a {}x{} screen", sw, sh);

    let camera = match a.camera {
        Some(_) => {
            let source = NativeVideoSource::new(
                VideoResolution {
                    width: 640,
                    height: 360,
                },
                false,
            );
            let track = LocalVideoTrack::create_video_track(
                "camera",
                RtcVideoSource::Native(source.clone()),
            );
            room.local_participant()
                .publish_track(LocalTrack::Video(track), quality::camera_options())
                .await
                .expect("send the camera");
            Some(source)
        }
        None => None,
    };

    let started = Instant::now();
    let gap = Duration::from_millis(1000 / quality::SCREEN_FPS as u64);
    let mut n = 0u32;
    loop {
        if a.secs.is_some_and(|s| started.elapsed().as_secs() >= s) {
            break;
        }
        // the picture, with a thin bar moving along its top so frames differ
        let mut frame = rgb.clone();
        let bar = (n as usize * w as usize / 80) % w as usize;
        for y in 0..(h as usize / 120).max(2) {
            for x in bar..(bar + (w as usize / 40).max(2)).min(w as usize) {
                frame[(y * w as usize + x) * 3..(y * w as usize + x) * 3 + 3]
                    .copy_from_slice(&[0xff, 0x9f, 0x0a]);
            }
        }
        send(&screen, video::rgb_to_i420(&frame, w, h, sw), started);
        if let (Some(src), Some(rgb)) = (&camera, a.camera) {
            send(
                src,
                video::pattern_i420(640, 360, rgb, (n * 640 / 40) % 640),
                started,
            );
        }
        n += 1;
        tokio::time::sleep(gap).await;
    }
    let _ = room
        .local_participant()
        .unpublish_track(&screen_pub.sid())
        .await;
    println!("stopped sharing");
    tokio::time::sleep(Duration::from_secs(3)).await;
    let _ = room.close().await;
}
