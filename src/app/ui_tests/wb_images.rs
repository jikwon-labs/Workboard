// Click-through tests for pictures and PDFs on a whiteboard
// (more/wb_images.rs): dropped, chosen with the tool bar's button, drawn
// on with the pen, resized keeping their shape, deleted and put back.

use super::whiteboard::{board_of, on_screen};
use super::*;
use crate::app::more::WbTool;
use std::path::PathBuf;

/// A folder of its own for one test's files.
fn files_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("wb-ui-board-pics-{}-{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A PNG `w` x `h` in one colour, at `path`.
fn write_png(path: &std::path::Path, w: u32, h: u32) {
    image::RgbaImage::from_pixel(w, h, image::Rgba([40, 120, 220, 255]))
        .save_with_format(path, image::ImageFormat::Png)
        .unwrap();
}

/// An empty board, open on screen, with `tool` in hand.
fn empty_board(h: &mut Ui1, tool: WbTool) -> u64 {
    h.app.new_whiteboard();
    h.app.section = Section::Whiteboards;
    let wid = h.app.sweep.wb.open.unwrap();
    h.app.sweep.wb.new = None;
    h.app.sweep.wb.tool = tool;
    h.settle();
    wid
}

fn pictures(h: &Ui1, wid: u64) -> Vec<WbShape> {
    board_of(h, wid)
        .shapes
        .into_iter()
        .filter(|s| s.shape_kind() == ShapeKind::Image)
        .collect()
}

fn close(a: [f32; 2], b: [f32; 2]) -> bool {
    (a[0] - b[0]).abs() < 0.5 && (a[1] - b[1]).abs() < 0.5
}

#[test]
fn a_dropped_picture_goes_where_it_was_let_go_and_the_pen_draws_over_it() {
    let mut h = Ui1::new();
    let wid = empty_board(&mut h, WbTool::Pen);
    let d = files_dir("drop");
    let png = d.join("Floor plan.png");
    write_png(&png, 800, 400);
    let at = on_screen(&h, [300.0, 250.0]);
    h.hover(at);
    h.dropped = vec![egui::DroppedFile {
        path: Some(png),
        ..Default::default()
    }];
    h.frame(vec![]);
    h.until("the picture on the board", |h| pictures(h, wid).len() == 1);
    let pic = pictures(&h, wid).remove(0);
    assert_eq!(pic.text, "Floor plan.png", "its name, for older apps");
    assert_eq!(pic.file.len(), 64, "the file by its sha256: {}", pic.file);
    assert!(
        close(pic.size, [480.0, 240.0]),
        "fit to the board, keeping its shape: {:?}",
        pic.size
    );
    assert!(
        close(pic.pos, [300.0 - 240.0, 250.0 - 120.0]),
        "its middle where it was let go: {:?}",
        pic.pos
    );
    // shown: its file decoded for the screen
    h.until("the picture drawn", |h| {
        h.app
            .files
            .texture(&pic.file, crate::app::files::THUMB)
            .is_some()
            || h.app
                .files
                .texture(&pic.file, crate::app::files::GALLERY)
                .is_some()
    });

    // the pen draws across it, and the picture stays as it was
    let strokes = board_of(&h, wid).strokes.len();
    h.drag_by(on_screen(&h, [200.0, 250.0]), on_screen(&h, [400.0, 260.0]));
    let b = board_of(&h, wid);
    assert_eq!(b.strokes.len(), strokes + 1, "a stroke over the picture");
    assert_eq!(
        pictures(&h, wid),
        vec![pic.clone()],
        "the picture untouched"
    );

    // Undo takes the stroke, then the picture
    h.click("Undo");
    h.click("Undo");
    assert!(pictures(&h, wid).is_empty(), "Undo takes the picture back");
    h.click("Redo");
    assert_eq!(pictures(&h, wid).len(), 1);
}

#[test]
fn a_picture_is_picked_resized_keeping_its_shape_and_deleted() {
    let mut h = Ui1::new();
    let wid = empty_board(&mut h, WbTool::Select);
    let d = files_dir("resize");
    let png = d.join("shot.png");
    write_png(&png, 400, 200);
    h.app.wb_add_files(wid, vec![png], Some([300.0, 300.0]));
    h.until("the picture on the board", |h| pictures(h, wid).len() == 1);
    let pic = pictures(&h, wid).remove(0);
    assert!(
        close(pic.size, [400.0, 200.0]),
        "a small one keeps its size"
    );

    h.click("Picture shot.png");
    assert!(
        h.find("Pick colour 1").is_none(),
        "no colours to set on a picture"
    );
    assert!(h.find("Fill shape").is_none(), "nor a fill");
    let c = h.rect("Resize shape 3").center();
    h.drag_by(c, c + vec2(100.0, 10.0));
    let s = pictures(&h, wid).remove(0);
    assert_eq!(s.pos, pic.pos, "the opposite corner stays");
    assert!(
        (s.size[0] / s.size[1] - 2.0).abs() < 0.01,
        "still twice as wide as tall: {:?}",
        s.size
    );
    assert!(s.size[0] > 480.0, "bigger: {:?}", s.size);

    // a double click doesn't type over its name
    let mid = h.rect("Picture shot.png").center();
    h.click_at(mid);
    h.click_at(mid);
    h.settle();
    assert_eq!(h.app.sweep.wb.edit, None, "nothing to type in");

    h.click("Delete picture");
    assert!(pictures(&h, wid).is_empty());
    h.click("Undo");
    assert_eq!(pictures(&h, wid).len(), 1, "put back");
}

#[test]
#[cfg_attr(not(target_os = "macos"), ignore = "draws PDFs with CoreGraphics")]
fn the_tool_bar_button_puts_each_page_of_a_pdf_on_the_board() {
    let mut h = Ui1::new();
    let wid = empty_board(&mut h, WbTool::Pen);
    let d = files_dir("pdf");
    let pdf = d.join("Plan.pdf");
    std::fs::write(&pdf, crate::preview::tests::two_page_pdf()).unwrap();
    crate::media::PICKED_BOARD_FILES.with(|p| p.set(vec![pdf]));
    h.click("Add a picture or PDF");
    h.until("both pages on the board", |h| pictures(h, wid).len() == 2);
    h.settle();
    let mut pages = pictures(&h, wid);
    pages.sort_by(|a, b| a.pos[0].total_cmp(&b.pos[0]));
    let mut names: Vec<&str> = pages.iter().map(|p| p.text.as_str()).collect();
    names.sort();
    assert_eq!(names, ["Plan 1.png", "Plan 2.png"]);
    // the wide page and the tall one, each as large as a page goes on
    let sizes: Vec<[f32; 2]> = pages.iter().map(|p| p.size).collect();
    assert!(
        sizes.contains(&[560.0, 280.0]) && sizes.contains(&[280.0, 560.0]),
        "{:?}",
        sizes
    );
    // side by side, in one row from the top
    assert_eq!(pages[0].pos[1], pages[1].pos[1], "{:?}", pages);
    assert!(
        (pages[1].pos[0] - (pages[0].pos[0] + pages[0].size[0] + 24.0)).abs() < 0.5,
        "{:?}",
        pages
    );
    assert_eq!(h.app.sweep.wb.tool, WbTool::Pen, "the pen stays in hand");
}

#[test]
fn anything_but_a_picture_or_pdf_is_left_out_with_a_note() {
    let mut h = Ui1::new();
    let wid = empty_board(&mut h, WbTool::Pen);
    let d = files_dir("other");
    let doc = d.join("notes.docx");
    std::fs::write(&doc, b"PK").unwrap();
    crate::media::PICKED_BOARD_FILES.with(|p| p.set(vec![doc]));
    h.click("Add a picture or PDF");
    h.settle();
    assert!(pictures(&h, wid).is_empty());
    assert_eq!(
        h.app.toast.as_ref().map(|t| t.0.as_str()),
        Some("Only pictures and PDFs can go on a whiteboard.")
    );
}

#[test]
fn a_picture_on_a_shared_board_goes_up_to_the_team() {
    let mut h = Ui1::new();
    let wid = empty_board(&mut h, WbTool::Pen);
    h.app.data.extra.shared = Some(crate::sync::SharedCfg {
        folder: String::new(),
        device: "dev1".into(),
        tag: 5,
        server: Some("127.0.0.1:1".into()),
    });
    let d = files_dir("shared");
    let png = d.join("whiteboard.png");
    write_png(&png, 64, 64);
    h.app.wb_add_files(wid, vec![png], None);
    h.until("the picture on the board", |h| pictures(h, wid).len() == 1);
    let pic = pictures(&h, wid).remove(0);
    // the server can't be reached here: it waits to go up, and is kept
    // in the backlog so it goes once it can (as a chat picture does)
    assert!(
        h.app.files.waiting().any(|f| *f == pic.file),
        "the file waits to go up to the team"
    );
    assert!(h.app.file_in_use(&pic.file), "the cache keeps it");
}

#[test]
fn a_screenshot_pasted_on_a_board_goes_in_the_middle_of_the_view() {
    let mut h = Ui1::new();
    let wid = empty_board(&mut h, WbTool::Pen);
    let d = files_dir("paste");
    let shot = d.join("shot.png");
    write_png(&shot, 300, 100);
    crate::media::CLIPBOARD.with(|c| c.borrow_mut().png = Some(std::fs::read(&shot).unwrap()));
    h.frame(vec![super::media::v_released(true)]);
    h.until("the picture on the board", |h| pictures(h, wid).len() == 1);
    crate::media::CLIPBOARD.with(|c| *c.borrow_mut() = Default::default());
    let pic = pictures(&h, wid).remove(0);
    let canvas = h.rect("Whiteboard canvas");
    let mid = h.app.sweep.wb.center[&wid];
    assert!(
        close([pic.pos[0] + 150.0, pic.pos[1] + 50.0], mid),
        "{:?} around {:?} ({:?})",
        pic.pos,
        mid,
        canvas
    );
    assert!(
        h.app.chat.channel.files.is_empty(),
        "not into a message box"
    );
}
