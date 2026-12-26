// Chat: Channels and Direct Messages in a list on the left (the original's
// sidebar sections "Channels" and "Direct Messages"), the message feed with
// reactions, saved messages and "Reply in thread", a thread panel on the
// right, and turning a message into a task. Everything stays on this computer.

use super::icons::{glyph_button, icon_button, icon_button_ex, icon_button_width, line_icon};
use super::msgquery::{has_files, has_links, in_thread, MsgQuery};
use super::*;

pub(super) const QUICK_REACTIONS: [&str; 4] = ["\u{1F44D}", "\u{2705}", "\u{1F440}", "\u{1F389}"];

/// How many of a conversation's newest messages are drawn, and how many
/// more each "Show earlier messages" adds. Every drawn row is laid out on
/// every frame, so a channel with years of history draws only its end.
pub(super) const CHAT_PAGE: usize = 200;

/// What the channel's message box writes.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(super) enum ComposerMode {
    #[default]
    Message,
    Post,
}

/// Which of a channel's messages show: all, or one kind picked in the panel
/// beside them.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(super) enum ChannelPanel {
    #[default]
    All,
    Pinned,
    /// Posts sent as announcements (the Post tab of the box).
    Announcements,
    Replies,
    Tasks,
    Saved,
    Files,
    Links,
}

impl ChannelPanel {
    /// The kinds a conversation can be narrowed to, in its menu's order.
    pub(super) const KINDS: [ChannelPanel; 7] = [
        ChannelPanel::Replies,
        ChannelPanel::Pinned,
        ChannelPanel::Announcements,
        ChannelPanel::Saved,
        ChannelPanel::Files,
        ChannelPanel::Links,
        ChannelPanel::Tasks,
    ];

    /// The name kept in `Extra::chat_header_views`.
    pub(super) fn key(self) -> &'static str {
        match self {
            ChannelPanel::All => "all",
            ChannelPanel::Pinned => "pinned",
            ChannelPanel::Announcements => "announcements",
            ChannelPanel::Replies => "replies",
            ChannelPanel::Tasks => "tasks",
            ChannelPanel::Saved => "saved",
            ChannelPanel::Files => "files",
            ChannelPanel::Links => "links",
        }
    }

    /// Its name in the menu and on its header button.
    pub(super) fn label(self) -> &'static str {
        match self {
            ChannelPanel::All => "All messages",
            ChannelPanel::Pinned => "Pinned messages",
            ChannelPanel::Announcements => "Announcements",
            ChannelPanel::Replies => "Replies",
            ChannelPanel::Tasks => "Turned into tasks",
            ChannelPanel::Saved => "Saved",
            ChannelPanel::Files => "Files",
            ChannelPanel::Links => "Links",
        }
    }

    fn icon(self) -> Icon {
        match self {
            ChannelPanel::All => Icon::Chat,
            ChannelPanel::Pinned => Icon::Pin,
            ChannelPanel::Announcements => Icon::Megaphone,
            ChannelPanel::Replies => Icon::Reply,
            ChannelPanel::Tasks => Icon::Task,
            ChannelPanel::Saved => Icon::Bookmark,
            ChannelPanel::Files => Icon::Attach,
            ChannelPanel::Links => Icon::Link,
        }
    }
}

/// The open conversation's messages as listed, and what its find box finds
/// in them, worked out again only when one of those changes.
pub(super) struct Found {
    /// Where each message shown is (channel, message), in time order.
    pub places: Vec<(usize, usize)>,
    /// Each match of the find box, top to bottom: the message, and which of
    /// the words found in it (its post title's first, then its text's;
    /// always 0 when only `has:` or `from:` was typed).
    pub hits: Vec<(u64, usize)>,
    /// The messages in `hits`, each once.
    pub hit_ids: std::rc::Rc<std::collections::HashSet<u64>>,
}

/// What the find box lights up in the open conversation's list.
pub(super) struct FindLit {
    pub cid: u64,
    /// The words looked for, lowercased (empty with only `has:` or
    /// `from:`: the matching message is lit up instead).
    pub q: String,
    /// The messages that match (`Found::hit_ids`).
    pub ids: std::rc::Rc<std::collections::HashSet<u64>>,
    /// The match the box is at.
    pub at: Option<(u64, usize)>,
}

/// The fill under a word the find box found, and under the one it is at
/// (yellow and orange, as in a web browser's find bar), with dark letters
/// on either in both themes.
pub(super) const FOUND_BG: Color32 = Color32::from_rgb(0xff, 0xe5, 0x6b);
pub(super) const FOUND_AT_BG: Color32 = Color32::from_rgb(0xff, 0x96, 0x32);
pub(super) const FOUND_TEXT: Color32 = Color32::from_rgb(0x1f, 0x1f, 0x1f);

/// A message with more lines than this (as laid out, a table's row as one
/// line) shows its first `FOLD_TO` lines and "Show more" under them.
const FOLD_AT: usize = 15;
const FOLD_TO: usize = 10;

/// How far a quote's text is in from its bar.
const QUOTE_IN: f32 = 12.0;

/// How far a checklist item is in for each step, and the room its box
/// takes with the gap after it.
const CHECK_STEP: f32 = 18.0;
const CHECK_W: f32 = 21.0;

/// A checklist item's box in a message ("- [ ] ", "- [x] "), drawn as the
/// app's check boxes are (`widgets::Check`) but not clickable: the list is
/// the writer's. It sits on the item's first line.
fn paint_list_box(ui: &mut Ui, t: &Theme, on: bool, size: f32) {
    let row = ui.fonts(|f| f.row_height(&FontId::proportional(size)));
    let (r, resp) = ui.allocate_exact_size(vec2(CHECK_W, row), Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, false, on, ""));
    let b = Rect::from_center_size(pos2(r.left() + 8.0, r.center().y), vec2(14.0, 14.0));
    if on {
        ui.painter().rect_filled(b, 3.5, t.primary);
        let c = b.center();
        let tick = vec![
            c + vec2(-3.4, 0.2),
            c + vec2(-0.9, 2.6),
            c + vec2(3.6, -2.4),
        ];
        ui.painter()
            .add(egui::Shape::line(tick, Stroke::new(1.7_f32, t.on_primary)));
    } else {
        let line = if t.dark {
            Color32::from_gray(110)
        } else {
            Color32::from_gray(165)
        };
        ui.painter().rect(
            b,
            3.5,
            ui.visuals().extreme_bg_color,
            Stroke::new(1.2_f32, line),
            egui::StrokeKind::Inside,
        );
    }
}

/// The room inside a cell of a table in a message.
const CELL_PAD: egui::Vec2 = egui::vec2(8.0, 4.0);

/// A table in a message laid out (`App::table_layout`): its columns'
/// widths, each row's cells (with their text as shown) and how many lines
/// each row takes.
struct TableLayout {
    widths: Vec<f32>,
    cells: Vec<
        Vec<(
            std::sync::Arc<egui::Galley>,
            std::rc::Rc<super::kept::ShownText>,
        )>,
    >,
    lines: Vec<usize>,
}

/// The link at `p` in a text as shown laid out as `galley` at `pos`.
fn link_under(
    shown: &super::kept::ShownText,
    galley: &egui::Galley,
    pos: egui::Pos2,
    p: egui::Pos2,
) -> Option<String> {
    let c = galley.cursor_from_pos(p - pos).ccursor.index;
    shown
        .links
        .iter()
        .find(|(s, e, _)| c >= *s && c < *e)
        .map(|l| l.2.clone())
}

/// Paints `galley` at `pos` as a selectable `egui::Label` does: dragging
/// over it (`resp`) selects its text and Cmd+C copies it.
fn selectable_galley(
    ui: &Ui,
    resp: &egui::Response,
    pos: egui::Pos2,
    galley: &std::sync::Arc<egui::Galley>,
    color: Color32,
) {
    if !ui.is_rect_visible(resp.rect) {
        return;
    }
    if ui.style().interaction.selectable_labels {
        egui::text_selection::LabelSelectionState::label_text_selection(
            ui,
            resp,
            pos,
            galley.clone(),
            color,
            Stroke::NONE,
        );
    } else {
        ui.painter().galley(pos, galley.clone(), color);
    }
}

/// What a piece of selectable text senses, as `egui::Label` has it:
/// `base`, and dragging to select (not on a touch screen, where a drag
/// scrolls).
fn select_sense(ui: &Ui, base: Sense) -> Sense {
    if !ui.style().interaction.selectable_labels {
        return base;
    }
    let mut s = if ui.input(|i| i.has_touch_screen()) {
        Sense::click()
    } else {
        Sense::click_and_drag()
    };
    s -= Sense::FOCUSABLE;
    base.union(s)
}

/// Over a link (`over` says which is at a point of `resp`): the pointing
/// hand and where it goes. A web address clicked opens in the browser; a
/// workboard:// one comes back to be opened here.
fn follow_link(
    ui: &Ui,
    resp: &egui::Response,
    over: impl Fn(egui::Pos2) -> Option<String>,
) -> Option<String> {
    if let Some(url) = resp.hover_pos().and_then(&over) {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        resp.clone().on_hover_text(url);
    }
    if resp.clicked() {
        let url = resp.interact_pointer_pos().and_then(&over)?;
        if url.starts_with("workboard://") {
            return Some(url);
        }
        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
    }
    None
}

/// Where `q` (lowercased) is in `text`, whatever the case of its letters:
/// byte ranges of `text`, one after another, not overlapping.
pub(super) fn find_spans(text: &str, q: &str) -> Vec<(usize, usize)> {
    if q.is_empty() {
        return vec![];
    }
    // the text lowercased, and for each of its bytes the letter of `text`
    // it came from (a letter can lowercase to more bytes, or to two letters)
    let mut lower = String::with_capacity(text.len());
    let mut from: Vec<(usize, usize)> = Vec::with_capacity(text.len());
    for (i, c) in text.char_indices() {
        let end = i + c.len_utf8();
        for l in c.to_lowercase() {
            from.extend(std::iter::repeat_n((i, end), l.len_utf8()));
            lower.push(l);
        }
    }
    lower
        .match_indices(q)
        .map(|(a, s)| (from[a].0, from[a + s.len() - 1].1))
        .collect()
}

/// `text` laid out with the words at `spans` lit up, the `at`th of them
/// as the one the find box is at.
fn found_job(
    text: &str,
    font: FontId,
    color: Color32,
    spans: &[(usize, usize)],
    at: Option<usize>,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let plain = egui::TextFormat::simple(font.clone(), color);
    let mut done = 0;
    for (k, &(a, b)) in spans.iter().enumerate() {
        job.append(&text[done..a], 0.0, plain.clone());
        let mut f = egui::TextFormat::simple(font.clone(), FOUND_TEXT);
        f.background = if at == Some(k) { FOUND_AT_BG } else { FOUND_BG };
        job.append(&text[a..b], 0.0, f);
        done = b;
    }
    job.append(&text[done..], 0.0, plain);
    job
}

/// A rounded chip over a conversation's messages, as tall as the "Add
/// bookmarks, notes, and more" button and drawn like it, `w` wide. The
/// caller paints what is in it.
fn round_chip(ui: &mut Ui, w: f32, name: &str) -> (Rect, egui::Response) {
    // as egui sizes a button with 13.5 pt text
    let text_h = ui.fonts(|f| f.row_height(&FontId::proportional(13.5)));
    let h = ui
        .spacing()
        .interact_size
        .y
        .max(text_h + 2.0 * ui.spacing().button_padding.y);
    let (r, resp) = ui.allocate_exact_size(vec2(w.max(h), h), Sense::click());
    name_it(&resp, name);
    let v = ui.style().interact(&resp);
    ui.painter().rect(
        r.expand(v.expansion),
        14.0,
        v.weak_bg_fill,
        v.bg_stroke,
        egui::StrokeKind::Inside,
    );
    (r, resp)
}

/// One of a conversation's bookmarks in the row over its messages: a link
/// icon and its name, cut short past about 200 points. Clicking it opens
/// the link (the caller).
fn bookmark_chip(ui: &mut Ui, t: &Theme, name: &str) -> egui::Response {
    let font = FontId::proportional(13.5);
    let pad = ui.spacing().button_padding.x;
    let extra = pad * 2.0 + 16.0 + 4.0;
    let room = chip_room(ui, name, 13.5, extra).min(200.0);
    let g = ui
        .painter()
        .layout_no_wrap(fit_text(ui.painter(), name, &font, room), font, t.text2);
    let (r, resp) = round_chip(ui, extra + g.size().x, name);
    let ic = pos2(r.left() + pad + 8.0, r.center().y);
    line_icon(ui.painter(), Icon::Link, ic, t.text3);
    ui.painter().galley(
        pos2(ic.x + 8.0 + 4.0, r.center().y - g.size().y / 2.0),
        g,
        t.text2,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The round + after a conversation's bookmarks, which adds another.
fn add_bookmark_chip(ui: &mut Ui, t: &Theme) -> egui::Response {
    let (r, resp) = round_chip(ui, 0.0, "Add bookmark to this channel");
    line_icon(ui.painter(), Icon::Plus, r.center(), t.text2);
    resp
}

/// A find bar (a conversation's, a doc page's), at the right of the row it is in as in a web
/// browser: the box, where it is among the matches ("3/10"), the arrows to
/// the match above and the next one, and × to close it. Enter goes to the
/// next match and Shift+Enter to the one above; Escape closes it. `count` is
/// (the match it is at, how many) once something is typed. Gives back the
/// step asked for (-1 up, 1 down) and whether it was closed. `hint` says
/// what it finds in, `tip` (over the box) what can be typed.
pub(super) fn find_bar(
    ui: &mut Ui,
    t: &Theme,
    id: egui::Id,
    q: &mut String,
    count: Option<(Option<usize>, usize)>,
    hint: &str,
    tip: Option<&str>,
) -> (Option<isize>, bool) {
    const BTN: f32 = 24.0;
    let w = (ui.available_width() - 14.0).clamp(200.0, 340.0);
    ui.add_space((ui.available_width() - w - 14.0).max(0.0));
    let (bar, _) = ui.allocate_exact_size(vec2(w, CONTROL_H), Sense::hover());
    let focused = ui.memory(|m| m.has_focus(id));
    let line = if focused { t.primary } else { t.border };
    ui.painter().rect(
        bar,
        8.0,
        t.bg,
        Stroke::new(1.0_f32, line),
        egui::StrokeKind::Inside,
    );
    line_icon(
        ui.painter(),
        Icon::Search,
        bar.left_center() + vec2(15.0, 0.0),
        t.text3,
    );
    let mut step = None;
    let mut close = false;
    let found = count.is_some_and(|(_, n)| n > 0);
    // the buttons, from the right: ×, down, up
    let slot = |k: f32| {
        Rect::from_center_size(
            bar.right_center() - vec2(3.0 + BTN / 2.0 + k * BTN, 0.0),
            vec2(BTN, BTN),
        )
    };
    let buttons: [(&str, &str, Option<isize>); 3] = [
        ("Close find", "Close", None),
        ("Next match", "Next match", Some(1)),
        ("Previous match", "Previous match", Some(-1)),
    ];
    for (k, (name, tip, go)) in buttons.into_iter().enumerate() {
        let r = slot(k as f32);
        let resp = ui.interact(r, id.with(name), Sense::click());
        hover_bg(ui, &resp, r, 6.0);
        let c = r.center();
        let color = if go.is_none() || found {
            t.text2
        } else {
            t.text3
        };
        let s = Stroke::new(1.5_f32, color);
        let p = ui.painter();
        match go {
            None => {
                p.line_segment([c + vec2(-3.5, -3.5), c + vec2(3.5, 3.5)], s);
                p.line_segment([c + vec2(3.5, -3.5), c + vec2(-3.5, 3.5)], s);
            }
            Some(d) => {
                let d = d as f32 * 2.5;
                p.line(
                    vec![c + vec2(-4.5, -d), c + vec2(0.0, d), c + vec2(4.5, -d)],
                    s,
                );
            }
        }
        name_it(&resp, name);
        if resp.on_hover_text(tr(tip)).clicked() {
            match go {
                None => close = true,
                Some(_) => step = go,
            }
        }
    }
    // where the box is among the matches, after a line
    let sep = slot(2.0).left() - 4.0;
    ui.painter().vline(
        sep,
        bar.y_range().shrink(6.0),
        Stroke::new(1.0_f32, t.border),
    );
    let counter = match count {
        Some((Some(i), n)) => format!("{}/{}", i + 1, n),
        Some((None, _)) => "0/0".to_string(),
        None => String::new(),
    };
    let g = ui
        .painter()
        .layout_no_wrap(counter, FontId::proportional(12.5), t.text3);
    let right = sep - 8.0;
    ui.painter().galley(
        egui::pos2(right - g.size().x, bar.center().y - g.size().y / 2.0),
        g.clone(),
        t.text3,
    );
    let field = Rect::from_x_y_ranges(bar.left() + 26.0..=right - g.size().x - 6.0, bar.y_range());
    let mut r = ui.put(
        field,
        egui::TextEdit::singleline(q)
            .id(id)
            .frame(false)
            .hint_text(hint)
            .desired_width(f32::INFINITY)
            .vertical_align(Align::Center)
            .margin(egui::Margin::symmetric(2, 4))
            // Enter stays in it: it goes to the next match
            .return_key(None),
    );
    name_field(&r, "Find box");
    if let Some(tip) = tip {
        r = r.on_hover_text(tip);
    }
    // an arrow clicked: the cursor goes back in the box, so Enter goes on
    // from there (after the box, which lets go of it on a click elsewhere)
    if step.is_some() {
        ui.memory_mut(|m| m.request_focus(id));
    } else if r.has_focus() {
        // (Shift as pressed with that Enter)
        let enter = ui.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Key {
                    key: egui::Key::Enter,
                    pressed: true,
                    modifiers,
                    ..
                } => Some(modifiers.shift),
                _ => None,
            })
        });
        if let Some(shift) = enter {
            step = Some(if shift { -1 } else { 1 });
        }
    }
    // Escape in it closes it
    if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        close = true;
    }
    (step, close)
}

/// The emoji grid behind "Add reaction" and the message box's emoji button.
/// Each must be in egui's built-in emoji fonts, or it draws as an empty box.
pub(super) const EMOJIS: [&str; 40] = [
    "\u{1F44D}",
    "\u{1F44E}",
    "\u{2705}",
    "\u{1F440}",
    "\u{1F389}",
    "\u{2764}",
    "\u{1F525}",
    "\u{1F64F}",
    "\u{1F604}",
    "\u{1F602}",
    "\u{1F60D}",
    "\u{1F615}",
    "\u{1F62E}",
    "\u{1F622}",
    "\u{1F621}",
    "\u{1F60E}",
    "\u{1F44F}",
    "\u{1F64C}",
    "\u{1F4AA}",
    "\u{1F44B}",
    "\u{1F44A}",
    "\u{1F449}",
    "\u{270C}",
    "\u{1F44C}",
    "\u{1F680}",
    "\u{1F4AF}",
    "\u{2B50}",
    "\u{1F4A1}",
    "\u{1F4CC}",
    "\u{1F4C5}",
    "\u{23F0}",
    "\u{1F6A7}",
    "\u{2757}",
    "\u{2753}",
    "\u{274C}",
    "\u{2714}",
    "\u{1F3AF}",
    "\u{1F381}",
    "\u{2615}",
    "\u{1F355}",
];

/// A grid of emoji buttons; returns the one clicked.
pub(super) fn emoji_grid(ui: &mut Ui) -> Option<&'static str> {
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
        for e in EMOJIS {
            let b = ui.add(ghost(
                egui::Button::new(RichText::new(e).size(18.0)).min_size(vec2(28.0, 28.0)),
            ));
            if b.clicked() {
                picked = Some(e);
            }
        }
    });
    picked
}

/// How long a message gone to stays lit up, in seconds.
const FLASH_SECS: f64 = 2.0;
/// Under the message in the list whose thread is open: a faint yellow.
pub(super) const THREAD_OPEN_BG: Color32 = Color32::from_rgba_premultiplied(0x1f, 0x1b, 0x0d, 0x1f);

/// The thread panel's width until it is dragged wider or narrower.
const THREAD_W: f32 = 360.0;
/// Where a thread's message is: its place in `data.channels` and in that
/// channel's messages, checked by its id before use.
#[derive(Clone, Copy, Debug)]
pub(super) struct ThreadAt {
    c: usize,
    m: usize,
    id: u64,
}

/// What the thread panel last showed (`motion::kept`), slid away as it closes.
const THREAD_PANEL: &str = "thread_panel_kept";

pub(super) enum ChatAction {
    JoinHuddle(u64),
    /// Pick or unpick a choice of a poll (polls.rs).
    Vote {
        ch: u64,
        msg: u64,
        option: u32,
    },
    /// Its author closes a poll, or opens it again.
    ClosePoll {
        ch: u64,
        msg: u64,
        close: bool,
    },
    /// "Open goal" on a goal's card.
    OpenGoal(u64),
    /// Open the Forward window for a message.
    Forward {
        ch: u64,
        msg: u64,
    },
    /// The writer takes a link preview off their message.
    RemovePreview {
        ch: u64,
        msg: u64,
    },
    React {
        ch: u64,
        msg: u64,
        emoji: String,
    },
    Thread(u64),
    CloseThread,
    /// The open thread moves out to its own window (conversation, and where
    /// on the screen the window goes: None for wherever the system puts it).
    ThreadWindow {
        ch: u64,
        at: Option<Rect>,
    },
    /// The thread's window goes back to being the panel beside the conversation.
    DockThread,
    Save {
        ch: u64,
        msg: u64,
    },
    Task {
        ch: u64,
        msg: u64,
    },
    Send {
        ch: u64,
        text: String,
        parent: Option<u64>,
        files: Vec<Attachment>,
    },
    NewChannel(String),
    /// Open the direct message with this person (made if there is none).
    Dm(u64),
    /// Show this person's profile at the right.
    Profile(u64),
    SendPost {
        ch: u64,
        title: String,
        text: String,
        files: Vec<Attachment>,
    },
    Pin {
        ch: u64,
        msg: u64,
    },
    /// Open a message's picture or video large.
    OpenMedia {
        ch: u64,
        msg: u64,
        index: usize,
    },
    /// Start changing one of my messages in place.
    Edit {
        ch: u64,
        msg: u64,
    },
    SaveEdit {
        ch: u64,
        msg: u64,
        text: String,
    },
    CancelEdit,
    Delete {
        ch: u64,
        msg: u64,
    },
    /// Show the channel as unread from this message on.
    MarkUnread {
        ch: u64,
        ts: i64,
    },
    /// Remind me about a message at this time (None: pick a time).
    Remind {
        ch: u64,
        msg: u64,
        at: Option<i64>,
    },
    /// The text went to the clipboard.
    Copied,
}

/// The newest message or reply in a channel (0 when it has none).
pub(super) fn newest_ts(c: &Channel) -> i64 {
    c.messages
        .iter()
        .flat_map(|m| std::iter::once(m.ts).chain(m.replies.iter().map(|r| r.ts)))
        .max()
        .unwrap_or(0)
}

/// Takes a press of Enter (without Shift, Cmd or Option) meant for the text
/// box `id` before the box sees it, so sending doesn't also put a line break
/// where the cursor is. True when there was one.
pub(super) fn take_enter(ui: &Ui, id: egui::Id) -> bool {
    if !ui.memory(|m| m.has_focus(id)) {
        return false;
    }
    ui.input_mut(|i| {
        let before = i.events.len();
        i.events.retain(|e| !matches!(e, egui::Event::Key { key: egui::Key::Enter, pressed: true, modifiers, .. } if !modifiers.shift && !modifiers.command && !modifiers.alt));
        i.events.len() != before
    })
}

/// The people in a direct message, sorted, each once.
fn dm_people(c: &Channel) -> Vec<u64> {
    let mut v = c.members.clone();
    v.sort_unstable();
    v.dedup();
    v
}

/// Which copy of a direct message shows: one with messages, then the older.
fn dm_rank(c: &Channel) -> (bool, u64) {
    (c.messages.is_empty(), c.id)
}

/// Link previews on their way: fetched on a thread of their own for each
/// message I send with a web address in it (linkpreview.rs), then put on
/// the message by `previews_tick`.
pub(super) struct Previews {
    tx: std::sync::mpsc::Sender<PreviewFor>,
    rx: std::sync::mpsc::Receiver<PreviewFor>,
    ctx: std::sync::Arc<std::sync::Mutex<Option<egui::Context>>>,
    /// Ones for messages in a workspace not open: put on when it is.
    waiting: Vec<PreviewFor>,
}

/// A link preview fetched for a message: (the workspace, `App::ws_file`;
/// conversation; message; preview). Ids repeat between workspaces.
type PreviewFor = (String, u64, u64, LinkPreview);

impl Default for Previews {
    fn default() -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        Previews {
            tx,
            rx,
            ctx: Default::default(),
            waiting: vec![],
        }
    }
}

impl App {
    /// Fetch the preview of the first web address of message `msg` (in
    /// channel `ch`), just sent.
    pub(super) fn fetch_preview(&self, ch: u64, msg: u64, text: &str) {
        // (a place here has its name in the message; its page says nothing)
        let Some(url) = super::chatfmt::first_url(text).filter(|u| !super::nav::parse_web_link(u))
        else {
            return;
        };
        let tx = self.previews.tx.clone();
        let ctx = self.previews.ctx.clone();
        let ws = self.ws_file.clone();
        let known = crate::linkpreview::kept(&url).is_some();
        let job = move || {
            if let Some(p) = crate::linkpreview::fetch_kept(&url) {
                let _ = tx.send((ws, ch, msg, p));
                if let Some(c) = ctx.lock().unwrap().as_ref() {
                    c.request_repaint();
                }
            }
        };
        // (the tests' fetch visits nothing and answers at once; a page
        // fetched lately is kept)
        if cfg!(test) || known {
            job();
        } else {
            crate::bg::spawn("workboard-link", job);
        }
    }

    /// A link preview under a message: the site, the page's title (opens
    /// it) and description. True when its writer (`mine`) takes it away.
    pub(super) fn preview_card(&self, ui: &mut Ui, p: &LinkPreview, mine: bool) -> bool {
        let t = self.t();
        let mut remove = false;
        ui.add_space(4.0);
        let inner = egui::Frame::new()
            .inner_margin(egui::Margin {
                left: 10,
                right: 8,
                top: 6,
                bottom: 6,
            })
            .show(ui, |ui| {
                ui.set_max_width(ui.available_width().min(460.0));
                ui.horizontal(|ui| {
                    if !p.site.is_empty() {
                        ui.label(
                            RichText::new(crate::hangul::compose(&p.site))
                                .small()
                                .color(t.text3),
                        );
                    }
                    if mine {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let x = ui
                                .add(ghost(egui::Button::new(
                                    RichText::new("\u{00D7}").color(t.text3),
                                )))
                                .on_hover_text(tr("Remove preview"));
                            name_it(&x, "Remove preview");
                            remove = x.clicked();
                        });
                    }
                });
                if !p.title.is_empty() {
                    // previews kept before letters were joined (see hangul.rs)
                    let title = ui.add(
                        egui::Label::new(
                            RichText::new(crate::hangul::compose(&p.title))
                                .font(crate::app::bold_font(ui.ctx(), 14.0))
                                .color(t.primary),
                        )
                        .sense(Sense::click())
                        .wrap(),
                    );
                    name_it(&title, &p.title);
                    if title.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if title.on_hover_text(&p.url).clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(p.url.clone()));
                    }
                }
                if !p.description.is_empty() {
                    ui.add(
                        egui::Label::new(
                            RichText::new(crate::hangul::compose(&p.description)).color(t.text2),
                        )
                        .wrap(),
                    );
                }
            });
        // the bar down its left side
        let r = inner.response.rect;
        ui.painter().rect_filled(
            Rect::from_min_size(r.min, vec2(3.0, r.height())),
            1.5,
            t.border,
        );
        remove
    }

    /// Workspace `file` is gone from this computer: previews fetched for its
    /// messages are dropped.
    pub(super) fn forget_previews(&mut self, file: &str) {
        self.previews.waiting.retain(|(w, ..)| w != file);
    }

    /// Put fetched previews on their messages (unless taken away meanwhile:
    /// a message edited to another address keeps none).
    pub(super) fn previews_tick(&mut self, ctx: &egui::Context) {
        *self.previews.ctx.lock().unwrap() = Some(ctx.clone());
        while let Ok(x) = self.previews.rx.try_recv() {
            self.previews.waiting.push(x);
        }
        if self.previews.waiting.is_empty() {
            return;
        }
        let ws = self.ws_file.clone();
        let (now, later): (Vec<_>, Vec<_>) = std::mem::take(&mut self.previews.waiting)
            .into_iter()
            .partition(|(w, ..)| *w == ws);
        self.previews.waiting = later;
        for (_, ch, id, p) in now {
            if let Some(m) = self
                .data
                .channels
                .iter_mut()
                .find(|c| c.id == ch)
                .and_then(|c| find_msg(&mut c.messages, id))
            {
                if super::chatfmt::first_url(&m.text).as_deref() == Some(p.url.as_str()) {
                    m.preview = Some(p);
                    self.dirty = true;
                }
            }
        }
    }
}

/// The commands that start with what's typed after "/", under a message
/// box; the one clicked.
fn slash_list(ui: &mut Ui, t: &Theme, choices: &[(String, String)]) -> Option<String> {
    if choices.is_empty() {
        return None;
    }
    let mut out = None;
    egui::Frame::new()
        .fill(t.card)
        .stroke(Stroke::new(1.0_f32, t.border))
        .corner_radius(6)
        .inner_margin(egui::Margin::symmetric(6, 4))
        .show(ui, |ui| {
            for (name, about) in choices.iter().take(8) {
                let r = ui
                    .horizontal(|ui| {
                        let b = ui.add(
                            egui::Label::new(
                                RichText::new(format!("/{}", name)).monospace().strong(),
                            )
                            .sense(Sense::click()),
                        );
                        ui.label(RichText::new(about).small().color(t.text2));
                        b
                    })
                    .inner;
                name_it(&r, &format!("Command /{}", name));
                if r.clicked() {
                    out = Some(name.clone());
                }
            }
        });
    out
}

/// The docs offered while a "[[" is typed in a message box (`docs`: none
/// when no "[[" is being typed), listed under the box as the "/" commands
/// are. Returns the one clicked.
fn doc_list(ui: &mut Ui, t: &Theme, docs: Option<&[(u64, String)]>) -> Option<u64> {
    let docs = docs?;
    egui::Frame::new()
        .fill(t.card)
        .stroke(Stroke::new(1.0_f32, t.border))
        .corner_radius(6)
        .inner_margin(egui::Margin::symmetric(6, 4))
        .show(ui, |ui| {
            ui.set_max_width(320.0);
            super::comments::doc_rows(ui, t, docs)
        })
        .inner
}

/// `text` with the "[[" being typed at its end (and the title typed after
/// it) replaced by the link of doc `id`.
fn put_doc_link(text: &mut String, id: u64) {
    if let Some(w) = super::nav::doc_word(text) {
        let keep = text.len() - w.len() - 2;
        text.truncate(keep);
    }
    text.push_str(&super::nav::doc_link(id));
    text.push(' ');
}

/// The text cursor of box `id` after the last character of `text`.
pub(super) fn move_cursor_to_end(ctx: &egui::Context, id: egui::Id, text: &str) {
    let n = text.chars().count();
    let mut st = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
    st.cursor.set_char_range(Some(egui::text::CCursorRange::one(
        egui::text::CCursor::new(n),
    )));
    st.store(ctx, id);
    ctx.memory_mut(|m| m.request_focus(id));
}

/// The formatting marks the message boxes offer: (mark, name, key, with Shift).
const FORMATS: [(&str, &str, egui::Key, bool); 4] = [
    ("**", "Bold", egui::Key::B, false),
    ("*", "Italic", egui::Key::I, false),
    ("~~", "Strikethrough", egui::Key::X, true),
    ("`", "Code", egui::Key::C, true),
];

/// Puts `mark` around what is selected in the text box `id` (chatfmt::wrap),
/// keeping the same text selected.
fn format_selection(ctx: &egui::Context, id: egui::Id, text: &mut String, mark: &str) {
    let n = text.chars().count();
    let mut st = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
    let (a, b) = st
        .cursor
        .char_range()
        .map(|r| (r.primary.index.min(n), r.secondary.index.min(n)))
        .unwrap_or((n, n));
    let (a, b) = super::chatfmt::wrap(text, a, b, mark);
    st.cursor.set_char_range(Some(egui::text::CCursorRange::two(
        egui::text::CCursor::new(a),
        egui::text::CCursor::new(b),
    )));
    st.store(ctx, id);
    ctx.memory_mut(|m| m.request_focus(id));
}

/// Cmd+B, Cmd+I, Cmd+Shift+X and Cmd+Shift+C in the focused text box `id`.
fn format_keys(ui: &mut Ui, id: egui::Id, text: &mut String) {
    if !ui.memory(|m| m.has_focus(id)) {
        return;
    }
    for (mark, _, key, shift) in FORMATS {
        let mods = if shift {
            egui::Modifiers::COMMAND | egui::Modifiers::SHIFT
        } else {
            egui::Modifiers::COMMAND
        };
        if ui.input_mut(|i| i.consume_key(mods, key)) {
            format_selection(ui.ctx(), id, text, mark);
        }
    }
}

/// The room between the square tools under a message box (+, @, emoji, B,
/// I, S, </>, task): each square already keeps its glyph clear of the next.
const TOOL_GAP: f32 = 4.0;

/// How wide the message box's round Send button is.
const SEND_D: f32 = 30.0;

/// How wide the small arrow joined to Send is (it schedules the message).
const ARROW_W: f32 = 18.0;

/// Send, or the arrow joined to it: a filled button with corners of its
/// own that lightens under the pointer inside those corners (where Tint's
/// tint would stick out of them).
fn send_part(
    ui: &mut Ui,
    text: RichText,
    fill: Color32,
    round: egui::CornerRadius,
    size: egui::Vec2,
    enabled: bool,
) -> egui::Response {
    let b = egui::Button::new(text)
        .fill(fill)
        .corner_radius(round)
        .min_size(size);
    let r = ui.add_enabled(enabled, b);
    if r.enabled() && r.hovered() {
        let tint = hover_fill(ui);
        let tint = if r.is_pointer_button_down_on() {
            tint.gamma_multiply(1.5)
        } else {
            tint
        };
        ui.painter().rect_filled(r.rect, round, tint);
    }
    r
}

/// The B, I, S and </> buttons of a message box; `prefix` tells the
/// boxes apart for the tests ("" or "reply ").
fn format_buttons(ui: &mut Ui, t: &Theme, id: egui::Id, text: &mut String, prefix: &str) {
    for (mark, name, _, _) in FORMATS {
        let glyph = match name {
            "Bold" => RichText::new("B").strong(),
            "Italic" => RichText::new("I").italics(),
            "Strikethrough" => RichText::new("S").strikethrough(),
            _ => RichText::new("</>").monospace(),
        };
        let b = glyph_button(ui, glyph.color(t.text2), &format!("{}{}", prefix, name))
            .on_hover_text(tr(name));
        if b.clicked() {
            format_selection(ui.ctx(), id, text, mark);
        }
    }
}

/// The groups at the end of an @ list: "@channel" (everyone here), "@here"
/// (who is online) and each team by name. The text to put in the box for
/// the one clicked, or picked with the keyboard (`keys`, where these rows
/// start at row `first`).
pub(super) fn group_mention_rows(
    ui: &mut Ui,
    t: &Theme,
    teams: &[String],
    keys: &ListKeys,
    first: usize,
) -> Option<String> {
    let mut out = None;
    ui.separator();
    let groups = [
        ("channel", "Everyone in this conversation"),
        ("here", "Everyone here who is online"),
    ];
    let rows = groups
        .iter()
        .map(|(w, tip)| (w.to_string(), *tip))
        .chain(teams.iter().map(|n| (n.clone(), "Everyone in this team")));
    for (i, (word, tip)) in rows.enumerate() {
        let i = first + i;
        let r = menu_row(ui, t, &format!("@{}", word), keys.lit(i), |p, c| {
            line_icon(p, Icon::Teams, c, t.text2);
        })
        .on_hover_text(tr(tip));
        if r.clicked() || keys.picked(i) {
            out = Some(format!("@{} ", word));
        }
    }
    out
}

/// How many rows `group_mention_rows` shows.
pub(super) fn group_mention_count(teams: &[String]) -> usize {
    2 + teams.len()
}

/// A message that still says something with its text taken away: pictures,
/// a forwarded message or a post title. Emptying the text of any other
/// message deletes it (as Slack does).
fn stands_without_text(m: &Message) -> bool {
    !m.attachments.is_empty()
        || m.forwarded.is_some()
        || m.post_title.as_ref().is_some_and(|t| !t.trim().is_empty())
}

/// The other half of a thread reply sent to the channel too ("Also send to
/// the channel"): for the reply, the channel's copy; for the copy, the
/// reply. Copies record their reply (`Message::copy_of`); ones from before
/// that (and from the iPhone app) are the reply's exact copy, so the same
/// author, time and text in the same thread find them.
pub(super) fn reply_twin(c: &Channel, msg: u64) -> Option<u64> {
    let same = |a: &Message, b: &Message| a.author == b.author && a.ts == b.ts && a.text == b.text;
    if let Some(copy) = c.messages.iter().find(|m| m.id == msg) {
        let thread = c.messages.iter().find(|m| Some(m.id) == copy.thread_of)?;
        return match copy.copy_of {
            Some(r) => thread.replies.iter().find(|x| x.id == r),
            None => thread.replies.iter().find(|r| same(r, copy)),
        }
        .map(|r| r.id);
    }
    let thread = c
        .messages
        .iter()
        .find(|m| m.replies.iter().any(|r| r.id == msg))?;
    let reply = thread.replies.iter().find(|r| r.id == msg)?;
    let mine = |m: &&Message| m.thread_of == Some(thread.id);
    c.messages
        .iter()
        .filter(mine)
        .find(|m| m.copy_of == Some(msg))
        .or_else(|| {
            c.messages
                .iter()
                .filter(mine)
                .find(|m| m.copy_of.is_none() && same(m, reply))
        })
        .map(|m| m.id)
}

pub(super) fn find_msg(msgs: &mut [Message], id: u64) -> Option<&mut Message> {
    for m in msgs.iter_mut() {
        if m.id == id {
            return Some(m);
        }
        if let Some(r) = m.replies.iter_mut().find(|r| r.id == id) {
            return Some(r);
        }
    }
    None
}

impl App {
    /// On a computer, the text box `id` takes the cursor when `what` (the
    /// conversation, the thread) is opened in `place`, or `place` is shown
    /// again after a frame without it, so typing goes straight in, as in
    /// Slack. Call it each frame `place` shows, before the box is drawn.
    /// Not on an iPad (the keyboard would cover the screen), not under a
    /// dialog or the task window, and not while another text field has the
    /// cursor (it waits a couple of frames for one that is closing, such as
    /// the quick switcher's). "/" typed while no text field has the cursor
    /// also puts it back in the box.
    pub(super) fn focus_on_open(
        &mut self,
        ctx: &egui::Context,
        place: &str,
        what: u64,
        id: egui::Id,
    ) {
        let key = egui::Id::new(("focus_on_open", place));
        let pass = ctx.cumulative_pass_nr();
        // (what, the pass `place` was last shown in, focus until this pass)
        let last: Option<(u64, u64, u64)> = ctx.data(|d| d.get_temp(key));
        let opened = last.is_none_or(|(w, p, _)| w != what || p + 1 < pass);
        let mut due = if opened {
            pass + 2
        } else {
            last.map_or(0, |l| l.2)
        };
        if pass <= due && !self.touch.enabled && self.modal.is_none() && self.open_task.is_none() {
            let focused = ctx.memory(|m| m.focused());
            let typing_elsewhere =
                focused.is_some_and(|f| f != id && egui::TextEdit::load_state(ctx, f).is_some());
            if !typing_elsewhere {
                ctx.memory_mut(|m| m.request_focus(id));
                due = 0;
            }
        }
        ctx.data_mut(|d| d.insert_temp(key, (what, pass, due)));
        // "/" while no text field has the cursor: back to the box, and the
        // "/" typed there opens the command list, as in Slack (the box
        // drawn after this takes this frame's "/" itself)
        if self.modal.is_none()
            && self.open_task.is_none()
            && self.palette.is_none()
            && self.quick_add.is_none()
            && self.rename.is_none()
            && !ctx
                .memory(|m| m.focused())
                .is_some_and(|f| egui::TextEdit::load_state(ctx, f).is_some())
            && ctx.input(|i| {
                i.events
                    .iter()
                    .any(|e| matches!(e, egui::Event::Text(s) if s == "/"))
            })
        {
            ctx.memory_mut(|m| m.request_focus(id));
        }
    }

    /// A post of mine in conversation `ch`, from the channel's box (Post) or
    /// the Posts page: who it mentions worked out as for any message there
    /// (`picked`: the people chosen from the box's @ list). The title is one
    /// line (text pasted into it may bring line breaks). Returns its id.
    pub(super) fn add_post(
        &mut self,
        ch: u64,
        title: String,
        kind: &str,
        text: String,
        files: Vec<Attachment>,
        picked: &[u64],
    ) -> u64 {
        let id = self.data.new_id();
        let mentions = self.chat_mentions(&text, ch, picked);
        let m = Message {
            goal: None,
            github: None,
            event: None,
            poll: None,
            votes: Default::default(),
            edited: None,
            imported: None,
            preview: None,
            forwarded: None,
            thread_of: None,
            copy_of: None,
            bot: None,
            workboard_bot: false,
            mentions,
            attachments: files,
            id,
            author: self.data.me,
            text,
            ts: now_ts(),
            reactions: vec![],
            replies: vec![],
            saved: false,
            task: None,
            post_title: Some(crate::widgets::one_line(title.trim())),
            post_type: kind.to_string(),
            pinned: false,
            call: None,
        };
        if let Some(c) = self.data.channels.iter_mut().find(|c| c.id == ch) {
            c.messages.push(m);
            c.last_read = c.last_read.max(now_ts());
        }
        self.dirty = true;
        // the channel's workflows start from a post as from a message
        self.run_workflows(ch, id);
        id
    }

    pub(super) fn channel_label(&self, c: &Channel) -> String {
        match c.kind {
            ChannelKind::Channel => format!("# {}", c.name),
            ChannelKind::Direct => c
                .members
                .iter()
                .find(|m| **m != self.data.me)
                .and_then(|m| self.data.member(*m))
                .map(|m| m.shown().to_string())
                .unwrap_or_else(|| tr("Just you").into()),
        }
    }

    /// Messages from others I haven't seen in a conversation (with its
    /// duplicate direct messages). Seen ids decide where there are some, so a
    /// message that arrives late or with its author's clock behind still
    /// counts; before any were kept, the time last read does.
    pub(super) fn unread(&self, c: &Channel) -> usize {
        self.conversation(c)
            .iter()
            .map(|d| self.unread_here(d))
            .sum()
    }

    pub(super) fn unread_here(&self, c: &Channel) -> usize {
        if let Some(n) = self.kept_unread_here(c) {
            return n;
        }
        c.messages.iter().filter(|m| self.is_unread(c, m)).count()
    }

    /// Conversation `c` (or a copy of it) is open in Chat and read as
    /// messages come in, as the end of [`Self::chat`] marks it: not
    /// marked unread to stay so, the window in front.
    pub(super) fn reading_now(&self, c: &Channel) -> bool {
        // the small window in front, showing it (mini.rs)
        if self.mini.focused
            && self
                .mini
                .channel
                .is_some_and(|m| self.chat.keep_unread != Some(m))
            && self
                .mini
                .channel
                .is_some_and(|m| self.conversation(c).iter().any(|d| d.id == m))
        {
            return true;
        }
        let Some(open) = self.chat.open else {
            return false;
        };
        self.chat.shown
            && self.section == Section::Chat
            && self.chat.keep_unread != Some(open)
            && !self.notify_rt.away
            && self.conversation(c).iter().any(|d| d.id == open)
    }

    /// A message from someone else in channel `c` I haven't seen.
    pub(super) fn is_unread(&self, c: &Channel, m: &Message) -> bool {
        !self.data.wrote(m)
            // imported history isn't new to anyone
            && m.imported.is_none()
            && match self.data.extra.chat_seen.get(&c.id) {
                Some(s) => !s.has(m.id) && (m.ts >= s.floor || m.ts > c.last_read),
                None => m.ts > c.last_read,
            }
    }

    /// Something in an open conversation still to be marked read.
    pub(super) fn read_mark_due(&self, c: &Channel) -> bool {
        self.conversation(c).iter().any(|d| {
            self.unread_here(d) > 0
                || self
                    .kept_newest_msg_ts(d)
                    .unwrap_or_else(|| d.messages.iter().map(|m| m.ts).max().unwrap_or(0))
                    > d.last_read
                || !self.data.extra.chat_seen.contains_key(&d.id)
        })
    }

    /// Mark a conversation (and its duplicate direct messages) read: up to
    /// the newest message even when its clock is ahead of ours, and every
    /// message in it seen.
    pub(super) fn mark_read(&mut self, cid: u64) {
        let Some(c) = self.data.channels.iter().find(|c| c.id == cid) else {
            return;
        };
        let ids: Vec<u64> = self.conversation(c).iter().map(|d| d.id).collect();
        self.kept.forget_seen();
        let now = now_ts();
        for id in ids {
            if let Some(c) = self.data.channels.iter_mut().find(|c| c.id == id) {
                let newest = c.messages.iter().map(|m| m.ts).max().unwrap_or(0);
                c.last_read = now.max(newest);
                self.data
                    .extra
                    .chat_seen
                    .insert(id, SeenIds::of(c.messages.iter().map(|m| (m.id, m.ts))));
            }
        }
    }

    /// Mark the replies in thread `parent` of channel `cid` read, as
    /// "Mark read" in Replies does (`replies_read`).
    /// `at`: where the thread's message is (`ThreadAt`).
    pub(super) fn mark_thread_read(&mut self, cid: u64, at: ThreadAt) {
        let Some(parent) = self.thread_message(at) else {
            return;
        };
        let (pid, n) = (parent.id, parent.replies.len());
        // asked for on every frame the thread shows: nothing to do until a
        // reply comes or one is marked unread again
        let mark = (
            cid,
            pid,
            n,
            self.data.extra.replies_read.len(),
            self.data_gen.get(),
        );
        if self.chat.thread_marked == Some(mark) {
            return;
        }
        let me = self.data.me;
        // the thread's few keys looked for in the list, which only grows,
        // rather than the list copied into a set on every change
        let mut want: Vec<String> = parent
            .replies
            .iter()
            .filter(|r| !self.data.wrote(r))
            .map(|r| format!("chat:{}:{}", cid, r.id))
            .collect();
        for k in &self.data.extra.replies_read {
            if want.is_empty() {
                break;
            }
            if let Some(i) = want.iter().position(|w| w == k) {
                want.remove(i);
            }
        }
        let added = !want.is_empty();
        self.data.extra.replies_read.extend(want);
        self.chat.thread_marked = Some((
            cid,
            pid,
            n,
            self.data.extra.replies_read.len(),
            self.data_gen.get(),
        ));
        if added && self.persist {
            self.dirty = true;
        }
    }

    /// A direct message's copies with the same people (see `dm_duplicate`),
    /// the one shown first; just `c` for anything else.
    pub(super) fn conversation<'a>(&'a self, c: &'a Channel) -> Vec<&'a Channel> {
        if c.kind != ChannelKind::Direct || self.dm_duplicate(c) {
            return vec![c];
        }
        if let Some(v) = self.kept_conversation(c) {
            return v;
        }
        let mine = dm_people(c);
        std::iter::once(c)
            .chain(
                self.data.channels.iter().filter(|d| {
                    d.id != c.id && d.kind == ChannelKind::Direct && dm_people(d) == mine
                }),
            )
            .collect()
    }

    /// The newest message or reply in a conversation and its duplicate
    /// direct messages (0 when there is none).
    pub(super) fn conversation_newest_ts(&self, c: &Channel) -> i64 {
        self.conversation(c)
            .iter()
            .map(|d| self.kept_newest_ts(d).unwrap_or_else(|| newest_ts(d)))
            .max()
            .unwrap_or(0)
    }

    /// The copy of a direct message that shows (itself for anything else).
    pub(super) fn dm_primary(&self, c: &Channel) -> u64 {
        if c.kind != ChannelKind::Direct {
            return c.id;
        }
        if let Some(id) = self.kept_dm_primary(c) {
            return id;
        }
        let mine = dm_people(c);
        self.data
            .channels
            .iter()
            .filter(|d| d.kind == ChannelKind::Direct && dm_people(d) == mine)
            .min_by_key(|d| dm_rank(d))
            .map_or(c.id, |d| d.id)
    }

    /// Opens a conversation at one of its messages, with nothing filtered
    /// out of the list; a thread's reply opens its thread beside the
    /// message it hangs from.
    pub(super) fn show_message(&mut self, ch: u64, msg: u64) {
        let parent = self
            .data
            .channels
            .iter()
            .find(|c| c.id == ch)
            .and_then(|c| {
                c.messages
                    .iter()
                    .find(|m| m.id == msg || m.replies.iter().any(|r| r.id == msg))
                    .map(|m| m.id)
            });
        let thread = parent.filter(|p| *p != msg);
        self.open_chat_at(ch, thread);
        self.chat.jump_to = Some(parent.unwrap_or(msg));
        self.channel_find = None;
        self.channel_panel = ChannelPanel::All;
    }

    /// Which copy of a conversation holds a message or reply: `ch`, or one of
    /// its duplicate direct messages (shown together in `ch`).
    fn msg_home(&self, ch: u64, msg: u64) -> u64 {
        let Some(c) = self.data.channels.iter().find(|c| c.id == ch) else {
            return ch;
        };
        self.conversation(c)
            .iter()
            .find(|d| {
                d.messages
                    .iter()
                    .any(|m| m.id == msg || m.replies.iter().any(|r| r.id == msg))
            })
            .map_or(ch, |d| d.id)
    }

    /// Whether I may see a channel: a public channel is everyone's, a private
    /// one its members', a direct message the people in it.
    pub(super) fn can_see(&self, c: &Channel) -> bool {
        match c.kind {
            ChannelKind::Channel => !c.private || c.members.contains(&self.data.me),
            ChannelKind::Direct => c.members.contains(&self.data.me),
        }
    }

    /// Whether I may delete a channel and change who else is in it: whoever
    /// made it (any member for one made before that was kept), or an owner
    /// or admin: of the team server on a server (it checks too), by the
    /// role in People alone or in a shared folder.
    pub(super) fn may_manage_channel(&self, c: &Channel) -> bool {
        let me = self.data.me;
        let server = self.on_server();
        let admin = if server {
            self.sync_rt.role.is_some_and(|r| r.manages())
        } else {
            self.i_manage()
        };
        admin || c.creator == me || (c.creator == 0 && c.members.contains(&me))
    }

    /// Whether a channel shows in my lists: one I may see and, for a direct
    /// message, not one I closed (until something newer arrives) or a second
    /// copy of a conversation with the same people.
    pub(super) fn listed(&self, c: &Channel) -> bool {
        if !self.can_see(c) {
            return false;
        }
        if c.kind != ChannelKind::Direct {
            return true;
        }
        if self.dm_duplicate(c) {
            return false;
        }
        if let Some((_, at)) = self
            .data
            .extra
            .closed_dms
            .iter()
            .find(|(id, _)| *id == c.id)
        {
            // back once a message comes that wasn't there when I closed it
            let all: Vec<(u64, i64)> = self
                .conversation(c)
                .iter()
                .flat_map(|d| {
                    d.messages
                        .iter()
                        .flat_map(|m| std::iter::once(m).chain(m.replies.iter()))
                })
                .map(|m| (m.id, m.ts))
                .collect();
            let fresh = match self.data.extra.closed_dm_seen.get(&c.id) {
                Some(s) => all
                    .iter()
                    .any(|(id, ts)| !s.has(*id) && (*ts >= s.floor || *ts > *at)),
                None => all.iter().any(|(_, ts)| *ts > *at),
            };
            if !fresh {
                return false;
            }
        }
        true
    }

    /// Two people who start a conversation with each other at the same moment
    /// make two. One shows, with the messages of both: one with messages
    /// before an empty one, else the older. Nothing is moved; new messages go
    /// to the one that shows.
    pub(super) fn dm_duplicate(&self, c: &Channel) -> bool {
        if c.kind != ChannelKind::Direct {
            return false;
        }
        if let Some(dup) = self.kept_dm_duplicate(c) {
            return dup;
        }
        let mine = dm_people(c);
        self.data.channels.iter().any(|d| {
            d.id != c.id
                && d.kind == ChannelKind::Direct
                && dm_people(d) == mine
                && dm_rank(d) < dm_rank(c)
        })
    }

    /// "Close conversation": the direct message leaves my sidebar until a
    /// new message comes in. Nobody else's copy changes.
    pub(super) fn close_dm(&mut self, cid: u64) {
        let Some(c) = self.data.channels.iter().find(|c| c.id == cid) else {
            return;
        };
        let at = now_ts().max(newest_ts(c));
        let seen = SeenIds::of(
            self.conversation(c)
                .iter()
                .flat_map(|d| {
                    d.messages
                        .iter()
                        .flat_map(|m| std::iter::once(m).chain(m.replies.iter()))
                })
                .map(|m| (m.id, m.ts)),
        );
        self.data.extra.closed_dms.retain(|(id, _)| *id != cid);
        self.data.extra.closed_dms.push((cid, at));
        self.data.extra.closed_dm_seen.insert(cid, seen);
        if self.chat.open == Some(cid) {
            self.chat.open = None;
            self.leave_thread();
        }
        self.dirty = true;
    }

    /// The teams' names, for the @ lists.
    pub(super) fn team_names(&self) -> Vec<String> {
        self.data
            .extra
            .teams
            .iter()
            .map(|t| t.name.trim().to_string())
            .filter(|n| !n.is_empty())
            .collect()
    }

    /// Everyone in a conversation: a public channel is everyone's, a private
    /// channel or a direct message its members'.
    pub(super) fn conversation_people(&self, c: &Channel) -> Vec<u64> {
        if c.kind == ChannelKind::Channel && !c.private {
            self.data
                .members
                .iter()
                .filter(|m| !m.invited)
                .map(|m| m.id)
                .collect()
        } else {
            c.members.clone()
        }
    }

    /// Who a message I write in channel `ch` mentions (wb_sync's
    /// `chat_mentions`): people by name, teams by name ("@Design"),
    /// everyone here for "@channel" / "@everyone", and those of them online
    /// now for "@here".
    pub(super) fn chat_mentions(&self, text: &str, ch: u64, picked: &[u64]) -> Vec<u64> {
        let people: Vec<(u64, &str)> = self
            .data
            .members
            .iter()
            .flat_map(|m| m.names().into_iter().map(move |n| (m.id, n)))
            .collect();
        let groups: Vec<(&str, &[u64])> = self
            .data
            .extra
            .teams
            .iter()
            .filter(|t| !t.name.trim().is_empty())
            .map(|t| (t.name.trim(), t.members.as_slice()))
            .collect();
        let conv = self
            .data
            .channels
            .iter()
            .find(|c| c.id == ch)
            .map(|c| self.conversation_people(c))
            .unwrap_or_default();
        let online = |id: u64| self.is_online(id) == Some(true);
        wb_sync::mentions::chat_mentions(
            text,
            &people,
            &groups,
            &conv,
            &online,
            self.data.me,
            picked,
        )
    }

    /// Where `text` @mentions someone (byte ranges): "@" and a member's or
    /// team's name, or "@channel", "@everyone" and "@here".
    pub(super) fn mention_ranges(&self, text: &str) -> Vec<(usize, usize)> {
        mention_spans(text, &self.mention_names())
    }

    /// The names an @ can stand for in chat: everyone's names, the teams'
    /// and the words for the whole conversation ("channel", "here").
    pub(super) fn mention_names(&self) -> Vec<String> {
        let groups = wb_sync::mentions::EVERYONE_WORDS
            .iter()
            .chain([&wb_sync::mentions::HERE_WORD])
            .map(|w| w.to_string());
        self.people_names()
            .into_iter()
            .chain(self.team_names())
            .chain(groups)
            .filter(|n| !n.is_empty())
            .collect()
    }

    /// Everyone's names, as a task comment can @mention them.
    pub(super) fn people_names(&self) -> Vec<String> {
        self.data
            .members
            .iter()
            .flat_map(|m| m.names())
            .map(str::to_string)
            .filter(|n| !n.is_empty())
            .collect()
    }

    /// A message's text as it is shown (chatfmt): its formatting, mentions
    /// marked and links clickable. A workboard:// link clicked comes back
    /// to be opened here; a web address opens in the browser.
    pub(super) fn message_text(&self, ui: &mut Ui, src: &str, size: f32) -> Option<String> {
        self.message_text_found(ui, src, size, None, None)
    }

    /// `message_text`, folded to its first `FOLD_TO` lines when it has more
    /// than `FOLD_AT`, with "Show more" under them. `fold` keeps whether it
    /// is opened.
    pub(super) fn message_text_folded(
        &self,
        ui: &mut Ui,
        src: &str,
        size: f32,
        fold: egui::Id,
    ) -> Option<String> {
        self.message_text_found(ui, src, size, None, Some(fold))
    }

    /// How many times the words `q` are in a text as shown, part by part
    /// (as `message_text_found` lights them up).
    fn found_in_text(&self, src: &str, q: &str) -> usize {
        super::chatfmt::parts(src)
            .iter()
            .flat_map(|p| p.texts())
            // (every message with the words is looked at: their texts aren't
            // kept, so they don't push out the ones the list shows)
            .map(|s| self.without_keeping(|| find_spans(&self.shown_text(s).r.text, q).len()))
            .sum()
    }

    /// How many times the find box's words `q` (lowercased) are in what
    /// message `m` shows: its post title as typed, then its text (as
    /// `message_row_c` lights them up). 1 when there are no words to find
    /// (only `has:` or `from:` typed): the message itself is the match.
    fn found_count(&self, m: &Message, q: &str) -> usize {
        if q.is_empty() {
            return 1;
        }
        let title = typed_post_title(m)
            .and_then(|_| shown_post_title(m))
            .map_or(0, |t| find_spans(&t, q).len());
        let text = shown_text_ref(m);
        // only a text that has the words is laid out as shown to count them
        // (most don't, and every message is looked in)
        let body = if super::chatfmt::contains_shown(text, q) {
            self.found_in_text(text, q)
        } else {
            0
        };
        title + body
    }

    /// `message_text`, with `found` = (the words looked for, which of them
    /// the find box is at) lit up, and `fold` as in `message_text_folded`
    /// (one with words found shows whole). Quotes, tables and dividers are
    /// drawn as parts of their own (`chatfmt::parts`).
    fn message_text_found(
        &self,
        ui: &mut Ui,
        src: &str,
        size: f32,
        found: Option<(&str, Option<usize>)>,
        fold: Option<egui::Id>,
    ) -> Option<String> {
        use super::chatfmt::Part;
        let t = self.t();
        let parts = super::chatfmt::parts(src);
        // the words found are counted part by part, in the order shown
        let mut seen = 0;
        let mut found_in = |s: &str| {
            found.map(|(q, at)| {
                let n = find_spans(&self.shown_text(s).r.text, q).len();
                let here = at.and_then(|a| a.checked_sub(seen)).filter(|a| *a < n);
                seen += n;
                (q, here)
            })
        };
        // only a long text can have more lines than a message shows folded
        let fold = fold.filter(|_| found.is_none()).filter(|_| {
            (src.len() > 300 || src.bytes().filter(|b| *b == b'\n').count() >= FOLD_AT)
                && self.text_lines(ui, &parts, size) > FOLD_AT
        });
        let open = fold.is_some_and(|k| ui.data(|d| d.get_temp::<bool>(k).unwrap_or(false)));
        // the lines still to show when folded
        let mut left = (fold.is_some() && !open).then_some(FOLD_TO);
        let mut link = None;
        for part in &parts {
            if left == Some(0) {
                break;
            }
            let clicked = match part {
                Part::Text(s) => self.text_piece(ui, s, size, found_in(s), false, &mut left),
                Part::Quote(s) => {
                    let f = found_in(s);
                    let inner = egui::Frame::new()
                        .inner_margin(egui::Margin {
                            left: QUOTE_IN as i8,
                            ..Default::default()
                        })
                        .show(ui, |ui| self.text_piece(ui, s, size, f, true, &mut left));
                    let r = inner.response.rect;
                    let bar =
                        Rect::from_min_size(r.min + vec2(1.0, 1.0), vec2(3.0, r.height() - 2.0));
                    ui.painter().rect_filled(bar, 1.5, t.text3);
                    inner.inner
                }
                Part::Table(rows) => {
                    let found: Vec<Vec<_>> = rows
                        .iter()
                        .map(|row| row.iter().map(|c| found_in(c)).collect())
                        .collect();
                    ui.add_space(2.0);
                    let l = self.table_piece(ui, rows, &found, size, &mut left);
                    ui.add_space(2.0);
                    l
                }
                Part::Checks(items) => {
                    // the items as close together as lines of text
                    ui.scope(|ui| {
                        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                        let mut l = None;
                        for (steps, on, text) in items {
                            if left == Some(0) {
                                break;
                            }
                            let f = found_in(text);
                            let clicked = ui
                                .horizontal_top(|ui| {
                                    ui.add_space(*steps as f32 * CHECK_STEP);
                                    paint_list_box(ui, &t, *on, size);
                                    ui.vertical(|ui| {
                                        self.text_piece(ui, text, size, f, false, &mut left)
                                    })
                                    .inner
                                })
                                .inner;
                            l = l.or(clicked);
                        }
                        l
                    })
                    .inner
                }
                Part::Rule => {
                    let w = ui.available_width();
                    let (r, _) = ui.allocate_exact_size(vec2(w, 9.0), Sense::hover());
                    ui.painter()
                        .hline(r.x_range(), r.center().y, Stroke::new(1.0_f32, t.border));
                    if let Some(n) = &mut left {
                        *n -= 1;
                    }
                    None
                }
            };
            link = link.or(clicked);
        }
        if let Some(k) = fold {
            let (name, label) = if open {
                ("Show less", tr("Show less"))
            } else {
                ("Show more", tr("Show more"))
            };
            let b = ui
                .add(egui::Label::new(RichText::new(label).color(t.text2)).sense(Sense::click()))
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            name_it(&b, name);
            if b.clicked() {
                ui.data_mut(|d| d.insert_temp(k, !open));
            }
        }
        link
    }

    /// How many lines `parts` take at the width there is (a table's row
    /// counting as its tallest cell).
    fn text_lines(&self, ui: &Ui, parts: &[super::chatfmt::Part], size: f32) -> usize {
        use super::chatfmt::Part;
        let w = ui.available_width();
        let lines = |s: &str, w: f32| {
            let shown = self.shown_text(s);
            let mut job = self.rich_job(ui, &shown, size, &[], None, false, false);
            job.wrap.max_width = w;
            ui.fonts(|f| f.layout_job(job)).rows.len()
        };
        parts
            .iter()
            .map(|p| match p {
                Part::Text(s) => lines(s, w),
                Part::Quote(s) => lines(s, w - QUOTE_IN),
                Part::Table(rows) => self.table_layout(ui, rows, &[], size).lines.iter().sum(),
                Part::Rule => 1,
                Part::Checks(items) => items
                    .iter()
                    .map(|(steps, _, s)| lines(s, w - *steps as f32 * CHECK_STEP - CHECK_W))
                    .sum(),
            })
            .sum()
    }

    /// How a text as shown (`shown_text`) is laid out: its styles, mentions
    /// and links coloured and the words found lit up (`spans`, `at` the one
    /// the find box is at). `quote`: grey, as in a quote; `strong`: bold, as
    /// a table's header.
    #[allow(clippy::too_many_arguments)]
    fn rich_job(
        &self,
        ui: &Ui,
        shown: &super::kept::ShownText,
        size: f32,
        spans: &[(usize, usize)],
        at: Option<usize>,
        quote: bool,
        strong: bool,
    ) -> egui::text::LayoutJob {
        let t = self.t();
        let (r, mentions, links) = (&shown.r, &shown.mentions, &shown.links);
        let code_bg = if t.dark {
            Color32::from_white_alpha(18)
        } else {
            Color32::from_black_alpha(12)
        };
        // the words found start and end pieces of their own
        let cuts: std::borrow::Cow<[usize]> = if spans.is_empty() {
            std::borrow::Cow::Borrowed(&shown.cuts)
        } else {
            let mut c = shown.cuts.clone();
            c.extend(spans.iter().flat_map(|&(a, b)| [a, b]));
            c.sort_unstable();
            c.dedup();
            std::borrow::Cow::Owned(c)
        };
        let mut job = egui::text::LayoutJob::default();
        for w in cuts.windows(2) {
            let (a, b) = (w[0], w[1]);
            if a >= b {
                continue;
            }
            let look = r
                .runs
                .iter()
                .find(|(x, y, _)| *x <= a && b <= *y)
                .map(|x| x.2)
                .unwrap_or_default();
            let mention = mentions.iter().any(|(x, y)| *x <= a && b <= *y);
            let sz = size
                + match look.heading {
                    1 => 5.0,
                    2 => 3.0,
                    3 => 1.5,
                    _ => 0.0,
                };
            let mut f = egui::TextFormat {
                font_id: if look.code || look.block {
                    FontId::monospace(size - 1.0)
                } else if look.bold || strong {
                    crate::app::bold_font(ui.ctx(), sz)
                } else {
                    FontId::proportional(sz)
                },
                color: if look.quote || quote { t.text2 } else { t.text },
                italics: look.italic,
                ..Default::default()
            };
            if look.strike {
                f.strikethrough = Stroke::new(1.0_f32, f.color);
            }
            if look.code || look.block {
                f.background = code_bg;
            }
            if mention && !look.code && !look.block {
                (f.color, f.background) = t.mention();
            }
            if let Some(k) = spans.iter().position(|(x, y)| *x <= a && b <= *y) {
                f.color = FOUND_TEXT;
                f.background = if at == Some(k) { FOUND_AT_BG } else { FOUND_BG };
            }
            job.append(&r.text[a..b], 0.0, f);
        }
        if r.text.is_empty() {
            job.append("", 0.0, egui::TextFormat::default());
        }
        job.wrap.max_width = f32::INFINITY;
        if !links.is_empty() {
            // colour the links (char ranges of the shown text)
            let full = job.text.clone();
            let char_at = |byte: usize| match shown.cut_chars.get(&byte) {
                Some(&c) => c,
                None => full[..byte].chars().count(),
            };
            for s in job.sections.iter_mut() {
                let (a, b) = (char_at(s.byte_range.start), char_at(s.byte_range.end));
                if links.iter().any(|(ls, le, _)| a < *le && b > *ls) {
                    s.format.color = t.primary;
                    s.format.underline = Stroke::new(1.0_f32, t.primary);
                }
            }
        }
        job
    }

    /// One text part of a message (see `message_text_found`). `left`: the
    /// lines still to show when it is folded, less the ones this takes.
    fn text_piece(
        &self,
        ui: &mut Ui,
        src: &str,
        size: f32,
        found: Option<(&str, Option<usize>)>,
        quote: bool,
        left: &mut Option<usize>,
    ) -> Option<String> {
        let t = self.t();
        // parsed once per text (kept.rs): this runs for every message drawn
        let shown = self.shown_text(src);
        let (spans, at) = match found {
            Some((q, at)) => (find_spans(&shown.r.text, q), at),
            None => (vec![], None),
        };
        let mut job = self.rich_job(ui, &shown, size, &spans, at, quote, false);
        if left.is_none() && shown.links.is_empty() {
            // a plain label: its text can be selected and copied
            ui.add(egui::Label::new(job).wrap());
            return None;
        }
        if let Some(n) = *left {
            job.wrap.max_rows = n;
        }
        let (pos, galley, resp) = egui::Label::new(job)
            .wrap()
            .sense(if shown.links.is_empty() {
                Sense::hover()
            } else {
                Sense::click()
            })
            .layout_in_ui(ui);
        // its text can be selected and copied, links and all
        selectable_galley(ui, &resp, pos, &galley, t.text);
        // what shows of a folded text is what a screen reader reads
        let said: String = galley
            .rows
            .iter()
            .map(|r| r.text() + if r.ends_with_newline { "\n" } else { "" })
            .collect();
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &said));
        if let Some(n) = left {
            *n = if galley.elided {
                0
            } else {
                n.saturating_sub(galley.rows.len())
            };
        }
        follow_link(ui, &resp, |p| link_under(&shown, &galley, pos, p))
    }

    /// The cells of a table laid out: each column as wide as its widest
    /// cell, the widest giving way when there's no room (their text wraps).
    fn table_layout(
        &self,
        ui: &Ui,
        rows: &[Vec<&str>],
        found: &[Vec<Option<(&str, Option<usize>)>>],
        size: f32,
    ) -> TableLayout {
        let cols = rows.iter().map(Vec::len).max().unwrap_or(0).max(1);
        let jobs: Vec<Vec<_>> = rows
            .iter()
            .enumerate()
            .map(|(r, row)| {
                (0..cols)
                    .map(|c| {
                        let shown = self.shown_text(row.get(c).copied().unwrap_or(""));
                        let f = found.get(r).and_then(|x| x.get(c)).copied().flatten();
                        let (spans, at) = match f {
                            Some((q, at)) => (find_spans(&shown.r.text, q), at),
                            None => (vec![], None),
                        };
                        let job = self.rich_job(ui, &shown, size, &spans, at, false, r == 0);
                        (job, shown)
                    })
                    .collect()
            })
            .collect();
        let natural: Vec<f32> = (0..cols)
            .map(|c| {
                jobs.iter()
                    .map(|row| ui.fonts(|f| f.layout_job(row[c].0.clone())).size().x)
                    .fold(0.0, f32::max)
                    + 2.0 * CELL_PAD.x
            })
            .collect();
        let avail = ui.available_width();
        let min = (2.0 * CELL_PAD.x + 40.0).min(avail / cols as f32);
        let widths = super::docs::fit_columns(&natural, avail, min);
        let mut cells = vec![];
        let mut lines = vec![];
        for row in jobs {
            let laid: Vec<_> = row
                .into_iter()
                .zip(&widths)
                .map(|((mut job, shown), w)| {
                    job.wrap.max_width = w - 2.0 * CELL_PAD.x;
                    (ui.fonts(|f| f.layout_job(job)), shown)
                })
                .collect();
            lines.push(laid.iter().map(|(g, _)| g.rows.len()).max().unwrap_or(1));
            cells.push(laid);
        }
        TableLayout {
            widths,
            cells,
            lines,
        }
    }

    /// A table part of a message: the header shaded, the rows right against
    /// each other. `left` as in `text_piece`: a folded one shows the rows
    /// that fit.
    fn table_piece(
        &self,
        ui: &mut Ui,
        rows: &[Vec<&str>],
        found: &[Vec<Option<(&str, Option<usize>)>>],
        size: f32,
        left: &mut Option<usize>,
    ) -> Option<String> {
        let t = self.t();
        let lay = self.table_layout(ui, rows, found, size);
        let total: f32 = lay.widths.iter().sum();
        let mut link = None;
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (r, (row, lines)) in lay.cells.iter().zip(&lay.lines).enumerate() {
                if let Some(n) = left {
                    if *lines > *n {
                        *n = 0;
                        break;
                    }
                    *n -= lines;
                }
                let h = row.iter().map(|(g, _)| g.size().y).fold(0.0, f32::max) + 2.0 * CELL_PAD.y;
                let (rect, resp) = ui.allocate_exact_size(vec2(total, h), Sense::hover());
                if r == 0 {
                    ui.painter().rect_filled(rect, 0.0, t.column_bg);
                }
                let mut x = rect.left();
                for (k, (w, (g, shown))) in lay.widths.iter().zip(row).enumerate() {
                    let cell = Rect::from_min_size(pos2(x, rect.top()), vec2(*w, h));
                    // Middle: neighbours share one line instead of drawing two
                    ui.painter().rect_stroke(
                        cell,
                        0.0,
                        Stroke::new(1.0_f32, t.border),
                        egui::StrokeKind::Middle,
                    );
                    let pos = cell.min + CELL_PAD;
                    // each cell's text can be selected, and its links clicked
                    let base = if shown.links.is_empty() {
                        Sense::hover()
                    } else {
                        Sense::click()
                    };
                    let c = ui.interact(cell, resp.id.with(k), select_sense(ui, base));
                    selectable_galley(ui, &c, pos, g, t.text);
                    if !shown.links.is_empty() {
                        let l = follow_link(ui, &c, |p| link_under(shown, g, pos, p));
                        link = link.take().or(l);
                    }
                    x += w;
                }
                let words: Vec<String> = row.iter().map(|(g, _)| g.text().to_string()).collect();
                resp.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Label, true, words.join(" | "))
                });
            }
        });
        link
    }

    /// The tools at the right of a conversation's header, drawn right to
    /// left: Settings, the menu of the kinds of messages to show (and which
    /// of them have their own button), those buttons, Find and the
    /// followers. `compact`: only the menu, with Followers, Find and
    /// Settings at its top.
    fn channel_tools(
        &mut self,
        ui: &mut Ui,
        cid: u64,
        channel: &Channel,
        compact: bool,
        call_in_menu: bool,
        pinned: &[ChannelPanel],
    ) {
        let t = self.t();
        let mut find = false;
        let mut settings = false;
        let mut call = false;
        let mut mini = false;
        if !compact
            && icon_button(ui, &t, Icon::Settings, "", "Channel settings", false)
                .on_hover_text(tr("Settings"))
                .clicked()
        {
            settings = true;
        }
        // the menu: its button stands out while a kind only it has is shown
        let picked = self.channel_panel;
        let hidden_pick = picked != ChannelPanel::All && !pinned.contains(&picked);
        let menu = icon_button_ex(
            ui,
            &t,
            Icon::Dots,
            "",
            "Channel tools",
            hidden_pick,
            0.0,
            t.text,
            if hidden_pick { t.primary } else { t.text2 },
        )
        .on_hover_text(tr("Channel tools"));
        popup(ui, &menu, ui.id().with(("chan_tools", cid)), 250.0, |ui| {
            if compact {
                let n = channel.members.len();
                let label = format!("{} ({})", tr("Followers"), n);
                if menu_row_named(ui, &t, "Followers", &label, false, |p, c| {
                    line_icon(p, Icon::Person, c, t.text2)
                })
                .clicked()
                {
                    settings = true;
                    close_popup(ui);
                }
                if menu_row_named(
                    ui,
                    &t,
                    "Find in channel",
                    tr("Find in channel"),
                    false,
                    |p, c| line_icon(p, Icon::Search, c, t.text2),
                )
                .clicked()
                {
                    find = true;
                    close_popup(ui);
                }
                // the header's SyncUp and small-window buttons, when a
                // narrow window has no room for them
                if call_in_menu {
                    if menu_row_named(
                        ui,
                        &t,
                        "Start a SyncUp",
                        tr("Start a SyncUp"),
                        false,
                        |p, c| line_icon(p, Icon::Phone, c, t.text2),
                    )
                    .clicked()
                    {
                        call = true;
                        close_popup(ui);
                    }
                    if menu_row_named(
                        ui,
                        &t,
                        "Open in a small window",
                        tr("Open in a small window"),
                        false,
                        |p, c| line_icon(p, Icon::PopOut, c, t.text2),
                    )
                    .clicked()
                    {
                        mini = true;
                        close_popup(ui);
                    }
                }
                ui.separator();
            }
            ui.label(RichText::new(tr("Show")).small().color(t.text2));
            for k in ChannelPanel::KINDS {
                if menu_row_named(ui, &t, k.label(), tr(k.label()), picked == k, |p, c| {
                    line_icon(p, k.icon(), c, t.text2)
                })
                .clicked()
                {
                    self.channel_panel = if picked == k { ChannelPanel::All } else { k };
                    close_popup(ui);
                }
            }
            if !compact {
                ui.separator();
                ui.label(
                    RichText::new(tr("Buttons in the header"))
                        .small()
                        .color(t.text2),
                );
                for k in ChannelPanel::KINDS {
                    let views = &mut self.data.extra.chat_header_views;
                    let mut on = views.iter().any(|v| v == k.key());
                    let r = check(ui, &mut on, tr(k.label()));
                    name_it(&r, &format!("Show {} in the header", k.key()));
                    if r.changed() {
                        views.retain(|v| v != k.key());
                        if on {
                            views.push(k.key().to_string());
                        }
                        self.dirty = true;
                    }
                }
            } else {
                ui.separator();
                if menu_row_named(ui, &t, "Channel settings", tr("Settings"), false, |p, c| {
                    line_icon(p, Icon::Settings, c, t.text2)
                })
                .clicked()
                {
                    settings = true;
                    close_popup(ui);
                }
            }
        });
        if !compact {
            // the kinds picked to have a button, in the menu's order (drawn
            // right to left)
            for &k in pinned.iter().rev() {
                let on = picked == k;
                if icon_button_ex(
                    ui,
                    &t,
                    k.icon(),
                    "",
                    k.label(),
                    on,
                    0.0,
                    t.text,
                    if on { t.primary } else { t.text2 },
                )
                .on_hover_text(tr(k.label()))
                .clicked()
                {
                    self.channel_panel = if on { ChannelPanel::All } else { k };
                }
            }
            if icon_button(
                ui,
                &t,
                Icon::Search,
                "",
                "Find in channel",
                self.channel_find.is_some(),
            )
            .on_hover_text(tr("Find in channel"))
            .clicked()
            {
                find = true;
            }
            // the followers: the first one's picture and how many
            let (r, resp) = ui.allocate_exact_size(vec2(44.0, CONTROL_H), Sense::click());
            name_it(&resp, "Followers");
            if resp.hovered() {
                ui.painter()
                    .rect_filled(r, 6.0, crate::widgets::hover_fill(ui));
            }
            let first: Vec<u64> = channel.members.iter().take(1).copied().collect();
            paint_avatars(
                ui.painter(),
                r.left_center() + vec2(5.0, 0.0),
                8.0,
                &first,
                &self.data,
                t.bg,
            );
            ui.painter().text(
                r.right_center() - vec2(7.0, 0.0),
                Align2::RIGHT_CENTER,
                channel.members.len().to_string(),
                FontId::proportional(12.5),
                t.text2,
            );
            if resp.on_hover_text(tr("Followers")).clicked() {
                settings = true;
            }
        }
        if settings {
            self.modal = Some(Modal::ChannelSettings(cid));
        }
        if call {
            self.open_call_dialog();
        }
        if mini {
            self.open_mini(cid);
        }
        if find {
            // opened with the cursor in it, as Cmd+F; closed when it was open
            self.channel_find = if self.channel_find.is_some() {
                None
            } else {
                ui.memory_mut(|m| m.request_focus(egui::Id::new(("chan_find", cid))));
                Some(String::new())
            };
        }
    }

    /// The row over conversation `cid`'s messages: its bookmarks (each
    /// opens its link) and the button that adds one, the kind of messages
    /// shown, and the find bar at its right. `count` is (the match the find
    /// box is at, how many it found) once something is typed in it. Gives
    /// back a step from that match: -1 to the one above, 1 to the next.
    fn channel_chips(
        &mut self,
        ui: &mut Ui,
        cid: u64,
        find_id: egui::Id,
        count: Option<(Option<usize>, usize)>,
    ) -> Option<isize> {
        let t = self.t();
        let mut step = None;
        let marks = self.channel_bookmarks(cid);
        // the chips start under the Channel tab and clear the line above,
        // level with the box on the right
        ui.add_space(10.0);
        // in a narrow window what doesn't fit goes on the next row (on one
        // row they widened the conversation past the window's edge)
        let indent = egui::Frame::new().inner_margin(egui::Margin {
            left: 16,
            ..Default::default()
        });
        indent.show(ui, |ui| {
            let mut below = false;
            ui.horizontal_wrapped(|ui| {
                let (mut open, mut remove) = (None, None);
                for (id, name, link) in &marks {
                    let chip = bookmark_chip(ui, &t, name).on_hover_text(link.as_str());
                    if chip.clicked() {
                        open = Some(link.clone());
                    }
                    chip.context_menu(|ui| {
                        if menu_item(ui, &t, Icon::Copy, tr("Copy link")).clicked() {
                            ui.ctx().copy_text(link.clone());
                            ui.close_menu();
                        }
                        if menu_item_danger(ui, &t, Icon::Close, tr("Remove bookmark")).clicked() {
                            remove = Some(*id);
                            ui.close_menu();
                        }
                    });
                }
                if let Some(link) = open {
                    self.open_bookmark(ui.ctx(), &link);
                }
                if let Some(id) = remove {
                    self.data.extra.bookmarks.retain(|b| b.id != id);
                    self.dirty = true;
                }
                // with bookmarks to show, a round + after them
                let add = if marks.is_empty() {
                    ui.add(
                        egui::Button::new(
                            RichText::new(tr("Add bookmarks, notes, and more"))
                                .size(13.5)
                                .color(t.text2),
                        )
                        .corner_radius(14),
                    )
                } else {
                    add_bookmark_chip(ui, &t).on_hover_text(tr("Add bookmark"))
                };
                if add.clicked() {
                    self.modal = Some(Modal::Bookmark {
                        title: String::new(),
                        url: String::new(),
                        channel: Some(cid),
                    });
                }
                self.panel_chip(ui);
                // the find bar is at least 236 wide (and its margin): under
                // the chips when they leave less room (at 200 its box was
                // narrower than a word typed in it, with the arrows and
                // "1/3" beside it)
                // (a wrapping row's available width is the whole row's)
                let room =
                    ui.max_rect().right() - ui.min_rect().right() - ui.spacing().item_spacing.x;
                let finding = self.channel_find.is_some();
                below = finding && room < 250.0;
                if finding && !below {
                    // in the room left, so it ends at the row's right
                    let h = ui.spacing().interact_size.y;
                    ui.allocate_ui_with_layout(
                        vec2(room, h),
                        Layout::left_to_right(Align::Center),
                        |ui| step = self.channel_find_bar(ui, find_id, count),
                    );
                }
            });
            if below {
                ui.horizontal(|ui| step = self.channel_find_bar(ui, find_id, count));
            }
        });
        step
    }

    /// The find bar of `channel_chips`, while it is open.
    fn channel_find_bar(
        &mut self,
        ui: &mut Ui,
        find_id: egui::Id,
        count: Option<(Option<usize>, usize)>,
    ) -> Option<isize> {
        let t = self.t();
        let mut q = self.channel_find.take()?;
        let (step, close) = find_bar(
            ui,
            &t,
            find_id,
            &mut q,
            count,
            tr("Find in channel"),
            Some(tr("Narrow messages with has:file, has:link or from:name")),
        );
        if !close {
            self.channel_find = Some(q);
        }
        step
    }

    /// The conversation's newest announcement over its messages: clicking
    /// it goes to the post, "All" lists every announcement (the panel's
    /// Announcements), the x hides it until a newer one is posted.
    fn announcement_banner(&mut self, ui: &mut Ui, cid: u64) {
        let Some((mid, line, who, ts)) = self
            .data
            .channels
            .iter()
            .find(|c| c.id == cid)
            .and_then(|c| c.messages.iter().rev().find(|m| is_announcement(m)))
            .map(|m| {
                (
                    m.id,
                    announcement_line(m),
                    self.data.bot_of(m).unwrap_or_else(|| self.who(m.author)),
                    m.ts,
                )
            })
        else {
            return;
        };
        if self.chat.hidden_notice.get(&cid) == Some(&mid) {
            return;
        }
        let t = self.t();
        let when = local(ts).map(|x| x.text("%-I:%M %p")).unwrap_or_default();
        ui.add_space(8.0);
        egui::Frame::new()
            .outer_margin(egui::Margin::symmetric(16, 0))
            .show(ui, |ui| {
                let w = ui.available_width();
                let (r, resp) = ui.allocate_exact_size(vec2(w, 38.0), Sense::click());
                let fill = if resp.hovered() { t.hover } else { t.card };
                ui.painter().rect(
                    r,
                    8.0,
                    fill,
                    Stroke::new(1.0_f32, t.border),
                    egui::StrokeKind::Inside,
                );
                line_icon(
                    ui.painter(),
                    Icon::Megaphone,
                    r.left_center() + vec2(18.0, 0.0),
                    t.primary,
                );
                // at the right: who and when, then All and the x
                let x_r =
                    Rect::from_center_size(r.right_center() - vec2(18.0, 0.0), vec2(24.0, 24.0));
                let all_text = tr("Show all");
                let all_g = ui.painter().layout_no_wrap(
                    all_text.to_string(),
                    FontId::proportional(13.0),
                    t.primary,
                );
                let all_r = Rect::from_center_size(
                    pos2(x_r.left() - 8.0 - all_g.size().x / 2.0 - 6.0, r.center().y),
                    all_g.size() + vec2(12.0, 8.0),
                );
                let meta = format!("{who} \u{00B7} {when}");
                let meta_w = (r.width() * 0.3).min(160.0);
                let meta_r = paint_fit(
                    ui,
                    pos2(all_r.left() - 10.0, r.center().y),
                    Align2::RIGHT_CENTER,
                    &meta,
                    FontId::proportional(12.0),
                    t.text3,
                    meta_w,
                );
                paint_fit(
                    ui,
                    r.left_center() + vec2(34.0, 0.0),
                    Align2::LEFT_CENTER,
                    &line,
                    FontId::proportional(14.0),
                    t.text,
                    (meta_r.left() - 12.0 - (r.left() + 34.0)).max(20.0),
                );
                name_it(&resp, "Announcement banner");
                let all = ui.interact(all_r, ui.id().with(("notice_all", cid)), Sense::click());
                if all.hovered() {
                    ui.painter().rect_filled(all_r, 6.0, t.accent_bg);
                }
                ui.painter()
                    .galley(all_r.center() - all_g.size() / 2.0, all_g, t.primary);
                name_it(&all, "All announcements");
                let x = ui.interact(x_r, ui.id().with(("notice_hide", cid)), Sense::click());
                if x.hovered() {
                    ui.painter().rect_filled(x_r, 6.0, t.hover);
                }
                line_icon(ui.painter(), Icon::Close, x_r.center(), t.text3);
                name_it(&x, "Hide announcement");
                if x.clicked() {
                    self.chat.hidden_notice.insert(cid, mid);
                } else if all.clicked() {
                    self.channel_panel = ChannelPanel::Announcements;
                } else if resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    self.chat.jump_to = Some(mid);
                }
            });
    }

    /// The chip naming the kind of messages picked in the panel beside them
    /// (all of them show again on clicking it).
    fn panel_chip(&mut self, ui: &mut Ui) {
        let label = match self.channel_panel {
            ChannelPanel::All => return,
            ChannelPanel::Pinned => tr("Pinned messages"),
            ChannelPanel::Announcements => tr("Announcements"),
            ChannelPanel::Replies => tr("Messages with replies"),
            ChannelPanel::Saved => tr("Saved messages"),
            ChannelPanel::Files => tr("Messages with files"),
            ChannelPanel::Links => tr("Messages with links"),
            ChannelPanel::Tasks => tr("Messages turned into tasks"),
        };
        if ui
            .add(egui::Button::new(format!("{}  \u{00D7}", label)).corner_radius(14))
            .clicked()
        {
            self.channel_panel = ChannelPanel::All;
        }
    }

    /// The bookmarks added in conversation `cid`, in the order they were
    /// added: (id, name, link).
    pub(super) fn channel_bookmarks(&self, cid: u64) -> Vec<(u64, String, String)> {
        self.data
            .extra
            .bookmarks
            .iter()
            .filter(|b| b.channel == Some(cid))
            .map(|b| (b.id, b.title.clone(), b.url.clone()))
            .collect()
    }

    /// Opens a bookmark's link: a workboard:// one in the app (true when it
    /// went somewhere), any other in the browser.
    pub(super) fn open_bookmark(&mut self, ctx: &egui::Context, link: &str) -> bool {
        if link.starts_with("workboard://") || super::nav::parse_web_link(link) {
            return self.open_link(link);
        }
        ctx.open_url(egui::OpenUrl::new_tab(web_address(link)));
        false
    }

    /// Chat with no conversation yet: what channels and direct messages
    /// are for, and the buttons to start one.
    fn chat_empty_state(&mut self, ui: &mut Ui) {
        let t = self.t();
        // empty state: no channel or DM yet
        let mut make = false;
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.28).max(40.0));
            let (r, _) = ui.allocate_exact_size(vec2(56.0, 56.0), Sense::hover());
            ui.painter().rect_filled(r, 14.0, t.accent_bg);
            super::shell::line_icon(ui.painter(), Icon::Chat, r.center(), t.accent_text);
            ui.add_space(14.0);
            ui.label(RichText::new(tr("Chat with your team")).size(22.0).color(t.text));
            ui.add_space(4.0);
            ui.label(RichText::new(tr("Channels keep conversations about a topic in one place. Direct messages are for one-on-one talks and calls.")).color(t.text2));
            ui.add_space(18.0);
            let mut buttons = |ui: &mut Ui, wide: f32, narrow: f32| {
                let b = ui.add(Tint(primary_btn(&t, tr("#  Create a Channel")).min_size(vec2(wide, CONTROL_H))));
                name_it(&b, "Create a Channel");
                if b.clicked() {
                    make = true;
                }
                if icon_button_ex(ui, &t, Icon::Send, tr("Message someone"), "Message someone", true, wide, t.text, t.text2).clicked() {
                    self.new_message_open = true;
                }
                if icon_button_ex(ui, &t, Icon::Teams, tr("Work together"), "Work together", true, narrow, t.text, t.text2).on_hover_text(tr("Share this workspace so others can chat with you")).clicked() {
                    self.modal = Some(self.together_modal());
                }
            };
            let w = 170.0 * 2.0 + 150.0 + 16.0;
            if ui.available_width() >= w {
                ui.horizontal(|ui| {
                    ui.add_space(((ui.available_width() - w) / 2.0).max(0.0));
                    buttons(ui, 170.0, 150.0);
                });
            } else {
                // a narrow window: one under another (in a row the last
                // ran past the window's edge)
                let bw = (ui.available_width() - 32.0).min(240.0);
                buttons(ui, bw, bw);
            }
        });
        if make {
            self.apply_chat(vec![ChatAction::NewChannel("general".into())]);
        }
    }

    /// Moves the red "New" line of the open conversation (`ChatUi::read_line`)
    /// for this frame: `at` is where its messages are, in time order.
    /// Returns the time of its newest message.
    fn update_read_line(
        &mut self,
        ctx: &egui::Context,
        cid: u64,
        at: &std::rc::Rc<Vec<(usize, usize)>>,
    ) -> i64 {
        let first_unread = self.first_unread(at);
        let newest = at
            .last()
            .map(|&(c, m)| self.data.channels[c].messages[m].ts)
            .unwrap_or(0);
        let pass = ctx.cumulative_pass_nr();
        let reopened = pass > self.chat.drawn_pass + 1;
        self.chat.drawn_pass = pass;
        match self.chat.read_line {
            Some((c, line)) if c == cid && !reopened => {
                // messages that come in while I'm scrolled up or away from
                // the window: the line goes above the first of them
                if line.is_none() && (!self.chat.at_bottom || self.notify_rt.away) {
                    self.chat.read_line = Some((cid, first_unread));
                } else if line.is_some()
                    && self.chat.at_bottom
                    && !self.notify_rt.away
                    && self.chat.keep_unread != Some(cid)
                    && self
                        .chat
                        .bottom_seen
                        .is_some_and(|(c, ts)| c == cid && newest > ts)
                {
                    // a message comes in while I'm reading along at the
                    // bottom: I've caught up, and a line left above the
                    // earlier ones would make them look still unread
                    self.chat.read_line = Some((cid, None));
                }
            }
            _ => {
                self.chat.read_line = Some((cid, first_unread));
                self.chat.bottom_seen = Some((cid, newest));
                self.chat.at_bottom = true;
            }
        }
        newest
    }

    /// The top of a conversation: its name, topic, people and the call and
    /// tab buttons.
    fn channel_header(&mut self, ui: &mut Ui, cid: u64, channel: &Channel, no_messages: bool) {
        let t = self.t();
        egui::Frame::new()
            .inner_margin(egui::Margin {
                left: 16,
                right: 12,
                top: 8,
                bottom: 0,
            })
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.set_height(30.0);
                    let title = match channel.kind {
                        ChannelKind::Channel if channel.private => channel.name.clone(),
                        ChannelKind::Channel => format!("# {}", channel.name),
                        ChannelKind::Direct => self.channel_label(&channel),
                    };
                    // a DM: whether the other person is online, as a dot
                    // after their name (only when the server says)
                    let mut presence = None;
                    if channel.kind == ChannelKind::Direct {
                        if let Some(m) = channel
                            .members
                            .iter()
                            .find(|m| **m != self.data.me)
                            .or(channel.members.first())
                            .and_then(|m| self.data.member(*m))
                        {
                            let (r, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
                            paint_avatar(ui.painter(), r.center(), 10.0, m, t.bg);
                            presence = self.is_online(m.id);
                        }
                    }
                    if channel.kind == ChannelKind::Channel && channel.private {
                        let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                        line_icon(ui.painter(), Icon::Lock, r.center(), t.text2);
                    }
                    // the conversation's tools as there is room for them, the
                    // name keeping at least 120: all of them, without the
                    // kinds of messages picked as buttons, or only the menu
                    // (which has them all). Followers, Find, the menu and
                    // Settings, each with a gap, then each picked kind
                    let picked: Vec<ChannelPanel> = ChannelPanel::KINDS
                        .into_iter()
                        .filter(|k| {
                            self.data
                                .extra
                                .chat_header_views
                                .iter()
                                .any(|v| v == k.key())
                        })
                        .collect();
                    let bare = 44.0 + 3.0 * 36.0 + 12.0;
                    let full = bare + picked.len() as f32 * 36.0;
                    // the other buttons on the right, measured (a guess let
                    // them run over the name in a narrow window): Ask and
                    // Summarize lose their words first, then SyncUp and the
                    // small window move into the menu
                    let sp = ui.spacing().item_spacing.x;
                    let summarize = self.ai_offered() && !no_messages;
                    let bell = channel.kind == ChannelKind::Channel;
                    let icon_w = icon_button_width(ui, "") + sp;
                    let others = |words: bool, in_menu: bool| {
                        let worded = |s: &str| {
                            if words {
                                icon_button_width(ui, &tr(s)) + sp
                            } else {
                                icon_w
                            }
                        };
                        let mut w = 6.0 + worded("Ask");
                        if summarize {
                            w += worded("Summarize");
                        }
                        if bell {
                            w += icon_w;
                        }
                        if !in_menu {
                            w += 2.0 * icon_w;
                        }
                        w
                    };
                    let dot_w = if presence.is_some() { 14.0 } else { 0.0 };
                    let avail = ui.available_width() - dot_w;
                    let small_window = self.tier == super::shell::Tier::Compact;
                    let wide = avail - others(true, false) - 120.0;
                    let menu_only = 36.0;
                    // (tools compact, picked kinds, tools width, words, call
                    // and small window in the menu)
                    let (compact, pinned, tools, words, in_menu) = if !small_window && wide >= full
                    {
                        (false, picked, full, true, false)
                    } else if !small_window && wide >= bare {
                        (false, vec![], bare, true, false)
                    } else if avail - others(true, false) - menu_only >= 100.0 {
                        (true, vec![], menu_only, true, false)
                    } else if avail - others(false, false) - menu_only >= 80.0 {
                        (true, vec![], menu_only, false, false)
                    } else {
                        (true, vec![], menu_only, false, true)
                    };
                    let buttons = others(words, in_menu) + tools;
                    let room = (avail - buttons).max(40.0);
                    ui.scope(|ui| {
                        ui.set_max_width(room);
                        ui.add(
                            egui::Label::new(RichText::new(title.clone()).size(15.5).color(t.text))
                                .truncate(),
                        );
                    });
                    if let Some(on) = presence {
                        let (r, resp) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
                        name_it(&resp, "Presence");
                        crate::widgets::paint_presence(
                            ui.painter(),
                            r.center(),
                            3.5,
                            on,
                            t.bg,
                            t.text3,
                        );
                        resp.on_hover_text(tr(if on { "Online" } else { "Offline" }));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        // the conversation's tools (they were a panel beside
                        // the messages): settings, the menu of kinds of
                        // messages, the kinds picked to have their own
                        // button, find and followers; a compact window has
                        // only the menu, with the rest in it
                        self.channel_tools(ui, cid, channel, compact, in_menu, &pinned);
                        ui.add_space(6.0);
                        if channel.kind == ChannelKind::Channel {
                            // how this channel notifies me (notify.rs)
                            let mode = self.data.extra.notify.channel_mode(cid).to_string();
                            let bell = icon_button(
                                ui,
                                &t,
                                if mode == "nothing" {
                                    Icon::BellOff
                                } else {
                                    Icon::Bell
                                },
                                "",
                                "Channel notifications",
                                false,
                            );
                            let bell = bell.on_hover_text(tr("Notifications for this channel"));
                            popup(ui, &bell, ui.id().with(("chan_notify", cid)), 240.0, |ui| {
                                ui.label(
                                    RichText::new(tr("Notify me about")).small().color(t.text2),
                                );
                                for (m, label) in [
                                    ("all", "Every new message"),
                                    ("mentions", "Only @mentions and my threads"),
                                    ("nothing", "Nothing"),
                                ] {
                                    if radio(ui, mode == m, tr(label)).clicked() {
                                        self.data.extra.notify.set_channel_mode(cid, m);
                                        self.dirty = true;
                                        close_popup(ui);
                                    }
                                }
                            });
                        }
                        if icon_button_ex(
                            ui,
                            &t,
                            Icon::Edit,
                            if words { tr("Ask") } else { "" },
                            "Ask",
                            false,
                            0.0,
                            t.text2,
                            t.text2,
                        )
                        .on_hover_text(tr("Ask"))
                        .clicked()
                        {
                            self.section = Section::Ai;
                        }
                        if self.ai_offered() && !no_messages {
                            let b = icon_button_ex(
                                ui,
                                &t,
                                Icon::Sparkle,
                                if words { tr("Summarize") } else { "" },
                                "Summarize conversation",
                                false,
                                0.0,
                                t.text2,
                                super::ai::AI_VIOLET,
                            )
                            .on_hover_text(tr("Sum up this conversation with AI"));
                            if b.clicked() {
                                let label = title.clone();
                                self.ai_summarize_channel(cid, &label);
                            }
                        }
                        // in the menu when there is no room (channel_tools)
                        if !in_menu {
                            if icon_button(ui, &t, Icon::Phone, "", "Start a SyncUp", false)
                                .on_hover_text(tr("Start a SyncUp"))
                                .clicked()
                            {
                                self.open_call_dialog();
                            }
                            // this conversation in a small window above other apps (mini.rs)
                            if icon_button(
                                ui,
                                &t,
                                Icon::PopOut,
                                "",
                                "Open in a small window",
                                false,
                            )
                            .on_hover_text(tr("Open in a small window"))
                            .clicked()
                            {
                                self.open_mini(cid);
                            }
                        }
                    });
                });
                // wraps in a narrow conversation instead of widening it
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 14.0;
                    // the tabs in my order: each can be dragged to another
                    // place, the others leave a line where it lands
                    let tabs = self.channel_tabs(cid);
                    let mut rects: Vec<Rect> = Vec::with_capacity(tabs.len());
                    let mut lifted: Option<(usize, bool)> = None; // (tab, let go this frame)
                    let mut remove: Option<usize> = None;
                    for (i, tab) in tabs.iter().enumerate() {
                        let chan = tab == "Channel";
                        let color = if chan { t.text } else { t.text2 };
                        let g = ui.painter().layout_no_wrap(
                            tr(tab).into(),
                            FontId::proportional(14.0),
                            color,
                        );
                        let w = if chan {
                            g.size().x + 34.0
                        } else {
                            g.size().x + 8.0
                        };
                        let (r, _) = ui.allocate_exact_size(vec2(w, 34.0), Sense::hover());
                        let resp = ui.interact(
                            r,
                            ui.id().with(("chan_tab", cid, tab.as_str())),
                            Sense::click_and_drag(),
                        );
                        name_it(&resp, &format!("Tab {}", tab));
                        rects.push(r);
                        if resp.dragged() || resp.drag_stopped() {
                            lifted = Some((i, resp.drag_stopped()));
                        }
                        let dim = if resp.dragged() { 0.35 } else { 1.0 };
                        let p = ui.painter();
                        if chan {
                            let ic = Rect::from_center_size(
                                pos2(r.left() + 13.0, r.center().y),
                                vec2(15.0, 15.0),
                            );
                            p.rect_filled(
                                ic,
                                3.0,
                                Color32::from_rgb(0x5f, 0x55, 0xee).gamma_multiply(dim),
                            );
                            p.text(
                                ic.center(),
                                Align2::CENTER_CENTER,
                                "#",
                                FontId::proportional(10.0),
                                Color32::WHITE.gamma_multiply(dim),
                            );
                            let at = pos2(r.left() + 26.0, r.center().y - g.size().y / 2.0);
                            p.galley(at, g.clone(), color.gamma_multiply(dim));
                            p.galley(at + vec2(0.3, 0.0), g, color.gamma_multiply(dim));
                            p.rect_filled(
                                Rect::from_min_max(pos2(r.left(), r.bottom() - 2.0), r.max),
                                1.0,
                                t.text.gamma_multiply(dim),
                            );
                        } else {
                            if resp.hovered() && !resp.dragged() {
                                p.rect_filled(r.shrink2(vec2(-2.0, 2.0)), 6.0, t.hover);
                            }
                            p.galley(r.center() - g.size() / 2.0, g, color.gamma_multiply(dim));
                        }
                        if resp.clicked() {
                            if let Some(v) = ViewKind::ALL.into_iter().find(|v| v.label() == tab) {
                                self.view = v;
                                // a channel made with "Add a List" opens its own List
                                let to = channel
                                    .list
                                    .filter(|l| self.data.location_exists(Location::List(*l)))
                                    .map(Location::List)
                                    .unwrap_or(Location::Everything);
                                self.actions.push(Action::Go(to));
                            }
                        }
                        if !chan {
                            resp.context_menu(|ui| {
                                if menu_item_danger(ui, &t, Icon::Close, tr("Remove")).clicked() {
                                    remove = Some(i);
                                    ui.close_menu();
                                }
                            });
                        }
                    }
                    if let (Some((from, dropped)), Some(p)) =
                        (lifted, ui.ctx().pointer_latest_pos())
                    {
                        let to = tab_drop_place(&rects, from, p);
                        if dropped {
                            let mut order = tabs.clone();
                            let tab = order.remove(from);
                            order.insert(to, tab);
                            self.set_channel_tabs(cid, order);
                        } else {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                            // the line where it lands, halfway into the gap
                            if to != from {
                                let x = if to < from {
                                    rects[to].left() - 7.0
                                } else {
                                    rects[to].right() + 7.0
                                };
                                let row = rects[to];
                                ui.painter().line_segment(
                                    [pos2(x, row.top() + 6.0), pos2(x, row.bottom() - 6.0)],
                                    Stroke::new(2.0_f32, t.primary),
                                );
                            }
                            // the tab follows the mouse
                            let fg = ui.ctx().layer_painter(egui::LayerId::new(
                                egui::Order::Tooltip,
                                ui.id().with(("chan_tab_lift", cid)),
                            ));
                            let g = fg.layout_no_wrap(
                                tr(&tabs[from]).into(),
                                FontId::proportional(14.0),
                                t.text,
                            );
                            let r = Rect::from_center_size(p, g.size() + vec2(20.0, 12.0));
                            fg.rect(
                                r,
                                6.0,
                                t.bg,
                                Stroke::new(1.0_f32, t.border),
                                egui::StrokeKind::Inside,
                            );
                            fg.galley(r.center() - g.size() / 2.0, g, t.text);
                        }
                    }
                    if let Some(i) = remove {
                        let mut order = tabs.clone();
                        order.remove(i);
                        self.set_channel_tabs(cid, order);
                    }
                    // "+ View" adds a tab here; it doesn't leave the channel
                    let vr = ui.add(ghost(
                        egui::Button::new(RichText::new(tr("+  View")).size(14.0).color(t.text2))
                            .min_size(vec2(0.0, 30.0)),
                    ));
                    popup(ui, &vr, ui.id().with(("chan_view", cid)), 180.0, |ui| {
                        for v in ViewKind::ALL
                            .into_iter()
                            .filter(|v| *v != ViewKind::Overview)
                        {
                            let have = tabs.iter().any(|x| x == v.label());
                            if ui
                                .add_enabled(!have, egui::Button::new(tr(v.label())))
                                .clicked()
                            {
                                let mut order = tabs.clone();
                                order.push(v.label().to_string());
                                self.set_channel_tabs(cid, order);
                                close_popup(ui);
                            }
                        }
                    });
                });
            });
    }

    pub(super) fn chat(&mut self, ui: &mut Ui) {
        let t = self.t();
        // nothing open, or (from a search, a saved place, a link) a channel I
        // may not see: the first one in my list instead
        if self.chat.open.map_or(true, |id| {
            self.data
                .channels
                .iter()
                .any(|c| c.id == id && !self.can_see(c))
        }) {
            self.chat.open = self
                .data
                .channels
                .iter()
                .find(|c| self.listed(c))
                .map(|c| c.id);
            self.leave_thread();
        }
        let mut acts: Vec<ChatAction> = vec![];
        let Some(cid) = self.chat.open else {
            self.chat_empty_state(ui);
            return;
        };
        let Some(ci) = self.data.channels.iter().position(|c| c.id == cid) else {
            self.chat.open = None;
            return;
        };
        // a second copy of a direct message opens as the one that shows
        let primary = self.dm_primary(&self.data.channels[ci]);
        if primary != cid {
            self.chat.open = Some(primary);
            // a thread opened in that copy (from a notification or the
            // Inbox) stays open: the shown copy has its messages too
            let keep = self.chat.thread_open.is_some_and(|tid| {
                self.conversation(&self.data.channels[ci])
                    .iter()
                    .any(|d| d.messages.iter().any(|m| m.id == tid))
            });
            if !keep {
                self.leave_thread();
            }
            return;
        }
        // the copies whose messages show here: this one and its duplicates
        let copies: Vec<usize> = self
            .conversation(&self.data.channels[ci])
            .iter()
            .filter_map(|d| self.data.channels.iter().position(|c| c.id == d.id))
            .collect();
        // where each message is, in time order (the messages themselves are
        // copied below only for the rows drawn: a long channel's history
        // isn't copied on every frame; the order is kept until it changes)
        let at = self.message_order(&copies);
        let no_messages = at.is_empty();
        // where I'd read up to (see ChatUi::read_line)
        let newest = self.update_read_line(ui.ctx(), cid, &at);
        let line_at = self.chat.read_line.and_then(|(_, l)| l);
        // the channel's own settings, without its messages
        let messages = std::mem::take(&mut self.data.channels[ci].messages);
        let channel = self.data.channels[ci].clone();
        self.data.channels[ci].messages = messages;
        if self.chat.keep_unread.is_some_and(|k| k != cid) {
            self.chat.keep_unread = None;
        }
        // a closed conversation that's opened again is back in the sidebar
        if self.data.extra.closed_dms.iter().any(|(id, _)| *id == cid) {
            self.data.extra.closed_dms.retain(|(id, _)| *id != cid);
            self.data.extra.closed_dm_seen.remove(&cid);
            self.dirty = true;
        }

        // ---- a profile, in the thread's place
        self.profile_panel(ui);
        // ---- thread panel (not while the thread is in its own window)
        let mut thread_rect: Option<Rect> = None;
        if let Some(tid) = self
            .chat
            .thread_open
            .filter(|_| self.chat.thread_window.is_none() && self.chat.profile.is_none())
        {
            // (where it is, not a copy of it and its replies)
            let found = at.iter().find_map(|&(c, m)| {
                let ch = self.data.channels.get(c)?;
                (ch.messages.get(m)?.id == tid).then_some((ch.id, ThreadAt { c, m, id: tid }))
            });
            if let Some((pc, parent)) = found {
                // the replies on screen are read: they leave Replies' Unread
                // and the Inbox badge (not while the window is behind
                // another app, as for the channel)
                if !self.notify_rt.away {
                    self.mark_thread_read(pc, parent);
                }
                // wider by dragging its left edge; the conversation keeps room.
                // In a small window it narrows to leave the conversation 340
                // (it was squeezed under the thread, drawn over its messages)
                let avail = ui.available_width();
                let max_w = (avail - 480.0).max(THREAD_W);
                let tight = avail - THREAD_W < 340.0;
                let narrow_w = (avail - 340.0).clamp(240.0, THREAD_W);
                let mut panel = egui::SidePanel::right("thread");
                panel = if tight {
                    panel.exact_width(narrow_w).resizable(false)
                } else {
                    panel
                        .default_width(THREAD_W)
                        .width_range(300.0..=max_w)
                        .resizable(true)
                };
                self.focus_on_open(
                    ui.ctx(),
                    "thread",
                    tid,
                    egui::Id::new(super::files::THREAD_BOX),
                );
                let frame = egui::Frame::new()
                    .fill(t.column_bg)
                    .inner_margin(egui::Margin::symmetric(14, 10));
                if self.tier == super::shell::Tier::Compact {
                    // one column: the thread is laid over the conversation
                    // instead of beside it
                    let over = ui.max_rect();
                    egui::Area::new(egui::Id::new("thread_over"))
                        .order(egui::Order::Middle)
                        .fixed_pos(over.min)
                        .constrain(false)
                        .movable(false)
                        .show(ui.ctx(), |ui| {
                            ui.set_clip_rect(over);
                            let mut inner = ui.new_child(
                                egui::UiBuilder::new()
                                    .max_rect(over)
                                    .layout(Layout::top_down(Align::Min)),
                            );
                            inner.painter().rect_filled(over, 0.0, t.column_bg);
                            // clicks on it stay off the messages under it
                            // (and give the layer its size, for the wheel)
                            ui.allocate_rect(over, Sense::click());
                            frame.show(&mut inner, |ui| {
                                ui.set_min_size(over.size() - vec2(28.0, 20.0));
                                self.thread_body(ui, cid, &channel, tid, parent, false, &mut acts);
                            });
                        });
                    thread_rect = Some(over);
                } else {
                    // slides in from the right as it opens or shows another thread
                    let panel = crate::motion::enter(
                        ui,
                        egui::Id::new("thread_panel_in"),
                        tid,
                        vec2(28.0, 0.0),
                        |ui| {
                            // kept, to slide away when it closes
                            crate::motion::kept(ui, egui::Id::new(THREAD_PANEL), |ui| {
                                panel.frame(frame).show_inside(ui, |ui| {
                                    self.thread_body(
                                        ui, cid, &channel, tid, parent, false, &mut acts,
                                    );
                                })
                            })
                        },
                    );
                    thread_rect = Some(panel.response.rect);
                }
                self.chat.thread_panel_pass = ui.ctx().cumulative_pass_nr();
                if self.escape_closes_thread(ui.ctx(), false) {
                    acts.push(ChatAction::CloseThread);
                }
            }
        }
        // pictures and videos dragged in from Finder
        self.take_dropped(ui.ctx(), thread_rect);
        let dragging = ui.ctx().input(|i| !i.raw.hovered_files.is_empty());

        // Cmd+F: the find box with the cursor in it, its words selected so
        // typing replaces them (not under a dialog or the task window)
        let find_id = egui::Id::new(("chan_find", cid));
        if self.modal.is_none()
            && self.palette.is_none()
            && self.open_task.is_none()
            && self.viewer.is_none()
            && self.file_view.is_none()
            && self.quick_add.is_none()
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::F))
        {
            let n = self
                .channel_find
                .get_or_insert_with(String::new)
                .chars()
                .count();
            let mut st = egui::TextEdit::load_state(ui.ctx(), find_id).unwrap_or_default();
            st.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                egui::text::CCursor::new(0),
                egui::text::CCursor::new(n),
            )));
            st.store(ui.ctx(), find_id);
            ui.memory_mut(|m| m.request_focus(find_id));
        }
        // ---- conversation (header with tabs, side panel, messages, composer)
        let conv = egui::CentralPanel::default().frame(egui::Frame::new().fill(t.bg)).show_inside(ui, |ui| {
            // header: the channel's name, topic and tabs
            self.channel_header(ui, cid, &channel, no_messages);
            let r = ui.available_rect_before_wrap();
            ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0_f32, t.border));
            // the find box finds without hiding anything, as a web browser's
            // does: every message shows, the words found lit up, and it goes
            // from one to the next. "has:file", "has:link" and "from:name"
            // say which messages it looks in (msgquery.rs)
            let find_text = self.channel_find.clone().unwrap_or_default();
            let find = MsgQuery::parse(&find_text);
            let q = find.text.clone();
            let finding = !q.is_empty() || find.narrows();
            let panel = self.channel_panel;
            // worked out again only when the messages, the find box or the
            // panel change (finding lowercases every message)
            let key = self.inbox_key();
            let kept = match (key, &*self.kept.matching.borrow()) {
                (Some(k), Some((kk, kc, kf, kp, v))) if k == *kk && *kc == cid && *kf == find_text && *kp == panel => Some(v.clone()),
                _ => None,
            };
            let found = kept.unwrap_or_else(|| {
                let msg = |&(c, m): &(usize, usize)| self.data.channels.get(c)?.messages.get(m);
                let places: Vec<(usize, usize)> = at
                    .iter()
                    .filter(|p| {
                        msg(p).is_some_and(|m| match panel {
                            ChannelPanel::Pinned => m.pinned,
                            ChannelPanel::Announcements => is_announcement(m),
                            ChannelPanel::Replies => !m.replies.is_empty(),
                            ChannelPanel::Tasks => m.task.is_some(),
                            ChannelPanel::Saved => m.saved || m.replies.iter().any(|r| r.saved),
                            ChannelPanel::Files => in_thread(m, has_files),
                            ChannelPanel::Links => in_thread(m, has_links),
                            ChannelPanel::All => true,
                        })
                    })
                    .copied()
                    .collect();
                let hits = if finding {
                    places.iter().filter_map(msg).filter(|m| find.fits(m, &self.data)).flat_map(|m| (0..self.found_count(m, &q)).map(move |k| (m.id, k))).collect()
                } else {
                    vec![]
                };
                let hit_ids = std::rc::Rc::new(hits.iter().map(|h: &(u64, usize)| h.0).collect());
                let v = std::rc::Rc::new(Found { places, hits, hit_ids });
                if let Some(k) = key {
                    *self.kept.matching.borrow_mut() = Some((k, cid, find_text.clone(), panel, v.clone()));
                }
                v
            });
            let hits = &found.hits;
            // the match the box is at: the one it was at while that's still
            // found, else the newest (the list starts at its bottom, and a
            // browser starts from where the page is)
            let before = self.chat.find_at.as_ref().filter(|(c, _, _)| *c == cid).map(|(_, f, h)| (f.clone(), *h));
            let mut cur = before.as_ref().filter(|(f, _)| *f == find_text).and_then(|(_, h)| hits.iter().position(|x| x == h)).or(hits.len().checked_sub(1));
            let step = self.channel_chips(ui, cid, find_id, finding.then_some((cur, hits.len())));
            if panel == ChannelPanel::All {
                self.announcement_banner(ui, cid);
            }
            if let (Some(s), Some(i)) = (step, cur) {
                cur = Some((i as isize + s).rem_euclid(hits.len() as isize) as usize);
            }
            let find_at = cur.map(|i| hits[i]);
            // a match in another message (or the arrows pressed) comes into
            // sight, however far back it is; not in Files, which shows the
            // files instead of the messages
            if let Some(h) = find_at.filter(|h| (step.is_some() || before.as_ref().map(|b| b.1 .0) != Some(h.0)) && panel != ChannelPanel::Files) {
                self.chat.jump_to = Some(h.0);
            }
            self.chat.find_at = find_at.map(|h| (cid, find_text.clone(), h));
            self.chat.find_lit = finding.then(|| FindLit { cid, q: q.clone(), ids: found.hit_ids.clone(), at: find_at });
            // a gap and a hairline under the chips, so a message scrolled up
            // under them reads as cut off by the list, not covered by a chip
            ui.add_space(4.0);
            let line = ui.available_rect_before_wrap();
            ui.painter().hline(line.left() + 14.0..=line.right() - 14.0, line.top(), Stroke::new(0.5_f32, t.border));
            ui.add_space(2.0);
            let composer_h = (140.0_f32 + if self.chat.channel.files.is_empty() { 0.0 } else { 76.0 }).max(composer_seen(ui, ("chat_composer_h", cid)));
            // the messages shown are `found.places` (each one there: they were
            // looked up when found, and kept only while nothing changed)
            fn msg_at<'a>(d: &'a Data, &(c, m): &(usize, usize)) -> Option<&'a Message> {
                d.channels.get(c)?.messages.get(m)
            }
            let matching = &found.places;
            // the newest messages; earlier ones a page at a time on asking
            let mut limit = match self.chat.window {
                Some((c, n)) if c == cid => n,
                _ => CHAT_PAGE,
            };
            // a message to go to is shown, however far back it is
            if let Some(id) = self.chat.jump_to {
                match matching.iter().position(|p| msg_at(&self.data, p).is_some_and(|m| m.id == id)) {
                    Some(i) if matching.len() - i > limit => {
                        limit = matching.len() - i;
                        self.chat.window = Some((cid, limit));
                    }
                    Some(_) => {}
                    None => self.chat.jump_to = None,
                }
            }
            // (going to a message, the list isn't held at its bottom; the
            // light goes out on time even when its message isn't drawn)
            let now = ui.input(|i| i.time);
            if self.chat.flash.is_some_and(|(_, _, at)| now - at >= FLASH_SECS) {
                self.chat.flash = None;
            }
            // (nor while the find box is at a match: the list scrolls to it a
            // frame later, and would be pulled back down)
            let going = self.chat.jump_to.is_some() || self.chat.flash.is_some_and(|(c, _, _)| c == cid) || find_at.is_some();
            // Files: the files themselves in place of their messages
            // (there the find box narrows them: no words to light up)
            // (worked out once for what was found: kept with it)
            let lang = crate::i18n::lang();
            let kept_files = match &self.chat.gallery {
                Some((f, l, files)) if std::rc::Rc::ptr_eq(f, &found) && *l == lang => Some(files.clone()),
                _ => None,
            };
            let gallery = (panel == ChannelPanel::Files).then(|| {
                kept_files.unwrap_or_else(|| {
                    let ids: std::collections::HashSet<u64> = match &self.chat.find_lit {
                        Some(l) => (*l.ids).clone(),
                        None => matching.iter().filter_map(|p| msg_at(&self.data, p)).map(|m| m.id).collect(),
                    };
                    let msgs = at.iter().filter_map(|&(c, m)| {
                        let ch = self.data.channels.get(c)?;
                        Some((ch.id, ch.messages.get(m)?)).filter(|(_, m)| ids.contains(&m.id))
                    });
                    std::rc::Rc::new(self.sent_files(msgs, |m| has_files(m) && find.fits(m, &self.data)))
                })
            });
            if let Some(files) = &gallery {
                self.chat.gallery = Some((found.clone(), lang, files.clone()));
            }
            let links_none = panel == ChannelPanel::Links && matching.is_empty();
            let earlier = if gallery.is_some() { 0 } else { matching.len().saturating_sub(limit) };
            // where the rows to draw are; each is copied only when drawn (rows
            // scrolled out of sight aren't, see below)
            let shown: Vec<((usize, usize), u64, i64, u64, bool)> = if gallery.is_some() { vec![] } else { matching[earlier..].iter().filter_map(|at| Some((*at, msg_at(&self.data, at)?))).map(|(at, m)| (at, m.id, m.ts, run_key(m), m.post_title.is_none() && m.call.is_none())).collect() };
            // rows out of sight aren't laid out (see LazyRows)
            let mut rows = crate::widgets::LazyRows::new(ui.ctx());
            let list = egui::ScrollArea::vertical().id_salt(("chat_scroll", cid, gallery.is_some())).max_height(ui.available_height() - composer_h).auto_shrink([false, false]).stick_to_bottom(!going && gallery.is_none()).show(ui, |ui| {
                egui::Frame::new().inner_margin(egui::Margin::symmetric(20, 10)).show(ui, |ui| {
                    if earlier > 0 {
                        ui.vertical_centered(|ui| {
                            let label = if earlier == 1 { tr("Show 1 earlier message").to_string() } else { trf!("Show {} earlier messages", earlier.min(CHAT_PAGE)) };
                            if ui.add(egui::Button::new(RichText::new(label).size(13.0).color(t.text2)).corner_radius(14)).clicked() {
                                self.chat.window = Some((cid, limit + CHAT_PAGE));
                            }
                        });
                        ui.add_space(6.0);
                    }
                    if let Some(files) = &gallery {
                        self.files_gallery(ui, cid, files, &mut acts);
                    } else if links_none {
                        ui.add_space(40.0);
                        ui.vertical_centered(|ui| {
                            ui.label(RichText::new(tr("No links in this conversation yet")).color(t.text3));
                        });
                    }
                    if no_messages && gallery.is_none() {
                        // empty state, as in the original
                        ui.add_space(50.0);
                        let w = ui.available_width();
                        let cw = 400.0f32.min(w - 40.0);
                        let pad = ((w - cw) / 2.0).max(0.0);
                        let name = if channel.kind == ChannelKind::Channel { format!("#{}", channel.name) } else { self.channel_label(&channel) };
                        ui.horizontal(|ui| {
                            ui.add_space(pad);
                            ui.vertical(|ui| {
                                ui.set_width(cw);
                                // a direct message is with someone, not in a place
                                let head = if channel.kind == ChannelKind::Channel { trf!("Chat in {}", name) } else { trf!("Chat with {}", name) };
                                ui.label(RichText::new(head).size(16.0).color(t.text));
                                ui.label(RichText::new(tr("Collaborate seamlessly across tasks and conversations. Start chatting with your team or connect tasks to stay on top of your work.")).color(t.text2));
                                ui.add_space(10.0);
                                // alone in the workspace there is nobody to add: invite instead
                                // centred like Import from Slack under it
                                let wide_button = |ui: &mut Ui, text: &str| {
                                    ui.vertical_centered(|ui| ui.add(egui::Button::new(text).min_size(vec2(cw, CONTROL_H)))).inner.clicked()
                                };
                                if self.data.solo() {
                                    if self.may_manage() && wide_button(ui, tr("+  Invite people")) {
                                        self.modal = Some(Modal::Invite { emails: String::new(), role: "Member".into() });
                                    }
                                } else if wide_button(ui, tr("+  Add People")) {
                                    self.modal = Some(Modal::ChannelSettings(cid));
                                }
                                // it brings people in: the owner's and admins' on a server
                                if self.may_manage() && icon_button_ex(ui, &t, Icon::Download, tr("Import from Slack"), "Import from Slack", true, cw, t.text, t.text2).clicked() {
                                    self.start_slack_import();
                                }
                                ui.add_space(8.0);
                                ui.separator();
                                for (bg, icon, title, sub) in [([0xb6, 0x60, 0xe0], Icon::List, "Track Tasks", "Manage tasks, bugs, people, and more"), ([0x10, 0x90, 0xe0], Icon::Docs, "Add Doc", "Take notes or create detailed documents"), ([0x00, 0x88, 0x44], Icon::Phone, "Start SyncUp", "Jump on a voice call or video call")] {
                                    let (r, resp) = ui.allocate_exact_size(vec2(cw, 54.0), Sense::click());
                                    name_it(&resp, title);
                                    ui.painter().rect_filled(r, 8.0, rgb(bg).gamma_multiply(if resp.hovered() { 0.14 } else { 0.07 }));
                                    let ib = Rect::from_center_size(r.left_center() + vec2(26.0, 0.0), vec2(34.0, 34.0));
                                    ui.painter().rect_filled(ib, 8.0, t.card);
                                    line_icon(ui.painter(), icon, ib.center(), rgb(bg));
                                    // shortened to the card (longer in Korean, they ran past it)
                                    let room = cw - 54.0 - 10.0;
                                    let tf = FontId::proportional(14.5);
                                    let sf = FontId::proportional(12.5);
                                    let title_s = fit_text(ui.painter(), tr(title), &tf, room);
                                    let sub_s = fit_text(ui.painter(), tr(sub), &sf, room);
                                    ui.painter().text(r.left_center() + vec2(54.0, -9.0), Align2::LEFT_CENTER, title_s, tf, t.text);
                                    ui.painter().text(r.left_center() + vec2(54.0, 10.0), Align2::LEFT_CENTER, sub_s, sf, t.text2);
                                    if resp.clicked() {
                                        match title {
                                            "Track Tasks" => self.actions.push(Action::Go(Location::Everything)),
                                            "Add Doc" => self.new_doc(None),
                                            _ => self.open_call_dialog(),
                                        }
                                    }
                                    ui.add_space(6.0);
                                }
                            });
                        });
                    }
                    let mut last_day: Option<NaiveDate> = None;
                    let mut prev: Option<(u64, i64)> = None;
                    for &((c, i), mid, mts, author, plain) in &shown {
                        let d = local_date(mts);
                        if last_day != Some(d) {
                            last_day = Some(d);
                            ui.add_space(6.0);
                            let w = ui.available_width();
                            let (r, _) = ui.allocate_exact_size(vec2(w, 22.0), Sense::hover());
                            ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0_f32, t.border));
                            let label = match (d - today()).num_days() {
                                0 => tr("Today").to_string(),
                                -1 => tr("Yesterday").to_string(),
                                _ => d.text("%A, %B %-d"),
                            };
                            let g = ui.painter().layout_no_wrap(label, FontId::proportional(11.5), t.text2);
                            let pill = Rect::from_center_size(r.center(), g.size() + vec2(20.0, 8.0));
                            ui.painter().rect_filled(pill, 11.0, t.bg);
                            ui.painter().rect_stroke(pill, 11.0, Stroke::new(1.0_f32, t.border), egui::StrokeKind::Inside);
                            ui.painter().galley(pill.center() - g.size() / 2.0, g, t.text2);
                            prev = None;
                        }
                        if line_at == Some(mid) {
                            read_line(ui, &t);
                            prev = None;
                        }
                        let compact = prev.map_or(false, |(a, ts)| a == author && mts - ts < 300) && plain;
                        prev = Some((author, mts));
                        // a row out of sight whose height is known keeps its
                        // place without being drawn (or copied), even when
                        // it changed meanwhile (an edit, a reaction, a
                        // picture that came in, a new width): it is
                        // measured again once it comes into sight
                        let h_id = egui::Id::new(("msg_h", cid, mid));
                        let busy = self.message_busy(cid, mid);
                        // still read out (and found) by its text (worked out
                        // only for the accessibility tree: there can be
                        // thousands of these rows)
                        if !busy
                            && rows.skip(ui, h_id, || {
                                self.data.channels.get(c).and_then(|ch| ch.messages.get(i)).map(|m| self.shown_text(&m.text).r.text.clone()).unwrap_or_default()
                            })
                        {
                            continue;
                        }
                        // (checked: a row drawn before may have changed the list)
                        let Some(m) = self.data.channels.get(c).and_then(|ch| ch.messages.get(i)).filter(|m| m.id == mid).cloned() else {
                            continue;
                        };
                        let top = ui.cursor().top();
                        let light = ui.painter().add(egui::Shape::Noop);
                        self.message_row_c(ui, cid, &m, true, compact, &mut acts);
                        self.went_to(ui, cid, m.id, top, light);
                        // found by "has:" or "from:" alone (no words to light
                        // up): the message the find box is at is lit instead
                        if self.chat.find_lit.as_ref().is_some_and(|l| l.q.is_empty() && l.at.is_some_and(|a| a.0 == m.id)) {
                            let row = Rect::from_x_y_ranges(ui.max_rect().x_range(), top..=ui.cursor().top());
                            ui.painter().set(light, egui::Shape::rect_filled(row.expand2(vec2(6.0, 2.0)), 6.0, FOUND_AT_BG.gamma_multiply(0.3)));
                        } else if self.chat.thread_open == Some(m.id) && !self.chat.flash.is_some_and(|(c, f, _)| c == cid && f == m.id) {
                            // the message whose thread is open stays faintly lit
                            let row = Rect::from_x_y_ranges(ui.max_rect().x_range(), top..=ui.cursor().top());
                            ui.painter().set(light, egui::Shape::rect_filled(row.expand2(vec2(6.0, 2.0)), 6.0, THREAD_OPEN_BG));
                        }
                        rows.measured(ui, h_id, top);
                    }
                    // just sent: down to it, even from higher up the list
                    if std::mem::take(&mut self.chat.channel.to_bottom) {
                        ui.scroll_to_cursor(Some(Align::BOTTOM));
                    }
                });
            });
            rows.keep_in_place(ui.ctx(), &list);
            crate::widgets::redo_when_stuck_list_changes(ui.ctx(), &list);
            self.chat.find_lit = None;
            // scrolled up while messages came in: a quiet note over the
            // composer that takes the list down to them
            let at_bottom = list.state.offset.y + list.inner_rect.height() >= list.content_size.y - 24.0;
            self.chat.at_bottom = at_bottom;
            if at_bottom || self.chat.bottom_seen.is_none_or(|(c, _)| c != cid) {
                self.chat.bottom_seen = Some((cid, newest));
            } else {
                let since = self.chat.bottom_seen.map_or(newest, |(_, ts)| ts);
                let me = self.data.me;
                let below = at
                    .iter()
                    .map(|&(c, m)| &self.data.channels[c].messages[m])
                    .filter(|m| !self.data.wrote(m) && m.imported.is_none() && m.ts > since)
                    .count();
                if below > 0 && new_below(ui, &t, list.inner_rect, below) {
                    self.chat.channel.to_bottom = true;
                }
            }
            // with a thread beside it, the cursor goes to the thread's box
            if thread_rect.is_none() {
                self.focus_on_open(ui.ctx(), "chat", cid, egui::Id::new(super::files::CHAT_BOX));
            }
            let composer_top = ui.cursor().top();
            let composer = egui::Frame::new().inner_margin(egui::Margin { left: 20, right: 12, top: 4, bottom: 2 }).show(ui, |ui| {
                let target = match channel.kind {
                    ChannelKind::Channel => channel.name.clone(),
                    ChannelKind::Direct => self.channel_label(&channel),
                };
                if let Some((text, title, files)) = self.channel_composer(ui, &target) {
                    match title {
                        Some(tt) => acts.push(ChatAction::SendPost { ch: cid, title: tt, text, files }),
                        None => acts.push(ChatAction::Send { ch: cid, text, parent: None, files }),
                    }
                }
                self.typing_row(ui, &channel, None);
            });
            // the huddle bar goes over the box, clear of its tabs
            let r = composer.response.rect;
            self.huddle.dock = Some((
                ui.ctx().cumulative_pass_nr(),
                Rect::from_x_y_ranges(r.left() + 12.0..=r.right() - 4.0, composer_top..=composer_top),
            ));
            composer_took(ui, ("chat_composer_h", cid), composer_top);
            self.note_message_box(ui, composer_top);
        });
        // only the part they will go to lights up: the thread beside the
        // conversation is a box of its own (a task open over the chat takes
        // them itself)
        if dragging && self.open_task.is_none() {
            // the window gets no mouse moves while files are dragged over it
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(50));
            let at = super::files::drag_pointer(ui.ctx());
            match thread_rect.filter(|r| at.is_some_and(|p| r.contains(p))) {
                Some(r) => drop_hint(ui.ctx(), &t, r, tr("Drop files to reply")),
                None => drop_hint(ui.ctx(), &t, conv.response.rect, tr("Drop files to send")),
            }
        }

        // mark as read (unless the person just marked it unread and is still
        // here, or the window is behind another app: what comes in meanwhile
        // isn't seen yet and counts on the Dock until they come back)
        if self.chat.keep_unread == Some(cid) || self.notify_rt.away {
            self.apply_chat(acts);
            return;
        }
        if self
            .data
            .channels
            .iter()
            .find(|c| c.id == cid)
            .is_some_and(|c| self.read_mark_due(c))
        {
            self.mark_read(cid);
            if self.persist {
                self.dirty = true;
            }
        }
        self.apply_chat(acts);
    }

    /// Leaving a conversation closes its thread panel; a thread in its own
    /// window stays open.
    /// After drawing message `id` (from `top` down to the cursor): the one
    /// to go to comes into the middle of the list at once and is lit up
    /// (in the `light` shape under it), the light fading out over a moment.
    fn went_to(&mut self, ui: &mut Ui, cid: u64, id: u64, top: f32, light: egui::layers::ShapeIdx) {
        let lit = self.chat.flash.is_some_and(|(c, f, _)| c == cid && f == id);
        if self.chat.jump_to != Some(id) && !lit {
            return;
        }
        let row = Rect::from_x_y_ranges(ui.max_rect().x_range(), top..=ui.cursor().top());
        let now = ui.input(|i| i.time);
        if self.chat.jump_to == Some(id) {
            self.chat.jump_to = None;
            // gone to by the find box: the words found in it are lit instead
            let found = self
                .chat
                .find_lit
                .as_ref()
                .is_some_and(|l| l.cid == cid && l.at.is_some_and(|a| a.0 == id));
            if !found {
                self.chat.flash = Some((cid, id, now));
            }
            ui.scroll_to_rect_animation(
                row,
                Some(Align::Center),
                egui::style::ScrollAnimation::none(),
            );
        }
        let Some((_, _, at)) = self.chat.flash.filter(|(c, f, _)| *c == cid && *f == id) else {
            return;
        };
        let left = 1.0 - ((now - at) / FLASH_SECS) as f32;
        if left <= 0.0 {
            self.chat.flash = None;
            return;
        }
        ui.painter().set(
            light,
            egui::Shape::rect_filled(
                row.expand2(vec2(6.0, 2.0)),
                6.0,
                WARN_ORANGE.gamma_multiply(0.25 * left),
            ),
        );
        ui.ctx().request_repaint();
    }

    pub(super) fn leave_thread(&mut self) {
        if self.chat.thread_window.is_none() {
            self.chat.thread_open = None;
        }
    }

    /// Escape closes the thread, unless something else takes the key first:
    /// a menu, a dialog, a picture being viewed, a message being changed, or
    /// a text field other than the message boxes (the thread's draft stays).
    /// `in_window`: the key went to the thread's own window, where only the
    /// thread's fields are.
    fn escape_closes_thread(&self, ctx: &egui::Context, in_window: bool) -> bool {
        let boxes = [
            egui::Id::new(super::files::CHAT_BOX),
            egui::Id::new(super::files::THREAD_BOX),
        ];
        let typing_elsewhere =
            !in_window && self.typing_was_on && !self.focus_was.is_some_and(|f| boxes.contains(&f));
        ctx.input(|i| i.key_pressed(egui::Key::Escape))
            && !self.menu_was_open
            && !typing_elsewhere
            && self.chat.edit.is_none()
            && self.modal.is_none()
            && self.viewer.is_none()
            && self.file_view.is_none()
            && self.open_task.is_none()
            && self.palette.is_none()
            && self.quick_add.is_none()
            && self.rename.is_none()
            && !self.new_message_open
    }

    /// Opens a thread of conversation `ch` (None: leaves the open one, as
    /// [`Self::leave_thread`]). With the thread window open it shows there.
    pub(super) fn show_thread(&mut self, ch: u64, thread: Option<u64>) {
        match thread {
            Some(tid) => {
                self.chat.thread_open = Some(tid);
                if self.chat.thread_window.is_some() {
                    self.chat.thread_window = Some(ch);
                }
            }
            None => self.leave_thread(),
        }
    }

    /// The thread's message in conversation `cid` or a copy of it: (the
    /// copy it is in, where the message is).
    fn thread_parent(&self, cid: u64, tid: u64) -> Option<(u64, ThreadAt)> {
        let c = self.data.channels.iter().find(|c| c.id == cid)?;
        self.conversation(c).iter().find_map(|d| {
            let m = d.messages.iter().position(|m| m.id == tid)?;
            let c = self.data.channels.iter().position(|x| x.id == d.id)?;
            Some((d.id, ThreadAt { c, m, id: tid }))
        })
    }

    /// A copy of the thread's message at `at` without its replies (they
    /// aren't copied only to be dropped).
    fn copy_without_replies(&mut self, at: ThreadAt) -> Option<Message> {
        let m = self
            .data
            .channels
            .get_mut(at.c)?
            .messages
            .get_mut(at.m)
            .filter(|m| m.id == at.id)?;
        let replies = std::mem::take(&mut m.replies);
        let copy = m.clone();
        m.replies = replies;
        Some(copy)
    }

    /// Message `mid` of conversation `cid` is being gone to, lit, deleted
    /// or changed: its row is drawn even out of sight.
    fn message_busy(&self, cid: u64, mid: u64) -> bool {
        self.chat.jump_to == Some(mid)
            || self
                .chat
                .flash
                .is_some_and(|(c, f, _)| c == cid && f == mid)
            || self.chat.delete == Some(mid)
            || matches!(&self.chat.edit, Some((c, id, _)) if *c == cid && *id == mid)
    }

    /// The thread's message at `at`, if it is still there.
    fn thread_message(&self, at: ThreadAt) -> Option<&Message> {
        self.data
            .channels
            .get(at.c)?
            .messages
            .get(at.m)
            .filter(|m| m.id == at.id)
    }

    /// The thread: its header, the message and replies, the reply box. In
    /// the panel beside the conversation (`in_window` false) or its own window.
    #[allow(clippy::too_many_arguments)]
    fn thread_body(
        &mut self,
        ui: &mut Ui,
        cid: u64,
        channel: &Channel,
        tid: u64,
        at: ThreadAt,
        in_window: bool,
        acts: &mut Vec<ChatAction>,
    ) {
        let t = self.t();
        // the message itself copied without its replies (they're copied
        // one at a time, only those in sight)
        let Some(parent) = self.copy_without_replies(at) else {
            return;
        };
        let replies = self.thread_message(at).map_or(0, |m| m.replies.len());
        let row = ui.horizontal(|ui| {
            let title = ui.label(RichText::new(tr("Thread")).size(15.0).strong());
            let place = ui.label(RichText::new(self.channel_label(channel)).color(t.text3));
            let buttons = ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let close = icon_button(ui, &t, Icon::Close, "", "Close thread", false);
                if close.clicked() {
                    acts.push(ChatAction::CloseThread);
                }
                if in_window {
                    let back = icon_button(ui, &t, Icon::Sidebar, "", "Back to the sidebar", false)
                        .on_hover_text(tr("Back to the sidebar"));
                    if back.clicked() {
                        acts.push(ChatAction::DockThread);
                    }
                } else {
                    let out = icon_button(ui, &t, Icon::PopOut, "", "Open in new window", false)
                        .on_hover_text(tr("Open in new window"));
                    if out.clicked() {
                        // the window opens where the panel is, as big
                        let at = ui
                            .ctx()
                            .input(|i| i.viewport().inner_rect)
                            .map(|w| ui.clip_rect().translate(w.min.to_vec2()));
                        acts.push(ChatAction::ThreadWindow { ch: cid, at });
                    }
                }
                if self.ai_offered() && replies > 0 {
                    let b = icon_button_ex(
                        ui,
                        &t,
                        Icon::Sparkle,
                        "",
                        "Summarize thread",
                        false,
                        0.0,
                        t.text2,
                        super::ai::AI_VIOLET,
                    )
                    .on_hover_text(tr("Sum up this thread with AI"));
                    if b.clicked() {
                        self.ai_summarize_thread(tid);
                    }
                }
            });
            title.rect.union(place.rect).left()..=buttons.response.rect.left()
        });
        if !in_window {
            // the header pulls the thread out into its own window
            let xs = row.inner;
            let grip =
                Rect::from_x_y_ranges(*xs.start()..=(*xs.end() - 4.0), row.response.rect.y_range());
            let id = ui.id().with("thread_grip");
            let drag = ui.interact(grip, id, Sense::drag());
            name_it(&drag, "Drag the thread out to a new window");
            if drag.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
            }
            if drag.drag_started() {
                if let Some(p) = drag.interact_pointer_pos() {
                    ui.data_mut(|d| d.insert_temp(id, p));
                }
            }
            let from: Option<egui::Pos2> = ui.data(|d| d.get_temp(id));
            let at = ui.ctx().input(|i| i.pointer.latest_pos());
            if drag.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                // what goes where the pointer is: the panel, faint
                if let (Some(p), Some(f)) = (at, from) {
                    let panel = ui.clip_rect();
                    let ghost_r = panel.translate(p - f);
                    let painter = ui
                        .ctx()
                        .layer_painter(egui::LayerId::new(egui::Order::Tooltip, id.with("ghost")));
                    painter.rect(
                        ghost_r,
                        8.0,
                        t.column_bg.gamma_multiply(0.75),
                        Stroke::new(1.0_f32, t.border),
                        egui::StrokeKind::Inside,
                    );
                }
            }
            if drag.drag_stopped() {
                ui.data_mut(|d| d.remove::<egui::Pos2>(id));
                // dragged far enough (not a slip of the hand): the window
                // opens where the panel was dropped
                if let (Some(p), Some(f)) = (at.or(drag.interact_pointer_pos()), from) {
                    if (p - f).length() > 40.0 {
                        let rect = ui
                            .ctx()
                            .input(|i| i.viewport().inner_rect)
                            .map(|w| ui.clip_rect().translate(w.min.to_vec2() + (p - f)));
                        acts.push(ChatAction::ThreadWindow { ch: cid, at: rect });
                    }
                }
            }
        }
        ui.separator();
        // the box, the typing line under it and "Also send to",
        // all inside the window; one row of tiles when pictures
        // wait in the box
        let composer_h = (140.0_f32
            + if self.chat.thread.files.is_empty() {
                0.0
            } else {
                76.0
            })
        .max(composer_seen(ui, ("thread_composer_h", tid)));
        let mut rows = crate::widgets::LazyRows::new(ui.ctx());
        let list = egui::ScrollArea::vertical()
            .id_salt("thread_scroll")
            .max_height(ui.available_height() - composer_h)
            .auto_shrink([false, false])
            .stick_to_bottom(true)
            .show(ui, |ui| {
                self.message_row(ui, cid, &parent, false, acts);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(if replies == 1 {
                            tr("1 reply").to_string()
                        } else {
                            trf!("{} replies", replies)
                        })
                        .small()
                        .color(t.text3),
                    );
                    let r = ui.available_rect_before_wrap();
                    ui.painter()
                        .hline(r.x_range(), r.center().y, Stroke::new(1.0_f32, t.border));
                });
                // replies out of sight only hold their place (as the
                // conversation's messages, see LazyRows)
                for i in 0..replies {
                    let Some((rid, busy)) = self
                        .thread_message(at)
                        .and_then(|m| m.replies.get(i))
                        .map(|r| (r.id, self.message_busy(cid, r.id)))
                    else {
                        break;
                    };
                    let h_id = egui::Id::new(("reply_h", tid, rid));
                    if !busy
                        && rows.skip(ui, h_id, || {
                            self.thread_message(at)
                                .and_then(|m| m.replies.get(i))
                                .map(|r| self.shown_text(&r.text).r.text.clone())
                                .unwrap_or_default()
                        })
                    {
                        continue;
                    }
                    // (looked up again: a row drawn before may have changed them)
                    let Some(r) = self
                        .thread_message(at)
                        .and_then(|m| m.replies.get(i))
                        .filter(|r| r.id == rid)
                        .cloned()
                    else {
                        break;
                    };
                    let top = ui.cursor().top();
                    self.message_row(ui, cid, &r, false, acts);
                    rows.measured(ui, h_id, top);
                }
                if std::mem::take(&mut self.chat.thread.to_bottom) {
                    ui.scroll_to_cursor(Some(Align::BOTTOM));
                }
            });
        rows.keep_in_place(ui.ctx(), &list);
        crate::widgets::redo_when_stuck_list_changes(ui.ctx(), &list);
        let composer_top = ui.cursor().top();
        if let Some((text, files)) = self.composer(ui, tr("Reply..."), true) {
            acts.push(ChatAction::Send {
                ch: cid,
                text,
                parent: Some(tid),
                files,
            });
        } else if self.chat.thread_typed {
            // the others in the thread see that I'm typing
            self.typing_now(cid, Some(tid));
        }
        // who else is answering in this thread
        self.typing_row(ui, channel, Some(tid));
        // the reply also goes in the conversation, marked as one
        let place = match channel.kind {
            ChannelKind::Channel => format!("#{}", channel.name),
            ChannelKind::Direct => self.channel_label(channel),
        };
        let also = check(
            ui,
            &mut self.chat.also_channel,
            trf!("Also send to {}", place),
        );
        name_it(&also, "Also send to the channel");
        composer_took(ui, ("thread_composer_h", tid), composer_top);
        self.note_message_box(ui, composer_top);
    }

    /// The thread moved out to its own window: a separate window of the
    /// system, moved and sized on its own (inside the app's window where
    /// there is only one, as in the click tests).
    pub(super) fn thread_window(&mut self, ctx: &egui::Context) {
        let (Some(cid), Some(tid)) = (self.chat.thread_window, self.chat.thread_open) else {
            self.chat.thread_window = None;
            self.chat.thread_window_focused = false;
            return;
        };
        // its message deleted, the conversation gone or out of reach
        let seen = self
            .data
            .channels
            .iter()
            .find(|c| c.id == cid)
            .is_some_and(|c| self.can_see(c));
        let found = self.thread_parent(cid, tid).filter(|_| seen);
        let Some((pc, parent)) = found else {
            self.chat.thread_window = None;
            self.chat.thread_open = None;
            self.chat.thread_window_focused = false;
            return;
        };
        let messages = self
            .data
            .channels
            .iter_mut()
            .find(|c| c.id == cid)
            .map(|c| std::mem::take(&mut c.messages))
            .unwrap_or_default();
        let ci = self.data.channels.iter().position(|c| c.id == cid);
        let channel = ci
            .map(|i| self.data.channels[i].clone())
            .unwrap_or_default();
        if let Some(i) = ci {
            self.data.channels[i].messages = messages;
        }
        // just moved out of the panel: from the next frame on
        if self.chat.thread_panel_pass == ctx.cumulative_pass_nr() {
            ctx.request_repaint();
            return;
        }
        let t = self.t();
        let title = format!("{} \u{00B7} {}", tr("Thread"), self.channel_label(&channel));
        let mut builder = egui::ViewportBuilder::default()
            .with_title(title)
            .with_min_inner_size([320.0, 360.0]);
        builder = match self.chat.thread_window_at {
            Some(r) => builder.with_position(r.min).with_inner_size(r.size()),
            None => builder.with_inner_size([THREAD_W + 40.0, 640.0]),
        };
        let mut acts: Vec<ChatAction> = vec![];
        let mut closed = false;
        let mut focused = false;
        let frame = egui::Frame::new()
            .fill(t.column_bg)
            .inner_margin(egui::Margin::symmetric(14, 10));
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("thread_window"),
            builder,
            |ctx, class| {
                if class == egui::ViewportClass::Embedded {
                    let frame = frame
                        .stroke(Stroke::new(1.0_f32, t.border))
                        .corner_radius(10);
                    // inside a window too small for it: as high and wide
                    // as fits (its reply box and "Also send to" at the
                    // bottom ran out of a short one)
                    let room = ctx.screen_rect().shrink(8.0).size() - frame.total_margin().sum();
                    let win = egui::Window::new("thread_window")
                        .title_bar(false)
                        .collapsible(false)
                        .default_size([THREAD_W + 40.0, 600.0])
                        // over the right of the app's window, where the panel was
                        .default_pos(ctx.screen_rect().right_top() + vec2(-THREAD_W - 80.0, 60.0))
                        .frame(frame);
                    crate::widgets::window_inside(win, ctx, &frame).show(ctx, |ui| {
                        ui.set_min_height(560.0f32.min(room.y));
                        self.thread_body(ui, cid, &channel, tid, parent, true, &mut acts);
                    });
                    closed = self.escape_closes_thread(ctx, false);
                    return;
                }
                super::ime::fix_window_input(&mut self.chat.thread_ime, ctx);
                let win = egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
                    self.thread_body(ui, cid, &channel, tid, parent, true, &mut acts);
                });
                if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
                    drop_hint(ctx, &t, win.response.rect, tr("Drop files to reply"));
                }
                // pictures and videos dragged in from Finder go in its reply box
                let (dropped, close, front) = ctx.input(|i| {
                    (
                        i.raw
                            .dropped_files
                            .iter()
                            .filter_map(|f| f.path.clone())
                            .collect::<Vec<_>>(),
                        i.viewport().close_requested(),
                        i.viewport().focused.unwrap_or(false),
                    )
                });
                for f in dropped {
                    self.add_media(true, Some(f), None);
                }
                closed = close || (front && self.escape_closes_thread(ctx, true));
                focused = front;
            },
        );
        self.chat.thread_window_focused = focused;
        if focused || !self.notify_rt.away {
            self.mark_thread_read(pc, parent);
        }
        if closed {
            acts.push(ChatAction::CloseThread);
        }
        self.apply_chat(acts);
    }

    /// Channel message box with Message / Post / Ask tabs. Returns (text, post
    /// title, attachments).
    fn channel_composer(
        &mut self,
        ui: &mut Ui,
        target: &str,
    ) -> Option<(String, Option<String>, Vec<Attachment>)> {
        let t = self.t();
        let mut out = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            // Ask opens the AI page instead of a mode of its own
            for (mode, icon, label) in [
                (Some(ComposerMode::Message), Icon::Chat, "Message"),
                (Some(ComposerMode::Post), Icon::Megaphone, "Post"),
                (None, Icon::Sparkle, "Ask"),
            ] {
                let sel = mode == Some(self.composer_mode);
                // the chosen tab is outlined, the others plain
                let b = icon_button_ex(
                    ui,
                    &t,
                    icon,
                    tr(label),
                    label,
                    sel,
                    0.0,
                    if sel { t.text } else { t.text2 },
                    t.text2,
                );
                if b.clicked() {
                    match mode {
                        Some(m) => self.composer_mode = m,
                        None => self.section = Section::Ai,
                    }
                }
            }
        });
        let text_id = egui::Id::new(super::files::CHAT_BOX);
        let bg_id = egui::Id::new("chat_composer_bg");
        let frame_resp = egui::Frame::new()
            .stroke(Stroke::new(1.0_f32, t.border))
            .corner_radius(10)
            .inner_margin(egui::Margin::symmetric(12, 8))
            .fill(t.card)
            .show(ui, |ui| {
                // a click anywhere on the box (not on its buttons) puts the cursor in the message
                let last: Option<Rect> = ui.ctx().data(|d| d.get_temp(bg_id));
                if let Some(r) = last {
                    let bg = ui.interact(r, bg_id, Sense::click());
                    if bg.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
                    }
                    if bg.clicked() {
                        ui.memory_mut(|m| m.request_focus(text_id));
                    }
                }
                self.recording_bar(ui, false);
                self.pending_strip(ui, false);
                if self.composer_mode == ComposerMode::Post {
                    // the megaphone in the box says this goes out as a post, not a message
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let (r, icon) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                        line_icon(ui.painter(), Icon::Megaphone, r.center(), t.primary);
                        name_it(&icon, "Post mode");
                        let title = ui.add(
                            egui::TextEdit::singleline(&mut self.chat.post_title)
                                .hint_text(tr("Title"))
                                .font(FontId::proportional(15.0))
                                .frame(false)
                                .desired_width(f32::INFINITY),
                        );
                        name_field(&title, "Announcement title");
                    });
                }
                let hint = if self.composer_mode == ComposerMode::Post {
                    tr("Share an announcement...").to_string()
                } else {
                    trf!(
                        "Write to {}, press 'space' for AI, '/' for commands",
                        target
                    )
                };
                // Up, Down and Enter go to an open @ list before the box
                let mention_popup = egui::Id::new("chat_mention_popup");
                let keys = list_keys(ui, mention_popup, text_id);
                let enter = take_enter(ui, text_id);
                format_keys(ui, text_id, &mut self.chat.channel.text);
                let names = self.kept_mention_names();
                let mut lay = |ui: &Ui, s: &str, w: f32| mention_layout(ui, s, w, &names, &t);
                let r = capped(ui, text_id, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut self.chat.channel.text)
                            .id(text_id)
                            .hint_text(hint)
                            .frame(false)
                            .desired_rows(1)
                            .desired_width(f32::INFINITY)
                            .layouter(&mut lay),
                    )
                });
                r.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, "Message composer")
                });
                // the others in the conversation see that I'm typing
                if r.changed() && !self.chat.channel.text.trim().is_empty() {
                    if let Some(cid) = self.chat.open {
                        self.typing_now(cid, None);
                    }
                }
                // "/" at the start lists the commands (integrations.rs)
                if let Some(pick) = slash_list(ui, &t, &self.slash_choices(&self.chat.channel.text))
                {
                    self.chat.channel.text = format!("/{} ", pick);
                    move_cursor_to_end(ui.ctx(), text_id, &self.chat.channel.text);
                }
                // "[[" lists the docs; the one picked goes in as its link
                let docs =
                    super::nav::doc_word(&self.chat.channel.text).map(|q| self.doc_choices(q, 8));
                if let Some(id) = doc_list(ui, &t, docs.as_deref()) {
                    put_doc_link(&mut self.chat.channel.text, id);
                    move_cursor_to_end(ui.ctx(), text_id, &self.chat.channel.text);
                }
                // typing "@" at the start of a word offers the people to
                // mention, also in front of words already written
                let typed_at = mention_at_cursor(ui.ctx(), text_id, &self.chat.channel.text)
                    .map(|m| m.1.to_string());
                if r.changed() {
                    mention_list_follows(ui, mention_popup, typed_at.as_deref());
                }
                // Up in an empty box changes my last message here
                if r.has_focus()
                    && self.chat.channel.text.is_empty()
                    && self.composer_mode == ComposerMode::Message
                    && ui.input(|i| i.key_pressed(egui::Key::ArrowUp))
                {
                    let me = self.data.me;
                    let last = self
                        .chat
                        .open
                        .and_then(|cid| self.data.channels.iter().find(|c| c.id == cid))
                        .and_then(|c| {
                            c.messages
                                .iter()
                                .rev()
                                .find(|m| {
                                    m.author == me
                                        && m.call.is_none()
                                        && m.post_title.is_none()
                                        && m.poll.is_none()
                                        && m.bot.is_none()
                                        && !m.workboard_bot
                                })
                                .map(|m| (c.id, m.id, m.text.clone()))
                        });
                    if last.is_some() {
                        self.chat.edit = last;
                    }
                }
                // a time picked from the clock (None: Custom time...)
                let mut schedule: Option<Option<i64>> = None;
                let mut insert: Option<String> = None;
                ui.horizontal(|ui| {
                    let gap = ui.spacing().item_spacing.x;
                    // room for all nine squares (ten with the microphone) and, at the right, Send with
                    // its arrow. A narrower box leaves out B, I, S and </>:
                    // their shortcuts and typed marks still work.
                    let side = crate::widgets::CONTROL_H;
                    let tools = if crate::os::records_audio() {
                        10.0
                    } else {
                        9.0
                    };
                    let room = tools * side
                        + (tools - 1.0) * TOOL_GAP
                        + 2.0 * gap
                        + SEND_D
                        + 1.0
                        + ARROW_W;
                    let formats = ui.available_width() >= room;
                    ui.spacing_mut().item_spacing.x = TOOL_GAP;
                    let tool = |ui: &mut Ui, g: &str, tip: &str| {
                        let plus = g == "+";
                        let text = if plus {
                            crate::app::icons::sign_text(false)
                        } else {
                            RichText::new(g).color(t.text2)
                        };
                        let b = glyph_button(ui, text, tip);
                        if plus {
                            crate::app::icons::paint_sign(ui, &b, false, Some(t.text2));
                        }
                        b.on_hover_text(tr(tip))
                    };
                    if tool(ui, "+", "Add files").clicked() {
                        self.pick_media(false);
                    }
                    // a photo from the camera, into this box (photo.rs)
                    if icon_button(ui, &t, Icon::Camera, "", "Take a photo", false)
                        .on_hover_text(tr("Take a photo"))
                        .clicked()
                    {
                        self.open_camera(false);
                    }
                    // a voice message, into this box (voice.rs)
                    if crate::os::records_audio()
                        && super::voice::voice_tool(ui, &t, self.recording_in(false)).clicked()
                    {
                        self.voice_pressed(false);
                    }
                    let at = tool(ui, "@", "Mention someone");
                    let me = self.data.me;
                    let people: Vec<Member> = self
                        .data
                        .members
                        .iter()
                        .filter(|m| !m.invited && m.id != me)
                        .cloned()
                        .collect();
                    let nobody = people.is_empty();
                    let people = mention_matches(people, typed_at.as_deref().unwrap_or(""));
                    let teams = self.team_names();
                    let mut picked = None;
                    popup(ui, &at, mention_popup, 210.0, |ui| {
                        if people.is_empty() {
                            let why = if nobody {
                                tr("No one else here yet")
                            } else {
                                tr("No one by that name")
                            };
                            ui.label(RichText::new(why).color(t.text3));
                        }
                        for (i, m) in people.iter().enumerate() {
                            if menu_row(ui, &t, m.shown(), keys.lit(i), |p, c| {
                                paint_avatar(p, c, 8.0, m, t.card)
                            })
                            .clicked()
                                || keys.picked(i)
                            {
                                insert = Some(format!("@{} ", m.shown()));
                                picked = Some(m.id);
                                close_popup(ui);
                            }
                        }
                        if let Some(g) = group_mention_rows(ui, &t, &teams, &keys, people.len()) {
                            insert = Some(g);
                            close_popup(ui);
                        }
                        keys.count(ui, people.len() + group_mention_count(&teams));
                    });
                    if let Some(id) = picked {
                        self.chat.channel.picked.push(id);
                    }
                    let itool = |ui: &mut Ui, kind: Icon, tip: &str| {
                        icon_button(ui, &t, kind, "", tip, false).on_hover_text(tr(tip))
                    };
                    let em = itool(ui, Icon::Smile, "Emoji");
                    popup(ui, &em, egui::Id::new("chat_emoji_popup"), 248.0, |ui| {
                        if let Some(e) = emoji_grid(ui) {
                            insert = Some(e.to_string());
                            close_popup(ui);
                        }
                    });
                    if formats {
                        format_buttons(ui, &t, text_id, &mut self.chat.channel.text, "");
                    }
                    if itool(ui, Icon::Task, "Create task").clicked() {
                        self.open_quick_add(None);
                    }
                    ui.spacing_mut().item_spacing.x = gap;
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        // Post in words; a message sends with the paper plane drawn on it
                        let label = if self.composer_mode == ComposerMode::Post {
                            tr("Post")
                        } else {
                            ""
                        };
                        // pictures still going up, or still being copied,
                        // don't hold the message: they follow it
                        let (files_ok, files) = self.pending_ready(false);
                        let ready = files_ok
                            && (!self.chat.channel.text.trim().is_empty()
                                || !self.chat.channel.files.is_empty()
                                || (self.composer_mode == ComposerMode::Post
                                    && !self.chat.post_title.trim().is_empty()));
                        let fill = |on: bool| if on { t.primary } else { t.hover };
                        let ink = |on: bool| if on { t.on_primary } else { t.text3 };
                        // a message: Send and, joined to its right, the small
                        // arrow that sends it later (schedule.rs), plain text only
                        let split = self.composer_mode == ComposerMode::Message;
                        if split {
                            ui.spacing_mut().item_spacing.x = 1.0;
                            let later = !self.chat.channel.text.trim().is_empty();
                            let round = egui::CornerRadius {
                                ne: 15,
                                se: 15,
                                ..Default::default()
                            };
                            let arrow = send_part(
                                ui,
                                RichText::new(""),
                                fill(later),
                                round,
                                vec2(ARROW_W, SEND_D),
                                later,
                            )
                            .on_hover_text(tr("Schedule message"));
                            name_it(&arrow, "Schedule message");
                            let c = arrow.rect.center() + vec2(-1.0, 0.5);
                            let stroke = Stroke::new(1.5_f32, ink(later));
                            ui.painter().line_segment([c + vec2(-3.5, -2.0), c], stroke);
                            ui.painter().line_segment([c, c + vec2(3.5, -2.0)], stroke);
                            popup(ui, &arrow, egui::Id::new("schedule_popup"), 220.0, |ui| {
                                ui.label(RichText::new(tr("Send later")).small().color(t.text2));
                                for (label, at) in super::schedule::schedule_choices(now_ts()) {
                                    if menu_row_plain(ui, &t, tr(label), false).clicked() {
                                        schedule = Some(Some(at));
                                        close_popup(ui);
                                    }
                                }
                                if menu_row_plain(ui, &t, tr("Custom time..."), false).clicked() {
                                    schedule = Some(None);
                                    close_popup(ui);
                                }
                            });
                        }
                        // round: a circle around the paper plane, a pill
                        // around "Post"; flat where the arrow joins it
                        let round = if split {
                            egui::CornerRadius {
                                nw: 15,
                                sw: 15,
                                ..Default::default()
                            }
                        } else {
                            egui::CornerRadius::same(15)
                        };
                        let size = if label.is_empty() {
                            vec2(SEND_D, SEND_D)
                        } else {
                            vec2(34.0, SEND_D)
                        };
                        let text = RichText::new(label).color(ink(ready));
                        let sent = send_part(ui, text, fill(ready), round, size, true);
                        if label.is_empty() {
                            name_it(&sent, "Send");
                            line_icon(ui.painter(), Icon::Send, sent.rect.center(), ink(ready));
                        }
                        if (sent.clicked() || enter) && ready {
                            let text = self.chat.channel.text.trim().to_string();
                            let title = if self.composer_mode == ComposerMode::Post {
                                Some(if self.chat.post_title.trim().is_empty() {
                                    DEFAULT_POST_TITLE.to_string()
                                } else {
                                    self.chat.post_title.trim().to_string()
                                })
                            } else {
                                None
                            };
                            out = Some((text, title, files));
                            self.chat.channel.coming = self.pending_coming(false);
                            // after a post the box goes back to plain messages
                            self.composer_mode = ComposerMode::Message;
                            self.chat.channel.text.clear();
                            // the picks go with the message (see apply_chat)
                            self.chat.post_title.clear();
                            self.chat.channel.files.clear();
                        } else if enter && files_ok && self.chat.channel.files.is_empty() {
                            self.chat.channel.text.clear();
                        }
                    });
                });
                match schedule {
                    Some(Some(at)) => {
                        if let Some(ch) = self.chat.open {
                            let text = self.chat.channel.text.clone();
                            let picked = self.chat.channel.picked.clone();
                            if self.schedule_message(ch, None, &text, &picked, at) {
                                self.chat.channel.text.clear();
                                self.chat.channel.picked.clear();
                            }
                        }
                    }
                    Some(None) => {
                        self.modal = Some(Modal::ScheduleAt {
                            date: Some(today()),
                            time: chrono::Local::now().format("%H:%M").to_string(),
                        });
                    }
                    None => {}
                }
                match insert {
                    // a picked @name goes in at the cursor, in place of the
                    // "@" (and the letters after it) typed there
                    Some(text) if text.starts_with('@') => {
                        put_mention(ui.ctx(), text_id, &mut self.chat.channel.text, &text);
                    }
                    Some(text) => {
                        self.chat.channel.text.push_str(&text);
                        move_cursor_to_end(ui.ctx(), text_id, &self.chat.channel.text);
                    }
                    None => {}
                }
            });
        ui.ctx()
            .data_mut(|d| d.insert_temp(bg_id, frame_resp.response.rect));
        out
    }

    /// The thread's message box; returns the text and attachments when Enter
    /// (without Shift) or Send is pressed.
    fn composer(
        &mut self,
        ui: &mut Ui,
        hint: &str,
        thread: bool,
    ) -> Option<(String, Vec<Attachment>)> {
        let t = self.t();
        let mut out = None;
        let mut typed = false;
        egui::Frame::new()
            .stroke(Stroke::new(1.0_f32, t.border))
            .corner_radius(10)
            .inner_margin(egui::Margin::same(8))
            .fill(t.card)
            .show(ui, |ui| {
                self.recording_bar(ui, thread);
                self.pending_strip(ui, thread);
                let recording = self.recording_in(thread);
                let (files_ok, files) = self.pending_ready(thread);
                let has_files = !self.chat.composer(thread).files.is_empty();
                let id = egui::Id::new(if thread {
                    super::files::THREAD_BOX
                } else {
                    super::files::CHAT_BOX
                });
                // the people the @ list offers
                let me = self.data.me;
                let people: Vec<Member> = self
                    .data
                    .members
                    .iter()
                    .filter(|m| !m.invited && m.id != me)
                    .cloned()
                    .collect();
                let so_far = &self.chat.composer(thread).text;
                let nobody = people.is_empty();
                let typed_at = mention_at_cursor(ui.ctx(), id, so_far).map(|m| m.1.to_string());
                let people = mention_matches(people, typed_at.as_deref().unwrap_or(""));
                let teams = self.team_names();
                let slash_names = self.slash_choices("/");
                let names = self.kept_mention_names();
                let mut lay = |ui: &Ui, s: &str, w: f32| mention_layout(ui, s, w, &names, &t);
                let mut picked: Option<u64> = None;
                let mut insert: Option<String> = None;
                // the docs a "[[" being typed offers (worked out before the
                // box takes the text: one typed now shows on the next pass)
                let docs = super::nav::doc_word(&self.chat.composer(thread).text)
                    .map(|q| self.doc_choices(q, 8));
                let text = &mut self.chat.composer_mut(thread).text;
                // Up, Down and Enter go to an open @ list before the box
                let mention_popup = egui::Id::new(("reply_mention_popup", thread));
                let keys = list_keys(ui, mention_popup, id);
                let enter = take_enter(ui, id);
                format_keys(ui, id, text);
                let r = capped(ui, id, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(text)
                            .id(id)
                            .hint_text(hint)
                            .frame(false)
                            .desired_rows(2)
                            .desired_width(f32::INFINITY)
                            .layouter(&mut lay),
                    )
                });
                r.widget_info(move || {
                    egui::WidgetInfo::labeled(
                        egui::WidgetType::TextEdit,
                        true,
                        if thread {
                            "Reply composer"
                        } else {
                            "Message composer"
                        },
                    )
                });
                // "/" at the start lists the commands, as in the channel's box
                let choices = {
                    let typed: &str = text;
                    let mut out = vec![];
                    if typed.starts_with('/') {
                        out = slash_names
                            .iter()
                            .filter(|(n, _)| {
                                typed[1..].chars().all(|c| !c.is_whitespace())
                                    && n.starts_with(&typed[1..].to_lowercase())
                            })
                            .cloned()
                            .collect();
                    }
                    out
                };
                if let Some(pick) = slash_list(ui, &t, &choices) {
                    *text = format!("/{} ", pick);
                    move_cursor_to_end(ui.ctx(), id, text);
                }
                if r.changed() && super::nav::doc_word(text).is_some() {
                    ui.ctx().request_repaint();
                }
                if let Some(pick) = doc_list(ui, &t, docs.as_deref()) {
                    put_doc_link(text, pick);
                    move_cursor_to_end(ui.ctx(), id, text);
                }
                typed = r.changed() && !text.trim().is_empty();
                // typing "@" at the start of a word offers the people to
                // mention, as in the channel's box
                if r.changed() {
                    let typed = mention_at_cursor(ui.ctx(), id, text).map(|m| m.1);
                    mention_list_follows(ui, mention_popup, typed);
                }
                let mut pick = false;
                let mut voice = false;
                ui.horizontal(|ui| {
                    let gap = ui.spacing().item_spacing.x;
                    // room for +, the microphone, @, B, I, S, </> and Send:
                    // a narrower box leaves out the formats (their
                    // shortcuts and typed marks still work)
                    let side = crate::widgets::CONTROL_H;
                    let tools = if crate::os::records_audio() { 7.0 } else { 6.0 };
                    let formats = ui.available_width()
                        >= tools * side + (tools - 1.0) * TOOL_GAP + 2.0 * gap + 64.0;
                    ui.spacing_mut().item_spacing.x = TOOL_GAP;
                    let b = glyph_button(
                        ui,
                        crate::app::icons::sign_text(false),
                        "Add files to the reply",
                    );
                    crate::app::icons::paint_sign(ui, &b, false, Some(t.text2));
                    pick = b.on_hover_text(tr("Add files")).clicked();
                    if crate::os::records_audio() {
                        voice = super::voice::voice_tool(ui, &t, recording).clicked();
                    }
                    let at = glyph_button(
                        ui,
                        RichText::new("@").color(t.text2),
                        "Mention someone in the reply",
                    )
                    .on_hover_text(tr("Mention someone"));
                    popup(ui, &at, mention_popup, 210.0, |ui| {
                        if people.is_empty() {
                            let why = if nobody {
                                tr("No one else here yet")
                            } else {
                                tr("No one by that name")
                            };
                            ui.label(RichText::new(why).color(t.text3));
                        }
                        for (i, m) in people.iter().enumerate() {
                            if menu_row(ui, &t, m.shown(), keys.lit(i), |p, c| {
                                paint_avatar(p, c, 8.0, m, t.card)
                            })
                            .clicked()
                                || keys.picked(i)
                            {
                                insert = Some(format!("@{} ", m.shown()));
                                picked = Some(m.id);
                                close_popup(ui);
                            }
                        }
                        if let Some(g) = group_mention_rows(ui, &t, &teams, &keys, people.len()) {
                            insert = Some(g);
                            close_popup(ui);
                        }
                        keys.count(ui, people.len() + group_mention_count(&teams));
                    });
                    if formats {
                        format_buttons(ui, &t, id, text, "reply ");
                    }
                    ui.spacing_mut().item_spacing.x = gap;
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let ready = files_ok && (!text.trim().is_empty() || has_files);
                        if (primary_button(ui, &t, tr("Send")).clicked() || enter) && ready {
                            out = Some((text.trim().to_string(), files));
                            text.clear();
                        } else if enter && !has_files {
                            text.clear();
                        }
                    });
                });
                if let Some(new) = insert {
                    // a picked @name goes in at the cursor, in place of the
                    // "@" (and the letters after it) typed there
                    put_mention(ui.ctx(), id, text, &new);
                }
                if let Some(m) = picked {
                    // the picks go with the reply (see apply_chat)
                    self.chat.composer_mut(thread).picked.push(m);
                }
                if out.is_some() {
                    let coming = self.pending_coming(thread);
                    let c = self.chat.composer_mut(thread);
                    c.coming = coming;
                    c.files.clear();
                }
                if pick {
                    self.pick_media(thread);
                }
                if voice {
                    self.voice_pressed(thread);
                }
            });
        if thread {
            self.chat.thread_typed = typed;
        }
        out
    }

    fn message_row(
        &mut self,
        ui: &mut Ui,
        cid: u64,
        m: &Message,
        top_level: bool,
        acts: &mut Vec<ChatAction>,
    ) {
        self.message_row_c(ui, cid, m, top_level, false, acts)
    }

    /// The buttons over a hovered message (`rect`): quick reactions, reply,
    /// and the menu with the rest.
    fn message_toolbar(
        &mut self,
        ui: &mut Ui,
        cid: u64,
        m: &Message,
        top_level: bool,
        rect: Rect,
        acts: &mut Vec<ChatAction>,
    ) {
        let t = self.t();
        let me = self.data.me;
        let more_id = egui::Id::new(("msg_more", cid, m.id, top_level));
        let emoji_id = egui::Id::new(("msg_emoji", cid, m.id, top_level));
        let bar_key = egui::Id::new(("msg_bar", cid, m.id, top_level));
        let bar_mem = egui::Id::new("chat_msg_bar");
        let pass = ui.ctx().cumulative_pass_nr();
        let bw = 30.0;
        // at the row's right end, but inside the conversation that
        // shows: not past its left edge (a narrow one cut off the first
        // reactions) nor its right one
        let right = rect.right().min(ui.clip_rect().right() - 4.0);
        let full = QUICK_REACTIONS.len() + 2 + if top_level { 4 } else { 1 };
        // In a narrow conversation (a small window, the thread panel) all
        // the buttons spanned most of the row and covered the day divider
        // and the avatar. There it keeps only what has no other way in:
        // the quick reactions are in the "More reactions" grid, and pin and
        // save go into the menu.
        let compact = bw * full as f32 > (right - ui.clip_rect().left()) * 0.45;
        let n = if compact {
            2 + if top_level { 2 } else { 0 }
        } else {
            full
        };
        // it floats over the row's top edge so it hides little of the
        // row; on a one-line row it used to sit right on the text
        let bar_top = (rect.top() - 20.0).max(ui.clip_rect().top() + 2.0);
        let bar_left = (right - bw * n as f32 - 8.0).max(ui.clip_rect().left() + 2.0);
        let bar = Rect::from_min_size(pos2(bar_left, bar_top), vec2(bw * n as f32 + 4.0, 28.0));
        ui.data_mut(|d| d.insert_temp(bar_mem, (bar_key, bar, pass)));
        ui.painter().rect_filled(bar, 7.0, t.card);
        ui.painter().rect_stroke(
            bar,
            7.0,
            Stroke::new(1.0_f32, t.border),
            egui::StrokeKind::Inside,
        );
        let mut x = bar.left() + 2.0;
        // a reaction shows its emoji; the other buttons a line icon (`label` is its kind)
        let mut button = |ui: &mut Ui, label: &str, tip: &str| -> egui::Response {
            let r = Rect::from_min_size(pos2(x, bar.top() + 2.0), vec2(bw, 24.0));
            x += bw;
            let icon = Icon::named(label);
            let b = put_over(
                ui,
                r,
                ghost(egui::Button::new(if icon.is_some() { "" } else { label })),
            );
            if let Some(icon) = icon {
                line_icon(ui.painter(), icon, r.center(), t.text2);
            }
            name_it(&b, tip);
            b.on_hover_text(tr(tip))
        };
        for e in QUICK_REACTIONS.iter().filter(|_| !compact) {
            let b = button(ui, e, "Add reaction");
            // (named by its emoji, so a test can pick one)
            name_it(&b, e);
            if b.clicked() {
                acts.push(ChatAction::React {
                    ch: cid,
                    msg: m.id,
                    emoji: e.to_string(),
                });
            }
        }
        let eb = button(ui, "smile", "More reactions");
        popup(ui, &eb, emoji_id, 248.0, |ui| {
            if let Some(e) = emoji_grid(ui) {
                acts.push(ChatAction::React {
                    ch: cid,
                    msg: m.id,
                    emoji: e.to_string(),
                });
                close_popup(ui);
            }
        });
        if top_level {
            if button(ui, "reply", "Reply in thread").clicked() {
                acts.push(ChatAction::Thread(m.id));
            }
            if button(ui, "task", "Create task from message").clicked() {
                acts.push(ChatAction::Task { ch: cid, msg: m.id });
            }
        }
        let pin_label = if m.pinned { "Unpin" } else { "Pin message" };
        let save_label = if m.saved {
            "Remove from saved"
        } else {
            "Save for later"
        };
        if !compact {
            if top_level && button(ui, "pin", pin_label).clicked() {
                acts.push(ChatAction::Pin { ch: cid, msg: m.id });
            }
            if button(ui, "bookmark", save_label).clicked() {
                acts.push(ChatAction::Save { ch: cid, msg: m.id });
            }
        }
        let mb = button(ui, "dots", "More actions");
        if mb.clicked() {
            self.chat.delete = None;
        }
        let now = now_ts();
        let tomorrow = local_ts(today() + Duration::days(1), nine_am()).unwrap_or(now + 86400);
        popup(ui, &mb, more_id, 220.0, |ui| {
            // each row has an icon for what it does, so it is told apart at a
            // glance; the one that deletes is red
            let row = |ui: &mut Ui, icon: Icon, label: &str| {
                menu_row(ui, &t, tr(label), false, |p, c| {
                    line_icon(p, icon, c, t.text2)
                })
            };
            if compact {
                if top_level && row(ui, Icon::Pin, pin_label).clicked() {
                    acts.push(ChatAction::Pin { ch: cid, msg: m.id });
                    close_popup(ui);
                }
                if row(ui, Icon::Bookmark, save_label).clicked() {
                    acts.push(ChatAction::Save { ch: cid, msg: m.id });
                    close_popup(ui);
                }
                ui.separator();
            }
            if !m.text.is_empty() && row(ui, Icon::Copy, "Copy text").clicked() {
                ui.ctx().copy_text(m.text.clone());
                acts.push(ChatAction::Copied);
                close_popup(ui);
            }
            if m.call.is_none() && row(ui, Icon::Forward, "Forward message").clicked() {
                acts.push(ChatAction::Forward { ch: cid, msg: m.id });
                close_popup(ui);
            }
            if top_level && !self.data.wrote(m) && row(ui, Icon::Unread, "Mark unread").clicked() {
                acts.push(ChatAction::MarkUnread { ch: cid, ts: m.ts });
                close_popup(ui);
            }
            ui.separator();
            for (icon, label, at) in [
                (Icon::Alarm, "Remind me in 1 hour", Some(now + 3600)),
                (Icon::Alarm, "Remind me in 3 hours", Some(now + 3 * 3600)),
                (Icon::Sun, "Remind me tomorrow", Some(tomorrow)),
                (Icon::Calendar, "Remind me at...", None),
            ] {
                if row(ui, icon, label).clicked() {
                    acts.push(ChatAction::Remind {
                        ch: cid,
                        msg: m.id,
                        at,
                    });
                    close_popup(ui);
                }
            }
            if m.author == me {
                ui.separator();
                // what a bot posted for me (meeting notes) is the bot's
                // words: mine to delete, not to edit
                if m.call.is_none()
                    && m.poll.is_none()
                    && m.bot.is_none()
                    && !m.workboard_bot
                    && row(ui, Icon::Edit, "Edit message").clicked()
                {
                    acts.push(ChatAction::Edit { ch: cid, msg: m.id });
                    close_popup(ui);
                }
                // a second click deletes, so one slip doesn't lose a message
                let armed = self.chat.delete == Some(m.id);
                let label = tr(if armed {
                    "Click again to delete"
                } else {
                    "Delete message"
                });
                if menu_row_colored(ui, &t, label, t.danger, |p, c| {
                    line_icon(p, Icon::Trash, c, t.danger)
                })
                .clicked()
                {
                    if armed {
                        acts.push(ChatAction::Delete { ch: cid, msg: m.id });
                        close_popup(ui);
                    } else {
                        self.chat.delete = Some(m.id);
                    }
                }
            }
        });
    }

    /// `compact`: a follow-up from the same person a moment later, shown
    /// without the avatar and name (as the original groups messages).
    fn message_row_c(
        &mut self,
        ui: &mut Ui,
        cid: u64,
        m: &Message,
        top_level: bool,
        compact: bool,
        acts: &mut Vec<ChatAction>,
    ) {
        let t = self.t();
        let me = self.data.me;
        let editing = matches!(&self.chat.edit, Some((c, id, _)) if *c == cid && *id == m.id);
        let w = ui.available_width();
        let start = ui.cursor().min;
        // the hover background goes underneath the message, not over it
        let bg = ui.painter().add(egui::Shape::Noop);
        let inner = ui.horizontal_top(|ui| {
            ui.set_width(w);
            // someone in the workspace (not a bot's, webhook's or workflow's
            // message): their avatar and name open their profile
            let bot = self.data.bot_of(m);
            let person =
                (bot.is_none() && self.data.member(m.author).is_some()).then_some(m.author);
            let (ar, ar_resp) = ui.allocate_exact_size(
                vec2(36.0, if compact { 18.0 } else { 36.0 }),
                if !compact && person.is_some() {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            );
            if compact {
                if ui.rect_contains_pointer(
                    ar.expand2(vec2(0.0, 6.0))
                        .union(Rect::from_min_size(ar.min, vec2(w, 22.0))),
                ) {
                    let time = local(m.ts).map(|x| x.text("%-I:%M")).unwrap_or_default();
                    ui.painter().text(
                        ar.center(),
                        Align2::CENTER_CENTER,
                        time,
                        FontId::proportional(10.5),
                        t.text3,
                    );
                }
            } else if m.workboard_bot {
                // the workspace's own bot: the icon its owner chose, else
                // the app's
                let icon = self.data.extra.bot_icon.as_ref();
                super::menus::paint_bot_icon(ui, ar.center(), 26.0, icon);
            } else if super::github::is_github(m) {
                // GitHub's messages show GitHub, not whoever subscribed
                super::github::paint_github_icon(ui, ar.center(), 26.0);
            } else if let Some(au) = self.data.member(m.author) {
                paint_avatar(ui.painter(), ar.center(), 13.0, au, t.bg);
                if let Some(p) = person {
                    name_it(&ar_resp, &format!("Profile of {}", au.name));
                    let ar_resp = ar_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                    if ar_resp.clicked() {
                        acts.push(ChatAction::Profile(p));
                    }
                }
            }
            ui.vertical(|ui| {
                ui.set_width(w - 50.0);
                if !compact {
                    ui.horizontal(|ui| {
                        // a bot's, webhook's or command's message shows its name
                        let name = bot.clone().unwrap_or_else(|| self.who(m.author));
                        // a long name is shortened with "…", leaving room for
                        // the time after it (it pushed the time and the rest
                        // of the row past a narrow window's edge)
                        let label = egui::Label::new(RichText::new(name).strong()).truncate();
                        let name_w = (ui.available_width() - 70.0).max(60.0);
                        ui.scope(|ui| {
                            ui.set_max_width(name_w);
                            if let Some(p) = person {
                                let r = ui
                                    .add(label.sense(Sense::click()))
                                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                                if r.clicked() {
                                    acts.push(ChatAction::Profile(p));
                                }
                            } else {
                                ui.add(label);
                            }
                        });
                        if bot.is_some() {
                            egui::Frame::new()
                                .fill(t.column_bg)
                                .corner_radius(3)
                                .inner_margin(egui::Margin::symmetric(4, 0))
                                .show(ui, |ui| {
                                    ui.label(RichText::new(tr("APP")).small().color(t.text2));
                                });
                        }
                        let time = local(m.ts).map(|x| x.text("%-I:%M %p")).unwrap_or_default();
                        ui.label(RichText::new(time).small().color(t.text3));
                        if m.edited.is_some() {
                            ui.label(RichText::new(tr("(edited)")).small().color(t.text3));
                        }
                        if m.saved {
                            let c = WARN_ORANGE;
                            small_icon(ui, Icon::Bookmark, c);
                            ui.label(RichText::new(tr("Saved")).small().color(c));
                        }
                        if m.pinned {
                            small_icon(ui, Icon::Pin, t.text3);
                            ui.label(RichText::new(tr("Pinned")).small().color(t.text3));
                        }
                    });
                }
                // the words the find box found in it: (looked for, which of
                // them it is at, counting the title's first)
                let found = self
                    .chat
                    .find_lit
                    .as_ref()
                    .filter(|l| top_level && l.cid == cid && !l.q.is_empty())
                    .filter(|l| l.ids.contains(&m.id))
                    .map(|l| (l.q.clone(), l.at.filter(|a| a.0 == m.id).map(|a| a.1)));
                let mut in_title = 0;
                if let Some(pt) = shown_post_title(m) {
                    // (the app's own default title isn't searched)
                    let spans = match &found {
                        Some((q, _)) if typed_post_title(m).is_some() => find_spans(&pt, q),
                        _ => vec![],
                    };
                    in_title = spans.len();
                    let at = found.as_ref().and_then(|f| f.1);
                    ui.horizontal_top(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(16.0, 20.0), Sense::hover());
                        line_icon(ui.painter(), Icon::Megaphone, r.center(), t.text2);
                        // wrapped: a long one (a web address) widened the
                        // whole conversation past the window
                        let mut job =
                            found_job(&pt, FontId::proportional(16.0), t.text, &spans, at);
                        job.wrap.max_width = f32::INFINITY;
                        ui.add(egui::Label::new(job).wrap());
                    });
                }
                // a thread reply also sent here: the message it answers,
                // quoted above it, opens the thread
                if let Some(tid) = m.thread_of {
                    if self.thread_quote(ui, cid, m.id, tid) {
                        acts.push(ChatAction::Thread(tid));
                    }
                    ui.add_space(2.0);
                }
                if m.poll.is_some() && !editing {
                    self.poll_card(ui, cid, m, acts);
                } else if let Some(gc) = m.github.as_ref().filter(|_| !editing) {
                    if let Some(url) = self.github_card(ui, gc, m.ts) {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                    }
                } else if editing {
                    self.edit_box(ui, cid, m.id, acts);
                } else if !m.text.is_empty() {
                    let text = shown_text(m);
                    let found = found
                        .as_ref()
                        .map(|(q, at)| (q.as_str(), at.and_then(|k| k.checked_sub(in_title))));
                    // a long one folds (the Posts page keeps the same key)
                    let fold = Some(egui::Id::new(("msg_fold", cid, m.id)));
                    let link = if writing_notes(m) {
                        // turning until the server puts the notes in it
                        ui.horizontal_top(|ui| {
                            ui.add_space(1.0);
                            ui.add(egui::Spinner::new().size(14.0).color(t.text3))
                                .widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::WidgetType::ProgressIndicator,
                                        true,
                                        "Writing meeting notes",
                                    )
                                });
                            ui.vertical(|ui| self.message_text_found(ui, &text, 14.0, found, fold))
                                .inner
                        })
                        .inner
                    } else {
                        self.message_text_found(ui, &text, 14.0, found, fold)
                    };
                    if let Some(link) = link {
                        self.link_pending = Some(link);
                    }
                    if compact && m.edited.is_some() {
                        ui.label(RichText::new(tr("(edited)")).small().color(t.text3));
                    }
                }
                if let Some(f) = &m.forwarded {
                    self.forwarded_card(ui, f);
                }
                if let Some(gc) = &m.goal {
                    if let Some(id) = self.goal_chat_card(ui, gc) {
                        acts.push(ChatAction::OpenGoal(id));
                    }
                }
                if let Some(p) = &m.preview {
                    if self.preview_card(ui, p, m.author == me) {
                        acts.push(ChatAction::RemovePreview { ch: cid, msg: m.id });
                    }
                }
                if let Some(index) = self.attachment_tiles(ui, m) {
                    acts.push(ChatAction::OpenMedia {
                        ch: cid,
                        msg: m.id,
                        index,
                    });
                }
                if let Some(ch) = m.call.as_deref().and_then(super::huddle::huddle_channel) {
                    let over = self.huddle_over(ch, m.id, m.ts);
                    let here = !over && self.huddle.channel == Some(ch);
                    let green = Color32::from_rgb(0x00, 0x88, 0x44);
                    let tint = if over { t.text3 } else { green };
                    let fresh = super::huddle::HUDDLE_CARD_GRACE_SECS - (now_ts() - m.ts);
                    if !over && fresh > 0 {
                        // look again once a card nobody is in counts as over
                        ui.ctx()
                            .request_repaint_after(std::time::Duration::from_secs(
                                fresh.min(super::huddle::HUDDLE_CARD_GRACE_SECS) as u64,
                            ));
                    }
                    egui::Frame::new()
                        .fill(tint.gamma_multiply(0.08))
                        .stroke(Stroke::new(1.0_f32, t.border))
                        .corner_radius(8)
                        .inner_margin(egui::Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (r, _) =
                                    ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
                                ui.painter().circle_filled(r.center(), 15.0, tint);
                                super::shell::line_icon(
                                    ui.painter(),
                                    Icon::Phone,
                                    r.center(),
                                    Color32::WHITE,
                                );
                                ui.vertical(|ui| {
                                    ui.label(RichText::new(tr("Huddle")).strong());
                                    ui.label(
                                        RichText::new(if over {
                                            tr("Ended")
                                        } else if here {
                                            tr("You're in it")
                                        } else {
                                            tr("Voice call in Workboard")
                                        })
                                        .small()
                                        .color(t.text3),
                                    );
                                });
                                ui.add_space(16.0);
                                if !here && !over {
                                    let join = ui.add(Tint(
                                        egui::Button::new(
                                            RichText::new(tr("Join")).color(Color32::WHITE),
                                        )
                                        .fill(green)
                                        .corner_radius(6)
                                        .min_size(vec2(64.0, 28.0)),
                                    ));
                                    name_it(&join, "Join huddle");
                                    if join.clicked() {
                                        acts.push(ChatAction::JoinHuddle(ch));
                                    }
                                }
                            });
                        });
                } else if let Some(link) = &m.call {
                    egui::Frame::new()
                        .fill(Color32::from_rgb(0x00, 0x88, 0x44).gamma_multiply(0.08))
                        .stroke(Stroke::new(1.0_f32, t.border))
                        .corner_radius(8)
                        .inner_margin(egui::Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (r, _) =
                                    ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
                                ui.painter().circle_filled(
                                    r.center(),
                                    15.0,
                                    Color32::from_rgb(0x00, 0x88, 0x44),
                                );
                                super::shell::line_icon(
                                    ui.painter(),
                                    Icon::Phone,
                                    r.center(),
                                    Color32::WHITE,
                                );
                                ui.vertical(|ui| {
                                    ui.label(RichText::new(tr("Call")).strong());
                                    ui.label(
                                        RichText::new(truncate(link, 46)).small().color(t.text3),
                                    );
                                });
                                ui.add_space(16.0);
                                let join = ui.add(Tint(
                                    egui::Button::new(
                                        RichText::new(tr("Join")).color(Color32::WHITE),
                                    )
                                    .fill(Color32::from_rgb(0x00, 0x88, 0x44))
                                    .corner_radius(6)
                                    .min_size(vec2(64.0, 28.0)),
                                ));
                                name_it(&join, "Join call");
                                if join.clicked() {
                                    ui.ctx().open_url(egui::OpenUrl::new_tab(link));
                                }
                                if ui.button(tr("Copy link")).clicked() {
                                    ui.ctx().copy_text(link.clone());
                                }
                            });
                        });
                }
                if let Some(tid) = m.task {
                    if let Some(task) = self.task(tid) {
                        let st = self.data.status_of(task);
                        let r = egui::Frame::new()
                            .stroke(Stroke::new(1.0_f32, t.border))
                            .corner_radius(6)
                            .inner_margin(egui::Margin::symmetric(8, 4))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let (r, _) =
                                        ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                                    paint_status_circle(ui.painter(), r.center(), 5.5, &st);
                                    ui.label(RichText::new(&task.name).size(12.5));
                                    ui.label(
                                        RichText::new(self.data.list_name(task.list_id))
                                            .small()
                                            .color(t.text3),
                                    );
                                });
                            });
                        let card = ui.interact(
                            r.response.rect,
                            ui.id().with(("msgtask", m.id)),
                            Sense::click(),
                        );
                        name_it(&card, &format!("Task {}", task.name));
                        hover_bg(ui, &card, card.rect, 8.0);
                        if card.clicked() {
                            // open the linked task through the main action queue
                            acts.push(ChatAction::Task {
                                ch: u64::MAX,
                                msg: tid,
                            });
                        }
                    }
                }
                if !m.reactions.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        for rc in &m.reactions {
                            let mine = rc.users.contains(&self.data.me);
                            let txt = format!("{} {}", rc.emoji, rc.users.len());
                            let b = Tint(
                                egui::Button::new(RichText::new(txt).size(12.0))
                                    .fill(if mine { t.selected_bg } else { t.hover })
                                    .stroke(Stroke::new(
                                        1.0_f32,
                                        if mine { t.primary } else { t.border },
                                    ))
                                    .corner_radius(10),
                            );
                            let names: Vec<String> = rc
                                .users
                                .iter()
                                .filter_map(|u| self.data.member(*u))
                                .map(|x| x.shown().to_string())
                                .collect();
                            if ui.add(b).on_hover_text(names.join(", ")).clicked() {
                                acts.push(ChatAction::React {
                                    ch: cid,
                                    msg: m.id,
                                    emoji: rc.emoji.clone(),
                                });
                            }
                        }
                    });
                }
                if top_level && !m.replies.is_empty() {
                    let last = m.replies.last().map(|r| fmt_ago(r.ts)).unwrap_or_default();
                    // the people who replied, each once, in the order they joined
                    let mut people: Vec<u64> = vec![];
                    for r in &m.replies {
                        if !people.contains(&r.author) {
                            people.push(r.author);
                        }
                    }
                    ui.horizontal(|ui| {
                        // laid out like the other items so they share one centre line
                        // the whole row opens the thread: the faces, the
                        // count and the "Last reply" time
                        let (ar, av) = ui.allocate_exact_size(
                            vec2(avatars_width(8.0, &people, &self.data), 18.0),
                            Sense::click(),
                        );
                        name_it(&av, "Open thread");
                        paint_avatars(
                            ui.painter(),
                            ar.left_center(),
                            8.0,
                            &people,
                            &self.data,
                            t.bg,
                        );
                        let label = if m.replies.len() == 1 {
                            "1 reply".to_string()
                        } else {
                            format!("{} replies", m.replies.len())
                        };
                        let shown = if m.replies.len() == 1 {
                            tr("1 reply").to_string()
                        } else {
                            trf!("{} replies", m.replies.len())
                        };
                        // a link color that reads on both themes (dark primary is a dim grey)
                        let (link, link_hover) = if t.dark {
                            (t.accent_text, t.text)
                        } else {
                            (t.primary, t.accent_text)
                        };
                        let g =
                            ui.painter()
                                .layout_no_wrap(shown, FontId::proportional(13.0), link);
                        let (lr, lk) =
                            ui.allocate_exact_size(g.size() + vec2(4.0, 4.0), Sense::click());
                        name_it(&lk, &label);
                        let lt = ui.add(
                            egui::Label::new(
                                RichText::new(trf!("Last reply {}", last))
                                    .small()
                                    .color(t.text3),
                            )
                            .selectable(false)
                            .sense(Sense::click()),
                        );
                        let hot = av.hovered() || lk.hovered() || lt.hovered();
                        let col = if hot { link_hover } else { link };
                        ui.painter().galley(lr.min + vec2(2.0, 2.0), g, col);
                        if hot {
                            ui.painter().hline(
                                lr.x_range().shrink(2.0),
                                lr.bottom() - 1.0,
                                Stroke::new(1.0_f32, col),
                            );
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if av.clicked() || lk.clicked() || lt.clicked() {
                            acts.push(ChatAction::Thread(m.id));
                        }
                    });
                }
            });
        });
        let rect = Rect::from_min_max(
            start,
            pos2(
                start.x + w,
                inner.response.rect.bottom() + if compact { 1.0 } else { 4.0 },
            ),
        );
        ui.add_space(if compact { 2.0 } else { 8.0 });
        // hover toolbar; it stays while one of its menus is open
        let more_id = egui::Id::new(("msg_more", cid, m.id, top_level));
        let emoji_id = egui::Id::new(("msg_emoji", cid, m.id, top_level));
        let menu_open = ui.memory(|mm| mm.is_popup_open(more_id) || mm.is_popup_open(emoji_id));
        // The toolbar reaches up over the row above, so the pointer on its way
        // to a button leaves this row and enters that one. The toolbar shown
        // last pass is remembered: while the pointer is on it, it stays and no
        // other row shows its own.
        let bar_key = egui::Id::new(("msg_bar", cid, m.id, top_level));
        let bar_mem = egui::Id::new("chat_msg_bar");
        let pass = ui.ctx().cumulative_pass_nr();
        let on_bar = ui
            .data(|d| d.get_temp::<(egui::Id, Rect, u64)>(bar_mem))
            .filter(|(_, r, p)| p + 1 >= pass && ui.rect_contains_pointer(*r))
            .map(|(k, _, _)| k);
        let hovered = match on_bar {
            Some(k) => k == bar_key,
            None => ui.rect_contains_pointer(rect),
        };
        if !editing && (hovered || menu_open) {
            ui.painter().set(
                bg,
                egui::Shape::rect_filled(rect.expand2(vec2(6.0, 2.0)), 6.0, t.hover),
            );
            self.message_toolbar(ui, cid, m, top_level, rect, acts);
        }
    }

    /// Changing one of my messages in place: Enter saves, Escape cancels.
    /// Emptying the text deletes the message, unless it has pictures or
    /// another part that still says something.
    fn edit_box(&mut self, ui: &mut Ui, cid: u64, mid: u64, acts: &mut Vec<ChatAction>) {
        let t = self.t();
        let home = self.msg_home(cid, mid);
        let stands = self
            .data
            .channels
            .iter()
            .find(|c| c.id == home)
            .and_then(|c| {
                c.messages
                    .iter()
                    .chain(c.messages.iter().flat_map(|m| m.replies.iter()))
                    .find(|m| m.id == mid)
            })
            .is_some_and(stands_without_text);
        let names = self.kept_mention_names();
        let mut lay = |ui: &Ui, s: &str, w: f32| mention_layout(ui, s, w, &names, &t);
        let Some((_, _, text)) = self.chat.edit.as_mut() else {
            return;
        };
        let id = egui::Id::new(("chat_edit", cid, mid));
        let enter = take_enter(ui, id);
        let r = egui::Frame::new()
            .stroke(Stroke::new(1.0_f32, t.primary))
            .corner_radius(8)
            .inner_margin(egui::Margin::symmetric(10, 6))
            .fill(t.card)
            .show(ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(text)
                        .id(id)
                        .frame(false)
                        .desired_rows(1)
                        .desired_width(f32::INFINITY)
                        .layouter(&mut lay),
                )
            })
            .inner;
        r.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, "Edit message")
        });
        focus_once(ui, &r);
        let esc =
            (r.has_focus() || r.lost_focus()) && ui.input(|i| i.key_pressed(egui::Key::Escape));
        let mut save = enter;
        let mut cancel = esc;
        let deletes = text.trim().is_empty() && !stands;
        // emptied: the first Save only asks, a second one deletes
        if !deletes && self.chat.delete == Some(mid) {
            self.chat.delete = None;
        }
        let armed = deletes && self.chat.delete == Some(mid);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(tr(if armed {
                    "Press Enter again to delete, Esc to cancel"
                } else if deletes {
                    "Empty: saving deletes the message"
                } else {
                    "Enter to save, Esc to cancel"
                }))
                .small()
                .color(t.text3),
            );
            if ui.button(tr("Cancel")).clicked() {
                cancel = true;
            }
            let label = if armed {
                "Click again to delete"
            } else if deletes {
                "Delete message"
            } else {
                "Save"
            };
            if primary_button(ui, &t, tr(label)).clicked() {
                save = true;
            }
        });
        if save && armed {
            acts.push(ChatAction::Delete { ch: cid, msg: mid });
        } else if save && deletes {
            self.chat.delete = Some(mid);
        } else if save {
            acts.push(ChatAction::SaveEdit {
                ch: cid,
                msg: mid,
                text: text.trim().to_string(),
            });
        } else if cancel {
            acts.push(ChatAction::CancelEdit);
        }
    }

    /// My saved messages from every conversation I can see, newest first;
    /// a click opens the conversation (and the thread, for a reply). True
    /// when one was opened.
    /// The Forward window: pick a conversation, add a note, Forward. True
    /// when it should close.
    pub(super) fn forward_body(
        &mut self,
        ui: &mut Ui,
        ch: u64,
        msg: u64,
        to: &mut Option<u64>,
        note: &mut String,
    ) -> bool {
        let t = self.t();
        let Some(orig) = self
            .data
            .channels
            .iter()
            .find(|c| c.id == ch)
            .and_then(|c| {
                c.messages
                    .iter()
                    .chain(c.messages.iter().flat_map(|m| m.replies.iter()))
                    .find(|m| m.id == msg)
            })
            .cloned()
        else {
            return true;
        };
        // what it forwards
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(10, 6))
            .fill(t.column_bg)
            .corner_radius(6)
            .show(ui, |ui| {
                ui.label(RichText::new(self.who(orig.author)).strong());
                ui.label(truncate(&super::chatfmt::plain(&orig.text), 200));
            });
        ui.add_space(8.0);
        ui.label(RichText::new(tr("Forward to")).small().color(t.text2));
        let places: Vec<(u64, String)> = self
            .data
            .channels
            .iter()
            .filter(|c| self.listed(c))
            .map(|c| {
                let name = match c.kind {
                    ChannelKind::Channel => format!("# {}", c.name),
                    ChannelKind::Direct => self.channel_label(c),
                };
                (c.id, name)
            })
            .collect();
        egui::ScrollArea::vertical()
            .max_height(220.0)
            .id_salt("forward_places")
            .show(ui, |ui| {
                for (id, name) in &places {
                    if radio(ui, *to == Some(*id), name.as_str()).clicked() {
                        *to = Some(*id);
                    }
                }
            });
        ui.add_space(6.0);
        let n = ui.add(
            egui::TextEdit::multiline(note)
                .hint_text(tr("Add a message (optional)"))
                .desired_rows(2)
                .desired_width(f32::INFINITY),
        );
        name_field(&n, "Forward note");
        ui.add_space(8.0);
        let mut close = false;
        ui.horizontal(|ui| {
            let go = ui.add_enabled(to.is_some(), egui::Button::new(tr("Forward")));
            name_it(&go, "Forward");
            if go.clicked() {
                if let Some(dest) = *to {
                    self.forward(dest, &orig, ch, note.trim());
                    self.toast(tr("Forwarded"));
                    close = true;
                }
            }
            if ui.button(tr("Cancel")).clicked() {
                close = true;
            }
        });
        close
    }

    /// Post `orig` (of channel `from`) in channel `dest` with my `note`.
    pub(super) fn forward(&mut self, dest: u64, orig: &Message, from: u64, note: &str) {
        let me = self.data.me;
        let id = self.data.new_id();
        let mentions = self.chat_mentions(note, dest, &[]);
        // a forwarded forward carries the first message
        let carried = orig.forwarded.clone().unwrap_or(Forwarded {
            channel: from,
            message: orig.id,
            author: orig.author,
            ts: orig.ts,
            text: orig.text.clone(),
        });
        let m = Message {
            id,
            author: me,
            text: note.to_string(),
            ts: now_ts(),
            mentions,
            forwarded: Some(carried),
            ..serde_json::from_value(serde_json::json!({"id": 0, "author": 0, "text": "", "ts": 0}))
                .expect("an empty message")
        };
        if let Some(c) = self.data.channels.iter_mut().find(|c| c.id == dest) {
            c.messages.push(m);
            c.last_read = c.last_read.max(now_ts());
            self.dirty = true;
        }
    }

    /// A forwarded message under a message's text: who wrote it, where and
    /// when, and what it said. A click opens where it came from.
    /// Above a thread reply that was also sent to the channel: who started
    /// the thread and the start of what they wrote, with a bar on the left
    /// like a forwarded message. True when it is clicked (open the thread).
    fn thread_quote(&mut self, ui: &mut Ui, cid: u64, mid: u64, tid: u64) -> bool {
        let t = self.t();
        let parent = self
            .data
            .channels
            .iter()
            .find(|c| c.id == cid)
            .and_then(|c| c.messages.iter().find(|m| m.id == tid));
        let (who, text) = match parent {
            Some(p) => {
                let text = shown_text_ref(p)
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
                let text = if !text.is_empty() {
                    text
                } else if p.poll.is_some() {
                    tr("Poll").to_string()
                } else if !p.attachments.is_empty() {
                    tr("Attachment").to_string()
                } else {
                    String::new()
                };
                (Some(self.who(p.author)), text)
            }
            // the thread's first message was deleted
            None => (None, String::new()),
        };
        let inner = egui::Frame::new()
            .inner_margin(egui::Margin {
                left: 10,
                right: 8,
                top: 2,
                bottom: 2,
            })
            .show(ui, |ui| {
                ui.label(
                    RichText::new(match &who {
                        Some(name) => trf!("Replied to {}'s thread", name),
                        None => tr("Replied in a thread").to_string(),
                    })
                    .small()
                    .color(t.text3),
                );
                if !text.is_empty() {
                    ui.add(egui::Label::new(RichText::new(text).color(t.text2)).truncate());
                }
                ui.label(RichText::new(tr("View thread")).small().color(t.primary));
            });
        let r = inner.response.rect;
        ui.painter().rect_filled(
            Rect::from_min_size(r.min, vec2(3.0, r.height())),
            1.5,
            t.border,
        );
        let b = ui
            .interact(r, egui::Id::new(("thread_quote", cid, mid)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        name_it(&b, "View thread");
        b.clicked()
    }

    fn forwarded_card(&mut self, ui: &mut Ui, f: &Forwarded) {
        let t = self.t();
        let from = self
            .data
            .channels
            .iter()
            .find(|c| c.id == f.channel && self.can_see(c))
            .map(|c| (c.id, self.channel_label(c)));
        let inner = egui::Frame::new()
            .inner_margin(egui::Margin {
                left: 10,
                right: 8,
                top: 4,
                bottom: 4,
            })
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(self.who(f.author)).strong());
                    let when = local(f.ts)
                        .map(|x| x.text("%b %-d, %-I:%M %p"))
                        .unwrap_or_default();
                    ui.label(RichText::new(when).small().color(t.text3));
                });
                if let Some(link) = self.message_text(ui, &f.text, 14.0) {
                    self.link_pending = Some(link);
                }
                if let Some((cid, label)) = &from {
                    let b = ui.add(
                        egui::Label::new(
                            RichText::new(trf!("Forwarded from {}", label))
                                .small()
                                .color(t.text3),
                        )
                        .sense(Sense::click()),
                    );
                    name_it(&b, "Forwarded from");
                    if b.clicked() {
                        self.chat.open = Some(*cid);
                        self.leave_thread();
                    }
                }
            });
        let r = inner.response.rect;
        ui.painter().rect_filled(
            Rect::from_min_size(r.min, vec2(3.0, r.height())),
            1.5,
            t.border,
        );
    }

    /// Drafts: every message I started and haven't sent; a click opens its
    /// conversation (or thread) with it in the box. True when it should close.
    pub(super) fn drafts_body(&mut self, ui: &mut Ui) -> bool {
        let t = self.t();
        let drafts: Vec<ChatDraft> = self
            .chat_drafts()
            .into_iter()
            .filter(|d| {
                self.data
                    .channels
                    .iter()
                    .any(|c| c.id == d.channel && self.can_see(c))
            })
            .collect();
        if drafts.is_empty() {
            ui.label(
                RichText::new(tr("Messages you start and don't send show up here.")).color(t.text3),
            );
            return false;
        }
        let mut open = None;
        egui::ScrollArea::vertical()
            .max_height(420.0)
            .show(ui, |ui| {
                for d in &drafts {
                    let Some(c) = self.data.channels.iter().find(|c| c.id == d.channel) else {
                        continue;
                    };
                    let mut place = match c.kind {
                        ChannelKind::Channel => format!("#{}", c.name),
                        ChannelKind::Direct => self.channel_label(c),
                    };
                    if d.thread.is_some() {
                        place = trf!("Thread in {}", place);
                    }
                    let r = egui::Frame::new()
                        .inner_margin(egui::Margin::symmetric(6, 4))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(RichText::new(&place).small().color(t.text2));
                            ui.label(draft_line(d));
                        })
                        .response
                        .interact(Sense::click());
                    name_it(&r, &format!("Draft in {}", place));
                    if r.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if r.clicked() {
                        open = Some((d.channel, d.thread));
                    }
                }
            });
        if let Some((ch, thread)) = open {
            self.section = Section::Chat;
            self.chat.open = Some(ch);
            self.show_thread(ch, thread);
            return true;
        }
        false
    }

    pub(super) fn saved_messages(&mut self, ui: &mut Ui) -> bool {
        let t = self.t();
        let mut found: Vec<(u64, String, Option<u64>, Message)> = vec![];
        for c in self.data.channels.iter().filter(|c| self.can_see(c)) {
            let label = self.channel_label(c);
            for m in &c.messages {
                if m.saved {
                    found.push((self.dm_primary(c), label.clone(), None, m.clone()));
                }
                for r in m.replies.iter().filter(|r| r.saved) {
                    found.push((self.dm_primary(c), label.clone(), Some(m.id), r.clone()));
                }
            }
        }
        found.sort_by_key(|x| std::cmp::Reverse(x.3.ts));
        if found.is_empty() {
            ui.label(RichText::new(tr("Messages you save for later show up here.")).color(t.text3));
            return false;
        }
        let mut open = None;
        egui::ScrollArea::vertical()
            .max_height(420.0)
            .show(ui, |ui| {
                for (ch, label, parent, m) in &found {
                    let who = self.who(m.author);
                    let body = shown_post_title(m)
                        .filter(|x| !x.is_empty())
                        .unwrap_or_else(|| m.text.clone());
                    let body = if body.is_empty() && !m.attachments.is_empty() {
                        attachments_line(&m.attachments)
                    } else {
                        truncate(body.lines().next().unwrap_or(""), 80)
                    };
                    let r = egui::Frame::new()
                        .inner_margin(egui::Margin::symmetric(6, 4))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(label).small().color(t.text3));
                                ui.label(RichText::new(fmt_ago(m.ts)).small().color(t.text3));
                            });
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(who).strong());
                                ui.label(body);
                            });
                        });
                    let resp = ui.interact(
                        r.response.rect,
                        ui.id().with(("saved_msg", m.id)),
                        Sense::click(),
                    );
                    name_it(&resp, "Saved message");
                    if resp.hovered() {
                        ui.painter().rect_stroke(
                            r.response.rect,
                            6.0,
                            Stroke::new(1.0_f32, t.border),
                            egui::StrokeKind::Inside,
                        );
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if resp.clicked() {
                        open = Some((*ch, *parent));
                    }
                }
            });
        let Some((ch, parent)) = open else {
            return false;
        };
        self.section = Section::Chat;
        self.chat.open = Some(ch);
        self.show_thread(ch, parent);
        true
    }

    /// Sends a message or a reply (`ChatAction::Send`): a slash command, a
    /// message waiting for its files, or one that goes out now.
    pub(super) fn send_chat(
        &mut self,
        ch: u64,
        text: String,
        parent: Option<u64>,
        files: Vec<Attachment>,
    ) {
        let me = self.data.me;
        // files the box was sent with before they were ready
        // the box it was written in: the channel's, or the thread's
        let in_thread = parent.is_some();
        let coming = std::mem::take(&mut self.chat.composer_mut(in_thread).coming);
        // "/name ...": a command (integrations.rs)
        let mut text = text;
        let poll = self.chat.poll_to_send.take();
        if text.starts_with('/') && files.is_empty() && coming.is_empty() && poll.is_none() {
            use super::integrations::Slash;
            match self.slash(ch, parent, &text) {
                Slash::Plain => {}
                Slash::Done => return,
                Slash::Post(t) => text = t,
                Slash::Unknown(t) => {
                    self.chat.composer_mut(in_thread).text = t;
                    return;
                }
            }
        }
        if self.chat.keep_unread == Some(ch) {
            self.chat.keep_unread = None;
        }
        // nothing to show yet: it goes with the first file ready
        // (files.rs follow_prepared), so the others never get an
        // empty message
        if text.trim().is_empty() && files.is_empty() && !coming.is_empty() {
            let also_channel = parent.is_some() && std::mem::take(&mut self.chat.also_channel);
            self.chat.held.push(super::HeldMessage {
                ws: self.ws_file.clone(),
                ch,
                parent,
                also_channel,
                coming,
                ready: vec![],
            });
            self.chat.composer_mut(in_thread).picked.clear();
            return;
        }
        self.chat.composer_mut(in_thread).to_bottom = true;
        // a reply whose thread was deleted meanwhile (while its files were
        // made ready, say) isn't lost: it goes to the conversation itself
        let parent = match parent {
            Some(pid) if !self.thread_exists(ch, pid) => {
                self.chat.also_channel = false;
                if self.data.channels.iter().any(|c| c.id == ch) {
                    self.toast(tr(
                        "The thread was deleted, so the reply was sent to the conversation",
                    ));
                }
                None
            }
            p => p,
        };
        self.send_files(&files);
        let id = self.data.new_id();
        // the people picked from the @ list of the box it was written in
        let picked = std::mem::take(&mut self.chat.composer_mut(in_thread).picked);
        let mentions = self.chat_mentions(&text, ch, &picked);
        let m = Message {
            goal: None,
            github: None,
            event: None,
            poll,
            votes: Default::default(),
            edited: None,
            imported: None,
            preview: None,
            forwarded: None,
            thread_of: None,
            copy_of: None,
            bot: None,
            workboard_bot: false,
            mentions,
            attachments: files,
            id,
            author: me,
            text,
            ts: now_ts(),
            reactions: vec![],
            replies: vec![],
            saved: false,
            task: None,
            post_title: None,
            post_type: String::new(),
            pinned: false,
            call: None,
        };
        let sent = m.text.clone();
        // "Also send to the channel": a copy there, marked with its thread
        // (not of a poll: its votes would be split between the two)
        let copy =
            (parent.is_some() && std::mem::take(&mut self.chat.also_channel) && m.poll.is_none())
                .then(|| Message {
                    id: self.data.new_id(),
                    thread_of: parent,
                    copy_of: Some(id),
                    ..m.clone()
                });
        let ids: Vec<u64> = std::iter::once(id)
            .chain(copy.as_ref().map(|c| c.id))
            .collect();
        for p in coming {
            self.chat.following.push(super::FollowingFile {
                ws: self.ws_file.clone(),
                ch,
                ids: ids.clone(),
                p,
            });
        }
        if let Some(c) = self.data.channels.iter_mut().find(|c| c.id == ch) {
            match parent {
                Some(pid) => {
                    if let Some(p) = c.messages.iter_mut().find(|x| x.id == pid) {
                        p.replies.push(m);
                    }
                }
                None => c.messages.push(m),
            }
            c.messages.extend(copy);
            c.last_read = c.last_read.max(now_ts());
        }
        self.dirty = true;
        self.fetch_preview(ch, id, &sent);
        // workflows this channel's new message starts (workflows.rs)
        if parent.is_none() {
            self.run_workflows(ch, id);
        }
    }

    /// Whether message `pid` (that replies hang from) is in channel `ch`.
    pub(super) fn thread_exists(&self, ch: u64, pid: u64) -> bool {
        self.data
            .channels
            .iter()
            .find(|c| c.id == ch)
            .is_some_and(|c| c.messages.iter().any(|m| m.id == pid))
    }

    /// Turns a message into a task (`ChatAction::Task`).
    fn chat_to_task(&mut self, ch: u64, msg: u64) {
        let me = self.data.me;
        if ch == u64::MAX {
            // msg holds a task id here: open it
            self.apply(Action::Open(msg));
            return;
        }
        let text = self
            .data
            .channels
            .iter()
            .find(|c| c.id == ch)
            .and_then(|c| c.messages.iter().find(|m| m.id == msg))
            .map(|m| m.text.clone());
        let Some(text) = text else { return };
        let Some(list) = self.data.first_list() else {
            return;
        };
        let name: String = text.lines().next().unwrap_or("").chars().take(80).collect();
        // refused (the first list is in a space shared to view only): leave
        // the message alone rather than writing into some other task
        let Some(tid) = self.add_now(Action::Add {
            list,
            name,
            status: None,
            priority: DEFAULT_PRIORITY,
            assignees: vec![me],
            due: None,
            parent: None,
            open: true,
        }) else {
            return;
        };
        if let Some(task) = self.data.tasks.iter_mut().find(|x| x.id == tid) {
            task.description = text.clone();
        }
        if let Some(c) = self.data.channels.iter_mut().find(|c| c.id == ch) {
            if let Some(m) = c.messages.iter_mut().find(|m| m.id == msg) {
                m.task = Some(tid);
            }
        }
        self.dirty = true;
    }

    /// Puts a message changed in place back (`ChatAction::SaveEdit`).
    fn save_message_edit(&mut self, ch: u64, msg: u64, text: String) {
        let me = self.data.me;
        self.chat.edit = None;
        let found = self
            .data
            .channels
            .iter()
            .find(|c| c.id == ch)
            .and_then(|c| {
                c.messages
                    .iter()
                    .chain(c.messages.iter().flat_map(|m| m.replies.iter()))
                    .find(|m| m.id == msg)
            });
        // no text left: only a message with pictures (or the like) keeps going
        if text.is_empty() && !found.is_some_and(stands_without_text) {
            return;
        }
        let before = self
            .data
            .channels
            .iter()
            .find(|c| c.id == ch)
            .and_then(|c| {
                c.messages
                    .iter()
                    .chain(c.messages.iter().flat_map(|m| m.replies.iter()))
                    .find(|m| m.id == msg)
            })
            .map(|m| m.mentions.clone())
            .unwrap_or_default();
        let mentions = self.chat_mentions(&text, ch, &before);
        // a reply also sent to the channel and its copy there say the same
        let twin = self
            .data
            .channels
            .iter()
            .find(|c| c.id == ch)
            .and_then(|c| reply_twin(c, msg));
        let mut refetch: Option<String> = None;
        let now = now_ts();
        for id in std::iter::once(msg).chain(twin) {
            if let Some(m) = self
                .data
                .channels
                .iter_mut()
                .find(|c| c.id == ch)
                .and_then(|c| find_msg(&mut c.messages, id))
            {
                if m.author == me && m.text != text {
                    m.mentions = mentions.clone();
                    m.text = text.clone();
                    m.edited = Some(now);
                    self.dirty = true;
                    // a preview of an address no longer in it goes; a new one comes
                    let url = super::chatfmt::first_url(&m.text);
                    if m.preview.as_ref().map(|p| &p.url) != url.as_ref() {
                        m.preview = None;
                        if id == msg {
                            refetch = url.map(|_| m.text.clone());
                        }
                    }
                }
            }
        }
        if let Some(text) = refetch {
            self.fetch_preview(ch, msg, &text);
        }
    }

    /// Deletes a message or a reply (`ChatAction::Delete`).
    fn delete_message(&mut self, ch: u64, msg: u64) {
        let me = self.data.me;
        self.chat.delete = None;
        if self.chat.edit.as_ref().is_some_and(|e| e.1 == msg) {
            self.chat.edit = None;
        }
        // a reply also sent to the channel goes with its copy there
        let twin = self
            .data
            .channels
            .iter()
            .find(|c| c.id == ch)
            .and_then(|c| reply_twin(c, msg));
        for msg in std::iter::once(msg).chain(twin) {
            if let Some(c) = self.data.channels.iter_mut().find(|c| c.id == ch) {
                if let Some(i) = c
                    .messages
                    .iter()
                    .position(|m| m.id == msg && m.author == me)
                {
                    // a message with a thread takes its replies with it
                    c.messages.remove(i);
                    if self.chat.thread_open == Some(msg) {
                        self.chat.thread_open = None;
                    }
                    self.dirty = true;
                } else {
                    for p in c.messages.iter_mut() {
                        if let Some(i) =
                            p.replies.iter().position(|r| r.id == msg && r.author == me)
                        {
                            p.replies.remove(i);
                            self.dirty = true;
                            break;
                        }
                    }
                }
            }
        }
    }

    /// Marks a conversation unread from a message on (`ChatAction::MarkUnread`).
    fn mark_unread(&mut self, ch: u64, ts: i64) {
        let ids: Vec<u64> = self
            .data
            .channels
            .iter()
            .find(|c| c.id == ch)
            .map(|c| self.conversation(c).iter().map(|d| d.id).collect())
            .unwrap_or_default();
        // the red line moves up to it
        let from = ids
            .iter()
            .filter_map(|id| self.data.channels.iter().find(|c| c.id == *id))
            .flat_map(|c| c.messages.iter())
            .filter(|m| m.ts >= ts)
            .min_by_key(|m| m.ts)
            .map(|m| m.id);
        if let Some(open) = self.chat.open {
            self.chat.read_line = Some((open, from));
        }
        for id in ids {
            if let Some(c) = self.data.channels.iter_mut().find(|c| c.id == id) {
                c.last_read = ts - 1;
                // and the messages from then on no longer seen
                if let Some(s) = self.data.extra.chat_seen.get_mut(&id) {
                    let later: HashSet<u64> = c
                        .messages
                        .iter()
                        .filter(|m| m.ts >= ts)
                        .map(|m| m.id)
                        .collect();
                    s.ids.retain(|x| !later.contains(x));
                }
                self.chat.keep_unread = Some(ch);
                if self.persist {
                    self.dirty = true;
                }
            }
        }
    }

    /// Sets a reminder about a message (`ChatAction::Remind`).
    fn remind_about_message(&mut self, ch: u64, msg: u64, at: Option<i64>) {
        let me = self.data.me;
        let found = self
            .data
            .channels
            .iter_mut()
            .find(|c| c.id == ch)
            .and_then(|c| find_msg(&mut c.messages, msg))
            .map(|m| (m.author, m.text.clone(), shown_post_title(m)));
        let Some((author, text, title)) = found else {
            return;
        };
        let who = self.who(author);
        let body = title.filter(|x| !x.is_empty()).unwrap_or(text);
        // the reminder is this person's own: in their language
        let what = trf!(
            "Message from {}: {}",
            who,
            truncate(body.lines().next().unwrap_or(""), 60)
        );
        match at {
            Some(ts) => {
                let id = self.data.new_id();
                self.data.extra.reminders.push(Reminder {
                    id,
                    text: what,
                    due_ts: ts,
                    done: false,
                    owner: me,
                    message: Some((ch, msg)),
                    ..Default::default()
                });
                self.dirty = true;
                self.toast(tr("Reminder created"));
            }
            None => {
                self.modal = Some(Modal::reminder(what, today()));
                self.reminder_about = (None, Some((ch, msg)));
            }
        }
    }

    pub(super) fn apply_chat(&mut self, acts: Vec<ChatAction>) {
        let me = self.data.me;
        for a in acts {
            // a direct message shows its duplicates' messages too: act on the
            // copy that holds the message
            let a = match a {
                ChatAction::React { ch, msg, emoji } => ChatAction::React {
                    ch: self.msg_home(ch, msg),
                    msg,
                    emoji,
                },
                ChatAction::Pin { ch, msg } => ChatAction::Pin {
                    ch: self.msg_home(ch, msg),
                    msg,
                },
                ChatAction::Save { ch, msg } => ChatAction::Save {
                    ch: self.msg_home(ch, msg),
                    msg,
                },
                ChatAction::Task { ch, msg } if ch != u64::MAX => ChatAction::Task {
                    ch: self.msg_home(ch, msg),
                    msg,
                },
                ChatAction::SaveEdit { ch, msg, text } => ChatAction::SaveEdit {
                    ch: self.msg_home(ch, msg),
                    msg,
                    text,
                },
                ChatAction::Delete { ch, msg } => ChatAction::Delete {
                    ch: self.msg_home(ch, msg),
                    msg,
                },
                ChatAction::Remind { ch, msg, at } => ChatAction::Remind {
                    ch: self.msg_home(ch, msg),
                    msg,
                    at,
                },
                ChatAction::OpenMedia { ch, msg, index } => ChatAction::OpenMedia {
                    ch: self.msg_home(ch, msg),
                    msg,
                    index,
                },
                ChatAction::Vote { ch, msg, option } => ChatAction::Vote {
                    ch: self.msg_home(ch, msg),
                    msg,
                    option,
                },
                ChatAction::ClosePoll { ch, msg, close } => ChatAction::ClosePoll {
                    ch: self.msg_home(ch, msg),
                    msg,
                    close,
                },
                ChatAction::Forward { ch, msg } => ChatAction::Forward {
                    ch: self.msg_home(ch, msg),
                    msg,
                },
                ChatAction::RemovePreview { ch, msg } => ChatAction::RemovePreview {
                    ch: self.msg_home(ch, msg),
                    msg,
                },
                ChatAction::Send {
                    ch,
                    text,
                    parent: Some(pid),
                    files,
                } => ChatAction::Send {
                    ch: self.msg_home(ch, pid),
                    text,
                    parent: Some(pid),
                    files,
                },
                a => a,
            };
            match a {
                ChatAction::JoinHuddle(ch) => self.join_huddle(ch),
                ChatAction::Profile(id) => {
                    // in the thread's place
                    self.chat.profile = Some(id);
                    self.leave_thread();
                }
                ChatAction::Thread(id) => {
                    self.chat.profile = None;
                    // with the thread window open the thread shows in it
                    if let Some(ch) = self.chat.open {
                        self.show_thread(ch, Some(id));
                    } else {
                        self.chat.thread_open = Some(id);
                    }
                }
                ChatAction::CloseThread => {
                    crate::motion::leave_soon(egui::Id::new(THREAD_PANEL), vec2(28.0, 0.0));
                    self.chat.thread_open = None;
                    self.chat.thread_window = None;
                }
                ChatAction::ThreadWindow { ch, at } => {
                    if self.chat.thread_open.is_some() {
                        self.chat.thread_window = Some(ch);
                        self.chat.thread_window_at = at;
                    }
                }
                ChatAction::DockThread => {
                    // back beside its conversation
                    if let Some(ch) = self.chat.thread_window.take() {
                        self.section = Section::Chat;
                        self.chat.open = Some(ch);
                    }
                }
                ChatAction::React { ch, msg, emoji } => {
                    if let Some(c) = self.data.channels.iter_mut().find(|c| c.id == ch) {
                        if let Some(m) = find_msg(&mut c.messages, msg) {
                            if let Some(i) = m.reactions.iter().position(|r| r.emoji == emoji) {
                                let r = &mut m.reactions[i];
                                if let Some(j) = r.users.iter().position(|u| *u == me) {
                                    r.users.remove(j);
                                } else {
                                    r.users.push(me);
                                }
                                if r.users.is_empty() {
                                    m.reactions.remove(i);
                                }
                            } else {
                                m.reactions.push(Reaction {
                                    emoji,
                                    users: vec![me],
                                });
                            }
                            self.dirty = true;
                        }
                    }
                }
                ChatAction::OpenGoal(id) => {
                    self.section = Section::Goals;
                    self.goal.open = Some(id);
                }
                ChatAction::Forward { ch, msg } => {
                    self.modal = Some(Modal::Forward {
                        ch,
                        msg,
                        to: None,
                        note: String::new(),
                    });
                }
                ChatAction::Vote { ch, msg, option } => self.vote(ch, msg, option),
                ChatAction::ClosePoll { ch, msg, close } => self.close_poll(ch, msg, close),
                ChatAction::RemovePreview { ch, msg } => {
                    if let Some(m) = self
                        .data
                        .channels
                        .iter_mut()
                        .find(|c| c.id == ch)
                        .and_then(|c| find_msg(&mut c.messages, msg))
                    {
                        if m.author == me && m.preview.take().is_some() {
                            self.dirty = true;
                        }
                    }
                }
                ChatAction::Pin { ch, msg } => {
                    if let Some(c) = self.data.channels.iter_mut().find(|c| c.id == ch) {
                        if let Some(m) = c.messages.iter_mut().find(|m| m.id == msg) {
                            m.pinned = !m.pinned;
                            self.dirty = true;
                        }
                    }
                }
                ChatAction::SendPost {
                    ch,
                    title,
                    text,
                    files,
                } => {
                    self.chat.channel.to_bottom = true;
                    self.send_files(&files);
                    // the channel's box: the people picked from its @ list
                    let picked = std::mem::take(&mut self.chat.channel.picked);
                    let id = self.add_post(ch, title, "Announcement", text, files, &picked);
                    for p in std::mem::take(&mut self.chat.channel.coming) {
                        self.chat.following.push(super::FollowingFile {
                            ws: self.ws_file.clone(),
                            ch,
                            ids: vec![id],
                            p,
                        });
                    }
                }
                ChatAction::Save { ch, msg } => {
                    if let Some(c) = self.data.channels.iter_mut().find(|c| c.id == ch) {
                        if let Some(m) = find_msg(&mut c.messages, msg) {
                            m.saved = !m.saved;
                            self.dirty = true;
                        }
                    }
                }
                ChatAction::Task { ch, msg } => self.chat_to_task(ch, msg),
                ChatAction::Edit { ch, msg } => {
                    // (kept under the conversation shown; saving finds its copy)
                    let home = self.msg_home(ch, msg);
                    let text = self
                        .data
                        .channels
                        .iter_mut()
                        .find(|c| c.id == home)
                        .and_then(|c| find_msg(&mut c.messages, msg))
                        .filter(|m| m.author == me)
                        .map(|m| m.text.clone());
                    if let Some(text) = text {
                        self.chat.edit = Some((ch, msg, text));
                    }
                    self.chat.delete = None;
                }
                ChatAction::SaveEdit { ch, msg, text } => self.save_message_edit(ch, msg, text),
                ChatAction::CancelEdit => {
                    self.chat.edit = None;
                    self.chat.delete = None;
                }
                ChatAction::Delete { ch, msg } => self.delete_message(ch, msg),
                ChatAction::MarkUnread { ch, ts } => self.mark_unread(ch, ts),
                ChatAction::Remind { ch, msg, at } => self.remind_about_message(ch, msg, at),
                ChatAction::Copied => self.toast(tr("Copied")),
                ChatAction::OpenMedia { ch, msg, index } => {
                    // a picture that failed to load tries again right away
                    let file = self
                        .data
                        .channels
                        .iter()
                        .find(|c| c.id == ch)
                        .and_then(|c| {
                            c.messages
                                .iter()
                                .flat_map(|m| std::iter::once(m).chain(m.replies.iter()))
                                .find(|m| m.id == msg)
                        })
                        .and_then(|m| m.attachments.get(index))
                        .cloned();
                    // a plain file opens in the file preview (or is saved
                    // to Downloads when the app can't show it)
                    if let Some(a) = file.as_ref().filter(|a| !a.kind.is_visual()) {
                        self.open_file(a);
                    } else {
                        if let Some(f) = file.map(|a| a.file).filter(|f| {
                            matches!(self.files.state(f), Some(super::files::Transfer::Failed(_)))
                        }) {
                            self.files.retry(&f);
                        }
                        self.viewer = Some(super::files::Viewer::new(ch, msg, index));
                    }
                }
                ChatAction::Send {
                    ch,
                    text,
                    parent,
                    files,
                } => self.send_chat(ch, text, parent, files),
                ChatAction::NewChannel(name) => {
                    let id = self.data.new_id();
                    let name = name.trim().to_lowercase().replace(' ', "-");
                    let members = self.data.members.iter().map(|m| m.id).collect();
                    self.data.channels.push(Channel {
                        id,
                        name,
                        kind: ChannelKind::Channel,
                        topic: String::new(),
                        members,
                        messages: vec![],
                        last_read: now_ts(),
                        creator: me,
                        ..Default::default()
                    });
                    self.chat.open = Some(id);
                    self.leave_thread();
                    self.dirty = true;
                }
                ChatAction::Dm(uid) => {
                    let existing = self
                        .data
                        .channels
                        .iter()
                        .find(|c| {
                            c.kind == ChannelKind::Direct
                                && c.members.contains(&uid)
                                && c.members.contains(&me)
                                && !self.dm_duplicate(c)
                        })
                        .map(|c| c.id);
                    let id = match existing {
                        Some(id) => id,
                        None => {
                            let id = self.data.new_id();
                            self.data.channels.push(Channel {
                                id,
                                name: String::new(),
                                kind: ChannelKind::Direct,
                                topic: String::new(),
                                members: vec![me, uid],
                                messages: vec![],
                                last_read: now_ts(),
                                ..Default::default()
                            });
                            self.dirty = true;
                            id
                        }
                    };
                    self.chat.open = Some(id);
                    self.leave_thread();
                }
            }
        }
    }
}

/// Calls and huddles post a message whose text is kept in English, so every
/// device and the iPhone app read the same thing; it is put in the reader's
/// language where it is shown. Anything else is what the person wrote.
/// The red "New" line above the first message I hadn't read.
fn read_line(ui: &mut Ui, t: &Theme) {
    ui.add_space(2.0);
    let w = ui.available_width();
    let (r, resp) = ui.allocate_exact_size(vec2(w, 18.0), Sense::hover());
    name_it(&resp, "Read up to here");
    let g = ui
        .painter()
        .layout_no_wrap(tr("New").into(), FontId::proportional(11.0), t.danger);
    // the word in the middle, the line on both sides of it
    let half = g.size().x / 2.0 + 8.0;
    let s = Stroke::new(1.0_f32, t.danger);
    ui.painter()
        .hline(r.left()..=r.center().x - half, r.center().y, s);
    ui.painter()
        .hline(r.center().x + half..=r.right(), r.center().y, s);
    ui.painter()
        .galley(r.center() - g.size() / 2.0, g, t.danger);
}

/// "N new messages" in grey at the foot of the message list `list`, for
/// messages that came in below where it's scrolled to. True when clicked.
fn new_below(ui: &mut Ui, t: &Theme, list: Rect, n: usize) -> bool {
    let label = if n == 1 {
        tr("1 new message").to_string()
    } else {
        trf!("{} new messages", n)
    };
    let g = ui
        .painter()
        .layout_no_wrap(label, FontId::proportional(12.5), t.text2);
    let size = vec2(g.size().x + 42.0, 28.0);
    let r = Rect::from_center_size(
        pos2(list.center().x, list.bottom() - 10.0 - size.y / 2.0),
        size,
    );
    let resp = ui
        .interact(r, ui.id().with("new_below"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    name_it(&resp, "New messages");
    let p = ui.painter();
    p.rect_filled(
        r.translate(vec2(0.0, 1.0)).expand(1.0),
        15.0,
        Color32::from_black_alpha(14),
    );
    p.rect_filled(r, 14.0, t.card);
    if resp.hovered() {
        p.rect_filled(r, 14.0, t.hover);
    }
    p.rect_stroke(
        r,
        14.0,
        Stroke::new(1.0_f32, t.border),
        egui::StrokeKind::Inside,
    );
    p.galley(
        pos2(r.left() + 14.0, r.center().y - g.size().y / 2.0),
        g,
        t.text2,
    );
    // a small arrow down
    let c = pos2(r.right() - 17.0, r.center().y);
    let s = Stroke::new(1.4_f32, t.text2);
    p.line_segment([c + vec2(0.0, -4.5), c + vec2(0.0, 4.0)], s);
    p.line_segment([c + vec2(-3.5, 0.5), c + vec2(0.0, 4.0)], s);
    p.line_segment([c + vec2(3.5, 0.5), c + vec2(0.0, 4.0)], s);
    resp.clicked()
}

/// The title the app gives a post sent without one. It is stored in English
/// like typed text, so it is put in the reader's language where it is shown.
pub(super) const DEFAULT_POST_TITLE: &str = "Update";

/// A post sent as an announcement: the box's Post tab, the iPhone's post,
/// or a post from before types were kept (the Posts page counts those as
/// announcements too).
pub(super) fn is_announcement(m: &Message) -> bool {
    m.post_title.is_some() && (m.post_type.is_empty() || m.post_type == "Announcement")
}

/// Who a message is shown under, for running messages one after another
/// together: its author, or a bot as itself. A bot posts for someone (its
/// author) but isn't them, so their own message right after a bot's starts
/// a new run, and the other way round. (Member ids stay far below the top
/// bit.)
fn run_key(m: &Message) -> u64 {
    const BOT: u64 = 1 << 63;
    match &m.bot {
        _ if m.workboard_bot => BOT,
        Some(name) => BOT | wb_sync::fnv(name.as_bytes()) >> 1,
        None => m.author,
    }
}

/// What an announcement says in one line: its title, else its text's
/// first line (without its marks: "# Plan" shows as "Plan").
fn announcement_line(m: &Message) -> String {
    match typed_post_title(m) {
        Some(t) => t.to_string(),
        None => super::chatfmt::plain(&m.text)
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .map(String::from)
            .unwrap_or_else(|| tr(DEFAULT_POST_TITLE).to_string()),
    }
}

/// A post's title as someone wrote it: not blank and not the app's own
/// default title (which nobody wrote, so isn't searched or matched).
pub(super) fn typed_post_title(m: &Message) -> Option<&str> {
    m.post_title
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty() && *t != DEFAULT_POST_TITLE)
}

/// A post's title as shown: the app's own default title in the reader's
/// language, anything typed as it was typed. A post that came without a
/// title (the iPhone app used to send none with text only) shows the
/// default title too.
pub(super) fn shown_post_title(m: &Message) -> Option<String> {
    m.post_title.as_deref().map(|t| match t.trim() {
        "" | DEFAULT_POST_TITLE => tr(DEFAULT_POST_TITLE).to_string(),
        _ => t.to_string(),
    })
}

/// The `event` of the message the server posts while it writes meeting
/// notes from a huddle's recording (server/src/notes.rs `WRITING_EVENT`);
/// it goes when that message becomes the notes.
pub(super) const WRITING_NOTES: &str = "writing_notes";

/// The server's "Writing the meeting notes" message (shown turning).
pub(super) fn writing_notes(m: &Message) -> bool {
    m.event.as_deref() == Some(WRITING_NOTES)
}

pub(super) fn shown_text(m: &Message) -> String {
    shown_text_ref(m).to_string()
}

/// `shown_text` without a copy of the text.
pub(super) fn shown_text_ref(m: &Message) -> &str {
    match m.text.as_str() {
        t @ ("Started a call" | "Started a huddle") if m.call.is_some() => tr(t),
        // what the server posted for someone who joined (server/src/joins.rs)
        t @ ("Joined the workspace." | "Hi! I just joined the workspace.")
            if m.event.as_deref() == Some("joined") =>
        {
            tr(t)
        }
        t => t,
    }
}

/// A 16 pt line icon in a row of text (before "Saved", "Pinned").
fn small_icon(ui: &mut Ui, kind: Icon, color: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
    line_icon(ui.painter(), kind, r.center(), color);
}

/// The tallest a message box grows; a longer message scrolls inside it, so
/// the box never pushes the conversation and its own buttons off the window.
pub(super) const COMPOSER_MAX_H: f32 = 200.0;

/// A message box that grows with its text up to `COMPOSER_MAX_H`, then scrolls.
fn capped<R>(ui: &mut Ui, id: egui::Id, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::ScrollArea::vertical()
        .id_salt(id.with("cap"))
        .max_height(COMPOSER_MAX_H)
        .auto_shrink([false, true])
        .show(ui, add)
        .inner
}

/// How tall the message box and what's under it were last frame, so the
/// list above leaves exactly that much room.
fn composer_seen(ui: &Ui, key: impl std::hash::Hash) -> f32 {
    ui.ctx()
        .data(|d| d.get_temp::<f32>(egui::Id::new(key)))
        .unwrap_or(0.0)
}

fn composer_took(ui: &Ui, key: impl std::hash::Hash, top: f32) {
    let id = egui::Id::new(key);
    let h = ui.cursor().top() - top + ui.spacing().item_spacing.y;
    let before = ui.ctx().data(|d| d.get_temp::<f32>(id));
    if before.map_or(true, |b| (b - h).abs() > 0.5) {
        ui.ctx().data_mut(|d| d.insert_temp(id, h));
        ui.ctx().request_repaint();
    }
}

/// The box over where files dragged in from Finder will go when let go.
fn drop_hint(ctx: &egui::Context, t: &Theme, r: Rect, label: &str) {
    let p = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::new("drop_hint"),
    ));
    p.rect_filled(r.shrink(8.0), 12.0, t.primary.gamma_multiply(0.12));
    p.rect_stroke(
        r.shrink(8.0),
        12.0,
        Stroke::new(2.0_f32, t.primary),
        egui::StrokeKind::Inside,
    );
    p.text(
        r.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(18.0),
        t.text,
    );
}

/// Where the "@name" being typed at the end of `text` starts, and the
/// letters typed after its "@" (see `mention_word`): a name picked from the
/// @ list replaces them.
pub(super) fn trailing_mention(text: &str) -> Option<(usize, &str)> {
    super::mention_word(text).map(|w| (text.len() - w.len() - 1, w))
}

/// Where the cursor of text box `id` is in `text`, as a byte index (the
/// end when the box never had it).
pub(super) fn cursor_byte(ctx: &egui::Context, id: egui::Id, text: &str) -> usize {
    let n = text.chars().count();
    let c = egui::TextEdit::load_state(ctx, id)
        .and_then(|st| st.cursor.char_range())
        .map_or(n, |r| r.primary.index.min(n));
    text.char_indices().nth(c).map_or(text.len(), |(b, _)| b)
}

/// The "@name" being typed just before the cursor of text box `id`, so an
/// "@" put in front of words already written starts one too: where its "@"
/// is in `text` and the letters between it and the cursor.
pub(super) fn mention_at_cursor<'a>(
    ctx: &egui::Context,
    id: egui::Id,
    text: &'a str,
) -> Option<(usize, &'a str)> {
    trailing_mention(&text[..cursor_byte(ctx, id, text)])
}

/// Puts `pick` (an "@name " from an @ list) in `text` at the cursor of box
/// `id`, in place of the "@" and the letters typed after it there; the
/// words after the cursor stay. The box gets the keyboard back with the
/// cursor after the name.
pub(super) fn put_mention(ctx: &egui::Context, id: egui::Id, text: &mut String, pick: &str) {
    let end = cursor_byte(ctx, id, text);
    let start = trailing_mention(&text[..end]).map_or(end, |(at, _)| at);
    let caret = put_mention_at(text, start, end, pick);
    let mut st = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
    st.cursor.set_char_range(Some(egui::text::CCursorRange::one(
        egui::text::CCursor::new(text[..caret].chars().count()),
    )));
    st.store(ctx, id);
    ctx.memory_mut(|m| m.request_focus(id));
}

/// `pick` in place of `text[start..end]`, starting a word of its own and
/// with one space after it; where the cursor goes after it (a byte index).
pub(super) fn put_mention_at(text: &mut String, start: usize, end: usize, pick: &str) -> usize {
    let mut pick = pick.trim_end().to_string();
    if start > 0 && !text[..start].ends_with(char::is_whitespace) {
        pick.insert(0, ' ');
    }
    // a space already after the cursor is not doubled
    let spaced = text[end..].starts_with(char::is_whitespace);
    if !spaced {
        pick.push(' ');
    }
    text.replace_range(start..end, &pick);
    start + pick.len() + if spaced { 1 } else { 0 }
}

/// The @ list `list` of a text box whose text just changed, following what
/// is typed at its cursor (`typed`: the letters after an "@" there): an "@"
/// starting a word opens it, and it shuts once no name is being typed there
/// any more (a space after it), so Enter sends again.
pub(super) fn mention_list_follows(ui: &Ui, list: egui::Id, typed: Option<&str>) {
    match typed {
        Some("") => ui.memory_mut(|m| m.open_popup(list)),
        None if ui.memory(|m| m.is_popup_open(list)) => close_popup(ui),
        _ => {}
    }
}

/// `people` narrowed to the names starting with `query`, as the task
/// comments' @ list does.
pub(super) fn mention_matches(people: Vec<Member>, query: &str) -> Vec<Member> {
    let q = query.to_lowercase();
    people
        .into_iter()
        .filter(|m| m.any_name(|n| n.to_lowercase().starts_with(&q)))
        .collect()
}

/// Where the @mentions are in `text` (byte ranges, the @ included): "@"
/// and one of `names`, even one with spaces. An "@" before words that name
/// no one is no mention and is not marked.
pub(super) fn mention_spans(text: &str, names: &[String]) -> Vec<(usize, usize)> {
    let mut out = vec![];
    let mut i = 0;
    while i < text.len() {
        let rest = &text[i..];
        if rest.starts_with('@') && (i == 0 || text[..i].ends_with(char::is_whitespace)) {
            let after = &rest[1..];
            if let Some(len) = wb_sync::mentions::name_at(after, names.iter().map(String::as_str)) {
                out.push((i, i + 1 + len));
                i += 1 + len;
                continue;
            }
        }
        i += rest.chars().next().map_or(1, char::len_utf8);
    }
    out
}

/// A text box's layouter: the text as typed, with each @mention in the
/// tint it gets once sent, so the writer sees who it reaches. Font and
/// colour are the box's own defaults.
pub(super) fn mention_layout(
    ui: &Ui,
    text: &str,
    wrap: f32,
    names: &[String],
    t: &Theme,
) -> std::sync::Arc<egui::Galley> {
    let font = egui::FontSelection::default().resolve(ui.style());
    let color = ui
        .visuals()
        .override_text_color
        .unwrap_or_else(|| ui.visuals().widgets.inactive.text_color());
    let plain = egui::TextFormat::simple(font, color);
    let (fg, bg) = t.mention();
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = wrap;
    let mut at = 0;
    for (a, b) in mention_spans(text, names) {
        if at < a {
            job.append(&text[at..a], 0.0, plain.clone());
        }
        let tint = egui::TextFormat {
            color: fg,
            background: bg,
            ..plain.clone()
        };
        job.append(&text[a..b], 0.0, tint);
        at = b;
    }
    if at < text.len() || job.sections.is_empty() {
        job.append(&text[at..], 0.0, plain);
    }
    ui.fonts(|f| f.layout_job(job))
}

/// The tabs over a channel when I haven't changed them.
pub(super) const CHANNEL_TABS: [&str; 4] = ["Channel", "List", "Board", "Calendar"];

impl App {
    /// The tabs over this channel in my order: "Channel" and view names.
    pub(super) fn channel_tabs(&self, cid: u64) -> Vec<String> {
        match self.data.extra.channel_tabs.get(&cid) {
            Some(v) => v.clone(),
            None => CHANNEL_TABS.iter().map(|s| s.to_string()).collect(),
        }
    }

    /// Keeps a new order (or set) of this channel's tabs; the default one is
    /// not written down.
    pub(super) fn set_channel_tabs(&mut self, cid: u64, tabs: Vec<String>) {
        if tabs == CHANNEL_TABS {
            self.data.extra.channel_tabs.remove(&cid);
        } else {
            self.data.extra.channel_tabs.insert(cid, tabs);
        }
        self.dirty = true;
    }
}

/// Where the tab dragged from `from` lands with the mouse at `p`: its place
/// in the row once it is taken out and put back. The tabs can wrap onto more
/// rows; above or below them the mouse counts as on the nearest row.
pub(super) fn tab_drop_place(rects: &[Rect], from: usize, p: egui::Pos2) -> usize {
    let (Some(first), Some(last)) = (rects.first(), rects.last()) else {
        return from;
    };
    let y = p.y.clamp(first.top() + 1.0, last.bottom() - 1.0);
    rects
        .iter()
        .enumerate()
        .filter(|(i, r)| *i != from && (y > r.bottom() || (y >= r.top() && p.x > r.center().x)))
        .count()
}

/// What a message with only attachments shows in a one-line list.
fn attachments_line(atts: &[Attachment]) -> String {
    if atts.iter().any(|a| a.kind == MediaKind::Audio) {
        tr("Voice message").to_string()
    } else if atts.iter().any(|a| a.kind == MediaKind::File) {
        tr("File").to_string()
    } else {
        tr("Picture or video").to_string()
    }
}

/// A draft's line in Drafts: its first line, or what's attached when it
/// has no text.
fn draft_line(d: &ChatDraft) -> String {
    let first = d.text.lines().next().unwrap_or("").trim();
    if first.is_empty() && !d.files.is_empty() {
        attachments_line(&d.files)
    } else {
        truncate(first, 80)
    }
}
