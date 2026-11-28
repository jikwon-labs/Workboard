// Database diagrams on a whiteboard: the table shape (a name over a row for
// each column), the ends a line can have (an arrow, or a crow's foot that
// says "one" or "many"), a table copied out as SQL, and the small helpers
// the board's text shares (typing "->" makes an arrow).
//
// A table keeps its columns as plain lines of its shape's `text`: the first
// line is the table's name, each line after it a column written as people
// write one on paper ("id bigint PK", "team_id bigint FK -> teams.id").
// An app from before tables draws it as a box of those lines, and keeps it.

use super::*;
use egui::Pos2;

/// Height of a table's name band and of each column row, on the board.
pub(crate) const TABLE_HEAD: f32 = 36.0;
pub(crate) const TABLE_ROW: f32 = 28.0;
/// Width of a new table.
pub(crate) const TABLE_W: f32 = 240.0;
/// What a table put down with the Shape tool starts with.
pub(crate) const NEW_TABLE: &str = "table_name\nid bigint PK";

/// The ends a line can have: (saved key, name). The empty key is a plain
/// end.
pub(crate) const ENDS: [(&str, &str); 8] = [
    ("", "None"),
    ("arrow", "Arrow"),
    ("one", "One"),
    ("only_one", "Only one"),
    ("zero_one", "Zero or one"),
    ("many", "Many"),
    ("one_many", "One or many"),
    ("zero_many", "Zero or many"),
];

/// The `ENDS` key a saved string stands for ("" for one this app doesn't
/// know).
pub(crate) fn end_key(s: &str) -> &'static str {
    ENDS.iter().find(|e| e.0 == s).map_or("", |e| e.0)
}

/// What the `b` end of `l` looks like: its own end, else the arrow older
/// apps draw.
pub(crate) fn end_of(l: &WbLine) -> &str {
    if !l.end.is_empty() {
        &l.end
    } else if l.arrow {
        "arrow"
    } else {
        ""
    }
}

/// A table's columns: the lines of its text after the first.
pub(crate) fn table_columns(text: &str) -> Vec<&str> {
    text.split('\n').skip(1).collect()
}

/// A table's name: its text's first line.
pub(crate) fn table_name(text: &str) -> &str {
    text.split('\n').next().unwrap_or("")
}

/// How tall a table with `text` is on the board: its name band and a row
/// for each column (one empty row when it has none).
pub(crate) fn table_height(text: &str) -> f32 {
    TABLE_HEAD + table_columns(text).len().max(1) as f32 * TABLE_ROW
}

/// The middle of column row `row` (1 = the first column) of table `r` on
/// the board, up and down; None past its last column.
pub(crate) fn row_mid_y(s: &WbShape, row: u32) -> Option<f32> {
    let n = table_columns(&s.text).len() as u32;
    (s.shape_kind() == ShapeKind::Table && row >= 1 && row <= n)
        .then(|| s.pos[1] + TABLE_HEAD + (row as f32 - 0.5) * TABLE_ROW)
}

/// The column row of table `s` at board point `at` (1 = first column), or
/// 0 on its name band, off it, or for any other shape.
pub(crate) fn row_at(s: &WbShape, at: Pos2) -> u32 {
    if s.shape_kind() != ShapeKind::Table {
        return 0;
    }
    let y = at.y - s.pos[1] - TABLE_HEAD;
    let n = table_columns(&s.text).len() as u32;
    if y < 0.0 || at.x < s.pos[0] || at.x > s.pos[0] + s.size[0] {
        return 0;
    }
    let row = (y / TABLE_ROW) as u32 + 1;
    if row <= n {
        row
    } else {
        0
    }
}

/// What a column line says: its name, the rest (type, notes), and its keys.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Column {
    pub name: String,
    /// Everything after the name but the key words, as written.
    pub rest: String,
    /// The SQL type: the rest up to a reference.
    pub kind: String,
    pub pk: bool,
    pub fk: bool,
    pub unique: bool,
    pub not_null: bool,
    /// "teams.id" from "-> teams.id" (or "→ teams.id").
    pub refers: Option<(String, String)>,
}

/// Reads a column line ("team_id bigint FK -> teams.id").
pub(crate) fn parse_column(line: &str) -> Column {
    let line = line.replace("->", " \u{2192} ");
    let mut words = line.split_whitespace();
    let mut c = Column {
        name: words.next().unwrap_or("").to_string(),
        ..Default::default()
    };
    let mut rest = vec![];
    let mut kind = vec![];
    let mut after_arrow = false;
    for w in words {
        let bare = w.trim_matches(|ch: char| ch == '(' || ch == ')' || ch == ',');
        match bare.to_ascii_uppercase().as_str() {
            "PK" => c.pk = true,
            "FK" => c.fk = true,
            "UK" | "UQ" | "UNIQUE" => c.unique = true,
            "NN" => c.not_null = true,
            _ => {
                rest.push(w);
                if w == "\u{2192}" {
                    after_arrow = true;
                } else if after_arrow {
                    if c.refers.is_none() {
                        let (t, col) = bare.split_once('.').unwrap_or((bare, "id"));
                        c.refers = Some((t.to_string(), col.to_string()));
                    }
                } else {
                    kind.push(w);
                }
            }
        }
    }
    c.rest = rest.join(" ");
    c.kind = kind.join(" ");
    c
}

/// A table as SQL. Lines on the board from one of its rows to a row of
/// another table (in either direction) make that column refer to the other.
pub(crate) fn table_sql(wb: &Whiteboard, s: &WbShape) -> String {
    let name = table_name(&s.text).trim();
    let cols: Vec<Column> = table_columns(&s.text)
        .iter()
        .map(|l| parse_column(l))
        .filter(|c| !c.name.is_empty())
        .collect();
    // a line from row k here to a row of another table
    let joined = |k: usize| {
        let row = k as u32 + 1;
        wb.lines.iter().find_map(|l| {
            let (other, orow) = if l.from == s.id && l.from_row == row {
                (l.to, l.to_row)
            } else if l.to == s.id && l.to_row == row {
                (l.from, l.from_row)
            } else {
                return None;
            };
            let o = wb.shapes.iter().find(|x| x.id == other && x.id != s.id)?;
            let ocol = table_columns(&o.text)
                .get(orow.checked_sub(1)? as usize)
                .map(|l| parse_column(l).name)?;
            Some((table_name(&o.text).trim().to_string(), ocol))
        })
    };
    let pks: Vec<&str> = cols
        .iter()
        .filter(|c| c.pk)
        .map(|c| c.name.as_str())
        .collect();
    let mut out = vec![];
    for (k, c) in cols.iter().enumerate() {
        let mut def = format!(
            "  {} {}",
            c.name,
            if c.kind.is_empty() { "text" } else { &c.kind }
        );
        if c.pk && pks.len() == 1 {
            def.push_str(" PRIMARY KEY");
        }
        if c.unique {
            def.push_str(" UNIQUE");
        }
        if c.not_null {
            def.push_str(" NOT NULL");
        }
        // a line here only when it isn't the column's own primary key
        // pointing out (the other end refers to it)
        let refers = c
            .refers
            .clone()
            .or_else(|| joined(k).filter(|_| c.fk || !c.pk));
        if let Some((t, col)) = refers {
            def.push_str(&format!(" REFERENCES {}({})", t, col));
        }
        out.push(def);
    }
    if pks.len() > 1 {
        out.push(format!("  PRIMARY KEY ({})", pks.join(", ")));
    }
    format!(
        "CREATE TABLE {} (\n{}\n);",
        if name.is_empty() { "table_name" } else { name },
        out.join(",\n")
    )
}

/// Every table on the board as SQL, top to bottom and left to right.
pub(crate) fn board_sql(wb: &Whiteboard) -> String {
    let mut tables: Vec<&WbShape> = wb
        .shapes
        .iter()
        .filter(|s| s.shape_kind() == ShapeKind::Table)
        .collect();
    tables.sort_by(|a, b| {
        (a.pos[1], a.pos[0])
            .partial_cmp(&(b.pos[1], b.pos[0]))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    tables
        .iter()
        .map(|s| table_sql(wb, s))
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// Turns "->", "<-" and "<->" just typed into arrows. Returns where each
/// change was (char index) and how many chars it took out, for the caret.
pub(crate) fn arrows_in(text: &mut String) -> Vec<(usize, usize)> {
    // the longest first; "<-" becomes an arrow at once, so "<->" is typed
    // as "←" and then ">"
    const SWAPS: [(&str, &str); 5] = [
        ("<->", "\u{2194}"),
        ("\u{2190}>", "\u{2194}"),
        ("<\u{2192}", "\u{2194}"),
        ("->", "\u{2192}"),
        ("<-", "\u{2190}"),
    ];
    let mut done = vec![];
    'again: loop {
        for (from, to) in SWAPS {
            if let Some(b) = text.find(from) {
                let at = text[..b].chars().count();
                text.replace_range(b..b + from.len(), to);
                done.push((at, from.chars().count() - to.chars().count()));
                continue 'again;
            }
        }
        return done;
    }
}

/// `arrows_in` for the text box `id`: its caret stays after what was
/// typed. Returns true when the text changed.
pub(crate) fn type_arrows(ctx: &egui::Context, id: egui::Id, text: &mut String) -> bool {
    let done = arrows_in(text);
    if done.is_empty() {
        return false;
    }
    if let Some(mut st) = egui::TextEdit::load_state(ctx, id) {
        let shift = |i: usize| {
            let gone: usize = done.iter().filter(|(at, _)| *at < i).map(|(_, n)| n).sum();
            egui::text::CCursor::new(i.saturating_sub(gone))
        };
        if let Some(r) = st.cursor.char_range() {
            st.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                shift(r.secondary.index),
                shift(r.primary.index),
            )));
            st.store(ctx, id);
        }
    }
    ctx.request_repaint();
    true
}

/// Draws a table's frame, name band and row lines in `r` (on screen),
/// lines `w` wide; its words are drawn by `paint_table_text`.
pub(crate) fn paint_table_body(p: &egui::Painter, t: &Theme, s: &WbShape, r: Rect, w: f32) {
    let col = ink(t, s.color);
    let k = r.height() / table_height(&s.text);
    let rad = (6.0 * k).min(8.0);
    let body = if s.filled { mix(t.bg, col, 0.12) } else { t.bg };
    p.rect_filled(r, rad, body);
    let head = Rect::from_min_size(r.min, vec2(r.width(), TABLE_HEAD * k));
    p.rect_filled(
        head,
        egui::CornerRadius {
            nw: rad as u8,
            ne: rad as u8,
            sw: 0,
            se: 0,
        },
        mix(t.bg, col, if s.filled { 0.45 } else { 0.28 }),
    );
    p.hline(r.x_range(), head.bottom(), Stroke::new(w, col));
    let n = table_columns(&s.text).len();
    for i in 1..n {
        let y = head.bottom() + i as f32 * TABLE_ROW * k;
        p.hline(
            r.left() + 1.0..=r.right() - 1.0,
            y,
            Stroke::new(1.0_f32, mix(t.bg, col, 0.25)),
        );
    }
    p.rect_stroke(r, rad, Stroke::new(w, col), egui::StrokeKind::Middle);
}

/// The screen rect of row `row` of a table drawn in `r` (0 = its name band).
pub(crate) fn table_row_rect(s: &WbShape, r: Rect, row: usize) -> Rect {
    let k = r.height() / table_height(&s.text);
    if row == 0 {
        Rect::from_min_size(r.min, vec2(r.width(), TABLE_HEAD * k))
    } else {
        Rect::from_min_size(
            r.min + vec2(0.0, (TABLE_HEAD + (row - 1) as f32 * TABLE_ROW) * k),
            vec2(r.width(), TABLE_ROW * k),
        )
    }
}

/// The table's words: its name in the band, each column's key badge, name
/// and type. `skip` is a row being typed in (its text box draws it).
pub(crate) fn paint_table_text(
    p: &egui::Painter,
    ctx: &egui::Context,
    t: &Theme,
    s: &WbShape,
    r: Rect,
    z: f32,
    skip: Option<usize>,
) {
    let p = p.with_clip_rect(p.clip_rect().intersect(r));
    let pad = 10.0 * z;
    if skip != Some(0) {
        let head = table_row_rect(s, r, 0);
        let name = table_name(&s.text);
        let g = p.layout_no_wrap(
            name.to_string(),
            crate::app::bold_font(ctx, 14.0 * z),
            t.text,
        );
        p.galley(
            pos2(head.left() + pad, head.center().y - g.size().y / 2.0),
            g,
            t.text,
        );
    }
    for (i, line) in table_columns(&s.text).iter().enumerate() {
        if skip == Some(i + 1) {
            continue;
        }
        let row = table_row_rect(s, r, i + 1);
        let c = parse_column(line);
        let mut x = row.left() + pad;
        // the key badge: PK before FK before UK
        let badge = if c.pk {
            Some(("PK", Color32::from_rgb(0xd9, 0x8e, 0x04)))
        } else if c.fk {
            Some(("FK", Color32::from_rgb(0x1f, 0x7a, 0xe0)))
        } else if c.unique {
            Some(("UK", Color32::from_rgb(0x7a, 0x5a, 0xf8)))
        } else {
            None
        };
        let badge_w = 24.0 * z;
        if let Some((label, col)) = badge {
            let g = p.layout_no_wrap(label.to_string(), crate::app::bold_font(ctx, 10.0 * z), col);
            let br = Rect::from_center_size(
                pos2(x + badge_w / 2.0 - 2.0 * z, row.center().y),
                vec2(badge_w - 4.0 * z, 16.0 * z),
            );
            p.rect_filled(br, 4.0 * z, col.gamma_multiply(0.16));
            p.galley(br.center() - g.size() / 2.0, g, col);
        }
        x += badge_w + 2.0 * z;
        let font = if c.pk {
            crate::app::bold_font(ctx, 13.0 * z)
        } else {
            FontId::proportional(13.0 * z)
        };
        let ng = p.layout_no_wrap(c.name.clone(), font, t.text);
        let name_end = x + ng.size().x;
        p.galley(pos2(x, row.center().y - ng.size().y / 2.0), ng, t.text);
        if !c.rest.is_empty() {
            let tg = p.layout_no_wrap(c.rest.clone(), FontId::proportional(12.0 * z), t.text2);
            // at the right edge, or after the name when there is no room
            let tx = (row.right() - pad - tg.size().x).max(name_end + 8.0 * z);
            p.galley(pos2(tx, row.center().y - tg.size().y / 2.0), tg, t.text2);
        }
    }
}

/// A small picture of a line end, pointing right, for the end menus.
pub(crate) fn paint_end_icon(
    p: &egui::Painter,
    key: &str,
    c: Pos2,
    col: Color32,
    bg: Color32,
    flip: bool,
) {
    let dir = if flip {
        vec2(-1.0, 0.0)
    } else {
        vec2(1.0, 0.0)
    };
    let tip = c + dir * 9.0;
    let tail = c - dir * 9.0;
    let w = 1.5;
    let back = paint_end(p, key, tip, dir, w, col, bg);
    p.line_segment([tail, back], Stroke::new(w, col));
}

/// Draws end `key` at `tip`, the line coming in along `dir` (a unit
/// vector pointing at the tip), `w` wide. Returns where the line itself
/// should stop (short of an arrow head).
pub(crate) fn paint_end(
    p: &egui::Painter,
    key: &str,
    tip: Pos2,
    dir: egui::Vec2,
    w: f32,
    col: Color32,
    bg: Color32,
) -> Pos2 {
    let st = Stroke::new(w, col);
    let s = (w * 5.0).max(10.0);
    let n = vec2(-dir.y, dir.x);
    let bar = |at: f32| {
        let m = tip - dir * at;
        p.line_segment([m + n * s * 0.5, m - n * s * 0.5], st);
    };
    let ring = |at: f32| {
        let m = tip - dir * at;
        p.circle_filled(m, s * 0.3, bg);
        p.circle_stroke(m, s * 0.3, st);
    };
    let crow = || {
        let root = tip - dir * s;
        p.line_segment([root, tip + n * s * 0.55], st);
        p.line_segment([root, tip - n * s * 0.55], st);
    };
    match key {
        "arrow" => {
            let head = (w * 4.0).max(7.0);
            let side = n * head * 0.5;
            let base = tip - dir * head;
            p.add(egui::Shape::convex_polygon(
                vec![tip, base + side, base - side],
                col,
                Stroke::NONE,
            ));
            return tip - dir * head * 0.8;
        }
        "one" => bar(s * 0.6),
        "only_one" => {
            bar(s * 0.45);
            bar(s * 0.9);
        }
        "zero_one" => {
            bar(s * 0.45);
            ring(s * 1.15);
        }
        "many" => crow(),
        "one_many" => {
            crow();
            bar(s * 1.2);
        }
        "zero_many" => {
            crow();
            ring(s * 1.5);
        }
        _ => {}
    }
    tip
}

/// The point halfway along `pts`, for a line's words.
pub(crate) fn path_middle(pts: &[Pos2]) -> Pos2 {
    let total: f32 = pts.windows(2).map(|w| (w[1] - w[0]).length()).sum();
    let mut left = total / 2.0;
    for w in pts.windows(2) {
        let len = (w[1] - w[0]).length();
        if len >= left && len > 0.0 {
            return w[0] + (w[1] - w[0]) * (left / len);
        }
        left -= len;
    }
    pts.first().copied().unwrap_or(Pos2::ZERO)
}

/// What Copy puts on the clipboard for shapes and lines: this first line,
/// then them as JSON. Paste on a board knows it; anywhere else it is text.
pub(crate) const CLIP_HEAD: &str = "workboard/whiteboard-items\n";

#[derive(serde::Serialize, serde::Deserialize, Default)]
pub(crate) struct Clip {
    #[serde(default)]
    pub shapes: Vec<WbShape>,
    #[serde(default)]
    pub lines: Vec<WbLine>,
}

/// Shapes and lines of `wb` as clipboard text: the shapes with these ids
/// and the lines picked or joining two of them. A picked line whose shape
/// isn't copied keeps that end where it is now, loose.
pub(crate) fn clip_text(wb: &Whiteboard, shapes: &[u64], lines: &[u64]) -> String {
    let mut clip = Clip::default();
    for s in &wb.shapes {
        if shapes.contains(&s.id) {
            clip.shapes.push(s.clone());
        }
    }
    for l in &wb.lines {
        let both = shapes.contains(&l.from) && shapes.contains(&l.to);
        if !(both || lines.contains(&l.id)) {
            continue;
        }
        let mut c = l.clone();
        let path = super::wb_shapes::line_path(l, &wb.shapes);
        if !shapes.contains(&c.from) {
            let q = path[0];
            c.from = 0;
            c.from_row = 0;
            c.a = [q.x, q.y];
        }
        if !shapes.contains(&c.to) {
            let q = path[path.len() - 1];
            c.to = 0;
            c.to_row = 0;
            c.b = [q.x, q.y];
        }
        clip.lines.push(c);
    }
    format!(
        "{}{}",
        CLIP_HEAD,
        serde_json::to_string(&clip).unwrap_or_default()
    )
}

/// The shapes and lines in clipboard text from `clip_text`.
pub(crate) fn read_clip(text: &str) -> Option<Clip> {
    let body = text.strip_prefix(CLIP_HEAD)?;
    serde_json::from_str(body).ok()
}

/// Where the items of `clip` sit on the board, all together.
pub(crate) fn clip_bounds(clip: &Clip) -> Rect {
    let mut bb = Rect::NOTHING;
    for s in &clip.shapes {
        bb = bb.union(super::wb_shapes::shape_rect(s));
    }
    for l in &clip.lines {
        if l.from == 0 {
            bb.extend_with(pos2(l.a[0], l.a[1]));
        }
        if l.to == 0 {
            bb.extend_with(pos2(l.b[0], l.b[1]));
        }
    }
    bb
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_arrows_become_arrow_marks() {
        let mut s = "FK ->".to_string();
        assert_eq!(arrows_in(&mut s), vec![(3, 1)]);
        assert_eq!(s, "FK \u{2192}");
        let mut s = "a <- b".to_string();
        arrows_in(&mut s);
        assert_eq!(s, "a \u{2190} b");
        let mut s = "a <-> b".to_string();
        arrows_in(&mut s);
        assert_eq!(s, "a \u{2194} b");
        // typed one key at a time: "<-" turns first, then ">" joins it
        let mut s = "a \u{2190}>".to_string();
        arrows_in(&mut s);
        assert_eq!(s, "a \u{2194}");
        let mut s = "no arrows - here > there".to_string();
        assert!(arrows_in(&mut s).is_empty());
    }

    #[test]
    fn a_column_line_reads_its_name_type_and_keys() {
        let c = parse_column("team_id bigint FK -> teams.id");
        assert_eq!(c.name, "team_id");
        assert_eq!(c.kind, "bigint");
        assert!(c.fk && !c.pk);
        assert_eq!(c.refers, Some(("teams".into(), "id".into())));
        let c = parse_column("id uuid PK");
        assert!(c.pk);
        assert_eq!(c.rest, "uuid");
        let c = parse_column("email varchar(255) UK NN");
        assert!(c.unique && c.not_null);
        assert_eq!(c.kind, "varchar(255)");
        let c = parse_column("\u{AC15}\u{C0AC}_id (FK \u{2192} \u{AC15}\u{C0AC})");
        assert!(c.fk);
        assert_eq!(c.refers.unwrap().0, "\u{AC15}\u{C0AC}");
    }

    #[test]
    fn a_table_is_written_as_sql_with_its_joined_columns() {
        let teams = WbShape {
            id: 1,
            kind: "table".into(),
            text: "teams\nid bigint PK\nname text NN".into(),
            pos: [400.0, 0.0],
            size: [240.0, 92.0],
            ..Default::default()
        };
        let members = WbShape {
            id: 2,
            kind: "table".into(),
            text: "team_members\nuser_id bigint PK\nteam_id bigint PK FK\nrole".into(),
            size: [240.0, 120.0],
            ..Default::default()
        };
        let wb = Whiteboard {
            shapes: vec![teams.clone(), members.clone()],
            lines: vec![WbLine {
                id: 3,
                from: 2,
                from_row: 2,
                to: 1,
                to_row: 1,
                ..Default::default()
            }],
            ..Default::default()
        };
        assert_eq!(
            table_sql(&wb, &members),
            "CREATE TABLE team_members (\n  user_id bigint,\n  team_id bigint REFERENCES teams(id),\n  role text,\n  PRIMARY KEY (user_id, team_id)\n);"
        );
        assert_eq!(
            table_sql(&wb, &teams),
            "CREATE TABLE teams (\n  id bigint PRIMARY KEY,\n  name text NOT NULL\n);",
            "the primary key end of a line refers to nothing"
        );
        let all = board_sql(&wb);
        assert!(all.starts_with("CREATE TABLE team_members"), "top first");
    }

    #[test]
    fn rows_of_a_table_are_found_by_point() {
        let s = WbShape {
            kind: "table".into(),
            text: "t\na\nb".into(),
            pos: [0.0, 0.0],
            size: [200.0, table_height("t\na\nb")],
            ..Default::default()
        };
        assert_eq!(row_at(&s, pos2(10.0, 10.0)), 0, "the name band");
        assert_eq!(row_at(&s, pos2(10.0, TABLE_HEAD + 5.0)), 1);
        assert_eq!(row_at(&s, pos2(10.0, TABLE_HEAD + TABLE_ROW + 5.0)), 2);
        assert_eq!(row_mid_y(&s, 2), Some(TABLE_HEAD + TABLE_ROW * 1.5));
        assert_eq!(row_mid_y(&s, 3), None);
    }

    #[test]
    fn copied_items_read_back() {
        let wb = Whiteboard {
            shapes: vec![
                WbShape {
                    id: 1,
                    kind: "rect".into(),
                    size: [100.0, 50.0],
                    text: "A".into(),
                    ..Default::default()
                },
                WbShape {
                    id: 2,
                    kind: "rect".into(),
                    pos: [300.0, 0.0],
                    size: [100.0, 50.0],
                    ..Default::default()
                },
            ],
            lines: vec![WbLine {
                id: 9,
                from: 1,
                to: 2,
                ..Default::default()
            }],
            ..Default::default()
        };
        let c = read_clip(&clip_text(&wb, &[1], &[9])).unwrap();
        assert_eq!(c.shapes.len(), 1);
        assert_eq!((c.lines[0].from, c.lines[0].to), (1, 0), "loose at 2");
        assert_eq!(c.lines[0].b, [300.0, 25.0]);
        assert!(read_clip("plain words").is_none());
    }
}
