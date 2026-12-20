// The quick add shortcut: a key combination that works in every app and
// brings up Create Task (src/app/quick_add_key.rs). macOS takes it with
// Carbon's RegisterEventHotKey, which needs no Accessibility permission
// (an NSEvent global monitor would). The press arrives on the main thread
// and waits here until the app takes it on its next frame, as links do
// (src/links.rs). Other systems: not yet, the setting isn't shown there.

use std::sync::Mutex;

/// Whether this computer can have the shortcut (tests act as a Mac).
pub const SUPPORTED: bool = cfg!(any(target_os = "macos", test));

/// A key with the modifiers held for it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Shortcut {
    pub key: egui::Key,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// Command on a Mac.
    pub cmd: bool,
}

/// Control+Option+T (T for task, as Option+T inside the app).
/// Control+Option+Space would be the usual pick, but macOS uses it to
/// switch input sources, which Korean typing relies on.
pub const DEFAULT: Shortcut = Shortcut {
    key: egui::Key::T,
    ctrl: true,
    alt: true,
    shift: false,
    cmd: false,
};

/// Why a shortcut can't be used.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Problem {
    /// No Control, Option or Command: it would take a key used for typing.
    NeedsModifier,
    /// Command (and maybe Shift) with one key: nearly every app uses those.
    CommandOnly,
    /// A key the system can't take as a shortcut.
    Unsupported,
    /// macOS or another app has it already.
    Taken,
}

impl Shortcut {
    /// The shortcut for a key pressed with these modifiers.
    pub fn from_press(key: egui::Key, m: egui::Modifiers) -> Self {
        Shortcut {
            key,
            ctrl: m.ctrl,
            alt: m.alt,
            shift: m.shift,
            cmd: m.mac_cmd,
        }
    }

    /// As saved: "ctrl+alt+T".
    pub fn to_text(self) -> String {
        let mut s = String::new();
        for (on, name) in [
            (self.ctrl, "ctrl"),
            (self.alt, "alt"),
            (self.shift, "shift"),
            (self.cmd, "cmd"),
        ] {
            if on {
                s.push_str(name);
                s.push('+');
            }
        }
        s.push_str(self.key.name());
        s
    }

    /// Read back what `to_text` wrote.
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim();
        // "+" is a key of its own ("Plus" when saved, but take it as typed)
        let (mods, key) = match s.strip_suffix("++") {
            Some(m) => (m, "+"),
            None => match s.rsplit_once('+') {
                Some((m, k)) => (m, k),
                None => ("", s),
            },
        };
        let key = key.trim();
        // "t" and "space" as well as "T" and "Space"
        let capital = key
            .chars()
            .next()
            .map(|c| c.to_uppercase().collect::<String>() + &key[c.len_utf8()..].to_lowercase());
        let mut sc = Shortcut {
            key: egui::Key::from_name(key).or_else(|| egui::Key::from_name(&capital?))?,
            ctrl: false,
            alt: false,
            shift: false,
            cmd: false,
        };
        for m in mods.split('+').map(str::trim).filter(|m| !m.is_empty()) {
            match m.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => sc.ctrl = true,
                "alt" | "option" | "opt" => sc.alt = true,
                "shift" => sc.shift = true,
                "cmd" | "command" | "super" | "win" => sc.cmd = true,
                _ => return None,
            }
        }
        Some(sc)
    }

    /// As people read it: "⌃⌥T" on a Mac, "Ctrl+Alt+T" elsewhere.
    pub fn label(self) -> String {
        let key = match self.key {
            egui::Key::Space => "Space",
            k => k.symbol_or_name(),
        };
        if crate::os::apple_keys() {
            let mut s = String::new();
            for (on, sym) in [
                (self.ctrl, '\u{2303}'),
                (self.alt, '\u{2325}'),
                (self.shift, '\u{21E7}'),
                (self.cmd, '\u{2318}'),
            ] {
                if on {
                    s.push(sym);
                }
            }
            s + key
        } else {
            let mut s = String::new();
            for (on, name) in [
                (self.ctrl, "Ctrl+"),
                (self.alt, "Alt+"),
                (self.shift, "Shift+"),
                (self.cmd, "Win+"),
            ] {
                if on {
                    s.push_str(name);
                }
            }
            s + key
        }
    }

    /// What is wrong with it before asking the system, if anything.
    pub fn problem(self) -> Option<Problem> {
        if key_code(self.key).is_none() {
            Some(Problem::Unsupported)
        } else if !(self.ctrl || self.alt || self.cmd) {
            Some(Problem::NeedsModifier)
        } else if self.cmd && !self.ctrl && !self.alt && !is_function_key(self.key) {
            Some(Problem::CommandOnly)
        } else {
            None
        }
    }

    /// Carbon's modifier flags (cmdKey, shiftKey, optionKey, controlKey).
    #[cfg_attr(any(not(target_os = "macos"), test), allow(dead_code))]
    fn carbon_mods(self) -> u32 {
        (if self.cmd { 0x100 } else { 0 })
            | (if self.shift { 0x200 } else { 0 })
            | (if self.alt { 0x800 } else { 0 })
            | (if self.ctrl { 0x1000 } else { 0 })
    }
}

fn is_function_key(k: egui::Key) -> bool {
    k.name().starts_with('F') && k.name().len() > 1 && k.name()[1..].parse::<u8>().is_ok()
}

/// The Mac's virtual key code for `key` (where the key sits on a US
/// keyboard, so Korean or other layouts press the same place).
pub fn key_code(key: egui::Key) -> Option<u32> {
    use egui::Key::*;
    Some(match key {
        A => 0x00,
        S => 0x01,
        D => 0x02,
        F => 0x03,
        H => 0x04,
        G => 0x05,
        Z => 0x06,
        X => 0x07,
        C => 0x08,
        V => 0x09,
        B => 0x0B,
        Q => 0x0C,
        W => 0x0D,
        E => 0x0E,
        R => 0x0F,
        Y => 0x10,
        T => 0x11,
        Num1 => 0x12,
        Num2 => 0x13,
        Num3 => 0x14,
        Num4 => 0x15,
        Num6 => 0x16,
        Num5 => 0x17,
        Equals => 0x18,
        Num9 => 0x19,
        Num7 => 0x1A,
        Minus => 0x1B,
        Num8 => 0x1C,
        Num0 => 0x1D,
        CloseBracket => 0x1E,
        O => 0x1F,
        U => 0x20,
        OpenBracket => 0x21,
        I => 0x22,
        P => 0x23,
        Enter => 0x24,
        L => 0x25,
        J => 0x26,
        Quote => 0x27,
        K => 0x28,
        Semicolon => 0x29,
        Backslash => 0x2A,
        Comma => 0x2B,
        Slash => 0x2C,
        N => 0x2D,
        M => 0x2E,
        Period => 0x2F,
        Tab => 0x30,
        Space => 0x31,
        Backtick => 0x32,
        Backspace => 0x33,
        F1 => 0x7A,
        F2 => 0x78,
        F3 => 0x63,
        F4 => 0x76,
        F5 => 0x60,
        F6 => 0x61,
        F7 => 0x62,
        F8 => 0x64,
        F9 => 0x65,
        F10 => 0x6D,
        F11 => 0x67,
        F12 => 0x6F,
        F13 => 0x69,
        F14 => 0x6B,
        F15 => 0x71,
        F16 => 0x6A,
        F17 => 0x40,
        F18 => 0x4F,
        F19 => 0x50,
        F20 => 0x5A,
        Home => 0x73,
        PageUp => 0x74,
        Delete => 0x75,
        End => 0x77,
        PageDown => 0x79,
        ArrowLeft => 0x7B,
        ArrowRight => 0x7C,
        ArrowDown => 0x7D,
        ArrowUp => 0x7E,
        _ => return None,
    })
}

/// The shortcut as set on this computer: on or off, and which keys.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Setting {
    pub on: bool,
    pub shortcut: Shortcut,
}

impl Default for Setting {
    fn default() -> Self {
        Setting {
            on: true,
            shortcut: DEFAULT,
        }
    }
}

impl Setting {
    /// As saved: "on ctrl+alt+T" or "off ctrl+alt+T".
    pub fn to_text(self) -> String {
        format!(
            "{} {}",
            if self.on { "on" } else { "off" },
            self.shortcut.to_text()
        )
    }

    /// Read back what `to_text` wrote; anything else is the default.
    pub fn parse(s: &str) -> Self {
        let s = s.trim();
        let (on, rest) = match s.split_once(' ') {
            Some(("on", r)) => (true, r),
            Some(("off", r)) => (false, r),
            _ => return Setting::default(),
        };
        match Shortcut::parse(rest) {
            Some(shortcut) if shortcut.problem().is_none() => Setting { on, shortcut },
            _ => Setting {
                on,
                shortcut: DEFAULT,
            },
        }
    }

    fn path() -> std::path::PathBuf {
        crate::model::Data::dir().join("quick-add-shortcut")
    }

    /// This computer's setting (never sent to the team).
    pub fn load() -> Self {
        wb_fs::read_to_string(Self::path())
            .map(|s| Self::parse(&s))
            .unwrap_or_default()
    }

    pub fn save(self) {
        let _ = crate::model::write_file_atomic(&Self::path(), self.to_text().as_bytes());
    }
}

// ------------------------------------------------------------ presses

static WAKE: Mutex<Option<egui::Context>> = Mutex::new(None);

#[cfg(not(test))]
static PENDING: Mutex<Option<bool>> = Mutex::new(None);

/// The press not taken yet (whether the app was in front then). Tests run
/// side by side in one process: there each test thread keeps its own.
#[cfg(not(test))]
fn pending<R>(f: impl FnOnce(&mut Option<bool>) -> R) -> R {
    f(&mut PENDING.lock().unwrap())
}

#[cfg(test)]
fn pending<R>(f: impl FnOnce(&mut Option<bool>) -> R) -> R {
    thread_local! {
        static PENDING: std::cell::RefCell<Option<bool>> = const { std::cell::RefCell::new(None) };
    }
    PENDING.with(|p| f(&mut p.borrow_mut()))
}

/// The shortcut was pressed; `front`: Workboard was the active app.
pub fn pressed(front: bool) {
    pending(|p| {
        // pressed twice before a frame: in front only if it was the first time
        *p = Some(p.unwrap_or(front) && front);
    });
    if let Some(ctx) = WAKE.lock().unwrap().as_ref() {
        ctx.request_repaint();
    }
}

/// Redraw this context when the shortcut is pressed.
pub fn wake(ctx: &egui::Context) {
    *WAKE.lock().unwrap() = Some(ctx.clone());
}

/// A press not taken yet: Some(whether Workboard was in front then).
pub fn take() -> Option<bool> {
    pending(|p| p.take())
}

// ------------------------------------------------------------ the system

/// Make `sc` the system-wide shortcut, in place of the one before; None:
/// no shortcut.
pub fn register(sc: Option<Shortcut>) -> Result<(), Problem> {
    if let Some(p) = sc.and_then(Shortcut::problem) {
        let _ = imp::register(None);
        return Err(p);
    }
    imp::register(sc)
}

/// Put Workboard in front of the app being used.
pub fn bring_forward() {
    imp::bring_forward();
}

/// Step back so the app used before Workboard is in front again.
pub fn go_back() {
    imp::go_back();
}

#[cfg(test)]
pub use imp::{fake_taken, registered};

#[cfg(test)]
mod imp {
    use super::*;
    use std::cell::Cell;

    thread_local! {
        static REGISTERED: Cell<Option<Shortcut>> = const { Cell::new(None) };
        static TAKEN: Cell<Option<Shortcut>> = const { Cell::new(None) };
    }

    /// Act as if macOS or another app had `sc`.
    pub fn fake_taken(sc: Option<Shortcut>) {
        TAKEN.with(|t| t.set(sc));
    }

    /// What this test's app has registered now.
    pub fn registered() -> Option<Shortcut> {
        REGISTERED.with(|r| r.get())
    }

    pub fn register(sc: Option<Shortcut>) -> Result<(), Problem> {
        REGISTERED.with(|r| r.set(None));
        if sc.is_some() && TAKEN.with(|t| t.get()) == sc {
            return Err(Problem::Taken);
        }
        REGISTERED.with(|r| r.set(sc));
        Ok(())
    }

    pub fn bring_forward() {}

    pub fn go_back() {}
}

#[cfg(all(target_os = "macos", not(test)))]
mod imp {
    use super::*;
    use objc::runtime::{Object, BOOL, YES};
    use objc::{class, msg_send, sel, sel_impl};
    use std::ffi::c_void;
    use std::ptr::null_mut;

    #[repr(C)]
    struct EventTypeSpec {
        class: u32,
        kind: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct EventHotKeyId {
        signature: u32,
        id: u32,
    }

    type Handler = extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> i32;

    #[link(name = "Carbon", kind = "framework")]
    extern "C" {
        fn GetEventDispatcherTarget() -> *mut c_void;
        fn InstallEventHandler(
            target: *mut c_void,
            handler: Handler,
            count: usize,
            list: *const EventTypeSpec,
            user_data: *mut c_void,
            out: *mut *mut c_void,
        ) -> i32;
        fn RegisterEventHotKey(
            code: u32,
            mods: u32,
            id: EventHotKeyId,
            target: *mut c_void,
            options: u32,
            out: *mut *mut c_void,
        ) -> i32;
        fn UnregisterEventHotKey(hot_key: *mut c_void) -> i32;
        fn CopySymbolicHotKeys(out: *mut *mut c_void) -> i32;
    }

    /// kEventClassKeyboard
    const KEYBOARD: u32 = u32::from_be_bytes(*b"keyb");
    /// kEventHotKeyPressed
    const HOT_KEY_PRESSED: u32 = 5;
    /// kEventHotKeyExclusive: fail if another app has it
    const EXCLUSIVE: u32 = 1;
    /// 'WkBd': ours among the app's hot keys
    const SIGNATURE: u32 = u32::from_be_bytes(*b"WkBd");

    /// The registered EventHotKeyRef (0: none).
    static CURRENT: Mutex<usize> = Mutex::new(0);

    fn ns_app() -> *mut Object {
        unsafe { msg_send![class!(NSApplication), sharedApplication] }
    }

    fn app_active() -> bool {
        let active: BOOL = unsafe { msg_send![ns_app(), isActive] };
        active == YES
    }

    extern "C" fn on_hot_key(_: *mut c_void, _: *mut c_void, _: *mut c_void) -> i32 {
        let front = app_active();
        // right away, while macOS still counts this as the person's doing
        bring_forward();
        pressed(front);
        0
    }

    fn listen_once() {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| unsafe {
            let spec = EventTypeSpec {
                class: KEYBOARD,
                kind: HOT_KEY_PRESSED,
            };
            InstallEventHandler(
                GetEventDispatcherTarget(),
                on_hot_key,
                1,
                &spec,
                null_mut(),
                null_mut(),
            );
        });
    }

    /// Whether a macOS shortcut (System Settings > Keyboard > Keyboard
    /// Shortcuts, turned on) is these keys.
    fn taken_by_system(code: u32, mods: u32) -> bool {
        unsafe {
            let mut list: *mut c_void = null_mut();
            if CopySymbolicHotKeys(&mut list) != 0 || list.is_null() {
                return false;
            }
            // a CFArray of CFDictionary is an NSArray of NSDictionary
            let list = list as *mut Object;
            let key = |s: &[u8]| -> *mut Object {
                msg_send![class!(NSString), stringWithUTF8String: s.as_ptr()]
            };
            let (k_code, k_mods, k_on) = (
                key(b"kHISymbolicHotKeyCode\0"),
                key(b"kHISymbolicHotKeyModifiers\0"),
                key(b"kHISymbolicHotKeyEnabled\0"),
            );
            let n: usize = msg_send![list, count];
            let mut taken = false;
            for i in 0..n {
                let d: *mut Object = msg_send![list, objectAtIndex: i];
                let c: *mut Object = msg_send![d, objectForKey: k_code];
                let m: *mut Object = msg_send![d, objectForKey: k_mods];
                let on: *mut Object = msg_send![d, objectForKey: k_on];
                if c.is_null() || m.is_null() || on.is_null() {
                    continue;
                }
                let c: i64 = msg_send![c, longLongValue];
                let m: i64 = msg_send![m, longLongValue];
                let on: BOOL = msg_send![on, boolValue];
                if on == YES && c == code as i64 && m == mods as i64 {
                    taken = true;
                    break;
                }
            }
            let _: () = msg_send![list, release];
            taken
        }
    }

    pub fn register(sc: Option<Shortcut>) -> Result<(), Problem> {
        listen_once();
        let mut cur = CURRENT.lock().unwrap();
        if *cur != 0 {
            unsafe { UnregisterEventHotKey(*cur as *mut c_void) };
            *cur = 0;
        }
        let Some(sc) = sc else {
            return Ok(());
        };
        let Some(code) = key_code(sc.key) else {
            return Err(Problem::Unsupported);
        };
        let mods = sc.carbon_mods();
        if taken_by_system(code, mods) {
            return Err(Problem::Taken);
        }
        let mut hot_key: *mut c_void = null_mut();
        let id = EventHotKeyId {
            signature: SIGNATURE,
            id: 1,
        };
        let status = unsafe {
            RegisterEventHotKey(
                code,
                mods,
                id,
                GetEventDispatcherTarget(),
                EXCLUSIVE,
                &mut hot_key,
            )
        };
        if status != 0 || hot_key.is_null() {
            // eventHotKeyExistsErr (another app), or any other refusal
            return Err(Problem::Taken);
        }
        *cur = hot_key as usize;
        Ok(())
    }

    pub fn bring_forward() {
        unsafe {
            let app = ns_app();
            let _: () = msg_send![app, unhideWithoutActivation];
            let _: () = msg_send![app, activateIgnoringOtherApps: YES];
        }
    }

    pub fn go_back() {
        if app_active() {
            // hiding the app hands the front to the app used before it
            let nil: *mut Object = null_mut();
            let _: () = unsafe { msg_send![ns_app(), hide: nil] };
        }
    }
}

#[cfg(all(not(target_os = "macos"), not(test)))]
mod imp {
    use super::*;

    pub fn register(_: Option<Shortcut>) -> Result<(), Problem> {
        Ok(())
    }

    pub fn bring_forward() {}

    pub fn go_back() {}
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sc(key: egui::Key, ctrl: bool, alt: bool, shift: bool, cmd: bool) -> Shortcut {
        Shortcut {
            key,
            ctrl,
            alt,
            shift,
            cmd,
        }
    }

    #[test]
    fn shortcuts_are_saved_and_read_back() {
        use egui::Key::*;
        for s in [
            DEFAULT,
            sc(Space, true, true, false, false),
            sc(Plus, false, true, true, false),
            sc(Num1, true, false, false, true),
            sc(F5, false, false, false, true),
            sc(ArrowUp, true, true, true, true),
            sc(Slash, true, false, false, false),
        ] {
            assert_eq!(Shortcut::parse(&s.to_text()), Some(s), "{}", s.to_text());
        }
        assert_eq!(DEFAULT.to_text(), "ctrl+alt+T");
        // written by hand
        assert_eq!(
            Shortcut::parse(" Control + Option + space "),
            Some(sc(Space, true, true, false, false))
        );
        assert_eq!(
            Shortcut::parse("cmd+shift+t"),
            Some(sc(T, false, false, true, true))
        );
        assert_eq!(
            Shortcut::parse("alt++"),
            Some(sc(Plus, false, true, false, false))
        );
        assert_eq!(Shortcut::parse("hyper+T"), None);
        assert_eq!(Shortcut::parse("ctrl+Nothing"), None);
        assert_eq!(Shortcut::parse(""), None);
    }

    #[test]
    fn the_setting_is_saved_and_read_back() {
        let s = Setting {
            on: false,
            shortcut: sc(egui::Key::K, true, false, true, false),
        };
        assert_eq!(s.to_text(), "off ctrl+shift+K");
        assert_eq!(Setting::parse(&s.to_text()), s);
        assert_eq!(Setting::parse("on ctrl+alt+T\n"), Setting::default());
        // nothing saved yet, or something unreadable: on, with the default
        assert_eq!(Setting::parse(""), Setting::default());
        assert_eq!(Setting::parse("maybe ctrl+T"), Setting::default());
        // keys that couldn't be a shortcut keep the on/off and take the default
        assert_eq!(
            Setting::parse("off T"),
            Setting {
                on: false,
                shortcut: DEFAULT
            }
        );
    }

    #[test]
    fn shortcuts_that_would_get_in_the_way_are_refused() {
        use egui::Key::*;
        assert_eq!(DEFAULT.problem(), None);
        assert_eq!(
            sc(T, false, false, false, false).problem(),
            Some(Problem::NeedsModifier)
        );
        assert_eq!(
            sc(T, false, false, true, false).problem(),
            Some(Problem::NeedsModifier)
        );
        assert_eq!(
            sc(N, false, false, false, true).problem(),
            Some(Problem::CommandOnly)
        );
        assert_eq!(
            sc(N, false, false, true, true).problem(),
            Some(Problem::CommandOnly)
        );
        assert_eq!(sc(N, true, false, false, true).problem(), None);
        assert_eq!(sc(F6, false, false, false, true).problem(), None);
        assert_eq!(
            sc(Escape, true, true, false, false).problem(),
            Some(Problem::Unsupported)
        );
        assert_eq!(
            sc(Copy, true, false, false, false).problem(),
            Some(Problem::Unsupported)
        );
    }

    #[test]
    fn a_shortcut_reads_as_the_system_writes_it() {
        let s = sc(egui::Key::Space, true, true, true, true);
        if crate::os::apple_keys() {
            assert_eq!(DEFAULT.label(), "\u{2303}\u{2325}T");
            assert_eq!(s.label(), "\u{2303}\u{2325}\u{21E7}\u{2318}Space");
        } else {
            assert_eq!(DEFAULT.label(), "Ctrl+Alt+T");
            assert_eq!(s.label(), "Ctrl+Alt+Shift+Win+Space");
        }
    }

    #[test]
    fn presses_wait_for_the_app() {
        assert_eq!(take(), None);
        pressed(false);
        assert_eq!(take(), Some(false));
        assert_eq!(take(), None, "taken once");
        pressed(true);
        pressed(true);
        assert_eq!(take(), Some(true));
        pressed(false);
        pressed(true);
        assert_eq!(take(), Some(false), "from another app the first time");
    }

    #[test]
    fn modifiers_held_make_the_shortcut() {
        let m = egui::Modifiers {
            ctrl: true,
            alt: true,
            ..Default::default()
        };
        assert_eq!(Shortcut::from_press(egui::Key::T, m), DEFAULT);
        let m = egui::Modifiers {
            mac_cmd: true,
            command: true,
            shift: true,
            ..Default::default()
        };
        assert_eq!(
            Shortcut::from_press(egui::Key::J, m),
            sc(egui::Key::J, false, false, true, true)
        );
    }
}
