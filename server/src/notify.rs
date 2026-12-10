// Telling iPhones about news through Apple's push service.

use super::*;
use wb_net::notice::Lang;

impl Hub {
    /// Merge the copy `member` sent from `device` into the team's copy; tell
    /// everyone when it changed. True when some of its changes were turned
    /// down (and put back), to tell its sender.
    pub(crate) fn push(self: &Arc<Self>, member: u64, device: &str, data: Value) -> bool {
        self.push_from(member, device, data, false)
    }

    /// `push` for a copy the server made for `member` itself (a bot's post,
    /// "joined", the meeting notes): it may carry what only the server puts
    /// on messages (`spaces::SERVER_MESSAGE_KEYS`). `what` names it in the
    /// logs, as a device would.
    pub(crate) fn push_by_server(self: &Arc<Self>, member: u64, what: &str, data: Value) -> bool {
        self.push_from(member, what, data, true)
    }

    fn push_from(self: &Arc<Self>, member: u64, device: &str, data: Value, server: bool) -> bool {
        if !copy_shape_ok(&data) {
            eprintln!(
                "ignored a copy from member {} that isn't a workspace",
                member
            );
            return false;
        }
        let mut data = data;
        wb_sync::make_shareable(&mut data);
        // no change time from the future (see clamp_future)
        spaces::clamp_future(&mut data, now_ms() + FUTURE_SKEW_MS);
        // only conversations this copy has can get new messages from it
        let chans = push::channel_ids(&data);
        // the checks against the team's copy (spaces.rs) are made without
        // holding the workspace's lock, on the copy as it is now; and when
        // someone else still holds that copy (a connection making its
        // update, the save writing it out), the copy this merges into is
        // made here too, rather than by `Arc::make_mut` under the lock.
        // Both count when the team's copy is still that one afterwards:
        // nothing changes it in place while `held` holds it too.
        // (other pushes doing the same hold it too, but don't keep it:
        // only holders beyond them call for a copy)
        let peeking = Peeking::new(&self.peeking);
        let held_by_others =
            |held: &Arc<Value>| Arc::strong_count(held) > 1 + self.peeking.load(Ordering::SeqCst);
        let early = {
            let g = self.state();
            g.canon
                .clone()
                .map(|held| (held, GuardBy::of(&g.saved, member, server)))
        };
        let early = early.map(|(held, by)| {
            let mut checked = data.clone();
            let fix = guard_push(&held, &mut checked, member, &by);
            let fresh = held_by_others(&held).then(|| Arc::new((*held).clone()));
            (held, by, checked, fix, fresh)
        });
        let mut g = self.state();
        let members_before = member_ids(g.canon.as_deref());
        let access_before = huddle_access(g.canon.as_deref());
        // whether someone could be told of new messages: an iPhone, a
        // computer watching, a webhook
        let pushes = self.pusher.is_some() && !g.saved.push.is_empty();
        let outgoing = g.saved.hooks.iter().any(|h| h.kind == "out");
        let told = pushes || outgoing || self.notes.receiver_count() > 0;
        // what else the change could be news about (reactions, tasks,
        // people, goals: news.rs), only when a device could be told
        let scope = news::scope_of(&data);
        let news_before = match &g.canon {
            Some(c) if pushes => Some(news::keys(c, &scope)),
            _ => None,
        };
        let fix = match (early, &g.canon) {
            (Some((held, by, checked, fix, fresh)), Some(c))
                if Arc::ptr_eq(c, &held) && by.still(&g.saved, member) =>
            {
                data = checked;
                // still held by someone else: merged into the copy made above
                if let Some(fresh) = fresh.filter(|_| held_by_others(&held)) {
                    if let Some(m) = g.merged.as_mut() {
                        if m.now.as_ptr() == Arc::as_ptr(&held) {
                            m.now = Arc::downgrade(&fresh);
                        }
                    }
                    g.canon = Some(fresh);
                    #[cfg(test)]
                    COPIED_ASIDE.fetch_add(1, Ordering::Relaxed);
                }
                fix
            }
            // the team's copy changed meanwhile: checked again against it
            _ => match &g.canon {
                Some(c) => guard_push(c, &mut data, member, &GuardBy::of(&g.saved, member, server)),
                None => spaces::PutBack::default(),
            },
        };
        drop(peeking);
        // the messages this change has that the team's copy doesn't: the
        // new ones, once merged (only when someone could be told)
        let unseen = match &g.canon {
            Some(c) if told => Some(push::unseen_messages(c, &data, &chans)),
            _ => None,
        };
        let claimer = g.saved.devices.contains_key(device);
        // the copy this push is merged into, to count what the merge
        // changes on top of the merges before it (`MergedSince`)
        let base = g.canon.as_ref().map(Arc::as_ptr);
        let mut touched = None;
        let changed = match g.canon.as_mut().map(Arc::make_mut) {
            // the workspace comes from the computer that claimed the server
            // (a claim taken over after claim_wait no longer counts)
            None if !claimer => false,
            None => {
                // the owner's first copy brings the workspace
                let mut data = data;
                let owners: Vec<u64> = g
                    .saved
                    .roles
                    .iter()
                    .filter(|(_, r)| **r == Role::Owner)
                    .map(|(m, _)| *m)
                    .collect();
                for m in owners {
                    label_role(&mut data, m, Role::Owner);
                }
                g.canon = Some(Arc::new(data));
                // set up: what proved its maker is done with (auth.rs claim)
                g.saved.seed = None;
                g.saved.seed_key = None;
                g.dirty = true;
                true
            }
            Some(c) => {
                // what the messages and comments this copy deletes said
                // (only those: not every message on every push)
                let deletes: std::collections::HashSet<u64> =
                    wb_sync::json::meta_of(&data).tombs.into_keys().collect();
                let written = spaces::written_marks_within(c, &deletes);
                // (the server keeps no fingerprints: make_shareable empties them)
                let (changed, t) = wb_sync::merge_unhashed_noting(c, &[data]);
                if changed {
                    wb_sync::make_shareable(c);
                }
                // (what goes back to the sender changes more than the merge)
                touched = t.filter(|_| fix.is_empty());
                // what was turned down goes back to its sender with everyone's update
                spaces::put_back(c, &fix);
                if changed {
                    let now = now_ms();
                    let after = (!written.is_empty()).then(|| {
                        let gone: std::collections::HashSet<u64> =
                            written.keys().copied().collect();
                        spaces::written_ids_among(c, &gone)
                    });
                    let graves = &mut g.saved.graves;
                    if let Some(after) = after {
                        for (id, mark) in written {
                            if !after.contains(&id) {
                                graves.insert(id, (mark, now));
                            }
                        }
                    }
                    let trashed = &mut g.saved.trashed;
                    for id in &fix.trashed {
                        trashed.insert(*id, (member, now));
                    }
                    // (a year of deletes: looked through once an hour, not
                    // on every change; one kept an hour longer changes nothing)
                    if now - g.graves_pruned >= GRAVES_PRUNED_EVERY {
                        let fresh = |t: i64| now - t < GRAVE_DAYS * 86_400_000;
                        g.saved.graves.retain(|_, (_, t)| fresh(*t));
                        g.saved.trashed.retain(|_, (_, t)| fresh(*t));
                        g.graves_pruned = now;
                    }
                }
                changed || !fix.is_empty()
            }
        };
        // what this merge changed counts on top of the merges since the
        // last revision when it started from where they left off
        let now = g.canon.as_ref().map(Arc::downgrade);
        g.merged = match (g.merged.take(), touched, base, now) {
            (Some(mut m), Some(t), Some(base), Some(now)) if m.now.as_ptr() == base => {
                m.touched.add(&t);
                m.now = now;
                Some(m)
            }
            _ => None,
        };
        if changed {
            if let (Some(unseen), Some(canon)) = (&unseen, &g.canon) {
                let now = now_ms() / 1000;
                let is_new = |i: u64| unseen.contains(&i);
                let mut notes = if unseen.is_empty() {
                    vec![]
                } else {
                    push::notes_where(canon, &is_new, Some(&chans), &[member], now)
                };
                if !notes.is_empty() {
                    // watch connections (ws.rs) pick out their member's
                    let _ = self.notes.send(Arc::new(notes.clone()));
                }
                if let Some(nb) = &news_before {
                    let saved = &g.saved;
                    let manages = |m: u64| matches!(saved.role_of(m), Role::Owner | Role::Admin);
                    notes.extend(news::notes(canon, nb, &scope, &[member], &manages, now));
                }
                self.notify(&g.saved, notes);
                if outgoing && !unseen.is_empty() {
                    let new = push::new_messages_where(canon, &is_new, Some(&chans));
                    let hub = self.clone();
                    // (not under the lock: posting an answer merges again)
                    jobs::run("hooks-out", move || hub.hooks_out(new));
                }
            }
            // the update is made after letting go of the workspace (it reads
            // through the whole copy), in turn with the other revisions
            let new = self.next_revision(&mut g, false);
            let people_changed = member_ids(g.canon.as_deref()) != members_before;
            let access_changed = huddle_access(g.canon.as_deref()) != access_before;
            let mut order = self.order();
            drop(g);
            order.send(new, &self.updates);
            drop(order);
            // someone added or removed people: owners and admins see the new list
            if people_changed {
                let _ = self.access.send(EVERYONE);
            }
            // someone may no longer be in a huddle they are in
            if access_changed {
                self.recheck_huddles();
            }
        }
        fix.refused
    }

    /// Send `notes` to the devices of their members that have a push token
    /// and aren't connected, MAX_PER_DEVICE each at most, on the job threads.
    pub(crate) fn notify(self: &Arc<Self>, saved: &Saved, notes: Vec<push::Note>) {
        if self.pusher.is_none() || notes.is_empty() {
            return;
        }
        let online = self.online.locked().clone();
        // a computer hearing of them on a watch connection shows them itself
        let watching = self.watching.locked().clone();
        // each device's notifications, sent in order
        let mut per_device: BTreeMap<String, Vec<(push::PushToken, Value)>> = BTreeMap::new();
        for (device, tok) in &saved.push {
            let Some(d) = saved.devices.get(device) else {
                continue;
            };
            if online.get(device).is_some_and(|n| *n > 0)
                || watching.get(device).is_some_and(|n| *n > 0)
            {
                continue;
            }
            // what this phone asked to be told about
            let now = now_ms() / 1000;
            let list = match tok.prefs.as_ref().filter(|p| p.lang.is_some()) {
                // an app that says its language: the Mac app's own notices,
                // in its words
                Some(prefs) => {
                    let mine: Vec<(push::Kind, Value)> = notes
                        .iter()
                        .filter(|n| n.member == d.member)
                        .filter_map(|n| {
                            let (kind, p) = push::device_payload(n, prefs, now)?;
                            // a huddle they are already in on another app
                            // doesn't ring their phone
                            let joined =
                                kind == push::Kind::Huddle && self.in_call(n.member, n.channel);
                            (!joined).then_some((kind, p))
                        })
                        .collect();
                    push::batch_words(mine, Lang::of(prefs.lang.as_deref()))
                }
                None => {
                    let mine: Vec<&push::Note> = notes
                        .iter()
                        .filter(|n| {
                            n.member == d.member && push::wanted(n, tok.prefs.as_ref(), now)
                        })
                        .collect();
                    push::batch(&mine)
                }
            };
            for mut p in list {
                // the phone's name for this workspace: a tap opens it
                if let Some(ws) = &tok.workspace {
                    p["ws"] = json!(ws);
                }
                per_device
                    .entry(device.clone())
                    .or_default()
                    .push((tok.clone(), p));
            }
        }
        self.send_pushes(per_device);
    }

    /// Send each device its notifications in order, on the job threads;
    /// forget a device's token when APNs says the app is gone.
    /// They wait in `pushes_waiting` for the one job sending them: what
    /// comes in while it sends goes in its next batch, so a busy moment
    /// makes bigger batches rather than more of them. Each batch goes in
    /// rounds, every device's first, then every device's second..., each
    /// round together (`Sender::send_all`: one curl, one connection).
    fn send_pushes(self: &Arc<Self>, per_device: BTreeMap<String, Vec<(push::PushToken, Value)>>) {
        if self.pusher.is_none() || per_device.is_empty() {
            return;
        }
        let mut w = self.pushes_waiting.locked();
        for (device, list) in per_device {
            w.lists.entry(device).or_default().extend(list);
        }
        if w.sending {
            return;
        }
        w.sending = true;
        drop(w);
        let hub = self.clone();
        jobs::run(&format!("push:{}", self.home.display()), move || {
            hub.send_waiting_pushes()
        });
    }

    /// The job of `send_pushes`: sends what waits until nothing does.
    fn send_waiting_pushes(&self) {
        let Some(sender) = self.pusher.clone() else {
            return;
        };
        loop {
            let lists = {
                let mut w = self.pushes_waiting.locked();
                if w.lists.is_empty() {
                    w.sending = false;
                    return;
                }
                std::mem::take(&mut w.lists)
            };
            let mut lists: Vec<(String, std::collections::VecDeque<_>)> = lists
                .into_iter()
                .map(|(d, l)| (d, l.into_iter().collect()))
                .collect();
            loop {
                let round: Vec<(String, push::PushToken, Value)> = lists
                    .iter_mut()
                    .filter_map(|(d, l)| l.pop_front().map(|(t, p)| (d.clone(), t, p)))
                    .collect();
                if round.is_empty() {
                    break;
                }
                let items: Vec<push::Item> = round
                    .iter()
                    .map(|(_, t, p)| push::Item {
                        platform: &t.platform,
                        env: &t.env,
                        token: &t.token,
                        payload: p,
                    })
                    .collect();
                let outcomes = sender.send_all(&items);
                for ((device, tok, _), outcome) in round.iter().zip(outcomes) {
                    match outcome {
                        push::Outcome::Sent => {}
                        push::Outcome::Gone => {
                            // the app was removed (or the token was never good): forget it
                            let mut g = self.state();
                            if g.saved
                                .push
                                .get(device)
                                .is_some_and(|t| t.token == tok.token)
                            {
                                g.saved.push.remove(device);
                                g.dirty = true;
                            }
                        }
                        push::Outcome::Failed(why) => {
                            eprintln!("couldn't send a notification to device {}: {}", device, why)
                        }
                    }
                }
            }
        }
    }

    /// `member`'s reading state changed by `part` (mine.rs): their iPhones
    /// that aren't connected hear of it in a moment (`read_push_tick`), once
    /// for a burst of changes (reading one conversation after another).
    pub(crate) fn read_changed(&self, member: u64, part: &Value) {
        if self.pusher.is_none() || part.as_object().is_none_or(|o| o.is_empty()) {
            return;
        }
        let now = std::time::Instant::now();
        let mut g = self.read_pending.locked();
        match g.get_mut(&member) {
            Some(p) => {
                wb_sync::mine::merge(&mut p.part, part);
                p.last = now;
            }
            None => {
                g.insert(
                    member,
                    ReadPending {
                        part: part.clone(),
                        first: now,
                        last: now,
                    },
                );
            }
        }
    }

    /// Once a second: the reading state that stayed the same for
    /// `read_quiet` (or has waited READ_PUSH_MAX_WAIT) goes to its member's
    /// iPhones that aren't connected, as a quiet push (`push::read_payload`).
    /// A connected one has it already (`mine_part`).
    pub(crate) fn read_push_tick(self: &Arc<Self>) {
        let now = std::time::Instant::now();
        let due: BTreeMap<u64, Value> = {
            let mut g = self.read_pending.locked();
            if g.is_empty() {
                return;
            }
            let ready: Vec<u64> = g
                .iter()
                .filter(|(_, p)| {
                    now - p.last >= self.read_quiet || now - p.first >= READ_PUSH_MAX_WAIT
                })
                .map(|(m, _)| *m)
                .collect();
            ready
                .into_iter()
                .filter_map(|m| g.remove(&m).map(|p| (m, p.part)))
                .collect()
        };
        if due.is_empty() {
            return;
        }
        let online = self.online.locked().clone();
        let watching = self.watching.locked().clone();
        let mut per_device: BTreeMap<String, Vec<(push::PushToken, Value)>> = BTreeMap::new();
        {
            let g = self.state();
            for (device, tok) in &g.saved.push {
                if tok.platform != "ios"
                    || online.get(device).is_some_and(|n| *n > 0)
                    || watching.get(device).is_some_and(|n| *n > 0)
                {
                    continue;
                }
                let Some(part) = g.saved.devices.get(device).and_then(|d| due.get(&d.member))
                else {
                    continue;
                };
                let mut p = push::read_payload(part);
                // the phone's name for this workspace: its state, not another's
                if let Some(ws) = &tok.workspace {
                    p["ws"] = json!(ws);
                }
                per_device
                    .entry(device.clone())
                    .or_default()
                    .push((tok.clone(), p));
            }
        }
        self.send_pushes(per_device);
    }

    /// The choices kept with `device`'s push token, while it is `token`.
    pub(crate) fn push_prefs(&self, device: &str, token: &str) -> Option<wb_net::PushPrefs> {
        let g = self.state();
        let t = g.saved.push.get(device)?;
        if t.token.eq_ignore_ascii_case(token.trim()) {
            t.prefs.clone()
        } else {
            None
        }
    }

    /// A device's push token (`push_token`), and its name for this workspace.
    pub(crate) fn set_push_token(
        &self,
        device: &str,
        token: &str,
        platform: &str,
        env: &str,
        workspace: Option<&str>,
        prefs: Option<wb_net::PushPrefs>,
    ) {
        let mut g = self.state();
        if g.saved
            .set_push_token(device, token, platform, env, workspace, prefs)
        {
            g.dirty = true;
        }
    }
}

/// Notifications waiting for `Hub::send_pushes`'s job.
#[derive(Default)]
pub(crate) struct PushesWaiting {
    /// device -> its notifications, in order
    lists: BTreeMap<String, Vec<(push::PushToken, Value)>>,
    /// a job is sending (and takes what comes in meanwhile)
    sending: bool,
}

/// How often a change lets go of deletes older than GRAVE_DAYS (ms).
const GRAVES_PRUNED_EVERY: i64 = 3_600_000;

/// Tests: how many pushes merged into a copy made outside the lock.
#[cfg(test)]
pub(crate) static COPIED_ASIDE: AtomicUsize = AtomicUsize::new(0);

/// A push between taking the team's copy to check against and merging
/// into it (`Hub::peeking`).
struct Peeking<'a>(&'a AtomicUsize);

impl<'a> Peeking<'a> {
    fn new(n: &'a AtomicUsize) -> Peeking<'a> {
        n.fetch_add(1, Ordering::SeqCst);
        Peeking(n)
    }
}

impl Drop for Peeking<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// The longest a member's changed reading state waits for a quiet moment
/// before it goes to their phones anyway.
pub(crate) const READ_PUSH_MAX_WAIT: std::time::Duration = std::time::Duration::from_secs(60);
/// How long a member's reading state stays the same before it goes to their
/// phones (`Options::read_push_quiet`).
pub const READ_PUSH_QUIET: std::time::Duration = std::time::Duration::from_secs(10);

/// A member's reading state that changed and hasn't gone to their phones yet.
pub(crate) struct ReadPending {
    /// what changed, all of it since the last push
    part: Value,
    first: std::time::Instant,
    last: std::time::Instant,
}
