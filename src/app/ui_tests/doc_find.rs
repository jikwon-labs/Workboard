// Click-through tests for finding in a doc's page (Cmd+F, doc_find.rs).

use super::*;
use crate::app::chat::{FOUND_AT_BG, FOUND_BG, FOUND_TEXT};

fn shown(h: &Ui1, text: &str) -> bool {
    !h.painted_text(text).is_empty()
}

/// The words lit up in the last frame, where they are and whether the bar
/// is at them: what shows of the text painted on each lit rect.
fn lit(h: &Ui1) -> Vec<(String, Rect, bool)> {
    let mut out = vec![];
    let mut under: Option<(Rect, bool)> = None;
    each_shape(&h.shapes, |s, clip| match s {
        egui::Shape::Rect(r) if r.fill == FOUND_BG || r.fill == FOUND_AT_BG => {
            under = Some((r.rect, r.fill == FOUND_AT_BG));
        }
        egui::Shape::Text(ts) if ts.override_text_color == Some(FOUND_TEXT) => {
            let (rect, at) = under.take().expect("its rect is painted first");
            // only letters on it: a shade behind them (code's) hid the word
            for row in &ts.galley.rows {
                let v = &row.visuals;
                let shade = v.mesh.vertices.iter().enumerate().any(|(i, x)| {
                    !v.glyph_vertex_range.contains(&i) && x.color != Color32::TRANSPARENT
                });
                assert!(!shade, "only letters are painted on the colour");
            }
            let word: String = ts
                .galley
                .rows
                .iter()
                .flat_map(|row| &row.glyphs)
                // (Markdown marks hidden between the letters take no room)
                .filter(|g| g.advance_width > 1.0)
                .filter(|g| {
                    let mid = pos2(g.pos.x + g.advance_width / 2.0, g.pos.y - 2.0);
                    clip.contains(mid + ts.pos.to_vec2())
                })
                .map(|g| g.chr)
                .collect();
            out.push((word, rect, at));
        }
        _ => {}
    });
    out
}

fn words(h: &Ui1) -> Vec<String> {
    lit(h).into_iter().map(|l| l.0).collect()
}

/// The words the bar is at.
fn at(h: &Ui1) -> Vec<String> {
    lit(h).into_iter().filter(|l| l.2).map(|l| l.0).collect()
}

/// A doc of mine, open in View.
fn read_doc(h: &mut Ui1, title: &str, body: &str) -> u64 {
    h.app.new_doc(None);
    let id = h.app.doc_open.unwrap();
    let d = h.app.data.docs.iter_mut().find(|d| d.id == id).unwrap();
    d.title = title.into();
    d.body = body.into();
    h.app.doc_mode_for = None;
    h.settle();
    h.settle();
    assert!(h.app.doc_preview, "a doc with text opens in View");
    id
}

fn cmd_f(h: &mut Ui1) {
    h.key_with(egui::Key::F, egui::Modifiers::COMMAND);
}

fn find(h: &mut Ui1, words: &str) {
    cmd_f(h);
    h.type_text(words);
    h.settle();
}

const PAGE: &str = "# The quokka plan\nA **quo**kka, and [a QUOKKA link](https://example.com/quokka)\n\
                    - [ ] feed the quokka\n| Who | What |\n| --- | --- |\n| Ann | `quokka` care |\n```\nlet quokka = 1;\n```";

/// In View, Cmd+F finds the words as the page shows them: in the title, a
/// heading, across bold, in a link, a checklist, a table and code, whatever
/// their case; not in an address that doesn't show. Enter, Shift+Enter and
/// the arrows go round them, and Escape closes the bar.
#[test]
fn doc_find_goes_through_the_words_of_a_page_in_view() {
    let mut h = Ui1::new();
    let id = read_doc(&mut h, "Quokka notes", PAGE);
    assert!(!h.has("Close find"));
    find(&mut h, "quokka");
    assert_eq!(h.doc_body(id), PAGE, "typed in the bar, not the page");
    assert!(shown(&h, "1/7"), "{:?}", h.texts());
    assert_eq!(at(&h), ["Quokka"], "at the title");
    // "quo" in bold and "kka" after it are one word in two runs
    let mut all = words(&h);
    all.sort();
    assert_eq!(
        all,
        ["QUOKKA", "Quokka", "kka", "quo", "quokka", "quokka", "quokka", "quokka"]
    );

    h.key(egui::Key::Enter);
    h.settle();
    assert!(shown(&h, "2/7"));
    h.key(egui::Key::Enter);
    h.settle();
    assert!(shown(&h, "3/7"));
    assert_eq!(at(&h).concat(), "quokka", "across the bold");
    h.click("Next match");
    assert!(shown(&h, "4/7"));
    assert_eq!(at(&h), ["QUOKKA"], "the link");
    h.click("Previous match");
    h.click("Previous match");
    h.click("Previous match");
    assert!(shown(&h, "1/7"));
    h.key_with(egui::Key::Enter, egui::Modifiers::SHIFT);
    h.settle();
    assert!(shown(&h, "7/7"), "round past the start");
    assert_eq!(at(&h), ["quokka"]);

    h.key(egui::Key::Escape);
    h.settle();
    assert!(!h.has("Close find"), "Escape closes it");
    assert!(lit(&h).is_empty());
    assert_eq!(h.app.doc_open, Some(id), "the doc stays open");
    assert_eq!(h.doc_body(id), PAGE);

    // nothing there
    find(&mut h, "wombat");
    assert!(shown(&h, "0/0"));
    assert!(lit(&h).is_empty());
    h.click("Close find");
    assert!(!h.has("Close find"));
}

/// In Edit, with the cursor in the text: the bar takes the typing, the same
/// words are found and the text is left as it was. Written in while the bar
/// is open, the page keeps the word the bar is at.
#[test]
fn doc_find_in_edit_leaves_the_text_alone() {
    let mut h = Ui1::new();
    let id = read_doc(&mut h, "Quokka notes", PAGE);
    h.click("Edit");
    h.ctx
        .memory_mut(|m| m.request_focus(egui::Id::new(("doc_body", id))));
    h.settle();
    find(&mut h, "quokka");
    assert_eq!(h.doc_body(id), PAGE);
    assert!(shown(&h, "1/7"), "{:?}", h.texts());
    assert_eq!(words(&h).len(), 7);
    h.key(egui::Key::Enter);
    h.key(egui::Key::Enter);
    h.settle();
    assert!(shown(&h, "3/7"));
    assert_eq!(at(&h), ["quokka"], "across the bold");
    let place = lit(&h).into_iter().find(|l| l.2).unwrap().1;

    // a line added above it: still at the same word, further down
    let d = h.app.data.docs.iter_mut().find(|d| d.id == id).unwrap();
    d.body.insert_str(0, "One more line\n");
    h.settle();
    assert!(shown(&h, "3/7"));
    assert_eq!(at(&h), ["quokka"]);
    let now = lit(&h).into_iter().find(|l| l.2).unwrap().1;
    assert!(now.top() > place.top() + 10.0, "{place:?} {now:?}");

    // View shows the same one
    h.click("View");
    h.settle();
    assert!(shown(&h, "3/7"));
    assert_eq!(at(&h).concat(), "quokka");

    // pressed again: its words are selected, so typing replaces them
    cmd_f(&mut h);
    h.type_text("feed");
    h.settle();
    assert!(shown(&h, "1/1"));
    assert_eq!(at(&h), ["feed"]);
}

/// A match out of sight in a long page is scrolled to, in View and in Edit,
/// and finding starts from where the page is.
#[test]
fn doc_find_scrolls_a_long_page_to_the_match() {
    for edit in [false, true] {
        // (as without a screen reader: lines out of view aren't laid out)
        let mut h = Ui1::without_accesskit(Data::seed());
        let body: String = (0..400)
            .map(|i| match i {
                20 | 350 => format!("- a quokka on line {i}\n"),
                _ => format!("- line {i} of the page\n"),
            })
            .collect();
        read_doc(&mut h, "Long", &body);
        h.app.doc_preview = !edit;
        h.settle();
        find(&mut h, "quokka");
        for _ in 0..40 {
            h.frame(vec![]);
        }
        assert!(shown(&h, "1/2"), "edit {edit}");
        h.key(egui::Key::Enter);
        for _ in 0..40 {
            h.frame(vec![]);
        }
        assert!(shown(&h, "2/2"), "edit {edit}");
        let l = lit(&h);
        assert_eq!(l.len(), 1, "edit {edit}: only the last is in sight: {l:?}");
        assert!(l[0].2 && l[0].0 == "quokka");
        assert!(
            l[0].1.top() > 100.0 && l[0].1.bottom() < h.size.y,
            "edit {edit}: in the middle of the page: {:?}",
            l[0].1
        );

        // closed and opened there: from that place on, not from the top
        h.key(egui::Key::Escape);
        h.settle();
        find(&mut h, "quokka");
        assert!(shown(&h, "2/2"), "edit {edit}");
    }
}

/// A task link is found by the name it shows in View.
#[test]
fn doc_find_finds_a_task_link_by_its_name() {
    let mut h = Ui1::new();
    let (tid, name) = {
        let t = h.app.data.tasks.iter().find(|t| !t.archived).unwrap();
        (t.id, t.name.clone())
    };
    read_doc(&mut h, "Links", &format!("See [task:{tid}] soon"));
    find(&mut h, &name);
    assert!(shown(&h, "1/1"), "{:?}", h.texts());
    let word = at(&h).concat();
    assert!(word.contains(&name), "the whole link lights up: {word:?}");
}

/// The bar closes with its page, and a page in a window of its own has one
/// of its own.
#[test]
fn doc_find_belongs_to_its_page() {
    let mut h = Ui1::new();
    let first = read_doc(&mut h, "First", "apples");
    find(&mut h, "apples");
    assert!(shown(&h, "1/1"));
    // in its own window the bar goes along
    h.click("Open in new window");
    h.settle();
    assert!(h.has("Close find") && shown(&h, "1/1"));
    h.click("Back to main window");
    h.settle();
    assert_eq!(h.app.doc_open, Some(first));
    assert!(h.has("Close find"));
    // back on the list and opened again: closed
    h.app.doc_open = None;
    h.settle();
    h.app.doc_open = Some(first);
    h.settle();
    assert!(!h.has("Close find"));
    // another page: closed too
    find(&mut h, "apples");
    read_doc(&mut h, "Second", "apples too");
    assert!(!h.has("Close find"));
    assert!(lit(&h).is_empty());
}

/// Not under the search window, which covers the page.
#[test]
fn doc_find_waits_under_a_dialog() {
    let mut h = Ui1::new();
    read_doc(&mut h, "First", "apples");
    h.app.palette = Some(String::new());
    h.settle();
    cmd_f(&mut h);
    h.app.palette = None;
    h.settle();
    assert!(!h.has("Close find"));
}

/// Screenshots for a look by eye:
/// `WB_SHOTS=<folder> cargo test --bin workboard doc_find_screenshots -- --ignored`
#[test]
#[ignore = "writes screenshots when asked"]
fn doc_find_screenshots() {
    use super::layout_audit::Canvas;
    let Ok(dir) = std::env::var("WB_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    for (name, w, dark, edit) in [
        ("view-light", 1280.0, false, false),
        ("view-dark", 1280.0, true, false),
        ("edit-dark", 1280.0, true, true),
        ("narrow-dark", 420.0, true, false),
    ] {
        let mut h = Ui1::real(w, 800.0, Data::seed());
        crate::i18n::set_lang(crate::i18n::Lang::Ko);
        h.app.data.dark = dark;
        let id = read_doc(
            &mut h,
            "비밀번호 정책",
            "## 비밀번호 규칙\n**비밀**번호는 [비밀번호 안내](https://example.com)를 따릅니다.\n\n\
             - [ ] 비밀번호 길이 정하기\n- 특수문자\n\n| 항목 | 값 |\n| --- | --- |\n| 비밀번호 | 8자 |\n\n\
             > 비밀번호는 3개월마다 바꿉니다.",
        );
        let me = h.app.data.me;
        let d = h.app.data.docs.iter_mut().find(|d| d.id == id).unwrap();
        for (cid, reply_to, text) in [
            (
                7101,
                None,
                "비밀번호 정책이 필요합니다.\nex) 대소문자, 특수문자, 최소/최대 등",
            ),
            (7102, Some(7101), "다음 주에 정하겠습니다."),
        ] {
            d.comments.push(DocComment {
                id: cid,
                author: me,
                quote: reply_to.map_or("특수문자".into(), |_: u64| String::new()),
                at: 60,
                text: text.into(),
                ts: now_ts() - 60,
                reply_to,
                edited: Some(now_ts()),
                ..Default::default()
            });
        }
        h.app.doc_preview = !edit;
        h.settle();
        let shot = |h: &Ui1, what: &str| {
            Canvas::paint(h).save(&dir.join(format!("{name}-{what}.png")), &[], h.ppp);
        };
        find(&mut h, "비밀번호");
        h.key(egui::Key::Enter);
        h.settle();
        h.settle();
        shot(&h, "find");
        h.app.open_doc_comment(id, 7101);
        h.settle();
        h.settle();
        shot(&h, "card");
        h.click("Edit comment");
        h.settle();
        shot(&h, "card-edit");
        crate::i18n::set_lang(crate::i18n::Lang::En);
    }
}
