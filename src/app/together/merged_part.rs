// Taking in a merge that changed only part of the workspace: the top-level
// items it merged are read into the workspace in place of the ones it had,
// instead of the whole workspace being read again from JSON.

use super::*;
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::collections::{BTreeSet, HashMap, HashSet};

/// One shared collection as the merge left it: its ids in order, and the
/// items merged, read.
struct Ready<T> {
    order: Vec<u64>,
    new: HashMap<u64, T>,
}

/// What a merge left of one collection (`path` in `v`, the workspace as
/// JSON it merged) for `cur`, the workspace's: None when it can't be taken
/// in part by part (an entry without an id, an id twice, an item not
/// merged that the workspace doesn't have, or one that can't be read);
/// Some(None) when the collection is as it was.
fn prepare<T: DeserializeOwned>(
    cur: &[T],
    id: impl Fn(&T) -> u64,
    v: &Value,
    path: &str,
    touched: &BTreeSet<u64>,
) -> Option<Option<Ready<T>>> {
    let arr = sync::json::get_path(v, path)?.as_array()?;
    let order: Vec<u64> = arr.iter().map(sync::json::id_of).collect::<Option<_>>()?;
    if touched.is_empty()
        && order.len() == cur.len()
        && order.iter().zip(cur).all(|(a, c)| *a == id(c))
    {
        return Some(None);
    }
    let mut seen = HashSet::with_capacity(order.len());
    if !order.iter().all(|i| seen.insert(*i)) {
        return None;
    }
    let have: HashSet<u64> = cur.iter().map(&id).collect();
    if have.len() != cur.len() {
        return None;
    }
    let mut new = HashMap::new();
    for (x, i) in arr.iter().zip(&order) {
        if touched.contains(i) {
            new.insert(*i, T::deserialize(x).ok()?);
        } else if !have.contains(i) {
            return None;
        }
    }
    Some(Some(Ready { order, new }))
}

/// `cur` as `prepare` found the merge left it.
fn apply<T>(cur: &mut Vec<T>, id: impl Fn(&T) -> u64, ready: Option<Ready<T>>) {
    let Some(Ready { order, mut new }) = ready else {
        return;
    };
    let mut old: HashMap<u64, T> = cur.drain(..).map(|x| (id(&x), x)).collect();
    *cur = order
        .iter()
        .filter_map(|i| new.remove(i).or_else(|| old.remove(i)))
        .collect();
}

/// A shared setting as `v` has it.
fn value_at<T: DeserializeOwned>(v: &Value, path: &str) -> Option<T> {
    T::deserialize(sync::json::get_path(v, path)?).ok()
}

/// Puts into `data` what a merge changed in `v`, the workspace as JSON it
/// merged (without its bookkeeping), when the merge told which top-level
/// items it merged (`roots`, one set for each of `sync::SHARED`) and
/// nothing else changed but the shared settings and maps: the merged items
/// are read in place of the ones `data` had, each collection is put in the
/// merge's order, and the settings are read again. The same as reading
/// all of `v`. False, with `data` as it was, when it can't be done so.
pub(super) fn take_merged(data: &mut Data, v: &Value, roots: &[BTreeSet<u64>]) -> bool {
    take(data, v, roots).is_some()
}

fn take(data: &mut Data, v: &Value, roots: &[BTreeSet<u64>]) -> Option<()> {
    const MAPS: &[&str] = &["extra.slack_map"];
    const VALUES: &[&str] = &[
        "workspace",
        "extra.workspace_color",
        "extra.apps",
        "extra.bot_name",
        "extra.bot_icon",
    ];
    // only what this knows how to read (a newer sync library may share more)
    if sync::SHARED_MAPS != MAPS
        || sync::SHARED_VALUES != VALUES
        || roots.len() != sync::SHARED.len()
    {
        return None;
    }
    let mut paths: Vec<&str> = vec![];
    let mut at = |path: &'static str| -> Option<&BTreeSet<u64>> {
        paths.push(path);
        roots.get(sync::SHARED.iter().position(|p| *p == path)?)
    };
    macro_rules! collections {
        ($($name:ident: $path:literal => $($f:ident).+;)*) => {
            // read everything first: nothing changes unless all of it can be
            $( let $name = prepare(&data.$($f).+, |x| x.id, v, $path, at($path)?)?; )*
            if paths != sync::SHARED {
                return None;
            }
            let workspace = value_at(v, "workspace")?;
            let color = value_at(v, "extra.workspace_color")?;
            let apps = value_at(v, "extra.apps")?;
            let bot_name = value_at(v, "extra.bot_name")?;
            let bot_icon = value_at(v, "extra.bot_icon")?;
            // (left out when empty)
            let slack_map = match sync::json::get_path(v, "extra.slack_map") {
                None => Default::default(),
                Some(_) => value_at(v, "extra.slack_map")?,
            };
            $( apply(&mut data.$($f).+, |x| x.id, $name); )*
            data.workspace = workspace;
            data.extra.workspace_color = color;
            data.extra.apps = apps;
            data.extra.bot_name = bot_name;
            data.extra.bot_icon = bot_icon;
            data.extra.slack_map = slack_map;
        };
    }
    collections! {
        spaces: "spaces" => spaces;
        tasks: "tasks" => tasks;
        members: "members" => members;
        docs: "docs" => docs;
        channels: "channels" => channels;
        goals: "extra.goals" => extra.goals;
        forms: "extra.forms" => extra.forms;
        whiteboards: "extra.whiteboards" => extra.whiteboards;
        meetings: "extra.meetings" => extra.meetings;
        fields: "extra.fields" => extra.fields;
        automations: "extra.automations" => extra.automations;
        templates: "extra.templates" => extra.templates;
        dashboards: "extra.dashboards" => extra.dashboards;
        teams: "extra.teams" => extra.teams;
        bookmarks: "extra.bookmarks" => extra.bookmarks;
        ai_chats: "extra.ai_chats" => extra.ai_chats;
        ai_skills: "extra.ai_skills" => extra.ai_skills;
        doc_folders: "extra.doc_folders" => extra.doc_folders;
    }
    Some(())
}

/// The merged items (`roots`) of a workspace as JSON, alone: each in its
/// collection, the rest left out.
pub(super) fn only_roots(v: &Value, roots: &[BTreeSet<u64>]) -> Value {
    let mut out = Value::Object(Default::default());
    for (path, ids) in sync::SHARED.iter().zip(roots) {
        if ids.is_empty() {
            continue;
        }
        let items: Vec<Value> = sync::json::array_at(v, path)
            .iter()
            .filter(|x| sync::json::id_of(x).is_some_and(|i| ids.contains(&i)))
            .cloned()
            .collect();
        sync::json::set_path(&mut out, path, Value::Array(items));
    }
    out
}

/// The merged items (`roots`) of `data` as JSON, alone (`only_roots`).
pub(super) fn data_roots(data: &Data, roots: &[BTreeSet<u64>]) -> Value {
    fn put<T: serde::Serialize>(
        out: &mut Value,
        path: &str,
        items: &[T],
        id: impl Fn(&T) -> u64,
        roots: &[BTreeSet<u64>],
    ) {
        let Some(ids) = sync::SHARED
            .iter()
            .position(|p| *p == path)
            .and_then(|n| roots.get(n))
            .filter(|ids| !ids.is_empty())
        else {
            return;
        };
        let items: Vec<Value> = items
            .iter()
            .filter(|x| ids.contains(&id(x)))
            .map(|x| serde_json::to_value(x).unwrap_or_default())
            .collect();
        sync::json::set_path(out, path, Value::Array(items));
    }
    let mut out = Value::Object(Default::default());
    let e = &data.extra;
    put(&mut out, "spaces", &data.spaces, |x| x.id, roots);
    put(&mut out, "tasks", &data.tasks, |x| x.id, roots);
    put(&mut out, "members", &data.members, |x| x.id, roots);
    put(&mut out, "docs", &data.docs, |x| x.id, roots);
    put(&mut out, "channels", &data.channels, |x| x.id, roots);
    put(&mut out, "extra.goals", &e.goals, |x| x.id, roots);
    put(&mut out, "extra.forms", &e.forms, |x| x.id, roots);
    put(
        &mut out,
        "extra.whiteboards",
        &e.whiteboards,
        |x| x.id,
        roots,
    );
    put(&mut out, "extra.meetings", &e.meetings, |x| x.id, roots);
    put(&mut out, "extra.fields", &e.fields, |x| x.id, roots);
    put(
        &mut out,
        "extra.automations",
        &e.automations,
        |x| x.id,
        roots,
    );
    put(&mut out, "extra.templates", &e.templates, |x| x.id, roots);
    put(&mut out, "extra.dashboards", &e.dashboards, |x| x.id, roots);
    put(&mut out, "extra.teams", &e.teams, |x| x.id, roots);
    put(&mut out, "extra.bookmarks", &e.bookmarks, |x| x.id, roots);
    put(&mut out, "extra.ai_chats", &e.ai_chats, |x| x.id, roots);
    put(&mut out, "extra.ai_skills", &e.ai_skills, |x| x.id, roots);
    put(
        &mut out,
        "extra.doc_folders",
        &e.doc_folders,
        |x| x.id,
        roots,
    );
    out
}

/// Tests: what `take_merged` put into `data` is what reading all of `v`
/// gives.
#[cfg(test)]
pub(super) fn check(data: &Data, v: &Value) {
    let whole: Data = serde::Deserialize::deserialize(v).unwrap();
    assert_eq!(
        serde_json::to_value(data).unwrap(),
        serde_json::to_value(&whole).unwrap(),
        "reading only the merged items gives what reading all of them does"
    );
}
