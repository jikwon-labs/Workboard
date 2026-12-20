// The calls an AI tool or script makes through src/control.rs, answered by
// the app between frames (app/control.rs): reading the screen, going to a
// page, pressing a control by its name, typing into a field.

use super::*;
use serde_json::{json, Value};

impl Ui1 {
    /// One call, with frames drawn until the app answers.
    pub(super) fn call(&mut self, tool: &str, args: Value) -> Result<Value, String> {
        let rx = self.app.control_call(tool, args);
        for _ in 0..200 {
            self.frame(vec![]);
            if let Ok(v) = rx.try_recv() {
                return match v.get("error").and_then(Value::as_str) {
                    Some(e) => Err(e.to_string()),
                    None => Ok(v["ok"].clone()),
                };
            }
        }
        panic!("{} was not answered", tool);
    }
}

fn names(screen: &Value) -> Vec<String> {
    screen["controls"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["name"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn the_screen_is_read_and_a_page_opened_by_its_link() {
    let mut h = Ui1::new();
    let s = h.call("get_screen", json!({})).unwrap();
    let list = h.app.data.first_list().unwrap();
    assert_eq!(s["page"], format!("workboard://list/{}", list));
    assert_eq!(s["language"], "en");
    assert!(s.get("dialog").is_none() && s.get("task").is_none());
    let controls = names(&s);
    assert!(controls.contains(&"Inbox".to_string()), "{:?}", controls);
    // a control says what it is; plain words come only when asked for
    let inbox = s["controls"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "Inbox")
        .unwrap();
    assert_eq!(inbox["role"], "button");
    assert!(inbox["id"].as_str().unwrap().parse::<u64>().is_ok());
    // words on the page are there too, as text
    let ch = h.app.data.channels[0].clone();
    let chat = h
        .call("open", json!({"link": format!("channel/{}", ch.id)}))
        .unwrap();
    let said = chat["controls"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == ch.messages[0].text.as_str())
        .expect("the first message");
    assert_eq!(said["role"], "text");
    h.call("open", json!({"link": format!("list/{}", list)}))
        .unwrap();
    let found = h
        .call("get_screen", json!({"find": "landing PAGE"}))
        .unwrap();
    assert!(!names(&found).is_empty());
    assert!(names(&found)
        .iter()
        .all(|n| n.to_lowercase().contains("landing page")));

    // the fixed pages, with or without the scheme
    let s = h.call("open", json!({"link": "inbox"})).unwrap();
    assert_eq!(s["page"], "workboard://inbox");
    assert_eq!(h.app.loc, Location::Inbox);
    // a task opens over its page
    let task = h.app.data.tasks[0].id;
    let s = h
        .call(
            "open",
            json!({"link": format!("workboard://task/{}", task)}),
        )
        .unwrap();
    assert_eq!(s["task"]["id"], task);
    assert_eq!(s["task"]["name"], h.app.data.tasks[0].name);
    assert_eq!(h.app.open_task, Some(task));
    // a section, and a page of Settings
    let s = h.call("open", json!({"link": "docs"})).unwrap();
    assert_eq!(s["page"], "workboard://docs");
    assert!(h.app.section == Section::Docs && h.app.open_task.is_none());
    let s = h
        .call("open", json!({"link": "settings/language"}))
        .unwrap();
    assert_eq!(s["page"], "workboard://settings/language");
    assert!(h.app.settings_tab == settings::SettingsTab::Language);
    // a conversation, and one message in it
    let ch = h.app.data.channels[0].id;
    let msg = h.app.data.channels[0].messages[0].id;
    let s = h
        .call("open", json!({"link": format!("channel/{}/{}", ch, msg)}))
        .unwrap();
    assert_eq!(s["page"], format!("workboard://channel/{}", ch));
    assert_eq!(h.app.chat.open, Some(ch));
    // every page's own link opens that page again
    for link in [
        "workboard://planner",
        "workboard://goals",
        "workboard://my-tasks",
    ] {
        let s = h.call("open", json!({ "link": link })).unwrap();
        assert_eq!(s["page"], link);
    }

    let e = h.call("open", json!({"link": "nonsense/1"})).unwrap_err();
    assert!(e.contains("not a link"), "{}", e);
    let e = h.call("open", json!({"link": "task/999999"})).unwrap_err();
    assert!(e.contains("nothing with that id"), "{}", e);
    let e = h.call("fly", json!({})).unwrap_err();
    assert!(e.contains("no tool"), "{}", e);
}

#[test]
fn a_control_is_pressed_by_its_name() {
    let mut h = Ui1::new();
    let s = h.call("press", json!({"name": "Inbox"})).unwrap();
    assert_eq!(s["pressed"], "Inbox");
    assert_eq!(s["page"], "workboard://inbox");
    assert_eq!(h.app.loc, Location::Inbox);
    // any case, then the only name holding the words
    h.call("press", json!({"name": "my tasks"})).unwrap();
    assert_eq!(h.app.loc, Location::MyTasks);
    h.call("press", json!({"name": "& Overdue"})).unwrap();
    assert_eq!(h.app.loc, Location::TodayOverdue);
    // by the id get_screen gave
    let s = h.call("get_screen", json!({})).unwrap();
    let id = s["controls"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "Replies")
        .unwrap()["id"]
        .clone();
    h.call("press", json!({ "id": id })).unwrap();
    assert_eq!(h.app.loc, Location::Replies);

    // a name two controls share: the caller is told which there are
    let e = h
        .call("press", json!({"name": "Website Redesign"}))
        .unwrap_err();
    assert!(e.contains("controls match") && e.contains("nth 1"), "{}", e);
    let s = h
        .call("press", json!({"name": "Website Redesign", "nth": 1}))
        .unwrap();
    assert_eq!(h.app.loc, Location::List(h.app.data.first_list().unwrap()));
    assert!(s["page"].as_str().unwrap().starts_with("workboard://list/"));
    // nothing by that name: the names there are
    let e = h
        .call("press", json!({"name": "Launch rocket"}))
        .unwrap_err();
    assert!(
        e.contains("Nothing named") && e.contains("\"Inbox\""),
        "{}",
        e
    );
    let e = h.call("press", json!({})).unwrap_err();
    assert!(e.contains("id or name"), "{}", e);

    // a real click at the control, and the right button for its menu
    let s = h
        .call("press", json!({"name": "Inbox", "pointer": true}))
        .unwrap();
    assert_eq!(s["page"], "workboard://inbox");
    h.call("open", json!({"link": "list/103"})).unwrap();
    let before = names(&h.call("get_screen", json!({})).unwrap()).len();
    let task = format!("Task {}", h.app.data.tasks[0].name);
    let s = h
        .call("press", json!({"name": task, "right": true}))
        .unwrap();
    assert!(names(&s).len() > before, "no menu came up: {:?}", names(&s));
}

#[test]
fn text_is_typed_into_a_field() {
    let mut h = Ui1::new();
    let ch = h.app.data.channels[0].id;
    h.call("open", json!({"link": format!("channel/{}", ch)}))
        .unwrap();
    let count = h.app.data.channels[0].messages.len();
    // Korean goes in whole, with no input method in between
    let s = h
        .call(
            "type_text",
            json!({"name": "Message composer", "text": "안녕하세요 hello", "submit": true}),
        )
        .unwrap();
    assert_eq!(s["typed_into"], "Message composer");
    let msgs = &h.app.data.channels[0].messages;
    assert_eq!(msgs.len(), count + 1);
    assert_eq!(msgs.last().unwrap().text, "안녕하세요 hello");

    // typed, added to, then replaced; nothing is sent without submit
    let value = |h: &mut Ui1| {
        let s = h
            .call("get_screen", json!({"find": "Message composer"}))
            .unwrap();
        s["controls"][0]["value"].as_str().unwrap_or("").to_string()
    };
    h.call(
        "type_text",
        json!({"name": "Message composer", "text": "first"}),
    )
    .unwrap();
    assert_eq!(value(&mut h), "first");
    // the field that has the keyboard, when none is named
    h.call("type_text", json!({"text": " second"})).unwrap();
    assert_eq!(value(&mut h), "first second");
    h.call(
        "type_text",
        json!({"name": "Message composer", "text": "third", "replace": true}),
    )
    .unwrap();
    assert_eq!(value(&mut h), "third");
    assert_eq!(h.app.data.channels[0].messages.len(), count + 1);

    let e = h
        .call("type_text", json!({"name": "Send", "text": "x"}))
        .unwrap_err();
    assert!(e.contains("not a field"), "{}", e);
}

#[test]
fn keys_and_the_wheel_reach_the_window() {
    let mut h = Ui1::new();
    let task = h.app.data.tasks[0].id;
    h.call("open", json!({"link": format!("task/{}", task)}))
        .unwrap();
    assert_eq!(h.app.open_task, Some(task));
    let s = h.call("press_key", json!({"key": "Escape"})).unwrap();
    assert!(h.app.open_task.is_none() && s.get("task").is_none());
    // a shortcut with its modifier
    assert!(h.app.palette.is_none());
    h.call("press_key", json!({"key": "k", "modifiers": ["cmd"]}))
        .unwrap();
    assert!(h.app.palette.is_some());
    h.call("press_key", json!({"key": "esc"})).unwrap();
    assert!(h.app.palette.is_none());
    let e = h.call("press_key", json!({"key": "Hyper"})).unwrap_err();
    assert!(e.contains("No key"), "{}", e);

    // the wheel over the page moves it
    heavy_list(&mut h);
    let top = |h: &mut Ui1| {
        let s = h
            .call("get_screen", json!({"find": "Task Row 1 "}))
            .unwrap();
        s["controls"].as_array().map_or(0, |c| c.len())
    };
    assert_eq!(top(&mut h), 1);
    h.call("scroll", json!({"down": 2000})).unwrap();
    assert_eq!(top(&mut h), 0, "the first row is still in sight");
}

/// Enough tasks in the first list that it scrolls.
fn heavy_list(h: &mut Ui1) {
    let list = h.app.data.first_list().unwrap();
    let base = h.app.data.tasks[0].clone();
    for i in 1..=80 {
        let mut t = base.clone();
        t.id = 50_000 + i;
        t.name = format!("Row {} of many", i);
        t.list_id = list;
        t.parent = None;
        h.app.data.tasks.push(t);
    }
    h.app.section = Section::Home;
    h.app.loc = Location::List(list);
    h.app.view = ViewKind::List;
    h.settle();
}

fn entry<'a>(screen: &'a Value, name: &str) -> Option<&'a Value> {
    screen["controls"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == name)
}

#[test]
fn cells_and_arrows_of_a_list_row_have_names_and_say_what_they_hold() {
    // the assignee, priority and status cells of a row, the arrow of a
    // group and the + of the columns were clickable squares with no name
    let mut h = Ui1::new();
    let s = h.call("get_screen", json!({})).unwrap();
    let task = h.app.data.tasks[0].name.clone();
    for cell in ["Assignee of", "Priority of", "Due date of", "Status of"] {
        let name = format!("{} {}", cell, task);
        let c = entry(&s, &name).unwrap_or_else(|| panic!("{} in {:?}", name, names(&s)));
        assert_eq!(c["role"], "button");
    }
    assert!(entry(&s, "Add column").is_some());
    assert!(names(&s).iter().any(|n| n.starts_with("Toggle group ")));
    // no control on the page is left without a name
    assert!(names(&s).iter().all(|n| !n.trim().is_empty()));
    assert!(h.app.control_gaps(&h.ctx).is_empty());
}

#[test]
fn words_only_painted_are_read_and_pressed_where_they_are() {
    // what the app paints itself (not a label widget) is in no
    // accessibility tree: it comes as text without an id, and pressing it
    // is a click at its place
    let mut h = Ui1::new();
    let s = h.call("get_screen", json!({})).unwrap();
    let painted: Vec<&Value> = s["controls"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c.get("id").is_none())
        .collect();
    assert!(!painted.is_empty(), "{:?}", names(&s));
    assert!(painted.iter().all(|c| c["role"] == "text"));
    let first = painted[0]["name"].as_str().unwrap().to_string();
    let nth = names(&s).iter().filter(|n| **n == first).count();
    let args = if nth > 1 {
        json!({"name": first, "nth": 1})
    } else {
        json!({"name": first})
    };
    h.call("press", args).unwrap();
}

#[test]
fn what_a_dialog_covers_is_not_listed_and_its_field_is_a_field() {
    let mut h = Ui1::new();
    let before = names(&h.call("get_screen", json!({})).unwrap());
    let s = h
        .call("press_key", json!({"key": "K", "modifiers": ["cmd"]}))
        .unwrap();
    assert!(h.app.palette.is_some());
    // what the search window covers can't be pressed, so it isn't listed
    let after = names(&s);
    let gone: Vec<&String> = before.iter().filter(|n| !after.contains(n)).collect();
    assert!(gone.iter().any(|n| n.starts_with("Task ")), "{:?}", gone);
    // asked for, it comes marked
    let all = h.call("get_screen", json!({"offscreen": true})).unwrap();
    for n in gone.iter().filter(|n| n.starts_with("Task ")) {
        assert_eq!(entry(&all, n).unwrap()["hidden"], true, "{}", n);
    }
    assert!(entry(&all, "Search box").unwrap().get("hidden").is_none());
    // a field has its name and is typed into by it
    assert_eq!(entry(&s, "Search box").unwrap()["role"], "field");
    let s = h
        .call(
            "type_text",
            json!({"name": "Search box", "text": "landing"}),
        )
        .unwrap();
    assert_eq!(entry(&s, "Search box").unwrap()["value"], "landing");
}

#[test]
fn a_field_named_like_a_button_is_still_typed_into() {
    // fields that got their name the way buttons do said "button" and
    // type_text refused them
    let mut h = Ui1::new();
    let s = h.call("open", json!({"link": "settings"})).unwrap();
    let fields: Vec<String> = s["controls"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["role"] == "field")
        .map(|c| c["name"].as_str().unwrap().to_string())
        .collect();
    assert!(!fields.is_empty(), "{:?}", names(&s));
    assert!(fields.iter().all(|n| !n.is_empty()));
}

#[test]
fn a_button_inside_a_dialog_of_the_same_name_is_the_one_pressed() {
    // "Log out" is the dialog's title and its button: the name alone
    // used to be refused as two controls
    let mut h = Ui1::new();
    h.app.modal = Some(Modal::LogOut);
    h.settle();
    let s = h.call("get_screen", json!({})).unwrap();
    let both = names(&s).iter().filter(|n| *n == "Log out").count();
    assert!(both >= 2, "{:?}", names(&s));
    h.call("press", json!({"name": "Log out", "role": "button"}))
        .unwrap();
    assert!(h.app.modal.is_none());
}

#[test]
fn dropdowns_rows_and_fields_of_dialogs_have_their_own_names() {
    let mut h = Ui1::new();
    // the task rows of Home, the section arrows
    let s = h.call("open", json!({"link": "home"})).unwrap();
    assert!(
        names(&s).iter().any(|n| n.starts_with("Task ")),
        "{:?}",
        names(&s)
    );
    assert!(h.app.control_gaps(&h.ctx).is_empty());
    // an open task's priority and assignees
    let t = h.app.data.tasks[0].id;
    let s = h
        .call("open", json!({"link": format!("task/{}", t)}))
        .unwrap();
    assert_eq!(entry(&s, "Task priority").unwrap()["role"], "button");
    assert!(entry(&s, "Task assignees").is_some());
    assert_eq!(entry(&s, "Task title").unwrap()["role"], "field");
}
