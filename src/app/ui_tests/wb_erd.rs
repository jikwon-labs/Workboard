// Click-through tests for database diagrams on a whiteboard (tables, lines
// between their columns, crow's feet, SQL), the Text tool, words on lines,
// picking several things, moving them together, lining them up, Copy and
// Paste.

use super::whiteboard::{board_of, board_with_notes, on_screen, shape, template_board};
use super::*;
use crate::app::more::{line_path, WbSel, WbTool};

fn press(pos: Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    }
}

fn double_click(h: &mut Ui1, at: Pos2) {
    h.frame(vec![egui::Event::PointerMoved(at)]);
    h.frame(vec![press(at, true)]);
    h.frame(vec![press(at, false)]);
    h.frame(vec![press(at, true)]);
    h.frame(vec![press(at, false)]);
    h.settle();
}

fn table<'a>(b: &'a Whiteboard, name: &str) -> &'a WbShape {
    b.shapes
        .iter()
        .find(|s| s.kind == "table" && s.text.split('\n').next() == Some(name))
        .unwrap_or_else(|| panic!("no table {name}"))
}

/// The board point at the middle of column row `row` of table `s`.
fn row_point(s: &WbShape, row: u32) -> [f32; 2] {
    let y = s.pos[1] + 36.0 + (row as f32 - 0.5) * 28.0;
    [s.pos[0] + s.size[0] / 2.0, y]
}

/// The Shape tool puts a table down with its name ready to type over;
/// Enter goes on to its first column, and from a column adds the next one
/// under it; "->" typed becomes an arrow; Backspace in an empty column
/// takes it out. The table is as tall as its columns.
#[test]
fn a_table_is_typed_in_row_by_row() {
    let mut h = Ui1::new();
    let wid = board_with_notes(&mut h, &[]);
    h.hover(h.rect("Whiteboard canvas").center());
    h.click("Shape");
    h.click("Database table");
    h.click_at(on_screen(&h, [300.0, 200.0]));
    assert!(h.has("Table row"), "its name takes the typing");
    h.type_text("students");
    h.key(egui::Key::Enter);
    h.type_text("id uuid PK");
    h.key(egui::Key::Enter);
    h.type_text("teacher_id uuid FK -> teachers.id");
    h.key(egui::Key::Escape);
    assert!(!h.has("Table row"));
    let b = board_of(&h, wid);
    let s = &b.shapes[0];
    assert_eq!(s.kind, "table");
    assert_eq!(
        s.text,
        "students\nid uuid PK\nteacher_id uuid FK \u{2192} teachers.id"
    );
    assert_eq!(s.size[1], 36.0 + 2.0 * 28.0, "a row for each column");
    assert!(h.has("Shape students"));

    // a double click on a column types in that column; emptied, Backspace
    // takes it out
    let at = on_screen(&h, row_point(s, 2));
    double_click(&mut h, at);
    assert_eq!(h.app.sweep.wb.row, 2);
    h.key(egui::Key::Backspace);
    h.key(egui::Key::Backspace);
    h.key(egui::Key::Escape);
    let s = board_of(&h, wid).shapes[0].clone();
    assert_eq!(s.text, "students\nid uuid PK");
    assert_eq!(s.size[1], 36.0 + 28.0);
}

/// The + under a picked table adds a column at its end, ready to type in;
/// its other +s still add a table joined to it.
#[test]
fn the_plus_under_a_table_adds_a_column() {
    let mut h = Ui1::new();
    let wid = template_board(&mut h, "Database Diagram");
    h.click("Shape teams");
    assert!(h.has("Add column") && !h.has("Add shape below"));
    h.click("Add column");
    h.type_text("owner_id bigint FK");
    h.key(egui::Key::Escape);
    let b = board_of(&h, wid);
    let t = table(&b, "teams");
    assert!(t.text.ends_with("\nowner_id bigint FK"), "{:?}", t.text);
    assert_eq!(t.size[1], 36.0 + 4.0 * 28.0);
}

/// The database template joins a member's team and user columns to the
/// teams' and users' ids, many to one, each line meeting its tables at the
/// columns' rows. The Line tool does the same from column to column.
#[test]
fn lines_join_table_columns_many_to_one() {
    let mut h = Ui1::new();
    let wid = template_board(&mut h, "Database Diagram");
    let b = board_of(&h, wid);
    let members = table(&b, "team_members").clone();
    let teams = table(&b, "teams").clone();
    let users = table(&b, "users").clone();
    assert_eq!(b.lines.len(), 2);
    let to_teams = &b.lines[0];
    assert_eq!((to_teams.from, to_teams.from_row), (members.id, 2));
    assert_eq!((to_teams.to, to_teams.to_row), (teams.id, 1));
    assert_eq!(
        (to_teams.start.as_str(), to_teams.end.as_str()),
        ("many", "one")
    );
    let path = line_path(to_teams, &b.shapes);
    assert_eq!(
        path[0].x,
        members.pos[0] + members.size[0],
        "its right side"
    );
    assert_eq!(path[0].y, row_point(&members, 2)[1], "at team_id's row");
    let end = path[path.len() - 1];
    assert_eq!((end.x, end.y), (teams.pos[0], row_point(&teams, 1)[1]));

    // the Line tool from users.email to teams.name. The pointer rests on
    // the button first, as a hand does: in the one frame a pointer arrives,
    // the button's tooltip, not yet placed, can sit under it and take the
    // press
    let line = h.find("Line").unwrap();
    h.hover(line);
    h.click("Line");
    h.drag_by(
        on_screen(&h, row_point(&users, 2)),
        on_screen(&h, row_point(&teams, 2)),
    );
    let l = board_of(&h, wid).lines.last().unwrap().clone();
    assert_eq!(
        (l.from, l.from_row, l.to, l.to_row),
        (users.id, 2, teams.id, 2)
    );
    assert_eq!((l.start.as_str(), l.end.as_str()), ("many", "one"));
    assert!(!l.arrow);

    // and both tables as SQL, the member's columns referring to the others
    let sql = crate::app::more::board_sql_for_test(&board_of(&h, wid));
    assert!(sql.contains("team_id bigint REFERENCES teams(id)"), "{sql}");
    assert!(sql.contains("user_id bigint REFERENCES users(id)"), "{sql}");
    h.click("Select");
    h.click("Shape teams");
    h.click("Copy as SQL");
    assert!(h.app.toast.is_some(), "it says it was copied");
}

/// A picked line's bar sets how each end looks from a menu (a crow's foot,
/// an arrow), and writes words on it; a double click writes on it too.
/// "->" typed there becomes an arrow.
#[test]
fn a_line_gets_its_ends_and_words() {
    let mut h = Ui1::new();
    let wid = template_board(&mut h, "Flow Chart");
    let mid = on_screen(&h, [220.0, 152.0]);
    h.click_at(mid);
    let id = board_of(&h, wid).lines[0].id;
    assert_eq!(h.app.sweep.wb.sel, Some((wid, WbSel::Line(id))));
    h.click("End of line");
    h.click("Zero or many");
    let l = board_of(&h, wid).lines[0].clone();
    assert_eq!(l.end, "zero_many");
    assert!(!l.arrow, "the arrow gave way to the crow's foot");
    h.click("Start of line");
    h.click("One or many");
    assert_eq!(board_of(&h, wid).lines[0].start, "one_many");
    h.click("Undo");
    assert_eq!(board_of(&h, wid).lines[0].start, "");

    h.click("Line text");
    h.type_text("yes ->");
    h.key(egui::Key::Enter);
    assert_eq!(board_of(&h, wid).lines[0].text, "yes \u{2192}");
    assert!(!h.has("Line words"), "Enter ends the typing");
    // a double click on the other line writes on it
    let second = on_screen(&h, [430.0, 152.0]);
    double_click(&mut h, second);
    h.type_text("no");
    h.key(egui::Key::Escape);
    assert_eq!(board_of(&h, wid).lines[1].text, "no");
}

/// The Text tool writes words straight on the board; the box grows with
/// them. Left with no words it goes away. A double click on the empty
/// board writes words too.
#[test]
fn the_text_tool_writes_on_the_board() {
    let mut h = Ui1::new();
    let wid = board_with_notes(&mut h, &[]);
    h.hover(h.rect("Whiteboard canvas").center());
    h.click("Text");
    assert_eq!(h.app.sweep.wb.tool, WbTool::Text);
    h.click_at(on_screen(&h, [300.0, 200.0]));
    h.type_text("Students <-> Classes are joined by enrolments");
    h.key(egui::Key::Escape);
    let b = board_of(&h, wid);
    assert_eq!(b.shapes.len(), 1);
    let s = &b.shapes[0];
    assert_eq!(s.kind, "text");
    assert_eq!(s.text, "Students \u{2194} Classes are joined by enrolments");
    assert!(s.size[0] > 160.0, "it grew with its words: {:?}", s.size);

    h.click("Text");
    h.click_at(on_screen(&h, [300.0, 400.0]));
    h.key(egui::Key::Escape);
    assert_eq!(board_of(&h, wid).shapes.len(), 1, "an empty one goes");

    let at = on_screen(&h, [600.0, 400.0]);
    double_click(&mut h, at);
    h.type_text("Note");
    h.key(egui::Key::Escape);
    let b = board_of(&h, wid);
    assert_eq!(b.shapes.len(), 2);
    assert_eq!(b.shapes[1].text, "Note");
}

/// A drag over the empty board picks the shapes it touches and the lines
/// between them; a drag on one of them moves them all, and Undo takes the
/// move back in one step. The bar over them lines them up, and Delete
/// takes them all away.
#[test]
fn a_drag_picks_several_that_then_move_together() {
    let mut h = Ui1::new();
    let wid = template_board(&mut h, "Flow Chart");
    let before = board_of(&h, wid);
    h.drag_by(on_screen(&h, [20.0, 60.0]), on_screen(&h, [420.0, 230.0]));
    let start = shape(&before, "Start").id;
    let decision = shape(&before, "Decision?").id;
    let g = h.app.sweep.wb.group.clone().expect("several picked");
    assert_eq!(g.1, vec![start, decision]);
    assert_eq!(g.2, vec![before.lines[0].id], "the line between them");

    let at = h.rect("Shape Start").center();
    h.drag_by(at, at + vec2(0.0, 200.0));
    let b = board_of(&h, wid);
    for name in ["Start", "Decision?"] {
        assert_eq!(
            shape(&b, name).pos[1],
            shape(&before, name).pos[1] + 200.0,
            "{name} moved"
        );
    }
    assert_eq!(shape(&b, "Step").pos, shape(&before, "Step").pos);
    assert!(h.app.sweep.wb.group.is_some(), "still picked together");
    h.click("Undo");
    let b = board_of(&h, wid);
    assert_eq!(shape(&b, "Start").pos, shape(&before, "Start").pos);
    assert_eq!(shape(&b, "Decision?").pos, shape(&before, "Decision?").pos);

    h.click("Line up tops");
    let b = board_of(&h, wid);
    assert_eq!(shape(&b, "Start").pos[1], shape(&b, "Decision?").pos[1]);
    h.key(egui::Key::Delete);
    let b = board_of(&h, wid);
    assert_eq!((b.shapes.len(), b.lines.len()), (1, 0));
}

/// Copy and Paste: what is picked goes on the clipboard and comes back as
/// new shapes and lines where the pointer is, picked; words pasted become
/// a label. Select all picks everything.
#[test]
fn copied_shapes_paste_where_the_pointer_is() {
    let mut h = Ui1::new();
    let wid = template_board(&mut h, "Flow Chart");
    h.key_with(egui::Key::A, egui::Modifiers::COMMAND);
    let g = h.app.sweep.wb.group.clone().expect("all picked");
    assert_eq!((g.1.len(), g.2.len()), (3, 2));
    let b = board_of(&h, wid);
    let text = crate::app::more::clip_text_for_test(&b, &g.1[..2], &[]);
    // what Copy puts on the clipboard (the test can't read it back)
    h.frame(vec![egui::Event::Copy]);
    let at = on_screen(&h, [400.0, 500.0]);
    h.hover(at);
    h.frame(vec![egui::Event::Paste(text)]);
    h.settle();
    let after = board_of(&h, wid);
    assert_eq!(after.shapes.len(), 5);
    assert_eq!(after.lines.len(), 3, "the line between the two came along");
    let new_line = after.lines.last().unwrap();
    let new_ids: Vec<u64> = after.shapes[3..].iter().map(|s| s.id).collect();
    assert_eq!(
        vec![new_line.from, new_line.to],
        new_ids,
        "tied to the copies"
    );
    let g = h.app.sweep.wb.group.clone().expect("the copies are picked");
    assert_eq!(g.1, new_ids);
    // their middle at the pointer
    let bb = after.shapes[3..].iter().fold(Rect::NOTHING, |r, s| {
        r.union(Rect::from_min_size(
            pos2(s.pos[0], s.pos[1]),
            vec2(s.size[0], s.size[1]),
        ))
    });
    assert!((bb.center() - pos2(400.0, 500.0)).length() < 1.0);

    h.frame(vec![egui::Event::Paste("Plain words".into())]);
    h.settle();
    let after = board_of(&h, wid);
    assert_eq!(after.shapes.last().unwrap().text, "Plain words");
    assert_eq!(after.shapes.last().unwrap().kind, "text");
}

/// A dragged shape lines up with the others near it, a dashed line showing
/// where; the + on a picked shape dragged onto another shape joins them.
#[test]
fn a_dragged_shape_lines_up_and_a_plus_dragged_joins() {
    let mut h = Ui1::new();
    let wid = template_board(&mut h, "Flow Chart");
    let before = board_of(&h, wid);
    let step = shape(&before, "Step").clone();
    let at = h.rect("Shape Step").center();
    h.drag_by(at, at + vec2(100.0, 4.0));
    let moved = shape(&board_of(&h, wid), "Step").pos;
    assert_eq!(
        moved,
        [step.pos[0] + 100.0, step.pos[1]],
        "4 off: it snapped"
    );

    h.click("Shape Start");
    let plus = h.rect("Add shape right").center();
    let to = h.rect("Shape Step").center();
    h.drag_by(plus, to);
    let b = board_of(&h, wid);
    assert_eq!(b.shapes.len(), 3, "no new shape");
    let l = b.lines.last().unwrap();
    assert_eq!(
        (l.from, l.to),
        (shape(&b, "Start").id, shape(&b, "Step").id)
    );
    // dragged to the empty board, it adds a shape there
    h.click("Shape Start");
    let plus = h.rect("Add shape below").center();
    h.drag_by(plus, on_screen(&h, [115.0, 500.0]));
    let b = board_of(&h, wid);
    assert_eq!(b.shapes.len(), 4);
    let new = b.shapes.last().unwrap();
    assert!((new.pos[1] + new.size[1] / 2.0 - 500.0).abs() < 1.0);
}

/// A picked shape's words line up left, centre or right from its bar.
#[test]
fn a_shape_text_is_aligned_from_its_bar() {
    let mut h = Ui1::new();
    let wid = template_board(&mut h, "Flow Chart");
    h.click("Shape Step");
    h.click("Align text left");
    assert_eq!(shape(&board_of(&h, wid), "Step").align, "left");
    h.click("Align text right");
    assert_eq!(shape(&board_of(&h, wid), "Step").align, "right");
    h.click("Align text centre");
    assert_eq!(shape(&board_of(&h, wid), "Step").align, "");
}

/// A shape keeps its size when it is dragged by a point near its corner
/// (inside it): the corner handle only takes a drag that starts on it.
#[test]
fn a_picked_shape_keeps_its_size_when_dragged_near_a_corner() {
    let mut h = Ui1::new();
    let wid = template_board(&mut h, "Flow Chart");
    h.click("Shape Step");
    let before = shape(&board_of(&h, wid), "Step").clone();
    let r = h.rect("Shape Step");
    for from in [
        r.left_top() + vec2(7.0, 7.0),
        r.right_bottom() - vec2(7.0, 7.0),
        r.center_top() + vec2(0.0, 3.0),
    ] {
        h.drag_by(from, from + vec2(60.0, 30.0));
        let s = shape(&board_of(&h, wid), "Step").clone();
        assert_eq!(s.size, before.size, "dragged from {from:?}");
        h.click("Undo");
    }
}

/// A picture of a database diagram, for looking at by eye:
/// `WB_SHOT=<file.png> cargo test --bin workboard wb_erd_picture -- --ignored`.
#[test]
#[ignore = "writes a picture to look at; run by hand"]
fn wb_erd_picture() {
    let out = std::env::var("WB_SHOT").unwrap_or_else(|_| "wb_erd.png".into());
    let mut h = Ui1::real(1400.0, 900.0, Data::seed());
    let wid = template_board(&mut h, "Database Diagram");
    // a line with words and crow's feet on both ends, and a label
    h.app
        .data
        .extra
        .whiteboards
        .iter_mut()
        .find(|w| w.id == wid)
        .unwrap()
        .lines[1]
        .text = "belongs to".into();
    h.click("Text");
    h.click_at(on_screen(&h, [380.0, 300.0]));
    h.type_text("Students <-> Classes");
    h.key(egui::Key::Escape);
    h.click("Shape users");
    h.settle();
    let c = super::layout_audit::Canvas::paint(&h);
    c.save(std::path::Path::new(&out), &[], h.ppp);
}
