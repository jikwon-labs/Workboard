// Video timings (not run by `cargo test`):
//   cargo test --release -p wb-voice --test perf -- --ignored --nocapture --test-threads=1
// perf_call_wakes needs livekit-server (brew install livekit); without it,
// it says "skipped".

use livekit::webrtc::prelude::VideoBuffer;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use wb_voice::video::{self, Converter};
use wb_voice::{screen_key, Audio, Call, Event as VoiceEvent, Join, Share, Video, ME};
use workboard_server::testing::{livekit_bin, start_livekit};

const SECRET: &str = "test-secret-test-secret-test-secret-0123";

/// Run `f` `n` times and print how long one took.
fn time(name: &str, n: usize, mut f: impl FnMut()) {
    // once before, so first-touch costs aren't counted
    f();
    let t = Instant::now();
    for _ in 0..n {
        f();
    }
    let ms = t.elapsed().as_secs_f64() * 1000.0 / n as f64;
    eprintln!("PERF {}: {:.3} ms/frame ({} frames)", name, ms, n);
}

#[test]
#[ignore]
fn perf_video_conversions() {
    let n = 100;
    for (w, h) in [(1920u32, 1080u32), (1280, 720)] {
        let src = video::pattern_i420(w, h, [200, 60, 60], 100);
        // a received frame becomes a picture, as a call's watcher does;
        // the window keeps the last ones alive meanwhile
        let mut convert = Converter::new();
        let mut kept = vec![];
        time(&format!("received i420 {}x{} -> picture", w, h), n, || {
            let p = convert.picture(&src as &dyn VideoBuffer);
            assert_eq!((p.width, p.height), (w, h));
            kept.push(Arc::new(p));
            if kept.len() > 2 {
                kept.remove(0);
            }
        });
        time(&format!("i420_to_picture {}x{}", w, h), n, || {
            let p = video::i420_to_picture(&src);
            assert_eq!(p.width, w);
        });
    }
    // the camera's formats, made the sending size (1280)
    let max = 1280;
    for (w, h) in [(1280u32, 720u32), (1920, 1080)] {
        let yuyv = vec![128u8; (w * h * 2) as usize];
        time(&format!("yuyv {}x{} -> i420 {}", w, h, max), n, || {
            let b = video::yuyv_to_i420(&yuyv, w, h, max);
            assert!(b.width() <= max);
        });
        let rgb = vec![90u8; (w * h * 3) as usize];
        time(&format!("rgb {}x{} -> i420 {}", w, h, max), n, || {
            let b = video::rgb_to_i420(&rgb, w, h, max);
            assert!(b.width() <= max);
        });
        let nv12 = vec![100u8; (w * h * 3 / 2) as usize];
        time(&format!("nv12 {}x{} -> i420 {}", w, h, max), n, || {
            let b = video::nv12_to_i420(&nv12, w, h, max);
            assert!(b.width() <= max);
        });
    }
    // your own previews: the camera's (320) and the shared screen's (960)
    let mut cam = video::pattern_i420(1280, 720, [30, 60, 210], 10);
    time("camera preview 1280 -> 320", n, || {
        let p = video::small_picture(&mut cam, video::PREVIEW_WIDTH);
        assert_eq!(p.width, 320);
    });
    let mut scr = video::pattern_i420(1920, 1080, [30, 200, 60], 10);
    time("screen preview 1920 -> 960", n, || {
        let p = video::small_picture(&mut scr, wb_voice::screen::PREVIEW_WIDTH);
        assert_eq!(p.width, 960);
    });
}

fn token(lk_port: u16, identity: &str, name: &str) -> Join {
    let cfg = workboard_server::LiveKitCfg {
        url: format!("ws://127.0.0.1:{}", lk_port),
        key: "testkey".into(),
        secret: SECRET.into(),
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    Join {
        url: cfg.url.clone(),
        token: workboard_server::call_token(&cfg, "wb-perf", identity, name, now),
    }
}

/// Three people send their camera (one also a screen) and the one watching
/// has hers on too: how often the watching window is woken, and how many
/// new pictures it gets, each second.
#[test]
#[ignore]
fn perf_call_wakes() {
    let Some(bin) = livekit_bin() else {
        eprintln!("skipped: livekit-server isn't installed (brew install livekit)");
        return;
    };
    let lk = start_livekit(&bin, "testkey", SECRET).expect("start livekit-server");
    let senders: Vec<Call> = (0..3)
        .map(|i| {
            let id = format!("{}-perf", 11 + i);
            let call = Call::start(
                token(lk.port, &id, &format!("Sender {}", i)),
                Audio::Tone(300.0 + 100.0 * i as f32),
                Video::Pattern([60 + 60 * i as u8, 80, 160]),
                Arc::new(|| {}),
            );
            call.set_camera(true);
            if i == 0 {
                call.share_screen(Some(Share::Pattern([30, 200, 60])));
            }
            call
        })
        .collect();
    let wakes = Arc::new(AtomicU64::new(0));
    let w = wakes.clone();
    let me = Call::start(
        token(lk.port, "10-perf", "Watcher"),
        Audio::Tone(440.0),
        Video::Pattern([200, 60, 60]),
        Arc::new(move || {
            w.fetch_add(1, Ordering::Relaxed);
        }),
    );
    me.set_camera(true);
    // everything drawn large (the top layers come), yours too
    let mut views: HashMap<String, f32> = HashMap::new();
    for i in 0..3 {
        let id = format!("{}-perf", 11 + i);
        views.insert(id.clone(), 1400.0);
        views.insert(screen_key(&id), 1800.0);
    }
    views.insert(ME.to_string(), 300.0);
    me.set_view_sizes(views);
    // a window's frames: take in news about 60 times a second
    let mut have: HashMap<String, (u32, u32)> = HashMap::new();
    let frame = |have: &mut HashMap<String, (u32, u32)>, count: &mut u64| {
        for e in me.events() {
            if let VoiceEvent::Left(why) = e {
                panic!("left the call: {:?}", why);
            }
        }
        for (id, p) in me.new_pictures() {
            match p {
                Some(p) => {
                    *count += 1;
                    have.insert(id, (p.width, p.height));
                }
                None => {
                    have.remove(&id);
                }
            }
        }
        std::thread::sleep(Duration::from_millis(16));
    };
    // all pictures there, at full size
    let until = Instant::now() + Duration::from_secs(40);
    let want = |have: &HashMap<String, (u32, u32)>| {
        have.len() == 5
            && (0..3).all(|i| have.get(&format!("{}-perf", 11 + i)) == Some(&(1280, 720)))
            && have.get(&screen_key("11-perf")) == Some(&(1920, 1080))
    };
    let mut ignore = 0;
    while !want(&have) {
        assert!(
            Instant::now() < until,
            "pictures didn't all come: {:?}",
            have
        );
        frame(&mut have, &mut ignore);
    }
    // a few seconds more for the encoders to settle
    let settle = Instant::now() + Duration::from_secs(3);
    while Instant::now() < settle {
        frame(&mut have, &mut ignore);
    }
    let secs = 8.0;
    let w0 = wakes.load(Ordering::Relaxed);
    let t = Instant::now();
    let mut pictures = 0u64;
    while t.elapsed().as_secs_f64() < secs {
        frame(&mut have, &mut pictures);
    }
    let el = t.elapsed().as_secs_f64();
    let woke = wakes.load(Ordering::Relaxed) - w0;
    eprintln!(
        "PERF call wakes (3 cameras 1280 + 1 screen 1920 + own camera): {:.1} wakes/s",
        woke as f64 / el
    );
    eprintln!(
        "PERF call pictures taken by the window: {:.1} pictures/s",
        pictures as f64 / el
    );
    drop(me);
    drop(senders);
}
