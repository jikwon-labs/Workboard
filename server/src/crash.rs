// The crashes the workspace's apps had (wb_net::crash), for its owners and
// admins: an app sends each one (`Msg::Crash`) the next time it connects,
// and the same crash is kept once, with how often and to how many people it
// happened. Messages, tasks and names are never part of one.
//
// On disk, in the workspace's folder: crashes/index.json lists the crashes
// (`Group`), crashes/<id>.json has the latest REPORTS of one with their
// stacks. Crashes that didn't happen for KEEP_DAYS days are removed, and at
// most MAX_GROUPS are kept (the ones seen last).
//
// The server's own panics come the same way: the panic hook leaves a report
// in crashes/own/ (`note_panic`) and the next start, or the next look,
// takes it in. They are listed in the server's first workspace.

use super::*;
use wb_net::{CrashGroup, CrashReport};

const DIR: &str = "crashes";
const INDEX: &str = "index.json";
const OWN: &str = "own";
/// A crash that didn't happen for this long is removed.
pub const KEEP_DAYS: i64 = 90;
/// At most this many crashes are kept...
pub const MAX_GROUPS: usize = 200;
/// ...each with this many of its latest reports.
pub const REPORTS: usize = 3;
/// Ids of reports already counted, kept for each crash: an app that didn't
/// hear `crash_kept` sends its report again.
const IDS: usize = 200;
/// Reports taken from one person in a day; the rest are dropped.
const A_DAY: u32 = 200;
const DAY_MS: i64 = 86_400_000;

/// A crash as kept.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
struct Group {
    #[serde(flatten)]
    info: CrashGroup,
    /// who it happened to (only how many is told)
    #[serde(default)]
    members: Vec<u64>,
    #[serde(default)]
    ids: Vec<String>,
}

/// What keeps the files of one workspace in order, and how many reports
/// each person sent today.
#[derive(Default)]
pub(crate) struct Crashes {
    sent: std::collections::HashMap<u64, (i64, u32)>,
}

/// The same crash has the same id: the same system, place and words, with
/// the numbers in the words left out ("index is 5" and "index is 7").
fn group_id(r: &CrashReport) -> String {
    let mut words = String::new();
    for c in r.reason.chars() {
        if !c.is_ascii_digit() {
            words.push(c);
        } else if !words.ends_with('#') {
            words.push('#');
        }
    }
    let key = format!("{}\n{}\n{}\n{}", r.platform, r.survived, r.place, words);
    hash_token(&key).chars().take(16).collect()
}

/// A group's id comes back from an app: only ever one this file made.
fn id_ok(id: &str) -> bool {
    id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

fn read(dir: &Path) -> Vec<Group> {
    std::fs::read(dir.join(INDEX))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn write(dir: &Path, groups: &[Group]) {
    let text = serde_json::to_vec(groups).unwrap_or_default();
    if let Err(e) = write_atomic(&dir.join(INDEX), text) {
        eprintln!("couldn't save the crash list: {}", e);
    }
}

fn reports(dir: &Path, id: &str) -> Vec<CrashReport> {
    std::fs::read(dir.join(format!("{}.json", id)))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

/// Put `r` (from `member`; None: the server itself) with its like in
/// `groups`. Whether it was new.
fn add(dir: &Path, groups: &mut Vec<Group>, member: Option<u64>, r: CrashReport, now: i64) -> bool {
    let mut r = r.clipped();
    // a clock that is off doesn't keep a crash forever, or drop it at once
    if r.at > now || r.at < now - KEEP_DAYS * DAY_MS {
        r.at = now;
    }
    if groups.iter().any(|g| g.ids.contains(&r.id)) {
        return false;
    }
    let id = group_id(&r);
    let at = groups
        .iter()
        .position(|g| g.info.id == id)
        .unwrap_or_else(|| {
            groups.push(Group {
                info: CrashGroup {
                    id: id.clone(),
                    first: r.at,
                    ..Default::default()
                },
                ..Default::default()
            });
            groups.len() - 1
        });
    let g = &mut groups[at];
    g.info.count += 1;
    g.info.first = g.info.first.min(r.at);
    if r.at >= g.info.last {
        g.info.last = r.at;
        g.info.platform = r.platform.clone();
        g.info.version = r.version.clone();
        g.info.os = r.os.clone();
        g.info.device = r.device.clone();
        g.info.survived = r.survived;
        g.info.reason = r.reason.clone();
        g.info.place = r.place.clone();
    }
    if let Some(m) = member {
        if !g.members.contains(&m) {
            g.members.push(m);
        }
    }
    g.info.people = g.members.len() as u64;
    g.ids.push(r.id.clone());
    if g.ids.len() > IDS {
        g.ids.remove(0);
    }
    let mut kept = reports(dir, &id);
    kept.push(r);
    kept.sort_by_key(|r| std::cmp::Reverse(r.at));
    kept.truncate(REPORTS);
    let text = serde_json::to_vec(&kept).unwrap_or_default();
    let file = dir.join(format!("{}.json", id));
    if let Err(e) = std::fs::create_dir_all(dir).and_then(|_| write_atomic(&file, text)) {
        eprintln!("couldn't save a crash report: {}", e);
    }
    true
}

/// Drop what is too old or too much; the rest, the latest first.
fn prune(dir: &Path, groups: &mut Vec<Group>, now: i64) {
    groups.sort_by_key(|g| std::cmp::Reverse(g.info.last));
    let keep = groups
        .iter()
        .take(MAX_GROUPS)
        .take_while(|g| g.info.last >= now - KEEP_DAYS * DAY_MS)
        .count();
    for g in groups.drain(keep..).collect::<Vec<_>>() {
        let _ = std::fs::remove_file(dir.join(format!("{}.json", g.info.id)));
    }
}

/// Take in the reports the server's own panics left. Whether there were any.
fn take_own(dir: &Path, groups: &mut Vec<Group>, now: i64) -> bool {
    let mut any = false;
    for f in std::fs::read_dir(dir.join(OWN))
        .into_iter()
        .flatten()
        .flatten()
    {
        let r = std::fs::read(f.path())
            .ok()
            .and_then(|b| serde_json::from_slice::<CrashReport>(&b).ok());
        if let Some(r) = r {
            any |= add(dir, groups, None, r, now);
        }
        let _ = std::fs::remove_file(f.path());
    }
    any
}

/// The server is about to stop after a panic: leave a report of it in
/// `home` (the server's folder). Called from the panic hook, so it takes no
/// locks and gives up quietly.
pub fn note_panic(home: &Path, info: &std::panic::PanicHookInfo<'_>) {
    let r = CrashReport::of_panic(info, "server", env!("CARGO_PKG_VERSION"));
    let dir = home.join(DIR).join(OWN);
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    // one that panics again at every start doesn't fill the disk
    if std::fs::read_dir(&dir).map_or(0, |d| d.count()) >= 20 {
        return;
    }
    let text = serde_json::to_vec(&r).unwrap_or_default();
    let _ = write_private(&dir.join(format!("{}.json", r.id)), &text);
}

impl Hub {
    fn crash_dir(&self) -> PathBuf {
        self.home.join(DIR)
    }

    /// `member`'s app had a crash.
    pub(crate) fn keep_crash(&self, member: u64, r: CrashReport) {
        let now = now_ms();
        let mut c = self.crashes.locked();
        let today = now / DAY_MS;
        c.sent.retain(|_, (day, _)| *day == today);
        let sent = c.sent.entry(member).or_insert((today, 0));
        sent.1 += 1;
        if sent.1 > A_DAY || r.id.is_empty() {
            return;
        }
        let dir = self.crash_dir();
        let mut groups = read(&dir);
        if add(&dir, &mut groups, Some(member), r, now) {
            prune(&dir, &mut groups, now);
            write(&dir, &groups);
        }
    }

    fn may_see_crashes(&self, member: u64) -> Result<(), String> {
        if self.state().saved.role_of(member).manages() {
            Ok(())
        } else {
            Err("Only owners and admins can see crashes.".into())
        }
    }

    /// The crashes, the latest first.
    pub(crate) fn crash_list(&self, member: u64) -> Result<Vec<CrashGroup>, String> {
        self.may_see_crashes(member)?;
        Ok(self.tidy_crashes())
    }

    /// Take in the server's own and drop the old ones; what is left.
    pub(crate) fn tidy_crashes(&self) -> Vec<CrashGroup> {
        let _one = self.crashes.locked();
        let (dir, now) = (self.crash_dir(), now_ms());
        let mut groups = read(&dir);
        let before = groups.len();
        let own = take_own(&dir, &mut groups, now);
        prune(&dir, &mut groups, now);
        if own || groups.len() != before {
            write(&dir, &groups);
        }
        groups.into_iter().map(|g| g.info).collect()
    }

    /// The latest reports of crash `id`.
    pub(crate) fn crash_detail(&self, member: u64, id: &str) -> Result<Vec<CrashReport>, String> {
        self.may_see_crashes(member)?;
        if !id_ok(id) {
            return Ok(vec![]);
        }
        let _one = self.crashes.locked();
        Ok(reports(&self.crash_dir(), id))
    }

    /// Crash `id` is fixed: off the list, until it happens again.
    pub(crate) fn crash_remove(&self, member: u64, id: &str) -> Result<Vec<CrashGroup>, String> {
        self.may_see_crashes(member)?;
        {
            let _one = self.crashes.locked();
            let dir = self.crash_dir();
            let mut groups = read(&dir);
            let before = groups.len();
            groups.retain(|g| g.info.id != id);
            if groups.len() != before {
                write(&dir, &groups);
                let _ = std::fs::remove_file(dir.join(format!("{}.json", id)));
            }
        }
        self.crash_list(member)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempHome;

    fn report(id: &str, reason: &str, at: i64) -> CrashReport {
        CrashReport {
            id: id.into(),
            platform: "macos".into(),
            version: "0.1.51".into(),
            reason: reason.into(),
            place: "src/app.rs:1:1".into(),
            stack: "Workboard +0x10\n".into(),
            at,
            ..Default::default()
        }
    }

    const NOW: i64 = 1_800_000_000_000;

    #[test]
    fn the_same_crash_is_counted_not_listed_again() {
        let home = TempHome::new("crash-groups");
        let dir: &Path = &home;
        let mut g = vec![];
        let len = |i: u32| format!("the len is 3 but the index is {}", i);
        assert!(add(
            dir,
            &mut g,
            Some(1),
            report("a", &len(5), NOW - 5),
            NOW
        ));
        assert!(add(
            dir,
            &mut g,
            Some(2),
            report("b", &len(17), NOW - 3),
            NOW
        ));
        assert!(add(
            dir,
            &mut g,
            Some(2),
            report("c", &len(8), NOW - 4),
            NOW
        ));
        // sent again: counted once
        assert!(!add(
            dir,
            &mut g,
            Some(2),
            report("b", &len(17), NOW - 3),
            NOW
        ));
        assert!(add(dir, &mut g, Some(1), report("d", "other", NOW), NOW));
        assert_eq!(g.len(), 2);
        let i = &g[0].info;
        assert_eq!((i.count, i.people), (3, 2));
        assert_eq!((i.first, i.last), (NOW - 5, NOW - 3));
        assert_eq!(i.reason, len(17), "as it was the last time");
        // the latest reports, newest first
        assert!(add(dir, &mut g, Some(1), report("e", &len(1), NOW), NOW));
        let ids: Vec<String> = reports(dir, &g[0].info.id)
            .into_iter()
            .map(|r| r.id)
            .collect();
        assert_eq!(ids, ["e", "b", "c"]);
    }

    #[test]
    fn old_crashes_and_too_many_go() {
        let home = TempHome::new("crash-prune");
        let dir: &Path = &home;
        let mut g = vec![];
        add(dir, &mut g, Some(1), report("old", "old", NOW), NOW);
        let file = dir.join(format!("{}.json", g[0].info.id));
        assert!(file.exists());
        let later = NOW + (KEEP_DAYS + 1) * DAY_MS;
        for i in 0..MAX_GROUPS + 5 {
            let words = format!("crash {}", "x".repeat(i));
            let r = report(&format!("r{}", i), &words, later + i as i64 - 1_000);
            add(dir, &mut g, Some(1), r, later);
        }
        prune(dir, &mut g, later);
        assert_eq!(g.len(), MAX_GROUPS);
        assert!(!file.exists(), "its reports go with it");
        assert!(g.iter().all(|g| g.info.reason != "old"));
        assert_eq!(
            g[0].info.reason.len(),
            "crash ".len() + MAX_GROUPS + 4,
            "the latest first"
        );
    }

    #[test]
    fn a_clock_that_is_off_counts_as_now() {
        let home = TempHome::new("crash-clock");
        let mut g = vec![];
        add(&home, &mut g, None, report("a", "x", NOW * 2), NOW);
        add(&home, &mut g, None, report("b", "x", 5), NOW);
        assert_eq!((g[0].info.first, g[0].info.last), (NOW, NOW));
        assert_eq!(g[0].info.people, 0, "the server itself is nobody");
    }

    #[test]
    fn only_ids_made_here_name_a_file() {
        assert!(id_ok(&group_id(&report("a", "x", 1))));
        for bad in ["", "../../server.json", "index", "0123456789abcde/"] {
            assert!(!id_ok(bad));
        }
    }
}
