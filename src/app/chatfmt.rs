// Formatting in chat messages: the Markdown the Docs use inside a line
// (**bold**, *italic*, ~~strike~~, `code`, [text](url) and bare web
// addresses, by `docs::inline_spans`), plus ``` code blocks, "> " quotes,
// "- " lists (indented too), "- [ ] " checklists, "# " headings, "---"
// dividers and "| a | b |" tables. The marks are hidden when a message is
// shown; the stored text keeps them, so apps that don't know formatting show
// it as typed. Quotes, tables, dividers and checklists are drawn as parts
// of their own
// (`parts`). The iPhone app reads the same inline marks, quotes and lists
// (ChatFormat.swift).

use super::docs::{inline_spans, Span};

/// How a run of shown text looks.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(super) struct Look {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    /// `code` in a line
    pub code: bool,
    /// a line of a ``` block
    pub block: bool,
    /// a "> " line
    pub quote: bool,
    pub link: bool,
    /// a "# " line: 1 to 3 (the biggest first), 0 for the rest
    pub heading: u8,
}

/// A message as it is shown: the text without its marks, how each part of
/// it looks (byte ranges of `text`) and its links (character ranges, with
/// where they go).
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Rich {
    pub text: String,
    pub runs: Vec<(usize, usize, Look)>,
    pub links: Vec<(usize, usize, String)>,
}

impl Rich {
    fn push(&mut self, s: &str, look: Look, url: Option<&str>) {
        if s.is_empty() {
            return;
        }
        let start = self.text.len();
        let cstart = self.text.chars().count();
        self.text.push_str(s);
        self.runs.push((start, self.text.len(), look));
        if let Some(u) = url {
            self.links
                .push((cstart, cstart + s.chars().count(), u.to_string()));
        }
    }

    /// One line's inline marks, on top of `base`.
    fn inline(&mut self, line: &str, base: Look) {
        self.inline_to(line, base, None);
    }

    /// `inline`, every run going to `url` when it is a link's text. The
    /// text of a style or a link is read for marks again: a link or `code`
    /// in **bold** shows as one, as it does outside it.
    fn inline_to(&mut self, line: &str, base: Look, url: Option<&str>) {
        let runs = inline_spans(line);
        // "2 * 3 * 4": marks with a space inside them are plain text
        let loose = |k: usize| {
            runs.get(k).is_some_and(|(span, t)| {
                matches!(span, Span::Bold | Span::Italic | Span::Strike)
                    && (t.starts_with(char::is_whitespace) || t.ends_with(char::is_whitespace))
            })
        };
        for (i, (span, t)) in runs.iter().enumerate() {
            let mut look = base;
            if loose(i) || (*span == Span::Marker && (loose(i + 1) || (i > 0 && loose(i - 1)))) {
                self.push(t, base, url);
                continue;
            }
            match span {
                Span::Marker => continue,
                Span::Text => {}
                Span::Code => look.code = true,
                Span::Bold | Span::Italic | Span::Strike => {
                    look.bold |= *span == Span::Bold;
                    look.italic |= *span == Span::Italic;
                    look.strike |= *span == Span::Strike;
                    self.inline_to(t, look, url);
                    continue;
                }
                Span::Link => {
                    // the url is in the marker run after the text: "](url)"
                    let to = runs
                        .get(i + 1)
                        .map(|m| m.1)
                        .filter(|m| m.len() > 3)
                        .map(|m| &m[2..m.len() - 1])
                        .unwrap_or("");
                    look.link = true;
                    self.inline_to(t, look, Some(to));
                    continue;
                }
                Span::Url => {
                    look.link = true;
                    self.push(t, look, url.or(Some(t)));
                    continue;
                }
            }
            self.push(t, look, url);
        }
    }
}

/// What a ``` line does: a ```one line``` block of its own, or the start or
/// end of a block.
enum Fence<'a> {
    Line(&'a str),
    Toggle,
}

fn fence(line: &str, in_code: bool) -> Option<Fence<'_>> {
    let after = line.trim_start().strip_prefix("```")?;
    if !in_code {
        if let Some(inner) = after.strip_suffix("```").filter(|s| !s.is_empty()) {
            return Some(Fence::Line(inner));
        }
    }
    Some(Fence::Toggle)
}

/// A "> " line's text.
fn quote_text(line: &str) -> Option<&str> {
    line.strip_prefix("> ").or((line == ">").then_some(""))
}

/// How far a list line is in (two spaces or a Tab a step) and the line
/// without that.
fn indent(line: &str) -> (usize, &str) {
    let bare = line.trim_start_matches([' ', '\t']);
    let steps = line[..line.len() - bare.len()]
        .chars()
        .map(|c| if c == '\t' { 2 } else { 1 })
        .sum::<usize>()
        / 2;
    (steps, bare)
}

/// A "- [ ] " (or "- [x] ") line: how far in it is, whether it is ticked
/// and its text.
fn check_item(line: &str) -> Option<(usize, bool, &str)> {
    let (steps, bare) = indent(line);
    [("- [ ] ", false), ("- [x] ", true), ("- [X] ", true)]
        .into_iter()
        .find_map(|(m, on)| bare.strip_prefix(m).map(|r| (steps, on, r)))
}

/// A "# " line's level (1 to 3: "#### " and smaller count as 3) and text.
fn heading(line: &str) -> Option<(u8, &str)> {
    let n = line.bytes().take_while(|b| *b == b'#').count();
    let rest = line[n..].strip_prefix(' ')?.trim();
    ((1..=6).contains(&n) && !rest.is_empty()).then_some((n.min(3) as u8, rest))
}

/// A divider: "---", "***" or "___" (three or more, spaces allowed).
fn is_rule(line: &str) -> bool {
    let mut marks = line.chars().filter(|c| *c != ' ' && *c != '\t');
    let Some(c) = marks.next() else {
        return false;
    };
    let mut n = 1;
    for x in marks {
        if x != c {
            return false;
        }
        n += 1;
    }
    matches!(c, '-' | '*' | '_') && n >= 3
}

/// The cells of a "| a | b |" line (the last "|" may be left out).
fn table_cells(line: &str) -> Option<Vec<&str>> {
    let inner = line.trim().strip_prefix('|')?;
    let inner = inner.strip_suffix('|').unwrap_or(inner);
    Some(inner.split('|').map(str::trim).collect())
}

/// How many lines from `lines[i]` on make a table: a header row, the
/// "| --- |" row under it and the "|" rows after them. 0 when none starts
/// there (lines that only start with "|" are text).
fn table_len(lines: &[&str], i: usize) -> usize {
    let under_header = |l: &&str| {
        table_cells(l).is_some_and(|cells| {
            cells
                .iter()
                .all(|c| c.contains('-') && c.chars().all(|ch| ch == '-' || ch == ':'))
        })
    };
    if lines.get(i).and_then(|l| table_cells(l)).is_none()
        || !lines.get(i + 1).is_some_and(under_header)
    {
        return 0;
    }
    2 + lines[i + 2..]
        .iter()
        .take_while(|l| table_cells(l).is_some())
        .count()
}

/// `src` as it is shown (see the top of this file). A table's cells are
/// in a row with " · " between them and a quote starts with a bar: what
/// shows where the parts aren't drawn (notifications, the line a reply
/// quotes).
pub(super) fn rich(src: &str) -> Rich {
    let mut out = Rich::default();
    let lines: Vec<&str> = src.split('\n').collect();
    let block = Look {
        block: true,
        ..Default::default()
    };
    let mut in_code = false;
    let mut first = true;
    let mut newline = |out: &mut Rich| {
        if !std::mem::take(&mut first) {
            out.push("\n", Look::default(), None);
        }
    };
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        i += 1;
        match fence(line, in_code) {
            Some(Fence::Line(inner)) => {
                newline(&mut out);
                out.push(inner, block, None);
                continue;
            }
            Some(Fence::Toggle) => {
                in_code = !in_code;
                continue;
            }
            None => {}
        }
        newline(&mut out);
        if in_code {
            out.push(line, block, None);
            continue;
        }
        let rows = table_len(&lines, i - 1);
        if rows > 0 {
            // the "| --- |" row under the header goes
            for (k, row) in lines[i - 1..i - 1 + rows].iter().enumerate() {
                if k == 1 {
                    continue;
                }
                if k > 1 {
                    newline(&mut out);
                }
                let look = Look {
                    bold: k == 0,
                    ..Default::default()
                };
                for (j, cell) in table_cells(row).unwrap_or_default().iter().enumerate() {
                    if j > 0 {
                        out.push(" \u{00B7} ", Look::default(), None);
                    }
                    out.inline(cell, look);
                }
            }
            i += rows - 1;
            continue;
        }
        if is_rule(line) {
            // an empty line where no divider is drawn
            continue;
        }
        if let Some((level, rest)) = heading(line) {
            let look = Look {
                bold: true,
                heading: level,
                ..Default::default()
            };
            out.inline(rest, look);
            continue;
        }
        if let Some(rest) = quote_text(line) {
            let quote = Look {
                quote: true,
                ..Default::default()
            };
            out.push("\u{2502} ", quote, None);
            out.inline(rest, quote);
            continue;
        }
        // list items, indented ones further in
        let (steps, bare) = indent(line);
        let pad = "   ".repeat(steps);
        if let Some((_, on, rest)) = check_item(line) {
            let mark = if on { "\u{2611} " } else { "\u{2610} " };
            out.push(&format!("{pad}{mark}"), Look::default(), None);
            out.inline(rest, Look::default());
        } else if let Some(rest) = bare.strip_prefix("- ").or_else(|| bare.strip_prefix("* ")) {
            let dot = if steps > 0 { "\u{25E6} " } else { "\u{2022} " };
            out.push(&format!("{pad}{dot}"), Look::default(), None);
            out.inline(rest, Look::default());
        } else {
            out.inline(line, Look::default());
        }
    }
    out
}

/// A part of a message drawn on its own (`parts`).
#[derive(Debug, PartialEq)]
pub(super) enum Part<'a> {
    /// lines shown as `rich` reads them
    Text(&'a str),
    /// "> " lines without their marks, drawn after a bar
    Quote(String),
    /// a table's rows, the header first, and their cells
    Table(Vec<Vec<&'a str>>),
    /// a "---" line
    Rule,
    /// "- [ ] " lines: how far in each is, whether it is ticked and its text
    Checks(Vec<(usize, bool, &'a str)>),
}

impl Part<'_> {
    /// The texts in it as `rich` reads them, in the order they're shown (a
    /// table's cells row by row).
    pub fn texts(&self) -> Vec<&str> {
        match self {
            Part::Text(s) => vec![s],
            Part::Quote(s) => vec![s.as_str()],
            Part::Table(rows) => rows.iter().flatten().copied().collect(),
            Part::Rule => vec![],
            Part::Checks(items) => items.iter().map(|i| i.2).collect(),
        }
    }
}

/// `src` cut into its quotes, tables and dividers and the text between them
/// (empty lines too: the room the writer left around them). A text with
/// none of them is one part, as it is.
pub(super) fn parts(src: &str) -> Vec<Part<'_>> {
    let lines: Vec<&str> = src.split('\n').collect();
    let mut starts = Vec::with_capacity(lines.len());
    let mut at = 0;
    for l in &lines {
        starts.push(at);
        at += l.len() + 1;
    }
    // lines a..z
    let text = |a: usize, z: usize| {
        (a < z).then(|| Part::Text(&src[starts[a]..starts[z - 1] + lines[z - 1].len()]))
    };
    let mut out = vec![];
    let mut in_code = false;
    let mut text_from = 0;
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        if let Some(f) = fence(line, in_code) {
            if matches!(f, Fence::Toggle) {
                in_code = !in_code;
            }
            i += 1;
            continue;
        }
        let rows = if in_code { 0 } else { table_len(&lines, i) };
        let quote = !in_code && quote_text(line).is_some();
        let check = !in_code && check_item(line).is_some();
        if rows == 0 && !quote && !check && (in_code || !is_rule(line)) {
            i += 1;
            continue;
        }
        out.extend(text(text_from, i));
        if rows > 0 {
            let cells = lines[i..i + rows]
                .iter()
                .enumerate()
                .filter(|(k, _)| *k != 1)
                .map(|(_, l)| table_cells(l).unwrap_or_default())
                .collect();
            out.push(Part::Table(cells));
            i += rows;
        } else if quote {
            let mut said = vec![];
            while let Some(t) = lines.get(i).and_then(|l| quote_text(l)) {
                said.push(t);
                i += 1;
            }
            out.push(Part::Quote(said.join("\n")));
        } else if check {
            let mut items = vec![];
            while let Some(item) = lines.get(i).and_then(|l| check_item(l)) {
                items.push(item);
                i += 1;
            }
            out.push(Part::Checks(items));
        } else {
            out.push(Part::Rule);
            i += 1;
        }
        text_from = i;
    }
    if out.is_empty() {
        return vec![Part::Text(src)];
    }
    out.extend(text(text_from, lines.len()));
    out
}

/// The first web address in `src` that isn't in code (for its preview).
pub(super) fn first_url(src: &str) -> Option<String> {
    // a web address is always written out in the text: none there, nothing
    // to take apart (has:link looks at every message)
    if !src.contains("http") {
        return None;
    }
    rich(src)
        .links
        .into_iter()
        .map(|l| l.2)
        .find(|u| u.starts_with("https://") || u.starts_with("http://"))
}

/// `src` without its marks (notification previews, search).
pub(super) fn plain(src: &str) -> String {
    rich(src).text
}

/// Whether a message's text holds `q` (lowercased) as written or as shown
/// without its marks: "hello world" is in "Hello **world**". The marks are
/// taken off only for a text that could have some, since searches look
/// through every message.
pub(super) fn contains_shown(src: &str, q: &str) -> bool {
    super::msgquery::contains_lower(src, q)
        || (src
            .bytes()
            .any(|b| matches!(b, b'*' | b'_' | b'~' | b'`' | b'[' | b'>' | b'|' | b'#'))
            && super::msgquery::contains_lower(&plain(src), q))
}

/// Puts `mark` around the selected characters `a..b` (character indices) of
/// `text`, or two marks with the cursor between them when nothing is
/// selected. A selection over several lines gets a ``` block for "`".
/// Returns the new selection (character indices).
pub(super) fn wrap(text: &mut String, a: usize, b: usize, mark: &str) -> (usize, usize) {
    let (a, b) = (a.min(b), a.max(b));
    let byte = |c: usize, t: &str| t.char_indices().nth(c).map_or(t.len(), |x| x.0);
    let (ba, bb) = (byte(a, text), byte(b, text));
    let (open, close) = if mark == "`" && text[ba..bb].contains('\n') {
        ("```\n".to_string(), "\n```".to_string())
    } else {
        (mark.to_string(), mark.to_string())
    };
    // already wrapped: take the marks off again. Stars are counted, since
    // "**" (bold) also ends in "*": an odd run has italic, two or more bold.
    let run = |t: &str, back: bool| {
        let n = if back {
            t.chars().rev().take_while(|c| *c == '*').count()
        } else {
            t.chars().take_while(|c| *c == '*').count()
        };
        n
    };
    let present = a != b
        && match mark {
            "*" => run(&text[..ba], true) % 2 == 1 && run(&text[bb..], false) % 2 == 1,
            "**" => run(&text[..ba], true) >= 2 && run(&text[bb..], false) >= 2,
            _ => text[..ba].ends_with(&open) && text[bb..].starts_with(&close),
        };
    if present {
        text.replace_range(bb..bb + close.len(), "");
        text.replace_range(ba - open.len()..ba, "");
        let n = open.chars().count();
        return (a - n, b - n);
    }
    text.insert_str(bb, &close);
    text.insert_str(ba, &open);
    let n = open.chars().count();
    (a + n, b + n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_found_without_its_marks() {
        assert!(contains_shown("Hello **world**", "hello world"));
        assert!(contains_shown(
            "see [the plan](https://x.y) now",
            "the plan now"
        ));
        assert!(contains_shown("Hello **world**", "**world"));
        assert!(!contains_shown("Hello **world**", "hello there"));
    }

    fn looks(r: &Rich) -> Vec<(&str, Look)> {
        r.runs
            .iter()
            .map(|(a, b, l)| (&r.text[*a..*b], *l))
            .collect()
    }

    #[test]
    fn marks_are_hidden_and_styles_kept() {
        let r = rich("**Ship** it *now*, ~~not~~ `cargo test` and https://example.com/x.");
        assert_eq!(
            r.text,
            "Ship it now, not cargo test and https://example.com/x."
        );
        let l = looks(&r);
        assert!(l.contains(&(
            "Ship",
            Look {
                bold: true,
                ..Default::default()
            }
        )));
        assert!(l.iter().any(|(t, l)| *t == "now" && l.italic));
        assert!(l.iter().any(|(t, l)| *t == "not" && l.strike));
        assert!(l.iter().any(|(t, l)| *t == "cargo test" && l.code));
        assert_eq!(r.links.len(), 1);
        assert_eq!(r.links[0].2, "https://example.com/x");
        let start = r.text.find("https").unwrap();
        assert_eq!(r.links[0].0, r.text[..start].chars().count());
    }

    /// Marks inside **bold**, *italic* and ~~strike~~ (and a link's text)
    /// show as they do outside them: a link in bold is a bold link.
    #[test]
    fn marks_inside_styles_are_shown_too() {
        let r = rich("**Use [the plan](workboard://task/7) and `cargo`**, *see https://a.io* ~~[x **y**](https://b.io)~~");
        assert_eq!(r.text, "Use the plan and cargo, see https://a.io x y");
        let l = looks(&r);
        let bold = Look {
            bold: true,
            ..Default::default()
        };
        assert!(l.contains(&("Use ", bold)));
        assert!(l.contains(&("the plan", Look { link: true, ..bold })));
        assert!(l.contains(&("cargo", Look { code: true, ..bold })));
        assert!(l.contains(&(
            "y",
            Look {
                bold: true,
                strike: true,
                link: true,
                ..Default::default()
            }
        )));
        let at = |s: &str| r.text[..r.text.find(s).unwrap()].chars().count();
        assert_eq!(
            r.links,
            vec![
                (at("the plan"), at(" and"), "workboard://task/7".to_string()),
                (at("https"), at(" x"), "https://a.io".to_string()),
                (at("x y"), at("x y") + 2, "https://b.io".to_string()),
                (at("x y") + 2, at("x y") + 3, "https://b.io".to_string()),
            ]
        );
    }

    #[test]
    fn blocks_quotes_lists_and_named_links() {
        let r = rich("look:\n```\nfn main() {}\n  x\n```\n> quoted *bit*\n- one\n* two\n[the doc](https://d.example/a) ok");
        assert_eq!(
            r.text,
            "look:\nfn main() {}\n  x\n\u{2502} quoted bit\n\u{2022} one\n\u{2022} two\nthe doc ok"
        );
        let l = looks(&r);
        assert!(l.iter().any(|(t, l)| *t == "  x" && l.block));
        assert!(l.iter().any(|(t, l)| *t == "bit" && l.quote && l.italic));
        assert_eq!(r.links[0].2, "https://d.example/a");
        assert_eq!(
            &r.text
                .chars()
                .skip(r.links[0].0)
                .take(r.links[0].1 - r.links[0].0)
                .collect::<String>(),
            "the doc"
        );
        assert_eq!(rich("```let x = 1```").text, "let x = 1");
        assert_eq!(plain("plain *text*"), "plain text");
        assert_eq!(
            plain("2 * 3 * 4"),
            "2 * 3 * 4",
            "marks with spaces inside stay"
        );
    }

    #[test]
    fn headings_dividers_checklists_and_nested_lists() {
        let r = rich("# Plan\n## Why\n#### Small\n#hashtag\n---\n- [ ] todo\n- [x] done\n- top\n  - inner\n\t- tabbed");
        assert_eq!(
            r.text,
            "Plan\nWhy\nSmall\n#hashtag\n\n\u{2610} todo\n\u{2611} done\n\u{2022} top\n   \u{25E6} inner\n   \u{25E6} tabbed"
        );
        let l = looks(&r);
        assert!(l.contains(&(
            "Plan",
            Look {
                bold: true,
                heading: 1,
                ..Default::default()
            }
        )));
        assert!(l.iter().any(|(t, l)| *t == "Why" && l.heading == 2));
        assert!(l.iter().any(|(t, l)| *t == "Small" && l.heading == 3));
        assert!(l.iter().any(|(t, l)| *t == "#hashtag" && l.heading == 0));
        assert_eq!(plain("2 - 3"), "2 - 3");
    }

    #[test]
    fn tables_read_as_rows_of_cells() {
        let src = "| Problem | **Why** |\n|---|:---:|\n| Slow | Excel |\n| Odd | x";
        assert_eq!(
            plain(src),
            "Problem \u{00B7} Why\nSlow \u{00B7} Excel\nOdd \u{00B7} x"
        );
        // without the "| --- |" row it is text as typed
        assert_eq!(plain("| a | b |\n| c | d |"), "| a | b |\n| c | d |");
    }

    #[test]
    fn a_message_is_cut_into_its_parts() {
        assert_eq!(
            parts("just *text*\nhere"),
            vec![Part::Text("just *text*\nhere")]
        );
        let src = "# Plan\n\nIntro\n\n| A | B |\n| --- | --- |\n| 1 | 2 |\n\n> said\n> twice\nafter\n\n---\n\nend";
        assert_eq!(
            parts(src),
            vec![
                Part::Text("# Plan\n\nIntro\n"),
                Part::Table(vec![vec!["A", "B"], vec!["1", "2"]]),
                Part::Text(""),
                Part::Quote("said\ntwice".into()),
                Part::Text("after\n"),
                Part::Rule,
                Part::Text("\nend"),
            ]
        );
        assert_eq!(
            parts("to do:\n- [ ] one\n  - [x] two\nok"),
            vec![
                Part::Text("to do:"),
                Part::Checks(vec![(0, false, "one"), (1, true, "two")]),
                Part::Text("ok"),
            ]
        );
        // in a ``` block nothing is a part of its own
        let code = "```\n| A | B |\n| --- | --- |\n> no\n---\n- [ ] no\n```";
        assert_eq!(parts(code), vec![Part::Text(code)]);
        assert_eq!(
            Part::Table(vec![vec!["A", "B"], vec!["1", "2"]]).texts(),
            vec!["A", "B", "1", "2"]
        );
    }

    /// The marks put in front of lines are drawn from the app's fonts (the
    /// quote's bar used to be one they don't have and showed as a box).
    #[test]
    #[cfg_attr(
        not(target_os = "macos"),
        ignore = "checked against the fonts the Mac has"
    )]
    fn the_marks_shown_are_in_the_fonts() {
        let ctx = egui::Context::default();
        crate::app::setup_fonts(&ctx);
        let _ = ctx.run(Default::default(), |_| {});
        let r = rich("> q\n- a\n  - b\n- [ ] c\n- [x] d\n| h | i |\n| - | - |\n| e | f |");
        let font = egui::FontId::proportional(14.0);
        let missing: Vec<char> = r
            .text
            .chars()
            .filter(|c| *c != '\n' && !ctx.fonts(|f| f.has_glyph(&font, *c)))
            .collect();
        assert!(missing.is_empty(), "no glyph for {missing:?}");
    }

    #[test]
    fn wrapping_a_selection_and_unwrapping_it() {
        let mut t = "make this bold".to_string();
        let sel = wrap(&mut t, 10, 14, "**");
        assert_eq!(t, "make this **bold**");
        assert_eq!(sel, (12, 16));
        let sel = wrap(&mut t, sel.0, sel.1, "**");
        assert_eq!(t, "make this bold", "again takes them off");
        assert_eq!(sel, (10, 14));
        let mut e = "한글 ".to_string();
        assert_eq!(wrap(&mut e, 3, 3, "*"), (4, 4));
        assert_eq!(e, "한글 **");
        let mut m = "a\nb".to_string();
        wrap(&mut m, 0, 3, "`");
        assert_eq!(m, "```\na\nb\n```");
    }
}
