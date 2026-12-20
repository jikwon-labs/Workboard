// The Mac's desktop and Notification Center widgets (Today, This week,
// Unread: the iPhone's, ios/WorkboardWidgets, built for the Mac by
// scripts/bundle.sh). They can't open the workspace themselves: the app
// writes a small summary, widget.json, to the folder it shares with them
// (the app group, `os::shared_folder`) whenever it changes, and asks
// WidgetKit to draw them again.
//
// The file is the one the iPhone app writes (WidgetSnapshot.swift in
// WorkboardKit): the same fields under the same names, so the same widget
// code reads both. WidgetKit's reload call is Swift-only; bundle.sh builds
// it into a small library next to the app (mac/WidgetReload.swift) that is
// loaded on the first reload. Run from `cargo run` there is no bundle, no
// shared folder and no widgets: nothing is written.
//
// The Shortcuts actions (in the same extension) hand their work to the app
// as workboard:// links: `open_shortcut_link`.

use super::*;
use serde::Serialize;
use wb_fs::PathFs;

/// What the widgets show (WidgetSnapshot in WorkboardKit). The fields are
/// in the order Swift writes them (sorted), so both write the same bytes.
#[derive(Serialize, Clone, PartialEq, Debug, Default)]
pub(super) struct WidgetSnapshot {
    /// Conversations for the Shortcuts "Join a huddle" action to pick from.
    pub conversations: Vec<WidgetConversation>,
    /// Signed in to a workspace: without one the widgets say to open the app.
    #[serde(rename = "signedIn")]
    pub signed_in: bool,
    /// My open tasks due by a week from today, overdue first.
    pub tasks: Vec<WidgetItem>,
    /// The Dock's number (`unread_total`).
    pub unread: usize,
    pub workspace: String,
}

#[derive(Serialize, Clone, PartialEq, Debug)]
pub(super) struct WidgetItem {
    /// "2026-12-08"
    pub due: String,
    pub id: u64,
    pub name: String,
    /// "14:30", when it has a time
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time: Option<String>,
}

#[derive(Serialize, Clone, PartialEq, Debug)]
pub(super) struct WidgetConversation {
    pub id: u64,
    /// "# general", or the other person's name for a direct message
    pub name: String,
}

/// How many tasks the summary keeps (WidgetSnapshot.maxTasks).
const MAX_TASKS: usize = 30;

/// The file's name in the shared folder (WidgetSnapshot.fileName).
pub(super) const FILE_NAME: &str = "widget.json";

/// How long a huddle a Shortcut asked for waits for the server after the
/// app opens (the iPhone's AppBridge.patience).
const HUDDLE_PATIENCE: std::time::Duration = std::time::Duration::from_secs(15);

/// What was given to the widgets last.
#[derive(Default)]
pub(crate) struct WidgetRt {
    /// A huddle a Shortcut asked for before the server was connected, and
    /// since when (`shortcut_tick`).
    huddle: Option<(u64, web_time::Instant)>,
    /// What the summary was made from last: unchanged, it isn't made again.
    key: Option<(u64, usize, bool, NaiveDate, String)>,
    /// What was written last: an unchanged summary isn't written again.
    last: Option<WidgetSnapshot>,
    /// The shared folder, looked up once (None: no widgets here).
    folder: Option<Option<std::path::PathBuf>>,
}

impl WidgetSnapshot {
    /// Signed out: the widgets show nothing of the account that was here.
    pub(super) fn empty() -> Self {
        Self::default()
    }

    /// The file as the widgets read it.
    pub(super) fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// Writes it to the shared folder, all at once (a widget reading at
    /// that moment sees the old file or the new one, never half).
    pub(super) fn write(&self, folder: &std::path::Path) -> std::io::Result<()> {
        let tmp = folder.join(format!("{}.tmp", FILE_NAME));
        wb_fs::write(&tmp, self.to_json())?;
        wb_fs::rename(&tmp, folder.join(FILE_NAME))
    }
}

impl App {
    /// The summary for the widgets, with `unread` the Dock's number, on
    /// the day `day`.
    pub(super) fn widget_snapshot(&self, unread: usize, day: NaiveDate) -> WidgetSnapshot {
        if self.login.is_some() {
            return WidgetSnapshot::empty();
        }
        let me = self.data.me;
        let horizon = day + chrono::Duration::days(7);
        let mut mine: Vec<&Task> = self
            .data
            .tasks
            .iter()
            .filter(|t| {
                t.assignees.contains(&me)
                    && !t.archived
                    && !self.data.is_closed(t)
                    && t.due.is_some_and(|d| d <= horizon)
                    // (one in an archived list or someone else's private
                    // space would only open to say so)
                    && self.link_shown(nav::Link::Task(t.id)) == Some(true)
            })
            .collect();
        // by day and time (no time: after the timed ones), as the iPhone
        mine.sort_by_key(|t| (t.due, t.due_at().is_none(), t.due_at(), t.id));
        let tasks = mine
            .into_iter()
            .take(MAX_TASKS)
            .map(|t| WidgetItem {
                due: t.due.unwrap_or(day).format("%Y-%m-%d").to_string(),
                id: t.id,
                name: t.name.clone(),
                time: t.due_at().map(|x| x.format("%H:%M").to_string()),
            })
            .collect();
        let conversations = self
            .data
            .channels
            .iter()
            .filter(|c| self.can_see(c))
            .map(|c| WidgetConversation {
                id: c.id,
                name: self.channel_label(c),
            })
            .collect();
        WidgetSnapshot {
            conversations,
            signed_in: true,
            tasks,
            unread,
            workspace: if self.data.workspace.trim().is_empty() {
                "Workboard".into()
            } else {
                self.data.workspace.clone()
            },
        }
    }

    /// A link from a Shortcuts action (ios/WorkboardWidgets/MacShortcuts.swift),
    /// sent by macOS: workboard://quick-add?name=...&due=YYYY-MM-DD adds a
    /// task assigned to me (to the list New task would use) and opens it;
    /// workboard://huddle/ID starts or joins that conversation's huddle.
    /// False when it isn't one of them.
    pub(super) fn open_shortcut_link(&mut self, url: &str) -> bool {
        let Some(rest) = url.trim().strip_prefix("workboard://") else {
            return false;
        };
        let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
        let path = path.trim_end_matches('/');
        let huddle = path.strip_prefix("huddle/");
        if path != "quick-add" && huddle.is_none() {
            return false;
        }
        if self.login.is_some() {
            self.toast(tr("Sign in to Workboard first."));
            return true;
        }
        if let Some(id) = huddle {
            let ch = id.parse::<u64>().ok().filter(|ch| {
                self.data
                    .channels
                    .iter()
                    .any(|c| c.id == *ch && self.can_see(c))
            });
            let Some(ch) = ch else {
                self.toast(tr("This link can't be opened in this Workspace"));
                return true;
            };
            self.open_chat_at(ch, None);
            if self.on_server() && !self.huddles_on_server() {
                // the app was just opened by the Shortcut: the connection
                // comes in a moment
                self.widget_feed.huddle = Some((ch, web_time::Instant::now()));
            } else {
                self.start_huddle(ch);
            }
            return true;
        }
        let mut name = String::new();
        let mut due = None;
        for pair in query.split('&') {
            let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
            match k {
                "name" => name = wb_net::pct_decode(v),
                "due" => due = NaiveDate::parse_from_str(v, "%Y-%m-%d").ok(),
                _ => {}
            }
        }
        let name = name.trim().to_string();
        if name.is_empty() {
            return true;
        }
        let Some(list) = self.default_list() else {
            self.toast(tr("There's no list you can add tasks to."));
            return true;
        };
        let me = self.data.me;
        // (refused in a space shared to view only: add_task says why)
        if let Some(id) = self.add_now(Action::Add {
            list,
            name,
            status: None,
            priority: DEFAULT_PRIORITY,
            assignees: vec![me],
            due,
            parent: None,
            open: false,
        }) {
            self.actions.push(Action::Open(id));
        }
        true
    }

    /// Starts the huddle a Shortcut asked for once the server is connected,
    /// or after a while anyway (it then says why it can't).
    fn shortcut_tick(&mut self) {
        let Some((ch, since)) = self.widget_feed.huddle else {
            return;
        };
        if self.huddles_on_server() || since.elapsed() >= HUDDLE_PATIENCE {
            self.widget_feed.huddle = None;
            self.start_huddle(ch);
        }
    }

    /// Once a frame (`notify_tick`): when the workspace, the unread count,
    /// signing in or the day changed, the summary is made again, and
    /// written when it is different.
    pub(super) fn widget_tick(&mut self, unread: usize) {
        self.shortcut_tick();
        if !cfg!(target_os = "macos") {
            return;
        }
        let day = today();
        let key = (
            self.data_gen.get(),
            unread,
            self.login.is_none(),
            day,
            self.ws_file.clone(),
        );
        if self.widget_feed.key.as_ref() == Some(&key) {
            return;
        }
        self.widget_feed.key = Some(key);
        let folder = self
            .widget_feed
            .folder
            .get_or_insert_with(crate::os::shared_folder)
            .clone();
        let Some(folder) = folder else {
            return;
        };
        let s = self.widget_snapshot(unread, day);
        if self.widget_feed.last.as_ref() == Some(&s) {
            return;
        }
        match s.write(&folder) {
            Ok(()) => {
                self.widget_feed.last = Some(s);
                reload_widgets();
            }
            Err(e) => eprintln!("workboard: couldn't write the widgets' summary: {}", e),
        }
    }
}

/// Asks WidgetKit to draw the widgets again (WidgetCenter
/// reloadAllTimelines), through the library bundle.sh puts in the app's
/// Frameworks folder. Without it (not in a bundle) nothing happens.
#[cfg(all(target_os = "macos", not(test)))]
fn reload_widgets() {
    use std::os::raw::{c_char, c_int, c_void};
    use std::sync::OnceLock;
    extern "C" {
        fn dlopen(path: *const c_char, mode: c_int) -> *mut c_void;
        fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    }
    const RTLD_NOW: c_int = 2;
    static RELOAD: OnceLock<Option<extern "C" fn()>> = OnceLock::new();
    let f = RELOAD.get_or_init(|| {
        let exe = std::env::current_exe().ok()?;
        let lib = exe
            .parent()?
            .parent()?
            .join("Frameworks/libWorkboardWidgetCenter.dylib");
        if !lib.fs_exists() {
            return None;
        }
        let path = std::ffi::CString::new(lib.to_str()?).ok()?;
        // SAFETY: a library of ours, signed with the app; its one function
        // takes nothing and returns nothing
        unsafe {
            let h = dlopen(path.as_ptr(), RTLD_NOW);
            if h.is_null() {
                return None;
            }
            let sym = dlsym(h, c"wb_reload_widgets".as_ptr());
            (!sym.is_null()).then(|| std::mem::transmute::<*mut c_void, extern "C" fn()>(sym))
        }
    });
    if let Some(f) = f {
        f();
    }
}

#[cfg(not(all(target_os = "macos", not(test))))]
fn reload_widgets() {}

#[cfg(test)]
mod tests {
    use super::super::tests::app;
    use super::*;

    fn task(a: &mut App, name: &str, due: Option<NaiveDate>, mine: bool) -> u64 {
        let list = a.first_editable_list().unwrap();
        let me = a.data.me;
        a.add_now(Action::Add {
            list,
            name: name.into(),
            status: None,
            priority: 0,
            assignees: if mine { vec![me] } else { vec![] },
            due,
            parent: None,
            open: false,
        })
        .unwrap()
    }

    fn day(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn my_open_tasks_due_this_week_by_day_and_time() {
        let mut a = app();
        a.data.tasks.clear();
        let d = day("2026-12-10");
        let late = task(&mut a, "Late", Some(day("2026-12-08")), true);
        let plain = task(&mut a, "Today", Some(d), true);
        let timed = task(&mut a, "Standup", Some(d), true);
        a.data
            .tasks
            .iter_mut()
            .find(|t| t.id == timed)
            .unwrap()
            .set_due_time(Some(chrono::NaiveTime::from_hms_opt(9, 30, 0).unwrap()));
        let soon = task(&mut a, "Saturday", Some(day("2026-12-12")), true);
        task(&mut a, "Too far", Some(day("2026-12-18")), true);
        task(&mut a, "No date", None, true);
        task(&mut a, "Someone else's", Some(d), false);
        let done = task(&mut a, "Done", Some(d), true);
        let closed = a.data.statuses_for_list(a.task(done).unwrap().list_id);
        let closed = closed.last().unwrap().name.clone();
        a.data
            .tasks
            .iter_mut()
            .find(|t| t.id == done)
            .unwrap()
            .status = closed;
        let s = a.widget_snapshot(4, d);
        let ids: Vec<u64> = s.tasks.iter().map(|t| t.id).collect();
        assert_eq!(ids, [late, timed, plain, soon], "a time today comes first");
        assert_eq!(s.tasks[1].time.as_deref(), Some("09:30"));
        assert_eq!(s.tasks[0].due, "2026-12-08");
        assert_eq!(s.unread, 4);
        assert!(s.signed_in);
        assert_eq!(s.workspace, a.data.workspace);
    }

    #[test]
    fn conversations_are_the_ones_i_see_by_their_names() {
        let a = app();
        let s = a.widget_snapshot(0, day("2026-12-10"));
        let seen: Vec<u64> = a
            .data
            .channels
            .iter()
            .filter(|c| a.can_see(c))
            .map(|c| c.id)
            .collect();
        assert_eq!(
            s.conversations.iter().map(|c| c.id).collect::<Vec<_>>(),
            seen
        );
        for (c, w) in a
            .data
            .channels
            .iter()
            .filter(|c| a.can_see(c))
            .zip(&s.conversations)
        {
            assert_eq!(w.name, a.channel_label(c));
            if c.kind == ChannelKind::Channel {
                assert!(w.name.starts_with("# "), "{}", w.name);
            }
        }
    }

    #[test]
    fn signed_out_shows_nothing() {
        let mut a = app();
        a.login = Some(super::super::login::LoginScreen::start(""));
        assert_eq!(
            a.widget_snapshot(3, day("2026-12-10")),
            WidgetSnapshot::empty()
        );
        assert!(!WidgetSnapshot::empty().signed_in);
    }

    /// The widgets decode it with WidgetSnapshot.swift: the same names, and
    /// the same bytes the Swift test (testItReadsWhatTheMacAppWrites)
    /// reads and writes.
    #[test]
    fn written_like_the_iphone_app_writes_it() {
        let s = WidgetSnapshot {
            conversations: vec![WidgetConversation {
                id: 301,
                name: "# general".into(),
            }],
            signed_in: true,
            tasks: vec![
                WidgetItem {
                    due: "2026-12-08".into(),
                    id: 202,
                    name: "Late".into(),
                    time: Some("14:30".into()),
                },
                WidgetItem {
                    due: "2026-12-10".into(),
                    id: 201,
                    name: "Today".into(),
                    time: None,
                },
            ],
            unread: 2,
            workspace: "Acme".into(),
        };
        let json = r##"{"conversations":[{"id":301,"name":"# general"}],"signedIn":true,"tasks":[{"due":"2026-12-08","id":202,"name":"Late","time":"14:30"},{"due":"2026-12-10","id":201,"name":"Today"}],"unread":2,"workspace":"Acme"}"##;
        assert_eq!(s.to_json(), json);
        let dir = std::env::temp_dir().join(format!("wb-widget-{}", std::process::id()));
        wb_fs::create_dir_all(&dir).unwrap();
        s.write(&dir).unwrap();
        assert_eq!(wb_fs::read_to_string(dir.join(FILE_NAME)).unwrap(), json);
        assert!(!dir.join("widget.json.tmp").fs_exists());
        let _ = wb_fs::remove_dir_all(&dir);
    }

    #[test]
    #[cfg_attr(not(target_os = "macos"), ignore = "the widgets are the Mac's")]
    fn written_when_it_changes() {
        let mut a = app();
        let dir = std::env::temp_dir().join(format!("wb-widget-tick-{}", std::process::id()));
        wb_fs::create_dir_all(&dir).unwrap();
        a.widget_feed.folder = Some(Some(dir.clone()));
        a.widget_tick(1);
        let file = dir.join(FILE_NAME);
        let first = wb_fs::read_to_string(&file).unwrap();
        assert!(first.contains("\"unread\":1"), "{}", first);
        // unchanged: not written again
        wb_fs::remove_file(&file).unwrap();
        a.widget_tick(1);
        assert!(!file.fs_exists());
        // a new task of mine due today: written with it
        task(&mut a, "Fresh from the app", Some(today()), true);
        a.data_changed();
        a.widget_tick(1);
        let next = wb_fs::read_to_string(&file).unwrap();
        assert!(next.contains("Fresh from the app"), "{}", next);
        let _ = wb_fs::remove_dir_all(&dir);
    }
}
