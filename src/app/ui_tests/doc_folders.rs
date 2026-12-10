// Click tests for the Docs sidebar's folders (hubs/doc_folders.rs): made
// from the heading's +, docs moved in from their menu or by dragging, a
// folder folded and opened as a page, renamed, deleted into Trash and
// restored, and found by the sidebar's search.

use super::*;

/// Docs named `names`, newest last (the last made is the last edited).
fn docs_named(h: &mut Ui1, names: &[&str]) -> Vec<u64> {
    let mut ids = vec![];
    for (i, name) in names.iter().enumerate() {
        h.app.new_doc(None);
        let id = h.app.doc_open.unwrap();
        let d = h.app.data.docs.iter_mut().find(|d| d.id == id).unwrap();
        d.title = name.to_string();
        // edited one after another, so the sidebar's order is known
        d.updated = 1_000 + i as i64;
        ids.push(id);
    }
    ids
}

fn doc<'a>(h: &'a Ui1, id: u64) -> &'a Doc {
    h.app.data.docs.iter().find(|d| d.id == id).unwrap()
}

/// Two docs ("Roadmap", then "Hiring plan") and a folder "Plans" with
/// Roadmap in it, the Docs list showing.
fn plans_with_roadmap() -> (Ui1, u64, u64, u64) {
    let mut h = Ui1::new();
    let ids = docs_named(&mut h, &["Roadmap", "Hiring plan"]);
    let f = h.app.new_doc_folder("Plans");
    h.app.file_doc(ids[0], Some(f));
    h.open_docs_list();
    (h, f, ids[0], ids[1])
}

/// The heading's + makes a folder (by its name, in a dialog), and a doc's
/// right-click menu moves it in: the doc is then listed under the folder,
/// over the docs in no folder.
#[test]
fn a_folder_made_from_the_plus_takes_a_doc_from_its_menu() {
    let mut h = Ui1::new();
    let ids = docs_named(&mut h, &["Roadmap", "Hiring plan"]);
    h.open_docs_list();
    // the pointer is on the window, as it is for a person
    h.hover(h.rect("Add a doc").center());
    h.click("Add a doc");
    h.click("Folder");
    assert!(matches!(
        h.app.modal,
        Some(Modal::NewDocFolder { doc: None, .. })
    ));
    h.type_text("Plans");
    h.click("Create folder");
    assert!(h.app.modal.is_none());
    let folders = &h.app.data.extra.doc_folders;
    assert_eq!(folders.len(), 1);
    assert_eq!(folders[0].name, "Plans");
    assert_eq!(folders[0].by, h.app.data.me);
    let f = folders[0].id;
    assert!(h.has("Doc folder Plans"), "listed in the sidebar");
    assert!(
        !h.painted_text("Drag docs here").is_empty(),
        "an empty folder says how it gets docs"
    );
    // Hiring plan, edited last, is listed first while both are loose
    assert!(h.rect("Open doc Hiring plan").top() < h.rect("Open doc Roadmap").top());

    h.right_click("Open doc Roadmap", 40.0);
    h.hover(h.rect("Move to folder").center());
    h.click("Into folder Plans");
    assert_eq!(doc(&h, ids[0]).folder_id(), Some(f));
    assert_eq!(doc(&h, ids[1]).folder_id(), None);
    assert!(h.painted_text("Drag docs here").is_empty());
    let (folder, roadmap, hiring) = (
        h.rect("Doc folder Plans"),
        h.rect("Open doc Roadmap"),
        h.rect("Open doc Hiring plan"),
    );
    assert!(
        folder.top() < roadmap.top() && roadmap.top() < hiring.top(),
        "under its folder, over the loose docs: {:?} {:?} {:?}",
        folder,
        roadmap,
        hiring
    );
    // its count
    assert!(!h.painted_text("1").is_empty());

    // and back out from the same menu
    h.right_click("Open doc Roadmap", 40.0);
    h.hover(h.rect("Move to folder").center());
    h.click("No folder");
    assert_eq!(doc(&h, ids[0]).folder_id(), None);
    assert_eq!(doc(&h, ids[0]).folder, Some(0), "written as out");
}

/// "New folder" in a doc's Move to folder makes the folder with the doc in
/// it.
#[test]
fn a_new_folder_from_a_docs_menu_takes_the_doc() {
    let mut h = Ui1::new();
    let ids = docs_named(&mut h, &["Roadmap"]);
    h.open_docs_list();
    h.hover(h.rect("Add a doc").center());
    h.right_click("Open doc Roadmap", 40.0);
    h.hover(h.rect("Move to folder").center());
    h.click("Into a new folder");
    assert!(matches!(
        h.app.modal,
        Some(Modal::NewDocFolder { doc: Some(d), .. }) if d == ids[0]
    ));
    h.type_text("Plans");
    h.key(egui::Key::Enter);
    assert!(h.app.modal.is_none());
    let f = h.app.data.extra.doc_folders[0].id;
    assert_eq!(doc(&h, ids[0]).folder_id(), Some(f));
}

/// A sub page goes with its page: its menu has no Move to folder.
#[test]
fn a_sub_pages_menu_has_no_move_to_folder() {
    let (mut h, _, roadmap, _) = plans_with_roadmap();
    h.app.new_doc(None);
    let page = h.app.doc_open.unwrap();
    h.app
        .data
        .docs
        .iter_mut()
        .find(|d| d.id == page)
        .unwrap()
        .parent = Some(roadmap);
    h.app.doc_open = Some(roadmap);
    h.settle();
    h.click("Doc options");
    assert!(h.has("Move to folder"), "the page itself has it");
    h.key(egui::Key::Escape);
    h.app.doc_open = Some(page);
    h.settle();
    h.click("Doc options");
    assert!(h.has("Version history"), "the menu is open");
    assert!(!h.has("Move to folder"));
}

/// A doc dragged onto a folder goes in; dragged onto the heading, or onto a
/// doc in no folder, it comes out; dragged onto a doc in a folder, it goes
/// into that folder.
#[test]
fn docs_are_dragged_into_and_out_of_folders() {
    let mut h = Ui1::new();
    let ids = docs_named(&mut h, &["Roadmap", "Hiring plan", "Budget"]);
    let plans = h.app.new_doc_folder("Plans");
    let money = h.app.new_doc_folder("Money");
    h.app.file_doc(ids[2], Some(money));
    h.open_docs_list();
    h.drag("Open doc Roadmap", "Doc folder Plans");
    assert_eq!(doc(&h, ids[0]).folder_id(), Some(plans));
    // onto the heading (left of its +): out
    let plus = h.rect("Add a doc");
    h.drag_by(
        h.rect("Open doc Roadmap").center(),
        plus.left_center() - vec2(80.0, 0.0),
    );
    assert_eq!(doc(&h, ids[0]).folder_id(), None);
    // onto the empty Plans' "Drag docs here": into Plans
    let hint = h.painted_text("Drag docs here")[0].0;
    h.drag_by(h.rect("Open doc Roadmap").center(), hint.center());
    assert_eq!(doc(&h, ids[0]).folder_id(), Some(plans));
    // onto Budget, in Money: into Money
    h.drag("Open doc Roadmap", "Open doc Budget");
    assert_eq!(doc(&h, ids[0]).folder_id(), Some(money));
    // onto Hiring plan, in no folder: out again
    h.drag("Open doc Roadmap", "Open doc Hiring plan");
    assert_eq!(doc(&h, ids[0]).folder_id(), None);
    // a drag isn't a click: nothing opened on the way
    assert_eq!(h.app.doc_open, None);
}

/// The sidebar's docs top to bottom (their rows' accessible names).
fn side_order(h: &Ui1, names: &[&str]) -> Vec<String> {
    let mut rows: Vec<(f32, String)> = names
        .iter()
        .map(|n| (h.rect(&format!("Open doc {}", n)).top(), n.to_string()))
        .collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    rows.into_iter().map(|r| r.1).collect()
}

/// A doc dragged onto the top or bottom half of another doc's row goes just
/// above or below it, in that doc's folder, and stays there when another doc
/// changes later; a doc never dragged comes in on top as before.
#[test]
fn docs_are_dragged_into_their_place() {
    let mut h = Ui1::new();
    let ids = docs_named(&mut h, &["Roadmap", "Hiring plan", "Budget"]);
    h.open_docs_list();
    let all = ["Roadmap", "Hiring plan", "Budget"];
    assert_eq!(side_order(&h, &all), ["Budget", "Hiring plan", "Roadmap"]);
    // onto the top half of Budget: above it
    let budget = h.rect("Open doc Budget");
    h.drag_by(
        h.rect("Open doc Roadmap").center(),
        budget.center() - vec2(0.0, budget.height() / 4.0),
    );
    assert_eq!(side_order(&h, &all), ["Roadmap", "Budget", "Hiring plan"]);
    // onto the bottom half of Hiring plan: below it, the last
    let hiring = h.rect("Open doc Hiring plan");
    h.drag_by(
        h.rect("Open doc Budget").center(),
        hiring.center() + vec2(0.0, hiring.height() / 4.0),
    );
    assert_eq!(side_order(&h, &all), ["Roadmap", "Hiring plan", "Budget"]);
    // a change to a doc no longer moves it to the top
    h.app
        .data
        .docs
        .iter_mut()
        .find(|d| d.id == ids[2])
        .unwrap()
        .updated = 9_999;
    h.settle();
    assert_eq!(side_order(&h, &all), ["Roadmap", "Hiring plan", "Budget"]);
    // a new doc comes in on top
    let new = docs_named(&mut h, &["Notes"]);
    h.app
        .data
        .docs
        .iter_mut()
        .find(|d| d.id == new[0])
        .unwrap()
        .updated = now_ts() + 60;
    h.app.doc_open = None;
    h.settle();
    let all4 = ["Notes", "Roadmap", "Hiring plan", "Budget"];
    assert_eq!(side_order(&h, &all4), all4);
    // dragged between two docs of a folder: in the folder, between them
    let plans = h.app.new_doc_folder("Plans");
    h.app.file_doc(ids[0], Some(plans));
    h.app.file_doc(ids[1], Some(plans));
    h.settle();
    let hiring = h.rect("Open doc Hiring plan");
    h.drag_by(
        h.rect("Open doc Notes").center(),
        hiring.center() - vec2(0.0, hiring.height() / 4.0),
    );
    assert_eq!(doc(&h, new[0]).folder_id(), Some(plans));
    assert_eq!(
        side_order(&h, &all4),
        ["Roadmap", "Notes", "Hiring plan", "Budget"]
    );
    // a drag isn't a click: nothing opened on the way
    assert_eq!(h.app.doc_open, None);
}

/// Folders are listed by name until one is dragged above or below another;
/// then they keep that order, and a folder made later comes after them.
#[test]
fn folders_are_dragged_into_their_place() {
    let mut h = Ui1::new();
    let a = h.app.new_doc_folder("Alpha");
    let b = h.app.new_doc_folder("Beta");
    let c = h.app.new_doc_folder("Gamma");
    h.open_docs_list();
    let rows = |h: &Ui1| {
        let mut v: Vec<(f32, u64)> = [(a, "Alpha"), (b, "Beta"), (c, "Gamma")]
            .iter()
            .map(|(id, n)| (h.rect(&format!("Doc folder {}", n)).top(), *id))
            .collect();
        v.sort_by(|x, y| x.0.total_cmp(&y.0));
        v.into_iter().map(|x| x.1).collect::<Vec<_>>()
    };
    assert_eq!(rows(&h), [a, b, c], "by name");
    // Gamma onto the top half of Alpha: first
    let alpha = h.rect("Doc folder Alpha");
    h.drag_by(
        h.rect("Doc folder Gamma").center(),
        alpha.center() - vec2(0.0, alpha.height() / 4.0),
    );
    assert_eq!(rows(&h), [c, a, b]);
    // Alpha onto the bottom half of Beta: last
    let beta = h.rect("Doc folder Beta");
    h.drag_by(
        h.rect("Doc folder Alpha").center(),
        beta.center() + vec2(0.0, beta.height() / 4.0),
    );
    assert_eq!(rows(&h), [c, b, a]);
    // a new folder comes after the ones placed, and can be placed too
    let d = h.app.new_doc_folder("Delta");
    h.settle();
    assert!(h.rect("Doc folder Delta").top() > h.rect("Doc folder Alpha").top());
    let gamma = h.rect("Doc folder Gamma");
    h.drag_by(
        h.rect("Doc folder Delta").center(),
        gamma.center() + vec2(0.0, gamma.height() / 4.0),
    );
    let order: Vec<u64> = h
        .app
        .doc_folders_in_order()
        .into_iter()
        .map(|f| f.0)
        .collect();
    assert_eq!(order, [c, d, b, a]);
    // a drag opened nothing
    assert_eq!(h.app.hub.doc_folder, None);
}

/// The folder's icon folds it; the rest of its row opens its page, which
/// lists only its docs and whose New Doc makes one in it. A filter goes
/// back to the filter's page.
#[test]
fn a_folder_folds_and_opens_as_a_page_of_its_docs() {
    let (mut h, f, roadmap, _) = plans_with_roadmap();
    h.hover(h.rect("Add a doc").center());
    // the icon, under the pointer, is the fold arrow
    let row = h.rect("Doc folder Plans");
    h.hover(row.left_center() + vec2(16.0, 0.0));
    h.click("Fold folder Plans");
    assert!(!h.has("Open doc Roadmap"), "folded");
    assert!(h
        .app
        .data
        .extra
        .folded_nav
        .iter()
        .any(|k| k.starts_with("doc_folder:")));
    assert_eq!(h.app.hub.doc_folder, None, "folding doesn't open it");
    h.click("Unfold folder Plans");
    assert!(h.has("Open doc Roadmap"));
    // folded again, then the row: its page, and the folder opens
    h.click("Fold folder Plans");
    h.click_at(h.rect("Doc folder Plans").center());
    assert_eq!(h.app.hub.doc_folder, Some(f));
    assert!(h.has("Open doc Roadmap"), "opened with its page");
    assert!(!h.painted_text("Plans").is_empty());
    assert!(h.has("Doc Roadmap"), "on the page");
    assert!(!h.has("Doc Hiring plan"), "only the folder's docs");
    h.click("New Doc");
    let made = h.app.doc_open.expect("a new doc is open");
    assert_ne!(made, roadmap);
    assert_eq!(doc(&h, made).folder_id(), Some(f), "made in the folder");
    h.app.doc_open = None;
    h.settle();
    h.click("All Docs");
    assert_eq!(h.app.hub.doc_folder, None);
    assert!(h.has("Doc Hiring plan"));
}

/// A folder's menu renames it; Delete asks first, sends it to Trash and
/// leaves its docs, in no folder; restored, it has them again.
#[test]
fn a_folder_is_renamed_deleted_and_restored_with_its_docs() {
    let (mut h, f, roadmap, _) = plans_with_roadmap();
    h.hover(h.rect("Add a doc").center());
    h.right_click("Doc folder Plans", 60.0);
    h.click("Rename folder");
    h.key_with(egui::Key::A, egui::Modifiers::COMMAND);
    h.type_text("Roadmaps");
    assert_eq!(h.app.data.extra.doc_folders[0].name, "Roadmaps");
    h.key(egui::Key::Escape);
    h.settle();
    assert!(h.has("Doc folder Roadmaps"));

    // the "..." under the pointer opens the same menu
    h.hover(h.rect("Doc folder Roadmaps").center());
    h.click("Folder options Roadmaps");
    h.click("Delete folder");
    assert!(matches!(
        h.app.modal,
        Some(Modal::ConfirmRemove {
            kind: "doc_folder",
            ..
        })
    ));
    assert!(!h
        .painted_text("Delete the folder \"Roadmaps\" for everyone? It goes to Trash. Its docs stay, in no folder.")
        .is_empty());
    h.click_lowest("Delete");
    assert!(h.app.data.extra.doc_folders.is_empty());
    assert!(!h.has("Doc folder Roadmaps"));
    assert_eq!(
        doc(&h, roadmap).folder_id(),
        Some(f),
        "the doc is left as it was"
    );
    assert!(h.has("Open doc Roadmap"), "listed in no folder");
    let i = h
        .app
        .data
        .extra
        .trash
        .iter()
        .position(|x| x.kind == "Doc folder" && x.title == "Roadmaps")
        .expect("in Trash");
    h.app.restore_trash(i);
    h.settle();
    assert!(h.has("Doc folder Roadmaps"));
    let row = h.rect("Doc folder Roadmaps");
    assert!(h.rect("Open doc Roadmap").top() > row.top(), "back in it");
}

/// The sidebar's search shows the docs it finds inside folded folders, and
/// all of a folder's docs when the folder's name has it.
#[test]
fn the_search_looks_inside_folders() {
    let (mut h, f, _, _) = plans_with_roadmap();
    let budget = docs_named(&mut h, &["Budget"])[0];
    h.app.file_doc(budget, Some(f));
    h.app
        .data
        .extra
        .folded_nav
        .push(format!("doc_folder:{}", f));
    h.open_docs_list();
    assert!(!h.has("Open doc Roadmap"), "folded");
    h.click("Find a doc");
    h.type_text("road");
    assert!(h.has("Doc folder Plans") && h.has("Open doc Roadmap"));
    assert!(!h.has("Open doc Budget") && !h.has("Open doc Hiring plan"));
    h.key_with(egui::Key::A, egui::Modifiers::COMMAND);
    h.type_text("plans");
    assert!(h.has("Open doc Roadmap") && h.has("Open doc Budget"));
    assert!(!h.has("Open doc Hiring plan"));
}

/// In Korean the menu, dialog and Trash read in Korean.
#[test]
fn doc_folders_read_in_korean() {
    let (mut h, _, _, _) = plans_with_roadmap();
    crate::i18n::set_lang(crate::i18n::Lang::Ko);
    h.hover(h.rect("Add a doc").center());
    h.click("Add a doc");
    assert!(!h.painted_text("폴더").is_empty());
    h.click("Folder");
    h.settle();
    assert!(!h.painted_text("새 폴더").is_empty());
    assert!(!h.painted_text("폴더 이름").is_empty());
    crate::i18n::set_lang(crate::i18n::Lang::En);
}
