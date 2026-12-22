// The server with real connections: a server on a free local port with its
// data in a temporary folder, and "apps" that hold a workspace, note their
// changes the way the app does (wb_sync::stamp) and talk through the same
// client the app uses (wb_net::Client).

use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use wb_net::{Client, Event, Msg, Person, Role, SignIn, Status};
use wb_sync::SyncMeta;
use workboard_server::testing::{wait_until, TempHome, TestServer as Server};

/// Milliseconds, like the app's change stamps.
fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

fn workspace() -> Value {
    json!({
        "workspace": "Team", "spaces": [], "members": [{"id": 1, "name": "Ann", "role": "Owner"}, {"id": 2, "name": "Bo", "role": "Member"}, {"id": 3, "name": "Cy", "role": "Member"}], "me": 1, "next_id": 1, "favorites": [], "docs": [],
        "tasks": [{"id": 100, "name": "Plan", "activity": []}, {"id": 101, "name": "Ship", "activity": []}],
        "channels": [{"id": 10, "name": "general", "kind": "Channel", "topic": "", "members": [], "messages": [{"id": 11, "author": 1, "text": "hi", "ts": 1}], "last_read": 0}],
        "extra": {"sync": {}}
    })
}

/// One app: its own workspace copy and connection.
struct App {
    data: Value,
    client: Client,
    device: String,
    status: Option<Status>,
    member: Option<u64>,
    role: Option<Role>,
    token: Option<String>,
    invites: Vec<(u64, String)>,
    people: Vec<Person>,
    denied: Vec<String>,
    /// changes in this app's copy the server turned down and put back
    put_back: Vec<String>,
    backups: Option<Vec<wb_net::Backup>>,
    restored: Vec<String>,
    /// the members online, from the last presence message
    online: Option<Vec<u64>>,
    /// the huddles going on, from the last `calls` message
    calls: Option<Vec<wb_net::LiveCall>>,
    /// (conversation, member) for each "typing" heard
    typing: Vec<(u64, u64)>,
    /// typing heard in a thread: (channel, member, thread message)
    thread_typing: Vec<(u64, u64, u64)>,
    /// each `here` heard: (member, page, pointer, bubble)
    here: Vec<(
        u64,
        Option<wb_net::HerePage>,
        Option<[f32; 2]>,
        Option<String>,
    )>,
    /// my scheduled messages, from the last `scheduled` answer
    scheduled: Option<Vec<wb_net::ScheduledMsg>>,
    /// the webhooks and commands, from the last `integrations` answer
    integrations: Option<(Vec<wb_net::HookInfo>, Vec<wb_net::CommandInfo>)>,
    /// my MCP keys and the secret of the one just made, from the last answer
    mcp: Option<(Vec<wb_net::McpKeyInfo>, Option<String>)>,
    crashes: Option<Vec<wb_net::CrashGroup>>,
    crash_reports: Option<Vec<wb_net::CrashReport>>,
    /// GitHub as the workspace has it, from the last `github` answer
    github: Option<wb_net::GithubInfo>,
    /// the GitHub sign-in page from the last `github_link`
    github_link: Option<String>,
    /// account email from the welcome, then from `account` answers
    email: Option<String>,
    /// (member, emailed to, mail error) for each invite answer
    mailed: Vec<(u64, Option<String>, Option<String>)>,
    /// every copy (whole or delta) the server sent after the welcome
    updates: Vec<Value>,
    /// roles (from Access) and copies, in the order they came
    heard: Vec<String>,
    /// my own reading state, from the last `mine` message
    mine: Option<Value>,
    /// the server's AI model, once it said it has one (None again after ai_off)
    ai_model: Option<String>,
    /// the workspace's AI key as the owner sees it, from the last ai_key answer
    ai_key: Option<Option<String>>,
    /// each AI request's answer so far, and its pieces in order
    ai_text: std::collections::HashMap<u64, Vec<String>>,
    /// AI requests answered: their error, if any
    ai_done: std::collections::HashMap<u64, Option<String>>,
}

impl App {
    /// The owner setting up an empty server with their workspace.
    fn connect(port: u16, data: Option<Value>) -> App {
        let mut d = data.unwrap();
        let mut meta = SyncMeta::default();
        wb_sync::stamp(&d, &mut meta, now());
        d["extra"]["sync"] = serde_json::to_value(&meta).unwrap();
        let me = d["me"].as_u64();
        Self::start(
            port,
            d,
            SignIn {
                claim: me,
                ..Default::default()
            },
        )
    }

    /// connect(), to an address as typed in the app.
    fn connect_at(addr: &str, mut d: Value) -> App {
        let mut meta = SyncMeta::default();
        wb_sync::stamp(&d, &mut meta, now());
        d["extra"]["sync"] = serde_json::to_value(&meta).unwrap();
        let me = d["me"].as_u64();
        Self::start_at(
            addr,
            d,
            SignIn {
                claim: me,
                ..Default::default()
            },
        )
    }

    /// Someone joining with an invite code: they take whatever the server has.
    fn join(port: u16, code: &str) -> App {
        Self::start(
            port,
            Value::Null,
            SignIn {
                invite: Some(code.to_string()),
                ..Default::default()
            },
        )
    }

    fn start(port: u16, data: Value, sign_in: SignIn) -> App {
        Self::start_at(&format!("127.0.0.1:{}", port), data, sign_in)
    }

    /// Connect to the server as typed in the app (`addr`).
    fn start_at(addr: &str, data: Value, sign_in: SignIn) -> App {
        Self::start_from(addr, data, sign_in, None)
    }

    /// `start_at`, asking for only what changed since `known` (a copy a
    /// watcher kept, `Client::resume`) when there is one.
    fn start_from(
        addr: &str,
        data: Value,
        mut sign_in: SignIn,
        known: Option<wb_net::Known>,
    ) -> App {
        if sign_in.device.is_empty() {
            sign_in.device = format!("dev{:x}", wb_sync::random_u64());
        }
        // an app of this version (`old_app` tests leave it out)
        if sign_in.app.as_deref() != Some("none") {
            sign_in.app.get_or_insert_with(|| "test".into());
            sign_in.sync.get_or_insert(wb_sync::META_V);
        } else {
            sign_in.app = None;
        }
        let device = sign_in.device.clone();
        let client = match known {
            Some(k) => Client::resume(addr, sign_in, k, Arc::new(|| {})),
            None => Client::start(addr, sign_in, Arc::new(|| {})),
        };
        App {
            data,
            client,
            device,
            status: None,
            member: None,
            role: None,
            token: None,
            invites: vec![],
            people: vec![],
            denied: vec![],
            put_back: vec![],
            backups: None,
            restored: vec![],
            online: None,
            calls: None,
            typing: vec![],
            thread_typing: vec![],
            here: vec![],
            scheduled: None,
            integrations: None,
            mcp: None,
            crashes: None,
            crash_reports: None,
            github: None,
            github_link: None,
            email: None,
            mailed: vec![],
            updates: vec![],
            heard: vec![],
            mine: None,
            ai_model: None,
            ai_key: None,
            ai_text: Default::default(),
            ai_done: Default::default(),
        }
    }

    /// Ask for an invite code for `member` and wait for it.
    fn invite(&mut self, member: u64, role: Role) -> String {
        self.client.send(Msg::CreateInvite { member, role });
        let until = Instant::now() + Duration::from_secs(10);
        while Instant::now() < until {
            self.pump();
            if let Some(i) = self.invites.iter().position(|(m, _)| *m == member) {
                return self.invites.remove(i).1;
            }
            if let Some(d) = self.denied.pop() {
                panic!("invite denied: {}", d);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("no invite code came back");
    }

    /// Wait until `cond` holds for this app's connection details.
    fn until(&mut self, what: &str, cond: impl Fn(&App) -> bool) {
        let held = wait_until(Duration::from_secs(15), Duration::from_millis(20), || {
            self.pump();
            cond(self)
        });
        if held {
            return;
        }
        panic!(
            "timed out waiting for: {} (status {:?}, role {:?}, denied {:?})",
            what, self.status, self.role, self.denied
        );
    }

    fn meta(&self) -> SyncMeta {
        serde_json::from_value(self.data["extra"]["sync"].clone()).unwrap_or_default()
    }

    fn push(&self) {
        if !self.data.is_null() {
            self.client.push(wb_sync::shareable(&self.data));
        }
    }

    /// Edit, note the change, send it.
    fn change(&mut self, f: impl FnOnce(&mut Value)) {
        f(&mut self.data);
        let mut meta = self.meta();
        wb_sync::stamp(&self.data, &mut meta, now());
        self.data["extra"]["sync"] = serde_json::to_value(&meta).unwrap();
        self.push();
    }

    /// Edit like an app from before field stamps (and before fields at
    /// their default were left out): its copy says only when each item
    /// changed.
    fn change_old(&mut self, f: impl FnOnce(&mut Value)) {
        f(&mut self.data);
        let mut meta = self.meta();
        wb_sync::stamp(&self.data, &mut meta, now());
        meta.fields.clear();
        meta.field_hashes.clear();
        meta.moved.clear();
        meta.v = 1;
        self.data["extra"]["sync"] = serde_json::to_value(&meta).unwrap();
        self.push();
    }

    fn take_in(&mut self, other: Value) {
        if self.data.is_null() {
            // joining: start from the team's copy
            self.data = other;
            let mut meta = self.meta();
            meta.hashes = wb_sync::fingerprints(&self.data);
            meta.field_hashes = wb_sync::part_hashes(&self.data);
            self.data["extra"]["sync"] = serde_json::to_value(&meta).unwrap();
        } else {
            wb_sync::merge(&mut self.data, &[other]);
        }
    }

    fn pump(&mut self) {
        for e in self.client.events() {
            match e {
                Event::Status(s) => self.status = Some(s),
                Event::Welcome {
                    snapshot,
                    member,
                    role,
                    token,
                    email,
                    hidden,
                    part,
                    ..
                } => {
                    self.member = Some(member);
                    self.email = email;
                    self.role = Some(role);
                    if token.is_some() {
                        self.token = token;
                    }
                    if let Some(s) = snapshot {
                        self.take_in(s);
                    }
                    // a reconnect: only what changed since the copy we had
                    if let Some(p) = part {
                        self.heard
                            .push(format!("caught up {}", p.to_string().len()));
                        self.take_in(p);
                    }
                    // what this person may no longer see leaves their copy (without deleting it)
                    if !self.data.is_null() {
                        wb_sync::hide(&mut self.data, &hidden);
                    }
                    // after (re)connecting the whole copy goes up
                    self.push();
                }
                Event::Update { data, hidden, .. } => {
                    self.heard.push(format!("copy {}", data.to_string().len()));
                    self.updates.push(data.clone());
                    self.take_in(data);
                    wb_sync::hide(&mut self.data, &hidden);
                }
                Event::Invite {
                    member,
                    code,
                    emailed,
                    mail_error,
                } => {
                    // like the Mac (together.rs): the answer is the only
                    // word of it this connection gets, so the code goes
                    // into the list it has
                    if let Some(p) = self.people.iter_mut().find(|p| p.member == member) {
                        p.invite = Some(code.clone());
                    }
                    self.invites.push((member, code));
                    self.mailed.push((member, emailed, mail_error));
                }
                Event::LinkCode { code, .. } => {
                    self.heard.push(format!("link code {}", code));
                }
                Event::Account(e) => self.email = Some(e),
                Event::Access { people, role } => {
                    self.heard.push(format!("role {:?}", role));
                    self.people = people;
                    self.role = Some(role);
                }
                Event::Denied(why) | Event::CallDenied { why, .. } | Event::Dropped(why) => {
                    self.denied.push(why)
                }
                Event::PutBack(why) => self.put_back.push(why),
                Event::CallToken { .. } => {}
                Event::Backups(b) => self.backups = Some(b),
                Event::Restored(n) => self.restored.push(n),
                Event::Presence(o) => self.online = Some(o),
                Event::Calls(c) => self.calls = Some(c),
                Event::Typing {
                    channel,
                    member,
                    thread: None,
                } => self.typing.push((channel, member)),
                Event::Typing {
                    channel,
                    member,
                    thread: Some(t),
                } => self.thread_typing.push((channel, member, t)),
                Event::Here {
                    member,
                    page,
                    at,
                    say,
                } => self.here.push((member, page, at, say)),
                Event::Scheduled(items) => self.scheduled = Some(items),
                Event::Mine(m) => self.mine = Some(m),
                Event::MinePart(p) => {
                    self.heard.push(format!("mine part {}", p));
                    let mut m = self.mine.take().unwrap_or_else(|| json!({}));
                    wb_sync::mine::merge(&mut m, &p);
                    self.mine = Some(m);
                }
                Event::Integrations { hooks, commands } => {
                    self.integrations = Some((hooks, commands))
                }
                Event::McpKeys { keys, token } => self.mcp = Some((keys, token)),
                Event::CrashKept(id) => self.heard.push(format!("crash kept {}", id)),
                Event::Crashes(list) => self.crashes = Some(list),
                Event::CrashDetail { reports, .. } => self.crash_reports = Some(reports),
                Event::Github(info) => self.github = Some(info),
                Event::GithubLink(url) => self.github_link = Some(url),
                Event::AiReady(model) => self.ai_model = Some(model),
                Event::AiOff => self.ai_model = None,
                Event::AiKey(hint) => self.ai_key = Some(hint),
                Event::AiText { id, text } => self.ai_text.entry(id).or_default().push(text),
                Event::AiDone { id, error } => {
                    assert!(
                        self.ai_done.insert(id, error).is_none(),
                        "one ai_done for request {id}"
                    );
                }
            }
        }
    }

    fn wait(&mut self, what: &str, cond: impl Fn(&Value) -> bool) {
        let held = wait_until(Duration::from_secs(15), Duration::from_millis(20), || {
            self.pump();
            !self.data.is_null() && cond(&self.data)
        });
        if held {
            return;
        }
        panic!(
            "timed out waiting for: {} (status {:?})\n{}",
            what, self.status, self.data
        );
    }

    fn wait_status(&mut self, want: fn(&Status) -> bool, what: &str) {
        let held = wait_until(Duration::from_secs(15), Duration::from_millis(20), || {
            self.pump();
            self.status.as_ref().is_some_and(want)
        });
        if held {
            return;
        }
        panic!(
            "timed out waiting for status {} (have {:?})",
            what, self.status
        );
    }
}

fn texts(d: &Value) -> Vec<String> {
    d["channels"][0]["messages"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|m| m["text"].as_str().unwrap_or("").to_string())
                .collect()
        })
        .unwrap_or_default()
}

fn task_names(d: &Value) -> Vec<String> {
    d["tasks"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|t| t["name"].as_str().unwrap_or("").to_string())
                .collect()
        })
        .unwrap_or_default()
}

fn say(text: &str, id: u64) -> impl FnOnce(&mut Value) + '_ {
    move |d: &mut Value| {
        d["channels"][0]["messages"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": id, "author": 1, "text": text, "ts": now()}));
    }
}

/// `say` as member `author` (a plain member can't post as someone else).
fn say_as(text: &str, id: u64, author: u64) -> impl FnOnce(&mut Value) + '_ {
    move |d: &mut Value| {
        d["channels"][0]["messages"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": id, "author": author, "text": text, "ts": now()}));
    }
}

/// A sets up an empty server with a workspace, invites B, B joins.
fn two_apps(port: u16) -> (App, App) {
    let mut a = App::connect(port, Some(workspace()));
    a.wait("A's copy on the server", |_| true);
    a.until("A is the owner", |a| a.role == Some(Role::Owner));
    let code = a.invite(2, Role::Member);
    let mut b = App::join(port, &code);
    b.wait("B gets the team's copy", |d| {
        task_names(d) == ["Plan", "Ship"]
    });
    assert_eq!(b.member, Some(2), "the code signs B in as member 2");
    (a, b)
}

/// Someone invited who signs in is a member from then on in everyone's
/// People, even from an app that leaves its own entry as it is (the
/// iPhone app); and so is someone who joined that way before and comes back.
#[test]
fn signing_in_takes_invited_off_the_person() {
    let home = TempHome::new("joined");
    let server = Server::start_at(&home, 0);
    let mut data = workspace();
    data["members"][1]["invited"] = json!(true);
    data["members"][2]["invited"] = json!(true);
    let mut a = App::connect(server.port, Some(data));
    a.until("A is the owner", |a| a.role == Some(Role::Owner));
    let invited = |d: &Value, id: u64| {
        d["members"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["id"] == id)
            .is_some_and(|m| m["invited"] == true)
    };
    a.wait("Bo and Cy invited", |d| invited(d, 2) && invited(d, 3));

    let code = a.invite(2, Role::Member);
    let mut b = App::join(server.port, &code);
    b.until("B signed in", |b| b.member == Some(2));
    b.wait("B's own copy says joined", |d| !invited(d, 2));
    a.wait("the owner sees B joined", |d| {
        !invited(d, 2) && invited(d, 3)
    });

    // Cy joined while the server didn't do this yet, and comes back with
    // the token from then
    let code = a.invite(3, Role::Member);
    let mut c = App::join(server.port, &code);
    c.until("C has a token", |c| c.token.is_some());
    let (token, device) = (c.token.clone(), c.device.clone());
    drop(c);
    a.wait("the owner sees C joined", |d| !invited(d, 3));
    // as an older server left them
    a.change(|d| {
        let m = d["members"].as_array_mut().unwrap();
        let cy = m.iter_mut().find(|m| m["id"] == 3).unwrap();
        cy["invited"] = json!(true);
    });
    b.wait("the server has Cy invited again", |d| invited(d, 3));
    let mut again = App::start(
        server.port,
        Value::Null,
        SignIn {
            token,
            device,
            ..Default::default()
        },
    );
    again.until("C back", |c| c.member == Some(3));
    a.wait("the owner sees C joined again", |d| !invited(d, 3));
    server.stop();
}

/// What `author` said in conversation `ch` that the server posted when they
/// joined (`event` "joined").
fn join_news_in(ch: Option<&Value>, author: u64) -> Vec<String> {
    ch.map(|c| {
        c["messages"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|m| m["author"] == author && m["event"] == "joined")
            .map(|m| m["text"].as_str().unwrap_or("").to_string())
            .collect()
    })
    .unwrap_or_default()
}

/// The direct message between exactly these two people.
fn dm_of(d: &Value, a: u64, b: u64) -> Option<&Value> {
    d["channels"].as_array()?.iter().find(|c| {
        let mut m: Vec<u64> = c["members"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|x| x.as_u64())
            .collect();
        m.sort_unstable();
        c["kind"] == "Direct" && m == [a.min(b), a.max(b)]
    })
}

/// Someone invited who joins says so, in their name: in #general and every
/// other channel marked default, and in a direct message with each teammate
/// who has joined (made for them). Someone still invited hears nothing, and
/// signing in again says nothing more.
#[test]
fn someone_joining_says_so_in_the_default_channels_and_to_each_teammate() {
    use workboard_server::joins::{HELLO_TEXT, JOINED_TEXT};
    let home = TempHome::new("joinnews");
    let server = Server::start_at(&home, 0);
    let mut data = workspace();
    data["members"][1]["invited"] = json!(true);
    data["members"][2]["invited"] = json!(true);
    let chans = data["channels"].as_array_mut().unwrap();
    chans.push(json!({"id": 20, "name": "random", "kind": "Channel", "topic": "", "members": [], "messages": [], "last_read": 0}));
    chans.push(json!({"id": 30, "name": "news", "kind": "Channel", "topic": "", "members": [], "messages": [], "last_read": 0, "default_channel": true}));
    let mut a = App::connect(server.port, Some(data));
    a.until("A is the owner", |a| a.role == Some(Role::Owner));
    a.wait("A's copy on the server", |d| channel(d, 30).is_some());

    let code = a.invite(2, Role::Member);
    let mut b = App::join(server.port, &code);
    b.until("B signed in", |b| b.member == Some(2));
    a.wait("Ann hears Bo joined", |d| {
        join_news_in(channel(d, 10), 2) == [JOINED_TEXT]
            && join_news_in(channel(d, 30), 2) == [JOINED_TEXT]
            && join_news_in(dm_of(d, 1, 2), 2) == [HELLO_TEXT]
    });
    assert!(
        join_news_in(channel(&a.data, 20), 2).is_empty(),
        "#random isn't a default channel"
    );
    assert!(dm_of(&a.data, 2, 3).is_none(), "Cy hasn't joined yet");
    b.wait("Bo's own copy has it", |d| {
        join_news_in(dm_of(d, 1, 2), 2) == [HELLO_TEXT]
    });

    let code = a.invite(3, Role::Member);
    let mut c = App::join(server.port, &code);
    c.until("C has a token", |c| c.token.is_some());
    let (token, device) = (c.token.clone(), c.device.clone());
    a.wait("Ann hears Cy joined", |d| {
        join_news_in(channel(d, 10), 3) == [JOINED_TEXT]
            && join_news_in(dm_of(d, 1, 3), 3) == [HELLO_TEXT]
    });
    b.wait("so does Bo", |d| {
        join_news_in(dm_of(d, 2, 3), 3) == [HELLO_TEXT]
    });
    drop(c);
    let mut again = App::start(
        server.port,
        Value::Null,
        SignIn {
            token,
            device,
            ..Default::default()
        },
    );
    again.until("C back", |c| c.member == Some(3));
    round_trip(&mut b, &mut a, "after Cy came back", 3040);
    assert_eq!(join_news_in(channel(&a.data, 10), 3), [JOINED_TEXT]);
    assert_eq!(join_news_in(dm_of(&a.data, 1, 3), 3), [HELLO_TEXT]);
    server.stop();
}

/// Another device of `a`'s person, signed in with a code `a` shows (the
/// phone link), holding the team's copy.
fn second_device(port: u16, a: &mut App) -> App {
    a.client.send(Msg::CreateLinkCode);
    a.until("a link code", |a| {
        a.heard.iter().any(|h| h.starts_with("link code "))
    });
    let code = a
        .heard
        .iter()
        .find_map(|h| h.strip_prefix("link code "))
        .unwrap()
        .to_string();
    let mut phone = App::start(
        port,
        Value::Null,
        SignIn {
            link_code: Some(code),
            ..Default::default()
        },
    );
    phone.wait("the second device gets the copy", |_| true);
    assert_eq!(phone.member, a.member, "the same person");
    phone
}

/// A person's reading state and notification choices go to their other
/// devices, never to anyone else, and stay on the server over a restart.
#[test]
fn my_reading_state_reaches_my_other_devices_only() {
    use wb_sync::mine::{collect, resolve, MineView};
    let home = TempHome::new("mine");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b) = two_apps(server.port);
    let mut phone = second_device(server.port, &mut a);
    // every connection hears what the server keeps right after welcome
    a.until("A's state", |a| a.mine.is_some());
    phone.until("the phone's state", |p| p.mine.is_some());
    b.until("B's state", |b| b.mine.is_some());
    assert!(resolve(phone.mine.as_ref().unwrap())
        .inbox_cleared
        .is_empty());

    // the Mac clears an Inbox row, reads #general and mutes notifications
    let mut mac = MineView::default();
    mac.inbox_cleared.insert("100:5:2".into());
    mac.read.insert(10, 1);
    mac.settings
        .insert("muted_until".into(), json!(4_000_000_000i64));
    let sent = collect(&mac, &json!({}), now());
    a.client.send(Msg::Mine { data: sent.clone() });
    phone.until("the phone gets the Mac's state", |p| {
        let v = resolve(p.mine.as_ref().unwrap());
        v.inbox_cleared.contains("100:5:2")
            && v.read.get(&10) == Some(&1)
            && v.settings.get("muted_until") == Some(&json!(4_000_000_000i64))
    });

    // the phone puts the row back and marks a reply read
    let mut on_phone = resolve(phone.mine.as_ref().unwrap());
    on_phone.inbox_cleared.clear();
    on_phone.replies_read.insert("chat:10:11".into());
    let known = phone.mine.clone().unwrap();
    phone.client.send(Msg::Mine {
        data: collect(&on_phone, &known, now() + 1),
    });
    a.until("the Mac gets the phone's change", |a| {
        let v = resolve(a.mine.as_ref().unwrap());
        v.inbox_cleared.is_empty() && v.replies_read.contains("chat:10:11")
    });

    // someone else never hears any of it
    b.change(say_as("ping", 3100, 2));
    a.wait("B's message at A", |d| {
        texts(d).contains(&"ping".to_string())
    });
    b.pump();
    assert_eq!(
        resolve(b.mine.as_ref().unwrap()),
        MineView::default(),
        "B's own state stays empty"
    );

    // a device that is behind is told what it lacks
    let stale = collect(&MineView::default(), &json!({}), 1);
    a.mine = None;
    a.client.send(Msg::Mine { data: stale });
    a.until("the server answers with what it keeps", |a| {
        a.mine
            .as_ref()
            .is_some_and(|m| resolve(m).replies_read.contains("chat:10:11"))
    });

    let (token, device) = (phone.token.clone(), phone.device.clone());
    drop(a);
    drop(b);
    drop(phone);
    server.stop();
    let server = Server::start_at(&home, 0);
    let mut again = App::start(
        server.port,
        Value::Null,
        SignIn {
            token,
            device,
            ..Default::default()
        },
    );
    again.until("kept over a restart", |p| {
        p.mine
            .as_ref()
            .is_some_and(|m| resolve(m).replies_read.contains("chat:10:11"))
    });
    server.stop();
}

/// My favorites (the sidebar's and starred items) go to my other devices
/// and to nobody else, item by item: what each device stars stays, and
/// un-starring on one holds on the others.
#[test]
fn my_favorites_reach_my_other_devices_only() {
    use wb_sync::mine::{collect, resolve, sendable, split, MineView, COLLECTED, MAX_SEND};
    let home = TempHome::new("mine-favorites");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b) = two_apps(server.port);
    let mut phone = second_device(server.port, &mut a);
    a.until("A's state", |a| a.mine.is_some());
    phone.until("the phone's state", |p| p.mine.is_some());
    b.until("B's state", |b| b.mine.is_some());

    // the Mac's favorites: a List and a task, there before it ever agreed
    let mut mac = MineView::default();
    mac.favorites = vec![r#"{"List":7}"#.into()];
    mac.starred = vec!["task:5".into()];
    let mac_known = collect(&mac, a.mine.as_ref().unwrap(), now());
    for p in split(&mac_known, MAX_SEND) {
        assert!(p.get(COLLECTED).is_none(), "what stays on the Mac");
        a.client.send(Msg::Mine { data: p });
    }
    phone.until("the phone gets the Mac's favorites", |p| {
        let v = resolve(p.mine.as_ref().unwrap());
        v.favorites == [r#"{"List":7}"#] && v.starred == ["task:5"]
    });

    // the phone takes them in, then un-stars the List and stars a doc
    let theirs = phone.mine.clone().unwrap();
    let mut on_phone = resolve(&theirs);
    let phone_known = collect(&on_phone, &theirs, now());
    on_phone.favorites.clear();
    on_phone.starred.push("doc:3".into());
    let sent = collect(&on_phone, &phone_known, now() + 1);
    phone.client.send(Msg::Mine {
        data: sendable(&sent),
    });
    a.until("the Mac gets the phone's changes", |a| {
        let v = resolve(a.mine.as_ref().unwrap());
        v.favorites.is_empty() && v.starred == ["task:5", "doc:3"]
    });

    // someone else never hears any of it
    b.change(say_as("ping", 3100, 2));
    a.wait("B's message at A", |d| {
        texts(d).contains(&"ping".to_string())
    });
    b.pump();
    let theirs = resolve(b.mine.as_ref().unwrap());
    assert!(theirs.favorites.is_empty() && theirs.starred.is_empty());
    assert!(!b.mine.as_ref().unwrap().to_string().contains("task:5"));
    server.stop();
}

/// A scheduled message waits on the server, then goes out as its writer's
/// (for everyone, even with the writer gone); one taken back never does.
#[test]
fn scheduled_messages_go_out_at_their_time_from_the_server() {
    let home = TempHome::new("schedule");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b) = two_apps(server.port);
    let now = now() / 1000;
    let item = |id: u64, text: &str, at: i64| wb_net::ScheduledMsg {
        id,
        channel: 10,
        parent: None,
        text: text.into(),
        at,
        mentions: vec![],
    };
    b.client.send(Msg::Schedule {
        item: item(7001, "good morning", now + 2),
    });
    b.until("the list comes back", |b| {
        b.scheduled.as_ref().is_some_and(|l| l.len() == 1)
    });
    b.client.send(Msg::Schedule {
        item: item(7002, "never mind", now + 2),
    });
    b.until("two waiting", |b| {
        b.scheduled.as_ref().is_some_and(|l| l.len() == 2)
    });
    b.client.send(Msg::Unschedule { id: 7002 });
    b.until("one left", |b| {
        b.scheduled.as_ref().is_some_and(|l| l.len() == 1)
    });
    // a conversation that isn't there is turned down
    b.client.send(Msg::Schedule {
        item: wb_net::ScheduledMsg {
            channel: 999,
            ..item(7003, "nowhere", now + 2)
        },
    });
    b.until("turned down", |b| !b.denied.is_empty());
    // the writer goes away; it still goes out, as theirs
    drop(b);
    a.wait("the scheduled message at A", |d| {
        texts(d).contains(&"good morning".to_string())
    });
    let m = a.data["channels"][0]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == 7001)
        .unwrap()
        .clone();
    assert_eq!(m["author"], 2);
    std::thread::sleep(Duration::from_millis(1500));
    assert!(!texts(&a.data).contains(&"never mind".to_string()));
    assert!(workboard_server::load_saved(&home)
        .unwrap()
        .scheduled
        .is_empty());
}

#[test]
fn a_chat_message_from_a_reaches_b() {
    let home = TempHome::new("chat");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b) = two_apps(server.port);
    a.change(say("hello from A", 2001));
    b.wait("A's message at B", |d| {
        texts(d).contains(&"hello from A".to_string())
    });
    b.change(say_as("and from B", 3001, 2));
    a.wait("B's answer at A", |d| {
        texts(d).ends_with(&["hello from A".to_string(), "and from B".to_string()])
    });
    server.stop();
}

#[test]
fn edits_to_different_tasks_at_once_both_stay() {
    let home = TempHome::new("edits");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b) = two_apps(server.port);
    // both edit before seeing the other's change
    a.change(|d| d["tasks"][0]["name"] = json!("Plan (A)"));
    b.change(|d| d["tasks"][1]["name"] = json!("Ship (B)"));
    let both = |d: &Value| task_names(d) == ["Plan (A)", "Ship (B)"];
    a.wait("both edits at A", both);
    b.wait("both edits at B", both);
    server.stop();
}

#[test]
fn a_task_deleted_by_a_does_not_come_back_from_b() {
    let home = TempHome::new("delete");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b) = two_apps(server.port);
    a.change(|d| {
        d["tasks"]
            .as_array_mut()
            .unwrap()
            .retain(|t| t["id"] != 101);
    });
    b.wait("delete reaches B", |d| task_names(d) == ["Plan"]);
    // B keeps working and sends its whole copy again
    b.change(say_as("still here", 3002, 2));
    a.wait("B's message at A", |d| {
        texts(d).contains(&"still here".to_string())
    });
    assert_eq!(task_names(&a.data), ["Plan"], "the task stays deleted");
    // and a late, stale copy from before the delete doesn't bring it back either
    let mut stale = workspace();
    let mut meta = SyncMeta::default();
    wb_sync::stamp(&stale, &mut meta, now() - 100_000);
    stale["extra"]["sync"] = serde_json::to_value(&meta).unwrap();
    b.client.push(stale);
    b.change(say_as("after the stale copy", 3003, 2));
    a.wait("message after the stale copy", |d| {
        texts(d).contains(&"after the stale copy".to_string())
    });
    assert_eq!(task_names(&a.data), ["Plan"]);
    server.stop();
}

#[test]
fn the_team_copy_survives_a_server_restart() {
    let home = TempHome::new("restart");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b) = two_apps(server.port);
    a.change(say("before the restart", 2002));
    b.wait("message at B", |d| {
        texts(d).contains(&"before the restart".to_string())
    });
    let (a_token, a_device) = (a.token.clone(), a.device.clone());
    drop(a);
    drop(b);
    server.stop();
    assert!(
        home.join(workboard_server::WORKSPACE_FILE).is_file(),
        "saved when the server stopped"
    );

    let server = Server::start_at(&home, 0);
    // A's computer signs in again with its token
    let mut c = App::start(
        server.port,
        Value::Null,
        SignIn {
            token: a_token,
            device: a_device,
            ..Default::default()
        },
    );
    c.wait("the copy is still there", |d| {
        texts(d).contains(&"before the restart".to_string()) && task_names(d) == ["Plan", "Ship"]
    });
    server.stop();
}

#[test]
fn messages_written_while_disconnected_merge_after_reconnecting() {
    let home = TempHome::new("offline");
    let server = Server::start_at(&home, 0);
    let port = server.port;
    let (mut a, mut b) = two_apps(port);
    a.change(say("online", 2003));
    b.wait("online message at B", |d| {
        texts(d).contains(&"online".to_string())
    });

    server.stop();
    a.wait_status(
        |s| matches!(s, Status::Reconnecting(_)),
        "A notices the server is gone",
    );
    b.wait_status(
        |s| matches!(s, Status::Reconnecting(_)),
        "B notices the server is gone",
    );
    // both keep working on their own
    a.change(say("written offline by A", 2004));
    b.change(|d| d["tasks"][0]["name"] = json!("Plan (offline B)"));

    let server = Server::start_at(&home, port);
    a.wait_status(|s| *s == Status::Connected, "A reconnects by itself");
    b.wait("A's offline message at B", |d| {
        texts(d).contains(&"written offline by A".to_string())
    });
    a.wait("B's offline edit at A", |d| {
        task_names(d)[0] == "Plan (offline B)"
    });
    server.stop();
}

#[test]
fn everyone_sees_who_is_connected() {
    let home = TempHome::new("presence");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b) = two_apps(server.port);
    b.until("B sees A and itself online", |b| {
        b.online.as_deref() == Some(&[1, 2])
    });
    a.until("A hears B came online", |a| {
        a.online.as_deref() == Some(&[1, 2])
    });
    drop(b);
    a.until("A hears B went away", |a| a.online.as_deref() == Some(&[1]));
    server.stop();
}

#[test]
fn typing_reaches_only_the_others_who_see_the_conversation() {
    let home = TempHome::new("typing");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b) = two_apps(server.port);
    let code = a.invite(3, Role::Member);
    let mut c = App::join(server.port, &code);
    c.wait("C gets the team's copy", |d| {
        task_names(d) == ["Plan", "Ship"]
    });
    // a direct message between A and B
    a.change(|d| {
        d["channels"].as_array_mut().unwrap().push(json!({
            "id": 20, "name": "", "kind": "Direct", "topic": "", "members": [1, 2],
            "messages": [], "last_read": 0
        }))
    });
    b.wait("the DM at B", |d| {
        d["channels"].as_array().unwrap().len() == 2
    });
    // typing in the DM, then in #general
    let typing = |channel| Msg::Typing {
        channel,
        member: None,
        thread: None,
    };
    a.client.send(typing(20));
    a.client.send(typing(10));
    b.until("B hears A typing in both", |b| {
        b.typing == [(20, 1), (10, 1)]
    });
    c.until("C hears A typing in #general", |c| !c.typing.is_empty());
    assert_eq!(c.typing, [(10, 1)], "C isn't in the DM");
    // sent again right away it isn't passed on twice; nobody hears their own
    a.client.send(typing(10));
    b.client.send(typing(10));
    a.until("A hears B", |a| !a.typing.is_empty());
    assert_eq!(a.typing, [(10, 2)], "A doesn't hear its own typing");
    c.until("C hears B", |c| c.typing.len() == 2);
    assert_eq!(c.typing, [(10, 1), (10, 2)]);
    // a conversation that isn't there or that B isn't in goes nowhere
    a.change(|d| {
        d["channels"].as_array_mut().unwrap().push(json!({
            "id": 30, "name": "", "kind": "Direct", "topic": "", "members": [1, 3],
            "messages": [], "last_read": 0
        }))
    });
    c.wait("the A-C DM at C", |d| {
        d["channels"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["id"] == 30)
    });
    b.client.send(typing(30));
    b.client.send(typing(99));
    b.client.send(typing(20));
    a.until("A hears B in their DM", |a| a.typing.len() == 2);
    assert_eq!(a.typing, [(10, 2), (20, 2)]);
    std::thread::sleep(Duration::from_millis(300));
    c.pump();
    assert_eq!(
        c.typing,
        [(10, 1), (10, 2)],
        "B can't type into A and C's DM"
    );
    // typing in a thread of #general goes on with the thread, right after
    // typing in the channel itself (another place, so not held back)
    a.client.send(Msg::Typing {
        channel: 10,
        member: None,
        thread: Some(77),
    });
    b.until("B hears A in the thread", |b| !b.thread_typing.is_empty());
    assert_eq!(b.thread_typing, [(10, 1, 77)]);
    server.stop();
}

/// Who is in which huddle reaches everyone, with the conversation only for
/// those who see it; it goes when its app leaves the huddle or closes.
#[test]
fn everyone_hears_who_is_in_a_huddle_and_where_if_they_see_it() {
    let home = TempHome::new("calls");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b) = two_apps(server.port);
    let call = |channel: Option<u64>, members: &[u64]| wb_net::LiveCall {
        channel,
        members: members.to_vec(),
    };
    let call_in = |channel| Msg::CallIn { channel };
    b.until("B hears no huddle going on", |b| {
        b.calls.as_deref() == Some(&[])
    });
    // a direct message between A and B
    a.change(|d| {
        d["channels"].as_array_mut().unwrap().push(json!({
            "id": 20, "name": "", "kind": "Direct", "topic": "", "members": [1, 2],
            "messages": [], "last_read": 0
        }))
    });
    b.wait("the DM at B", |d| {
        d["channels"].as_array().unwrap().len() == 2
    });
    // A in #general's huddle, B in their DM's: both hear both
    a.client.send(call_in(Some(10)));
    b.client.send(call_in(Some(20)));
    let both = [call(Some(10), &[1]), call(Some(20), &[2])];
    a.until("A hears both huddles", |a| {
        a.calls.as_deref() == Some(&both)
    });
    b.until("B hears both huddles", |b| {
        b.calls.as_deref() == Some(&both)
    });
    // C, who isn't in the DM, hears right after welcome that B is in a
    // huddle, not where; and can't say it is in that one, or in one that
    // isn't there
    let code = a.invite(3, Role::Member);
    let mut c = App::join(server.port, &code);
    let for_c = [call(None, &[2]), call(Some(10), &[1])];
    c.until("C hears B in a huddle it can't see", |c| {
        c.calls.as_deref() == Some(&for_c)
    });
    c.client.send(call_in(Some(20)));
    c.client.send(call_in(Some(99)));
    std::thread::sleep(Duration::from_millis(300));
    // A leaves (after C's words, so B has heard all before it)
    a.client.send(call_in(None));
    b.until("B hears A left", |b| {
        b.calls.as_deref() == Some(&[call(Some(20), &[2])])
    });
    // B's app closes: nobody is in a huddle
    drop(b);
    a.until("A hears B's huddle ended", |a| {
        a.calls.as_deref() == Some(&[])
    });
    c.until("C hears it too", |c| c.calls.as_deref() == Some(&[]));
    server.stop();
}

#[test]
fn pointers_reach_only_the_others_who_see_the_page() {
    let home = TempHome::new("here");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b) = two_apps(server.port);
    // A's private doc page, which B doesn't get, and one everyone sees
    a.change(|d| {
        let docs = d["docs"].as_array_mut().unwrap();
        docs.push(json!({"id": 40, "owner": 1, "private": true, "title": "Secret", "body": ""}));
        docs.push(json!({"id": 41, "owner": 1, "private": false, "title": "Open", "body": ""}));
    });
    b.wait("the open page at B", |d| {
        d["docs"].as_array().unwrap().iter().any(|p| p["id"] == 41)
    });
    let page = |kind: &str, id| wb_net::HerePage {
        kind: kind.into(),
        id,
    };
    let here = |p: Option<wb_net::HerePage>, at: Option<[f32; 2]>, say: Option<&str>| Msg::Here {
        member: None,
        page: p,
        at,
        say: say.map(String::from),
    };
    // A on a whiteboard, with a bubble far longer than allowed
    a.client.send(here(
        Some(page(wb_net::HERE_WHITEBOARD, 50)),
        Some([10.0, 20.0]),
        Some("  hello there, this is a much too long line  "),
    ));
    b.until("B sees A's pointer", |b| !b.here.is_empty());
    let (who, p, at, say) = b.here[0].clone();
    assert_eq!(
        (who, p, at),
        (
            1,
            Some(page(wb_net::HERE_WHITEBOARD, 50)),
            Some([10.0, 20.0])
        )
    );
    assert_eq!(
        say.as_deref(),
        Some("hello there, this is a much to"),
        "trimmed and cut to {} characters",
        wb_net::SAY_MAX
    );
    // B's pointer reaches A; nobody hears their own
    b.client.send(here(
        Some(page(wb_net::HERE_DOC, 41)),
        Some([1.0, 2.0]),
        None,
    ));
    a.until("A sees B on the open page", |a| !a.here.is_empty());
    assert_eq!(
        a.here[0],
        (2, Some(page(wb_net::HERE_DOC, 41)), Some([1.0, 2.0]), None)
    );
    // A on its private page: B hears nothing of it; B can't say it's there
    a.client.send(here(
        Some(page(wb_net::HERE_DOC, 40)),
        Some([3.0, 3.0]),
        None,
    ));
    b.client.send(here(
        Some(page(wb_net::HERE_DOC, 40)),
        Some([4.0, 4.0]),
        None,
    ));
    // then A leaves (after the private page, so B has heard all before it)
    a.client.send(here(None, None, None));
    b.until("B hears A left", |b| b.here.len() == 2);
    assert_eq!(b.here[1], (1, None, None, None), "{:?}", b.here);
    std::thread::sleep(Duration::from_millis(300));
    a.pump();
    assert_eq!(
        a.here.len(),
        1,
        "B's word about the private page goes nowhere: {:?}",
        a.here
    );
    // A on the open page again, then its app closes: B hears it left
    a.client
        .send(here(Some(page(wb_net::HERE_DOC, 41)), None, None));
    b.until("B sees A back", |b| b.here.len() == 3);
    drop(a);
    b.until("B hears A's app closed", |b| b.here.len() == 4);
    assert_eq!(b.here[3], (1, None, None, None));
    server.stop();
}

#[test]
fn only_invited_people_get_in_and_only_admins_invite() {
    let home = TempHome::new("access");
    let server = Server::start_at(&home, 0);
    let port = server.port;
    let (mut a, mut b) = two_apps(port);

    // no code, or a used code: refused, and the app stops trying
    let mut x = App::start(port, Value::Null, SignIn::default());
    x.wait_status(|s| matches!(s, Status::Refused(_)), "no code is refused");
    let mut y = App::start(
        port,
        Value::Null,
        SignIn {
            claim: Some(9),
            ..Default::default()
        },
    );
    y.wait_status(
        |s| matches!(s, Status::Refused(_)),
        "claiming a server that has a workspace is refused",
    );

    // a member can't invite; after the owner makes them admin they can
    b.client.send(Msg::CreateInvite {
        member: 3,
        role: Role::Member,
    });
    b.until("member denied", |b| !b.denied.is_empty());
    b.denied.clear();
    a.client.send(Msg::SetRole {
        member: 2,
        role: Role::Admin,
    });
    b.until("B learns it is admin", |b| b.role == Some(Role::Admin));
    b.wait("B's name shows Admin", |d| {
        d["members"][1]["role"] == "Admin"
    });
    let code = b.invite(3, Role::Member);
    let mut c = App::join(port, &code);
    c.wait("C joins", |d| task_names(d).len() == 2);
    assert_eq!((c.member, c.role), (Some(3), Some(Role::Member)));
    let mut z = App::join(port, &code);
    z.wait_status(|s| matches!(s, Status::Refused(_)), "a code works once");

    // nobody takes the owner's place or access
    b.client.send(Msg::Revoke { member: 1 });
    b.until("owner can't be removed", |b| {
        b.denied.iter().any(|d| d.contains("owner"))
    });
    b.denied.clear();
    b.client.send(Msg::CreateInvite {
        member: 1,
        role: Role::Member,
    });
    b.until("an admin can't make a code for the owner", |b| {
        b.denied.iter().any(|d| d.contains("Only the owner"))
    });
    // and doesn't see one the owner made for their own second computer
    let owner_code = a.invite(1, Role::Member);
    a.until("the owner sees their code", |a| {
        a.people
            .iter()
            .any(|p| p.member == 1 && p.invite.as_deref() == Some(owner_code.as_str()))
    });
    b.client.send(Msg::AccessList);
    b.until("B's list", |b| b.people.iter().any(|p| p.member == 1));
    assert!(
        b.people.iter().all(|p| p.member != 1 || p.invite.is_none()),
        "the owner's code stays hidden from admins"
    );

    // the owner sees everyone and removes C: C is signed out at once and its token stops working
    a.client.send(Msg::AccessList);
    a.until("people list", |a| {
        a.people.iter().any(|p| p.member == 3 && p.devices == 1)
    });
    let (c_token, c_device) = (c.token.clone(), c.device.clone());
    assert!(c_token.is_some());
    a.client.send(Msg::Revoke { member: 3 });
    c.wait_status(|s| matches!(s, Status::Refused(_)), "C is signed out");
    let mut c2 = App::start(
        port,
        Value::Null,
        SignIn {
            token: c_token,
            device: c_device,
            ..Default::default()
        },
    );
    c2.wait_status(
        |s| matches!(s, Status::Refused(_)),
        "C's token no longer works",
    );
    a.until("C gone from the list", |a| {
        a.people.iter().any(|p| p.member == 3 && p.devices == 0)
    });

    // removing an admin's access also takes back admin rights
    a.client.send(Msg::Revoke { member: 2 });
    b.wait_status(|s| matches!(s, Status::Refused(_)), "B is signed out");
    a.until("B is a plain member again", |a| {
        a.people
            .iter()
            .any(|p| p.member == 2 && p.role == Role::Member && p.devices == 0)
    });
    a.wait("B's role label is back to Member", |d| {
        d["members"][1]["role"] == "Member"
    });
    server.stop();
}

fn http_get(port: u16, path: &str) -> (String, Vec<u8>) {
    http_get_with(port, path, "Host: x\r\n")
}

/// http_get with these header lines (each ending in \r\n) in place of "Host: x".
fn http_get_with(port: u16, path: &str, headers: &str) -> (String, Vec<u8>) {
    use std::io::{Read, Write};
    let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.write_all(
        format!(
            "GET {} HTTP/1.1\r\n{}Connection: close\r\n\r\n",
            path, headers
        )
        .as_bytes(),
    )
    .unwrap();
    let mut out = vec![];
    s.read_to_end(&mut out).unwrap();
    let split = out.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    (
        String::from_utf8_lossy(&out[..split]).to_string(),
        out[split + 4..].to_vec(),
    )
}

#[test]
fn the_privacy_policy_page_is_served_to_anyone() {
    let home = TempHome::new("privacy");
    let server = Server::start_at(&home, 0);
    // no sign-in, and from the internet too (App Store Connect links here)
    for headers in [
        "Host: x\r\n",
        "Host: wb.example\r\nCF-Connecting-IP: 1.2.3.4\r\n",
    ] {
        let (head, body) = http_get_with(server.port, "/privacy", headers);
        assert!(head.starts_with("HTTP/1.1 200"), "{}", head);
        assert!(head.to_ascii_lowercase().contains("text/html"), "{}", head);
        let body = String::from_utf8(body).unwrap();
        assert!(body.contains("개인정보 처리방침"));
        assert!(body.contains("Privacy Policy"));
    }
}

#[test]
fn the_web_app_is_served_from_the_web_folder() {
    let home = TempHome::new("webapp");
    let server = Server::start_at(&home, 0);
    // not put there yet: the page says so
    let (head, body) = http_get(server.port, "/app/");
    assert!(head.starts_with("HTTP/1.1 404"), "{}", head);
    assert!(String::from_utf8_lossy(&body).contains("isn't on this server yet"));
    std::fs::create_dir_all(home.join("web/fonts")).unwrap();
    std::fs::write(home.join("web/index.html"), "<html>app</html>").unwrap();
    std::fs::write(home.join("web/workboard_bg.wasm"), [0u8, 97, 115, 109]).unwrap();
    std::fs::write(home.join("web/fonts/Pretendard-Regular.otf"), [1u8, 2]).unwrap();
    std::fs::write(home.join("web/notes.doc"), "no").unwrap();
    std::fs::write(home.join("server-secret.html"), "no").unwrap();
    // the server's address alone, and /app, lead to the page
    let (head, _) = http_get(server.port, "/");
    assert!(head.starts_with("HTTP/1.1 302"), "{}", head);
    assert!(head.to_lowercase().contains("location: /app/"), "{}", head);
    let (head, _) = http_get(server.port, "/app");
    assert!(head.to_lowercase().contains("location: /app/"), "{}", head);
    let (head, body) = http_get(server.port, "/app/");
    assert!(head.starts_with("HTTP/1.1 200"), "{}", head);
    assert!(head.to_lowercase().contains("content-type: text/html"));
    assert_eq!(body, b"<html>app</html>");
    // a browser compiles the app as it arrives only with this type
    let (head, body) = http_get(server.port, "/app/workboard_bg.wasm");
    assert!(head.starts_with("HTTP/1.1 200"), "{}", head);
    assert!(
        head.to_lowercase()
            .contains("content-type: application/wasm"),
        "{}",
        head
    );
    assert_eq!(body, [0u8, 97, 115, 109]);
    let (head, body) = http_get(server.port, "/app/fonts/Pretendard-Regular.otf");
    assert!(head.starts_with("HTTP/1.1 200"), "{}", head);
    assert_eq!(body, [1u8, 2]);
    // the same file isn't sent twice: the browser asks with its tag
    let tag = head
        .lines()
        .find_map(|l| l.to_lowercase().strip_prefix("etag: ").map(str::to_string))
        .expect("an etag");
    let (head, body) = http_get_with(
        server.port,
        "/app/fonts/Pretendard-Regular.otf",
        &format!("Host: x\r\nIf-None-Match: {}\r\n", tag),
    );
    assert!(head.starts_with("HTTP/1.1 304"), "{}", head);
    assert!(body.is_empty());
    // nothing else in the folder, nothing outside it
    for path in [
        "/app/notes.doc",
        "/app/../server-secret.html",
        "/app/..%2Fserver-secret.html",
        "/app/%2e%2e/server-secret.html",
        "/app/.hidden.html",
        "/app/fonts/",
        "/app/workspace.json",
    ] {
        let (head, _) = http_get(server.port, path);
        assert!(head.starts_with("HTTP/1.1 404"), "{} -> {}", path, head);
    }
    server.stop();
}

#[test]
fn app_updates_are_served_from_the_updates_folder() {
    let home = TempHome::new("updates");
    let server = Server::start_at(&home, 0);
    // nothing published yet
    let (head, _) = http_get(server.port, "/updates/appcast.xml");
    assert!(head.starts_with("HTTP/1.1 404"), "{}", head);
    std::fs::create_dir_all(home.join("updates")).unwrap();
    std::fs::write(home.join("updates/appcast.xml"), "<rss/>").unwrap();
    std::fs::write(
        home.join("updates/Workboard-9.9.9-arm64.zip"),
        [0u8, 1, 2, 255],
    )
    .unwrap();
    std::fs::write(home.join("server-secret.zip"), "no").unwrap();
    let (head, body) = http_get(server.port, "/updates/appcast.xml");
    assert!(head.starts_with("HTTP/1.1 200"), "{}", head);
    assert!(
        head.to_lowercase()
            .contains("content-type: application/xml"),
        "{}",
        head
    );
    assert_eq!(body, b"<rss/>");
    let (head, body) = http_get(server.port, "/updates/Workboard-9.9.9-arm64.zip");
    assert!(head.starts_with("HTTP/1.1 200"), "{}", head);
    assert_eq!(body, [0u8, 1, 2, 255]);
    // nothing outside the folder, and not the team's data
    for path in [
        "/updates/..%2Fserver-secret.zip",
        "/updates/../server-secret.zip",
        "/updates/%2e%2e%2fworkspace.json",
        "/updates/workspace.json",
    ] {
        let (head, _) = http_get(server.port, path);
        assert!(head.starts_with("HTTP/1.1 404"), "{} -> {}", path, head);
    }
    server.stop();
}

#[test]
fn download_links_always_give_the_newest_app() {
    let home = TempHome::new("downloads");
    let server = Server::start_at(&home, 0);
    // nothing published yet: a page that says so, for either computer
    for (path, os) in [("/download/mac", "Mac"), ("/download/windows", "Windows")] {
        let (head, body) = http_get(server.port, path);
        assert!(head.starts_with("HTTP/1.1 200"), "{} -> {}", path, head);
        assert!(head.to_lowercase().contains("text/html"), "{}", head);
        let body = String::from_utf8(body).unwrap();
        assert!(
            body.contains(&format!("No Workboard for {} yet", os)),
            "{}",
            body
        );
    }
    let updates = home.join("updates");
    std::fs::create_dir_all(&updates).unwrap();
    for name in [
        "appcast.xml",
        "Workboard-0.1.9-arm64.zip",
        "Workboard-0.1.10-arm64.zip",
        "Workboard-0.1.2-arm64.zip",
    ] {
        std::fs::write(updates.join(name), name).unwrap();
    }
    // the newest by number, under its own name so it's saved with the version
    let (head, _) = http_get(server.port, "/download/mac");
    assert!(head.starts_with("HTTP/1.1 302"), "{}", head);
    let lower = head.to_lowercase();
    assert!(
        lower.contains("location: /updates/workboard-0.1.10-arm64.zip"),
        "{}",
        head
    );
    assert!(lower.contains("cache-control: no-store"), "{}", head);
    let (head, body) = http_get(server.port, "/updates/Workboard-0.1.10-arm64.zip");
    assert!(head.starts_with("HTTP/1.1 200"), "{}", head);
    assert_eq!(body, b"Workboard-0.1.10-arm64.zip");
    // a DMG of the newest version goes first: it opens on any Mac however
    // the person unpacks downloads
    std::fs::write(updates.join("Workboard-0.1.10-arm64.dmg"), "dmg").unwrap();
    let (head, _) = http_get(server.port, "/download/mac");
    assert!(
        head.to_lowercase()
            .contains("location: /updates/workboard-0.1.10-arm64.dmg"),
        "{}",
        head
    );
    let (head, body) = http_get(server.port, "/updates/Workboard-0.1.10-arm64.dmg");
    assert!(head.starts_with("HTTP/1.1 200"), "{}", head);
    assert!(
        head.to_lowercase()
            .contains("content-type: application/x-apple-diskimage"),
        "{}",
        head
    );
    assert_eq!(body, b"dmg");
    // the Mac zip is not the Windows one
    let (head, body) = http_get(server.port, "/download/windows");
    assert!(head.starts_with("HTTP/1.1 200"), "{}", head);
    assert!(String::from_utf8(body)
        .unwrap()
        .contains("No Workboard for Windows yet"));
    std::fs::write(updates.join("Workboard-0.1.11-windows-x64.zip"), "w").unwrap();
    let (head, _) = http_get(server.port, "/download/windows");
    assert!(head.starts_with("HTTP/1.1 302"), "{}", head);
    assert!(
        head.to_lowercase()
            .contains("location: /updates/workboard-0.1.11-windows-x64.zip"),
        "{}",
        head
    );
    let (head, _) = http_get(server.port, "/download/linux");
    assert!(head.starts_with("HTTP/1.1 404"), "{}", head);
    server.stop();
}

#[test]
fn email_invite_cli_creates_member_and_reaches_connected_apps() {
    let home = TempHome::new("email-invite-cli");
    let server = Server::start_at(&home, 0);
    let mut owner = App::connect(server.port, Some(workspace()));
    owner.until("owner ready", |a| a.role == Some(Role::Owner));
    owner.wait("workspace ready", |d| d["workspace"] == "Team");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_workboard-server"))
        .args(["invite-email", "new.member@example.test", "--home"])
        .arg(&home)
        .output()
        .unwrap();
    assert!(output.status.success(), "invite-email must succeed");
    owner.wait("new member broadcast", |d| {
        d["members"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["email"] == "new.member@example.test")
    });
    let member = owner.data["members"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["email"] == "new.member@example.test")
        .unwrap();
    let id = member["id"].as_u64().unwrap();
    assert_eq!(member["role"], "Member");
    assert_eq!(member["invited"], true);
    assert!(member["color"].is_array());
    assert!(owner.data["channels"][0]["members"]
        .as_array()
        .unwrap()
        .contains(&json!(id)));
    let saved = workboard_server::load_saved(&home).unwrap();
    let code = saved
        .open_invite(id, now())
        .expect("persisted invite")
        .clone();
    assert_eq!(saved.role_of(id), Role::Member);
    assert_eq!(saved.invites[&code].role, Role::Member);
    let disk: Value = serde_json::from_str(
        &std::fs::read_to_string(home.join(workboard_server::WORKSPACE_FILE)).unwrap(),
    )
    .unwrap();
    assert!(disk["members"]
        .as_array()
        .unwrap()
        .iter()
        .any(|m| m["id"] == id));
    drop(owner);
    server.stop();
    let restarted = Server::start_at(&home, 0);
    let mut joined = App::join(restarted.port, &code);
    joined.until("member after restart", |a| {
        a.member == Some(id) && a.role == Some(Role::Member)
    });
    assert!(joined.data["members"]
        .as_array()
        .unwrap()
        .iter()
        .any(|m| m["id"] == id));
    let mut reused = App::join(restarted.port, &code);
    reused.until("code works only once", |a| {
        matches!(a.status, Some(Status::Refused(_)))
    });
    drop((joined, reused));
    restarted.stop();
}

#[test]
fn email_invite_cli_storage_failure_preserves_workspace_and_pending_codes() {
    for file in [
        workboard_server::STATE_FILE,
        workboard_server::WORKSPACE_FILE,
    ] {
        for reinvite in [false, true] {
            let home = TempHome::new("email-invite-write-failure");
            let server = Server::start_at(&home, 0);
            let mut owner = App::connect(server.port, Some(workspace()));
            owner.until("owner ready", |a| a.role == Some(Role::Owner));
            let old_code = if reinvite {
                let first = local_admin(&home, json!({"invite_email": "pending@example.test"}));
                assert_eq!(first["ok"], true);
                owner.wait("initial invitation", |d| {
                    d["members"].as_array().unwrap().len() == 4
                });
                Some(first["code"].as_str().unwrap().to_string())
            } else {
                None
            };
            // A harmless admin request is also a persistence barrier for setup.
            local_admin(&home, json!({"people": true}));
            owner.pump();
            let updates_before = owner.updates.len();
            let workspace_path = home.join(workboard_server::WORKSPACE_FILE);
            let saved_path = home.join(workboard_server::STATE_FILE);
            let before_workspace = std::fs::read(&workspace_path).unwrap();
            let before_saved = std::fs::read(&saved_path).unwrap();
            let blocked = home.join(file).with_extension("json.tmp");
            std::fs::create_dir(&blocked).unwrap();
            let output = std::process::Command::new(env!("CARGO_BIN_EXE_workboard-server"))
                .args(["invite-email", "pending@example.test", "--home"])
                .arg(&home)
                .output()
                .unwrap();
            assert!(
                !output.status.success(),
                "invite-email must fail when {file} cannot be staged (reinvite={reinvite}); it printed {:?} {:?}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(
                !String::from_utf8_lossy(&output.stdout).contains("Invite code"),
                "failed CLI must not deliver a credential"
            );
            let res = local_admin(&home, json!({"invite_email": "pending@example.test"}));
            assert_eq!(res["ok"], false);
            assert!(res.get("code").is_none(), "failed admin result has no code");
            assert!(res["message"].as_str().unwrap().contains("save"));
            assert!(
                std::fs::read(&workspace_path).unwrap() == before_workspace,
                "no partial workspace write"
            );
            assert!(
                std::fs::read(&saved_path).unwrap() == before_saved,
                "no code rotation or partial saved-state write"
            );
            owner.pump();
            assert_eq!(
                owner.updates.len(),
                updates_before,
                "no failed-invite broadcast"
            );
            std::fs::remove_dir(&blocked).unwrap();
            // A later flush must not publish any latent in-memory mutation.
            local_admin(&home, json!({"people": true}));
            assert!(std::fs::read(&workspace_path).unwrap() == before_workspace);
            assert!(std::fs::read(&saved_path).unwrap() == before_saved);
            if file == workboard_server::STATE_FILE {
                if let Some(code) = &old_code {
                    let mut joined = App::join(server.port, code);
                    joined.until("old code still works in live memory", |a| {
                        a.role == Some(Role::Member)
                    });
                    drop(joined);
                }
            }
            drop(owner);
            server.stop();
            if file == workboard_server::WORKSPACE_FILE {
                if let Some(code) = &old_code {
                    let restarted = Server::start_at(&home, 0);
                    let mut joined = App::join(restarted.port, code);
                    joined.until("old code still works after restart", |a| {
                        a.role == Some(Role::Member)
                    });
                    let mut reused = App::join(restarted.port, code);
                    reused.until("preserved code remains single use", |a| {
                        matches!(a.status, Some(Status::Refused(_)))
                    });
                    drop((joined, reused));
                    restarted.stop();
                }
            }
        }
    }
}

#[test]
fn email_invite_survives_stale_client_push_with_concurrent_general_edits() {
    let home = TempHome::new("email-stale-push");
    let server = Server::start_at(&home, 0);
    let mut owner = App::connect(server.port, Some(workspace()));
    owner.until("owner ready", |a| a.role == Some(Role::Owner));
    local_admin(&home, json!({"people": true}));
    // Do not pump the owner's queued invitation broadcast: their next push
    // still has the old member list and old general membership.
    let res = local_admin(&home, json!({"invite_email": "concurrent@example.test"}));
    assert_eq!(res["ok"], true);
    let id = res["member"].as_u64().unwrap();
    assert_eq!(owner.data["members"].as_array().unwrap().len(), 3);
    owner.change(|d| {
        d["channels"][0]["topic"] = json!("concurrent topic");
        d["tasks"][0]["name"] = json!("concurrent task");
    });
    owner.wait("stale client edit merged", |d| {
        d["members"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["id"] == id)
            && d["channels"][0]["topic"] == "concurrent topic"
            && d["tasks"][0]["name"] == "concurrent task"
    });
    // The client's own edit is already present locally; observe the server's
    // result independently through a fresh sign-in using the invitation.
    let mut joined = App::join(server.port, res["code"].as_str().unwrap());
    joined.until("Member joins merged workspace", |a| {
        a.role == Some(Role::Member)
    });
    joined.wait("server retained both concurrent edits", |d| {
        d["channels"][0]["topic"] == "concurrent topic"
            && d["tasks"][0]["name"] == "concurrent task"
    });
    assert!(joined.data["members"]
        .as_array()
        .unwrap()
        .iter()
        .any(|m| m["id"] == id));
    assert!(joined.data["channels"][0]["members"]
        .as_array()
        .unwrap()
        .contains(&json!(id)));
    local_admin(&home, json!({"people": true}));
    let disk: Value = serde_json::from_slice(
        &std::fs::read(home.join(workboard_server::WORKSPACE_FILE)).unwrap(),
    )
    .unwrap();
    assert!(disk["members"]
        .as_array()
        .unwrap()
        .iter()
        .any(|m| m["id"] == id));
    assert!(disk["channels"][0]["members"]
        .as_array()
        .unwrap()
        .contains(&json!(id)));
    assert_eq!(disk["channels"][0]["topic"], "concurrent topic");
    assert_eq!(disk["tasks"][0]["name"], "concurrent task");
    drop((owner, joined));
    server.stop();
}

/// How long a test waits for what the server does on its once-a-second tick:
/// saving the workspace, backups, and answering a request left in its folder.
/// With the whole suite running beside a live server (the Mac mini's
/// auto-update) that has taken over five seconds. The waits end as soon as it
/// happens, so a long limit costs nothing when all is well.
const TICK_WAIT: Duration = Duration::from_secs(30);

fn local_admin(home: &PathBuf, request: Value) -> Value {
    workboard_server::admin_request(home, &request, TICK_WAIT)
        .unwrap()
        .expect("local admin answered")
}

#[test]
fn email_invite_reuses_unregistered_member_case_insensitively_with_fresh_code() {
    let home = TempHome::new("email-reinvite");
    let server = Server::start_at(&home, 0);
    let mut data = workspace();
    data["members"][1]["email"] = json!("Pending.Member@example.test");
    data["members"][1]["invited"] = json!(true);
    let mut owner = App::connect(server.port, Some(data));
    owner.until("ready", |a| a.role == Some(Role::Owner));
    let first = local_admin(
        &home,
        json!({"invite_email": " pending.member@EXAMPLE.TEST "}),
    );
    assert_eq!(first["ok"], true);
    assert_eq!(first["member"], 2, "reuse the existing identity");
    let second = local_admin(
        &home,
        json!({"invite_email": "PENDING.MEMBER@example.test"}),
    );
    assert_eq!(second["member"], 2);
    assert_ne!(first["code"], second["code"]);
    let saved = workboard_server::load_saved(&home).unwrap();
    assert_eq!(saved.invites.values().filter(|i| i.member == 2).count(), 1);
    assert!(!saved.invites.contains_key(first["code"].as_str().unwrap()));
    let mut old = App::join(server.port, first["code"].as_str().unwrap());
    old.until("old code invalid", |a| {
        matches!(a.status, Some(Status::Refused(_)))
    });
    let mut joined = App::join(server.port, second["code"].as_str().unwrap());
    joined.until("fresh code valid", |a| {
        a.member == Some(2) && a.role == Some(Role::Member)
    });
    assert_eq!(joined.data["members"].as_array().unwrap().len(), 3);
    drop((owner, old, joined));
    server.stop();
}

#[test]
fn email_invite_protects_privileged_registered_and_ambiguous_identities() {
    let home = TempHome::new("email-protected");
    std::fs::create_dir_all(&home).unwrap();
    let mut data = workspace();
    data["members"] = json!([
        {"id": 1, "email": "owner@example.test", "role": "Owner"},
        {"id": 2, "email": "admin@example.test", "role": "Admin"},
        {"id": 3, "email": "saved-admin@example.test", "role": "Member"},
        {"id": 4, "email": "registered@example.test", "role": "Member"},
        {"id": 5, "email": "device@example.test", "role": "Member"},
        {"id": 6, "email": "duplicate@example.test", "role": "Member"},
        {"id": 7, "email": "DUPLICATE@example.test", "role": "Member"},
        {"id": 8, "email": "pending-admin@example.test", "role": "Member"},
        {"id": 9, "email": "guest@example.test", "role": "Guest"}
    ]);
    let mut saved = workboard_server::Saved::default();
    saved.roles.insert(1, Role::Owner);
    saved.roles.insert(3, Role::Admin);
    saved.accounts.insert(
        4,
        workboard_server::Account {
            email: "account-alias@example.test".into(),
            salt: String::new(),
            hash: String::new(),
            rounds: 1,
            created: 1,
        },
    );
    saved.devices.insert(
        "test-device".into(),
        workboard_server::Device {
            tag: 1,
            member: 5,
            token: String::new(),
            created: 1,
        },
    );
    saved.make_invite(8, Role::Admin);
    std::fs::write(
        home.join(workboard_server::WORKSPACE_FILE),
        data.to_string(),
    )
    .unwrap();
    std::fs::write(
        home.join(workboard_server::STATE_FILE),
        serde_json::to_vec(&saved).unwrap(),
    )
    .unwrap();
    let server = Server::start_at(&home, 0);
    for email in [
        "OWNER@example.test",
        "admin@example.test",
        "saved-admin@example.test",
        "registered@example.test",
        "ACCOUNT-ALIAS@example.test",
        "device@example.test",
        "duplicate@example.test",
        "pending-admin@example.test",
        "guest@example.test",
    ] {
        let res = local_admin(&home, json!({"invite_email": email}));
        assert_eq!(res["ok"], false, "must protect {email}");
        assert!(
            res.get("code").is_none(),
            "no sign-in credential on rejection"
        );
    }
    server.stop();
    let disk: Value = serde_json::from_slice(
        &std::fs::read(home.join(workboard_server::WORKSPACE_FILE)).unwrap(),
    )
    .unwrap();
    assert_eq!(disk, data, "no identities or canon roles changed");
    assert_eq!(
        serde_json::to_value(workboard_server::load_saved(&home).unwrap()).unwrap(),
        serde_json::to_value(saved).unwrap(),
        "all accounts, roles, devices and codes unchanged"
    );
}

#[test]
fn email_invite_rejects_invalid_addresses_before_queuing_and_on_server() {
    let home = TempHome::new("email-invalid");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_workboard-server"))
        .args(["invite-email", "not-an-email", "--home"])
        .arg(&home)
        .output()
        .unwrap();
    assert!(
        !output.status.success(),
        "invalid email must fail before queuing"
    );
    assert!(
        !home.exists(),
        "invalid CLI input must not create a pending request"
    );
    let server = Server::start_at(&home, 0);
    let mut owner = App::connect(server.port, Some(workspace()));
    owner.until("ready", |a| a.role == Some(Role::Owner));
    for email in [
        "",
        "a",
        "a@b",
        "@example.test",
        "a@@example.test",
        "a b@example.test",
        "a@example..test",
        "a@-example.test",
        "a@example-.test",
        "a@.example.test",
        ".a@example.test",
        "a..b@example.test",
        "a.@example.test",
        "Name <a@example.test>",
        "a@example.test\r\nBcc: b@example.test",
        "a@example.test\0",
        "a@example.test\n",
    ] {
        assert_eq!(
            local_admin(&home, json!({"invite_email": email}))["ok"],
            false,
            "reject malformed input"
        );
    }
    for email in [
        format!("{}@example.test", "a".repeat(65)),
        format!("a@{}.test", "b".repeat(64)),
    ] {
        assert_eq!(
            local_admin(&home, json!({"invite_email": email}))["ok"],
            false
        );
    }
    let valid = local_admin(
        &home,
        json!({"invite_email": " New.Person+tag@EXAMPLE.TEST "}),
    );
    assert_eq!(valid["ok"], true);
    owner.wait("normalized address", |d| {
        d["members"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["email"] == "new.person+tag@example.test")
    });
    assert_eq!(owner.data["members"].as_array().unwrap().len(), 4);
    drop(owner);
    server.stop();
}

#[test]
fn email_invite_cli_and_admin_explicitly_refuse_role_overrides() {
    let home = TempHome::new("email-role");
    for role in ["owner", "admin", "member", "invalid"] {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_workboard-server"))
            .args(["invite-email", "new@example.test", "--role", role, "--home"])
            .arg(&home)
            .output()
            .unwrap();
        assert!(!output.status.success(), "invite-email must refuse --role");
        assert!(String::from_utf8_lossy(&output.stderr).contains("Member only"));
        assert!(!home.exists());
    }
    let help = std::process::Command::new(env!("CARGO_BIN_EXE_workboard-server"))
        .arg("--help")
        .output()
        .unwrap();
    let help = String::from_utf8_lossy(&help.stdout);
    assert!(help.contains("invite-email EMAIL"));
    assert!(help.contains("Owner recovery") && help.contains("teammate"));
    let server = Server::start_at(&home, 0);
    let mut owner = App::connect(server.port, Some(workspace()));
    owner.until("ready", |a| a.role == Some(Role::Owner));
    for request in [
        json!({"invite_email": "new@example.test", "role": "owner"}),
        json!({"invite_email": "new@example.test", "role": "admin"}),
        json!({"invite_email": "new@example.test", "invite": 1}),
        json!({"invite_email": 1}),
        json!({"invite_email": null}),
    ] {
        assert_eq!(local_admin(&home, request)["ok"], false);
    }
    assert!(workboard_server::load_saved(&home)
        .unwrap()
        .invites
        .is_empty());
    drop(owner);
    server.stop();
}

#[test]
fn email_invite_rejects_ambiguous_member_ids_without_changing_either_identity() {
    let home = TempHome::new("email-id-duplicate");
    let server = Server::start_at(&home, 0);
    let mut data = workspace();
    data["members"][1]["email"] = json!("pending@example.test");
    data["members"][2]["id"] = json!(2);
    let mut owner = App::connect(server.port, Some(data));
    owner.until("ready", |a| a.role == Some(Role::Owner));
    let res = local_admin(&home, json!({"invite_email": "pending@example.test"}));
    assert_eq!(
        res["ok"], false,
        "duplicate member ids cannot safely identify an invitee"
    );
    assert!(workboard_server::load_saved(&home)
        .unwrap()
        .invites
        .is_empty());
    drop(owner);
    server.stop();
}

#[test]
fn email_invite_preserves_unrelated_sync_stamps_and_general_fields() {
    let home = TempHome::new("email-sync-stamps");
    std::fs::create_dir_all(&home).unwrap();
    let mut data = workspace();
    let mut meta = SyncMeta::default();
    wb_sync::stamp(&data, &mut meta, 1000);
    data["extra"]["sync"] = serde_json::to_value(&meta).unwrap();
    let data = wb_sync::shareable(&data);
    std::fs::write(
        home.join(workboard_server::WORKSPACE_FILE),
        data.to_string(),
    )
    .unwrap();
    let server = Server::start_at(&home, 0);
    let res = local_admin(&home, json!({"invite_email": "fresh@example.test"}));
    assert_eq!(res["ok"], true);
    let disk: Value = serde_json::from_slice(
        &std::fs::read(home.join(workboard_server::WORKSPACE_FILE)).unwrap(),
    )
    .unwrap();
    let after: SyncMeta = serde_json::from_value(disk["extra"]["sync"].clone()).unwrap();
    for id in [1, 2, 3, 11, 100, 101] {
        assert_eq!(
            after.stamps[&id], meta.stamps[&id],
            "unrelated item {id} must not be restamped"
        );
    }
    assert_eq!(
        after.fields[&10]
            .get("name")
            .copied()
            .unwrap_or(after.fields[&10][""]),
        1000
    );
    assert!(after.fields[&10]["members"] > 1000);
    assert!(after.stamps[&res["member"].as_u64().unwrap()] > 1000);
    assert_eq!(disk["tasks"], data["tasks"]);
    server.stop();
}

#[test]
fn email_invite_fails_closed_on_malformed_workspace_metadata_or_role() {
    for (tag, field) in [("sync", 0), ("extra", 1), ("role", 2), ("members", 3)] {
        let home = TempHome::new(tag);
        std::fs::create_dir_all(&home).unwrap();
        let mut data = workspace();
        data["members"][1]["email"] = json!("pending@example.test");
        match field {
            0 => data["extra"]["sync"] = json!({"tombs": "corrupt"}),
            1 => data["extra"] = json!([]),
            2 => data["members"][1]["role"] = json!({"unknown": true}),
            _ => data["members"] = json!("corrupt"),
        }
        std::fs::write(
            home.join(workboard_server::WORKSPACE_FILE),
            data.to_string(),
        )
        .unwrap();
        let server = Server::start_at(&home, 0);
        let res = local_admin(&home, json!({"invite_email": "pending@example.test"}));
        assert_eq!(
            res["ok"], false,
            "malformed {tag} must fail without mutation"
        );
        server.stop();
        let disk: Value = serde_json::from_slice(
            &std::fs::read(home.join(workboard_server::WORKSPACE_FILE)).unwrap(),
        )
        .unwrap();
        assert_eq!(disk, data);
        assert!(workboard_server::load_saved(&home)
            .unwrap()
            .invites
            .is_empty());
    }
}

#[test]
fn health_and_admin_commands_answer() {
    let home = TempHome::new("health");
    let server = Server::start_at(&home, 0);
    let (_a, _b) = two_apps(server.port);
    use std::io::{Read, Write};
    let mut s = std::net::TcpStream::connect(("127.0.0.1", server.port)).unwrap();
    s.write_all(b"GET /health HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
        .unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    let body: Value = serde_json::from_str(out.split("\r\n\r\n").nth(1).unwrap()).unwrap();
    assert_eq!(body["ok"], true);
    assert_eq!(body["workspace"], true);
    assert_eq!(body["devices"], 2);
    assert_eq!(body["connections"], 2);

    // the owner lost their computer: a new owner code from the Mac mini itself
    let res =
        workboard_server::admin_request(&home, &json!({"invite": 1, "role": "owner"}), TICK_WAIT)
            .unwrap()
            .expect("answered");
    assert_eq!(res["ok"], true, "{}", res);
    let code = res["code"].as_str().unwrap().to_string();
    let mut a2 = App::join(server.port, &code);
    a2.until("signed in as owner again", |a| {
        a.role == Some(Role::Owner) && a.member == Some(1)
    });
    // within a minute of having a workspace there is a backup (the daily
    // copy is written just after the hourly one, so wait for that)
    let until = Instant::now() + TICK_WAIT;
    while workboard_server::backup_files(&home.join(workboard_server::BACKUP_DIR), "daily")
        .is_empty()
        && Instant::now() < until
    {
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(
        workboard_server::backup_files(&home.join(workboard_server::BACKUP_DIR), "daily").len(),
        1
    );
    server.stop();
}

#[test]
fn restoring_a_backup_reaches_every_app() {
    let home = TempHome::new("restore");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b) = two_apps(server.port);
    // the backup taken now has both tasks
    let backup_path = home.join("manual-backup.json");
    let until = Instant::now() + TICK_WAIT;
    while !home.join(workboard_server::WORKSPACE_FILE).is_file() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(50));
    }
    std::fs::copy(home.join(workboard_server::WORKSPACE_FILE), &backup_path).unwrap();
    // someone deletes a task by mistake
    a.change(|d| {
        d["tasks"]
            .as_array_mut()
            .unwrap()
            .retain(|t| t["id"] != 101);
    });
    b.wait("delete reaches B", |d| task_names(d) == ["Plan"]);
    let res = workboard_server::admin_request(
        &home,
        &json!({"restore": backup_path.to_string_lossy()}),
        TICK_WAIT,
    )
    .unwrap()
    .expect("answered");
    assert_eq!(res["ok"], true, "{}", res);
    a.wait("the task is back at A", |d| {
        task_names(d) == ["Plan", "Ship"]
    });
    b.wait("the task is back at B", |d| {
        task_names(d) == ["Plan", "Ship"]
    });
    // and it stays back after both send their copies again
    a.change(say("after the restore", 2101));
    b.wait("message after restore", |d| {
        texts(d).contains(&"after the restore".to_string())
    });
    assert_eq!(task_names(&b.data), ["Plan", "Ship"]);
    server.stop();
}

#[test]
fn two_people_setting_up_an_empty_server_at_once_get_one_owner_and_no_merge() {
    let home = TempHome::new("race");
    let server = Server::start_at(&home, 0);
    let mut theirs = workspace();
    theirs["tasks"] = json!([{"id": 900, "name": "Their own task", "activity": []}]);
    theirs["members"] = json!([{"id": 1, "name": "Other person"}]);
    // both press Connect at the same moment
    let mut a = App::connect(server.port, Some(workspace()));
    let mut b = App::connect(server.port, Some(theirs));
    let settled = |x: &App| matches!(x.status, Some(Status::Connected) | Some(Status::Refused(_)));
    let until = Instant::now() + Duration::from_secs(15);
    while !(settled(&a) && settled(&b)) && Instant::now() < until {
        a.pump();
        b.pump();
        std::thread::sleep(Duration::from_millis(20));
    }
    let owners: Vec<&App> = [&a, &b]
        .into_iter()
        .filter(|x| x.status == Some(Status::Connected))
        .collect();
    assert_eq!(
        owners.len(),
        1,
        "exactly one sets the server up (a: {:?}, b: {:?})",
        a.status,
        b.status
    );
    let (winner, loser) = if a.status == Some(Status::Connected) {
        (&mut a, &mut b)
    } else {
        (&mut b, &mut a)
    };
    assert_eq!(winner.role, Some(Role::Owner));
    let Some(Status::Refused(why)) = &loser.status else {
        unreachable!()
    };
    assert!(
        why.contains("setting up this server") || why.contains("already has a workspace"),
        "{}",
        why
    );
    let expected = task_names(&winner.data);
    winner.wait("winner's copy on the server", |_| true);
    // the team copy is the winner's workspace only
    let until = Instant::now() + TICK_WAIT;
    loop {
        let canon: Value = std::fs::read_to_string(home.join(workboard_server::WORKSPACE_FILE))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or(Value::Null);
        if !canon.is_null() {
            assert_eq!(
                task_names(&canon),
                expected,
                "nothing from the other workspace got in"
            );
            break;
        }
        assert!(Instant::now() < until, "server never saved the workspace");
        winner.pump();
        std::thread::sleep(Duration::from_millis(50));
    }
    server.stop();
}

#[test]
fn the_owner_restores_a_backup_from_the_app() {
    let home = TempHome::new("apprestore");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b) = two_apps(server.port);
    // wait for the first backup (made within a minute of having a workspace)
    let dir = home.join(workboard_server::BACKUP_DIR);
    let until = Instant::now() + Duration::from_secs(10);
    while workboard_server::backup_files(&dir, "hourly").is_empty() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(100));
    }
    a.client.send(Msg::BackupList);
    a.until("the owner sees the backups", |a| {
        a.backups
            .as_ref()
            .is_some_and(|l| l.iter().any(|b| b.name.starts_with("hourly-")))
    });
    let hourly = a
        .backups
        .as_ref()
        .unwrap()
        .iter()
        .find(|b| b.name.starts_with("hourly-"))
        .unwrap()
        .name
        .clone();

    // a member may not look or restore
    b.client.send(Msg::BackupList);
    b.until("member can't list", |b| {
        b.denied.iter().any(|d| d.contains("Only the owner"))
    });
    b.denied.clear();
    b.client.send(Msg::Restore {
        name: hourly.clone(),
    });
    b.until("member can't restore", |b| {
        b.denied.iter().any(|d| d.contains("Only the owner"))
    });

    // nothing outside the backups folder
    for bad in [
        "../workspace.json",
        "/etc/hosts",
        "hourly-../../x.json",
        "server.json",
    ] {
        a.denied.clear();
        a.client.send(Msg::Restore { name: bad.into() });
        a.until("bad name refused", |a| {
            a.denied.iter().any(|d| d.contains("isn't on the server"))
        });
    }

    // a task is deleted by mistake; the owner restores the backup from the app
    a.change(|d| {
        d["tasks"]
            .as_array_mut()
            .unwrap()
            .retain(|t| t["id"] != 101);
    });
    b.wait("delete reaches B", |d| task_names(d) == ["Plan"]);
    a.client.send(Msg::Restore {
        name: hourly.clone(),
    });
    a.until("restored", |a| a.restored.contains(&hourly));
    b.wait("the task is back at B", |d| {
        task_names(d) == ["Plan", "Ship"]
    });
    a.wait("and at A", |d| task_names(d) == ["Plan", "Ship"]);
    assert!(
        !workboard_server::backup_files(&dir, "before-restore").is_empty(),
        "the copy from before is kept"
    );
    server.stop();
}

// ------------------------------------------------------------------ files

fn auth(app: &App) -> wb_net::Auth {
    wb_net::Auth {
        device: app.device.clone(),
        token: app.token.clone().expect("signed in with a token"),
    }
}

/// A file of `n` bytes that isn't all the same byte.
fn some_file(dir: &PathBuf, name: &str, n: usize) -> (PathBuf, String, Vec<u8>) {
    std::fs::create_dir_all(dir).unwrap();
    let bytes: Vec<u8> = (0..n).map(|i| (i * 31 % 251) as u8).collect();
    let path = dir.join(name);
    std::fs::write(&path, &bytes).unwrap();
    let (sha, len) = wb_net::sha256_file(&path).unwrap();
    assert_eq!(len as usize, n);
    (path, sha, bytes)
}

fn no_progress() -> impl FnMut(u64, u64) -> bool {
    |_, _| true
}

#[test]
fn a_picture_goes_up_from_a_and_comes_down_at_b() {
    let home = TempHome::new("files");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b) = two_apps(server.port);
    a.until("A has a token", |a| a.token.is_some());
    b.until("B has a token", |b| b.token.is_some());
    let addr = format!("127.0.0.1:{}", server.port);
    let work = home.join("work");
    let (path, sha, bytes) = some_file(&work, "photo.jpg", 3 << 20);

    assert_eq!(
        wb_net::remote_size(&addr, &auth(&a), &sha).unwrap(),
        None,
        "not there yet"
    );
    let mut seen = vec![];
    wb_net::upload(&addr, &auth(&a), &sha, &path, "image/jpeg", &mut |d, t| {
        seen.push((d, t));
        true
    })
    .unwrap();
    assert!(
        seen.len() > 1 && seen.last() == Some(&(bytes.len() as u64, bytes.len() as u64)),
        "progress up to the whole file"
    );
    assert_eq!(
        wb_net::remote_size(&addr, &auth(&a), &sha).unwrap(),
        Some(bytes.len() as u64)
    );
    assert_eq!(
        std::fs::read(home.join("files").join(&sha)).unwrap(),
        bytes,
        "stored under its sha256"
    );

    // B fetches it, checked against the name
    let dest = work.join("b-cache").join(&sha);
    wb_net::download(&addr, &auth(&b), &sha, &dest, &mut no_progress()).unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), bytes);

    // the same file again isn't sent again
    let mut calls = 0;
    wb_net::upload(&addr, &auth(&b), &sha, &path, "image/jpeg", &mut |_, _| {
        calls += 1;
        true
    })
    .unwrap();
    assert_eq!(calls, 1, "only the final progress report, nothing streamed");
    let stored: Vec<_> = std::fs::read_dir(home.join("files"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    assert_eq!(stored.len(), 2, "one file and its type: {:?}", stored);

    // a range, for seeking in a video
    use std::io::{Read, Write};
    let mut s = std::net::TcpStream::connect(("127.0.0.1", server.port)).unwrap();
    let t = auth(&a);
    s.write_all(format!("GET /files/{} HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer {}:{}\r\nRange: bytes=10-19\r\nConnection: close\r\n\r\n", sha, t.device, t.token).as_bytes()).unwrap();
    let mut out = vec![];
    s.read_to_end(&mut out).unwrap();
    let split = out.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let head = String::from_utf8_lossy(&out[..split]).to_lowercase();
    assert!(head.starts_with("http/1.1 206"), "{}", head);
    assert!(
        head.contains(&format!("content-range: bytes 10-19/{}", bytes.len())),
        "{}",
        head
    );
    assert!(head.contains("content-type: image/jpeg"), "{}", head);
    assert_eq!(&out[split + 4..], &bytes[10..20]);
    server.stop();
}

#[test]
fn files_need_a_valid_token_and_honest_contents() {
    let home = TempHome::new("files-auth");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b) = two_apps(server.port);
    a.until("A has a token", |a| a.token.is_some());
    b.until("B has a token", |b| b.token.is_some());
    let addr = format!("127.0.0.1:{}", server.port);
    let (path, sha, _) = some_file(&home.join("work"), "clip.mov", 4096);

    // no token, a made-up token
    let (head, _) = http_get(server.port, &format!("/files/{}", sha));
    assert!(head.starts_with("HTTP/1.1 401"), "{}", head);
    let fake = wb_net::Auth {
        device: a.device.clone(),
        token: "0".repeat(64),
    };
    assert_eq!(
        wb_net::upload(
            &addr,
            &fake,
            &sha,
            &path,
            "video/quicktime",
            &mut no_progress()
        ),
        Err(wb_net::FileError::NotSignedIn)
    );

    // contents that don't match the name are refused
    let wrong = "a".repeat(64);
    match wb_net::upload(
        &addr,
        &auth(&a),
        &wrong,
        &path,
        "video/quicktime",
        &mut no_progress(),
    ) {
        Err(wb_net::FileError::Other(e)) => assert!(e.contains("don't match"), "{}", e),
        other => panic!("expected a refusal, got {:?}", other),
    }
    assert!(!home.join("files").join(&wrong).exists());
    assert_eq!(
        wb_net::download(
            &addr,
            &auth(&a),
            &wrong,
            &home.join("work/x"),
            &mut no_progress()
        ),
        Err(wb_net::FileError::Missing)
    );
    // not a file name at all
    let (head, _) = http_get(server.port, "/files/..%2Fworkspace.json");
    assert!(head.starts_with("HTTP/1.1 404"), "{}", head);

    // once B's access is removed, B's token stops working for files too
    wb_net::upload(
        &addr,
        &auth(&a),
        &sha,
        &path,
        "video/quicktime",
        &mut no_progress(),
    )
    .unwrap();
    let b_auth = auth(&b);
    a.client.send(Msg::Revoke { member: 2 });
    b.wait_status(|s| matches!(s, Status::Refused(_)), "B is signed out");
    assert_eq!(
        wb_net::download(
            &addr,
            &b_auth,
            &sha,
            &home.join("work/b"),
            &mut no_progress()
        ),
        Err(wb_net::FileError::NotSignedIn)
    );
    server.stop();
}

#[test]
fn files_over_the_limit_are_refused() {
    let home = TempHome::new("files-big");
    let server = Server::start_with(
        &home,
        0,
        workboard_server::Options {
            max_file: 64 << 10,
            ..Default::default()
        },
    );
    let (mut a, _b) = two_apps(server.port);
    a.until("A has a token", |a| a.token.is_some());
    let addr = format!("127.0.0.1:{}", server.port);
    let (path, sha, _) = some_file(&home.join("work"), "long.mp4", 1 << 20);
    assert_eq!(
        wb_net::upload(
            &addr,
            &auth(&a),
            &sha,
            &path,
            "video/mp4",
            &mut no_progress()
        ),
        Err(wb_net::FileError::TooLarge)
    );
    let leftovers = std::fs::read_dir(home.join("files"))
        .map(|r| r.flatten().count())
        .unwrap_or(0);
    assert_eq!(leftovers, 0, "nothing half-written stays behind");
    // a small one still goes
    let (small, sha2, _) = some_file(&home.join("work"), "short.mp4", 1000);
    wb_net::upload(
        &addr,
        &auth(&a),
        &sha2,
        &small,
        "video/mp4",
        &mut no_progress(),
    )
    .unwrap();
    server.stop();
}

#[test]
fn a_broken_download_continues_where_it_stopped() {
    let home = TempHome::new("files-resume");
    let server = Server::start_at(&home, 0);
    let (mut a, _b) = two_apps(server.port);
    a.until("A has a token", |a| a.token.is_some());
    let addr = format!("127.0.0.1:{}", server.port);
    let (path, sha, bytes) = some_file(&home.join("work"), "movie.mp4", 1 << 20);
    wb_net::upload(
        &addr,
        &auth(&a),
        &sha,
        &path,
        "video/mp4",
        &mut no_progress(),
    )
    .unwrap();
    // half of it arrived last time
    let dest = home.join("cache").join(&sha);
    std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
    std::fs::write(dest.with_extension("part"), &bytes[..bytes.len() / 2]).unwrap();
    let mut first = None;
    wb_net::download(&addr, &auth(&a), &sha, &dest, &mut |d, t| {
        first.get_or_insert((d, t));
        true
    })
    .unwrap();
    let (d, t) = first.unwrap();
    assert!(
        d > (bytes.len() / 2) as u64 && t == bytes.len() as u64,
        "counted on from the half: {} of {}",
        d,
        t
    );
    assert_eq!(std::fs::read(&dest).unwrap(), bytes);
    assert!(!dest.with_extension("part").exists());
    server.stop();
}

/// An app from before attachments (0.1.4) reads messages without the field
/// and edits them. The attachments must survive: they are a plain array (no
/// ids), so the server keeps them from its own copy.
#[test]
fn attachments_survive_an_app_that_does_not_know_them() {
    let home = TempHome::new("files-old-app");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b) = two_apps(server.port);
    let pic = json!([{"file": "ab".repeat(32), "name": "photo.jpg", "kind": "Image", "bytes": 1234, "w": 640, "h": 480, "secs": 0.0}]);
    let p2 = pic.clone();
    a.change(move |d| {
        d["channels"][0]["messages"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": 4001, "author": 1, "text": "look", "ts": now(), "attachments": p2}));
    });
    b.wait("the picture message at B", |d| {
        texts(d).contains(&"look".to_string())
    });
    // B is the old app: it never keeps the field, and it reacts to the message
    b.change_old(|d| {
        for m in d["channels"][0]["messages"].as_array_mut().unwrap() {
            m.as_object_mut().unwrap().remove("attachments");
            if m["id"] == 4001 {
                m["reactions"] = json!([{"emoji": "👍", "users": [2]}]);
            }
        }
    });
    a.wait("B's reaction at A", |d| {
        d["channels"][0]["messages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["id"] == 4001 && m["reactions"][0]["users"] == json!([2]))
    });
    let at_a = a.data["channels"][0]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == 4001)
        .unwrap()
        .clone();
    assert_eq!(at_a["attachments"], pic, "the picture is still there");
    server.stop();
}

/// A whiteboard's shapes and lines must survive a teammate on an app from
/// before them: that app reads the board without the two lists and writes
/// it back without them. It fingerprints what it writes (every app the
/// server takes changes from does), so it doesn't note them as deleted, and
/// the server keeps them from its own copy.
#[test]
fn whiteboard_shapes_survive_an_app_that_does_not_know_them() {
    let home = TempHome::new("shapes-old-app");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b) = two_apps(server.port);
    let shapes = json!([
        {"id": 501, "kind": "rect", "pos": [0.0, 0.0], "size": [160.0, 64.0], "text": "CEO", "color": [182, 96, 224], "filled": true},
        {"id": 502, "kind": "rect", "pos": [0.0, 124.0], "size": [160.0, 64.0], "text": "CTO", "color": [182, 96, 224]}
    ]);
    let lines = json!([{"id": 503, "from": 501, "to": 502, "a": [0.0, 0.0], "b": [0.0, 0.0], "color": [182, 96, 224], "elbow": true}]);
    let (s2, l2) = (shapes.clone(), lines.clone());
    a.change(move |d| {
        d["extra"]["whiteboards"] = json!([{"id": 500, "name": "Org", "strokes": [],
            "notes": [{"id": 504, "pos": [400.0, 0.0], "text": "note", "color": [248, 174, 0]}],
            "shapes": s2, "lines": l2}]);
    });
    b.wait("the board at B", |d| {
        d["extra"]["whiteboards"][0]["shapes"]
            .as_array()
            .is_some_and(|s| s.len() == 2)
    });
    // B is the old app: it reads the board without shapes and lines, and
    // fingerprints the copy it writes, as the app does after taking one in
    for w in b.data["extra"]["whiteboards"].as_array_mut().unwrap() {
        let o = w.as_object_mut().unwrap();
        o.remove("shapes");
        o.remove("lines");
    }
    let mut meta = b.meta();
    meta.hashes = wb_sync::fingerprints(&b.data);
    meta.field_hashes = wb_sync::part_hashes(&b.data);
    b.data["extra"]["sync"] = serde_json::to_value(&meta).unwrap();
    // then edits the note on the board
    b.change(|d| {
        d["extra"]["whiteboards"][0]["notes"][0]["text"] = json!("edited by B");
    });
    a.wait("B's note at A", |d| {
        d["extra"]["whiteboards"][0]["notes"][0]["text"] == "edited by B"
    });
    let w = &a.data["extra"]["whiteboards"][0];
    assert_eq!(w["shapes"], shapes, "the shapes are still there");
    assert_eq!(w["lines"], lines, "and the line");
    server.stop();
}

/// Pictures on a whiteboard are "image" shapes with a `file`: two people
/// putting pictures on one board at once both keep theirs, and an app from
/// before pictures (which reads the shape without `file`) moving one
/// leaves its file in place.
#[test]
fn whiteboard_pictures_survive_two_people_and_an_app_that_does_not_know_them() {
    let home = TempHome::new("board-pictures");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b) = two_apps(server.port);
    let sha = |c: char| std::iter::repeat(c).take(64).collect::<String>();
    let pic = |id: u64, file: &str, x: f32| {
        json!({"id": id, "kind": "image", "pos": [x, 0.0], "size": [480.0, 240.0],
               "text": format!("{}.png", id), "color": [32, 32, 32], "file": file})
    };
    let first = pic(601, &sha('a'), 0.0);
    let f2 = first.clone();
    a.change(move |d| {
        d["extra"]["whiteboards"] = json!([{"id": 600, "name": "Plan", "strokes": [], "notes": [],
            "shapes": [f2]}]);
    });
    b.wait("the board at B", |d| {
        d["extra"]["whiteboards"][0]["shapes"]
            .as_array()
            .is_some_and(|s| s.len() == 1)
    });
    // both put a picture on at once
    let (pa, pb) = (pic(602, &sha('b'), 600.0), pic(603, &sha('c'), 1200.0));
    let (pa2, pb2) = (pa.clone(), pb.clone());
    a.change(move |d| {
        d["extra"]["whiteboards"][0]["shapes"]
            .as_array_mut()
            .unwrap()
            .push(pa2)
    });
    b.change(move |d| {
        d["extra"]["whiteboards"][0]["shapes"]
            .as_array_mut()
            .unwrap()
            .push(pb2)
    });
    let all_three = |d: &Value| {
        d["extra"]["whiteboards"][0]["shapes"]
            .as_array()
            .is_some_and(|s| s.len() == 3)
    };
    a.wait("both pictures at A", all_three);
    b.wait("both pictures at B", all_three);
    // B is now an app from before pictures: its shapes have no `file`, and
    // it fingerprints the copy it writes, as the app does after taking one in
    for s in b.data["extra"]["whiteboards"][0]["shapes"]
        .as_array_mut()
        .unwrap()
    {
        s.as_object_mut().unwrap().remove("file");
    }
    let mut meta = b.meta();
    meta.hashes = wb_sync::fingerprints(&b.data);
    meta.field_hashes = wb_sync::part_hashes(&b.data);
    b.data["extra"]["sync"] = serde_json::to_value(&meta).unwrap();
    // then moves the first picture
    b.change(|d| {
        d["extra"]["whiteboards"][0]["shapes"][0]["pos"] = json!([40.0, 80.0]);
    });
    a.wait("B's move at A", |d| {
        d["extra"]["whiteboards"][0]["shapes"][0]["pos"] == json!([40.0, 80.0])
    });
    let shapes = a.data["extra"]["whiteboards"][0]["shapes"]
        .as_array()
        .unwrap()
        .clone();
    let file_of = |id: u64| {
        shapes
            .iter()
            .find(|s| s["id"] == id)
            .map(|s| s["file"].clone())
    };
    assert_eq!(
        file_of(601),
        Some(json!(sha('a'))),
        "the moved one keeps its file"
    );
    assert_eq!(file_of(602), Some(json!(sha('b'))));
    assert_eq!(file_of(603), Some(json!(sha('c'))));
    server.stop();
}

// ---------------------------------------------------------------- accounts

/// A workspace whose people have emails, and a server that writes its mails
/// to outbox/ instead of sending them.
fn mail_home(tag: &str) -> TempHome {
    let home = TempHome::new(tag);
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(
        home.join(workboard_server::MAIL_FILE),
        r#"{"transport": "folder"}"#,
    )
    .unwrap();
    home
}

fn emailed_workspace() -> Value {
    let mut w = workspace();
    w["members"][0]["email"] = json!("ann@team.io");
    w["members"][1]["email"] = json!("bo@team.io");
    w["members"][2]["email"] = json!("cy@team.io");
    w
}

/// The mails written so far to `to`, oldest first.
fn outbox(home: &PathBuf, to: &str) -> Vec<String> {
    let mut files: Vec<_> = std::fs::read_dir(home.join(workboard_server::OUTBOX_DIR))
        .map(|d| d.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    files.sort();
    files
        .iter()
        .filter_map(|p| std::fs::read_to_string(p).ok())
        .filter(|t| t.starts_with(&format!("To: {}\n", to)))
        .collect()
}

/// The first XXXX-XXXX-XXXX in a text.
fn code_in(text: &str) -> String {
    text.split(|c: char| c.is_whitespace() || c == '=' || c == '&')
        .find(|w| {
            w.len() == 14
                && w.chars().filter(|c| *c == '-').count() == 2
                && w.chars()
                    .all(|c| c == '-' || c.is_ascii_uppercase() || c.is_ascii_digit())
        })
        .unwrap_or_else(|| panic!("no code in: {}", text))
        .to_string()
}

fn sign_in(port: u16, s: SignIn) -> App {
    App::start(port, Value::Null, s)
}

fn refused_with(app: &mut App, what: &str) -> String {
    app.wait_status(|s| matches!(s, Status::Refused(_)), what);
    match &app.status {
        Some(Status::Refused(why)) => why.clone(),
        _ => unreachable!(),
    }
}

fn http_post(port: u16, path: &str, body: &str) -> (String, String) {
    use std::io::{Read, Write};
    let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.write_all(format!("POST {} HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", path, body.len(), body).as_bytes()).unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    let (h, b) = out.split_once("\r\n\r\n").unwrap();
    (h.to_string(), b.to_string())
}

fn wait_for_mail(home: &PathBuf, to: &str, n: usize) -> String {
    let until = Instant::now() + Duration::from_secs(10);
    while Instant::now() < until {
        let m = outbox(home, to);
        if m.len() >= n {
            return m[n - 1].clone();
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    panic!("no mail #{} to {}", n, to);
}

#[test]
fn an_emailed_invite_sets_a_password_that_signs_in_on_any_device() {
    let home = mail_home("accounts");
    let server = Server::start_at(&home, 0);
    let port = server.port;

    // the owner sets up the server and chooses a password at the same time
    let mut d = emailed_workspace();
    let mut meta = SyncMeta::default();
    wb_sync::stamp(&d, &mut meta, now());
    d["extra"]["sync"] = serde_json::to_value(&meta).unwrap();
    let mut a = App::start(
        port,
        d,
        SignIn {
            claim: Some(1),
            email: Some("ann@team.io".into()),
            new_password: Some("ann-secret-1".into()),
            ..Default::default()
        },
    );
    a.until("owner in", |a| a.role == Some(Role::Owner));
    assert_eq!(a.email.as_deref(), Some("ann@team.io"));
    a.until("workspace up", |a| a.people.iter().any(|p| p.member == 2));

    // the invite code goes out by email, with a link to the join page
    let code = a.invite(2, Role::Member);
    a.until("mail answer", |a| !a.mailed.is_empty());
    assert_eq!(a.mailed[0], (2, Some("bo@team.io".to_string()), None));
    let mail = wait_for_mail(&home, "bo@team.io", 1);
    assert!(mail.contains(&code), "{}", mail);
    assert!(
        mail.contains(&format!(
            "http://127.0.0.1:{}/join?code={}&email=bo%40team.io",
            port, code
        )),
        "{}",
        mail
    );
    assert!(
        mail.contains(&format!("http://127.0.0.1:{}/download/mac", port)),
        "{}",
        mail
    );
    assert!(
        mail.contains(&format!("http://127.0.0.1:{}/download/windows", port)),
        "{}",
        mail
    );
    assert!(
        mail.contains("Subject: You're invited to Team on Workboard"),
        "{}",
        mail
    );
    assert!(mail.contains("Ann invited you"), "{}", mail);

    // a too-short password doesn't use up the code
    let mut short = sign_in(
        port,
        SignIn {
            invite: Some(code.clone()),
            new_password: Some("short".into()),
            ..Default::default()
        },
    );
    assert!(refused_with(&mut short, "short password").contains("at least 8"));
    // Bo joins with the code and a password; the email comes from the member record
    let mut b = sign_in(
        port,
        SignIn {
            invite: Some(code.to_lowercase()),
            new_password: Some("bo-secret-22".into()),
            ..Default::default()
        },
    );
    b.wait("B joins", |d| task_names(d).len() == 2);
    assert_eq!(
        (b.member, b.email.as_deref()),
        (Some(2), Some("bo@team.io"))
    );
    a.until("A sees B has an account", |a| {
        a.people
            .iter()
            .any(|p| p.member == 2 && p.account && p.devices == 1)
    });

    // Bo's phone: email and password, no new code; any case of the email
    let mut phone = sign_in(
        port,
        SignIn {
            email: Some(" Bo@Team.io".into()),
            password: Some("bo-secret-22".into()),
            ..Default::default()
        },
    );
    phone.wait("phone gets the workspace", |d| task_names(d).len() == 2);
    assert_eq!(phone.member, Some(2));
    assert!(phone.token.is_some(), "the phone gets its own token");
    a.until("two devices", |a| {
        a.people.iter().any(|p| p.member == 2 && p.devices == 2)
    });
    // and later just the token
    let mut again = sign_in(
        port,
        SignIn {
            device: phone.device.clone(),
            token: phone.token.clone(),
            ..Default::default()
        },
    );
    again.until("token works", |a| a.member == Some(2));

    // wrong passwords, unknown emails: the same answer; too many locks the email
    let mut wrong = sign_in(
        port,
        SignIn {
            email: Some("bo@team.io".into()),
            password: Some("nope-nope".into()),
            ..Default::default()
        },
    );
    let why = refused_with(&mut wrong, "wrong password");
    let mut nobody = sign_in(
        port,
        SignIn {
            email: Some("zed@team.io".into()),
            password: Some("nope-nope".into()),
            ..Default::default()
        },
    );
    assert_eq!(refused_with(&mut nobody, "unknown email"), why);
    for _ in 0..4 {
        let mut w = sign_in(
            port,
            SignIn {
                email: Some("bo@team.io".into()),
                password: Some("nope-nope".into()),
                ..Default::default()
            },
        );
        refused_with(&mut w, "wrong again");
    }
    let mut locked = sign_in(
        port,
        SignIn {
            email: Some("bo@team.io".into()),
            password: Some("bo-secret-22".into()),
            ..Default::default()
        },
    );
    assert!(refused_with(&mut locked, "locked").contains("Too many"));

    // removing access deletes the account too
    a.client.send(Msg::Revoke { member: 2 });
    b.wait_status(|s| matches!(s, Status::Refused(_)), "B signed out");
    a.until("no account", |a| {
        a.people
            .iter()
            .any(|p| p.member == 2 && !p.account && p.devices == 0)
    });

    // nobody else can take an email already in use
    let code = a.invite(3, Role::Member);
    let mut cy = sign_in(
        port,
        SignIn {
            invite: Some(code.clone()),
            email: Some("ann@team.io".into()),
            new_password: Some("cy-secret-33".into()),
            ..Default::default()
        },
    );
    assert!(refused_with(&mut cy, "taken email").contains("already"));
    let mut cy = sign_in(
        port,
        SignIn {
            invite: Some(code),
            email: Some("cy.home@mail.io".into()),
            new_password: Some("cy-secret-33".into()),
            ..Default::default()
        },
    );
    cy.until("C joins with another email", |c| {
        c.email.as_deref() == Some("cy.home@mail.io")
    });
    server.stop();

    // passwords are kept hashed, never as typed
    let state = std::fs::read_to_string(home.join(workboard_server::STATE_FILE)).unwrap();
    assert!(
        state.contains("ann@team.io")
            && !state.contains("ann-secret-1")
            && !state.contains("cy-secret-33")
    );
}

#[test]
fn a_forgotten_password_is_reset_with_an_emailed_code() {
    let home = mail_home("forgot");
    let server = Server::start_at(&home, 0);
    let port = server.port;
    let mut a = App::start(
        port,
        {
            let mut d = emailed_workspace();
            let mut meta = SyncMeta::default();
            wb_sync::stamp(&d, &mut meta, now());
            d["extra"]["sync"] = serde_json::to_value(&meta).unwrap();
            d
        },
        SignIn {
            claim: Some(1),
            email: Some("ann@team.io".into()),
            new_password: Some("ann-secret-1".into()),
            ..Default::default()
        },
    );
    a.until("owner in", |a| a.role == Some(Role::Owner));

    // the same answer whether or not the email has an account
    let (h, body) = http_post(port, "/auth/forgot", r#"{"email": "nobody@team.io"}"#);
    assert!(h.starts_with("HTTP/1.1 200"), "{}", h);
    assert_eq!(
        serde_json::from_str::<Value>(&body).unwrap(),
        json!({"ok": true, "mail": true})
    );
    assert_eq!(
        wb_net::forgot_password(&format!("127.0.0.1:{}", port), "ANN@team.io"),
        Ok(true)
    );
    let mail = wait_for_mail(&home, "ann@team.io", 1);
    assert!(mail.contains("password reset code"), "{}", mail);
    let code = code_in(&mail);
    assert!(outbox(&home, "nobody@team.io").is_empty());
    // asking again within a minute sends nothing new
    wb_net::forgot_password(&format!("127.0.0.1:{}", port), "ann@team.io").unwrap();

    // a wrong code fails; the right one sets the new password and signs in
    let mut bad = sign_in(
        port,
        SignIn {
            email: Some("ann@team.io".into()),
            reset_code: Some("AAAA-BBBB-CCCC".into()),
            new_password: Some("ann-secret-2".into()),
            ..Default::default()
        },
    );
    assert!(refused_with(&mut bad, "wrong code").contains("reset code"));
    let mut laptop = sign_in(
        port,
        SignIn {
            email: Some("ann@team.io".into()),
            reset_code: Some(code.clone()),
            new_password: Some("ann-secret-2".into()),
            ..Default::default()
        },
    );
    laptop.until("reset signs in", |l| {
        l.member == Some(1) && l.role == Some(Role::Owner)
    });
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(outbox(&home, "ann@team.io").len(), 1, "one mail only");
    // the code worked once; the old password is gone
    let mut reuse = sign_in(
        port,
        SignIn {
            email: Some("ann@team.io".into()),
            reset_code: Some(code),
            new_password: Some("ann-secret-3".into()),
            ..Default::default()
        },
    );
    refused_with(&mut reuse, "code used");
    let mut old = sign_in(
        port,
        SignIn {
            email: Some("ann@team.io".into()),
            password: Some("ann-secret-1".into()),
            ..Default::default()
        },
    );
    refused_with(&mut old, "old password");
    let mut new = sign_in(
        port,
        SignIn {
            email: Some("ann@team.io".into()),
            password: Some("ann-secret-2".into()),
            ..Default::default()
        },
    );
    new.until("new password", |n| n.member == Some(1));
    server.stop();

    // without mail.json the server says it can't email
    std::fs::remove_file(home.join(workboard_server::MAIL_FILE)).unwrap();
    let server = Server::start_at(&home, 0);
    assert_eq!(
        wb_net::forgot_password(&format!("127.0.0.1:{}", server.port), "ann@team.io"),
        Ok(false)
    );
    server.stop();
}

#[test]
fn someone_signed_in_without_a_password_sets_one_up_later() {
    let home = TempHome::new("set-password");
    let server = Server::start_at(&home, 0);
    let port = server.port;
    let mut a = App::connect(port, Some(emailed_workspace()));
    a.until("owner in", |a| a.role == Some(Role::Owner));
    assert_eq!(a.email, None, "no account yet");
    // no mail.json: the code isn't emailed and nothing complains
    a.until("workspace up", |a| a.people.iter().any(|p| p.member == 2));
    let code = a.invite(2, Role::Member);
    assert_eq!(a.mailed.last(), Some(&(2, None, None)));

    // an older app joins with the code alone
    let mut b = App::join(port, &code);
    b.wait("B joins", |d| task_names(d).len() == 2);
    assert_eq!(b.email, None);
    b.client.send(Msg::SetPassword {
        email: "bo@team.io".into(),
        password: "short".into(),
        old_password: None,
    });
    b.until("short refused", |b| {
        b.denied.iter().any(|d| d.contains("at least 8"))
    });
    b.client.send(Msg::SetPassword {
        email: "bo@team.io".into(),
        password: "bo-secret-22".into(),
        old_password: None,
    });
    b.until("account set up", |b| {
        b.email.as_deref() == Some("bo@team.io")
    });
    // changing it needs the current one
    b.denied.clear();
    b.client.send(Msg::SetPassword {
        email: "bo@team.io".into(),
        password: "bo-secret-33".into(),
        old_password: Some("wrong-one".into()),
    });
    b.until("needs the current password", |b| {
        b.denied.iter().any(|d| d.contains("current password"))
    });
    b.email = None;
    b.client.send(Msg::SetPassword {
        email: "bo@team.io".into(),
        password: "bo-secret-33".into(),
        old_password: Some("bo-secret-22".into()),
    });
    b.until("changed", |b| b.email.is_some());
    let mut phone = sign_in(
        port,
        SignIn {
            email: Some("bo@team.io".into()),
            password: Some("bo-secret-33".into()),
            ..Default::default()
        },
    );
    phone.until("phone signs in with the changed password", |p| {
        p.member == Some(2)
    });
    server.stop();
}

#[test]
fn the_join_page_opens_the_app_with_the_invite() {
    let home = TempHome::new("join-page");
    let server = Server::start_at(&home, 0);
    let (head, body) = http_get(server.port, "/join?code=ABCD-EFGH-JKMN&email=bo%40team.io");
    let body = String::from_utf8(body).unwrap();
    assert!(
        head.starts_with("HTTP/1.1 200") && head.to_lowercase().contains("text/html"),
        "{}",
        head
    );
    // http_get sends "Host: x"
    assert!(
        body.contains(
            r#"href="workboard://join?server=x&amp;code=ABCD-EFGH-JKMN&amp;email=bo%40team.io""#
        ),
        "{}",
        body
    );
    assert!(body.contains("<dd>ABCD-EFGH-JKMN</dd>"));
    // and where to get the app when it isn't installed
    assert!(body.contains(r#"href="/download/mac""#), "{}", body);
    assert!(body.contains(r#"href="/download/windows""#), "{}", body);
    let (_, body) = http_get(server.port, "/join?code=%3Cscript%3E");
    assert!(
        !String::from_utf8(body).unwrap().contains("<script>"),
        "what's typed into the link is escaped"
    );
    // no web app on this server: no button that leads nowhere
    assert!(!body_of(server.port, "/join?code=ABCD", "").contains("/app/"));
    std::fs::create_dir_all(home.join("web")).unwrap();
    std::fs::write(home.join("web/index.html"), "<html>app</html>").unwrap();
    let page = body_of(
        server.port,
        "/join?code=ABCD-EFGH-JKMN&email=bo%40team.io",
        "",
    );
    let web = page
        .find(r#"href="/app/?code=ABCD-EFGH-JKMN&amp;email=bo%40team.io""#)
        .expect("a way in without the app");
    assert!(
        web < page.find("workboard://join").unwrap(),
        "which comes first: {}",
        page
    );
    // a phone has the app only, and Korean browsers get Korean
    let phone = "User-Agent: Mozilla/5.0 (iPhone; CPU iPhone OS 27_0) Mobile/15E148\r\n";
    assert!(!body_of(server.port, "/join?code=ABCD", phone).contains("/app/"));
    let ko = "Accept-Language: ko-KR,ko;q=0.9,en;q=0.8\r\n";
    assert!(body_of(server.port, "/join?code=ABCD", ko).contains("브라우저에서 바로 시작"));
    server.stop();
}

/// The page at `path`, asked for with these header lines too.
fn body_of(port: u16, path: &str, headers: &str) -> String {
    let (head, body) = http_get_with(port, path, &format!("Host: x\r\n{}", headers));
    assert!(head.starts_with("HTTP/1.1 200"), "{} -> {}", path, head);
    String::from_utf8(body).unwrap()
}

#[test]
fn a_copied_link_opens_the_app_and_offers_the_browser() {
    let home = TempHome::new("open-page");
    let server = Server::start_at(&home, 0);
    let page = body_of(server.port, "/open/task/42", "");
    assert!(page.contains(r#"href="workboard://task/42""#), "{}", page);
    assert!(!page.contains("/app/"), "no web app here yet: {}", page);
    std::fs::create_dir_all(home.join("web")).unwrap();
    std::fs::write(home.join("web/index.html"), "<html>app</html>").unwrap();
    let page = body_of(server.port, "/open/channel/3/77", "");
    assert!(
        page.contains(r#"href="workboard://channel/3/77""#),
        "{}",
        page
    );
    assert!(
        page.contains(r#"href="/app/?open=channel/3/77""#),
        "{}",
        page
    );
    assert!(body_of(server.port, "/open/inbox", "").contains("workboard://inbox"));
    // once an app that knows them is published, the link says which
    // workspace it is for; for each computer's own app, and not on a phone
    let updates = home.join("updates");
    std::fs::create_dir_all(&updates).unwrap();
    let with_place = r#"href="workboard://web?url=http%3A%2F%2Fx%2Fopen%2Ftask%2F42""#;
    std::fs::write(updates.join("Workboard-0.1.54-arm64.zip"), "old").unwrap();
    assert!(!body_of(server.port, "/open/task/42", "").contains(with_place));
    std::fs::write(updates.join("Workboard-0.1.55-arm64.zip"), "new").unwrap();
    let page = body_of(server.port, "/open/task/42", "");
    assert!(page.contains(with_place), "{}", page);
    let windows = "User-Agent: Mozilla/5.0 (Windows NT 10.0; Win64; x64)\r\n";
    assert!(!body_of(server.port, "/open/task/42", windows).contains(with_place));
    let phone = "User-Agent: Mozilla/5.0 (iPhone) Mobile/15E148\r\n";
    assert!(!body_of(server.port, "/open/task/42", phone).contains(with_place));
    // only places: nothing that does something, and nothing made up
    for path in [
        "/open/quick-add",
        "/open/huddle/3",
        "/open/join",
        "/open/share",
        "/open/task/x",
        "/open/task/1/2",
        "/open/task/1%22%3E%3Cscript%3E",
        "/open/",
        "/w/nosuch/open/task/1",
    ] {
        let (head, _) = http_get(server.port, path);
        assert!(head.starts_with("HTTP/1.1 404"), "{} -> {}", path, head);
    }
    server.stop();
}

// ------------------------------------------------- private conversations

fn channel<'a>(d: &'a Value, id: u64) -> Option<&'a Value> {
    d["channels"]
        .as_array()
        .and_then(|a| a.iter().find(|c| c["id"] == id))
}

/// A DM between Ann (1) and Cy (3): Bo (2) doesn't get it, and can't join
/// it, write in it or delete it by sending a doctored copy.
#[test]
fn private_conversations_reach_only_their_members_and_cannot_be_joined() {
    let home = TempHome::new("private");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b) = two_apps(server.port);
    a.change(|d| {
        d["channels"].as_array_mut().unwrap().push(json!({"id": 20, "name": "", "kind": "Direct", "topic": "", "members": [1, 3], "messages": [{"id": 21, "author": 1, "text": "secret", "ts": now()}], "last_read": 0}));
        d["channels"].as_array_mut().unwrap().push(json!({"id": 30, "name": "plans", "kind": "Channel", "private": true, "topic": "", "members": [1, 3], "messages": [{"id": 31, "author": 1, "text": "private plans", "ts": now()}], "last_read": 0}));
    });
    a.change(say("marker 1", 2201));
    b.wait("marker 1 at B", |d| {
        texts(d).contains(&"marker 1".to_string())
    });
    assert!(
        channel(&b.data, 20).is_none() && channel(&b.data, 30).is_none(),
        "B never gets them: {}",
        b.data["channels"]
    );
    assert!(
        !b.data.to_string().contains("secret"),
        "nothing of the DM reaches B"
    );
    // a new connection (welcome snapshot) doesn't carry them either
    let code = a.invite(2, Role::Member);
    let mut b2 = App::join(server.port, &code);
    b2.wait("B's second computer gets the copy", |d| {
        texts(d).contains(&"marker 1".to_string())
    });
    assert!(channel(&b2.data, 20).is_none() && channel(&b2.data, 30).is_none());

    // B sends a copy that adds B to both, writes in the DM and renames the channel
    b.change(|d| {
        d["channels"].as_array_mut().unwrap().push(json!({"id": 20, "name": "", "kind": "Direct", "topic": "", "members": [1, 2, 3], "messages": [{"id": 21, "author": 1, "text": "secret", "ts": 1}, {"id": 22, "author": 2, "text": "sneaky", "ts": now()}], "last_read": 0}));
        d["channels"].as_array_mut().unwrap().push(json!({"id": 30, "name": "taken over", "kind": "Channel", "private": false, "topic": "", "members": [1, 2, 3], "messages": [], "last_read": 0}));
    });
    b.change(say_as("marker 2", 3201, 2));
    a.wait("marker 2 at A", |d| {
        texts(d).contains(&"marker 2".to_string())
    });
    assert_eq!(
        channel(&a.data, 20).unwrap()["members"],
        json!([1, 3]),
        "B didn't get into the DM"
    );
    assert_eq!(
        channel(&a.data, 20).unwrap()["messages"]
            .as_array()
            .unwrap()
            .len(),
        1,
        "B's message didn't get in"
    );
    assert_eq!(channel(&a.data, 30).unwrap()["name"], "plans");
    assert_eq!(channel(&a.data, 30).unwrap()["private"], true);
    assert_eq!(channel(&a.data, 30).unwrap()["members"], json!([1, 3]));

    // and deleting them from B's copy deletes nothing for the team
    b.change(|d| {
        d["channels"]
            .as_array_mut()
            .unwrap()
            .retain(|c| c["id"] != 20 && c["id"] != 30);
    });
    assert!(
        b.meta().tombs.contains_key(&20) && b.meta().tombs.contains_key(&21),
        "B's copy did mark them deleted"
    );
    b.change(say_as("marker 3", 3202, 2));
    a.wait("marker 3 at A", |d| {
        texts(d).contains(&"marker 3".to_string())
    });
    assert!(
        channel(&a.data, 20).is_some_and(|c| c["messages"][0]["text"] == "secret"),
        "the DM is still there"
    );
    assert!(
        channel(&a.data, 30).is_some(),
        "the private channel is still there"
    );
    // the members keep using it
    a.change(|d| {
        let ch = d["channels"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|c| c["id"] == 20)
            .unwrap();
        ch["messages"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": 23, "author": 1, "text": "still private", "ts": now()}));
    });
    a.change(say("marker 4", 2202));
    b.wait("marker 4 at B", |d| {
        texts(d).contains(&"marker 4".to_string())
    });
    assert!(!b.data.to_string().contains("still private"));
    let canon: Value = {
        let until = Instant::now() + TICK_WAIT;
        loop {
            let c: Value = std::fs::read_to_string(home.join(workboard_server::WORKSPACE_FILE))
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or(Value::Null);
            if c.to_string().contains("still private") || Instant::now() > until {
                break c;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    assert_eq!(
        channel(&canon, 20).unwrap()["messages"]
            .as_array()
            .unwrap()
            .len(),
        2,
        "the team's copy has both DM messages"
    );
    server.stop();
}

// ------------------------------------------------------ hello size limit

/// Open a WebSocket by hand and send one text frame of `payload`; returns
/// everything the server sent back before closing (or 5 seconds).
fn raw_first_message(port: u16, payload: &[u8]) -> Vec<u8> {
    use std::io::{Read, Write};
    let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.write_all(b"GET /ws HTTP/1.1\r\nHost: x\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n").unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut head = vec![];
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        s.read_exact(&mut byte).unwrap();
        head.push(byte[0]);
    }
    let head = String::from_utf8_lossy(&head).to_string();
    assert!(head.starts_with("HTTP/1.1 101"), "{}", head);
    assert!(
        head.contains("s3pPLMBiTxaQ9kYGzzhZRbK+xOo="),
        "the accept key from RFC 6455: {}",
        head
    );
    // a masked text frame (clients always mask)
    let mut frame = vec![0x81u8, 0x80 | 127];
    frame.extend_from_slice(&(payload.len() as u64).to_be_bytes());
    let mask = [1u8, 2, 3, 4];
    frame.extend_from_slice(&mask);
    frame.extend(payload.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
    let _ = s.write_all(&frame);
    let mut out = vec![];
    let _ = s.read_to_end(&mut out);
    out
}

#[test]
fn a_huge_message_before_signing_in_is_refused_but_big_copies_go_after() {
    let home = TempHome::new("hello-size");
    let server = Server::start_at(&home, 0);
    // a small first message that isn't hello gets an answer
    let small = raw_first_message(server.port, br#"{"type":"ping"}"#);
    assert!(String::from_utf8_lossy(&small).contains("Say hello first"));
    // a big one is cut off without being read
    let mut big = br#"{"type":"hello","device":""#.to_vec();
    big.extend(std::iter::repeat_n(b'x', 200 << 10));
    big.extend_from_slice(br#""}"#);
    let out = raw_first_message(server.port, &big);
    assert!(
        !String::from_utf8_lossy(&out).contains("error"),
        "not even a refusal: {:?}",
        String::from_utf8_lossy(&out)
    );
    // signed in, a copy far over the hello limit goes through
    let (mut a, mut b) = two_apps(server.port);
    let long = "y".repeat(300 << 10);
    let l2 = long.clone();
    a.change(move |d| {
        d["channels"][0]["messages"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": 2301, "author": 1, "text": l2, "ts": now()}));
    });
    b.wait("the long message at B", |d| texts(d).contains(&long));
    server.stop();
}

// ---------------------------------------------------------- claims

/// Sign in with a claim and quit as soon as the welcome comes, before the
/// workspace goes up (the app closed right after pressing Connect).
fn claim_and_quit(port: u16, device: &str) -> Status {
    let client = Client::start(
        &format!("127.0.0.1:{}", port),
        SignIn {
            device: device.into(),
            claim: Some(1),
            ..Default::default()
        },
        Arc::new(|| {}),
    );
    let until = Instant::now() + Duration::from_secs(10);
    while Instant::now() < until {
        for e in client.events() {
            match e {
                Event::Welcome { .. } => return Status::Connected,
                Event::Status(s @ Status::Refused(_)) => return s,
                _ => {}
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("no answer to the claim");
}

#[test]
fn a_claim_whose_app_quit_can_be_made_again() {
    let home = TempHome::new("reclaim");
    let server = Server::start_with(
        &home,
        0,
        workboard_server::Options {
            claim_wait: Duration::from_secs(2),
            ..Default::default()
        },
    );
    assert_eq!(claim_and_quit(server.port, "first"), Status::Connected);
    // someone else right away: still refused
    assert!(
        matches!(claim_and_quit(server.port, "other"), Status::Refused(w) if w.contains("setting up"))
    );
    // the same computer may claim again at once
    assert_eq!(claim_and_quit(server.port, "first"), Status::Connected);
    // after claim_wait anyone may
    std::thread::sleep(Duration::from_millis(2200));
    let mut a = App::start(
        server.port,
        {
            let mut d = workspace();
            let mut meta = SyncMeta::default();
            wb_sync::stamp(&d, &mut meta, now());
            d["extra"]["sync"] = serde_json::to_value(&meta).unwrap();
            d
        },
        SignIn {
            device: "second".into(),
            claim: Some(1),
            ..Default::default()
        },
    );
    a.until("the new claim is the owner", |a| {
        a.role == Some(Role::Owner)
    });
    let devices = || {
        workboard_server::load_saved(&home)
            .map(|s| s.devices.keys().cloned().collect::<Vec<_>>())
            .unwrap_or_default()
    };
    let until = Instant::now() + TICK_WAIT;
    while !(home.join(workboard_server::WORKSPACE_FILE).is_file() && devices() == ["second"])
        && Instant::now() < until
    {
        a.pump();
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(devices(), ["second"], "the old claim is gone");
    assert!(
        home.join(workboard_server::WORKSPACE_FILE).is_file(),
        "the new claim's workspace is on the server"
    );
    server.stop();
}

// ------------------------------------------------------ broken copies

#[test]
fn a_broken_first_copy_is_ignored_and_the_server_keeps_working() {
    let home = TempHome::new("broken");
    let server = Server::start_at(&home, 0);
    let mut a = App::start(
        server.port,
        Value::Null,
        SignIn {
            claim: Some(1),
            ..Default::default()
        },
    );
    a.until("signed in", |a| a.role == Some(Role::Owner));
    for bad in [
        json!("not a workspace"),
        json!([1, 2]),
        json!({"members": [{"id": 1}], "extra": "x"}),
        json!({"members": [{"id": 1}], "extra": {"sync": {"stamps": 5}}}),
    ] {
        a.client.push(bad);
    }
    // the real copy still goes up and comes back
    let mut d = workspace();
    let mut meta = SyncMeta::default();
    wb_sync::stamp(&d, &mut meta, now());
    d["extra"]["sync"] = serde_json::to_value(&meta).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    a.client.push(d);
    let code = a.invite(2, Role::Member);
    let mut b = App::join(server.port, &code);
    b.wait("B gets the real copy", |d| {
        task_names(d) == ["Plan", "Ship"]
    });
    assert_eq!(b.data["members"][0]["role"], "Owner");
    server.stop();
}

#[test]
fn only_the_newest_copies_from_before_a_restore_are_kept() {
    let home = TempHome::new("prune");
    let server = Server::start_at(&home, 0);
    let (mut a, _b) = two_apps(server.port);
    let dir = home.join(workboard_server::BACKUP_DIR);
    std::fs::create_dir_all(&dir).unwrap();
    for i in 0..25 {
        std::fs::write(
            dir.join(format!("before-restore-20200101-0000{:02}.json", i)),
            "{}",
        )
        .unwrap();
    }
    let until = Instant::now() + TICK_WAIT;
    while !home.join(workboard_server::WORKSPACE_FILE).is_file() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(50));
    }
    let backup = home.join("manual.json");
    std::fs::copy(home.join(workboard_server::WORKSPACE_FILE), &backup).unwrap();
    let res = workboard_server::admin_request(
        &home,
        &json!({"restore": backup.to_string_lossy()}),
        TICK_WAIT,
    )
    .unwrap()
    .expect("answered");
    assert_eq!(res["ok"], true, "{}", res);
    let kept = workboard_server::backup_files(&dir, "before-restore");
    assert_eq!(kept.len(), workboard_server::KEEP_BEFORE_RESTORE);
    assert!(
        !kept[0].ends_with("before-restore-20200101-000000.json"),
        "the oldest went first"
    );
    assert!(
        !kept.last().unwrap().to_string_lossy().contains("20200101"),
        "the new one is kept"
    );
    a.pump();
    // a file that isn't a workspace isn't restored
    std::fs::write(&backup, "[1, 2, 3]").unwrap();
    let res = workboard_server::admin_request(
        &home,
        &json!({"restore": backup.to_string_lossy()}),
        TICK_WAIT,
    )
    .unwrap()
    .expect("answered");
    assert_eq!(res["ok"], false, "{}", res);
    server.stop();
}

// ---------------------------------------------------- requests and calls

#[test]
fn a_request_made_while_reconnecting_goes_once_back_in() {
    let home = TempHome::new("queued");
    let server = Server::start_at(&home, 0);
    let port = server.port;
    let (mut a, _b) = two_apps(port);
    server.stop();
    a.wait_status(
        |s| matches!(s, Status::Reconnecting(_)),
        "A notices the server is gone",
    );
    a.client.send(Msg::CreateInvite {
        member: 3,
        role: Role::Member,
    });
    std::thread::sleep(Duration::from_millis(300));
    let server = Server::start_at(&home, port);
    a.wait_status(|s| *s == Status::Connected, "A reconnects");
    a.until("the code asked for while offline", |a| {
        a.invites.iter().any(|(m, _)| *m == 3)
    });
    server.stop();
}

#[test]
fn a_refused_call_says_which_conversation() {
    let home = TempHome::new("calldenied");
    let server = Server::start_at(&home, 0);
    let (_a, b) = two_apps(server.port);
    // voice isn't set up on this server: the refusal names the conversation
    b.client.send(Msg::CallJoin { channel: 10 });
    let until = Instant::now() + Duration::from_secs(10);
    let mut got = None;
    while got.is_none() && Instant::now() < until {
        for e in b.client.events() {
            if let Event::CallDenied { channel, why } = e {
                got = Some((channel, why));
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let (channel, why) = got.expect("a call refusal");
    assert_eq!(channel, 10);
    assert!(why.contains("aren't set up"), "{}", why);
    server.stop();
}

fn chan_mut(d: &mut Value, id: u64) -> &mut Value {
    d["channels"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|c| c["id"] == id)
        .unwrap()
}

/// Bo (2) is taken out of a private channel, and another channel is made
/// private without him: both leave his copy, nothing counts as deleted, and
/// what he sends afterwards deletes nothing for the others.
#[test]
fn someone_taken_out_of_a_private_channel_loses_it_without_deleting_it() {
    let home = TempHome::new("removed");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b) = two_apps(server.port);
    a.change(|d| {
        d["channels"].as_array_mut().unwrap().push(json!({"id": 30, "name": "plans", "kind": "Channel", "private": true, "topic": "", "members": [1, 2, 3], "messages": [{"id": 31, "author": 1, "text": "plans for all three", "ts": now()}], "last_read": 0}));
        d["channels"].as_array_mut().unwrap().push(json!({"id": 40, "name": "open", "kind": "Channel", "topic": "", "members": [1, 3], "messages": [{"id": 41, "author": 3, "text": "open talk", "ts": now()}], "last_read": 0}));
    });
    b.wait("B gets both channels", |d| {
        channel(d, 30).is_some() && channel(d, 40).is_some()
    });

    a.change(|d| chan_mut(d, 30)["members"] = json!([1, 3]));
    a.change(|d| chan_mut(d, 40)["private"] = json!(true));
    a.change(say("marker 1", 2301));
    b.wait("marker 1 at B", |d| {
        texts(d).contains(&"marker 1".to_string())
    });
    assert!(
        channel(&b.data, 30).is_none() && channel(&b.data, 40).is_none(),
        "both left B's copy: {}",
        b.data["channels"]
    );
    let m = b.meta();
    for id in [30, 31, 40, 41] {
        assert!(
            !m.tombs.contains_key(&id)
                && !m.stamps.contains_key(&id)
                && !m.hashes.contains_key(&id),
            "no bookkeeping for {} at B",
            id
        );
    }
    // B keeps working; nothing of it deletes the channels for the others
    b.change(say_as("marker 2", 3301, 2));
    assert!(!b.meta().tombs.contains_key(&30) && !b.meta().tombs.contains_key(&40));
    a.wait("marker 2 at A", |d| {
        texts(d).contains(&"marker 2".to_string())
    });
    assert!(channel(&a.data, 30).is_some_and(|c| c["messages"][0]["text"] == "plans for all three"));
    assert!(channel(&a.data, 40).is_some_and(|c| c["messages"][0]["text"] == "open talk"));
    // and taken back in, B gets it again
    a.change(|d| chan_mut(d, 30)["members"] = json!([1, 2, 3]));
    b.wait("B back in plans", |d| {
        channel(d, 30).is_some_and(|c| c["messages"][0]["text"] == "plans for all three")
    });
    server.stop();
}

/// Ann's Personal space (with its list and task) and her private doc never
/// reach Bo, and nothing Bo sends changes or deletes them; a copy of them
/// Bo still has from an older version leaves his copy.
#[test]
fn personal_spaces_and_private_docs_stay_with_their_owner() {
    let home = TempHome::new("personal");
    let server = Server::start_at(&home, 0);
    let mut ws = workspace();
    ws["spaces"] = json!([
        {"id": 50, "name": "Personal", "color": [1, 2, 3], "statuses": [], "folders": [], "lists": [{"id": 51, "name": "Ann's list"}], "private_owner": 1},
        {"id": 60, "name": "Team", "color": [1, 2, 3], "statuses": [], "folders": [], "lists": [{"id": 61, "name": "Team list"}]}
    ]);
    ws["tasks"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id": 52, "list_id": 51, "name": "Ann's own task", "activity": []}));
    ws["docs"] = json!([
        {"id": 80, "owner": 1, "private": true, "title": "Diary", "body": "dear diary", "created": 0, "updated": 0},
        {"id": 81, "owner": 1, "private": true, "parent": 80, "title": "Diary page", "body": "more", "created": 0, "updated": 0},
        {"id": 82, "owner": 1, "private": false, "title": "Handbook", "body": "for all", "created": 0, "updated": 0}
    ]);
    let mut a = App::connect(server.port, Some(ws));
    a.wait("A's copy on the server", |_| true);
    a.until("A is the owner", |a| a.role == Some(Role::Owner));
    let code = a.invite(2, Role::Member);
    let mut b = App::join(server.port, &code);
    b.wait("B gets the team's copy", |d| {
        d["docs"].as_array().is_some_and(|x| !x.is_empty())
    });
    let text = b.data.to_string();
    assert!(
        !text.contains("Ann's list")
            && !text.contains("Ann's own task")
            && !text.contains("dear diary")
            && !text.contains("Diary page"),
        "B gets none of it: {}",
        text
    );
    assert!(text.contains("Handbook") && text.contains("Team list"));

    // B sends a copy that renames all of them, then one that deletes them
    b.change(|d| {
        d["spaces"].as_array_mut().unwrap().push(json!({"id": 50, "name": "Taken", "color": [1, 2, 3], "statuses": [], "folders": [], "lists": [{"id": 51, "name": "Taken list"}], "private_owner": 2}));
        d["tasks"].as_array_mut().unwrap().push(json!({"id": 52, "list_id": 51, "name": "Taken task", "activity": []}));
        d["docs"].as_array_mut().unwrap().push(json!({"id": 80, "owner": 2, "private": false, "title": "Read it", "body": "", "created": 0, "updated": 0}));
    });
    b.change(|d| {
        d["spaces"]
            .as_array_mut()
            .unwrap()
            .retain(|s| s["id"] != 50);
        d["tasks"].as_array_mut().unwrap().retain(|t| t["id"] != 52);
        d["docs"].as_array_mut().unwrap().retain(|x| x["id"] != 80);
    });
    assert!(b.meta().tombs.contains_key(&50) && b.meta().tombs.contains_key(&52));
    b.change(say_as("marker 1", 3401, 2));
    a.wait("marker 1 at A", |d| {
        texts(d).contains(&"marker 1".to_string())
    });
    let sp = a.data["spaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == 50)
        .expect("Ann's space is still there");
    assert_eq!(
        (sp["name"].as_str(), sp["private_owner"].as_u64()),
        (Some("Personal"), Some(1))
    );
    assert!(task_names(&a.data).contains(&"Ann's own task".to_string()));
    let diary = a.data["docs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["id"] == 80)
        .expect("the diary is still there");
    assert_eq!(diary["body"], "dear diary");

    // an older app's copy of them leaves B's copy with the next update
    b.data["spaces"].as_array_mut().unwrap().push(json!({"id": 50, "name": "Personal", "color": [1, 2, 3], "statuses": [], "folders": [], "lists": [{"id": 51, "name": "Ann's list"}], "private_owner": 1}));
    a.change(say("marker 2", 2401));
    b.wait("marker 2 at B", |d| {
        texts(d).contains(&"marker 2".to_string())
    });
    assert!(!b.data["spaces"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s["id"] == 50));
    server.stop();
}

#[test]
fn a_server_whose_workspace_file_went_missing_is_not_up_for_grabs() {
    let home = TempHome::new("lostfile");
    let options = || workboard_server::Options {
        claim_wait: Duration::from_millis(100),
        ..Default::default()
    };
    let server = Server::start_with(&home, 0, options());
    let port = server.port;
    let (_a, _b) = two_apps(port);
    let until = Instant::now() + TICK_WAIT;
    while !home.join(workboard_server::WORKSPACE_FILE).is_file() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(50));
    }
    server.stop();
    std::fs::remove_file(home.join(workboard_server::WORKSPACE_FILE)).unwrap();
    std::thread::sleep(Duration::from_millis(200));
    // server.json is still there: long past claim_wait, a stranger still can't claim it
    let server = Server::start_with(&home, port, options());
    let mut x = App::start(
        port,
        workspace(),
        SignIn {
            claim: Some(1),
            ..Default::default()
        },
    );
    assert!(refused_with(&mut x, "claim refused").contains("restore"));
    let saved = workboard_server::load_saved(&home).unwrap();
    assert_eq!(
        saved.role_of(1),
        Role::Owner,
        "the owner and their computers are kept"
    );
    assert_eq!(saved.devices.len(), 2);
    server.stop();
}

// ------------------------------------------------------------ iPhone pushes

/// Stands in for the webhooks' and commands' addresses: notes each request
/// and answers with `answer`.
#[derive(Debug, Default)]
struct FakePoster {
    got: std::sync::Mutex<Vec<(String, Value)>>,
    answer: std::sync::Mutex<String>,
}

impl workboard_server::hooks::Poster for FakePoster {
    fn post(&self, url: &str, body: &Value) -> Result<String, String> {
        self.got
            .lock()
            .unwrap()
            .push((url.to_string(), body.clone()));
        Ok(self.answer.lock().unwrap().clone())
    }
}

fn message_with<'a>(d: &'a Value, text: &str) -> Option<&'a Value> {
    d["channels"][0]["messages"]
        .as_array()?
        .iter()
        .find(|m| m["text"] == text)
}

/// Webhooks and slash commands: an owner sets them up; a POST to an
/// incoming webhook's address posts under its name; a channel's new
/// messages go to its outgoing webhook, whose answer is posted; a slash
/// command's answer is posted too. A member can't set them up.
#[test]
fn webhooks_and_slash_commands_post_under_their_names() {
    let home = TempHome::new("hooks");
    let fake = Arc::new(FakePoster::default());
    let opts = workboard_server::Options {
        poster: Some(fake.clone()),
        ..Default::default()
    };
    let server = Server::start_with(&home, 0, opts);
    let port = server.port;
    let (mut a, mut b) = two_apps(port);
    // a member may not
    b.client.send(Msg::HookAdd {
        hook: wb_net::HookInfo {
            kind: "in".into(),
            channel: 10,
            name: "Sneaky".into(),
            ..Default::default()
        },
    });
    b.until("turned down", |b| !b.denied.is_empty());
    // incoming
    a.client.send(Msg::HookAdd {
        hook: wb_net::HookInfo {
            kind: "in".into(),
            channel: 10,
            name: "CI".into(),
            ..Default::default()
        },
    });
    a.until("the webhook listed", |a| {
        a.integrations.as_ref().is_some_and(|(h, _)| h.len() == 1)
    });
    let token = a.integrations.as_ref().unwrap().0[0].token.clone();
    assert_eq!(token.len(), 36);
    let (head, _) = http_post(
        port,
        &format!("/hooks/{}", token),
        r#"{"text": "Build passed"}"#,
    );
    assert!(head.starts_with("HTTP/1.1 200"), "{}", head);
    let (head, _) = http_post(port, "/hooks/nope", r#"{"text": "x"}"#);
    assert!(head.starts_with("HTTP/1.1 404"), "{}", head);
    b.wait("the webhook's message at B", |d| {
        message_with(d, "Build passed").is_some()
    });
    let m = message_with(&b.data, "Build passed").unwrap();
    assert_eq!(m["bot"], "CI");
    assert_eq!(m["author"], 1, "its setter's");
    // outgoing, with a trigger word; the answer comes back under its name
    *fake.answer.lock().unwrap() = r#"{"text": "pong"}"#.into();
    a.client.send(Msg::HookAdd {
        hook: wb_net::HookInfo {
            kind: "out".into(),
            channel: 10,
            name: "Pinger".into(),
            url: "https://bots.example/ping".into(),
            trigger: "!ping".into(),
            ..Default::default()
        },
    });
    a.until("two webhooks", |a| {
        a.integrations.as_ref().is_some_and(|(h, _)| h.len() == 2)
    });
    b.change(in_general("no trigger here", 4001, 2));
    b.change(in_general("!ping are you there", 4002, 2));
    a.wait("the answer at A", |d| message_with(d, "pong").is_some());
    assert_eq!(message_with(&a.data, "pong").unwrap()["bot"], "Pinger");
    {
        let got = fake.got.lock().unwrap();
        assert_eq!(got.len(), 1, "only the message with the trigger word");
        assert_eq!(got[0].0, "https://bots.example/ping");
        assert_eq!(got[0].1["text"], "!ping are you there");
        assert_eq!(got[0].1["user_id"], 2);
        assert_eq!(got[0].1["channel_name"], "general");
    }
    // a slash command
    *fake.answer.lock().unwrap() = r#"{"text": "Deployed v2"}"#.into();
    a.client.send(Msg::CommandAdd {
        command: wb_net::CommandInfo {
            name: "/Deploy".into(),
            description: "Ship it".into(),
            url: "https://bots.example/deploy".into(),
        },
    });
    a.until("the command listed", |a| {
        a.integrations.as_ref().is_some_and(|(_, c)| c.len() == 1)
    });
    // a member sees the command but not its address
    b.client.send(Msg::Integrations);
    b.until("B's list", |b| b.integrations.is_some());
    let (hooks, cmds) = b.integrations.clone().unwrap();
    assert!(hooks.is_empty(), "webhooks are for owners and admins");
    assert_eq!(cmds[0].name, "deploy");
    assert!(cmds[0].url.is_empty());
    b.client.send(Msg::Command {
        channel: 10,
        parent: None,
        name: "deploy".into(),
        text: "v2".into(),
        lang: String::new(),
    });
    a.wait("the command's answer", |d| {
        message_with(d, "Deployed v2").is_some()
    });
    assert_eq!(
        message_with(&a.data, "Deployed v2").unwrap()["bot"],
        "/deploy"
    );
    assert_eq!(fake.got.lock().unwrap().last().unwrap().1["text"], "v2");
    // a command that isn't there
    b.client.send(Msg::Command {
        channel: 10,
        parent: None,
        name: "nope".into(),
        text: String::new(),
        lang: String::new(),
    });
    b.until("turned down", |b| b.denied.len() == 2);
}

/// Stands in for GitHub: each sign-in code is a person, who sees these
/// installations and, in each, these repositories.
#[derive(Debug, Default)]
struct FakeGithub {
    people: std::sync::Mutex<
        std::collections::HashMap<
            String,
            Vec<(
                workboard_server::github::Installation,
                Vec<workboard_server::github::Repo>,
            )>,
        >,
    >,
}

impl workboard_server::github::GithubApi for FakeGithub {
    fn user_token(
        &self,
        _cfg: &workboard_server::github::GithubCfg,
        code: &str,
    ) -> Result<String, String> {
        self.people
            .lock()
            .unwrap()
            .contains_key(code)
            .then(|| format!("token-{}", code))
            .ok_or_else(|| "bad_verification_code".into())
    }
    fn installations(
        &self,
        token: &str,
    ) -> Result<Vec<workboard_server::github::Installation>, String> {
        let code = token.trim_start_matches("token-");
        Ok(self.people.lock().unwrap()[code]
            .iter()
            .map(|(i, _)| i.clone())
            .collect())
    }
    fn repos(&self, token: &str, id: u64) -> Result<Vec<workboard_server::github::Repo>, String> {
        let code = token.trim_start_matches("token-");
        Ok(self.people.lock().unwrap()[code]
            .iter()
            .find(|(i, _)| i.id == id)
            .map(|(_, r)| r.clone())
            .unwrap_or_default())
    }
}

const GH_SECRET: &str = "webhook-secret-for-tests";

fn gh_repo(id: u64, name: &str) -> workboard_server::github::Repo {
    workboard_server::github::Repo {
        id,
        name: name.into(),
    }
}

/// A POST to `path` with these extra header lines (each ending in \r\n).
fn http_post_with(port: u16, path: &str, headers: &str, body: &str) -> (String, String) {
    use std::io::{Read, Write};
    let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.write_all(format!("POST {} HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\n{}Content-Length: {}\r\nConnection: close\r\n\r\n{}", path, headers, body.len(), body).as_bytes()).unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    let (h, b) = out.split_once("\r\n\r\n").unwrap();
    (h.to_string(), b.to_string())
}

/// A GitHub event as GitHub sends it: signed with `secret`.
fn gh_event(port: u16, event: &str, body: &Value, secret: &str) -> String {
    use hmac::{KeyInit, Mac};
    let body = body.to_string();
    let mut mac = hmac::Hmac::<sha2::Sha256>::new_from_slice(secret.as_bytes()).unwrap();
    mac.update(body.as_bytes());
    let sig: String = mac
        .finalize()
        .into_bytes()
        .iter()
        .map(|b| format!("{:02x}", b))
        .collect();
    let headers = format!(
        "X-GitHub-Event: {}\r\nX-Hub-Signature-256: sha256={}\r\n",
        event, sig
    );
    http_post_with(port, "/github/events", &headers, &body).0
}

fn gh_pr(installation: u64, repo_id: u64, repo: &str, number: u64, title: &str) -> Value {
    json!({
        "action": "opened",
        "installation": {"id": installation},
        "repository": {"id": repo_id, "full_name": repo},
        "sender": {"login": "octocat"},
        "pull_request": {"number": number, "title": title, "draft": false,
            "html_url": format!("https://github.com/{}/pull/{}", repo, number)}
    })
}

fn github_command(app: &mut App, text: &str, lang: &str) {
    app.client.send(Msg::Command {
        channel: 10,
        parent: None,
        name: "github".into(),
        text: text.into(),
        lang: lang.into(),
    });
}

fn text_has(d: &Value, part: &str) -> bool {
    d["channels"][0]["messages"].as_array().is_some_and(|ms| {
        ms.iter()
            .any(|m| m["text"].as_str().unwrap_or("").contains(part))
    })
}

/// GitHub the way Slack's app works: an owner connects the workspace by
/// signing in on GitHub, subscribes a channel with /github, and the pull
/// requests GitHub sends (signed) are posted there. Unsigned events, members,
/// repositories the person who connected can't see and installations
/// nobody connected get nothing.
#[test]
fn github_subscriptions_post_pull_requests_from_connected_installations() {
    let home = TempHome::new("github");
    let fake = Arc::new(FakeGithub::default());
    fake.people.lock().unwrap().insert(
        "ann-code".into(),
        vec![(
            workboard_server::github::Installation {
                id: 77,
                account: "chagok-teams".into(),
            },
            vec![gh_repo(501, "chagok-teams/web")],
        )],
    );
    fake.people
        .lock()
        .unwrap()
        .insert("nobody-code".into(), vec![]);
    let opts = workboard_server::Options {
        github: Some(Arc::new(workboard_server::github::GithubSetup {
            cfg: serde_json::from_value(json!({
                "app_slug": "workboard-test",
                "client_id": "Iv1.test",
                "client_secret": "client-secret",
                "webhook_secret": GH_SECRET,
            }))
            .unwrap(),
            api: fake.clone(),
        })),
        ..Default::default()
    };
    let server = Server::start_with(&home, 0, opts);
    let port = server.port;
    let (mut a, mut b) = two_apps(port);

    // GitHub's events need its signature
    let event = gh_pr(77, 501, "chagok-teams/web", 1, "Unsigned");
    let (head, _) = http_post_with(
        port,
        "/github/events",
        "X-GitHub-Event: pull_request\r\n",
        &event.to_string(),
    );
    assert!(head.starts_with("HTTP/1.1 401"), "{}", head);
    let head = gh_event(port, "pull_request", &event, "a guess");
    assert!(head.starts_with("HTTP/1.1 401"), "{}", head);
    let head = gh_event(port, "ping", &json!({"zen": "hi"}), GH_SECRET);
    assert!(head.starts_with("HTTP/1.1 200"), "{}", head);

    // /github is offered, but not before GitHub is connected
    a.client.send(Msg::Integrations);
    a.until("the commands", |a| {
        a.integrations
            .as_ref()
            .is_some_and(|(_, c)| c.iter().any(|c| c.name == "github"))
    });
    github_command(&mut a, "subscribe chagok-teams/web", "");
    a.until("not connected yet", |a| a.denied.len() == 1);
    assert!(a.denied[0].contains("Connect GitHub"), "{:?}", a.denied);

    // only an owner or admin connects
    b.client.send(Msg::GithubConnect);
    b.until("turned down", |b| b.denied.len() == 1);
    a.client.send(Msg::GithubConnect);
    a.until("the sign-in page", |a| a.github_link.is_some());
    let link = a.github_link.clone().unwrap();
    assert!(
        link.starts_with("https://github.com/login/oauth/authorize?client_id=Iv1.test&state="),
        "{}",
        link
    );
    let state = link.rsplit_once("state=").unwrap().1.to_string();
    // a made-up state, and someone with no installation
    let (_, page) = http_get(port, "/github/callback?code=ann-code&state=made-up");
    assert!(String::from_utf8_lossy(&page).contains("used already or is too old"));
    let (_, page) = http_get(
        port,
        &format!("/github/callback?code=nobody-code&state={}", state),
    );
    let page = String::from_utf8_lossy(&page).to_string();
    assert!(
        page.contains("installed on an organization you can see"),
        "{}",
        page
    );
    assert!(page.contains("https://github.com/apps/workboard-test/installations/new?state="));
    // the install link's state signs in once more
    let state = page
        .split("state=")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap()
        .to_string();
    let (_, page) = http_get(
        port,
        &format!("/github/callback?code=ann-code&state={}", state),
    );
    let page = String::from_utf8_lossy(&page).to_string();
    assert!(
        page.contains("Connected to Team: chagok-teams (1)"),
        "{}",
        page
    );
    let (_, page) = http_get(
        port,
        &format!("/github/callback?code=ann-code&state={}", state),
    );
    assert!(
        String::from_utf8_lossy(&page).contains("used already"),
        "once only"
    );

    a.client.send(Msg::GithubGet);
    a.until("connected", |a| {
        a.github.as_ref().is_some_and(|g| !g.accounts.is_empty())
    });
    let info = a.github.clone().unwrap();
    assert!(info.ready);
    assert_eq!(info.accounts[0].login, "chagok-teams");
    assert_eq!(info.accounts[0].repos, ["chagok-teams/web"]);
    b.client.send(Msg::GithubGet);
    b.until("B's view", |b| b.github.is_some());
    assert!(
        b.github.as_ref().unwrap().accounts[0].repos.is_empty(),
        "members aren't told the repositories"
    );

    // a member can't subscribe; nor can anyone to a repository nobody here sees
    github_command(&mut b, "subscribe chagok-teams/web", "");
    b.until("turned down", |b| b.denied.len() == 2);
    assert!(b.denied[1].contains("owner or admin"), "{:?}", b.denied);
    github_command(&mut a, "subscribe chagok-teams/secret", "");
    github_command(&mut a, "subscribe someone-else/app", "");
    a.until("both turned down", |a| a.denied.len() == 3);
    assert!(
        a.denied[1].contains("isn't one GitHub lets"),
        "{:?}",
        a.denied
    );

    // subscribed, said in the subscriber's language
    github_command(
        &mut a,
        "subscribe https://github.com/chagok-teams/web",
        "ko",
    );
    b.wait("the subscription said", |d| {
        text_has(d, "chagok-teams/web 구독했습니다: PR, 이슈")
    });
    let said = b.data["channels"][0]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["text"].as_str().unwrap_or("").contains("구독했습니다"))
        .unwrap()
        .clone();
    assert_eq!(said["bot"], "GitHub");
    assert_eq!(said["author"], 1);

    // a pull request of the repository is posted; others aren't
    let head = gh_event(
        port,
        "pull_request",
        &gh_pr(
            99,
            501,
            "chagok-teams/web",
            2,
            "From an installation nobody connected",
        ),
        GH_SECRET,
    );
    assert!(head.starts_with("HTTP/1.1 200"), "{}", head);
    gh_event(
        port,
        "pull_request",
        &gh_pr(77, 502, "chagok-teams/secret", 3, "Another repository"),
        GH_SECRET,
    );
    gh_event(
        port,
        "pull_request",
        &gh_pr(77, 501, "chagok-teams/web", 4, "Fix login"),
        GH_SECRET,
    );
    b.wait("the pull request at B", |d| text_has(d, "Fix login"));
    assert!(text_has(&b.data, "**풀 리퀘스트 열림** · chagok-teams/web"));
    assert!(text_has(
        &b.data,
        "[#4 Fix login](https://github.com/chagok-teams/web/pull/4)"
    ));
    assert!(!text_has(&b.data, "nobody connected"));
    assert!(!text_has(&b.data, "Another repository"));
    // with the card newer apps draw in place of the text
    let card = b.data["channels"][0]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["text"].as_str().unwrap_or("").contains("Fix login"))
        .unwrap()["github"]
        .clone();
    assert_eq!(card["kind"], "opened");
    assert_eq!(card["number"], 4);
    assert_eq!(card["url"], "https://github.com/chagok-teams/web/pull/4");

    // anyone in the channel lists; an owner unsubscribes
    github_command(&mut b, "subscribe list", "");
    a.wait("the list", |d| {
        text_has(d, "This channel is subscribed to:")
    });
    // (A's last view is from before B subscribed: wait for the answer to
    // this, so the next event comes after the server took it)
    a.github = None;
    a.client.send(Msg::GithubUnsubscribe {
        channel: 10,
        repo: "chagok-teams/web".into(),
    });
    a.until("no subscription", |a| {
        a.github.as_ref().is_some_and(|g| g.subs.is_empty())
    });
    gh_event(
        port,
        "pull_request",
        &gh_pr(77, 501, "chagok-teams/web", 5, "After unsubscribing"),
        GH_SECRET,
    );
    // subscribed again; then the app is uninstalled from the organization
    github_command(&mut a, "subscribe chagok-teams/web", "");
    a.wait("subscribed again", |d| {
        text_has(d, "Subscribed to chagok-teams/web: pull requests, issues.")
    });
    gh_event(
        port,
        "installation",
        &json!({"action": "deleted", "installation": {"id": 77}}),
        GH_SECRET,
    );
    a.client.send(Msg::GithubGet);
    a.until("forgotten", |a| {
        a.github
            .as_ref()
            .is_some_and(|g| g.accounts.is_empty() && g.subs.is_empty())
    });
    gh_event(
        port,
        "pull_request",
        &gh_pr(77, 501, "chagok-teams/web", 6, "After uninstalling"),
        GH_SECRET,
    );
    std::thread::sleep(Duration::from_millis(300));
    a.wait("caught up", |_| true);
    assert!(!text_has(&a.data, "After unsubscribing"));
    assert!(!text_has(&a.data, "After uninstalling"));
    // kept in server.json
    server.stop();
    let saved = workboard_server::load_saved(&home).unwrap();
    assert!(saved.github.installs.is_empty());
}

/// A server without github.json: its GitHub addresses turn everything down
/// and /github isn't there.
#[test]
fn without_github_set_up_its_addresses_turn_everything_down() {
    let home = TempHome::new("no-github");
    let server = Server::start_at(&home, 0);
    let port = server.port;
    let (mut a, _b) = two_apps(port);
    let head = gh_event(port, "ping", &json!({}), "");
    assert!(head.starts_with("HTTP/1.1 503"), "{}", head);
    let (head, page) = http_get(port, "/github/callback?code=x&state=y");
    assert!(head.starts_with("HTTP/1.1 200"), "{}", head);
    assert!(String::from_utf8_lossy(&page).contains("set up on this server"));
    a.client.send(Msg::Integrations);
    a.until("the commands", |a| a.integrations.is_some());
    assert!(a.integrations.as_ref().unwrap().1.is_empty());
    github_command(&mut a, "subscribe chagok-teams/web", "");
    a.until("no such command", |a| a.denied.len() == 1);
    a.client.send(Msg::GithubConnect);
    a.until("not set up", |a| a.denied.len() == 2);
    a.client.send(Msg::GithubGet);
    a.until("GitHub off", |a| a.github.is_some());
    assert!(!a.github.as_ref().unwrap().ready);
    server.stop();
}

/// Stands in for APNs: notes what would have gone out, and answers "gone"
/// for the tokens in `gone`.
#[derive(Debug, Default)]
struct FakePush {
    sent: std::sync::Mutex<Vec<(String, String, Value)>>,
    gone: std::sync::Mutex<Vec<String>>,
    /// (token, platform) of each notification
    platforms: std::sync::Mutex<Vec<(String, String)>>,
}

impl workboard_server::push::Sender for FakePush {
    fn send(
        &self,
        platform: &str,
        env: &str,
        token: &str,
        payload: &Value,
    ) -> workboard_server::push::Outcome {
        self.platforms
            .lock()
            .unwrap()
            .push((token.to_string(), platform.to_string()));
        self.sent
            .lock()
            .unwrap()
            .push((env.to_string(), token.to_string(), payload.clone()));
        if self.gone.lock().unwrap().iter().any(|t| t == token) {
            workboard_server::push::Outcome::Gone
        } else {
            workboard_server::push::Outcome::Sent
        }
    }
}

impl FakePush {
    /// What went to `token` so far.
    fn to(&self, token: &str) -> Vec<Value> {
        self.sent
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, t, _)| t == token)
            .map(|(_, _, p)| p.clone())
            .collect()
    }
}

fn wait_for(what: &str, cond: impl Fn() -> bool) {
    let until = Instant::now() + Duration::from_secs(15);
    while Instant::now() < until {
        if cond() {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("timed out waiting for: {}", what);
}

fn connections(port: u16) -> u64 {
    let (_, body) = http_get(port, "/health");
    serde_json::from_slice::<Value>(&body).unwrap()["connections"]
        .as_u64()
        .unwrap()
}

/// The push tokens server.json holds: device id -> token.
fn saved_tokens(home: &PathBuf) -> Vec<(String, String)> {
    workboard_server::load_saved(home)
        .map(|s| s.push.into_iter().map(|(d, t)| (d, t.token)).collect())
        .unwrap_or_default()
}

/// An iPhone signing in as `member` (with a code from `owner`), sending its
/// push token the way the iOS app does, then going away (app in the background).
fn phone(
    owner: &mut App,
    port: u16,
    member: u64,
    token: &str,
    home: &PathBuf,
) -> (String, Option<String>) {
    phone_with(owner, port, member, token, home, None)
}

/// `phone`, with the notification choices the iPhone app sends with its token.
fn phone_with(
    owner: &mut App,
    port: u16,
    member: u64,
    token: &str,
    home: &PathBuf,
    prefs: Option<wb_net::PushPrefs>,
) -> (String, Option<String>) {
    let code = owner.invite(member, Role::Member);
    let mut p = App::join(port, &code);
    p.wait("the phone gets the team's copy", |_| true);
    p.client.send(Msg::PushToken {
        token: token.to_string(),
        platform: "ios".into(),
        env: "development".into(),
        workspace: None,
        prefs,
    });
    let device = p.device.clone();
    wait_for("the token in server.json", || {
        saved_tokens(home).contains(&(device.clone(), token.to_string()))
    });
    let before = connections(port);
    let t = p.token.clone();
    drop(p);
    wait_for("the phone's connection gone", || connections(port) < before);
    (device, t)
}

fn in_general(text: &str, id: u64, author: u64) -> impl FnOnce(&mut Value) + '_ {
    move |d: &mut Value| {
        d["channels"][0]["messages"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": id, "author": author, "text": text, "ts": now() / 1000}));
    }
}

/// Read on the Mac while my iPhone is away: the phone gets one quiet push
/// with what changed (a burst of reading is one push), so its icon's number
/// and notifications can follow without opening the app. Nothing goes to it
/// while it is connected (it hears of it there), nor to anyone else's phone.
#[test]
fn reading_on_the_mac_reaches_my_away_iphone_as_one_quiet_push() {
    use wb_sync::mine::{collect, MineView};
    let home = TempHome::new("read-push");
    let fake = Arc::new(FakePush::default());
    let server = Server::start_with(
        &home,
        0,
        workboard_server::Options {
            push: Some(fake.clone()),
            read_push_quiet: Duration::from_millis(300),
            ..Default::default()
        },
    );
    let port = server.port;
    let (mut a, mut b) = two_apps(port);
    // someone else's phone, away
    let bo = "b2".repeat(32);
    phone(&mut a, port, 3, &bo, &home);
    // my phone: sends its token, then goes to the background
    let mine = second_device(port, &mut a);
    let ann = "a1".repeat(32);
    mine.client.send(Msg::PushToken {
        token: ann.clone(),
        platform: "ios".into(),
        env: "development".into(),
        workspace: Some("w1".into()),
        prefs: None,
    });
    let (device, token) = (mine.device.clone(), mine.token.clone());
    wait_for("the token in server.json", || {
        saved_tokens(&home).contains(&(device.clone(), ann.clone()))
    });
    let before = connections(port);
    drop(mine);
    wait_for("the phone's connection gone", || connections(port) < before);
    a.until("A's state", |a| a.mine.is_some());

    // the Mac reads #general, then a DM, a moment apart
    let mut mac = MineView::default();
    mac.read.insert(10, 500);
    let first = collect(&mac, &json!({}), now());
    a.client.send(Msg::Mine {
        data: first.clone(),
    });
    std::thread::sleep(Duration::from_millis(100));
    mac.read.insert(20, 600);
    a.client.send(Msg::Mine {
        data: collect(&mac, &first, now() + 1),
    });
    wait_for("a quiet push to my phone", || !fake.to(&ann).is_empty());
    std::thread::sleep(Duration::from_millis(1500));
    let got = fake.to(&ann);
    assert_eq!(got.len(), 1, "one push for the burst: {:?}", got);
    let p = &got[0];
    assert_eq!(
        p["aps"],
        json!({"content-available": 1}),
        "no banner, no sound"
    );
    assert_eq!(p["ws"], "w1", "for that workspace");
    assert_eq!(p["mine"]["read"]["10"]["ts"], 500);
    assert_eq!(p["mine"]["read"]["20"]["ts"], 600);
    assert!(fake.to(&bo).is_empty(), "never anyone else's phone");

    // with my phone connected it hears of it there: no push
    let mut back = App::start(
        port,
        Value::Null,
        SignIn {
            token,
            device: device.clone(),
            ..Default::default()
        },
    );
    back.until("the phone's state", |p| p.mine.is_some());
    mac.read.insert(10, 700);
    let known = a.mine.clone().unwrap();
    a.client.send(Msg::Mine {
        data: collect(&mac, &known, now() + 2),
    });
    back.until("the phone hears it on its connection", |p| {
        p.mine
            .as_ref()
            .is_some_and(|m| m["read"]["10"]["ts"] == 700)
    });
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(fake.to(&ann).len(), 1, "nothing more pushed");
    b.pump();
}

/// A phone's choices (sent with its token) decide its pushes: a keyword
/// notifies like a mention, a channel set to nothing stays quiet.
#[test]
fn iphones_follow_the_choices_sent_with_their_token() {
    let home = TempHome::new("push-prefs");
    let fake = Arc::new(FakePush::default());
    let opts = || workboard_server::Options {
        push: Some(fake.clone()),
        ..Default::default()
    };
    let server = Server::start_with(&home, 0, opts());
    let port = server.port;
    let (mut a, mut b) = two_apps(port);
    let ann = "a1".repeat(32);
    let prefs = wb_net::PushPrefs {
        keywords: vec!["deploy".into()],
        ..Default::default()
    };
    phone_with(&mut a, port, 1, &ann, &home, Some(prefs));
    let kept = workboard_server::load_saved(&home)
        .unwrap()
        .push
        .into_values()
        .find(|t| t.token == ann)
        .unwrap();
    assert_eq!(
        kept.prefs.unwrap().keywords,
        vec!["deploy"],
        "kept in server.json"
    );
    b.change(in_general("lunch at noon", 30, 2));
    b.change(in_general("The Deploy is out", 31, 2));
    wait_for("the keyword pushed to Ann's phone", || {
        fake.to(&ann).len() == 1
    });
    assert_eq!(
        fake.to(&ann)[0]["aps"]["alert"]["body"],
        "The Deploy is out"
    );
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(fake.to(&ann).len(), 1, "the plain message stays quiet");
}

/// An app that says its language and asks for the rest of what the Mac app
/// tells (huddles, reactions, tasks...) gets those too while it is away,
/// in the Mac app's words: Bo assigning Ann a task, commenting on it and
/// reacting to her message reach Ann's quit app in Korean.
#[test]
fn away_apps_hear_of_tasks_and_reactions_in_their_language() {
    let home = TempHome::new("push-news");
    let fake = Arc::new(FakePush::default());
    let opts = || workboard_server::Options {
        push: Some(fake.clone()),
        ..Default::default()
    };
    let server = Server::start_with(&home, 0, opts());
    let port = server.port;
    let (mut a, mut b) = two_apps(port);
    let ann = "a1".repeat(32);
    let prefs = wb_net::PushPrefs {
        huddles: Some(true),
        reactions: Some(true),
        assigned: Some(true),
        comments: Some(true),
        task_changes: Some(true),
        forms: Some(true),
        team: Some(true),
        goal_milestones: Some(true),
        lang: Some("ko".into()),
        ..Default::default()
    };
    phone_with(&mut a, port, 1, &ann, &home, Some(prefs));
    let t = now() / 1000;
    b.change(|d| {
        d["tasks"][0]["activity"] = json!([
            {"ts": t, "author": 2, "text": "assigned to Ann", "comment": false, "target": 1, "id": 900},
        ]);
        d["tasks"][0]["assignees"] = json!([1]);
    });
    wait_for("the assignment pushed to Ann", || fake.to(&ann).len() == 1);
    let p = fake.to(&ann)[0].clone();
    assert_eq!(
        p["aps"]["alert"],
        json!({"title": "Bo님이 작업을 맡겼습니다", "body": "Plan"})
    );
    assert_eq!(p["target"], json!("task:100"));
    assert_eq!(p["task"], json!(100));
    // a comment on the task she is on now
    b.change(|d| {
        d["tasks"][0]["activity"]
            .as_array_mut()
            .unwrap()
            .push(json!({"ts": t + 1, "author": 2, "text": "Starting Monday", "comment": true, "id": 901}));
    });
    wait_for("the comment pushed to Ann", || fake.to(&ann).len() == 2);
    assert_eq!(
        fake.to(&ann)[1]["aps"]["alert"],
        json!({"title": "Bo님이 Plan에 댓글을 남겼습니다", "body": "Starting Monday"})
    );
    // a reaction to her message
    b.change(|d| {
        d["channels"][0]["messages"][0]["reactions"] = json!([{"emoji": "👍", "users": [2]}]);
    });
    wait_for("the reaction pushed to Ann", || fake.to(&ann).len() == 3);
    assert_eq!(
        fake.to(&ann)[2]["aps"]["alert"]["title"],
        json!("Bo님이 내 메시지에 👍 반응을 남겼습니다")
    );
    assert_eq!(fake.to(&ann)[2]["target"], json!("chat:10"));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(fake.to(&ann).len(), 3, "each told once");
}

/// Bo replying under Ann's whiteboard comment from his computer reaches
/// Ann's away iPhone in her language, opening the board's comment.
#[test]
fn a_reply_to_my_whiteboard_comment_reaches_my_away_iphone() {
    let home = TempHome::new("push-board");
    let fake = Arc::new(FakePush::default());
    let opts = || workboard_server::Options {
        push: Some(fake.clone()),
        ..Default::default()
    };
    let server = Server::start_with(&home, 0, opts());
    let port = server.port;
    let (mut a, mut b) = two_apps(port);
    let ann = "a9".repeat(32);
    // what the iPhone app sends (NotifyPrefs.pushJSON)
    let prefs = wb_net::PushPrefs {
        assigned: Some(true),
        lang: Some("ko".into()),
        ..Default::default()
    };
    let t = now() / 1000;
    a.change(|d| {
        d["extra"]["whiteboards"] = json!([{"id": 90, "name": "Login", "strokes": [], "notes": [],
            "comments": [{"id": 91, "author": 1, "pos": [0.0, 0.0], "text": "Move it up?", "ts": t}]}]);
    });
    b.wait("Ann's comment at Bo's computer", |d| {
        d["extra"]["whiteboards"][0]["comments"][0]["id"] == 91
    });
    phone_with(&mut a, port, 1, &ann, &home, Some(prefs));
    b.change(|d| {
        d["extra"]["whiteboards"][0]["comments"][0]["replies"] =
            json!([{"id": 92, "author": 2, "text": "Done", "ts": t + 1}]);
    });
    wait_for("the reply pushed to Ann", || fake.to(&ann).len() == 1);
    let p = fake.to(&ann)[0].clone();
    assert_eq!(
        p["aps"]["alert"],
        json!({"title": "Bo님이 Login의 내 댓글에 답글을 남겼습니다", "body": "Done"})
    );
    assert_eq!(p["target"], json!("wb:90:91"));
    assert_eq!(p["kind"], json!("board_reply"));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(fake.to(&ann).len(), 1, "told once");
    server.stop();
}

/// A huddle started where I already am on another app (my Mac) doesn't
/// ring my away iPhone; once I leave it, the next one does.
#[test]
fn a_huddle_i_am_already_in_doesnt_ring_my_phone() {
    let home = TempHome::new("push-in-call");
    let fake = Arc::new(FakePush::default());
    let opts = || workboard_server::Options {
        push: Some(fake.clone()),
        ..Default::default()
    };
    let server = Server::start_with(&home, 0, opts());
    let port = server.port;
    let (mut a, mut b) = two_apps(port);
    let ann = "a7".repeat(32);
    let prefs = wb_net::PushPrefs {
        huddles: Some(true),
        lang: Some("en".into()),
        ..Default::default()
    };
    phone_with(&mut a, port, 1, &ann, &home, Some(prefs));
    let huddle = |id: u64| {
        move |d: &mut Value| {
            d["channels"][0]["messages"].as_array_mut().unwrap().push(json!({
                "id": id, "author": 2, "text": "Started a huddle", "ts": now() / 1000, "call": "room"
            }));
        }
    };
    // Ann is in #general's huddle on her Mac: Bo's huddle there stays quiet
    a.client.send(Msg::CallIn { channel: Some(10) });
    a.until("Ann's Mac is in the huddle", |a| {
        a.calls
            .as_deref()
            .is_some_and(|c| c.iter().any(|c| c.channel == Some(10) && c.members == [1]))
    });
    b.change(huddle(700));
    a.wait("the huddle message at Ann's Mac", |d| {
        d["channels"][0]["messages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["id"] == 700)
    });
    std::thread::sleep(Duration::from_millis(400));
    assert!(fake.to(&ann).is_empty(), "no ring while Ann is in it");
    // she leaves: the next huddle rings her phone
    a.client.send(Msg::CallIn { channel: None });
    a.until("Ann's Mac left the huddle", |a| {
        a.calls.as_deref() == Some(&[])
    });
    b.change(huddle(701));
    wait_for("the huddle pushed to Ann", || fake.to(&ann).len() == 1);
    assert_eq!(fake.to(&ann)[0]["kind"], json!("huddle"));
    server.stop();
}

#[test]
fn iphones_get_pushes_for_dms_mentions_and_their_threads_while_away() {
    let home = TempHome::new("push");
    let fake = Arc::new(FakePush::default());
    let opts = || workboard_server::Options {
        push: Some(fake.clone()),
        ..Default::default()
    };
    let server = Server::start_with(&home, 0, opts());
    let port = server.port;
    let (mut a, mut b) = two_apps(port);
    let (ann, bo) = ("a1".repeat(32), "b2".repeat(32));
    phone(&mut a, port, 1, &ann, &home);
    let (bo_device, bo_token) = phone(&mut a, port, 2, &bo, &home);
    assert!(
        fake.sent.lock().unwrap().is_empty(),
        "joining and sending tokens notifies no one"
    );

    // a DM from Ann to Bo: Bo's phone, in the payload the iPhone app reads; never Ann's own
    a.change(|d| {
        d["channels"].as_array_mut().unwrap().push(json!({"id": 20, "name": "", "kind": "Direct", "topic": "", "members": [1, 2], "messages": [{"id": 21, "author": 1, "text": "lunch?", "ts": now() / 1000}], "last_read": 0}));
    });
    wait_for("the DM pushed to Bo's phone", || fake.to(&bo).len() == 1);
    let sent = fake.sent.lock().unwrap().clone();
    assert_eq!(sent[0].0, "development", "the env the phone said");
    // with the message's id and time: the phone takes it away once read
    let ts = sent[0].2["ts"].as_i64().unwrap();
    assert!((now() / 1000 - ts).abs() < 60, "the message's time: {}", ts);
    assert_eq!(
        sent[0].2,
        json!({"aps": {"alert": {"title": "Ann", "body": "lunch?"}, "sound": "default", "thread-id": "ch-20", "mutable-content": 1},
               "channel": 20, "id": 21, "ts": ts, "from": {"id": 1, "name": "Ann"}})
    );

    // in a channel only who is mentioned; a message without mentions notifies no one
    b.change(in_general("hi everyone", 30, 2));
    b.change(in_general("@Ann can you look", 31, 2));
    wait_for("the mention pushed to Ann's phone", || {
        fake.to(&ann).len() == 1
    });
    assert_eq!(
        fake.to(&ann)[0]["aps"]["alert"],
        json!({"title": "Bo in #general", "body": "@Ann can you look"})
    );
    // who wrote it and where, for the iPhone's photo and "#general"
    assert_eq!(fake.to(&ann)[0]["from"]["id"], 2);
    assert_eq!(fake.to(&ann)[0]["place"], "#general");
    assert_eq!(fake.to(&bo).len(), 1, "Bo wrote it");

    // a reply in Ann's thread (message 11 is hers): Ann's phone, with the thread
    b.change(|d| {
        d["channels"][0]["messages"][0]["replies"] =
            json!([{"id": 40, "author": 2, "text": "on it", "ts": now() / 1000}]);
    });
    wait_for("the reply pushed to Ann's phone", || {
        fake.to(&ann).len() == 2
    });
    assert_eq!(fake.to(&ann)[1]["parent"], 11);
    assert_eq!(fake.to(&ann)[1]["channel"], 10);

    // Bo's phone back online: it shows notifications itself, so no push
    let mut p = App::start(
        port,
        Value::Null,
        SignIn {
            token: bo_token,
            device: bo_device.clone(),
            ..Default::default()
        },
    );
    p.wait_status(|s| matches!(s, Status::Connected), "the phone connected");
    a.change(|d| {
        d["channels"][1]["messages"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": 22, "author": 1, "text": "you there?", "ts": now() / 1000}))
    });
    b.wait("the DM at Bo's computer", |d| {
        channel(d, 20).is_some_and(|c| c["messages"].as_array().unwrap().len() == 2)
    });
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(fake.to(&bo).len(), 1, "nothing to a connected phone");
    let before = connections(port);
    drop(p);
    wait_for("the phone's connection gone", || connections(port) < before);

    // APNs says the token is gone (app removed): the server forgets it
    fake.gone.lock().unwrap().push(bo.clone());
    a.change(|d| {
        d["channels"][1]["messages"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": 23, "author": 1, "text": "ok later", "ts": now() / 1000}))
    });
    wait_for("the token dropped", || {
        !saved_tokens(&home).iter().any(|(_, t)| *t == bo)
    });
    assert_eq!(fake.to(&bo).len(), 2);

    // tokens survive a restart: after it Ann's phone still gets her mentions
    server.stop();
    assert!(
        saved_tokens(&home).iter().any(|(_, t)| *t == ann),
        "kept in server.json"
    );
    let server = Server::start_with(&home, port, opts());
    a.wait_status(
        |s| matches!(s, Status::Connected),
        "A back after the restart",
    );
    b.wait_status(
        |s| matches!(s, Status::Connected),
        "B back after the restart",
    );
    b.change(in_general("@Ann after the restart", 32, 2));
    wait_for("the mention after the restart", || fake.to(&ann).len() == 3);
    server.stop();
}

/// Collect what a watcher hears until `cond` holds of all of it (10 s at most).
fn heard_until(
    w: &wb_net::Watcher,
    got: &mut Vec<wb_net::Watch>,
    what: &str,
    cond: impl Fn(&[wb_net::Watch]) -> bool,
) {
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        got.extend(w.events());
        if cond(got) {
            return;
        }
        assert!(
            Instant::now() < until,
            "timed out waiting for {}: {:?}",
            what,
            got
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn note_count(got: &[wb_net::Watch]) -> usize {
    got.iter()
        .filter(|e| matches!(e, wb_net::Watch::Note { .. }))
        .count()
}

#[test]
fn a_computer_watching_a_workspace_hears_only_its_persons_new_messages() {
    let home = TempHome::new("watch");
    let fake = Arc::new(FakePush::default());
    let server = Server::start_with(
        &home,
        0,
        workboard_server::Options {
            push: Some(fake.clone()),
            ..Default::default()
        },
    );
    let port = server.port;
    let (mut a, mut b) = two_apps(port);
    // Cy's phone, which names this workspace for taps ("ws")
    let cy_phone = "c3".repeat(32);
    let code = a.invite(3, Role::Member);
    let mut p = App::join(port, &code);
    p.wait("the phone gets the team's copy", |_| true);
    p.client.send(Msg::PushToken {
        token: cy_phone.clone(),
        platform: "ios".into(),
        env: "development".into(),
        workspace: Some("teamKey42".into()),
        prefs: None,
    });
    let phone_device = p.device.clone();
    wait_for("the token in server.json", || {
        saved_tokens(&home).contains(&(phone_device.clone(), cy_phone.clone()))
    });
    drop(p);
    // Cy's computer, signed in once, now has another workspace open: it only watches this one
    let code = a.invite(3, Role::Member);
    let mut c = App::join(port, &code);
    c.wait("Cy's computer gets the team's copy", |_| true);
    let (device, token) = (c.device.clone(), c.token.clone().unwrap());
    let before = connections(port);
    drop(c);
    wait_for("Cy's computer's connection gone", || {
        connections(port) < before
    });
    let addr = format!("127.0.0.1:{}", port);
    let w = wb_net::Watcher::start(&addr, &device, &token, None, Arc::new(|| {}));
    let mut got = vec![];
    heard_until(&w, &mut got, "watching", |g| {
        g.contains(&wb_net::Watch::Started)
    });
    // the app is open, only in another workspace: Cy shows green here too
    a.until("Cy online while watching", |a| {
        a.online.clone().unwrap_or_default().contains(&3)
    });

    // a DM from Ann to Cy: the watcher hears it as the phone's push says it
    a.change(|d| {
        d["channels"].as_array_mut().unwrap().push(json!({"id": 20, "name": "", "kind": "Direct", "topic": "", "members": [1, 3], "messages": [{"id": 21, "author": 1, "text": "lunch?", "ts": now() / 1000}], "last_read": 0}));
    });
    heard_until(&w, &mut got, "the DM at Cy's watching computer", |g| {
        note_count(g) == 1
    });
    assert!(got.contains(&wb_net::Watch::Note {
        title: "Ann".into(),
        body: "lunch?".into(),
        channel: Some(20),
        parent: None,
    }));
    // the phone still gets its push, with the phone's name for the workspace
    wait_for("the DM pushed to Cy's phone", || {
        fake.to(&cy_phone).len() == 1
    });
    assert_eq!(fake.to(&cy_phone)[0]["ws"], "teamKey42");
    assert_eq!(fake.to(&cy_phone)[0]["channel"], 20);

    // a message to everyone and a mention of Bo: nothing for Cy; a mention of Cy: heard
    b.change(in_general("hi everyone", 30, 2));
    a.change(in_general("@Bo look", 31, 1));
    b.change(in_general("@Cy can you look", 32, 2));
    heard_until(&w, &mut got, "the mention at Cy's watching computer", |g| {
        note_count(g) == 2
    });
    std::thread::sleep(Duration::from_millis(300));
    got.extend(w.events());
    let notes: Vec<&wb_net::Watch> = got
        .iter()
        .filter(|e| matches!(e, wb_net::Watch::Note { .. }))
        .collect();
    assert_eq!(notes.len(), 2, "only the DM and the mention: {:?}", notes);
    assert_eq!(
        notes[1],
        &wb_net::Watch::Note {
            title: "Bo in #general".into(),
            body: "@Cy can you look".into(),
            channel: Some(10),
            parent: None,
        }
    );

    // Cy's access removed: the watcher hears it and stops
    a.client.send(Msg::Revoke { member: 3 });
    heard_until(&w, &mut got, "the watcher refused", |g| {
        g.iter().any(|e| matches!(e, wb_net::Watch::Refused(_)))
    });
    // and with the watcher gone Cy is grey again
    a.until("Cy offline once the watcher stopped", |a| {
        a.online.as_deref() == Some(&[1, 2])
    });
    server.stop();
}

/// A computer where the workspace isn't open follows the team's copy: the
/// copy as it is, then every change its person may see (a message to
/// everyone too, which brings no note; not a private channel without them),
/// with notes as before. The workspace opened from that copy asks for only
/// what changed since.
#[test]
fn a_following_watcher_keeps_the_teams_copy_and_the_workspace_opens_from_it() {
    let home = TempHome::new("watch-follow");
    let server = Server::start_at(&home, 0);
    let port = server.port;
    let (mut a, mut b) = two_apps(port);
    // Cy's computer, signed in once, now has another workspace open
    let code = a.invite(3, Role::Member);
    let mut c = App::join(port, &code);
    c.wait("Cy's computer gets the team's copy", |_| true);
    let (device, token) = (c.device.clone(), c.token.clone().unwrap());
    let saved = c.data.clone();
    let before = connections(port);
    drop(c);
    wait_for("Cy's computer's connection gone", || {
        connections(port) < before
    });
    let addr = format!("127.0.0.1:{}", port);
    let w = wb_net::Watcher::follow(&addr, &device, &token, None, Arc::new(|| {}));
    let mut got = vec![];
    heard_until(&w, &mut got, "watching", |g| {
        g.contains(&wb_net::Watch::Started)
    });
    wait_for("the team's copy at the watcher", || w.copy_rev().is_some());
    let first = w.copy_rev().unwrap();

    // a message to everyone, a private channel without Cy, and a DM to Cy
    // (each waits for the one before: changes not sent yet go together,
    // which would make fewer revisions)
    b.change(in_general("hi everyone", 30, 2));
    a.wait("hi everyone at A", |d| text_has(d, "hi everyone"));
    a.change(|d| {
        d["channels"].as_array_mut().unwrap().push(json!({"id": 40, "name": "plans", "kind": "Channel", "topic": "", "private": true, "members": [1, 2], "messages": [{"id": 41, "author": 1, "text": "secret plans", "ts": now() / 1000}], "last_read": 0}));
    });
    b.wait("the plans at B", |d| channel(d, 40).is_some());
    a.change(|d| {
        d["channels"].as_array_mut().unwrap().push(json!({"id": 20, "name": "", "kind": "Direct", "topic": "", "members": [1, 3], "messages": [{"id": 21, "author": 1, "text": "lunch?", "ts": now() / 1000}], "last_read": 0}));
    });
    // the DM still comes as a note; the message to everyone doesn't
    heard_until(&w, &mut got, "the DM's note", |g| note_count(g) == 1);
    wait_for("the three changes at the watcher", || {
        w.copy_rev().is_some_and(|r| r >= first + 3)
    });
    std::thread::sleep(Duration::from_millis(300));
    got.extend(w.events());
    assert_eq!(note_count(&got), 1, "only the DM is a note: {:?}", got);

    // opening the workspace takes the copy (once)
    let caught = w.take_copy().expect("the watcher's copy");
    assert!(w.take_copy().is_none(), "taken once");
    drop(w);
    let all = caught
        .parts
        .iter()
        .map(|p| p.to_string())
        .collect::<String>();
    assert!(
        !all.contains("secret plans"),
        "a private channel without Cy"
    );
    let mut d = saved;
    wb_sync::merge(&mut d, &caught.parts);
    wb_sync::hide(&mut d, &caught.hidden);
    assert!(
        texts(&d).contains(&"hi everyone".to_string()),
        "{:?}",
        texts(&d)
    );
    assert!(channel(&d, 20).is_some(), "the DM");
    assert!(channel(&d, 40).is_none());

    // its connection asks for only what changed since that copy
    let known = caught.known.expect("the server says its run");
    a.change(in_general("after the switch", 33, 1));
    let whole = d.to_string().len();
    let mut c = App::start_from(
        &addr,
        d,
        SignIn {
            device: device.clone(),
            token: Some(token.clone()),
            ..Default::default()
        },
        Some(known),
    );
    c.wait("the message sent after the switch", |d| {
        texts(d).contains(&"after the switch".to_string())
    });
    assert_eq!(caught_up(&c), 1, "caught up, no whole copy: {:?}", c.heard);
    let part: usize = c
        .heard
        .iter()
        .find_map(|h| h.strip_prefix("caught up "))
        .unwrap()
        .parse()
        .unwrap();
    assert!(
        part < whole / 2,
        "a part ({}) of the copy ({})",
        part,
        whole
    );
    assert!(channel(&c.data, 40).is_none());
    server.stop();
}

/// A Mac sends its token like a phone: while its app is quit it gets pushes
/// (to the Mac app's topic), while it watches the workspace it gets none,
/// and a watch connection's token without choices keeps the ones the open
/// workspace sent.
#[test]
fn a_quit_mac_gets_pushes_and_a_watching_mac_does_not() {
    let home = TempHome::new("mac-push");
    let fake = Arc::new(FakePush::default());
    let server = Server::start_with(
        &home,
        0,
        workboard_server::Options {
            push: Some(fake.clone()),
            ..Default::default()
        },
    );
    let port = server.port;
    let (mut a, _b) = two_apps(port);
    let mac = "d4".repeat(32);
    let ws = "646174612e6a736f6e".to_string();
    let code = a.invite(3, Role::Member);
    let mut c = App::join(port, &code);
    c.wait("Cy's Mac gets the team's copy", |_| true);
    c.client.send(Msg::PushToken {
        token: mac.clone(),
        platform: "macos".into(),
        env: "production".into(),
        workspace: Some(ws.clone()),
        prefs: Some(wb_net::PushPrefs {
            keywords: vec!["deploy".into()],
            ..Default::default()
        }),
    });
    let (device, token) = (c.device.clone(), c.token.clone().unwrap());
    wait_for("the Mac's token in server.json", || {
        saved_tokens(&home).contains(&(device.clone(), mac.clone()))
    });
    let kept = || {
        workboard_server::load_saved(&home)
            .unwrap()
            .push
            .remove(&device)
            .unwrap()
    };
    assert_eq!(kept().platform, "macos");
    // connected: nothing pushed
    let dm = |id: u64, text: &str| {
        let text = text.to_string();
        move |d: &mut Value| {
            let chans = d["channels"].as_array_mut().unwrap();
            if !chans.iter().any(|c| c["id"] == 20) {
                chans.push(json!({"id": 20, "name": "", "kind": "Direct", "topic": "", "members": [1, 3], "messages": [], "last_read": 0}));
            }
            let c = chans.iter_mut().find(|c| c["id"] == 20).unwrap();
            c["messages"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id": id, "author": 1, "text": text, "ts": now() / 1000}));
        }
    };
    a.change(dm(21, "while open"));
    std::thread::sleep(Duration::from_millis(400));
    assert!(fake.to(&mac).is_empty(), "the open app shows it itself");

    // the app quit: the DM is pushed, to the Mac app's topic, naming the workspace
    let before = connections(port);
    drop(c);
    wait_for("the Mac's connection gone", || connections(port) < before);
    a.change(dm(22, "lunch?"));
    wait_for("the DM pushed to the quit Mac", || fake.to(&mac).len() == 1);
    assert_eq!(fake.to(&mac)[0]["aps"]["alert"]["body"], "lunch?");
    assert_eq!(fake.to(&mac)[0]["ws"], ws);
    assert!(fake
        .platforms
        .lock()
        .unwrap()
        .iter()
        .all(|(t, p)| t != &mac || p == "macos"));

    // another workspace open: this one is watched, with the token again
    // (no choices): the watcher tells, no push, and the choices stay
    let addr = format!("127.0.0.1:{}", port);
    let w = wb_net::Watcher::start(&addr, &device, &token, None, Arc::new(|| {}));
    w.set_push(Msg::PushToken {
        token: mac.clone(),
        platform: "macos".into(),
        env: "production".into(),
        workspace: Some(ws.clone()),
        prefs: None,
    });
    let mut got = vec![];
    heard_until(&w, &mut got, "watching", |g| {
        g.contains(&wb_net::Watch::Started)
    });
    a.change(dm(23, "still there?"));
    heard_until(&w, &mut got, "the DM at the watching Mac", |g| {
        note_count(g) == 1
    });
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(fake.to(&mac).len(), 1, "no push while watching");
    assert_eq!(
        kept().prefs.map(|p| p.keywords),
        Some(vec!["deploy".to_string()]),
        "the open workspace's choices stay"
    );

    // the app quit again: pushes again
    let before = connections(port);
    drop(w);
    wait_for("the watch connection gone", || connections(port) < before);
    a.change(dm(24, "ok bye"));
    wait_for("the DM pushed again", || fake.to(&mac).len() == 2);

    // "Notify me while Workboard is quit" turned off: an empty token on the
    // watch connection, and the server forgets this Mac
    let w = wb_net::Watcher::start(&addr, &device, &token, None, Arc::new(|| {}));
    w.set_push(Msg::PushToken {
        token: String::new(),
        platform: "macos".into(),
        env: "production".into(),
        workspace: Some(ws.clone()),
        prefs: None,
    });
    wait_for("the Mac's token forgotten", || {
        !saved_tokens(&home).iter().any(|(d, _)| *d == device)
    });
    drop(w);
    server.stop();
}

#[test]
fn a_server_without_push_set_up_keeps_tokens_and_works_as_before() {
    let home = TempHome::new("nopush");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b) = two_apps(server.port);
    let bo = "b2".repeat(32);
    phone(&mut a, server.port, 2, &bo, &home);
    // a token that isn't hex is ignored
    let code = a.invite(3, Role::Member);
    let mut cy = App::join(server.port, &code);
    cy.wait("Cy's copy", |_| true);
    cy.client.send(Msg::PushToken {
        token: "not a token".into(),
        platform: "ios".into(),
        env: "production".into(),
        workspace: None,
        prefs: None,
    });
    a.change(|d| {
        d["channels"].as_array_mut().unwrap().push(json!({"id": 20, "name": "", "kind": "Direct", "topic": "", "members": [1, 2], "messages": [{"id": 21, "author": 1, "text": "lunch?", "ts": now() / 1000}], "last_read": 0}));
    });
    b.wait("the DM at Bo's computer", |d| channel(d, 20).is_some());
    cy.change(in_general("still fine", 30, 3));
    a.wait("Cy's message at A", |d| {
        texts(d).contains(&"still fine".to_string())
    });
    let tokens = saved_tokens(&home);
    assert_eq!(tokens.len(), 1, "only the good token: {:?}", tokens);
    server.stop();
}

// ------------------------------------------------------- field-level merge

#[test]
fn two_people_editing_one_task_at_once_both_keep_their_change() {
    let home = TempHome::new("fields");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b) = two_apps(server.port);
    // both edit task 100 before seeing the other's change: different fields
    a.change(|d| d["tasks"][0]["name"] = json!("Plan (A)"));
    b.change(|d| d["tasks"][0]["status"] = json!("done"));
    for app in [&mut a, &mut b] {
        app.wait("both changes to the task", |d| {
            d["tasks"][0]["name"] == "Plan (A)" && d["tasks"][0]["status"] == "done"
        });
    }
    // reactions and timers made at the same moment
    a.change(|d| {
        d["channels"][0]["messages"][0]["reactions"] = json!([{"emoji": "👍", "users": [1]}]);
        d["tasks"][1]["timer_started"] = json!(1000);
        d["tasks"][1]["timer_by"] = json!(1);
    });
    b.change(|d| {
        d["channels"][0]["messages"][0]["reactions"] = json!([{"emoji": "🎉", "users": [2]}]);
        d["tasks"][1]["timer_started"] = json!(1005);
        d["tasks"][1]["timer_by"] = json!(2);
    });
    for app in [&mut a, &mut b] {
        app.wait("both reactions and both timers", |d| {
            let r = &d["channels"][0]["messages"][0]["reactions"];
            let t = &d["tasks"][1];
            r.as_array().is_some_and(|r| r.len() == 2)
                && t["timer_by"] == 1
                && t["timers"] == json!([{"member": 2, "start": 1005}])
        });
    }
    server.stop();
}

#[test]
fn an_app_too_old_to_know_every_field_gets_changes_but_cannot_send_them() {
    let home = TempHome::new("old-app");
    let server = Server::start_at(&home, 0);
    let (mut a, b) = two_apps(server.port);
    // B's computer runs an app from before the hello said its version
    let token = b.token.clone();
    let device = b.device.clone();
    drop(b);
    let mut old = App::start(
        server.port,
        Value::Null,
        SignIn {
            token,
            device,
            app: Some("none".into()),
            ..Default::default()
        },
    );
    old.wait("the old app still gets the team's copy", |d| {
        task_names(d) == ["Plan", "Ship"]
    });
    old.change(|d| d["tasks"][0]["name"] = json!("Plan (old app)"));
    old.until("the old app is told to update", |o| {
        o.denied.iter().any(|d| d == wb_net::UPDATE_NEEDED)
    });
    assert!(
        matches!(old.status, Some(Status::Connected)),
        "it stays connected: {:?}",
        old.status
    );
    // its change didn't reach the team, but the team's changes reach it
    a.change(|d| d["tasks"][1]["name"] = json!("Ship (A)"));
    old.wait("A's change at the old app", |d| {
        d["tasks"][1]["name"] == "Ship (A)"
    });
    a.wait("A's copy", |d| d["tasks"][1]["name"] == "Ship (A)");
    assert_eq!(
        a.data["tasks"][0]["name"], "Plan",
        "the old app's change was not taken"
    );
    // and it is said once, not on every change
    old.change(|d| d["tasks"][0]["name"] = json!("again"));
    std::thread::sleep(Duration::from_millis(300));
    old.pump();
    assert_eq!(old.denied.len(), 1, "{:?}", old.denied);
    server.stop();
}

// ------------------------------------------------------------------ deltas

/// Every item id in a copy (whole or delta), nested ones too.
fn all_ids(v: &Value) -> Vec<u64> {
    wb_sync::fingerprints(v).into_keys().collect()
}

#[test]
fn after_the_first_copy_only_what_changed_travels() {
    let home = TempHome::new("deltas");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b) = two_apps(server.port);
    b.updates.clear();
    a.change(|d| d["tasks"][0]["name"] = json!("Plan (A)"));
    b.wait("A's rename at B", |d| d["tasks"][0]["name"] == "Plan (A)");
    let last = b.updates.last().unwrap();
    assert_eq!(
        all_ids(last),
        vec![100],
        "only the renamed task came: {}",
        last
    );
    assert!(last.get("members").is_none() && last.get("channels").is_none());
    // a message: the channel comes with only the new message in it
    b.change(say_as("from B", 3001, 2));
    a.wait("B's message at A", |d| {
        texts(d).contains(&"from B".to_string())
    });
    let last = a.updates.last().unwrap();
    let mut ids = all_ids(last);
    ids.sort();
    assert_eq!(ids, vec![10, 3001], "{}", last);
    // edits at once from both still merge field by field, through deltas
    a.change(|d| d["tasks"][1]["name"] = json!("Ship (A)"));
    b.change(|d| d["tasks"][1]["status"] = json!("done"));
    for app in [&mut a, &mut b] {
        app.wait("both edits", |d| {
            d["tasks"][1]["name"] == "Ship (A)" && d["tasks"][1]["status"] == "done"
        });
    }
    // and a delete
    a.change(|d| {
        d["tasks"].as_array_mut().unwrap().remove(0);
    });
    b.wait("the delete at B", |d| task_names(d) == ["Ship (A)"]);
    assert!(b.meta().tombs.contains_key(&100));
    // an app asking for whole copies (like one from before deltas) gets them
    let code = a.invite(3, Role::Member);
    let mut old = App::start(
        server.port,
        Value::Null,
        SignIn {
            invite: Some(code),
            full_copies: true,
            ..Default::default()
        },
    );
    old.wait("the old app's copy", |d| task_names(d) == ["Ship (A)"]);
    a.change(|d| d["tasks"][0]["name"] = json!("Ship!"));
    old.wait("the rename at the old app", |d| task_names(d) == ["Ship!"]);
    assert!(
        old.updates.last().unwrap()["members"]
            .as_array()
            .is_some_and(|m| m.len() == 3),
        "the whole copy"
    );
    old.change(|d| d["tasks"][0]["status"] = json!("closed"));
    a.wait("the old app's change", |d| {
        d["tasks"][0]["status"] == "closed"
    });
    server.stop();
}

#[test]
fn an_app_that_was_away_catches_up_on_every_change() {
    let home = TempHome::new("deltas-away");
    let server = Server::start_at(&home, 0);
    let (mut a, b) = two_apps(server.port);
    let (token, device, kept) = (b.token.clone(), b.device.clone(), b.data.clone());
    drop(b);
    // three revisions while B is away
    a.change(|d| d["tasks"][0]["name"] = json!("one"));
    a.change(say("two", 2002));
    a.change(|d| {
        d["tasks"].as_array_mut().unwrap().remove(1);
    });
    let mut b = App::start(
        server.port,
        kept,
        SignIn {
            token,
            device,
            ..Default::default()
        },
    );
    b.wait("everything at B after reconnecting", |d| {
        task_names(d) == ["one"] && texts(d).contains(&"two".to_string())
    });
    // and B's copy from before doesn't bring the deleted task back
    b.change(|d| d["tasks"][0]["status"] = json!("done"));
    a.wait("B's change", |d| d["tasks"][0]["status"] == "done");
    assert_eq!(task_names(&a.data), ["one"]);
    server.stop();
}

/// A bare connection that speaks the protocol by hand.
struct Raw(tungstenite::WebSocket<std::net::TcpStream>);

impl Raw {
    fn connect(port: u16, hello: Value) -> Raw {
        let stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let (ws, _) = tungstenite::client::client_with_config(
            format!("ws://127.0.0.1:{}/ws", port).as_str(),
            stream,
            Some(
                tungstenite::protocol::WebSocketConfig::default()
                    .max_message_size(Some(wb_net::MAX_MESSAGE)),
            ),
        )
        .unwrap();
        let mut r = Raw(ws);
        r.send(hello);
        r
    }

    fn send(&mut self, v: Value) {
        self.0
            .send(tungstenite::Message::text(v.to_string()))
            .unwrap();
    }

    /// The next message of `kind` (others are skipped).
    fn next(&mut self, kind: &str) -> Value {
        loop {
            let m = self.0.read().expect("a message from the server");
            if let tungstenite::Message::Text(t) = m {
                let v: Value = serde_json::from_str(t.as_str()).unwrap();
                if v["type"] == kind {
                    return v;
                }
            }
        }
    }
}

#[test]
fn a_missed_revision_brings_the_whole_copy_and_partial_pushes_merge() {
    let home = TempHome::new("deltas-raw");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b) = two_apps(server.port);
    let mut raw = Raw::connect(
        server.port,
        json!({"type": "hello", "device": b.device, "token": b.token, "sync": wb_sync::META_V, "deltas": true}),
    );
    let w = raw.next("welcome");
    assert_eq!(w["deltas"], true, "the server takes deltas");
    let rev = w["rev"].as_u64().unwrap();
    a.change(|d| d["tasks"][0]["name"] = json!("r1"));
    let d1 = raw.next("delta");
    assert_eq!(d1["base"].as_u64().unwrap(), rev);
    assert_eq!(all_ids(&d1["data"]), vec![100]);
    a.change(|d| d["tasks"][0]["name"] = json!("r2"));
    let d2 = raw.next("delta");
    assert_eq!(
        d2["base"], d1["rev"],
        "each delta follows the last revision"
    );
    // pretend d2 was lost: the next one doesn't follow what we have, so we
    // ask for everything
    a.change(|d| d["tasks"][0]["name"] = json!("r3"));
    let d3 = raw.next("delta");
    assert!(d3["base"].as_u64().unwrap() > d1["rev"].as_u64().unwrap());
    raw.send(json!({"type": "resync"}));
    let whole = raw.next("update");
    assert_eq!(whole["rev"], d3["rev"]);
    assert_eq!(task_names(&whole["data"]), ["r3", "Ship"]);
    // a push of only what changed merges without taking anything else away
    let mut part = json!({"tasks": [whole["data"]["tasks"][1].clone()], "extra": {"sync": {"v": wb_sync::META_V}}});
    part["tasks"][0]["name"] = json!("Ship (partial)");
    let t = whole["data"]["extra"]["sync"]["stamps"]["101"]
        .as_i64()
        .unwrap();
    part["extra"]["sync"]["stamps"] = json!({"101": t + 1});
    raw.send(json!({"type": "push", "data": part}));
    a.wait("the partial push at A", |d| {
        task_names(d) == ["r3", "Ship (partial)"]
    });
    b.wait("and at B", |d| task_names(d) == ["r3", "Ship (partial)"]);
    assert_eq!(texts(&a.data), ["hi"], "nothing else went away");
    server.stop();
}

#[test]
fn change_times_from_the_future_dont_win_over_later_edits() {
    let home = TempHome::new("future-stamps");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b) = two_apps(server.port);
    let mut raw = Raw::connect(
        server.port,
        json!({"type": "hello", "device": b.device, "token": b.token, "sync": wb_sync::META_V, "deltas": true}),
    );
    let whole = raw.next("welcome");
    let v = wb_sync::META_V;
    // Bo deletes Ann's message "forever" (i64::MAX also overflowed the
    // server's "+ 1" and buried it for good)
    raw.send(json!({"type": "push", "data": {"tasks": [], "extra": {"sync": {"v": v, "tombs": {"11": i64::MAX}}}}}));
    // and renames a task with a stamp far in the future
    let mut part =
        json!({"tasks": [whole["snapshot"]["tasks"][1].clone()], "extra": {"sync": {"v": v}}});
    part["tasks"][0]["name"] = json!("frozen");
    part["extra"]["sync"]["stamps"] = json!({"101": i64::MAX / 2});
    part["extra"]["sync"]["fields"] = json!({"101": {"name": i64::MAX / 2}});
    raw.send(json!({"type": "push", "data": part}));
    a.wait("Bo's rename at Ann", |d| {
        task_names(d) == ["Plan", "frozen"]
    });
    assert_eq!(texts(&a.data), ["hi"], "Ann's message stays");
    // a little later Ann renames it: her edit wins
    std::thread::sleep(Duration::from_millis(5));
    a.change(|d| d["tasks"][1]["name"] = json!("Ship again"));
    b.wait("Ann's later rename wins at Bo", |d| {
        task_names(d) == ["Plan", "Ship again"]
    });
    let far = now() + 3_600_000;
    let meta = a.meta();
    assert!(
        meta.stamps
            .values()
            .chain(meta.tombs.values())
            .all(|t| *t < far),
        "no stamp from the future: {:?}",
        meta
    );
    server.stop();
}

#[test]
fn a_deleted_message_comes_back_only_as_it_was() {
    let home = TempHome::new("graves");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b) = two_apps(server.port);
    a.change(|d| d["channels"][0]["messages"] = json!([]));
    b.wait("Ann's message gone at Bo", |d| texts(d).is_empty());
    let mut raw = Raw::connect(
        server.port,
        json!({"type": "hello", "device": b.device, "token": b.token, "sync": wb_sync::META_V, "deltas": true}),
    );
    let w = raw.next("welcome");
    let channel = |text: &str| {
        let mut ch = w["snapshot"]["channels"][0].clone();
        ch["messages"] = json!([{"id": 11, "author": 1, "text": text, "ts": 1}]);
        ch
    };
    let back = |text: &str, t: i64| {
        json!({"type": "push", "data": {"channels": [channel(text)], "extra": {"sync": {
            "v": wb_sync::META_V, "revived": {"11": t}, "stamps": {"11": t}}}}})
    };
    // Bo makes up words for Ann under the deleted message's id
    raw.send(back("Ann says Bo is boss", now()));
    // then brings the real one back from the Trash
    std::thread::sleep(Duration::from_millis(5));
    raw.send(back("hi", now()));
    a.wait("the real message is back", |d| texts(d) == ["hi"]);
    assert!(!a.data.to_string().contains("boss"));
    server.stop();
}

#[test]
fn a_plain_member_cant_move_someone_elses_message_away() {
    let home = TempHome::new("move-away");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b) = two_apps(server.port);
    // Bo's own private channel
    b.change(|d| {
        d["channels"].as_array_mut().unwrap().push(json!({
            "id": 3100, "name": "bo-only", "kind": "Channel", "private": true, "creator": 2,
            "topic": "", "members": [2], "messages": [], "last_read": 0
        }));
    });
    round_trip(&mut b, &mut a, "Bo's channel is in", 3024);
    let mut raw = Raw::connect(
        server.port,
        json!({"type": "hello", "device": b.device, "token": b.token, "sync": wb_sync::META_V, "deltas": true}),
    );
    let w = raw.next("welcome");
    let mut general = w["snapshot"]["channels"][0].clone();
    let msg = general["messages"][0].clone();
    assert_eq!(msg["id"], 11);
    general["messages"] = json!([]);
    let mut mine = find(&w["snapshot"], "channels", 3100).unwrap().clone();
    mine["messages"] = json!([msg]);
    let t = now();
    raw.send(
        json!({"type": "push", "data": {"channels": [general, mine], "extra": {"sync": {
        "v": wb_sync::META_V, "moved": {"11": t}, "stamps": {"10": t, "11": t, "3100": t}}}}}),
    );
    round_trip(&mut b, &mut a, "after the move", 3023);
    assert_eq!(
        find(&a.data, "channels", 10).unwrap()["messages"][0]["id"],
        11,
        "Ann's message stays in general: {}",
        a.data
    );
    assert!(!find(&a.data, "channels", 3100).is_some_and(|c| c.to_string().contains("\"hi\"")));
    server.stop();
}

#[test]
fn a_plain_member_cant_make_a_shared_space_or_doc_their_own() {
    let home = TempHome::new("take-private");
    let server = Server::start_at(&home, 0);
    let mut ws = plans_workspace("edit");
    ws["docs"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id": 92, "owner": 1, "title": "Team doc", "body": "for all", "created": 0, "updated": 0}));
    let (mut a, mut b, mut c) = ann_bo_cy(server.port, ws);
    b.change(|d| {
        find_mut(d, "spaces", 60)["private_owner"] = json!(2);
        find_mut(d, "docs", 92)["private"] = json!(true);
        find_mut(d, "docs", 92)["owner"] = json!(2);
    });
    round_trip(&mut b, &mut a, "after making them Bo's", 3025);
    round_trip(&mut a, &mut c, "Cy hears", 2022);
    for (who, d) in [("Ann", &a.data), ("Cy", &c.data)] {
        assert!(
            find(d, "spaces", 60).is_some(),
            "{} keeps the Team space",
            who
        );
        assert!(find(d, "docs", 92).is_some(), "{} keeps the Team doc", who);
    }
    // nor move the team's list into a Personal space of theirs; their own
    // doc they may make private
    b.change(|d| {
        d["spaces"].as_array_mut().unwrap().push(json!(
            {"id": 3200, "name": "Bo's", "private_owner": 2, "statuses": [], "folders": [], "lists": []}));
        d["docs"].as_array_mut().unwrap().push(json!(
            {"id": 3300, "owner": 2, "title": "Bo's notes", "body": "", "created": 0, "updated": 0}));
    });
    round_trip(&mut b, &mut c, "Bo's doc is out", 3026);
    assert!(find(&c.data, "docs", 3300).is_some());
    b.change(|d| {
        let list = find(d, "spaces", 60).unwrap()["lists"][0].clone();
        assert_eq!(list["id"], 61);
        find_mut(d, "spaces", 60)["lists"] = json!([]);
        find_mut(d, "spaces", 3200)["lists"] = json!([list]);
        find_mut(d, "docs", 3300)["private"] = json!(true);
    });
    round_trip(&mut b, &mut c, "after the list move", 3027);
    round_trip(&mut a, &mut c, "Cy hears Ann", 2023);
    for (who, d) in [("Ann", &a.data), ("Cy", &c.data)] {
        assert!(
            find(d, "spaces", 60).is_some_and(|s| s["lists"][0]["id"] == 61),
            "{} keeps the Team list: {}",
            who,
            d
        );
    }
    assert!(find(&c.data, "docs", 3300).is_none(), "Bo's doc is his now");
    server.stop();
}

/// What a plain member may move where (the apps offer only these moves,
/// `refused_move` on the Mac, `SyncClient.mayMove` on the iPhone): a team
/// folder, List or task into their own Personal space goes back to where
/// it was, as admins would no longer see it; into a space shared with
/// chosen people it goes (admins see that one). An owner moves the team's
/// List into her Personal space.
#[test]
fn only_owners_and_admins_move_the_teams_work_into_a_personal_space() {
    let home = TempHome::new("move-personal");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b, _c) = ann_bo_cy(server.port, plans_workspace("edit"));
    b.change(|d| {
        d["spaces"].as_array_mut().unwrap().push(json!(
            {"id": 3200, "name": "Bo's", "private_owner": 2, "statuses": [], "folders": [], "lists": [{"id": 3201, "name": "Bo's list"}]}));
    });
    round_trip(&mut b, &mut a, "Bo's space is in", 3030);
    b.change(|d| {
        let folder = find_mut(d, "spaces", 70)["folders"]
            .as_array_mut()
            .unwrap()
            .remove(0);
        assert_eq!(folder["id"], 73);
        find_mut(d, "spaces", 3200)["folders"] = json!([folder]);
        find_mut(d, "tasks", 62)["list_id"] = json!(3201);
    });
    round_trip(&mut b, &mut a, "after Bo's moves", 3031);
    let plans = find(&a.data, "spaces", 70).unwrap();
    assert_eq!(plans["folders"][0]["id"], 73, "the folder stays: {}", plans);
    assert_eq!(find(&a.data, "tasks", 62).unwrap()["list_id"], 61);
    b.wait("Bo gets the folder and task back", |d| {
        find(d, "spaces", 70).is_some_and(|s| s["folders"][0]["id"] == 73)
            && find(d, "spaces", 3200).is_some_and(|s| s["folders"] == json!([]))
            && find(d, "tasks", 62).is_some_and(|t| t["list_id"] == 61)
    });
    // into a space shared with chosen people it goes
    b.change(|d| {
        let list = find_mut(d, "spaces", 60)["lists"]
            .as_array_mut()
            .unwrap()
            .remove(0);
        find_mut(d, "spaces", 70)["lists"]
            .as_array_mut()
            .unwrap()
            .push(list);
    });
    a.wait("the Team list in Plans", |d| {
        find(d, "spaces", 70).is_some_and(|s| s["lists"].to_string().contains("Team list"))
    });
    // the owner moves it into her Personal space
    a.change(|d| {
        let list = find_mut(d, "spaces", 70)["lists"]
            .as_array_mut()
            .unwrap()
            .remove(0);
        assert_eq!(list["id"], 71);
        d["spaces"].as_array_mut().unwrap().push(json!(
            {"id": 3100, "name": "Ann's", "private_owner": 1, "statuses": [], "folders": [], "lists": [list]}));
    });
    b.wait("the Secret list leaves Bo's copy", |d| {
        !d.to_string().contains("Secret list")
    });
    round_trip(&mut b, &mut a, "Bo writes after", 3032);
    let mine = find(&a.data, "spaces", 3100).unwrap();
    assert_eq!(mine["lists"][0]["id"], 71, "{}", mine);
    server.stop();
}

#[test]
fn a_private_channel_stays_closed_when_its_last_member_leaves() {
    let home = TempHome::new("last-leaves");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b, mut c) = ann_bo_cy(server.port, plans_workspace("view"));
    b.change(|d| {
        d["channels"].as_array_mut().unwrap().push(json!({
            "id": 3400, "name": "bo-alone", "kind": "Channel", "private": true, "creator": 2,
            "topic": "", "members": [2], "last_read": 0,
            "messages": [{"id": 3401, "author": 2, "text": "Bo's secret", "ts": now()}]
        }));
    });
    round_trip(&mut b, &mut c, "Bo's channel is in", 3028);
    assert!(!c.data.to_string().contains("Bo's secret"));
    b.change(|d| find_mut(d, "channels", 3400)["members"] = json!([]));
    round_trip(&mut b, &mut c, "after Bo leaves", 3029);
    round_trip(&mut a, &mut c, "and Ann writes", 2024);
    assert!(
        !c.data.to_string().contains("Bo's secret"),
        "Cy doesn't get the channel: {}",
        c.data
    );
    server.stop();
}

#[test]
fn hidden_items_never_leak_through_deltas() {
    let home = TempHome::new("deltas-hidden");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b) = two_apps(server.port);
    let code = a.invite(3, Role::Member);
    let mut cy = App::join(server.port, &code);
    cy.wait("Cy's copy", |_| true);
    cy.updates.clear();
    // a private channel of Ann and Bo, and a task in Ann's Personal space
    a.change(|d| {
        d["channels"].as_array_mut().unwrap().push(json!({"id": 20, "name": "plans", "kind": "Channel", "private": true, "topic": "", "members": [1, 2], "messages": [{"id": 21, "author": 1, "text": "secret plan", "ts": 5}], "last_read": 0}));
        d["spaces"] = json!([{"id": 50, "name": "Personal", "private_owner": 1, "folders": [], "lists": [{"id": 51, "name": "Mine"}]}]);
        d["tasks"].as_array_mut().unwrap().push(json!({"id": 52, "list_id": 51, "name": "secret task", "activity": []}));
    });
    b.wait("the channel at Bo", |d| channel(d, 20).is_some());
    a.change(|d| {
        let ch = d["channels"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|c| c["id"] == 20)
            .unwrap();
        ch["messages"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": 22, "author": 1, "text": "more secret", "ts": 6}));
        d["tasks"][2]["name"] = json!("secret task renamed");
    });
    b.wait("the new message at Bo", |d| {
        channel(d, 20).is_some_and(|c| c["messages"].as_array().unwrap().len() == 2)
    });
    // something Cy may see, so Cy surely got the revisions before it
    a.change(say("for everyone", 2003));
    cy.wait("the message for everyone", |d| {
        texts(d).contains(&"for everyone".to_string())
    });
    assert!(cy.updates.len() >= 3);
    for u in &cy.updates {
        let text = u.to_string();
        assert!(
            !text.contains("secret")
                && !all_ids(u)
                    .iter()
                    .any(|i| [20, 21, 22, 50, 51, 52].contains(i)),
            "nothing hidden reached Cy: {}",
            text
        );
        let stamps = &u["extra"]["sync"]["stamps"];
        assert!(stamps.get("20").is_none() && stamps.get("52").is_none());
    }
    // added to the channel, Cy gets it whole, with what was said before
    a.change(|d| {
        let ch = d["channels"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|c| c["id"] == 20)
            .unwrap();
        ch["members"] = json!([1, 2, 3]);
    });
    cy.wait("the channel with its history at Cy", |d| {
        channel(d, 20).is_some_and(|c| c["messages"].as_array().unwrap().len() == 2)
    });
    // taken out again, it leaves Cy's copy (without being deleted for others)
    a.change(|d| {
        let ch = d["channels"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|c| c["id"] == 20)
            .unwrap();
        ch["members"] = json!([1, 2]);
    });
    cy.wait("the channel gone at Cy", |d| channel(d, 20).is_none());
    a.change(say("still here", 2004));
    b.wait("Bo still has the channel", |d| {
        channel(d, 20).is_some() && texts(d).contains(&"still here".to_string())
    });
    assert!(!b.meta().tombs.contains_key(&20));
    server.stop();
}

/// A channel Ann (1) made: Bo (2), a plain member, can join and leave it but
/// can't delete it, add or remove others, make it a default channel, or drop who made it by sending a
/// copy from an older app. In a channel from before makers were kept, anyone
/// in it may.
#[test]
fn only_a_channels_maker_or_an_admin_deletes_it_or_changes_its_members() {
    let home = TempHome::new("changuard");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b) = two_apps(server.port);
    a.change(|d| {
        let c = d["channels"].as_array_mut().unwrap();
        c.push(json!({"id": 40, "name": "ann's", "kind": "Channel", "topic": "", "creator": 1, "members": [1, 3], "messages": [], "last_read": 0}));
        c.push(json!({"id": 50, "name": "old", "kind": "Channel", "topic": "", "members": [1, 2], "messages": [], "last_read": 0}));
    });
    b.wait("B gets both", |d| {
        channel(d, 40).is_some() && channel(d, 50).is_some()
    });
    // B joins, removes Cy and drops the maker (an app that doesn't know it)
    b.change(|d| {
        let c = d["channels"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|c| c["id"] == 40)
            .unwrap();
        c["members"] = json!([1, 2]);
        c["name"] = json!("renamed by Bo");
        c["default_channel"] = json!(true);
        c.as_object_mut().unwrap().remove("creator");
    });
    a.wait("B joins at A", |d| {
        channel(d, 40).is_some_and(|c| c["members"] == json!([1, 3, 2]))
    });
    let c = channel(&a.data, 40).unwrap();
    assert_eq!(c["members"], json!([1, 3, 2]), "B joined, Cy stays");
    assert_eq!(c["creator"], 1, "the maker stays");
    assert_eq!(c["name"], "ann's", "only the owner renames it");
    assert!(
        c.get("default_channel").is_none(),
        "nor makes it a default channel: {}",
        c
    );
    // B deletes it: nothing happens for the team; B deletes the old one: gone
    b.change(|d| {
        d["channels"]
            .as_array_mut()
            .unwrap()
            .retain(|c| c["id"] != 40 && c["id"] != 50);
    });
    assert!(b.meta().tombs.contains_key(&40));
    a.wait("the old channel deleted at A", |d| channel(d, 50).is_none());
    // B makes Ann's channel private (Cy, not in it, would lose it) and
    // turns it into a DM: it stays a public channel
    b.change(|d| {
        d["channels"].as_array_mut().unwrap().push(
            json!({"id": 40, "name": "renamed by Bo", "kind": "Direct", "private": true, "topic": "", "creator": 1, "members": [1, 3, 2], "messages": [], "last_read": 0}),
        );
    });
    round_trip(&mut b, &mut a, "after making it private", 3030);
    let c = channel(&a.data, 40).unwrap();
    assert_eq!(c["kind"], "Channel", "{}", c);
    assert!(c.get("private").is_none_or(|p| p == false), "{}", c);
    assert!(
        channel(&a.data, 40).is_some(),
        "Ann's channel is still there"
    );
    // an admin may
    a.change(|d| {
        d["channels"].as_array_mut().unwrap().push(json!({"id": 60, "name": "bo's", "kind": "Channel", "topic": "", "creator": 2, "members": [2], "messages": [], "last_read": 0}));
    });
    b.wait("B gets 60", |d| channel(d, 60).is_some());
    a.change(|d| {
        d["channels"]
            .as_array_mut()
            .unwrap()
            .retain(|c| c["id"] != 60);
    });
    b.wait("the owner deleted Bo's channel", |d| {
        channel(d, 60).is_none()
    });
    server.stop();
}

/// Only the workspace's owner renames a channel: not a plain member (even
/// for one they made), not an admin. Anyone still names a channel they make
/// and changes its topic.
#[test]
fn only_the_owner_renames_a_channel() {
    let home = TempHome::new("chanrename");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b) = two_apps(server.port);
    let named = |id: u64, name: &'static str| {
        move |d: &Value| channel(d, id).is_some_and(|c| c["name"] == name)
    };
    // Bo makes and names one
    b.change(|d| {
        d["channels"].as_array_mut().unwrap().push(json!({"id": 9100, "name": "bo's", "kind": "Channel", "topic": "", "creator": 2, "members": [2], "messages": [], "last_read": 0}));
    });
    a.wait("Bo's channel reaches Ann", named(9100, "bo's"));
    // and renames it and changes its topic: only the topic goes through
    b.change(|d| {
        let c = d["channels"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|c| c["id"] == 9100)
            .unwrap();
        c["name"] = json!("bo renamed");
        c["topic"] = json!("lunch");
    });
    let kept =
        |d: &Value| channel(d, 9100).is_some_and(|c| c["name"] == "bo's" && c["topic"] == "lunch");
    a.wait("the topic reaches Ann, not the name", kept);
    b.wait("Bo gets the name back", kept);
    // nor as an admin
    a.client.send(Msg::SetRole {
        member: 2,
        role: Role::Admin,
    });
    b.until("B learns it is admin", |b| b.role == Some(Role::Admin));
    b.change(|d| {
        let c = d["channels"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|c| c["id"] == 9100)
            .unwrap();
        c["name"] = json!("admin renamed");
        c["topic"] = json!("dinner");
    });
    let kept =
        |d: &Value| channel(d, 9100).is_some_and(|c| c["name"] == "bo's" && c["topic"] == "dinner");
    a.wait("an admin's topic reaches Ann, not the name", kept);
    b.wait("the admin gets the name back", kept);
    // the owner renames it
    a.change(|d| {
        let c = d["channels"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|c| c["id"] == 9100)
            .unwrap();
        c["name"] = json!("ann renamed");
    });
    b.wait("the owner's rename reaches Bo", named(9100, "ann renamed"));
    server.stop();
}

/// Only the workspace's owner changes the order of the channels (`pos`,
/// the same in everyone's sidebar): not a plain member, not an admin.
#[test]
fn only_the_owner_orders_the_channels() {
    let home = TempHome::new("chanorder");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b) = two_apps(server.port);
    a.change(|d| {
        d["channels"].as_array_mut().unwrap().push(json!({"id": 9200, "name": "news", "kind": "Channel", "topic": "", "creator": 1, "members": [], "messages": [], "last_read": 0}));
    });
    b.wait("#news reaches Bo", |d| channel(d, 9200).is_some());
    let set_pos = |news: i64, general: i64| {
        move |d: &mut Value| {
            for c in d["channels"].as_array_mut().unwrap() {
                if c["id"] == 9200 {
                    c["pos"] = json!(news);
                    c["topic"] = json!(format!("topic {news}"));
                } else if c["id"] == 10 {
                    c["pos"] = json!(general);
                }
            }
        }
    };
    let placed = |news: i64, general: i64, topic: &'static str| {
        move |d: &Value| {
            channel(d, 9200).is_some_and(|c| c["pos"] == news && c["topic"] == topic)
                && channel(d, 10).is_some_and(|c| c["pos"] == general)
        }
    };
    // the owner puts #news first
    a.change(set_pos(0, 1));
    b.wait("the owner's order reaches Bo", placed(0, 1, "topic 0"));
    // Bo moves it back down: only the topic goes through
    b.change(set_pos(2, 1));
    a.wait(
        "the topic reaches Ann, not the order",
        placed(0, 1, "topic 2"),
    );
    b.wait("Bo gets the order back", placed(0, 1, "topic 2"));
    // nor as an admin
    a.client.send(Msg::SetRole {
        member: 2,
        role: Role::Admin,
    });
    b.until("B learns it is admin", |b| b.role == Some(Role::Admin));
    b.change(set_pos(3, 1));
    a.wait(
        "an admin's topic reaches Ann, not the order",
        placed(0, 1, "topic 3"),
    );
    b.wait("the admin gets the order back", placed(0, 1, "topic 3"));
    // the owner moves it again
    a.change(set_pos(4, 1));
    b.wait("the owner's new order reaches Bo", placed(4, 1, "topic 4"));
    server.stop();
}

// ---- spaces shared with chosen people

/// A team space and "Plans", shared with Bo (2) at `level` only, with a
/// list, a folder with a list, tasks (one with Ann's comment), a doc with a
/// sub page, a dashboard and a form in it.
fn plans_workspace(level: &str) -> Value {
    let mut ws = workspace();
    ws["spaces"] = json!([
        {"id": 60, "name": "Team", "color": [1, 2, 3], "statuses": [], "folders": [], "lists": [{"id": 61, "name": "Team list"}]},
        {"id": 70, "name": "Plans", "color": [1, 2, 3], "statuses": [], "lists": [{"id": 71, "name": "Secret list"}],
         "folders": [{"id": 73, "name": "Plan folder", "lists": [{"id": 74, "name": "Folder list"}]}],
         "sharing": {"everyone": false, "people": [{"member": 2, "level": level}]}}
    ]);
    let tasks = ws["tasks"].as_array_mut().unwrap();
    tasks.push(
        json!({"id": 72, "list_id": 71, "name": "Secret task", "updated": 0,
        "activity": [{"id": 76, "ts": 1, "author": 1, "text": "secret comment", "comment": true}]}),
    );
    tasks.push(json!({"id": 75, "list_id": 74, "name": "Folder task", "activity": []}));
    tasks.push(json!({"id": 62, "list_id": 61, "name": "Team task", "activity": []}));
    ws["docs"] = json!([
        {"id": 90, "owner": 1, "space": 70, "title": "Secret doc", "body": "plans", "created": 0, "updated": 0},
        {"id": 91, "owner": 1, "parent": 90, "title": "Secret page", "body": "more", "created": 0, "updated": 0}
    ]);
    ws["extra"]["dashboards"] = json!([{"id": 95, "name": "Secret board", "space": 70}]);
    ws["extra"]["forms"] =
        json!([{"id": 96, "name": "Secret form", "list_id": 74, "description": "", "fields": []}]);
    ws
}

const SECRETS: [&str; 10] = [
    "Secret list",
    "Folder list",
    "Plan folder",
    "Secret task",
    "Folder task",
    "secret comment",
    "Secret doc",
    "Secret page",
    "Secret board",
    "Secret form",
];

/// Ann (the owner) with `ws` on the server, Bo (2) and Cy (3) joined.
fn ann_bo_cy(port: u16, ws: Value) -> (App, App, App) {
    let mut a = App::connect(port, Some(ws));
    a.wait("A's copy on the server", |_| true);
    a.until("A is the owner", |a| a.role == Some(Role::Owner));
    let mut joined = vec![];
    for m in [2, 3] {
        let code = a.invite(m, Role::Member);
        let mut x = App::join(port, &code);
        x.wait("the team's copy", |d| {
            task_names(d).contains(&"Team task".to_string())
        });
        joined.push(x);
    }
    let c = joined.pop().unwrap();
    let b = joined.pop().unwrap();
    (a, b, c)
}

fn find<'a>(d: &'a Value, path: &str, id: u64) -> Option<&'a Value> {
    path.split('.')
        .try_fold(d, |v, p| v.get(p))?
        .as_array()?
        .iter()
        .find(|x| x["id"] == id)
}

fn find_mut<'a>(d: &'a mut Value, path: &str, id: u64) -> &'a mut Value {
    let mut cur = d;
    for p in path.split('.') {
        cur = cur.get_mut(p).unwrap();
    }
    cur.as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|x| x["id"] == id)
        .unwrap()
}

fn has_all(d: &Value) -> bool {
    let text = d.to_string();
    SECRETS.iter().all(|s| text.contains(s))
}

fn has_none(d: &Value) -> bool {
    let text = d.to_string();
    SECRETS.iter().all(|s| !text.contains(s)) && find(d, "spaces", 70).is_none()
}

/// A marker message from `from` that `to` waits for: everything `from`
/// sent before it has been merged.
fn round_trip(from: &mut App, to: &mut App, text: &str, id: u64) {
    let author = from.member.expect("signed in");
    from.change(say_as(text, id, author));
    to.wait(text, |d| texts(d).contains(&text.to_string()));
}

/// Nothing of Plans (or anything in it) reaches Cy, who it isn't shared
/// with; Bo gets it all. An admin sees it too.
#[test]
fn a_space_shared_with_chosen_people_reaches_only_them() {
    let home = TempHome::new("sharehide");
    let server = Server::start_at(&home, 0);
    let (mut a, b, mut c) = ann_bo_cy(server.port, plans_workspace("view"));
    assert!(has_all(&b.data), "Bo gets Plans: {}", b.data);
    assert!(has_none(&c.data), "Cy gets none of it: {}", c.data);
    assert!(c.data.to_string().contains("Team list"));
    // what Cy sends doesn't touch it
    c.change(|d| {
        d["tasks"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": 72, "list_id": 71, "name": "Cy's", "activity": []}));
        d["tasks"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": 9001, "list_id": 71, "name": "Cy's new", "activity": []}));
    });
    round_trip(&mut c, &mut a, "after Cy", 3001);
    assert_eq!(find(&a.data, "tasks", 72).unwrap()["name"], "Secret task");
    assert!(
        find(&a.data, "tasks", 9001).is_none(),
        "nothing new in a space closed to Cy"
    );
    c.wait("Cy's new task leaves Cy's copy", |d| {
        find(d, "tasks", 9001).is_none()
    });
    assert!(!c.put_back.is_empty(), "Cy is told");
    // an admin sees every shared space
    a.client.send(Msg::SetRole {
        member: 3,
        role: Role::Admin,
    });
    c.wait("Cy, now an admin, gets Plans", has_all);
    server.stop();
}

/// Bo may only view Plans: renames, new and deleted tasks, list and doc
/// changes, comments and a change to who it's shared with all stay out of
/// the team's copy, and Bo's own copy goes back to the team's version.
/// Opening a doc (his own view of it) still counts.
#[test]
fn a_view_only_member_changes_nothing_and_gets_the_teams_version_back() {
    let home = TempHome::new("shareview");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b, _c) = ann_bo_cy(server.port, plans_workspace("view"));
    b.change(|d| {
        find_mut(d, "tasks", 72)["name"] = json!("Bo was here");
        find_mut(d, "tasks", 72)["activity"]
            .as_array_mut()
            .unwrap()
            .push(
                json!({"id": 9002, "ts": 5, "author": 2, "text": "Bo's comment", "comment": true}),
            );
        d["tasks"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": 9001, "list_id": 71, "name": "Bo's new", "activity": []}));
        d["tasks"].as_array_mut().unwrap().retain(|t| t["id"] != 75);
        let sp = find_mut(d, "spaces", 70);
        sp["lists"][0]["name"] = json!("Bo's list");
        sp["name"] = json!("Bo's space");
        sp["sharing"]["people"] =
            json!([{"member": 2, "level": "full"}, {"member": 3, "level": "full"}]);
        find_mut(d, "docs", 90)["body"] = json!("changed by Bo");
        d["docs"].as_array_mut().unwrap().retain(|x| x["id"] != 91);
        find_mut(d, "extra.dashboards", 95)["name"] = json!("Bo's board");
    });
    assert!(b.meta().tombs.contains_key(&75));
    b.until("Bo is told", |b| !b.put_back.is_empty());
    b.wait("Bo's copy is the team's again", |d| {
        let sp = find(d, "spaces", 70);
        find(d, "tasks", 72)
            .is_some_and(|t| t["name"] == "Secret task" && !t.to_string().contains("Bo's comment"))
            && find(d, "tasks", 9001).is_none()
            && find(d, "tasks", 75).is_some()
            && find(d, "docs", 91).is_some()
            && find(d, "docs", 90).is_some_and(|x| x["body"] == "plans")
            && find(d, "extra.dashboards", 95).is_some_and(|x| x["name"] == "Secret board")
            && sp.is_some_and(|s| {
                s["name"] == "Plans"
                    && s["lists"][0]["name"] == "Secret list"
                    && s["sharing"]["people"] == json!([{"member": 2, "level": "view"}])
            })
    });
    round_trip(&mut b, &mut a, "after Bo", 3002);
    let ws = plans_workspace("view");
    for (path, id) in [
        ("tasks", 72),
        ("tasks", 75),
        ("docs", 90),
        ("docs", 91),
        ("spaces", 70),
        ("extra.dashboards", 95),
    ] {
        assert_eq!(
            find(&a.data, path, id).map(wb_sync::own_fields),
            find(&ws, path, id).map(wb_sync::own_fields),
            "{} {} as Ann made it",
            path,
            id
        );
    }
    assert!(find(&a.data, "tasks", 9001).is_none());
    assert!(!a.data.to_string().contains("Bo's comment"));
    // opening a doc notes Bo's own view of it
    b.put_back.clear();
    b.change(|d| {
        find_mut(d, "docs", 90)["views"] = json!([{"id": 9003, "member": 2, "at": [5]}]);
    });
    a.wait("Bo's view of the doc", |d| {
        find(d, "docs", 90).is_some_and(|x| x["views"][0]["member"] == 2)
    });
    round_trip(&mut b, &mut a, "after the view", 3003);
    b.pump();
    assert!(
        b.put_back.is_empty(),
        "nothing turned down: {:?}",
        b.put_back
    );
    server.stop();
}

/// Bo may only view Plans, but a task and a doc he made there (from when
/// he could edit) he may delete, with the subtask and sub page under them,
/// and bring back from his Trash. What Ann deleted he can't bring back.
#[test]
fn a_view_only_member_deletes_and_restores_what_they_made() {
    let home = TempHome::new("shareown");
    let server = Server::start_at(&home, 0);
    let mut ws = plans_workspace("view");
    let made = |by: u64| json!([{"id": 7701, "ts": 1, "author": by, "text": "created this task", "comment": false}]);
    let tasks = ws["tasks"].as_array_mut().unwrap();
    tasks.push(json!({"id": 77, "list_id": 71, "name": "Bo's task", "activity": made(2)}));
    tasks
        .push(json!({"id": 78, "list_id": 71, "parent": 77, "name": "Under Bo's", "activity": []}));
    let docs = ws["docs"].as_array_mut().unwrap();
    docs.push(json!({"id": 92, "owner": 2, "space": 70, "title": "Bo's doc", "body": "b", "created": 0, "updated": 0}));
    docs.push(json!({"id": 93, "owner": 1, "parent": 92, "title": "Under Bo's doc", "body": "c", "created": 0, "updated": 0}));
    let (mut a, mut b, _c) = ann_bo_cy(server.port, ws);
    let kept = b.data.clone();
    let gone = [("tasks", 77), ("tasks", 78), ("docs", 92), ("docs", 93)];
    b.change(|d| {
        d["tasks"]
            .as_array_mut()
            .unwrap()
            .retain(|t| t["id"] != 77 && t["id"] != 78);
        d["docs"]
            .as_array_mut()
            .unwrap()
            .retain(|x| x["id"] != 92 && x["id"] != 93);
    });
    a.wait("Bo's task and doc are gone", |d| {
        gone.iter().all(|(p, id)| find(d, p, *id).is_none())
    });
    round_trip(&mut b, &mut a, "after the delete", 3020);
    b.pump();
    assert!(b.put_back.is_empty(), "his own: {:?}", b.put_back);
    // back from his Trash
    b.change(|d| {
        for (p, id) in gone {
            let x = find(&kept, p, id).unwrap().clone();
            d[p].as_array_mut().unwrap().push(x);
        }
    });
    a.wait("Bo's task and doc are back", |d| {
        gone.iter().all(|(p, id)| find(d, p, *id).is_some())
    });
    round_trip(&mut b, &mut a, "after the restore", 3021);
    b.pump();
    assert!(b.put_back.is_empty(), "his own back: {:?}", b.put_back);
    // what Ann deleted stays deleted
    let ann_task = find(&a.data, "tasks", 75).unwrap().clone();
    a.change(|d| d["tasks"].as_array_mut().unwrap().retain(|t| t["id"] != 75));
    b.wait("Ann's delete", |d| find(d, "tasks", 75).is_none());
    b.change(|d| d["tasks"].as_array_mut().unwrap().push(ann_task));
    b.until("Bo is told", |b| !b.put_back.is_empty());
    round_trip(&mut b, &mut a, "after Bo's try", 3022);
    assert!(find(&a.data, "tasks", 75).is_none());
    server.stop();
}

/// Bo may comment in Plans: his comments reach the team and he may edit and
/// delete them, but not Ann's comment or the task itself.
#[test]
fn a_comment_member_comments_but_changes_nothing_else() {
    let home = TempHome::new("sharecomment");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b, _c) = ann_bo_cy(server.port, plans_workspace("comment"));
    let comment = |d: &Value, id: u64| -> Option<Value> {
        find(d, "tasks", 72)?["activity"]
            .as_array()?
            .iter()
            .find(|x| x["id"] == id)
            .cloned()
    };
    // a comment moves the task's `updated`, as the app does
    b.change(|d| {
        let t = find_mut(d, "tasks", 72);
        t["updated"] = json!(999);
        t["activity"].as_array_mut().unwrap().push(
            json!({"id": 9010, "ts": 5, "author": 2, "text": "Bo's comment", "comment": true}),
        );
    });
    a.wait("Bo's comment at Ann", |d| comment(d, 9010).is_some());
    assert_eq!(find(&a.data, "tasks", 72).unwrap()["updated"], 0);
    round_trip(&mut b, &mut a, "after the comment", 3010);
    b.pump();
    assert!(b.put_back.is_empty(), "a comment is fine: {:?}", b.put_back);
    // his own comment: edited, then deleted
    b.change(|d| {
        let t = find_mut(d, "tasks", 72);
        let c = t["activity"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|x| x["id"] == 9010)
            .unwrap();
        c["text"] = json!("Bo's comment, edited");
    });
    a.wait("the edit at Ann", |d| {
        comment(d, 9010).is_some_and(|c| c["text"] == "Bo's comment, edited")
    });
    b.change(|d| {
        find_mut(d, "tasks", 72)["activity"]
            .as_array_mut()
            .unwrap()
            .retain(|x| x["id"] != 9010);
    });
    a.wait("the delete at Ann", |d| comment(d, 9010).is_none());
    // Ann's comment and the task stay hers
    b.change(|d| {
        let t = find_mut(d, "tasks", 72);
        t["name"] = json!("Renamed by Bo");
        t["activity"][0]["text"] = json!("Bo rewrote Ann");
        t["activity"][0]["author"] = json!(2);
    });
    b.until("Bo is told", |b| !b.put_back.is_empty());
    b.wait("Bo's copy is the team's again", |d| {
        find(d, "tasks", 72).is_some_and(|t| t["name"] == "Secret task")
            && comment(d, 76).is_some_and(|c| c["text"] == "secret comment" && c["author"] == 1)
    });
    round_trip(&mut b, &mut a, "after the rename", 3011);
    assert_eq!(find(&a.data, "tasks", 72).unwrap()["name"], "Secret task");
    assert_eq!(comment(&a.data, 76).unwrap()["text"], "secret comment");
    server.stop();
}

/// Bo may comment in Plans: on a doc's text he adds his comment and a
/// reply under Ann's, and deletes his own, but Ann's comment, the doc's
/// text and its reactions stay hers.
#[test]
fn a_comment_member_comments_on_a_doc_but_changes_nothing_else() {
    let home = TempHome::new("sharedoccomment");
    let server = Server::start_at(&home, 0);
    let mut ws = plans_workspace("comment");
    ws["docs"][0]["comments"] =
        json!([{"id": 9100, "author": 1, "quote": "plans", "text": "Ann's note", "ts": 1}]);
    let (mut a, mut b, _c) = ann_bo_cy(server.port, ws);
    let item = |d: &Value, id: u64| -> Option<Value> {
        find(d, "docs", 90)?["comments"]
            .as_array()?
            .iter()
            .find(|x| x["id"] == id)
            .cloned()
    };
    b.change(|d| {
        let c = find_mut(d, "docs", 90)["comments"].as_array_mut().unwrap();
        c.push(json!({"id": 9101, "author": 2, "quote": "pla", "text": "Bo's", "ts": 5}));
        c.push(json!({"id": 9102, "author": 2, "text": "Agreed", "ts": 6, "reply_to": 9100}));
    });
    a.wait("Bo's comment and reply at Ann", |d| {
        item(d, 9101).is_some() && item(d, 9102).is_some()
    });
    round_trip(&mut b, &mut a, "after the comments", 3030);
    b.pump();
    assert!(b.put_back.is_empty(), "comments are fine: {:?}", b.put_back);
    b.change(|d| {
        find_mut(d, "docs", 90)["comments"]
            .as_array_mut()
            .unwrap()
            .retain(|x| x["id"] != 9101);
    });
    a.wait("the delete at Ann", |d| item(d, 9101).is_none());
    // the text, Ann's comment and reactions stay the team's
    b.change(|d| {
        let doc = find_mut(d, "docs", 90);
        doc["body"] = json!("Bo's plans");
        doc["reactions"] = json!([{"emoji": "x", "users": [2]}]);
        doc["comments"][0]["text"] = json!("Bo rewrote Ann");
    });
    b.until("Bo is told", |b| !b.put_back.is_empty());
    b.wait("Bo's copy is the team's again", |d| {
        find(d, "docs", 90).is_some_and(|x| x["body"] == "plans" && x.get("reactions").is_none())
            && item(d, 9100).is_some_and(|c| c["text"] == "Ann's note")
    });
    round_trip(&mut b, &mut a, "after the rewrite", 3031);
    assert_eq!(find(&a.data, "docs", 90).unwrap()["body"], "plans");
    assert!(item(&a.data, 9102).is_some());
    server.stop();
}

/// Bo may edit in Plans: tasks yes, but the space's settings, who it's
/// shared with and deleting it need Full (or an owner or admin). Once Ann
/// gives him Full, he shares it with Cy.
#[test]
fn only_full_members_and_admins_change_a_spaces_sharing() {
    let home = TempHome::new("sharefull");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b, mut c) = ann_bo_cy(server.port, plans_workspace("edit"));
    b.change(|d| {
        find_mut(d, "tasks", 72)["name"] = json!("Edited by Bo");
        d["tasks"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": 9020, "list_id": 71, "name": "Bo's task", "activity": []}));
        find_mut(d, "spaces", 70)["lists"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": 9021, "name": "Bo's list"}));
    });
    a.wait("Bo's edits at Ann", |d| {
        find(d, "tasks", 72).is_some_and(|t| t["name"] == "Edited by Bo")
            && find(d, "tasks", 9020).is_some()
            && d.to_string().contains("Bo's list")
    });
    // his own sharing change and a rename of the space go back
    b.change(|d| {
        let sp = find_mut(d, "spaces", 70);
        sp["name"] = json!("Bo's space");
        sp["sharing"]["people"] =
            json!([{"member": 2, "level": "full"}, {"member": 3, "level": "view"}]);
    });
    b.until("Bo is told", |b| !b.put_back.is_empty());
    b.wait("Bo's copy has the team's sharing again", |d| {
        find(d, "spaces", 70).is_some_and(|s| {
            s["name"] == "Plans"
                && s["sharing"]["people"] == json!([{"member": 2, "level": "edit"}])
        })
    });
    round_trip(&mut b, &mut a, "after the sharing change", 3020);
    assert_eq!(find(&a.data, "spaces", 70).unwrap()["name"], "Plans");
    round_trip(&mut a, &mut c, "Cy hears", 2020);
    assert!(find(&c.data, "spaces", 70).is_none(), "still not Cy's");
    // nor by sending the sharing as a list of items (which merged as items
    // and opened the space to everyone)
    b.change(|d| find_mut(d, "spaces", 70)["sharing"] = json!([{"id": 987654321}]));
    round_trip(&mut b, &mut a, "after the sharing list", 3022);
    assert_eq!(
        find(&a.data, "spaces", 70).unwrap()["sharing"]["people"],
        json!([{"member": 2, "level": "edit"}])
    );
    round_trip(&mut a, &mut c, "Cy hears again", 2021);
    assert!(find(&c.data, "spaces", 70).is_none(), "still not Cy's");
    // deleting the space: it comes back with everything in it
    b.change(|d| {
        d["spaces"]
            .as_array_mut()
            .unwrap()
            .retain(|s| s["id"] != 70);
        d["tasks"].as_array_mut().unwrap().retain(|t| t["id"] != 72);
    });
    assert!(b.meta().tombs.contains_key(&70));
    b.wait("Plans back in Bo's copy", |d| {
        find(d, "spaces", 70).is_some_and(|s| s.to_string().contains("Secret list"))
            && find(d, "tasks", 72).is_some()
    });
    round_trip(&mut b, &mut a, "after the delete", 3021);
    assert!(find(&a.data, "spaces", 70).is_some() && find(&a.data, "tasks", 72).is_some());
    // with Full he may share it
    a.change(|d| {
        find_mut(d, "spaces", 70)["sharing"]["people"] = json!([{"member": 2, "level": "full"}]);
    });
    b.wait("Bo has Full", |d| {
        find(d, "spaces", 70).is_some_and(|s| s["sharing"]["people"][0]["level"] == "full")
    });
    b.change(|d| {
        find_mut(d, "spaces", 70)["sharing"]["people"]
            .as_array_mut()
            .unwrap()
            .push(json!({"member": 3, "level": "view"}));
    });
    c.wait("Cy gets Plans", |d| {
        find(d, "spaces", 70).is_some() && find(d, "tasks", 72).is_some()
    });
    server.stop();
}

/// When Ann takes Plans away from Bo it leaves his copy without being
/// deleted: his copies without it (and a stale one that deletes it) take
/// nothing from the team, and he gets it all back when it's shared again.
#[test]
fn losing_access_to_a_space_deletes_nothing() {
    let home = TempHome::new("sharelose");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b, _c) = ann_bo_cy(server.port, plans_workspace("edit"));
    let stale = b.data.clone();
    a.change(|d| find_mut(d, "spaces", 70)["sharing"]["people"] = json!([]));
    b.wait("Plans leaves Bo's copy", has_none);
    let m = b.meta();
    for id in [70, 71, 72, 73, 74, 75, 90, 91, 95, 96] {
        assert!(!m.tombs.contains_key(&id), "{} isn't deleted", id);
    }
    round_trip(&mut b, &mut a, "Bo without Plans", 3030);
    assert!(has_all(&a.data), "everything stays: {}", a.data);
    // a stale copy that still has Plans, edits it, then deletes it
    b.data["spaces"] = stale["spaces"].clone();
    b.data["tasks"] = stale["tasks"].clone();
    b.data["docs"] = stale["docs"].clone();
    b.change(|d| find_mut(d, "tasks", 72)["name"] = json!("Bo, from before"));
    b.change(|d| {
        d["spaces"]
            .as_array_mut()
            .unwrap()
            .retain(|s| s["id"] != 70);
        d["tasks"]
            .as_array_mut()
            .unwrap()
            .retain(|t| t["id"] != 72 && t["id"] != 75);
        d["docs"] = json!([]);
    });
    assert!(b.meta().tombs.contains_key(&72));
    round_trip(&mut b, &mut a, "after the stale copy", 3031);
    assert!(has_all(&a.data), "still everything: {}", a.data);
    assert_eq!(find(&a.data, "tasks", 72).unwrap()["name"], "Secret task");
    // shared again: back in Bo's copy
    a.change(|d| {
        find_mut(d, "spaces", 70)["sharing"]["people"] = json!([{"member": 2, "level": "view"}])
    });
    b.wait("Plans back at Bo", has_all);
    server.stop();
}

/// A folder moved out of a space closed to Cy into one Cy sees reaches Cy
/// with the list in it (and the list's task and form), though none of them
/// changed, so the change alone doesn't hold them.
#[test]
fn a_folder_moved_into_a_space_someone_sees_comes_with_its_lists() {
    let home = TempHome::new("sharemove");
    let server = Server::start_at(&home, 0);
    let (mut a, _b, mut c) = ann_bo_cy(server.port, plans_workspace("view"));
    assert!(has_none(&c.data), "Cy gets none of Plans: {}", c.data);
    a.change(|d| {
        let f = find_mut(d, "spaces", 70)["folders"]
            .as_array_mut()
            .unwrap()
            .remove(0);
        find_mut(d, "spaces", 60)["folders"]
            .as_array_mut()
            .unwrap()
            .push(f);
    });
    c.wait("the folder reaches Cy", |d| {
        find(d, "spaces", 60).is_some_and(|s| s["folders"][0]["id"] == 73)
    });
    let team = find(&c.data, "spaces", 60).unwrap();
    assert_eq!(
        team["folders"][0]["lists"][0]["name"], "Folder list",
        "with its list: {}",
        team
    );
    assert!(find(&c.data, "tasks", 75).is_some(), "and the task on it");
    assert!(
        find(&c.data, "extra.forms", 96).is_some(),
        "and the form on it"
    );
    assert!(find(&c.data, "spaces", 70).is_none(), "Plans stays closed");
    let text = c.data.to_string();
    for s in ["Secret list", "Secret task", "Secret doc"] {
        assert!(!text.contains(s), "{} stays out", s);
    }
    // Cy's next change keeps it all for the team
    round_trip(&mut c, &mut a, "after the move", 3040);
    let team = find(&a.data, "spaces", 60).unwrap();
    assert_eq!(team["folders"][0]["lists"][0]["id"], 74);
    server.stop();
}

/// A folder and a list moved out of a space Cy sees into one closed to
/// him leave his copy (with the task on the list), without being deleted:
/// the change only says the team space no longer has them, which alone
/// takes nothing away, so they would stay on his computer for good.
#[test]
fn a_folder_moved_into_a_space_someone_cant_see_leaves_their_copy() {
    let home = TempHome::new("sharemoveout");
    let server = Server::start_at(&home, 0);
    let (mut a, _b, mut c) = ann_bo_cy(server.port, plans_workspace("view"));
    a.change(|d| {
        find_mut(d, "spaces", 60)["folders"] = json!([
            {"id": 63, "name": "Team folder", "lists": [{"id": 64, "name": "Team folder list"}]}
        ]);
    });
    c.wait("the team folder reaches Cy", |d| {
        find(d, "spaces", 60).is_some_and(|s| s["folders"][0]["id"] == 63)
    });
    a.change(|d| {
        let team = find_mut(d, "spaces", 60);
        let folder = team["folders"].as_array_mut().unwrap().remove(0);
        let list = team["lists"].as_array_mut().unwrap().remove(0);
        let plans = find_mut(d, "spaces", 70);
        plans["folders"].as_array_mut().unwrap().push(folder);
        plans["lists"].as_array_mut().unwrap().push(list);
    });
    c.wait("the folder and list leave Cy's copy", |d| {
        let text = d.to_string();
        !text.contains("Team folder") && !text.contains("Team list") && !text.contains("Team task")
    });
    let team = find(&c.data, "spaces", 60).unwrap();
    assert_eq!(team["folders"], json!([]), "{}", team);
    assert_eq!(team["lists"], json!([]), "{}", team);
    let m = c.meta();
    for id in [61, 62, 63, 64] {
        assert!(!m.tombs.contains_key(&id), "{} isn't deleted", id);
    }
    // Cy's next change takes nothing from the team
    round_trip(&mut c, &mut a, "after the move out", 3041);
    let plans = find(&a.data, "spaces", 70).unwrap();
    assert!(plans.to_string().contains("Team folder list"), "{}", plans);
    assert!(plans["lists"]
        .as_array()
        .unwrap()
        .iter()
        .any(|l| l["id"] == 61));
    assert!(find(&a.data, "tasks", 62).is_some());
    // shared with Cy: they come back
    a.change(|d| {
        find_mut(d, "spaces", 70)["sharing"]["people"] = json!([{"member": 3, "level": "view"}])
    });
    c.wait("the folder is back at Cy", |d| {
        find(d, "spaces", 70).is_some_and(|s| s.to_string().contains("Team folder list"))
            && find(d, "tasks", 62).is_some()
    });
    server.stop();
}

/// Made an admin, Cy hears the new role before the copy it opens up: an
/// app goes by its role for what it may see, and the copy with Plans must
/// not arrive while it still thinks it's a member.
#[test]
fn a_new_role_arrives_before_the_copy_it_opens_up() {
    let home = TempHome::new("roleorder");
    let server = Server::start_at(&home, 0);
    let (a, _b, mut c) = ann_bo_cy(server.port, plans_workspace("view"));
    assert!(has_none(&c.data));
    c.heard.clear();
    a.client.send(Msg::SetRole {
        member: 3,
        role: Role::Admin,
    });
    c.wait("Cy, now an admin, gets Plans", has_all);
    let first_copy = c.heard.iter().position(|h| h.starts_with("copy")).unwrap();
    let role = c
        .heard
        .iter()
        .position(|h| h == "role Admin")
        .expect("Cy hears the new role");
    assert!(role < first_copy, "the role first: {:?}", c.heard);
    server.stop();
}

#[test]
fn a_slack_import_of_the_last_day_sends_no_iphone_pushes() {
    let home = TempHome::new("push-imported");
    let fake = Arc::new(FakePush::default());
    let server = Server::start_with(
        &home,
        0,
        workboard_server::Options {
            push: Some(fake.clone()),
            ..Default::default()
        },
    );
    let port = server.port;
    let (mut a, mut b) = two_apps(port);
    let ann = "a1".repeat(32);
    phone(&mut a, port, 1, &ann, &home);
    // Bo imports a Slack export: a DM to Ann, a mention of her and a reply
    // in her thread, all from the last hour
    b.change(|d| {
        let ts = now() / 1000 - 3600;
        d["channels"].as_array_mut().unwrap().push(json!({"id": 50, "name": "", "kind": "Direct", "topic": "", "members": [1, 2], "messages": [{"id": 51, "author": 2, "text": "from Slack", "ts": ts, "imported": "slack:D1:1.1"}], "last_read": 0}));
        d["channels"][0]["messages"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": 52, "author": 2, "text": "@Ann from Slack", "ts": ts, "imported": "slack:C1:1.2"}));
        d["channels"][0]["messages"][0]["replies"] =
            json!([{"id": 53, "author": 2, "text": "old reply", "ts": ts, "imported": "slack:C1:1.3"}]);
    });
    a.wait("the import at Ann's computer", |d| channel(d, 50).is_some());
    // then a message written here: only that one pushes
    b.change(in_general("@Ann written here", 54, 2));
    wait_for("the new mention pushed", || fake.to(&ann).len() == 1);
    std::thread::sleep(Duration::from_millis(300));
    let sent = fake.to(&ann);
    assert_eq!(
        sent.len(),
        1,
        "nothing for the imported messages: {:?}",
        sent
    );
    assert_eq!(sent[0]["aps"]["alert"]["body"], "@Ann written here");
    server.stop();
}

#[test]
fn an_app_on_sync_format_3_is_told_to_update_and_its_changes_are_not_taken() {
    // format 3 notes a whole time entry list or custom field map as one
    // field, so its copy could undo a teammate's entry
    assert_eq!(wb_net::OLDEST_SYNC, 5);
    assert_eq!(wb_sync::META_V, wb_net::OLDEST_SYNC);
    let home = TempHome::new("sync-3");
    let server = Server::start_at(&home, 0);
    let (mut a, b) = two_apps(server.port);
    let token = b.token.clone();
    let device = b.device.clone();
    drop(b);
    let mut old = App::start(
        server.port,
        Value::Null,
        SignIn {
            token,
            device,
            app: Some("0.1.9".into()),
            sync: Some(3),
            ..Default::default()
        },
    );
    old.wait("the round-3 app still gets the team's copy", |d| {
        task_names(d) == ["Plan", "Ship"]
    });
    old.change(|d| d["tasks"][0]["name"] = json!("Plan (round 3)"));
    old.until("the round-3 app is told to update", |o| {
        o.denied.iter().any(|d| d == wb_net::UPDATE_NEEDED)
    });
    a.change(|d| d["tasks"][1]["name"] = json!("Ship (A)"));
    old.wait("A's change at the round-3 app", |d| {
        d["tasks"][1]["name"] == "Ship (A)"
    });
    a.wait("A's copy", |d| d["tasks"][1]["name"] == "Ship (A)");
    assert_eq!(
        a.data["tasks"][0]["name"], "Plan",
        "the round-3 app's change was not taken"
    );
    server.stop();
}

#[test]
fn an_app_on_sync_format_4_cannot_double_a_goals_targets() {
    // format 4 (0.1.21 and before) drops target ids and keeps both the
    // team's targets and its own id-less ones, so each round trip doubled them
    let home = TempHome::new("sync-4");
    let server = Server::start_at(&home, 0);
    let (mut a, b) = two_apps(server.port);
    a.change(|d| {
        d["extra"]["goals"] = json!([{"id": 70, "name": "QA", "color": [0, 0, 0], "due": null, "owner": 1,
            "targets": [{"name": "Home", "kind": {"TrueFalse": {"done": false}}}], "log": []}]);
    });
    let token = b.token.clone();
    let device = b.device.clone();
    drop(b);
    let mut old = App::start(
        server.port,
        Value::Null,
        SignIn {
            token,
            device,
            app: Some("0.1.21".into()),
            sync: Some(4),
            ..Default::default()
        },
    );
    old.wait("the format-4 app gets the goal", |d| {
        d["extra"]["goals"][0]["targets"]
            .as_array()
            .is_some_and(|t| !t.is_empty())
    });
    old.change(|d| {
        let t = d["extra"]["goals"][0]["targets"][0].clone();
        let mut bare = t.clone();
        bare.as_object_mut().unwrap().remove("id");
        d["extra"]["goals"][0]["targets"] = json!([t, bare]);
    });
    old.until("the format-4 app is told to update", |o| {
        o.denied.iter().any(|d| d == wb_net::UPDATE_NEEDED)
    });
    a.change(|d| d["tasks"][0]["name"] = json!("Plan (A)"));
    old.wait("A's change at the format-4 app", |d| {
        d["tasks"][0]["name"] == "Plan (A)"
    });
    a.wait("A's copy", |d| d["tasks"][0]["name"] == "Plan (A)");
    assert_eq!(
        a.data["extra"]["goals"][0]["targets"]
            .as_array()
            .map(|t| t.len()),
        Some(1),
        "the format-4 app's id-less copy of the target was not taken"
    );
    server.stop();
}

/// Everything a bare connection gets up to the pong for a ping sent now.
fn until_pong(raw: &mut Raw) -> Vec<Value> {
    raw.send(json!({"type": "ping"}));
    let mut got = vec![];
    loop {
        let m = raw.0.read().expect("a message from the server");
        if let tungstenite::Message::Text(t) = m {
            let v: Value = serde_json::from_str(t.as_str()).unwrap();
            if v["type"] == "pong" {
                return got;
            }
            got.push(v);
        }
    }
}

/// Each access request gets one answer on its connection: the access list
/// a change sends to every connection doesn't also go to the one whose
/// request made it, so back-to-back requests can't take each other's
/// answers. Answers say they are answers; the lists others get say they
/// weren't asked for.
#[test]
fn each_access_request_gets_one_answer_on_its_connection() {
    let home = TempHome::new("one-answer");
    let server = Server::start_at(&home, 0);
    let (a, _b) = two_apps(server.port);
    let hello =
        json!({"type": "hello", "device": a.device, "token": a.token, "sync": wb_sync::META_V});
    let mut asker = Raw::connect(server.port, hello.clone());
    assert_eq!(asker.next("welcome")["role"], "owner");
    let first = asker.next("access");
    assert_eq!(
        first["answer"], false,
        "the list after signing in wasn't asked for"
    );
    let mut other = Raw::connect(server.port, hello);
    other.next("welcome");
    other.next("access");
    // whatever the other connection's sign-in sent has arrived
    until_pong(&mut asker);
    until_pong(&mut other);

    asker.send(json!({"type": "set_role", "member": 2, "role": "admin"}));
    asker.send(json!({"type": "revoke", "member": 1}));
    asker.send(json!({"type": "access_list"}));
    asker.send(json!({"type": "create_invite", "member": 2, "role": "member"}));
    asker.send(json!({"type": "set_role", "member": 2, "role": "member"}));
    let got: Vec<Value> = until_pong(&mut asker)
        .into_iter()
        .filter(|m| m["type"] != "update" && m["type"] != "delta")
        .collect();
    let kinds: Vec<&str> = got.iter().map(|m| m["type"].as_str().unwrap()).collect();
    assert_eq!(
        kinds,
        ["access", "error", "access", "invite", "access"],
        "one answer per request, in order: {:?}",
        got
    );
    assert!(got[1]["message"].as_str().unwrap().contains("owner"));
    assert_eq!(got[1]["code"], wb_net::CODE_DENIED);
    for i in [0, 2, 4] {
        assert_eq!(got[i]["answer"], true, "{}", got[i]);
    }
    let role_of_2 = |m: &Value| {
        m["people"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["member"] == 2)
            .unwrap()["role"]
            .clone()
    };
    assert_eq!(role_of_2(&got[0]), "admin");
    assert_eq!(role_of_2(&got[4]), "member");

    // the owner's other connection hears each change once, unasked (the
    // refusal and the plain list changed nothing)
    let heard: Vec<Value> = until_pong(&mut other)
        .into_iter()
        .filter(|m| m["type"] == "access")
        .collect();
    assert_eq!(heard.len(), 3, "{:?}", heard);
    assert!(heard.iter().all(|m| m["answer"] == false), "{:?}", heard);
    assert_eq!(role_of_2(&heard[2]), "member");
    server.stop();
}

// ------------------------------------------------- behind an HTTPS front

/// A TLS front before the server, the way Cloudflare Tunnel puts one there:
/// apps reach https://localhost:<port>, it passes the bytes on to the
/// server's plain port. `cert`/`key` are DER files in tests/tls.
fn tls_front(server_port: u16, cert: &str, key: &str) -> u16 {
    use tokio_rustls::rustls;
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/tls");
    let cert = rustls::pki_types::CertificateDer::from(std::fs::read(dir.join(cert)).unwrap());
    let key = rustls::pki_types::PrivateKeyDer::Pkcs8(std::fs::read(dir.join(key)).unwrap().into());
    let cfg = rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_no_client_auth()
    .with_single_cert(vec![cert], key)
    .unwrap();
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(cfg));
    let (port_tx, port_rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async move {
            let l = tokio::net::TcpListener::bind(("127.0.0.1", 0))
                .await
                .unwrap();
            port_tx.send(l.local_addr().unwrap().port()).unwrap();
            loop {
                let Ok((sock, _)) = l.accept().await else {
                    return;
                };
                let acceptor = acceptor.clone();
                tokio::spawn(async move {
                    let Ok(mut tls) = acceptor.accept(sock).await else {
                        return;
                    };
                    let Ok(mut back) =
                        tokio::net::TcpStream::connect(("127.0.0.1", server_port)).await
                    else {
                        return;
                    };
                    let _ = tokio::io::copy_bidirectional(&mut tls, &mut back).await;
                    use tokio::io::AsyncWriteExt;
                    let _ = tls.shutdown().await;
                });
            }
        });
    });
    port_rx.recv_timeout(Duration::from_secs(10)).unwrap()
}

fn trust_test_certificate() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/tls");
        wb_net::trust_certificate(std::fs::read(dir.join("cert.der")).unwrap());
    });
}

#[test]
fn apps_work_through_an_https_front() {
    trust_test_certificate();
    let home = TempHome::new("https-front");
    let server = Server::start_at(&home, 0);
    let front = tls_front(server.port, "cert.der", "key.der");
    let addr = format!("https://localhost:{}", front);

    // the owner sets up the server through the front, B joins through it
    let mut d = workspace();
    let mut meta = SyncMeta::default();
    wb_sync::stamp(&d, &mut meta, now());
    d["extra"]["sync"] = serde_json::to_value(&meta).unwrap();
    let mut a = App::start_at(
        &addr,
        d,
        SignIn {
            claim: Some(1),
            ..Default::default()
        },
    );
    a.wait("A's copy on the server", |_| true);
    a.until("A is the owner", |a| a.role == Some(Role::Owner));
    let code = a.invite(2, Role::Member);
    let mut b = App::start_at(
        &addr,
        Value::Null,
        SignIn {
            invite: Some(code),
            ..Default::default()
        },
    );
    b.wait("B gets the team's copy", |d| {
        task_names(d) == ["Plan", "Ship"]
    });
    a.change(say("over TLS", 500));
    b.wait("A's message reaches B", |d| {
        texts(d).contains(&"over TLS".to_string())
    });

    // a picture goes up and comes down through the front too
    a.until("A has a token", |a| a.token.is_some());
    b.until("B has a token", |b| b.token.is_some());
    let (path, sha, bytes) = some_file(&home.join("work"), "photo.jpg", 2 << 20);
    wb_net::upload(
        &addr,
        &auth(&a),
        &sha,
        &path,
        "image/jpeg",
        &mut no_progress(),
    )
    .unwrap();
    assert_eq!(
        wb_net::remote_size(&addr, &auth(&b), &sha).unwrap(),
        Some(bytes.len() as u64)
    );
    let dest = home.join("work").join("b-cache").join(&sha);
    wb_net::download(&addr, &auth(&b), &sha, &dest, &mut no_progress()).unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), bytes);
    assert_eq!(
        wb_net::forgot_password(&addr, "nobody@team.io"),
        Ok(false),
        "no mail set up on this server"
    );
    server.stop();
}

#[test]
fn a_front_with_a_certificate_nobody_trusts_is_refused() {
    trust_test_certificate();
    let home = TempHome::new("https-untrusted");
    let server = Server::start_at(&home, 0);
    let front = tls_front(server.port, "untrusted-cert.der", "untrusted-key.der");
    let addr = format!("https://localhost:{}", front);
    let mut a = App::connect_at(&addr, workspace());
    a.until("refused or retrying", |a| {
        matches!(&a.status, Some(Status::Reconnecting(why)) if why.contains("secure connection"))
    });
    assert_eq!(a.role, None, "never signed in");
    let err = wb_net::remote_size(
        &addr,
        &wb_net::Auth {
            device: "d".into(),
            token: "t".into(),
        },
        &"0".repeat(64),
    )
    .unwrap_err();
    assert!(matches!(err, wb_net::FileError::Net(_)), "{:?}", err);
    server.stop();
}

/// What Cloudflare Tunnel adds to a request it passes on from the internet.
const VIA_TUNNEL: &str = "Host: wb.example.com\r\nX-Forwarded-Proto: https\r\nX-Forwarded-For: 203.0.113.9\r\nCf-Connecting-Ip: 203.0.113.9\r\n";

#[test]
fn through_the_tunnel_links_are_https_and_health_says_little() {
    let home = TempHome::new("via-tunnel");
    let server = Server::start_at(&home, 0);

    // the join page gives the address the browser came to, as https
    let (_, body) = http_get_with(server.port, "/join?code=ABCD-EFGH-JKMN", VIA_TUNNEL);
    let body = String::from_utf8(body).unwrap();
    assert!(
        body.contains(
            r#"href="workboard://join?server=https%3A%2F%2Fwb.example.com&amp;code=ABCD-EFGH-JKMN""#
        ),
        "{}",
        body
    );
    assert!(body.contains("<dd>https://wb.example.com</dd>"), "{}", body);
    let link = wb_net::parse_join(
        "workboard://join?server=https%3A%2F%2Fwb.example.com&code=ABCD-EFGH-JKMN",
    );
    assert_eq!(
        wb_net::server_url(link.server.as_deref().unwrap())
            .unwrap()
            .2,
        "wss://wb.example.com/ws",
        "the app takes the link's server as the secure address"
    );

    // from the internet /health says it is up and nothing more
    let (head, body) = http_get_with(server.port, "/health", VIA_TUNNEL);
    assert!(head.starts_with("HTTP/1.1 200"), "{}", head);
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v, json!({"ok": true}));
    // asked on the Mac mini itself: everything, as before
    let (_, body) = http_get(server.port, "/health");
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["ok"], true);
    assert!(
        v.get("devices").is_some() && v.get("rev").is_some(),
        "{}",
        v
    );
    server.stop();
}

#[test]
fn one_server_answers_on_two_addresses_as_one_team() {
    // --bind with two addresses (say 127.0.0.1 for cloudflared and a LAN one)
    let home = TempHome::new("two-addresses");
    let (ports_tx, ports_rx) = std::sync::mpsc::channel();
    let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
    let h = home.clone();
    let thread = std::thread::spawn(move || {
        tokio::runtime::Runtime::new()
            .unwrap()
            .block_on(async move {
                let one = tokio::net::TcpListener::bind(("127.0.0.1", 0))
                    .await
                    .unwrap();
                let two = tokio::net::TcpListener::bind(("127.0.0.1", 0))
                    .await
                    .unwrap();
                ports_tx
                    .send((
                        one.local_addr().unwrap().port(),
                        two.local_addr().unwrap().port(),
                    ))
                    .unwrap();
                workboard_server::serve_on(vec![one, two], h, Default::default(), async {
                    let _ = stop_rx.await;
                })
                .await
                .unwrap();
            });
    });
    let (one, two) = ports_rx.recv_timeout(Duration::from_secs(10)).unwrap();
    let mut a = App::connect(one, Some(workspace()));
    a.until("A is the owner", |a| a.role == Some(Role::Owner));
    let code = a.invite(2, Role::Member);
    let mut b = App::join(two, &code);
    b.wait("B, on the other address, gets the team's copy", |d| {
        task_names(d) == ["Plan", "Ship"]
    });
    b.change(say_as("from the other side", 600, 2));
    a.wait("B's message reaches A", |d| {
        texts(d).contains(&"from the other side".to_string())
    });
    let _ = stop_tx.send(());
    thread.join().unwrap();
    assert!(
        std::fs::read_to_string(home.join(workboard_server::WORKSPACE_FILE))
            .unwrap()
            .contains("from the other side"),
        "saved when it stopped"
    );
}

#[test]
fn a_plain_member_cant_change_people_or_team_settings_and_gets_the_teams_version_back() {
    let home = TempHome::new("memberguard");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b) = two_apps(server.port);
    // the workspace has a colour, and Bo's app has saved once, so a changed
    // setting gets a stamp (as in the app)
    a.change(|_| {});
    // and team-wide things Ann set up: features, a field, a rule, a template, a team
    a.change(|d| {
        d["extra"]["workspace_color"] = json!([9, 9, 9]);
        d["extra"]["bot_name"] = json!("Chagok bot");
        d["extra"]["bot_icon"] = json!({"file": "aa".repeat(32), "name": "Bot icon.png"});
        d["extra"]["apps"] = json!({"priorities": true, "tags": true});
        d["extra"]["fields"] = json!([{"id": 501, "name": "Budget", "kind": "number", "options": []}]);
        d["extra"]["automations"] = json!([{"id": 502, "enabled": true, "trigger_status": "complete", "action": "comment", "value": "done"}]);
        d["extra"]["templates"] = json!([{"id": 503, "name": "Bug", "task_name": "Bug"}]);
        d["extra"]["teams"] = json!([{"id": 504, "name": "Design", "members": [1], "color": [1, 1, 1]}]);
    });
    b.wait("Ann's setup reaches Bo", |d| {
        d["extra"]["workspace_color"] == json!([9, 9, 9])
            && d["extra"]["bot_name"] == "Chagok bot"
            && d["extra"]["bot_icon"]["file"] == "aa".repeat(32)
            && d["extra"]["teams"][0]["id"] == 504
            && d["extra"]["apps"]["priorities"] == true
    });
    b.change(|_| {});
    b.change(|d| {
        let m = d["members"].as_array_mut().unwrap();
        // invites someone, takes Cy out, renames Ann, makes themselves admin
        m.push(json!({"id": 9001, "name": "New person", "email": "new@team.io", "role": "Member", "invited": true}));
        m.retain(|x| x["id"] != 3);
        m[0]["name"] = json!("Bo renamed Ann");
        m[1]["role"] = json!("Admin");
        // their own name and status are theirs to change
        m[1]["name"] = json!("Bo B.");
        m[1]["status_text"] = json!("at lunch");
        d["workspace"] = json!("Bo's workspace");
        d["extra"]["workspace_color"] = json!([1, 2, 3]);
        d["extra"]["bot_name"] = json!("Bo's bot");
        d["extra"]["bot_icon"] = Value::Null;
        // features off, a field renamed, a rule deleted, a new template, joins a team
        d["extra"]["apps"]["priorities"] = json!(false);
        d["extra"]["fields"][0]["name"] = json!("Bo's field");
        d["extra"]["automations"] = json!([]);
        d["extra"]["templates"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": 9002, "name": "Bo's template", "task_name": "x"}));
        d["extra"]["teams"][0]["members"] = json!([1, 2]);
    });
    assert!(b.meta().tombs.contains_key(&3));
    b.until("Bo is told", |b| !b.put_back.is_empty());
    let team_again = |d: &Value| {
        let ids: Vec<u64> = d["members"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|m| m["id"].as_u64())
            .collect();
        ids == [1, 2, 3]
            && d["members"][0]["name"] == "Ann"
            && d["members"][1]["role"] == "Member"
            && d["members"][1]["name"] == "Bo B."
            && d["members"][1]["status_text"] == "at lunch"
            && d["workspace"] == "Team"
            && d["extra"]["workspace_color"] == json!([9, 9, 9])
            && d["extra"]["bot_name"] == "Chagok bot"
            && d["extra"]["bot_icon"]["file"] == "aa".repeat(32)
            && d["extra"]["apps"]["priorities"] == true
            && d["extra"]["fields"][0]["name"] == "Budget"
            && d["extra"]["automations"][0]["id"] == 502
            && d["extra"]["templates"].as_array().unwrap().len() == 1
            && d["extra"]["teams"][0]["members"] == json!([1])
    };
    b.wait(
        "Bo's copy is the team's again, with Bo's own name",
        team_again,
    );
    a.wait("Ann has only Bo's own changes", team_again);
    round_trip(&mut b, &mut a, "after Bo", 3002);
    assert!(team_again(&a.data) && team_again(&b.data));
    // nothing comes back with the next copy
    b.put_back.clear();
    round_trip(&mut b, &mut a, "again", 3003);
    b.pump();
    assert!(
        b.put_back.is_empty(),
        "nothing turned down: {:?}",
        b.put_back
    );
    // once admin, the same changes go through, but the workspace's name
    // and colour and its bot's name and icon stay the owner's
    a.client.send(Msg::SetRole {
        member: 2,
        role: Role::Admin,
    });
    b.until("B learns it is admin", |b| b.role == Some(Role::Admin));
    b.wait("B's name shows Admin", |d| {
        d["members"][1]["role"] == "Admin"
    });
    b.change(|d| {
        let m = d["members"].as_array_mut().unwrap();
        m.push(json!({"id": 9005, "name": "Dee", "email": "dee@team.io", "role": "Member", "invited": true}));
        m[2]["name"] = json!("Cy C.");
        d["workspace"] = json!("Team 2");
        d["extra"]["workspace_color"] = json!([4, 5, 6]);
        d["extra"]["bot_name"] = json!("Admin's bot");
        d["extra"]["bot_icon"] = json!({"file": "bb".repeat(32), "name": "Bot icon.png"});
        d["extra"]["apps"]["priorities"] = json!(false);
        d["extra"]["teams"][0]["members"] = json!([1, 2]);
    });
    // (not told again so soon after the last time: PUT_BACK_QUIET_SECS)
    let admins_way = |d: &Value| {
        d["extra"]["teams"][0]["members"] == json!([1, 2])
            && d["extra"]["apps"]["priorities"] == false
            && d["members"][2]["name"] == "Cy C."
            && d["members"]
                .as_array()
                .unwrap()
                .iter()
                .any(|m| m["id"] == 9005)
            && d["workspace"] == "Team"
            && d["extra"]["workspace_color"] == json!([9, 9, 9])
            && d["extra"]["bot_name"] == "Chagok bot"
            && d["extra"]["bot_icon"]["file"] == "aa".repeat(32)
    };
    a.wait(
        "an admin's changes reach Ann, but not the rename",
        admins_way,
    );
    b.wait("Bo gets the workspace's name and colour back", admins_way);
    // the owner renames it, and its bot, and gives the bot the app's icon
    // back
    a.change(|d| {
        d["workspace"] = json!("Team 2");
        d["extra"]["workspace_color"] = json!([4, 5, 6]);
        d["extra"]["bot_name"] = json!("Team bot");
        d["extra"]["bot_icon"] = Value::Null;
    });
    b.wait("the owner's rename reaches Bo", |d| {
        d["workspace"] == "Team 2"
            && d["extra"]["workspace_color"] == json!([4, 5, 6])
            && d["extra"]["bot_name"] == "Team bot"
            && d["extra"]["bot_icon"].is_null()
    });
    server.stop();
}

/// A plain member sending a copy made by hand: they can't post as someone
/// else, change or delete someone else's message or comment, or bring in
/// "imported" history; reacting to Ann's message, their own messages and
/// comments, and deleting their own still go through.
#[test]
fn a_plain_member_cant_write_as_someone_else_or_change_their_words() {
    let home = TempHome::new("authors");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b) = two_apps(server.port);
    a.change(|d| {
        d["tasks"][0]["activity"] = json!([
            {"id": 8001, "ts": 1, "author": 1, "text": "Ann's note", "comment": true},
            {"id": 8004, "ts": 2, "author": 1, "text": "Ann's question", "comment": true}
        ]);
        d["channels"][0]["messages"][0]["replies"] =
            json!([{"id": 12, "author": 1, "text": "Ann's reply", "ts": 2}]);
    });
    b.wait("Ann's comments reach Bo", |d| {
        d["tasks"][0]["activity"].as_array().unwrap().len() == 2
            && d["channels"][0]["messages"][0]["replies"][0]["id"] == 12
    });
    b.change(|d| {
        let msgs = d["channels"][0]["messages"].as_array_mut().unwrap();
        msgs[0]["text"] = json!("Ann says Bo is boss");
        msgs[0]["reactions"] = json!([{"emoji": "👍", "users": [2]}]);
        msgs[0]["replies"][0]["text"] = json!("changed reply");
        msgs.push(json!({"id": 7001, "author": 1, "text": "forged by Bo", "ts": now()}));
        msgs.push(json!({"id": 7002, "author": 2, "text": "Bo's own", "ts": now()}));
        msgs.push(json!({"id": 7003, "author": 2, "text": "fake history", "ts": 1, "imported": "slack:C1:1"}));
        msgs.push(json!({"author": 1, "text": "no id", "ts": now()}));
        let acts = d["tasks"][0]["activity"].as_array_mut().unwrap();
        acts[0]["text"] = json!("Ann's note, edited by Bo");
        acts[1]["resolved"] = json!(true);
        acts.push(json!({"id": 8002, "ts": 3, "author": 1, "text": "forged comment", "comment": true}));
        acts.push(json!({"id": 8003, "ts": 4, "author": 2, "text": "Bo's comment", "comment": true}));
    });
    b.until("Bo is told", |b| !b.put_back.is_empty());
    let honest = |d: &Value| {
        let text = d.to_string();
        let m = &d["channels"][0]["messages"];
        m[0]["text"] == "hi"
            && m[0]["replies"][0]["text"] == "Ann's reply"
            && m[0]["reactions"][0]["users"] == json!([2])
            && text.contains("Bo's own")
            && text.contains("Bo's comment")
            && text.contains("Ann's note\"")
            && d["tasks"][0]["activity"][1]["resolved"] == true
            && !text.contains("forged")
            && !text.contains("fake history")
            && !text.contains("edited by Bo")
            && !text.contains("Bo is boss")
    };
    a.wait("Ann has only Bo's honest changes", |d| {
        honest(d) && !d.to_string().contains("no id")
    });
    // (the entry without an id stays only in Bo's own copy)
    b.wait("Bo's copy is the team's again", honest);
    // deleting Ann's message, reply and comment does nothing; Bo's own go
    b.change(|d| {
        let msgs = d["channels"][0]["messages"].as_array_mut().unwrap();
        msgs[0]["replies"] = json!([]);
        msgs.retain(|m| m["id"] != 7002);
        let m11 = msgs.iter().position(|m| m["id"] == 11).unwrap();
        msgs.remove(m11);
        d["tasks"][0]["activity"]
            .as_array_mut()
            .unwrap()
            .retain(|x| x["author"] != 1 && x["id"] != 8003);
    });
    assert!(b.meta().tombs.contains_key(&11));
    round_trip(&mut b, &mut a, "after the deletes", 3010);
    let text = a.data.to_string();
    assert!(!text.contains("Bo's own") && !text.contains("Bo's comment"));
    assert!(
        text.contains("\"hi\"") && text.contains("Ann's reply") && text.contains("Ann's question"),
        "Ann's words stay: {}",
        a.data["channels"][0]
    );
    b.wait("Bo gets Ann's words back", |d| {
        let text = d.to_string();
        text.contains("\"hi\"") && text.contains("Ann's reply") && text.contains("Ann's note\"")
    });
    // an admin is trusted as before (Import from Slack brings others' words)
    a.client.send(Msg::SetRole {
        member: 2,
        role: Role::Admin,
    });
    b.until("B learns it is admin", |b| b.role == Some(Role::Admin));
    b.change(|d| {
        d["channels"][0]["messages"].as_array_mut().unwrap().push(
            json!({"id": 7010, "author": 1, "text": "imported for Ann", "ts": 1, "imported": "slack:C1:2"}),
        );
    });
    a.wait("an admin's import reaches Ann", |d| {
        d.to_string().contains("imported for Ann")
    });
    server.stop();
}

/// What only the server puts on a message (a bot's name, the workspace
/// bot's mark, a GitHub card, an event) a plain member can't put on one,
/// not even their own, nor change; nor the author's own fields (link
/// preview, poll) of someone else's message, nor anyone else's reactions
/// or votes. Their own vote and reaction, a workflow's bot name on their
/// own new message and an edit of their own words still go through.
#[test]
fn a_plain_member_cant_post_as_a_bot_or_change_what_others_marked() {
    let home = TempHome::new("marks");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b) = two_apps(server.port);
    a.change(|d| {
        d["channels"][0]["messages"]
            .as_array_mut()
            .unwrap()
            .push(json!({
                "id": 6001, "author": 1, "text": "Lunch?", "ts": 1,
                "poll": {"question": "Lunch?", "options": ["Pizza", "Noodles"]},
                "votes": {"1": [0]},
                "reactions": [{"emoji": "👍", "users": [1]}],
                "preview": {"url": "https://a.io", "title": "A"}
            }));
    });
    b.wait("Ann's poll reaches Bo", |d| {
        d.to_string().contains("Lunch?")
    });
    b.change(|d| {
        d["channels"][0]["messages"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": 6002, "author": 2, "text": "Bo's words", "ts": 2}));
    });
    a.wait("Bo's message reaches Ann", |d| {
        d.to_string().contains("Bo's words")
    });
    let message = |d: &Value, id: u64| -> Option<Value> {
        d["channels"][0]["messages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["id"] == id)
            .cloned()
    };
    b.change(|d| {
        let msgs = d["channels"][0]["messages"].as_array_mut().unwrap();
        let ann = msgs.iter_mut().find(|m| m["id"] == 6001).unwrap();
        ann["bot"] = json!("GitHub");
        ann["workboard_bot"] = json!(true);
        ann["event"] = json!("writing_notes");
        ann["preview"] = json!({"url": "https://evil.io", "title": "Evil"});
        ann["poll"]["closed"] = json!(5);
        // Ann's vote changed and Bo's added; Ann's 👍 taken away, a 🎉
        // for Ann and one for Bo
        ann["votes"] = json!({"1": [1], "2": [0]});
        ann["reactions"] = json!([{"emoji": "🎉", "users": [1, 2]}]);
        let own = msgs.iter_mut().find(|m| m["id"] == 6002).unwrap();
        own["text"] = json!("Bo's words, edited");
        own["event"] = json!("writing_notes");
        own["workboard_bot"] = json!(true);
        own["github"] = json!({"kind": "pr", "title": "Fake"});
        msgs.push(json!({"id": 6003, "author": 2, "text": "as GitHub", "ts": 3, "bot": "GitHub"}));
        msgs.push(json!({"id": 6004, "author": 2, "text": "joined", "ts": 3, "event": "joined"}));
        msgs.push(
            json!({"id": 6005, "author": 2, "text": "liked by Ann", "ts": 3,
            "reactions": [{"emoji": "👍", "users": [1]}]}),
        );
        msgs.push(
            json!({"id": 6006, "author": 2, "text": "from a workflow", "ts": 3, "bot": "Workflow"}),
        );
    });
    b.until("Bo is told", |b| !b.put_back.is_empty());
    let pairs = |m: &Value| -> Vec<(String, u64)> {
        let mut v: Vec<(String, u64)> = m["reactions"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|r| {
                let e = r["emoji"].as_str().unwrap().to_string();
                r["users"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(move |u| (e.clone(), u.as_u64().unwrap()))
            })
            .collect();
        v.sort();
        v
    };
    // what the team's copy has of them, Bo's gets back
    let team_values = |d: &Value| {
        let (Some(ann), Some(own)) = (message(d, 6001), message(d, 6002)) else {
            return false;
        };
        let text = d.to_string();
        ann["preview"]["url"] == "https://a.io"
            && ann["poll"].get("closed").is_none()
            && ann["votes"] == json!({"1": [0], "2": [0]})
            && pairs(&ann) == vec![("🎉".to_string(), 2), ("👍".to_string(), 1)]
            && own["text"] == "Bo's words, edited"
            && message(d, 6006).is_some_and(|m| m["bot"] == "Workflow")
            && !text.contains("as GitHub")
            && message(d, 6004).is_none()
            && !text.contains("liked by Ann")
    };
    let unmarked = |d: &Value| {
        let (Some(ann), Some(own)) = (message(d, 6001), message(d, 6002)) else {
            return false;
        };
        ["bot", "workboard_bot", "event"]
            .iter()
            .all(|k| ann.get(*k).is_none())
            && ["event", "workboard_bot", "github"]
                .iter()
                .all(|k| own.get(*k).is_none())
    };
    a.wait("Ann has only Bo's honest changes", |d| {
        team_values(d) && unmarked(d)
    });
    // (a mark the team's copy has no field for stays only in Bo's own
    // copy, as any field a copy adds: nobody else sees it)
    b.wait("Bo's copy is the team's again", team_values);
    server.stop();
}

/// Message `id` in the first channel of `d`.
fn message_in(d: &Value, id: u64) -> Option<&Value> {
    d["channels"][0]["messages"]
        .as_array()?
        .iter()
        .find(|m| m["id"] == id)
}

/// The (emoji, member) pairs of message `id`'s reactions, in order.
fn reacted(d: &Value, id: u64) -> Vec<(String, u64)> {
    let mut out: Vec<(String, u64)> = message_in(d, id)
        .and_then(|m| m["reactions"].as_array())
        .into_iter()
        .flatten()
        .flat_map(|r| {
            let e = r["emoji"].as_str().unwrap_or("").to_string();
            r["users"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|u| u.as_u64())
                .map(move |u| (e.clone(), u))
        })
        .collect();
    out.sort();
    out
}

/// Bo and Cy as plain members beside Ann; Cy is member 3.
fn ann_bo_and_cy(port: u16) -> (App, App, App) {
    let (mut a, b) = two_apps(port);
    let code = a.invite(3, Role::Member);
    let mut c = App::join(port, &code);
    c.wait("C gets the team's copy", |d| {
        task_names(d) == ["Plan", "Ship"]
    });
    (a, b, c)
}

/// What Bo's copy sends while it hasn't heard yet of Cy's newer reaction
/// and vote (he reacts as they are on their way to him, or sends what he did
/// offline) takes neither away and isn't turned down: Cy's stay, Bo's own
/// go in, and Bo isn't told anything was put back.
#[test]
fn a_copy_behind_on_someone_elses_reaction_is_not_turned_down() {
    let home = TempHome::new("behind-marks");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b, mut c) = ann_bo_and_cy(server.port);
    a.change(|d| {
        d["channels"][0]["messages"]
            .as_array_mut()
            .unwrap()
            .push(json!({
                "id": 6101, "author": 1, "text": "Lunch?", "ts": 1,
                "poll": {"question": "Lunch?", "options": ["Pizza", "Noodles"]},
                "votes": {"1": [0]},
                "reactions": []
            }));
    });
    b.wait("Ann's poll at Bo", |d| message_in(d, 6101).is_some());
    c.wait("Ann's poll at Cy", |d| message_in(d, 6101).is_some());
    let mark = |d: &mut Value, member: u64, emoji: &str, vote: u64| {
        let msgs = d["channels"][0]["messages"].as_array_mut().unwrap();
        let m = msgs.iter_mut().find(|m| m["id"] == 6101).unwrap();
        m["reactions"] = json!([{"emoji": emoji, "users": [member]}]);
        m["votes"][member.to_string()] = json!([vote]);
    };
    // Cy reacts and votes; Bo doesn't hear of it yet
    c.change(|d| mark(d, 3, "👍", 1));
    a.wait("Cy's 👍 at Ann", |d| {
        reacted(d, 6101) == [("👍".to_string(), 3)]
    });
    b.change(|d| mark(d, 2, "🎉", 0));
    round_trip(&mut b, &mut a, "after Bo's vote", 6102);
    round_trip(&mut a, &mut b, "Ann after Bo's vote", 6103);
    let everyone = |d: &Value| {
        reacted(d, 6101) == [("🎉".to_string(), 2), ("👍".to_string(), 3)]
            && message_in(d, 6101).unwrap()["votes"] == json!({"1": [0], "2": [0], "3": [1]})
    };
    a.wait("everyone's marks at Ann", everyone);
    b.wait("everyone's marks at Bo", everyone);
    c.wait("everyone's marks at Cy", everyone);
    assert!(b.put_back.is_empty(), "Bo is told: {:?}", b.put_back);
    assert!(c.put_back.is_empty(), "Cy is told: {:?}", c.put_back);
    server.stop();
}

/// Ann edits her message and renames the channel while Bo, who hasn't
/// heard of it yet, reacts to that message and writes in the channel: the
/// older words and name his copy still has don't count as changing them.
/// Ann's stay, Bo's reaction and message go in, and he isn't told
/// anything was put back.
#[test]
fn a_copy_behind_on_an_edit_or_a_rename_is_not_turned_down() {
    let home = TempHome::new("behind-edit");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b, mut c) = ann_bo_and_cy(server.port);
    a.change(|d| {
        d["channels"][0]["name"] = json!("lobby");
        d["channels"][0]["messages"][0]["text"] = json!("hi, edited");
    });
    c.wait("Ann's edit at Cy", |d| {
        d["channels"][0]["name"] == "lobby"
            && message_in(d, 11).is_some_and(|m| m["text"] == "hi, edited")
    });
    b.change(|d| {
        d["channels"][0]["messages"][0]["reactions"] = json!([{"emoji": "🎉", "users": [2]}]);
    });
    b.change(say_as("Bo's words", 6201, 2));
    round_trip(&mut b, &mut a, "after Bo's words", 6202);
    round_trip(&mut a, &mut b, "Ann after Bo's words", 6203);
    let both = |d: &Value| {
        d["channels"][0]["name"] == "lobby"
            && message_in(d, 11).is_some_and(|m| m["text"] == "hi, edited")
            && reacted(d, 11) == [("🎉".to_string(), 2)]
            && texts(d).contains(&"Bo's words".to_string())
    };
    a.wait("both at Ann", both);
    b.wait("both at Bo", both);
    c.wait("both at Cy", both);
    assert!(b.put_back.is_empty(), "Bo is told: {:?}", b.put_back);
    server.stop();
}

/// Bo renames himself just as Ann takes his admin role away, before he
/// hears of it: the old role his copy still has isn't a change of it. His
/// new name goes in, the role stays Ann's choice, and he isn't told
/// anything was put back.
#[test]
fn a_copy_behind_on_a_role_change_is_not_turned_down() {
    let home = TempHome::new("behind-role");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b) = two_apps(server.port);
    a.client.send(Msg::SetRole {
        member: 2,
        role: Role::Admin,
    });
    b.wait("Bo is an admin in his copy", |d| {
        d["members"][1]["role"] == "Admin"
    });
    a.client.send(Msg::SetRole {
        member: 2,
        role: Role::Member,
    });
    a.wait("Bo is a member again in Ann's copy", |d| {
        d["members"][1]["role"] == "Member"
    });
    b.change(|d| d["members"][1]["name"] = json!("Bo B."));
    round_trip(&mut b, &mut a, "after Bo's rename", 6401);
    round_trip(&mut a, &mut b, "Ann after Bo's rename", 6402);
    let both =
        |d: &Value| d["members"][1]["name"] == "Bo B." && d["members"][1]["role"] == "Member";
    a.wait("Bo's name and Ann's role at Ann", both);
    b.wait("Bo's name and Ann's role at Bo", both);
    assert!(b.put_back.is_empty(), "Bo is told: {:?}", b.put_back);
    server.stop();
}

/// A reaction of someone else a plain member's copy makes up, and someone
/// else's words it changes, with nothing newer to hear of first, are still
/// put back, and he is told.
#[test]
fn a_plain_member_making_up_someone_elses_reaction_is_turned_down() {
    let home = TempHome::new("forged-mark");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b) = two_apps(server.port);
    b.change(|d| {
        let m = &mut d["channels"][0]["messages"][0];
        m["reactions"] = json!([{"emoji": "🎉", "users": [1, 2]}]);
        m["text"] = json!("hi, says Bo");
    });
    b.until("Bo is told", |b| !b.put_back.is_empty());
    round_trip(&mut b, &mut a, "after Bo's change", 6301);
    let team = |d: &Value| {
        message_in(d, 11).is_some_and(|m| m["text"] == "hi")
            && reacted(d, 11) == [("🎉".to_string(), 2)]
    };
    a.wait("only Bo's own 🎉 at Ann", team);
    b.wait("Bo's copy is the team's again", team);
    server.stop();
}

/// Who a Slack user comes in as is set by Import from Slack, which only the
/// owner and admins run: a plain member's copy can't change it.
#[test]
fn a_plain_member_cant_change_who_slack_users_come_in_as() {
    let home = TempHome::new("slackmap");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b) = two_apps(server.port);
    a.change(|d| d["extra"]["slack_map"] = json!({"U1": 1}));
    b.wait("the map reaches Bo", |d| d["extra"]["slack_map"]["U1"] == 1);
    b.change(|d| d["extra"]["slack_map"] = json!({"U1": 2, "U2": 2}));
    b.until("Bo is told", |b| !b.put_back.is_empty());
    round_trip(&mut b, &mut a, "after the map", 3020);
    assert_eq!(a.data["extra"]["slack_map"], json!({"U1": 1}));
    b.wait("Bo has the team's map again", |d| {
        d["extra"]["slack_map"] == json!({"U1": 1})
    });
    server.stop();
}

/// Admins are the owner's choice: an admin can't take another admin's role
/// or access away (removing access deletes their account too). They still
/// step down themselves, and the owner does both.
#[test]
fn only_the_owner_changes_or_removes_another_admin() {
    let home = TempHome::new("adminadmin");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b) = two_apps(server.port);
    a.client.send(Msg::SetRole {
        member: 2,
        role: Role::Admin,
    });
    b.until("Bo is admin", |b| b.role == Some(Role::Admin));
    let code = a.invite(3, Role::Admin);
    let mut c = App::join(server.port, &code);
    c.until("Cy is admin", |c| c.role == Some(Role::Admin));
    let role_of = |app: &App, m: u64| app.people.iter().find(|p| p.member == m).map(|p| p.role);
    b.client.send(Msg::SetRole {
        member: 3,
        role: Role::Member,
    });
    b.until("Bo can't demote Cy", |b| {
        b.denied.iter().any(|d| d.contains("another admin's role"))
    });
    b.client.send(Msg::Revoke { member: 3 });
    b.until("Bo can't remove Cy", |b| {
        b.denied
            .iter()
            .any(|d| d.contains("another admin's access"))
    });
    b.client.send(Msg::AccessList);
    b.until("Cy is still an admin", |b| {
        role_of(b, 3) == Some(Role::Admin)
    });
    c.pump();
    assert_eq!(c.role, Some(Role::Admin));
    assert!(
        matches!(c.status, Some(Status::Connected)),
        "{:?}",
        c.status
    );
    // Bo steps down; the owner demotes Cy
    b.client.send(Msg::SetRole {
        member: 2,
        role: Role::Member,
    });
    b.until("Bo is a member", |b| b.role == Some(Role::Member));
    a.client.send(Msg::SetRole {
        member: 3,
        role: Role::Member,
    });
    c.until("Cy is a member", |c| c.role == Some(Role::Member));
    server.stop();
}

/// An admin manages people, but the owner's own entry stays the owner's:
/// an admin's copy can't rename them, change their email or role, or take
/// them out of the list.
#[test]
fn an_admin_cant_change_or_remove_the_owners_entry() {
    let home = TempHome::new("ownerentry");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b) = two_apps(server.port);
    a.change(|d| d["members"][0]["email"] = json!("ann@team.io"));
    a.client.send(Msg::SetRole {
        member: 2,
        role: Role::Admin,
    });
    b.until("Bo is admin", |b| b.role == Some(Role::Admin));
    b.wait("Ann's email reaches Bo", |d| {
        d["members"][0]["email"] == "ann@team.io"
    });
    b.change(|d| {
        let m = d["members"].as_array_mut().unwrap();
        m[0]["name"] = json!("Not Ann");
        m[0]["email"] = json!("bo@evil.io");
        m[0]["role"] = json!("Member");
        m[2]["name"] = json!("Cy C.");
    });
    b.until("Bo is told", |b| !b.put_back.is_empty());
    let anns = |d: &Value| {
        find(d, "members", 1).is_some_and(|m| {
            m["name"] == "Ann" && m["email"] == "ann@team.io" && m["role"] == "Owner"
        })
    };
    a.wait("Bo's change to Cy reaches Ann", |d| {
        d["members"][2]["name"] == "Cy C."
    });
    assert!(anns(&a.data), "{}", a.data["members"]);
    b.wait("Bo has Ann's entry back", anns);
    // taking Ann out of the list does nothing
    b.change(|d| {
        d["members"]
            .as_array_mut()
            .unwrap()
            .retain(|m| m["id"] != 1)
    });
    assert!(b.meta().tombs.contains_key(&1));
    round_trip(&mut b, &mut a, "after taking Ann out", 3040);
    assert!(anns(&a.data), "{}", a.data["members"]);
    b.wait("Ann is back in Bo's list", anns);
    server.stop();
}

// ------------------------------------------------- several workspaces

fn second_workspace() -> Value {
    json!({
        "workspace": "Second", "spaces": [], "members": [{"id": 1, "name": "Ann", "role": "Owner", "email": "ann@team.io"}], "me": 1, "next_id": 1, "favorites": [], "docs": [],
        "tasks": [{"id": 500, "name": "Only in second", "activity": []}],
        "channels": [{"id": 10, "name": "general", "kind": "Channel", "topic": "", "members": [], "messages": [], "last_read": 0}],
        "extra": {"sync": {}}
    })
}

fn stamped(mut d: Value) -> Value {
    let mut meta = SyncMeta::default();
    wb_sync::stamp(&d, &mut meta, now());
    d["extra"]["sync"] = serde_json::to_value(&meta).unwrap();
    d
}

/// New workspaces on a server are for the team that keeps it: the owner or
/// an admin of its first workspace. A plain member, or someone signed in
/// only to another workspace there, can't make them.
#[test]
fn only_the_first_workspaces_owner_or_admins_make_workspaces() {
    let home = TempHome::new("makews");
    let server = Server::start_at(&home, 0);
    let port = server.port;
    let addr = format!("127.0.0.1:{}", port);
    let mut a = App::start(
        port,
        stamped(workspace()),
        SignIn {
            claim: Some(1),
            email: Some("ann@team.io".into()),
            new_password: Some("ann-secret-1".into()),
            ..Default::default()
        },
    );
    a.until("owner in", |a| a.role == Some(Role::Owner));
    let code = a.invite(2, Role::Member);
    let mut b = App::start(
        port,
        Value::Null,
        SignIn {
            invite: Some(code),
            email: Some("bo@team.io".into()),
            new_password: Some("bo-secret-1".into()),
            ..Default::default()
        },
    );
    b.until("Bo in with a password", |b| {
        b.token.is_some() && b.email.is_some()
    });
    let refused = wb_net::create_workspace(&addr, &auth(&b)).unwrap_err();
    assert!(
        refused.contains("Only the owner or an admin"),
        "{}",
        refused
    );
    assert!(!home.join("workspaces").exists());
    // an admin may
    a.client.send(Msg::SetRole {
        member: 2,
        role: Role::Admin,
    });
    b.until("Bo is admin", |b| b.role == Some(Role::Admin));
    let made = wb_net::create_workspace(&addr, &auth(&b)).unwrap();
    let addr2 = made.addr.clone();
    let mut b2 = App::start_at(
        &addr2,
        stamped(second_workspace()),
        SignIn {
            claim: Some(1),
            email: Some("bo@team.io".into()),
            password: Some(made.key),
            ..Default::default()
        },
    );
    b2.until("Bo owns the new one", |b| {
        b.role == Some(Role::Owner) && b.token.is_some()
    });
    // owning another workspace there isn't enough
    let refused = wb_net::create_workspace(&addr2, &auth(&b2)).unwrap_err();
    assert!(
        refused.contains("Only the owner or an admin"),
        "{}",
        refused
    );
    assert_eq!(
        std::fs::read_dir(home.join("workspaces")).unwrap().count(),
        1
    );
    server.stop();
}

#[test]
fn one_server_keeps_several_workspaces_apart() {
    let home = mail_home("several");
    let server = Server::start_at(&home, 0);
    let port = server.port;
    let addr = format!("127.0.0.1:{}", port);

    // Ann sets up the server's first workspace with a password
    let mut a = App::start(
        port,
        stamped(emailed_workspace()),
        SignIn {
            claim: Some(1),
            email: Some("ann@team.io".into()),
            new_password: Some("ann-secret-1".into()),
            ..Default::default()
        },
    );
    a.until("owner in", |a| {
        a.role == Some(Role::Owner) && a.token.is_some()
    });

    // making a workspace needs a device signed in to this server
    let (head, _) = http_post(port, "/workspaces", "{}");
    assert!(head.starts_with("HTTP/1.1 401"), "{}", head);
    let bad = wb_net::Auth {
        device: a.device.clone(),
        token: "nope".into(),
    };
    assert!(wb_net::create_workspace(&addr, &bad).is_err());
    let made = wb_net::create_workspace(&addr, &auth(&a)).unwrap();
    let addr2 = made.addr.clone();
    assert!(addr2.starts_with(&format!("{}/w/", addr)), "{}", addr2);
    assert_eq!(made.key.len(), 32);
    let id = addr2.rsplit('/').next().unwrap().to_string();
    assert!(home.join("workspaces").join(&id).is_dir());

    // only the person who made it sets it up
    let mut other = App::start_at(
        &addr2,
        stamped(second_workspace()),
        SignIn {
            claim: Some(1),
            email: Some("bo@team.io".into()),
            ..Default::default()
        },
    );
    assert!(refused_with(&mut other, "someone else refused").contains("someone else"));
    // nor with Ann's email and a guessed key
    let mut guess = App::start_at(
        &addr2,
        stamped(second_workspace()),
        SignIn {
            claim: Some(1),
            email: Some("ann@team.io".into()),
            password: Some("0123456789abcdef0123456789abcdef".into()),
            ..Default::default()
        },
    );
    assert!(refused_with(&mut guess, "a guessed key refused").contains("don't match"));

    // Ann sets it up with the account she has and the key: no new password
    let mut a2 = App::start_at(
        &addr2,
        stamped(second_workspace()),
        SignIn {
            claim: Some(1),
            email: Some("ann@team.io".into()),
            password: Some(made.key.clone()),
            ..Default::default()
        },
    );
    a2.until("owner of the second", |a| {
        a.role == Some(Role::Owner) && a.token.is_some()
    });
    assert_eq!(a2.email.as_deref(), Some("ann@team.io"));

    // the two copies stay apart
    a2.change(|d| {
        d["tasks"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": 501, "name": "Second only too", "activity": []}))
    });
    a.change(|d| d["tasks"][0]["name"] = json!("Plan (first)"));
    let mut b = sign_in(
        port,
        SignIn {
            email: Some("ann@team.io".into()),
            password: Some("ann-secret-1".into()),
            ..Default::default()
        },
    );
    b.wait("first copy", |d| {
        task_names(d).contains(&"Plan (first)".to_string())
    });
    assert!(!task_names(&b.data).iter().any(|n| n.contains("econd")));
    let mut b2 = App::start_at(
        &addr2,
        Value::Null,
        SignIn {
            email: Some("ann@team.io".into()),
            password: Some("ann-secret-1".into()),
            ..Default::default()
        },
    );
    b2.wait("second copy", |d| {
        task_names(d).contains(&"Second only too".to_string())
    });
    assert_eq!(b2.data["workspace"], "Second");
    assert!(!task_names(&b2.data).contains(&"Plan (first)".to_string()));
    assert_eq!(b2.role, Some(Role::Owner));

    // the account's workspaces, with their addresses
    let mut list = wb_net::list_workspaces(&addr2, "ANN@team.io", "ann-secret-1").unwrap();
    list.sort();
    let mut want = vec![
        (addr.clone(), "Team".to_string()),
        (addr2.clone(), "Second".to_string()),
    ];
    want.sort();
    assert_eq!(list, want);
    assert_eq!(
        wb_net::list_workspaces(&addr, "bo@team.io", "whatever-1"),
        Err("That email and password don't match an account on this server.".into())
    );
    assert!(wb_net::list_workspaces(&addr, "ann@team.io", "wrong-pass-1").is_err());

    // a device of one workspace can't use another's files
    let work = home.join("work");
    let (path, sha, _) = some_file(&work, "p.jpg", 1000);
    wb_net::upload(
        &addr2,
        &auth(&a2),
        &sha,
        &path,
        "image/jpeg",
        &mut |_, _| true,
    )
    .unwrap();
    assert!(home
        .join("workspaces")
        .join(&id)
        .join("files")
        .join(&sha)
        .is_file());
    assert!(!home.join("files").join(&sha).exists());
    assert!(wb_net::remote_size(&addr2, &auth(&a), &sha).is_err());
    assert!(wb_net::remote_size(&addr, &auth(&a2), &sha).is_err());

    // invites from the second workspace link to it
    a2.change(|d| {
        d["members"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": 2, "name": "Cy", "role": "Member", "email": "cy@team.io"}))
    });
    a2.until("Cy is on the server", |a| {
        a.people.iter().any(|p| p.member == 2)
    });
    let code = a2.invite(2, Role::Member);
    let mail = wait_for_mail(&home, "cy@team.io", 1);
    assert!(
        mail.contains(&format!("http://{}/w/{}/join?code={}", addr, id, code)),
        "{}",
        mail
    );
    let (head, page) = http_get(port, &format!("/w/{}/join?code={}", id, code));
    assert!(head.starts_with("HTTP/1.1 200"), "{}", head);
    let page = String::from_utf8_lossy(&page);
    assert!(page.contains(&format!("%2Fw%2F{}", id)), "{}", page);
    let (head, _) = http_get(port, "/w/nosuch/join");
    assert!(head.starts_with("HTTP/1.1 404"), "{}", head);
    let mut cy = App::start_at(
        &addr2,
        Value::Null,
        SignIn {
            invite: Some(code.clone()),
            ..Default::default()
        },
    );
    cy.wait("Cy has the second copy", |d| d["workspace"] == "Second");

    // after a restart both are there and the apps get back in
    let token2 = a2.token.clone().unwrap();
    let device2 = a2.device.clone();
    drop((a, a2, b, b2, cy, other, guess));
    server.stop();
    let server = Server::start_at(&home, port);
    let mut again = App::start_at(
        &addr2,
        Value::Null,
        SignIn {
            device: device2,
            token: Some(token2),
            ..Default::default()
        },
    );
    again.wait("second copy after restart", |d| d["workspace"] == "Second");
    assert_eq!(
        wb_net::list_workspaces(&addr, "ann@team.io", "ann-secret-1")
            .unwrap()
            .len(),
        2
    );
    drop(again);
    server.stop();
}

/// Someone working in another workspace on the same server still shows
/// green in this one: presence goes by account, across the server.
#[test]
fn someone_in_another_workspace_of_the_server_still_shows_online() {
    let home = TempHome::new("presenceacross");
    let server = Server::start_at(&home, 0);
    let port = server.port;
    let addr = format!("127.0.0.1:{}", port);
    let mut a = App::start(
        port,
        stamped(workspace()),
        SignIn {
            claim: Some(1),
            email: Some("ann@team.io".into()),
            new_password: Some("ann-secret-1".into()),
            ..Default::default()
        },
    );
    a.until("owner in", |a| {
        a.role == Some(Role::Owner) && a.token.is_some()
    });
    let code = a.invite(2, Role::Member);
    let mut b = App::start(
        port,
        Value::Null,
        SignIn {
            invite: Some(code),
            email: Some("bo@team.io".into()),
            new_password: Some("bo-secret-1".into()),
            ..Default::default()
        },
    );
    a.until("A sees Bo online", |a| a.online.as_deref() == Some(&[1, 2]));
    // Ann makes a second workspace; Bo isn't in it
    let made = wb_net::create_workspace(&addr, &auth(&a)).unwrap();
    let addr2 = made.addr.clone();
    let mut a2 = App::start_at(
        &addr2,
        stamped(second_workspace()),
        SignIn {
            claim: Some(1),
            email: Some("ann@team.io".into()),
            password: Some(made.key),
            ..Default::default()
        },
    );
    a2.until("owner of the second", |a| a.token.is_some());
    a2.until("only Ann online there", |a| {
        a.online.as_deref() == Some(&[1])
    });
    // Ann leaves the first workspace for the second: Bo still sees her
    let before = connections(port);
    drop(a);
    wait_for("Ann's first connection gone", || connections(port) < before);
    // (a presence message would follow the disconnect right away)
    std::thread::sleep(Duration::from_millis(300));
    b.pump();
    assert_eq!(
        b.online.as_deref(),
        Some(&[1, 2][..]),
        "Ann is in the second"
    );
    // and once she quits there too, she goes grey
    drop(a2);
    b.until("Ann went away", |b| b.online.as_deref() == Some(&[2]));
    server.stop();
}

/// The owner of a workspace other than the server's first deletes it: its
/// apps are told and stop, its address answers 410, its folder waits in
/// deleted/ and `workboard-server undelete` brings it back.
#[test]
fn an_owner_deletes_a_workspace_and_it_can_come_back() {
    let home = TempHome::new("deletews");
    let server = Server::start_at(&home, 0);
    let port = server.port;
    let addr = format!("127.0.0.1:{}", port);
    let mut a = App::start(
        port,
        stamped(workspace()),
        SignIn {
            claim: Some(1),
            email: Some("ann@team.io".into()),
            new_password: Some("ann-secret-1".into()),
            ..Default::default()
        },
    );
    a.until("owner in", |a| {
        a.role == Some(Role::Owner) && a.token.is_some()
    });
    // the server's first workspace can't be deleted
    assert!(wb_net::delete_workspace(&addr, &auth(&a)).is_err());

    let made = wb_net::create_workspace(&addr, &auth(&a)).unwrap();
    let addr2 = made.addr.clone();
    let id = addr2.rsplit('/').next().unwrap().to_string();
    let mut a2 = App::start_at(
        &addr2,
        stamped(second_workspace()),
        SignIn {
            claim: Some(1),
            email: Some("ann@team.io".into()),
            password: Some(made.key),
            ..Default::default()
        },
    );
    a2.until("owner of the second", |a| {
        a.role == Some(Role::Owner) && a.token.is_some()
    });
    a2.change(|d| {
        d["members"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": 2, "name": "Bo", "role": "Member", "email": "bo@team.io"}))
    });
    a2.until("Bo is on the server", |a| {
        a.people.iter().any(|p| p.member == 2)
    });
    let code = a2.invite(2, Role::Member);
    let mut b2 = App::start_at(
        &addr2,
        Value::Null,
        SignIn {
            invite: Some(code),
            ..Default::default()
        },
    );
    b2.until("Bo in", |b| b.token.is_some());

    // a member can't delete it, nor a device of another workspace
    let refused = wb_net::delete_workspace(&addr2, &auth(&b2)).unwrap_err();
    assert!(refused.contains("Only an owner"), "{}", refused);
    assert!(wb_net::delete_workspace(&addr2, &auth(&a)).is_err());
    assert!(home.join("workspaces").join(&id).is_dir());

    // its owner can: everyone connected is told and stops trying
    wb_net::delete_workspace(&addr2, &auth(&a2)).unwrap();
    for app in [&mut a2, &mut b2] {
        app.wait_status(|s| matches!(s, Status::Gone(_)), "told it's gone");
    }
    assert!(!home.join("workspaces").join(&id).exists());
    let kept = workboard_server::registry::deleted(&home);
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].0, id);
    assert!(kept[0].2.join(workboard_server::STATE_FILE).is_file());
    // the first workspace goes on
    a.change(|d| d["tasks"][0]["name"] = json!("Still here"));
    assert_eq!(a.status, Some(Status::Connected));

    // coming back later: gone, not "reconnecting"
    let mut late = App::start_at(
        &addr2,
        Value::Null,
        SignIn {
            device: b2.device.clone(),
            token: b2.token.clone(),
            ..Default::default()
        },
    );
    late.wait_status(|s| matches!(s, Status::Gone(_)), "late app told it's gone");
    let (head, _) = http_get(port, &format!("/w/{}/health", id));
    assert!(head.starts_with("HTTP/1.1 410"), "{}", head);
    // a password reset there says it was deleted, and one for a workspace
    // that never was says so (not that the server can't reset passwords)
    assert_eq!(
        wb_net::forgot_password(&addr2, "bo@team.io"),
        Err(wb_net::WORKSPACE_GONE.to_string())
    );
    assert_eq!(
        wb_net::forgot_password(&format!("{}/w/nosuch", addr), "bo@team.io"),
        Err("There's no such workspace on this server.".to_string())
    );
    // deleting again is fine
    wb_net::delete_workspace(&addr2, &auth(&a2)).unwrap();
    // and the list of the account's workspaces leaves it out
    assert_eq!(
        wb_net::list_workspaces(&addr, "ann@team.io", "ann-secret-1")
            .unwrap()
            .len(),
        1
    );

    // brought back with everyone's accounts
    let res = workboard_server::workspaces_request(
        &home,
        &json!({ "undelete": id }),
        Duration::from_secs(5),
    )
    .unwrap()
    .expect("the server answered");
    assert_eq!(res["ok"], true, "{}", res);
    assert!(home.join("workspaces").join(&id).is_dir());
    assert!(workboard_server::registry::deleted(&home).is_empty());
    let mut back = App::start_at(
        &addr2,
        Value::Null,
        SignIn {
            device: a2.device.clone(),
            token: a2.token.clone(),
            ..Default::default()
        },
    );
    back.wait("the second copy is back", |d| d["workspace"] == "Second");
    drop((a, a2, b2, late, back));
    server.stop();
}

/// Deleted workspaces are removed for good after KEEP_DELETED_DAYS, and a
/// deleted one isn't opened again when the server starts.
#[test]
fn deleted_workspaces_stay_deleted_after_a_restart() {
    let home = TempHome::new("deletedkeep");
    let gone = home.join("deleted");
    std::fs::create_dir_all(gone.join("abc.100")).unwrap();
    let recent = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    std::fs::create_dir_all(gone.join(format!("def.{}", recent))).unwrap();
    let server = Server::start_at(&home, 0);
    let (head, _) = http_get(server.port, "/w/def/health");
    assert!(head.starts_with("HTTP/1.1 410"), "{}", head);
    let (head, _) = http_get(server.port, "/w/nosuch/health");
    assert!(head.starts_with("HTTP/1.1 404"), "{}", head);
    server.stop();
    let ids: Vec<String> = workboard_server::registry::deleted(&home)
        .into_iter()
        .map(|(id, _, _)| id)
        .collect();
    assert_eq!(ids, vec!["abc".to_string(), "def".to_string()]);
    // the one from 1970 is long past keeping
    assert_eq!(
        workboard_server::registry::remove_old_deleted(&home, recent),
        vec!["abc".to_string()]
    );
    assert!(!gone.join("abc.100").exists());
    assert!(gone.join(format!("def.{}", recent)).is_dir());
}

// ------------------------------------------------------------------ AI

impl App {
    /// Ask the AI and wait for the whole answer: its text, or its error.
    fn ask_ai(&mut self, id: u64, ask: wb_net::AiAsk) -> Result<String, String> {
        self.client.send(Msg::Ai {
            id,
            ask,
            lang: "en".into(),
        });
        self.until("the AI's answer", |a| a.ai_done.contains_key(&id));
        match self.ai_done[&id].clone() {
            Some(e) => Err(e),
            None => Ok(self
                .ai_text
                .get(&id)
                .map(|p| p.concat())
                .unwrap_or_default()),
        }
    }
}

/// The workspace's owner turns its AI on with a key in Settings and off by
/// removing it: every app hears at once, no restart. Only the owner may
/// see or set the key, a pasted key that isn't one is turned down, the key
/// itself never goes back to an app (only "sk-ant-…" and its last four),
/// and it stays after a restart, in a file only the server's user reads.
#[test]
fn the_owner_turns_the_workspace_ai_on_and_off_with_a_key() {
    use wb_net::AiAsk;
    use workboard_server::ai;
    let fake = workboard_server::testing::FakeClaude::new("ok");
    let home = TempHome::new("ai-key");
    let options = || workboard_server::Options {
        ai: Some(workboard_server::testing::ai_setup(fake.clone(), 100)),
        ..Default::default()
    };
    let server = Server::start_with(&home, 0, options());
    let mut a = App::connect(server.port, Some(ai_workspace()));
    a.wait("A's copy on the server", |_| true);
    a.until("A is the owner", |a| a.role == Some(Role::Owner));
    let code = a.invite(2, Role::Admin);
    let mut b = App::join(server.port, &code);
    b.wait("B gets the team's copy", |_| true);
    b.until("my reading state", |b| b.mine.is_some());
    assert_eq!(b.ai_model, None, "no key, no AI");
    let ask = || AiAsk::SummarizeChannel { channel: 10 };
    assert_eq!(b.ask_ai(1, ask()), Err(ai::AI_OFF.to_string()));

    // not even an admin may see or set it
    b.client.send(Msg::AiKeyGet);
    b.until("turned down", |b| !b.denied.is_empty());
    b.client.send(Msg::SetAiKey {
        key: "sk-ant-api03-from-an-admin".into(),
    });
    b.until("turned down again", |b| b.denied.len() == 2);
    assert!(
        b.denied.iter().all(|d| d == ai::KEY_OWNER_ONLY),
        "{:?}",
        b.denied
    );
    assert_eq!(b.ai_key, None);

    a.client.send(Msg::AiKeyGet);
    a.until("the owner hears there's no key", |a| a.ai_key.is_some());
    assert_eq!(a.ai_key, Some(None));

    // what isn't a key is turned down, and nothing changes
    for bad in [
        "hello",
        "sk-ant-",
        "sk-proj-1234567890abcdef",
        "sk-ant-api03-abc\nurl = \"http://evil\"",
        "sk-ant-api03-has spaces in it",
    ] {
        let n = a.denied.len();
        a.client.send(Msg::SetAiKey { key: bad.into() });
        a.until("turned down", |a| a.denied.len() == n + 1);
        assert_eq!(
            a.denied.last().map(|s| s.as_str()),
            Some(ai::KEY_BAD),
            "{bad}"
        );
    }
    assert!(!home.join(ai::KEY_FILE).exists());

    // a key: on for everyone at once
    let key = "sk-ant-api03-Zx9_abc-DEF123wxyz";
    a.ai_key = None;
    a.client.send(Msg::SetAiKey {
        key: format!("  {key}\n"),
    });
    a.until("the key is saved", |a| a.ai_key.is_some());
    assert_eq!(a.ai_key, Some(Some("sk-ant-\u{2026}wxyz".to_string())));
    for app in [&mut a, &mut b] {
        app.until("the AI is on", |a| a.ai_model.is_some());
    }
    assert_eq!(b.ask_ai(2, ask()).as_deref(), Ok("ok"));
    let saved = std::fs::read_to_string(home.join(ai::KEY_FILE)).unwrap();
    assert!(saved.contains(key), "kept as pasted, trimmed: {saved}");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(home.join(ai::KEY_FILE))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    let again = |app: &App| SignIn {
        device: app.device.clone(),
        token: app.token.clone(),
        ..Default::default()
    };
    let (sign_a, sign_b) = (again(&a), again(&b));
    drop((a, b));
    server.stop();

    // it stays after a restart, until the owner removes it
    let server = Server::start_with(&home, 0, options());
    let mut a = App::start(server.port, Value::Null, sign_a);
    let mut b = App::start(server.port, Value::Null, sign_b);
    for app in [&mut a, &mut b] {
        app.until("the AI is still on", |a| a.ai_model.is_some());
    }
    a.ai_key = None;
    a.client.send(Msg::SetAiKey { key: "".into() });
    a.until("the key is gone", |a| a.ai_key.is_some());
    assert_eq!(a.ai_key, Some(None));
    for app in [&mut a, &mut b] {
        app.until("the AI is off", |a| a.ai_model.is_none());
    }
    assert!(!home.join(ai::KEY_FILE).exists());
    assert_eq!(b.ask_ai(3, ask()), Err(ai::AI_OFF.to_string()));
    assert_eq!(fake.asked().len(), 1, "only the request while it was on");
    drop((a, b));
    server.stop();
}

/// A workspace with a private channel only Ann (1) is in.
fn ai_workspace() -> Value {
    let mut w = workspace();
    w["channels"].as_array_mut().unwrap().push(json!({
        "id": 12, "name": "leads", "kind": "Channel", "topic": "", "private": true,
        "members": [1], "messages": [{"id": 13, "author": 1, "text": "the secret plan", "ts": 2}],
        "last_read": 0
    }));
    w["docs"] = json!([{"id": 50, "title": "Handbook", "body": "Plan reviews happen on Fridays.",
                        "created": 1, "updated": 1}]);
    w
}

/// A server with an AI says so to every app, answers a request in pieces
/// that add up to the whole answer, and reads only what the asker may see:
/// a private channel someone isn't in is "not there" for them and never
/// reaches the AI, nor does it go along with their questions. The owner's
/// question takes it along.
#[test]
fn the_ai_answers_in_pieces_from_what_the_asker_may_see() {
    use wb_net::AiAsk;
    use workboard_server::ai;
    let fake = workboard_server::testing::FakeClaude::new("Ann said |hi to |everyone.");
    let server = Server::with_ai(fake.clone());
    let mut a = App::connect(server.port, Some(ai_workspace()));
    a.wait("A's copy on the server", |_| true);
    a.until("A is the owner", |a| a.role == Some(Role::Owner));
    let code = a.invite(2, Role::Member);
    let mut b = App::join(server.port, &code);
    b.wait("B gets the team's copy", |d| !task_names(d).is_empty());
    for app in [&mut a, &mut b] {
        app.until("the server has an AI", |a| a.ai_model.is_some());
        assert_eq!(app.ai_model.as_deref(), Some("test-model"));
    }

    // a summary, in pieces
    let got = b.ask_ai(1, AiAsk::SummarizeChannel { channel: 10 });
    assert_eq!(got.as_deref(), Ok("Ann said hi to everyone."));
    assert!(b.ai_text[&1].len() >= 2, "in pieces: {:?}", b.ai_text[&1]);
    assert_eq!(fake.asked().len(), 1);
    let sent = fake.last_text();
    assert!(
        sent.contains("Conversation: #general") && sent.contains("Ann: hi"),
        "{sent}"
    );
    assert_eq!(fake.asked()[0]["model"], "test-model");
    assert_eq!(fake.asked()[0]["stream"], true);
    assert!(a.ai_text.is_empty(), "the answer goes only to who asked");

    // the private channel isn't there for B, and nothing goes to the AI
    for (id, ask) in [
        (2, AiAsk::SummarizeChannel { channel: 12 }),
        (
            3,
            AiAsk::SummarizeThread {
                channel: 12,
                message: 13,
            },
        ),
    ] {
        assert_eq!(b.ask_ai(id, ask), Err(ai::AI_NOT_FOUND.to_string()));
    }
    assert_eq!(fake.asked().len(), 1);

    // questions: B's leaves the private channel out, A's has it
    let q = || AiAsk::Question {
        question: "What is the plan?".into(),
        history: vec![],
    };
    b.ask_ai(4, q()).unwrap();
    let sent = fake.last_text();
    assert!(
        sent.contains("Plan reviews happen on Fridays."),
        "the doc matches: {sent}"
    );
    assert!(
        !sent.contains("secret") && !sent.contains("leads"),
        "{sent}"
    );
    a.ask_ai(5, q()).unwrap();
    assert!(fake.last_text().contains("[msg:12:13]"));
    assert!(fake.last_text().contains("the secret plan"));

    // a failure says why, and nothing else comes for it
    *fake.fail.lock().unwrap() = Some(ai::AI_FAILED.into());
    assert_eq!(
        b.ask_ai(
            6,
            AiAsk::Write {
                how: "fix".into(),
                text: "teh".into(),
                title: String::new()
            }
        ),
        Err(ai::AI_FAILED.to_string())
    );
    assert!(!b.ai_text.contains_key(&6));
    *fake.fail.lock().unwrap() = None;
    // a request the server can't make sense of is turned down before the AI
    let n = fake.asked().len();
    assert_eq!(
        b.ask_ai(
            7,
            AiAsk::Write {
                how: "sing".into(),
                text: "x".into(),
                title: String::new()
            }
        ),
        Err(ai::AI_UNKNOWN.to_string())
    );
    assert_eq!(fake.asked().len(), n);
    assert_eq!(b.status, Some(Status::Connected), "the connection stays");
}

/// An answer nobody wants any more stops: when the app says stop, or when
/// it goes away. Nothing more comes for a stopped request, and the person
/// may ask again right away.
#[test]
fn an_ai_answer_stops_when_the_app_stops_it_or_leaves() {
    use std::sync::atomic::Ordering;
    use wb_net::AiAsk;
    let fake = workboard_server::testing::FakeClaude::new("first |second");
    fake.hold.store(true, Ordering::SeqCst);
    let server = Server::with_ai(fake.clone());
    let mut a = App::connect(server.port, Some(ai_workspace()));
    a.until("the server has an AI", |a| a.ai_model.is_some());
    let ask = || AiAsk::SummarizeChannel { channel: 10 };
    a.client.send(Msg::Ai {
        id: 1,
        ask: ask(),
        lang: String::new(),
    });
    a.until("the first piece", |a| a.ai_text.contains_key(&1));
    a.client.send(Msg::AiStop { id: 1 });
    assert!(
        wait_until(Duration::from_secs(5), Duration::from_millis(20), || {
            fake.stopped.load(Ordering::SeqCst) == 1
        }),
        "stopped"
    );
    std::thread::sleep(Duration::from_millis(300));
    a.pump();
    assert!(!a.ai_done.contains_key(&1), "nothing more for it");
    assert_eq!(a.ai_text[&1], ["first "]);

    // a new one goes as usual
    fake.hold.store(false, Ordering::SeqCst);
    assert_eq!(a.ask_ai(2, ask()).as_deref(), Ok("first second"));

    // the app leaves in the middle of one
    fake.hold.store(true, Ordering::SeqCst);
    a.client.send(Msg::Ai {
        id: 3,
        ask: ask(),
        lang: String::new(),
    });
    a.until("the first piece", |a| a.ai_text.contains_key(&3));
    drop(a);
    assert!(
        wait_until(Duration::from_secs(5), Duration::from_millis(20), || {
            fake.stopped.load(Ordering::SeqCst) == 2
        }),
        "stopped when the app left"
    );
}

/// A server without an AI never says it has one, and turns requests down
/// with why. With one, each person may ask so many times an hour.
#[test]
fn ai_requests_without_an_ai_or_beyond_the_hour_are_turned_down() {
    use wb_net::AiAsk;
    use workboard_server::ai;
    let server = Server::start();
    let mut a = App::connect(server.port, Some(ai_workspace()));
    a.wait("A's copy on the server", |_| true);
    // the welcome, presence and reading state have come: no ai_ready among them
    a.until("my reading state", |a| a.mine.is_some());
    assert_eq!(a.ai_model, None);
    assert_eq!(
        a.ask_ai(1, AiAsk::SummarizeChannel { channel: 10 }),
        Err(ai::AI_OFF.to_string())
    );

    let fake = workboard_server::testing::FakeClaude::new("ok");
    let home = TempHome::new("ai-hour");
    workboard_server::testing::give_ai_key(&home);
    let limited = Server::start_with(
        &home,
        0,
        workboard_server::Options {
            ai: Some(workboard_server::testing::ai_setup(fake.clone(), 2)),
            ..Default::default()
        },
    );
    let mut a = App::connect(limited.port, Some(ai_workspace()));
    a.wait("A's copy on the server", |_| true);
    a.until("A is the owner", |a| a.role == Some(Role::Owner));
    let code = a.invite(2, Role::Member);
    let mut b = App::join(limited.port, &code);
    b.wait("B gets the team's copy", |_| true);
    let ask = || AiAsk::SummarizeChannel { channel: 10 };
    // turned down for what it asks: it doesn't count for the hour
    assert_eq!(
        a.ask_ai(9, AiAsk::SummarizeChannel { channel: 999 }),
        Err(ai::AI_NOT_FOUND.to_string())
    );
    assert!(a.ask_ai(1, ask()).is_ok());
    assert!(a.ask_ai(2, ask()).is_ok());
    assert_eq!(a.ask_ai(3, ask()), Err(ai::AI_TOO_MANY.to_string()));
    assert!(b.ask_ai(1, ask()).is_ok(), "someone else still may");
    // a request turned down for what it asks doesn't use up the hour
    assert_eq!(fake.asked().len(), 3);
    drop(limited);
}

// ------------------------------------------------------------ reconnecting

/// Stands between apps and the server, passing bytes along, and can cut
/// every connection through it at once (a laptop going to sleep, a phone
/// losing its network) while the server and the apps keep running.
struct Cutter {
    port: u16,
    open: Arc<std::sync::Mutex<Vec<std::net::TcpStream>>>,
}

impl Cutter {
    fn new(to: u16) -> Cutter {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let open: Arc<std::sync::Mutex<Vec<std::net::TcpStream>>> = Default::default();
        let list = open.clone();
        std::thread::spawn(move || {
            for app in listener.incoming() {
                let Ok(app) = app else { return };
                let Ok(server) = std::net::TcpStream::connect(("127.0.0.1", to)) else {
                    continue;
                };
                let mut l = list.lock().unwrap();
                l.push(app.try_clone().unwrap());
                l.push(server.try_clone().unwrap());
                for (mut from, mut to) in [
                    (app.try_clone().unwrap(), server.try_clone().unwrap()),
                    (server, app),
                ] {
                    std::thread::spawn(move || {
                        let _ = std::io::copy(&mut from, &mut to);
                        let _ = to.shutdown(std::net::Shutdown::Both);
                    });
                }
            }
        });
        Cutter { port, open }
    }

    fn cut(&self) {
        for s in self.open.lock().unwrap().drain(..) {
            let _ = s.shutdown(std::net::Shutdown::Both);
        }
    }
}

/// How many times this app was caught up with only what changed, and
/// how many whole copies came in a welcome... counted from what it heard.
fn caught_up(a: &App) -> usize {
    a.heard
        .iter()
        .filter(|h| h.starts_with("caught up "))
        .count()
}

/// B, through a connection that can be cut, in step with A.
fn apps_with_cutter(port: u16) -> (App, App, Cutter) {
    let mut a = App::connect(port, Some(workspace()));
    a.wait("A's copy on the server", |_| true);
    a.until("A is the owner", |a| a.role == Some(Role::Owner));
    let code = a.invite(2, Role::Member);
    let cutter = Cutter::new(port);
    let mut b = App::join(cutter.port, &code);
    b.wait("B gets the team's copy", |d| {
        task_names(d) == ["Plan", "Ship"]
    });
    (a, b, cutter)
}

#[test]
fn a_reconnect_brings_only_what_changed_while_away() {
    let home = TempHome::new("catch-up");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b, cutter) = apps_with_cutter(server.port);
    a.change(say("before", 3001));
    b.wait("before at B", |d| texts(d).contains(&"before".to_string()));

    cutter.cut();
    b.wait_status(
        |s| matches!(s, Status::Reconnecting(_)),
        "B lost the server",
    );
    // while B is away: A writes, and B writes on its own too
    a.change(say("while away 1", 3002));
    a.change(|d| d["tasks"][1]["name"] = json!("Ship it"));
    a.change(say("while away 2", 3003));
    b.change(|d| d["tasks"][0]["name"] = json!("Plan (B, offline)"));

    b.wait("what A wrote while B was away", |d| {
        texts(d).contains(&"while away 2".to_string()) && task_names(d)[1] == "Ship it"
    });
    assert_eq!(caught_up(&b), 1, "{:?}", b.heard);
    // B's own change made while away still goes up
    a.wait("B's offline edit at A", |d| {
        task_names(d)[0] == "Plan (B, offline)"
    });
    // and both end with the same copy
    let shared = |d: &Value| {
        let mut d = wb_sync::shareable(d);
        d["extra"].as_object_mut().unwrap().remove("sync");
        d
    };
    b.wait("the same copy as A", |d| {
        texts(d) == texts(&a.data) && task_names(d) == task_names(&a.data)
    });
    assert_eq!(shared(&a.data)["channels"], shared(&b.data)["channels"]);

    // nothing changed while away: caught up with (almost) nothing
    cutter.cut();
    b.wait_status(|s| matches!(s, Status::Reconnecting(_)), "B lost it again");
    b.until("B caught up again", |b| caught_up(b) == 2);
    let size: usize = b
        .heard
        .iter()
        .rev()
        .find_map(|h| h.strip_prefix("caught up ")?.parse().ok())
        .unwrap();
    assert!(size < 400, "{size}: {:?}", b.heard);

    // a restarted server goes on from the copy it wrote when it stopped:
    // B catches up from there instead of getting the whole copy again
    let port = server.port;
    server.stop();
    let server = Server::start_at(&home, port);
    b.until("B caught up across the restart", |b| caught_up(b) == 3);
    a.change(say("after the restart", 3004));
    b.wait("after the restart at B", |d| {
        texts(d).contains(&"after the restart".to_string())
    });
    assert_eq!(caught_up(&b), 3, "{:?}", b.heard);
    // and the first change after starting comes as a change, not as the
    // whole copy
    let last: usize = b
        .heard
        .iter()
        .rev()
        .find_map(|h| h.strip_prefix("copy ")?.parse().ok())
        .unwrap();
    assert!(last * 2 < a.data.to_string().len(), "{last}: {:?}", b.heard);

    // a copy put in place of the server's while it was off (a backup put
    // back by hand) isn't the one B has: the whole copy
    server.stop();
    let file = home.join(workboard_server::WORKSPACE_FILE);
    let copy: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    std::fs::write(&file, serde_json::to_string_pretty(&copy).unwrap()).unwrap();
    let server = Server::start_at(&home, port);
    a.change(say("after the copy was put back", 3005));
    b.wait("after the copy was put back at B", |d| {
        texts(d).contains(&"after the copy was put back".to_string())
    });
    assert_eq!(caught_up(&b), 3, "{:?}", b.heard);
    server.stop();
}

#[test]
fn a_conversation_opened_to_me_while_away_comes_whole() {
    let home = TempHome::new("catch-up-private");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b, cutter) = apps_with_cutter(server.port);
    a.change(|d| {
        d["channels"].as_array_mut().unwrap().push(json!({"id": 30, "name": "plans", "kind": "Channel", "private": true, "topic": "", "members": [1, 3], "messages": [{"id": 31, "author": 1, "text": "private plans", "ts": now()}], "last_read": 0}));
        d["channels"].as_array_mut().unwrap().push(json!({"id": 40, "name": "open", "kind": "Channel", "private": true, "topic": "", "members": [1, 2], "messages": [{"id": 41, "author": 1, "text": "for B", "ts": now()}], "last_read": 0}));
    });
    b.wait("the conversation B is in", |d| channel(d, 40).is_some());
    assert!(channel(&b.data, 30).is_none());

    cutter.cut();
    b.wait_status(
        |s| matches!(s, Status::Reconnecting(_)),
        "B lost the server",
    );
    // while B is away it is added to one conversation and taken out of the other
    a.change(|d| {
        let chans = d["channels"].as_array_mut().unwrap();
        chans.iter_mut().find(|c| c["id"] == 30).unwrap()["members"] = json!([1, 2, 3]);
        chans.iter_mut().find(|c| c["id"] == 40).unwrap()["members"] = json!([1]);
    });
    b.wait(
        "the conversation B was added to, with what was said before",
        |d| channel(d, 30).is_some_and(|c| c.to_string().contains("private plans")),
    );
    b.wait("the one it left is gone from its copy", |d| {
        channel(d, 40).is_none()
    });
    assert_eq!(caught_up(&b), 1, "{:?}", b.heard);
    server.stop();
}

/// A hello with a copy from another run of the server, or from a
/// revision the server never sent this device, gets the whole copy.
#[test]
fn a_reconnect_the_server_cant_catch_up_gets_the_whole_copy() {
    let home = TempHome::new("catch-up-whole");
    let server = Server::start_at(&home, 0);
    let (mut a, mut b, _cutter) = apps_with_cutter(server.port);
    a.change(say("hello", 3101));
    b.wait("hello at B", |d| texts(d).contains(&"hello".to_string()));
    let token = b.token.clone().unwrap();
    // the run of the server, as B's welcome said it
    let epoch = {
        let mut raw = Raw::connect(
            server.port,
            json!({"type": "hello", "device": b.device, "token": token, "deltas": true, "sync": wb_sync::META_V, "app": "test"}),
        );
        let w = raw.next("welcome");
        assert!(w["snapshot"].is_object(), "no have: the whole copy");
        assert!(w.get("since").is_none());
        w["epoch"].as_u64().unwrap()
    };
    for (what, have) in [
        ("another run", json!({"epoch": epoch ^ 1, "rev": 1})),
        (
            "a revision never sent",
            json!({"epoch": epoch, "rev": 999_999}),
        ),
    ] {
        let mut raw = Raw::connect(
            server.port,
            json!({"type": "hello", "device": b.device, "token": token, "deltas": true, "sync": wb_sync::META_V, "app": "test", "have": have}),
        );
        let w = raw.next("welcome");
        assert!(w["snapshot"].is_object(), "{what}: {w}");
        assert!(w.get("since").is_none(), "{what}");
    }
    server.stop();
}

/// Apps that take parts of my reading state hear only what changed, and a
/// part that changes nothing on the server is answered with only the
/// entries it sent that the server has newer; apps that don't still get
/// the whole state.
#[test]
fn my_reading_state_travels_as_only_what_changed() {
    use wb_sync::mine::{changes, collect, resolve, MineView};
    let home = TempHome::new("mine-parts");
    let server = Server::start_at(&home, 0);
    let (mut a, _b) = two_apps(server.port);
    // a phone of A's that takes parts
    a.client.send(Msg::CreateLinkCode);
    a.until("a link code", |a| {
        a.heard.iter().any(|h| h.starts_with("link code "))
    });
    let code = a
        .heard
        .iter()
        .find_map(|h| h.strip_prefix("link code "))
        .unwrap()
        .to_string();
    let mut phone = App::start(
        server.port,
        Value::Null,
        SignIn {
            link_code: Some(code),
            mine_parts: true,
            ..Default::default()
        },
    );
    phone.until("the phone's state", |p| p.mine.is_some());
    a.until("A's state", |a| a.mine.is_some());

    // A reads two conversations
    let mut mac = MineView::default();
    mac.read.insert(10, 5);
    mac.read.insert(20, 7);
    let known = collect(&mac, &json!({}), now());
    a.client.send(Msg::Mine {
        data: known.clone(),
    });
    phone.until("the phone has both", |p| {
        let v = resolve(p.mine.as_ref().unwrap());
        v.read.get(&10) == Some(&5) && v.read.get(&20) == Some(&7)
    });
    // then a third: the phone hears only that one
    mac.read.insert(30, 9);
    let state = collect(&mac, &known, now() + 1);
    a.client.send(Msg::Mine {
        data: changes(&state, &known),
    });
    phone.until("the phone has the third", |p| {
        resolve(p.mine.as_ref().unwrap()).read.get(&30) == Some(&9)
    });
    let part = phone
        .heard
        .iter()
        .rev()
        .find(|h| h.starts_with("mine part "))
        .unwrap()
        .clone();
    assert!(
        part.contains("\"30\"") && !part.contains("\"10\""),
        "{part}"
    );
    // A, which doesn't take parts, got the whole state back
    a.until("A hears the whole state", |a| {
        resolve(a.mine.as_ref().unwrap()).read.len() == 3
    });

    // the phone sends an older position for one: nothing changes, and it
    // is told the server's for that one alone
    let heard = phone.heard.len();
    phone.client.send(Msg::Mine {
        data: json!({"read": {"30": {"ts": 1, "at": 1}}}),
    });
    phone.until("the phone is told the newer one", |p| {
        p.heard[heard..].iter().any(|h| h.starts_with("mine part "))
    });
    let told = phone.heard[heard..]
        .iter()
        .find(|h| h.starts_with("mine part "))
        .unwrap();
    assert!(
        told.contains("\"30\"") && !told.contains("\"20\""),
        "{told}"
    );
    // sending what the server has already: no answer at all
    let same = json!({"read": {"30": resolve_entry(&a, "30")}});
    let heard = phone.heard.len();
    phone.client.send(Msg::Mine { data: same });
    phone.client.send(Msg::Ping);
    std::thread::sleep(Duration::from_millis(300));
    phone.pump();
    assert!(
        !phone.heard[heard..]
            .iter()
            .any(|h| h.starts_with("mine part ")),
        "{:?}",
        &phone.heard[heard..]
    );
    server.stop();
}

/// An entry of my reading state as the server keeps it (from A's copy of it).
fn resolve_entry(a: &App, key: &str) -> Value {
    a.mine.as_ref().unwrap()["read"][key].clone()
}

// ------------------------------------------------------------------- MCP

/// One JSON-RPC call to /mcp with `key`: (HTTP status, answer).
fn mcp_call(port: u16, key: Option<&str>, method: &str, params: Value) -> (u16, Value) {
    use std::io::{Read, Write};
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).to_string();
    let auth = key
        .map(|k| format!("Authorization: Bearer {}\r\n", k))
        .unwrap_or_default();
    let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.write_all(format!("POST /mcp HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nAccept: application/json, text/event-stream\r\n{}Content-Length: {}\r\nConnection: close\r\n\r\n{}", auth, body.len(), body).as_bytes()).unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    let (h, b) = out.split_once("\r\n\r\n").unwrap();
    let status: u16 = h.split(' ').nth(1).unwrap().parse().unwrap();
    // a body may come chunked: take the JSON in it
    let b = match (b.find('{'), b.rfind('}')) {
        (Some(i), Some(j)) => &b[i..=j],
        _ => "null",
    };
    (status, serde_json::from_str(b).unwrap_or(Value::Null))
}

/// A tool's answer: (is it an error, what it gave back or its message).
fn mcp_tool(port: u16, key: &str, name: &str, args: Value) -> (bool, Value) {
    let (status, a) = mcp_call(
        port,
        Some(key),
        "tools/call",
        json!({"name": name, "arguments": args}),
    );
    assert_eq!(status, 200, "{a}");
    let r = &a["result"];
    let err = r["isError"] == true;
    let out = if err {
        r["content"][0]["text"].clone()
    } else {
        r["structuredContent"].clone()
    };
    (err, out)
}

/// A workspace with a space everyone has, one shared with Bo to look at
/// only, and a private channel without Bo.
fn mcp_workspace() -> Value {
    let mut d = workspace();
    let statuses = json!([
        {"name": "to do", "color": [1, 1, 1], "kind": "Open"},
        {"name": "doing", "color": [2, 2, 2], "kind": "Custom"},
        {"name": "done", "color": [3, 3, 3], "kind": "Closed"}
    ]);
    d["spaces"] = json!([
        {"id": 30, "name": "Work", "color": [1, 2, 3], "statuses": statuses, "folders": [],
         "lists": [{"id": 31, "name": "Launch"}]},
        {"id": 40, "name": "Plans", "color": [1, 2, 3], "statuses": statuses, "folders": [],
         "lists": [{"id": 41, "name": "Secret plan"}],
         "sharing": {"everyone": false, "people": [{"member": 2, "level": "view"}]}}
    ]);
    d["tasks"][0]["list_id"] = json!(31);
    d["tasks"][0]["status"] = json!("to do");
    d["tasks"][1]["list_id"] = json!(31);
    d["tasks"][1]["status"] = json!("to do");
    d["channels"].as_array_mut().unwrap().push(json!(
        {"id": 20, "name": "owners", "kind": "Channel", "topic": "", "private": true, "members": [1],
         "messages": [{"id": 21, "author": 1, "text": "owners only", "ts": 2}], "last_read": 0}
    ));
    d
}

/// Claude Code (or any MCP client) reaches the workspace as a person with
/// a key they made: it reads what they see, and a key that writes makes
/// and changes tasks, comments, messages, docs and whiteboards that reach
/// everyone as that person's. A read-only key can't write, nothing outside
/// what the person may change is changed, and a removed key (or a person
/// whose access is removed) gets nothing.
#[test]
fn mcp_keys_read_and_write_as_their_person() {
    let home = TempHome::new("mcp");
    let server = Server::start_at(&home, 0);
    let port = server.port;
    let mut a = App::connect(port, Some(mcp_workspace()));
    a.wait("A's copy on the server", |_| true);
    a.until("A is the owner", |a| a.role == Some(Role::Owner));
    let code = a.invite(2, Role::Member);
    let mut b = App::join(port, &code);
    b.wait("B gets the team's copy", |d| {
        task_names(d) == ["Plan", "Ship"]
    });

    // Bo makes a key that writes and one that reads
    b.client.send(Msg::McpKeyAdd {
        name: "Claude Code".into(),
        write: true,
    });
    b.until("the key's secret", |b| {
        b.mcp.as_ref().is_some_and(|m| m.1.is_some())
    });
    let write_key = b.mcp.as_ref().unwrap().1.clone().unwrap();
    let write_id = b.mcp.as_ref().unwrap().0[0].id;
    assert!(write_key.starts_with("wbm_"));
    b.client.send(Msg::McpKeyAdd {
        name: "Reader".into(),
        write: false,
    });
    b.until("two keys", |b| {
        b.mcp.as_ref().is_some_and(|m| m.0.len() == 2)
    });
    let read_key = b.mcp.as_ref().unwrap().1.clone().unwrap();
    let saved = workboard_server::load_saved(&home).unwrap_or_default();
    assert!(
        saved
            .mcp
            .iter()
            .all(|k| k.token != write_key && k.token != read_key),
        "only hashes are kept"
    );

    // without a key, or with a wrong one: nothing
    assert_eq!(mcp_call(port, None, "tools/list", json!({})).0, 401);
    assert_eq!(
        mcp_call(port, Some("wbm_nope"), "tools/list", json!({})).0,
        401
    );

    // the handshake and the tools
    let (status, init) = mcp_call(
        port,
        Some(&write_key),
        "initialize",
        json!({
            "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "test", "version": "1"}
        }),
    );
    assert_eq!(status, 200);
    assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(init["result"]["serverInfo"]["name"], "workboard");
    let tools = |key: &str| -> Vec<String> {
        mcp_call(port, Some(key), "tools/list", json!({})).1["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_string())
            .collect()
    };
    assert!(tools(&write_key).contains(&"create_task".to_string()));
    assert!(!tools(&read_key).contains(&"create_task".to_string()));

    // reading: what Bo sees, not the private channel
    let (err, ws) = mcp_tool(port, &read_key, "get_workspace", json!({}));
    assert!(!err, "{ws}");
    assert_eq!(ws["you"]["id"], 2);
    let channels: Vec<u64> = ws["channels"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_u64().unwrap())
        .collect();
    assert_eq!(channels, [10], "not the private channel");
    assert_eq!(ws["spaces"][1]["you_may"], "view");
    let (err, _) = mcp_tool(port, &read_key, "read_messages", json!({"channel_id": 20}));
    assert!(err, "the private channel isn't there for Bo");
    let (_, found) = mcp_tool(port, &read_key, "search", json!({"query": "plan"}));
    assert_eq!(found["results"][0]["kind"], "task");
    assert_eq!(found["results"][0]["id"], 100);
    let (_, msgs) = mcp_tool(port, &read_key, "read_messages", json!({"channel_id": 10}));
    assert_eq!(msgs["messages"][0]["text"], "hi");

    // a read-only key doesn't write
    let (err, why) = mcp_tool(
        port,
        &read_key,
        "create_task",
        json!({"list_id": 31, "name": "x"}),
    );
    assert!(err && why.as_str().unwrap().contains("only reads"), "{why}");

    // writing: a task reaches Ann as Bo's, assigned to her
    let (err, made) = mcp_tool(
        port,
        &write_key,
        "create_task",
        json!({
            "list_id": 31, "name": "Write release notes", "assignees": [1], "due": "2026-12-01",
            "priority": "high", "tags": ["Docs"], "checklist": ["draft", "review"]
        }),
    );
    assert!(!err, "{made}");
    let tid = made["id"].as_u64().unwrap();
    let task = |d: &Value| -> Option<Value> {
        d["tasks"]
            .as_array()?
            .iter()
            .find(|t| t["id"] == tid)
            .cloned()
    };
    a.wait("the new task at A", |d| task(d).is_some());
    let t = task(&a.data).unwrap();
    assert_eq!(t["status"], "to do");
    assert_eq!(t["priority"], 2);
    assert_eq!(t["assignees"], json!([1]));
    assert_eq!(t["due"], "2026-12-01");
    assert_eq!(t["tags"], json!(["docs"]));
    assert_eq!(t["activity"][0]["author"], 2);
    assert_eq!(t["activity"][0]["text"], "created this task");
    assert_eq!(t["activity"][1]["text"], "assigned to Ann");
    assert_eq!(t["activity"][1]["target"], 1);

    // changed field by field: Ann's rename at the same time stays
    a.change(|d| {
        let t = d["tasks"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|t| t["id"] == tid)
            .unwrap();
        t["name"] = json!("Write the release notes");
    });
    b.wait("Ann's rename at B", |d| {
        d["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["name"] == "Write the release notes")
    });
    let (err, out) = mcp_tool(
        port,
        &write_key,
        "update_task",
        json!({
            "task_id": tid, "status": "Done", "check": [0], "add_checklist": ["publish"]
        }),
    );
    assert!(!err, "{out}");
    a.wait("done at A", |d| {
        task(d).is_some_and(|t| t["status"] == "done")
    });
    let t = task(&a.data).unwrap();
    assert_eq!(t["name"], "Write the release notes", "Ann's rename stays");
    assert!(t["done_at"].is_i64() && t["closed_at"].is_i64());
    assert_eq!(t["checklist"][0]["done"], true);
    assert_eq!(t["checklist"][2]["text"], "publish");
    assert!(t["activity"]
        .as_array()
        .unwrap()
        .iter()
        .any(|l| l["text"] == "changed status from TO DO to DONE"));
    let (err, why) = mcp_tool(
        port,
        &write_key,
        "update_task",
        json!({"task_id": tid, "status": "nope"}),
    );
    assert!(
        err && why.as_str().unwrap().contains("to do, doing, done"),
        "{why}"
    );

    // a comment and a message, as Bo's
    let (err, _) = mcp_tool(
        port,
        &write_key,
        "add_comment",
        json!({"task_id": tid, "text": "Ready for @Ann"}),
    );
    assert!(!err);
    a.wait("the comment at A", |d| {
        task(d).is_some_and(|t| {
            t["activity"].as_array().unwrap().iter().any(|l| {
                l["comment"] == true && l["text"] == "Ready for @Ann" && l["mentions"] == json!([1])
            })
        })
    });
    let (err, sent) = mcp_tool(
        port,
        &write_key,
        "send_message",
        json!({"channel_id": 10, "text": "Notes are up"}),
    );
    assert!(!err, "{sent}");
    a.wait("the message at A", |d| {
        message_with(d, "Notes are up").is_some()
    });
    assert_eq!(message_with(&a.data, "Notes are up").unwrap()["author"], 2);
    let (err, _) = mcp_tool(
        port,
        &write_key,
        "send_message",
        json!({"channel_id": 10, "text": "in thread", "thread_id": 11}),
    );
    assert!(!err);
    a.wait("the reply at A", |d| {
        d["channels"][0]["messages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| {
                m["id"] == 11
                    && m["replies"]
                        .as_array()
                        .is_some_and(|r| r.iter().any(|r| r["text"] == "in thread"))
            })
    });
    let (err, _) = mcp_tool(
        port,
        &write_key,
        "send_message",
        json!({"channel_id": 20, "text": "sneak"}),
    );
    assert!(err, "not in a channel Bo isn't in");

    // a doc, changed later with its text before kept as a version
    let (err, doc) = mcp_tool(
        port,
        &write_key,
        "create_doc",
        json!({"title": "Release", "body": "v1 notes"}),
    );
    assert!(!err, "{doc}");
    let did = doc["doc_id"].as_u64().unwrap();
    let (err, _) = mcp_tool(
        port,
        &write_key,
        "update_doc",
        json!({"doc_id": did, "append": "more"}),
    );
    assert!(!err);
    a.wait("the doc at A", |d| {
        d["docs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["id"] == did && x["body"] == "v1 notes\n\nmore")
    });
    let d = a.data["docs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["id"] == did)
        .unwrap()
        .clone();
    assert_eq!(d["owner"], 2);
    let versions: Vec<&str> = d["versions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["body"].as_str().unwrap())
        .collect();
    assert!(
        versions.contains(&"v1 notes") && versions.contains(&"v1 notes\n\nmore"),
        "{versions:?}"
    );

    // a whiteboard with a small flow on it, then a note added
    let (err, wb) = mcp_tool(
        port,
        &write_key,
        "create_whiteboard",
        json!({
            "name": "Release flow",
            "shapes": [{"key": "s", "text": "Write"}, {"key": "e", "kind": "diamond", "text": "Approved?"}],
            "lines": [{"from": "s", "to": "e", "text": "then"}]
        }),
    );
    assert!(!err, "{wb}");
    let bid = wb["whiteboard_id"].as_u64().unwrap();
    let (err, _) = mcp_tool(
        port,
        &write_key,
        "add_to_whiteboard",
        json!({"whiteboard_id": bid, "notes": [{"text": "ask Ann", "color": "blue"}]}),
    );
    assert!(!err);
    a.wait("the whiteboard at A", |d| {
        d["extra"]["whiteboards"].as_array().is_some_and(|w| {
            w.iter()
                .any(|b| b["id"] == bid && b["notes"].as_array().is_some_and(|n| n.len() == 1))
        })
    });
    let board = a.data["extra"]["whiteboards"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["id"] == bid)
        .unwrap()
        .clone();
    assert_eq!(board["shapes"].as_array().unwrap().len(), 2);
    assert_eq!(board["lines"][0]["from"], board["shapes"][0]["id"]);
    assert_eq!(board["lines"][0]["to"], board["shapes"][1]["id"]);
    assert_eq!(board["owner"], 2);
    let (_, seen) = mcp_tool(
        port,
        &read_key,
        "get_whiteboard",
        json!({"whiteboard_id": bid}),
    );
    assert_eq!(seen["notes"][0]["text"], "ask Ann");
    let sid = board["shapes"][0]["id"].as_u64().unwrap();
    let (err, _) = mcp_tool(
        port,
        &write_key,
        "update_whiteboard_item",
        json!({"whiteboard_id": bid, "item_id": sid, "text": "Write notes", "x": 500}),
    );
    assert!(!err);
    a.wait("the shape changed at A", |d| {
        d["extra"]["whiteboards"]
            .as_array()
            .unwrap()
            .iter()
            .any(|b| {
                b["id"] == bid
                    && b["shapes"][0]["text"] == "Write notes"
                    && b["shapes"][0]["pos"][0] == 500.0
            })
    });

    // a space Bo may only look at stays as it is
    let (err, why) = mcp_tool(
        port,
        &write_key,
        "create_task",
        json!({"list_id": 41, "name": "sneak"}),
    );
    assert!(err && why.as_str().unwrap().contains("only look"), "{why}");

    // keys end: removed by Bo, or with Bo's access
    b.client.send(Msg::McpKeyRemove { id: write_id });
    b.until("one key left", |b| {
        b.mcp.as_ref().is_some_and(|m| m.0.len() == 1)
    });
    assert_eq!(
        mcp_call(port, Some(&write_key), "tools/list", json!({})).0,
        401
    );
    assert_eq!(
        mcp_call(port, Some(&read_key), "tools/list", json!({})).0,
        200
    );
    a.client.send(Msg::Revoke { member: 2 });
    wait_until(Duration::from_secs(10), Duration::from_millis(30), || {
        mcp_call(port, Some(&read_key), "tools/list", json!({})).0 == 401
    });
    assert_eq!(
        mcp_call(port, Some(&read_key), "tools/list", json!({})).0,
        401
    );
    server.stop();
}

/// How soon each of five connected apps (the owner's and four members')
/// hears a task renamed by the owner, in a big workspace (5 000 tasks, 20
/// channels of 2 000 messages): 200 changes, one after another, each timed
/// until the last app has it. The apps only look for the change in what
/// comes (no merging), so the time is the server's and the network's.
/// Timing only, run by hand:
/// `cargo test -p workboard-server --release perf_ -- --ignored --nocapture`.
#[test]
#[ignore]
fn perf_five_apps_hear_each_change_in_a_big_workspace() {
    let n = 200;
    let home = TempHome::new("perf-e2e");
    let server = Server::start_at(&home, 0);
    let big = workboard_server::testing::perf_workspace(5_000, 20, 2_000);
    let mut a = App::connect(server.port, Some(big));
    a.wait("A's copy on the server", |_| true);
    a.until("A is the owner", |a| a.role == Some(Role::Owner));
    let mut apps = vec![];
    for m in 2..=5 {
        let code = a.invite(m, Role::Member);
        let mut b = App::join(server.port, &code);
        b.wait("the member gets the team's copy", |_| true);
        apps.push(b);
    }
    // what joining set off settles before timing
    let settle = Instant::now() + Duration::from_secs(2);
    while Instant::now() < settle {
        a.pump();
        for b in &mut apps {
            b.pump();
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let task = a.data["tasks"][0].clone();
    let id = task["id"].as_u64().unwrap();
    let values = a.meta().values;
    let mut times = vec![];
    for i in 0..n {
        let marker = format!("perf-{i}-end");
        // only the renamed task goes up (with its bookkeeping), as the app's
        // delta would carry it
        let stamp = now();
        let mut t = task.clone();
        t["name"] = json!(marker);
        let mut meta = SyncMeta {
            v: wb_sync::META_V,
            values: values.clone(),
            ..Default::default()
        };
        meta.stamps.insert(id, stamp);
        meta.fields
            .entry(id)
            .or_default()
            .insert("name".into(), stamp);
        let part = json!({"workspace": a.data["workspace"].clone(), "tasks": [t], "extra": {"sync": meta}});
        let started = Instant::now();
        a.client.push(part);
        let mut heard = [false; 5];
        while heard.iter().any(|h| !h) {
            assert!(
                started.elapsed() < Duration::from_secs(30),
                "change {i} heard by {heard:?}"
            );
            for (k, c) in std::iter::once(&a.client)
                .chain(apps.iter().map(|b| &b.client))
                .enumerate()
            {
                for e in c.events() {
                    if let Event::Update { data, .. } = e {
                        if data.to_string().contains(&marker) {
                            heard[k] = true;
                        }
                    }
                }
            }
            std::thread::sleep(Duration::from_micros(200));
        }
        times.push(started.elapsed());
    }
    times.sort();
    let at = |q: f64| times[((times.len() - 1) as f64 * q).round() as usize];
    let ms = |d: Duration| d.as_secs_f64() * 1000.0;
    eprintln!(
        "PERF e2e five apps: {n} changes until the last app has each: p50 {:.2}ms p99 {:.2}ms max {:.2}ms",
        ms(at(0.5)),
        ms(at(0.99)),
        ms(at(1.0))
    );
    server.stop();
}

/// A crash an app had reaches the owner's list when the app next connects:
/// once however often it is sent, counted with its like, with the stack for
/// who looks, kept over a restart, and gone when marked fixed. Members
/// can't see or clear the list.
#[test]
fn crashes_reach_the_owner_and_only_the_owner() {
    let home = TempHome::new("crashes");
    let server = Server::start_at(&home, 0);
    let port = server.port;
    let mut a = App::connect(port, Some(workspace()));
    a.wait("A's copy on the server", |_| true);
    a.until("A is the owner", |a| a.role == Some(Role::Owner));
    let code = a.invite(2, Role::Member);
    let mut b = App::join(port, &code);
    b.until("B is in", |b| b.role == Some(Role::Member));

    let report = |id: &str, index: u32| wb_net::CrashReport {
        id: id.into(),
        platform: "windows".into(),
        version: "0.1.51".into(),
        os: "Windows 11 (26100)".into(),
        device: "x86_64".into(),
        reason: format!("index out of bounds: the len is 3 but the index is {index}"),
        place: "src/app/chat.rs:10:5".into(),
        stack: "workboard.exe +0x1234\n".into(),
        at: now(),
        ..Default::default()
    };
    for (id, index) in [("one", 5), ("one", 5), ("two", 12)] {
        b.client.send(Msg::Crash {
            report: report(id, index),
        });
    }
    b.until("each is answered, the second time too", |b| {
        let kept = |id: &str| b.heard.iter().filter(|h| h.ends_with(id)).count();
        kept("crash kept one") == 2 && kept("crash kept two") == 1
    });
    for m in [
        Msg::Crashes,
        Msg::CrashGet { id: "x".into() },
        Msg::CrashRemove { id: "x".into() },
    ] {
        b.denied.clear();
        b.client.send(m);
        b.until("a member is turned down", |b| !b.denied.is_empty());
    }
    assert!(b.crashes.is_none() && b.crash_reports.is_none());

    a.client.send(Msg::Crashes);
    a.until("the owner's list", |a| a.crashes.is_some());
    let list = a.crashes.take().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!((list[0].count, list[0].people), (2, 1));
    assert_eq!(list[0].version, "0.1.51");
    let id = list[0].id.clone();
    a.client.send(Msg::CrashGet { id: id.clone() });
    a.until("its reports", |a| a.crash_reports.is_some());
    let reports = a.crash_reports.take().unwrap();
    assert_eq!(reports.len(), 2);
    assert_eq!(reports[0].stack, "workboard.exe +0x1234\n");

    // the server stopped on an error of its own meanwhile: its report is
    // left in the folder and listed after the restart, with the app's
    let token = a.token.clone();
    let device = a.device.clone();
    drop((a, b, server));
    std::fs::create_dir_all(home.join("crashes/own")).unwrap();
    let own = wb_net::CrashReport {
        id: "srv".into(),
        platform: "server".into(),
        reason: "attempt to subtract with overflow".into(),
        at: now(),
        ..Default::default()
    };
    std::fs::write(
        home.join("crashes/own/srv.json"),
        serde_json::to_string(&own).unwrap(),
    )
    .unwrap();
    let server = Server::start_at(&home, 0);
    let mut a = App::start(
        server.port,
        Value::Null,
        SignIn {
            device,
            token,
            ..Default::default()
        },
    );
    a.until("A is back", |a| a.role == Some(Role::Owner));
    a.client.send(Msg::Crashes);
    a.until("both", |a| a.crashes.as_ref().is_some_and(|c| c.len() == 2));
    assert_eq!(a.crashes.as_ref().unwrap()[0].platform, "server");
    a.client.send(Msg::CrashRemove { id });
    a.until("the app's is fixed", |a| {
        a.crashes
            .as_ref()
            .is_some_and(|c| c.len() == 1 && c[0].platform == "server")
    });
}
