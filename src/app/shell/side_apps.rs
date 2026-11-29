// The sidebar's Apps, under Direct Messages as in Slack: the webhooks,
// slash commands and MCP keys connected on a team server (apps.rs), and a
// "+" that opens Add apps.

use super::*;
use crate::app::icons::line_icon;

impl App {
    pub(super) fn sidebar_apps(&mut self, ui: &mut Ui, tc: Color32, filter: &str) {
        // apps live on a team server; a sidebar filter (unread, DMs...)
        // isn't about them
        if !self.on_server() || !filter.is_empty() || self.hidden("Apps") {
            return;
        }
        let apps = self.side_apps();
        let (folded, hs) = self.side_header(ui, "Apps", &[("+", "Add apps")], 0);
        if hs[0].clicked() {
            self.modal = Some(Modal::AddApps);
        }
        if !self.fold_shows(folded, filter) {
            return;
        }
        for app in apps {
            if !self.matches_search(&app.name) {
                continue;
            }
            let icon = app.kind.icon();
            let r = self.side_row(
                ui,
                0.0,
                false,
                |p, c| line_icon(p, icon, c, tc),
                &app.name,
                app.sub.as_deref(),
                None,
                false,
            );
            if r.clicked() {
                self.open_side_app(&app);
            }
        }
    }
}
