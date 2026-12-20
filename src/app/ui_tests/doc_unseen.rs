// Click tests for the Docs sidebar's mark on docs changed since I last saw
// them (hubs.rs `doc_unseen`): a teammate's change brings a bold title and a
// dot, opening the doc takes them away, my own changes never bring them, a
// folded folder carries its docs' dot, and a doc's pages panel marks the
// page that changed.

use super::*;

/// Someone who isn't me.
const MATE: u64 = 990_501;

/// Docs named `names`, newest last, the Docs list showing.
fn docs_named(h: &mut Ui1, names: &[&str]) -> Vec<u64> {
    let mut ids = vec![];
    for name in names {
        h.app.new_doc(None);
        let id = h.app.doc_open.unwrap();
        let d = h.app.data.docs.iter_mut().find(|d| d.id == id).unwrap();
        d.title = name.to_string();
        ids.push(id);
    }
    h.open_docs_list();
    ids
}

/// Opens doc `title` from the sidebar, then the list again, the way a
/// person reads a doc and goes back.
fn read(h: &mut Ui1, title: &str) {
    h.click(&format!("Open doc {}", title));
    h.settle();
    h.open_docs_list();
}

/// A teammate's change to doc `id`'s text, arriving from the server.
fn mate_edits(h: &mut Ui1, id: u64, body: &str) {
    let later = now_ts() + 60;
    let copy = teammate_change(&h.app.data, |d| {
        let doc = d.docs.iter_mut().find(|x| x.id == id).unwrap();
        doc.body = body.to_string();
        doc.updated = later;
    });
    h.app.take_net_events(vec![wb_net::Event::Update {
        data: copy,
        rev: 1,
        hidden: vec![],
    }]);
    h.settle();
}

fn dot(title: &str) -> String {
    format!("Doc {} has unseen changes", title)
}

/// A teammate's change marks the doc until I open it; the other docs stay
/// as they were, and leaving it again brings no mark back.
#[test]
fn a_teammates_change_is_marked_until_the_doc_is_opened() {
    let mut h = Ui1::new();
    let ids = docs_named(&mut h, &["Roadmap", "Hiring plan"]);
    read(&mut h, "Roadmap");
    read(&mut h, "Hiring plan");
    assert!(!h.has(&dot("Roadmap")) && !h.has(&dot("Hiring plan")));

    mate_edits(&mut h, ids[0], "New goals");
    assert_eq!(
        h.app
            .data
            .docs
            .iter()
            .find(|d| d.id == ids[0])
            .unwrap()
            .body,
        "New goals",
        "the change came in"
    );
    assert!(h.has(&dot("Roadmap")), "marked");
    assert!(!h.has(&dot("Hiring plan")), "not changed");
    assert!(!h.painted_text("Roadmap").is_empty());

    h.click("Open doc Roadmap");
    h.settle();
    assert!(!h.has(&dot("Roadmap")), "open: seen");
    h.click("Open doc Hiring plan");
    h.settle();
    assert!(!h.has(&dot("Roadmap")), "left: still seen");
}

/// A change that comes in while the doc is open is seen: leaving it leaves
/// no mark.
#[test]
fn a_change_made_while_the_doc_is_open_is_seen() {
    let mut h = Ui1::new();
    let ids = docs_named(&mut h, &["Roadmap", "Hiring plan"]);
    h.click("Open doc Roadmap");
    h.settle();
    mate_edits(&mut h, ids[0], "Typed by a teammate while I read");
    assert!(!h.has(&dot("Roadmap")), "open");
    h.click("Open doc Hiring plan");
    h.settle();
    assert!(!h.has(&dot("Roadmap")), "it was on my screen");
}

/// What I change myself is never news to me, even in a doc that isn't
/// open (renamed from its menu in the sidebar).
#[test]
fn my_own_change_brings_no_mark() {
    let mut h = Ui1::new();
    let ids = docs_named(&mut h, &["Roadmap", "Hiring plan"]);
    read(&mut h, "Roadmap");
    // somebody else's doc, so being its maker doesn't hide the mark
    h.app
        .data
        .docs
        .iter_mut()
        .find(|d| d.id == ids[0])
        .unwrap()
        .owner = MATE;
    h.right_click("Open doc Roadmap", 40.0);
    h.click("Rename doc");
    h.key(egui::Key::End);
    h.type_text(" 2027");
    h.key(egui::Key::Escape);
    h.settle();
    let d = h.app.data.docs.iter().find(|d| d.id == ids[0]).unwrap();
    assert_eq!(d.title, "Roadmap 2027");
    assert!(d.seen_by(h.app.data.me).unwrap() >= d.updated);
    assert!(!h.has(&dot("Roadmap 2027")));
}

/// A doc I never opened: marked if a teammate made or changed it since the
/// marks came in, not if it was last changed before (nor if I made it).
#[test]
fn a_doc_never_opened_is_marked_only_for_new_changes() {
    let mut h = Ui1::new();
    let ids = docs_named(&mut h, &["Fresh", "Old", "Mine"]);
    for (i, d) in h.app.data.docs.iter_mut().enumerate() {
        d.views.clear();
        if d.id != ids[2] {
            d.owner = MATE;
        }
        d.updated = if d.id == ids[1] {
            DOC_UNSEEN_SINCE - 1
        } else {
            DOC_UNSEEN_SINCE + 10 + i as i64
        };
    }
    h.settle();
    assert!(h.has(&dot("Fresh")));
    assert!(!h.has(&dot("Old")));
    assert!(!h.has(&dot("Mine")));
}

/// A folded folder carries the mark of a doc in it; unfolded, the doc
/// carries it.
#[test]
fn a_folded_folder_carries_its_docs_mark() {
    let mut h = Ui1::new();
    let ids = docs_named(&mut h, &["Roadmap", "Hiring plan"]);
    let f = h.app.new_doc_folder("Plans");
    h.app.file_doc(ids[0], Some(f));
    // (drawn in its folder before it is clicked there)
    h.settle();
    read(&mut h, "Roadmap");
    mate_edits(&mut h, ids[0], "New goals");
    assert!(h.has(&dot("Roadmap")));
    assert!(
        !h.has("Folder Plans has unseen changes"),
        "open: the doc has it"
    );

    h.click("Fold folder Plans");
    h.settle();
    assert!(!h.has("Open doc Roadmap"), "folded");
    assert!(
        !h.has("Folder Plans has unseen changes"),
        "under the pointer the row shows its buttons instead"
    );
    h.hover(h.rect("Open doc Hiring plan").center());
    h.settle();
    assert!(h.has("Folder Plans has unseen changes"));
    // the dot sits right of the count, which stays
    let dot_at = h.rect("Folder Plans has unseen changes");
    assert!(dot_at.right() <= h.rect("Doc folder Plans").right());
    assert!(!h.painted_text("1").is_empty(), "the count");

    h.click("Unfold folder Plans");
    h.hover(h.rect("Open doc Hiring plan").center());
    h.settle();
    assert!(h.has(&dot("Roadmap")));
    assert!(!h.has("Folder Plans has unseen changes"));
}

/// A sub page changed: the doc's row in the sidebar is marked, and in the
/// doc's pages panel only that page is, until it is opened.
#[test]
fn a_changed_sub_page_marks_its_doc_and_the_page() {
    let mut h = Ui1::new();
    let ids = docs_named(&mut h, &["Roadmap"]);
    h.click("Open doc Roadmap");
    h.settle();
    let page = h.app.add_page(ids[0]);
    h.app
        .data
        .docs
        .iter_mut()
        .find(|d| d.id == page)
        .unwrap()
        .title = "Q1".into();
    h.settle();
    h.app.doc_open = Some(ids[0]);
    h.settle();
    h.open_docs_list();
    assert!(!h.has(&dot("Roadmap")));

    mate_edits(&mut h, page, "Ship it");
    assert!(h.has(&dot("Roadmap")), "a page of it changed");

    h.click("Open doc Roadmap");
    h.settle();
    assert!(h.has("Page Q1 has unseen changes"), "the pages panel");
    assert!(!h.has("Page Roadmap has unseen changes"));
    h.click("Page Q1");
    h.settle();
    assert!(!h.has("Page Q1 has unseen changes"));
    h.open_docs_list();
    assert!(!h.has(&dot("Roadmap")), "all of it seen");
}

/// Screenshots for a look by eye:
/// `WB_SHOTS=<folder> cargo test --bin workboard doc_unseen_screenshots -- --ignored`
#[test]
#[ignore = "writes screenshots when asked"]
fn doc_unseen_screenshots() {
    use super::layout_audit::Canvas;
    let Ok(dir) = std::env::var("WB_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    for (name, dark) in [("dark", true), ("light", false)] {
        let mut h = Ui1::real(1100.0, 900.0, Data::seed());
        crate::i18n::set_lang(crate::i18n::Lang::Ko);
        h.app.data.dark = dark;
        h.app.data.docs.clear();
        let plan = h.app.new_doc_folder("v1 기획안");
        let notes = h.app.new_doc_folder("회의록");
        let titles = [
            ("캘린더 페이지 (메인)", plan, false),
            ("정산 페이지", plan, true),
            ("마이페이지", plan, false),
            ("학원·지점과 처음 설정", plan, false),
            ("로그인·로그아웃·회원가입·아이디 찾기", plan, false),
            ("수업 등록 화면", plan, false),
            ("수강생 관리 화면", plan, true),
            ("12월 3주차 회의", notes, true),
            ("12월 2주차 회의", notes, false),
        ];
        let mut open = 0;
        for (i, (title, folder, unseen)) in titles.iter().enumerate() {
            h.app.new_doc(None);
            let id = h.app.doc_open.unwrap();
            h.app.file_doc(id, Some(*folder));
            let me = h.app.data.me;
            let d = h.app.data.docs.iter_mut().find(|d| d.id == id).unwrap();
            d.title = title.to_string();
            d.owner = MATE;
            d.updated = now_ts() - 1000 + i as i64;
            d.views = vec![DocViews {
                id: 990_700 + i as u64,
                member: me,
                at: vec![d.updated + if *unseen { -500 } else { 10 }],
                seen: 0,
            }];
            if *title == "수업 등록 화면" {
                open = id;
            }
        }
        h.app.section = Section::Docs;
        h.app.doc_open = Some(open);
        h.settle();
        h.click("Fold folder 회의록");
        h.hover(pos2(900.0, 800.0));
        h.settle();
        h.settle();
        Canvas::paint(&h).save(&dir.join(format!("unseen-{name}.png")), &[], h.ppp);
        crate::i18n::set_lang(crate::i18n::Lang::En);
    }
}
