// Hancom Office (한글) documents, read for the file preview: paragraphs,
// outline (개요), numbered and bulleted paragraphs as list items by their
// level, and tables. Headers, footers and notes are left out.
//
//   .hwpx   a zip of XML (OWPML): Contents/header.xml has the paragraph shapes,
//           Contents/section0.xml, section1.xml... the text
//   .hwp    HWP 5: a Compound File (the format of old Office files) whose
//           DocInfo stream has the paragraph shapes and BodyText/Section0... the text,
//           each a list of records, usually deflated
//
// A document with a password, or one saved for distribution (배포용, its
// text encrypted), can't be read; the preview says so.

use super::{attr, local, open_zip, part, tidy_gaps, tokens, Block, Tok, MAX_PART};
use std::collections::HashMap;
use std::io::Read;
use std::path::Path;

// ------------------------------------------------------------------ .hwpx

pub(super) fn read_hwpx(path: &Path) -> Result<Vec<Block>, String> {
    let mut zip = open_zip(path)?;
    let mut sections: Vec<(u32, String)> = zip
        .file_names()
        .filter_map(|n| {
            let n = n.ok()?;
            let i = n
                .strip_prefix("Contents/section")?
                .strip_suffix(".xml")?
                .parse()
                .ok()?;
            Some((i, n.to_string()))
        })
        .collect();
    if sections.is_empty() {
        return Err("This file is damaged or isn't what its name says.".into());
    }
    sections.sort();
    let lists = part(&mut zip, "Contents/header.xml")
        .map(|x| hwpx_lists(&x))
        .unwrap_or_default();
    let mut out = vec![];
    for (_, name) in sections {
        if let Some(xml) = part(&mut zip, &name) {
            out.extend(hwpx_blocks(&xml, &lists));
        }
    }
    Ok(tidy_gaps(out))
}

/// Paragraph shape id -> list level, for the shapes that make an outline
/// (개요), numbered or bulleted paragraph (`<hh:paraPr>` with a
/// `<hh:heading>` whose type isn't NONE).
fn hwpx_lists(xml: &str) -> HashMap<String, u8> {
    let mut out = HashMap::new();
    let mut id: Option<String> = None;
    for t in tokens(xml) {
        if let Tok::Open { name, attrs, .. } = t {
            match local(name) {
                "paraPr" => id = attr(&attrs, "id").map(str::to_string),
                "heading" if attr(&attrs, "type").is_some_and(|t| t != "NONE") => {
                    let level = attr(&attrs, "level")
                        .and_then(|l| l.parse().ok())
                        .unwrap_or(0);
                    if let Some(id) = id.take() {
                        out.insert(id, level);
                    }
                }
                _ => {}
            }
        }
    }
    out
}

/// A table being read: its rows.
struct OpenTable {
    rows: Vec<Vec<String>>,
}

/// A paragraph being read and where it goes: `cell` cells deep (0: the
/// body), its list level; `holds` a table, picture or control, so it isn't
/// an empty line when it has no text.
struct OpenPara {
    text: String,
    cell: usize,
    list: Option<u8>,
    holds: bool,
}

/// What a paragraph can hold in place of text.
const HELD: [&str; 14] = [
    "tbl",
    "ctrl",
    "pic",
    "rect",
    "line",
    "ellipse",
    "arc",
    "polygon",
    "curve",
    "container",
    "equation",
    "ole",
    "textart",
    "chart",
];

fn hwpx_blocks(xml: &str, lists: &HashMap<String, u8>) -> Vec<Block> {
    let mut out = vec![];
    let mut paras: Vec<OpenPara> = vec![];
    let mut tables: Vec<OpenTable> = vec![];
    let mut cells: Vec<String> = vec![];
    let mut in_t = 0usize;
    // inside a header, footer, note or other control: not shown
    let mut skip = 0usize;
    for t in tokens(xml) {
        match t {
            Tok::Open { name, attrs, end } => {
                let n = local(name);
                if skip > 0 {
                    if n == "ctrl" && !end {
                        skip += 1;
                    }
                    continue;
                }
                if HELD.contains(&n) {
                    if let Some(p) = paras.last_mut() {
                        p.holds = true;
                    }
                }
                match n {
                    "ctrl" if !end => skip = 1,
                    "p" if !end => paras.push(OpenPara {
                        text: String::new(),
                        cell: cells.len(),
                        list: attr(&attrs, "paraPrIDRef").and_then(|s| lists.get(s).copied()),
                        holds: false,
                    }),
                    "p" if cells.is_empty() => out.push(Block::Para(String::new())),
                    "t" if !end => in_t += 1,
                    "tab" if in_t > 0 => push(&mut paras, "\t"),
                    "lineBreak" if in_t > 0 => push(&mut paras, "\n"),
                    "tbl" if !end => tables.push(OpenTable { rows: vec![] }),
                    "tr" if !end => {
                        if let Some(t) = tables.last_mut() {
                            t.rows.push(vec![]);
                        }
                    }
                    "tc" if !end => cells.push(String::new()),
                    _ => {}
                }
            }
            Tok::Close(name) => {
                let n = local(name);
                if skip > 0 {
                    if n == "ctrl" {
                        skip -= 1;
                    }
                    continue;
                }
                match n {
                    "t" => in_t = in_t.saturating_sub(1),
                    "p" => {
                        if let Some(p) = paras.pop() {
                            end_para(p, &mut cells, &mut out);
                        }
                    }
                    "tc" => {
                        let c = cells.pop().unwrap_or_default();
                        if let Some(row) = tables.last_mut().and_then(|t| t.rows.last_mut()) {
                            row.push(c);
                        }
                    }
                    "tbl" => {
                        if let Some(t) = tables.pop() {
                            end_table(t.rows, &mut cells, &mut out);
                        }
                    }
                    _ => {}
                }
            }
            Tok::Text(s) if in_t > 0 && skip == 0 => push(&mut paras, &s),
            _ => {}
        }
    }
    out
}

fn push(paras: &mut [OpenPara], s: &str) {
    if let Some(p) = paras.last_mut() {
        p.text.push_str(s);
    }
}

/// A paragraph read: into the cell it is in, else a list item or paragraph.
fn end_para(p: OpenPara, cells: &mut [String], out: &mut Vec<Block>) {
    let s = p.text.trim_end().to_string();
    if p.holds && s.trim().is_empty() {
        return;
    }
    if p.cell > 0 {
        if let Some(c) = cells.get_mut(p.cell - 1) {
            if !c.is_empty() && !s.is_empty() {
                c.push('\n');
            }
            c.push_str(&s);
        }
    } else if let Some(l) = p.list.filter(|_| !s.trim().is_empty()) {
        out.push(Block::Bullet(l.min(6), s.trim_start().to_string()));
    } else {
        out.push(Block::Para(s));
    }
}

/// A table read: shown, or as text in the cell of the table around it.
fn end_table(rows: Vec<Vec<String>>, cells: &mut [String], out: &mut Vec<Block>) {
    let rows: Vec<Vec<String>> = rows.into_iter().filter(|r| !r.is_empty()).collect();
    if rows.is_empty() {
        return;
    }
    if let Some(c) = cells.last_mut() {
        for r in rows {
            if !c.is_empty() {
                c.push('\n');
            }
            c.push_str(&r.join("\t"));
        }
    } else {
        out.push(Block::Table(rows));
    }
}

// ------------------------------------------------------------------ .hwp

const TAG_BEGIN: u16 = 0x10;
const TAG_PARA_SHAPE: u16 = TAG_BEGIN + 9;
const TAG_PARA_HEADER: u16 = TAG_BEGIN + 50;
const TAG_PARA_TEXT: u16 = TAG_BEGIN + 51;
const TAG_CTRL_HEADER: u16 = TAG_BEGIN + 55;
const TAG_LIST_HEADER: u16 = TAG_BEGIN + 56;
const TAG_TABLE: u16 = TAG_BEGIN + 61;

/// A control's id as HWP writes it: four letters, the first in the high byte.
const fn ctrl_id(s: &[u8; 4]) -> u32 {
    (s[0] as u32) << 24 | (s[1] as u32) << 16 | (s[2] as u32) << 8 | s[3] as u32
}
const CTRL_TABLE: u32 = ctrl_id(b"tbl ");
/// Controls whose text isn't the body's: header, footer, footnote, endnote,
/// hidden comment, memo.
const CTRL_SKIPPED: [u32; 6] = [
    ctrl_id(b"head"),
    ctrl_id(b"foot"),
    ctrl_id(b"fn  "),
    ctrl_id(b"en  "),
    ctrl_id(b"tcmt"),
    ctrl_id(b"memo"),
];

type Cfb = cfb::CompoundFile<std::fs::File>;

pub(super) fn read_hwp(path: &Path) -> Result<Vec<Block>, String> {
    let damaged = || "This file is damaged or isn't what its name says.".to_string();
    let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut cfb = cfb::CompoundFile::open(f).map_err(|_| damaged())?;
    let header = stream(&mut cfb, "/FileHeader", false).ok_or_else(damaged)?;
    if header.len() < 40 || !header.starts_with(b"HWP Document File") {
        return Err(damaged());
    }
    let props = u32::from_le_bytes([header[36], header[37], header[38], header[39]]);
    if props & 0b10 != 0 {
        return Err("This document has a password.".into());
    }
    if props & 0b100 != 0 {
        return Err("This document is for distribution: only Hancom Office opens it.".into());
    }
    let deflated = props & 1 != 0;
    let lists = stream(&mut cfb, "/DocInfo", deflated)
        .map(|d| hwp_lists(&d))
        .unwrap_or_default();
    let mut out = vec![];
    let mut any = false;
    for i in 0.. {
        let Some(body) = stream(&mut cfb, &format!("/BodyText/Section{}", i), deflated) else {
            break;
        };
        any = true;
        out.extend(hwp_blocks(&body, &lists));
    }
    if !any {
        return Err(damaged());
    }
    Ok(tidy_gaps(out))
}

/// A stream's bytes (unpacked when `deflated`), at most MAX_PART of them.
fn stream(cfb: &mut Cfb, name: &str, deflated: bool) -> Option<Vec<u8>> {
    let s = cfb.open_stream(name).ok()?;
    let mut out = vec![];
    if deflated {
        flate2::read::DeflateDecoder::new(s)
            .take(MAX_PART)
            .read_to_end(&mut out)
            .ok()?;
    } else {
        s.take(MAX_PART).read_to_end(&mut out).ok()?;
    }
    Some(out)
}

/// A record: its tag, nesting level and body.
struct Rec<'a> {
    tag: u16,
    level: u16,
    body: &'a [u8],
}

fn records(data: &[u8]) -> Vec<Rec<'_>> {
    let mut out = vec![];
    let mut i = 0;
    while i + 4 <= data.len() {
        let h = u32::from_le_bytes([data[i], data[i + 1], data[i + 2], data[i + 3]]);
        i += 4;
        let mut size = (h >> 20) as usize;
        if size == 0xFFF {
            let Some(b) = data.get(i..i + 4) else {
                break;
            };
            size = u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize;
            i += 4;
        }
        let Some(body) = data.get(i..i.saturating_add(size)) else {
            break;
        };
        out.push(Rec {
            tag: (h & 0x3FF) as u16,
            level: ((h >> 10) & 0x3FF) as u16,
            body,
        });
        i += size;
    }
    out
}

fn u16_at(b: &[u8], i: usize) -> Option<u16> {
    b.get(i..i + 2).map(|x| u16::from_le_bytes([x[0], x[1]]))
}

fn u32_at(b: &[u8], i: usize) -> Option<u32> {
    b.get(i..i + 4)
        .map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]))
}

/// Paragraph shape index (in the order DocInfo lists them) -> list level,
/// for the shapes that make an outline (개요), numbered or bulleted
/// paragraph: bits 23-24 of the shape's first property say which, 25-27
/// the level.
fn hwp_lists(docinfo: &[u8]) -> HashMap<u16, u8> {
    let mut out = HashMap::new();
    let mut n = 0u16;
    for r in records(docinfo) {
        if r.tag != TAG_PARA_SHAPE {
            continue;
        }
        let p = u32_at(r.body, 0).unwrap_or(0);
        if (p >> 23) & 0b11 != 0 {
            out.insert(n, ((p >> 25) & 0b111) as u8);
        }
        n = n.saturating_add(1);
    }
    out
}

/// A paragraph's text from its PARA_TEXT record: UTF-16 with controls in
/// it. A control takes one unit (line break, hyphen, spaces) or eight (a
/// tab, a field, a table or picture's place).
fn para_text(b: &[u8]) -> String {
    let units: Vec<u16> = b
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let mut s = String::new();
    let mut i = 0;
    while i < units.len() {
        let u = units[i];
        if u >= 32 {
            // a run of ordinary text, decoded together (surrogate pairs)
            let end = units[i..]
                .iter()
                .position(|&c| c < 32)
                .map_or(units.len(), |p| i + p);
            s.push_str(&String::from_utf16_lossy(&units[i..end]));
            i = end;
            continue;
        }
        match u {
            10 => s.push('\n'),
            24 => s.push('-'),
            30 | 31 => s.push(' '),
            9 => s.push('\t'),
            _ => {}
        }
        i += match u {
            0 | 10 | 13 | 24..=31 => 1,
            _ => 8,
        };
    }
    s
}

/// A table being read from records: the level of its control and where
/// its cells go (row, column).
struct HwpTable {
    level: u16,
    cells: Vec<(u16, u16, String)>,
    rows: u16,
    cols: u16,
}

fn hwp_blocks(data: &[u8], lists: &HashMap<u16, u8>) -> Vec<Block> {
    let mut out = vec![];
    let mut tables: Vec<HwpTable> = vec![];
    // the paragraph being read: its text, list level and whether it has
    // a text record (one that holds only a table or a footer has; an empty
    // line doesn't)
    let mut para: Option<(String, Option<u8>, bool)> = None;
    // inside a header, footer or note: records deeper than this are skipped
    let mut skip: Option<u16> = None;
    for r in records(data) {
        if let Some(l) = skip {
            if r.level > l {
                continue;
            }
            skip = None;
        }
        // a record at or above a table's control level: the table is done
        while tables.last().is_some_and(|t| r.level <= t.level) {
            flush(&mut para, &mut tables, &mut out);
            let t = tables.pop().unwrap();
            end_hwp_table(t, &mut tables, &mut out);
        }
        match r.tag {
            TAG_PARA_HEADER => {
                flush(&mut para, &mut tables, &mut out);
                let shape = u16_at(r.body, 8);
                let list = shape.and_then(|s| lists.get(&s).copied());
                para = Some((String::new(), list, false));
            }
            TAG_PARA_TEXT => {
                if let Some((text, _, had)) = para.as_mut() {
                    text.push_str(&para_text(r.body));
                    *had = true;
                }
            }
            TAG_CTRL_HEADER => {
                let id = u32_at(r.body, 0).unwrap_or(0);
                if id == CTRL_TABLE {
                    // the paragraph holding the table comes before it
                    flush(&mut para, &mut tables, &mut out);
                    tables.push(HwpTable {
                        level: r.level,
                        cells: vec![],
                        rows: 0,
                        cols: 0,
                    });
                } else if CTRL_SKIPPED.contains(&id) {
                    skip = Some(r.level);
                }
            }
            TAG_TABLE => {
                if let Some(t) = tables.last_mut() {
                    t.rows = u16_at(r.body, 4).unwrap_or(0);
                    t.cols = u16_at(r.body, 6).unwrap_or(0);
                }
            }
            TAG_LIST_HEADER => {
                flush(&mut para, &mut tables, &mut out);
                if let Some(t) = tables.last_mut().filter(|t| r.level == t.level + 1) {
                    let col = u16_at(r.body, 8).unwrap_or(0);
                    let row = u16_at(r.body, 10).unwrap_or(0);
                    t.cells.push((row, col, String::new()));
                }
            }
            _ => {}
        }
    }
    flush(&mut para, &mut tables, &mut out);
    while let Some(t) = tables.pop() {
        end_hwp_table(t, &mut tables, &mut out);
    }
    out
}

/// The paragraph read so far: into the open table's last cell, else the body.
fn flush(
    para: &mut Option<(String, Option<u8>, bool)>,
    tables: &mut [HwpTable],
    out: &mut Vec<Block>,
) {
    let Some((text, list, had)) = para.take() else {
        return;
    };
    let s = text.trim_end().to_string();
    if had && s.trim().is_empty() {
        return;
    }
    if let Some(t) = tables.last_mut() {
        if let Some((_, _, c)) = t.cells.last_mut() {
            if !c.is_empty() && !s.is_empty() {
                c.push('\n');
            }
            c.push_str(&s);
        }
    } else if let Some(l) = list.filter(|_| !s.trim().is_empty()) {
        out.push(Block::Bullet(l.min(6), s.trim_start().to_string()));
    } else {
        out.push(Block::Para(s));
    }
}

/// A table's cells laid out in rows; shown, or as text in the cell of the
/// table around it.
fn end_hwp_table(t: HwpTable, tables: &mut [HwpTable], out: &mut Vec<Block>) {
    let rows_n = t
        .cells
        .iter()
        .map(|c| c.0 as usize + 1)
        .max()
        .unwrap_or(0)
        .max(t.rows as usize)
        .min(super::MAX_ROWS);
    let cols_n = t
        .cells
        .iter()
        .map(|c| c.1 as usize + 1)
        .max()
        .unwrap_or(0)
        .max(t.cols as usize)
        .min(super::MAX_COLS);
    let mut rows = vec![vec![String::new(); cols_n]; rows_n];
    for (r, c, s) in t.cells {
        if let Some(cell) = rows
            .get_mut(r as usize)
            .and_then(|row| row.get_mut(c as usize))
        {
            *cell = s;
        }
    }
    // a cell spanning several columns leaves the others empty: a row of
    // nothing isn't shown
    rows.retain(|r| r.iter().any(|c| !c.is_empty()));
    match tables.last_mut().and_then(|o| o.cells.last_mut()) {
        Some((_, _, c)) => end_table(rows, std::slice::from_mut(c), out),
        None => end_table(rows, &mut [], out),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A record as HWP writes it.
    pub(crate) fn rec(tag: u16, level: u16, body: &[u8]) -> Vec<u8> {
        let mut out = vec![];
        let size = body.len().min(0xFFF) as u32;
        let h = tag as u32 | (level as u32) << 10 | size << 20;
        out.extend(h.to_le_bytes());
        if body.len() >= 0xFFF {
            out.extend((body.len() as u32).to_le_bytes());
        }
        out.extend(body);
        out
    }

    fn utf16(s: &str) -> Vec<u8> {
        s.encode_utf16().flat_map(|u| u.to_le_bytes()).collect()
    }

    fn para(level: u16, shape: u16, text: &str) -> Vec<u8> {
        let mut h = vec![0u8; 22];
        h[8..10].copy_from_slice(&shape.to_le_bytes());
        let mut out = rec(TAG_PARA_HEADER, level, &h);
        let mut t = utf16(text);
        t.extend(13u16.to_le_bytes());
        out.extend(rec(TAG_PARA_TEXT, level + 1, &t));
        out
    }

    fn deflate(b: &[u8]) -> Vec<u8> {
        use std::io::Write;
        let mut e = flate2::write::DeflateEncoder::new(vec![], flate2::Compression::default());
        e.write_all(b).unwrap();
        e.finish().unwrap()
    }

    /// A small HWP 5 file: an outline paragraph and one under it, a
    /// paragraph with a tab, a 2x2 table and a footer that isn't shown.
    pub(crate) fn hwp(path: &Path, props: u32) {
        let mut header = vec![0u8; 256];
        header[..17].copy_from_slice(b"HWP Document File");
        header[32..36].copy_from_slice(&0x0500_0300u32.to_le_bytes());
        header[36..40].copy_from_slice(&props.to_le_bytes());
        // shapes: 0 plain, 1 outline level 0, 2 outline level 1
        let mut docinfo = vec![];
        for p in [0u32, 1 << 23, 1 << 23 | 1 << 25] {
            let mut b = p.to_le_bytes().to_vec();
            b.extend([0u8; 50]);
            docinfo.extend(rec(TAG_PARA_SHAPE, 0, &b));
        }
        let mut body = vec![];
        body.extend(para(0, 1, "회의록"));
        body.extend(para(0, 2, "참석자"));
        // a tab: control 9 and seven more units
        let mut t = utf16("안건");
        t.extend(9u16.to_le_bytes());
        t.extend([0u8; 14]);
        t.extend(utf16("일정"));
        let mut h = vec![0u8; 22];
        h[10] = 0;
        body.extend(rec(TAG_PARA_HEADER, 0, &h));
        body.extend(rec(TAG_PARA_TEXT, 1, &t));
        // the paragraph holding the table, then the table
        let mut tp = vec![];
        tp.extend(11u16.to_le_bytes());
        tp.extend([0u8; 14]);
        tp.extend(13u16.to_le_bytes());
        body.extend(rec(TAG_PARA_HEADER, 0, &h));
        body.extend(rec(TAG_PARA_TEXT, 1, &tp));
        body.extend(rec(TAG_CTRL_HEADER, 1, &CTRL_TABLE.to_le_bytes()));
        let mut tb = vec![0u8; 8];
        tb[4..6].copy_from_slice(&2u16.to_le_bytes());
        tb[6..8].copy_from_slice(&2u16.to_le_bytes());
        body.extend(rec(TAG_TABLE, 2, &tb));
        for (row, col, s) in [
            (0u16, 0u16, "이름"),
            (0, 1, "팀"),
            (1, 0, "김"),
            (1, 1, "디자인"),
        ] {
            let mut lh = vec![0u8; 16];
            lh[8..10].copy_from_slice(&col.to_le_bytes());
            lh[10..12].copy_from_slice(&row.to_le_bytes());
            body.extend(rec(TAG_LIST_HEADER, 2, &lh));
            body.extend(para(2, 0, s));
        }
        // a footer, in a paragraph that holds only it
        let mut fp = vec![];
        fp.extend(16u16.to_le_bytes());
        fp.extend([0u8; 14]);
        fp.extend(13u16.to_le_bytes());
        body.extend(rec(TAG_PARA_HEADER, 0, &h));
        body.extend(rec(TAG_PARA_TEXT, 1, &fp));
        body.extend(rec(TAG_CTRL_HEADER, 1, &ctrl_id(b"foot").to_le_bytes()));
        body.extend(rec(TAG_LIST_HEADER, 2, &[0u8; 8]));
        body.extend(para(2, 0, "쪽 번호"));
        body.extend(para(0, 0, "끝"));
        let pack = |b: Vec<u8>| if props & 1 != 0 { deflate(&b) } else { b };
        let mut c = cfb::CompoundFile::create(std::fs::File::create(path).unwrap()).unwrap();
        use std::io::Write;
        c.create_stream("/FileHeader")
            .unwrap()
            .write_all(&header)
            .unwrap();
        c.create_stream("/DocInfo")
            .unwrap()
            .write_all(&pack(docinfo))
            .unwrap();
        c.create_storage("/BodyText").unwrap();
        c.create_stream("/BodyText/Section0")
            .unwrap()
            .write_all(&pack(body))
            .unwrap();
        c.flush().unwrap();
    }

    fn expected() -> Vec<Block> {
        vec![
            Block::Bullet(0, "회의록".into()),
            Block::Bullet(1, "참석자".into()),
            Block::Para("안건\t일정".into()),
            Block::Table(vec![
                vec!["이름".into(), "팀".into()],
                vec!["김".into(), "디자인".into()],
            ]),
            Block::Para("끝".into()),
        ]
    }

    #[test]
    fn an_hwp_file_reads_outlines_text_and_tables_not_footers() {
        let d = std::env::temp_dir().join(format!("wb-hwp-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for props in [0, 1] {
            let p = d.join(format!("doc{}.hwp", props));
            hwp(&p, props);
            assert_eq!(read_hwp(&p).unwrap(), expected(), "props {}", props);
        }
        let p = d.join("locked.hwp");
        hwp(&p, 0b11);
        assert_eq!(read_hwp(&p).unwrap_err(), "This document has a password.");
        let p = d.join("dist.hwp");
        hwp(&p, 0b101);
        assert!(read_hwp(&p).unwrap_err().contains("distribution"));
        std::fs::write(d.join("not.hwp"), b"hello").unwrap();
        assert!(read_hwp(&d.join("not.hwp")).is_err());
    }

    #[test]
    fn an_hwpx_file_reads_outlines_text_and_tables_not_footers() {
        let d = std::env::temp_dir().join(format!("wb-hwpx-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("doc.hwpx");
        let header = r#"<hh:head xmlns:hh="h"><hh:paraProperties>
            <hh:paraPr id="0"><hh:heading type="NONE" idRef="0" level="0"/></hh:paraPr>
            <hh:paraPr id="3"><hh:heading type="OUTLINE" idRef="0" level="0"/></hh:paraPr>
            <hh:paraPr id="4"><hh:heading type="BULLET" idRef="1" level="1"/></hh:paraPr>
            </hh:paraProperties></hh:head>"#;
        let section = r#"<hs:sec xmlns:hs="s" xmlns:hp="p">
            <hp:p paraPrIDRef="3"><hp:run><hp:t>회의록</hp:t></hp:run></hp:p>
            <hp:p paraPrIDRef="4"><hp:run><hp:t>참석자</hp:t></hp:run></hp:p>
            <hp:p paraPrIDRef="0"><hp:run><hp:ctrl><hp:footer><hp:subList>
              <hp:p><hp:run><hp:t>쪽 번호</hp:t></hp:run></hp:p>
            </hp:subList></hp:footer></hp:ctrl><hp:t>안건<hp:tab/>일정</hp:t></hp:run></hp:p>
            <hp:p><hp:run><hp:tbl><hp:tr>
              <hp:tc><hp:subList><hp:p><hp:run><hp:t>이름</hp:t></hp:run></hp:p></hp:subList></hp:tc>
              <hp:tc><hp:subList><hp:p><hp:run><hp:t>팀</hp:t></hp:run></hp:p></hp:subList></hp:tc>
            </hp:tr><hp:tr>
              <hp:tc><hp:subList><hp:p><hp:run><hp:t>김</hp:t></hp:run></hp:p></hp:subList></hp:tc>
              <hp:tc><hp:subList><hp:p><hp:run><hp:t>디자인</hp:t></hp:run></hp:p></hp:subList></hp:tc>
            </hp:tr></hp:tbl></hp:run></hp:p>
            <hp:p><hp:run><hp:t>끝</hp:t></hp:run></hp:p>
            </hs:sec>"#;
        super::super::tests::office(
            &p,
            &[
                ("mimetype", "application/hwp+zip"),
                ("Contents/header.xml", header),
                ("Contents/section0.xml", section),
            ],
        );
        assert_eq!(read_hwpx(&p).unwrap(), expected());
    }
}
