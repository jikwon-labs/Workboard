// Voice huddles in the web app: the same calls and events as
// crates/wb-voice (which is LiveKit's Rust client and its own WebRTC, and
// can't run in a browser), so the app's huddle code is one and the same.

pub mod quality;
pub mod screen;
pub mod video;
pub use screen::{ScreenTrouble, Share, Source, SourceKind};
pub use video::{start_preview, Feed, Picture, Video};

use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;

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
    /// was stopped from the browser's own controls.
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

pub struct Call {
    rx: Receiver<Event>,
}

impl Call {
    /// Join a call; `video` is where pictures come from once the camera is turned on.
    pub fn start(_join: Join, _audio: Audio, _video: Video, wake: Wake) -> Call {
        let (etx, rx) = mpsc::channel();
        let _ = etx.send(Event::Left(Some(
            "Huddles aren't in the web app yet.".to_string(),
        )));
        wake();
        Call { rx }
    }

    pub fn set_camera(&self, _on: bool) {}

    /// Share a screen or window (replacing one already shared), or stop with None.
    pub fn share_screen(&self, _share: Option<Share>) {}

    /// How wide (physical pixels) each picture is drawn, by picture key.
    pub fn set_view_sizes(&self, _sizes: HashMap<String, f32>) {}

    /// Pictures that changed since the last call: (identity or ME, picture),
    /// with None for someone whose video stopped.
    pub fn new_pictures(&self) -> Vec<(String, Option<Arc<Picture>>)> {
        vec![]
    }

    pub fn set_muted(&self, _muted: bool) {}

    /// Stop hearing everyone else (or hear them again).
    pub fn set_deafened(&self, _deafened: bool) {}

    /// Raise or lower your hand.
    pub fn raise_hand(&self, _up: bool) {}

    /// Send a reaction (an emoji) to everyone.
    pub fn react(&self, _emoji: &str) {}

    /// Ask for the microphones and speakers again (an Event::Devices comes).
    pub fn list_devices(&self) {}

    /// Use this microphone (a Device id).
    pub fn use_mic(&self, _id: &str) {}

    /// Play the call on this speaker (a Device id).
    pub fn use_speaker(&self, _id: &str) {}

    /// Use this camera (by name, from `cameras`); None for the first.
    pub fn use_camera(&self, _name: Option<String>) {}

    pub fn leave(&self) {}

    /// Everything that happened since the last call.
    pub fn events(&self) -> Vec<Event> {
        self.rx.try_iter().collect()
    }
}
