// Notifications from the other team workspaces on this computer.
//
// Only the open workspace is connected and synced. Each other workspace on a
// team server that this computer is signed in to gets a `wb_net::Watcher`: a
// small connection that hears of my new messages there, the ones an iPhone
// gets a push for (direct messages, mentions, replies in my threads), and
// nothing else. They are announced like the open workspace's notices
// (`deliver`: a toast in front, else a banner), with the workspace's name in
// the title. A click opens that workspace and, once its copy has the
// conversation, the conversation. Each one heard also counts towards the red
// number beside that workspace in the switch menu and on the workspace
// button (`ws_unread`), until that workspace is opened. The counts are kept
// while the app runs: what came in while it was quit isn't counted.
//
// The list of watchers is looked at again when the open workspace changes,
// when a sign-in token is saved or forgotten, and every LOOK_SECS (a
// workspace joined meanwhile). A watcher the server turned away (signed out
// there, workspace deleted) isn't started again until the tokens change.
//
// The watchers follow the team's copy too (`wb_net::Watcher::follow`): the
// whole copy when they connect, then every change, channel messages and all.
// Opening a watched workspace takes its watcher's copy (`take_copy`) and
// merges it into the saved one before anything shows (menus.rs
// `open_workspace`), so what was said there meanwhile is there at once and a
// click on a note opens the conversation straight away. Its connection then
// asks for only what changed since that copy (`Client::resume`). Servers from
// before `follow` send only notes: the workspace opens as it was left and
// catches up once connected.

use super::notify::{Kind, Note};
use super::*;
use wb_fs::PathFs;

/// How often the list of workspaces is read again.
const LOOK_SECS: u64 = 30;
/// How long a click waits for the workspace's copy to have the conversation.
const OPEN_WAIT_SECS: u64 = 30;
/// Workspace files larger than this are read on a worker thread (first
/// frames shouldn't wait for many big files); smaller ones right away.
const READ_HERE_MAX: u64 = 1 << 20;

struct Watching {
    addr: String,
    device: String,
    name: String,
    /// None once the server turned it away
    watcher: Option<wb_net::Watcher>,
    started: bool,
    /// the push token this watcher was handed last (push.rs; "" for off)
    pushed: Option<String>,
}

#[derive(Default)]
pub struct WatchRt {
    /// workspace file -> its watcher
    on: HashMap<String, Watching>,
    /// what the list was worked out for: (open workspace, token generation)
    looked: Option<(String, u64)>,
    looked_at: Option<web_time::Instant>,
    /// each workspace file's server and device (None: not on a server);
    /// files not open don't change, so this is read once per file
    cfgs: HashMap<String, Option<(String, String)>>,
    /// big workspace files being read on a worker thread: done when this
    /// hears (or the thread ends), and the list is looked at again
    reading: Option<std::sync::mpsc::Receiver<()>>,
    /// a click for another workspace: (that workspace's file, what to open
    /// once it's open there); dropped once another one is open (ids
    /// repeat between workspaces)
    then_open: Option<(String, String, web_time::Instant)>,
    /// how many notes came in (makes keys unique)
    count: u64,
    /// workspace file -> notes heard from it since it was last open
    pub(super) unread: HashMap<String, usize>,
}

impl WatchRt {
    /// Whether another workspace's team server is being watched (and so has
    /// this computer's push token, push.rs).
    pub(super) fn watching(&self) -> bool {
        self.on.values().any(|w| w.watcher.is_some())
    }

    /// Logged out: every watcher stops (their connections close) and what
    /// they heard is forgotten. The list is worked out again on the next
    /// frame, from the workspaces and sign-ins left.
    pub(super) fn stop_all(&mut self) {
        *self = WatchRt::default();
    }

    /// Whether the watcher for `file` is signed in and listening (tests).
    #[cfg(test)]
    pub(super) fn listening(&self, file: &str) -> bool {
        self.on.get(file).is_some_and(|w| w.started)
    }

    /// The revision of the team's copy `file`'s watcher keeps (tests).
    #[cfg(test)]
    pub(super) fn copy_rev(&self, file: &str) -> Option<u64> {
        self.on.get(file)?.watcher.as_ref()?.copy_rev()
    }

    /// The workspace files being watched (tests).
    #[cfg(test)]
    pub(super) fn files(&self) -> Vec<String> {
        let mut f: Vec<String> = self.on.keys().cloned().collect();
        f.sort();
        f
    }
}

/// A workspace file's team server and device, from its `extra.shared`.
pub(super) fn cfg_of(shared: Option<serde_json::Value>) -> Option<(String, String)> {
    let cfg: crate::sync::SharedCfg = serde_json::from_value(shared?).ok()?;
    Some((cfg.server?, cfg.device))
}

/// Where workspace `file` is kept.
pub(super) fn ws_path(file: &str) -> std::path::PathBuf {
    if file == "data.json" {
        Data::path()
    } else {
        Data::dir().join(file)
    }
}

/// A file's size and when it last changed: what `shared_in` goes by.
type Stamp = (Option<web_time::SystemTime>, u64);

/// `extra.shared` of each workspace file read so far, by path, with the
/// file's stamp then.
static SHARED: std::sync::Mutex<
    Option<HashMap<std::path::PathBuf, (Stamp, Option<serde_json::Value>)>>,
> = std::sync::Mutex::new(None);

fn stamp(path: &std::path::Path) -> Option<Stamp> {
    let m = wb_fs::metadata(path).ok()?;
    Some((m.modified().ok(), m.len()))
}

/// What workspace `file` says under `extra.shared` (where it is shared:
/// the switch menu, the watchers and joining a team want it), as written;
/// None when it says nothing there or can't be read. Only that part is
/// kept while reading: the rest of the file (messages and all, often many
/// MB) is skipped over, not built. Remembered until the file changes.
pub(super) fn shared_in(file: &str) -> Option<serde_json::Value> {
    #[derive(serde::Deserialize)]
    struct Only {
        extra: Option<Extra>,
    }
    #[derive(serde::Deserialize)]
    struct Extra {
        shared: Option<serde_json::Value>,
    }
    let path = ws_path(file);
    if let Some(known) = shared_known(&path) {
        return known;
    }
    let before = stamp(&path)?;
    let text = wb_fs::read_to_string(&path).ok()?;
    let shared = serde_json::from_str::<Only>(&text)
        .ok()
        .and_then(|o| o.extra?.shared);
    // remembered only when the file didn't change while it was read
    if stamp(&path) == Some(before) {
        SHARED
            .lock()
            .unwrap()
            .get_or_insert_with(HashMap::new)
            .insert(path, (before, shared.clone()));
    }
    shared
}

/// `shared_in` when it's known without reading the file: remembered and
/// unchanged since, or no file there (Some(None)). None: it must be read.
fn shared_known(path: &std::path::Path) -> Option<Option<serde_json::Value>> {
    let Some(now) = stamp(path) else {
        return Some(None);
    };
    let g = SHARED.lock().unwrap();
    let (at, shared) = g.as_ref()?.get(path)?;
    (*at == now).then(|| shared.clone())
}

/// What a click on a note from workspace `file` opens.
pub(super) fn target_in(file: &str, target: &str) -> String {
    format!("ws:{}:{}", file, target)
}

/// (workspace file, target there) of a target made by `target_in`.
pub(super) fn split_target(target: &str) -> Option<(&str, &str)> {
    let rest = target.strip_prefix("ws:")?;
    let (file, inner) = rest.split_once(':')?;
    (!file.is_empty()).then_some((file, inner))
}

impl App {
    /// Once a frame: keep a watcher on each other team workspace and
    /// announce what they heard.
    pub(super) fn watch_tick(&mut self, ctx: Option<&egui::Context>) {
        self.watch_open_pending();
        // big files read meanwhile: look at the list again with them
        if let Some(rx) = &self.watch_rt.reading {
            if !matches!(rx.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty)) {
                self.watch_rt.reading = None;
                self.watch_rt.looked_at = None;
            }
        }
        let key = (self.ws_file.clone(), super::together::token_gen());
        let due = self
            .watch_rt
            .looked_at
            .is_none_or(|t| t.elapsed().as_secs() >= LOOK_SECS);
        if self.watch_rt.looked.as_ref() != Some(&key) || due {
            self.watch_look(ctx, key);
        }
        let mut heard = vec![];
        for (file, w) in self.watch_rt.on.iter_mut() {
            let Some(watcher) = &w.watcher else {
                continue;
            };
            for e in watcher.events() {
                match e {
                    wb_net::Watch::Started => w.started = true,
                    wb_net::Watch::Note {
                        title,
                        body,
                        channel,
                        parent,
                    } => heard.push((file.clone(), w.name.clone(), title, body, channel, parent)),
                    wb_net::Watch::Refused(_) | wb_net::Watch::Gone(_) => {
                        w.started = false;
                        w.watcher = None;
                    }
                }
            }
        }
        for (file, name, title, body, channel, parent) in heard {
            self.watch_rt.count += 1;
            if file != self.ws_file {
                *self.watch_rt.unread.entry(file.clone()).or_default() += 1;
            }
            let target = match (channel, parent) {
                (Some(c), Some(p)) => format!("chat:{}:{}", c, p),
                (Some(c), None) => format!("chat:{}", c),
                _ => "inbox".to_string(),
            };
            let kind = if parent.is_some() {
                Kind::Reply
            } else if title.contains(" in #") {
                Kind::Mention
            } else {
                Kind::Direct
            };
            let title = if name.trim().is_empty() {
                title
            } else {
                format!("{} \u{b7} {}", name.trim(), title)
            };
            self.deliver(Note {
                key: format!("watch:{}:{}", file, self.watch_rt.count),
                kind,
                title,
                body,
                target: target_in(&file, &target),
            });
        }
    }

    /// Work out which workspaces to watch and start or stop watchers.
    fn watch_look(&mut self, ctx: Option<&egui::Context>, key: (String, u64)) {
        let tokens_changed = self.watch_rt.looked.as_ref().is_some_and(|k| k.1 != key.1);
        // the workspace just left may have changed (joined a server, say)
        if let Some((left, _)) = &self.watch_rt.looked {
            if *left != key.0 {
                self.watch_rt.cfgs.remove(left);
            }
        }
        self.watch_rt.looked = Some(key);
        self.watch_rt.looked_at = Some(web_time::Instant::now());
        let mut list = Data::workspaces();
        if !list.iter().any(|w| w.file == "data.json") && Data::path().fs_is_file() {
            list.push(WsEntry {
                name: String::new(),
                file: "data.json".into(),
            });
        }
        let mut want: HashMap<String, (String, String, String)> = HashMap::new();
        // big files not read yet: read on a worker thread, and until then
        // whatever is kept for them stays
        let mut unread_files: Vec<String> = vec![];
        for w in list {
            if w.file == self.ws_file {
                continue;
            }
            let cfg = match self.watch_rt.cfgs.get(&w.file) {
                Some(c) => c.clone(),
                None => {
                    let path = ws_path(&w.file);
                    let small = stamp(&path).is_none_or(|(_, len)| len <= READ_HERE_MAX);
                    if !small && shared_known(&path).is_none() {
                        unread_files.push(w.file);
                        continue;
                    }
                    let c = cfg_of(shared_in(&w.file));
                    self.watch_rt.cfgs.insert(w.file.clone(), c.clone());
                    c
                }
            };
            if let Some((addr, device)) = cfg {
                want.insert(w.file, (addr, device, w.name));
            }
        }
        if !unread_files.is_empty() && self.watch_rt.reading.is_none() {
            let (tx, rx) = std::sync::mpsc::channel();
            let files = unread_files.clone();
            let ctx = ctx.cloned();
            let _ = std::thread::Builder::new()
                .name("workboard-watch-read".into())
                .spawn(move || {
                    for f in files {
                        shared_in(&f);
                    }
                    let _ = tx.send(());
                    if let Some(c) = ctx {
                        c.request_repaint();
                    }
                });
            self.watch_rt.reading = Some(rx);
        }
        let waiting = |file: &String| unread_files.contains(file);
        // a workspace opened, left the server or gone from this computer
        // has nothing waiting any more
        self.watch_rt
            .unread
            .retain(|file, _| want.contains_key(file) || waiting(file));
        self.watch_rt.on.retain(|file, w| {
            waiting(file)
                || (want
                    .get(file)
                    .is_some_and(|(a, d, _)| *a == w.addr && *d == w.device)
                    // turned away: tried again once the tokens change
                    && (w.watcher.is_some() || !tokens_changed))
        });
        for (file, (addr, device, name)) in want {
            if let Some(w) = self.watch_rt.on.get_mut(&file) {
                w.name = name;
                continue;
            }
            let Some(token) = super::together::load_token(&addr, &device) else {
                continue;
            };
            let wake = super::together::net_wake(ctx);
            let watcher = wb_net::Watcher::follow(
                &addr,
                &device,
                &token,
                Some(super::together::APP_VERSION.to_string()),
                wake,
            );
            self.watch_rt.on.insert(
                file,
                Watching {
                    addr,
                    device,
                    name,
                    watcher: Some(watcher),
                    started: false,
                    pushed: None,
                },
            );
        }
    }

    /// Hand this Mac's push token ("": stop the pushes) to the watchers
    /// that don't have it yet.
    pub(super) fn watch_push(&mut self, token: &str) {
        for (file, w) in self.watch_rt.on.iter_mut() {
            if w.pushed.as_deref() == Some(token) {
                continue;
            }
            if let Some(watcher) = &w.watcher {
                watcher.set_push(super::push::token_msg(token, file, None));
                w.pushed = Some(token.to_string());
            }
        }
    }

    /// Opening workspace `file`: its watcher's copy of the team's workspace
    /// (with the changes after it), if it has one. The watcher goes: the
    /// workspace's own connection takes over.
    pub(super) fn take_watched_copy(&mut self, file: &str) -> Option<wb_net::Caught> {
        let w = self.watch_rt.on.remove(file)?;
        w.watcher.as_ref()?.take_copy()
    }

    /// The red number for workspace `file`: what was heard from it since it
    /// was last open (pausing notifications leaves it, as on the rail).
    pub(super) fn ws_unread(&self, file: &str) -> usize {
        if file == self.ws_file {
            return 0;
        }
        self.watch_rt.unread.get(file).copied().unwrap_or(0)
    }

    /// The red number on the workspace button: all the other workspaces'.
    pub(super) fn ws_unread_total(&self) -> usize {
        self.watch_rt.unread.keys().map(|f| self.ws_unread(f)).sum()
    }

    /// Open a note's target in another workspace: switch to it, then open
    /// the conversation once its copy has it.
    pub(super) fn open_in_workspace(&mut self, file: &str, target: &str) {
        if file != self.ws_file {
            let known = file == "data.json" || Data::workspaces().iter().any(|w| w.file == file);
            if !known {
                return;
            }
            self.switch_workspace(file);
            if self.ws_file != file {
                return;
            }
        }
        self.watch_rt.then_open = Some((
            file.to_string(),
            target.to_string(),
            web_time::Instant::now(),
        ));
        self.watch_open_pending();
    }

    /// The conversation a click asked for, once it's here.
    fn watch_open_pending(&mut self) {
        let Some((file, target, since)) = self.watch_rt.then_open.clone() else {
            return;
        };
        if file != self.ws_file {
            // another workspace was opened meanwhile: not its conversation
            self.watch_rt.then_open = None;
            return;
        }
        let ch = target
            .strip_prefix("chat:")
            .and_then(|r| r.split(':').next())
            .and_then(|c| c.parse::<u64>().ok());
        let here = ch.is_none_or(|c| self.data.channels.iter().any(|x| x.id == c));
        if here {
            self.watch_rt.then_open = None;
            self.open_target(&target);
        } else if since.elapsed().as_secs() >= OPEN_WAIT_SECS {
            self.watch_rt.then_open = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn where_a_workspace_is_shared_is_read_again_once_its_file_changes() {
        let _home = crate::app::tests::HOME_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let home = workboard_server::testing::temp_home("shared-in");
        wb_fs::create_dir_all(&home).unwrap();
        crate::app::tests::point_home(&home);
        wb_fs::create_dir_all(Data::dir()).unwrap();
        let path = Data::dir().join("workspace-x.json");
        let write = |shared: &str, at: u64| {
            let text = format!(
                r#"{{"workspace":"X","channels":[{{"id":1,"messages":[{{"text":"hi"}}]}}],"extra":{{"theme":"dark","shared":{shared}}}}}"#
            );
            wb_fs::write(&path, text).unwrap();
            let f = wb_fs::OpenOptions::new().write(true).open(&path).unwrap();
            f.set_modified(web_time::UNIX_EPOCH + std::time::Duration::from_secs(at))
                .unwrap();
        };
        write(
            r#"{"folder":"","device":"d1","tag":3,"server":"10.0.0.1:8787"}"#,
            1_000,
        );
        assert_eq!(
            cfg_of(shared_in("workspace-x.json")),
            Some(("10.0.0.1:8787".into(), "d1".into()))
        );
        // changed (another server, a longer file): read again
        write(
            r#"{"folder":"","device":"d22","tag":3,"server":"10.0.0.2:8787"}"#,
            2_000,
        );
        assert_eq!(
            cfg_of(shared_in("workspace-x.json")),
            Some(("10.0.0.2:8787".into(), "d22".into()))
        );
        // not shared any more, or no such file: nothing
        write("null", 3_000);
        assert_eq!(shared_in("workspace-x.json"), None);
        assert_eq!(shared_in("workspace-gone.json"), None);
        let _ = wb_fs::remove_dir_all(home);
    }
}
