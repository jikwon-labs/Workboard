// Settings > Crashes on a real team server: a crash kept on this computer
// reaches the list, opens with its stack, copies and goes when fixed.

use super::*;

#[test]
fn a_crash_on_this_computer_reaches_settings_and_goes_when_fixed() {
    use crate::app::together;
    let server = workboard_server::testing::TestServer::start();
    let addr = format!("127.0.0.1:{}", server.port);
    let home = temp_home("ui-crashes");
    let dir = home.join("crashes");
    std::fs::create_dir_all(&dir).unwrap();
    let report = wb_net::CrashReport {
        id: "c1".into(),
        platform: "macos".into(),
        version: "0.1.50".into(),
        os: "macOS 27.2.1".into(),
        device: "Mac17,9".into(),
        reason: "called `Option::unwrap()` on a `None` value".into(),
        place: "src/app/chat.rs:120:9".into(),
        stack: "Workboard +0x1234\nAppKit +0x99 -[NSView display]\n".into(),
        at: now_ts() * 1000 - 5_000,
        ..Default::default()
    };
    let file = dir.join("c1.json");
    std::fs::write(&file, serde_json::to_string(&report).unwrap()).unwrap();

    let mut h = Ui1::sized(1100.0, 1000.0);
    h.app.crash_dir = Some(dir);
    h.app
        .connect_with(
            &addr,
            together::How::Claim {
                email: "owner@team.io".into(),
                password: "owner-pass-1".into(),
                key: String::new(),
            },
        )
        .unwrap();
    h.net_until("the crash on the list", |h| {
        h.app.sync_rt.crashes.as_ref().is_some_and(|c| c.len() == 1)
    });
    h.net_until("the server has it, so it leaves this computer", |_| {
        !file.exists()
    });

    h.app.open_settings("My settings");
    h.settle();
    h.click("Settings Crashes");
    let row = "Crash called `Option::unwrap()` on a `None` value";
    assert!(h.has(row));
    assert!(!h.has("Copy crash report"), "closed until clicked");
    h.click(row);
    h.net_until(
        "its stack",
        |h| matches!(&h.app.sync_rt.crash_open, Some((_, Some(r))) if r.len() == 1),
    );
    h.click("Copy crash report");
    let copied = h.copied.clone().unwrap();
    assert!(copied.contains("at src/app/chat.rs:120:9"), "{copied}");
    assert!(copied.contains("Workboard +0x1234\n"), "{copied}");
    // a click on the row closes it again
    h.click(row);
    assert!(!h.has("Copy crash report"));
    h.click(row);
    h.click("Mark crash as fixed");
    h.net_until("an empty list", |h| {
        h.app.sync_rt.crashes.as_ref().is_some_and(|c| c.is_empty())
    });
    assert!(h.app.sync_rt.crash_open.is_none());
    assert!(h.has("No crashes in the last 90 days."));
}

/// On a team server the page is the owner's and admins'.
#[test]
fn members_have_no_crashes_page() {
    let mut h = Ui1::sized(1100.0, 900.0);
    h.app.data.extra.shared = Some(crate::sync::SharedCfg {
        folder: String::new(),
        device: "dev-crash".into(),
        tag: 5,
        server: Some("127.0.0.1:1".into()),
    });
    h.app.sync_rt.role = Some(wb_net::Role::Member);
    h.app.open_settings("Crashes");
    h.settle();
    assert!(!h.has("Settings Crashes"));
    assert_eq!(h.app.settings_tab.label(), "My settings");
    h.app.sync_rt.role = Some(wb_net::Role::Admin);
    h.app.open_settings("Crashes");
    h.settle();
    assert!(h.has("Settings Crashes"));
    assert_eq!(h.app.settings_tab.label(), "Crashes");
}
