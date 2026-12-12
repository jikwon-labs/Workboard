// Spaces shared with chosen people, on the server: what a copy someone sends
// may change in each space, by the level the space gives them
// (`wb_sync::space_level`).
//
//   View     nothing (opening a doc still notes their own view of it),
//            but delete what they made (see below)
//   Comment  also add comments to tasks, and edit or delete their own
//   Edit     anything inside: lists, folders, tasks, docs, dashboards, forms
//   Full     also the space itself: name, color, statuses, sharing, delete
//
// A space for everyone gives everyone Full, as before sharing existed, and
// owners and admins have Full everywhere except other people's Personal
// spaces (which stay closed to them, as before).
//
// Apps send whole copies, so a copy is fixed up before it is merged: what
// its sender may not change is put back to the team's version and their
// change stamps for it are dropped, so none of it wins; a delete they may
// not make is undone (the item counts as restored right after it); an item
// they made (or moved in) where they may not is left out. After the merge,
// `put_back` moves the team's stamps past theirs and gives the items they
// made a tombstone, so their own app takes the team's version back with the
// next update instead of keeping (and sending) its own forever. Nobody
// else's data changes: the team's version is what everyone already has.
//
// A task or doc they made (with the subtasks or sub pages under it) they may
// delete wherever they can see it (`own_items`), and bring back from their
// Trash: the server remembers what they deleted (Saved::trashed).
//
// The same goes for what changes the workspace for everyone in a copy from
// a plain member (`guard_people`): only the owner and admins add or remove
// people, change anyone else's entry or any role, rename or recolour the
// workspace, turn its features on or off, and make, change or delete custom
// fields, automations, templates and teams, or who a Slack user comes in
// as (`extra.slack_map`, set by Import from Slack). Admins may do all of
// that, but the owner's own entry stays the owner's (`guard_entries`) and
// only the owner renames or recolours the workspace or changes its bot
// (`OWNER_VALUES`) or renames a channel or changes the order of channels
// (`guard_channel_names`).
// And
// chat messages and task comments stay their authors' (`guard_authors`): a
// plain member can't write as someone else or change or delete what someone
// else wrote.

use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use wb_sync::json::{
    array_at, array_at_mut, get_path, meta_of, put_path, set_meta, u64_field, written_id,
};
use wb_sync::{Level, SyncMeta};

/// What to do to the team's copy after merging a fixed-up copy.
#[derive(Default, Debug, PartialEq)]
pub struct PutBack {
    /// id -> (their change stamp, their move stamp): the team's go past
    /// these (the change stamp is the newest of their field stamps too).
    pub bump: BTreeMap<u64, (i64, i64)>,
    /// id -> tombstone time: items they made where they may not.
    pub bury: BTreeMap<u64, i64>,
    /// id -> their tombstone: deletes they may not make. The team's copy
    /// keeps the tombstone (so their app sees it was taken in) and counts
    /// the item as restored right after it.
    pub revive: BTreeMap<u64, i64>,
    /// Shared setting -> their stamp for it: a change of the workspace's
    /// name or colour they may not make. The team's stamp goes past it.
    pub values: BTreeMap<String, i64>,
    /// Something they changed was turned down (worth telling them).
    pub refused: bool,
    /// Ids their copy deletes that were theirs to delete in a space they
    /// may only view or comment in: remembered so they may restore them.
    pub trashed: Vec<u64>,
}

impl PutBack {
    pub fn is_empty(&self) -> bool {
        self.bump.is_empty()
            && self.bury.is_empty()
            && self.revive.is_empty()
            && self.values.is_empty()
            && !self.refused
    }
}

/// Shared settings only the owner and admins change: the workspace's name
/// and colour (Settings > General) and its features (Settings > Apps).
/// That is every shared setting (`wb_sync::SHARED_VALUES`), so one added
/// there is the owner's and admins' to change until said otherwise here.
pub const ADMIN_VALUES: &[&str] = wb_sync::SHARED_VALUES;

/// Of those, what only the owner changes, not an admin: the workspace's
/// name and colour, and its bot's name and picture.
pub const OWNER_VALUES: &[&str] = &[
    "workspace",
    "extra.workspace_color",
    "extra.bot_name",
    "extra.bot_icon",
];

/// Team-wide collections only the owner and admins add to, change or
/// delete from: custom fields, automations, templates and teams. Everyone
/// uses them (a field's value on a task, a template to make a task).
pub const ADMIN_ITEMS: &[&str] = &[
    "extra.fields",
    "extra.automations",
    "extra.templates",
    "extra.teams",
];

/// Bring every change time in a copy someone sent down to `limit` at most.
/// Times decide which version wins, so a stamp far in the future (or
/// i64::MAX, which would also overflow the `+ 1`s in put_back) would make an
/// edit, a delete or a restore win over everything anyone does later.
pub fn clamp_future(data: &mut Value, limit: i64) {
    let mut meta = meta_of(data);
    let mut over = false;
    let mut clamp = |t: &mut i64| {
        if *t > limit {
            *t = limit;
            over = true;
        }
    };
    meta.stamps.values_mut().for_each(&mut clamp);
    meta.tombs.values_mut().for_each(&mut clamp);
    meta.revived.values_mut().for_each(&mut clamp);
    meta.moved.values_mut().for_each(&mut clamp);
    meta.values.values_mut().for_each(&mut clamp);
    meta.fields
        .values_mut()
        .flat_map(|f| f.values_mut())
        .for_each(&mut clamp);
    if over {
        set_meta(data, &meta);
    }
}

/// Arrays of items with ids inside an item (a task's comments, a doc's views).
/// The fields of a space that hold items (see Space in the app's model).
const SPACE_ITEMS: [&str; 3] = ["folders", "lists", "statuses"];

fn is_items(v: &Value) -> bool {
    v.as_array()
        .is_some_and(|a| !a.is_empty() && a.iter().all(|x| written_id(x).is_some()))
}

/// Own fields without `ignore`: the ones a change worth telling about is in.
fn telling_fields(v: &Value, ignore: &[&str]) -> Map<String, Value> {
    let mut m = wb_sync::own_fields(v);
    for k in ignore {
        m.remove(*k);
    }
    m
}

/// The team's bookkeeping (extra.sync), read entry by entry as it is
/// looked at: what `meta_of` gives, without reading a year of stamps for
/// the few items a copy names.
struct TeamMeta<'a>(Option<&'a Map<String, Value>>);

impl<'a> TeamMeta<'a> {
    fn of(canon: &'a Value) -> TeamMeta<'a> {
        TeamMeta(
            canon
                .get("extra")
                .and_then(|e| e.get("sync"))
                .and_then(|s| s.as_object()),
        )
    }

    /// The entry for `key` in the map `kind` ("stamps", "tombs", "values"...),
    /// as `meta_of` reads it (one that isn't a time isn't there).
    fn get(&self, kind: &str, key: &str) -> Option<i64> {
        self.0?.get(kind)?.as_object()?.get(key)?.as_i64()
    }

    fn of_id(&self, kind: &str, id: u64) -> i64 {
        self.get(kind, &id.to_string()).unwrap_or(0)
    }

    fn has(&self, kind: &str, id: u64) -> bool {
        self.get(kind, &id.to_string()).is_some()
    }

    fn value(&self, path: &str) -> i64 {
        self.get("values", path).unwrap_or(0)
    }

    /// The team's bookkeeping of item `id` alone (its stamp and field
    /// stamps, and the bookkeeping's version), read as `meta_of` reads
    /// the whole: enough for `wb_sync::part_stamp` on that item.
    fn of_item(&self, id: u64) -> SyncMeta {
        let Some(m) = self.0 else {
            return SyncMeta::default();
        };
        let key = id.to_string();
        let mut one = Map::new();
        if let Some(v) = m.get("v") {
            one.insert("v".into(), v.clone());
        }
        for kind in ["stamps", "fields"] {
            if let Some(e) = m.get(kind).and_then(|k| k.get(&key)) {
                one.insert(kind.into(), serde_json::json!({ key.clone(): e }));
            }
        }
        wb_sync::json::meta_of(&serde_json::json!({"extra": {"sync": one}}))
    }
}

/// Every item id in a copy, at any depth, as `wb_sync::fingerprints` finds
/// them (without fingerprinting them).
fn ids_in(copy: &Value) -> crate::IdSet {
    fn items(v: &Value) -> Option<&Vec<Value>> {
        // as wb_sync's is_id_array: objects, at least one with an id
        let a = v.as_array()?;
        (!a.is_empty()
            && a.iter().all(|x| x.is_object())
            && a.iter().any(|x| wb_sync::json::id_of(x).is_some()))
        .then_some(a)
    }
    fn walk(a: &[Value], out: &mut crate::IdSet) {
        for item in a {
            let (Some(id), Some(obj)) = (wb_sync::json::id_of(item), item.as_object()) else {
                continue;
            };
            out.insert(id);
            for child in obj.values() {
                if let Some(inner) = items(child) {
                    walk(inner, out);
                }
            }
        }
    }
    let mut out = crate::IdSet::default();
    for path in wb_sync::SHARED {
        // (any list at the top, as fingerprints walks it)
        if let Some(a) = get_path(copy, path).and_then(|v| v.as_array()) {
            walk(a, &mut out);
        }
    }
    out
}

struct Cx<'a> {
    cmeta: TeamMeta<'a>,
    dmeta: SyncMeta,
    /// every item in the team's copy (what is there)
    team: crate::IdSet,
    /// the team's fingerprints of the items in their copy
    cfp: BTreeMap<u64, u64>,
    /// and theirs, from before it was fixed up
    dfp: BTreeMap<u64, u64>,
    out: PutBack,
    now: i64,
    /// deleted messages and comments: id -> written_mark when it went
    graves: BTreeMap<u64, u64>,
    /// what they deleted of their own (Saved::trashed) and may bring back
    trashed: HashSet<u64>,
    /// in the space being checked: the tasks and docs theirs to delete
    mine: HashSet<u64>,
    /// the server's own copy for them (a bot's post, its meeting notes):
    /// it may put on messages what only the server puts on them
    server: bool,
}

impl Cx<'_> {
    fn in_team(&self, id: u64) -> bool {
        self.team.contains(&id)
    }

    fn their(&self, m: &BTreeMap<u64, i64>, id: u64) -> i64 {
        m.get(&id).copied().unwrap_or(0)
    }

    /// When their copy last changed an item's own fields: its stamp or the
    /// newest of its field stamps.
    fn their_change(&self, id: u64) -> i64 {
        let fields = self
            .dmeta
            .fields
            .get(&id)
            .and_then(|f| f.values().max().copied())
            .unwrap_or(0);
        self.their(&self.dmeta.stamps, id).max(fields)
    }

    /// Whether their copy `e` of the team's item `t` (`id`) sets its own
    /// version of `part`: one at least as new as the team's (or the team's
    /// can't tell when it set its own), which the merge would keep. An
    /// older one is from a copy that hadn't heard of the team's yet (sent
    /// while offline, or before their app took in the team's copy): the
    /// merge keeps the team's anyway and their app takes it with the next
    /// update, so it turns nothing down and needs no telling.
    fn sets(&self, id: u64, t: &Value, e: &Value, part: &str) -> bool {
        let Some(theirs) = wb_sync::part_stamp(&self.dmeta, id, e, part) else {
            return false;
        };
        wb_sync::part_stamp(&self.cmeta.of_item(id), id, t, part).is_none_or(|team| theirs >= team)
    }

    /// Their change bookkeeping for an item goes, so none of it wins.
    fn forget(&mut self, id: u64) {
        self.dmeta.stamps.remove(&id);
        self.dmeta.fields.remove(&id);
        self.dmeta.moved.remove(&id);
        self.dmeta.revived.remove(&id);
    }

    /// An item they may not change stays the team's: their stamps for it go,
    /// and when they did change it, the team's stamps are moved past theirs
    /// afterwards. `telling`: the change is worth telling them about.
    fn keep(&mut self, id: u64, telling: bool) {
        if !self.in_team(id) {
            self.leave_out(&[id]);
            return;
        }
        let (ds, cs) = (self.their_change(id), self.cmeta.of_id("stamps", id));
        let (dm, cm) = (
            self.their(&self.dmeta.moved, id),
            self.cmeta.of_id("moved", id),
        );
        let differs = self
            .dfp
            .get(&id)
            .is_some_and(|h| self.cfp.get(&id) != Some(h));
        if differs && (ds > cs || dm > cm) {
            self.out.bump.insert(id, (ds, dm));
            self.out.refused |= telling;
        }
        self.forget(id);
        self.undelete(id);
    }

    /// A delete they may not make: it doesn't take part in the merge, and
    /// afterwards the item counts as restored right after it (`revive`).
    fn undelete(&mut self, id: u64) {
        let Some(t) = self.dmeta.tombs.get(&id).copied() else {
            return;
        };
        if self.in_team(id) && t > self.cmeta.of_id("tombs", id) {
            self.dmeta.tombs.remove(&id);
            self.out.revive.insert(id, t);
            self.out.refused = true;
        }
    }

    /// Items in their copy that sit where they may not make them. One the
    /// team has elsewhere moved there and goes back; a new one (or one they
    /// brought back from the trash) gets a tombstone after the merge.
    fn leave_out(&mut self, ids: &[u64]) {
        for &id in ids {
            if self.in_team(id) {
                self.keep(id, true);
                continue;
            }
            let ctomb = self.cmeta.of_id("tombs", id);
            let dead = ctomb > 0 && self.cmeta.of_id("revived", id) < ctomb;
            let (ds, dr) = (self.their_change(id), self.their(&self.dmeta.revived, id));
            // a deleted item still in a copy that hasn't heard is no news
            if !dead || dr > ctomb {
                let t = ds.max(dr).max(ctomb).saturating_add(1).max(self.now);
                self.out.bury.insert(id, t);
                self.out.refused = true;
            }
            self.forget(id);
        }
    }

    /// Their copy of a team item they may not change: the team's version,
    /// with the inner items `own` says are theirs to change (their own
    /// comments, their own doc views) as they have them.
    fn keep_item(
        &mut self,
        team: &Value,
        theirs: &Value,
        own: Option<&dyn Fn(&Value) -> bool>,
        ignore: &[&str],
    ) -> Value {
        let id = written_id(team).unwrap_or(0);
        let telling = telling_fields(team, ignore) != telling_fields(theirs, ignore);
        self.keep(id, telling);
        let mut out = team.clone();
        let mine = |x: &Value| own.is_some_and(|f| f(x));
        for (k, v) in theirs.as_object().into_iter().flatten() {
            if !is_items(v) {
                continue;
            }
            for child in v.as_array().into_iter().flatten() {
                let cid = written_id(child).unwrap_or(0);
                let team_child = array_at(team, k)
                    .iter()
                    .find(|c| written_id(c) == Some(cid));
                if mine(child) && team_child.is_none_or(mine) {
                    // theirs to change: their version goes in
                    let Some(arr) = out.get_mut(k.as_str()) else {
                        out[k.as_str()] = Value::Array(vec![child.clone()]);
                        continue;
                    };
                    let Some(arr) = arr.as_array_mut() else {
                        continue;
                    };
                    match arr.iter_mut().find(|c| written_id(c) == Some(cid)) {
                        Some(c) => *c = child.clone(),
                        None => arr.push(child.clone()),
                    }
                    continue;
                }
                for inner in wb_sync::ids_within(child) {
                    self.keep(inner, true);
                }
            }
        }
        // inner items they deleted: only their own may go
        for (k, v) in team.as_object().into_iter().flatten() {
            for child in v.as_array().into_iter().flatten() {
                let Some(cid) = written_id(child) else {
                    continue;
                };
                let kept = array_at(theirs, k)
                    .iter()
                    .any(|c| written_id(c) == Some(cid));
                if !kept && !mine(child) {
                    for inner in wb_sync::ids_within(child) {
                        self.undelete(inner);
                    }
                }
            }
        }
        out
    }

    /// One kind of top-level item (tasks, docs...) in a space they may not
    /// change: `in_team` says which of the team's sit in it, `in_theirs`
    /// which of theirs claim to.
    fn guard_items(
        &mut self,
        canon: &Value,
        data: &mut Value,
        path: &str,
        in_team: &dyn Fn(&Value) -> bool,
        in_theirs: &dyn Fn(&Value) -> bool,
        own: Option<&dyn Fn(&Value) -> bool>,
        ignore: &[&str],
    ) {
        let all = array_at(canon, path);
        let team: HashMap<u64, &Value> = all
            .iter()
            .filter(|x| in_team(x))
            .filter_map(|x| written_id(x).map(|i| (i, x)))
            .collect();
        let mut seen = HashSet::new();
        if let Some(arr) = array_at_mut(data, path) {
            let mut out = Vec::with_capacity(arr.len());
            for item in std::mem::take(arr) {
                let Some(id) = written_id(&item) else {
                    out.push(item);
                    continue;
                };
                seen.insert(id);
                if let Some(t) = team.get(&id) {
                    out.push(self.keep_item(t, &item, own, ignore));
                } else if in_theirs(&item) {
                    let inner = wb_sync::ids_within(&item);
                    match all.iter().find(|x| written_id(x) == Some(id)) {
                        // moved in from where the team has it: it stays there
                        Some(t) => {
                            for inner in inner {
                                self.keep(inner, true);
                            }
                            out.push(t.clone());
                        }
                        // back from their Trash: something of theirs they deleted
                        None if inner.iter().all(|i| self.trashed.contains(i)) => {
                            out.push(item);
                        }
                        None => self.leave_out(&inner),
                    }
                } else {
                    out.push(item);
                }
            }
            *arr = out;
        }
        // the team's items missing from their copy: deletes are undone,
        // but for what is theirs to delete
        for (id, t) in &team {
            if !seen.contains(id) && self.mine.contains(id) {
                if self.dmeta.tombs.contains_key(id) {
                    self.out.trashed.extend(wb_sync::ids_within(t));
                }
                continue;
            }
            if !seen.contains(id) {
                for inner in wb_sync::ids_within(t) {
                    let own_inner = own.is_some_and(|f| {
                        inner != *id
                            && t.as_object().into_iter().flatten().any(|(_, v)| {
                                v.as_array()
                                    .into_iter()
                                    .flatten()
                                    .any(|c| written_id(c) == Some(inner) && f(c))
                            })
                    });
                    if !own_inner {
                        self.undelete(inner);
                    }
                }
            }
        }
    }
}

impl Cx<'_> {
    /// A plain member (not an owner or admin): only the owner and admins
    /// bring people in, take them out or change anyone else's entry, change
    /// the workspace's name, colour and features, and make, change or delete
    /// custom fields, automations, templates and teams. Their own entry
    /// they may change (name, colour, status), but not its role.
    fn guard_people(&mut self, canon: &Value, data: &mut Value, member: u64) {
        let team = array_at(canon, "members");
        let own = |x: &Value| written_id(x) == Some(member);
        let mut seen = HashSet::new();
        if let Some(arr) = array_at_mut(data, "members") {
            let mut out = Vec::with_capacity(arr.len());
            for item in std::mem::take(arr) {
                let Some(id) = written_id(&item) else {
                    out.push(item);
                    continue;
                };
                seen.insert(id);
                match team.iter().find(|t| written_id(t) == Some(id)) {
                    Some(t) if own(&item) => {
                        let mut mine = item;
                        // (a copy that leaves the field out changes nothing)
                        if mine.get("role").is_some_and(|r| Some(r) != t.get("role")) {
                            let sets = self.sets(id, t, &mine, "role");
                            match t.get("role") {
                                Some(r) => mine["role"] = r.clone(),
                                None => {
                                    if let Some(o) = mine.as_object_mut() {
                                        o.remove("role");
                                    }
                                }
                            }
                            // their stamp for it goes; the item may still be
                            // newer (a rename), and then carries the team's
                            // role. When their copy set the role, the team's
                            // copy is made the newer afterwards, so their app
                            // takes the role back (an older role in their
                            // copy, from before the team's change, their app
                            // takes back as it is).
                            let change = self.their_change(id);
                            if let Some(f) = self.dmeta.fields.get_mut(&id) {
                                f.remove("role");
                            }
                            if sets {
                                self.out.bump.insert(id, (change, 0));
                                self.out.refused = true;
                            }
                        }
                        out.push(mine);
                    }
                    Some(t) => out.push(self.keep_item(t, &item, None, &[])),
                    // someone new: only the owner and admins invite
                    None => self.leave_out(&[id]),
                }
            }
            *arr = out;
        }
        // the team's people missing from their copy: removing them is undone
        for t in team {
            if let Some(id) = written_id(t) {
                if !seen.contains(&id) {
                    self.undelete(id);
                }
            }
        }
        for path in ADMIN_ITEMS {
            self.guard_items(canon, data, path, &|_| true, &|_| true, None, &[]);
        }
        // who a Slack user comes in as: set by Import from Slack, which only
        // the owner and admins run
        for path in wb_sync::SHARED_MAPS {
            let prefix = format!("{}/", path);
            let newer: Vec<(String, i64)> = self
                .dmeta
                .values
                .iter()
                .filter(|(k, s)| k.starts_with(&prefix) && **s > self.cmeta.value(k))
                .map(|(k, s)| (k.clone(), *s))
                .collect();
            if newer.is_empty() {
                continue;
            }
            let team_map = get_path(canon, path).cloned();
            let changed = get_path(data, path).cloned() != team_map;
            for (k, s) in newer {
                self.dmeta.values.remove(&k);
                if changed {
                    self.out.values.insert(k, s);
                }
            }
            self.out.refused |= changed;
            put_path(data, path, team_map);
        }
        self.guard_authors(canon, data, member);
        self.guard_values(canon, data, ADMIN_VALUES);
    }

    /// Shared settings `paths` stay as the team has them: a newer change of
    /// theirs is dropped (and they're told when it changed anything).
    fn guard_values(&mut self, canon: &Value, data: &mut Value, paths: &[&str]) {
        for path in paths {
            let theirs = self.dmeta.values.get(*path).copied().unwrap_or(0);
            let team_stamp = self.cmeta.value(path);
            let team_value = get_path(canon, path).cloned();
            if theirs > team_stamp && get_path(data, path).cloned() != team_value {
                self.out.values.insert(path.to_string(), theirs);
                self.out.refused = true;
            }
            if theirs > team_stamp {
                self.dmeta.values.remove(*path);
                put_path(data, path, team_value);
            }
        }
    }
}

/// What only the owner changes in the team's channels: their names and
/// their order in the sidebar (`pos`).
pub const OWNER_CHANNEL_KEYS: &[&str] = &["name", "pos"];

impl Cx<'_> {
    /// Not the owner: the team's channels keep their names and their order
    /// (`OWNER_CHANNEL_KEYS`). A channel they make they name; afterwards
    /// only the owner renames or moves it.
    fn guard_channel_names(&mut self, canon: &Value, data: &mut Value) {
        let team: HashMap<u64, &Value> = array_at(canon, "channels")
            .iter()
            .filter(|c| c.get("kind").and_then(|k| k.as_str()) != Some("Direct"))
            .filter_map(|c| written_id(c).map(|i| (i, c)))
            .collect();
        for c in array_at_mut(data, "channels").into_iter().flatten() {
            let Some(id) = written_id(c) else { continue };
            let Some(t) = team.get(&id) else { continue };
            for key in OWNER_CHANNEL_KEYS {
                // (a copy that leaves the field out changes nothing)
                if c.get(*key).is_none_or(|n| Some(n) == t.get(*key)) {
                    continue;
                }
                let change = self.their_change(id);
                let sets = self.sets(id, t, c, key);
                match (t.get(*key), c.as_object_mut()) {
                    (Some(n), Some(o)) => {
                        o.insert(key.to_string(), n.clone());
                    }
                    (None, Some(o)) => {
                        o.remove(*key);
                    }
                    _ => {}
                }
                if let Some(f) = self.dmeta.fields.get_mut(&id) {
                    f.remove(*key);
                }
                // (an older name, from before the owner's rename, their
                // app takes back with the next update as it is)
                if sets {
                    self.out.bump.entry(id).or_insert((change, 0));
                    self.out.refused = true;
                }
            }
        }
    }

    /// An admin: they bring people in and take them out, but `owners`'
    /// entries (name, email, role) stay as the owner has them, and the owner
    /// can't be taken out of the list. The workspace's name and colour stay
    /// the owner's too (see `guard`).
    fn guard_entries(&mut self, canon: &Value, data: &mut Value, owners: &[u64]) {
        let team = array_at(canon, "members");
        for &id in owners {
            let Some(t) = team.iter().find(|t| written_id(t) == Some(id)) else {
                continue;
            };
            match array_at_mut(data, "members")
                .and_then(|a| a.iter_mut().find(|x| written_id(x) == Some(id)))
            {
                Some(x) => {
                    let theirs = std::mem::replace(x, Value::Null);
                    *x = self.keep_item(t, &theirs, None, &[]);
                }
                None => self.undelete(id),
            }
        }
    }
}

/// What only a message's author changes: what it says and who said it.
/// Anyone may react to it, pin it or make a task from it.
pub const MESSAGE_KEYS: &[&str] = &[
    "author",
    "text",
    "ts",
    "edited",
    "attachments",
    "post_title",
    "post_type",
    "call",
    "mentions",
    "imported",
];
/// What else only a message's author changes: the link preview their app
/// got, what they forwarded, the thread a copy in the channel is of, a goal
/// card, a poll. Kept apart from `MESSAGE_KEYS`, which make the marks the
/// server keeps of deleted messages (`written_mark`).
pub const AUTHOR_MESSAGE_KEYS: &[&str] = &[
    "preview",
    "forwarded",
    "thread_of",
    "copy_of",
    "goal",
    "poll",
];

/// What only the server puts on a message, as it posts for someone
/// (hooks.rs, github.rs, joins.rs, notes.rs): a bot's name, the mark of the
/// workspace's own bot, a GitHub card, an event ("joined", the meeting
/// notes being written). A plain member's app never writes them but for
/// `bot` as `WORKFLOW_BOT` on a new message, so they can't post as a bot
/// or change what the server posted, not even on their own message.
pub const SERVER_MESSAGE_KEYS: &[&str] = &["bot", "workboard_bot", "github", "event"];

/// The bot name the apps' workflows post under, from the app that ran it
/// (workflows.rs in the Mac app, ChatCommands.swift on the iPhone).
pub const WORKFLOW_BOT: &str = "Workflow";

/// What only a task comment's author changes. Anyone may react to it,
/// resolve it or assign it.
pub const COMMENT_KEYS: &[&str] = &[
    "author", "text", "ts", "edited", "comment", "post", "parent",
];

fn author_of(v: &Value) -> Option<u64> {
    u64_field(v, "author")
}

/// Left out, null and false all say "not set".
fn is_set(v: Option<&Value>) -> bool {
    !matches!(v, None | Some(Value::Null) | Some(Value::Bool(false)))
}

/// Whether a message carries something only the server puts on one
/// (`SERVER_MESSAGE_KEYS`), other than a workflow's bot name.
fn server_marked(m: &Value) -> bool {
    SERVER_MESSAGE_KEYS.iter().any(|k| {
        is_set(m.get(*k))
            && !(*k == "bot" && m.get("bot").and_then(|b| b.as_str()) == Some(WORKFLOW_BOT))
    })
}

/// The (emoji, member) pairs of a message's reactions.
fn reaction_pairs(v: &Value) -> BTreeSet<(String, u64)> {
    let mut out = BTreeSet::new();
    for r in array_at(v, "reactions") {
        let Some(emoji) = r.get("emoji").and_then(|e| e.as_str()) else {
            continue;
        };
        for u in array_at(r, "users") {
            if let Some(u) = u.as_u64() {
                out.insert((emoji.to_string(), u));
            }
        }
    }
    out
}

/// The votes of a poll: member -> their picks.
fn vote_map(v: &Value) -> BTreeMap<String, &Value> {
    v.get("votes")
        .and_then(|o| o.as_object())
        .into_iter()
        .flatten()
        .map(|(k, v)| (k.clone(), v))
        .collect()
}

/// Whether `e` has reactions or votes of someone other than `member`.
fn others_entries(e: &Value, member: u64) -> bool {
    reaction_pairs(e).iter().any(|(_, u)| *u != member)
        || vote_map(e).keys().any(|k| k.parse() != Ok(member))
}

/// The entries of someone other than `member` ("reactions/<emoji>/<who>",
/// "votes/<who>", as wb-sync names the parts) that `theirs` has otherwise
/// than `team`: added, changed or taken away. A copy that leaves the field
/// out has none (an app from before polls has no votes).
fn others_differing(team: &Value, theirs: &Value, member: u64) -> Vec<String> {
    let mut out = vec![];
    if theirs.get("reactions").is_some() {
        let others = |v: &Value| -> BTreeSet<(String, u64)> {
            reaction_pairs(v)
                .into_iter()
                .filter(|(_, u)| *u != member)
                .collect()
        };
        let (team_pairs, their_pairs) = (others(team), others(theirs));
        out.extend(
            team_pairs
                .symmetric_difference(&their_pairs)
                .map(|(e, u)| format!("reactions/{}/{}", e, u)),
        );
    }
    if theirs.get("votes").is_some_and(|v| v.is_object()) {
        let mine = member.to_string();
        let (team_votes, their_votes) = (vote_map(team), vote_map(theirs));
        let keys: BTreeSet<&String> = team_votes.keys().chain(their_votes.keys()).collect();
        out.extend(
            keys.into_iter()
                .filter(|k| **k != mine && team_votes.get(*k) != their_votes.get(*k))
                .map(|k| format!("votes/{}", k)),
        );
    }
    out
}

/// `theirs` with everyone's reactions and votes but `member`'s as `team`
/// has them: each person's own entries in a message or comment, which
/// anyone adds or takes back for themselves only (wb-sync merges them one
/// by one, "reactions/<emoji>/<member>" and "votes/<member>"). True when that changed something: their copy
/// has someone else's otherwise than the team (`others_differing`), made
/// up or from before a newer one it hadn't heard of yet. A copy that
/// leaves the field out changes nothing (an app from before polls has no
/// votes).
fn keep_others_entries(team: &Value, theirs: &mut Value, member: u64) -> bool {
    let mut changed = false;
    if theirs.get("reactions").is_some() {
        let team_pairs = reaction_pairs(team);
        let their_pairs = reaction_pairs(theirs);
        let others = |p: &BTreeSet<(String, u64)>| -> Vec<(String, u64)> {
            p.iter().filter(|(_, u)| *u != member).cloned().collect()
        };
        if others(&team_pairs) != others(&their_pairs) {
            changed = true;
            // the team's reactions, with theirs as their copy has them
            let mine: Vec<String> = their_pairs
                .iter()
                .filter(|(_, u)| *u == member)
                .map(|(e, _)| e.clone())
                .collect();
            let mut out: Vec<Value> = vec![];
            for r in array_at(team, "reactions") {
                let mut r = r.clone();
                if let Some(users) = r.get_mut("users").and_then(|u| u.as_array_mut()) {
                    users.retain(|u| u.as_u64() != Some(member));
                }
                out.push(r);
            }
            for emoji in mine {
                match out
                    .iter_mut()
                    .find(|r| r.get("emoji").and_then(|e| e.as_str()) == Some(emoji.as_str()))
                {
                    Some(r) => {
                        if let Some(users) = r.get_mut("users").and_then(|u| u.as_array_mut()) {
                            users.push(json!(member));
                        }
                    }
                    None => out.push(json!({"emoji": emoji, "users": [member]})),
                }
            }
            out.retain(|r| !array_at(r, "users").is_empty());
            theirs["reactions"] = Value::Array(out);
        }
    }
    if theirs.get("votes").is_some_and(|v| v.is_object()) {
        let mine = member.to_string();
        let others = |v: &Value| -> BTreeMap<String, Value> {
            vote_map(v)
                .into_iter()
                .filter(|(k, _)| *k != mine)
                .map(|(k, v)| (k, v.clone()))
                .collect()
        };
        let team_others = others(team);
        if others(theirs) != team_others {
            changed = true;
            let own = theirs["votes"].get(&mine).cloned();
            let mut out: Map<String, Value> = team_others.into_iter().collect();
            if let Some(v) = own {
                out.insert(mine, v);
            }
            theirs["votes"] = Value::Object(out);
        }
    }
    changed
}

fn is_comment(v: &Value) -> bool {
    v.get("comment").and_then(|c| c.as_bool()) == Some(true)
}

impl Cx<'_> {
    /// A plain member doesn't hide from everyone else what the team has:
    /// a shared space made their Personal one, someone's doc made their
    /// private one, a team list moved into their Personal space. Whatever
    /// their copy would newly hide from an admin stays the team's, except
    /// their own docs and dashboards (and the pages under them), which they
    /// may make private.
    fn keep_visible(&mut self, canon: &Value, data: &mut Value, member: u64) {
        let touches = data.get("spaces").is_some()
            || data.get("docs").is_some()
            || data
                .get("extra")
                .and_then(|e| e.get("dashboards"))
                .is_some();
        // (the trial merge below is a second merge of the whole workspace:
        // only when the copy changes what hiding goes by)
        if !touches || !may_hide(canon, data, &|i| self.team.contains(&i)) {
            return;
        }
        // an admin who owns nothing: hidden from them is private to someone
        const NOBODY: u64 = u64::MAX;
        set_meta(data, &self.dmeta);
        // (hiding goes by the items' own fields: the trial goes without
        // the messages and task histories, most of a big workspace, and
        // without fingerprints)
        let mut trial = without_history(canon);
        wb_sync::merge_unhashed(&mut trial, &[data.clone()]);
        let before: HashSet<u64> = wb_sync::hidden_from(canon, NOBODY, true)
            .into_iter()
            .collect();
        let mut theirs: HashSet<u64> = array_at(canon, "docs")
            .iter()
            .chain(array_at(canon, "extra.dashboards"))
            .filter(|d| u64_field(d, "owner") == Some(member))
            .filter_map(written_id)
            .collect();
        loop {
            let more: Vec<u64> = array_at(canon, "docs")
                .iter()
                .filter(|d| u64_field(d, "parent").is_some_and(|p| theirs.contains(&p)))
                .filter_map(written_id)
                .filter(|i| !theirs.contains(i))
                .collect();
            if more.is_empty() {
                break;
            }
            theirs.extend(more);
        }
        let newly: Vec<u64> = wb_sync::hidden_from(&trial, NOBODY, true)
            .into_iter()
            .filter(|id| !before.contains(id) && !theirs.contains(id) && self.in_team(*id))
            .collect();
        if newly.is_empty() {
            return;
        }
        for &id in &newly {
            self.keep(id, true);
        }
        // out of their copy: what the team has stays as it is (an item a
        // copy leaves out changes nothing)
        let gone: HashSet<u64> = newly.into_iter().collect();
        drop_items(data, &gone);
    }
}

/// A copy of `canon` without the channels' messages and the tasks'
/// histories, for a trial merge that only `wb_sync::hidden_from` reads.
fn without_history(canon: &Value) -> Value {
    let Some(top) = canon.as_object() else {
        return canon.clone();
    };
    let light = |list: &Value, heavy: &str| -> Value {
        match list.as_array() {
            Some(a) => Value::Array(
                a.iter()
                    .map(|x| match x.as_object() {
                        Some(o) => Value::Object(
                            o.iter()
                                .filter(|(k, _)| k.as_str() != heavy)
                                .map(|(k, v)| (k.clone(), v.clone()))
                                .collect(),
                        ),
                        None => x.clone(),
                    })
                    .collect(),
            ),
            None => list.clone(),
        }
    };
    Value::Object(
        top.iter()
            .map(|(k, v)| {
                let v = match k.as_str() {
                    "channels" => light(v, "messages"),
                    "tasks" => light(v, "activity"),
                    _ => v.clone(),
                };
                (k.clone(), v)
            })
            .collect(),
    )
}

/// Whether merging `data` into `canon` could newly hide something the
/// team has (`team`: its fingerprints) from owners and admins
/// (`wb_sync::hidden_from` with `manages`): it changes what that goes by
/// for an item the team has (a space's owner, a doc's or dashboard's
/// owner, privacy, space or parent page, a task's or form's list, a
/// channel's kind, privacy or members), or moves a folder or list the
/// team has into another space. Editing a doc's text does none of that.
/// A "yes" that turns out to hide nothing only costs the trial merge.
pub fn may_hide(canon: &Value, data: &Value, team: &dyn Fn(u64) -> bool) -> bool {
    const GOES_BY: &[(&str, &[&str])] = &[
        ("spaces", &["private_owner"]),
        ("docs", &["private", "owner", "space", "parent"]),
        ("extra.dashboards", &["private", "owner", "space"]),
        ("extra.forms", &["list_id"]),
        ("tasks", &["list_id"]),
        ("channels", &["kind", "private", "members"]),
    ];
    // as hidden_from reads them: left out, null, false, 0 and [] are all "not set"
    fn unset(v: Option<&Value>) -> Option<&Value> {
        v.filter(|v| match v {
            Value::Null | Value::Bool(false) => false,
            Value::Number(n) => n.as_u64() != Some(0),
            Value::Array(a) => !a.is_empty(),
            _ => true,
        })
    }
    for (path, keys) in GOES_BY {
        let theirs = array_at(data, path);
        if theirs.is_empty() {
            continue;
        }
        let ours: HashMap<u64, &Value> = array_at(canon, path)
            .iter()
            .filter_map(|x| Some((written_id(x)?, x)))
            .collect();
        for item in theirs {
            let Some(id) = written_id(item) else { continue };
            let had = ours.get(&id);
            if had.is_some_and(|t| keys.iter().any(|k| unset(t.get(*k)) != unset(item.get(*k)))) {
                return true;
            }
            if *path == "spaces" {
                let inside: HashSet<u64> = had
                    .map(|t| wb_sync::ids_within(t).into_iter().collect())
                    .unwrap_or_default();
                if wb_sync::ids_within(item)
                    .into_iter()
                    .any(|i| i != id && team(i) && !inside.contains(&i))
                {
                    return true;
                }
            }
        }
    }
    false
}

/// Take the items with these ids out of every list of items in `v`.
fn drop_items(v: &mut Value, ids: &HashSet<u64>) {
    match v {
        Value::Array(a) => {
            a.retain(|x| written_id(x).is_none_or(|i| !ids.contains(&i)));
            a.iter_mut().for_each(|x| drop_items(x, ids));
        }
        Value::Object(o) => o.values_mut().for_each(|x| drop_items(x, ids)),
        _ => {}
    }
}

/// Whether wb-sync's field `k` of a message or comment is someone else's
/// entry than `member`'s ("reactions/<emoji>/<member>", "votes/<member>").
fn someone_elses_entry(k: &str, member: u64) -> bool {
    let whose = match k.split_once('/') {
        Some(("votes", m)) => m,
        Some(("reactions", pair)) => match pair.rsplit_once('/') {
            Some((_, m)) => m,
            None => return false,
        },
        _ => return false,
    };
    whose.parse() != Ok(member)
}

/// What a message (or task comment) says and who wrote it, as one number.
fn written_mark(e: &Value, chat: bool) -> u64 {
    let keys = if chat { MESSAGE_KEYS } else { COMMENT_KEYS };
    let mut picked: Vec<Option<&Value>> = keys.iter().map(|k| e.get(*k)).collect();
    // and what the server put on it, so one coming back from the Trash
    // can't gain a bot or an event (one without says what it always did)
    if chat && server_marked(e) {
        picked.extend(SERVER_MESSAGE_KEYS.iter().map(|k| e.get(*k)));
    }
    wb_sync::fnv(
        serde_json::to_string(&picked)
            .unwrap_or_default()
            .as_bytes(),
    )
}

/// Every chat message (with thread replies) and task comment in `canon`:
/// id -> written_mark. The server keeps the marks of deleted ones, so one
/// coming back from the Trash can be told from one made up under its id.
pub fn written_marks(canon: &Value) -> HashMap<u64, u64> {
    let mut messages = HashMap::new();
    for ch in array_at(canon, "channels") {
        collect_messages(array_at(ch, "messages"), &mut messages);
    }
    let mut out: HashMap<u64, u64> = messages
        .into_iter()
        .map(|(id, m)| (id, written_mark(m, true)))
        .collect();
    for a in array_at(canon, "tasks")
        .iter()
        .flat_map(|t| array_at(t, "activity"))
    {
        if let (Some(id), true) = (written_id(a), is_comment(a)) {
            out.insert(id, written_mark(a, false));
        }
    }
    out
}

/// `written_marks` of only what deleting `ids` can take away: the messages
/// and comments with those ids, and every one inside a channel, task or
/// message with one of them (a thread goes with its message). Before a
/// merge, with the ids its copy deletes: the others are only looked at,
/// not written out (see `written_ids`).
pub fn written_marks_within(canon: &Value, ids: &HashSet<u64>) -> HashMap<u64, u64> {
    fn messages(list: &[Value], all: bool, ids: &HashSet<u64>, out: &mut HashMap<u64, u64>) {
        for m in list {
            let id = written_id(m);
            let gone = all || id.is_some_and(|i| ids.contains(&i));
            if let (Some(id), true) = (id, gone) {
                out.insert(id, written_mark(m, true));
            }
            messages(array_at(m, "replies"), gone, ids, out);
        }
    }
    let mut out = HashMap::new();
    if ids.is_empty() {
        return out;
    }
    let has = |v: &Value| written_id(v).is_some_and(|i| ids.contains(&i));
    for ch in array_at(canon, "channels") {
        messages(array_at(ch, "messages"), has(ch), ids, &mut out);
    }
    for t in array_at(canon, "tasks") {
        let all = has(t);
        for a in array_at(t, "activity") {
            if let (Some(id), true) = (written_id(a), is_comment(a)) {
                if all || ids.contains(&id) {
                    out.insert(id, written_mark(a, false));
                }
            }
        }
    }
    out
}

/// The ids of every chat message (with thread replies) and task comment
/// in `canon`.
pub fn written_ids(canon: &Value) -> HashSet<u64> {
    let mut messages = HashMap::new();
    for ch in array_at(canon, "channels") {
        collect_messages(array_at(ch, "messages"), &mut messages);
    }
    let mut out: HashSet<u64> = messages.into_keys().collect();
    out.extend(
        array_at(canon, "tasks")
            .iter()
            .flat_map(|t| array_at(t, "activity"))
            .filter(|a| is_comment(a))
            .filter_map(written_id),
    );
    out
}

/// `written_ids` of only the messages and comments `wanted` names: which
/// of them are still there.
pub fn written_ids_among(canon: &Value, wanted: &HashSet<u64>) -> HashSet<u64> {
    let mut messages = HashMap::new();
    for ch in array_at(canon, "channels") {
        collect_messages_among(array_at(ch, "messages"), wanted, &mut messages);
    }
    let mut out: HashSet<u64> = messages.into_keys().collect();
    out.extend(
        array_at(canon, "tasks")
            .iter()
            .flat_map(|t| array_at(t, "activity"))
            .filter(|a| is_comment(a))
            .filter_map(written_id)
            .filter(|i| wanted.contains(i)),
    );
    out
}

/// The ids of chat messages, with their thread replies.
fn message_ids_into(msgs: &[Value], out: &mut HashSet<u64>) {
    for m in msgs {
        out.extend(written_id(m));
        message_ids_into(array_at(m, "replies"), out);
    }
}

/// `collect_messages` of only the messages and replies `wanted` names.
fn collect_messages_among<'a>(
    msgs: &'a [Value],
    wanted: &HashSet<u64>,
    out: &mut HashMap<u64, &'a Value>,
) {
    for m in msgs {
        if let Some(id) = written_id(m).filter(|i| wanted.contains(i)) {
            out.insert(id, m);
        }
        collect_messages_among(array_at(m, "replies"), wanted, out);
    }
}

/// Chat messages, with their thread replies, by id.
fn collect_messages<'a>(msgs: &'a [Value], out: &mut HashMap<u64, &'a Value>) {
    for m in msgs {
        if let Some(id) = written_id(m) {
            out.insert(id, m);
        }
        collect_messages(array_at(m, "replies"), out);
    }
}

impl Cx<'_> {
    /// A plain member: chat messages (with their thread replies) and task
    /// comments belong to whoever wrote them, as the app has it (Edit and
    /// Delete only on one's own). They may react to anyone's, pin it, make
    /// a task from it, resolve or assign a comment, but not write as someone
    /// else, change what someone else wrote, or delete it. History brought
    /// in by an import comes only from an owner or admin (Import from Slack).
    fn guard_authors(&mut self, canon: &Value, data: &mut Value, member: u64) {
        // the team's messages and comments their copy has (only those are
        // looked up below): first in the conversations and tasks it has,
        // then, for those still missing that the team has somewhere, in
        // the rest (a message moved away from where it was)
        let mut wanted = HashSet::new();
        for ch in array_at(data, "channels") {
            message_ids_into(array_at(ch, "messages"), &mut wanted);
        }
        let mut messages = HashMap::new();
        let theirs: HashSet<u64> = array_at(data, "channels")
            .iter()
            .filter_map(written_id)
            .collect();
        for near in [true, false] {
            if !near
                && wanted
                    .iter()
                    .all(|i| messages.contains_key(i) || !self.team.contains(i))
            {
                break;
            }
            for ch in array_at(canon, "channels") {
                if written_id(ch).is_some_and(|i| theirs.contains(&i)) == near {
                    collect_messages_among(array_at(ch, "messages"), &wanted, &mut messages);
                }
            }
        }
        let wanted: HashSet<u64> = array_at(data, "tasks")
            .iter()
            .flat_map(|t| array_at(t, "activity"))
            .filter_map(written_id)
            .collect();
        let theirs: HashSet<u64> = array_at(data, "tasks")
            .iter()
            .filter_map(written_id)
            .collect();
        let mut comments: HashMap<u64, &Value> = HashMap::new();
        for near in [true, false] {
            if !near
                && wanted
                    .iter()
                    .all(|i| comments.contains_key(i) || !self.team.contains(i))
            {
                break;
            }
            for t in array_at(canon, "tasks") {
                if written_id(t).is_some_and(|i| theirs.contains(&i)) != near {
                    continue;
                }
                for a in array_at(t, "activity") {
                    if let Some(id) = written_id(a).filter(|i| wanted.contains(i)) {
                        if is_comment(a) {
                            comments.insert(id, a);
                        }
                    }
                }
            }
        }
        for ch in array_at_mut(data, "channels").into_iter().flatten() {
            if let Some(m) = ch.get_mut("messages") {
                self.fix_written(m, &messages, member, true);
            }
        }
        for t in array_at_mut(data, "tasks").into_iter().flatten() {
            if let Some(a) = t.get_mut("activity") {
                self.fix_written(a, &comments, member, false);
            }
        }
        // deletes of what someone else wrote are undone, unless what it is
        // in goes (a channel or task they may delete, their own message
        // with its thread); a copy that deletes nothing undoes nothing
        if self.dmeta.tombs.is_empty() {
            return;
        }
        for ch in array_at(canon, "channels") {
            if written_id(ch).is_some_and(|c| !self.dmeta.tombs.contains_key(&c)) {
                self.keep_messages(array_at(ch, "messages"), member);
            }
        }
        for t in array_at(canon, "tasks") {
            if written_id(t).is_none_or(|i| self.dmeta.tombs.contains_key(&i)) {
                continue;
            }
            let acts: Vec<&Value> = array_at(t, "activity")
                .iter()
                .filter(|a| is_comment(a))
                .collect();
            // replies after the comments they answer
            for replies in [false, true] {
                for a in &acts {
                    let parent = u64_field(a, "parent");
                    if parent.is_some() != replies || author_of(a) == Some(member) {
                        continue;
                    }
                    if parent.is_some_and(|p| self.dmeta.tombs.contains_key(&p)) {
                        continue;
                    }
                    if let Some(id) = written_id(a) {
                        self.undelete(id);
                    }
                }
            }
        }
    }

    fn keep_messages(&mut self, msgs: &[Value], member: u64) {
        for m in msgs {
            let Some(id) = written_id(m) else { continue };
            if author_of(m) != Some(member) {
                self.undelete(id);
            }
            if !self.dmeta.tombs.contains_key(&id) {
                self.keep_messages(array_at(m, "replies"), member);
            }
        }
    }

    /// Field `k` of their copy `e` of the team's message or comment `t`
    /// goes back to the team's; true when their copy sets it (`sets`: not
    /// a field it leaves out, nor an older version from before the team's
    /// change). `loose`: left out, null and false count as the same (fields
    /// the apps write either way).
    fn keep_field(&mut self, id: u64, t: &Value, e: &mut Value, k: &str, loose: bool) -> bool {
        let same = if loose {
            e.get(k) == t.get(k) || (!is_set(e.get(k)) && !is_set(t.get(k)))
        } else {
            e.get(k) == t.get(k)
        };
        if same {
            return false;
        }
        let changed = self.sets(id, t, e, k);
        match (t.get(k), e.as_object_mut()) {
            (Some(v), Some(o)) => {
                o.insert(k.to_string(), v.clone());
            }
            (None, Some(o)) => {
                o.remove(k);
            }
            _ => {}
        }
        if let Some(f) = self.dmeta.fields.get_mut(&id) {
            f.remove(k);
        }
        changed
    }

    /// Their messages (`chat`, with replies) or a task's activity: what
    /// someone else wrote keeps its author and words; who wrote one stays
    /// who wrote it; a new one is theirs or it is left out.
    fn fix_written(
        &mut self,
        list: &mut Value,
        team: &HashMap<u64, &Value>,
        member: u64,
        chat: bool,
    ) {
        let Some(arr) = list.as_array_mut() else {
            return;
        };
        let keys = if chat { MESSAGE_KEYS } else { COMMENT_KEYS };
        let mut out = Vec::with_capacity(arr.len());
        for mut e in std::mem::take(arr) {
            let Some(id) = written_id(&e) else {
                // every message has an id: one without can only be made up
                // (task activity got ids from fill_activity_ids)
                if !chat {
                    out.push(e);
                }
                continue;
            };
            match team.get(&id) {
                Some(t) => {
                    let own = author_of(t) == Some(member);
                    let change = self.their_change(id);
                    let mut changed = false;
                    let protect: &[&str] = if own { &["author"] } else { keys };
                    for k in protect {
                        changed |= self.keep_field(id, t, &mut e, k, false);
                    }
                    if chat {
                        // the author's own: their preview, poll, forward;
                        // the server's own: even on their own message
                        let author_keys: &[&str] = if own { &[] } else { AUTHOR_MESSAGE_KEYS };
                        let server_keys: &[&str] = if self.server {
                            &[]
                        } else {
                            SERVER_MESSAGE_KEYS
                        };
                        for k in author_keys.iter().chain(server_keys) {
                            changed |= self.keep_field(id, t, &mut e, k, true);
                        }
                    }
                    // (an entry their copy misses or still has because it
                    // hadn't heard of someone's newer reaction or vote yet
                    // changes nothing: `sets`)
                    changed |= others_differing(t, &e, member)
                        .iter()
                        .any(|p| self.sets(id, t, &e, p));
                    if keep_others_entries(t, &mut e, member) {
                        if let Some(f) = self.dmeta.fields.get_mut(&id) {
                            f.retain(|k, _| !someone_elses_entry(k, member));
                        }
                    }
                    if changed {
                        self.out.bump.insert(id, (change, 0));
                        self.out.refused = true;
                    }
                }
                None => {
                    let written = chat || is_comment(&e);
                    let imported = e.get("imported").is_some_and(|i| !i.is_null());
                    let forged = written && (author_of(&e) != Some(member) || imported);
                    // nor a bot's, nor with someone else's reactions or votes
                    let marked = chat && !self.server && server_marked(&e);
                    let others = !self.server && others_entries(&e, member);
                    // one the team deleted coming back from the Trash is no
                    // forgery, when it says just what it said then (any
                    // deleted id is known to all: no other words under it)
                    let back = self.cmeta.has("tombs", id)
                        && self.graves.get(&id) == Some(&written_mark(&e, chat));
                    if (forged || marked || others) && !back {
                        self.leave_out(&wb_sync::ids_within(&e));
                        continue;
                    }
                }
            }
            if chat {
                if let Some(r) = e.get_mut("replies") {
                    self.fix_written(r, team, member, true);
                }
            }
            out.push(e);
        }
        *arr = out;
    }
}

/// Whether `member` made task `t` (or duplicated it from another): a line
/// of its history says so, as `Task::made_by` in the app reads it.
fn made_task(t: &Value, member: u64) -> bool {
    array_at(t, "activity").iter().any(|a| {
        author_of(a) == Some(member)
            && !is_comment(a)
            && a.get("text").and_then(|x| x.as_str()).is_some_and(|x| {
                x == "created this task" || x.starts_with("duplicated this task from ")
            })
    })
}

/// The team's tasks (in `in_lists`) and docs (among `docs`) that `member`
/// may delete in a space they only view or comment in: what they made, with
/// the subtasks and sub pages under it (which go along, as in the app).
fn own_items(
    canon: &Value,
    member: u64,
    in_lists: &dyn Fn(&Value) -> bool,
    docs: &HashSet<u64>,
) -> HashSet<u64> {
    let tasks: Vec<&Value> = array_at(canon, "tasks")
        .iter()
        .filter(|t| in_lists(t))
        .collect();
    let pages: Vec<&Value> = array_at(canon, "docs")
        .iter()
        .filter(|d| written_id(d).is_some_and(|i| docs.contains(&i)))
        .collect();
    let mut out: HashSet<u64> = tasks
        .iter()
        .filter(|t| made_task(t, member))
        .chain(
            pages
                .iter()
                .filter(|d| u64_field(d, "owner") == Some(member)),
        )
        .filter_map(|x| written_id(x))
        .collect();
    loop {
        let more: Vec<u64> = tasks
            .iter()
            .chain(&pages)
            .filter(|x| u64_field(x, "parent").is_some_and(|p| out.contains(&p)))
            .filter_map(|x| written_id(x))
            .filter(|i| !out.contains(i))
            .collect();
        if more.is_empty() {
            return out;
        }
        out.extend(more);
    }
}

/// Docs in space `sid`, with their sub pages, among `docs`; `seed` are
/// pages already known to be in it.
fn docs_in(docs: &[Value], sid: u64, seed: &HashSet<u64>) -> HashSet<u64> {
    let mut out: HashSet<u64> = seed.clone();
    out.extend(
        docs.iter()
            .filter(|d| u64_field(d, "space") == Some(sid))
            .filter_map(written_id),
    );
    loop {
        let more: Vec<u64> = docs
            .iter()
            .filter(|d| u64_field(d, "parent").is_some_and(|p| out.contains(&p)))
            .filter_map(written_id)
            .filter(|i| !out.contains(i))
            .collect();
        if more.is_empty() {
            return out;
        }
        out.extend(more);
    }
}

/// Fix up a copy from `member` (an owner or admin when `manages`) before it
/// is merged into the team's copy `canon`: see the top of this file.
/// `server`: the server made it for them (hooks.rs, notes.rs, joins), not
/// their app (`SERVER_MESSAGE_KEYS`).
#[allow(clippy::too_many_arguments)]
pub fn guard(
    canon: &Value,
    data: &mut Value,
    member: u64,
    manages: bool,
    owners: &[u64],
    now: i64,
    graves: &BTreeMap<u64, (u64, i64)>,
    trashed: &BTreeMap<u64, (u64, i64)>,
    server: bool,
) -> PutBack {
    let all_theirs = array_at(canon, "spaces")
        .iter()
        .all(|s| wb_sync::space_level(s, member, manages) == Some(Level::Full));
    if all_theirs && manages && owners.is_empty() {
        return PutBack::default();
    }
    // (a plain member's comments are checked one by one: see guard_authors)
    if !all_theirs || !manages {
        wb_sync::fill_activity_ids(data);
    }
    let dfp = wb_sync::fingerprints(data);
    // (one walk: every id the team has, and its fingerprints of theirs)
    let mut team = crate::IdSet::default();
    let cfp = wb_sync::fingerprints_where(canon, &mut |id| {
        team.insert(id);
        dfp.contains_key(&id)
    });
    let mut cx = Cx {
        cmeta: TeamMeta::of(canon),
        dmeta: meta_of(data),
        team,
        cfp,
        dfp,
        out: PutBack::default(),
        now,
        graves: graves.iter().map(|(id, (m, _))| (*id, *m)).collect(),
        trashed: trashed
            .iter()
            .filter(|(_, (m, _))| *m == member)
            .map(|(id, _)| *id)
            .collect(),
        mine: HashSet::new(),
        server,
    };
    for s in array_at(canon, "spaces") {
        let Some(sid) = written_id(s) else { continue };
        let level = wb_sync::space_level(s, member, manages);
        if level == Some(Level::Full) {
            continue;
        }
        let inner = wb_sync::ids_within(s);
        let lists: HashSet<u64> = inner.iter().copied().filter(|i| *i != sid).collect();
        let team_docs = docs_in(array_at(canon, "docs"), sid, &HashSet::new());
        let their_docs = docs_in(array_at(data, "docs"), sid, &team_docs);
        let in_lists = |x: &Value| u64_field(x, "list_id").is_some_and(|l| lists.contains(&l));
        let in_space = |x: &Value| u64_field(x, "space") == Some(sid);
        let canon_has =
            |x: &Value, set: &HashSet<u64>| written_id(x).is_some_and(|i| set.contains(&i));
        if level.is_some_and(|l| l >= Level::Edit) {
            // Edit: everything inside, but not the space's own settings or
            // sharing, and not deleting it
            match array_at_mut(data, "spaces")
                .and_then(|a| a.iter_mut().find(|x| written_id(x) == Some(sid)))
            {
                Some(ds) => {
                    let telling = wb_sync::own_fields(ds) != wb_sync::own_fields(s);
                    let mut fixed = s.clone();
                    for (k, v) in ds.as_object().into_iter().flatten() {
                        // only what holds items already (lists, folders,
                        // statuses): a setting sent as a list of items would
                        // otherwise merge as items and replace it (`sharing`
                        // turned into a list opens the space to everyone)
                        let holds_items = match s.get(k.as_str()) {
                            Some(team) => team.is_array(),
                            None => SPACE_ITEMS.contains(&k.as_str()),
                        };
                        if holds_items
                            && (is_items(v) || v.as_array().is_some_and(|a| a.is_empty()))
                        {
                            fixed[k.as_str()] = v.clone();
                        }
                    }
                    *ds = fixed;
                    cx.keep(sid, telling);
                }
                None if cx.dmeta.tombs.contains_key(&sid) => {
                    // deleting the space takes what's in it along: all of it comes back
                    for id in &inner {
                        cx.undelete(*id);
                    }
                    for (path, inside) in [
                        ("tasks", &in_lists as &dyn Fn(&Value) -> bool),
                        ("docs", &|x: &Value| canon_has(x, &team_docs)),
                        ("extra.dashboards", &in_space),
                        ("extra.forms", &in_lists),
                    ] {
                        for x in array_at(canon, path).iter().filter(|x| inside(x)) {
                            for id in wb_sync::ids_within(x) {
                                cx.undelete(id);
                            }
                        }
                    }
                }
                None => {}
            }
            continue;
        }
        // View, Comment or closed: the space and everything in it stay the team's
        if let Some(ds) = array_at_mut(data, "spaces")
            .and_then(|a| a.iter_mut().find(|x| written_id(x) == Some(sid)))
        {
            let theirs = std::mem::replace(ds, s.clone());
            let extra: Vec<u64> = wb_sync::ids_within(&theirs)
                .into_iter()
                .filter(|i| !inner.contains(i))
                .collect();
            cx.leave_out(&extra);
        }
        for id in &inner {
            cx.keep(*id, true);
        }
        let comments = level == Some(Level::Comment);
        let reads = level.is_some();
        let own_comment = move |a: &Value| {
            comments
                && a.get("comment").and_then(|c| c.as_bool()) == Some(true)
                && u64_field(a, "author") == Some(member)
        };
        let own_view = move |v: &Value| reads && u64_field(v, "member") == Some(member);
        // a comment on a doc's text, or a reply under one (DocComment in
        // src/model/doc_comments.rs): theirs to add and delete
        let own_doc_item = move |v: &Value| {
            own_view(v)
                || (comments
                    && u64_field(v, "author") == Some(member)
                    && v.get("text").is_some_and(Value::is_string)
                    && v.get("ts").is_some()
                    && v.get("comment").is_none())
        };
        cx.mine = if reads {
            own_items(canon, member, &in_lists, &team_docs)
        } else {
            HashSet::new()
        };
        // a task's `updated` moves with a comment: put back without a word
        cx.guard_items(
            canon,
            data,
            "tasks",
            &in_lists,
            &in_lists,
            Some(&own_comment),
            &["updated"],
        );
        cx.guard_items(
            canon,
            data,
            "docs",
            &|x| canon_has(x, &team_docs),
            &|x| canon_has(x, &their_docs),
            Some(&own_doc_item),
            &[],
        );
        cx.guard_items(
            canon,
            data,
            "extra.dashboards",
            &in_space,
            &in_space,
            None,
            &[],
        );
        cx.guard_items(canon, data, "extra.forms", &in_lists, &in_lists, None, &[]);
        cx.mine.clear();
    }
    if !manages {
        cx.guard_people(canon, data, member);
        cx.keep_visible(canon, data, member);
    } else if !owners.is_empty() {
        // an admin, while the workspace has an owner (one without keeps
        // its admins in charge of everything)
        cx.guard_entries(canon, data, owners);
        cx.guard_values(canon, data, OWNER_VALUES);
    }
    if !manages || !owners.is_empty() {
        cx.guard_channel_names(canon, data);
    }
    let meta = std::mem::take(&mut cx.dmeta);
    set_meta(data, &meta);
    cx.out
}

/// After merging a copy fixed up by `guard`: the team's stamps for what its
/// sender changed go past theirs, and what they made where they may not
/// gets a tombstone, so their app takes the team's version back.
pub fn put_back(canon: &mut Value, fix: &PutBack) {
    if fix.bump.is_empty() && fix.bury.is_empty() && fix.revive.is_empty() && fix.values.is_empty()
    {
        return;
    }
    let present = ids_in(canon);
    let mut meta = meta_of(canon);
    for (id, (stamp, moved)) in &fix.bump {
        if !present.contains(id) {
            continue;
        }
        // without field stamps every field counts as changed at the item's
        // stamp, so all of the team's version wins over theirs
        let base = meta
            .fields
            .remove(id)
            .and_then(|f| f.values().max().copied())
            .unwrap_or(0);
        let s = meta.stamps.entry(*id).or_insert(0);
        *s = (*s).max(stamp.saturating_add(1)).max(base);
        if *moved > 0 {
            let m = meta.moved.entry(*id).or_insert(0);
            *m = (*m).max(moved.saturating_add(1));
        }
    }
    for (id, t) in &fix.bury {
        let e = meta.tombs.entry(*id).or_insert(0);
        *e = (*e).max(*t);
    }
    for (id, t) in &fix.revive {
        if !present.contains(id) {
            continue;
        }
        let tomb = meta.tombs.entry(*id).or_insert(0);
        *tomb = (*tomb).max(*t);
        let tomb = *tomb;
        let r = meta.revived.entry(*id).or_insert(0);
        *r = (*r).max(tomb.saturating_add(1));
        let r = *r;
        // a newer stamp too, so an update that carries only what changed
        // (a delta) brings the item back whole to the app that deleted it
        meta.fields.remove(id);
        let s = meta.stamps.entry(*id).or_insert(0);
        *s = (*s).max(r);
    }
    for (path, stamp) in &fix.values {
        let s = meta.values.entry(path.clone()).or_insert(0);
        *s = (*s).max(stamp.saturating_add(1));
    }
    set_meta(canon, &meta);
}
