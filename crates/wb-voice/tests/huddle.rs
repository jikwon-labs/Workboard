// A real huddle: a local livekit-server, a workboard-server that hands out
// call tokens, and two calls that send each other a tone and measure what
// arrives. Skipped (with a note) when livekit-server isn't installed.

use serde_json::{json, Value};
use std::sync::Arc;
use std::time::{Duration, Instant};
use wb_net::{Client, Event, Msg, Role, SignIn, Status};
use wb_voice::{
    screen_key, Audio, Call, Device, Event as VoiceEvent, Join, Person, Picture, Share, Video, ME,
};
use workboard_server::testing::{
    free_port, livekit_bin, start_livekit, start_livekit_on, wait_until, TestServer,
};

const SECRET: &str = "test-secret-test-secret-test-secret-0123";

/// A signed-in app connection, just enough to ask for codes and call tokens.
struct App {
    client: Client,
    data: Option<Value>,
    role: Option<Role>,
    code: Option<String>,
    token: Option<(String, String)>,
    /// The last code that signs a phone in as this person.
    link: Option<String>,
    /// The last call token said the huddle can be recorded.
    record: bool,
    denied: Vec<String>,
    connected: bool,
}

impl App {
    fn start(port: u16, sign_in: SignIn) -> App {
        let mut s = sign_in;
        s.device = format!("d{:x}", wb_sync::random_u64() as u32);
        // an app of this version (the server takes no changes from older ones)
        s.sync = Some(wb_sync::META_V);
        App {
            client: Client::start(&format!("127.0.0.1:{}", port), s, Arc::new(|| {})),
            data: None,
            role: None,
            code: None,
            token: None,
            link: None,
            record: false,
            denied: vec![],
            connected: false,
        }
    }

    fn pump(&mut self) {
        for e in self.client.events() {
            match e {
                Event::Status(s) => self.connected = s == Status::Connected,
                Event::Welcome { role, snapshot, .. } => {
                    self.role = Some(role);
                    if let Some(s) = snapshot {
                        self.data = Some(s);
                    }
                    if let Some(d) = &self.data {
                        self.client.push(d.clone());
                    }
                }
                Event::Update { data, .. } => self.data = Some(data),
                Event::Invite { code, .. } => self.code = Some(code),
                Event::LinkCode { code, .. } => self.link = Some(code),
                Event::CallToken {
                    url, token, record, ..
                } => {
                    self.token = Some((url, token));
                    self.record = record;
                }
                Event::Denied(why) | Event::CallDenied { why, .. } => self.denied.push(why),
                _ => {}
            }
        }
    }

    fn until(&mut self, what: &str, cond: impl Fn(&App) -> bool) {
        let held = wait_until(Duration::from_secs(20), Duration::from_millis(20), || {
            self.pump();
            cond(self)
        });
        if held {
            return;
        }
        panic!("timed out waiting for: {} (denied {:?})", what, self.denied);
    }

    fn invite(&mut self, member: u64) -> String {
        self.code = None;
        self.client.send(Msg::CreateInvite {
            member,
            role: Role::Member,
        });
        self.until("invite code", |a| a.code.is_some());
        self.code.clone().unwrap()
    }

    /// A code that signs another device (a phone) in as this person.
    fn link_code(&mut self) -> String {
        self.link = None;
        self.client.send(Msg::CreateLinkCode);
        self.until("link code", |a| a.link.is_some());
        self.link.clone().unwrap()
    }

    fn call_token(&mut self, channel: u64) -> Join {
        self.token = None;
        self.client.send(Msg::CallJoin { channel });
        self.until("call token", |a| a.token.is_some());
        let (url, token) = self.token.clone().unwrap();
        Join { url, token }
    }
}

struct Talker {
    call: Call,
    people: Vec<Person>,
    joined: bool,
    /// When the room began, as the call said on joining.
    started: Option<i64>,
    left: Option<Option<String>>,
    pictures: std::collections::HashMap<String, std::sync::Arc<Picture>>,
    /// Reactions that came: (whose, emoji).
    reactions: Vec<(String, String)>,
    /// The microphones and speakers the call listed.
    devices: Option<(Vec<Device>, Vec<Device>)>,
}

impl Talker {
    fn new(join: Join, hz: f32) -> Talker {
        Self::with_video(join, hz, [128, 128, 128])
    }

    fn with_video(join: Join, hz: f32, color: [u8; 3]) -> Talker {
        Talker {
            call: Call::start(
                join,
                Audio::Tone(hz),
                Video::Pattern(color),
                Arc::new(|| {}),
            ),
            people: vec![],
            joined: false,
            started: None,
            left: None,
            pictures: Default::default(),
            reactions: vec![],
            devices: None,
        }
    }

    /// The other person's latest picture.
    fn their_picture(&self) -> Option<&Picture> {
        let id = &self.other()?.identity;
        self.pictures.get(id).map(|p| &**p)
    }

    fn until(&mut self, what: &str, cond: impl Fn(&Talker) -> bool) {
        let until = Instant::now() + Duration::from_secs(25);
        while Instant::now() < until {
            for e in self.call.events() {
                match e {
                    VoiceEvent::Joined { started_ms } => {
                        self.joined = true;
                        self.started = started_ms;
                    }
                    VoiceEvent::People(p) => self.people = p,
                    VoiceEvent::Left(why) => self.left = Some(why),
                    VoiceEvent::Trouble(why) => panic!("trouble: {}", why),
                    VoiceEvent::ScreenEnded(why) => panic!("screen sharing ended: {:?}", why),
                    VoiceEvent::Reaction { identity, emoji } => {
                        self.reactions.push((identity, emoji))
                    }
                    VoiceEvent::Devices { mics, speakers } => self.devices = Some((mics, speakers)),
                    VoiceEvent::DeviceTrouble(why) => panic!("device trouble: {}", why),
                }
            }
            for (id, p) in self.call.new_pictures() {
                match p {
                    Some(p) => {
                        self.pictures.insert(id, p);
                    }
                    None => {
                        self.pictures.remove(&id);
                    }
                }
            }
            if let Some(Some(why)) = &self.left {
                panic!("left the call while waiting for {}: {}", what, why);
            }
            if cond(self) {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("timed out waiting for: {} (people {:?})", what, self.people);
    }

    /// Wait until the call ends for this device, and give why.
    fn until_left(&mut self, what: &str) -> Option<String> {
        let until = Instant::now() + Duration::from_secs(25);
        while Instant::now() < until {
            for e in self.call.events() {
                match e {
                    VoiceEvent::People(p) => self.people = p,
                    VoiceEvent::Left(why) => return why,
                    _ => {}
                }
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("timed out waiting for: {} (people {:?})", what, self.people);
    }

    fn other(&self) -> Option<&Person> {
        self.people.iter().find(|p| !p.me)
    }

    /// Keep taking in news for `secs`, failing as soon as `cond` doesn't hold.
    fn throughout(&mut self, what: &str, secs: u64, cond: impl Fn(&Talker) -> bool) {
        let end = Instant::now() + Duration::from_secs(secs);
        self.until(what, |t| {
            assert!(cond(t), "stopped holding: {} (people {:?})", what, t.people);
            Instant::now() >= end
        });
    }
}

// Ports for livekit-server come from below the range the system hands out
// itself, so a call client's socket can't be given the same port later.
#[test]
fn livekit_ports_are_outside_the_system_range() {
    for _ in 0..50 {
        let p = free_port();
        assert!((20_000..32_768).contains(&p), "port {}", p);
    }
}

// A port someone else took after it was chosen isn't taken for livekit:
// before, anything that accepted connections on the port counted as
// livekit up, and the call then waited for a server that wasn't there.
#[test]
fn something_else_on_the_port_is_not_livekit() {
    let Some(bin) = livekit_bin() else {
        eprintln!("skipped: livekit-server isn't installed (brew install livekit)");
        return;
    };
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = taken.local_addr().unwrap().port();
    let started = start_livekit_on(&bin, "testkey", SECRET, port, free_port()).unwrap();
    assert!(started.is_err(), "a taken port counted as livekit");
    // the usual start picks other ports and gets a real one
    let lk = start_livekit(&bin, "testkey", SECRET).unwrap();
    assert_ne!(lk.port, port);
}

#[test]
fn two_people_hear_each_other_in_a_huddle() {
    let Some(bin) = livekit_bin() else {
        eprintln!("skipped: livekit-server isn't installed (brew install livekit)");
        return;
    };
    let lk = start_livekit(&bin, "testkey", SECRET).expect("start livekit-server");
    let lk_port = lk.port;
    let home = workboard_server::testing::temp_home("voice");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(
        home.join(workboard_server::LIVEKIT_FILE),
        json!({"url": format!("ws://127.0.0.1:{}", lk_port), "key": "testkey", "secret": SECRET})
            .to_string(),
    )
    .unwrap();
    let server = TestServer::start_in(&home);

    // Ann sets up the workspace: private #core has Ann and Bo, Cy isn't in it
    let workspace = json!({
        "workspace": "Team", "spaces": [], "tasks": [], "docs": [], "me": 1, "next_id": 1, "favorites": [],
        "members": [{"id": 1, "name": "Ann"}, {"id": 2, "name": "Bo"}, {"id": 3, "name": "Cy"}],
        "channels": [{"id": 10, "name": "core", "kind": "Channel", "private": true, "members": [1, 2], "messages": []}],
        "extra": {"sync": {"stamps": {"1": 1, "2": 1, "3": 1, "10": 1}}}
    });
    let mut ann = App::start(
        server.port,
        SignIn {
            claim: Some(1),
            ..Default::default()
        },
    );
    ann.data = Some(workspace);
    ann.until("Ann is the owner", |a| a.role == Some(Role::Owner));
    ann.until("workspace on the server", |a| {
        a.data
            .as_ref()
            .is_some_and(|d| d["members"].as_array().is_some_and(|m| m.len() == 3))
    });
    let mut bo = App::start(
        server.port,
        SignIn {
            invite: Some(ann.invite(2)),
            ..Default::default()
        },
    );
    bo.until("Bo signed in", |b| b.connected);
    let mut cy = App::start(
        server.port,
        SignIn {
            invite: Some(ann.invite(3)),
            ..Default::default()
        },
    );
    cy.until("Cy signed in", |c| c.connected);

    // only people in a private conversation get into its huddle
    cy.client.send(Msg::CallJoin { channel: 10 });
    cy.until("Cy is turned away", |c| {
        c.denied
            .iter()
            .any(|d| d.contains("not in that conversation"))
    });

    let mut a = Talker::with_video(ann.call_token(10), 440.0, [220, 30, 30]);
    let mut b = Talker::with_video(bo.call_token(10), 660.0, [30, 40, 220]);
    a.until("Ann joined", |t| t.joined);
    b.until("Bo joined", |t| t.joined);
    // both are told when the huddle began (its timer), the same time
    assert!(a.started.is_some(), "the server says when the room began");
    assert_eq!(a.started, b.started);
    a.until("Ann hears Bo", |t| {
        t.other()
            .is_some_and(|p| p.name == "Bo" && p.member() == Some(2) && p.heard > 0.02)
    });
    b.until("Bo hears Ann", |t| {
        t.other().is_some_and(|p| p.name == "Ann" && p.heard > 0.02)
    });
    assert_eq!(a.people.len(), 2);

    // Bo mutes: Ann sees it and the sound stops
    b.call.set_muted(true);
    a.until("Ann sees Bo muted and silent", |t| {
        t.other().is_some_and(|p| p.muted && p.heard < 0.005)
    });
    b.call.set_muted(false);
    a.until("Bo unmuted and heard again", |t| {
        t.other().is_some_and(|p| !p.muted && p.heard > 0.02)
    });

    // Ann turns the others' sound off: Bo's sound stops reaching her (the
    // server stops sending it) while Bo still hears Ann. It stays off below,
    // for a Bo who comes back.
    a.call.set_deafened(true);
    a.until("Ann no longer hears Bo", |t| {
        t.other().is_some_and(|p| !p.muted && p.heard < 0.005)
    });
    b.until("Bo still hears Ann", |t| {
        t.other().is_some_and(|p| p.heard > 0.02)
    });

    // the call lists the microphones and speakers (made-up ones with a tone)
    a.until("Ann's devices listed", |t| t.devices.is_some());
    assert_eq!(a.devices.as_ref().unwrap().0[0].name, "Test microphone");

    // Ann raises her hand: Bo sees it, and so does Bo after joining again
    a.call.raise_hand(true);
    a.until("Ann sees her own hand up", |t| {
        t.people.iter().any(|p| p.me && p.hand)
    });
    b.until("Bo sees Ann's hand up", |t| {
        t.other().is_some_and(|p| p.hand)
    });
    drop(b);
    let mut b = Talker::with_video(bo.call_token(10), 660.0, [30, 40, 220]);
    b.until("Bo, back, sees Ann's hand still up", |t| {
        t.other().is_some_and(|p| p.name == "Ann" && p.hand)
    });
    // Ann's sound is still off: the Bo who came back isn't heard either
    // until she turns it on
    a.throughout("Ann doesn't hear Bo, back", 3, |t| {
        t.other().is_none_or(|p| p.heard < 0.005)
    });
    a.call.set_deafened(false);
    a.until("Ann hears Bo again", |t| {
        t.other().is_some_and(|p| p.heard > 0.02)
    });
    a.call.raise_hand(false);
    b.until("Bo sees Ann's hand down", |t| {
        t.other().is_some_and(|p| !p.hand)
    });
    // a reaction reaches Bo, and shows on Ann's own side as hers
    a.call.react("\u{1F44F}");
    b.until("Bo gets Ann's reaction", |t| {
        t.reactions
            .iter()
            .any(|(who, e)| t.other().is_some_and(|p| &p.identity == who) && e == "\u{1F44F}")
    });
    a.until("Ann sees her reaction", |t| {
        t.reactions.iter().any(|(who, _)| who == ME)
    });

    // video: each turns the camera on (a colored test picture) and sees the other's
    a.call.set_camera(true);
    b.call.set_camera(true);
    let reddish = |p: &Picture| {
        let c = p.average();
        c[0] > 150 && c[1] < 90 && c[2] < 90
    };
    let bluish = |p: &Picture| {
        let c = p.average();
        c[2] > 150 && c[0] < 90 && c[1] < 100
    };
    a.until("Ann sees herself", |t| {
        t.pictures.get(ME).is_some_and(|p| reddish(p))
    });
    // nothing drawn yet: the smallest layer (320 of the 1280 sent)
    b.until("Bo sees Ann's red picture, small", |t| {
        t.other().is_some_and(|p| p.camera)
            && t.their_picture()
                .is_some_and(|p| reddish(p) && p.width == 320 && p.height == 180)
    });
    // Bo draws Ann large: the full layer comes; small again: the small one
    let ann_id = b.other().unwrap().identity.clone();
    b.call
        .set_view_sizes([(ann_id.clone(), 1400.0)].into_iter().collect());
    b.until("Ann's picture at full size", |t| {
        t.their_picture()
            .is_some_and(|p| reddish(p) && p.width == 1280 && p.height == 720)
    });
    b.call
        .set_view_sizes([(ann_id.clone(), 600.0)].into_iter().collect());
    b.until("Ann's picture at the middle layer", |t| {
        t.their_picture().is_some_and(|p| p.width == 640)
    });
    a.until("Ann sees Bo's blue picture", |t| {
        t.their_picture().is_some_and(|p| bluish(p))
    });
    assert!(b.people.iter().find(|p| p.me).is_some_and(|p| p.camera));
    // pictures keep coming (the bar moves)
    let first = b.their_picture().unwrap().clone();
    b.until("Ann's picture changes", |t| {
        t.their_picture().is_some_and(|p| *p != first)
    });

    // Ann shares her screen (a green test picture): Bo sees it as a screen,
    // larger than video, next to her camera
    a.call.share_screen(Some(Share::Pattern([30, 200, 60])));
    let greenish = |p: &Picture| {
        let c = p.average();
        c[1] > 150 && c[0] < 100 && c[2] < 110
    };
    let ann_screen = screen_key(&ann_id);
    b.call.set_view_sizes(
        [(ann_id.clone(), 300.0), (ann_screen.clone(), 1800.0)]
            .into_iter()
            .collect(),
    );
    b.until("Bo sees Ann's screen", |t| {
        t.other().is_some_and(|p| p.screen && p.camera)
            && t.pictures
                .get(&ann_screen)
                .is_some_and(|p| greenish(p) && p.width == 1920 && p.height == 1080)
            && t.their_picture().is_some_and(|p| reddish(p))
    });
    // and she sees her own screen too, a smaller copy of what is sent
    let own_screen = screen_key(ME);
    a.until("Ann sees she is sharing, and what", |t| {
        t.people.iter().any(|p| p.me && p.screen)
            && t.pictures.get(&own_screen).is_some_and(|p| {
                greenish(p) && p.width == wb_voice::screen::PREVIEW_WIDTH && p.height == 540
            })
    });
    a.call.share_screen(None);
    b.until("Ann's screen is gone", |t| {
        t.other().is_some_and(|p| !p.screen) && !t.pictures.contains_key(&ann_screen)
    });
    a.until("and her own copy too", |t| {
        !t.pictures.contains_key(&own_screen)
    });
    assert!(b.their_picture().is_some(), "her camera stays");

    // Ann turns her camera off: her picture goes away for Bo
    a.call.set_camera(false);
    b.until("Ann's video is gone", |t| {
        t.other().is_some_and(|p| !p.camera) && t.their_picture().is_none()
    });
    a.until("and her own preview too", |t| !t.pictures.contains_key(ME));

    // Bo leaves with his camera still on: his picture goes away and stays away
    let bo_id = a.other().unwrap().identity.clone();
    assert!(a.pictures.contains_key(&bo_id));
    b.call.leave();
    a.until("only Ann is left", |t| t.people.len() == 1);
    a.until("Bo's picture is gone", |t| !t.pictures.contains_key(&bo_id));
    let settle = Instant::now() + Duration::from_secs(2);
    while Instant::now() < settle {
        a.until("still in the call", |_| true);
        assert!(
            !a.pictures.contains_key(&bo_id),
            "Bo's picture came back after he left"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    drop(a);
    drop(server);
    let _ = std::fs::remove_dir_all(&home);
}

/// A stand-in for whisper-cli: checks it was given a WAV with something in
/// it, notes the language it was asked for, and writes two parts (Korean)
/// where whisper.cpp writes its JSON (`-of <base>` -> <base>.json).
#[test]
fn a_person_is_in_a_huddle_from_one_device_at_a_time() {
    let Some(bin) = livekit_bin() else {
        eprintln!("skipped: livekit-server isn't installed (brew install livekit)");
        return;
    };
    let lk = start_livekit(&bin, "testkey", SECRET).expect("start livekit-server");
    let home = workboard_server::testing::temp_home("voice-one-device");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(
        home.join(workboard_server::LIVEKIT_FILE),
        json!({"url": format!("ws://127.0.0.1:{}", lk.port), "key": "testkey", "secret": SECRET})
            .to_string(),
    )
    .unwrap();
    let server = TestServer::start_in(&home);
    let workspace = json!({
        "workspace": "Team", "spaces": [], "tasks": [], "docs": [], "me": 1, "next_id": 1, "favorites": [],
        "members": [{"id": 1, "name": "Ann"}, {"id": 2, "name": "Bo"}],
        "channels": [{"id": 10, "name": "core", "kind": "Channel", "private": true, "members": [1, 2], "messages": []}],
        "extra": {"sync": {"stamps": {"1": 1, "2": 1, "10": 1}}}
    });
    let mut mac = App::start(
        server.port,
        SignIn {
            claim: Some(1),
            ..Default::default()
        },
    );
    mac.data = Some(workspace);
    mac.until("Ann is the owner", |a| a.role == Some(Role::Owner));
    mac.until("workspace on the server", |a| {
        a.data
            .as_ref()
            .is_some_and(|d| d["members"].as_array().is_some_and(|m| m.len() == 2))
    });
    let mut phone = App::start(
        server.port,
        SignIn {
            link_code: Some(mac.link_code()),
            ..Default::default()
        },
    );
    phone.until("Ann's phone signed in", |p| p.connected);
    let mut bo = App::start(
        server.port,
        SignIn {
            invite: Some(mac.invite(2)),
            ..Default::default()
        },
    );
    bo.until("Bo signed in", |b| b.connected);

    // Ann is in the huddle on the Mac, with Bo
    let mut on_mac = Talker::new(mac.call_token(10), 440.0);
    let mut b = Talker::new(bo.call_token(10), 660.0);
    on_mac.until("Ann joined on the Mac", |t| t.joined);
    b.until("Bo sees Ann", |t| {
        t.other().is_some_and(|p| p.name == "Ann")
    });

    // Ann joins from the phone: the Mac leaves the huddle and says why
    let mut on_phone = Talker::new(phone.call_token(10), 520.0);
    on_phone.until("Ann joined on the phone", |t| t.joined);
    assert_eq!(
        on_mac.until_left("the Mac leaves").as_deref(),
        Some(wb_voice::OTHER_DEVICE)
    );
    // Bo sees one Ann, and the phone sees Bo and not another Ann
    b.throughout("Bo sees Ann once", 3, |t| {
        t.people.iter().filter(|p| p.name == "Ann").count() <= 1
    });
    b.until("Bo sees Ann once", |t| {
        t.people.len() == 2 && t.other().is_some_and(|p| p.name == "Ann")
    });
    on_phone.until("the phone sees only Bo", |t| {
        t.people.len() == 2 && t.other().is_some_and(|p| p.name == "Bo")
    });
}

fn fake_whisper(dir: &std::path::Path) -> std::path::PathBuf {
    let script = dir.join("whisper-cli");
    std::fs::write(
        &script,
        r#"#!/bin/sh
# held while the test looks at what shows meanwhile
while [ -e "$(dirname "$0")/whisper-hold" ]; do sleep 0.1; done
while [ $# -gt 0 ]; do
  case "$1" in
    -f) in="$2"; shift ;;
    -of) out="$2"; shift ;;
    -l) lang="$2"; shift ;;
  esac
  shift
done
size=$(wc -c < "$in")
[ "$size" -gt 32044 ] || { echo "only $size bytes" >&2; exit 1; }
echo "$lang $size" >> "$(dirname "$0")/whisper-runs"
cat > "$out.json" <<'J'
{"transcription": [
  {"offsets": {"from": 0, "to": 1500}, "text": " 안녕하세요"},
  {"offsets": {"from": 1500, "to": 3000}, "text": " 시작하죠"}
]}
J
"#,
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    script
}

/// The team's copy as the server saved it (at most a second after a change).
fn saved(home: &std::path::Path) -> Value {
    std::fs::read_to_string(home.join(workboard_server::WORKSPACE_FILE))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(Value::Null)
}

/// Waits until the team's saved copy satisfies `cond`; that copy.
fn until_saved(home: &std::path::Path, what: &str, cond: impl Fn(&Value) -> bool) -> Value {
    let mut team = Value::Null;
    let held = wait_until(Duration::from_secs(30), Duration::from_millis(100), || {
        team = saved(home);
        cond(&team)
    });
    assert!(held, "timed out waiting for: {}", what);
    team
}

/// The workspace's docs that are meeting notes.
fn meeting_docs(team: &Value) -> Vec<Value> {
    Some(team)
        .and_then(|d| d["docs"].as_array())
        .map(|d| {
            d.iter()
                .filter(|x| x["meeting_note"] == true)
                .cloned()
                .collect()
        })
        .unwrap_or_default()
}

fn messages_in(team: &Value, channel: u64) -> Vec<String> {
    messages_of(team, channel)
        .iter()
        .map(|x| x["text"].as_str().unwrap_or("").to_string())
        .collect()
}

/// The messages of conversation `channel`, as the team's copy has them.
fn messages_of(team: &Value, channel: u64) -> Vec<Value> {
    Some(team)
        .and_then(|d| d["channels"].as_array())
        .and_then(|cs| cs.iter().find(|c| c["id"] == channel))
        .and_then(|c| c["messages"].as_array())
        .cloned()
        .unwrap_or_default()
}

/// Posted by the workspace's own bot (under its default name) for `who`.
fn by_the_bot(m: &Value, who: u64) -> bool {
    m["workboard_bot"] == true && m["bot"] == wb_net::BOT_NAME && m["author"] == who
}

// Recording a huddle for meeting notes, for real: the server joins the
// call as the recorder (everyone in it sees that), records Ann (Bo is
// muted), and when it is stopped writes it down (a stand-in for
// whisper-cli), has the AI (a stand-in) sum it up, and puts the notes in a
// doc it links in the conversation. A second recording ends by itself when
// everyone leaves.
#[test]
#[cfg_attr(
    not(unix),
    ignore = "the whisper-cli stand-in is a shell script, which Windows can't run"
)]
fn a_recorded_huddle_becomes_meeting_notes() {
    let Some(bin) = livekit_bin() else {
        eprintln!("skipped: livekit-server isn't installed (brew install livekit)");
        return;
    };
    let lk = start_livekit(&bin, "testkey", SECRET).expect("start livekit-server");
    let home = workboard_server::testing::TempHome::new("notes");
    std::fs::create_dir_all(&*home).unwrap();
    std::fs::write(
        home.join(workboard_server::LIVEKIT_FILE),
        json!({"url": format!("ws://127.0.0.1:{}", lk.port), "key": "testkey", "secret": SECRET})
            .to_string(),
    )
    .unwrap();
    let model = home.join("model.bin");
    std::fs::write(&model, b"model").unwrap();
    std::fs::write(
        home.join(workboard_server::notes::WHISPER_FILE),
        json!({"command": fake_whisper(&home), "model": model}).to_string(),
    )
    .unwrap();
    workboard_server::testing::give_ai_key(&home);
    let ai = workboard_server::testing::FakeClaude::new(
        "## 요약\n회의를 시작하고 인사했다.|\n\n## 할 일\n- [ ] Ann: 보고서 쓰기",
    );
    let server = TestServer::start_with(
        &home,
        0,
        workboard_server::Options {
            ai: Some(workboard_server::testing::ai_setup(ai.clone(), 100)),
            record_alone: Duration::from_secs(1),
            ..Default::default()
        },
    );

    let workspace = json!({
        "workspace": "Team", "spaces": [], "tasks": [], "docs": [], "me": 1, "next_id": 1, "favorites": [],
        "members": [{"id": 1, "name": "Ann"}, {"id": 2, "name": "Bo"}],
        "channels": [{"id": 10, "name": "general", "kind": "Channel", "messages": []}],
        "extra": {
            // held in #general today (no time to go by: any time of the day)
            "meetings": [{"id": 50, "title": "Sync", "date": chrono::Local::now().date_naive().to_string(),
                "time": "", "attendees": [1, 2], "agenda": "", "notes": "", "channel": 10}],
            "sync": {"stamps": {"1": 1, "2": 1, "10": 1, "50": 1}}
        }
    });
    let mut ann = App::start(
        server.port,
        SignIn {
            claim: Some(1),
            ..Default::default()
        },
    );
    ann.data = Some(workspace);
    ann.until("Ann is the owner", |a| a.role == Some(Role::Owner));
    let mut bo = App::start(
        server.port,
        SignIn {
            invite: Some(ann.invite(2)),
            ..Default::default()
        },
    );
    bo.until("Bo signed in", |b| b.connected);

    let join = ann.call_token(10);
    assert!(ann.record, "the call token says the huddle can be recorded");
    let mut a = Talker::new(join, 440.0);
    let mut b = Talker::new(bo.call_token(10), 660.0);
    b.call.set_muted(true);
    a.until("Ann sees Bo", |t| t.other().is_some());

    ann.client.send(Msg::CallRecord {
        channel: 10,
        on: true,
        lang: "ko".into(),
    });
    let recorder = |t: &Talker| {
        t.people
            .iter()
            .any(|p| wb_net::is_recorder(&p.identity) && p.name == "녹음 중")
    };
    a.until("Ann sees the recording", recorder);
    b.until("Bo sees the recording", recorder);
    // the bot says so, naming who pressed it
    until_saved(&home, "the conversation says it is recorded", |t| {
        messages_of(t, 10).iter().any(|m| {
            m["text"] == "Ann님이 허들 녹음을 시작했습니다. 끝나면 회의록을 올리겠습니다."
                && by_the_bot(m, 1)
        })
    });
    // pressing it again changes nothing
    bo.client.send(Msg::CallRecord {
        channel: 10,
        on: true,
        lang: "ko".into(),
    });
    std::thread::sleep(Duration::from_secs(3));
    // whisper waits until the test has seen what shows meanwhile
    let hold = home.join("whisper-hold");
    std::fs::write(&hold, b"").unwrap();
    // anyone in the conversation may stop it
    bo.client.send(Msg::CallRecord {
        channel: 10,
        on: false,
        lang: String::new(),
    });
    a.until("the recorder left", |t| !recorder(t));
    // while it is written down the bot says so, for Ann (who pressed
    // Record), marked for the apps to show it turning
    let writing = |m: &Value| m["event"] == workboard_server::notes::WRITING_EVENT;
    let team = until_saved(&home, "the notes are said to be on the way", |t| {
        messages_of(t, 10).iter().any(writing)
    });
    let note = messages_of(&team, 10).into_iter().find(writing).unwrap();
    assert_eq!(
        note["text"],
        "녹음을 마쳤습니다. 회의록을 만드는 중입니다. 몇 분 걸립니다."
    );
    assert!(by_the_bot(&note, 1), "{}", note);
    std::fs::remove_file(&hold).unwrap();

    let team = until_saved(&home, "the meeting notes doc", |t| {
        !meeting_docs(t).is_empty()
    });
    let docs = meeting_docs(&team);
    assert_eq!(docs.len(), 1);
    let doc = &docs[0];
    let title = doc["title"].as_str().unwrap();
    assert!(title.starts_with("회의록: #general, "), "{}", title);
    let body = doc["body"].as_str().unwrap();
    assert!(
        body.starts_with("## 요약\n회의를 시작하고 인사했다."),
        "{}",
        body
    );
    assert!(
        body.contains("## 전체 기록\n\n[00:00] Ann: 안녕하세요 시작하죠"),
        "Ann said it all (Bo was muted): {}",
        body
    );
    assert_eq!(doc["owner"], 1);
    assert_eq!(doc["private"], false, "a public channel's notes are open");
    assert_eq!(doc["ai"], "notes", "listed on the Artifacts page");
    let id = doc["id"].as_u64().unwrap();
    let team = until_saved(&home, "the bot links the notes in the conversation", |t| {
        messages_of(t, 10).iter().any(|m| {
            let text = m["text"].as_str().unwrap_or("");
            text.contains(&format!("](workboard://doc/{})", id))
                && text.contains("회의를 시작하고 인사했다.")
                && by_the_bot(m, 1)
        })
    });
    // and they are with the meeting held there today
    assert_eq!(team["extra"]["meetings"][0]["docs"], json!([id]));
    // in the message that said they were on the way, which no longer turns
    let linked = messages_of(&team, 10)
        .into_iter()
        .find(|m| m["id"] == note["id"])
        .unwrap();
    assert!(
        linked["text"]
            .as_str()
            .unwrap()
            .starts_with("[회의록: #general, "),
        "{}",
        linked
    );
    assert!(linked.get("event").is_none(), "{}", linked);
    assert!(!messages_of(&team, 10).iter().any(writing));
    // the AI read the transcript; whisper was asked for Korean
    let asked = ai.asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 1);
    let prompt = asked[0]["messages"][0]["content"].as_str().unwrap();
    assert!(
        prompt.contains("[00:00] Ann: 안녕하세요 시작하죠"),
        "{}",
        prompt
    );
    assert!(prompt.contains("#general"));
    let runs = std::fs::read_to_string(home.join("whisper-runs")).unwrap();
    assert!(runs.starts_with("ko "), "{}", runs);
    // nothing of the recording is kept
    assert!(
        !home.join(workboard_server::notes::RECORDINGS_DIR).exists()
            || std::fs::read_dir(home.join(workboard_server::notes::RECORDINGS_DIR))
                .unwrap()
                .next()
                .is_none()
    );

    // again, and this time everyone leaves: the recording ends by itself
    ann.client.send(Msg::CallRecord {
        channel: 10,
        on: true,
        lang: "en".into(),
    });
    a.until("Ann sees the second recording", |t| {
        t.people
            .iter()
            .any(|p| wb_net::is_recorder(&p.identity) && p.name == "Recording")
    });
    std::thread::sleep(Duration::from_secs(2));
    drop(a);
    drop(b);
    let team = until_saved(&home, "the second meeting notes", |t| {
        meeting_docs(t).len() == 2
    });
    let second = meeting_docs(&team)
        .into_iter()
        .find(|d| d["id"] != id)
        .unwrap();
    assert!(second["title"]
        .as_str()
        .unwrap()
        .starts_with("Meeting notes: #general, "));
    drop(server);
}

// The call token says whether a huddle can be recorded, and a recording
// that can't start is turned down with why: no whisper on the server, no AI
// key in the workspace, or a conversation the person isn't in. No
// livekit-server needed: nothing joins a call.
#[test]
fn a_huddle_records_only_with_whisper_and_the_ai() {
    let home = workboard_server::testing::TempHome::new("norec");
    std::fs::create_dir_all(&*home).unwrap();
    std::fs::write(
        home.join(workboard_server::LIVEKIT_FILE),
        json!({"url": "ws://127.0.0.1:9", "key": "testkey", "secret": SECRET}).to_string(),
    )
    .unwrap();
    let server = TestServer::start_with(&home, 0, Default::default());
    let workspace = json!({
        "workspace": "Team", "spaces": [], "tasks": [], "docs": [], "me": 1, "next_id": 1, "favorites": [],
        "members": [{"id": 1, "name": "Ann"}, {"id": 2, "name": "Bo"}],
        "channels": [
            {"id": 10, "name": "general", "kind": "Channel", "messages": []},
            {"id": 11, "name": "secret", "kind": "Channel", "private": true, "members": [2], "messages": []}
        ],
        "extra": {"sync": {"stamps": {"1": 1, "2": 1, "10": 1, "11": 1}}}
    });
    let mut ann = App::start(
        server.port,
        SignIn {
            claim: Some(1),
            ..Default::default()
        },
    );
    ann.data = Some(workspace);
    ann.until("Ann is the owner", |a| a.role == Some(Role::Owner));
    ann.until("workspace on the server", |a| {
        a.data
            .as_ref()
            .is_some_and(|d| d["channels"].as_array().is_some_and(|c| c.len() == 2))
    });
    let record = |ann: &mut App, channel: u64, why: &str| {
        ann.denied.clear();
        ann.client.send(Msg::CallRecord {
            channel,
            on: true,
            lang: "en".into(),
        });
        let why = why.to_string();
        ann.until(&format!("turned down: {}", why), move |a| {
            a.denied.iter().any(|d| d.contains(&why))
        });
    };

    // no AI key yet
    ann.call_token(10);
    assert!(!ann.record);
    record(&mut ann, 10, "Settings > AI");

    // the owner sets one: whisper is still missing
    ann.client.send(Msg::SetAiKey {
        key: workboard_server::testing::TEST_AI_KEY.into(),
    });
    record(&mut ann, 10, "whisper isn't set up");

    let model = home.join("model.bin");
    std::fs::write(&model, b"model").unwrap();
    std::fs::write(
        home.join(workboard_server::notes::WHISPER_FILE),
        json!({"command": "/bin/false", "model": model}).to_string(),
    )
    .unwrap();
    ann.call_token(10);
    assert!(ann.record, "voice, the AI and whisper are all there");

    record(&mut ann, 11, "not in that conversation");
    drop(server);
}

// A server stopped while writing meeting notes loses the recording: when it
// starts again, the "Writing the meeting notes" messages it left say so (in
// the language they were written in) and no longer turn. Other messages
// stay as they were. No livekit-server needed.
#[test]
fn notes_lost_in_a_restart_say_so() {
    use workboard_server::notes::{say, LOST_TEXT, WRITING_EVENT, WRITING_TEXT};
    let home = workboard_server::testing::TempHome::new("lostnotes");
    std::fs::create_dir_all(&*home).unwrap();
    let msg = |id: u64, author: u64, text: &str, event: Option<&str>| {
        let mut m = json!({
            "id": id, "author": author, "text": text, "ts": 1_700_000_000, "reactions": [],
            "replies": [], "saved": false, "task": null, "post_title": null, "post_type": "",
            "pinned": false, "call": null,
        });
        if let Some(e) = event {
            m["event"] = json!(e);
        }
        m
    };
    let workspace = json!({
        "workspace": "Team", "spaces": [], "tasks": [], "docs": [], "me": 1, "next_id": 1, "favorites": [],
        "members": [{"id": 1, "name": "Ann"}, {"id": 2, "name": "Bo"}],
        "channels": [{"id": 10, "name": "general", "kind": "Channel", "messages": [
            msg(100, 1, &say("ko", WRITING_TEXT), Some(WRITING_EVENT)),
            msg(101, 2, WRITING_TEXT, Some(WRITING_EVENT)),
            msg(102, 2, "Joined the workspace.", Some("joined")),
        ]}],
        "extra": {"sync": {"stamps": {"1": 1, "2": 1, "10": 1, "100": 1, "101": 1, "102": 1}}}
    });
    std::fs::write(
        home.join(workboard_server::WORKSPACE_FILE),
        workspace.to_string(),
    )
    .unwrap();
    let server = TestServer::start_with(&home, 0, Default::default());
    let team = until_saved(&home, "the lost notes are said to be lost", |t| {
        !messages_of(t, 10)
            .iter()
            .any(|m| m["event"] == WRITING_EVENT)
    });
    let by_id = |id: u64| {
        messages_of(&team, 10)
            .into_iter()
            .find(|m| m["id"] == id)
            .unwrap()
    };
    assert_eq!(by_id(100)["text"], say("ko", LOST_TEXT));
    assert_eq!(by_id(100)["author"], 1);
    assert_eq!(by_id(101)["text"], LOST_TEXT);
    assert_eq!(by_id(102)["event"], "joined");
    assert_eq!(by_id(102)["text"], "Joined the workspace.");
    drop(server);
}

/// A call token straight from the LiveKit key, without a workboard-server.
fn direct_token(lk_port: u16, identity: &str, name: &str) -> Join {
    let cfg = workboard_server::LiveKitCfg {
        url: format!("ws://127.0.0.1:{}", lk_port),
        key: "testkey".into(),
        secret: SECRET.into(),
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    Join {
        url: cfg.url.clone(),
        token: workboard_server::call_token(&cfg, "wb-reconnect", identity, name, now),
    }
}

// After a network change or sleep the call connects again from scratch and
// LiveKit sends your tracks again under new ids. Muting, turning the camera
// off and stopping a share still work afterwards: before, they acted on the
// old tracks, which were gone (the button said muted while the others still
// heard you, and your last picture stayed frozen for them).
#[test]
fn mute_camera_and_screen_still_work_after_a_full_reconnect() {
    let Some(bin) = livekit_bin() else {
        eprintln!("skipped: livekit-server isn't installed (brew install livekit)");
        return;
    };
    let lk = start_livekit(&bin, "testkey", SECRET).expect("start livekit-server");
    let mut a = Talker::with_video(direct_token(lk.port, "1-rc", "Ann"), 440.0, [220, 30, 30]);
    let mut b = Talker::new(direct_token(lk.port, "2-rc", "Bo"), 660.0);
    a.until("Ann joined", |t| t.joined);
    b.until("Bo hears Ann", |t| {
        t.other().is_some_and(|p| p.name == "Ann" && p.heard > 0.02)
    });
    a.call.set_camera(true);
    a.call.share_screen(Some(Share::Pattern([30, 200, 60])));
    let ann = screen_key("1-rc");
    b.until("Bo sees Ann's camera and screen", |t| {
        t.other().is_some_and(|p| p.camera && p.screen)
            && t.pictures.contains_key("1-rc")
            && t.pictures.contains_key(&ann)
    });

    a.call.simulate_full_reconnect();
    // Bo loses Ann for a moment, then has her back with everything
    a.throughout("Ann reconnecting", 4, |_| true);
    b.until("Ann back with sound, camera and screen", |t| {
        t.other()
            .is_some_and(|p| p.heard > 0.02 && p.camera && p.screen && !p.muted)
            && t.pictures.contains_key("1-rc")
            && t.pictures.contains_key(&ann)
    });

    a.call.set_muted(true);
    b.until("Bo sees Ann muted and silent", |t| {
        t.other().is_some_and(|p| p.muted && p.heard < 0.005)
    });
    a.until("Ann sees herself muted", |t| {
        t.people.iter().any(|p| p.me && p.muted)
    });
    a.call.set_muted(false);
    b.until("Ann heard again", |t| {
        t.other().is_some_and(|p| !p.muted && p.heard > 0.02)
    });
    a.call.share_screen(None);
    b.until("Ann's screen is gone", |t| {
        t.other().is_some_and(|p| !p.screen) && !t.pictures.contains_key(&ann)
    });
    a.call.set_camera(false);
    b.until("Ann's camera is gone", |t| {
        t.other().is_some_and(|p| !p.camera) && !t.pictures.contains_key("1-rc")
    });
}

/// A way to livekit at `to` that takes `late` longer than the direct one:
/// what the call says to the server is passed on that much later.
fn slow_way(to: u16, late: Duration) -> u16 {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let pass = |mut from: std::net::TcpStream, mut to: std::net::TcpStream, late: Duration| {
        std::thread::spawn(move || {
            let mut buf = [0u8; 16 * 1024];
            while let Ok(n @ 1..) = from.read(&mut buf) {
                std::thread::sleep(late);
                if to.write_all(&buf[..n]).is_err() {
                    break;
                }
            }
            let _ = to.shutdown(std::net::Shutdown::Both);
        });
    };
    std::thread::spawn(move || {
        for client in listener.incoming().flatten() {
            let Ok(server) = std::net::TcpStream::connect(("127.0.0.1", to)) else {
                return;
            };
            pass(
                client.try_clone().unwrap(),
                server.try_clone().unwrap(),
                late,
            );
            pass(server, client, Duration::ZERO);
        }
    });
    port
}

// Leaving while still joining wasn't taken in until the join was done: the
// call left then came into the huddle after all, and put out the new one
// ("You joined this huddle on another device").
#[test]
fn leaving_while_joining_and_joining_again_at_once_stays_in() {
    let Some(bin) = livekit_bin() else {
        eprintln!("skipped: livekit-server isn't installed (brew install livekit)");
        return;
    };
    let lk = start_livekit(&bin, "testkey", SECRET).expect("start livekit-server");
    let mut bo = Talker::new(direct_token(lk.port, "2-mac", "Bo"), 660.0);
    bo.until("Bo joined", |t| t.joined);
    // the first join reaches the server later than the second
    let slow = slow_way(lk.port, Duration::from_millis(700));
    let gone = Talker::new(direct_token(slow, "1-mac", "Ann"), 440.0);
    std::thread::sleep(Duration::from_millis(150));
    drop(gone);
    let mut ann = Talker::new(direct_token(lk.port, "1-mac", "Ann"), 440.0);
    ann.until("Ann joined again", |t| t.joined && t.other().is_some());
    // (fails with "left the call" when put out)
    ann.throughout("Ann stays in", 4, |t| t.other().is_some());
}

// What is asked while joining still happens once joined.
#[test]
fn a_mute_asked_while_joining_is_kept() {
    let Some(bin) = livekit_bin() else {
        eprintln!("skipped: livekit-server isn't installed (brew install livekit)");
        return;
    };
    let lk = start_livekit(&bin, "testkey", SECRET).expect("start livekit-server");
    let mut bo = Talker::new(direct_token(lk.port, "2-mac", "Bo"), 660.0);
    bo.until("Bo joined", |t| t.joined);
    let mut ann = Talker::new(direct_token(lk.port, "1-mac", "Ann"), 440.0);
    ann.call.set_muted(true);
    ann.call.raise_hand(true);
    ann.until("Ann joined, muted", |t| {
        t.joined && t.people.iter().any(|p| p.me && p.muted && p.hand)
    });
    bo.until("Bo sees Ann muted", |t| t.other().is_some_and(|p| p.muted));
}
