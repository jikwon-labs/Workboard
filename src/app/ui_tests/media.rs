// Click-through tests for pictures and attachments in chat and on tasks.

use super::*;
use crate::app::tests::test_picture;

#[test]
fn a_picture_can_be_sent_while_the_server_is_down_and_goes_up_later() {
    let mut h = Ui1::new();
    h.app.data.extra.shared = Some(crate::sync::SharedCfg {
        folder: String::new(),
        device: "dev-ui-offline-pic".into(),
        tag: 1,
        server: Some("127.0.0.1:9".into()),
    });
    crate::app::together::save_token("127.0.0.1:9", "dev-ui-offline-pic", "tok");
    h.click("general");
    let cid = h.app.chat.open.unwrap();
    h.dropped = vec![egui::DroppedFile {
        path: Some(test_picture("offline.png", 60, 40)),
        ..Default::default()
    }];
    h.frame(vec![]);
    // nothing listens on port 9: the upload fails, but the message may go
    h.until("the upload to fail", |h| {
        matches!(
            h.app
                .chat
                .channel
                .files
                .first()
                .and_then(|p| p.transfer(&h.app.files)),
            Some(crate::app::files::Transfer::Failed(_))
        )
    });
    let Some(crate::app::files::Transfer::Failed(why)) =
        h.app.chat.channel.files[0].transfer(&h.app.files)
    else {
        panic!("the upload failed");
    };
    // said without the system's English words
    crate::i18n::set_lang(crate::i18n::Lang::Ko);
    let shown = App::error_text(&why);
    crate::i18n::set_lang(crate::i18n::Lang::En);
    assert!(
        !shown.contains("os error") && !shown.contains("refused"),
        "{}",
        shown
    );
    let (ok, files) = h.app.pending_ready(false);
    assert!(ok && files.len() == 1, "the message can go");
    h.send_message("from the train");
    let m = h
        .app
        .data
        .channels
        .iter()
        .find(|c| c.id == cid)
        .unwrap()
        .messages
        .last()
        .unwrap()
        .clone();
    crate::app::together::forget_token("127.0.0.1:9", "dev-ui-offline-pic");
    assert_eq!(m.text, "from the train");
    assert_eq!(m.attachments.len(), 1);
    assert!(
        h.app.files.is_waiting(&m.attachments[0].file),
        "the picture waits to go up, also after a restart"
    );
}

#[test]
fn drop_a_picture_send_it_and_open_it_large() {
    let mut h = Ui1::new();
    h.click("general");
    let cid = h.app.chat.open.unwrap();
    let n = h
        .app
        .data
        .channels
        .iter()
        .find(|c| c.id == cid)
        .unwrap()
        .messages
        .len();
    // dragging over the window says where to drop
    let pic = test_picture("beach.png", 600, 400);
    h.frame(vec![]);
    // dropped from Finder: it waits in the message box until it's ready
    h.dropped = vec![egui::DroppedFile {
        path: Some(pic.clone()),
        ..Default::default()
    }];
    h.frame(vec![]);
    h.until("the picture ready in the message box", |h| {
        h.app.pending_ready(false).0 && !h.app.pending_ready(false).1.is_empty()
    });
    h.settle();
    assert!(h.has("Attachment beach.png"), "a tile in the message box");
    // a picture alone can be sent: Enter in the empty box
    h.click("Message composer");
    h.key(egui::Key::Enter);
    let ch = h.app.data.channels.iter().find(|c| c.id == cid).unwrap();
    assert_eq!(ch.messages.len(), n + 1, "sent");
    let m = ch.messages.last().unwrap().clone();
    assert_eq!(m.text, "");
    assert_eq!(m.attachments.len(), 1);
    assert_eq!(
        (
            m.attachments[0].w,
            m.attachments[0].h,
            m.attachments[0].kind
        ),
        (600, 400, MediaKind::Image)
    );
    assert!(
        h.app.chat.channel.files.is_empty(),
        "the box is empty again"
    );
    assert!(!h.has("Attachment beach.png"));
    // it shows in the conversation; clicking opens it large, Esc closes
    h.until("the picture decoded for the screen", |h| {
        h.app
            .files
            .texture(&m.attachments[0].file, crate::app::files::THUMB)
            .is_some()
    });
    assert!(
        h.app
            .files
            .texture(&m.attachments[0].file, crate::app::files::THUMB)
            .is_some(),
        "the picture was decoded for the screen"
    );
    h.click("Picture beach.png");
    assert!(h.app.viewer.is_some());
    let reveal = if cfg!(windows) {
        "Show in File Explorer"
    } else {
        "Show in Finder"
    };
    assert!(h.has("Large beach.png") && h.has(reveal) && h.has("Save to Downloads"));
    h.key(egui::Key::Escape);
    assert!(h.app.viewer.is_none());
    // a file that isn't a picture or video goes too, shown by its name
    let md = pic.with_file_name("ui-notes.md");
    std::fs::write(&md, "# Plan\n- ship it\n").unwrap();
    h.dropped = vec![egui::DroppedFile {
        path: Some(md),
        ..Default::default()
    }];
    h.frame(vec![]);
    h.until("the file ready in the message box", |h| {
        h.app.pending_ready(false).0 && !h.app.pending_ready(false).1.is_empty()
    });
    assert_eq!(h.app.chat.channel.files[0].error, None);
    h.settle();
    assert!(h.has("Attachment ui-notes.md"), "a tile in the message box");
    h.send_message("the plan");
    let m = h
        .app
        .data
        .channels
        .iter()
        .find(|c| c.id == cid)
        .unwrap()
        .messages
        .last()
        .unwrap()
        .clone();
    assert_eq!(m.text, "the plan");
    assert_eq!(
        (m.attachments[0].kind, m.attachments[0].bytes),
        (MediaKind::File, 17)
    );
    h.settle();
    // clicking it opens it in the file preview, not the picture viewer;
    // its Download button saves it (file_preview.rs has the rest)
    let saved = std::env::temp_dir()
        .join("workboard-test-downloads")
        .join("ui-notes.md");
    let _ = std::fs::remove_file(&saved);
    h.click("File ui-notes.md");
    h.app.apply_actions();
    h.settle();
    assert!(h.app.viewer.is_none(), "not opened large");
    assert!(h.app.file_view.is_some(), "opened in the app");
    h.click("Download");
    h.settle();
    assert_eq!(
        std::fs::read_to_string(&saved).unwrap(),
        "# Plan\n- ship it\n"
    );
    assert!(h.has("Show ui-notes.md in Finder"), "the downloads card");
    let _ = std::fs::remove_file(&saved);
}

#[test]
fn a_picture_opened_large_zooms_in_and_moves() {
    let mut h = Ui1::new();
    h.click("general");
    let cid = h.app.chat.open.unwrap();
    let pic = test_picture("zoom.png", 600, 400);
    h.dropped = vec![egui::DroppedFile {
        path: Some(pic),
        ..Default::default()
    }];
    h.frame(vec![]);
    h.until("the picture ready in the message box", |h| {
        h.app.pending_ready(false).0 && !h.app.pending_ready(false).1.is_empty()
    });
    h.settle();
    h.click("Message composer");
    h.key(egui::Key::Enter);
    let m = h
        .app
        .data
        .channels
        .iter()
        .find(|c| c.id == cid)
        .unwrap()
        .messages
        .last()
        .unwrap()
        .clone();
    h.until("the picture decoded for the screen", |h| {
        h.app
            .files
            .texture(&m.attachments[0].file, crate::app::files::THUMB)
            .is_some()
    });
    h.click("Picture zoom.png");
    let zoom = |h: &Ui1| h.app.viewer.as_ref().unwrap().zoom;
    let pan = |h: &Ui1| h.app.viewer.as_ref().unwrap().pan;
    assert_eq!(zoom(&h), 1.0, "opens fitted to the window");
    // a click on the picture zooms in where it was clicked, another fits it again
    let big = h.rect("Large zoom.png");
    let at = big.center() + vec2(200.0, 100.0);
    h.click_at(at);
    assert_eq!(
        zoom(&h),
        2.0,
        "twice the fitted size: the real size is smaller"
    );
    assert!(
        h.app.viewer.is_some(),
        "a click on the picture doesn't close it"
    );
    assert!(
        pan(&h).x < 0.0 && pan(&h).y < 0.0,
        "the clicked point stays under the pointer"
    );
    // dragging moves it
    let before = pan(&h);
    h.drag_by(pos2(700.0, 450.0), pos2(800.0, 450.0));
    assert!(pan(&h).x > before.x, "dragged to the right");
    assert_eq!(zoom(&h), 2.0, "a drag isn't a click");
    h.click_at(pos2(700.0, 450.0));
    assert_eq!((zoom(&h), pan(&h)), (1.0, egui::Vec2::ZERO), "fitted again");
    // the buttons above it
    h.click("Zoom in");
    assert_eq!(zoom(&h), 1.5);
    h.click("Zoom in");
    h.click("Zoom out");
    assert_eq!(zoom(&h), 1.5);
    h.click("Fit to window");
    assert_eq!(zoom(&h), 1.0);
    h.click("Zoom out");
    assert_eq!(zoom(&h), 1.0, "never smaller than fitted");
    // pinching (or Cmd+scroll) zooms by steps; the keys too
    h.hover(pos2(720.0, 450.0));
    h.frame(vec![egui::Event::Zoom(1.25)]);
    h.settle();
    assert_eq!(zoom(&h), 1.25);
    h.key(egui::Key::Equals);
    assert!((zoom(&h) - 1.875).abs() < 1e-4);
    h.key(egui::Key::Num0);
    assert_eq!(zoom(&h), 1.0);
    // a click beside a fitted picture still closes it
    h.click_at(pos2(30.0, 450.0));
    assert!(h.app.viewer.is_none());
}

/// Opened large, a sideways scroll (two fingers on a trackpad) goes to the
/// message's next picture or back, once per swipe; a zoomed picture moves
/// under it instead. Save to Downloads is there for every picture.
#[test]
fn a_sideways_scroll_goes_through_the_pictures_opened_large() {
    let mut h = Ui1::new();
    h.click("general");
    let cid = h.app.chat.open.unwrap();
    h.dropped = ["swipe-a.png", "swipe-b.png", "swipe-c.png"]
        .into_iter()
        .map(|n| egui::DroppedFile {
            path: Some(test_picture(n, 600, 400)),
            ..Default::default()
        })
        .collect();
    h.frame(vec![]);
    h.until("the pictures ready in the message box", |h| {
        let (ready, files) = h.app.pending_ready(false);
        ready && files.len() == 3
    });
    h.settle();
    h.click("Message composer");
    h.key(egui::Key::Enter);
    let m = h
        .app
        .data
        .channels
        .iter()
        .find(|c| c.id == cid)
        .unwrap()
        .messages
        .last()
        .unwrap()
        .clone();
    assert_eq!(m.attachments.len(), 3);
    h.until("the pictures decoded for the screen", |h| {
        m.attachments.iter().all(|a| {
            h.app
                .files
                .texture(&a.file, crate::app::files::THUMB)
                .is_some()
        })
    });
    h.click("Picture swipe-a.png");
    let index = |h: &Ui1| h.app.viewer.as_ref().unwrap().index;
    assert_eq!(index(&h), 0);
    assert!(h.has("Save to Downloads"));
    // a swipe to the left: a few scrolls, as a trackpad sends them
    let swipe = |h: &mut Ui1, dx: f32| {
        h.hover(pos2(720.0, 450.0));
        for _ in 0..6 {
            h.frame(vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(dx, 0.0),
                modifiers: Default::default(),
            }]);
        }
        h.settle();
        // the fingers lift; the next swipe is a new one
        for _ in 0..8 {
            h.frame(vec![]);
        }
    };
    swipe(&mut h, -40.0);
    assert_eq!(index(&h), 1, "the next picture, and only one on");
    assert!(h.has("Large swipe-b.png"));
    swipe(&mut h, -40.0);
    assert_eq!(index(&h), 2);
    swipe(&mut h, 40.0);
    assert_eq!(index(&h), 1, "back to the one before");
    // up and down doesn't change the picture
    h.frame(vec![egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, -200.0),
        modifiers: Default::default(),
    }]);
    h.settle();
    assert_eq!(index(&h), 1);
    // zoomed in, the same swipe moves the picture and stays on it
    h.click("Zoom in");
    h.click("Zoom in");
    let pan = h.app.viewer.as_ref().unwrap().pan;
    swipe(&mut h, -40.0);
    let v = h.app.viewer.as_ref().unwrap();
    assert_eq!(v.index, 1, "still the same picture");
    assert!(v.pan.x < pan.x, "moved to the left");
    // saving it puts a copy in Downloads
    let saved = std::env::temp_dir()
        .join("workboard-test-downloads")
        .join("swipe-b.png");
    let _ = std::fs::remove_file(&saved);
    h.click("Save to Downloads");
    h.settle();
    assert!(saved.exists(), "saved to Downloads");
    let _ = std::fs::remove_file(&saved);
}

/// On an iPad a finger does the same: a sideways swipe over a picture
/// opened large goes to the next one (once, however long it keeps going
/// after the finger lifts), and over a zoomed one moves it instead.
#[test]
fn a_finger_swipes_through_the_pictures_opened_large_on_an_ipad() {
    use super::sign_in::finger;
    use egui::TouchPhase::*;
    let mut h = Ui1::new();
    h.app.touch.enabled = true;
    h.click("general");
    let cid = h.app.chat.open.unwrap();
    h.dropped = ["finger-a.png", "finger-b.png", "finger-c.png"]
        .into_iter()
        .map(|n| egui::DroppedFile {
            path: Some(test_picture(n, 600, 400)),
            ..Default::default()
        })
        .collect();
    h.frame(vec![]);
    h.until("the pictures ready in the message box", |h| {
        let (ready, files) = h.app.pending_ready(false);
        ready && files.len() == 3
    });
    h.settle();
    h.click("Message composer");
    h.key(egui::Key::Enter);
    let m = h
        .app
        .data
        .channels
        .iter()
        .find(|c| c.id == cid)
        .unwrap()
        .messages
        .last()
        .unwrap()
        .clone();
    h.until("the pictures decoded for the screen", |h| {
        m.attachments.iter().all(|a| {
            h.app
                .files
                .texture(&a.file, crate::app::files::THUMB)
                .is_some()
        })
    });
    let tile = h.rect("Picture finger-a.png").center();
    h.frame(finger(Start, tile));
    h.frame(finger(End, tile));
    h.settle();
    assert_eq!(
        h.app.viewer.as_ref().map(|v| v.index),
        Some(0),
        "a tap opens it"
    );
    let index = |h: &Ui1| h.app.viewer.as_ref().unwrap().index;
    // a quick swipe to the left, and the list's fling after it
    let swipe = |h: &mut Ui1, dx: f32| {
        let start = pos2(720.0, 450.0);
        h.frame(finger(Start, start));
        for i in 1..=8 {
            h.frame(finger(Move, start + vec2(dx * i as f32, 0.0)));
        }
        h.frame(finger(End, start + vec2(dx * 8.0, 0.0)));
        for _ in 0..90 {
            h.frame(vec![]);
        }
    };
    swipe(&mut h, -30.0);
    assert_eq!(index(&h), 1, "the next picture, and only one on");
    swipe(&mut h, 30.0);
    assert_eq!(index(&h), 0, "back");
    // zoomed in, a finger moves the picture
    h.click("Zoom in");
    h.click("Zoom in");
    let pan = h.app.viewer.as_ref().unwrap().pan;
    swipe(&mut h, -15.0);
    let v = h.app.viewer.as_ref().unwrap();
    assert_eq!(v.index, 0, "still the same picture");
    assert!(v.pan.x < pan.x, "moved to the left");
}

/// The large picture's name runs along the top after the macOS window
/// buttons (they stay over the viewer at the window's top left), level
/// with them, and a long one is cut short before the buttons on the right.
#[test]
fn the_large_pictures_name_clears_the_window_buttons() {
    let mut h = Ui1::new();
    h.click("general");
    let cid = h.app.chat.open.unwrap();
    let long = "Photo-20261123-235225-from-the-trip-to-the-coast-with-the-team.png";
    h.dropped = vec![egui::DroppedFile {
        path: Some(test_picture(long, 600, 400)),
        ..Default::default()
    }];
    h.frame(vec![]);
    h.until("the picture ready in the message box", |h| {
        h.app.pending_ready(false).0 && !h.app.pending_ready(false).1.is_empty()
    });
    h.settle();
    h.click("Message composer");
    h.key(egui::Key::Enter);
    let m = h
        .app
        .data
        .channels
        .iter()
        .find(|c| c.id == cid)
        .unwrap()
        .messages
        .last()
        .unwrap()
        .clone();
    h.until("the picture decoded for the screen", |h| {
        h.app
            .files
            .texture(&m.attachments[0].file, crate::app::files::THUMB)
            .is_some()
    });
    h.click(&format!("Picture {}", long));
    assert!(h.app.viewer.is_some());
    // (its galley keeps the whole name; a cut one is just narrower)
    let name = |h: &Ui1| {
        h.texts_in(Rect::EVERYTHING, Seen::All)
            .into_iter()
            .find(|(t, _)| t == long)
            .expect("the name over the picture")
            .1
    };
    let mut widths = vec![];
    for size in [h.size, vec2(700.0, 640.0)] {
        h.size = size;
        h.settle();
        let r = name(&h);
        // the window buttons: 13 to 67 px across, centred 20 px down
        // (place_traffic_lights in app.rs)
        if cfg!(target_os = "macos") {
            assert!(r.left() > 72.0, "{:?}: {:?}", size, r);
            assert!((r.center().y - 20.0).abs() < 3.0, "{:?}: {:?}", size, r);
        }
        let zout = h.rect("Zoom out");
        assert!(r.right() < zout.left(), "{:?}: {:?} {:?}", size, r, zout);
        widths.push(r.width());
    }
    assert!(
        widths[1] < widths[0] * 0.6,
        "cut short in the narrow window: {:?}",
        widths
    );
}

#[test]
fn pictures_dropped_on_a_task_attach_and_can_be_removed() {
    let mut h = Ui1::new();
    let id = open_design_task(&mut h);
    let pic = test_picture("mockup.png", 300, 200);
    h.dropped = vec![egui::DroppedFile {
        path: Some(pic),
        ..Default::default()
    }];
    h.frame(vec![]);
    assert!(
        h.app.chat.channel.files.is_empty(),
        "not taken by the chat box"
    );
    h.until("the picture on the task", |h| {
        !h.app.task(id).unwrap().attachments.is_empty()
    });
    let t = h.app.task(id).unwrap();
    assert_eq!(t.attachments.len(), 1);
    assert_eq!(
        (t.attachments[0].name.as_str(), t.attachments[0].w),
        ("mockup.png", 300)
    );
    assert!(h.app.task_files.is_empty());
    h.settle();
    assert!(h.has("Attachment mockup.png"));
    // well inside the task window, whose lower edge the page's own
    // scrolling doesn't know
    let at = h.rect("Attachment mockup.png").center();
    h.frame(vec![egui::Event::PointerMoved(pos2(at.x, h.size.y / 2.0))]);
    h.frame(vec![egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, -240.0),
        modifiers: Default::default(),
    }]);
    h.settle();
    h.click("Remove attachment mockup.png");
    h.app.apply_actions();
    assert!(h.app.task(id).unwrap().attachments.is_empty());
}

#[test]
fn a_broken_pdf_dropped_on_a_task_attaches_and_can_still_be_saved() {
    let mut h = Ui1::new();
    let id = open_design_task(&mut h);
    let dir = temp_home("ui-task-pdf");
    std::fs::create_dir_all(&dir).unwrap();
    let pdf = dir.join("ui-brief.pdf");
    std::fs::write(&pdf, b"%PDF-1.4 brief").unwrap();
    h.dropped = vec![egui::DroppedFile {
        path: Some(pdf),
        ..Default::default()
    }];
    h.frame(vec![]);
    h.until("the PDF on the task", |h| {
        !h.app.task(id).unwrap().attachments.is_empty()
    });
    let a = h.app.task(id).unwrap().attachments[0].clone();
    assert_eq!((a.name.as_str(), a.kind), ("ui-brief.pdf", MediaKind::File));
    h.settle();
    let saved = std::env::temp_dir()
        .join("workboard-test-downloads")
        .join("ui-brief.pdf");
    let _ = std::fs::remove_file(&saved);
    h.click("Attachment ui-brief.pdf");
    h.settle();
    if crate::preview::kind_of("ui-brief.pdf").is_some() {
        // the preview opens and says it can't read it; Download still saves it
        h.until("the preview to try the file", |h| {
            h.app
                .file_view
                .as_ref()
                .is_some_and(|v| v.content.is_some())
        });
        h.settle();
        assert!(matches!(
            h.app.file_view.as_ref().unwrap().content,
            Some(Err(_))
        ));
        assert!(!h
            .painted_text("This PDF is damaged or isn't a PDF.\nYou can still download it.")
            .is_empty());
        h.click("Download");
        h.settle();
    }
    assert_eq!(std::fs::read(&saved).unwrap(), b"%PDF-1.4 brief");
    let _ = std::fs::remove_file(&saved);
}

#[test]
fn a_task_attachment_that_cannot_go_up_says_why_and_can_be_tried_again() {
    let mut h = Ui1::new();
    h.app.data.extra.shared = Some(crate::sync::SharedCfg {
        folder: String::new(),
        device: "dev-ui-task-fail".into(),
        tag: 1,
        server: Some("127.0.0.1:9".into()),
    });
    crate::app::together::save_token("127.0.0.1:9", "dev-ui-task-fail", "tok");
    let id = open_design_task(&mut h);
    h.dropped = vec![egui::DroppedFile {
        path: Some(test_picture("refused.png", 40, 30)),
        ..Default::default()
    }];
    h.frame(vec![]);
    // the server can't be reached: not "Adding..." for ever, but why, and
    // a way to try again
    h.until("Try again", |h| h.has("Try again refused.png"));
    assert!(h.has("Try again refused.png"));
    assert!(h.app.task(id).unwrap().attachments.is_empty());
    let sha = h.app.task_files[0].1.att.clone().unwrap().file;
    assert!(h.app.files.is_waiting(&sha), "also tried again by itself");
    h.click("Try again refused.png");
    assert_eq!(h.app.task_files.len(), 1);
    h.until("Dismiss", |h| h.has("Dismiss refused.png"));
    h.click("Dismiss refused.png");
    crate::app::together::forget_token("127.0.0.1:9", "dev-ui-task-fail");
    assert!(h.app.task_files.is_empty());
    assert!(
        !h.app.files.is_waiting(&sha),
        "and no longer waits to go up"
    );
}

#[test]
fn a_video_the_app_cannot_play_offers_another_app() {
    // every video outside macOS, and one AVFoundation gives up on
    let mut h = Ui1::new();
    h.click("general");
    let cid = h.app.chat.open.unwrap();
    let src = temp_home("ui-video").with_extension("mp4");
    std::fs::write(&src, b"not really a video").unwrap();
    let (sha, bytes) = wb_net::sha256_file(&src).unwrap();
    std::fs::create_dir_all(h.app.files.dir()).unwrap();
    std::fs::copy(&src, h.app.files.dir().join(&sha)).unwrap();
    let mut m =
        crate::app::slack::new_message(h.app.data.new_id(), h.app.data.me, String::new(), now_ts());
    m.attachments.push(Attachment {
        file: sha,
        name: "clip.mp4".into(),
        kind: MediaKind::Video,
        bytes,
        w: 0,
        h: 0,
        secs: 0.0,
        thumb: None,
    });
    h.app
        .data
        .channels
        .iter_mut()
        .find(|c| c.id == cid)
        .unwrap()
        .messages
        .push(m);
    h.settle();
    h.click("Video clip.mp4");
    assert!(h.app.viewer.is_some());
    h.until("the offer of another app", |h| h.has("Open in another app"));
    assert!(
        h.has("Open in another app"),
        "the system's player is offered"
    );
    h.click("Open in another app");
    assert!(h.app.viewer.is_some(), "the viewer stays open");
    h.key(egui::Key::Escape);
    assert!(h.app.viewer.is_none());
}

/// The V of a Cmd+V as egui passes it on: its press is kept back, so only
/// the release shows, with Cmd on it while Cmd is still held.
pub(super) fn v_released(cmd: bool) -> egui::Event {
    egui::Event::Key {
        key: egui::Key::V,
        physical_key: Some(egui::Key::V),
        pressed: false,
        repeat: false,
        modifiers: if cmd {
            egui::Modifiers::COMMAND
        } else {
            egui::Modifiers::NONE
        },
    }
}

fn wait_for_tiles(h: &mut Ui1, n: usize) {
    h.until("the tiles ready", |h| {
        h.app.chat.channel.files.len() >= n
            && h.app.pending_ready(false).0
            && h.app.chat.channel.files.iter().all(|p| !p.getting_ready())
    });
    h.settle();
}

#[test]
fn a_screenshot_pastes_into_the_message_box_without_clicking_it_first() {
    let mut h = Ui1::new();
    h.click("general");
    let shot = std::fs::read(test_picture("shot.png", 40, 30)).unwrap();
    crate::media::CLIPBOARD.with(|c| c.borrow_mut().png = Some(shot));
    // back from taking the screenshot in another app: a click on the
    // messages, so nothing has the keyboard
    let messages = h.find("Message composer").unwrap() - vec2(0.0, 300.0);
    h.click_at(messages);
    assert_eq!(h.ctx.memory(|m| m.focused()), None);
    h.frame(vec![v_released(true)]);
    wait_for_tiles(&mut h, 1);
    assert!(h.has("Attachment Pasted image.png"), "a tile in the box");
    assert_eq!(
        h.ctx.memory(|m| m.focused()),
        Some(egui::Id::new(super::super::files::CHAT_BOX)),
        "the cursor waits in the box, so Enter sends it"
    );
    h.key(egui::Key::Enter);
    let cid = h.app.chat.open.unwrap();
    let ch = h.app.data.channels.iter().find(|c| c.id == cid).unwrap();
    assert_eq!(ch.messages.last().unwrap().attachments.len(), 1, "sent");

    // Cmd let go before V: the release has no Cmd on it but is still a paste
    h.click_at(messages);
    h.frame_held(vec![], egui::Modifiers::COMMAND);
    h.frame(vec![v_released(false)]);
    wait_for_tiles(&mut h, 1);
    assert_eq!(h.app.chat.channel.files.len(), 1, "pasted again");

    // typing a v is not a paste, even right after a Cmd shortcut
    h.click("Message composer");
    h.frame_held(vec![], egui::Modifiers::COMMAND);
    h.frame(vec![
        egui::Event::Key {
            key: egui::Key::V,
            physical_key: Some(egui::Key::V),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        },
        egui::Event::Text("v".into()),
    ]);
    h.frame(vec![v_released(false)]);
    h.settle();
    assert_eq!(h.app.chat.channel.files.len(), 1, "no second picture");

    // pasting while another text field has the keyboard leaves the message box alone
    h.click("Search");
    h.settle();
    let typing = h.ctx.memory(|m| m.focused());
    assert!(typing.is_some_and(|id| egui::TextEdit::load_state(&h.ctx, id).is_some()));
    h.frame(vec![v_released(true)]);
    h.settle();
    assert_eq!(
        h.app.chat.channel.files.len(),
        1,
        "nothing added from the search box"
    );
}

/// The filled rectangles painted inside `area`, in paint order.
fn fills_inside(h: &Ui1, area: Rect) -> Vec<(Rect, egui::Color32)> {
    h.shapes
        .iter()
        .filter_map(|c| match &c.shape {
            egui::Shape::Rect(r) if area.expand(0.5).contains_rect(r.rect) => {
                Some((r.rect, r.fill))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn pictures_look_the_same_under_the_pointer() {
    // a picture in a chat message: nothing is laid over it on hover
    let mut h = Ui1::new();
    h.click("general");
    let cid = h.app.chat.open.unwrap();
    let mut m =
        crate::app::slack::new_message(h.app.data.new_id(), h.app.data.me, String::new(), now_ts());
    m.attachments.push(Attachment {
        file: "no-such-file".into(),
        name: "sky.png".into(),
        kind: MediaKind::Image,
        bytes: 10,
        w: 400,
        h: 300,
        secs: 0.0,
        thumb: None,
    });
    h.app
        .data
        .channels
        .iter_mut()
        .find(|c| c.id == cid)
        .unwrap()
        .messages
        .push(m);
    h.settle();
    let tile = h.rect("Picture sky.png");
    // beside the picture on the same message, so the row looks hovered both times
    h.hover(pos2(tile.right() + 40.0, tile.center().y));
    let off = fills_inside(&h, tile);
    h.hover(tile.center());
    assert_eq!(h.cursor, egui::CursorIcon::PointingHand, "still clickable");
    assert_eq!(fills_inside(&h, tile), off, "no hover layer on the picture");

    // a picture attached to a task: no hover fill either
    let mut h = Ui1::new();
    let id = open_design_task(&mut h);
    let t = h.app.data.tasks.iter_mut().find(|t| t.id == id).unwrap();
    t.attachments.push(Attachment {
        file: "no-such-file".into(),
        name: "plan.png".into(),
        kind: MediaKind::Image,
        bytes: 10,
        w: 400,
        h: 300,
        secs: 0.0,
        thumb: None,
    });
    h.settle();
    h.scroll_into_view("Attachment plan.png");
    let tile = h.rect("Attachment plan.png");
    let pic = pos2(tile.center().x, tile.top() + 45.0);
    h.hover(pic);
    assert!(!h.hover_fill_at(pic), "no hover fill on the picture");
}

#[test]
fn a_program_marked_as_a_picture_is_saved_not_opened() {
    // the kind comes with the message from whoever sent it: a script that
    // says it's a picture must not reach the system's "open"
    let att = |name: &str, file: &str| Attachment {
        file: file.into(),
        name: name.into(),
        kind: MediaKind::Image,
        bytes: 10,
        w: 400,
        h: 300,
        secs: 0.0,
        thumb: None,
    };
    let mut h = Ui1::new();
    let id = open_design_task(&mut h);
    let t = h.app.data.tasks.iter_mut().find(|t| t.id == id).unwrap();
    t.attachments.push(att("run.command", "fake-picture"));
    t.attachments.push(att("plan.png", "real-picture"));
    h.settle();

    h.scroll_into_view("Attachment run.command");
    h.click("Attachment run.command");
    assert!(
        h.app
            .file_saves
            .iter()
            .any(|(_, a)| a.name == "run.command"),
        "it goes to Downloads like any file"
    );
    assert!(
        !h.app
            .toast
            .as_ref()
            .is_some_and(|(t, _)| t.contains("still downloading")),
        "never on its way to be opened"
    );
    assert!(h.app.files.playable(&att("run.command", "x")).is_none());

    // a real picture still opens in the system's viewer once it's here
    h.app.toast = None;
    h.scroll_into_view("Attachment plan.png");
    h.click("Attachment plan.png");
    assert!(h
        .app
        .toast
        .as_ref()
        .is_some_and(|(t, _)| t.contains("plan.png is still downloading")));
    assert!(!h.app.file_saves.iter().any(|(_, a)| a.name == "plan.png"));
}

#[test]
fn files_dragged_over_an_open_thread_light_up_only_the_thread() {
    let mut h = Ui1::new();
    h.click("general");
    let cid = h.app.chat.open.unwrap();
    let parent = h
        .app
        .data
        .channels
        .iter()
        .find(|c| c.id == cid)
        .unwrap()
        .messages[0]
        .id;
    h.app.chat.thread_open = Some(parent);
    h.settle();
    let reply_box = h.rect("Reply composer");
    let message_box = h.rect("Message composer");
    let pic = test_picture("thread-drop.png", 60, 40);
    h.hovering = vec![egui::HoveredFile {
        path: Some(pic.clone()),
        ..Default::default()
    }];
    let hint_x = |h: &Ui1, text: &str| -> Vec<f32> {
        h.painted_text(text)
            .iter()
            .map(|(r, _)| r.center().x)
            .collect()
    };
    // over the thread: the thread alone says where they go
    h.frame(vec![egui::Event::PointerMoved(pos2(
        reply_box.center().x,
        300.0,
    ))]);
    h.frame(vec![]);
    let x = hint_x(&h, "Drop files to reply");
    assert_eq!(x.len(), 1, "one box over the thread");
    assert!(
        x[0] > message_box.right(),
        "inside the thread, not the whole window"
    );
    assert!(hint_x(&h, "Drop files to send").is_empty());
    // over the conversation: the conversation alone, the thread left out
    h.frame(vec![egui::Event::PointerMoved(pos2(
        message_box.center().x,
        300.0,
    ))]);
    h.frame(vec![]);
    let x = hint_x(&h, "Drop files to send");
    assert_eq!(x.len(), 1);
    assert!(x[0] < reply_box.left(), "the box stops at the thread");
    assert!(hint_x(&h, "Drop files to reply").is_empty());
    // let go over the thread: the picture waits in the reply box
    h.frame(vec![egui::Event::PointerMoved(pos2(
        reply_box.center().x,
        300.0,
    ))]);
    h.hovering.clear();
    h.dropped = vec![egui::DroppedFile {
        path: Some(pic),
        ..Default::default()
    }];
    h.frame(vec![]);
    assert_eq!(h.app.chat.thread.files.len(), 1);
    assert!(
        h.app.chat.channel.files.is_empty(),
        "not in the channel's box"
    );
    assert!(
        hint_x(&h, "Drop files to reply").is_empty(),
        "gone once dropped"
    );
}

fn last_message(h: &Ui1, cid: u64) -> Message {
    h.app
        .data
        .channels
        .iter()
        .find(|c| c.id == cid)
        .unwrap()
        .messages
        .last()
        .unwrap()
        .clone()
}

#[test]
fn a_picture_still_getting_ready_follows_the_message_it_was_sent_with() {
    let mut h = Ui1::new();
    h.click("general");
    let cid = h.app.chat.open.unwrap();
    // the picture is still being checked and copied when Enter is pressed
    h.app.files.hold_prepared = true;
    h.dropped = vec![egui::DroppedFile {
        path: Some(test_picture("slow.png", 300, 200)),
        ..Default::default()
    }];
    h.frame(vec![]);
    h.settle();
    assert!(h.app.chat.channel.files[0].getting_ready());
    h.send_message("on its way");
    // the message goes at once, the box is empty, the picture shows as coming
    let m = last_message(&h, cid);
    assert_eq!(m.text, "on its way");
    assert!(m.attachments.is_empty());
    assert!(
        h.app.chat.channel.files.is_empty(),
        "the box is empty again"
    );
    h.settle();
    assert!(
        h.has("Sending slow.png"),
        "a tile on its way in the message"
    );
    // once it's ready it's on the message
    h.app.files.hold_prepared = false;
    h.until("the picture on the message", |h| {
        !last_message(h, cid).attachments.is_empty()
    });
    let m = last_message(&h, cid);
    assert_eq!(m.text, "on its way");
    assert_eq!(m.attachments.len(), 1);
    assert_eq!(m.attachments[0].name, "slow.png");
    h.settle();
    assert!(!h.has("Sending slow.png"));
    assert!(h.has("Picture slow.png"));
}

#[test]
fn a_picture_alone_still_getting_ready_goes_once_it_is() {
    let mut h = Ui1::new();
    h.click("general");
    let cid = h.app.chat.open.unwrap();
    let count = |h: &Ui1| {
        h.app
            .data
            .channels
            .iter()
            .find(|c| c.id == cid)
            .unwrap()
            .messages
            .len()
    };
    let n = count(&h);
    h.app.files.hold_prepared = true;
    // a folder can't be sent (found while it's checked), a picture can
    let dir = temp_home("ui-folder").join("Holiday");
    std::fs::create_dir_all(&dir).unwrap();
    h.dropped = vec![
        egui::DroppedFile {
            path: Some(dir),
            ..Default::default()
        },
        egui::DroppedFile {
            path: Some(test_picture("alone.png", 300, 200)),
            ..Default::default()
        },
    ];
    h.frame(vec![]);
    h.settle();
    assert_eq!(h.app.chat.channel.files.len(), 2);
    h.click("Message composer");
    h.key(egui::Key::Enter);
    // the box empties at once; an empty message never goes to the others
    assert!(
        h.app.chat.channel.files.is_empty(),
        "the box is empty again"
    );
    assert_eq!(count(&h), n, "nothing to show yet");
    h.app.files.hold_prepared = false;
    h.until("the message with the picture", |h| count(h) != n);
    for _ in 0..20 {
        h.frame(vec![]);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(count(&h), n + 1, "sent with the picture");
    let m = last_message(&h, cid);
    assert_eq!(m.text, "");
    assert_eq!(m.attachments.len(), 1);
    assert_eq!(m.attachments[0].name, "alone.png");
    assert!(
        h.app
            .toast
            .as_ref()
            .is_some_and(|t| t.0.contains("Holiday")),
        "the folder is said: {:?}",
        h.app.toast
    );
    assert!(h.app.chat.held.is_empty() && h.app.chat.following.is_empty());
}

#[test]
fn a_picture_still_going_up_can_be_sent() {
    let mut h = Ui1::new();
    h.click("general");
    let cid = h.app.chat.open.unwrap();
    h.dropped = vec![egui::DroppedFile {
        path: Some(test_picture("big.png", 300, 200)),
        ..Default::default()
    }];
    h.frame(vec![]);
    wait_for_tiles(&mut h, 1);
    let att = h.app.chat.channel.files[0].att.clone().unwrap();
    // halfway to the server
    h.app
        .files
        .set_state(&att.file, crate::app::files::Transfer::Up(0.5));
    h.click("Message composer");
    h.type_text("big one");
    h.click("Send");
    let m = last_message(&h, cid);
    assert_eq!(m.text, "big one");
    assert_eq!(m.attachments, vec![att]);
    assert!(
        h.app.chat.channel.files.is_empty(),
        "the box is empty again"
    );
    h.settle();
    assert!(h.has("Picture big.png"));
}

/// The camera beside + takes a photo for the message box. Its window shows
/// the camera's picture (a test pattern here); Take photo puts that in the
/// box as a JPEG and turns the camera off, and Cancel or the window's close
/// button turn it off leaving the box as it was.
#[test]
fn a_photo_from_the_camera_goes_in_the_message_box() {
    let mut h = Ui1::new();
    h.click("general");
    let cid = h.app.chat.open.unwrap();
    h.click("Take a photo");
    assert!(h.has("Camera preview"));
    assert!(h.app.camera_on());
    h.click("Cancel");
    assert!(h.app.modal.is_none());
    assert!(!h.app.camera_on(), "off once its window is gone");
    h.click("Take a photo");
    h.click("Close");
    h.settle();
    assert!(h.app.modal.is_none());
    assert!(!h.app.camera_on());
    assert!(h.app.chat.channel.files.is_empty());
    h.click("Take a photo");
    h.until("the camera's picture", |h| h.app.photo.shown.is_some());
    h.settle();
    h.click("Take photo");
    assert!(h.app.modal.is_none());
    assert!(!h.app.camera_on());
    h.until("the photo ready in the message box", |h| {
        h.app.pending_ready(false).0 && !h.app.pending_ready(false).1.is_empty()
    });
    let att = h.app.pending_ready(false).1[0].clone();
    assert!(
        att.name.starts_with("Photo ") && att.name.ends_with(".jpg"),
        "{}",
        att.name
    );
    assert_eq!((att.kind, att.w, att.h), (MediaKind::Image, 1920, 1080));
    h.settle();
    assert!(h.has(&format!("Attachment {}", att.name)));
    // sent like any picture
    h.click("Message composer");
    h.key(egui::Key::Enter);
    let ch = h.app.data.channels.iter().find(|c| c.id == cid).unwrap();
    let m = ch.messages.last().unwrap();
    assert_eq!(m.attachments.len(), 1);
    assert_eq!(m.attachments[0].name, att.name);
}

#[test]
fn several_pictures_in_one_message_show_as_one_album() {
    let mut h = Ui1::new();
    h.click("general");
    let cid = h.app.chat.open.unwrap();
    let mut m =
        crate::app::slack::new_message(h.app.data.new_id(), h.app.data.me, String::new(), now_ts());
    // five pictures of different shapes and a PDF
    for (i, (w, hh)) in [(400, 300), (300, 400), (1200, 400), (500, 500), (640, 360)]
        .into_iter()
        .enumerate()
    {
        m.attachments.push(Attachment {
            file: format!("no-such-file-{i}"),
            name: format!("p{i}.png"),
            kind: MediaKind::Image,
            bytes: 10,
            w,
            h: hh,
            secs: 0.0,
            thumb: None,
        });
    }
    m.attachments.push(Attachment {
        file: "no-such-pdf".into(),
        name: "notes.pdf".into(),
        kind: MediaKind::File,
        bytes: 10,
        w: 0,
        h: 0,
        secs: 0.0,
        thumb: None,
    });
    let mid = m.id;
    h.app
        .data
        .channels
        .iter_mut()
        .find(|c| c.id == cid)
        .unwrap()
        .messages
        .push(m);
    h.settle();
    let r: Vec<Rect> = (0..5)
        .map(|i| h.rect(&format!("Picture p{i}.png")))
        .collect();
    // three on the first row, two on the second, whatever their shapes
    let near = |a: f32, b: f32| (a - b).abs() < 0.5;
    assert!(near(r[0].top(), r[1].top()) && near(r[1].top(), r[2].top()));
    assert!(near(r[3].top(), r[4].top()) && r[3].top() > r[0].bottom());
    assert!(r.iter().all(|x| near(x.height(), r[0].height())), "{r:?}");
    assert!(
        near(r[0].width(), r[0].height()),
        "squares on a row of three"
    );
    assert!(near(r[0].left(), r[3].left()) && near(r[2].right(), r[4].right()));
    assert!(r[2].right() - r[0].left() <= 360.5, "{r:?}");
    // the PDF under the album
    assert!(h.rect("File notes.pdf").top() > r[4].bottom());
    // a tile opens its own picture
    h.click("Picture p3.png");
    let v = h.app.viewer.as_ref().expect("opened large");
    assert_eq!((v.msg, v.index), (mid, 3));
}

/// A conversation's Files grid shows its pictures from a smaller copy than
/// the chat's: its tiles are small, and three times as many stay loaded.
#[test]
fn the_files_grid_shows_pictures_from_a_smaller_copy() {
    use crate::app::files::{GALLERY, THUMB};
    let mut h = Ui1::new();
    h.click("general");
    h.dropped = vec![egui::DroppedFile {
        path: Some(test_picture("grid.png", 1200, 900)),
        ..Default::default()
    }];
    h.frame(vec![]);
    h.until("the picture ready in the message box", |h| {
        h.app.pending_ready(false).0 && !h.app.pending_ready(false).1.is_empty()
    });
    h.click("Message composer");
    h.key(egui::Key::Enter);
    let cid = h.app.chat.open.unwrap();
    let sha = last_message(&h, cid).attachments[0].file.clone();
    if !h.has("Files") {
        h.click("Channel tools");
    }
    h.click("Files");
    assert!(h.has("Picture grid.png"), "in the grid");
    h.until("the grid's picture decoded", |h| {
        h.app.files.texture(&sha, GALLERY).is_some()
    });
    let size = h.app.files.texture(&sha, GALLERY).unwrap().size();
    assert_eq!(size, [GALLERY as usize, GALLERY as usize * 3 / 4]);
    assert!(GALLERY < THUMB);
}
