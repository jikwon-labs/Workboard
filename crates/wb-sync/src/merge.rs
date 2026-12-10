// Merging copies item by item and field by field, newest change winning.

use super::*;
use std::collections::BTreeSet;

pub(crate) type Cands<'a> = HashMap<u64, Vec<(usize, Option<u64>, &'a Value)>>;

pub(crate) struct Ctx<'a> {
    stamps: Vec<&'a BTreeMap<u64, i64>>,
    tombs: &'a BTreeMap<u64, i64>,
    revived: &'a BTreeMap<u64, i64>,
    out: BTreeMap<u64, i64>,
    /// id -> every copy of the item, in every source and every place.
    cands: HashMap<u64, Vec<(usize, &'a Value)>>,
    /// id -> the item it sits in, in the newest copy (None at the top).
    home: HashMap<u64, Option<u64>>,
    /// id -> when it moved there (0: not known)
    home_moved: HashMap<u64, i64>,
    out_moved: BTreeMap<u64, i64>,
    /// source -> whether that copy knows the `DEFAULT_WHEN_MISSING` fields
    /// (`SyncMeta.v` 2 and later).
    omits_defaults: Vec<bool>,
    /// source -> its field stamps
    fields: Vec<&'a BTreeMap<u64, BTreeMap<String, i64>>>,
    out_fields: BTreeMap<u64, BTreeMap<String, i64>>,
    /// Items that came out exactly as this copy had them, with everything
    /// inside them (see `untouched`).
    kept: std::collections::HashSet<u64>,
    /// While merging a top-level collection: its place in `SHARED`, and
    /// where each of this copy's items is in it. Such an item that comes
    /// out untouched is moved over afterwards instead of copied: a
    /// `KEEP` stand-in holds its place until then (see `put_back`).
    top: Option<(usize, HashMap<u64, usize>)>,
    /// (collection, place in this copy's list) of each stand-in
    slots: Vec<(usize, usize)>,
    /// Whether a top-level collection is put in time order when all its
    /// items have one (`merge_scoped` does that itself, over the whole
    /// collection, after merging only part of it).
    sort_top: bool,
}

#[cfg(test)]
thread_local! {
    /// Tests: merge every item the long way (no `Ctx::untouched`).
    pub(crate) static LONG_WAY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Tests: how many items came out untouched the quick way.
    pub(crate) static QUICK: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The field of a stand-in for an untouched top-level item (`Ctx::top`).
const KEEP: &str = "\u{0}wb-keep";

/// Every item with an id in one source, with the item it sits in.
pub(crate) fn collect<'a>(src: usize, arr: &'a [Value], parent: Option<u64>, out: &mut Cands<'a>) {
    for item in arr {
        if let (Some(id), Some(obj)) = (id_of(item), item.as_object()) {
            out.entry(id).or_default().push((src, parent, item));
            for (_, child) in obj {
                if is_id_array(child) {
                    collect(src, child.as_array().unwrap(), Some(id), out);
                }
            }
        }
    }
}

impl<'a> Ctx<'a> {
    fn new(
        stamps: Vec<&'a BTreeMap<u64, i64>>,
        fields: Vec<&'a BTreeMap<u64, BTreeMap<String, i64>>>,
        moved: Vec<Option<&'a BTreeMap<u64, i64>>>,
        tombs: &'a BTreeMap<u64, i64>,
        revived: &'a BTreeMap<u64, i64>,
        all: Cands<'a>,
    ) -> Self {
        let omits_defaults: Vec<bool> = moved.iter().map(|m| m.is_some()).collect();
        let mut cands = HashMap::new();
        let mut home = HashMap::new();
        let mut home_moved = HashMap::new();
        // the copy that moved it last decides where the item is (copies that
        // don't keep move times count their item's last change as one), then
        // the newest copy; on a tie the place with the larger id (none
        // first), then a copy that keeps move times, so every device picks
        // the same place
        let key = |src: usize, id: u64, parent: Option<u64>| {
            let s = stamps[src].get(&id).copied().unwrap_or(0);
            let m = match moved[src] {
                Some(m) => m.get(&id).copied().unwrap_or(0),
                None => s,
            };
            (
                m,
                s,
                parent.map_or((0, 0), |p| (1, p)),
                moved[src].is_some(),
            )
        };
        for (id, list) in all {
            let mut best = list[0];
            let mut best_key = key(best.0, id, best.1);
            for c in &list[1..] {
                let k = key(c.0, id, c.1);
                if k > best_key {
                    best = *c;
                    best_key = k;
                }
            }
            home.insert(id, best.1);
            // a move time worth keeping: one the deciding copy keeps, or a
            // real move (the copies disagree where it is). Copies that don't
            // keep move times otherwise record nothing, or every item they
            // win would get one.
            let recorded = if moved[best.0].is_some() || list.iter().any(|c| c.1 != best.1) {
                best_key.0
            } else {
                list.iter()
                    .filter_map(|c| moved[c.0].and_then(|m| m.get(&id)).copied())
                    .max()
                    .unwrap_or(0)
            };
            home_moved.insert(id, recorded);
            cands.insert(id, list.into_iter().map(|(s, _, v)| (s, v)).collect());
        }
        Ctx {
            stamps,
            tombs,
            revived,
            out: BTreeMap::new(),
            cands,
            home,
            home_moved,
            out_moved: BTreeMap::new(),
            omits_defaults,
            fields,
            out_fields: BTreeMap::new(),
            kept: Default::default(),
            top: None,
            slots: vec![],
            sort_top: true,
        }
    }

    /// Whether merging the item `id` gives back exactly this copy's version
    /// of it, with everything inside it, and its bookkeeping as it is: it
    /// is only here (no other copy has it or anything inside it), alive, and
    /// already in the shape a merge leaves it in (see `Look::untouched`).
    /// Such an item is copied as it is, which is much quicker.
    fn untouched(&self, id: u64) -> bool {
        let Some([(0, x)]) = self.cands.get(&id).map(|l| l.as_slice()) else {
            return false;
        };
        let look = Look {
            stamps: self.stamps[0],
            fields: self.fields[0],
            tombs: self.tombs,
            revived: self.revived,
        };
        let only_here = |c: u64| matches!(self.cands.get(&c).map(|l| l.as_slice()), Some([(0, _)]));
        look.untouched(id, x, &only_here)
    }

    /// An item `untouched` said comes out as it is, with everything
    /// inside it: its bookkeeping as merging it would note it.
    fn keep_untouched(&mut self, x: &'a Value) {
        fn go(cx: &mut Ctx, x: &Value) {
            let (Some(id), Some(obj)) = (id_of(x), x.as_object()) else {
                return;
            };
            cx.out
                .insert(id, cx.stamps[0].get(&id).copied().unwrap_or(0));
            if let Some(m) = cx.home_moved.get(&id).filter(|m| **m > 0) {
                cx.out_moved.insert(id, *m);
            }
            if let Some(e) = cx.fields[0].get(&id) {
                cx.out_fields.insert(id, e.clone());
            }
            for (_, child) in obj {
                if is_id_array(child) {
                    for c in child.as_array().unwrap() {
                        go(cx, c);
                    }
                }
            }
        }
        if let Some(id) = id_of(x) {
            self.kept.insert(id);
        }
        go(self, x);
    }

    fn alive(&self, id: u64) -> bool {
        alive_in(self.tombs, self.revived, id)
    }
}

/// What `Look::untouched` reads of this copy: its stamps and field stamps,
/// and every copy's deletes and restores.
struct Look<'a> {
    stamps: &'a BTreeMap<u64, i64>,
    fields: &'a BTreeMap<u64, BTreeMap<String, i64>>,
    tombs: &'a BTreeMap<u64, i64>,
    revived: &'a BTreeMap<u64, i64>,
}

/// Whether `id` is there: never deleted, or restored after its delete.
fn alive_in(tombs: &BTreeMap<u64, i64>, revived: &BTreeMap<u64, i64>, id: u64) -> bool {
    match tombs.get(&id) {
        None => true,
        Some(t) => revived.get(&id).map_or(false, |r| r > t),
    }
}

impl Look<'_> {
    /// Whether merging `x`, this copy's item `id`, gives back exactly `x`,
    /// with everything inside it, and its bookkeeping as it is, when it is
    /// only in this copy: alive and already in the shape a merge leaves it
    /// in (`merge_fields` and `merge_arr` would rebuild it field by field
    /// into the same thing). `only_here` says whether an item inside it is
    /// only here too (no other copy has it). Anything a merge could
    /// reorder or tidy (reactions, time entries or running timers not as a
    /// merge writes them, items out of time order, entries without an id
    /// among the items, field stamps a merge would leave out) takes the
    /// long way.
    fn untouched(&self, id: u64, x: &Value, only_here: &dyn Fn(u64) -> bool) -> bool {
        #[cfg(test)]
        if LONG_WAY.with(|l| l.get()) {
            return false;
        }
        if !alive_in(self.tombs, self.revived, id) {
            return false;
        }
        let Some(obj) = x.as_object() else {
            return false;
        };
        let nonempty = |k: &str| obj.get(k).is_some_and(|v| v.is_array() && !is_empty_arr(v));
        // time entries and running timers as `put_time_entries` and
        // `put_timers` write them
        let entries = match obj.get("time_entries") {
            Some(v) if nonempty("time_entries") => match entry_parts(v) {
                Some(parts) if entries_in_order(&parts) => Some(parts),
                _ => return false,
            },
            _ => None,
        };
        if !timers_as_merged(obj) {
            return false;
        }
        let listed = self.fields.get(&id);
        let stamp = self.stamps.get(&id).copied().unwrap_or(0);
        let base = listed.and_then(|e| e.get("")).copied().unwrap_or(stamp);
        // reactions are put back in the order they were added
        let pairs = match obj.get("reactions") {
            Some(v) if nonempty("reactions") => match reaction_pairs(v) {
                Some(pairs) => {
                    if !reactions_in_order(v, &pairs, listed, base) {
                        return false;
                    }
                    pairs
                }
                // not reactions as the app writes them: an ordinary field
                None => vec![],
            },
            _ => vec![],
        };
        if let Some(e) = listed {
            // a base the same as the stamp is left out
            if e.contains_key("") && base == stamp {
                return false;
            }
            for (k, t) in e {
                if k.is_empty() {
                    continue;
                }
                if SPLIT_LATER.contains(&k.as_str()) {
                    return false;
                }
                let present = match k.split_once('/') {
                    Some((f @ ("custom" | "votes"), key)) => obj
                        .get(f)
                        .and_then(|c| c.as_object())
                        .is_some_and(|c| c.contains_key(key)),
                    Some(("reactions", pair)) => pairs
                        .iter()
                        .any(|(e, u)| pair.rsplit_once('/') == Some((e.as_str(), &u.to_string()))),
                    Some(("time_entries", _)) => match (&entries, obj.get("time_entries")) {
                        (Some(parts), _) => parts.iter().any(|(p, _)| p == k),
                        // (an empty list or none: no entry there)
                        (None, None) => false,
                        (None, Some(v)) if is_empty_arr(v) => false,
                        _ => return false,
                    },
                    Some(_) => return false,
                    None => match obj.get(k.as_str()) {
                        None => false,
                        Some(v) => {
                            if k == "reactions"
                                || LOCAL_KEYS.contains(&k.as_str())
                                || APPEND_KEYS.contains(&k.as_str())
                                || TIMER_KEYS.contains(&k.as_str())
                                || is_id_array(v)
                            {
                                return false;
                            }
                            !is_empty_arr(v)
                        }
                    },
                };
                // a field that is there and changed at the base is left out
                if present && *t == base {
                    return false;
                }
            }
        }
        for (k, v) in obj {
            if is_id_array(v) {
                let a = v.as_array().unwrap();
                // entries without an id go after the items
                if let Some(first_loose) = a.iter().position(|x| id_of(x).is_none()) {
                    if a[first_loose..].iter().any(|x| id_of(x).is_some()) {
                        return false;
                    }
                }
                let items = a.iter().filter(|x| id_of(x).is_some());
                // messages and replies read in time order
                let times: Option<Vec<i64>> = items
                    .clone()
                    .map(|x| x.get("ts").and_then(|t| t.as_i64()))
                    .collect();
                if times.is_some_and(|t| t.windows(2).any(|w| w[0] > w[1])) {
                    return false;
                }
                for c in items {
                    if !id_of(c).is_some_and(|i| only_here(i) && self.untouched(i, c, only_here)) {
                        return false;
                    }
                }
            } else if APPEND_KEYS.contains(&k.as_str()) {
                // kept once each, in time order
                let Some(a) = v.as_array() else {
                    return false;
                };
                let ts = |x: &Value| x.get("ts").and_then(|t| t.as_i64()).unwrap_or(0);
                if a.windows(2).any(|w| ts(&w[0]) > ts(&w[1])) {
                    return false;
                }
                let mut run = 0;
                for i in 1..a.len() {
                    if ts(&a[i]) != ts(&a[run]) {
                        run = i;
                    } else if a[run..i].contains(&a[i]) {
                        return false;
                    }
                }
            }
        }
        true
    }
}

/// Whether a task's time entries (their parts, `entry_parts`) are in the
/// order `put_time_entries` puts them in: by start, then whose, then part.
fn entries_in_order(parts: &[(String, std::borrow::Cow<'_, Value>)]) -> bool {
    let key = |(p, v): &(String, std::borrow::Cow<'_, Value>)| {
        (
            v.get("start").and_then(|s| s.as_i64()).unwrap_or(0),
            v.get("member").and_then(|m| m.as_u64()).unwrap_or(0),
            p.clone(),
        )
    };
    parts.windows(2).all(|w| key(&w[0]) <= key(&w[1]))
}

/// Whether a task's running timers are as `put_timers` writes them (or
/// none run): the first by (whose, start) in the field older apps read,
/// the rest in `timers`, nothing else in those fields.
fn timers_as_merged(obj: &Map<String, Value>) -> bool {
    let mut timers: Vec<(u64, i64)> = timer_list(obj).into_iter().map(|t| (t.0, t.1)).collect();
    if timers.is_empty() {
        return true;
    }
    timers.sort_by_key(|(m, st)| (*m != 0, *st, *m));
    let (m, st) = timers[0];
    let rest: Vec<Value> = timers[1..]
        .iter()
        .map(|(m, st)| serde_json::json!({"member": m, "start": st}))
        .collect();
    obj.get("timer_started") == Some(&Value::from(st))
        && obj.get("timer_by") == (m != 0).then(|| Value::from(m)).as_ref()
        && match obj.get("timers") {
            None => rest.is_empty(),
            Some(Value::Array(a)) => !rest.is_empty() && *a == rest,
            Some(_) => false,
        }
}

/// Whether an item's reactions (`v`, of which `pairs`) are already as
/// `put_reactions` writes them: one entry per emoji with just its emoji and
/// people, in the order they were added (`read_part`: by the field stamps
/// `listed`, else at `base`).
fn reactions_in_order(
    v: &Value,
    pairs: &[(String, u64)],
    listed: Option<&BTreeMap<String, i64>>,
    base: i64,
) -> bool {
    // no field stamps for reactions: every one at the base
    let listed = listed.filter(|l| {
        l.range::<str, _>((
            std::ops::Bound::Included("reactions"),
            std::ops::Bound::Unbounded,
        ))
        .next()
        .is_some_and(|(k, _)| k.starts_with("reactions"))
    });
    let mut timed: Vec<(i64, &str, u64)> = pairs
        .iter()
        .map(|(e, u)| {
            let t = listed
                .and_then(|l| {
                    l.get(&format!("reactions/{}/{}", e, u))
                        .or_else(|| l.get("reactions"))
                })
                .copied()
                .unwrap_or(base);
            (t, e.as_str(), *u)
        })
        .collect();
    timed.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(b.1)).then(a.2.cmp(&b.2)));
    let mut groups: Vec<(&str, Vec<u64>)> = vec![];
    for (_, e, u) in timed {
        match groups.iter_mut().find(|(x, _)| *x == e) {
            Some((_, users)) => users.push(u),
            None => groups.push((e, vec![u])),
        }
    }
    let Some(have) = v.as_array() else {
        return false;
    };
    have.len() == groups.len()
        && have.iter().zip(&groups).all(|(r, (e, users))| {
            r.as_object().is_some_and(|o| o.len() == 2)
                && r.get("emoji").and_then(|x| x.as_str()) == Some(*e)
                && r.get("users").and_then(|x| x.as_array()).is_some_and(|a| {
                    a.len() == users.len()
                        && a.iter()
                            .zip(users)
                            .all(|(x, u)| x.as_u64() == Some(*u) && x.is_u64())
                })
        })
}

/// One copy of an item, as `merge_fields` sees it.
pub(crate) struct Side<'a> {
    obj: &'a Map<String, Value>,
    parts: Vec<(String, std::borrow::Cow<'a, Value>)>,
    /// `parts` by name
    by_name: HashMap<String, usize>,
    /// when its fields not listed in `listed` changed
    base: i64,
    listed: Option<&'a BTreeMap<String, i64>>,
    omits: bool,
}

/// When a copy's version of `part` was set, or None when the copy can't
/// tell (it doesn't have the part, and may simply not know the field).
/// A part that is there changed at its stamp in the field stamps, or else
/// at the base. A missing part is taken away as of its stamp, or as of the
/// base when the copy knows it would be there: a field the app leaves out
/// at its default (`DEFAULT_WHEN_MISSING`, from apps that do), an element
/// missing from a list the copy has.
pub(crate) fn read_part(
    sd: &Side,
    part: &str,
    present: bool,
    in_vec: &std::collections::HashSet<u64>,
) -> Option<i64> {
    if let Some(e) = sd.listed {
        if let Some(t) = e.get(part) {
            return Some(*t);
        }
        // a stamp for a whole field from before it was split stands for
        // each of its elements
        if let Some((f, _)) = part.split_once('/') {
            if let Some(t) = e.get(f) {
                return Some(*t);
            }
        }
    }
    let counts = present
        || match part.split_once('/') {
            Some(("reactions", _)) => {
                sd.omits || sd.obj.get("reactions").is_some_and(|v| !is_empty_arr(v))
            }
            Some(("time_entries", _)) => {
                sd.omits || sd.obj.get("time_entries").is_some_and(|v| !is_empty_arr(v))
            }
            Some(("custom", _)) => {
                sd.omits
                    || sd
                        .obj
                        .get("custom")
                        .and_then(|v| v.as_object())
                        .is_some_and(|o| !o.is_empty())
            }
            // only a copy that has votes can have taken one away: an app
            // from before polls leaves the field out (and its copy always
            // "omits defaults"), and must not take the team's votes away
            Some(("votes", _)) => sd
                .obj
                .get("votes")
                .and_then(|v| v.as_object())
                .is_some_and(|o| !o.is_empty()),
            Some(("timers", m)) => {
                let m: u64 = m.parse().unwrap_or(0);
                // an app that doesn't know `timers` can't have stopped one there
                sd.omits
                    || sd.obj.contains_key("timers")
                    || (sd.obj.contains_key("timer_started") && !in_vec.contains(&m))
            }
            _ => DEFAULT_WHEN_MISSING.contains(&part) && sd.omits,
        };
    counts.then_some(sd.base)
}

/// When copy `item` of item `id`, with its copy's bookkeeping `meta`, set
/// its version of `part` ("text", "reactions/👍/3", "votes/3"), as the
/// merge reads it (`read_part`): None when the copy can't tell. Of two
/// copies, the one with the later time has the version the merge keeps;
/// an earlier one is a copy that hadn't heard of the change yet.
pub fn part_stamp(meta: &SyncMeta, id: u64, item: &Value, part: &str) -> Option<i64> {
    let obj = item.as_object()?;
    let present = parts_of(obj).iter().any(|(p, _)| p == part);
    let listed = meta.fields.get(&id);
    let stamp = meta.stamps.get(&id).copied().unwrap_or(0);
    let sd = Side {
        obj,
        parts: vec![],
        by_name: HashMap::new(),
        base: listed.and_then(|e| e.get("")).copied().unwrap_or(stamp),
        listed,
        // as `sources_meta` tells it
        omits: meta.v >= 2,
    };
    let in_vec = timer_list(obj)
        .into_iter()
        .filter(|t| t.2)
        .map(|t| t.0)
        .collect();
    read_part(&sd, part, present, &in_vec)
}

/// Whether `a` beats `b` when both were set at the same moment, the same
/// way on every device (and in the iPhone app): a value beats none, then
/// the larger as JSON text (keys in order).
pub(crate) fn tie_wins(a: Option<&Value>, b: Option<&Value>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => {
            a != b
                && serde_json::to_string(a).unwrap_or_default()
                    > serde_json::to_string(b).unwrap_or_default()
        }
        (a, b) => a.is_some() && b.is_none(),
    }
}

/// Whether copy `a` of an item is the newest rather than `b` when both have
/// the same stamp (`merge_arr`), the same way on every device: by their own
/// fields (not the items inside, the ever-growing or the personal ones) as
/// `tie_wins` compares them, then a copy that leaves defaults out.
fn tie_item_wins(a: &Value, a_omits: bool, b: &Value, b_omits: bool) -> bool {
    fn own(v: &Value) -> impl Iterator<Item = (&String, &Value)> {
        v.as_object().into_iter().flatten().filter(|(k, x)| {
            !is_id_array(x)
                && !APPEND_KEYS.contains(&k.as_str())
                && !LOCAL_KEYS.contains(&k.as_str())
        })
    }
    if !own(a).eq(own(b)) {
        let text = |v: &Value| {
            let o: Map<String, Value> = own(v).map(|(k, x)| (k.clone(), x.clone())).collect();
            serde_json::to_string(&o).unwrap_or_default()
        };
        return text(a) > text(b);
    }
    a_omits && !b_omits
}

/// What `merge_fields` decided: the fields, the field names it decided
/// (ones it left out stay out), and for lists of items the entries without
/// an id that go after the merged items.
pub(crate) type Merged = (
    Map<String, Value>,
    std::collections::HashSet<String>,
    HashMap<String, Value>,
);

/// Merge the own fields of one item's copies part by part (see
/// `SyncMeta::fields`): for each part the copy that set it last wins.
/// `stamp` is the item's merged stamp, `newest` the newest copy's fields.
pub(crate) fn merge_fields<'a>(
    cx: &mut Ctx<'a>,
    id: u64,
    list: &[(usize, &'a Value)],
    stamp: i64,
    newest: &Map<String, Value>,
) -> Merged {
    use std::collections::HashSet;
    // fields holding items in any copy merge as items
    let child: HashSet<&str> = list
        .iter()
        .filter_map(|c| c.1.as_object())
        .flat_map(|o| {
            o.iter()
                .filter(|(_, v)| is_id_array(v))
                .map(|(k, _)| k.as_str())
        })
        .collect();
    let sides: Vec<Side> = list
        .iter()
        .filter_map(|c| {
            let obj = c.1.as_object()?;
            let s = cx.stamps[c.0].get(&id).copied().unwrap_or(0);
            let listed = cx.fields[c.0].get(&id);
            // a list of items keeps only its entries without an id here
            let parts: Vec<_> = parts_of(obj)
                .into_iter()
                .filter(|(p, _)| !child.contains(part_field(p)) || child.contains(p.as_str()))
                .collect();
            let mut by_name = HashMap::with_capacity(parts.len());
            for (i, (p, _)) in parts.iter().enumerate() {
                // the first of a name, as a search from the start finds
                by_name.entry(p.clone()).or_insert(i);
            }
            Some(Side {
                obj,
                parts,
                by_name,
                base: listed.and_then(|e| e.get("")).copied().unwrap_or(s),
                listed,
                omits: cx.omits_defaults.get(c.0).copied().unwrap_or(false),
            })
        })
        .collect();
    let any_entry = sides.iter().any(|s| s.listed.is_some());
    // parts in the order the newest copy has them, so every side ends up
    // with the same order
    let mut order: Vec<&str> = vec![];
    let mut seen = HashSet::new();
    let first = sides
        .iter()
        .position(|sd| std::ptr::eq(sd.obj, newest))
        .unwrap_or(0);
    for sd in sides[first..].iter().chain(&sides[..first]) {
        for (p, _) in &sd.parts {
            if seen.insert(p.as_str()) {
                order.push(p);
            }
        }
        for p in sd.listed.into_iter().flat_map(|e| e.keys()) {
            // (a whole split field's stamp is read for each of its elements)
            if !p.is_empty()
                && (!child.contains(part_field(p)) || child.contains(p.as_str()))
                && !SPLIT_LATER.contains(&p.as_str())
                && seen.insert(p.as_str())
            {
                order.push(p);
            }
        }
    }
    let in_vec: HashSet<u64> = sides
        .iter()
        .flat_map(|sd| timer_list(sd.obj).into_iter().filter(|t| t.2).map(|t| t.0))
        .collect();
    let base_out = sides.iter().map(|s| s.base).min().unwrap_or(stamp);
    let mut entry = BTreeMap::new();
    let mut obj = Map::new();
    let mut decided: HashSet<String> = HashSet::new();
    let mut reactions: Vec<(String, u64, i64)> = vec![];
    let mut timers: Vec<(u64, i64)> = vec![];
    let mut entries: Vec<(&str, Value)> = vec![];
    let mut custom = Map::new();
    let mut votes = Map::new();
    let mut loose = HashMap::new();
    for p in order {
        // the stand-in field is the merge's own: a copy never brings one in
        if p == KEEP {
            continue;
        }
        let mut win: Option<(i64, &Side, Option<&Value>)> = None;
        for sd in &sides {
            let val = sd.by_name.get(p).map(|i| sd.parts[*i].1.as_ref());
            let Some(t) = read_part(sd, p, val.is_some(), &in_vec) else {
                continue;
            };
            // on a tie the same value wins on every device: a value beats
            // none, then the larger (and when neither has the part, how
            // they write the field)
            let better = match &win {
                None => true,
                Some(w) => {
                    t > w.0
                        || (t == w.0
                            && (tie_wins(val, w.2)
                                || (val.is_none()
                                    && w.2.is_none()
                                    && tie_wins(sd.obj.get(p), w.1.obj.get(p)))))
                }
            };
            if better {
                win = Some((t, sd, val));
            }
        }
        let Some((t, sd, val)) = win else { continue };
        if any_entry && (val.is_none() || t != base_out) {
            entry.insert(p.to_string(), t);
        }
        if child.contains(p) {
            // the entries without an id of a list of items
            if let Some(v) = val {
                loose.insert(p.to_string(), v.clone());
            }
            continue;
        }
        match p.split_once('/') {
            Some(("reactions", rest)) => {
                decided.insert("reactions".into());
                if let (Some(_), Some((e, u))) = (val, rest.rsplit_once('/')) {
                    if let Ok(u) = u.parse() {
                        reactions.push((e.to_string(), u, t));
                    }
                }
            }
            Some(("time_entries", _)) => {
                decided.insert("time_entries".into());
                if let Some(v) = val {
                    entries.push((p, v.clone()));
                }
            }
            Some(("custom", key)) => {
                decided.insert("custom".into());
                if let Some(v) = val {
                    custom.insert(key.to_string(), v.clone());
                }
            }
            Some(("votes", key)) => {
                decided.insert("votes".into());
                if let Some(v) = val {
                    votes.insert(key.to_string(), v.clone());
                }
            }
            Some(("timers", _)) => {
                for k in TIMER_KEYS {
                    decided.insert(k.to_string());
                }
                if let Some(v) = val {
                    timers.push((
                        v["member"].as_u64().unwrap_or(0),
                        v["start"].as_i64().unwrap_or(0),
                    ));
                }
            }
            _ => {
                decided.insert(p.to_string());
                match val {
                    Some(v) => {
                        obj.insert(p.to_string(), v.clone());
                    }
                    // taken away there; keep how that copy writes it (an empty list)
                    None => {
                        if let Some(v) = sd.obj.get(p) {
                            obj.insert(p.to_string(), v.clone());
                        }
                    }
                }
            }
        }
    }
    if decided.contains("reactions") {
        put_reactions(&mut obj, reactions, newest);
    }
    if decided.contains("timers") {
        put_timers(&mut obj, timers, &sides);
    }
    if decided.contains("time_entries") {
        put_time_entries(&mut obj, entries, &sides);
    }
    if decided.contains("custom") {
        put_custom(&mut obj, custom, &sides);
    }
    if decided.contains("votes") {
        put_votes(&mut obj, votes, &sides);
    }
    if any_entry {
        if base_out != stamp {
            entry.insert(String::new(), base_out);
        }
        cx.out_fields.insert(id, entry);
    }
    (obj, decided, loose)
}

/// The merged reactions, one per (emoji, person), into `obj`, each with
/// the time it was added.
fn put_reactions(
    obj: &mut Map<String, Value>,
    mut reactions: Vec<(String, u64, i64)>,
    newest: &Map<String, Value>,
) {
    // in the order they were added, the same on every device whatever
    // order the copies had them in: emoji by when someone first left it,
    // people by when they did (ties by emoji, then by person)
    reactions.sort_by(|a, b| a.2.cmp(&b.2).then(a.0.cmp(&b.0)).then(a.1.cmp(&b.1)));
    let mut out: Vec<(String, Vec<u64>)> = vec![];
    for (e, u, _) in reactions {
        match out.iter_mut().find(|(x, _)| *x == e) {
            Some((_, users)) => users.push(u),
            None => out.push((e, vec![u])),
        }
    }
    if !out.is_empty() || newest.contains_key("reactions") {
        obj.insert(
            "reactions".into(),
            Value::Array(
                out.into_iter()
                    .map(|(e, users)| serde_json::json!({"emoji": e, "users": users}))
                    .collect(),
            ),
        );
    }
}

/// The merged running timers, one per person, into `obj`: the first in
/// the field older apps read, the rest in `timers`.
fn put_timers(obj: &mut Map<String, Value>, mut timers: Vec<(u64, i64)>, sides: &[Side]) {
    // the same order everywhere: an old timer nobody owns first (only
    // the field older apps read can hold it), then by start
    timers.sort_by_key(|(m, st)| (*m != 0, *st, *m));
    let mut rest = timers.into_iter();
    match rest.next() {
        Some((m, st)) => {
            obj.insert("timer_started".into(), Value::from(st));
            if m != 0 {
                obj.insert("timer_by".into(), Value::from(m));
            }
        }
        None => {
            if sides.iter().any(|sd| sd.obj.contains_key("timer_started")) {
                obj.insert("timer_started".into(), Value::Null);
            }
        }
    }
    let rest: Vec<Value> = rest
        .map(|(m, st)| serde_json::json!({"member": m, "start": st}))
        .collect();
    if !rest.is_empty() {
        obj.insert("timers".into(), Value::Array(rest));
    }
}

/// The merged time entries, one per (person, start), into `obj`.
fn put_time_entries(obj: &mut Map<String, Value>, mut entries: Vec<(&str, Value)>, sides: &[Side]) {
    // the same order everywhere: by start, then whose
    let key = |v: &Value| {
        (
            v.get("start").and_then(|s| s.as_i64()).unwrap_or(0),
            v.get("member").and_then(|m| m.as_u64()).unwrap_or(0),
        )
    };
    entries.sort_by(|(p, a), (q, b)| key(a).cmp(&key(b)).then_with(|| p.cmp(q)));
    if !entries.is_empty() || sides.iter().any(|sd| sd.obj.contains_key("time_entries")) {
        obj.insert(
            "time_entries".into(),
            Value::Array(entries.into_iter().map(|(_, v)| v).collect()),
        );
    }
}

/// The merged custom field values, one per field, into `obj`.
fn put_custom(obj: &mut Map<String, Value>, custom: Map<String, Value>, sides: &[Side]) {
    if !custom.is_empty() || sides.iter().any(|sd| sd.obj.contains_key("custom")) {
        obj.insert("custom".into(), Value::Object(custom));
    }
}

/// The merged votes of a poll, one per person (`"votes": {"<member>":
/// [option, ...]}` on a message), into `obj`: two people voting at once
/// both keep theirs, and a vote changed or taken back stays that way.
fn put_votes(obj: &mut Map<String, Value>, votes: Map<String, Value>, sides: &[Side]) {
    if !votes.is_empty() || sides.iter().any(|sd| sd.obj.contains_key("votes")) {
        obj.insert("votes".into(), Value::Object(votes));
    }
}

/// Merge one array of items. `parent` is the item it sits in (None at the
/// top). An item that moved sits only where its newest copy puts it, and its
/// copies from every place are merged, so nothing added inside it is lost.
pub(crate) fn merge_arr<'a>(
    cx: &mut Ctx<'a>,
    sources: &[(usize, &'a Vec<Value>)],
    parent: Option<u64>,
) -> Vec<Value> {
    let mut order: Vec<u64> = vec![];
    let mut seen = std::collections::HashSet::new();
    for (_, arr) in sources {
        for v in arr.iter() {
            let Some(id) = id_of(v) else { continue };
            if seen.insert(id) {
                order.push(id);
            }
        }
    }
    let mut out = vec![];
    for id in order {
        if !cx.alive(id) {
            continue;
        }
        if parent.is_some() && cx.home.get(&id).is_some_and(|h| *h != parent) {
            continue;
        }
        if cx.untouched(id) {
            #[cfg(test)]
            QUICK.with(|q| q.set(q.get() + 1));
            let x = cx.cands[&id][0].1;
            cx.keep_untouched(x);
            let at = match (&cx.top, parent) {
                (Some((path, places)), None) => places.get(&id).map(|i| (*path, *i)),
                _ => None,
            };
            match at {
                Some(slot) => {
                    // a stand-in, sorted like the item: it has its time
                    let mut o = Map::new();
                    o.insert(KEEP.into(), Value::from(cx.slots.len()));
                    if let Some(ts) = x.get("ts") {
                        o.insert("ts".into(), ts.clone());
                    }
                    cx.slots.push(slot);
                    out.push(Value::Object(o));
                }
                None => out.push(x.clone()),
            }
            continue;
        }
        let Some(list) = cx.cands.get(&id).cloned() else {
            continue;
        };
        let list = &list;
        // newest own fields win; on a tie the same copy's on every device
        // (see `tie_item_wins`)
        let mut best = list[0];
        let mut best_stamp = cx.stamps[best.0].get(&id).copied().unwrap_or(0);
        for c in &list[1..] {
            let s = cx.stamps[c.0].get(&id).copied().unwrap_or(0);
            let omits = |src: usize| cx.omits_defaults.get(src).copied().unwrap_or(false);
            if s > best_stamp
                || (s == best_stamp && tie_item_wins(c.1, omits(c.0), best.1, omits(best.0)))
            {
                best = *c;
                best_stamp = s;
            }
        }
        cx.out.insert(id, best_stamp);
        if let Some(m) = cx.home_moved.get(&id).filter(|m| **m > 0) {
            cx.out_moved.insert(id, *m);
        }
        let Some(wobj) = best.1.as_object() else {
            continue;
        };
        let local = list.iter().find(|c| c.0 == 0).and_then(|c| c.1.as_object());
        let mut keys: Vec<String> = wobj.keys().cloned().collect();
        for c in list {
            if let Some(o) = c.1.as_object() {
                for k in o.keys() {
                    if !keys.contains(k) {
                        keys.push(k.clone());
                    }
                }
            }
        }
        // own fields first, field by field (see `merge_fields`)
        let (mut obj, decided, loose) = merge_fields(cx, id, list, best_stamp, wobj);
        for k in keys {
            if k == KEEP || decided.contains(k.as_str()) || obj.contains_key(&k) {
                continue;
            }
            let vals: Vec<(usize, &'a Value)> = list
                .iter()
                .filter_map(|c| c.1.get(&k).map(|v| (c.0, v)))
                .collect();
            let value = if vals.iter().any(|(_, v)| is_id_array(v)) {
                let subs: Vec<(usize, &'a Vec<Value>)> = vals
                    .iter()
                    .filter_map(|(s, v)| v.as_array().map(|a| (*s, a)))
                    .collect();
                let mut items = merge_arr(cx, &subs, Some(id));
                // entries without an id stay as they are, after the items
                if let Some(Value::Array(rest)) = loose.get(&k) {
                    items.extend(rest.iter().cloned());
                }
                Value::Array(items)
            } else if APPEND_KEYS.contains(&k.as_str()) {
                let mut all: Vec<&Value> = vec![];
                // entries by fingerprint, to find ones already there
                // without comparing each with every other
                let mut by_hash: HashMap<u64, Vec<usize>> = HashMap::new();
                for (_, v) in &vals {
                    for x in v.as_array().into_iter().flatten() {
                        let at = by_hash.entry(fnv_json(x)).or_default();
                        if !at.iter().any(|i| all[*i] == x) {
                            at.push(all.len());
                            all.push(x);
                        }
                    }
                }
                all.sort_by_key(|x| x.get("ts").and_then(|t| t.as_i64()).unwrap_or(0));
                Value::Array(all.into_iter().cloned().collect())
            } else if LOCAL_KEYS.contains(&k.as_str())
                && local.map_or(false, |o| o.contains_key(&k))
            {
                local.unwrap()[&k].clone()
            } else if let Some(v) = wobj.get(&k) {
                v.clone()
            } else if DEFAULT_WHEN_MISSING.contains(&k.as_str())
                && cx.omits_defaults.get(best.0).copied().unwrap_or(false)
            {
                // the newest copy has it at its default (see `omits_defaults`)
                continue;
            } else {
                vals[0].1.clone()
            };
            obj.insert(k, value);
        }
        out.push(Value::Object(obj));
    }
    // messages and replies read in time order
    if !out.is_empty()
        && (parent.is_some() || cx.sort_top)
        && out
            .iter()
            .all(|x| x.get("ts").map_or(false, |t| t.is_i64()))
    {
        out.sort_by_key(|x| x["ts"].as_i64().unwrap_or(0));
    }
    out
}

/// Merge other people's copies into this one. Returns true when anything changed.
pub fn merge(local: &mut Value, others: &[Value]) -> bool {
    let mut meta = stamps_of(local);
    let changed = merge_with(local, &mut meta, others, false, true).0;
    set_path(
        local,
        "extra.sync",
        serde_json::to_value(&meta).unwrap_or_default(),
    );
    changed
}

/// `merge` for a copy whose bookkeeping is kept apart from it: `meta` is
/// this copy's (any in `local` is not read or written) and becomes the
/// merged one. With `current`, `meta`'s fingerprints (`hashes`,
/// `field_hashes`, `parents`) are exactly what `local` gives, as `stamp`
/// leaves them: the items that come out of the merge as they went in keep
/// theirs instead of being fingerprinted again. Returns true when
/// anything changed.
pub fn merge_apart(
    local: &mut Value,
    meta: &mut SyncMeta,
    others: &[Value],
    current: bool,
) -> bool {
    merge_with(local, meta, others, current, true).0
}

/// `merge_apart`, and what it changed (`Touched`) when it can tell: when it
/// merged only part of the copy (see `merge_scoped`) and gave no ids to
/// lines of this copy that had none (which changes the items they are in,
/// merged or not). None otherwise.
pub fn merge_apart_noting(
    local: &mut Value,
    meta: &mut SyncMeta,
    others: &[Value],
    current: bool,
) -> (bool, Option<Touched>) {
    let filled = fill_activity_ids(local) | fill_board_ids(local) | fill_goal_ids(local);
    let (changed, touched) = merge_with(local, meta, others, current && !filled, true);
    (changed, touched.filter(|_| !filled))
}

/// `merge` for a copy whose fingerprints are thrown away right after (the
/// server's, which `make_shareable` empties): the same copy and stamps as
/// `merge` and then `make_shareable`, without fingerprinting the whole
/// copy for nothing. Its fingerprints are left empty.
pub fn merge_unhashed(local: &mut Value, others: &[Value]) -> bool {
    merge_unhashed_noting(local, others).0
}

/// `merge_unhashed`, and what it changed (`Touched`), when it can tell:
/// when it merged only part of the copy and the copy's bookkeeping was
/// exactly as writing it gives (then only the entries that changed are
/// written back, not all of it).
pub fn merge_unhashed_noting(local: &mut Value, others: &[Value]) -> (bool, Option<Touched>) {
    let (mut meta, exact) = match stamps_exact(local) {
        Some(m) => (m, true),
        None => (stamps_of(local), false),
    };
    let (changed, touched) = merge_with(local, &mut meta, others, false, false);
    match touched {
        Some(t) if exact && write_touched(local, &meta, &t) => (changed, Some(t)),
        _ => {
            set_path(
                local,
                "extra.sync",
                serde_json::to_value(&meta).unwrap_or_default(),
            );
            (changed, None)
        }
    }
}

/// Write the bookkeeping `meta` into `local`'s, which was exactly as
/// writing it gives before a merge that changed only what `t` says: the
/// same as writing all of it (with no fingerprints, `merge_unhashed`).
/// False, with nothing written, when `local` has no bookkeeping to write
/// into.
fn write_touched(local: &mut Value, meta: &SyncMeta, t: &Touched) -> bool {
    let Some(s) = local
        .pointer_mut("/extra/sync")
        .and_then(|s| s.as_object_mut())
    else {
        return false;
    };
    fn map_at<'a>(s: &'a mut Map<String, Value>, k: &str) -> &'a mut Map<String, Value> {
        if !s.get(k).is_some_and(|m| m.is_object()) {
            s.insert(k.into(), Value::Object(Map::new()));
        }
        s.get_mut(k).and_then(|m| m.as_object_mut()).unwrap()
    }
    fn put<T: Serialize>(m: &mut Map<String, Value>, id: u64, v: Option<&T>) {
        match v {
            Some(v) => {
                m.insert(id.to_string(), serde_json::to_value(v).unwrap_or_default());
            }
            None => {
                m.remove(&id.to_string());
            }
        }
    }
    for (k, map) in [("stamps", &meta.stamps), ("moved", &meta.moved)] {
        let m = map_at(s, k);
        for id in &t.ids {
            put(m, *id, map.get(id));
        }
    }
    let m = map_at(s, "fields");
    for id in &t.ids {
        put(m, *id, meta.fields.get(id));
    }
    let m = map_at(s, "tombs");
    for id in &t.tombs {
        put(m, *id, meta.tombs.get(id));
    }
    let m = map_at(s, "revived");
    for id in &t.revived {
        put(m, *id, meta.revived.get(id));
    }
    s.insert(
        "values".into(),
        serde_json::to_value(&meta.values).unwrap_or_default(),
    );
    s.insert("v".into(), Value::from(meta.v));
    s.insert("hashes".into(), Value::Object(Map::new()));
    s.insert("value_hashes".into(), Value::Object(Map::new()));
    s.remove("parents");
    s.remove("field_hashes");
    for (k, empty) in [
        ("moved", meta.moved.is_empty()),
        ("fields", meta.fields.is_empty()),
    ] {
        if empty {
            s.remove(k);
        }
    }
    if meta.rehash {
        s.insert("rehash".into(), Value::Bool(true));
    } else {
        s.remove("rehash");
    }
    true
}

/// `merge_apart`; without `hashes`, the merged copy isn't fingerprinted
/// (`merge_unhashed`). With what it changed when it merged only part of
/// the copy (`merge_scoped`).
fn merge_with(
    local: &mut Value,
    meta: &mut SyncMeta,
    others: &[Value],
    current: bool,
    hashes: bool,
) -> (bool, Option<Touched>) {
    // copies from before activity had ids: give their entries the same ids
    // here as everywhere else, or their comments would not be matched up
    let filled_here = fill_activity_ids(local) | fill_board_ids(local) | fill_goal_ids(local);
    // ids given here change the items they're in: fingerprinted again
    let current = current && !filled_here;
    // (copied only when ids are given, which is rare: a copy can be the
    // whole workspace)
    let filled: Vec<Option<Value>> = others
        .iter()
        .map(|o| {
            if !needs_ids(o) {
                return None;
            }
            let mut o = o.clone();
            fill_activity_ids(&mut o);
            fill_board_ids(&mut o);
            fill_goal_ids(&mut o);
            Some(o)
        })
        .collect();
    let others: Vec<&Value> = others
        .iter()
        .zip(&filled)
        .map(|(o, f)| f.as_ref().unwrap_or(o))
        .collect();
    let others = &others[..];
    let metas: Vec<SyncMeta> = others.iter().map(|o| stamps_of(o)).collect();
    // every copy's deletes and restores, the newest of each
    let mut touched = Touched::default();
    let newest =
        |into: &mut BTreeMap<u64, i64>, from: &BTreeMap<u64, i64>, noted: &mut BTreeSet<u64>| {
            use std::collections::btree_map::Entry;
            for (k, v) in from {
                match into.entry(*k) {
                    Entry::Vacant(e) => {
                        e.insert(*v);
                    }
                    Entry::Occupied(mut e) if *v > *e.get() => {
                        e.insert(*v);
                    }
                    Entry::Occupied(_) => continue,
                }
                noted.insert(*k);
            }
        };
    for m in &metas {
        newest(&mut meta.tombs, &m.tombs, &mut touched.tombs);
        newest(&mut meta.revived, &m.revived, &mut touched.revived);
    }
    let cx = Prepared {
        others,
        metas: &metas,
        current,
        hashes,
    };
    if let Some(changed) = merge_scoped(local, meta, &cx, &mut touched) {
        return (changed, Some(touched));
    }
    (merge_whole(local, meta, &cx), None)
}

/// The other copies of a merge, ready (ids filled in, bookkeeping read),
/// and how this copy's fingerprints are kept (see `merge_with`).
struct Prepared<'a> {
    others: &'a [&'a Value],
    metas: &'a [SyncMeta],
    current: bool,
    hashes: bool,
}

/// This copy's and the others' (`metas`) bookkeeping, one per source as
/// `Ctx::new` takes it, this copy's first.
fn sources_meta<'a>(
    lmeta: &'a SyncMeta,
    metas: &'a [SyncMeta],
) -> (
    Vec<&'a BTreeMap<u64, i64>>,
    Vec<&'a BTreeMap<u64, BTreeMap<String, i64>>>,
    Vec<Option<&'a BTreeMap<u64, i64>>>,
) {
    let mut stamps: Vec<&BTreeMap<u64, i64>> = vec![&lmeta.stamps];
    stamps.extend(metas.iter().map(|m| &m.stamps));
    let mut fields: Vec<&BTreeMap<u64, BTreeMap<String, i64>>> = vec![&lmeta.fields];
    fields.extend(metas.iter().map(|m| &m.fields));
    let keeps = |m: &SyncMeta| m.v >= 2;
    let mut moved: Vec<Option<&BTreeMap<u64, i64>>> = vec![keeps(lmeta).then_some(&lmeta.moved)];
    moved.extend(metas.iter().map(|m| keeps(m).then_some(&m.moved)));
    (stamps, fields, moved)
}

/// The merge of every item of this copy with the others (`merge_with`,
/// its deletes and restores already taken in): the reference way, which
/// `merge_scoped` gives the same result as.
fn merge_whole(local: &mut Value, lmeta: &mut SyncMeta, p: &Prepared) -> bool {
    let others = p.others;
    // this computer's items, taken out while the merged ones are made (and
    // compared with them after)
    let mut before: Vec<Option<Value>> = SHARED
        .iter()
        .map(|p| get_path_mut(local, p).map(std::mem::take))
        .collect();
    let empty = vec![];
    let mut merged: Vec<(String, Value)>;
    let out_stamps;
    let out_moved;
    let out_fields;
    let kept;
    let slots;
    {
        let (stamps, fields, moved) = sources_meta(lmeta, p.metas);
        let mut all: Vec<Vec<(usize, &Vec<Value>)>> = vec![];
        let mut cands = HashMap::new();
        for (path, mine) in SHARED.iter().zip(&before) {
            let mut sources: Vec<(usize, &Vec<Value>)> = vec![(
                0,
                mine.as_ref().and_then(|v| v.as_array()).unwrap_or(&empty),
            )];
            for (i, o) in others.iter().enumerate() {
                if let Some(a) = get_path(o, path).and_then(|v| v.as_array()) {
                    sources.push((i + 1, a));
                }
            }
            for (src, arr) in &sources {
                collect(*src, arr, None, &mut cands);
            }
            all.push(sources);
        }
        let mut cx = Ctx::new(stamps, fields, moved, &lmeta.tombs, &lmeta.revived, cands);
        let mut res = vec![];
        for (n, (path, sources)) in SHARED.iter().zip(&all).enumerate() {
            let places: HashMap<u64, usize> = sources[0]
                .1
                .iter()
                .enumerate()
                .filter_map(|(i, x)| Some((id_of(x)?, i)))
                .collect();
            cx.top = Some((n, places));
            let mut items = merge_arr(&mut cx, sources, None);
            // this computer's entries without an id stay as they are
            items.extend(sources[0].1.iter().filter(|x| id_of(x).is_none()).cloned());
            res.push((path.to_string(), Value::Array(items)));
        }
        merged = res;
        out_stamps = cx.out;
        out_moved = cx.out_moved;
        out_fields = cx.out_fields;
        kept = cx.kept;
        slots = cx.slots;
    }
    // changed: compared without the bookkeeping, which always moves a little
    let mut changed = false;
    for (n, ((path, v), mine)) in merged.iter_mut().zip(&mut before).enumerate() {
        changed |= put_back(v, mine, n, &slots);
        set_path(local, path, std::mem::take(v));
    }
    changed |= merge_settings(local, lmeta, others, p.metas);
    lmeta.stamps = out_stamps;
    lmeta.moved = out_moved;
    shrink_moved(&mut lmeta.moved, local);
    lmeta.fields = out_fields;
    if !p.hashes {
        clear_hashes(lmeta);
    } else {
        if p.current {
            rehash_changed(local, lmeta, &kept);
        } else {
            let all = hash_all(local);
            lmeta.hashes = all.hashes;
            lmeta.field_hashes = all.parts;
            lmeta.parents = all.parents;
        }
        lmeta.value_hashes = value_hashes(local);
    }
    lmeta.v = META_V;
    changed
}

/// The server's way: no fingerprints kept (`merge_unhashed`).
fn clear_hashes(lmeta: &mut SyncMeta) {
    lmeta.hashes = BTreeMap::new();
    lmeta.field_hashes = BTreeMap::new();
    lmeta.parents = BTreeMap::new();
    lmeta.value_hashes = BTreeMap::new();
}

/// Shared settings and maps merged into `local` (`SHARED_VALUES`,
/// `SHARED_MAPS`). True when any of them changed.
fn merge_settings(
    local: &mut Value,
    lmeta: &mut SyncMeta,
    others: &[&Value],
    metas: &[SyncMeta],
) -> bool {
    let mut changed = false;
    // shared settings: the newest change wins; on a tie (of changes, not
    // of settings nobody changed) the same value on every device, as
    // `tie_wins` picks it
    for path in SHARED_VALUES {
        let mine = get_path(local, path);
        let mut best: Option<&Value> = None;
        let mut best_stamp = lmeta.values.get(*path).copied().unwrap_or(0);
        for (o, m) in others.iter().zip(metas) {
            let s = m.values.get(*path).copied().unwrap_or(0);
            let Some(v) = get_path(o, path) else {
                continue;
            };
            if s > best_stamp || (s == best_stamp && s > 0 && tie_wins(Some(v), best.or(mine))) {
                best = Some(v);
                best_stamp = s;
            }
        }
        if let Some(v) = best {
            let was = get_path(local, path).cloned();
            set_path(local, path, v.clone());
            changed |= get_path(local, path) != was.as_ref();
        }
        if best_stamp > 0 {
            lmeta.values.insert(path.to_string(), best_stamp);
        }
    }
    let maps_before: Vec<Option<Value>> = SHARED_MAPS
        .iter()
        .map(|p| get_path(local, p).cloned())
        .collect();
    merge_maps(local, lmeta, others, metas);
    for (p, was) in SHARED_MAPS.iter().zip(&maps_before) {
        changed |= get_path(local, p) != was.as_ref();
    }
    changed
}

#[cfg(test)]
thread_local! {
    /// Tests: merge every item of this copy (no `merge_scoped`).
    pub(crate) static WHOLE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Tests: how many merges `merge_scoped` made.
    pub(crate) static SCOPED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// A set of ids, hashed quickly (ids are spread out already).
pub(crate) type IdSet = std::collections::HashSet<u64, std::hash::BuildHasherDefault<IdHasher>>;
/// A map by id, hashed like `IdSet`.
pub(crate) type IdMap<V> = HashMap<u64, V, std::hash::BuildHasherDefault<IdHasher>>;

/// The hasher of `IdSet`: an id mixed (splitmix64's last step), which is
/// all a set of numbers needs and much quicker than the default.
#[derive(Default)]
pub(crate) struct IdHasher(u64);

impl std::hash::Hasher for IdHasher {
    fn finish(&self) -> u64 {
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }
    fn write(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.0 = (self.0 ^ *b as u64).wrapping_mul(0x100000001b3);
        }
    }
    fn write_u64(&mut self, i: u64) {
        self.0 = i;
    }
}

/// Every id in `arr` (a list of items) and inside its items, into `out`.
fn ids_into(arr: &[Value], out: &mut IdSet) {
    for item in arr {
        if let (Some(id), Some(obj)) = (id_of(item), item.as_object()) {
            out.insert(id);
            for (_, child) in obj {
                if is_id_array(child) {
                    ids_into(child.as_array().unwrap(), out);
                }
            }
        }
    }
}

/// The ids of `item` (the top-level item number `root`) and of everything
/// inside it into `seen`, with `root`; whether any is in `want` into
/// `hit`. An id in `seen` already (there twice) adds the item it was in
/// first to `twice`, and this one too.
fn note_ids(
    item: &Value,
    root: u32,
    seen: &mut IdMap<u32>,
    want: &IdSet,
    hit: &mut bool,
    twice: &mut Vec<u32>,
) {
    let (Some(id), Some(obj)) = (id_of(item), item.as_object()) else {
        return;
    };
    if let Some(first) = seen.insert(id, root) {
        twice.push(first);
        twice.push(root);
    }
    *hit |= want.contains(&id);
    for (_, child) in obj {
        if is_id_array(child) {
            for c in child.as_array().unwrap() {
                note_ids(c, root, seen, want, hit, twice);
            }
        }
    }
}

/// The ids inside the items of `arr` (not theirs): what `shrink_moved`
/// keeps move times of when `arr` is the spaces.
fn inner_ids(arr: &[Value], out: &mut IdSet) {
    for item in arr {
        if let Some(obj) = item.as_object().filter(|_| id_of(item).is_some()) {
            for (_, child) in obj {
                if is_id_array(child) {
                    ids_into(child.as_array().unwrap(), out);
                }
            }
        }
    }
}

/// An item's fingerprint and part fingerprints (see `hash_all`), in the
/// place `parent`.
fn item_hashes(obj: &Map<String, Value>, parent: Option<u64>) -> (u64, BTreeMap<String, u32>) {
    let h = own_hash(obj);
    let h = match parent {
        Some(p) => fnv(format!("{}/{}", h, p).as_bytes()),
        None => h,
    };
    (
        h,
        parts_of(obj)
            .into_iter()
            .map(|(p, v)| (p, part_hash(&v)))
            .collect(),
    )
}

/// The fingerprints `rehash_changed` gives the items of `item` (in the
/// place `parent`, kept as merged when `kept` says so, see there), from
/// this copy's fingerprints as they were before the merge (`meta`): each
/// item's new place, and its new fingerprints unless it keeps its own.
fn rehash_into(
    item: &Value,
    parent: Option<u64>,
    inside_kept: bool,
    kept: &dyn Fn(u64) -> bool,
    meta: &SyncMeta,
    out: &mut Vec<(u64, Option<u64>, Option<(u64, BTreeMap<String, u32>)>)>,
) {
    let (Some(id), Some(obj)) = (id_of(item), item.as_object()) else {
        return;
    };
    let keep = (inside_kept || kept(id))
        && meta.hashes.contains_key(&id)
        && meta.field_hashes.contains_key(&id)
        && meta.parents.get(&id) == parent.as_ref();
    out.push((id, parent, (!keep).then(|| item_hashes(obj, parent))));
    for (_, child) in obj {
        if is_id_array(child) {
            for c in child.as_array().unwrap() {
                rehash_into(c, Some(id), keep, kept, meta, out);
            }
        }
    }
}

/// Where an item of a merged top-level collection comes from
/// (`merge_scoped`).
#[derive(Clone, Copy)]
enum Slot {
    /// this copy's item at that place, untouched
    Kept(usize),
    /// this copy's entry without an id at that place
    Loose(usize),
    /// that item of the part that was merged
    Merged(usize),
}

/// `merge_whole` for only the items the merge can change: this copy's
/// top-level items that hold an item another copy has, or that a merge
/// would not give back exactly as they are (deleted, or not yet in the
/// shape a merge leaves them in, `Look::untouched`). The rest stay where
/// they are with their bookkeeping, as `merge_whole` leaves them, without
/// being copied or looked at again. The result is the same as
/// `merge_whole`'s, bookkeeping included. None, with nothing changed, when
/// the merge touches much of the copy anyway.
fn merge_scoped(
    local: &mut Value,
    lmeta: &mut SyncMeta,
    p: &Prepared,
    t: &mut Touched,
) -> Option<bool> {
    #[cfg(test)]
    if WHOLE.with(|w| w.get()) {
        return None;
    }
    let others = p.others;
    let spaces_at = SHARED.iter().position(|x| *x == "spaces");
    // the ids the other copies have
    let mut want = IdSet::default();
    for o in others {
        for path in SHARED {
            if let Some(a) = get_path(o, path).and_then(|v| v.as_array()) {
                ids_into(a, &mut want);
            }
        }
    }
    // this copy's top-level items: the ones to merge (by place, for each
    // collection): those with an item another copy has, or with an id that
    // is there twice (its copies are merged with each other), or that a
    // merge would not give back as they are; and the bookkeeping the
    // others keep as merging notes it
    let mut seen: IdMap<u32> = IdMap::default();
    let mut tops: Vec<(usize, usize, u64, bool)> = vec![];
    let mut twice = vec![];
    for (n, path) in SHARED.iter().enumerate() {
        let Some(arr) = get_path(local, path).and_then(|v| v.as_array()) else {
            continue;
        };
        for (at, item) in arr.iter().enumerate() {
            let Some(id) = id_of(item) else { continue };
            let mut hit = false;
            note_ids(
                item,
                tops.len() as u32,
                &mut seen,
                &want,
                &mut hit,
                &mut twice,
            );
            tops.push((n, at, id, hit));
        }
    }
    for t in twice {
        tops[t as usize].3 = true;
    }
    let rehash = p.hashes && p.current;
    let mut scope: Vec<Vec<usize>> = vec![vec![]; SHARED.len()];
    let mut kept_ids = 0usize;
    let mut inner_kept = IdSet::default();
    let mut fixes: Vec<(u64, Option<u64>, Option<(u64, BTreeMap<String, u32>)>)> = vec![];
    {
        let look = Look {
            stamps: &lmeta.stamps,
            fields: &lmeta.fields,
            tombs: &lmeta.tombs,
            revived: &lmeta.revived,
        };
        let mut walked = vec![];
        let mut ids = IdSet::default();
        for (n, at, id, merge) in &tops {
            let item = &array_at(local, SHARED[*n])[*at];
            // (otherwise nothing in it is in another copy or twice here)
            if *merge || !look.untouched(*id, item, &|_| true) {
                scope[*n].push(*at);
                continue;
            }
            ids.clear();
            ids_into(std::slice::from_ref(item), &mut ids);
            kept_ids += ids.len();
            if Some(*n) == spaces_at {
                inner_ids(std::slice::from_ref(item), &mut inner_kept);
            }
            if rehash {
                // as `rehash_changed` takes it: an untouched item, with
                // what is inside it, keeps its fingerprints
                walked.clear();
                rehash_into(item, None, false, &|i| i == *id, lmeta, &mut walked);
                fixes.extend(walked.iter().filter(|w| w.2.is_some()).cloned());
            }
        }
    }
    let roots = tops.len();
    // most of it merged anyway: the whole way (tests take this way always,
    // to compare it with the whole one)
    let merging: usize = scope.iter().map(|s| s.len()).sum();
    if !cfg!(test) && merging * 2 > roots.max(16) {
        return None;
    }
    #[cfg(test)]
    SCOPED.with(|c| c.set(c.get() + 1));
    // the items to merge, taken out of this copy (their places hold null)
    let mut part: Vec<Vec<Value>> = vec![];
    let mut taken = IdSet::default();
    for (n, path) in SHARED.iter().enumerate() {
        let mut items = vec![];
        if let Some(arr) = get_path_mut(local, path).and_then(|v| v.as_array_mut()) {
            for at in &scope[n] {
                items.push(std::mem::take(&mut arr[*at]));
            }
        }
        ids_into(&items, &mut taken);
        part.push(items);
    }
    // merged as `merge_whole` merges everything
    let mut merged: Vec<Vec<Value>>;
    let out_stamps;
    let out_moved;
    let out_fields;
    let kept;
    {
        let (stamps, fields, moved) = sources_meta(lmeta, p.metas);
        let mut all: Vec<Vec<(usize, &Vec<Value>)>> = vec![];
        let mut cands = HashMap::new();
        for (path, mine) in SHARED.iter().zip(&part) {
            let mut sources: Vec<(usize, &Vec<Value>)> = vec![(0, mine)];
            for (i, o) in others.iter().enumerate() {
                if let Some(a) = get_path(o, path).and_then(|v| v.as_array()) {
                    sources.push((i + 1, a));
                }
            }
            for (src, arr) in &sources {
                collect(*src, arr, None, &mut cands);
            }
            all.push(sources);
        }
        let mut cx = Ctx::new(stamps, fields, moved, &lmeta.tombs, &lmeta.revived, cands);
        // (the whole collection is put in time order below)
        cx.sort_top = false;
        merged = all
            .iter()
            .map(|sources| merge_arr(&mut cx, sources, None))
            .collect();
        out_stamps = cx.out;
        out_moved = cx.out_moved;
        out_fields = cx.out_fields;
        kept = cx.kept;
    }
    // the bookkeeping of the items that stay as they are: as it was (an
    // item without a stamp gets 0, a move time only from a copy that keeps
    // them and only inside a space); that of everything else is the merge's
    let stays = |id: &u64| seen.contains_key(id) && !taken.contains(id);
    // (what changes is noted in `t`: the entries of the items that don't
    // stay, and of those that come out of the merge)
    let gone = |id: &u64, t: &mut Touched| {
        let keep = stays(id);
        if !keep {
            t.ids.insert(*id);
        }
        keep
    };
    lmeta.stamps.retain(|id, _| gone(id, t));
    if lmeta.stamps.len() < kept_ids {
        for (n, path) in SHARED.iter().enumerate() {
            let Some(arr) = get_path(local, path).and_then(|v| v.as_array()) else {
                continue;
            };
            let mut ids = IdSet::default();
            for (at, item) in arr.iter().enumerate() {
                if scope[n].binary_search(&at).is_err() {
                    ids_into(std::slice::from_ref(item), &mut ids);
                }
            }
            for id in ids {
                if let std::collections::btree_map::Entry::Vacant(e) = lmeta.stamps.entry(id) {
                    e.insert(0);
                    t.ids.insert(id);
                    t.outside = true;
                }
            }
        }
    }
    t.ids.extend(out_stamps.keys().copied());
    lmeta.stamps.extend(out_stamps);
    lmeta.fields.retain(|id, _| gone(id, t));
    t.ids.extend(out_fields.keys().copied());
    lmeta.fields.extend(out_fields);
    let keeps_moves = lmeta.v >= 2;
    lmeta.moved.retain(|id, m| {
        let keep = keeps_moves && *m > 0 && inner_kept.contains(id);
        if !keep {
            t.ids.insert(*id);
            t.outside |= stays(id);
        }
        keep
    });
    if !out_moved.is_empty() {
        let mut inner = IdSet::default();
        if let Some(n) = spaces_at {
            inner_ids(&merged[n], &mut inner);
            for top in merged[n].iter().filter_map(id_of) {
                inner.remove(&top);
            }
        }
        t.ids.extend(out_moved.keys().copied());
        lmeta
            .moved
            .extend(out_moved.into_iter().filter(|(id, _)| inner.contains(id)));
    }
    // (every item taken out, even one without a stamp: it may be gone)
    t.ids.extend(taken.iter().copied());
    t.roots = merged
        .iter()
        .map(|items| items.iter().filter_map(id_of).collect())
        .collect();
    // fingerprints: of the merged items, as `rehash_changed` gives them
    // (from the fingerprints as they were), the others' as they are
    let mut out_ids = IdSet::default();
    if rehash {
        let mut walked = vec![];
        for items in &merged {
            for x in items {
                rehash_into(x, None, false, &|i| kept.contains(&i), lmeta, &mut walked);
            }
        }
        let gone = |id: &u64| !stays(id);
        for w in &walked {
            out_ids.insert(w.0);
        }
        lmeta
            .hashes
            .retain(|id, _| !gone(id) || out_ids.contains(id));
        lmeta
            .field_hashes
            .retain(|id, _| !gone(id) || out_ids.contains(id));
        lmeta.parents.retain(|id, _| !gone(id));
        for (id, parent, h) in fixes.into_iter().chain(walked) {
            match parent {
                Some(p) => {
                    lmeta.parents.insert(id, p);
                }
                None => {
                    lmeta.parents.remove(&id);
                }
            }
            if let Some((h, parts)) = h {
                lmeta.hashes.insert(id, h);
                lmeta.field_hashes.insert(id, parts);
            }
        }
    }
    // each collection put together: the items that stay, in their places,
    // the merged ones in theirs and the new ones after them, in time order
    // when all have a time, then the entries without an id
    let mut changed = false;
    for (n, path) in SHARED.iter().enumerate() {
        let out = std::mem::take(&mut merged[n]);
        let mine = &part[n];
        let local_arr = get_path_mut(local, path).filter(|v| v.is_array());
        let had = local_arr.is_some();
        let mut empty = vec![];
        let arr: &mut Vec<Value> = match local_arr {
            Some(v) => v.as_array_mut().unwrap(),
            None => &mut empty,
        };
        if !had || !scope[n].is_empty() || !out.is_empty() || untidy(arr) {
            let place: HashMap<u64, usize> = out
                .iter()
                .enumerate()
                .filter_map(|(k, x)| Some((id_of(x)?, k)))
                .collect();
            let mut used = vec![false; out.len()];
            let mut slots: Vec<Slot> = Vec::with_capacity(arr.len() + out.len());
            let mut loose = vec![];
            let mut s = 0;
            for (at, x) in arr.iter().enumerate() {
                if scope[n].get(s) == Some(&at) {
                    let id = id_of(&mine[s]);
                    s += 1;
                    // (an id twice comes out once, where it was first)
                    if let Some(k) = id.and_then(|i| place.get(&i)).filter(|k| !used[**k]) {
                        used[*k] = true;
                        slots.push(Slot::Merged(*k));
                    }
                    continue;
                }
                match id_of(x) {
                    Some(_) => slots.push(Slot::Kept(at)),
                    None => loose.push(Slot::Loose(at)),
                }
            }
            slots.extend((0..out.len()).filter(|k| !used[*k]).map(Slot::Merged));
            let value = |sl: Slot| -> &Value {
                match sl {
                    Slot::Kept(at) | Slot::Loose(at) => &arr[at],
                    Slot::Merged(k) => &out[k],
                }
            };
            // messages and replies read in time order
            let timed = |sl: Slot| value(sl).get("ts").is_some_and(|t| t.is_i64());
            if !slots.is_empty() && slots.iter().all(|sl| timed(*sl)) {
                slots.sort_by_key(|sl| value(*sl)["ts"].as_i64().unwrap_or(0));
            }
            slots.extend(loose);
            // changed: as `put_back` compares it with what this copy had
            let was = |at: usize| -> Option<&Value> {
                match scope[n].binary_search(&at) {
                    Ok(s) => Some(&mine[s]),
                    Err(_) => arr.get(at).filter(|x| id_of(x).is_none()),
                }
            };
            changed |= !had
                || slots.len() != arr.len()
                || slots.iter().enumerate().any(|(i, sl)| match sl {
                    Slot::Kept(at) => *at != i,
                    _ => was(i).is_none_or(|w| w != value(*sl)),
                });
            let mut out = out;
            let items: Vec<Value> = slots
                .iter()
                .map(|sl| match *sl {
                    Slot::Kept(at) | Slot::Loose(at) => std::mem::take(&mut arr[at]),
                    Slot::Merged(k) => std::mem::take(&mut out[k]),
                })
                .collect();
            if had {
                *arr = items;
            } else {
                set_path(local, path, Value::Array(items));
            }
        }
    }
    changed |= merge_settings(local, lmeta, others, p.metas);
    if !p.hashes {
        clear_hashes(lmeta);
    } else {
        if !p.current {
            let all = hash_all(local);
            lmeta.hashes = all.hashes;
            lmeta.field_hashes = all.parts;
            lmeta.parents = all.parents;
        }
        lmeta.value_hashes = value_hashes(local);
    }
    lmeta.v = META_V;
    Some(changed)
}

/// Whether a merge would put a top-level collection's items in another
/// order: entries without an id before items, or items that all have a
/// time out of time order.
fn untidy(arr: &[Value]) -> bool {
    if let Some(first_loose) = arr.iter().position(|x| id_of(x).is_none()) {
        if arr[first_loose..].iter().any(|x| id_of(x).is_some()) {
            return true;
        }
    }
    let ids: Vec<&Value> = arr.iter().filter(|x| id_of(x).is_some()).collect();
    let times: Option<Vec<i64>> = ids
        .iter()
        .map(|x| x.get("ts").filter(|t| t.is_i64()).and_then(|t| t.as_i64()))
        .collect();
    times.is_some_and(|t| t.windows(2).any(|w| w[0] > w[1]))
}

/// A top-level collection as merged (`out`): the untouched items of this
/// copy's list (`mine`, collection `n`) moved into their stand-ins
/// (`Ctx::top`). True when it isn't what this copy had: as comparing it
/// with `mine` before anything was moved would say.
fn put_back(out: &mut Value, mine: &mut Option<Value>, n: usize, slots: &[(usize, usize)]) -> bool {
    let Some(items) = out.as_array_mut() else {
        return true;
    };
    // where each item came from in `mine`, for the moved ones
    let mut from: Vec<Option<usize>> = vec![None; items.len()];
    let mut taken = vec![];
    for (i, x) in items.iter_mut().enumerate() {
        // a stand-in: no id, and one of this merge's slots (`merge_arr`
        // never lets a copy's own `KEEP` field through, but a copy is not
        // trusted to be well formed)
        let Some((path, at)) = x
            .get(KEEP)
            .filter(|_| id_of(x).is_none())
            .and_then(|k| k.as_u64())
            .and_then(|k| slots.get(usize::try_from(k).ok()?))
            .copied()
        else {
            continue;
        };
        if path != n {
            continue;
        }
        let Some(slot) = mine
            .as_mut()
            .and_then(|m| m.as_array_mut())
            .and_then(|arr| arr.get_mut(at))
            // (null: already moved)
            .filter(|v| !v.is_null())
        else {
            continue;
        };
        *x = std::mem::take(slot);
        from[i] = Some(at);
        taken.push(at);
    }
    let Some(arr) = mine.as_ref().and_then(|m| m.as_array()) else {
        return true;
    };
    if arr.len() != items.len() {
        return true;
    }
    let mut gone = vec![false; arr.len()];
    for at in taken {
        gone[at] = true;
    }
    // an untouched item is only ever equal to itself (ids don't repeat)
    items.iter().enumerate().any(|(i, x)| match from[i] {
        Some(at) => at != i,
        None => gone[i] || *x != arr[i],
    })
}

/// The fingerprints of a merged copy (`local`) from those of the copy that
/// went in (`meta`, see `merge_apart`'s `current`): items in `kept` (and
/// everything inside them) keep theirs, the others are fingerprinted
/// again, and items no longer there are left out. The same as `hash_all`.
fn rehash_changed(local: &Value, meta: &mut SyncMeta, kept: &std::collections::HashSet<u64>) {
    use std::collections::HashSet;
    struct Walk<'k> {
        kept: &'k HashSet<u64>,
        seen: HashSet<u64>,
        parents: BTreeMap<u64, u64>,
    }
    fn go(v: &Value, parent: Option<u64>, inside_kept: bool, w: &mut Walk, meta: &mut SyncMeta) {
        for item in v.as_array().into_iter().flatten() {
            let (Some(id), Some(obj)) = (id_of(item), item.as_object()) else {
                continue;
            };
            w.seen.insert(id);
            if let Some(p) = parent {
                w.parents.insert(id, p);
            }
            // fingerprinted in the same place as now
            let keep = (inside_kept || w.kept.contains(&id))
                && meta.hashes.contains_key(&id)
                && meta.field_hashes.contains_key(&id)
                && meta.parents.get(&id) == parent.as_ref();
            if !keep {
                let h = own_hash(obj);
                let h = match parent {
                    Some(p) => fnv(format!("{}/{}", h, p).as_bytes()),
                    None => h,
                };
                meta.hashes.insert(id, h);
                meta.field_hashes.insert(
                    id,
                    parts_of(obj)
                        .into_iter()
                        .map(|(p, v)| (p, part_hash(&v)))
                        .collect(),
                );
            }
            for (_, child) in obj {
                if is_id_array(child) {
                    go(child, Some(id), keep, w, meta);
                }
            }
        }
    }
    let mut w = Walk {
        kept,
        seen: HashSet::new(),
        parents: BTreeMap::new(),
    };
    for path in SHARED {
        if let Some(v) = get_path(local, path) {
            go(v, None, false, &mut w, meta);
        }
    }
    meta.hashes.retain(|id, _| w.seen.contains(id));
    meta.field_hashes.retain(|id, _| w.seen.contains(id));
    meta.parents = w.parents;
}

/// Shared maps (`SHARED_MAPS`): for each key the newest change wins (a
/// stamp of 0 is a copy that never had it changed). On a tie an entry
/// beats none, then the larger value, so every copy ends up the same; an
/// entry left out with a newer stamp than any copy's value was taken away.
pub(crate) fn merge_maps(
    local: &mut Value,
    lmeta: &mut SyncMeta,
    others: &[&Value],
    metas: &[SyncMeta],
) {
    for path in SHARED_MAPS {
        let mine = get_path(local, path).and_then(|m| m.as_object()).cloned();
        let mut sides: Vec<(&BTreeMap<String, i64>, Option<&Map<String, Value>>)> =
            vec![(&lmeta.values, mine.as_ref())];
        for (o, m) in others.iter().zip(metas) {
            sides.push((&m.values, get_path(o, path).and_then(|x| x.as_object())));
        }
        let mut keys: std::collections::BTreeSet<String> = Default::default();
        for (values, obj) in &sides {
            keys.extend(obj.into_iter().flat_map(|o| o.keys().cloned()));
            keys.extend(values.keys().filter_map(|p| match map_entry(p) {
                Some((mp, k)) if mp == *path => Some(k.to_string()),
                _ => None,
            }));
        }
        let mut out = mine.clone().unwrap_or_default();
        let mut stamps = vec![];
        for key in keys {
            let part = map_part(path, &key);
            let mut best: Option<(i64, Option<&Value>)> = None;
            for (values, obj) in &sides {
                let s = values.get(&part).copied().unwrap_or(0);
                let v = obj.and_then(|o| o.get(&key));
                let better = match best {
                    None => true,
                    Some((bs, bv)) => match (s, v.is_some()).cmp(&(bs, bv.is_some())) {
                        std::cmp::Ordering::Greater => true,
                        std::cmp::Ordering::Less => false,
                        std::cmp::Ordering::Equal => tie_wins(v, bv),
                    },
                };
                if better {
                    best = Some((s, v));
                }
            }
            let Some((s, v)) = best else {
                continue;
            };
            match v {
                Some(v) => {
                    out.insert(key.clone(), v.clone());
                }
                None => {
                    out.remove(&key);
                }
            }
            if s > 0 {
                stamps.push((part, s));
            }
        }
        lmeta.values.extend(stamps);
        if mine.is_some() || !out.is_empty() {
            set_path(local, path, Value::Object(out));
        }
    }
}
