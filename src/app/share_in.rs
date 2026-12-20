// What other Mac apps share to Workboard (Share > Workboard in Safari,
// Finder, Photos and others). The Share extension (mac/WorkboardShare,
// built into the app by scripts/bundle.sh) stays thin: it writes what was
// shared into ShareInbox/<id>/ in the app group folder (os::shared_folder),
// an item.json with the title, link and text and copies of the files beside
// it, then opens workboard://share?id=<id>. Here the app reads that item and
// asks where it goes: a message in a conversation (with a note of one's
// own) or a new task (its name filled in, the files attached). Both use the
// app's own sending and task making. The item's folder goes once the files
// have been copied into the app (`sweep`), at once when it is cancelled.

use super::*;
use serde::Deserialize;
use std::path::Path;
use wb_fs::PathFs;
use web_time::{Duration, SystemTime};

/// The inbox's folder in the app group folder.
const INBOX: &str = "ShareInbox";
/// What the extension writes about the item.
const ITEM: &str = "item.json";
/// A handled item's folder is kept this long for its files to be copied
/// into the app (that runs on a worker thread, files.rs `prepare`).
const HANDLED_KEEP: Duration = Duration::from_secs(10 * 60);
/// An item never handled (its window closed, the app quit) goes after this.
const UNHANDLED_KEEP: Duration = Duration::from_secs(24 * 3600);
/// The longest task name made from what was shared.
const NAME_MAX: usize = 80;

/// What the extension wrote (item.json).
#[derive(Deserialize, Default, Clone, Debug, PartialEq)]
pub(super) struct Shared {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub text: String,
    /// Names of the copied files, in the item's folder.
    #[serde(default)]
    pub files: Vec<String>,
}

impl Shared {
    /// A task name: the page's title, else the text's first line, the
    /// link, the first file's name.
    pub(super) fn task_name(&self) -> String {
        let first_line = self.text.lines().map(str::trim).find(|l| !l.is_empty());
        let name = [Some(self.title.trim()), first_line, Some(self.url.trim())]
            .into_iter()
            .flatten()
            .chain(self.files.iter().map(String::as_str))
            .find(|s| !s.is_empty())
            .unwrap_or("");
        name.chars().take(NAME_MAX).collect()
    }

    /// The link and the text, each once (a shared link often comes as both).
    pub(super) fn body(&self) -> Vec<&str> {
        let url = self.url.trim();
        let text = self.text.trim();
        let mut out = vec![];
        if !url.is_empty() {
            out.push(url);
        }
        if !text.is_empty() && text != url {
            out.push(text);
        }
        out
    }

    /// The message sent to a conversation: my note, then the link and text.
    pub(super) fn message(&self, note: &str) -> String {
        let note = note.trim();
        std::iter::once(note)
            .filter(|n| !n.is_empty())
            .chain(self.body())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// A task's description: the link and the text.
    pub(super) fn description(&self) -> String {
        self.body().join("\n\n")
    }
}

/// The Share window's state.
#[derive(Clone, Debug)]
pub(super) struct ShareDraft {
    /// The item's folder in the inbox.
    pub dir: PathBuf,
    pub shared: Shared,
    pub to_task: bool,
    /// The conversation it goes to.
    pub to: Option<u64>,
    pub note: String,
    pub name: String,
    pub list: Option<u64>,
}

impl ShareDraft {
    fn paths(&self) -> Vec<PathBuf> {
        self.shared.files.iter().map(|f| self.dir.join(f)).collect()
    }
}

#[cfg(test)]
thread_local! {
    static TEST_INBOX: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// Tests put the inbox here (the app group folder is only the installed app's).
#[cfg(test)]
pub(super) fn set_test_inbox(dir: PathBuf) {
    TEST_INBOX.with(|t| *t.borrow_mut() = Some(dir));
}

/// The inbox folder; None where there is no app group folder.
fn inbox() -> Option<PathBuf> {
    #[cfg(test)]
    {
        TEST_INBOX.with(|t| t.borrow().clone())
    }
    #[cfg(not(test))]
    {
        crate::os::shared_folder().map(|f| f.join(INBOX))
    }
}

/// The item a workboard://share?id=<id> link names. Only letters, digits
/// and '-' (the extension's UUIDs), so it can't point out of the inbox.
pub(super) fn item_id(url: &str) -> Option<String> {
    let rest = url.strip_prefix("workboard://share")?;
    let query = rest.trim_start_matches('/').strip_prefix('?')?;
    let id = query
        .split('&')
        .find_map(|kv| kv.strip_prefix("id="))?
        .to_string();
    let ok = !id.is_empty()
        && id.len() <= 64
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    ok.then_some(id)
}

/// The item `id` in `inbox`: what item.json says, with only the files that
/// are there under plain names.
pub(super) fn read_item(inbox: &Path, id: &str) -> Option<(PathBuf, Shared)> {
    let dir = inbox.join(id);
    let text = wb_fs::read_to_string(dir.join(ITEM)).ok()?;
    let mut shared: Shared = serde_json::from_str(&text).ok()?;
    shared.files.retain(|f| {
        let plain = !f.is_empty()
            && f != ITEM
            && !f.starts_with('.')
            && Path::new(f).file_name().is_some_and(|n| n == f.as_str());
        plain && dir.join(f).fs_is_file()
    });
    Some((dir, shared))
}

/// Removes the inbox's old items: handled ones (no item.json) after
/// HANDLED_KEEP, the others after UNHANDLED_KEEP.
pub(super) fn sweep(inbox: &Path, now: SystemTime) {
    let Ok(entries) = wb_fs::read_dir(inbox) else {
        return;
    };
    for e in entries.flatten() {
        let dir = e.path();
        if !dir.fs_is_dir() {
            continue;
        }
        let handled = !dir.join(ITEM).fs_exists();
        let keep = if handled {
            HANDLED_KEEP
        } else {
            UNHANDLED_KEEP
        };
        let age = e
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| now.duration_since(t).ok())
            .unwrap_or_default();
        if age >= keep {
            let _ = wb_fs::remove_dir_all(&dir);
        }
    }
}

/// The item was sent or made a task: it isn't offered again, and its
/// folder goes once its files have been copied (at once without files).
fn handled(dir: &Path, has_files: bool) {
    if has_files {
        let _ = wb_fs::remove_file(dir.join(ITEM));
    } else {
        let _ = wb_fs::remove_dir_all(dir);
    }
}

impl App {
    /// A workboard://share link: its item waits for the Share window.
    pub(super) fn share_link(&mut self, url: &str) -> bool {
        match item_id(url) {
            Some(id) => {
                self.share_wait = Some(id);
                true
            }
            None => false,
        }
    }

    /// Once a frame: a shared item waiting opens the Share window, when
    /// signed in and no other window is up. The old items go the first time.
    pub(super) fn share_in_tick(&mut self, signing_in: bool) {
        #[cfg(not(test))]
        {
            static SWEPT: std::sync::Once = std::sync::Once::new();
            SWEPT.call_once(|| {
                if let Some(dir) = inbox() {
                    sweep(&dir, SystemTime::now());
                }
            });
        }
        if signing_in || self.modal.is_some() || self.share_wait.is_none() {
            return;
        }
        let Some(id) = self.share_wait.take() else {
            return;
        };
        let Some((dir, shared)) = inbox().and_then(|i| read_item(&i, &id)) else {
            self.toast(tr("What was shared can't be found"));
            return;
        };
        let name = shared.task_name();
        self.modal = Some(Modal::ShareIn(Box::new(ShareDraft {
            dir,
            shared,
            to_task: false,
            to: self.chat.open,
            note: String::new(),
            name,
            list: self.data.first_list(),
        })));
    }

    /// The Share window. True when it should close.
    pub(super) fn share_in_body(&mut self, ui: &mut Ui, t: &Theme, d: &mut ShareDraft) -> bool {
        // what was shared
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(10, 6))
            .fill(t.column_bg)
            .corner_radius(6)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let s = &d.shared;
                if !s.title.trim().is_empty() {
                    ui.label(RichText::new(truncate(s.title.trim(), 120)).strong());
                }
                if !s.url.trim().is_empty() {
                    ui.label(
                        RichText::new(truncate(s.url.trim(), 120))
                            .small()
                            .color(t.primary),
                    );
                }
                if !s.text.trim().is_empty() && s.text.trim() != s.url.trim() {
                    ui.label(truncate(s.text.trim(), 300));
                }
                for f in s.files.iter().take(5) {
                    ui.label(RichText::new(truncate(f, 80)).small().color(t.text2));
                }
                if s.files.len() > 5 {
                    ui.label(
                        RichText::new(trf!("and {} more files", s.files.len() - 5))
                            .small()
                            .color(t.text3),
                    );
                }
            });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if radio(ui, !d.to_task, tr("Send to a conversation")).clicked() {
                d.to_task = false;
            }
            ui.add_space(12.0);
            if radio(ui, d.to_task, tr("Create a task")).clicked() {
                d.to_task = true;
            }
        });
        ui.add_space(8.0);
        let ok = if d.to_task {
            self.share_task_fields(ui, t, d)
        } else {
            self.share_send_fields(ui, t, d)
        };
        let label = if d.to_task {
            tr("Create task")
        } else {
            tr("Send")
        };
        ui.add_space(10.0);
        let (go, cancel) = ui.horizontal(|ui| footer_buttons(ui, t, label, ok)).inner;
        name_it(&go, if d.to_task { "Create task" } else { "Send" });
        if go.clicked() && ok {
            if d.to_task {
                self.share_to_task(d);
            } else if let Some(ch) = d.to {
                self.share_to_channel(d, ch);
            }
            return true;
        }
        if cancel.clicked() {
            let _ = wb_fs::remove_dir_all(&d.dir);
            return true;
        }
        false
    }

    /// Where a message goes and my note. True when it can go.
    fn share_send_fields(&mut self, ui: &mut Ui, t: &Theme, d: &mut ShareDraft) -> bool {
        field_label(ui, t, tr("Send to"));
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
        if d.to
            .is_some_and(|to| !places.iter().any(|(id, _)| *id == to))
        {
            d.to = None;
        }
        egui::ScrollArea::vertical()
            .max_height(200.0)
            .id_salt("share_places")
            .show(ui, |ui| {
                for (id, name) in &places {
                    if radio(ui, d.to == Some(*id), name.as_str()).clicked() {
                        d.to = Some(*id);
                    }
                }
            });
        ui.add_space(6.0);
        let n = ui.add(
            field_multi(&mut d.note)
                .hint_text(tr("Add a message (optional)"))
                .desired_rows(2)
                .desired_width(f32::INFINITY),
        );
        name_it(&n, "Share note");
        d.to.is_some()
    }

    /// The new task's name and List. True when it can be made.
    fn share_task_fields(&mut self, ui: &mut Ui, t: &Theme, d: &mut ShareDraft) -> bool {
        field_label(ui, t, tr("Task name"));
        let n = ui.add(field(&mut d.name).desired_width(f32::INFINITY));
        name_field(&n, "Shared task name");
        ui.add_space(6.0);
        field_label(ui, t, tr("List"));
        let lists = self.all_list_paths();
        if d.list
            .is_some_and(|l| !lists.iter().any(|(id, _)| *id == l))
        {
            d.list = None;
        }
        egui::ScrollArea::vertical()
            .max_height(200.0)
            .id_salt("share_lists")
            .show(ui, |ui| {
                for (id, path) in &lists {
                    if radio(ui, d.list == Some(*id), path.as_str()).clicked() {
                        d.list = Some(*id);
                    }
                }
            });
        d.list.is_some() && !d.name.trim().is_empty()
    }

    /// Sends what was shared to conversation `ch` as one message; its files
    /// follow it as they get ready, as a message box's do (chat.rs
    /// `send_chat`, files.rs `following`).
    fn share_to_channel(&mut self, d: &ShareDraft, ch: u64) {
        let remote = self.media_remote();
        let coming: Vec<files::Pending> = d
            .paths()
            .into_iter()
            .take(files::MAX_PER_MESSAGE)
            .map(|p| self.files.add(Some(p), None, &remote))
            .collect();
        let has_files = !coming.is_empty();
        // the channel's own message box keeps what it holds
        let saved = std::mem::replace(&mut self.chat.composer_mut(false).coming, coming);
        let picked = std::mem::take(&mut self.chat.composer_mut(false).picked);
        self.send_chat(ch, d.shared.message(&d.note), None, vec![]);
        self.chat.composer_mut(false).coming = saved;
        self.chat.composer_mut(false).picked = picked;
        if d.shared.files.len() > files::MAX_PER_MESSAGE {
            self.toast(trf!(
                "You can send up to {} files in one message.",
                files::MAX_PER_MESSAGE
            ));
        } else {
            self.toast(tr("Sent"));
        }
        handled(&d.dir, has_files);
    }

    /// Makes a task of what was shared in the List picked and opens it; the
    /// files attach as they get ready (taskfields.rs `add_task_file`).
    fn share_to_task(&mut self, d: &ShareDraft) {
        let Some(list) = d.list else {
            return;
        };
        let me = self.data.me;
        let Some(tid) = self.add_now(Action::Add {
            list,
            name: d.name.trim().to_string(),
            status: None,
            priority: DEFAULT_PRIORITY,
            assignees: vec![me],
            due: None,
            parent: None,
            open: true,
        }) else {
            return;
        };
        let description = d.shared.description();
        if !description.is_empty() {
            if let Some(task) = self.data.tasks.iter_mut().find(|x| x.id == tid) {
                task.description = description;
            }
        }
        let paths = d.paths();
        let has_files = !paths.is_empty();
        for p in paths {
            self.add_task_file(tid, p);
        }
        self.dirty = true;
        handled(&d.dir, has_files);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn share_links_name_an_item_in_the_inbox_only() {
        assert_eq!(
            item_id("workboard://share?id=6F1C-22ab").as_deref(),
            Some("6F1C-22ab")
        );
        assert_eq!(
            item_id("workboard://share/?x=1&id=abc").as_deref(),
            Some("abc")
        );
        assert_eq!(item_id("workboard://share?id=../etc"), None);
        assert_eq!(item_id("workboard://share?id="), None);
        assert_eq!(item_id("workboard://task/7"), None);
    }

    #[test]
    fn an_item_is_read_with_only_its_own_files() {
        let inbox = workboard_server::testing::temp_home("share-inbox-read");
        let dir = inbox.join("one");
        wb_fs::create_dir_all(&dir).unwrap();
        wb_fs::write(dir.join("a.txt"), b"a").unwrap();
        wb_fs::write(
            dir.join(ITEM),
            r#"{"title":"Page","url":"https://x.test","files":["a.txt","../b.txt","gone.png","item.json"]}"#,
        )
        .unwrap();
        let (d, s) = read_item(&inbox, "one").unwrap();
        assert_eq!(d, dir);
        assert_eq!(s.title, "Page");
        assert_eq!(s.files, vec!["a.txt".to_string()]);
        assert!(read_item(&inbox, "missing").is_none());
    }

    #[test]
    fn names_and_messages_come_from_what_was_shared() {
        let s = Shared {
            title: "  ".into(),
            url: "https://x.test/a".into(),
            text: "https://x.test/a".into(),
            files: vec![],
        };
        assert_eq!(s.task_name(), "https://x.test/a");
        assert_eq!(s.message(" look "), "look\nhttps://x.test/a");
        assert_eq!(s.description(), "https://x.test/a");
        let s = Shared {
            text: "\n first line \nsecond".into(),
            ..Default::default()
        };
        assert_eq!(s.task_name(), "first line");
        let s = Shared {
            files: vec!["report.pdf".into()],
            ..Default::default()
        };
        assert_eq!(s.task_name(), "report.pdf");
        assert_eq!(s.message(""), "");
        let long = Shared {
            title: "x".repeat(200),
            ..Default::default()
        };
        assert_eq!(long.task_name().chars().count(), NAME_MAX);
    }

    #[test]
    fn the_sweep_removes_old_items_and_keeps_new_ones() {
        let inbox = workboard_server::testing::temp_home("share-inbox-sweep");
        let handled_dir = inbox.join("handled");
        let waiting = inbox.join("waiting");
        wb_fs::create_dir_all(&handled_dir).unwrap();
        wb_fs::create_dir_all(&waiting).unwrap();
        wb_fs::write(waiting.join(ITEM), "{}").unwrap();
        // now: both are new
        sweep(&inbox, SystemTime::now());
        assert!(handled_dir.fs_exists() && waiting.fs_exists());
        // an hour on: the handled one's files have long been copied
        sweep(&inbox, SystemTime::now() + Duration::from_secs(3600));
        assert!(!handled_dir.fs_exists());
        assert!(waiting.fs_exists());
        // two days on: nobody is going to handle the other one
        sweep(
            &inbox,
            SystemTime::now() + Duration::from_secs(2 * 24 * 3600),
        );
        assert!(!waiting.fs_exists());
    }
}
