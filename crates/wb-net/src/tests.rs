use crate::client::{queue, send_failed, MAX_QUEUED};
use crate::*;
use serde_json::{json, Value};

/// Form-encoded text (an incoming webhook's payload=) and query values
/// come back as sent; a stray % is kept.
#[test]
fn pct_decode_undoes_encoding_and_keeps_bad_escapes() {
    assert_eq!(pct_decode(&pct_encode("a b+c/한")), "a b+c/한");
    assert_eq!(pct_decode("Build+passed"), "Build passed");
    assert_eq!(pct_decode("100%zz%4"), "100%zz%4");
    assert_eq!(pct_decode("%7B%22x%22%7D"), "{\"x\"}");
}

/// AI requests and answers on the wire: the kind of request rides in
/// `kind`, empty extras stay out, and the answer's pieces and end carry
/// the app's own request number.
#[test]
fn ai_messages_on_the_wire() {
    let ask = Msg::Ai {
        id: 7,
        ask: AiAsk::SummarizeThread {
            channel: 3,
            message: 9,
        },
        lang: "ko".into(),
    };
    let v: Value = serde_json::from_str(&ask.to_json()).unwrap();
    assert_eq!(
        v,
        serde_json::json!({"type": "ai", "id": 7, "lang": "ko",
            "ask": {"kind": "summarize_thread", "channel": 3, "message": 9}})
    );
    assert_eq!(Msg::parse(&ask.to_json()), Some(ask));
    let q = Msg::parse(r#"{"type":"ai","id":1,"ask":{"kind":"question","question":"Who?"}}"#);
    assert_eq!(
        q,
        Some(Msg::Ai {
            id: 1,
            ask: AiAsk::Question {
                question: "Who?".into(),
                history: vec![]
            },
            lang: String::new()
        })
    );
    let w = Msg::Ai {
        id: 2,
        ask: AiAsk::Write {
            how: "fix".into(),
            text: "teh".into(),
            title: String::new(),
        },
        lang: String::new(),
    };
    assert!(!w.to_json().contains("title") && !w.to_json().contains("lang"));
    assert_eq!(
        Msg::AiDone { id: 2, error: None }.to_json(),
        r#"{"type":"ai_done","id":2}"#
    );
    assert_eq!(
        Msg::AiText {
            id: 2,
            text: "the".into()
        }
        .to_json(),
        r#"{"type":"ai_text","id":2,"text":"the"}"#
    );
    assert_eq!(
        Msg::parse(r#"{"type":"ai_ready","model":"m"}"#),
        Some(Msg::AiReady { model: "m".into() })
    );
}

#[test]
fn web_addresses_on_the_server() {
    assert_eq!(
        http_address("https://wb.example.com/w/ab12", "/hooks/t1").as_deref(),
        Some("https://wb.example.com/w/ab12/hooks/t1")
    );
    assert_eq!(
        http_address("macmini", "/hooks/t1").as_deref(),
        Some("http://macmini:8787/hooks/t1")
    );
}

#[test]
fn a_workspace_below_the_server_has_its_own_paths() {
    assert_eq!(
        server_url("macmini/w/ab12").unwrap().2,
        "ws://macmini:8787/w/ab12/ws"
    );
    assert_eq!(
        server_url("https://wb.example.com/w/ab12/").unwrap().2,
        "wss://wb.example.com/w/ab12/ws"
    );
    assert_eq!(
        server_url("ws://h:1/w/ab12/ws").unwrap().2,
        "ws://h:1/w/ab12/ws"
    );
    // the first workspace keeps the addresses it always had
    assert_eq!(server_url("http://h:1/ws").unwrap().2, "ws://h:1/ws");
    assert_eq!(workspace_prefix("https://wb.example.com"), "");
    assert_eq!(workspace_prefix("ws://h:1/ws"), "");
    assert_eq!(workspace_prefix("https://wb.example.com/w/ab12"), "/w/ab12");
    assert_eq!(workspace_prefix("macmini/w/ab12/ws"), "/w/ab12");
    assert_eq!(
        workspace_addr("https://wb.example.com/w/ab12", "cd34"),
        "https://wb.example.com/w/cd34"
    );
    assert_eq!(workspace_addr("macmini:9000/w/ab12", ""), "macmini:9000");
    assert_eq!(
        server_part("https://wb.example.com/w/ab12"),
        "https://wb.example.com"
    );
    // app updates come from the server, whichever workspace
    assert_eq!(
        updates_url("https://wb.example.com/w/ab12").unwrap(),
        "https://wb.example.com/updates/appcast.xml"
    );
    assert!(same_workspace("macmini", "ws://macmini:8787/ws"));
    assert!(same_workspace(
        "macmini/w/ab12",
        "ws://MACMINI:8787/w/ab12/ws"
    ));
    assert!(!same_workspace("macmini", "macmini/w/ab12"));
    assert!(!same_workspace("macmini/w/ab12", "macmini/w/cd34"));
}

#[test]
fn addresses_people_type_become_urls() {
    assert_eq!(server_url("macmini").unwrap().2, "ws://macmini:8787/ws");
    assert_eq!(
        updates_url("macmini").unwrap(),
        "http://macmini:8787/updates/appcast.xml"
    );
    assert_eq!(
        updates_url("ws://mac-mini.tail1.ts.net:9000/ws").unwrap(),
        "http://mac-mini.tail1.ts.net:9000/updates/appcast.xml"
    );
    assert_eq!(
        updates_url("[::1]:8787").unwrap(),
        "http://[::1]:8787/updates/appcast.xml"
    );
    assert!(updates_url("").is_err());
    assert_eq!(
        server_url(" 100.1.2.3:9000 ").unwrap(),
        ("100.1.2.3".into(), 9000, "ws://100.1.2.3:9000/ws".into())
    );
    assert_eq!(
        server_url("ws://mac-mini.tail1.ts.net/").unwrap().2,
        "ws://mac-mini.tail1.ts.net:8787/ws"
    );
    assert_eq!(server_url("http://h:1/ws").unwrap().2, "ws://h:1/ws");
    assert_eq!(server_url("[::1]:8787").unwrap().2, "ws://[::1]:8787/ws");
    assert!(server_url("").is_err());
    assert!(server_url("h:port").is_err() && server_url("https://h:port").is_err());

    // behind an HTTPS front (Cloudflare Tunnel): TLS on 443 unless said
    assert_eq!(
        server_url("https://wb.example.com").unwrap(),
        (
            "wb.example.com".into(),
            443,
            "wss://wb.example.com/ws".into()
        )
    );
    assert_eq!(
        server_url("WSS://wb.example.com/").unwrap().2,
        "wss://wb.example.com/ws"
    );
    assert_eq!(
        server_url("wss://wb.example.com:8443/ws").unwrap(),
        (
            "wb.example.com".into(),
            8443,
            "wss://wb.example.com:8443/ws".into()
        )
    );
    assert!(is_secure(&server_url("https://wb.example.com").unwrap().2));
    assert!(!is_secure(&server_url("macmini").unwrap().2));
    assert_eq!(
        updates_url("https://wb.example.com").unwrap(),
        "https://wb.example.com/updates/appcast.xml"
    );
    assert_eq!(
        updates_url("wss://wb.example.com:8443").unwrap(),
        "https://wb.example.com:8443/updates/appcast.xml"
    );
    assert!(server_url("h:port").is_err());
}

#[test]
fn a_call_identity_names_its_member() {
    assert_eq!(call_identity(42), "42");
    assert_eq!(identity_member(&call_identity(42)), Some(42));
    // as servers before wrote it, with the device
    assert_eq!(identity_member("42-dev-1"), Some(42));
    assert_eq!(identity_member("someone"), None);
}

#[test]
fn a_sign_in_becomes_its_hello_and_back_byte_for_byte() {
    let full = SignIn {
        device: "d1".into(),
        tag: Some(3),
        token: Some("t".into()),
        invite: Some("ABCD-EFGH-JKLM".into()),
        claim: Some(7),
        email: Some("a@b.co".into()),
        password: Some("pw".into()),
        new_password: Some("new pw".into()),
        reset_code: Some("R".into()),
        link_code: Some("K7Q2MX".into()),
        app: Some("0.1.7".into()),
        sync: Some(4),
        full_copies: false,
        watch: false,
        follow: false,
        have: Some(Have { epoch: 9, rev: 41 }),
        mine_parts: true,
    };
    let by_hand = Msg::Hello {
        device: "d1".into(),
        tag: Some(3),
        token: Some("t".into()),
        invite: Some("ABCD-EFGH-JKLM".into()),
        claim: Some(7),
        email: Some("a@b.co".into()),
        password: Some("pw".into()),
        new_password: Some("new pw".into()),
        reset_code: Some("R".into()),
        link_code: Some("K7Q2MX".into()),
        app: Some("0.1.7".into()),
        sync: Some(4),
        deltas: true,
        watch: false,
        follow: false,
        have: Some(Have { epoch: 9, rev: 41 }),
        mine_parts: true,
    };
    assert_eq!(Msg::from(&full).to_json(), by_hand.to_json());
    assert_eq!(
        Msg::from(&full).to_json(),
        r#"{"type":"hello","device":"d1","tag":3,"token":"t","invite":"ABCD-EFGH-JKLM","claim":7,"email":"a@b.co","password":"pw","new_password":"new pw","reset_code":"R","link_code":"K7Q2MX","app":"0.1.7","sync":4,"deltas":true,"have":{"epoch":9,"rev":41},"mine_parts":true}"#
    );
    let back = SignIn::try_from(Msg::parse(&by_hand.to_json()).unwrap()).unwrap();
    assert_eq!(back, full);
    // whole copies (no deltas) and nothing else: only the device goes
    let bare = SignIn {
        device: "d2".into(),
        full_copies: true,
        ..Default::default()
    };
    assert_eq!(
        Msg::from(&bare).to_json(),
        r#"{"type":"hello","device":"d2"}"#
    );
    assert_eq!(
        SignIn::try_from(Msg::parse(r#"{"type":"hello","device":"d2"}"#).unwrap()),
        Ok(bare)
    );
    assert_eq!(SignIn::try_from(Msg::Ping), Err(Msg::Ping));
}

#[test]
fn messages_round_trip_as_tagged_json() {
    let hello = |tag| Msg::Hello {
        device: "d1".into(),
        tag,
        token: None,
        invite: None,
        claim: None,
        email: None,
        password: None,
        new_password: None,
        reset_code: None,
        link_code: None,
        app: None,
        sync: None,
        deltas: false,
        watch: false,
        follow: false,
        have: None,
        mine_parts: false,
    };
    assert_eq!(
        hello(Some(3)).to_json(),
        r#"{"type":"hello","device":"d1","tag":3}"#
    );
    // the app's version goes along; an older server ignores it
    let mut h = hello(None);
    if let Msg::Hello { app, sync, .. } = &mut h {
        *app = Some("0.1.7".into());
        *sync = Some(3);
    }
    assert_eq!(
        h.to_json(),
        r#"{"type":"hello","device":"d1","app":"0.1.7","sync":3}"#
    );
    assert_eq!(
        Msg::parse(r#"{"type":"hello","device":"d1"}"#),
        Some(hello(None))
    );
    // an older server's welcome (no email) still reads
    assert!(matches!(
        Msg::parse(
            r#"{"type":"welcome","tag":1,"snapshot":null,"rev":0,"member":2,"role":"member"}"#
        ),
        Some(Msg::Welcome { email: None, .. })
    ));
    assert_eq!(Msg::parse(r#"{"type":"ping"}"#), Some(Msg::Ping));
    assert_eq!(
        Msg::parse(r#"{"type":"set_role","member":5,"role":"admin"}"#),
        Some(Msg::SetRole {
            member: 5,
            role: Role::Admin
        })
    );
    // what the iPhone app sends (ios/WorkboardKit Protocol.swift)
    let t = Msg::PushToken {
        token: "ab12".into(),
        platform: "ios".into(),
        env: "development".into(),
        workspace: None,
        prefs: None,
    };
    assert_eq!(
        Msg::parse(r#"{"type":"push_token","token":"ab12","platform":"ios","env":"development"}"#),
        Some(t.clone())
    );
    assert_eq!(Msg::parse(&t.to_json()), Some(t));
    // with the phone's name for the workspace (Protocol.swift sends it too)
    assert_eq!(
        Msg::parse(
            r#"{"type":"push_token","token":"ab12","platform":"ios","env":"production","workspace":"k1"}"#
        ),
        Some(Msg::PushToken {
            token: "ab12".into(),
            platform: "ios".into(),
            env: "production".into(),
            workspace: Some("k1".into()),
            prefs: None,
        })
    );
    // a watch connection: the hello says so, the server answers watching and notes
    let w = SignIn {
        device: "d3".into(),
        token: Some("t".into()),
        watch: true,
        full_copies: true,
        ..Default::default()
    };
    assert_eq!(
        Msg::from(&w).to_json(),
        r#"{"type":"hello","device":"d3","token":"t","watch":true}"#
    );
    assert_eq!(
        Msg::parse(r#"{"type":"watching"}"#),
        Some(Msg::Watching { epoch: None })
    );
    // following: the team's copy too, and the server says its run
    let f = SignIn {
        device: "d3".into(),
        token: Some("t".into()),
        watch: true,
        follow: true,
        ..Default::default()
    };
    assert_eq!(
        Msg::from(&f).to_json(),
        r#"{"type":"hello","device":"d3","token":"t","deltas":true,"watch":true,"follow":true}"#
    );
    assert_eq!(
        SignIn::try_from(Msg::parse(&Msg::from(&f).to_json()).unwrap()),
        Ok(f)
    );
    assert_eq!(
        Msg::Watching { epoch: Some(7) }.to_json(),
        r#"{"type":"watching","epoch":7}"#
    );
    assert_eq!(
        Msg::Watching { epoch: None }.to_json(),
        r#"{"type":"watching"}"#,
        "as before to a watcher that doesn't follow"
    );
    assert_eq!(
        Msg::parse(r#"{"type":"note","title":"Ann","body":"hi","channel":20,"parent":11}"#),
        Some(Msg::Note {
            title: "Ann".into(),
            body: "hi".into(),
            channel: Some(20),
            parent: Some(11),
        })
    );
    // with the device's choices; missing ones take their defaults
    let Some(Msg::PushToken { prefs: Some(p), .. }) = Msg::parse(
        r#"{"type":"push_token","token":"ab12","prefs":{"channel_modes":[{"channel":7,"mode":"all"}],"keywords":["deploy"],"muted_until":5}}"#,
    ) else {
        panic!("prefs read")
    };
    assert!(p.direct && p.mentions && p.replies);
    assert_eq!(p.channel_mode(7), "all");
    assert_eq!(p.channel_mode(8), "mentions");
    assert_eq!(p.keywords, vec!["deploy"]);
    assert_eq!(p.muted_until, 5);
}

#[test]
fn invite_links_round_trip_and_read_from_pasted_mail() {
    let link = join_link(
        "mac-mini.tail1.ts.net:8787",
        "ABCD-EFGH-JKMN",
        Some("kim.minji+wb@company.com"),
    );
    assert_eq!(link, "workboard://join?server=mac-mini.tail1.ts.net%3A8787&code=ABCD-EFGH-JKMN&email=kim.minji%2Bwb%40company.com");
    let want = JoinLink {
        server: Some("mac-mini.tail1.ts.net:8787".into()),
        code: "ABCD-EFGH-JKMN".into(),
        email: Some("kim.minji+wb@company.com".into()),
    };
    assert_eq!(parse_join(&link), want);
    let mail = format!("Hi,\n\nOpen this: <{}>\nThanks", link);
    assert_eq!(parse_join(&mail), want);
    assert_eq!(
        parse_join("  abcd-efgh-jkmn "),
        JoinLink {
            code: "abcd-efgh-jkmn".into(),
            ..Default::default()
        }
    );
    assert_eq!(
        parse_join("workboard://join?code=X%2"),
        JoinLink {
            code: "X%2".into(),
            ..Default::default()
        }
    );
}

#[test]
fn backup_names_read_as_dates() {
    let b = |n: &str| {
        Backup {
            name: n.into(),
            bytes: 0,
        }
        .label()
    };
    assert_eq!(b("hourly-20261115-03.json"), "2026-11-15 03:00 (hourly)");
    assert_eq!(b("daily-20261115.json"), "2026-11-15 (daily)");
    assert_eq!(
        b("before-restore-20261115-031500.json"),
        "2026-11-15 03:15:00 (before a restore)"
    );
    assert_eq!(b("other.json"), "other.json");
}

#[test]
fn roles_order_from_member_to_owner() {
    assert!(Role::Owner.manages() && Role::Admin.manages() && !Role::Member.manages());
    assert!(Role::Owner > Role::Admin && Role::Admin > Role::Member);
}

#[test]
fn email_ok_ignores_surrounding_spaces_only() {
    assert!(email_ok("sam@example.com"));
    assert!(email_ok("  sam@example.com "));
    assert!(!email_ok("sam @example.com"));
    assert!(!email_ok("@example.com"));
    assert!(!email_ok("sam@example"));
    assert!(!email_ok("sam@.example.com"));
    assert!(!email_ok("sam@example.com."));
}

#[test]
fn a_put_back_refusal_reads_as_denied_to_older_apps() {
    let text = Msg::put_back("no").to_json();
    assert_eq!(
        text,
        r#"{"type":"error","message":"no","code":"denied","put_back":true}"#
    );
    // an app from before reads the same text as a plain refusal
    let old: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(old["code"], CODE_DENIED);
    assert_eq!(Msg::parse(&text), Some(Msg::put_back("no")));
}

#[test]
fn a_call_refusal_names_its_conversation_and_old_errors_still_read() {
    assert_eq!(
        Msg::call_denied("no", 5).to_json(),
        r#"{"type":"error","message":"no","code":"denied","channel":5}"#
    );
    assert_eq!(
        Msg::parse(r#"{"type":"error","message":"no","code":"denied"}"#),
        Some(Msg::error("no", Some(CODE_DENIED)))
    );
    assert_eq!(
        Msg::error("x", None).to_json(),
        r#"{"type":"error","message":"x"}"#
    );
}

#[test]
fn requests_wait_while_reconnecting_but_pings_and_pushes_do_not() {
    let mut q = vec![];
    let queue = |q: &mut Vec<Msg>, m: Msg| assert_eq!(queue(q, m), None);
    queue(&mut q, Msg::CallJoin { channel: 1 });
    queue(&mut q, Msg::Ping);
    queue(&mut q, Msg::Push { data: Value::Null });
    queue(&mut q, Msg::BackupList);
    assert_eq!(q, vec![Msg::CallJoin { channel: 1 }, Msg::BackupList]);
    // every request someone made waits (not only some), what is only
    // about this moment or asked again on every welcome doesn't
    q.clear();
    let made = [
        Msg::Unschedule { id: 3 },
        Msg::HookRemove { token: "h".into() },
        Msg::McpKeyRemove { id: 5 },
        Msg::GithubConnect,
        Msg::CreateLinkCode,
    ];
    for m in made.iter().cloned() {
        queue(&mut q, m);
    }
    for m in [
        Msg::Typing {
            channel: 1,
            member: None,
            thread: None,
        },
        Msg::CallIn { channel: None },
        Msg::ScheduledList,
        Msg::Integrations,
        Msg::McpKeys,
        Msg::GithubGet,
        Msg::Crash {
            report: Default::default(),
        },
        Msg::Crashes,
        Msg::AiStop { id: 1 },
        Msg::Pong,
    ] {
        queue(&mut q, m);
    }
    assert_eq!(q, made.to_vec());
    q.clear();
    for id in 0..MAX_QUEUED as u64 {
        queue(&mut q, Msg::Unschedule { id });
    }
    assert_eq!(q.len(), MAX_QUEUED);
}

/// Requests made while not connected are kept up to `MAX_QUEUED`; one
/// more drops the oldest, and the app hears so (not a silent loss).
#[test]
fn a_request_dropped_while_offline_is_told() {
    let mut q = vec![];
    for id in 0..MAX_QUEUED as u64 {
        assert_eq!(queue(&mut q, Msg::Unschedule { id }), None);
    }
    assert_eq!(
        queue(&mut q, Msg::Unschedule { id: 99 }),
        Some(Event::Dropped(QUEUE_FULL.into()))
    );
    assert_eq!(q.len(), MAX_QUEUED);
    assert_eq!(q[0], Msg::Unschedule { id: 1 }, "the oldest went");
    assert_eq!(q[MAX_QUEUED - 1], Msg::Unschedule { id: 99 });
    // what never waits drops nothing
    assert_eq!(queue(&mut q, Msg::Ping), None);

    // a connection that can't reach its server says so too
    let port = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let client = Client::start(
        &format!("ws://127.0.0.1:{}", port),
        SignIn {
            device: "d".into(),
            token: Some("t".into()),
            ..Default::default()
        },
        std::sync::Arc::new(|| {}),
    );
    for id in 0..=MAX_QUEUED as u64 {
        client.send(Msg::Unschedule { id });
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let mut dropped = 0;
    while dropped == 0 {
        assert!(std::time::Instant::now() < deadline, "never told");
        dropped += client
            .events()
            .iter()
            .filter(|e| matches!(e, Event::Dropped(_)))
            .count();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    std::thread::sleep(std::time::Duration::from_millis(200));
    dropped += client
        .events()
        .iter()
        .filter(|e| matches!(e, Event::Dropped(_)))
        .count();
    assert_eq!(dropped, 1, "once, for the one request dropped");
}

#[test]
fn a_failed_send_is_repeated_only_when_twice_does_no_harm() {
    let mut q = vec![Msg::AccessList];
    for m in [
        Msg::Revoke { member: 3 },
        Msg::SetRole {
            member: 3,
            role: Role::Admin,
        },
        Msg::CallJoin { channel: 1 },
        Msg::BackupList,
        Msg::Unschedule { id: 3 },
        Msg::HookRemove { token: "h".into() },
        Msg::GithubConnect,
    ] {
        assert_eq!(send_failed(m.clone(), &mut q), None);
        assert_eq!(q[0], m, "goes again first thing after reconnecting");
    }
    let before = q.len();
    for m in [
        Msg::Restore {
            name: "daily-20261115.json".into(),
        },
        Msg::CreateInvite {
            member: 3,
            role: Role::Member,
        },
        Msg::SetPassword {
            email: "a@b.c".into(),
            password: "x".into(),
            old_password: None,
        },
        Msg::McpKeyAdd {
            name: "k".into(),
            write: false,
        },
        Msg::CreateLinkCode,
    ] {
        assert_eq!(
            send_failed(m, &mut q),
            Some(Event::Denied(UNSURE_SEND.into()))
        );
    }
    assert_eq!(q.len(), before, "not sent again by itself");
    assert_eq!(send_failed(Msg::Ping, &mut q), None);
    assert_eq!(q.len(), before);
}

#[test]
fn tries_to_reach_the_server_wait_longer_each_time_with_some_chance() {
    use crate::client::{retry_wait, MAX_RETRY_SECS};
    use std::time::Duration;
    // the step doubles: 1, 2, 4... seconds, up to a minute
    for (tries, step) in [(1, 1), (2, 2), (3, 4), (4, 8), (6, 32), (7, 60), (40, 60)] {
        let step = Duration::from_secs(step);
        let least = retry_wait(tries, 0);
        let most = retry_wait(tries, u64::MAX - 1);
        assert_eq!(least, step / 2, "try {}", tries);
        assert!(most <= step && most >= least, "try {}: {:?}", tries, most);
        // lucks differ, waits differ
        assert!(retry_wait(tries, 12_345) >= least && retry_wait(tries, 12_345) <= step);
    }
    assert!(retry_wait(u64::MAX, u64::MAX) <= Duration::from_secs(MAX_RETRY_SECS));
}

/// A server on this computer that welcomes one app and records what it
/// sends, with when it arrived. `then` runs with the connection after the
/// welcome (to send to the app).
fn fake_server(
    then: impl FnOnce(&mut tungstenite::WebSocket<std::net::TcpStream>) + Send + 'static,
) -> (u16, std::sync::mpsc::Receiver<(Msg, std::time::Instant)>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let (sock, _) = listener.accept().unwrap();
        let mut ws = tungstenite::accept(sock).unwrap();
        let mut then = Some(then);
        loop {
            let m = match ws.read() {
                Ok(tungstenite::Message::Text(t)) => Msg::parse(t.as_str()),
                Ok(_) => continue,
                Err(_) => return,
            };
            let Some(m) = m else { continue };
            let at = std::time::Instant::now();
            match &m {
                Msg::Hello { watch: true, .. } => {
                    ws.send(tungstenite::Message::text(
                        Msg::Watching { epoch: None }.to_json(),
                    ))
                    .unwrap();
                }
                Msg::Hello { .. } => {
                    let welcome = Msg::Welcome {
                        tag: 1,
                        snapshot: None,
                        rev: 1,
                        member: 1,
                        role: Role::Member,
                        token: None,
                        email: None,
                        hidden: vec![],
                        deltas: true,
                        epoch: None,
                        since: None,
                        part: None,
                    };
                    ws.send(tungstenite::Message::text(welcome.to_json()))
                        .unwrap();
                }
                _ => {}
            }
            if let (Msg::Hello { .. }, Some(f)) = (&m, then.take()) {
                f(&mut ws);
            }
            if tx.send((m, at)).is_err() {
                return;
            }
        }
    });
    (port, rx)
}

/// Requests go out the moment the app makes them (the connection thread
/// sleeps until there is something to send or read, not in 100 ms naps).
#[test]
fn requests_reach_the_server_at_once() {
    use std::time::{Duration, Instant};
    let (port, got) = fake_server(|_| {});
    let (wtx, wrx) = std::sync::mpsc::channel();
    let client = Client::start(
        &format!("ws://127.0.0.1:{}", port),
        SignIn {
            device: "d".into(),
            token: Some("t".into()),
            ..Default::default()
        },
        std::sync::Arc::new(move || {
            let _ = wtx.send(());
        }),
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    while !client
        .events()
        .iter()
        .any(|e| matches!(e, Event::Status(Status::Connected)))
    {
        assert!(Instant::now() < deadline, "never welcomed");
        let _ = wrx.recv_timeout(Duration::from_millis(50));
    }
    assert!(matches!(got.recv().unwrap().0, Msg::Hello { .. }));
    let mut late = vec![];
    for i in 0..9u64 {
        // between the old 100 ms looks, at a different point each time
        std::thread::sleep(Duration::from_millis(37));
        let sent = Instant::now();
        client.send(Msg::Typing {
            channel: i,
            member: None,
            thread: None,
        });
        let (m, at) = got.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(matches!(m, Msg::Typing { channel, .. } if channel == i));
        late.push(at.duration_since(sent));
    }
    late.sort();
    assert!(
        late[late.len() / 2] < Duration::from_millis(30),
        "requests waited: {:?}",
        late
    );
}

/// What the server sends reaches the app at once too, and after a quiet
/// spell (the bell is waiting on the socket by then).
#[test]
fn what_the_server_sends_reaches_the_app_at_once() {
    use std::time::{Duration, Instant};
    let (sent_tx, sent_rx) = std::sync::mpsc::channel::<Instant>();
    let (port, _got) = fake_server(move |ws| {
        for i in 0..5u64 {
            std::thread::sleep(Duration::from_millis(if i == 0 { 300 } else { 41 }));
            let _ = sent_tx.send(Instant::now());
            ws.send(tungstenite::Message::text(
                Msg::Typing {
                    channel: i,
                    member: Some(2),
                    thread: None,
                }
                .to_json(),
            ))
            .unwrap();
        }
        // keep the connection while the app reads
        std::thread::sleep(Duration::from_secs(3));
    });
    let (wtx, wrx) = std::sync::mpsc::channel();
    let client = Client::start(
        &format!("ws://127.0.0.1:{}", port),
        SignIn {
            device: "d".into(),
            token: Some("t".into()),
            ..Default::default()
        },
        std::sync::Arc::new(move || {
            let _ = wtx.send(Instant::now());
        }),
    );
    let mut late = vec![];
    let deadline = Instant::now() + Duration::from_secs(10);
    while late.len() < 5 {
        assert!(Instant::now() < deadline, "heard {} of 5", late.len());
        let Ok(woke) = wrx.recv_timeout(Duration::from_millis(100)) else {
            continue;
        };
        for e in client.events() {
            if let Event::Typing { .. } = e {
                late.push(woke.duration_since(sent_rx.recv().unwrap()));
            }
        }
    }
    late.sort();
    assert!(
        late[late.len() / 2] < Duration::from_millis(30),
        "messages waited: {:?}",
        late
    );
}

/// A watcher hears a note at once, and lets go when dropped.
#[test]
fn a_watcher_hears_at_once() {
    use std::time::{Duration, Instant};
    let (sent_tx, sent_rx) = std::sync::mpsc::channel::<Instant>();
    let (port, got) = fake_server(move |ws| {
        std::thread::sleep(Duration::from_millis(200));
        let _ = sent_tx.send(Instant::now());
        ws.send(tungstenite::Message::text(
            Msg::Note {
                title: "Ann".into(),
                body: "hi".into(),
                channel: Some(1),
                parent: None,
            }
            .to_json(),
        ))
        .unwrap();
        std::thread::sleep(Duration::from_secs(3));
    });
    let (wtx, wrx) = std::sync::mpsc::channel();
    let w = Watcher::start(
        &format!("ws://127.0.0.1:{}", port),
        "d",
        "t",
        None,
        std::sync::Arc::new(move || {
            let _ = wtx.send(Instant::now());
        }),
    );
    assert!(matches!(
        got.recv().unwrap().0,
        Msg::Hello { watch: true, .. }
    ));
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        assert!(Instant::now() < deadline, "no note");
        let Ok(woke) = wrx.recv_timeout(Duration::from_millis(100)) else {
            continue;
        };
        if w.events().iter().any(|e| matches!(e, Watch::Note { .. })) {
            let late = woke.duration_since(sent_rx.recv().unwrap());
            assert!(late < Duration::from_millis(100), "{:?}", late);
            break;
        }
    }
    drop(w);
}

/// A server for following watchers: each connection gets `watching`, the
/// copy and the changes `script(n)` gives (n counts connections from 0); a
/// `resync` is answered with `whole`. What the watchers send comes back.
fn following_server(
    script: impl Fn(usize) -> Vec<Msg> + Send + 'static,
    whole: Msg,
) -> (u16, std::sync::mpsc::Receiver<Msg>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for (n, sock) in listener.incoming().enumerate() {
            let Ok(sock) = sock else { return };
            let Ok(mut ws) = tungstenite::accept(sock) else {
                continue;
            };
            let (tx, msgs, whole) = (tx.clone(), script(n), whole.clone());
            std::thread::spawn(move || loop {
                let m = match ws.read() {
                    Ok(tungstenite::Message::Text(t)) => Msg::parse(t.as_str()),
                    Ok(_) => continue,
                    Err(_) => return,
                };
                let Some(m) = m else { continue };
                let reply = match &m {
                    Msg::Hello { .. } => {
                        let mut all = vec![Msg::Watching { epoch: Some(7) }];
                        all.extend(msgs.iter().cloned());
                        all
                    }
                    Msg::Resync => vec![whole.clone()],
                    _ => vec![],
                };
                if tx.send(m).is_err() {
                    return;
                }
                for r in reply {
                    if ws.send(tungstenite::Message::text(r.to_json())).is_err() {
                        return;
                    }
                }
            });
        }
    });
    (port, rx)
}

/// A following watcher keeps the copy that comes after `watching` and the
/// changes after it, and hands it all over once, with what the workspace's
/// connection asks for only what changed since. When a change went missing
/// it asks for the whole copy again, and until that comes the workspace
/// would ask for the whole copy too.
#[test]
fn a_following_watcher_keeps_the_copy_and_hands_it_over_once() {
    use serde_json::json;
    use std::time::{Duration, Instant};
    let msg = |text: &str, id: u64| json!({"id": id, "author": 2, "text": text, "ts": 1});
    let copy = |msgs: Vec<serde_json::Value>| json!({"channels": [{"id": 10, "name": "general", "messages": msgs}]});
    let change = |m: serde_json::Value| json!({"channels": [{"id": 10, "messages": [m]}]});
    let (start, next, later) = (copy(vec![msg("hi", 11)]), msg("next", 12), msg("later", 13));
    let whole = Msg::Update {
        data: copy(vec![msg("hi", 11), next.clone(), later.clone()]),
        rev: 10,
        hidden: vec![40],
    };
    let script = move |n: usize| {
        let mut s = vec![
            Msg::Update {
                data: start.clone(),
                rev: 5,
                hidden: vec![],
            },
            Msg::Delta {
                data: change(next.clone()),
                rev: 6,
                base: 5,
                hidden: vec![40],
            },
        ];
        if n == 1 {
            // revisions 7 and 8 went missing
            s.push(Msg::Delta {
                data: change(later.clone()),
                rev: 9,
                base: 8,
                hidden: vec![40],
            });
        }
        s
    };
    let (port, got) = following_server(script, whole);
    let addr = format!("ws://127.0.0.1:{}", port);
    let wait_rev = |w: &Watcher, rev: u64| {
        let deadline = Instant::now() + Duration::from_secs(10);
        while w.copy_rev() != Some(rev) {
            assert!(Instant::now() < deadline, "rev {:?}", w.copy_rev());
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    let texts = |parts: &[serde_json::Value]| {
        let mut d = parts[0].clone();
        wb_sync::merge(&mut d, &parts[1..]);
        let mut t: Vec<String> = d["channels"][0]["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["text"].as_str().unwrap().to_string())
            .collect();
        t.sort();
        t
    };

    // the copy and a change
    let w = Watcher::follow(&addr, "d", "t", None, std::sync::Arc::new(|| {}));
    assert!(matches!(
        got.recv_timeout(Duration::from_secs(10)).unwrap(),
        Msg::Hello {
            watch: true,
            follow: true,
            ..
        }
    ));
    wait_rev(&w, 6);
    let c = w.take_copy().expect("the copy");
    assert_eq!(c.parts.len(), 2, "the copy and a change: {:?}", c.parts);
    assert_eq!(texts(&c.parts), ["hi", "next"]);
    assert_eq!(c.hidden, vec![40]);
    assert_eq!(c.known.as_ref().map(|k| k.rev()), Some(6));
    assert!(w.take_copy().is_none(), "handed over once");
    assert_eq!(w.copy_rev(), None);
    drop(w);

    // a change went missing: the whole copy is asked for; meanwhile the
    // copy is no good to catch up from, then it is again
    let w = Watcher::follow(&addr, "d", "t", None, std::sync::Arc::new(|| {}));
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let m = got.recv_timeout(Duration::from_secs(10)).unwrap();
        if m == Msg::Resync {
            break;
        }
        assert!(Instant::now() < deadline, "no resync");
    }
    wait_rev(&w, 10);
    let c = w.take_copy().expect("the whole copy");
    assert_eq!(c.parts.len(), 1, "{:?}", c.parts);
    assert_eq!(texts(&c.parts), ["hi", "later", "next"]);
    assert_eq!(c.known.as_ref().map(|k| k.rev()), Some(10));
}

/// A plain watcher (notes only) keeps no copy.
#[test]
fn a_watcher_that_doesnt_follow_keeps_no_copy() {
    let (port, got) = fake_server(|_| {});
    let w = Watcher::start(
        &format!("ws://127.0.0.1:{}", port),
        "d",
        "t",
        None,
        std::sync::Arc::new(|| {}),
    );
    assert!(matches!(
        got.recv().unwrap().0,
        Msg::Hello {
            watch: true,
            follow: false,
            ..
        }
    ));
    std::thread::sleep(std::time::Duration::from_millis(200));
    assert!(w.take_copy().is_none());
}

/// A server that welcomes each connection with `answer(n, hello)` (n
/// counts connections from 0), then hangs up, so the app reconnects; the
/// hellos come back on the channel.
fn hanging_up_server(
    answer: impl Fn(usize, &Msg) -> Msg + Send + 'static,
) -> (u16, std::sync::mpsc::Receiver<Msg>) {
    hanging_up_server_saying(move |n, hello| vec![answer(n, hello)])
}

/// `hanging_up_server`, sending each connection all of `answer(n, hello)`
/// (a welcome and what follows it) before hanging up.
fn hanging_up_server_saying(
    answer: impl Fn(usize, &Msg) -> Vec<Msg> + Send + 'static,
) -> (u16, std::sync::mpsc::Receiver<Msg>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for (n, sock) in listener.incoming().enumerate() {
            let Ok(sock) = sock else { return };
            let Ok(mut ws) = tungstenite::accept(sock) else {
                continue;
            };
            let hello = loop {
                match ws.read() {
                    Ok(tungstenite::Message::Text(t)) => {
                        if let Some(m) = Msg::parse(t.as_str()) {
                            break m;
                        }
                    }
                    Ok(_) => continue,
                    Err(_) => return,
                }
            };
            let said = answer(n, &hello);
            if tx.send(hello).is_err() {
                return;
            }
            for m in said {
                let _ = ws.send(tungstenite::Message::text(m.to_json()));
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
            let _ = ws.close(None);
            let _ = ws.flush();
        }
    });
    (port, rx)
}

fn welcome(snapshot: Option<Value>, rev: u64, epoch: Option<u64>) -> Msg {
    Msg::Welcome {
        tag: 1,
        snapshot,
        rev,
        member: 1,
        role: Role::Member,
        token: None,
        email: None,
        hidden: vec![],
        deltas: true,
        epoch,
        since: None,
        part: None,
    }
}

/// The welcomes an app got, in order: (snapshot, part).
fn welcomes(client: &Client, n: usize) -> Vec<(Option<Value>, Option<Value>)> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    let mut out = vec![];
    while out.len() < n {
        assert!(std::time::Instant::now() < deadline, "only {:?}", out);
        for e in client.events() {
            if let Event::Welcome { snapshot, part, .. } = e {
                out.push((snapshot, part));
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    out
}

/// A reconnect to the same run of a server says which copy the app has;
/// whether the server answers with only what changed or (an older server,
/// or one that can't tell) the whole copy, the app takes it. A server
/// that doesn't say its run is never asked.
#[test]
fn a_reconnect_says_which_copy_it_has_and_takes_either_answer() {
    let copy = json!({"tasks": [{"id": 1, "name": "a"}]});
    let c = copy.clone();
    let (port, hellos) = hanging_up_server(move |n, _| match n {
        0 => welcome(Some(c.clone()), 7, Some(42)),
        // only what changed since 7
        1 => {
            let mut w = welcome(None, 9, Some(42));
            if let Msg::Welcome { since, part, .. } = &mut w {
                *since = Some(7);
                *part = Some(json!({"tasks": [{"id": 1, "name": "b"}]}));
            }
            w
        }
        // the whole copy, as a server that couldn't tell what changed
        2 => welcome(Some(c.clone()), 12, Some(42)),
        // a server that restarted
        _ => welcome(Some(c.clone()), 3, Some(43)),
    });
    let client = Client::start(
        &format!("ws://127.0.0.1:{}", port),
        SignIn {
            device: "d".into(),
            token: Some("t".into()),
            ..Default::default()
        },
        std::sync::Arc::new(|| {}),
    );
    let got = welcomes(&client, 4);
    let have = |m: Msg| match m {
        Msg::Hello { have, .. } => have,
        m => panic!("{:?}", m),
    };
    let t = std::time::Duration::from_secs(5);
    assert_eq!(
        have(hellos.recv_timeout(t).unwrap()),
        None,
        "the first time: no copy yet"
    );
    assert_eq!(
        have(hellos.recv_timeout(t).unwrap()),
        Some(Have { epoch: 42, rev: 7 })
    );
    assert_eq!(
        have(hellos.recv_timeout(t).unwrap()),
        Some(Have { epoch: 42, rev: 9 })
    );
    assert_eq!(
        have(hellos.recv_timeout(t).unwrap()),
        Some(Have { epoch: 42, rev: 12 })
    );
    assert_eq!(got[0], (Some(copy.clone()), None));
    assert_eq!(
        got[1],
        (None, Some(json!({"tasks": [{"id": 1, "name": "b"}]})))
    );
    assert_eq!(got[2], (Some(copy.clone()), None));
    assert_eq!(got[3], (Some(copy), None));
    drop(client);

    // a server from before runs were told: never asked about a copy
    let (port, hellos) = hanging_up_server(move |_, _| welcome(Some(json!({})), 5, None));
    let client = Client::start(
        &format!("ws://127.0.0.1:{}", port),
        SignIn {
            device: "d".into(),
            ..Default::default()
        },
        std::sync::Arc::new(|| {}),
    );
    welcomes(&client, 2);
    assert_eq!(have(hellos.recv_timeout(t).unwrap()), None);
    assert_eq!(have(hellos.recv_timeout(t).unwrap()), None);
}

/// A change that comes after one that went missing makes the app ask for
/// the whole copy; when the connection breaks before that comes, the next
/// one must not say it has the copy up to that change (the missing one
/// would never come): it asks for the whole copy again.
#[test]
fn a_reconnect_after_a_missing_change_asks_for_the_whole_copy() {
    let copy = json!({"tasks": [{"id": 1, "name": "a"}]});
    let c = copy.clone();
    let (port, hellos) = hanging_up_server_saying(move |n, _| match n {
        // revision 8 never comes: 9 says it follows 8
        0 => vec![
            welcome(Some(c.clone()), 7, Some(42)),
            Msg::Delta {
                data: json!({"tasks": [{"id": 1, "name": "c"}]}),
                rev: 9,
                base: 8,
                hidden: vec![],
            },
        ],
        _ => vec![welcome(Some(c.clone()), 9, Some(42))],
    });
    let client = Client::start(
        &format!("ws://127.0.0.1:{}", port),
        SignIn {
            device: "d".into(),
            token: Some("t".into()),
            ..Default::default()
        },
        std::sync::Arc::new(|| {}),
    );
    welcomes(&client, 2);
    let have = |m: Msg| match m {
        Msg::Hello { have, .. } => have,
        m => panic!("{:?}", m),
    };
    let t = std::time::Duration::from_secs(5);
    assert_eq!(have(hellos.recv_timeout(t).unwrap()), None);
    assert_eq!(
        have(hellos.recv_timeout(t).unwrap()),
        None,
        "not the copy with a change missing"
    );
}

/// A server that stops taking what the app sends (the network changed
/// under a big push): the send gives up after `WRITE_TIMEOUT` and the app
/// hears the connection is lost, instead of showing it connected while
/// the send sits there for minutes.
#[test]
fn a_send_the_server_never_takes_counts_as_a_lost_connection() {
    use std::time::{Duration, Instant};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let (sock, _) = listener.accept().unwrap();
        let mut ws = tungstenite::accept(sock).unwrap();
        // the hello, then a welcome, then nothing more is read
        let _ = ws.read();
        let _ = ws.send(tungstenite::Message::text(welcome(None, 1, None).to_json()));
        std::thread::sleep(Duration::from_secs(60));
        drop(ws);
    });
    let client = Client::start(
        &format!("ws://127.0.0.1:{}", port),
        SignIn {
            device: "d".into(),
            token: Some("t".into()),
            full_copies: true,
            ..Default::default()
        },
        std::sync::Arc::new(|| {}),
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut connected = false;
    while !connected {
        assert!(Instant::now() < deadline, "never welcomed");
        connected = client
            .events()
            .iter()
            .any(|e| matches!(e, Event::Status(Status::Connected)));
        std::thread::sleep(Duration::from_millis(20));
    }
    // far more than the socket buffers hold
    client.push(json!({"workspace": "x".repeat(64 << 20)}));
    let pushed = Instant::now();
    let deadline = pushed + crate::client::WRITE_TIMEOUT + Duration::from_secs(20);
    loop {
        assert!(Instant::now() < deadline, "still sending");
        if client
            .events()
            .iter()
            .any(|e| matches!(e, Event::Status(Status::Reconnecting(_))))
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// A connection that dies right after each welcome doesn't make the app
/// come back every second forever (sending the whole copy each time): the
/// waits keep growing, since only a connection that stayed up a while
/// starts them over.
#[test]
fn a_connection_that_dies_after_each_welcome_waits_longer_each_time() {
    use std::time::{Duration, Instant};
    let (port, hellos) = hanging_up_server(|_, _| welcome(Some(json!({})), 1, None));
    let client = Client::start(
        &format!("ws://127.0.0.1:{}", port),
        SignIn {
            device: "d".into(),
            token: Some("t".into()),
            ..Default::default()
        },
        std::sync::Arc::new(|| {}),
    );
    hellos.recv_timeout(Duration::from_secs(10)).unwrap();
    let first = Instant::now();
    // waits of at least 0.5, 1 and 2 seconds: the fourth hello can't come
    // before 3.5 seconds (with waits that started over, it came by 3.3)
    let mut more = 0;
    while let Ok(_) = hellos.recv_timeout(
        (first + Duration::from_millis(3400)).saturating_duration_since(Instant::now()),
    ) {
        more += 1;
    }
    assert!(more <= 2, "{} more connections in 3.4 seconds", more);
    drop(client);
}

/// A connection's bell for the app going away leaves the list when its
/// thread ends: on a Mac, which never goes away, nothing else would take
/// it out, and each connection made would stay there for good.
#[test]
fn a_connections_away_bell_goes_with_it() {
    let rung = crate::away::ring_me(Box::new(|| true));
    let id = rung.0;
    assert!(crate::away::ringing(id));
    drop(rung);
    assert!(!crate::away::ringing(id));
    // a connection's thread holds its bell until it ends
    let (tx, rx) = std::sync::mpsc::channel::<u64>();
    let rung = crate::away::ring_me(Box::new(|| true));
    let id = rung.0;
    let t = std::thread::spawn(move || {
        let _rung = rung;
        let _ = rx.recv();
    });
    assert!(crate::away::ringing(id));
    drop(tx);
    t.join().unwrap();
    assert!(!crate::away::ringing(id));
}

/// The team's copy as the server sent it is given to keep (`Client::known`,
/// `take_known`) only when the app has taken in every welcome and update so far, and not
/// while a revision is missing (a change came after one that never did,
/// and the whole copy is asked for).
#[test]
fn what_the_server_sent_is_given_only_when_all_of_it_was_taken_in() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (go_tx, go_rx) = std::sync::mpsc::channel::<Msg>();
    std::thread::spawn(move || {
        let Ok((sock, _)) = listener.accept() else {
            return;
        };
        let mut ws = tungstenite::accept(sock).unwrap();
        // the hello
        while !matches!(ws.read(), Ok(tungstenite::Message::Text(_))) {}
        let copy = json!({"tasks": [{"id": 1, "name": "a"}]});
        let _ = ws.send(tungstenite::Message::text(
            welcome(Some(copy), 7, Some(42)).to_json(),
        ));
        // then what the test says, staying connected
        while let Ok(m) = go_rx.recv() {
            let _ = ws.send(tungstenite::Message::text(m.to_json()));
        }
    });
    let client = Client::start(
        &format!("ws://127.0.0.1:{}", port),
        SignIn {
            device: "d".into(),
            ..Default::default()
        },
        std::sync::Arc::new(|| {}),
    );
    let next = |want: &dyn Fn(&Event) -> bool| -> Event {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            assert!(std::time::Instant::now() < deadline);
            if let Some(e) = client.events().into_iter().find(|e| want(e)) {
                return e;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    };
    let quiet = || {
        std::thread::sleep(std::time::Duration::from_millis(300));
        client.take_known().is_none()
    };
    let answer = || {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            assert!(std::time::Instant::now() < deadline);
            if let Some(k) = client.take_known() {
                return k;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    };
    next(&|e| matches!(e, Event::Welcome { .. }));
    // the welcome not taken in yet: nothing
    client.known(0);
    assert!(quiet());
    client.known(1);
    let (seen, known) = answer();
    assert_eq!(seen, 1);
    assert_eq!(known.rev(), 7);
    // a change that follows on
    let change = |rev, base| Msg::Delta {
        data: json!({"tasks": [{"id": 1, "name": format!("r{rev}")}]}),
        rev,
        base,
        hidden: vec![],
    };
    go_tx.send(change(8, 7)).unwrap();
    next(&|e| matches!(e, Event::Update { .. }));
    client.known(2);
    assert_eq!(answer().1.rev(), 8);
    // one after a revision that never came
    go_tx.send(change(11, 10)).unwrap();
    next(&|e| matches!(e, Event::Update { .. }));
    client.known(3);
    assert!(quiet(), "revisions 9 and 10 are missing");
}

/// Logging out right after writing while the server is sending: a message
/// that comes as the app lets go of the connection doesn't end it before
/// what the app wrote last is sent.
#[test]
fn what_was_written_last_is_sent_though_the_server_is_talking() {
    use std::time::{Duration, Instant};
    const ROUNDS: usize = 20;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for sock in listener.incoming().take(ROUNDS) {
            let mut ws = tungstenite::accept(sock.unwrap()).unwrap();
            let _ = ws.read(); // the hello
            let mut say = |m: Msg| ws.send(tungstenite::Message::text(m.to_json()));
            let _ = say(welcome(None, 1, None));
            for _ in 0..500 {
                let _ = say(Msg::AiOff);
            }
            let mut pushed = false;
            while let Ok(m) = ws.read() {
                if let tungstenite::Message::Text(t) = m {
                    pushed |= matches!(Msg::parse(t.as_str()), Some(Msg::Push { .. }));
                }
            }
            let _ = tx.send(pushed);
        }
    });
    let mut lost = 0;
    for _ in 0..ROUNDS {
        let client = Client::start(
            &format!("ws://127.0.0.1:{}", port),
            SignIn::default(),
            std::sync::Arc::new(|| {}),
        );
        let deadline = Instant::now() + Duration::from_secs(10);
        while !client
            .events()
            .iter()
            .any(|e| matches!(e, Event::Status(Status::Connected)))
        {
            assert!(Instant::now() < deadline, "never welcomed");
            std::thread::yield_now();
        }
        client.push(serde_json::json!({ "last": "words" }));
        drop(client);
        if !rx.recv_timeout(Duration::from_secs(10)).unwrap() {
            lost += 1;
        }
    }
    assert_eq!(lost, 0, "of {ROUNDS}");
}

#[test]
fn a_web_link_goes_to_the_app_with_its_workspace() {
    let url = "https://wb.example.com/w/ab12/open/task/42";
    let link = web_app_link(url);
    assert_eq!(
        link,
        "workboard://web?url=https%3A%2F%2Fwb.example.com%2Fw%2Fab12%2Fopen%2Ftask%2F42"
    );
    assert_eq!(parse_web_app_link(&link).as_deref(), Some(url));
    for other in [
        "workboard://task/42",
        "workboard://web?url=file%3A%2F%2F%2Fopen%2Fx",
        "workboard://web?url=https%3A%2F%2Fexample.com",
    ] {
        assert_eq!(parse_web_app_link(other), None, "{}", other);
    }
}
