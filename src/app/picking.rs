// Choosing files: to send, for a task, a profile photo, the bot's icon, a
// Slack export. On the Mac and Windows the system picker blocks and answers
// at once; on iPad it opens over the app and answers later, so what the
// choice is for is kept here until it comes (`finish_pick`, every frame).

use super::*;
use crate::media;
use crate::os::PickKind;

/// What a chosen file is for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Then {
    /// sent in the channel's message box, or the thread's
    Chat {
        thread: bool,
    },
    /// attached to a task
    Task(u64),
    /// put on a whiteboard (pictures and PDFs)
    Whiteboard(u64),
    ProfilePhoto,
    BotIcon,
    SlackExport,
}

impl Then {
    fn kind(self) -> PickKind {
        match self {
            Then::Chat { .. } | Then::Task(_) | Then::Whiteboard(_) => PickKind::Files,
            Then::ProfilePhoto | Then::BotIcon => PickKind::Picture,
            Then::SlackExport => PickKind::Zip,
        }
    }
}

impl App {
    /// Open the picker for `then`.
    pub(super) fn pick(&mut self, then: Then) {
        if crate::os::start_pick(then.kind()) {
            self.picking = Some(then);
            return;
        }
        let paths = match then {
            Then::Chat { .. } | Then::Task(_) => media::pick_files(),
            #[cfg(not(test))]
            Then::Whiteboard(_) => media::pick_board_files(),
            #[cfg(test)]
            Then::Whiteboard(_) => media::PICKED_BOARD_FILES.with(|p| p.take()),
            Then::ProfilePhoto => media::pick_picture(tr("Choose a profile photo"))
                .into_iter()
                .collect(),
            Then::BotIcon => media::pick_picture(tr("Choose an icon for the bot"))
                .into_iter()
                .collect(),
            Then::SlackExport => slack::pick_export().into_iter().collect(),
        };
        self.picked(then, paths);
    }

    /// Once a frame: the iPad picker's choice, when it has come.
    pub(super) fn finish_pick(&mut self) {
        if let Some(paths) = crate::os::take_picked() {
            if let Some(then) = self.picking.take() {
                self.picked(then, paths);
            }
        }
    }

    fn picked(&mut self, then: Then, paths: Vec<PathBuf>) {
        match then {
            Then::Chat { thread } => {
                for f in paths {
                    self.add_media(thread, Some(f), None);
                }
            }
            Then::Task(tid) => {
                for f in paths {
                    self.add_task_file(tid, f);
                }
            }
            Then::Whiteboard(wid) => {
                if !paths.is_empty() {
                    self.wb_add_files(wid, paths, None);
                }
            }
            Then::ProfilePhoto => {
                if let Some(p) = paths.first() {
                    self.use_profile_photo(p);
                }
            }
            Then::BotIcon => {
                if let Some(p) = paths.first() {
                    self.use_bot_icon(p);
                }
            }
            Then::SlackExport => {
                if let Some(p) = paths.first() {
                    self.open_slack_export(p);
                }
            }
        }
    }
}
