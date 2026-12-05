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

/// GitHub as the server tells it: "chagok-teams" connected with two
/// repositories (owners and admins are told them), #general subscribed.
fn github_info(h: &Ui1, manages: bool) -> wb_net::GithubInfo {
    wb_net::GithubInfo {
        ready: true,
        install_url: "https://github.com/apps/workboard/installations/new".into(),
        accounts: vec![wb_net::GithubAccount {
            id: 7,
            login: "chagok-teams".into(),
            repos: if manages {
                vec!["chagok-teams/web".into(), "chagok-teams/app".into()]
            } else {
                vec![]
            },
        }],
        subs: vec![wb_net::GithubSub {
            channel: h.channel_id("general"),
            repo: "chagok-teams/web".into(),
            features: vec!["pulls".into()],
        }],
    }
}

#[test]
fn add_apps_opens_github_with_its_accounts_and_subscriptions() {
    let (mut h, _) = with_apps("Owner");
    h.click_side("Sidebar Add apps", false);
    h.click("GitHub");
    assert!(matches!(h.app.modal, Some(Modal::Github)));
    // the server hasn't answered yet
    assert!(!h.painted_text("Asking the server...").is_empty());
    h.app.github_info_now(github_info(&h, true));
    h.settle();
    assert!(!h.painted_text("chagok-teams").is_empty());
    assert!(!h.painted_text("2 repositories").is_empty());
    assert!(h.has("Connect GitHub"));
    assert!(h.has("Disconnect GitHub chagok-teams"));
    assert!(h.has("Unsubscribe chagok-teams/web in #general"));
    // the server's sign-in page opens in the browser and the window waits
    h.app
        .github_link_now("https://github.com/login/oauth/authorize?client_id=x&state=y".into());
    h.settle();
    assert!(h.app.sync_rt.github_wait.is_some());
    assert!(h.app.sync_rt.github_open.is_none(), "opened");
    assert!(!h.painted_text("Waiting for GitHub...").is_empty());
    // another account came: connected
    let mut info = github_info(&h, true);
    info.accounts.push(wb_net::GithubAccount {
        id: 8,
        login: "jikwon-labs".into(),
        repos: vec!["jikwon-labs/Workboard".into()],
    });
    h.app.github_info_now(info);
    h.settle();
    assert!(h.app.sync_rt.github_wait.is_none());
    assert!(!h.painted_text("jikwon-labs").is_empty());
    // a page somewhere else than GitHub isn't opened
    h.app.github_link_now("https://example.com/phish".into());
    assert!(h.app.sync_rt.github_open.is_none());
}

#[test]
fn members_see_github_subscriptions_but_dont_change_them() {
    let (mut h, _) = with_apps("Member");
    h.app.sync_rt.github = Some(github_info(&h, false));
    h.settle();
    // in the sidebar once something of it is set up
    h.scroll_into_view("GitHub");
    h.click_side("GitHub", false);
    assert!(matches!(h.app.modal, Some(Modal::Github)));
    assert!(!h.painted_text("chagok-teams/web").is_empty());
    assert!(!h.has("Connect GitHub"));
    assert!(!h.has("Unsubscribe chagok-teams/web in #general"));
    assert!(!h
        .painted_text("Owners and admins connect GitHub and subscribe channels.")
        .is_empty());
}

#[test]
fn a_server_without_github_says_so() {
    let (mut h, _) = with_apps("Owner");
    h.app.sync_rt.github = Some(wb_net::GithubInfo::default());
    h.settle();
    assert!(!h.has("GitHub"), "nothing set up: not in the sidebar");
    h.app.open_github();
    h.settle();
    assert!(!h.has("Connect GitHub"));
    assert!(!h
        .painted_text(
            "This server doesn't have a GitHub app set up yet. The person who runs the server sets it up."
        )
        .is_empty());
}

#[test]
fn the_slash_list_says_what_github_does() {
    let (mut h, _) = with_apps("Owner");
    if let Some((_, commands)) = h.app.sync_rt.integrations.as_mut() {
        commands.push(wb_net::CommandInfo {
            name: "github".into(),
            description: crate::app::github::GITHUB_DESCRIPTION.into(),
            url: String::new(),
        });
    }
    let choices = h.app.slash_choices("/git");
    assert_eq!(choices.len(), 1);
    assert_eq!(choices[0].0, "github");
    assert_eq!(choices[0].1, tr(crate::app::github::GITHUB_DESCRIPTION));
}

fn figma_info(h: &Ui1) -> wb_net::FigmaInfo {
    wb_net::FigmaInfo {
        ready: true,
        accounts: vec![wb_net::FigmaAccount {
            member: h.app.data.me,
            handle: "ann.figma".into(),
        }],
        subs: vec![wb_net::FigmaSub {
            channel: h.channel_id("general"),
            file_key: "HomeFile1234567890".into(),
            file_name: "Home screen".into(),
            features: vec!["mentions".into()],
        }],
    }
}

#[test]
fn add_apps_opens_figma_and_connect_waits_for_my_account() {
    let (mut h, _) = with_apps("Owner");
    h.click_side("Sidebar Add apps", false);
    h.click("Figma");
    assert!(matches!(h.app.modal, Some(Modal::Figma)));
    h.app.figma_info_now(wb_net::FigmaInfo {
        ready: true,
        ..Default::default()
    });
    h.settle();
    assert!(h.has("Connect Figma"));
    assert!(!h
        .painted_text("No Figma account is connected yet.")
        .is_empty());
    h.app
        .figma_link_now("https://www.figma.com/oauth?client_id=x&state=y".into());
    h.settle();
    assert!(h.app.sync_rt.figma_wait.is_some());
    assert!(!h.painted_text("Waiting for Figma...").is_empty());
    h.app.figma_info_now(figma_info(&h));
    h.settle();
    assert!(h.app.sync_rt.figma_wait.is_none(), "my account came");
    assert!(!h.painted_text("ann.figma").is_empty());
    assert!(!h.painted_text("Mentions only").is_empty());
    assert!(h.has("Disconnect my Figma account"));
    assert!(h.has("Unsubscribe Home screen in #general"));
    // only Figma's own pages are opened
    h.app
        .figma_link_now("https://figma.example.com/oauth".into());
    assert!(h.app.sync_rt.figma_open.is_none());
}

#[test]
fn members_see_figma_subscriptions_in_the_sidebar_but_dont_change_them() {
    let (mut h, _) = with_apps("Member");
    let mut info = figma_info(&h);
    info.accounts[0].member = 999;
    h.app.sync_rt.figma = Some(info);
    h.settle();
    h.scroll_into_view("Figma");
    h.click_side("Figma", false);
    assert!(matches!(h.app.modal, Some(Modal::Figma)));
    assert!(!h.painted_text("Home screen").is_empty());
    assert!(!h.has("Connect Figma"));
    assert!(!h.has("Unsubscribe Home screen in #general"));
    assert!(!h.has("Disconnect my Figma account"), "not mine");
}

#[test]
fn the_slash_list_says_what_figma_does() {
    let (mut h, _) = with_apps("Owner");
    if let Some((_, commands)) = h.app.sync_rt.integrations.as_mut() {
        commands.push(wb_net::CommandInfo {
            name: "figma".into(),
            description: crate::app::figma::FIGMA_DESCRIPTION.into(),
            url: String::new(),
        });
    }
    let choices = h.app.slash_choices("/fig");
    assert_eq!(choices.len(), 1);
    assert_eq!(choices[0].1, tr(crate::app::figma::FIGMA_DESCRIPTION));
}
