// Click-through tests for what other Mac apps share to Workboard: the Share
// extension leaves an item in the inbox and opens workboard://share?id=..;
// the Share window sends it to a conversation or makes a task of it, and the
// item leaves the inbox (share_in.rs).

use super::*;
use crate::app::share_in::set_test_inbox;

/// An inbox with one item `id`: item.json and the files it names.
fn inbox_with(name: &str, id: &str, json: &str, files: &[(&str, &[u8])]) -> PathBuf {
    let inbox = temp_home(name);
    let dir = inbox.join(id);
    std::fs::create_dir_all(&dir).unwrap();
    for (f, bytes) in files {
        std::fs::write(dir.join(f), bytes).unwrap();
    }
    std::fs::write(dir.join("item.json"), json).unwrap();
    set_test_inbox(inbox.clone());
    inbox
}

/// The link the extension opens arrives, and the Share window comes up.
fn shared(h: &mut Ui1, id: &str) {
    crate::links::arrived(format!("workboard://share?id={id}"));
    h.frame(vec![]);
    h.settle();
    assert!(matches!(h.app.modal, Some(Modal::ShareIn(_))));
}

fn last_message(h: &Ui1, cid: u64) -> Message {
    h.app
        .data
        .channels
        .iter()
        .find(|c| c.id == cid)
        .unwrap()
        .messages
        .last()
        .unwrap()
        .clone()
}

/// A page and a file from Safari or Finder go to another channel with a
/// note: one message with the note and the link, and the file follows it.
#[test]
fn shared_link_and_file_go_to_a_conversation_with_a_note() {
    let mut h = Ui1::new();
    let random = h
        .app
        .data
        .channels
        .iter()
        .find(|c| c.kind == ChannelKind::Channel && h.app.listed(c))
        .expect("a channel")
        .clone();
    let inbox = inbox_with(
        "ui-share-send",
        "item-1",
        r#"{"title":"Launch plan","url":"https://example.com/plan","files":["notes.txt"]}"#,
        &[("notes.txt", b"ship it")],
    );
    shared(&mut h, "item-1");
    assert!(h.has("Launch plan"));
    assert!(h.has("notes.txt"));
    h.click(&format!("# {}", random.name));
    h.click("Share note");
    h.type_text("for the launch");
    h.click("Send");
    assert!(h.app.modal.is_none());
    let got = last_message(&h, random.id);
    assert_eq!(got.text, "for the launch\nhttps://example.com/plan");
    let mid = got.id;
    h.until("the file on the message", |h| {
        h.app
            .data
            .channels
            .iter()
            .find(|c| c.id == random.id)
            .and_then(|c| c.messages.iter().find(|m| m.id == mid))
            .is_some_and(|m| m.attachments.iter().any(|a| a.name == "notes.txt"))
    });
    // not offered again; the folder waits for the sweep (the file was
    // being copied)
    assert!(!inbox.join("item-1").join("item.json").exists());
    assert!(inbox.join("item-1").join("notes.txt").exists());
}

/// Create a task: the name comes from the page's title, the link goes in
/// the description, the file attaches, and the task opens.
#[test]
fn shared_page_becomes_a_task_with_its_file() {
    let mut h = Ui1::new();
    inbox_with(
        "ui-share-task",
        "item-2",
        r#"{"title":"Read the launch brief","url":"https://example.com/brief","text":"https://example.com/brief","files":["brief.pdf"]}"#,
        &[("brief.pdf", b"%PDF-1.4 brief")],
    );
    shared(&mut h, "item-2");
    h.click("Create a task");
    let (lid, path) = h.app.all_list_paths().into_iter().last().expect("a list");
    h.click(&path);
    h.click("Shared task name");
    h.key_with(egui::Key::A, egui::Modifiers::COMMAND);
    h.type_text("Read the brief");
    h.click("Create task");
    assert!(h.app.modal.is_none());
    h.app.apply_actions();
    let task = h
        .app
        .data
        .tasks
        .iter()
        .find(|t| t.name == "Read the brief")
        .expect("the task")
        .clone();
    assert_eq!(task.list_id, lid);
    assert_eq!(task.description, "https://example.com/brief");
    h.until("the file on the task", |h| {
        h.app
            .task(task.id)
            .is_some_and(|t| t.attachments.iter().any(|a| a.name == "brief.pdf"))
    });
    assert_eq!(h.app.open_task, Some(task.id));
}

/// The task's name is filled in from what was shared; Cancel removes the
/// item at once.
#[test]
fn shared_text_fills_the_task_name_and_cancel_removes_it() {
    let mut h = Ui1::new();
    let inbox = inbox_with(
        "ui-share-cancel",
        "item-3",
        r#"{"text":"Call the printer back\nabout the posters"}"#,
        &[],
    );
    shared(&mut h, "item-3");
    match &h.app.modal {
        Some(Modal::ShareIn(d)) => assert_eq!(d.name, "Call the printer back"),
        _ => unreachable!(),
    }
    h.click("Cancel");
    assert!(h.app.modal.is_none());
    assert!(!inbox.join("item-3").exists());
    // a link to an item that isn't there says so
    crate::links::arrived("workboard://share?id=item-3".into());
    h.frame(vec![]);
    assert!(h.app.modal.is_none());
}
