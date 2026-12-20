// Settings > MCP connections: keys that let an AI tool such as Claude Code
// reach the workspace on the team server as me (server/src/mcp.rs). A key
// reads, or also writes; it never deletes. Its secret is shown once, right
// after it is made, with the line that adds it to Claude Code and the
// settings that add it to Codex. Turning a key off ends it at once.

use super::*;
use wb_net::McpKeyInfo;

/// What is typed for a new key.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct McpForm {
    pub name: String,
    pub write: bool,
}

/// The `claude mcp add` line for a key at `addr`.
pub(super) fn claude_command(addr: &str, key: &str) -> String {
    format!(
        "claude mcp add --transport http workboard {} --header \"Authorization: Bearer {}\"",
        addr, key
    )
}

/// The `~/.codex/config.toml` lines for a key at `addr`. `codex mcp add`
/// can only read a key from an environment variable, so the header goes
/// straight into Codex's settings, as `claude mcp add` keeps it in Claude's.
pub(super) fn codex_settings(addr: &str, key: &str) -> String {
    format!(
        "[mcp_servers.workboard]\nurl = \"{}\"\nhttp_headers = {{ Authorization = \"Bearer {}\" }}",
        addr, key
    )
}

impl App {
    /// The server's /mcp address (empty off a server).
    pub(super) fn mcp_address(&self) -> String {
        self.data
            .extra
            .shared
            .as_ref()
            .and_then(|c| c.server.clone())
            .and_then(|a| wb_net::http_address(&a, "/mcp"))
            .unwrap_or_default()
    }

    /// The MCP connections section of Settings.
    pub(super) fn mcp_settings(&mut self, ui: &mut Ui) {
        let t = self.t();
        ui.set_max_width(ui.available_width().min(640.0));
        ui.label(
            RichText::new(tr("Let an AI tool such as Claude Code use this workspace as you. It sees what you see. A key that may write can make and change tasks, messages, docs and whiteboards. Nothing can be deleted through it."))
                .color(t.text2),
        );
        ui.add_space(12.0);
        if !self.on_server() {
            ui.label(
                RichText::new(tr(
                    "MCP connections work on a team server. Set one up in Work together.",
                ))
                .color(t.text3),
            );
            return;
        }
        let addr = self.mcp_address();
        field_label(ui, &t, tr("Server address"));
        ui.horizontal(|ui| {
            ui.label(RichText::new(&addr).monospace());
            let c = ui.small_button(tr("Copy"));
            name_it(&c, "Copy MCP address");
            if c.clicked() {
                ui.ctx().copy_text(addr.clone());
                self.toast(tr("Copied"));
            }
        });
        ui.add_space(14.0);

        // the key just made: shown this once
        if let Some(secret) = self.sync_rt.mcp_secret.clone() {
            egui::Frame::new()
                .fill(t.selected_bg)
                .corner_radius(8.0)
                .inner_margin(12.0)
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(tr("Copy this key now. It won't be shown again.")).strong(),
                    );
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(&secret).monospace().small());
                        let c = ui.small_button(tr("Copy key"));
                        name_it(&c, "Copy MCP key");
                        if c.clicked() {
                            ui.ctx().copy_text(secret.clone());
                            self.toast(tr("Copied"));
                        }
                    });
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(tr("To add it to Claude Code, run this in a terminal:"))
                            .color(t.text2),
                    );
                    let cmd = claude_command(&addr, &secret);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(&cmd).monospace().small());
                    });
                    let c = ui.button(tr("Copy command"));
                    name_it(&c, "Copy Claude Code command");
                    if c.clicked() {
                        ui.ctx().copy_text(cmd.clone());
                        self.toast(tr("Copied"));
                    }
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(tr("To add it to Codex, put this in ~/.codex/config.toml:"))
                            .color(t.text2),
                    );
                    let codex = codex_settings(&addr, &secret);
                    ui.label(RichText::new(&codex).monospace().small());
                    let c = ui.button(tr("Copy settings"));
                    name_it(&c, "Copy Codex settings");
                    if c.clicked() {
                        ui.ctx().copy_text(codex.clone());
                        self.toast(tr("Copied"));
                    }
                    ui.add_space(8.0);
                    let d = ui.button(tr("Done"));
                    name_it(&d, "Hide the new MCP key");
                    if d.clicked() {
                        self.sync_rt.mcp_secret = None;
                    }
                });
            ui.add_space(14.0);
        }

        // keys are made and turned off by the server: without a connection
        // (signed out, or the address just changed) nothing would be sent
        let can_send = self.sync_rt.net.is_some();
        ui.label(RichText::new(tr("New key")).strong());
        ui.add_space(4.0);
        if !can_send {
            ui.label(
                RichText::new(tr(
                    "Not connected to the team server. Keys can be made and turned off once it is.",
                ))
                .color(super::together::WARN),
            );
            ui.add_space(4.0);
        }
        ui.horizontal(|ui| {
            let n = ui.add(
                field(&mut self.sync_rt.mcp_form.name)
                    .hint_text(tr("Name, like Claude Code on my MacBook"))
                    .desired_width(260.0),
            );
            name_field(&n, "MCP key name");
        });
        ui.horizontal(|ui| {
            let r = radio(ui, !self.sync_rt.mcp_form.write, tr("Reads only"));
            name_it(&r, "MCP key read only");
            if r.clicked() {
                self.sync_rt.mcp_form.write = false;
            }
            let r = radio(ui, self.sync_rt.mcp_form.write, tr("Read and write"));
            name_it(&r, "MCP key read and write");
            if r.clicked() {
                self.sync_rt.mcp_form.write = true;
            }
        });
        ui.add_space(4.0);
        let b = ui
            .add_enabled_ui(can_send, |ui| primary_button(ui, &t, tr("Create key")))
            .inner;
        name_it(&b, "Create MCP key");
        if b.clicked() {
            // what was typed stays until it can go
            if let Some(net) = &self.sync_rt.net {
                let form = std::mem::take(&mut self.sync_rt.mcp_form);
                net.send(wb_net::Msg::McpKeyAdd {
                    name: form.name.trim().to_string(),
                    write: form.write,
                });
            }
        }
        ui.add_space(18.0);

        ui.label(RichText::new(tr("Your keys")).strong());
        ui.add_space(4.0);
        let Some(keys) = self.sync_rt.mcp_keys.clone() else {
            ui.label(
                RichText::new(tr(
                    "Asking the server... If nothing shows up, the server may need an update.",
                ))
                .color(t.text3),
            );
            return;
        };
        if keys.is_empty() {
            ui.label(RichText::new(tr("No keys yet.")).color(t.text3));
            return;
        }
        for k in &keys {
            self.mcp_key_row(ui, &t, k);
        }
    }

    fn mcp_key_row(&mut self, ui: &mut Ui, t: &Theme, k: &McpKeyInfo) {
        ui.horizontal(|ui| {
            ui.label(RichText::new(&k.name).strong());
            ui.label(
                RichText::new(if k.write {
                    tr("Read and write")
                } else {
                    tr("Reads only")
                })
                .small()
                .color(t.text2),
            );
            let used = match k.used {
                Some(u) => trf!("Last used {}", crate::widgets::fmt_ago(u / 1000)),
                None => tr("Never used").into(),
            };
            ui.label(RichText::new(used).small().color(t.text3));
            let can_send = self.sync_rt.net.is_some();
            let off = ui.add_enabled(can_send, egui::Button::new(tr("Turn off")).small());
            name_it(&off, &format!("Turn off MCP key {}", k.name));
            if off.clicked() {
                // "Key turned off" once the server's list comes back without it
                if let Some(net) = &self.sync_rt.net {
                    net.send(wb_net::Msg::McpKeyRemove { id: k.id });
                    self.sync_rt.mcp_turning_off = Some((k.id, k.name.clone()));
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_claude_code_line_names_the_address_and_key() {
        assert_eq!(
            claude_command("https://wb.example.com/mcp", "wbm_1"),
            "claude mcp add --transport http workboard https://wb.example.com/mcp --header \"Authorization: Bearer wbm_1\""
        );
    }

    #[test]
    fn the_codex_settings_name_the_address_and_key() {
        assert_eq!(
            codex_settings("https://wb.example.com/mcp", "wbm_1"),
            "[mcp_servers.workboard]\nurl = \"https://wb.example.com/mcp\"\nhttp_headers = { Authorization = \"Bearer wbm_1\" }"
        );
    }
}
