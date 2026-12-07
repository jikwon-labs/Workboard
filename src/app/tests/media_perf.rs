// Ignored benchmarks for pictures, the file cache and the other workspace
// files on this computer. Each prints PERF lines. Run:
//
//   cargo test -p workboard media_perf -- --ignored --nocapture --test-threads=1
//
// The pictures, the big video and the TIFF are made once and kept in
// <temp>/wb-perf-media (delete it to make them again).

use super::*;
use crate::app::files::{Files, Remote, THUMB};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Where the made pictures and files are kept between runs.
fn assets() -> PathBuf {
    let d = std::env::temp_dir().join("wb-perf-media");
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A PNG `w` x `h`, its colours set by `seed` (so each one has its own
/// hash), made once.
fn picture(name: &str, w: u32, h: u32, seed: u32) -> PathBuf {
    let p = assets().join(name);
    if p.is_file() {
        return p;
    }
    let img = image::RgbaImage::from_fn(w, h, |x, y| {
        image::Rgba([
            (x * 255 / w) as u8,
            (y * 255 / h) as u8,
            (seed * 37 % 256) as u8,
            255,
        ])
    });
    let tmp = p.with_extension("tmp");
    let file = std::io::BufWriter::new(std::fs::File::create(&tmp).unwrap());
    let enc = image::codecs::png::PngEncoder::new_with_quality(
        file,
        image::codecs::png::CompressionType::Fast,
        image::codecs::png::FilterType::NoFilter,
    );
    image::ImageEncoder::write_image(enc, img.as_raw(), w, h, image::ExtendedColorType::Rgba8)
        .unwrap();
    std::fs::rename(&tmp, &p).unwrap();
    p
}

/// Put `src` into the cache folder `dir` under its hash, as an attachment.
fn cached(dir: &Path, src: &Path, name: &str, kind: MediaKind) -> Attachment {
    let (sha, bytes) = wb_net::sha256_file(src).unwrap();
    std::fs::create_dir_all(dir).unwrap();
    std::fs::copy(src, dir.join(&sha)).unwrap();
    Attachment {
        file: sha,
        name: name.into(),
        kind,
        bytes,
        w: 0,
        h: 0,
        secs: 0.0,
        thumb: None,
    }
}

/// An attachment about 80 MB: a video made with ffmpeg when it's there,
/// else a plain file of that size.
fn big_attachment() -> PathBuf {
    let video = assets().join("big.mp4");
    if video.is_file() {
        return video;
    }
    let made = std::process::Command::new("ffmpeg")
        .args([
            "-y",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=1920x1080:rate=30",
            "-vf",
            "noise=alls=60:allf=t",
            "-t",
            "20",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-b:v",
            "32M",
            "-maxrate",
            "32M",
            "-bufsize",
            "64M",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(&video)
        .status()
        .is_ok_and(|s| s.success());
    if made && video.is_file() {
        return video;
    }
    let _ = std::fs::remove_file(&video);
    let plain = assets().join("big.bin");
    if !plain.is_file() {
        let mut bytes = vec![0u8; 80 << 20];
        let mut x = 0x2545_f491_u32;
        for b in bytes.iter_mut() {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            *b = x as u8;
        }
        std::fs::write(&plain, bytes).unwrap();
    }
    plain
}

/// Ticks `f` (asking for `want` each time, as the screen does) until every
/// one of them is decoded or found broken; how long that took.
fn decode_all(f: &mut Files, remote: &Remote, want: &[Attachment]) -> Duration {
    let start = Instant::now();
    loop {
        for a in want {
            f.want(a, THUMB);
        }
        f.tick(None, remote);
        if want
            .iter()
            .all(|a| f.decoded(&a.file, THUMB) || f.broken(&a.file, THUMB))
        {
            return start.elapsed();
        }
        assert!(start.elapsed() < Duration::from_secs(120), "never decoded");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
#[ignore]
fn perf_thumbnails_while_a_big_file_is_prepared() {
    let pics: Vec<PathBuf> = (0..50)
        .map(|i| picture(&format!("thumb-{i:02}.png"), 1600, 1200, i))
        .collect();
    let big = big_attachment();
    let remote = Remote::None;

    // the thumbnails alone
    let dir = temp_home("perf-thumbs-alone");
    let atts: Vec<Attachment> = pics
        .iter()
        .enumerate()
        .map(|(i, p)| cached(&dir, p, &format!("p{i}.png"), MediaKind::Image))
        .collect();
    let mut f = Files::new(dir.clone());
    let alone = decode_all(&mut f, &remote, &atts);
    eprintln!(
        "PERF thumbs_alone: 50 thumbnails decoded in {:.0} ms",
        alone.as_secs_f64() * 1000.0
    );
    drop(f);
    let _ = std::fs::remove_dir_all(&dir);

    // while a big file is checked and copied for the message box
    let dir = temp_home("perf-thumbs-busy");
    let atts: Vec<Attachment> = pics
        .iter()
        .enumerate()
        .map(|(i, p)| cached(&dir, p, &format!("p{i}.png"), MediaKind::Image))
        .collect();
    let mut f = Files::new(dir.clone());
    let start = Instant::now();
    let pending = f.add(Some(big.clone()), None, &remote);
    // the box has it before the thumbnails are asked for (one frame later)
    f.tick(None, &remote);
    let thumbs = decode_all(&mut f, &remote, &atts);
    let mut ready = None;
    while ready.is_none() && start.elapsed() < Duration::from_secs(120) {
        f.tick(None, &remote);
        if let Some((_, r)) = f
            .take_prepared()
            .into_iter()
            .find(|(l, _)| *l == pending.local)
        {
            ready = Some((start.elapsed(), r.is_ok()));
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let (ready, ok) = ready.expect("the big file got ready");
    eprintln!(
        "PERF thumbs_while_preparing: 50 thumbnails decoded in {:.0} ms while {} ({} MB, prepared ok={}) took {:.0} ms",
        thumbs.as_secs_f64() * 1000.0,
        big.file_name().unwrap().to_string_lossy(),
        std::fs::metadata(&big).unwrap().len() >> 20,
        ok,
        ready.as_secs_f64() * 1000.0
    );
    drop(f);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Bytes of the chat pictures egui holds now.
fn picture_bytes(ctx: &egui::Context) -> (usize, usize) {
    let mgr = ctx.tex_manager();
    let mgr = mgr.read();
    mgr.allocated()
        .filter(|(_, m)| m.name.starts_with("media-"))
        .fold((0, 0), |(n, b), (_, m)| (n + 1, b + m.bytes_used()))
}

#[test]
#[ignore]
fn perf_texture_cache_with_300_pictures() {
    let dir = temp_home("perf-textures");
    let mut atts: Vec<Attachment> = (0..300)
        .map(|i| {
            let p = picture(&format!("chat-{i:03}.png"), 720, 540, 1000 + i);
            cached(&dir, &p, &format!("c{i}.png"), MediaKind::Image)
        })
        .collect();
    // a few that can't be shown, among them
    for i in 0..30 {
        let p = assets().join(format!("broken-{i:02}.png"));
        if !p.is_file() {
            std::fs::write(&p, format!("not a picture {i}").repeat(100)).unwrap();
        }
        atts.insert(
            i * 10,
            cached(&dir, &p, &format!("b{i}.png"), MediaKind::Image),
        );
    }
    let ctx = egui::Context::default();
    let remote = Remote::None;
    let mut f = Files::new(dir.clone());
    let mut ticks = vec![];
    let mut frame = |f: &mut Files, shown: &[Attachment], ticks: &mut Vec<Duration>| {
        for a in shown {
            f.want(a, THUMB);
            let _ = f.texture(&a.file, THUMB);
        }
        let t = Instant::now();
        f.tick(Some(&ctx), &remote);
        ticks.push(t.elapsed());
        std::thread::sleep(Duration::from_millis(16));
    };
    // scroll through them all, 12 on screen, over about 15 seconds
    let on_screen = 12;
    let steps = atts.len() - on_screen;
    let per_step = (15_000 / 16) / steps;
    for s in 0..=steps {
        for _ in 0..per_step.max(1) {
            frame(&mut f, &atts[s..s + on_screen], &mut ticks);
        }
    }
    // then stay at the end until the first ones haven't been seen for a while
    let end = Instant::now() + Duration::from_secs(12);
    while Instant::now() < end {
        frame(&mut f, &atts[steps..], &mut ticks);
    }
    let (n, bytes) = picture_bytes(&ctx);
    let avg = ticks.iter().sum::<Duration>() / ticks.len() as u32;
    let max = ticks.iter().max().copied().unwrap_or_default();
    eprintln!(
        "PERF texture_cache: {} pictures kept, {:.0} MB, {} entries; tick avg {:.0} us, max {:.0} us over {} ticks",
        n,
        bytes as f64 / (1 << 20) as f64,
        f.loaded(),
        avg.as_secs_f64() * 1e6,
        max.as_secs_f64() * 1e6,
        ticks.len()
    );
    drop(f);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A workspace file about `mb` MB, its sharing settings at the end (where
/// a workspace file has `extra`).
fn big_workspace_json(i: usize, mb: usize) -> String {
    let mut s = String::with_capacity((mb << 20) + 4096);
    s.push_str(&format!(
        "{{\"workspace\":\"Perf {i}\",\"channels\":[{{\"id\":1,\"name\":\"general\",\"messages\":["
    ));
    let mut n = 0u64;
    while s.len() < mb << 20 {
        if n > 0 {
            s.push(',');
        }
        s.push_str(&format!(
            "{{\"id\":{},\"author\":{},\"text\":\"message number {} about the plan for this week and the next\",\"ts\":{},\"reactions\":[{{\"emoji\":\"+1\",\"who\":[1,2]}}],\"attachments\":[]}}",
            1000 + n,
            n % 7,
            n,
            1_700_000_000 + n
        ));
        n += 1;
    }
    s.push_str(&format!(
        "]}}],\"extra\":{{\"shared\":{{\"folder\":\"\",\"device\":\"dev-{i}\",\"tag\":{i},\"server\":\"10.9.9.{i}:8787\"}}}}}}"
    ));
    s
}

/// Mark every file changed (so nothing read before counts as read).
fn touch_all(paths: &[PathBuf], n: u64) {
    let at = std::time::SystemTime::now() + Duration::from_secs(n);
    for p in paths {
        let f = std::fs::OpenOptions::new().write(true).open(p).unwrap();
        f.set_modified(at).unwrap();
    }
}

#[test]
#[ignore]
fn perf_reading_where_other_workspaces_are_shared() {
    let _home = HOME_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let home = temp_home("perf-ws-shared");
    std::fs::create_dir_all(&home).unwrap();
    point_home(&home);
    let mut a = app();
    let mut list = vec![WsEntry {
        name: a.data.workspace.clone(),
        file: a.ws_file.clone(),
    }];
    let mut paths = vec![];
    std::fs::create_dir_all(Data::dir()).unwrap();
    let made = Instant::now();
    for i in 0..10 {
        let file = format!("workspace-perf-{i}.json");
        let path = Data::dir().join(&file);
        std::fs::write(&path, big_workspace_json(i, 20)).unwrap();
        paths.push(path);
        list.push(WsEntry {
            name: format!("Perf {i}"),
            file,
        });
    }
    Data::save_workspaces(&list);
    eprintln!(
        "PERF ws_files: 10 files of {} MB made in {:.1} s",
        std::fs::metadata(&paths[0]).unwrap().len() >> 20,
        made.elapsed().as_secs_f64()
    );

    // the workspace menu: where each one lives
    touch_all(&paths, 1);
    let t = Instant::now();
    for w in &list[1..] {
        assert_eq!(a.workspace_place(&w.file), "Team server");
    }
    eprintln!(
        "PERF ws_menu_places: {:.0} ms for 10 files",
        t.elapsed().as_secs_f64() * 1000.0
    );

    // joining a team: is it on this computer already
    touch_all(&paths, 2);
    let t = Instant::now();
    assert_eq!(
        crate::app::together::local_workspace_on("10.1.1.1:8787", ""),
        None
    );
    eprintln!(
        "PERF ws_local_on: {:.0} ms for 10 files",
        t.elapsed().as_secs_f64() * 1000.0
    );

    // the first frame's watch on the other team workspaces
    touch_all(&paths, 3);
    let t = Instant::now();
    a.watch_tick(None);
    eprintln!(
        "PERF ws_watch_first_tick: {:.0} ms for 10 files (on the screen's thread)",
        t.elapsed().as_secs_f64() * 1000.0
    );
    std::thread::sleep(Duration::from_millis(500));
    drop(a);
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
#[ignore]
#[cfg(target_os = "macos")]
fn perf_pasting_a_tiff_picture() {
    // a Retina screenshot's size, as some apps copy it: TIFF only
    let tiff = assets().join("paste.tiff");
    if !tiff.is_file() {
        let png = picture("paste-src.png", 2880, 1800, 7);
        let ok = std::process::Command::new("sips")
            .args(["-s", "format", "tiff"])
            .arg(&png)
            .arg("--out")
            .arg(&tiff)
            .output()
            .is_ok_and(|o| o.status.success());
        assert!(ok, "sips made the TIFF");
    }
    let bytes = std::fs::read(&tiff).unwrap();
    let mut times = vec![];
    for _ in 0..3 {
        let mut a = app();
        let t = Instant::now();
        // what the paste does on the screen's thread
        let picture = crate::media::clipboard_tiff(bytes.clone());
        assert!(picture.is_some());
        a.add_media(false, None, picture);
        let ui = t.elapsed();
        let end = Instant::now() + Duration::from_secs(60);
        loop {
            a.files_tick(None);
            let p = &a.chat.channel.files[0];
            if let Some(e) = &p.error {
                panic!("paste refused: {e}");
            }
            if p.att.is_some() {
                break;
            }
            assert!(Instant::now() < end, "the paste never got ready");
            std::thread::sleep(Duration::from_millis(2));
        }
        times.push((ui, t.elapsed()));
    }
    for (ui, all) in times {
        eprintln!(
            "PERF tiff_paste: {:.1} ms on the screen's thread, ready in the box after {:.0} ms ({} MB TIFF)",
            ui.as_secs_f64() * 1000.0,
            all.as_secs_f64() * 1000.0,
            bytes.len() >> 20
        );
    }
}

/// How often the window draws while the Take a photo window shows the
/// camera's picture (a test pattern here, 15 pictures a second), run the
/// way eframe runs it: a frame whenever one was asked for and is due.
#[test]
#[ignore]
fn perf_camera_preview_frames() {
    use std::sync::{Arc, Mutex};
    let mut a = app();
    // no notices on the wall clock (see Ui1::build)
    a.notify_rt.last_clock = i64::MAX;
    let ctx = egui::Context::default();
    let due: Arc<Mutex<Option<Instant>>> = Default::default();
    {
        let due = due.clone();
        ctx.set_request_repaint_callback(move |info| {
            let at = Instant::now() + info.delay;
            let mut d = due.lock().unwrap();
            *d = Some(d.map_or(at, |x| x.min(at)));
        });
    }
    let start = Instant::now();
    // frames and new pictures drawn over `secs`
    let mut run = |a: &mut App, secs: f64| -> (u32, u32) {
        let end = Instant::now() + Duration::from_secs_f64(secs);
        let (mut frames, mut pictures) = (0, 0);
        *due.lock().unwrap() = Some(Instant::now());
        while Instant::now() < end {
            let now = Instant::now();
            let go = {
                let mut d = due.lock().unwrap();
                match *d {
                    Some(at) if at <= now => {
                        *d = None;
                        true
                    }
                    _ => false,
                }
            };
            if !go {
                std::thread::sleep(Duration::from_millis(1));
                continue;
            }
            let shown = a.photo.shown.as_ref().map(|p| Arc::as_ptr(p) as usize);
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(1440.0, 900.0),
                )),
                time: Some(start.elapsed().as_secs_f64()),
                ..Default::default()
            };
            let out = ctx.run(input, |ctx| a.ui_frame(ctx));
            frames += 1;
            if a.photo.shown.as_ref().map(|p| Arc::as_ptr(p) as usize) != shown {
                pictures += 1;
            }
            if let Some(v) = out.viewport_output.get(&egui::ViewportId::ROOT) {
                if v.repaint_delay < Duration::MAX {
                    let at = Instant::now() + v.repaint_delay;
                    let mut d = due.lock().unwrap();
                    *d = Some(d.map_or(at, |x| x.min(at)));
                }
            }
        }
        (frames, pictures)
    };
    let secs = 3.0;
    let (idle, _) = run(&mut a, secs);
    a.open_camera(false);
    let (frames, pictures) = run(&mut a, secs);
    a.stop_camera();
    eprintln!(
        "PERF camera_preview: {:.1} frames a second for {:.1} new pictures a second (idle window: {:.1} frames a second)",
        frames as f64 / secs,
        pictures as f64 / secs,
        idle as f64 / secs
    );
}

/// How long a video frame from the in-app player (1280x720) takes to
/// become the player's texture on the screen's thread.
#[test]
#[ignore]
fn perf_video_frame_to_texture() {
    let ctx = egui::Context::default();
    let (w, h) = (1280u32, 720u32);
    let frame = |n: u8| crate::media::Rgba {
        w,
        h,
        px: vec![n; (w * h * 4) as usize],
    };
    let mut tex = ctx.load_texture(
        "perf-player",
        frame(0).into_color_image(),
        egui::TextureOptions::LINEAR,
    );
    let mut times = vec![];
    for i in 0..120 {
        let f = frame(i as u8);
        let t = Instant::now();
        tex.set(f.into_color_image(), egui::TextureOptions::LINEAR);
        times.push(t.elapsed());
    }
    times.sort();
    let ms = |d: Duration| d.as_secs_f64() * 1000.0;
    eprintln!(
        "PERF video_frame_to_texture: p50 {:.3} ms, max {:.3} ms ({}x{})",
        ms(times[times.len() / 2]),
        ms(times[times.len() - 1]),
        w,
        h
    );
}
