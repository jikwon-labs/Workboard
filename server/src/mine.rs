// Each person's own reading state, notification choices, favorites and
// unshared AI chats, kept in step between their devices (`wb_sync::mine`): the server
// keeps the merged state of every member and sends it only to that member's
// connections.

use super::*;

/// The most a member's state may grow to (bytes of JSON); a bigger one is
/// not taken. Thousands of Inbox rows fit well within it.
pub(crate) const MAX_MINE: usize = 4 * 1024 * 1024;

/// The most the server keeps for one member (bytes of JSON). Entries are
/// only ever added (a row cleared and put back, an AI chat deleted, stays
/// as an entry so other devices hear of it), so pieces that each fit
/// MAX_MINE could otherwise grow it, and mine.json, without end.
pub(crate) const MAX_MINE_KEPT: usize = 16 * 1024 * 1024;

/// How long an entry that only says something is gone (`prune_mine`) is
/// kept once the state is too big: long enough for a device that was away
/// to have heard of it.
pub(crate) const MINE_GONE_DAYS: i64 = 90;

impl Hub {
    /// What the server keeps for `member` (`{}` when nothing yet), as the
    /// `mine` message sent after welcome.
    pub(crate) fn mine_for(&self, member: u64) -> String {
        let g = self.state();
        let data = g.saved.mine.get(&member).cloned();
        drop(g);
        mine_json(data.as_deref().unwrap_or(&json!({})))
    }

    /// `member`'s app sent its state, whole or only what changed: merge it
    /// into what the server keeps and, when that changed, send the result
    /// to all their connections (this one too; apps that take parts get
    /// only what changed). When it didn't change but the app lacks some of
    /// it, the answer to this connection alone: the whole state, or for an
    /// app that takes parts (`parts`), the entries it sent that the server
    /// has newer.
    pub(crate) fn take_mine(&self, member: u64, data: &Value, parts: bool) -> Option<String> {
        if !data.is_object() || !json_fits(data, MAX_MINE) {
            return None;
        }
        // what stays on a device (the apps never send it) isn't kept
        let stripped;
        let data = if data.get(wb_sync::mine::COLLECTED).is_some() {
            stripped = wb_sync::mine::sendable(data);
            &stripped
        } else {
            data
        };
        let (merged, part) = {
            let mut g = self.state();
            // near the most kept: what is long gone goes first, and a merge
            // that would still make it too big isn't taken (what the app
            // has stays there; what the server had stays as it was)
            let inner = &mut *g;
            if let Some(kept) = inner.saved.mine.get_mut(&member) {
                if !json_fits(kept, MAX_MINE_KEPT - MAX_MINE) {
                    let pruned = prune_mine(Arc::make_mut(kept), now_ms());
                    let full = !json_fits(kept, MAX_MINE_KEPT - MAX_MINE) && {
                        let mut trial = (**kept).clone();
                        wb_sync::mine::merge(&mut trial, data);
                        !json_fits(&trial, MAX_MINE_KEPT)
                    };
                    if pruned {
                        inner
                            .mine_due
                            .get_or_insert_with(|| std::time::Instant::now() + MINE_WAIT);
                    }
                    if full {
                        eprintln!(
                            "member {}'s own state would be over {} bytes: not taken",
                            member, MAX_MINE_KEPT
                        );
                        return None;
                    }
                }
            }
            let kept = g
                .saved
                .mine
                .entry(member)
                .or_insert_with(|| Arc::new(json!({})));
            // a merge changes only the entries sent
            let before = entries_of(kept, data);
            // (copied only when a connection still holds the last one)
            if !wb_sync::mine::merge(Arc::make_mut(kept), data) {
                if !parts {
                    return (**kept != *data).then(|| mine_json(kept));
                }
                let stale = wb_sync::mine::changes(&entries_of(kept, data), data);
                return stale
                    .as_object()
                    .is_some_and(|o| !o.is_empty())
                    .then(|| mine_part_json(&stale));
            }
            let part = wb_sync::mine::changes(&entries_of(kept, data), &before);
            let merged = kept.clone();
            g.mine_due
                .get_or_insert_with(|| std::time::Instant::now() + MINE_WAIT);
            (merged, part)
        };
        // their phones that aren't connected hear of it in a moment (not of
        // AI chats: the iPhone app has none)
        if part.get("ai_chats").is_some() {
            let mut reading = part.clone();
            if let Some(o) = reading.as_object_mut() {
                o.remove("ai_chats");
            }
            self.read_changed(member, &reading);
        } else {
            self.read_changed(member, &part);
        }
        // nobody listening is fine
        let _ = self.mines.send((member, merged, Some(Arc::new(part))));
        None
    }
}

/// Take out of `state` the entries that only say something is gone or
/// back where it belongs, changed more than MINE_GONE_DAYS before `now`
/// (milliseconds): Inbox rows put back, replies marked unread again,
/// favorites taken away, AI chats deleted. Nothing a person has (a read
/// position, a row in Later or Cleared, a setting, a favorite, a chat)
/// goes. True when something went.
pub(crate) fn prune_mine(state: &mut Value, now: i64) -> bool {
    let before = now - MINE_GONE_DAYS * 86_400_000;
    let mut gone = false;
    for (part, empty) in [
        (
            "inbox",
            &(|e: &Value| e.get("tab").and_then(|t| t.as_str()) == Some(""))
                as &dyn Fn(&Value) -> bool,
        ),
        ("replies_read", &|e: &Value| {
            e.get("on").and_then(|o| o.as_bool()) == Some(false)
        }),
        ("favorites", &|e: &Value| {
            e.get("on").and_then(|o| o.as_bool()) == Some(false)
        }),
        ("starred", &|e: &Value| {
            e.get("on").and_then(|o| o.as_bool()) == Some(false)
        }),
        ("ai_chats", &|e: &Value| {
            e.get("gone").and_then(|g| g.as_bool()) == Some(true)
        }),
    ] {
        let Some(entries) = state.get_mut(part).and_then(|p| p.as_object_mut()) else {
            continue;
        };
        let n = entries.len();
        entries.retain(|_, e| {
            let at = e.get("at").and_then(|a| a.as_i64()).unwrap_or(0);
            !(empty(e) && at < before)
        });
        gone |= entries.len() != n;
    }
    gone
}

/// Whether `data` written as JSON takes at most `max` bytes: counted
/// without writing it anywhere, and given up as soon as it is over.
pub(crate) fn json_fits(data: &Value, max: usize) -> bool {
    struct Count(usize, usize);
    impl std::io::Write for Count {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0 += buf.len();
            if self.0 > self.1 {
                return Err(std::io::Error::other("too big"));
            }
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    serde_json::to_writer(Count(0, max), data).is_ok()
}

/// The parts and entries of `state` that `sent` has (a state, whole or
/// only what changed).
fn entries_of(state: &Value, sent: &Value) -> Value {
    let mut out = serde_json::Map::new();
    for (k, v) in sent.as_object().into_iter().flatten() {
        let Some(have) = state.get(k) else {
            continue;
        };
        match (v.as_object(), have.as_object()) {
            (Some(entries), Some(theirs)) if k != "replies_seen" => {
                let e: serde_json::Map<String, Value> = entries
                    .keys()
                    .filter_map(|e| Some((e.clone(), theirs.get(e)?.clone())))
                    .collect();
                out.insert(k.clone(), Value::Object(e));
            }
            _ => {
                out.insert(k.clone(), have.clone());
            }
        }
    }
    Value::Object(out)
}

/// `Msg::MinePart` for `data`, written from a borrowed copy.
pub(crate) fn mine_part_json(data: &Value) -> String {
    #[derive(Serialize)]
    #[serde(tag = "type", rename = "mine_part")]
    struct MinePart<'a> {
        data: &'a Value,
    }
    serde_json::to_string(&MinePart { data }).unwrap_or_default()
}

/// `Msg::Mine` for `data`, written from a borrowed copy.
pub(crate) fn mine_json(data: &Value) -> String {
    #[derive(Serialize)]
    #[serde(tag = "type", rename = "mine")]
    struct Mine<'a> {
        data: &'a Value,
    }
    serde_json::to_string(&Mine { data }).unwrap_or_default()
}
