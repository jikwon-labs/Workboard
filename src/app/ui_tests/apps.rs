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

/// A GitHub message in channel `cid`, posted for `me` (the subscriber) as
/// the server posts it (server/src/github.rs `Note::text`).
fn github_message(me: u64, id: u64, text: &str, ts: i64) -> Message {
    let mut m: Message =
        serde_json::from_value(serde_json::json!({"id": id, "author": me, "text": text, "ts": ts}))
            .unwrap();
    m.bot = Some("GitHub".into());
    m
}

/// Whether GitHub's mark has been drawn (it is made into a texture the
/// first time it is shown).
fn mark_drawn(h: &Ui1) -> bool {
    h.ctx
        .tex_manager()
        .read()
        .allocated()
        .any(|(_, meta)| meta.name == "github-mark")
}

/// GitHub's messages show GitHub's mark, not the photo of whoever
/// subscribed the channel; another app's message doesn't.
#[test]
fn githubs_messages_show_githubs_mark() {
    let mut h = Ui1::new();
    let cid = h.channel_id("general");
    let me = h.app.data.me;
    let now = now_ts();
    let mut other = github_message(me, 92_001, "Build passed", now - 60);
    other.bot = Some("CI".into());
    h.app
        .data
        .channels
        .iter_mut()
        .find(|c| c.id == cid)
        .unwrap()
        .messages
        .push(other);
    h.app.section = Section::Chat;
    h.app.chat.open = Some(cid);
    h.settle();
    assert!(!mark_drawn(&h), "another app's message keeps its own look");
    h.app
        .data
        .channels
        .iter_mut()
        .find(|c| c.id == cid)
        .unwrap()
        .messages
        .push(github_message(
            me,
            92_002,
            "**Pull request opened** · chagok-teams/web\n[#7 Tidy the sign-in page](https://github.com/chagok-teams/web/pull/7)\nby wlrnjs",
            now - 30,
        ));
    h.settle();
    assert!(mark_drawn(&h));
}

/// A GitHub card message as the server posts it: the text older apps show
/// and the card (server/src/github.rs `Note::card`).
fn github_card_message(me: u64, id: u64, card: GithubCard, ts: i64) -> Message {
    let mut m = github_message(
        me,
        id,
        &format!(
            "**{}** · {}\n[#{} {}]({})",
            card.kind, card.repo, card.number, card.title, card.url
        ),
        ts,
    );
    m.github = Some(card);
    m
}

fn card(kind: &str, item: &str, n: u64, title: &str, by: &str, body: &str) -> GithubCard {
    let repo = "chagok-teams/chagok-app";
    let path = if item == "issue" { "issues" } else { "pull" };
    GithubCard {
        kind: kind.into(),
        item: item.into(),
        repo: repo.into(),
        number: n,
        title: title.into(),
        url: format!("https://github.com/{repo}/{path}/{n}"),
        by: by.into(),
        body: body.into(),
    }
}

/// A GitHub message with a card shows the card in place of its text: what
/// happened and who, the number and title, and the repository. The title
/// opens the pull request on GitHub.
#[test]
fn a_github_card_shows_what_happened_and_its_title_opens_it() {
    let mut h = Ui1::new();
    let cid = h.channel_id("general");
    let me = h.app.data.me;
    let c = card("merged", "pull", 42, "Tidy the sign-in page", "octocat", "");
    h.app
        .data
        .channels
        .iter_mut()
        .find(|c| c.id == cid)
        .unwrap()
        .messages
        .push(github_card_message(me, 94_001, c, now_ts() - 30));
    h.app.section = Section::Chat;
    h.app.chat.open = Some(cid);
    h.settle();
    assert!(!h.painted_text("Pull request merged by ").is_empty());
    assert!(!h.painted_text("chagok-teams/chagok-app").is_empty());
    assert!(
        h.painted_text("**merged**").is_empty(),
        "the text older apps show isn't drawn"
    );
    let (title, _) = h.painted_text("#42 Tidy the sign-in page")[0];
    h.click_at(title.center());
    assert_eq!(
        h.opened.as_deref(),
        Some("https://github.com/chagok-teams/chagok-app/pull/42")
    );
    // who did it, and the repository, open on GitHub too
    let (who, _) = h.painted_text("octocat")[0];
    h.click_at(who.center());
    assert_eq!(h.opened.as_deref(), Some("https://github.com/octocat"));
    let (repo, _) = h.painted_text("chagok-teams/chagok-app")[0];
    h.click_at(repo.center());
    assert_eq!(
        h.opened.as_deref(),
        Some("https://github.com/chagok-teams/chagok-app")
    );
}

/// A picture of every kind of GitHub message in a channel, in Korean, for
/// looking at by eye:
/// `WB_SHOT=<file.png> cargo test --bin workboard github_picture -- --ignored`.
#[test]
#[ignore = "writes a picture to look at; run by hand"]
fn github_picture() {
    let out = std::env::var("WB_SHOT").unwrap_or_else(|_| "github.png".into());
    let mut h = Ui1::real(1000.0, 1250.0, Data::seed());
    crate::i18n::set_lang(crate::i18n::Lang::Ko);
    let cid = h.channel_id("general");
    let me = h.app.data.me;
    let cards = [
        card(
            "opened",
            "pull",
            42,
            "로그인 화면 다듬기",
            "wlrnjs",
            "로그인 버튼 위치를 옮기고 비밀번호 찾기 링크를 더했습니다.\n아이폰 작은 화면에서도 버튼이 가려지지 않습니다.",
        ),
        card("merged", "pull", 42, "로그인 화면 다듬기", "wlrnjs", ""),
        card("closed", "pull", 44, "실험: 새 메뉴", "soyeon", ""),
        card(
            "opened",
            "issue",
            45,
            "아이폰에서 사진이 안 올라감",
            "yongsu",
            "채팅에서 사진을 고르면 전송 버튼이 회색으로 남습니다.",
        ),
        card("closed", "issue", 45, "아이폰에서 사진이 안 올라감", "wlrnjs", ""),
    ];
    let start = now_ts() - 3600 * (cards.len() as i64 + 1);
    let c = h
        .app
        .data
        .channels
        .iter_mut()
        .find(|c| c.id == cid)
        .unwrap();
    c.name = "99-pr".into();
    c.messages.clear();
    c.messages.push(github_message(
        me,
        93_000,
        "chagok-teams/chagok-app 구독했습니다: PR, 이슈",
        start,
    ));
    for (i, k) in cards.into_iter().enumerate() {
        // an hour apart, as they come, so each shows under GitHub's name
        let ts = start + 3600 * (i as i64 + 1);
        c.messages
            .push(github_card_message(me, 93_001 + i as u64, k, ts));
    }
    h.app.section = Section::Chat;
    h.app.chat.open = Some(cid);
    for _ in 0..10 {
        h.frame(vec![]);
    }
    let c = super::layout_audit::Canvas::paint(&h);
    c.save(std::path::Path::new(&out), &[], h.ppp);
    crate::i18n::set_lang(crate::i18n::Lang::En);
}
