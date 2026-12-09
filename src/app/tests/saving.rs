// Saving and opening the workspace file when the disk doesn't cooperate: a
// file that can't be read is never saved over, a failed save is told, and a
// save that panics doesn't leave the app waiting for it forever.

use super::*;

/// Opens the data folder's workspace like a start does, as an app that saves.
fn start_saving_app() -> App {
    let mut a = App::build(None, Some(Data::load()));
    a.persist = true;
    a.ws_file = "data.json".into();
    a
}

#[cfg(unix)]
#[test]
fn a_workspace_file_that_cant_be_read_is_never_saved_over() {
    use std::os::unix::fs::PermissionsExt;
    let _home = HOME_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let home = temp_home("home-locked");
    std::fs::create_dir_all(&home).unwrap();
    point_home(&home);
    let mut saved = app();
    saved.persist = true;
    saved.data.workspace = "Real work".into();
    saved.save_now();
    let p = Data::path();
    let before = std::fs::read(&p).unwrap();
    // no permission to read it (as when another program holds it on Windows)
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o000)).unwrap();
    let a = start_saving_app();
    assert_ne!(a.data.workspace, "Real work", "opened empty");
    assert_eq!(
        Data::take_unreadable(),
        Some(crate::model::Unreadable::Locked(p.clone())),
        "the person is told"
    );
    // quitting saves the empty workspace, and it doesn't land on the file
    a.save_now();
    a.data_to_save().save_later(p.clone());
    Data::finish_saving();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(std::fs::read(&p).unwrap(), before, "left as it was");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_workspace_file_that_isnt_text_is_copied_aside_byte_for_byte() {
    let _home = HOME_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let home = temp_home("home-not-text");
    std::fs::create_dir_all(&home).unwrap();
    point_home(&home);
    let p = Data::path();
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    let junk = b"{\"workspace\": \"\xff\xfe broken\"}".to_vec();
    std::fs::write(&p, &junk).unwrap();
    let a = start_saving_app();
    assert!(a.data.extra.welcome, "opened empty");
    let Some(crate::model::Unreadable::Copied(copy)) = Data::take_unreadable() else {
        panic!("a copy is kept");
    };
    assert_eq!(std::fs::read(&copy).unwrap(), junk, "the same bytes");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_save_that_fails_is_told_once() {
    let _home = HOME_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let home = temp_home("home-save-fails");
    std::fs::create_dir_all(&home).unwrap();
    point_home(&home);
    let mut a = app();
    a.persist = true;
    a.save_now();
    let p = Data::path();
    // where the copy is written first is taken
    let tmp = p.with_extension("json.tmp");
    std::fs::create_dir_all(&tmp).unwrap();
    a.data.workspace = "Changed".into();
    a.save_now();
    let ctx = egui::Context::default();
    let _ = ctx.run(egui::RawInput::default(), |ctx| a.ui_frame(ctx));
    let told = a.toast.clone().map(|t| t.0).unwrap_or_default();
    assert!(told.contains("Couldn't save data.json"), "{told}");
    // failing again isn't told again
    a.toast = None;
    a.save_now();
    let _ = ctx.run(egui::RawInput::default(), |ctx| a.ui_frame(ctx));
    assert!(a.toast.is_none(), "{:?}", a.toast);
    // working again, and a later failure is told again
    std::fs::remove_dir_all(&tmp).unwrap();
    a.save_now();
    assert!(std::fs::read_to_string(&p).unwrap().contains("Changed"));
    std::fs::create_dir_all(&tmp).unwrap();
    a.save_now();
    let _ = ctx.run(egui::RawInput::default(), |ctx| a.ui_frame(ctx));
    assert!(a.toast.is_some(), "told again");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_save_that_panics_doesnt_leave_the_app_waiting() {
    // its failure is told: not while another test waits for its own
    let _home = HOME_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let home = temp_home("home-save-panics");
    std::fs::create_dir_all(&home).unwrap();
    let a = app();
    a.data_to_save()
        .save_later(home.join("panic-while-saving.json"));
    let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let d = done.clone();
    std::thread::spawn(move || {
        Data::finish_saving();
        d.store(true, std::sync::atomic::Ordering::SeqCst);
    });
    assert!(
        wait_until(
            std::time::Duration::from_secs(10),
            std::time::Duration::from_millis(20),
            || done.load(std::sync::atomic::Ordering::SeqCst)
        ),
        "the wait ends"
    );
    let _ = Data::take_save_trouble();
    // and later copies are still written
    let p = home.join("after.json");
    a.data_to_save().save_later(p.clone());
    Data::finish_saving();
    assert!(p.exists());
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_workspace_list_that_cant_be_understood_isnt_replaced() {
    let _home = HOME_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let home = temp_home("home-ws-list");
    std::fs::create_dir_all(&home).unwrap();
    point_home(&home);
    let p = Data::dir().join("workspaces.json");
    std::fs::create_dir_all(Data::dir()).unwrap();
    std::fs::write(&p, "[{\"file\": cut short").unwrap();
    assert!(Data::workspaces().is_empty());
    let mut list = Data::workspaces();
    list.push(crate::model::WsEntry {
        file: "ws-new.json".into(),
        name: "New".into(),
    });
    Data::save_workspaces(&list);
    assert_eq!(
        std::fs::read_to_string(&p).unwrap(),
        "[{\"file\": cut short",
        "left for the person to fix"
    );
    let _ = std::fs::remove_dir_all(&home);
}
