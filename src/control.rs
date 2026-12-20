// AI tools and scripts reach the running app on this computer: they read
// what the window shows, go to a page, press a control by its name and type
// into a field, without the mouse, the keyboard or the system's
// accessibility permission. The app's own data and the team server are not
// reached from here (the server's /mcp does that, docs/mcp.md).
//
// The app keeps a Unix socket in its data folder (`control.sock`, only its
// person can open it). A caller sends one line of JSON (`{"tool": ..,
// "args": ..}`) and gets one line back (`{"ok": ..}` or `{"error": ..}`).
// The app answers between two frames (app/control.rs).
//
// Two ways in, both this same program started with a word instead of a
// window:
// - `workboard mcp`: an MCP server on stdin/stdout (for Claude Code, Codex),
//   whose tools are the list below.
// - `workboard ctl <tool> [key=value ...]`: one call from a shell.
//
// Not on Windows or iPad. docs/app-control.md has the tools.

use serde_json::{json, Value};
use std::sync::mpsc;

/// How long a caller waits for the app to answer.
const ANSWER_SECS: u64 = 30;
/// Protocol versions the MCP server speaks, newest first (as server/src/mcp.rs).
const VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

/// One call waiting for the app.
pub struct Request {
    pub tool: String,
    pub args: Value,
    reply: mpsc::Sender<Value>,
}

impl Request {
    /// A call and where its answer arrives.
    pub fn new(tool: &str, args: Value) -> (Request, mpsc::Receiver<Value>) {
        let (tx, rx) = mpsc::channel();
        (
            Request {
                tool: tool.to_string(),
                args,
                reply: tx,
            },
            rx,
        )
    }

    pub fn answer(self, out: Result<Value, String>) {
        let line = match out {
            Ok(v) => json!({ "ok": v }),
            Err(e) => json!({ "error": e }),
        };
        let _ = self.reply.send(line);
    }
}

fn tool(name: &str, description: &str, props: Value, required: &[&str], read_only: bool) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": {
            "type": "object",
            "properties": props,
            "required": required,
            "additionalProperties": false,
        },
        "annotations": { "readOnlyHint": read_only, "openWorldHint": false },
    })
}

/// What picks a control: the same four in every tool that takes one.
fn target_props(mut more: Value) -> Value {
    let base = json!({
        "id": { "type": "string", "description": "The control's id from get_screen. Stays the same while the control is on the page." },
        "name": { "type": "string", "description": "The control's name as get_screen shows it (exact; else any case; else the only one containing it)." },
        "role": { "type": "string", "description": "Only controls of this role (button, field, checkbox, radio, link, text...), when a name is shared." },
        "nth": { "type": "integer", "description": "Which one when several match, from 0, top to bottom." },
    });
    if let (Some(m), Some(b)) = (more.as_object_mut(), base.as_object()) {
        for (k, v) in b {
            m.insert(k.clone(), v.clone());
        }
    }
    more
}

/// The tools, as MCP lists them. The app answers them in app/control.rs.
pub fn tools() -> Vec<Value> {
    vec![
        tool(
            "get_screen",
            "What the Workboard window shows now: the page (with its workboard:// link), whether a dialog is open, and what is on it, top to bottom, with id, role (button, field, checkbox, text...), name, value and state. Start here.",
            json!({
                "find": { "type": "string", "description": "Only what has this in its name or value (any case)." },
                "offscreen": { "type": "boolean", "description": "Also what is scrolled out of sight or covered by a dialog, marked hidden. Default false." },
            }),
            &[],
            true,
        ),
        tool(
            "open",
            "Go to a page by its workboard:// link: task/ID, doc/ID, whiteboard/ID, channel/ID, channel/ID/MESSAGE, list/ID, folder/ID, space/ID, home, inbox, replies, assigned, my-tasks, today, everything, a section (chat, planner, teams, docs, dashboards, timesheets, people, posts, meetings, goals, forms, whiteboards, ai, artifacts, skills) or settings/TAB (general, people, spaces, trash, ai, crashes, apps, custom-fields, tag-manager, templates, automations, work-together, my-settings, notifications, mcp-connections, themes, language, keyboard-shortcuts). Ids are the ones the Workboard server's MCP tools give. Answers with the screen after.",
            json!({
                "link": { "type": "string", "description": "workboard://... (the scheme may be left out: \"task/42\")." },
            }),
            &["link"],
            false,
        ),
        tool(
            "press",
            "Press a control (a button, row, tab, checkbox, menu item) picked by id or name. Answers with the screen after, so a menu or dialog it opened is there to read.",
            target_props(json!({
                "pointer": { "type": "boolean", "description": "Press with a real pointer click at the control's middle instead of an accessibility action. For controls that ignore the action; the control must be in sight." },
                "right": { "type": "boolean", "description": "A right click (opens the control's menu). Always a pointer click." },
                "double": { "type": "boolean", "description": "A double click. Always a pointer click." },
            })),
            &[],
            false,
        ),
        tool(
            "type_text",
            "Type text into a field picked by id or name (or the focused one when none is given). Text goes in as typed, any language. Answers with the screen after.",
            target_props(json!({
                "text": { "type": "string" },
                "replace": { "type": "boolean", "description": "Take out what the field holds first. Default false: the text is added at the end." },
                "submit": { "type": "boolean", "description": "Press Enter after typing." },
            })),
            &["text"],
            false,
        ),
        tool(
            "press_key",
            "Press a key in the window: Enter, Escape, Tab, Backspace, Delete, ArrowUp/Down/Left/Right, PageUp, PageDown, Home, End, Space, a letter or digit, F1-F12; with modifiers for the app's shortcuts. Answers with the screen after.",
            json!({
                "key": { "type": "string" },
                "modifiers": { "type": "array", "items": { "type": "string", "enum": ["cmd", "shift", "alt", "ctrl"] } },
            }),
            &["key"],
            false,
        ),
        tool(
            "scroll",
            "Turn the mouse wheel over a control (or the middle of the window). Answers with the screen after.",
            target_props(json!({
                "down": { "type": "number", "description": "Points to move down the page (negative: up). Default 400." },
                "right": { "type": "number", "description": "Points to move right (negative: left)." },
            })),
            &[],
            false,
        ),
        tool(
            "screenshot",
            "Save a picture of the window as a PNG and answer with its path. For how something looks; get_screen is the way to read it.",
            json!({
                "path": { "type": "string", "description": "Where to save it. Default: a file in the temporary folder." },
            }),
            &[],
            true,
        ),
    ]
}

/// Where the app listens: in its data folder, or (when that path is too
/// long for a socket: 104 bytes on macOS) under /tmp, named by the folder.
#[cfg(all(unix, not(target_os = "ios")))]
pub fn socket_path() -> std::path::PathBuf {
    use std::os::unix::ffi::OsStrExt;
    let dir = crate::model::Data::dir();
    let p = dir.join("control.sock");
    if p.as_os_str().len() <= 100 {
        return p;
    }
    // FNV-1a: the same in every build, so `ctl` of one build finds the
    // app of another
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in dir.as_os_str().as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    std::path::PathBuf::from(format!("/tmp/workboard-{:016x}.sock", h))
}

#[cfg(all(unix, not(target_os = "ios"), not(test)))]
mod served {
    use super::*;
    use std::collections::VecDeque;
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::sync::Mutex;

    static QUEUE: Mutex<VecDeque<Request>> = Mutex::new(VecDeque::new());

    pub fn take() -> Option<Request> {
        QUEUE.lock().unwrap().pop_front()
    }

    /// Start answering callers. The app is the only copy for its data
    /// folder (single.rs), so a socket file left there is nobody's.
    pub fn listen(ctx: &egui::Context) {
        let path = socket_path();
        let _ = std::fs::remove_file(&path);
        let listener = match UnixListener::bind(&path) {
            Ok(l) => l,
            Err(e) => {
                eprintln!("workboard control: {}: {}", path.display(), e);
                return;
            }
        };
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        }
        let ctx = ctx.clone();
        let _ = std::thread::Builder::new()
            .name("workboard-control".into())
            .spawn(move || {
                for stream in listener.incoming().flatten() {
                    let ctx = ctx.clone();
                    let _ = std::thread::Builder::new()
                        .name("workboard-control-call".into())
                        .spawn(move || serve(stream, &ctx));
                }
            });
    }

    fn serve(stream: UnixStream, ctx: &egui::Context) {
        let Ok(read) = stream.try_clone() else {
            return;
        };
        let mut write = stream;
        for line in BufReader::new(read).lines() {
            let Ok(line) = line else { return };
            if line.trim().is_empty() {
                continue;
            }
            let out = match serde_json::from_str::<Value>(&line) {
                Ok(msg) => {
                    let tool = msg.get("tool").and_then(Value::as_str).unwrap_or("");
                    let args = msg.get("args").cloned().unwrap_or_else(|| json!({}));
                    let (req, rx) = Request::new(tool, args);
                    QUEUE.lock().unwrap().push_back(req);
                    ctx.request_repaint();
                    rx.recv_timeout(std::time::Duration::from_secs(ANSWER_SECS))
                        .unwrap_or_else(|_| {
                            json!({ "error": "Workboard did not answer in time. Its window may be minimized or hidden: bring it back and try again." })
                        })
                }
                Err(e) => json!({ "error": format!("not JSON: {}", e) }),
            };
            if writeln!(write, "{}", out).is_err() {
                return;
            }
        }
    }
}

#[cfg(all(unix, not(target_os = "ios"), not(test)))]
pub use served::{listen, take};

/// The web app: the page's own scripts ask, through `WbControl(tool,
/// args)` (a JSON text in, a promise of the answer's JSON text out). It is
/// how the web app is tested by name, as the Mac app is through its
/// socket; nothing outside the page reaches it.
#[cfg(all(target_arch = "wasm32", not(test)))]
mod served {
    use super::*;
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use wasm_bindgen::prelude::*;

    thread_local! {
        static QUEUE: RefCell<VecDeque<Request>> = const { RefCell::new(VecDeque::new()) };
    }

    pub fn take() -> Option<Request> {
        QUEUE.with(|q| q.borrow_mut().pop_front())
    }

    pub fn listen(ctx: &egui::Context) {
        let ctx = ctx.clone();
        let ask = Closure::<dyn FnMut(String, String) -> js_sys::Promise>::new(
            move |tool: String, args: String| {
                let args = serde_json::from_str::<Value>(&args).unwrap_or_else(|_| json!({}));
                let (req, rx) = Request::new(&tool, args);
                QUEUE.with(|q| q.borrow_mut().push_back(req));
                let ctx = ctx.clone();
                wasm_bindgen_futures::future_to_promise(async move {
                    let started = web_time::Instant::now();
                    loop {
                        if let Ok(v) = rx.try_recv() {
                            return Ok(JsValue::from_str(&v.to_string()));
                        }
                        if started.elapsed().as_secs() >= ANSWER_SECS {
                            return Ok(JsValue::from_str(
                                &json!({ "error": "Workboard did not answer in time. Its tab may be hidden: bring it back and try again." })
                                    .to_string(),
                            ));
                        }
                        ctx.request_repaint();
                        crate::bg::web::pause(16).await;
                    }
                })
            },
        );
        if let Some(window) = web_sys::window() {
            let _ = js_sys::Reflect::set(&window, &"WbControl".into(), ask.as_ref());
        }
        ask.forget();
    }
}

#[cfg(all(target_arch = "wasm32", not(test)))]
pub use served::{listen, take};

#[cfg(not(any(
    all(unix, not(target_os = "ios"), not(test)),
    all(target_arch = "wasm32", not(test))
)))]
pub fn listen(_ctx: &egui::Context) {}

#[cfg(not(any(
    all(unix, not(target_os = "ios"), not(test)),
    all(target_arch = "wasm32", not(test))
)))]
pub fn take() -> Option<Request> {
    None
}

/// Ask the running app; its answer, or why there is none.
#[cfg(all(unix, not(target_os = "ios")))]
pub fn ask(tool: &str, args: &Value) -> Result<Value, String> {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::fs::MetadataExt;
    use std::os::unix::net::UnixStream;
    let path = socket_path();
    let closed = || {
        "Workboard is not running on this computer (or is an older version). Open the app and try again.".to_string()
    };
    // under /tmp anyone could have made the file: only the app of whoever
    // owns the data folder is asked
    if path.starts_with("/tmp") {
        let mine = std::fs::metadata(crate::model::Data::dir()).map(|m| m.uid());
        let its = std::fs::metadata(&path).map(|m| m.uid());
        if mine.is_err() || mine.ok() != its.ok() {
            return Err(closed());
        }
    }
    let mut stream = UnixStream::connect(&path).map_err(|_| closed())?;
    let wait = std::time::Duration::from_secs(ANSWER_SECS + 5);
    let _ = stream.set_read_timeout(Some(wait));
    writeln!(stream, "{}", json!({ "tool": tool, "args": args })).map_err(|e| e.to_string())?;
    let mut line = String::new();
    BufReader::new(&stream)
        .read_line(&mut line)
        .map_err(|e| format!("Workboard did not answer: {}", e))?;
    let v: Value = serde_json::from_str(&line).map_err(|_| closed())?;
    if let Some(e) = v.get("error").and_then(Value::as_str) {
        return Err(e.to_string());
    }
    Ok(v.get("ok").cloned().unwrap_or(Value::Null))
}

#[cfg(not(all(unix, not(target_os = "ios"))))]
pub fn ask(_tool: &str, _args: &Value) -> Result<Value, String> {
    Err("Controlling the app from outside is only there on a Mac.".into())
}

/// `workboard mcp` and `workboard ctl ...`: the code the program ends with;
/// None when it was started as the app.
pub fn run(args: &[String]) -> Option<i32> {
    match args.get(1).map(String::as_str) {
        Some("mcp") => Some(mcp_stdio()),
        Some("ctl") => Some(ctl(&args[2..])),
        _ => None,
    }
}

fn rpc_error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

/// The answer to one MCP message; None for a notification.
pub fn mcp_answer(
    msg: &Value,
    ask: &dyn Fn(&str, &Value) -> Result<Value, String>,
) -> Option<Value> {
    let id = msg.get("id").cloned()?;
    let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
    let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));
    let result = match method {
        "initialize" => {
            let asked = params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or("");
            let version = VERSIONS
                .iter()
                .find(|v| **v == asked)
                .copied()
                .unwrap_or("2025-06-18");
            json!({
                "protocolVersion": version,
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "workboard-app", "version": env!("CARGO_PKG_VERSION") },
                "instructions": "The Workboard app open on this computer, driven like a person at its window: get_screen reads the page and its controls, open goes to a page by its workboard:// link, press and type_text use a control by the name or id get_screen gave. Every change is the signed-in person's own and goes to their team at once, so ask before sending, deleting or inviting. The window's language is the person's (often Korean): use names as get_screen shows them. To read or search the workspace's tasks, messages and docs in bulk, the Workboard server's own MCP tools are faster than reading the window.",
            })
        }
        "ping" => json!({}),
        "tools/list" => json!({ "tools": tools() }),
        "tools/call" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            if !tools().iter().any(|t| t["name"] == name) {
                return Some(rpc_error(id, -32602, &format!("no tool named {:?}", name)));
            }
            match ask(name, &args) {
                // without indentation: it goes into the caller's context as it is
                Ok(v) => json!({
                    "content": [{ "type": "text", "text": v.to_string() }],
                    "structuredContent": v,
                    "isError": false,
                }),
                Err(e) => json!({
                    "content": [{ "type": "text", "text": e }],
                    "isError": true,
                }),
            }
        }
        _ => return Some(rpc_error(id, -32601, "method not found")),
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

/// MCP over stdin and stdout: one JSON message a line, until stdin ends.
fn mcp_stdio() -> i32 {
    use std::io::{BufRead, Write};
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let answer = match serde_json::from_str::<Value>(&line) {
            Ok(msg) => mcp_answer(&msg, &ask),
            Err(_) => Some(rpc_error(Value::Null, -32700, "parse error")),
        };
        if let Some(a) = answer {
            if writeln!(out, "{}", a).and_then(|_| out.flush()).is_err() {
                break;
            }
        }
    }
    0
}

/// `key=value` words as a tool's arguments: true/false and numbers as
/// they are, the rest as text. One word starting with `{` is the arguments
/// as JSON.
pub fn ctl_args(words: &[String]) -> Result<Value, String> {
    if let [one] = words {
        if one.trim_start().starts_with('{') {
            return serde_json::from_str(one).map_err(|e| format!("not JSON: {}", e));
        }
    }
    let mut m = serde_json::Map::new();
    for w in words {
        let Some((k, v)) = w.split_once('=') else {
            return Err(format!("expected key=value, got {:?}", w));
        };
        let value = match v {
            "true" => json!(true),
            "false" => json!(false),
            _ if k == "modifiers" => json!(v.split(',').collect::<Vec<_>>()),
            // ids are long numbers kept as text
            _ if k != "id" && k != "text" && k != "name" && k != "find" => v
                .parse::<f64>()
                .ok()
                .and_then(|n| {
                    if n.fract() == 0.0 {
                        Some(json!(n as i64))
                    } else {
                        serde_json::Number::from_f64(n).map(Value::Number)
                    }
                })
                .unwrap_or_else(|| json!(v)),
            _ => json!(v),
        };
        m.insert(k.to_string(), value);
    }
    Ok(Value::Object(m))
}

fn ctl(words: &[String]) -> i32 {
    let Some(name) = words.first() else {
        println!("workboard ctl <tool> [key=value ...]   (or one JSON object)\n");
        for t in tools() {
            let props: Vec<String> = t["inputSchema"]["properties"]
                .as_object()
                .map(|p| p.keys().cloned().collect())
                .unwrap_or_default();
            println!(
                "  {}  ({})",
                t["name"].as_str().unwrap_or(""),
                props.join(", ")
            );
            println!("      {}", t["description"].as_str().unwrap_or(""));
        }
        return 0;
    };
    let args = match ctl_args(&words[1..]) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("workboard ctl: {}", e);
            return 2;
        }
    };
    match ask(name, &args) {
        Ok(v) => {
            println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
            0
        }
        Err(e) => {
            eprintln!("workboard ctl: {}", e);
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mcp_server_lists_its_tools_and_passes_calls_on() {
        let none = |_: &str, _: &Value| -> Result<Value, String> { panic!("not asked") };
        let init = mcp_answer(
            &json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26"}}),
            &none,
        )
        .unwrap();
        assert_eq!(init["result"]["protocolVersion"], "2025-03-26");
        assert_eq!(init["result"]["serverInfo"]["name"], "workboard-app");
        // a notification gets no answer
        assert!(mcp_answer(
            &json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
            &none
        )
        .is_none());
        let list = mcp_answer(
            &json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
            &none,
        )
        .unwrap();
        let names: Vec<&str> = list["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert_eq!(
            names,
            [
                "get_screen",
                "open",
                "press",
                "type_text",
                "press_key",
                "scroll",
                "screenshot"
            ]
        );
        let call = mcp_answer(
            &json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"open","arguments":{"link":"inbox"}}}),
            &|tool, args| {
                assert_eq!((tool, args["link"].as_str()), ("open", Some("inbox")));
                Ok(json!({"page": "inbox"}))
            },
        )
        .unwrap();
        assert_eq!(call["result"]["isError"], false);
        assert_eq!(call["result"]["structuredContent"]["page"], "inbox");
        assert_eq!(call["result"]["content"][0]["text"], "{\"page\":\"inbox\"}");
        // the app's refusal is the tool's error, not the protocol's
        let failed = mcp_answer(
            &json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"press","arguments":{}}}),
            &|_, _| Err("Nothing named that".into()),
        )
        .unwrap();
        assert_eq!(failed["result"]["isError"], true);
        let unknown = mcp_answer(
            &json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"delete_all"}}),
            &none,
        )
        .unwrap();
        assert_eq!(unknown["error"]["code"], -32602);
    }

    #[test]
    fn ctl_words_become_arguments() {
        let words = |w: &[&str]| w.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            ctl_args(&words(&[
                "name=New task",
                "nth=2",
                "pointer=true",
                "id=123456789012345678"
            ]))
            .unwrap(),
            json!({"name": "New task", "nth": 2, "pointer": true, "id": "123456789012345678"})
        );
        assert_eq!(
            ctl_args(&words(&["key=K", "modifiers=cmd,shift"])).unwrap(),
            json!({"key": "K", "modifiers": ["cmd", "shift"]})
        );
        assert_eq!(
            ctl_args(&words(&["{\"link\":\"task/7\"}"])).unwrap(),
            json!({"link": "task/7"})
        );
        // typed text stays text, also when it is a number
        assert_eq!(
            ctl_args(&words(&["text=42"])).unwrap(),
            json!({"text": "42"})
        );
        assert!(ctl_args(&words(&["nonsense"])).is_err());
    }
}
