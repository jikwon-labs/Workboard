// Getting around: back / forward history entries, workboard:// links (what
// "Copy link" puts on the clipboard), what the Inbox and its badge count, and
// reminders coming due.

use super::settings::SettingsTab;
use super::*;

// ---------------------------------------------------------------- history

/// One page in the back / forward history: the section, the place in the
/// tree, and the item open in that section (channel, doc, whiteboard, form or
/// dashboard), so #a -> #b -> Back returns to #a.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub(super) struct NavSpot {
    pub section: Section,
    pub loc: Location,
    pub item: Option<u64>,
}

// ---------------------------------------------------------------- links

/// Where a workboard:// link points.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Link {
    Task(u64),
    Loc(Location),
    Doc(u64),
    Whiteboard(u64),
    /// A channel or direct message (from Spotlight).
    Channel(u64),
    /// A message in a channel or direct message: channel/ID/MESSAGE.
    Message(u64, u64),
    /// A section's own page: workboard://chat, docs, planner...
    Section(Section),
    /// A page of Settings: workboard://settings/TAB.
    Settings(SettingsTab),
}

/// The sections a link can name, by the word in the link.
const SECTION_LINKS: [(&str, Section); 15] = [
    ("chat", Section::Chat),
    ("planner", Section::Planner),
    ("teams", Section::Teams),
    ("docs", Section::Docs),
    ("dashboards", Section::Dashboards),
    ("timesheets", Section::Timesheets),
    ("people", Section::People),
    ("posts", Section::Posts),
    ("meetings", Section::Meetings),
    ("goals", Section::Goals),
    ("forms", Section::Forms),
    ("whiteboards", Section::Whiteboards),
    ("ai", Section::Ai),
    ("artifacts", Section::Artifacts),
    ("skills", Section::Skills),
];

/// A Settings page's word in a link: its name in small letters with
/// hyphens ("my-settings", "keyboard-shortcuts").
pub(crate) fn settings_key(tab: SettingsTab) -> String {
    tab.label().to_ascii_lowercase().replace(' ', "-")
}

thread_local! {
    /// The web address of the team server's workspace open now
    /// ("https://wb.example.com", with /w/ID for one of its others).
    static TEAM: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// Which team server's links are this workspace's own. True when that
/// changed.
pub(crate) fn set_team_address(server: Option<&str>) -> bool {
    let base = server.and_then(|s| wb_net::http_address(s, ""));
    TEAM.with(|t| {
        let changed = *t.borrow() != base;
        if changed {
            *t.borrow_mut() = base;
        }
        changed
    })
}

/// The workboard:// link a web link of this workspace stands for
/// (https://wb.example.com/open/task/42, what Copy link gives); None for
/// any other address.
pub(crate) fn from_web_link(url: &str) -> Option<String> {
    TEAM.with(|t| {
        let t = t.borrow();
        let place = url
            .trim()
            .strip_prefix(t.as_deref()?)?
            .strip_prefix("/open/")?;
        Some(format!("workboard://{}", place))
    })
}

/// The web link of a workboard:// one: it opens in the app or in a browser,
/// wherever it is pasted. None without a team server, or with one only its
/// own network reaches (a plain address), whose links stay the app's.
pub(crate) fn to_web_link(link: &str) -> Option<String> {
    let place = link.strip_prefix("workboard://")?;
    TEAM.with(|t| {
        let t = t.borrow();
        let base = t.as_deref()?;
        // (the web app has only web links to give: nothing on the computer
        // may take the other kind)
        (base.starts_with("https://") || crate::os::in_browser())
            .then(|| format!("{}/open/{}", base, place))
    })
}

/// Reads a workboard:// link: workboard://task/ID, doc/ID, whiteboard/ID,
/// channel/ID, channel/ID/MESSAGE, list/ID, folder/ID, space/ID, the fixed
/// pages (home, inbox, replies, assigned, my-tasks, today, everything), also
/// as open/PAGE (what the widgets link to, written for the iPhone app), a
/// section's page (chat, docs, planner... `SECTION_LINKS`) and a Settings
/// page (settings, settings/TAB). Spaces around the link and a trailing
/// slash or punctuation are ignored. This workspace's web links
/// (`from_web_link`) read the same.
pub(crate) fn parse_link(s: &str) -> Option<Link> {
    let s = s
        .trim()
        .trim_end_matches(|c: char| matches!(c, '/' | '.' | ',' | ')' | '>' | '"' | '\''));
    let own = from_web_link(s);
    let rest = own.as_deref().unwrap_or(s).strip_prefix("workboard://")?;
    let mut parts = rest.split('/');
    let kind = parts.next()?.to_ascii_lowercase();
    let id = parts.next();
    let third = parts.next();
    if parts.next().is_some() {
        return None;
    }
    let num = || id.and_then(|x| x.parse::<u64>().ok());
    if let Some(msg) = third {
        // only a message has a third part
        return (kind == "channel").then_some(Link::Message(num()?, msg.parse().ok()?));
    }
    if let ("open", Some(page)) = (kind.as_str(), id) {
        return parse_link(&format!("workboard://{}", page)).filter(|l| {
            matches!(
                l,
                Link::Loc(Location::Inbox | Location::TodayOverdue | Location::Home)
            )
        });
    }
    Some(match (kind.as_str(), id) {
        ("task", _) => Link::Task(num()?),
        ("doc", _) => Link::Doc(num()?),
        ("whiteboard", _) => Link::Whiteboard(num()?),
        ("channel", _) => Link::Channel(num()?),
        ("list", _) => Link::Loc(Location::List(num()?)),
        ("folder", _) => Link::Loc(Location::Folder(num()?)),
        ("space", _) => Link::Loc(Location::Space(num()?)),
        ("home", None) => Link::Loc(Location::Home),
        ("inbox", None) => Link::Loc(Location::Inbox),
        ("replies", None) => Link::Loc(Location::Replies),
        ("assigned", None) => Link::Loc(Location::Assigned),
        ("my-tasks", None) => Link::Loc(Location::MyTasks),
        ("today", None) => Link::Loc(Location::TodayOverdue),
        ("everything", None) => Link::Loc(Location::Everything),
        ("settings", None) => Link::Settings(SettingsTab::MySettings),
        ("settings", Some(tab)) => {
            let tab = tab.to_ascii_lowercase();
            Link::Settings(
                SettingsTab::ALL
                    .into_iter()
                    .find(|t| settings_key(*t) == tab)?,
            )
        }
        (word, None) => Link::Section(SECTION_LINKS.iter().find(|(w, _)| *w == word)?.1),
        _ => return None,
    })
}

/// Whether `url` is a web link of the workspace at the server address
/// `addr`.
fn is_link_on(addr: &str, url: &str) -> bool {
    wb_net::http_address(addr, "/open/").is_some_and(|base| url.starts_with(&base))
}

/// Whether this is a web link to a place in this workspace.
pub(crate) fn parse_web_link(url: &str) -> bool {
    from_web_link(url).is_some() && parse_link(url).is_some()
}

/// The workboard:// link of a place (read back by `parse_link`).
pub(crate) fn location_link(loc: Location) -> String {
    match loc {
        Location::Home => "workboard://home".into(),
        Location::Inbox => "workboard://inbox".into(),
        Location::Replies => "workboard://replies".into(),
        Location::Assigned => "workboard://assigned".into(),
        Location::MyTasks => "workboard://my-tasks".into(),
        Location::TodayOverdue => "workboard://today".into(),
        Location::Everything => "workboard://everything".into(),
        Location::Space(id) => format!("workboard://space/{}", id),
        Location::Folder(id) => format!("workboard://folder/{}", id),
        Location::List(id) => format!("workboard://list/{}", id),
    }
}

/// The workboard:// link of a task (read back by `parse_link`).
pub(crate) fn task_link(id: u64) -> String {
    format!("workboard://task/{}", id)
}

/// The workboard:// link of a doc (read back by `parse_link`).
pub(crate) fn doc_link(id: u64) -> String {
    format!("workboard://doc/{}", id)
}

/// The workboard:// link of a whiteboard (read back by `parse_link`).
pub(crate) fn whiteboard_link(id: u64) -> String {
    format!("workboard://whiteboard/{}", id)
}

/// The doc name being typed after a "[[" at the end of `text`: what follows
/// the last "[[", as long as no "]]" or new line came after it.
pub(crate) fn doc_word(text: &str) -> Option<&str> {
    let at = text.rfind("[[")?;
    let w = &text[at + 2..];
    (!w.contains("]]") && !w.contains('\n')).then_some(w)
}

/// The links in a text that `parse_link` can read (workboard:// ones and
/// this workspace's web links), with the character range each one takes
/// (start, end), in order.
pub(crate) fn find_links(text: &str) -> Vec<(usize, usize, String)> {
    let mut out = vec![];
    // (most texts have none: a word with one means the text has one)
    let team = TEAM.with(|t| t.borrow().as_ref().map(|b| format!("{}/open/", b)));
    let find = |s: &str| {
        let web = team.as_deref().and_then(|t| s.find(t));
        s.find("workboard://").into_iter().chain(web).min()
    };
    if find(text).is_none() {
        return out;
    }
    let mut start = 0;
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i <= chars.len() {
        if i == chars.len() || chars[i].is_whitespace() {
            if i > start {
                let word: String = chars[start..i].iter().collect();
                if let Some(at) = find(&word) {
                    let lead = word[..at].chars().count();
                    let link: String = word[at..].to_string();
                    if parse_link(&link).is_some() {
                        let clean = link.trim_end_matches(|c: char| {
                            matches!(c, '/' | '.' | ',' | ')' | '>' | '"' | '\'')
                        });
                        out.push((
                            start + lead,
                            start + lead + clean.chars().count(),
                            clean.to_string(),
                        ));
                    }
                }
            }
            start = i + 1;
        }
        i += 1;
    }
    out
}

// ---------------------------------------------------------------- inbox

/// What an Inbox row opens.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum InboxSrc {
    Task(u64),
    /// A chat message; `thread` is the message whose thread holds it.
    Chat {
        ch: u64,
        msg: u64,
        thread: Option<u64>,
    },
    /// A reply under a whiteboard comment (wb_comments.rs).
    Board {
        board: u64,
        comment: u64,
        reply: u64,
    },
    /// A comment on a doc's text (`comment` is `item`) or a reply under one
    /// (doc_comments.rs).
    Doc {
        doc: u64,
        comment: u64,
        item: u64,
    },
}

/// A tab of the Inbox page, and the tab an Inbox row is on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum InboxTab {
    #[default]
    Primary,
    Other,
    Later,
    Cleared,
}

impl InboxTab {
    /// In the order of the tabs on the page.
    pub(crate) const ALL: [InboxTab; 4] = [
        InboxTab::Primary,
        InboxTab::Other,
        InboxTab::Later,
        InboxTab::Cleared,
    ];
}

#[derive(Clone, Debug)]
pub(super) struct InboxItem {
    pub key: String,
    pub ts: i64,
    pub author: u64,
    /// The name of the bot that posted it (for `author`), shown in place of
    /// theirs.
    pub bot: Option<String>,
    /// By the workspace's own bot: the row shows the bot's icon.
    pub workboard_bot: bool,
    pub title: String,
    pub text: String,
    pub src: InboxSrc,
    /// A task comment or a chat message (not a task history line).
    pub comment: bool,
    pub mention: bool,
    pub assigned: bool,
    /// A chat reply in a thread I started or wrote in.
    pub reply: bool,
    pub tab: InboxTab,
    /// From an imported message (old history): starts out Cleared and is
    /// never announced.
    pub imported: bool,
}

/// What the Inbox rows were last built from. The sidebar and the Dock badge
/// ask for the rows on every frame, and building them walks every task's
/// history and every message, so they're kept until something here changes:
/// the workspace was changed (`App::data_changed`), or, as a check for a
/// change that didn't say so, a count below.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct InboxKey {
    gen: u64,
    me: u64,
    tasks: usize,
    activity: usize,
    channels: usize,
    messages: usize,
    replies: usize,
    channel_members: usize,
    private_channels: usize,
    members: usize,
    cleared: usize,
    later: usize,
    replies_read: usize,
    replies_seen: i64,
    settings: [bool; 4],
    /// Replies under whiteboard comments.
    board_replies: usize,
    /// Comments and replies on docs' text, and who owns those docs.
    doc_comments: usize,
}

/// The Inbox rows and the Replies count, with what they were built from.
#[derive(Default)]
pub(super) struct InboxCache {
    rows: Option<(InboxKey, std::rc::Rc<Vec<InboxItem>>)>,
    unread_replies: Option<(InboxKey, usize)>,
    /// The Primary rows not read yet (`inbox_badge`, without reminders).
    badge: Option<(InboxKey, usize)>,
    /// The key itself, for the pass (`kept`) and change it was worked out in.
    key: Option<(u64, u64, InboxKey)>,
    /// The two counts of the key that walk every task's history and every
    /// message (history lines, replies), for the rest of the key: counted
    /// again only when the workspace changes or another count does.
    deep: Option<(InboxKey, usize, usize)>,
}

impl App {
    /// Copies the link of a place, given as its workboard:// one (Copy link
    /// in the menus), and says so: on a team server its web link.
    pub(crate) fn copy_link(&mut self, ui: &Ui, link: String) {
        ui.ctx().copy_text(to_web_link(&link).unwrap_or(link));
        self.toast(tr("Link copied"));
    }

    /// Something in the workspace changed: what was worked out from it (the
    /// Inbox rows) is worked out again when next asked for.
    pub(super) fn data_changed(&self) {
        self.data_gen.set(self.data_gen.get().wrapping_add(1));
    }

    /// The key the Inbox rows are kept under; none while a change is
    /// waiting to be taken in (`dirty`), when they're built fresh.
    pub(super) fn inbox_key(&self) -> Option<InboxKey> {
        if self.dirty {
            return None;
        }
        // worked out once per pass: it walks every message
        let pass = self.kept.pass();
        let gen = self.data_gen.get();
        if let (Some(p), Some((kp, kg, k))) = (pass, self.inbox_cache.borrow().key) {
            if p == kp && gen == kg {
                return Some(k);
            }
        }
        let k = self.count_inbox_key();
        if let Some(p) = pass {
            self.inbox_cache.borrow_mut().key = Some((p, gen, k));
        }
        Some(k)
    }

    fn count_inbox_key(&self) -> InboxKey {
        let d = &self.data;
        let n = &d.extra.notify;
        let mut k = InboxKey {
            gen: self.data_gen.get(),
            me: d.me,
            tasks: d.tasks.len(),
            activity: 0,
            channels: d.channels.len(),
            messages: d.channels.iter().map(|c| c.messages.len()).sum(),
            replies: 0,
            channel_members: d.channels.iter().map(|c| c.members.len()).sum(),
            private_channels: d.channels.iter().filter(|c| c.private).count(),
            members: d.members.len(),
            cleared: d.extra.inbox_cleared.len(),
            later: d.extra.inbox_later.len(),
            replies_read: d.extra.replies_read.len(),
            replies_seen: d.extra.replies_seen,
            settings: [n.comments, n.mentions, n.assigned, n.replies],
            board_replies: d
                .extra
                .whiteboards
                .iter()
                .flat_map(|w| &w.comments)
                .map(|c| c.replies.len())
                .sum(),
            doc_comments: d
                .docs
                .iter()
                .filter(|x| !x.comments.is_empty())
                .map(|x| x.comments.len() + (x.owner as usize & 0xffff) * 7919)
                .sum(),
        };
        // the deep counts, kept for the rest of the key (only inside a pass:
        // outside one everything is counted, as before)
        let kept = self.inbox_cache.borrow().deep;
        let (activity, replies) = match kept {
            Some((kk, a, r)) if kk == k && self.kept.pass().is_some() => (a, r),
            _ => {
                let a = d.tasks.iter().map(|t| t.activity.len()).sum();
                let r = d
                    .channels
                    .iter()
                    .flat_map(|c| &c.messages)
                    .map(|m| m.replies.len())
                    .sum();
                self.inbox_cache.borrow_mut().deep = Some((k, a, r));
                (a, r)
            }
        };
        k.activity = activity;
        k.replies = replies;
        k
    }

    /// The Inbox rows (all four tabs, see `build_inbox_items`), built again
    /// only after the workspace changed.
    pub(super) fn inbox_items(&self) -> std::rc::Rc<Vec<InboxItem>> {
        let key = self.inbox_key();
        if let (Some(k), Some((kept, rows))) = (key, &self.inbox_cache.borrow().rows) {
            if k == *kept {
                return rows.clone();
            }
        }
        let rows = std::rc::Rc::new(self.build_inbox_items());
        self.inbox_cache.borrow_mut().rows = key.map(|k| (k, rows.clone()));
        rows
    }

    /// The count `unread_replies` works out, kept like the Inbox rows.
    pub(super) fn kept_unread_replies(&self, count: impl FnOnce() -> usize) -> usize {
        let key = self.inbox_key();
        if let (Some(k), Some((kept, n))) = (key, self.inbox_cache.borrow().unread_replies) {
            if k == kept {
                return n;
            }
        }
        let n = count();
        self.inbox_cache.borrow_mut().unread_replies = key.map(|k| (k, n));
        n
    }

    /// The Inbox rows (all four tabs). Primary holds what the notification
    /// settings ask for: comments on tasks I watch (`my_task`),
    /// @mentions of me (task comments and chat), tasks assigned to me and
    /// chat replies in threads I'm in. My own actions are left out.
    /// Mentions and assignments are matched by member id; entries written
    /// before ids were kept are matched by name.
    /// Whether a message or comment @mentions me: by the ids kept with it,
    /// by name for one written before they were kept. What puts it in the
    /// Inbox's mentions and makes its notification a mention.
    pub(super) fn mentions_me(&self, text: &str, ids: &[u64]) -> bool {
        let me = self.data.me;
        if ids.is_empty() {
            crate::model::mentioned_ids(text, &self.data.members, &[]).contains(&me)
        } else {
            ids.contains(&me)
        }
    }

    fn build_inbox_items(&self) -> Vec<InboxItem> {
        let me = self.data.me;
        let n = &self.data.extra.notify;
        let my_name = self
            .data
            .member(me)
            .map(|m| m.name.clone())
            .unwrap_or_default();
        // looked up for every row: sets, as these lists can be long
        let cleared: std::collections::HashSet<&str> = self
            .data
            .extra
            .inbox_cleared
            .iter()
            .map(String::as_str)
            .collect();
        let later: std::collections::HashSet<&str> = self
            .data
            .extra
            .inbox_later
            .iter()
            .map(String::as_str)
            .collect();
        let tab_of = |key: &str, primary: bool| {
            if cleared.contains(key) {
                InboxTab::Cleared
            } else if later.contains(key) {
                InboxTab::Later
            } else if primary {
                InboxTab::Primary
            } else {
                InboxTab::Other
            }
        };
        // imported history is already cleared for everyone, unless saved
        // for later
        let imported_tab = |key: &str| {
            if later.contains(key) {
                InboxTab::Later
            } else {
                InboxTab::Cleared
            }
        };
        let mentions = |text: &str, ids: &[u64]| self.mentions_me(text, ids);
        let mut out = vec![];
        for task in &self.data.tasks {
            let mine = self.my_task(task);
            for a in &task.activity {
                if a.author == me {
                    continue;
                }
                let mention = a.comment && mentions(&a.text, &a.mentions);
                let assigned = !a.comment
                    && match a.target {
                        Some(who) => who == me && a.text.starts_with("assigned to "),
                        None => !my_name.is_empty() && a.text == format!("assigned to {}", my_name),
                    };
                let primary = (a.comment && n.comments && mine)
                    || (mention && n.mentions)
                    || (assigned && n.assigned);
                let key = format!("{}:{}:{}", task.id, a.ts, a.author);
                let tab = tab_of(&key, primary);
                out.push(InboxItem {
                    key,
                    ts: a.ts,
                    author: a.author,
                    bot: None,
                    workboard_bot: false,
                    title: task.name.clone(),
                    text: a.text.clone(),
                    src: InboxSrc::Task(task.id),
                    comment: a.comment,
                    mention,
                    assigned,
                    reply: false,
                    tab,
                    imported: false,
                });
            }
        }
        for c in &self.data.channels {
            // only conversations I can see: private channels and DMs are for their members
            if (c.kind == ChannelKind::Direct || c.private) && !c.members.contains(&me) {
                continue;
            }
            let title = if c.kind == ChannelKind::Channel {
                format!("#{}", c.name)
            } else {
                // "Someone" for a person who left, as Chat says it
                self.who(c.members.iter().copied().find(|m| *m != me).unwrap_or(me))
            };
            for m in &c.messages {
                // (the channel's copy of a thread reply: the reply is in the Inbox)
                if !self.data.wrote(m) && m.thread_of.is_none() && mentions(&m.text, &m.mentions) {
                    let key = format!("chat:{}:{}", c.id, m.id);
                    let tab = if m.imported.is_some() {
                        imported_tab(&key)
                    } else {
                        tab_of(&key, n.mentions)
                    };
                    out.push(InboxItem {
                        key,
                        ts: m.ts,
                        author: m.author,
                        bot: self.data.bot_of(m),
                        workboard_bot: m.workboard_bot,
                        title: title.clone(),
                        text: m.text.clone(),
                        src: InboxSrc::Chat {
                            ch: c.id,
                            msg: m.id,
                            thread: None,
                        },
                        comment: true,
                        mention: true,
                        assigned: false,
                        reply: false,
                        tab,
                        imported: m.imported.is_some(),
                    });
                }
                for (i, r) in m.replies.iter().enumerate() {
                    if self.data.wrote(r) {
                        continue;
                    }
                    let mention = mentions(&r.text, &r.mentions);
                    // a reply counts once I started the thread or wrote in it before
                    let reply = m.author == me || m.replies[..i].iter().any(|x| x.author == me);
                    if !(mention || reply) {
                        continue;
                    }
                    let key = format!("chat:{}:{}", c.id, r.id);
                    let tab = if r.imported.is_some() {
                        imported_tab(&key)
                    } else {
                        tab_of(&key, (mention && n.mentions) || reply)
                    };
                    out.push(InboxItem {
                        key,
                        ts: r.ts,
                        author: r.author,
                        bot: self.data.bot_of(r),
                        workboard_bot: r.workboard_bot,
                        title: title.clone(),
                        text: r.text.clone(),
                        src: InboxSrc::Chat {
                            ch: c.id,
                            msg: r.id,
                            thread: Some(m.id),
                        },
                        comment: true,
                        mention,
                        assigned: false,
                        reply,
                        tab,
                        imported: r.imported.is_some(),
                    });
                }
            }
        }
        // replies under a whiteboard comment I wrote or replied to before
        for w in &self.data.extra.whiteboards {
            let title = if w.name.trim().is_empty() {
                tr("Untitled whiteboard").to_string()
            } else {
                w.name.clone()
            };
            for c in &w.comments {
                for (i, r) in c.replies.iter().enumerate() {
                    if r.author == me
                        || !(c.author == me || c.replies[..i].iter().any(|x| x.author == me))
                    {
                        continue;
                    }
                    let key = board_reply_key(w.id, r.id);
                    let tab = tab_of(&key, true);
                    out.push(InboxItem {
                        key,
                        ts: r.ts,
                        author: r.author,
                        bot: None,
                        workboard_bot: false,
                        title: title.clone(),
                        text: r.text.clone(),
                        src: InboxSrc::Board {
                            board: w.id,
                            comment: c.id,
                            reply: r.id,
                        },
                        comment: true,
                        mention: false,
                        assigned: false,
                        reply: true,
                        tab,
                        imported: false,
                    });
                }
            }
        }
        // comments on the text of a doc I own, replies under a doc comment
        // I wrote or replied to before, and comments and replies that
        // @mention me
        for d in &self.data.docs {
            if d.comments.is_empty() {
                continue;
            }
            let title = if d.title.trim().is_empty() {
                tr("Untitled").to_string()
            } else {
                d.title.clone()
            };
            let order = |c: &crate::model::DocComment| (c.ts, c.id);
            for c in &d.comments {
                if c.author == me {
                    continue;
                }
                let root = c.reply_to.unwrap_or(c.id);
                let for_me = d.owner == me
                    || c.reply_to.is_some_and(|r| {
                        d.comments.iter().any(|x| {
                            x.author == me
                                && (x.id == r || (x.reply_to == Some(r) && order(x) < order(c)))
                        })
                    });
                let mention = mentions(&c.text, &c.mentions);
                if !for_me && !mention {
                    continue;
                }
                let key = doc_comment_key(d.id, c.id);
                let tab = tab_of(&key, (for_me && n.comments) || (mention && n.mentions));
                out.push(InboxItem {
                    key,
                    ts: c.ts,
                    author: c.author,
                    bot: None,
                    workboard_bot: false,
                    title: title.clone(),
                    text: c.text.clone(),
                    src: InboxSrc::Doc {
                        doc: d.id,
                        comment: root,
                        item: c.id,
                    },
                    comment: true,
                    mention,
                    assigned: false,
                    reply: false,
                    tab,
                    imported: false,
                });
            }
        }
        out
    }

    /// A task whose comments are for me (the Inbox's Primary tab and
    /// desktop notifications): one I'm assigned to or made, unless I turned
    /// its updates off, or one I chose to watch (`Task::watched_by`).
    pub(super) fn my_task(&self, t: &Task) -> bool {
        t.watched_by(self.data.me)
    }

    /// Calls `f` with each Primary row not yet read, the ones the Inbox
    /// badge counts.
    pub(super) fn each_waiting_row(&self, mut f: impl FnMut(&InboxItem)) {
        let read: HashSet<&str> = self
            .data
            .extra
            .replies_read
            .iter()
            .map(String::as_str)
            .collect();
        for i in self.inbox_items().iter() {
            if i.tab == InboxTab::Primary && !read.contains(i.key.as_str()) {
                f(i);
            }
        }
    }

    /// The Inbox badge: the Primary rows (not cleared, not saved for later)
    /// not yet read (a thread opened, or "Mark read" in Replies), plus
    /// reminders that are due, when reminders are turned on.
    pub(super) fn inbox_badge(&self) -> usize {
        let key = self.inbox_key();
        let kept = match (key, self.inbox_cache.borrow().badge) {
            (Some(k), Some((kept, n))) if k == kept => Some(n),
            _ => None,
        };
        let rows = kept.unwrap_or_else(|| {
            let mut n = 0;
            self.each_waiting_row(|_| n += 1);
            self.inbox_cache.borrow_mut().badge = key.map(|k| (k, n));
            n
        });
        rows + if self.data.extra.notify.reminders {
            self.due_reminders()
        } else {
            0
        }
    }

    /// The text of an Inbox row under its title.
    pub(super) fn inbox_line(
        &self,
        author: u64,
        bot: Option<&str>,
        text: &str,
        comment: bool,
        src: InboxSrc,
        mention: bool,
    ) -> String {
        // "Someone" for a person who left, as Chat says it
        let who = bot.map_or_else(|| self.who(author), str::to_string);
        // a message as Chat shows it, without its formatting marks (task
        // comments show no formatting, so they keep theirs)
        let text = match src {
            InboxSrc::Chat { .. } => super::chatfmt::plain(text),
            InboxSrc::Task(_) | InboxSrc::Board { .. } | InboxSrc::Doc { .. } => text.to_string(),
        };
        // one line under the title: a text written on several lines runs on
        let text = text
            .split(['\n', '\r'])
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        let text = text.as_str();
        match src {
            InboxSrc::Chat {
                thread: Some(_), ..
            } if !mention => trf!("{} replied: {}", who, text),
            InboxSrc::Chat { .. } => trf!("{} mentioned you: {}", who, text),
            InboxSrc::Board { .. } => trf!("{} replied to your comment: {}", who, text),
            InboxSrc::Doc { .. } if mention => trf!("{} mentioned you: {}", who, text),
            InboxSrc::Doc { comment, item, .. } if comment != item => {
                trf!("{} replied: {}", who, text)
            }
            InboxSrc::Doc { .. } => trf!("{} commented: {}", who, text),
            InboxSrc::Task(_) if comment => trf!("{} commented: {}", who, text),
            InboxSrc::Task(_) => crate::i18n::history_line(&who, text),
        }
    }

    /// The face at the left of a row in the Inbox and Replies: the bot's icon
    /// for what a bot posted, as in Chat, else its author's.
    pub(super) fn paint_row_face(
        &self,
        ui: &Ui,
        at: egui::Pos2,
        author: u64,
        bot: Option<&str>,
        workboard_bot: bool,
    ) {
        if workboard_bot {
            super::menus::paint_bot_icon(ui, at, 26.0, self.data.extra.bot_icon.as_ref());
        } else if bot == Some(super::github::GITHUB_BOT) {
            super::github::paint_github_icon(ui, at, 26.0);
        } else if let Some(m) = self.data.member(author) {
            paint_avatar(ui.painter(), at, 13.0, m, self.t().bg);
        }
    }

    /// Opens what an Inbox row points at.
    pub(super) fn open_inbox_src(&mut self, src: InboxSrc) {
        match src {
            InboxSrc::Task(id) => self.actions.push(Action::Open(id)),
            InboxSrc::Chat { ch, thread, .. } => self.open_chat_at(ch, thread),
            InboxSrc::Board { board, comment, .. } => self.open_board_comment(board, comment),
            InboxSrc::Doc { doc, comment, .. } => self.open_doc_comment(doc, comment),
        }
    }

    /// Shows a whiteboard with one of its comments open, and marks the
    /// replies under it read.
    pub(super) fn open_board_comment(&mut self, board: u64, comment: u64) {
        let Some(w) = self.data.extra.whiteboards.iter().find(|w| w.id == board) else {
            return;
        };
        let keys: Vec<String> = w
            .comments
            .iter()
            .filter(|c| c.id == comment)
            .flat_map(|c| &c.replies)
            .map(|r| board_reply_key(board, r.id))
            .collect();
        let exists = w.comments.iter().any(|c| c.id == comment);
        self.section = Section::Whiteboards;
        self.sweep.wb.open = Some(board);
        if exists {
            self.sweep.wb.talk.open = Some((board, comment));
            self.sweep.wb.talk.draft = None;
            // the comment's spot comes into view
            self.wb_show_comment(board, comment);
        }
        let read = &mut self.data.extra.replies_read;
        let before = read.len();
        for k in keys {
            if !read.contains(&k) {
                read.push(k);
            }
        }
        if read.len() != before {
            self.dirty = true;
        }
    }

    /// Shows a channel, with a thread open when given.
    pub(super) fn open_chat_at(&mut self, ch: u64, thread: Option<u64>) {
        if !self.data.channels.iter().any(|c| c.id == ch) {
            return;
        }
        self.section = Section::Chat;
        self.chat.open = Some(ch);
        self.show_thread(ch, thread);
    }

    /// Chat replies for the Replies page: replies by others in threads I
    /// started or wrote in.
    pub(super) fn chat_replies(&self) -> Vec<InboxItem> {
        self.inbox_items()
            .iter()
            .filter(|i| i.reply)
            .cloned()
            .collect()
    }

    // ---------------------------------------------------------------- history

    /// The page shown now, for the back / forward history.
    pub(super) fn nav_spot(&self) -> NavSpot {
        let item = match self.section {
            Section::Chat => self.chat.open,
            Section::Docs => self.doc_open,
            Section::Whiteboards => self.sweep.wb.open,
            Section::Forms => self.form.open,
            Section::Dashboards => self.dash_open,
            _ => None,
        };
        NavSpot {
            section: self.section,
            loc: self.loc,
            item,
        }
    }

    /// The page of a history entry still exists (its place, and its channel,
    /// doc, whiteboard, form or dashboard).
    pub(super) fn nav_spot_exists(&self, s: &NavSpot) -> bool {
        if !self.data.location_exists(s.loc) {
            return false;
        }
        let Some(id) = s.item else { return true };
        let x = &self.data.extra;
        match s.section {
            Section::Chat => self.data.channels.iter().any(|c| c.id == id),
            Section::Docs => self.data.docs.iter().any(|d| d.id == id),
            Section::Whiteboards => x.whiteboards.iter().any(|w| w.id == id),
            Section::Forms => x.forms.iter().any(|f| f.id == id),
            // the Workspace overview is built in, not one of the dashboards
            Section::Dashboards => {
                id == super::hubs::WORKSPACE_OVERVIEW || x.dashboards.iter().any(|d| d.id == id)
            }
            _ => true,
        }
    }

    /// A history entry can be gone back to: its page still exists, and its
    /// place shows in the sidebar (not archived, nor hidden from me).
    pub(super) fn nav_spot_open(&self, s: &NavSpot) -> bool {
        self.nav_spot_exists(s) && self.location_shown(s.loc)
    }

    /// Shows a history entry.
    pub(super) fn show_nav_spot(&mut self, s: NavSpot) {
        self.section = s.section;
        if self.loc != s.loc {
            // moving to another place resets what Action::Go resets: the
            // selection, the open task and the collapsed groups belong to
            // the place left behind
            self.selected.clear();
            self.open_task = None;
            self.collapsed.clear();
            if self.view == ViewKind::Overview
                && !matches!(s.loc, Location::Space(_) | Location::Folder(_))
            {
                self.view = ViewKind::List;
            }
        }
        self.loc = s.loc;
        match s.section {
            Section::Chat => {
                if self.chat.open != s.item {
                    self.leave_thread();
                }
                self.chat.open = s.item;
            }
            Section::Docs => self.doc_open = s.item,
            Section::Whiteboards => self.sweep.wb.open = s.item,
            Section::Forms => self.form.open = s.item,
            Section::Dashboards => self.dash_open = s.item,
            _ => {}
        }
    }

    /// Forgets the back / forward history (another workspace was opened).
    pub(super) fn clear_history(&mut self) {
        self.nav.back.clear();
        self.nav.fwd.clear();
        self.nav.last = None;
        self.nav.skip = false;
    }

    // ---------------------------------------------------------------- links

    /// A place I can go to, as the sidebar shows them: it exists, and isn't
    /// archived (nor its folder or space) or in someone else's Personal space.
    pub(super) fn location_shown(&self, loc: Location) -> bool {
        let me = self.data.me;
        let space_ok = |s: &Space| !s.archived && s.private_owner.is_none_or(|o| o == me);
        self.data.location_exists(loc)
            && match loc {
                Location::Space(id) => self
                    .data
                    .spaces
                    .iter()
                    .find(|s| s.id == id)
                    .is_some_and(space_ok),
                Location::Folder(id) => self
                    .data
                    .spaces
                    .iter()
                    .any(|s| space_ok(s) && s.folders.iter().any(|f| f.id == id && !f.archived)),
                Location::List(id) => {
                    !self.data.list_archived(id)
                        && self.data.space_of_list(id).is_some_and(space_ok)
                }
                _ => true,
            }
    }

    /// A doc shown in lists, search and the sidebar: not archived, not
    /// someone else's Private doc and not in a space I can't go to.
    pub(super) fn doc_shown(&self, d: &Doc) -> bool {
        !d.archived && self.doc_reachable(d)
    }

    /// `doc_shown` without the archived check (the Docs hub's Archived tab
    /// lists archived docs, still only the ones I could otherwise see).
    pub(super) fn doc_reachable(&self, d: &Doc) -> bool {
        (!d.private || d.owner == self.data.me)
            && d.space.is_none_or(|s| {
                !self.data.location_exists(Location::Space(s))
                    || self.location_shown(Location::Space(s))
            })
    }

    /// A dashboard shown in lists and search: not someone else's private
    /// one (older ones without a maker are everyone's) and not in a space I
    /// can't go to.
    pub(super) fn dash_shown(&self, d: &Dashboard) -> bool {
        (!d.private || d.owner == self.data.me || d.owner == 0)
            && d.space.is_none_or(|s| {
                !self.data.location_exists(Location::Space(s))
                    || self.location_shown(Location::Space(s))
            })
    }

    /// A form shown in lists and search: not one for a list in someone
    /// else's Personal space.
    pub(super) fn form_shown(&self, f: &Form) -> bool {
        let me = self.data.me;
        self.data
            .space_of_list(f.list_id)
            .is_none_or(|s| s.private_owner.is_none_or(|o| o == me))
    }

    /// What a workboard:// link opens: `None` when this workspace doesn't
    /// have it, `Some(false)` when it is there but archived or someone
    /// else's private place.
    pub(super) fn link_shown(&self, link: Link) -> Option<bool> {
        match link {
            Link::Task(id) => self.task(id).map(|t| {
                let l = Location::List(t.list_id);
                !self.data.location_exists(l) || self.location_shown(l)
            }),
            Link::Loc(l) => self.data.location_exists(l).then(|| self.location_shown(l)),
            Link::Doc(id) => self
                .data
                .docs
                .iter()
                .find(|d| d.id == id)
                .map(|d| self.doc_shown(d)),
            // every whiteboard in the workspace is open to all its people
            Link::Whiteboard(id) => self
                .data
                .extra
                .whiteboards
                .iter()
                .any(|w| w.id == id)
                .then_some(true),
            Link::Channel(id) | Link::Message(id, _) => self
                .data
                .channels
                .iter()
                .find(|c| c.id == id)
                .map(|c| self.can_see(c)),
            Link::Section(_) | Link::Settings(_) => Some(true),
        }
    }

    /// The workboard:// link of the page showing now (under an open task
    /// or dialog), read back by `parse_link`.
    pub(super) fn page_link(&self) -> String {
        let open = |kind: &str, id: Option<u64>, section: &str| match id {
            Some(id) => format!("workboard://{}/{}", kind, id),
            None => format!("workboard://{}", section),
        };
        match self.section {
            Section::Home => location_link(self.loc),
            Section::Chat => open("channel", self.chat.open, "chat"),
            Section::Docs => open("doc", self.doc_open, "docs"),
            Section::Whiteboards => open("whiteboard", self.sweep.wb.open, "whiteboards"),
            Section::Settings => {
                format!("workboard://settings/{}", settings_key(self.settings_tab))
            }
            s => SECTION_LINKS
                .iter()
                .find(|(_, x)| *x == s)
                .map(|(w, _)| format!("workboard://{}", w))
                .unwrap_or_default(),
        }
    }

    /// What a workboard:// link shows as in a comment or message: the name
    /// of what it points to (a doc's title, a task's name, a place's name).
    /// None when this workspace doesn't have it or I can't see it: the link
    /// itself shows then.
    pub(super) fn link_title(&self, link: Link) -> Option<String> {
        if self.link_shown(link) != Some(true) {
            return None;
        }
        let name = match link {
            Link::Task(id) => self.task(id)?.name.clone(),
            Link::Doc(id) => {
                let d = self.data.docs.iter().find(|d| d.id == id)?;
                if d.title.trim().is_empty() {
                    tr("Untitled").to_string()
                } else {
                    d.title.clone()
                }
            }
            Link::Whiteboard(id) => {
                let w = self.data.extra.whiteboards.iter().find(|w| w.id == id)?;
                if w.name.trim().is_empty() {
                    tr("Untitled").to_string()
                } else {
                    w.name.clone()
                }
            }
            Link::Channel(id) | Link::Message(id, _) => {
                let c = self.data.channels.iter().find(|c| c.id == id)?;
                self.channel_label(c)
            }
            // a page of the app has no name of its own: the link shows
            Link::Section(_) | Link::Settings(_) => return None,
            // the fixed pages have English names in the code; the others
            // are names people gave them
            Link::Loc(l @ (Location::Space(_) | Location::Folder(_) | Location::List(_))) => {
                self.data.location_name(l)
            }
            Link::Loc(l) => tr(&self.data.location_name(l)).to_string(),
        };
        let name = name.trim();
        (!name.is_empty()).then(|| name.to_string())
    }

    /// The docs a "[[" in a comment or message offers: the ones I can see
    /// whose title has `query` in it (any case), most recently changed
    /// first, at most `max`.
    pub(super) fn doc_choices(&self, query: &str, max: usize) -> Vec<(u64, String)> {
        let q = query.trim().to_lowercase();
        let mut docs: Vec<&Doc> = self
            .data
            .docs
            .iter()
            .filter(|d| self.doc_shown(d) && d.title.to_lowercase().contains(&q))
            .collect();
        docs.sort_by_key(|d| std::cmp::Reverse(d.updated));
        docs.into_iter()
            .take(max)
            .filter_map(|d| Some((d.id, self.link_title(Link::Doc(d.id))?)))
            .collect()
    }

    /// Opens a workboard:// link; false when it isn't one this workspace has
    /// (or it is archived or in someone else's Personal space).
    pub(super) fn open_link(&mut self, url: &str) -> bool {
        self.open_link_to(parse_link(url))
    }

    /// Opens what a read workboard:// link points to (see `open_link`).
    pub(super) fn open_link_to(&mut self, link: Option<Link>) -> bool {
        let shown = link.and_then(|l| self.link_shown(l));
        match (link, shown) {
            (Some(Link::Task(id)), Some(true)) => self.actions.push(Action::Open(id)),
            (Some(Link::Loc(l)), Some(true)) => self.actions.push(Action::Go(l)),
            (Some(Link::Doc(id)), Some(true)) => {
                self.open_task = None;
                self.section = Section::Docs;
                self.doc_open = Some(id);
            }
            (Some(Link::Whiteboard(id)), Some(true)) => {
                self.open_task = None;
                self.section = Section::Whiteboards;
                self.sweep.wb.open = Some(id);
            }
            (Some(Link::Channel(id)), Some(true)) => {
                self.open_task = None;
                self.open_chat_at(id, None);
            }
            (Some(Link::Message(id, msg)), Some(true)) => {
                self.open_task = None;
                self.show_message(id, msg);
            }
            (Some(Link::Section(s)), Some(true)) => {
                self.open_task = None;
                self.section = s;
            }
            (Some(Link::Settings(tab)), Some(true)) => {
                self.open_task = None;
                // (My settings instead, when the page isn't mine to open)
                self.open_settings(tab.label());
            }
            (_, Some(false)) => self.toast(tr("This link points to something archived or private")),
            _ => self.toast(tr("This link can't be opened in this Workspace")),
        }
        shown == Some(true)
    }

    /// Links waiting to be opened: clicked in a message, or sent by macOS.
    pub(super) fn open_pending_links(&mut self) {
        let Some(url) = self.link_pending.take() else {
            return;
        };
        // it is for another workspace of mine: that one opens first
        if self.link_since.is_some() && self.login.is_none() && from_web_link(&url).is_none() {
            let there = self
                .other_team_workspaces()
                .into_iter()
                .find(|w| is_link_on(&w.addr, &url));
            if let Some(w) = there {
                self.switch_workspace(&w.file);
                self.link_since = Some(web_time::Instant::now());
                self.link_pending = Some(url);
                return;
            }
        }
        // a web link the page was opened with: it waits for the person to
        // sign in, and for what is new on the server to arrive
        if let Some(since) = self.link_since {
            let known = parse_link(&url).is_some_and(|l| self.link_shown(l).is_some());
            let connected = self.sync_rt.net_status == Some(wb_net::Status::Connected);
            let most = if connected { 3 } else { 10 };
            if self.login.is_some() {
                self.link_since = Some(web_time::Instant::now());
                self.link_pending = Some(url);
                return;
            }
            if parse_link(&url).is_some() && !known && since.elapsed().as_secs() < most {
                self.link_pending = Some(url);
                return;
            }
        }
        self.link_since = None;
        self.open_link(&url);
    }

    /// Web links of this workspace, or another one of mine, clicked anywhere
    /// in the app (a message, a doc, a comment) open here instead of in a
    /// browser.
    pub(super) fn catch_own_links(&mut self, ctx: &egui::Context) {
        let clicked = ctx.output(|o| {
            o.commands
                .iter()
                .any(|c| matches!(c, egui::OutputCommand::OpenUrl(u) if u.url.contains("/open/")))
        });
        if !clicked {
            return;
        }
        let others = self.other_team_workspaces();
        let mine =
            |url: &str| parse_web_link(url) || others.iter().any(|w| is_link_on(&w.addr, url));
        let mut own = None;
        ctx.output_mut(|o| {
            o.commands.retain(|c| match c {
                egui::OutputCommand::OpenUrl(u) if mine(&u.url) => {
                    own = Some(u.url.clone());
                    false
                }
                _ => true,
            })
        });
        if let Some(url) = own {
            // (one of another workspace: that one opens first)
            self.link_since = (!parse_web_link(&url)).then(web_time::Instant::now);
            self.link_pending = Some(url);
            ctx.request_repaint();
        }
    }

    // ---------------------------------------------------------------- reminders

    /// Alerts reminders as they come due (once each) and wakes the app up
    /// for the next one.
    pub(super) fn reminder_tick(&mut self, ctx: Option<&egui::Context>) {
        let me = self.data.me;
        let now = now_ts();
        // what macOS showed while the app was quit isn't told again
        self.settle_planned(now);
        let mut fired: Vec<Reminder> = vec![];
        for r in self
            .data
            .extra
            .reminders
            .iter_mut()
            .filter(|r| r.owner == me && !r.done && !r.alerted && r.due_ts <= now)
        {
            r.alerted = true;
            fired.push(r.clone());
        }
        // shown by macOS at their time already, the app not being in front
        // (handed over ahead of time, notify.rs `plan_clock`)
        let os_showed = self.notify_rt.away
            && fired
                .iter()
                .all(|r| self.os_showed(&format!("reminder:{}", r.id), now));
        if !fired.is_empty() {
            self.dirty = true;
            if self.data.extra.notify.reminders && !os_showed {
                let key = format!("reminder:{}:{}", fired[0].id, now);
                // came due a while ago (the app was closed): not "due now"
                let late = fired.iter().any(|r| now - r.due_ts > 10 * 60);
                let note = if fired.len() == 1 {
                    super::notify::Note {
                        key,
                        kind: super::notify::Kind::Reminder,
                        title: tr(if late { "Overdue reminder" } else { "Reminder" }).into(),
                        body: fired[0].text.clone(),
                        target: format!("reminder:{}", fired[0].id),
                    }
                } else {
                    // a toast shows the body on one line, so keep the names apart
                    let body = fired
                        .iter()
                        .map(|r| r.text.trim().replace('\n', " "))
                        .collect::<Vec<_>>()
                        .join(", ");
                    super::notify::Note {
                        key,
                        kind: super::notify::Kind::Reminder,
                        title: if late {
                            trf!("{} reminders are overdue", fired.len())
                        } else {
                            trf!("{} reminders are due", fired.len())
                        },
                        body,
                        target: "inbox".into(),
                    }
                };
                self.deliver(note);
            }
        }
        if let Some(ctx) = ctx {
            let next = self
                .data
                .extra
                .reminders
                .iter()
                .filter(|r| r.owner == me && !r.done && !r.alerted && r.due_ts > now)
                .map(|r| r.due_ts)
                .min();
            if let Some(next) = next {
                ctx.request_repaint_after(std::time::Duration::from_secs(
                    (next - now).max(1) as u64
                ));
            }
        }
    }

    /// Opens what a reminder is about (a task, or the message in its channel).
    pub(super) fn open_reminder(&mut self, r: &Reminder) {
        if let Some(id) = r
            .task
            .filter(|id| self.data.tasks.iter().any(|t| t.id == *id))
        {
            self.actions.push(Action::Open(id));
        } else if let Some((ch, msg)) = r.message {
            let thread = self
                .data
                .channels
                .iter()
                .find(|c| c.id == ch)
                .and_then(|c| {
                    c.messages
                        .iter()
                        .find(|m| m.replies.iter().any(|x| x.id == msg))
                })
                .map(|m| m.id);
            self.open_chat_at(ch, thread);
        }
    }
}

/// The Inbox key (and read mark) of a reply under a whiteboard comment.
pub(super) fn board_reply_key(board: u64, reply: u64) -> String {
    format!("wb:{}:{}", board, reply)
}

/// The Inbox key of a comment (or reply) on a doc's text, and what marks it
/// read (`Extra::replies_read`), as the iPhone app has it.
pub(super) fn doc_comment_key(doc: u64, comment: u64) -> String {
    format!("doccomment:{}:{}", doc, comment)
}
