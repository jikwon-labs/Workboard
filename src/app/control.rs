// The app's side of crate::control: a call from an AI tool or a script is
// answered between two frames. What the window shows is read from the
// accessibility tree egui makes (the same one VoiceOver reads), so a
// control is found by the name a person sees or hears; a press is the
// accessibility "click" on it, and typing is text put into the input the
// next frame gets. Nothing here draws anything.
//
// A call is a short list of steps (`plan`): wait for a tree made after the
// call came, act, let a few frames pass so the page settles, answer with
// the screen as it is then.

use super::*;
use crate::control::Request;
use egui::{accesskit, Pos2, Vec2};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

/// Frames drawn after an act before the screen is read back.
const SETTLE: u64 = 3;
/// A call that isn't done by then is answered with an error.
const GIVE_UP_SECS: u64 = 10;
/// The most names listed when nothing matched.
const NAMES_SHOWN: usize = 80;

/// A widget as the accessibility tree has it.
#[derive(Clone)]
struct Node {
    id: u64,
    role: accesskit::Role,
    /// What it is called: a control's label, a text's words.
    name: String,
    /// What a field holds, a slider's number.
    value: String,
    /// The grey words of an empty field.
    hint: String,
    rect: Rect,
    click: bool,
    disabled: bool,
    on: Option<bool>,
    /// The part of it that shows (what a scrolling list or the window's
    /// edge leaves of it).
    vis: Rect,
    /// A person looking at the window sees it: it isn't scrolled out of
    /// its list, nor under a dialog or a menu.
    seen: bool,
    layer: Option<egui::LayerId>,
    /// A text field: by its role, or because it holds a text field's
    /// letters (a field given its name as if it were a button; a label
    /// holds letters too and is not one).
    typing: bool,
}

/// Words painted on the window (most of the app is painted, not built
/// from labels, so the tree alone doesn't have them all).
#[derive(Clone)]
struct Painted {
    text: String,
    rect: Rect,
    layer: egui::LayerId,
}

/// Something that takes a click or typing and that nobody could name: no
/// accessibility name and no words painted on it (app/ui_tests/ax_audit.rs
/// lists them).
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) struct Gap {
    pub field: bool,
    pub rect: Rect,
}

fn squash(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

impl Node {
    fn field(&self) -> bool {
        self.typing
    }

    /// Words on the page (egui's labels take a click too, to be selected,
    /// so a label that does something can't be told from one that doesn't).
    fn text(&self) -> bool {
        self.role == accesskit::Role::Label
    }

    fn role_name(&self) -> &'static str {
        use accesskit::Role::*;
        if self.typing {
            return "field";
        }
        match self.role {
            Button => "button",
            CheckBox => "checkbox",
            RadioButton => "radio",
            TextInput | MultilineTextInput | PasswordInput => "field",
            Label => "text",
            Link => "link",
            ComboBox => "combobox",
            Slider => "slider",
            SpinButton => "number",
            Image => "image",
            ProgressIndicator => "progress",
            Window => "window",
            ColorWell => "color",
            _ => "other",
        }
    }

    fn json(&self, focused: u64) -> Value {
        let mut m = serde_json::Map::new();
        // (words that are only painted have no node to give an id)
        if self.id != 0 {
            m.insert("id".into(), json!(self.id.to_string()));
        }
        m.insert("role".into(), json!(self.role_name()));
        m.insert("name".into(), json!(self.name));
        if !self.value.is_empty() {
            m.insert("value".into(), json!(self.value));
        }
        if !self.hint.is_empty() {
            m.insert("hint".into(), json!(self.hint));
        }
        if let Some(on) = self.on {
            m.insert("on".into(), json!(on));
        }
        if self.disabled {
            m.insert("disabled".into(), json!(true));
        }
        if self.id == focused && self.id != 0 {
            m.insert("focused".into(), json!(true));
        }
        if !self.seen {
            m.insert("hidden".into(), json!(true));
        }
        Value::Object(m)
    }
}

/// The last tree egui made, kept while a call is being answered.
#[derive(Default)]
struct Seen {
    /// Passes ended since the app started listening.
    passes: u64,
    /// A call is being answered: the tree is kept.
    wanted: bool,
    focused: u64,
    nodes: Vec<Node>,
    /// What the same pass painted (`control_capture`).
    texts: Vec<Painted>,
}

fn node_of(id: accesskit::NodeId, n: &accesskit::Node, runs: &[accesskit::NodeId]) -> Option<Node> {
    use accesskit::Role;
    let b = n.bounds()?;
    let role = n.role();
    // the letters of a text field, told again as its value
    if role == Role::TextRun {
        return None;
    }
    let label = n.label().unwrap_or("").to_string();
    let mut value = n.value().unwrap_or("").to_string();
    if value.is_empty() {
        if let Some(x) = n.numeric_value() {
            value = x.to_string();
        }
    }
    // egui puts a label's words in its value
    let (name, value) = if role == Role::Label && label.is_empty() {
        (value, String::new())
    } else if role == Role::PasswordInput {
        (label, String::new())
    } else {
        (label, value)
    };
    let rect = Rect::from_min_max(
        pos2(b.x0 as f32, b.y0 as f32),
        pos2(b.x1 as f32, b.y1 as f32),
    );
    Some(Node {
        id: id.0,
        role,
        name,
        value,
        hint: n.placeholder().unwrap_or("").to_string(),
        rect,
        vis: rect,
        seen: true,
        layer: None,
        typing: matches!(
            role,
            Role::TextInput | Role::MultilineTextInput | Role::PasswordInput
        ) || (role != Role::Label && n.children().iter().any(|c| runs.contains(c))),
        click: n.supports_action(accesskit::Action::Click),
        disabled: n.is_disabled(),
        on: match n.toggled() {
            Some(accesskit::Toggled::True) => Some(true),
            Some(accesskit::Toggled::False) => Some(false),
            _ => None,
        },
    })
}

/// Which control a call means.
#[derive(Clone, Default)]
struct Target {
    id: Option<u64>,
    name: Option<String>,
    role: Option<String>,
    nth: Option<usize>,
}

impl Target {
    fn from(args: &Value) -> Result<Option<Target>, String> {
        let id = match args.get("id") {
            None | Some(Value::Null) => None,
            Some(v) => Some(
                v.as_str()
                    .and_then(|s| s.trim().parse::<u64>().ok())
                    .or_else(|| v.as_u64())
                    .ok_or("id: the id text get_screen gave")?,
            ),
        };
        let name = args
            .get("name")
            .and_then(Value::as_str)
            .map(|s| s.to_string());
        if id.is_none() && name.is_none() {
            return Ok(None);
        }
        Ok(Some(Target {
            id,
            name,
            role: args
                .get("role")
                .and_then(Value::as_str)
                .map(|s| s.to_ascii_lowercase()),
            nth: args.get("nth").and_then(Value::as_u64).map(|n| n as usize),
        }))
    }
}

/// What kind of control a tool is looking for, when a name is shared.
#[derive(Clone, Copy, PartialEq)]
enum Want {
    Press,
    Field,
    Any,
}

fn top_down(a: &&Node, b: &&Node) -> std::cmp::Ordering {
    (a.rect.top(), a.rect.left())
        .partial_cmp(&(b.rect.top(), b.rect.left()))
        .unwrap_or(std::cmp::Ordering::Equal)
}

/// The control `t` means among `nodes`, or what to tell the caller.
fn pick<'a>(nodes: &'a [Node], t: &Target, want: Want) -> Result<&'a Node, String> {
    if let Some(id) = t.id {
        return nodes.iter().find(|n| n.id == id).ok_or_else(|| {
            format!(
                "No control with id {} on the screen now. Call get_screen again.",
                id
            )
        });
    }
    let name = t.name.as_deref().unwrap_or("");
    let low = name.to_lowercase();
    let of_role = |n: &&Node| t.role.as_deref().is_none_or(|r| n.role_name() == r);
    let named: Vec<&Node> = nodes
        .iter()
        .filter(of_role)
        .filter(|n| !n.name.is_empty() || !n.hint.is_empty())
        .collect();
    let tiers: [&dyn Fn(&Node) -> bool; 3] = [
        &|n| n.name == name || n.hint == name,
        &|n| n.name.to_lowercase() == low || n.hint.to_lowercase() == low,
        &|n| n.name.to_lowercase().contains(&low) || n.hint.to_lowercase().contains(&low),
    ];
    let mut found: Vec<&Node> = vec![];
    for tier in tiers {
        found = named.iter().copied().filter(|n| tier(n)).collect();
        if !found.is_empty() {
            break;
        }
    }
    if found.is_empty() || name.trim().is_empty() {
        let mut names: Vec<&str> = named
            .iter()
            .filter(|n| n.seen)
            .filter(|n| !n.text())
            .map(|n| {
                if n.name.is_empty() {
                    n.hint.as_str()
                } else {
                    n.name.as_str()
                }
            })
            .collect();
        names.sort();
        names.dedup();
        let more = names.len().saturating_sub(NAMES_SHOWN);
        names.truncate(NAMES_SHOWN);
        return Err(format!(
            "Nothing named {:?} on the screen. Controls there: {}{}",
            name,
            serde_json::to_string(&names).unwrap_or_default(),
            if more > 0 {
                format!(" and {} more (get_screen with find narrows it)", more)
            } else {
                String::new()
            }
        ));
    }
    // the kind the tool is for, then what is in sight, when that leaves any
    let narrow = |found: &mut Vec<&'a Node>, keep: &dyn Fn(&Node) -> bool| {
        if found.iter().any(|n| keep(n)) {
            found.retain(|n| keep(n));
        }
    };
    match want {
        Want::Press => {
            narrow(&mut found, &|n| !n.text());
            narrow(&mut found, &|n| n.click);
        }
        Want::Field => narrow(&mut found, &|n| n.field()),
        Want::Any => {}
    }
    narrow(&mut found, &|n| !n.disabled);
    narrow(&mut found, &|n| n.seen);
    // a dialog called "Delete" holds the button called "Delete": the one
    // inside is meant
    let frames: Vec<u64> = found
        .iter()
        .filter(|a| {
            found
                .iter()
                .any(|b| b.id != a.id && a.rect.contains_rect(b.rect) && a.rect != b.rect)
        })
        .map(|n| n.id)
        .collect();
    narrow(&mut found, &|n| !frames.contains(&n.id));
    found.sort_by(top_down);
    if let Some(i) = t.nth {
        return found
            .get(i)
            .copied()
            .ok_or_else(|| format!("Only {} named {:?} (nth counts from 0).", found.len(), name));
    }
    if found.len() == 1 {
        return Ok(found[0]);
    }
    let list: Vec<String> = found
        .iter()
        .take(12)
        .enumerate()
        .map(|(i, n)| {
            format!(
                "nth {}: {} {:?} id {} at {},{}",
                i,
                n.role_name(),
                n.name,
                n.id,
                n.rect.center().x.round(),
                n.rect.center().y.round()
            )
        })
        .collect();
    Err(format!(
        "{} controls match {:?}: pass nth or id. {}",
        found.len(),
        name,
        list.join("; ")
    ))
}

enum Step {
    /// Wait for a tree made after the call came.
    Fresh,
    /// Wait this many more frames.
    Settle(u64),
    Open(String),
    /// The accessibility click, or a pointer click where it isn't taken.
    Click(Target),
    /// Move the pointer over a control, for the presses that follow.
    PointerTo(Target),
    PointerAt(Pos2),
    Button(egui::PointerButton, bool),
    Focus(Option<Target>),
    /// The field asked for has the keyboard, or it is clicked to get it.
    Focused(bool),
    Events(Vec<egui::Event>, egui::Modifiers),
    Wheel(Option<Target>, Vec2),
    Shot(std::path::PathBuf),
    ShotDone,
    Reply,
}

struct Job {
    req: Request,
    steps: VecDeque<Step>,
    /// `Seen::passes` when the call came or last acted.
    mark: u64,
    /// The pass a `Settle` waits for.
    until: Option<u64>,
    started: web_time::Instant,
    /// Where the pointer was last put.
    pos: Pos2,
    /// The field being typed into.
    field: Option<(u64, Pos2)>,
    /// What the answer says besides the screen.
    said: serde_json::Map<String, Value>,
}

#[derive(Default)]
pub(super) struct Control {
    seen: Arc<Mutex<Seen>>,
    attached: bool,
    job: Option<Job>,
    /// Calls put here instead of coming through the socket (tests).
    inbox: VecDeque<Request>,
}

fn key_of(name: &str) -> Option<egui::Key> {
    let n = name.trim();
    egui::Key::from_name(n).or_else(|| {
        Some(match n.to_ascii_lowercase().as_str() {
            "return" | "enter" => egui::Key::Enter,
            "esc" | "escape" => egui::Key::Escape,
            "tab" => egui::Key::Tab,
            "space" | " " => egui::Key::Space,
            "backspace" => egui::Key::Backspace,
            "del" | "delete" => egui::Key::Delete,
            "up" | "arrowup" => egui::Key::ArrowUp,
            "down" | "arrowdown" => egui::Key::ArrowDown,
            "left" | "arrowleft" => egui::Key::ArrowLeft,
            "right" | "arrowright" => egui::Key::ArrowRight,
            "pageup" => egui::Key::PageUp,
            "pagedown" => egui::Key::PageDown,
            "home" => egui::Key::Home,
            "end" => egui::Key::End,
            other => return egui::Key::from_name(&other.to_ascii_uppercase()),
        })
    })
}

fn key_events(key: egui::Key, modifiers: egui::Modifiers) -> Vec<egui::Event> {
    [true, false]
        .into_iter()
        .map(|pressed| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        })
        .collect()
}

/// Cmd on a Mac, Ctrl elsewhere: what the app's shortcuts are made with.
fn command() -> egui::Modifiers {
    egui::Modifiers {
        command: true,
        mac_cmd: cfg!(target_os = "macos"),
        ctrl: !cfg!(target_os = "macos"),
        ..Default::default()
    }
}

fn modifiers_of(args: &Value) -> Result<egui::Modifiers, String> {
    let mut m = egui::Modifiers::default();
    for v in args
        .get("modifiers")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        match v.as_str().unwrap_or("").to_ascii_lowercase().as_str() {
            "cmd" | "command" | "meta" => m = m | command(),
            "shift" => m.shift = true,
            "alt" | "option" | "opt" => m.alt = true,
            "ctrl" | "control" => {
                m.ctrl = true;
                if !cfg!(target_os = "macos") {
                    m.command = true;
                }
            }
            other => {
                return Err(format!(
                    "modifiers: cmd, shift, alt or ctrl, not {:?}",
                    other
                ))
            }
        }
    }
    Ok(m)
}

fn flag(args: &Value, key: &str) -> bool {
    args.get(key).and_then(Value::as_bool).unwrap_or(false)
}

/// The steps of a call.
fn plan(tool: &str, args: &Value) -> Result<Vec<Step>, String> {
    use Step::*;
    let target = Target::from(args)?;
    let click =
        |b: egui::PointerButton| vec![Settle(1), Button(b, true), Settle(1), Button(b, false)];
    let mut steps = match tool {
        "get_screen" => vec![Fresh],
        "open" => {
            let link = args
                .get("link")
                .and_then(Value::as_str)
                .ok_or("link: a workboard:// link")?;
            vec![Open(link.trim().to_string()), Settle(SETTLE)]
        }
        "press" => {
            let t = target.ok_or("press: say which control with id or name")?;
            let right = flag(args, "right");
            let double = flag(args, "double");
            if right || double || flag(args, "pointer") {
                let b = if right {
                    egui::PointerButton::Secondary
                } else {
                    egui::PointerButton::Primary
                };
                let mut s = vec![Fresh, PointerTo(t)];
                s.extend(click(b));
                if double {
                    s.extend(click(b));
                }
                s.push(Settle(SETTLE));
                s
            } else {
                vec![Fresh, Click(t), Settle(SETTLE)]
            }
        }
        "type_text" => {
            let text = args
                .get("text")
                .and_then(Value::as_str)
                .ok_or("text: what to type")?;
            let mut s = vec![Fresh, Focus(target), Settle(2), Focused(false)];
            if flag(args, "replace") {
                s.extend([
                    Events(key_events(egui::Key::A, command()), command()),
                    Settle(1),
                    Events(
                        key_events(egui::Key::Backspace, Default::default()),
                        Default::default(),
                    ),
                    Settle(1),
                ]);
            }
            if !text.is_empty() {
                s.extend([
                    Events(
                        vec![egui::Event::Text(text.to_string())],
                        Default::default(),
                    ),
                    Settle(1),
                ]);
            }
            if flag(args, "submit") {
                s.push(Events(
                    key_events(egui::Key::Enter, Default::default()),
                    Default::default(),
                ));
            }
            s.push(Settle(SETTLE));
            s
        }
        "press_key" => {
            let name = args
                .get("key")
                .and_then(Value::as_str)
                .ok_or("key: a key's name")?;
            let key = key_of(name).ok_or_else(|| format!("No key named {:?}", name))?;
            let m = modifiers_of(args)?;
            vec![Events(key_events(key, m), m), Settle(SETTLE)]
        }
        "scroll" => {
            let num = |k: &str| args.get(k).and_then(Value::as_f64).map(|x| x as f32);
            let right = num("right").unwrap_or(0.0);
            let down = num("down").unwrap_or(if right == 0.0 { 400.0 } else { 0.0 });
            vec![Fresh, Wheel(target, vec2(-right, -down)), Settle(SETTLE)]
        }
        "screenshot" => {
            let path = match args.get("path").and_then(Value::as_str) {
                Some(p) if !p.trim().is_empty() => std::path::PathBuf::from(p.trim()),
                _ => std::env::temp_dir().join(format!("workboard-screen-{}.png", now_ts())),
            };
            return Ok(vec![Shot(path), ShotDone]);
        }
        other => return Err(format!("no tool named {:?}", other)),
    };
    steps.push(Reply);
    Ok(steps)
}

impl App {
    /// A call as if it came through the socket; its answer arrives on the
    /// receiver once enough frames were drawn.
    #[cfg(test)]
    pub(crate) fn control_call(
        &mut self,
        tool: &str,
        args: Value,
    ) -> std::sync::mpsc::Receiver<Value> {
        let (req, rx) = Request::new(tool, args);
        self.control.inbox.push_back(req);
        rx
    }

    /// The tree is made from now on (as when VoiceOver is on) and told here.
    fn control_attach(&mut self, ctx: &egui::Context) {
        if self.control.attached {
            return;
        }
        self.control.attached = true;
        ctx.enable_accesskit();
        let seen = self.control.seen.clone();
        ctx.set_accesskit_sink(Some(Arc::new(move |u: &accesskit::TreeUpdate| {
            let mut s = seen.lock().unwrap();
            s.passes += 1;
            if !s.wanted {
                return;
            }
            s.focused = u.focus.0;
            // the letters of the text fields, by which a field is known
            let runs: Vec<accesskit::NodeId> = u
                .nodes
                .iter()
                .filter(|(_, n)| n.role() == accesskit::Role::TextRun)
                .map(|(id, _)| *id)
                .collect();
            s.nodes = u
                .nodes
                .iter()
                .filter_map(|(id, n)| node_of(*id, n, &runs))
                .collect();
        })));
    }

    /// Before each frame (`fix_input`): the next step of the call being
    /// answered, which may add to the frame's input.
    pub(super) fn control_step(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        let mut job = match self.control.job.take() {
            Some(j) => j,
            None => {
                let Some(req) = self.control.inbox.pop_front().or_else(crate::control::take) else {
                    return;
                };
                // (a redraw asked for in the input hook is asked for in the frame)
                self.wake_in = Some(std::time::Duration::ZERO);
                let steps = match plan(&req.tool, &req.args) {
                    Ok(s) => s,
                    Err(e) => {
                        req.answer(Err(e));
                        return;
                    }
                };
                self.control_attach(ctx);
                let mut seen = self.control.seen.lock().unwrap();
                seen.wanted = true;
                Job {
                    req,
                    steps: steps.into(),
                    mark: seen.passes,
                    until: None,
                    started: web_time::Instant::now(),
                    pos: Pos2::ZERO,
                    field: None,
                    said: Default::default(),
                }
            }
        };
        self.wake_in = Some(std::time::Duration::ZERO);
        let done = match self.control_run(ctx, raw, &mut job) {
            Ok(false) if job.started.elapsed().as_secs() >= GIVE_UP_SECS => {
                Some(Err("The window did not get there in time.".to_string()))
            }
            Ok(false) => None,
            Ok(true) => Some(Ok(Value::Object(std::mem::take(&mut job.said)))),
            Err(e) => Some(Err(e)),
        };
        match done {
            None => self.control.job = Some(job),
            Some(out) => {
                self.control.seen.lock().unwrap().wanted = false;
                job.req.answer(out);
            }
        }
    }

    /// Runs the job's steps until one has to wait for a later frame
    /// (false) or the answer is ready in `job.said` (true).
    fn control_run(
        &mut self,
        ctx: &egui::Context,
        raw: &mut egui::RawInput,
        job: &mut Job,
    ) -> Result<bool, String> {
        let screen = ctx.screen_rect();
        loop {
            let (passes, focused) = {
                let s = self.control.seen.lock().unwrap();
                (s.passes, s.focused)
            };
            let Some(step) = job.steps.front() else {
                return Ok(true);
            };
            match step {
                Step::Fresh => {
                    if passes <= job.mark {
                        return Ok(false);
                    }
                }
                Step::Settle(n) => {
                    let until = *job.until.get_or_insert(passes + n);
                    if passes < until {
                        return Ok(false);
                    }
                    job.until = None;
                }
                Step::Open(link) => {
                    if self.login.is_some() {
                        return Err("Nobody is signed in: the sign-in screen is showing.".into());
                    }
                    let url = if link.to_ascii_lowercase().starts_with("workboard://") {
                        link.clone()
                    } else {
                        format!("workboard://{}", link.trim_start_matches('/'))
                    };
                    let Some(to) = nav::parse_link(&url) else {
                        return Err(format!(
                            "{:?} is not a link Workboard opens. See the open tool's description for the kinds.",
                            link
                        ));
                    };
                    match self.link_shown(to) {
                        Some(true) => {
                            // what is in front of the page gives way to it
                            self.modal = None;
                            self.open_link_to(Some(to));
                        }
                        Some(false) => {
                            return Err("That is archived or private to someone else.".into())
                        }
                        None => return Err("This workspace has nothing with that id.".into()),
                    }
                }
                Step::Click(t) => {
                    let (nodes, _) = self.control_items(ctx);
                    let n = pick(&nodes, t, Want::Press)?;
                    if n.disabled {
                        return Err(format!("{:?} is turned off right now.", n.name));
                    }
                    job.said.insert("pressed".into(), json!(n.name));
                    if n.click && n.id != 0 {
                        raw.events.push(egui::Event::AccessKitActionRequest(
                            accesskit::ActionRequest {
                                action: accesskit::Action::Click,
                                target: accesskit::NodeId(n.id),
                                data: None,
                            },
                        ));
                    } else {
                        // nothing takes the action (words that are only
                        // painted, on a row that is): a pointer click there
                        if !n.seen {
                            return Err(format!(
                                "{:?} is out of sight: scroll to it first.",
                                n.name
                            ));
                        }
                        let at = n.vis.center();
                        job.steps.pop_front();
                        let b = egui::PointerButton::Primary;
                        for step in [
                            Step::Button(b, false),
                            Step::Settle(1),
                            Step::Button(b, true),
                            Step::Settle(1),
                            Step::PointerAt(at),
                        ] {
                            job.steps.push_front(step);
                        }
                        continue;
                    }
                }
                Step::PointerTo(t) => {
                    let (nodes, _) = self.control_items(ctx);
                    let n = pick(&nodes, t, Want::Press)?;
                    if !n.seen {
                        return Err(format!(
                            "{:?} is out of sight: scroll to it first, or press it without pointer.",
                            n.name
                        ));
                    }
                    job.said.insert("pressed".into(), json!(n.name));
                    job.pos = n.vis.center();
                    raw.events.push(egui::Event::PointerMoved(job.pos));
                }
                Step::PointerAt(at) => {
                    job.pos = *at;
                    raw.events.push(egui::Event::PointerMoved(job.pos));
                }
                Step::Button(button, pressed) => {
                    raw.events.push(egui::Event::PointerButton {
                        pos: job.pos,
                        button: *button,
                        pressed: *pressed,
                        modifiers: Default::default(),
                    });
                }
                Step::Focus(None) => {
                    if ctx.memory(|m| m.focused()).is_none() {
                        return Err(
                            "No field has the keyboard: say which one with id or name.".into()
                        );
                    }
                }
                Step::Focus(Some(t)) => {
                    let (nodes, _) = self.control_items(ctx);
                    let n = pick(&nodes, t, Want::Field)?;
                    if !n.field() {
                        return Err(format!(
                            "{:?} is a {}, not a field to type in.",
                            n.name,
                            n.role_name()
                        ));
                    }
                    job.field = Some((n.id, n.vis.center()));
                    job.said.insert(
                        "typed_into".into(),
                        json!(if n.name.is_empty() { &n.hint } else { &n.name }),
                    );
                    raw.events.push(egui::Event::AccessKitActionRequest(
                        accesskit::ActionRequest {
                            action: accesskit::Action::Focus,
                            target: accesskit::NodeId(n.id),
                            data: None,
                        },
                    ));
                }
                Step::Focused(clicked) => {
                    if let Some((id, at)) = job.field {
                        if focused != id {
                            if *clicked {
                                return Err("The field did not take the keyboard.".into());
                            }
                            // a field that only wakes up when clicked
                            job.steps.pop_front();
                            let b = egui::PointerButton::Primary;
                            for step in [
                                Step::Focused(true),
                                Step::Settle(2),
                                Step::Button(b, false),
                                Step::Settle(1),
                                Step::Button(b, true),
                                Step::Settle(1),
                                Step::PointerAt(at),
                            ] {
                                job.steps.push_front(step);
                            }
                            continue;
                        }
                    }
                }
                Step::Events(events, modifiers) => {
                    raw.events.extend(events.iter().cloned());
                    if *modifiers != egui::Modifiers::default() {
                        // shortcuts read the keys held, not only the event's
                        raw.modifiers = *modifiers;
                    }
                }
                Step::Wheel(t, delta) => {
                    let at = match t {
                        Some(t) => {
                            let (nodes, _) = self.control_items(ctx);
                            let n = pick(&nodes, t, Want::Any)?;
                            if n.seen {
                                n.vis.center()
                            } else {
                                screen.center()
                            }
                        }
                        None => screen.center(),
                    };
                    raw.events.push(egui::Event::PointerMoved(at));
                    raw.events.push(egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: *delta,
                        modifiers: Default::default(),
                    });
                }
                Step::Shot(path) => {
                    self.shots.snap_to = Some(path.clone());
                    self.shots.snap_saved = None;
                    self.shots.snap_pending = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(
                        egui::UserData::default(),
                    ));
                }
                Step::ShotDone => match self.shots.snap_saved.take() {
                    None => return Ok(false),
                    Some(Err(e)) => return Err(e),
                    Some(Ok((path, size))) => {
                        job.said
                            .insert("path".into(), json!(path.display().to_string()));
                        job.said.insert("size".into(), json!(size));
                    }
                },
                Step::Reply => {
                    let screen =
                        self.control_screen(ctx, &job.req.args, job.req.tool == "get_screen");
                    if let Value::Object(m) = screen {
                        job.said.extend(m);
                    }
                }
            }
            job.steps.pop_front();
            job.mark = passes;
        }
    }

    /// At the end of a frame: the words it painted, kept beside the tree
    /// the same pass makes, while a call is being answered.
    pub(super) fn control_capture(&self, ctx: &egui::Context) {
        if !self.control.attached {
            return;
        }
        let mut s = self.control.seen.lock().unwrap();
        if !s.wanted {
            return;
        }
        fn walk(shape: &egui::Shape, clip: Rect, layer: egui::LayerId, out: &mut Vec<Painted>) {
            match shape {
                egui::Shape::Vec(v) => v.iter().for_each(|x| walk(x, clip, layer, out)),
                egui::Shape::Text(t) => {
                    let text = t.galley.text().trim();
                    let rect = t.visual_bounding_rect().intersect(clip);
                    if !text.is_empty() && rect.is_positive() {
                        out.push(Painted {
                            text: text.to_string(),
                            rect,
                            layer,
                        });
                    }
                }
                _ => {}
            }
        }
        let mut texts = vec![];
        ctx.graphics_mut(|g| {
            for (layer, list) in g.all_layers_mut() {
                for cs in list.shapes_mut().iter() {
                    walk(&cs.shape, cs.clip_rect, layer, &mut texts);
                }
            }
        });
        s.texts = texts;
    }

    /// What a person looking at the window could use or read, from the
    /// last tree and what was painted with it:
    /// - every node of the tree, marked `seen` when it really shows (not
    ///   scrolled out of its list, not under a dialog or a menu);
    /// - a control with no name is called by the words painted on it (a
    ///   row drawn by hand: "Dec 1 Website Redesign Fix the header");
    /// - words painted that no node says come as texts of their own, with
    ///   no id (pressing one clicks where it is).
    /// And what stays without a name (`Gap`).
    fn control_items(&self, ctx: &egui::Context) -> (Vec<Node>, Vec<Gap>) {
        let screen = ctx.screen_rect();
        let (mut nodes, texts) = {
            let s = self.control.seen.lock().unwrap();
            (s.nodes.clone(), s.texts.clone())
        };
        // the layer on top at a point is the one a click there reaches;
        // tooltips and the like are above it without taking clicks
        let on_top = |layer: egui::LayerId, at: Pos2| match ctx.layer_id_at(at) {
            None => true,
            Some(top) => top == layer || layer.order > top.order,
        };
        for n in &mut nodes {
            match egui::Id::from_value(n.id).and_then(|id| ctx.read_response(id)) {
                Some(r) => {
                    n.vis = r.interact_rect.intersect(screen);
                    n.layer = Some(r.layer_id);
                    // (a sliver at the window's edge isn't in sight)
                    n.seen = n.vis.width() >= 4.0
                        && n.vis.height() >= 4.0
                        && on_top(r.layer_id, n.vis.center());
                }
                // a node made without a widget
                None => {
                    n.vis = n.rect.intersect(screen);
                    n.seen = n.vis.is_positive();
                }
            }
        }
        let texts: Vec<Painted> = texts
            .into_iter()
            .filter(|t| screen.contains(t.rect.center()) && on_top(t.layer, t.rect.center()))
            .collect();
        let mut used = vec![false; texts.len()];
        let mut gaps = vec![];
        let mut drop_node = vec![false; nodes.len()];
        // small things first: a cell takes the words on it before the row
        // it is in does
        let mut order: Vec<usize> = (0..nodes.len()).collect();
        order.sort_by(|a, b| {
            nodes[*a]
                .vis
                .area()
                .partial_cmp(&nodes[*b].vis.area())
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        for i in order {
            let n = &nodes[i];
            if !n.seen {
                continue;
            }
            let inside: Vec<usize> = texts
                .iter()
                .enumerate()
                .filter(|(j, t)| {
                    !used[*j] && Some(t.layer) == n.layer && n.vis.contains(t.rect.center())
                })
                .map(|(j, _)| j)
                .collect();
            // what holds other controls is a frame around them (a menu's
            // background, a row with its cells), not one thing to read
            let holds = nodes.iter().enumerate().any(|(j, m)| {
                j != i
                    && m.seen
                    && m.click
                    && !m.text()
                    && m.layer == n.layer
                    && m.vis.area() < n.vis.area()
                    && n.vis.contains(m.vis.center())
            });
            if !n.name.is_empty() {
                // what is painted on a control and its name doesn't say is
                // what it holds now: "Priority of Fix the header" - "Low"
                if n.text() || n.field() || !n.click || !n.value.is_empty() || holds {
                    continue;
                }
                let name = squash(&n.name);
                let more: Vec<&str> = inside
                    .iter()
                    .map(|j| texts[*j].text.as_str())
                    .filter(|t| t.chars().any(char::is_alphanumeric) && !name.contains(&squash(t)))
                    .collect();
                if !more.is_empty() {
                    let mut value = more.join(" ");
                    if value.chars().count() > 80 {
                        value = value.chars().take(80).collect::<String>() + "…";
                    }
                    nodes[i].value = value;
                }
                for j in inside {
                    used[j] = true;
                }
                continue;
            }
            if n.field() {
                // an empty field shows its grey words; a filled one its text
                if n.value.is_empty() && n.hint.is_empty() {
                    let hint: Vec<&str> = inside.iter().map(|j| texts[*j].text.as_str()).collect();
                    if !hint.is_empty() {
                        for j in &inside {
                            used[*j] = true;
                        }
                        nodes[i].hint = hint.join(" ");
                        continue;
                    }
                }
                gaps.push(Gap {
                    field: true,
                    rect: n.vis,
                });
                continue;
            }
            if !n.click || !n.value.is_empty() {
                continue;
            }
            // something with a name in the same place stands for it
            let twin = nodes.iter().any(|m| {
                m.seen
                    && !m.name.is_empty()
                    && m.layer == n.layer
                    && (m.vis.min - n.vis.min).length() < 3.0
                    && (m.vis.max - n.vis.max).length() < 3.0
            });
            // what dims the page behind a dialog and closes it on a click
            let backdrop = n.vis.area() > 0.8 * screen.area();
            if twin || holds || backdrop {
                drop_node[i] = true;
                continue;
            }
            // cut by a list's edge: its words may be in the part out of sight
            let whole = n.vis.area() >= 0.6 * n.rect.area();
            let mut on_it: Vec<usize> = inside;
            on_it.sort_by(|a, b| {
                let (a, b) = (texts[*a].rect, texts[*b].rect);
                (a.top(), a.left())
                    .partial_cmp(&(b.top(), b.left()))
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            let words: Vec<&str> = on_it
                .iter()
                .map(|j| texts[*j].text.as_str())
                .filter(|t| t.chars().any(char::is_alphanumeric))
                .collect();
            if words.is_empty() {
                if whole {
                    gaps.push(Gap {
                        field: false,
                        rect: n.vis,
                    });
                }
                continue;
            }
            let mut name = words.join(" ");
            if name.chars().count() > 160 {
                name = name.chars().take(160).collect::<String>() + "…";
            }
            for j in on_it {
                used[j] = true;
            }
            nodes[i].name = name;
            nodes[i].role = accesskit::Role::Button;
        }
        let mut keep = drop_node.iter().map(|d| !d);
        nodes.retain(|_| keep.next().unwrap_or(true));
        // words nothing says yet
        let said: Vec<(Option<egui::LayerId>, Rect, String)> = nodes
            .iter()
            .filter(|n| n.seen)
            .map(|n| {
                (
                    n.layer,
                    n.rect.expand(2.0),
                    squash(&format!("{} {} {}", n.name, n.value, n.hint)),
                )
            })
            .collect();
        let mut extra: Vec<Node> = vec![];
        for (j, t) in texts.iter().enumerate() {
            if used[j] || !t.text.chars().any(char::is_alphanumeric) {
                continue;
            }
            let words = squash(&t.text);
            let read = said.iter().any(|(layer, r, s)| {
                *layer == Some(t.layer) && r.intersects(t.rect) && s.contains(&words)
            }) || extra
                .iter()
                .any(|e| e.name == t.text && e.rect.intersects(t.rect));
            if !read {
                extra.push(Node {
                    id: 0,
                    role: accesskit::Role::Label,
                    name: t.text.clone(),
                    value: String::new(),
                    hint: String::new(),
                    rect: t.rect,
                    click: false,
                    disabled: false,
                    on: None,
                    vis: t.rect,
                    seen: true,
                    layer: Some(t.layer),
                    typing: false,
                });
            }
        }
        nodes.extend(extra);
        (nodes, gaps)
    }

    /// What on the screen now nobody could name (after a get_screen call).
    #[cfg(test)]
    pub(crate) fn control_gaps(&self, ctx: &egui::Context) -> Vec<Gap> {
        self.control_items(ctx).1
    }

    /// Where the app is and what is on the page, as get_screen answers.
    /// The filters (`find`, `offscreen`) are get_screen's own: the other
    /// tools answer with what is in sight.
    fn control_screen(&self, ctx: &egui::Context, args: &Value, filters: bool) -> Value {
        let screen = ctx.screen_rect();
        let offscreen = filters && flag(args, "offscreen");
        let find = args
            .get("find")
            .and_then(Value::as_str)
            .filter(|_| filters)
            .map(|s| s.to_lowercase())
            .filter(|s| !s.is_empty());
        let (items, _) = self.control_items(ctx);
        let focused = self.control.seen.lock().unwrap().focused;
        let mut nodes: Vec<&Node> = items
            .iter()
            .filter(|n| !n.name.is_empty() || n.field())
            .filter(|n| offscreen || n.seen)
            .filter(|n| {
                find.as_deref().is_none_or(|f| {
                    n.name.to_lowercase().contains(f)
                        || n.value.to_lowercase().contains(f)
                        || n.hint.to_lowercase().contains(f)
                })
            })
            .collect();
        nodes.sort_by(top_down);
        let mut m = serde_json::Map::new();
        m.insert("workspace".into(), json!(self.data.workspace));
        if self.login.is_some() {
            m.insert("page".into(), json!("sign-in"));
        } else {
            m.insert("page".into(), json!(self.page_link()));
            if let Some(t) = self.open_task.and_then(|id| self.task(id)) {
                m.insert(
                    "task".into(),
                    json!({ "id": t.id, "name": t.name, "link": nav::task_link(t.id) }),
                );
            }
        }
        if self.modal.is_some() {
            m.insert("dialog".into(), json!(true));
        }
        if let Some((msg, _)) = &self.toast {
            m.insert("notice".into(), json!(msg));
        }
        m.insert(
            "language".into(),
            json!(match crate::i18n::lang() {
                crate::i18n::Lang::Ko => "ko",
                crate::i18n::Lang::En => "en",
            }),
        );
        m.insert(
            "window".into(),
            json!([screen.width().round(), screen.height().round()]),
        );
        m.insert(
            "controls".into(),
            nodes.iter().map(|n| n.json(focused)).collect(),
        );
        Value::Object(m)
    }
}
