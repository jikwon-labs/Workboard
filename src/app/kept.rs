// What views work out from the workspace on every frame (unread counts,
// which direct messages are copies of each other), kept until the workspace
// changes. Kept under the Inbox's key (`nav::InboxKey`: `data_changed`, plus
// counts as a check for a change that didn't say so) and, for what depends on
// reading, a fingerprint of the read marks.

use super::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// The read marks unread counts depend on: every channel's `last_read` and
/// the ids kept as seen (`chat_seen`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct SeenKey(u64);

/// Direct messages with the same people and the unread messages of each
/// channel, worked out once for all channels.
#[derive(Default)]
pub(super) struct ChatIndex {
    /// Where each channel is in `data.channels`, by id.
    at: HashMap<u64, usize>,
    /// A direct message's copies (see `App::conversation`), as places in
    /// `data.channels`: itself first. Only for direct messages that show.
    copies: HashMap<u64, Vec<usize>>,
    /// Second copies of a direct message (`App::dm_duplicate`).
    duplicate: HashSet<u64>,
    /// The copy that shows, for each direct message (`App::dm_primary`).
    primary: HashMap<u64, u64>,
    /// Messages from others not seen, by channel (`App::unread_here`).
    unread: HashMap<u64, usize>,
    /// The unread messages of each channel (not direct messages) that the
    /// Inbox badge doesn't count already (`App::loud_unread`).
    beyond_inbox: HashMap<u64, usize>,
    /// The newest message or reply, by channel (`chat::newest_ts`).
    newest: HashMap<u64, i64>,
    /// The newest message (replies left out), by channel.
    newest_msg: HashMap<u64, i64>,
}

/// A message's text worked out for showing (`App::message_text`): its
/// formatting, where the mentions and links are, and where the text is cut
/// into differently drawn pieces (byte offsets, with their char offsets).
pub(super) struct ShownText {
    pub r: super::chatfmt::Rich,
    pub mentions: Vec<(usize, usize)>,
    pub links: Vec<(usize, usize, String)>,
    pub cuts: Vec<usize>,
    pub cut_chars: HashMap<usize, usize>,
    /// When workboard:// links in it show the names of what they point to:
    /// the workspace's change counts (`data_gen`, `docs_gen`) those names
    /// were read at, so a rename shows once it happens.
    pub named_at: Option<(u64, u64)>,
}

/// Texts kept at most; past this they're all worked out again.
const TEXTS_KEPT: usize = 4000;

/// What `App::filtered` depends on besides the tasks themselves.
#[derive(Clone, PartialEq)]
pub(super) struct FilteredKey {
    /// The workspace's change count: every change to a task leaves the
    /// workspace to be saved (`dirty`), which counts up at the end of that
    /// pass (and a change taken in from the team does too). Nothing is kept
    /// or used while a change waits.
    pub gen: u64,
    pub tasks: usize,
    pub me: u64,
    pub loc: Location,
    pub search: String,
    pub me_mode: bool,
    pub assignee: Option<u64>,
    pub show_closed: bool,
    pub filter: parity::TaskFilter,
    pub sort: (SortBy, bool),
    /// Today, and the minute: what's overdue changes with the time.
    pub minute: i64,
}

#[derive(Default)]
pub(super) struct Kept {
    /// Inside a pass of `ui_frame`: its number plus one; 0 outside, when
    /// nothing is remembered from one call to the next.
    pass: Cell<u64>,
    /// Texts worked out now are not kept (`App::without_keeping`).
    no_keep: Cell<bool>,
    seen: Cell<Option<(u64, u64, SeenKey)>>,
    chat: RefCell<Option<(nav::InboxKey, SeenKey, Rc<ChatIndex>)>>,
    /// The names an @ can stand for (`App::mention_names`).
    names: RefCell<Option<(nav::InboxKey, Rc<Vec<String>>)>>,
    /// Everyone's names as a task comment can @mention them, longest first
    /// (`App::kept_people_names`).
    people_names: RefCell<Option<(nav::InboxKey, Rc<Vec<String>>)>>,
    /// Message texts as shown, for the names they were worked out with.
    texts: RefCell<(Rc<Vec<String>>, HashMap<String, Rc<ShownText>>)>,
    /// The open conversation's messages in time order: (key, the copies'
    /// places in `data.channels`, (copy, message) places).
    order: RefCell<Option<(nav::InboxKey, Vec<usize>, Rc<Vec<(usize, usize)>>)>>,
    /// The open conversation's first unread message (`App::first_unread`):
    /// (its messages in order, the read marks, the message).
    #[allow(clippy::type_complexity)]
    first_unread: RefCell<Option<(Rc<Vec<(usize, usize)>>, SeenKey, Option<u64>)>>,
    /// The open conversation's messages its find box and panel let through:
    /// (key, conversation, what's in the find box, panel, places).
    #[allow(clippy::type_complexity)]
    /// The search palette's results and archived count for a query:
    /// (key, query, kind, rows, archived).
    #[allow(clippy::type_complexity)]
    search: RefCell<
        Option<(
            (nav::InboxKey, u64),
            String,
            u8,
            Rc<Vec<more::SearchRow>>,
            usize,
        )>,
    >,
    /// `App::filtered`'s tasks for the last few keys: views ask for the
    /// same tasks with closed ones shown and hidden in one pass (Board's
    /// hidden counts, an empty List's), which took turns pushing each other
    /// out when only one was kept.
    pub(super) filtered: RefCell<Vec<(FilteredKey, Rc<Vec<u64>>)>>,
    /// The Board's closed tasks by status (`App::hidden_closed`), for the
    /// key of the tasks shown with closed ones.
    #[allow(clippy::type_complexity)]
    pub(super) board_hidden: RefCell<Option<(FilteredKey, Rc<HashMap<String, usize>>)>>,
    /// The open task's feed (`App::feed_index`), by task.
    pub(super) feed: RefCell<Option<(u64, Rc<comments::FeedIndex>)>>,
    /// The open dashboard's numbers (`App::dash_stats`).
    pub(super) dash: RefCell<Option<(pages::DashKey, Rc<pages::DashStats>)>>,
    /// `App::groups` for the last few keys.
    pub(super) groups: RefCell<Vec<(GroupsKey, Rc<Vec<Group>>)>>,
    /// The Table's rows in the order of a clicked column: ((change, column,
    /// descending, the time for Tracked), the rows unsorted, sorted).
    #[allow(clippy::type_complexity)]
    pub(super) table: RefCell<Option<((u64, TableCol, bool, i64), Vec<u64>, Vec<u64>)>>,
    /// Open top-level tasks by list, for the sidebar: ((change, tasks),
    /// counts), kept like `filtered`.
    #[allow(clippy::type_complexity)]
    /// Every tag in use (`App::all_tags`): (change, tasks, tags, them).
    #[allow(clippy::type_complexity)]
    pub(super) tags: RefCell<Option<((u64, usize, usize), Vec<String>)>>,
    pub(super) open_counts: RefCell<Option<((u64, usize), Rc<HashMap<u64, usize>>)>>,
    pub(super) matching: RefCell<
        Option<(
            nav::InboxKey,
            u64,
            String,
            chat::ChannelPanel,
            Rc<chat::Found>,
        )>,
    >,
}

impl Kept {
    /// The messages' texts are worked out again when next asked for.
    pub(super) fn forget_texts(&self) {
        self.texts.borrow_mut().1.clear();
    }

    pub(super) fn start_pass(&self, nr: u64) {
        self.pass.set(nr.wrapping_add(1));
    }

    pub(super) fn end_pass(&self) {
        self.pass.set(0);
    }

    /// The read marks changed (`App::mark_read`): worked out again even in
    /// the same pass.
    pub(super) fn forget_seen(&self) {
        self.seen.set(None);
    }

    /// The pass this is in, if it's in one.
    pub(super) fn pass(&self) -> Option<u64> {
        Some(self.pass.get()).filter(|p| *p != 0)
    }
}

/// Mixes the bits of `x` well (splitmix64's finish).
fn mix(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

/// A number that changes when any read mark does: every channel's
/// `last_read` (in order) and each channel's ids kept as seen (in any
/// order: the map's order isn't fixed), with who I am.
pub(super) fn read_marks_key(d: &Data) -> u64 {
    let mut h = mix(d.me ^ 0x5eed);
    for c in &d.channels {
        h = mix(h ^ c.id).wrapping_add(c.last_read as u64);
    }
    let mut seen = 0u64;
    for (id, s) in &d.extra.chat_seen {
        let (mut sum, mut xor) = (0u64, 0u64);
        for &m in &s.ids {
            sum = sum.wrapping_add(m.wrapping_mul(0x9e37_79b9_7f4a_7c15));
            xor ^= m;
        }
        let one = mix(mix(mix(*id) ^ s.floor as u64) ^ sum) ^ mix(xor ^ s.ids.len() as u64);
        seen = seen.wrapping_add(one);
    }
    mix(h ^ seen)
}

/// Members of a direct message, sorted, as `chat::dm_people` has them.
fn people(c: &Channel) -> Vec<u64> {
    let mut v = c.members.clone();
    v.sort_unstable();
    v.dedup();
    v
}

impl App {
    /// The read marks as one number, worked out once a pass: cheaply (no
    /// copy or sort of the marks, no slow hash), as it is asked for on
    /// every frame and the marks change from many places (reading here,
    /// marks taken in from the team).
    pub(super) fn seen_key(&self) -> SeenKey {
        let pass = self.kept.pass();
        let gen = self.data_gen.get();
        if let (Some(p), Some((kp, kg, k))) = (pass, self.kept.seen.get()) {
            if p == kp && gen == kg {
                return k;
            }
        }
        let k = SeenKey(read_marks_key(&self.data));
        if let Some(p) = pass {
            self.kept.seen.set(Some((p, gen, k)));
        }
        k
    }

    /// The chat index for the workspace as it is; none while a change is
    /// waiting to be taken in (`dirty`), when everything is worked out the
    /// slow way.
    pub(super) fn chat_index(&self) -> Option<Rc<ChatIndex>> {
        let key = self.inbox_key()?;
        let seen = self.seen_key();
        if let Some((k, s, ix)) = &*self.kept.chat.borrow() {
            if *k == key && *s == seen {
                return Some(ix.clone());
            }
        }
        let ix = Rc::new(self.build_chat_index());
        *self.kept.chat.borrow_mut() = Some((key, seen, ix.clone()));
        Some(ix)
    }

    fn build_chat_index(&self) -> ChatIndex {
        let chans = &self.data.channels;
        let mut ix = ChatIndex::default();
        let mut groups: HashMap<Vec<u64>, Vec<usize>> = HashMap::new();
        for (i, c) in chans.iter().enumerate() {
            ix.at.insert(c.id, i);
            ix.unread.insert(
                c.id,
                c.messages.iter().filter(|m| self.is_unread(c, m)).count(),
            );
            ix.newest.insert(c.id, chat::newest_ts(c));
            ix.newest_msg
                .insert(c.id, c.messages.iter().map(|m| m.ts).max().unwrap_or(0));
            if c.kind == ChannelKind::Direct {
                groups.entry(people(c)).or_default().push(i);
            }
        }
        // the Inbox is looked through only when a channel has something unread
        let mut waiting = None;
        for c in chans {
            if c.kind == ChannelKind::Channel && ix.unread.get(&c.id).is_some_and(|n| *n > 0) {
                let waiting = waiting.get_or_insert_with(|| self.waiting_messages());
                ix.beyond_inbox
                    .insert(c.id, self.count_beyond_inbox(c, waiting));
            }
        }
        for g in groups.values() {
            // the one that shows: one with messages, then the older
            let shown = *g
                .iter()
                .min_by_key(|&&i| (chans[i].messages.is_empty(), chans[i].id))
                .expect("a group has a channel");
            for &i in g {
                let c = &chans[i];
                ix.primary.insert(c.id, chans[shown].id);
                // a duplicate: some other copy ranks before it
                let dup = g.iter().any(|&j| {
                    j != i
                        && (chans[j].messages.is_empty(), chans[j].id)
                            < (c.messages.is_empty(), c.id)
                });
                if dup {
                    ix.duplicate.insert(c.id);
                } else {
                    let mut v = vec![i];
                    v.extend(g.iter().copied().filter(|&j| j != i));
                    ix.copies.insert(c.id, v);
                }
            }
        }
        ix
    }

    /// The messages the Inbox badge counts, as (channel, message): unread
    /// @mentions. Replies in threads are left out.
    fn waiting_messages(&self) -> HashSet<(u64, u64)> {
        let mut out = HashSet::new();
        self.each_waiting_row(|i| {
            if let nav::InboxSrc::Chat {
                ch,
                msg,
                thread: None,
            } = i.src
            {
                out.insert((ch, msg));
            }
        });
        out
    }

    /// Unread messages of channel `c` that aren't in `waiting`. The
    /// channel's copy of a thread reply isn't counted, as it isn't
    /// announced: the reply itself is.
    fn count_beyond_inbox(&self, c: &Channel, waiting: &HashSet<(u64, u64)>) -> usize {
        c.messages
            .iter()
            .filter(|m| {
                m.thread_of.is_none() && !waiting.contains(&(c.id, m.id)) && self.is_unread(c, m)
            })
            .count()
    }

    /// Unread messages of the channels set to notify about every message,
    /// for the Dock's number: each was announced like a direct message. An
    /// @mention that waits in the Inbox is left to the Inbox badge, so it
    /// counts once. None with "Unread chat count" off, as in the sidebar.
    pub(super) fn loud_unread(&self) -> usize {
        let n = &self.data.extra.notify;
        if !n.chat {
            return 0;
        }
        let loud: Vec<&Channel> = self
            .data
            .channels
            .iter()
            .filter(|c| c.kind == ChannelKind::Channel && n.channel_mode(c.id) == "all")
            .filter(|c| self.can_see(c) && self.unread_here(c) > 0 && !self.reading_now(c))
            .collect();
        if loud.is_empty() {
            return 0;
        }
        match self.chat_index() {
            Some(ix) => loud.iter().filter_map(|c| ix.beyond_inbox.get(&c.id)).sum(),
            None => {
                let waiting = self.waiting_messages();
                loud.iter()
                    .map(|c| self.count_beyond_inbox(c, &waiting))
                    .sum()
            }
        }
    }

    /// `c` is the channel at its place in `data.channels` (not a copy),
    /// with the index that says so.
    fn indexed(&self, c: &Channel) -> Option<Rc<ChatIndex>> {
        let ix = self.chat_index()?;
        let i = *ix.at.get(&c.id)?;
        std::ptr::eq(self.data.channels.get(i)?, c).then_some(ix)
    }

    /// `unread_here` from the index; none when it can't say.
    pub(super) fn kept_unread_here(&self, c: &Channel) -> Option<usize> {
        self.indexed(c)?.unread.get(&c.id).copied()
    }

    /// `chat::newest_ts` from the index; none when it can't say.
    pub(super) fn kept_newest_ts(&self, c: &Channel) -> Option<i64> {
        self.indexed(c)?.newest.get(&c.id).copied()
    }

    /// The time of the newest message in `c` (replies left out, 0 with
    /// none) from the index; none when it can't say.
    pub(super) fn kept_newest_msg_ts(&self, c: &Channel) -> Option<i64> {
        self.indexed(c)?.newest_msg.get(&c.id).copied()
    }

    /// `dm_duplicate` from the index; none when it can't say.
    pub(super) fn kept_dm_duplicate(&self, c: &Channel) -> Option<bool> {
        Some(self.indexed(c)?.duplicate.contains(&c.id))
    }

    /// `dm_primary` from the index; none when it can't say.
    pub(super) fn kept_dm_primary(&self, c: &Channel) -> Option<u64> {
        self.indexed(c)?.primary.get(&c.id).copied()
    }

    /// `conversation` from the index, for a direct message that shows;
    /// none when it can't say.
    pub(super) fn kept_conversation<'a>(&'a self, c: &'a Channel) -> Option<Vec<&'a Channel>> {
        let ix = self.indexed(c)?;
        let v = ix.copies.get(&c.id)?;
        v.iter()
            .map(|&i| self.data.channels.get(i))
            .collect::<Option<Vec<_>>>()
    }

    /// `mention_names`, kept until the workspace changes.
    pub(super) fn kept_mention_names(&self) -> Rc<Vec<String>> {
        let key = self.inbox_key();
        if let (Some(k), Some((kept, names))) = (key, &*self.kept.names.borrow()) {
            if k == *kept {
                return names.clone();
            }
        }
        let names = Rc::new(self.mention_names());
        if let Some(k) = key {
            *self.kept.names.borrow_mut() = Some((k, names.clone()));
        }
        names
    }

    /// `people_names`, longest first (so "@Ann Lee" is found before
    /// "@Ann"), kept until the workspace changes: the task window and its
    /// comments ask on every frame.
    pub(super) fn kept_people_names(&self) -> Rc<Vec<String>> {
        let key = self.inbox_key();
        if let (Some(k), Some((kept, names))) = (key, &*self.kept.people_names.borrow()) {
            if k == *kept {
                return names.clone();
            }
        }
        let mut names = self.people_names();
        names.sort_by_key(|n| std::cmp::Reverse(n.len()));
        let names = Rc::new(names);
        if let Some(k) = key {
            *self.kept.people_names.borrow_mut() = Some((k, names.clone()));
        }
        names
    }

    /// The workspace's change counts the names links show depend on.
    fn names_gen(&self) -> (u64, u64) {
        (self.data_gen.get(), self.docs_gen.get())
    }

    /// A message's text as shown (see `message_text`), worked out once for
    /// the names an @ can stand for.
    pub(super) fn shown_text(&self, src: &str) -> Rc<ShownText> {
        let names = self.kept_mention_names();
        {
            let mut kept = self.kept.texts.borrow_mut();
            if *kept.0 != *names || kept.1.len() > TEXTS_KEPT {
                *kept = (names.clone(), HashMap::new());
            }
            if let Some(s) = kept.1.get(src) {
                if s.named_at.is_none_or(|g| g == self.names_gen()) {
                    return s.clone();
                }
            }
        }
        let mut r = super::chatfmt::rich(src);
        let mut links = r.links.clone();
        // a link to a place here typed as is shows the name of what it
        // points to (a web one is among the links already)
        let mut named = vec![];
        for l in super::nav::find_links(&r.text) {
            let over = links.iter().find(|x| x.0 < l.1 && l.0 < x.1);
            if over.is_some_and(|x| (x.0, x.1) != (l.0, l.1) || x.2 != l.2) {
                continue;
            }
            let there = over.is_some();
            if let Some(name) = super::nav::parse_link(&l.2).and_then(|k| self.link_title(k)) {
                named.push((l.0, l.1, name));
            }
            if !there {
                links.push(l);
            }
        }
        links.sort_by_key(|l| l.0);
        named.sort_by_key(|l| l.0);
        let named_at = (!named.is_empty()).then(|| self.names_gen());
        swap_text(&mut r, &mut links, &named);
        let mentions = chat::mention_spans(&r.text, &names);
        let mut cuts: Vec<usize> = vec![0, r.text.len()];
        for (a, b, _) in &r.runs {
            cuts.extend([*a, *b]);
        }
        for (a, b) in &mentions {
            cuts.extend([*a, *b]);
        }
        cuts.sort_unstable();
        cuts.dedup();
        let mut cut_chars = HashMap::new();
        let (mut byte, mut chars) = (0, 0);
        for &c in &cuts {
            chars += r.text.get(byte..c).map_or(0, |s| s.chars().count());
            byte = c;
            cut_chars.insert(c, chars);
        }
        let s = Rc::new(ShownText {
            r,
            mentions,
            links,
            cuts,
            cut_chars,
            named_at,
        });
        if !self.kept.no_keep.get() {
            self.kept
                .texts
                .borrow_mut()
                .1
                .insert(src.to_string(), s.clone());
        }
        s
    }

    /// Runs `f` with the message texts it works out (`shown_text`) left
    /// out of what is kept: for texts asked for once (every message a find
    /// box looks in, an answer still coming in), which would otherwise fill
    /// the room and push out the ones on screen.
    pub(super) fn without_keeping<R>(&self, f: impl FnOnce() -> R) -> R {
        let was = self.kept.no_keep.replace(true);
        let r = f();
        self.kept.no_keep.set(was);
        r
    }

    /// Where the open conversation's messages are (`copies` are their
    /// channels' places), in time order.
    pub(super) fn message_order(&self, copies: &[usize]) -> Rc<Vec<(usize, usize)>> {
        let key = self.inbox_key();
        if let (Some(k), Some((kept, c, at))) = (key, &*self.kept.order.borrow()) {
            if k == *kept && c == copies {
                return at.clone();
            }
        }
        let chans = &self.data.channels;
        let mut at: Vec<(usize, usize)> = copies
            .iter()
            .flat_map(|&c| (0..chans[c].messages.len()).map(move |m| (c, m)))
            .collect();
        at.sort_by_key(|&(c, m)| chans[c].messages[m].ts);
        let at = Rc::new(at);
        if let Some(k) = key {
            *self.kept.order.borrow_mut() = Some((k, copies.to_vec(), at.clone()));
        }
        at
    }

    /// The first unread message among `at` (the open conversation's
    /// messages in order, from `message_order`), kept until they or the
    /// read marks change: the red line looks for it on every frame.
    pub(super) fn first_unread(&self, at: &Rc<Vec<(usize, usize)>>) -> Option<u64> {
        let seen = self.seen_key();
        if let Some((a, s, first)) = &*self.kept.first_unread.borrow() {
            if Rc::ptr_eq(a, at) && *s == seen {
                return *first;
            }
        }
        let first = at.iter().find_map(|&(c, m)| {
            let ch = &self.data.channels[c];
            let msg = &ch.messages[m];
            self.is_unread(ch, msg).then_some(msg.id)
        });
        *self.kept.first_unread.borrow_mut() = Some((at.clone(), seen, first));
        first
    }

    /// The search palette's results (`search_rows`) and how many archived
    /// matches it leaves out (`archived_matches`), worked out again only
    /// when the query, its kind or the workspace change: the palette asks
    /// on every frame it is open. An empty query lists recent things, which
    /// aren't kept.
    pub(super) fn kept_search(&self, q: &str, kind: u8) -> (Rc<Vec<more::SearchRow>>, usize) {
        // (docs are searched too: typing in one changes only `docs_gen`)
        let key = self
            .inbox_key()
            .filter(|_| !q.trim().is_empty())
            .map(|k| (k, self.docs_gen.get()));
        if let (Some(k), Some((kk, kq, kind2, rows, arch))) = (key, &*self.kept.search.borrow()) {
            if k == *kk && kq == q && *kind2 == kind {
                return (rows.clone(), *arch);
            }
        }
        let rows = Rc::new(self.search_rows(q, kind));
        let arch = self.archived_matches(q, kind);
        if let Some(k) = key {
            *self.kept.search.borrow_mut() = Some((k, q.to_string(), kind, rows.clone(), arch));
        }
        (rows, arch)
    }
}

/// Puts the words of `swap` (character ranges of `r`'s text, in order, not
/// overlapping) in place of what those ranges hold, moving `r`'s runs (byte
/// ranges) and its links and `links` (character ranges) to match.
pub(super) fn swap_text(
    r: &mut super::chatfmt::Rich,
    links: &mut [(usize, usize, String)],
    swap: &[(usize, usize, String)],
) {
    // the last first, so the places before it stay where they are
    for (cs, ce, new) in swap.iter().rev() {
        let byte = |c: usize| r.text.char_indices().nth(c).map_or(r.text.len(), |x| x.0);
        let (bs, be) = (byte(*cs), byte(*ce));
        let (nb, nc) = (new.len(), new.chars().count());
        r.text.replace_range(bs..be, new);
        // a place before the swapped words stays, one after moves by the
        // change in length, one inside goes to the near end of the new words
        let at = |p: usize, a: usize, b: usize, n: usize, end: bool| {
            if p <= a {
                p
            } else if p >= b {
                p - (b - a) + n
            } else if end {
                a + n
            } else {
                a
            }
        };
        for run in r.runs.iter_mut() {
            run.0 = at(run.0, bs, be, nb, false);
            run.1 = at(run.1, bs, be, nb, true);
        }
        for l in r.links.iter_mut().chain(links.iter_mut()) {
            l.0 = at(l.0, *cs, *ce, nc, false);
            l.1 = at(l.1, *cs, *ce, nc, true);
        }
    }
}

/// What `App::groups` depends on besides the workspace.
#[derive(Clone, PartialEq)]
pub(super) struct GroupsKey {
    /// The workspace's change count (see `FilteredKey::gen`).
    pub gen: u64,
    pub by: GroupBy,
    pub include_empty: bool,
    pub show_closed: bool,
    pub loc: Location,
    /// The language and colours the groups' names and colours are in.
    pub lang: crate::i18n::Lang,
    pub theme: Theme,
    pub day: chrono::NaiveDate,
    /// The tasks grouped, in order.
    pub ids: Vec<u64>,
}

/// How many of `App::groups`' answers are kept.
pub(super) const GROUPS_KEPT: usize = 2;

/// How many of `App::filtered`'s answers are kept.
pub(super) const FILTERED_KEPT: usize = 4;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_read_marks_key_follows_every_read_mark() {
        let mut d = Data::seed();
        let c = d.channels[0].id;
        d.extra
            .chat_seen
            .insert(c, SeenIds::of([(1, 10), (2, 20)].into_iter()));
        let k = read_marks_key(&d);
        assert_eq!(
            read_marks_key(&d.clone()),
            k,
            "the same marks, the same key"
        );
        let mut e = d.clone();
        e.channels[0].last_read += 1;
        assert_ne!(read_marks_key(&e), k, "a channel read further");
        let mut e = d.clone();
        e.extra
            .chat_seen
            .insert(c, SeenIds::of([(1, 10), (2, 20), (3, 30)].into_iter()));
        assert_ne!(read_marks_key(&e), k, "one more message seen");
        let mut e = d.clone();
        e.extra
            .chat_seen
            .insert(c, SeenIds::of([(1, 10), (4, 20)].into_iter()));
        assert_ne!(read_marks_key(&e), k, "another message seen in its place");
        let mut e = d.clone();
        e.extra.chat_seen.remove(&c);
        assert_ne!(read_marks_key(&e), k, "the seen messages forgotten");
        let mut e = d.clone();
        e.me += 1;
        assert_ne!(read_marks_key(&e), k, "someone else signed in");
    }
}
