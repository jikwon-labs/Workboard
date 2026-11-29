// The sidebar's Apps under Direct Messages (shell/side_apps.rs, apps.rs):
// what it lists, where its rows lead, and the Add apps window behind its
// "+".

use super::*;

/// On a team server, as `role`, with an incoming webhook "CI" in #general,
/// a slash command /deploy and an MCP key "Laptop".
fn with_apps(role: &str) -> (Ui1, u64) {
    let mut h = Ui1::new();
    h.app.data.extra.shared = Some(crate::sync::SharedCfg {
        folder: String::new(),
        device: "dev1".into(),
        tag: 1,
        server: Some("https://wb.example.com/w/ab12".into()),
    });
    let me = h.app.data.me;
    if let Some(m) = h.app.data.members.iter_mut().find(|m| m.id == me) {
        m.role = role.into();
    }
    let cid = h.channel_id("general");
    let manages = role == "Owner" || role == "Admin";
    h.app.sync_rt.integrations = Some((
        if manages {
            vec![wb_net::HookInfo {
                token: "tok123".into(),
                kind: "in".into(),
                channel: cid,
                name: "CI".into(),
                ..Default::default()
            }]
        } else {
            vec![]
        },
        vec![wb_net::CommandInfo {
            name: "deploy".into(),
            description: "Ship it".into(),
            url: String::new(),
        }],
    ));
    h.app.sync_rt.mcp_keys = Some(vec![wb_net::McpKeyInfo {
        id: 1,
        name: "Laptop".into(),
        ..Default::default()
    }]);
    h.settle();
    (h, cid)
}

#[test]
fn sidebar_apps_list_webhooks_commands_and_keys() {
    let (mut h, cid) = with_apps("Owner");
    h.scroll_into_view("Laptop");
    assert!(h.has("CI") && h.has("/deploy") && h.has("Laptop"));
    // a webhook opens its channel's Integrations, with a channel picker
    h.click_side("CI", false);
    match &h.app.modal {
        Some(Modal::Integrations { channel, form }) => {
            assert_eq!(*channel, cid);
            assert!(form.pick);
        }
        m => panic!("expected Integrations, got {:?}", m.is_some()),
    }
    assert!(h.has("Integrations channel") && h.has("Copy address CI"));
    h.key(egui::Key::Escape);
    // an MCP key opens MCP connections in Settings
    h.click_side("Laptop", false);
    assert_eq!(h.app.section, Section::Settings);
    assert_eq!(h.app.settings_tab, crate::app::settings::SettingsTab::Mcp);
}

#[test]
fn add_apps_leads_to_each_kind() {
    let (mut h, cid) = with_apps("Owner");
    h.click_side("Sidebar Add apps", false);
    assert!(matches!(h.app.modal, Some(Modal::AddApps)));
    assert!(h.has("Incoming webhook") && h.has("Slash command"));
    h.click("Outgoing webhook");
    assert!(matches!(
        h.app.modal,
        Some(Modal::Integrations { channel, .. }) if channel == cid
    ));
    assert!(h.has("Add outgoing webhook"));
    h.key(egui::Key::Escape);
    h.click_side("Sidebar Add apps", false);
    h.click("Claude Code (MCP)");
    assert!(h.app.modal.is_none());
    assert_eq!(h.app.section, Section::Settings);
    assert_eq!(h.app.settings_tab, crate::app::settings::SettingsTab::Mcp);
}

#[test]
fn members_see_commands_and_add_only_mcp_keys() {
    let (mut h, _) = with_apps("Member");
    h.scroll_into_view("/deploy");
    assert!(!h.has("CI"), "members aren't told the webhooks");
    // a command shows what it does
    h.click_side("/deploy", false);
    assert!(matches!(h.app.modal, Some(Modal::Integrations { .. })));
    assert!(!h.painted_text("Ship it").is_empty());
    assert!(!h.has("Add command"));
    h.key(egui::Key::Escape);
    // webhooks and commands are for owners and admins
    h.click_side("Sidebar Add apps", false);
    h.click("Incoming webhook");
    assert!(matches!(h.app.modal, Some(Modal::AddApps)));
    h.click("Claude Code (MCP)");
    assert_eq!(h.app.section, Section::Settings);
}

#[test]
fn apps_show_only_on_a_server_and_can_be_hidden() {
    let mut h = Ui1::new();
    assert!(
        !h.has("Sidebar Add apps"),
        "nothing to connect without a server"
    );
    let (mut h, _) = with_apps("Owner");
    assert!(h.has("Sidebar Add apps"));
    h.app.data.extra.hidden_nav.push("Apps".into());
    h.settle();
    assert!(!h.has("Sidebar Add apps"));
}
