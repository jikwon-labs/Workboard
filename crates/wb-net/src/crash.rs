// Crash reports: what an app (or the server itself) says about an error
// that stopped it, sent to the team server the next time the app connects
// and listed for owners and admins (Settings > Crashes; server/src/crash.rs).
//
// A report says where the program was, not what people wrote: the error's
// words go through `scrub`, which takes out everything quoted (Rust puts the
// text it was working on in quotes), addresses and paths in someone's home
// folder. The stack is program addresses only.

use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

/// The longest reason, short field and stack the server keeps (characters).
pub const MAX_REASON: usize = 400;
pub const MAX_FIELD: usize = 120;
pub const MAX_STACK: usize = 12_000;

/// One crash, as the app that had it tells it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct CrashReport {
    /// This crash's own id: sent twice, it counts once.
    pub id: String,
    /// "macos", "windows", "ipad", "ios" or "server".
    pub platform: String,
    /// The app's version ("0.1.51").
    pub version: String,
    /// "macOS 27.2.1"
    pub os: String,
    /// The model ("Mac17,9").
    pub device: String,
    /// The app carried on: an error in the background, not a crash.
    pub survived: bool,
    /// What went wrong, without anything people wrote (`scrub`).
    pub reason: String,
    /// Where: "src/app/chat.rs:120:9", or the app's own frame nearest to it.
    pub place: String,
    /// The calls that led there, one a line, the innermost first.
    pub stack: String,
    /// When (milliseconds).
    pub at: i64,
}

/// The same crash however often it happened, as owners and admins see it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct CrashGroup {
    pub id: String,
    pub platform: String,
    /// The newest app version, system and model it happened on.
    pub version: String,
    pub os: String,
    pub device: String,
    pub survived: bool,
    pub reason: String,
    pub place: String,
    /// How often, and to how many people.
    pub count: u64,
    pub people: u64,
    /// When it first and last happened (milliseconds).
    pub first: i64,
    pub last: i64,
}

fn clip(s: &str, most: usize) -> String {
    s.chars().take(most).collect()
}

impl CrashReport {
    /// With every field cut to what the server keeps.
    pub fn clipped(&self) -> CrashReport {
        CrashReport {
            id: clip(&self.id, MAX_FIELD),
            platform: clip(&self.platform, 20),
            version: clip(&self.version, MAX_FIELD),
            os: clip(&self.os, MAX_FIELD),
            device: clip(&self.device, MAX_FIELD),
            survived: self.survived,
            reason: clip(&self.reason, MAX_REASON),
            place: clip(&self.place, 2 * MAX_FIELD),
            stack: clip(&self.stack, MAX_STACK),
            at: self.at,
        }
    }

    /// A report of a Rust panic, made inside the panic hook.
    pub fn of_panic(
        info: &std::panic::PanicHookInfo<'_>,
        platform: &str,
        version: &str,
    ) -> CrashReport {
        // text fixed in the program is safe as it is; text put together
        // while running may hold what someone wrote
        let reason = if let Some(s) = info.payload().downcast_ref::<&'static str>() {
            s.to_string()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            scrub(s)
        } else {
            "panic".into()
        };
        let place = info
            .location()
            .map(|l| {
                // a crate's file: from its own folder on, not whose
                // computer built it
                let file = l.file().replace('\\', "/");
                let file = match file.split_once("/registry/src/") {
                    Some((_, rest)) => rest.split_once('/').map_or(rest, |x| x.1).to_string(),
                    None => file,
                };
                format!("{}:{}:{}", file, l.line(), l.column())
            })
            .unwrap_or_default();
        let (os, device) = machine().clone();
        CrashReport {
            id: new_id(),
            platform: platform.into(),
            version: version.into(),
            os,
            device,
            survived: false,
            reason,
            place,
            stack: stack(),
            at: now_ms(),
        }
        .clipped()
    }
}

/// A report's own id.
pub fn new_id() -> String {
    format!("{:016x}", wb_sync::random_u64())
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// What Rust itself puts in backquotes: names, never what someone wrote.
const OWN_WORDS: [&str; 10] = [
    "`Option::unwrap()`",
    "`Result::unwrap()`",
    "`Result::unwrap_err()`",
    "`Result::expect_err()`",
    "`None`",
    "`Some`",
    "`Ok`",
    "`Err`",
    "`left == right`",
    "`left != right`",
];

/// An error's words without what people wrote: everything between the first
/// and the last quote of a kind (the text inside may have quotes of its
/// own), mail addresses, web addresses, and paths in a home folder.
pub fn scrub(text: &str) -> String {
    let mut s: String = text.chars().filter(|c| *c != '\u{1}').collect();
    for (i, w) in OWN_WORDS.iter().enumerate() {
        s = s.replace(w, &format!("\u{1}{}\u{1}", (b'a' + i as u8) as char));
    }
    for q in ['`', '"', '\'', '\u{201c}', '\u{2018}'] {
        let close = match q {
            '\u{201c}' => '\u{201d}',
            '\u{2018}' => '\u{2019}',
            q => q,
        };
        // an apostrophe inside a word ("can't") opens nothing
        let open = s.char_indices().find_map(|(i, c)| {
            (c == q && !(q == '\'' && s[..i].ends_with(|p: char| p.is_alphanumeric()))).then_some(i)
        });
        let Some(open) = open else { continue };
        let from = open + q.len_utf8();
        // one that never closes was cut short: nothing after it stays
        let to = s.rfind(close).filter(|to| *to >= from).unwrap_or(s.len());
        s = format!("{}\u{2026}{}", &s[..from], &s[to..]);
    }
    s = s
        .lines()
        .map(|line| {
            let mut line = line.to_string();
            // file names may have spaces: the rest of the line goes
            for (home, shown) in [
                ("/Users/", "~/\u{2026}"),
                ("/home/", "~/\u{2026}"),
                (":\\Users\\", "~\\\u{2026}"),
            ] {
                if let Some(i) = line.find(home) {
                    let from = if home.starts_with(':') {
                        line[..i].char_indices().next_back().map_or(i, |(j, _)| j)
                    } else {
                        i
                    };
                    line.truncate(from);
                    line.push_str(shown);
                }
            }
            line.split(' ')
                .map(|w| {
                    if w.contains('@') || w.contains("://") {
                        "\u{2026}"
                    } else {
                        w
                    }
                })
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect::<Vec<_>>()
        .join("\n");
    for (i, w) in OWN_WORDS.iter().enumerate() {
        s = s.replace(&format!("\u{1}{}\u{1}", (b'a' + i as u8) as char), w);
    }
    clip(s.trim(), MAX_REASON)
}

/// The system and the model of this machine, read once (call it early: a
/// panic hook should find it ready).
pub fn machine() -> &'static (String, String) {
    static IT: OnceLock<(String, String)> = OnceLock::new();
    IT.get_or_init(sys::machine)
}

/// The calls that led here, one a line: "Workboard +0x1a2b" (the address
/// within the program, which its symbols turn into a name later;
/// scripts/crash-names), with the name when the system knows it.
pub fn stack() -> String {
    sys::stack()
}

#[cfg(target_vendor = "apple")]
mod sys {
    use std::ffi::{c_char, c_int, c_void, CStr};

    #[repr(C)]
    struct DlInfo {
        file: *const c_char,
        base: *const c_void,
        name: *const c_char,
        at: *const c_void,
    }

    extern "C" {
        fn backtrace(into: *mut *mut c_void, most: c_int) -> c_int;
        fn dladdr(at: *const c_void, info: *mut DlInfo) -> c_int;
        fn sysctlbyname(
            name: *const c_char,
            old: *mut c_void,
            old_len: *mut usize,
            new: *mut c_void,
            new_len: usize,
        ) -> c_int;
    }

    fn sysctl(name: &CStr) -> String {
        let mut buf = [0u8; 128];
        let mut len = buf.len() - 1;
        // SAFETY: at most `len` bytes are written into `buf`
        let r = unsafe {
            sysctlbyname(
                name.as_ptr(),
                buf.as_mut_ptr().cast(),
                &mut len,
                std::ptr::null_mut(),
                0,
            )
        };
        if r != 0 {
            return String::new();
        }
        let end = buf.iter().position(|b| *b == 0).unwrap_or(0);
        String::from_utf8_lossy(&buf[..end]).into_owned()
    }

    pub fn machine() -> (String, String) {
        let system = if cfg!(target_os = "macos") {
            "macOS"
        } else {
            "iPadOS"
        };
        // hw.model is the model on a Mac; on an iPad it is hw.machine
        let model = if cfg!(target_os = "macos") {
            c"hw.model"
        } else {
            c"hw.machine"
        };
        let os = format!("{} {}", system, sysctl(c"kern.osproductversion"));
        (os.trim().to_string(), sysctl(model))
    }

    pub fn stack() -> String {
        let mut at = [std::ptr::null_mut::<c_void>(); 64];
        // SAFETY: at most 64 addresses are written into `at`
        let n = unsafe { backtrace(at.as_mut_ptr(), at.len() as c_int) };
        let mut out = String::new();
        for a in &at[..n.max(0) as usize] {
            let mut i = DlInfo {
                file: std::ptr::null(),
                base: std::ptr::null(),
                name: std::ptr::null(),
                at: std::ptr::null(),
            };
            // SAFETY: dladdr only reads the address's number; the texts it
            // points to live as long as their library stays loaded
            if unsafe { dladdr(*a, &mut i) } == 0 || i.file.is_null() {
                continue;
            }
            let file = unsafe { CStr::from_ptr(i.file) }.to_string_lossy();
            let image = file.rsplit('/').next().unwrap_or_default();
            let off = (*a as usize).wrapping_sub(i.base as usize);
            out.push_str(&format!("{} +{:#x}", image, off));
            if !i.name.is_null() {
                let name = unsafe { CStr::from_ptr(i.name) }.to_string_lossy();
                // a stripped program has only this one left, far from
                // everything
                if name != "_mh_execute_header" {
                    out.push_str(&format!(" {}", name));
                }
            }
            out.push('\n');
        }
        out
    }
}

#[cfg(windows)]
mod sys {
    use std::ffi::c_void;

    #[repr(C)]
    struct Version {
        size: u32,
        major: u32,
        minor: u32,
        build: u32,
        platform: u32,
        pack: [u16; 128],
    }

    #[link(name = "ntdll")]
    extern "system" {
        fn RtlGetVersion(v: *mut Version) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn RtlCaptureStackBackTrace(
            skip: u32,
            most: u32,
            into: *mut *mut c_void,
            hash: *mut u32,
        ) -> u16;
        fn GetModuleHandleExW(flags: u32, at: *const u16, module: *mut *mut c_void) -> i32;
        fn GetModuleFileNameW(module: *mut c_void, name: *mut u16, size: u32) -> u32;
    }

    /// GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, without counting a use of it.
    const FROM_ADDRESS: u32 = 4 | 2;

    pub fn machine() -> (String, String) {
        let mut v = Version {
            size: std::mem::size_of::<Version>() as u32,
            major: 0,
            minor: 0,
            build: 0,
            platform: 0,
            pack: [0; 128],
        };
        // SAFETY: `v` is the structure it fills in, with its size set
        unsafe { RtlGetVersion(&mut v) };
        // Windows 11 still calls itself 10.0; its builds start at 22000
        let name = if v.major == 10 && v.build >= 22000 {
            11
        } else {
            v.major
        };
        (
            format!("Windows {} ({})", name, v.build),
            std::env::consts::ARCH.to_string(),
        )
    }

    pub fn stack() -> String {
        let mut at = [std::ptr::null_mut::<c_void>(); 62];
        // SAFETY: at most 62 addresses are written into `at`
        let n = unsafe {
            RtlCaptureStackBackTrace(0, at.len() as u32, at.as_mut_ptr(), std::ptr::null_mut())
        };
        let mut out = String::new();
        for a in &at[..n as usize] {
            let mut module = std::ptr::null_mut();
            // SAFETY: the address is only looked up, not read
            if unsafe { GetModuleHandleExW(FROM_ADDRESS, *a as *const u16, &mut module) } == 0 {
                continue;
            }
            let mut name = [0u16; 512];
            // SAFETY: at most 512 characters are written into `name`
            let len = unsafe { GetModuleFileNameW(module, name.as_mut_ptr(), name.len() as u32) };
            let file = String::from_utf16_lossy(&name[..len as usize]);
            let image = file.rsplit('\\').next().unwrap_or_default();
            let off = (*a as usize).wrapping_sub(module as usize);
            out.push_str(&format!("{} +{:#x}\n", image, off));
        }
        out
    }
}

#[cfg(not(any(target_vendor = "apple", windows)))]
mod sys {
    pub fn machine() -> (String, String) {
        (
            std::env::consts::OS.to_string(),
            std::env::consts::ARCH.to_string(),
        )
    }

    pub fn stack() -> String {
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_people_wrote_never_goes_with_an_error() {
        // Rust puts the text it was cutting in backquotes, quotes inside and all
        assert_eq!(
            scrub("byte index 4 is not a char boundary; it is inside '급' (bytes 3..6) of `월급 `7%` 인상안`"),
            "byte index 4 is not a char boundary; it is inside '\u{2026}' (bytes 3..6) of `\u{2026}`"
        );
        assert_eq!(
            scrub("called `Result::unwrap()` on an `Err` value: Error(\"no task \\\"Fire Bo\\\"\", line: 1)"),
            "called `Result::unwrap()` on an `Err` value: Error(\"\u{2026}\", line: 1)"
        );
        assert_eq!(
            scrub("can't open /Users/ann/Documents/salary 2026.xlsx"),
            "can't open ~/\u{2026}"
        );
        assert_eq!(
            scrub("can't open C:\\Users\\Ann\\pay.xlsx"),
            "can't open ~\\\u{2026}"
        );
        assert_eq!(
            scrub("no answer from https://wb.example.com/x?key=1 for ann@team.io now"),
            "no answer from \u{2026} for \u{2026} now"
        );
        // cut short inside a quote: nothing after it stays
        assert_eq!(scrub("bad name \"secret pl"), "bad name \"\u{2026}");
    }

    #[test]
    fn an_error_without_anyones_words_stays_readable() {
        for s in [
            "called `Option::unwrap()` on a `None` value",
            "index out of bounds: the len is 3 but the index is 5",
            "assertion `left == right` failed\n  left: 1\n right: 2",
            "it can't happen, but it's here",
            "attempt to subtract with overflow",
        ] {
            assert_eq!(scrub(s), s);
        }
    }

    #[test]
    fn a_panic_becomes_a_report_of_where_it_was() {
        static GOT: std::sync::Mutex<Vec<CrashReport>> = std::sync::Mutex::new(vec![]);
        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if std::thread::current().name() == Some("wb-crash-test") {
                GOT.lock()
                    .unwrap()
                    .push(CrashReport::of_panic(info, "macos", "1.2.3"));
            } else {
                before(info);
            }
        }));
        for secret in [false, true] {
            let _ = std::thread::Builder::new()
                .name("wb-crash-test".into())
                .spawn(move || {
                    if secret {
                        // (a name known only while running: a fixed one
                        // becomes part of the fixed words)
                        let name = std::hint::black_box(String::from("layoffs"));
                        panic!("no channel named \"{}\"", name);
                    }
                    panic!("fixed words \"as they are\"");
                })
                .unwrap()
                .join();
        }
        let got = GOT.lock().unwrap().clone();
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].reason, "fixed words \"as they are\"");
        assert_eq!(got[1].reason, "no channel named \"\u{2026}\"");
        assert!(got[0].place.contains("crash.rs:"), "{}", got[0].place);
        assert!(!got[0].survived && got[0].version == "1.2.3");
        assert_ne!(got[0].id, got[1].id);
        #[cfg(any(target_vendor = "apple", windows))]
        {
            assert!(got[0].stack.contains(" +0x"), "{}", got[0].stack);
            assert!(got[0].os.contains(|c: char| c.is_ascii_digit()));
            assert!(!got[0].device.is_empty());
        }
    }

    #[test]
    fn a_report_is_cut_to_what_the_server_keeps() {
        let r = CrashReport {
            reason: "가".repeat(9_000),
            stack: "나".repeat(90_000),
            ..Default::default()
        }
        .clipped();
        assert_eq!(r.reason.chars().count(), MAX_REASON);
        assert_eq!(r.stack.chars().count(), MAX_STACK);
    }
}
