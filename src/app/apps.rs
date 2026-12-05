// Apps, as Slack's sidebar has them: what is connected to the workspace on
// a team server, listed under Direct Messages (shell/side_apps.rs), and the
// Add apps window behind the section's "+".
//
// An app here is one of what the server already runs (integrations.rs,
// mcp_keys.rs, github.rs): a channel's incoming or outgoing webhook, a
// slash command, one of my MCP keys, or a service the server connects to
// (GitHub, Figma). There is no app store: each kind leads to the window it is
// made in.

use super::icons::line_icon;
use super::*;

/// What an app in the sidebar is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum AppKind {
    Incoming,
    Outgoing,
    Command,
    Mcp,
    /// GitHub's subscriptions (github.rs)
    Github,
    /// Figma files' comments (figma.rs)
    Figma,
}

impl AppKind {
    pub(super) fn icon(self) -> Icon {
        match self {
            AppKind::Incoming | AppKind::Outgoing => Icon::Robot,
            AppKind::Command => Icon::Bolt,
            AppKind::Mcp => Icon::Link,
            AppKind::Github => Icon::Connector,
            AppKind::Figma => Icon::Shapes,
        }
    }
}

/// One row of the sidebar's Apps.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct SideApp {
    pub kind: AppKind,
    /// What it is called: the webhook's or key's name, "/deploy".
    pub name: String,
    /// Under the name: the webhook's channel, or "MCP" (not translated
    /// when it is a channel).
    pub sub: Option<String>,
    /// A webhook's channel.
    pub channel: Option<u64>,
}

/// The kinds Add apps offers: (name, what it does, only owners and admins).
/// Services the server connects to itself (GitHub, Figma) come first.
const ADD_APPS: [(AppKind, &str, &str, bool); 6] = [
    (
        AppKind::Github,
        "GitHub",
        "Pull requests from your repositories in a channel",
        false,
    ),
    (
        AppKind::Figma,
        "Figma",
        "New comments on your Figma files in a channel",
        false,
    ),
    (
        AppKind::Incoming,
        "Incoming webhook",
        "Another service posts messages to a channel",
        true,
    ),
    (
        AppKind::Outgoing,
        "Outgoing webhook",
        "A channel's messages go to another service",
        true,
    ),
    (
        AppKind::Command,
        "Slash command",
        "\"/name\" in any message box asks another service",
        true,
    ),
    (
        AppKind::Mcp,
        "Claude Code (MCP)",
        "Let an AI tool use this workspace as you",
        false,
    ),
];

impl App {
    /// The sidebar's apps: webhooks (owners and admins are told them),
    /// slash commands, then my MCP keys; each kind by name.
    pub(super) fn side_apps(&self) -> Vec<SideApp> {
        let (hooks, commands) = self.sync_rt.integrations.clone().unwrap_or_default();
        let mut out: Vec<SideApp> = hooks
            .iter()
            .filter_map(|h| {
                let kind = match h.kind.as_str() {
                    "in" => AppKind::Incoming,
                    "out" => AppKind::Outgoing,
                    _ => return None,
                };
                let c = self.data.channels.iter().find(|c| c.id == h.channel)?;
                Some(SideApp {
                    kind,
                    name: h.name.clone(),
                    sub: Some(format!("#{}", c.name)),
                    channel: Some(h.channel),
                })
            })
            .collect();
        out.sort_by_key(|a| a.name.to_lowercase());
        let mut cmds: Vec<SideApp> = commands
            .iter()
            .map(|c| SideApp {
                kind: AppKind::Command,
                name: format!("/{}", c.name),
                sub: None,
                channel: None,
            })
            .collect();
        cmds.sort_by_key(|a| a.name.clone());
        out.extend(cmds);
        let mut keys: Vec<SideApp> = self
            .sync_rt
            .mcp_keys
            .iter()
            .flatten()
            .map(|k| SideApp {
                kind: AppKind::Mcp,
                name: k.name.clone(),
                sub: Some("MCP".into()),
                channel: None,
            })
            .collect();
        keys.sort_by_key(|a| a.name.to_lowercase());
        out.extend(keys);
        // Figma, then GitHub, once something of them is set up in the workspace
        if self
            .sync_rt
            .figma
            .as_ref()
            .is_some_and(|f| !f.accounts.is_empty() || !f.subs.is_empty())
        {
            out.insert(
                0,
                SideApp {
                    kind: AppKind::Figma,
                    name: "Figma".into(),
                    sub: None,
                    channel: None,
                },
            );
        }
        if self
            .sync_rt
            .github
            .as_ref()
            .is_some_and(|g| !g.accounts.is_empty() || !g.subs.is_empty())
        {
            out.insert(
                0,
                SideApp {
                    kind: AppKind::Github,
                    name: "GitHub".into(),
                    sub: None,
                    channel: None,
                },
            );
        }
        out
    }

    /// The channel a new webhook goes in first: the channel open in Chat,
    /// else the first one I can see.
    pub(super) fn default_app_channel(&self) -> Option<u64> {
        let open = self
            .chat
            .open
            .and_then(|id| self.data.channels.iter().find(|c| c.id == id))
            .filter(|c| c.kind == ChannelKind::Channel && self.can_see(c))
            .map(|c| c.id);
        open.or_else(|| {
            self.data
                .channels
                .iter()
                .find(|c| c.kind == ChannelKind::Channel && self.can_see(c))
                .map(|c| c.id)
        })
    }

    /// Open the Integrations window on channel `ch` with a channel picker.
    fn open_integrations(&mut self, ch: u64) {
        if let Some(net) = &self.sync_rt.net {
            net.send(wb_net::Msg::Integrations);
        }
        self.modal = Some(Modal::Integrations {
            channel: ch,
            form: Box::new(super::integrations::IntegrationForm {
                pick: true,
                ..Default::default()
            }),
        });
    }

    /// Open where an app is set up: its channel's Integrations, or MCP
    /// connections in Settings.
    pub(super) fn open_side_app(&mut self, app: &SideApp) {
        match app.kind {
            AppKind::Mcp => self.open_settings("MCP connections"),
            AppKind::Github => self.open_github(),
            AppKind::Figma => self.open_figma(),
            _ => {
                if let Some(ch) = app.channel.or_else(|| self.default_app_channel()) {
                    self.open_integrations(ch);
                }
            }
        }
    }

    /// A "Channel" picker over the channels I can see.
    pub(super) fn app_channel_picker(&mut self, ui: &mut Ui, ch: &mut u64) {
        let chans: Vec<(u64, String)> = self
            .data
            .channels
            .iter()
            .filter(|c| c.kind == ChannelKind::Channel && self.can_see(c))
            .map(|c| (c.id, format!("#{}", c.name)))
            .collect();
        let cur = chans
            .iter()
            .find(|c| c.0 == *ch)
            .map(|c| c.1.clone())
            .unwrap_or_else(|| tr("choose").into());
        ui.horizontal(|ui| {
            ui.label(tr("Channel"));
            let r = egui::ComboBox::from_id_salt("apps_channel")
                .selected_text(cur)
                .show_ui(ui, |ui| {
                    for (id, name) in &chans {
                        ui.selectable_value(ch, *id, name);
                    }
                })
                .response;
            name_it(&r, "Integrations channel");
        });
    }

    /// The Add apps window. True when it should close.
    pub(super) fn add_apps_body(&mut self, ui: &mut Ui, t: &Theme) -> bool {
        ui.label(
            RichText::new(tr("Connect other services and tools to this workspace.")).color(t.text2),
        );
        ui.add_space(8.0);
        let manage = self.i_manage();
        let w = ui.available_width();
        let mut chose = None;
        for (kind, name, note, admin) in ADD_APPS {
            let off = admin && !manage;
            let (r, resp) = ui.allocate_exact_size(
                vec2(w, 52.0),
                if off { Sense::hover() } else { Sense::click() },
            );
            name_it(&resp, name);
            let p = ui.painter();
            if resp.hovered() && !off {
                p.rect_filled(r, 6.0, crate::widgets::hover_fill(ui));
            }
            let (fg, sub) = if off {
                (t.text3, t.text3)
            } else {
                (t.text, t.text2)
            };
            let c = pos2(r.left() + 22.0, r.center().y);
            p.circle_filled(c, 15.0, t.hover);
            line_icon(p, kind.icon(), c, fg);
            p.text(
                pos2(r.left() + 46.0, r.top() + 17.0),
                Align2::LEFT_CENTER,
                tr(name),
                FontId::proportional(14.0),
                fg,
            );
            p.text(
                pos2(r.left() + 46.0, r.bottom() - 16.0),
                Align2::LEFT_CENTER,
                tr(note),
                FontId::proportional(12.0),
                sub,
            );
            if !off {
                line_icon(
                    p,
                    Icon::ChevronRight,
                    pos2(r.right() - 16.0, r.center().y),
                    t.text3,
                );
            }
            if resp
                .on_hover_cursor(if off {
                    egui::CursorIcon::Default
                } else {
                    egui::CursorIcon::PointingHand
                })
                .clicked()
            {
                chose = Some(kind);
            }
        }
        if !manage {
            ui.add_space(6.0);
            ui.label(
                RichText::new(tr(
                    "Webhooks and slash commands are set up by an owner or admin of a team server.",
                ))
                .small()
                .color(t.text3),
            );
        }
        match chose {
            Some(AppKind::Mcp) => {
                self.open_settings("MCP connections");
                return true;
            }
            Some(AppKind::Github) => self.open_github(),
            Some(AppKind::Figma) => self.open_figma(),
            Some(_) => match self.default_app_channel() {
                Some(ch) => self.open_integrations(ch),
                None => self.toast(tr("Make a channel first.")),
            },
            None => {}
        }
        false
    }
}
