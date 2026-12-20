// Deleting a workspace.
//
// From Workspace settings, after typing the workspace's name. What goes
// depends on where the workspace lives:
//
// - only on this computer: its file is deleted;
// - in a shared folder: this computer's copy is deleted (the folder and the
//   others' copies stay);
// - on a team server: an owner deletes it there for everyone
//   (wb_net::delete_workspace). The server keeps it 30 days
//   (`workboard-server undelete`), but every app loses it at once: the ones
//   connected hear it (wb_net::Status::Gone) and show a way to remove their
//   copy. The server's first workspace can't be deleted.
//
// Afterwards another workspace on this computer opens, or the sign-in
// screen when none is left.

use super::together::{load_token, server_text};
use super::*;
use crate::sync::SharedCfg;
use wb_fs::PathFs;

/// How a workspace can be deleted from here, and by whom.
#[derive(Clone, Debug, PartialEq)]
pub enum DeleteHow {
    /// Only on this computer: its file goes.
    Here,
    /// In a shared folder: this computer's copy goes.
    Folder,
    /// On a team server, as its owner: deleted there for everyone.
    Server(String),
}

/// A delete asked of the team server, waiting for its answer.
pub struct DeletingWs {
    rx: std::sync::mpsc::Receiver<Result<(), String>>,
    /// the workspace file it is for (it may no longer be open)
    file: String,
    name: String,
    /// its sign-in (server, device): forgotten once it's deleted, even when
    /// another workspace was opened meanwhile
    addr: String,
    device: String,
}

impl App {
    /// How the open workspace can be deleted, or why it can't (None and the
    /// reason, None and None when there's nothing to say: a plain member).
    pub(super) fn delete_how(&self) -> Result<DeleteHow, Option<&'static str>> {
        let Some(SharedCfg { server, .. }) = &self.data.extra.shared else {
            return Ok(DeleteHow::Here);
        };
        let Some(addr) = server else {
            return Ok(DeleteHow::Folder);
        };
        match self.sync_rt.role {
            Some(wb_net::Role::Owner) => {}
            Some(_) => return Err(None),
            None => return Err(Some("Connect to the team server to delete this workspace.")),
        }
        if !addr.contains("/w/") {
            return Err(Some(
                "This is the team server's first workspace. It can't be deleted.",
            ));
        }
        Ok(DeleteHow::Server(addr.clone()))
    }

    /// The bottom of Workspace settings: the way to delete it.
    pub(super) fn delete_workspace_row(&mut self, ui: &mut Ui, t: &Theme) -> bool {
        let how = self.delete_how();
        if how == Err(None) {
            return false;
        }
        ui.add_space(10.0);
        ui.separator();
        ui.label(RichText::new(tr("Delete workspace")).strong());
        match how {
            Err(why) => {
                if let Some(why) = why {
                    ui.label(RichText::new(tr(why)).small().color(t.text2));
                }
                false
            }
            Ok(how) => {
                let says = match how {
                    DeleteHow::Here => tr("Everything in it is deleted from this computer."),
                    DeleteHow::Folder => tr("This computer's copy is deleted. The shared folder and your teammates' copies stay."),
                    DeleteHow::Server(_) => tr("It is deleted from the team server for everyone."),
                };
                ui.label(RichText::new(says).small().color(t.text2));
                ui.add_space(4.0);
                ui.add(Tint(
                    egui::Button::new(
                        RichText::new(tr("Delete workspace...")).color(Color32::WHITE),
                    )
                    .fill(t.danger),
                ))
                .clicked()
            }
        }
    }

    /// Asking before deleting: what goes, and the workspace's name typed in.
    pub(super) fn delete_workspace_body(
        &mut self,
        ui: &mut Ui,
        t: &Theme,
        typed: &mut String,
    ) -> bool {
        let mut close = false;
        let name = self.data.workspace.clone();
        let Ok(how) = self.delete_how() else {
            ui.label(tr("This workspace can't be deleted from here."));
            return ui.button(tr("Close")).clicked();
        };
        let busy = self.deleting_ws.is_some();
        ui.label(RichText::new(trf!("Delete {}?", name)).color(t.text));
        ui.add_space(4.0);
        let says = match how {
            DeleteHow::Here => tr("Its tasks, chats, docs and everything else are deleted from this computer. This can't be undone."),
            DeleteHow::Folder => tr("This computer's copy is deleted and this computer stops syncing with the shared folder. The folder and your teammates' copies stay."),
            DeleteHow::Server(_) => tr("It is deleted from the team server for everyone: their apps lose it too. The server keeps a copy for 30 days, which whoever runs the server can bring back."),
        };
        ui.label(RichText::new(says).color(t.text2));
        ui.add_space(8.0);
        ui.label(RichText::new(tr("Type the workspace's name to confirm.")).color(t.text2));
        let r = ui.add_enabled(
            !busy,
            field(typed)
                .hint_text(name.as_str())
                .desired_width(f32::INFINITY),
        );
        r.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, "Workspace name to delete")
        });
        let ready = typed.trim() == name.trim() && !busy;
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let label = if busy {
                tr("Deleting...")
            } else {
                tr("Delete")
            };
            if ui
                .add_enabled(
                    ready,
                    Tint(
                        egui::Button::new(RichText::new(label).color(Color32::WHITE))
                            .fill(t.danger),
                    ),
                )
                .clicked()
            {
                match how {
                    DeleteHow::Here | DeleteHow::Folder => {
                        self.leave_deleted_workspace();
                        self.toast(trf!("Deleted {}", name));
                        close = true;
                    }
                    DeleteHow::Server(addr) => self.delete_on_server(&addr, ui.ctx().clone()),
                }
            }
            if ui
                .add_enabled(!busy, egui::Button::new(tr("Cancel")))
                .clicked()
            {
                close = true;
            }
        });
        close
    }

    /// Ask the team server to delete the open workspace; deleting_ws_tick
    /// takes the answer.
    pub(super) fn delete_on_server(&mut self, addr: &str, ctx: egui::Context) {
        let Some(cfg) = self.data.extra.shared.clone() else {
            return;
        };
        let Some(token) = load_token(addr, &cfg.device) else {
            self.toast(tr(
                "Sign in to the team server again, then delete the workspace.",
            ));
            return;
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let auth = wb_net::Auth {
            device: cfg.device.clone(),
            token,
        };
        let to = addr.to_string();
        crate::bg::task("workboard-delete", async move {
            let _ = tx.send(crate::net!(wb_net::delete_workspace(&to, &auth)));
            ctx.request_repaint();
        });
        self.deleting_ws = Some(DeletingWs {
            rx,
            file: self.ws_file.clone(),
            name: self.data.workspace.clone(),
            addr: addr.to_string(),
            device: cfg.device,
        });
    }

    /// The server answered a delete_on_server.
    pub(super) fn deleting_ws_tick(&mut self) {
        let Some(d) = &self.deleting_ws else {
            return;
        };
        let answer = match d.rx.try_recv() {
            Ok(a) => a,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                Err("The server had a problem. Try again.".into())
            }
        };
        let d = self.deleting_ws.take().expect("checked above");
        match answer {
            Err(e) => {
                self.toast(trf!("Couldn't delete the workspace: {}", server_text(&e)));
            }
            Ok(()) => {
                if self.ws_file == d.file {
                    self.leave_deleted_workspace();
                    self.modal = None;
                } else {
                    // another one opened meanwhile: its file, sign-in and
                    // files waiting to go up there go
                    super::together::forget_token(&d.addr, &d.device);
                    self.remove_workspace_file(&d.file);
                    self.files
                        .forget_remote(&super::files::Remote::SignedOut(d.addr.clone()));
                }
                self.toast(trf!("Deleted {}", d.name));
            }
        }
    }

    /// The open workspace was deleted on its server by its owner (seen from
    /// another computer): remove this computer's copy too.
    pub(super) fn remove_gone_workspace(&mut self) {
        let name = self.data.workspace.clone();
        self.leave_deleted_workspace();
        self.modal = None;
        self.toast(trf!("Removed {} from this computer", name));
    }

    /// Delete a workspace file that isn't open, and its line in the list.
    fn remove_workspace_file(&mut self, file: &str) {
        self.ws_places.clear();
        self.forget_workspace_leftovers(file);
        if !self.persist {
            return;
        }
        let path = if file == "data.json" {
            Data::path()
        } else {
            Data::dir().join(file)
        };
        // a save still waiting would put the deleted copy back
        if file == self.ws_file {
            self.save_due.set(None);
        }
        Data::finish_saving();
        let _ = wb_fs::remove_file(path);
        let mut list = Data::workspaces();
        list.retain(|w| w.file != file);
        Data::save_workspaces(&list);
    }

    /// Workspace `file` is gone from this computer (deleted, or its copy
    /// dropped on logging out): what this computer kept about it goes too,
    /// its view settings, the page it was left at, task attachments and
    /// messages waiting for their files. Ids repeat between workspaces, and
    /// a file name comes back (data.json after logging out): another
    /// workspace there would take them as its own.
    pub(super) fn forget_workspace_leftovers(&mut self, file: &str) {
        // its notices on the clock left with macOS on a switch don't show
        // over the next workspace or the sign-in screen
        self.unplan_clock_of(file);
        self.forget_view_prefs(file);
        if self.ws_spots.remove(file).is_some() && self.persist {
            Data::save_workspace_spots(&self.ws_spots);
        }
        super::taskfields::forget_task_files(self.files.dir(), file);
        self.chat.held.retain(|h| h.ws != file);
        self.chat.following.retain(|f| f.ws != file);
        self.file_saves.retain(|(ws, _)| ws != file);
        self.forget_previews(file);
    }

    /// Drop the open workspace from this computer (its file, sign-in and
    /// sync) and open another one, or the sign-in screen when none is left.
    pub(super) fn leave_deleted_workspace(&mut self) {
        let file = self.ws_file.clone();
        // (before sharing stops: where its files went)
        let remote = self.media_remote();
        self.finish_status_edit();
        // its notices on the clock handed to macOS don't show any more
        self.unplan_clock();
        self.stop_sharing();
        // pictures waiting to go up belong to the copy deleted: they stay
        // out of the backlog (tried for ever, and kept in the cache)
        self.task_files.clear();
        self.task_files_saved = None;
        self.files.forget_remote(&remote);
        self.remove_workspace_file(&file);
        // the next one: the first left in the list, else this computer's own
        let next = if self.persist {
            Data::workspaces()
                .into_iter()
                .map(|w| w.file)
                .find(|f| *f != file && Data::dir().join(f).fs_is_file())
                .or_else(|| {
                    (file != "data.json" && Data::path().fs_is_file())
                        .then(|| "data.json".to_string())
                })
        } else {
            None
        };
        match next {
            Some(f) => {
                self.open_workspace(&f);
                if self.ws_file != f {
                    // it couldn't be read: start over like with none left
                    self.start_over_after_delete();
                }
            }
            None => self.start_over_after_delete(),
        }
        self.dirty = false;
    }

    /// No workspace left on this computer: a new empty one in data.json and
    /// the sign-in screen, as on a first start.
    fn start_over_after_delete(&mut self) {
        let mut d = Data::fresh();
        d.fix_activity_ids();
        d.fold_legacy_slack();
        super::together::fill_sync_baseline(&mut d);
        d.extra.welcome = true;
        self.data = d;
        self.data_changed();
        self.ws_file = "data.json".into();
        // not saved with the fresh workspace (ids repeat)
        self.forget_drafts();
        if self.persist {
            self.save_now();
            Data::set_last_workspace("data.json");
        }
        self.ws_places.clear();
        self.reset_workspace_ui();
        self.notify_rt.seeded = false;
        self.login = Some(super::login::LoginScreen::start(
            &super::login::last_server(),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The server's yes to a delete that comes after another workspace was
    /// opened: the deleted one's sign-in goes with its file (it stayed in
    /// the Keychain before).
    #[test]
    fn a_delete_answered_after_switching_forgets_its_sign_in() {
        let mut a = App::build(None, Some(Data::seed()));
        let (addr, device) = ("127.0.0.1:1/w/gone", "dev-deleted");
        super::super::together::save_token(addr, device, "token-1");
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(Ok(())).unwrap();
        a.deleting_ws = Some(DeletingWs {
            rx,
            file: "workspace-deleted.json".into(),
            name: "Gone".into(),
            addr: addr.into(),
            device: device.into(),
        });
        assert_ne!(a.ws_file, "workspace-deleted.json");
        a.deleting_ws_tick();
        assert!(a.deleting_ws.is_none());
        assert!(load_token(addr, device).is_none());
        assert_eq!(a.toast.as_ref().map(|t| t.0.as_str()), Some("Deleted Gone"));
    }

    /// What this computer kept about a deleted workspace goes with it: ids
    /// repeat between workspaces and a file name comes back (data.json
    /// after logging out), so the next workspace there took the deleted
    /// one's view settings, page, task attachments and waiting messages
    /// as its own.
    #[test]
    fn a_deleted_workspace_leaves_nothing_for_the_next_in_its_file() {
        use super::super::taskfields::{read_task_files, TaskFileEntry, TASK_FILES};
        let mut a = App::build(None, Some(Data::seed()));
        let (gone, kept) = ("workspace-deleted.json", a.ws_file.clone());
        let list = Location::List(a.data.first_list().unwrap());
        for f in [gone, kept.as_str()] {
            a.view_prefs
                .insert(format!("{}|{:?}", f, list), listview::ViewPrefs::new());
            a.ws_spots.insert(f.into(), (a.nav_spot(), None));
            a.chat.held.push(HeldMessage {
                ws: f.into(),
                ch: 1,
                parent: None,
                also_channel: false,
                coming: vec![],
                ready: vec![],
            });
        }
        let entry = |ws: &str| TaskFileEntry {
            ws: ws.into(),
            task: 1,
            att: Attachment {
                file: "f".repeat(64),
                name: "a.png".into(),
                ..Default::default()
            },
        };
        let dir = a.files.dir().to_path_buf();
        wb_fs::create_dir_all(&dir).unwrap();
        wb_fs::write(
            dir.join(TASK_FILES),
            serde_json::to_string(&[entry(gone), entry(&kept)]).unwrap(),
        )
        .unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(Ok(())).unwrap();
        a.deleting_ws = Some(DeletingWs {
            rx,
            file: gone.into(),
            name: "Gone".into(),
            addr: "127.0.0.1:1/w/gone-left".into(),
            device: "dev-gone-left".into(),
        });
        a.deleting_ws_tick();
        let prefs: Vec<&String> = a.view_prefs.keys().collect();
        assert_eq!(prefs, vec![&format!("{}|{:?}", kept, list)]);
        assert!(!a.ws_spots.contains_key(gone) && a.ws_spots.contains_key(&kept));
        let held: Vec<&str> = a.chat.held.iter().map(|h| h.ws.as_str()).collect();
        assert_eq!(held, vec![kept.as_str()]);
        let files: Vec<String> = read_task_files(&dir).into_iter().map(|e| e.ws).collect();
        assert_eq!(files, vec![kept]);
    }

    /// A deleted workspace's pictures and videos waiting to go up to its
    /// server leave the backlog (tried there for ever, and kept in the
    /// cache for good); another server's stay.
    #[test]
    fn a_deleted_workspace_leaves_no_uploads_waiting() {
        use super::super::files::Remote;
        let mut a = App::build(None, Some(Data::seed()));
        let (gone, other) = ("127.0.0.1:1/w/gone-up", "127.0.0.1:1/w/other-up");
        let dir = a.files.dir().to_path_buf();
        wb_fs::create_dir_all(&dir).unwrap();
        let sha = "e".repeat(64);
        wb_fs::write(dir.join(&sha), b"picture").unwrap();
        let att = Attachment {
            file: sha.clone(),
            name: "a.png".into(),
            ..Default::default()
        };
        for addr in [gone, other] {
            a.files
                .upload_soon(&att, &Remote::SignedOut(addr.to_string()));
        }
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(Ok(())).unwrap();
        a.deleting_ws = Some(DeletingWs {
            rx,
            file: "workspace-gone-up.json".into(),
            name: "Gone".into(),
            addr: gone.into(),
            device: "dev-gone-up".into(),
        });
        a.deleting_ws_tick();
        assert!(!a
            .files
            .is_waiting_for(&sha, &Remote::SignedOut(gone.to_string())));
        assert!(a
            .files
            .is_waiting_for(&sha, &Remote::SignedOut(other.to_string())));
        assert_eq!(
            a.files.waiting().count(),
            1,
            "kept in the cache for the other"
        );
    }

    /// Deleting the open workspace drops what waited to go up to its
    /// server, as for one deleted after switching.
    #[test]
    fn deleting_the_open_workspace_leaves_no_uploads_waiting() {
        use super::super::files::Remote;
        let mut a = App::build(None, Some(Data::seed()));
        let addr = "127.0.0.1:1/w/open-up";
        a.data.extra.shared = Some(SharedCfg {
            folder: String::new(),
            device: "dev-open-up".into(),
            tag: 1,
            server: Some(addr.into()),
        });
        let dir = a.files.dir().to_path_buf();
        wb_fs::create_dir_all(&dir).unwrap();
        let sha = "d".repeat(64);
        wb_fs::write(dir.join(&sha), b"picture").unwrap();
        let att = Attachment {
            file: sha.clone(),
            name: "a.png".into(),
            ..Default::default()
        };
        let remote = a.media_remote();
        assert_eq!(remote, Remote::SignedOut(addr.into()));
        a.files.upload_soon(&att, &remote);
        assert!(a.files.is_waiting(&sha));
        a.leave_deleted_workspace();
        assert!(!a.files.is_waiting(&sha));
    }
}
