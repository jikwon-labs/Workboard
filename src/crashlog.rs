// The crashes this app had, kept in the data folder (crashes/) until the
// team server has them (app/crashes.rs sends them after it connects;
// wb_net::crash says what is in one).
//
// - A Rust panic writes its own report, from the panic hook. One the app
//   lives through (a thread in the background, or one that was caught) is
//   marked so by `still_here`: not a crash, but something that didn't work.
// - Everything else that ends the app (an error inside AppKit, a bad memory
//   access) runs none of our code. On a Mac the system writes a report of
//   it, and `read_system` picks up the installed app's. On Windows and iPad
//   those aren't seen.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
#[allow(unused_imports)]
use wb_fs::PathFs;
use wb_net::CrashReport;

const DIR: &str = "crashes";
/// What was read from the system already (not a report).
const SEEN: &str = "seen.json";
/// At most this many wait for the server, the newest...
const WAITING: usize = 20;
/// ...and none longer than this.
const KEEP_DAYS: i64 = 90;
const DAY_MS: i64 = 86_400_000;
/// An app still running this long after a panic lives through it.
const LIVED: Duration = Duration::from_secs(5);
/// At most this many different panics are noted in one run.
const A_RUN: usize = 20;

/// Reports came since the app last looked (`take_new`).
static NEW: AtomicBool = AtomicBool::new(false);

/// A report as it waits on this computer.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Waiting {
    #[serde(flatten)]
    pub report: CrashReport,
    /// The run it happened in (0: not known).
    #[serde(default)]
    pub pid: u32,
}

pub fn dir() -> PathBuf {
    crate::model::Data::dir().join(DIR)
}

fn platform() -> &'static str {
    if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "ios") {
        "ipad"
    } else {
        std::env::consts::OS
    }
}

/// Note every panic from here on. `quiet` (screenshots): none.
pub fn watch(quiet: bool) {
    // read now: the hook should find the machine's name ready
    wb_net::crash::machine();
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        before(info);
        let noted = (!quiet).then(|| note(&dir(), info)).flatten();
        // Windows: says so in a message box, and comes back when it is closed
        #[cfg(windows)]
        crate::startup::panicked(info, quiet);
        if let Some(file) = noted {
            still_here(file);
        }
    }));
}

/// Keep a report of this panic; its file. One place that panics over and
/// over is noted once a run.
fn note(dir: &Path, info: &std::panic::PanicHookInfo<'_>) -> Option<PathBuf> {
    static PLACES: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(vec![]);
    let place = info.location().map(|l| l.to_string()).unwrap_or_default();
    {
        // never waits: the panic may have come from in here
        let mut p = PLACES.try_lock().ok()?;
        if p.len() >= A_RUN || p.contains(&place) {
            return None;
        }
        p.push(place);
    }
    let report = CrashReport::of_panic(info, platform(), env!("CARGO_PKG_VERSION"));
    keep(
        dir,
        &Waiting {
            report,
            pid: crate::os::pid(),
        },
    )
}

/// A while after a panic: if this runs at all, the app carried on.
fn still_here(file: PathBuf) {
    // (a panic ends the web app: nothing carries on there)
    #[cfg(target_arch = "wasm32")]
    let _ = file;
    #[cfg(not(target_arch = "wasm32"))]
    let _ = std::thread::Builder::new()
        .name("wb-crash-lived".into())
        .spawn(move || {
            std::thread::sleep(LIVED);
            lived(&file);
            NEW.store(true, Ordering::Relaxed);
        });
}

fn lived(file: &Path) {
    let Some(mut w) = read(file) else { return };
    w.report.survived = true;
    let _ = wb_fs::write(file, serde_json::to_vec(&w).unwrap_or_default());
}

fn keep(dir: &Path, w: &Waiting) -> Option<PathBuf> {
    wb_fs::create_dir_all(dir).ok()?;
    let file = dir.join(format!("{}.json", w.report.id));
    wb_fs::write(&file, serde_json::to_vec(w).ok()?).ok()?;
    Some(file)
}

fn read(file: &Path) -> Option<Waiting> {
    serde_json::from_slice(&wb_fs::read(file).ok()?).ok()
}

/// Whether reports came since this was last asked.
pub fn take_new() -> bool {
    NEW.swap(false, Ordering::Relaxed)
}

/// The reports to send, the oldest first. One this very run just made
/// waits until it is known whether the app lives through it. Those too old
/// or too many are removed.
pub fn waiting(dir: &Path, now: i64) -> Vec<CrashReport> {
    let mut all: Vec<(PathBuf, Waiting)> = wb_fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|f| f.path())
        .filter(|f| f.file_name().is_some_and(|n| n != SEEN))
        .filter_map(|f| read(&f).map(|w| (f, w)))
        .collect();
    all.sort_by_key(|(_, w)| w.report.at);
    let too_many = all.len().saturating_sub(WAITING);
    let mut out = vec![];
    for (i, (file, w)) in all.into_iter().enumerate() {
        if i < too_many || w.report.at < now - KEEP_DAYS * DAY_MS {
            let _ = wb_fs::remove_file(file);
        } else if w.pid != crate::os::pid() || w.report.survived {
            out.push(w.report);
        }
    }
    out
}

/// The server has report `id`.
pub fn sent(dir: &Path, id: &str) {
    // (the id names a file: only one this app could have made)
    if !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        let _ = wb_fs::remove_file(dir.join(format!("{}.json", id)));
    }
}

// ------------------------------------------------- the Mac's own reports

/// What was read of the system's reports, so none is sent twice.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(Serialize, Deserialize, Default)]
struct Seen {
    /// (a system report's id, when it happened)
    incidents: Vec<(String, i64)>,
    /// (the run, when) of panics noted by the hook: the system reports the
    /// end of such a run too
    panics: Vec<(u32, i64)>,
}

/// The installed Mac app: look for reports the system wrote about it, now
/// and once more a little later (it may still be writing one when the app
/// is opened again at once).
#[cfg(target_os = "macos")]
pub fn read_system_soon() {
    let installed =
        std::env::current_exe().is_ok_and(|p| p.to_string_lossy().contains(".app/Contents/MacOS/"));
    if !installed || std::env::var_os("WORKBOARD_HOME").is_some_and(|v| !v.is_empty()) {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("wb-crash-reports".into())
        .spawn(|| {
            let from = crate::os::home_dir().join("Library/Logs/DiagnosticReports");
            for wait in [0, 60] {
                std::thread::sleep(Duration::from_secs(wait));
                if read_system(&from, &dir(), crate::model::now_ts() * 1000) {
                    NEW.store(true, Ordering::Relaxed);
                }
            }
        });
}

/// Reports in `from` not read before, of the last two weeks, into `dir`.
/// Whether there were any.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn read_system(from: &Path, dir: &Path, now: i64) -> bool {
    const LOOK_BACK: i64 = 14 * DAY_MS;
    let mut seen: Seen = wb_fs::read(dir.join(SEEN))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    for f in wb_fs::read_dir(dir).into_iter().flatten().flatten() {
        if let Some(w) = read(&f.path()).filter(|w| w.pid != 0 && !w.report.survived) {
            let one = (w.pid, w.report.at);
            if !seen.panics.contains(&one) {
                seen.panics.push(one);
            }
        }
    }
    seen.incidents.retain(|(_, at)| *at >= now - 2 * LOOK_BACK);
    seen.panics.retain(|(_, at)| *at >= now - 2 * LOOK_BACK);
    let mut any = false;
    // (the system moves the ones it passed on to Apple into Retired)
    for folder in [from.to_path_buf(), from.join("Retired")] {
        for f in wb_fs::read_dir(folder).into_iter().flatten().flatten() {
            let name = f.file_name().to_string_lossy().into_owned();
            if !name.starts_with("Workboard") || !name.ends_with(".ips") {
                continue;
            }
            let Some(w) = wb_fs::read_to_string(f.path())
                .ok()
                .and_then(|t| parse_ips(&t))
            else {
                continue;
            };
            let (id, at) = (w.report.id.clone(), w.report.at);
            if at < now - LOOK_BACK || seen.incidents.iter().any(|(i, _)| *i == id) {
                continue;
            }
            seen.incidents.push((id, at));
            let told = seen
                .panics
                .iter()
                .any(|(pid, p)| *pid == w.pid && (at - p).abs() < 120_000);
            if !told {
                any |= keep(dir, &w).is_some();
            }
        }
    }
    let _ = wb_fs::create_dir_all(dir);
    let _ = wb_fs::write(
        dir.join(SEEN),
        serde_json::to_vec(&seen).unwrap_or_default(),
    );
    any
}

/// A macOS crash report (.ips: a line of JSON, then a JSON document) of the
/// Mac app or one of its extensions; None for anything else (the iPhone app
/// in the simulator has the same name).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn parse_ips(text: &str) -> Option<Waiting> {
    use serde_json::Value;
    let (head, body) = text.split_once('\n')?;
    let head: Value = serde_json::from_str(head).ok()?;
    let body: Value = serde_json::from_str(body).ok()?;
    let word = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let ours = head["bundleID"]
        .as_str()
        .is_some_and(|b| b == "local.workboard.app" || b.starts_with("local.workboard.app."));
    if head["bug_type"] != "309" || !ours {
        return None;
    }
    let at =
        chrono::DateTime::parse_from_str(head["timestamp"].as_str()?, "%Y-%m-%d %H:%M:%S%.f %z")
            .ok()?
            .timestamp_millis();
    let app = word(&head["app_name"]);
    let images: Vec<String> = body["usedImages"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|i| word(&i["name"]))
        .collect();
    // an Objective-C exception is thrown somewhere else than where the app
    // then ends
    let frames = body["lastExceptionBacktrace"].as_array().or_else(|| {
        let i = body["faultingThread"].as_u64()? as usize;
        body["threads"][i]["frames"].as_array()
    });
    let mut stack = String::new();
    let mut place = String::new();
    for f in frames.into_iter().flatten().take(64) {
        let image = f["imageIndex"]
            .as_u64()
            .and_then(|i| images.get(i as usize))
            .map_or("?", |s| s.as_str());
        let mut line = format!("{} +{:#x}", image, f["imageOffset"].as_u64().unwrap_or(0));
        if let Some(s) = f["symbol"].as_str() {
            line.push_str(&format!(" {}", s));
        }
        if place.is_empty() && image == app {
            place = line.clone();
        }
        stack.push_str(&line);
        stack.push('\n');
    }
    if place.is_empty() {
        place = stack.lines().next().unwrap_or_default().to_string();
    }
    // "EXC_BREAKPOINT (SIGTRAP)", and what the system or a library said of it
    let e = &body["exception"];
    let mut reason = word(&e["type"]);
    if let Some(s) = e["signal"].as_str() {
        reason.push_str(&format!(" ({})", s));
    }
    let said = body["asi"]
        .as_object()
        .into_iter()
        .flat_map(|o| o.values())
        .filter_map(|v| v.as_array())
        .flatten()
        .filter_map(|v| v.as_str())
        .find(|s| !s.trim().is_empty());
    if let Some(s) = said {
        reason.push_str(&format!(": {}", wb_net::crash::scrub(s)));
    }
    Some(Waiting {
        report: CrashReport {
            id: word(&head["incident_id"]),
            platform: "macos".into(),
            version: word(&head["app_version"]),
            // "macOS 27.2.1 (26B131)"
            os: word(&head["os_version"])
                .split(" (")
                .next()
                .unwrap_or_default()
                .to_string(),
            device: word(&body["modelCode"]),
            survived: false,
            reason,
            place,
            stack,
            at,
        }
        .clipped(),
        pid: body["pid"].as_u64().unwrap_or(0) as u32,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use workboard_server::testing::temp_home;

    const NOW: i64 = 1_800_000_000_000;

    fn one(id: &str, at: i64, pid: u32) -> Waiting {
        Waiting {
            report: CrashReport {
                id: id.into(),
                at,
                ..Default::default()
            },
            pid,
        }
    }

    fn ids(v: Vec<CrashReport>) -> Vec<String> {
        v.into_iter().map(|r| r.id).collect()
    }

    #[test]
    fn reports_wait_until_the_server_has_them() {
        let home = temp_home("crashlog-wait");
        let dir = home.join("crashes");
        assert!(waiting(&dir, NOW).is_empty(), "no folder yet");
        keep(&dir, &one("b", NOW - 1, 7)).unwrap();
        keep(&dir, &one("a", NOW - 2, 7)).unwrap();
        keep(&dir, &one("old", NOW - 91 * DAY_MS, 7)).unwrap();
        // just now, in this run: not known yet whether the app lives
        let mine = keep(&dir, &one("mine", NOW, crate::os::pid())).unwrap();
        assert_eq!(ids(waiting(&dir, NOW)), ["a", "b"]);
        assert!(!dir.join("old.json").fs_exists());
        lived(&mine);
        let all = waiting(&dir, NOW);
        assert!(all[2].survived);
        assert_eq!(ids(all), ["a", "b", "mine"]);
        sent(&dir, "a");
        sent(&dir, "../crashes/b");
        assert_eq!(ids(waiting(&dir, NOW)), ["b", "mine"]);
        for i in 0..30 {
            keep(&dir, &one(&format!("n{}", i), NOW + 1 + i, 7)).unwrap();
        }
        assert_eq!(waiting(&dir, NOW).len(), WAITING, "the newest");
        assert!(!dir.join("b.json").fs_exists());
    }

    /// A report as macOS writes it, cut to what is read.
    fn ips(incident: &str, bundle: &str, pid: u32, when: &str) -> String {
        format!(
            r#"{{"app_name":"Workboard","timestamp":"{when}","app_version":"0.1.49","platform":1,"bundleID":"{bundle}","bug_type":"309","os_version":"macOS 27.2.1 (26B131)","incident_id":"{incident}"}}
{{"pid":{pid},"modelCode":"Mac17,9",
"exception":{{"type":"EXC_CRASH","signal":"SIGABRT"}},
"asi":{{"CoreFoundation":["*** Terminating app due to uncaught exception 'NSRangeException', reason: 'secret words'"]}},
"faultingThread":1,
"threads":[{{"frames":[]}},{{"frames":[
 {{"imageOffset":16,"imageIndex":0,"symbol":"__pthread_kill","symbolLocation":8}},
 {{"imageOffset":4660,"imageIndex":1}},
 {{"imageOffset":22136,"imageIndex":1}}]}}],
"usedImages":[{{"name":"libsystem_kernel.dylib"}},{{"name":"Workboard"}}]}}"#
        )
    }

    #[test]
    fn a_mac_report_says_where_without_what_was_written() {
        let t = ips(
            "1-2",
            "local.workboard.app",
            9,
            "2027-01-15 17:00:00.00 +0900",
        );
        let w = parse_ips(&t).unwrap();
        let r = w.report;
        assert_eq!((r.id.as_str(), w.pid), ("1-2", 9));
        assert_eq!(
            (r.os.as_str(), r.device.as_str()),
            ("macOS 27.2.1", "Mac17,9")
        );
        assert_eq!(r.place, "Workboard +0x1234");
        assert_eq!(
            r.stack,
            "libsystem_kernel.dylib +0x10 __pthread_kill\nWorkboard +0x1234\nWorkboard +0x5678\n"
        );
        assert!(r
            .reason
            .starts_with("EXC_CRASH (SIGABRT): *** Terminating app"));
        assert!(!r.reason.contains("secret"), "{}", r.reason);
        assert_eq!(r.at, NOW);
        // the iPhone app in the simulator
        assert!(parse_ips(&ips(
            "1",
            "com.seojigwon.workboard",
            9,
            "2027-01-15 17:00:00.00 +0900"
        ))
        .is_none());
        assert!(parse_ips("not a report").is_none());
    }

    #[test]
    fn the_macs_reports_are_taken_once_and_not_for_a_noted_panic() {
        let home = temp_home("crashlog-ips");
        let (from, dir) = (home.join("reports"), home.join("crashes"));
        wb_fs::create_dir_all(from.join("Retired")).unwrap();
        let app = "local.workboard.app";
        let put = |f: &str, t: String| wb_fs::write(from.join(f), t).unwrap();
        put(
            "Workboard-1.ips",
            ips("new", app, 1, "2027-01-15 16:00:00.00 +0900"),
        );
        put(
            "Retired/Workboard-2.ips",
            ips("moved", app, 2, "2027-01-14 16:00:00.00 +0900"),
        );
        put(
            "Workboard-3.ips",
            ips("long-ago", app, 3, "2026-12-01 16:00:00.00 +0900"),
        );
        put(
            "Other-4.ips",
            ips("other", app, 4, "2027-01-15 16:00:00.00 +0900"),
        );
        // this run ended on a panic the app noted itself
        put(
            "Workboard-5.ips",
            ips("panic", app, 5, "2027-01-15 16:30:00.00 +0900"),
        );
        keep(&dir, &one("noted", NOW - 30 * 60_000 - 500, 5)).unwrap();
        assert!(read_system(&from, &dir, NOW));
        assert_eq!(ids(waiting(&dir, NOW)), ["moved", "new", "noted"]);
        // the server has them all: nothing comes back
        for id in ["moved", "new", "noted"] {
            sent(&dir, id);
        }
        assert!(!read_system(&from, &dir, NOW));
        assert!(waiting(&dir, NOW).is_empty());
    }
}
