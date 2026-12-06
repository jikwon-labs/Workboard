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
    std::fs::write(d.join("ui-bundle.zip"), b"PK\x05\x06 not much").unwrap();
    std::fs::write(d.join("ui-data.bin"), [0u8, 1, 2, 3]).unwrap();
    send(&mut h, d.join("ui-bundle.zip"));
    send(&mut h, d.join("ui-data.bin"));
    let zip = downloaded("ui-bundle.zip");
    let bin = downloaded("ui-data.bin");

    h.scroll_into_view("File ui-bundle.zip");
    h.click("File ui-bundle.zip");
    h.app.apply_actions();
    h.until("the zip saved", |_| zip.is_file());
    h.settle();
    assert!(h.app.file_view.is_none(), "nothing to show it with: saved");
    assert!(h.has("Show ui-bundle.zip in Finder"));
    assert!(shows(&h, "Saved in Downloads"), "one file: where it went");

    h.scroll_into_view("File ui-data.bin");
    h.click("File ui-data.bin");
    h.app.apply_actions();
    h.until("the bin saved", |_| bin.is_file());
    h.settle();
    assert!(shows(&h, "2 files downloaded"), "two files: a list");
    let (a, b) = (
        h.rect("Show ui-data.bin in Finder"),
        h.rect("Show ui-bundle.zip in Finder"),
    );
    assert!(a.top() < b.top(), "the newest on top");
    assert!((a.center().x - b.center().x).abs() < 1.0, "in one column");
    h.click("Show ui-bundle.zip in Finder");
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
