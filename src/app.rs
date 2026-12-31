// The application window: global top bar, sidebar hierarchy, view tabs
// (List, Board, Calendar, Gantt, Timeline, Table), Home and Inbox pages, the task
// detail window, quick add and the command search.

use crate::i18n::{tr, DateText};
use crate::model::*;
use crate::theme::{self, rgb, Theme};
use crate::timefmt::{local, local_date, local_ts, nine_am, reminder_ts};
use crate::trf;
use crate::widgets::*;
use chrono::{Datelike, Duration, NaiveDate};
use egui::{pos2, vec2, Align, Align2, Color32, FontId, Layout, Rect, RichText, Sense, Stroke, Ui};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use wb_fs::PathFs;

#[cfg(test)]
mod account_tests;
mod ai;
mod apps;
mod board;
mod bot_photo;
mod chat;
mod chat_gallery;
mod chatfmt;
mod comments;
mod control;
mod crashes;
mod delete_ws;
mod doc_comments;
mod doc_find;
mod doc_versions;
mod docs;
#[cfg(test)]
mod due_time_tests;
mod file_view;
mod files;
mod hubs;
mod huddle;
mod icons;
use icons::Icon;
mod github;
mod ime;
mod integrations;
mod kept;
mod listview;
mod live;
mod login;
mod mcp_keys;
mod menu_rows;
mod menubar;
use menu_rows::{
    menu_item, menu_item_arrow, menu_item_danger, menu_item_hint, menu_pick, menu_pick_painted,
    menu_sub, tighten,
};
mod menus;
mod mini;
mod more;
mod msgquery;
mod nav;
mod notify;
#[cfg(test)]
mod notify_tests;
mod pages;
mod parity;
mod photo;
mod picking;
mod polls;
mod popout;
mod profile;
mod push;
mod quick_add_key;
mod schedule;
mod settings;
mod share_in;
mod sharing;
mod shell;
mod slack;
mod spotlight;
mod task_window;
mod taskfields;
mod templates;
#[cfg(test)]
mod tests;
mod timebar;
mod timeline;
mod together;
mod touch;
mod typing;
#[cfg(test)]
mod ui_tests;
mod voice;
mod watch;
mod widget_feed;
mod workflows;
use menus::{Dialog, Modal};
pub use pages::Section;
use parity::TaskFilter;
pub use taskfields::TaskPick;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ViewKind {
    Overview,
    List,
    Board,
    Calendar,
    Gantt,
    Timeline,
    Table,
}

impl ViewKind {
    const ALL: [ViewKind; 7] = [
        ViewKind::Overview,
        ViewKind::List,
        ViewKind::Board,
        ViewKind::Calendar,
        ViewKind::Gantt,
        ViewKind::Timeline,
        ViewKind::Table,
    ];
    fn label(self) -> &'static str {
        match self {
            ViewKind::Overview => "Overview",
            ViewKind::List => "List",
            ViewKind::Board => "Board",
            ViewKind::Calendar => "Calendar",
            ViewKind::Gantt => "Gantt",
            ViewKind::Timeline => "Timeline",
            ViewKind::Table => "Table",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum GroupBy {
    Status,
    Priority,
    Assignee,
    DueDate,
    None,
    Tags,
    List,
}

impl GroupBy {
    const ALL: [GroupBy; 7] = [
        GroupBy::Status,
        GroupBy::Priority,
        GroupBy::Assignee,
        GroupBy::DueDate,
        GroupBy::Tags,
        GroupBy::List,
        GroupBy::None,
    ];
    fn label(self) -> &'static str {
        match self {
            GroupBy::Status => "Status",
            GroupBy::Priority => "Priority",
            GroupBy::Assignee => "Assignee",
            GroupBy::DueDate => "Due date",
            GroupBy::None => "None",
            GroupBy::Tags => "Tags",
            GroupBy::List => "List",
        }
    }
    /// The icon before it in the Group menu.
    fn icon(self) -> Icon {
        match self {
            GroupBy::Status => Icon::Status,
            GroupBy::Priority => Icon::Flag,
            GroupBy::Assignee => Icon::Person,
            GroupBy::DueDate => Icon::Calendar,
            GroupBy::None => Icon::Close,
            GroupBy::Tags => Icon::Tag,
            GroupBy::List => Icon::List,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum SortBy {
    Manual,
    DueDate,
    Priority,
    Name,
    Created,
    Status,
    Assignee,
    Updated,
    StartDate,
    Estimate,
}

impl SortBy {
    const ALL: [SortBy; 10] = [
        SortBy::Manual,
        SortBy::Status,
        SortBy::Name,
        SortBy::Assignee,
        SortBy::Priority,
        SortBy::DueDate,
        SortBy::StartDate,
        SortBy::Created,
        SortBy::Updated,
        SortBy::Estimate,
    ];
    fn label(self) -> &'static str {
        match self {
            SortBy::Manual => "Manual",
            SortBy::DueDate => "Due date",
            SortBy::Priority => "Priority",
            SortBy::Name => "Task name",
            SortBy::Created => "Date created",
            SortBy::Status => "Status",
            SortBy::Assignee => "Assignee",
            SortBy::Updated => "Date updated",
            SortBy::StartDate => "Start date",
            SortBy::Estimate => "Time estimate",
        }
    }
    /// The icon before it in the Sort menu.
    fn icon(self) -> Icon {
        match self {
            SortBy::Manual => Icon::Move,
            SortBy::DueDate => Icon::Calendar,
            SortBy::Priority => Icon::Flag,
            SortBy::Name => Icon::Task,
            SortBy::Created => Icon::Clock,
            SortBy::Status => Icon::Status,
            SortBy::Assignee => Icon::Person,
            SortBy::Updated => Icon::Refresh,
            SortBy::StartDate => Icon::Play,
            SortBy::Estimate => Icon::Hourglass,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Target {
    Space(u64),
    Folder(u64),
    List(u64),
    Task(u64),
}

pub enum Action {
    Open(u64),
    Replace(Task),
    Add {
        list: u64,
        name: String,
        status: Option<String>,
        priority: u8,
        assignees: Vec<u64>,
        due: Option<NaiveDate>,
        parent: Option<u64>,
        open: bool,
    },
    DeleteTask(u64),
    Go(Location),
    ToggleSpace(u64),
    ToggleFolder(u64),
    #[cfg_attr(not(test), allow(dead_code))] // only tests send it
    NewSpace,
    NewFolder(u64),
    #[cfg_attr(not(test), allow(dead_code))] // only tests send it
    NewList {
        space: u64,
        folder: Option<u64>,
    },
    StartRename(Target),
    AskDelete(Target),
    ToggleTimer(u64),
    /// Stops a timer an older app started without recording who.
    StopOldTimer(u64),
    ToggleFavorite(Location),
    EditStatuses(u64),
    SetSpaceColor(u64, [u8; 3]),
}

/// What the Calendar keeps of a task while it draws: the days and times its
/// bar is placed by (the rest is looked up by id as it is drawn).
#[derive(Clone, Copy)]
struct CalTask {
    id: u64,
    start: Option<NaiveDate>,
    due: Option<NaiveDate>,
    start_at: Option<chrono::NaiveTime>,
    due_at: Option<chrono::NaiveTime>,
}

impl CalTask {
    fn of(t: &Task) -> Self {
        CalTask {
            id: t.id,
            start: t.start,
            due: t.due,
            start_at: t.start_at(),
            due_at: t.due_at(),
        }
    }
}

/// A column of the Table view.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum TableCol {
    Num,
    Name,
    Status,
    Assignee,
    Due,
    Priority,
    Tags,
    Tracked,
    Created,
    Field(u64),
}

impl TableCol {
    /// The columns that can be hidden, in their order (custom fields follow).
    const FIXED: [TableCol; 7] = [
        TableCol::Status,
        TableCol::Assignee,
        TableCol::Due,
        TableCol::Priority,
        TableCol::Tags,
        TableCol::Tracked,
        TableCol::Created,
    ];
    fn label(self) -> &'static str {
        match self {
            TableCol::Num => "#",
            TableCol::Name => "Name",
            TableCol::Status => "Status",
            TableCol::Assignee => "Assignee",
            TableCol::Due => "Due date",
            TableCol::Priority => "Priority",
            TableCol::Tags => "Tags",
            TableCol::Tracked => "Time tracked",
            TableCol::Created => "Date created",
            TableCol::Field(_) => "",
        }
    }
    fn width(self) -> f32 {
        match self {
            TableCol::Num => 44.0,
            TableCol::Name => 300.0,
            TableCol::Status => 130.0,
            TableCol::Tags => 150.0,
            TableCol::Tracked => 100.0,
            TableCol::Field(_) => 140.0,
            _ => 110.0,
        }
    }
    /// Its entry in `hidden_cols` (kept apart from the List's columns).
    fn key(self) -> String {
        match self {
            TableCol::Field(id) => format!("table:field:{}", id),
            c => format!("table:{}", c.label()),
        }
    }
}

/// The Table view's rows in the order of a column (`desc`: turned round);
/// empty cells stay at the bottom either way. `field_num` says which custom
/// fields hold numbers.
fn sort_table(
    tasks: &mut [&Task],
    data: &Data,
    col: TableCol,
    desc: bool,
    now: i64,
    field_num: &dyn Fn(u64) -> bool,
    status_order: &[String],
) {
    let first_name = |x: &Task| {
        x.assignees
            .first()
            .and_then(|a| data.member(*a))
            .map(|m| m.shown().to_lowercase())
    };
    // each task's place in the statuses of everything shown (one order for
    // tasks of different spaces, or the sort would contradict itself)
    let status_pos: HashMap<u64, usize> = if col == TableCol::Status {
        tasks
            .iter()
            .map(|t| {
                let name = &data.status_ref(t).name;
                let pos = status_order.iter().position(|n| n == name);
                (t.id, pos.unwrap_or(usize::MAX))
            })
            .collect()
    } else {
        HashMap::new()
    };
    // a number cell that isn't a finite number counts as empty
    let num = |v: &str| v.trim().parse::<f64>().ok().filter(|f| f.is_finite());
    tasks.sort_by(|a, b| {
        use std::cmp::Ordering;
        // empty cells stay at the bottom either way
        let last = |x: Option<Ordering>| x.unwrap_or(Ordering::Equal);
        let o = match col {
            TableCol::Num | TableCol::Created => Some(a.created.cmp(&b.created)),
            TableCol::Name => Some(a.name.to_lowercase().cmp(&b.name.to_lowercase())),
            TableCol::Status => Some(status_pos.get(&a.id).cmp(&status_pos.get(&b.id))),
            TableCol::Assignee => match (first_name(a), first_name(b)) {
                (Some(x), Some(y)) => Some(x.cmp(&y)),
                (x, y) => return x.is_none().cmp(&y.is_none()),
            },
            TableCol::Due => match (a.due, b.due) {
                (Some(x), Some(y)) => Some(x.cmp(&y)),
                (x, y) => return x.is_none().cmp(&y.is_none()),
            },
            TableCol::Priority => match (a.priority, b.priority) {
                (0, 0) => Some(Ordering::Equal),
                (0, _) | (_, 0) => return (a.priority == 0).cmp(&(b.priority == 0)),
                (x, y) => Some(x.cmp(&y)),
            },
            TableCol::Tags => match (a.tags.first(), b.tags.first()) {
                (Some(x), Some(y)) => Some(x.to_lowercase().cmp(&y.to_lowercase())),
                (x, y) => return x.is_none().cmp(&y.is_none()),
            },
            TableCol::Tracked => Some(a.tracked_secs(now).cmp(&b.tracked_secs(now))),
            TableCol::Field(id) => {
                let va = a.custom.get(&id).cloned().unwrap_or_default();
                let vb = b.custom.get(&id).cloned().unwrap_or_default();
                if field_num(id) {
                    match (num(&va), num(&vb)) {
                        (Some(x), Some(y)) => Some(x.total_cmp(&y)),
                        (x, y) => return x.is_none().cmp(&y.is_none()),
                    }
                } else {
                    match (va.is_empty(), vb.is_empty()) {
                        (false, false) => Some(va.to_lowercase().cmp(&vb.to_lowercase())),
                        (x, y) => return x.cmp(&y),
                    }
                }
            }
        };
        let o = last(o);
        if desc {
            o.reverse()
        } else {
            o
        }
    });
}

#[derive(Clone)]
struct Group {
    key: String,
    label: String,
    color: Color32,
    status: Option<Status>,
    priority: Option<u8>,
    assignee: Option<u64>,
    due: Option<NaiveDate>,
    tasks: Vec<u64>,
}

#[derive(Default)]
struct QuickAdd {
    name: String,
    list: u64,
    due: Option<NaiveDate>,
    priority: u8,
    assignees: Vec<u64>,
    description: String,
    /// None = the list's first status.
    status: Option<String>,
    tags: Vec<String>,
    tag_text: String,
    /// Opened from the timesheet: the week whose sheet the new task goes on.
    sheet_week: Option<NaiveDate>,
}

/// What a draft holds (text, or pictures waiting to go) and whether it's empty.
trait Blank: Default {
    fn blank(&self) -> bool;
}

impl Blank for String {
    fn blank(&self) -> bool {
        self.is_empty()
    }
}

impl<T> Blank for Vec<T> {
    fn blank(&self) -> bool {
        self.is_empty()
    }
}

/// Unsent text (or attachments) per place: `swap` puts the current one away
/// when the place changes and brings back what was there before.
struct DraftBox<T = String> {
    on: Option<u64>,
    saved: HashMap<u64, T>,
}

impl<T> Default for DraftBox<T> {
    fn default() -> Self {
        DraftBox {
            on: None,
            saved: HashMap::new(),
        }
    }
}

impl<T: Blank> DraftBox<T> {
    fn swap(&mut self, now: Option<u64>, text: &mut T) {
        if self.on == now {
            return;
        }
        if let Some(old) = self.on {
            if text.blank() {
                self.saved.remove(&old);
            } else {
                self.saved.insert(old, std::mem::take(text));
            }
        }
        *text = now
            .and_then(|id| self.saved.remove(&id))
            .unwrap_or_default();
        self.on = now;
    }
}

#[derive(Default)]
struct Drafts {
    /// The workspace file whose saved drafts were brought back.
    loaded_for: Option<String>,
    /// The channels' message boxes, by channel id.
    chat: ComposerDrafts,
    /// The threads' reply boxes, by thread (message) id.
    thread: ComposerDrafts,
}

/// What a message box keeps of each place it was used for: its text, the
/// pictures waiting in it and the people picked from its @ list.
#[derive(Default)]
struct ComposerDrafts {
    text: DraftBox,
    files: DraftBox<Vec<files::Pending>>,
    picked: DraftBox<Vec<u64>>,
}

impl ComposerDrafts {
    /// `DraftBox::swap` for each part of the box.
    fn swap(&mut self, now: Option<u64>, c: &mut Composer) {
        self.text.swap(now, &mut c.text);
        self.files.swap(now, &mut c.files);
        self.picked.swap(now, &mut c.picked);
    }

    /// What each place's box holds, the open one's and those put away: its
    /// text and the attachments ready in it (ones still being copied are
    /// left out). Places with neither aren't listed.
    fn kept(&self, c: &Composer) -> Vec<(u64, String, Vec<Attachment>)> {
        let ready = |l: &[files::Pending]| -> Vec<Attachment> {
            l.iter().filter_map(|p| p.att.clone()).collect()
        };
        let mut out: BTreeMap<u64, (String, Vec<Attachment>)> = BTreeMap::new();
        for (id, t) in &self.text.saved {
            out.entry(*id).or_default().0 = t.clone();
        }
        for (id, f) in &self.files.saved {
            out.entry(*id).or_default().1 = ready(f);
        }
        if let Some(id) = self.text.on {
            *out.entry(id).or_default() = (c.text.clone(), ready(&c.files));
        }
        out.into_iter()
            .filter(|(_, (t, f))| !t.trim().is_empty() || !f.is_empty())
            .map(|(id, (t, f))| (id, t, f))
            .collect()
    }
}

/// What a task's list says about it: whose private space it's in, whether
/// it or its folder or space is archived, and its space's statuses.
struct ListInfo<'a> {
    private_owner: Option<u64>,
    archived: bool,
    statuses: &'a [Status],
}

/// Every list's `ListInfo`, for going over many tasks at once (looking each
/// task's list up on its own walks all the spaces every time).
fn list_infos(d: &Data) -> HashMap<u64, ListInfo<'_>> {
    let mut out = HashMap::new();
    for s in &d.spaces {
        let info = |l: &ListItem, folder_archived: bool| ListInfo {
            private_owner: s.private_owner,
            archived: l.archived || folder_archived || s.archived,
            statuses: s.statuses_or_default(),
        };
        for l in &s.lists {
            out.entry(l.id).or_insert_with(|| info(l, false));
        }
        for f in &s.folders {
            for l in &f.lists {
                out.entry(l.id).or_insert_with(|| info(l, f.archived));
            }
        }
    }
    out
}

/// `App::task_visible` with the lists looked up already.
fn visible_in(info: &HashMap<u64, ListInfo>, t: &Task, me: u64) -> bool {
    let l = info.get(&t.list_id);
    !t.archived
        && !l.is_some_and(|l| l.archived)
        && !l.and_then(|l| l.private_owner).is_some_and(|o| o != me)
}

/// `Data::is_closed` with the lists looked up already.
fn closed_in(info: &HashMap<u64, ListInfo>, t: &Task) -> bool {
    matches!(
        status_kind_in(info, t),
        StatusKind::Closed | StatusKind::Done
    )
}

/// The kind of a task's status (`Data::status_of`) with the lists looked up
/// already.
fn status_kind_in(info: &HashMap<u64, ListInfo>, t: &Task) -> StatusKind {
    status_in(info, t).kind
}

/// A task's status (`Data::status_ref`) with the lists looked up already.
fn status_in<'a>(info: &HashMap<u64, ListInfo<'a>>, t: &Task) -> &'a Status {
    let sts = info
        .get(&t.list_id)
        .map_or(default_statuses_ref(), |l| l.statuses);
    sts.iter()
        .find(|s| s.name == t.status)
        .or(sts.first())
        .unwrap_or(&default_statuses_ref()[0])
}

/// See `App::task_index`.
#[derive(Default)]
pub(super) struct TaskIndex {
    /// The workspace's change count and number of tasks it was made for.
    key: Option<(u64, usize)>,
    at: HashMap<u64, usize>,
    children: HashMap<u64, Vec<usize>>,
}

pub struct App {
    /// A popup or menu was open when this pass began (egui closes them on
    /// Escape partway through the pass, so later checks see them gone).
    menu_was_open: bool,
    /// A text field had keyboard focus at the end of the previous pass.
    typing_was_on: bool,
    /// What had keyboard focus at the end of the previous pass.
    focus_was: Option<egui::Id>,
    /// Link previews being fetched for messages I sent (chat.rs).
    previews: chat::Previews,
    /// A Slack export being read on its own thread (slack.rs).
    slack_load: Option<slack::SlackLoad>,
    data: Data,
    loc: Location,
    view: ViewKind,
    open_task: Option<u64>,
    search: String,
    me_mode: bool,
    collapsed: HashSet<String>,
    expanded_tasks: HashSet<u64>,
    adding: Option<(String, String)>,
    rename: Option<(Target, String)>,
    confirm_delete: Option<Target>,
    edit_statuses: Option<u64>,
    /// The open status editor's bookkeeping. See `commit_status_renames`.
    status_edit: Option<StatusEdit>,
    palette: Option<String>,
    quick_add: Option<QuickAdd>,
    /// The shortcut that opens quick add from any app (quick_add_key.rs).
    quick_add_key: quick_add_key::QuickAddKey,
    /// The open channel and thread: what is being written, edited or deleted.
    chat: ChatUi,
    /// The Posts page: the post being written and the filters.
    post: PostsUi,
    /// List rows: keyboard focus, the order drawn, dragging and renaming.
    row: RowUi,
    /// Back and forward through the places visited.
    nav: NavHistory,
    /// What the next task created gets.
    pending: PendingTask,
    /// The comment being written in the task window.
    comment: CommentUi,
    /// The Docs hub's sort, filters and search.
    docs: DocsUi,
    /// The sidebar's search and filter.
    side: SideUi,
    sub_text: String,
    check_text: String,
    tag_text: String,
    dirty: bool,
    /// Only a doc's title or text was typed in this frame: saved and sent
    /// like `dirty`, but only what's worked out from docs is made again
    /// (`docs_gen`), not the Inbox, unread counts and the rest.
    doc_dirty: bool,
    /// The open docs (main window and windows of their own) as last seen,
    /// and whether each is being edited here (doc_versions.rs).
    doc_session: Vec<doc_versions::DocSession>,
    persist: bool,
    /// Changes not saved yet: when the first and the latest of them were
    /// made (see `save_tick`).
    save_due: std::cell::Cell<Option<(web_time::Instant, web_time::Instant)>>,
    /// Goes up when the workspace changes (`data_changed`).
    data_gen: std::cell::Cell<u64>,
    /// Goes up when a doc is typed in (`doc_dirty`), which leaves
    /// `data_gen` as it was.
    docs_gen: std::cell::Cell<u64>,
    /// The Inbox rows and counts asked for on every frame (nav.rs).
    inbox_cache: std::cell::RefCell<nav::InboxCache>,
    /// Tasks by id and by parent (`task_index`).
    task_index: std::cell::RefCell<TaskIndex>,
    /// Unread counts and the like, worked out once per change (kept.rs).
    kept: kept::Kept,
    actions: Vec<Action>,
    home_collapsed: HashSet<&'static str>,
    /// Home "My Work" sections showing every task instead of the first few.
    home_all: HashSet<&'static str>,
    section: Section,
    recent: Vec<u64>,
    doc_open: Option<u64>,
    /// A doc just made: its title gets the cursor with the name it was
    /// given ("Untitled", "Page 2") selected, so typing replaces it.
    doc_title_select: Option<u64>,
    planner_week: NaiveDate,
    sheet_week: NaiveDate,
    assignee_filter: Option<u64>,
    show_search: bool,
    // focus the toolbar search box once, on the frame it opens
    search_focus: bool,
    modal: Option<Modal>,
    /// The sign-in screen, filling the window in place of the app (see login.rs).
    login: Option<login::LoginScreen>,
    notepad_open: bool,
    toast: Option<(String, i64)>,
    sync_rt: together::SyncRt,
    /// Where this app's crash reports wait for the server (None: tests and
    /// screenshots, which have none; crashes.rs).
    crash_dir: Option<PathBuf>,
    /// who else is on the page, their pointers and bubbles (live.rs)
    live: live::Live,
    /// the AI tools' requests and the AI page's conversation (ai.rs)
    ai: ai::AiRt,
    /// A workspace being made on the team server (see together.rs).
    making_ws: Option<together::MakingWs>,
    /// a delete asked of the team server, waiting for its answer
    deleting_ws: Option<delete_ws::DeletingWs>,
    huddle: huddle::HuddleRt,
    /// The camera while Take a photo is open (photo.rs).
    photo: photo::PhotoRt,
    /// A voice message being recorded, and the one playing (voice.rs).
    voice: voice::VoiceRt,
    /// The small window that stays above other apps (mini.rs).
    mini: mini::MiniUi,
    /// Pages moved out to windows of their own (popout.rs).
    pop: popout::PopUi,
    notify_rt: notify::NotifyRt,
    /// watchers on the other team workspaces (watch.rs)
    watch_rt: watch::WatchRt,
    /// this Mac's push token on its way to the servers (push.rs)
    push_rt: push::PushRt,
    /// What this Mac's Spotlight has of the workspace (spotlight.rs).
    spotlight: spotlight::SpotlightRt,
    /// the Mac's menu bar icon (menubar.rs)
    menubar: menubar::MenubarRt,
    /// Where each workspace file lives (team server, shared folder, this computer), read once.
    ws_places: HashMap<String, &'static str>,
    /// The page each workspace showed when it was left, and its open task:
    /// switching back to a workspace, or the next start, opens it there
    /// again (kept in workspace-spots.json on this computer).
    ws_spots: HashMap<String, (nav::NavSpot, Option<u64>)>,
    create_text: String,
    new_message_open: bool,
    dash_open: Option<u64>,
    meeting_open: Option<u64>,
    goal: GoalPage,
    ws_file: String,
    sidebar_collapsed: bool,
    /// The window's width band (shell/narrow.rs), read at the start of each frame.
    tier: shell::Tier,
    /// The sidebar laid over the page in a medium or compact window.
    sheet: shell::Sheet,
    /// The window's size and place as last seen, and when it last changed
    /// (kept in window.json once it has stood still a moment).
    win_seen: Option<(crate::winstate::WinState, f64)>,
    win_saved: Option<crate::winstate::WinState>,
    force_menu: Option<String>,
    inbox_tab: nav::InboxTab,
    channel_find: Option<String>,
    /// Which of the channel's messages show (the panel beside them).
    channel_panel: chat::ChannelPanel,
    /// Each hub's sidebar filter (Docs, Dashboards, Teams, ...).
    hub: hubs::HubFilters,
    /// The doc whose open was last counted (Popular Wikis views).
    doc_viewed: Option<u64>,
    temp_app: Option<Section>,
    team_open: Option<u64>,
    sheet_entries: bool,
    /// What the channel's box writes: a message or a post.
    composer_mode: chat::ComposerMode,
    my_tasks_open: bool,
    sheet_force: bool,
    inbox_filter: u8,
    /// Unsent messages and replies of the channels and threads not on
    /// screen, by channel / message id (kept until the app quits).
    drafts: Drafts,
    files: files::Files,
    /// A picture or video opened large.
    viewer: Option<files::Viewer>,
    /// A file (PDF, Markdown, Excel...) opened over the window.
    file_view: Option<file_view::FileView>,
    /// Files closed lately, kept read so they open again at once.
    file_view_kept: Vec<file_view::FileView>,
    /// The message boxes drawn this frame (pass, rect): the downloads card
    /// keeps clear of them.
    message_boxes: Vec<(u64, Rect)>,
    /// The files saved to Downloads, shown at the bottom right.
    downloads: file_view::Downloads,
    /// The saved file last asked to be shown in Finder (for the tests).
    downloads_revealed: Option<PathBuf>,
    /// plain files someone clicked to save, waiting to be fetched, with
    /// the workspace they were clicked in (files.rs `save_fetched_files`)
    file_saves: Vec<(String, Attachment)>,
    /// of those, the ones to show with Quick Look once saved (file ids)
    file_looks: Vec<String>,
    /// What the iPad's on-screen keyboard covered last frame (files.rs)
    keyboard_cover: f32,
    /// Input method fixes for the raw input (see ime.rs).
    ime: ime::ImeFix,
    /// iPad: a finger scrolls, taps and drags like an iPad app (touch.rs)
    touch: touch::TouchScroll,
    /// iPad: what the open picker's choice is for (picking.rs)
    picking: Option<picking::Then>,
    /// A redraw the input hook wants (files.rs `fix_input`), asked for in
    /// the frame: eframe drops one asked for before the frame starts, as
    /// stale, so a held finger never turned into a drag or a menu on its own.
    wake_in: Option<std::time::Duration>,
    new_channel: Option<String>,
    /// Tasks ticked for bulk editing.
    selected: HashSet<u64>,
    /// The Fields panel (toolbar Columns) is open.
    fields_open: bool,
    /// Width of the List's rows last drawn (to tell which fields fit).
    list_width: f32,
    /// The Filter panel (toolbar Filter) is open.
    filter_open: bool,
    /// Group and "Date created" column to restore when leaving the Personal
    /// List (it shows Group: None and Date created, as in the original).
    personal_saved: Option<(GroupBy, bool)>,
    timeline: timeline::TimelineState,
    /// The open page is read (View), not written in (Edit).
    doc_preview: bool,
    /// The doc (its top page) `doc_preview` was chosen for: opening another
    /// doc starts it in View again (docs.rs `doc_body`).
    doc_mode_for: Option<u64>,
    /// Comments on the open doc's text being written or read (doc_comments.rs).
    doc_talk: doc_comments::DocTalk,
    /// The find bar of the open doc's page (doc_find.rs).
    doc_find: doc_find::DocFind,
    settings_tab: settings::SettingsTab,
    settings_state: Option<Modal>,
    /// The List's view settings shown now: grouping, sorting, columns and
    /// filter (see listview.rs).
    prefs: listview::ViewPrefs,
    /// View settings per location (see listview.rs), and the location they
    /// were last brought in for with what was showing then.
    view_prefs: HashMap<String, listview::ViewPrefs>,
    view_prefs_at: Option<(String, listview::ViewPrefs)>,
    /// The last row clicked into the selection (Shift-click selects from it).
    select_anchor: Option<u64>,
    /// The inline new-subtask field: (parent, name).
    sub_adding: Option<(u64, String)>,
    /// Trash entries of the tasks just deleted, for the Undo bar.
    undo_trash: Option<(Vec<u64>, i64)>,
    /// Asking before deleting the selected tasks.
    confirm_bulk_delete: bool,
    /// Pictures and videos on their way onto a task: (task, file). Kept in
    /// the cache folder too (`taskfields::TASK_FILES`), so ones still going
    /// up when the app quits join their task after the next start.
    task_files: Vec<(u64, files::Pending)>,
    /// Pictures and PDFs on their way onto a whiteboard (more/wb_images.rs).
    wb_adding: more::WbAdding,
    /// A picture chosen in Edit profile, while it gets ready and goes up.
    profile_photo: Option<files::Pending>,
    /// A picture chosen as the bot's icon (Settings > General), likewise.
    bot_icon_pick: Option<files::Pending>,
    /// Whose profile shows at the right of People (in Settings, the Teams
    /// hub or its own page), opened from their name there. Chat and the
    /// Posts page have their own (`ChatUi::profile`).
    people_profile: Option<u64>,
    /// What of `task_files` is written down (task, file), once read back
    /// for this workspace; None until then.
    task_files_saved: Option<Vec<(u64, String)>>,
    /// Page state of the apps (reminders, search, whiteboards, forms, ...).
    sweep: more::SweepUi,
    /// Interface language picked in Settings > Language (kept on this computer).
    lang_choice: crate::i18n::Choice,
    /// The task or message (channel, message) the Reminder window is for.
    reminder_about: (Option<u64>, Option<(u64, u64)>),
    /// A workboard:// link clicked in a message, opened after the pass.
    link_pending: Option<String>,
    /// When the pending link came from outside as a web link: it may have
    /// to wait (`open_pending_links`).
    link_since: Option<web_time::Instant>,
    /// Something shared from another Mac app (its inbox item's id) waiting
    /// for the Share window (share_in.rs).
    share_wait: Option<String>,
    /// What the desktop widgets were last given, and a huddle a Shortcut
    /// asked for (widget_feed.rs).
    widget_feed: widget_feed::WidgetRt,
    /// Quitting: whether it was confirmed, wanted, or being asked about.
    quit: QuitState,
    /// Pasting into a message box: what came in and the keys around it.
    paste: PasteState,
    /// Pictures of the window: a screenshot run and Ctrl+Option+Cmd+S.
    shots: Screenshots,
    /// A call from an AI tool or script being answered (control.rs).
    control: control::Control,
    /// The Calendar view's month or week.
    cal: CalendarUi,
    /// The Gantt view's scale.
    gantt: GanttUi,
    /// The open form: which, its tab and the answers being filled in.
    form: FormPage,
}

/// Quitting (`ask_before_quit`).
#[derive(Default)]
struct QuitState {
    /// Quit was confirmed: the next close request goes through.
    ok: bool,
    /// Someone tried to quit: the system's "Quit Workboard?" alert opens
    /// on the next `update`, which has the window to attach it to.
    wanted: bool,
    /// The open "Quit Workboard?" alert: true arrives on Quit, false on
    /// Cancel.
    reply: Option<std::sync::mpsc::Receiver<bool>>,
}

/// Pasting files or a picture into a message box (see raw_input_hook).
#[derive(Default)]
struct PasteState {
    /// Files or a picture pasted into a message box.
    pasted: Option<crate::media::Pasted>,
    /// egui pasted text for the Cmd+V being held.
    text_seen: bool,
    /// Cmd was held since the last key typed: a V let go after Cmd is still
    /// the end of a Cmd+V.
    cmd: bool,
    /// V went down as typing (egui swallows the V of a Cmd+V).
    v_typed: bool,
}

/// Pictures of the window.
#[derive(Default)]
struct Screenshots {
    /// A screenshot run (`--screenshot`): where the picture goes; the app
    /// closes once it is taken.
    path: Option<PathBuf>,
    /// Frames drawn in the screenshot run so far.
    frames: u32,
    /// The screenshot was asked for.
    sent: bool,
    /// Ctrl+Option+Cmd+S: save a picture of the window next to the data file.
    snap_pending: bool,
    /// Where the next picture goes instead (asked for through control.rs).
    snap_to: Option<PathBuf>,
    /// That picture as saved (its path and size in pixels), or why not.
    snap_saved: Option<Result<(PathBuf, [usize; 2]), String>>,
}

/// The Calendar view: the month shown, or a week.
struct CalendarUi {
    /// The first day of the month shown.
    month: NaiveDate,
    /// A week is shown instead of the month.
    week: bool,
}

/// The Gantt view's scale.
struct GanttUi {
    zoom: timebar::Zoom,
    /// Scroll to today on the next draw (on opening, and after the scale
    /// changes or Today is pressed).
    jump: bool,
}

/// The open status editor's bookkeeping, a row per status of its space in
/// order. Statuses have no id: a teammate's change can add, remove or move
/// them while the editor is open, so each row is found again by the name
/// its status had when the editor last drew it (`App::fit_status_edit`).
#[derive(Clone, Debug)]
struct StatusEdit {
    space: u64,
    /// The name tasks carry for each status (None: added in the editor).
    orig: Vec<Option<String>>,
    /// The names automations were last pointed at.
    rules: Vec<Option<String>>,
    /// Each status's name as the editor last left it.
    seen: Vec<String>,
    /// A key per status for its boxes and menus, so what is typed stays
    /// with its status when the rows move.
    keys: Vec<u64>,
    /// The last key given out.
    last_key: u64,
}

impl StatusEdit {
    /// Bookkeeping for statuses just as they are: nothing renamed yet.
    fn fresh(space: u64, statuses: &[Status]) -> Self {
        let seen: Vec<String> = statuses.iter().map(|s| s.name.clone()).collect();
        let orig: Vec<Option<String>> = seen.iter().cloned().map(Some).collect();
        let n = seen.len() as u64;
        StatusEdit {
            space,
            rules: orig.clone(),
            orig,
            seen,
            keys: (1..=n).collect(),
            last_key: n,
        }
    }

    fn rows_ok(&self) -> bool {
        let n = self.seen.len();
        self.orig.len() == n && self.rules.len() == n && self.keys.len() == n
    }
}

/// The Goals page and the open goal.
#[derive(Default)]
struct GoalPage {
    open: Option<u64>,
    /// Which goals the page lists.
    filter: more::GoalFilter,
    /// The goal whose targets show under its row in the rows view.
    list_open: Option<u64>,
    /// A milestone just reached on a goal's page: (goal, 25/50/75, when);
    /// it floats over the page for a few seconds.
    banner: Option<(u64, u8, i64)>,
    /// The tasks target showing its closed tasks too: (goal, target id).
    show_done: Option<(u64, u64)>,
}

/// The open form.
#[derive(Default)]
struct FormPage {
    open: Option<u64>,
    /// The answers being filled in, by question.
    fill: HashMap<usize, String>,
    /// The open form's tab: Edit, Fill out or Answers.
    tab: more::FormTab,
}

/// The open channel and thread: what is being written, edited or deleted.
/// A message sent with only files still being checked and copied.
struct HeldMessage {
    /// The workspace it was sent in (`App::ws_file`): ids repeat between
    /// workspaces, so it goes out only there.
    ws: String,
    ch: u64,
    parent: Option<u64>,
    also_channel: bool,
    coming: Vec<files::Pending>,
    /// Files that got ready while another workspace was open: the message
    /// goes out with them on coming back to its own.
    ready: Vec<Attachment>,
}

/// A file a sent message waits for (`ChatUi::following`).
struct FollowingFile {
    /// The workspace the message is in (`App::ws_file`).
    ws: String,
    ch: u64,
    /// The message and its "also sent to the channel" copy.
    ids: Vec<u64>,
    /// Its `att` is set once ready while another workspace is open: it
    /// joins the message on coming back.
    p: files::Pending,
}

#[derive(Default)]
struct ChatUi {
    open: Option<u64>,
    /// The open channel's message box (`open`).
    channel: Composer,
    /// The open thread's reply box (`thread_open`).
    thread: Composer,
    /// "Also send to the channel" is ticked under the thread's reply box.
    also_channel: bool,
    /// A message to bring into sight in the open conversation on its next
    /// draw ("Open in channel" on a post), however far back it is.
    jump_to: Option<u64>,
    /// The message just gone to (conversation, message) and when (egui
    /// time): lit up for a moment.
    flash: Option<(u64, u64, f64)>,
    /// The announcement whose banner was hidden in each conversation (by
    /// conversation): a newer one shows again. Until the app quits.
    hidden_notice: std::collections::HashMap<u64, u64>,
    /// The match the channel's find box is at: (conversation, the words
    /// in the box, the match as message and place in it, see
    /// `chat::Found`). Kept by message, so messages coming in don't move it.
    find_at: Option<(u64, String, (u64, usize))>,
    /// While the open conversation's list is drawn: the words its find box
    /// lights up, in which messages, and the match it is at.
    find_lit: Option<chat::FindLit>,
    /// The Files panel's files for what the list found (`chat::Found`) in
    /// the language they were named in: worked out once for it.
    #[allow(clippy::type_complexity)]
    gallery: Option<(
        std::rc::Rc<chat::Found>,
        crate::i18n::Lang,
        std::rc::Rc<Vec<chat_gallery::SentFile>>,
    )>,
    /// Whose profile shows at the right of Chat and the Posts page (in the
    /// thread's place), opened from a name or avatar.
    profile: Option<u64>,
    /// The title in the Post tab of the channel's box (the Posts page keeps
    /// its own, `PostsUi::title`).
    post_title: String,
    /// The message being changed in place: (channel, message, new text).
    edit: Option<(u64, u64, String)>,
    /// A message waiting for a second click on "Delete message".
    delete: Option<u64>,
    /// A channel marked unread while open: it stays unread until left.
    keep_unread: Option<u64>,
    /// Attachments a sent message waits for: put on it once they're
    /// ready, shown as tiles on their way until then.
    following: Vec<FollowingFile>,
    /// Messages of nothing but files not ready yet: they go out with the
    /// first that is (never empty to the others).
    held: Vec<HeldMessage>,
    /// The poll the message being sent carries (polls.rs `post_poll`).
    poll_to_send: Option<crate::model::Poll>,
    /// How many messages the open conversation draws after "Show earlier
    /// messages" (by conversation; `CHAT_PAGE` for any other).
    window: Option<(u64, usize)>,
    thread_open: Option<u64>,
    /// The open thread shows in its own window, not the panel beside the
    /// conversation: the conversation it is in (it stays open while other
    /// conversations are looked at).
    thread_window: Option<u64>,
    /// Where on the screen that window first opens (where the panel was,
    /// or where its header was dragged to); None: wherever the system puts it.
    thread_window_at: Option<Rect>,
    /// The thread's window is the one in front: its replies count as read.
    thread_window_focused: bool,
    /// The input method fixes for the thread's window's own input (ime.rs).
    thread_ime: ime::ImeFix,
    /// The pass the thread panel was last drawn in: the window waits for
    /// the next one (drawn in the app's own window, as in the click tests,
    /// both would be the same reply box).
    thread_panel_pass: u64,
    /// The thread last marked read, as (conversation, thread, replies,
    /// replies read then, `data_gen`): marked again once one changes.
    thread_marked: Option<(u64, u64, usize, usize, u64)>,
    /// The reply box was just typed in (this frame), with words in it: the
    /// others in the thread are told.
    thread_typed: bool,
    /// Where I'd read up to in the open conversation: the red "New" line
    /// sits above this message (conversation, message) until I leave it.
    /// Set on opening it with unread messages, and when messages come in
    /// while I'm scrolled up or away from the window. Gone when one comes in
    /// while I'm reading at the bottom.
    read_line: Option<(u64, Option<u64>)>,
    /// The newest message in the open conversation the last time its list
    /// was down at the bottom (conversation, time): anything from others
    /// after it, while scrolled up, shows "New messages" over the composer.
    bottom_seen: Option<(u64, i64)>,
    /// The open conversation's list was at the bottom on the last frame.
    at_bottom: bool,
    /// The pass Chat was last drawn in: a gap means it was left (for
    /// another page) and opened again, which starts `read_line` afresh.
    drawn_pass: u64,
    /// Chat was drawn in the last frame, so the open conversation is read as
    /// it comes in: the sidebar, rail and Dock, drawn before it marks new
    /// messages read, don't count them for a frame.
    shown: bool,
}

/// A message box: the open channel's or the open thread's.
#[derive(Default)]
struct Composer {
    /// What is being written.
    text: String,
    /// Pictures and videos waiting in the box.
    files: Vec<files::Pending>,
    /// Attachments still being checked and copied when the box was sent:
    /// the message that goes out next takes them into `ChatUi::following`.
    coming: Vec<files::Pending>,
    /// People picked from the @mention list (kept with its draft), so a
    /// name two people share means the one picked.
    picked: Vec<u64>,
    /// A message was just sent from the box: its list goes down to the
    /// newest message on the next frame, even when it had been scrolled up.
    to_bottom: bool,
}

impl ChatUi {
    /// The thread's reply box, or the channel's message box.
    fn composer(&self, thread: bool) -> &Composer {
        if thread {
            &self.thread
        } else {
            &self.channel
        }
    }

    fn composer_mut(&mut self, thread: bool) -> &mut Composer {
        if thread {
            &mut self.thread
        } else {
            &mut self.channel
        }
    }
}

/// The Posts page: the post being written and the filters.
#[derive(Default)]
struct PostsUi {
    channel: u64,
    title: String,
    body: String,
    kind: String,
    sort_old: bool,
    following: bool,
    f_channel: Option<u64>,
    f_author: Option<u64>,
    f_type: Option<String>,
    /// "New Post" was pressed: the title takes the keyboard (and comes into
    /// sight) on the next draw.
    focus_title: bool,
    /// People picked from the text's @ list (so a name two people share
    /// means the one picked), sent with the post.
    picked: Vec<u64>,
}

/// List rows: keyboard focus, the order drawn, dragging and renaming.
#[derive(Default)]
struct RowUi {
    /// The row the Up / Down keys highlight (Enter opens it).
    focus: Option<u64>,
    /// Rows of the List in the order drawn last frame.
    order: Vec<u64>,
    /// Rows and groups drawn this frame (for dropping a dragged row).
    spots: Vec<listview::RowSpot>,
    groups: Vec<Group>,
    /// The List row being dragged to a new place.
    drag: Option<u64>,
    /// The key of the group the dragged row was picked up in (a task can
    /// show in several: one per person or tag).
    drag_group: Option<String>,
    /// A List row being renamed in place: (task, new name).
    rename: Option<(u64, String)>,
    /// Rows scrolled out of view are named widgets this frame (the
    /// accessibility tree is being built: `widgets::accesskit_on`), or only
    /// hold their place.
    named_offscreen: bool,
}

/// Back and forward through the places visited.
#[derive(Default)]
struct NavHistory {
    last: Option<nav::NavSpot>,
    back: Vec<nav::NavSpot>,
    fwd: Vec<nav::NavSpot>,
    skip: bool,
}

/// What the next task created gets.
#[derive(Default)]
struct PendingTask {
    template: Option<TaskTemplate>,
    description: Option<String>,
    /// A history line for the next task added (a form answer says which form).
    log: Option<String>,
    /// The form whose answer the next task added is (`Task::form`).
    form: Option<u64>,
    /// Tags for the next task created from the Create Task window.
    tags: Vec<String>,
    /// The timesheet week the next task added goes on (made from there).
    sheet_week: Option<NaiveDate>,
}

/// The comment being written in the task window.
#[derive(Default)]
struct CommentUi {
    text: String,
    /// People picked from the @mention list while writing a comment, so a
    /// name two people share means the one picked.
    picked: Vec<u64>,
    /// Unsent comment text of tasks other than the one `text` is for.
    drafts: HashMap<u64, String>,
    /// The task `text` belongs to.
    for_task: Option<u64>,
}

/// The Docs hub's sort, filters and search.
#[derive(Default)]
struct DocsUi {
    sort: u8,
    mine: bool,
    /// The Docs hub's own search box and tag filter (not the task list's).
    search: String,
    tag: Option<String>,
}

/// The sidebar's search and filter.
#[derive(Default)]
struct SideUi {
    search_focus: bool,
    filter: Option<&'static str>,
    search: Option<String>,
    /// This frame's channel and DM rows that show an unread count, for
    /// the "Unread messages" pill when some are below the visible part.
    unread_rows: Vec<Rect>,
    /// Where the sidebar scrolls to next frame (after a click on that pill).
    scroll_to: Option<f32>,
    /// "Show all" under AI Chats: every chat, not only the newest few.
    ai_all: bool,
    /// The field for a new category of channels: its name so far and the
    /// channel that goes in it (shell/side_channels.rs).
    new_group: Option<(String, Option<u64>)>,
    /// The category of channels being renamed, and its name so far.
    renaming_group: Option<(u64, String)>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, screenshot: Option<PathBuf>) -> Self {
        setup_fonts(&cc.egui_ctx);
        crate::links::wake(&cc.egui_ctx);
        crate::menubar::wake(&cc.egui_ctx);
        crate::notifier::attach(cc);
        crate::os::attach_window(cc);
        crate::spotlight::listen();
        if screenshot.is_none() {
            // AI tools and scripts on this computer (src/control.rs)
            crate::control::listen(&cc.egui_ctx);
        }
        #[cfg(target_os = "macos")]
        if screenshot.is_none() {
            crate::crashlog::read_system_soon();
        }
        Self::build(screenshot, None)
    }

    /// Builds the app state; `data` is used as-is (and never saved) when given.
    pub(crate) fn build(screenshot: Option<PathBuf>, data: Option<Data>) -> Self {
        let persist = screenshot.is_none() && data.is_none();
        // tests and screenshots are in English; the app follows Settings > Language
        let mut lang_choice = if persist {
            Data::language()
        } else {
            crate::i18n::Choice::En
        };
        // --lang ko / --lang en: for screenshots, without changing the saved choice
        let args: Vec<String> = std::env::args().collect();
        if let Some(l) = args
            .iter()
            .position(|a| a == "--lang")
            .and_then(|i| args.get(i + 1))
        {
            lang_choice = crate::i18n::choice_from_key(l);
        }
        crate::i18n::set_lang(crate::i18n::resolve(lang_choice));
        // reopen the workspace that was open last (a joined team workspace, say)
        let last = if persist {
            Data::last_workspace().filter(|f| f != "data.json")
        } else {
            None
        };
        let mut ws_file = "data.json".to_string();
        let data = match data {
            Some(d) => d,
            None if persist => match last
                .as_deref()
                .and_then(|f| Data::load_file(f).map(|d| (f, d)))
            {
                Some((f, d)) => {
                    ws_file = f.to_string();
                    d
                }
                None => Data::load(),
            },
            None => Data::fresh(),
        };
        let mut data = data;
        data.fix_activity_ids();
        data.fold_legacy_slack();
        together::fill_sync_baseline(&mut data);
        // updates come from the team's server even while a workspace kept
        // only on this computer is open
        if persist {
            if let Some(addr) = together::update_server(&data) {
                crate::updater::set_server(&addr);
            }
        }
        let loc = data
            .first_list()
            .map(Location::List)
            .unwrap_or(Location::Home);
        let t = today();
        let planner_week = data.week_start(t);
        let args: Vec<String> = std::env::args().collect();
        let arg = |k: &str| {
            args.iter()
                .position(|a| a == k)
                .and_then(|i| args.get(i + 1))
                .cloned()
        };
        let view = match arg("--view").as_deref() {
            Some("board") => ViewKind::Board,
            Some("calendar") => ViewKind::Calendar,
            Some("gantt") => ViewKind::Gantt,
            Some("timeline") => ViewKind::Timeline,
            Some("table") => ViewKind::Table,
            _ => ViewKind::List,
        };
        let loc = match arg("--page").as_deref() {
            Some("home") => Location::Home,
            Some("inbox") => Location::Inbox,
            Some("everything") => Location::Everything,
            _ => loc,
        };
        let open_task = if args.iter().any(|a| a == "--open-task") {
            data.tasks.first().map(|t| t.id)
        } else {
            None
        };
        // the sign-in screen: a first start, or logged out last time
        // (--modal welcome / signin / join show its steps for screenshots)
        let start_login = match arg("--modal").as_deref() {
            Some("welcome") => Some(login::LoginScreen::start("")),
            Some("signin") => Some(login::LoginScreen::start("macmini")),
            Some("join") => Some(login::LoginScreen::new(login::LoginPage::Invite, "macmini")),
            _ if persist && data.extra.welcome => {
                Some(login::LoginScreen::start(&login::last_server()))
            }
            _ => None,
        };
        let start_modal = match arg("--modal").as_deref() {
            Some("invite") => Some(Modal::Invite {
                emails: String::new(),
                role: "Member".into(),
            }),
            Some("automations") => Some(Modal::automations(None)),
            Some("fields") => Some(Modal::custom_fields()),
            Some("themes") => Some(Modal::Themes),
            Some("notifications") => Some(Modal::Notifications),
            Some("together") => Some(Modal::Together {
                path: String::new(),
                addr: String::new(),
                code: String::new(),
                result: String::new(),
            }),
            Some("call") => Some(Modal::Call {
                ch: data.channels.first().map(|c| c.id).unwrap_or(0),
                link: String::new(),
            }),
            Some("reminder") => Some(Modal::reminder(String::new(), today())),
            Some("bookmark") => Some(Modal::Bookmark {
                title: String::new(),
                url: String::new(),
                channel: None,
            }),
            Some("channel-bookmarks") => Some(Modal::Bookmark {
                title: String::new(),
                url: String::new(),
                channel: data.channels.first().map(|c| c.id),
            }),
            Some("status") => Some(Modal::SetStatus {
                text: String::new(),
            }),
            Some("channel") => data
                .channels
                .iter()
                .find(|c| c.kind == ChannelKind::Channel)
                .map(|c| Modal::ChannelSettings(c.id)),
            _ => None,
        };
        let mut app = App {
            data,
            loc,
            view,
            open_task,
            search: String::new(),
            me_mode: false,
            collapsed: HashSet::new(),
            expanded_tasks: HashSet::new(),
            adding: None,
            rename: None,
            confirm_delete: None,
            edit_statuses: None,
            status_edit: None,
            palette: None,
            quick_add: None,
            quick_add_key: Default::default(),
            chat: Default::default(),
            post: PostsUi {
                kind: "Announcement".into(),
                ..Default::default()
            },
            row: Default::default(),
            nav: Default::default(),
            pending: Default::default(),
            comment: Default::default(),
            docs: Default::default(),
            side: Default::default(),
            sub_text: String::new(),
            check_text: String::new(),
            tag_text: String::new(),
            dirty: false,
            doc_dirty: false,
            doc_session: Vec::new(),
            persist,
            save_due: std::cell::Cell::new(None),
            data_gen: std::cell::Cell::new(0),
            docs_gen: std::cell::Cell::new(0),
            inbox_cache: Default::default(),
            task_index: Default::default(),
            kept: Default::default(),
            actions: vec![],
            home_collapsed: ["Done"].into_iter().collect(),
            home_all: HashSet::new(),
            section: match arg("--section").as_deref() {
                Some("planner") => Section::Planner,
                Some("chat") => Section::Chat,
                Some("teams") => Section::Teams,
                Some("docs") => Section::Docs,
                Some("dashboards") => Section::Dashboards,
                Some("timesheets") => Section::Timesheets,
                Some("people") => Section::People,
                Some("goals") => Section::Goals,
                Some("forms") => Section::Forms,
                Some("whiteboards") => Section::Whiteboards,
                Some("meetings") => Section::Meetings,
                Some("posts") => Section::Posts,
                Some("artifacts") => Section::Artifacts,
                Some("skills") => Section::Skills,
                _ => Section::Home,
            },
            recent: vec![],
            doc_open: None,
            doc_title_select: None,
            planner_week,
            sheet_week: sunday_week_start(t),
            assignee_filter: None,
            show_search: false,
            search_focus: false,
            modal: start_modal,
            login: start_login,
            notepad_open: false,
            // shown a little longer than usual, as the window may still be opening
            toast: if persist {
                Data::take_unreadable().map(|p| (unreadable_note(&p), now_ts() + 10))
            } else {
                None
            },
            sync_rt: Default::default(),
            crash_dir: persist.then(crate::crashlog::dir),
            live: Default::default(),
            ai: Default::default(),
            making_ws: None,
            deleting_ws: None,
            huddle: if persist {
                huddle::HuddleRt::saved()
            } else {
                Default::default()
            },
            photo: Default::default(),
            voice: Default::default(),
            mini: Default::default(),
            pop: Default::default(),
            notify_rt: Default::default(),
            watch_rt: Default::default(),
            push_rt: Default::default(),
            spotlight: spotlight::SpotlightRt::new(
                persist && cfg!(target_os = "macos"),
                !persist || Data::show_in_spotlight(),
            ),
            menubar: menubar::MenubarRt::new(persist),
            ws_places: HashMap::new(),
            ws_spots: if persist {
                Data::workspace_spots()
            } else {
                HashMap::new()
            },
            create_text: String::new(),
            new_message_open: false,
            dash_open: None,
            meeting_open: None,
            goal: GoalPage::default(),
            ws_file,
            sidebar_collapsed: false,
            tier: Default::default(),
            sheet: Default::default(),
            win_seen: None,
            win_saved: None,
            force_menu: arg("--menu"),
            inbox_tab: nav::InboxTab::Primary,
            channel_find: None,
            channel_panel: Default::default(),
            hub: Default::default(),
            doc_viewed: None,
            temp_app: None,
            team_open: None,
            sheet_entries: false,
            composer_mode: Default::default(),
            my_tasks_open: true,
            sheet_force: false,
            inbox_filter: 0,
            drafts: Drafts::default(),
            files: files::Files::new(if persist {
                Data::dir().join("files")
            } else {
                crate::os::temp_dir().join(format!("wb-files-{:x}", wb_sync::random_u64()))
            }),
            viewer: None,
            file_view: None,
            file_view_kept: vec![],
            message_boxes: vec![],
            downloads: Default::default(),
            downloads_revealed: None,
            file_saves: vec![],
            file_looks: vec![],
            keyboard_cover: 0.0,
            ime: Default::default(),
            touch: touch::TouchScroll::new(),
            wake_in: None,
            picking: None,
            new_channel: None,
            selected: HashSet::new(),
            menu_was_open: false,
            form: Default::default(),
            gantt: GanttUi {
                zoom: Default::default(),
                jump: true,
            },
            cal: CalendarUi {
                month: NaiveDate::from_ymd_opt(t.year(), t.month(), 1).unwrap(),
                week: false,
            },
            shots: Screenshots {
                path: screenshot,
                ..Default::default()
            },
            control: Default::default(),
            paste: Default::default(),
            quit: Default::default(),
            typing_was_on: false,
            focus_was: None,
            previews: Default::default(),
            slack_load: None,
            prefs: listview::ViewPrefs::new(),
            fields_open: false,
            list_width: 0.0,
            filter_open: false,
            personal_saved: None,
            timeline: Default::default(),
            doc_preview: false,
            doc_talk: Default::default(),
            doc_find: Default::default(),
            doc_mode_for: None,
            settings_tab: Default::default(),
            settings_state: None,
            view_prefs: if persist {
                listview::load_prefs()
            } else {
                HashMap::new()
            },
            view_prefs_at: None,
            select_anchor: None,
            sub_adding: None,
            undo_trash: None,
            confirm_bulk_delete: false,
            task_files: vec![],
            wb_adding: Default::default(),
            profile_photo: None,
            bot_icon_pick: None,
            people_profile: None,
            task_files_saved: None,
            sweep: Default::default(),
            lang_choice,
            reminder_about: (None, None),
            link_pending: None,
            link_since: None,
            share_wait: None,
            widget_feed: Default::default(),
        };
        // back where the workspace was left when the app last closed
        app.back_to_ws_spot();
        // for screenshots of the whiteboard page: --whiteboard new (a board
        // just made), <template name> (a board made from it), or list (a few
        // boards and the page that lists them)
        if let Some(w) = arg("--whiteboard") {
            let made: &[&str] = match w.as_str() {
                "list" => &[
                    "Action Plan",
                    "Customer Journey Map",
                    "Organizational Chart",
                    "new",
                ],
                _ => &[w.as_str()],
            };
            for m in made {
                app.new_whiteboard();
                if let Some(id) = app.sweep.wb.open.filter(|_| *m != "new") {
                    app.wb_fill_template(id, m);
                }
            }
            if w == "list" {
                app.sweep.wb.open = None;
                app.sweep.wb.new = None;
            }
        }
        // --form home / edit / fill / answers: the Forms pages with forms in
        // them, for screenshots
        if let Some(tab) = arg("--form") {
            app.screenshot_forms(&tab);
        }
        app
    }

    fn t(&self) -> Theme {
        theme::theme_accent(self.data.dark, &self.data.extra.accent)
    }

    /// Show `msg` in the toast at the bottom of the window for a few seconds.
    fn toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), now_ts()));
    }

    // ---------------------------------------------------------------- data helpers

    /// Where each task is (by id) and which tasks are under each parent, so
    /// views can look tasks up for every row on every frame. Made again
    /// once the workspace changed (`data_changed`) or the number of tasks
    /// did; until then a stale entry can only miss, never give the wrong
    /// task, since every lookup checks what it found.
    fn task_index(&self) -> std::cell::Ref<'_, TaskIndex> {
        let key = (self.data_gen.get(), self.data.tasks.len());
        if self.task_index.borrow().key != Some(key) {
            let mut ix = self.task_index.borrow_mut();
            ix.key = Some(key);
            ix.at.clear();
            ix.children.clear();
            for (i, t) in self.data.tasks.iter().enumerate() {
                ix.at.insert(t.id, i);
                if let Some(p) = t.parent {
                    ix.children.entry(p).or_default().push(i);
                }
            }
        }
        self.task_index.borrow()
    }

    fn task(&self, id: u64) -> Option<&Task> {
        let found = {
            let ix = self.task_index();
            match ix.at.get(&id) {
                Some(&i) => Some(i),
                // the index is up to date and has no such task
                None if !self.dirty => return None,
                None => None,
            }
        };
        if let Some(t) = found.and_then(|i| self.data.tasks.get(i)) {
            if t.id == id {
                return Some(t);
            }
        }
        // a change not taken in yet moved things: look the slow way
        self.data.tasks.iter().find(|t| t.id == id)
    }

    fn subtasks(&self, id: u64) -> Vec<&Task> {
        // archived subtasks only show with the Archived filter on
        let shows = |t: &Task| t.parent == Some(id) && (self.prefs.filter.archived || !t.archived);
        let mut v: Vec<&Task> = if self.dirty {
            // a change not taken in yet may have moved one under it
            self.data.tasks.iter().filter(|t| shows(t)).collect()
        } else {
            let ix = self.task_index();
            ix.children
                .get(&id)
                .into_iter()
                .flatten()
                .filter_map(|&i| self.data.tasks.get(i))
                .filter(|t| shows(t))
                .collect()
        };
        v.sort_by_key(|t| t.order);
        v
    }

    /// Tasks matching the current location and filters (top level only,
    /// plus the subtasks a search finds).
    fn filtered(&self) -> Vec<&Task> {
        // several views ask for these in one pass (Board twice, the
        // sidebar, the List's counts) and on every frame: worked out again
        // only when the workspace or what is shown changes. Only inside a
        // pass and with no change waiting (see `FilteredKey::gen`).
        let key = self.filtered_key();
        let kept = key.as_ref().and_then(|k| {
            self.kept
                .filtered
                .borrow()
                .iter()
                .find(|(kk, _)| kk == k)
                .map(|(_, ids)| ids.clone())
        });
        if let Some(ids) = kept {
            let found: Vec<&Task> = ids.iter().filter_map(|id| self.task(*id)).collect();
            if found.len() == ids.len() {
                return found;
            }
        }
        let v = self.filter_tasks();
        if let Some(k) = key {
            let mut kept = self.kept.filtered.borrow_mut();
            kept.retain(|(kk, _)| *kk != k);
            kept.insert(0, (k, std::rc::Rc::new(v.iter().map(|t| t.id).collect())));
            kept.truncate(kept::FILTERED_KEPT);
        }
        v
    }

    /// What `filtered`'s answer is kept under; none outside a pass or while
    /// a change waits.
    fn filtered_key(&self) -> Option<kept::FilteredKey> {
        let pass = self.kept.pass().filter(|_| !self.dirty);
        pass.map(|_| kept::FilteredKey {
            gen: self.data_gen.get(),
            tasks: self.data.tasks.len(),
            me: self.data.me,
            loc: self.loc,
            search: self.search.clone(),
            me_mode: self.me_mode,
            assignee: self.assignee_filter,
            show_closed: self.prefs.show_closed,
            filter: self.prefs.filter.clone(),
            sort: (self.prefs.sort_by, self.prefs.sort_desc),
            minute: now_ts().div_euclid(60),
        })
    }

    fn filter_tasks(&self) -> Vec<&Task> {
        let lists = self.data.lists_in(self.loc);
        // the clock read once, not once per task
        let day = today();
        let q = self.search.to_lowercase();
        // each list's space and statuses, found once instead of per task
        let info = list_infos(&self.data);
        let mut v: Vec<&Task> = self
            .data
            .tasks
            .iter()
            // subtasks show nested under their parent, except: my assigned
            // subtasks on the personal views, and archived subtasks of a
            // task that isn't archived when the Archived filter is on
            .filter(|t| {
                t.parent.is_none()
                    || (matches!(self.loc, Location::MyTasks | Location::TodayOverdue) && t.assignees.contains(&self.data.me))
                    || (self.prefs.filter.archived && t.archived && !t.parent.and_then(|p| self.task(p)).is_some_and(|p| p.archived))
                    // a search finds subtasks too
                    || !q.is_empty()
            })
            .filter(|t| match self.loc {
                Location::MyTasks => t.assignees.contains(&self.data.me),
                Location::TodayOverdue => t.assignees.contains(&self.data.me) && t.due.map(|d| d <= day).unwrap_or(false) && !self.data.is_closed(t),
                _ => lists.as_ref().map(|l| l.contains(&t.list_id)).unwrap_or(true),
            })
            .filter(|t| q.is_empty() || t.name.to_lowercase().contains(&q) || t.tags.iter().any(|g| g.to_lowercase().contains(&q)))
            .filter(|t| !self.me_mode || t.assignees.contains(&self.data.me))
            .filter(|t| info.get(&t.list_id).and_then(|l| l.private_owner).map(|o| o == self.data.me).unwrap_or(true))
            .filter(|t| matches!(self.loc, Location::List(_)) || !info.get(&t.list_id).is_some_and(|l| l.archived))
            .filter(|t| self.assignee_filter.map(|a| t.assignees.contains(&a)).unwrap_or(true))
            .filter(|t| self.prefs.show_closed || self.prefs.filter.archived || !closed_in(&info, t))
            .filter(|t| self.prefs.filter.matches(t, &self.data))
            .collect();
        self.sort(&mut v);
        v
    }

    /// Not archived, not in an archived list or space and not in someone
    /// else's private space: the tasks personal counts and Home show.
    pub(crate) fn task_visible(&self, t: &Task) -> bool {
        !t.archived
            && !self.data.list_archived(t.list_id)
            && !self
                .data
                .space_of_list(t.list_id)
                .and_then(|s| s.private_owner)
                .is_some_and(|o| o != self.data.me)
    }

    fn sort(&self, v: &mut [&Task]) {
        match self.prefs.sort_by {
            SortBy::Manual => v.sort_by_key(|t| t.order),
            // by day, then by time within it (a day without one last)
            SortBy::DueDate => v.sort_by_key(|t| (t.due.is_none(), t.due_moment(), t.order)),
            SortBy::Priority => {
                v.sort_by_key(|t| (if t.priority == 0 { 9 } else { t.priority }, t.order))
            }
            // each name lowered once, not on every comparison
            SortBy::Name => v.sort_by_cached_key(|t| t.name.to_lowercase()),
            SortBy::Created => v.sort_by_key(|t| std::cmp::Reverse(t.created)),
            SortBy::Updated => v.sort_by_key(|t| std::cmp::Reverse(t.updated)),
            // a day without a time first (it starts with the day), then by time
            SortBy::StartDate => {
                v.sort_by_key(|t| (t.start.is_none(), t.start, t.start_at(), t.order))
            }
            SortBy::Estimate => {
                v.sort_by_key(|t| (t.estimate_min.is_none(), t.estimate_min, t.order))
            }
            SortBy::Status => {
                // in the order the statuses are set up (open first, closed last)
                let order: Vec<String> = self
                    .location_statuses()
                    .into_iter()
                    .map(|s| s.name)
                    .collect();
                v.sort_by_cached_key(|t| {
                    (
                        order
                            .iter()
                            .position(|n| *n == self.data.status_ref(t).name)
                            .unwrap_or(usize::MAX),
                        t.order,
                    )
                });
            }
            SortBy::Assignee => {
                // by the first assignee's name; unassigned last
                let key = |t: &Task| {
                    t.assignees
                        .iter()
                        .filter_map(|a| self.data.member(*a))
                        .map(|m| m.shown().to_lowercase())
                        .min()
                };
                // each task's key worked out once, not on every comparison
                v.sort_by_cached_key(|t| {
                    let k = key(t);
                    (k.is_none(), k, t.order)
                });
            }
        }
        if self.prefs.sort_desc && self.prefs.sort_by != SortBy::Manual {
            v.reverse();
        }
    }

    /// Statuses shown for the current location, in order (union across spaces).
    fn location_statuses(&self) -> Vec<Status> {
        let spaces: Vec<&Space> = match self.loc {
            Location::List(id) => self.data.space_of_list(id).into_iter().collect(),
            Location::Folder(fid) => self
                .data
                .spaces
                .iter()
                .filter(|s| s.folders.iter().any(|f| f.id == fid))
                .collect(),
            Location::Space(sid) => self.data.spaces.iter().filter(|s| s.id == sid).collect(),
            _ => self.data.spaces.iter().collect(),
        };
        let mut out: Vec<Status> = vec![];
        for s in spaces {
            for st in s.statuses_or_default() {
                if !out.iter().any(|o| o.name == st.name) {
                    out.push(st.clone());
                }
            }
        }
        if out.is_empty() {
            out = default_statuses();
        }
        // closed statuses last
        out.sort_by_key(|s| match s.kind {
            StatusKind::Open => 0,
            StatusKind::Custom => 1,
            StatusKind::Done => 2,
            StatusKind::Closed => 3,
        });
        out
    }

    fn groups(&self, tasks: &[&Task], include_empty: bool) -> Vec<Group> {
        // the List and Board ask on every frame: worked out again only when
        // the tasks or what the groups are made from change (inside a pass,
        // with no change waiting, as `filtered`)
        if self.kept.pass().is_none() || self.dirty {
            return self.groups_by(self.prefs.group_by, tasks, include_empty);
        }
        let key = kept::GroupsKey {
            gen: self.data_gen.get(),
            by: self.prefs.group_by,
            include_empty,
            show_closed: self.prefs.show_closed,
            loc: self.loc,
            lang: crate::i18n::lang(),
            theme: self.t(),
            // the due date groups are days from today
            day: today(),
            ids: tasks.iter().map(|t| t.id).collect(),
        };
        let kept = self
            .kept
            .groups
            .borrow()
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, g)| g.clone());
        if let Some(g) = kept {
            return (*g).clone();
        }
        let g = self.groups_by(self.prefs.group_by, tasks, include_empty);
        let mut kept = self.kept.groups.borrow_mut();
        kept.insert(0, (key, std::rc::Rc::new(g.clone())));
        kept.truncate(kept::GROUPS_KEPT);
        g
    }

    /// The groups `tasks` fall into under `by` (the Timeline's lanes use
    /// their own choice, apart from the List's Group setting).
    fn groups_by(&self, by: GroupBy, tasks: &[&Task], include_empty: bool) -> Vec<Group> {
        let t = self.t();
        let mut out: Vec<Group> = vec![];
        match by {
            GroupBy::Status => {
                // each task's status found once (not once per status, each
                // time walking the spaces for its list)
                let info = list_infos(&self.data);
                let mut by_status: HashMap<&str, Vec<u64>> = HashMap::new();
                for x in tasks {
                    by_status
                        .entry(status_in(&info, x).name.as_str())
                        .or_default()
                        .push(x.id);
                }
                for st in self.location_statuses() {
                    if !self.prefs.show_closed
                        && matches!(st.kind, StatusKind::Closed | StatusKind::Done)
                        && !include_empty
                    {
                        continue;
                    }
                    let ids: Vec<u64> =
                        by_status.get(st.name.as_str()).cloned().unwrap_or_default();
                    if ids.is_empty() && !include_empty {
                        continue;
                    }
                    out.push(Group {
                        key: format!("s:{}", st.name),
                        label: crate::i18n::status_text(&st.name).to_uppercase(),
                        color: rgb(st.color),
                        status: Some(st),
                        priority: None,
                        assignee: None,
                        due: None,
                        tasks: ids,
                    });
                }
            }
            GroupBy::Priority => {
                for pr in [1u8, 2, 3, 4, 0] {
                    let ids: Vec<u64> = tasks
                        .iter()
                        .filter(|x| x.priority == pr)
                        .map(|x| x.id)
                        .collect();
                    if ids.is_empty() && !include_empty {
                        continue;
                    }
                    out.push(Group {
                        key: format!("p:{}", pr),
                        label: tr(priority_def(pr).label).to_uppercase(),
                        color: priority_color(pr, &t),
                        status: None,
                        priority: Some(pr),
                        assignee: None,
                        due: None,
                        tasks: ids,
                    });
                }
            }
            GroupBy::Assignee => {
                for m in &self.data.members {
                    let ids: Vec<u64> = tasks
                        .iter()
                        .filter(|x| x.assignees.contains(&m.id))
                        .map(|x| x.id)
                        .collect();
                    if ids.is_empty() && !include_empty {
                        continue;
                    }
                    out.push(Group {
                        key: format!("a:{}", m.id),
                        label: m.shown().to_uppercase(),
                        color: rgb(m.color),
                        status: None,
                        priority: None,
                        assignee: Some(m.id),
                        due: None,
                        tasks: ids,
                    });
                }
                let ids: Vec<u64> = tasks
                    .iter()
                    .filter(|x| x.assignees.is_empty())
                    .map(|x| x.id)
                    .collect();
                if !ids.is_empty() || include_empty {
                    out.push(Group {
                        key: "a:none".into(),
                        label: tr("UNASSIGNED").into(),
                        color: t.text3,
                        status: None,
                        priority: None,
                        assignee: None,
                        due: None,
                        tasks: ids,
                    });
                }
            }
            GroupBy::DueDate => {
                // Bucket rule from the original's due-date grouping (see MECHANICS.md):
                // closed/done -> "done", no date -> "no due date", any past day -> "overdue",
                // otherwise the day offset from today, capped at DUE_GROUP_CAP days ("future").
                let td = today();
                let mut keys: Vec<String> = vec!["-1".into()];
                for i in 0..DUE_GROUP_CAP {
                    keys.push(format!("{}", i));
                }
                keys.push(format!("+{}", DUE_GROUP_CAP));
                keys.push("null".into());
                keys.push("done".into());
                // each task's bucket worked out once, not once per bucket
                let task_keys: Vec<String> = tasks
                    .iter()
                    .map(|x| due_group_key(x.due, self.data.is_closed(x)))
                    .collect();
                for k in keys {
                    if k == "done" && !self.prefs.show_closed && !include_empty {
                        continue;
                    }
                    let ids: Vec<u64> = tasks
                        .iter()
                        .zip(&task_keys)
                        .filter(|(_, tk)| **tk == k)
                        .map(|(x, _)| x.id)
                        .collect();
                    if ids.is_empty() && !include_empty {
                        continue;
                    }
                    let (label, due, color) = match k.as_str() {
                        "-1" => (
                            tr("OVERDUE").to_string(),
                            Some(td - Duration::days(1)),
                            t.danger,
                        ),
                        "0" => (tr("TODAY").to_string(), Some(td), WARN_ORANGE),
                        "1" => (
                            tr("TOMORROW").to_string(),
                            Some(td + Duration::days(1)),
                            rgb([0x10, 0x90, 0xe0]),
                        ),
                        "null" => (tr("NO DUE DATE").to_string(), None, t.text3),
                        "done" => (tr("DONE").to_string(), None, rgb([0x00, 0x88, 0x44])),
                        _ if k.starts_with('+') => (
                            tr("FUTURE").to_string(),
                            Some(td + Duration::days(DUE_GROUP_CAP)),
                            rgb([0x5f, 0x55, 0xee]),
                        ),
                        _ => {
                            let n: i64 = k.parse().unwrap_or(2);
                            let d = td + Duration::days(n);
                            (
                                d.text("%A").to_uppercase(),
                                Some(d),
                                rgb([0x44, 0x66, 0xff]),
                            )
                        }
                    };
                    out.push(Group {
                        key: format!("d:{}", k),
                        label,
                        color,
                        status: None,
                        priority: None,
                        assignee: None,
                        due,
                        tasks: ids,
                    });
                }
            }
            GroupBy::Tags => {
                // a task with several tags shows under each of them
                let mut tags: Vec<String> =
                    tasks.iter().flat_map(|x| x.tags.iter().cloned()).collect();
                tags.sort_by_key(|g| g.to_lowercase());
                tags.dedup();
                for tag in tags {
                    let ids: Vec<u64> = tasks
                        .iter()
                        .filter(|x| x.tags.contains(&tag))
                        .map(|x| x.id)
                        .collect();
                    out.push(Group {
                        key: format!("t:{}", tag),
                        label: tag.to_uppercase(),
                        color: tag_color(&tag),
                        status: None,
                        priority: None,
                        assignee: None,
                        due: None,
                        tasks: ids,
                    });
                }
                let ids: Vec<u64> = tasks
                    .iter()
                    .filter(|x| x.tags.is_empty())
                    .map(|x| x.id)
                    .collect();
                if !ids.is_empty() || include_empty {
                    out.push(Group {
                        key: "t:".into(),
                        label: tr("NO TAGS").into(),
                        color: t.text3,
                        status: None,
                        priority: None,
                        assignee: None,
                        due: None,
                        tasks: ids,
                    });
                }
            }
            GroupBy::List => {
                let mut lists: Vec<u64> = self.data.lists_in(self.loc).unwrap_or_default();
                for x in tasks {
                    if !lists.contains(&x.list_id) {
                        lists.push(x.list_id);
                    }
                }
                for l in lists {
                    let ids: Vec<u64> = tasks
                        .iter()
                        .filter(|x| x.list_id == l)
                        .map(|x| x.id)
                        .collect();
                    if ids.is_empty() && !include_empty {
                        continue;
                    }
                    let color = self
                        .data
                        .list_item(l)
                        .and_then(|li| li.color)
                        .map(rgb)
                        .unwrap_or(t.text2);
                    out.push(Group {
                        key: format!("l:{}", l),
                        label: self.data.list_name(l).to_uppercase(),
                        color,
                        status: None,
                        priority: None,
                        assignee: None,
                        due: None,
                        tasks: ids,
                    });
                }
            }
            GroupBy::None => {
                out.push(Group {
                    key: "all".into(),
                    label: tr("ALL TASKS").into(),
                    color: t.solid(),
                    status: None,
                    priority: None,
                    assignee: None,
                    due: None,
                    tasks: tasks.iter().map(|x| x.id).collect(),
                });
            }
        }
        out
    }

    /// The list new tasks go to from the current location.
    fn default_list(&self) -> Option<u64> {
        match self.loc {
            // (a List that is gone: somewhere else)
            Location::List(id) => (self.data.space_of_list(id).is_some())
                .then_some(id)
                .or_else(|| self.first_editable_list()),
            // (a space or folder shared with me to view only keeps its own
            // list: adding there is refused with the reason)
            _ => self
                .data
                .lists_in(self.loc)
                .and_then(|v| v.into_iter().find(|l| !self.data.list_archived(*l)))
                .or_else(|| self.first_editable_list()),
        }
    }

    /// `Data::first_list`, skipping spaces shared with me to view or
    /// comment only (a task added there would be refused); the first list
    /// at all when I can edit none.
    pub(super) fn first_editable_list(&self) -> Option<u64> {
        let editable = self
            .data
            .spaces
            .iter()
            .filter(|s| !s.archived && !s.private_owner.is_some_and(|o| o != self.data.me))
            .filter(|s| self.space_level(s.id) >= crate::sync::Level::Edit)
            .find_map(|s| {
                s.folders
                    .iter()
                    .flat_map(|f| f.lists.iter())
                    .chain(s.lists.iter())
                    .find(|l| !l.archived)
                    .map(|l| l.id)
            });
        editable.or_else(|| self.data.first_list())
    }

    /// The list a group stands for (Group: List), or None.
    fn group_list(g: &Group) -> Option<u64> {
        g.key.strip_prefix("l:").and_then(|x| x.parse().ok())
    }

    /// The tag a group stands for (Group: Tags; "" for No tags), or None.
    fn group_tag(g: &Group) -> Option<&str> {
        g.key.strip_prefix("t:")
    }

    /// Gives a task the field value of the group it is dropped into, from
    /// the group it was picked up in (the List's rows and the Board's cards
    /// both come here). Nothing changes when it goes back where it came
    /// from. A task shown under each of its people or tags trades only the
    /// one it was dragged out of, keeping the rest; the due date's DONE
    /// group closes it and keeps its date.
    fn move_to_group(&self, task: &mut Task, from: Option<&Group>, g: &Group) {
        if from.is_some_and(|f| f.key == g.key) {
            return;
        }
        match self.prefs.group_by {
            GroupBy::Status => {
                if let Some(st) = &g.status {
                    if self
                        .data
                        .statuses_for_list(task.list_id)
                        .iter()
                        .any(|s| s.name == st.name)
                    {
                        task.status = st.name.clone();
                    }
                }
            }
            GroupBy::Priority => task.priority = g.priority.unwrap_or(0),
            GroupBy::Assignee => match g.assignee {
                None => task.assignees.clear(),
                // with Multiple Assignees off a task has one
                Some(to) if !self.data.extra.apps.multiple_assignees => task.assignees = vec![to],
                Some(to) => {
                    if let Some(old) = from.and_then(|f| f.assignee) {
                        task.assignees.retain(|a| *a != old);
                    }
                    if !task.assignees.contains(&to) {
                        task.assignees.push(to);
                    }
                }
            },
            GroupBy::DueDate if g.key == "d:done" => {
                let own = self.data.statuses_for_list(task.list_id);
                if let Some(s) = own
                    .iter()
                    .find(|s| s.kind == StatusKind::Done)
                    .or_else(|| own.iter().find(|s| s.kind == StatusKind::Closed))
                {
                    task.status = s.name.clone();
                }
            }
            GroupBy::DueDate => task.due = g.due,
            GroupBy::Tags => match Self::group_tag(g) {
                Some("") => task.tags.clear(),
                Some(tag) => {
                    if let Some(old) = from.and_then(Self::group_tag).filter(|x| !x.is_empty()) {
                        task.tags.retain(|x| x != old);
                    }
                    if !task.tags.iter().any(|x| x == tag) {
                        task.tags.push(tag.to_string());
                    }
                }
                None => {}
            },
            GroupBy::List => {
                if let Some(l) = Self::group_list(g) {
                    task.list_id = l;
                }
            }
            GroupBy::None => {}
        }
    }

    /// Adds a task in the group; false (and the next step offered) when
    /// there is no List for it.
    fn add_from_group(&mut self, g: &Group, name: String, open: bool) -> bool {
        let Some(list) = Self::group_list(g).or_else(|| self.default_list()) else {
            self.need_a_list();
            return false;
        };
        if let Some(tag) = Self::group_tag(g).filter(|x| !x.is_empty()) {
            self.pending.tags.push(tag.to_string());
        }
        let mut assignees = vec![];
        if let Some(a) = g.assignee {
            assignees.push(a);
        }
        // on the personal views a new task is mine (and due today on Today &
        // Overdue), or it would leave the page as soon as it's made
        let personal = matches!(self.loc, Location::MyTasks | Location::TodayOverdue);
        if personal && !assignees.contains(&self.data.me) {
            // with Multiple Assignees off a task has one: me
            if !self.data.extra.apps.multiple_assignees {
                assignees.clear();
            }
            assignees.push(self.data.me);
        }
        let due = if self.loc == Location::TodayOverdue {
            g.due.filter(|d| *d <= today()).or(Some(today()))
        } else {
            g.due
        };
        self.actions.push(Action::Add {
            list,
            name,
            status: g.status.as_ref().map(|s| s.name.clone()),
            priority: g.priority.unwrap_or(DEFAULT_PRIORITY),
            assignees,
            due,
            parent: None,
            open,
        });
        true
    }

    // ---------------------------------------------------------------- actions

    fn apply_actions(&mut self) {
        let actions = std::mem::take(&mut self.actions);
        if actions.iter().any(|a| matches!(a, Action::DeleteTask(_))) {
            // a new delete: the Undo bar offers this one only
            self.undo_trash = Some((vec![], now_ts()));
        }
        let any = !actions.is_empty();
        for a in actions {
            self.apply(a);
        }
        // goals my actions moved (tasks closed or reopened) are settled
        // now, in my name, not later by the clock as if someone else had
        if any && !self.data.extra.goals.is_empty() {
            let me = self.data.me;
            self.goal_watch_by(me, now_ts());
        }
    }

    /// Puts an edited task in place of the one it was: its history, the
    /// confetti and the automations its new status sets off, a repeating
    /// task's next one.
    fn replace_task(&mut self, mut new: Task) {
        let me = self.data.me;
        if let Some(idx) = self.data.tasks.iter().position(|t| t.id == new.id) {
            let old = self.data.tasks[idx].clone();
            new.tidy_times(&old);
            self.data.log_task_changes(&old, &mut new, me);
            if new.name.trim().is_empty() {
                new.name = old.name.clone();
            }
            if old.status != new.status && self.data.lab(Lab::Confetti) {
                let closes = self.data.statuses_for_list(new.list_id).iter().any(|s| {
                    s.name == new.status && matches!(s.kind, StatusKind::Closed | StatusKind::Done)
                });
                if closes {
                    self.toast(trf!("\u{1F389} Nice! \"{}\" is complete", new.name));
                }
            }
            let mut move_to = None;
            if old.status != new.status {
                let space = self.data.space_of_list(new.list_id).map(|s| s.id);
                let rules: Vec<Automation> = self
                    .data
                    .extra
                    .automations
                    .iter()
                    .filter(|a| {
                        a.enabled
                            && a.trigger_status == new.status
                            && a.list.is_none_or(|l| l == new.list_id || Some(l) == space)
                    })
                    .cloned()
                    .collect();
                for a in rules {
                    match a.action.as_str() {
                        "assign" => {
                            if let Ok(uid) = a.value.parse::<u64>() {
                                if !self.data.extra.apps.multiple_assignees {
                                    new.assignees = vec![uid];
                                } else if !new.assignees.contains(&uid) {
                                    new.assignees.push(uid);
                                    new.activity
                                        .push(self.data.about_line(me, "assigned to", uid));
                                }
                            }
                        }
                        "priority" => {
                            if let Ok(p) = a.value.parse::<u8>() {
                                new.priority = p.min(4);
                            }
                        }
                        "move" => {
                            if let Ok(l) = a.value.parse::<u64>() {
                                if self.data.space_of_list(l).is_some() {
                                    // moved below, with subtasks and statuses, as Move does
                                    move_to = Some(l);
                                }
                            }
                        }
                        _ => new.activity.push(Activity {
                            ts: now_ts(),
                            author: me,
                            text: a.value.clone(),
                            comment: true,
                            mentions: self.data.mentions_in(&a.value),
                            ..Default::default()
                        }),
                    }
                    new.log(me, format!("Automation ran: {}", self.describe_action(&a)));
                }
            }
            self.roll_recurring(&old, &mut new);
            new.updated = now_ts();
            let nid = new.id;
            // put in another List (dropped on a List group): it goes as
            // Move takes it, with its subtasks and a status that List has
            let to_list = (new.list_id != old.list_id).then_some(new.list_id);
            if to_list.is_some() {
                new.list_id = old.list_id;
            }
            self.data.tasks[idx] = new;
            self.dirty = true;
            if let Some(l) = to_list {
                self.move_tasks_quietly(&[nid], l);
            }
            if let Some(l) = move_to {
                self.move_tasks(&[nid], l);
            }
        }
    }

    /// Deletes a task with its subtasks into one Trash entry.
    fn delete_task(&mut self, id: u64) {
        let kill = self.with_descendants(id);
        let removed: Vec<Task> = self
            .data
            .tasks
            .iter()
            .filter(|t| kill.contains(&t.id))
            .cloned()
            .collect();
        if let Some(first) = removed.iter().find(|t| t.id == id) {
            let tid = self.data.new_id();
            let title = first.name.clone();
            self.data.extra.trash.push(TrashItem {
                id: tid,
                kind: "Task".into(),
                title,
                deleted: now_ts(),
                payload: serde_json::to_string(&removed).unwrap_or_default(),
            });
            if let Some((v, _)) = self.undo_trash.as_mut() {
                v.push(tid);
            }
        }
        self.data.tasks.retain(|t| !kill.contains(&t.id));
        if self.open_task.map(|o| kill.contains(&o)).unwrap_or(false) {
            self.open_task = None;
        }
        self.dirty = true;
    }

    /// Makes a task (`Action::Add`), with the template, description, tags
    /// and the like waiting in `pending`.
    fn add_task(&mut self, add: Action) {
        let Action::Add {
            list,
            name,
            status,
            priority,
            assignees,
            due,
            parent,
            open,
        } = add
        else {
            return;
        };
        let me = self.data.me;
        let id = self.data.new_id();
        let statuses = self.data.statuses_for_list(list);
        let status = status.unwrap_or_else(|| statuses[0].name.clone());
        let order = self.data.tasks.iter().map(|t| t.order).max().unwrap_or(0) + 1;
        let now = now_ts();
        // people put on the task as it is made hear about it like a later assignment
        let mut activity = vec![Activity {
            ts: now,
            author: me,
            text: "created this task".into(),
            comment: false,
            ..Default::default()
        }];
        activity.extend(
            assignees
                .iter()
                .filter(|a| **a != me)
                .map(|a| self.data.about_line(me, "assigned to", *a)),
        );
        self.data.tasks.push(Task {
            id,
            list_id: list,
            parent,
            name: if name.trim().is_empty() {
                tr("Untitled task").into()
            } else {
                name.trim().to_string()
            },
            description: String::new(),
            status,
            priority,
            assignees,
            start: None,
            due,
            start_time: None,
            due_time: None,
            tags: vec![],
            checklist: vec![],
            activity,
            time_entries: vec![],
            timer_started: None,
            timer_by: None,
            timers: vec![],
            estimate_min: None,
            created: now,
            updated: now,
            order,
            custom: Default::default(),
            recur: None,
            recur_day: None,
            archived: false,
            done_at: None,
            closed_at: None,
            milestone: false,
            watchers: vec![],
            unwatched: None,
            waiting_on: vec![],
            linked: vec![],
            attachments: vec![],
            form: self.pending.form.take(),
        });
        if let Some(ws) = self.pending.sheet_week.take() {
            self.add_sheet_rows(ws, vec![id]);
        }
        if let Some(tp) = self.pending.template.take() {
            if let Some(t) = self.data.tasks.iter_mut().find(|t| t.id == id) {
                t.description = tp.description.clone();
                t.tags = tp.tags.clone();
                t.checklist = tp
                    .checklist
                    .iter()
                    .map(|c| CheckItem {
                        text: c.clone(),
                        done: false,
                        assignee: None,
                    })
                    .collect();
            }
        }
        if let Some(desc) = self.pending.description.take() {
            if let Some(t) = self.data.tasks.iter_mut().find(|t| t.id == id) {
                t.description = desc;
            }
        }
        if let Some(line) = self.pending.log.take() {
            if let Some(t) = self.data.tasks.iter_mut().find(|t| t.id == id) {
                t.log(me, line);
            }
        }
        let tags = std::mem::take(&mut self.pending.tags);
        if !tags.is_empty() {
            if let Some(t) = self.data.tasks.iter_mut().find(|t| t.id == id) {
                for tag in tags {
                    if !t.tags.contains(&tag) {
                        t.tags.push(tag);
                    }
                }
            }
        }
        self.dirty = true;
        if open {
            self.open_task = Some(id);
        }
    }

    /// A task drawn as a chip, card or bar (`resp`): `name` for screen
    /// readers and tests, the task's menu on a right click, and a click
    /// opens it.
    pub(super) fn task_hit(&mut self, resp: &egui::Response, tid: u64, name: &str) {
        name_it(resp, name);
        resp.context_menu(|ui| self.task_menu(ui, tid));
        if resp.clicked() {
            self.actions.push(Action::Open(tid));
        }
    }

    fn apply(&mut self, a: Action) {
        // a space shared with me to view or comment only (the server would put it back)
        if let Some(why) = self.refused_here(&a) {
            if matches!(a, Action::Add { .. }) {
                // what was waiting for this task (description, tags, form
                // answer...) must not land on the next one made elsewhere
                self.pending = Default::default();
            }
            self.toast(tr(why));
            return;
        }
        match a {
            Action::Open(id) => {
                self.open_task = Some(id);
                self.recent.retain(|r| *r != id);
                self.recent.insert(0, id);
                self.recent.truncate(6);
                self.swap_comment_draft(id);
            }
            Action::Replace(mut new) => self.replace_task(new),
            add @ Action::Add { .. } => self.add_task(add),
            Action::DeleteTask(id) => self.delete_task(id),
            Action::Go(l) => {
                if !matches!(
                    l,
                    Location::Home
                        | Location::Inbox
                        | Location::Replies
                        | Location::Assigned
                        | Location::MyTasks
                        | Location::TodayOverdue
                ) && !self.data.location_exists(l)
                {
                    return;
                }
                self.section = Section::Home;
                if matches!(l, Location::Space(_))
                    && self.loc != l
                    && !self.data.extra.hidden_views.iter().any(|h| h == "Overview")
                {
                    // spaces open on their Overview, as in the original
                    self.view = ViewKind::Overview;
                } else if self.view == ViewKind::Overview
                    && !matches!(l, Location::Space(_) | Location::Folder(_))
                {
                    // Overview only covers a space or a folder
                    self.view = ViewKind::List;
                }
                if self.loc != l {
                    self.selected.clear();
                }
                self.loc = l;
                self.open_task = None;
                self.collapsed.clear();
            }
            Action::ToggleSpace(id) => {
                if let Some(s) = self.data.spaces.iter_mut().find(|s| s.id == id) {
                    s.expanded = !s.expanded;
                    self.dirty = true;
                }
            }
            Action::ToggleFolder(id) => {
                for s in &mut self.data.spaces {
                    for f in &mut s.folders {
                        if f.id == id {
                            f.expanded = !f.expanded;
                            self.dirty = true;
                        }
                    }
                }
            }
            Action::NewSpace => {
                let id = self.data.new_id();
                let lid = self.data.new_id();
                let color = STATUS_PALETTE[1 + (self.data.spaces.len() * 3) % 13];
                self.data.spaces.push(Space {
                    id,
                    name: tr("New Space").into(),
                    color,
                    statuses: default_statuses(),
                    folders: vec![],
                    lists: vec![ListItem {
                        id: lid,
                        name: tr("List").into(),
                        ..Default::default()
                    }],
                    expanded: true,
                    private_owner: None,
                    ..Default::default()
                });
                self.rename = Some((Target::Space(id), tr("New Space").into()));
                self.dirty = true;
            }
            Action::NewFolder(sid) => {
                let id = self.data.new_id();
                let lid = self.data.new_id();
                if let Some(s) = self.data.spaces.iter_mut().find(|s| s.id == sid) {
                    s.folders.push(Folder {
                        id,
                        name: tr("New Folder").into(),
                        lists: vec![ListItem {
                            id: lid,
                            name: tr("List").into(),
                            ..Default::default()
                        }],
                        expanded: true,
                        archived: false,
                    });
                    s.expanded = true;
                }
                self.rename = Some((Target::Folder(id), tr("New Folder").into()));
                self.dirty = true;
            }
            Action::NewList { space, folder } => {
                let id = self.data.new_id();
                if let Some(s) = self.data.spaces.iter_mut().find(|s| s.id == space) {
                    s.expanded = true;
                    let item = ListItem {
                        id,
                        name: tr("New List").into(),
                        ..Default::default()
                    };
                    match folder {
                        Some(fid) => {
                            if let Some(f) = s.folders.iter_mut().find(|f| f.id == fid) {
                                f.expanded = true;
                                f.lists.push(item);
                            }
                        }
                        None => s.lists.push(item),
                    }
                }
                self.loc = Location::List(id);
                self.rename = Some((Target::List(id), tr("New List").into()));
                self.dirty = true;
            }
            Action::StartRename(tg) => {
                let name = match tg {
                    Target::Space(id) => self.data.location_name(Location::Space(id)),
                    Target::Folder(id) => self.data.location_name(Location::Folder(id)),
                    Target::List(id) => self.data.location_name(Location::List(id)),
                    Target::Task(id) => self.task(id).map(|t| t.name.clone()).unwrap_or_default(),
                };
                self.rename = Some((tg, name));
            }
            Action::AskDelete(tg) => self.confirm_delete = Some(tg),
            Action::ToggleTimer(id) => {
                let now = now_ts();
                let Some(task) = self.task(id) else { return };
                // one timer per person per task: teammates' timers keep running
                if self.data.is_my_timer(task) {
                    self.data.stop_my_timer(id, now);
                } else {
                    // I track one task at a time
                    self.data.stop_my_timers(now);
                    self.data.start_my_timer(id, now);
                }
                self.dirty = true;
            }
            Action::StopOldTimer(id) => {
                self.data.stop_ownerless_timer(id, now_ts());
                self.dirty = true;
            }
            Action::ToggleFavorite(l) => {
                if let Some(i) = self.data.favorites.iter().position(|f| *f == l) {
                    self.data.favorites.remove(i);
                } else {
                    self.data.favorites.push(l);
                }
                self.dirty = true;
            }
            Action::EditStatuses(sid) => {
                // another space's editor: the open one's edits are done first
                if self.edit_statuses != Some(sid) {
                    self.finish_status_edit();
                }
                self.edit_statuses = Some(sid);
            }
            Action::SetSpaceColor(sid, c) => {
                if let Some(s) = self.data.spaces.iter_mut().find(|s| s.id == sid) {
                    s.color = c;
                    self.dirty = true;
                }
            }
        }
    }

    /// Applies an `Action::Add` now and returns the new task's id, or
    /// `None` when it was refused (a space shared to view or comment only).
    /// Callers that change the new task afterwards use this instead of
    /// guessing it from `next_id` or the last task, which belong to
    /// something else when the Add was refused.
    pub(super) fn add_now(&mut self, add: Action) -> Option<u64> {
        let n = self.data.tasks.len();
        self.apply(add);
        // add_task pushes the new task at the end
        self.data.tasks.get(n).map(|t| t.id)
    }

    fn finish_rename(&mut self, tg: Target, name: String) {
        let name = name.trim().to_string();
        if name.is_empty() {
            return;
        }
        match tg {
            Target::Space(id) => {
                if let Some(s) = self.data.spaces.iter_mut().find(|s| s.id == id) {
                    s.name = name;
                }
            }
            Target::Folder(id) => {
                for s in &mut self.data.spaces {
                    for f in &mut s.folders {
                        if f.id == id {
                            f.name = name.clone();
                        }
                    }
                }
            }
            Target::List(id) => {
                for s in &mut self.data.spaces {
                    for l in s
                        .lists
                        .iter_mut()
                        .chain(s.folders.iter_mut().flat_map(|f| f.lists.iter_mut()))
                    {
                        if l.id == id {
                            l.name = name.clone();
                        }
                    }
                }
            }
            Target::Task(id) => {
                if let Some(t) = self.data.tasks.iter_mut().find(|t| t.id == id) {
                    t.name = name;
                }
            }
        }
        self.dirty = true;
    }

    fn do_delete(&mut self, tg: Target) {
        let mut lists: Vec<u64> = vec![];
        match tg {
            Target::Space(id) => {
                if let Some(l) = self.data.lists_in(Location::Space(id)) {
                    lists = l;
                }
                // the lists inside go to Trash one by one, like deleting a
                // list, and the space itself after them, so it can come back
                let mut entries = vec![];
                for &l in &lists {
                    self.trash_list(l);
                    entries.extend(self.last_trash_id());
                }
                if let Some(mut space) = self.data.spaces.iter().find(|s| s.id == id).cloned() {
                    space.lists.clear();
                    for f in &mut space.folders {
                        f.lists.clear();
                    }
                    let title = space.name.clone();
                    let payload = serde_json::to_string(&SpaceTrash {
                        space,
                        lists: entries,
                    })
                    .unwrap_or_default();
                    let tid = self.data.new_id();
                    self.data.extra.trash.push(TrashItem {
                        id: tid,
                        kind: "Space".into(),
                        title,
                        deleted: now_ts(),
                        payload,
                    });
                }
                self.data.spaces.retain(|s| s.id != id);
            }
            Target::Folder(id) => {
                if let Some(l) = self.data.lists_in(Location::Folder(id)) {
                    lists = l;
                }
                let mut entries = vec![];
                for &l in &lists {
                    self.trash_list(l);
                    entries.extend(self.last_trash_id());
                }
                let found = self.data.spaces.iter().find_map(|s| {
                    s.folders
                        .iter()
                        .find(|f| f.id == id)
                        .map(|f| (s.id, f.clone()))
                });
                if let Some((space, mut folder)) = found {
                    folder.lists.clear();
                    let title = folder.name.clone();
                    let payload = serde_json::to_string(&FolderTrash {
                        space,
                        folder,
                        lists: entries,
                    })
                    .unwrap_or_default();
                    let tid = self.data.new_id();
                    self.data.extra.trash.push(TrashItem {
                        id: tid,
                        kind: "Folder".into(),
                        title,
                        deleted: now_ts(),
                        payload,
                    });
                }
                for s in &mut self.data.spaces {
                    s.folders.retain(|f| f.id != id);
                }
            }
            Target::List(id) => {
                lists = vec![id];
                self.trash_list(id);
                for s in &mut self.data.spaces {
                    s.lists.retain(|l| l.id != id);
                    for f in &mut s.folders {
                        f.lists.retain(|l| l.id != id);
                    }
                }
            }
            Target::Task(id) => {
                self.apply(Action::DeleteTask(id));
                return;
            }
        }
        self.data.tasks.retain(|t| !lists.contains(&t.list_id));
        let data = &self.data;
        self.data.favorites = data
            .favorites
            .iter()
            .copied()
            .filter(|f| data.location_exists(*f))
            .collect();
        if !self.data.location_exists(self.loc) {
            self.loc = Location::Home;
        }
        self.dirty = true;
    }

    /// Passes status renames typed in the status editor on to the space's
    /// tasks as they are typed. `orig` holds the name tasks carry for each
    /// status (None: added in the editor). A rename waits while the new name
    /// is empty, matches another status, or is the name another status's
    /// tasks still carry, so two statuses' tasks never merge.
    fn follow_status_renames(&mut self, si: usize, orig: &mut [Option<String>]) {
        let Some(sp) = self.data.spaces.get(si) else {
            return;
        };
        let sid = sp.id;
        let names: Vec<String> = sp.statuses.iter().map(|s| s.name.clone()).collect();
        // statuses whose new name can be passed on; a name another status's
        // tasks still carry is only free when that status moves off it in
        // the same step (a swap)
        let mut ok: Vec<bool> = (0..orig.len())
            .map(|i| match (&orig[i], names.get(i)) {
                (Some(old), Some(new)) => {
                    new != old
                        && !new.trim().is_empty()
                        && !names.iter().enumerate().any(|(j, n)| j != i && n == new)
                }
                _ => false,
            })
            .collect();
        loop {
            let mut again = false;
            for i in 0..ok.len() {
                if ok[i]
                    && orig.iter().enumerate().any(|(j, o)| {
                        j != i && !ok[j] && o.as_deref() == names.get(i).map(|s| s.as_str())
                    })
                {
                    ok[i] = false;
                    again = true;
                }
            }
            if !again {
                break;
            }
        }
        let mut map: Vec<(String, String)> = vec![];
        for (i, o) in orig.iter_mut().enumerate() {
            if ok[i] {
                map.push((o.clone().unwrap_or_default(), names[i].clone()));
                *o = Some(names[i].clone());
            }
        }
        if map.is_empty() {
            return;
        }
        let lists = self.data.lists_in(Location::Space(sid)).unwrap_or_default();
        for t in self
            .data
            .tasks
            .iter_mut()
            .filter(|t| lists.contains(&t.list_id))
        {
            if let Some((_, new)) = map.iter().find(|(old, _)| *old == t.status) {
                t.status = new.clone();
            }
        }
        self.dirty = true;
    }

    /// A status rename is done (the name field lost focus, Enter, a delete
    /// or the editor closed): tasks follow, and automations follow from the
    /// name they had when the last rename was done (`rules`) to the name
    /// now, so a name only passed through while typing (another space's
    /// status, say) never catches a workspace-wide automation.
    fn commit_status_renames(
        &mut self,
        si: usize,
        orig: &mut [Option<String>],
        rules: &mut [Option<String>],
    ) {
        self.follow_status_renames(si, orig);
        let Some(sp) = self.data.spaces.get(si) else {
            return;
        };
        let sid = sp.id;
        let mut map: Vec<(String, String)> = vec![];
        for (r, o) in rules.iter_mut().zip(orig.iter()) {
            if let (Some(old), Some(new)) = (r.as_ref(), o.as_ref()) {
                if old != new {
                    map.push((old.clone(), new.clone()));
                }
            }
            *r = o.clone();
        }
        if map.is_empty() {
            return;
        }
        let lists = self.data.lists_in(Location::Space(sid)).unwrap_or_default();
        self.retarget_automations_all(sid, &lists, &map);
        self.dirty = true;
    }

    /// The status editor's bookkeeping for space `si`: what was kept while
    /// it is open, fitted to the statuses now (`fit_status_edit`), or, just
    /// opened, the names the statuses have now.
    fn status_edit_lists(&self, si: usize) -> StatusEdit {
        let sp = &self.data.spaces[si];
        self.status_edit
            .as_ref()
            .filter(|e| e.space == sp.id)
            .and_then(|e| self.fit_status_edit(e))
            .unwrap_or_else(|| StatusEdit::fresh(sp.id, &sp.statuses))
    }

    /// Fits status editor bookkeeping kept from an earlier frame to its
    /// space's statuses now. Unchanged, it is as it was; after a teammate's
    /// change each status is found again by the name the editor last saw
    /// on it, so a status that moved keeps its pending renames and its
    /// boxes, and one removed takes its row along. A status not found (a
    /// teammate added or renamed it, and their app moved its tasks) starts
    /// afresh on its name. None when the space is gone.
    fn fit_status_edit(&self, e: &StatusEdit) -> Option<StatusEdit> {
        let sp = self.data.spaces.iter().find(|s| s.id == e.space)?;
        if !e.rows_ok() {
            return Some(StatusEdit::fresh(sp.id, &sp.statuses));
        }
        let names: Vec<String> = sp.statuses.iter().map(|s| s.name.clone()).collect();
        if names == e.seen {
            return Some(e.clone());
        }
        let mut used = vec![false; e.seen.len()];
        let mut out = StatusEdit {
            space: e.space,
            orig: vec![],
            rules: vec![],
            seen: names.clone(),
            keys: vec![],
            last_key: e.last_key,
        };
        for n in names {
            match (0..e.seen.len()).find(|&k| !used[k] && e.seen[k] == n) {
                Some(k) => {
                    used[k] = true;
                    out.orig.push(e.orig[k].clone());
                    out.rules.push(e.rules[k].clone());
                    out.keys.push(e.keys[k]);
                }
                None => {
                    out.last_key += 1;
                    out.orig.push(Some(n.clone()));
                    out.rules.push(Some(n));
                    out.keys.push(out.last_key);
                }
            }
        }
        Some(out)
    }

    /// The status editor is done with its space (closed, switched to another
    /// space, or the app quits): renames reach tasks and automations, and a
    /// name left empty or taken goes back, so no task is left on a status
    /// that doesn't exist.
    fn finish_status_edit(&mut self) {
        let Some(sid) = self.edit_statuses.take() else {
            self.status_edit = None;
            return;
        };
        let kept = self.status_edit.take().filter(|e| e.space == sid);
        let kept = kept.or_else(|| {
            let sp = self.data.spaces.iter().find(|s| s.id == sid)?;
            Some(StatusEdit::fresh(sid, &sp.statuses))
        });
        self.settle_status_edit(kept);
    }

    /// Commits and settles one space's status edits (see `finish_status_edit`).
    fn settle_status_edit(&mut self, edit: Option<StatusEdit>) {
        // (fitted first: a teammate's change may have come in since it was kept)
        let Some(StatusEdit {
            space: sid,
            mut orig,
            mut rules,
            ..
        }) = edit.and_then(|e| self.fit_status_edit(&e))
        else {
            return;
        };
        let Some(si) = self.data.spaces.iter().position(|s| s.id == sid) else {
            return;
        };
        if orig.len() != self.data.spaces[si].statuses.len() || rules.len() != orig.len() {
            return;
        }
        self.commit_status_renames(si, &mut orig, &mut rules);
        if self.settle_status_names(si, &orig) {
            self.toast(tr(
                "A status name that was empty or already used went back to its last name",
            ));
        }
    }

    /// The status editor closes: a name still empty or taken goes back to
    /// the last name its tasks carry (a status added in the editor gets a
    /// free name), so no task is left on a status that doesn't exist.
    /// Returns whether a name had to be changed.
    fn settle_status_names(&mut self, si: usize, orig: &[Option<String>]) -> bool {
        let Some(sp) = self.data.spaces.get_mut(si) else {
            return false;
        };
        let mut fixed = false;
        for (st, o) in sp.statuses.iter_mut().zip(orig.iter()) {
            if let Some(o) = o {
                if st.name != *o {
                    st.name = o.clone();
                    fixed = true;
                }
            }
        }
        for i in 0..sp.statuses.len() {
            if orig.get(i).is_some_and(|o| o.is_some()) {
                continue;
            }
            let taken = |sp: &Space, n: &str| {
                sp.statuses
                    .iter()
                    .enumerate()
                    .any(|(j, s)| j != i && s.name == n)
            };
            let name = sp.statuses[i].name.trim().to_string();
            if !name.is_empty() && !taken(sp, &name) {
                continue;
            }
            let base = if name.is_empty() {
                "new status".to_string()
            } else {
                name
            };
            let mut cand = base.clone();
            let mut k = 2;
            while taken(sp, &cand) {
                cand = format!("{} {}", base, k);
                k += 1;
            }
            sp.statuses[i].name = cand;
            fixed = true;
        }
        if fixed {
            self.dirty = true;
        }
        fixed
    }

    /// Points automations on status `old` of space `sid` to `new` (see
    /// `retarget_automations_all`).
    fn retarget_automations(&mut self, sid: u64, lists: &[u64], old: &str, new: &str) {
        self.retarget_automations_all(sid, lists, &[(old.to_string(), new.to_string())]);
    }

    /// Points automations on each status `old` of space `sid` to its `new`,
    /// all at once (so swapping two names swaps their rules): those that
    /// run in the space or one of its lists always, workspace-wide ones
    /// only when no other space has a status called `old`.
    fn retarget_automations_all(&mut self, sid: u64, lists: &[u64], map: &[(String, String)]) {
        let elsewhere: Vec<bool> = map
            .iter()
            .map(|(old, _)| {
                self.data
                    .spaces
                    .iter()
                    .any(|s| s.id != sid && s.statuses.iter().any(|x| x.name == *old))
            })
            .collect();
        for a in self.data.extra.automations.iter_mut() {
            let Some(k) = map.iter().position(|(old, _)| *old == a.trigger_status) else {
                continue;
            };
            let here = match a.list {
                Some(l) => l == sid || lists.contains(&l),
                None => !elsewhere[k],
            };
            if here {
                a.trigger_status = map[k].1.clone();
            }
        }
    }

    #[cfg(test)]
    /// Moves the tasks of a status deleted in the status editor to a status of
    /// the same kind (else the first one) and notes it in each task's history.
    fn move_off_status(&mut self, si: usize, old: &str, kind: StatusKind, orig: &[Option<String>]) {
        self.move_off_status_with(si, old, old, kind, orig);
    }

    /// `move_off_status` where the automations of the deleted status are
    /// still on `rule_old` (its rename wasn't done when it was deleted).
    fn move_off_status_with(
        &mut self,
        si: usize,
        old: &str,
        rule_old: &str,
        kind: StatusKind,
        orig: &[Option<String>],
    ) {
        let Some(sp) = self.data.spaces.get(si) else {
            return;
        };
        let sid = sp.id;
        // the name tasks carry for the status they move to
        let carried = |i: usize| {
            orig.get(i)
                .cloned()
                .flatten()
                .unwrap_or_else(|| sp.statuses[i].name.clone())
        };
        let Some(to_i) =
            sp.statuses
                .iter()
                .position(|s| s.kind == kind)
                .or(if sp.statuses.is_empty() {
                    None
                } else {
                    Some(0)
                })
        else {
            return;
        };
        let to = carried(to_i);
        let shown = sp.statuses[to_i].name.clone();
        let lists = self.data.lists_in(Location::Space(sid)).unwrap_or_default();
        let me = self.data.me;
        for t in self
            .data
            .tasks
            .iter_mut()
            .filter(|t| lists.contains(&t.list_id) && t.status == old)
        {
            t.status = to.clone();
            t.log(
                me,
                format!(
                    "changed status from {} to {}",
                    old.to_uppercase(),
                    shown.to_uppercase()
                ),
            );
        }
        // automations on the deleted status follow its tasks
        self.retarget_automations(sid, &lists, rule_old, &to);
        self.dirty = true;
    }

    /// Puts a list, with its settings, place and tasks, into Trash (the list
    /// itself is removed by the caller).
    fn trash_list(&mut self, id: u64) {
        let Some(sp) = self.data.space_of_list(id) else {
            return;
        };
        let space = sp.id;
        let folder = sp
            .folders
            .iter()
            .find(|f| f.lists.iter().any(|l| l.id == id))
            .map(|f| f.id);
        let Some(list) = self.data.list_item(id).cloned() else {
            return;
        };
        let tasks: Vec<Task> = self
            .data
            .tasks
            .iter()
            .filter(|t| t.list_id == id)
            .cloned()
            .collect();
        let title = list.name.clone();
        let statuses = sp.statuses.clone();
        let payload = serde_json::to_string(&ListTrash {
            space,
            folder,
            list,
            tasks,
            statuses,
        })
        .unwrap_or_default();
        let tid = self.data.new_id();
        self.data.extra.trash.push(TrashItem {
            id: tid,
            kind: "List".into(),
            title,
            deleted: now_ts(),
            payload,
        });
    }

    /// The id of the Trash entry made last (by `trash_list`).
    fn last_trash_id(&self) -> Option<u64> {
        self.data.extra.trash.last().map(|x| x.id)
    }

    // ---------------------------------------------------------------- top bar

    fn open_quick_add(&mut self, due: Option<NaiveDate>) {
        if let Some(list) = self.default_list() {
            let mut qa = QuickAdd {
                list,
                due,
                priority: DEFAULT_PRIORITY,
                ..Default::default()
            };
            // made from My Tasks / Today & Overdue: mine (and due today there)
            if self.section == Section::Home
                && matches!(self.loc, Location::MyTasks | Location::TodayOverdue)
            {
                qa.assignees.push(self.data.me);
                if self.loc == Location::TodayOverdue && qa.due.is_none() {
                    qa.due = Some(today());
                }
            }
            self.quick_add = Some(qa);
        } else {
            self.need_a_list();
        }
    }

    /// No List a new task could go in: say why and open the next step, a
    /// new List (or a new Space first, which comes with a List).
    pub(super) fn need_a_list(&mut self) {
        let msg = if self.open_spaces().is_empty() {
            "Tasks live in a List. Make a Space first: it comes with one."
        } else {
            "Tasks live in a List. Make one first."
        };
        self.toast(tr(msg));
        self.offer_new_list(self.current_space());
    }

    /// The New List dialog, or New Space when there is no Space to put a
    /// List in yet (the Home Lists card does the same).
    pub(super) fn offer_new_list(&mut self, space: Option<u64>) {
        if self.open_spaces().is_empty() {
            self.modal = Some(Modal::NewSpace {
                name: String::new(),
                color: STATUS_PALETTE[1 + (self.data.spaces.len() * 3) % 13],
            });
        } else {
            self.open_new_list(space, None);
        }
    }

    // ---------------------------------------------------------------- sidebar

    // ---------------------------------------------------------------- content

    fn content(&mut self, ctx: &egui::Context) {
        let t = self.t();
        // a page that changes fades in; a new view of the same List does the
        // same under the header. Fading only: sliding it while the header
        // and toolbar above stay put read as the layout jumping
        let key = self.shown_page();
        // (one key for every page, so a change between sections is seen;
        // the view has its own)
        let key = ("page_fade", key);
        let view_key = ("view_fade", self.view as u64);
        fn fade_in<R>(ui: &mut Ui, key: (&str, u64), add: impl FnOnce(&mut Ui) -> R) -> R {
            let id = egui::Id::new(key.0);
            crate::motion::enter(ui, id, key.1, vec2(0.0, 0.0), add)
        }
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(t.app_bg)
                    // a gap from the rail like on the right and bottom: with
                    // none, the rail's and the card's round top corners met
                    // and left a notch between them
                    .inner_margin(egui::Margin {
                        left: 6,
                        right: 6,
                        top: 0,
                        bottom: 6,
                    }),
            )
            .show(ctx, |ui| {
                let card = ui.available_rect_before_wrap();
                ui.painter().rect_filled(card, 8.0, t.bg);
                let mut inner = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(card.shrink(1.0))
                        .layout(Layout::top_down(Align::Min)),
                );
                inner.set_clip_rect(card.shrink(1.0));
                let ui = &mut inner;
                if !self.recent.is_empty() && !self.data.extra.hide_tray {
                    self.tray(ui);
                }
                let page = egui::Frame::new().fill(t.bg);
                match self.section {
                    Section::Home
                    | Section::Chat
                    | Section::Posts
                    | Section::Meetings
                    | Section::Artifacts
                    | Section::Skills
                        if self.page_covered() =>
                    {
                        // a compact window's home screen fills it: no page
                        // under it (a channel there would count as read)
                        self.sidebar(ui);
                    }
                    Section::Home => {
                        self.sidebar(ui);
                        let shown =
                            egui::CentralPanel::default()
                                .frame(page)
                                .show_inside(ui, |ui| {
                                    fade_in(ui, key, |ui| match self.loc {
                                        Location::Home => self.home(ui),
                                        Location::Inbox => self.inbox_page(ui),
                                        Location::Replies => {
                                            self.comments_page(ui, CommentsPage::Replies)
                                        }
                                        Location::Assigned => {
                                            self.comments_page(ui, CommentsPage::Assigned)
                                        }
                                        _ => {
                                            self.header(ui);
                                            let rect = ui.available_rect_before_wrap();
                                            ui.scope_builder(
                                                egui::UiBuilder::new()
                                                    .max_rect(rect.shrink2(vec2(16.0, 0.0))),
                                                |ui| {
                                                    fade_in(ui, view_key, |ui| match self.view {
                                                        ViewKind::Overview => {
                                                            self.overview_view(ui)
                                                        }
                                                        ViewKind::List => self.list_view(ui),
                                                        ViewKind::Board => self.board_view(ui),
                                                        ViewKind::Calendar => {
                                                            self.calendar_view(ui)
                                                        }
                                                        ViewKind::Gantt => self.gantt_view(ui),
                                                        ViewKind::Timeline => {
                                                            self.timeline_view(ui)
                                                        }
                                                        ViewKind::Table => self.table_view(ui),
                                                    })
                                                },
                                            );
                                        }
                                    })
                                });
                        // the bar of bulk actions keeps to the page
                        ui.ctx().data_mut(|d| {
                            d.insert_temp(egui::Id::new(parity::BULK_PAGE), shown.response.rect)
                        });
                    }
                    Section::Chat => {
                        self.sidebar(ui);
                        egui::CentralPanel::default()
                            .frame(page)
                            .show_inside(ui, |ui| fade_in(ui, key, |ui| self.chat(ui)));
                    }
                    Section::Planner => {
                        egui::CentralPanel::default()
                            .frame(page)
                            .show_inside(ui, |ui| fade_in(ui, key, |ui| self.planner(ui)));
                    }
                    Section::Posts => {
                        self.sidebar(ui);
                        self.profile_panel(ui);
                        egui::CentralPanel::default()
                            .frame(page)
                            .show_inside(ui, |ui| fade_in(ui, key, |ui| self.posts_page(ui)));
                    }
                    Section::Artifacts => {
                        self.sidebar(ui);
                        egui::CentralPanel::default()
                            .frame(page)
                            .show_inside(ui, |ui| fade_in(ui, key, |ui| self.artifacts_page(ui)));
                    }
                    Section::Skills => {
                        self.sidebar(ui);
                        egui::CentralPanel::default()
                            .frame(page)
                            .show_inside(ui, |ui| fade_in(ui, key, |ui| self.skills_page(ui)));
                    }
                    Section::Meetings => {
                        self.sidebar(ui);
                        egui::CentralPanel::default()
                            .frame(page)
                            .show_inside(ui, |ui| fade_in(ui, key, |ui| self.meetings_page(ui)));
                    }
                    Section::People => {
                        self.people_profile_panel(ui);
                        egui::CentralPanel::default()
                            .frame(page)
                            .show_inside(ui, |ui| fade_in(ui, key, |ui| self.people_page(ui)));
                    }
                    Section::Goals => {
                        egui::CentralPanel::default()
                            .frame(page)
                            .show_inside(ui, |ui| fade_in(ui, key, |ui| self.goals_hub(ui)));
                    }
                    Section::Forms => {
                        egui::CentralPanel::default()
                            .frame(page)
                            .show_inside(ui, |ui| fade_in(ui, key, |ui| self.forms_hub(ui)));
                    }
                    Section::Whiteboards => {
                        egui::CentralPanel::default()
                            .frame(page)
                            .show_inside(ui, |ui| fade_in(ui, key, |ui| self.whiteboards_hub(ui)));
                    }
                    Section::Settings => {
                        egui::CentralPanel::default()
                            .frame(page)
                            .show_inside(ui, |ui| fade_in(ui, key, |ui| self.settings_page(ui)));
                    }
                    Section::Ai => {
                        egui::CentralPanel::default()
                            .frame(page)
                            .show_inside(ui, |ui| fade_in(ui, key, |ui| self.ai_page(ui)));
                    }
                    Section::Teams => {
                        egui::CentralPanel::default()
                            .frame(page)
                            .show_inside(ui, |ui| fade_in(ui, key, |ui| self.teams_hub(ui)));
                    }
                    Section::Docs => {
                        egui::CentralPanel::default()
                            .frame(page)
                            .show_inside(ui, |ui| fade_in(ui, key, |ui| self.docs_hub(ui)));
                    }
                    Section::Dashboards => {
                        egui::CentralPanel::default()
                            .frame(page)
                            .show_inside(ui, |ui| fade_in(ui, key, |ui| self.dashboards_hub(ui)));
                    }
                    Section::Timesheets => {
                        egui::CentralPanel::default()
                            .frame(page)
                            .show_inside(ui, |ui| fade_in(ui, key, |ui| self.timesheets_hub(ui)));
                    }
                }
                ui.painter().rect_stroke(
                    card,
                    8.0,
                    Stroke::new(1.0_f32, t.border),
                    egui::StrokeKind::Inside,
                );
            });
    }

    // ---------------------------------------------------------------- list view

    // ---------------------------------------------------------------- board view

    // ---------------------------------------------------------------- calendar view

    /// A Calendar task's name and status as drawn (empty and the first
    /// status if it went away during the frame).
    fn cal_name_status(&self, id: u64) -> (String, Status) {
        match self.task(id) {
            Some(t) => (t.name.clone(), self.data.status_of(t)),
            None => (String::new(), default_statuses_ref()[0].clone()),
        }
    }

    fn calendar_view(&mut self, ui: &mut Ui) {
        let t = self.t();
        let td = today();
        // the week view keeps its own anchor (any day inside the shown week)
        let week_anchor: NaiveDate = ui
            .data(|d| d.get_temp(egui::Id::new("cal_week_anchor")))
            .unwrap_or(td);
        let mut week_anchor = week_anchor;
        // wraps in a small window: the week's dates ran under Week / Month
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("Today")).clicked() {
                self.cal.month = NaiveDate::from_ymd_opt(td.year(), td.month(), 1).unwrap();
                week_anchor = td;
            }
            let (back, fwd) = icons::period_arrows(ui, &t);
            if back {
                if self.cal.week {
                    week_anchor -= Duration::days(7);
                } else {
                    self.cal.month = add_months(self.cal.month, -1);
                }
            }
            if fwd {
                if self.cal.week {
                    week_anchor += Duration::days(7);
                } else {
                    self.cal.month = add_months(self.cal.month, 1);
                }
            }
            let narrow = self.tier == shell::Tier::Compact;
            let title = if self.cal.week {
                week_range(sunday_week_start(week_anchor))
            } else if narrow {
                // the month's short name leaves Month and Week room
                self.cal.month.text("%b %Y")
            } else {
                self.cal.month.text("%B %Y")
            };
            let title = RichText::new(title)
                .size(if narrow { 14.0 } else { 17.0 })
                .strong();
            let title_w = egui::WidgetText::from(title.clone())
                .into_galley(
                    ui,
                    Some(egui::TextWrapMode::Extend),
                    f32::INFINITY,
                    egui::TextStyle::Body,
                )
                .size()
                .x;
            crate::widgets::wrap_unless_room(ui, title_w);
            ui.add(egui::Label::new(title).extend());
            let button = egui::TextStyle::Button.resolve(ui.style());
            let toggles_w = ["Week", "Month"]
                .iter()
                .map(|s| {
                    ui.painter()
                        .layout_no_wrap(tr(s).to_string(), button.clone(), t.text)
                        .size()
                        .x
                        + 2.0 * ui.spacing().button_padding.x
                })
                .sum::<f32>()
                + 2.0 * ui.spacing().item_spacing.x;
            crate::widgets::wrap_unless_room(ui, toggles_w);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.selectable_label(!self.cal.week, tr("Month")).clicked() {
                    self.cal.week = false;
                    self.cal.month =
                        NaiveDate::from_ymd_opt(week_anchor.year(), week_anchor.month(), 1)
                            .unwrap();
                }
                if ui.selectable_label(self.cal.week, tr("Week")).clicked() {
                    self.cal.week = true;
                }
            });
        });
        ui.data_mut(|d| d.insert_temp(egui::Id::new("cal_week_anchor"), week_anchor));
        ui.add_space(6.0);
        let full = ui.available_rect_before_wrap();
        let compact = self.tier == shell::Tier::Compact;
        let side_w = if compact { 0.0 } else { 230.0 };
        let gap = if compact { 0.0 } else { 10.0 };
        let avail = Rect::from_min_max(full.min, pos2(full.right() - side_w - gap, full.bottom()));
        let side = Rect::from_min_max(pos2(full.right() - side_w, full.top()), full.max);
        let cw = avail.width() / 7.0;
        let head = 26.0;
        let rows = if self.cal.week { 1 } else { 6 };
        let ch = if self.cal.week {
            (avail.height() - head - 10.0).max(200.0)
        } else {
            ((avail.height() - head - 34.0) / 6.0).max(96.0)
        };
        let area = Rect::from_min_size(avail.min, vec2(avail.width(), head + ch * rows as f32));
        ui.allocate_rect(full, Sense::hover());
        let p = ui.painter().clone();
        for (i, d) in ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"]
            .iter()
            .enumerate()
        {
            p.text(
                pos2(
                    area.left() + cw * i as f32 + DAY_NUM.x,
                    area.top() + head / 2.0,
                ),
                Align2::LEFT_CENTER,
                tr(d),
                FontId::proportional(12.0),
                t.text3,
            );
        }
        // the grid begins on Sunday (its weekday labels are fixed)
        let start = sunday_week_start(if self.cal.week {
            week_anchor
        } else {
            self.cal.month
        });
        // a task dragged from the Unscheduled panel or another day
        let dragging = egui::DragAndDrop::has_payload_of_type::<u64>(ui.ctx());
        let released = ui.input(|i| i.pointer.any_released());
        let mut drop_on: Option<NaiveDate> = None;
        // bar labels: (room, x, text, font, colour), drawn over all the days
        let mut labels: Vec<(Rect, f32, String, FontId, Color32)> = vec![];
        // a task with a start and a due date shows on every day between
        let span = |x: &CalTask| match (x.start, x.due) {
            (Some(s), Some(e)) if s <= e => Some((s, e)),
            (_, Some(e)) => Some((e, e)),
            _ => None,
        };
        // the time a bar starts at: its start time, or a one-day task's due time
        let bar_time = |x: &CalTask, s: NaiveDate, e: NaiveDate| match x.start_at {
            Some(at) if x.start == Some(s) => Some(at),
            _ if s == e => x.due_at,
            _ => None,
        };
        // the tasks the grid and the side panel can show (unscheduled,
        // overdue): only their dates are copied (they're drawn while the app
        // changes); names and statuses are looked up as they're drawn
        let grid_end = start + Duration::days(rows as i64 * 7 - 1);
        let tasks: Vec<CalTask> = {
            let now = now_local();
            self.filtered()
                .into_iter()
                .map(|x| (x, CalTask::of(x)))
                .filter(|(x, c)| {
                    x.due.is_none()
                        || span(c).is_some_and(|(s, e)| s <= grid_end && e >= start)
                        || (x.is_overdue_at(now) && !self.data.is_closed(x))
                })
                .map(|(_, c)| c)
                .collect()
        };
        // each week row gives every bar one line for all its days, so a bar
        // that runs over several days stays in one piece: earlier starts and
        // longer bars take the top lines, then all-day before timed ones
        // each week's bars with their lines: (task, first day, last day, line)
        let mut week_bars: Vec<Vec<(CalTask, NaiveDate, NaiveDate, usize)>> = vec![];
        for w in 0..rows as i64 {
            let ws = start + Duration::days(w * 7);
            let we = ws + Duration::days(6);
            let mut week: Vec<(&CalTask, NaiveDate, NaiveDate, NaiveDate, NaiveDate)> = tasks
                .iter()
                .filter_map(|x| {
                    span(x)
                        .filter(|(s, e)| *s <= we && *e >= ws)
                        .map(|(s, e)| (x, s, e, s.max(ws), e.min(we)))
                })
                .collect();
            week.sort_by_key(|(x, s, e, a, b)| {
                let at = bar_time(x, *s, *e);
                (
                    *a,
                    std::cmp::Reverse((*b - *a).num_days()),
                    at.is_some(),
                    at,
                    x.id,
                )
            });
            // the last day each line is taken up to
            let mut until: Vec<NaiveDate> = vec![];
            let mut bars = vec![];
            for (x, s, e, a, b) in week {
                let lane = match until.iter().position(|u| *u < a) {
                    Some(l) => l,
                    None => {
                        until.push(b);
                        until.len() - 1
                    }
                };
                until[lane] = b;
                bars.push((*x, s, e, lane));
            }
            week_bars.push(bars);
        }
        for i in 0..(rows * 7) as i64 {
            let d = start + Duration::days(i);
            let cell = Rect::from_min_size(
                pos2(
                    area.left() + cw * (i % 7) as f32,
                    area.top() + head + ch * (i / 7) as f32,
                ),
                vec2(cw, ch),
            );
            let in_month = self.cal.week || d.month() == self.cal.month.month();
            if !in_month {
                p.rect_filled(cell, 0.0, t.column_bg);
            }
            let hov = ui.rect_contains_pointer(cell);
            if dragging && hov {
                p.rect_filled(cell, 0.0, t.selected_bg);
                if released {
                    drop_on = Some(d);
                }
            }
            p.rect_stroke(
                cell,
                0.0,
                Stroke::new(0.5_f32, t.border),
                egui::StrokeKind::Inside,
            );
            // today's number keeps its place (it moved left of the other
            // days) inside a circle clear of the day's top line
            let num_pos = cell.left_top() + DAY_NUM;
            let num = p.layout_no_wrap(
                d.day().to_string(),
                FontId::proportional(12.0),
                if d == td {
                    Color32::WHITE
                } else if in_month {
                    t.text
                } else {
                    t.text3
                },
            );
            if d == td {
                p.circle_filled(num_pos + vec2(num.size().x / 2.0, 0.0), 10.0, t.danger);
            }
            p.galley(
                num_pos - vec2(0.0, num.size().y / 2.0),
                num,
                Color32::PLACEHOLDER,
            );
            if hov && !dragging {
                let br = Rect::from_center_size(
                    cell.right_top() + vec2(-14.0, DAY_NUM.y),
                    vec2(20.0, 20.0),
                );
                let b = ui.interact(br, ui.id().with(("caladd", i)), Sense::click());
                name_it(&b, &format!("Add task on {}", d));
                p.rect_filled(br, 4.0, if b.hovered() { t.selected_bg } else { t.hover });
                icons::paint_plus(&p, br.center(), 14.0, t.text2);
                if b.clicked() {
                    self.open_quick_add(Some(d));
                }
            }
            let week_row = i / 7;
            // this week's bars on this day (a line holds one bar a day)
            let mut day_tasks: Vec<(CalTask, NaiveDate, NaiveDate, usize)> = week_bars
                [week_row as usize]
                .iter()
                .filter(|(_, s, e, _)| *s <= d && d <= *e)
                .copied()
                .collect();
            day_tasks.sort_by_key(|x| x.3);
            // lines of 22 that fit under the day number; when some don't, the
            // last line that fits says "+N more" instead
            let fit = ((ch - 24.0) / 22.0).floor().max(1.0) as usize;
            let needed = day_tasks.last().map(|x| x.3 + 1).unwrap_or(0);
            let max = if needed > fit { fit - 1 } else { fit };
            for (task, s0, e0, k) in day_tasks.iter().copied() {
                if k >= max {
                    let hidden = day_tasks.iter().filter(|x| x.3 >= max).count();
                    let more = Rect::from_min_size(
                        cell.left_top() + vec2(4.0, 26.0 + 22.0 * max as f32),
                        vec2(cw - 8.0, 20.0),
                    );
                    let mr = ui.interact(more, ui.id().with(("calmore", i)), Sense::click());
                    name_it(&mr, &format!("More tasks on {}", d));
                    if mr.hovered() {
                        p.rect_filled(more, 4.0, t.hover);
                    }
                    p.text(
                        more.left_center() + vec2(4.0, 0.0),
                        Align2::LEFT_CENTER,
                        trf!("+{} more", hidden),
                        FontId::proportional(11.5),
                        if mr.hovered() { t.text } else { t.text3 },
                    );
                    // the day's whole list in a popup
                    let all: Vec<(u64, String, Status)> = day_tasks
                        .iter()
                        .map(|(x, _, _, _)| {
                            let (name, st) = self.cal_name_status(x.id);
                            (x.id, name, st)
                        })
                        .collect();
                    popup(ui, &mr, ui.id().with(("calmore_pop", i)), 240.0, |ui| {
                        ui.label(RichText::new(d.text("%A, %b %-d")).strong());
                        ui.add_space(4.0);
                        for (tid, name, st) in &all {
                            let r = menu_row(ui, &t, name, false, |p, c| {
                                paint_status_circle(p, c, 5.5, st)
                            });
                            if r.clicked() {
                                self.actions.push(Action::Open(*tid));
                                close_popup(ui);
                            }
                        }
                    });
                    break;
                }
                let starts = d == s0 || i % 7 == 0;
                let goes_on = d < e0 && i % 7 != 6;
                let left = if d > s0 && i % 7 != 0 {
                    cell.left()
                } else {
                    cell.left() + 4.0
                };
                let right = if goes_on {
                    cell.right()
                } else {
                    cell.right() - 4.0
                };
                let r = Rect::from_min_max(
                    pos2(left, cell.top() + 26.0 + 22.0 * k as f32),
                    pos2(right, cell.top() + 46.0 + 22.0 * k as f32),
                );
                let resp = ui.interact(
                    r,
                    ui.id().with(("calt", task.id, i)),
                    Sense::click_and_drag(),
                );
                if resp.drag_started() {
                    egui::DragAndDrop::set_payload(ui.ctx(), task.id);
                    // remember the day it was picked up by, to move a span as a whole
                    ui.data_mut(|m| m.insert_temp(egui::Id::new("cal_grab"), d));
                }
                let (task_name, st) = self.cal_name_status(task.id);
                name_it(&resp, &format!("Task {}", task_name));
                let col = rgb(st.color);
                let round = egui::CornerRadius {
                    nw: if d > s0 && i % 7 != 0 { 0 } else { 4 },
                    sw: if d > s0 && i % 7 != 0 { 0 } else { 4 },
                    ne: if goes_on { 0 } else { 4 },
                    se: if goes_on { 0 } else { 4 },
                };
                p.rect_filled(
                    r,
                    round,
                    if resp.hovered() {
                        col.gamma_multiply(0.30)
                    } else {
                        col.gamma_multiply(0.16)
                    },
                );
                if starts {
                    p.rect_filled(Rect::from_min_size(r.min, vec2(3.0, r.height())), 2.0, col);
                    // the label may use the bar's whole length in this week; it
                    // is drawn after all days so later days don't paint over it
                    let week_end = start + Duration::days(week_row * 7 + 6);
                    let days = (e0.min(week_end) - d).num_days() as f32;
                    let room = Rect::from_min_max(r.min, pos2(r.right() + cw * days, r.bottom()));
                    let mut label_x = r.left() + 8.0;
                    if let Some(at) = bar_time(&task, s0, e0).filter(|_| d == s0) {
                        let font = FontId::proportional(11.0);
                        let w = p
                            .layout_no_wrap(fmt_time(at), font.clone(), t.text2)
                            .size()
                            .x;
                        labels.push((room, label_x, fmt_time(at), font, t.text2));
                        label_x += w + 4.0;
                    }
                    let font = FontId::proportional(12.0);
                    let name = fit_text(&p, &task_name, &font, room.right() - 4.0 - label_x);
                    labels.push((room, label_x, name, font, t.text));
                }
                self.task_hit(&resp, task.id, &format!("Calendar {} {}", task_name, d));
            }
        }
        for (room, x, text, font, color) in labels {
            p.with_clip_rect(room).text(
                pos2(x, room.center().y),
                Align2::LEFT_CENTER,
                text,
                font,
                color,
            );
        }
        // Unscheduled / Overdue panel (none in a compact window: the days take it all)
        if side.width() > 0.0 {
            // Unscheduled / Overdue panel
            p.rect_filled(side, 8.0, t.column_bg);
            let mut side_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(side.shrink(10.0))
                    .layout(Layout::top_down(Align::Min)),
            );
            let tab: u8 = side_ui
                .data(|d| d.get_temp(egui::Id::new("cal_side_tab")))
                .unwrap_or(0);
            let unscheduled: Vec<CalTask> =
                tasks.iter().filter(|x| x.due.is_none()).copied().collect();
            let now = now_local();
            let overdue: Vec<CalTask> = tasks
                .iter()
                .filter(|x| {
                    self.task(x.id)
                        .is_some_and(|t| t.is_overdue_at(now) && !self.data.is_closed(t))
                })
                .copied()
                .collect();
            let mut new_tab = tab;
            side_ui.horizontal(|ui| {
                if ui
                    .selectable_label(tab == 0, trf!("{} Unscheduled", unscheduled.len()))
                    .clicked()
                {
                    new_tab = 0;
                }
                if ui
                    .selectable_label(tab == 1, trf!("{} Overdue", overdue.len()))
                    .clicked()
                {
                    new_tab = 1;
                }
            });
            side_ui.data_mut(|d| d.insert_temp(egui::Id::new("cal_side_tab"), new_tab));
            side_ui.label(
                RichText::new(tr("Drag a task onto a day to schedule it."))
                    .small()
                    .color(t.text3),
            );
            side_ui.add_space(4.0);
            let list = if tab == 0 { unscheduled } else { overdue };
            // rows out of sight are widgets only for the accessibility tree
            // or an open menu; otherwise they only hold their place
            let named = accesskit_on(side_ui.ctx()) || any_menu_was_open(side_ui.ctx());
            egui::ScrollArea::vertical()
                .id_salt("cal_side")
                .auto_shrink([false, false])
                .show(&mut side_ui, |ui| {
                    for task in list {
                        let w = ui.available_width();
                        let next = Rect::from_min_size(ui.cursor().min, vec2(w, 30.0));
                        if !named && !ui.is_rect_visible(next) {
                            ui.allocate_space(vec2(w, 30.0));
                            ui.add_space(4.0);
                            continue;
                        }
                        let (task_name, st) = self.cal_name_status(task.id);
                        let (r, resp) =
                            ui.allocate_exact_size(vec2(w, 30.0), Sense::click_and_drag());
                        name_it(&resp, &format!("Task {}", task_name));
                        if resp.drag_started() {
                            egui::DragAndDrop::set_payload(ui.ctx(), task.id);
                            ui.data_mut(|m| m.remove::<NaiveDate>(egui::Id::new("cal_grab")));
                        }
                        ui.painter().rect_filled(
                            r,
                            6.0,
                            if resp.hovered() { t.hover } else { t.card },
                        );
                        ui.painter().rect_stroke(
                            r,
                            6.0,
                            Stroke::new(1.0_f32, t.border),
                            egui::StrokeKind::Inside,
                        );
                        paint_status_circle(
                            ui.painter(),
                            r.left_center() + vec2(14.0, 0.0),
                            6.0,
                            &st,
                        );
                        // shortened with an ellipsis, not cut at the card's edge
                        let font = FontId::proportional(12.5);
                        let fit = fit_text(ui.painter(), &task_name, &font, r.width() - 38.0);
                        ui.painter().text(
                            r.left_center() + vec2(28.0, 0.0),
                            Align2::LEFT_CENTER,
                            fit,
                            font,
                            t.text,
                        );
                        self.task_hit(&resp, task.id, &format!("Unscheduled {}", task_name));
                        ui.add_space(4.0);
                    }
                });
        }
        if dragging {
            if let Some(pos) = ui.ctx().pointer_hover_pos() {
                egui::Area::new(egui::Id::new("cal_drag_ghost"))
                    .order(egui::Order::Tooltip)
                    .fixed_pos(pos + vec2(10.0, 6.0))
                    .show(ui.ctx(), |ui| {
                        icons::icon_label(
                            ui,
                            Icon::Calendar,
                            RichText::new(tr("Drop on a day")).small(),
                            t.text2,
                        );
                    });
            }
        }
        if let Some(d) = drop_on {
            if let Some(id) = egui::DragAndDrop::take_payload::<u64>(ui.ctx()) {
                let grab: Option<NaiveDate> =
                    ui.data_mut(|m| m.remove_temp(egui::Id::new("cal_grab")));
                if let Some(mut task) = self.task(*id).cloned() {
                    match (grab, task.start, task.due) {
                        // a task picked up from the grid moves by as many days as it was dragged
                        (Some(g), s, Some(e)) => {
                            let delta = d - g;
                            task.due = Some(e + delta);
                            task.start = s.map(|s| s + delta);
                        }
                        _ => {
                            task.due = Some(d);
                            if task.start.map_or(false, |s| s > d) {
                                task.start = Some(d);
                            }
                        }
                    }
                    self.actions.push(Action::Replace(task));
                }
            }
        } else if released && dragging {
            egui::DragAndDrop::clear_payload(ui.ctx());
        }
    }

    // ---------------------------------------------------------------- gantt view

    fn gantt_view(&mut self, ui: &mut Ui) {
        let t = self.t();
        // each task's subtasks follow it once it is expanded; a row's task
        // is copied only when the row is in sight
        let (rows, undated) = {
            let tasks = self.filtered();
            let undated = tasks
                .iter()
                .filter(|x| x.start.is_none() && x.due.is_none())
                .count();
            let mut rows: Vec<(u64, usize, usize)> = vec![];
            for task in tasks {
                let subs: Vec<&Task> = self
                    .subtasks(task.id)
                    .into_iter()
                    .filter(|x| !x.archived)
                    .collect();
                rows.push((task.id, 0, subs.len()));
                if self.expanded_tasks.contains(&task.id) {
                    rows.extend(subs.into_iter().map(|x| (x.id, 1, 0)));
                }
            }
            (rows, undated)
        };
        let td = today();
        let sc = timebar::DayScale::new(self.gantt.zoom, td);
        let (start, cw) = (sc.start, sc.cw);
        let rh = 34.0;
        let name_w = 260.0;
        let head = 44.0;
        // wraps in a small window: the zoom buttons ran over "without
        // dates", and at the smallest size everything piled up
        ui.horizontal_wrapped(|ui| {
            if timebar::zoom_buttons(ui, &mut self.gantt.zoom) {
                self.gantt.jump = true;
            }
            let mut right_w = ui.spacing().button_padding.x * 2.0
                + ui.painter()
                    .layout_no_wrap(
                        tr("Export CSV").to_string(),
                        egui::TextStyle::Button.resolve(ui.style()),
                        t.text,
                    )
                    .size()
                    .x;
            if undated > 0 {
                right_w += ui.spacing().item_spacing.x
                    + ui.painter()
                        .layout_no_wrap(
                            trf!("{} without dates", undated),
                            egui::TextStyle::Small.resolve(ui.style()),
                            t.text3,
                        )
                        .size()
                        .x;
            }
            crate::widgets::wrap_unless_room(ui, right_w + 12.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .button(tr("Export CSV"))
                    .on_hover_text(tr("Save the tasks in this view as a CSV file"))
                    .clicked()
                {
                    self.toast(self.export_csv());
                }
                if undated > 0 {
                    ui.label(
                        RichText::new(trf!("{} without dates", undated))
                            .small()
                            .color(t.text3),
                    );
                }
            });
        });
        ui.add_space(4.0);
        // fill the view so the horizontal scrollbar sits at the bottom, not under the last row
        let rows_h = (head + rh * (rows.len() + 1) as f32).max(ui.available_height() - 24.0);
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    // names
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.set_width(name_w);
                        let (hr, _) = ui.allocate_exact_size(vec2(name_w, head), Sense::hover());
                        ui.painter().text(
                            hr.left_center() + vec2(8.0, 0.0),
                            Align2::LEFT_CENTER,
                            tr("Name"),
                            FontId::proportional(12.0),
                            t.text3,
                        );
                        ui.painter()
                            .hline(hr.x_range(), hr.bottom(), Stroke::new(1.0_f32, t.border));
                        for &(tid, ref depth, ref nsub) in &rows {
                            let (r, resp) =
                                ui.allocate_exact_size(vec2(name_w, rh), Sense::click());
                            let Some(task) = self.task(tid).cloned() else {
                                continue;
                            };
                            let task = &task;
                            name_it(&resp, &format!("Task {}", task.name));
                            if !ui.is_rect_visible(r) {
                                continue;
                            }
                            if resp.hovered() {
                                ui.painter().rect_filled(r, 0.0, t.hover);
                            }
                            let x0 = r.left() + 16.0 + *depth as f32 * 20.0;
                            // the arrow that shows or hides the subtasks
                            let ar = Rect::from_center_size(
                                pos2(x0 - 4.0, r.center().y),
                                vec2(16.0, 16.0),
                            );
                            let mut on_arrow = false;
                            if *nsub > 0 {
                                let a = ui.interact(
                                    ar,
                                    ui.id().with(("gexp", task.id)),
                                    Sense::click(),
                                );
                                name_it(&a, &format!("Subtasks of {}", task.name));
                                let open = self.expanded_tasks.contains(&task.id);
                                paint_triangle(
                                    ui.painter(),
                                    ar.center(),
                                    open,
                                    if a.hovered() { t.text } else { t.text3 },
                                );
                                if a.clicked() {
                                    if open {
                                        self.expanded_tasks.remove(&task.id);
                                    } else {
                                        self.expanded_tasks.insert(task.id);
                                    }
                                }
                                on_arrow = a.clicked() || a.hovered();
                            }
                            let st = self.data.status_of(task);
                            paint_status_circle(
                                ui.painter(),
                                pos2(x0 + 12.0, r.center().y),
                                6.5,
                                &st,
                            );
                            // the name shortened to leave room for the subtask count
                            // a subtasks icon and the count
                            let badge = nsub.to_string();
                            let badge_w = if *nsub > 0 {
                                ui.painter()
                                    .layout_no_wrap(
                                        badge.clone(),
                                        FontId::proportional(11.5),
                                        t.text3,
                                    )
                                    .size()
                                    .x
                                    + 6.0
                                    + 16.0
                            } else {
                                0.0
                            };
                            let nr = paint_fit(
                                ui,
                                pos2(x0 + 26.0, r.center().y),
                                Align2::LEFT_CENTER,
                                &task.name,
                                FontId::proportional(13.0),
                                t.text,
                                r.right() - 6.0 - badge_w - (x0 + 26.0),
                            );
                            if *nsub > 0 {
                                icons::line_icon_scaled(
                                    ui.painter(),
                                    Icon::Subtasks,
                                    pos2(nr.right() + 12.0, r.center().y),
                                    t.text3,
                                    0.75,
                                );
                                ui.painter().text(
                                    pos2(nr.right() + 21.0, r.center().y),
                                    Align2::LEFT_CENTER,
                                    badge,
                                    FontId::proportional(11.5),
                                    t.text3,
                                );
                            }
                            ui.painter()
                                .hline(r.x_range(), r.bottom(), Stroke::new(0.5_f32, t.border));
                            let tid = task.id;
                            resp.context_menu(|ui| self.task_menu(ui, tid));
                            if resp.clicked() && !on_arrow {
                                self.actions.push(Action::Open(task.id));
                            }
                        }
                        let (r, resp) = ui.allocate_exact_size(vec2(name_w, rh), Sense::click());
                        if resp.hovered() {
                            ui.painter().rect_filled(r, 0.0, t.hover);
                        }
                        ui.painter().text(
                            r.left_center() + vec2(10.0, 0.0),
                            Align2::LEFT_CENTER,
                            tr("+ Add task"),
                            FontId::proportional(13.0),
                            t.text3,
                        );
                        name_it(&resp, "Add task row");
                        if resp.clicked() {
                            self.open_quick_add(None);
                        }
                        if rows.is_empty() {
                            ui.add_space(12.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(tr(
                                        "No tasks here yet. Add one, then click or drag across the days in its row to give it dates.",
                                    ))
                                    .small()
                                    .color(t.text3),
                                )
                                .wrap(),
                            );
                        }
                    });
                    // the divider only runs as far as the rows (it used to run to the bottom)
                    let vr = ui.available_rect_before_wrap();
                    ui.painter().vline(
                        vr.left(),
                        vr.top()..=vr.top() + rows_h,
                        Stroke::new(1.0_f32, t.border),
                    );
                    let jump = std::mem::take(&mut self.gantt.jump);
                    let mut sa = egui::ScrollArea::horizontal()
                        .id_salt(("gantt_h", self.gantt.zoom))
                        .auto_shrink([false, true]);
                    if jump {
                        sa = sa.horizontal_scroll_offset(sc.today_offset(td, vr.width()));
                    }
                    sa.show(ui, |ui| {
                        let total_h = rows_h;
                        let (area, _) =
                            ui.allocate_exact_size(vec2(sc.width(), total_h), Sense::hover());
                        let p = ui.painter().clone();
                        timebar::paint_axis(&p, &t, area, head, &sc, td);
                        for (k, &(tid, _, _)) in rows.iter().enumerate() {
                            let y = area.top() + head + rh * k as f32;
                            let row_r = Rect::from_min_size(pos2(area.left(), y), vec2(area.width(), rh));
                            if !ui.is_rect_visible(row_r) {
                                continue;
                            }
                            let Some(task) = self.task(tid).cloned() else {
                                continue;
                            };
                            let task = &task;
                            p.hline(area.x_range(), y + rh, Stroke::new(0.5_f32, t.border));
                            let day_at = |x: f32| sc.day_at(area.left(), x);
                            let Some((s, e)) = timebar::bar_range(task.start, task.due) else {
                                // no dates yet: click a day, or drag across days, to schedule it
                                let row = Rect::from_min_size(
                                    pos2(area.left(), y),
                                    vec2(area.width(), rh),
                                );
                                let resp = ui.interact(
                                    row,
                                    ui.id().with(("gsched", task.id)),
                                    Sense::click_and_drag(),
                                );
                                name_it(&resp, &format!("Schedule {}", task.name));
                                let from_id = resp.id.with("from");
                                if resp.drag_started() {
                                    if let Some(pp) = resp.interact_pointer_pos() {
                                        ui.data_mut(|d| d.insert_temp(from_id, day_at(pp.x)));
                                    }
                                }
                                let from: Option<NaiveDate> = ui.data(|d| d.get_temp(from_id));
                                let at = resp
                                    .interact_pointer_pos()
                                    .or(resp.hover_pos())
                                    .map(|pp| day_at(pp.x));
                                if let Some(at) = at {
                                    let (a0, a1) =
                                        match (resp.dragged() || resp.drag_stopped(), from) {
                                            (true, Some(f)) => (f.min(at), f.max(at)),
                                            _ => (at, at),
                                        };
                                    let gx0 =
                                        area.left() + cw * (a0 - start).num_days() as f32 + 1.0;
                                    let gx1 = area.left()
                                        + cw * ((a1 - start).num_days() + 1) as f32
                                        - 1.0;
                                    let ghost = Rect::from_min_max(
                                        pos2(gx0, y + 7.0),
                                        pos2(gx1.max(gx0 + 8.0), y + rh - 7.0),
                                    );
                                    p.rect_stroke(
                                        ghost,
                                        5.0,
                                        Stroke::new(1.0_f32, t.text3),
                                        egui::StrokeKind::Inside,
                                    );
                                    if resp.clicked() || resp.drag_stopped() {
                                        let mut e2 = task.clone();
                                        e2.start = if a0 < a1 { Some(a0) } else { None };
                                        e2.due = Some(a1);
                                        self.actions.push(Action::Replace(e2));
                                    }
                                }
                                if resp.drag_stopped() {
                                    ui.data_mut(|d| d.remove::<NaiveDate>(from_id));
                                }
                                continue;
                            };
                            self.date_bar(ui, &p, &sc, area.left(), y, rh, tid, (s, e), "gantt");
                        }
                    });
                });
            });
    }

    // ---------------------------------------------------------------- table view

    /// The Table view's header: a click on a column sorts by it (again: the
    /// other way round), and the "+" at the end shows or hides columns.
    fn table_header(
        &mut self,
        ui: &mut Ui,
        cols: &[TableCol],
        widths: &[f32],
        fields: &[CustomField],
        sort: Option<(TableCol, bool)>,
        total: f32,
    ) {
        let t = self.t();
        let sort_id = egui::Id::new("table_sort");
        let field_name = |id: u64| {
            fields
                .iter()
                .find(|f| f.id == id)
                .map(|f| f.name.clone())
                .unwrap_or_default()
        };
        let (hr, _) = ui.allocate_exact_size(vec2(total, 30.0), Sense::hover());
        let mut x = hr.left();
        let mut new_sort = sort;
        for (i, c) in cols.iter().enumerate() {
            let cell = Rect::from_min_size(pos2(x, hr.top()), vec2(widths[i], hr.height()));
            let label = match c {
                TableCol::Field(id) => field_name(*id),
                _ => c.label().to_string(),
            };
            let hresp = ui.interact(cell, ui.id().with(("thead", i)), Sense::click());
            name_it(&hresp, &format!("Sort by {}", label));
            if hresp.hovered() {
                ui.painter().rect_filled(cell, 0.0, t.hover);
            }
            let shown = if matches!(c, TableCol::Field(_)) {
                label
            } else {
                tr(&label).to_string()
            };
            let g = ui
                .painter()
                .layout_no_wrap(shown, FontId::proportional(12.0), t.text3);
            let gw = g.size().x;
            ui.painter().with_clip_rect(cell).galley(
                pos2(x + 8.0, hr.center().y - g.size().y / 2.0),
                g,
                t.text3,
            );
            if let Some((sc, desc)) = sort {
                if sc == *c {
                    ui.painter().text(
                        pos2(x + 12.0 + gw, hr.center().y),
                        Align2::LEFT_CENTER,
                        if desc { "\u{2193}" } else { "\u{2191}" },
                        FontId::proportional(12.0),
                        t.text,
                    );
                }
            }
            if hresp.clicked() {
                new_sort = match sort {
                    Some((sc, false)) if sc == *c => Some((*c, true)),
                    Some((sc, true)) if sc == *c => None,
                    _ => Some((*c, false)),
                };
            }
            ui.painter()
                .vline(x, hr.y_range(), Stroke::new(0.5_f32, t.border));
            x += widths[i];
        }
        // "+" at the end: choose the columns
        let plus = Rect::from_min_size(pos2(x, hr.top()), vec2(36.0, hr.height()));
        let pr = ui.interact(plus, ui.id().with("thead_plus"), Sense::click());
        name_it(&pr, "Table columns");
        ui.painter()
            .vline(x, hr.y_range(), Stroke::new(0.5_f32, t.border));
        icons::paint_plus(
            ui.painter(),
            plus.center(),
            15.0,
            if pr.hovered() { t.text } else { t.text3 },
        );
        let mut choices: Vec<(String, String, String)> = TableCol::FIXED
            .iter()
            .map(|c| (c.key(), c.label().to_string(), tr(c.label()).to_string()))
            .collect();
        choices.extend(
            fields
                .iter()
                .map(|f| (TableCol::Field(f.id).key(), f.name.clone(), f.name.clone())),
        );
        popup(ui, &pr, ui.id().with("thead_plus_pop"), 220.0, |ui| {
            ui.label(RichText::new(tr("Columns")).small().color(t.text3));
            for (key, label, shown) in &choices {
                let mut on = !self.prefs.hidden_cols.contains(key);
                let r = check(ui, &mut on, shown.as_str());
                name_it(&r, &format!("Column {}", label));
                if r.changed() {
                    if on {
                        self.prefs.hidden_cols.remove(key);
                    } else {
                        self.prefs.hidden_cols.insert(key.clone());
                    }
                }
            }
            if fields.is_empty() {
                ui.label(
                    RichText::new(tr("Custom Fields you add show here too."))
                        .small()
                        .color(t.text3),
                );
            }
        });
        if new_sort != sort {
            ui.data_mut(|d| d.insert_temp(sort_id, new_sort));
        }
        ui.painter().rect_filled(
            Rect::from_min_size(hr.left_bottom() - vec2(0.0, 1.0), vec2(total, 1.0)),
            0.0,
            t.border,
        );
    }

    fn table_view(&mut self, ui: &mut Ui) {
        let t = self.t();
        let now = now_ts();
        // the columns: the fixed ones and one per custom field; all but # and
        // Name can be hidden with the "+" at the end of the header
        let fields: Vec<CustomField> = if self.data.extra.apps.custom_fields {
            self.data.extra.fields.clone()
        } else {
            vec![]
        };
        let mut cols: Vec<TableCol> = vec![TableCol::Num, TableCol::Name];
        // columns of ClickApps that are off take no room
        let apps = self.data.extra.apps.clone();
        let app_off = |c: TableCol| match c {
            TableCol::Priority => !apps.priorities,
            TableCol::Tags => !apps.tags,
            TableCol::Tracked => !apps.time_tracking,
            _ => false,
        };
        for c in TableCol::FIXED {
            if !self.prefs.hidden_cols.contains(&c.key()) && !app_off(c) {
                cols.push(c);
            }
        }
        for f in &fields {
            let c = TableCol::Field(f.id);
            if !self.prefs.hidden_cols.contains(&c.key()) {
                cols.push(c);
            }
        }
        let field_num = |id: u64| fields.iter().any(|f| f.id == id && f.kind == "number");
        // a click on a header sorts by it; another click turns the order round
        let sort_id = egui::Id::new("table_sort");
        let sort: Option<(TableCol, bool)> = ui.data(|d| d.get_temp(sort_id)).flatten();
        // the rows by id: a row is copied only when it is drawn
        let ids: Vec<u64> = {
            let mut tasks = self.filtered();
            match sort {
                Some((col, desc)) => {
                    // sorted again only when the tasks or the order change
                    // (by time tracked: every second, as the clock runs)
                    let input: Vec<u64> = tasks.iter().map(|t| t.id).collect();
                    let key = (
                        self.data_gen.get(),
                        col,
                        desc,
                        if col == TableCol::Tracked { now } else { 0 },
                    );
                    let keep = self.kept.pass().is_some() && !self.dirty;
                    let kept = self
                        .kept
                        .table
                        .borrow()
                        .as_ref()
                        .filter(|(k, inp, _)| keep && *k == key && *inp == input)
                        .map(|(_, _, out)| out.clone());
                    match kept {
                        Some(out) => out,
                        None => {
                            let order: Vec<String> = self
                                .location_statuses()
                                .into_iter()
                                .map(|s| s.name)
                                .collect();
                            sort_table(&mut tasks, &self.data, col, desc, now, &field_num, &order);
                            let out: Vec<u64> = tasks.iter().map(|t| t.id).collect();
                            if keep {
                                *self.kept.table.borrow_mut() = Some((key, input, out.clone()));
                            }
                            out
                        }
                    }
                }
                None => tasks.iter().map(|t| t.id).collect(),
            }
        };
        let mut widths: Vec<f32> = cols.iter().map(|c| c.width()).collect();
        // Name takes the room the other columns leave (at least 200), so the
        // last column and the "+" fit instead of running off the right edge
        if let Some(ni) = cols.iter().position(|c| *c == TableCol::Name) {
            let others: f32 = widths.iter().sum::<f32>() - widths[ni];
            widths[ni] = (ui.available_width() - others - 36.0 - 12.0).max(200.0);
        }
        let edit_id = egui::Id::new("table_rename");
        let mut renaming: Option<(u64, String)> = ui.data(|d| d.get_temp(edit_id));
        egui::ScrollArea::both()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let total: f32 = widths.iter().sum::<f32>() + 36.0;
                self.table_header(ui, &cols, &widths, &fields, sort, total);
                // rows out of sight are widgets only for the accessibility
                // tree or an open menu; otherwise they only hold their place
                let named = accesskit_on(ui.ctx()) || any_menu_was_open(ui.ctx());
                for (n, &tid) in ids.iter().enumerate() {
                    // a row scrolled out of sight keeps its place, not drawn
                    let busy = renaming.as_ref().is_some_and(|(rid, _)| *rid == tid);
                    let next = Rect::from_min_size(ui.cursor().min, vec2(total, 34.0));
                    if !named && !busy && !ui.is_rect_visible(next) {
                        ui.allocate_space(vec2(total, 34.0));
                        continue;
                    }
                    let (rr, resp) = ui.allocate_exact_size(vec2(total, 34.0), Sense::click());
                    if let Some(task) = self.task(tid) {
                        name_it(&resp, &format!("Task {}", task.name));
                    }
                    if !ui.is_rect_visible(rr) && !busy {
                        continue;
                    }
                    let Some(task) = self.task(tid).cloned() else {
                        continue;
                    };
                    let task = &task;
                    let id = ui.id().with(("trow", task.id));
                    if self.selected.contains(&task.id) {
                        ui.painter().rect_filled(rr, 0.0, t.selected_bg);
                    }
                    if resp.hovered() {
                        ui.painter().rect_filled(rr, 0.0, t.hover);
                    }
                    ui.painter()
                        .hline(rr.x_range(), rr.bottom(), Stroke::new(0.5_f32, t.border));
                    let mut cells = vec![];
                    let mut x = rr.left();
                    for w in &widths {
                        cells.push(Rect::from_min_size(
                            pos2(x, rr.top()),
                            vec2(*w, rr.height()),
                        ));
                        ui.painter()
                            .vline(x, rr.y_range(), Stroke::new(0.5_f32, t.border));
                        x += w;
                    }
                    let st = self.data.status_of(task);
                    let closed = matches!(st.kind, StatusKind::Closed | StatusKind::Done);
                    let mut edited = task.clone();
                    let mut changed = false;
                    let mut on_cell = false;
                    for (ci, c) in cols.iter().enumerate() {
                        let cell = cells[ci];
                        match c {
                            TableCol::Num => {
                                // row number, or the selection box on hover
                                let on = self.selected.contains(&task.id);
                                if resp.hovered()
                                    || on
                                    || !self.selected.is_empty()
                                    || ui.rect_contains_pointer(cell)
                                {
                                    // row_checkbox centres the box 2px right of the rect's left edge
                                    let bx = Rect::from_min_size(
                                        pos2(cell.center().x - 2.0, cell.top()),
                                        vec2(1.0, cell.height()),
                                    );
                                    self.row_checkbox(ui, bx, task.id, true);
                                } else {
                                    ui.painter().text(
                                        cell.center(),
                                        Align2::CENTER_CENTER,
                                        (n + 1).to_string(),
                                        FontId::proportional(12.0),
                                        t.text3,
                                    );
                                }
                            }
                            TableCol::Name => {
                                let editing =
                                    renaming.as_ref().is_some_and(|(rid, _)| *rid == task.id);
                                if editing {
                                    let mut text = renaming
                                        .as_ref()
                                        .map(|(_, s)| s.clone())
                                        .unwrap_or_default();
                                    let r = put_over(
                                        ui,
                                        cell.shrink2(vec2(4.0, 5.0)),
                                        // the cell is shorter than a 28 pt field
                                        egui::TextEdit::singleline(&mut text)
                                            .margin(egui::Margin::symmetric(6, 3))
                                            .vertical_align(egui::Align::Center)
                                            .hint_text(tr("Task name")),
                                    );
                                    name_field(&r, &format!("Name of {}", task.name));
                                    focus_once(ui, &r);
                                    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                        renaming = None;
                                    } else if r.lost_focus() {
                                        if !text.trim().is_empty() && text.trim() != task.name {
                                            edited.name = text.trim().to_string();
                                            changed = true;
                                        }
                                        renaming = None;
                                    } else {
                                        renaming = Some((task.id, text));
                                    }
                                    on_cell = true;
                                } else {
                                    // shortened to leave room for the pencil
                                    paint_fit(
                                        ui,
                                        cell.left_center() + vec2(8.0, 0.0),
                                        Align2::LEFT_CENTER,
                                        &task.name,
                                        FontId::proportional(13.0),
                                        t.text,
                                        cell.width() - 8.0 - 32.0,
                                    );
                                    // a pencil on hover renames in place
                                    let pen = Rect::from_center_size(
                                        cell.right_center() - vec2(16.0, 0.0),
                                        vec2(22.0, 22.0),
                                    );
                                    let pr = ui.interact(pen, id.with("ren"), Sense::click());
                                    name_it(&pr, &format!("Rename {}", task.name));
                                    if resp.hovered() || pr.hovered() {
                                        ui.painter().rect_filled(
                                            pen,
                                            5.0,
                                            if pr.hovered() { t.border } else { t.card },
                                        );
                                        icons::line_icon_scaled(
                                            ui.painter(),
                                            Icon::Pen,
                                            pen.center(),
                                            t.text2,
                                            0.8,
                                        );
                                    }
                                    if pr.clicked() {
                                        renaming = Some((task.id, task.name.clone()));
                                    }
                                    on_cell |= pr.hovered() || pr.clicked();
                                }
                            }
                            TableCol::Status => {
                                let sr = ui.interact(cell, id.with("s"), Sense::click());
                                name_it(&sr, &format!("Status of {}", task.name));
                                hover_bg(ui, &sr, cell.shrink(2.0), 4.0);
                                let mut child = ui.new_child(
                                    egui::UiBuilder::new()
                                        .max_rect(cell.shrink2(vec2(8.0, 6.0)))
                                        .layout(Layout::left_to_right(Align::Center)),
                                );
                                status_pill(&mut child, &st, Sense::hover());
                                let statuses = self.data.statuses_for_list(task.list_id);
                                if let Some(true) = popup(ui, &sr, id.with("sp"), 200.0, |ui| {
                                    status_menu(ui, &t, &statuses, &mut edited.status)
                                }) {
                                    changed = true;
                                }
                            }
                            TableCol::Assignee => {
                                let ar = ui.interact(cell, id.with("a"), Sense::click());
                                name_it(&ar, &format!("Assignee of {}", task.name));
                                hover_bg(ui, &ar, cell.shrink(2.0), 4.0);
                                paint_avatars(
                                    ui.painter(),
                                    cell.left_center() + vec2(8.0, 0.0),
                                    10.0,
                                    &task.assignees,
                                    &self.data,
                                    t.bg,
                                );
                                let data = &self.data;
                                if let Some(true) = popup(ui, &ar, id.with("ap"), 220.0, |ui| {
                                    assignee_menu(ui, &t, data, &mut edited.assignees)
                                }) {
                                    changed = true;
                                }
                            }
                            TableCol::Due => {
                                let dr = ui.interact(cell, id.with("d"), Sense::click());
                                name_it(&dr, &format!("Due date of {}", task.name));
                                hover_bg(ui, &dr, cell.shrink(2.0), 4.0);
                                if let Some(d) = fmt_due(task) {
                                    ui.painter().text(
                                        cell.left_center() + vec2(8.0, 0.0),
                                        Align2::LEFT_CENTER,
                                        d,
                                        FontId::proportional(13.0),
                                        due_color(task, closed, &t),
                                    );
                                }
                                if let Some(true) =
                                    popup(ui, &dr, id.with("dp"), DATE_MENU_W, |ui| {
                                        date_time_menu(
                                            ui,
                                            &t,
                                            id.with("dc"),
                                            &mut edited.due,
                                            &mut edited.due_time,
                                        )
                                    })
                                {
                                    changed = true;
                                }
                            }
                            TableCol::Priority => {
                                let pr = ui.interact(cell, id.with("p"), Sense::click());
                                name_it(&pr, &format!("Priority of {}", task.name));
                                hover_bg(ui, &pr, cell.shrink(2.0), 4.0);
                                if task.priority > 0 {
                                    paint_flag(
                                        ui.painter(),
                                        cell.left_center() + vec2(10.0, 0.0),
                                        priority_color(task.priority, &t),
                                        12.0,
                                    );
                                    ui.painter().text(
                                        cell.left_center() + vec2(24.0, 0.0),
                                        Align2::LEFT_CENTER,
                                        tr(priority_def(task.priority).label),
                                        FontId::proportional(13.0),
                                        t.text,
                                    );
                                }
                                if let Some(true) = popup(ui, &pr, id.with("pp"), 180.0, |ui| {
                                    priority_menu(ui, &t, &mut edited.priority)
                                }) {
                                    changed = true;
                                }
                            }
                            TableCol::Tags => {
                                let mut child = ui.new_child(
                                    egui::UiBuilder::new()
                                        .max_rect(cell.shrink2(vec2(8.0, 6.0)))
                                        .layout(Layout::left_to_right(Align::Center)),
                                );
                                child.set_clip_rect(cell);
                                // the tags that fit whole, then "+N" (hover lists all)
                                let font = FontId::proportional(11.0);
                                let gap = child.spacing().item_spacing.x;
                                let measure = child.painter().clone();
                                let width_of = |s: &str| {
                                    measure
                                        .layout_no_wrap(s.to_string(), font.clone(), t.text)
                                        .size()
                                        .x
                                        + 12.0
                                };
                                let plus_w = width_of(&format!("+{}", task.tags.len()));
                                let mut shown = 0;
                                for (k, tag) in task.tags.iter().enumerate() {
                                    let short = fit_text(&measure, tag, &font, 90.0);
                                    let rest = task.tags.len() - k - 1;
                                    let need = width_of(&short)
                                        + if rest > 0 { gap + plus_w } else { 0.0 };
                                    if need > child.available_width() {
                                        break;
                                    }
                                    chip(&mut child, &short, tag_color(tag))
                                        .on_hover_text(tag.as_str());
                                    shown += 1;
                                }
                                if shown < task.tags.len() {
                                    chip(
                                        &mut child,
                                        &format!("+{}", task.tags.len() - shown),
                                        t.text3,
                                    )
                                    .on_hover_text(task.tags.join(", "));
                                }
                            }
                            TableCol::Tracked => {
                                let secs = task.tracked_secs(now);
                                if secs > 0 {
                                    ui.painter().text(
                                        cell.left_center() + vec2(8.0, 0.0),
                                        Align2::LEFT_CENTER,
                                        fmt_duration(secs),
                                        FontId::proportional(13.0),
                                        t.text2,
                                    );
                                }
                            }
                            TableCol::Created => {
                                let created = local_date(task.created);
                                ui.painter().text(
                                    cell.left_center() + vec2(8.0, 0.0),
                                    Align2::LEFT_CENTER,
                                    fmt_date(created),
                                    FontId::proportional(13.0),
                                    t.text2,
                                );
                            }
                            TableCol::Field(fid) => {
                                let v = task.custom.get(fid).cloned().unwrap_or_default();
                                let shown = match fields
                                    .iter()
                                    .find(|f| f.id == *fid)
                                    .map(|f| f.kind.as_str())
                                {
                                    Some("checkbox") => {
                                        if v == "true" {
                                            "\u{2611}".to_string()
                                        } else {
                                            String::new()
                                        }
                                    }
                                    Some("date") => NaiveDate::parse_from_str(&v, "%Y-%m-%d")
                                        .map(fmt_date)
                                        .unwrap_or(v),
                                    _ => v,
                                };
                                ui.painter().with_clip_rect(cell.shrink(2.0)).text(
                                    cell.left_center() + vec2(8.0, 0.0),
                                    Align2::LEFT_CENTER,
                                    shown,
                                    FontId::proportional(13.0),
                                    t.text2,
                                );
                            }
                        }
                    }
                    let tid = task.id;
                    resp.context_menu(|ui| self.task_menu(ui, tid));
                    let in_box = resp
                        .interact_pointer_pos()
                        .map_or(false, |p| p.x < rr.left() + 44.0);
                    if changed {
                        self.actions.push(Action::Replace(edited));
                    } else if resp.clicked() && !in_box && !on_cell {
                        if ui.input(|i| i.modifiers.command || i.modifiers.shift) {
                            if !self.selected.remove(&tid) {
                                self.selected.insert(tid);
                            }
                        } else {
                            self.actions.push(Action::Open(task.id));
                        }
                    }
                }
                let (r, resp) = ui.allocate_exact_size(vec2(total, 32.0), Sense::click());
                name_it(&resp, "Add task row");
                if resp.hovered() {
                    ui.painter().rect_filled(r, 0.0, t.hover);
                }
                ui.painter().text(
                    r.left_center() + vec2(8.0, 0.0),
                    Align2::LEFT_CENTER,
                    tr("+ Add task"),
                    FontId::proportional(13.0),
                    t.text3,
                );
                if resp.clicked() {
                    self.open_quick_add(None);
                }
            });
        ui.data_mut(|d| match renaming {
            Some(r) => d.insert_temp(edit_id, r),
            None => d.remove::<(u64, String)>(edit_id),
        });
    }

    // ---------------------------------------------------------------- home & inbox

    fn home(&mut self, ui: &mut Ui) {
        let t = self.t();
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(32, 24))
                    .show(ui, |ui| {
                        let hour = chrono::Local::now()
                            .format("%H")
                            .to_string()
                            .parse::<u32>()
                            .unwrap_or(9);
                        let greet = if hour < 12 {
                            "Good morning"
                        } else if hour < 18 {
                            "Good afternoon"
                        } else {
                            "Good evening"
                        };
                        let me = self
                            .data
                            .member(self.data.me)
                            .map(|m| m.shown().to_string())
                            .unwrap_or_default();
                        ui.label(
                            RichText::new(trf!("{}, {}", tr(greet), me))
                                .size(24.0)
                                .strong(),
                        );
                        ui.label(
                            RichText::new(chrono::Local::now().text("%A, %B %-d")).color(t.text2),
                        );
                        ui.add_space(18.0);
                        let td = today();
                        // ids only: each section draws its first few rows, so only
                        // those are copied (and each list is looked up once)
                        let info = list_infos(&self.data);
                        let me_id = self.data.me;
                        let (mut mine, mut done_mine): (Vec<&Task>, Vec<&Task>) = (vec![], vec![]);
                        for x in &self.data.tasks {
                            if x.assignees.contains(&me_id) && visible_in(&info, x, me_id) {
                                if closed_in(&info, x) {
                                    done_mine.push(x);
                                } else {
                                    mine.push(x);
                                }
                            }
                        }
                        // Section order follows the original's My Work tabs: Today, Overdue, Next, Unscheduled, Done.
                        // due today with a time that has passed counts as overdue
                        let now = now_local();
                        let mut sections: [(&'static str, Vec<&Task>); 5] = [
                            (
                                "Today",
                                mine.iter()
                                    .copied()
                                    .filter(|x| x.due == Some(td) && !x.is_overdue_at(now))
                                    .collect(),
                            ),
                            (
                                "Overdue",
                                mine.iter().copied().filter(|x| x.is_overdue_at(now)).collect(),
                            ),
                            (
                                "Next",
                                mine.iter()
                                    .copied()
                                    .filter(|x| x.due.map(|d| d > td).unwrap_or(false))
                                    .collect(),
                            ),
                            (
                                "Unscheduled",
                                mine.iter().copied().filter(|x| x.due.is_none()).collect(),
                            ),
                            ("Done", done_mine),
                        ];
                        // today's in the order of their times, overdue and next
                        // by date (the oldest first)
                        sections[0].1.sort_by_key(|x| x.due_moment());
                        sections[1].1.sort_by_key(|x| x.due_moment());
                        sections[2].1.sort_by_key(|x| x.due_moment());
                        let sections: Vec<(&'static str, Vec<u64>)> = sections
                            .into_iter()
                            .map(|(n, v)| (n, v.into_iter().map(|x| x.id).collect()))
                            .collect();
                        let avail = ui.available_width();
                        // side by side when both fit, else one above the other
                        let side = avail >= 2.0 * 320.0 + 20.0;
                        let card_w = if side { (avail - 20.0) / 2.0 } else { avail };
                        let layout = if side {
                            Layout::left_to_right(Align::Min)
                        } else {
                            Layout::top_down(Align::Min)
                        };
                        ui.with_layout(layout, |ui| {
                            // My Work card
                            card_frame(&t).show(ui, |ui| {
                                    ui.vertical(|ui| {
                                        ui.set_width(card_w - 34.0);
                                        ui.label(RichText::new(tr("My Work")).size(16.0).strong());
                                        ui.add_space(6.0);
                                        // nothing of mine at all: say so, not five rows of 0
                                        let (rs, ms) = self.home_due_extras();
                                        let nothing = sections.iter().all(|s| s.1.is_empty())
                                            && rs.is_empty()
                                            && ms.is_empty();
                                        if nothing {
                                            self.home_nothing_yet(ui);
                                        }
                                        for (name, list) in sections.iter().filter(|_| !nothing) {
                                            let collapsed = self.home_collapsed.contains(name);
                                            let (r, resp) = ui.allocate_exact_size(
                                                vec2(card_w - 34.0, 28.0),
                                                Sense::click(),
                                            );
                                            name_it(&resp, &format!("Toggle section {}", name));
                                            hover_bg(ui, &resp, r, 5.0);
                                            paint_triangle(
                                                ui.painter(),
                                                r.left_center() + vec2(6.0, 0.0),
                                                !collapsed,
                                                t.text2,
                                            );
                                            let col = if *name == "Overdue" && !list.is_empty() {
                                                t.danger
                                            } else {
                                                t.text
                                            };
                                            ui.painter().text(
                                                r.left_center() + vec2(18.0, 0.0),
                                                Align2::LEFT_CENTER,
                                                tr(name),
                                                FontId::proportional(13.5),
                                                col,
                                            );
                                            ui.painter().text(
                                                r.left_center() + vec2(110.0, 0.0),
                                                Align2::LEFT_CENTER,
                                                list.len().to_string(),
                                                FontId::proportional(12.0),
                                                t.text3,
                                            );
                                            if resp.clicked() {
                                                if collapsed {
                                                    self.home_collapsed.remove(name);
                                                } else {
                                                    self.home_collapsed.insert(name);
                                                }
                                            }
                                            if !collapsed {
                                                // a long section shows the first few and
                                                // a row to show the rest
                                                let all = self.home_all.contains(name);
                                                let cap = if all { list.len() } else { HOME_ROWS };
                                                for &tid in list.iter().take(cap) {
                                                    let Some(task) = self.task(tid).cloned() else {
                                                        continue;
                                                    };
                                                    let task = &task;
                                                    let (r, resp) = ui.allocate_exact_size(
                                                        vec2(card_w - 34.0, 30.0),
                                                        Sense::click(),
                                                    );
                                                    name_it(&resp, &format!("Task {}", task.name));
                                                    if resp.hovered() {
                                                        ui.painter().rect_filled(r, 6.0, t.hover);
                                                    }
                                                    let st = self.data.status_of(task);
                                                    paint_status_circle(
                                                        ui.painter(),
                                                        r.left_center() + vec2(24.0, 0.0),
                                                        6.5,
                                                        &st,
                                                    );
                                                    // right to left: the date, the list
                                                    // name, then the task name in what is left
                                                    let mut list_right = r.right() - 70.0;
                                                    if let Some(d) = fmt_due(task) {
                                                        let dr = ui.painter().text(
                                                            r.right_center() - vec2(6.0, 0.0),
                                                            Align2::RIGHT_CENTER,
                                                            d,
                                                            FontId::proportional(12.0),
                                                            due_color(task, false, &t),
                                                        );
                                                        list_right = list_right.min(dr.left() - 10.0);
                                                    }
                                                    let lr = paint_fit(
                                                        ui,
                                                        pos2(list_right, r.center().y),
                                                        Align2::RIGHT_CENTER,
                                                        &self.data.list_name(task.list_id),
                                                        FontId::proportional(11.5),
                                                        t.text3,
                                                        ((r.width() - 40.0) * 0.3).min(120.0),
                                                    );
                                                    paint_fit(
                                                        ui,
                                                        r.left_center() + vec2(40.0, 0.0),
                                                        Align2::LEFT_CENTER,
                                                        &task.name,
                                                        FontId::proportional(13.0),
                                                        t.text,
                                                        lr.left() - 10.0 - (r.left() + 40.0),
                                                    );
                                                    // the status circle ticks the task done (or opens it again)
                                                    let cr = Rect::from_center_size(
                                                        r.left_center() + vec2(24.0, 0.0),
                                                        vec2(20.0, 20.0),
                                                    );
                                                    let tick = ui.interact(
                                                        cr,
                                                        ui.id().with(("home_tick", task.id)),
                                                        Sense::click(),
                                                    );
                                                    hover_ring(ui, &tick, cr.shrink(2.0), 8.0);
                                                    let closed = self.data.is_closed(task);
                                                    name_it(
                                                        &tick,
                                                        &format!(
                                                            "{} {}",
                                                            if closed {
                                                                "Reopen"
                                                            } else {
                                                                "Complete"
                                                            },
                                                            task.name
                                                        ),
                                                    );
                                                    if tick.clicked() {
                                                        self.toggle_done(task.id);
                                                    } else if resp.clicked() {
                                                        self.actions.push(Action::Open(task.id));
                                                    }
                                                }
                                                if list.len() > HOME_ROWS {
                                                    let label = if all {
                                                        tr("Show fewer").to_string()
                                                    } else {
                                                        trf!("Show all {}", list.len())
                                                    };
                                                    let b = ui.add(ghost(egui::Button::new(
                                                        RichText::new(label).size(12.5).color(t.text2),
                                                    )));
                                                    name_it(&b, &format!("Home show all {}", name));
                                                    if b.clicked() {
                                                        if all {
                                                            self.home_all.remove(name);
                                                        } else {
                                                            self.home_all.insert(name);
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                        // due reminders and today's and tomorrow's meetings
                                        self.home_extras_rows(ui, card_w - 34.0);
                                    })
                                });
                            ui.add_space(12.0);
                            // Recents / lists overview
                            card_frame(&t).show(ui, |ui| {
                                    ui.vertical(|ui| {
                                        ui.set_width(card_w - 34.0);
                                        ui.label(RichText::new(tr("Lists")).size(16.0).strong());
                                        ui.add_space(6.0);
                                        let spaces = self.data.spaces.clone();
                                        let mut shown = 0;
                                        for s in &spaces {
                                            if s.archived
                                                || s.private_owner
                                                    .is_some_and(|o| o != self.data.me)
                                            {
                                                continue;
                                            }
                                            let lists: Vec<ListItem> = s
                                                .lists
                                                .iter()
                                                .cloned()
                                                .chain(
                                                    s.folders
                                                        .iter()
                                                        .flat_map(|f| f.lists.iter().cloned()),
                                                )
                                                .filter(|l| !self.data.list_archived(l.id))
                                                .collect();
                                            for l in lists {
                                                shown += 1;
                                                let total = self
                                                    .data
                                                    .tasks
                                                    .iter()
                                                    .filter(|x| {
                                                        x.list_id == l.id
                                                            && x.parent.is_none()
                                                            && !x.archived
                                                    })
                                                    .count();
                                                let done = self
                                                    .data
                                                    .tasks
                                                    .iter()
                                                    .filter(|x| {
                                                        x.list_id == l.id
                                                            && x.parent.is_none()
                                                            && !x.archived
                                                            && self.data.is_closed(x)
                                                    })
                                                    .count();
                                                let (r, resp) = ui.allocate_exact_size(
                                                    vec2(card_w - 34.0, 34.0),
                                                    Sense::click(),
                                                );
                                                name_it(&resp, &format!("List {}", l.name));
                                                if resp.hovered() {
                                                    ui.painter().rect_filled(r, 6.0, t.hover);
                                                }
                                                ui.painter().rect_filled(
                                                    Rect::from_center_size(
                                                        r.left_center() + vec2(14.0, 0.0),
                                                        vec2(14.0, 14.0),
                                                    ),
                                                    4.0,
                                                    rgb(s.color),
                                                );
                                                // right to left: the count and progress bar
                                                // (or for an empty List just "No tasks yet"),
                                                // then the name in what is left
                                                let name_right = if total == 0 {
                                                    let note = ui.painter().text(
                                                        r.right_center() - vec2(6.0, 0.0),
                                                        Align2::RIGHT_CENTER,
                                                        tr("No tasks yet"),
                                                        FontId::proportional(11.5),
                                                        t.text3,
                                                    );
                                                    note.left() - 10.0
                                                } else {
                                                    let count = ui.painter().text(
                                                        r.right_center() - vec2(6.0, 0.0),
                                                        Align2::RIGHT_CENTER,
                                                        format!("{}/{}", done, total),
                                                        FontId::proportional(11.5),
                                                        t.text3,
                                                    );
                                                    let bar_w =
                                                        ((r.width() - 30.0) * 0.25).min(100.0);
                                                    let bar = Rect::from_min_size(
                                                        pos2(
                                                            count.left().min(r.right() - 50.0)
                                                                - 10.0
                                                                - bar_w,
                                                            r.center().y - 3.0,
                                                        ),
                                                        vec2(bar_w, 6.0),
                                                    );
                                                    ui.painter().rect_filled(bar, 3.0, t.hover);
                                                    let f = done as f32 / total as f32;
                                                    ui.painter().rect_filled(
                                                        Rect::from_min_size(
                                                            bar.min,
                                                            vec2(bar_w * f, 6.0),
                                                        ),
                                                        3.0,
                                                        rgb([0x00, 0x88, 0x44]),
                                                    );
                                                    bar.left() - 10.0
                                                };
                                                paint_fit(
                                                    ui,
                                                    r.left_center() + vec2(30.0, 0.0),
                                                    Align2::LEFT_CENTER,
                                                    &l.name,
                                                    FontId::proportional(13.0),
                                                    t.text,
                                                    name_right - (r.left() + 30.0),
                                                );
                                                if resp.clicked() {
                                                    self.actions
                                                        .push(Action::Go(Location::List(l.id)));
                                                }
                                            }
                                        }
                                        // nothing to list yet: say so and offer the next step
                                        if shown == 0 {
                                            // Lists that are all archived are not "no Lists"
                                            let archived = spaces
                                                .iter()
                                                .filter(|s| {
                                                    s.private_owner
                                                        .is_none_or(|o| o == self.data.me)
                                                })
                                                .flat_map(|s| {
                                                    s.lists.iter().chain(
                                                        s.folders.iter().flat_map(|f| f.lists.iter()),
                                                    )
                                                })
                                                .count();
                                            let text = match archived {
                                                0 => tr("No Lists yet. Lists keep a Space's tasks together.")
                                                    .to_string(),
                                                1 => tr("The only List is archived.").to_string(),
                                                n => trf!("All {} Lists are archived.", n),
                                            };
                                            ui.label(RichText::new(text).color(t.text2));
                                            ui.add_space(8.0);
                                            ui.horizontal(|ui| {
                                                if archived > 0 {
                                                    let b = ui.add(
                                                        egui::Button::new(tr("See archived Lists"))
                                                            .stroke(Stroke::new(1.0_f32, t.border))
                                                            .corner_radius(7),
                                                    );
                                                    name_it(&b, "Home archived lists");
                                                    if b.clicked() {
                                                        self.open_settings("Spaces");
                                                    }
                                                }
                                                let has_space = !self.open_spaces().is_empty();
                                                let label = if has_space {
                                                    "+ New List"
                                                } else {
                                                    "+ New Space"
                                                };
                                                let b = ui.add(
                                                    egui::Button::new(tr(label))
                                                        .stroke(Stroke::new(1.0_f32, t.border))
                                                        .corner_radius(7),
                                                );
                                                name_it(&b, "Home new list");
                                                if b.clicked() {
                                                    self.offer_new_list(None);
                                                }
                                            });
                                        }
                                    })
                                });
                        });
                    });
            });
    }

    /// The replies Replies lists under Unread, counted for the sidebar.
    /// Asked for on every frame, so kept until the workspace changes.
    pub(super) fn unread_replies(&self) -> usize {
        self.kept_unread_replies(|| {
            let seen = self.data.extra.replies_seen;
            let read: HashSet<&str> = self
                .data
                .extra
                .replies_read
                .iter()
                .map(String::as_str)
                .collect();
            let unread = |k: String| !read.contains(k.as_str());
            let me = self.data.me;
            let on_tasks = self
                .data
                .tasks
                .iter()
                .flat_map(|t| t.activity.iter().map(move |a| (t.id, a)))
                .filter(|(id, a)| {
                    a.comment
                        && a.author != me
                        && a.ts > seen
                        && unread(reply_key(nav::InboxSrc::Task(*id), a.ts, a.author))
                })
                .count();
            let in_chat = self
                .inbox_items()
                .iter()
                .filter(|r| r.reply && r.ts > seen && unread(reply_key(r.src, r.ts, r.author)))
                .count();
            on_tasks + in_chat
        })
    }

    fn comments_page(&mut self, ui: &mut Ui, feed: CommentsPage) {
        let t = self.t();
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(24, 16))
            .show(ui, |ui| {
                let (title, sub) = match feed {
                    CommentsPage::Replies => ("Replies", "Comments from others on tasks and chat replies"),
                    CommentsPage::Assigned => (
                        "Assigned Comments",
                        "Task comments assigned to someone, or that @mention them, until resolved. Chat @mentions are in Inbox.",
                    ),
                };
                ui.label(RichText::new(tr(title)).size(20.0).strong());
                ui.label(RichText::new(tr(sub)).color(t.text2));
                ui.add_space(8.0);
                // tabs: Unread / Read for Replies, Assigned to me / Delegated by me for comments
                let tab_id = egui::Id::new(("inbox_tab", feed as u8));
                let mut tab: u8 = ui.data(|d| d.get_temp(tab_id)).unwrap_or(0);
                ui.horizontal(|ui| {
                    let labels = if feed == CommentsPage::Replies {
                        ["Unread", "Read"]
                    } else {
                        ["Assigned to me", "Delegated by me"]
                    };
                    for (i, l) in labels.iter().enumerate() {
                        if ui.selectable_label(tab == i as u8, tr(l)).clicked() {
                            tab = i as u8;
                        }
                    }
                    if feed == CommentsPage::Replies && tab == 0 {
                        // off with nothing unread (known from the last frame's list)
                        let any: bool = ui
                            .data(|d| d.get_temp(egui::Id::new("replies_unread")))
                            .unwrap_or(true);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add_enabled(any, egui::Button::new(tr("Mark all as read")))
                                .clicked()
                            {
                                self.data.extra.replies_seen = now_ts();
                                self.dirty = true;
                            }
                        });
                    }
                });
                ui.data_mut(|d| d.insert_temp(tab_id, tab));
                let seen = self.data.extra.replies_seen;
                ui.add_space(10.0);
                // a reply marked read on its own counts as read too
                let read_list: HashSet<String> =
                    self.data.extra.replies_read.iter().cloned().collect();
                let read_one = |k: &str| read_list.contains(k);
                // (with the bot that posted a chat reply, and whether it is
                // the workspace's own)
                type Bot = (Option<String>, bool);
                let mut items: Vec<(i64, nav::InboxSrc, String, Activity, Bot)> = vec![];
                let me = self.data.me;
                // "@" and either of my names (full or display)
                let my_names: Vec<String> = self
                    .data
                    .member(me)
                    .map(|m| {
                        m.names()
                            .into_iter()
                            .filter(|n| !n.is_empty())
                            .map(|n| format!("@{}", n))
                            .collect()
                    })
                    .unwrap_or_default();
                for task in &self.data.tasks {
                    for a in &task.activity {
                        let keep = match (feed, tab) {
                            (CommentsPage::Replies, 0) => {
                                a.comment
                                    && a.author != me
                                    && a.ts > seen
                                    && !read_one(&reply_key(
                                        nav::InboxSrc::Task(task.id),
                                        a.ts,
                                        a.author,
                                    ))
                            }
                            (CommentsPage::Replies, _) => {
                                a.comment
                                    && a.author != me
                                    && (a.ts <= seen
                                        || read_one(&reply_key(
                                            nav::InboxSrc::Task(task.id),
                                            a.ts,
                                            a.author,
                                        )))
                            }
                            // assigned to me, or (when assigned to no one) mentioning me
                            (CommentsPage::Assigned, 0) => {
                                a.comment
                                    && !a.resolved
                                    && (a.assignee == Some(me)
                                        || (a.assignee.is_none()
                                            && my_names.iter().any(|n| a.text.contains(n))))
                            }
                            (CommentsPage::Assigned, _) => {
                                a.comment
                                    && !a.resolved
                                    && a.author == me
                                    && (a.assignee.is_some_and(|x| x != me)
                                        || (a.assignee.is_none() && a.text.contains('@')))
                            }
                        };
                        if keep {
                            items.push((
                                a.ts,
                                nav::InboxSrc::Task(task.id),
                                task.name.clone(),
                                a.clone(),
                                (None, false),
                            ));
                        }
                    }
                }
                // chat replies in threads I started or wrote in
                if feed == CommentsPage::Replies {
                    for r in self.chat_replies() {
                        if (tab == 0)
                            == (r.ts > seen && !read_one(&reply_key(r.src, r.ts, r.author)))
                        {
                            items.push((
                                r.ts,
                                r.src,
                                r.title,
                                Activity {
                                    ts: r.ts,
                                    author: r.author,
                                    text: r.text,
                                    comment: true,
                                    ..Default::default()
                                },
                                (r.bot, r.workboard_bot),
                            ));
                        }
                    }
                }
                items.sort_by_key(|x| std::cmp::Reverse(x.0));
                if feed == CommentsPage::Replies && tab == 0 {
                    let any = !items.is_empty();
                    ui.data_mut(|d| d.insert_temp(egui::Id::new("replies_unread"), any));
                }
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if items.is_empty() {
                            ui.label(RichText::new(tr("You're all caught up")).color(t.text3));
                        }
                        for (ts, src, tname, a, (bot, own_bot)) in items.into_iter().take(200) {
                            let w = ui.available_width();
                            let (r, resp) = ui.allocate_exact_size(vec2(w, 56.0), Sense::click());
                            name_it(&resp, &format!("Reply on {}", tname));
                            if resp.hovered() {
                                ui.painter().rect_filled(r, 8.0, t.hover);
                            }
                            ui.painter()
                                .hline(r.x_range(), r.bottom(), Stroke::new(0.5_f32, t.border));
                            let bot = bot.as_deref();
                            let face = r.left_center() + vec2(22.0, 0.0);
                            self.paint_row_face(ui, face, a.author, bot, own_bot);
                            // the text ends, with an ellipsis, before what's on the
                            // right: the time, Resolve, or Mark read (which it ran under)
                            // a compact window keeps Mark read closer to the time
                            let mark_x = if self.tier == shell::Tier::Compact {
                                166.0
                            } else {
                                230.0
                            };
                            let right = if feed == CommentsPage::Replies && tab == 0 {
                                mark_x + 6.0
                            } else if feed == CommentsPage::Assigned {
                                140.0
                            } else {
                                100.0
                            };
                            let text_w = (r.width() - 48.0 - right).max(40.0);
                            let font = FontId::proportional(13.5);
                            ui.painter().text(
                                r.left_top() + vec2(48.0, 16.0),
                                Align2::LEFT_CENTER,
                                fit_text(ui.painter(), &tname, &font, text_w),
                                font,
                                t.text,
                            );
                            let line = self.inbox_line(a.author, bot, &a.text, a.comment, src, false);
                            let font = FontId::proportional(12.5);
                            ui.painter().text(
                                r.left_top() + vec2(48.0, 38.0),
                                Align2::LEFT_CENTER,
                                fit_text(ui.painter(), &line, &font, text_w),
                                font,
                                t.text2,
                            );
                            ui.painter().text(
                                r.right_center() - vec2(12.0, 0.0),
                                Align2::RIGHT_CENTER,
                                fmt_ago(ts),
                                FontId::proportional(11.5),
                                t.text3,
                            );
                            // tick off an assigned comment right here
                            let mut resolved = false;
                            if let (CommentsPage::Assigned, nav::InboxSrc::Task(tid)) = (feed, src) {
                                let br = Rect::from_center_size(
                                    r.right_center() - vec2(118.0, 0.0),
                                    vec2(26.0, 26.0),
                                );
                                let b = put_over(ui, br, ghost(egui::Button::new("")));
                                icons::line_icon(ui.painter(), Icon::Task, br.center(), t.text2);
                                name_it(&b, &format!("Resolve comment on {}", tname));
                                if b.on_hover_text(tr("Resolve")).clicked() {
                                    if let Some(c) =
                                        self.data.tasks.iter_mut().find(|x| x.id == tid).and_then(
                                            |x| {
                                                x.activity
                                                    .iter_mut()
                                                    .find(|c| c.id == a.id && a.id != 0)
                                            },
                                        )
                                    {
                                        c.resolved = true;
                                        self.dirty = true;
                                        resolved = true;
                                    }
                                }
                            }
                            // Replies: mark one read without opening it
                            if feed == CommentsPage::Replies && tab == 0 {
                                let br = Rect::from_min_size(
                                    pos2(r.right() - mark_x, r.center().y - 13.0),
                                    vec2(90.0, 26.0),
                                );
                                let b = put_over(
                                    ui,
                                    br,
                                    egui::Button::new(tr("Mark read")).corner_radius(6),
                                );
                                name_it(&b, &format!("Mark read {}", a.text));
                                if b.clicked() {
                                    self.data
                                        .extra
                                        .replies_read
                                        .push(reply_key(src, ts, a.author));
                                    self.dirty = true;
                                    resolved = true;
                                }
                            }
                            if resp.clicked() && !resolved {
                                if feed == CommentsPage::Replies {
                                    let k = reply_key(src, ts, a.author);
                                    if !self.data.extra.replies_read.contains(&k) {
                                        self.data.extra.replies_read.push(k);
                                        self.dirty = true;
                                    }
                                }
                                self.open_inbox_src(src);
                            }
                        }
                    });
            });
    }

    // ---------------------------------------------------------------- task detail

    // ---------------------------------------------------------------- dialogs

    fn dialogs(&mut self, ctx: &egui::Context) {
        let t = self.t();
        // rename
        if let Some((tg, mut name)) = self.rename.take() {
            let mut done = false;
            let (shut, cancel) = self.centered_dialog(
                ctx,
                Dialog::new("rename_dialog", "Rename", 380.0),
                |_, ui| {
                    ui.add_space(10.0);
                    let r = ui.add(field(&mut name).desired_width(f32::INFINITY));
                    name_field(&r, "Rename entry");
                    r.request_focus();
                    if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        done = true;
                    }
                    let (save, cancel) = dialog_footer(ui, &t, tr("Save"), true);
                    done |= save;
                    cancel
                },
            );
            if done {
                self.finish_rename(tg, name);
            } else if !shut && cancel != Some(true) {
                self.rename = Some((tg, name));
            }
        }
        // delete confirmation
        if let Some(tg) = self.confirm_delete {
            let what = match tg {
                Target::Space(id) => {
                    trf!("Space \"{}\"", self.data.location_name(Location::Space(id)))
                }
                Target::Folder(id) => trf!(
                    "Folder \"{}\"",
                    self.data.location_name(Location::Folder(id))
                ),
                Target::List(id) => {
                    trf!("List \"{}\"", self.data.location_name(Location::List(id)))
                }
                Target::Task(id) => trf!(
                    "task \"{}\"",
                    self.task(id).map(|x| x.name.clone()).unwrap_or_default()
                ),
            };
            let (shut, _) =
                self.centered_dialog(ctx, Dialog::new("delete_dialog", "Delete", 420.0), |app, ui| {
                    ui.add_space(10.0);
                    ui.label(match tg {
                        Target::Space(_) | Target::Folder(_) => trf!("Delete {}? Its lists and their tasks go to Trash, where you can restore them.", what),
                        _ => trf!("Delete {}? It goes to Trash with everything inside it, where you can restore it.", what),
                    });
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        if ui.add(Tint(egui::Button::new(RichText::new(tr("Delete")).color(Color32::WHITE)).fill(t.danger))).clicked() {
                            app.do_delete(tg);
                            app.confirm_delete = None;
                        }
                        if ui.button(tr("Cancel")).clicked() {
                            app.confirm_delete = None;
                        }
                    });
                });
            if shut {
                self.confirm_delete = None;
            }
        }
        // statuses editor
        if let Some(sid) = self.edit_statuses {
            let mut open = true;
            if let Some(si) = self.data.spaces.iter().position(|s| s.id == sid) {
                let title = trf!("Statuses - {}", self.data.spaces[si].name);
                let mut changed = false;
                // the editor was switched to this space some other way: the
                // other space's edits are done first
                if self.status_edit.as_ref().is_some_and(|e| e.space != sid) {
                    let other = self.status_edit.take();
                    self.settle_status_edit(other);
                }
                // the names tasks carry for each status (None: added here), so
                // renames can be passed on to the tasks when an edit is done,
                // and the names automations were last pointed at
                let mut kept = self.status_edit_lists(si);
                let (mut orig, mut rules) = (kept.orig.clone(), kept.rules.clone());
                let mut keys = kept.keys.clone();
                let mut last_key = kept.last_key;
                let mut commit = false;
                let mut removed: Option<(String, String, StatusKind)> = None;
                let spec = Dialog {
                    name: &title,
                    title: &title,
                    anchor: (Align2::CENTER_TOP, [0.0, 100.0]),
                    // the name the window's own close button had
                    close_name: "Close window",
                    ..Dialog::new("status_editor", "", 440.0)
                };
                let (shut, _) = self.centered_dialog(ctx, spec, |app, ui| {
                    ui.add_space(10.0);
                    let sts = &mut app.data.spaces[si].statuses;
                    let mut remove = None;
                    let n = sts.len();
                    for (i, st) in sts.iter_mut().enumerate() {
                        // the boxes and menus go by the status's key, not its place
                        let key = keys[i];
                        ui.horizontal(|ui| {
                            let (r, resp) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::click());
                            name_it(&resp, &format!("Color of status {}", st.name));
                            hover_bg(ui, &resp, r, 10.0);
                            paint_status_circle(ui.painter(), r.center(), 7.0, st);
                            let pid = ui.id().with(("stc", key));
                            popup(ui, &resp, pid, 170.0, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    for (ci, c) in STATUS_PALETTE.into_iter().enumerate() {
                                        let (rr, cr) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::click());
                                        name_it(&cr, &format!("Status color {}", ci + 1));
                                        ui.painter().circle_filled(rr.center(), 8.0, rgb(c));
                                        hover_ring(ui, &cr, rr.shrink(1.0), 9.0);
                                        if cr.clicked() {
                                            st.color = c;
                                            changed = true;
                                            close_popup(ui);
                                        }
                                    }
                                });
                            });
                            // (narrower in a narrow window: the kind and the
                            // remove button stay inside it)
                            let name_w = (ui.available_width() - 175.0).clamp(80.0, 160.0);
                            let name_edit = ui.add(
                                field(&mut st.name)
                                    .id(egui::Id::new(("status name", sid, key)))
                                    .desired_width(name_w),
                            );
                            name_field(&name_edit, "Status name");
                            if name_edit.changed() {
                                changed = true;
                            }
                            if name_edit.lost_focus() {
                                commit = true;
                            }
                            let combo = egui::ComboBox::from_id_salt(("kind", key)).selected_text(tr(kind_label(st.kind))).width(90.0).show_ui(ui, |ui| {
                                for k in [StatusKind::Open, StatusKind::Custom, StatusKind::Done, StatusKind::Closed] {
                                    if ui.selectable_value(&mut st.kind, k, tr(kind_label(k))).changed() {
                                        changed = true;
                                    }
                                }
                            });
                            name_it(&combo.response, &format!("Kind of status {}", st.name));
                            if n > 1 && icons::icon_button(ui, &t, Icon::Close, "", &format!("Remove status {}", st.name), false).clicked() {
                                remove = Some(i);
                            }
                        });
                    }
                    if let Some(i) = remove {
                        let st = sts.remove(i);
                        let old = orig.remove(i).unwrap_or(st.name);
                        let rule_old = rules.remove(i).unwrap_or_else(|| old.clone());
                        keys.remove(i);
                        removed = Some((old, rule_old, st.kind));
                        changed = true;
                    }
                    if ui.button(tr("+ Add status")).clicked() {
                        let c = STATUS_PALETTE[(sts.len() * 2 + 1) % STATUS_PALETTE.len()];
                        let pos = sts.iter().position(|s| matches!(s.kind, StatusKind::Done | StatusKind::Closed)).unwrap_or(sts.len());
                        sts.insert(pos, Status::new("new status", c, StatusKind::Custom));
                        orig.insert(pos, None);
                        rules.insert(pos, None);
                        last_key += 1;
                        keys.insert(pos, last_key);
                        changed = true;
                    }
                    ui.label(RichText::new(tr("Renamed statuses are renamed on their tasks too; tasks of a deleted status move to a status of the same kind.")).small().color(t.text3));
                });
                open = !shut;
                if let Some((old, rule_old, kind)) = removed {
                    // a delete finishes the other renames first
                    self.commit_status_renames(si, &mut orig, &mut rules);
                    self.move_off_status_with(si, &old, &rule_old, kind, &orig);
                }
                if commit {
                    self.commit_status_renames(si, &mut orig, &mut rules);
                } else if changed {
                    // tasks follow as names are typed, so closing the app
                    // mid-edit can't leave tasks on a name that no longer
                    // exists; automations wait for the rename to be done
                    self.follow_status_renames(si, &mut orig);
                }
                kept.seen = self.data.spaces[si]
                    .statuses
                    .iter()
                    .map(|s| s.name.clone())
                    .collect();
                kept.orig = orig;
                kept.rules = rules;
                kept.keys = keys;
                kept.last_key = last_key;
                self.status_edit = Some(kept);
                if !open {
                    self.finish_status_edit();
                }
                if changed {
                    self.dirty = true;
                }
            }
            if !open {
                self.edit_statuses = None;
            }
        }
        // quick add (+ Create > Task)
        if let Some(mut qa) = self.quick_add.take() {
            let mut create = false;
            let spec = Dialog {
                // the name tests and screen readers know it by
                name: "Create Task dialog",
                ..Dialog::new("create_task_window", "Create Task", 600.0)
            };
            let (shut, _) = self.centered_dialog(ctx, spec, |app, ui| {
                ui.add_space(6.0);
                // location
                // as Move tasks: not in someone else's Personal space nor archived
                let all = app.all_list_paths();
                let cur = all
                    .iter()
                    .find(|x| x.0 == qa.list)
                    .map(|x| x.1.clone())
                    .unwrap_or_else(|| tr("Choose list").into());
                let before = qa.list;
                let pick = egui::ComboBox::from_id_salt("qa_list")
                    .selected_text(truncate(&cur, 40))
                    .show_ui(ui, |ui| {
                        for (id, name) in &all {
                            ui.selectable_value(&mut qa.list, *id, name);
                        }
                    });
                name_it(&pick.response, "Task list");
                if qa.list != before {
                    qa.status = None;
                }
                ui.add_space(6.0);
                let r = ui.add(
                    egui::TextEdit::singleline(&mut qa.name)
                        .hint_text(tr("Task Name"))
                        .font(FontId::proportional(18.0))
                        .frame(false)
                        .desired_width(f32::INFINITY),
                );
                name_field(&r, "Task Name");
                focus_once(ui, &r);
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    create = true;
                }
                ui.add_space(4.0);
                let dr = ui.add(
                    field_multi(&mut qa.description)
                        .hint_text(tr("Add description"))
                        .desired_rows(3)
                        .desired_width(f32::INFINITY),
                );
                name_field(&dr, "Add description");
                ui.add_space(8.0);
                // status, assignee, due date, priority, tags
                let statuses = app.data.statuses_for_list(qa.list);
                let mut st_name = qa.status.clone().unwrap_or_else(|| {
                    statuses.first().map(|s| s.name.clone()).unwrap_or_default()
                });
                ui.horizontal_wrapped(|ui| {
                    if let Some(st) = statuses.iter().find(|s| s.name == st_name).cloned() {
                        let r = status_pill(ui, &st, Sense::click());
                        name_it(&r, "Task status");
                        if popup(ui, &r, egui::Id::new("qa_st"), 200.0, |ui| {
                            status_menu(ui, &t, &statuses, &mut st_name)
                        })
                        .unwrap_or(false)
                        {
                            qa.status = Some(st_name.clone());
                            close_popup(ui);
                        }
                    }
                    let a_txt = if qa.assignees.is_empty() {
                        tr("Assignee").to_string()
                    } else {
                        let names: Vec<String> = qa
                            .assignees
                            .iter()
                            .filter_map(|id| app.data.member(*id).map(|m| m.shown().to_string()))
                            .collect();
                        truncate(&names.join(", "), 20)
                    };
                    let r = icons::icon_button(ui, &t, Icon::Person, &a_txt, "Assignee", true);
                    let data = &app.data;
                    popup(ui, &r, egui::Id::new("qa_as"), 220.0, |ui| {
                        assignee_menu(ui, &t, data, &mut qa.assignees)
                    });
                    let d_txt = qa
                        .due
                        .map(fmt_date)
                        .unwrap_or_else(|| tr("Due date").into());
                    let r = icons::icon_button(ui, &t, Icon::Calendar, &d_txt, "Due date", true);
                    popup(ui, &r, egui::Id::new("qa_due"), DATE_MENU_W, |ui| {
                        date_menu(ui, &t, egui::Id::new("qa_cal"), &mut qa.due)
                    });
                    let p_txt = if qa.priority > 0 {
                        tr(priority_def(qa.priority).label).to_string()
                    } else {
                        tr("Priority").into()
                    };
                    let r = icons::icon_button(ui, &t, Icon::Flag, &p_txt, "Priority", true);
                    popup(ui, &r, egui::Id::new("qa_pr"), 180.0, |ui| {
                        priority_menu(ui, &t, &mut qa.priority)
                    });
                    let r = icons::icon_button(ui, &t, Icon::Tag, tr("Tags"), "Tags", true);
                    popup(ui, &r, egui::Id::new("qa_tags"), 220.0, |ui| {
                        let tag_r = ui.add(
                            field(&mut qa.tag_text)
                                .hint_text(tr("Search or add tags..."))
                                .desired_width(f32::INFINITY),
                        );
                        name_field(&tag_r, "Quick add tag");
                        focus_once(ui, &tag_r);
                        if tag_r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            let tag = qa.tag_text.trim().to_lowercase();
                            if !tag.is_empty() && !qa.tags.contains(&tag) {
                                qa.tags.push(tag);
                            }
                            qa.tag_text.clear();
                            tag_r.request_focus();
                        }
                        let mut known: Vec<String> = app
                            .data
                            .tasks
                            .iter()
                            .flat_map(|t| t.tags.iter().cloned())
                            .collect();
                        known.sort();
                        known.dedup();
                        let q = qa.tag_text.trim().to_lowercase();
                        for tag in known
                            .iter()
                            .filter(|k| q.is_empty() || k.contains(&q))
                            .take(8)
                        {
                            let on = qa.tags.contains(tag);
                            if menu_row(ui, &t, tag, on, |p, c| {
                                p.circle_filled(c, 4.0, tag_color(tag));
                            })
                            .clicked()
                            {
                                if on {
                                    qa.tags.retain(|x| x != tag);
                                } else {
                                    qa.tags.push(tag.clone());
                                }
                            }
                        }
                    });
                    let mut drop: Option<String> = None;
                    for tag in &qa.tags {
                        if chip(ui, &format!("{} \u{00D7}", tag), tag_color(tag))
                            .on_hover_text(tr("Remove tag"))
                            .clicked()
                        {
                            drop = Some(tag.clone());
                        }
                    }
                    if let Some(d) = drop {
                        qa.tags.retain(|x| *x != d);
                    }
                });
                ui.add_space(10.0);
                ui.separator();
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if primary_button(ui, &t, tr("Create Task")).clicked() {
                            create = true;
                        }
                    });
                });
            });
            let open = !shut;
            if create && !qa.name.trim().is_empty() {
                let desc = qa.description.trim().to_string();
                if !desc.is_empty() {
                    self.pending.description = Some(desc);
                }
                self.pending.tags = std::mem::take(&mut qa.tags);
                self.pending.sheet_week = qa.sheet_week;
                self.actions.push(Action::Add {
                    list: qa.list,
                    name: qa.name.clone(),
                    status: qa.status.clone(),
                    priority: qa.priority,
                    assignees: qa.assignees.clone(),
                    due: qa.due,
                    parent: None,
                    open: false,
                });
            } else if open {
                self.quick_add = Some(qa);
            }
        }
        // command search
        self.search_palette(ctx);
    }

    /// One frame of the whole interface (everything except the native window buttons).
    pub(crate) fn ui_frame(&mut self, ctx: &egui::Context) {
        if let Some(d) = self.wake_in.take() {
            ctx.request_repaint_after(d);
        }
        self.kept.start_pass(ctx.cumulative_pass_nr());
        // a thread or profile that just closed, sliding away
        crate::motion::paint_leaving(ctx);
        self.ui_frame_inner(ctx);
        // what was painted, for an AI tool reading the screen (control.rs)
        self.control_capture(ctx);
        self.kept.end_pass();
        crate::widgets::pointer_over_clickables(ctx);
        // what this frame copied, on the iPad's clipboard
        ctx.output(crate::os::copy_to_system);
    }

    fn ui_frame_inner(&mut self, ctx: &egui::Context) {
        let server = self.data.extra.shared.as_ref();
        if nav::set_team_address(server.and_then(|c| c.server.as_deref())) {
            // (texts kept as shown name the links that were this workspace's)
            self.kept.forget_texts();
        }
        self.menu_was_open = any_menu_was_open(ctx);
        // what this pass changes in docs is mine (sync comes after it)
        let doc_times = self.doc_times();
        self.bring_back_drafts();
        // (while the box it records into is still the one it was for)
        self.voice_tick(ctx);
        self.drafts
            .chat
            .swap(self.chat.open, &mut self.chat.channel);
        self.drafts
            .thread
            .swap(self.chat.thread_open, &mut self.chat.thread);
        self.files_tick(Some(ctx));
        self.personal_list_defaults();
        self.sync_view_prefs();
        // read once: looking up the environment on every frame takes a lock
        static EVENT_LOG: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
        if let Some(p) = EVENT_LOG.get_or_init(|| std::env::var("WORKBOARD_EVENT_LOG").ok()) {
            let evs: Vec<String> = ctx.input(|i| {
                i.raw
                    .events
                    .iter()
                    .filter(|e| {
                        !matches!(e, egui::Event::PointerMoved(_) | egui::Event::MouseMoved(_))
                    })
                    .map(|e| format!("{:?}", e))
                    .collect()
            });
            if !evs.is_empty() {
                use std::io::Write;
                if let Ok(mut f) = wb_fs::OpenOptions::new().create(true).append(true).open(&p) {
                    for e in evs {
                        let _ = writeln!(f, "{}", e);
                    }
                }
            }
        }
        if self.data.extra.auto_theme {
            if let Some(sys) = ctx.input(|i| i.raw.system_theme) {
                self.data.dark = sys == egui::Theme::Dark;
            }
        }
        let t = self.t();
        theme::apply(ctx, &t);
        crate::os::dark_title_bar(
            self.data.dark,
            ctx.input(|i| i.raw.system_theme)
                .map(|s| s == egui::Theme::Dark),
        );
        self.update_tier(ctx);
        if self.persist {
            self.keep_window_state(ctx);
        }
        // keys being recorded for it come before the app's own shortcuts
        self.quick_add_key_tick(ctx);
        // shortcuts (none on the sign-in screen)
        let signing_in = self.login.is_some();
        self.ask_before_quit(ctx, signing_in);
        if !signing_in
            && ctx.input(|i| {
                i.modifiers.command && (i.key_pressed(egui::Key::K) || i.key_pressed(egui::Key::J))
            })
        {
            self.palette = if self.palette.is_some() {
                None
            } else {
                Some(String::new())
            };
        }
        // Option+T types a character in a text field: only a shortcut outside one
        let typing = ctx.memory(|m| m.focused().is_some()) || ctx.wants_keyboard_input();
        if !signing_in
            && ctx.input(|i| {
                (i.modifiers.command && i.key_pressed(egui::Key::N))
                    || (!typing && i.modifiers.alt && i.key_pressed(egui::Key::T))
            })
        {
            self.open_quick_add(None);
        }
        if !signing_in && ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::G)) {
            self.new_message_open = true;
        }
        if !signing_in {
            self.workspace_keys(ctx);
        }
        if signing_in {
            // signing in: nothing of the app until then
            self.login_screen(ctx);
        } else {
            self.live_keys(ctx);
            self.single_key_shortcuts(ctx);
            self.top_bar(ctx);
            self.rail(ctx);
            // what's left of the window: where a dragged huddle bar may go
            self.huddle.page = Some((ctx.cumulative_pass_nr(), ctx.available_rect()));
            self.popout_guard();
            self.popout_split(ctx);
            self.content(ctx);
            self.thread_window(ctx);
            self.popout_windows(ctx);
            self.task_window(ctx);
            self.dialogs(ctx);
            self.modals(ctx);
            self.media_viewer(ctx);
            self.file_view_ui(ctx);
            self.notepad(ctx);
            self.new_message_window(ctx);
            self.bulk_bar(ctx);
            self.live_tick(ctx);
            self.downloads_ui(ctx);
        }
        self.toast_ui(ctx);
        // an invite link opened in a browser or mail
        // (other workboard:// links, such as Copy link, open what they point to).
        // Taken before the pending links open so it opens in this frame, and
        // drawn again at once: no input may follow to wake the app up.
        if let Some(url) = crate::links::take() {
            // a copied link's page: a web link, handed on to the app
            let url = wb_net::parse_web_app_link(&url).unwrap_or(url);
            if url.starts_with("workboard://join") {
                self.open_join_link(&url);
            } else if url.starts_with("workboard://share") {
                // Share > Workboard in another app (share_in.rs)
                self.share_link(&url);
            } else if self.open_shortcut_link(&url) {
                // a Shortcuts action (widget_feed.rs)
            } else {
                self.link_since = url.starts_with("http").then(web_time::Instant::now);
                self.link_pending = Some(url);
            }
            ctx.request_repaint();
        }
        self.catch_own_links(ctx);
        self.open_pending_links();
        if self.link_pending.is_some() {
            // (the one waiting)
            ctx.request_repaint_after(std::time::Duration::from_millis(300));
        }
        self.share_in_tick(signing_in);
        self.previews_tick(ctx);
        self.slack_load_tick(ctx);
        self.scheduled_tick();
        self.reminder_tick(Some(ctx));
        self.apply_actions();
        self.track_history();
        self.note_recent();
        self.doc_versions_tick(Some(ctx));
        self.saw_my_doc_edits(&doc_times);
        // typing in a doc and nothing else: the rest of what's kept stays
        let docs_only = std::mem::take(&mut self.doc_dirty) && !self.dirty;
        if docs_only {
            self.docs_gen.set(self.docs_gen.get().wrapping_add(1));
            self.dirty = true;
        }
        if self.dirty {
            // lines logged with `..Default::default()` get their ids before saving
            self.data.fix_activity_ids();
            self.sync_mark_change();
        }
        if self.dirty {
            if !docs_only {
                self.data_changed();
            }
            self.save_soon();
        }
        self.dirty = false;
        if self.persist {
            self.making_ws_tick();
            self.deleting_ws_tick();
            self.sync_tick(ctx);
            self.watch_tick(Some(ctx));
            self.push_tick(Some(ctx));
        }
        // after sync_tick, whose merges also leave a save due, so the wake-up
        // for it is asked for in this frame
        self.save_tick(Some(ctx));
        self.huddle_tick(Some(ctx));
        self.notify_tick(Some(ctx));
        self.spotlight_tick(Some(ctx));
        self.menubar_tick(ctx, signing_in);
        self.huddle_bar(ctx);
        if signing_in {
            // signed out: nothing of the workspace stays on the screen
            if self.mini.channel.is_some() || self.mini.text_for.is_some() {
                self.forget_mini();
            }
        } else {
            self.mini_window(ctx);
        }
        // a joined workspace needs to know who you are
        // (on a server the invite code says who you are)
        if self
            .data
            .extra
            .shared
            .as_ref()
            .is_some_and(|c| c.server.is_none())
            && self.data.member(self.data.me).is_none()
            && self.modal.is_none()
        {
            self.modal = Some(Modal::WhoAmI {
                name: String::new(),
                email: String::new(),
            });
        }
        // after the dialogs: answers nothing shows any more are stopped
        self.ai_tick();
        self.handle_screenshot(ctx);
        // (clicked in what was drawn since: the small window, the huddle)
        self.catch_own_links(ctx);
        self.chat.shown = self.chat.drawn_pass == ctx.cumulative_pass_nr();
        // read at the end of the pass: egui drops the focus on Escape before
        // the next pass reaches our code
        self.focus_was = ctx.memory(|m| m.focused());
        self.typing_was_on = self
            .focus_was
            .is_some_and(|id| egui::TextEdit::load_state(ctx, id).is_some());
    }

    fn handle_snapshot(&mut self, ctx: &egui::Context) {
        // also on request: a `snap-request` file next to the data file (used when
        // trying the app with a separate WORKBOARD_HOME folder)
        let mut pressed = ctx.input(|i| {
            i.modifiers.ctrl
                && i.modifiers.alt
                && i.modifiers.mac_cmd
                && i.key_pressed(egui::Key::S)
        });
        if std::env::var("WORKBOARD_HOME").map_or(false, |v| !v.is_empty()) {
            ctx.request_repaint_after(std::time::Duration::from_millis(300));
            let req = Data::dir().join("snap-request");
            if req.fs_exists() {
                let _ = wb_fs::remove_file(&req);
                pressed = true;
            }
            // and a `crash-request` file crashes it, to see its report
            // reach Settings > Crashes
            let req = Data::dir().join("crash-request");
            if req.fs_exists() {
                let _ = wb_fs::remove_file(&req);
                panic!("crash-request in {}", Data::dir().display());
            }
        }
        if pressed && !self.shots.snap_pending {
            self.shots.snap_pending = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
            return;
        }
        if !self.shots.snap_pending {
            return;
        }
        ctx.request_repaint();
        let img = ctx.input(|i| {
            i.raw.events.iter().find_map(|e| {
                if let egui::Event::Screenshot { image, .. } = e {
                    Some(image.clone())
                } else {
                    None
                }
            })
        });
        if let Some(img) = img {
            self.shots.snap_pending = false;
            let [w, h] = img.size;
            let mut buf = Vec::with_capacity(w * h * 4);
            for p in &img.pixels {
                buf.extend_from_slice(&[p.r(), p.g(), p.b(), 255]);
            }
            let asked = self.shots.snap_to.take();
            let path = asked
                .clone()
                .unwrap_or_else(|| Data::dir().join("snapshot.png"));
            if let Some(im) = image::RgbaImage::from_raw(w as u32, h as u32, buf) {
                if let Some(dir) = path.parent() {
                    let _ = wb_fs::create_dir_all(dir);
                }
                let saved = im.save(&path);
                if asked.is_some() {
                    self.shots.snap_saved = Some(match saved {
                        Ok(()) => Ok((path, [w, h])),
                        Err(e) => Err(format!("{}: {}", path.display(), e)),
                    });
                }
            }
        }
    }

    fn handle_screenshot(&mut self, ctx: &egui::Context) {
        if self.shots.path.is_none() {
            self.handle_snapshot(ctx);
        }
        let Some(path) = self.shots.path.clone() else {
            return;
        };
        self.shots.frames += 1;
        ctx.request_repaint();
        if self.shots.frames >= 120 && !self.shots.sent {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
            self.shots.sent = true;
        }
        let images: Vec<std::sync::Arc<egui::ColorImage>> = ctx.input(|i| {
            i.raw
                .events
                .iter()
                .filter_map(|e| {
                    if let egui::Event::Screenshot { image, .. } = e {
                        Some(image.clone())
                    } else {
                        None
                    }
                })
                .collect()
        });
        if let Some(img) = images.into_iter().next() {
            let [w, h] = img.size;
            let mut buf = Vec::with_capacity(w * h * 4);
            for p in &img.pixels {
                buf.extend_from_slice(&[p.r(), p.g(), p.b(), 255]);
            }
            if let Some(dir) = path.parent() {
                let _ = wb_fs::create_dir_all(dir);
            }
            if let Some(im) = image::RgbaImage::from_raw(w as u32, h as u32, buf) {
                let _ = im.save(&path);
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if self.shots.frames > 600 {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        #[cfg(target_os = "macos")]
        place_traffic_lights(frame);
        crate::os::route_quit_menu(ctx);
        crate::updater::tick(ctx);
        self.ui_frame(ctx);
        if std::mem::take(&mut self.quit.wanted) && self.quit.reply.is_none() {
            let note = self.quit_note(crate::notifier::push_token().is_some());
            self.quit.reply = Some(crate::os::ask_quit(frame, ctx, note));
        }
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        self.fix_input(ctx, raw_input);
    }

    // eframe drops the OpenGL argument where glow isn't built in (iPad)
    #[cfg(not(target_os = "ios"))]
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.exit();
    }
    #[cfg(target_os = "ios")]
    fn on_exit(&mut self) {
        self.exit();
    }
}

impl App {
    fn exit(&mut self) {
        if self.persist {
            self.finish_before_quit();
            // the notices on the clock as they are now, for macOS to show
            // while the app is quit
            self.plan_clock(now_ts(), true);
            self.save_now();
            self.remember_ws_spot();
        }
        // after saving: a Windows update waits for this to start the new version
        crate::updater::relaunch_if_updated();
    }
}

impl App {
    /// What the "Quit Workboard?" alert says under its title: that
    /// notifications still come when a team server pushes them to this
    /// computer (push.rs, `token`: Apple gave this install one), and
    /// otherwise that nothing comes until it's opened again.
    pub(super) fn quit_note(&self, token: bool) -> &'static str {
        if self.notified_once_quit(token) {
            tr("You'll still get notifications while Workboard is quit. You can turn this off in Settings > Notifications.")
        } else {
            tr("You won't get new messages or notifications once you quit.")
        }
    }

    /// Closing the main window (its close button, Alt+F4) or Cmd+Q asks
    /// first, in the system's own alert (`os::ask_quit`). It closes at once
    /// on the sign-in screen, after Quit in the alert, and when the app
    /// closes itself (a screenshot run, a Windows update restarting).
    fn ask_before_quit(&mut self, ctx: &egui::Context, signing_in: bool) {
        if let Some(reply) = &self.quit.reply {
            match reply.try_recv() {
                Ok(true) => {
                    self.quit.reply = None;
                    self.quit.ok = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                Ok(false) | Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.quit.reply = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        let closing = ctx.input(|i| i.viewport().close_requested());
        // Cmd+Q, or Quit in the menu bar icon's menu
        let menu = crate::os::take_quit_request() | std::mem::take(&mut self.menubar.quit);
        if !closing && !menu {
            return;
        }
        if signing_in || self.quit.ok || self.shots.path.is_some() || crate::updater::own::closing()
        {
            if menu {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            return;
        }
        if closing {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        // the alert may already be open: asking again does nothing
        if self.quit.reply.is_none() {
            self.quit.wanted = true;
        }
        ctx.request_repaint();
    }
}

/// Saving waits until changes stop for this long, so typing a name or a
/// doc saves once instead of on every key press...
const SAVE_QUIET: std::time::Duration = std::time::Duration::from_secs(1);
/// ...but no longer than this after the first unsaved change, so steady
/// typing is still saved.
const SAVE_AT_MOST: std::time::Duration = std::time::Duration::from_secs(5);

impl App {
    /// Save the open workspace a moment from now (`save_tick`), on the
    /// background writer.
    pub(super) fn save_soon(&self) {
        if !self.persist {
            return;
        }
        let now = web_time::Instant::now();
        let first = self.save_due.get().map_or(now, |(first, _)| first);
        self.save_due.set(Some((first, now)));
    }

    /// Once a frame: hand the workspace to the background writer once the
    /// changes have settled, or wake up when they will have.
    fn save_tick(&mut self, ctx: Option<&egui::Context>) {
        if self.persist {
            if let Some((file, why)) = Data::take_save_trouble() {
                self.toast(save_trouble_note(&file, &why));
            }
        }
        let Some((first, last)) = self.save_due.get() else {
            return;
        };
        let wait = SAVE_QUIET
            .saturating_sub(last.elapsed())
            .min(SAVE_AT_MOST.saturating_sub(first.elapsed()));
        if wait.is_zero() {
            self.save_due.set(None);
            self.save_queued();
        } else if let Some(ctx) = ctx {
            ctx.request_repaint_after(wait);
        }
    }

    /// Hand the open workspace to the background writer now, without
    /// waiting for it (`save_now` waits).
    pub(super) fn save_queued(&self) {
        if !self.persist {
            return;
        }
        self.save_due.set(None);
        self.data_to_save()
            .save_later_stamped(Data::file_path(&self.ws_file), self.save_stamp_at());
    }

    /// The workspace as it is saved: with the unsent messages (Drafts).
    fn data_to_save(&self) -> Data {
        let mut d = self.data.clone();
        d.extra.chat_drafts = self.chat_drafts();
        d
    }

    /// Changes not stamped yet are stamped in the copy saved, as made when
    /// they were (this), as they will be in this one: the file keeps the
    /// changes' stamps, so opening it after a crash doesn't take them as
    /// made then. The writer stamps it, off the screen's thread.
    fn save_stamp_at(&self) -> Option<i64> {
        self.sync_rt
            .unstamped
            .filter(|_| self.data.extra.shared.is_some())
    }

    /// Every unsent message: the open boxes' and those put away (`Drafts`),
    /// with the attachments waiting in them.
    pub(super) fn chat_drafts(&self) -> Vec<ChatDraft> {
        let threads = self.drafts.thread.kept(&self.chat.thread);
        // the channel each thread is in, found in one look over the messages
        let mut homes: std::collections::HashMap<u64, u64> = Default::default();
        if !threads.is_empty() {
            let wanted: std::collections::HashSet<u64> = threads.iter().map(|t| t.0).collect();
            for c in &self.data.channels {
                for m in c.messages.iter().filter(|m| wanted.contains(&m.id)) {
                    homes.entry(m.id).or_insert(c.id);
                }
            }
        }
        let mut out: Vec<ChatDraft> = self
            .drafts
            .chat
            .kept(&self.chat.channel)
            .into_iter()
            .map(|(channel, text, files)| ChatDraft {
                channel,
                thread: None,
                text,
                files,
            })
            .collect();
        for (tid, text, files) in threads {
            if let Some(&channel) = homes.get(&tid) {
                out.push(ChatDraft {
                    channel,
                    thread: Some(tid),
                    text,
                    files,
                });
            }
        }
        out.sort_by_key(|d| (d.channel, d.thread));
        out
    }

    /// Another workspace takes the place of this one (already saved with its
    /// drafts): the message boxes and the drafts put away are emptied, as
    /// channel and message ids repeat between workspaces and a draft kept
    /// here would show up, and be saved, in the other one's place with the
    /// same id. The new workspace's own drafts come back on the next frame.
    pub(super) fn forget_drafts(&mut self) {
        // a voice message being recorded has no box left to go in
        if self.voice_recording() {
            self.stop_recording(false);
            self.toast(tr("The voice message being recorded was discarded."));
        }
        self.drafts = Drafts::default();
        self.chat.channel = Composer::default();
        self.chat.thread = Composer::default();
    }

    /// Once per workspace opened: its saved drafts back into their boxes.
    fn bring_back_drafts(&mut self) {
        if self.drafts.loaded_for.as_deref() == Some(self.ws_file.as_str()) {
            return;
        }
        self.drafts.loaded_for = Some(self.ws_file.clone());
        let remote = self.media_remote();
        for d in std::mem::take(&mut self.data.extra.chat_drafts) {
            // only attachments the cache still has; ones this run hasn't
            // sent up (or seen go up) are sent again
            let mut pending = vec![];
            for a in d.files {
                let parts = files::parts(&a);
                if parts.iter().any(|p| self.files.local(&p.file).is_none()) {
                    continue;
                }
                if parts.iter().any(|p| self.files.state(&p.file).is_none()) {
                    self.files.upload(&a, &remote);
                }
                pending.push(self.files.pending_for(a));
            }
            // a box already showing its place takes it now, the rest when
            // their place opens (`DraftBox::swap`)
            let (drafts, c, place) = match d.thread {
                None => (&mut self.drafts.chat, &mut self.chat.channel, d.channel),
                Some(t) => (&mut self.drafts.thread, &mut self.chat.thread, t),
            };
            if drafts.text.on == Some(place) {
                c.text = d.text;
                c.files.extend(pending);
            } else {
                if !d.text.is_empty() {
                    drafts.text.saved.insert(place, d.text);
                }
                if !pending.is_empty() {
                    drafts.files.saved.entry(place).or_default().extend(pending);
                }
            }
        }
    }

    /// Save the open workspace right away and wait for it (quitting,
    /// leaving it for another one), after anything still queued.
    pub(super) fn save_now(&self) {
        if !self.persist {
            return;
        }
        self.save_due.set(None);
        self.data_to_save()
            .save_now_stamped(&Data::file_path(&self.ws_file), self.save_stamp_at());
    }

    /// Quitting: stop my running timer cleanly so tracked time is kept (only
    /// mine: a teammate's timer keeps running), and let the team have it and
    /// anything else not sent yet. The change is recorded now, so the next
    /// start can't take it as already known; a shared folder gets our copy
    /// right away (it may still be waiting out WRITE_SECS), a server gets it
    /// if the connection is up and else after the next start's welcome.
    fn finish_before_quit(&mut self) {
        // a status editor still open: its edits are done like on closing it
        self.finish_status_edit();
        // a doc being edited keeps its version
        self.finish_doc_editing();
        // the doc on the screen was seen up to now (no dot for it next time)
        if let Some(id) = self.doc_viewed {
            self.saw_doc(id, now_ts());
        }
        self.data.stop_my_timers(now_ts());
        self.data.fix_activity_ids();
        if self.data.extra.shared.is_some() {
            self.sync_note_change();
            self.write_shared();
            self.finish_folder_write();
        }
    }
}

/// What to tell the person when a saved workspace couldn't be read.
pub(crate) fn unreadable_note(u: &crate::model::Unreadable) -> String {
    let name = |p: &std::path::Path| {
        p.file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default()
    };
    match u {
        crate::model::Unreadable::Copied(copy) => trf!(
            "A saved workspace couldn't be read, so a copy was kept as {}.",
            name(copy)
        ),
        crate::model::Unreadable::Locked(file) => trf!(
            "{} couldn't be opened, so it was left as it is and won't be saved over. Close programs that may be using it and start Workboard again.",
            name(file)
        ),
    }
}

/// What to tell the person when the workspace couldn't be saved.
pub(crate) fn save_trouble_note(file: &std::path::Path, why: &str) -> String {
    trf!(
        "Couldn't save {}: {}",
        file.file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default(),
        why
    )
}

/// Home "My Work" shows this many tasks of a section until "Show all".
const HOME_ROWS: usize = 10;

/// Day offsets beyond this are grouped as "Future" (original: B$4 = 7).
const DUE_GROUP_CAP: i64 = 7;

/// Due-date group key, same rule as the original's grouping function.
fn due_group_key(due: Option<NaiveDate>, closed: bool) -> String {
    if closed {
        return "done".into();
    }
    let Some(d) = due else { return "null".into() };
    let i = (d - today()).num_days();
    if i == 0 {
        "0".into()
    } else if i > 0 {
        if i >= DUE_GROUP_CAP {
            format!("+{}", DUE_GROUP_CAP)
        } else {
            format!("{}", i)
        }
    } else {
        "-1".into()
    }
}

/// Move the macOS window buttons into the 40 px header (inset 14 px from the
/// left, centred vertically), the way the original's desktop window does.
#[cfg(target_os = "macos")]
fn place_traffic_lights(frame: &eframe::Frame) {
    use objc::runtime::Object;
    use objc::{msg_send, sel, sel_impl};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct NSPoint {
        x: f64,
        y: f64,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct NSSize {
        width: f64,
        height: f64,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct NSRect {
        origin: NSPoint,
        size: NSSize,
    }
    let Ok(handle) = frame.window_handle() else {
        return;
    };
    let RawWindowHandle::AppKit(h) = handle.as_raw() else {
        return;
    };
    unsafe {
        let view = h.ns_view.as_ptr() as *mut Object;
        let window: *mut Object = msg_send![view, window];
        if window.is_null() {
            return;
        }
        let close: *mut Object = msg_send![window, standardWindowButton: 0u64];
        let mini: *mut Object = msg_send![window, standardWindowButton: 1u64];
        let zoom: *mut Object = msg_send![window, standardWindowButton: 2u64];
        if close.is_null() || mini.is_null() || zoom.is_null() {
            return;
        }
        let titlebar: *mut Object = msg_send![close, superview];
        if titlebar.is_null() {
            return;
        }
        let container: *mut Object = msg_send![titlebar, superview];
        if container.is_null() {
            return;
        }
        let close_rect: NSRect = msg_send![close, frame];
        // a strip that ends 20 px plus half a button from the top, the buttons
        // put at its bottom (below) so their centres are 20 px from the top
        let height = 20.0 + close_rect.size.height / 2.0;
        let win_rect: NSRect = msg_send![window, frame];
        let mut c_rect: NSRect = msg_send![container, frame];
        if (c_rect.size.height - height).abs() > 0.5
            || (c_rect.origin.y - (win_rect.size.height - height)).abs() > 0.5
        {
            c_rect.size.height = height;
            c_rect.origin.y = win_rect.size.height - height;
            let _: () = msg_send![container, setFrame: c_rect];
        }
        // close at 13 px from the left edge, buttons 20 px apart, at the
        // strip's bottom (macOS 26 and later lift them 9 px off it on their own,
        // which left them 5 px above the header's middle)
        let space = 20.0;
        for (i, b) in [close, mini, zoom].iter().enumerate() {
            let r: NSRect = msg_send![*b, frame];
            let origin = NSPoint {
                x: 13.0 + space * i as f64,
                y: 0.0,
            };
            if (r.origin.x - origin.x).abs() > 0.5 || (r.origin.y - origin.y).abs() > 0.5 {
                let _: () = msg_send![*b, setFrameOrigin: origin];
            }
        }
    }
}

/// The name being typed after an "@" at the end of a comment ("" right
/// after the "@"), if the text ends in one.
fn mention_word(text: &str) -> Option<&str> {
    let at = text.rfind('@')?;
    let w = &text[at + 1..];
    let starts_word = text[..at].chars().last().map_or(true, char::is_whitespace);
    (starts_word && !w.contains(char::is_whitespace)).then_some(w)
}

fn task_changed(a: &Task, b: &Task) -> bool {
    a.name != b.name
        || a.status != b.status
        || a.priority != b.priority
        || a.assignees != b.assignees
        || a.due != b.due
        || a.start != b.start
        || a.due_time != b.due_time
        || a.start_time != b.start_time
        || a.description != b.description
        || a.tags != b.tags
        || a.estimate_min != b.estimate_min
        || a.recur != b.recur
        || a.activity.len() != b.activity.len()
        || a.activity.iter().zip(b.activity.iter()).any(|(x, y)| {
            x.id != y.id
                || x.text != y.text
                || x.edited != y.edited
                || x.reactions != y.reactions
                || x.assignee != y.assignee
                || x.resolved != y.resolved
        })
        || a.checklist.len() != b.checklist.len()
        || a.custom
            .iter()
            .filter(|(_, v)| !v.is_empty())
            .ne(b.custom.iter().filter(|(_, v)| !v.is_empty()))
        || a.checklist
            .iter()
            .zip(b.checklist.iter())
            .any(|(x, y)| x.done != y.done || x.text != y.text)
        || a.checklist
            .iter()
            .zip(b.checklist.iter())
            .any(|(x, y)| x.assignee != y.assignee)
        || a.time_entries
            .iter()
            .map(|e| (e.start, e.end))
            .ne(b.time_entries.iter().map(|e| (e.start, e.end)))
        || a.milestone != b.milestone
        || a.watchers != b.watchers
        || a.unwatched != b.unwatched
        || a.waiting_on != b.waiting_on
        || a.linked != b.linked
        || a.attachments != b.attachments
}

/// What Replies' per-item "Mark read" keeps: "taskid:ts:author" or "chat:channel:message".
fn reply_key(src: nav::InboxSrc, ts: i64, author: u64) -> String {
    match src {
        nav::InboxSrc::Task(id) => format!("{}:{}:{}", id, ts, author),
        nav::InboxSrc::Chat { ch, msg, .. } => format!("chat:{}:{}", ch, msg),
        nav::InboxSrc::Board { board, reply, .. } => nav::board_reply_key(board, reply),
        nav::InboxSrc::Doc { doc, item, .. } => nav::doc_comment_key(doc, item),
    }
}

fn kind_label(k: StatusKind) -> &'static str {
    match k {
        StatusKind::Open => "Not started",
        StatusKind::Custom => "Active",
        StatusKind::Done => "Done",
        StatusKind::Closed => "Closed",
    }
}

/// Which list of comments `comments_page` shows: Replies (comments from
/// others and chat replies) or Assigned Comments. The number goes into the
/// tab's egui id.
#[derive(Clone, Copy, PartialEq, Eq)]
enum CommentsPage {
    Replies = 1,
    Assigned = 2,
}

pub(crate) fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    // The original uses the system UI font (-apple-system / Segoe UI); use it when present.
    // (on iPad iOS says where its own fonts are: crate::os::ios_font_files)
    let ios = crate::os::ios_font_files();
    let ui_fonts = ios
        .iter()
        .map(String::as_str)
        .filter(|p| !p.contains("AppleSDGothicNeo"))
        .chain([
            "/System/Library/Fonts/SFNS.ttf",
            "C:\\Windows\\Fonts\\segoeui.ttf",
            // the web app's own (src/web.rs)
            "web/Pretendard-Regular.otf",
        ]);
    for p in ui_fonts {
        if let Some(bytes) = font_file(p) {
            fonts.font_data.insert(
                "system-ui".into(),
                std::sync::Arc::new(egui::FontData::from_static(bytes)),
            );
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, "system-ui".into());
            // a fallback for monospace text: the shortcut keys use symbols such
            // as the Option key that the built-in monospace font does not have
            fonts
                .families
                .entry(egui::FontFamily::Monospace)
                .or_default()
                .push("system-ui".into());
            break;
        }
    }
    // the characters that only join or change an emoji (U+FE0F, skin tones,
    // the zero width joiner) take no room, ahead of egui's emoji font, which
    // gave each one a full emoji-wide box (scripts/make-emoji-joiners-font.py)
    fonts.font_data.insert(
        "emoji-joiners".into(),
        std::sync::Arc::new(egui::FontData::from_static(include_bytes!(
            "../Resources/EmojiJoiners.ttf"
        ))),
    );
    for fam in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        // after the first font, which sets the line height
        let list = fonts.families.entry(fam).or_default();
        list.insert(1.min(list.len()), "emoji-joiners".into());
    }
    let candidates: Vec<&str> = ios
        .iter()
        .map(String::as_str)
        .filter(|p| p.contains("AppleSDGothicNeo"))
        .chain([
            "/System/Library/Fonts/AppleSDGothicNeo.ttc",
            "/System/Library/Fonts/Supplemental/AppleGothic.ttf",
            "C:\\Windows\\Fonts\\malgun.ttf",
            "web/Pretendard-Regular.otf",
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
        ])
        .collect();
    for p in candidates.iter().copied() {
        let Some(data) = font_file(p) else {
            continue;
        };
        fonts.font_data.insert(
            "cjk".into(),
            std::sync::Arc::new(egui::FontData::from_static(data)),
        );
        for fam in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            fonts.families.entry(fam).or_default().push("cjk".into());
        }
        // a bold family for big headings (the sign-in screen): Apple SD
        // Gothic Neo's Bold face (from the same file), with the usual fonts
        // after it
        if p.ends_with("AppleSDGothicNeo.ttc") {
            let b = data;
            let mut bold = egui::FontData::from_static(b);
            bold.index = bold_face(b);
            fonts
                .font_data
                .insert("cjk-bold".into(), std::sync::Arc::new(bold));
            let mut list = vec!["cjk-bold".to_string()];
            list.extend(
                fonts
                    .families
                    .get(&egui::FontFamily::Proportional)
                    .cloned()
                    .unwrap_or_default(),
            );
            fonts
                .families
                .insert(egui::FontFamily::Name(BOLD_FAMILY.into()), list);
        }
        break;
    }
    line_up_baselines(&mut fonts);
    add_windows_bold(&mut fonts);
    // The web app's text font is Pretendard, which lacks the small triangles
    // and box lines the app draws in menus and tables (a Mac's system font
    // has them): they come from the built-in monospace font, tried last.
    if cfg!(target_arch = "wasm32") {
        for list in fonts.families.values_mut() {
            if !list.iter().any(|f| f == "Hack") {
                list.push("Hack".into());
            }
        }
    }
    ctx.set_fonts(fonts);
    // egui draws glyphs in one color; emoji get color pictures over them
    crate::emoji::install(ctx);
}

/// The bold family on Windows, where bold text and headings came out in the
/// regular weight: Segoe UI Bold for Latin and Malgun Gothic Bold for
/// Korean (their own files), with the usual fonts after them. Does nothing
/// where those files aren't there or a bold family is already set (macOS).
fn add_windows_bold(fonts: &mut egui::FontDefinitions) {
    let family = egui::FontFamily::Name(BOLD_FAMILY.into());
    if fonts.families.contains_key(&family) {
        return;
    }
    let mut list: Vec<String> = Vec::new();
    // the first one found sets the line; the next is moved onto its baseline
    // (as `line_up_baselines` does for the regular fonts)
    let mut base: Option<f32> = None;
    for (name, path) in [
        ("system-ui-bold", "C:\\Windows\\Fonts\\segoeuib.ttf"),
        ("cjk-bold", "C:\\Windows\\Fonts\\malgunbd.ttf"),
        // the web app's one font has both Latin and Korean
        ("web-bold", "web/Pretendard-Bold.otf"),
    ] {
        let Some(bytes) = font_file(path) else {
            continue;
        };
        let mut data = egui::FontData::from_static(bytes);
        match (base, ascent_share(&data)) {
            (None, own) => base = own,
            (Some(b), Some(own)) if (b - own).abs() >= 0.005 => {
                data.tweak.baseline_offset_factor = b - own;
            }
            _ => {}
        }
        fonts
            .font_data
            .insert(name.into(), std::sync::Arc::new(data));
        list.push(name.into());
    }
    if list.is_empty() {
        return;
    }
    list.extend(
        fonts
            .families
            .get(&egui::FontFamily::Proportional)
            .cloned()
            .unwrap_or_default(),
    );
    fonts.families.insert(family, list);
}

/// A font file's bytes for the rest of the run, mapped into memory rather
/// than read: the system loads only the parts glyphs are drawn from (the
/// Korean font is 55 MB, the system font 8 MB) and can drop them again,
/// and egui borrows the bytes instead of copying them each time it makes
/// its fonts again (it copies font data it owns). Mapped once per file.
#[cfg(target_arch = "wasm32")]
fn font_file(_path: &str) -> Option<&'static [u8]> {
    // (a browser page can't read the system's font files: web.rs brings
    // the fonts it uses)
    crate::web::font(_path)
}

#[cfg(not(target_arch = "wasm32"))]
fn font_file(path: &str) -> Option<&'static [u8]> {
    static MAPPED: std::sync::Mutex<std::collections::BTreeMap<String, &'static [u8]>> =
        std::sync::Mutex::new(std::collections::BTreeMap::new());
    let mut mapped = MAPPED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(b) = mapped.get(path) {
        return Some(b);
    }
    let file = wb_fs::File::open(path).ok()?;
    // SAFETY: these are the system's own font files, which nothing changes
    // while the app runs (on macOS they're on the read-only system volume);
    // the mapping is kept, never unmapped
    let map = unsafe { memmap2::Mmap::map(&file) }.ok()?;
    if map.is_empty() {
        return None;
    }
    let bytes: &'static [u8] = Box::leak(Box::new(map));
    mapped.insert(path.to_string(), bytes);
    Some(bytes)
}

/// The Bold face in a font collection: Apple SD Gothic Neo keeps it at 6 on
/// macOS and at 9 on iPad, after the weights' other faces.
pub(crate) fn bold_face(collection: &[u8]) -> u32 {
    (0..ttf_parser::fonts_in_collection(collection).unwrap_or(1))
        .find(|&i| {
            ttf_parser::Face::parse(collection, i)
                .is_ok_and(|f| f.weight() == ttf_parser::Weight::Bold)
        })
        .unwrap_or(0)
}

/// The share of a font's line that sits above its baseline, as egui lays
/// it out (ab_glyph scales the ascent-to-descent span to the font size).
fn ascent_share(data: &egui::FontData) -> Option<f32> {
    use ab_glyph::Font;
    let f = ab_glyph::FontRef::try_from_slice_and_index(&data.font, data.index).ok()?;
    let (a, d) = (f.ascent_unscaled(), f.descent_unscaled());
    (a > d).then(|| a / (a - d))
}

/// egui draws each fallback font from its own ascent, so a fallback whose
/// ascent takes a smaller share of its line than the first font's sits
/// higher: Korean in Apple SD Gothic Neo floated about 1pt above Latin in
/// SF ("Yongsu에도 보내기"). Each fallback the app adds (the system font,
/// the Korean font) gets a copy per family moved onto the first font's
/// baseline. egui's own emoji fonts keep their tweaks.
fn line_up_baselines(fonts: &mut egui::FontDefinitions) {
    for fam in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        let Some(list) = fonts.families.get(&fam).cloned() else {
            continue;
        };
        let Some(first) = list.first().and_then(|n| fonts.font_data.get(n)) else {
            continue;
        };
        let Some(base) = ascent_share(first) else {
            continue;
        };
        let mut moved = list.clone();
        for (i, name) in list.iter().enumerate().skip(1) {
            if name != "system-ui" && name != "cjk" {
                continue;
            }
            let Some(data) = fonts.font_data.get(name) else {
                continue;
            };
            let Some(own) = ascent_share(data) else {
                continue;
            };
            if (base - own).abs() < 0.005 {
                continue;
            }
            let mut copy = (**data).clone();
            copy.tweak.baseline_offset_factor = base - own;
            let copy_name = format!("{name}@{fam:?}");
            fonts
                .font_data
                .insert(copy_name.clone(), std::sync::Arc::new(copy));
            moved[i] = copy_name;
        }
        fonts.families.insert(fam, moved);
    }
}

/// The bold font family `setup_fonts` adds when the system has one.
pub(crate) const BOLD_FAMILY: &str = "bold";

/// A bold font of `size` where there is one, else the usual font.
pub(crate) fn bold_font(ctx: &egui::Context, size: f32) -> FontId {
    let fam = egui::FontFamily::Name(BOLD_FAMILY.into());
    if ctx.fonts(|f| f.families().contains(&fam)) {
        FontId::new(size, fam)
    } else {
        FontId::proportional(size)
    }
}

#[allow(dead_code)]
fn _unused(_: HashMap<u8, u8>) {}

/// Where a day's number sits in a calendar cell (its left edge and middle),
/// with the weekday names over the columns starting at the same x.
const DAY_NUM: egui::Vec2 = egui::vec2(10.0, 13.0);
