// MCP (Model Context Protocol): AI tools such as Claude Code reach the
// workspace through the server's /mcp address (or /w/<id>/mcp), as one
// person, with a key that person made in the app (Settings > MCP
// connections).
//
// Keys: `Msg::McpKeyAdd` makes one; its secret ("wbm_" and 64 hex digits)
// goes back once in `Msg::McpKeyList` and the server keeps only its sha256
// (server.json `mcp`). A key reads, or also writes when made so. Removing
// it (`Msg::McpKeyRemove`) or removing its person's access ends it. At most
// MAX_KEYS a person, CALLS_A_MINUTE calls a key.
//
// Transport: MCP's streamable HTTP, without its optional parts. Each POST
// carries one JSON-RPC message with `Authorization: Bearer <key>`; a
// request is answered with one JSON body, a notification with 202. There
// is no event stream to GET and no session to keep: every call stands on
// its own.
//
// What a key sees is what its person's app gets (`wb_sync::hidden_from`):
// not other people's DMs, private channels, Personal spaces or private
// docs, nor spaces shared without them. Writing goes through the same
// merge an app's push does (`Hub::push`), so space permissions, iPhone
// pushes, outgoing webhooks and everyone's update all apply, and what it
// changes is stamped field by field (`wb_sync::stamp`) like an app's edit.
// There is no tool that deletes anything: tasks, messages, docs and
// whiteboards are made and changed, never removed. Changes are their
// person's, in the task history like their own.
//
// Unread counts and the Inbox (get_inbox) come from the person's own
// reading state the server keeps for their devices (mine.rs): read, never
// changed, so nothing an AI reads is marked read.

use super::*;
use std::borrow::Cow;
use wb_net::McpKeyInfo;
use wb_sync::json::{array_at, text_field, u64_field};

/// Keys one person may have at once.
pub const MAX_KEYS: usize = 20;
/// Calls one key may make in a minute.
pub const CALLS_A_MINUTE: u32 = 120;
/// What a key's secret starts with.
pub const KEY_PREFIX: &str = "wbm_";
/// The longest text a tool writes (a message, comment, description; a doc
/// may be longer).
const MAX_TEXT: usize = 40_000;
const MAX_DOC: usize = 400_000;
/// Protocol versions this server speaks, newest first.
const VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

/// A key as kept: what its person is told, whose it is, and the sha256 of
/// its secret.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct McpKey {
    #[serde(flatten)]
    pub info: McpKeyInfo,
    pub member: u64,
    pub token: String,
}

impl Hub {
    /// `member`'s keys, newest first.
    pub(crate) fn mcp_keys(&self, member: u64) -> Vec<McpKeyInfo> {
        let g = self.state();
        let mut v: Vec<McpKeyInfo> = g
            .saved
            .mcp
            .iter()
            .filter(|k| k.member == member)
            .map(|k| k.info.clone())
            .collect();
        v.sort_by_key(|k| std::cmp::Reverse((k.created, k.id)));
        v
    }

    /// A new key for `member`: their keys and its secret.
    pub(crate) fn mcp_key_add(
        &self,
        member: u64,
        name: &str,
        write: bool,
    ) -> Result<(Vec<McpKeyInfo>, String), String> {
        let secret = format!("{}{}", KEY_PREFIX, hex(&random_bytes::<32>()));
        {
            let mut g = self.state();
            if !member_exists(g.canon.as_deref(), member) {
                return Err("You aren't in this workspace.".into());
            }
            if g.saved.mcp.iter().filter(|k| k.member == member).count() >= MAX_KEYS {
                return Err(format!("You can have at most {} keys.", MAX_KEYS));
            }
            let mut name: String = name.trim().chars().take(60).collect();
            if name.is_empty() {
                name = "MCP".into();
            }
            g.saved.mcp.push(McpKey {
                info: McpKeyInfo {
                    id: wb_sync::random_u64() >> 12,
                    name,
                    write,
                    created: now_ms(),
                    used: None,
                },
                member,
                token: hash_token(&secret),
            });
            g.dirty = true;
        }
        Ok((self.mcp_keys(member), secret))
    }

    /// Turn `member`'s key `id` off; their keys.
    pub(crate) fn mcp_key_remove(&self, member: u64, id: u64) -> Vec<McpKeyInfo> {
        {
            let mut g = self.state();
            let before = g.saved.mcp.len();
            g.saved
                .mcp
                .retain(|k| !(k.member == member && k.info.id == id));
            if g.saved.mcp.len() != before {
                g.dirty = true;
            }
        }
        self.mcp_keys(member)
    }

    /// The key whose secret is `secret`, noted as used now (at most once a
    /// minute, so a busy key doesn't rewrite server.json on every call).
    fn mcp_key_for(&self, secret: &str) -> Option<McpKey> {
        if !secret.starts_with(KEY_PREFIX) {
            return None;
        }
        let h = hash_token(secret);
        let mut g = self.state();
        let now = now_ms();
        let i = g.saved.mcp.iter().position(|k| same(&k.token, &h))?;
        if g.saved.mcp[i].info.used.is_none_or(|u| now - u > 60_000) {
            g.saved.mcp[i].info.used = Some(now);
            g.dirty = true;
        }
        Some(g.saved.mcp[i].clone())
    }

    /// Whether key `id` may make another call this minute.
    fn mcp_call_allowed(&self, id: u64) -> bool {
        let minute = now_ms() / 60_000;
        let mut calls = self.mcp_calls.locked();
        calls.retain(|_, (m, _)| *m == minute);
        let e = calls.entry(id).or_insert((minute, 0));
        e.1 += 1;
        e.1 <= CALLS_A_MINUTE
    }

    /// Change the team's copy as `member` with `f` (given the whole copy;
    /// check what they may see before): stamped as an app stamps its edit
    /// and merged through `push`. What `f` returned, or why not.
    pub(crate) fn mcp_edit<R>(
        self: &Arc<Self>,
        member: u64,
        f: impl FnOnce(&mut Value) -> Result<R, String>,
    ) -> Result<R, String> {
        self.edit_as(member, false, f)
    }

    /// `mcp_edit` for a change the server itself makes for `member` (the
    /// meeting notes in its "writing the notes" message): it may change what
    /// only the server puts on messages (`spaces::SERVER_MESSAGE_KEYS`).
    pub(crate) fn server_edit<R>(
        self: &Arc<Self>,
        member: u64,
        f: impl FnOnce(&mut Value) -> Result<R, String>,
    ) -> Result<R, String> {
        self.edit_as(member, true, f)
    }

    fn edit_as<R>(
        self: &Arc<Self>,
        member: u64,
        server: bool,
        f: impl FnOnce(&mut Value) -> Result<R, String>,
    ) -> Result<R, String> {
        let canon = self
            .state()
            .canon
            .clone()
            .ok_or("The workspace isn't set up on this server yet.")?;
        let mut new = (*canon).clone();
        let r = f(&mut new)?;
        wb_sync::fill_activity_ids(&mut new);
        wb_sync::fill_board_ids(&mut new);
        // the team's copy keeps no fingerprints: work them out, then note
        // what differs from them as changed now, field by field
        let mut meta = wb_sync::json::meta_of(&canon);
        meta.rehash = true;
        wb_sync::refill_hashes(&mut meta, &canon);
        wb_sync::stamp(&new, &mut meta, now_ms());
        wb_sync::json::set_meta(&mut new, &meta);
        let part =
            wb_sync::delta(&wb_sync::Summary::of(&canon), &new).ok_or("That changes nothing.")?;
        let refused = if server {
            self.push_by_server(member, "server", part)
        } else {
            self.push(member, "mcp", part)
        };
        if refused {
            return Err("The server turned that down: you may not change it.".into());
        }
        Ok(r)
    }
}

// ------------------------------------------------------------------ HTTP

/// The key in an `Authorization: Bearer` header.
fn bearer_key(headers: &axum::http::HeaderMap) -> Option<&str> {
    let v = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (scheme, rest) = v.trim().split_once(' ')?;
    scheme.eq_ignore_ascii_case("bearer").then(|| rest.trim())
}

fn rpc_error(id: Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

fn json_response(status: StatusCode, body: &Value) -> Response {
    (
        status,
        [(header::CONTENT_TYPE, "application/json")],
        body.to_string(),
    )
        .into_response()
}

/// POST /mcp: one JSON-RPC message from an AI tool.
pub(crate) async fn mcp_route(
    State(hub): State<Arc<Hub>>,
    headers: axum::http::HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    let key = bearer_key(&headers).map(|s| s.to_string());
    let res = tokio::task::spawn_blocking(move || {
        let Some(key) = key.as_deref().and_then(|k| hub.mcp_key_for(k)) else {
            let mut r = json_response(
                StatusCode::UNAUTHORIZED,
                &json!({"error": "Send a Workboard MCP key: Authorization: Bearer wbm_... (Settings > MCP connections in the app)."}),
            );
            r.headers_mut().insert(
                header::WWW_AUTHENTICATE,
                axum::http::HeaderValue::from_static("Bearer realm=\"workboard\""),
            );
            return r;
        };
        if !hub.mcp_call_allowed(key.info.id) {
            return json_response(
                StatusCode::TOO_MANY_REQUESTS,
                &rpc_error(
                    Value::Null,
                    -32000,
                    &format!(
                        "Too many calls: at most {} a minute for one key.",
                        CALLS_A_MINUTE
                    ),
                ),
            );
        }
        let msg: Value = match serde_json::from_slice(&body) {
            Ok(v) => v,
            Err(_) => {
                return json_response(
                    StatusCode::BAD_REQUEST,
                    &rpc_error(Value::Null, -32700, "Parse error"),
                )
            }
        };
        match answer(&hub, &key, &msg) {
            Some(a) => json_response(StatusCode::OK, &a),
            // a notification or a response: nothing to say back
            None => StatusCode::ACCEPTED.into_response(),
        }
    })
    .await;
    res.unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

/// GET or DELETE /mcp: this server keeps no event stream or session.
pub(crate) async fn mcp_other_route() -> Response {
    (
        StatusCode::METHOD_NOT_ALLOWED,
        [(header::ALLOW, "POST")],
        "POST JSON-RPC messages here",
    )
        .into_response()
}

/// The answer to one JSON-RPC message, None for a notification.
pub fn answer_message(
    hub_answer: impl FnOnce(&str, &Value) -> Result<Value, (i64, String)>,
    msg: &Value,
) -> Option<Value> {
    let id = msg.get("id").cloned()?;
    let Some(method) = msg.get("method").and_then(|m| m.as_str()) else {
        return Some(rpc_error(id, -32600, "Invalid request"));
    };
    let params = msg.get("params").cloned().unwrap_or(json!({}));
    Some(match hub_answer(method, &params) {
        Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
        Err((code, why)) => rpc_error(id, code, &why),
    })
}

fn answer(hub: &Arc<Hub>, key: &McpKey, msg: &Value) -> Option<Value> {
    answer_message(
        |method, params| match method {
            "initialize" => {
                let asked = params
                    .get("protocolVersion")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let version = VERSIONS
                    .iter()
                    .find(|v| **v == asked)
                    .copied()
                    .unwrap_or(VERSIONS[1]);
                Ok(json!({
                    "protocolVersion": version,
                    "capabilities": {"tools": {"listChanged": false}},
                    "serverInfo": {"name": "workboard", "title": "Workboard", "version": env!("CARGO_PKG_VERSION")},
                    "instructions": INSTRUCTIONS,
                }))
            }
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({"tools": tool_list(key.info.write)})),
            "tools/call" => {
                let name = params.get("name").and_then(|n| n.as_str()).unwrap_or("");
                let args = params.get("arguments").cloned().unwrap_or(json!({}));
                let args = if args.is_object() { args } else { json!({}) };
                let out = call(hub, key, name, &args);
                eprintln!(
                    "mcp: member {} key {} {} {}",
                    key.member,
                    key.info.id,
                    name,
                    if out.is_ok() { "ok" } else { "refused" }
                );
                Ok(tool_result(out))
            }
            _ => Err((-32601, format!("Method not found: {}", method))),
        },
        msg,
    )
}

/// A tool's answer as MCP sends it. The text is JSON without indents: it
/// goes whole into the AI's context, where spaces only take room (about a
/// third of an indented answer).
fn tool_result(out: Result<Value, String>) -> Value {
    match out {
        Ok(v) => json!({
            "content": [{"type": "text", "text": serde_json::to_string(&v).unwrap_or_default()}],
            "structuredContent": v,
            "isError": false,
        }),
        Err(why) => json!({
            "content": [{"type": "text", "text": why}],
            "isError": true,
        }),
    }
}

const INSTRUCTIONS: &str = "Workboard is a team's tasks, chat, docs and whiteboards. You act as the person whose key this is: what you write is theirs, and you see what they see. Start with get_workspace to learn the ids of people, spaces, lists, channels and whiteboards, then search, list_tasks or read_messages; get_inbox shows what is waiting for the person. Nothing can be deleted through these tools. Dates are YYYY-MM-DD in the server's time zone.";

// ------------------------------------------------------------------ tools

fn tool(name: &str, description: &str, props: Value, required: &[&str], read_only: bool) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": {"type": "object", "properties": props, "required": required},
        "annotations": {
            "readOnlyHint": read_only,
            "destructiveHint": false,
            "idempotentHint": read_only,
            "openWorldHint": false,
        },
    })
}

/// The tools a key gets: reading always, writing when it may.
pub fn tool_list(write: bool) -> Vec<Value> {
    let id = |what: &str| json!({"type": "integer", "description": what});
    let text = |what: &str| json!({"type": "string", "description": what});
    let ids =
        |what: &str| json!({"type": "array", "items": {"type": "integer"}, "description": what});
    let strings =
        |what: &str| json!({"type": "array", "items": {"type": "string"}, "description": what});
    let mut v = vec![
        tool("get_workspace", "The workspace at a glance: you (the key's person), people, spaces with their folders, lists and statuses, conversations (with how many messages you haven't read) and whiteboards, with their ids. Call it first.", json!({}), &[], true),
        tool("search", "Find tasks, docs, chat messages and whiteboards by words (any language). Best matches first: a title (task name, doc title, whiteboard name) that matches comes before text that does.", json!({
            "query": text("Words to look for"),
            "kinds": json!({"type": "array", "items": {"type": "string", "enum": SEARCH_KINDS}, "description": "Only these kinds of results (default all)"}),
            "channel_id": id("Only messages in this conversation"),
            "space_id": id("Only tasks and docs in this space"),
            "limit": id("At most this many results (default 20, at most 50)"),
        }), &["query"], true),
        tool("list_tasks", "Tasks, filtered. With no filter: the open tasks of the whole workspace. Use assignee \"me\" for the key person's own work.", json!({
            "list_id": id("Only this list"),
            "space_id": id("Only this space"),
            "assignee": json!({"description": "A person's id, or \"me\"", "type": ["integer", "string"]}),
            "status": text("Only this status (as the list names it)"),
            "include_closed": json!({"type": "boolean", "description": "Also tasks that are done or closed (default false)"}),
            "due_before": text("Due on or before this day, YYYY-MM-DD"),
            "due_after": text("Due on or after this day, YYYY-MM-DD"),
            "updated_after": text("Changed on or after this day, YYYY-MM-DD (add include_closed to see tasks closed since too)"),
            "limit": id("At most this many (default 50, at most 200)"),
        }), &[], true),
        tool("get_task", "One task in full: description, status, people, dates, tags, checklist, subtasks, comments and history.", json!({
            "task_id": id("The task"),
        }), &["task_id"], true),
        tool("list_docs", "Docs (and their sub pages), newest change first.", json!({
            "space_id": id("Only docs in this space"),
        }), &[], true),
        tool("get_doc", "One doc: its title and whole text (Markdown-like), where it is, its sub pages, comments on its text (with replies) and emoji reactions. A link to a task reads [task:<id> Its name]; get_task takes that id.", json!({
            "doc_id": id("The doc"),
        }), &["doc_id"], true),
        tool("read_messages", "A conversation's messages, oldest first (the newest ones unless before_id is given), or one thread with its replies. Attached files are listed by name, kind and size.", json!({
            "channel_id": id("The channel or direct message"),
            "thread_id": id("Read this message's thread instead"),
            "before_id": id("Only messages older than this one (to page back)"),
            "since": text("Only messages from this moment on: YYYY-MM-DD or YYYY-MM-DD HH:MM"),
            "limit": id("At most this many (default 30, at most 200)"),
        }), &["channel_id"], true),
        tool("get_inbox", "Your Inbox, as the app shows it: @mentions of you, tasks assigned to you, comments on tasks you follow and replies in threads you're in, newest first. Reading it marks nothing read.", json!({
            "tab": json!({"type": "string", "enum": ["primary", "later", "other", "cleared", "all"], "description": "Which tab (default primary)"}),
            "limit": id("At most this many (default 30, at most 200)"),
        }), &[], true),
        tool("get_whiteboard", "One whiteboard: its sticky notes, shapes (boxes, diamonds, tables...) and lines, with positions (whole board points) and ids. Each line says what it joins: from_text and to_text are the start of the text at each end.", json!({
            "whiteboard_id": id("The whiteboard"),
        }), &["whiteboard_id"], true),
    ];
    if !write {
        return v;
    }
    let priority = json!({"type": "string", "enum": ["urgent", "high", "normal", "low", "none"], "description": "Priority"});
    let note = json!({"type": "object", "properties": {
        "text": {"type": "string"},
        "x": {"type": "number"}, "y": {"type": "number"},
        "width": {"type": "number"}, "height": {"type": "number"},
        "color": {"type": "string", "description": "yellow, red, blue, green, purple or #rrggbb"},
    }, "required": ["text"]});
    let shape = json!({"type": "object", "properties": {
        "key": {"type": "string", "description": "A name for this shape, so lines in the same call can point at it"},
        "kind": {"type": "string", "enum": ["rect", "pill", "diamond", "ellipse", "text", "table"], "description": "rect by default; a table's text is its name, then a column a line"},
        "text": {"type": "string"},
        "x": {"type": "number"}, "y": {"type": "number"},
        "width": {"type": "number"}, "height": {"type": "number"},
        "color": {"type": "string", "description": "black, red, blue, green, yellow, purple or #rrggbb"},
        "filled": {"type": "boolean"},
    }, "required": ["text"]});
    let line = json!({"type": "object", "properties": {
        "from": {"type": ["integer", "string"], "description": "A shape's id, or the key of a shape made in this call"},
        "to": {"type": ["integer", "string"], "description": "Likewise"},
        "text": {"type": "string"},
        "arrow": {"type": "boolean", "description": "An arrow head at the `to` end (default true)"},
        "dashed": {"type": "boolean"},
        "elbow": {"type": "boolean", "description": "Right angles instead of a straight line"},
    }, "required": ["from", "to"]});
    let items = json!({
        "notes": {"type": "array", "items": note, "description": "Sticky notes"},
        "shapes": {"type": "array", "items": shape, "description": "Boxes and labels"},
        "lines": {"type": "array", "items": line, "description": "Lines between shapes"},
    });
    let mut board_props = items.clone();
    board_props["name"] = text("The whiteboard's name");
    let mut add_props = items;
    add_props["whiteboard_id"] = id("The whiteboard");
    v.extend([
        tool("create_task", "Make a task in a list, as the key's person.", json!({
            "list_id": id("The list it goes in"),
            "name": text("Its name"),
            "description": text("What it is about"),
            "status": text("A status of its list (else the first one)"),
            "priority": priority,
            "assignees": ids("People's ids"),
            "due": text("Due day, YYYY-MM-DD"),
            "start": text("Start day, YYYY-MM-DD"),
            "tags": strings("Tags"),
            "checklist": strings("Checklist items"),
            "parent_task_id": id("Make it a subtask of this task (in the same list)"),
        }), &["list_id", "name"], false),
        tool("update_task", "Change a task: only the fields given change. Lists of people and tags replace the old ones. Tasks can't be deleted.", json!({
            "task_id": id("The task"),
            "name": text("New name"),
            "description": text("New description (replaces it)"),
            "status": text("A status of its list"),
            "priority": priority,
            "assignees": ids("Everyone it is assigned to now"),
            "due": text("Due day, YYYY-MM-DD, or \"\" for none"),
            "start": text("Start day, YYYY-MM-DD, or \"\" for none"),
            "tags": strings("All its tags now"),
            "list_id": id("Move it to this list"),
            "add_checklist": strings("Checklist items to add"),
            "check": ids("Checklist items to tick (0 is the first)"),
            "uncheck": ids("Checklist items to untick"),
        }), &["task_id"], false),
        tool("add_comment", "Comment on a task, as the key's person. @Name mentions notify.", json!({
            "task_id": id("The task"),
            "text": text("The comment"),
        }), &["task_id", "text"], false),
        tool("send_message", "Post a message in a channel or direct message, or reply in a thread, as the key's person. @Name mentions notify.", json!({
            "channel_id": id("The conversation"),
            "text": text("The message"),
            "thread_id": id("Reply in this message's thread"),
        }), &["channel_id", "text"], false),
        tool("create_doc", "Write a new doc (or a sub page of one).", json!({
            "title": text("Its title"),
            "body": text("Its text"),
            "space_id": id("The space it belongs to (else the workspace's)"),
            "parent_doc_id": id("Make it a sub page of this doc"),
        }), &["title"], false),
        tool("update_doc", "Change a doc's title or text, or add to its end. The text before is kept in its version history.", json!({
            "doc_id": id("The doc"),
            "title": text("New title"),
            "body": text("New text (replaces all of it)"),
            "append": text("Text to add at the end"),
        }), &["doc_id"], false),
        tool("create_whiteboard", "Make a whiteboard, with notes, shapes and lines on it if given. Positions are board points (x right, y down); left out, things are laid out in rows.", board_props, &["name"], false),
        tool("add_to_whiteboard", "Put sticky notes, shapes and lines on a whiteboard. Left out, positions go below what is there.", add_props, &["whiteboard_id"], false),
        tool("update_whiteboard_item", "Change a note's or shape's text, place, size or colour, or a line's words.", json!({
            "whiteboard_id": id("The whiteboard"),
            "item_id": id("The note, shape or line"),
            "text": text("New text"),
            "x": {"type": "number"}, "y": {"type": "number"},
            "width": {"type": "number"}, "height": {"type": "number"},
            "color": text("New colour"),
        }), &["whiteboard_id", "item_id"], false),
    ]);
    v
}

/// What a call reads: the person's copy of the workspace.
struct View<'a> {
    member: u64,
    manages: bool,
    copy: Cow<'a, Value>,
    names: HashMap<u64, String>,
    /// The person's own reading state (where they have read up to, their
    /// Inbox rows moved to Later or Cleared, their notification settings),
    /// as their devices keep it in step through the server (mine.rs); None
    /// when no device of theirs has sent it yet.
    mine: Option<wb_sync::mine::MineView>,
}

use std::collections::HashMap;

impl<'a> View<'a> {
    fn new(copy: Cow<'a, Value>, member: u64, manages: bool) -> View<'a> {
        let names = array_at(&copy, "members")
            .iter()
            .filter_map(|m| {
                let n = wb_sync::json::shown_name(m);
                Some((u64_field(m, "id")?, n))
            })
            .collect();
        View {
            member,
            manages,
            copy,
            names,
            mine: None,
        }
    }

    fn name(&self, id: u64) -> String {
        self.names
            .get(&id)
            .cloned()
            .unwrap_or_else(|| format!("person {}", id))
    }

    fn people(&self, ids: &[Value]) -> Vec<Value> {
        ids.iter()
            .filter_map(|v| v.as_u64())
            .map(|i| json!({"id": i, "name": self.name(i)}))
            .collect()
    }

    fn tasks(&self) -> impl Iterator<Item = &Value> {
        array_at(&self.copy, "tasks")
            .iter()
            .filter(|t| t["archived"] != true)
    }

    fn task(&self, id: u64) -> Result<&Value, String> {
        array_at(&self.copy, "tasks")
            .iter()
            .find(|t| u64_field(t, "id") == Some(id))
            .ok_or_else(|| format!("There's no task {} (or you can't see it).", id))
    }

    /// The space that holds list `list`, and its folder's name if any.
    fn space_of_list(&self, list: u64) -> Option<(&Value, Option<String>, String)> {
        for s in array_at(&self.copy, "spaces") {
            for l in array_at(s, "lists") {
                if u64_field(l, "id") == Some(list) {
                    return Some((s, None, text_field(l, "name")));
                }
            }
            for f in array_at(s, "folders") {
                for l in array_at(f, "lists") {
                    if u64_field(l, "id") == Some(list) {
                        return Some((s, Some(text_field(f, "name")), text_field(l, "name")));
                    }
                }
            }
        }
        None
    }

    /// "Space / Folder / List" for list `list`.
    fn list_path(&self, list: u64) -> String {
        match self.space_of_list(list) {
            Some((s, f, l)) => match f {
                Some(f) => format!("{} / {} / {}", text_field(s, "name"), f, l),
                None => format!("{} / {}", text_field(s, "name"), l),
            },
            None => String::new(),
        }
    }

    /// The statuses tasks of list `list` may have: (name, kind).
    fn statuses(&self, list: u64) -> Vec<(String, String)> {
        let from = |s: &Value| -> Vec<(String, String)> {
            array_at(s, "statuses")
                .iter()
                .map(|x| (text_field(x, "name"), text_field(x, "kind")))
                .collect()
        };
        match self.space_of_list(list).map(|(s, _, _)| from(s)) {
            Some(v) if !v.is_empty() => v,
            _ => vec![
                ("to do".into(), "Open".into()),
                ("in progress".into(), "Custom".into()),
                ("complete".into(), "Closed".into()),
            ],
        }
    }

    fn closed(&self, t: &Value) -> bool {
        let list = u64_field(t, "list_id").unwrap_or(0);
        let st = text_field(t, "status");
        self.statuses(list)
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(&st))
            .is_some_and(|(_, k)| k == "Done" || k == "Closed")
    }

    /// What the person may do in the space holding list `list`.
    fn level_in_list(&self, list: u64) -> Option<wb_sync::Level> {
        let (s, _, _) = self.space_of_list(list)?;
        wb_sync::space_level(s, self.member, self.manages)
    }

    fn channel(&self, id: u64) -> Result<&Value, String> {
        array_at(&self.copy, "channels")
            .iter()
            .find(|c| u64_field(c, "id") == Some(id))
            .ok_or_else(|| format!("There's no conversation {} (or you can't see it).", id))
    }

    fn channel_title(&self, c: &Value) -> String {
        if c["kind"] == "Direct" {
            let others: Vec<String> = array_at(c, "members")
                .iter()
                .filter_map(|m| m.as_u64())
                .filter(|m| *m != self.member)
                .map(|m| self.name(m))
                .collect();
            if others.is_empty() {
                "Direct message with yourself".into()
            } else {
                format!("Direct message with {}", others.join(", "))
            }
        } else {
            format!("#{}", text_field(c, "name"))
        }
    }

    /// Messages from others in conversation `c` after where the person has
    /// read up to, as their devices keep it; None when no device of theirs
    /// has told the server. (The app also counts by the message ids it has
    /// seen; the server has only the time read up to.)
    fn unread(&self, c: &Value) -> Option<usize> {
        let mine = self.mine.as_ref().filter(|m| !m.read.is_empty())?;
        let read = u64_field(c, "id")
            .and_then(|id| mine.read.get(&id).copied())
            .unwrap_or(0);
        Some(
            array_at(c, "messages")
                .iter()
                .filter(|m| m.get("thread_of").is_none())
                .filter(|m| {
                    u64_field(m, "author") != Some(self.member) || wb_sync::json::from_bot(m)
                })
                // imported history isn't new to anyone
                .filter(|m| m.get("imported").is_none_or(|i| i.is_null()))
                .filter(|m| m["ts"].as_i64().unwrap_or(0) > read)
                .count(),
        )
    }

    fn doc(&self, id: u64) -> Result<&Value, String> {
        array_at(&self.copy, "docs")
            .iter()
            .find(|d| u64_field(d, "id") == Some(id))
            .ok_or_else(|| format!("There's no doc {} (or you can't see it).", id))
    }

    fn whiteboard(&self, id: u64) -> Result<&Value, String> {
        array_at(&self.copy, "extra.whiteboards")
            .iter()
            .find(|d| u64_field(d, "id") == Some(id))
            .ok_or_else(|| format!("There's no whiteboard {}.", id))
    }

    fn space_name(&self, id: u64) -> String {
        array_at(&self.copy, "spaces")
            .iter()
            .find(|s| u64_field(s, "id") == Some(id))
            .map(|s| text_field(s, "name"))
            .unwrap_or_default()
    }

    /// What the person may do with doc `d`: in a space by its level, else
    /// anything (docs outside spaces are everyone's).
    fn may_edit_doc(&self, d: &Value) -> bool {
        match u64_field(d, "space") {
            Some(s) => array_at(&self.copy, "spaces")
                .iter()
                .find(|x| u64_field(x, "id") == Some(s))
                .and_then(|x| wb_sync::space_level(x, self.member, self.manages))
                .is_some_and(|l| l >= wb_sync::Level::Edit),
            None => true,
        }
    }
}

fn when(ts: i64) -> String {
    use chrono::TimeZone;
    chrono::Local
        .timestamp_opt(ts, 0)
        .single()
        .map(|t| t.format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_default()
}

fn priority_name(p: u64) -> &'static str {
    match p {
        1 => "urgent",
        2 => "high",
        3 => "normal",
        4 => "low",
        _ => "none",
    }
}

/// The app's priority labels, for history lines.
fn priority_label(p: u64) -> &'static str {
    match p {
        1 => "Urgent",
        2 => "High",
        3 => "Normal",
        4 => "Low",
        _ => "No Priority",
    }
}

fn priority_of(v: &Value) -> Result<u64, String> {
    if let Some(n) = v.as_u64() {
        return if n <= 4 {
            Ok(n)
        } else {
            Err("A priority is urgent, high, normal, low or none.".into())
        };
    }
    match v.as_str().unwrap_or("").trim().to_lowercase().as_str() {
        "urgent" => Ok(1),
        "high" => Ok(2),
        "normal" => Ok(3),
        "low" => Ok(4),
        "none" | "" => Ok(0),
        _ => Err("A priority is urgent, high, normal, low or none.".into()),
    }
}

fn day_of(v: &Value, what: &str) -> Result<Option<String>, String> {
    let s = v.as_str().unwrap_or("").trim();
    if s.is_empty() || v.is_null() {
        return Ok(None);
    }
    chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .map(|d| Some(d.format("%Y-%m-%d").to_string()))
        .map_err(|_| format!("{} is a day written YYYY-MM-DD.", what))
}

/// The moment `v` names, in seconds: "YYYY-MM-DD" (its start) or
/// "YYYY-MM-DD HH:MM", in the server's time zone; None when not given.
fn moment_of(v: Option<&Value>, what: &str) -> Result<Option<i64>, String> {
    use chrono::TimeZone;
    let s = v.and_then(|v| v.as_str()).unwrap_or("").trim();
    if s.is_empty() {
        return Ok(None);
    }
    let at = chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M")
        .or_else(|_| {
            chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d")
                .map(|d| d.and_hms_opt(0, 0, 0).unwrap_or_default())
        })
        .map_err(|_| format!("{} is written YYYY-MM-DD or YYYY-MM-DD HH:MM.", what))?;
    chrono::Local
        .from_local_datetime(&at)
        .earliest()
        .map(|t| Some(t.timestamp()))
        .ok_or_else(|| format!("{} isn't a time that happens here.", what))
}

/// A day as the app writes it in a task's history: "Today", "Fri",
/// "Nov 16", "1/5/27".
fn history_day(day: &str) -> String {
    use chrono::Datelike;
    let Ok(d) = chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d") else {
        return day.to_string();
    };
    let t = chrono::Local::now().date_naive();
    match (d - t).num_days() {
        0 => "Today".into(),
        1 => "Tomorrow".into(),
        -1 => "Yesterday".into(),
        2..=6 => d.format("%a").to_string(),
        _ if d.year() == t.year() => d.format("%b %-d").to_string(),
        _ => d.format("%-m/%-d/%y").to_string(),
    }
}

fn arg_u64(args: &Value, key: &str) -> Option<u64> {
    let v = args.get(key)?;
    v.as_u64()
        .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
}

fn need_u64(args: &Value, key: &str) -> Result<u64, String> {
    arg_u64(args, key).ok_or_else(|| format!("{} is needed (a number).", key))
}

fn arg_text(args: &Value, key: &str) -> Option<String> {
    args.get(key)
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
}

fn need_text(args: &Value, key: &str, max: usize) -> Result<String, String> {
    let t = arg_text(args, key).unwrap_or_default();
    let t = t.trim();
    if t.is_empty() {
        return Err(format!("{} is needed.", key));
    }
    if t.chars().count() > max {
        return Err(format!("{} is too long (at most {} characters).", key, max));
    }
    Ok(t.to_string())
}

fn arg_list(args: &Value, key: &str) -> Option<Vec<Value>> {
    args.get(key).and_then(|v| v.as_array()).cloned()
}

fn new_id() -> u64 {
    wb_sync::random_u64() >> 12
}

fn now_s() -> i64 {
    now_ms() / 1000
}

/// Run tool `name` for `key`'s person.
fn call(hub: &Arc<Hub>, key: &McpKey, name: &str, args: &Value) -> Result<Value, String> {
    let member = key.member;
    let mine = hub.state().saved.mine.get(&member).cloned();
    // (what they may see, copied once for everyone who sees the same)
    let (copy, manages) = hub
        .view_for(member)
        .ok_or("The workspace isn't set up on this server yet.")?;
    if !member_exists(Some(&copy), member) {
        return Err("This key's person isn't in the workspace any more.".into());
    }
    let mut v = View::new(Cow::Borrowed(&*copy), member, manages);
    v.mine = mine.map(|m| wb_sync::mine::resolve(&m));
    let writes = matches!(
        name,
        "create_task"
            | "update_task"
            | "add_comment"
            | "send_message"
            | "create_doc"
            | "update_doc"
            | "create_whiteboard"
            | "add_to_whiteboard"
            | "update_whiteboard_item"
    );
    if writes && !key.info.write {
        return Err(
            "This key only reads. Make a key that may write in Settings > MCP connections.".into(),
        );
    }
    match name {
        "get_workspace" => get_workspace(&v),
        "search" => search(&v, args),
        "list_tasks" => list_tasks(&v, args),
        "get_task" => get_task(&v, args),
        "list_docs" => list_docs(&v, args),
        "get_doc" => get_doc(&v, args),
        "read_messages" => read_messages(&v, args),
        "get_whiteboard" => get_whiteboard(&v, args),
        "get_inbox" => get_inbox(&v, args),
        "create_task" => create_task(hub, &v, args),
        "update_task" => update_task(hub, &v, args),
        "add_comment" => add_comment(hub, &v, args),
        "send_message" => send_message(hub, &v, args),
        "create_doc" => create_doc(hub, &v, args),
        "update_doc" => update_doc(hub, &v, args),
        "create_whiteboard" => create_whiteboard(hub, &v, args),
        "add_to_whiteboard" => add_to_whiteboard(hub, &v, args),
        "update_whiteboard_item" => update_whiteboard_item(hub, &v, args),
        _ => Err(format!("There's no tool called {}.", name)),
    }
}

// ------------------------------------------------------------- reading

fn get_workspace(v: &View) -> Result<Value, String> {
    let people: Vec<Value> = array_at(&v.copy, "members")
        .iter()
        .filter_map(|m| {
            let id = u64_field(m, "id")?;
            let mut p = json!({"id": id, "name": v.name(id)});
            for k in ["title", "email"] {
                let s = text_field(m, k);
                if !s.is_empty() {
                    p[k] = json!(s);
                }
            }
            Some(p)
        })
        .collect();
    let list_json = |l: &Value| json!({"id": u64_field(l, "id"), "name": text_field(l, "name")});
    let spaces: Vec<Value> = array_at(&v.copy, "spaces")
        .iter()
        .filter(|s| s["archived"] != true)
        .map(|s| {
            let mut o = json!({
                "id": u64_field(s, "id"),
                "name": text_field(s, "name"),
                "statuses": array_at(s, "statuses").iter().map(|x| text_field(x, "name")).collect::<Vec<_>>(),
                "lists": array_at(s, "lists").iter().filter(|l| l["archived"] != true).map(list_json).collect::<Vec<_>>(),
                "folders": array_at(s, "folders").iter().filter(|f| f["archived"] != true).map(|f| json!({
                    "id": u64_field(f, "id"),
                    "name": text_field(f, "name"),
                    "lists": array_at(f, "lists").iter().filter(|l| l["archived"] != true).map(list_json).collect::<Vec<_>>(),
                })).collect::<Vec<_>>(),
            });
            if u64_field(s, "private_owner").is_some() {
                o["personal"] = json!(true);
            }
            if let Some(l) = wb_sync::space_level(s, v.member, v.manages) {
                if l < wb_sync::Level::Edit {
                    o["you_may"] = json!(match l {
                        wb_sync::Level::Comment => "comment",
                        _ => "view",
                    });
                }
            }
            o
        })
        .collect();
    let channels: Vec<Value> = array_at(&v.copy, "channels")
        .iter()
        .map(|c| {
            let mut o = json!({
                "id": u64_field(c, "id"),
                "name": v.channel_title(c),
                "kind": if c["kind"] == "Direct" { "direct" } else { "channel" },
            });
            if c["private"] == true {
                o["private"] = json!(true);
            }
            let topic = text_field(c, "topic");
            if !topic.is_empty() {
                o["topic"] = json!(topic);
            }
            if let Some(n) = v.unread(c) {
                o["unread"] = json!(n);
            }
            o
        })
        .collect();
    let boards: Vec<Value> = array_at(&v.copy, "extra.whiteboards")
        .iter()
        .map(|b| json!({"id": u64_field(b, "id"), "name": text_field(b, "name")}))
        .collect();
    let docs = array_at(&v.copy, "docs")
        .iter()
        .filter(|d| d["archived"] != true)
        .count();
    Ok(json!({
        "workspace": text_field(&v.copy, "workspace"),
        "you": {"id": v.member, "name": v.name(v.member)},
        "today": chrono::Local::now().format("%Y-%m-%d (%A)").to_string(),
        "people": people,
        "spaces": spaces,
        "channels": channels,
        "whiteboards": boards,
        "docs": docs,
        "open_tasks": v.tasks().filter(|t| !v.closed(t)).count(),
    }))
}

fn task_summary(v: &View, t: &Value) -> Value {
    let list = u64_field(t, "list_id").unwrap_or(0);
    let mut o = json!({
        "id": u64_field(t, "id"),
        "name": text_field(t, "name"),
        "status": text_field(t, "status"),
        "list_id": list,
        "list": v.list_path(list),
    });
    let who = v.people(array_at(t, "assignees"));
    if !who.is_empty() {
        o["assignees"] = json!(who);
    }
    let p = u64_field(t, "priority").unwrap_or(0);
    if p != 0 {
        o["priority"] = json!(priority_name(p));
    }
    for k in ["due", "start"] {
        if let Some(d) = t.get(k).and_then(|d| d.as_str()) {
            o[k] = json!(d);
        }
    }
    if let Some(p) = u64_field(t, "parent") {
        o["parent_task_id"] = json!(p);
    }
    o
}

/// One line of text an item is found by, lower case.
fn found_by(parts: &[&str]) -> String {
    parts.join("\n").to_lowercase()
}

fn snippet(text: &str, words: &[String]) -> String {
    let low = text.to_lowercase();
    let at = words.iter().filter_map(|w| low.find(w.as_str())).min();
    let chars: Vec<char> = text.chars().collect();
    let start_byte = at.unwrap_or(0);
    // the char index of that byte, then some before it
    let start = text[..start_byte.min(text.len())]
        .chars()
        .count()
        .saturating_sub(60);
    let s: String = chars.iter().skip(start).take(220).collect();
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if start > 0 {
        format!("…{}", s)
    } else {
        s
    }
}

/// How well an item matches the words looked for (0: not at all). A word
/// in its title (a task's or whiteboard's name, a doc's title) counts ten
/// times one only in its text; a title that is the whole query, or starts
/// with it, comes before any other. `title` and `body` are lower case.
fn match_score(words: &[String], query: &str, title: &str, body: &str) -> usize {
    let in_title = words.iter().filter(|w| title.contains(w.as_str())).count();
    let in_body = words
        .iter()
        .filter(|w| !title.contains(w.as_str()) && body.contains(w.as_str()))
        .count();
    if in_title + in_body == 0 {
        return 0;
    }
    let title = title.trim();
    let bonus = if !query.is_empty() && title == query {
        100
    } else if !query.is_empty() && title.starts_with(query) {
        50
    } else {
        0
    };
    in_title * 10 + in_body + bonus
}

/// What `search` finds.
const SEARCH_KINDS: [&str; 4] = ["task", "doc", "message", "whiteboard"];

/// The kinds `search` is asked for (all when none are given). A channel
/// holds only messages, a space only tasks and docs.
fn search_kinds(args: &Value) -> Result<Vec<&'static str>, String> {
    let asked: Vec<String> = match args.get("kinds") {
        None | Some(Value::Null) => vec![],
        Some(Value::String(k)) => vec![k.clone()],
        Some(Value::Array(a)) => a
            .iter()
            .map(|k| k.as_str().map(|s| s.to_string()))
            .collect::<Option<_>>()
            .ok_or("kinds is a list of words: task, doc, message, whiteboard.")?,
        Some(_) => return Err("kinds is a list of words: task, doc, message, whiteboard.".into()),
    };
    let mut kinds: Vec<&'static str> = vec![];
    for k in &asked {
        let k = k.trim().to_lowercase();
        let k = k.strip_suffix('s').unwrap_or(&k);
        let found = SEARCH_KINDS
            .iter()
            .find(|x| **x == k)
            .ok_or_else(|| format!("{} isn't a kind: use task, doc, message or whiteboard.", k))?;
        if !kinds.contains(found) {
            kinds.push(found);
        }
    }
    if kinds.is_empty() {
        kinds = SEARCH_KINDS.to_vec();
    }
    if arg_u64(args, "channel_id").is_some() {
        kinds.retain(|k| *k == "message");
    }
    if arg_u64(args, "space_id").is_some() {
        kinds.retain(|k| *k == "task" || *k == "doc");
    }
    if kinds.is_empty() {
        return Err("A channel holds only messages, and a space only tasks and docs.".into());
    }
    Ok(kinds)
}

fn search(v: &View, args: &Value) -> Result<Value, String> {
    let q = need_text(args, "query", 1_000)?;
    let limit = arg_u64(args, "limit").unwrap_or(20).clamp(1, 50) as usize;
    let kinds = search_kinds(args)?;
    let channel = arg_u64(args, "channel_id");
    let space = arg_u64(args, "space_id");
    if let Some(c) = channel {
        v.channel(c)?;
    }
    let in_space = |list: u64| {
        space.is_none_or(|s| {
            v.space_of_list(list)
                .is_some_and(|(x, _, _)| u64_field(x, "id") == Some(s))
        })
    };
    let mut words = crate::ai::terms(&q);
    if words.is_empty() {
        words = vec![q.to_lowercase()];
    }
    let query = q.trim().to_lowercase();
    // (score, newest, result)
    let mut found: Vec<(usize, i64, Value)> = vec![];
    let mut consider = |score: usize, at: i64, shown: &str, mut r: Value| {
        if score > 0 {
            r["snippet"] = json!(snippet(shown, &words));
            found.push((score, at, r));
        }
    };
    let score = |title: &str, body: &str| match_score(&words, &query, &found_by(&[title]), body);
    for t in v
        .tasks()
        .filter(|_| kinds.contains(&"task"))
        .filter(|t| in_space(u64_field(t, "list_id").unwrap_or(0)))
    {
        let comments: Vec<String> = array_at(t, "activity")
            .iter()
            .filter(|a| a["comment"] == true)
            .map(|a| text_field(a, "text"))
            .collect();
        let tags: Vec<&str> = array_at(t, "tags")
            .iter()
            .filter_map(|x| x.as_str())
            .collect();
        let name = text_field(t, "name");
        let desc = text_field(t, "description");
        let all = format!(
            "{}\n{}\n{}\n{}",
            name,
            desc,
            tags.join(" "),
            comments.join("\n")
        );
        // (the result is made only for a match)
        let s = score(&name, &found_by(&[&all]));
        if s == 0 {
            continue;
        }
        let mut r = task_summary(v, t);
        r["kind"] = json!("task");
        consider(s, t["updated"].as_i64().unwrap_or(0), &all, r);
    }
    for d in array_at(&v.copy, "docs")
        .iter()
        .filter(|_| kinds.contains(&"doc"))
        .filter(|d| d["archived"] != true)
        .filter(|d| space.is_none_or(|s| u64_field(d, "space") == Some(s)))
    {
        let title = clean_title(&text_field(d, "title"));
        let body = text_field(d, "body");
        consider(
            score(&title, &found_by(&[&title, &body])),
            d["updated"].as_i64().unwrap_or(0),
            &format!("{}\n{}", title, body),
            json!({"kind": "doc", "id": u64_field(d, "id"), "title": title}),
        );
    }
    for c in array_at(&v.copy, "channels")
        .iter()
        .filter(|_| kinds.contains(&"message"))
        .filter(|c| channel.is_none_or(|x| u64_field(c, "id") == Some(x)))
    {
        let ch = u64_field(c, "id").unwrap_or(0);
        let title = v.channel_title(c);
        // a channel's name helps its messages that match (less than an
        // item's own title); a direct message's "name" is only its people
        let channel_name = if c["kind"] == "Direct" {
            String::new()
        } else {
            text_field(c, "name").to_lowercase()
        };
        for m in array_at(c, "messages") {
            if m.get("thread_of").is_some() {
                continue;
            }
            let top = u64_field(m, "id").unwrap_or(0);
            for (msg, thread) in std::iter::once((m, None))
                .chain(array_at(m, "replies").iter().map(|r| (r, Some(top))))
            {
                let text = text_field(msg, "text");
                let mut s = match_score(&words, &query, "", &found_by(&[&text]));
                if s == 0 {
                    continue;
                }
                s += 5 * words
                    .iter()
                    .filter(|w| channel_name.contains(w.as_str()))
                    .count();
                let mut r = json!({
                    "kind": "message",
                    "id": u64_field(msg, "id"),
                    "channel_id": ch,
                    "channel": title,
                    "author": v.name(u64_field(msg, "author").unwrap_or(0)),
                    "at": when(msg["ts"].as_i64().unwrap_or(0)),
                });
                if let Some(t) = thread {
                    r["thread_id"] = json!(t);
                }
                consider(s, msg["ts"].as_i64().unwrap_or(0), &text, r);
            }
        }
    }
    for b in array_at(&v.copy, "extra.whiteboards")
        .iter()
        .filter(|_| kinds.contains(&"whiteboard"))
    {
        let name = text_field(b, "name");
        let mut texts = vec![name.clone()];
        for k in ["notes", "shapes", "lines"] {
            texts.extend(array_at(b, k).iter().map(|x| text_field(x, "text")));
        }
        let all = texts.join("\n");
        consider(
            score(&name, &found_by(&[&all])),
            0,
            &all,
            json!({"kind": "whiteboard", "id": u64_field(b, "id"), "name": name}),
        );
    }
    // best first; the newest of equals first
    found.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
    let total = found.len();
    let results: Vec<Value> = found.into_iter().take(limit).map(|f| f.2).collect();
    Ok(json!({"results": results, "found": total}))
}

fn list_tasks(v: &View, args: &Value) -> Result<Value, String> {
    let list = arg_u64(args, "list_id");
    let space = arg_u64(args, "space_id");
    let assignee = match args.get("assignee") {
        Some(a)
            if a.as_str()
                .is_some_and(|s| s.trim().eq_ignore_ascii_case("me")) =>
        {
            Some(v.member)
        }
        Some(a) => a
            .as_u64()
            .or_else(|| a.as_str().and_then(|s| s.trim().parse().ok())),
        None => None,
    };
    let status = arg_text(args, "status").map(|s| s.trim().to_lowercase());
    let closed_too = args["include_closed"] == true;
    let before = day_of(args.get("due_before").unwrap_or(&Value::Null), "due_before")?;
    let after = day_of(args.get("due_after").unwrap_or(&Value::Null), "due_after")?;
    let changed_after = match day_of(
        args.get("updated_after").unwrap_or(&Value::Null),
        "updated_after",
    )? {
        Some(d) => moment_of(Some(&json!(d)), "updated_after")?,
        None => None,
    };
    let limit = arg_u64(args, "limit").unwrap_or(50).clamp(1, 200) as usize;
    let in_space = |t: &Value| -> bool {
        let Some(s) = space else { return true };
        v.space_of_list(u64_field(t, "list_id").unwrap_or(0))
            .is_some_and(|(x, _, _)| u64_field(x, "id") == Some(s))
    };
    let mut tasks: Vec<&Value> = v
        .tasks()
        .filter(|t| list.is_none_or(|l| u64_field(t, "list_id") == Some(l)))
        .filter(|t| in_space(t))
        .filter(|t| {
            assignee.is_none_or(|a| {
                array_at(t, "assignees")
                    .iter()
                    .any(|x| x.as_u64() == Some(a))
            })
        })
        .filter(|t| {
            status
                .as_ref()
                .is_none_or(|s| text_field(t, "status").to_lowercase() == *s)
        })
        .filter(|t| closed_too || status.is_some() || !v.closed(t))
        .filter(|t| changed_after.is_none_or(|a| t["updated"].as_i64().unwrap_or(0) >= a))
        .filter(|t| {
            let due = t.get("due").and_then(|d| d.as_str());
            before
                .as_ref()
                .is_none_or(|b| due.is_some_and(|d| d <= b.as_str()))
                && after
                    .as_ref()
                    .is_none_or(|a| due.is_some_and(|d| d >= a.as_str()))
        })
        .collect();
    // due soonest first (none last), then the newest change
    tasks.sort_by_key(|t| {
        (
            t.get("due")
                .and_then(|d| d.as_str())
                .map(|d| d.to_string())
                .unwrap_or_else(|| "9999".into()),
            std::cmp::Reverse(t["updated"].as_i64().unwrap_or(0)),
        )
    });
    let total = tasks.len();
    Ok(json!({
        "tasks": tasks.iter().take(limit).map(|t| task_summary(v, t)).collect::<Vec<_>>(),
        "found": total,
    }))
}

fn get_task(v: &View, args: &Value) -> Result<Value, String> {
    let id = need_u64(args, "task_id")?;
    let t = v.task(id)?;
    let mut o = task_summary(v, t);
    o["description"] = json!(text_field(t, "description"));
    let tags: Vec<&str> = array_at(t, "tags")
        .iter()
        .filter_map(|x| x.as_str())
        .collect();
    if !tags.is_empty() {
        o["tags"] = json!(tags);
    }
    let watchers = v.people(array_at(t, "watchers"));
    if !watchers.is_empty() {
        o["watchers"] = json!(watchers);
    }
    let checklist: Vec<Value> = array_at(t, "checklist")
        .iter()
        .enumerate()
        .map(|(i, c)| json!({"index": i, "text": text_field(c, "text"), "done": c["done"] == true}))
        .collect();
    if !checklist.is_empty() {
        o["checklist"] = json!(checklist);
    }
    let subtasks: Vec<Value> = v
        .tasks()
        .filter(|s| u64_field(s, "parent") == Some(id))
        .map(|s| json!({"id": u64_field(s, "id"), "name": text_field(s, "name"), "status": text_field(s, "status")}))
        .collect();
    if !subtasks.is_empty() {
        o["subtasks"] = json!(subtasks);
    }
    if let Some(m) = u64_field(t, "estimate_min") {
        o["estimate_minutes"] = json!(m);
    }
    if t["archived"] == true {
        o["archived"] = json!(true);
    }
    if t["milestone"] == true {
        o["milestone"] = json!(true);
    }
    let activity = array_at(t, "activity");
    let comments: Vec<Value> = activity
        .iter()
        .filter(|a| a["comment"] == true)
        .map(|a| {
            json!({
                "id": u64_field(a, "id"),
                "author": v.name(u64_field(a, "author").unwrap_or(0)),
                "at": when(a["ts"].as_i64().unwrap_or(0)),
                "text": text_field(a, "text"),
            })
        })
        .collect();
    let n = comments.len();
    o["comments"] = json!(comments
        .into_iter()
        .skip(n.saturating_sub(50))
        .collect::<Vec<_>>());
    let history: Vec<String> = activity
        .iter()
        .filter(|a| a["comment"] != true)
        .map(|a| {
            format!(
                "{} {} {}",
                when(a["ts"].as_i64().unwrap_or(0)),
                v.name(u64_field(a, "author").unwrap_or(0)),
                text_field(a, "text")
            )
        })
        .collect();
    let n = history.len();
    o["history"] = json!(history
        .into_iter()
        .skip(n.saturating_sub(30))
        .collect::<Vec<_>>());
    o["statuses_of_its_list"] = json!(v
        .statuses(u64_field(t, "list_id").unwrap_or(0))
        .into_iter()
        .map(|s| s.0)
        .collect::<Vec<_>>());
    o["created"] = json!(when(t["created"].as_i64().unwrap_or(0)));
    o["updated"] = json!(when(t["updated"].as_i64().unwrap_or(0)));
    Ok(o)
}

fn list_docs(v: &View, args: &Value) -> Result<Value, String> {
    let space = arg_u64(args, "space_id");
    let mut docs: Vec<&Value> = array_at(&v.copy, "docs")
        .iter()
        .filter(|d| d["archived"] != true)
        .filter(|d| space.is_none_or(|s| u64_field(d, "space") == Some(s)))
        .collect();
    docs.sort_by_key(|d| std::cmp::Reverse(d["updated"].as_i64().unwrap_or(0)));
    Ok(json!({"docs": docs.iter().map(|d| {
        let mut o = json!({
            "id": u64_field(d, "id"),
            "title": clean_title(&text_field(d, "title")),
            "updated": when(d["updated"].as_i64().unwrap_or(0)),
        });
        if let Some(s) = u64_field(d, "space") {
            o["space"] = json!(v.space_name(s));
        }
        if let Some(p) = u64_field(d, "parent") {
            o["parent_doc_id"] = json!(p);
        }
        o
    }).collect::<Vec<_>>()}))
}

fn get_doc(v: &View, args: &Value) -> Result<Value, String> {
    let id = need_u64(args, "doc_id")?;
    let d = v.doc(id)?;
    let mut o = json!({
        "id": id,
        "title": clean_title(&text_field(d, "title")),
        "body": name_task_links(v, &text_field(d, "body")),
        "owner": v.name(u64_field(d, "owner").unwrap_or(0)),
        "updated": when(d["updated"].as_i64().unwrap_or(0)),
        "you_may_edit": v.may_edit_doc(d),
    });
    if let Some(s) = u64_field(d, "space") {
        o["space"] = json!(v.space_name(s));
    }
    if let Some(p) = u64_field(d, "parent") {
        o["parent_doc_id"] = json!(p);
    }
    let subs: Vec<Value> = array_at(&v.copy, "docs")
        .iter()
        .filter(|x| u64_field(x, "parent") == Some(id) && x["archived"] != true)
        .map(|x| json!({"id": u64_field(x, "id"), "title": clean_title(&text_field(x, "title"))}))
        .collect();
    if !subs.is_empty() {
        o["sub_pages"] = json!(subs);
    }
    // comments on stretches of its text, with the replies under each
    // (DocComment in src/model/doc_comments.rs)
    let comments = array_at(d, "comments");
    let said = |c: &Value| {
        json!({
            "by": v.name(u64_field(c, "author").unwrap_or(0)),
            "when": when(c["ts"].as_i64().unwrap_or(0)),
            "text": text_field(c, "text"),
        })
    };
    let threads: Vec<Value> = comments
        .iter()
        .filter(|c| u64_field(c, "reply_to").is_none())
        .map(|c| {
            let cid = u64_field(c, "id");
            let mut t = said(c);
            t["on_text"] = json!(text_field(c, "quote"));
            let replies: Vec<Value> = comments
                .iter()
                .filter(|r| cid.is_some() && u64_field(r, "reply_to") == cid)
                .map(said)
                .collect();
            if !replies.is_empty() {
                t["replies"] = json!(replies);
            }
            t
        })
        .collect();
    if !threads.is_empty() {
        o["comments"] = json!(threads);
    }
    let reactions: Vec<Value> = array_at(d, "reactions")
        .iter()
        .map(|r| {
            let who: Vec<String> = array_at(r, "users")
                .iter()
                .filter_map(Value::as_u64)
                .map(|u| v.name(u))
                .collect();
            json!({"emoji": text_field(r, "emoji"), "by": who})
        })
        .collect();
    if !reactions.is_empty() {
        o["reactions"] = json!(reactions);
    }
    Ok(o)
}

/// A doc's title without the Markdown heading marks it was sometimes
/// written with ("# Plan" is "Plan"); one that is nothing but marks stays.
fn clean_title(t: &str) -> String {
    let c = t.trim().trim_start_matches('#').trim();
    if c.is_empty() {
        t.trim().to_string()
    } else {
        c.to_string()
    }
}

/// The task links in a doc's text (`[task:<id>]`, as the app's doc page
/// writes them) with the name of each task the person can see after its id
/// (`[task:<id> Name]`), so an AI knows what they point at and can still
/// get_task them. Links to tasks they can't see stay as they are.
fn name_task_links(v: &View, body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    let mut rest = body;
    while let Some(i) = rest.find("[task:") {
        out.push_str(&rest[..i]);
        let after = &rest[i + 6..];
        let digits = after.len() - after.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let named = (digits > 0 && after[digits..].starts_with(']'))
            .then(|| after[..digits].parse::<u64>().ok())
            .flatten()
            .and_then(|id| v.task(id).ok().map(|t| (id, text_field(t, "name"))));
        match named {
            Some((id, name)) => {
                let name: String = name
                    .chars()
                    .map(|c| match c {
                        '[' => '(',
                        ']' => ')',
                        c if c.is_control() => ' ',
                        c => c,
                    })
                    .collect();
                out.push_str(&format!("[task:{} {}]", id, name.trim()));
                rest = &after[digits + 1..];
            }
            None => {
                out.push_str("[task:");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// A doc's text as the app keeps it: task links an AI wrote back with
/// their names (`[task:<id> Name]`, as get_doc shows them) are only the id
/// again, which is what the app's doc page reads.
fn unname_task_links(body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    let mut rest = body;
    while let Some(i) = rest.find("[task:") {
        out.push_str(&rest[..i]);
        let after = &rest[i + 6..];
        let digits = after.len() - after.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let close = after[digits..]
            .find([']', '\n'])
            .filter(|_| digits > 0 && after[digits..].starts_with(' '))
            .filter(|j| after[digits + j..].starts_with(']'));
        match close {
            Some(j) => {
                out.push_str(&format!("[task:{}]", &after[..digits]));
                rest = &after[digits + j + 1..];
            }
            None => {
                out.push_str("[task:");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// What a message's attachment is (`Attachment` in the app): its name,
/// kind and size, as the message keeps them. No address to fetch it: that
/// may reach past what the key may see.
fn attachment_json(a: &Value) -> Value {
    // the app's MediaKind: a missing kind is a picture, an unknown one a file
    let kind = match a.get("kind").and_then(|k| k.as_str()) {
        None | Some("Image") => "image",
        Some("Video") => "video",
        Some("Audio") => "audio",
        Some(_) => "file",
    };
    let mut o = json!({"name": text_field(a, "name"), "kind": kind});
    if let Some(b) = u64_field(a, "bytes").filter(|b| *b > 0) {
        o["bytes"] = json!(b);
    }
    if let Some(s) = a["secs"].as_f64().filter(|s| *s > 0.0) {
        o["seconds"] = json!(s.round() as i64);
    }
    o
}

fn message_json(v: &View, m: &Value) -> Value {
    let mut o = json!({
        "id": u64_field(m, "id"),
        "author": match m.get("bot").and_then(|b| b.as_str()) {
            Some(b) => b.to_string(),
            None => v.name(u64_field(m, "author").unwrap_or(0)),
        },
        "at": when(m["ts"].as_i64().unwrap_or(0)),
        "text": text_field(m, "text"),
    });
    if let Some(t) = m.get("post_title").and_then(|t| t.as_str()) {
        o["post_title"] = json!(t);
    }
    let n = array_at(m, "replies").len();
    if n > 0 {
        o["replies"] = json!(n);
    }
    let files = array_at(m, "attachments");
    if !files.is_empty() {
        o["attachments"] = json!(files.len());
        o["files"] = json!(files.iter().map(attachment_json).collect::<Vec<_>>());
    }
    let reactions: Vec<String> = array_at(m, "reactions")
        .iter()
        .map(|r| format!("{} {}", text_field(r, "emoji"), array_at(r, "users").len()))
        .collect();
    if !reactions.is_empty() {
        o["reactions"] = json!(reactions);
    }
    if m.get("edited").is_some_and(|e| !e.is_null()) {
        o["edited"] = json!(true);
    }
    if let Some(p) = m.get("poll") {
        o["poll"] = json!(array_at(p, "options"));
    }
    o
}

fn read_messages(v: &View, args: &Value) -> Result<Value, String> {
    let ch = need_u64(args, "channel_id")?;
    let c = v.channel(ch)?;
    let limit = arg_u64(args, "limit").unwrap_or(30).clamp(1, 200) as usize;
    let since = moment_of(args.get("since"), "since")?;
    let recent = |m: &Value| since.is_none_or(|s| m["ts"].as_i64().unwrap_or(0) >= s);
    let mut msgs: Vec<&Value> = array_at(c, "messages")
        .iter()
        .filter(|m| m.get("thread_of").is_none())
        .collect();
    msgs.sort_by_key(|m| (m["ts"].as_i64().unwrap_or(0), u64_field(m, "id")));
    if let Some(t) = arg_u64(args, "thread_id") {
        let top = msgs
            .iter()
            .find(|m| u64_field(m, "id") == Some(t))
            .ok_or_else(|| format!("There's no message {} in that conversation.", t))?;
        let mut replies: Vec<&Value> = array_at(top, "replies")
            .iter()
            .filter(|r| recent(r))
            .collect();
        replies.sort_by_key(|m| m["ts"].as_i64().unwrap_or(0));
        let n = replies.len();
        return Ok(json!({
            "conversation": v.channel_title(c),
            "message": message_json(v, top),
            "replies": replies.iter().skip(n.saturating_sub(limit)).map(|r| message_json(v, r)).collect::<Vec<_>>(),
        }));
    }
    if let Some(b) = arg_u64(args, "before_id") {
        if let Some(i) = msgs.iter().position(|m| u64_field(m, "id") == Some(b)) {
            msgs.truncate(i);
        }
    }
    msgs.retain(|m| recent(m));
    let n = msgs.len();
    let shown: Vec<Value> = msgs
        .iter()
        .skip(n.saturating_sub(limit))
        .map(|m| message_json(v, m))
        .collect();
    Ok(json!({
        "conversation": v.channel_title(c),
        "messages": shown,
        "older": n.saturating_sub(limit),
    }))
}

/// One of the person's notification settings (`NotifySettings` in the app:
/// on unless they turned it off).
fn notify_on(v: &View, key: &str) -> bool {
    v.mine
        .as_ref()
        .and_then(|m| m.settings.get("notify"))
        .and_then(|n| n.get(key))
        .and_then(|x| x.as_bool())
        .unwrap_or(true)
}

/// The person's Inbox rows, as the app builds them (`build_inbox_items`):
/// task comments and changes by others, @mentions of them in chat, and
/// replies in threads they started or wrote in. Each row's tab: Cleared or
/// Later as the person moved it (their reading state), else Primary when
/// their notification settings ask for it (comments on tasks they follow,
/// mentions, assignments, replies), else Other.
fn inbox_rows(v: &View) -> Vec<(i64, Value)> {
    let me = v.member;
    let empty = wb_sync::mine::MineView::default();
    let mine = v.mine.as_ref().unwrap_or(&empty);
    let tab_of = |key: &str, primary: bool| {
        if mine.inbox_cleared.contains(key) {
            "cleared"
        } else if mine.inbox_later.contains(key) {
            "later"
        } else if primary {
            "primary"
        } else {
            "other"
        }
    };
    // imported history is already cleared, unless saved for later
    let imported_tab = |key: &str| {
        if mine.inbox_later.contains(key) {
            "later"
        } else {
            "cleared"
        }
    };
    let (comments_on, mentions_on, assigned_on) = (
        notify_on(v, "comments"),
        notify_on(v, "mentions"),
        notify_on(v, "assigned"),
    );
    let people = people_names(v);
    let refs: Vec<(u64, &str)> = people.iter().map(|(i, n)| (*i, n.as_str())).collect();
    // by the ids kept with it, else (older ones) by name
    let mentions_me = |x: &Value| {
        let ids: Vec<u64> = array_at(x, "mentions")
            .iter()
            .filter_map(|i| i.as_u64())
            .collect();
        if ids.is_empty() {
            wb_sync::mentions::mentioned_ids(&text_field(x, "text"), &refs, &[]).contains(&me)
        } else {
            ids.contains(&me)
        }
    };
    let my_name = v.name(me);
    let short = |t: &str| {
        let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
        if t.chars().count() > 300 {
            format!("{}…", t.chars().take(300).collect::<String>())
        } else {
            t
        }
    };
    let read = |key: &str| mine.replies_read.contains(key);
    let mut out = vec![];
    for t in array_at(&v.copy, "tasks") {
        let task = u64_field(t, "id").unwrap_or(0);
        let has = |k: &str| array_at(t, k).iter().any(|x| x.as_u64() == Some(me));
        let activity = array_at(t, "activity");
        let made = activity.iter().any(|a| {
            u64_field(a, "author") == Some(me) && a["comment"] != true && {
                let s = text_field(a, "text");
                s == "created this task" || s.starts_with("duplicated this task from ")
            }
        });
        // Task::watched_by
        let follows = !has("unwatched") && (has("watchers") || has("assignees") || made);
        for a in activity {
            let author = u64_field(a, "author").unwrap_or(0);
            if author == me {
                continue;
            }
            let comment = a["comment"] == true;
            let text = text_field(a, "text");
            let mention = comment && mentions_me(a);
            let assigned = !comment
                && match u64_field(a, "target") {
                    Some(who) => who == me && text.starts_with("assigned to "),
                    None => text == format!("assigned to {}", my_name),
                };
            let primary = (comment && comments_on && follows)
                || (mention && mentions_on)
                || (assigned && assigned_on);
            let ts = a["ts"].as_i64().unwrap_or(0);
            let key = format!("{}:{}:{}", task, ts, author);
            let what = if mention {
                "mention"
            } else if assigned {
                "assigned"
            } else if comment {
                "comment"
            } else {
                "update"
            };
            let mut row = json!({
                "tab": tab_of(&key, primary),
                "what": what,
                "at": when(ts),
                "author": v.name(author),
                "text": short(&text),
                "task_id": task,
                "task": text_field(t, "name"),
            });
            if read(&key) {
                row["read"] = json!(true);
            }
            out.push((ts, row));
        }
    }
    for c in array_at(&v.copy, "channels") {
        let in_it = array_at(c, "members")
            .iter()
            .any(|m| m.as_u64() == Some(me));
        if (c["kind"] == "Direct" || c["private"] == true) && !in_it {
            continue;
        }
        let ch = u64_field(c, "id").unwrap_or(0);
        let title = v.channel_title(c);
        let imported = |m: &Value| m.get("imported").is_some_and(|i| !i.is_null());
        let mut row = |m: &Value, key: String, tab: &str, what: &str, thread: Option<u64>| {
            let ts = m["ts"].as_i64().unwrap_or(0);
            let mut r = json!({
                "tab": tab,
                "what": what,
                "at": when(ts),
                "author": match m.get("bot").and_then(|b| b.as_str()) {
                    Some(b) => b.to_string(),
                    None => v.name(u64_field(m, "author").unwrap_or(0)),
                },
                "text": short(&text_field(m, "text")),
                "channel_id": ch,
                "channel": title,
                "message_id": u64_field(m, "id"),
            });
            if let Some(t) = thread {
                r["thread_id"] = json!(t);
            }
            if read(&key) {
                r["read"] = json!(true);
            }
            out.push((ts, r));
        };
        for m in array_at(c, "messages") {
            let top = u64_field(m, "id").unwrap_or(0);
            let author = u64_field(m, "author");
            // (what a bot posted for me isn't mine)
            let others = author != Some(me) || wb_sync::json::from_bot(m);
            if others && m.get("thread_of").is_none() && mentions_me(m) {
                let key = format!("chat:{}:{}", ch, top);
                let tab = if imported(m) {
                    imported_tab(&key)
                } else {
                    tab_of(&key, mentions_on)
                };
                row(m, key, tab, "mention", None);
            }
            let replies = array_at(m, "replies");
            for (i, r) in replies.iter().enumerate() {
                if u64_field(r, "author") == Some(me) && !wb_sync::json::from_bot(r) {
                    continue;
                }
                let mention = mentions_me(r);
                // a reply counts once I started the thread or wrote in it before
                let reply = author == Some(me)
                    || replies[..i]
                        .iter()
                        .any(|x| u64_field(x, "author") == Some(me));
                if !(mention || reply) {
                    continue;
                }
                let key = format!("chat:{}:{}", ch, u64_field(r, "id").unwrap_or(0));
                let tab = if imported(r) {
                    imported_tab(&key)
                } else {
                    tab_of(&key, (mention && mentions_on) || reply)
                };
                row(
                    r,
                    key,
                    tab,
                    if mention { "mention" } else { "reply" },
                    Some(top),
                );
            }
        }
    }
    out
}

fn get_inbox(v: &View, args: &Value) -> Result<Value, String> {
    let tab = arg_text(args, "tab")
        .map(|t| t.trim().to_lowercase())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| "primary".into());
    if !["primary", "later", "other", "cleared", "all"].contains(&tab.as_str()) {
        return Err("tab is primary, later, other, cleared or all.".into());
    }
    let limit = arg_u64(args, "limit").unwrap_or(30).clamp(1, 200) as usize;
    let mut rows = inbox_rows(v);
    let mut counts = serde_json::Map::new();
    for t in ["primary", "later", "other", "cleared"] {
        let n = rows.iter().filter(|(_, r)| r["tab"] == t).count();
        counts.insert(t.into(), json!(n));
    }
    rows.retain(|(_, r)| tab == "all" || r["tab"] == tab.as_str());
    rows.sort_by_key(|(ts, _)| std::cmp::Reverse(*ts));
    let found = rows.len();
    let mut out = json!({
        "tab": tab,
        "rows": rows.into_iter().take(limit).map(|(_, r)| r).collect::<Vec<_>>(),
        "found": found,
        "counts": counts,
    });
    if v.mine.is_none() {
        out["note"] = json!("None of your devices has sent the server your Inbox state yet: rows you cleared or saved for later in the app may show here as new.");
    }
    Ok(out)
}

/// A whiteboard position or size in whole board points: the fractions the
/// app keeps (118.50617980957033) say nothing and fill the answer.
fn board_num(x: f64) -> Value {
    json!(x.round() as i64)
}

/// The start of a note's or shape's text, to say what a line joins: its
/// first line (a table's name), at most 30 characters.
fn text_start(t: &str) -> String {
    let first = t
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    let first = first.split_whitespace().collect::<Vec<_>>().join(" ");
    if first.chars().count() > 30 {
        format!("{}…", first.chars().take(30).collect::<String>())
    } else {
        first
    }
}

fn get_whiteboard(v: &View, args: &Value) -> Result<Value, String> {
    let id = need_u64(args, "whiteboard_id")?;
    let b = v.whiteboard(id)?;
    let xy = |p: &Value, i: usize| p.get(i).and_then(|x| x.as_f64()).unwrap_or(0.0);
    let notes: Vec<Value> = array_at(b, "notes")
        .iter()
        .map(|n| {
            let size = &n["size"];
            let (w, h) = if xy(size, 0) > 0.0 && xy(size, 1) > 0.0 {
                (xy(size, 0), xy(size, 1))
            } else {
                (160.0, 120.0)
            };
            json!({"id": u64_field(n, "id"), "text": text_field(n, "text"),
                "x": board_num(xy(&n["pos"], 0)), "y": board_num(xy(&n["pos"], 1)),
                "width": board_num(w), "height": board_num(h)})
        })
        .collect();
    let shapes: Vec<Value> = array_at(b, "shapes")
        .iter()
        .map(|s| {
            json!({"id": u64_field(s, "id"), "kind": text_field(s, "kind"), "text": text_field(s, "text"),
                "x": board_num(xy(&s["pos"], 0)), "y": board_num(xy(&s["pos"], 1)),
                "width": board_num(xy(&s["size"], 0)), "height": board_num(xy(&s["size"], 1))})
        })
        .collect();
    // what each line's ends are tied to, by id
    let texts: HashMap<u64, String> = ["shapes", "notes"]
        .iter()
        .flat_map(|k| array_at(b, k))
        .filter_map(|x| Some((u64_field(x, "id")?, text_start(&text_field(x, "text")))))
        .collect();
    let lines: Vec<Value> = array_at(b, "lines")
        .iter()
        .map(|l| {
            let mut o = json!({"id": u64_field(l, "id")});
            for k in ["from", "to"] {
                if let Some(x) = u64_field(l, k).filter(|x| *x != 0) {
                    o[k] = json!(x);
                    if let Some(t) = texts.get(&x).filter(|t| !t.is_empty()) {
                        o[format!("{}_text", k)] = json!(t);
                    }
                }
            }
            let t = text_field(l, "text");
            if !t.is_empty() {
                o["text"] = json!(t);
            }
            o
        })
        .collect();
    Ok(json!({
        "id": id,
        "name": text_field(b, "name"),
        "notes": notes,
        "shapes": shapes,
        "lines": lines,
        "drawn_strokes": array_at(b, "strokes").len(),
    }))
}

// ------------------------------------------------------------- writing

/// A history line, as the app writes one.
fn line(author: u64, text: String) -> Value {
    json!({"ts": now_s(), "author": author, "text": text, "comment": false})
}

fn about_line(v: &View, author: u64, what: &str, who: u64) -> Value {
    let mut l = line(author, format!("{} {}", what, v.name(who)));
    l["target"] = json!(who);
    l
}

/// The people in `ids` (each once), checked to be in the workspace.
fn people_of(v: &View, ids: &[Value]) -> Result<Vec<u64>, String> {
    let mut out = vec![];
    for i in ids {
        let id = i
            .as_u64()
            .ok_or("People are given by their ids (numbers).")?;
        if !v.names.contains_key(&id) {
            return Err(format!("There's nobody with id {}.", id));
        }
        if !out.contains(&id) {
            out.push(id);
        }
    }
    Ok(out)
}

fn tags_of(list: &[Value]) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for t in list.iter().filter_map(|t| t.as_str()) {
        let t = t.trim().to_lowercase();
        if !t.is_empty() && !out.contains(&t) {
            out.push(t);
        }
    }
    out
}

/// The status of list `list` called `name` (as written there), or why not.
fn status_in(v: &View, list: u64, name: &str) -> Result<(String, String), String> {
    let all = v.statuses(list);
    all.iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name.trim()))
        .cloned()
        .ok_or_else(|| {
            format!(
                "That list's statuses are: {}.",
                all.iter()
                    .map(|s| s.0.clone())
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        })
}

fn may_edit_list(v: &View, list: u64) -> Result<(), String> {
    match v.level_in_list(list) {
        None => Err(format!("There's no list {} (or you can't see it).", list)),
        Some(l) if l < wb_sync::Level::Edit => {
            Err("You may only look at that space, not change it.".into())
        }
        Some(_) => Ok(()),
    }
}

fn find_mut<'a>(w: &'a mut Value, path: &str, id: u64) -> Result<&'a mut Value, String> {
    wb_sync::json::array_at_mut(w, path)
        .and_then(|a| a.iter_mut().find(|x| u64_field(x, "id") == Some(id)))
        .ok_or_else(|| "It changed on the server meanwhile; try again.".to_string())
}

fn people_names(v: &View) -> Vec<(u64, String)> {
    v.names.iter().map(|(i, n)| (*i, n.clone())).collect()
}

fn mentions_in(v: &View, text: &str, conversation: &[u64]) -> Vec<u64> {
    let people = people_names(v);
    let refs: Vec<(u64, &str)> = people.iter().map(|(i, n)| (*i, n.as_str())).collect();
    wb_sync::mentions::chat_mentions(text, &refs, &[], conversation, &|_| false, v.member, &[])
}

fn create_task(hub: &Arc<Hub>, v: &View, args: &Value) -> Result<Value, String> {
    let list = need_u64(args, "list_id")?;
    may_edit_list(v, list)?;
    let name = need_text(args, "name", 1_000)?;
    let description: String = arg_text(args, "description")
        .unwrap_or_default()
        .chars()
        .take(MAX_TEXT)
        .collect();
    let status = match arg_text(args, "status").filter(|s| !s.trim().is_empty()) {
        Some(s) => status_in(v, list, &s)?,
        None => v.statuses(list).into_iter().next().unwrap_or_default(),
    };
    let priority = match args.get("priority") {
        Some(p) => priority_of(p)?,
        None => 3,
    };
    let assignees = people_of(v, &arg_list(args, "assignees").unwrap_or_default())?;
    let due = day_of(args.get("due").unwrap_or(&Value::Null), "due")?;
    let start = day_of(args.get("start").unwrap_or(&Value::Null), "start")?;
    let tags = tags_of(&arg_list(args, "tags").unwrap_or_default());
    let checklist: Vec<Value> = arg_list(args, "checklist")
        .unwrap_or_default()
        .iter()
        .filter_map(|c| c.as_str())
        .map(|c| c.trim())
        .filter(|c| !c.is_empty())
        .map(|c| json!({"text": c, "done": false}))
        .collect();
    let parent = arg_u64(args, "parent_task_id");
    if let Some(p) = parent {
        let pt = v.task(p)?;
        if u64_field(pt, "list_id") != Some(list) {
            return Err("A subtask goes in its parent's list.".into());
        }
    }
    let me = v.member;
    let now = now_s();
    let mut activity = vec![line(me, "created this task".into())];
    activity.extend(
        assignees
            .iter()
            .filter(|a| **a != me)
            .map(|a| about_line(v, me, "assigned to", *a)),
    );
    let id = new_id();
    let done = matches!(status.1.as_str(), "Done" | "Closed");
    let task = json!({
        "id": id,
        "list_id": list,
        "parent": parent,
        "name": name,
        "description": description,
        "status": status.0,
        "priority": priority,
        "assignees": assignees,
        "start": start,
        "due": due,
        "tags": tags,
        "checklist": checklist,
        "activity": activity,
        "time_entries": [],
        "timer_started": null,
        "estimate_min": null,
        "created": now,
        "updated": now,
        "order": array_at(&v.copy, "tasks").iter().filter_map(|t| t["order"].as_i64()).max().unwrap_or(0) + 1,
        "custom": {},
        "recur": null,
        "archived": false,
        "done_at": if done { json!(now) } else { Value::Null },
        "closed_at": if status.1 == "Closed" { json!(now) } else { Value::Null },
    });
    let summary = {
        let mut t = task_summary(v, &task);
        t["created"] = json!(true);
        t
    };
    hub.mcp_edit(me, |w| {
        wb_sync::json::array_at_mut(w, "tasks")
            .ok_or("The workspace has no tasks place.")?
            .push(task);
        Ok(())
    })?;
    Ok(summary)
}

fn update_task(hub: &Arc<Hub>, v: &View, args: &Value) -> Result<Value, String> {
    let id = need_u64(args, "task_id")?;
    let old = v.task(id)?.clone();
    let old_list = u64_field(&old, "list_id").unwrap_or(0);
    may_edit_list(v, old_list)?;
    let me = v.member;
    let mut t = old.clone();
    let mut lines: Vec<Value> = vec![];
    if let Some(l) = arg_u64(args, "list_id").filter(|l| *l != old_list) {
        may_edit_list(v, l)?;
        t["list_id"] = json!(l);
        // a status the new list doesn't have becomes its first
        let st = text_field(&t, "status");
        if status_in(v, l, &st).is_err() {
            t["status"] = json!(v
                .statuses(l)
                .first()
                .map(|s| s.0.clone())
                .unwrap_or_default());
        }
        // a subtask moved away is no longer one
        if t.get("parent").is_some_and(|p| !p.is_null()) {
            t["parent"] = Value::Null;
        }
    }
    let list = u64_field(&t, "list_id").unwrap_or(old_list);
    if let Some(n) = arg_text(args, "name") {
        let n = n.trim().to_string();
        if n.is_empty() || n.chars().count() > 1_000 {
            return Err("A task's name can't be empty (or longer than 1000 characters).".into());
        }
        if n != text_field(&old, "name") {
            lines.push(line(me, format!("renamed this task to \"{}\"", n)));
            t["name"] = json!(n);
        }
    }
    if let Some(d) = arg_text(args, "description") {
        let d: String = d.chars().take(MAX_TEXT).collect();
        if d != text_field(&old, "description") {
            lines.push(line(me, "updated the description".into()));
            t["description"] = json!(d);
        }
    }
    if let Some(s) = arg_text(args, "status").filter(|s| !s.trim().is_empty()) {
        let (name, kind) = status_in(v, list, &s)?;
        let was = text_field(&old, "status");
        if name != was {
            let was_kind = v
                .statuses(old_list)
                .into_iter()
                .find(|x| x.0.eq_ignore_ascii_case(&was))
                .map(|x| x.1)
                .unwrap_or_default();
            lines.push(line(
                me,
                format!(
                    "changed status from {} to {}",
                    was.to_uppercase(),
                    name.to_uppercase()
                ),
            ));
            let done = |k: &str| k == "Done" || k == "Closed";
            if done(&kind) && !done(&was_kind) {
                t["done_at"] = json!(now_s());
            } else if !done(&kind) {
                t["done_at"] = Value::Null;
            }
            if kind == "Closed" && was_kind != "Closed" {
                t["closed_at"] = json!(now_s());
            } else if kind != "Closed" {
                t["closed_at"] = Value::Null;
            }
            t["status"] = json!(name);
        }
    }
    if let Some(p) = args.get("priority") {
        let p = priority_of(p)?;
        if Some(p) != u64_field(&old, "priority") {
            lines.push(line(me, format!("set priority to {}", priority_label(p))));
            t["priority"] = json!(p);
        }
    }
    for (key, what) in [("due", "due date"), ("start", "start date")] {
        if let Some(d) = args.get(key) {
            let d = day_of(d, key)?;
            let was = old.get(key).and_then(|x| x.as_str()).map(|s| s.to_string());
            if d != was {
                lines.push(line(
                    me,
                    format!(
                        "changed {} to {}",
                        what,
                        d.as_deref()
                            .map(history_day)
                            .unwrap_or_else(|| "none".into())
                    ),
                ));
                t[key] = json!(d);
                // a time of day goes with its date
                let time = format!("{}_time", key);
                if t.get(&time).is_some_and(|x| !x.is_null()) && d.is_none() {
                    t[time.as_str()] = Value::Null;
                }
            }
        }
    }
    if let Some(a) = arg_list(args, "assignees") {
        let now = people_of(v, &a)?;
        let was: Vec<u64> = array_at(&old, "assignees")
            .iter()
            .filter_map(|x| x.as_u64())
            .collect();
        for x in now.iter().filter(|x| !was.contains(x)) {
            lines.push(about_line(v, me, "assigned to", *x));
        }
        for x in was.iter().filter(|x| !now.contains(x)) {
            lines.push(about_line(v, me, "removed assignee", *x));
        }
        if now != was {
            t["assignees"] = json!(now);
        }
    }
    if let Some(tags) = arg_list(args, "tags") {
        let now = tags_of(&tags);
        let was: Vec<String> = array_at(&old, "tags")
            .iter()
            .filter_map(|x| x.as_str().map(|s| s.to_string()))
            .collect();
        for x in now.iter().filter(|x| !was.contains(x)) {
            lines.push(line(me, format!("added tag {}", x)));
        }
        for x in was.iter().filter(|x| !now.contains(x)) {
            lines.push(line(me, format!("removed tag {}", x)));
        }
        if now != was {
            t["tags"] = json!(now);
        }
    }
    {
        let checklist = t["checklist"].as_array_mut();
        let mut items: Vec<Value> = checklist.map(|c| c.clone()).unwrap_or_default();
        for (key, done) in [("check", true), ("uncheck", false)] {
            for i in arg_list(args, key).unwrap_or_default() {
                let i = i
                    .as_u64()
                    .ok_or("Checklist items are given by index (0 is the first).")?
                    as usize;
                let item = items
                    .get_mut(i)
                    .ok_or_else(|| format!("The checklist has no item {}.", i))?;
                item["done"] = json!(done);
            }
        }
        for c in arg_list(args, "add_checklist").unwrap_or_default() {
            if let Some(c) = c.as_str().map(|c| c.trim()).filter(|c| !c.is_empty()) {
                items.push(json!({"text": c, "done": false}));
            }
        }
        t["checklist"] = json!(items);
    }
    if t == old {
        return Err("That changes nothing.".into());
    }
    if let Some(a) = t["activity"].as_array_mut() {
        a.extend(lines);
    }
    t["updated"] = json!(now_s());
    let summary = task_summary(v, &t);
    hub.mcp_edit(me, move |w| {
        *find_mut(w, "tasks", id)? = t;
        Ok(())
    })?;
    Ok(summary)
}

fn add_comment(hub: &Arc<Hub>, v: &View, args: &Value) -> Result<Value, String> {
    let id = need_u64(args, "task_id")?;
    let t = v.task(id)?;
    let list = u64_field(t, "list_id").unwrap_or(0);
    match v.level_in_list(list) {
        Some(l) if l >= wb_sync::Level::Comment => {}
        _ => return Err("You may only look at that task, not comment on it.".into()),
    }
    let text = need_text(args, "text", MAX_TEXT)?;
    let me = v.member;
    let cid = new_id();
    let mut c = json!({"ts": now_s(), "author": me, "text": text, "comment": true, "id": cid});
    let mentions = {
        let people = people_names(v);
        let refs: Vec<(u64, &str)> = people.iter().map(|(i, n)| (*i, n.as_str())).collect();
        wb_sync::mentions::mentioned_ids(&text, &refs, &[])
    };
    if !mentions.is_empty() {
        c["mentions"] = json!(mentions);
    }
    hub.mcp_edit(me, move |w| {
        let t = find_mut(w, "tasks", id)?;
        if let Some(a) = t["activity"].as_array_mut() {
            a.push(c);
        } else {
            t["activity"] = json!([c]);
        }
        Ok(())
    })?;
    Ok(json!({"comment_id": cid, "task_id": id}))
}

fn send_message(hub: &Arc<Hub>, v: &View, args: &Value) -> Result<Value, String> {
    let ch = need_u64(args, "channel_id")?;
    let c = v.channel(ch)?;
    let text = need_text(args, "text", MAX_TEXT)?;
    let parent = arg_u64(args, "thread_id");
    if let Some(p) = parent {
        if !array_at(c, "messages")
            .iter()
            .any(|m| u64_field(m, "id") == Some(p))
        {
            return Err(format!(
                "There's no message {} in that conversation to reply to.",
                p
            ));
        }
    }
    let conversation: Vec<u64> = {
        let m: Vec<u64> = array_at(c, "members")
            .iter()
            .filter_map(|x| x.as_u64())
            .collect();
        if m.is_empty() {
            v.names.keys().copied().collect()
        } else {
            m
        }
    };
    let id = new_id();
    let now = now_s();
    let w = schedule::Waiting {
        member: v.member,
        item: wb_net::ScheduledMsg {
            id,
            channel: ch,
            parent,
            text: text.clone(),
            at: now,
            mentions: mentions_in(v, &text, &conversation),
        },
    };
    let part = {
        let g = hub.state();
        g.canon
            .as_deref()
            .and_then(|c| schedule::with_message(c, &w, now))
    }
    .ok_or("That conversation changed on the server meanwhile; try again.")?;
    if hub.push(v.member, "mcp", part) {
        return Err("The server turned that down: you may not post there.".into());
    }
    let mut out = json!({"message_id": id, "channel_id": ch});
    if let Some(p) = parent {
        out["thread_id"] = json!(p);
    }
    Ok(out)
}

/// A version of a doc's text (`Doc::versions`), written by `by` now.
fn doc_version(by: u64, title: &str, body: &str) -> Value {
    json!({"id": new_id(), "by": by, "at": now_s(), "title": title, "body": body})
}

fn create_doc(hub: &Arc<Hub>, v: &View, args: &Value) -> Result<Value, String> {
    let title = clean_title(&need_text(args, "title", 500)?);
    if title.starts_with('#') {
        return Err("title is needed.".into());
    }
    let body = unname_task_links(&arg_text(args, "body").unwrap_or_default());
    if body.chars().count() > MAX_DOC {
        return Err(format!("A doc's text is at most {} characters.", MAX_DOC));
    }
    let mut space = arg_u64(args, "space_id");
    let parent = arg_u64(args, "parent_doc_id");
    if let Some(p) = parent {
        let pd = v.doc(p)?;
        // a sub page is in its parent's space
        space = u64_field(pd, "space");
    }
    if let Some(s) = space {
        let sp = array_at(&v.copy, "spaces")
            .iter()
            .find(|x| u64_field(x, "id") == Some(s))
            .ok_or_else(|| format!("There's no space {} (or you can't see it).", s))?;
        if wb_sync::space_level(sp, v.member, v.manages).is_none_or(|l| l < wb_sync::Level::Edit) {
            return Err("You may only look at that space, not write in it.".into());
        }
    }
    let id = new_id();
    let now = now_s();
    let mut doc = json!({
        "id": id,
        "space": space,
        "owner": v.member,
        "private": false,
        "archived": false,
        "meeting_note": false,
        "parent": parent,
        "title": title,
        "body": body,
        "created": now,
        "updated": now,
    });
    if !body.trim().is_empty() {
        doc["versions"] = json!([doc_version(v.member, &title, &body)]);
    }
    hub.mcp_edit(v.member, move |w| {
        wb_sync::json::array_at_mut(w, "docs")
            .ok_or("The workspace has no docs place.")?
            .push(doc);
        Ok(())
    })?;
    Ok(json!({"doc_id": id, "title": title}))
}

fn update_doc(hub: &Arc<Hub>, v: &View, args: &Value) -> Result<Value, String> {
    let id = need_u64(args, "doc_id")?;
    let old = v.doc(id)?.clone();
    if !v.may_edit_doc(&old) {
        return Err("You may only read that doc, not change it.".into());
    }
    let (old_title, old_body) = (text_field(&old, "title"), text_field(&old, "body"));
    let mut title = old_title.clone();
    let mut body = old_body.clone();
    if let Some(t) = arg_text(args, "title") {
        let t = clean_title(&t);
        if t.is_empty() || t.starts_with('#') || t.chars().count() > 500 {
            return Err("A doc's title can't be empty (or longer than 500 characters).".into());
        }
        title = t;
    }
    if let Some(b) = arg_text(args, "body") {
        body = unname_task_links(&b);
    }
    if let Some(a) = arg_text(args, "append")
        .filter(|a| !a.trim().is_empty())
        .map(|a| unname_task_links(&a))
    {
        if !body.is_empty() && !body.ends_with('\n') {
            body.push('\n');
        }
        if !body.is_empty() {
            body.push('\n');
        }
        body.push_str(a.trim_end());
    }
    if body.chars().count() > MAX_DOC {
        return Err(format!("A doc's text is at most {} characters.", MAX_DOC));
    }
    if title == old_title && body == old_body {
        return Err("That changes nothing.".into());
    }
    let me = v.member;
    // the text before is kept as a version (when no version reads so yet)
    // and so is the new one, so either can be restored
    let latest = array_at(&old, "versions")
        .iter()
        .max_by_key(|x| (x["at"].as_i64().unwrap_or(0), u64_field(x, "id")))
        .map(|x| (text_field(x, "title"), text_field(x, "body")));
    let mut add = vec![];
    if !old_body.trim().is_empty() && latest != Some((old_title.clone(), old_body.clone())) {
        let mut before = doc_version(0, &old_title, &old_body);
        before["at"] = json!(old["updated"].as_i64().unwrap_or(now_s()).min(now_s() - 1));
        add.push(before);
    }
    add.push(doc_version(me, &title, &body));
    hub.mcp_edit(me, move |w| {
        let d = find_mut(w, "docs", id)?;
        d["title"] = json!(title);
        d["body"] = json!(body);
        d["updated"] = json!(now_s());
        match d["versions"].as_array_mut() {
            Some(vs) => {
                vs.extend(add);
                // the newest DOC_VERSIONS_KEPT (50), as the app keeps them
                if vs.len() > 50 {
                    vs.sort_by_key(|x| (x["at"].as_i64().unwrap_or(0), u64_field(x, "id")));
                    let n = vs.len();
                    vs.drain(..n - 50);
                }
            }
            None => d["versions"] = json!(add),
        }
        Ok(())
    })?;
    Ok(json!({"doc_id": id, "updated": true}))
}

// ---------------------------------------------------------- whiteboards

const PEN: [[u8; 3]; 6] = [
    [32, 32, 32],
    [0xd3, 0x3d, 0x44],
    [8, 128, 234],
    [41, 151, 100],
    [0xf8, 0xae, 0x00],
    [0x5f, 0x55, 0xee],
];

/// A colour by name or #rrggbb; `default` when none is given.
fn color_of(v: Option<&Value>, default: [u8; 3]) -> Result<[u8; 3], String> {
    let Some(s) = v.and_then(|c| c.as_str()).map(|s| s.trim().to_lowercase()) else {
        return Ok(default);
    };
    if s.is_empty() {
        return Ok(default);
    }
    let named = match s.as_str() {
        "black" | "gray" | "grey" => Some(PEN[0]),
        "red" => Some(PEN[1]),
        "blue" => Some(PEN[2]),
        "green" => Some(PEN[3]),
        "yellow" | "orange" => Some(PEN[4]),
        "purple" | "violet" => Some(PEN[5]),
        _ => None,
    };
    if let Some(c) = named {
        return Ok(c);
    }
    let hexs = s.trim_start_matches('#');
    if hexs.len() == 6 {
        if let Ok(n) = u32::from_str_radix(hexs, 16) {
            return Ok([(n >> 16) as u8, (n >> 8) as u8, n as u8]);
        }
    }
    Err(format!(
        "{} isn't a colour: use a name (red, blue...) or #rrggbb.",
        s
    ))
}

fn num(v: &Value, key: &str) -> Option<f32> {
    v.get(key)
        .and_then(|x| x.as_f64())
        .filter(|x| x.is_finite())
        .map(|x| x.clamp(-100_000.0, 100_000.0) as f32)
}

/// The lowest edge of what is on a board (0 for an empty one).
fn board_bottom(b: &Value) -> f32 {
    let f = |p: &Value, i: usize| p.get(i).and_then(|x| x.as_f64()).unwrap_or(0.0) as f32;
    let mut y: f32 = 0.0;
    for n in array_at(b, "notes") {
        let h = if f(&n["size"], 1) > 0.0 {
            f(&n["size"], 1)
        } else {
            120.0
        };
        y = y.max(f(&n["pos"], 1) + h);
    }
    for s in array_at(b, "shapes") {
        y = y.max(f(&s["pos"], 1) + f(&s["size"], 1));
    }
    for s in array_at(b, "strokes") {
        for p in array_at(s, "points") {
            y = y.max(f(p, 1));
        }
    }
    y
}

/// The notes, shapes and lines `args` asks for, for board `b`: (notes,
/// shapes, lines, the new ids by kind).
fn board_items(
    b: &Value,
    args: &Value,
) -> Result<(Vec<Value>, Vec<Value>, Vec<Value>, Value), String> {
    let notes_in = arg_list(args, "notes").unwrap_or_default();
    let shapes_in = arg_list(args, "shapes").unwrap_or_default();
    let lines_in = arg_list(args, "lines").unwrap_or_default();
    if notes_in.len() + shapes_in.len() + lines_in.len() > 500 {
        return Err("At most 500 things at once.".into());
    }
    let shape_ids: Vec<u64> = array_at(b, "shapes")
        .iter()
        .filter_map(|s| u64_field(s, "id"))
        .collect();
    // where things without a place go: rows under what is there
    let top = if array_at(b, "notes").is_empty()
        && array_at(b, "shapes").is_empty()
        && array_at(b, "strokes").is_empty()
    {
        0.0
    } else {
        board_bottom(b) + 60.0
    };
    let mut slot = 0usize;
    let mut next_place = |w: f32, h: f32| -> [f32; 2] {
        let col = slot % 4;
        let row = slot / 4;
        slot += 1;
        let _ = h;
        [col as f32 * (w.max(160.0) + 40.0), top + row as f32 * 200.0]
    };
    let mut notes = vec![];
    let mut note_ids = vec![];
    for n in &notes_in {
        let text = n.get("text").and_then(|t| t.as_str()).unwrap_or("").trim();
        if text.chars().count() > 5_000 {
            return Err("A note is at most 5000 characters.".into());
        }
        let (w, h) = (num(n, "width"), num(n, "height"));
        let size = match (w, h) {
            (Some(w), Some(h)) if w > 0.0 && h > 0.0 => [w, h],
            _ => [0.0, 0.0],
        };
        let pos = match (num(n, "x"), num(n, "y")) {
            (Some(x), Some(y)) => [x, y],
            _ => next_place(size[0].max(160.0), size[1].max(120.0)),
        };
        let id = new_id();
        let mut o =
            json!({"id": id, "pos": pos, "text": text, "color": color_of(n.get("color"), PEN[4])?});
        if size[0] > 0.0 {
            o["size"] = json!(size);
        }
        notes.push(o);
        note_ids.push(id);
    }
    let mut shapes = vec![];
    let mut shape_new = vec![];
    let mut keys: HashMap<String, u64> = HashMap::new();
    for s in &shapes_in {
        let text = s
            .get("text")
            .and_then(|t| t.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if text.chars().count() > 5_000 {
            return Err("A shape's text is at most 5000 characters.".into());
        }
        let kind = s
            .get("kind")
            .and_then(|k| k.as_str())
            .unwrap_or("rect")
            .trim()
            .to_lowercase();
        if !["rect", "pill", "diamond", "ellipse", "text", "table"].contains(&kind.as_str()) {
            return Err("A shape is rect, pill, diamond, ellipse, text or table.".into());
        }
        let lines = text.lines().count().max(1) as f32;
        let longest = text.lines().map(|l| l.chars().count()).max().unwrap_or(4) as f32;
        let auto = if kind == "table" {
            [
                (longest * 8.0 + 32.0).clamp(160.0, 420.0),
                32.0 + 26.0 * lines,
            ]
        } else {
            [
                (longest * 8.0 + 40.0).clamp(140.0, 360.0),
                (24.0 * lines + 40.0).max(70.0),
            ]
        };
        let size = [
            num(s, "width").filter(|w| *w > 0.0).unwrap_or(auto[0]),
            num(s, "height").filter(|h| *h > 0.0).unwrap_or(auto[1]),
        ];
        let pos = match (num(s, "x"), num(s, "y")) {
            (Some(x), Some(y)) => [x, y],
            _ => next_place(size[0], size[1]),
        };
        let id = new_id();
        if let Some(k) = s.get("key").and_then(|k| k.as_str()) {
            keys.insert(k.to_string(), id);
        }
        let mut o = json!({"id": id, "kind": kind, "pos": pos, "size": size, "text": text, "color": color_of(s.get("color"), PEN[0])?});
        if s["filled"] == true {
            o["filled"] = json!(true);
        }
        shapes.push(o);
        shape_new.push(id);
    }
    let end = |x: Option<&Value>| -> Result<u64, String> {
        match x {
            Some(Value::String(k)) => keys
                .get(k)
                .copied()
                .ok_or_else(|| format!("No shape in this call has the key {}.", k)),
            Some(x) => {
                let id = x.as_u64().ok_or("A line's ends are shape ids or keys.")?;
                if shape_ids.contains(&id) || shape_new.contains(&id) {
                    Ok(id)
                } else {
                    Err(format!("The whiteboard has no shape {}.", id))
                }
            }
            None => Err("A line needs from and to.".into()),
        }
    };
    let mut lines = vec![];
    let mut line_ids = vec![];
    for l in &lines_in {
        let (from, to) = (end(l.get("from"))?, end(l.get("to"))?);
        let id = new_id();
        let mut o = json!({"id": id, "from": from, "to": to, "a": [0.0, 0.0], "b": [0.0, 0.0], "color": color_of(l.get("color"), PEN[0])?});
        if l["arrow"] != false {
            o["arrow"] = json!(true);
        }
        for k in ["dashed", "elbow"] {
            if l[k] == true {
                o[k] = json!(true);
            }
        }
        if let Some(t) = l
            .get("text")
            .and_then(|t| t.as_str())
            .map(|t| t.trim())
            .filter(|t| !t.is_empty())
        {
            o["text"] = json!(t);
        }
        lines.push(o);
        line_ids.push(id);
    }
    Ok((
        notes,
        shapes,
        lines,
        json!({"notes": note_ids, "shapes": shape_new, "lines": line_ids, "shape_keys": keys}),
    ))
}

fn create_whiteboard(hub: &Arc<Hub>, v: &View, args: &Value) -> Result<Value, String> {
    let name = need_text(args, "name", 200)?;
    let id = new_id();
    let empty = json!({"id": id, "name": name, "strokes": [], "notes": []});
    let (notes, shapes, lines, made) = board_items(&empty, args)?;
    let mut b = json!({"id": id, "name": name, "strokes": [], "notes": notes, "owner": v.member});
    if !shapes.is_empty() {
        b["shapes"] = json!(shapes);
    }
    if !lines.is_empty() {
        b["lines"] = json!(lines);
    }
    hub.mcp_edit(v.member, move |w| {
        match wb_sync::json::array_at_mut(w, "extra.whiteboards") {
            Some(a) => a.push(b),
            None => wb_sync::json::set_path(w, "extra.whiteboards", json!([b])),
        }
        Ok(())
    })?;
    Ok(json!({"whiteboard_id": id, "made": made}))
}

fn add_to_whiteboard(hub: &Arc<Hub>, v: &View, args: &Value) -> Result<Value, String> {
    let id = need_u64(args, "whiteboard_id")?;
    let b = v.whiteboard(id)?;
    let (notes, shapes, lines, made) = board_items(b, args)?;
    if notes.is_empty() && shapes.is_empty() && lines.is_empty() {
        return Err("Give notes, shapes or lines to put on it.".into());
    }
    hub.mcp_edit(v.member, move |w| {
        let b = find_mut(w, "extra.whiteboards", id)?;
        for (key, items) in [("notes", notes), ("shapes", shapes), ("lines", lines)] {
            if items.is_empty() {
                continue;
            }
            match b[key].as_array_mut() {
                Some(a) => a.extend(items),
                None => b[key] = json!(items),
            }
        }
        Ok(())
    })?;
    Ok(json!({"whiteboard_id": id, "made": made}))
}

fn update_whiteboard_item(hub: &Arc<Hub>, v: &View, args: &Value) -> Result<Value, String> {
    let id = need_u64(args, "whiteboard_id")?;
    let item = need_u64(args, "item_id")?;
    let b = v.whiteboard(id)?;
    let (key, old) = ["notes", "shapes", "lines"]
        .iter()
        .find_map(|k| {
            array_at(b, k)
                .iter()
                .find(|x| u64_field(x, "id") == Some(item))
                .map(|x| (*k, x.clone()))
        })
        .ok_or_else(|| format!("The whiteboard has no note, shape or line {}.", item))?;
    let mut new = old.clone();
    if let Some(t) = arg_text(args, "text") {
        if t.chars().count() > 5_000 {
            return Err("At most 5000 characters.".into());
        }
        new["text"] = json!(t.trim());
    }
    if key != "lines" {
        if let (Some(x), Some(y)) = (num(args, "x"), num(args, "y")) {
            new["pos"] = json!([x, y]);
        } else if num(args, "x").is_some() || num(args, "y").is_some() {
            let p = &old["pos"];
            let f = |i: usize| p.get(i).and_then(|x| x.as_f64()).unwrap_or(0.0) as f32;
            new["pos"] = json!([
                num(args, "x").unwrap_or(f(0)),
                num(args, "y").unwrap_or(f(1))
            ]);
        }
        if let (Some(w), Some(h)) = (num(args, "width"), num(args, "height")) {
            if w > 0.0 && h > 0.0 {
                new["size"] = json!([w, h]);
            }
        }
    }
    if args.get("color").is_some() {
        new["color"] = json!(color_of(args.get("color"), PEN[0])?);
    }
    if new == old {
        return Err("That changes nothing.".into());
    }
    hub.mcp_edit(v.member, move |w| {
        let b = find_mut(w, "extra.whiteboards", id)?;
        let x = wb_sync::json::array_at_mut(b, key)
            .and_then(|a| a.iter_mut().find(|x| u64_field(x, "id") == Some(item)))
            .ok_or("It changed on the server meanwhile; try again.")?;
        *x = new;
        Ok(())
    })?;
    Ok(json!({"whiteboard_id": id, "item_id": item, "updated": true}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_read_from_a_bearer_header() {
        let mut h = axum::http::HeaderMap::new();
        h.insert(header::AUTHORIZATION, "Bearer wbm_abc".parse().unwrap());
        assert_eq!(bearer_key(&h), Some("wbm_abc"));
        h.insert(header::AUTHORIZATION, "bearer  wbm_x ".parse().unwrap());
        assert_eq!(bearer_key(&h), Some("wbm_x"));
        h.insert(header::AUTHORIZATION, "Basic abc".parse().unwrap());
        assert_eq!(bearer_key(&h), None);
    }

    #[test]
    fn notifications_get_no_answer_and_errors_keep_the_id() {
        let ok = |_: &str, _: &Value| Ok(json!({}));
        assert_eq!(
            answer_message(
                ok,
                &json!({"jsonrpc": "2.0", "method": "notifications/initialized"})
            ),
            None
        );
        let a = answer_message(
            |_, _| Err((-32601, "nope".into())),
            &json!({"jsonrpc": "2.0", "id": 7, "method": "x"}),
        )
        .unwrap();
        assert_eq!(a["id"], 7);
        assert_eq!(a["error"]["code"], -32601);
    }

    #[test]
    fn write_tools_are_only_listed_for_keys_that_write() {
        let names = |w: bool| -> Vec<String> {
            tool_list(w)
                .iter()
                .map(|t| t["name"].as_str().unwrap().to_string())
                .collect()
        };
        let read = names(false);
        let all = names(true);
        assert!(read.contains(&"search".to_string()));
        assert!(!read.contains(&"create_task".to_string()));
        assert!(all.contains(&"create_task".to_string()));
        assert!(all.contains(&"add_to_whiteboard".to_string()));
        // nothing deletes
        assert!(all
            .iter()
            .all(|n| !n.contains("delete") && !n.contains("remove")));
        for t in tool_list(true) {
            assert_eq!(t["annotations"]["destructiveHint"], false);
            assert_eq!(t["inputSchema"]["type"], "object");
        }
    }

    #[test]
    fn colours_and_priorities_read_as_the_app_keeps_them() {
        assert_eq!(color_of(Some(&json!("blue")), PEN[0]), Ok(PEN[2]));
        assert_eq!(color_of(Some(&json!("#102030")), PEN[0]), Ok([16, 32, 48]));
        assert_eq!(color_of(None, PEN[4]), Ok(PEN[4]));
        assert!(color_of(Some(&json!("mauve-ish")), PEN[0]).is_err());
        assert_eq!(priority_of(&json!("High")), Ok(2));
        assert_eq!(priority_of(&json!(4)), Ok(4));
        assert!(priority_of(&json!("asap")).is_err());
    }

    /// A small workspace: me (1) and Mina (2), a space with a list, a
    /// channel and a direct message.
    fn team() -> Value {
        json!({
            "workspace": "T",
            "members": [{"id": 1, "name": "Me"}, {"id": 2, "name": "Mina"}],
            "spaces": [{"id": 10, "name": "Work", "lists": [{"id": 11, "name": "Todo"}], "folders": [],
                "statuses": [{"name": "to do", "kind": "Open"}, {"name": "complete", "kind": "Closed"}]}],
            "tasks": [],
            "docs": [],
            "channels": [
                {"id": 20, "name": "general", "kind": "Channel", "members": [], "messages": []},
                {"id": 21, "name": "", "kind": "Direct", "members": [1, 2], "messages": []},
            ],
            "extra": {"whiteboards": []},
        })
    }

    fn view_of(data: Value, member: u64) -> View<'static> {
        View::new(Cow::Owned(data), member, false)
    }

    fn push(data: &mut Value, path: &str, item: Value) {
        wb_sync::json::array_at_mut(data, path).unwrap().push(item);
    }

    /// The direct message's messages.
    fn dm(data: &mut Value) -> &mut Vec<Value> {
        data["channels"][1]["messages"].as_array_mut().unwrap()
    }

    fn msg(id: u64, author: u64, ts: i64, text: &str) -> Value {
        json!({"id": id, "author": author, "ts": ts, "text": text})
    }

    fn kinds_of(r: &Value) -> Vec<String> {
        r["results"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["kind"].as_str().unwrap().to_string())
            .collect()
    }

    #[test]
    fn title_matches_come_before_newer_text_matches() {
        let mut d = team();
        // newest first: messages, then a task mentioning it, then the titles
        for i in 0..4 {
            dm(&mut d).push(msg(100 + i, 2, 9_000 + i as i64, "학생 테이블 얘기"));
        }
        push(
            &mut d,
            "tasks",
            json!({"id": 30, "list_id": 11, "name": "Resume", "status": "to do",
            "description": "학생 저거 좀", "updated": 8_000}),
        );
        push(
            &mut d,
            "tasks",
            json!({"id": 31, "list_id": 11, "name": "학생 ERD", "status": "to do", "updated": 10}),
        );
        push(
            &mut d,
            "docs",
            json!({"id": 40, "title": "첫 DB 설계 연습 — 학생 표 하나 만들기", "body": "...", "updated": 5}),
        );
        push(
            &mut d,
            "extra.whiteboards",
            json!({"id": 50, "name": "학생", "notes": [], "shapes": []}),
        );
        let v = view_of(d, 1);
        let r = search(&v, &json!({"query": "학생"})).unwrap();
        let ids: Vec<u64> = r["results"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["id"].as_u64().unwrap())
            .collect();
        // the name that is the query, then one starting with it, then a title
        // holding it, and only then text, newest first
        assert_eq!(&ids[..4], &[50, 31, 40, 103]);
        assert_eq!(kinds_of(&r)[3..7], ["message"; 4]);
        assert_eq!(ids[7], 30);
    }

    #[test]
    fn search_keeps_to_the_kinds_channel_and_space_asked_for() {
        let mut d = team();
        dm(&mut d).push(msg(100, 2, 9_000, "plan for launch"));
        d["channels"][0]["messages"] = json!([msg(101, 2, 9_001, "launch plan")]);
        push(
            &mut d,
            "tasks",
            json!({"id": 30, "list_id": 11, "name": "Launch plan", "status": "to do"}),
        );
        push(
            &mut d,
            "docs",
            json!({"id": 40, "title": "Launch", "body": "", "space": 10}),
        );
        push(
            &mut d,
            "docs",
            json!({"id": 41, "title": "Launch notes", "body": ""}),
        );
        push(
            &mut d,
            "extra.whiteboards",
            json!({"id": 50, "name": "Launch"}),
        );
        let v = view_of(d, 1);
        let s = |a: Value| search(&v, &a).unwrap();
        assert_eq!(
            kinds_of(&s(json!({"query": "launch", "kinds": ["task"]}))),
            ["task"]
        );
        let docs_boards = s(json!({"query": "launch", "kinds": ["doc", "whiteboards"]}));
        assert_eq!(docs_boards["found"], 3);
        assert!(!kinds_of(&docs_boards).contains(&"message".to_string()));
        let general = s(json!({"query": "launch", "channel_id": 20}));
        assert_eq!(general["found"], 1);
        assert_eq!(general["results"][0]["id"], 101);
        let space = s(json!({"query": "launch", "space_id": 10}));
        let ids: Vec<u64> = space["results"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["id"].as_u64().unwrap())
            .collect();
        assert_eq!(ids, [40, 30]);
        assert!(search(&v, &json!({"query": "x", "kinds": ["people"]})).is_err());
        assert!(search(
            &v,
            &json!({"query": "x", "kinds": ["doc"], "channel_id": 20})
        )
        .is_err());
        assert!(search(&v, &json!({"query": "x", "channel_id": 999})).is_err());
        let list = tool_list(false);
        let schema = &list.iter().find(|t| t["name"] == "search").unwrap()["inputSchema"];
        assert!(schema["properties"]["kinds"].is_object());
        assert!(schema["properties"]["space_id"].is_object());
    }

    #[test]
    fn doc_titles_lose_heading_marks_and_task_links_get_names() {
        let mut d = team();
        // Mina's Personal space, which I can't see
        push(
            &mut d,
            "spaces",
            json!({"id": 12, "name": "Mina's", "private_owner": 2,
            "lists": [{"id": 13, "name": "Hers"}], "folders": []}),
        );
        push(
            &mut d,
            "tasks",
            json!({"id": 30, "list_id": 11, "name": "Write the [draft]", "status": "to do"}),
        );
        push(
            &mut d,
            "tasks",
            json!({"id": 31, "list_id": 13, "name": "Secret", "status": "to do"}),
        );
        push(
            &mut d,
            "docs",
            json!({"id": 40, "title": "# Interview questions", "updated": 1,
            "body": "See [task:30] and [task:31], [task:999], [task:abc] and [task:30",
            "comments": [{"id": 42, "author": 1, "quote": "See", "text": "Why?", "ts": 1},
                         {"id": 43, "author": 1, "text": "Because", "ts": 2, "reply_to": 42}],
            "reactions": [{"emoji": "x", "users": [1]}]}),
        );
        push(
            &mut d,
            "docs",
            json!({"id": 41, "title": "## Sub", "parent": 40, "body": ""}),
        );
        let copy = crate::canon::copy_for(&d, 1, false).unwrap().0;
        let v = view_of(copy, 1);
        let doc = get_doc(&v, &json!({"doc_id": 40})).unwrap();
        assert_eq!(doc["title"], "Interview questions");
        assert_eq!(
            doc["body"],
            "See [task:30 Write the (draft)] and [task:31], [task:999], [task:abc] and [task:30"
        );
        assert_eq!(doc["sub_pages"][0]["title"], "Sub");
        assert_eq!(doc["comments"].as_array().unwrap().len(), 1);
        assert_eq!(doc["comments"][0]["on_text"], "See");
        assert_eq!(doc["comments"][0]["text"], "Why?");
        assert_eq!(doc["comments"][0]["replies"][0]["text"], "Because");
        assert_eq!(doc["reactions"][0]["emoji"], "x");
        let docs = list_docs(&v, &json!({})).unwrap();
        assert!(docs["docs"]
            .as_array()
            .unwrap()
            .iter()
            .all(|x| !x["title"].as_str().unwrap().starts_with('#')));
        assert_eq!(clean_title("#"), "#");
        // what an AI writes back is what the app reads
        assert_eq!(
            unname_task_links("a [task:30 Write the (draft)] b [task:31] [task: x] [task:7 y\n]"),
            "a [task:30] b [task:31] [task: x] [task:7 y\n]"
        );
        assert_eq!(
            unname_task_links(&name_task_links(&v, "[task:30]")),
            "[task:30]"
        );
    }

    #[test]
    fn messages_list_their_files() {
        let mut d = team();
        let mut m = msg(100, 2, 10, "look");
        m["attachments"] = json!([
            {"file": "aa", "name": "plan.png", "kind": "Image", "bytes": 2048, "w": 10, "h": 10},
            {"file": "bb", "name": "demo.mov", "kind": "Video", "bytes": 9000, "secs": 12.4, "thumb": "cc"},
            {"file": "dd", "name": "notes.pdf", "kind": "File", "bytes": 30},
            {"file": "ee", "name": "old.jpg"},
        ]);
        let mut reply = msg(101, 1, 11, "thanks");
        reply["attachments"] =
            json!([{"file": "ff", "name": "a.md", "kind": "Spreadsheet", "bytes": 5}]);
        m["replies"] = json!([reply]);
        dm(&mut d).push(m);
        let v = view_of(d, 1);
        let r = read_messages(&v, &json!({"channel_id": 21})).unwrap();
        let first = &r["messages"][0];
        assert_eq!(first["attachments"], 4);
        assert_eq!(
            first["files"],
            json!([
                {"name": "plan.png", "kind": "image", "bytes": 2048},
                {"name": "demo.mov", "kind": "video", "bytes": 9000, "seconds": 12},
                {"name": "notes.pdf", "kind": "file", "bytes": 30},
                {"name": "old.jpg", "kind": "image"},
            ])
        );
        // no way to fetch them
        assert!(!first["files"].to_string().contains("aa"));
        let t = read_messages(&v, &json!({"channel_id": 21, "thread_id": 100})).unwrap();
        assert_eq!(
            t["replies"][0]["files"][0],
            json!({"name": "a.md", "kind": "file", "bytes": 5})
        );
    }

    #[test]
    fn whiteboards_round_places_and_say_what_lines_join() {
        let mut d = team();
        push(
            &mut d,
            "extra.whiteboards",
            json!({"id": 50, "name": "ERD", "strokes": [],
            "notes": [{"id": 60, "pos": [10.4, 20.6], "text": "an idea"}],
            "shapes": [
                {"id": 70, "kind": "table", "pos": [118.50617980957033, 250.9668884277344],
                    "size": [203.088623046875, 90.6377410888672], "text": "학생\n학생_id UUID PK\n이름 TEXT"},
                {"id": 71, "kind": "rect", "pos": [0.0, 0.0], "size": [160.0, 80.0],
                    "text": "a very long label that goes on for more than thirty characters"},
                {"id": 72, "kind": "rect", "pos": [0.0, 0.0], "size": [160.0, 80.0], "text": ""},
            ],
            "lines": [
                {"id": 80, "from": 70, "to": 71, "a": [0.0, 0.0], "b": [0.0, 0.0]},
                {"id": 81, "from": 71, "to": 999, "text": "gone"},
                {"id": 82, "from": 60, "to": 72},
            ]}),
        );
        let v = view_of(d, 1);
        let b = get_whiteboard(&v, &json!({"whiteboard_id": 50})).unwrap();
        let s = &b["shapes"][0];
        assert_eq!((s["x"].clone(), s["y"].clone()), (json!(119), json!(251)));
        assert_eq!(
            (s["width"].clone(), s["height"].clone()),
            (json!(203), json!(91))
        );
        assert_eq!(b["notes"][0]["x"], 10);
        assert_eq!(b["notes"][0]["width"], 160);
        let l = &b["lines"];
        assert_eq!(l[0]["from"], 70);
        assert_eq!(l[0]["from_text"], "학생");
        assert_eq!(l[0]["to_text"], "a very long label that goes on…");
        // an end whose shape is gone, or has no text, has no text
        assert_eq!(l[1]["to"], 999);
        assert!(l[1].get("to_text").is_none());
        assert_eq!(l[1]["text"], "gone");
        assert_eq!(l[2]["from_text"], "an idea");
        assert!(l[2].get("to_text").is_none());
    }

    /// A moment in the server's time zone, in seconds.
    fn at(s: &str) -> i64 {
        moment_of(Some(&json!(s)), "t").unwrap().unwrap()
    }

    #[test]
    fn conversations_count_what_i_havent_read() {
        let mut d = team();
        let t = at("2026-11-20 10:00");
        dm(&mut d).extend([
            msg(100, 2, t, "old"),
            msg(101, 2, t + 60, "new"),
            msg(102, 1, t + 120, "mine"),
            // what a bot posted for me isn't mine
            json!({"id": 105, "author": 1, "ts": t + 130, "text": "built", "bot": "CI"}),
            json!({"id": 103, "author": 2, "ts": t + 180, "text": "a reply's copy", "thread_of": 101}),
            json!({"id": 104, "author": 2, "ts": t + 240, "text": "imported", "imported": "slack"}),
        ]);
        d["channels"][0]["messages"] = json!([msg(110, 2, t, "hi")]);
        let mut v = view_of(d, 1);
        // no device has sent the reading state: nothing is said
        let w = get_workspace(&v).unwrap();
        assert!(w["channels"][1].get("unread").is_none());
        v.mine = Some(wb_sync::mine::resolve(
            &json!({"read": {"21": {"ts": t, "at": 1}}}),
        ));
        let w = get_workspace(&v).unwrap();
        assert_eq!(w["channels"][1]["unread"], 2);
        // a channel never read: all of it
        assert_eq!(w["channels"][0]["unread"], 1);
    }

    #[test]
    fn the_inbox_has_what_the_app_shows_newest_first() {
        let mut d = team();
        let t = at("2026-11-20 10:00");
        push(
            &mut d,
            "tasks",
            json!({"id": 30, "list_id": 11, "name": "Mine", "status": "to do",
            "assignees": [1], "activity": [
                {"ts": t, "author": 1, "text": "created this task", "comment": false},
                {"ts": t + 10, "author": 2, "text": "assigned to Me", "comment": false, "target": 1},
                {"ts": t + 20, "author": 2, "text": "looks good", "comment": true, "id": 1},
                {"ts": t + 30, "author": 1, "text": "thanks", "comment": true, "id": 2},
            ]}),
        );
        push(
            &mut d,
            "tasks",
            json!({"id": 31, "list_id": 11, "name": "Hers", "status": "to do",
            "activity": [
                {"ts": t + 40, "author": 2, "text": "a note", "comment": true, "id": 3},
                {"ts": t + 50, "author": 2, "text": "@Me can you look", "comment": true, "id": 4},
            ]}),
        );
        let mut top = msg(100, 1, t + 60, "my question");
        top["replies"] = json!([msg(101, 2, t + 70, "an answer")]);
        dm(&mut d).extend([top, msg(102, 2, t + 80, "hey @Me")]);
        // a private channel I'm not in
        push(
            &mut d,
            "channels",
            json!({"id": 22, "name": "secret", "kind": "Channel", "private": true,
            "members": [2], "messages": [msg(120, 2, t + 90, "@Me hidden")]}),
        );
        let mut v = view_of(d, 1);
        let inbox = get_inbox(&v, &json!({})).unwrap();
        let rows = inbox["rows"].as_array().unwrap();
        let whats: Vec<&str> = rows.iter().map(|r| r["what"].as_str().unwrap()).collect();
        assert_eq!(
            whats,
            ["mention", "reply", "mention", "comment", "assigned"]
        );
        assert_eq!(rows[0]["channel_id"], 21);
        assert_eq!(rows[1]["thread_id"], 100);
        assert_eq!(rows[2]["task_id"], 31);
        assert_eq!(rows[4]["text"], "assigned to Me");
        assert_eq!(inbox["counts"]["other"], 1);
        assert!(inbox["note"].is_string());
        // what I cleared or saved for later on my devices, and my settings
        v.mine = Some(wb_sync::mine::resolve(&json!({
            "inbox": {"chat:21:102": {"tab": "cleared", "at": 1}, "30:{t20}:2".replace("{t20}", &(t + 20).to_string()): {"tab": "later", "at": 1}},
            "replies_read": {"chat:21:101": {"on": true, "at": 1}},
            "set": {"notify": {"value": {"assigned": false}, "at": 1}},
        })));
        let inbox = get_inbox(&v, &json!({})).unwrap();
        let whats: Vec<&str> = inbox["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["what"].as_str().unwrap())
            .collect();
        assert_eq!(whats, ["reply", "mention"]);
        assert_eq!(inbox["rows"][0]["read"], true);
        assert!(inbox.get("note").is_none());
        assert_eq!(
            get_inbox(&v, &json!({"tab": "later"})).unwrap()["rows"][0]["text"],
            "looks good"
        );
        assert_eq!(
            get_inbox(&v, &json!({"tab": "cleared"})).unwrap()["found"],
            1
        );
        assert_eq!(
            get_inbox(&v, &json!({"tab": "all", "limit": 2})).unwrap()["found"],
            6
        );
        assert!(get_inbox(&v, &json!({"tab": "spam"})).is_err());
        // reading it changes nothing: a read-only tool
        let list = tool_list(false);
        let tool = list.iter().find(|t| t["name"] == "get_inbox").unwrap();
        assert_eq!(tool["annotations"]["readOnlyHint"], true);
    }

    #[test]
    fn messages_since_and_tasks_changed_after_a_day() {
        let mut d = team();
        let mut top = msg(100, 2, at("2026-11-19 09:00"), "old");
        top["replies"] = json!([
            msg(101, 1, at("2026-11-19 10:00"), "old reply"),
            msg(102, 1, at("2026-11-20 10:00"), "new reply"),
        ]);
        dm(&mut d).extend([
            top,
            msg(103, 2, at("2026-11-20 08:59"), "early"),
            msg(104, 2, at("2026-11-20 09:00"), "on time"),
        ]);
        push(
            &mut d,
            "tasks",
            json!({"id": 30, "list_id": 11, "name": "Old", "status": "to do",
            "updated": at("2026-11-19 23:59")}),
        );
        push(
            &mut d,
            "tasks",
            json!({"id": 31, "list_id": 11, "name": "New", "status": "to do",
            "updated": at("2026-11-20 00:00")}),
        );
        push(
            &mut d,
            "tasks",
            json!({"id": 32, "list_id": 11, "name": "Done", "status": "complete",
            "updated": at("2026-11-21 00:00")}),
        );
        let v = view_of(d, 1);
        let ids = |r: &Value, k: &str| -> Vec<u64> {
            r[k].as_array()
                .unwrap()
                .iter()
                .map(|x| x["id"].as_u64().unwrap())
                .collect()
        };
        let r = read_messages(&v, &json!({"channel_id": 21, "since": "2026-11-20 09:00"})).unwrap();
        assert_eq!(ids(&r, "messages"), [104]);
        let r = read_messages(&v, &json!({"channel_id": 21, "since": "2026-11-20"})).unwrap();
        assert_eq!(ids(&r, "messages"), [103, 104]);
        let r = read_messages(
            &v,
            &json!({"channel_id": 21, "thread_id": 100, "since": "2026-11-20"}),
        )
        .unwrap();
        assert_eq!(ids(&r, "replies"), [102]);
        assert!(read_messages(&v, &json!({"channel_id": 21, "since": "yesterday"})).is_err());
        let t = list_tasks(&v, &json!({"updated_after": "2026-11-20"})).unwrap();
        assert_eq!(ids(&t, "tasks"), [31]);
        let t = list_tasks(
            &v,
            &json!({"updated_after": "2026-11-20", "include_closed": true}),
        )
        .unwrap();
        assert_eq!(t["found"], 2);
        assert!(list_tasks(&v, &json!({"updated_after": "11/20"})).is_err());
    }

    #[test]
    fn tool_answers_are_json_without_indents() {
        let v = json!({"id": 1, "names": ["a", "b"], "inner": {"x": 2}});
        let r = tool_result(Ok(v.clone()));
        let text = r["content"][0]["text"].as_str().unwrap();
        assert_eq!(text, r#"{"id":1,"inner":{"x":2},"names":["a","b"]}"#);
        assert_eq!(serde_json::from_str::<Value>(text).unwrap(), v);
        assert_eq!(r["structuredContent"], v);
        assert_eq!(r["isError"], false);
        let e = tool_result(Err("nope".into()));
        assert_eq!(e["content"][0]["text"], "nope");
        assert_eq!(e["isError"], true);
    }

    #[test]
    fn lines_tie_to_shapes_by_key_or_id() {
        let b = json!({"id": 1, "name": "b", "strokes": [], "notes": [], "shapes": [
            {"id": 50, "kind": "rect", "pos": [0.0, 0.0], "size": [100.0, 60.0], "text": "old", "color": [0, 0, 0]}
        ]});
        let (notes, shapes, lines, made) = board_items(&b, &json!({
            "notes": [{"text": "idea"}],
            "shapes": [{"key": "a", "text": "Start"}, {"key": "b", "kind": "diamond", "text": "Ok?"}],
            "lines": [{"from": "a", "to": "b"}, {"from": 50, "to": "a", "arrow": false, "text": "back"}],
        }))
        .unwrap();
        assert_eq!(notes.len(), 1);
        assert_eq!(shapes.len(), 2);
        assert_eq!(lines[0]["from"], shapes[0]["id"]);
        assert_eq!(lines[0]["arrow"], true);
        assert_eq!(lines[1]["from"], 50);
        assert!(lines[1].get("arrow").is_none());
        assert_eq!(made["lines"].as_array().unwrap().len(), 2);
        // placed under what is there
        assert!(notes[0]["pos"][1].as_f64().unwrap() > 60.0);
        assert!(board_items(&b, &json!({"lines": [{"from": 999, "to": 50}]})).is_err());
        assert!(board_items(&b, &json!({"lines": [{"from": "zz", "to": 50}]})).is_err());
    }

    /// The MCP tools read what someone may see from `Hub::view_for`, made
    /// once for everyone who sees the same: they answer as they did when
    /// each request made its own copy (`copy_for`), and a change to the
    /// team's copy makes the next request read the new one.
    #[test]
    fn tools_read_the_same_from_the_shared_view() {
        let canon = crate::testing::sample_workspace(6, 30, 5, 20);
        let home = crate::testing::temp_home("mcp-views");
        let mut saved = Saved::default();
        saved.roles.insert(1, Role::Owner);
        saved.roles.insert(2, Role::Admin);
        let hub = Arc::new(crate::tests::test_hub(&home, Some(canon.clone()), saved));
        let key = |member| McpKey {
            info: McpKeyInfo {
                id: 1,
                name: "test".into(),
                write: false,
                created: 0,
                used: None,
            },
            member,
            token: String::new(),
        };
        let asks = [
            ("get_workspace", json!({})),
            ("search", json!({"query": "number 7"})),
            ("list_tasks", json!({})),
            ("read_messages", json!({"channel_id": 2_004})),
            ("read_messages", json!({"channel_id": 2_001})),
        ];
        let answers = |hub: &Arc<Hub>, canon: &Value| {
            for member in [1, 2, 3, 4, 5] {
                let manages = member <= 2;
                for (name, args) in &asks {
                    let copy = match crate::canon::copy_for(canon, member, manages) {
                        Some((c, _)) => Cow::Owned(c),
                        None => Cow::Borrowed(canon),
                    };
                    let mut v = View::new(copy, member, manages);
                    v.mine = None;
                    let alone = match *name {
                        "get_workspace" => get_workspace(&v),
                        "search" => search(&v, args),
                        "list_tasks" => list_tasks(&v, args),
                        _ => read_messages(&v, args),
                    };
                    let shared = call(hub, &key(member), name, args);
                    assert_eq!(shared, alone, "{name} for {member}");
                }
            }
        };
        answers(&hub, &canon);
        // (members 4 and 5 see the same: one copy for both)
        let (a, _) = hub.view_for(4).unwrap();
        let (b, _) = hub.view_for(5).unwrap();
        assert!(Arc::ptr_eq(&a, &b));
        assert!(!Arc::ptr_eq(&a, hub.state().canon.as_ref().unwrap()));
        assert!(call(
            &hub,
            &key(4),
            "read_messages",
            &json!({"channel_id": 2_004})
        )
        .is_err());
        // nothing hidden from the owner: the team's copy itself
        let (o, _) = hub.view_for(1).unwrap();
        assert!(Arc::ptr_eq(&o, hub.state().canon.as_ref().unwrap()));
        // a change: read from the new copy
        let mut t = canon["tasks"][0].clone();
        let id = t["id"].as_u64().unwrap();
        t["name"] = json!("Renamed for the views");
        let mut meta = wb_sync::SyncMeta {
            v: wb_sync::META_V,
            ..Default::default()
        };
        meta.stamps.insert(id, 1_795_000_000_000);
        meta.fields
            .entry(id)
            .or_default()
            .insert("name".into(), 1_795_000_000_000);
        hub.push(1, "dev", json!({"tasks": [t], "extra": {"sync": meta}}));
        let now = (**hub.state().canon.as_ref().unwrap()).clone();
        assert_eq!(now["tasks"][0]["name"], json!("Renamed for the views"));
        let (c, _) = hub.view_for(4).unwrap();
        assert!(!Arc::ptr_eq(&a, &c));
        answers(&hub, &now);
        let _ = std::fs::remove_dir_all(&home);
    }

    /// How long copy_for and an MCP search take in a big workspace (5 000
    /// tasks, 25 channels of 2 000 messages) for someone something is
    /// hidden from (member 5, outside the private channels) and for the
    /// owner. Timing only, run by hand:
    /// `cargo test -p workboard-server --release perf_ -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn perf_mcp_search_in_a_big_workspace() {
        let canon = crate::testing::perf_workspace(5_000, 25, 2_000);
        let home = crate::testing::temp_home("perf-mcp");
        let mut saved = Saved::default();
        saved.roles.insert(1, Role::Owner);
        let hub = Arc::new(crate::tests::test_hub(&home, Some(canon.clone()), saved));
        let mut copies = vec![];
        for _ in 0..10 {
            let t = std::time::Instant::now();
            let c = copy_for(&canon, 5, false);
            copies.push(t.elapsed());
            assert!(c.is_some());
        }
        eprintln!(
            "PERF mcp copy_for member 5: {}",
            crate::tests::perf_spread(&mut copies)
        );
        // as each request did before Hub::view_for: a copy of its own
        let mut own = vec![];
        for i in 0..10 {
            let args = json!({"query": format!("number {}", 1234 + i)});
            let t = std::time::Instant::now();
            let copy = copy_for(&canon, 5, false).unwrap().0;
            let out = search(&View::new(Cow::Owned(copy), 5, false), &args).unwrap();
            own.push(t.elapsed());
            assert!(out["found"].as_u64().unwrap() > 0);
        }
        eprintln!(
            "PERF mcp search member 5, own copy: {}",
            crate::tests::perf_spread(&mut own)
        );
        for member in [5, 1] {
            let key = McpKey {
                info: McpKeyInfo {
                    id: 1,
                    name: "perf".into(),
                    write: false,
                    created: 0,
                    used: None,
                },
                member,
                token: String::new(),
            };
            let mut times = vec![];
            for i in 0..10 {
                let args = json!({"query": format!("number {}", 1234 + i)});
                let t = std::time::Instant::now();
                let out = call(&hub, &key, "search", &args).unwrap();
                times.push(t.elapsed());
                assert!(out["found"].as_u64().unwrap() > 0);
            }
            eprintln!(
                "PERF mcp search member {member}: {}",
                crate::tests::perf_spread(&mut times)
            );
        }
        let _ = std::fs::remove_dir_all(&home);
    }
}
