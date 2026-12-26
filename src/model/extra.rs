// What `Data::extra` holds: reminders, goals, forms, whiteboards, meetings,
// trash, custom fields, automations, templates, dashboards and settings.

use super::*;

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Reminder {
    pub id: u64,
    pub text: String,
    pub due_ts: i64,
    pub done: bool,
    pub owner: u64,
    /// The task it is about ("Remind me" on a task).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<u64>,
    /// The message it is about: (channel, message).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<(u64, u64)>,
    /// The due notice was shown.
    #[serde(default)]
    pub alerted: bool,
}

/// A goal's number as it was saved, 0 when it was saved as null: infinity
/// (typed as "inf" or "1e999" before goal numbers were kept finite) is
/// written as null, and a file or a teammate's copy with one in it couldn't
/// be read at all.
fn goal_num<'de, D: serde::Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
    Ok(Option::<f64>::deserialize(d)?.unwrap_or(0.0))
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub enum TargetKind {
    Number {
        #[serde(deserialize_with = "goal_num")]
        start: f64,
        #[serde(deserialize_with = "goal_num")]
        target: f64,
        #[serde(deserialize_with = "goal_num")]
        current: f64,
        unit: String,
    },
    TrueFalse {
        done: bool,
    },
    Tasks {
        ids: Vec<u64>,
    },
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct GoalTarget {
    /// So two people changing different targets at once both keep theirs
    /// (`wb_sync::fill_goal_ids`, `Data::fix_goal_ids`); 0 until given one,
    /// and then left out of the file.
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub id: u64,
    pub name: String,
    pub kind: TargetKind,
}

fn is_zero_u64(n: &u64) -> bool {
    *n == 0
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Goal {
    pub id: u64,
    pub name: String,
    pub color: [u8; 3],
    pub due: Option<NaiveDate>,
    pub owner: u64,
    pub targets: Vec<GoalTarget>,
    /// When it started: progress is compared with how much of start..due
    /// has gone by (`Goal::pace`). None on goals from before it was kept;
    /// set once and changed, never cleared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<NaiveDate>,
    /// The day it reached 100%; None again if it drops back. Always
    /// written (null too) so an older copy's day isn't filled back in.
    #[serde(default)]
    pub done_on: Option<NaiveDate>,
    /// The highest milestone (25, 50, 75 or 100) it is at now. Dropping
    /// back (a target undone) lowers it and takes the milestones above off
    /// the history; crossing again records them anew. People are told of a
    /// milestone only once (notify's keys), however often it is crossed.
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    pub reached: u8,
    /// What happened to it, oldest first (the last `GOAL_LOG_KEEP`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub log: Vec<GoalEvent>,
    /// Its progress (percent) at the end of each day it changed, oldest
    /// first (the last `GOAL_DAYS_KEEP`): for "up N points since last week".
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub days: Vec<(NaiveDate, u8)>,
}

pub const GOAL_LOG_KEEP: usize = 100;
pub const GOAL_DAYS_KEEP: usize = 60;

fn is_zero_u8(n: &u8) -> bool {
    *n == 0
}

/// One line of a goal's history.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct GoalEvent {
    /// So lines two people add at once are both kept, as a target's id.
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub id: u64,
    pub ts: i64,
    /// Who did it; 0 when the app noticed it (a milestone reached through
    /// tasks closed elsewhere).
    pub who: u64,
    pub what: GoalChange,
    /// The goal's progress afterwards, 0-100.
    pub pct: u8,
}

/// What a `GoalEvent` records. Target names are as they were then.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum GoalChange {
    Created,
    /// A goal from before history was kept, first seen by this version.
    Tracked,
    Number {
        target: String,
        #[serde(deserialize_with = "goal_num")]
        from: f64,
        #[serde(deserialize_with = "goal_num")]
        to: f64,
        unit: String,
    },
    Done {
        target: String,
        done: bool,
    },
    Task {
        target: String,
        task: String,
        done: bool,
    },
    Milestone(u8),
}

/// Where a goal stands against the time it has had.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pace {
    /// At or ahead of where it should be by now.
    OnTrack,
    /// A little behind.
    Behind,
    /// Far behind.
    AtRisk,
    Done,
}

impl Goal {
    /// The target with id `id`, wherever it is now in the list.
    pub fn target(&self, id: u64) -> Option<&GoalTarget> {
        self.targets.iter().find(|t| t.id == id)
    }

    pub fn target_mut(&mut self, id: u64) -> Option<&mut GoalTarget> {
        self.targets.iter_mut().find(|t| t.id == id)
    }

    /// The share of start..due gone by on `day`, 0-1; None without both days.
    pub fn time_used(&self, day: NaiveDate) -> Option<f32> {
        let (s, d) = (self.start?, self.due?);
        let total = (d - s).num_days();
        if total <= 0 {
            // due the day it starts (or before): no time to share out, all
            // of it used once the due day comes and none before
            return Some(if day >= d { 1.0 } else { 0.0 });
        }
        Some(((day - s).num_days() as f32 / total as f32).clamp(0.0, 1.0))
    }

    /// `progress` (0-1) against the time used on `day`. None when it can't be
    /// told (no start or due) and it isn't done.
    pub fn pace(&self, progress: f32, day: NaiveDate) -> Option<Pace> {
        if progress >= 1.0 {
            return Some(Pace::Done);
        }
        let used = self.time_used(day)?;
        // the first tenth of the time is too early to call anything late
        let gap = used - progress;
        Some(if used < 0.1 || gap <= 0.05 {
            Pace::OnTrack
        } else if gap <= 0.25 {
            Pace::Behind
        } else {
            Pace::AtRisk
        })
    }

    /// The progress (percent) it had at the end of `day`: the last day kept
    /// on or before it.
    pub fn pct_on(&self, day: NaiveDate) -> Option<u8> {
        self.days.iter().rev().find(|(d, _)| *d <= day).map(|x| x.1)
    }

    /// Adds a line to the history, dropping the oldest past the limit.
    pub fn record(&mut self, ev: GoalEvent) {
        self.log.push(ev);
        if self.log.len() > GOAL_LOG_KEEP {
            let extra = self.log.len() - GOAL_LOG_KEEP;
            self.log.drain(..extra);
        }
    }

    /// The day the milestone `m` was reached, from the history.
    pub fn milestone_day(&self, m: u8) -> Option<i64> {
        self.log
            .iter()
            .rev()
            .find(|e| e.what == GoalChange::Milestone(m))
            .map(|e| e.ts)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct FormField {
    pub label: String,
    /// name, description, priority, due, assignee or text; dropdown, number,
    /// email and checkbox answers are added to the description too
    pub map: String,
    /// The form can't be submitted without an answer.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
    /// Choices of a dropdown question.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Form {
    pub id: u64,
    pub name: String,
    pub list_id: u64,
    pub description: String,
    pub fields: Vec<FormField>,
    /// Who made it; 0 for forms from before this was recorded (left out of
    /// the file then, like the other fields added later).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub owner: u64,
    /// The line icon on the form's tile ("settings", "smile"); empty on
    /// forms from before tiles had icons, which show the forms icon. Once
    /// set it is only ever changed to another icon, never emptied, so the
    /// team merge needs no default rule for it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub icon: String,
    /// The tile's colour by name ("blue", "teal", see `FORM_COLORS` in the
    /// app); empty on older forms, which take one from their id. Like `icon`
    /// it never goes back to empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub color: String,
    /// When the form was last changed (seconds); 0 on older forms.
    #[serde(default, skip_serializing_if = "is_zero_ts")]
    pub updated: i64,
}

fn is_zero_ts(n: &i64) -> bool {
    *n == 0
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct WbStroke {
    /// So strokes merge one by one (`wb_sync::fill_board_ids`); 0 until
    /// `Data::fix_activity_ids` gives it one.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub id: u64,
    pub color: [u8; 3],
    pub width: f32,
    pub points: Vec<[f32; 2]>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Sticky {
    /// As `WbStroke::id`.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub id: u64,
    pub pos: [f32; 2],
    pub text: String,
    pub color: [u8; 3],
    /// Width and height on the board, set by dragging its corner; 0,0 on
    /// notes never resized (and from older apps), which are `Sticky::SIZE`.
    #[serde(default, skip_serializing_if = "is_no_size")]
    pub size: [f32; 2],
}

impl Sticky {
    /// A note's size until it is resized.
    pub const SIZE: [f32; 2] = [160.0, 120.0];

    /// Its width and height on the board.
    pub fn wh(&self) -> [f32; 2] {
        if is_no_size(&self.size) {
            Self::SIZE
        } else {
            self.size
        }
    }
}

fn is_no_size(s: &[f32; 2]) -> bool {
    s[0] <= 0.0 || s[1] <= 0.0
}

/// A box, diamond, circle or label on a whiteboard: what the templates lay
/// out and the Shape tool puts down. Lines (`WbLine`) can be tied to it.
///
/// Shapes and lines merge one by one like strokes and notes, by id. An app
/// from before them reads the board without the two lists, but it
/// fingerprints the copy it writes, so it doesn't note them as deleted;
/// apps older than that are refused by the server (`wb_net::OLDEST_SYNC`).
/// The server test `whiteboard_shapes_survive_an_app_that_does_not_know_them`
/// checks it.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct WbShape {
    /// As `WbStroke::id`; every shape is made with one, and lines name the
    /// shapes they are tied to by it.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub id: u64,
    /// "rect", "pill", "diamond", "ellipse", "text" (a label with no
    /// outline), "table" (a database table: `text`'s first line is its
    /// name, each line after it a column, see `wb_erd`) or "image" (a
    /// picture, `file`). Anything else is
    /// drawn as "rect", so an older app shows a table as a box of its lines.
    pub kind: String,
    /// Top left corner on the board.
    pub pos: [f32; 2],
    pub size: [f32; 2],
    #[serde(default)]
    pub text: String,
    /// The outline's colour.
    pub color: [u8; 3],
    /// Tinted inside with its colour (else the page colour).
    #[serde(default, skip_serializing_if = "is_false")]
    pub filled: bool,
    /// How its words line up: "left" or "right"; empty is the middle.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub align: String,
    /// An "image" shape's picture: the sha256 of the file (as
    /// `Attachment::file`), fetched and cached like a chat picture. `text`
    /// holds the file's name, so an app from before pictures on boards
    /// draws a box with the name in it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub file: String,
}

/// What a whiteboard shape is drawn as. The file keeps `WbShape::kind` as
/// its string; this is that string read once for drawing and placing text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShapeKind {
    #[default]
    Rect,
    Pill,
    Diamond,
    Ellipse,
    /// A label with no outline.
    Text,
    /// A database table: a name over a row for each column.
    Table,
    /// A picture (or a PDF page) put on the board: `WbShape::file`.
    Image,
}

impl ShapeKind {
    /// The kind a saved string names; anything else (a kind from a newer
    /// app, say) is drawn as a rectangle.
    pub fn of(kind: &str) -> ShapeKind {
        match kind {
            "pill" => ShapeKind::Pill,
            "diamond" => ShapeKind::Diamond,
            "ellipse" => ShapeKind::Ellipse,
            "text" => ShapeKind::Text,
            "table" => ShapeKind::Table,
            "image" => ShapeKind::Image,
            _ => ShapeKind::Rect,
        }
    }

    /// The string saved for it.
    pub fn key(self) -> &'static str {
        match self {
            ShapeKind::Rect => "rect",
            ShapeKind::Pill => "pill",
            ShapeKind::Diamond => "diamond",
            ShapeKind::Ellipse => "ellipse",
            ShapeKind::Text => "text",
            ShapeKind::Table => "table",
            ShapeKind::Image => "image",
        }
    }
}

impl WbShape {
    pub fn shape_kind(&self) -> ShapeKind {
        ShapeKind::of(&self.kind)
    }
}

/// A line on a whiteboard. Each end is tied to a shape (`from`, `to`: it
/// follows the shape when it moves) or, with 0, sits at `a` / `b`.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct WbLine {
    /// As `WbStroke::id`; every line is made with one.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub id: u64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub from: u64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub to: u64,
    /// Where each end is when it is not tied to a shape (or the shape is gone).
    pub a: [f32; 2],
    pub b: [f32; 2],
    pub color: [u8; 3],
    /// Goes across and down in right angles (an org chart) instead of straight.
    #[serde(default, skip_serializing_if = "is_false")]
    pub elbow: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub dashed: bool,
    /// An arrow head at the `b` end.
    #[serde(default, skip_serializing_if = "is_false")]
    pub arrow: bool,
    /// The column row of a table each end is tied to (1 = its first
    /// column; 0 = the shape as a whole, as for any other shape).
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub from_row: u32,
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub to_row: u32,
    /// What the `a` end and the `b` end look like (`wb_erd::ENDS`: "arrow",
    /// or a crow's foot such as "one" or "many"); empty is a plain end, or
    /// at `b` an arrow head when `arrow` is set (what older apps draw).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub start: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub end: String,
    /// Words written on the line, at its middle.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
}

fn is_zero_u32(n: &u32) -> bool {
    *n == 0
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// The most a whiteboard comment or reply can say, in characters.
pub const WB_COMMENT_MAX: usize = 30;

/// A comment pinned to a spot on a whiteboard (the Comment tool), shown as
/// its author's face there. Teammates react to it and reply under it.
/// Comments, their replies and their reactions merge one by one like any
/// other item with an id: two people replying at once both keep theirs.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct WbComment {
    pub id: u64,
    pub author: u64,
    /// The spot on the board it points at: the pin's bottom left corner.
    pub pos: [f32; 2],
    /// At most `WB_COMMENT_MAX` characters.
    pub text: String,
    /// When it was written (seconds).
    pub ts: i64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reactions: Vec<Reaction>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub replies: Vec<WbReply>,
}

/// A reply under a whiteboard comment.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct WbReply {
    pub id: u64,
    pub author: u64,
    /// At most `WB_COMMENT_MAX` characters.
    pub text: String,
    pub ts: i64,
}

/// `text` cut to what a whiteboard comment can say.
pub fn wb_comment_text(text: &str) -> String {
    text.trim().chars().take(WB_COMMENT_MAX).collect()
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Whiteboard {
    pub id: u64,
    pub name: String,
    pub strokes: Vec<WbStroke>,
    pub notes: Vec<Sticky>,
    /// Who made it; 0 for whiteboards from before this was recorded.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub owner: u64,
    /// Boxes, diamonds, circles and labels; older boards have none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shapes: Vec<WbShape>,
    /// Lines between shapes (or loose); older boards have none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lines: Vec<WbLine>,
    /// Comments pinned to spots on it; older boards have none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub comments: Vec<WbComment>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Meeting {
    pub id: u64,
    pub title: String,
    pub date: NaiveDate,
    pub time: String,
    pub attendees: Vec<u64>,
    pub agenda: String,
    pub notes: String,
    // The fields below came later. Each is left out of the file until it is
    // first set and stays there from then on (0, "" or an empty list once
    // taken back), as a doc's `folder` does: a missing one is one an older
    // app doesn't know, never a removal.
    /// The conversation its huddle is held in: notes the server writes from
    /// a recording there on the meeting's day go in `docs`
    /// (server/src/notes.rs). 0: none any more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<u64>,
    /// Docs that go with it (its meeting notes). A private one shows only
    /// to who can open it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub docs: Option<Vec<u64>>,
    /// How it repeats ("daily", "weekly", "monthly", "yearly"; "": not).
    /// Only the latest meeting of a series has it: it goes on to the next
    /// one when that is made (`roll_meetings`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recur: Option<String>,
    /// The day of the month a monthly or yearly one keeps (`next_recur`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recur_day: Option<u32>,
    /// The first meeting of the series it is in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub series: Option<u64>,
    /// The tasks made from its action items.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tasks: Option<Vec<u64>>,
}

impl Meeting {
    /// How it repeats, None when it doesn't.
    pub fn repeats(&self) -> Option<&str> {
        self.recur.as_deref().filter(|r| !r.is_empty())
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct TrashItem {
    pub id: u64,
    pub kind: String,
    pub title: String,
    pub deleted: i64,
    pub payload: String,
}

/// What a deleted list keeps in Trash: the whole list with its settings, where
/// it sat (space and folder) and its tasks. Older entries were saved as a
/// `(space id, list, tasks)` tuple; `parse` reads both.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ListTrash {
    pub space: u64,
    #[serde(default)]
    pub folder: Option<u64>,
    pub list: ListItem,
    #[serde(default)]
    pub tasks: Vec<Task>,
    /// The statuses of the space it was in, so its tasks keep theirs (or the
    /// nearest one) when it comes back into another space. Empty in older entries.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub statuses: Vec<Status>,
}

impl ListTrash {
    pub fn parse(payload: &str) -> Option<ListTrash> {
        if let Ok(t) = serde_json::from_str::<ListTrash>(payload) {
            return Some(t);
        }
        let (space, list, tasks) =
            serde_json::from_str::<(u64, ListItem, Vec<Task>)>(payload).ok()?;
        Some(ListTrash {
            space,
            folder: None,
            list,
            tasks,
            statuses: vec![],
        })
    }
}

/// What a deleted space keeps in Trash (kind "Space"): the space itself with
/// its name, colour, icon, statuses and folders, its lists taken out. Each
/// list went to Trash on its own; `lists` are those entries' ids, restored
/// with the space while they are still there.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct SpaceTrash {
    pub space: Space,
    #[serde(default)]
    pub lists: Vec<u64>,
}

/// What a deleted folder keeps in Trash (kind "Folder"), like `SpaceTrash`.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct FolderTrash {
    pub space: u64,
    pub folder: Folder,
    #[serde(default)]
    pub lists: Vec<u64>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct CustomField {
    pub id: u64,
    pub name: String,
    /// text, number, dropdown, checkbox or date
    pub kind: String,
    pub options: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Automation {
    pub id: u64,
    pub enabled: bool,
    /// When a task's status changes to this status...
    pub trigger_status: String,
    /// ...then: assign, priority, comment or move. For a workflow (`trigger`
    /// "message"): post (a message in `target`), reply (in its thread) or
    /// task (made in the List `value`).
    pub action: String,
    pub value: String,
    /// The List or Space (by id; ids are unique across both) it runs in;
    /// None runs it everywhere.
    pub list: Option<u64>,
    /// What starts it: "" for a task's status (`trigger_status`), or
    /// "message" (a workflow): a message posted in `channel`, with
    /// `keyword` in it when set (app/workflows.rs). Older apps never match
    /// a workflow, since its `trigger_status` is empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub trigger: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<u64>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub keyword: String,
    /// Where a workflow posts ("post").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<u64>,
}

/// A team template (Template Center). The fields from before `kind` was
/// kept describe a task; older apps read every template as one, so a List or
/// Doc template there makes a task named `task_name` with `description`.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct TaskTemplate {
    pub id: u64,
    pub name: String,
    /// The name of what it makes (task name, List name or Doc title).
    pub task_name: String,
    /// The task's description, or a Doc template's text.
    pub description: String,
    pub checklist: Vec<String>,
    pub tags: Vec<String>,
    #[serde(deserialize_with = "known_priority")]
    pub priority: u8,
    /// What it makes: "" a task, "list" a List with statuses and tasks, "doc" a Doc.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub kind: String,
    /// List templates: the statuses its Space uses.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub statuses: Vec<Status>,
    /// List templates: the tasks it starts with. No ids on purpose (see
    /// `Attachment`): the template is one item to wb-sync.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tasks: Vec<TemplateTask>,
}

/// A task a List template starts with.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct TemplateTask {
    pub name: String,
    /// The status by name; one the Space lacks becomes its first status.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub status: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checklist: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, deserialize_with = "known_priority")]
    pub priority: u8,
}

/// One of my categories of channels in the sidebar (`Extra::channel_groups`).
/// A channel is in one category at most; the ones in none show first, right
/// under the Channels heading. Inside a category channels keep the team's
/// order (`Data::channels_in_order`).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct ChannelGroup {
    pub id: u64,
    pub name: String,
    #[serde(default)]
    pub channels: Vec<u64>,
    /// Folded shut by clicking its name.
    #[serde(default)]
    pub folded: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Bookmark {
    pub id: u64,
    pub title: String,
    pub url: String,
    /// Only on this computer: bookmarks someone had before bookmarks were
    /// shared with the team stay theirs (`wb_sync::shareable` leaves them
    /// out). New ones are shared.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub personal: bool,
    /// The conversation it was added in: it shows as a shortcut over that
    /// conversation's messages (and goes only to the people who see it,
    /// `wb_sync::hidden_from`). None: the workspace's, on the Overview.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<u64>,
}

/// A conversation on the AI page. It stays on this computer (`personal`,
/// left out of the copy teammates get by `wb_sync::shareable`) until the
/// person who asked shares it; then everyone in the workspace can read it.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct AiChat {
    pub id: u64,
    /// the first question, shortened
    pub title: String,
    /// who asked the questions
    pub by: u64,
    pub created: i64,
    /// the answered questions, oldest first
    #[serde(default)]
    pub turns: Vec<AiChatTurn>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub personal: bool,
}

/// One answered question of an `AiChat`.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct AiChatTurn {
    pub id: u64,
    pub question: String,
    pub answer: String,
    pub ts: i64,
}

/// A skill: an instruction for the AI saved with a name, for the whole
/// workspace to run (the Skills page asks it on the AI page). Anyone can
/// add one; who made it, and the workspace's owners and admins, change or
/// delete it.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct AiSkill {
    pub id: u64,
    pub name: String,
    /// what is asked when it runs
    pub prompt: String,
    /// who made it
    pub by: u64,
    pub created: i64,
}

/// A folder of the Docs sidebar, shared with the whole workspace: the top
/// level docs filed in it (`Doc::folder`) are listed under it. Anyone who
/// may make docs adds, renames or deletes one; deleting it sends it to
/// Trash and leaves its docs where they were, out of any folder until it
/// is restored.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct DocFolder {
    pub id: u64,
    pub name: String,
    /// who made it
    #[serde(default)]
    pub by: u64,
    #[serde(default)]
    pub created: i64,
    /// Where it sits in the Docs sidebar once someone dragged a folder there
    /// (see `App::doc_folders_in_order`). Left out until then; once set it
    /// stays, so it needs no wb-sync default rule.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rank: Option<f64>,
}

impl AiChat {
    /// When it was last asked something (for the newest-first order).
    pub fn last_ts(&self) -> i64 {
        self.turns.last().map_or(self.created, |t| t.ts)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Dashboard {
    pub id: u64,
    pub name: String,
    pub space: Option<u64>,
    /// Who made it; 0 for dashboards from before this was recorded.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub owner: u64,
    /// Which cards it shows: "simple", "time", "project", or "" for all of them.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub private: bool,
    /// The cards in order, once customised; None shows the set `kind` picks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cards: Option<Vec<DashCard>>,
}

/// One card on a dashboard. No `id` on purpose (see `Attachment`): the
/// whole list is one field, so reordering merges as a single change.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct DashCard {
    /// stats, status, priority, workload, time or overdue
    pub kind: String,
    /// Shown instead of the kind's own title when set.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct ClickApps {
    pub priorities: bool,
    pub tags: bool,
    pub time_tracking: bool,
    pub time_estimates: bool,
    pub custom_fields: bool,
    pub multiple_assignees: bool,
}

impl Default for ClickApps {
    fn default() -> Self {
        Self {
            priorities: true,
            tags: true,
            time_tracking: true,
            time_estimates: true,
            custom_fields: true,
            multiple_assignees: true,
        }
    }
}

/// Each person's own notification choices (not shared with the team: only
/// `wb_sync::SHARED` paths are). The first five decide what shows in the
/// Inbox; mentions, assignments, comments and reminders also get a desktop
/// notification when that is on. The rest are desktop notifications only.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct NotifySettings {
    pub comments: bool,
    pub mentions: bool,
    pub reminders: bool,
    pub chat: bool,
    pub assigned: bool,
    /// Banners in Notification Center (when the app is not in front).
    pub desktop: bool,
    pub sound: bool,
    /// The number on the Dock icon: Inbox plus unread direct messages.
    pub dock_badge: bool,
    pub direct: bool,
    /// Replies in threads I started or wrote in.
    pub replies: bool,
    pub huddles: bool,
    /// Reactions to my messages.
    pub reactions: bool,
    /// Someone else changes the status, due date or priority of my tasks,
    /// or takes me off one.
    pub task_changes: bool,
    /// Once a day at `due_time`: my tasks due today and overdue.
    pub due: bool,
    /// "HH:MM"
    pub due_time: String,
    pub meetings: bool,
    pub meeting_minutes: u32,
    /// My goals due tomorrow and today.
    pub goals: bool,
    /// My goals passing 25, 50, 75 and 100%.
    pub goal_milestones: bool,
    /// My goals falling far behind their time.
    pub goal_risk: bool,
    /// Someone joins the workspace (owners and admins).
    pub team: bool,
    /// A form I made gets an answer.
    pub forms: bool,
    /// The team server connection drops for a while, and comes back.
    pub connection: bool,
    /// Channel messages: "all", "mentions" or "nothing".
    pub channel_default: String,
    /// Channels set apart from `channel_default`.
    pub channel_modes: Vec<(u64, String)>,
    /// Words to be told about in channels set to "Only @mentions" (and in
    /// threads), separated by commas, like a mention ("deploy, 배포").
    pub keywords: String,
    /// "Pause notifications on a schedule": every week on `quiet_days`, no
    /// banners, sounds or pushes from `quiet_from` to `quiet_to` ("HH:MM";
    /// a span that ends before it starts runs past midnight), as "Mute
    /// notifications" does by hand; the unread counts still show.
    pub quiet: bool,
    pub quiet_from: String,
    pub quiet_to: String,
    /// The days a span starts on: bit 0 Monday ... bit 6 Sunday.
    pub quiet_days: u8,
    /// Notices on the clock (due tasks, meetings, goals) already given, so a
    /// restart doesn't repeat them. Newest last, kept short.
    pub fired: Vec<String>,
    /// Notices on the clock handed to macOS to show at their time (key,
    /// when), so they show while the app is quit too; one whose time has
    /// come was shown by macOS and isn't told again (src/app/notify.rs).
    /// Stays on this computer.
    pub scheduled: Vec<(String, i64)>,
}

impl Default for NotifySettings {
    fn default() -> Self {
        Self {
            comments: true,
            mentions: true,
            reminders: true,
            chat: true,
            assigned: true,
            desktop: true,
            sound: true,
            dock_badge: true,
            direct: true,
            replies: true,
            huddles: true,
            reactions: false,
            task_changes: true,
            due: true,
            due_time: "09:00".into(),
            meetings: true,
            meeting_minutes: 10,
            goals: true,
            goal_milestones: true,
            goal_risk: true,
            team: true,
            forms: true,
            connection: true,
            channel_default: "mentions".into(),
            channel_modes: vec![],
            keywords: String::new(),
            quiet: false,
            quiet_from: "09:00".into(),
            quiet_to: "18:00".into(),
            quiet_days: 0b001_1111,
            fired: vec![],
            scheduled: vec![],
        }
    }
}

impl NotifySettings {
    /// Every kind on and every channel loud: for telling what exists at all.
    pub fn everything() -> Self {
        Self {
            comments: true,
            mentions: true,
            reminders: true,
            chat: true,
            assigned: true,
            direct: true,
            replies: true,
            huddles: true,
            reactions: true,
            task_changes: true,
            team: true,
            forms: true,
            channel_default: "all".into(),
            ..Self::default()
        }
    }

    /// The quiet hours as the server takes them, on a clock `utc_offset`
    /// seconds ahead of UTC. None when the schedule is off or its times
    /// can't be read.
    pub fn quiet_hours(&self, utc_offset: i32) -> Option<wb_net::QuietHours> {
        use chrono::Timelike;
        if !self.quiet {
            return None;
        }
        let minutes = |s: &str| parse_time_of_day(s).map(|t| t.hour() * 60 + t.minute());
        Some(wb_net::QuietHours {
            from: minutes(&self.quiet_from)?,
            to: minutes(&self.quiet_to)?,
            days: self.quiet_days,
            utc_offset,
        })
    }

    /// Whether `ts` (seconds) falls in the quiet hours on this computer's clock.
    pub fn quiet_at(&self, ts: i64) -> bool {
        use chrono::{Datelike, Offset, TimeZone, Timelike};
        let Some(local) = chrono::Local.timestamp_opt(ts, 0).single() else {
            return false;
        };
        let offset = local.offset().fix().local_minus_utc();
        self.quiet_hours(offset).is_some_and(|q| {
            q.covers_local(
                local.weekday().num_days_from_monday(),
                local.hour() * 60 + local.minute(),
            )
        })
    }

    /// "all", "mentions" or "nothing" for a channel.
    pub fn channel_mode(&self, id: u64) -> &str {
        self.channel_modes
            .iter()
            .find(|(c, _)| *c == id)
            .map(|(_, m)| m.as_str())
            .unwrap_or(&self.channel_default)
    }

    /// `keywords` one by one, trimmed, blanks left out.
    pub fn keyword_list(&self) -> Vec<String> {
        self.keywords
            .split([',', '\n'])
            .map(|k| k.trim().to_string())
            .filter(|k| !k.is_empty())
            .collect()
    }

    pub fn set_channel_mode(&mut self, id: u64, mode: &str) {
        self.channel_modes.retain(|(c, _)| *c != id);
        if mode != self.channel_default {
            self.channel_modes.push((id, mode.to_string()));
        }
    }

    /// A direct message muted (/mute in it): nothing about it is told.
    /// Kept as its own "nothing" in `channel_modes` whatever the default for
    /// channels, which isn't a direct message's (they tell every message),
    /// so the server and the iPhone app see it as they see channels'.
    pub fn dm_muted(&self, id: u64) -> bool {
        self.channel_modes
            .iter()
            .any(|(c, m)| *c == id && m == "nothing")
    }

    pub fn set_dm_muted(&mut self, id: u64, muted: bool) {
        self.channel_modes.retain(|(c, _)| *c != id);
        if muted {
            self.channel_modes.push((id, "nothing".into()));
        }
    }
}

/// Everything added after the first version, kept together so older saved
/// files still load.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Extra {
    pub reminders: Vec<Reminder>,
    pub goals: Vec<Goal>,
    pub forms: Vec<Form>,
    pub whiteboards: Vec<Whiteboard>,
    pub meetings: Vec<Meeting>,
    pub trash: Vec<TrashItem>,
    pub fields: Vec<CustomField>,
    pub automations: Vec<Automation>,
    pub templates: Vec<TaskTemplate>,
    pub bookmarks: Vec<Bookmark>,
    /// Bookmarks here are shared with the team; false in files from before
    /// they were, whose bookmarks then stay personal
    /// (`Data::keep_old_bookmarks_personal`).
    #[serde(default)]
    pub bookmarks_shared: bool,
    /// AI page conversations: mine go only to my own devices (`sync::mine`)
    /// until I share one (`AiChat::personal`); shared ones are everyone's
    /// to read.
    /// Written even when empty, like the other shared lists, so a merge
    /// that fills in the list finds nothing new.
    #[serde(default)]
    pub ai_chats: Vec<AiChat>,
    /// Saved AI instructions (the Skills page), shared with the team.
    #[serde(default)]
    pub ai_skills: Vec<AiSkill>,
    /// The Docs sidebar's folders, shared with the team.
    #[serde(default)]
    pub doc_folders: Vec<DocFolder>,
    pub dashboards: Vec<Dashboard>,
    pub notepad: String,
    pub apps: ClickApps,
    pub notify: NotifySettings,
    /// Personal tools pinned to the top bar.
    pub pinned_tools: Vec<String>,
    /// Apps pinned to the left rail.
    pub rail_items: Vec<String>,
    /// Sidebar items the person hid.
    pub hidden_nav: Vec<String>,
    /// Skills and Artifacts were put back in the sidebar once they worked
    /// (`Data::show_ai_pages_again`). False in files from before: their
    /// new workspaces hid both as tools needing an online service.
    #[serde(default)]
    pub ai_pages_shown: bool,
    /// Sidebar sections folded shut by clicking their heading.
    pub folded_nav: Vec<String>,
    /// My own categories of channels in the sidebar, in my order. Only
    /// mine (never in the copy others get), kept in step with my other
    /// devices (together/mine.rs).
    pub channel_groups: Vec<ChannelGroup>,
    pub hidden_views: Vec<String>,
    /// The tabs over each channel in my order, by channel id: "Channel" and
    /// view names ("List"). A channel not here has the usual row. Only mine.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub channel_tabs: std::collections::BTreeMap<u64, Vec<String>>,
    /// The kinds of messages with their own button in a conversation's
    /// header ("pinned", "files", ...); the others are in its menu. Only
    /// mine, the same for every channel and direct message.
    pub chat_header_views: Vec<String>,
    /// How the Goals page lists goals: "" cards, "list" rows.
    pub goals_view: String,
    /// Theme colour: black, purple, blue, pink, violet, indigo, orange, teal, bronze, mint.
    pub accent: String,
    /// Follow the computer's light / dark setting.
    pub auto_theme: bool,
    /// The row of recently opened tasks at the bottom of the window is hidden.
    pub hide_tray: bool,
    pub muted_until: i64,
    pub labs: Vec<String>,
    pub workspace_color: [u8; 3],
    /// The name of the workspace's own bot, which posts "Started recording"
    /// and meeting notes (`Message::workboard_bot`); empty: "Workboard"
    /// (`Data::bot_name`). Shared with the team; on a server only the
    /// owner changes it. Always written, even empty, so going back to the
    /// default reaches everyone (a shared setting left out isn't taken).
    #[serde(default)]
    pub bot_name: String,
    /// The bot's picture (a square PNG, like a profile photo); None: the
    /// app's icon. Shared and the owner's like `bot_name`; written as null
    /// when None so going back to the app's icon reaches everyone.
    #[serde(default)]
    pub bot_icon: Option<Attachment>,
    pub teams: Vec<Team>,
    pub inbox_cleared: Vec<String>,
    pub inbox_later: Vec<String>,
    /// Starred items: "doc:ID", "wb:ID", "form:ID", "dash:ID".
    pub starred: Vec<String>,
    /// Recently opened items, newest first: "task:ID", "list:ID", "doc:ID".
    pub recent: Vec<String>,
    /// Replies older than this were read.
    pub replies_seen: i64,
    /// The shared folder this workspace is kept in step through, if any.
    pub shared: Option<crate::sync::SharedCfg>,
    /// What changed when, for merging with teammates' copies.
    pub sync: crate::sync::SyncMeta,
    /// The example content earlier versions started with has been taken out
    /// (files from before this field existed read as false).
    #[serde(default)]
    pub demo_removed: bool,
    /// Space Overview cards turned off with Customize.
    #[serde(default)]
    pub hidden_cards: Vec<String>,
    /// Filters I saved under a name (my own: left out of the copy
    /// teammates get).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub saved_filters: Vec<crate::filters::SavedFilter>,
    /// Replies marked read one by one: "taskid:ts:author" or "chat:CHANNEL:MESSAGE".
    #[serde(default)]
    pub replies_read: Vec<String>,
    /// A first start: show the welcome (files from before read as false).
    #[serde(default)]
    pub welcome: bool,
    /// Direct messages I closed, with when: each stays out of my sidebar
    /// until a message newer than that arrives (only on this computer).
    #[serde(default)]
    pub closed_dms: Vec<(u64, i64)>,
    /// The messages each closed direct message had when I closed it: a new
    /// one brings it back even when its author's clock is behind.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub closed_dm_seen: std::collections::BTreeMap<u64, SeenIds>,
    /// The messages I've seen in each channel and direct message (by
    /// channel id), so a late message still counts as unread.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub chat_seen: std::collections::BTreeMap<u64, SeenIds>,
    /// Messages I started and haven't sent, by conversation and thread
    /// (only on this computer), kept when the workspace is saved so they
    /// come back after a restart; listed in Drafts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chat_drafts: Vec<ChatDraft>,
    /// Messages to post later, kept on this computer when there's no team
    /// server (one keeps them itself; see app/schedule.rs).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scheduled: Vec<wb_net::ScheduledMsg>,
    /// Tasks people added to their own timesheet with "+ Add task":
    /// [member, task] pairs.
    #[serde(default)]
    pub sheet_rows: Vec<[u64; 2]>,
    /// Rows added to one week's timesheet: [member, task, week] (the week's
    /// first day in days from the common era).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sheet_week_rows: Vec<[u64; 3]>,
    /// The Slack user ids I chose to bring in under my name ("Import under
    /// my name"): my next import starts from that for them. My own choice,
    /// left out of the copy teammates get, so it never changes their
    /// matching (`slack_map`) and their imports never change it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub slack_under_me: Vec<String>,
    /// Slack user ids an earlier version kept under my name on my shared
    /// member (`Member::slack_mine`, still read) that I since pointed
    /// somewhere else: my own, like `slack_under_me`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub slack_not_under_me: Vec<String>,
    /// Slack ids whose shared match this computer only carried over from an
    /// older version's lists (`Data::fold_legacy_slack`, or an import that
    /// kept what matching found), with nobody deciding it. If that member is
    /// deleted, the next member the older lists name still counts. My own
    /// note, never shared, so sharing and joining don't change it; a real
    /// decision in the import dialog takes the id off.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub slack_carried: Vec<String>,
    /// Slack user id -> the member an Import from Slack brings them in as,
    /// so importing again (from any teammate's computer) finds them after a
    /// rename or with no email to match by. Shared entry by entry
    /// (`sync::SHARED_MAPS`): pointing a Slack person at a member sets only
    /// their entry, and of two people setting one entry at once the later
    /// wins everywhere. Several Slack people can go to one member.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub slack_map: std::collections::BTreeMap<String, u64>,
    /// My reading state and notification choices as last agreed with my
    /// other devices through the team server (`sync::mine`), so a change
    /// made here is told from one made there. Only on this computer.
    #[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
    pub mine_sync: serde_json::Value,
    /// The team's copy as the server had sent it when this file was saved
    /// is kept beside it under this number (`App::keep_known`): the next
    /// start asks for only what changed since. Only on this computer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_known: Option<u64>,
}

impl Default for Extra {
    fn default() -> Self {
        Self {
            reminders: vec![],
            goals: vec![],
            forms: vec![],
            whiteboards: vec![],
            meetings: vec![],
            trash: vec![],
            fields: vec![],
            automations: vec![],
            templates: vec![],
            bookmarks: vec![],
            bookmarks_shared: true,
            ai_chats: vec![],
            ai_skills: vec![],
            doc_folders: vec![],
            dashboards: vec![],
            notepad: String::new(),
            apps: ClickApps::default(),
            notify: NotifySettings::default(),
            pinned_tools: vec!["create_task".into(), "clip".into(), "stt".into()],
            rail_items: vec!["Planner".into(), "AI".into(), "Teams".into()],
            hidden_nav: vec![],
            ai_pages_shown: true,
            folded_nav: vec![],
            channel_groups: vec![],
            hidden_views: vec![],
            channel_tabs: Default::default(),
            chat_header_views: vec!["pinned".into(), "files".into()],
            goals_view: String::new(),
            accent: "black".into(),
            auto_theme: false,
            hide_tray: false,
            muted_until: 0,
            labs: vec![],
            workspace_color: [48, 164, 108],
            bot_name: String::new(),
            bot_icon: None,
            teams: vec![],
            inbox_cleared: vec![],
            inbox_later: vec![],
            starred: vec![],
            recent: vec![],
            replies_seen: 0,
            shared: None,
            sync: Default::default(),
            demo_removed: false,
            hidden_cards: vec![],
            saved_filters: vec![],
            replies_read: vec![],
            welcome: false,
            closed_dms: vec![],
            closed_dm_seen: Default::default(),
            chat_seen: Default::default(),
            chat_drafts: vec![],
            scheduled: vec![],
            sheet_rows: vec![],
            sheet_week_rows: vec![],
            slack_under_me: vec![],
            slack_not_under_me: vec![],
            slack_carried: vec![],
            slack_map: Default::default(),
            mine_sync: serde_json::Value::Null,
            server_known: None,
        }
    }
}

/// An unsent message: in conversation `channel`, or in the thread of its
/// message `thread`.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct ChatDraft {
    pub channel: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<u64>,
    pub text: String,
    /// The pictures and files waiting in its box (copied into the cache).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<Attachment>,
}
