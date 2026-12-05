// My reading state and notification choices kept in step with my other
// devices (an iPhone, another Mac) through the team server: where I've read
// up to in each conversation, Inbox rows moved to Later or Cleared, replies
// marked read, my notification settings, my categories of channels in
// the sidebar, my favorites (the sidebar's and starred items) and the AI
// chats I haven't shared (`sync::mine`).

use super::*;
use crate::sync::mine::{self, MineView};
use std::collections::{BTreeMap, BTreeSet};

/// How often (seconds) my reading state is looked at for changes to send.
const MINE_EVERY: f64 = 1.0;

impl App {
    /// What this computer has, as `sync::mine` takes it.
    pub(crate) fn mine_view(&self) -> MineView {
        let e = &self.data.extra;
        let mut v = MineView {
            replies_seen: e.replies_seen,
            inbox_cleared: e.inbox_cleared.iter().cloned().collect(),
            inbox_later: e.inbox_later.iter().cloned().collect(),
            replies_read: e.replies_read.iter().cloned().collect(),
            favorites: self.favorite_keys(),
            starred: e.starred.clone(),
            ..Default::default()
        };
        // a favorite from a newer app that this one can't show stays one
        for (k, f) in e
            .mine_sync
            .get("favorites")
            .and_then(|f| f.as_object())
            .into_iter()
            .flatten()
        {
            let on = f.get("on").and_then(|o| o.as_bool()) == Some(true);
            if on && serde_json::from_str::<crate::model::Location>(k).is_err() {
                v.favorites.push(k.clone());
            }
        }
        for c in &self.data.channels {
            if c.last_read > 0 {
                v.read.insert(c.id, c.last_read);
            }
        }
        let notify = serde_json::to_value(&e.notify).unwrap_or_default();
        v.settings
            .insert("notify".into(), mine::setting_value("notify", &notify));
        v.settings
            .insert("muted_until".into(), serde_json::json!(e.muted_until));
        v.settings.insert(
            "channel_groups".into(),
            serde_json::to_value(&e.channel_groups).unwrap_or_default(),
        );
        for c in self.my_own_ai_chats() {
            if let Ok(c) = serde_json::to_value(c) {
                v.ai_chats.insert(c_id(&c), c);
            }
        }
        v
    }

    /// My sidebar favorites as `sync::mine` keys them (`{"Space":5}`).
    fn favorite_keys(&self) -> Vec<String> {
        self.data
            .favorites
            .iter()
            .map(|l| mine::fav_key(&serde_json::to_value(l).unwrap_or_default()))
            .collect()
    }

    /// My AI chats that only I can see: kept in step with my other devices.
    fn my_own_ai_chats(&self) -> impl Iterator<Item = &crate::model::AiChat> {
        let me = self.data.me;
        self.data
            .extra
            .ai_chats
            .iter()
            .filter(move |c| c.personal && c.by == me)
    }

    /// Sends `part` (my state, whole or what changed) in messages small
    /// enough for the server (`mine::split`).
    fn send_mine_part(&self, part: &serde_json::Value) {
        if let Some(net) = &self.sync_rt.net {
            for p in mine::split(part, mine::MAX_SEND) {
                net.send(NetMsg::Mine { data: p });
            }
        }
    }

    /// A fingerprint of what `mine_view` is made of, worked out without
    /// copying any of it: when it is the same as last time, nothing changed
    /// to send.
    fn mine_fingerprint(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        /// Feeds JSON text straight into the hasher.
        struct Feed<'a>(&'a mut std::collections::hash_map::DefaultHasher);
        impl std::io::Write for Feed<'_> {
            fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
                self.0.write(b);
                Ok(b.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let e = &self.data.extra;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for c in &self.data.channels {
            (c.id, c.last_read).hash(&mut h);
        }
        e.replies_seen.hash(&mut h);
        e.inbox_cleared.hash(&mut h);
        e.inbox_later.hash(&mut h);
        e.replies_read.hash(&mut h);
        e.muted_until.hash(&mut h);
        // what my devices agreed on, started over (a workspace joined)
        e.mine_sync.is_null().hash(&mut h);
        let _ = serde_json::to_writer(Feed(&mut h), &e.notify);
        let _ = serde_json::to_writer(Feed(&mut h), &e.channel_groups);
        let _ = serde_json::to_writer(Feed(&mut h), &self.data.favorites);
        e.starred.hash(&mut h);
        for c in self.my_own_ai_chats() {
            let _ = serde_json::to_writer(Feed(&mut h), c);
        }
        h.finish()
    }

    /// Once a second while connected: send my reading state when it
    /// changed here.
    pub(crate) fn mine_tick(&mut self, now: f64) {
        if !self.sync_rt.mine_ok || now - self.sync_rt.mine_checked < MINE_EVERY {
            return;
        }
        self.sync_rt.mine_checked = now;
        let print = self.mine_fingerprint();
        if self.sync_rt.mine_print == Some(print) {
            return;
        }
        self.send_mine();
        self.sync_rt.mine_print = Some(print);
    }

    /// Send what changed here since my devices last agreed.
    pub(crate) fn send_mine(&mut self) {
        if self.sync_rt.net.is_none() {
            return;
        }
        let known = &self.data.extra.mine_sync;
        let out = mine::collect(
            &self.mine_view(),
            known,
            chrono::Utc::now().timestamp_millis(),
        );
        if &out == known {
            return;
        }
        // only what changed: the server merges entry by entry (and has the
        // rest, or gets it back after the next welcome; see take_mine)
        self.send_mine_part(&mine::changes(&out, known));
        self.data.extra.mine_sync = out;
        self.save_soon();
    }

    /// The server sent what changed in my reading state (`mine_part`): the
    /// rest is as my devices last agreed, so the whole of it is that with
    /// this in it.
    pub(crate) fn take_mine_part(&mut self, part: serde_json::Value) {
        // on a tie the server's stays
        let mut theirs = part;
        mine::merge(&mut theirs, &self.data.extra.mine_sync);
        self.take_mine(theirs);
    }

    /// The server sent my reading state (after welcome, and when another
    /// device of mine changed it): take it in, and send back what this
    /// computer has that is newer.
    pub(crate) fn take_mine(&mut self, theirs: serde_json::Value) {
        self.sync_rt.mine_ok = true;
        let ours = mine::collect(
            &self.mine_view(),
            &self.data.extra.mine_sync,
            chrono::Utc::now().timestamp_millis(),
        );
        // on a tie the server's stays
        let mut merged = theirs.clone();
        mine::merge(&mut merged, &ours);
        let changed = self.apply_mine(&mine::resolve(&merged));
        // what the server lacks: also what a send that never arrived (the
        // connection broke) had
        let newer_here = mine::changes(&merged, &theirs);
        self.data.extra.mine_sync = merged;
        if newer_here.as_object().is_some_and(|o| !o.is_empty()) {
            self.send_mine_part(&newer_here);
        }
        // what the next look compares against moved: look again
        self.sync_rt.mine_print = None;
        if changed {
            // what is worked out from it (the Inbox rows) is worked out
            // again: rows can move without any count changing
            self.data_changed();
            self.notify_rt.pending = true;
        }
        self.save_soon();
    }

    /// Take a merged view into this workspace. True when anything changed.
    pub(crate) fn apply_mine(&mut self, v: &MineView) -> bool {
        let mut changed = false;
        for c in self.data.channels.iter_mut() {
            let Some(&read) = v.read.get(&c.id) else {
                continue;
            };
            if read == c.last_read {
                continue;
            }
            let lower = read < c.last_read;
            c.last_read = read;
            // read on another device: what's up to there is seen here too;
            // marked unread there: what's after it is new here again
            if let Some(seen) = self.data.extra.chat_seen.get(&c.id) {
                let now_seen = SeenIds::of(
                    c.messages
                        .iter()
                        .filter(|m| m.ts <= read || (!lower && seen.has(m.id)))
                        .map(|m| (m.id, m.ts)),
                );
                self.data.extra.chat_seen.insert(c.id, now_seen);
            }
            changed = true;
        }
        // my favorites as my devices agreed on them: the ones here keep
        // their order, new ones go at the end (one this app can't show is
        // left out)
        let have = self.favorite_keys();
        if have != v.favorites {
            let favorites: Vec<crate::model::Location> = mine::in_order(&have, &v.favorites)
                .iter()
                .filter_map(|k| serde_json::from_str(k).ok())
                .collect();
            if favorites != self.data.favorites {
                self.data.favorites = favorites;
                changed = true;
            }
        }
        let e = &mut self.data.extra;
        if e.starred != v.starred {
            let starred = mine::in_order(&e.starred, &v.starred);
            if starred != e.starred {
                e.starred = starred;
                changed = true;
            }
        }
        if v.replies_seen > e.replies_seen {
            e.replies_seen = v.replies_seen;
            changed = true;
        }
        for (list, want) in [
            (&mut e.inbox_cleared, &v.inbox_cleared),
            (&mut e.inbox_later, &v.inbox_later),
            (&mut e.replies_read, &v.replies_read),
        ] {
            let have: std::collections::BTreeSet<String> = list.iter().cloned().collect();
            if &have != want {
                *list = mine::keep_order(list, want);
                changed = true;
            }
        }
        if let Some(n) = v.settings.get("notify") {
            let mut n = n.clone();
            if let Some(o) = n.as_object_mut() {
                // what stays on this computer
                for k in mine::NOTIFY_LOCAL {
                    let here = serde_json::to_value(&e.notify)
                        .ok()
                        .and_then(|h| h.get(*k).cloned());
                    if let Some(h) = here {
                        o.insert(k.to_string(), h);
                    }
                }
            }
            if let Ok(n) = serde_json::from_value::<crate::model::NotifySettings>(n) {
                if serde_json::to_value(&n).ok() != serde_json::to_value(&e.notify).ok() {
                    e.notify = n;
                    changed = true;
                }
            }
        }
        if let Some(m) = v.settings.get("muted_until").and_then(|m| m.as_i64()) {
            if m != e.muted_until {
                e.muted_until = m;
                changed = true;
            }
        }
        if let Some(g) = v.settings.get("channel_groups") {
            if let Ok(g) = serde_json::from_value::<Vec<crate::model::ChannelGroup>>(g.clone()) {
                if g != e.channel_groups {
                    e.channel_groups = g;
                    changed = true;
                }
            }
        }
        if self.apply_my_ai_chats(&v.ai_chats) {
            changed = true;
        }
        changed
    }

    /// Takes in my AI chats as my devices agreed on them: the view has every
    /// one this computer has (`collect` put them in), so one missing from it
    /// was deleted or shared on another device since. True when anything
    /// changed.
    fn apply_my_ai_chats(&mut self, want: &BTreeMap<u64, serde_json::Value>) -> bool {
        let me = self.data.me;
        let mut changed = false;
        let chats = &mut self.data.extra.ai_chats;
        let before = chats.len();
        chats.retain(|c| !(c.personal && c.by == me) || want.contains_key(&c.id));
        let gone = chats.len() != before;
        for (id, c) in want {
            let Ok(c) = serde_json::from_value::<crate::model::AiChat>(c.clone()) else {
                continue;
            };
            if !(c.personal && c.by == me && c.id == *id) {
                continue;
            }
            match chats.iter_mut().find(|h| h.id == *id) {
                // shared meanwhile: the team's copy stays
                Some(h) if !h.personal => {}
                Some(h) => {
                    if *h != c {
                        *h = c;
                        changed = true;
                    }
                }
                None => {
                    chats.push(c);
                    changed = true;
                }
            }
        }
        if gone {
            changed = true;
            let ids: BTreeSet<u64> = chats.iter().map(|c| c.id).collect();
            if self.ai.open.is_some_and(|o| !ids.contains(&o))
                && !self.ai.chat.iter().any(|q| Some(q.chat) == self.ai.open)
            {
                self.ai.open = None;
            }
        }
        changed
    }
}

/// The id in an AI chat as JSON.
fn c_id(c: &serde_json::Value) -> u64 {
    c.get("id").and_then(|i| i.as_u64()).unwrap_or(0)
}
