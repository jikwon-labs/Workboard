// Click-through tests for files opened inside the app (file_view.rs) and
// the downloads card at the bottom right.

use super::*;
use crate::preview::tests as fx;
use std::path::PathBuf;

/// A folder of its own for one test's files.
fn files_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("wb-ui-preview-{}-{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Where a saved file lands in tests (files.rs `save_copy`), cleared first.
fn downloaded(name: &str) -> PathBuf {
    let p = std::env::temp_dir()
        .join("workboard-test-downloads")
        .join(name);
    let _ = std::fs::remove_file(&p);
    p
}

/// Drops the file on the open conversation and sends it.
fn send(h: &mut Ui1, path: PathBuf) {
    h.dropped = vec![egui::DroppedFile {
        path: Some(path),
        ..Default::default()
    }];
    h.frame(vec![]);
    h.until("the file ready in the message box", |h| {
        h.app.pending_ready(false).0 && !h.app.pending_ready(false).1.is_empty()
    });
    h.settle();
    h.send_message("here");
    h.settle();
}

/// Clicks the file in the conversation and waits until it has been read.
fn open(h: &mut Ui1, name: &str) {
    let card = format!("File {}", name);
    h.scroll_into_view(&card);
    h.click(&card);
    h.app.apply_actions();
    h.until("the preview to read the file", |h| {
        h.app
            .file_view
            .as_ref()
            .is_some_and(|v| v.content.is_some())
    });
    h.settle();
}

fn shows(h: &Ui1, text: &str) -> bool {
    !h.painted_text(text).is_empty()
}

#[test]
fn a_markdown_file_opens_in_the_app_and_saves_to_the_downloads_card() {
    let mut h = Ui1::new();
    h.click("general");
    let d = files_dir("md");
    std::fs::write(d.join("ui-preview.md"), "# Plan\n- ship it\n").unwrap();
    send(&mut h, d.join("ui-preview.md"));

    open(&mut h, "ui-preview.md");
    assert!(h.app.viewer.is_none(), "not the picture viewer");
    assert!(
        matches!(h.app.file_view.as_ref().unwrap().content, Some(Ok(_))),
        "read"
    );
    assert!(shows(&h, "Plan"), "the heading, drawn as Markdown");
    assert!(shows(&h, "ship it"), "the list item");
    assert!(!shows(&h, "# Plan"), "not the raw text");
    assert!(h.has("Close preview") && h.has("Download") && h.has("Show in Finder"));

    // Download: saved, and the card at the bottom right says where
    let saved = downloaded("ui-preview.md");
    h.click("Download");
    h.settle();
    assert_eq!(
        std::fs::read_to_string(&saved).unwrap(),
        "# Plan\n- ship it\n"
    );
    assert!(
        h.has("Show ui-preview.md in Finder"),
        "the card's Finder button"
    );
    assert!(shows(&h, "Saved in Downloads"));
    assert!(h.app.toast.is_none(), "the card instead of a toast");
    let screen = h.ctx.screen_rect();
    let card = h.rect("Show ui-preview.md in Finder");
    assert!(
        card.right() > screen.right() - 80.0 && card.bottom() > screen.bottom() - 80.0,
        "at the bottom right: {:?}",
        card
    );
    h.click("Show ui-preview.md in Finder");
    assert_eq!(h.app.downloads_revealed.as_ref(), Some(&saved));

    // X closes the card (after it slides away) and forgets the list
    h.click("Close downloads");
    h.until("the card to go", |h| !h.has("Show ui-preview.md in Finder"));
    assert!(h.app.downloads.items.is_empty());
    assert!(h.app.file_view.is_some(), "the preview stays");

    // Esc closes the preview
    h.key(egui::Key::Escape);
    assert!(h.app.file_view.is_none());
    let _ = std::fs::remove_file(&saved);
}

#[test]
fn files_the_app_cant_show_are_saved_and_listed_together() {
    let mut h = Ui1::new();
    h.click("general");
    let d = files_dir("other");
    std::fs::write(d.join("ui-bundle.7z"), b"7z\xBC\xAF not much").unwrap();
    std::fs::write(d.join("ui-data.bin"), [0u8, 1, 2, 3]).unwrap();
    send(&mut h, d.join("ui-bundle.7z"));
    send(&mut h, d.join("ui-data.bin"));
    let zip = downloaded("ui-bundle.7z");
    let bin = downloaded("ui-data.bin");

    h.scroll_into_view("File ui-bundle.7z");
    h.click("File ui-bundle.7z");
    h.app.apply_actions();
    h.until("the 7z saved", |_| zip.is_file());
    h.settle();
    assert!(h.app.file_view.is_none(), "nothing to show it with: saved");
    assert!(h.has("Show ui-bundle.7z in Finder"));
    assert!(shows(&h, "Saved in Downloads"), "one file: where it went");

    h.scroll_into_view("File ui-data.bin");
    h.click("File ui-data.bin");
    h.app.apply_actions();
    h.until("the bin saved", |_| bin.is_file());
    h.settle();
    assert!(shows(&h, "2 files downloaded"), "two files: a list");
    let (a, b) = (
        h.rect("Show ui-data.bin in Finder"),
        h.rect("Show ui-bundle.7z in Finder"),
    );
    assert!(a.top() < b.top(), "the newest on top");
    assert!((a.center().x - b.center().x).abs() < 1.0, "in one column");
    h.click("Show ui-bundle.7z in Finder");
    assert_eq!(h.app.downloads_revealed.as_ref(), Some(&zip));
    h.click("Close downloads");
    h.until("the card to go", |h| !h.has("Show ui-data.bin in Finder"));
    let _ = std::fs::remove_file(&zip);
    let _ = std::fs::remove_file(&bin);
}

#[test]
fn an_excel_workbook_shows_its_sheets_as_tables() {
    let mut h = Ui1::new();
    h.click("general");
    let d = files_dir("xlsx");
    let p = d.join("ui-sales.xlsx");
    fx::office(
        &p,
        &[
            ("xl/workbook.xml", fx::WORKBOOK),
            ("xl/_rels/workbook.xml.rels", fx::WORKBOOK_RELS),
            ("xl/sharedStrings.xml", fx::STRINGS),
            ("xl/styles.xml", fx::STYLES),
            ("xl/worksheets/sheet1.xml", fx::SHEET1),
            (
                "xl/worksheets/sheet2.xml",
                "<worksheet><sheetData/></worksheet>",
            ),
        ],
    );
    send(&mut h, p);
    open(&mut h, "ui-sales.xlsx");
    assert!(shows(&h, "사과") && shows(&h, "1,234,567.5") && shows(&h, "2025-01-01"));
    assert!(
        shows(&h, "A") && shows(&h, "3"),
        "column letters and row numbers"
    );
    // a number sits at its cell's right, text at its left
    let (num, text) = (
        h.painted_text("1,234,567.5")[0].0,
        h.painted_text("사과")[0].0,
    );
    assert!(num.top() == text.top() || (num.center().y - text.center().y).abs() < 2.0);
    assert!(
        h.has("Sheet Sales") && h.has("Sheet Empty"),
        "the sheets' tabs"
    );
    h.click("Sheet Empty");
    h.settle();
    assert_eq!(h.app.file_view.as_ref().unwrap().sheet, 1);
    assert!(shows(&h, "This sheet is empty."));
    assert!(!shows(&h, "사과"));
}

#[test]
fn a_csv_shows_as_a_table() {
    let mut h = Ui1::new();
    h.click("general");
    let d = files_dir("csv");
    std::fs::write(d.join("ui-people.csv"), "name,team\n\"Kim, J\",Design\n").unwrap();
    send(&mut h, d.join("ui-people.csv"));
    open(&mut h, "ui-people.csv");
    assert!(shows(&h, "Kim, J") && shows(&h, "Design") && shows(&h, "team"));
    assert!(!h.has("Sheet "), "one table: no tabs");
}

#[test]
#[cfg_attr(
    not(target_os = "macos"),
    ignore = "Quick Look is on the Mac and iPad only"
)]
fn an_old_office_file_is_saved_and_shown_in_quick_look() {
    let mut h = Ui1::new();
    h.click("general");
    let d = files_dir("look");
    std::fs::write(d.join("ui-old.doc"), b"\xD0\xCF\x11\xE0 old word").unwrap();
    std::fs::write(d.join("ui-other.7z"), b"7z\xBC\xAF other").unwrap();
    send(&mut h, d.join("ui-old.doc"));
    send(&mut h, d.join("ui-other.7z"));
    crate::os::take_looked();
    let saved = downloaded("ui-old.doc");

    h.scroll_into_view("File ui-old.doc");
    h.click("File ui-old.doc");
    h.app.apply_actions();
    h.until("the doc saved", |_| saved.is_file());
    h.settle();
    assert!(h.app.file_view.is_none(), "not the app's preview");
    assert_eq!(
        crate::os::take_looked(),
        vec![saved.clone()],
        "the saved copy"
    );

    // the card's eye button shows it again; a file Quick Look can't show
    // has none
    h.click("Quick Look ui-old.doc");
    assert_eq!(crate::os::take_looked(), vec![saved.clone()]);
    let other = downloaded("ui-other.7z");
    h.scroll_into_view("File ui-other.7z");
    h.click("File ui-other.7z");
    h.app.apply_actions();
    h.until("the 7z saved", |_| other.is_file());
    h.settle();
    assert!(crate::os::take_looked().is_empty(), "not shown");
    assert!(h.has("Quick Look ui-old.doc") && !h.has("Quick Look ui-other.7z"));

    let _ = std::fs::remove_file(&saved);
    let _ = std::fs::remove_file(&other);
}

#[test]
fn a_hangul_document_shows_its_text() {
    let mut h = Ui1::new();
    h.click("general");
    let d = files_dir("hwp");
    crate::preview::hwp_fixture(&d.join("ui-minutes.hwp"));
    send(&mut h, d.join("ui-minutes.hwp"));
    open(&mut h, "ui-minutes.hwp");
    assert!(shows(&h, "회의록") && shows(&h, "디자인") && shows(&h, "끝"));
    assert!(!shows(&h, "쪽 번호"), "not the footer");
}

#[test]
fn a_zip_shows_what_is_in_it() {
    let mut h = Ui1::new();
    h.click("general");
    let d = files_dir("zip");
    fx::office(
        &d.join("ui-erd.zip"),
        &[
            ("schema/tables.sql", "create table a();"),
            ("readme.md", "hi"),
        ],
    );
    send(&mut h, d.join("ui-erd.zip"));
    open(&mut h, "ui-erd.zip");
    assert!(shows(&h, "schema") && shows(&h, "tables.sql") && shows(&h, "readme.md"));
    assert!(shows(&h, "2 files, 19 B unpacked"), "the count");
    assert!(h.has("Download"), "it can still be saved");
}

#[test]
fn a_web_page_shows_its_code_and_opens_in_the_browser() {
    let mut h = Ui1::new();
    h.click("general");
    let d = files_dir("html");
    std::fs::write(d.join("ui-erd.html"), "<h1>Tables</h1>\n").unwrap();
    std::fs::write(d.join("ui-notes.txt"), "plain\n").unwrap();
    send(&mut h, d.join("ui-erd.html"));
    send(&mut h, d.join("ui-notes.txt"));
    crate::os::take_opened();

    open(&mut h, "ui-erd.html");
    assert!(shows(&h, "<h1>Tables</h1>\n"), "the code, as text");
    h.click("Open in browser");
    let opened = crate::os::take_opened();
    assert_eq!(opened.len(), 1, "{:?}", opened);
    let path = PathBuf::from(&opened[0]);
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "<h1>Tables</h1>\n",
        "the downloaded copy: {}",
        path.display()
    );
    h.key(egui::Key::Escape);

    // a text file has no browser button
    open(&mut h, "ui-notes.txt");
    assert!(shows(&h, "plain\n"));
    assert!(!h.has("Open in browser"));
    // laid out once, not again each frame
    let layout = |h: &Ui1| h.app.file_view.as_ref().unwrap().text_layout().unwrap();
    let laid = layout(&h);
    h.frame(vec![]);
    assert!(std::sync::Arc::ptr_eq(&layout(&h), &laid));
    // laid out again for a new font atlas (it points into it): at another
    // screen scale, and when egui makes the atlas anew at the same scale
    h.ppp = 2.0;
    h.frame(vec![]);
    let scaled = layout(&h);
    assert!(!std::sync::Arc::ptr_eq(&scaled, &laid), "another scale");
    let mut defs = h.ctx.fonts(|f| f.lock().fonts.definitions().clone());
    defs.families
        .entry(egui::FontFamily::Name("atlas-test".into()))
        .or_default();
    h.ctx.set_fonts(defs);
    h.frame(vec![]);
    h.frame(vec![]);
    assert!(!std::sync::Arc::ptr_eq(&layout(&h), &scaled), "a new atlas");
}

#[test]
fn a_word_document_and_a_presentation_show_their_text() {
    let mut h = Ui1::new();
    h.click("general");
    let d = files_dir("office");
    let doc = d.join("ui-memo.docx");
    fx::office(
        &doc,
        &[
            ("word/document.xml", fx::DOCUMENT),
            ("word/styles.xml", fx::WORD_STYLES),
        ],
    );
    let deck = d.join("ui-deck.pptx");
    fx::office(
        &deck,
        &[
            ("ppt/presentation.xml", fx::PRESENTATION),
            ("ppt/_rels/presentation.xml.rels", fx::PRES_RELS),
            ("ppt/slides/slide1.xml", fx::SLIDE1),
            ("ppt/slides/slide2.xml", "<p:sld/>"),
        ],
    );
    send(&mut h, doc);
    send(&mut h, deck);

    open(&mut h, "ui-memo.docx");
    assert!(shows(&h, "회의록") && shows(&h, "Hello world") && shows(&h, "Point"));
    assert!(shows(&h, "B\nC"), "a table cell with its two lines");
    h.key(egui::Key::Escape);
    assert!(h.app.file_view.is_none());

    open(&mut h, "ui-deck.pptx");
    assert!(shows(&h, "Slide 1") && shows(&h, "Slide 2"));
    assert!(shows(&h, "Q4 Plan") && shows(&h, "Hire"));
}

#[test]
#[cfg_attr(not(target_os = "macos"), ignore = "draws PDFs with CoreGraphics")]
fn a_pdf_shows_its_pages_and_zooms() {
    let mut h = Ui1::new();
    h.click("general");
    let d = files_dir("pdf");
    std::fs::write(d.join("ui-tiny.pdf"), fx::tiny_pdf()).unwrap();
    send(&mut h, d.join("ui-tiny.pdf"));
    open(&mut h, "ui-tiny.pdf");
    assert!(h.has("Page 1"));
    h.until("the page drawn", |h| {
        h.app.file_view.as_ref().unwrap().pages_drawn() == 1
    });
    assert!(shows(&h, "1 / 1") && shows(&h, "100%"));
    let page = h.rect("Page 1");
    assert!(
        (page.width() / page.height() - 2.0).abs() < 0.05,
        "200 x 100 points: {:?}",
        page
    );
    h.click("Zoom in");
    h.settle();
    assert!(shows(&h, "125%"));
    let bigger = h.rect("Page 1");
    assert!(bigger.width() > page.width() * 1.2);
    h.click("Fit to window");
    h.settle();
    assert!(shows(&h, "100%"));
}

#[test]
fn an_svg_shows_as_a_drawing_at_its_own_size_and_zooms() {
    let mut h = Ui1::new();
    h.click("general");
    let d = files_dir("svg");
    std::fs::write(
        d.join("ui-icon.svg"),
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="240" height="120"><rect width="240" height="120" fill="red"/></svg>"#,
    )
    .unwrap();
    send(&mut h, d.join("ui-icon.svg"));
    open(&mut h, "ui-icon.svg");
    h.until("the drawing drawn", |h| {
        h.app.file_view.as_ref().unwrap().pages_drawn() == 1
    });
    let r = h.rect("Drawing");
    assert!(
        (r.width() - 240.0).abs() < 1.0 && (r.height() - 120.0).abs() < 1.0,
        "its own size: {:?}",
        r
    );
    assert!(
        h.texts().iter().any(|t| t.ends_with("240 \u{00D7} 120")),
        "its size by the name"
    );
    assert!(!shows(&h, "1 / 1"), "no page count");
    h.click("Zoom in");
    h.settle();
    assert!(h.rect("Drawing").width() > 290.0);
    // closed, it is kept read but its drawn page is let go of; opened
    // again, it is drawn again
    h.key(egui::Key::Escape);
    assert!(h.app.file_view.is_none());
    let kept = h.app.file_view_kept.first().expect("kept");
    assert!(kept.content.is_some() && kept.pages_drawn() == 0);
    open(&mut h, "ui-icon.svg");
    h.until("the drawing drawn again", |h| {
        h.app.file_view.as_ref().unwrap().pages_drawn() == 1
    });
    assert!(h.has("Drawing"));
}

/// A page the worker can't draw says so, and isn't asked for again on
/// every frame (it showed Loading for ever, drawing it over and over).
#[test]
fn a_page_that_cant_be_drawn_says_so_and_isnt_asked_for_again() {
    let mut h = Ui1::new();
    h.click("general");
    let d = files_dir("svg-fail");
    std::fs::write(
        d.join("ui-broken.svg"),
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="240" height="120"><rect width="240" height="120" fill="red"/></svg>"#,
    )
    .unwrap();
    send(&mut h, d.join("ui-broken.svg"));
    open(&mut h, "ui-broken.svg");
    let ctx = h.ctx.clone();
    let asked = h.app.file_view.as_mut().unwrap().fail_pages(&ctx);
    h.until("the drawing turned down", |h| {
        shows(h, "Can't show this drawing.")
    });
    for _ in 0..20 {
        h.frame(vec![]);
    }
    assert!(shows(&h, "Can't show this drawing.") && !shows(&h, "Loading..."));
    assert_eq!(
        asked.load(std::sync::atomic::Ordering::SeqCst),
        1,
        "asked once, not every frame"
    );
}

#[test]
fn a_file_on_a_task_opens_over_the_task_and_esc_closes_only_the_file() {
    let mut h = Ui1::new();
    let start = h.app.section;
    h.click("general");
    let d = files_dir("task");
    std::fs::write(d.join("ui-brief.md"), "# Brief\nhello").unwrap();
    send(&mut h, d.join("ui-brief.md"));
    let att = h
        .app
        .data
        .channels
        .iter()
        .flat_map(|c| c.messages.iter())
        .flat_map(|m| m.attachments.iter())
        .find(|a| a.name == "ui-brief.md")
        .unwrap()
        .clone();
    // back to the tasks, where the seed's task is
    h.app.section = start;
    h.settle();
    let id = open_design_task(&mut h);
    let t = h.app.data.tasks.iter_mut().find(|t| t.id == id).unwrap();
    t.attachments.push(att);
    h.settle();
    h.scroll_into_view("Attachment ui-brief.md");
    h.click("Attachment ui-brief.md");
    h.until("the preview to read the file", |h| {
        h.app
            .file_view
            .as_ref()
            .is_some_and(|v| v.content.is_some())
    });
    h.settle();
    assert!(shows(&h, "Brief") && shows(&h, "hello"));
    h.key(egui::Key::Escape);
    assert!(h.app.file_view.is_none(), "the file closes");
    assert_eq!(h.app.open_task, Some(id), "the task stays open");
}

#[test]
fn a_markdown_checklist_ticks_in_the_preview_and_a_file_opens_again_at_once() {
    let mut h = Ui1::new();
    h.click("general");
    let d = files_dir("md-check");
    std::fs::write(d.join("ui-todo.md"), "# Todo\n- [ ] ship it\n").unwrap();
    send(&mut h, d.join("ui-todo.md"));
    open(&mut h, "ui-todo.md");
    let text = |h: &Ui1| match &h.app.file_view.as_ref().unwrap().content {
        Some(Ok(crate::preview::Content::Text { text, .. })) => text.clone(),
        c => panic!("{:?}", c),
    };
    // the box sits just left of its words
    let words = h.painted_text("ship it")[0].0;
    let at = pos2(words.left() - 14.0, words.center().y);
    h.hover(at);
    h.click_at(at);
    h.settle();
    assert_eq!(text(&h), "# Todo\n- [x] ship it\n", "ticked");
    h.click_at(at);
    h.settle();
    assert_eq!(text(&h), "# Todo\n- [ ] ship it\n", "and unticked");
    h.click_at(at);
    h.settle();

    // closed and opened again: read already, as it was left
    h.key(egui::Key::Escape);
    assert!(h.app.file_view.is_none());
    h.click("File ui-todo.md");
    h.app.apply_actions();
    assert!(
        h.app
            .file_view
            .as_ref()
            .is_some_and(|v| v.content.is_some()),
        "no reading again"
    );
    h.settle();
    assert_eq!(text(&h), "# Todo\n- [x] ship it\n");
}

#[test]
fn the_downloads_card_stays_above_the_message_box() {
    let mut h = Ui1::new();
    h.click("general");
    let d = files_dir("lift");
    std::fs::write(d.join("ui-lift.7z"), b"7z\xBC\xAF lift").unwrap();
    send(&mut h, d.join("ui-lift.7z"));
    let saved = downloaded("ui-lift.7z");
    h.scroll_into_view("File ui-lift.7z");
    h.click("File ui-lift.7z");
    h.app.apply_actions();
    h.until("saved", |_| saved.is_file());
    h.settle();
    h.settle();
    let card = h.rect("Show ui-lift.7z in Finder");
    let message_box = h.rect("Message composer");
    assert!(
        card.bottom() < message_box.top(),
        "the card {:?} clear of the message box {:?}",
        card,
        message_box
    );
    let _ = std::fs::remove_file(&saved);
}
