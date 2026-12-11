// The Mac's menu bar icon (an NSStatusItem): the app's mark with the unread
// count beside it, and a menu with the Inbox, my tasks due today and
// overdue, the huddle I'm in (mute, leave), Settings, Open Workboard and
// Quit, like a
// Live Activity on the iPhone. The app works out what it shows (`Menu`,
// src/app/menubar.rs) and hands it over only when it changed; a pick in the
// menu waits here (`take_picked`) until the app's next frame, which it
// wakes. Off the Mac, and in tests, nothing is shown.

// (the menu's rows are drawn only on the Mac)
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

/// What the menu bar icon shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Menu {
    /// The unread count (the Dock badge's).
    pub unread: usize,
    /// My open tasks due today or before, the overdue ones first.
    pub due: Vec<DueTask>,
    /// How many more there are than `due` lists.
    pub more_due: usize,
    /// The huddle this computer is in.
    pub huddle: Option<HuddleRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DueTask {
    pub id: u64,
    pub name: String,
    pub overdue: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HuddleRow {
    /// Where it is ("#general", a person's name).
    pub place: String,
    pub muted: bool,
}

/// What a menu row does when picked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    OpenInbox,
    OpenToday,
    OpenTask(u64),
    SetMuted(bool),
    LeaveHuddle,
    OpenSettings,
    OpenApp,
    Quit,
}

impl Pick {
    /// Whether the app's window comes forward for it (mute and leave work
    /// from the menu alone).
    pub fn brings_forward(self) -> bool {
        !matches!(self, Pick::SetMuted(_) | Pick::LeaveHuddle)
    }
}

/// One row of the menu, its text translated.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    /// Grey text that does nothing.
    Label(String),
    Item(String, Pick),
    Separator,
}

/// The longest a task's name is shown in the menu, in characters.
const NAME_MAX: usize = 60;

/// The number beside the icon: none for nothing unread, "99+" past 99.
pub fn count_text(unread: usize) -> String {
    match unread {
        0 => String::new(),
        n if n > 99 => "99+".into(),
        n => n.to_string(),
    }
}

fn short(name: &str) -> String {
    if name.chars().count() <= NAME_MAX {
        name.to_string()
    } else {
        let mut s: String = name.chars().take(NAME_MAX - 1).collect();
        s.push('\u{2026}');
        s
    }
}

/// The menu's rows, top to bottom.
pub fn rows(m: &Menu) -> Vec<Row> {
    use crate::i18n::tr;
    let mut out = vec![];
    out.push(Row::Label(match m.unread {
        0 => tr("Nothing unread").to_string(),
        1 => tr("1 unread").to_string(),
        n => crate::trf!("{} unread", n),
    }));
    out.push(Row::Item(tr("Open Inbox").into(), Pick::OpenInbox));
    out.push(Row::Separator);
    if m.due.is_empty() {
        out.push(Row::Label(tr("No tasks due today").into()));
    } else {
        for (overdue, head) in [(true, tr("Overdue")), (false, tr("Due today"))] {
            let group: Vec<&DueTask> = m.due.iter().filter(|t| t.overdue == overdue).collect();
            if group.is_empty() {
                continue;
            }
            out.push(Row::Label(head.into()));
            for t in group {
                out.push(Row::Item(short(&t.name), Pick::OpenTask(t.id)));
            }
        }
        if m.more_due > 0 {
            out.push(Row::Item(
                crate::trf!("{} more\u{2026}", m.more_due),
                Pick::OpenToday,
            ));
        }
    }
    if let Some(h) = &m.huddle {
        out.push(Row::Separator);
        out.push(Row::Label(crate::trf!("Huddle in {}", h.place)));
        out.push(if h.muted {
            Row::Item(tr("Unmute").into(), Pick::SetMuted(false))
        } else {
            Row::Item(tr("Mute").into(), Pick::SetMuted(true))
        });
        out.push(Row::Item(tr("Leave huddle").into(), Pick::LeaveHuddle));
    }
    out.push(Row::Separator);
    out.push(Row::Item(tr("Settings\u{2026}").into(), Pick::OpenSettings));
    out.push(Row::Item(tr("Open Workboard").into(), Pick::OpenApp));
    out.push(Row::Item(tr("Quit Workboard").into(), Pick::Quit));
    out
}

/// Shows the icon with `menu`, or takes it away (None). Call on the main
/// thread; the app calls it only when what it shows changed.
pub fn show(menu: Option<&Menu>) {
    #[cfg(all(target_os = "macos", not(test)))]
    mac::show(menu);
    #[cfg(not(all(target_os = "macos", not(test))))]
    let _ = menu;
}

/// What was picked in the menu since the last call.
pub fn take_picked() -> Vec<Pick> {
    #[cfg(all(target_os = "macos", not(test)))]
    return mac::take_picked();
    #[cfg(not(all(target_os = "macos", not(test))))]
    vec![]
}

/// Redraw this context when something is picked.
pub fn wake(ctx: &egui::Context) {
    #[cfg(all(target_os = "macos", not(test)))]
    mac::wake(ctx);
    #[cfg(not(all(target_os = "macos", not(test))))]
    let _ = ctx;
}

// objc 0.2's macros check a cfg this crate doesn't declare
#[cfg(all(target_os = "macos", not(test)))]
#[allow(unexpected_cfgs)]
mod mac {
    use super::{rows, Menu, Pick, Row};
    use objc::declare::ClassDecl;
    use objc::runtime::{Class, Object, Sel, NO, YES};
    use objc::{class, msg_send, sel, sel_impl};
    use std::cell::RefCell;
    use std::ptr::null_mut;
    use std::sync::{Mutex, OnceLock};

    static PICKED: Mutex<Vec<Pick>> = Mutex::new(Vec::new());
    static WAKE: OnceLock<egui::Context> = OnceLock::new();

    /// The status item and the menu target (kept for the life of the app),
    /// and what each row's tag stands for.
    struct State {
        item: *mut Object,
        target: *mut Object,
        picks: Vec<Pick>,
    }

    thread_local! {
        static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Size {
        width: f64,
        height: f64,
    }

    unsafe impl objc::Encode for Size {
        fn encode() -> objc::Encoding {
            // SAFETY: CGSize's encoding on 64-bit systems
            unsafe { objc::Encoding::from_str("{CGSize=dd}") }
        }
    }

    pub fn wake(ctx: &egui::Context) {
        let _ = WAKE.set(ctx.clone());
    }

    pub fn take_picked() -> Vec<Pick> {
        std::mem::take(&mut *PICKED.lock().unwrap_or_else(|e| e.into_inner()))
    }

    extern "C" fn picked(_this: &Object, _cmd: Sel, sender: *mut Object) {
        // SAFETY: AppKit calls this on the main thread with the menu item
        unsafe {
            let tag: isize = msg_send![sender, tag];
            let pick = STATE.with(|s| {
                s.borrow()
                    .as_ref()
                    .and_then(|s| s.picks.get(tag as usize).copied())
            });
            let Some(pick) = pick else {
                return;
            };
            if pick.brings_forward() {
                let app: *mut Object = msg_send![class!(NSApplication), sharedApplication];
                let _: () = msg_send![app, unhide: null_mut::<Object>()];
                let _: () = msg_send![app, activateIgnoringOtherApps: YES];
            }
            PICKED.lock().unwrap_or_else(|e| e.into_inner()).push(pick);
        }
        if let Some(ctx) = WAKE.get() {
            ctx.request_repaint();
        }
    }

    unsafe fn ns(s: &str) -> *mut Object {
        let c = std::ffi::CString::new(s.replace('\0', "")).unwrap_or_default();
        msg_send![class!(NSString), stringWithUTF8String: c.as_ptr()]
    }

    /// The app's mark ("W into a check", Resources/AppIcon.svg) alone, as a
    /// template image: macOS colours it to suit the menu bar.
    unsafe fn icon() -> *mut Object {
        use resvg::{tiny_skia, usvg};
        const SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="180 245 680 510"><polyline points="250,450 352,680 470,486 588,680 790,330" fill="none" stroke="black" stroke-width="84" stroke-linecap="round" stroke-linejoin="round"/></svg>"#;
        // 18 points high, drawn at twice that for Retina screens
        let (w, h) = (48u32, 36u32);
        let Ok(tree) = usvg::Tree::from_str(SVG, &usvg::Options::default()) else {
            return null_mut();
        };
        let Some(mut pm) = tiny_skia::Pixmap::new(w, h) else {
            return null_mut();
        };
        let scale = h as f32 / tree.size().height();
        resvg::render(
            &tree,
            tiny_skia::Transform::from_scale(scale, scale),
            &mut pm.as_mut(),
        );
        // only the coverage counts in a template image: black, premultiplied
        let Some(img) = image::RgbaImage::from_raw(w, h, pm.take()) else {
            return null_mut();
        };
        let mut png = std::io::Cursor::new(Vec::new());
        if img.write_to(&mut png, image::ImageFormat::Png).is_err() {
            return null_mut();
        }
        let bytes = png.into_inner();
        let data: *mut Object =
            msg_send![class!(NSData), dataWithBytes: bytes.as_ptr() length: bytes.len()];
        let image: *mut Object = msg_send![class!(NSImage), alloc];
        let image: *mut Object = msg_send![image, initWithData: data];
        if image.is_null() {
            return null_mut();
        }
        let size = Size {
            width: w as f64 / 2.0,
            height: h as f64 / 2.0,
        };
        let _: () = msg_send![image, setSize: size];
        let _: () = msg_send![image, setTemplate: YES];
        image
    }

    unsafe fn target() -> *mut Object {
        let cls = match Class::get("WorkboardMenuBarTarget") {
            Some(c) => c,
            None => {
                let Some(mut decl) = ClassDecl::new("WorkboardMenuBarTarget", class!(NSObject))
                else {
                    return null_mut();
                };
                decl.add_method(
                    sel!(menuPicked:),
                    picked as extern "C" fn(&Object, Sel, *mut Object),
                );
                decl.register()
            }
        };
        msg_send![cls, new]
    }

    pub fn show(menu: Option<&Menu>) {
        // SAFETY: AppKit calls on the main thread (the app draws there)
        unsafe {
            let main: objc::runtime::BOOL = msg_send![class!(NSThread), isMainThread];
            if main == NO {
                return;
            }
            let Some(menu) = menu else {
                if let Some(s) = STATE.with(|s| s.borrow_mut().take()) {
                    let bar: *mut Object = msg_send![class!(NSStatusBar), systemStatusBar];
                    let _: () = msg_send![bar, removeStatusItem: s.item];
                    let _: () = msg_send![s.item, release];
                    // the target stays: a menu still open may call it
                }
                return;
            };
            if STATE.with(|s| s.borrow().is_none()) {
                let bar: *mut Object = msg_send![class!(NSStatusBar), systemStatusBar];
                // NSVariableStatusItemLength
                let item: *mut Object = msg_send![bar, statusItemWithLength: -1.0f64];
                if item.is_null() {
                    return;
                }
                let _: *mut Object = msg_send![item, retain];
                let button: *mut Object = msg_send![item, button];
                if !button.is_null() {
                    let image = icon();
                    if !image.is_null() {
                        let _: () = msg_send![button, setImage: image];
                        let _: () = msg_send![image, release];
                    }
                    // NSImageLeft: the count after the mark
                    let _: () = msg_send![button, setImagePosition: 2isize];
                    let _: () = msg_send![button, setToolTip: ns("Workboard")];
                }
                let target = STATE
                    .with(|s| s.borrow().as_ref().map(|s| s.target))
                    .unwrap_or_else(|| target());
                STATE.with(|s| {
                    *s.borrow_mut() = Some(State {
                        item,
                        target,
                        picks: vec![],
                    })
                });
            }
            let (item, target) = STATE.with(|s| {
                let s = s.borrow();
                let s = s.as_ref().expect("made above");
                (s.item, s.target)
            });
            let button: *mut Object = msg_send![item, button];
            if !button.is_null() {
                let count = super::count_text(menu.unread);
                // a space between the mark and the number
                let title = if count.is_empty() {
                    String::new()
                } else {
                    format!(" {}", count)
                };
                let _: () = msg_send![button, setTitle: ns(&title)];
            }
            let m: *mut Object = msg_send![class!(NSMenu), new];
            let _: () = msg_send![m, setAutoenablesItems: NO];
            let mut picks = vec![];
            for row in rows(menu) {
                let mi: *mut Object = match &row {
                    Row::Separator => {
                        let s: *mut Object = msg_send![class!(NSMenuItem), separatorItem];
                        let _: () = msg_send![m, addItem: s];
                        continue;
                    }
                    Row::Label(text) | Row::Item(text, _) => {
                        let mi: *mut Object = msg_send![class!(NSMenuItem), alloc];
                        msg_send![mi, initWithTitle: ns(text) action: null_mut::<Object>() keyEquivalent: ns("")]
                    }
                };
                match row {
                    Row::Item(_, pick) => {
                        let _: () = msg_send![mi, setTag: picks.len() as isize];
                        let _: () = msg_send![mi, setTarget: target];
                        let _: () = msg_send![mi, setAction: sel!(menuPicked:)];
                        picks.push(pick);
                    }
                    _ => {
                        let _: () = msg_send![mi, setEnabled: NO];
                    }
                }
                let _: () = msg_send![m, addItem: mi];
                let _: () = msg_send![mi, release];
            }
            let _: () = msg_send![item, setMenu: m];
            let _: () = msg_send![m, release];
            STATE.with(|s| {
                if let Some(s) = s.borrow_mut().as_mut() {
                    s.picks = picks;
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(id: u64, name: &str, overdue: bool) -> DueTask {
        DueTask {
            id,
            name: name.into(),
            overdue,
        }
    }

    #[test]
    fn the_count_beside_the_icon_is_none_for_nothing_and_stops_at_99() {
        assert_eq!(count_text(0), "");
        assert_eq!(count_text(7), "7");
        assert_eq!(count_text(99), "99");
        assert_eq!(count_text(100), "99+");
    }

    #[test]
    fn an_empty_menu_says_so_and_still_opens_and_quits() {
        let r = rows(&Menu::default());
        assert_eq!(r[0], Row::Label("Nothing unread".into()));
        assert_eq!(r[1], Row::Item("Open Inbox".into(), Pick::OpenInbox));
        assert!(r.contains(&Row::Label("No tasks due today".into())));
        assert!(!r
            .iter()
            .any(|x| matches!(x, Row::Item(_, Pick::LeaveHuddle))));
        let n = r.len();
        assert_eq!(
            r[n - 3],
            Row::Item("Settings\u{2026}".into(), Pick::OpenSettings)
        );
        assert!(Pick::OpenSettings.brings_forward());
        assert_eq!(r[n - 2], Row::Item("Open Workboard".into(), Pick::OpenApp));
        assert_eq!(r[n - 1], Row::Item("Quit Workboard".into(), Pick::Quit));
    }

    #[test]
    fn tasks_are_grouped_overdue_first_and_open_when_picked() {
        let m = Menu {
            unread: 3,
            due: vec![task(1, "Late one", true), task(2, "Today one", false)],
            more_due: 4,
            huddle: None,
        };
        let r = rows(&m);
        assert_eq!(r[0], Row::Label("3 unread".into()));
        let at = |row: &Row| r.iter().position(|x| x == row).unwrap();
        let overdue = at(&Row::Label("Overdue".into()));
        let late = at(&Row::Item("Late one".into(), Pick::OpenTask(1)));
        let today = at(&Row::Label("Due today".into()));
        let today_task = at(&Row::Item("Today one".into(), Pick::OpenTask(2)));
        assert!(overdue < late && late < today && today < today_task);
        assert!(r.contains(&Row::Item("4 more\u{2026}".into(), Pick::OpenToday)));
    }

    #[test]
    fn a_long_task_name_is_cut_short() {
        let long = "x".repeat(200);
        let r = rows(&Menu {
            due: vec![task(1, &long, false)],
            ..Default::default()
        });
        let shown = r
            .iter()
            .find_map(|x| match x {
                Row::Item(t, Pick::OpenTask(1)) => Some(t.clone()),
                _ => None,
            })
            .unwrap();
        assert_eq!(shown.chars().count(), NAME_MAX);
        assert!(shown.ends_with('\u{2026}'));
    }

    #[test]
    fn the_huddle_offers_mute_or_unmute_and_leave() {
        let mut m = Menu {
            huddle: Some(HuddleRow {
                place: "#general".into(),
                muted: false,
            }),
            ..Default::default()
        };
        let r = rows(&m);
        assert!(r.contains(&Row::Label("Huddle in #general".into())));
        assert!(r.contains(&Row::Item("Mute".into(), Pick::SetMuted(true))));
        assert!(r.contains(&Row::Item("Leave huddle".into(), Pick::LeaveHuddle)));
        m.huddle.as_mut().unwrap().muted = true;
        assert!(rows(&m).contains(&Row::Item("Unmute".into(), Pick::SetMuted(false))));
        assert!(!Pick::SetMuted(true).brings_forward());
        assert!(!Pick::LeaveHuddle.brings_forward());
        assert!(Pick::OpenTask(1).brings_forward());
    }

    #[test]
    fn the_menu_is_in_korean_when_korean_is_on() {
        crate::i18n::set_lang(crate::i18n::Lang::Ko);
        let r = rows(&Menu {
            unread: 2,
            ..Default::default()
        });
        crate::i18n::set_lang(crate::i18n::Lang::En);
        assert_eq!(r[0], Row::Label("읽지 않음 2개".into()));
        assert_eq!(r[1], Row::Item("받은 편지함 열기".into(), Pick::OpenInbox));
    }
}
