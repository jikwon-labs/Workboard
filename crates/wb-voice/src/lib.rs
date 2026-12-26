// Voice huddles: one LiveKit room per conversation. A call runs on its own
// thread with its own async runtime, so the window never waits for it; the
// app sends commands (mute, leave) and reads events (who is in the call, who
// is speaking) through channels, like the sync connection in wb_net.
//
// With `Audio::Platform` the computer's microphone is sent and everyone
// else is played on its speakers (WebRTC's own audio device handling, with
// echo cancellation). `Audio::Tone` sends a steady tone instead and measures
// how loud the others arrive, without touching any audio device; tests use it.
//
// Video (stage 4) goes into the same room: `set_camera(true)` publishes the
// camera (or a test pattern) and everyone's pictures arrive as RGBA images through
// `new_pictures` (see video.rs). `share_screen` publishes a display or a
// window as a screen-share track (screen.rs); it arrives under
// `screen_key(identity)`, and a copy of your own under `screen_key(ME)`.
//
// Quality adapts (quality.rs): video goes out in simulcast layers, the app
// tells `set_view_sizes` how large each picture is drawn and the call asks the
// server for the layer that fits, dynacast stops layers nobody watches, and a
// poor connection makes this computer send smaller, slower video.

#[doc(hidden)]
pub mod noise;
pub mod quality;
pub mod screen;
pub mod video;
pub use screen::{ScreenTrouble, Share, Source, SourceKind};
pub use video::{start_preview, Feed, Picture, Video};

use futures_util::StreamExt;
use livekit::options::TrackPublishOptions;
use livekit::prelude::*;
use livekit::track::VideoQuality;
use livekit::webrtc::audio_frame::AudioFrame;
use livekit::webrtc::audio_source::native::NativeAudioSource;
use livekit::webrtc::audio_source::{AudioSourceOptions, RtcAudioSource};
use livekit::webrtc::audio_stream::native::NativeAudioStream;
use livekit::webrtc::prelude::RtcVideoSource;
use livekit::webrtc::stats::RtcStats;
use livekit::webrtc::video_source::native::NativeVideoSource;
use livekit::webrtc::video_source::VideoResolution;
use livekit::webrtc::video_stream::native::NativeVideoStream;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Where to join: from workboard-server's call token answer.
#[derive(Clone, Debug, PartialEq)]
pub struct Join {
    pub url: String,
    pub token: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Audio {
    /// The microphone and speakers.
    Platform,
    /// A tone at this frequency (Hz) instead of the microphone; nothing played.
    Tone(f32),
}

/// Someone in the call.
#[derive(Clone, Debug, PartialEq)]
pub struct Person {
    /// LiveKit identity: the member id (`wb_net::call_identity`).
    pub identity: String,
    pub name: String,
    pub me: bool,
    pub speaking: bool,
    pub muted: bool,
    /// How loud their audio arrives here, 0..1 (only measured with Audio::Tone).
    pub heard: f32,
    /// Sending video.
    pub camera: bool,
    /// Sharing their screen.
    pub screen: bool,
    /// Their hand is raised.
    pub hand: bool,
}

impl Person {
    /// The workspace member this person is.
    pub fn member(&self) -> Option<u64> {
        wb_net::identity_member(&self.identity)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// In the call. `started_ms`: when its room began (ms since 1970 on the
    /// server's clock), the same for everyone in it; None when the server
    /// doesn't say.
    Joined {
        started_ms: Option<i64>,
    },
    People(Vec<Person>),
    /// The call ended for this computer; holds why when it wasn't asked for.
    Left(Option<String>),
    /// Something went wrong with the camera that doesn't end the call.
    Trouble(String),
    /// Screen sharing stopped without being asked to: why, or None when it
    /// was stopped from macOS's own controls.
    ScreenEnded(Option<ScreenTrouble>),
    /// Someone (ME for you) sent a reaction: an emoji to show over their tile.
    Reaction {
        identity: String,
        emoji: String,
    },
    /// The microphones and speakers there are (after joining, and again
    /// when asked with `list_devices`).
    Devices {
        mics: Vec<Device>,
        speakers: Vec<Device>,
    },
    /// A microphone, speaker or camera couldn't be switched to.
    DeviceTrouble(String),
}

/// A microphone or speaker: what to ask for it by, and its name.
#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub id: String,
    pub name: String,
}

enum Cmd {
    Mute(bool),
    /// Stop (true) or start again hearing the others.
    Deafen(bool),
    Camera(bool),
    Screen(Option<Share>),
    Views(HashMap<String, f32>),
    Hand(bool),
    React(String),
    ListDevices,
    Mic(String),
    Speaker(String),
    /// The camera to use, by name (None: the first).
    CameraDevice(Option<String>),
    /// Drop the connection and connect again from scratch (tests).
    FullReconnect,
    Leave,
}

/// The data topic for hands and reactions, and what goes in it:
/// "hand:1", "hand:0" or "react:<emoji>".
const TOPIC: &str = "workboard-huddle";

/// What a huddle message says.
#[derive(Debug, PartialEq)]
enum Signal {
    Hand(bool),
    React(String),
}

impl Signal {
    fn parse(payload: &[u8]) -> Option<Signal> {
        let text = std::str::from_utf8(payload).ok()?;
        match text.split_once(':')? {
            ("hand", "1") => Some(Signal::Hand(true)),
            ("hand", "0") => Some(Signal::Hand(false)),
            // a reaction is one emoji, a few characters at most
            ("react", e) if !e.is_empty() && e.chars().count() <= 8 => {
                Some(Signal::React(e.to_string()))
            }
            _ => None,
        }
    }

    fn payload(&self) -> Vec<u8> {
        match self {
            Signal::Hand(up) => format!("hand:{}", if *up { 1 } else { 0 }),
            Signal::React(e) => format!("react:{}", e),
        }
        .into_bytes()
    }
}

/// Send a huddle message to everyone (or to the people in `to`).
async fn signal(room: &Room, s: Signal, to: Vec<ParticipantIdentity>) {
    let _ = room
        .local_participant()
        .publish_data(DataPacket {
            payload: s.payload(),
            topic: Some(TOPIC.to_string()),
            reliable: true,
            destination_identities: to,
        })
        .await;
}

/// The cameras on this computer, by name (a made-up one with test pictures).
pub fn cameras(video: Video) -> Vec<String> {
    match video {
        Video::Pattern(_) => vec!["Test camera".to_string()],
        Video::Camera => video::camera_names(),
    }
}

/// Whose picture: a participant identity, or ME for your own camera (and
/// `screen_key(ME)` for your own shared screen).
pub const ME: &str = "";

/// Why the call ended when the same person joined the huddle from another
/// device: a person is in a huddle from one device at a time (the server
/// gives every device of theirs the same identity, and LiveKit lets the
/// newest one stay).
pub const OTHER_DEVICE: &str = "You joined this huddle on another device.";

const SCREEN_SUFFIX: &str = "#screen";

/// The picture key of someone's shared screen (identities never hold '#').
pub fn screen_key(identity: &str) -> String {
    format!("{}{}", identity, SCREEN_SUFFIX)
}

/// Whose screen a picture key is, if it is a shared screen.
pub fn screen_owner(key: &str) -> Option<&str> {
    key.strip_suffix(SCREEN_SUFFIX)
}

/// The picture key for a participant's video track of this source.
fn picture_key(identity: &str, source: TrackSource) -> String {
    if source == TrackSource::Screenshare {
        screen_key(identity)
    } else {
        identity.to_string()
    }
}

/// The picture key a track of this kind and source arrives under; None for
/// audio, which has no picture (its key would be the camera's).
fn video_key(identity: &str, kind: TrackKind, source: TrackSource) -> Option<String> {
    (kind == TrackKind::Video).then(|| picture_key(identity, source))
}

/// The latest picture of everyone sending video, with a counter that moves
/// when a new one arrives; a missing entry means no video. Shared, so
/// handing one to the window copies no pixels.
type Pictures = Arc<Mutex<HashMap<String, (u64, Arc<Picture>)>>>;

pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// Pictures that come close together wake the window once: at most one
/// wake each PICTURE_GAP (less than a camera's 1/15 s, so one video still
/// wakes it for every picture).
const PICTURE_GAP: Duration = Duration::from_millis(50);

/// Wakes the window for new pictures: at most once each PICTURE_GAP (the
/// pictures that came meanwhile are drawn together), and not for a picture
/// of someone else's that isn't drawn (`set_view_sizes` didn't list it),
/// except a first one, which gives its tile a picture. A picture going away wakes it at once.
struct Pacer {
    wake: Wake,
    rt: tokio::runtime::Handle,
    state: Mutex<Pace>,
}

#[derive(Default)]
struct Pace {
    /// When the window was last woken for a picture.
    last: Option<std::time::Instant>,
    /// A wake is set for the end of the gap.
    pending: bool,
    /// The pictures drawn, as the app last told; None until it tells.
    shown: Option<std::collections::HashSet<String>>,
}

impl Pacer {
    fn new(wake: Wake, rt: tokio::runtime::Handle) -> Arc<Pacer> {
        Arc::new(Pacer {
            wake,
            rt,
            state: Default::default(),
        })
    }

    /// A new picture of `key` is in (`first`: there was none before).
    fn picture(self: &Arc<Self>, key: &str, first: bool) {
        let mut s = self.state.lock().unwrap();
        // your own pictures are always drawn with the huddle (and never
        // listed: they ask the server for no layer)
        let mine = key == ME || screen_owner(key) == Some(ME);
        if !first && !mine && s.shown.as_ref().is_some_and(|shown| !shown.contains(key)) {
            return;
        }
        if s.pending {
            return;
        }
        let now = std::time::Instant::now();
        match s.last.map(|t| now.duration_since(t)) {
            Some(since) if since < PICTURE_GAP => {
                s.pending = true;
                drop(s);
                let me = self.clone();
                self.rt.spawn(async move {
                    tokio::time::sleep(PICTURE_GAP - since).await;
                    let mut s = me.state.lock().unwrap();
                    s.pending = false;
                    s.last = Some(std::time::Instant::now());
                    drop(s);
                    (me.wake)();
                });
            }
            _ => {
                s.last = Some(now);
                drop(s);
                (self.wake)();
            }
        }
    }

    /// The pictures the window draws (picture keys).
    fn set_shown(&self, keys: impl Iterator<Item = String>) {
        self.state.lock().unwrap().shown = Some(keys.collect());
    }
}

/// A call in progress. Dropping it leaves the call.
/// Set when a call's thread has ended: its connection and devices are gone.
#[derive(Default)]
struct Ended(Mutex<bool>, std::sync::Condvar);

impl Ended {
    fn set(&self) {
        *self.0.lock().unwrap() = true;
        self.1.notify_all();
    }

    /// Wait until it's set, at most `for_up_to`.
    fn wait(&self, for_up_to: Duration) {
        let g = self.0.lock().unwrap();
        drop(self.1.wait_timeout_while(g, for_up_to, |done| !*done));
    }
}

/// Sets it however the thread ends.
struct EndedOnDrop(Arc<Ended>);

impl Drop for EndedOnDrop {
    fn drop(&mut self) {
        self.0.set();
    }
}

/// Calls told to leave whose threads may still be running.
static LEAVING: Mutex<Vec<Arc<Ended>>> = Mutex::new(Vec::new());

/// How long a new call waits for the ones just left.
const LEAVE_WAIT: Duration = Duration::from_secs(5);

/// How long a call left while joining may still take to finish joining, so
/// it can leave properly instead of just disappearing.
const JOIN_GRACE: Duration = Duration::from_secs(2);

/// Wait until the calls that were left have ended. The server lets a person
/// be in a huddle once per device: a call still joining or leaving would put
/// this new one out ("You joined this huddle on another device").
fn wait_for_left_calls() {
    let left = LEAVING.lock().unwrap().clone();
    let until = std::time::Instant::now() + LEAVE_WAIT;
    for c in left {
        c.wait(until.saturating_duration_since(std::time::Instant::now()));
    }
}

pub struct Call {
    tx: tokio::sync::mpsc::UnboundedSender<Cmd>,
    rx: Receiver<Event>,
    pictures: Pictures,
    seen: Mutex<HashMap<String, u64>>,
    ended: Arc<Ended>,
}

impl Call {
    /// Join a call; `video` is where pictures come from once the camera is turned on.
    pub fn start(join: Join, audio: Audio, video: Video, wake: Wake) -> Call {
        let (tx, crx) = tokio::sync::mpsc::unbounded_channel();
        let (etx, rx) = mpsc::channel();
        let pictures: Pictures = Default::default();
        let pics = pictures.clone();
        let ended = Arc::new(Ended::default());
        let on_end = EndedOnDrop(ended.clone());
        std::thread::Builder::new()
            .name("workboard-voice".into())
            .spawn(move || {
                let _on_end = on_end;
                wait_for_left_calls();
                let rt = match tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build()
                {
                    Ok(rt) => rt,
                    Err(e) => {
                        let _ = etx.send(Event::Left(Some(e.to_string())));
                        wake();
                        return;
                    }
                };
                let pacer = Pacer::new(wake.clone(), rt.handle().clone());
                let why = rt.block_on(run(join, audio, video, crx, &etx, &wake, &pacer, pics));
                let _ = etx.send(Event::Left(why));
                wake();
            })
            .expect("start voice thread");
        Call {
            tx,
            rx,
            pictures,
            seen: Default::default(),
            ended,
        }
    }

    pub fn set_camera(&self, on: bool) {
        let _ = self.tx.send(Cmd::Camera(on));
    }

    /// Share a screen or window (replacing one already shared), or stop with None.
    pub fn share_screen(&self, share: Option<Share>) {
        let _ = self.tx.send(Cmd::Screen(share));
    }

    /// How wide (physical pixels) each picture is drawn, by picture key;
    /// pictures not listed get the smallest layer, and their new pictures
    /// don't wake the window (once this has been told at all; your own
    /// always do).
    pub fn set_view_sizes(&self, sizes: HashMap<String, f32>) {
        let _ = self.tx.send(Cmd::Views(sizes));
    }

    /// Pictures that changed since the last call: (identity or ME, picture),
    /// with None for someone whose video stopped. The window is woken (the
    /// `wake` given to start) when one arrives that it draws, at most once
    /// each PICTURE_GAP for pictures arriving together.
    pub fn new_pictures(&self) -> Vec<(String, Option<Arc<Picture>>)> {
        let pics = self.pictures.lock().unwrap();
        let mut seen = self.seen.lock().unwrap();
        let mut out = vec![];
        for (id, (n, p)) in pics.iter() {
            if seen.get(id) != Some(n) {
                seen.insert(id.clone(), *n);
                out.push((id.clone(), Some(p.clone())));
            }
        }
        let gone: Vec<String> = seen
            .keys()
            .filter(|k| !pics.contains_key(*k))
            .cloned()
            .collect();
        for id in gone {
            seen.remove(&id);
            out.push((id, None));
        }
        out
    }

    pub fn set_muted(&self, muted: bool) {
        let _ = self.tx.send(Cmd::Mute(muted));
    }

    /// Stop hearing everyone else (or hear them again): their sound isn't
    /// played here and the server stops sending it. Who is speaking still
    /// shows. Your own microphone is separate (`set_muted`).
    pub fn set_deafened(&self, deafened: bool) {
        let _ = self.tx.send(Cmd::Deafen(deafened));
    }

    /// Raise or lower your hand.
    pub fn raise_hand(&self, up: bool) {
        let _ = self.tx.send(Cmd::Hand(up));
    }

    /// Send a reaction (an emoji) to everyone.
    pub fn react(&self, emoji: &str) {
        let _ = self.tx.send(Cmd::React(emoji.to_string()));
    }

    /// Ask for the microphones and speakers again (an Event::Devices comes).
    pub fn list_devices(&self) {
        let _ = self.tx.send(Cmd::ListDevices);
    }

    /// Use this microphone (a Device id).
    pub fn use_mic(&self, id: &str) {
        let _ = self.tx.send(Cmd::Mic(id.to_string()));
    }

    /// Take background noise (typing, fans) out of what the microphone
    /// sends, in place of WebRTC's own light noise suppression, or go back to it.
    pub fn reduce_noise(&self, on: bool) {
        noise::reduce(on);
    }

    /// Play the call on this speaker (a Device id).
    pub fn use_speaker(&self, id: &str) {
        let _ = self.tx.send(Cmd::Speaker(id.to_string()));
    }

    /// Use this camera (by name, from `cameras`); None for the first.
    pub fn use_camera(&self, name: Option<String>) {
        let _ = self.tx.send(Cmd::CameraDevice(name));
    }

    pub fn leave(&self) {
        let mut leaving = LEAVING.lock().unwrap();
        leaving.retain(|c| !*c.0.lock().unwrap());
        if !leaving.iter().any(|c| Arc::ptr_eq(c, &self.ended)) {
            leaving.push(self.ended.clone());
        }
        drop(leaving);
        let _ = self.tx.send(Cmd::Leave);
    }

    /// Lose the connection and connect again from scratch, as after a
    /// network change or sleep (your tracks are sent again under new ids).
    /// For tests.
    #[doc(hidden)]
    pub fn simulate_full_reconnect(&self) {
        let _ = self.tx.send(Cmd::FullReconnect);
    }

    /// Everything that happened since the last call.
    pub fn events(&self) -> Vec<Event> {
        self.rx.try_iter().collect()
    }
}

impl Drop for Call {
    fn drop(&mut self) {
        self.leave();
    }
}

const RATE: u32 = 48_000;
const FRAME: u32 = RATE / 100; // 10 ms

/// Send a steady tone, 10 ms at a time.
async fn play_tone(source: NativeAudioSource, hz: f32) {
    let mut phase = 0f32;
    let step = 2.0 * std::f32::consts::PI * hz / RATE as f32;
    let mut tick = tokio::time::interval(Duration::from_millis(10));
    loop {
        tick.tick().await;
        let data: Vec<i16> = (0..FRAME)
            .map(|_| {
                phase = (phase + step) % (2.0 * std::f32::consts::PI);
                (phase.sin() * 8000.0) as i16
            })
            .collect();
        let frame = AudioFrame {
            data: data.into(),
            sample_rate: RATE,
            num_channels: 1,
            samples_per_channel: FRAME,
        };
        if source.capture_frame(&frame).await.is_err() {
            return;
        }
    }
}

/// How loud each remote participant arrives, by identity.
type Levels = Arc<Mutex<HashMap<String, f32>>>;

/// Measure how loud a remote track arrives (root mean square, 0..1), until
/// the stream ends or `alive` is cleared.
async fn measure(
    track: RemoteAudioTrack,
    identity: String,
    levels: Levels,
    alive: Arc<AtomicBool>,
) {
    let mut stream = NativeAudioStream::new(track.rtc_track(), RATE as i32, 1);
    while let Some(frame) = stream.next().await {
        let n = frame.data.len().max(1) as f32;
        let rms = (frame
            .data
            .iter()
            .map(|s| (*s as f32 / 32768.0).powi(2))
            .sum::<f32>()
            / n)
            .sqrt();
        let mut l = levels.lock().unwrap();
        if !alive.load(Ordering::SeqCst) {
            return;
        }
        let e = l.entry(identity.clone()).or_insert(0.0);
        *e = *e * 0.8 + rms * 0.2;
    }
}

/// Stop measuring someone's audio (unsubscribed, or gone): nothing of theirs
/// arrives any more. An unsubscribed stream just stops sending frames, so its
/// last level would stay. The flag is cleared under the levels lock, as in
/// `unwatch`.
fn unmeasure(meters: &mut Watchers, levels: &Levels, id: &str) {
    let mut l = levels.lock().unwrap();
    if let Some((alive, task)) = meters.remove(id) {
        alive.store(false, Ordering::SeqCst);
        task.abort();
    }
    l.remove(id);
}

/// Who is being watched: a flag the watcher checks under the pictures lock,
/// and its task.
type Watchers = HashMap<String, (Arc<AtomicBool>, tokio::task::JoinHandle<()>)>;

/// Stop watching someone and drop their picture. The flag is cleared under the
/// same lock the watcher takes to put a picture, so a frame that was being
/// decoded at that moment can't bring the picture back.
fn unwatch(watchers: &mut Watchers, pictures: &Pictures, id: &str) {
    let mut g = pictures.lock().unwrap();
    if let Some((alive, task)) = watchers.remove(id) {
        alive.store(false, Ordering::SeqCst);
        task.abort();
    }
    g.remove(id);
}

/// Turn received frames into pictures (at most `fps` a second, waking the
/// window through `pacer`), until the stream ends or `alive` is cleared.
async fn watch(
    track: RemoteVideoTrack,
    identity: String,
    pictures: Pictures,
    alive: Arc<AtomicBool>,
    fps: u64,
    wake: Wake,
    pacer: Arc<Pacer>,
) {
    let mut stream = NativeVideoStream::new(track.rtc_track());
    let gap = Duration::from_millis(1000 / fps);
    let mut last = std::time::Instant::now() - gap;
    let mut convert = video::Converter::new();
    while let Some(frame) = stream.next().await {
        if last.elapsed() < gap {
            continue;
        }
        last = std::time::Instant::now();
        // converted off the call's two async threads, which also carry
        // its news and everyone else's video
        let buffer = frame.buffer;
        let Ok((c, pic)) = tokio::task::spawn_blocking(move || {
            let pic = convert.picture(&*buffer);
            (convert, pic)
        })
        .await
        else {
            return;
        };
        convert = c;
        let mut g = pictures.lock().unwrap();
        if !alive.load(Ordering::SeqCst) {
            return;
        }
        let n = g.get(&identity).map_or(1, |(n, _)| n + 1);
        g.insert(identity.clone(), (n, Arc::new(pic)));
        drop(g);
        // the window draws it soon, not whenever something else redraws
        pacer.picture(&identity, n == 1);
    }
    let mut g = pictures.lock().unwrap();
    if alive.load(Ordering::SeqCst) {
        g.remove(&identity);
        drop(g);
        wake();
    }
}

/// Ask the server for the layer of each received video that fits how large
/// it is drawn here (only when that changes).
fn ask_layers(
    room: &Room,
    views: &HashMap<String, f32>,
    asked: &mut HashMap<String, VideoQuality>,
) {
    for p in room.remote_participants().into_values() {
        let id = p.identity().to_string();
        for publication in p.track_publications().into_values() {
            if publication.kind() != TrackKind::Video
                || !publication.is_subscribed()
                || !publication.simulcasted()
            {
                continue;
            }
            let key = picture_key(&id, publication.source());
            let want = quality::layer_for(views.get(&key).copied().unwrap_or(0.0));
            if asked.get(&key) != Some(&want) {
                publication.set_video_quality(want);
                asked.insert(key, want);
            }
        }
    }
}

/// Receive everyone else's audio, or not: unsubscribed, the server sends
/// none of it here (it still says who is speaking). Tracks that come later
/// are unsubscribed as they come (TrackPublished, TrackSubscribed). Only
/// disabling the track (`set_enabled`) wasn't enough: right after someone
/// joined, the server kept sending theirs.
fn hear_others(room: &Room, on: bool) {
    for p in room.remote_participants().into_values() {
        for publication in p.track_publications().into_values() {
            if publication.kind() == TrackKind::Audio {
                publication.set_subscribed(on);
            }
        }
    }
}

fn people(
    room: &Room,
    levels: &HashMap<String, f32>,
    speaking: &[String],
    camera_on: bool,
    screen_on: bool,
    hands: &HashMap<String, bool>,
    my_hand: bool,
) -> Vec<Person> {
    let me = room.local_participant();
    let mut out = vec![Person {
        identity: me.identity().to_string(),
        name: me.name(),
        me: true,
        speaking: speaking.contains(&me.identity().to_string()),
        muted: me
            .track_publications()
            .values()
            .filter(|p| p.source() == TrackSource::Microphone)
            .all(|p| p.is_muted()),
        heard: 0.0,
        camera: camera_on,
        screen: screen_on,
        hand: my_hand,
    }];
    let mut others: Vec<RemoteParticipant> = room.remote_participants().into_values().collect();
    others.sort_by_key(|p| p.identity().to_string());
    for p in others {
        let id = p.identity().to_string();
        let pubs = p.track_publications();
        let mics: Vec<_> = pubs
            .values()
            .filter(|t| t.source() == TrackSource::Microphone)
            .collect();
        out.push(Person {
            camera: pubs
                .values()
                .any(|t| t.source() == TrackSource::Camera && !t.is_muted()),
            screen: pubs
                .values()
                .any(|t| t.source() == TrackSource::Screenshare && !t.is_muted()),
            speaking: speaking.contains(&id),
            muted: mics.is_empty() || mics.iter().all(|t| t.is_muted()),
            heard: levels.get(&id).copied().unwrap_or(0.0),
            hand: hands.get(&id).copied().unwrap_or(false),
            name: p.name(),
            identity: id,
            me: false,
        });
    }
    out
}

/// On the Mac, WebRTC's microphone goes silent for the rest of the call when
/// its sample rate changes, as a Bluetooth headset's does when a call starts:
/// it has to be started again. (Other systems weren't seen doing this.)
/// The speaker has the same trouble (`SpeakerWatch`).
const WATCH_DEVICES: bool = cfg!(target_os = "macos");

/// How often to look whether the microphone still gives sound, and the
/// speaker still plays at the right speed.
const DEVICE_CHECK: Duration = Duration::from_millis(500);

/// Notices a microphone that stopped giving sound (silence counts as sound).
#[derive(Default)]
struct MicWatch {
    /// Seconds of sound it had given at the last look.
    last: f64,
    /// Looks in a row without any more.
    still: u32,
    /// Restarts since it last gave sound.
    tries: u32,
}

impl MicWatch {
    /// Takes in the seconds of sound it has given so far; true when it
    /// should be started again: after two looks without more, then (when that
    /// didn't help, such as no microphone at all) less and less often.
    fn stopped(&mut self, sound: f64) -> bool {
        if sound != self.last {
            *self = MicWatch {
                last: sound,
                ..Default::default()
            };
            return false;
        }
        self.still += 1;
        if self.still < 2 << self.tries.min(6) {
            return false;
        }
        self.still = 0;
        self.tries += 1;
        true
    }
}

/// Notices the speaker taking the others' sound too slowly or too fast. On
/// the Mac, when the speaker's sample rate changes during a call (a Bluetooth
/// headset drops from 48 to 24 kHz once the microphone is on, and goes back
/// when it's off), WebRTC keeps playing at the old rate: voices are slowed
/// down and come later and later, or are sped up and broken. It has to be
/// started again.
#[derive(Default)]
struct SpeakerWatch {
    /// Whose sound it looks at: the track, the samples it had played at the
    /// last look, and when that was (microseconds).
    last: Option<(String, u64, i64)>,
    /// Looks in a row at the wrong speed.
    off: u32,
    /// Restarts since it last played at the right speed.
    tries: u32,
}

impl SpeakerWatch {
    /// How far from the right speed still counts as right. Looks are half a
    /// second apart and sound goes out in pieces of 10 to 20 ms; the smallest
    /// real change, 48 to 44.1 kHz, is 8% off.
    const SLACK: f64 = 0.06;

    /// Takes in the samples of `track` played until `at`; true when the
    /// speaker should be started again: after two looks at the wrong speed,
    /// then (when that didn't help) less and less often.
    fn wrong_speed(&mut self, track: &str, samples: u64, at: i64) -> bool {
        let last = self.last.take();
        // (no new numbers since the last look say nothing)
        if last
            .as_ref()
            .is_some_and(|(t, _, w)| t == track && at <= *w)
        {
            self.last = last;
            return false;
        }
        self.last = Some((track.to_string(), samples, at));
        let Some((_, before, when)) = last.filter(|(t, n, _)| t == track && samples >= *n) else {
            self.off = 0;
            return false;
        };
        let due = (at - when) as f64 / 1e6 * RATE as f64;
        if ((samples - before) as f64 / due - 1.0).abs() <= Self::SLACK {
            self.off = 0;
            self.tries = 0;
            return false;
        }
        self.off += 1;
        if self.off < 2 << self.tries.min(6) {
            return false;
        }
        self.off = 0;
        self.tries += 1;
        // what plays while it starts again doesn't count
        self.last = None;
        true
    }
}

/// What the speaker has played of someone's voice: the track, its samples and
/// when (microseconds), or None when no one is heard or it can't be told now.
async fn played(room: &Room) -> Option<(String, u64, i64)> {
    let mut tracks: Vec<RemoteAudioTrack> = room
        .remote_participants()
        .into_values()
        .flat_map(|p| p.track_publications().into_values())
        .filter_map(|p| match p.track() {
            Some(RemoteTrack::Audio(t)) => Some(t),
            _ => None,
        })
        .collect();
    // the same one each time, however many there are: the first that gives
    // sound (someone whose app just died stays listed for a while without)
    tracks.sort_by_key(|t| t.sid().to_string());
    for track in tracks {
        let stats = tokio::time::timeout(Duration::from_millis(300), track.get_stats())
            .await
            .ok()?
            .ok()?;
        for s in stats {
            let RtcStats::InboundRtp(i) = s else { continue };
            if i.stream.kind == "audio" {
                return Some((
                    track.sid().to_string(),
                    i.inbound.total_samples_received,
                    i.rtc.timestamp,
                ));
            }
        }
    }
    None
}

/// Stop the speaker and start it again: the one picked, or the system's when
/// none was (or it's gone).
fn restart_speaker(p: &PlatformAudio, picked: Option<&PlayoutDeviceId>) {
    if picked.is_some_and(|id| p.switch_playout_device(id).is_ok()) {
        return;
    }
    let first = p.playout_devices().next();
    if let Some(d) = first {
        let _ = p.switch_playout_device(&d.id);
    }
}

/// How many seconds of sound the microphone has given this call (muted or
/// not), or None when that can't be told now.
async fn captured(mic: &LocalTrackPublication) -> Option<f64> {
    let track = mic.track()?;
    let stats = tokio::time::timeout(Duration::from_millis(300), track.get_stats())
        .await
        .ok()?
        .ok()?;
    stats.into_iter().find_map(|s| match s {
        RtcStats::MediaSource(m) if m.source.kind == "audio" => {
            Some(m.audio.total_samples_duration)
        }
        _ => None,
    })
}

/// Stop the microphone and start it again: the one picked, or the system's
/// when none was (or it's gone).
fn restart_mic(p: &PlatformAudio, picked: Option<&RecordingDeviceId>) {
    if picked.is_some_and(|id| p.switch_recording_device(id).is_ok()) {
        return;
    }
    let first = p.recording_devices().next();
    if let Some(d) = first {
        let _ = p.switch_recording_device(&d.id);
    }
}

/// The microphones and speakers (made-up ones when a tone stands in for
/// the microphone).
fn devices(platform: Option<&PlatformAudio>) -> Event {
    match platform {
        Some(p) => Event::Devices {
            mics: p
                .recording_devices()
                .map(|d| Device {
                    id: d.id.as_str().to_string(),
                    name: d.name,
                })
                .collect(),
            speakers: p
                .playout_devices()
                .map(|d| Device {
                    id: d.id.as_str().to_string(),
                    name: d.name,
                })
                .collect(),
        },
        None => Event::Devices {
            mics: vec![Device {
                id: "test-mic".into(),
                name: "Test microphone".into(),
            }],
            speakers: vec![Device {
                id: "test-speakers".into(),
                name: "Test speakers".into(),
            }],
        },
    }
}

/// Which feed may show your own picture under a key (your camera, your
/// screen): only the newest. A feed's thread ends a little after it is
/// dropped, and its last word is "no picture"; without this, a camera or
/// screen that was switched could take the new one's picture away (a still
/// screen doesn't show a new one for a long time), or a stopped one put a
/// picture back.
#[derive(Clone, Default)]
struct Own(Arc<std::sync::atomic::AtomicU64>);

impl Own {
    /// Where a new feed's own pictures go (Some: a picture, None: no more);
    /// the feeds before it can't show anything any more.
    fn preview(
        &self,
        key: &str,
        pictures: &Pictures,
        pacer: &Arc<Pacer>,
        wake: &Wake,
    ) -> impl Fn(Option<Picture>) + Send + 'static {
        let mine = self.0.fetch_add(1, Ordering::SeqCst) + 1;
        let (now, key, pics) = (self.0.clone(), key.to_string(), pictures.clone());
        let (pacer, wake) = (pacer.clone(), wake.clone());
        move |pic| {
            // checked under the pictures lock, as `clear` changes it
            let mut g = pics.lock().unwrap();
            if now.load(Ordering::SeqCst) != mine {
                return;
            }
            match pic {
                Some(pic) => {
                    let n = g.get(&key).map_or(1, |(n, _)| n + 1);
                    g.insert(key.clone(), (n, Arc::new(pic)));
                    drop(g);
                    pacer.picture(&key, n == 1);
                }
                None => {
                    g.remove(&key);
                    drop(g);
                    wake();
                }
            }
        }
    }

    /// Take your own picture `key` away now; no feed before can show one.
    fn clear(&self, key: &str, pictures: &Pictures, wake: &Wake) {
        let mut g = pictures.lock().unwrap();
        self.0.fetch_add(1, Ordering::SeqCst);
        let had = g.remove(key).is_some();
        drop(g);
        if had {
            wake();
        }
    }
}

/// Start feeding the camera `name` (None: the first) into `source`: your
/// own picture goes to the pictures (ME, through `own`), a camera problem
/// to the app.
#[allow(clippy::too_many_arguments)]
fn start_camera(
    video: Video,
    name: Option<String>,
    source: NativeVideoSource,
    limits: Arc<video::Limits>,
    own: &Own,
    pictures: &Pictures,
    etx: &Sender<Event>,
    wake: &Wake,
    pacer: &Arc<Pacer>,
) -> video::Feed {
    let etx2 = etx.clone();
    let wake2 = wake.clone();
    video::start_feed(
        video,
        name,
        source,
        limits,
        own.preview(ME, pictures, pacer, wake),
        move |why| {
            let _ = etx2.send(Event::Trouble(why));
            wake2();
        },
    )
}

/// Wait for `work`, a step of joining, while taking in what the app asks:
/// Leave ends it (the step gets `grace` to finish, so what it did can be
/// undone), anything else is kept in `asked` for after joining.
async fn unless_left<T>(
    work: impl std::future::Future<Output = T>,
    crx: &mut tokio::sync::mpsc::UnboundedReceiver<Cmd>,
    asked: &mut std::collections::VecDeque<Cmd>,
    grace: Duration,
) -> Step<T> {
    tokio::pin!(work);
    loop {
        tokio::select! {
            done = &mut work => return Step::Done(done),
            cmd = crx.recv() => match cmd {
                Some(Cmd::Leave) | None => {
                    return Step::Left(tokio::time::timeout(grace, work).await.ok());
                }
                Some(cmd) => asked.push_back(cmd),
            },
        }
    }
}

/// How a step of joining ended (`unless_left`).
enum Step<T> {
    Done(T),
    /// Told to leave meanwhile; what the step gave, if it finished in time.
    Left(Option<T>),
}

async fn run(
    join: Join,
    audio: Audio,
    video: Video,
    mut crx: tokio::sync::mpsc::UnboundedReceiver<Cmd>,
    etx: &Sender<Event>,
    wake: &Wake,
    pacer: &Arc<Pacer>,
    pictures: Pictures,
) -> Option<String> {
    let emit = |e: Event| {
        let ok = etx.send(e).is_ok();
        wake();
        ok
    };
    // the microphone (and speakers) only for real calls
    let platform = match audio {
        Audio::Platform => match PlatformAudio::new() {
            Ok(p) => Some(p),
            Err(e) => return Some(format!("Couldn't use the microphone: {}", e)),
        },
        Audio::Tone(_) => None,
    };
    // adaptive stream: layers follow what is shown here (set_view_sizes);
    // dynacast: layers no one watches aren't encoded at all
    let mut options = RoomOptions::default();
    options.adaptive_stream = true;
    options.dynacast = true;
    // what the app asked while joining
    let mut asked_early = std::collections::VecDeque::new();
    let connect = Room::connect(&join.url, &join.token, options);
    let (room, mut events) =
        match unless_left(connect, &mut crx, &mut asked_early, JOIN_GRACE).await {
            Step::Done(Ok(x)) => x,
            Step::Done(Err(e)) => return Some(format!("Couldn't join the call: {}", e)),
            Step::Left(joined) => {
                if let Some(Ok((room, _))) = joined {
                    let _ = room.close().await;
                }
                return None;
            }
        };
    let source = match (&platform, audio) {
        (Some(p), _) => p.rtc_source(),
        (None, Audio::Tone(hz)) => {
            let src = NativeAudioSource::new(AudioSourceOptions::default(), RATE, 1, 100);
            tokio::spawn(play_tone(src.clone(), hz));
            RtcAudioSource::Native(src)
        }
        (None, Audio::Platform) => unreachable!(),
    };
    let track = LocalAudioTrack::create_audio_track("microphone", source);
    let me = room.local_participant();
    let publish = me.publish_track(
        LocalTrack::Audio(track),
        TrackPublishOptions {
            source: TrackSource::Microphone,
            ..Default::default()
        },
    );
    let mut publication =
        match unless_left(publish, &mut crx, &mut asked_early, Duration::ZERO).await {
            Step::Done(Ok(p)) => p,
            Step::Done(Err(e)) => {
                let _ = room.close().await;
                return Some(format!("Couldn't send your audio: {}", e));
            }
            Step::Left(_) => {
                let _ = room.close().await;
                return None;
            }
        };
    emit(Event::Joined {
        started_ms: Some(room.creation_time()).filter(|t| *t > 0),
    });
    emit(devices(platform.as_ref()));
    // your microphone is muted (set_muted)
    let mut muted = false;
    // raised hands (yours, and the others' from their messages)
    let mut my_hand = false;
    let mut hands: HashMap<String, bool> = HashMap::new();
    // not hearing the others (set_deafened)
    let mut deaf = false;
    // the camera picked (None: the first)
    let mut camera_name: Option<String> = None;
    let levels: Levels = Default::default();
    // what measures each one's audio (only with Audio::Tone)
    let mut meters: Watchers = HashMap::new();
    let mut speaking: Vec<String> = vec![];
    // the camera while it's on: what's published and what feeds it
    let mut camera: Option<(LocalTrackPublication, video::Feed, NativeVideoSource)> = None;
    let mut screen: Option<(LocalTrackPublication, video::Feed)> = None;
    // which camera and screen feed may show your own copy
    let own_camera = Own::default();
    let own_screen = Own::default();
    // how large and often to send, following this computer's connection
    let camera_limits = video::Limits::new(quality::Kind::Camera);
    let screen_limits = video::Limits::new(quality::Kind::Screen);
    // how wide each picture is drawn here, and the layer asked for per track
    let mut views: HashMap<String, f32> = HashMap::new();
    let mut asked: HashMap<String, VideoQuality> = HashMap::new();
    let mut watchers: Watchers = HashMap::new();
    let mut last_people: Vec<Person> = vec![];
    let mut tick = tokio::time::interval(Duration::from_millis(200));
    // the microphone picked (None: the system's), and whether it still works
    let mut mic_id: Option<RecordingDeviceId> = None;
    let mut mic_watch = MicWatch::default();
    // the speaker picked (None: the system's), and whether it plays right
    let mut speaker_id: Option<PlayoutDeviceId> = None;
    let mut speaker_watch = SpeakerWatch::default();
    let mut device_check = tokio::time::interval(DEVICE_CHECK);
    let why = loop {
        tokio::select! {
            ev = events.recv() => match ev {
                None => break Some("The call ended.".to_string()),
                Some(RoomEvent::Disconnected { reason: livekit::DisconnectReason::DuplicateIdentity }) => break Some(OTHER_DEVICE.to_string()),
                Some(RoomEvent::Disconnected { reason }) => break Some(format!("Disconnected from the call ({:?}).", reason)),
                Some(RoomEvent::ActiveSpeakersChanged { speakers }) => {
                    speaking = speakers.iter().map(|p| p.identity().to_string()).collect();
                }
                Some(RoomEvent::TrackSubscribed { track: RemoteTrack::Audio(t), publication, participant }) => {
                    // someone who joins while you don't hear the others stays unheard
                    if deaf {
                        publication.set_subscribed(false);
                    } else if platform.is_none() {
                        let id = participant.identity().to_string();
                        unmeasure(&mut meters, &levels, &id);
                        let alive = Arc::new(AtomicBool::new(true));
                        let task = tokio::spawn(measure(t, id.clone(), levels.clone(), alive.clone()));
                        meters.insert(id, (alive, task));
                    }
                }
                Some(RoomEvent::TrackUnsubscribed { track: RemoteTrack::Audio(_), participant, .. }) => {
                    unmeasure(&mut meters, &levels, &participant.identity().to_string());
                }
                Some(RoomEvent::TrackSubscribed { track: RemoteTrack::Video(t), publication, participant }) => {
                    let source = publication.source();
                    let key = picture_key(&participant.identity().to_string(), source);
                    unwatch(&mut watchers, &pictures, &key);
                    let alive = Arc::new(AtomicBool::new(true));
                    let fps = if source == TrackSource::Screenshare { quality::SCREEN_FPS as u64 } else { video::FPS };
                    let task = tokio::spawn(watch(t, key.clone(), pictures.clone(), alive.clone(), fps, wake.clone(), pacer.clone()));
                    watchers.insert(key.clone(), (alive, task));
                    asked.remove(&key);
                    ask_layers(&room, &views, &mut asked);
                }
                Some(RoomEvent::TrackUnsubscribed { track: RemoteTrack::Video(_), publication, participant }) | Some(RoomEvent::TrackUnpublished { publication, participant }) => {
                    // (their microphone going away leaves their picture alone)
                    let source = publication.source();
                    if let Some(key) = video_key(&participant.identity().to_string(), publication.kind(), source) {
                        if !participant.track_publications().values().any(|t| t.kind() == TrackKind::Video && t.source() == source && t.is_subscribed()) {
                            unwatch(&mut watchers, &pictures, &key);
                            asked.remove(&key);
                        }
                    }
                }
                Some(RoomEvent::DataReceived { payload, topic: Some(topic), participant: Some(p), .. }) if topic == TOPIC => {
                    let id = p.identity().to_string();
                    match Signal::parse(&payload) {
                        Some(Signal::Hand(up)) => {
                            hands.insert(id, up);
                        }
                        Some(Signal::React(emoji)) => {
                            emit(Event::Reaction { identity: id, emoji });
                        }
                        None => {}
                    }
                }
                Some(RoomEvent::TrackPublished { publication, .. }) if deaf && publication.kind() == TrackKind::Audio => {
                    publication.set_subscribed(false);
                }
                // someone new hears from you that your hand is up
                Some(RoomEvent::ParticipantConnected(p)) => {
                    if my_hand {
                        signal(&room, Signal::Hand(true), vec![p.identity()]).await;
                    }
                }
                Some(RoomEvent::ParticipantDisconnected(p)) => {
                    let id = p.identity().to_string();
                    hands.remove(&id);
                    unmeasure(&mut meters, &levels, &id);
                    unwatch(&mut watchers, &pictures, &id);
                    unwatch(&mut watchers, &pictures, &screen_key(&id));
                }
                Some(RoomEvent::ConnectionQualityChanged { quality: q, participant: Participant::Local(_) }) => {
                    let net = quality::Network::from(q);
                    camera_limits.set(quality::limits(quality::Kind::Camera, net));
                    screen_limits.set(quality::limits(quality::Kind::Screen, net));
                }
                // after a full reconnect (a network change, sleep) LiveKit sends
                // each of your tracks again under a new id: what's held here
                // follows, or muting, turning the camera off and stopping a
                // share would act on the old ones, which are gone
                Some(RoomEvent::LocalTrackRepublished { previous_sid, publication: new, .. }) => {
                    if publication.sid() == previous_sid {
                        // a mute asked meanwhile reached no track
                        if muted { new.mute() } else { new.unmute() }
                        publication = new;
                    } else if let Some(c) = camera.as_mut().filter(|c| c.0.sid() == previous_sid) {
                        c.0 = new;
                    } else if let Some(s) = screen.as_mut().filter(|s| s.0.sid() == previous_sid) {
                        s.0 = new;
                    } else {
                        // a camera or share turned off while it was being sent again
                        let _ = room.local_participant().unpublish_track(&new.sid()).await;
                    }
                }
                Some(_) => {}
            },
            // what the app asks, as soon as it asks (first what it asked
            // while joining)
            cmd = async {
                match asked_early.pop_front() {
                    Some(cmd) => Some(cmd),
                    None => crx.recv().await,
                }
            } => match cmd {
                Some(Cmd::Mute(m)) => {
                    muted = m;
                    if m { publication.mute() } else { publication.unmute() }
                }
                Some(Cmd::Deafen(d)) => {
                    deaf = d;
                    hear_others(&room, !d);
                }
                Some(Cmd::Camera(true)) if camera.is_none() => {
                    let source = NativeVideoSource::new(VideoResolution { width: quality::CAMERA_WIDTH, height: quality::CAMERA_WIDTH * 9 / 16 }, false);
                    let track = LocalVideoTrack::create_video_track("camera", RtcVideoSource::Native(source.clone()));
                    match room.local_participant().publish_track(LocalTrack::Video(track), quality::camera_options()).await {
                        Ok(p) => {
                            let feed = start_camera(video, camera_name.clone(), source.clone(), camera_limits.clone(), &own_camera, &pictures, etx, wake, pacer);
                            camera = Some((p, feed, source));
                        }
                        Err(e) => {
                            emit(Event::Trouble(format!("Couldn't send your video: {}", e)));
                        }
                    }
                }
                Some(Cmd::Camera(false)) => {
                    if let Some((p, feed, _)) = camera.take() {
                        drop(feed);
                        let _ = room.local_participant().unpublish_track(&p.sid()).await;
                        own_camera.clear(ME, &pictures, wake);
                    }
                }
                Some(Cmd::Camera(_)) => {}
                // another camera: the same track, fed from it
                Some(Cmd::CameraDevice(name)) => {
                    camera_name = name;
                    if let Some((_, feed, source)) = camera.as_mut() {
                        let old = std::mem::replace(feed, start_camera(video, camera_name.clone(), source.clone(), camera_limits.clone(), &own_camera, &pictures, etx, wake, pacer));
                        drop(old);
                    }
                }
                Some(Cmd::Hand(up)) => {
                    my_hand = up;
                    signal(&room, Signal::Hand(up), vec![]).await;
                }
                Some(Cmd::React(emoji)) => {
                    signal(&room, Signal::React(emoji.clone()), vec![]).await;
                    emit(Event::Reaction { identity: ME.to_string(), emoji });
                }
                Some(Cmd::ListDevices) => {
                    emit(devices(platform.as_ref()));
                }
                Some(Cmd::Mic(id)) => {
                    if let Some(p) = &platform {
                        let id = RecordingDeviceId::from_unchecked_guid(&id);
                        let switched = p.switch_recording_device(&id);
                        mic_id = Some(id);
                        if let Err(e) = switched {
                            emit(Event::DeviceTrouble(format!("Couldn't switch the microphone: {}", e)));
                        }
                    }
                }
                Some(Cmd::Speaker(id)) => {
                    if let Some(p) = &platform {
                        let id = PlayoutDeviceId::from_unchecked_guid(&id);
                        let switched = p.switch_playout_device(&id);
                        speaker_id = Some(id);
                        if let Err(e) = switched {
                            emit(Event::DeviceTrouble(format!("Couldn't switch the speaker: {}", e)));
                        }
                    }
                }
                Some(Cmd::Screen(share)) => {
                    if let Some((p, feed)) = screen.take() {
                        drop(feed);
                        let _ = room.local_participant().unpublish_track(&p.sid()).await;
                    }
                    // test pictures stand in for the screen too
                    let share = match (share, video) {
                        (Some(Share::Pattern(c)), _) => Some(Share::Pattern(c)),
                        (Some(_), Video::Pattern(c)) => Some(Share::Pattern([255 - c[0], 255 - c[1], 255 - c[2]])),
                        (s, _) => s,
                    };
                    if let Some(share) = share {
                        let (w, h) = (quality::SCREEN_WIDTH, quality::SCREEN_WIDTH * 9 / 16);
                        let source = NativeVideoSource::new(VideoResolution { width: w, height: h }, true);
                        let track = LocalVideoTrack::create_video_track("screen", RtcVideoSource::Native(source.clone()));
                        match room.local_participant().publish_track(LocalTrack::Video(track), quality::screen_options()).await {
                            Ok(p) => {
                                let (etx2, wake2) = (etx.clone(), wake.clone());
                                // your own screen, as the others see it (a
                                // share before can't take it away)
                                let preview = own_screen.preview(&screen_key(ME), &pictures, pacer, wake);
                                let feed = screen::start_screen(share, source, screen_limits.clone(), preview, move |why| {
                                    let _ = etx2.send(Event::ScreenEnded(why));
                                    wake2();
                                });
                                screen = Some((p, feed));
                            }
                            Err(e) => {
                                emit(Event::ScreenEnded(Some(ScreenTrouble::Failed(format!("Couldn't send your screen: {}", e)))));
                            }
                        }
                    }
                    // nothing shared (any more): no copy of it either
                    if screen.is_none() {
                        own_screen.clear(&screen_key(ME), &pictures, wake);
                    }
                }
                Some(Cmd::Views(v)) => {
                    pacer.set_shown(v.keys().cloned());
                    views = v;
                    ask_layers(&room, &views, &mut asked);
                }
                Some(Cmd::FullReconnect) => {
                    let _ = room.simulate_scenario(livekit::SimulateScenario::FullReconnect).await;
                }
                Some(Cmd::Leave) | None => {
                    let _ = room.close().await;
                    return None;
                }
            },
            _ = device_check.tick(), if WATCH_DEVICES && platform.is_some() => {
                let Some(p) = &platform else { continue };
                if captured(&publication).await.is_some_and(|sent| mic_watch.stopped(sent)) {
                    restart_mic(p, mic_id.as_ref());
                }
                if let Some((track, samples, at)) = played(&room).await {
                    if speaker_watch.wrong_speed(&track, samples, at) {
                        restart_speaker(p, speaker_id.as_ref());
                    }
                }
            }
            _ = tick.tick() => {
                // a screen share that ended by itself: take it down
                if screen.as_ref().is_some_and(|(_, f)| f.stopped()) {
                    if let Some((p, _)) = screen.take() {
                        let _ = room.local_participant().unpublish_track(&p.sid()).await;
                        own_screen.clear(&screen_key(ME), &pictures, wake);
                    }
                }
                let now = people(&room, &levels.lock().unwrap(), &speaking, camera.is_some(), screen.is_some(), &hands, my_hand);
                // levels drift a little all the time: compare them coarsely
                let coarse = |v: &[Person]| v.iter().map(|p| (p.identity.clone(), p.speaking, p.muted, p.camera, p.screen, p.hand, (p.heard * 20.0) as i32)).collect::<Vec<_>>();
                if coarse(&now) != coarse(&last_people) {
                    last_people = now.clone();
                    if !emit(Event::People(now)) {
                        let _ = room.close().await;
                        return None;
                    }
                }
            }
        }
    };
    let _ = room.close().await;
    drop(platform);
    why
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU32;

    // someone's microphone going away (unpublished, as their app reconnects
    // or another app stops it) took their camera picture away until they
    // turned the camera off and on: it has the same key
    #[test]
    fn only_video_tracks_have_pictures() {
        assert_eq!(
            video_key("7", TrackKind::Audio, TrackSource::Microphone),
            None
        );
        assert_eq!(
            video_key("7", TrackKind::Audio, TrackSource::ScreenshareAudio),
            None
        );
        assert_eq!(
            video_key("7", TrackKind::Video, TrackSource::Camera).as_deref(),
            Some("7")
        );
        assert_eq!(
            video_key("7", TrackKind::Video, TrackSource::Screenshare),
            Some(screen_key("7"))
        );
    }

    // switching the shared screen: the share before ends a little later,
    // and its last "no picture" took the new share's copy away (a still
    // screen showed none again); a stopped camera could put one back
    #[test]
    fn only_the_newest_feed_shows_your_own_picture() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let wake: Wake = Arc::new(|| {});
        let pacer = Pacer::new(wake.clone(), rt.handle().clone());
        let pictures: Pictures = Default::default();
        let key = screen_key(ME);
        let own = Own::default();
        let pic = |c: u8| Picture::from_rgba(1, 1, &[c, c, c, 255]);
        let shown = || {
            pictures
                .lock()
                .unwrap()
                .get(&key)
                .map(|(_, p)| p.image.pixels[0].r())
        };
        let old = own.preview(&key, &pictures, &pacer, &wake);
        old(Some(pic(10)));
        assert_eq!(shown(), Some(10));
        let new = own.preview(&key, &pictures, &pacer, &wake);
        new(Some(pic(20)));
        // the old share's last pictures and its end change nothing
        old(Some(pic(10)));
        old(None);
        assert_eq!(shown(), Some(20));
        // stopped: gone, and the stopped feed can't bring it back
        own.clear(&key, &pictures, &wake);
        assert_eq!(shown(), None);
        new(Some(pic(30)));
        assert_eq!(shown(), None);
        // a feed of its own still ends its own picture
        let last = own.preview(&key, &pictures, &pacer, &wake);
        last(Some(pic(40)));
        assert_eq!(shown(), Some(40));
        last(None);
        assert_eq!(shown(), None);
    }

    // a Bluetooth headset changing its sample rate left the microphone
    // silent for the rest of the call
    #[test]
    fn a_microphone_that_stops_is_started_again() {
        let mut w = MicWatch::default();
        // giving sound: left alone
        for i in 1..10 {
            assert!(!w.stopped(i as f64 * 0.5));
        }
        // no more sound: started again at the second look
        assert!(!w.stopped(4.5));
        assert!(w.stopped(4.5));
        // it helped: the next time is as quick
        assert!(!w.stopped(5.0));
        assert!(!w.stopped(5.0));
        assert!(w.stopped(5.0));
        // it didn't help (no microphone at all): less and less often
        let tries: Vec<usize> = (1..=60).filter(|_| w.stopped(5.0)).collect();
        assert_eq!(tries, [4, 12, 28, 60]);
    }

    // a Bluetooth headset changing its sample rate as the microphone came on
    // (after leaving a huddle and coming back) played everyone slowed down,
    // later and later
    #[test]
    fn a_speaker_at_the_wrong_speed_is_started_again() {
        // half a second apart, `n` samples each time
        struct Sim(SpeakerWatch, u64, i64);
        impl Sim {
            fn look(&mut self, track: &str, n: u64) -> bool {
                self.1 += n;
                self.2 += 500_000;
                self.0.wrong_speed(track, self.1, self.2)
            }
        }
        let mut s = Sim(SpeakerWatch::default(), 0, 0);
        // the right speed, sound going out in pieces: left alone
        for n in [24_000, 24_000, 23_040, 24_960, 24_480, 24_000] {
            assert!(!s.look("a", n));
        }
        // one odd look (a busy moment) changes nothing
        assert!(!s.look("a", 18_000));
        assert!(!s.look("a", 24_000));
        // half the speed: started again at the second look
        assert!(!s.look("a", 12_000));
        assert!(s.look("a", 12_000));
        // it helped (the first look after it only starts over)
        assert!(!s.look("a", 5_000));
        assert!(!s.look("a", 24_000));
        // 44.1 kHz, and too fast, are noticed too
        assert!(!s.look("a", 22_050));
        assert!(s.look("a", 22_050));
        assert!(!s.look("a", 24_000));
        assert!(!s.look("a", 24_000));
        assert!(!s.look("a", 48_000));
        assert!(s.look("a", 48_000));
        // someone else's voice to look at: starts over
        assert!(!s.look("a", 24_000));
        assert!(!s.look("a", 12_000));
        assert!(!s.look("b", 100));
        assert!(!s.look("b", 24_000));
        // the same numbers again say nothing
        assert!(!s.0.wrong_speed("b", s.1, s.2));
        assert!(!s.look("b", 24_000));
        // it doesn't help: less and less often
        let tries: Vec<usize> = (1..=40).filter(|_| s.look("b", 0)).collect();
        assert_eq!(tries, [2, 7, 16, 33]);
    }

    #[test]
    fn pictures_arriving_together_wake_the_window_once() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let n = Arc::new(AtomicU32::new(0));
        let n2 = n.clone();
        let pacer = Pacer::new(
            Arc::new(move || {
                n2.fetch_add(1, Ordering::SeqCst);
            }),
            rt.handle().clone(),
        );
        let woke = || n.load(Ordering::SeqCst);
        // the first wakes at once; more within the gap make one more, at its end
        pacer.picture("a", true);
        assert_eq!(woke(), 1);
        for k in ["a", "b", "c", "a", "b"] {
            pacer.picture(k, false);
        }
        assert_eq!(woke(), 1);
        std::thread::sleep(PICTURE_GAP * 3);
        assert_eq!(woke(), 2);
        // a gap later: at once again
        pacer.picture("b", false);
        assert_eq!(woke(), 3);
        std::thread::sleep(PICTURE_GAP * 2);
        // pictures not drawn wake nothing, except a first one and your own
        pacer.set_shown(["a".to_string()].into_iter());
        pacer.picture("b", false);
        std::thread::sleep(PICTURE_GAP * 2);
        assert_eq!(woke(), 3);
        pacer.picture("d", true);
        assert_eq!(woke(), 4);
        std::thread::sleep(PICTURE_GAP * 2);
        pacer.picture(ME, false);
        assert_eq!(woke(), 5);
        std::thread::sleep(PICTURE_GAP * 2);
        pacer.picture(&screen_key(ME), false);
        assert_eq!(woke(), 6);
        std::thread::sleep(PICTURE_GAP * 2);
        pacer.picture("a", false);
        assert_eq!(woke(), 7);
    }
}
