// Settings > MCP connections on a real team server: making a key, using it
// the way Claude Code does, and turning it off.

use super::*;
use serde_json::{json, Value};

/// One tools/call to the server's /mcp with `key`: (HTTP status, result).
fn mcp_call(port: u16, key: &str, name: &str, args: Value) -> (u16, Value) {
    use std::io::{Read, Write};
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": name, "arguments": args}})
    .to_string();
    let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.write_all(format!("POST /mcp HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nAuthorization: Bearer {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", key, body.len(), body).as_bytes()).unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    let (h, b) = out.split_once("\r\n\r\n").unwrap();
    let status: u16 = h.split(' ').nth(1).unwrap().parse().unwrap();
    let b = match (b.find('{'), b.rfind('}')) {
        (Some(i), Some(j)) => &b[i..=j],
        _ => "null",
    };
    let v: Value = serde_json::from_str(b).unwrap_or(Value::Null);
    (status, v["result"].clone())
}

/// A key made in Settings > MCP connections reaches the server as me: what
/// it writes there (a task, a whiteboard with shapes and a line, a doc, a
/// message) comes back into this app as ordinary items. Turning the key off
/// ends it.
#[test]
fn an_mcp_key_made_in_settings_writes_what_the_app_reads() {
    use crate::app::together;
    let server = workboard_server::testing::TestServer::start();
    let addr = format!("127.0.0.1:{}", server.port);
    let mut h = Ui1::sized(1100.0, 1300.0);
    h.app
        .connect_with(
            &addr,
            together::How::Claim {
                email: "owner@team.io".into(),
                password: "owner-pass-1".into(),
                key: String::new(),
            },
        )
        .unwrap();
    h.net_until("on the server", |h| {
        h.app.data.extra.shared.is_some()
            && h.app.sync_rt.net_status == Some(wb_net::Status::Connected)
    });
    h.net_until("the keys list", |h| h.app.sync_rt.mcp_keys.is_some());
    h.app.open_settings("My settings");
    h.settle();
    h.click("Settings MCP connections");
    assert!(h.has("Copy MCP address"));
    assert_eq!(h.app.mcp_address(), format!("http://{}/mcp", addr));
    h.click("MCP key name");
    h.type_text("Claude Code");
    h.click("MCP key read and write");
    h.click("Create MCP key");
    h.net_until("the new key", |h| h.app.sync_rt.mcp_secret.is_some());
    let key = h.app.sync_rt.mcp_secret.clone().unwrap();
    assert!(h.has("Copy MCP key") && h.has("Copy Claude Code command"));
    h.click("Copy Codex settings");
    let codex = crate::app::mcp_keys::codex_settings(&h.app.mcp_address(), &key);
    assert_eq!(h.copied.as_deref(), Some(codex.as_str()));
    let keys = h.app.sync_rt.mcp_keys.clone().unwrap();
    assert_eq!(keys.len(), 1);
    assert_eq!(keys[0].name, "Claude Code");
    assert!(keys[0].write);
    assert!(h.has("Turn off MCP key Claude Code"));

    // Claude Code writes through it
    let list = h.app.data.first_list().unwrap();
    let port = server.port;
    let (status, r) = mcp_call(
        port,
        &key,
        "create_task",
        json!({
            "list_id": list, "name": "Made over MCP", "due": "2026-12-24",
            "assignees": [h.app.data.me], "priority": "urgent", "checklist": ["one"]
        }),
    );
    assert_eq!(status, 200);
    assert_eq!(r["isError"], false, "{r}");
    let (_, r) = mcp_call(
        port,
        &key,
        "create_whiteboard",
        json!({
            "name": "Flow from MCP",
            "notes": [{"text": "a note"}],
            "shapes": [{"key": "a", "text": "Start"}, {"key": "b", "kind": "table", "text": "users\nid\nname"}],
            "lines": [{"from": "a", "to": "b", "text": "reads"}]
        }),
    );
    assert_eq!(r["isError"], false, "{r}");
    let (_, r) = mcp_call(
        port,
        &key,
        "create_doc",
        json!({"title": "MCP doc", "body": "Hello"}),
    );
    assert_eq!(r["isError"], false, "{r}");
    let general = h.channel_id("general");
    let (_, r) = mcp_call(
        port,
        &key,
        "send_message",
        json!({"channel_id": general, "text": "posted over MCP"}),
    );
    assert_eq!(r["isError"], false, "{r}");

    // ...and the app takes all of it in as its own kinds of things
    h.net_until("everything at the app", |h| {
        let d = &h.app.data;
        d.tasks.iter().any(|t| t.name == "Made over MCP")
            && d.extra
                .whiteboards
                .iter()
                .any(|w| w.name == "Flow from MCP")
            && d.docs.iter().any(|x| x.title == "MCP doc")
            && d.channels
                .iter()
                .any(|c| c.messages.iter().any(|m| m.text == "posted over MCP"))
    });
    let d = &h.app.data;
    let t = d.tasks.iter().find(|t| t.name == "Made over MCP").unwrap();
    assert_eq!(t.priority, 1);
    assert_eq!(t.due.map(|x| x.to_string()), Some("2026-12-24".into()));
    assert_eq!(t.checklist.len(), 1);
    assert_eq!(t.activity[0].text, "created this task");
    assert!(
        t.activity.iter().all(|a| a.id != 0),
        "history lines have ids"
    );
    let w = d
        .extra
        .whiteboards
        .iter()
        .find(|w| w.name == "Flow from MCP")
        .unwrap();
    assert_eq!(w.notes.len(), 1);
    assert_eq!(w.shapes.len(), 2);
    assert_eq!(w.shapes[1].kind, "table");
    assert_eq!(w.lines.len(), 1);
    assert_eq!(
        (w.lines[0].from, w.lines[0].to),
        (w.shapes[0].id, w.shapes[1].id)
    );
    assert_eq!(w.lines[0].text, "reads");
    // what came in saves and opens again as it was
    let text = serde_json::to_string(&h.app.data).unwrap();
    let back: Data = serde_json::from_str(&text).unwrap();
    assert!(back.tasks.iter().any(|t| t.name == "Made over MCP"));

    // Done hides the key; turning it off ends it
    h.click("Hide the new MCP key");
    assert!(h.app.sync_rt.mcp_secret.is_none() && !h.has("Copy MCP key"));
    h.app.toast = None;
    h.click("Turn off MCP key Claude Code");
    assert!(h.app.toast.is_none(), "not said before the server ends it");
    h.net_until("no keys", |h| {
        h.app
            .sync_rt
            .mcp_keys
            .as_ref()
            .is_some_and(|k| k.is_empty())
    });
    assert_eq!(
        h.app.toast.as_ref().map(|t| t.0.as_str()),
        Some("Key turned off")
    );
    assert_eq!(mcp_call(port, &key, "get_workspace", json!({})).0, 401);
}

/// Without a connection to the server (signed out of it, or its address
/// just changed) nothing would reach it: Create key and Turn off are off,
/// a line says why, what was typed stays, and "Key turned off" isn't said.
#[test]
fn mcp_keys_wait_for_the_server_connection() {
    let mut h = Ui1::sized(1100.0, 1300.0);
    h.app.data.extra.shared = Some(crate::sync::SharedCfg {
        folder: String::new(),
        device: "dev-mcp".into(),
        tag: 5,
        server: Some("127.0.0.1:1".into()),
    });
    h.app.sync_rt.mcp_keys = Some(vec![wb_net::McpKeyInfo {
        id: 1,
        name: "Laptop".into(),
        ..Default::default()
    }]);
    assert!(h.app.sync_rt.net.is_none());
    h.app.open_settings("My settings");
    h.settle();
    h.click("Settings MCP connections");
    assert!(h.has("Not connected to the team server. Keys can be made and turned off once it is."));
    h.click("MCP key name");
    h.type_text("Claude Code");
    h.click("Create MCP key");
    assert_eq!(h.app.sync_rt.mcp_form.name, "Claude Code", "kept");
    h.app.toast = None;
    h.click("Turn off MCP key Laptop");
    assert!(h.app.toast.is_none());
    assert!(h.app.sync_rt.mcp_turning_off.is_none());
}
