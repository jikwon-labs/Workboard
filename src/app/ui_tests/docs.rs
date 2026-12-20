// Click-through tests for Docs: the editor, pages and sub-pages, the Docs
// list and hub, wikis and doc links.

use super::*;

fn doc_id(h: &Ui1, title: &str) -> u64 {
    h.app
        .data
        .docs
        .iter()
        .find(|d| d.title == title)
        .map(|d| d.id)
        .expect("doc exists")
}

#[test]
fn click_more_docs_new_doc() {
    let mut h = Ui1::new();
    let n = h.app.data.docs.len();
    h.click("Rail More");
    h.click("Docs");
    assert_eq!(h.app.section, Section::Docs);
    h.click("New Doc");
    assert_eq!(h.app.data.docs.len(), n + 1);
    assert!(h.app.doc_open.is_some(), "the new doc opens");
}

#[test]
fn click_docs_template_and_timesheet_options() {
    let mut h = Ui1::new();
    h.click("Rail More");
    h.click("Timesheets");
    assert_eq!(h.app.section, Section::Timesheets);
    h.click("All timesheets");
    assert_eq!(h.app.hub.sheets, SheetsTab::All);
    h.click("My timesheet");
    assert_eq!(h.app.hub.sheets, SheetsTab::Mine);
}

#[test]
fn doc_slash_command_and_sub_page() {
    let mut h = Ui1::new();
    h.app.new_doc(None);
    h.settle();
    let id = h.app.doc_open.unwrap();
    // the empty body has no visible name to click; put the cursor in it
    h.ctx
        .memory_mut(|m| m.request_focus(egui::Id::new(("doc_body", id))));
    h.settle();
    h.type_text("/");
    h.settle();
    h.click("Heading 1");
    h.type_text("Plan");
    assert_eq!(
        h.app.data.docs.iter().find(|d| d.id == id).unwrap().body,
        "# Plan"
    );
    h.click("+  Add page");
    assert!(h.app.data.docs.iter().any(|d| d.parent == Some(id)));
}

#[test]
fn my_docs_badge_counts_docs_not_sub_pages() {
    let mut h = Ui1::new();
    let before = h.app.docs_count(DocFilter::Mine);
    h.app.new_doc(None);
    h.settle();
    let id = h.app.doc_open.unwrap();
    h.click("+  Add page");
    assert!(
        h.app.data.docs.iter().any(|d| d.parent == Some(id)),
        "a sub page was made"
    );
    assert_eq!(
        h.app.docs_count(DocFilter::Mine),
        before + 1,
        "the sub page is not counted"
    );
}

#[test]
fn doc_edit_mode_draws_formatting_while_typing() {
    use crate::app::docs::{doc_layout_job, line_kinds, LineKind};
    let text = "# Title\n- item\n- [x] done\n> quote\n**bold** text";
    let kinds: Vec<LineKind> = line_kinds(text).into_iter().map(|k| k.0).collect();
    assert_eq!(
        kinds,
        vec![
            LineKind::Heading(1),
            LineKind::Bullet,
            LineKind::Check(true),
            LineKind::Quote,
            LineKind::Plain
        ]
    );
    let t = theme::theme_accent(false, "");
    let job = doc_layout_job(text, &t, 600.0);
    assert_eq!(job.text, text, "the stored Markdown is laid out unchanged");
    let fmt_at = |needle: &str| {
        let b = job.text.find(needle).unwrap();
        job.sections
            .iter()
            .find(|s| s.byte_range.contains(&b))
            .unwrap()
            .format
            .clone()
    };
    assert_eq!(
        fmt_at("Title").font_id.size,
        28.0,
        "heading is big while editing"
    );
    assert!(fmt_at("quote").italics);
    assert!(
        fmt_at("done").strikethrough.width > 0.0,
        "a ticked item is struck through"
    );
    assert_eq!(
        fmt_at("- item").color,
        Color32::TRANSPARENT,
        "the bullet marker is replaced by a painted dot"
    );
}

#[test]
fn doc_edit_mode_hides_markers_off_the_cursor_line() {
    use crate::app::docs::{cursor_lines, doc_layout_job_live};
    let text = "# Title\n**bold** and [site](https://a.b)\n---\n# ";
    let t = theme::theme_accent(false, "");
    let fmt = |job: &egui::text::LayoutJob, b: usize| {
        job.sections
            .iter()
            .find(|s| s.byte_range.contains(&b))
            .unwrap()
            .format
            .clone()
    };
    // the cursor is on the first line: its "# " shows, the rest are gone
    let job = doc_layout_job_live(text, &t, 600.0, cursor_lines(text, 3, 3));
    assert_eq!(job.text, text, "the stored Markdown is laid out unchanged");
    assert_eq!(
        fmt(&job, 0).font_id.size,
        28.0,
        "the cursor's heading marker shows"
    );
    let bold = text.find("**").unwrap();
    assert!(
        fmt(&job, bold).font_id.size < 1.0,
        "bold markers off the cursor line shrink away"
    );
    let url = text.find("https").unwrap();
    assert!(
        fmt(&job, url).font_id.size < 1.0,
        "a link's address is hidden"
    );
    let site = text.find("site").unwrap();
    assert_eq!(fmt(&job, site).font_id.size, 16.0, "the link text stays");
    let rule = text.find("---").unwrap();
    assert_eq!(
        fmt(&job, rule).color,
        Color32::TRANSPARENT,
        "a divider is only the painted line"
    );
    let empty_heading = text.rfind("# ").unwrap();
    assert!(
        fmt(&job, empty_heading).font_id.size > 1.0,
        "an empty heading keeps its marker so the line keeps its height"
    );
    // move the cursor to the second line: now its markers show
    let second = text.find("**").unwrap() + 3;
    let job = doc_layout_job_live(text, &t, 600.0, cursor_lines(text, second, second));
    assert!(fmt(&job, 0).font_id.size < 1.0, "the heading marker hides");
    assert!(
        fmt(&job, bold).font_id.size > 1.0,
        "the cursor line's markers come back"
    );
    assert!(fmt(&job, url).font_id.size > 1.0);
    // a selection over two lines shows both
    assert_eq!(cursor_lines(text, 2, second), 0..2);
}

#[test]
fn doc_typing_formatting_keeps_the_text() {
    let mut h = Ui1::new();
    h.app.new_doc(None);
    h.settle();
    let id = h.app.doc_open.unwrap();
    h.ctx
        .memory_mut(|m| m.request_focus(egui::Id::new(("doc_body", id))));
    h.settle();
    h.type_text("# Plan");
    h.click("B");
    h.type_text("x");
    h.settle();
    assert_eq!(
        h.app.data.docs.iter().find(|d| d.id == id).unwrap().body,
        "# Plan**x**"
    );
}

#[test]
fn typing_in_a_doc_keeps_what_tasks_and_chat_worked_out() {
    let mut h = Ui1::new();
    h.app.new_doc(None);
    h.settle();
    let id = h.app.doc_open.unwrap();
    h.ctx
        .memory_mut(|m| m.request_focus(egui::Id::new(("doc_body", id))));
    h.settle();
    let (data, docs) = (h.app.data_gen.get(), h.app.docs_gen.get());
    h.type_text("quarterly zebra notes");
    h.settle();
    assert_eq!(h.app.data_gen.get(), data, "the Inbox and counts stay");
    assert!(h.app.docs_gen.get() > docs);
    assert!(h
        .app
        .data
        .docs
        .iter()
        .any(|d| d.id == id && d.body == "quarterly zebra notes"));
    // the search palette finds the new words (it searches docs)
    let (rows, _) = h.app.kept_search("zebra", 0);
    assert!(rows.iter().any(|r| r.4 == crate::app::more::Hit::Doc(id)));
}

#[test]
fn doc_checkbox_toggles_and_new_page_opens_in_edit() {
    let mut h = Ui1::new();
    h.app.new_doc(None);
    h.settle();
    let id = h.app.doc_open.unwrap();
    assert!(h.has("Start writing"), "an empty page offers how to start");
    h.click("Table");
    assert!(h
        .app
        .data
        .docs
        .iter()
        .find(|d| d.id == id)
        .unwrap()
        .body
        .starts_with("| Column 1"));
    let mut body = "- [ ] a\n- [x] b".to_string();
    crate::app::docs::toggle_check_at(&mut body, 0);
    crate::app::docs::toggle_check_at(&mut body, 8);
    assert_eq!(body, "- [x] a\n- [ ] b");
    // View on this page, then a new page: it opens ready to write
    h.click("View");
    assert!(h.app.doc_preview);
    h.click("+  Add page");
    assert!(!h.app.doc_preview, "a new page opens in Edit");
}

/// The editor keeps the body's layout between frames: a long list paints
/// only the bullets in sight, and a change to the text (typed, or from a
/// teammate) is laid out at once.
#[test]
fn a_long_doc_paints_only_the_bullets_in_sight_and_follows_changes() {
    let mut h = Ui1::new();
    h.app.new_doc(None);
    let id = h.app.doc_open.unwrap();
    let body: Vec<String> = (0..400).map(|i| format!("- item {}", i)).collect();
    for d in h.app.data.docs.iter_mut().filter(|d| d.id == id) {
        d.body = body.join("\n");
    }
    h.settle();
    if h.app.doc_preview {
        h.click("Edit");
    }
    assert!(h.has("Doc body"));
    let dots = |h: &Ui1| -> Vec<egui::Pos2> {
        let mut at = vec![];
        each_shape(&h.shapes, |s, _| {
            if let egui::Shape::Circle(c) = s {
                if c.radius == 2.6 {
                    at.push(c.center);
                }
            }
        });
        at.sort_by(|a, b| a.y.total_cmp(&b.y));
        at
    };
    let seen = dots(&h);
    assert!(!seen.is_empty(), "the bullets in sight are painted");
    assert!(seen.len() < 100, "not all 400: {}", seen.len());
    assert!(seen.iter().all(|p| p.y < h.size.y), "all inside the window");
    // a teammate turns the first item into plain text: its bullet goes
    let first = seen[0];
    for d in h.app.data.docs.iter_mut().filter(|d| d.id == id) {
        d.body = d.body.replacen("- item 0", "item 0", 1);
    }
    h.settle();
    let now = dots(&h);
    assert!(
        !now.iter().any(|p| (p.y - first.y).abs() < 1.0),
        "no bullet left on the plain line"
    );
    // and it comes back when the line is a list item again
    for d in h.app.data.docs.iter_mut().filter(|d| d.id == id) {
        d.body = d.body.replacen("item 0", "- item 0", 1);
    }
    h.settle();
    assert_eq!(dots(&h), seen);
}

/// The kept layout of a doc's body is made again when the window moves to
/// a screen of another scale, or egui makes its font atlas anew (it fills
/// up in a long session): the old one points at glyph pictures that are
/// gone, and showed garbled or blank text until the next keystroke.
#[test]
fn a_docs_kept_layout_is_made_again_for_a_new_font_atlas() {
    let mut h = Ui1::new();
    h.app.new_doc(None);
    let id = h.app.doc_open.unwrap();
    for d in h.app.data.docs.iter_mut().filter(|d| d.id == id) {
        d.body = "- one\n- two\nthree".into();
    }
    h.settle();
    if h.app.doc_preview {
        h.click("Edit");
    }
    let layout = |h: &Ui1| crate::app::docs::body_layout(&h.ctx, id).expect("kept");
    let laid = layout(&h);
    h.frame(vec![]);
    assert!(std::sync::Arc::ptr_eq(&layout(&h), &laid), "kept");
    // another screen scale
    h.ppp = 2.0;
    h.frame(vec![]);
    let scaled = layout(&h);
    assert!(!std::sync::Arc::ptr_eq(&scaled, &laid), "laid out again");
    // a new atlas at the same scale
    let mut defs = h.ctx.fonts(|f| f.lock().fonts.definitions().clone());
    defs.families
        .entry(egui::FontFamily::Name("atlas-test".into()))
        .or_default();
    h.ctx.set_fonts(defs);
    h.frame(vec![]);
    h.frame(vec![]);
    assert!(
        !std::sync::Arc::ptr_eq(&layout(&h), &scaled),
        "laid out again"
    );
}

/// A doc opens to read: clicking into a meeting's notes put the cursor in
/// them and typing changed them. Edit is a click away, the doc's other
/// pages keep it, and the doc opens in View again the next time. An empty
/// page opens ready to write.
#[test]
fn a_doc_opens_to_read_and_edit_is_a_click_away() {
    let mut h = Ui1::new();
    h.app.new_doc(None);
    let id = h.app.doc_open.unwrap();
    let page = h.app.add_page(id);
    let body = "## Summary\nWe met about the plan.\n- [ ] Write the plan";
    for d in h.app.data.docs.iter_mut() {
        if d.id == id {
            d.title = "Notes: kickoff".into();
            d.body = body.into();
            d.meeting_note = true;
        } else if d.id == page {
            d.body = "More notes".into();
        }
    }
    h.open_docs_list();
    h.app.search.clear();
    h.settle();
    // the pointer is on the window, as it is for a person
    h.hover(pos2(600.0, 400.0));
    h.click("Doc Notes: kickoff");
    assert_eq!(h.app.doc_open, Some(id));
    assert!(h.app.doc_preview, "an existing doc opens in View");
    assert!(!h.has("Doc body"), "no text field to type in");
    assert!(!h.has("H1"), "no formatting buttons in View");
    // clicking the words and typing changes nothing
    let (words, _) = h.painted_text("We met about the plan.")[0];
    h.click_at(words.center());
    h.type_text("oops");
    h.settle();
    assert_eq!(h.doc_body(id), body);
    let title = h
        .app
        .data
        .docs
        .iter()
        .find(|d| d.id == id)
        .unwrap()
        .title
        .clone();
    assert_eq!(title, "Notes: kickoff", "the title reads in View too");
    // Edit: the text field and the formatting buttons
    h.click("Edit");
    assert!(!h.app.doc_preview);
    assert!(h.has("Doc body") && h.has("H1"));
    // another page of the same doc keeps Edit
    h.click("Page Page 1");
    assert_eq!(h.app.doc_open, Some(page));
    assert!(!h.app.doc_preview, "the doc's pages keep the mode");
    // back to the list and in again: View
    h.click("\u{2190}  All Docs");
    h.click("Doc Notes: kickoff");
    assert!(h.app.doc_preview, "the doc opens in View again");
    // an empty doc opens ready to write
    h.app.new_doc(None);
    h.settle();
    assert!(!h.app.doc_preview, "a new doc opens in Edit");
    assert!(h.has("Doc body"));
}

#[test]
fn doc_empty_page_add_subpage() {
    let mut h = Ui1::new();
    h.app.new_doc(None);
    h.settle();
    let id = h.app.doc_open.unwrap();
    h.click("Subpage");
    assert!(h.app.data.docs.iter().any(|d| d.parent == Some(id)));
    assert_ne!(h.app.doc_open, Some(id), "the sub page opens");
}

#[test]
fn docs_pages_panel_menu_duplicates_reorders_moves_and_deletes() {
    let mut h = Ui1::new();
    h.app.new_doc(None);
    let root = h.app.doc_open.unwrap();
    let a = h.app.add_page(root);
    let b = h.app.add_page(root);
    h.app.doc_open = Some(root);
    h.settle();
    // duplicate "Page 1": a copy sits under the same parent
    h.right_click("Page Page 1", 40.0);
    h.click("Duplicate");
    let copy = h
        .app
        .data
        .docs
        .iter()
        .find(|d| d.title == "Page 1 (copy)")
        .expect("a copy is made");
    assert_eq!(copy.parent, Some(root));
    // move "Page 2" up past the copy and "Page 1"
    let order = |h: &Ui1| {
        h.app
            .data
            .docs
            .iter()
            .filter(|d| d.parent == Some(root))
            .map(|d| d.id)
            .collect::<Vec<_>>()
    };
    let before = order(&h);
    h.right_click("Page Page 2", 40.0);
    h.click("Move up");
    let after = order(&h);
    assert_ne!(before, after);
    assert_eq!(
        after.iter().position(|x| *x == b).unwrap() + 1,
        before.iter().position(|x| *x == b).unwrap()
    );
    // move "Page 2" under "Page 1"
    h.right_click("Page Page 2", 40.0);
    let mt = h.rect("Move to");
    h.hover(mt.center());
    h.click_side("Page 1", true);
    assert_eq!(
        h.app.data.docs.iter().find(|d| d.id == b).unwrap().parent,
        Some(a)
    );
    // deleting "Page 1" takes its sub page with it, as one Trash item
    let trash = h.app.data.extra.trash.len();
    h.right_click("Page Page 1", 40.0);
    h.click("Delete");
    assert!(!h.app.data.docs.iter().any(|d| d.id == a || d.id == b));
    assert_eq!(h.app.data.extra.trash.len(), trash + 1);
}

#[test]
fn docs_delete_keeps_sub_pages_and_restore_brings_them_back() {
    let mut h = Ui1::new();
    h.app.new_doc(None);
    let root = h.app.doc_open.unwrap();
    let a = h.app.add_page(root);
    let aa = h.app.add_page(a);
    h.app.doc_open = Some(root);
    h.settle();
    h.click("Doc options");
    h.click("Delete");
    assert!(
        !h.app
            .data
            .docs
            .iter()
            .any(|d| [root, a, aa].contains(&d.id)),
        "the whole doc is gone"
    );
    let item = h.app.data.extra.trash.last().unwrap();
    assert_eq!(item.kind, "Doc");
    let i = h.app.data.extra.trash.len() - 1;
    h.app.restore_trash(i);
    let parent = |h: &Ui1, id: u64| {
        h.app
            .data
            .docs
            .iter()
            .find(|d| d.id == id)
            .map(|d| d.parent)
    };
    assert_eq!(parent(&h, root), Some(None));
    assert_eq!(
        parent(&h, a),
        Some(Some(root)),
        "sub pages come back under their doc"
    );
    assert_eq!(parent(&h, aa), Some(Some(a)));
    // an old single-page Trash item still restores
    let old = Doc {
        id: 999_001,
        space: None,
        owner: 1,
        private: false,
        archived: false,
        meeting_note: false,
        wiki: None,
        views: vec![],
        versions: vec![],
        ai: String::new(),
        comments: vec![],
        reactions: vec![],
        folder: None,
        rank: None,
        parent: Some(424242),
        title: "Old".into(),
        body: String::new(),
        created: 0,
        updated: 0,
        tags: vec![],
    };
    h.app.data.extra.trash.push(TrashItem {
        id: 999_002,
        kind: "Doc".into(),
        title: "Old".into(),
        deleted: 0,
        payload: serde_json::to_string(&old).unwrap(),
    });
    let i = h.app.data.extra.trash.len() - 1;
    h.app.restore_trash(i);
    assert_eq!(
        parent(&h, 999_001),
        Some(None),
        "a page whose parent is gone becomes a doc"
    );
}

#[test]
fn docs_header_copy_link_duplicate_move_and_meeting_note() {
    let mut h = Ui1::new();
    h.app.new_doc(None);
    let id = h.app.doc_open.unwrap();
    h.app.add_page(id);
    h.app.doc_open = Some(id);
    h.settle();
    // move to another Space from the location
    h.click("Doc location");
    h.click("Side Projects");
    let side = h
        .app
        .data
        .spaces
        .iter()
        .find(|s| s.name == "Side Projects")
        .unwrap()
        .id;
    assert!(
        h.app
            .data
            .docs
            .iter()
            .filter(|d| d.id == id || d.parent == Some(id))
            .all(|d| d.space == Some(side)),
        "all pages move"
    );
    // mark as a meeting note by hand
    h.click("Doc options");
    h.click("Mark as Meeting Note");
    assert!(
        h.app
            .data
            .docs
            .iter()
            .find(|d| d.id == id)
            .unwrap()
            .meeting_note
    );
    // the rest is in the ⋯ menu: the header has no row of words for it
    for gone in ["Copy link", "Duplicate", "Archive", "Delete"] {
        assert!(!h.has(gone), "{} is in the ⋯ menu, not the header", gone);
    }
    h.click("Doc options");
    assert!(h.has("Export as Markdown"));
    assert!(!h.has("Open"), "the doc is open already");
    h.click("Copy link");
    assert_eq!(
        h.app.toast.as_ref().map(|t| t.0.as_str()),
        Some("Link copied")
    );
    let n = h.app.data.docs.len();
    h.click("Doc options");
    h.click("Duplicate");
    assert_eq!(
        h.app.data.docs.len(),
        n + 2,
        "the copy has its sub page too"
    );
    let copy = h.app.doc_open.unwrap();
    assert_ne!(copy, id);
    assert!(h.app.data.docs.iter().any(|d| d.parent == Some(copy)));
}

#[test]
fn docs_list_right_click_search_and_tags() {
    let mut h = Ui1::new();
    h.app.search = "keep".into();
    h.open_docs_list();
    h.app.search.clear();
    h.settle();
    // the Docs search box is its own, not the task list's filter
    h.click("Search Docs");
    h.type_text("zzz");
    assert_eq!(h.app.docs.search, "zzz");
    assert!(h.app.search.is_empty());
    assert!(!h.has("Doc Project brief"));
    h.app.docs.search.clear();
    h.settle();
    // right click: favorite, meeting note, rename
    h.right_click("Doc Project brief", 60.0);
    h.click("Add to Favorites");
    let id = h
        .app
        .data
        .docs
        .iter()
        .find(|d| d.title == "Project brief")
        .unwrap()
        .id;
    assert!(h.app.data.extra.starred.contains(&format!("doc:{}", id)));
    h.right_click("Doc Project brief", 60.0);
    h.click("Mark as Meeting Note");
    assert!(
        h.app
            .data
            .docs
            .iter()
            .find(|d| d.id == id)
            .unwrap()
            .meeting_note
    );
    h.right_click("Doc Project brief", 60.0);
    h.click("Rename doc");
    // the field starts with the whole name selected
    h.type_text("Project brief v2");
    assert_eq!(
        h.app.data.docs.iter().find(|d| d.id == id).unwrap().title,
        "Project brief v2"
    );
    h.key(egui::Key::Escape);
    // tags: add one from the doc, then filter the list by it
    h.app.doc_open = Some(id);
    h.settle();
    h.click("Add tag");
    h.type_text("spec");
    h.key(egui::Key::Enter);
    assert_eq!(
        h.app.data.docs.iter().find(|d| d.id == id).unwrap().tags,
        vec!["spec".to_string()]
    );
    h.open_docs_list();
    h.click("Docs tag filter");
    h.click("spec");
    assert_eq!(h.app.docs.tag.as_deref(), Some("spec"));
    assert!(h.has("Doc Project brief v2"));
    h.app.docs.tag = Some("other".into());
    h.settle();
    assert!(
        !h.has("Doc Project brief v2"),
        "a doc without the tag is filtered out"
    );
}

#[test]
fn docs_archived_leave_sidebar_and_sidebar_rows_have_a_menu() {
    let mut h = Ui1::new();
    h.app.section = Section::Home;
    h.settle();
    assert!(h.has("Project brief"));
    h.right_click("Project brief", 60.0);
    assert!(
        h.has("Mark as Meeting Note"),
        "the sidebar doc row has the doc menu"
    );
    h.key(egui::Key::Escape);
    for d in h
        .app
        .data
        .docs
        .iter_mut()
        .filter(|d| d.title == "Project brief")
    {
        d.archived = true;
    }
    h.settle();
    assert!(
        !h.has("Project brief"),
        "an archived doc leaves the sidebar"
    );
}

#[test]
fn docs_editor_keys_bold_enter_tab_and_slash_filter() {
    let mut h = Ui1::new();
    let cmd = egui::Modifiers {
        command: true,
        mac_cmd: true,
        ..Default::default()
    };
    let id = h.new_doc_focused();
    // Cmd+B wraps (here: inserts) bold markers
    h.key_with(egui::Key::B, cmd);
    h.type_text("x");
    assert_eq!(h.doc_body(id), "**x**");

    let id = h.new_doc_focused();
    h.type_text("- a");
    h.key(egui::Key::Enter);
    assert_eq!(h.doc_body(id), "- a\n- ", "Enter carries the bullet on");
    h.type_text("b");
    h.key(egui::Key::Tab);
    assert_eq!(h.doc_body(id), "- a\n  - b", "Tab nests the item");
    h.key(egui::Key::Enter);
    h.key(egui::Key::Enter);
    assert_eq!(
        h.doc_body(id),
        "- a\n  - b\n",
        "Enter on an empty item ends the list"
    );

    // "/" then a filter word and the arrow keys
    let id = h.new_doc_focused();
    h.type_text("/");
    h.type_text("head");
    assert!(
        h.has("Heading 3") && !h.has("Quote"),
        "the menu is filtered"
    );
    h.key(egui::Key::ArrowDown);
    h.key(egui::Key::Enter);
    assert_eq!(h.doc_body(id), "## ");
}

#[test]
fn docs_view_mode_lists_links_and_contents() {
    let mut h = Ui1::new();
    h.app.new_doc(None);
    let id = h.app.doc_open.unwrap();
    h.app
        .data
        .docs
        .iter_mut()
        .find(|d| d.id == id)
        .unwrap()
        .body =
        "# One\n* star item\n3. third\n- [X] done\n## Two\nsee [site](https://example.com)".into();
    h.app.doc_preview = true;
    h.settle();
    assert!(h.has("  \u{2022}  "), "a * bullet is drawn");
    assert!(h.has("  3.  "), "a numbered item keeps its number");
    assert!(h.has("site"), "the link text shows, not the Markdown");
    assert!(!h.has("[site](https://example.com)"));
    assert!(
        h.has("Contents One") && h.has("Contents Two"),
        "headings are listed in On this page"
    );
    h.click("Contents Two");
    // the meeting notes template uses real checklist items
    h.open_docs_list();
    h.click("Template Meeting Notes");
    let d = h
        .app
        .data
        .docs
        .iter()
        .find(|d| Some(d.id) == h.app.doc_open)
        .unwrap();
    assert!(
        d.meeting_note && d.body.ends_with("Action items\n- [ ] "),
        "{:?}",
        d.body
    );
    assert!(crate::app::docs::line_kinds(&d.body)
        .iter()
        .any(|k| matches!(k.0, crate::app::docs::LineKind::Check(false))));
}

#[test]
fn docs_long_heading_stays_in_the_pages_panel_and_title_drops_its_hash() {
    let mut h = Ui1::new();
    h.app.new_doc(None);
    let id = h.app.doc_open.unwrap();
    let long = "1. Real interview reviews (domestic, from a job site, May to June 2026)";
    {
        let d = h.app.data.docs.iter_mut().find(|d| d.id == id).unwrap();
        d.title = "# Interview questions".into();
        d.body = format!("## {long}\nbody");
    }
    h.app.doc_preview = true;
    h.settle();
    // a "# " in front of the title is a Markdown mark, not part of the name
    let d = h.app.data.docs.iter().find(|d| d.id == id).unwrap();
    assert_eq!(d.title, "Interview questions");
    // the heading's row ends at the panel's edge instead of running over
    // the page beside it
    let row = h.rect(&format!("Contents {long}"));
    let panel = h.rect("Page Interview questions");
    assert!(
        row.right() <= panel.right() + 0.5,
        "contents row {row:?} runs past the pages panel {panel:?}"
    );
    assert!(row.right() < h.rect("Doc title").left());
    h.click(&format!("Contents {long}"));

    use crate::app::docs::title_without_heading_mark as bare;
    assert_eq!(bare("## Plan").as_deref(), Some("Plan"));
    assert_eq!(bare("  #   Plan").as_deref(), Some("Plan"));
    assert_eq!(bare("#1 pick"), None, "a # that is part of the name stays");
    assert_eq!(bare("Plan"), None);
    assert_eq!(bare("####### Plan"), None);
}

#[test]
fn docs_editor_text_helpers() {
    use crate::app::docs::{
        apply_link, continue_list, doc_headings, indent_line, inline_spans, line_kinds, LineKind,
        Span,
    };
    let mut s = "1. a\n".to_string();
    assert_eq!(continue_list(&mut s, 5), Some(8));
    assert_eq!(s, "1. a\n2. ");
    let mut s = "  - [x] a\n".to_string();
    continue_list(&mut s, 10);
    assert_eq!(s, "  - [x] a\n  - [ ] ");
    let mut s = "plain\n".to_string();
    assert_eq!(continue_list(&mut s, 6), None);
    let mut s = "a\n  b".to_string();
    assert_eq!(indent_line(&mut s, 3, false), 2);
    assert_eq!(s, "a\nb");
    let mut s = "see it".to_string();
    let c = apply_link(&mut s, 4, 6);
    assert_eq!(s, "see [it](https://)");
    assert_eq!(c, 17);
    let kinds: Vec<LineKind> = line_kinds("  - a\n    1. b\n  - [ ] c")
        .into_iter()
        .map(|k| k.0)
        .collect();
    assert_eq!(
        kinds,
        vec![LineKind::Bullet, LineKind::Numbered, LineKind::Check(false)]
    );
    let runs = inline_spans("a `c` ~~s~~ [t](u) https://x.y.");
    let kinds: Vec<Span> = runs
        .iter()
        .filter(|r| r.0 != Span::Marker && r.0 != Span::Text)
        .map(|r| r.0)
        .collect();
    assert_eq!(kinds, vec![Span::Code, Span::Strike, Span::Link, Span::Url]);
    assert_eq!(
        runs.iter().map(|r| r.1).collect::<String>(),
        "a `c` ~~s~~ [t](u) https://x.y.",
        "runs cover the line"
    );
    assert_eq!(
        runs.iter().find(|r| r.0 == Span::Url).unwrap().1,
        "https://x.y"
    );
    assert_eq!(
        doc_headings("# A\ntext\n### B"),
        vec![(1, "A".to_string(), 0), (3, "B".to_string(), 2)]
    );
}

#[test]
fn sidebar_leaves_out_other_peoples_private_docs() {
    let mut h = Ui1::new();
    let sid = h
        .app
        .data
        .docs
        .iter()
        .find(|d| d.title == "Project brief")
        .and_then(|d| d.space)
        .unwrap();
    for s in &mut h.app.data.spaces {
        s.expanded = s.id == sid;
    }
    h.settle();
    assert!(h.has("Project brief"), "the space's doc is in the sidebar");
    let me = h.app.data.me;
    let d = h
        .app
        .data
        .docs
        .iter_mut()
        .find(|d| d.title == "Project brief")
        .unwrap();
    d.private = true;
    d.owner = me + 100;
    h.settle();
    assert!(
        !h.has("Project brief"),
        "someone else's Private doc stays out of the space tree"
    );
    // and out of the sidebar search
    h.app.side.search = Some("brief".into());
    h.settle();
    assert!(!h.has("Project brief"));
    // my own Private doc stays
    h.app.side.search = None;
    h.app
        .data
        .docs
        .iter_mut()
        .find(|d| d.title == "Project brief")
        .unwrap()
        .owner = me;
    h.settle();
    assert!(h.has("Project brief"));
}

#[test]
fn docs_marked_as_wiki_show_in_popular_wikis_and_the_wikis_tab() {
    let mut h = Ui1::new();
    h.app.new_doc(None);
    let a = h.app.doc_open.unwrap();
    h.app
        .data
        .docs
        .iter_mut()
        .find(|d| d.id == a)
        .unwrap()
        .title = "Handbook".into();
    h.app.new_doc(None);
    let b = h.app.doc_open.unwrap();
    h.app
        .data
        .docs
        .iter_mut()
        .find(|d| d.id == b)
        .unwrap()
        .title = "Onboarding".into();
    h.settle();
    // opening a doc counts one view, not one per frame
    let views = |h: &Ui1, id: u64| {
        h.app
            .data
            .docs
            .iter()
            .find(|d| d.id == id)
            .unwrap()
            .views_since(0)
    };
    assert_eq!(views(&h, b), 1);
    h.settle();
    assert_eq!(views(&h, b), 1);
    // mark both as Wikis from the doc menu
    h.click("Doc options");
    h.click("Mark as Wiki");
    assert!(h
        .app
        .data
        .docs
        .iter()
        .find(|d| d.id == b)
        .unwrap()
        .is_wiki());
    assert!(h.has("Wiki badge"), "the doc header shows the Wiki badge");
    h.app.doc_open = Some(a);
    h.settle();
    h.click("Doc options");
    h.click("Mark as Wiki");
    // open the handbook twice more: it becomes the most popular
    for _ in 0..2 {
        h.app.doc_open = None;
        h.settle();
        h.app.doc_open = Some(a);
        h.settle();
    }
    assert_eq!(views(&h, a), 3);
    let order: Vec<u64> = h.app.popular_wikis(now_ts()).iter().map(|w| w.0).collect();
    assert_eq!(order, vec![a, b]);
    assert!(h.has("Popular Wiki Handbook") && h.has("Popular Wiki Onboarding"));
    // the card opens a wiki
    h.click("Popular Wiki Onboarding");
    assert_eq!(h.app.doc_open, Some(b));
    // the Wikis tab lists only wikis
    h.open_docs_list();
    h.click("Wikis");
    assert!(h.has("Doc Handbook") && h.has("Doc Onboarding"));
    assert!(!h.has("Doc Project brief"));
    // unmarking takes it out (and writes false, never back to missing)
    h.right_click("Doc Onboarding", 60.0);
    h.click("Unmark as Wiki");
    let d = h.app.data.docs.iter().find(|d| d.id == b).unwrap();
    assert_eq!(d.wiki, Some(false));
    h.settle();
    assert!(!h.has("Doc Onboarding") && !h.has("Popular Wiki Onboarding"));
}

#[test]
fn doc_views_and_wiki_flag_round_trip_and_old_docs_still_load() {
    let old: Doc =
        serde_json::from_str(r#"{"id":5,"title":"T","body":"","created":0,"updated":0}"#).unwrap();
    assert!(!old.is_wiki() && old.views.is_empty());
    let out = serde_json::to_value(&old).unwrap();
    assert!(out.get("wiki").is_none() && out.get("views").is_none());
    let mut a = App::build(None, Some(Data::seed()));
    let id = a.data.docs[0].id;
    a.count_doc_view(id, 1000);
    a.count_doc_view(id, 1000 + DOC_VIEW_DAYS * 86_400 + 5);
    let d = a.data.docs[0].clone();
    // the first open fell out of the 30 days
    assert_eq!(d.views.len(), 1);
    assert_eq!(d.views[0].at.len(), 1);
    let back: Doc = serde_json::from_value(serde_json::to_value(&d).unwrap()).unwrap();
    assert_eq!(back.views, d.views);
    // a duplicate starts unread, so no view entry id is used twice
    let copy = a.duplicate_doc(id).unwrap();
    assert!(a
        .data
        .docs
        .iter()
        .find(|d| d.id == copy)
        .unwrap()
        .views
        .is_empty());
}

#[test]
fn doc_copy_link_opens_the_doc_from_a_comment_chat_or_search() {
    let mut h = Ui1::new();
    let id = doc_id(&h, "Project brief");
    let url = format!("workboard://doc/{}", id);
    assert_eq!(
        crate::app::nav::parse_link(&url),
        Some(crate::app::nav::Link::Doc(id))
    );
    // comments read links with the same parser
    assert_eq!(
        crate::app::comments::parse_link(&format!("{}, see", url)).map(|x| x.0),
        Some(crate::app::nav::Link::Doc(id))
    );
    assert!(h.app.open_link(&url));
    h.settle();
    assert_eq!((h.app.section, h.app.doc_open), (Section::Docs, Some(id)));
    // a doc in someone else's Personal space is not opened
    h.app.section = Section::Home;
    h.app.doc_open = None;
    let sid = h.app.data.spaces[0].id;
    h.app.data.spaces[0].private_owner = Some(h.app.data.me + 1000);
    h.app
        .data
        .docs
        .iter_mut()
        .find(|d| d.id == id)
        .unwrap()
        .space = Some(sid);
    assert!(!h.app.open_link(&url));
    assert_eq!(h.app.doc_open, None);
    // search finds the doc from its pasted link
    h.app.data.spaces[0].private_owner = None;
    let rows = h.app.search_rows(&url, 0);
    assert!(rows
        .iter()
        .any(|r| matches!(r.4, crate::app::more::Hit::Doc(x) if x == id)));
}

#[test]
fn docs_hub_leaves_out_docs_in_archived_or_other_peoples_spaces() {
    let mut h = Ui1::new();
    let id = doc_id(&h, "Project brief");
    h.open_docs_list();
    assert!(h.has("Doc Project brief"));
    let sid = h.app.data.spaces[0].id;
    h.app
        .data
        .docs
        .iter_mut()
        .find(|d| d.id == id)
        .unwrap()
        .space = Some(sid);
    h.app.data.spaces[0].archived = true;
    h.settle();
    assert!(!h.has("Doc Project brief"), "archived space");
    h.app.data.spaces[0].archived = false;
    h.app.data.spaces[0].private_owner = Some(h.app.data.me + 1000);
    h.settle();
    assert!(!h.has("Doc Project brief"), "someone else's Personal space");
    h.app.data.spaces[0].private_owner = None;
    h.settle();
    assert!(h.has("Doc Project brief"));
}

#[test]
fn sidebar_width_is_shared_by_chat_docs_and_dashboards() {
    let mut h = Ui1::new();
    h.click("Rail More");
    h.click("Docs");
    let before = h.rect("Close sidebar");
    // the panel's edge sits just right of the "«" (8 px margin)
    let edge = pos2(before.right() + 8.0, before.center().y + 200.0);
    h.drag_by(edge, edge + vec2(100.0, 0.0));
    let after = h.rect("Close sidebar");
    assert!(
        (after.right() - before.right() - 100.0).abs() < 4.0,
        "the sidebar got wider: {:?} -> {:?}",
        before,
        after
    );
    h.click("Rail More");
    h.click("Dashboards");
    assert_eq!(h.app.section, Section::Dashboards);
    let dash = h.rect("Close sidebar");
    assert!(
        (dash.right() - after.right()).abs() < 1.0,
        "Dashboards uses the same width: {:?} vs {:?}",
        dash,
        after
    );
    // narrowing the Chat sidebar narrows the hubs' sidebar too
    h.app.section = Section::Chat;
    h.settle();
    let edge = pos2(after.right() + 8.0, after.center().y + 200.0);
    h.drag_by(edge, edge - vec2(150.0, 0.0));
    h.click("Rail More");
    h.click("Docs");
    let docs = h.rect("Close sidebar");
    assert!(
        (after.right() - docs.right() - 150.0).abs() < 4.0,
        "Docs follows the width set in Chat: {:?} -> {:?}",
        after,
        docs
    );
}

#[test]
fn meetings_list_can_be_dragged_wider() {
    let mut h = Ui1::new();
    h.app.section = Section::Meetings;
    h.settle();
    let before = h.rect("Add a meeting");
    // the panel's edge sits just right of the heading's + (8 px margin)
    let edge = pos2(before.right() + 8.0, before.center().y + 200.0);
    h.drag_by(edge, edge + vec2(80.0, 0.0));
    let after = h.rect("Add a meeting");
    assert!(
        (after.right() - before.right() - 80.0).abs() < 4.0,
        "the list got wider: {:?} -> {:?}",
        before,
        after
    );
}

#[test]
fn a_new_docs_stand_in_title_is_replaced_by_typing() {
    let mut h = Ui1::new();
    let title = |h: &Ui1, id: u64| {
        h.app
            .data
            .docs
            .iter()
            .find(|d| d.id == id)
            .unwrap()
            .title
            .clone()
    };
    // a new doc: the title has the cursor with "Untitled" selected
    h.click("Rail More");
    h.click("Docs");
    h.click("New Doc");
    let id = h.app.doc_open.unwrap();
    h.type_text("Plan");
    assert_eq!(title(&h, id), "Plan", "typing replaces the stand-in name");
    h.key(egui::Key::Backspace);
    assert_eq!(
        title(&h, id),
        "Pla",
        "Backspace takes letters off the title"
    );

    // clicked into later (here: the middle of the word), it is selected again
    h.app.new_doc(None);
    h.settle();
    let id = h.app.doc_open.unwrap();
    h.ctx
        .memory_mut(|m| m.request_focus(egui::Id::new(("doc_body", id))));
    h.settle();
    h.click("Doc title");
    h.type_text("Notes");
    assert_eq!(title(&h, id), "Notes");

    // a title someone typed is not selected when clicked
    h.ctx
        .memory_mut(|m| m.request_focus(egui::Id::new(("doc_body", id))));
    h.settle();
    h.click("Doc title");
    h.type_text("x");
    assert_ne!(title(&h, id), "x", "a real title keeps its text");
    assert!(title(&h, id).contains("Notes"));

    // a new sub page's "Page 1" is replaced the same way
    h.click("+  Add page");
    let page = h.app.doc_open.unwrap();
    assert_ne!(page, id);
    h.type_text("Agenda");
    assert_eq!(title(&h, page), "Agenda");
}

#[test]
fn stand_in_titles() {
    use crate::app::docs::is_stand_in_title;
    assert!(is_stand_in_title("Untitled"));
    assert!(is_stand_in_title("Page 3"));
    assert!(is_stand_in_title("Page 12"));
    assert!(!is_stand_in_title("Page"));
    assert!(!is_stand_in_title("Page one"));
    assert!(!is_stand_in_title("Plan"));
    assert!(!is_stand_in_title(""));
}

#[test]
fn docs_table_columns_fit_their_text_and_long_cells_wrap() {
    let mut h = Ui1::new();
    h.app.new_doc(None);
    let id = h.app.doc_open.unwrap();
    let long = "A teacher who uses the app, like Teacher A and Teacher B, and every \
                other teacher who signs up later, all written out in one long cell \
                so that it cannot fit on a single line of the page";
    h.app
        .data
        .docs
        .iter_mut()
        .find(|d| d.id == id)
        .unwrap()
        .body = format!(
        "| Kind | Meaning |\n| --- | --- |\n| Teacher | {long} |\n| Place | Where the **money** comes from |"
    );
    h.app.doc_preview = true;
    h.settle();
    let cell = |s: &str| {
        let found = h.painted_text(s);
        assert_eq!(found.len(), 1, "{s:?} is drawn once: {found:?}");
        found[0].0
    };
    let (kind, meaning, teacher, text, place) = (
        cell("Kind"),
        cell("Meaning"),
        cell("Teacher"),
        cell(long),
        cell("Where the money comes from"),
    );
    assert!(
        text.height() > 2.0 * kind.height(),
        "the long cell wraps: {text:?}"
    );
    assert!(
        text.right() <= h.size.x,
        "the long cell stays in the window: {text:?}"
    );
    assert!(h.cut_texts(Rect::EVERYTHING).iter().all(|c| c != long));
    assert!(
        (kind.left() - teacher.left()).abs() < 3.0,
        "first column lines up: {kind:?} {teacher:?}"
    );
    assert!(
        (meaning.left() - text.left()).abs() < 3.0,
        "second column lines up: {meaning:?} {text:?}"
    );
    assert!(
        meaning.left() - kind.right() < 120.0,
        "a short column is not stretched: {kind:?} {meaning:?}"
    );
    // rows sit against each other: only the cell padding between them
    assert!(place.top() - text.bottom() < 24.0, "{text:?} {place:?}");
}

#[test]
fn docs_table_narrow_columns_keep_their_width() {
    use crate::app::docs::fit_columns;
    assert_eq!(fit_columns(&[50.0, 100.0], 500.0, 60.0), vec![50.0, 100.0]);
    assert_eq!(
        fit_columns(&[50.0, 100.0, 1000.0], 500.0, 60.0),
        vec![50.0, 100.0, 350.0]
    );
    assert_eq!(
        fit_columns(&[300.0, 300.0], 200.0, 60.0),
        vec![100.0, 100.0]
    );
}

/// A doc's header in narrow windows: the path ("/ Space ▾") ends before the
/// star, Shared and the other buttons on the right. It was cut to a
/// fixed width while those were drawn wherever they fell, the star over
/// the path's ▾ in a compact window.
#[test]
fn a_narrow_doc_header_keeps_its_buttons_off_the_path() {
    use crate::i18n::{set_lang, Lang};
    let mut h = Ui1::new();
    h.app.data.spaces[0].name = "Design and Engineering at the Seoul office".into();
    let sid = h.app.data.spaces[0].id;
    h.app.new_doc(None);
    let id = h.app.doc_open.unwrap();
    if let Some(d) = h.app.data.docs.iter_mut().find(|d| d.id == id) {
        d.space = Some(sid);
    }
    let buttons = [
        "\u{2606}",
        "\u{2605}",
        "Shared",
        "Private",
        "Open in new window",
        "Doc options",
    ];
    for private in [false, true] {
        if let Some(d) = h.app.data.docs.iter_mut().find(|d| d.id == id) {
            d.private = private;
        }
        for lang in [Lang::Ko, Lang::En] {
            for w in [320.0, 360.0, 460.0, 599.0, 700.0, 960.0, 1440.0] {
                set_lang(lang);
                h.size = vec2(w, 640.0);
                h.app.section = Section::Docs;
                h.app.doc_open = Some(id);
                h.settle();
                let what = format!("{:?} {} private {}", lang, w, private);
                let path = h.rect("Doc location");
                let row = Rect::from_min_max(pos2(0.0, path.top()), pos2(w, path.bottom()));
                let rects: Vec<(&str, Rect)> = buttons
                    .iter()
                    .filter(|b| h.has(b))
                    .map(|b| (*b, h.rect(b)))
                    .filter(|(_, r)| row.intersects(*r))
                    .chain([("Doc location", path)])
                    .collect();
                for (i, (a, ra)) in rects.iter().enumerate() {
                    assert!(ra.right() <= w + 0.5, "{}: {} {:?}", what, a, ra);
                    for (b, rb) in &rects[i + 1..] {
                        assert!(
                            !ra.shrink(0.5).intersects(*rb),
                            "{}: {} {:?} on {} {:?}",
                            what,
                            a,
                            ra,
                            b,
                            rb
                        );
                    }
                }
                // the path's own words inside its button
                let words: Vec<(String, Rect)> = h
                    .texts_in(row, Seen::Visible)
                    .into_iter()
                    .filter(|(s, _)| s.starts_with('/'))
                    .collect();
                assert_eq!(words.len(), 1, "{}: {:?}", what, words);
                assert!(
                    words[0].1.right() <= path.right() + 1.0,
                    "{}: {:?} past {:?}",
                    what,
                    words[0],
                    path
                );
            }
        }
    }
    set_lang(Lang::En);
}

/// A doc in a Space shared with me to view or comment only reads: its
/// checkboxes don't tick, Edit is off, no pages are added and the location
/// doesn't move it (the server put each of these back). Where I may edit,
/// the location offers only Spaces I may put it in.
#[test]
fn a_view_only_doc_doesnt_tick_move_or_take_new_pages() {
    let mut h = Ui1::new();
    let sid = h.app.data.spaces[0].id;
    let side = h
        .app
        .data
        .spaces
        .iter()
        .find(|s| s.name == "Side Projects")
        .unwrap()
        .id;
    h.app.new_doc(Some(sid));
    let id = h.app.doc_open.unwrap();
    let body = "Plan\n- [ ] Write the plan";
    h.app
        .data
        .docs
        .iter_mut()
        .find(|d| d.id == id)
        .unwrap()
        .body = body.into();
    // on a team server as a plain member
    h.app.data.extra.shared = Some(crate::sync::SharedCfg {
        folder: String::new(),
        device: "dev1".into(),
        tag: 5,
        server: Some("127.0.0.1:1".into()),
    });
    h.app.sync_rt.role = Some(wb_net::Role::Member);
    let me = h.app.data.me;
    let share = |h: &mut Ui1, space: u64, level: &str| {
        let s = h
            .app
            .data
            .spaces
            .iter_mut()
            .find(|s| s.id == space)
            .unwrap();
        s.sharing = Some(SpaceSharing {
            everyone: false,
            people: vec![SpaceGrant {
                member: me,
                level: level.into(),
            }],
        });
        h.settle();
    };
    share(&mut h, sid, "view");
    let n = h.app.data.docs.len();
    // the box doesn't tick
    let tick = |h: &mut Ui1| {
        let words = h.painted_text("Write the plan")[0].0;
        h.click_at(pos2(words.left() - 14.0, words.center().y));
        h.settle();
    };
    tick(&mut h);
    assert_eq!(h.doc_body(id), body, "not ticked");
    // Edit is off
    h.click("Edit");
    assert!(h.app.doc_preview && !h.has("Doc body"));
    // no new pages
    assert!(!h.has("Add page") && !h.has("+  Add page"));
    assert_eq!(h.app.data.docs.len(), n);
    // the location says where it is and moves nothing
    h.click("Doc location");
    assert!(!h.has("Workspace (no Space)"), "no list of places");
    assert_eq!(
        h.app.data.docs.iter().find(|d| d.id == id).unwrap().space,
        Some(sid)
    );
    h.key(egui::Key::Escape);
    // shared with me to edit: it ticks, and the location offers only
    // Spaces I may put things in
    share(&mut h, sid, "edit");
    share(&mut h, side, "view");
    tick(&mut h);
    assert_eq!(h.doc_body(id), "Plan\n- [x] Write the plan", "ticked");
    let sidebar = h.count_named("Side Projects");
    h.click("Doc location");
    assert!(h.has("Workspace (no Space)"));
    assert_eq!(h.count_named("Side Projects"), sidebar, "not offered");
}

/// A long doc title wraps onto more lines instead of being cut at the
/// right, and Enter still finishes it without a line break in it.
#[test]
fn a_long_doc_title_wraps() {
    let mut h = Ui1::new();
    h.click("Rail More");
    h.click("Docs");
    h.click("New Doc");
    let id = h.app.doc_open.unwrap();
    h.settle();
    let one_line = h.rect("Doc title").height();
    h.type_text(&"Login / Logout / Sign up / Find my ID / Reset password ".repeat(3));
    let wrapped = h.rect("Doc title");
    assert!(
        wrapped.height() > one_line * 1.8,
        "on more lines: {} vs {}",
        wrapped.height(),
        one_line
    );
    assert!(wrapped.right() <= h.ctx.screen_rect().right());
    h.key(egui::Key::Enter);
    let d = h.app.data.docs.iter().find(|d| d.id == id).unwrap();
    assert!(!d.title.contains('\n'), "Enter puts no line break in it");
    assert!(
        !h.ctx
            .memory(|m| m.has_focus(egui::Id::new(("doc_title", id)))),
        "Enter finishes the title"
    );
}

/// A page scrolled up goes under the line below its tool bar, in View and in
/// Edit: its text showed a few points over the line.
#[test]
fn a_scrolled_docs_text_stays_under_the_line_over_it() {
    for edit in [false, true] {
        let mut h = Ui1::new();
        let id = h.new_doc_focused();
        let d = h.app.data.docs.iter_mut().find(|d| d.id == id).unwrap();
        d.body = (0..200).map(|i| format!("scrolled line {i}\n")).collect();
        h.app.doc_preview = !edit;
        h.settle();
        let bar = h.rect("View");
        let mut line: Option<f32> = None;
        each_shape(&h.shapes, |s, _| {
            if let egui::Shape::LineSegment { points: [a, b], .. } = s {
                if a.y == b.y && a.y > bar.bottom() && a.x < bar.left() && b.x > bar.right() {
                    line = Some(line.map_or(a.y, |l| l.min(a.y)));
                }
            }
        });
        let line = line.expect("the line under the tool bar");
        let mid = pos2(bar.center().x + 100.0, line + 200.0);
        h.hover(mid);
        h.frame(vec![egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, -605.0),
            modifiers: egui::Modifiers::NONE,
        }]);
        for _ in 0..30 {
            h.frame(vec![]);
        }
        let mut past = 0;
        each_shape(&h.shapes, |s, clip| {
            if let egui::Shape::Text(ts) = s {
                if ts.galley.job.text.starts_with("scrolled line") {
                    if ts.pos.y < line {
                        past += 1;
                    }
                    assert!(
                        clip.top() >= line,
                        "edit {edit}: text shows from {} over the line at {line}",
                        clip.top()
                    );
                }
            }
        });
        assert!(
            past > 0,
            "edit {edit}: some of it is scrolled under the line"
        );
    }
}

/// A link inside **bold** reads as a link, as one outside it does: its text
/// shows bold and underlined, not its Markdown, and a click opens it. The
/// edit view hides its address off the cursor's line too.
#[test]
fn a_link_inside_bold_reads_as_a_link() {
    use crate::app::docs::{cursor_lines, doc_layout_job_live};
    let body = "# Plan\n**see [the site](https://example.com/plan) first**";
    let mut h = Ui1::new();
    h.app.new_doc(None);
    let id = h.app.doc_open.unwrap();
    h.app
        .data
        .docs
        .iter_mut()
        .find(|d| d.id == id)
        .unwrap()
        .body = body.into();
    h.app.doc_preview = true;
    h.settle();
    assert!(h.has("the site"), "the link text shows");
    assert!(
        !h.texts_in(Rect::EVERYTHING, Seen::All)
            .iter()
            .any(|(t, _)| t.contains("](")),
        "no Markdown shows"
    );
    h.click("the site");
    assert_eq!(h.opened.as_deref(), Some("https://example.com/plan"));

    let t = theme::theme_accent(false, "");
    let job = doc_layout_job_live(body, &t, 600.0, cursor_lines(body, 0, 0));
    let fmt = |b: usize| {
        job.sections
            .iter()
            .find(|s| s.byte_range.contains(&b))
            .unwrap()
            .format
            .clone()
    };
    assert_eq!(job.text, body, "the stored Markdown is laid out unchanged");
    assert!(
        fmt(body.find("https").unwrap()).font_id.size < 1.0,
        "the address is hidden"
    );
    let site = fmt(body.find("the site").unwrap());
    assert!(site.underline.width > 0.0, "the text is drawn as a link");
}
