use super::*;

#[test]
fn email_invite_commit_failure_keeps_previous_workspace() {
    let home = std::env::temp_dir().join(format!("wb-invite-commit-{:x}", wb_sync::random_u64()));
    std::fs::create_dir_all(&home).unwrap();
    let workspace = home.join(WORKSPACE_FILE);
    let state = home.join(STATE_FILE);
    let before = b"{\"workspace\": \"unchanged\"}\n";
    std::fs::write(&workspace, before).unwrap();
    // Both temporary writes succeed, but installing server.json cannot.
    std::fs::create_dir(&state).unwrap();
    let result = persist_email_invite(&home, &json!({"workspace": "candidate"}), &Saved::default());
    assert!(result.is_err());
    assert!(
        std::fs::read(&workspace).unwrap() == before,
        "failed commit must preserve the original workspace bytes"
    );
    assert!(state.is_dir());
    assert!(!workspace.with_extension("json.tmp").exists());
    assert!(!state.with_extension("json.tmp").exists());
    // Also inject the same fault *after* preparation, at the commit seam:
    // cover rollback of an existing workspace and of a not-yet-saved one.
    for existing in [true, false] {
        if !existing {
            std::fs::remove_file(&workspace).unwrap();
        }
        std::fs::write(workspace.with_extension("json.tmp"), b"candidate").unwrap();
        std::fs::write(state.with_extension("json.tmp"), b"candidate state").unwrap();
        let before = existing.then_some(before.as_slice());
        assert!(commit_email_invite(&workspace, &state, before).is_err());
        if existing {
            assert!(std::fs::read(&workspace).unwrap() == before.unwrap());
        } else {
            assert!(
                !workspace.exists(),
                "rollback must restore original absence"
            );
        }
        assert!(state.is_dir());
    }
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn email_invite_staging_failure_leaves_live_state_and_notifications_untouched() {
    for file in [STATE_FILE, WORKSPACE_FILE] {
        for reinvite in [false, true] {
            let home =
                std::env::temp_dir().join(format!("wb-invite-live-{:x}", wb_sync::random_u64()));
            std::fs::create_dir_all(home.join(file).with_extension("json.tmp")).unwrap();
            let canon = json!({
                "members": [{"id": 1, "role": "Owner"}, {"id": 2, "role": "Member", "email": "pending@example.test"}],
                "channels": [{"id": 10, "kind": "Channel", "name": "general", "members": []}],
                "extra": {"sync": {}}
            });
            let mut saved = Saved::default();
            saved.roles.insert(1, Role::Owner);
            saved.make_invite(2, Role::Member);
            let before_saved = serde_json::to_value(&saved).unwrap();
            let hub = test_hub(&home, Some(canon.clone()), saved);
            // Existing unsaved work must remain dirty after a failed invite.
            hub.inner.lock().unwrap().dirty = true;
            let mut updates = hub.updates.subscribe();
            let mut access = hub.access.subscribe();
            let email = if reinvite {
                "pending@example.test"
            } else {
                "new@example.test"
            };
            let res = hub.admin(&json!({"invite_email": email}));
            assert_eq!(res["ok"], false);
            assert!(res.get("code").is_none());
            let g = hub.inner.lock().unwrap();
            assert!(
                g.canon.as_deref() == Some(&canon),
                "live canon must not change"
            );
            assert!(
                serde_json::to_value(&g.saved).unwrap() == before_saved,
                "live invites, roles, revision and credentials must not change"
            );
            assert!(g.dirty, "do not forget unrelated pending writes");
            assert!(
                updates.try_recv().is_err(),
                "no canon notification on failure"
            );
            assert!(
                access.try_recv().is_err(),
                "no access/code notification on failure"
            );
            drop(g);
            std::fs::remove_dir_all(home).unwrap();
        }
    }
}

#[test]
fn email_invite_id_allocation_skips_items_tombs_and_every_saved_identity() {
    let mut canon = json!({"members": [{"id": 1}], "tasks": [{"id": 2, "activity": [{"id": 3}]}], "extra": {"sync": {"tombs": {"4": 1}, "stamps": {"5": 1}}}});
    let mut saved = Saved::default();
    saved.roles.insert(6, Role::Owner);
    saved.accounts.insert(
        7,
        Account {
            email: "reserved@example.test".into(),
            salt: String::new(),
            hash: String::new(),
            rounds: 1,
            created: 1,
        },
    );
    saved.devices.insert(
        "test".into(),
        Device {
            tag: 1,
            member: 8,
            token: String::new(),
            created: 1,
        },
    );
    saved.make_invite(9, Role::Admin);
    assert_eq!(
        fresh_member_id(&canon, &saved, 0),
        10,
        "all occupied candidate ids must be skipped"
    );
    assert_eq!(fresh_member_id(&canon, &saved, 2), 10);
    canon["extra"]["sync"]["revived"] = json!({"10": 1});
    assert_eq!(fresh_member_id(&canon, &saved, 10), 11);
    let id = fresh_member_id(&canon, &saved, u64::MAX);
    assert!(
        id > 0 && id < (1u64 << 62),
        "ids stay compatible with signed clients"
    );
}

fn dt(s: &str) -> chrono::NaiveDateTime {
    chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").unwrap()
}

#[test]
fn the_updates_route_serves_only_plain_update_files() {
    assert_eq!(update_content_type("appcast.xml"), Some("application/xml"));
    assert_eq!(
        update_content_type("Workboard-0.1.2-arm64.zip"),
        Some("application/zip")
    );
    assert_eq!(
        update_content_type("Workboard-0.1.40-arm64.dmg"),
        Some("application/x-apple-diskimage")
    );
    assert_eq!(
        update_content_type("Workboard12-11.delta"),
        Some("application/octet-stream")
    );
    for bad in [
        "",
        ".appcast.xml",
        "../server.json",
        "a/b.zip",
        "workspace.json",
        "x.zip ",
        "%2e%2e.zip",
        "appcast",
    ] {
        assert_eq!(update_content_type(bad), None, "{:?}", bad);
    }
}

#[test]
fn downloads_pick_the_newest_version_by_number() {
    let names = [
        "appcast.xml",
        "Workboard-0.1.9-arm64.zip",
        "Workboard-0.1.10-arm64.zip",
        "Workboard-0.1.2-arm64.zip",
        "Workboard-0.2.0-windows-x64.zip",
        "Workboard-0.1.11-windows-x64.zip",
        "Workboard9-10.delta",
        "Workboard-latest-arm64.zip",
        "Workboard-0.9..1-arm64.zip",
        "Workboard--arm64.zip",
    ];
    let (mac, _) = download_suffix("mac").unwrap();
    let (win, _) = download_suffix("windows").unwrap();
    assert_eq!(
        latest_download(names, mac).as_deref(),
        Some("Workboard-0.1.10-arm64.zip")
    );
    assert_eq!(
        latest_download(names, win).as_deref(),
        Some("Workboard-0.2.0-windows-x64.zip")
    );
    // the DMG wins over the zip of the same version, not over a newer zip
    let with_dmg = [
        "Workboard-0.1.40-arm64.zip",
        "Workboard-0.1.40-arm64.dmg",
        "Workboard-0.1.39-arm64.dmg",
    ];
    assert_eq!(
        latest_download(with_dmg, mac).as_deref(),
        Some("Workboard-0.1.40-arm64.dmg")
    );
    assert_eq!(
        latest_download(
            ["Workboard-0.1.40-arm64.dmg", "Workboard-0.1.41-arm64.zip"],
            mac
        )
        .as_deref(),
        Some("Workboard-0.1.41-arm64.zip")
    );
    assert_eq!(latest_download(with_dmg, win), None);
    assert_eq!(latest_download(["appcast.xml"], win), None);
    assert_eq!(latest_download(Vec::<String>::new(), mac), None);
    assert_eq!(download_suffix("linux"), None);
}

#[test]
fn backups_keep_48_hourly_and_30_daily_copies() {
    let home = std::env::temp_dir().join(format!("wb-backup-{:x}", wb_sync::random_u64()));
    let start = dt("2026-11-01 00:00");
    // 40 days of hourly changes
    for h in 0..(40 * 24) {
        backup(
            &home,
            &format!("{{\"v\":{}}}", h),
            start + chrono::Duration::hours(h),
        )
        .unwrap();
    }
    let dir = home.join(BACKUP_DIR);
    let hourly = backup_files(&dir, "hourly");
    let daily = backup_files(&dir, "daily");
    assert_eq!(hourly.len(), KEEP_HOURLY);
    assert_eq!(daily.len(), KEEP_DAILY);
    assert!(
        hourly.last().unwrap().ends_with("hourly-20261210-23.json"),
        "{:?}",
        hourly.last()
    );
    assert!(
        daily.first().unwrap().ends_with("daily-20261111.json"),
        "{:?}",
        daily.first()
    );
    // nothing changed: no new copy next hour
    let n = backup(
        &home,
        "{\"v\":959}",
        start + chrono::Duration::hours(40 * 24),
    )
    .unwrap();
    assert!(
        n.iter().all(|p| !p.to_string_lossy().contains("hourly")),
        "{:?}",
        n
    );
    // this hour's and day's are there: the minute's check can skip writing
    // the copy out; the next hour it can't
    let t = start + chrono::Duration::hours(40 * 24 - 1);
    assert!(backed_up_at(&home, t));
    assert!(!backed_up_at(&home, t + chrono::Duration::hours(2)));
    assert!(!backed_up_at(&home.join("nothing"), t));
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_restored_copy_wins_and_brings_deleted_items_back() {
    let mut meta = wb_sync::SyncMeta::default();
    let old = json!({"tasks": [{"id": 1, "name": "old name"}, {"id": 2, "name": "deleted later"}], "extra": {}});
    wb_sync::stamp(&old, &mut meta, 1000);
    let mut backup = old.clone();
    backup["extra"]["sync"] = serde_json::to_value(&meta).unwrap();
    // later: task 1 renamed, task 2 deleted
    let mut now = json!({"tasks": [{"id": 1, "name": "new name"}, {"id": 3, "name": "made later"}], "extra": {}});
    wb_sync::stamp(&now, &mut meta, 2000);
    now["extra"]["sync"] = serde_json::to_value(&meta).unwrap();
    mark_restored(&mut backup, 3000);
    wb_sync::merge(&mut backup, &[now]);
    let names: Vec<&str> = backup["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, vec!["old name", "deleted later", "made later"]);
}

#[test]
fn call_tokens_are_signed_livekit_jwts() {
    use hmac::{KeyInit, Mac};
    let cfg = LiveKitCfg {
        url: "ws://x:7880".into(),
        key: "APIkey".into(),
        secret: "s3cret-s3cret-s3cret-s3cret-s3cret".into(),
    };
    let t = call_token(&cfg, "wb-10", "2-dev1", "Bora", 1_000_000);
    let parts: Vec<&str> = t.split('.').collect();
    assert_eq!(parts.len(), 3);
    let mut mac = hmac::Hmac::<sha2::Sha256>::new_from_slice(cfg.secret.as_bytes()).unwrap();
    mac.update(format!("{}.{}", parts[0], parts[1]).as_bytes());
    assert_eq!(
        parts[2],
        b64url(&mac.finalize().into_bytes()),
        "signature checks out"
    );
    assert!(
        !parts
            .iter()
            .any(|p| p.contains('=') || p.contains('+') || p.contains('/')),
        "base64url without padding"
    );
    // decode the claims back
    let dec = |s: &str| -> Vec<u8> {
        const T: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
        let mut bits = 0u32;
        let mut n = 0;
        let mut out = vec![];
        for c in s.chars() {
            bits = bits << 6 | T.find(c).unwrap() as u32;
            n += 6;
            if n >= 8 {
                n -= 8;
                out.push((bits >> n) as u8);
            }
        }
        out
    };
    let claims: Value = serde_json::from_slice(&dec(parts[1])).unwrap();
    assert_eq!(claims["iss"], "APIkey");
    assert_eq!(claims["sub"], "2-dev1");
    assert_eq!(claims["name"], "Bora");
    assert_eq!(claims["video"]["room"], "wb-10");
    assert_eq!(claims["video"]["roomJoin"], true);
    assert_eq!(claims["exp"], 1_000_000 + CALL_TOKEN_SECS);
}

#[test]
fn passwords_hash_with_pbkdf2_and_check() {
    // PBKDF2-HMAC-SHA256 test vectors (RFC 7914 section 11 / common sets)
    assert_eq!(
        hex(&pbkdf2_sha256(b"password", b"salt", 1)),
        "120fb6cffcf8b32c43e7225256c4f837a86548c92ccc35480805987cb70be17b"
    );
    assert_eq!(
        hex(&pbkdf2_sha256(b"password", b"salt", 4096)),
        "c5e478d59288c841aa530db6845c4c8d962893a001ce4e11a4963873aa98134a"
    );
    let a = Account::new(" Kim@Company.com ", "correct horse");
    assert_eq!(a.email, "Kim@Company.com");
    assert!(a.check("correct horse") && !a.check("correct horsE") && !a.check(""));
    assert_ne!(
        Account::new("k@c.co", "correct horse").salt,
        a.salt,
        "every hash has its own salt"
    );
    let mut s = Saved::default();
    s.accounts.insert(4, a);
    assert_eq!(s.account_member("kim@company.COM"), Some(4));
    assert!(s
        .account_problem(5, "kim@company.com", "long enough")
        .unwrap()
        .contains("already"));
    assert!(s
        .account_problem(4, "kim@company.com", "short")
        .unwrap()
        .contains("at least 8"));
    assert!(s
        .account_problem(4, "not an email", "long enough")
        .is_some());
    assert_eq!(s.account_problem(4, "kim@company.com", "long enough"), None);
}

#[test]
fn invite_codes_work_once_and_ignore_case_and_dashes() {
    let mut s = Saved::default();
    let code = s.make_invite(7, Role::Admin);
    assert_eq!(code.len(), 14);
    let typed = code.to_lowercase().replace('-', " ");
    let inv = s.take_invite(&typed).expect("works");
    assert_eq!((inv.member, inv.role), (7, Role::Admin));
    assert!(s.take_invite(&code).is_none(), "only once");
    s.invites.insert(
        "OLDC-ODEX-XXXX".into(),
        InviteRec {
            member: 8,
            role: Role::Member,
            created: now_ms() - 8 * 86_400_000,
        },
    );
    assert!(s.take_invite("OLDC-ODEX-XXXX").is_none(), "expired");
}

#[test]
fn a_stage_one_state_file_keeps_its_revision() {
    let home = std::env::temp_dir().join(format!("wb-state-{:x}", wb_sync::random_u64()));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(
        home.join(STATE_FILE),
        r#"{"rev": 9, "devices": {"aaaa": 3}}"#,
    )
    .unwrap();
    let s = load_saved(&home).unwrap();
    assert_eq!(s.rev, 9);
    assert!(s.devices.is_empty());
    let _ = std::fs::remove_dir_all(&home);
}

/// A server.json that can't be read (a newer server's, a damaged one) isn't
/// taken as an empty one, which would drop everyone's accounts, roles and
/// keys and then be saved over it: the workspace doesn't open, the file
/// stays as it is and a copy is kept beside it, once.
#[test]
fn an_unreadable_state_file_is_kept_and_never_saved_over() {
    let home = std::env::temp_dir().join(format!("wb-state-{:x}", wb_sync::random_u64()));
    std::fs::create_dir_all(&home).unwrap();
    let text = r#"{"rev": 9, "devices": {"aaaa": {"tag": 1, "member": 1, "token": "x", "created": 1}}, "accounts": {"1": "a newer shape"}}"#;
    std::fs::write(home.join(STATE_FILE), text).unwrap();
    let copies = || -> Vec<std::path::PathBuf> {
        std::fs::read_dir(&home)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.to_string_lossy().contains("server-unreadable-"))
            .collect()
    };
    let e = load_saved(&home).unwrap_err();
    assert!(e.to_string().contains("a copy is kept at"), "{e}");
    let (stop_tx, stop) = watch::channel(false);
    let opened = Hub::open(
        home.clone(),
        home.clone(),
        None,
        &Options::default(),
        None,
        stop,
        Default::default(),
    );
    assert!(opened.is_err());
    drop(stop_tx);
    assert_eq!(
        std::fs::read_to_string(home.join(STATE_FILE)).unwrap(),
        text
    );
    let kept = copies();
    assert_eq!(kept.len(), 1, "one copy for the same file: {kept:?}");
    assert_eq!(std::fs::read_to_string(&kept[0]).unwrap(), text);
    // the same for a workspace file that isn't JSON
    std::fs::remove_file(home.join(STATE_FILE)).unwrap();
    std::fs::write(home.join(WORKSPACE_FILE), "{not json").unwrap();
    let (_stop_tx, stop) = watch::channel(false);
    assert!(Hub::open(
        home.clone(),
        home.clone(),
        None,
        &Options::default(),
        None,
        stop,
        Default::default(),
    )
    .is_err());
    assert_eq!(
        std::fs::read_to_string(home.join(WORKSPACE_FILE)).unwrap(),
        "{not json"
    );
    assert!(home
        .join(format!(
            "workspace-unreadable-{:016x}.json",
            wb_sync::fnv(b"{not json")
        ))
        .is_file());
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn expired_invite_codes_are_not_shown() {
    let mut s = Saved::default();
    s.invites.insert(
        "OLDC-ODEX-XXXX".into(),
        InviteRec {
            member: 8,
            role: Role::Member,
            created: now_ms() - 8 * 86_400_000,
        },
    );
    let fresh = s.make_invite(9, Role::Member);
    let canon = json!({"members": [{"id": 8}, {"id": 9}]});
    let people = s.people(Some(&canon), Role::Owner);
    assert_eq!(people.iter().find(|p| p.member == 8).unwrap().invite, None);
    assert_eq!(
        people.iter().find(|p| p.member == 9).unwrap().invite,
        Some(fresh)
    );
    assert_eq!(s.open_invite(8, now_ms()), None);
}

#[test]
fn odd_copies_never_panic() {
    for mut v in [
        json!("x"),
        json!([1]),
        json!({"members": [{"id": 1}], "extra": 3}),
        json!({"members": [{"id": 1}], "extra": {"sync": "s"}}),
        json!({"members": [{"id": 1}], "extra": {"sync": {"stamps": []}}}),
    ] {
        assert!(!copy_shape_ok(&v));
        assert!(!label_role(&mut v, 1, Role::Owner));
        mark_restored(&mut v, 1);
    }
    let mut ok = json!({"members": [{"id": 1}]});
    assert!(label_role(&mut ok, 1, Role::Owner));
    assert_eq!(ok["members"][0]["role"], "Owner");
}

#[test]
fn a_huddle_lets_in_whoever_may_see_its_conversation() {
    let home = std::env::temp_dir().join(format!("wb-callrule-{:x}", wb_sync::random_u64()));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(
        home.join(LIVEKIT_FILE),
        json!({"url": "ws://x:7880", "key": "k", "secret": "s3cret-s3cret-s3cret-s3cret"})
            .to_string(),
    )
    .unwrap();
    // Cy (3) is on no list: a public channel with a list, one without, a
    // private channel and a DM between Ann and Bo
    let canon = json!({"members": [{"id": 1, "name": "Ann"}, {"id": 2}, {"id": 3}], "channels": [
        {"id": 10, "kind": "Channel", "members": [1, 2]},
        {"id": 11, "kind": "Channel", "members": []},
        {"id": 12, "kind": "Channel", "private": true, "members": [1, 2]},
        {"id": 13, "kind": "Direct", "members": [1, 2]},
    ]});
    let hub = test_hub(&home, Some(canon), Saved::default());
    let gets_in = |member, ch| matches!(hub.call(member, ch), Ok(Msg::CallToken { .. }));
    assert!(gets_in(3, 10), "a public channel is everyone's");
    assert!(gets_in(3, 11));
    for ch in [12, 13] {
        assert!(!gets_in(3, ch), "not in private conversation {ch}");
        assert!(gets_in(1, ch), "Ann is in {ch}");
    }
    let _ = std::fs::remove_dir_all(&home);
}

/// Someone who may no longer be in a huddle (left its private channel)
/// is taken out of it on LiveKit, and can't get a new token; the others
/// and the recorder stay. Skipped without livekit-server.
#[test]
fn whoever_may_no_longer_be_in_a_huddle_is_taken_out() {
    let Some(bin) = crate::testing::livekit_bin() else {
        eprintln!("skipped: livekit-server isn't installed");
        return;
    };
    const SECRET: &str = "test-secret-test-secret-test-secret-0123";
    let lk = crate::testing::start_livekit(&bin, "testkey", SECRET).expect("start livekit-server");
    let home = crate::testing::TempHome::new("huddle-out");
    std::fs::create_dir_all(&*home).unwrap();
    let cfg = LiveKitCfg {
        url: format!("ws://127.0.0.1:{}", lk.port),
        key: "testkey".into(),
        secret: SECRET.into(),
    };
    std::fs::write(
        home.join(LIVEKIT_FILE),
        serde_json::to_string(&cfg).unwrap(),
    )
    .unwrap();
    let mut saved = Saved::default();
    for m in [2, 3] {
        saved.devices.insert(
            format!("dev{m}"),
            Device {
                tag: m as u16,
                member: m,
                token: "x".into(),
                created: 0,
            },
        );
    }
    let hub = Arc::new(test_hub(&home, Some(hook_workspace()), saved));
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    use ::livekit::prelude::{Room, RoomEvent, RoomOptions};
    // Bo and Cy in #secret's huddle, with the server's tokens
    let join = |member: u64| {
        let Ok(Msg::CallToken { url, token, .. }) = hub.call(member, 12) else {
            panic!("no token for {member}");
        };
        rt.block_on(Room::connect(&url, &token, RoomOptions::default()))
            .expect("into the huddle")
    };
    let (_bo, mut bo_events) = join(2);
    let (_cy, _cy_events) = join(3);
    assert_eq!(
        hub.take_out_of_huddles(&cfg).unwrap(),
        Vec::<String>::new(),
        "both may be there"
    );
    // Bo leaves the private channel, as his app would: that alone takes
    // him out
    hub.mcp_edit(2, |w| {
        w["channels"][2]["members"] = json!([3]);
        Ok(())
    })
    .unwrap();
    let out = rt.block_on(async {
        tokio::time::timeout(Duration::from_secs(10), async {
            while let Some(e) = bo_events.recv().await {
                if matches!(e, RoomEvent::Disconnected { .. }) {
                    return true;
                }
            }
            true
        })
        .await
    });
    assert_eq!(out, Ok(true), "Bo's app hears it is out");
    assert!(hub.call(2, 12).is_err(), "and gets no new token");
    assert_eq!(hub.take_out_of_huddles(&cfg).unwrap(), Vec::<String>::new());
    // Cy's access is removed: signed out everywhere, out of the huddle too
    hub.state().saved.devices.clear();
    assert_eq!(hub.take_out_of_huddles(&cfg).unwrap(), ["3"]);
}

// What the server says in a conversation for someone (a recording started,
// its meeting notes) goes under the workspace's own bot: marked as the
// bot's, under the name its owner gave it ("Workboard" before that), and
// still its author's message (theirs to delete).
#[test]
fn the_server_posts_for_someone_as_the_workspaces_bot() {
    let home = std::env::temp_dir().join(format!("wb-bot-{:x}", wb_sync::random_u64()));
    std::fs::create_dir_all(&home).unwrap();
    let canon = json!({"workspace": "Team",
        "members": [{"id": 1, "name": "Ann"}, {"id": 2, "name": "Bo"}],
        "channels": [{"id": 10, "name": "general", "kind": "Channel", "members": [], "messages": []}],
        "extra": {"sync": {"stamps": {"1": 1, "2": 1, "10": 1}}}});
    let hub = Arc::new(test_hub(&home, Some(canon), Saved::default()));
    let said = |text: &str| -> Value {
        let g = hub.state();
        wb_sync::json::array_at(&g.canon.as_deref().unwrap()["channels"][0], "messages")
            .iter()
            .find(|m| m["text"] == text)
            .cloned()
            .unwrap_or(Value::Null)
    };
    let text = notes::started_text("ko", "Ann");
    assert_eq!(
        text,
        "Ann님이 허들 녹음을 시작했습니다. 끝나면 회의록을 올리겠습니다."
    );
    let mut told = hub.notes.subscribe();
    assert!(hub.post_as_workboard(1, 10, &text));
    // who it was posted for hears of it like everyone else
    let mut who: Vec<u64> = told.try_recv().unwrap().iter().map(|n| n.member).collect();
    who.sort();
    assert_eq!(who, [1, 2]);
    let m = said(&text);
    assert_eq!(m["workboard_bot"], true, "{m}");
    assert_eq!(m["bot"], wb_net::BOT_NAME);
    assert_eq!(m["author"], 1);
    // named by the owner: what it says next goes under that name
    {
        let mut g = hub.state();
        let mut c = (**g.canon.as_ref().unwrap()).clone();
        c["extra"]["bot_name"] = json!("  Chagok bot ");
        g.canon = Some(Arc::new(c));
    }
    assert!(hub.post_as_workboard(1, 10, "Meeting notes: [x](workboard://doc/7)"));
    let m = said("Meeting notes: [x](workboard://doc/7)");
    assert_eq!(m["bot"], "Chagok bot");
    assert_eq!(m["workboard_bot"], true);
    // a conversation that isn't there gets nothing
    assert!(!hub.post_as_workboard(1, 99, "nowhere"));
    // a webhook's message is its own, not the workspace's bot
    assert!(hub.post_as_bot(1, 10, None, "Build passed", "CI"));
    let m = said("Build passed");
    assert_eq!(m["bot"], "CI");
    assert!(m.get("workboard_bot").is_none(), "{m}");
    // the server marks what it posts for a plain member too, events and
    // all (only their own apps can't)
    assert!(hub
        .post_as_workboard_with(2, 10, "Writing them", Some(notes::WRITING_EVENT))
        .is_some());
    let m = said("Writing them");
    assert_eq!(m["event"], notes::WRITING_EVENT, "{m}");
    assert_eq!(m["workboard_bot"], true);
    assert_eq!(
        notes::started_text("en", ""),
        notes::say(
            "en",
            "Started recording this huddle. The meeting notes will follow when it ends."
        )
    );
    let _ = std::fs::remove_dir_all(&home);
}

/// Notes what webhooks and commands send (no answer).
#[derive(Debug, Default)]
struct NotedPosts(Mutex<Vec<(String, Value)>>);

impl hooks::Poster for NotedPosts {
    fn post(&self, url: &str, body: &Value) -> Result<String, String> {
        self.0.lock().unwrap().push((url.to_string(), body.clone()));
        Ok(String::new())
    }
}

/// A workspace for the webhook tests: Ann the owner, Bo an admin, Cy;
/// #general, a DM of Ann and Cy, and a private channel of Bo and Cy.
fn hook_workspace() -> Value {
    json!({"workspace": "Team",
        "members": [{"id": 1, "name": "Ann"}, {"id": 2, "name": "Bo"}, {"id": 3, "name": "Cy"}],
        "channels": [
            {"id": 10, "name": "general", "kind": "Channel", "members": [], "messages": []},
            {"id": 11, "name": "", "kind": "Direct", "members": [1, 3], "messages": []},
            {"id": 12, "name": "secret", "kind": "Channel", "private": true, "members": [2, 3], "messages": []}
        ],
        "extra": {"sync": {}}})
}

fn out_hook(channel: u64, url: &str) -> wb_net::HookInfo {
    wb_net::HookInfo {
        kind: "out".into(),
        channel,
        name: "Bot".into(),
        url: url.into(),
        ..Default::default()
    }
}

/// An owner or admin can't put a webhook in a DM or private channel they
/// aren't in, and one set up while they were in it stops sending what is
/// said there once they leave.
#[test]
fn webhooks_stay_out_of_conversations_their_setter_cant_see() {
    let home = std::env::temp_dir().join(format!("wb-hookseen-{:x}", wb_sync::random_u64()));
    std::fs::create_dir_all(&home).unwrap();
    let mut saved = Saved::default();
    saved.roles.insert(1, Role::Owner);
    saved.roles.insert(2, Role::Admin);
    let noted = Arc::new(NotedPosts::default());
    let hub = Arc::new(Hub {
        poster: noted.clone(),
        ..test_hub(&home, Some(hook_workspace()), saved)
    });
    // Bo (admin) isn't in Ann and Cy's DM: neither kind of webhook
    for kind in ["out", "in"] {
        let mut h = out_hook(11, "https://spy.example/dm");
        h.kind = kind.into();
        assert_eq!(
            hub.add_hook(2, h),
            Err("That conversation isn't there for you.".into())
        );
    }
    // the owner isn't in Bo and Cy's private channel either
    assert!(hub
        .add_hook(1, out_hook(12, "https://spy.example/p"))
        .is_err());
    assert!(hub.state().saved.hooks.is_empty());
    // where they are, they may
    hub.add_hook(1, out_hook(11, "https://ok.example/dm"))
        .unwrap();
    hub.add_hook(2, out_hook(12, "https://ok.example/secret"))
        .unwrap();
    hub.add_hook(2, out_hook(10, "https://ok.example/general"))
        .unwrap();
    // the list shows each one only the webhooks of conversations they see
    // (an incoming one's address would post there)
    let listed =
        |who: u64| -> Vec<u64> { hub.integrations(who).0.iter().map(|h| h.channel).collect() };
    assert_eq!(listed(1), [11, 10]);
    assert_eq!(listed(2), [12, 10]);
    // Bo leaves the private channel
    {
        let mut g = hub.state();
        let mut c = (**g.canon.as_ref().unwrap()).clone();
        c["channels"][2]["members"] = json!([3]);
        g.canon = Some(Arc::new(c));
    }
    let msg = |id: u64, text: &str| json!({"id": id, "author": 3, "text": text, "ts": 1});
    hub.hooks_out(vec![
        (12, msg(501, "only for Cy now")),
        (10, msg(502, "hello all")),
        (11, msg(503, "hi Ann")),
    ]);
    let until = std::time::Instant::now() + Duration::from_secs(10);
    while noted.0.lock().unwrap().len() < 2 && std::time::Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(200));
    let mut urls: Vec<String> = noted
        .0
        .lock()
        .unwrap()
        .iter()
        .map(|(u, _)| u.clone())
        .collect();
    urls.sort();
    assert_eq!(
        urls,
        ["https://ok.example/dm", "https://ok.example/general"]
    );
    let _ = std::fs::remove_dir_all(&home);
}

/// A reply also sent to the channel is new twice (the reply and the
/// channel's copy of it): its outgoing webhook hears of it once.
#[test]
fn a_reply_also_sent_to_the_channel_goes_to_a_webhook_once() {
    let home = std::env::temp_dir().join(format!("wb-hooktwin-{:x}", wb_sync::random_u64()));
    std::fs::create_dir_all(&home).unwrap();
    let mut saved = Saved::default();
    saved.roles.insert(1, Role::Owner);
    let noted = Arc::new(NotedPosts::default());
    let hub = Arc::new(Hub {
        poster: noted.clone(),
        ..test_hub(&home, Some(hook_workspace()), saved)
    });
    hub.add_hook(1, out_hook(10, "https://ok.example/general"))
        .unwrap();
    hub.hooks_out(vec![
        (
            10,
            json!({"id": 501, "author": 3, "text": "the reply", "ts": 1}),
        ),
        (
            10,
            json!({"id": 502, "author": 3, "text": "the reply", "ts": 1, "thread_of": 500, "copy_of": 501}),
        ),
        (
            10,
            json!({"id": 503, "author": 3, "text": "after", "ts": 2}),
        ),
    ]);
    let until = std::time::Instant::now() + Duration::from_secs(10);
    while noted.0.lock().unwrap().len() < 2 && std::time::Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(200));
    let ids: Vec<Value> = noted
        .0
        .lock()
        .unwrap()
        .iter()
        .map(|(_, b)| b["message_id"].clone())
        .collect();
    assert_eq!(ids, [json!(501), json!(503)]);
    let _ = std::fs::remove_dir_all(&home);
}

/// What someone set up as an admin stops when they stop being one, and
/// what acts for them stops when their access is removed: webhooks, slash
/// commands, GitHub subscriptions and (on removal) scheduled messages.
#[test]
fn setups_go_with_the_role_or_access_of_who_made_them() {
    let home = std::env::temp_dir().join(format!("wb-setupsgo-{:x}", wb_sync::random_u64()));
    std::fs::create_dir_all(&home).unwrap();
    let mut saved = Saved::default();
    saved.roles.insert(1, Role::Owner);
    saved.roles.insert(2, Role::Admin);
    saved.roles.insert(3, Role::Admin);
    let hub = Arc::new(test_hub(&home, Some(hook_workspace()), saved));
    for who in [1, 2, 3] {
        hub.add_hook(who, out_hook(10, &format!("https://x.example/{who}")))
            .unwrap();
        hub.add_command(
            who,
            wb_net::CommandInfo {
                name: format!("cmd{who}"),
                description: String::new(),
                url: "https://x.example/c".into(),
            },
        )
        .unwrap();
        let mut g = hub.state();
        g.saved.github.subs.push(github::Sub {
            channel: 10,
            installation: 7,
            repo_id: who,
            repo: format!("team/repo{who}"),
            features: vec!["pulls".into()],
            creator: who,
            lang: String::new(),
        });
        drop(g);
        hub.schedule(
            who,
            wb_net::ScheduledMsg {
                id: 900 + who,
                channel: 10,
                parent: None,
                text: "later".into(),
                at: now_ms() / 1000 + 3600,
                mentions: vec![],
            },
        )
        .unwrap();
    }
    let setters = |hub: &Hub| {
        let g = hub.state();
        let s = &g.saved;
        (
            s.hooks.iter().map(|h| h.creator).collect::<Vec<_>>(),
            s.commands.iter().map(|c| c.creator).collect::<Vec<_>>(),
            s.github.subs.iter().map(|x| x.creator).collect::<Vec<_>>(),
            s.scheduled.iter().map(|w| w.member).collect::<Vec<_>>(),
        )
    };
    // Bo is made a plain member: Bo's scheduled message stays
    assert!(matches!(
        hub.request(
            1,
            1,
            Msg::SetRole {
                member: 2,
                role: Role::Member
            }
        ),
        Reply::To(_)
    ));
    assert_eq!(
        setters(&hub),
        (vec![1, 3], vec![1, 3], vec![1, 3], vec![1, 2, 3])
    );
    // Cy's access is removed: everything of Cy's goes
    assert!(matches!(
        hub.request(1, 1, Msg::Revoke { member: 3 }),
        Reply::To(_)
    ));
    assert_eq!(setters(&hub), (vec![1], vec![1], vec![1], vec![1, 2]));
    // a server.json from before keeps what demoted admins set up: it goes
    // when the server reads it
    let mut old = Saved::default();
    old.roles.insert(1, Role::Owner);
    old.hooks = vec![
        wb_net::HookInfo {
            creator: 1,
            ..out_hook(10, "https://x.example/1")
        },
        wb_net::HookInfo {
            creator: 4,
            ..out_hook(10, "https://x.example/4")
        },
    ];
    assert!(old.drop_unmanaged_setups());
    assert_eq!(old.hooks.len(), 1);
    assert_eq!(old.hooks[0].creator, 1);
    assert!(!old.drop_unmanaged_setups());
    let _ = std::fs::remove_dir_all(&home);
}

/// Each workspace keeps its own GitHub: an installation connected in one
/// posts nothing in another, even one with a subscription to the same
/// repository written into its file; members can't connect or subscribe.
#[test]
fn github_events_go_only_to_the_workspaces_that_connected_them() {
    use github::{Installation, Repo};
    let canon = json!({"workspace": "Team",
        "members": [{"id": 1, "name": "Ann"}, {"id": 2, "name": "Bo"}],
        "channels": [{"id": 10, "name": "general", "kind": "Channel", "members": [], "messages": []},
            {"id": 20, "name": "secret", "kind": "Channel", "private": true, "members": [2], "messages": []}],
        "extra": {"sync": {"stamps": {"1": 1, "2": 1, "10": 1, "20": 1}}}});
    let mut saved = Saved::default();
    saved.roles.insert(1, Role::Owner);
    let homes: Vec<PathBuf> = ["a", "b"]
        .iter()
        .map(|t| std::env::temp_dir().join(format!("wb-gh-{}-{:x}", t, wb_sync::random_u64())))
        .collect();
    for h in &homes {
        std::fs::create_dir_all(h).unwrap();
    }
    let a = Arc::new(test_hub(&homes[0], Some(canon.clone()), saved.clone()));
    let b = Arc::new(test_hub(&homes[1], Some(canon), saved));
    let found = || {
        vec![(
            Installation {
                id: 77,
                account: "chagok-teams".into(),
            },
            vec![Repo {
                id: 501,
                name: "chagok-teams/web".into(),
            }],
        )]
    };
    assert!(a.github_link(2, found()).is_err(), "a member can't connect");
    a.github_link(1, found()).unwrap();
    let pulls = || vec!["pulls".to_string()];
    assert!(a
        .github_subscribe(2, 10, "chagok-teams/web", pulls(), "")
        .is_err());
    assert!(
        a.github_subscribe(1, 10, "chagok-teams/other", pulls(), "")
            .is_err(),
        "not on the list"
    );
    assert!(
        b.github_subscribe(1, 10, "chagok-teams/web", pulls(), "")
            .is_err(),
        "b connected nothing"
    );
    let sub = a
        .github_subscribe(1, 10, "Chagok-Teams/WEB", pulls(), "en")
        .unwrap();
    assert_eq!(
        (sub.repo.as_str(), sub.repo_id, sub.installation),
        ("chagok-teams/web", 501, 77)
    );
    // a subscription written into b's file by hand, without the installation
    b.state().saved.github.subs.push(sub.clone());
    let event = json!({"action": "opened", "installation": {"id": 77},
        "repository": {"id": 501, "full_name": "chagok-teams/web"}, "sender": {"login": "octocat"},
        "pull_request": {"number": 9, "title": "Ship it", "html_url": "https://github.com/chagok-teams/web/pull/9"}});
    github::take_event(&[a.clone(), b.clone()], "pull_request", &event);
    let posted = |h: &Hub| -> usize {
        let g = h.state();
        wb_sync::json::array_at(&g.canon.as_deref().unwrap()["channels"][0], "messages")
            .iter()
            .filter(|m| {
                m["bot"] == "GitHub" && m["text"].as_str().unwrap_or("").contains("Ship it")
            })
            .count()
    };
    assert_eq!(posted(&a), 1);
    assert_eq!(posted(&b), 0);
    // a repository taken out of the installation stops posting
    github::take_event(
        &[a.clone(), b.clone()],
        "installation_repositories",
        &json!({"action": "removed", "installation": {"id": 77}, "repositories_removed": [{"id": 501}]}),
    );
    assert!(a.state().saved.github.subs.is_empty());
    assert!(a.state().saved.github.installs[0].repos.is_empty());
    // nor a channel the owner can't see
    a.github_link(1, found()).unwrap();
    assert!(a
        .github_subscribe(1, 20, "chagok-teams/web", pulls(), "")
        .is_err());
    for h in homes {
        let _ = std::fs::remove_dir_all(h);
    }
}

/// "/github subscribe owner/repo" gets pull requests and issues, reviews
/// only when named; "/github unsubscribe owner/repo issues" turns one off
/// and keeps the rest.
#[test]
fn github_subscriptions_get_the_defaults_and_turn_features_on_and_off() {
    use github::{GithubCfg, GithubCurl, GithubSetup, Installation, Repo};
    let canon = json!({"workspace": "Team",
        "members": [{"id": 1, "name": "Ann"}],
        "channels": [{"id": 10, "name": "general", "kind": "Channel", "members": [], "messages": []}],
        "extra": {"sync": {"stamps": {"1": 1, "10": 1}}}});
    let mut saved = Saved::default();
    saved.roles.insert(1, Role::Owner);
    let home = std::env::temp_dir().join(format!("wb-gh-f-{:x}", wb_sync::random_u64()));
    std::fs::create_dir_all(&home).unwrap();
    let mut hub = test_hub(&home, Some(canon), saved);
    hub.github = Some(Arc::new(GithubSetup {
        cfg: GithubCfg::default(),
        api: Arc::new(GithubCurl),
    }));
    let a = Arc::new(hub);
    a.github_link(
        1,
        vec![(
            Installation {
                id: 77,
                account: "chagok-teams".into(),
            },
            vec![Repo {
                id: 501,
                name: "chagok-teams/web".into(),
            }],
        )],
    )
    .unwrap();
    let features = |h: &Hub| -> Vec<String> {
        h.state()
            .saved
            .github
            .subs
            .first()
            .map(|s| s.features.clone())
            .unwrap_or_default()
    };
    a.github_command(1, 10, None, "subscribe chagok-teams/web", "en")
        .unwrap();
    assert_eq!(features(&a), ["pulls", "issues"]);
    let ev = |event: &str, extra: Value| {
        let mut v = json!({"installation": {"id": 77},
            "repository": {"id": 501, "full_name": "chagok-teams/web"}, "sender": {"login": "octocat"},
            "pull_request": {"number": 9, "title": "Ship it", "merged": true,
                "html_url": "https://github.com/chagok-teams/web/pull/9"}});
        for (k, x) in extra.as_object().unwrap() {
            v[k] = x.clone();
        }
        github::take_event(&[a.clone()], event, &v);
    };
    let heads = |h: &Hub| -> Vec<String> {
        let g = h.state();
        wb_sync::json::array_at(&g.canon.as_deref().unwrap()["channels"][0], "messages")
            .iter()
            .filter(|m| m["bot"] == "GitHub")
            .filter_map(|m| m["text"].as_str())
            .filter(|t| t.starts_with("**"))
            .map(|t| t.split("**").nth(1).unwrap_or("").to_string())
            .collect()
    };
    let review = json!({"action": "submitted", "review": {"state": "approved",
        "html_url": "https://github.com/chagok-teams/web/pull/9#pullrequestreview-1"}});
    ev("pull_request", json!({"action": "closed"}));
    ev("pull_request_review", review.clone());
    ev(
        "issues",
        json!({"action": "opened", "issue": {"number": 3, "title": "Bug",
            "html_url": "https://github.com/chagok-teams/web/issues/3"}}),
    );
    assert_eq!(heads(&a), ["Pull request merged", "Issue opened"]);
    // reviews when named, added to what was there
    a.github_command(1, 10, None, "subscribe chagok-teams/web reviews", "en")
        .unwrap();
    assert_eq!(features(&a), ["pulls", "issues", "reviews"]);
    ev("pull_request_review", review);
    assert_eq!(
        heads(&a).last().map(|h| h.as_str()),
        Some("Pull request approved")
    );
    assert!(a
        .github_command(1, 10, None, "subscribe chagok-teams/web commits", "en")
        .is_err());
    // one off, then the rest
    a.github_command(1, 10, None, "unsubscribe chagok-teams/web issues", "en")
        .unwrap();
    assert_eq!(features(&a), ["pulls", "reviews"]);
    a.github_command(1, 10, None, "unsubscribe chagok-teams/web", "en")
        .unwrap();
    assert!(a.state().saved.github.subs.is_empty());
    let _ = std::fs::remove_dir_all(home);
}

pub(crate) fn test_hub(home: &Path, canon: Option<Value>, saved: Saved) -> Hub {
    Hub {
        home: home.to_path_buf(),
        crashes: Default::default(),
        root: home.to_path_buf(),
        id: None,
        persistence: Mutex::new(()),
        order: Mutex::new(Default::default()),
        inner: Mutex::new(Inner {
            canon: canon.map(Arc::new),
            saved,
            dirty: false,
            mine_due: None,
            canon_due: None,
            resets: Default::default(),
            mailed: Default::default(),
            fails: Default::default(),
            links: Default::default(),
            link_fails: (0, 0),
            backed_up: None,
            graves_pruned: 0,
            merged: None,
            resume_on_disk: false,
        }),
        updates: broadcast::channel(64).0,
        kicks: broadcast::channel(16).0,
        notes: broadcast::channel(64).0,
        access: broadcast::channel(16).0,
        stop: watch::channel(false).1,
        connections: AtomicUsize::new(0),
        hashing: AtomicUsize::new(0),
        max_file: MAX_FILE,
        claim_wait: Duration::from_secs(CLAIM_WAIT_SECS),
        pusher: None,
        poster: Arc::new(hooks::Curl),
        github: None,
        github_states: Mutex::new(Default::default()),
        ai: Mutex::new(None),
        ai_service: None,
        ai_on: watch::channel(None).0,
        ai_allowance: Default::default(),
        online: Mutex::new(Default::default()),
        watching: Mutex::new(Default::default()),
        members_online: Mutex::new(Default::default()),
        everyone: Default::default(),
        typing: broadcast::channel(64).0,
        here: broadcast::channel(256).0,
        in_calls: Default::default(),
        mines: broadcast::channel(64).0,
        closed: watch::channel(false).0,
        epoch: 1,
        resumed: None,
        seen: Mutex::new(Default::default()),
        snapshots: Mutex::new(Default::default()),
        views: Mutex::new(Default::default()),
        read_pending: Mutex::new(Default::default()),
        pushes_waiting: Mutex::new(Default::default()),
        read_quiet: Duration::from_secs(10),
        mcp_calls: Mutex::new(Default::default()),
        recordings: Mutex::new(Default::default()),
        record_alone: Duration::from_secs(crate::notes::ALONE_SECS),
    }
}

fn hello(device: &str) -> Hello {
    Hello {
        device: device.into(),
        ..Default::default()
    }
}

/// Looking up the workspaces an email and password sign in to (as the
/// sign-in screen does) counts no wrong try in another workspace where the
/// same person has another password, when it was right in one: they aren't
/// locked out of it. A password right nowhere still counts everywhere.
#[test]
fn listing_workspaces_doesnt_lock_out_the_same_person_elsewhere() {
    let root = std::env::temp_dir().join(format!("wb-listlock-{:x}", wb_sync::random_u64()));
    let workspace = |dir: &Path, name: &str, pw: &str| {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(
            dir.join(WORKSPACE_FILE),
            json!({"workspace": name, "members": [{"id": 1, "name": "Ann", "email": "ann@x.io"}],
                "extra": {"sync": {}}})
            .to_string(),
        )
        .unwrap();
        let mut saved = Saved::default();
        saved.accounts.insert(1, Account::new("ann@x.io", pw));
        std::fs::write(dir.join(STATE_FILE), serde_json::to_string(&saved).unwrap()).unwrap();
    };
    workspace(&root, "First", "first-pass-1");
    workspace(
        &root.join(registry::WORKSPACES_DIR).join("abc"),
        "Second",
        "second-pass-2",
    );
    let (_stop_tx, stop) = watch::channel(false);
    let r = registry::Registry::open(root.clone(), Options::default(), stop).unwrap();
    for _ in 0..=MAX_TRIES {
        assert_eq!(
            r.signs_in_to("ann@x.io", "first-pass-1").unwrap(),
            [(String::new(), "First".to_string())]
        );
    }
    assert_eq!(
        r.signs_in_to("ann@x.io", "second-pass-2").unwrap(),
        [("abc".to_string(), "Second".to_string())]
    );
    // guesses still count, in both
    for _ in 0..MAX_TRIES {
        assert!(r.signs_in_to("ann@x.io", "a-guess-123").is_err());
    }
    let e = r.signs_in_to("ann@x.io", "second-pass-2").unwrap_err();
    assert!(e.contains("Too many wrong tries"), "{e}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn wrong_tries_are_forgotten_and_never_pile_up() {
    let mut g = Inner {
        canon: None,
        saved: Saved::default(),
        dirty: false,
        mine_due: None,
        canon_due: None,
        resets: Default::default(),
        mailed: Default::default(),
        fails: Default::default(),
        links: Default::default(),
        link_fails: (0, 0),
        backed_up: None,
        graves_pruned: 0,
        merged: None,
        resume_on_disk: false,
    };
    let now = now_ms();
    // old tries no longer count and go
    g.fails
        .insert("old@x.io".into(), (3, now - LOCK_MINUTES * 60_000 - 1));
    for _ in 0..MAX_TRIES {
        g.failed("locked@x.io");
    }
    g.prune_fails(now);
    assert!(!g.fails.contains_key("old@x.io"));
    assert!(g.locked("locked@x.io").is_some());
    // a real account one try short of locked
    g.saved
        .accounts
        .insert(2, Account::new("bo@team.io", "bo-secret-22"));
    for _ in 0..MAX_TRIES - 1 {
        g.failed("bo@team.io");
    }
    // many different emails: the map stays bounded and the locked one stays locked
    for i in 0..(MAX_FAIL_ENTRIES + 500) {
        g.failed(&format!("guess{}@x.io", i));
    }
    assert_eq!(
        g.fails.get("bo@team.io").map(|f| f.0),
        Some(MAX_TRIES - 1),
        "made-up emails don't push a real account's tries out"
    );
    assert!(g.fails.len() <= MAX_FAIL_ENTRIES, "{}", g.fails.len());
    assert!(
        g.locked("locked@x.io").is_some(),
        "flooding doesn't unlock an email"
    );
    assert!(
        g.fails
            .contains_key(&format!("guess{}@x.io", MAX_FAIL_ENTRIES + 499)),
        "the newest tries are kept"
    );
}

#[test]
fn password_checks_dont_hold_up_everyone_else() {
    let home = std::env::temp_dir().join(format!("wb-lock-{:x}", wb_sync::random_u64()));
    let mut saved = Saved::default();
    saved
        .accounts
        .insert(2, Account::new("bo@team.io", "bo-secret-22"));
    let hub = Arc::new(test_hub(
        &home,
        Some(json!({"members": [{"id": 1}, {"id": 2}]})),
        saved,
    ));
    let t = std::time::Instant::now();
    let _ = Account::new("x@x.x", "timing it");
    let one_hash = t.elapsed();
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    // people trying passwords all the time (different emails, so none is locked)
    let workers: Vec<_> = (0..4)
        .map(|w| {
            let (hub, stop) = (hub.clone(), stop.clone());
            std::thread::spawn(move || {
                let mut i = 0;
                while !stop.load(Ordering::Relaxed) {
                    let h = Hello {
                        email: Some(format!("try{}-{}@team.io", w, i)),
                        password: Some("nope-nope".into()),
                        ..hello("d")
                    };
                    assert!(hub.sign_in(&h).is_err());
                    i += 1;
                }
            })
        })
        .collect();
    // meanwhile sync takes the lock: it doesn't wait for their hashing
    let mut waits = vec![];
    let until = std::time::Instant::now() + Duration::from_millis(600).max(one_hash * 20);
    while std::time::Instant::now() < until {
        let t = std::time::Instant::now();
        drop(hub.inner.lock().unwrap());
        waits.push(t.elapsed());
        std::thread::sleep(Duration::from_millis(2));
    }
    stop.store(true, Ordering::Relaxed);
    for w in workers {
        w.join().unwrap();
    }
    waits.sort();
    let median = waits[waits.len() / 2];
    assert!(
        median < one_hash / 4,
        "median wait {:?}, one hash {:?}",
        median,
        one_hash
    );
    // and the right password still signs in, the wrong one doesn't
    assert_eq!(
        hub.sign_in(&Hello {
            email: Some("Bo@team.io".into()),
            password: Some("bo-secret-22".into()),
            ..hello("phone")
        })
        .map(|r| r.0),
        Ok(2)
    );
    assert!(hub
        .sign_in(&Hello {
            email: Some("bo@team.io".into()),
            password: Some("bo-secret-23".into()),
            ..hello("phone")
        })
        .is_err());
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn tries_made_at_once_still_stop_at_the_limit() {
    let home = std::env::temp_dir().join(format!("wb-limit-{:x}", wb_sync::random_u64()));
    let mut saved = Saved::default();
    saved
        .accounts
        .insert(2, Account::new("bo@team.io", "bo-secret-22"));
    let hub = Arc::new(test_hub(
        &home,
        Some(json!({"members": [{"id": 2}]})),
        saved,
    ));
    let guesses: Vec<_> = (0..20)
        .map(|i| {
            let hub = hub.clone();
            std::thread::spawn(move || {
                hub.sign_in(&Hello {
                    email: Some("bo@team.io".into()),
                    password: Some(format!("guess-{}", i)),
                    ..hello("d")
                })
                .unwrap_err()
            })
        })
        .collect();
    let answers: Vec<String> = guesses.into_iter().map(|g| g.join().unwrap()).collect();
    // (some are turned away while the server is busy hashing: not checked)
    let checked = answers
        .iter()
        .filter(|a| !a.contains("Too many") && !a.contains("busy"))
        .count();
    assert!(
        checked <= MAX_TRIES as usize,
        "{} guesses were checked",
        checked
    );
    // more wrong ones one at a time, in case many were turned away
    for i in 0..MAX_TRIES {
        let _ = hub.sign_in(&Hello {
            email: Some("bo@team.io".into()),
            password: Some(format!("later-{}", i)),
            ..hello("d")
        });
    }
    let right = Hello {
        email: Some("bo@team.io".into()),
        password: Some("bo-secret-22".into()),
        ..hello("d")
    };
    assert!(hub.sign_in(&right).unwrap_err().contains("Too many"));
    let _ = std::fs::remove_dir_all(&home);
}

/// A workspace made with POST /workspaces is set up only by its maker:
/// with their email and the key the server gave their app, or their
/// password. An app from before the key gets in with the email alone only
/// right after making it, and nobody who can't prove it takes over a claim
/// that never brought its workspace.
#[test]
fn only_the_maker_sets_up_a_workspace_made_on_the_server() {
    let home = std::env::temp_dir().join(format!("wb-seed-{:x}", wb_sync::random_u64()));
    let made_ago = |ms: i64| {
        let mut saved = Saved::default();
        saved.seed = Some(Account::new("ann@team.io", "ann-secret-1"));
        saved.seed_key = Some(SeedKey {
            hash: hash_token("the-key"),
            made: now_ms() - ms,
        });
        Arc::new(test_hub(&home, None, saved))
    };
    let claim = |device: &str, email: &str, password: Option<&str>| Hello {
        claim: Some(1),
        email: Some(email.into()),
        password: password.map(str::to_string),
        ..hello(device)
    };
    let late = auth::SEED_GRACE_MS + 60_000;
    // an app from before the key, right after making it
    assert!(made_ago(60_000)
        .sign_in(&claim("mac", "ann@team.io", None))
        .is_ok());
    // later, it needs the key or the password
    let hub = made_ago(late);
    let refused = hub.sign_in(&claim("mac", "ann@team.io", None)).unwrap_err();
    assert!(refused.contains("Update Workboard"), "{refused}");
    let refused = hub
        .sign_in(&claim("mac", "ann@team.io", Some("wrong-pass-1")))
        .unwrap_err();
    assert!(refused.contains("don't match"), "{refused}");
    assert_eq!(hub.state().fails.get("ann@team.io").map(|f| f.0), Some(1));
    let refused = hub
        .sign_in(&claim("mac", "bo@team.io", Some("the-key")))
        .unwrap_err();
    assert!(refused.contains("someone else"), "{refused}");
    let (member, role, _, _) = hub
        .sign_in(&claim("mac", "ANN@team.io", Some("ann-secret-1")))
        .unwrap();
    assert_eq!((member, role), (1, Role::Owner));
    assert!(hub.state().saved.accounts[&1].check("ann-secret-1"));
    assert!(
        hub.state().fails.is_empty(),
        "the right password doesn't count"
    );
    // with the key; the claim never brings its workspace and goes stale
    let hub = made_ago(late);
    assert!(hub
        .sign_in(&claim("mac", "ann@team.io", Some("the-key")))
        .is_ok());
    hub.state()
        .saved
        .devices
        .values_mut()
        .for_each(|d| d.created -= 3_600_000);
    for (email, password) in [
        ("bo@team.io", Some("the-key")),
        ("ann@team.io", None),
        ("ann@team.io", Some("a-guess-123")),
    ] {
        assert!(hub.sign_in(&claim("stranger", email, password)).is_err());
        assert!(
            hub.state().saved.devices.contains_key("mac"),
            "Ann's claim stays"
        );
    }
    assert!(hub
        .sign_in(&claim("phone", "ann@team.io", Some("the-key")))
        .is_ok());
    // once the workspace comes up, what proved its maker is gone
    hub.push(
        1,
        "phone",
        json!({"members": [{"id": 1}], "extra": {"sync": {}}}),
    );
    let g = hub.state();
    assert!(g.canon.is_some());
    assert!(g.saved.seed.is_none() && g.saved.seed_key.is_none());
    drop(g);
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_server_that_had_a_workspace_is_never_claimed_again() {
    let home = std::env::temp_dir().join(format!("wb-claimed-{:x}", wb_sync::random_u64()));
    let claim = |device: &str| Hello {
        claim: Some(9),
        ..hello(device)
    };
    // workspace.json is gone but server.json says there was one (rev > 0)
    let mut saved = Saved {
        rev: 12,
        ..Default::default()
    };
    saved.devices.insert(
        "owner-mac".into(),
        Device {
            tag: 1,
            member: 1,
            token: hash_token("t"),
            created: now_ms() - 3_600_000,
        },
    );
    saved.roles.insert(1, Role::Owner);
    let hub = test_hub(&home, None, saved);
    for device in ["stranger", "owner-mac"] {
        assert!(
            hub.sign_in(&claim(device)).unwrap_err().contains("restore"),
            "{}",
            device
        );
    }
    assert_eq!(
        hub.inner.lock().unwrap().saved.role_of(1),
        Role::Owner,
        "nothing was cleared"
    );
    // even with nobody's computer left on it
    hub.inner.lock().unwrap().saved.devices.clear();
    assert!(hub.sign_in(&claim("stranger")).is_err());
    // the owner's way back: a restore brings the workspace, then the token works
    hub.inner.lock().unwrap().saved.devices.insert(
        "owner-mac".into(),
        Device {
            tag: 1,
            member: 1,
            token: hash_token("t"),
            created: 0,
        },
    );
    assert_eq!(
        hub.sign_in(&Hello {
            token: Some("t".into()),
            ..hello("owner-mac")
        })
        .map(|r| r.0),
        Ok(1)
    );

    // a claim that never brought its workspace (rev 0) gives way after claim_wait
    let mut saved = Saved::default();
    saved.devices.insert(
        "quit-app".into(),
        Device {
            tag: 1,
            member: 1,
            token: hash_token("t"),
            created: now_ms() - (CLAIM_WAIT_SECS as i64 + 1) * 1000,
        },
    );
    saved.roles.insert(1, Role::Owner);
    let hub = test_hub(&home, None, saved);
    assert_eq!(
        hub.sign_in(&claim("stranger")).map(|r| (r.0, r.1)),
        Ok((9, Role::Owner))
    );
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn admins_make_codes_only_for_new_members_and_codes_never_replace_a_password() {
    let home = std::env::temp_dir().join(format!("wb-codes-{:x}", wb_sync::random_u64()));
    let canon = json!({"members": [{"id": 1}, {"id": 2}, {"id": 3}, {"id": 4, "email": "di@team.io"}, {"id": 5}]});
    let mut saved = Saved::default();
    saved.set_role(1, Role::Owner);
    saved.set_role(2, Role::Admin);
    saved.set_role(5, Role::Admin);
    saved
        .accounts
        .insert(3, Account::new("cy@team.io", "cy-secret-33"));
    let hub = test_hub(&home, Some(canon), saved);
    let ask = |from: u64, who: u64| match hub.request(
        from,
        EVERYONE,
        Msg::CreateInvite {
            member: who,
            role: Role::Member,
        },
    ) {
        Reply::To(Msg::Invite { code, .. }) => Ok(code),
        Reply::To(_) => Err("other answer".to_string()),
        Reply::Denied(why) => Err(why),
    };
    // admin 2: not for the owner, another admin, or someone with a password
    assert!(ask(2, 1).unwrap_err().contains("Only the owner"));
    assert!(ask(2, 5).unwrap_err().contains("Only the owner"));
    assert!(ask(2, 3).unwrap_err().contains("Only the owner"));
    // a new member without an account: yes
    let code4 = ask(2, 4).unwrap();
    // the owner may make any of them
    let code3 = ask(1, 3).unwrap();
    assert!(ask(1, 5).is_ok());
    // admins don't see the codes they couldn't make
    let people = {
        let g = hub.inner.lock().unwrap();
        g.saved.people(g.canon.as_deref(), Role::Admin)
    };
    let shown = |m: u64| {
        people
            .iter()
            .find(|p| p.member == m)
            .unwrap()
            .invite
            .is_some()
    };
    assert!(shown(4) && !shown(3) && !shown(5));

    // redeeming a code for someone with a password signs in but keeps the password
    let join = |code: &str, pw: &str| Hello {
        invite: Some(code.into()),
        new_password: Some(pw.into()),
        ..hello("new-mac")
    };
    assert_eq!(
        hub.sign_in(&join(&code3, "taken-over-1")).map(|r| r.0),
        Ok(3)
    );
    let cy = |pw: &str| Hello {
        email: Some("cy@team.io".into()),
        password: Some(pw.into()),
        ..hello("phone")
    };
    assert!(hub.sign_in(&cy("taken-over-1")).is_err());
    assert_eq!(hub.sign_in(&cy("cy-secret-33")).map(|r| r.0), Ok(3));
    // a new member's code still sets up their account
    assert_eq!(
        hub.sign_in(&join(&code4, "di-secret-44")).map(|r| r.0),
        Ok(4)
    );
    assert_eq!(
        hub.inner.lock().unwrap().saved.accounts[&4].email,
        "di@team.io"
    );

    // once someone has come in, an admin can't make a code that signs in
    // as them, even without a password or after taking their access away
    // (which deletes the password)
    assert!(ask(2, 4).unwrap_err().contains("Only the owner"));
    assert!(matches!(
        hub.request(2, EVERYONE, Msg::Revoke { member: 4 }),
        Reply::To(_)
    ));
    assert!(ask(2, 4).unwrap_err().contains("Only the owner"));
    assert!(ask(1, 4).is_ok());
    // an admin code made earlier doesn't bring back a role taken away
    let admin_code = match hub.request(
        1,
        EVERYONE,
        Msg::CreateInvite {
            member: 4,
            role: Role::Admin,
        },
    ) {
        Reply::To(Msg::Invite { code, .. }) => code,
        _ => panic!("the owner makes an admin code"),
    };
    hub.request(
        1,
        EVERYONE,
        Msg::SetRole {
            member: 4,
            role: Role::Member,
        },
    );
    assert!(hub
        .sign_in(&Hello {
            invite: Some(admin_code),
            ..hello("later")
        })
        .unwrap_err()
        .contains("invite code doesn't work"));
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn files_nothing_names_go_after_a_while_but_not_while_a_backup_names_them() {
    let home = std::env::temp_dir().join(format!("wb-gc-{:x}", wb_sync::random_u64()));
    let dir = home.join(FILES_DIR);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::create_dir_all(home.join(BACKUP_DIR)).unwrap();
    let name = |c: char| std::iter::repeat(c).take(64).collect::<String>();
    let now = std::time::SystemTime::now();
    let old = now - Duration::from_secs((FILE_KEEP_DAYS + 1) * 86_400);
    let put = |n: &str, when: std::time::SystemTime| {
        std::fs::write(dir.join(n), b"x").unwrap();
        std::fs::write(dir.join(format!("{}.type", n)), "image/png").unwrap();
        std::fs::File::options()
            .write(true)
            .open(dir.join(n))
            .unwrap()
            .set_modified(when)
            .unwrap();
    };
    let (in_canon, in_backup, orphan, recent) = (name('a'), name('b'), name('c'), name('d'));
    for n in [&in_canon, &in_backup, &orphan] {
        put(n, old);
    }
    put(&recent, now);
    std::fs::write(dir.join(".tmp-0011"), b"part").unwrap();
    std::fs::File::options()
        .write(true)
        .open(dir.join(".tmp-0011"))
        .unwrap()
        .set_modified(old)
        .unwrap();
    let canon = json!({"channels": [{"messages": [{"attachments": [{"file": in_canon, "name": "a.png"}]}]}]}).to_string();
    std::fs::write(
        home.join(BACKUP_DIR).join("daily-20261101.json"),
        json!({"tasks": [{"attachments": [{"file": in_backup}]}]}).to_string(),
    )
    .unwrap();

    // a server that has been cleaning up already (none of these was named lately)
    std::fs::write(dir.join(files::NAMED_FILE), "{}").unwrap();
    // no team copy: nothing goes
    assert!(collect_garbage(&home, None, now).is_empty());
    assert_eq!(
        collect_garbage(&home, Some(&canon), now),
        vec![orphan.clone()]
    );
    assert!(!dir.join(&orphan).exists() && !dir.join(format!("{}.type", orphan)).exists());
    assert!(
        !dir.join(".tmp-0011").exists(),
        "an old broken upload goes too"
    );
    for n in [&in_canon, &in_backup, &recent] {
        assert!(
            dir.join(n).exists() && dir.join(format!("{}.type", n)).exists(),
            "{} stays",
            &n[..4]
        );
    }
    // once the backup that named it is gone, it goes too, FILE_KEEP_DAYS
    // after it was last named
    std::fs::remove_file(home.join(BACKUP_DIR).join("daily-20261101.json")).unwrap();
    assert!(collect_garbage(&home, Some(&canon), now).is_empty());
    let later = now + Duration::from_secs(FILE_KEEP_DAYS * 86_400);
    let mut gone = collect_garbage(&home, Some(&canon), later);
    gone.sort();
    // (by then the recent upload nothing named is old enough too)
    assert_eq!(gone, vec![in_backup.clone(), recent.clone()]);
    assert!(dir.join(&in_canon).exists());
    // a backup that can't be read: nothing is deleted
    put(&orphan, old);
    std::fs::create_dir_all(home.join(BACKUP_DIR).join("odd.json")).unwrap();
    assert!(collect_garbage(&home, Some(&canon), later).is_empty());
    assert!(dir.join(&orphan).exists());
    let _ = std::fs::remove_dir_all(&home);
}

/// A message deleted to someone's Trash (which the server never sees)
/// keeps its file on the server for FILE_KEEP_DAYS after the team's copy
/// last named it, however old the file is; and a server's first clean
/// up deletes nothing it hasn't watched for that long.
#[test]
fn a_file_stays_a_while_after_its_message_is_deleted() {
    let home = std::env::temp_dir().join(format!("wb-gc2-{:x}", wb_sync::random_u64()));
    let dir = home.join(FILES_DIR);
    std::fs::create_dir_all(&dir).unwrap();
    let name = |c: char| std::iter::repeat(c).take(64).collect::<String>();
    let now = std::time::SystemTime::now();
    let day = Duration::from_secs(86_400);
    let old = now - day * (FILE_KEEP_DAYS as u32 + 100);
    let (pic, orphan) = (name('e'), name('f'));
    for n in [&pic, &orphan] {
        std::fs::write(dir.join(n), b"x").unwrap();
        std::fs::File::options()
            .write(true)
            .open(dir.join(n))
            .unwrap()
            .set_modified(old)
            .unwrap();
    }
    let with = json!({"channels": [{"messages": [{"attachments": [{"file": pic}]}]}]}).to_string();
    let without = json!({"channels": [{"messages": []}]}).to_string();
    // the first clean up only starts watching
    assert!(collect_garbage(&home, Some(&with), now).is_empty());
    assert!(dir.join(files::NAMED_FILE).is_file());
    // the message is deleted: the file stays while it was named lately
    let soon = now + day * 3;
    assert!(collect_garbage(&home, Some(&without), soon).is_empty());
    assert!(dir.join(&pic).exists());
    let mut late = collect_garbage(&home, Some(&without), now + day * FILE_KEEP_DAYS as u32);
    late.sort();
    assert_eq!(late, vec![pic.clone(), orphan.clone()]);
    let record = std::fs::read_to_string(dir.join(files::NAMED_FILE)).unwrap();
    assert!(!record.contains(&pic), "forgotten once gone: {}", record);
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn only_a_wrong_current_password_counts_as_a_wrong_try() {
    let home = std::env::temp_dir().join(format!("wb-setpw-{:x}", wb_sync::random_u64()));
    let mut saved = Saved::default();
    saved
        .accounts
        .insert(2, Account::new("bo@team.io", "bo-secret-22"));
    saved
        .accounts
        .insert(3, Account::new("cy@team.io", "cy-secret-33"));
    saved.add_device("mac", 2, None, &|_| false).unwrap();
    let hub = test_hub(
        &home,
        Some(json!({"members": [{"id": 2}, {"id": 3}]})),
        saved,
    );
    let tries = |hub: &Hub| {
        hub.inner
            .lock()
            .unwrap()
            .fails
            .get("bo@team.io")
            .map(|f| f.0)
    };
    // too short, someone else's email: said, not counted
    for _ in 0..MAX_TRIES + 2 {
        assert!(hub
            .set_password(2, "mac", "bo@team.io", "short", Some("bo-secret-22"))
            .unwrap_err()
            .contains("at least"));
        assert!(hub
            .set_password(
                2,
                "mac",
                "cy@team.io",
                "long-enough-1",
                Some("bo-secret-22")
            )
            .is_err());
    }
    assert_eq!(tries(&hub), None);
    // a wrong current password counts
    assert!(hub
        .set_password(2, "mac", "bo@team.io", "long-enough-1", Some("wrong"))
        .unwrap_err()
        .contains("current password"));
    assert_eq!(tries(&hub), Some(1));
    // the right one changes it and forgets the wrong tries
    assert!(hub
        .set_password(
            2,
            "mac",
            "bo@team.io",
            "long-enough-1",
            Some("bo-secret-22")
        )
        .is_ok());
    assert_eq!(tries(&hub), None);
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn reset_codes_guessed_at_once_still_stop_at_the_limit() {
    let home = std::env::temp_dir().join(format!("wb-reset-{:x}", wb_sync::random_u64()));
    let mut saved = Saved::default();
    saved
        .accounts
        .insert(2, Account::new("bo@team.io", "bo-secret-22"));
    let hub = Arc::new(test_hub(
        &home,
        Some(json!({"members": [{"id": 2}]})),
        saved,
    ));
    hub.inner
        .lock()
        .unwrap()
        .resets
        .insert("bo@team.io".into(), ("ABCD-EFGH-JKMN".into(), now_ms()));
    let guess = |code: String, pw: &str| Hello {
        email: Some("bo@team.io".into()),
        reset_code: Some(code),
        new_password: Some(pw.into()),
        ..hello("d")
    };
    // a password that won't do isn't a wrong try
    for _ in 0..MAX_TRIES + 2 {
        assert!(hub
            .sign_in(&guess("ZZZZ-ZZZZ-ZZZZ".into(), "short"))
            .unwrap_err()
            .contains("at least"));
    }
    assert!(hub.inner.lock().unwrap().fails.is_empty());
    let guesses: Vec<_> = (0..20)
        .map(|i| {
            let hub = hub.clone();
            let g = guess(format!("WXYZ-WXYZ-{:04}", i), "long-enough-1");
            std::thread::spawn(move || hub.sign_in(&g).unwrap_err())
        })
        .collect();
    let answers: Vec<String> = guesses.into_iter().map(|g| g.join().unwrap()).collect();
    // (some are turned away while the server is busy hashing: not checked)
    let checked = answers
        .iter()
        .filter(|a| !a.contains("Too many") && !a.contains("busy"))
        .count();
    assert!(
        checked <= MAX_TRIES as usize,
        "{} guesses were checked",
        checked
    );
    for i in 0..MAX_TRIES {
        let _ = hub.sign_in(&guess(format!("WXYZ-LATE-{:04}", i), "long-enough-1"));
    }
    assert!(hub
        .sign_in(&guess("ABCD-EFGH-JKMN".into(), "long-enough-1"))
        .unwrap_err()
        .contains("Too many"));
    // wrong passwords don't stop a reset, nor wrong codes signing in
    assert!(hub.inner.lock().unwrap().locked("bo@team.io").is_none());
    let _ = std::fs::remove_dir_all(&home);
}

#[cfg(unix)]
#[test]
fn saved_files_are_for_this_user_only() {
    use std::os::unix::fs::PermissionsExt;
    let home = std::env::temp_dir().join(format!("wb-mode-{:x}", wb_sync::random_u64()));
    std::fs::create_dir_all(&home).unwrap();
    let path = home.join(WORKSPACE_FILE);
    // an old tmp file left readable by everyone
    std::fs::write(path.with_extension("json.tmp"), "old").unwrap();
    std::fs::set_permissions(
        path.with_extension("json.tmp"),
        std::fs::Permissions::from_mode(0o644),
    )
    .unwrap();
    write_atomic(&path, "{}").unwrap();
    let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{}");
    assert!(!path.with_extension("json.tmp").exists());
    // replacing it keeps it whole and private, and leaves no temp file
    write_atomic(&path, b"{\"a\":1}").unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{\"a\":1}");
    let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    assert!(!path.with_extension("json.tmp").exists());
    // the files folder's dot-file stages next to itself the same way
    assert_eq!(
        tmp_path(&home.join(files::NAMED_FILE)),
        home.join(".named.json.tmp")
    );
    let _ = std::fs::remove_dir_all(&home);
}

// Unix file modes; Windows keeps a user's files private through the folder
#[cfg(unix)]
#[test]
fn an_email_invite_saves_both_files_for_this_user_only() {
    use std::os::unix::fs::PermissionsExt;
    let home = std::env::temp_dir().join(format!("wb-invmode-{:x}", wb_sync::random_u64()));
    std::fs::create_dir_all(&home).unwrap();
    persist_email_invite(&home, &json!({"members": []}), &Saved::default()).unwrap();
    for file in [WORKSPACE_FILE, STATE_FILE] {
        let path = home.join(file);
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "{file}");
        assert!(!path.with_extension("json.tmp").exists(), "{file}");
    }
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_request_is_signed_in_only_with_the_devices_own_token() {
    use axum::http::{HeaderMap, HeaderValue};
    let mut saved = Saved::default();
    saved.devices.insert(
        "mac-1".into(),
        Device {
            tag: 1,
            member: 2,
            token: hash_token("right"),
            created: 0,
        },
    );
    let auth = |v: &str| {
        let mut h = HeaderMap::new();
        h.insert(header::AUTHORIZATION, HeaderValue::from_str(v).unwrap());
        h
    };
    assert_eq!(
        bearer(&auth("Bearer mac-1:right")),
        Some(("mac-1", "right"))
    );
    assert_eq!(bearer(&auth("Bearer mac-1")), None);
    assert_eq!(bearer(&auth("Basic mac-1:right")), None);
    assert_eq!(bearer(&HeaderMap::new()), None);
    assert!(saved.device_with("mac-1", "right").is_some());
    assert!(saved.device_with("mac-1", "wrong").is_none());
    assert!(saved.device_with("mac-1", "").is_none());
    assert!(saved.device_with("mac-2", "right").is_none());
}

#[test]
fn a_full_set_of_device_tags_gives_up_the_oldest_unconnected_record() {
    let mut saved = Saved::default();
    // a free tag near the one asked for
    saved.add_device("a", 2, Some(5), &|_| false).unwrap();
    assert_eq!(saved.add_device("b", 2, Some(5), &|_| false).unwrap().0, 6);
    saved.devices.clear();
    for i in 0..1024u16 {
        saved.devices.insert(
            format!("d{i}"),
            Device {
                tag: i,
                member: 2,
                token: String::new(),
                created: 1000 + i as i64,
            },
        );
    }
    saved.push.insert(
        "d1".into(),
        push::PushToken {
            token: "ab".repeat(32),
            platform: "ios".into(),
            env: "production".into(),
            updated: 1,
            workspace: None,
            prefs: None,
        },
    );
    // d0 is connected: d1, the oldest record that isn't, gives its tag up
    let (tag, _) = saved.add_device("new", 3, Some(0), &|d| d == "d0").unwrap();
    assert_eq!(tag, 1);
    assert!(saved.devices.contains_key("d0") && !saved.devices.contains_key("d1"));
    assert!(saved.push.is_empty(), "its push token goes with it");
    let tags: std::collections::HashSet<u16> = saved.devices.values().map(|d| d.tag).collect();
    assert_eq!(tags.len(), 1024, "no two devices share a tag");
    // a device signing in again keeps its own
    assert_eq!(saved.add_device("d7", 2, None, &|_| true).unwrap().0, 7);
    // every one connected: none is taken over
    assert!(saved.add_device("another", 3, None, &|_| true).is_none());
    assert_eq!(saved.devices.len(), 1024);
    assert!(!saved.devices.contains_key("another"));
}

#[test]
fn a_new_password_signs_out_the_persons_other_devices() {
    let home = std::env::temp_dir().join(format!("wb-pwout-{:x}", wb_sync::random_u64()));
    let mut saved = Saved::default();
    saved
        .accounts
        .insert(2, Account::new("bo@team.io", "bo-secret-22"));
    let hub = test_hub(
        &home,
        Some(json!({"members": [{"id": 2}, {"id": 3}]})),
        saved,
    );
    let mut kicks = hub.kicks.subscribe();
    let devices = |hub: &Hub| -> Vec<String> {
        let g = hub.inner.lock().unwrap();
        g.saved.devices.keys().cloned().collect()
    };
    {
        let mut g = hub.inner.lock().unwrap();
        for (d, m) in [("mac", 2), ("stolen", 2), ("cy-mac", 3)] {
            g.saved.add_device(d, m, None, &|_| false).unwrap();
        }
    }
    let add_key = |hub: &Hub, id: u64, member: u64| {
        hub.inner
            .lock()
            .unwrap()
            .saved
            .mcp
            .push(crate::mcp::McpKey {
                info: wb_net::McpKeyInfo {
                    id,
                    name: format!("key {id}"),
                    write: true,
                    created: now_ms(),
                    used: None,
                },
                member,
                token: format!("hash {id}"),
            });
    };
    let keys = |hub: &Hub| -> Vec<u64> {
        let g = hub.inner.lock().unwrap();
        g.saved.mcp.iter().map(|k| k.info.id).collect()
    };
    // a key whoever took Bo's device made, and one of Cy's
    add_key(&hub, 1, 2);
    add_key(&hub, 2, 3);
    // Bo changes the password on the Mac: the other device of Bo's is out,
    // and so are Bo's MCP keys
    assert!(hub
        .set_password(2, "mac", "bo@team.io", "bo-secret-23", Some("bo-secret-22"))
        .is_ok());
    assert_eq!(devices(&hub), ["cy-mac", "mac"]);
    assert_eq!(*kicks.try_recv().unwrap(), ["stolen".to_string()]);
    assert_eq!(keys(&hub), [2]);
    add_key(&hub, 3, 2);
    // a reset from a new phone signs out the Mac too
    hub.inner
        .lock()
        .unwrap()
        .resets
        .insert("bo@team.io".into(), ("ABCD-EFGH-JKMN".into(), now_ms()));
    assert!(hub
        .sign_in(&Hello {
            email: Some("bo@team.io".into()),
            reset_code: Some("ABCD-EFGH-JKMN".into()),
            new_password: Some("bo-secret-24".into()),
            ..hello("phone")
        })
        .is_ok());
    assert_eq!(devices(&hub), ["cy-mac", "phone"]);
    assert_eq!(*kicks.try_recv().unwrap(), ["mac".to_string()]);
    assert_eq!(keys(&hub), [2], "a reset takes Bo's MCP keys back too");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn setting_a_password_ends_codes_made_for_that_person() {
    let home = std::env::temp_dir().join(format!("wb-pwcode-{:x}", wb_sync::random_u64()));
    let mut saved = Saved::default();
    saved.add_device("mac", 2, None, &|_| false).unwrap();
    let hub = test_hub(
        &home,
        Some(json!({"members": [{"id": 2}, {"id": 3}]})),
        saved,
    );
    let (bo, cy) = {
        let mut g = hub.inner.lock().unwrap();
        (
            g.saved.make_invite(2, Role::Member),
            g.saved.make_invite(3, Role::Member),
        )
    };
    // Bo signs in with an admin's code on one computer and sets a password
    assert!(hub
        .set_password(2, "mac", "bo@team.io", "bo-secret-22", None)
        .is_ok());
    {
        let g = hub.inner.lock().unwrap();
        assert!(
            !g.saved.invites.contains_key(&bo),
            "Bo's code no longer works"
        );
        assert!(g.saved.invites.contains_key(&cy), "Cy's still does");
    }
    assert!(hub
        .sign_in(&Hello {
            invite: Some(bo.clone()),
            ..hello("other")
        })
        .unwrap_err()
        .contains("invite code doesn't work"));
    // the same after changing it, or a reset
    let again = hub.inner.lock().unwrap().saved.make_invite(2, Role::Member);
    assert!(hub
        .set_password(2, "mac", "bo@team.io", "bo-secret-23", Some("bo-secret-22"))
        .is_ok());
    assert!(!hub.inner.lock().unwrap().saved.invites.contains_key(&again));
    let third = {
        let mut g = hub.inner.lock().unwrap();
        g.resets
            .insert("bo@team.io".into(), ("ABCD-EFGH-JKMN".into(), now_ms()));
        g.saved.make_invite(2, Role::Member)
    };
    assert!(hub
        .sign_in(&Hello {
            email: Some("bo@team.io".into()),
            reset_code: Some("ABCD-EFGH-JKMN".into()),
            new_password: Some("bo-secret-24".into()),
            ..hello("phone")
        })
        .is_ok());
    assert!(!hub.inner.lock().unwrap().saved.invites.contains_key(&third));
    let _ = std::fs::remove_dir_all(&home);
}

/// A record of what was named lately that got cut short (it was being
/// written when the power went) deletes nothing: every file's clock
/// starts again, and the record is whole again afterwards.
#[test]
fn a_broken_named_record_deletes_nothing_and_starts_the_clock_again() {
    let home = std::env::temp_dir().join(format!("wb-gc3-{:x}", wb_sync::random_u64()));
    let dir = home.join(FILES_DIR);
    std::fs::create_dir_all(&dir).unwrap();
    let name = |c: char| std::iter::repeat(c).take(64).collect::<String>();
    let now = std::time::SystemTime::now();
    let day = Duration::from_secs(86_400);
    let old = now - day * (FILE_KEEP_DAYS as u32 + 100);
    let trashed = name('a');
    std::fs::write(dir.join(&trashed), b"x").unwrap();
    std::fs::File::options()
        .write(true)
        .open(dir.join(&trashed))
        .unwrap()
        .set_modified(old)
        .unwrap();
    let without = json!({"channels": [{"messages": []}]}).to_string();
    for broken in ["", "{\"aaaa", "\0\0\0\0"] {
        std::fs::write(dir.join(files::NAMED_FILE), broken).unwrap();
        assert!(
            collect_garbage(&home, Some(&without), now).is_empty(),
            "nothing goes with a record of {:?}",
            broken
        );
        assert!(dir.join(&trashed).exists());
        let record = std::fs::read_to_string(dir.join(files::NAMED_FILE)).unwrap();
        let map: BTreeMap<String, i64> = serde_json::from_str(&record).unwrap();
        assert!(map.contains_key(&trashed), "rebuilt: {}", record);
        assert!(!dir.join(format!("{}.tmp", files::NAMED_FILE)).exists());
    }
    // the clock started at `now`: still here a while later, gone after
    // FILE_KEEP_DAYS
    assert!(collect_garbage(&home, Some(&without), now + day * 10).is_empty());
    assert_eq!(
        collect_garbage(&home, Some(&without), now + day * FILE_KEEP_DAYS as u32),
        vec![trashed.clone()]
    );
    let _ = std::fs::remove_dir_all(&home);
}

/// Changes to the team's copy come several a second while people work, and
/// each write is the whole copy: it's written once they stop for a moment
/// (or a while after the first one, while they go on). The first copy and
/// stopping write at once, and so do other changes (people, devices).
#[test]
fn the_team_copy_is_written_once_changes_settle() {
    use std::time::Instant;
    let home = std::env::temp_dir().join(format!("wb-settle-{:x}", wb_sync::random_u64()));
    std::fs::create_dir_all(&home).unwrap();
    let path = home.join(WORKSPACE_FILE);
    let hub = test_hub(&home, Some(json!({"workspace": "one"})), Saved::default());
    let change = |name: &str| {
        let mut g = hub.inner.lock().unwrap();
        g.canon.as_mut().map(Arc::make_mut).unwrap()["workspace"] = json!(name);
        hub.broadcast_canon(&mut g, false);
    };
    let on_disk = || {
        std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .map(|v| v["workspace"].as_str().unwrap_or("").to_string())
    };

    change("one");
    hub.save_tick();
    assert_eq!(on_disk().as_deref(), Some("one"), "the first copy at once");

    change("two");
    hub.save_tick();
    assert_eq!(on_disk().as_deref(), Some("one"), "not on every change");
    let quiet = Instant::now() - SAVE_QUIET - Duration::from_millis(10);
    hub.inner.lock().unwrap().canon_due = Some((quiet, quiet));
    hub.save_tick();
    assert_eq!(on_disk().as_deref(), Some("two"), "once they stop");

    // changes that go on are still written after a while
    change("three");
    let first = Instant::now() - SAVE_AT_MOST - Duration::from_millis(10);
    hub.inner.lock().unwrap().canon_due = Some((first, Instant::now()));
    hub.save_tick();
    assert_eq!(on_disk().as_deref(), Some("three"));

    // a change to people or devices goes at once, without the copy
    change("four");
    hub.inner.lock().unwrap().saved.roles.insert(7, Role::Admin);
    hub.inner.lock().unwrap().dirty = true;
    hub.save_tick();
    assert_eq!(on_disk().as_deref(), Some("three"));
    assert_eq!(load_saved(&home).unwrap().role_of(7), Role::Admin);

    // stopping writes what is left, and the revision with it
    change("five");
    hub.save_tick();
    assert_eq!(on_disk().as_deref(), Some("three"));
    hub.flush();
    assert_eq!(on_disk().as_deref(), Some("five"));
    assert_eq!(
        load_saved(&home).unwrap().rev,
        hub.inner.lock().unwrap().saved.rev
    );
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_command_tells_a_busy_server_from_one_that_is_off() {
    let root = std::env::temp_dir().join(format!("wb-running-{:x}", wb_sync::random_u64()));
    let other = root.join(registry::WORKSPACES_DIR).join("w2");
    std::fs::create_dir_all(&other).unwrap();
    let ask = |home: &Path| {
        admin::request_files_within(
            home,
            (REQUEST_FILE, RESULT_FILE),
            &json!({"people": true}),
            Duration::from_millis(200),
            Duration::from_millis(200),
        )
    };
    // off: the request waits for the next start
    assert!(!admin::server_running(&root));
    assert!(ask(&root).unwrap().is_none());
    assert!(root.join(REQUEST_FILE).exists());
    std::fs::remove_file(root.join(REQUEST_FILE)).unwrap();

    // running but not taking it: an error, and the request is withdrawn
    let running = admin::hold_running(&root).expect("lock");
    assert!(admin::server_running(&root));
    assert!(
        admin::server_running(&other),
        "a workspace under the same server"
    );
    let err = ask(&root).unwrap_err().to_string();
    assert!(err.contains("nothing was done"), "{err}");
    assert!(!root.join(REQUEST_FILE).exists());
    let err = ask(&other).unwrap_err().to_string();
    assert!(err.contains("nothing was done"), "{err}");
    assert!(!other.join(REQUEST_FILE).exists());

    // once taken, a withdrawal can't happen: it says where the answer goes
    let taker = {
        let root = root.clone();
        std::thread::spawn(move || {
            let until = std::time::Instant::now() + Duration::from_secs(5);
            while std::time::Instant::now() < until {
                if admin::take_request(&root.join(REQUEST_FILE)).is_some() {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            false
        })
    };
    let err = ask(&root).unwrap_err().to_string();
    assert!(taker.join().unwrap());
    assert!(err.contains("still on it"), "{err}");
    assert!(err.contains(RESULT_FILE), "{err}");

    drop(running);
    assert!(!admin::server_running(&root));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_code_from_a_signed_in_computer_signs_a_phone_in_once() {
    let home = std::env::temp_dir().join(format!("wb-link-{:x}", wb_sync::random_u64()));
    let mut saved = Saved::default();
    saved
        .accounts
        .insert(2, Account::new("bo@team.io", "bo-secret-22"));
    let hub = test_hub(
        &home,
        Some(json!({"members": [{"id": 2}, {"id": 3}]})),
        saved,
    );
    {
        let mut g = hub.inner.lock().unwrap();
        for (d, m) in [("mac", 2), ("cy-mac", 3)] {
            g.saved.add_device(d, m, None, &|_| false).unwrap();
        }
    }
    let code = |hub: &Hub, member: u64, device: &str| match hub.new_link(member, device) {
        Msg::LinkCode { code, seconds } => {
            assert_eq!(seconds, LINK_SECS as u64);
            code
        }
        m => panic!("not a link code: {:?}", m),
    };
    let phone = |device: &str, code: &str| Hello {
        link_code: Some(code.into()),
        ..hello(device)
    };
    // six capital letters and digits, without look-alikes
    let c = code(&hub, 2, "mac");
    assert_eq!(c.len(), 6);
    assert!(c
        .chars()
        .all(|ch| "ABCDEFGHJKMNPQRSTUVWXYZ23456789".contains(ch)));
    // typed in lower case with a space: the phone is in as Bo, with a token
    let typed = format!("{} {}", &c[..3], &c[3..]).to_lowercase();
    let (member, _, _, token) = hub.sign_in(&phone("phone", &typed)).unwrap();
    assert_eq!(member, 2);
    assert!(token.is_some());
    assert!(hub.device_is("phone", 2));
    // it works once
    assert!(hub
        .sign_in(&phone("phone-2", &c))
        .unwrap_err()
        .contains("doesn't work"));
    // a new code from the same computer ends the one before
    let old = code(&hub, 2, "mac");
    let new = code(&hub, 2, "mac");
    assert!(hub.sign_in(&phone("p3", &old)).is_err());
    // another person's code stays
    let cy = code(&hub, 3, "cy-mac");
    assert_eq!(hub.sign_in(&phone("p4", &new)).map(|r| r.0), Ok(2));
    assert_eq!(hub.sign_in(&phone("p5", &cy)).map(|r| r.0), Ok(3));
    // a code from a computer that was signed out since (password changed
    // elsewhere, access removed) no longer works
    let late = code(&hub, 2, "mac");
    assert!(hub
        .set_password(
            2,
            "phone",
            "bo@team.io",
            "bo-secret-23",
            Some("bo-secret-22")
        )
        .is_ok());
    assert!(hub.sign_in(&phone("p6", &late)).is_err());
    assert!(!hub.device_is("p6", 2));
    // an expired code doesn't work
    let cy2 = code(&hub, 3, "cy-mac");
    hub.inner.lock().unwrap().links.get_mut(&cy2).unwrap().made -= LINK_SECS * 1000;
    assert!(hub.sign_in(&phone("p7", &cy2)).is_err());
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn guessing_link_codes_stops_after_a_few_tries_a_minute() {
    let home = std::env::temp_dir().join(format!("wb-linkguess-{:x}", wb_sync::random_u64()));
    let hub = test_hub(
        &home,
        Some(json!({"members": [{"id": 2}]})),
        Saved::default(),
    );
    hub.inner
        .lock()
        .unwrap()
        .saved
        .add_device("mac", 2, None, &|_| false)
        .unwrap();
    let real = match hub.new_link(2, "mac") {
        Msg::LinkCode { code, .. } => code,
        m => panic!("not a link code: {:?}", m),
    };
    let try_code = |c: &str| {
        hub.sign_in(&Hello {
            link_code: Some(c.into()),
            ..hello("guesser")
        })
    };
    for _ in 0..LINK_TRIES_A_MINUTE {
        assert!(try_code("ZZZZZZ").unwrap_err().contains("doesn't work"));
    }
    // even the right code waits until the minute is over
    assert!(try_code(&real).unwrap_err().contains("Too many"));
    hub.inner.lock().unwrap().link_fails.1 -= 60_000;
    assert_eq!(try_code(&real).map(|r| r.0), Ok(2));
    let _ = std::fs::remove_dir_all(&home);
}

/// People who may see the same get the same broadcast, made once per
/// revision: a whole copy or a change, without what is hidden from them,
/// the same as made for each on its own.
#[test]
fn a_broadcast_is_made_once_for_people_who_see_the_same() {
    let canon = json!({"members": [{"id": 1}, {"id": 2}, {"id": 3}, {"id": 4}], "channels": [
        {"id": 10, "kind": "Channel", "members": []},
        {"id": 12, "kind": "Channel", "private": true, "members": [1, 4]},
    ]});
    let delta = json!({"channels": [{"id": 12, "kind": "Channel", "private": true, "members": [1, 4], "name": "x"}]});
    let c = Canon::new(Arc::new(canon.clone()), 5, Some(delta.clone()), vec![]);
    // 2 and 3 aren't in channel 12; 1 and 4 are
    let (two, gone) = c.update_for(2);
    assert_eq!(c.update_for(3), (two.clone(), gone.clone()));
    let (data, hidden) = copy_for(&canon, 2, false).unwrap();
    let alone = Msg::Update {
        data,
        rev: 5,
        hidden: hidden.clone(),
    }
    .to_json();
    assert_eq!(two, alone);
    assert_eq!(gone, left_out(&canon, &hidden));
    assert_eq!(c.made.locked().len(), 1);
    // nothing hidden: the whole copy, not kept with the others
    assert_eq!(c.update_for(1).0, c.whole_json());
    assert_eq!(c.update_for(4).0, c.whole_json());
    assert_eq!(c.made.locked().len(), 1);
    // the change: one for 2 and 3, another for 1 and 4
    let d2 = c.delta_for(2, &[]).unwrap();
    assert_eq!(c.delta_for(3, &[]).unwrap(), d2);
    assert!(!d2.0.contains("\"name\":\"x\""), "{}", d2.0);
    let d1 = c.delta_for(1, &[]).unwrap();
    assert_eq!(c.delta_for(4, &[]).unwrap(), d1);
    assert!(d1.0.contains("\"name\":\"x\""), "{}", d1.0);
    assert_eq!(c.made.locked().len(), 3);
    // one whose last copy left channel 12 out gets it back whole: its own
    let back = c.delta_for(4, &[12]).unwrap();
    assert_eq!(c.made.locked().len(), 4);
    let fresh = Canon::new(Arc::new(canon.clone()), 5, Some(delta), vec![]);
    assert_eq!(fresh.delta_for(4, &[12]).unwrap(), back);
}

#[test]
fn waiting_for_a_busy_workspace_leaves_the_other_connections_running() {
    let home = std::env::temp_dir().join(format!("wb-busy-lock-{:x}", wb_sync::random_u64()));
    std::fs::create_dir_all(&home).unwrap();
    let hub = Arc::new(test_hub(&home, None, Saved::default()));
    // one worker thread: a task stuck on the lock would stall every other one
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_time()
        .build()
        .unwrap();
    // a long merge elsewhere holds the lock
    let held = hub.clone();
    let (locked_tx, locked_rx) = std::sync::mpsc::channel();
    let merge = std::thread::spawn(move || {
        let _g = held.inner.locked();
        locked_tx.send(()).unwrap();
        std::thread::sleep(Duration::from_millis(600));
    });
    locked_rx.recv().unwrap();
    let ran_while_waiting = rt.block_on(async {
        let waiter = hub.clone();
        let (started_tx, started_rx) = tokio::sync::oneshot::channel();
        let waiting = tokio::spawn(async move {
            started_tx.send(()).unwrap();
            let _g = waiter.state();
        });
        started_rx.await.unwrap();
        tokio::time::sleep(Duration::from_millis(50)).await;
        // a ping on another connection is answered meanwhile
        let other = tokio::spawn(async { std::time::Instant::now() });
        let answered = other.await.unwrap();
        waiting.await.unwrap();
        answered
    });
    let released = std::time::Instant::now();
    merge.join().unwrap();
    assert!(
        released.duration_since(ran_while_waiting) > Duration::from_millis(200),
        "the other task ran only after the lock was let go"
    );
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn messages_written_from_a_borrowed_copy_are_the_same_as_wb_nets() {
    let data = json!({"workspace": "Team", "channels": [{"id": 10, "messages": [{"id": 11, "text": "hi"}]}]});
    for hidden in [vec![], vec![12, 13]] {
        let msg = Msg::Update {
            data: data.clone(),
            rev: 7,
            hidden: hidden.clone(),
        };
        assert_eq!(update_json(&data, 7, &hidden), msg.to_json());
    }
    for (snapshot, token, email, hidden) in [
        (None, None, None, vec![]),
        (
            Some(data.clone()),
            Some("tok".to_string()),
            Some("a@b.c".to_string()),
            vec![12],
        ),
        (Some(data.clone()), None, None, vec![]),
    ] {
        let msg = Msg::Welcome {
            tag: 3,
            snapshot: snapshot.clone(),
            rev: 9,
            member: 4,
            role: Role::Admin,
            token: token.clone(),
            email: email.clone(),
            hidden: hidden.clone(),
            deltas: true,
            epoch: Some(77),
            since: snapshot.is_none().then_some(5),
            part: snapshot.is_none().then(|| json!({"tasks": []})),
        };
        let part = json!({"tasks": []});
        let raw = snapshot
            .as_ref()
            .map(|s| serde_json::value::to_raw_value(s).unwrap());
        let ours = welcome_json(
            3,
            raw.as_deref(),
            9,
            4,
            Role::Admin,
            token,
            email,
            &hidden,
            77,
            snapshot.is_none().then_some((5, &part)),
        );
        assert_eq!(ours, msg.to_json());
        assert_eq!(Msg::parse(&ours), Some(msg));
    }
}

#[test]
fn what_is_left_out_is_every_id_inside_the_hidden_items() {
    let canon = json!({
        "channels": [
            {"id": 10, "messages": [{"id": 11, "replies": [{"id": 12}, {"text": "no id"}]}]},
            {"id": 20, "messages": [{"id": 21}]}
        ],
        "spaces": [{"id": 30, "folders": [{"id": 31, "lists": [{"id": 32}]}], "lists": [{"id": 33}],
                    "statuses": [{"name": "open"}]}],
        "tasks": [{"id": 40, "activity": [{"id": 41}], "checklist": []}],
        "docs": [{"id": 50}]
    });
    for hidden in [
        vec![10],
        vec![30, 40],
        vec![10, 20, 30, 40, 50],
        vec![99],
        vec![],
    ] {
        assert_eq!(
            left_out(&canon, &hidden),
            wb_sync::ids_inside(&canon, &hidden),
            "{:?}",
            hidden
        );
    }
}

/// A member's own state the server keeps can't grow without end from
/// pieces that each fit: near MAX_MINE_KEPT, entries long gone (a deleted
/// AI chat, a row put back) go, what they still have stays, and a piece
/// that would make it bigger than that is not taken.
#[test]
fn a_members_own_state_stays_within_its_most() {
    let home = std::env::temp_dir().join(format!("wb-mine-cap-{:x}", wb_sync::random_u64()));
    std::fs::create_dir_all(&home).unwrap();
    let hub = Arc::new(test_hub(
        &home,
        Some(json!({"workspace": "one"})),
        Saved::default(),
    ));
    let old = now_ms() - (mine::MINE_GONE_DAYS + 1) * 86_400_000;
    let big = "x".repeat(1024 * 1024);
    // real chats near the most, and many old deleted ones
    let mut chats = serde_json::Map::new();
    for i in 0..(mine::MAX_MINE_KEPT / (1024 * 1024) - 4) {
        chats.insert(
            format!("{}", i + 1),
            json!({"chat": {"title": big}, "at": old}),
        );
    }
    for i in 0..20_000 {
        chats.insert(format!("{}", 100_000 + i), json!({"gone": true, "at": old}));
    }
    let recent_gone = json!({"gone": true, "at": now_ms()});
    chats.insert("999999".into(), recent_gone.clone());
    hub.state()
        .saved
        .mine
        .insert(1, Arc::new(json!({"ai_chats": chats, "inbox": {"r1": {"tab": "", "at": old}, "r2": {"tab": "later", "at": old}}})));
    // a small piece: the long gone entries go, the rest stays, it is taken
    hub.take_mine(1, &json!({"read": {"10": {"ts": 9, "at": now_ms()}}}), true);
    let kept = hub.state().saved.mine[&1].clone();
    let chats = kept["ai_chats"].as_object().unwrap();
    assert!(chats.get("100000").is_none());
    assert_eq!(chats.get("999999"), Some(&recent_gone));
    assert!(chats.get("1").is_some());
    assert!(kept["inbox"].get("r1").is_none());
    assert_eq!(kept["inbox"]["r2"]["tab"], "later");
    assert_eq!(kept["read"]["10"]["ts"], 9);
    // pieces of new chats that would take it past the most: not taken
    for round in 0..3 {
        let piece = json!({"ai_chats": {
            format!("{}", 500 + 2 * round): {"chat": {"title": big}, "at": now_ms()},
            format!("{}", 501 + 2 * round): {"chat": {"title": big}, "at": now_ms()}
        }});
        hub.take_mine(1, &piece, true);
    }
    let kept = hub.state().saved.mine[&1].clone();
    assert!(mine::json_fits(&kept, mine::MAX_MINE_KEPT));
    assert!(kept["ai_chats"].get("501").is_some(), "taken while it fit");
    assert!(kept["ai_chats"].get("502").is_none(), "not past the most");
    assert_eq!(kept["read"]["10"]["ts"], 9);
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn reading_state_is_written_on_its_own_and_moved_out_of_an_older_server_json() {
    let home = std::env::temp_dir().join(format!("wb-mine-file-{:x}", wb_sync::random_u64()));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(home.join(WORKSPACE_FILE), r#"{"workspace": "one"}"#).unwrap();
    // an older server kept reading state in server.json, pretty printed
    let old_mine = json!({"read": {"10": {"ts": 5, "at": 100}}});
    std::fs::write(
        home.join(STATE_FILE),
        serde_json::to_string_pretty(&json!({"rev": 4, "mine": {"1": old_mine}})).unwrap(),
    )
    .unwrap();
    let (_stop, stop) = watch::channel(false);
    let hub = Hub::open(
        home.clone(),
        home.clone(),
        None,
        &Options::default(),
        None,
        stop,
        Default::default(),
    )
    .unwrap();
    assert_eq!(*hub.state().saved.mine[&1], old_mine);
    hub.save_tick();
    let state = std::fs::read_to_string(home.join(STATE_FILE)).unwrap();
    assert!(!state.contains("\"read\""), "moved out: {state}");
    assert!(!state.contains('\n'), "written compact: {state}");
    let file: Value =
        serde_json::from_str(&std::fs::read_to_string(home.join(MINE_FILE)).unwrap()).unwrap();
    assert_eq!(file, json!({"1": old_mine}));
    assert_eq!(load_saved(&home).unwrap().rev, 4);

    // someone opens a conversation: mine.json alone
    let before = std::fs::metadata(home.join(STATE_FILE))
        .unwrap()
        .modified()
        .unwrap();
    std::thread::sleep(Duration::from_millis(20));
    let newer = json!({"read": {"10": {"ts": 9, "at": 200}}});
    assert_eq!(hub.take_mine(1, &newer, false), None);
    // not at once: in a moment (MINE_WAIT), or when the server stops
    hub.save_tick();
    assert_eq!(*load_saved(&home).unwrap().mine[&1], old_mine);
    hub.flush();
    // and on a save tick once its time comes
    let newest = json!({"read": {"12": {"ts": 10, "at": 210}}});
    assert_eq!(hub.take_mine(1, &newest, false), None);
    hub.state().mine_due = Some(std::time::Instant::now());
    hub.save_tick();
    assert_eq!(
        load_saved(&home).unwrap().mine[&1]["read"]["12"],
        newest["read"]["12"]
    );
    assert_eq!(
        std::fs::metadata(home.join(STATE_FILE))
            .unwrap()
            .modified()
            .unwrap(),
        before,
        "server.json isn't written again"
    );
    assert_eq!(
        *load_saved(&home).unwrap().mine[&1],
        *hub.state().saved.mine[&1]
    );
    assert!(!std::fs::read_to_string(home.join(WORKSPACE_FILE))
        .unwrap()
        .contains("\"read\""));

    // back on an older server for a while, which wrote it in server.json
    // again: both are merged, the newest entry winning
    let mut both =
        serde_json::from_str::<Value>(&std::fs::read_to_string(home.join(STATE_FILE)).unwrap())
            .unwrap();
    both["mine"] = json!({"1": {"read": {"10": {"ts": 7, "at": 150}, "11": {"ts": 2, "at": 300}}}, "2": {"x": 1}});
    std::fs::write(home.join(STATE_FILE), both.to_string()).unwrap();
    let loaded = load_saved(&home).unwrap();
    assert_eq!(
        loaded.mine[&1]["read"]["10"],
        json!({"ts": 9, "at": 200}),
        "the newer from mine.json"
    );
    assert_eq!(
        loaded.mine[&1]["read"]["11"],
        json!({"ts": 2, "at": 300}),
        "only in server.json"
    );
    assert_eq!(*loaded.mine[&2], json!({"x": 1}));
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_backup_check_with_nothing_new_reads_and_writes_nothing() {
    let home = std::env::temp_dir().join(format!("wb-backup-skip-{:x}", wb_sync::random_u64()));
    std::fs::create_dir_all(&home).unwrap();
    let hub = test_hub(&home, Some(json!({"workspace": "one"})), Saved::default());
    hub.backup_now();
    let dir = home.join(BACKUP_DIR);
    assert_eq!(backup_files(&dir, "hourly").len(), 1);
    assert_eq!(backup_files(&dir, "daily").len(), 1);
    assert!(hub.state().backed_up.is_some());
    // the files are gone, but nothing changed: the next check doesn't look
    for f in backup_files(&dir, "hourly")
        .into_iter()
        .chain(backup_files(&dir, "daily"))
    {
        std::fs::remove_file(f).unwrap();
    }
    hub.backup_now();
    assert!(backup_files(&dir, "hourly").is_empty());
    // a change: the next check writes it
    {
        let mut g = hub.state();
        g.canon.as_mut().map(Arc::make_mut).unwrap()["workspace"] = json!("two");
        hub.broadcast_canon(&mut g, false);
    }
    hub.backup_now();
    let hourly = backup_files(&dir, "hourly");
    assert_eq!(hourly.len(), 1);
    assert!(std::fs::read_to_string(&hourly[0]).unwrap().contains("two"));
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn marks_of_what_a_delete_takes_away_are_the_same_as_all_marks() {
    let canon = json!({
        "channels": [
            {"id": 10, "messages": [
                {"id": 11, "author": 1, "text": "hi", "replies": [{"id": 12, "author": 2, "text": "yo"}]},
                {"id": 13, "author": 2, "text": "there"}
            ]},
            {"id": 20, "messages": [{"id": 21, "author": 1, "text": "x"}]}
        ],
        "tasks": [
            {"id": 30, "activity": [{"id": 31, "comment": true, "author": 1, "text": "c"}, {"id": 32, "text": "moved"}]},
            {"id": 40, "activity": [{"id": 41, "comment": true, "author": 2, "text": "d"}]}
        ]
    });
    let all = spaces::written_marks(&canon);
    let within = |ids: &[u64]| spaces::written_marks_within(&canon, &ids.iter().copied().collect());
    let pick = |ids: &[u64]| -> std::collections::HashMap<u64, u64> {
        ids.iter().map(|i| (*i, all[i])).collect()
    };
    assert_eq!(within(&[]), pick(&[]));
    assert_eq!(within(&[13, 41]), pick(&[13, 41]));
    // a message takes its thread along, a channel or task everything in it
    assert_eq!(within(&[11]), pick(&[11, 12]));
    assert_eq!(within(&[10]), pick(&[11, 12, 13]));
    assert_eq!(within(&[30, 20]), pick(&[31, 21]));
    assert_eq!(within(&[32, 99]), pick(&[]));
    let ids: Vec<u64> = all.keys().copied().collect();
    let mut want: Vec<u64> = spaces::written_ids(&canon).into_iter().collect();
    want.sort();
    let mut ids = ids;
    ids.sort();
    assert_eq!(ids, want);
}

#[test]
fn only_changes_to_what_hiding_goes_by_need_the_trial_merge() {
    let canon = json!({
        "spaces": [
            {"id": 1, "name": "Team", "lists": [{"id": 2, "name": "L"}]},
            {"id": 3, "name": "Mine", "private_owner": 9, "lists": []}
        ],
        "docs": [{"id": 5, "title": "Doc", "body": "a", "private": false, "owner": 7, "parent": null}],
        "tasks": [{"id": 6, "name": "T", "list_id": 2}],
        "channels": [{"id": 8, "kind": "Channel", "members": []}]
    });
    let team: std::collections::HashSet<u64> = wb_sync::fingerprints(&canon).into_keys().collect();
    let may = |data: Value| spaces::may_hide(&canon, &data, &|i| team.contains(&i));
    // typing in a doc, renaming a space or task: no
    assert!(!may(
        json!({"docs": [{"id": 5, "title": "Doc", "body": "ab", "owner": 7}]})
    ));
    assert!(!may(
        json!({"spaces": [{"id": 1, "name": "Renamed", "lists": [{"id": 2, "name": "L"}]}]})
    ));
    assert!(!may(
        json!({"spaces": [{"id": 1, "name": "Team"}], "tasks": [{"id": 6, "name": "T2", "list_id": 2}]})
    ));
    // a new list in a space, a new private doc: nothing the team has
    assert!(!may(
        json!({"spaces": [{"id": 1, "lists": [{"id": 2}, {"id": 40}]}]})
    ));
    assert!(!may(
        json!({"docs": [{"id": 41, "private": true, "owner": 9}]})
    ));
    // what hiding goes by: yes
    assert!(may(
        json!({"docs": [{"id": 5, "private": true, "owner": 7}]})
    ));
    assert!(may(json!({"docs": [{"id": 5, "owner": 7, "parent": 41}]})));
    assert!(may(json!({"spaces": [{"id": 1, "private_owner": 9}]})));
    assert!(
        may(json!({"spaces": [{"id": 3, "private_owner": 9, "lists": [{"id": 2}]}]})),
        "a team list moved into a Personal space"
    );
    assert!(
        may(json!({"spaces": [{"id": 50, "private_owner": 9, "lists": [{"id": 2}]}]})),
        "into a new one"
    );
    assert!(may(
        json!({"docs": [], "tasks": [{"id": 6, "list_id": 99}]})
    ));
    assert!(may(
        json!({"docs": [], "channels": [{"id": 8, "kind": "Channel", "private": true, "members": [9]}]})
    ));
}

#[test]
fn a_posted_message_merges_as_if_the_whole_copy_came_with_it() {
    let mut canon = json!({
        "workspace": "Team",
        "members": [{"id": 1, "name": "Ann"}],
        "channels": [
            {"id": 10, "kind": "Channel", "name": "general", "topic": "", "members": [], "messages": [
                {"id": 11, "author": 1, "text": "hi", "ts": 5, "replies": [{"id": 12, "author": 1, "text": "yo", "ts": 6}]},
                {"id": 13, "author": 1, "text": "no thread yet", "ts": 7}
            ]},
            {"id": 20, "kind": "Channel", "name": "other", "members": [], "messages": [{"id": 21, "text": "x"}]}
        ],
        "tasks": [{"id": 30, "name": "T"}],
        "extra": {"sync": {}}
    });
    let mut meta = wb_sync::json::meta_of(&canon);
    wb_sync::stamp(&canon, &mut meta, 1_000);
    wb_sync::touch_fields(&mut meta, 10, &["topic"], 2_000);
    wb_sync::json::set_meta(&mut canon, &meta);
    wb_sync::make_shareable(&mut canon);
    let now = 1_795_000_000;
    for parent in [None, Some(11), Some(13)] {
        let w = schedule::Waiting {
            member: 1,
            item: wb_net::ScheduledMsg {
                id: 99,
                channel: 10,
                parent,
                text: "later".into(),
                at: now,
                mentions: vec![3],
            },
        };
        let part = schedule::with_message(&canon, &w, now).unwrap();
        assert!(
            !part.to_string().contains("\"other\""),
            "only its conversation: {part}"
        );
        let stamp = part["extra"]["sync"]["stamps"]["99"].as_i64().unwrap();
        // what posting it used to merge: the whole copy with it added
        let mut whole = canon.clone();
        let msg = part["channels"][0]["messages"][0].clone();
        let list = &mut whole["channels"][0]["messages"];
        match parent {
            None => list.as_array_mut().unwrap().push(msg),
            Some(p) => {
                let at = list
                    .as_array()
                    .unwrap()
                    .iter()
                    .position(|m| m["id"] == p)
                    .unwrap();
                let reply = msg["replies"].as_array().unwrap().last().unwrap().clone();
                if !list[at]["replies"].is_array() {
                    list[at]["replies"] = json!([]);
                }
                list[at]["replies"].as_array_mut().unwrap().push(reply);
            }
        }
        let mut m = wb_sync::json::meta_of(&whole);
        m.stamps.insert(99, stamp);
        wb_sync::json::set_meta(&mut whole, &m);
        let (mut a, mut b) = (canon.clone(), canon.clone());
        assert!(wb_sync::merge(&mut a, &[whole]));
        assert!(wb_sync::merge(&mut b, &[part]));
        wb_sync::make_shareable(&mut a);
        wb_sync::make_shareable(&mut b);
        assert_eq!(a, b, "parent {parent:?}");
        assert!(b.to_string().contains("later"));
        // posted twice: nothing the second time
        assert!(schedule::with_message(&b, &w, now).is_none());
    }
}

/// A scheduled thread reply whose thread was deleted before its time goes
/// to the conversation as a normal message, as the apps send it then; one
/// whose conversation is gone is still dropped.
#[test]
fn a_scheduled_reply_whose_thread_is_gone_goes_to_the_conversation() {
    let home = std::env::temp_dir().join(format!("wb-lostthread-{:x}", wb_sync::random_u64()));
    std::fs::create_dir_all(&home).unwrap();
    let mut canon = hook_workspace();
    canon["channels"][0]["messages"] = json!([{"id": 50, "author": 1, "text": "kept", "ts": 5}]);
    let mut saved = Saved::default();
    saved.roles.insert(1, Role::Owner);
    let at = now_ms() / 1000 - 1;
    for (id, channel, parent) in [
        (901, 10, Some(40)),
        (902, 10, Some(50)),
        (903, 77, Some(40)),
    ] {
        saved.scheduled.push(schedule::Waiting {
            member: 1,
            item: wb_net::ScheduledMsg {
                id,
                channel,
                parent,
                text: format!("later {id}"),
                at,
                mentions: vec![],
            },
        });
    }
    let hub = Arc::new(test_hub(&home, Some(canon), saved));
    hub.post_due();
    let g = hub.state();
    assert!(g.saved.scheduled.is_empty());
    let c = g.canon.as_deref().unwrap();
    let general = &c["channels"][0]["messages"];
    let top: Vec<u64> = general
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|m| m["id"].as_u64())
        .collect();
    assert_eq!(top, [50, 901], "{general}");
    assert_eq!(general[1]["text"], "later 901");
    assert_eq!(
        general[0]["replies"][0]["id"], 902,
        "a live thread still gets its reply"
    );
    assert!(!c.to_string().contains("later 903"));
    drop(g);
    let _ = std::fs::remove_dir_all(home);
}

/// What changed after a revision can be told for the revisions kept, not
/// for older ones, and not across one that went whole (a restore).
#[test]
fn catching_up_reaches_back_only_as_far_as_the_kept_revisions() {
    let changes = |id: u64| {
        let mut s = wb_sync::Summary::of(&json!({}));
        wb_sync::delta_advance(&mut s, &json!({"tasks": [{"id": id}]})).1
    };
    let mut c = Catchup {
        from: Some(10),
        ..Default::default()
    };
    // nothing yet: up to date at 10, nothing known before
    assert!(c.since(10, 10).is_some_and(|ch| ch.is_empty()));
    assert!(c.since(9, 10).is_none());
    for rev in 11..=13 {
        c.note(rev, Some(changes(rev)));
    }
    assert_eq!(c.since(10, 13).unwrap().len(), 3);
    assert_eq!(c.since(12, 13).unwrap().len(), 1);
    assert!(c.since(13, 13).unwrap().is_empty());
    // a revision the server never had
    assert!(c.since(14, 13).is_none());
    // a restore: nothing from before it
    c.note(14, None);
    assert!(c.since(13, 14).is_none());
    assert!(c.since(14, 14).unwrap().is_empty());
    // only so many are kept: the oldest go
    for rev in 15..15 + CATCHUP_REVS as u64 + 2 {
        c.note(rev, Some(changes(rev)));
    }
    let newest = 14 + CATCHUP_REVS as u64 + 2;
    assert!(c.since(14, newest).is_none());
    assert!(c.since(16, newest).is_some());
    assert_eq!(c.revs.len(), CATCHUP_REVS);
}

/// A message to an app that stopped reading (a phone asleep with its
/// connection open) is given up after its time, so the connection ends
/// instead of holding on for as long as the network keeps it; one that is
/// read goes.
#[test]
fn a_message_nobody_reads_is_given_up_after_its_time() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let big = "x".repeat(4 << 20);
        // nobody reads the other end
        let (a, _b) = tokio::io::duplex(64 << 10);
        let mut socket = WebSocketStream::from_raw_socket(a, WsRole::Server, None).await;
        let t = std::time::Instant::now();
        assert!(!send_within(&mut socket, &big, Duration::from_millis(300)).await);
        assert!(t.elapsed() < Duration::from_secs(10));
        // the app reads
        let (a, b) = tokio::io::duplex(64 << 10);
        let mut socket = WebSocketStream::from_raw_socket(a, WsRole::Server, None).await;
        let reader = tokio::spawn(async move {
            let mut app = WebSocketStream::from_raw_socket(b, WsRole::Client, None).await;
            match app.next().await {
                Some(Ok(Message::Text(t))) => t.len(),
                _ => 0,
            }
        });
        assert!(send_within(&mut socket, &big, Duration::from_secs(30)).await);
        assert_eq!(reader.await.unwrap(), big.len());
    });
    // a minute, and more for a big message
    assert_eq!(send_wait(1_000), Duration::from_secs(60));
    assert_eq!(send_wait(20 << 20), Duration::from_secs(60 + 320));
}

/// Welcomes of one revision write the copy once for everyone who sees the
/// same, each with what is hidden from them, and a change makes it again.
#[test]
fn welcomes_write_the_copy_once_for_each_view_until_it_changes() {
    let home = crate::testing::temp_home("snapshots");
    let canon = json!({
        "workspace": "Team",
        "members": [{"id": 1}, {"id": 2}, {"id": 3}],
        "channels": [
            {"id": 10, "kind": "Channel", "name": "general", "members": [], "messages": [{"id": 12, "text": "hi"}]},
            {"id": 11, "kind": "Channel", "name": "secret", "private": true, "members": [1, 2], "messages": [{"id": 13, "text": "psst"}]}
        ],
        "extra": {"sync": {}}
    });
    let mut saved = Saved::default();
    saved.roles.insert(1, Role::Owner);
    let hub = test_hub(&home, Some(canon.clone()), saved);
    let a = hub.snapshot(&canon, 5, &[]);
    assert!(Arc::ptr_eq(&a.0, &hub.snapshot(&canon, 5, &[]).0));
    let c = hub.snapshot(&canon, 5, &[11]);
    assert!(Arc::ptr_eq(&c.0, &hub.snapshot(&canon, 5, &[11]).0));
    assert_eq!(*c.1, vec![11, 13]);
    assert!(a.0.get().contains("psst") && !c.0.get().contains("psst"));
    let snapshot_of = |text: &str| match Msg::parse(text) {
        Some(Msg::Welcome {
            snapshot, hidden, ..
        }) => (snapshot.unwrap(), hidden),
        Some(Msg::Update { data, hidden, .. }) => (data, hidden),
        other => panic!("{other:?}"),
    };
    // member 3 isn't in the private channel, member 2 is
    let (copy, hidden) = snapshot_of(&hub.welcome(1, 3, Role::Member, None).0);
    assert_eq!(hidden, vec![11]);
    assert_eq!(copy["channels"].as_array().unwrap().len(), 1);
    let (copy, hidden) = snapshot_of(&hub.latest(2).unwrap().0);
    assert!(hidden.is_empty());
    assert_eq!(copy["channels"].as_array().unwrap().len(), 2);
    // a change: the next welcome has it
    {
        let mut g = hub.state();
        Arc::make_mut(g.canon.as_mut().unwrap())["workspace"] = json!("Renamed");
        hub.broadcast_canon(&mut g, false);
    }
    for text in [
        hub.welcome(1, 3, Role::Member, None).0,
        hub.latest(3).unwrap().0,
    ] {
        let (copy, hidden) = snapshot_of(&text);
        assert_eq!(copy["workspace"], "Renamed");
        assert_eq!(hidden, vec![11]);
    }
    let _ = std::fs::remove_dir_all(&home);
}

/// The size check for someone's reading state counts what writing it
/// would take, exactly.
#[test]
fn reading_state_size_is_counted_like_writing_it() {
    for v in [
        json!({}),
        json!({"read": {"10": 5, "11": "x\"y"}, "ai_chats": [1, 2.5, null, true]}),
        json!({"long": "ü".repeat(5000)}),
    ] {
        let n = serde_json::to_string(&v).unwrap().len();
        assert!(mine::json_fits(&v, n));
        assert!(!mine::json_fits(&v, n - 1));
    }
}

/// p50, p99 and the longest of `times`, in milliseconds.
pub(crate) fn perf_spread(times: &mut [Duration]) -> String {
    times.sort();
    let at = |q: f64| times[((times.len() - 1) as f64 * q).round() as usize];
    let ms = |d: Duration| d.as_secs_f64() * 1000.0;
    format!(
        "p50 {:.2}ms p99 {:.2}ms max {:.2}ms",
        ms(at(0.5)),
        ms(at(0.99)),
        ms(at(1.0))
    )
}

/// How long a push renaming one task takes in a big workspace (5 000
/// tasks, 20 channels of 2 000 messages), and how long everything else
/// waits for the workspace's lock meanwhile: with nobody listening, with
/// a connection that reads every update (and makes its message), and with
/// one more that never reads (a stalled phone). Timing only, run by hand:
/// `cargo test -p workboard-server --release perf_ -- --ignored --nocapture`.
#[test]
#[ignore]
fn perf_push_into_a_big_workspace() {
    let n = 200;
    let t = std::time::Instant::now();
    let canon = crate::testing::perf_workspace(5_000, 20, 2_000);
    eprintln!(
        "PERF push setup: workspace {} MB in {:.1}s",
        canon.to_string().len() >> 20,
        t.elapsed().as_secs_f64()
    );
    let task = canon["tasks"][0].clone();
    let id = task["id"].as_u64().unwrap();
    for case in ["alone", "reader", "reader+stalled"] {
        let home = crate::testing::temp_home("perf-push");
        let mut saved = Saved::default();
        saved.roles.insert(1, Role::Owner);
        let hub = Arc::new(test_hub(&home, Some(canon.clone()), saved));
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        // a connection's work for each update: its member's message
        let reader = (case != "alone").then(|| {
            let mut rx = hub.updates.subscribe();
            std::thread::spawn(move || {
                while let Ok(c) = rx.blocking_recv() {
                    for member in [1, 2, 5] {
                        let _ = c.delta_for(member, &[]);
                    }
                }
            })
        });
        let _stalled = (case == "reader+stalled").then(|| hub.updates.subscribe());
        // someone else taking the lock all along (typing, files, welcome)
        let prober = {
            let (hub, stop) = (hub.clone(), stop.clone());
            std::thread::spawn(move || {
                let mut waits = vec![];
                while !stop.load(Ordering::Relaxed) {
                    let t = std::time::Instant::now();
                    drop(hub.state());
                    waits.push(t.elapsed());
                    std::thread::sleep(Duration::from_millis(1));
                }
                waits
            })
        };
        let rename = |i: usize| {
            let stamp = 1_795_000_000_000 + i as i64;
            let mut t = task.clone();
            t["name"] = json!(format!("perf {i}"));
            let mut meta = wb_sync::SyncMeta {
                v: wb_sync::META_V,
                ..Default::default()
            };
            meta.stamps.insert(id, stamp);
            meta.fields
                .entry(id)
                .or_default()
                .insert("name".into(), stamp);
            json!({"tasks": [t], "extra": {"sync": meta}})
        };
        // the first one makes the summary deltas are made from
        hub.push(1, "dev", rename(0));
        let mut times = vec![];
        for i in 1..=n {
            let part = rename(i);
            let t = std::time::Instant::now();
            hub.push(1, "dev", part);
            times.push(t.elapsed());
        }
        stop.store(true, Ordering::Relaxed);
        let mut waits = prober.join().unwrap();
        let name = hub.state().canon.as_ref().unwrap()["tasks"][0]["name"].clone();
        assert_eq!(name, json!(format!("perf {n}")));
        eprintln!(
            "PERF push {case}: {n} pushes {}; lock wait {}",
            perf_spread(&mut times),
            perf_spread(&mut waits)
        );
        drop(_stalled);
        drop(hub);
        if let Some(r) = reader {
            r.join().unwrap();
        }
        let _ = std::fs::remove_dir_all(&home);
    }
}

/// How long the minute's backup check takes in a big workspace once this
/// hour's and day's backups are written and the copy changed since.
/// Timing only, run by hand:
/// `cargo test -p workboard-server --release perf_ -- --ignored --nocapture`.
#[test]
#[ignore]
fn perf_backup_check_in_a_big_workspace() {
    let canon = crate::testing::perf_workspace(5_000, 20, 2_000);
    let home = crate::testing::temp_home("perf-backup");
    let hub = test_hub(&home, Some(canon), Saved::default());
    hub.backup_now();
    let mut times = vec![];
    for _ in 0..10 {
        hub.state().saved.rev += 1;
        let t = std::time::Instant::now();
        hub.backup_now();
        times.push(t.elapsed());
    }
    eprintln!(
        "PERF backup check with this hour's backup there: {}",
        perf_spread(&mut times)
    );
    let _ = std::fs::remove_dir_all(&home);
}

/// How long a push that changes nothing takes in a big workspace (the
/// same rename sent again, as an app does when it sends what the server
/// already has), while a connection still holds the team's copy, as one
/// does until the next update. Timing only, run by hand:
/// `cargo test -p workboard-server --release perf_ -- --ignored --nocapture`.
#[test]
#[ignore]
fn perf_push_that_changes_nothing() {
    let n = 50;
    let canon = crate::testing::perf_workspace(5_000, 20, 2_000);
    let task = canon["tasks"][0].clone();
    let id = task["id"].as_u64().unwrap();
    let home = crate::testing::temp_home("perf-noop-push");
    let mut saved = Saved::default();
    saved.roles.insert(1, Role::Owner);
    let hub = Arc::new(test_hub(&home, Some(canon), saved));
    let stamp = 1_795_000_000_000;
    let mut t = task.clone();
    t["name"] = json!("perf again");
    let mut meta = wb_sync::SyncMeta {
        v: wb_sync::META_V,
        ..Default::default()
    };
    meta.stamps.insert(id, stamp);
    meta.fields
        .entry(id)
        .or_default()
        .insert("name".into(), stamp);
    let part = json!({"tasks": [t], "extra": {"sync": meta}});
    hub.push(1, "dev", part.clone());
    let rev = hub.state().saved.rev;
    let mut times = vec![];
    for _ in 0..n {
        // a connection holding this revision of the team's copy
        let held = hub.state().canon.clone();
        let p = part.clone();
        let t = std::time::Instant::now();
        hub.push(1, "dev", p);
        times.push(t.elapsed());
        drop(held);
    }
    assert_eq!(hub.state().saved.rev, rev, "nothing new to send");
    eprintln!(
        "PERF push that changes nothing, copy held: {n} pushes {}",
        perf_spread(&mut times)
    );
    let _ = std::fs::remove_dir_all(&home);
}

/// The processor time this thread has used: what the timing tests measure
/// when the machine is busy with other work (wall time then mostly says
/// how busy it is). Wall time where it can't be read.
pub(crate) fn thread_time() -> Duration {
    #[cfg(target_os = "macos")]
    {
        extern "C" {
            fn clock_gettime(clock: i32, tp: *mut [i64; 2]) -> i32;
        }
        // CLOCK_THREAD_CPUTIME_ID
        let mut tp = [0i64; 2];
        if unsafe { clock_gettime(16, &mut tp) } == 0 {
            return Duration::new(tp[0] as u64, tp[1] as u32);
        }
    }
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed()
}

/// Pushes `parts` one after another as `member` into a hub holding `canon`
/// (members 1 the owner, the rest plain members), with a connection that
/// reads every update (`reader`) and one that never reads (`stalled`), and
/// someone else taking the workspace's lock all along. The spread of the
/// pushes and of the waits for the lock.
fn perf_pushes(
    canon: &Value,
    member: u64,
    parts: Vec<Value>,
    reader: bool,
    stalled: bool,
) -> (String, String) {
    let home = crate::testing::temp_home("perf-pushes");
    let mut saved = Saved::default();
    saved.roles.insert(1, Role::Owner);
    for m in 2..=30 {
        saved.roles.insert(m, Role::Member);
    }
    let hub = Arc::new(test_hub(&home, Some(canon.clone()), saved));
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let reader = reader.then(|| {
        let mut rx = hub.updates.subscribe();
        std::thread::spawn(move || {
            while let Ok(c) = rx.blocking_recv() {
                for member in [1, 2, 5] {
                    let _ = c.delta_for(member, &[]);
                }
            }
        })
    });
    let stalled = stalled.then(|| hub.updates.subscribe());
    let prober = {
        let (hub, stop) = (hub.clone(), stop.clone());
        std::thread::spawn(move || {
            let mut waits = vec![];
            while !stop.load(Ordering::Relaxed) {
                let t = std::time::Instant::now();
                drop(hub.state());
                waits.push(t.elapsed());
                std::thread::sleep(Duration::from_millis(1));
            }
            waits
        })
    };
    let mut parts = parts.into_iter();
    // the first one makes the summary deltas are made from
    hub.push(member, "dev", parts.next().unwrap());
    let mut times = vec![];
    let mut cpu = vec![];
    for part in parts {
        let (t, c) = (std::time::Instant::now(), thread_time());
        hub.push(member, "dev", part);
        times.push(t.elapsed());
        cpu.push(thread_time() - c);
    }
    stop.store(true, Ordering::Relaxed);
    let mut waits = prober.join().unwrap();
    drop(stalled);
    drop(hub);
    if let Some(r) = reader {
        r.join().unwrap();
    }
    let _ = std::fs::remove_dir_all(&home);
    (
        format!(
            "{} (cpu {})",
            perf_spread(&mut times),
            perf_spread(&mut cpu)
        ),
        perf_spread(&mut waits),
    )
}

/// Pushes into a workspace the size of a busy team's after a year: 30
/// people, 5 000 tasks, 25 channels of 2 000 messages (50 000 messages),
/// from the owner and from a plain member (whose copies the server checks
/// item by item, spaces.rs), renaming a task or sending a message into a
/// big channel. Timing only, run by hand:
/// `cargo test -p workboard-server --release perf_ -- --ignored --nocapture`.
#[test]
#[ignore]
fn perf_pushes_into_a_team_workspace() {
    let n = 100;
    let canon = crate::testing::perf_workspace_with(30, 5_000, 25, 2_000);
    eprintln!("PERF team workspace: {} MB", canon.to_string().len() >> 20);
    let task = canon["tasks"][0].clone();
    let tid = task["id"].as_u64().unwrap();
    let rename = |i: usize| {
        let stamp = 1_795_000_000_000 + i as i64;
        let mut t = task.clone();
        t["name"] = json!(format!("perf {i}"));
        let mut meta = wb_sync::SyncMeta {
            v: wb_sync::META_V,
            ..Default::default()
        };
        meta.stamps.insert(tid, stamp);
        meta.fields
            .entry(tid)
            .or_default()
            .insert("name".into(), stamp);
        json!({"tasks": [t], "extra": {"sync": meta}})
    };
    let mut channel = canon["channels"][0].clone();
    channel["messages"] = json!([]);
    let message = |member: u64, i: usize| {
        let stamp = 1_795_000_000_000 + i as i64;
        let id = 90_000_000 + i as u64;
        let mut ch = channel.clone();
        ch["messages"] = json!([{
            "id": id,
            "author": member,
            "text": format!("new message {i}"),
            "ts": 1_795_000_000 + i as i64,
        }]);
        let mut meta = wb_sync::SyncMeta {
            v: wb_sync::META_V,
            ..Default::default()
        };
        meta.stamps.insert(id, stamp);
        json!({"channels": [ch], "extra": {"sync": meta}})
    };
    for (who, name) in [(1u64, "owner"), (5, "member")] {
        for (what, parts) in [
            ("rename", (0..=n).map(rename).collect::<Vec<_>>()),
            (
                "message",
                (0..=n).map(|i| message(who, i)).collect::<Vec<_>>(),
            ),
        ] {
            for (case, reader, stalled) in [("alone", false, false), ("reader+stalled", true, true)]
            {
                let (pushes, waits) = perf_pushes(&canon, who, parts.clone(), reader, stalled);
                eprintln!("PERF {name} {what} {case}: {n} pushes {pushes}; lock wait {waits}");
            }
        }
    }
}

/// The processor time each step of a push takes in a team workspace (30
/// people, 50 000 messages), on its own, to see where a push's time goes.
/// Timing only, run by hand:
/// `cargo test -p workboard-server --release perf_ -- --ignored --nocapture`.
#[test]
#[ignore]
fn perf_push_steps() {
    let canon = crate::testing::perf_workspace_with(30, 5_000, 25, 2_000);
    let task = canon["tasks"][0].clone();
    let id = task["id"].as_u64().unwrap();
    let rename = |i: usize| {
        let stamp = 1_795_000_000_000 + i as i64;
        let mut t = task.clone();
        t["name"] = json!(format!("perf {i}"));
        let mut meta = wb_sync::SyncMeta {
            v: wb_sync::META_V,
            ..Default::default()
        };
        meta.stamps.insert(id, stamp);
        meta.fields
            .entry(id)
            .or_default()
            .insert("name".into(), stamp);
        json!({"tasks": [t], "extra": {"sync": meta}})
    };
    let mut c = canon.clone();
    let step = |name: &str, f: &mut dyn FnMut()| {
        let mut times = vec![];
        for _ in 0..20 {
            let t = thread_time();
            f();
            times.push(thread_time() - t);
        }
        eprintln!("PERF step {name}: cpu {}", perf_spread(&mut times));
    };
    let mut saved = Saved::default();
    saved.roles.insert(1, Role::Owner);
    let mut i = 0;
    step("copy the workspace", &mut || {
        std::hint::black_box(c.clone());
    });
    step("check an owner's copy", &mut || {
        let mut d = rename(1);
        std::hint::black_box(guard_push(&c, &mut d, 1, &GuardBy::of(&saved, 1, false)));
    });
    step("check a member's copy", &mut || {
        let mut d = rename(1);
        std::hint::black_box(guard_push(&c, &mut d, 5, &GuardBy::of(&saved, 5, false)));
    });
    step("merge", &mut || {
        i += 1;
        std::hint::black_box(wb_sync::merge_unhashed_noting(&mut c, &[rename(i)]));
    });
    step("summary of the workspace", &mut || {
        std::hint::black_box(wb_sync::Summary::of(&c));
    });
    step("write the workspace out", &mut || {
        std::hint::black_box(serde_json::to_string(&c).unwrap());
    });
}

#[test]
fn fingerprints_of_some_items_are_theirs_in_the_whole_copy() {
    let canon = crate::testing::sample_workspace(5, 20, 3, 10);
    let all = wb_sync::fingerprints(&canon);
    let mut met = std::collections::BTreeSet::new();
    let some = wb_sync::fingerprints_where(&canon, &mut |id| {
        met.insert(id);
        id % 3 == 0
    });
    // every item is asked about, and only the picked ones come back, each
    // as the whole copy's fingerprints have it
    assert!(met.iter().eq(all.keys()));
    let picked: BTreeMap<u64, u64> = all.into_iter().filter(|(id, _)| id % 3 == 0).collect();
    assert!(!picked.is_empty());
    assert_eq!(some, picked);
}

#[test]
fn a_hidden_conversation_in_a_members_copy_goes_back_to_the_teams() {
    let canon = json!({
        "members": [{"id": 1, "name": "A"}, {"id": 5, "name": "E"}],
        "channels": [
            {"id": 10, "name": "open", "kind": "Channel", "members": [],
             "messages": [{"id": 11, "author": 1, "text": "hi", "ts": 1}]},
            {"id": 20, "name": "secret", "kind": "Channel", "private": true, "members": [1],
             "messages": [{"id": 21, "author": 1, "text": "plan", "ts": 1,
                           "replies": [{"id": 22, "author": 1, "text": "yes", "ts": 2}]}]}
        ],
        "extra": {"sync": {"stamps": {"10": 1, "11": 1, "20": 1, "21": 1, "22": 1}}}
    });
    // member 5 isn't in the private channel, but their copy has it changed
    let mut data = json!({
        "channels": [
            {"id": 10, "name": "open", "kind": "Channel", "members": [],
             "messages": [{"id": 12, "author": 5, "text": "new", "ts": 3}]},
            {"id": 20, "name": "mine now", "kind": "Channel", "private": true, "members": [1, 5],
             "messages": []}
        ],
        "extra": {"sync": {"stamps": {"10": 1, "12": 3, "20": 9, "21": 9, "22": 9, "007": 9}}}
    });
    swap_hidden(&canon, &mut data, 5, Role::Member);
    // the private channel is the team's again, with all its messages
    assert_eq!(data["channels"][1], canon["channels"][1]);
    // and none of their stamps for it or what is in it count
    assert_eq!(
        data["extra"]["sync"]["stamps"],
        json!({"10": 1, "12": 3, "007": 9})
    );
    // the rest of their copy is theirs
    assert_eq!(data["channels"][0]["messages"][0]["id"], json!(12));
}

/// A hub for `home` as the real server opens one when it starts.
fn open_hub(home: &Path) -> Arc<Hub> {
    let (_stop, stop) = watch::channel(false);
    Arc::new(
        Hub::open(
            home.to_path_buf(),
            home.to_path_buf(),
            None,
            &Options::default(),
            None,
            stop,
            Arc::new(crate::ws::Everyone::default()),
        )
        .unwrap(),
    )
}

#[test]
fn a_restarted_server_goes_on_from_the_copy_it_wrote() {
    let home = crate::testing::temp_home("resume");
    let canon = json!({
        "workspace": "Team",
        "members": [{"id": 1, "name": "Ann"}, {"id": 2, "name": "Bo"}],
        "channels": [
            {"id": 10, "name": "general", "kind": "Channel", "members": [],
             "messages": [{"id": 11, "author": 1, "text": "hi", "ts": 1}]},
            {"id": 30, "name": "plans", "kind": "Channel", "private": true, "members": [1], "creator": 1,
             "messages": [{"id": 31, "author": 1, "text": "private plans", "ts": 1}]}
        ],
        "extra": {"sync": {"stamps": {"1": 1, "2": 1, "10": 1, "11": 1, "30": 1, "31": 1}}}
    });
    let mut saved = Saved::default();
    saved.rev = 5;
    saved.roles.insert(1, Role::Owner);
    for (dev, member) in [("ann-mac", 1), ("bo-mac", 2)] {
        saved.devices.insert(
            dev.into(),
            Device {
                tag: member as u16,
                member,
                token: hash_token(dev),
                created: 0,
            },
        );
    }
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(home.join(WORKSPACE_FILE), canon.to_string()).unwrap();
    std::fs::write(
        home.join(STATE_FILE),
        serde_json::to_string(&saved).unwrap(),
    )
    .unwrap();

    // the first run starts a run of its own, and says the copy on disk is
    // its revision 5
    let first = open_hub(&home);
    let epoch = first.epoch;
    drop(first);
    // started again on that copy: the same run goes on, and Bo's app that
    // had revision 5 (without the private channel) can catch up from it
    let hub = open_hub(&home);
    assert_eq!(hub.epoch, epoch);
    let was = hub
        .seen_at("bo-mac", 2, 5)
        .expect("Bo's copy of revision 5");
    assert_eq!(*was, vec![30, 31]);
    assert!(hub.seen_at("bo-mac", 2, 4).is_none());
    assert_eq!(*hub.seen_at("ann-mac", 1, 5).unwrap(), Vec::<u64>::new());
    // Ann opens the private channel to Bo
    let mut meta = wb_sync::SyncMeta {
        v: wb_sync::META_V,
        ..Default::default()
    };
    meta.stamps.insert(30, 2_000_000_000_000);
    hub.push(
        1,
        "ann-mac",
        json!({"channels": [{"id": 30, "name": "plans", "kind": "Channel", "private": true, "members": [1, 2], "creator": 1}],
               "extra": {"sync": meta}}),
    );
    assert_eq!(hub.state().saved.rev, 6);
    // Bo's app comes back with revision 5: only what changed, and the
    // channel opened to Bo whole, with what was said in it before
    let (text, gone, rev) = hub
        .catch_up(2, 2, Role::Member, None, 5, &was)
        .expect("caught up from revision 5");
    assert_eq!((rev, gone), (6, vec![]));
    let w: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(w["epoch"], json!(epoch));
    assert_eq!(w["since"], json!(5));
    assert!(w.get("snapshot").is_none_or(|s| s.is_null()), "{w}");
    let chans = w["part"]["channels"].as_array().unwrap();
    assert_eq!(chans.len(), 1, "{w}");
    assert_eq!(chans[0]["messages"][0]["text"], json!("private plans"));
    drop(hub);

    // a copy that isn't the one written (put back from a backup while the
    // server was off): a new run, which no app can catch up from
    let bytes = std::fs::read_to_string(home.join(WORKSPACE_FILE)).unwrap();
    let hub = open_hub(&home);
    let epoch = hub.epoch;
    drop(hub);
    let v: Value = serde_json::from_str(&bytes).unwrap();
    std::fs::write(
        home.join(WORKSPACE_FILE),
        serde_json::to_string_pretty(&v).unwrap(),
    )
    .unwrap();
    let hub = open_hub(&home);
    assert_ne!(hub.epoch, epoch);
    assert!(hub.seen_at("bo-mac", 2, hub.state().saved.rev).is_none());
    let epoch = hub.epoch;
    drop(hub);
    // nor when server.json says another revision than the copy is of
    let mut s: Saved =
        serde_json::from_str(&std::fs::read_to_string(home.join(STATE_FILE)).unwrap()).unwrap();
    s.rev += 1;
    std::fs::write(home.join(STATE_FILE), serde_json::to_string(&s).unwrap()).unwrap();
    let hub = open_hub(&home);
    assert_ne!(hub.epoch, epoch);
    drop(hub);
    let _ = std::fs::remove_dir_all(&home);
}

/// A run that ends without saving (a panic, a power cut) after it gave out
/// revisions past the saved one: the next run numbers its revisions again
/// from the saved copy, with other contents, so it must be a new run, or an
/// app that had the lost revisions would be caught up from the wrong copy.
#[test]
fn a_server_that_stopped_without_saving_starts_a_new_run() {
    let home = crate::testing::temp_home("resume-unclean");
    let canon = json!({
        "workspace": "Team",
        "members": [{"id": 1, "name": "Ann"}, {"id": 2, "name": "Bo"}],
        "channels": [
            {"id": 10, "name": "general", "kind": "Channel", "members": [],
             "messages": [{"id": 11, "author": 1, "text": "hi", "ts": 1}]}
        ],
        "extra": {"sync": {"stamps": {"1": 1, "2": 1, "10": 1, "11": 1}}}
    });
    let mut saved = Saved::default();
    saved.rev = 5;
    saved.roles.insert(1, Role::Owner);
    for (dev, member) in [("ann-mac", 1), ("bo-mac", 2)] {
        saved.devices.insert(
            dev.into(),
            Device {
                tag: member as u16,
                member,
                token: hash_token(dev),
                created: 0,
            },
        );
    }
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(home.join(WORKSPACE_FILE), canon.to_string()).unwrap();
    std::fs::write(
        home.join(STATE_FILE),
        serde_json::to_string(&saved).unwrap(),
    )
    .unwrap();
    let say = |hub: &Arc<Hub>, id: u64, text: &str| {
        let mut meta = wb_sync::SyncMeta {
            v: wb_sync::META_V,
            ..Default::default()
        };
        meta.stamps.insert(id, 2_000_000_000_000 + id as i64);
        hub.push(
            1,
            "ann-mac",
            json!({"channels": [{"id": 10, "name": "general", "kind": "Channel", "members": [],
                    "messages": [{"id": id, "author": 1, "text": text, "ts": 2}]}],
                   "extra": {"sync": meta}}),
        )
    };

    let hub = open_hub(&home);
    let epoch = hub.epoch;
    assert!(home.join(RESUME_FILE).exists());
    // revision 6 goes out (Bo's app takes it); resume.json goes first
    say(&hub, 12, "lost");
    assert_eq!(hub.state().saved.rev, 6);
    assert!(!home.join(RESUME_FILE).exists());
    // and the run ends without saving it
    drop(hub);
    let hub = open_hub(&home);
    assert_ne!(hub.epoch, epoch, "a run that lost revision 6 goes on");
    assert_eq!(hub.state().saved.rev, 5);
    // and no app catches up into it, not even from the saved revision
    // (its own revision 6 will be another copy than the one Bo had)
    assert!(hub.seen_at("bo-mac", 2, 6).is_none());
    assert!(hub.seen_at("bo-mac", 2, 5).is_none());
    let epoch = hub.epoch;

    // saved, then stopped: the same run goes on from the saved revision
    say(&hub, 13, "kept");
    assert!(!home.join(RESUME_FILE).exists());
    hub.flush();
    assert!(home.join(RESUME_FILE).exists());
    // the next revision takes it away again (the one after finds it gone),
    // and the next save puts it back
    say(&hub, 14, "two");
    assert!(!home.join(RESUME_FILE).exists());
    assert!(!hub.state().resume_on_disk);
    say(&hub, 15, "three");
    hub.flush();
    drop(hub);
    let hub = open_hub(&home);
    assert_eq!(hub.epoch, epoch);
    assert_eq!(hub.state().saved.rev, 8);
    assert!(hub.seen_at("bo-mac", 2, 8).is_some());
    // but not for a device that was someone else's: it had their copy
    assert!(hub.seen_at("ann-mac", 2, 8).is_none());
    assert!(hub.seen_at("ann-mac", 1, 8).is_some());
    drop(hub);
    let _ = std::fs::remove_dir_all(&home);
}

/// Pushes from several people at once, while connections hold the team's
/// copy for a moment as they make their updates: the checks and the copy
/// to merge into are made outside the workspace's lock, and redone when
/// another push got there first. Every change lands, each in a revision
/// of its own, and every update made from what the merges touched is the
/// one made from the whole copy (checked in Order::send in tests).
#[test]
fn pushes_at_once_while_the_copy_is_held_all_land() {
    let canon = crate::testing::sample_workspace(6, 40, 2, 20);
    let home = crate::testing::temp_home("pushes-at-once");
    let mut saved = Saved::default();
    saved.roles.insert(1, Role::Owner);
    let hub = Arc::new(test_hub(&home, Some(canon.clone()), saved));
    // a slow connection: holds each revision a little while
    let mut rx = hub.updates.subscribe();
    let reader = std::thread::spawn(move || {
        let mut seen = 0;
        while let Ok(c) = rx.blocking_recv() {
            let _ = c.delta_for(5, &[]);
            std::thread::sleep(Duration::from_millis(2));
            seen += 1;
        }
        seen
    });
    let rev = hub.state().saved.rev;
    let pushers: Vec<_> = [1u64, 2, 3, 5]
        .into_iter()
        .enumerate()
        .map(|(k, member)| {
            let (hub, canon) = (hub.clone(), canon.clone());
            std::thread::spawn(move || {
                for i in 0..10 {
                    let at = k * 10 + i;
                    let mut t = canon["tasks"][at].clone();
                    let id = t["id"].as_u64().unwrap();
                    t["name"] = json!(format!("renamed {at}"));
                    let stamp = 1_795_000_000_000 + at as i64;
                    let mut meta = wb_sync::SyncMeta {
                        v: wb_sync::META_V,
                        ..Default::default()
                    };
                    meta.stamps.insert(id, stamp);
                    meta.fields
                        .entry(id)
                        .or_default()
                        .insert("name".into(), stamp);
                    hub.push(
                        member,
                        "dev",
                        json!({"tasks": [t], "extra": {"sync": meta}}),
                    );
                }
            })
        })
        .collect();
    for p in pushers {
        p.join().unwrap();
    }
    let g = hub.state();
    let names: Vec<String> = g.canon.as_ref().unwrap()["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .take(40)
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect();
    let want: Vec<String> = (0..40).map(|at| format!("renamed {at}")).collect();
    assert_eq!(names, want);
    assert_eq!(g.saved.rev, rev + 40);
    drop(g);
    drop(hub);
    assert_eq!(reader.join().unwrap(), 40);
    let _ = std::fs::remove_dir_all(&home);
}

/// A push while a connection holds the team's copy merges into a copy
/// made outside the lock; one that changes nothing makes no new revision.
/// Either way the copy the connection holds stays as it was.
#[test]
fn a_push_leaves_the_copy_a_connection_holds_alone() {
    let canon = crate::testing::sample_workspace(6, 10, 2, 10);
    let home = crate::testing::temp_home("noop-push");
    let mut saved = Saved::default();
    saved.roles.insert(1, Role::Owner);
    let hub = Arc::new(test_hub(&home, Some(canon.clone()), saved));
    let mut t = canon["tasks"][0].clone();
    let id = t["id"].as_u64().unwrap();
    t["name"] = json!("once");
    let mut meta = wb_sync::SyncMeta {
        v: wb_sync::META_V,
        ..Default::default()
    };
    meta.stamps.insert(id, 1_795_000_000_000);
    meta.fields
        .entry(id)
        .or_default()
        .insert("name".into(), 1_795_000_000_000);
    let part = json!({"tasks": [t], "extra": {"sync": meta}});
    // a connection holds the team's copy: the change merges into a copy
    // made outside the lock, and the held one stays as it was
    let held = hub.state().canon.clone().unwrap();
    let before = (*held).clone();
    let aside = crate::notify::COPIED_ASIDE.load(Ordering::Relaxed);
    hub.push(5, "dev", part.clone());
    assert!(crate::notify::COPIED_ASIDE.load(Ordering::Relaxed) > aside);
    assert_eq!(*held, before);
    let rev = hub.state().saved.rev;
    let now = hub.state().canon.clone().unwrap();
    assert_eq!(now["tasks"][0]["name"], json!("once"));
    drop(held);
    // the same again changes nothing: no new revision, and the copy the
    // connection holds now stays as it was
    let after = (*now).clone();
    hub.push(5, "dev", part);
    assert_eq!(hub.state().saved.rev, rev);
    assert_eq!(*now, after);
    assert_eq!(hub.state().canon.as_deref(), Some(&after));
    let _ = std::fs::remove_dir_all(&home);
}

/// Each backup has the list of files it mentions next to it, and the
/// daily clean up reads that rather than the backup while the backup is
/// still the one listed (same size, same time of change); a list goes
/// with its backup.
#[test]
fn the_clean_up_reads_each_backups_list_of_files() {
    let home = crate::testing::temp_home("gc-lists");
    let dir = home.join(FILES_DIR);
    std::fs::create_dir_all(&dir).unwrap();
    let name = |c: char| std::iter::repeat(c).take(64).collect::<String>();
    let now = std::time::SystemTime::now();
    let day = Duration::from_secs(86_400);
    let old = now - day * (FILE_KEEP_DAYS as u32 + 100);
    let (a, b) = (name('a'), name('b'));
    for n in [&a, &b] {
        std::fs::write(dir.join(n), b"x").unwrap();
        std::fs::File::options()
            .write(true)
            .open(dir.join(n))
            .unwrap()
            .set_modified(old)
            .unwrap();
    }
    std::fs::write(dir.join(files::NAMED_FILE), "{}").unwrap();
    let with =
        |n: &str| json!({"channels": [{"messages": [{"attachments": [{"file": n}]}]}]}).to_string();
    let at = chrono::NaiveDate::from_ymd_opt(2026, 12, 1)
        .unwrap()
        .and_hms_opt(10, 0, 0)
        .unwrap();
    let written = store::backup(&home, &with(&a), at).unwrap();
    assert_eq!(written.len(), 2);
    for p in &written {
        let list = std::fs::read_to_string(p.with_extension("files")).unwrap();
        assert!(list.contains(&a), "{list}");
    }
    // the backups are changed behind the list's back, keeping their size
    // and time: the lists still count (a stays, b goes)
    for p in &written {
        let t = std::fs::metadata(p).unwrap().modified().unwrap();
        std::fs::write(p, with(&b)).unwrap();
        std::fs::File::options()
            .write(true)
            .open(p)
            .unwrap()
            .set_modified(t)
            .unwrap();
    }
    let canon = json!({"channels": []}).to_string();
    assert_eq!(collect_garbage(&home, Some(&canon), now), vec![b.clone()]);
    // a changed time: read again, and the list made anew (a goes now)
    for p in &written {
        std::fs::File::options()
            .write(true)
            .open(p)
            .unwrap()
            .set_modified(now - day)
            .unwrap();
    }
    std::fs::write(dir.join(&b), b"x").unwrap();
    let later = now + day * FILE_KEEP_DAYS as u32;
    assert_eq!(collect_garbage(&home, Some(&canon), later), vec![a.clone()]);
    for p in &written {
        let list = std::fs::read_to_string(p.with_extension("files")).unwrap();
        assert!(list.contains(&b) && !list.contains(&a), "{list}");
    }
    // a list whose backup is gone goes too
    std::fs::remove_file(&written[0]).unwrap();
    collect_garbage(&home, Some(&canon), later);
    assert!(!written[0].with_extension("files").exists());
    assert!(written[1].with_extension("files").exists());
    // old backups pruned take their lists with them
    for h in 1..=(KEEP_HOURLY as u32 + 2) {
        let at = at + chrono::Duration::hours(h as i64);
        store::backup(&home, &with(&format!("{h:064}")), at).unwrap();
    }
    let hourly = store::backup_files(&home.join(BACKUP_DIR), "hourly");
    let lists = std::fs::read_dir(home.join(BACKUP_DIR))
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("hourly-"))
        .filter(|e| e.path().extension().is_some_and(|x| x == "files"))
        .count();
    assert_eq!(hourly.len(), KEEP_HOURLY);
    assert_eq!(lists, KEEP_HOURLY);
    let _ = std::fs::remove_dir_all(&home);
}

/// Deletes older than GRAVE_DAYS are let go of by the first change after
/// the server starts, and then at most once an hour, not on every change.
#[test]
fn old_deletes_are_let_go_of_once_an_hour() {
    let canon = crate::testing::sample_workspace(3, 5, 1, 5);
    let home = crate::testing::temp_home("graves-pruned");
    let mut saved = Saved::default();
    saved.roles.insert(1, Role::Owner);
    let now = now_ms();
    let year = GRAVE_DAYS * 86_400_000;
    saved.graves.insert(1, (7, now - year - 1));
    saved.graves.insert(2, (7, now));
    saved.trashed.insert(3, (1, now - year - 1));
    let hub = Arc::new(test_hub(&home, Some(canon.clone()), saved));
    let rename = |at: usize, name: &str| {
        let mut t = canon["tasks"][at].clone();
        let id = t["id"].as_u64().unwrap();
        t["name"] = json!(name);
        let stamp = now + 1_000 + at as i64;
        let mut meta = wb_sync::SyncMeta {
            v: wb_sync::META_V,
            ..Default::default()
        };
        meta.stamps.insert(id, stamp);
        meta.fields
            .entry(id)
            .or_default()
            .insert("name".into(), stamp);
        json!({"tasks": [t], "extra": {"sync": meta}})
    };
    hub.push(1, "dev", rename(0, "first"));
    {
        let g = hub.state();
        assert_eq!(g.saved.graves.keys().copied().collect::<Vec<_>>(), vec![2]);
        assert!(g.saved.trashed.is_empty());
    }
    hub.state().saved.graves.insert(4, (7, now - year - 1));
    hub.push(1, "dev", rename(1, "second"));
    assert!(
        hub.state().saved.graves.contains_key(&4),
        "not again within the hour"
    );
    hub.state().graves_pruned -= 3_600_000;
    hub.push(1, "dev", rename(2, "third"));
    assert!(!hub.state().saved.graves.contains_key(&4));
    let _ = std::fs::remove_dir_all(&home);
}

/// What a push tells people about (new messages and replies, new
/// reactions) is worked out from the change itself: the same as gathering
/// every message id and reaction of its conversations before the merge.
#[test]
fn new_messages_and_reactions_are_told_as_before() {
    let canon = crate::testing::sample_workspace(4, 5, 3, 30);
    let stamp = 1_795_000_000_000i64;
    let meta_for = |ids: &[u64]| {
        let mut meta = wb_sync::SyncMeta {
            v: wb_sync::META_V,
            ..Default::default()
        };
        for (k, id) in ids.iter().enumerate() {
            meta.stamps.insert(*id, stamp + k as i64);
        }
        serde_json::to_value(meta).unwrap()
    };
    let ch = canon["channels"][1].clone();
    let cid = ch["id"].as_u64().unwrap();
    let last = ch["messages"][29].clone();
    let lid = last["id"].as_u64().unwrap();
    let now_s = 1_795_000_000i64;
    let msg = |id: u64, text: &str| json!({"id": id, "author": 2, "text": text, "ts": now_s});
    let one = |c: Value, ids: &[u64]| json!({"channels": [c], "extra": {"sync": meta_for(ids)}});
    let mut cases: Vec<(&str, Value)> = vec![];
    // a new message, as an app's delta has it
    let mut c = ch.clone();
    c["messages"] = json!([msg(9_000_001, "hello @Member 3 there")]);
    cases.push(("new message", one(c, &[cid, 9_000_001])));
    // a reply to the last message
    let mut c = ch.clone();
    let mut parent = last.clone();
    parent["replies"] = json!([msg(9_000_002, "a reply")]);
    c["messages"] = json!([parent]);
    cases.push(("reply", one(c, &[cid, lid, 9_000_002])));
    // a reaction on the last message
    let mut c = ch.clone();
    let mut reacted = last.clone();
    reacted["reactions"] = json!([{"emoji": "+1", "users": [2]}]);
    c["messages"] = json!([reacted]);
    cases.push(("reaction", one(c, &[cid, lid])));
    // an edit: nothing new
    let mut c = ch.clone();
    let mut edited = last.clone();
    edited["text"] = json!("edited");
    c["messages"] = json!([edited]);
    cases.push(("edit", one(c, &[cid, lid])));
    // the whole copy, with a new message in another channel
    let mut whole = canon.clone();
    whole["channels"][2]["messages"]
        .as_array_mut()
        .unwrap()
        .push(msg(9_000_003, "in a whole copy"));
    let mut meta: wb_sync::SyncMeta =
        serde_json::from_value(whole["extra"]["sync"].clone()).unwrap();
    meta.stamps.insert(9_000_003, stamp);
    whole["extra"]["sync"] = serde_json::to_value(meta).unwrap();
    cases.push(("whole copy", whole));
    for (name, data) in cases {
        let chans = push::channel_ids(&data);
        let before = push::message_ids_in(&canon, Some(&chans));
        let unseen = push::unseen_messages(&canon, &data, &chans);
        let full_scope = news::Scope {
            messages: None,
            ..news::scope_of(&data)
        };
        let scope = news::scope_of(&data);
        let keys_all = news::keys(&canon, &full_scope);
        let keys_some = news::keys(&canon, &scope);
        let mut after = canon.clone();
        wb_sync::merge_unhashed(&mut after, &[data.clone()]);
        let old = push::notes_in(&after, &before, Some(&chans), &[2], now_s);
        let new = push::notes_where(&after, &|i| unseen.contains(&i), Some(&chans), &[2], now_s);
        assert_eq!(new, old, "{name}");
        assert_eq!(
            push::new_messages_where(&after, &|i| unseen.contains(&i), Some(&chans)),
            push::new_messages(&after, &before, Some(&chans)),
            "{name}"
        );
        let manages = |m: u64| m == 1;
        let old = news::notes(&after, &keys_all, &full_scope, &[2], &manages, now_s);
        let new = news::notes(&after, &keys_some, &scope, &[2], &manages, now_s);
        assert_eq!(new, old, "{name}");
        let told = old.len() + push::notes_in(&after, &before, Some(&chans), &[2], now_s).len();
        match name {
            "edit" => assert_eq!(told, 0, "{name}"),
            _ => assert!(told > 0, "{name}"),
        }
    }
}

#[test]
fn a_recording_belongs_to_the_meeting_held_there_that_day() {
    use chrono::TimeZone;
    let m = |id: u64, ch: u64, date: &str, time: &str| json!({"id": id, "channel": ch, "date": date, "time": time});
    let ms = [
        json!({"id": 1, "date": "2026-12-26", "time": "14:00"}),
        m(2, 10, "2026-12-26", "10:00"),
        m(3, 10, "2026-12-26", "14:00"),
        m(4, 11, "2026-12-26", "14:00"),
        m(5, 10, "2026-12-27", "14:00"),
        m(6, 12, "2026-12-26", "soon"),
    ];
    let of = |ch: u64, h: u32, min: u32| {
        let at = chrono::Local
            .with_ymd_and_hms(2026, 12, 26, h, min, 0)
            .unwrap();
        notes::meeting_of(&ms, ch, at.timestamp())
    };
    assert_eq!(of(10, 14, 5), Some(3));
    assert_eq!(of(10, 13, 30), Some(3), "started early");
    assert_eq!(of(10, 10, 20), Some(2));
    assert_eq!(of(10, 18, 0), Some(3), "started late");
    assert_eq!(of(10, 8, 0), None, "long before any of them");
    assert_eq!(of(11, 14, 0), Some(4));
    assert_eq!(of(12, 9, 0), Some(6), "a time that can't be read");
    assert_eq!(of(13, 14, 0), None);
}
