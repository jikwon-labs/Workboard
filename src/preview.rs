// What a file holds, read for showing it inside the app (the chat's and a
// task's file preview, src/app/file_view.rs) instead of opening it with
// another program. Only reads: nothing in a file is run, so a file sent by
// someone else can be looked at safely.
//
//   PDF                pages drawn as pictures by the system (CoreGraphics on
//                      macOS and iPad, Windows.Data.Pdf on Windows)
//   SVG                drawn by resvg, shown like a one-page PDF; nothing
//                      outside the file is loaded
//   Markdown, text     the text (UTF-8, UTF-16 or the Korean Windows code page)
//   CSV, TSV           a table
//   Excel (.xlsx)      each sheet as a table, numbers and dates as Excel shows
//                      them for the common formats
//   Word (.docx)       headings, paragraphs, lists and tables
//   PowerPoint (.pptx) each slide's title and text
//   한글 (.hwp, .hwpx) headings, paragraphs and tables (preview/hwp.rs)
//   Zip archive        what's in it: folders and files with their sizes
//                      (nothing is unpacked)
//
// Office files are zip archives of XML; a small reader below takes them apart
// (tags, attributes, text and entities are all they need). Big files are cut
// short (MAX_* below) rather than read whole.

#[allow(unused_imports)]
use wb_fs::PathFs;
mod hwp;

use crate::media::Rgba;
use std::collections::HashMap;
use std::io::Read;
use std::path::Path;

/// Text past this many bytes isn't shown (the preview says it's cut).
pub const MAX_TEXT: usize = 1 << 20;
/// Rows and columns of a table shown.
pub const MAX_ROWS: usize = 5000;
pub const MAX_COLS: usize = 200;
/// The most a part of an Office file may unpack to (a "zip bomb" stops here).
const MAX_PART: u64 = 64 << 20;
/// Files larger than this aren't read at all.
pub const MAX_FILE: u64 = 200 << 20;

/// What kind of preview a file gets, from its name.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Pdf,
    Markdown,
    Text,
    Table,
    Sheet,
    Word,
    Slides,
    Archive,
    Hwp,
    Hwpx,
    Svg,
}

const TEXT_EXTS: [&str; 41] = [
    "txt", "log", "json", "jsonl", "yaml", "yml", "toml", "xml", "html", "htm", "css", "scss",
    "js", "jsx", "ts", "tsx", "mjs", "rs", "py", "rb", "go", "java", "kt", "kts", "swift", "c",
    "h", "cc", "cpp", "hpp", "m", "cs", "php", "sh", "zsh", "sql", "ini", "cfg", "conf", "env",
    "srt",
];

/// The file's preview kind from its name, None when it can't be shown in
/// the app (it is saved to Downloads instead). A PDF only where the system
/// draws PDFs.
pub fn kind_of(name: &str) -> Option<Kind> {
    let ext = Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    Some(match ext.as_str() {
        "pdf" if pdf::SUPPORTED => Kind::Pdf,
        "md" | "markdown" => Kind::Markdown,
        "csv" | "tsv" => Kind::Table,
        "xlsx" | "xlsm" => Kind::Sheet,
        "docx" => Kind::Word,
        "pptx" => Kind::Slides,
        "zip" => Kind::Archive,
        "hwp" => Kind::Hwp,
        "hwpx" => Kind::Hwpx,
        "svg" => Kind::Svg,
        e if TEXT_EXTS.contains(&e) => Kind::Text,
        _ => return None,
    })
}

/// A file the app can't show but the system's Quick Look can (on the Mac
/// and iPad): older Office files and Apple's Keynote, Pages and Numbers.
pub fn system_shows(name: &str) -> bool {
    let ext = Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    matches!(
        ext.as_str(),
        "doc" | "xls" | "ppt" | "rtf" | "key" | "pages" | "numbers"
    )
}

/// A web page (.html, .htm): the app shows its code, a browser draws it.
pub fn is_web_page(name: &str) -> bool {
    Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("html") || e.eq_ignore_ascii_case("htm"))
}

/// What was read from a file.
#[derive(Clone, Debug, PartialEq)]
pub enum Content {
    /// Text or Markdown; `cut` when only the start of a long file is here.
    Text { text: String, cut: bool },
    /// A table (CSV) or an Excel workbook's sheets.
    Sheets(Vec<Sheet>),
    /// A Word document's or a presentation's text.
    Blocks(Vec<Block>),
    /// A PDF: each page's size in points (width, height), turned as shown.
    /// An SVG drawing is one page, its size in pixels.
    Pdf { pages: Vec<(f32, f32)> },
    /// A zip archive's folders and files, each folder before what's in it;
    /// `files` and `bytes` count all of them, `cut` when not all are listed.
    Archive {
        entries: Vec<Entry>,
        files: usize,
        bytes: u64,
        cut: bool,
    },
}

/// A folder or a file in an archive, `depth` folders down.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub depth: u8,
    pub name: String,
    /// Unpacked size; None for a folder.
    pub size: Option<u64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sheet {
    pub name: String,
    pub rows: Vec<Vec<String>>,
    /// More rows or columns than shown.
    pub cut: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    /// A heading, 1 the largest.
    Heading(u8, String),
    Para(String),
    /// A list item, indented by its level (0 the first).
    Bullet(u8, String),
    Table(Vec<Vec<String>>),
    /// Where a slide starts (1 the first).
    Slide(usize),
}

/// Reads the file at `path` as `kind`. The error is for people ("This PDF
/// has a password").
pub fn load(path: &Path, kind: Kind) -> Result<Content, String> {
    let size = wb_fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > MAX_FILE {
        return Err("This file is too large to preview.".into());
    }
    match kind {
        Kind::Pdf => pdf::open(path)?.sizes().map(|pages| Content::Pdf { pages }),
        Kind::Markdown | Kind::Text => {
            let (text, cut) = read_text(path)?;
            Ok(Content::Text { text, cut })
        }
        Kind::Table => {
            let (text, cut) = read_text(path)?;
            let tsv = path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("tsv"));
            Ok(Content::Sheets(vec![table_from_text(&text, tsv, cut)]))
        }
        Kind::Sheet => read_xlsx(path).map(Content::Sheets),
        Kind::Word => read_docx(path).map(Content::Blocks),
        Kind::Slides => read_pptx(path).map(Content::Blocks),
        Kind::Archive => read_zip_list(path),
        Kind::Hwp => hwp::read_hwp(path).map(Content::Blocks),
        Kind::Hwpx => hwp::read_hwpx(path).map(Content::Blocks),
        Kind::Svg => svg::open(path).map(|t| Content::Pdf {
            pages: vec![svg::size(&t)],
        }),
    }
}

/// An open PDF or SVG drawing, for drawing one page after another without
/// opening the file each time (the preview's worker keeps one).
pub struct PageDoc(Pages);

enum Pages {
    Pdf(pdf::Doc),
    Svg(Box<resvg::usvg::Tree>),
}

impl PageDoc {
    pub fn open(path: &Path, kind: Kind) -> Result<PageDoc, String> {
        Ok(PageDoc(match kind {
            Kind::Svg => Pages::Svg(Box::new(svg::open(path)?)),
            _ => Pages::Pdf(pdf::open(path)?),
        }))
    }

    /// Page `index` drawn `width` pixels wide on white.
    pub fn page(&self, index: usize, width: u32) -> Option<Rgba> {
        let width = width.clamp(16, 4096);
        match &self.0 {
            Pages::Pdf(d) => d.render(index, width),
            Pages::Svg(t) => (index == 0).then(|| svg::render(t, width)).flatten(),
        }
    }
}

/// A small .hwp file for tests (preview/hwp.rs).
#[cfg(test)]
pub fn hwp_fixture(path: &Path) {
    hwp::tests::hwp(path, 1);
}

/// One PDF page drawn `width` pixels wide on white.
#[cfg(test)]
pub fn pdf_page(path: &Path, index: usize, width: u32) -> Option<Rgba> {
    PageDoc::open(path, Kind::Pdf).ok()?.page(index, width)
}

// ------------------------------------------------------------------ SVG

mod svg {
    use super::{Path, Rgba, MAX_PART};
    use resvg::{tiny_skia, usvg};
    use std::io::Read;
    use std::sync::{Arc, OnceLock};

    /// The most pixels a drawing is drawn with (a very tall one is drawn
    /// narrower rather than taking hundreds of megabytes).
    const MAX_PIXELS: u64 = 32 << 20;

    /// The system's fonts, for text in drawings; looked up once.
    fn fonts() -> Arc<usvg::fontdb::Database> {
        static DB: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
        DB.get_or_init(|| {
            let mut db = usvg::fontdb::Database::new();
            db.load_system_fonts();
            Arc::new(db)
        })
        .clone()
    }

    pub fn open(path: &Path) -> Result<usvg::Tree, String> {
        let f = wb_fs::File::open(path).map_err(|e| e.to_string())?;
        let mut bytes = vec![];
        f.take(MAX_PART)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        let opt = usvg::Options {
            fontdb: fonts(),
            // pictures inside the file are drawn; a picture it points to
            // elsewhere (a file on this computer, a web address) isn't
            image_href_resolver: usvg::ImageHrefResolver {
                resolve_data: usvg::ImageHrefResolver::default_data_resolver(),
                resolve_string: Box::new(|_, _| None),
            },
            ..Default::default()
        };
        usvg::Tree::from_data(&bytes, &opt)
            .map_err(|_| "This file is damaged or isn't what its name says.".into())
    }

    /// The drawing's size in pixels.
    pub fn size(t: &usvg::Tree) -> (f32, f32) {
        (t.size().width(), t.size().height())
    }

    /// The drawing `width` pixels wide (fewer when it is very tall), on white.
    pub fn render(t: &usvg::Tree, width: u32) -> Option<Rgba> {
        let (sw, sh) = size(t);
        let mut scale = width as f32 / sw;
        let pixels = (sw * scale) as u64 * (sh * scale).max(1.0) as u64;
        if pixels > MAX_PIXELS {
            scale *= (MAX_PIXELS as f32 / pixels as f32).sqrt();
        }
        let w = ((sw * scale).round() as u32).max(1);
        let h = ((sh * scale).round() as u32).max(1);
        let mut pm = tiny_skia::Pixmap::new(w, h)?;
        pm.fill(tiny_skia::Color::WHITE);
        resvg::render(
            t,
            tiny_skia::Transform::from_scale(scale, scale),
            &mut pm.as_mut(),
        );
        Some(Rgba {
            w,
            h,
            px: pm.take(),
        })
    }
}

// ------------------------------------------------------------------ text

fn read_text(path: &Path) -> Result<(String, bool), String> {
    let f = wb_fs::File::open(path).map_err(|e| e.to_string())?;
    let mut bytes = vec![];
    f.take(MAX_TEXT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    let cut = bytes.len() > MAX_TEXT;
    bytes.truncate(MAX_TEXT);
    Ok((decode_text(&bytes, cut), cut))
}

/// Text from bytes: UTF-8 (with or without a BOM), UTF-16 with a BOM, else
/// the Korean Windows code page (what Excel saves CSV files in on a Korean
/// PC). `cut`: the bytes may end in the middle of a character.
pub fn decode_text(bytes: &[u8], cut: bool) -> String {
    if let Some(b) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(b).into_owned();
    }
    for (bom, le) in [([0xFF, 0xFE], true), ([0xFE, 0xFF], false)] {
        if let Some(b) = bytes.strip_prefix(&bom) {
            let units: Vec<u16> = b
                .chunks_exact(2)
                .map(|c| {
                    if le {
                        u16::from_le_bytes([c[0], c[1]])
                    } else {
                        u16::from_be_bytes([c[0], c[1]])
                    }
                })
                .collect();
            return String::from_utf16_lossy(&units);
        }
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        // cut in the middle of a character: everything before it
        Err(e) if cut && e.error_len().is_none() => {
            String::from_utf8_lossy(&bytes[..e.valid_up_to()]).into_owned()
        }
        Err(_) => encoding_rs::EUC_KR.decode(bytes).0.into_owned(),
    }
}

/// A CSV (or tab-separated) text as a table.
pub fn table_from_text(text: &str, tabs: bool, cut: bool) -> Sheet {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut rows = if tabs {
        text.lines()
            .map(|l| l.split('\t').map(|s| s.to_string()).collect())
            .collect()
    } else {
        parse_csv(text)
    };
    let mut cut = cut;
    if rows.len() > MAX_ROWS {
        rows.truncate(MAX_ROWS);
        cut = true;
    }
    for r in &mut rows {
        if r.len() > MAX_COLS {
            r.truncate(MAX_COLS);
            cut = true;
        }
    }
    Sheet {
        name: String::new(),
        rows,
        cut,
    }
}

/// Splits CSV text into rows of fields. A quoted field may hold commas, line
/// breaks and doubled quotes (""); unquoted fields are trimmed. The byte
/// order mark Excel and Numbers put before a UTF-8 file is dropped, or it
/// would stick to the first field ("\u{feff}name" isn't the header "name").
pub fn parse_csv(text: &str) -> Vec<Vec<String>> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut rows: Vec<Vec<String>> = vec![];
    let mut row: Vec<String> = vec![];
    let mut field = String::new();
    let (mut quoted, mut was_quoted) = (false, false);
    let finish = |field: &mut String, was_quoted: &mut bool, row: &mut Vec<String>| {
        row.push(if *was_quoted {
            std::mem::take(field)
        } else {
            std::mem::take(field).trim().to_string()
        });
        *was_quoted = false;
    };
    let mut it = text.chars().peekable();
    while let Some(c) = it.next() {
        if quoted {
            if c == '"' {
                if it.peek() == Some(&'"') {
                    it.next();
                    field.push('"');
                } else {
                    quoted = false;
                }
            } else {
                field.push(c);
            }
            continue;
        }
        match c {
            ',' => finish(&mut field, &mut was_quoted, &mut row),
            '\n' => {
                finish(&mut field, &mut was_quoted, &mut row);
                rows.push(std::mem::take(&mut row));
            }
            '\r' => {}
            '"' if !was_quoted && field.trim().is_empty() => {
                field.clear();
                quoted = true;
                was_quoted = true;
            }
            // anything after a closing quote, before the comma, is dropped
            _ if was_quoted => {}
            _ => field.push(c),
        }
    }
    if !field.is_empty() || was_quoted || !row.is_empty() {
        finish(&mut field, &mut was_quoted, &mut row);
        rows.push(row);
    }
    rows
}

// ------------------------------------------------------------------ XML

/// A piece of XML: a tag opening (`end` for `<a/>`), closing, or text with
/// its entities read.
#[derive(Debug, PartialEq)]
enum Tok<'a> {
    Open {
        name: &'a str,
        attrs: Vec<(&'a str, String)>,
        end: bool,
    },
    Close(&'a str),
    Text(String),
}

/// The name without its namespace prefix ("w:p" is "p").
fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

/// A relationship id (`r:id`), not a plain `id` beside it.
fn rel_id<'b>(attrs: &'b [(&str, String)]) -> Option<&'b str> {
    attrs
        .iter()
        .find(|(k, _)| k.contains(':') && local(k) == "id")
        .map(|(_, v)| v.as_str())
}

fn attr<'b>(attrs: &'b [(&str, String)], name: &str) -> Option<&'b str> {
    attrs
        .iter()
        .find(|(k, _)| local(k) == name)
        .map(|(_, v)| v.as_str())
}

/// `&amp;`, `&#44;`, `&#x2C;` and the like read.
fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(j) = rest.find(';').filter(|&j| j <= 10) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let ent = &rest[1..j];
        let c = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => ent
                .strip_prefix("#x")
                .or_else(|| ent.strip_prefix("#X"))
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| ent.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32),
        };
        match c {
            Some(c) => {
                out.push(c);
                rest = &rest[j + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// The pieces of an XML text, in order. Declarations, comments and
/// processing instructions are skipped; CDATA is text.
fn tokens(xml: &str) -> Vec<Tok<'_>> {
    let mut out = vec![];
    let mut rest = xml;
    while !rest.is_empty() {
        let Some(i) = rest.find('<') else {
            push_text(&mut out, rest);
            break;
        };
        push_text(&mut out, &rest[..i]);
        rest = &rest[i..];
        if let Some(r) = rest.strip_prefix("<!--") {
            rest = r.find("-->").map(|j| &r[j + 3..]).unwrap_or("");
        } else if let Some(r) = rest.strip_prefix("<![CDATA[") {
            let j = r.find("]]>").unwrap_or(r.len());
            out.push(Tok::Text(r[..j].to_string()));
            rest = r.get(j + 3..).unwrap_or("");
        } else if rest.starts_with("<?") || rest.starts_with("<!") {
            rest = rest.find('>').map(|j| &rest[j + 1..]).unwrap_or("");
        } else if let Some(r) = rest.strip_prefix("</") {
            let j = r.find('>').unwrap_or(r.len());
            out.push(Tok::Close(r[..j].trim()));
            rest = r.get(j + 1..).unwrap_or("");
        } else {
            // <name attr="v" ...> or <name .../>, quotes may hold '>'
            let b = rest.as_bytes();
            let mut j = 1;
            let mut q = 0u8;
            while j < b.len() {
                match b[j] {
                    c @ (b'"' | b'\'') if q == 0 => q = c,
                    c if c == q => q = 0,
                    b'>' if q == 0 => break,
                    _ => {}
                }
                j += 1;
            }
            let inner = &rest[1..j.min(rest.len())];
            let end = inner.ends_with('/');
            let inner = inner.trim_end_matches('/');
            let name_end = inner
                .find(|c: char| c.is_whitespace())
                .unwrap_or(inner.len());
            let name = &inner[..name_end];
            out.push(Tok::Open {
                name,
                attrs: attrs_of(&inner[name_end..]),
                end,
            });
            rest = rest.get(j + 1..).unwrap_or("");
        }
    }
    out
}

fn push_text(out: &mut Vec<Tok<'_>>, s: &str) {
    if !s.is_empty() {
        out.push(Tok::Text(unescape(s)));
    }
}

fn attrs_of(s: &str) -> Vec<(&str, String)> {
    let mut out = vec![];
    let mut rest = s;
    loop {
        rest = rest.trim_start();
        let Some(eq) = rest.find('=') else {
            break;
        };
        let key = rest[..eq].trim();
        let after = rest[eq + 1..].trim_start();
        let Some(q) = after.chars().next().filter(|c| *c == '"' || *c == '\'') else {
            break;
        };
        let Some(close) = after[1..].find(q) else {
            break;
        };
        out.push((key, unescape(&after[1..1 + close])));
        rest = &after[close + 2..];
    }
    out
}

// ------------------------------------------------------------------ zip archives

/// What's in a zip archive, as a tree: folders first, then files, each by
/// name. Only the archive's list is read; nothing is unpacked, so a locked
/// archive lists too. The Mac's own leftovers (__MACOSX, .DS_Store) are left
/// out.
fn read_zip_list(path: &Path) -> Result<Content, String> {
    #[derive(Default)]
    struct Folder {
        folders: std::collections::BTreeMap<String, Folder>,
        files: std::collections::BTreeMap<String, u64>,
    }
    let mut zip = open_zip(path)?;
    let mut root = Folder::default();
    let (mut files, mut bytes) = (0usize, 0u64);
    for i in 0..zip.len() {
        let Ok(f) = zip.by_index_raw(i) else {
            continue;
        };
        // a name without the UTF-8 flag is in the Korean Windows code page
        // when it was zipped on a Korean PC
        let name = decode_text(f.name_raw(), false).replace('\\', "/");
        let dir = f.is_dir() || name.ends_with('/');
        let size = f.size();
        drop(f);
        let parts: Vec<&str> = name
            .split('/')
            .filter(|p| !p.is_empty() && *p != "." && *p != "..")
            .collect();
        let Some((last, folders)) = parts.split_last() else {
            continue;
        };
        if parts[0] == "__MACOSX" || *last == ".DS_Store" {
            continue;
        }
        let mut at = &mut root;
        for p in folders {
            at = at.folders.entry(p.to_string()).or_default();
        }
        if dir {
            at.folders.entry(last.to_string()).or_default();
        } else {
            files += 1;
            bytes = bytes.saturating_add(size);
            at.files.insert(last.to_string(), size);
        }
    }
    fn flatten(f: &Folder, depth: u8, out: &mut Vec<Entry>) {
        for (name, sub) in &f.folders {
            out.push(Entry {
                depth,
                name: name.clone(),
                size: None,
            });
            flatten(sub, depth.saturating_add(1), out);
        }
        for (name, size) in &f.files {
            out.push(Entry {
                depth,
                name: name.clone(),
                size: Some(*size),
            });
        }
    }
    let mut entries = vec![];
    flatten(&root, 0, &mut entries);
    let cut = entries.len() > MAX_ROWS;
    entries.truncate(MAX_ROWS);
    Ok(Content::Archive {
        entries,
        files,
        bytes,
        cut,
    })
}

// ------------------------------------------------------------------ Office files

type Zip = zip::ZipArchive<wb_fs::File>;

fn open_zip(path: &Path) -> Result<Zip, String> {
    let f = wb_fs::File::open(path).map_err(|e| e.to_string())?;
    zip::ZipArchive::new(f).map_err(|_| "This file is damaged or isn't what its name says.".into())
}

/// A part of the archive as text, None when it isn't there.
fn part(zip: &mut Zip, name: &str) -> Option<String> {
    let f = zip.by_name(name).ok()?;
    let mut bytes = vec![];
    f.take(MAX_PART).read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// Relationship id -> the part it points to, for the part `of` ("xl/workbook.xml").
fn rels(zip: &mut Zip, of: &str) -> HashMap<String, String> {
    let (dir, file) = of.rsplit_once('/').unwrap_or(("", of));
    let rels_name = if dir.is_empty() {
        format!("_rels/{}.rels", file)
    } else {
        format!("{}/_rels/{}.rels", dir, file)
    };
    let mut out = HashMap::new();
    let Some(xml) = part(zip, &rels_name) else {
        return out;
    };
    for t in tokens(&xml) {
        if let Tok::Open { name, attrs, .. } = t {
            if local(name) == "Relationship" {
                if let (Some(id), Some(target)) = (attr(&attrs, "Id"), attr(&attrs, "Target")) {
                    out.insert(id.to_string(), resolve(dir, target));
                }
            }
        }
    }
    out
}

/// A relationship's target as a path in the archive: "/xl/a.xml" is from the
/// top, "worksheets/sheet1.xml" or "../media/x.png" from `dir`.
fn resolve(dir: &str, target: &str) -> String {
    let mut parts: Vec<&str> = if let Some(t) = target.strip_prefix('/') {
        return t.to_string();
    } else {
        dir.split('/').filter(|s| !s.is_empty()).collect()
    };
    for p in target.split('/') {
        match p {
            ".." => {
                parts.pop();
            }
            "." | "" => {}
            p => parts.push(p),
        }
    }
    parts.join("/")
}

/// The text of a run of tokens up to the closing `until` tag, with `<t>`
/// texts joined (phonetic guides, `<rPh>`, left out).
fn texts_until(toks: &[Tok<'_>], i: &mut usize, until: &str) -> String {
    let mut out = String::new();
    let mut in_t = false;
    let mut skip = 0;
    while *i < toks.len() {
        match &toks[*i] {
            Tok::Open { name, end, .. } => {
                let n = local(name);
                if n == "rPh" && !end {
                    skip += 1;
                } else if n == "t" && !end {
                    in_t = true;
                }
            }
            Tok::Close(name) => {
                let n = local(name);
                if n == until {
                    break;
                } else if n == "rPh" {
                    skip -= 1;
                } else if n == "t" {
                    in_t = false;
                }
            }
            Tok::Text(s) if in_t && skip == 0 => out.push_str(s),
            _ => {}
        }
        *i += 1;
    }
    out
}

// ---------------------------------------------------------------- Excel

/// How a cell's number is shown, from its style.
#[derive(Clone, Copy, PartialEq, Debug)]
enum NumFmt {
    General,
    /// 1,234
    Grouped,
    Percent,
    Date,
    Time,
    DateTime,
}

fn read_xlsx(path: &Path) -> Result<Vec<Sheet>, String> {
    let mut zip = open_zip(path)?;
    let wb_xml = part(&mut zip, "xl/workbook.xml").ok_or("This isn't an Excel workbook.")?;
    let wb_rels = rels(&mut zip, "xl/workbook.xml");
    let mut sheets: Vec<(String, String)> = vec![];
    let mut date1904 = false;
    for t in tokens(&wb_xml) {
        if let Tok::Open { name, attrs, .. } = t {
            match local(name) {
                "sheet" => {
                    let id = rel_id(&attrs).unwrap_or_default();
                    if let Some(target) = wb_rels.get(id) {
                        let n = attr(&attrs, "name").unwrap_or("Sheet");
                        sheets.push((n.to_string(), target.clone()));
                    }
                }
                "workbookPr" => date1904 = matches!(attr(&attrs, "date1904"), Some("1" | "true")),
                _ => {}
            }
        }
    }
    let strings = part(&mut zip, "xl/sharedStrings.xml")
        .map(|x| shared_strings(&x))
        .unwrap_or_default();
    let formats = part(&mut zip, "xl/styles.xml")
        .map(|x| cell_formats(&x))
        .unwrap_or_default();
    let mut out = vec![];
    for (name, target) in sheets {
        let Some(xml) = part(&mut zip, &target) else {
            continue;
        };
        let (rows, cut) = sheet_rows(&xml, &strings, &formats, date1904);
        out.push(Sheet { name, rows, cut });
    }
    if out.is_empty() {
        return Err("This workbook has no sheets.".into());
    }
    Ok(out)
}

fn shared_strings(xml: &str) -> Vec<String> {
    let toks = tokens(xml);
    let mut out = vec![];
    let mut i = 0;
    while i < toks.len() {
        if let Tok::Open { name, end, .. } = &toks[i] {
            if local(name) == "si" {
                if *end {
                    out.push(String::new());
                } else {
                    i += 1;
                    out.push(texts_until(&toks, &mut i, "si"));
                }
            }
        }
        i += 1;
    }
    out
}

/// Each cell style's number format (by the style's place in `cellXfs`).
fn cell_formats(xml: &str) -> Vec<NumFmt> {
    let toks = tokens(xml);
    let mut custom: HashMap<u32, NumFmt> = HashMap::new();
    let mut out = vec![];
    let mut in_xfs = false;
    for t in &toks {
        match t {
            Tok::Open { name, attrs, end } => match local(name) {
                "numFmt" => {
                    if let (Some(id), Some(code)) = (
                        attr(attrs, "numFmtId").and_then(|s| s.parse().ok()),
                        attr(attrs, "formatCode"),
                    ) {
                        custom.insert(id, fmt_of_code(code));
                    }
                }
                "cellXfs" if !end => in_xfs = true,
                "xf" if in_xfs => {
                    let id: u32 = attr(attrs, "numFmtId")
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(0);
                    out.push(custom.get(&id).copied().unwrap_or_else(|| builtin_fmt(id)));
                }
                _ => {}
            },
            Tok::Close(name) if local(name) == "cellXfs" => in_xfs = false,
            _ => {}
        }
    }
    out
}

fn builtin_fmt(id: u32) -> NumFmt {
    match id {
        3 | 4 | 37..=40 => NumFmt::Grouped,
        9 | 10 => NumFmt::Percent,
        // 27-36 and 50-58 are dates in Korean, Japanese and Chinese Excel
        14..=17 | 27..=31 | 34..=36 | 50..=58 => NumFmt::Date,
        18..=21 | 32 | 33 | 45..=47 => NumFmt::Time,
        22 => NumFmt::DateTime,
        _ => NumFmt::General,
    }
}

/// A custom number format's kind, from its code ("yyyy-mm-dd", "#,##0", "0%").
fn fmt_of_code(code: &str) -> NumFmt {
    // what's quoted, escaped or in [brackets] (colors, locales) isn't a part
    let mut plain = String::new();
    let mut chars = code.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                for d in chars.by_ref() {
                    if d == '"' {
                        break;
                    }
                }
            }
            '[' => {
                for d in chars.by_ref() {
                    if d == ']' {
                        break;
                    }
                }
            }
            '\\' | '_' | '*' => {
                chars.next();
            }
            c => plain.push(c.to_ascii_lowercase()),
        }
    }
    // the first section only (positive numbers)
    let plain = plain.split(';').next().unwrap_or("");
    let date = plain.contains('y') || plain.contains('d');
    let time = plain.contains('h') || plain.contains('s');
    match (date, time) {
        (true, true) => NumFmt::DateTime,
        (true, false) => NumFmt::Date,
        (false, true) => NumFmt::Time,
        _ if plain.contains('%') => NumFmt::Percent,
        _ if plain.contains("#,#") || plain.contains("0,0") => NumFmt::Grouped,
        _ => NumFmt::General,
    }
}

/// "BC12" -> column 54 (0 for A).
fn column_of(cell_ref: &str) -> Option<usize> {
    let letters: String = cell_ref
        .chars()
        .take_while(|c| c.is_ascii_alphabetic())
        .collect();
    if letters.is_empty() {
        return None;
    }
    let mut n = 0usize;
    for c in letters.chars() {
        n = n * 26 + (c.to_ascii_uppercase() as usize - 'A' as usize + 1);
    }
    Some(n - 1)
}

fn sheet_rows(
    xml: &str,
    strings: &[String],
    formats: &[NumFmt],
    date1904: bool,
) -> (Vec<Vec<String>>, bool) {
    let toks = tokens(xml);
    let mut rows: Vec<Vec<String>> = vec![];
    let mut cut = false;
    let mut i = 0;
    while i < toks.len() {
        match &toks[i] {
            Tok::Open { name, attrs, end } if local(name) == "row" => {
                // rows can skip numbers: the empty ones in between stay
                let r: usize = attr(attrs, "r")
                    .and_then(|s| s.parse::<usize>().ok())
                    .map(|r| r.saturating_sub(1))
                    .unwrap_or(rows.len());
                if r >= MAX_ROWS {
                    cut = true;
                    break;
                }
                while rows.len() <= r {
                    rows.push(vec![]);
                }
                if *end {
                    i += 1;
                    continue;
                }
                i += 1;
                let mut col = 0usize;
                while i < toks.len() {
                    match &toks[i] {
                        Tok::Close(n) if local(n) == "row" => break,
                        Tok::Open { name, attrs, end } if local(name) == "c" => {
                            let c = attr(attrs, "r").and_then(column_of).unwrap_or(col);
                            col = c + 1;
                            let kind = attr(attrs, "t").unwrap_or("n").to_string();
                            let style: usize =
                                attr(attrs, "s").and_then(|s| s.parse().ok()).unwrap_or(0);
                            let (mut v, mut inline) = (String::new(), String::new());
                            if !end {
                                i += 1;
                                while i < toks.len() {
                                    match &toks[i] {
                                        Tok::Close(n) if local(n) == "c" => break,
                                        Tok::Open {
                                            name, end: false, ..
                                        } if local(name) == "v" => {
                                            i += 1;
                                            while let Some(Tok::Text(s)) = toks.get(i) {
                                                v.push_str(s);
                                                i += 1;
                                            }
                                            continue;
                                        }
                                        Tok::Open {
                                            name, end: false, ..
                                        } if local(name) == "is" => {
                                            i += 1;
                                            inline = texts_until(&toks, &mut i, "is");
                                        }
                                        _ => {}
                                    }
                                    i += 1;
                                }
                            }
                            if c >= MAX_COLS {
                                cut = true;
                            } else {
                                let shown = match kind.as_str() {
                                    "s" => v
                                        .trim()
                                        .parse::<usize>()
                                        .ok()
                                        .and_then(|k| strings.get(k).cloned())
                                        .unwrap_or_default(),
                                    "inlineStr" => inline,
                                    "b" => if v.trim() == "1" { "TRUE" } else { "FALSE" }.into(),
                                    "str" | "e" | "d" => v,
                                    _ => match v.trim().parse::<f64>() {
                                        Ok(n) => format_number(
                                            n,
                                            formats.get(style).copied().unwrap_or(NumFmt::General),
                                            date1904,
                                        ),
                                        Err(_) => v,
                                    },
                                };
                                let row = &mut rows[r];
                                while row.len() <= c {
                                    row.push(String::new());
                                }
                                row[c] = shown;
                            }
                        }
                        _ => {}
                    }
                    i += 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    // trailing empty cells, then trailing empty rows
    for r in &mut rows {
        while r.last().is_some_and(|c| c.is_empty()) {
            r.pop();
        }
    }
    while rows.last().is_some_and(|r| r.is_empty()) {
        rows.pop();
    }
    (rows, cut)
}

/// A cell's number as Excel shows it for the common formats.
fn format_number(n: f64, fmt: NumFmt, date1904: bool) -> String {
    match fmt {
        NumFmt::Date | NumFmt::Time | NumFmt::DateTime => {
            let base = if date1904 {
                chrono::NaiveDate::from_ymd_opt(1904, 1, 1)
            } else {
                // 1899-12-30 counts Excel's made-up 1900-02-29 for every
                // date from March 1900 on
                chrono::NaiveDate::from_ymd_opt(1899, 12, 30)
            };
            let Some(base) = base.and_then(|d| d.and_hms_opt(0, 0, 0)) else {
                return general(n);
            };
            let secs = (n * 86400.0).round() as i64;
            // a made-up cell's number can be far past any date (Duration
            // itself panics past about 292 million years)
            let Some(at) =
                chrono::Duration::try_seconds(secs).and_then(|d| base.checked_add_signed(d))
            else {
                return general(n);
            };
            match fmt {
                NumFmt::Date => at.format("%Y-%m-%d").to_string(),
                NumFmt::Time => at.format("%H:%M").to_string(),
                _ => at.format("%Y-%m-%d %H:%M").to_string(),
            }
        }
        NumFmt::Percent => format!("{}%", general(n * 100.0)),
        NumFmt::Grouped => {
            let s = general(n);
            let (int, frac) = s
                .split_once('.')
                .map_or((s.as_str(), None), |(a, b)| (a, Some(b)));
            let (sign, digits) = int.strip_prefix('-').map_or(("", int), |d| ("-", d));
            let mut g = String::new();
            for (k, ch) in digits.chars().enumerate() {
                if k > 0 && (digits.len() - k) % 3 == 0 {
                    g.push(',');
                }
                g.push(ch);
            }
            match frac {
                Some(f) => format!("{}{}.{}", sign, g, f),
                None => format!("{}{}", sign, g),
            }
        }
        NumFmt::General => general(n),
    }
}

/// A number with up to 10 significant digits and no trailing zeros, as
/// Excel's General format (0.30000000000000004 is 0.3).
fn general(n: f64) -> String {
    if !n.is_finite() {
        return n.to_string();
    }
    if n.fract() == 0.0 && n.abs() < 1e15 {
        return format!("{}", n as i64);
    }
    let mag = n.abs().log10().floor() as i32;
    let decimals = (9 - mag).clamp(0, 15) as usize;
    let s = format!("{:.*}", decimals, n);
    let s = if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    };
    if s == "-0" {
        "0".into()
    } else {
        s
    }
}

// ---------------------------------------------------------------- Word

fn read_docx(path: &Path) -> Result<Vec<Block>, String> {
    let mut zip = open_zip(path)?;
    let doc = part(&mut zip, "word/document.xml").ok_or("This isn't a Word document.")?;
    let headings = part(&mut zip, "word/styles.xml")
        .map(|x| heading_styles(&x))
        .unwrap_or_default();
    Ok(word_blocks(&doc, &headings))
}

/// Style id -> heading level, from styles.xml: "heading 1".."heading 6" and
/// "Title" by name (a Korean Word names the id "1" but the style "heading 1").
fn heading_styles(xml: &str) -> HashMap<String, u8> {
    let mut out = HashMap::new();
    let mut id: Option<String> = None;
    for t in tokens(xml) {
        match t {
            Tok::Open { name, attrs, .. } => match local(name) {
                "style" => id = attr(&attrs, "styleId").map(|s| s.to_string()),
                "name" => {
                    if let (Some(id), Some(n)) = (&id, attr(&attrs, "val")) {
                        let n = n.to_ascii_lowercase();
                        let level = if n == "title" {
                            Some(1)
                        } else {
                            n.strip_prefix("heading ")
                                .and_then(|l| l.trim().parse::<u8>().ok())
                                .map(|l| l.clamp(1, 3))
                        };
                        if let Some(l) = level {
                            out.insert(id.clone(), l);
                        }
                    }
                }
                _ => {}
            },
            Tok::Close(name) if local(name) == "style" => id = None,
            _ => {}
        }
    }
    out
}

fn word_blocks(xml: &str, headings: &HashMap<String, u8>) -> Vec<Block> {
    let toks = tokens(xml);
    let mut out = vec![];
    // tables being read (nested ones are kept as text in their cell)
    let mut table: Vec<Vec<String>> = vec![];
    let mut depth = 0usize;
    let mut cell = String::new();
    // the paragraph being read
    let mut text = String::new();
    let mut style: Option<u8> = None;
    let mut list: Option<u8> = None;
    let mut in_t = false;
    // how the paragraph's text looks: its largest size (half points) and
    // whether all of it is bold, for documents that make headings that way
    // instead of with heading styles
    let (mut run_sz, mut run_bold, mut in_rpr) = (0u32, false, false);
    let (mut para_sz, mut para_bold) = (0u32, true);
    // each plain paragraph's place in `out` with its (size, bold)
    let mut looks: Vec<(usize, u32, bool)> = vec![];
    for t in &toks {
        match t {
            Tok::Open { name, attrs, end } => match local(name) {
                "r" if !end => {
                    run_sz = 0;
                    run_bold = false;
                }
                "rPr" if !end => in_rpr = true,
                "b" if in_rpr => run_bold = !matches!(attr(attrs, "val"), Some("0" | "false")),
                "sz" if in_rpr => {
                    run_sz = attr(attrs, "val").and_then(|v| v.parse().ok()).unwrap_or(0)
                }
                "tbl" if !end => {
                    depth += 1;
                    if depth == 1 {
                        table.clear();
                    }
                }
                "tr" if !end && depth == 1 => table.push(vec![]),
                "tc" if !end && depth == 1 => cell.clear(),
                "p" if !end => {
                    text.clear();
                    style = None;
                    list = None;
                    para_sz = 0;
                    para_bold = true;
                }
                // an empty paragraph: a gap
                "p" if depth == 0 => out.push(Block::Para(String::new())),
                "pStyle" => style = attr(attrs, "val").and_then(|v| headings.get(v)).copied(),
                "ilvl" => list = attr(attrs, "val").and_then(|v| v.parse().ok()).or(Some(0)),
                "numPr" => list = list.or(Some(0)),
                "t" if !end => in_t = true,
                "tab" => text.push('\t'),
                "br" | "cr" => text.push('\n'),
                _ => {}
            },
            Tok::Close(name) => match local(name) {
                "t" => in_t = false,
                "rPr" => in_rpr = false,
                "p" => {
                    let s = text.trim_end().to_string();
                    if depth > 0 {
                        if !cell.is_empty() {
                            cell.push('\n');
                        }
                        cell.push_str(&s);
                    } else if let Some(l) = style.filter(|_| !s.is_empty()) {
                        out.push(Block::Heading(l, s));
                    } else if let Some(l) = list.filter(|_| !s.is_empty()) {
                        out.push(Block::Bullet(l.min(6), s));
                    } else if let Some(item) = typed_bullet(&s) {
                        // "\t•\tText": a list typed out (or saved so by an app)
                        out.push(Block::Bullet(0, item.to_string()));
                    } else {
                        if !s.trim().is_empty() {
                            looks.push((out.len(), para_sz, para_bold));
                        }
                        out.push(Block::Para(s));
                    }
                    text.clear();
                }
                "tc" if depth == 1 => {
                    if let Some(row) = table.last_mut() {
                        row.push(std::mem::take(&mut cell));
                    }
                }
                "tbl" => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        out.push(Block::Table(std::mem::take(&mut table)));
                    }
                }
                _ => {}
            },
            Tok::Text(s) if in_t => {
                if !s.trim().is_empty() {
                    para_sz = para_sz.max(run_sz);
                    para_bold &= run_bold;
                }
                text.push_str(s)
            }
            _ => {}
        }
    }
    looks_like_headings(&mut out, &looks);
    tidy_gaps(out)
}

/// Runs of empty paragraphs made one gap, none at the start or the end.
fn tidy_gaps(out: Vec<Block>) -> Vec<Block> {
    let mut blocks: Vec<Block> = vec![];
    for b in out {
        let empty = matches!(&b, Block::Para(s) if s.is_empty());
        let last_empty =
            matches!(blocks.last(), Some(Block::Para(s)) if s.is_empty()) || blocks.is_empty();
        if !(empty && last_empty) {
            blocks.push(b);
        }
    }
    while matches!(blocks.last(), Some(Block::Para(s)) if s.is_empty()) {
        blocks.pop();
    }
    blocks
}

/// The text of a typed list item ("\t•\tMilk", "◦ Eggs"), None otherwise.
fn typed_bullet(s: &str) -> Option<&str> {
    let t = s.trim_start();
    let rest = t.strip_prefix(['•', '◦', '▪', '·'])?;
    rest.starts_with([' ', '\t'])
        .then(|| rest.trim_start())
        .filter(|r| !r.is_empty())
}

/// Plain paragraphs set much larger than the text around them, or bold and
/// larger, and short, become headings: many documents (and apps that save
/// Word files) make headings that way rather than with heading styles.
fn looks_like_headings(out: &mut [Block], looks: &[(usize, u32, bool)]) {
    // the body text's size: the size most of the text is in
    let mut counts: HashMap<u32, usize> = HashMap::new();
    for (i, sz, _) in looks {
        if let Block::Para(s) = &out[*i] {
            *counts.entry(*sz).or_default() += s.chars().count();
        }
    }
    let Some(body) = counts
        .into_iter()
        .max_by_key(|(_, n)| *n)
        .map(|(sz, _)| sz)
        .filter(|sz| *sz > 0)
    else {
        return;
    };
    for (i, sz, bold) in looks {
        let Block::Para(s) = &out[*i] else {
            continue;
        };
        let ratio = *sz as f32 / body as f32;
        if s.chars().count() > 120
            || s.contains('\n')
            || !(ratio >= 1.4 || (*bold && ratio >= 1.15))
        {
            continue;
        }
        let level = if ratio >= 1.7 {
            1
        } else if ratio >= 1.35 {
            2
        } else {
            3
        };
        out[*i] = Block::Heading(level, s.trim().to_string());
    }
}

// ---------------------------------------------------------------- PowerPoint

fn read_pptx(path: &Path) -> Result<Vec<Block>, String> {
    let mut zip = open_zip(path)?;
    let pres = part(&mut zip, "ppt/presentation.xml").ok_or("This isn't a presentation.")?;
    let pres_rels = rels(&mut zip, "ppt/presentation.xml");
    let slides: Vec<String> = tokens(&pres)
        .into_iter()
        .filter_map(|t| match t {
            Tok::Open { name, attrs, .. } if local(name) == "sldId" => {
                rel_id(&attrs).and_then(|id| pres_rels.get(id)).cloned()
            }
            _ => None,
        })
        .collect();
    let mut out = vec![];
    for (n, target) in slides.iter().enumerate() {
        out.push(Block::Slide(n + 1));
        if let Some(xml) = part(&mut zip, target) {
            out.extend(slide_blocks(&xml));
        }
    }
    if slides.is_empty() {
        return Err("This presentation has no slides.".into());
    }
    Ok(out)
}

/// A slide's text: the title placeholder as a heading, the rest as
/// paragraphs (indented ones as list items).
fn slide_blocks(xml: &str) -> Vec<Block> {
    let toks = tokens(xml);
    let mut out = vec![];
    let mut title = false;
    let mut text = String::new();
    let mut level: Option<u8> = None;
    let mut in_t = false;
    for t in &toks {
        match t {
            Tok::Open { name, attrs, end } => match local(name) {
                "sp" if !end => title = false,
                "ph" => {
                    title = matches!(attr(attrs, "type"), Some("title" | "ctrTitle"));
                }
                "p" if !end => {
                    text.clear();
                    level = None;
                }
                "pPr" => level = attr(attrs, "lvl").and_then(|l| l.parse().ok()),
                "t" if !end => in_t = true,
                "br" => text.push('\n'),
                _ => {}
            },
            Tok::Close(name) => match local(name) {
                "t" => in_t = false,
                "p" => {
                    let s = text.trim().to_string();
                    if !s.is_empty() {
                        out.push(if title {
                            Block::Heading(2, s)
                        } else if let Some(l) = level.filter(|l| *l > 0) {
                            Block::Bullet(l.min(6), s)
                        } else {
                            Block::Para(s)
                        });
                    }
                }
                _ => {}
            },
            Tok::Text(s) if in_t => text.push_str(s),
            _ => {}
        }
    }
    out
}

// ------------------------------------------------------------------ PDF

#[cfg(any(target_os = "macos", target_os = "ios"))]
mod pdf {
    use crate::media::Rgba;
    use std::ffi::c_void;
    use std::path::Path;

    pub const SUPPORTED: bool = true;

    type CFRef = *const c_void;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct CGPoint {
        x: f64,
        y: f64,
    }
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct CGSize {
        w: f64,
        h: f64,
    }
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct CGRect {
        origin: CGPoint,
        size: CGSize,
    }
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct CGAffineTransform {
        a: f64,
        b: f64,
        c: f64,
        d: f64,
        tx: f64,
        ty: f64,
    }

    /// kCGPDFCropBox: the part of the page meant to be seen.
    const CROP_BOX: i32 = 1;

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFURLCreateFromFileSystemRepresentation(
            alloc: CFRef,
            buf: *const u8,
            len: isize,
            is_dir: u8,
        ) -> CFRef;
        fn CFRelease(cf: CFRef);
    }
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGPDFDocumentCreateWithURL(url: CFRef) -> CFRef;
        fn CGPDFDocumentRelease(doc: CFRef);
        fn CGPDFDocumentIsUnlocked(doc: CFRef) -> bool;
        fn CGPDFDocumentGetNumberOfPages(doc: CFRef) -> usize;
        fn CGPDFDocumentGetPage(doc: CFRef, n: usize) -> CFRef;
        fn CGPDFPageGetBoxRect(page: CFRef, b: i32) -> CGRect;
        fn CGPDFPageGetRotationAngle(page: CFRef) -> i32;
        fn CGPDFPageGetDrawingTransform(
            page: CFRef,
            b: i32,
            rect: CGRect,
            rotate: i32,
            preserve_aspect: bool,
        ) -> CGAffineTransform;
        fn CGColorSpaceCreateDeviceRGB() -> CFRef;
        fn CGBitmapContextCreate(
            data: *mut c_void,
            w: usize,
            h: usize,
            bits: usize,
            row: usize,
            space: CFRef,
            info: u32,
        ) -> CFRef;
        fn CGContextSetRGBFillColor(ctx: CFRef, r: f64, g: f64, b: f64, a: f64);
        fn CGContextFillRect(ctx: CFRef, rect: CGRect);
        fn CGContextScaleCTM(ctx: CFRef, sx: f64, sy: f64);
        fn CGContextConcatCTM(ctx: CFRef, t: CGAffineTransform);
        fn CGContextDrawPDFPage(ctx: CFRef, page: CFRef);
    }

    /// An open PDF, closed when dropped.
    pub struct Doc(CFRef);

    impl Drop for Doc {
        fn drop(&mut self) {
            unsafe { CGPDFDocumentRelease(self.0) }
        }
    }

    pub fn open(path: &Path) -> Result<Doc, String> {
        use std::os::unix::ffi::OsStrExt;
        let bytes = path.as_os_str().as_bytes();
        unsafe {
            let url = CFURLCreateFromFileSystemRepresentation(
                std::ptr::null(),
                bytes.as_ptr(),
                bytes.len() as isize,
                0,
            );
            if url.is_null() {
                return Err("Can't read this file.".into());
            }
            let doc = CGPDFDocumentCreateWithURL(url);
            CFRelease(url);
            if doc.is_null() {
                return Err("This PDF is damaged or isn't a PDF.".into());
            }
            let doc = Doc(doc);
            if !CGPDFDocumentIsUnlocked(doc.0) {
                return Err("This PDF has a password.".into());
            }
            Ok(doc)
        }
    }

    /// A page's size in points as it's shown (turned by its rotation).
    unsafe fn size(page: CFRef) -> (f64, f64) {
        let r = CGPDFPageGetBoxRect(page, CROP_BOX);
        let (w, h) = (r.size.w.abs(), r.size.h.abs());
        if CGPDFPageGetRotationAngle(page).rem_euclid(180) == 90 {
            (h, w)
        } else {
            (w, h)
        }
    }

    impl Doc {
        pub fn sizes(&self) -> Result<Vec<(f32, f32)>, String> {
            let doc = self;
            unsafe {
                let n = CGPDFDocumentGetNumberOfPages(doc.0);
                if n == 0 {
                    return Err("This PDF has no pages.".into());
                }
                Ok((1..=n)
                    .map(|i| {
                        let page = CGPDFDocumentGetPage(doc.0, i);
                        if page.is_null() {
                            (612.0, 792.0)
                        } else {
                            let (w, h) = size(page);
                            (w.max(1.0) as f32, h.max(1.0) as f32)
                        }
                    })
                    .collect())
            }
        }

        pub fn render(&self, index: usize, width: u32) -> Option<Rgba> {
            let doc = self;
            unsafe {
                let page = CGPDFDocumentGetPage(doc.0, index + 1);
                if page.is_null() {
                    return None;
                }
                let (pw, ph) = size(page);
                if pw < 1.0 || ph < 1.0 {
                    return None;
                }
                let scale = width as f64 / pw;
                let (w, h) = (
                    width as usize,
                    ((ph * scale).round() as usize).clamp(1, 8192),
                );
                let mut px = vec![0u8; w * h * 4];
                let space = CGColorSpaceCreateDeviceRGB();
                // kCGImageAlphaPremultipliedLast: R G B A
                let ctx =
                    CGBitmapContextCreate(px.as_mut_ptr() as *mut c_void, w, h, 8, w * 4, space, 1);
                CFRelease(space);
                if ctx.is_null() {
                    return None;
                }
                CGContextSetRGBFillColor(ctx, 1.0, 1.0, 1.0, 1.0);
                CGContextFillRect(
                    ctx,
                    CGRect {
                        origin: CGPoint::default(),
                        size: CGSize {
                            w: w as f64,
                            h: h as f64,
                        },
                    },
                );
                // the drawing transform turns and moves the page into a box of
                // its own size (it never scales up): the scale comes first
                CGContextScaleCTM(ctx, scale, scale);
                let t = CGPDFPageGetDrawingTransform(
                    page,
                    CROP_BOX,
                    CGRect {
                        origin: CGPoint::default(),
                        size: CGSize { w: pw, h: ph },
                    },
                    0,
                    true,
                );
                CGContextConcatCTM(ctx, t);
                CGContextDrawPDFPage(ctx, page);
                CFRelease(ctx);
                Some(Rgba {
                    w: w as u32,
                    h: h as u32,
                    px,
                })
            }
        }
    }
}

#[cfg(windows)]
mod pdf {
    use crate::media::Rgba;
    use std::path::Path;
    use windows::core::HSTRING;
    use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
    use windows::Storage::StorageFile;
    use windows::Storage::Streams::{DataReader, InMemoryRandomAccessStream};

    pub const SUPPORTED: bool = true;

    /// An open PDF.
    pub struct Doc(PdfDocument);

    pub fn open(path: &Path) -> Result<Doc, String> {
        // the worker thread talks to Windows Runtime objects
        unsafe {
            let _ = windows::Win32::System::WinRT::RoInitialize(
                windows::Win32::System::WinRT::RO_INIT_MULTITHREADED,
            );
        }
        let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))
            .and_then(|op| op.get())
            .map_err(|_| "Can't read this file.".to_string())?;
        PdfDocument::LoadFromFileAsync(&file)
            .and_then(|op| op.get())
            .map(Doc)
            .map_err(|e| {
                // HRESULT_FROM_WIN32(ERROR_WRONG_PASSWORD)
                if e.code().0 as u32 == 0x8007_052B {
                    "This PDF has a password.".to_string()
                } else {
                    "This PDF is damaged or isn't a PDF.".to_string()
                }
            })
    }

    impl Doc {
        pub fn sizes(&self) -> Result<Vec<(f32, f32)>, String> {
            let doc = &self.0;
            let n = doc.PageCount().unwrap_or(0);
            if n == 0 {
                return Err("This PDF has no pages.".into());
            }
            Ok((0..n)
                .map(|i| {
                    doc.GetPage(i)
                        .and_then(|p| p.Size())
                        // Windows gives the size in 1/96 inch; PDF points are 1/72
                        .map(|s| (s.Width.max(1.0) * 0.75, s.Height.max(1.0) * 0.75))
                        .unwrap_or((612.0, 792.0))
                })
                .collect())
        }

        pub fn render(&self, index: usize, width: u32) -> Option<Rgba> {
            let page = self.0.GetPage(index as u32).ok()?;
            let size = page.Size().ok()?;
            let height = ((size.Height / size.Width.max(1.0)) * width as f32).round() as u32;
            let opts = PdfPageRenderOptions::new().ok()?;
            opts.SetDestinationWidth(width).ok()?;
            opts.SetDestinationHeight(height.clamp(1, 8192)).ok()?;
            let stream = InMemoryRandomAccessStream::new().ok()?;
            page.RenderWithOptionsToStreamAsync(&stream, &opts)
                .ok()?
                .get()
                .ok()?;
            let len = stream.Size().ok()? as u32;
            let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0).ok()?).ok()?;
            reader.LoadAsync(len).ok()?.get().ok()?;
            let mut png = vec![0u8; len as usize];
            reader.ReadBytes(&mut png).ok()?;
            let img = image::load_from_memory_with_format(&png, image::ImageFormat::Png)
                .ok()?
                .to_rgba8();
            let (w, h) = img.dimensions();
            let mut px = img.into_raw();
            // premultiplied, as every Rgba is (pages are opaque, but to be sure)
            for p in px.chunks_exact_mut(4) {
                let a = p[3] as u16;
                if a < 255 {
                    for c in &mut p[..3] {
                        *c = (*c as u16 * a / 255) as u8;
                    }
                }
            }
            Some(Rgba { w, h, px })
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "ios", windows)))]
mod pdf {
    use crate::media::Rgba;
    use std::path::Path;

    pub const SUPPORTED: bool = false;

    pub struct Doc;

    pub fn open(_: &Path) -> Result<Doc, String> {
        Err("PDFs can't be previewed on this system.".into())
    }

    impl Doc {
        pub fn sizes(&self) -> Result<Vec<(f32, f32)>, String> {
            Err("PDFs can't be previewed on this system.".into())
        }

        pub fn render(&self, _: usize, _: u32) -> Option<Rgba> {
            None
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::Write;

    fn dir() -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!(
            "wb-preview-{}-{}",
            std::process::id(),
            web_time::SystemTime::now()
                .duration_since(web_time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        wb_fs::create_dir_all(&d).unwrap();
        d
    }

    /// An Office file (a zip) of `parts`.
    pub(crate) fn office(path: &Path, parts: &[(&str, &str)]) {
        let mut w = zip::ZipWriter::new(wb_fs::File::create(path).unwrap());
        let opts = zip::write::SimpleFileOptions::default();
        for (name, body) in parts {
            w.start_file(*name, opts).unwrap();
            w.write_all(body.as_bytes()).unwrap();
        }
        w.finish().unwrap();
    }

    #[test]
    fn an_svg_is_one_page_drawn_on_white_without_outside_pictures() {
        let p = dir().join("box.svg");
        wb_fs::write(
            &p,
            r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="200" height="100">
            <rect x="0" y="0" width="100" height="100" fill="#ff0000"/>
            <image x="100" y="0" width="100" height="100" xlink:href="/etc/passwd"/>
            </svg>"##,
        )
        .unwrap();
        assert_eq!(kind_of("Logo.SVG"), Some(Kind::Svg));
        assert_eq!(
            load(&p, Kind::Svg).unwrap(),
            Content::Pdf {
                pages: vec![(200.0, 100.0)]
            }
        );
        let doc = PageDoc::open(&p, Kind::Svg).unwrap();
        let img = doc.page(0, 400).unwrap();
        assert_eq!((img.w, img.h), (400, 200));
        let px = |x: u32, y: u32| {
            let i = ((y * img.w + x) * 4) as usize;
            [img.px[i], img.px[i + 1], img.px[i + 2], img.px[i + 3]]
        };
        assert_eq!(px(50, 100), [255, 0, 0, 255], "the red square");
        assert_eq!(
            px(300, 100),
            [255, 255, 255, 255],
            "white, no outside picture"
        );
        assert!(doc.page(1, 400).is_none(), "one page");
        wb_fs::write(dir().join("bad.svg"), "not svg").unwrap();
        assert!(load(&dir().join("bad.svg"), Kind::Svg).is_err());
    }

    #[test]
    fn a_zip_lists_its_folders_and_files_as_a_tree() {
        let p = dir().join("bundle.zip");
        office(
            &p,
            &[
                ("top.txt", "12345"),
                ("docs/b.txt", "ab"),
                ("docs/a/c.md", "abc"),
                ("__MACOSX/docs/._b.txt", "x"),
                ("docs/.DS_Store", "x"),
                ("보고서/요약.txt", "가"),
            ],
        );
        assert_eq!(kind_of("Bundle.ZIP"), Some(Kind::Archive));
        let Content::Archive {
            entries,
            files,
            bytes,
            cut,
        } = load(&p, Kind::Archive).unwrap()
        else {
            panic!("not a list")
        };
        let shown: Vec<(u8, &str, Option<u64>)> = entries
            .iter()
            .map(|e| (e.depth, e.name.as_str(), e.size))
            .collect();
        assert_eq!(
            shown,
            vec![
                (0, "docs", None),
                (1, "a", None),
                (2, "c.md", Some(3)),
                (1, "b.txt", Some(2)),
                (0, "보고서", None),
                (1, "요약.txt", Some(3)),
                (0, "top.txt", Some(5)),
            ]
        );
        assert_eq!((files, bytes, cut), (4, 13, false));
    }

    #[test]
    fn kinds_come_from_the_name() {
        assert_eq!(kind_of("Plan.MD"), Some(Kind::Markdown));
        assert_eq!(kind_of("sales.xlsx"), Some(Kind::Sheet));
        assert_eq!(kind_of("list.csv"), Some(Kind::Table));
        assert_eq!(kind_of("memo.docx"), Some(Kind::Word));
        assert_eq!(kind_of("deck.pptx"), Some(Kind::Slides));
        assert_eq!(kind_of("notes.txt"), Some(Kind::Text));
        assert_eq!(kind_of("run.command"), None);
        assert_eq!(kind_of("setup.exe"), None);
        assert_eq!(kind_of("old.xls"), None);
        assert_eq!(kind_of("README"), None);
        assert_eq!(
            kind_of("a.pdf"),
            pdf::SUPPORTED.then_some(Kind::Pdf),
            "a PDF only where the system draws it"
        );
    }

    #[test]
    fn text_is_read_in_utf8_utf16_and_the_korean_code_page() {
        assert_eq!(decode_text("안녕".as_bytes(), false), "안녕");
        assert_eq!(decode_text(b"\xEF\xBB\xBFhi", false), "hi");
        assert_eq!(decode_text(b"\xFF\xFEh\0i\0", false), "hi");
        // "안녕" in CP949 (what Excel saves a CSV in on a Korean PC)
        assert_eq!(decode_text(&[0xBE, 0xC8, 0xB3, 0xE7], false), "안녕");
        // cut in the middle of "녕": what came before it
        let b = "안녕".as_bytes();
        assert_eq!(decode_text(&b[..4], true), "안");
    }

    #[test]
    fn long_text_is_cut_and_says_so() {
        let d = dir();
        let p = d.join("big.txt");
        wb_fs::write(&p, "a".repeat(MAX_TEXT + 10)).unwrap();
        match load(&p, Kind::Text).unwrap() {
            Content::Text { text, cut } => {
                assert!(cut);
                assert_eq!(text.len(), MAX_TEXT);
            }
            c => panic!("{:?}", c),
        }
        let p = d.join("small.md");
        wb_fs::write(&p, "# Hi\n- one").unwrap();
        assert_eq!(
            load(&p, Kind::Markdown).unwrap(),
            Content::Text {
                text: "# Hi\n- one".into(),
                cut: false
            }
        );
    }

    #[test]
    fn csv_and_tsv_become_tables() {
        let d = dir();
        let p = d.join("a.csv");
        wb_fs::write(&p, "name,note\n\"Kim, J\",\"says \"\"hi\"\"\"\n").unwrap();
        let Content::Sheets(s) = load(&p, Kind::Table).unwrap() else {
            panic!()
        };
        assert_eq!(
            s[0].rows,
            vec![vec!["name", "note"], vec!["Kim, J", "says \"hi\""]]
        );
        let p = d.join("a.tsv");
        wb_fs::write(&p, "a\tb\n1\t2").unwrap();
        let Content::Sheets(s) = load(&p, Kind::Table).unwrap() else {
            panic!()
        };
        assert_eq!(s[0].rows, vec![vec!["a", "b"], vec!["1", "2"]]);
    }

    #[test]
    fn xml_pieces_and_entities() {
        let t = tokens(
            r#"<?xml version="1.0"?><!-- c --><a x="1 &amp; 2" y='>'>A &lt;b&gt; &#xAC00;<b/></a>"#,
        );
        assert_eq!(
            t,
            vec![
                Tok::Open {
                    name: "a",
                    attrs: vec![("x", "1 & 2".into()), ("y", ">".into())],
                    end: false
                },
                Tok::Text("A <b> 가".into()),
                Tok::Open {
                    name: "b",
                    attrs: vec![],
                    end: true
                },
                Tok::Close("a"),
            ]
        );
        assert_eq!(
            resolve("xl", "worksheets/sheet1.xml"),
            "xl/worksheets/sheet1.xml"
        );
        assert_eq!(resolve("ppt/slides", "../media/a.png"), "ppt/media/a.png");
        assert_eq!(resolve("xl", "/xl/worksheets/s.xml"), "xl/worksheets/s.xml");
    }

    pub(crate) const WORKBOOK: &str = r#"<workbook xmlns:r="r"><sheets><sheet name="Sales" sheetId="1" r:id="rId1"/><sheet name="Empty" sheetId="2" r:id="rId2"/></sheets></workbook>"#;
    pub(crate) const WORKBOOK_RELS: &str = r#"<Relationships><Relationship Id="rId1" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Target="/xl/worksheets/sheet2.xml"/></Relationships>"#;
    pub(crate) const STRINGS: &str = r#"<sst><si><t>Item</t></si><si><r><t>Pri</t></r><r><t>ce</t></r></si><si><t>사과</t><rPh><t>さ</t></rPh></si><si><t>When</t></si></sst>"#;
    pub(crate) const STYLES: &str = r#"<styleSheet><numFmts><numFmt numFmtId="164" formatCode="yyyy&quot;년&quot; m&quot;월&quot; d&quot;일&quot;"/></numFmts><cellXfs count="4"><xf numFmtId="0"/><xf numFmtId="3"/><xf numFmtId="164"/><xf numFmtId="9"/></cellXfs></styleSheet>"#;
    pub(crate) const SHEET1: &str = r#"<worksheet><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c><c r="D1" t="s"><v>3</v></c></row><row r="3"><c r="A3" t="s"><v>2</v></c><c r="B3" s="1"><v>1234567.5</v></c><c r="C3" s="3"><v>0.25</v></c><c r="D3" s="2"><v>45658</v></c><c r="E3" t="inlineStr"><is><t>note</t></is></c><c r="F3" t="b"><v>1</v></c><c r="G3"><v>0.30000000000000004</v></c></row></sheetData></worksheet>"#;

    #[test]
    fn excel_sheets_show_text_numbers_and_dates() {
        let d = dir();
        let p = d.join("sales.xlsx");
        office(
            &p,
            &[
                ("xl/workbook.xml", WORKBOOK),
                ("xl/_rels/workbook.xml.rels", WORKBOOK_RELS),
                ("xl/sharedStrings.xml", STRINGS),
                ("xl/styles.xml", STYLES),
                ("xl/worksheets/sheet1.xml", SHEET1),
                (
                    "xl/worksheets/sheet2.xml",
                    "<worksheet><sheetData/></worksheet>",
                ),
            ],
        );
        let Content::Sheets(s) = load(&p, Kind::Sheet).unwrap() else {
            panic!()
        };
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].name, "Sales");
        assert_eq!(
            s[0].rows,
            vec![
                vec!["Item", "Price", "", "When"],
                vec![],
                vec![
                    "사과",
                    "1,234,567.5",
                    "25%",
                    "2025-01-01",
                    "note",
                    "TRUE",
                    "0.3"
                ],
            ]
        );
        assert!(s[1].rows.is_empty());
        assert!(!s[0].cut);
    }

    #[test]
    fn number_formats() {
        assert_eq!(general(3.0), "3");
        assert_eq!(general(-0.5), "-0.5");
        assert_eq!(general(1.0 / 3.0), "0.3333333333");
        assert_eq!(format_number(-1234.0, NumFmt::Grouped, false), "-1,234");
        assert_eq!(
            format_number(45658.75, NumFmt::DateTime, false),
            "2025-01-01 18:00"
        );
        assert_eq!(format_number(0.5, NumFmt::Time, false), "12:00");
        // a date cell with a number past any date shows the number
        for n in [1e300, -1e300, f64::INFINITY, 1e12] {
            assert_eq!(format_number(n, NumFmt::Date, false), general(n));
        }
        assert_eq!(fmt_of_code("[$-412]yyyy-mm-dd"), NumFmt::Date);
        assert_eq!(fmt_of_code("#,##0.00\"원\""), NumFmt::Grouped);
        assert_eq!(fmt_of_code("0.0%"), NumFmt::Percent);
        assert_eq!(fmt_of_code("h:mm AM/PM"), NumFmt::Time);
        assert_eq!(column_of("A1"), Some(0));
        assert_eq!(column_of("AA10"), Some(26));
    }

    pub(crate) const DOCUMENT: &str = r#"<w:document xmlns:w="w"><w:body>
<w:p><w:pPr><w:pStyle w:val="1"/></w:pPr><w:r><w:t>회의록</w:t></w:r></w:p>
<w:p><w:r><w:t xml:space="preserve">Hello </w:t></w:r><w:r><w:t>world</w:t></w:r></w:p>
<w:p/><w:p/>
<w:p><w:pPr><w:numPr><w:ilvl w:val="1"/></w:numPr></w:pPr><w:r><w:t>Point</w:t></w:r></w:p>
<w:tbl><w:tr><w:tc><w:p><w:r><w:t>A</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>B</w:t></w:r></w:p><w:p><w:r><w:t>C</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
</w:body></w:document>"#;
    pub(crate) const WORD_STYLES: &str = r#"<w:styles xmlns:w="w"><w:style w:styleId="1"><w:name w:val="heading 1"/></w:style><w:style w:styleId="a"><w:name w:val="Normal"/></w:style></w:styles>"#;

    #[test]
    fn word_documents_show_headings_paragraphs_lists_and_tables() {
        let d = dir();
        let p = d.join("memo.docx");
        office(
            &p,
            &[
                ("word/document.xml", DOCUMENT),
                ("word/styles.xml", WORD_STYLES),
            ],
        );
        assert_eq!(
            load(&p, Kind::Word).unwrap(),
            Content::Blocks(vec![
                Block::Heading(1, "회의록".into()),
                Block::Para("Hello world".into()),
                Block::Para(String::new()),
                Block::Bullet(1, "Point".into()),
                Block::Table(vec![vec!["A".into(), "B\nC".into()]]),
            ])
        );
    }

    #[test]
    fn large_bold_lines_and_typed_bullets_read_as_headings_and_lists() {
        let run = |sz: u32, bold: bool, t: &str| {
            format!(
                "<w:p><w:r><w:rPr><w:sz w:val=\"{}\"/>{}</w:rPr><w:t>{}</w:t></w:r></w:p>",
                sz,
                if bold { "<w:b/>" } else { "" },
                t
            )
        };
        let xml = format!(
            "<w:document><w:body>{}{}{}{}{}</w:body></w:document>",
            run(64, true, "Report"),
            run(
                34,
                false,
                "Sales went up this quarter, more than the last one."
            ),
            run(52, true, "Summary"),
            run(34, false, "\t•\tNew customers 1,240"),
            run(34, true, "A bold sentence of body size."),
        );
        assert_eq!(
            word_blocks(&xml, &HashMap::new()),
            vec![
                Block::Heading(1, "Report".into()),
                Block::Para("Sales went up this quarter, more than the last one.".into()),
                Block::Heading(2, "Summary".into()),
                Block::Bullet(0, "New customers 1,240".into()),
                Block::Para("A bold sentence of body size.".into()),
            ]
        );
    }

    pub(crate) const PRESENTATION: &str = r#"<p:presentation xmlns:p="p" xmlns:r="r"><p:sldIdLst><p:sldId id="256" r:id="rId2"/><p:sldId id="257" r:id="rId3"/></p:sldIdLst></p:presentation>"#;
    pub(crate) const PRES_RELS: &str = r#"<Relationships><Relationship Id="rId2" Target="slides/slide1.xml"/><Relationship Id="rId3" Target="slides/slide2.xml"/></Relationships>"#;
    pub(crate) const SLIDE1: &str = r#"<p:sld xmlns:p="p" xmlns:a="a"><p:cSld><p:spTree><p:sp><p:nvSpPr><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:txBody><a:p><a:r><a:t>Q4 Plan</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:nvPr><p:ph idx="1"/></p:nvPr></p:nvSpPr><p:txBody><a:p><a:r><a:t>Grow</a:t></a:r></a:p><a:p><a:pPr lvl="1"/><a:r><a:t>Hire</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#;

    #[test]
    fn presentations_show_each_slides_text() {
        let d = dir();
        let p = d.join("deck.pptx");
        office(
            &p,
            &[
                ("ppt/presentation.xml", PRESENTATION),
                ("ppt/_rels/presentation.xml.rels", PRES_RELS),
                ("ppt/slides/slide1.xml", SLIDE1),
                ("ppt/slides/slide2.xml", "<p:sld/>"),
            ],
        );
        assert_eq!(
            load(&p, Kind::Slides).unwrap(),
            Content::Blocks(vec![
                Block::Slide(1),
                Block::Heading(2, "Q4 Plan".into()),
                Block::Para("Grow".into()),
                Block::Bullet(1, "Hire".into()),
                Block::Slide(2),
            ])
        );
    }

    #[test]
    fn a_file_that_isnt_what_its_name_says_is_an_error_not_a_crash() {
        let d = dir();
        let p = d.join("fake.xlsx");
        wb_fs::write(&p, "not a zip").unwrap();
        assert!(load(&p, Kind::Sheet).is_err());
        assert!(load(&p, Kind::Word).is_err());
        let p2 = d.join("fake.pdf");
        wb_fs::write(&p2, "not a pdf").unwrap();
        assert!(load(&p2, Kind::Pdf).is_err());
    }

    /// A one-page PDF, 200 x 100 points, with a black square at its left
    /// (with the cross-reference table CoreGraphics wants, so it needn't
    /// repair it and say so).
    pub(crate) fn tiny_pdf() -> Vec<u8> {
        pdf_of(&[
            "<< /Type /Catalog /Pages 2 0 R >>",
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Contents 4 0 R >>",
            "<< /Length 24 >>\nstream\n0 0 0 rg 0 0 50 100 re f\nendstream",
        ])
    }

    /// A PDF of two pages, a wide one and a tall one.
    pub(crate) fn two_page_pdf() -> Vec<u8> {
        pdf_of(&[
            "<< /Type /Catalog /Pages 2 0 R >>",
            "<< /Type /Pages /Kids [3 0 R 5 0 R] /Count 2 >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Contents 4 0 R >>",
            "<< /Length 24 >>\nstream\n0 0 0 rg 0 0 50 100 re f\nendstream",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 200] /Contents 4 0 R >>",
        ])
    }

    /// A PDF file of these objects (numbered from 1), with its table of
    /// where each starts.
    fn pdf_of(objs: &[&str]) -> Vec<u8> {
        let mut out = String::from("%PDF-1.4\n");
        let mut at = vec![];
        for (i, o) in objs.iter().enumerate() {
            at.push(out.len());
            out.push_str(&format!("{} 0 obj\n{}\nendobj\n", i + 1, o));
        }
        let xref = out.len();
        out.push_str(&format!(
            "xref\n0 {}\n0000000000 65535 f \n",
            objs.len() + 1
        ));
        for a in at {
            out.push_str(&format!("{:010} 00000 n \n", a));
        }
        out.push_str(&format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n",
            objs.len() + 1,
            xref
        ));
        out.into_bytes()
    }

    #[test]
    #[cfg_attr(not(target_os = "macos"), ignore = "draws PDFs with CoreGraphics")]
    fn pdf_pages_are_drawn_on_white() {
        let d = dir();
        let p = d.join("tiny.pdf");
        wb_fs::write(&p, tiny_pdf()).unwrap();
        assert_eq!(
            load(&p, Kind::Pdf).unwrap(),
            Content::Pdf {
                pages: vec![(200.0, 100.0)]
            }
        );
        let img = pdf_page(&p, 0, 400).unwrap();
        assert_eq!((img.w, img.h), (400, 200));
        let at = |x: u32, y: u32| {
            let i = ((y * img.w + x) * 4) as usize;
            [img.px[i], img.px[i + 1], img.px[i + 2]]
        };
        assert_eq!(at(10, 100), [0, 0, 0], "the square");
        assert_eq!(at(300, 100), [255, 255, 255], "white paper");
        assert!(pdf_page(&p, 5, 400).is_none());
    }
}
