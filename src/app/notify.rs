// Notifications. When the team's changes come in, `notify_scan` works out
// what is new for me (messages, mentions, replies, huddles, reactions,
// assignments, comments and changes on my tasks, new teammates, form
// answers), and `notify_clock` watches the clock (tasks due today, meetings
// about to start, goals coming due, passing milestones or falling far
// behind, the server connection). Each thing has a
// key, and a key is announced once.
//
// How it is announced (`deliver`): nothing when I'm already looking at it; a
// toast and a short sound when the app is in front; otherwise a banner in
// Notification Center (src/notifier.rs), and a Dock bounce for direct
// messages, mentions and huddles. The Dock badge counts the Inbox, unread
// direct messages and what came in from the other workspaces (watch.rs). "Pause notifications" (`muted_until`) and the quiet hours
// of "Pause notifications on a schedule" silence the banners, sounds and
// bounces (`paused_at`); the unread counts stay.
//
// What each person wants is `Data.extra.notify` (NotifySettings), which stays
// on their own computer.
//
// While the app is quit the same notices still come: the team server tells
// what others do (messages, calls, reactions, tasks, forms, goals, people:
// server/src/push.rs and news.rs, in this app's words and language, from
// the choices push.rs sends it), and the notices on the clock are handed to
// macOS ahead of time (`plan_clock`), which shows them at their time. What
// macOS showed meanwhile isn't told again (`settle_planned`, `os_showed`).

use super::nav::InboxSrc;
use super::*;
use wb_net::Status as NetStatus;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Kind {
    Direct,
    Mention,
    Reply,
    Channel,
    Huddle,
    Reaction,
    Assigned,
    Comment,
    TaskChange,
    Due,
    Reminder,
    Meeting,
    Goal,
    Member,
    Form,
    Connection,
}

#[derive(Clone, Debug)]
pub(super) struct Note {
    pub key: String,
    pub kind: Kind,
    pub title: String,
    pub body: String,
    /// What a click opens: "task:ID", "chat:CH", "chat:CH:THREAD",
    /// "meeting:ID", "goal:ID", "today", "inbox", "people", "together".
    pub target: String,
}

/// News older than this (a teammate's copy from days offline) is not announced.
const FRESH_SECS: i64 = 24 * 3600;
/// A huddle older than this is probably over.
const HUDDLE_FRESH_SECS: i64 = 5 * 60;
/// More new things at once than this become one summary.
const BURST: usize = 3;
/// How long the server connection may be down before it is announced.
const LOST_SECS: i64 = 30;
/// How often the clock is looked at.
const CLOCK_SECS: i64 = 20;
/// How many clock notices `fired` remembers.
const FIRED_KEEP: usize = 300;

#[derive(Default)]
pub struct NotifyRt {
    /// The web app: the person knows notifications stop with the tab
    /// (`app_hint`), or was told before.
    hinted: bool,
    seen: HashSet<String>,
    /// `seen` holds what was there at the start: only later things are news.
    pub(super) seeded: bool,
    /// The team's changes came in: look for news on the next frame.
    pub(super) pending: bool,
    /// What came in is a (re)connection's catch-up: what happened while
    /// this computer wasn't connected (the app closed, asleep, offline).
    /// It shows as unread and in the Inbox, so only a call still going on
    /// is announced; the rest is taken as seen.
    pub(super) catch_up: bool,
    /// When the clock was last looked at (`i64::MAX`: never again, for UI
    /// tests that must not depend on the time of day).
    pub(super) last_clock: i64,
    /// The window is not in front (as of the last frame).
    pub(super) away: bool,
    /// Everything announced, newest last (kept short; tests read it).
    pub(super) sent: Vec<Note>,
    /// What a click on the toast opens.
    /// (the toast text, the target): only while that toast shows.
    pub(super) toast_target: Option<(String, String)>,
    lost_since: Option<i64>,
    told_lost: bool,
    /// What macOS showed while the app was quit was taken as told (`settle_planned`).
    pub(super) settled: bool,
    /// The notices on the clock last handed to macOS (`plan_clock`).
    pub(super) planned: Option<Vec<crate::notifier::Planned>>,
}

impl NotifyRt {
    /// Another workspace opened: what was seen is the one left's (ids
    /// repeat between workspaces, so a message there with an id seen here
    /// would never be news). The first look here takes in what is there
    /// like a reconnect's catch-up: only a call going on is announced.
    pub(super) fn another_workspace(&mut self) {
        self.seen.clear();
        self.catch_up = true;
        self.pending = true;
        self.toast_target = None;
        // the connection lost (or told lost) was the one left's: the next
        // one's first connect isn't "connected again"
        self.lost_since = None;
        self.told_lost = false;
        // what was handed to macOS was the one left's notices (they stay
        // with macOS under that workspace's name, `os_clock_keys`)
        self.planned = None;
        // what macOS showed of this one's notices while another was open
        // isn't told again (`settle_planned`)
        self.settled = false;
    }
}

fn add(out: &mut Vec<(i64, Note)>, keys: &mut HashSet<String>, ts: i64, note: Note) {
    if keys.insert(note.key.clone()) {
        out.push((ts, note));
    }
}

/// Whether a notice with this key is still worth making: not one already
/// made (`keys`), nor one known already (`skip`), which would be thrown
/// away. Its text (names, previews) is only made when it is.
fn wants(keys: &HashSet<String>, skip: &HashSet<String>, key: &str) -> bool {
    !keys.contains(key) && !skip.contains(key)
}

/// A message's text cut to banner length (a picture, video or file says
/// which it is).
fn preview(m: &Message) -> String {
    // without its formatting marks
    let shown = super::chatfmt::plain(&super::chat::shown_text(m));
    let text = shown.trim();
    let text = if text.is_empty() && !m.attachments.is_empty() {
        sent_what(&m.attachments).to_string()
    } else {
        text.to_string()
    };
    cut(&text, 140)
}

/// What a message with only attachments says in a banner: a picture, a
/// video, both, or a file.
pub(super) fn sent_what(a: &[crate::model::Attachment]) -> &'static str {
    let has = |k: MediaKind| a.iter().any(|x| x.kind == k);
    if has(MediaKind::Audio) {
        tr("Sent a voice message")
    } else if has(MediaKind::File) {
        tr("Sent a file")
    } else if has(MediaKind::Video) && has(MediaKind::Image) {
        tr("Sent pictures and videos")
    } else if has(MediaKind::Video) {
        tr("Sent a video")
    } else {
        tr("Sent a picture")
    }
}

fn cut(s: &str, n: usize) -> String {
    truncate(&s.replace('\n', " "), n + 1)
}

/// The goal a notice's key is about ("goal:ID:...", "goalm:ID:...",
/// "goalrisk:ID:...").
fn goal_key(k: &str) -> Option<u64> {
    ["goal:", "goalm:", "goalrisk:"]
        .iter()
        .find_map(|p| k.strip_prefix(p))
        .and_then(|rest| rest.split(':').next())
        .and_then(|id| id.parse().ok())
}

/// How far ahead the clock notices are handed to macOS (`plan_clock`).
const PLAN_DAYS: i64 = 7;
/// The most handed over at once (macOS keeps 64 for an app).
const PLAN_MAX: usize = 60;
/// How long a handed-over notice whose time came is remembered as shown by
/// macOS, for the clock's next look (`os_showed`).
const PLAN_KEEP_SECS: i64 = 3600;

/// "Review starts in 10 minutes" and its agenda (or its time).
fn meeting_words(m: &Meeting, mins: i64) -> (String, String) {
    let title = if mins == 1 {
        trf!("{} starts in 1 minute", m.title)
    } else {
        trf!("{} starts in {} minutes", m.title, mins)
    };
    let body = if m.agenda.trim().is_empty() {
        m.time.clone()
    } else {
        cut(m.agenda.trim(), 140)
    };
    (title, body)
}

/// "Goal due today: Q4" (`days` 0) or tomorrow (1), with how far it is.
fn goal_due_words(g: &Goal, days: i64, progress: f32) -> (String, String) {
    let title = if days == 0 {
        trf!("Goal due today: {}", g.name)
    } else {
        trf!("Goal due tomorrow: {}", g.name)
    };
    (title, trf!("{}% done", super::more::pct_of(progress)))
}

/// "Goal at risk: Q4", with how far it is and the days left.
fn goal_risk_words(g: &Goal, progress: f32, left: i64) -> (String, String) {
    (
        trf!("Goal at risk: {}", g.name),
        trf!(
            "{}% done, {} days left",
            super::more::pct_of(progress),
            left.max(0)
        ),
    )
}

impl App {
    /// The name a message goes under: its author's, or the bot's that posted
    /// it (the workspace's own, a webhook).
    fn sender_name(&self, m: &Message) -> String {
        self.data.bot_of(m).unwrap_or_else(|| self.who(m.author))
    }

    /// Everything that is news for me in the data as it is, with when it
    /// happened (i64::MAX: not known). Turned-off kinds are left out, and
    /// comments and changes on tasks I don't watch unless `every_task`.
    pub(super) fn notify_candidates(
        &self,
        n: &NotifySettings,
        every_task: bool,
    ) -> Vec<(i64, Note)> {
        self.notify_candidates_but(n, every_task, &HashSet::new())
    }

    /// `notify_candidates` without the ones whose key is in `skip` (known
    /// already): after the first look most things are, and making their
    /// text for every message on every change was most of the work.
    pub(super) fn notify_candidates_but(
        &self,
        n: &NotifySettings,
        every_task: bool,
        skip: &HashSet<String>,
    ) -> Vec<(i64, Note)> {
        let me = self.data.me;
        let mut out = vec![];
        let mut keys = HashSet::new();
        let keywords = if n.mentions { n.keyword_list() } else { vec![] };
        // each key is written here first: most are known already, and made
        // into a string of their own only when they aren't (every message
        // is looked at on every change)
        use std::fmt::Write as _;
        let mut kb = String::new();
        // ---- chat: direct messages, channels set to everything, huddles, reactions
        for c in &self.data.channels {
            if !self.can_see(c) {
                continue;
            }
            let dm = c.kind == ChannelKind::Direct;
            // a direct message tells every message unless muted (a duplicate
            // copy as the one shown)
            let mode = match dm {
                true if n.dm_muted(c.id) || n.dm_muted(self.dm_primary(c)) => "nothing",
                true => "all",
                false => n.channel_mode(c.id),
            };
            if mode == "nothing" {
                continue;
            }
            let place = self.channel_label(c);
            for m in &c.messages {
                // the channel's copy of a thread reply: the reply itself is told
                // (the key is written only for a message that could be news)
                if !self.data.wrote(m) && m.imported.is_none() && m.thread_of.is_none() && {
                    kb.clear();
                    let _ = write!(kb, "chat:{}:{}", c.id, m.id);
                    wants(&keys, skip, &kb)
                } {
                    let key = kb.clone();
                    // a bot (the workspace's own, a webhook) posts under its own name
                    let who = self.sender_name(m);
                    let target = format!("chat:{}", c.id);
                    if m.call.is_some() {
                        if n.huddles {
                            let title = trf!("{} started a huddle", who);
                            let body = if dm {
                                tr("Join from the conversation").to_string()
                            } else {
                                trf!("Join in {}", place)
                            };
                            add(
                                &mut out,
                                &mut keys,
                                m.ts,
                                Note {
                                    key,
                                    kind: Kind::Huddle,
                                    title,
                                    body,
                                    target,
                                },
                            );
                        }
                    } else if dm {
                        if n.direct {
                            add(
                                &mut out,
                                &mut keys,
                                m.ts,
                                Note {
                                    key,
                                    kind: Kind::Direct,
                                    title: who,
                                    body: preview(m),
                                    target,
                                },
                            );
                        }
                    } else if mode == "all" {
                        // an @mention of me still comes as one (the Inbox's
                        // turn below would find this key taken)
                        let (kind, title) = if n.mentions && self.mentions_me(&m.text, &m.mentions)
                        {
                            (
                                Kind::Mention,
                                trf!("{} mentioned you in {}", who, format!("#{}", c.name)),
                            )
                        } else {
                            (Kind::Channel, trf!("{} in {}", who, place))
                        };
                        add(
                            &mut out,
                            &mut keys,
                            m.ts,
                            Note {
                                key,
                                kind,
                                title,
                                body: preview(m),
                                target,
                            },
                        );
                    } else if let Some(word) = self.keyword_hit(m, &keywords) {
                        add(
                            &mut out,
                            &mut keys,
                            m.ts,
                            Note {
                                key,
                                kind: Kind::Mention,
                                title: trf!("{} said \"{}\" in {}", who, word, place),
                                body: preview(m),
                                target,
                            },
                        );
                    }
                }
                // keywords in a channel's threads
                if !dm && mode != "nothing" {
                    for r in m
                        .replies
                        .iter()
                        .filter(|r| !self.data.wrote(r) && r.imported.is_none())
                    {
                        kb.clear();
                        let _ = write!(kb, "chat:{}:{}", c.id, r.id);
                        if !wants(&keys, skip, &kb) {
                            continue;
                        }
                        let key = kb.clone();
                        if let Some(word) = self.keyword_hit(r, &keywords) {
                            add(
                                &mut out,
                                &mut keys,
                                r.ts,
                                Note {
                                    key,
                                    kind: Kind::Mention,
                                    title: trf!(
                                        "{} said \"{}\" in {}",
                                        self.sender_name(r),
                                        word,
                                        place
                                    ),
                                    body: preview(r),
                                    target: format!("chat:{}:{}", c.id, m.id),
                                },
                            );
                        }
                    }
                }
                if dm && n.direct {
                    for r in m
                        .replies
                        .iter()
                        .filter(|r| !self.data.wrote(r) && r.imported.is_none())
                    {
                        kb.clear();
                        let _ = write!(kb, "chat:{}:{}", c.id, r.id);
                        if !wants(&keys, skip, &kb) {
                            continue;
                        }
                        let key = kb.clone();
                        add(
                            &mut out,
                            &mut keys,
                            r.ts,
                            Note {
                                key,
                                kind: Kind::Direct,
                                title: self.sender_name(r),
                                body: preview(r),
                                target: format!("chat:{}:{}", c.id, m.id),
                            },
                        );
                    }
                }
                if n.reactions {
                    for (msg, thread) in
                        std::iter::once((m, None)).chain(m.replies.iter().map(|r| (r, Some(m.id))))
                    {
                        if msg.author != me {
                            continue;
                        }
                        for re in &msg.reactions {
                            for u in re.users.iter().filter(|u| **u != me) {
                                kb.clear();
                                let _ = write!(kb, "react:{}:{}:{}:{}", c.id, msg.id, re.emoji, u);
                                if !wants(&keys, skip, &kb) {
                                    continue;
                                }
                                let key = kb.clone();
                                let target = thread
                                    .map(|t| format!("chat:{}:{}", c.id, t))
                                    .unwrap_or_else(|| format!("chat:{}", c.id));
                                let title =
                                    trf!("{} reacted {} to your message", self.who(*u), re.emoji);
                                add(
                                    &mut out,
                                    &mut keys,
                                    i64::MAX,
                                    Note {
                                        key,
                                        kind: Kind::Reaction,
                                        title,
                                        body: preview(msg),
                                        target,
                                    },
                                );
                            }
                        }
                    }
                }
            }
        }
        // ---- the Inbox: mentions, thread replies, assignments, comments and changes on my tasks
        let my_name = self
            .data
            .member(me)
            .map(|m| m.shown().to_string())
            .unwrap_or_default();
        for it in self.inbox_items().iter() {
            if (it.author == me && it.bot.is_none()) || it.imported {
                continue;
            }
            // (the key looked at first, and the rest made only when wanted)
            let key: &str = match it.src {
                // two lines in the same second by the same person share an Inbox key
                InboxSrc::Task(_) => {
                    kb.clear();
                    let _ = write!(kb, "task:{}:{}", it.key, it.text);
                    &kb
                }
                InboxSrc::Chat { .. } | InboxSrc::Board { .. } | InboxSrc::Doc { .. } => &it.key,
            };
            if !wants(&keys, skip, key) {
                continue;
            }
            let key = key.to_string();
            let target = match it.src {
                InboxSrc::Task(id) => format!("task:{}", id),
                InboxSrc::Board { board, comment, .. } => format!("wb:{}:{}", board, comment),
                InboxSrc::Doc { doc, comment, .. } => format!("doc:{}:{}", doc, comment),
                InboxSrc::Chat { ch, thread, .. } => {
                    if self.data.channels.iter().any(|c| {
                        c.id == ch
                            && match c.kind {
                                ChannelKind::Channel => n.channel_mode(ch) == "nothing",
                                ChannelKind::Direct => {
                                    n.dm_muted(ch) || n.dm_muted(self.dm_primary(c))
                                }
                            }
                    }) {
                        continue;
                    }
                    thread
                        .map(|t| format!("chat:{}:{}", ch, t))
                        .unwrap_or_else(|| format!("chat:{}", ch))
                }
            };
            let who = it.bot.clone().unwrap_or_else(|| self.who(it.author));
            let task = match it.src {
                InboxSrc::Task(id) => self.task(id),
                _ => None,
            };
            let mine = every_task || task.is_some_and(|t| self.my_task(t));
            let (kind, title, body) = if let (InboxSrc::Doc { .. }, true) = (it.src, it.mention) {
                if !n.mentions {
                    continue;
                }
                (
                    Kind::Mention,
                    trf!("{} mentioned you in {}", who, it.title),
                    cut(&it.text, 140),
                )
            } else if let InboxSrc::Doc { comment, item, .. } = it.src {
                // told with comments on my tasks, by the same choice
                if !n.comments {
                    continue;
                }
                (
                    Kind::Comment,
                    if comment == item {
                        trf!("{} commented on {}", who, it.title)
                    } else {
                        trf!("{} replied to a comment on {}", who, it.title)
                    },
                    cut(&it.text, 140),
                )
            } else if it.mention {
                if !n.mentions {
                    continue;
                }
                (
                    Kind::Mention,
                    trf!("{} mentioned you in {}", who, it.title),
                    cut(&it.text, 140),
                )
            } else if it.reply {
                if !n.replies {
                    continue;
                }
                (
                    Kind::Reply,
                    if matches!(it.src, InboxSrc::Board { .. }) {
                        trf!("{} replied to your comment on {}", who, it.title)
                    } else {
                        trf!("{} replied in {}", who, it.title)
                    },
                    cut(&it.text, 140),
                )
            } else if it.assigned {
                if !n.assigned {
                    continue;
                }
                (
                    Kind::Assigned,
                    trf!("{} assigned you a task", who),
                    it.title.clone(),
                )
            } else if it.comment && task.is_some() {
                if !(n.comments && mine) {
                    continue;
                }
                (
                    Kind::Comment,
                    trf!("{} commented on {}", who, it.title),
                    cut(&it.text, 140),
                )
            } else if task.is_some() {
                let t = &it.text;
                let change = t.starts_with("changed status")
                    || t.starts_with("changed due date")
                    || t.starts_with("set priority")
                    || (!my_name.is_empty() && *t == format!("removed assignee {}", my_name));
                if !(n.task_changes && mine && change) {
                    continue;
                }
                (
                    Kind::TaskChange,
                    it.title.clone(),
                    crate::i18n::history_line(&who, t),
                )
            } else {
                continue;
            };
            add(
                &mut out,
                &mut keys,
                it.ts,
                Note {
                    key,
                    kind,
                    title,
                    body,
                    target,
                },
            );
        }
        // ---- people joining (for owners and admins)
        if n.team && self.i_manage() {
            for m in self
                .data
                .members
                .iter()
                .filter(|m| m.id != me && !m.invited)
            {
                let key = format!("member:{}", m.id);
                if !wants(&keys, skip, &key) {
                    continue;
                }
                let title = trf!("{} joined {}", m.shown(), self.data.workspace);
                add(
                    &mut out,
                    &mut keys,
                    i64::MAX,
                    Note {
                        key,
                        kind: Kind::Member,
                        title,
                        body: tr("Say hello in a direct message").into(),
                        target: "people".into(),
                    },
                );
            }
        }
        // ---- answers to my forms
        if n.forms {
            let mine: Vec<&Form> = self
                .data
                .extra
                .forms
                .iter()
                .filter(|f| f.owner == me)
                .collect();
            if !mine.is_empty() {
                for t in &self.data.tasks {
                    for a in t.activity.iter().filter(|a| a.author != me && !a.comment) {
                        let Some(name) = a.text.strip_prefix("submitted the form ") else {
                            continue;
                        };
                        // the form the task says it answers; by its name for
                        // answers from apps that didn't keep that
                        let to_me = match t.form.or_else(|| {
                            crate::app::more::old_answer_form(
                                &self.data.extra.forms,
                                name,
                                t.list_id,
                            )
                        }) {
                            Some(id) => mine.iter().any(|f| f.id == id),
                            // several of that name and the List doesn't tell
                            // which (as before forms were told apart): any of mine
                            None => mine.iter().any(|f| f.name == name),
                        };
                        kb.clear();
                        let _ = write!(kb, "form:{}", t.id);
                        if to_me && wants(&keys, skip, &kb) {
                            let key = kb.clone();
                            let name = if name.trim().is_empty() {
                                tr("Untitled form")
                            } else {
                                name
                            };
                            let title = trf!("New answer to {}", name);
                            let body = trf!("{} answered: {}", self.who(a.author), t.name);
                            add(
                                &mut out,
                                &mut keys,
                                a.ts,
                                Note {
                                    key,
                                    kind: Kind::Form,
                                    title,
                                    body,
                                    target: format!("task:{}", t.id),
                                },
                            );
                        }
                    }
                }
            }
        }
        out
    }

    /// Looks for news after the team's changes came in. The first look only
    /// remembers what is there.
    /// The keyword (of mine, `NotifySettings::keywords`) a message has when
    /// it doesn't already mention me (that is told as a mention).
    fn keyword_hit(&self, m: &Message, keywords: &[String]) -> Option<String> {
        if keywords.is_empty() {
            return None;
        }
        if self.mentions_me(&m.text, &m.mentions) {
            return None;
        }
        wb_sync::mentions::has_keyword(&m.text, keywords)
    }

    pub(super) fn notify_scan(&mut self) {
        let now = now_ts();
        let mine = self.data.extra.notify.clone();
        // what is known already would be passed over below: not made at all
        // (the first look remembers everything there is)
        let empty = HashSet::new();
        let known = if self.notify_rt.seeded {
            &self.notify_rt.seen
        } else {
            &empty
        };
        let found = self.notify_candidates_but(&mine, false, known);
        // every key, whatever the settings and watched tasks: turning a kind
        // or a task's updates on later must not bring back old things as news
        let all: Vec<String> = self
            .notify_candidates_but(&NotifySettings::everything(), true, known)
            .into_iter()
            .map(|(_, n)| n.key)
            .collect();
        if !self.notify_rt.seeded {
            self.notify_rt.seen = all
                .into_iter()
                .chain(found.into_iter().map(|(_, n)| n.key))
                .collect();
            self.notify_rt.seeded = true;
            self.notify_rt.pending = false;
            self.notify_rt.catch_up = false;
            return;
        }
        self.notify_rt.pending = false;
        let catch_up = std::mem::take(&mut self.notify_rt.catch_up);
        let mut fresh = vec![];
        for (ts, note) in found {
            if !self.notify_rt.seen.insert(note.key.clone()) {
                continue;
            }
            let limit = if note.kind == Kind::Huddle {
                HUDDLE_FRESH_SECS
            } else {
                FRESH_SECS
            };
            if ts != i64::MAX && now - ts > limit {
                continue;
            }
            fresh.push(note);
        }
        self.notify_rt.seen.extend(all);
        if catch_up {
            fresh.retain(|n| n.kind == Kind::Huddle);
        }
        // a huddle I'm in already, here or on my phone, doesn't ring (it
        // stays seen, so it doesn't ring once I leave either)
        if let Some(ch) = self.huddle_of(self.data.me).flatten() {
            let target = format!("chat:{}", ch);
            fresh.retain(|n| !(n.kind == Kind::Huddle && n.target == target));
        }
        // what I'm looking at right now isn't news
        let focused = !self.notify_rt.away;
        fresh.retain(|n| {
            !(focused && self.target_visible(&n.target)) && !self.mini_shows(&n.target)
        });
        if fresh.len() > BURST {
            // a big batch (back from offline): one summary, and calls on their own
            let (calls, rest): (Vec<Note>, Vec<Note>) =
                fresh.into_iter().partition(|n| n.kind == Kind::Huddle);
            for c in calls {
                self.deliver(c);
            }
            if !rest.is_empty() {
                let urgent = rest
                    .iter()
                    .any(|n| matches!(n.kind, Kind::Direct | Kind::Mention));
                let title = trf!("{} new notifications", rest.len());
                // who and what they said, not just who
                let body = rest
                    .iter()
                    .take(3)
                    .map(|n| {
                        if n.body.is_empty() {
                            n.title.clone()
                        } else {
                            format!("{}: {}", n.title, cut(&n.body, 60))
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                self.deliver(Note {
                    key: format!("burst:{}", now),
                    kind: if urgent { Kind::Mention } else { Kind::Comment },
                    title,
                    body,
                    target: "inbox".into(),
                });
            }
        } else {
            for n in fresh {
                self.deliver(n);
            }
        }
    }

    /// Whether what a notice opens is on screen now.
    pub(super) fn target_visible(&self, target: &str) -> bool {
        let mut p = target.split(':');
        match (p.next(), p.next().and_then(|x| x.parse::<u64>().ok())) {
            (Some("chat"), Some(ch)) => {
                let open = self.section == Section::Chat
                    && self
                        .chat
                        .open
                        .is_some_and(|o| self.same_conversation(o, ch));
                match p.next().and_then(|x| x.parse::<u64>().ok()) {
                    // a thread's: only that thread open, beside its
                    // conversation or in a window of its own
                    Some(thread) => {
                        self.chat.thread_open == Some(thread)
                            && (open
                                || self
                                    .chat
                                    .thread_window
                                    .is_some_and(|w| self.same_conversation(w, ch)))
                    }
                    None => open,
                }
            }
            (Some("task"), Some(id)) => self.open_task == Some(id),
            (Some("wb"), Some(board)) => {
                let comment = p.next().and_then(|x| x.parse::<u64>().ok());
                self.section == Section::Whiteboards
                    && self
                        .sweep
                        .wb
                        .talk
                        .open
                        .is_some_and(|o| Some(o) == comment.map(|c| (board, c)))
            }
            _ => false,
        }
    }

    /// Whether conversation `shown` shows channel `ch`: it is `ch`, or `ch`
    /// is a duplicate copy of the same direct message shown in it.
    fn same_conversation(&self, shown: u64, ch: u64) -> bool {
        shown == ch
            || self
                .data
                .channels
                .iter()
                .find(|c| c.id == shown)
                .is_some_and(|c| self.conversation(c).iter().any(|d| d.id == ch))
    }

    /// Whether the small window shows what a notice opens, and is looked
    /// at: in front, or with the app in front (it stays above it), and not
    /// in the Dock.
    pub(super) fn mini_shows(&self, target: &str) -> bool {
        let mut p = target.split(':');
        let (Some("chat"), Some(ch)) = (p.next(), p.next().and_then(|x| x.parse::<u64>().ok()))
        else {
            return false;
        };
        // it shows no threads, only how many replies they have
        if p.next().is_some() {
            return false;
        }
        let Some(m) = self.mini.channel else {
            return false;
        };
        (self.mini.focused || !self.notify_rt.away)
            && !self.mini.minimized
            && self.same_conversation(m, ch)
    }

    /// No notifications at `ts`: paused by hand ("Mute notifications") or
    /// in the scheduled quiet hours.
    pub(crate) fn paused_at(&self, ts: i64) -> bool {
        self.data.extra.muted_until > ts || self.data.extra.notify.quiet_at(ts)
    }

    /// No notifications now (`paused_at`).
    pub(crate) fn notify_paused(&self) -> bool {
        self.paused_at(now_ts())
    }

    /// Announces one thing.
    pub(super) fn deliver(&mut self, note: Note) {
        let now = now_ts();
        let n = self.data.extra.notify.clone();
        if self.paused_at(now) {
            return;
        }
        self.notify_rt.sent.push(note.clone());
        if self.notify_rt.sent.len() > 100 {
            self.notify_rt.sent.remove(0);
        }
        if !self.notify_rt.away {
            let text = if note.body.is_empty() {
                note.title.clone()
            } else {
                format!("{}: {}", note.title, cut(&note.body, 80))
            };
            self.notify_rt.toast_target = Some((text.clone(), note.target.clone()));
            self.toast = Some((text, now));
            if n.sound && self.persist && !matches!(note.kind, Kind::Connection) {
                crate::notifier::play_sound();
            }
            return;
        }
        if !self.persist {
            return;
        }
        if n.desktop {
            let from = self.note_sender(&note);
            crate::notifier::post(
                &note.title,
                &note.body,
                &self.banner_target(&note.target),
                n.sound && note.kind != Kind::Connection,
                from.as_ref(),
            );
        }
        match note.kind {
            // a call in a direct message rings until seen
            Kind::Huddle if self.dm_target(&note.target) => crate::notifier::bounce(true),
            Kind::Direct | Kind::Mention | Kind::Huddle => crate::notifier::bounce(false),
            _ => {}
        }
    }

    /// What a click on a banner opens: `target` in this workspace
    /// (`watch::target_in`), so a click after another workspace was opened
    /// still opens it here, not what has the same id there (ids repeat
    /// between workspaces). A target naming its workspace already stays.
    pub(super) fn banner_target(&self, target: &str) -> String {
        if target.starts_with("push:") || super::watch::split_target(target).is_some() {
            return target.to_string();
        }
        super::watch::target_in(&self.ws_file, target)
    }

    /// Who a message's notice is from, for a banner with their photo and
    /// the channel under their name (src/notifier.rs `Sender`): direct
    /// messages, channel messages, mentions, keywords and thread replies,
    /// whose key is "chat:CH:MSG". The same people and conversations as the
    /// team server's pushes (server/src/push.rs `sender_card`, the
    /// notification extension's MessageSender), so both make one thread.
    pub(super) fn note_sender(&self, note: &Note) -> Option<crate::notifier::Sender> {
        if !matches!(
            note.kind,
            Kind::Direct | Kind::Channel | Kind::Mention | Kind::Reply
        ) {
            return None;
        }
        let mut parts = note.key.strip_prefix("chat:")?.split(':');
        let ch: u64 = parts.next()?.parse().ok()?;
        let id: u64 = parts.next()?.parse().ok()?;
        let c = self.data.channels.iter().find(|c| c.id == ch)?;
        let m = c
            .messages
            .iter()
            .flat_map(|m| std::iter::once(m).chain(m.replies.iter()))
            .find(|m| m.id == id)?;
        let ws = super::push::ws_key(&self.ws_file).unwrap_or_default();
        let (person, name, photo) = match self.data.bot_of(m) {
            Some(bot) => (format!("{}/bot-{}", ws, bot), bot, self.bot_photo(m)),
            None => (
                format!("{}/member-{}", ws, m.author),
                self.who(m.author),
                self.data
                    .member(m.author)
                    .and_then(|p| p.photo.as_ref())
                    .and_then(|a| self.files.local(&a.file))
                    .map(crate::notifier::Photo::File),
            ),
        };
        Some(crate::notifier::Sender {
            person,
            name,
            photo,
            place: (c.kind == ChannelKind::Channel).then(|| format!("#{}", c.name)),
            conversation: format!("{}/ch-{}", ws, ch),
        })
    }

    fn dm_target(&self, target: &str) -> bool {
        let ch = target.split(':').nth(1).and_then(|x| x.parse::<u64>().ok());
        target.starts_with("chat:")
            && self
                .data
                .channels
                .iter()
                .any(|c| Some(c.id) == ch && c.kind == ChannelKind::Direct)
    }

    /// Opens what a notice is about (a banner click, a toast click).
    pub(super) fn open_target(&mut self, target: &str) {
        // a banner the server pushed while the app was quit (push.rs)
        if let Some(rest) = target.strip_prefix("push:") {
            let t = self.open_pushed(rest);
            return self.open_target(&t);
        }
        // from another workspace (watch.rs)
        if let Some((file, inner)) = super::watch::split_target(target) {
            let (file, inner) = (file.to_string(), inner.to_string());
            return self.open_in_workspace(&file, &inner);
        }
        let mut p = target.split(':');
        let what = p.next().unwrap_or("");
        let a = p.next().and_then(|x| x.parse::<u64>().ok());
        let b = p.next().and_then(|x| x.parse::<u64>().ok());
        match (what, a) {
            ("task", Some(id)) if self.task(id).is_some() => self.actions.push(Action::Open(id)),
            ("chat", Some(ch)) => self.open_chat_at(ch, b),
            ("wb", Some(board)) => self.open_board_comment(board, b.unwrap_or(0)),
            ("doc", Some(doc)) => self.open_doc_comment(doc, b.unwrap_or(0)),
            ("meeting", Some(id)) => {
                self.section = Section::Meetings;
                self.meeting_open = Some(id);
            }
            ("goal", Some(id)) => {
                self.section = Section::Goals;
                self.goal.open = Some(id);
            }
            ("reminder", Some(id)) => match self
                .data
                .extra
                .reminders
                .iter()
                .find(|r| r.id == id)
                .cloned()
            {
                Some(r) if r.task.is_some() || r.message.is_some() => self.open_reminder(&r),
                _ => self.actions.push(Action::Go(Location::Inbox)),
            },
            ("today", _) => self.actions.push(Action::Go(Location::TodayOverdue)),
            ("people", _) => self.section = Section::People,
            ("together", _) => self.modal = Some(self.together_modal()),
            _ => self.actions.push(Action::Go(Location::Inbox)),
        }
    }

    fn fired(&self, key: &str) -> bool {
        self.data.extra.notify.fired.iter().any(|k| k == key)
    }

    fn mark_fired(&mut self, key: String) {
        let goals: std::collections::HashSet<u64> =
            self.data.extra.goals.iter().map(|g| g.id).collect();
        let f = &mut self.data.extra.notify.fired;
        f.push(key);
        if f.len() > FIRED_KEEP {
            // the oldest go, but not a goal's while the goal is there:
            // "far behind" (once per due date) and a milestone (once ever)
            // would otherwise be told again months later
            let mut extra = f.len() - FIRED_KEEP;
            f.retain(|k| {
                let keep = goal_key(k).is_some_and(|id| goals.contains(&id));
                if extra > 0 && !keep {
                    extra -= 1;
                    false
                } else {
                    true
                }
            });
        }
        self.dirty = true;
    }

    /// Notices on the clock: my tasks due today, meetings about to start,
    /// goals coming due. `now` is passed in so tests can move the clock.
    pub(super) fn notify_clock(&mut self, now: i64) {
        self.goal_watch(now);
        let n = self.data.extra.notify.clone();
        let me = self.data.me;
        let local = local(now).unwrap_or_else(chrono::Local::now);
        let day = local.date_naive();
        let after_due_time = parse_time_of_day(&n.due_time).is_some_and(|at| local.time() >= at);
        // ---- tasks due today and overdue, once a day
        let key = format!("due:{}", day);
        if n.due && after_due_time && !self.fired(&key) {
            self.mark_fired(key.clone());
            if let Some((title, body)) = self.due_summary(day, local.naive_local()) {
                self.clock_deliver(
                    Note {
                        key,
                        kind: Kind::Due,
                        title,
                        body,
                        target: "today".into(),
                    },
                    now,
                );
            }
        }
        // ---- my tasks with a due time, when that time comes (one missed
        // by more than an hour, the app being closed, is left to the daily
        // notice above)
        if n.due {
            let now_dt = local.naive_local();
            let due_now: Vec<(u64, String, String, String)> = self
                .data
                .tasks
                .iter()
                .filter(|t| t.assignees.contains(&me) && !t.archived && !self.data.is_closed(t))
                .filter_map(|t| {
                    let (d, at) = (t.due?, t.due_at()?);
                    let when = d.and_time(at);
                    (when <= now_dt && now_dt - when < chrono::Duration::hours(1)).then(|| {
                        (
                            t.id,
                            t.name.clone(),
                            fmt_when(d, Some(at)),
                            when.format("%Y-%m-%dT%H:%M").to_string(),
                        )
                    })
                })
                .collect();
            for (id, name, when, stamp) in due_now {
                let key = format!("due-at:{}:{}", id, stamp);
                if self.fired(&key) {
                    continue;
                }
                self.mark_fired(key.clone());
                self.clock_deliver(
                    Note {
                        key,
                        kind: Kind::Due,
                        title: trf!("{} is due now", name),
                        body: trf!("Due {}", when),
                        target: format!("task:{}", id),
                    },
                    now,
                );
            }
        }
        // ---- meetings about to start
        if n.meetings {
            let lead = n.meeting_minutes.max(1) as i64 * 60;
            let soon: Vec<Meeting> = self
                .data
                .extra
                .meetings
                .iter()
                .filter(|m| m.attendees.contains(&me))
                .cloned()
                .collect();
            for m in soon {
                let Some(start) = parse_time_of_day(&m.time).and_then(|at| local_ts(m.date, at))
                else {
                    continue;
                };
                let key = format!("meeting:{}:{}T{}", m.id, m.date, m.time);
                if now >= start - lead && now < start && !self.fired(&key) {
                    self.mark_fired(key.clone());
                    let mins = ((start - now + 59) / 60).max(1);
                    let (title, body) = meeting_words(&m, mins);
                    self.clock_deliver(
                        Note {
                            key,
                            kind: Kind::Meeting,
                            title,
                            body,
                            target: format!("meeting:{}", m.id),
                        },
                        now,
                    );
                }
            }
        }
        // ---- my goals due tomorrow and today
        if n.goals && after_due_time {
            let goals: Vec<Goal> = self
                .data
                .extra
                .goals
                .iter()
                .filter(|g| g.owner == me && g.due.is_some())
                .cloned()
                .collect();
            for g in goals {
                let due = g.due.unwrap();
                let days = (due - day).num_days();
                if !(0..=1).contains(&days) || self.goal_progress(&g) >= 1.0 {
                    continue;
                }
                let key = format!("goal:{}:{}:{}", g.id, due, days);
                if self.fired(&key) {
                    continue;
                }
                self.mark_fired(key.clone());
                let (title, body) = goal_due_words(&g, days, self.goal_progress(&g));
                self.clock_deliver(
                    Note {
                        key,
                        kind: Kind::Goal,
                        title,
                        body,
                        target: format!("goal:{}", g.id),
                    },
                    now,
                );
            }
        }
        // ---- my goals passing a milestone (one I didn't record myself:
        // those show on the goal's page), and falling far behind
        if n.goal_milestones || (n.goal_risk && after_due_time) {
            let goals: Vec<Goal> = self
                .data
                .extra
                .goals
                .iter()
                .filter(|g| g.owner == me)
                .cloned()
                .collect();
            for g in goals {
                let p = self.goal_progress(&g);
                let pct = super::more::pct_of(p);
                if n.goal_milestones {
                    for e in &g.log {
                        let GoalChange::Milestone(m) = e.what else {
                            continue;
                        };
                        // news, not history: a day old at most
                        if e.who == me || now - e.ts > 86_400 {
                            continue;
                        }
                        let key = format!("goalm:{}:{}", g.id, m);
                        if self.fired(&key) {
                            continue;
                        }
                        self.mark_fired(key.clone());
                        let (title, body) = if m >= 100 {
                            (
                                trf!("Goal achieved: {}", g.name),
                                tr("All targets met").to_string(),
                            )
                        } else {
                            (trf!("{} reached {}%", g.name, m), trf!("{}% done", pct))
                        };
                        self.deliver(Note {
                            key,
                            kind: Kind::Goal,
                            title,
                            body,
                            target: format!("goal:{}", g.id),
                        });
                    }
                }
                if n.goal_risk && after_due_time && g.pace(p, day) == Some(Pace::AtRisk) {
                    let Some(due) = g.due else {
                        continue;
                    };
                    let key = format!("goalrisk:{}:{}", g.id, due);
                    if self.fired(&key) {
                        continue;
                    }
                    self.mark_fired(key.clone());
                    let (title, body) = goal_risk_words(&g, p, (due - day).num_days());
                    self.clock_deliver(
                        Note {
                            key,
                            kind: Kind::Goal,
                            title,
                            body,
                            target: format!("goal:{}", g.id),
                        },
                        now,
                    );
                }
            }
        }
    }

    /// The team server connection: announced when it has been down a while,
    /// and when it comes back after that.
    pub(super) fn notify_connection(&mut self, now: i64) {
        let on_server = self.on_server();
        let status = self.sync_rt.net_status.clone();
        match status {
            Some(NetStatus::Connected) => {
                self.notify_rt.lost_since = None;
                if std::mem::take(&mut self.notify_rt.told_lost)
                    && self.data.extra.notify.connection
                {
                    self.deliver(Note {
                        key: format!("net:back:{}", now),
                        kind: Kind::Connection,
                        title: tr("Connected to the team server again").into(),
                        body: tr("Your changes are being shared again.").into(),
                        target: "together".into(),
                    });
                }
            }
            Some(NetStatus::Reconnecting(_)) if on_server => {
                let since = *self.notify_rt.lost_since.get_or_insert(now);
                if now - since >= LOST_SECS && !self.notify_rt.told_lost {
                    self.notify_rt.told_lost = true;
                    if self.data.extra.notify.connection {
                        self.deliver(Note {
                            key: format!("net:lost:{}", now),
                            kind: Kind::Connection,
                            title: tr("Lost the connection to the team server").into(),
                            body: tr("Keep working: your changes are shared when it comes back.")
                                .into(),
                            target: "together".into(),
                        });
                    }
                }
            }
            _ => {}
        }
    }

    /// The number on the Dock icon: the Inbox badge plus unread direct
    /// messages, unread messages in the channels set to notify about every
    /// message, and the other workspaces' notes, also while notifications
    /// are paused.
    pub(super) fn dock_count(&self) -> usize {
        if !self.data.extra.notify.dock_badge {
            return 0;
        }
        self.unread_total()
    }

    /// The Dock's number whether or not it is shown there (the desktop
    /// widgets show it too, widget_feed.rs).
    pub(super) fn unread_total(&self) -> usize {
        let me = self.data.me;
        let dms: usize = self
            .data
            .channels
            .iter()
            .filter(|c| c.kind == ChannelKind::Direct && c.members.contains(&me))
            .filter(|c| !self.reading_now(c))
            // the sidebar's rule: messages not seen by id, so a late one
            // (its author's clock behind) still counts and a read one doesn't
            .map(|c| self.unread_here(c))
            .sum();
        // and what came in for me in the other workspaces (the workspace
        // button's red number), so the Dock and the app switcher don't read
        // "nothing" while the app shows some
        self.inbox_badge() + dms + self.loud_unread() + self.ws_unread_total()
    }

    /// The web app, once in this browser: its notifications stop with the
    /// tab, which the person can't know when they allow them.
    pub(super) fn app_hint(&mut self) {
        if self.notify_rt.hinted
            || self.login.is_some()
            || !self.on_team_server()
            || crate::os::app_to_get().is_none()
            || !crate::notifier::browser_allows()
        {
            return;
        }
        self.notify_rt.hinted = true;
        let told = Data::dir().join("told-tab-notices");
        if self.persist && told.fs_exists() {
            return;
        }
        if self.persist {
            let _ = crate::model::write_file_atomic(&told, b"1");
        }
        self.toast(tr("Notifications come while this tab is open. To get them always, get the app from the profile menu."));
    }

    /// Once a frame: banner clicks, news after changes came in, the clock,
    /// the Dock badge and the desktop widgets.
    pub(super) fn notify_tick(&mut self, ctx: Option<&egui::Context>) {
        if let Some(ctx) = ctx {
            // the thread's own window in front counts as the app's (the
            // small window doesn't: notices for other conversations would
            // go to the main window's toast, behind another app; its own
            // conversation is quiet by `mini_shows`)
            self.notify_rt.away = !ctx.input(|i| i.viewport().focused.unwrap_or(true))
                && !self.chat.thread_window_focused;
        }
        self.app_hint();
        for target in crate::notifier::take_clicked() {
            self.open_target(&target);
        }
        if !self.notify_rt.seeded || self.notify_rt.pending {
            self.notify_scan();
        }
        let now = now_ts();
        self.settle_planned(now);
        self.notify_connection(now);
        if now - self.notify_rt.last_clock >= CLOCK_SECS {
            self.notify_rt.last_clock = now;
            self.roll_meetings(now);
            self.notify_clock(now);
            self.plan_clock(now, false);
        }
        if self.persist {
            let unread = self.unread_total();
            self.widget_tick(unread);
            let c = if self.data.extra.notify.dock_badge {
                unread
            } else {
                0
            };
            crate::notifier::set_badge(&if c == 0 {
                String::new()
            } else if c > 99 {
                "99+".into()
            } else {
                c.to_string()
            });
        }
        if let Some(ctx) = ctx {
            ctx.request_repaint_after(std::time::Duration::from_secs(CLOCK_SECS as u64));
        }
    }
}

impl App {
    /// The once-a-day notice of my tasks due on `day` and overdue by then,
    /// at the moment `at`: (title, the first names), None when there are none.
    pub(super) fn due_summary(
        &self,
        day: chrono::NaiveDate,
        at: chrono::NaiveDateTime,
    ) -> Option<(String, String)> {
        let me = self.data.me;
        let mine: Vec<&Task> = self
            .data
            .tasks
            .iter()
            .filter(|t| {
                t.assignees.contains(&me)
                    && !t.archived
                    && !self.data.is_closed(t)
                    && t.due.is_some_and(|d| d <= day)
            })
            .collect();
        if mine.is_empty() {
            return None;
        }
        // due today with a time that has passed counts as overdue
        let today_n = mine
            .iter()
            .filter(|t| t.due == Some(day) && !t.is_overdue_at(at))
            .count();
        let late = mine.len() - today_n;
        let title = match (today_n, late) {
            (1, 0) => tr("1 task is due today").to_string(),
            (d, 0) => trf!("{} tasks are due today", d),
            (0, 1) => tr("1 overdue task").to_string(),
            (0, l) => trf!("{} overdue tasks", l),
            (d, l) => trf!("{} due today, {} overdue", d, l),
        };
        let body = mine
            .iter()
            .take(3)
            .map(|t| t.name.clone())
            .collect::<Vec<_>>()
            .join(", ");
        Some((title, body))
    }

    /// Announces a notice on the clock, unless macOS has just shown it
    /// (handed over ahead of time, `plan_clock`) while the app wasn't in
    /// front. In front, macOS keeps it to itself and the toast tells it.
    pub(super) fn clock_deliver(&mut self, note: Note, now: i64) {
        if self.notify_rt.away && self.os_showed(&note.key, now) {
            return;
        }
        self.deliver(note);
    }

    /// Whether the notice `key` was handed to macOS and its time has come.
    pub(super) fn os_showed(&self, key: &str, now: i64) -> bool {
        self.data
            .extra
            .notify
            .scheduled
            .iter()
            .any(|(k, at)| k == key && *at <= now)
    }

    /// Once, when the app starts: what macOS showed while it was quit (handed
    /// over and its time came) isn't told again.
    pub(super) fn settle_planned(&mut self, now: i64) {
        if std::mem::replace(&mut self.notify_rt.settled, true) {
            return;
        }
        // nothing was handed over where nothing keeps it (Windows): what
        // came due meanwhile is told by the clock
        if !crate::notifier::KEEPS_PLANNED {
            return;
        }
        let shown: Vec<String> = self
            .data
            .extra
            .notify
            .scheduled
            .iter()
            .filter(|(_, at)| *at <= now)
            .map(|(k, _)| k.clone())
            .collect();
        for key in shown {
            match key
                .strip_prefix("reminder:")
                .and_then(|id| id.parse::<u64>().ok())
            {
                Some(id) => {
                    if let Some(r) = self.data.extra.reminders.iter_mut().find(|r| r.id == id) {
                        r.alerted = true;
                        self.dirty = true;
                    }
                }
                None if !self.fired(&key) => self.mark_fired(key),
                None => {}
            }
        }
    }

    /// The notices on the clock still to come in the next PLAN_DAYS, as
    /// `notify_clock` and `reminder_tick` will word them, soonest first:
    /// what macOS shows at their time, also while the app is quit. None
    /// when banners are off.
    pub(super) fn clock_plan(&self, now: i64) -> Vec<crate::notifier::Planned> {
        let n = &self.data.extra.notify;
        if !n.desktop {
            return vec![];
        }
        let me = self.data.me;
        let end = now + PLAN_DAYS * 86_400;
        let Some(local) = local(now) else {
            return vec![];
        };
        let today = local.date_naive();
        let due_time = parse_time_of_day(&n.due_time);
        let mut out: Vec<crate::notifier::Planned> = vec![];
        let mut add = |key: String, at: i64, title: String, body: String, target: String| {
            if at <= now || at > end || self.paused_at(at) || self.fired(&key) {
                return;
            }
            out.push(crate::notifier::Planned {
                key,
                title,
                body,
                // shown while the app is quit or another workspace is
                // open too: a click opens it in this one
                target: self.banner_target(&target),
                at,
                sound: n.sound,
            });
        };
        let days = |from: chrono::NaiveDate| {
            (0..=PLAN_DAYS).map(move |i| from + chrono::Duration::days(i))
        };
        // my tasks due each day, at the chosen time
        if let (true, Some(at_time)) = (n.due, due_time) {
            for day in days(today) {
                let Some(at) = local_ts(day, at_time) else {
                    continue;
                };
                if let Some((title, body)) = self.due_summary(day, day.and_time(at_time)) {
                    add(format!("due:{}", day), at, title, body, "today".into());
                }
            }
        }
        // my tasks with a due time, at that time
        if n.due {
            for t in self
                .data
                .tasks
                .iter()
                .filter(|t| t.assignees.contains(&me) && !t.archived && !self.data.is_closed(t))
            {
                let (Some(d), Some(at_time)) = (t.due, t.due_at()) else {
                    continue;
                };
                let Some(at) = local_ts(d, at_time) else {
                    continue;
                };
                let stamp = d.and_time(at_time).format("%Y-%m-%dT%H:%M").to_string();
                // shown on the day itself: "Today 2:30 PM"
                let when = format!("{} {}", tr("Today"), fmt_time(at_time));
                add(
                    format!("due-at:{}:{}", t.id, stamp),
                    at,
                    trf!("{} is due now", t.name),
                    trf!("Due {}", when),
                    format!("task:{}", t.id),
                );
            }
        }
        // meetings I attend, the chosen minutes before
        if n.meetings {
            let lead = n.meeting_minutes.max(1) as i64 * 60;
            for m in self
                .data
                .extra
                .meetings
                .iter()
                .filter(|m| m.attendees.contains(&me))
            {
                let Some(start) = parse_time_of_day(&m.time).and_then(|at| local_ts(m.date, at))
                else {
                    continue;
                };
                let (title, body) = meeting_words(m, (lead + 59) / 60);
                add(
                    format!("meeting:{}:{}T{}", m.id, m.date, m.time),
                    start - lead,
                    title,
                    body,
                    format!("meeting:{}", m.id),
                );
            }
        }
        // my goals the day before and the day they are due, and the first
        // day one falls far behind at the pace it has now
        if let Some(at_time) = due_time {
            for g in self
                .data
                .extra
                .goals
                .iter()
                .filter(|g| g.owner == me && g.due.is_some())
            {
                let Some(due) = g.due else { continue };
                let p = self.goal_progress(g);
                if n.goals && p < 1.0 {
                    for before in [1, 0] {
                        let day = due - chrono::Duration::days(before);
                        if let Some(at) = local_ts(day, at_time) {
                            let (title, body) = goal_due_words(g, before, p);
                            add(
                                format!("goal:{}:{}:{}", g.id, due, before),
                                at,
                                title,
                                body,
                                format!("goal:{}", g.id),
                            );
                        }
                    }
                }
                if n.goal_risk {
                    let first = days(today).find(|day| {
                        local_ts(*day, at_time).is_some_and(|at| at > now)
                            && g.pace(p, *day) == Some(Pace::AtRisk)
                    });
                    if let Some(day) = first {
                        if let Some(at) = local_ts(day, at_time) {
                            let (title, body) = goal_risk_words(g, p, (due - day).num_days());
                            add(
                                format!("goalrisk:{}:{}", g.id, due),
                                at,
                                title,
                                body,
                                format!("goal:{}", g.id),
                            );
                        }
                    }
                }
            }
        }
        // my reminders
        if n.reminders {
            for r in self
                .data
                .extra
                .reminders
                .iter()
                .filter(|r| r.owner == me && !r.done && !r.alerted)
            {
                add(
                    format!("reminder:{}", r.id),
                    r.due_ts,
                    tr("Reminder").into(),
                    r.text.clone(),
                    format!("reminder:{}", r.id),
                );
            }
        }
        out.sort_by(|a, b| a.at.cmp(&b.at).then_with(|| a.key.cmp(&b.key)));
        out.truncate(PLAN_MAX);
        out
    }

    /// Hand the notices on the clock to macOS again when they changed: on
    /// each look at the clock, and when quitting (`wait`: until macOS has
    /// them).
    pub(super) fn plan_clock(&mut self, now: i64, wait: bool) {
        // (where nothing keeps them, nothing is noted as handed over:
        // `settle_planned` and `os_showed` would take them as shown)
        if !self.persist || !crate::notifier::KEEPS_PLANNED {
            return;
        }
        let plan = self.clock_plan(now);
        if self.notify_rt.planned.as_ref() == Some(&plan) {
            return;
        }
        let old: Vec<String> = self
            .data
            .extra
            .notify
            .scheduled
            .iter()
            .map(|(k, _)| k.clone())
            .collect();
        let (os_plan, os_old) = os_clock_keys(&self.ws_file, &plan, &old);
        crate::notifier::schedule(&os_plan, &os_old, wait);
        // the ones whose time just came stay known as shown by macOS for a
        // while (`os_showed`)
        let mut kept: Vec<(String, i64)> = self
            .data
            .extra
            .notify
            .scheduled
            .iter()
            .filter(|(k, at)| {
                *at <= now && now - *at < PLAN_KEEP_SECS && !plan.iter().any(|p| &p.key == k)
            })
            .cloned()
            .collect();
        kept.extend(plan.iter().map(|p| (p.key.clone(), p.at)));
        if kept != self.data.extra.notify.scheduled {
            self.data.extra.notify.scheduled = kept;
            self.dirty = true;
        }
        self.notify_rt.planned = Some(plan);
    }

    /// The open workspace is gone (logged out of, deleted): its notices on
    /// the clock handed to macOS are taken back. On a switch they stay:
    /// they are handed over under the workspace's name (`os_clock_keys`),
    /// so another workspace's plan neither replaces nor keeps them, and a
    /// click opens them in their own workspace. The ones whose time came
    /// stay known as shown by macOS (`os_showed`).
    pub(super) fn unplan_clock(&mut self) {
        let now = now_ts();
        let (gone, shown): (Vec<(String, i64)>, Vec<(String, i64)>) =
            std::mem::take(&mut self.data.extra.notify.scheduled)
                .into_iter()
                .partition(|(_, at)| *at > now);
        self.data.extra.notify.scheduled = shown;
        let gone: Vec<String> = gone.into_iter().map(|(k, _)| k).collect();
        if self.persist && !gone.is_empty() {
            let (_, os_gone) = os_clock_keys(&self.ws_file, &[], &gone);
            crate::notifier::schedule(&[], &os_gone, false);
        }
        self.notify_rt.planned = None;
    }

    /// Workspace `file`, not the open one, is gone from this computer
    /// (deleted, or its copy dropped on logging out): its notices on the
    /// clock it left with macOS on a switch are taken back from its file.
    pub(super) fn unplan_clock_of(&self, file: &str) {
        if !self.persist || !crate::notifier::KEEPS_PLANNED || file == self.ws_file {
            return;
        }
        let gone = left_clock_keys(file, now_ts());
        if !gone.is_empty() {
            crate::notifier::schedule(&[], &gone, false);
        }
    }
}

/// The keys macOS keeps workspace `file`'s notices still to come under, as
/// its saved copy notes them handed over (`os_clock_keys`).
pub(super) fn left_clock_keys(file: &str, now: i64) -> Vec<String> {
    let Some(d) = Data::load_file(file) else {
        return vec![];
    };
    let gone: Vec<String> = d
        .extra
        .notify
        .scheduled
        .into_iter()
        .filter(|(_, at)| *at > now)
        .map(|(k, _)| k)
        .collect();
    os_clock_keys(file, &[], &gone).1
}

/// The clock notices `plan` and the keys handed over before (`old`) as
/// macOS keeps them: under workspace `ws`'s name, since keys repeat between
/// workspaces ("reminder:3" in both) and each workspace's notices stay with
/// macOS while another is open. The old keys also go as they were handed
/// over before they named their workspace, so those don't show twice.
pub(super) fn os_clock_keys(
    ws: &str,
    plan: &[crate::notifier::Planned],
    old: &[String],
) -> (Vec<crate::notifier::Planned>, Vec<String>) {
    let named = |k: &str| format!("{}/{}", ws, k);
    let plan = plan
        .iter()
        .map(|p| crate::notifier::Planned {
            key: named(&p.key),
            ..p.clone()
        })
        .collect();
    let old = old.iter().flat_map(|k| [named(k), k.clone()]).collect();
    (plan, old)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{set_lang, Lang};

    #[test]
    fn attachment_only_messages_say_what_was_sent() {
        let one = |kind| crate::model::Attachment {
            kind,
            ..Default::default()
        };
        set_lang(Lang::Ko);
        assert_eq!(sent_what(&[one(MediaKind::Image)]), "사진을 보냈습니다");
        assert_eq!(sent_what(&[one(MediaKind::Video)]), "영상을 보냈습니다");
        assert_eq!(
            sent_what(&[one(MediaKind::Image), one(MediaKind::Video)]),
            "사진과 영상을 보냈습니다"
        );
        assert_eq!(
            sent_what(&[one(MediaKind::Video), one(MediaKind::File)]),
            "파일을 보냈습니다"
        );
        set_lang(Lang::En);
        assert_eq!(sent_what(&[one(MediaKind::Video)]), "Sent a video");
    }
}
