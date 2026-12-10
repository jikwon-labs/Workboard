// Working in a shared folder: writing and pulling the shared copy, merging
// it in, joining or leaving a folder, and the baseline of what was synced.

use super::*;

pub(crate) use crate::model::legacy_shape;

/// `App::stamp_now` for a workspace, as of `at` (milliseconds), with the
/// workspace as JSON it read, with empty bookkeeping (`extra.sync`).
/// `cache` is what the last stamp read (`sync::stamp_cached`).
fn stamp_data_value(
    data: &mut Data,
    at: i64,
    cache: &mut Option<sync::StampCache>,
) -> (bool, serde_json::Value) {
    let mut meta = std::mem::take(&mut data.extra.sync);
    // stamping reads the shared items, not the bookkeeping
    let v = serde_json::to_value(&*data).unwrap_or_default();
    let (changed, _) = crate::model::stamp_value_cached(&mut meta, &v, at, cache);
    data.extra.sync = meta;
    (changed, v)
}

/// Whether two workspaces are the same apart from their change bookkeeping.
fn same_but_sync(a: &serde_json::Value, b: &serde_json::Value) -> bool {
    fn parts(x: &serde_json::Value) -> Option<Vec<(&String, &serde_json::Value)>> {
        let o = x.as_object()?;
        let extra = o.get("extra").and_then(|e| e.as_object());
        Some(
            o.iter()
                .filter(|(k, _)| *k != "extra")
                .chain(extra.into_iter().flatten().filter(|(k, _)| *k != "sync"))
                .collect(),
        )
    }
    parts(a) == parts(b)
}

/// After opening a workspace: a copy saved before field fingerprints were
/// kept gets them for every item unchanged since its last save, so changes
/// made before the next sync are noted field by field (as the iPhone does
/// when it opens an older copy). Without them a whole item counts as
/// changed, and a field emptied offline (the last attachment removed) comes
/// back from the team's copy.
pub(crate) fn fill_sync_baseline(data: &mut Data) {
    if data.extra.shared.is_none() || data.extra.sync.hashes.is_empty() {
        return;
    }
    if !needs_baseline(data) {
        // the usual start: nothing to fill in, and no need to turn the
        // whole workspace into JSON to find that out
        return;
    }
    // the shared items, without the bookkeeping (most of a synced workspace)
    let mut meta = std::mem::take(&mut data.extra.sync);
    let v = serde_json::to_value(&*data).unwrap_or_default();
    fill_baseline(&mut meta, &v);
    data.extra.sync = meta;
}

/// Whether `fill_baseline` would fill anything in: fingerprints from
/// before fields at their default were left out, items without field
/// fingerprints, or shared settings or Slack matches without one. Every
/// save since these came in has them all, so only an older copy does.
fn needs_baseline(data: &Data) -> bool {
    let m = &data.extra.sync;
    m.v == 1
        || m.hashes.keys().any(|id| !m.field_hashes.contains_key(id))
        || sync::SHARED_VALUES
            .iter()
            .any(|p| !m.value_hashes.contains_key(*p))
        || data.extra.slack_map.keys().any(|k| {
            !m.value_hashes
                .contains_key(&sync::map_part(crate::model::SLACK_MAP, k))
        })
}

fn fill_baseline(meta: &mut sync::SyncMeta, v: &serde_json::Value) {
    if meta.v == 1 {
        // fingerprints from before fields at their default were left out
        // of the file: the new shape alone isn't an edit
        sync::carry_hashes(meta, &legacy_shape(v), v);
    }
    sync::fill_field_hashes(meta, v);
    // a shared setting or Slack match never fingerprinted (every save since
    // shared maps came in fingerprints them all) is as it is now, so the
    // next change doesn't take it as set then, as the iPhone does
    sync::fill_value_hashes(meta, v);
}

impl App {
    fn data_value(&self) -> serde_json::Value {
        serde_json::to_value(&self.data).unwrap_or_default()
    }

    /// The workspace as JSON without its change bookkeeping (empty), for
    /// reading the shared items: the bookkeeping is most of a synced
    /// workspace and nothing that reads the items looks at it.
    fn data_value_bare(&mut self) -> serde_json::Value {
        let meta = std::mem::take(&mut self.data.extra.sync);
        let v = self.data_value();
        self.data.extra.sync = meta;
        v
    }

    /// The workspace as JSON without this computer's fingerprints (the
    /// stamps and the rest of the bookkeeping stay): what goes to the team
    /// keeps none of them (`sync::make_shareable`), and they are most of a
    /// synced workspace's bookkeeping.
    fn data_value_unhashed(&mut self) -> serde_json::Value {
        let s = &mut self.data.extra.sync;
        let kept = (
            std::mem::take(&mut s.hashes),
            std::mem::take(&mut s.field_hashes),
            std::mem::take(&mut s.parents),
            std::mem::take(&mut s.value_hashes),
        );
        let v = self.data_value();
        let s = &mut self.data.extra.sync;
        (s.hashes, s.field_hashes, s.parents, s.value_hashes) = kept;
        v
    }

    /// The change bookkeeping as JSON, with this computer's fingerprints
    /// (`hashed`) or without them (as `data_value_unhashed` has it).
    fn sync_meta_value(&mut self, hashed: bool) -> serde_json::Value {
        if hashed {
            return serde_json::to_value(&self.data.extra.sync).unwrap_or_default();
        }
        let s = &mut self.data.extra.sync;
        let kept = (
            std::mem::take(&mut s.hashes),
            std::mem::take(&mut s.field_hashes),
            std::mem::take(&mut s.parents),
            std::mem::take(&mut s.value_hashes),
        );
        let v = serde_json::to_value(&*s).unwrap_or_default();
        (s.hashes, s.field_hashes, s.parents, s.value_hashes) = kept;
        v
    }

    /// After a change: note what changed so teammates' copies merge correctly.
    pub(crate) fn sync_note_change(&mut self) {
        if self.data.extra.shared.is_none() {
            return;
        }
        self.stamp_now();
        self.sync_rt.pending = true;
    }

    /// On every frame that changed something: the change is stamped later
    /// (when the copy goes out, is merged or is saved), as made now, and
    /// the copy goes out soon.
    pub(crate) fn sync_mark_change(&mut self) {
        if self.data.extra.shared.is_none() {
            return;
        }
        self.sync_rt.unstamped = Some(chrono::Utc::now().timestamp_millis());
        self.sync_rt.pending = true;
    }

    /// Record what changed since the last save in the change bookkeeping.
    /// True when anything did. Changes `sync_mark_change` noted are stamped
    /// as made when the last of them was: a few keystrokes stamped
    /// together count as made at the last one, which is never before any
    /// of them, so they still win over what they replaced.
    fn stamp_now(&mut self) -> bool {
        self.stamp_now_value().0
    }

    /// `stamp_now`, with the workspace as JSON it read, with empty
    /// bookkeeping (`extra.sync`).
    fn stamp_now_value(&mut self) -> (bool, serde_json::Value) {
        let at = self
            .sync_rt
            .unstamped
            .take()
            .unwrap_or_else(|| chrono::Utc::now().timestamp_millis());
        let stamped = stamp_data_value(&mut self.data, at, &mut self.sync_rt.stamp_cache);
        self.sync_rt.stamped_gen = Some(self.data_gen.get());
        stamped
    }

    /// Whether the workspace may have changes its bookkeeping hasn't
    /// recorded: changes noted and not stamped yet, a change this frame,
    /// or any change (`data_changed`) since it was last stamped or merged.
    fn maybe_unstamped(&self) -> bool {
        self.sync_rt.unstamped.is_some()
            || self.dirty
            || self.doc_dirty
            || self.sync_rt.stamped_gen != Some(self.data_gen.get())
    }

    pub(crate) fn write_shared(&mut self) {
        let Some(cfg) = self.data.extra.shared.clone() else {
            return;
        };
        self.data.fix_activity_ids();
        // the workspace as stamping just read it, when it did: the
        // bookkeeping goes in after, instead of the whole workspace being
        // turned into JSON a second time
        let stamped = (self.sync_rt.unstamped.is_some()).then(|| self.stamp_now_value().1);
        if cfg.server.is_some() {
            // sent when connected; after a reconnect the whole copy goes again anyway
            if self.sync_rt.net.is_some() {
                let mut v = match stamped {
                    Some(mut v) => {
                        let meta = self.sync_meta_value(false);
                        sync::json::set_path(&mut v, "extra.sync", meta);
                        v
                    }
                    None => self.data_value_unhashed(),
                };
                sync::make_shareable(&mut v);
                if let Some(net) = &self.sync_rt.net {
                    net.push(v);
                }
            }
            self.sync_rt.pending = false;
            return;
        }
        let v = match stamped {
            Some(mut v) => {
                let meta = self.sync_meta_value(true);
                sync::json::set_path(&mut v, "extra.sync", meta);
                v
            }
            None => self.data_value(),
        };
        // written off the screen's thread (a failure is told next frame)
        folder_io::write(&cfg.folder, &cfg.device, v);
        self.sync_rt.pending = false;
    }

    /// Save what the server just changed here (joined, signed in, its
    /// tag): handed to the background writer, not waited for. A later
    /// save, and quitting, still go after it.
    pub(super) fn save_local(&self) {
        self.save_queued();
    }

    /// Read teammates' copies and merge them in. Returns true when something new arrived.
    pub(crate) fn sync_pull(&mut self) -> bool {
        let Some(cfg) = self.data.extra.shared.clone() else {
            return false;
        };
        if cfg.server.is_some() {
            return self.net_tick(None);
        }
        // (what this computer wrote is there first)
        folder_io::flush();
        let files = sync::other_files(Path::new(&cfg.folder), &cfg.device);
        self.sync_rt.seen = files.clone();
        let others: Vec<serde_json::Value> = files
            .iter()
            .filter_map(|(p, _)| sync::read_json(p))
            .collect();
        self.take_folder_copies(others)
    }

    /// Quitting: our copy handed to the shared folder is written first.
    pub(crate) fn finish_folder_write(&self) {
        if self
            .data
            .extra
            .shared
            .as_ref()
            .is_some_and(|c| c.server.is_none())
        {
            folder_io::flush();
        }
    }

    /// Teammates' copies read from the shared folder, merged in (all of
    /// them or only the ones changed since the last were: merging one
    /// again changes nothing). True when something new arrived.
    fn take_folder_copies(&mut self, others: Vec<serde_json::Value>) -> bool {
        if !self.sync_rt.told_old_app {
            if let Some(v) = others.iter().find_map(|o| sync::older_app(o, APP_VERSION)) {
                self.sync_rt.told_old_app = true;
                self.toast(if v.is_empty() {
                        tr("Someone in this shared folder uses an older version of Workboard. Ask them to update, or their changes can undo yours.").to_string()
                    } else {
                        trf!("Someone in this shared folder uses Workboard {}, an older version. Ask them to update, or their changes can undo yours.", v)
                    });
            }
        }
        self.merge_in(&others, &[])
    }

    /// Merge the team's copies into ours. On a server, `hidden` (with what
    /// our own copy shows we may not see) is taken out of our copy without
    /// deleting it. Returns true when something new arrived.
    pub(crate) fn merge_in(&mut self, others: &[serde_json::Value], hidden: &[u64]) -> bool {
        if others.is_empty() {
            return false;
        }
        // changes not recorded yet (made just before quitting, say) are
        // recorded first, or the merge would take them as already known.
        // With no change since the bookkeeping last matched the workspace
        // there is nothing to record, and stamping would only fingerprint
        // the whole workspace for nothing.
        let stamped = self.data.extra.shared.is_some() && !self.data.extra.sync.hashes.is_empty();
        if stamped && self.maybe_unstamped() && self.stamp_now() {
            // my changes go out (only they: the team has its own)
            self.sync_rt.pending = true;
        }
        let me = self.data.me;
        let seen: Vec<u64> = self
            .data
            .channels
            .iter()
            .filter(|c| c.kind == ChannelKind::Channel && (!c.private || c.members.contains(&me)))
            .map(|c| c.id)
            .collect();
        let slack_before: std::collections::BTreeSet<String> =
            self.data.extra.slack_map.keys().cloned().collect();
        let editing = self.doc_versions_before_merge();
        // the bookkeeping is merged as it is, not through JSON; what the
        // merge reads of it is kept in case the team's copy can't be read
        let mut meta = std::mem::take(&mut self.data.extra.sync);
        let kept = if stamped {
            // all but the fingerprints of every item, which can be worked
            // out again
            let h = std::mem::take(&mut meta.hashes);
            let fh = std::mem::take(&mut meta.field_hashes);
            let kept = meta.clone();
            (meta.hashes, meta.field_hashes) = (h, fh);
            kept
        } else {
            meta.clone()
        };
        let mut v = self.data_value();
        // ids worked out for lines without one change what was stamped
        let filled = sync::fill_activity_ids(&mut v)
            | sync::fill_board_ids(&mut v)
            | sync::fill_goal_ids(&mut v);
        // fingerprints are as stamping just left them: the items the merge
        // leaves alone keep theirs
        let (mut changed, touched) =
            sync::merge_apart_noting(&mut v, &mut meta, others, stamped && !filled);
        // the top-level items the merge changed are fingerprinted again at
        // the next stamp; without knowing which, all of them are
        let mut stamp_cache = self.sync_rt.stamp_cache.take().filter(|_| !filled);
        let on_server = self.on_server();
        let gone = if on_server {
            // the server says what our role keeps from us (spaces shared
            // with chosen people); our own copy adds only what no role
            // opens (others' DMs, Personal spaces and private docs). Our
            // role here may be a step behind the server's: just made an
            // admin, a space that just came would go again.
            let mut ids = hidden.to_vec();
            ids.extend(sync::hidden_from(&v, me, true));
            sync::hide(&mut v, &ids)
        } else {
            vec![]
        };
        changed |= !gone.is_empty();
        if !changed && !filled {
            // nothing new to show: the copy stays, with the merged bookkeeping
            if let (Some(c), Some(t)) = (stamp_cache.as_mut(), &touched) {
                c.merged(t.roots(), &meta);
                self.sync_rt.stamp_cache = stamp_cache;
            }
            self.data.extra.sync = meta;
            self.data.note_carried_slack(&slack_before);
            return false;
        }
        // only the items the merge changed are read in, when it can tell
        // which (and fingerprinted them as stamping left the rest)
        let part = touched
            .as_ref()
            .filter(|t| {
                stamped
                    && gone.is_empty()
                    && merged_part::take_merged(&mut self.data, &v, t.roots())
            })
            .map(|t| t.roots());
        #[cfg(test)]
        if part.is_some() {
            super::PART_MERGES.with(|c| c.set(c.get() + 1));
        }
        let read = match part {
            Some(_) => Ok(()),
            None => <Data as serde::Deserialize>::deserialize(&v).map(|d| self.data = d),
        };
        match read {
            Ok(()) => {
                #[cfg(test)]
                let check = part.is_some() && super::CHECK_PARTS.with(|c| c.get());
                #[cfg(test)]
                if check {
                    merged_part::check(&self.data, &v);
                }
                self.data.extra.sync = meta;
                self.data_changed();
                // goals the team's changes moved are settled now, credited
                // to nobody, before anything I do next could be taken for it
                self.goal_watch(now_ts());
                self.data.note_carried_slack(&slack_before);
                // fingerprints of what the app writes, which can differ a
                // little from what came in (fields an older app left out)
                if let Some(roots) = part {
                    #[cfg(test)]
                    let whole = check.then(|| {
                        let mut m = self.data.extra.sync.clone();
                        let mine = self.data_value_bare();
                        if !same_but_sync(&mine, &v) {
                            sync::rehash_from(&mut m, &v, &mine);
                        }
                        m
                    });
                    // the merged items, and the goals settling may have changed
                    let mut roots = roots.to_vec();
                    if let Some(n) = sync::SHARED.iter().position(|p| *p == "extra.goals") {
                        roots[n].extend(self.data.extra.goals.iter().map(|g| g.id));
                    }
                    let was = merged_part::only_roots(&v, &roots);
                    let mine = merged_part::data_roots(&self.data, &roots);
                    if mine != was {
                        sync::rehash_part(&mut self.data.extra.sync, &was, &mine);
                    }
                    #[cfg(test)]
                    if let Some(whole) = whole {
                        assert_eq!(
                            self.data.extra.sync, whole,
                            "fingerprinting only the merged items gives what fingerprinting all does"
                        );
                    }
                    if let Some(c) = stamp_cache.as_mut() {
                        c.merged(&roots, &self.data.extra.sync);
                        self.sync_rt.stamp_cache = stamp_cache;
                    }
                } else if !gone.is_empty() {
                    let mine = self.data_value_bare();
                    // hidden items were taken out after the merge fingerprinted them
                    self.data.extra.sync.hashes = sync::fingerprints(&mine);
                    self.data.extra.sync.field_hashes = sync::part_hashes(&mine);
                } else {
                    let mine = self.data_value_bare();
                    if !same_but_sync(&mine, &v) {
                        // only the items that came out differently
                        sync::rehash_from(&mut self.data.extra.sync, &v, &mine);
                    }
                    if let (Some(c), Some(t)) = (stamp_cache.as_mut(), &touched) {
                        c.merged(t.roots(), &self.data.extra.sync);
                        self.sync_rt.stamp_cache = stamp_cache;
                    }
                }
                // the bookkeeping matches the workspace as it is now
                self.sync_rt.stamped_gen = Some(self.data_gen.get());
                // the doc being written here, replaced by a teammate's text:
                // what was written is kept as a version
                self.doc_versions_after_merge(editing);
            }
            Err(e) => {
                // most likely saved by a newer version of the app: our copy
                // stays as it was, and so does its bookkeeping (its
                // fingerprints worked out again from it)
                self.data.extra.sync = kept;
                // what the server sent isn't all here: not kept for the
                // next start (known.rs)
                self.sync_rt.taken_bad = true;
                if stamped {
                    let v = self.data_value_bare();
                    self.data.extra.sync.hashes = sync::fingerprints(&v);
                    self.data.extra.sync.field_hashes = sync::part_hashes(&v);
                }
                if !self.sync_rt.told_unreadable {
                    eprintln!("workboard: couldn't take in the team's changes: {}", e);
                    self.toast(tr("Your team's changes couldn't be read. Someone may be using a newer version of the app, so update Workboard."));
                    self.sync_rt.told_unreadable = true;
                }
                return false;
            }
        }
        for ch in gone.iter().filter(|c| {
            c.get("id")
                .and_then(|i| i.as_u64())
                .is_some_and(|i| seen.contains(&i))
        }) {
            self.left_channel(ch);
        }
        if changed {
            // what's new for me is announced on the next frame (notify.rs)
            self.notify_rt.pending = true;
            // teammates' changes come often: saved like my own edits, once
            // they settle and off the screen's thread. Our copy doesn't go
            // out again for them: the team has them already (my own
            // changes, recorded above or made from here on, mark it).
            self.save_soon();
        }
        changed
    }

    /// A channel I could see was taken out of my copy because I'm no longer
    /// in it: say so, and keep what I wrote there in the last few minutes in
    /// my Notepad, since it may not have reached the team before I left.
    fn left_channel(&mut self, ch: &serde_json::Value) {
        let me = self.data.me;
        let name = ch
            .get("name")
            .and_then(|n| n.as_str())
            .unwrap_or_default()
            .to_string();
        let since = now_ts() - 10 * 60;
        let mut mine: Vec<String> = vec![];
        for m in ch
            .get("messages")
            .and_then(|m| m.as_array())
            .into_iter()
            .flatten()
        {
            for x in std::iter::once(m).chain(
                m.get("replies")
                    .and_then(|r| r.as_array())
                    .into_iter()
                    .flatten(),
            ) {
                let author = x.get("author").and_then(|a| a.as_u64());
                let ts = x.get("ts").and_then(|t| t.as_i64()).unwrap_or(0);
                let text = x.get("text").and_then(|t| t.as_str()).unwrap_or_default();
                if author == Some(me) && ts >= since && !text.trim().is_empty() {
                    mine.push(text.to_string());
                }
            }
        }
        if mine.is_empty() {
            self.toast(trf!(
                "You're no longer in #{}, so it was taken off your list.",
                name
            ));
            return;
        }
        let notepad = &mut self.data.extra.notepad;
        if !notepad.is_empty() && !notepad.ends_with('\n') {
            notepad.push('\n');
        }
        notepad.push_str(&format!(
            "{}\n{}\n",
            trf!("Written in #{} before you were taken out of it:", name),
            mine.join("\n")
        ));
        self.toast(trf!("You're no longer in #{}. What you wrote there in the last few minutes is in your Notepad.", name));
    }

    /// Once per frame: write our copy when it changed, look for teammates' changes.
    pub(crate) fn sync_tick(&mut self, ctx: &egui::Context) {
        if self.sync_rt.listing.is_some() || self.sync_rt.open_local.is_some() {
            self.listing_tick();
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        if self.sync_rt.joining.is_some() {
            self.net_tick(Some(ctx));
            return;
        }
        let Some(cfg) = self.data.extra.shared.clone() else {
            return;
        };
        let now = ctx.input(|i| i.time);
        if cfg.server.is_some() {
            self.net_tick(Some(ctx));
            self.mine_tick(now);
            if self.sync_rt.pending {
                if now - self.sync_rt.last_write >= WRITE_SECS {
                    self.sync_rt.last_write = now;
                    self.write_shared();
                } else {
                    ctx.request_repaint_after(std::time::Duration::from_secs_f64(WRITE_SECS));
                }
            }
            return;
        }
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(POLL_SECS));
        if self.sync_rt.pending && now - self.sync_rt.last_write >= WRITE_SECS {
            self.sync_rt.last_write = now;
            self.write_shared();
        }
        if folder_io::failed() {
            self.toast(tr(
                "Couldn't write to the shared folder. Is it still there?",
            ));
        }
        // teammates' copies read meanwhile
        let read = self.sync_rt.folder_read.as_ref().map(|r| r.try_recv());
        match read {
            Some(Ok(others)) => {
                self.sync_rt.folder_read = None;
                self.take_folder_copies(others);
            }
            Some(Err(std::sync::mpsc::TryRecvError::Disconnected)) => {
                self.sync_rt.folder_read = None;
            }
            _ => {}
        }
        if self.sync_rt.folder_read.is_none() && now - self.sync_rt.last_poll >= POLL_SECS {
            self.sync_rt.last_poll = now;
            let files = sync::other_files(Path::new(&cfg.folder), &cfg.device);
            if files != self.sync_rt.seen {
                // only the copies changed since they were last read, off
                // the screen's thread
                let changed: Vec<PathBuf> = files
                    .iter()
                    .filter(|f| !self.sync_rt.seen.contains(f))
                    .map(|(p, _)| p.clone())
                    .collect();
                self.sync_rt.seen = files;
                if !changed.is_empty() {
                    self.sync_rt.folder_read = Some(folder_io::read(changed, ctx.clone()));
                }
            }
        }
    }

    fn new_cfg(folder: &str) -> SharedCfg {
        // (a copy on its way there is there first)
        folder_io::flush();
        // pick an id tag nobody in the folder uses yet
        let used: Vec<u16> = sync::other_files(Path::new(folder), "")
            .iter()
            .filter_map(|(p, _)| sync::read_json(p))
            .filter_map(|v| {
                v.get("extra")?
                    .get("shared")?
                    .get("tag")?
                    .as_u64()
                    .map(|t| t as u16)
            })
            .collect();
        let mut tag = (sync::random_u64() % 1024) as u16;
        while used.contains(&tag) {
            tag = (tag + 1) % 1024;
        }
        SharedCfg {
            folder: folder.to_string(),
            device: format!("{:08x}", sync::random_u64() as u32),
            tag,
            server: None,
        }
    }

    /// Share the open workspace in an (empty) folder.
    pub(crate) fn share_here(&mut self, folder: &str) -> Result<(), String> {
        let folder = folder.trim();
        if folder.is_empty() {
            return Err(tr("Choose a folder first.").into());
        }
        std::fs::create_dir_all(folder).map_err(|e| trf!("Couldn't use that folder: {}", e))?;
        self.data.extra.shared = Some(Self::new_cfg(folder));
        self.data.extra.sync = Default::default();
        self.sync_note_change();
        self.write_shared();
        // there for the next computer to join from right away
        folder_io::flush();
        self.save_local();
        self.sync_rt = SyncRt::default();
        self.share_cached_files();
        Ok(())
    }

    /// Join the workspace someone shared in a folder. It opens as a new
    /// workspace, so the one you had stays in the workspace menu.
    pub(crate) fn join_shared(&mut self, folder: &str) -> Result<(), String> {
        let folder = folder.trim();
        // (a copy on its way there is there first)
        folder_io::flush();
        let files = sync::other_files(Path::new(folder), "");
        let newest = files
            .iter()
            .max_by_key(|(_, m)| *m)
            .ok_or(tr("No shared workspace in that folder yet."))?;
        let base =
            sync::read_json(&newest.0).ok_or(tr("The shared workspace couldn't be read."))?;
        self.join_from(base, Self::new_cfg(folder))?;
        self.sync_rt = SyncRt::default();
        self.sync_pull();
        self.after_join();
        Ok(())
    }

    /// Open the team's copy as a new workspace on this computer.
    pub(super) fn join_from(
        &mut self,
        base: serde_json::Value,
        cfg: SharedCfg,
    ) -> Result<(), String> {
        serde_json::from_value::<Data>(base.clone())
            .map_err(|_| tr("The shared workspace couldn't be read.").to_string())?;
        // the team's things with this person's own settings (theme, notifications,
        // pinned tools...) instead of the owner's
        let mut d: Data = serde_json::from_value(sync::with_team_things(&self.data_value(), &base))
            .map_err(|_| tr("The shared workspace couldn't be read.").to_string())?;
        // personal things that point into the old workspace start empty
        d.favorites.clear();
        d.extra.recent.clear();
        d.extra.notepad.clear();
        d.extra.reminders.clear();
        // and so do the notices on the clock told or handed to macOS there
        // (their keys name its tasks, goals and meetings)
        d.extra.notify.fired.clear();
        d.extra.notify.scheduled.clear();
        d.extra.trash.clear();
        d.extra.inbox_cleared.clear();
        d.extra.inbox_later.clear();
        d.extra.starred.clear();
        d.extra.closed_dms.clear();
        // what my other devices agreed on was about the workspace left
        d.extra.mine_sync = serde_json::Value::Null;
        // what the server had sent was the workspace left's
        d.extra.server_known = None;
        // Slack matches this computer carried belong to the workspace left;
        // the team's own carried ones (no stamp) count as carried here
        d.extra.slack_carried.clear();
        d.note_carried_slack(&Default::default());
        d.extra.shared = Some(cfg);
        d.extra.welcome = false;
        d.extra.sync.hashes.clear();
        d.extra.sync.field_hashes.clear();
        d.me = 0;
        // a status editor still open: its edits are done (and saved with the
        // workspace being left) like on closing it, and it doesn't stay open
        // on the joined workspace, where it would put its names on a space
        // of the same id
        self.finish_status_edit();
        // a doc being edited there keeps its version (as on switching)
        self.finish_doc_editing();
        // the workspace left was chosen past the sign-in screen
        self.data.extra.welcome = false;
        if self.persist {
            self.save_now();
            let mut list = Data::workspaces();
            if list.is_empty() {
                list.push(WsEntry {
                    name: self.data.workspace.clone(),
                    file: self.ws_file.clone(),
                });
            }
            // the same team workspace joined again (signed out, or signed
            // in once more): its copy here is replaced, not added to
            let again = d
                .extra
                .shared
                .as_ref()
                .and_then(|c| c.server.as_deref())
                .and_then(|a| local_workspace_on(a, ""))
                .filter(|f| list.iter().any(|e| &e.file == f));
            let file = match again {
                Some(f) => {
                    if let Some(e) = list.iter_mut().find(|e| e.file == f) {
                        e.name = d.workspace.clone();
                    }
                    f
                }
                None => {
                    let file = format!("workspace-{}.json", now_ts());
                    list.push(WsEntry {
                        name: d.workspace.clone(),
                        file: file.clone(),
                    });
                    file
                }
            };
            Data::save_workspaces(&list);
            Data::set_last_workspace(&file);
            self.ws_places.clear();
            self.ws_file = file;
        }
        self.data = d;
        self.data_changed();
        // a huddle in the workspace left ends there (its conversation isn't here)
        self.leave_huddle();
        self.forget_mini();
        Ok(())
    }

    pub(super) fn after_join(&mut self) {
        let v = self.data_value();
        self.data.extra.sync.hashes = sync::fingerprints(&v);
        self.data.extra.sync.field_hashes = sync::part_hashes(&v);
        // the team's settings and Slack matches as they came (the copy
        // teammates send leaves these out): a change to one, even the
        // first thing done here, is then noted as one (as the iPhone does)
        self.data.extra.sync.value_hashes = sync::value_hashes(&v);
        self.reset_workspace_ui();
        // a workspace I just joined: what is in it already isn't news
        self.notify_rt.seeded = false;
        self.save_local();
    }

    pub(crate) fn stop_sharing(&mut self) {
        self.leave_huddle();
        self.ws_places.clear();
        if let Some(SharedCfg {
            server: Some(addr),
            device,
            ..
        }) = &self.data.extra.shared
        {
            forget_token(addr, device);
        }
        self.data.extra.shared = None;
        self.data.extra.sync = Default::default();
        self.sync_rt = SyncRt::default();
        self.dirty = true;
    }

    /// Who you are in a joined workspace: an existing (invited) member, or someone new.
    pub(crate) fn become_member(&mut self, id: Option<u64>, name: &str, email: &str) {
        let id = match id {
            Some(id) => id,
            None => {
                let id = self.data.new_id();
                let color = STATUS_PALETTE[1 + (id % 13) as usize];
                self.data.members.push(Member {
                    id,
                    name: name.trim().to_string(),
                    color,
                    email: email.trim().to_string(),
                    role: MemberRole::Member,
                    ..Default::default()
                });
                id
            }
        };
        if let Some(m) = self.data.members.iter_mut().find(|m| m.id == id) {
            m.invited = false;
        }
        self.data.me = id;
        for c in &mut self.data.channels {
            if c.kind == ChannelKind::Channel && !c.private && !c.members.contains(&id) {
                c.members.push(id);
            }
        }
        self.dirty = true;
    }
}
