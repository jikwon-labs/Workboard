// The messages app and server send each other (JSON text over a WebSocket)
// and the types and limits they share.

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const DEFAULT_PORT: u16 = 8787;
pub const PATH: &str = "/ws";
/// A whole workspace travels in one message, so allow big ones.
pub const MAX_MESSAGE: usize = 256 << 20;
pub const PING_SECS: u64 = 30;
/// Nothing heard for this long (not even a pong) means the line is dead.
pub const SILENT_SECS: u64 = 75;

/// What someone may do on the server. The owner set the workspace up.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    #[default]
    Member,
    Admin,
    Owner,
}

impl Role {
    /// May invite people, change roles and remove access.
    pub fn manages(self) -> bool {
        self >= Role::Admin
    }

    pub fn label(self) -> &'static str {
        match self {
            Role::Member => "Member",
            Role::Admin => "Admin",
            Role::Owner => "Owner",
        }
    }
}

/// One person's access, for owners and admins.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Person {
    pub member: u64,
    pub role: Role,
    /// Computers signed in as this person.
    pub devices: usize,
    /// An invite code not used yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invite: Option<String>,
    /// Has set up an account (email and password).
    #[serde(default, skip_serializing_if = "is_false")]
    pub account: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// The shortest password the server takes.
pub const MIN_PASSWORD: usize = 8;

/// A huddle participant's LiveKit identity: the member id. The server
/// writes it into the call token, the same on every device of theirs, so a
/// person is in a huddle from one device at a time: LiveKit lets the device
/// that joined last stay and sends the other off (DUPLICATE_IDENTITY). Apps
/// read the member back out of it (`identity_member`); tokens from servers
/// before this said "<member id>-<device>".
pub fn call_identity(member: u64) -> String {
    member.to_string()
}

/// The member a huddle participant is, from their identity (`call_identity`).
pub fn identity_member(identity: &str) -> Option<u64> {
    identity.split('-').next()?.parse().ok()
}

/// The LiveKit identity of the server's recorder: while a huddle is being
/// recorded for meeting notes (`Msg::CallRecord`), the server is in its room
/// under this identity, listening only. Apps show it as "Recording" rather
/// than as a person; apps from before show it as one more participant.
pub const RECORDER_IDENTITY: &str = "wb-recorder";

/// Whether a huddle participant is the server's recorder.
pub fn is_recorder(identity: &str) -> bool {
    identity == RECORDER_IDENTITY
}

/// The name the workspace's own bot goes by until its owner names it
/// (`extra.bot_name`, Settings > General). What the server posts in a
/// conversation for someone ("Started recording", meeting notes) goes under
/// the bot, marked `workboard_bot`.
pub const BOT_NAME: &str = "Workboard";

/// The longest name the bot may have (characters).
pub const MAX_BOT_NAME: usize = 40;

/// The bot's name from `extra.bot_name` as a copy of the workspace has it:
/// `BOT_NAME` when it has none.
pub fn bot_name(set: &str) -> String {
    match set.trim() {
        "" => BOT_NAME.to_string(),
        n => n.chars().take(MAX_BOT_NAME).collect(),
    }
}

/// A backup of the team's copy on the server.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Backup {
    /// File name in the server's backups folder, e.g. hourly-20261115-03.json
    pub name: String,
    pub bytes: u64,
}

impl Backup {
    /// "2026-11-15 03:00 (hourly)" from the file name.
    pub fn label(&self) -> String {
        let stem = self.name.trim_end_matches(".json");
        let (kind, rest) = if let Some(r) = stem.strip_prefix("hourly-") {
            ("hourly", r)
        } else if let Some(r) = stem.strip_prefix("daily-") {
            ("daily", r)
        } else if let Some(r) = stem.strip_prefix("before-restore-") {
            ("before a restore", r)
        } else {
            return self.name.clone();
        };
        let d: String = rest.chars().filter(|c| c.is_ascii_digit()).collect();
        let date = if d.len() >= 8 {
            format!("{}-{}-{}", &d[0..4], &d[4..6], &d[6..8])
        } else {
            rest.to_string()
        };
        let time = match d.len() {
            10 => format!(" {}:00", &d[8..10]),
            14 => format!(" {}:{}:{}", &d[8..10], &d[10..12], &d[12..14]),
            _ => String::new(),
        };
        format!("{}{} ({})", date, time, kind)
    }
}

/// The oldest sync format (`wb_sync::META_V`) whose changes the server
/// takes. Older apps would erase fields they don't know when their copy
/// wins, or (format 3 and before) note a whole time entry list or custom
/// field map as one field, so a change of theirs would undo a teammate's
/// entry or value in it (see `UPDATE_NEEDED`). Format 4 apps drop the ids
/// of goal targets and history lines and, merging the team's copy into
/// theirs, keep both the copies with ids and their own without, so every
/// round trip doubled a goal's targets.
pub const OLDEST_SYNC: u32 = 5;

/// Said to an app older than `OLDEST_SYNC` when it sends changes. It goes
/// with `CODE_DENIED`, which every app shows and stays connected for.
pub const UPDATE_NEEDED: &str = "This version of Workboard is too old to send changes to your team's server. Update Workboard to keep working together; until then you only see what others change.";

/// Why the server said no to signing in. The app stops trying.
pub const CODE_AUTH: &str = "auth";
/// A request the person isn't allowed to make. The connection stays.
pub const CODE_DENIED: &str = "denied";

/// Said when the workspace an app connects to was deleted from the server.
pub const WORKSPACE_GONE: &str = "This workspace was deleted from the server by its owner.";

/// A device's notification choices, as its app keeps them (NotifySettings
/// on the Mac, NotifyPrefs on the iPhone), for the server's pushes.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PushPrefs {
    #[serde(default = "yes")]
    pub direct: bool,
    #[serde(default = "yes")]
    pub mentions: bool,
    /// replies in threads I started or wrote in
    #[serde(default = "yes")]
    pub replies: bool,
    /// channel messages: "all", "mentions" or "nothing"
    #[serde(default = "mentions_mode")]
    pub channel_default: String,
    /// channels set apart from `channel_default`
    #[serde(default)]
    pub channel_modes: Vec<ChannelMode>,
    /// words to be told about like a mention
    #[serde(default)]
    pub keywords: Vec<String>,
    /// "Pause notifications" until this time (seconds)
    #[serde(default)]
    pub muted_until: i64,
    /// "Pause notifications on a schedule": the hours each week with none
    /// (None: no schedule, or an app from before there was one).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quiet: Option<QuietHours>,
    // What else the device wants while its app isn't running, as the apps
    // tell it themselves (NotifySettings). None: an app from before these
    // were pushed, which gets none of them (and a call as a message).
    /// huddles and calls
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub huddles: Option<bool>,
    /// reactions to my messages
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reactions: Option<bool>,
    /// tasks assigned to me
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assigned: Option<bool>,
    /// comments on tasks I watch
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comments: Option<bool>,
    /// status, due date and priority changes on tasks I watch, and being
    /// taken off one
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_changes: Option<bool>,
    /// answers to my forms
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forms: Option<bool>,
    /// people joining (owners and admins)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub team: Option<bool>,
    /// someone else's progress takes my goal past 25, 50, 75 or 100%
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal_milestones: Option<bool>,
    /// The language the banners are written in: "ko" or "en" (None: English).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lang: Option<String>,
}

/// The hours each week with no notifications ("Pause notifications on a
/// schedule"): on each of `days`, from `from` to `to`, in minutes after
/// midnight on the device's clock. A span that ends before it starts runs
/// past midnight and ends the next morning; one that ends where it starts
/// is no span at all.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct QuietHours {
    pub from: u32,
    pub to: u32,
    /// The days a span starts on: bit 0 Monday ... bit 6 Sunday.
    pub days: u8,
    /// How far the device's clock was ahead of UTC (seconds) when it said
    /// this, so the server can tell the device's time of day.
    #[serde(default)]
    pub utc_offset: i32,
}

impl QuietHours {
    /// Whether the time of day `minute` (after midnight) on `weekday`
    /// (0 Monday ... 6 Sunday) is in a span.
    pub fn covers_local(&self, weekday: u32, minute: u32) -> bool {
        let on = |d: u32| self.days & (1 << (d % 7)) != 0;
        if self.from == self.to {
            false
        } else if self.from < self.to {
            on(weekday) && (self.from..self.to).contains(&minute)
        } else {
            // past midnight: the evening of a day picked, or the morning
            // after one
            (on(weekday) && minute >= self.from) || (on(weekday + 6) && minute < self.to)
        }
    }

    /// Whether `ts` (seconds since 1970) is in a span on the device's clock
    /// (`utc_offset`).
    pub fn covers(&self, ts: i64) -> bool {
        let local = ts + self.utc_offset as i64;
        let minute = (local.rem_euclid(86_400) / 60) as u32;
        // 1 January 1970 was a Thursday
        let weekday = (local.div_euclid(86_400) + 3).rem_euclid(7) as u32;
        self.covers_local(weekday, minute)
    }
}

/// A webhook an owner or admin set up (server/src/hooks.rs): "in" posts
/// what is sent to the server's /hooks/<token> address in `channel` under
/// `name`; "out" sends each new message of `channel` (starting with
/// `trigger`, when set) to `url`, and posts what that answers.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct HookInfo {
    /// made by the server (the secret part of an "in" hook's address)
    #[serde(default)]
    pub token: String,
    pub kind: String,
    pub channel: u64,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub url: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub trigger: String,
    #[serde(default)]
    pub creator: u64,
}

/// A slash command an owner or admin added: "/name text" in a message box
/// sends the text to `url` (only owners and admins are told it), and what
/// it answers is posted in the conversation.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct CommandInfo {
    /// without the slash
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub url: String,
}

/// One of a person's MCP keys (server/src/mcp.rs): a token that lets an AI
/// tool such as Claude Code reach the workspace as them at the server's
/// /mcp address. The token itself is shown once, when it is made
/// (`Msg::McpKeyList`'s `token`); the server keeps only its sha256.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct McpKeyInfo {
    pub id: u64,
    pub name: String,
    /// May also change things (make and change tasks, send messages, write
    /// docs and whiteboards); else only reads. Never deletes anything.
    #[serde(default)]
    pub write: bool,
    /// When it was made and last used (milliseconds).
    pub created: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used: Option<i64>,
}

/// GitHub on a team server (server/src/github.rs), as `Msg::Github` tells
/// it: whether the server has a GitHub App set up, the GitHub accounts
/// (organizations or people) an owner or admin connected to the workspace,
/// and the channels' subscriptions to repositories.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct GithubInfo {
    /// The server has a GitHub App set up (github.json).
    #[serde(default)]
    pub ready: bool,
    /// Where the GitHub App is installed on an organization.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub install_url: String,
    #[serde(default)]
    pub accounts: Vec<GithubAccount>,
    /// Subscriptions of the channels the asker can see.
    #[serde(default)]
    pub subs: Vec<GithubSub>,
}

/// A GitHub account whose installation of the server's GitHub App is
/// connected to the workspace.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct GithubAccount {
    /// the installation's id
    pub id: u64,
    pub login: String,
    /// "owner/repo" of the repositories that may be subscribed to (owners
    /// and admins are told them)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repos: Vec<String>,
}

/// A channel's subscription to a repository ("/github subscribe owner/repo").
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct GithubSub {
    pub channel: u64,
    /// "owner/repo"
    pub repo: String,
    /// what is posted: "pulls", "issues", "reviews"
    #[serde(default)]
    pub features: Vec<String>,
}

/// A chat message the server keeps until `at` (seconds) and then posts as
/// its writer's ("Schedule message").
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct ScheduledMsg {
    /// the message's id once posted (made by the app)
    pub id: u64,
    pub channel: u64,
    /// the thread it goes in
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<u64>,
    pub text: String,
    pub at: i64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mentions: Vec<u64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ChannelMode {
    pub channel: u64,
    pub mode: String,
}

fn yes() -> bool {
    true
}

fn mentions_mode() -> String {
    "mentions".into()
}

impl Default for PushPrefs {
    fn default() -> Self {
        PushPrefs {
            direct: true,
            mentions: true,
            replies: true,
            channel_default: mentions_mode(),
            channel_modes: vec![],
            keywords: vec![],
            muted_until: 0,
            quiet: None,
            huddles: None,
            reactions: None,
            assigned: None,
            comments: None,
            task_changes: None,
            forms: None,
            team: None,
            goal_milestones: None,
            lang: None,
        }
    }
}

impl PushPrefs {
    /// No notifications at `now` (seconds): paused by hand, or in the
    /// scheduled quiet hours.
    pub fn paused(&self, now: i64) -> bool {
        self.muted_until > now || self.quiet.as_ref().is_some_and(|q| q.covers(now))
    }

    /// "all", "mentions" or "nothing" for a channel.
    pub fn channel_mode(&self, channel: u64) -> &str {
        self.channel_modes
            .iter()
            .find(|c| c.channel == channel)
            .map(|c| c.mode.as_str())
            .unwrap_or(&self.channel_default)
    }
}

/// What the AI is asked to do (`Msg::Ai`; the server's ai.rs does it).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AiAsk {
    /// Sum up a channel or DM: its newest messages, with their threads.
    SummarizeChannel { channel: u64 },
    /// Sum up the thread under message `message` of `channel`.
    SummarizeThread { channel: u64, message: u64 },
    /// Do `how` (one of `AI_WRITE`) to a piece of writing: a doc page, a
    /// part of it, or a task description. `title` says what it is about.
    Write {
        how: String,
        text: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        title: String,
    },
    /// Subtasks for a task; the answer is JSON `{"subtasks": [names]}`.
    Subtasks {
        name: String,
        #[serde(default)]
        description: String,
    },
    /// A question about the workspace (what the asker may see of it), after
    /// the questions and answers before it in the same conversation.
    Question {
        question: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        history: Vec<AiTurn>,
    },
}

/// One earlier question and its answer (`AiAsk::Question`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AiTurn {
    pub question: String,
    pub answer: String,
}

/// What `AiAsk::Write` can do with a piece of writing.
pub const AI_WRITE: [&str; 9] = [
    "improve",
    "fix",
    "shorter",
    "longer",
    "summarize",
    "korean",
    "english",
    "continue",
    "draft",
];

/// The longest text one AI request may carry (characters): writing to
/// change, a question, a task's name and description together.
pub const AI_MAX_TEXT: usize = 60_000;

/// Earlier questions and answers an AI question takes along; the server
/// reads no more than this.
pub const AI_MAX_HISTORY: usize = 10;

/// The largest file the server takes. Under the 100 MB a request may carry
/// through Cloudflare (Tunnel) on its free plan, so a server behind it takes
/// the same files as one reached directly.
pub const MAX_FILE: u64 = 90 << 20;

/// An email address as the server takes one: something before the @, a dot
/// inside what follows, no spaces (surrounding spaces don't count).
pub fn email_ok(e: &str) -> bool {
    let e = e.trim();
    e.split_once('@').is_some_and(|(name, domain)| {
        !name.is_empty()
            && domain.contains('.')
            && !domain.starts_with('.')
            && !domain.ends_with('.')
            && !e.contains(char::is_whitespace)
    })
}

/// The team's copy an app has from a server already (`Msg::Hello::have`):
/// from which run of the server (`Welcome::epoch`) and at which revision.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Have {
    pub epoch: u64,
    pub rev: u64,
}

/// A page people can look at together (`Msg::Here`): `kind` is one of the
/// HERE_* names, `id` the whiteboard's, doc page's, dashboard's, or the
/// space's, folder's or list's whose board it is (0: Everything).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
pub struct HerePage {
    pub kind: String,
    pub id: u64,
}

/// A huddle going on (`Msg::Calls`): its conversation, and the people in
/// it. `channel` None: conversations the one told can't see (a DM or
/// private channel of others); their people show as in a huddle, not where.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct LiveCall {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<u64>,
    pub members: Vec<u64>,
}

pub const HERE_WHITEBOARD: &str = "whiteboard";
pub const HERE_DOC: &str = "doc";
pub const HERE_BOARD: &str = "board";
pub const HERE_DASHBOARD: &str = "dashboard";

/// The longest bubble by someone's pointer, in characters.
pub const SAY_MAX: usize = 30;
/// How often a moving pointer is sent at most.
pub const HERE_EVERY_MS: u64 = 50;
/// How often the app says again that it is still on a page (so a person
/// who just opened it, or an app whose word got lost, sees who is there).
pub const HERE_AGAIN_SECS: u64 = 3;

/// `text` cut to SAY_MAX characters.
pub fn say_cut(text: &str) -> String {
    text.chars().take(SAY_MAX).collect()
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Msg {
    Hello {
        device: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tag: Option<u16>,
        /// This device's token from an earlier welcome.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        token: Option<String>,
        /// A one-time invite code, when joining.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        invite: Option<String>,
        /// Setting up an empty server: who I am in the workspace I bring.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        claim: Option<u64>,
        /// The account's email: signing in with `password`, choosing a
        /// password with `new_password`, or resetting with `reset_code`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        email: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        password: Option<String>,
        /// With an invite, a claim or a reset code: the password to set.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        new_password: Option<String>,
        /// The code a password-reset email gave.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reset_code: Option<String>,
        /// A short code another device of the same person showed (as a QR
        /// code or six letters and digits, see `create_link_code`): signs
        /// this device in as that person.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        link_code: Option<String>,
        /// The app's version ("0.1.7"), for the server's log and messages.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        app: Option<String>,
        /// The sync format the app writes (`wb_sync::META_V`). Apps from
        /// before it send none; the server takes no changes from apps older
        /// than `OLDEST_SYNC` (they still get the team's copy).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sync: Option<u32>,
        /// The app takes `delta` messages.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        deltas: bool,
        /// Only notifications, for a workspace that isn't open on this
        /// computer (`Watcher`): the server answers `watching`, then sends
        /// `note` for this person's new messages and nothing else. The
        /// device doesn't count as online. Servers from before it answer
        /// `welcome` as usual, and the watcher hangs up.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        watch: bool,
        /// With `watch`: the team's copy comes along too, so the workspace
        /// opens with what was said while it was closed. After `watching`
        /// the server sends the copy as it is now (`update`), then each
        /// change (`delta`, `update` when it goes whole), as to an open app;
        /// it still takes no changes and doesn't count the device online.
        /// Servers from before it send only notes.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        follow: bool,
        /// The team's copy this app has from this server already (a
        /// reconnect): the server may answer with only what changed since
        /// (`Welcome::since`). Servers from before it send the whole copy.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        have: Option<Have>,
        /// The app takes `mine_part` messages (only what changed in my
        /// reading state) besides whole `mine` ones.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        mine_parts: bool,
    },
    Welcome {
        /// The id tag this device must use; the server keeps them unique.
        tag: u16,
        /// The team's copy, or nothing when the server is still empty.
        snapshot: Option<Value>,
        rev: u64,
        /// The member this device signs in as.
        member: u64,
        role: Role,
        /// A new token to keep (after an invite or a claim).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        token: Option<String>,
        /// This person's account email, when they have set up an account.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        email: Option<String>,
        /// Items of the team's copy this person doesn't get (a private
        /// channel they left, someone's Personal space): the app takes its
        /// own copy of them away without deleting them (`wb_sync::hide`).
        /// Older apps ignore it.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        hidden: Vec<u64>,
        /// The server sends `delta` messages to apps that take them, and
        /// takes pushes of only what changed.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        deltas: bool,
        /// Which run of the server this is (a new number each time it
        /// starts): an app sends it back in `Hello::have`. Servers from
        /// before it send none.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        epoch: Option<u64>,
        /// The answer to `Hello::have`: no `snapshot`; the app's copy at
        /// this revision stands, with `part` (what changed since, as a
        /// `delta` has it) merged in. Only to apps that sent `have`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        since: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        part: Option<Value>,
    },
    /// The app's shared copy, whole or only what changed (`wb_sync::delta`).
    Push {
        data: Value,
    },
    /// The team's whole copy.
    Update {
        data: Value,
        rev: u64,
        /// As in `Welcome`.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        hidden: Vec<u64>,
    },
    /// What changed in the team's copy from revision `base` to `rev`, for
    /// apps that said `deltas`. `hidden` is the whole list, as in `Welcome`.
    Delta {
        data: Value,
        rev: u64,
        base: u64,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        hidden: Vec<u64>,
    },
    /// The app missed a revision: send the whole copy again (as `update`).
    Resync,
    Ping,
    Pong,
    /// iPhone and Mac: this device's Apple push token (hex), so the server
    /// can notify it of new messages while the app isn't connected
    /// (`platform` "ios" or "macos"; a watch connection may send it too). `env` is
    /// "development" or "production" (which APNs host the token belongs to).
    /// An empty token stops notifications to this device. Servers from before
    /// it ignore the message.
    PushToken {
        token: String,
        #[serde(default)]
        platform: String,
        #[serde(default)]
        env: String,
        /// The phone's own name for this workspace, sent back in each
        /// notification as "ws" so a tap opens the right one while another
        /// workspace is open. Servers from before it leave "ws" out.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        workspace: Option<String>,
        /// What this device wants to be told about (sent again whenever it
        /// changes). Without it the device gets direct messages, mentions
        /// and thread replies, as before choices came.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        prefs: Option<PushPrefs>,
    },
    /// The answer to a `watch` hello: signed in, notes follow. To a `follow`
    /// hello it says this run of the server (`Welcome::epoch`), so the
    /// copy that follows can be caught up from later (`Hello::have`).
    Watching {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        epoch: Option<u64>,
    },
    /// A new message for the person behind a `watch` connection: what the
    /// iPhone's push says (server/src/push.rs), and where it is.
    Note {
        title: String,
        #[serde(default)]
        body: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        channel: Option<u64>,
        /// The thread a reply is in.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent: Option<u64>,
    },
    /// Keep a message to post later (replaces one with the same id).
    /// Answered with `scheduled`. Servers from before it ignore it.
    Schedule {
        item: ScheduledMsg,
    },
    /// Don't post the scheduled message `id` after all.
    Unschedule {
        id: u64,
    },
    /// My scheduled messages, please.
    ScheduledList,
    /// The webhooks and slash commands, please (answered with `integrations`;
    /// webhooks only for owners and admins).
    Integrations,
    IntegrationList {
        #[serde(default)]
        hooks: Vec<HookInfo>,
        #[serde(default)]
        commands: Vec<CommandInfo>,
    },
    /// Owner or admin: set up a webhook (the server makes its token).
    HookAdd {
        hook: HookInfo,
    },
    HookRemove {
        token: String,
    },
    /// Owner or admin: add (or change) a slash command.
    CommandAdd {
        command: CommandInfo,
    },
    CommandRemove {
        name: String,
    },
    /// Run slash command `name` with `text` in `channel` (thread `parent`).
    Command {
        channel: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent: Option<u64>,
        name: String,
        #[serde(default)]
        text: String,
        /// The language what the server posts for it is written in ("ko",
        /// "en"; empty: English).
        #[serde(default, skip_serializing_if = "String::is_empty")]
        lang: String,
    },
    /// My MCP keys, please (answered with `mcp_key_list`). Servers from
    /// before them ignore it.
    McpKeys,
    /// Make me an MCP key (answered with `mcp_key_list`, whose `token` is
    /// the new key's secret: the only time it is shown).
    McpKeyAdd {
        name: String,
        #[serde(default)]
        write: bool,
    },
    /// Turn my MCP key `id` off for good.
    McpKeyRemove {
        id: u64,
    },
    /// GitHub as the workspace has it, please (answered with `github`).
    /// Servers from before it ignore it.
    GithubGet,
    Github {
        info: GithubInfo,
    },
    /// Owner or admin: connect GitHub accounts to the workspace. Answered
    /// with `github_link`, the GitHub page to sign in on in a browser.
    GithubConnect,
    GithubLink {
        url: String,
    },
    /// Owner or admin: stop posting `repo` in `channel` (answered with `github`).
    GithubUnsubscribe {
        channel: u64,
        repo: String,
    },
    /// Owner or admin: disconnect a GitHub account (its installation `id`)
    /// and its subscriptions (answered with `github`).
    GithubDisconnect {
        id: u64,
    },
    /// A crash this app had (crash.rs), sent after every welcome until the
    /// server says it has it (`crash_kept`). Servers from before crash
    /// reports ignore it, so it waits on the computer for a newer one.
    Crash {
        report: crate::CrashReport,
    },
    CrashKept {
        id: String,
    },
    /// Owner or admin: the crashes the workspace's apps had, please
    /// (answered with `crash_list`).
    Crashes,
    /// The crashes, the latest first.
    CrashList {
        crashes: Vec<crate::CrashGroup>,
    },
    /// Owner or admin: the latest reports of crash `id`, with their stacks
    /// (answered with `crash_detail`).
    CrashGet {
        id: String,
    },
    CrashDetail {
        id: String,
        reports: Vec<crate::CrashReport>,
    },
    /// Owner or admin: crash `id` is fixed, take it off the list (answered
    /// with `crash_list`). It comes back if it happens again.
    CrashRemove {
        id: String,
    },
    /// The asker's MCP keys, newest first.
    McpKeyList {
        keys: Vec<McpKeyInfo>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        token: Option<String>,
    },
    /// The asker's scheduled messages, soonest first.
    Scheduled {
        items: Vec<ScheduledMsg>,
    },
    /// Owner or admin: a one-time code that signs someone in as `member`.
    CreateInvite {
        member: u64,
        #[serde(default)]
        role: Role,
    },
    Invite {
        member: u64,
        code: String,
        /// The address the code was emailed to.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        emailed: Option<String>,
        /// Why it couldn't be emailed (mail is set up but sending failed).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mail_error: Option<String>,
    },
    /// A short one-time code that signs another device (a phone) in as
    /// this person, shown as a QR code and as six letters and digits.
    /// Servers from before it ignore the message.
    CreateLinkCode,
    /// The answer to `create_link_code`: the code and how many seconds it
    /// works for.
    LinkCode {
        code: String,
        seconds: u64,
    },
    /// Set up this person's account, or change its password
    /// (`old_password` is needed once an account exists).
    SetPassword {
        email: String,
        password: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        old_password: Option<String>,
    },
    /// The account is set up (answer to `set_password`).
    Account {
        email: String,
    },
    SetRole {
        member: u64,
        role: Role,
    },
    /// Sign out every computer of this member and cancel their invite.
    Revoke {
        member: u64,
    },
    AccessList,
    /// Owner: the backups on the server, newest first.
    BackupList,
    Backups {
        backups: Vec<Backup>,
    },
    /// Owner: go back to a backup (deleted items come back, newer ones stay).
    Restore {
        name: String,
    },
    Restored {
        name: String,
    },
    /// Join the voice huddle of a channel or DM.
    CallJoin {
        channel: u64,
    },
    /// Where and how to join it (a LiveKit server address and room token).
    /// `record`: the server can record this huddle into meeting notes
    /// (`call_record`); servers from before never say so.
    CallToken {
        channel: u64,
        url: String,
        token: String,
        #[serde(default, skip_serializing_if = "is_false")]
        record: bool,
    },
    /// Start (`on`) or stop recording the huddle of a channel or DM for
    /// meeting notes. The server joins the room as `RECORDER_IDENTITY`;
    /// when the recording ends (stopped, or everyone left) it writes the
    /// meeting notes into a doc and posts it in the conversation. `lang`
    /// is the language to write them in ("ko", "en"). Turned down with a
    /// plain `error` (no channel: the call goes on).
    CallRecord {
        channel: u64,
        on: bool,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        lang: String,
    },
    /// This connection's person is in the huddle of `channel` now (None:
    /// in none). The app sends it when it gets into a huddle's call and
    /// when it leaves, and again after every welcome; the server keeps it
    /// while the connection lasts and tells everyone (`calls`). Older
    /// servers and apps ignore it.
    CallIn {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        channel: Option<u64>,
    },
    /// The huddles going on and who is in them, by conversation, sent
    /// after welcome and whenever it changes, so the apps mark them in
    /// their sidebars. Older servers never send it; older apps ignore it.
    Calls {
        calls: Vec<LiveCall>,
    },
    Access {
        people: Vec<Person>,
        /// The asker's own role (it may have just changed).
        role: Role,
        /// True when this answers the connection's own access_list, set_role
        /// or revoke; false when it was sent unasked after a change (another
        /// connection's request, a sign-in, people added). Older servers
        /// leave it out. A connection's own requests never send it an
        /// unasked list as well, so each request gets one answer.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        answer: Option<bool>,
    },
    /// The members with the app open somewhere (connected to the server),
    /// sent after welcome and whenever it changes. Older servers never send
    /// it; older apps ignore it.
    Presence {
        online: Vec<u64>,
    },
    /// Someone is typing in a conversation. The app sends it (without
    /// `member`) at most every few seconds while its person types; the
    /// server passes it on, with `member`, to the others who can see that
    /// conversation. Nothing is kept. Older servers and apps ignore it.
    /// `thread` is the message whose thread is being answered: that typing
    /// shows in the thread, not under the conversation's own box.
    Typing {
        channel: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        member: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thread: Option<u64>,
    },
    /// Where someone is on a page people look at together (a whiteboard, a
    /// doc page, a board of tasks, a dashboard): who is looking, their
    /// pointer and a short line in a bubble by it. The app sends it (without
    /// `member`) when its pointer moves or the bubble changes, at most every
    /// HERE_EVERY_MS, and again every HERE_AGAIN_SECS while the page stays
    /// open; `page` None says it left. The server passes it on, with
    /// `member`, to the other people who can see that page, and says `page`
    /// None for a connection that closes. Nothing is kept. Older servers
    /// and apps ignore it.
    Here {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        member: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        page: Option<HerePage>,
        /// The pointer, in the page's own coordinates; None while it isn't
        /// over the page.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<[f32; 2]>,
        /// The bubble's text, at most SAY_MAX characters.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        say: Option<String>,
    },
    /// This person's own reading state and notification choices
    /// (`wb_sync::mine`), kept in step between their devices. The app sends
    /// what it has whenever it changes; the server merges it into what it
    /// keeps for that person and sends the result to all their connections.
    /// It also sends it right after `welcome` (`{}` when it has nothing yet),
    /// which tells the app the server takes it: until then the app sends
    /// none. Never sent to anyone else. Older servers and apps ignore it.
    Mine {
        data: Value,
    },
    /// What changed in my reading state (entries as in `mine`; the rest
    /// stays as the app had it from the server), instead of the whole of
    /// it: only to apps whose hello said `mine_parts`.
    MinePart {
        data: Value,
    },
    /// Sent after `welcome` when the workspace can ask an AI (its owner set
    /// an Anthropic API key in Settings > AI), and again to every
    /// connection when the owner sets one: the app shows its AI tools.
    /// Servers without it never send it; older apps ignore it.
    AiReady {
        model: String,
    },
    /// The owner removed the workspace's AI key: the app hides its AI tools
    /// again (until another `ai_ready`). Older apps ignore it.
    AiOff,
    /// Owner: what AI key the workspace has. The answer is `ai_key`.
    AiKeyGet,
    /// Owner: use `key` (an Anthropic API key) for the workspace's AI from
    /// now on; "" removes it. The answer is `ai_key`, and every connection
    /// of the workspace then gets `ai_ready` or `ai_off`.
    SetAiKey {
        key: String,
    },
    /// The workspace's AI key as the owner may see it again: only its
    /// start and last four characters ("sk-ant-…abcd"); None when it has
    /// none. The key itself never leaves the server.
    AiKey {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hint: Option<String>,
    },
    /// Ask the AI. `id` is the app's own number for the request; the answer
    /// comes as `ai_text` pieces and one `ai_done` with the same id.
    /// `lang` is the language to answer in ("ko", "en").
    Ai {
        id: u64,
        ask: AiAsk,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        lang: String,
    },
    /// The answer to request `id` isn't wanted any more (the window asking
    /// closed): the server stops it and sends nothing more for it.
    AiStop {
        id: u64,
    },
    /// The next piece of an answer, to add to what came before.
    AiText {
        id: u64,
        text: String,
    },
    /// The answer is complete, or (`error`) it failed or was turned down.
    AiDone {
        id: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    Error {
        message: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        code: Option<String>,
        /// Set when a call_join for this conversation was turned down.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        channel: Option<u64>,
        /// Set when changes in a pushed copy were turned down and the team's
        /// version goes back to the app (code "denied", so older apps show it
        /// like any refusal).
        #[serde(default, skip_serializing_if = "is_false")]
        put_back: bool,
        /// Set (with code "auth", so older apps stop like for any refusal)
        /// when the workspace was deleted from the server.
        #[serde(default, skip_serializing_if = "is_false")]
        gone: bool,
    },
}

impl Msg {
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    pub fn parse(s: &str) -> Option<Msg> {
        serde_json::from_str(s).ok()
    }

    pub fn error(message: &str, code: Option<&str>) -> Msg {
        Msg::Error {
            message: message.to_string(),
            code: code.map(|c| c.to_string()),
            channel: None,
            put_back: false,
            gone: false,
        }
    }

    /// A call_join for `channel` turned down.
    pub fn call_denied(message: &str, channel: u64) -> Msg {
        Msg::Error {
            message: message.to_string(),
            code: Some(CODE_DENIED.to_string()),
            channel: Some(channel),
            put_back: false,
            gone: false,
        }
    }

    /// Changes in a pushed copy turned down; the team's version follows.
    pub fn put_back(message: &str) -> Msg {
        Msg::Error {
            message: message.to_string(),
            code: Some(CODE_DENIED.to_string()),
            channel: None,
            put_back: true,
            gone: false,
        }
    }

    /// The workspace was deleted: the connection ends and the app stops
    /// trying (see `Status::Gone`).
    pub fn gone() -> Msg {
        Msg::Error {
            message: WORKSPACE_GONE.to_string(),
            code: Some(CODE_AUTH.to_string()),
            channel: None,
            put_back: false,
            gone: true,
        }
    }

    /// A request that waits for the connection while reconnecting, and
    /// goes once the server lets this computer in again: every request
    /// someone made (a scheduled message, a webhook, a slash command...),
    /// so none is lost without a word. Not the ones that are only about
    /// this moment or that the app sends again after every welcome anyway:
    /// pushes (the newest copy goes then), pings, typing, pointers, which
    /// huddle this person is in, the push token, the reading state, the
    /// lists asked for on welcome, and AI requests (the app fails those
    /// itself when the connection goes).
    pub(crate) fn waits_for_connection(&self) -> bool {
        !matches!(
            self,
            Msg::Hello { .. }
                | Msg::Push { .. }
                | Msg::Resync
                | Msg::Ping
                | Msg::Pong
                | Msg::PushToken { .. }
                | Msg::Typing { .. }
                | Msg::Here { .. }
                | Msg::CallIn { .. }
                | Msg::Mine { .. }
                | Msg::MinePart { .. }
                | Msg::ScheduledList
                | Msg::Integrations
                | Msg::McpKeys
                | Msg::GithubGet
                | Msg::Crash { .. }
                | Msg::Crashes
                | Msg::CrashGet { .. }
                | Msg::Ai { .. }
                | Msg::AiStop { .. }
        )
    }

    /// A request that does the same thing when the server gets it twice.
    /// The others (a restore, a new invite code that replaces the last one,
    /// a password change, a new webhook or MCP key, a slash command run, a
    /// new phone sign-in code) aren't sent again by themselves after a send
    /// failed, since the first one may have reached the server anyway.
    pub(crate) fn safe_to_resend(&self) -> bool {
        self.waits_for_connection()
            && !matches!(
                self,
                Msg::CreateInvite { .. }
                    | Msg::SetPassword { .. }
                    | Msg::Restore { .. }
                    | Msg::HookAdd { .. }
                    | Msg::McpKeyAdd { .. }
                    | Msg::Command { .. }
                    | Msg::CreateLinkCode
            )
    }
}

#[cfg(test)]
mod quiet_tests {
    use super::QuietHours;

    const MON: u8 = 1;
    const SUN: u8 = 1 << 6;

    #[test]
    fn a_daytime_span_covers_only_its_hours_on_its_days() {
        // 9:00 to 18:00, Monday to Friday
        let q = QuietHours {
            from: 9 * 60,
            to: 18 * 60,
            days: 0b001_1111,
            utc_offset: 0,
        };
        assert!(q.covers_local(0, 9 * 60));
        assert!(q.covers_local(4, 17 * 60 + 59));
        assert!(!q.covers_local(0, 18 * 60), "ends at 18:00");
        assert!(!q.covers_local(0, 8 * 60 + 59));
        assert!(!q.covers_local(5, 12 * 60), "not on Saturday");
    }

    #[test]
    fn an_overnight_span_ends_the_next_morning() {
        // Sunday 22:00 to Monday 7:00
        let q = QuietHours {
            from: 22 * 60,
            to: 7 * 60,
            days: SUN,
            utc_offset: 0,
        };
        assert!(q.covers_local(6, 23 * 60));
        assert!(q.covers_local(0, 6 * 60), "Monday morning, after Sunday");
        assert!(
            !q.covers_local(6, 6 * 60),
            "Sunday morning follows Saturday"
        );
        assert!(!q.covers_local(0, 23 * 60), "Monday isn't picked");
        assert!(!QuietHours {
            from: 60,
            to: 60,
            days: 0x7f,
            utc_offset: 0
        }
        .covers_local(0, 60));
    }

    #[test]
    fn the_device_clock_decides_the_day_and_hour() {
        // Monday 9:00 to 10:00 in Seoul (UTC+9) is Monday 0:00 to 1:00 UTC
        let q = QuietHours {
            from: 9 * 60,
            to: 10 * 60,
            days: MON,
            utc_offset: 9 * 3600,
        };
        // Monday 5 January 1970, 0:30 UTC
        let monday = 4 * 86_400 + 30 * 60;
        assert!(q.covers(monday));
        assert!(!q.covers(monday + 3600));
        assert!(!q.covers(monday + 7 * 86_400 - 86_400), "Sunday");
    }
}
