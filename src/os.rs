// The things that differ between macOS, Windows and Linux outside the window
// itself: folders, handing a file to the system, shortcuts, secrets, the
// system language and the words for the computer's parts.

use std::path::{Path, PathBuf};

/// The person's home folder: $HOME on macOS and Linux, %USERPROFILE% on
/// Windows (which has no $HOME). "." when neither is set.
pub fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .or_else(|| std::env::var_os("USERPROFILE").filter(|h| !h.is_empty()))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// The person's login name: $USER on macOS and Linux, %USERNAME% on
/// Windows (which has no $USER). Empty when neither is set.
pub fn login_name() -> String {
    login_name_from(|k| std::env::var(k).ok())
}

fn login_name_from(var: impl Fn(&str) -> Option<String>) -> String {
    ["USER", "USERNAME"]
        .iter()
        .find_map(|k| {
            var(k)
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        })
        .unwrap_or_default()
}

/// The folder for files that needn't last. The web app's files are the
/// browser's (wb-fs), which has no such folder of its own (std's panics
/// there).
pub fn temp_dir() -> PathBuf {
    #[cfg(target_arch = "wasm32")]
    return PathBuf::from("/tmp");
    #[cfg(not(target_arch = "wasm32"))]
    std::env::temp_dir()
}

/// This run of the app's process id. A browser page has none (std's panics
/// there): 1.
pub fn pid() -> u32 {
    #[cfg(target_arch = "wasm32")]
    return 1;
    #[cfg(not(target_arch = "wasm32"))]
    std::process::id()
}

/// Where a saved file goes: ~/Downloads, or on iPad the app's Documents
/// folder, which the Files app shows as On My iPad > Workboard Desk
/// (Info.plist `UIFileSharingEnabled`); an iPad app can't write anywhere else.
pub fn downloads_dir() -> PathBuf {
    // the web app: a copy the browser is then asked to save (`web::save`),
    // not kept between visits
    #[cfg(target_arch = "wasm32")]
    return temp_dir().join("Downloads");
    #[allow(unreachable_code)]
    home_dir().join(if cfg!(target_os = "ios") {
        "Documents"
    } else {
        "Downloads"
    })
}

/// The folder the app keeps its own data in (data.json and the rest):
/// ~/Library/Application Support/Workboard on macOS, %APPDATA%\Workboard on
/// Windows, ~/.workboard elsewhere. On iPad $HOME is the app's own container,
/// where only Library and Documents can be written, so it goes in Library too.
pub fn app_data_dir() -> PathBuf {
    if cfg!(any(target_os = "macos", target_os = "ios")) {
        return home_dir().join("Library/Application Support/Workboard");
    }
    if cfg!(windows) {
        if let Some(d) = std::env::var_os("APPDATA").filter(|d| !d.is_empty()) {
            return PathBuf::from(d).join("Workboard");
        }
    }
    home_dir().join(".workboard")
}

/// A command that runs without flashing a console window on Windows (the
/// app has none, so Windows would open one for each console program).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn quiet_command(program: &str) -> std::process::Command {
    #[allow(unused_mut)]
    let mut c = std::process::Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}

/// Whether shortcuts are the Mac's: Cmd is the command key, and they are
/// written with the Mac's symbols. An iPad's keyboards are laid out as the
/// Mac's (src/os.rs `hid_*` makes Cmd the command key there).
#[cfg(not(target_arch = "wasm32"))]
pub const APPLE_KEYS: bool = cfg!(any(target_os = "macos", target_os = "ios"));

/// `APPLE_KEYS`, asked while the app runs: the web app is one build for
/// every computer, and a browser on a Mac has the Mac's keys.
pub fn apple_keys() -> bool {
    #[cfg(target_arch = "wasm32")]
    return crate::web::on_apple();
    #[cfg(not(target_arch = "wasm32"))]
    APPLE_KEYS
}

/// A shortcut as this system writes it: the Mac's symbols on macOS and
/// iPad ("\u{2318}J"), words elsewhere ("Ctrl+J"). egui's command key is
/// Ctrl there, so the same keys work.
pub fn keys(s: &str) -> String {
    keys_for(s, apple_keys())
}

fn keys_for(s: &str, mac: bool) -> String {
    if mac {
        return s.to_string();
    }
    s.replace("\u{2318}+", "Ctrl+")
        .replace('\u{2318}', "Ctrl+")
        .replace('\u{2303}', "Ctrl+")
        .replace('\u{2325}', "Alt+")
        .replace('\u{21E7}', "Shift+")
        // "Ctrl+/Shift+ click" reads better as "Ctrl/Shift click"
        .replace("+/", "/")
        .replace("+ ", " ")
}

/// The Redo shortcut as this system shows it: \u{2318}\u{21E7}Z on the
/// Mac, Ctrl+Y elsewhere (where Ctrl+Shift+Z works too).
pub fn redo_keys() -> String {
    if apple_keys() {
        keys("\u{2318}\u{21E7}Z")
    } else {
        "Ctrl+Y".to_string()
    }
}

/// The key held with 1–9 to open a workspace: Cmd on the Mac; Alt
/// elsewhere, where Ctrl (egui's command key) with 1–9 opens the left bar's
/// items.
pub fn workspace_mods() -> egui::Modifiers {
    if apple_keys() {
        egui::Modifiers::COMMAND
    } else {
        egui::Modifiers::ALT
    }
}

/// That key as the Mac writes it, for `keys` ("\u{2318}"; "\u{2325}",
/// which `keys` writes "Alt+", elsewhere).
pub fn workspace_mod_symbol() -> &'static str {
    if apple_keys() {
        "\u{2318}"
    } else {
        "\u{2325}"
    }
}

/// Takes this system's Redo shortcut from the input: Cmd+Shift+Z, and on
/// Windows and Linux Ctrl+Y as well (on the Mac Cmd+Y is not Redo).
pub fn take_redo(i: &mut egui::InputState) -> bool {
    i.consume_key(
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
        egui::Key::Z,
    ) || (!apple_keys() && i.consume_key(egui::Modifiers::COMMAND, egui::Key::Y))
}

/// An iPad hardware keyboard's key (UIKey.keyCode, its USB HID usage) as
/// egui's key. winit gives egui only typed text on iPad: no shortcuts,
/// arrows, Escape or Return, so the app reads the keys itself (`ios`).
#[cfg_attr(not(any(target_os = "ios", test)), allow(dead_code))]
pub fn hid_key(code: i64) -> Option<egui::Key> {
    use egui::Key::*;
    const LETTERS: [egui::Key; 26] = [
        A, B, C, D, E, F, G, H, I, J, K, L, M, N, O, P, Q, R, S, T, U, V, W, X, Y, Z,
    ];
    const DIGITS: [egui::Key; 10] = [Num1, Num2, Num3, Num4, Num5, Num6, Num7, Num8, Num9, Num0];
    const FS: [egui::Key; 12] = [F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12];
    Some(match code {
        0x04..=0x1D => LETTERS[(code - 0x04) as usize],
        0x1E..=0x27 => DIGITS[(code - 0x1E) as usize],
        0x28 | 0x58 => Enter,
        0x29 => Escape,
        0x2A => Backspace,
        0x2B => Tab,
        0x2C => Space,
        0x2D => Minus,
        0x2E => Equals,
        0x2F => OpenBracket,
        0x30 => CloseBracket,
        0x31 => Backslash,
        0x33 => Semicolon,
        0x34 => Quote,
        0x35 => Backtick,
        0x36 => Comma,
        0x37 => Period,
        0x38 => Slash,
        0x3A..=0x45 => FS[(code - 0x3A) as usize],
        0x4A => Home,
        0x4B => PageUp,
        0x4C => Delete,
        0x4D => End,
        0x4E => PageDown,
        0x4F => ArrowRight,
        0x50 => ArrowLeft,
        0x51 => ArrowDown,
        0x52 => ArrowUp,
        _ => return None,
    })
}

/// The modifier keys an iPad reports (UIKeyModifierFlags) as egui's: Cmd
/// is the command key, as on the Mac.
#[cfg_attr(not(any(target_os = "ios", test)), allow(dead_code))]
pub fn hid_modifiers(flags: i64) -> egui::Modifiers {
    let cmd = flags & (1 << 20) != 0;
    egui::Modifiers {
        alt: flags & (1 << 19) != 0,
        ctrl: flags & (1 << 18) != 0,
        shift: flags & (1 << 17) != 0,
        mac_cmd: cmd,
        command: cmd,
    }
}

/// Whether the app takes this key itself rather than letting it type: a
/// shortcut (Cmd or Ctrl held) or a key that types nothing (arrows,
/// Escape, Return, Tab, Home...). Letters, digits, space and Backspace
/// otherwise go on to iOS, which types them (Korean too).
#[cfg_attr(not(any(target_os = "ios", test)), allow(dead_code))]
pub fn hid_takes(key: egui::Key, m: egui::Modifiers) -> bool {
    use egui::Key::*;
    if m.command || m.ctrl {
        return true;
    }
    matches!(
        key,
        Enter
            | Escape
            | Tab
            | Home
            | End
            | PageUp
            | PageDown
            | Delete
            | ArrowLeft
            | ArrowRight
            | ArrowUp
            | ArrowDown
            | F1
            | F2
            | F3
            | F4
            | F5
            | F6
            | F7
            | F8
            | F9
            | F10
            | F11
            | F12
    )
}

/// The egui events for a key the app takes (`hid_takes`). Cmd+C, X and V
/// are Copy, Cut and Paste, as egui-winit makes them on the Mac; `paste`
/// reads the clipboard for V.
#[cfg_attr(not(any(target_os = "ios", test)), allow(dead_code))]
pub fn hid_events(
    key: egui::Key,
    m: egui::Modifiers,
    pressed: bool,
    paste: impl FnOnce() -> Option<String>,
) -> Vec<egui::Event> {
    let only_cmd = m.command && !m.ctrl && !m.alt && !m.shift;
    if pressed && only_cmd {
        match key {
            egui::Key::C => return vec![egui::Event::Copy],
            egui::Key::X => return vec![egui::Event::Cut],
            egui::Key::V => {
                let mut out: Vec<egui::Event> = paste()
                    .map(|t| t.replace("\r\n", "\n"))
                    .filter(|t| !t.is_empty())
                    .map(egui::Event::Paste)
                    .into_iter()
                    .collect();
                // the key too, for a picture or files on the clipboard
                // (App::catch_paste looks for V)
                out.push(key_event(key, m, true));
                return out;
            }
            _ => {}
        }
    }
    vec![key_event(key, m, pressed)]
}

#[cfg_attr(not(any(target_os = "ios", test)), allow(dead_code))]
fn key_event(key: egui::Key, modifiers: egui::Modifiers, pressed: bool) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: Some(key),
        pressed,
        repeat: false,
        modifiers,
    }
}

/// Before egui sees a frame: the keys an iPad's hardware keyboard sent
/// since the last one (`hid_*`), and the modifier keys held now. Return or
/// Tab on the on-screen keyboard come here too. Nothing elsewhere (tests
/// send keys with `fake_presses`).
pub fn take_keys(raw: &mut egui::RawInput) {
    #[cfg(target_os = "ios")]
    ios::take_keys(raw);
    #[cfg(test)]
    FAKE_PRESSES.with(|f| {
        let (events, mods) = f.take();
        if let Some(m) = mods {
            raw.modifiers = m;
        }
        raw.events.extend(events);
    });
    #[cfg(not(any(target_os = "ios", test)))]
    let _ = raw;
}

#[cfg(test)]
thread_local! {
    static FAKE_PRESSES: std::cell::Cell<(Vec<egui::Event>, Option<egui::Modifiers>)> =
        std::cell::Cell::new((Vec::new(), None));
}

/// Tests: an iPad hardware keyboard pressing (and letting go of) `code`
/// with `flags` held, as the next frame's input.
#[cfg(test)]
pub fn fake_presses(code: i64, flags: i64, paste: Option<&str>) {
    let key = hid_key(code).expect("a key");
    let m = hid_modifiers(flags);
    assert!(hid_takes(key, m), "iOS would type this key");
    let mut events = hid_events(key, m, true, || paste.map(str::to_string));
    events.extend(hid_events(key, m, false, || None));
    FAKE_PRESSES.with(|f| {
        let (mut all, _) = f.take();
        all.extend(events);
        f.set((all, Some(m)));
    });
}

/// iPad: text the app copies goes on the system clipboard. egui-winit
/// keeps it inside the app there (it has no iOS clipboard), so nothing
/// copied ("Copy link", "Copy text") reached other apps. Nothing elsewhere,
/// where egui-winit does it.
pub fn copy_to_system(out: &egui::PlatformOutput) {
    #[cfg(target_os = "ios")]
    for c in &out.commands {
        if let egui::OutputCommand::CopyText(t) = c {
            ios::set_pasteboard_text(t);
        }
    }
    #[cfg(not(target_os = "ios"))]
    let _ = out;
}

/// The text for this kind of computer: `mac` on macOS (and elsewhere),
/// `pc` on Windows. Where the app's text names the computer ("this Mac"),
/// its file manager (Finder) or its Dock, each version stays a whole
/// sentence with its own translation, so both are passed in, already
/// through `tr`.
pub fn mac_or_pc<T>(mac: T, pc: T) -> T {
    // the web app is one build: it words things for the computer the
    // browser is on
    #[cfg(target_arch = "wasm32")]
    if !crate::web::on_apple() {
        return pc;
    }
    if cfg!(windows) {
        pc
    } else {
        mac
    }
}

/// Whether this is the web app (in the tests, whether one plays it).
pub fn in_browser() -> bool {
    #[cfg(test)]
    return PLAY_BROWSER.with(|b| b.get()).is_some();
    #[cfg(not(test))]
    cfg!(target_arch = "wasm32")
}

#[cfg(test)]
thread_local! {
    /// A test plays the web app, on this kind of computer ("mac",
    /// "windows", or "" for one without a Workboard app).
    pub static PLAY_BROWSER: std::cell::Cell<Option<&'static str>> =
        const { std::cell::Cell::new(None) };
}

/// The app the web app can offer the computer its browser is on: what the
/// server's /download/ calls it. None in the apps themselves, on phones
/// and on computers without one.
pub fn app_to_get() -> Option<&'static str> {
    #[cfg(test)]
    return PLAY_BROWSER.with(|b| b.get()).filter(|s| !s.is_empty());
    #[cfg(all(target_arch = "wasm32", not(test)))]
    return crate::web::computer();
    #[cfg(not(any(target_arch = "wasm32", test)))]
    None
}

/// As `mac_or_pc`, with the iPad's own text ("this iPad", "Share" where
/// the Mac shows a file in Finder).
pub fn mac_pc_or_ipad<T>(mac: T, pc: T, ipad: T) -> T {
    if cfg!(target_os = "ios") {
        ipad
    } else {
        mac_or_pc(mac, pc)
    }
}

/// Whether voice messages can be recorded here (the microphone button in
/// the message box): macOS and iPad record with AVFoundation
/// (src/media.rs). Windows has no recorder yet, so the button isn't shown there.
pub fn records_audio() -> bool {
    // the web app: with the browser's microphone
    #[cfg(all(target_arch = "wasm32", not(test)))]
    return crate::web::play::records();
    #[cfg(not(all(target_arch = "wasm32", not(test))))]
    cfg!(any(target_os = "macos", target_os = "ios"))
}

/// Whether sounds (voice messages) play inside the app: macOS and iPad
/// play them with AVFoundation. Elsewhere they show as a file to save and open.
pub fn plays_audio() -> bool {
    // (and the web app, with the browser's player)
    cfg!(any(
        target_os = "macos",
        target_os = "ios",
        target_arch = "wasm32"
    ))
}

/// Whether the system keeps the app's secrets: the macOS Keychain. Elsewhere
/// the app keeps them in a file of its own (see together/tokens.rs).
#[cfg_attr(test, allow(dead_code))]
// (not on iPad: the app's own file there is already out of other apps'
// reach, and moving tokens would sign out everyone signed in on an iPad)
pub const SECRET_STORE: bool = cfg!(target_os = "macos");

/// A secret the system keeps for the app (on macOS a Keychain generic
/// password under `service` and `account`). None without `SECRET_STORE`.
#[cfg_attr(test, allow(dead_code))]
pub fn secret_get(service: &str, account: &str) -> Option<String> {
    #[cfg(target_os = "macos")]
    return security_framework::passwords::get_generic_password(service, account)
        .ok()
        .and_then(|b| String::from_utf8(b).ok());
    #[allow(unreachable_code)]
    {
        let _ = (service, account);
        None
    }
}

/// Has the system keep a secret (see `secret_get`); does nothing without
/// `SECRET_STORE`.
#[cfg_attr(test, allow(dead_code))]
pub fn secret_set(service: &str, account: &str, value: &str) {
    #[cfg(target_os = "macos")]
    let _ = security_framework::passwords::set_generic_password(service, account, value.as_bytes());
    #[cfg(not(target_os = "macos"))]
    let _ = (service, account, value);
}

/// Has the system forget a secret (see `secret_get`).
#[cfg_attr(test, allow(dead_code))]
pub fn secret_delete(service: &str, account: &str) {
    #[cfg(target_os = "macos")]
    let _ = security_framework::passwords::delete_generic_password(service, account);
    #[cfg(not(target_os = "macos"))]
    let _ = (service, account);
}

/// The first preferred language of the system, such as "ko-KR" or "en-US".
pub fn system_language() -> String {
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    {
        use objc::runtime::Object;
        use objc::{class, msg_send, sel, sel_impl};
        // SAFETY: NSLocale.preferredLanguages returns an autoreleased NSArray of NSString
        unsafe {
            let langs: *mut Object = msg_send![class!(NSLocale), preferredLanguages];
            if !langs.is_null() {
                let count: usize = msg_send![langs, count];
                if count > 0 {
                    let first: *mut Object = msg_send![langs, objectAtIndex: 0usize];
                    let utf8: *const std::os::raw::c_char = msg_send![first, UTF8String];
                    if !utf8.is_null() {
                        return std::ffi::CStr::from_ptr(utf8)
                            .to_string_lossy()
                            .into_owned();
                    }
                }
            }
        }
    }
    #[cfg(windows)]
    {
        // the display languages chosen in Windows Settings, as names like
        // "ko-KR", one after another, each ending in a 0
        #[link(name = "kernel32")]
        extern "system" {
            fn GetUserPreferredUILanguages(
                flags: u32,
                count: *mut u32,
                buffer: *mut u16,
                len: *mut u32,
            ) -> i32;
        }
        const MUI_LANGUAGE_NAME: u32 = 0x8;
        let mut count = 0u32;
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        // SAFETY: buf holds len u16s; Windows writes at most that many
        let ok = unsafe {
            GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, buf.as_mut_ptr(), &mut len)
        };
        if ok != 0 {
            let first: Vec<u16> = buf.iter().take_while(|c| **c != 0).copied().collect();
            if !first.is_empty() {
                return String::from_utf16_lossy(&first);
            }
        }
    }
    #[cfg(target_arch = "wasm32")]
    return crate::web::language();
    #[allow(unreachable_code)]
    for k in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(v) = std::env::var(k) {
            if !v.is_empty() {
                return v.replace('_', "-");
            }
        }
    }
    String::new()
}

/// Open a file or web address with whatever the system uses for it. On
/// iPad, where an app can't start another, a web address goes to iOS
/// (Safari, Mail...) and a file opens in the system's preview, whose Share
/// button hands it to another app.
pub fn open_path(p: impl AsRef<std::ffi::OsStr>) {
    let p = p.as_ref();
    // tests see what would have opened; nothing starts
    #[cfg(test)]
    OPENED.with(|o| o.borrow_mut().push(p.to_os_string()));
    #[cfg(all(target_os = "ios", not(test)))]
    {
        let s = p.to_string_lossy();
        if is_address(&s) {
            ios::open_url(&s);
        } else {
            ios::preview_file(Path::new(p));
        }
    }
    #[cfg(all(target_os = "macos", not(test)))]
    {
        let mut c = std::process::Command::new("open");
        c.arg(p);
        run_detached(c);
    }
    // the shell itself, not `cmd /C start`: cmd reads & ^ % in a path (a
    // folder named "AT&T") as its own and would run the rest as a command
    #[cfg(all(windows, not(test)))]
    {
        let p = p.to_os_string();
        std::thread::spawn(move || shell_open(&p));
    }
    #[cfg(not(any(
        target_os = "macos",
        target_os = "ios",
        windows,
        target_arch = "wasm32",
        test
    )))]
    {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(p);
        run_detached(c);
    }
    // the web app: a web address in a new tab, a file as the browser
    // shows or downloads it
    #[cfg(all(target_arch = "wasm32", not(test)))]
    crate::web::open(&p.to_string_lossy());
}

/// Runs `c` and waits for it on a thread of its own: a program started and
/// never waited for stays behind as a zombie process (macOS, Linux) for as
/// long as the app runs, one more for every file opened.
#[cfg(not(any(target_os = "ios", windows, target_arch = "wasm32", test)))]
fn run_detached(mut c: std::process::Command) {
    std::thread::spawn(move || {
        let _ = c.status();
    });
}

/// Opens a file, folder or address with what Windows uses for it
/// (ShellExecuteW, as File Explorer does). It can take a moment (a network
/// folder), so it runs off the screen's thread.
#[cfg(all(windows, not(test)))]
fn shell_open(p: &std::ffi::OsStr) {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{
        CoInitializeEx, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
    };
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let wide: Vec<u16> = p.encode_wide().chain(Some(0)).collect();
    unsafe {
        // some file types' handlers need COM on the calling thread
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let _ = ShellExecuteW(
            HWND::default(),
            PCWSTR::null(),
            PCWSTR(wide.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

#[cfg(test)]
thread_local! {
    static OPENED: std::cell::RefCell<Vec<std::ffi::OsString>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// What `open_path` was handed on this thread since the last call.
#[cfg(test)]
pub fn take_opened() -> Vec<std::ffi::OsString> {
    OPENED.with(|o| std::mem::take(&mut *o.borrow_mut()))
}

/// Whether the system can show a file itself (Quick Look): on the Mac and
/// iPad.
pub fn has_quick_look() -> bool {
    cfg!(any(target_os = "macos", target_os = "ios"))
}

/// Show the file at `p` with the system's Quick Look, as Space does in
/// Finder: a panel over the window on the Mac, the system's preview on
/// iPad. Nothing elsewhere.
pub fn quick_look(p: &Path) {
    #[cfg(test)]
    LOOKED.with(|o| o.borrow_mut().push(p.to_path_buf()));
    #[cfg(all(target_os = "macos", not(test)))]
    mac_quick_look::show(p);
    #[cfg(all(target_os = "ios", not(test)))]
    ios::preview_file(p);
    #[cfg(not(any(target_os = "macos", target_os = "ios", test)))]
    let _ = p;
}

#[cfg(test)]
thread_local! {
    static LOOKED: std::cell::RefCell<Vec<PathBuf>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// What `quick_look` was handed on this thread since the last call.
#[cfg(test)]
pub fn take_looked() -> Vec<PathBuf> {
    LOOKED.with(|o| std::mem::take(&mut *o.borrow_mut()))
}

/// The Mac's Quick Look panel. The panel asks the responder chain who
/// controls it; the window (and the app, at the chain's end) say they do
/// and hand it a data source with the one file.
#[cfg(all(target_os = "macos", not(test)))]
mod mac_quick_look {
    use objc::declare::ClassDecl;
    use objc::runtime::{class_addMethod, object_getClass, Class, Imp, Object, Sel, BOOL, YES};
    use objc::{class, msg_send, sel, sel_impl, Encode};
    use std::path::Path;
    use std::ptr::null_mut;
    use std::sync::atomic::{AtomicPtr, Ordering};

    #[link(name = "Quartz", kind = "framework")]
    extern "C" {}

    /// The file shown (an NSURL, kept) and the panel's data source.
    static URL: AtomicPtr<Object> = AtomicPtr::new(null_mut());
    static SOURCE: AtomicPtr<Object> = AtomicPtr::new(null_mut());

    extern "C" fn count(_: &Object, _: Sel, _panel: *mut Object) -> isize {
        isize::from(!URL.load(Ordering::SeqCst).is_null())
    }
    extern "C" fn item(_: &Object, _: Sel, _panel: *mut Object, _i: isize) -> *mut Object {
        URL.load(Ordering::SeqCst)
    }
    extern "C" fn accepts(_: &Object, _: Sel, _panel: *mut Object) -> BOOL {
        YES
    }
    extern "C" fn begin(_: &Object, _: Sel, panel: *mut Object) {
        // SAFETY: the panel, on the main thread; the source lives for good
        unsafe {
            let _: () = msg_send![panel, setDataSource: SOURCE.load(Ordering::SeqCst)];
        }
    }
    extern "C" fn end(_: &Object, _: Sel, _panel: *mut Object) {}

    /// The data source, and the app taught to control the panel; once.
    unsafe fn setup() -> *mut Object {
        let made = SOURCE.load(Ordering::SeqCst);
        if !made.is_null() {
            return made;
        }
        let cls = match Class::get("WorkboardQuickLookSource") {
            Some(c) => c,
            None => {
                let Some(mut decl) = ClassDecl::new("WorkboardQuickLookSource", class!(NSObject))
                else {
                    return null_mut();
                };
                decl.add_method(
                    sel!(numberOfPreviewItemsInPreviewPanel:),
                    count as extern "C" fn(&Object, Sel, *mut Object) -> isize,
                );
                decl.add_method(
                    sel!(previewPanel:previewItemAtIndex:),
                    item as extern "C" fn(&Object, Sel, *mut Object, isize) -> *mut Object,
                );
                decl.register()
            }
        };
        let source: *mut Object = msg_send![cls, new];
        SOURCE.store(source, Ordering::SeqCst);
        let app: *mut Object = msg_send![class!(NSApplication), sharedApplication];
        teach(app);
        source
    }

    /// `obj`'s class made to say it controls the panel (nothing when it
    /// already does).
    unsafe fn teach(obj: *mut Object) {
        if obj.is_null() {
            return;
        }
        let cls = object_getClass(obj) as *mut Class;
        let bool_types = format!("{}@:@\0", BOOL::encode().as_str());
        let void_types = "v@:@\0";
        // SAFETY: each function matches its selector's signature and types
        class_addMethod(
            cls,
            sel!(acceptsPreviewPanelControl:),
            std::mem::transmute::<extern "C" fn(&Object, Sel, *mut Object) -> BOOL, Imp>(accepts),
            bool_types.as_ptr() as *const _,
        );
        class_addMethod(
            cls,
            sel!(beginPreviewPanelControl:),
            std::mem::transmute::<extern "C" fn(&Object, Sel, *mut Object), Imp>(begin),
            void_types.as_ptr() as *const _,
        );
        class_addMethod(
            cls,
            sel!(endPreviewPanelControl:),
            std::mem::transmute::<extern "C" fn(&Object, Sel, *mut Object), Imp>(end),
            void_types.as_ptr() as *const _,
        );
    }

    pub fn show(p: &Path) {
        let Ok(c) = std::ffi::CString::new(p.to_string_lossy().as_bytes()) else {
            return;
        };
        // SAFETY: AppKit on the main thread (the app's frame); the URL is
        // kept until the next one replaces it
        unsafe {
            let source = setup();
            if source.is_null() {
                return;
            }
            let app: *mut Object = msg_send![class!(NSApplication), sharedApplication];
            let window: *mut Object = msg_send![app, mainWindow];
            teach(window);
            let s: *mut Object = msg_send![class!(NSString), stringWithUTF8String: c.as_ptr()];
            let url: *mut Object = msg_send![class!(NSURL), fileURLWithPath: s];
            let _: *mut Object = msg_send![url, retain];
            let old = URL.swap(url, Ordering::SeqCst);
            if !old.is_null() {
                let _: () = msg_send![old, release];
            }
            let panel: *mut Object = msg_send![class!(QLPreviewPanel), sharedPreviewPanel];
            if panel.is_null() {
                return;
            }
            let _: () = msg_send![panel, makeKeyAndOrderFront: null_mut::<Object>()];
            // the chain not asked (yet): handed the file all the same
            let now: *mut Object = msg_send![panel, dataSource];
            if now != source {
                let _: () = msg_send![panel, setDataSource: source];
            }
            // already open on another file: show this one
            let _: () = msg_send![panel, reloadData];
        }
    }
}

/// Whether `s` is an address (https://..., mailto:...) rather than a file.
#[cfg_attr(not(any(target_os = "ios", test)), allow(dead_code))]
fn is_address(s: &str) -> bool {
    let Some((scheme, _)) = s.split_once(':') else {
        return false;
    };
    // a Windows drive ("C:\...") isn't one
    scheme.len() > 1
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
        && !s.starts_with('/')
}

/// Open the system's notification settings, where Workboard's banners are
/// allowed or turned off: System Settings > Notifications on macOS, Settings
/// > System > Notifications on Windows, the app's page in Settings on the
/// iPad. Elsewhere nothing opens.
pub fn open_notification_settings() {
    // the iPad: Workboard Desk's page in Settings, where its notifications are
    #[cfg(target_os = "ios")]
    ios::open_app_settings();
    #[cfg(target_os = "macos")]
    open_path("x-apple.systempreferences:com.apple.Notifications-Settings.extension");
    #[cfg(windows)]
    open_path("ms-settings:notifications");
    // the web app: banners are the browser's to allow, and it asks itself
    #[cfg(all(target_arch = "wasm32", not(test)))]
    crate::web::notify::ask();
}

/// The connected screens (left, top, right, bottom, in points), for
/// `winstate::place`; None where the system isn't asked. Windows only:
/// macOS moves a window that would open where no screen shows it by
/// itself. Asked before the window opens, while the app doesn't yet
/// tell Windows it handles screen scaling, so the places come scaled
/// the way egui's points are.
#[cfg(windows)]
pub fn screens() -> Option<Vec<[f32; 4]>> {
    use windows::Win32::Foundation::{BOOL, LPARAM, RECT};
    use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR};
    unsafe extern "system" fn each(_: HMONITOR, _: HDC, r: *mut RECT, out: LPARAM) -> BOOL {
        let out = &mut *(out.0 as *mut Vec<[f32; 4]>);
        if let Some(r) = r.as_ref() {
            out.push([r.left as f32, r.top as f32, r.right as f32, r.bottom as f32]);
        }
        BOOL(1)
    }
    let mut out: Vec<[f32; 4]> = vec![];
    let ok = unsafe {
        EnumDisplayMonitors(
            HDC::default(),
            None,
            Some(each),
            LPARAM(&mut out as *mut Vec<[f32; 4]> as isize),
        )
    };
    (ok.as_bool() && !out.is_empty()).then_some(out)
}

#[cfg(not(windows))]
pub fn screens() -> Option<Vec<[f32; 4]>> {
    None
}

/// The part of the main screen windows may use (not the taskbar): left,
/// top, right, bottom, in points, for `winstate::first`. Windows only, and
/// asked before the window opens, as `screens` is.
#[cfg(windows)]
pub fn main_screen() -> Option<[f32; 4]> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
    };
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let ok = unsafe {
        GetMonitorInfoW(
            MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY),
            &mut info,
        )
    };
    let r = info.rcWork;
    (ok.as_bool() && r.right > r.left && r.bottom > r.top).then_some([
        r.left as f32,
        r.top as f32,
        r.right as f32,
        r.bottom as f32,
    ])
}

#[cfg(not(windows))]
pub fn main_screen() -> Option<[f32; 4]> {
    None
}

/// Whether a saved file can be shown where it is (Finder, File Explorer, the
/// iPad's share sheet). A browser saves a download itself and doesn't say
/// where, so the web app has nothing to show.
pub fn can_reveal() -> bool {
    !cfg!(target_arch = "wasm32")
}

/// Show a file selected in Finder (macOS) or File Explorer (Windows); on
/// iPad, which has no such thing for an app's files, offer it to share
/// (save to Files, AirDrop, another app); on other systems open its folder.
pub fn reveal_path(p: &Path) {
    #[cfg(target_os = "ios")]
    ios::share_file(p);
    #[cfg(all(target_os = "macos", not(test)))]
    {
        let mut c = std::process::Command::new("open");
        c.arg("-R").arg(p);
        run_detached(c);
    }
    #[cfg(all(windows, not(test)))]
    {
        let p = p.to_path_buf();
        std::thread::spawn(move || select_in_explorer(&p));
    }
    #[cfg(all(any(target_os = "macos", windows), test))]
    let _ = p;
    #[cfg(not(any(
        target_os = "macos",
        target_os = "ios",
        windows,
        target_arch = "wasm32"
    )))]
    if let Some(dir) = p.parent() {
        open_path(dir);
    }
    // the web app has no folder to show the file in: the browser saves it
    // to the person's own downloads
    #[cfg(target_arch = "wasm32")]
    crate::web::save(p);
}

/// Opens the file's folder in File Explorer with the file selected. The
/// shell is asked directly: `explorer /select,` only opened the folder for a
/// path with a `/` in it (the app's own files have one), or one with a space.
#[cfg(all(windows, not(test)))]
fn select_in_explorer(p: &Path) {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::System::Com::{
        CoInitializeEx, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
    };
    use windows::Win32::UI::Shell::{ILCreateFromPathW, ILFree, SHOpenFolderAndSelectItems};
    let wide: Vec<u16> = p
        .as_os_str()
        .encode_wide()
        .map(|c| if c == '/' as u16 { '\\' as u16 } else { c })
        .chain(Some(0))
        .collect();
    let shown = unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let item = ILCreateFromPathW(PCWSTR(wide.as_ptr()));
        let ok = !item.is_null() && SHOpenFolderAndSelectItems(item, None, 0).is_ok();
        if !item.is_null() {
            ILFree(Some(item as *const _));
        }
        ok
    };
    if !shown {
        if let Some(dir) = p.parent() {
            shell_open(dir.as_os_str());
        }
    }
}

/// Windows: the window's title bar goes dark with the app's dark theme
/// (Windows colors it by the system's theme alone, so a dark app on a light
/// Windows had a white bar on top). `system` is the system's theme as last
/// heard: the bar is set again when that changes, since Windows repaints it
/// its own way then.
pub fn dark_title_bar(dark: bool, system: Option<bool>) {
    #[cfg(all(windows, not(test)))]
    {
        use std::sync::atomic::{AtomicU8, Ordering};
        use windows::Win32::Foundation::{BOOL, HWND};
        use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
        static LAST: AtomicU8 = AtomicU8::new(u8::MAX);
        let key = dark as u8 | (system.map_or(2, |s| s as u8) << 1);
        let hwnd = TITLE_WINDOW.load(Ordering::Relaxed);
        if hwnd == 0 || LAST.swap(key, Ordering::Relaxed) == key {
            return;
        }
        let on = BOOL::from(dark);
        // SAFETY: the handle is the app's own window, alive while it runs
        unsafe {
            let _ = DwmSetWindowAttribute(
                HWND(hwnd as _),
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &on as *const BOOL as *const std::ffi::c_void,
                std::mem::size_of::<BOOL>() as u32,
            );
        }
    }
    #[cfg(not(all(windows, not(test))))]
    let _ = (dark, system);
}

#[cfg(all(windows, not(test)))]
static TITLE_WINDOW: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

/// Wake the Mac's input method before the first key. The first key the
/// window's input context ever gets goes past the Korean IME: a "ㅇ" on its
/// own that never joins the next letters ("ㅇㅏㄴ녕"). So the context is
/// handed one letter key here, and the syllable it starts is taken back at
/// once. That leaves IME events for the next frame, which the caller drops
/// (`ImeFix::drop_wake`). False when there is no window with the keyboard
/// yet.
#[cfg(all(target_os = "macos", not(test)))]
pub fn wake_input_method() -> bool {
    use objc::runtime::{Object, BOOL};
    use objc::{class, msg_send, sel, sel_impl};
    // a key event the way the keyboard makes it: one built in AppKit alone
    // (keyEventWithType) does not reach the input method
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGEventCreateKeyboardEvent(
            source: *const std::ffi::c_void,
            key: u16,
            down: bool,
        ) -> *mut std::ffi::c_void;
        fn CFRelease(cf: *const std::ffi::c_void);
    }
    unsafe {
        let app: *mut Object = msg_send![class!(NSApplication), sharedApplication];
        let window: *mut Object = msg_send![app, keyWindow];
        if window.is_null() {
            return false;
        }
        let view: *mut Object = msg_send![window, contentView];
        if view.is_null() {
            return false;
        }
        let context: *mut Object = msg_send![view, inputContext];
        if context.is_null() {
            return false;
        }
        // kVK_ANSI_D
        let cg = CGEventCreateKeyboardEvent(std::ptr::null(), 0x02, true);
        if cg.is_null() {
            return false;
        }
        let event: *mut Object = msg_send![class!(NSEvent), eventWithCGEvent: cg];
        if !event.is_null() {
            let _: BOOL = msg_send![context, handleEvent: event];
            let _: () = msg_send![view, unmarkText];
        }
        CFRelease(cg);
    }
    true
}

#[cfg(any(not(target_os = "macos"), test))]
pub fn wake_input_method() -> bool {
    false
}

/// End the syllable the Mac's input method has open, without typing it:
/// the box it was typed in already shows it (see `ImeFix::ends_syllable`).
/// The window's view drops its marked text first, so the input method
/// finishing the syllable on the way out types nothing either.
#[cfg(all(target_os = "macos", not(test)))]
pub fn end_composition() {
    use objc::runtime::Object;
    use objc::{class, msg_send, sel, sel_impl};
    unsafe {
        let app: *mut Object = msg_send![class!(NSApplication), sharedApplication];
        let window: *mut Object = msg_send![app, keyWindow];
        if window.is_null() {
            return;
        }
        let view: *mut Object = msg_send![window, contentView];
        if view.is_null() {
            return;
        }
        // winit's unmarkText needs the context (it would panic without one)
        let context: *mut Object = msg_send![view, inputContext];
        if context.is_null() {
            return;
        }
        let _: () = msg_send![view, unmarkText];
    }
}

/// Mac only for now: Windows' input method hasn't been tried with this.
#[cfg(any(not(target_os = "macos"), test))]
pub fn end_composition() {}

/// Where the pointer is on the screen, in egui points (`ppp` is egui's
/// pixels per point, `zoom` its zoom factor), or None where that isn't
/// known. While files are dragged in from Finder or File Explorer the window
/// gets no mouse moves, so this is how it knows which part they are over.
#[cfg(all(target_os = "macos", not(test)))]
pub fn pointer_on_screen(_ppp: f32, zoom: f32) -> Option<(f32, f32)> {
    #[repr(C)]
    struct CGPoint {
        x: f64,
        y: f64,
    }
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGEventCreate(source: *const std::ffi::c_void) -> *mut std::ffi::c_void;
        fn CGEventGetLocation(event: *const std::ffi::c_void) -> CGPoint;
        fn CFRelease(cf: *const std::ffi::c_void);
    }
    // in points from the top left of the main screen, as the window's place
    unsafe {
        let e = CGEventCreate(std::ptr::null());
        if e.is_null() {
            return None;
        }
        let p = CGEventGetLocation(e);
        CFRelease(e);
        Some((p.x as f32 / zoom, p.y as f32 / zoom))
    }
}

#[cfg(all(windows, not(test)))]
pub fn pointer_on_screen(ppp: f32, _zoom: f32) -> Option<(f32, f32)> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
    // in pixels, as the window's place
    let mut p = POINT::default();
    unsafe { GetCursorPos(&mut p) }.ok()?;
    Some((p.x as f32 / ppp, p.y as f32 / ppp))
}

#[cfg(any(not(any(target_os = "macos", windows)), test))]
pub fn pointer_on_screen(_ppp: f32, _zoom: f32) -> Option<(f32, f32)> {
    None
}

/// Cmd+Q (Workboard > Quit) was chosen and the app hasn't asked about it yet.
static QUIT_ASKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// True once after Cmd+Q: the app asks before quitting (`ask_before_quit`).
pub fn take_quit_request() -> bool {
    QUIT_ASKED.swap(false, std::sync::atomic::Ordering::Relaxed)
}

/// Asks "Quit Workboard?" in the system's own alert, with `note` (already
/// translated) under it: on macOS a sheet that slides down from the window,
/// on Windows a message box over it. The app keeps drawing
/// meanwhile; true arrives on Quit, false on Cancel.
#[cfg(any(target_os = "macos", windows))]
pub fn ask_quit(
    frame: &eframe::Frame,
    ctx: &egui::Context,
    note: &str,
) -> std::sync::mpsc::Receiver<bool> {
    use crate::i18n::tr;
    let (tx, rx) = std::sync::mpsc::channel();
    let quit = tr("Quit").to_string();
    let answer = rfd::AsyncMessageDialog::new()
        .set_level(rfd::MessageLevel::Warning)
        .set_title(tr("Quit Workboard?"))
        .set_description(note)
        .set_buttons(rfd::MessageButtons::OkCancelCustom(
            quit.clone(),
            tr("Cancel").to_string(),
        ))
        .set_parent(frame)
        .show();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let _ = tx.send(quit_chosen(&block_on(answer), &quit));
        ctx.request_repaint();
    });
    rx
}

/// Whether the "Quit Workboard?" alert was answered with its Quit button
/// (named `quit`). macOS names the button as asked and answers with that
/// name. Windows' message box can't rename its buttons: it shows OK and
/// Cancel and answers Ok, which the app took for Cancel, so the close
/// button never closed it.
#[cfg(any(target_os = "macos", windows, test))]
fn quit_chosen(answer: &rfd::MessageDialogResult, quit: &str) -> bool {
    match answer {
        rfd::MessageDialogResult::Custom(b) => b == quit,
        rfd::MessageDialogResult::Ok | rfd::MessageDialogResult::Yes => true,
        _ => false,
    }
}

/// Elsewhere there is no alert, and the app quits.
#[cfg(not(any(target_os = "macos", windows)))]
pub fn ask_quit(_: &eframe::Frame, _: &egui::Context, _: &str) -> std::sync::mpsc::Receiver<bool> {
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = tx.send(true);
    rx
}

/// Waits on this thread for a future to finish.
#[cfg(any(target_os = "macos", windows))]
fn block_on<F: std::future::Future>(fut: F) -> F::Output {
    struct Unpark(std::thread::Thread);
    impl std::task::Wake for Unpark {
        fn wake(self: std::sync::Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = std::sync::Arc::new(Unpark(std::thread::current())).into();
    let mut cx = std::task::Context::from_waker(&waker);
    let mut fut = std::pin::pin!(fut);
    loop {
        if let std::task::Poll::Ready(v) = fut.as_mut().poll(&mut cx) {
            return v;
        }
        std::thread::park();
    }
}

/// Point the Mac's Quit menu item (Cmd+Q) at the app, so it can ask first;
/// it quits at once otherwise, without a window close the app could stop.
/// Called every frame; done once, after winit has made the menu. A quit from
/// the Dock, logging out or an update (Sparkle) still quits at once.
#[cfg(all(target_os = "macos", not(test)))]
pub fn route_quit_menu(ctx: &egui::Context) {
    use objc::declare::ClassDecl;
    use objc::runtime::{Class, Object, Sel};
    use objc::{class, msg_send, sel, sel_impl};
    use std::sync::OnceLock;

    static WAKE: OnceLock<egui::Context> = OnceLock::new();
    thread_local! {
        static DONE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    if DONE.with(|d| d.get()) {
        return;
    }

    extern "C" fn quit(_this: &Object, _cmd: Sel, _sender: *mut Object) {
        QUIT_ASKED.store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(ctx) = WAKE.get() {
            ctx.request_repaint();
        }
    }

    unsafe {
        let app: *mut Object = msg_send![class!(NSApplication), sharedApplication];
        let menu: *mut Object = msg_send![app, mainMenu];
        if menu.is_null() {
            return;
        }
        let app_item: *mut Object = msg_send![menu, itemAtIndex: 0isize];
        if app_item.is_null() {
            return;
        }
        let sub: *mut Object = msg_send![app_item, submenu];
        if sub.is_null() {
            return;
        }
        let n: isize = msg_send![sub, numberOfItems];
        let mut quit_item: *mut Object = std::ptr::null_mut();
        for i in 0..n {
            let item: *mut Object = msg_send![sub, itemAtIndex: i];
            let action: Sel = msg_send![item, action];
            if action == sel!(terminate:) {
                quit_item = item;
                break;
            }
        }
        if quit_item.is_null() {
            return;
        }
        let cls = match Class::get("WorkboardQuitTarget") {
            Some(c) => c,
            None => {
                let Some(mut decl) = ClassDecl::new("WorkboardQuitTarget", class!(NSObject)) else {
                    return;
                };
                decl.add_method(
                    sel!(askToQuit:),
                    quit as extern "C" fn(&Object, Sel, *mut Object),
                );
                decl.register()
            }
        };
        let _ = WAKE.set(ctx.clone());
        // kept for good: a menu item doesn't keep its target alive
        let target: *mut Object = msg_send![cls, new];
        let _: () = msg_send![quit_item, setTarget: target];
        let _: () = msg_send![quit_item, setAction: sel!(askToQuit:)];
    }
    DONE.with(|d| d.set(true));
}

#[cfg(any(not(target_os = "macos"), test))]
pub fn route_quit_menu(_ctx: &egui::Context) {}

/// A color picture of one emoji (`text` is one emoji, perhaps several
/// characters), about `px` pixels tall, cut to what it covers. Drawn by the
/// system's emoji font, so it looks like emoji elsewhere on the computer.
/// `None` where the system gives no color emoji (macOS and iPad do, with
/// the same CoreText code, and Windows with Direct2D), and for an emoji the
/// system's font has no color picture of.
pub fn render_emoji(text: &str, px: u32) -> Option<egui::ColorImage> {
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    {
        mac_emoji::render(text, px)
    }
    #[cfg(windows)]
    {
        win_emoji::render(text, px)
    }
    // the web app: the browser's own emoji, drawn into a canvas
    #[cfg(target_arch = "wasm32")]
    {
        let (buf, w, h) = crate::web::draw_emoji(text, px)?;
        crop_picture(&buf, w, h)
    }
    #[cfg(not(any(
        target_os = "macos",
        target_os = "ios",
        windows,
        target_arch = "wasm32"
    )))]
    {
        let _ = (text, px);
        None
    }
}

/// The part of an RGBA picture (rows from the top, colors already multiplied
/// by their alpha) that is not see-through.
#[cfg(any(
    target_os = "macos",
    target_os = "ios",
    windows,
    target_arch = "wasm32"
))]
fn crop_picture(buf: &[u8], w: usize, h: usize) -> Option<egui::ColorImage> {
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for y in 0..h {
        for x in 0..w {
            if buf[(y * w + x) * 4 + 3] > 0 {
                x0 = x0.min(x);
                x1 = x1.max(x + 1);
                y0 = y0.min(y);
                y1 = y1.max(y + 1);
            }
        }
    }
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let mut out = Vec::with_capacity((x1 - x0) * (y1 - y0) * 4);
    for y in y0..y1 {
        out.extend_from_slice(&buf[(y * w + x0) * 4..(y * w + x1) * 4]);
    }
    Some(egui::ColorImage::from_rgba_premultiplied(
        [x1 - x0, y1 - y0],
        &out,
    ))
}

/// Windows: the emoji drawn by Segoe UI Emoji with DirectWrite and Direct2D
/// into a picture in memory (no graphics card needed).
#[cfg(windows)]
mod win_emoji {
    use windows::core::w;
    use windows::Win32::Graphics::Direct2D::Common::{
        D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_POINT_2F,
    };
    use windows::Win32::Graphics::Direct2D::{
        D2D1CreateFactory, ID2D1Factory, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
        D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_RENDER_TARGET_PROPERTIES,
        D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
    };
    use windows::Win32::Graphics::DirectWrite::{
        DWriteCreateFactory, IDWriteFactory, DWRITE_FACTORY_TYPE_SHARED,
        DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_TEXT_METRICS,
    };
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
    use windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
        WICBitmapCacheOnLoad,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
    };

    /// What every picture is made with, made once per thread.
    struct Tools {
        d2d: ID2D1Factory,
        dwrite: IDWriteFactory,
        wic: IWICImagingFactory,
    }

    fn tools() -> windows::core::Result<Tools> {
        unsafe {
            // the window's thread has this already; a test's thread has not
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            Ok(Tools {
                d2d: D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?,
                dwrite: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?,
                wic: CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?,
            })
        }
    }

    thread_local! {
        static TOOLS: Option<Tools> = tools().ok();
    }

    pub(super) fn render(text: &str, px: u32) -> Option<egui::ColorImage> {
        if text.is_empty() || px == 0 || px > 512 {
            return None;
        }
        TOOLS.with(|t| draw(t.as_ref()?, text, px).ok().flatten())
    }

    fn draw(t: &Tools, text: &str, px: u32) -> windows::core::Result<Option<egui::ColorImage>> {
        unsafe {
            let format = t.dwrite.CreateTextFormat(
                w!("Segoe UI Emoji"),
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                px as f32,
                w!("en-us"),
            )?;
            let utf16: Vec<u16> = text.encode_utf16().collect();
            let layout = t.dwrite.CreateTextLayout(&utf16, &format, 4096.0, 4096.0)?;
            let mut m = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut m)?;
            // room around the line, then cut to what the emoji covers
            let pad = (px / 4).max(2) as usize;
            let w = m.width.ceil() as usize + pad * 2;
            let h = m.height.ceil() as usize + pad * 2;
            if w > 4096 || h > 4096 {
                return Ok(None);
            }
            let bitmap = t.wic.CreateBitmap(
                w as u32,
                h as u32,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapCacheOnLoad,
            )?;
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                // one unit of the layout is one pixel, whatever the screen's scale
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            };
            let target = t.d2d.CreateWicBitmapRenderTarget(&bitmap, &props)?;
            // the color of a glyph with no colors of its own (see below)
            let black = D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 1.0,
            };
            let brush = target.CreateSolidColorBrush(&black, None)?;
            target.BeginDraw();
            target.Clear(Some(&D2D1_COLOR_F::default()));
            // not ClearType: its colored edges make no sense on a see-through picture
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            target.DrawTextLayout(
                D2D_POINT_2F {
                    x: pad as f32,
                    y: pad as f32,
                },
                &layout,
                &brush,
                D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
            );
            target.EndDraw(None, None)?;
            let mut buf = vec![0u8; w * h * 4];
            bitmap.CopyPixels(std::ptr::null(), (w * 4) as u32, &mut buf)?;
            Ok(colored(&mut buf)
                .then(|| super::crop_picture(&buf, w, h))
                .flatten())
        }
    }

    /// Turns blue-green-red pixels into red-green-blue ones, and says whether
    /// any of them has a color. An emoji the font has no color picture of (a
    /// country's flag, an emoji newer than this Windows) comes out as plain
    /// black letters or an empty box: the text's own glyph is better then,
    /// since it takes the text's color and shows on a dark background.
    fn colored(buf: &mut [u8]) -> bool {
        let mut any = false;
        for p in buf.chunks_exact_mut(4) {
            p.swap(0, 2);
            any |= p[0] > 24 || p[1] > 24 || p[2] > 24;
        }
        any
    }
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
mod mac_emoji {
    use std::ffi::c_void;

    type Ref = *const c_void;

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFTypeDictionaryKeyCallBacks: u8;
        static kCFTypeDictionaryValueCallBacks: u8;
        fn CFStringCreateWithBytes(
            alloc: Ref,
            bytes: *const u8,
            len: isize,
            encoding: u32,
            external: u8,
        ) -> Ref;
        fn CFDictionaryCreate(
            alloc: Ref,
            keys: *const Ref,
            values: *const Ref,
            n: isize,
            key_cb: *const u8,
            value_cb: *const u8,
        ) -> Ref;
        fn CFAttributedStringCreate(alloc: Ref, s: Ref, attrs: Ref) -> Ref;
        fn CFRelease(r: Ref);
    }

    #[link(name = "CoreText", kind = "framework")]
    unsafe extern "C" {
        static kCTFontAttributeName: Ref;
        fn CTFontCreateWithName(name: Ref, size: f64, matrix: *const c_void) -> Ref;
        fn CTLineCreateWithAttributedString(s: Ref) -> Ref;
        fn CTLineGetTypographicBounds(
            line: Ref,
            ascent: *mut f64,
            descent: *mut f64,
            leading: *mut f64,
        ) -> f64;
        fn CTLineDraw(line: Ref, ctx: Ref);
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGColorSpaceCreateDeviceRGB() -> Ref;
        fn CGColorSpaceRelease(cs: Ref);
        fn CGBitmapContextCreate(
            data: *mut c_void,
            w: usize,
            h: usize,
            bits: usize,
            row_bytes: usize,
            cs: Ref,
            info: u32,
        ) -> Ref;
        fn CGContextRelease(c: Ref);
        fn CGContextSetTextPosition(c: Ref, x: f64, y: f64);
    }

    fn cf_string(s: &str) -> Ref {
        const UTF8: u32 = 0x0800_0100;
        unsafe { CFStringCreateWithBytes(std::ptr::null(), s.as_ptr(), s.len() as isize, UTF8, 0) }
    }

    pub(super) fn render(text: &str, px: u32) -> Option<egui::ColorImage> {
        if text.is_empty() || px == 0 || px > 512 {
            return None;
        }
        unsafe {
            let name = cf_string("AppleColorEmoji");
            let font = CTFontCreateWithName(name, px as f64, std::ptr::null());
            CFRelease(name);
            if font.is_null() {
                return None;
            }
            let keys = [kCTFontAttributeName];
            let values = [font];
            let attrs = CFDictionaryCreate(
                std::ptr::null(),
                keys.as_ptr(),
                values.as_ptr(),
                1,
                &kCFTypeDictionaryKeyCallBacks,
                &kCFTypeDictionaryValueCallBacks,
            );
            let s = cf_string(text);
            let astr = CFAttributedStringCreate(std::ptr::null(), s, attrs);
            CFRelease(s);
            CFRelease(attrs);
            CFRelease(font);
            let line = CTLineCreateWithAttributedString(astr);
            CFRelease(astr);
            if line.is_null() {
                return None;
            }
            let (mut ascent, mut descent, mut leading) = (0.0, 0.0, 0.0);
            let width = CTLineGetTypographicBounds(line, &mut ascent, &mut descent, &mut leading);
            // room around the line, then cut to what the emoji covers
            let pad = (px / 4).max(2) as usize;
            let w = width.ceil() as usize + pad * 2;
            let h = (ascent + descent).ceil() as usize + pad * 2;
            if w == 0 || h == 0 || w > 4096 || h > 4096 {
                CFRelease(line);
                return None;
            }
            let mut buf = vec![0u8; w * h * 4];
            let cs = CGColorSpaceCreateDeviceRGB();
            const PREMULTIPLIED_LAST: u32 = 1;
            let cg = CGBitmapContextCreate(
                buf.as_mut_ptr() as *mut c_void,
                w,
                h,
                8,
                w * 4,
                cs,
                PREMULTIPLIED_LAST,
            );
            CGColorSpaceRelease(cs);
            if cg.is_null() {
                CFRelease(line);
                return None;
            }
            CGContextSetTextPosition(cg, pad as f64, pad as f64 + descent);
            CTLineDraw(line, cg);
            CGContextRelease(cg);
            CFRelease(line);
            super::crop_picture(&buf, w, h)
        }
    }
}

/// iPad: how many egui points at the bottom of the window the on-screen
/// keyboard (or a hardware keyboard's shortcut bar) covers, so the app lays
/// itself out above it. 0 elsewhere, and for a floating keyboard.
pub fn keyboard_cover(ctx: &egui::Context, native_ppp: f32) -> f32 {
    #[cfg(target_os = "ios")]
    {
        ios::follow_rotation();
        ios::keyboard_cover(ctx) * native_ppp / ctx.pixels_per_point()
    }
    #[cfg(all(not(target_os = "ios"), test))]
    {
        let _ = (ctx, native_ppp);
        FAKE_KEYBOARD.with(|k| k.get())
    }
    #[cfg(all(not(target_os = "ios"), not(test)))]
    {
        let _ = (ctx, native_ppp);
        0.0
    }
}

#[cfg(test)]
thread_local! {
    static FAKE_KEYBOARD: std::cell::Cell<f32> = const { std::cell::Cell::new(0.0) };
}

/// iPad: how soon the input hook needs another frame for the keyboard
/// (it comes back a moment after the iPad turns). None elsewhere.
pub fn keyboard_wake_in() -> Option<std::time::Duration> {
    #[cfg(target_os = "ios")]
    return ios::wake_in();
    #[cfg(not(target_os = "ios"))]
    None
}

/// Tests: an iPad keyboard covering this many points (0: none).
#[cfg(test)]
pub fn fake_keyboard(cover: f32) {
    FAKE_KEYBOARD.with(|k| k.set(cover));
}

/// iPad: the font files of the system font and of Apple SD Gothic Neo
/// (Korean), as iOS keeps them somewhere else than macOS. Empty elsewhere.
pub fn ios_font_files() -> Vec<String> {
    #[cfg(target_os = "ios")]
    {
        ios::font_files()
    }
    #[cfg(not(target_os = "ios"))]
    {
        Vec::new()
    }
}

/// The folder the app shares with its notification extension, where the
/// extension finds members' photos (`App::share_profile_photos`).
/// iPad: the app group group.<bundle id>. Mac: the group Info.plist names
/// under WBAppGroup (scripts/bundle.sh, K6599UJ4KM.local.workboard.app), so
/// only the installed app has one, not `cargo run` or the tests. None
/// elsewhere, and in a build signed without the group.
pub fn shared_folder() -> Option<std::path::PathBuf> {
    #[cfg(target_os = "ios")]
    {
        ios::shared_folder()
    }
    #[cfg(all(target_os = "macos", not(test)))]
    {
        mac_shared_folder()
    }
    #[cfg(not(any(target_os = "ios", all(target_os = "macos", not(test)))))]
    {
        None
    }
}

#[cfg(all(target_os = "macos", not(test)))]
fn mac_shared_folder() -> Option<std::path::PathBuf> {
    use objc::runtime::Object;
    use objc::{class, msg_send, sel, sel_impl};
    let text = |s: *mut Object| -> Option<String> {
        if s.is_null() {
            return None;
        }
        // SAFETY: an NSString's UTF-8 copy, alive while `s` is
        let p: *const std::os::raw::c_char = unsafe { msg_send![s, UTF8String] };
        (!p.is_null()).then(|| {
            unsafe { std::ffi::CStr::from_ptr(p) }
                .to_string_lossy()
                .into_owned()
        })
    };
    // SAFETY: NSBundle and NSFileManager, read only
    unsafe {
        let bundle: *mut Object = msg_send![class!(NSBundle), mainBundle];
        if bundle.is_null() {
            return None;
        }
        let key: *mut Object =
            msg_send![class!(NSString), stringWithUTF8String: c"WBAppGroup".as_ptr()];
        let group: *mut Object = msg_send![bundle, objectForInfoDictionaryKey: key];
        let group = text(group)?;
        let fm: *mut Object = msg_send![class!(NSFileManager), defaultManager];
        let id = std::ffi::CString::new(group).ok()?;
        let id: *mut Object = msg_send![class!(NSString), stringWithUTF8String: id.as_ptr()];
        let url: *mut Object = msg_send![fm, containerURLForSecurityApplicationGroupIdentifier: id];
        if url.is_null() {
            return None;
        }
        text(msg_send![url, path]).map(std::path::PathBuf::from)
    }
}

/// iPad: iOS 27 ends an app at start unless it shows its window in a
/// UIScene, which winit 0.30 doesn't do. Info.plist names a scene delegate
/// (`WBSceneDelegate`, declared here before the event loop starts); the
/// window winit made is put in the scene once both exist. Does nothing
/// elsewhere.
pub fn adopt_scenes() {
    #[cfg(target_os = "ios")]
    ios::adopt_scenes();
}

/// iPad: hang up the server connections while the app is in the
/// background (wb_net::set_away), where iOS soon stops it and it tells
/// nothing itself, so the team server pushes its notifications instead;
/// they come back by themselves with the app. Does nothing elsewhere.
pub fn follow_background() {
    #[cfg(target_os = "ios")]
    ios::follow_background();
}

/// iPad: the short sound for news while the app is in front (the
/// system's message tone), as the Mac plays Glass.
#[cfg(target_os = "ios")]
pub fn play_alert_sound() {
    #[link(name = "AudioToolbox", kind = "framework")]
    extern "C" {
        fn AudioServicesPlaySystemSound(id: u32);
    }
    // SAFETY: a plain AudioToolbox call; 1007 is the system's tri-tone
    unsafe { AudioServicesPlaySystemSound(1007) }
}

/// iPad: a web page's bytes through iOS's URLSession (the Mac and Windows
/// use curl, which iOS doesn't have), waiting at most 7 seconds. Blocks:
/// for a thread of its own.
#[cfg(target_os = "ios")]
pub fn http_get(url: &str, agent: &str) -> Option<Vec<u8>> {
    ios::http_get(url, agent)
}

/// iPad: files copied in another app (Copy in Files) on the clipboard, as
/// copies of the app's own, for `media::pasteboard`.
#[cfg(target_os = "ios")]
pub fn pasteboard_files() -> Vec<PathBuf> {
    ios::pasteboard_files()
}

/// What a picker is asked for (`App::pick`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PickKind {
    /// files to send, any kind, several (on iPad: from Photos or Files)
    Files,
    /// one picture (a profile photo, the bot's icon)
    Picture,
    /// one .zip (a Slack export)
    Zip,
}

/// iPad: open the system's picker, whose choice comes later from
/// `take_picked` (iOS pickers don't block). False elsewhere, where the
/// pickers in media.rs block and answer at once.
pub fn start_pick(kind: PickKind) -> bool {
    #[cfg(target_os = "ios")]
    {
        ios::start_pick(kind);
        true
    }
    #[cfg(all(target_arch = "wasm32", not(test)))]
    {
        crate::web::files::start_pick(kind);
        true
    }
    #[cfg(not(any(target_os = "ios", all(target_arch = "wasm32", not(test)))))]
    {
        let _ = kind;
        false
    }
}

/// iPad: what the picker `start_pick` opened gave, once it has closed
/// (empty when cancelled). None while it's open, and always elsewhere.
pub fn take_picked() -> Option<Vec<PathBuf>> {
    #[cfg(test)]
    return FAKE_PICKED.with(|p| p.borrow_mut().take());
    #[cfg(all(target_os = "ios", not(test)))]
    return ios::take_picked();
    #[cfg(all(target_arch = "wasm32", not(test)))]
    return crate::web::files::take_picked();
    #[cfg(not(any(target_os = "ios", target_arch = "wasm32", test)))]
    None
}

#[cfg(test)]
thread_local! {
    static FAKE_PICKED: std::cell::RefCell<Option<Vec<PathBuf>>> = const { std::cell::RefCell::new(None) };
}

/// Tests: an iPad picker closing with these files.
#[cfg(test)]
pub fn fake_picked(paths: Vec<PathBuf>) {
    FAKE_PICKED.with(|p| *p.borrow_mut() = Some(paths));
}

/// iPad: files dragged in from another app (Files, Photos, Safari beside
/// the app). winit has no drop target on iOS, so `ios` puts a
/// UIDropInteraction on its view and tells what happens here; the next
/// frame gets it as egui's hovered and dropped files, the way winit hands
/// over files dragged from Finder on the Mac (`take_drags`).
#[cfg(any(target_os = "ios", test))]
#[derive(Default)]
struct DragIn {
    /// a drag over the window: how many items, and where (UIKit points)
    over: Option<(usize, egui::Pos2)>,
    /// the drag left the window without a drop
    left: bool,
    /// drops whose files have arrived, each with where it was let go
    drops: Vec<(Vec<PathBuf>, egui::Pos2)>,
}

#[cfg(all(target_os = "ios", not(test)))]
static DRAG_IN: std::sync::Mutex<DragIn> = std::sync::Mutex::new(DragIn {
    over: None,
    left: false,
    drops: Vec::new(),
});

#[cfg(test)]
thread_local! {
    static DRAG_IN: std::cell::RefCell<DragIn> = std::cell::RefCell::new(DragIn::default());
}

#[cfg(any(target_os = "ios", test))]
fn with_drag_in<R>(f: impl FnOnce(&mut DragIn) -> R) -> R {
    #[cfg(test)]
    return DRAG_IN.with(|d| f(&mut d.borrow_mut()));
    #[cfg(not(test))]
    return f(&mut DRAG_IN.lock().unwrap());
}

/// A drag from another app is over the window with `items` things, at
/// `at` (UIKit points from the window's top left). Tests call it as iOS
/// does.
#[cfg(any(target_os = "ios", test))]
pub fn drag_over(items: usize, at: (f32, f32)) {
    with_drag_in(|d| {
        d.over = Some((items, egui::pos2(at.0, at.1)));
        d.left = false;
    });
}

/// The drag went away (out of the window, or cancelled), or was let go
/// (its files come later by `drag_dropped`).
#[cfg(any(target_os = "ios", test))]
pub fn drag_ended(dropped: bool) {
    with_drag_in(|d| {
        d.left = d.over.take().is_some() && !dropped;
    });
}

/// The files of a drop, copied into the app, and where it was let go.
#[cfg(any(target_os = "ios", test))]
pub fn drag_dropped(paths: Vec<PathBuf>, at: (f32, f32)) {
    if paths.is_empty() {
        return;
    }
    with_drag_in(|d| d.drops.push((paths, egui::pos2(at.0, at.1))));
}

/// Before egui sees a frame: a drag from another app as egui's hovered
/// files (with the pointer where the finger is, as `drag_pointer` reads
/// it), or its files as dropped ones. `scale` is egui points per UIKit
/// point. Nothing elsewhere: winit does it on the Mac and Windows.
pub fn take_drags(raw: &mut egui::RawInput, scale: f32) {
    #[cfg(any(target_os = "ios", test))]
    with_drag_in(|d| {
        for (paths, at) in d.drops.drain(..) {
            raw.events.push(egui::Event::PointerMoved(at * scale));
            raw.dropped_files.extend(paths.into_iter().map(|p| {
                egui::DroppedFile {
                    name: p
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    path: Some(p),
                    ..Default::default()
                }
            }));
        }
        if let Some((n, at)) = d.over {
            raw.events.push(egui::Event::PointerMoved(at * scale));
            raw.hovered_files = vec![egui::HoveredFile::default(); n.max(1)];
        } else if std::mem::take(&mut d.left) {
            raw.events.push(egui::Event::PointerGone);
        }
    });
    #[cfg(not(any(target_os = "ios", test)))]
    let _ = (raw, scale);
}

/// What a screen reader (VoiceOver) is told about one control on iPad,
/// made from egui's accessibility tree (`a11y_items`).
#[cfg(any(target_os = "ios", test))]
#[derive(Clone, Debug, PartialEq)]
pub struct A11yItem {
    /// egui's accessibility node, for activating it
    pub node: u64,
    pub label: String,
    /// a text box's text, a slider's number
    pub value: Option<String>,
    pub kind: A11yKind,
    /// a chosen tab, a ticked box
    pub selected: bool,
    pub disabled: bool,
    /// where it is, in egui points
    pub rect: egui::Rect,
}

#[cfg(any(target_os = "ios", test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum A11yKind {
    Button,
    Link,
    TextField,
    Header,
    Image,
    Text,
    Adjustable,
}

#[cfg(any(target_os = "ios", test))]
impl A11yKind {
    /// Activating it focuses it (a text box, which then takes the iPad's
    /// keyboard) rather than clicking it.
    pub fn focuses(self) -> bool {
        self == A11yKind::TextField
    }
}

/// The controls a screen reader reads, in egui's order (the order they
/// were made in, depth first from the window, which follows the layout:
/// the sidebar, then the page, then what is over it). Only what has words
/// and is at least partly inside `visible` (the window, in egui points);
/// boxes that only group others are left out, their contents not.
#[cfg(any(target_os = "ios", test))]
pub fn a11y_items(update: &egui::accesskit::TreeUpdate, visible: egui::Rect) -> Vec<A11yItem> {
    use egui::accesskit::{Role, Toggled};
    let nodes: std::collections::HashMap<_, _> =
        update.nodes.iter().map(|(id, n)| (*id, n)).collect();
    let Some(root) = update.tree.as_ref().map(|t| t.root) else {
        return vec![];
    };
    let mut out = vec![];
    let mut stack = vec![root];
    while let Some(id) = stack.pop() {
        let Some(n) = nodes.get(&id) else { continue };
        stack.extend(n.children().iter().rev().copied());
        let kind = match n.role() {
            Role::Button
            | Role::CheckBox
            | Role::RadioButton
            | Role::ComboBox
            | Role::ColorWell => A11yKind::Button,
            Role::Link => A11yKind::Link,
            Role::TextInput | Role::MultilineTextInput | Role::SearchInput => A11yKind::TextField,
            Role::Heading => A11yKind::Header,
            Role::Image => A11yKind::Image,
            Role::Slider | Role::SpinButton => A11yKind::Adjustable,
            Role::Label | Role::ProgressIndicator => A11yKind::Text,
            // a click-sensing row with words of its own reads as a button
            Role::Unknown if n.supports_action(egui::accesskit::Action::Click) => A11yKind::Button,
            _ => continue,
        };
        let Some(b) = n.bounds() else { continue };
        let rect = egui::Rect::from_min_max(
            egui::pos2(b.x0 as f32, b.y0 as f32),
            egui::pos2(b.x1 as f32, b.y1 as f32),
        );
        if !rect.intersects(visible) || rect.area() <= 0.0 {
            continue;
        }
        let text = |s: Option<&str>| s.map(str::trim).filter(|s| !s.is_empty()).map(String::from);
        let (label, value) = match kind {
            // a label's words are its value in egui
            A11yKind::Text => (text(n.label()).or(text(n.value())), None),
            A11yKind::TextField => (text(n.label()).or(text(n.placeholder())), text(n.value())),
            A11yKind::Adjustable => (
                text(n.label()),
                text(n.value()).or(n.numeric_value().map(|v| format!("{v}"))),
            ),
            _ => (text(n.label()).or(text(n.value())), None),
        };
        // a text box with no name is still a place to type
        let Some(label) = label.or_else(|| kind.focuses().then(String::new)) else {
            continue;
        };
        out.push(A11yItem {
            node: id.0,
            label,
            value,
            kind,
            selected: n.toggled() == Some(Toggled::True),
            disabled: n.is_disabled(),
            rect,
        });
    }
    out
}

/// What VoiceOver asked of the app since the last frame: activate (click,
/// or focus a text box) or scroll at a control.
#[cfg(any(target_os = "ios", test))]
#[derive(Clone, Copy, Debug)]
pub enum A11yAsk {
    Activate {
        node: u64,
        focus: bool,
    },
    /// a page (three fingers) at this point, in egui points
    Scroll {
        at: egui::Pos2,
        by: egui::Vec2,
    },
}

#[cfg(all(target_os = "ios", not(test)))]
static A11Y_ASKED: std::sync::Mutex<Vec<A11yAsk>> = std::sync::Mutex::new(Vec::new());

#[cfg(test)]
thread_local! {
    static A11Y_ASKED: std::cell::RefCell<Vec<A11yAsk>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// VoiceOver asked for this (a double-tap on a control, a three-finger
/// swipe); the next frame does it. Tests call it as the iPad does.
#[cfg(any(target_os = "ios", test))]
pub fn a11y_ask(ask: A11yAsk) {
    #[cfg(test)]
    A11Y_ASKED.with(|a| a.borrow_mut().push(ask));
    #[cfg(not(test))]
    A11Y_ASKED.lock().unwrap().push(ask);
}

/// Before egui sees a frame: what VoiceOver asked for, as the AccessKit
/// actions egui takes from the Mac's screen reader (a click, or focus for
/// a text box) and as a mouse wheel. Nothing elsewhere, where AccessKit
/// itself sends them.
pub fn take_a11y(raw: &mut egui::RawInput) {
    #[cfg(any(target_os = "ios", test))]
    {
        #[cfg(test)]
        let asked = A11Y_ASKED.with(|a| std::mem::take(&mut *a.borrow_mut()));
        #[cfg(not(test))]
        let asked = std::mem::take(&mut *A11Y_ASKED.lock().unwrap());
        for ask in asked {
            match ask {
                A11yAsk::Activate { node, focus } => {
                    use egui::accesskit::{Action, ActionRequest, NodeId};
                    raw.events
                        .push(egui::Event::AccessKitActionRequest(ActionRequest {
                            action: if focus { Action::Focus } else { Action::Click },
                            target: NodeId(node),
                            data: None,
                        }));
                }
                A11yAsk::Scroll { at, by } => {
                    raw.events.push(egui::Event::PointerMoved(at));
                    raw.events.push(egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: by,
                        modifiers: Default::default(),
                    });
                }
            }
        }
    }
    #[cfg(not(any(target_os = "ios", test)))]
    let _ = raw;
}

/// iPad: once a screen reader (VoiceOver, Switch Control, Voice Control)
/// or another app reading the screen is on, egui makes its accessibility
/// tree each frame and `ios` shows it to iOS as accessibility elements.
/// AccessKit, which does this on the Mac, has nothing for iOS. Nothing
/// elsewhere.
pub fn follow_screen_reader(ctx: &egui::Context, native_ppp: f32) {
    #[cfg(target_os = "ios")]
    ios::follow_screen_reader(ctx, native_ppp);
    #[cfg(not(target_os = "ios"))]
    let _ = (ctx, native_ppp);
}

/// Whether a huddle is on (huddle.rs sets it every frame). On iPad the
/// app then stays connected in the background, as a call does on the Mac
/// when its window is hidden: iOS keeps it running for the call's sound
/// (Info.plist `UIBackgroundModes` audio).
static IN_CALL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_in_call(on: bool) {
    IN_CALL.store(on, std::sync::atomic::Ordering::SeqCst);
}

#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
fn in_call() -> bool {
    IN_CALL.load(std::sync::atomic::Ordering::SeqCst)
}

/// The app's window: for `adopt_scenes` on iPad, and on the Mac so a
/// resize doesn't stretch the picture (`mac_window`).
pub fn attach_window(cc: &eframe::CreationContext<'_>) {
    #[cfg(target_os = "ios")]
    ios::attach_window(cc);
    #[cfg(target_os = "macos")]
    mac_window::keep_frame_unstretched(cc);
    #[cfg(all(windows, not(test)))]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if let Ok(h) = cc.window_handle() {
            if let RawWindowHandle::Win32(w) = h.as_raw() {
                TITLE_WINDOW.store(w.hwnd.get(), std::sync::atomic::Ordering::Relaxed);
            }
        }
    }
    #[cfg(not(any(target_os = "ios", target_os = "macos", all(windows, not(test)))))]
    let _ = cc;
}

// objc 0.2's macros check a cfg this crate doesn't declare
#[cfg(target_os = "macos")]
#[allow(unexpected_cfgs)]
mod mac_window {
    use objc::runtime::Object;
    use objc::{class, msg_send, sel, sel_impl};

    /// Making the window bigger or smaller (double-clicking the header,
    /// Maximized) used to stretch the last picture over the 0.2 s macOS
    /// takes to move the frame, so text grew and then snapped back. Two
    /// things stop it: the window jumps to its new size at once, and until
    /// the next picture is drawn the old one stays at its own size in the
    /// top-left corner instead of being scaled to the new frame.
    pub fn keep_frame_unstretched(cc: &eframe::CreationContext<'_>) {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let Ok(handle) = cc.window_handle() else {
            return;
        };
        let RawWindowHandle::AppKit(h) = handle.as_raw() else {
            return;
        };
        let view = h.ns_view.as_ptr() as *mut Object;
        // SAFETY: the handle's view is winit's NSView, alive as long as the
        // app runs; the rest are plain Foundation calls on the main thread
        unsafe {
            // NSViewLayerContentsPlacementTopLeft
            let _: () = msg_send![view, setLayerContentsPlacement: 11isize];
            // NSWindow's resize animation length, for this app only
            let key: *mut Object = msg_send![class!(NSString),
                stringWithUTF8String: c"NSWindowResizeTime".as_ptr()];
            let time: *mut Object = msg_send![class!(NSNumber), numberWithDouble: 0.001f64];
            let dict: *mut Object =
                msg_send![class!(NSDictionary), dictionaryWithObject: time forKey: key];
            let defaults: *mut Object = msg_send![class!(NSUserDefaults), standardUserDefaults];
            let _: () = msg_send![defaults, registerDefaults: dict];
        }
    }
}

// objc 0.2's macros check a cfg this crate doesn't declare
#[cfg(target_os = "ios")]
#[allow(unexpected_cfgs)]
mod ios {
    use block::ConcreteBlock;
    use objc::runtime::Object;
    use objc::{class, msg_send, sel, sel_impl};
    use std::ptr::null_mut;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::{Once, OnceLock};

    use objc::declare::ClassDecl;
    use objc::runtime::{Protocol, Sel};
    use std::sync::atomic::AtomicPtr;

    /// The window winit made and the scene iOS made, as they come.
    static WINDOW: AtomicPtr<Object> = AtomicPtr::new(null_mut());
    static SCENE: AtomicPtr<Object> = AtomicPtr::new(null_mut());
    static DELEGATE: AtomicPtr<Object> = AtomicPtr::new(null_mut());

    #[link(name = "CoreText", kind = "framework")]
    extern "C" {
        static kCTFontURLAttribute: *const std::ffi::c_void;
        fn CTFontCopyAttribute(
            font: *const std::ffi::c_void,
            attribute: *const std::ffi::c_void,
        ) -> *mut Object;
    }

    /// Where the font a UIFont comes from is kept (UIFont is a CTFont).
    unsafe fn font_file(font: *mut Object) -> Option<String> {
        if font.is_null() {
            return None;
        }
        let url = CTFontCopyAttribute(font as *const _, kCTFontURLAttribute);
        if url.is_null() {
            return None;
        }
        let path: *mut Object = msg_send![url, path];
        let utf8: *const std::os::raw::c_char = if path.is_null() {
            std::ptr::null()
        } else {
            msg_send![path, UTF8String]
        };
        let out = (!utf8.is_null()).then(|| {
            std::ffi::CStr::from_ptr(utf8)
                .to_string_lossy()
                .into_owned()
        });
        let _: () = msg_send![url, release];
        out
    }

    pub fn font_files() -> Vec<String> {
        // SAFETY: UIFont class methods, returning autoreleased fonts
        unsafe {
            let system: *mut Object = msg_send![class!(UIFont), systemFontOfSize: 14.0f64];
            let name = objc_string("AppleSDGothicNeo-Regular");
            let korean: *mut Object = msg_send![class!(UIFont), fontWithName: name size: 14.0f64];
            [font_file(system), font_file(korean)]
                .into_iter()
                .flatten()
                .collect()
        }
    }

    pub fn shared_folder() -> Option<std::path::PathBuf> {
        // SAFETY: NSBundle and NSFileManager, read only
        unsafe {
            let bundle: *mut Object = msg_send![class!(NSBundle), mainBundle];
            let id = ns_string(msg_send![bundle, bundleIdentifier])?;
            let fm: *mut Object = msg_send![class!(NSFileManager), defaultManager];
            let group = objc_string(&format!("group.{}", id));
            let url: *mut Object =
                msg_send![fm, containerURLForSecurityApplicationGroupIdentifier: group];
            if url.is_null() {
                return None;
            }
            ns_string(msg_send![url, path]).map(std::path::PathBuf::from)
        }
    }

    unsafe fn objc_string(s: &str) -> *mut Object {
        let c = std::ffi::CString::new(s).unwrap();
        msg_send![class!(NSString), stringWithUTF8String: c.as_ptr()]
    }

    pub fn follow_background() {
        // SAFETY: NSNotificationCenter with blocks kept for the life of the
        // app (the center copies them; these copies are never freed)
        unsafe {
            let center: *mut Object = msg_send![class!(NSNotificationCenter), defaultCenter];
            for (name, away) in [
                ("UIApplicationDidEnterBackgroundNotification", true),
                ("UIApplicationWillEnterForegroundNotification", false),
            ] {
                let block = ConcreteBlock::new(move |_note: *mut Object| {
                    // in a huddle: stay, so the call and its channel go on
                    if away && super::in_call() {
                        return;
                    }
                    wb_net::set_away(away);
                })
                .copy();
                let _: *mut Object = msg_send![center, addObserverForName: objc_string(name) object: null_mut::<Object>() queue: null_mut::<Object>() usingBlock: &*block];
                std::mem::forget(block);
            }
        }
    }

    /// The app's page in Settings (its notifications are there).
    pub fn open_app_settings() {
        // SAFETY: UIApplication's own constant and openURL on the main thread
        unsafe {
            let url: *mut Object =
                msg_send![class!(NSURL), URLWithString: objc_string("app-settings:")];
            if url.is_null() {
                return;
            }
            let app: *mut Object = msg_send![class!(UIApplication), sharedApplication];
            let options: *mut Object = msg_send![class!(NSDictionary), dictionary];
            let _: () = msg_send![app, openURL: url options: options completionHandler: null_mut::<Object>()];
        }
    }

    pub fn adopt_scenes() {
        let Some(mut decl) = ClassDecl::new("WBSceneDelegate", class!(UIResponder)) else {
            return;
        };
        decl.add_ivar::<*mut Object>("wbWindow");
        extern "C" fn will_connect(
            this: &mut Object,
            _: Sel,
            scene: *mut Object,
            _session: *mut Object,
            options: *mut Object,
        ) {
            SCENE.store(scene, Ordering::SeqCst);
            DELEGATE.store(this as *mut Object, Ordering::SeqCst);
            put_in_scene();
            // started by a workboard:// link (an invite)
            // SAFETY: UISceneConnectionOptions, on the main thread
            unsafe {
                if !options.is_null() {
                    let urls: *mut Object = msg_send![options, URLContexts];
                    links_from(urls);
                }
            }
        }
        extern "C" fn open_urls(
            _this: &mut Object,
            _: Sel,
            _scene: *mut Object,
            urls: *mut Object,
        ) {
            // SAFETY: an NSSet of UIOpenURLContext, on the main thread
            unsafe { links_from(urls) };
        }
        extern "C" fn window(this: &Object, _: Sel) -> *mut Object {
            // SAFETY: declared above
            unsafe { *this.get_ivar::<*mut Object>("wbWindow") }
        }
        extern "C" fn set_window(this: &mut Object, _: Sel, w: *mut Object) {
            // SAFETY: declared above
            unsafe { this.set_ivar("wbWindow", w) };
        }
        // SAFETY: the methods match the selectors' signatures
        unsafe {
            decl.add_method(
                sel!(scene:willConnectToSession:options:),
                will_connect
                    as extern "C" fn(&mut Object, Sel, *mut Object, *mut Object, *mut Object),
            );
            decl.add_method(
                sel!(window),
                window as extern "C" fn(&Object, Sel) -> *mut Object,
            );
            decl.add_method(
                sel!(scene:openURLContexts:),
                open_urls as extern "C" fn(&mut Object, Sel, *mut Object, *mut Object),
            );
            decl.add_method(
                sel!(setWindow:),
                set_window as extern "C" fn(&mut Object, Sel, *mut Object),
            );
        }
        if let Some(p) = Protocol::get("UIWindowSceneDelegate") {
            decl.add_protocol(p);
        }
        decl.register();
    }

    /// workboard:// links iOS opened the app with (an NSSet of
    /// UIOpenURLContext), handed on as macOS's are (src/links.rs).
    unsafe fn links_from(urls: *mut Object) {
        if urls.is_null() {
            return;
        }
        let all: *mut Object = msg_send![urls, allObjects];
        let n: usize = msg_send![all, count];
        for i in 0..n {
            let ctx: *mut Object = msg_send![all, objectAtIndex: i];
            let url: *mut Object = msg_send![ctx, URL];
            if url.is_null() {
                continue;
            }
            let text: *mut Object = msg_send![url, absoluteString];
            if let Some(t) = ns_string(text) {
                crate::links::arrived(t);
            }
        }
    }

    pub fn attach_window(cc: &eframe::CreationContext<'_>) {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let Ok(handle) = cc.window_handle() else {
            return;
        };
        let RawWindowHandle::UiKit(h) = handle.as_raw() else {
            return;
        };
        // SAFETY: the handle's view is winit's UIView, inside its UIWindow,
        // both alive for as long as the app runs
        let view = h.ui_view.as_ptr() as *mut Object;
        let window: *mut Object = unsafe { msg_send![view, window] };
        WINDOW.store(window, Ordering::SeqCst);
        VIEW.store(view, Ordering::SeqCst);
        catch_keys(view);
        // SAFETY: winit's live view, on the main thread
        unsafe { accept_drops(view) };
        put_in_scene();
    }

    /// winit's view, which takes drops and holds the accessibility elements.
    static VIEW: AtomicPtr<Object> = AtomicPtr::new(null_mut());

    /// Once there is a window and a scene: show the window in the scene.
    fn put_in_scene() {
        let window = WINDOW.load(Ordering::SeqCst);
        let scene = SCENE.load(Ordering::SeqCst);
        if window.is_null() || scene.is_null() {
            return;
        }
        // SAFETY: both are live UIKit objects, used on the main thread; the
        // delegate's ivar was declared in adopt_scenes
        unsafe {
            let delegate = DELEGATE.load(Ordering::SeqCst);
            if !delegate.is_null() {
                (*delegate).set_ivar("wbWindow", window);
            }
            let _: () = msg_send![window, setWindowScene: scene];
            let _: () = msg_send![window, makeKeyAndVisible];
        }
    }

    /// Keys for the next frame (`take_keys`), the modifier keys held now
    /// (UIKeyModifierFlags) and the keys taken while down, whose release
    /// is the app's too.
    static KEYS: std::sync::Mutex<Vec<egui::Event>> = std::sync::Mutex::new(Vec::new());
    static MODS: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
    static TAKEN: std::sync::Mutex<Vec<i64>> = std::sync::Mutex::new(Vec::new());
    /// winit's insertText:, called for what the app doesn't take.
    static INSERT_TEXT: AtomicPtr<std::ffi::c_void> = AtomicPtr::new(null_mut());

    pub fn take_keys(raw: &mut egui::RawInput) {
        raw.modifiers = super::hid_modifiers(MODS.load(Ordering::Relaxed));
        raw.events.extend(KEYS.lock().unwrap().drain(..));
    }

    fn queue(events: Vec<egui::Event>) {
        KEYS.lock().unwrap().extend(events);
        if let Some(ctx) = CTX.get() {
            ctx.request_repaint();
        }
    }

    #[link(name = "objc")]
    extern "C" {
        fn object_getClass(obj: *mut Object) -> *mut objc::runtime::Class;
        fn class_addMethod(
            cls: *mut objc::runtime::Class,
            name: Sel,
            imp: *const std::ffi::c_void,
            types: *const std::os::raw::c_char,
        ) -> bool;
        fn class_getInstanceMethod(cls: *mut objc::runtime::Class, name: Sel) -> *mut Object;
        fn method_setImplementation(
            m: *mut Object,
            imp: *const std::ffi::c_void,
        ) -> *const std::ffi::c_void;
    }

    /// winit's view takes the iPad's keys only as typed text. Its class
    /// gets pressesBegan / Ended / Cancelled (UIResponder's otherwise),
    /// which take shortcuts and keys that type nothing, and an insertText:
    /// that turns the on-screen keyboard's Return and Tab into keys
    /// (egui-winit drops "\n" and "\t" as text).
    pub fn catch_keys(view: *mut Object) {
        static ONCE: Once = Once::new();
        ONCE.call_once(|| {
            // SAFETY: the view is winit's live WinitUIView; the methods
            // match the selectors' signatures ("v@:@@": void, self, _cmd,
            // two objects; "v@:@": one)
            unsafe {
                let cls = object_getClass(view);
                let types = c"v@:@@".as_ptr();
                class_addMethod(
                    cls,
                    sel!(pressesBegan:withEvent:),
                    presses_began as *const _,
                    types,
                );
                class_addMethod(
                    cls,
                    sel!(pressesEnded:withEvent:),
                    presses_ended as *const _,
                    types,
                );
                class_addMethod(
                    cls,
                    sel!(pressesCancelled:withEvent:),
                    presses_ended as *const _,
                    types,
                );
                let m = class_getInstanceMethod(cls, sel!(insertText:));
                if !m.is_null() {
                    let old = method_setImplementation(m, insert_text as *const _);
                    INSERT_TEXT.store(old as *mut _, Ordering::SeqCst);
                }
            }
        });
    }

    extern "C" fn presses_began(this: &mut Object, _: Sel, presses: *mut Object, ev: *mut Object) {
        on_presses(this, presses, ev, true);
    }

    extern "C" fn presses_ended(this: &mut Object, _: Sel, presses: *mut Object, ev: *mut Object) {
        on_presses(this, presses, ev, false);
    }

    fn on_presses(this: &mut Object, set: *mut Object, ev: *mut Object, down: bool) {
        // SAFETY: UIKit calls this on the main thread with an NSSet of
        // UIPress; UIPress.key (iOS 13.4) is nil for non-keyboard presses
        unsafe {
            let all: *mut Object = msg_send![set, allObjects];
            let n: usize = msg_send![all, count];
            let rest: *mut Object = msg_send![class!(NSMutableSet), set];
            for i in 0..n {
                let press: *mut Object = msg_send![all, objectAtIndex: i];
                let key: *mut Object = msg_send![press, key];
                if key.is_null() {
                    let _: () = msg_send![rest, addObject: press];
                    continue;
                }
                let code: isize = msg_send![key, keyCode];
                let flags: isize = msg_send![key, modifierFlags];
                let code = code as i64;
                MODS.store(flags as i64, Ordering::Relaxed);
                let m = super::hid_modifiers(flags as i64);
                let mut taken = TAKEN.lock().unwrap();
                let take = match super::hid_key(code) {
                    Some(k) if down && super::hid_takes(k, m) => {
                        taken.push(code);
                        queue(super::hid_events(k, m, true, pasteboard_text));
                        true
                    }
                    Some(k) if !down && taken.contains(&code) => {
                        taken.retain(|c| *c != code);
                        queue(super::hid_events(k, m, false, || None));
                        true
                    }
                    _ => false,
                };
                if !take {
                    let _: () = msg_send![rest, addObject: press];
                }
            }
            if let Some(ctx) = CTX.get() {
                // a modifier key alone changes what the next click does
                ctx.request_repaint();
            }
            let left: usize = msg_send![rest, count];
            if left > 0 {
                let sup = class!(UIView);
                if down {
                    let _: () = msg_send![super(this, sup), pressesBegan: rest withEvent: ev];
                } else {
                    let _: () = msg_send![super(this, sup), pressesEnded: rest withEvent: ev];
                }
            }
        }
    }

    extern "C" fn insert_text(this: &mut Object, sel: Sel, text: *mut Object) {
        // SAFETY: text is an NSString; the old implementation is winit's
        // insertText:, of the same signature
        unsafe {
            let s = ns_string(text).unwrap_or_default();
            let key = match s.as_str() {
                "\n" | "\r" => Some(egui::Key::Enter),
                "\t" => Some(egui::Key::Tab),
                _ => None,
            };
            if let Some(k) = key {
                let m = super::hid_modifiers(MODS.load(Ordering::Relaxed));
                let mut ev = super::hid_events(k, m, true, || None);
                ev.extend(super::hid_events(k, m, false, || None));
                queue(ev);
                return;
            }
            let old = INSERT_TEXT.load(Ordering::SeqCst);
            if !old.is_null() {
                let f: extern "C" fn(&mut Object, Sel, *mut Object) = std::mem::transmute(old);
                f(this, sel, text);
            }
        }
    }

    unsafe fn ns_string(s: *mut Object) -> Option<String> {
        if s.is_null() {
            return None;
        }
        let utf8: *const std::os::raw::c_char = msg_send![s, UTF8String];
        (!utf8.is_null()).then(|| {
            std::ffi::CStr::from_ptr(utf8)
                .to_string_lossy()
                .into_owned()
        })
    }

    /// An NSString of any text (a NUL inside too, unlike `objc_string`).
    unsafe fn ns_string_of(s: &str) -> *mut Object {
        let alloc: *mut Object = msg_send![class!(NSString), alloc];
        // NSUTF8StringEncoding
        let made: *mut Object = msg_send![alloc, initWithBytes: s.as_ptr() as *const std::ffi::c_void length: s.len() encoding: 4usize];
        msg_send![made, autorelease]
    }

    pub fn http_get(url: &str, agent: &str) -> Option<Vec<u8>> {
        let (tx, rx) = std::sync::mpsc::channel::<Option<Vec<u8>>>();
        // SAFETY: Foundation's URLSession, which may be used from any
        // thread; the handler runs on one of its own
        unsafe {
            let u: *mut Object = msg_send![class!(NSURL), URLWithString: ns_string_of(url)];
            if u.is_null() {
                return None;
            }
            // NSURLRequestUseProtocolCachePolicy, 6 seconds
            let req: *mut Object = msg_send![class!(NSMutableURLRequest), requestWithURL: u cachePolicy: 0usize timeoutInterval: 6.0f64];
            let _: () = msg_send![req, setValue: ns_string_of(agent) forHTTPHeaderField: ns_string_of("User-Agent")];
            let _: () = msg_send![req, setValue: ns_string_of("text/html,application/xhtml+xml") forHTTPHeaderField: ns_string_of("Accept")];
            let done = ConcreteBlock::new(
                move |data: *mut Object, _resp: *mut Object, _err: *mut Object| {
                    let bytes = (!data.is_null()).then(|| {
                        let len: usize = msg_send![data, length];
                        let p: *const u8 = msg_send![data, bytes];
                        if p.is_null() || len == 0 {
                            vec![]
                        } else {
                            std::slice::from_raw_parts(p, len).to_vec()
                        }
                    });
                    let _ = tx.send(bytes);
                },
            )
            .copy();
            let session: *mut Object = msg_send![class!(NSURLSession), sharedSession];
            let task: *mut Object =
                msg_send![session, dataTaskWithRequest: req completionHandler: &*done];
            let _: () = msg_send![task, resume];
        }
        rx.recv_timeout(std::time::Duration::from_secs(7))
            .ok()
            .flatten()
            .filter(|b| !b.is_empty())
    }

    /// Files copied in another app (Copy in Files), as copies of the
    /// app's own. Not links or copied text (`file_type`).
    pub fn pasteboard_files() -> Vec<std::path::PathBuf> {
        // SAFETY: UIPasteboard on the main thread (the app's paste)
        unsafe {
            let pb: *mut Object = msg_send![class!(UIPasteboard), generalPasteboard];
            let providers: *mut Object = msg_send![pb, itemProviders];
            let n: usize = if providers.is_null() {
                0
            } else {
                msg_send![providers, count]
            };
            let dir = crate::os::temp_dir().join("pasted");
            let mut out = vec![];
            for i in 0..n {
                let provider: *mut Object = msg_send![providers, objectAtIndex: i];
                let Some(kind) = file_type(provider) else {
                    continue;
                };
                let set: *mut Object = msg_send![class!(NSIndexSet), indexSetWithIndex: i];
                let all: *mut Object =
                    msg_send![pb, dataForPasteboardType: ns_string_of(&kind) inItemSet: set];
                let data: *mut Object = if all.is_null() {
                    null_mut()
                } else {
                    msg_send![all, firstObject]
                };
                if data.is_null() {
                    continue;
                }
                let len: usize = msg_send![data, length];
                let bytes: *const u8 = msg_send![data, bytes];
                if bytes.is_null() {
                    continue;
                }
                let t: *mut Object =
                    msg_send![class!(UTType), typeWithIdentifier: ns_string_of(&kind)];
                let ext = if t.is_null() {
                    None
                } else {
                    ns_string(msg_send![t, preferredFilenameExtension])
                };
                // its name, or the last part of its address in the other app
                let named: *mut Object = msg_send![provider, suggestedName];
                let url_name = || -> Option<String> {
                    let all: *mut Object = msg_send![pb, dataForPasteboardType: ns_string_of("public.file-url") inItemSet: set];
                    let d: *mut Object = if all.is_null() {
                        null_mut()
                    } else {
                        msg_send![all, firstObject]
                    };
                    if d.is_null() {
                        return None;
                    }
                    // an NSURL as a property list ([address, ...]), or the
                    // address as text
                    let list: *mut Object = msg_send![class!(NSPropertyListSerialization), propertyListWithData: d options: 0usize format: null_mut::<usize>() error: null_mut::<*mut Object>()];
                    let is_kind = |o: *mut Object, c: &objc::runtime::Class| -> bool {
                        !o.is_null() && msg_send![o, isKindOfClass: c]
                    };
                    let text: *mut Object = if is_kind(list, class!(NSArray)) {
                        msg_send![list, firstObject]
                    } else if is_kind(list, class!(NSString)) {
                        list
                    } else {
                        let alloc: *mut Object = msg_send![class!(NSString), alloc];
                        let s: *mut Object = msg_send![alloc, initWithData: d encoding: 4usize];
                        msg_send![s, autorelease]
                    };
                    if !is_kind(text, class!(NSString)) {
                        return None;
                    }
                    let u: *mut Object = msg_send![class!(NSURL), URLWithString: text];
                    if u.is_null() {
                        return None;
                    }
                    ns_string(msg_send![u, lastPathComponent])
                };
                let mut name = ns_string(named)
                    .or_else(url_name)
                    .filter(|n| !n.is_empty() && n != "/")
                    .unwrap_or_else(|| "file".into());
                if let Some(e) = ext.filter(|e| !name.to_lowercase().ends_with(&format!(".{e}"))) {
                    name = format!("{name}.{e}");
                }
                // a folder each, so the name stays as it is
                let to = dir.join(format!("{}-{}", now_ns(), i));
                if wb_fs::create_dir_all(&to).is_err() {
                    continue;
                }
                let to = to.join(name);
                if wb_fs::write(&to, std::slice::from_raw_parts(bytes, len)).is_ok() {
                    out.push(to);
                }
            }
            out
        }
    }

    pub fn pasteboard_text() -> Option<String> {
        // SAFETY: UIPasteboard on the main thread
        unsafe {
            let pb: *mut Object = msg_send![class!(UIPasteboard), generalPasteboard];
            let s: *mut Object = msg_send![pb, string];
            ns_string(s)
        }
    }

    pub fn set_pasteboard_text(text: &str) {
        // SAFETY: UIPasteboard on the main thread
        unsafe {
            let pb: *mut Object = msg_send![class!(UIPasteboard), generalPasteboard];
            let _: () = msg_send![pb, setString: ns_string_of(text)];
        }
    }

    /// A web or mail address, opened by iOS (Safari, Mail...).
    pub fn open_url(s: &str) {
        // SAFETY: NSURL and UIApplication on the main thread
        unsafe {
            let url: *mut Object = msg_send![class!(NSURL), URLWithString: ns_string_of(s)];
            if url.is_null() {
                return;
            }
            let app: *mut Object = msg_send![class!(UIApplication), sharedApplication];
            let options: *mut Object = msg_send![class!(NSDictionary), dictionary];
            let _: () = msg_send![app, openURL: url options: options completionHandler: null_mut::<Object>()];
        }
    }

    unsafe fn file_url(p: &std::path::Path) -> *mut Object {
        msg_send![class!(NSURL), fileURLWithPath: ns_string_of(&p.to_string_lossy())]
    }

    /// The view controller showing now: the window's root, or what it shows
    /// over itself.
    unsafe fn top_controller() -> *mut Object {
        let window = WINDOW.load(Ordering::SeqCst);
        if window.is_null() {
            return null_mut();
        }
        let mut vc: *mut Object = msg_send![window, rootViewController];
        loop {
            if vc.is_null() {
                return vc;
            }
            let next: *mut Object = msg_send![vc, presentedViewController];
            if next.is_null() {
                return vc;
            }
            vc = next;
        }
    }

    /// On iPad a share sheet is a popover and needs a place to point at
    /// (without one UIKit stops the app): the middle of the screen.
    unsafe fn anchor(vc: *mut Object, over: *mut Object) {
        let pop: *mut Object = msg_send![vc, popoverPresentationController];
        if pop.is_null() {
            return;
        }
        let view: *mut Object = msg_send![over, view];
        let b: CGRect = msg_send![view, bounds];
        let at = CGRect {
            x: b.x + b.w / 2.0,
            y: b.y + b.h / 2.0,
            w: 1.0,
            h: 1.0,
        };
        let _: () = msg_send![pop, setSourceView: view];
        let _: () = msg_send![pop, setSourceRect: at];
        // no arrow: it isn't pointing at the button that opened it
        let _: () = msg_send![pop, setPermittedArrowDirections: 0usize];
    }

    /// The share sheet for a file: save it to Files, AirDrop, another app.
    pub fn share_file(p: &std::path::Path) {
        // SAFETY: UIKit on the main thread (called from the app's frame)
        unsafe {
            let top = top_controller();
            if top.is_null() {
                return;
            }
            let items: *mut Object = msg_send![class!(NSArray), arrayWithObject: file_url(p)];
            let alloc: *mut Object = msg_send![class!(UIActivityViewController), alloc];
            let vc: *mut Object = msg_send![alloc, initWithActivityItems: items applicationActivities: null_mut::<Object>()];
            anchor(vc, top);
            let _: () = msg_send![top, presentViewController: vc animated: true completion: null_mut::<Object>()];
            let _: () = msg_send![vc, release];
        }
    }

    #[link(name = "QuickLook", kind = "framework")]
    extern "C" {}
    #[link(name = "PhotosUI", kind = "framework")]
    extern "C" {}
    #[link(name = "UniformTypeIdentifiers", kind = "framework")]
    extern "C" {}

    /// What the last picker gave, waiting for the app's next frame.
    static PICKED: std::sync::Mutex<Option<Vec<std::path::PathBuf>>> = std::sync::Mutex::new(None);

    pub fn take_picked() -> Option<Vec<std::path::PathBuf>> {
        PICKED.lock().unwrap().take()
    }

    fn picked(paths: Vec<std::path::PathBuf>) {
        *PICKED.lock().unwrap() = Some(paths);
        if let Some(ctx) = CTX.get() {
            ctx.request_repaint();
        }
    }

    /// The one object both pickers tell what was chosen.
    unsafe fn pick_delegate() -> *mut Object {
        static DELEGATE: AtomicPtr<Object> = AtomicPtr::new(null_mut());
        let d = DELEGATE.load(Ordering::SeqCst);
        if !d.is_null() {
            return d;
        }
        let Some(mut decl) = ClassDecl::new("WBPickDelegate", class!(NSObject)) else {
            return null_mut();
        };
        extern "C" fn documents(_: &Object, _: Sel, _picker: *mut Object, urls: *mut Object) {
            // SAFETY: an NSArray of file NSURLs, on the main thread; with
            // asCopy the files are the app's own copies
            let paths = unsafe {
                let n: usize = msg_send![urls, count];
                (0..n)
                    .filter_map(|i| {
                        let u: *mut Object = msg_send![urls, objectAtIndex: i];
                        let p: *mut Object = msg_send![u, path];
                        ns_string(p).map(std::path::PathBuf::from)
                    })
                    .collect()
            };
            picked(paths);
        }
        extern "C" fn cancelled(_: &Object, _: Sel, _picker: *mut Object) {
            picked(vec![]);
        }
        extern "C" fn photos(_: &Object, _: Sel, picker: *mut Object, results: *mut Object) {
            // SAFETY: PHPickerViewController and its PHPickerResults, on
            // the main thread
            unsafe {
                let _: () = msg_send![picker, dismissViewControllerAnimated: true completion: null_mut::<Object>()];
                load_photos(results);
            }
        }
        decl.add_method(
            sel!(documentPicker:didPickDocumentsAtURLs:),
            documents as extern "C" fn(&Object, Sel, *mut Object, *mut Object),
        );
        decl.add_method(
            sel!(documentPickerWasCancelled:),
            cancelled as extern "C" fn(&Object, Sel, *mut Object),
        );
        decl.add_method(
            sel!(picker:didFinishPicking:),
            photos as extern "C" fn(&Object, Sel, *mut Object, *mut Object),
        );
        for name in ["UIDocumentPickerDelegate", "PHPickerViewControllerDelegate"] {
            if let Some(p) = Protocol::get(name) {
                decl.add_protocol(p);
            }
        }
        let cls = decl.register();
        let obj: *mut Object = msg_send![cls, new];
        DELEGATE.store(obj, Ordering::SeqCst);
        obj
    }

    /// The chosen photos and videos as files of the app's own: iOS hands
    /// each over only for the moment its handler runs, on another thread.
    unsafe fn load_photos(results: *mut Object) {
        let n: usize = msg_send![results, count];
        let providers = (0..n)
            .map(|i| {
                let result: *mut Object = msg_send![results, objectAtIndex: i];
                msg_send![result, itemProvider]
            })
            .collect();
        load_providers(providers);
    }

    unsafe fn load_providers(providers: Vec<*mut Object>) {
        let typed = providers
            .into_iter()
            .map(|provider| {
                let movie = ns_string_of("public.movie");
                let is_movie: bool = msg_send![provider, hasItemConformingToTypeIdentifier: movie];
                let kind = if is_movie {
                    "public.movie"
                } else {
                    "public.image"
                };
                (provider, kind.to_string())
            })
            .collect();
        load_files(typed, "picked", picked);
    }

    /// Each provider's file of the given type, copied into the app (iOS
    /// lends it only while its handler runs, on another thread), then all
    /// of them to `done` in the given order once the last has come.
    unsafe fn load_files(
        providers: Vec<(*mut Object, String)>,
        folder: &str,
        done: impl Fn(Vec<std::path::PathBuf>) + Send + Sync + 'static,
    ) {
        let n = providers.len();
        if n == 0 {
            done(vec![]);
            return;
        }
        let done = std::sync::Arc::new(done);
        let dir = crate::os::temp_dir().join(folder);
        let _ = wb_fs::create_dir_all(&dir);
        let left = std::sync::Arc::new(std::sync::Mutex::new((n, vec![None; n])));
        for (i, (provider, kind)) in providers.into_iter().enumerate() {
            let (left, dir, done) = (left.clone(), dir.clone(), done.clone());
            // the file's own name (IMG_0005, Report.pdf), as iOS's copy is
            // named after its id
            let suggested: *mut Object = msg_send![provider, suggestedName];
            let suggested = ns_string(suggested).filter(|n| !n.is_empty());
            let block = ConcreteBlock::new(move |url: *mut Object, _err: *mut Object| {
                // SAFETY: the NSURL iOS gives, read before this returns
                let copy = unsafe {
                    let (from, name, ext): (*mut Object, *mut Object, *mut Object) =
                        if url.is_null() {
                            (null_mut(), null_mut(), null_mut())
                        } else {
                            (
                                msg_send![url, path],
                                msg_send![url, lastPathComponent],
                                msg_send![url, pathExtension],
                            )
                        };
                    let name = match (&suggested, ns_string(ext).filter(|e| !e.is_empty())) {
                        // a file from Files may come named with its extension
                        (Some(s), Some(e))
                            if s.to_lowercase()
                                .ends_with(&format!(".{}", e.to_lowercase())) =>
                        {
                            Some(s.clone())
                        }
                        (Some(s), Some(e)) => Some(format!("{s}.{e}")),
                        _ => ns_string(name),
                    };
                    ns_string(from).zip(name).and_then(|(from, name)| {
                        // a folder each, so the name stays as it is
                        let to = dir.join(format!("{}-{}", now_ns(), i));
                        wb_fs::create_dir_all(&to).ok()?;
                        let to = to.join(name);
                        wb_fs::copy(&from, &to).ok().map(|_| to)
                    })
                };
                let mut l = left.lock().unwrap();
                l.1[i] = copy;
                l.0 -= 1;
                if l.0 == 0 {
                    // in the order they were chosen
                    done(l.1.iter().flatten().cloned().collect());
                }
            })
            .copy();
            let _: *mut Object = msg_send![provider, loadFileRepresentationForTypeIdentifier: ns_string_of(&kind) completionHandler: &*block];
        }
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGPoint {
        x: f64,
        y: f64,
    }

    fn wake() {
        if let Some(ctx) = CTX.get() {
            ctx.request_repaint();
        }
    }

    /// The type to load a dragged or copied item's file as, if it is a
    /// file: the first of its types that is data other than text, or (for a
    /// text file from Files, which comes with a name) text. A link, or text
    /// picked in a page or note (which comes as plain text too, often with
    /// a rich copy that is data), is no file: on the Mac only files drop on
    /// the window.
    unsafe fn file_type(provider: *mut Object) -> Option<String> {
        let ut = |id: &str| -> *mut Object {
            msg_send![class!(UTType), typeWithIdentifier: ns_string_of(id)]
        };
        let (data, text, plain, url, folder) = (
            ut("public.data"),
            ut("public.text"),
            ut("public.plain-text"),
            ut("public.url"),
            ut("public.folder"),
        );
        let types: *mut Object = msg_send![provider, registeredTypeIdentifiers];
        let n: usize = if types.is_null() {
            0
        } else {
            msg_send![types, count]
        };
        // a file from Files comes with its name, or its address
        let named: *mut Object = msg_send![provider, suggestedName];
        let file_url: bool =
            msg_send![provider, hasItemConformingToTypeIdentifier: ns_string_of("public.file-url")];
        let named = file_url || ns_string(named).is_some_and(|n| !n.is_empty());
        let has_plain: bool = msg_send![provider, hasItemConformingToTypeIdentifier: ns_string_of("public.plain-text")];
        if has_plain && !named {
            return None;
        }
        let mut texts = None;
        for i in 0..n {
            let id: *mut Object = msg_send![types, objectAtIndex: i];
            let t: *mut Object = msg_send![class!(UTType), typeWithIdentifier: id];
            if t.is_null() {
                continue;
            }
            let is = |other: *mut Object| -> bool {
                !other.is_null() && msg_send![t, conformsToType: other]
            };
            // a link or text first (the best it has): not a file
            if i == 0 && (is(url) || (is(plain) && !named)) {
                return None;
            }
            if is(url) || is(folder) || !is(data) {
                continue;
            }
            if is(text) {
                texts = texts.or(ns_string(id));
                continue;
            }
            return ns_string(id);
        }
        texts.filter(|_| named)
    }

    /// The dragged items that are files, with the type to load each as.
    unsafe fn drop_files(session: *mut Object) -> Vec<(*mut Object, String)> {
        let items: *mut Object = msg_send![session, items];
        let n: usize = if items.is_null() {
            0
        } else {
            msg_send![items, count]
        };
        (0..n)
            .filter_map(|i| {
                let item: *mut Object = msg_send![items, objectAtIndex: i];
                let provider: *mut Object = msg_send![item, itemProvider];
                if provider.is_null() {
                    return None;
                }
                file_type(provider).map(|t| (provider, t))
            })
            .collect()
    }

    unsafe fn drop_at(interaction: *mut Object, session: *mut Object) -> (f32, f32) {
        let view: *mut Object = msg_send![interaction, view];
        let p: CGPoint = msg_send![session, locationInView: view];
        (p.x as f32, p.y as f32)
    }

    /// Files dragged from another app (Files, Photos, Safari beside the
    /// app) drop on winit's view, as files from Finder drop on the Mac
    /// window (`super::take_drags`).
    unsafe fn accept_drops(view: *mut Object) {
        let Some(mut decl) = ClassDecl::new("WBDropDelegate", class!(NSObject)) else {
            return;
        };
        extern "C" fn can_handle(
            _: &Object,
            _: Sel,
            _i: *mut Object,
            session: *mut Object,
        ) -> objc::runtime::BOOL {
            // SAFETY: UIKit's drop session, on the main thread
            if unsafe { drop_files(session) }.is_empty() {
                objc::runtime::NO
            } else {
                objc::runtime::YES
            }
        }
        extern "C" fn entered(_: &Object, _: Sel, i: *mut Object, session: *mut Object) {
            // SAFETY: as above
            unsafe { super::drag_over(drop_files(session).len(), drop_at(i, session)) };
            wake();
        }
        extern "C" fn updated(
            _: &Object,
            _: Sel,
            i: *mut Object,
            session: *mut Object,
        ) -> *mut Object {
            // SAFETY: as above; the proposal is autoreleased for UIKit
            unsafe {
                super::drag_over(drop_files(session).len(), drop_at(i, session));
                wake();
                let alloc: *mut Object = msg_send![class!(UIDropProposal), alloc];
                // UIDropOperationCopy: the other app keeps its file
                let p: *mut Object = msg_send![alloc, initWithDropOperation: 2usize];
                msg_send![p, autorelease]
            }
        }
        extern "C" fn exited(_: &Object, _: Sel, _i: *mut Object, _session: *mut Object) {
            super::drag_ended(false);
            wake();
        }
        extern "C" fn perform(_: &Object, _: Sel, i: *mut Object, session: *mut Object) {
            // SAFETY: as above; the providers are read here, their files
            // come later on other threads
            unsafe {
                let at = drop_at(i, session);
                super::drag_ended(true);
                wake();
                load_files(drop_files(session), "dropped", move |paths| {
                    super::drag_dropped(paths, at);
                    wake();
                });
            }
        }
        type Two = extern "C" fn(&Object, Sel, *mut Object, *mut Object);
        decl.add_method(
            sel!(dropInteraction:canHandleSession:),
            can_handle
                as extern "C" fn(&Object, Sel, *mut Object, *mut Object) -> objc::runtime::BOOL,
        );
        decl.add_method(sel!(dropInteraction:sessionDidEnter:), entered as Two);
        decl.add_method(
            sel!(dropInteraction:sessionDidUpdate:),
            updated as extern "C" fn(&Object, Sel, *mut Object, *mut Object) -> *mut Object,
        );
        decl.add_method(sel!(dropInteraction:sessionDidExit:), exited as Two);
        // a drag cancelled over the window ends without leaving it
        decl.add_method(sel!(dropInteraction:sessionDidEnd:), exited as Two);
        decl.add_method(sel!(dropInteraction:performDrop:), perform as Two);
        if let Some(p) = Protocol::get("UIDropInteractionDelegate") {
            decl.add_protocol(p);
        }
        let cls = decl.register();
        // kept for the life of the app: the interaction holds it weakly
        let delegate: *mut Object = msg_send![cls, new];
        let alloc: *mut Object = msg_send![class!(UIDropInteraction), alloc];
        let interaction: *mut Object = msg_send![alloc, initWithDelegate: delegate];
        let _: () = msg_send![view, addInteraction: interaction];
        let _: () = msg_send![interaction, release];
    }

    // ---- VoiceOver ----

    #[link(name = "UIKit", kind = "framework")]
    extern "C" {
        fn UIAccessibilityIsVoiceOverRunning() -> objc::runtime::BOOL;
        fn UIAccessibilityPostNotification(n: u32, argument: *mut Object);
        static UIAccessibilityLayoutChangedNotification: u32;
        static UIAccessibilityPageScrolledNotification: u32;
        static UIAccessibilityVoiceOverStatusDidChangeNotification: *mut Object;
        static UIAccessibilityTraitButton: u64;
        static UIAccessibilityTraitLink: u64;
        static UIAccessibilityTraitImage: u64;
        static UIAccessibilityTraitSelected: u64;
        static UIAccessibilityTraitStaticText: u64;
        static UIAccessibilityTraitNotEnabled: u64;
        static UIAccessibilityTraitHeader: u64;
    }

    /// The elements iOS is shown now, by egui node: the element (retained)
    /// and what it was last told.
    struct Shown {
        elements: std::collections::HashMap<u64, (usize, super::A11yItem)>,
        /// the elements in reading order, as an NSArray (retained)
        array: usize,
        /// node and label of each, to tell iOS when the screen changed
        said: Vec<(u64, String)>,
    }

    static SHOWN: std::sync::Mutex<Option<Shown>> = std::sync::Mutex::new(None);
    /// UIKit points per egui point, and the window in egui points
    /// (left, top, right, bottom as f32 bits), for the tree's sink.
    static A11Y_SCALE: AtomicU32 = AtomicU32::new(0x3f80_0000);
    static A11Y_VISIBLE: [AtomicU32; 4] = [const { AtomicU32::new(0) }; 4];
    /// When iOS last asked the view for its elements: something reads
    /// the screen (VoiceOver, Switch Control, Voice Control, a test).
    static ASKED_AT: std::sync::Mutex<Option<web_time::Instant>> = std::sync::Mutex::new(None);
    static A11Y_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

    pub fn follow_screen_reader(ctx: &egui::Context, native_ppp: f32) {
        static ONCE: Once = Once::new();
        let view = VIEW.load(Ordering::SeqCst);
        if view.is_null() {
            return;
        }
        let _ = CTX.set(ctx.clone());
        ONCE.call_once(|| {
            // SAFETY: winit's live view and NotificationCenter, on the main
            // thread; the observer's block stays for the life of the app
            unsafe {
                let cls = object_getClass(view);
                class_addMethod(
                    cls,
                    sel!(accessibilityElements),
                    view_elements as *const _,
                    c"@@:".as_ptr(),
                );
                let center: *mut Object = msg_send![class!(NSNotificationCenter), defaultCenter];
                let block = ConcreteBlock::new(|_note: *mut Object| wake()).copy();
                let _: *mut Object = msg_send![center, addObserverForName: UIAccessibilityVoiceOverStatusDidChangeNotification object: null_mut::<Object>() queue: null_mut::<Object>() usingBlock: &*block];
                std::mem::forget(block);
            }
        });
        // SAFETY: a plain UIKit function
        let voiceover = unsafe { UIAccessibilityIsVoiceOverRunning() } == objc::runtime::YES;
        let asked = ASKED_AT
            .lock()
            .unwrap()
            .is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(10));
        let want = voiceover || asked;
        let r = ctx.screen_rect();
        A11Y_SCALE.store(
            (ctx.pixels_per_point() / native_ppp.max(0.1)).to_bits(),
            Ordering::Relaxed,
        );
        for (cell, v) in A11Y_VISIBLE
            .iter()
            .zip([r.min.x, r.min.y, r.max.x, r.max.y])
        {
            cell.store(v.to_bits(), Ordering::Relaxed);
        }
        if want == A11Y_ON.swap(want, Ordering::SeqCst) {
            return;
        }
        if want {
            ctx.enable_accesskit();
            ctx.set_accesskit_sink(Some(std::sync::Arc::new(|u| {
                // SAFETY: egui ends its pass on the main thread
                unsafe { show_tree(u) }
            })));
        } else {
            ctx.disable_accesskit();
            ctx.set_accesskit_sink(None);
            // SAFETY: main thread, as above
            unsafe { forget_shown() };
        }
    }

    extern "C" fn view_elements(_this: &Object, _: Sel) -> *mut Object {
        let was = ASKED_AT.lock().unwrap().replace(web_time::Instant::now());
        if was.is_none() || !A11Y_ON.load(Ordering::SeqCst) {
            // the next frame makes the tree
            wake();
        }
        // (not waiting: should UIKit ask while `show_tree` holds the lock,
        // on this same thread, it gets nothing this once)
        let shown = SHOWN.try_lock();
        match shown.as_ref().ok().and_then(|s| s.as_ref()) {
            Some(s) if s.array != 0 => s.array as *mut Object,
            // SAFETY: an autoreleased empty array, on the main thread
            _ => unsafe { msg_send![class!(NSArray), array] },
        }
    }

    unsafe fn forget_shown() {
        if let Some(s) = SHOWN.lock().unwrap().take() {
            for (el, _) in s.elements.values() {
                let _: () = msg_send![*el as *mut Object, release];
            }
            if s.array != 0 {
                let _: () = msg_send![s.array as *mut Object, release];
            }
        }
        UIAccessibilityPostNotification(UIAccessibilityLayoutChangedNotification, null_mut());
    }

    /// The element class: a control of egui's that VoiceOver can activate
    /// (`super::A11yAsk`).
    unsafe fn element_class() -> *const objc::runtime::Class {
        static CLASS: AtomicPtr<objc::runtime::Class> = AtomicPtr::new(null_mut());
        let c = CLASS.load(Ordering::SeqCst);
        if !c.is_null() {
            return c;
        }
        let Some(mut decl) = ClassDecl::new("WBA11yElement", class!(UIAccessibilityElement)) else {
            return null_mut();
        };
        decl.add_ivar::<u64>("wbNode");
        extern "C" fn activate(this: &Object, _: Sel) -> objc::runtime::BOOL {
            // SAFETY: declared below
            let node = unsafe { *this.get_ivar::<u64>("wbNode") };
            let item = shown_item(node);
            let Some(item) = item.filter(|i| !i.disabled) else {
                return objc::runtime::NO;
            };
            super::a11y_ask(super::A11yAsk::Activate {
                node,
                focus: item.kind.focuses(),
            });
            wake();
            objc::runtime::YES
        }
        extern "C" fn scroll(this: &Object, _: Sel, direction: isize) -> objc::runtime::BOOL {
            // SAFETY: declared below
            let node = unsafe { *this.get_ivar::<u64>("wbNode") };
            let Some(item) = shown_item(node) else {
                return objc::runtime::NO;
            };
            let page = f32::from_bits(A11Y_VISIBLE[3].load(Ordering::Relaxed))
                - f32::from_bits(A11Y_VISIBLE[1].load(Ordering::Relaxed));
            let page = page.max(100.0) * 0.8;
            // UIAccessibilityScrollDirection: Right, Left, Up, Down, Next,
            // Previous. Up (three fingers up) shows what is below.
            let by = match direction {
                1 => egui::vec2(page, 0.0),
                2 => egui::vec2(-page, 0.0),
                3 | 5 => egui::vec2(0.0, -page),
                4 | 6 => egui::vec2(0.0, page),
                _ => return objc::runtime::NO,
            };
            super::a11y_ask(super::A11yAsk::Scroll {
                at: item.rect.center(),
                by,
            });
            wake();
            // SAFETY: a plain UIKit function, on the main thread
            unsafe {
                UIAccessibilityPostNotification(UIAccessibilityPageScrolledNotification, null_mut())
            };
            objc::runtime::YES
        }
        decl.add_method(
            sel!(accessibilityActivate),
            activate as extern "C" fn(&Object, Sel) -> objc::runtime::BOOL,
        );
        decl.add_method(
            sel!(accessibilityScroll:),
            scroll as extern "C" fn(&Object, Sel, isize) -> objc::runtime::BOOL,
        );
        let cls = decl.register() as *const _ as *mut objc::runtime::Class;
        CLASS.store(cls, Ordering::SeqCst);
        cls
    }

    fn shown_item(node: u64) -> Option<super::A11yItem> {
        let shown = SHOWN.try_lock().ok()?;
        shown.as_ref()?.elements.get(&node).map(|(_, i)| i.clone())
    }

    fn traits(item: &super::A11yItem) -> u64 {
        use super::A11yKind::*;
        // SAFETY: UIKit's constants
        unsafe {
            let mut t = match item.kind {
                Button => UIAccessibilityTraitButton,
                Link => UIAccessibilityTraitLink,
                Header => UIAccessibilityTraitHeader,
                Image => UIAccessibilityTraitImage,
                Text | Adjustable => UIAccessibilityTraitStaticText,
                // a text box: no public trait; the hint says what it is
                TextField => 0,
            };
            if item.selected {
                t |= UIAccessibilityTraitSelected;
            }
            if item.disabled {
                t |= UIAccessibilityTraitNotEnabled;
            }
            t
        }
    }

    /// The tree egui made this pass, as accessibility elements of winit's
    /// view: the same element for the same control from pass to pass (so
    /// VoiceOver keeps its place), told only what changed; iOS hears when
    /// the controls or their words change.
    unsafe fn show_tree(update: &egui::accesskit::TreeUpdate) {
        let view = VIEW.load(Ordering::SeqCst);
        let class = element_class();
        if view.is_null() || class.is_null() {
            return;
        }
        let f = |i: usize| f32::from_bits(A11Y_VISIBLE[i].load(Ordering::Relaxed));
        let visible = egui::Rect::from_min_max(egui::pos2(f(0), f(1)), egui::pos2(f(2), f(3)));
        let scale = f32::from_bits(A11Y_SCALE.load(Ordering::Relaxed));
        let items = super::a11y_items(update, visible);
        let mut guard = SHOWN.lock().unwrap();
        let shown = guard.get_or_insert_with(|| Shown {
            elements: Default::default(),
            array: 0,
            said: vec![],
        });
        let mut order = Vec::with_capacity(items.len());
        let mut seen = std::collections::HashSet::new();
        for item in items {
            if !seen.insert(item.node) {
                continue;
            }
            let fresh = !shown.elements.contains_key(&item.node);
            let entry = shown.elements.entry(item.node).or_insert_with(|| {
                let alloc: *mut Object = msg_send![class, alloc];
                let el: *mut Object = msg_send![alloc, initWithAccessibilityContainer: view];
                (*el).set_ivar::<u64>("wbNode", item.node);
                let _: () = msg_send![el, setIsAccessibilityElement: objc::runtime::YES];
                (el as usize, item.clone())
            });
            let el = entry.0 as *mut Object;
            let old = &entry.1;
            if fresh || old.label != item.label {
                let _: () = msg_send![el, setAccessibilityLabel: ns_string_of(&item.label)];
            }
            if fresh || old.value != item.value {
                let v = item
                    .value
                    .as_deref()
                    .map_or(null_mut(), |v| ns_string_of(v));
                let _: () = msg_send![el, setAccessibilityValue: v];
            }
            if fresh || old.kind != item.kind {
                let hint = if item.kind.focuses() {
                    ns_string_of(crate::i18n::tr("Text field. Double-tap to edit."))
                } else {
                    null_mut()
                };
                let _: () = msg_send![el, setAccessibilityHint: hint];
            }
            if fresh || traits(old) != traits(&item) {
                let _: () = msg_send![el, setAccessibilityTraits: traits(&item)];
            }
            if fresh || old.rect != item.rect {
                let r = item.rect;
                let frame = CGRect {
                    x: (r.min.x * scale) as f64,
                    y: (r.min.y * scale) as f64,
                    w: (r.width() * scale) as f64,
                    h: (r.height() * scale) as f64,
                };
                let _: () = msg_send![el, setAccessibilityFrameInContainerSpace: frame];
            }
            order.push((el, item.node, item.label.clone()));
            entry.1 = item;
        }
        // a new screen or new words (typing in a box or scrolling is not)
        let said: Vec<_> = order.iter().map(|(_, n, l)| (*n, l.clone())).collect();
        if said == shown.said && shown.array != 0 {
            return;
        }
        let els: Vec<*mut Object> = order.iter().map(|(e, ..)| *e).collect();
        let array: *mut Object =
            msg_send![class!(NSArray), arrayWithObjects: els.as_ptr() count: els.len()];
        let _: *mut Object = msg_send![array, retain];
        if shown.array != 0 {
            let _: () = msg_send![shown.array as *mut Object, release];
        }
        shown.array = array as usize;
        // the controls gone from the screen
        shown.elements.retain(|node, (el, _)| {
            let keep = seen.contains(node);
            if !keep {
                let _: () = msg_send![*el as *mut Object, release];
            }
            keep
        });
        shown.said = said;
        drop(guard);
        UIAccessibilityPostNotification(UIAccessibilityLayoutChangedNotification, null_mut());
    }

    fn now_ns() -> u128 {
        web_time::SystemTime::now()
            .duration_since(web_time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default()
    }

    /// Photos and videos from the photo library (`limit` 0: any number).
    unsafe fn present_photos(top: *mut Object, limit: isize, videos: bool) {
        let config: *mut Object = msg_send![class!(PHPickerConfiguration), new];
        let _: () = msg_send![config, setSelectionLimit: limit];
        // JPEG and H.264 rather than HEIC and HEVC, which only the Mac's
        // code reads (and other apps may not)
        let _: () = msg_send![config, setPreferredAssetRepresentationMode: 2isize];
        let images: *mut Object = msg_send![class!(PHPickerFilter), imagesFilter];
        let filter: *mut Object = if videos {
            let movies: *mut Object = msg_send![class!(PHPickerFilter), videosFilter];
            let both: *mut Object = msg_send![class!(NSArray), arrayWithObjects: [images, movies].as_ptr() count: 2usize];
            msg_send![class!(PHPickerFilter), anyFilterMatchingSubfilters: both]
        } else {
            images
        };
        let _: () = msg_send![config, setFilter: filter];
        let alloc: *mut Object = msg_send![class!(PHPickerViewController), alloc];
        let vc: *mut Object = msg_send![alloc, initWithConfiguration: config];
        let _: () = msg_send![config, release];
        let _: () = msg_send![vc, setDelegate: pick_delegate()];
        let _: () = msg_send![top, presentViewController: vc animated: true completion: null_mut::<Object>()];
        let _: () = msg_send![vc, release];
    }

    /// The Files picker for files of the given types (as copies of the
    /// app's own, so they can be read whatever app keeps them).
    unsafe fn present_files(top: *mut Object, types: &[&str], several: bool) {
        let types: Vec<*mut Object> = types
            .iter()
            .map(|t| msg_send![class!(UTType), typeWithIdentifier: ns_string_of(t)])
            .filter(|t: &*mut Object| !t.is_null())
            .collect();
        let array: *mut Object =
            msg_send![class!(NSArray), arrayWithObjects: types.as_ptr() count: types.len()];
        let alloc: *mut Object = msg_send![class!(UIDocumentPickerViewController), alloc];
        let vc: *mut Object = msg_send![alloc, initForOpeningContentTypes: array asCopy: true];
        let _: () = msg_send![vc, setAllowsMultipleSelection: several];
        let _: () = msg_send![vc, setDelegate: pick_delegate()];
        let _: () = msg_send![top, presentViewController: vc animated: true completion: null_mut::<Object>()];
        let _: () = msg_send![vc, release];
    }

    pub fn start_pick(kind: super::PickKind) {
        use super::PickKind;
        use crate::i18n::tr;
        // SAFETY: UIKit on the main thread (from the app's frame)
        unsafe {
            let top = top_controller();
            if top.is_null() {
                picked(vec![]);
                return;
            }
            match kind {
                PickKind::Picture => present_photos(top, 1, false),
                PickKind::Zip => present_files(top, &["public.zip-archive"], false),
                PickKind::Files => {
                    // photos live in Photos, other files in Files: ask which
                    let sheet: *mut Object = msg_send![class!(UIAlertController), alertControllerWithTitle: ns_string_of(tr("Choose files to send")) message: null_mut::<Object>() preferredStyle: 0isize];
                    for (title, style, which) in [
                        (tr("Photos"), 0isize, 0u8),
                        (tr("Files"), 0, 1),
                        (tr("Cancel"), 1, 2),
                    ] {
                        // (UIKit, on the main thread: an alert's handler)
                        let block = ConcreteBlock::new(move |_action: *mut Object| {
                            let top = top_controller();
                            match which {
                                _ if top.is_null() => picked(vec![]),
                                0 => present_photos(top, 0, true),
                                1 => present_files(top, &["public.item"], true),
                                _ => picked(vec![]),
                            }
                        })
                        .copy();
                        let action: *mut Object = msg_send![class!(UIAlertAction), actionWithTitle: ns_string_of(title) style: style handler: &*block];
                        let _: () = msg_send![sheet, addAction: action];
                    }
                    anchor(sheet, top);
                    let _: () = msg_send![top, presentViewController: sheet animated: true completion: null_mut::<Object>()];
                }
            }
        }
    }

    /// The file a preview shows (QLPreviewController asks its data source).
    static PREVIEW_URL: AtomicPtr<Object> = AtomicPtr::new(null_mut());

    /// A file in the system's preview (pictures, video, PDF, Office
    /// files...), which has its own Share button.
    pub fn preview_file(p: &std::path::Path) {
        static SOURCE: AtomicPtr<Object> = AtomicPtr::new(null_mut());
        // SAFETY: UIKit on the main thread; the data source class is
        // declared once and its one object lives for the app's life
        unsafe {
            let top = top_controller();
            if top.is_null() {
                return;
            }
            let url: *mut Object = file_url(p);
            let _: *mut Object = msg_send![url, retain];
            let old = PREVIEW_URL.swap(url, Ordering::SeqCst);
            if !old.is_null() {
                let _: () = msg_send![old, release];
            }
            if SOURCE.load(Ordering::SeqCst).is_null() {
                let Some(mut decl) = ClassDecl::new("WBPreviewSource", class!(NSObject)) else {
                    return;
                };
                extern "C" fn count(_: &Object, _: Sel, _c: *mut Object) -> isize {
                    1
                }
                extern "C" fn item(_: &Object, _: Sel, _c: *mut Object, _i: isize) -> *mut Object {
                    PREVIEW_URL.load(Ordering::SeqCst)
                }
                decl.add_method(
                    sel!(numberOfPreviewItemsInPreviewController:),
                    count as extern "C" fn(&Object, Sel, *mut Object) -> isize,
                );
                decl.add_method(
                    sel!(previewController:previewItemAtIndex:),
                    item as extern "C" fn(&Object, Sel, *mut Object, isize) -> *mut Object,
                );
                if let Some(p) = Protocol::get("QLPreviewControllerDataSource") {
                    decl.add_protocol(p);
                }
                let cls = decl.register();
                let obj: *mut Object = msg_send![cls, new];
                SOURCE.store(obj, Ordering::SeqCst);
            }
            let alloc: *mut Object = msg_send![class!(QLPreviewController), alloc];
            let vc: *mut Object = msg_send![alloc, init];
            let _: () = msg_send![vc, setDataSource: SOURCE.load(Ordering::SeqCst)];
            let _: () = msg_send![top, presentViewController: vc animated: true completion: null_mut::<Object>()];
            let _: () = msg_send![vc, release];
        }
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGRect {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    }

    #[link(name = "UIKit", kind = "framework")]
    extern "C" {
        static UIKeyboardWillChangeFrameNotification: *mut Object;
        static UIKeyboardWillHideNotification: *mut Object;
        static UIKeyboardFrameEndUserInfoKey: *mut Object;
    }

    /// The covered height in UIKit points, as f32 bits.
    static COVER: AtomicU32 = AtomicU32::new(0);
    static CTX: OnceLock<egui::Context> = OnceLock::new();
    static WATCH: Once = Once::new();

    /// The scene's orientation last frame (UIInterfaceOrientation; 0 unknown).
    static ORIENTATION: AtomicU32 = AtomicU32::new(0);
    /// When to bring the keyboard back after a turn.
    static REFOCUS_AT: std::sync::Mutex<Option<web_time::Instant>> = std::sync::Mutex::new(None);

    /// In a scene the keyboard keeps the shape it came up in when the iPad
    /// turns, over the app turned the other way. So it goes down at the
    /// turn and comes back once the turn is over, the new way round.
    pub fn follow_rotation() {
        let window = WINDOW.load(Ordering::SeqCst);
        let scene = SCENE.load(Ordering::SeqCst);
        if window.is_null() || scene.is_null() {
            return;
        }
        // SAFETY: live UIKit objects, on the main thread (egui's input hook)
        unsafe {
            let root: *mut Object = msg_send![window, rootViewController];
            if root.is_null() {
                return;
            }
            let view: *mut Object = msg_send![root, view];
            let mut at = REFOCUS_AT.lock().unwrap();
            if at.is_some_and(|t| web_time::Instant::now() >= t) {
                *at = None;
                let _: bool = msg_send![view, becomeFirstResponder];
            }
            let now: i64 = msg_send![scene, interfaceOrientation];
            let before = ORIENTATION.swap(now as u32, Ordering::Relaxed);
            if before == 0 || before == now as u32 {
                return;
            }
            let first: bool = msg_send![view, isFirstResponder];
            if first || at.is_some() {
                let _: bool = msg_send![view, resignFirstResponder];
                let wait = std::time::Duration::from_millis(500);
                *at = Some(web_time::Instant::now() + wait);
            }
        }
    }

    /// How soon a frame is needed for the keyboard to come back after a
    /// turn (`follow_rotation`).
    pub fn wake_in() -> Option<std::time::Duration> {
        REFOCUS_AT
            .lock()
            .unwrap()
            .map(|t| t.saturating_duration_since(web_time::Instant::now()))
    }

    pub fn keyboard_cover(ctx: &egui::Context) -> f32 {
        WATCH.call_once(|| {
            let _ = CTX.set(ctx.clone());
            // SAFETY: called on the main thread (egui's input hook); the
            // observers and their blocks stay for as long as the app runs
            unsafe { watch() }
        });
        f32::from_bits(COVER.load(Ordering::Relaxed))
    }

    fn set(cover: f64) {
        COVER.store((cover as f32).to_bits(), Ordering::Relaxed);
        if let Some(ctx) = CTX.get() {
            ctx.request_repaint();
        }
    }

    unsafe fn watch() {
        let center: *mut Object = msg_send![class!(NSNotificationCenter), defaultCenter];
        let queue: *mut Object = msg_send![class!(NSOperationQueue), mainQueue];
        let changed = ConcreteBlock::new(|note: *mut Object| {
            // SAFETY: a keyboard notification's userInfo holds the end frame
            // as an NSValue of a CGRect, in screen coordinates
            unsafe {
                let info: *mut Object = msg_send![note, userInfo];
                let value: *mut Object =
                    msg_send![info, objectForKey: UIKeyboardFrameEndUserInfoKey];
                if value.is_null() {
                    return;
                }
                let kb: CGRect = msg_send![value, CGRectValue];
                let screen: *mut Object = msg_send![class!(UIScreen), mainScreen];
                let s: CGRect = msg_send![screen, bounds];
                // a floating keyboard, narrower than the screen, sits over
                // the app wherever it is dragged: nothing to make room for
                let cover = if kb.w < s.w * 0.9 {
                    0.0
                } else {
                    (s.y + s.h - kb.y).clamp(0.0, s.h)
                };
                set(cover);
            }
        })
        .copy();
        let hidden = ConcreteBlock::new(|_note: *mut Object| set(0.0)).copy();
        let none = null_mut::<Object>();
        let _: *mut Object = msg_send![center, addObserverForName: UIKeyboardWillChangeFrameNotification object: none queue: queue usingBlock: &*changed];
        let _: *mut Object = msg_send![center, addObserverForName: UIKeyboardWillHideNotification object: none queue: queue usingBlock: &*hidden];
        std::mem::forget(changed);
        std::mem::forget(hidden);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Windows' message box answers Ok for the button the app asked to be
    /// called Quit; that has to quit, as the named button does on macOS.
    #[test]
    fn the_quit_alert_quits_on_its_named_button_and_on_plain_ok() {
        use rfd::MessageDialogResult as R;
        assert!(quit_chosen(&R::Custom("Quit".into()), "Quit"));
        assert!(quit_chosen(&R::Ok, "Quit"), "Windows answers Ok");
        assert!(!quit_chosen(&R::Custom("Cancel".into()), "Quit"));
        assert!(!quit_chosen(&R::Cancel, "Quit"));
        assert!(!quit_chosen(&R::No, "Quit"));
    }

    /// Windows draws emoji in color with its own emoji font; a letter is
    /// no emoji picture (it would come out black, wrong on a dark window).
    #[test]
    #[cfg_attr(not(windows), ignore = "Windows' emoji font and Direct2D")]
    fn windows_draws_an_emoji_in_color() {
        let img = render_emoji("\u{1F600}", 64).expect("a picture of the grinning face");
        let [w, h] = img.size;
        assert!(w >= 32 && h >= 32 && w <= 128 && h <= 128, "{w}x{h}");
        // yellow: much more red than blue somewhere
        assert!(
            img.pixels.iter().any(|p| p.r() > 150 && p.b() < 100),
            "the face has no yellow"
        );
        // the corners are outside the round face
        assert_eq!(img.pixels[0].a(), 0);
        assert!(render_emoji("A", 64).is_none(), "a plain letter");
        // a skin tone and a family (several characters) are one picture each
        assert!(render_emoji("\u{1F44D}\u{1F3FD}", 32).is_some());
        assert!(render_emoji("\u{2764}\u{FE0F}", 32).is_some());
    }

    /// The first start's owner name: $USER, else %USERNAME% (all Windows
    /// has), else nothing (the workspace then says "Me").
    #[test]
    fn the_login_name_comes_from_user_or_username() {
        let env = |pairs: &'static [(&'static str, &'static str)]| {
            move |k: &str| pairs.iter().find(|p| p.0 == k).map(|p| p.1.to_string())
        };
        assert_eq!(login_name_from(env(&[("USER", "kim")])), "kim");
        assert_eq!(login_name_from(env(&[("USERNAME", "Park")])), "Park");
        assert_eq!(
            login_name_from(env(&[("USER", " "), ("USERNAME", "lee")])),
            "lee"
        );
        assert_eq!(login_name_from(env(&[])), "");
    }

    #[test]
    fn shortcuts_use_words_outside_the_mac() {
        assert_eq!(keys_for("\u{2318}J", true), "\u{2318}J");
        assert_eq!(keys_for("\u{2318}J", false), "Ctrl+J");
        assert_eq!(keys_for("\u{2325}T", false), "Alt+T");
        assert_eq!(
            keys_for("\u{2303}1 \u{2013} \u{2303}9", false),
            "Ctrl+1 \u{2013} Ctrl+9"
        );
        assert_eq!(
            keys_for("\u{2318}N  /  \u{2325}T  /  T", false),
            "Ctrl+N  /  Alt+T  /  T"
        );
        assert_eq!(
            keys_for("\u{2318}/\u{21E7} click", false),
            "Ctrl/Shift click"
        );
        assert_eq!(
            keys_for("pinch or \u{2318}+scroll to zoom", false),
            "pinch or Ctrl+scroll to zoom"
        );
    }

    #[test]
    fn addresses_are_told_from_files() {
        assert!(is_address("https://example.com/a"));
        assert!(is_address("mailto:a@b.c"));
        assert!(!is_address("/Users/me/a:b.png"));
        assert!(!is_address("C:\\Users\\a.png"));
        assert!(!is_address("plain.png"));
    }

    #[test]
    fn an_ipad_keyboards_keys_are_eguis() {
        assert_eq!(hid_key(0x04), Some(egui::Key::A));
        assert_eq!(hid_key(0x1D), Some(egui::Key::Z));
        assert_eq!(hid_key(0x1E), Some(egui::Key::Num1));
        assert_eq!(hid_key(0x27), Some(egui::Key::Num0));
        assert_eq!(hid_key(0x52), Some(egui::Key::ArrowUp));
        assert_eq!(hid_key(0x45), Some(egui::Key::F12));
        assert_eq!(hid_key(0xE3), None, "Cmd alone is a modifier");
        let cmd = hid_modifiers(1 << 20);
        assert!(cmd.command && cmd.mac_cmd && !cmd.ctrl);
        let ctrl = hid_modifiers(1 << 18);
        assert!(ctrl.ctrl && !ctrl.command, "Ctrl stays Ctrl, as on the Mac");
        // letters type (Korean too), shortcuts and keys that type nothing don't
        assert!(!hid_takes(egui::Key::A, egui::Modifiers::NONE));
        assert!(!hid_takes(egui::Key::Backspace, egui::Modifiers::NONE));
        assert!(hid_takes(egui::Key::A, cmd));
        assert!(hid_takes(egui::Key::Num1, ctrl));
        assert!(hid_takes(egui::Key::Escape, egui::Modifiers::NONE));
        assert!(hid_takes(egui::Key::Enter, egui::Modifiers::SHIFT));
        assert_eq!(
            hid_events(egui::Key::C, cmd, true, || None),
            vec![egui::Event::Copy]
        );
        let paste = hid_events(egui::Key::V, cmd, true, || Some("a\r\nb".into()));
        assert_eq!(paste[0], egui::Event::Paste("a\nb".into()));
        assert!(matches!(
            paste[1],
            egui::Event::Key {
                key: egui::Key::V,
                ..
            }
        ));
    }

    #[test]
    fn the_data_folder_is_under_the_home_folder_or_appdata() {
        let d = app_data_dir();
        assert!(
            d.ends_with("Workboard") || d.ends_with(".workboard"),
            "{:?}",
            d
        );
        if cfg!(target_os = "macos") {
            assert!(d.starts_with(home_dir()));
        }
    }
}

/// The system setting to reduce motion (Accessibility > Display): the
/// app's own movements stay off then.
#[cfg(all(target_os = "macos", not(test)))]
pub fn reduce_motion() -> bool {
    use objc::runtime::{Object, BOOL, NO};
    use objc::{class, msg_send, sel, sel_impl};
    unsafe {
        let ws: *mut Object = msg_send![class!(NSWorkspace), sharedWorkspace];
        if ws.is_null() {
            return false;
        }
        let on: BOOL = msg_send![ws, accessibilityDisplayShouldReduceMotion];
        on != NO
    }
}

/// iPad: the same setting (Accessibility > Motion).
#[cfg(all(target_os = "ios", not(test)))]
pub fn reduce_motion() -> bool {
    #[link(name = "UIKit", kind = "framework")]
    extern "C" {
        fn UIAccessibilityIsReduceMotionEnabled() -> bool;
    }
    // SAFETY: a plain UIKit function with no arguments
    unsafe { UIAccessibilityIsReduceMotionEnabled() }
}

#[cfg(any(not(any(target_os = "macos", target_os = "ios")), test))]
pub fn reduce_motion() -> bool {
    false
}
