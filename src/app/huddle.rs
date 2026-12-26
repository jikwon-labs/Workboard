// Voice huddles inside the app (stage 3). When the workspace is on a server,
// the Huddle button joins the conversation's LiveKit room: the server hands
// out a token for it, wb_voice runs the call, and a card like a call window
// (huddle/panel.rs) shows everyone's tiles, who is speaking, mute and leave. Without a server the Huddle button opens
// a browser call as before (see together.rs). Video (stage 4): the Video
// button sends the camera, and everyone's pictures show above the bar.
// Share screen offers the displays and windows to share (after the Screen
// Recording permission); a shared screen shows large, with its sharer's name,
// for everyone else. How large each picture is drawn goes to the call, which
// asks the server for the video layer that fits (wb_voice::quality).

use super::*;
use std::collections::HashMap;

mod panel;
pub(super) use panel::{clock_info, paint_headphones, panel_frame, Sizes, PANEL_BG, REACTION_SECS};
use wb_voice::{
    screen_key, screen_owner, Audio, Call, Event as VoiceEvent, Join, Person, Picture,
    ScreenTrouble, Share, Source, SourceKind, Video, ME,
};

/// Where screens to share come from: macOS, or a made-up list in tests.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum ScreenEnv {
    System,
    Fake { allowed: bool, sources: Vec<Source> },
}

impl ScreenEnv {
    fn allowed(&self) -> bool {
        match self {
            ScreenEnv::System => wb_voice::screen::allowed(),
            ScreenEnv::Fake { allowed, .. } => *allowed,
        }
    }

    /// Ask for the permission (macOS shows its request only the first time).
    fn ask(&self) -> bool {
        match self {
            ScreenEnv::System => wb_voice::screen::ask(),
            ScreenEnv::Fake { allowed, .. } => *allowed,
        }
    }

    fn sources(&self) -> Result<Vec<Source>, ScreenTrouble> {
        match self {
            ScreenEnv::System => wb_voice::screen::sources(),
            ScreenEnv::Fake { allowed: false, .. } => Err(ScreenTrouble::NotAllowed),
            ScreenEnv::Fake { sources, .. } => Ok(sources.clone()),
        }
    }

    fn open_settings(&self) {
        if *self == ScreenEnv::System {
            wb_voice::screen::open_settings();
        }
    }
}

fn test_screens() -> ScreenEnv {
    ScreenEnv::Fake {
        allowed: true,
        sources: vec![
            Source {
                kind: SourceKind::Display,
                id: 1,
                name: "Test display".into(),
                main: true,
            },
            Source {
                kind: SourceKind::Window,
                id: 7,
                name: "Notes: Plan".into(),
                main: false,
            },
        ],
    }
}

/// The green of huddles: the Join button, and the headphones in the
/// sidebar by a huddle going on.
pub(super) const HUDDLE_GREEN: Color32 = Color32::from_rgb(0x00, 0x88, 0x44);

/// The `call` field of a chat message announcing an in-app huddle.
pub(super) const HUDDLE_PREFIX: &str = "workboard-huddle:";

/// How long to wait for the server's answer to joining a huddle.
pub(super) const HUDDLE_JOIN_SECS: u64 = 15;

pub struct HuddleRt {
    /// The conversation whose huddle this computer is in (or joining).
    pub(super) channel: Option<u64>,
    /// Asked the server for a token, waiting for it.
    pub(super) waiting: bool,
    /// When the token was asked for (gives up after HUDDLE_JOIN_SECS).
    pub(super) asked: Option<web_time::Instant>,
    /// Started here: post "Started a huddle" once the server lets us in.
    pub(super) announce: bool,
    pub(super) token: Option<Join>,
    pub(super) call: Option<Call>,
    pub(super) joined: bool,
    /// When the huddle began, on this computer's clock (set on joining):
    /// its timer counts from here.
    pub(super) since: Option<web_time::Instant>,
    pub(super) muted: bool,
    /// The others' sound is off (Turn off sound); the microphone goes off
    /// with it and back to `muted_before_deafen` when it comes back on.
    pub(super) deafened: bool,
    pub(super) muted_before_deafen: bool,
    pub(super) people: Vec<Person>,
    /// When each of the others who left did: someone back within
    /// `BACK_SECS` (a connection that dropped, theirs or yours) didn't
    /// come in anew, so no sound plays for them.
    pub(super) left_at: HashMap<String, web_time::Instant>,
    /// Microphone and speakers; tests send a tone instead.
    pub(super) audio: Audio,
    /// Sending video.
    pub(super) camera: bool,
    /// The camera; tests send a colored picture instead.
    pub(super) video: Video,
    /// Latest picture of everyone sending video (identity, or ME), and
    /// whether it still has to go to the screen.
    pub(super) pictures: HashMap<String, (std::sync::Arc<Picture>, bool)>,
    pub(super) textures: HashMap<String, egui::TextureHandle>,
    /// The video shown large (clicked), if any.
    pub(super) focus: Option<String>,
    /// The screen or window being shared from here.
    pub(super) screen: Option<Share>,
    /// The "Share your screen" chooser is open.
    pub(super) share_menu: bool,
    /// What the chooser offers (filled when it opens).
    pub(super) screen_sources: Vec<Source>,
    /// Why the chooser can't offer anything: no permission, or a message.
    pub(super) screen_problem: Option<ScreenTrouble>,
    pub(super) screen_env: ScreenEnv,
    /// Pressed "Open System Settings" (for tests).
    pub(super) opened_settings: bool,
    /// How wide (physical pixels) each picture was drawn, as last told to the call.
    pub(super) views: HashMap<String, f32>,
    /// How wide each shared screen was drawn in the screens' own window
    /// (popout.rs), told to the call with the stage's.
    pub(super) screen_views: HashMap<String, f32>,
    /// Where the bar goes over the conversation's message box, set by Chat
    /// when it draws one: the pass it was drawn in, and the box's left and
    /// right and the top of its Message / Post / Ask tabs.
    pub(super) dock: Option<(u64, Rect)>,
    /// Where the bar was dragged to (the middle of its bottom edge); None:
    /// its usual place. Kept for the next huddle while the app runs.
    pub(super) place: Option<egui::Pos2>,
    /// Where the bar was when the drag going on began: it follows the
    /// pointer from there, so the spot it was picked up by stays under it.
    pub(super) grabbed_at: Option<egui::Pos2>,
    /// The window less the top bar and the rail, as drawn this frame (the
    /// pass): a dragged bar stays on it, off the rail's dark strip and the
    /// window buttons.
    pub(super) page: Option<(u64, Rect)>,
    /// Your hand is raised.
    pub(super) hand: bool,
    /// Reactions showing over their sender's tile: (tile key, emoji, when).
    pub(super) reactions: Vec<(String, String, web_time::Instant)>,
    /// The menu open over the buttons, if any.
    pub(super) menu: Option<HuddleMenu>,
    /// The microphones and speakers the call listed, and the ones picked
    /// (None: the first, the system's).
    pub(super) mics: Vec<wb_voice::Device>,
    pub(super) speakers: Vec<wb_voice::Device>,
    pub(super) mic: Option<String>,
    pub(super) speaker: Option<String>,
    /// The cameras there are (listed when their menu opens) and the one
    /// picked (None: the first).
    pub(super) cameras: Vec<String>,
    pub(super) camera_pick: Option<String>,
    /// Background noise is taken out of the microphone's sound (Noise
    /// reduction in its menu). On until turned off; this computer remembers.
    pub(super) noise_reduction: bool,
    /// The server can record this huddle into meeting notes (its token said so).
    pub(super) can_record: bool,
    /// The server's recorder is in the call (`wb_net::RECORDER_IDENTITY`):
    /// it is being recorded. The recorder isn't among `people`.
    pub(super) recording: bool,
    /// Record or Stop recording was pressed and the recorder hasn't come or
    /// gone yet: what was asked for, and when.
    pub(super) record_want: Option<(bool, web_time::Instant)>,
}

/// How long Record or Stop recording shows as pressed without the server's
/// recorder coming or going.
const RECORD_WAIT_SECS: u64 = 15;

/// Someone who left and is back within this long only lost their connection.
const BACK_SECS: u64 = 15;

/// The menus over the huddle's buttons.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum HuddleMenu {
    /// Microphones and speakers (the microphone's arrow).
    Devices,
    /// Cameras (the camera's arrow).
    Cameras,
    Reactions,
}

/// What this computer remembers for its huddles.
#[derive(serde::Serialize, serde::Deserialize)]
struct HuddleSettings {
    noise_reduction: bool,
}

fn settings_path() -> std::path::PathBuf {
    crate::model::Data::dir().join("huddle-settings.json")
}

impl Default for HuddleRt {
    fn default() -> Self {
        HuddleRt {
            channel: None,
            waiting: false,
            asked: None,
            announce: false,
            token: None,
            call: None,
            joined: false,
            since: None,
            muted: false,
            deafened: false,
            muted_before_deafen: false,
            people: vec![],
            left_at: HashMap::new(),
            audio: if cfg!(test) {
                Audio::Tone(440.0)
            } else {
                Audio::Platform
            },
            camera: false,
            // WORKBOARD_TEST_VIDEO=1: a colored test picture instead of the camera
            // (to check video on a computer without a camera)
            video: if cfg!(test) || std::env::var("WORKBOARD_TEST_VIDEO").is_ok_and(|v| v == "1") {
                Video::Pattern([200, 60, 60])
            } else {
                Video::Camera
            },
            pictures: HashMap::new(),
            textures: HashMap::new(),
            focus: None,
            screen: None,
            share_menu: false,
            screen_sources: vec![],
            screen_problem: None,
            screen_env: if cfg!(test) {
                test_screens()
            } else {
                ScreenEnv::System
            },
            opened_settings: false,
            views: HashMap::new(),
            screen_views: HashMap::new(),
            can_record: false,
            recording: false,
            record_want: None,
            dock: None,
            place: None,
            grabbed_at: None,
            page: None,
            hand: false,
            reactions: vec![],
            menu: None,
            mics: vec![],
            speakers: vec![],
            mic: None,
            speaker: None,
            cameras: vec![],
            camera_pick: None,
            noise_reduction: true,
        }
    }
}

impl HuddleRt {
    /// Takes in who is in the huddle now (without the recorder); true when
    /// someone else came in since the last time. The first list is who was
    /// there already, so nobody in it counts.
    pub(super) fn take_people(&mut self, people: Vec<Person>, now: web_time::Instant) -> bool {
        let before = std::mem::replace(&mut self.people, people);
        let back = std::time::Duration::from_secs(BACK_SECS);
        self.left_at.retain(|_, at| now.duration_since(*at) < back);
        let mut came = false;
        for p in self.people.iter().filter(|p| !p.me) {
            let was_here = before.iter().any(|b| b.identity == p.identity);
            let only_dropped = self.left_at.remove(&p.identity).is_some();
            came |= !was_here && !only_dropped;
        }
        for b in before.iter().filter(|b| !b.me) {
            if !self.people.iter().any(|p| p.identity == b.identity) {
                self.left_at.insert(b.identity.clone(), now);
            }
        }
        came && !before.is_empty()
    }

    /// As this computer left it.
    pub(super) fn saved() -> Self {
        let saved = wb_fs::read_to_string(settings_path())
            .ok()
            .and_then(|s| serde_json::from_str::<HuddleSettings>(&s).ok());
        HuddleRt {
            noise_reduction: saved.is_none_or(|s| s.noise_reduction),
            ..Default::default()
        }
    }

    /// Someone's video (or screen) stopped.
    pub(super) fn drop_picture(&mut self, id: &str) {
        self.pictures.remove(id);
        self.textures.remove(id);
    }
}

/// When the huddle began, on this computer's clock: `started_ms` ago (the
/// room's start on the server's clock, ms since 1970) from `now`, or `now`
/// when the server doesn't say or its clock is ahead of this one's.
pub(super) fn began_at(
    started_ms: Option<i64>,
    now_ms: i64,
    now: web_time::Instant,
) -> web_time::Instant {
    let ago = started_ms.map_or(0, |t| (now_ms - t).max(0)) as u64;
    now.checked_sub(std::time::Duration::from_millis(ago))
        .unwrap_or(now)
}

/// A call's length as call windows show it: "00:05", "12:34", "1:02:03".
pub(super) fn call_clock(secs: u64) -> String {
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    if h > 0 {
        format!("{}:{:02}:{:02}", h, m, s)
    } else {
        format!("{:02}:{:02}", m, s)
    }
}

/// A card this new counts as going on even with nobody in the huddle yet:
/// it can arrive before the server's word that the one who started it is in.
pub(super) const HUDDLE_CARD_GRACE_SECS: i64 = 10;

pub(super) fn huddle_channel(link: &str) -> Option<u64> {
    link.strip_prefix(HUDDLE_PREFIX)?.parse().ok()
}

impl App {
    /// In-app huddles need a signed-in server connection.
    pub(super) fn huddles_on_server(&self) -> bool {
        self.on_server() && self.sync_rt.net_status == Some(wb_net::Status::Connected)
    }

    /// Tell the server which huddle I'm in when that changed, and again on
    /// every new connection (`Msg::CallIn`), so teammates' sidebars show it.
    pub(super) fn call_in_tick(&mut self) {
        if self.sync_rt.net_status != Some(wb_net::Status::Connected) {
            return;
        }
        let want = self.huddle.channel.filter(|_| self.huddle.joined);
        if want == self.sync_rt.call_told {
            return;
        }
        // (no connection in tests: what would go is kept all the same)
        if let Some(net) = &self.sync_rt.net {
            net.send(wb_net::Msg::CallIn { channel: want });
        }
        self.sync_rt.call_told = want;
    }

    /// Who is in the huddle of conversation `ch`, as the server says, and
    /// everyone in it with me while I'm in it here (phones included, which
    /// don't tell the server). Empty: no huddle going on there.
    pub(in crate::app) fn huddle_members_in(&self, ch: u64) -> Vec<u64> {
        let mut out: Vec<u64> = vec![];
        if self.huddle.joined && self.huddle.channel == Some(ch) {
            out.push(self.data.me);
            out.extend(self.huddle.people.iter().filter_map(|p| p.member()));
        }
        for c in self.sync_rt.calls.iter().flatten() {
            if c.channel == Some(ch) {
                out.extend(&c.members);
            }
        }
        let mut seen = std::collections::HashSet::new();
        out.retain(|m| seen.insert(*m));
        out
    }

    /// Whether the huddle that card `msg` in conversation `ch` started is
    /// over: a later card there started another one, or the server says
    /// nobody is in it. While the server's list isn't here (not connected,
    /// an older server) the newest card counts as going on.
    pub(in crate::app) fn huddle_over(&self, ch: u64, msg: u64, ts: i64) -> bool {
        let newest = self
            .data
            .channels
            .iter()
            .find(|c| c.id == ch)
            .and_then(|c| {
                c.messages
                    .iter()
                    .filter(|m| m.call.as_deref().and_then(huddle_channel) == Some(ch))
                    .max_by_key(|m| (m.ts, m.id))
            });
        if newest.is_some_and(|m| m.id != msg) {
            return true;
        }
        self.huddle.channel != Some(ch)
            && self.sync_rt.calls.is_some()
            && self.huddle_members_in(ch).is_empty()
            && now_ts() - ts >= HUDDLE_CARD_GRACE_SECS
    }

    /// The huddle `member` is in: `Some(Some(ch))` in conversation `ch`,
    /// `Some(None)` in one I can't see, None in none.
    pub(in crate::app) fn huddle_of(&self, member: u64) -> Option<Option<u64>> {
        if self.huddle.joined {
            let here = member == self.data.me
                || self
                    .huddle
                    .people
                    .iter()
                    .any(|p| p.member() == Some(member));
            if here {
                return Some(self.huddle.channel);
            }
        }
        let calls = self.sync_rt.calls.as_deref().unwrap_or_default();
        let has = |c: &&wb_net::LiveCall| c.members.contains(&member);
        let seen = calls.iter().filter(has).find(|c| c.channel.is_some());
        seen.or_else(|| calls.iter().find(has)).map(|c| c.channel)
    }

    /// Start a huddle in a conversation and tell everyone in it.
    pub(super) fn start_huddle(&mut self, ch: u64) {
        let already = self.huddle.channel == Some(ch);
        if !already && self.huddles_on_server() {
            // a conversation made a moment ago goes to the server first (the
            // copy is sent before the call request), so the server knows it
            self.sync_note_change();
            self.write_shared();
        }
        self.join_huddle(ch);
        if already || self.huddle.channel != Some(ch) {
            return;
        }
        // the "Started a huddle" card goes out when the token comes (huddle_token)
        self.huddle.announce = true;
        self.section = Section::Chat;
        self.chat.open = Some(ch);
    }

    /// Tell everyone in the conversation that a huddle started.
    fn post_huddle_card(&mut self, ch: u64) {
        let id = self.data.new_id();
        let me = self.data.me;
        if let Some(c) = self.data.channels.iter_mut().find(|c| c.id == ch) {
            c.messages.push(Message {
                goal: None,
                github: None,
                event: None,
                poll: None,
                votes: Default::default(),
                edited: None,
                imported: None,
                preview: None,
                forwarded: None,
                thread_of: None,
                copy_of: None,
                bot: None,
                workboard_bot: false,
                mentions: vec![],
                attachments: vec![],
                id,
                author: me,
                text: "Started a huddle".into(),
                ts: now_ts(),
                reactions: vec![],
                replies: vec![],
                saved: false,
                task: None,
                post_title: None,
                post_type: String::new(),
                pinned: false,
                call: Some(format!("{}{}", HUDDLE_PREFIX, ch)),
            });
            c.last_read = now_ts();
        }
        self.dirty = true;
    }

    /// Join the huddle of a conversation (leaving any other one).
    pub(super) fn join_huddle(&mut self, ch: u64) {
        if self.huddle.channel == Some(ch) {
            return;
        }
        if !self.huddles_on_server() {
            let has_server = self.on_server();
            self.toast(if has_server {
                    tr("Huddles go through the team's server, and it can't be reached right now. Try again once it's connected.")
                } else {
                    tr("Huddles need the team's server. Connect in Work together.")
                }
                );
            return;
        }
        let (audio, video) = (self.huddle.audio, self.huddle.video);
        let screen_env = self.huddle.screen_env.clone();
        let (mic, speaker, camera_pick) = self.huddle_devices();
        let noise_reduction = self.huddle.noise_reduction;
        let place = self.huddle.place;
        self.huddle = HuddleRt {
            channel: Some(ch),
            waiting: true,
            asked: Some(web_time::Instant::now()),
            audio,
            video,
            screen_env,
            mic,
            speaker,
            camera_pick,
            noise_reduction,
            place,
            ..Default::default()
        };
        self.access_request(wb_net::Msg::CallJoin { channel: ch });
    }

    pub(super) fn leave_huddle(&mut self) {
        let (audio, video) = (self.huddle.audio, self.huddle.video);
        let screen_env = self.huddle.screen_env.clone();
        let (mic, speaker, camera_pick) = self.huddle_devices();
        let noise_reduction = self.huddle.noise_reduction;
        let place = self.huddle.place;
        self.huddle = HuddleRt {
            audio,
            video,
            screen_env,
            mic,
            speaker,
            camera_pick,
            noise_reduction,
            place,
            ..Default::default()
        };
    }

    /// The microphone, speaker and camera picked (kept for the next huddle).
    fn huddle_devices(&self) -> (Option<String>, Option<String>, Option<String>) {
        (
            self.huddle.mic.clone(),
            self.huddle.speaker.clone(),
            self.huddle.camera_pick.clone(),
        )
    }

    /// Take background noise out of the microphone's sound, or stop; kept
    /// for the next huddles, also after a restart.
    fn set_noise_reduction(&mut self, on: bool) {
        self.huddle.noise_reduction = on;
        if let Some(c) = &self.huddle.call {
            c.reduce_noise(on);
        }
        if self.persist {
            let saved = HuddleSettings {
                noise_reduction: on,
            };
            if let Ok(s) = serde_json::to_string_pretty(&saved) {
                let _ = crate::model::write_file_atomic(&settings_path(), s.as_bytes());
            }
        }
    }

    pub(super) fn set_huddle_hand(&mut self, up: bool) {
        self.huddle.hand = up;
        if let Some(c) = &self.huddle.call {
            c.raise_hand(up);
        }
    }

    /// Send a reaction; it shows over your own tile at once.
    pub(super) fn huddle_react(&mut self, emoji: String) {
        if let Some(c) = &self.huddle.call {
            c.react(&emoji);
        }
        self.add_reaction(ME.to_string(), emoji);
    }

    fn add_reaction(&mut self, key: String, emoji: String) {
        let now = web_time::Instant::now();
        self.huddle
            .reactions
            .retain(|(_, _, at)| now.duration_since(*at).as_secs_f32() < REACTION_SECS);
        // a burst of clicks shows a few, not a column
        if self
            .huddle
            .reactions
            .iter()
            .filter(|(k, _, _)| *k == key)
            .count()
            < 6
        {
            self.huddle.reactions.push((key, emoji, now));
        }
    }

    /// Opens (or closes, with None) a menu over the huddle's buttons; the
    /// devices' menus list what is there now.
    fn set_huddle_menu(&mut self, m: Option<HuddleMenu>) {
        match m {
            Some(HuddleMenu::Devices) => {
                if let Some(c) = &self.huddle.call {
                    c.list_devices();
                }
            }
            Some(HuddleMenu::Cameras) => {
                self.huddle.cameras = wb_voice::cameras(self.huddle.video);
            }
            _ => {}
        }
        self.huddle.menu = m;
    }

    /// Open the "Share your screen" chooser: ask for the Screen Recording
    /// permission if needed, then list the displays and windows.
    pub(super) fn open_share_menu(&mut self) {
        // the web app: the browser shows its own chooser of screens,
        // windows and tabs, and asks for nothing ahead of it
        #[cfg(all(target_arch = "wasm32", not(test)))]
        if self.huddle.screen_env == ScreenEnv::System {
            return self.set_huddle_screen(Some(Share::Display(0)));
        }
        self.huddle.share_menu = true;
        self.huddle.screen_problem = None;
        self.huddle.screen_sources.clear();
        let env = self.huddle.screen_env.clone();
        if !env.allowed() && !env.ask() {
            self.huddle.screen_problem = Some(ScreenTrouble::NotAllowed);
            return;
        }
        match env.sources() {
            Ok(list) => self.huddle.screen_sources = list,
            Err(e) => self.huddle.screen_problem = Some(e),
        }
    }

    /// Share a screen or window (or stop with None).
    pub(super) fn set_huddle_screen(&mut self, share: Option<Share>) {
        self.huddle.screen = share;
        self.huddle.share_menu = false;
        if let Some(c) = &self.huddle.call {
            c.share_screen(share);
        }
    }

    pub(super) fn set_huddle_camera(&mut self, on: bool) {
        self.huddle.camera = on;
        if let Some(c) = &self.huddle.call {
            c.set_camera(on);
        }
    }

    pub(super) fn set_huddle_muted(&mut self, muted: bool) {
        self.huddle.muted = muted;
        if let Some(c) = &self.huddle.call {
            c.set_muted(muted);
        }
        // talking to the others means hearing them: the sound comes back on
        if !muted && self.huddle.deafened {
            self.huddle.deafened = false;
            if let Some(c) = &self.huddle.call {
                c.set_deafened(false);
            }
        }
    }

    /// Turn the others' sound off, or back on. Off mutes the microphone too
    /// (no one's answer would be heard); back on puts it back as it was.
    pub(super) fn set_huddle_deafened(&mut self, deafened: bool) {
        if self.huddle.deafened == deafened {
            return;
        }
        self.huddle.deafened = deafened;
        if let Some(c) = &self.huddle.call {
            c.set_deafened(deafened);
        }
        if deafened {
            self.huddle.muted_before_deafen = self.huddle.muted;
            self.set_huddle_muted(true);
        } else {
            self.set_huddle_muted(self.huddle.muted_before_deafen);
        }
    }

    /// The server answered with a token.
    pub(super) fn huddle_token(&mut self, channel: u64, url: String, token: String, record: bool) {
        if self.huddle.channel == Some(channel) && self.huddle.waiting {
            self.huddle.waiting = false;
            self.huddle.can_record = record;
            self.huddle.token = Some(Join { url, token });
            if std::mem::take(&mut self.huddle.announce) {
                self.post_huddle_card(channel);
            }
        }
    }

    /// The server said no to this conversation's huddle (not in it, voice
    /// not set up...).
    pub(super) fn huddle_denied(&mut self, channel: u64) {
        if self.huddle.waiting && self.huddle.channel == Some(channel) {
            self.leave_huddle();
        }
    }

    /// A request was turned down without naming a conversation. Servers from
    /// before refusals named theirs answer a refused call_join this way, so
    /// while waiting for a huddle's token it's taken as that refusal, unless
    /// another request went out shortly before the call_join (the server
    /// answers in order, so the refusal could be that one's).
    pub(super) fn huddle_denied_unnamed(&mut self) {
        let Some(asked) = self.huddle.asked.filter(|_| self.huddle.waiting) else {
            return;
        };
        let other_first = self.sync_rt.other_asked.is_some_and(|t| {
            t <= asked && asked.duration_since(t) < std::time::Duration::from_secs(HUDDLE_JOIN_SECS)
        });
        if let Some(ch) = self.huddle.channel.filter(|_| !other_first) {
            self.huddle_denied(ch);
        }
    }

    /// Once per frame: start the call when the token is here, take in news.
    pub(super) fn huddle_tick(&mut self, ctx: Option<&egui::Context>) {
        crate::os::set_in_call(self.huddle.call.is_some());
        if self.huddle.waiting
            && self
                .huddle
                .asked
                .is_some_and(|t| t.elapsed() >= std::time::Duration::from_secs(HUDDLE_JOIN_SECS))
        {
            self.leave_huddle();
            self.toast(tr(
                "The server didn't answer, so the huddle didn't start. Try again in a moment.",
            ));
        } else if self.huddle.waiting {
            if let Some(c) = ctx {
                // come back to check even when nothing else happens
                c.request_repaint_after(std::time::Duration::from_secs(1));
            }
        }
        if self
            .huddle
            .record_want
            .is_some_and(|(_, t)| t.elapsed() >= std::time::Duration::from_secs(RECORD_WAIT_SECS))
        {
            self.huddle.record_want = None;
        }
        if let Some(join) = self.huddle.token.take() {
            let wake: wb_voice::Wake = match ctx {
                Some(c) => {
                    let c = c.clone();
                    std::sync::Arc::new(move || c.request_repaint())
                }
                None => std::sync::Arc::new(|| {}),
            };
            let call = Call::start(join, self.huddle.audio, self.huddle.video, wake);
            if self.huddle.muted {
                call.set_muted(true);
            }
            if self.huddle.deafened {
                call.set_deafened(true);
            }
            if self.huddle.camera {
                call.set_camera(true);
            }
            if self.huddle.screen.is_some() {
                call.share_screen(self.huddle.screen);
            }
            if let Some(id) = &self.huddle.mic {
                call.use_mic(id);
            }
            if let Some(id) = &self.huddle.speaker {
                call.use_speaker(id);
            }
            call.reduce_noise(self.huddle.noise_reduction);
            if self.huddle.camera_pick.is_some() {
                call.use_camera(self.huddle.camera_pick.clone());
            }
            self.huddle.views.clear();
            self.huddle.call = Some(call);
        }
        let events = self
            .huddle
            .call
            .as_ref()
            .map(|c| c.events())
            .unwrap_or_default();
        for e in events {
            match e {
                VoiceEvent::Joined { started_ms } => {
                    self.huddle.joined = true;
                    let now_ms = chrono::Utc::now().timestamp_millis();
                    self.huddle.since =
                        Some(began_at(started_ms, now_ms, web_time::Instant::now()));
                }
                VoiceEvent::People(p) => self.huddle_people(p),
                VoiceEvent::Trouble(why) => {
                    // so far only the camera says this: turn it back off
                    self.set_huddle_camera(false);
                    self.toast(why);
                }
                VoiceEvent::ScreenEnded(why) => {
                    self.huddle.screen = None;
                    match why {
                        // stopped from macOS's own controls
                        None => {}
                        Some(ScreenTrouble::NotAllowed) => {
                            self.huddle.share_menu = true;
                            self.huddle.screen_problem = Some(ScreenTrouble::NotAllowed);
                        }
                        Some(ScreenTrouble::Gone) => {
                            self.toast(tr(
                                "The screen or window you shared is gone, so sharing stopped.",
                            ));
                        }
                        Some(ScreenTrouble::Failed(m)) => {
                            self.toast(trf!("Screen sharing stopped: {}", m));
                        }
                    }
                }
                // yours showed when it was sent
                VoiceEvent::Reaction { identity, emoji } => {
                    if identity != ME {
                        self.add_reaction(identity, emoji);
                    }
                }
                VoiceEvent::Devices { mics, speakers } => {
                    self.huddle.mics = mics;
                    self.huddle.speakers = speakers;
                }
                VoiceEvent::DeviceTrouble(why) => self.toast(why),
                VoiceEvent::Left(why) => {
                    if let Some(why) = why {
                        self.toast(left_text(&why));
                    }
                    self.leave_huddle();
                }
            }
        }
        let pictures = self
            .huddle
            .call
            .as_ref()
            .map(|c| c.new_pictures())
            .unwrap_or_default();
        for (id, p) in pictures {
            match p {
                Some(p) => {
                    self.huddle.pictures.insert(id, (p, true));
                }
                None => self.huddle.drop_picture(&id),
            }
        }
        // the timer moves on each second, even when nothing else happens
        if let Some(c) = ctx {
            self.huddle_clock_repaint(c);
        }
        // reactions move until they are gone: a slow rise and fade, smooth
        // at 30 frames a second (not at every frame the screen could show)
        if !self.huddle.reactions.is_empty() {
            let now = web_time::Instant::now();
            self.huddle
                .reactions
                .retain(|(_, _, at)| now.duration_since(*at).as_secs_f32() < REACTION_SECS);
            if let Some(c) = ctx {
                c.request_repaint_after(std::time::Duration::from_millis(33));
            }
        }
        // the server connection went away or the workspace changed
        if self.huddle.channel.is_some() && !self.on_server() {
            self.leave_huddle();
        }
    }

    /// Puts the pictures that came in since the last frame on the screen's
    /// textures (the main window's and the small window's share them).
    pub(super) fn huddle_textures(&mut self, ctx: &egui::Context) {
        for (id, (pic, fresh)) in self.huddle.pictures.iter_mut() {
            if !*fresh {
                continue;
            }
            *fresh = false;
            // the picture's own pixels (shared, nothing copied here)
            let img = pic.image.clone();
            match self.huddle.textures.get_mut(id) {
                Some(tex) => tex.set(img, egui::TextureOptions::LINEAR),
                None => {
                    let tex = ctx.load_texture(
                        format!("huddle-video-{}", id),
                        img,
                        egui::TextureOptions::LINEAR,
                    );
                    self.huddle.textures.insert(id.clone(), tex);
                }
            }
        }
    }

    /// The pictures to show, as (picture, whose name) for the shared screens
    /// and for the cameras; None when there are none. Only people still in
    /// the call: a picture can outlive its sender by a frame.
    pub(super) fn huddle_shown_videos(
        &self,
    ) -> Option<(Vec<(String, String)>, Vec<(String, String)>)> {
        let in_call = |id: &str| self.huddle.people.iter().any(|p| p.identity == id);
        let mut ids: Vec<String> = self
            .huddle
            .textures
            .keys()
            .filter(|id| {
                let who = screen_owner(id).unwrap_or(id);
                who == ME || in_call(who)
            })
            .cloned()
            .collect();
        if ids.is_empty() {
            return None;
        }
        // yours last: your camera after the others', your screen after theirs
        ids.sort_by_key(|id| (screen_owner(id).unwrap_or(id) == ME, id.clone()));
        let name_of = |id: &str| -> String {
            if id == ME {
                return "You".to_string();
            }
            self.huddle
                .people
                .iter()
                .find(|p| p.identity == id)
                .map(|p| self.huddle_name(p))
                .unwrap_or_default()
        };
        let (screens, cameras): (Vec<(String, String)>, Vec<(String, String)>) = ids
            .iter()
            .map(|id| (id.clone(), name_of(screen_owner(id).unwrap_or(id))))
            .partition(|(id, _)| screen_owner(id).is_some());
        Some((screens, cameras))
    }

    /// The shared screens the stage shows large: none of the others' while
    /// they are in a window of their own (popout.rs), only yours.
    pub(super) fn stage_screens(&self) -> Vec<(String, String)> {
        let popped = self.popped(super::popout::Pop::Screen);
        self.huddle_shown_videos()
            .map(|(screens, _)| screens)
            .unwrap_or_default()
            .into_iter()
            .filter(|(k, _)| !popped || screen_owner(k) == Some(ME))
            .collect()
    }

    /// Someone else in the huddle shares a screen.
    pub(super) fn huddle_has_others_screen(&self) -> bool {
        self.huddle_shown_videos()
            .is_some_and(|(screens, _)| screens.iter().any(|(k, _)| screen_owner(k) != Some(ME)))
    }

    /// The sizes to tell the call: the stage's, with the screens' window's
    /// while it is open.
    pub(super) fn with_screen_views(
        &self,
        mut sizes: HashMap<String, f32>,
    ) -> HashMap<String, f32> {
        if self.popped(super::popout::Pop::Screen) {
            for (k, v) in &self.huddle.screen_views {
                sizes.insert(k.clone(), *v);
            }
        }
        sizes
    }

    /// The words under a shared screen (and its accessibility name).
    pub(super) fn screen_label(id: &str, name: &str) -> String {
        if screen_owner(id) == Some(ME) {
            tr("Your screen").to_string()
        } else {
            trf!("{}'s screen", name)
        }
    }

    /// Tell the call how large each received picture is drawn (when that
    /// changes), so it asks for the video layer that fits.
    pub(super) fn tell_view_sizes(&mut self, sizes: HashMap<String, f32>) {
        if sizes == self.huddle.views {
            return;
        }
        if let Some(c) = &self.huddle.call {
            c.set_view_sizes(sizes.clone());
        }
        self.huddle.views = sizes;
    }

    /// The "Share your screen" chooser above the bar: the displays and
    /// windows, or how to give the Screen Recording permission. `width`:
    /// how wide it is (narrower in the small window, see mini.rs, and in a
    /// narrow window). `bottom`: where its bottom goes (the huddle bar's
    /// top), else 200 over the window's bottom.
    pub(super) fn share_menu(
        &mut self,
        ctx: &egui::Context,
        t: &Theme,
        width: f32,
        bottom: Option<egui::Pos2>,
    ) {
        if !self.huddle.share_menu {
            return;
        }
        let mut pick: Option<Share> = None;
        let mut close = false;
        let mut settings = false;
        let mut again = false;
        // inside the window with its margins (it started left of a narrow
        // window, the start of every line cut)
        let screen = ctx.screen_rect();
        let width = width.min(screen.width() - 28.0 - 16.0).max(160.0);
        let area =
            egui::Area::new(egui::Id::new("huddle_share_menu")).order(egui::Order::Foreground);
        let area = match bottom {
            Some(at) => area.pivot(Align2::CENTER_BOTTOM).fixed_pos(at),
            None => area.anchor(Align2::CENTER_BOTTOM, [0.0, -200.0]),
        };
        area.show(ctx, |ui| {
                card_frame(&t)
                    .fill(t.card)
                    .inner_margin(egui::Margin::same(14))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 4],
                        blur: 16,
                        spread: 0,
                        color: Color32::from_black_alpha(40),
                    })
                    .show(ui, |ui| {
                        ui.set_width(width);
                        ui.label(
                            RichText::new(tr("Share your screen"))
                                .strong()
                                .color(t.text),
                        );
                        ui.add_space(6.0);
                        match &self.huddle.screen_problem {
                            Some(ScreenTrouble::NotAllowed) => {
                                ui.label(
                                    RichText::new(tr(
                                        "Workboard needs the Screen Recording permission to share your screen.",
                                    ))
                                    .color(t.text),
                                );
                                ui.label(
                                    RichText::new(tr(
                                        "Turn on Workboard in System Settings > Privacy & Security > Screen & System Audio Recording, then quit and reopen Workboard.",
                                    ))
                                    .small()
                                    .color(t.text2),
                                );
                                ui.add_space(6.0);
                                ui.horizontal_wrapped(|ui| {
                                    if ui.button(tr("Open System Settings")).clicked() {
                                        settings = true;
                                    }
                                    if ui.button(tr("Try again")).clicked() {
                                        again = true;
                                    }
                                });
                            }
                            Some(other) => {
                                let why = match other {
                                    ScreenTrouble::Failed(m) => m.clone(),
                                    _ => String::new(),
                                };
                                ui.label(
                                    RichText::new(trf!("Couldn't list the screens to share: {}", why))
                                        .color(t.text2),
                                );
                                if ui.button(tr("Try again")).clicked() {
                                    again = true;
                                }
                            }
                            None => {
                                let (displays, windows): (Vec<&Source>, Vec<&Source>) = self
                                    .huddle
                                    .screen_sources
                                    .iter()
                                    .partition(|s| s.kind == SourceKind::Display);
                                ui.label(RichText::new(tr("Screens")).small().color(t.text2));
                                for d in displays {
                                    let label = if d.main {
                                        trf!("{} (main)", d.name)
                                    } else {
                                        d.name.clone()
                                    };
                                    let r = ui.add(
                                        egui::Button::new(label)
                                            .min_size(vec2(width - 28.0, 26.0))
                                            .corner_radius(6),
                                    );
                                    r.widget_info(|| {
                                        egui::WidgetInfo::labeled(
                                            egui::WidgetType::Button,
                                            true,
                                            format!("Share {}", d.name),
                                        )
                                    });
                                    if r.clicked() {
                                        pick = Some(d.share());
                                    }
                                }
                                ui.add_space(6.0);
                                ui.label(RichText::new(tr("Windows")).small().color(t.text2));
                                if windows.is_empty() {
                                    ui.label(
                                        RichText::new(tr("No windows to share."))
                                            .small()
                                            .color(t.text3),
                                    );
                                }
                                egui::ScrollArea::vertical()
                                    .max_height(220.0)
                                    .show(ui, |ui| {
                                        for w in windows {
                                            let r = ui.add(
                                                egui::Button::new(
                                                    RichText::new(&w.name).small(),
                                                )
                                                .truncate()
                                                .min_size(vec2(width - 28.0, 24.0))
                                                .corner_radius(6),
                                            );
                                            r.widget_info(|| {
                                                egui::WidgetInfo::labeled(
                                                    egui::WidgetType::Button,
                                                    true,
                                                    format!("Share {}", w.name),
                                                )
                                            });
                                            if r.clicked() {
                                                pick = Some(w.share());
                                            }
                                        }
                                    });
                            }
                        }
                        ui.add_space(6.0);
                        if ui.button(tr("Cancel")).clicked() {
                            close = true;
                        }
                    });
            });
        if settings {
            self.huddle.opened_settings = true;
            self.huddle.screen_env.open_settings();
        }
        if again {
            self.open_share_menu();
        }
        if close {
            self.huddle.share_menu = false;
        }
        if pick.is_some() {
            self.set_huddle_screen(pick);
        }
    }

    fn huddle_name(&self, p: &Person) -> String {
        p.member()
            .and_then(|m| self.data.member(m))
            .map(|m| m.shown().to_string())
            .unwrap_or_else(|| p.name.clone())
    }

    /// Where the huddle is, as the bar says it ("#general", a person's name).
    pub(super) fn huddle_place(&self, ch: u64) -> String {
        self.data
            .channels
            .iter()
            .find(|c| c.id == ch)
            .map(|c| {
                if c.kind == ChannelKind::Channel {
                    format!("#{}", c.name)
                } else {
                    self.channel_label(c)
                }
            })
            .unwrap_or_else(|| tr("a conversation").into())
    }

    /// Whether the server is writing meeting notes from a recording of
    /// `ch`'s huddle (its "Writing the meeting notes" message is there).
    pub(super) fn notes_being_written(&self, ch: u64) -> bool {
        self.data
            .channels
            .iter()
            .find(|c| c.id == ch)
            .is_some_and(|c| {
                // it is among the last few: a busy huddle chat writes on
                c.messages
                    .iter()
                    .rev()
                    .take(50)
                    .any(super::chat::writing_notes)
            })
    }

    /// Who is in the huddle so far, or that it is still connecting; that
    /// it is being recorded first, while it is, or that its meeting notes
    /// are being written after.
    pub(super) fn huddle_status(&self) -> String {
        let who = if self.huddle.joined {
            match self.huddle.people.len() {
                0 | 1 => tr("Only you so far").to_string(),
                n => trf!("{} people", n),
            }
        } else {
            tr("Connecting\u{2026}").to_string()
        };
        if self.huddle.recording {
            format!("{} \u{00B7} {}", tr("Recording"), who)
        } else if self
            .huddle
            .channel
            .is_some_and(|ch| self.notes_being_written(ch))
        {
            format!("{} \u{00B7} {}", tr("Writing meeting notes\u{2026}"), who)
        } else {
            who
        }
    }

    /// How long the huddle has gone on ("05:12", "1:02:03"), once in it.
    pub(super) fn huddle_clock(&self) -> Option<String> {
        self.huddle
            .since
            .filter(|_| self.huddle.joined)
            .map(|t| call_clock(t.elapsed().as_secs()))
    }

    /// Asks for a frame when the timer's next second comes (a window draws
    /// only when something changes).
    pub(super) fn huddle_clock_repaint(&self, ctx: &egui::Context) {
        if let Some(t) = self.huddle.since.filter(|_| self.huddle.joined) {
            let into = t.elapsed().subsec_millis() as u64;
            ctx.request_repaint_after(std::time::Duration::from_millis(1000 - into));
        }
    }

    /// Who is in the call now, as the call says. The server's recorder isn't
    /// a person: while it is there the huddle shows "Recording".
    pub(super) fn huddle_people(&mut self, p: Vec<Person>) {
        let (rec, people): (Vec<Person>, Vec<Person>) = p
            .into_iter()
            .partition(|x| wb_net::is_recorder(&x.identity));
        self.huddle.recording = !rec.is_empty();
        let came = self.huddle.take_people(people, web_time::Instant::now());
        // not with sounds off in the notification settings, nor with the
        // huddle's own sound off
        if came && self.data.extra.notify.sound && !self.huddle.deafened && self.persist {
            crate::notifier::play_join_sound();
        }
        if self
            .huddle
            .record_want
            .is_some_and(|(on, _)| on == self.huddle.recording)
        {
            self.huddle.record_want = None;
        }
    }

    /// Whether the huddle's Record button shows: the server can record it,
    /// or it is being recorded (anyone in it may stop it).
    pub(super) fn huddle_shows_record(&self) -> bool {
        self.huddle.can_record || self.huddle.recording
    }

    /// Whether Record shows as on: being recorded, or just asked for.
    pub(super) fn huddle_record_on(&self) -> bool {
        self.huddle
            .record_want
            .map_or(self.huddle.recording, |(on, _)| on)
    }

    /// Ask the server to start or stop recording the huddle for meeting notes.
    pub(super) fn huddle_record(&mut self, on: bool) {
        let Some(channel) = self.huddle.channel else {
            return;
        };
        let lang = if crate::i18n::is_ko() { "ko" } else { "en" };
        self.huddle.record_want = Some((on, web_time::Instant::now()));
        self.access_request(wb_net::Msg::CallRecord {
            channel,
            on,
            lang: lang.into(),
        });
    }

    /// Does what was pressed among the huddle's buttons.
    pub(super) fn huddle_pressed(&mut self, press: HuddlePress) {
        if let Some(m) = press.mute {
            self.set_huddle_muted(m);
        }
        if let Some(d) = press.deafen {
            self.set_huddle_deafened(d);
        }
        if let Some(c) = press.camera {
            self.set_huddle_camera(c);
        }
        if press.share {
            if self.huddle.screen.is_some() {
                self.set_huddle_screen(None);
            } else if self.huddle.share_menu {
                self.huddle.share_menu = false;
            } else {
                self.open_share_menu();
            }
        }
        if let Some(up) = press.hand {
            self.set_huddle_hand(up);
        }
        if let Some(on) = press.record {
            self.huddle_record(on);
        }
        if let Some(e) = press.react {
            self.huddle_react(e);
        }
        if let Some(m) = press.menu {
            self.set_huddle_menu(m);
        }
        if let Some(id) = press.mic {
            if let Some(c) = &self.huddle.call {
                c.use_mic(&id);
            }
            self.huddle.mic = Some(id);
        }
        if let Some(on) = press.noise_reduction {
            self.set_noise_reduction(on);
        }
        if let Some(id) = press.speaker {
            if let Some(c) = &self.huddle.call {
                c.use_speaker(&id);
            }
            self.huddle.speaker = Some(id);
        }
        if let Some(name) = press.camera_pick {
            if let Some(c) = &self.huddle.call {
                c.use_camera(Some(name.clone()));
            }
            self.huddle.camera_pick = Some(name);
        }
        if press.open_chat {
            if let Some(ch) = self.huddle.channel {
                self.section = Section::Chat;
                self.chat.open = Some(ch);
            }
        }
        if press.leave {
            self.leave_huddle();
        }
    }

    /// The huddle over the page while in one, as a call window shows it:
    /// its name, the stage with everyone's tiles and the row of buttons
    /// (panel.rs). Over Chat's message box and as wide as it at most (it
    /// covered the top of the box's tabs, and the sidebar beside a narrow
    /// page); elsewhere near the window's bottom, inside the window. Dragged
    /// elsewhere, it stays there (`HuddleRt::place`). Not while the huddle
    /// shows in the small window.
    pub(super) fn huddle_bar(&mut self, ctx: &egui::Context) {
        let Some(ch) = self.huddle.channel else {
            return;
        };
        if self.mini_has_huddle() {
            return;
        }
        let t = self.t();
        let mut press = HuddlePress::default();
        let mut small = false;
        let screen = ctx.screen_rect();
        let (at, max_w) = match self.huddle.dock {
            Some((pass, r)) if pass == ctx.cumulative_pass_nr() => {
                (pos2(r.center().x, r.top() - 6.0), r.width())
            }
            _ => (
                pos2(screen.center().x, screen.bottom() - 132.0),
                screen.width() - 16.0,
            ),
        };
        // wider while a screen or a picture shows large
        let large = self.huddle.focus.is_some() || !self.stage_screens().is_empty();
        let margin = 10.0;
        let width = (if large { 960.0 } else { 600.0_f32 }).min(max_w);
        let inner_w = width - 2.0 * margin;
        // the conversation's button only where there is room for it, and
        // smaller buttons in a very narrow window
        let s = if inner_w >= 400.0 {
            Sizes::MAIN
        } else {
            Sizes::SMALL
        };
        let chat = true;
        let buttons_h = Self::toolbar_height(inner_w, s, chat, self.huddle_shows_record());
        // the screen chooser goes above the card: the stage gives it room
        let menu_id = egui::Id::new("huddle_share_menu");
        let menu_h = if self.huddle.share_menu {
            ctx.memory(|m| m.area_rect(menu_id))
                .map(|r| r.height())
                .unwrap_or(300.0)
                + 8.0
        } else {
            0.0
        };
        let room = at.y - screen.top() - 8.0 - menu_h;
        // a short window with the chooser open: no stage, only the title
        // and the buttons (the chooser covered them)
        let stage_max = (room - 2.0 * margin - 26.0 - buttons_h - 2.0 * s.gap).min(620.0);
        let stage = stage_max >= s.strip + 2.0 * s.pad;
        self.huddle_textures(ctx);
        // dragged somewhere: there, on the page and with room above for the
        // chooser; the card is as large there as in its usual place
        let bar_id = egui::Id::new("huddle_bar");
        let size = ctx
            .memory(|m| m.area_rect(bar_id))
            .map_or(vec2(width, 0.0), |r| r.size());
        let page = match self.huddle.page {
            Some((pass, r)) if pass == ctx.cumulative_pass_nr() => r,
            _ => screen,
        };
        let inside = |p| keep_inside(p, size, page, screen, menu_h);
        // being dragged (from anywhere on it: its buttons and pictures only
        // click, so egui gives a drag that starts on them to the card under
        // them). Placed before it's drawn, by how far the pointer is from
        // where it was pressed: the card is where the pointer is in this
        // very frame, and the few points moved before egui calls it a drag
        // aren't lost (it trailed the pointer by them).
        let move_id = bar_id.with("move");
        let (dragging, origin, now) = ctx.input(|i| {
            (
                i.pointer.is_decidedly_dragging(),
                i.pointer.press_origin(),
                i.pointer.interact_pos(),
            )
        });
        match (origin, now) {
            (Some(origin), Some(now)) if dragging && ctx.dragged_id() == Some(move_id) => {
                let was = self.huddle.place.map_or(at, inside);
                let from = *self.huddle.grabbed_at.get_or_insert(was);
                self.huddle.place = Some(inside(from + (now - origin)));
                ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
            }
            _ => self.huddle.grabbed_at = None,
        }
        let pos = self.huddle.place.map_or(at, inside);
        let bar = egui::Area::new(bar_id)
            .order(egui::Order::Middle)
            .pivot(Align2::CENTER_BOTTOM)
            .fixed_pos(pos)
            .sense(Sense::drag())
            .show(ctx, |ui| {
                panel_frame(14, margin as i8)
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 6],
                        blur: 24,
                        spread: 0,
                        color: Color32::from_black_alpha(70),
                    })
                    .show(ui, |ui| {
                        ui.set_width(inner_w);
                        ui.spacing_mut().item_spacing.y = s.gap;
                        self.huddle_header(ui, ch, &mut small);
                        if stage {
                            self.huddle_stage(ui, inner_w, stage_max, s);
                        } else {
                            let sizes = self.with_screen_views(HashMap::new());
                            self.tell_view_sizes(sizes);
                        }
                        self.huddle_toolbar(ui, inner_w, s, chat, &mut press);
                    });
            });
        // the screen chooser above the card
        let top = pos2(bar.response.rect.center().x, bar.response.rect.top() - 8.0);
        self.share_menu(ctx, &t, 380.0, Some(top));
        // the huddle floats over the page but under dialogs: put an open
        // dialog (and its dimmed background) back on top
        if let Some(m) = &self.modal {
            let id = super::menus::modal_window_id(m);
            for id in [id.with("dim"), id] {
                ctx.move_to_top(egui::LayerId::new(egui::Order::Middle, id));
            }
        }
        if self.new_message_open {
            let id = egui::Id::new("new_message_window");
            for id in [id.with("dim"), id] {
                ctx.move_to_top(egui::LayerId::new(egui::Order::Middle, id));
            }
        }
        self.huddle_pressed(press);
        if small && self.huddle.channel == Some(ch) {
            self.open_mini(ch);
        }
    }
}

/// Where the huddle bar's bottom middle goes when dragged to `p`: the whole
/// card (`size`) on `page` (the window less the top bar and the rail) with
/// the app's 6-point gutter (in line with the rail and the sidebar), and
/// `above` free over it for the screen chooser. At its edges it stood 8
/// points from the window's, with slivers of the rail and of the window's
/// corner beside it, and could cover the window buttons. Along a side the
/// page is too small for, inside the window instead; in a window too small
/// for it, its top and left show.
fn keep_inside(
    p: egui::Pos2,
    size: egui::Vec2,
    page: Rect,
    screen: Rect,
    above: f32,
) -> egui::Pos2 {
    let m = 6.0;
    let fit = |v: f32, (lo, hi): (f32, f32), (wlo, whi): (f32, f32)| {
        let (lo, hi) = if lo <= hi { (lo, hi) } else { (wlo, whi) };
        v.min(hi).max(lo)
    };
    let half = size.x / 2.0;
    let up = above + size.y;
    pos2(
        fit(
            p.x,
            (page.left() + m + half, page.right() - m - half),
            (screen.left() + 8.0 + half, screen.right() - 8.0 - half),
        ),
        fit(
            p.y,
            (page.top() + m + up, page.bottom() - m),
            (screen.top() + 8.0 + up, screen.bottom() - 8.0),
        ),
    )
}

/// What was pressed among a huddle's buttons this frame.
#[derive(Default)]
pub(super) struct HuddlePress {
    mute: Option<bool>,
    /// Turn off sound (true) or Turn on sound (false) was pressed.
    deafen: Option<bool>,
    camera: Option<bool>,
    share: bool,
    leave: bool,
    open_chat: bool,
    hand: Option<bool>,
    /// Record (true) or Stop recording (false) was pressed.
    record: Option<bool>,
    react: Option<String>,
    /// A menu opened, or closed (Some(None)).
    menu: Option<Option<HuddleMenu>>,
    mic: Option<String>,
    /// Noise reduction was turned on or off.
    noise_reduction: Option<bool>,
    speaker: Option<String>,
    camera_pick: Option<String>,
}

/// Why a huddle ended, in the reader's language. wb-voice says it in English
/// (such as `wb_voice::OTHER_DEVICE`), some with the system's own detail
/// after a colon or in brackets: the sentence is translated, the detail kept.
pub(crate) fn left_text(why: &str) -> String {
    for known in [
        "Couldn't use the microphone",
        "Couldn't join the call",
        "Couldn't send your audio",
    ] {
        if let Some(detail) = why.strip_prefix(known).and_then(|r| r.strip_prefix(": ")) {
            return format!("{}: {}", tr(known), detail);
        }
    }
    let cut = "Disconnected from the call";
    if let Some(reason) = why
        .strip_prefix(cut)
        .and_then(|r| r.strip_prefix(" ("))
        .and_then(|r| r.strip_suffix(")."))
    {
        return format!("{} ({})", tr(cut), reason);
    }
    tr(why).to_string()
}

#[cfg(test)]
mod left_text_tests {
    use super::left_text;
    use crate::i18n::{set_lang, Lang};

    #[test]
    fn a_huddle_that_ends_says_why_in_korean() {
        set_lang(Lang::Ko);
        let join = left_text("Couldn't join the call: connection refused");
        let mic = left_text("Couldn't use the microphone: no device");
        let audio = left_text("Couldn't send your audio: closed");
        let cut = left_text("Disconnected from the call (ServerShutdown).");
        let ended = left_text("The call ended.");
        set_lang(Lang::En);
        assert_eq!(join, "통화에 참여하지 못했습니다: connection refused");
        assert_eq!(mic, "마이크를 쓰지 못했습니다: no device");
        assert_eq!(audio, "내 소리를 보내지 못했습니다: closed");
        assert_eq!(cut, "통화 연결이 끊겼습니다 (ServerShutdown)");
        assert_eq!(ended, "통화가 끝났습니다.");
        assert_eq!(left_text("The call ended."), "The call ended.");
    }
}
