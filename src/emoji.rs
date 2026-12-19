// Color emoji. egui draws every glyph in one color, so emoji came out black
// and white. Just before each pass ends, every text shape on screen is
// checked for emoji; their black-and-white glyphs are hidden and a color
// picture of the emoji is painted over the same spot. The picture comes from
// the system's emoji font (`os::render_emoji`) and is made once per emoji and
// size. Messages, reactions, the emoji picker, task names and text boxes all
// get it without each screen doing anything. Where the system has no color
// picture of an emoji (Linux; a country's flag on Windows) the old glyph stays.

use egui::epaint::{Galley, Shape, TextShape};
use egui::{pos2, vec2, Color32, Context, Rect, TextureHandle, TextureOptions};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

/// Starts drawing color emoji in this context (once; later calls do nothing).
pub fn install(ctx: &Context) {
    let id = egui::Id::new("color-emoji-installed");
    if ctx.data(|d| d.get_temp::<bool>(id)).unwrap_or(false) {
        return;
    }
    ctx.data_mut(|d| d.insert_temp(id, true));
    ctx.on_end_pass("color_emoji", Arc::new(paint));
}

/// One emoji's picture: its texture and its size in pixels.
type Picture = Option<(TextureHandle, [usize; 2])>;
/// Pictures by (emoji, picture size in pixels); `None` when the system has none.
type Cache = Arc<Mutex<HashMap<(String, u32), Picture>>>;

fn cache(ctx: &Context) -> Cache {
    let id = egui::Id::new("color-emoji-cache");
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Cache>(id).clone())
}

/// What the pass found in each galley on screen, by the galley's address.
/// egui hands out the same `Arc<Galley>` for the same text frame after
/// frame, so text seen before is not scanned glyph by glyph again, and a
/// galley with its emoji glyphs hidden is made once instead of copied every
/// frame. A galley not on screen in a pass is let go at its end.
#[derive(Default)]
struct Galleys {
    seen: HashMap<usize, Seen>,
}

struct Seen {
    /// kept, so its address isn't another galley's while it's here
    galley: Arc<Galley>,
    hits: Vec<Hit>,
    /// the copy with these glyphs hidden (row, glyphs)
    hidden: Option<(Vec<(usize, std::ops::Range<usize>)>, Arc<Galley>)>,
    /// on screen this pass
    used: bool,
}

type SharedGalleys = Arc<Mutex<Galleys>>;

fn galleys(ctx: &Context) -> SharedGalleys {
    let id = egui::Id::new("color-emoji-galleys");
    ctx.data_mut(|d| d.get_temp_mut_or_default::<SharedGalleys>(id).clone())
}

fn key(galley: &Arc<Galley>) -> usize {
    Arc::as_ptr(galley) as usize
}

impl Galleys {
    /// The emoji in this galley, scanned only the first time it's seen.
    fn hits(&mut self, galley: &Arc<Galley>) -> &[Hit] {
        let s = self.seen.entry(key(galley)).or_insert_with(|| Seen {
            galley: galley.clone(),
            hits: find(galley),
            hidden: None,
            used: false,
        });
        s.used = true;
        &s.hits
    }

    /// Hides the emoji glyphs of every text shape in `shape` and puts the
    /// color pictures over them.
    fn rewrite(&mut self, shape: &mut Shape, ppp: f32, cache: &HashMap<(String, u32), Picture>) {
        match shape {
            Shape::Vec(v) => v.iter_mut().for_each(|s| self.rewrite(s, ppp, cache)),
            Shape::Text(ts) if ts.angle == 0.0 && ts.opacity_factor > 0.0 => {
                let Some(seen) = self
                    .seen
                    .get_mut(&key(&ts.galley))
                    .filter(|s| Arc::ptr_eq(&s.galley, &ts.galley))
                else {
                    return;
                };
                if seen.hits.is_empty() {
                    return;
                }
                let mut pictures = Vec::new();
                let mut hidden = Vec::new();
                for hit in &seen.hits {
                    let Some(Some((tex, [w, h]))) =
                        cache.get(&(hit.text.clone(), bucket(hit.side * ppp)))
                    else {
                        continue; // no color picture: the glyph stays
                    };
                    let alpha = text_alpha(ts, hit);
                    if alpha == 0 {
                        continue; // see-through text (spacers) stays see-through
                    }
                    // the picture keeps its shape and fits in a square of `side`
                    let k = hit.side / (*w).max(*h) as f32;
                    let size = vec2(*w as f32 * k, *h as f32 * k);
                    let rect = Rect::from_center_size(hit.center, size).translate(ts.pos.to_vec2());
                    let tint = Color32::WHITE
                        .gamma_multiply(alpha as f32 / 255.0 * ts.opacity_factor.min(1.0));
                    pictures.push(Shape::image(
                        tex.id(),
                        rect,
                        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                        tint,
                    ));
                    hidden.push((hit.row, hit.glyphs.clone()));
                }
                if pictures.is_empty() {
                    return;
                }
                ts.galley = match &seen.hidden {
                    Some((was, g)) if *was == hidden => g.clone(),
                    _ => {
                        let mut g = (*ts.galley).clone();
                        hide_glyphs(&mut g, &hidden);
                        let g = Arc::new(g);
                        seen.hidden = Some((hidden, g.clone()));
                        g
                    }
                };
                let text = std::mem::replace(shape, Shape::Noop);
                pictures.insert(0, text);
                *shape = Shape::Vec(pictures);
            }
            _ => {}
        }
    }

    /// Lets go of the galleys not on screen this pass.
    fn end_pass(&mut self) {
        self.seen.retain(|_, s| std::mem::take(&mut s.used));
    }
}

fn paint(ctx: &Context) {
    let ppp = ctx.pixels_per_point();
    let galleys = galleys(ctx);
    let mut galleys = galleys.lock().unwrap();
    // which emoji are on screen this pass, at which picture size
    let mut want = HashSet::new();
    ctx.graphics_mut(|g| {
        for list in g.all_lists_mut() {
            for cs in list.shapes_mut().iter() {
                visit(&cs.shape, &mut |ts| {
                    for hit in galleys.hits(&ts.galley) {
                        want.insert((hit.text.clone(), bucket(hit.side * ppp)));
                    }
                });
            }
        }
    });
    if !want.is_empty() {
        let cache = cache(ctx);
        let missing: Vec<_> = {
            let c = cache.lock().unwrap();
            want.iter()
                .filter(|k| !c.contains_key(*k))
                .cloned()
                .collect()
        };
        for (text, px) in missing {
            let pic = crate::os::render_emoji(&text, px).map(|img| {
                let size = img.size;
                let tex =
                    ctx.load_texture(format!("emoji {text} {px}"), img, TextureOptions::LINEAR);
                (tex, size)
            });
            cache.lock().unwrap().insert((text, px), pic);
        }
        let c = cache.lock().unwrap();
        ctx.graphics_mut(|g| {
            for list in g.all_lists_mut() {
                let shapes = list.shapes_mut();
                for cs in shapes.iter_mut() {
                    galleys.rewrite(&mut cs.shape, ppp, &c);
                }
            }
        });
    }
    galleys.end_pass();
}

/// Calls `f` for every text shape in `shape`, also inside groups.
fn visit(shape: &Shape, f: &mut impl FnMut(&TextShape)) {
    match shape {
        Shape::Text(ts) if ts.angle == 0.0 && ts.opacity_factor > 0.0 => f(ts),
        Shape::Vec(v) => v.iter().for_each(|s| visit(s, f)),
        _ => {}
    }
}

/// How opaque the text of an emoji is (0 = not drawn at all).
fn text_alpha(ts: &TextShape, hit: &Hit) -> u8 {
    if let Some(c) = ts.override_text_color {
        return c.a();
    }
    let section = ts.galley.rows[hit.row].glyphs[hit.glyphs.start].section_index as usize;
    let c = ts.galley.job.sections[section].format.color;
    if c == Color32::PLACEHOLDER {
        ts.fallback_color.a()
    } else {
        c.a()
    }
}

/// Folds the four corners of each of these glyphs into one point, so the
/// black-and-white glyph is not drawn under the color picture.
fn hide_glyphs(galley: &mut Galley, hidden: &[(usize, std::ops::Range<usize>)]) {
    for (row_i, glyphs) in hidden {
        let row = &mut galley.rows[*row_i];
        let mut v = row.visuals.glyph_vertex_range.start;
        for (i, g) in row.glyphs.iter().enumerate() {
            if g.uv_rect.is_nothing() {
                continue; // a space: no corners
            }
            if glyphs.contains(&i) && v + 4 <= row.visuals.mesh.vertices.len() {
                let p = row.visuals.mesh.vertices[v].pos;
                for vx in &mut row.visuals.mesh.vertices[v..v + 4] {
                    vx.pos = p;
                }
            }
            v += 4;
        }
    }
}

/// The picture size (pixels) to make for an emoji shown `px` pixels wide:
/// a few fixed sizes, so a handful of pictures serve every text size.
fn bucket(px: f32) -> u32 {
    [32, 64, 128]
        .into_iter()
        .find(|&b| b as f32 >= px)
        .unwrap_or(256)
}

/// One emoji in a galley.
#[derive(Debug)]
struct Hit {
    /// The emoji's characters (one or more, e.g. a skin tone or a family).
    text: String,
    row: usize,
    /// Its glyphs in that row.
    glyphs: std::ops::Range<usize>,
    /// The middle of the square it is drawn in, and the square's side.
    center: egui::Pos2,
    side: f32,
}

/// Every emoji in a galley.
fn find(galley: &Galley) -> Vec<Hit> {
    let mut out = Vec::new();
    for (row_i, row) in galley.rows.iter().enumerate() {
        // quick skip: a row without a character only an emoji can hold
        // (every row of Korean text used to get past a "below U+00A9" check)
        if !row.glyphs.iter().any(|g| may_be_emoji(g.chr)) {
            continue;
        }
        let chars: Vec<char> = row.glyphs.iter().map(|g| g.chr).collect();
        let mut i = 0;
        while i < chars.len() {
            let Some(n) = emoji_len(&chars[i..]) else {
                i += 1;
                continue;
            };
            let first = &row.glyphs[i];
            let last = &row.glyphs[i + n - 1];
            let size = galley.job.sections[first.section_index as usize]
                .format
                .font_id
                .size;
            let x0 = first.pos.x;
            let x1 = last.pos.x + last.advance_width;
            // the emoji glyph's own square (as wide as the text is tall),
            // a little inside it so the picture does not touch the letters
            // beside it; a flag or a family takes several glyphs' room
            let side = size.min(x1 - x0).max(size * 0.5) * 0.92;
            let cy = first.pos.y - first.font_ascent + first.font_height * 0.5;
            out.push(Hit {
                text: chars[i..i + n].iter().collect(),
                row: row_i,
                glyphs: i..i + n,
                center: pos2((x0 + x1) * 0.5, cy),
                side,
            });
            i += n;
        }
    }
    out
}

const VS16: char = '\u{FE0F}';
const VS15: char = '\u{FE0E}';
const ZWJ: char = '\u{200D}';
const KEYCAP: char = '\u{20E3}';

/// How many characters the emoji at the start of `s` takes, if one starts
/// there: a single emoji, one with a skin tone, a ZWJ sequence (a family), a
/// flag (two regional letters), a keycap or a tag sequence.
pub(crate) fn emoji_len(s: &[char]) -> Option<usize> {
    let c = *s.first()?;
    let at = |i: usize| s.get(i).copied();
    // keycap: 1, #, * with the enclosing keycap mark
    if c.is_ascii_digit() || c == '#' || c == '*' {
        return match (at(1), at(2)) {
            (Some(VS16), Some(KEYCAP)) => Some(3),
            (Some(KEYCAP), _) => Some(2),
            _ => None,
        };
    }
    if is_regional(c) {
        return Some(if at(1).is_some_and(is_regional) { 2 } else { 1 });
    }
    if at(1) == Some(VS15) {
        return None; // asked for as text
    }
    let starts = is_emoji_presentation(c)
        || ALWAYS_EMOJI.contains(&c)
        || (at(1) == Some(VS16) && c as u32 >= 0xA9);
    if !starts {
        return None;
    }
    let mut i = 1;
    loop {
        if at(i) == Some(VS16) {
            i += 1;
        }
        if at(i).is_some_and(|c| ('\u{1F3FB}'..='\u{1F3FF}').contains(&c)) {
            i += 1; // skin tone
        }
        while at(i).is_some_and(|c| ('\u{E0020}'..='\u{E007F}').contains(&c)) {
            i += 1; // tag sequence (the flags of England, Scotland, Wales)
        }
        if at(i) == Some(ZWJ) && at(i + 1).is_some_and(|c| c as u32 >= 0xA9) {
            i += 2;
            continue;
        }
        return Some(i);
    }
}

/// A character without which no emoji can be in a row (see `emoji_len`):
/// one shown as emoji on its own, or the marks that make the one before it
/// an emoji or a keycap.
fn may_be_emoji(c: char) -> bool {
    c == VS16 || c == KEYCAP || ALWAYS_EMOJI.contains(&c) || is_emoji_presentation(c)
}

fn is_regional(c: char) -> bool {
    ('\u{1F1E6}'..='\u{1F1FF}').contains(&c)
}

/// Shown as text by default but always meant as emoji here: the hearts and
/// hands of the emoji picker (`chat::EMOJIS`), sent without U+FE0F.
const ALWAYS_EMOJI: [char; 2] = ['\u{2764}', '\u{270C}'];

/// Characters shown as emoji even without U+FE0F (Unicode's
/// Emoji_Presentation, emoji-data.txt 16.0).
fn is_emoji_presentation(c: char) -> bool {
    let c = c as u32;
    // (Korean and the rest of the planes' letters fall between)
    if c < 0x231A || (c > 0x2B55 && c < 0x1F004) {
        return false;
    }
    EMOJI_PRESENTATION
        .binary_search_by(|&(a, b)| {
            if c < a {
                std::cmp::Ordering::Greater
            } else if c > b {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

#[rustfmt::skip]
const EMOJI_PRESENTATION: &[(u32, u32)] = &[
    (0x231A, 0x231B), (0x23E9, 0x23EC), (0x23F0, 0x23F0), (0x23F3, 0x23F3),
    (0x25FD, 0x25FE), (0x2614, 0x2615), (0x2648, 0x2653), (0x267F, 0x267F),
    (0x2693, 0x2693), (0x26A1, 0x26A1), (0x26AA, 0x26AB), (0x26BD, 0x26BE),
    (0x26C4, 0x26C5), (0x26CE, 0x26CE), (0x26D4, 0x26D4), (0x26EA, 0x26EA),
    (0x26F2, 0x26F3), (0x26F5, 0x26F5), (0x26FA, 0x26FA), (0x26FD, 0x26FD),
    (0x2705, 0x2705), (0x270A, 0x270B), (0x2728, 0x2728), (0x274C, 0x274C),
    (0x274E, 0x274E), (0x2753, 0x2755), (0x2757, 0x2757), (0x2795, 0x2797),
    (0x27B0, 0x27B0), (0x27BF, 0x27BF), (0x2B1B, 0x2B1C), (0x2B50, 0x2B50),
    (0x2B55, 0x2B55), (0x1F004, 0x1F004), (0x1F0CF, 0x1F0CF), (0x1F18E, 0x1F18E),
    (0x1F191, 0x1F19A), (0x1F1E6, 0x1F1FF), (0x1F201, 0x1F201), (0x1F21A, 0x1F21A),
    (0x1F22F, 0x1F22F), (0x1F232, 0x1F236), (0x1F238, 0x1F23A), (0x1F250, 0x1F251),
    (0x1F300, 0x1F320), (0x1F32D, 0x1F335), (0x1F337, 0x1F37C), (0x1F37E, 0x1F393),
    (0x1F3A0, 0x1F3CA), (0x1F3CF, 0x1F3D3), (0x1F3E0, 0x1F3F0), (0x1F3F4, 0x1F3F4),
    (0x1F3F8, 0x1F43E), (0x1F440, 0x1F440), (0x1F442, 0x1F4FC), (0x1F4FF, 0x1F53D),
    (0x1F54B, 0x1F54E), (0x1F550, 0x1F567), (0x1F57A, 0x1F57A), (0x1F595, 0x1F596),
    (0x1F5A4, 0x1F5A4), (0x1F5FB, 0x1F64F), (0x1F680, 0x1F6C5), (0x1F6CC, 0x1F6CC),
    (0x1F6D0, 0x1F6D2), (0x1F6D5, 0x1F6D7), (0x1F6DC, 0x1F6DF), (0x1F6EB, 0x1F6EC),
    (0x1F6F4, 0x1F6FC), (0x1F7E0, 0x1F7EB), (0x1F7F0, 0x1F7F0), (0x1F90C, 0x1F93A),
    (0x1F93C, 0x1F945), (0x1F947, 0x1F9FF), (0x1FA70, 0x1FA7C), (0x1FA80, 0x1FA89),
    (0x1FA8F, 0x1FAC6), (0x1FACE, 0x1FADC), (0x1FADF, 0x1FAE9), (0x1FAF0, 0x1FAF8),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn len(s: &str) -> Option<usize> {
        emoji_len(&s.chars().collect::<Vec<_>>())
    }

    #[test]
    fn finds_whole_emoji_and_leaves_symbols_alone() {
        assert_eq!(len("\u{1F44D} ok"), Some(1), "thumbs up");
        assert_eq!(len("\u{1F44D}\u{1F3FD}"), Some(2), "with a skin tone");
        assert_eq!(len("\u{2764}\u{FE0F}"), Some(2), "red heart with U+FE0F");
        assert_eq!(len("\u{2764}"), Some(1), "the picker's heart");
        assert_eq!(
            len("\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}"),
            Some(5),
            "a family"
        );
        assert_eq!(len("\u{1F1F0}\u{1F1F7}"), Some(2), "a flag");
        assert_eq!(len("1\u{FE0F}\u{20E3}"), Some(3), "a keycap");
        assert_eq!(len("1"), None, "a digit");
        assert_eq!(len("a"), None);
        assert_eq!(len("\u{D55C}"), None, "Hangul");
        // symbols the app draws as text: stars, checks, arrows, bullets
        for s in [
            "\u{2605}", "\u{2714}", "\u{2193}", "\u{2022}", "\u{25BE}", "\u{2611}",
        ] {
            assert_eq!(len(s), None, "{s:?} stays text");
        }
        assert_eq!(len("\u{2B50}\u{FE0E}"), None, "asked for as text");
        assert_eq!(
            len("\u{21A9}\u{FE0F}"),
            Some(2),
            "a symbol asked for as emoji"
        );
    }

    #[test]
    fn the_quick_check_lets_every_emoji_through() {
        // whatever `emoji_len` finds starts or ends with a character the
        // row check looks for
        for s in [
            "\u{1F44D}",
            "\u{2764}",
            "\u{2764}\u{FE0F}",
            "\u{1F1F0}\u{1F1F7}",
            "1\u{FE0F}\u{20E3}",
            "#\u{20E3}",
            "\u{21A9}\u{FE0F}",
            "\u{231A}",
            "\u{2B55}",
            "\u{1F004}",
        ] {
            assert!(s.chars().any(may_be_emoji), "{s:?}");
        }
        for s in ["\u{D55C}\u{AE00} \u{3131}", "\u{2605}\u{2193}", "abc"] {
            assert!(!s.chars().any(may_be_emoji), "{s:?}");
        }
        // nothing in the table between the planes' letters
        assert!(!EMOJI_PRESENTATION
            .iter()
            .any(|&(a, b)| b > 0x2B55 && a < 0x1F004));
    }

    /// A galley with an emoji is scanned once, its glyph hidden in a copy
    /// made once and handed out again the next pass; the original is left
    /// alone, and the copy goes once the text is off screen.
    #[test]
    fn a_galley_with_emoji_is_hidden_once_and_reused() {
        let ctx = Context::default();
        let mut laid = None;
        let _ = ctx.run(Default::default(), |ctx| {
            laid = Some(ctx.fonts(|f| {
                f.layout_no_wrap(
                    "hi \u{1F44D}".into(),
                    egui::FontId::proportional(14.0),
                    Color32::BLACK,
                )
            }));
        });
        let galley = laid.unwrap();
        let tex = ctx.load_texture(
            "test emoji",
            egui::ColorImage::new([4, 4], Color32::RED),
            Default::default(),
        );
        let mut g = Galleys::default();
        assert_eq!(g.hits(&galley).len(), 1);
        let hit = &g.seen[&key(&galley)].hits[0];
        let mut cache = HashMap::new();
        cache.insert((hit.text.clone(), bucket(hit.side)), Some((tex, [4, 4])));
        let shape = || {
            Shape::Text(TextShape::new(
                pos2(0.0, 0.0),
                galley.clone(),
                Color32::BLACK,
            ))
        };
        let drawn = |s: &Shape| match s {
            Shape::Vec(v) => match &v[0] {
                Shape::Text(t) => (t.galley.clone(), v.len()),
                _ => panic!("the text first"),
            },
            _ => panic!("the picture not put over it"),
        };
        let mut a = shape();
        g.rewrite(&mut a, 1.0, &cache);
        let (first, n) = drawn(&a);
        assert_eq!(n, 2, "the text and one picture");
        assert!(!Arc::ptr_eq(&first, &galley), "a copy");
        assert_ne!(
            first.rows[0].visuals.mesh.vertices, galley.rows[0].visuals.mesh.vertices,
            "its emoji glyph hidden, the original's not"
        );
        g.end_pass();

        assert_eq!(g.hits(&galley).len(), 1);
        let mut b = shape();
        g.rewrite(&mut b, 1.0, &cache);
        assert!(Arc::ptr_eq(&drawn(&b).0, &first), "the same copy again");
        g.end_pass();
        // a pass without it
        g.end_pass();
        assert!(g.seen.is_empty(), "let go");
    }

    #[test]
    fn presentation_table_is_sorted() {
        for w in EMOJI_PRESENTATION.windows(2) {
            assert!(w[0].1 < w[1].0);
        }
    }
}
