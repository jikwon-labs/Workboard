// Spotlight on the Mac: the workspace's tasks, docs, channels and
// whiteboards are handed to CoreSpotlight (CSSearchableIndex), so Spotlight
// finds them by name. What is handed over is worked out by the app
// (src/app/spotlight.rs); this file keeps the pure part (what changed since
// last time, item ids and the workboard:// links they open) and the calls
// into CoreSpotlight.
//
// Every item sits in a domain of its own data folder ("wb-" and a hash of
// Data::dir()), with the domain in front of its id ("wb-1a2b.../task/5"),
// so a copy run with WORKBOARD_HOME never mixes with the real one and its
// items go all at once. Choosing a result hands the app an NSUserActivity
// (CSSearchableItemActionType) through its delegate's
// application:continueUserActivity:restorationHandler:, which winit's
// delegate doesn't have: `listen` adds it, and the id turns into a
// workboard:// link that src/app/nav.rs opens (crate::links::arrived).
//
// CoreSpotlight is only asked in the installed app (a bundle with an
// identifier): runs from `cargo run` and tests hand nothing to Spotlight.

use std::collections::HashMap;

/// One thing Spotlight finds.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// What it is and its id, as in its link: "task/5", "doc/2",
    /// "channel/3", "whiteboard/4".
    pub id: String,
    pub title: String,
    /// The line under the title: a task's status, due date and place.
    pub desc: String,
    pub keywords: Vec<String>,
}

/// What goes to CoreSpotlight, in order.
#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    /// Add or update these items in the domain.
    Index(String, Vec<Item>),
    /// Remove these items (ids as in `Item::id`) from the domain.
    Remove(String, Vec<String>),
    /// Remove everything in the domain.
    RemoveAll(String),
}

/// The kinds of items Spotlight is given (the first part of `Item::id`).
const KINDS: [&str; 4] = ["task", "doc", "channel", "whiteboard"];

/// What to hand over to go from `old` (what was handed over last) to
/// `new`: the items new or changed, and the ids of those gone.
pub fn diff(old: &HashMap<String, Item>, new: &[Item]) -> (Vec<Item>, Vec<String>) {
    let changed: Vec<Item> = new
        .iter()
        .filter(|i| old.get(&i.id) != Some(*i))
        .cloned()
        .collect();
    let ids: std::collections::HashSet<&str> = new.iter().map(|i| i.id.as_str()).collect();
    let mut gone: Vec<String> = old
        .keys()
        .filter(|k| !ids.contains(k.as_str()))
        .cloned()
        .collect();
    gone.sort();
    (changed, gone)
}

/// The domain of a data folder: "wb-" and a hash of its path (FNV-1a,
/// which stays the same from one run to the next).
pub fn domain_for(dir: &std::path::Path) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in dir.to_string_lossy().as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("wb-{:016x}", h)
}

/// The domain of this run's data folder.
pub fn domain() -> String {
    domain_for(&crate::model::Data::dir())
}

/// The id CoreSpotlight keeps an item under.
pub fn unique_id(domain: &str, id: &str) -> String {
    format!("{}/{}", domain, id)
}

/// The workboard:// link a chosen result opens; None for one from another
/// data folder or one this app doesn't make.
pub fn link_for(domain: &str, unique: &str) -> Option<String> {
    let rest = unique.strip_prefix(domain)?.strip_prefix('/')?;
    let (kind, id) = rest.split_once('/')?;
    if !KINDS.contains(&kind) || id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(format!("workboard://{}/{}", kind, id))
}

/// Hand `op` to CoreSpotlight (one after the other, off the main thread).
#[cfg(all(target_os = "macos", not(test)))]
pub fn send(op: Op) {
    mac::send(op);
}

/// Tests keep what would go to CoreSpotlight, each test thread its own
/// (`sent`); nothing reaches the real index.
#[cfg(test)]
pub fn send(op: Op) {
    SENT.with(|s| s.borrow_mut().push(op));
}

#[cfg(not(any(target_os = "macos", test)))]
pub fn send(_op: Op) {}

#[cfg(test)]
thread_local! {
    static SENT: std::cell::RefCell<Vec<Op>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// What was sent since last asked (tests).
#[cfg(test)]
pub fn sent() -> Vec<Op> {
    SENT.with(|s| std::mem::take(&mut *s.borrow_mut()))
}

/// Take results chosen in Spotlight. Call once the event loop has made the
/// app's delegate (from App::new), which is before macOS hands over the
/// result that started the app.
#[cfg(all(target_os = "macos", not(test)))]
pub fn listen() {
    mac::listen();
}

#[cfg(not(all(target_os = "macos", not(test))))]
pub fn listen() {}

// objc 0.2's macros check a cfg this crate doesn't declare.
#[cfg(all(target_os = "macos", not(test)))]
#[allow(unexpected_cfgs)]
mod mac {
    use super::{Item, Op};
    use block::ConcreteBlock;
    use objc::runtime::{Class, Object, Sel, BOOL, NO, YES};
    use objc::{class, msg_send, sel, sel_impl};
    use std::sync::mpsc;
    use std::sync::OnceLock;

    #[link(name = "CoreSpotlight", kind = "framework")]
    extern "C" {
        static CSSearchableItemActionType: *mut Object;
        static CSSearchableItemActivityIdentifier: *mut Object;
    }

    /// Items handed over in one call at most.
    const BATCH: usize = 200;

    static QUEUE: OnceLock<Option<mpsc::Sender<Op>>> = OnceLock::new();

    pub fn send(op: Op) {
        let q = QUEUE.get_or_init(|| {
            if !bundled() {
                return None;
            }
            let (tx, rx) = mpsc::channel::<Op>();
            std::thread::Builder::new()
                .name("workboard-spotlight".into())
                .spawn(move || {
                    for op in rx {
                        objc::rc::autoreleasepool(|| run(op));
                    }
                })
                .ok()?;
            Some(tx)
        });
        if let Some(tx) = q {
            let _ = tx.send(op);
        }
    }

    /// The installed app: a bundle with an identifier, where CoreSpotlight
    /// keeps the items under the app.
    fn bundled() -> bool {
        unsafe {
            let main: *mut Object = msg_send![class!(NSBundle), mainBundle];
            if main.is_null() {
                return false;
            }
            let id: *mut Object = msg_send![main, bundleIdentifier];
            let path: *mut Object = msg_send![main, bundlePath];
            !id.is_null()
                && from_ns(path).is_some_and(|p| p.ends_with(".app"))
                && Class::get("CSSearchableIndex").is_some()
        }
    }

    unsafe fn from_ns(s: *mut Object) -> Option<String> {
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

    unsafe fn ns(s: &str) -> *mut Object {
        let alloc: *mut Object = msg_send![class!(NSString), alloc];
        // NSUTF8StringEncoding
        let made: *mut Object = msg_send![alloc, initWithBytes: s.as_ptr() as *const std::ffi::c_void length: s.len() encoding: 4usize];
        msg_send![made, autorelease]
    }

    unsafe fn ns_array(items: &[*mut Object]) -> *mut Object {
        msg_send![class!(NSArray), arrayWithObjects: items.as_ptr() count: items.len()]
    }

    /// Runs `call` with a completion handler and waits for it, so the next
    /// call starts after this one is done (a removal before an indexing).
    unsafe fn wait(call: impl FnOnce(&block::Block<(*mut Object,), ()>)) {
        let (tx, rx) = mpsc::channel::<()>();
        let done = ConcreteBlock::new(move |err: *mut Object| {
            if !err.is_null() {
                let text: *mut Object = msg_send![err, localizedDescription];
                eprintln!("Spotlight: {}", from_ns(text).unwrap_or_default());
            }
            let _ = tx.send(());
        })
        .copy();
        call(&done);
        let _ = rx.recv_timeout(std::time::Duration::from_secs(30));
    }

    unsafe fn searchable(domain: &str, i: &Item) -> *mut Object {
        let attrs: *mut Object = msg_send![class!(CSSearchableItemAttributeSet), alloc];
        let attrs: *mut Object = msg_send![attrs, initWithItemContentType: ns("public.content")];
        let attrs: *mut Object = msg_send![attrs, autorelease];
        let _: () = msg_send![attrs, setTitle: ns(&i.title)];
        let _: () = msg_send![attrs, setDisplayName: ns(&i.title)];
        if !i.desc.is_empty() {
            let _: () = msg_send![attrs, setContentDescription: ns(&i.desc)];
        }
        let words: Vec<*mut Object> = i.keywords.iter().map(|k| ns(k)).collect();
        let _: () = msg_send![attrs, setKeywords: ns_array(&words)];
        let item: *mut Object = msg_send![class!(CSSearchableItem), alloc];
        let item: *mut Object = msg_send![item, initWithUniqueIdentifier: ns(&super::unique_id(domain, &i.id)) domainIdentifier: ns(domain) attributeSet: attrs];
        // kept until removed (by default items go after a month)
        let never: *mut Object = msg_send![class!(NSDate), distantFuture];
        let _: () = msg_send![item, setExpirationDate: never];
        msg_send![item, autorelease]
    }

    fn run(op: Op) {
        unsafe {
            let index: *mut Object = msg_send![class!(CSSearchableIndex), defaultSearchableIndex];
            if index.is_null() {
                return;
            }
            match op {
                Op::Index(domain, items) => {
                    for chunk in items.chunks(BATCH) {
                        let list: Vec<*mut Object> =
                            chunk.iter().map(|i| searchable(&domain, i)).collect();
                        let list = ns_array(&list);
                        wait(|done| {
                            let _: () = msg_send![index, indexSearchableItems: list completionHandler: done];
                        });
                    }
                }
                Op::Remove(domain, ids) => {
                    for chunk in ids.chunks(BATCH) {
                        let list: Vec<*mut Object> = chunk
                            .iter()
                            .map(|id| ns(&super::unique_id(&domain, id)))
                            .collect();
                        let list = ns_array(&list);
                        wait(|done| {
                            let _: () = msg_send![index, deleteSearchableItemsWithIdentifiers: list completionHandler: done];
                        });
                    }
                }
                Op::RemoveAll(domain) => {
                    let list = ns_array(&[ns(&domain)]);
                    wait(|done| {
                        let _: () = msg_send![index, deleteSearchableItemsWithDomainIdentifiers: list completionHandler: done];
                    });
                }
            }
        }
    }

    /// application:continueUserActivity:restorationHandler: on the app's
    /// delegate: a Spotlight result opens what it points to.
    extern "C" fn continue_activity(
        _this: &Object,
        _cmd: Sel,
        _app: *mut Object,
        activity: *mut Object,
        _restore: *mut Object,
    ) -> BOOL {
        unsafe {
            if activity.is_null() {
                return NO;
            }
            let kind: *mut Object = msg_send![activity, activityType];
            let same: BOOL = if kind.is_null() {
                NO
            } else {
                msg_send![kind, isEqualToString: CSSearchableItemActionType]
            };
            if same != YES {
                return NO;
            }
            let info: *mut Object = msg_send![activity, userInfo];
            if info.is_null() {
                return NO;
            }
            let id: *mut Object = msg_send![info, objectForKey: CSSearchableItemActivityIdentifier];
            match from_ns(id).and_then(|id| super::link_for(&super::domain(), &id)) {
                Some(link) => {
                    crate::links::arrived(link);
                    YES
                }
                None => NO,
            }
        }
    }

    pub fn listen() {
        extern "C" {
            fn object_getClass(obj: *const Object) -> *mut Class;
        }
        unsafe {
            let app: *mut Object = msg_send![class!(NSApplication), sharedApplication];
            let delegate: *mut Object = msg_send![app, delegate];
            if delegate.is_null() {
                return;
            }
            let cls = object_getClass(delegate);
            let sel = sel!(application:continueUserActivity:restorationHandler:);
            let has: BOOL = msg_send![delegate, respondsToSelector: sel];
            if cls.is_null() || has == YES {
                return;
            }
            // BOOL, self, _cmd, NSApplication, NSUserActivity, block
            #[cfg(target_arch = "aarch64")]
            let types = c"B@:@@@?";
            #[cfg(not(target_arch = "aarch64"))]
            let types = c"c@:@@@?";
            let imp: objc::runtime::Imp = std::mem::transmute(
                continue_activity
                    as extern "C" fn(&Object, Sel, *mut Object, *mut Object, *mut Object) -> BOOL,
            );
            objc::runtime::class_addMethod(cls, sel, imp, types.as_ptr());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, title: &str) -> Item {
        Item {
            id: id.into(),
            title: title.into(),
            desc: String::new(),
            keywords: vec![],
        }
    }

    #[test]
    fn diff_hands_over_only_what_changed() {
        let old: HashMap<String, Item> =
            [item("task/1", "A"), item("task/2", "B"), item("doc/3", "C")]
                .into_iter()
                .map(|i| (i.id.clone(), i))
                .collect();
        let new = vec![
            item("task/1", "A"),
            item("task/2", "B2"),
            item("channel/4", "D"),
        ];
        let (changed, gone) = diff(&old, &new);
        assert_eq!(changed, vec![item("task/2", "B2"), item("channel/4", "D")]);
        assert_eq!(gone, vec!["doc/3".to_string()]);
        let (changed, gone) = diff(&HashMap::new(), &[]);
        assert!(changed.is_empty() && gone.is_empty());
    }

    #[test]
    fn ids_turn_into_links_of_this_data_folder_only() {
        let d = domain_for(std::path::Path::new("/Users/a/Library/Workboard"));
        assert_eq!(
            d,
            domain_for(std::path::Path::new("/Users/a/Library/Workboard"))
        );
        assert_ne!(d, domain_for(std::path::Path::new("/tmp/scratch")));
        assert!(d.starts_with("wb-") && d.len() == 19);
        for (id, link) in [
            ("task/5", "workboard://task/5"),
            ("doc/12", "workboard://doc/12"),
            ("channel/3", "workboard://channel/3"),
            ("whiteboard/9", "workboard://whiteboard/9"),
        ] {
            assert_eq!(link_for(&d, &unique_id(&d, id)).as_deref(), Some(link));
        }
        let other = domain_for(std::path::Path::new("/tmp/scratch"));
        assert_eq!(link_for(&d, &unique_id(&other, "task/5")), None);
        for bad in ["task/", "task/x", "list/5", "task/5/6", "task"] {
            assert_eq!(link_for(&d, &unique_id(&d, bad)), None, "{}", bad);
        }
        assert_eq!(link_for(&d, "task/5"), None);
    }
}
