// One person's own reading state, notification choices, favorites and AI
// chats, kept in step between that person's devices (a Mac and an iPhone)
// through the team server, and never shown to anyone else.
//
// Each app turns what it has into a small "view" (`MineView`): where it has
// read up to in each conversation, its Inbox rows moved to Later or Cleared,
// replies marked read, its notification settings, and its sidebar favorites
// and starred items. `collect` compares the
// view with the last state both sides agreed on (`known`) and stamps what
// changed here since; `merge` puts two such states together; `resolve` turns
// one back into a view for the app to take in. The server keeps the merged
// state of each member and sends it to their other devices (`mine` messages).
//
// How two changes are put together:
// - read positions (`read`, per conversation): the newest change wins, so
//   "Mark unread" (a lower position) holds; at the same moment the later
//   position;
// - `replies_seen`: the later one;
// - Inbox rows (`inbox`) and replies marked read (`replies_read`): row by row,
//   the newest change wins, so clearing one row on the Mac and another on the
//   iPhone keeps both;
// - settings (`set`, each whole: notifications, "Pause notifications", the
//   sidebar's categories of channels): the newest change wins;
// - AI chats I haven't shared (`ai_chats`, chat by chat, each whole): the
//   newest change wins; a deleted (or shared) one stays as `gone`, so a
//   device that still has it doesn't bring it back;
// - favorites (`favorites`: the sidebar's, each a Location as JSON text,
//   `{"Space":5}`; `starred`: starred tasks, docs, dashboards, whiteboards
//   and forms, "task:5"): item by item, the newest change wins, so starring
//   one on the Mac and another on the iPhone keeps both, and un-starring
//   holds. New ones go at the end, in the order they were starred.
// A tie goes to the side that already had it (the server's copy on the
// server, the server's copy in the app), so the first device to bring a
// value keeps it. What a device has before it ever agreed with the server
// (`known` empty: just updated, or just joined) is stamped 0, so it never
// undoes a change made on another device since. The same goes for the
// favorites until this device has collected them once itself (`collected`,
// kept in its own copy of the state and never sent): until then its `known`
// may hold only what an older version of the app passed along, so what it
// has is stamped 0 and nothing it lacks counts as un-starred, and updating
// a device never wipes another device's favorites. Parts a newer app adds
// are passed along untouched.
//
// The iPhone app has the same in Swift (WorkboardKit/Mine.swift).

use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};

/// The settings kept in step, each as one value (`set`). `channel_groups`:
/// my categories of channels in the Mac app's sidebar (the iPhone app has
/// none and leaves it out).
pub const MINE_SETTINGS: &[&str] = &["notify", "muted_until", "channel_groups"];

/// Fields of `notify` that stay on each device: the clock notices it has
/// already shown (each device shows its own) and those it handed to the
/// system to show later.
pub const NOTIFY_LOCAL: &[&str] = &["fired", "scheduled"];

/// The favorites kept in step item by item: the sidebar's (`favorites`)
/// and starred items (`extra.starred`).
pub const MINE_LISTS: &[&str] = &["favorites", "starred"];

/// In a device's own copy of the agreed state only (never sent, see
/// `sendable`): the parts of `MINE_LISTS` this device has collected itself.
pub const COLLECTED: &str = "collected";

/// A sidebar favorite (a Location as serde writes it: `{"Space":5}`,
/// `"Home"`) as its key in `favorites`: compact JSON, as both apps write it.
pub fn fav_key(loc: &Value) -> String {
    serde_json::to_string(loc).unwrap_or_default()
}

/// What one device has, in the shape both apps build.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MineView {
    /// conversation id -> where I've read up to (message time, seconds)
    pub read: BTreeMap<u64, i64>,
    pub replies_seen: i64,
    pub inbox_cleared: BTreeSet<String>,
    pub inbox_later: BTreeSet<String>,
    pub replies_read: BTreeSet<String>,
    /// setting -> value; a setting this device doesn't have is left out
    pub settings: BTreeMap<String, Value>,
    /// chat id -> my AI chat that only I can see (`extra.ai_chats` with
    /// `personal`), as the workspace file has it
    pub ai_chats: BTreeMap<u64, Value>,
    /// my sidebar favorites (top-level `favorites`), each as `fav_key`, in
    /// this device's order
    pub favorites: Vec<String>,
    /// my starred items (`extra.starred`: "task:5", "doc:7"...), in this
    /// device's order
    pub starred: Vec<String>,
}

impl MineView {
    /// The view of a whole workspace file (`data.json`, the iPhone's copy).
    pub fn of_data(data: &Value) -> MineView {
        let mut v = MineView::default();
        for c in data
            .get("channels")
            .and_then(|c| c.as_array())
            .into_iter()
            .flatten()
        {
            let id = c.get("id").and_then(|i| i.as_u64());
            let read = c.get("last_read").and_then(|r| r.as_i64()).unwrap_or(0);
            if let (Some(id), true) = (id, read > 0) {
                v.read.insert(id, read);
            }
        }
        let extra = data.get("extra");
        let list = |k: &str| -> BTreeSet<String> {
            extra
                .and_then(|e| e.get(k))
                .and_then(|l| l.as_array())
                .into_iter()
                .flatten()
                .filter_map(|s| s.as_str().map(String::from))
                .collect()
        };
        v.favorites = data
            .get("favorites")
            .and_then(|f| f.as_array())
            .into_iter()
            .flatten()
            .map(fav_key)
            .collect();
        v.starred = extra
            .and_then(|e| e.get("starred"))
            .and_then(|l| l.as_array())
            .into_iter()
            .flatten()
            .filter_map(|s| s.as_str().map(String::from))
            .collect();
        v.inbox_cleared = list("inbox_cleared");
        v.inbox_later = list("inbox_later");
        v.replies_read = list("replies_read");
        v.replies_seen = extra
            .and_then(|e| e.get("replies_seen"))
            .and_then(|r| r.as_i64())
            .unwrap_or(0);
        for k in MINE_SETTINGS {
            if let Some(s) = extra.and_then(|e| e.get(*k)).filter(|s| !s.is_null()) {
                v.settings.insert(k.to_string(), setting_value(k, s));
            }
        }
        let me = data.get("me").and_then(|m| m.as_u64());
        for c in extra
            .and_then(|e| e.get("ai_chats"))
            .and_then(|l| l.as_array())
            .into_iter()
            .flatten()
        {
            if is_my_own_chat(c, me) {
                if let Some(id) = c.get("id").and_then(|i| i.as_u64()) {
                    v.ai_chats.insert(id, c.clone());
                }
            }
        }
        v
    }
}

/// Whether AI chat `c` (as the workspace file has it) is one of `me`'s
/// that only they can see: those are kept in step between their devices.
pub fn is_my_own_chat(c: &Value, me: Option<u64>) -> bool {
    c.get("personal").and_then(|p| p.as_bool()) == Some(true)
        && me.is_some()
        && c.get("by").and_then(|b| b.as_u64()) == me
}

/// A setting as it is kept in step: `notify` without what stays on each
/// device.
pub fn setting_value(key: &str, v: &Value) -> Value {
    let mut v = v.clone();
    if key == "notify" {
        if let Some(o) = v.as_object_mut() {
            for k in NOTIFY_LOCAL {
                o.remove(*k);
            }
        }
    }
    v
}

fn at(e: &Value) -> i64 {
    e.get("at").and_then(|a| a.as_i64()).unwrap_or(0)
}

fn ts(e: &Value) -> i64 {
    e.get("ts").and_then(|a| a.as_i64()).unwrap_or(0)
}

/// The parts this version knows; others (from a newer app) pass along.
const PARTS: &[&str] = &[
    "read",
    "replies_seen",
    "inbox",
    "replies_read",
    "set",
    "ai_chats",
    "favorites",
    "starred",
    COLLECTED,
];

/// The most one `mine` message should carry (bytes of JSON): `split` cuts
/// a bigger one, such as the first one with many long AI chats, into
/// several. Well under what the server takes (4 MB).
pub const MAX_SEND: usize = 1024 * 1024;

/// Nothing agreed with the server yet.
fn fresh(known: &Value) -> bool {
    known.as_object().is_none_or(|o| o.is_empty())
}

fn obj<'a>(v: &'a Value, k: &str) -> Option<&'a Map<String, Value>> {
    v.get(k).and_then(|o| o.as_object())
}

/// The strings in list `k` of `v`.
fn names(v: &Value, k: &str) -> BTreeSet<String> {
    v.get(k)
        .and_then(|l| l.as_array())
        .into_iter()
        .flatten()
        .filter_map(|s| s.as_str().map(String::from))
        .collect()
}

/// Whether a favorite's entry says it is on.
fn on(e: Option<&Value>) -> bool {
    e.and_then(|e| e.get("on"))
        .and_then(|o| o.as_bool())
        .unwrap_or(false)
}

/// An Inbox row's place in a view: "cleared", "later" or "" (where it belongs).
fn tab_in(view: &MineView, key: &str) -> &'static str {
    if view.inbox_cleared.contains(key) {
        "cleared"
    } else if view.inbox_later.contains(key) {
        "later"
    } else {
        ""
    }
}

/// The stamp of a change to an entry stamped as `before` (None: new):
/// `now`, or right after `before` when this computer's clock is behind it
/// (set back, or another device's ran ahead), so the change still counts
/// as the newer one and isn't undone by the value it replaces. 0 stays 0
/// (nothing agreed yet, see `collect`).
fn stamp_after(now: i64, before: Option<&Value>) -> i64 {
    match before {
        Some(e) if now != 0 => now.max(at(e).saturating_add(1)),
        _ => now,
    }
}

/// The state to send: `known` (the last state agreed with the server, `{}`
/// at first) with what differs in `view` stamped `now` (milliseconds; 0
/// while nothing is agreed yet; always after the change it replaces, see
/// `stamp_after`). Nothing this device lacks is taken as a change.
pub fn collect(view: &MineView, known: &Value, now: i64) -> Value {
    let now = if fresh(known) { 0 } else { now };
    let mut read = obj(known, "read").cloned().unwrap_or_default();
    for (id, t) in &view.read {
        let key = id.to_string();
        if read.get(&key).map(ts) != Some(*t) {
            let at = stamp_after(now, read.get(&key));
            read.insert(key, json!({"ts": t, "at": at}));
        }
    }
    let replies_seen = known
        .get("replies_seen")
        .and_then(|r| r.as_i64())
        .unwrap_or(0)
        .max(view.replies_seen);

    // Inbox rows: every row either side knows
    let known_inbox = obj(known, "inbox").cloned().unwrap_or_default();
    let mut inbox = known_inbox.clone();
    let keys: BTreeSet<&str> = known_inbox
        .keys()
        .map(|k| k.as_str())
        .chain(view.inbox_cleared.iter().map(|k| k.as_str()))
        .chain(view.inbox_later.iter().map(|k| k.as_str()))
        .collect();
    for k in keys {
        let here = tab_in(view, k);
        let there = known_inbox
            .get(k)
            .and_then(|e| e.get("tab"))
            .and_then(|t| t.as_str())
            .unwrap_or("");
        if here != there {
            let at = stamp_after(now, known_inbox.get(k));
            inbox.insert(k.to_string(), json!({"tab": here, "at": at}));
        }
    }

    let known_rr = obj(known, "replies_read").cloned().unwrap_or_default();
    let mut replies_read = known_rr.clone();
    let keys: BTreeSet<&str> = known_rr
        .keys()
        .map(|k| k.as_str())
        .chain(view.replies_read.iter().map(|k| k.as_str()))
        .collect();
    for k in keys {
        let here = view.replies_read.contains(k);
        let there = known_rr
            .get(k)
            .and_then(|e| e.get("on"))
            .and_then(|o| o.as_bool())
            .unwrap_or(false);
        if here != there {
            let at = stamp_after(now, known_rr.get(k));
            replies_read.insert(k.to_string(), json!({"on": here, "at": at}));
        }
    }

    let mut set = obj(known, "set").cloned().unwrap_or_default();
    for (k, v) in &view.settings {
        if set.get(k).and_then(|e| e.get("value")) != Some(v) {
            let at = stamp_after(now, set.get(k));
            set.insert(k.clone(), json!({"value": v, "at": at}));
        }
    }

    // AI chats: every chat either side knows; one this device no longer
    // has as its own went (deleted or shared)
    let known_ai = obj(known, "ai_chats").cloned().unwrap_or_default();
    let mut ai_chats = known_ai.clone();
    let keys: BTreeSet<String> = known_ai
        .keys()
        .filter(|k| k.parse::<u64>().is_ok())
        .cloned()
        .chain(view.ai_chats.keys().map(|k| k.to_string()))
        .collect();
    for k in keys {
        let here = k.parse::<u64>().ok().and_then(|id| view.ai_chats.get(&id));
        let there = known_ai.get(&k).and_then(|e| e.get("chat"));
        if here != there {
            let at = stamp_after(now, known_ai.get(&k));
            let entry = match here {
                Some(c) => json!({"chat": c, "at": at}),
                None => json!({"gone": true, "at": at}),
            };
            ai_chats.insert(k, entry);
        }
    }

    // favorites, item by item; until this device has collected a part
    // itself, what it has counts as old and nothing it lacks as taken away
    let mut collected = names(known, COLLECTED);
    let mut lists = Map::new();
    for (part, have) in [("favorites", &view.favorites), ("starred", &view.starred)] {
        let ours = collected.contains(part);
        let now = if ours { now } else { 0 };
        let known_l = obj(known, part).cloned().unwrap_or_default();
        let here: BTreeSet<&str> = have.iter().map(|k| k.as_str()).collect();
        let mut l = known_l.clone();
        let keys: BTreeSet<&str> = known_l
            .keys()
            .map(|k| k.as_str())
            .filter(|_| ours)
            .chain(here.iter().copied())
            .collect();
        for k in keys {
            let is_on = here.contains(k);
            if is_on != on(known_l.get(k)) {
                let at = stamp_after(now, known_l.get(k));
                l.insert(k.to_string(), json!({"on": is_on, "at": at}));
            }
        }
        lists.insert(part.to_string(), Value::Object(l));
        collected.insert(part.to_string());
    }

    let mut out = known.as_object().cloned().unwrap_or_default();
    out.extend(lists);
    out.insert(COLLECTED.into(), json!(collected));
    out.insert("read".into(), Value::Object(read));
    out.insert("replies_seen".into(), json!(replies_seen));
    out.insert("inbox".into(), Value::Object(inbox));
    out.insert("replies_read".into(), Value::Object(replies_read));
    out.insert("set".into(), Value::Object(set));
    // only once there are any: the shape stays as the iPhone app gives it
    if !ai_chats.is_empty() {
        out.insert("ai_chats".into(), Value::Object(ai_chats));
    }
    Value::Object(out)
}

/// `part` (a state, whole or only what changed) as messages of at most
/// about `max` bytes each: everything but the AI chats in the first, then
/// the AI chats a few at a time. Merging them one after another is the
/// same as merging `part`, since a merge goes entry by entry. A chat
/// bigger than `max` goes in a message of its own.
pub fn split(part: &Value, max: usize) -> Vec<Value> {
    let size = |v: &Value| serde_json::to_string(v).map_or(0, |s| s.len());
    // what stays on this device never goes; nothing left: nothing to send
    let part = &sendable(part);
    if part.as_object().is_some_and(|o| o.is_empty()) {
        return vec![];
    }
    let chats = match obj(part, "ai_chats") {
        Some(c) if size(part) > max => c.clone(),
        _ => return vec![part.clone()],
    };
    let mut rest = part.as_object().cloned().unwrap_or_default();
    rest.remove("ai_chats");
    let mut out = vec![];
    if !rest.is_empty() {
        out.push(Value::Object(rest));
    }
    let mut batch = Map::new();
    let mut batch_size = 0;
    for (k, e) in chats {
        let n = k.len() + size(&e) + 4;
        if !batch.is_empty() && batch_size + n > max {
            out.push(json!({ "ai_chats": std::mem::take(&mut batch) }));
            batch_size = 0;
        }
        batch_size += n;
        batch.insert(k, e);
    }
    if !batch.is_empty() {
        out.push(json!({ "ai_chats": batch }));
    }
    out
}

/// `state` as it may leave the device: without `COLLECTED`.
pub fn sendable(state: &Value) -> Value {
    let mut v = state.clone();
    if let Some(o) = v.as_object_mut() {
        o.remove(COLLECTED);
    }
    v
}

/// The part of `state` that `base` doesn't have:the read positions, rows
/// and settings whose entry differs, `replies_seen` when it differs, and
/// parts from a newer app that differ. Merging it into anything is the
/// same as merging all of `state`, as far as `base` goes there already (a
/// missing entry is never taken as a change), so a device sends only this
/// instead of its whole state each time something changed. What stays on
/// the device (`COLLECTED`) is never in it.
pub fn changes(state: &Value, base: &Value) -> Value {
    let mut out = Map::new();
    for (k, v) in state.as_object().into_iter().flatten() {
        if k == COLLECTED {
            continue;
        }
        let had = base.get(k);
        match (v.as_object(), had.and_then(|h| h.as_object())) {
            (Some(entries), Some(old)) if k != "replies_seen" => {
                let diff: Map<String, Value> = entries
                    .iter()
                    .filter(|(e, val)| old.get(*e) != Some(*val))
                    .map(|(e, val)| (e.clone(), val.clone()))
                    .collect();
                if !diff.is_empty() {
                    out.insert(k.clone(), Value::Object(diff));
                }
            }
            _ => {
                if had != Some(v) {
                    out.insert(k.clone(), v.clone());
                }
            }
        }
    }
    Value::Object(out)
}

/// Put `other` into `base`. On a tie `base` keeps its own. True when
/// `base` changed.
pub fn merge(base: &mut Value, other: &Value) -> bool {
    let before = base.clone();
    if !base.is_object() {
        *base = json!({});
    }
    let b = base.as_object_mut().expect("made an object above");
    // read positions: the newest change, at the same moment the later one
    {
        let read = b.entry("read").or_insert_with(|| json!({})).as_object_mut();
        if let (Some(read), Some(o)) = (read, obj(other, "read")) {
            for (k, v) in o {
                if !v.is_object() {
                    continue;
                }
                let wins = read.get(k).is_none_or(|m| (at(v), ts(v)) > (at(m), ts(m)));
                if wins {
                    read.insert(k.clone(), v.clone());
                }
            }
        }
    }
    // parts from a newer app pass along
    for (k, v) in other.as_object().into_iter().flatten() {
        if !PARTS.contains(&k.as_str()) && !b.contains_key(k) {
            b.insert(k.clone(), v.clone());
        }
    }
    let seen = b
        .get("replies_seen")
        .and_then(|r| r.as_i64())
        .unwrap_or(0)
        .max(
            other
                .get("replies_seen")
                .and_then(|r| r.as_i64())
                .unwrap_or(0),
        );
    b.insert("replies_seen".into(), json!(seen));
    // the parts this device collected itself: all either copy says
    if other.get(COLLECTED).is_some_and(|c| c.is_array()) {
        let mut all = names(other, COLLECTED);
        if let Some(Value::Array(had)) = b.get(COLLECTED) {
            all.extend(had.iter().filter_map(|s| s.as_str().map(String::from)));
        }
        b.insert(COLLECTED.into(), json!(all));
    }
    // the newest change per row, setting, chat or favorite
    for part in [
        "inbox",
        "replies_read",
        "set",
        "ai_chats",
        "favorites",
        "starred",
    ] {
        // no AI chats on either side: none in the shape either (it stays
        // as the iPhone app gives it, and nothing goes round for it)
        if part == "ai_chats"
            && !b.contains_key(part)
            && obj(other, part).is_none_or(|o| o.is_empty())
        {
            continue;
        }
        let mine = b.entry(part).or_insert_with(|| json!({})).as_object_mut();
        if let (Some(mine), Some(o)) = (mine, obj(other, part)) {
            for (k, v) in o {
                if !v.is_object() {
                    continue;
                }
                if mine.get(k).is_none_or(|m| at(v) > at(m)) {
                    mine.insert(k.clone(), v.clone());
                }
            }
        }
    }
    *base != before
}

/// The view a merged state stands for. Settings it doesn't have are left
/// out (the app keeps its own).
pub fn resolve(mine: &Value) -> MineView {
    let mut v = MineView::default();
    for (k, r) in obj(mine, "read").into_iter().flatten() {
        if let Ok(id) = k.parse::<u64>() {
            v.read.insert(id, ts(r));
        }
    }
    v.replies_seen = mine
        .get("replies_seen")
        .and_then(|r| r.as_i64())
        .unwrap_or(0);
    for (k, e) in obj(mine, "inbox").into_iter().flatten() {
        match e.get("tab").and_then(|t| t.as_str()) {
            Some("cleared") => {
                v.inbox_cleared.insert(k.clone());
            }
            Some("later") => {
                v.inbox_later.insert(k.clone());
            }
            _ => {}
        }
    }
    for (k, e) in obj(mine, "replies_read").into_iter().flatten() {
        if e.get("on").and_then(|o| o.as_bool()) == Some(true) {
            v.replies_read.insert(k.clone());
        }
    }
    for (k, e) in obj(mine, "set").into_iter().flatten() {
        if let Some(val) = e.get("value") {
            v.settings.insert(k.clone(), val.clone());
        }
    }
    for (k, e) in obj(mine, "ai_chats").into_iter().flatten() {
        if let (Ok(id), Some(c)) = (k.parse::<u64>(), e.get("chat")) {
            v.ai_chats.insert(id, c.clone());
        }
    }
    v.favorites = on_in_order(mine, "favorites");
    v.starred = on_in_order(mine, "starred");
    v
}

/// The favorites in `part` that are on, in the order they were starred (at
/// the same moment, by key).
fn on_in_order(mine: &Value, part: &str) -> Vec<String> {
    let mut on_ones: Vec<(i64, &String)> = obj(mine, part)
        .into_iter()
        .flatten()
        .filter(|(_, e)| on(Some(e)))
        .map(|(k, e)| (at(e), k))
        .collect();
    on_ones.sort();
    on_ones.into_iter().map(|(_, k)| k.clone()).collect()
}

/// `want` in the order of an app's list `order`: the ones still in it in
/// their order, then the new ones in `want`'s order (for favorites, the
/// order they were starred). Used to take resolved favorites into an app's
/// list without reordering it.
pub fn in_order(order: &[String], want: &[String]) -> Vec<String> {
    let keep: BTreeSet<&String> = want.iter().collect();
    let mut had: BTreeSet<&String> = BTreeSet::new();
    let mut out = vec![];
    for k in order.iter().filter(|k| keep.contains(k)).chain(want) {
        if had.insert(k) {
            out.push(k.clone());
        }
    }
    out
}

/// A list in `order`, with what `want` has: the ones still in it in their
/// order, then the new ones. Used to take a resolved set into an app's list
/// without reordering it.
pub fn keep_order(order: &[String], want: &BTreeSet<String>) -> Vec<String> {
    let mut out: Vec<String> = order
        .iter()
        .filter(|k| want.contains(*k))
        .cloned()
        .collect();
    let had: BTreeSet<&String> = out.iter().collect();
    let new: Vec<String> = want.iter().filter(|k| !had.contains(k)).cloned().collect();
    out.extend(new);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view() -> MineView {
        MineView::default()
    }

    /// A device that already agreed with the server once (its changes are
    /// stamped with their time).
    fn agreed() -> Value {
        json!({"replies_seen": 0})
    }

    #[test]
    fn a_change_here_is_stamped_and_reaches_the_other_device() {
        // the Mac clears a row and reads #general
        let mut mac = view();
        mac.inbox_cleared.insert("1:100:2".into());
        mac.read.insert(10, 500);
        let sent = collect(&mac, &agreed(), 1000);
        assert_eq!(sent["inbox"]["1:100:2"]["at"], json!(1000));
        let mut server = json!({});
        assert!(merge(&mut server, &sent));
        // the iPhone, which had nothing, takes it
        let phone = view();
        let mut mine = collect(&phone, &json!({}), 2000);
        merge(&mut mine, &server);
        let got = resolve(&mine);
        assert!(got.inbox_cleared.contains("1:100:2"));
        assert_eq!(got.read.get(&10), Some(&500));
    }

    /// Sending only what changed since the last agreed state leaves the
    /// server with what sending everything would.
    #[test]
    fn only_what_changed_merges_like_the_whole_state() {
        let mut mac = view();
        mac.inbox_cleared.insert("a".into());
        mac.inbox_later.insert("b".into());
        mac.replies_read.insert("r1".into());
        mac.read.insert(10, 500);
        mac.read.insert(11, 600);
        mac.settings.insert("muted_until".into(), json!(0));
        let known = collect(&mac, &agreed(), 1000);
        let mut server = json!({});
        merge(&mut server, &known);
        // the phone changed some of it meanwhile, later
        let mut phone = view();
        phone.read.insert(11, 650);
        phone.inbox_cleared.insert("b".into());
        merge(&mut server, &collect(&phone, &known, 1500));
        // then the Mac changes other things (and one the phone changed)
        mac.inbox_cleared.remove("a");
        mac.replies_read.insert("r2".into());
        mac.read.insert(10, 550);
        mac.settings.insert("muted_until".into(), json!(99));
        mac.replies_seen = 7;
        let state = collect(&mac, &known, 2000);
        let part = changes(&state, &known);
        assert!(part["read"].get("11").is_none(), "unchanged: {}", part);
        assert!(part["inbox"].get("b").is_none());
        assert_eq!(part["read"]["10"]["ts"], json!(550));
        assert_eq!(part["replies_seen"], json!(7));
        let (mut whole, mut partly) = (server.clone(), server.clone());
        assert!(merge(&mut whole, &state));
        assert!(merge(&mut partly, &part));
        assert_eq!(whole, partly);
        // nothing changed: nothing to send
        assert_eq!(changes(&state, &state), json!({}));
        // nothing agreed yet: everything that leaves the device
        assert_eq!(changes(&state, &json!({})), sendable(&state));
    }

    #[test]
    fn moving_a_row_back_is_a_change_too() {
        let mut mac = view();
        mac.inbox_cleared.insert("k".into());
        let known = collect(&mac, &agreed(), 1000);
        mac.inbox_cleared.clear();
        let sent = collect(&mac, &known, 2000);
        let mut server = known.clone();
        merge(&mut server, &sent);
        assert!(resolve(&server).inbox_cleared.is_empty());
        assert_eq!(server["inbox"]["k"], json!({"tab": "", "at": 2000}));
    }

    #[test]
    fn rows_changed_on_both_devices_both_stay() {
        let mut mac = view();
        mac.inbox_cleared.insert("a".into());
        let mut phone = view();
        phone.inbox_later.insert("b".into());
        let mut server = json!({});
        merge(&mut server, &collect(&mac, &agreed(), 1000));
        merge(&mut server, &collect(&phone, &agreed(), 1001));
        let got = resolve(&server);
        assert!(got.inbox_cleared.contains("a"));
        assert!(got.inbox_later.contains("b"));
    }

    #[test]
    fn the_same_row_goes_by_the_newest_change() {
        let mut server = json!({});
        let mut a = view();
        a.inbox_cleared.insert("k".into());
        let mut b = view();
        b.inbox_later.insert("k".into());
        merge(&mut server, &collect(&b, &agreed(), 2000));
        merge(&mut server, &collect(&a, &agreed(), 1000));
        assert!(resolve(&server).inbox_later.contains("k"));
        assert!(!resolve(&server).inbox_cleared.contains("k"));
    }

    #[test]
    fn read_positions_go_by_the_newest_change_so_mark_unread_holds() {
        let mut mac = view();
        mac.read.insert(10, 900);
        let mut server = json!({});
        let known = collect(&mac, &agreed(), 1000);
        merge(&mut server, &known);
        // "Mark unread" on the Mac: a lower position, changed later
        mac.read.insert(10, 700);
        merge(&mut server, &collect(&mac, &known, 2000));
        assert_eq!(resolve(&server).read.get(&10), Some(&700));
        // the phone, which still has the old position, doesn't undo it
        let mut phone = view();
        phone.read.insert(10, 900);
        let phone_known = known.clone();
        merge(&mut server, &collect(&phone, &phone_known, 3000));
        assert_eq!(resolve(&server).read.get(&10), Some(&700));
        // at the same moment the later position wins, whichever came first
        let mut a = json!({"read": {"11": {"ts": 5, "at": 0}}});
        merge(&mut a, &json!({"read": {"11": {"ts": 8, "at": 0}}}));
        assert_eq!(resolve(&a).read.get(&11), Some(&8));
        // replies_seen: the later one
        let mut s = json!({"replies_seen": 80});
        merge(&mut s, &json!({"replies_seen": 50}));
        assert_eq!(resolve(&s).replies_seen, 80);
    }

    /// A change made on a computer whose clock is behind the stamp of what
    /// it replaces (set back, or the iPhone's clock ran ahead) still wins:
    /// it is stamped right after that one, not with the earlier time.
    #[test]
    fn a_change_on_a_clock_that_is_behind_still_wins() {
        let fav = fav_key(&json!({ "List": 7 }));
        let mut phone = view();
        phone.read.insert(10, 900);
        phone.inbox_cleared.insert("k".into());
        phone.replies_read.insert("r".into());
        phone.settings.insert("muted_until".into(), json!(5));
        phone.ai_chats.insert(3, json!({"id": 3, "title": "a"}));
        phone.favorites = vec![fav.clone()];
        phone.starred = vec!["task:5".to_string()];
        let mut server = collect(&view(), &agreed(), 1);
        let first = collect(&phone, &server, 5000);
        merge(&mut server, &first);
        // the Mac, its clock an hour behind, changes all of it
        let known = server.clone();
        let mut mac = resolve(&known);
        mac.read.insert(10, 700);
        mac.inbox_cleared.clear();
        mac.inbox_later.insert("k".into());
        mac.replies_read.clear();
        mac.settings.insert("muted_until".into(), json!(0));
        mac.ai_chats.clear();
        mac.favorites.clear();
        mac.starred.clear();
        let sent = collect(&mac, &known, 1000);
        assert_eq!(sent["read"]["10"]["at"], json!(5001));
        merge(&mut server, &changes(&sent, &known));
        let got = resolve(&server);
        assert_eq!(got.read.get(&10), Some(&700), "mark unread holds");
        assert!(got.inbox_later.contains("k") && got.inbox_cleared.is_empty());
        assert!(got.replies_read.is_empty());
        assert_eq!(got.settings["muted_until"], json!(0));
        assert!(got.ai_chats.is_empty());
        assert!(got.favorites.is_empty() && got.starred.is_empty());
        // a clock that is ahead keeps its own time
        mac.read.insert(10, 800);
        let sent = collect(&mac, &server, 9000);
        assert_eq!(sent["read"]["10"]["at"], json!(9000));
        // and nothing agreed yet still stamps 0
        assert_eq!(
            collect(&mac, &json!({}), 9000)["read"]["10"]["at"],
            json!(0)
        );
    }

    #[test]
    fn settings_go_by_the_newest_change_and_ties_keep_the_first() {
        let mut a = view();
        a.settings.insert("muted_until".into(), json!(0));
        let mut b = view();
        b.settings.insert("muted_until".into(), json!(99));
        let mut server = json!({});
        merge(&mut server, &collect(&a, &agreed(), 1000));
        merge(&mut server, &collect(&b, &agreed(), 2000));
        assert_eq!(resolve(&server).settings["muted_until"], json!(99));
        // the same moment: the one already there stays
        let mut tie = json!({});
        merge(&mut tie, &collect(&a, &agreed(), 1000));
        merge(&mut tie, &collect(&b, &agreed(), 1000));
        assert_eq!(resolve(&tie).settings["muted_until"], json!(0));
    }

    #[test]
    fn what_a_device_had_before_it_ever_agreed_never_undoes_a_change() {
        // the phone mutes on Tuesday
        let mut phone = view();
        phone.settings.insert("muted_until".into(), json!(99));
        let mut server = json!({});
        merge(&mut server, &collect(&phone, &agreed(), 1000));
        // the Mac is updated on Wednesday: what it has counts as old
        let mut mac = view();
        mac.settings.insert("muted_until".into(), json!(0));
        mac.inbox_cleared.insert("x".into());
        let first = collect(&mac, &json!({}), 5000);
        assert_eq!(first["set"]["muted_until"]["at"], json!(0));
        merge(&mut server, &first);
        let got = resolve(&server);
        assert_eq!(
            got.settings["muted_until"],
            json!(99),
            "the phone's change stays"
        );
        assert!(
            got.inbox_cleared.contains("x"),
            "what only the Mac had comes along"
        );
    }

    #[test]
    fn a_setting_this_device_lacks_is_not_a_change() {
        let mut mac = view();
        mac.settings
            .insert("notify".into(), json!({"direct": false}));
        let server = collect(&mac, &agreed(), 1000);
        // the iPhone never had notify: it doesn't send one
        let phone = view();
        let sent = collect(&phone, &server, 2000);
        assert_eq!(sent, server);
    }

    #[test]
    fn nothing_new_sends_the_same_state() {
        let mut v = view();
        v.read.insert(1, 10);
        v.inbox_cleared.insert("x".into());
        v.replies_read.insert("chat:1:2".into());
        v.settings.insert("notify".into(), json!({"direct": true}));
        let known = collect(&v, &agreed(), 1000);
        assert_eq!(collect(&resolve(&known), &known, 5000), known);
        assert_eq!(collect(&v, &known, 5000), known);
    }

    #[test]
    fn parts_from_a_newer_app_pass_along() {
        let newer = json!({"read": {}, "pins": {"a": 1}});
        let mut server = json!({});
        merge(&mut server, &newer);
        assert_eq!(server["pins"], json!({"a": 1}));
        // an older app sends them back as they came, so nothing goes round
        let back = collect(&resolve(&server), &server, 9000);
        assert_eq!(sendable(&back), server);
        for p in split(&back, MAX_SEND) {
            assert!(!merge(&mut server, &p));
        }
    }

    #[test]
    fn notify_leaves_out_what_stays_on_each_device() {
        let data = json!({"extra": {"notify": {"direct": true, "fired": ["x"]}, "muted_until": 0}});
        let v = MineView::of_data(&data);
        assert_eq!(v.settings["notify"], json!({"direct": true}));
        assert_eq!(v.settings["muted_until"], json!(0));
    }

    /// The same case as testTheSameStateAsTheMac in the iPhone's
    /// MineTests.swift: both apps must give exactly this.
    #[test]
    fn the_shape_both_apps_give() {
        let mut v = view();
        v.read.insert(10, 500);
        v.replies_seen = 7;
        v.inbox_cleared.insert("a".into());
        v.inbox_later.insert("b".into());
        v.replies_read.insert("r".into());
        v.settings.insert("muted_until".into(), json!(9));
        v.favorites = vec![fav_key(&json!({"Space": 5})), fav_key(&json!("Home"))];
        v.starred = vec!["task:3".into()];
        let mut got = collect(&v, &agreed(), 1000);
        assert_eq!(
            got,
            json!({
                "read": {"10": {"ts": 500, "at": 1000}},
                "replies_seen": 7,
                "inbox": {"a": {"tab": "cleared", "at": 1000}, "b": {"tab": "later", "at": 1000}},
                "replies_read": {"r": {"on": true, "at": 1000}},
                "set": {"muted_until": {"value": 9, "at": 1000}},
                // never collected here before: stamped 0
                "favorites": {"{\"Space\":5}": {"on": true, "at": 0}, "\"Home\"": {"on": true, "at": 0}},
                "starred": {"task:3": {"on": true, "at": 0}},
                "collected": ["favorites", "starred"],
            })
        );
        // collected once: a change is stamped with its time
        v.starred.clear();
        let again = collect(&v, &got, 1500);
        assert_eq!(again["starred"]["task:3"], json!({"on": false, "at": 1500}));
        merge(
            &mut got,
            &json!({"inbox": {"a": {"tab": "", "at": 2000}}, "read": {"10": {"ts": 400, "at": 900}, "11": {"ts": 3, "at": 900}}}),
        );
        let r = resolve(&got);
        assert!(r.inbox_cleared.is_empty());
        assert_eq!(r.inbox_later.iter().collect::<Vec<_>>(), ["b"]);
        assert_eq!(r.read.get(&10), Some(&500));
        assert_eq!(r.read.get(&11), Some(&3));
        // nothing agreed yet: stamped 0
        assert_eq!(
            collect(&v, &json!({}), 1000)["set"]["muted_until"]["at"],
            json!(0)
        );
    }

    fn chat(id: u64, turns: &[&str]) -> Value {
        let turns: Vec<Value> = turns
            .iter()
            .map(|q| json!({"id": 1, "question": q, "answer": "a", "ts": 1}))
            .collect();
        json!({"id": id, "title": "t", "by": 1, "created": 1, "turns": turns, "personal": true})
    }

    #[test]
    fn my_ai_chats_reach_my_other_device_and_a_deleted_one_stays_gone() {
        // the Mac asks something: a chat of its own
        let mut mac = view();
        mac.ai_chats.insert(7, chat(7, &["q1"]));
        let mac_known = collect(&mac, &agreed(), 1000);
        let mut server = json!({});
        assert!(merge(&mut server, &mac_known));
        // the other Mac, which had none, gets it
        let other_known = agreed();
        let mut other = collect(&view(), &other_known, 1500);
        merge(&mut other, &server);
        assert_eq!(resolve(&other).ai_chats.get(&7), Some(&chat(7, &["q1"])));
        let other_known = other;
        // a second question there replaces the chat on the server
        let mut there = resolve(&other_known);
        there.ai_chats.insert(7, chat(7, &["q1", "q2"]));
        merge(&mut server, &collect(&there, &other_known, 2000));
        assert_eq!(resolve(&server).ai_chats[&7], chat(7, &["q1", "q2"]));
        // the first Mac deletes it later: gone, also for a device that
        // still has it as it was
        mac.ai_chats.clear();
        let sent = collect(&mac, &mac_known, 3000);
        assert_eq!(sent["ai_chats"]["7"], json!({"gone": true, "at": 3000}));
        merge(&mut server, &sent);
        assert!(resolve(&server).ai_chats.is_empty());
        merge(&mut server, &collect(&there, &other_known, 2500));
        assert!(resolve(&server).ai_chats.is_empty(), "not brought back");
        // the same chat made again later (unshared) comes back
        mac.ai_chats.insert(7, chat(7, &["q1"]));
        merge(&mut server, &collect(&mac, &sent, 4000));
        assert!(resolve(&server).ai_chats.contains_key(&7));
    }

    #[test]
    fn no_ai_chats_leave_the_shape_as_it_was() {
        let mut v = view();
        v.read.insert(1, 10);
        let known = collect(&v, &agreed(), 1000);
        assert!(known.get("ai_chats").is_none());
        let mut server = known.clone();
        assert!(!merge(&mut server, &known));
        assert!(!merge(&mut server, &json!({"ai_chats": {}})));
        assert!(server.get("ai_chats").is_none());
    }

    #[test]
    fn only_my_own_unshared_chats_are_kept_in_step() {
        let mut shared = chat(2, &["q"]);
        shared["personal"] = json!(false);
        let mut theirs = chat(3, &["q"]);
        theirs["by"] = json!(9);
        let data = json!({"me": 1, "extra": {"ai_chats": [chat(1, &["q"]), shared, theirs]}});
        let v = MineView::of_data(&data);
        assert_eq!(v.ai_chats.keys().collect::<Vec<_>>(), [&1]);
    }

    #[test]
    fn a_big_state_goes_in_pieces_that_merge_like_the_whole() {
        let long = "x".repeat(400);
        let mut v = view();
        v.read.insert(1, 10);
        v.settings.insert("muted_until".into(), json!(0));
        for id in 0..20 {
            v.ai_chats.insert(id, chat(id, &[&long]));
        }
        let kept = collect(&v, &agreed(), 1000);
        // what stays on the device never goes
        let state = sendable(&kept);
        assert!(state.get(COLLECTED).is_none());
        assert_eq!(split(&kept, 1 << 20), vec![state.clone()]);
        // small enough: as it is
        assert_eq!(split(&state, 1 << 20), vec![state.clone()]);
        assert_eq!(
            split(&json!({ COLLECTED: ["starred"] }), 1 << 20),
            vec![] as Vec<Value>
        );
        let pieces = split(&state, 2000);
        assert!(pieces.len() > 3, "{} pieces", pieces.len());
        assert!(pieces[0].get("ai_chats").is_none());
        assert!(pieces[1..].iter().all(|p| {
            p.as_object().unwrap().len() == 1 && serde_json::to_string(p).unwrap().len() <= 2000
        }));
        let mut whole = json!({});
        merge(&mut whole, &state);
        let mut partly = json!({});
        for p in &pieces {
            merge(&mut partly, p);
        }
        assert_eq!(whole, partly);
    }

    #[test]
    fn keep_order_keeps_the_list_order() {
        let want: BTreeSet<String> = ["b", "c", "d"].iter().map(|s| s.to_string()).collect();
        let order: Vec<String> = ["c", "a", "b"].iter().map(|s| s.to_string()).collect();
        assert_eq!(keep_order(&order, &want), vec!["c", "b", "d"]);
        let want: Vec<String> = ["d", "b", "c", "e"].iter().map(|s| s.to_string()).collect();
        assert_eq!(in_order(&order, &want), vec!["c", "b", "d", "e"]);
    }

    fn keys(l: &[&str]) -> Vec<String> {
        l.iter().map(|s| s.to_string()).collect()
    }

    /// A device that has agreed on its favorites once: its changes are
    /// stamped with their time.
    fn agreed_favorites() -> Value {
        collect(&view(), &agreed(), 1)
    }

    #[test]
    fn favorites_starred_on_two_devices_both_stay_and_un_starring_holds() {
        let fav = |id: u64| fav_key(&json!({ "List": id }));
        // the Mac stars a List and a task, the iPhone another List and a doc
        let mut mac = view();
        mac.favorites = vec![fav(7)];
        mac.starred = keys(&["task:5"]);
        let mac_known = collect(&mac, &agreed_favorites(), 1000);
        let mut phone = view();
        phone.favorites = vec![fav(9)];
        phone.starred = keys(&["doc:3"]);
        let phone_known = collect(&phone, &agreed_favorites(), 1001);
        let mut server = json!({});
        merge(&mut server, &changes(&mac_known, &json!({})));
        merge(&mut server, &changes(&phone_known, &json!({})));
        let got = resolve(&server);
        assert_eq!(got.favorites, vec![fav(7), fav(9)], "in the order starred");
        assert_eq!(got.starred, keys(&["task:5", "doc:3"]));

        // the phone takes it in
        let mut phone_known = phone_known;
        merge(&mut phone_known, &server);
        let phone = resolve(&phone_known);
        assert_eq!(phone.favorites, vec![fav(7), fav(9)]);

        // un-starred on the Mac later: gone, also for the phone that still
        // has it as it was
        mac.favorites.clear();
        let sent = collect(&mac, &mac_known, 2000);
        assert_eq!(sent["favorites"][fav(7)], json!({"on": false, "at": 2000}));
        merge(&mut server, &changes(&sent, &mac_known));
        merge(&mut server, &collect(&phone, &phone_known, 2500));
        assert_eq!(
            resolve(&server).favorites,
            vec![fav(9)],
            "un-starring holds"
        );
        // starred again later: back, at the end
        mac.favorites.push(fav(7));
        merge(&mut server, &collect(&mac, &sent, 3000));
        assert_eq!(resolve(&server).favorites, vec![fav(9), fav(7)]);
    }

    /// Updating a device to the version that keeps favorites in step: what
    /// it has comes along, and it neither undoes nor wipes what another
    /// device did, even when an older version of it kept what the server
    /// passed along.
    #[test]
    fn updating_a_device_never_wipes_another_devices_favorites() {
        // the updated Mac's favorites and stars reach the server, then it
        // un-stars a doc
        let mut mac = view();
        mac.favorites = keys(&["\"Home\"", "{\"Space\":1}"]);
        mac.starred = keys(&["task:1", "doc:2"]);
        let first = collect(&mac, &agreed(), 1000);
        assert_eq!(first["favorites"]["\"Home\""]["at"], json!(0), "had before");
        let mut server = json!({});
        merge(&mut server, &sendable(&first));
        mac.starred = keys(&["task:1"]);
        merge(&mut server, &changes(&collect(&mac, &first, 2000), &first));

        // the phone, still on the older version, kept what the server
        // passed along in its own state, and has stars of its own
        let mut old_known = agreed();
        old_known["favorites"] = server["favorites"].clone();
        old_known["starred"] = server["starred"].clone();
        let mut phone = view();
        phone.starred = keys(&["doc:2", "wb:4"]);
        // updated: what it has is stamped 0, what it lacks isn't taken away
        let sent = collect(&phone, &old_known, 3000);
        assert_eq!(sent["starred"]["wb:4"], json!({"on": true, "at": 0}));
        assert_eq!(sent["starred"]["task:1"], server["starred"]["task:1"]);
        assert!(sent["favorites"]
            .get("\"Home\"")
            .is_some_and(|e| on(Some(e))));
        merge(&mut server, &sendable(&sent));
        let got = resolve(&server);
        assert_eq!(
            got.favorites,
            keys(&["\"Home\"", "{\"Space\":1}"]),
            "the Mac's stay"
        );
        assert_eq!(
            got.starred,
            keys(&["task:1", "wb:4"]),
            "un-starred on the Mac holds"
        );
        // from then on its own changes count
        let mut taken = sent.clone();
        merge(&mut taken, &server);
        let mut later = resolve(&taken);
        later.starred.retain(|s| s != "task:1");
        let next = collect(&later, &taken, 4000);
        assert_eq!(next["starred"]["task:1"], json!({"on": false, "at": 4000}));
    }

    #[test]
    fn favorites_of_a_workspace_file() {
        let data =
            json!({"favorites": ["Home", {"List": 7}], "extra": {"starred": ["form:2", "task:1"]}});
        let v = MineView::of_data(&data);
        assert_eq!(v.favorites, keys(&["\"Home\"", "{\"List\":7}"]));
        assert_eq!(v.starred, keys(&["form:2", "task:1"]));
    }
}
