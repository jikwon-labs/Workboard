// Stamping again after a small change without fingerprinting the whole
// copy (`stamp_cached`): the top-level items whose JSON is just what it
// was at the last stamp keep their bookkeeping, and only the others are
// fingerprinted. The result is exactly `stamp`'s.

use super::*;
use std::collections::HashSet;

#[cfg(test)]
thread_local! {
    /// Tests: how many stamps were made part by part.
    pub(crate) static PARTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// What `stamp_cached` keeps of a copy between two stamps: for each shared
/// collection (`SHARED`), each top-level item's signature (a quick hash of
/// its JSON) and the ids in it, as of the last stamp; and a digest of the
/// fingerprints that stamp left (`meta_digest`), so bookkeeping changed by
/// anything else since is noticed and the whole copy is fingerprinted
/// again.
#[derive(Clone, Debug, Default)]
pub struct StampCache {
    roots: Vec<HashMap<u64, Root>>,
    digest: u64,
}

#[derive(Clone, Debug)]
struct Root {
    sig: u128,
    /// the ids of the item and of everything inside it
    ids: Vec<u64>,
}

impl StampCache {
    /// A merge changed the copy (`merge_apart_noting`) and its
    /// bookkeeping: the top-level items it merged (`Touched::roots`, one
    /// set for each of `SHARED`) are fingerprinted again at the next
    /// stamp; the others kept their content and their fingerprints. `meta`
    /// is the bookkeeping after the merge.
    pub fn merged(&mut self, roots: &[std::collections::BTreeSet<u64>], meta: &SyncMeta) {
        for (n, roots) in roots.iter().enumerate() {
            if let Some(cached) = self.roots.get_mut(n) {
                for id in roots {
                    cached.remove(id);
                }
            }
        }
        self.digest = meta_digest(meta);
    }
}

/// `stamp`, for a copy stamped with this `cache` before: only the
/// top-level items whose JSON changed since that stamp are fingerprinted;
/// the others, and their bookkeeping, stay as they are. The same result as
/// `stamp`. Without a cache that still fits the bookkeeping (anything but
/// stamping and `StampCache::merged` changed its fingerprints), the whole
/// copy is stamped. `cache` is then what the next stamp reads.
pub fn stamp_cached(
    data: &Value,
    meta: &mut SyncMeta,
    now: i64,
    cache: &mut Option<StampCache>,
) -> bool {
    if let Some(old) = cache.take() {
        if let Some((noted, next)) = stamp_part(data, meta, now, old) {
            #[cfg(test)]
            PARTS.with(|p| p.set(p.get() + 1));
            *cache = Some(next);
            return noted;
        }
    }
    let noted = stamp(data, meta, now);
    *cache = fresh_cache(data, meta);
    noted
}

/// `stamp_checked` with a cache (see `stamp_cached`).
pub fn stamp_cached_checked(
    data: &Value,
    meta: &mut SyncMeta,
    now: i64,
    cache: &mut Option<StampCache>,
) -> (bool, bool) {
    let noted = stamp_cached(data, meta, now, cache);
    let current = !meta.hashes.is_empty() && meta.value_hashes == value_hashes(data);
    (noted, current)
}

/// The cache for a copy just stamped the whole way. None when an id is
/// there twice (whichever place is fingerprinted last counts, so a part
/// can't be stamped on its own).
fn fresh_cache(data: &Value, meta: &SyncMeta) -> Option<StampCache> {
    let mut roots = vec![HashMap::new(); SHARED.len()];
    let mut all = HashSet::new();
    for (n, path) in SHARED.iter().enumerate() {
        for item in array_at(data, path) {
            let (Some(id), Some(_)) = (id_of(item), item.as_object()) else {
                continue;
            };
            let mut ids = vec![];
            ids_within_into(item, &mut ids);
            for i in &ids {
                if !all.insert(*i) {
                    return None;
                }
            }
            roots[n].insert(
                id,
                Root {
                    sig: sig(item),
                    ids,
                },
            );
        }
    }
    Some(StampCache {
        roots,
        digest: meta_digest(meta),
    })
}

/// The ids of an item and of everything inside it, as `visit` finds them.
fn ids_within_into(item: &Value, out: &mut Vec<u64>) {
    let (Some(id), Some(obj)) = (id_of(item), item.as_object()) else {
        return;
    };
    out.push(id);
    for child in obj.values() {
        if is_id_array(child) {
            for c in child.as_array().unwrap() {
                ids_within_into(c, out);
            }
        }
    }
}

/// The part-by-part stamp (see `stamp_cached`): None, with nothing
/// changed, when it can't be done that way.
fn stamp_part(
    data: &Value,
    meta: &mut SyncMeta,
    now: i64,
    mut old: StampCache,
) -> Option<(bool, StampCache)> {
    // fingerprints left by this stamping and merging only: in today's
    // format (the whole way upgrades older ones, `upgrade_split_hashes`)
    if meta.v != META_V || old.roots.len() != SHARED.len() || old.digest != meta_digest(meta) {
        return None;
    }
    debug_assert!(!meta
        .field_hashes
        .values()
        .any(|e| SPLIT_LATER.iter().any(|k| e.contains_key(*k))));
    // the top-level items: as they were at the last stamp (kept), or not
    let mut roots: Vec<HashMap<u64, Root>> = vec![HashMap::new(); SHARED.len()];
    let mut changed: Vec<(usize, u64, u128, &Value)> = vec![];
    let mut kept: HashSet<u64> = HashSet::new();
    let mut tops: HashSet<u64> = HashSet::new();
    for (n, path) in SHARED.iter().enumerate() {
        for item in array_at(data, path) {
            let (Some(id), Some(_)) = (id_of(item), item.as_object()) else {
                continue;
            };
            if !tops.insert(id) {
                return None;
            }
            let s = sig(item);
            match old.roots[n].remove(&id) {
                Some(r) if r.sig == s => {
                    kept.extend(r.ids.iter().copied());
                    roots[n].insert(id, r);
                }
                _ => changed.push((n, id, s, item)),
            }
        }
    }
    // the changed ones, fingerprinted as `hash_all` does (their parts
    // only where they are needed, below)
    struct Walk<'a> {
        cur: BTreeMap<u64, u64>,
        objs: HashMap<u64, &'a Map<String, Value>>,
        places: BTreeMap<u64, u64>,
        tops: Vec<u64>,
        twice: bool,
    }
    fn go<'a>(
        v: &'a Value,
        parent: Option<u64>,
        kept: &HashSet<u64>,
        w: &mut Walk<'a>,
        ids: &mut Vec<u64>,
    ) {
        let (Some(id), Some(obj)) = (id_of(v), v.as_object()) else {
            return;
        };
        if kept.contains(&id) || w.objs.insert(id, obj).is_some() {
            w.twice = true;
            return;
        }
        ids.push(id);
        let h = own_hash(obj);
        let h = match parent {
            Some(p) => {
                w.places.insert(id, p);
                fnv(format!("{}/{}", h, p).as_bytes())
            }
            None => {
                w.tops.push(id);
                h
            }
        };
        w.cur.insert(id, h);
        for child in obj.values() {
            if is_id_array(child) {
                for c in child.as_array().unwrap() {
                    go(c, Some(id), kept, w, ids);
                }
            }
        }
    }
    let mut w = Walk {
        cur: BTreeMap::new(),
        objs: HashMap::new(),
        places: BTreeMap::new(),
        tops: vec![],
        twice: false,
    };
    for (n, id, s, item) in &changed {
        let mut ids = vec![];
        go(item, None, &kept, &mut w, &mut ids);
        if w.twice {
            return None;
        }
        roots[*n].insert(*id, Root { sig: *s, ids });
    }
    let Walk {
        cur,
        objs,
        places,
        tops: walked_tops,
        ..
    } = w;
    // from here on as `stamp`, for the changed items, the ones gone and
    // the moves
    let mut noted = false;
    for (id, p) in &places {
        if meta.parents.get(id).is_some_and(|old| old != p) {
            let next = meta.moved.get(id).map_or(now, |s| now.max(s + 1));
            meta.moved.insert(*id, next);
            noted = true;
        }
    }
    let gone: Vec<u64> = meta
        .hashes
        .keys()
        .filter(|id| !cur.contains_key(id) && !kept.contains(id))
        .copied()
        .collect();
    // `stamp` makes the places all over again: those of the kept items
    // stay, the rest are as now
    for id in walked_tops.iter().chain(&gone) {
        meta.parents.remove(id);
    }
    meta.parents.extend(places);
    let moves = meta.moved.len();
    shrink_moved(&mut meta.moved, data);
    noted |= meta.moved.len() != moves;
    let parts = |id: &u64| -> BTreeMap<String, u32> {
        parts_of(objs[id])
            .into_iter()
            .map(|(p, v)| (p, part_hash(&v)))
            .collect()
    };
    for (id, h) in &cur {
        let next = meta.stamps.get(id).map_or(now, |s| now.max(s + 1));
        match meta.hashes.get(id) {
            Some(old) if old == h => {
                // the same own fields: the same parts (`stamp` works them
                // out again into what is there)
                if !meta.field_hashes.contains_key(id) {
                    meta.field_hashes.insert(*id, parts(id));
                }
            }
            Some(_) => {
                let before = meta.stamps.get(id).copied().unwrap_or(0);
                let now_parts = parts(id);
                note_fields(meta, *id, before, Some(&now_parts), next);
                meta.stamps.insert(*id, next);
                meta.field_hashes.insert(*id, now_parts);
                noted = true;
            }
            None => {
                meta.stamps.insert(*id, next);
                noted = true;
                // new (or back): every field changed now
                meta.fields.insert(*id, BTreeMap::new());
                if let Some(t) = meta.tombs.get(id) {
                    if meta.revived.get(id).map_or(true, |r| r < t) {
                        meta.revived.insert(*id, now.max(*t + 1));
                    }
                }
                meta.field_hashes.insert(*id, parts(id));
            }
        }
    }
    for id in &gone {
        // a delete always wins over the item's last known change or
        // restore, even when this computer's clock is behind
        let mut t = now;
        if let Some(s) = meta.stamps.get(id) {
            t = t.max(s + 1);
        }
        if let Some(r) = meta.revived.get(id) {
            t = t.max(r + 1);
        }
        meta.tombs.insert(*id, t);
        noted = true;
        meta.stamps.remove(id);
        meta.moved.remove(id);
        meta.fields.remove(id);
        meta.hashes.remove(id);
        meta.field_hashes.remove(id);
    }
    meta.hashes.extend(cur);
    let values_changed = stamp_values(data, meta, now, &mut noted);
    old.roots = roots;
    old.digest = meta_digest(meta);
    Some((noted || values_changed, old))
}

/// A digest of the fingerprints in `meta` that `stamp_cached` leaves as
/// they are for unchanged items: each item's fingerprint and place, which
/// items have part fingerprints, and the format.
fn meta_digest(meta: &SyncMeta) -> u64 {
    let mut d = Digest::default();
    d.add(meta.v as u64);
    d.add(meta.hashes.len() as u64);
    for (id, h) in &meta.hashes {
        d.add(*id);
        d.add(*h);
    }
    d.add(meta.parents.len() as u64);
    for (id, p) in &meta.parents {
        d.add(*id);
        d.add(*p);
    }
    d.add(meta.field_hashes.len() as u64);
    for id in meta.field_hashes.keys() {
        d.add(*id);
    }
    d.finish() as u64
}

/// The signature of an item: a quick hash of it, its numbers, text and
/// shape (each array and object with its length, so different items read
/// differently).
fn sig(item: &Value) -> u128 {
    let mut d = Digest::default();
    d.value(item);
    d.finish()
}

/// A quick 128-bit hash of a stream of 8-byte words (two different
/// running hashes; each step can be undone, so a stream that differs from
/// another in only one word never hashes the same). Not written anywhere:
/// only compared with what this run worked out before.
#[derive(Default)]
struct Digest {
    a: u64,
    b: u64,
}

impl Digest {
    const K1: u64 = 0x9E37_79B9_7F4A_7C15;
    const K2: u64 = 0xC2B2_AE3D_27D4_EB4F;

    fn add(&mut self, w: u64) {
        self.a = (self.a ^ w).wrapping_mul(Self::K1);
        self.a ^= self.a >> 32;
        self.b = (self.b.rotate_left(23) ^ w).wrapping_mul(Self::K2);
        self.b ^= self.b >> 29;
    }

    fn bytes(&mut self, b: &[u8]) {
        self.add(b.len() as u64);
        let mut words = b.chunks_exact(8);
        for w in &mut words {
            self.add(u64::from_le_bytes(w.try_into().unwrap()));
        }
        let rest = words.remainder();
        if !rest.is_empty() {
            let mut tail = [0u8; 8];
            tail[..rest.len()].copy_from_slice(rest);
            self.add(u64::from_le_bytes(tail));
        }
    }

    fn value(&mut self, v: &Value) {
        match v {
            Value::Null => self.add(1),
            Value::Bool(b) => self.add(2 + *b as u64),
            Value::Number(n) => {
                if let Some(u) = n.as_u64() {
                    self.add(4);
                    self.add(u);
                } else if let Some(i) = n.as_i64() {
                    self.add(5);
                    self.add(i as u64);
                } else {
                    self.add(6);
                    self.add(n.as_f64().unwrap_or(0.0).to_bits());
                }
            }
            Value::String(s) => {
                self.add(7);
                self.bytes(s.as_bytes());
            }
            Value::Array(a) => {
                self.add(8);
                self.add(a.len() as u64);
                for x in a {
                    self.value(x);
                }
            }
            Value::Object(o) => {
                self.add(9);
                self.add(o.len() as u64);
                for (k, x) in o {
                    self.bytes(k.as_bytes());
                    self.value(x);
                }
            }
        }
    }

    fn finish(self) -> u128 {
        let mix = |mut z: u64| {
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        };
        ((mix(self.a) as u128) << 64) | mix(self.b ^ self.a.rotate_left(17)) as u128
    }
}
