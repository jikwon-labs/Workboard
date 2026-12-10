// Click-through tests for task comments and activity: posting, reacting,
// assigning, mentions and links in comments.

use super::*;

#[test]
fn task_window_comment_post_tabs_tools_and_search() {
    let mut h = Ui1::new();
    h.click_left("Task Write copy for landing page", 120.0);
    let id = h.app.open_task.unwrap();
    h.app
        .data
        .tasks
        .iter_mut()
        .find(|t| t.id == id)
        .unwrap()
        .activity
        .retain(|a| !a.comment);
    h.settle();
    // empty: the two shortcut buttons
    assert!(h.has("@  Mention a teammate") && h.has("Assign this task"));
    h.click("@  Mention a teammate");
    assert!(
        h.ctx.memory(|m| m.any_popup_open()),
        "the people list opens"
    );
    h.click("Alex Kim");
    assert_eq!(h.app.comment.text, "@Alex Kim ");
    h.type_text("please check");
    h.click("Emoji");
    h.click("\u{1F44D}");
    h.click("Send Comment");
    let t = h.app.task(id).unwrap().clone();
    let c = t.activity.iter().rev().find(|a| a.comment).unwrap();
    assert_eq!(c.text, "@Alex Kim please check\u{1F44D}");
    assert_eq!(c.mentions, vec![2], "the mention keeps Alex Kim's id");
    assert!(!c.post);
    // Post tab
    h.click("Post");
    h.click("Comment box");
    h.type_text("Release notes");
    h.click("Send Post");
    assert!(h
        .app
        .task(id)
        .unwrap()
        .activity
        .iter()
        .any(|a| a.post && a.text == "Release notes"));
    // the window stays open, like after a comment, with the post in the feed
    assert_eq!(h.app.open_task, Some(id), "sending a post keeps the window");
    assert!(h.has("Comment box"));
    assert!(h.has("Release notes"));
    // search narrows the comments
    h.click("Search comments button");
    h.type_text("release");
    assert!(h.has("Release notes"));
    assert!(
        !h.has("@Alex Kim please check\u{1F44D}"),
        "the other comment is hidden"
    );
}

#[test]
fn open_toolbar_search_does_not_steal_the_comment_box() {
    let mut h = Ui1::new();
    h.click("Search tasks");
    assert!(h.app.show_search);
    h.click_left("Task Write copy for landing page", 120.0);
    let id = h.app.open_task.expect("task window opens");
    h.click("Comment box");
    h.type_text("zzleak");
    h.settle();
    assert_eq!(
        h.app.comment.text, "zzleak",
        "typing lands in the comment box"
    );
    assert!(h.app.search.is_empty(), "the toolbar search stays empty");
    h.key(egui::Key::Escape);
    h.key(egui::Key::Escape);
    assert!(h.app.open_task.is_none() || h.app.open_task == Some(id));
    assert!(
        h.app.search.is_empty(),
        "the list is not filtered by the comment text"
    );
}

#[test]
fn emptying_a_comment_and_saving_deletes_it() {
    let mut h = Ui1::new();
    let id = h.open_clean_task();
    h.click("Comment box");
    h.type_text("typo");
    h.cmd_enter();
    assert_eq!(h.comments(id).len(), 1);
    h.click("Comment actions");
    h.click("Edit");
    for _ in 0.."typo".len() {
        h.key(egui::Key::Backspace);
    }
    assert!(h.has("Delete comment"), "Save turns into Delete");
    h.click("Delete comment");
    assert_eq!(h.comments(id).len(), 1, "the first click only asks");
    h.click("Click again to delete");
    assert!(
        h.comments(id).is_empty(),
        "the emptied comment is gone, not left as it was"
    );
}

#[test]
fn comment_send_with_cmd_enter_then_react_edit_reply_delete() {
    let mut h = Ui1::new();
    let id = h.open_clean_task();
    h.click("Comment box");
    h.type_text("First thoughts");
    h.cmd_enter();
    let c = h.comments(id);
    assert_eq!(c.len(), 1, "Cmd+Enter sends");
    assert_eq!(c[0].text, "First thoughts");
    assert_ne!(c[0].id, 0);
    assert!(h.app.comment.text.is_empty());
    // react
    h.click("Add reaction");
    h.click("\u{1F44D}");
    assert_eq!(h.comments(id)[0].reactions[0].users, vec![1]);
    // the reaction chip takes it back
    h.click("\u{1F44D} 1");
    assert!(h.comments(id)[0].reactions.is_empty());
    // edit my comment
    h.click("Comment actions");
    h.click("Edit");
    h.type_text(" (more)");
    h.click("Save comment");
    let c = h.comments(id);
    assert_eq!(c[0].text, "First thoughts (more)");
    assert!(c[0].edited.is_some());
    assert!(h.has("(edited)"));
    // reply
    h.click("Comment actions");
    h.click("Reply");
    h.type_text("A reply");
    h.click("Send reply");
    let c = h.comments(id);
    assert_eq!(c.len(), 2);
    assert_eq!(c[1].parent, Some(c[0].id));
    assert!(h.has("A reply"));
    // deleting the comment takes its replies with it
    h.click_side("Comment actions", false);
    h.click("Delete comment");
    assert!(h.comments(id).is_empty());
}

#[test]
fn enter_sends_a_comment_and_shift_enter_breaks_the_line() {
    let mut h = Ui1::new();
    let id = h.open_clean_task();
    h.click("Comment box");
    h.type_text("Line one");
    h.key_with(egui::Key::Enter, egui::Modifiers::SHIFT);
    h.type_text("Line two");
    assert!(h.comments(id).is_empty(), "Shift+Enter does not send");
    h.key(egui::Key::Enter);
    let c = h.comments(id);
    assert_eq!(c.len(), 1, "Enter sends");
    assert_eq!(c[0].text, "Line one\nLine two");
    assert!(h.app.comment.text.is_empty(), "no stray line break is left");
    // the reply box sends on Enter too
    h.click("Comment actions");
    h.click("Reply");
    h.type_text("A reply");
    h.key(egui::Key::Enter);
    let c = h.comments(id);
    assert_eq!(c.len(), 2);
    assert_eq!(c[1].text, "A reply");
    // and editing saves on Enter
    h.click_side("Comment actions", false);
    h.click("Edit");
    h.type_text(" more");
    h.key(egui::Key::Enter);
    assert_eq!(h.comments(id)[0].text, "Line one\nLine two more");
    // a post is longer writing: Enter is a new line there, Cmd+Enter posts
    h.click("Post");
    h.click("Comment box");
    h.type_text("Para one");
    h.key(egui::Key::Enter);
    h.type_text("Para two");
    assert_eq!(h.comments(id).len(), 2, "Enter doesn't send a post");
    h.key_with(egui::Key::Enter, egui::Modifiers::COMMAND);
    let c = h.comments(id);
    assert_eq!(c.len(), 3, "Cmd+Enter posts");
    assert_eq!(c[2].text, "Para one\nPara two");
}

#[test]
fn comment_assign_and_resolve_shows_in_assigned_comments() {
    let mut h = Ui1::new();
    let id = h.open_clean_task();
    h.click("Comment box");
    h.type_text("Please review");
    h.click("Send Comment");
    h.click("Comment actions");
    h.click("Assign comment");
    h.click("Me");
    let c = h.comments(id);
    assert_eq!(c[0].assignee, Some(1));
    assert!(h.has("Assigned to Me"));
    // it is on the Assigned Comments page until resolved there
    h.app.open_task = None;
    h.app.loc = Location::Assigned;
    h.settle();
    assert!(h.has("Resolve comment on Write copy for landing page"));
    h.click("Resolve comment on Write copy for landing page");
    assert!(h.comments(id)[0].resolved);
    assert!(h.app.open_task.is_none(), "ticking does not open the task");
    assert!(
        !h.has("Resolve comment on Write copy for landing page"),
        "resolved comments drop out"
    );
    // and it can be reopened from the task
    h.app.apply(Action::Open(id));
    h.settle();
    h.click("Reopen comment");
    assert!(!h.comments(id)[0].resolved);
}

#[test]
fn comment_checklist_ticks_and_links_open() {
    let mut h = Ui1::new();
    let id = h.open_clean_task();
    let other = h
        .app
        .data
        .tasks
        .iter()
        .find(|t| t.id != id && t.parent.is_none())
        .unwrap()
        .id;
    let other_name = h.app.task(other).unwrap().name.clone();
    let link = format!("workboard://task/{}", other);
    {
        let t = h.app.data.tasks.iter_mut().find(|t| t.id == id).unwrap();
        t.activity.push(Activity {
            ts: now_ts(),
            author: 2,
            text: format!("To do:\n\u{2610} buy milk\nsee {}", link),
            comment: true,
            id: 77_001,
            ..Default::default()
        });
    }
    h.settle();
    h.click("Tick buy milk");
    assert!(h.comments(id)[0].text.contains("\u{2611} buy milk"));
    assert!(h.comments(id)[0].edited.is_none(), "ticking is no edit");
    // the link shows the task's name, not its address
    assert!(!h.has(&link));
    h.click(&other_name);
    assert_eq!(h.app.open_task, Some(other));
}

#[test]
fn typing_at_opens_the_people_list() {
    let mut h = Ui1::new();
    h.open_clean_task();
    h.click("Comment box");
    h.type_text("hey @");
    h.settle();
    assert!(
        h.ctx.memory(|m| m.any_popup_open()),
        "the people list opens"
    );
    let alex = h.tree.iter().filter(|(n, _)| n == "Alex Kim").count();
    h.type_text("Sa");
    h.settle();
    assert!(
        h.ctx.memory(|m| m.any_popup_open()),
        "still open while typing a name"
    );
    let alex_after = h.tree.iter().filter(|(n, _)| n == "Alex Kim").count();
    assert!(
        h.has("Sam Lee") && alex_after < alex,
        "narrowed by what is typed"
    );
    // (the sidebar has a "Sam Lee" too, below the window)
    let pick = h
        .tree
        .iter()
        .find(|(n, r)| n == "Sam Lee" && r.center().y < 900.0)
        .map(|(_, r)| r.center())
        .unwrap();
    h.click_at(pick);
    assert_eq!(h.app.comment.text, "hey @Sam Lee ");
}

#[test]
fn mentions_stand_out_and_comments_only_hides_activity() {
    let mut h = Ui1::new();
    let id = h.open_clean_task();
    {
        let t = h.app.data.tasks.iter_mut().find(|t| t.id == id).unwrap();
        t.activity.push(Activity {
            ts: now_ts(),
            author: 1,
            text: "ping @Alex Kim now".into(),
            comment: true,
            id: 77_002,
            ..Default::default()
        });
    }
    h.settle();
    // the mention is its own piece of text
    assert!(h.has("@Alex Kim"));
    let line = h
        .app
        .task(id)
        .unwrap()
        .activity
        .iter()
        .find(|a| !a.comment)
        .map(|a| a.text.clone())
        .unwrap();
    let shown = format!("\u{2022} Me {}", line);
    assert!(h.has(&shown), "activity lines show by default");
    h.click("Comments only");
    assert!(!h.has(&shown), "hidden by Comments only");
    assert!(h.has("@Alex Kim"));
}

#[test]
fn mention_picked_from_the_list_keeps_that_person_when_names_are_shared() {
    let mut h = Ui1::new();
    h.app.data.members.push(Member {
        id: 9,
        name: "Alex Kim".into(),
        color: [1, 2, 3],
        ..Default::default()
    });
    h.click_left("Task Write copy for landing page", 120.0);
    let id = h.app.open_task.unwrap();
    h.app
        .data
        .tasks
        .iter_mut()
        .find(|t| t.id == id)
        .unwrap()
        .activity
        .retain(|a| !a.comment);
    h.settle();
    h.click("@  Mention a teammate");
    // the second "Alex Kim" in the list (the one just added) is the lower row
    // (the list's rows are 200 points wide)
    let rows: Vec<Pos2> = h
        .tree
        .iter()
        .filter(|(n, r)| n == "Alex Kim" && r.width() == 200.0)
        .map(|(_, r)| r.center())
        .collect();
    assert!(rows.len() >= 2, "both people are in the list: {:?}", rows);
    let lowest = rows
        .iter()
        .copied()
        .fold(rows[0], |a, b| if b.y > a.y { b } else { a });
    h.click_at(lowest);
    assert_eq!(h.app.comment.text, "@Alex Kim ");
    h.type_text("this one");
    h.click("Send Comment");
    let c = h
        .app
        .task(id)
        .unwrap()
        .activity
        .iter()
        .rev()
        .find(|a| a.comment)
        .unwrap()
        .clone();
    assert_eq!(c.text, "@Alex Kim this one");
    assert_eq!(
        c.mentions,
        vec![9],
        "only the person picked, not both Alex Kims"
    );
}

#[test]
fn comment_links_to_private_or_archived_places_do_not_open() {
    let mut h = Ui1::new();
    let id = h.open_clean_task();
    let me = h.app.data.me;
    let task_list = h
        .app
        .data
        .tasks
        .iter()
        .find(|t| t.id == id)
        .unwrap()
        .list_id;
    // a list in another space, made someone else's Personal space
    let (sid, lid) = h
        .app
        .data
        .spaces
        .iter()
        .filter(|s| s.lists.iter().all(|l| l.id != task_list))
        .find_map(|s| s.lists.first().map(|l| (s.id, l.id)))
        .unwrap();
    h.app
        .data
        .spaces
        .iter_mut()
        .find(|s| s.id == sid)
        .unwrap()
        .private_owner = Some(me + 100);
    let link = format!("workboard://list/{}", lid);
    let folder_link = "workboard://folder/987654".to_string();
    {
        let t = h.app.data.tasks.iter_mut().find(|t| t.id == id).unwrap();
        t.activity.push(Activity {
            ts: now_ts(),
            author: 2,
            text: format!("see {}\nand {}", link, folder_link),
            comment: true,
            id: 77_002,
            ..Default::default()
        });
    }
    h.settle();
    let loc = h.app.loc;
    h.click(&link);
    assert_eq!(h.app.open_task, Some(id), "the task stays open");
    assert_eq!(h.app.loc, loc);
    assert!(h
        .app
        .toast
        .as_ref()
        .is_some_and(|(t, _)| t.contains("archived or private")));
    // a folder link is a link too, and one this workspace doesn't have says so
    h.app.toast = None;
    h.click(&folder_link);
    assert!(h
        .app
        .toast
        .as_ref()
        .is_some_and(|(t, _)| t.contains("can't be opened")));
    // my own Personal space opens like a link in chat: task window closed
    h.app
        .data
        .spaces
        .iter_mut()
        .find(|s| s.id == sid)
        .unwrap()
        .private_owner = Some(me);
    h.settle();
    let list_name = h.app.data.list_name(lid);
    assert!(!h.has(&link), "a place I can go to shows its name");
    let at = comment_link(&h, &list_name);
    h.click_at(at);
    assert_eq!(h.app.open_task, None);
    assert_eq!(h.app.loc, Location::List(lid));
}

#[test]
fn comment_menu_at_the_right_edge_hangs_from_its_button() {
    // the comment's "..." sits at the right edge of the task panel. Its
    // menu used to open far left of it, leaving room for the "Assign
    // comment" submenu on the right; now it lines up with the button and
    // the submenu opens to the left
    let mut h = Ui1::new();
    h.open_clean_task();
    h.click("Comment box");
    h.type_text("Please review");
    h.click("Send Comment");
    let dots = h.rect("Comment actions");
    assert!(
        dots.right() > h.size.x - 240.0,
        "the button is near the right edge: {:?}",
        dots
    );
    h.click("Comment actions");
    let row = h.rect("Assign comment");
    assert!(
        (row.right() - dots.right()).abs() <= 16.0,
        "the menu's right edge is at the button's: menu row {:?}, button {:?}",
        row,
        dots
    );
    assert!(row.top() > dots.bottom(), "the menu opens below the button");
    h.hover(row.center());
    h.settle();
    let me = h.rect("Me");
    assert!(
        me.right() <= row.left(),
        "the submenu opens to the left: {:?} vs {:?}",
        me,
        row
    );
    assert!(
        me.left() >= 0.0,
        "the submenu stays in the window: {:?}",
        me
    );
    h.click("Me");
    assert!(h.has("Assigned to Me"), "the left submenu still works");
}

#[test]
fn history_lines_show_before_the_first_comment() {
    let mut h = Ui1::new();
    let id = h.open_clean_task();
    let me = h.app.data.me;
    let task = h.app.data.tasks.iter_mut().find(|t| t.id == id).unwrap();
    task.activity.push(Activity {
        ts: 1,
        author: me,
        text: "set priority to Urgent".into(),
        ..Default::default()
    });
    h.settle();
    assert!(
        h.texts()
            .iter()
            .any(|x| x.contains("set priority to Urgent")),
        "a change shows in the feed without a comment"
    );
    // the invitation to comment is still there under it
    assert!(!h.painted_text("Send the first comment").is_empty());
    assert!(h.has("@  Mention a teammate"));
}

/// Where `name` is drawn in the task window's comments (the same name can
/// be in the sidebar or the list behind the window): the one in the column
/// of the comment box, above it.
fn comment_link(h: &Ui1, name: &str) -> Pos2 {
    let bx = h.rect("Comment box");
    h.tree
        .iter()
        .filter(|(n, r)| n == name && bx.x_range().contains(r.center().x) && r.bottom() < bx.top())
        .map(|(_, r)| r.center())
        .last()
        .unwrap_or_else(|| panic!("{:?} is not in the comments", name))
}

/// The doc list's row named `name`: the one nearest the "Link a doc"
/// button it opens from.
fn doc_row(h: &Ui1, name: &str) -> Pos2 {
    let b = h.rect("Link a doc").center();
    h.tree
        .iter()
        .filter(|(n, _)| n == name)
        .map(|(_, r)| r.center())
        .min_by(|a, c| a.distance(b).total_cmp(&c.distance(b)))
        .unwrap_or_else(|| panic!("no row {:?}", name))
}

/// "[[" in the comment box lists the docs, narrowed by what is typed after
/// it; the doc picked goes in as its link, and the sent comment shows the
/// doc's title, which opens the doc.
#[test]
fn typing_two_brackets_links_a_doc_that_shows_by_its_title() {
    let mut h = Ui1::new();
    let id = h.open_clean_task();
    let doc = h
        .app
        .data
        .docs
        .iter()
        .find(|d| d.title == "Project brief")
        .unwrap()
        .id;
    let link = format!("workboard://doc/{}", doc);
    h.click("Comment box");
    h.type_text("see [[");
    h.settle();
    assert!(h.ctx.memory(|m| m.any_popup_open()), "the doc list opens");
    h.type_text("zzz");
    h.settle();
    assert!(h.has("No docs by that name"), "narrowed by what is typed");
    for _ in 0..3 {
        h.key(egui::Key::Backspace);
    }
    h.type_text("BRIEF");
    h.settle();
    h.click_at(doc_row(&h, "Project brief"));
    assert_eq!(h.app.comment.text, format!("see {} ", link));
    h.click("Send Comment");
    assert_eq!(h.comments(id).last().unwrap().text, format!("see {}", link));
    assert!(
        !h.has(&link),
        "the comment shows the title, not the address"
    );
    let at = comment_link(&h, "Project brief");
    h.click_at(at);
    assert_eq!(h.app.section, Section::Docs);
    assert_eq!(h.app.doc_open, Some(doc));
}

/// The doc button under the comment box does what typing "[[" does.
#[test]
fn the_doc_button_opens_the_doc_list() {
    let mut h = Ui1::new();
    h.open_clean_task();
    h.click("Comment box");
    h.type_text("notes");
    h.click("Link a doc");
    assert_eq!(h.app.comment.text, "notes [[");
    assert!(h.ctx.memory(|m| m.any_popup_open()));
    h.click_at(doc_row(&h, "Project brief"));
    let doc = h
        .app
        .data
        .docs
        .iter()
        .find(|d| d.title == "Project brief")
        .unwrap()
        .id;
    assert_eq!(
        h.app.comment.text,
        format!("notes workboard://doc/{} ", doc)
    );
}

/// A link to a doc I can't see (someone else's Private doc) keeps showing
/// its address, so the title doesn't leak.
#[test]
fn a_link_to_a_private_doc_shows_no_title() {
    let mut h = Ui1::new();
    let id = h.open_clean_task();
    let me = h.app.data.me;
    let d = h
        .app
        .data
        .docs
        .iter_mut()
        .find(|d| d.title == "Project brief")
        .unwrap();
    d.private = true;
    d.owner = me + 100;
    let link = format!("workboard://doc/{}", d.id);
    let t = h.app.data.tasks.iter_mut().find(|t| t.id == id).unwrap();
    t.activity.push(Activity {
        ts: now_ts(),
        author: 2,
        text: format!("see {}", link),
        comment: true,
        id: 77_003,
        ..Default::default()
    });
    h.settle();
    assert!(h.has(&link));
    assert!(!h.tree.iter().any(|(n, _)| n == "Project brief"));
}

/// A task with a long history lays out only the comments in sight, and a
/// comment changed meanwhile shows as it is once scrolled to.
#[test]
fn a_long_comment_feed_draws_only_what_is_in_sight() {
    let mut h = Ui1::new();
    h.click_left("Task Write copy for landing page", 120.0);
    let id = h.app.open_task.unwrap();
    let me = h.app.data.me;
    let t = h.app.data.tasks.iter_mut().find(|t| t.id == id).unwrap();
    t.activity.retain(|a| !a.comment);
    for i in 0..30 {
        t.activity.push(Activity {
            ts: now_ts() - 600 + i,
            author: me,
            text: format!("comment number {}", i),
            comment: true,
            id: 77_000 + i as u64,
            ..Default::default()
        });
    }
    h.app.dirty = true;
    h.settle();
    // down at the newest; the oldest is named but not laid out
    assert!(!h.painted_text("comment number 29").is_empty());
    assert!(h.painted_text("comment number 0").is_empty());
    assert!(h.has("comment number 0"), "still found by its text");
    // changed out of sight, then scrolled to
    let t = h.app.data.tasks.iter_mut().find(|t| t.id == id).unwrap();
    let c = t.activity.iter_mut().find(|a| a.id == 77_000).unwrap();
    c.text = "comment number 0, changed".into();
    h.app.dirty = true;
    h.settle();
    h.scroll_into_view("comment number 0, changed");
    assert!(!h.painted_text("comment number 0, changed").is_empty());
    // a new one comes at the bottom
    h.click("Comment box");
    h.type_text("the newest one");
    h.click("Send Comment");
    h.settle();
    // (down the feed with the wheel: the comment box covers its bottom)
    let (over, _) = h.painted_text("comment number 0, changed")[0];
    for _ in 0..20 {
        h.frame(vec![egui::Event::PointerMoved(over.center())]);
        h.frame(vec![egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, -400.0),
            modifiers: Default::default(),
        }]);
        h.settle();
    }
    assert!(!h.painted_text("the newest one").is_empty());
}
