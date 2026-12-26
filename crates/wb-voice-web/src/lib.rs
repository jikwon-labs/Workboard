// Voice huddles in the web app: the same calls and events as
// crates/wb-voice (which is LiveKit's Rust client and its own WebRTC, and
// can't run in a browser), so the app's huddle code is one and the same.
// The call itself is LiveKit's JavaScript client, driven by web/media.js
// (`WbMedia` in the page); this is the Rust face of it.
#![cfg(target_arch = "wasm32")]

pub mod quality;
pub mod screen;
pub mod video;
pub use screen::{ScreenTrouble, Share, Source, SourceKind};
pub use video::{start_preview, Feed, Picture, Video};

use std::collections::HashMap;
use std::sync::Arc;
use wasm_bindgen::prelude::*;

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
    /// was stopped from the browser's own controls (or its chooser closed
    /// without a choice).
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

/// The cameras on this computer, by name.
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
/// device.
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

pub type Wake = Arc<dyn Fn() + Send + Sync>;

#[wasm_bindgen]
extern "C" {
    /// A call in web/media.js.
    type Huddle;

    #[wasm_bindgen(js_namespace = WbMedia, js_name = huddle)]
    fn new_huddle(url: &str, token: &str, tone: f64, wake: &js_sys::Function) -> Huddle;
    #[wasm_bindgen(method, js_name = takeEvents)]
    fn take_events(this: &Huddle) -> String;
    #[wasm_bindgen(method, js_name = takeFrames)]
    fn take_frames(this: &Huddle) -> js_sys::Array;
    #[wasm_bindgen(method, js_name = setMuted)]
    fn set_muted(this: &Huddle, muted: bool);
    #[wasm_bindgen(method, js_name = setDeafened)]
    fn set_deafened(this: &Huddle, deaf: bool);
    #[wasm_bindgen(method, js_name = setCamera)]
    fn set_camera(this: &Huddle, on: bool);
    #[wasm_bindgen(method, js_name = useCamera)]
    fn use_camera(this: &Huddle, name: Option<String>);
    #[wasm_bindgen(method, js_name = shareScreen)]
    fn share_screen(this: &Huddle, on: bool);
    #[wasm_bindgen(method, js_name = setViewSizes)]
    fn set_view_sizes(this: &Huddle, json: &str);
    #[wasm_bindgen(method, js_name = raiseHand)]
    fn raise_hand(this: &Huddle, up: bool);
    #[wasm_bindgen(method)]
    fn react(this: &Huddle, emoji: &str);
    #[wasm_bindgen(method, js_name = listDevices)]
    fn list_devices(this: &Huddle);
    #[wasm_bindgen(method, js_name = useMic)]
    fn use_mic(this: &Huddle, id: &str);
    #[wasm_bindgen(method, js_name = reduceNoise)]
    fn reduce_noise(this: &Huddle, on: bool);
    #[wasm_bindgen(method, js_name = useSpeaker)]
    fn use_speaker(this: &Huddle, id: &str);
    #[wasm_bindgen(method)]
    fn leave(this: &Huddle);
    #[wasm_bindgen(method)]
    fn drop(this: &Huddle);
}

/// A picture web/media.js hands over: [width, height, rgba].
pub(crate) fn picture_of(parts: &js_sys::Array, at: u32) -> Option<Picture> {
    let w = parts.get(at).as_f64()? as u32;
    let h = parts.get(at + 1).as_f64()? as u32;
    let rgba = js_sys::Uint8Array::new(&parts.get(at + 2)).to_vec();
    (w > 0 && h > 0 && rgba.len() == (w * h * 4) as usize).then(|| Picture::from_rgba(w, h, &rgba))
}

fn devices_of(v: &serde_json::Value) -> Vec<Device> {
    v.as_array()
        .map(|list| {
            list.iter()
                .map(|d| Device {
                    id: d["id"].as_str().unwrap_or_default().to_string(),
                    name: d["name"].as_str().unwrap_or_default().to_string(),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// What web/media.js says happened, as the app's event.
fn event_of(v: &serde_json::Value) -> Option<Event> {
    let text = |k: &str| v[k].as_str().map(str::to_string);
    Some(match v["t"].as_str()? {
        "joined" => Event::Joined {
            started_ms: v["started"].as_f64().map(|ms| ms as i64),
        },
        "people" => Event::People(
            v["people"]
                .as_array()?
                .iter()
                .map(|p| Person {
                    identity: p["identity"].as_str().unwrap_or_default().to_string(),
                    name: p["name"].as_str().unwrap_or_default().to_string(),
                    me: p["me"].as_bool().unwrap_or(false),
                    speaking: p["speaking"].as_bool().unwrap_or(false),
                    muted: p["muted"].as_bool().unwrap_or(false),
                    heard: 0.0,
                    camera: p["camera"].as_bool().unwrap_or(false),
                    screen: p["screen"].as_bool().unwrap_or(false),
                    hand: p["hand"].as_bool().unwrap_or(false),
                })
                .collect(),
        ),
        "left" => Event::Left(text("why")),
        "trouble" => Event::Trouble(text("why")?),
        "screenEnded" => Event::ScreenEnded(match v["kind"].as_str() {
            Some("gone") => Some(ScreenTrouble::Gone),
            Some("notAllowed") => Some(ScreenTrouble::NotAllowed),
            Some(_) => Some(ScreenTrouble::Failed(text("why").unwrap_or_default())),
            None => None,
        }),
        "reaction" => Event::Reaction {
            identity: text("identity")?,
            emoji: text("emoji")?,
        },
        "devices" => Event::Devices {
            mics: devices_of(&v["mics"]),
            speakers: devices_of(&v["speakers"]),
        },
        "deviceTrouble" => Event::DeviceTrouble(text("why")?),
        _ => return None,
    })
}

pub struct Call {
    js: Huddle,
    /// what the page calls when there is news (kept while the call is)
    _wake: Closure<dyn FnMut()>,
}

impl Call {
    /// Join a call; `video` is where pictures come from once the camera is
    /// turned on (always the browser's camera here).
    pub fn start(join: Join, audio: Audio, _video: Video, wake: Wake) -> Call {
        let woken = Closure::<dyn FnMut()>::new(move || wake());
        let tone = match audio {
            Audio::Platform => 0.0,
            Audio::Tone(hz) => hz as f64,
        };
        let js = new_huddle(&join.url, &join.token, tone, woken.as_ref().unchecked_ref());
        Call { js, _wake: woken }
    }

    pub fn set_camera(&self, on: bool) {
        self.js.set_camera(on);
    }

    /// Share a screen, window or tab (the browser asks which), replacing
    /// one already shared, or stop with None.
    pub fn share_screen(&self, share: Option<Share>) {
        self.js.share_screen(share.is_some());
    }

    /// How wide (physical pixels) each picture is drawn, by picture key.
    pub fn set_view_sizes(&self, sizes: HashMap<String, f32>) {
        let map: serde_json::Map<String, serde_json::Value> = sizes
            .into_iter()
            .map(|(k, v)| (k, serde_json::Value::from(v as f64)))
            .collect();
        self.js
            .set_view_sizes(&serde_json::Value::Object(map).to_string());
    }

    /// Pictures that changed since the last call: (identity or ME, picture),
    /// with None for someone whose video stopped.
    pub fn new_pictures(&self) -> Vec<(String, Option<Arc<Picture>>)> {
        self.js
            .take_frames()
            .iter()
            .filter_map(|entry| {
                let parts = js_sys::Array::from(&entry);
                let key = parts.get(0).as_string()?;
                if parts.length() < 4 {
                    return Some((key, None));
                }
                Some((key, Some(Arc::new(picture_of(&parts, 1)?))))
            })
            .collect()
    }

    pub fn set_muted(&self, muted: bool) {
        self.js.set_muted(muted);
    }

    /// Stop hearing everyone else (or hear them again).
    pub fn set_deafened(&self, deafened: bool) {
        self.js.set_deafened(deafened);
    }

    /// Raise or lower your hand.
    pub fn raise_hand(&self, up: bool) {
        self.js.raise_hand(up);
    }

    /// Send a reaction (an emoji) to everyone.
    pub fn react(&self, emoji: &str) {
        self.js.react(emoji);
    }

    /// Ask for the microphones and speakers again (an Event::Devices comes).
    pub fn list_devices(&self) {
        self.js.list_devices();
    }

    /// Use this microphone (a Device id).
    pub fn use_mic(&self, id: &str) {
        self.js.use_mic(id);
    }

    /// Take background noise (typing, fans) out of what the microphone
    /// sends, in place of the browser's own noise suppression, or go back to it.
    pub fn reduce_noise(&self, on: bool) {
        self.js.reduce_noise(on);
    }

    /// Play the call on this speaker (a Device id).
    pub fn use_speaker(&self, id: &str) {
        self.js.use_speaker(id);
    }

    /// Use this camera (by name, from `cameras`); None for the first.
    pub fn use_camera(&self, name: Option<String>) {
        self.js.use_camera(name);
    }

    pub fn leave(&self) {
        self.js.leave();
    }

    /// Everything that happened since the last call.
    pub fn events(&self) -> Vec<Event> {
        serde_json::from_str::<Vec<serde_json::Value>>(&self.js.take_events())
            .unwrap_or_default()
            .iter()
            .filter_map(event_of)
            .collect()
    }
}

impl Drop for Call {
    fn drop(&mut self) {
        // (the page must not call `_wake` once it is gone)
        self.js.drop();
    }
}
