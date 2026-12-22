// Click-through tests for making a new workspace and deleting one.

use super::*;

#[test]
fn new_workspace_on_this_computer_is_a_name_and_apps() {
    let _home = own_home("wizard");
    let mut h = Ui1::new();
    let before = h.app.ws_file.clone();
    h.click("Workspace menu");
    h.click("Create Workspace");
    assert!(matches!(
        h.app.modal,
        Some(Modal::NewWorkspace { step: 0, .. })
    ));
    assert!(h.has("Step 1 of 2"));
    // step 1: the name
    h.type_text("Side Biz");
    h.click("Next");
    assert!(h.has("Step 2 of 2"));
    // step 2: the apps on the left bar, the default ones already chosen
    h.click("Chat");
    h.click("AI");
    // nobody to invite to a workspace only here: no invite step, one button
    assert!(!h.has("Invite people to your workspace"));
    assert!(!h.has("Skip for now"));
    assert!(!h.has("Next"));
    h.click("Create");
    h.settle();
    assert!(h.app.modal.is_none(), "the dialog closes when it's made");
    assert_ne!(h.app.ws_file, before, "the new workspace is open");
    assert_eq!(h.app.data.workspace, "Side Biz");
    assert_eq!(
        h.app.data.extra.rail_items,
        vec!["Planner", "Teams", "Chat"],
        "the chosen apps, in the bar's order"
    );
    assert_eq!(h.app.data.members.len(), 1, "only me in the new one");
    let me = h.app.data.member(h.app.data.me).unwrap();
    assert_eq!(me.role, MemberRole::Owner);
    // the workspace menu lists both
    let list = Data::workspaces();
    assert!(list.iter().any(|w| w.file == before));
    assert!(list
        .iter()
        .any(|w| w.name == "Side Biz" && w.file == h.app.ws_file));
}

#[test]
fn new_workspace_needs_a_name_and_goes_back() {
    let _home = own_home("wizard-skip");
    let mut h = Ui1::new();
    let members_before = h.app.data.members.len();
    h.click("Workspace menu");
    h.click("Create Workspace");
    // no name yet: Next does nothing
    h.click("Next");
    assert!(matches!(
        h.app.modal,
        Some(Modal::NewWorkspace { step: 0, .. })
    ));
    h.type_text("Acme");
    // Enter in the name moves on, like Next
    h.key(egui::Key::Enter);
    assert!(matches!(
        h.app.modal,
        Some(Modal::NewWorkspace { step: 1, .. })
    ));
    // back a step: what was typed is still there
    h.click("Back");
    match &h.app.modal {
        Some(Modal::NewWorkspace { step, name, .. }) => {
            assert_eq!(*step, 0);
            assert_eq!(name, "Acme");
        }
        _ => panic!("the dialog is still open"),
    }
    h.click("Next");
    h.click("Create");
    h.settle();
    assert!(h.app.modal.is_none());
    assert_eq!(h.app.data.workspace, "Acme");
    assert_eq!(h.app.data.members.len(), 1, "only me in the new one");
    assert!(members_before > 1, "the seed had others");
    assert_eq!(
        h.app.data.extra.rail_items,
        Extra::default().rail_items,
        "untouched apps stay the default"
    );
}

#[test]
fn a_new_workspace_can_go_on_the_team_server_or_stay_here() {
    let _home = own_home("wizard-server");
    let mut h = Ui1::new();
    // this workspace is on a team server, signed in with an account (a
    // device of its own: a test that stops sharing as "dev1" forgets that
    // token while this one runs)
    h.app.data.extra.shared = Some(crate::sync::SharedCfg {
        folder: String::new(),
        device: "dev-wizard".into(),
        tag: 1,
        server: Some("127.0.0.1:1".into()),
    });
    h.app.sync_rt.account = Some("me@team.io".into());
    h.app.sync_rt.role = Some(wb_net::Role::Owner);
    together::save_token("127.0.0.1:1", "dev-wizard", "tok");
    let before = h.app.ws_file.clone();

    // on the server is the choice it starts with
    h.click("Workspace menu");
    h.click("Create Workspace");
    assert!(h.has("On the team server (127.0.0.1:1)"));
    assert!(h.has("On this computer only"));
    assert!(matches!(
        h.app.modal,
        Some(Modal::NewWorkspace {
            on_server: true,
            ..
        })
    ));
    h.type_text("Side Biz");
    h.click("Next");
    h.click("Next");
    assert!(h.has("The server emails each of them an invite code once the workspace is up."));
    h.type_text("helper@team.io");
    h.click("Create and invite");
    h.settle();
    assert!(h.app.modal.is_none());
    assert!(
        h.app.making_ws.is_some(),
        "asked the server to make it; it opens when the server answers"
    );
    assert_eq!(h.app.ws_file, before, "nothing opens before that");
    h.app.making_ws = None;

    // or only on this computer, as before
    h.click("Workspace menu");
    h.click("Create Workspace");
    h.click("On this computer only");
    assert!(matches!(
        h.app.modal,
        Some(Modal::NewWorkspace {
            on_server: false,
            ..
        })
    ));
    h.type_text("Notes");
    h.click("Next");
    assert!(h.has("Step 2 of 2"), "no invite step when it stays here");
    assert!(!h.has("Invite people to your workspace"));
    h.click("Create");
    h.settle();
    assert!(h.app.making_ws.is_none());
    assert_ne!(h.app.ws_file, before);
    assert_eq!(h.app.data.workspace, "Notes");
    assert!(h.app.data.extra.shared.is_none());
}

#[test]
fn only_the_first_workspaces_owner_or_admins_get_the_server_choice() {
    let _home = own_home("wizard-member");
    let mut h = Ui1::new();
    h.app.data.extra.shared = Some(crate::sync::SharedCfg {
        folder: String::new(),
        device: "dev1".into(),
        tag: 1,
        server: Some("127.0.0.1:1".into()),
    });
    h.app.sync_rt.account = Some("me@team.io".into());
    // a plain member makes it on this computer, as the server would refuse
    h.app.sync_rt.role = Some(wb_net::Role::Member);
    h.click("Workspace menu");
    h.click("Create Workspace");
    assert!(!h.has("On the team server (127.0.0.1:1)") && !h.has("Where"));
    h.key(egui::Key::Escape);
    // so does the owner of another workspace on that server
    h.app.data.extra.shared.as_mut().unwrap().server = Some("127.0.0.1:1/w/abc".into());
    h.app.sync_rt.role = Some(wb_net::Role::Owner);
    h.click("Workspace menu");
    h.click("Create Workspace");
    assert!(!h.has("Where"));
    h.key(egui::Key::Escape);
    // an admin of the first workspace has it
    h.app.data.extra.shared.as_mut().unwrap().server = Some("127.0.0.1:1".into());
    h.app.sync_rt.role = Some(wb_net::Role::Admin);
    h.click("Workspace menu");
    h.click("Create Workspace");
    assert!(h.has("On the team server (127.0.0.1:1)"));
}

#[test]
fn a_workspace_on_this_computer_only_has_no_server_choice() {
    let _home = own_home("wizard-local");
    let mut h = Ui1::new();
    h.click("Workspace menu");
    h.click("Create Workspace");
    assert!(!h.has("On this computer only"));
    assert!(!h.has("Where"));
}

#[test]
fn a_workspace_on_this_computer_is_deleted_after_typing_its_name() {
    let mut h = Ui1::new();
    let name = h.app.data.workspace.clone();
    let first_task = h.app.data.tasks[0].name.clone();
    h.app.open_settings("General");
    h.frame(vec![]);
    assert!(h.has("Everything in it is deleted from this computer."));
    h.click("Delete workspace...");
    assert!(matches!(h.app.modal, Some(Modal::DeleteWorkspace { .. })));
    assert!(h.has(&format!("Delete {}?", name)));
    // not before the name is typed
    h.click("Delete");
    assert!(matches!(h.app.modal, Some(Modal::DeleteWorkspace { .. })));
    assert!(h.app.data.tasks.iter().any(|t| t.name == first_task));
    h.click("Cancel");
    assert!(h.app.modal.is_none());
    assert!(h.app.data.tasks.iter().any(|t| t.name == first_task));

    h.app.open_settings("General");
    h.frame(vec![]);
    h.click("Delete workspace...");
    h.click("Workspace name to delete");
    h.type_text("not it");
    h.click("Delete");
    assert!(matches!(h.app.modal, Some(Modal::DeleteWorkspace { .. })));
    h.app.modal = Some(Modal::DeleteWorkspace {
        typed: String::new(),
    });
    h.frame(vec![]);
    h.click("Workspace name to delete");
    h.type_text(&name);
    h.click("Delete");
    assert!(
        !h.app.data.tasks.iter().any(|t| t.name == first_task),
        "its tasks are gone"
    );
    assert_eq!(
        h.app.toast.as_ref().map(|t| t.0.clone()),
        Some(format!("Deleted {}", name))
    );
    // nothing left on this computer: the start screen, as on a first start
    assert!(h.app.login.is_some() && h.app.data.extra.welcome);
    assert!(h.app.modal.is_none());
}

#[test]
fn only_an_owner_deletes_a_team_server_workspace_and_never_the_first() {
    let mut h = Ui1::new();
    let shared = |server: &str| {
        Some(crate::sync::SharedCfg {
            folder: String::new(),
            device: "dev-del".into(),
            tag: 5,
            server: Some(server.into()),
        })
    };
    // an admin: no General (name, colour, deleting), and nothing said about it
    h.app.data.extra.shared = shared("127.0.0.1:1/w/abc");
    h.app.sync_rt.net_status = Some(wb_net::Status::Connected);
    h.app.sync_rt.role = Some(wb_net::Role::Admin);
    h.app.open_settings("General");
    h.frame(vec![]);
    assert!(!h.has("Workspace name"));
    assert!(!h.has("Delete workspace...") && !h.has("Delete workspace"));

    // the owner, signed in
    h.app.sync_rt.role = Some(wb_net::Role::Owner);
    h.app.open_settings("General");
    h.frame(vec![]);
    assert!(h.has("Workspace name"));
    assert!(h.has("It is deleted from the team server for everyone."));
    h.click("Delete workspace...");
    assert!(h.has("It is deleted from the team server for everyone: their apps lose it too. The server keeps a copy for 30 days, which whoever runs the server can bring back."));
    h.click("Cancel");

    // not signed in yet: who they are isn't known
    h.app.sync_rt.role = None;
    h.app.open_settings("General");
    h.frame(vec![]);
    assert!(h.has("Connect to the team server to delete this workspace."));
    assert!(!h.has("Delete workspace..."));

    // the server's first workspace stays
    h.app.data.extra.shared = shared("127.0.0.1:1");
    h.app.sync_rt.role = Some(wb_net::Role::Owner);
    h.frame(vec![]);
    assert!(h.has("This is the team server's first workspace. It can't be deleted."));
    assert!(!h.has("Delete workspace..."));

    // in a shared folder: this computer's copy
    h.app.data.extra.shared = Some(crate::sync::SharedCfg {
        folder: "/tmp/nowhere".into(),
        device: "dev-del".into(),
        tag: 5,
        server: None,
    });
    h.frame(vec![]);
    assert!(h.has(
        "This computer's copy is deleted. The shared folder and your teammates' copies stay."
    ));
}

#[test]
fn a_workspace_deleted_on_the_server_says_so_and_comes_off_this_computer() {
    let mut h = Ui1::new();
    h.app.data.extra.shared = Some(crate::sync::SharedCfg {
        folder: String::new(),
        device: "dev-gone".into(),
        tag: 5,
        server: Some("127.0.0.1:1/w/abc".into()),
    });
    together::save_token("127.0.0.1:1/w/abc", "dev-gone", "token-1");
    let team_task = h.app.data.tasks[0].name.clone();
    h.app.sync_rt.net_status = Some(wb_net::Status::Gone(wb_net::WORKSPACE_GONE.into()));
    h.app.modal = Some(h.app.together_modal());
    h.frame(vec![]);
    h.frame(vec![]);
    let gone = wb_net::Status::Gone(wb_net::WORKSPACE_GONE.into());
    assert_eq!(
        together::net_status_text(true, Some(&gone), 0),
        "Deleted from the server"
    );
    assert!(h.has(wb_net::WORKSPACE_GONE));
    assert!(!h.has("Sign in"), "signing in again wouldn't help");
    h.click("Remove from this computer");
    assert!(h.app.data.extra.shared.is_none());
    assert!(!h.app.data.tasks.iter().any(|t| t.name == team_task));
    assert!(together::load_token("127.0.0.1:1/w/abc", "dev-gone").is_none());
    assert!(h.app.modal.is_none());
    assert!(h
        .app
        .toast
        .as_ref()
        .is_some_and(|t| t.0.starts_with("Removed ")));
}

/// This workspace (data.json), "Side Biz" and "Third" on this computer, in
/// the switch menu's order: the files of the other two.
fn three_workspaces(h: &mut Ui1) -> (String, String) {
    h.app.data.save();
    let owner = h.app.data.member(h.app.data.me).cloned().unwrap();
    let side = format!("workspace-side-{:x}.json", crate::sync::random_u64());
    let third = format!("workspace-third-{:x}.json", crate::sync::random_u64());
    Data::blank("Side Biz", owner.clone()).save_file(&side);
    Data::blank("Third", owner).save_file(&third);
    Data::save_workspaces(&[
        WsEntry {
            name: "My Workspace".into(),
            file: "data.json".into(),
        },
        WsEntry {
            name: "Side Biz".into(),
            file: side.clone(),
        },
        WsEntry {
            name: "Third".into(),
            file: third.clone(),
        },
    ]);
    (side, third)
}

/// The key held with 1..9 to open a workspace, as the system sends it.
fn workspace_mods() -> egui::Modifiers {
    if cfg!(target_os = "macos") {
        egui::Modifiers {
            command: true,
            mac_cmd: true,
            ..Default::default()
        }
    } else {
        egui::Modifiers {
            alt: true,
            ..Default::default()
        }
    }
}

#[test]
fn the_workspace_button_counts_what_came_in_for_me_in_the_others() {
    let _home = own_home("ws-unread");
    let mut h = Ui1::new();
    let (side, third) = three_workspaces(&mut h);
    let ours = h.app.data.workspace.clone();
    h.settle();
    assert_eq!(red_badge_in(&h, "Workspace menu"), None, "nothing came in");
    // three notes from Side Biz and one from Third (as their watchers hear them)
    let pill = h.rect("Workspace menu");
    let planner = h.rect("Planner shortcut");
    h.app.watch_rt.unread.insert(side.clone(), 3);
    h.app.watch_rt.unread.insert(third.clone(), 1);
    h.settle();
    assert_eq!(red_badge_in(&h, "Workspace menu"), Some("4".into()));
    // on the corner: nothing moves when the number comes or goes
    assert_eq!(h.rect("Workspace menu"), pill);
    assert_eq!(h.rect("Planner shortcut"), planner);
    let (name, _) = h.painted_text(&ours)[0];
    assert!(pill.contains_rect(name));
    // the menu shows each workspace's own, and the key that opens it
    h.click("Workspace menu");
    assert_eq!(red_badge_in(&h, "Side Biz"), Some("3".into()));
    assert_eq!(red_badge_in(&h, "Third"), Some("1".into()));
    let m = crate::os::workspace_mod_symbol();
    let key = |n: usize| crate::os::keys(&format!("{}{}", m, n));
    assert!(
        h.texts()
            .iter()
            .any(|t| t.ends_with(&key(2)) && t.contains("This computer")),
        "Side Biz is the second: {:?}",
        h.texts()
    );
    assert!(h.texts().iter().any(|t| t.ends_with(&key(3))));
    // paused notifications: the red numbers stay, as on the rail
    h.key(egui::Key::Escape);
    let before = red_badge_in(&h, "Workspace menu");
    h.app.data.extra.muted_until = now_ts() + 3600;
    h.settle();
    assert_eq!(red_badge_in(&h, "Workspace menu"), before, "while muted");
    h.app.data.extra.muted_until = 0;
    // opening Side Biz: it has nothing waiting any more, Third still does
    h.click("Workspace menu");
    h.click("Side Biz");
    h.settle();
    assert_eq!(h.app.ws_file, side);
    assert_eq!(h.app.ws_unread(&side), 0);
    assert!(!h.app.watch_rt.unread.contains_key(&side));
    assert_eq!(red_badge_in(&h, "Workspace menu"), Some("1".into()));
}

#[test]
fn the_workspace_key_with_a_number_opens_that_workspace() {
    let _home = own_home("ws-keys");
    let mut h = Ui1::new();
    let (side, third) = three_workspaces(&mut h);
    assert_eq!(h.app.ws_file, "data.json");
    h.key_with(egui::Key::Num2, workspace_mods());
    assert_eq!(h.app.ws_file, side, "the second in the menu");
    assert_eq!(h.app.data.workspace, "Side Biz");
    h.key_with(egui::Key::Num3, workspace_mods());
    assert_eq!(h.app.ws_file, third);
    // the open one, or one past the last: nothing happens
    h.key_with(egui::Key::Num3, workspace_mods());
    h.key_with(egui::Key::Num9, workspace_mods());
    assert_eq!(h.app.ws_file, third);
    h.key_with(egui::Key::Num1, workspace_mods());
    assert_eq!(h.app.ws_file, "data.json");
    // not over a dialog
    h.app.modal = Some(Modal::Shortcuts);
    h.settle();
    h.key_with(egui::Key::Num2, workspace_mods());
    assert_eq!(h.app.ws_file, "data.json", "not over a dialog");
    // the shortcuts list names it
    let m = crate::os::workspace_mod_symbol();
    let keys = crate::os::keys(&format!("{}1 \u{2013} {}9", m, m));
    assert!(h.has(&keys), "{:?}", h.texts());
    assert!(h.has("Switch workspace"));
    h.app.modal = None;
    h.settle();
    // Ctrl+2 still opens the left bar's second item, not a workspace
    if cfg!(target_os = "macos") {
        let ctrl = egui::Modifiers {
            ctrl: true,
            ..Default::default()
        };
        h.key_with(egui::Key::Num2, ctrl);
        assert_eq!(h.app.ws_file, "data.json");
    }
}

#[test]
fn an_open_task_keeps_cmd_numbers_for_its_priority() {
    let _home = own_home("ws-keys-task");
    let mut h = Ui1::new();
    three_workspaces(&mut h);
    let id = h.open_clean_task();
    h.key_with(egui::Key::Num2, workspace_mods());
    assert_eq!(h.app.ws_file, "data.json", "the task stays open");
    assert_eq!(h.app.open_task, Some(id));
    if cfg!(target_os = "macos") {
        assert_eq!(h.app.task(id).unwrap().priority, 2, "its priority instead");
    }
}

#[test]
fn going_back_to_a_workspace_opens_where_it_was_left() {
    let _home = own_home("ws-spot");
    let mut h = Ui1::new();
    // the sample lists stay when this workspace is read back from its file
    h.app.data.extra.demo_removed = true;
    let (side, third) = three_workspaces(&mut h);
    let first = h.app.loc;
    // a list other than the one a workspace opens on, and a task on it
    h.click("Personal");
    let personal = h.app.loc;
    assert_ne!(personal, first);
    // to Side Biz and on to Third, then back to this one
    h.click("Workspace menu");
    h.click("Side Biz");
    h.settle();
    assert_eq!(h.app.ws_file, side);
    h.key_with(egui::Key::Num3, workspace_mods());
    assert_eq!(h.app.ws_file, third);
    h.key_with(egui::Key::Num1, workspace_mods());
    assert_eq!(h.app.ws_file, "data.json");
    assert_eq!(h.app.loc, personal, "the list it was on");
    assert!(h.has("Task Renew passport"));
    // a task open when a notification takes me to another workspace is
    // open again on coming back
    h.click_left("Task Renew passport", 120.0);
    let task = h.app.open_task.expect("the task opened");
    h.app.open_in_workspace(&side, "x");
    h.settle();
    assert_eq!(h.app.ws_file, side);
    assert_eq!(h.app.open_task, None, "the task stays with its workspace");
    h.key_with(egui::Key::Num1, workspace_mods());
    assert_eq!(h.app.loc, personal);
    assert_eq!(h.app.open_task, Some(task));
    // Side Biz too comes back where it was left: its Home
    h.app.open_task = None;
    h.settle();
    h.app.actions.push(Action::Go(Location::Inbox));
    h.settle();
    h.key_with(egui::Key::Num2, workspace_mods());
    h.app.actions.push(Action::Go(Location::Home));
    h.settle();
    h.key_with(egui::Key::Num1, workspace_mods());
    assert_eq!(h.app.loc, Location::Inbox);
    h.key_with(egui::Key::Num2, workspace_mods());
    assert_eq!(h.app.ws_file, side);
    assert_eq!(h.app.loc, Location::Home);
    // Back doesn't step into the other workspace's pages
    h.app.go_back();
    h.settle();
    assert_eq!(h.app.ws_file, side);
    // a list deleted while away: the workspace opens on its first list
    h.key_with(egui::Key::Num1, workspace_mods());
    h.app.actions.push(Action::Go(personal));
    h.settle();
    h.key_with(egui::Key::Num2, workspace_mods());
    let mut d = Data::load();
    let Location::List(pid) = personal else {
        unreachable!()
    };
    for s in &mut d.spaces {
        s.lists.retain(|l| l.id != pid);
        for f in &mut s.folders {
            f.lists.retain(|l| l.id != pid);
        }
    }
    d.save();
    h.key_with(egui::Key::Num1, workspace_mods());
    assert_eq!(h.app.ws_file, "data.json");
    assert_ne!(h.app.loc, personal);
    assert!(h.app.data.location_exists(h.app.loc));
    // quitting there and starting again: the same page and task
    h.app.persist = true;
    h.key_with(egui::Key::Num2, workspace_mods());
    h.app.actions.push(Action::Go(Location::Inbox));
    h.settle();
    h.key_with(egui::Key::Num1, workspace_mods());
    let first = h.app.loc;
    h.click_left("Task Write copy for landing page", 120.0);
    let task = h.app.open_task.expect("the task opened");
    h.app.exit();
    let again = App::build(None, None);
    assert_eq!(again.ws_file, "data.json");
    assert_eq!(again.loc, first);
    assert_eq!(again.open_task, Some(task));
    // and Side Biz, left on its Inbox before the quit
    let mut again = again;
    again.open_task = None;
    again.switch_workspace(&side);
    assert_eq!(again.loc, Location::Inbox);
    // nothing kept from a run that didn't save (tests, screenshots)
    let other = App::build(None, Some(Data::seed()));
    assert!(other.ws_spots.is_empty());
}

#[test]
fn the_inbox_points_at_what_came_in_in_the_other_workspaces() {
    let _home = own_home("ws-unread-inbox");
    let mut h = Ui1::new();
    let (side, third) = three_workspaces(&mut h);
    h.settle();
    h.click("Inbox");
    assert!(!h.has("In other workspaces"), "nothing came in");
    let dock = h.app.dock_count();
    h.app.watch_rt.unread.insert(side.clone(), 2);
    h.app.watch_rt.unread.insert(third.clone(), 1);
    h.settle();
    // the Inbox doesn't say "all caught up" while the workspace button shows 3
    assert!(h.has("In other workspaces"));
    assert!(!h.has("You're all caught up"));
    assert_eq!(
        red_badge_in(&h, "Open workspace Side Biz"),
        Some("2".into())
    );
    assert_eq!(red_badge_in(&h, "Open workspace Third"), Some("1".into()));
    // and the Dock (and the app switcher) counts them too
    assert_eq!(h.app.dock_count(), dock + 3);
    // the list of workspaces isn't read from disk on every frame, but a
    // change to it (a rename from another window) shows at once
    let mut list = Data::workspaces();
    list[1].name = "Side Business".into();
    Data::save_workspaces(&list);
    h.settle();
    assert!(h.has("Open workspace Side Business"));
    assert!(!h.has("Open workspace Side Biz"));
    list[1].name = "Side Biz".into();
    Data::save_workspaces(&list);
    h.settle();
    // a row opens that workspace, which then has nothing waiting
    h.click("Open workspace Side Biz");
    h.settle();
    assert_eq!(h.app.ws_file, side);
    assert_eq!(h.app.ws_unread(&side), 0);
}

/// An unsent message stays with its workspace: channel ids repeat between
/// workspaces, so a draft carried over showed up in the other workspace's
/// channel with the same id (a stray "\" in a box nobody typed in).
#[test]
fn a_draft_stays_in_its_own_workspace() {
    let _home = own_home("ws-drafts");
    let mut h = Ui1::new();
    h.app.persist = true;
    h.app.data.save();
    // the other workspace: the same channels, so the same ids
    let mut copy = h.app.data.clone();
    copy.extra.chat_drafts.clear();
    let side = format!("workspace-drafts-{:x}.json", crate::sync::random_u64());
    copy.save_file(&side);
    h.click("general");
    let cid = h.app.chat.open.unwrap();
    h.click("Message composer");
    h.type_text("half a thought");
    h.app.switch_workspace(&side);
    h.settle();
    assert_eq!(h.app.ws_file, side);
    assert!(
        h.app.data_to_save().extra.chat_drafts.is_empty(),
        "the draft isn't saved with the other workspace"
    );
    // its conversation with the same id (the page the switch lands on may
    // show another "general")
    h.app.chat.open = Some(cid);
    h.settle();
    assert_eq!(h.app.chat.channel.text, "", "nothing carried into its box");
    // back in the first workspace the draft is waiting
    h.app.switch_workspace("data.json");
    h.settle();
    h.app.chat.open = Some(cid);
    h.settle();
    assert_eq!(h.app.chat.channel.text, "half a thought");
}

/// A picture waiting in a message box is still there after a visit to
/// another workspace (only the text came back), and the Drafts list says
/// what is attached when there is no text.
#[test]
fn a_picture_in_the_box_survives_another_workspace() {
    let _home = own_home("ws-draft-picture");
    let mut h = Ui1::new();
    h.app.persist = true;
    h.app.data.save();
    let mut copy = h.app.data.clone();
    copy.extra.chat_drafts.clear();
    let side = format!("workspace-drafts-{:x}.json", crate::sync::random_u64());
    copy.save_file(&side);
    h.click("general");
    let cid = h.app.chat.open.unwrap();
    h.app.add_media(
        false,
        Some(crate::app::tests::test_picture("idea.png", 40, 30)),
        None,
    );
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while h.app.chat.channel.files.iter().any(|p| p.att.is_none()) {
        assert!(
            std::time::Instant::now() < end,
            "the picture never got ready"
        );
        h.settle();
    }
    let sha = h.app.chat.channel.files[0]
        .att
        .as_ref()
        .unwrap()
        .file
        .clone();
    // saved with the workspace, even with no text
    let saved = h.app.data_to_save().extra.chat_drafts;
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].text, "");
    assert_eq!(saved[0].files[0].file, sha);
    // Drafts shows it as a picture rather than an empty line
    h.app.section = Section::Home;
    h.app.chat.open = None;
    h.settle();
    h.click("Drafts");
    assert!(h.has("Picture or video"));
    h.key(egui::Key::Escape);
    h.app.chat.open = Some(cid);
    h.settle();
    h.app.switch_workspace(&side);
    h.settle();
    h.app.chat.open = Some(cid);
    h.settle();
    assert!(
        h.app.chat.channel.files.is_empty(),
        "not in the other workspace"
    );
    h.app.switch_workspace("data.json");
    h.settle();
    h.app.chat.open = Some(cid);
    h.settle();
    let back: Vec<String> = h
        .app
        .chat
        .channel
        .files
        .iter()
        .filter_map(|p| p.att.as_ref().map(|a| a.file.clone()))
        .collect();
    assert_eq!(back, vec![sha], "the picture is back in its box");
}

/// A message sent before its pictures were ready goes only into its own
/// workspace: ids repeat between workspaces, so a picture sent alone that
/// got ready after a switch went out in the other workspace's conversation
/// with the same id, and one following a message joined the other one's
/// message with that id. Both wait for their workspace and go out on
/// coming back.
#[test]
fn a_message_waiting_for_its_picture_stays_with_its_workspace() {
    let _home = own_home("ws-held-message");
    let mut h = Ui1::new();
    h.app.persist = true;
    h.click("general");
    let cid = h.app.chat.open.unwrap();
    let messages = |h: &Ui1| -> Vec<Message> {
        h.app
            .data
            .channels
            .iter()
            .find(|c| c.id == cid)
            .unwrap()
            .messages
            .clone()
    };
    // a picture alone and one under some words, neither ready yet
    h.app.files.hold_prepared = true;
    let pic = |name: &str| Some(crate::app::tests::test_picture(name, 40, 30));
    h.app.add_media(false, pic("alone.png"), None);
    h.settle();
    h.click("Message composer");
    h.key(egui::Key::Enter);
    assert_eq!(h.app.chat.held.len(), 1);
    h.app.add_media(false, pic("under.png"), None);
    h.settle();
    h.send_message("with words");
    assert_eq!(h.app.chat.following.len(), 1);
    let n = messages(&h).len();
    let words = messages(&h).last().unwrap().id;
    // the other workspace: a copy, so the same conversation and message ids
    h.app.data.save();
    let mut copy = h.app.data.clone();
    copy.extra.chat_drafts.clear();
    let side = format!("workspace-held-{:x}.json", crate::sync::random_u64());
    copy.save_file(&side);
    h.app.switch_workspace(&side);
    h.settle();
    assert_eq!(h.app.ws_file, side);
    // both get ready while it is open
    h.app.files.hold_prepared = false;
    h.until("both pictures ready", |h| {
        h.app.chat.held.iter().all(|m| !m.ready.is_empty())
            && h.app.chat.following.iter().all(|f| f.p.att.is_some())
    });
    for _ in 0..10 {
        h.frame(vec![]);
    }
    let there = messages(&h);
    assert_eq!(there.len(), n, "nothing sent in the other workspace");
    assert!(
        there.iter().all(|m| m.attachments.is_empty()),
        "no picture joined its message with the same id"
    );
    h.app.chat.open = Some(cid);
    h.settle();
    assert!(!h.has("Sending under.png"), "no tile on its way there");
    // back in its own workspace both go out
    h.app.switch_workspace("data.json");
    h.settle();
    assert_eq!(h.app.ws_file, "data.json");
    let back = messages(&h);
    let new: Vec<&Message> = back
        .iter()
        .filter(|m| !there.iter().any(|t| t.id == m.id))
        .collect();
    assert_eq!(new.len(), 1, "the picture alone is sent");
    let names =
        |m: &Message| -> Vec<String> { m.attachments.iter().map(|a| a.name.clone()).collect() };
    assert_eq!(names(new[0]), vec!["alone.png"]);
    let m = back.iter().find(|m| m.id == words).unwrap();
    assert_eq!(names(m), vec!["under.png"]);
    assert!(h.app.chat.held.is_empty() && h.app.chat.following.is_empty());
}

/// The List's view settings stay with their workspace: one set on a List
/// (a filter on a person, say) showed on the other workspace's Lists that
/// were never set, where the same id is someone else, and was saved there
/// with the first change.
#[test]
fn a_lists_view_settings_stay_in_their_workspace() {
    let _home = own_home("ws-view-prefs");
    let mut h = Ui1::new();
    h.app.persist = true;
    h.app.data.save();
    let side = format!("workspace-view-{:x}.json", crate::sync::random_u64());
    h.app.data.clone().save_file(&side);
    let list = Location::List(h.app.data.first_list().unwrap());
    let open_list = |h: &mut Ui1| {
        h.app.section = Section::Home;
        h.app.loc = list;
        h.settle();
    };
    open_list(&mut h);
    let alex = crate::app::parity::FilterRow {
        field: Some(crate::app::parity::FilterField::Assignee),
        not: false,
        values: vec!["2".into()],
    };
    h.app.prefs.filter.rows = vec![alex.clone()];
    h.app.prefs.group_by = GroupBy::Priority;
    h.settle();
    h.app.switch_workspace(&side);
    h.settle();
    open_list(&mut h);
    assert!(h.app.prefs.filter.rows.is_empty(), "no filter carried over");
    assert_eq!(h.app.prefs.group_by, GroupBy::Status);
    assert!(h.app.view_prefs.keys().all(|k| !k.starts_with(&side)));
    h.app.switch_workspace("data.json");
    h.settle();
    open_list(&mut h);
    assert_eq!(h.app.prefs.filter.rows, vec![alex]);
    assert_eq!(h.app.prefs.group_by, GroupBy::Priority);
}

/// A message in another workspace is news even when a message with the
/// same conversation and id was announced in the one left: ids repeat
/// between workspaces, and what was announced there stayed "seen".
#[test]
fn a_message_is_news_in_another_workspace_with_the_same_ids() {
    let _home = own_home("ws-notify-ids");
    let mut h = Ui1::new();
    h.app.persist = true;
    h.app.data.save();
    let side = format!("workspace-notify-{:x}.json", crate::sync::random_u64());
    h.app.data.clone().save_file(&side);
    let dm = h
        .app
        .data
        .channels
        .iter()
        .find(|c| c.kind == ChannelKind::Direct && c.members == vec![1, 2])
        .unwrap()
        .id;
    let id = h.app.data.new_id();
    let post = |h: &mut Ui1, text: &str| {
        let m: Message = serde_json::from_value(
            serde_json::json!({"id": id, "author": 2, "text": text, "ts": now_ts()}),
        )
        .unwrap();
        let c = h.app.data.channels.iter_mut().find(|c| c.id == dm).unwrap();
        c.messages.push(m);
        h.app.notify_rt.sent.clear();
        h.app.notify_scan();
        h.app.notify_rt.sent.len()
    };
    h.app.notify_scan();
    assert_eq!(post(&mut h, "Here first"), 1);
    h.app.switch_workspace(&side);
    assert_eq!(h.app.ws_file, side);
    h.app.notify_scan();
    // the same conversation and message id there: a message of its own
    assert_eq!(post(&mut h, "Then here"), 1, "announced in its workspace");
}

/// Opening another workspace leaves nothing of the one left on screen:
/// ids repeat between workspaces, so tasks ticked in one were other tasks
/// in the next (and the bar's Delete or Archive acted on them), a thread in
/// its own window showed the other one's thread with that id, and a dialog
/// about a channel changed the other one's channel.
#[test]
fn another_workspace_starts_with_nothing_ticked_or_open_from_the_last() {
    let _home = own_home("ws-reset-ui");
    let mut h = Ui1::new();
    h.app.data.save();
    // the other workspace: a copy, so every id is there too
    let side = format!("workspace-same-ids-{:x}.json", crate::sync::random_u64());
    let mut copy = h.app.data.clone();
    copy.workspace = "Same Ids".into();
    copy.save_file(&side);
    Data::save_workspaces(&[
        WsEntry {
            name: "My Workspace".into(),
            file: "data.json".into(),
        },
        WsEntry {
            name: "Same Ids".into(),
            file: side.clone(),
        },
    ]);
    h.settle();
    h.hover(h.find("Task Write copy for landing page").unwrap());
    h.click("Select Write copy for landing page");
    h.click("Select Set up analytics dashboard");
    assert!(h.has("2 tasks selected"));
    let cid = h.app.data.channels[0].id;
    let tid = h.app.data.tasks[0].id;
    h.app.chat.thread_open = Some(cid);
    h.app.chat.thread_window = Some(cid);
    h.app.collapsed.insert("Done".into());
    h.app.comment.drafts.insert(tid, "half a comment".into());
    // a doc moved out beside the page
    h.app.section = Section::Docs;
    let doc = h.new_doc_focused();
    h.click("Open in new window");
    assert!(h.app.popped(crate::app::popout::Pop::Doc(doc)));
    h.key_with(egui::Key::Num2, workspace_mods());
    h.settle();
    assert_eq!(h.app.ws_file, side);
    assert!(h.app.selected.is_empty(), "nothing ticked in Same Ids");
    assert!(!h.has("2 tasks selected"));
    assert!(h.app.chat.thread_open.is_none() && h.app.chat.thread_window.is_none());
    assert!(h.app.collapsed.is_empty());
    assert!(
        !h.app.popped(crate::app::popout::Pop::Doc(doc)) && !h.has("Back to main window"),
        "the doc's window closed"
    );
    assert!(h.app.comment.drafts.is_empty());

    // a dialog about a channel doesn't carry over either
    h.app.modal = Some(Modal::ChannelSettings(cid));
    h.app.switch_workspace("data.json");
    assert_eq!(h.app.ws_file, "data.json");
    assert!(h.app.modal.is_none());
}

/// A second workspace that is a copy of the open one (so every id is there
/// too), in the list after it.
fn same_ids_workspace(h: &mut Ui1) -> String {
    // (opened again, data.json keeps the sample's channels and tasks)
    h.app.data.extra.demo_removed = true;
    h.app.data.save();
    let side = format!("workspace-same-ids-{:x}.json", crate::sync::random_u64());
    let mut copy = h.app.data.clone();
    copy.workspace = "Same Ids".into();
    copy.extra.chat_drafts.clear();
    copy.save_file(&side);
    Data::save_workspaces(&[
        WsEntry {
            name: "My Workspace".into(),
            file: "data.json".into(),
        },
        WsEntry {
            name: "Same Ids".into(),
            file: side.clone(),
        },
    ]);
    side
}

/// A picture open large, the Docs folder shown, a profile open, a thread
/// reply's "Also send to channel", an announcement's title and a Settings
/// section's unsaved edits are the workspace's left: with ids repeating,
/// the viewer showed (and saved) the next workspace's message with that
/// id, and the rest acted on its folder, member or channel.
#[test]
fn another_workspace_closes_the_picture_open_large_and_the_docs_folder() {
    let _home = own_home("ws-reset-more");
    let mut h = Ui1::new();
    let side = same_ids_workspace(&mut h);
    h.settle();
    let cid = h.channel_id("general");
    let mid = h
        .app
        .data
        .channels
        .iter()
        .find(|c| c.id == cid)
        .unwrap()
        .messages[0]
        .id;
    h.app.viewer = Some(crate::app::files::Viewer::new(cid, mid, 0));
    let folder = h.app.new_doc_folder("Plans");
    h.app.hub.doc_folder = Some(folder);
    h.app.chat.also_channel = true;
    h.app.chat.post_title = "Launch".into();
    h.app.chat.profile = Some(2);
    h.app.people_profile = Some(2);
    h.app.settings_state = Some(Modal::Trash);
    // (no frame between: a viewer of a message without pictures closes by
    // itself)
    h.app.switch_workspace(&side);
    assert_eq!(h.app.ws_file, side);
    assert!(h.app.viewer.is_none(), "the picture closed");
    assert_eq!(
        h.app.hub.doc_folder, None,
        "the Docs folder is the one left's"
    );
    assert!(!h.app.chat.also_channel);
    assert!(h.app.chat.post_title.is_empty());
    assert_eq!((h.app.chat.profile, h.app.people_profile), (None, None));
    assert!(h.app.settings_state.is_none());
}

/// A comment being edited (or replied to) belongs to its task in its
/// workspace: the task window kept it under one id for every task, so the
/// next workspace's comment with the same id opened in the edit box with
/// the text typed here, and Save wrote it there. Only my own comments are
/// edited.
#[test]
fn a_comment_being_edited_stays_with_its_workspace() {
    let _home = own_home("ws-comment-edit");
    let mut h = Ui1::new();
    let id = h.open_clean_task();
    h.click("Comment box");
    h.type_text("Mine here");
    h.cmd_enter();
    let side = same_ids_workspace(&mut h);
    h.click("Comment actions");
    h.click("Edit");
    h.type_text(" and half typed");
    assert!(h.has("Edit comment box"));
    h.app.switch_workspace(&side);
    h.settle();
    assert_eq!(h.app.ws_file, side);
    // the same task with the same comment there
    h.app.open_task = Some(id);
    h.settle();
    assert!(h.has("Comment actions"), "its comment shows");
    assert!(!h.has("Edit comment box"), "not in the edit box");
    assert_eq!(h.comments(id)[0].text, "Mine here");

    // a comment that turns out not to be mine leaves the edit box
    h.click("Comment actions");
    h.click("Edit");
    assert!(h.has("Edit comment box"));
    let task = h.app.data.tasks.iter_mut().find(|t| t.id == id).unwrap();
    task.activity.iter_mut().find(|a| a.comment).unwrap().author = 2;
    h.settle();
    assert!(!h.has("Edit comment box"));
}

/// A click on a banner opens what it is about in the workspace it came
/// from, also once another one is open (ids repeat: it opened the task with
/// the same id there). Banners from before keep opening in the open one.
#[test]
fn a_banner_opens_its_own_workspaces_item() {
    let _home = own_home("ws-banner");
    let mut h = Ui1::new();
    let side = same_ids_workspace(&mut h);
    h.settle();
    let tid = h.app.data.tasks[0].id;
    let target = h.app.banner_target(&format!("task:{}", tid));
    assert_eq!(target, format!("ws:data.json:task:{}", tid));
    // one from another workspace's watcher stays as it is
    assert_eq!(h.app.banner_target(&target), target);
    h.app.switch_workspace(&side);
    h.settle();
    assert_eq!(h.app.ws_file, side);
    h.app.open_target(&target);
    h.settle();
    assert_eq!(h.app.ws_file, "data.json", "back where it came from");
    assert_eq!(h.app.open_task, Some(tid));
    // in the open workspace it simply opens
    h.app.open_task = None;
    h.app.open_target(&target);
    h.settle();
    assert_eq!(
        (h.app.ws_file.as_str(), h.app.open_task),
        ("data.json", Some(tid))
    );
    // an old banner (no workspace) opens in the open one
    h.app.open_task = None;
    h.app.open_target(&format!("task:{}", tid));
    h.settle();
    assert_eq!(h.app.open_task, Some(tid));
}

/// A workspace left keeps its notices on the clock with macOS: they show
/// while another is open (under its name, `os_clock_keys`, so the next
/// one's plan neither replaces nor keeps them). What macOS showed of the
/// next one's while it was closed isn't told again when it opens.
#[test]
#[cfg_attr(
    not(any(target_os = "macos", target_os = "ios")),
    ignore = "only macOS keeps notices handed over ahead of time"
)]
fn leaving_a_workspace_keeps_its_planned_notices_with_macos() {
    let _home = own_home("ws-unplan");
    let mut h = Ui1::new();
    h.app.persist = true;
    let side = same_ids_workspace(&mut h);
    let now = now_ts();
    // the next one's reminder came due while this one was open: macOS
    // showed it then
    let mut d = Data::load_file(&side).unwrap();
    let me = d.me;
    d.extra.reminders.push(crate::model::Reminder {
        id: 9,
        text: "Call the printer".into(),
        due_ts: now - 30,
        done: false,
        owner: me,
        task: None,
        message: None,
        alerted: false,
    });
    d.extra.notify.scheduled = vec![("reminder:9".into(), now - 30)];
    d.save_file(&side);
    h.app.data.extra.notify.scheduled = vec![
        ("reminder:3".into(), now - 60),
        ("reminder:4".into(), now + 3600),
    ];
    h.app.notify_rt.planned = Some(vec![]);
    h.app.switch_workspace(&side);
    assert_eq!(h.app.ws_file, side);
    assert!(
        h.app.notify_rt.planned.is_none(),
        "the next one plans its own"
    );
    h.settle();
    let r = h.app.data.extra.reminders.iter().find(|r| r.id == 9);
    assert!(r.is_some_and(|r| r.alerted), "shown by macOS already");
    Data::finish_saving();
    let left = Data::load_file("data.json").unwrap();
    assert_eq!(
        left.extra.notify.scheduled,
        vec![
            ("reminder:3".to_string(), now - 60),
            ("reminder:4".to_string(), now + 3600),
        ],
        "still with macOS"
    );
}

/// A workspace left with its notices on the clock with macOS, then logged
/// out of or deleted: the keys macOS keeps its notices still to come under
/// are read back from its copy to take them back.
#[test]
fn a_workspace_gone_takes_back_the_notices_it_left_with_macos() {
    let _home = own_home("ws-unplan-gone");
    let mut h = Ui1::new();
    h.app.persist = true;
    let side = same_ids_workspace(&mut h);
    let now = now_ts();
    let mut d = Data::load_file(&side).unwrap();
    d.extra.notify.scheduled = vec![
        ("reminder:3".into(), now - 60),
        ("reminder:4".into(), now + 3600),
    ];
    d.save_file(&side);
    assert_eq!(
        super::super::notify::left_clock_keys(&side, now),
        vec![format!("{}/reminder:4", side), "reminder:4".to_string()]
    );
    assert!(super::super::notify::left_clock_keys("workspace-none.json", now).is_empty());
}

/// A click on another workspace's note waits for its conversation to come
/// in there; another workspace opened meanwhile doesn't get it (its
/// conversation with that id opened instead).
#[test]
fn a_click_waiting_for_its_conversation_stays_with_its_workspace() {
    let _home = own_home("ws-then-open");
    let mut h = Ui1::new();
    h.app.persist = true;
    let cid = h.channel_id("general");
    let side = same_ids_workspace(&mut h);
    // its copy hasn't got the conversation yet
    let mut d = Data::load_file(&side).unwrap();
    d.channels.retain(|c| c.id != cid);
    d.save_file(&side);
    // this workspace left on Home, not in its general
    h.app.section = Section::Home;
    h.app.chat.open = None;
    h.settle();
    h.app.open_target(&format!("ws:{}:chat:{}", side, cid));
    assert_eq!(h.app.ws_file, side);
    h.settle();
    h.app.switch_workspace("data.json");
    h.settle();
    h.settle();
    assert_eq!(h.app.ws_file, "data.json");
    assert_ne!(h.app.chat.open, Some(cid), "not this workspace's general");
}

/// A Slack export being read when another workspace opens was picked for
/// the one left: its dialog doesn't open over the next one (and bring it
/// in there). The dialog needs the owner or an admin when it is used too.
#[test]
fn a_slack_export_read_during_a_switch_doesnt_open_in_the_next_workspace() {
    let _home = own_home("ws-slack");
    let mut h = Ui1::new();
    let side = same_ids_workspace(&mut h);
    h.settle();
    let root = temp_home("ws-slack-zip");
    let ex = root.join("export");
    std::fs::create_dir_all(ex.join("design")).unwrap();
    std::fs::write(
        ex.join("users.json"),
        r#"[{"id":"U1","name":"alex","real_name":"Alex Kim","profile":{}}]"#,
    )
    .unwrap();
    std::fs::write(
        ex.join("channels.json"),
        r#"[{"id":"C1","name":"design","members":["U1"]}]"#,
    )
    .unwrap();
    std::fs::write(
        ex.join("design/2024-01-02.json"),
        r#"[{"type":"message","user":"U1","text":"first sketch","ts":"1704189600.000100"}]"#,
    )
    .unwrap();
    let zip = root.join("slack.zip");
    crate::app::slack::zip_folder(&ex, &zip, false);
    let gate = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    crate::app::slack::READ_GATE.with(|g| *g.borrow_mut() = Some(gate.clone()));
    h.app.open_slack_export(&zip);
    h.app.switch_workspace(&side);
    assert_eq!(h.app.ws_file, side);
    gate.store(true, std::sync::atomic::Ordering::SeqCst);
    h.app.finish_slack_load();
    h.settle();
    crate::app::slack::READ_GATE.with(|g| *g.borrow_mut() = None);
    assert!(h.app.modal.is_none(), "no import dialog over Same Ids");

    // the dialog, open when the role changes to a member's, imports nothing
    h.app.open_slack_export(&zip);
    h.app.finish_slack_load();
    h.settle();
    assert!(matches!(h.app.modal, Some(Modal::SlackImport(_))));
    h.app.data.extra.shared = Some(crate::sync::SharedCfg {
        folder: String::new(),
        device: "dev1".into(),
        tag: 5,
        server: Some("127.0.0.1:1".into()),
    });
    h.app.sync_rt.role = Some(wb_net::Role::Member);
    h.settle();
    assert!(h.has("Only the owner or an admin of this workspace can import from Slack."));
    assert!(!h.has("Import"));
    let _ = std::fs::remove_dir_all(root);
}

/// The doc being edited when another workspace opens keeps its version
/// there, as when quitting: the editing session belonged to the workspace
/// left and was dropped without one.
#[test]
fn a_doc_being_edited_keeps_its_version_when_switching() {
    let _home = own_home("ws-doc-version");
    let mut h = Ui1::new();
    h.app.persist = true;
    let side = same_ids_workspace(&mut h);
    let id = h.new_doc_focused();
    h.type_text("Written here");
    assert!(h.app.doc_editing());
    h.app.switch_workspace(&side);
    assert_eq!(h.app.ws_file, side);
    Data::finish_saving();
    let left = Data::load();
    let d = left.docs.iter().find(|d| d.id == id).unwrap();
    assert_eq!(d.body, "Written here");
    assert_eq!(
        d.versions_newest().first().map(|v| v.body.as_str()),
        Some("Written here"),
        "kept as a version"
    );
}

/// A web link for another workspace of mine opens that workspace first, so
/// a link a teammate sent works whichever one is open.
#[test]
fn a_web_link_opens_the_workspace_it_is_for() {
    let _home = own_home("ws-web-link");
    let mut h = Ui1::new();
    h.app.persist = true;
    h.app.data.save();
    let doc = h.app.data.docs.first().expect("a doc").id;
    let mut copy = h.app.data.clone();
    copy.extra.shared = Some(crate::sync::SharedCfg {
        folder: String::new(),
        device: "dev-web-link".into(),
        tag: 5,
        server: Some("http://127.0.0.1:1/w/side".into()),
    });
    let side = format!("workspace-link-{:x}.json", crate::sync::random_u64());
    copy.save_file(&side);
    let mut list = Data::workspaces();
    list.push(crate::model::WsEntry {
        name: "Side".into(),
        file: side.clone(),
    });
    Data::save_workspaces(&list);
    // one I'm not in: this one stays open
    let was = h.app.ws_file.clone();
    crate::links::arrived(format!("http://127.0.0.1:1/w/other/open/doc/{}", doc));
    h.settle();
    assert_eq!(h.app.ws_file, was);
    assert_eq!(
        h.app.toast.as_ref().map(|t| t.0.as_str()),
        Some("This link can't be opened in this Workspace"),
        "said at once: nothing to wait for"
    );
    let link = format!("http://127.0.0.1:1/w/side/open/doc/{}", doc);
    // from a browser (the web app; and the link's page, handing it to the
    // app), and clicked in a message
    for way in 0..3 {
        h.app.switch_workspace(&was);
        h.app.section = Section::Home;
        h.app.doc_open = None;
        h.settle();
        h.opened = None;
        match way {
            0 => crate::links::arrived(link.clone()),
            1 => crate::links::arrived(wb_net::web_app_link(&link)),
            _ => h.ctx.open_url(egui::OpenUrl::new_tab(&link)),
        }
        h.settle();
        assert_eq!(h.app.ws_file, side, "{}", way);
        assert_eq!((h.app.section, h.app.doc_open), (Section::Docs, Some(doc)));
        assert_eq!(h.opened, None);
    }
}
