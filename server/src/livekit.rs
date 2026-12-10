// Voice and video: LiveKit settings and the tokens that let a member
// join a call, and taking people out of a call they may no longer be in
// (LiveKit's room service).

use super::*;
use wb_sync::json::array_at;

// ------------------------------------------------------------------ voice

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct LiveKitCfg {
    /// What apps connect to, e.g. wss://<project>.livekit.cloud
    pub url: String,
    pub key: String,
    pub secret: String,
}

pub fn load_livekit(home: &Path) -> Option<LiveKitCfg> {
    serde_json::from_str(&std::fs::read_to_string(home.join(LIVEKIT_FILE)).ok()?).ok()
}

pub(crate) fn b64url(bytes: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..(c.len() + 1) {
            out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

/// A LiveKit access token (a JWT signed with HS256) that lets `identity`
/// join `room` to talk and listen, for CALL_TOKEN_SECS.
pub fn call_token(
    cfg: &LiveKitCfg,
    room: &str,
    identity: &str,
    name: &str,
    now_secs: i64,
) -> String {
    sign(
        cfg,
        &json!({
            "iss": cfg.key, "sub": identity, "name": name,
            "nbf": now_secs - 10, "exp": now_secs + CALL_TOKEN_SECS,
            "video": {"room": room, "roomJoin": true, "canPublish": true, "canSubscribe": true, "canPublishData": true},
        }),
    )
}

/// A token for the server itself to ask LiveKit's room service about
/// `room` and take people out of it, or (None) to list the rooms.
pub fn admin_token(cfg: &LiveKitCfg, room: Option<&str>, now_secs: i64) -> String {
    let video = match room {
        Some(r) => json!({"room": r, "roomAdmin": true}),
        None => json!({"roomList": true}),
    };
    sign(
        cfg,
        &json!({
            "iss": cfg.key, "sub": "workboard-server",
            "nbf": now_secs - 10, "exp": now_secs + 600,
            "video": video,
        }),
    )
}

/// `claims` as a JWT signed with HS256 and the API secret.
fn sign(cfg: &LiveKitCfg, claims: &Value) -> String {
    use hmac::{KeyInit, Mac};
    let header = b64url(br#"{"alg":"HS256","typ":"JWT"}"#);
    let body = b64url(claims.to_string().as_bytes());
    let mut mac =
        hmac::Hmac::<sha2::Sha256>::new_from_slice(cfg.secret.as_bytes()).expect("any key length");
    mac.update(format!("{}.{}", header, body).as_bytes());
    format!(
        "{}.{}.{}",
        header,
        body,
        b64url(&mac.finalize().into_bytes())
    )
}

/// The room service's address for `cfg.url`, which apps reach over a
/// WebSocket: wss:// is https://, ws:// is http://.
pub fn service_url(cfg: &LiveKitCfg) -> String {
    let base = cfg.url.trim_end_matches('/');
    match base.split_once("://") {
        Some(("wss", rest)) => format!("https://{}", rest),
        Some(("ws", rest)) => format!("http://{}", rest),
        _ => base.to_string(),
    }
}

/// Ask LiveKit's room service `method` (its Twirp API over JSON, through
/// curl like the server's other calls out) with `body`, signed in with
/// `token` (on curl's stdin, never in its arguments).
fn room_service(
    cfg: &LiveKitCfg,
    method: &str,
    body: &Value,
    token: &str,
) -> Result<Value, String> {
    let url = format!("{}/twirp/livekit.RoomService/{}", service_url(cfg), method);
    let config = push::curl_config(
        &url,
        &[
            ("Authorization", format!("Bearer {}", token)),
            ("Content-Type", "application/json".to_string()),
        ],
        &body.to_string(),
    );
    let args = [
        "--silent",
        "--show-error",
        "--max-time",
        "10",
        "--config",
        "-",
        "--write-out",
        "\n%{http_code}",
    ];
    let out = crate::curl::run("curl", &args, config.as_bytes())?;
    let text = String::from_utf8_lossy(&out.stdout);
    let (answer, code) = text.rsplit_once('\n').unwrap_or(("", &text));
    match code.trim() {
        "200" => serde_json::from_str(answer).map_err(|e| format!("LiveKit's answer: {}", e)),
        "000" | "" => Err(format!(
            "couldn't reach LiveKit: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )),
        c => Err(format!("LiveKit said {}: {}", c, answer.trim())),
    }
}

/// The huddle room of a channel or DM.
pub fn room_name(channel: u64) -> String {
    format!("wb-{}", channel)
}

impl Hub {
    /// A token for the huddle of `channel`, for someone allowed in it.
    pub(crate) fn call(&self, member: u64, channel: u64) -> Result<Msg, String> {
        let cfg = load_livekit(self.setup_home(LIVEKIT_FILE))
            .ok_or("Voice huddles aren't set up on this server yet.")?;
        let g = self.state();
        let canon = g
            .canon
            .as_deref()
            .ok_or("There's no workspace on the server yet.")?;
        let ch = canon
            .get("channels")
            .and_then(|c| c.as_array())
            .and_then(|a| {
                a.iter()
                    .find(|c| c.get("id").and_then(|i| i.as_u64()) == Some(channel))
            })
            .ok_or("That conversation isn't on the server yet. Try again in a moment.")?;
        // the same rule as seeing it: a public channel is everyone's, a DM
        // or private channel only its members'
        if wb_sync::closed_to(ch, member) {
            return Err("You're not in that conversation.".into());
        }
        // as the apps show it: the display name, else the full name
        let name = shown_name(Some(canon), member);
        let token = call_token(
            &cfg,
            &self.room(channel),
            &wb_net::call_identity(member),
            &name,
            now_ms() / 1000,
        );
        Ok(Msg::CallToken {
            channel,
            url: cfg.url,
            token,
            record: self.can_record(),
        })
    }
}

impl Hub {
    /// The channel whose huddle room is `room` in this workspace (`room`).
    fn channel_of_room(&self, room: &str) -> Option<u64> {
        let rest = match &self.id {
            Some(id) => room.strip_prefix(&format!("wb-{}-", id))?,
            None => room.strip_prefix("wb-")?,
        };
        // (only digits: "wb-<id>-<channel>" of another workspace isn't the first's)
        rest.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| rest.parse().ok())
            .flatten()
    }

    /// Whether `member` may be in the huddle of `channel` now: a person of
    /// the workspace, signed in on some device (removing their access signs
    /// them out everywhere), who may see the conversation.
    pub(crate) fn may_huddle(&self, member: u64, channel: u64) -> bool {
        let g = self.state();
        let Some(canon) = g.canon.as_deref() else {
            return false;
        };
        let person = array_at(canon, "members")
            .iter()
            .any(|m| m.get("id").and_then(|i| i.as_u64()) == Some(member));
        let signed_in = g.saved.devices.values().any(|d| d.member == member);
        let open = array_at(canon, "channels")
            .iter()
            .find(|c| c.get("id").and_then(|i| i.as_u64()) == Some(channel))
            .is_some_and(|c| !wb_sync::closed_to(c, member));
        person && signed_in && open
    }

    /// Who may be in which huddle could have changed (someone left or was
    /// taken out of a private channel, a channel went, someone was removed
    /// or lost their access): take whoever may no longer be there out of
    /// this workspace's huddles on LiveKit, and out of the huddles shown.
    /// A token they kept lets them back in for at most CALL_TOKEN_SECS (and
    /// asking for a new one is refused). On a job thread: LiveKit is asked
    /// over the network.
    pub(crate) fn recheck_huddles(self: &Arc<Self>) {
        self.drop_unallowed_seats();
        let Some(cfg) = load_livekit(self.setup_home(LIVEKIT_FILE)) else {
            return;
        };
        let hub = self.clone();
        jobs::run("huddles", move || {
            if let Err(why) = hub.take_out_of_huddles(&cfg) {
                eprintln!("huddles: couldn't check who is in them: {}", why);
            }
        });
    }

    /// `recheck_huddles` on LiveKit: the identities taken out.
    pub(crate) fn take_out_of_huddles(&self, cfg: &LiveKitCfg) -> Result<Vec<String>, String> {
        let now = now_ms() / 1000;
        let rooms = room_service(cfg, "ListRooms", &json!({}), &admin_token(cfg, None, now))?;
        let mut out = vec![];
        for room in array_at(&rooms, "rooms") {
            let Some(name) = room.get("name").and_then(|n| n.as_str()) else {
                continue;
            };
            let Some(channel) = self.channel_of_room(name) else {
                continue;
            };
            let token = admin_token(cfg, Some(name), now);
            let people = room_service(cfg, "ListParticipants", &json!({"room": name}), &token)?;
            for p in array_at(&people, "participants") {
                let Some(identity) = p.get("identity").and_then(|i| i.as_str()) else {
                    continue;
                };
                // the server's own recorder stays; anyone else must be let in
                if wb_net::is_recorder(identity)
                    || wb_net::identity_member(identity)
                        .is_some_and(|m| self.may_huddle(m, channel))
                {
                    continue;
                }
                let gone = json!({"room": name, "identity": identity});
                match room_service(cfg, "RemoveParticipant", &gone, &token) {
                    Ok(_) => out.push(identity.to_string()),
                    Err(why) => eprintln!(
                        "huddles: couldn't take {} out of {}: {}",
                        identity, name, why
                    ),
                }
            }
        }
        Ok(out)
    }
}

/// The parts of the team's copy that say who may be in which huddle (the
/// people, and each conversation's kind, privacy and members), as one
/// number: when it changes, `Hub::recheck_huddles`.
pub fn huddle_access(canon: Option<&Value>) -> u64 {
    let Some(c) = canon else { return 0 };
    let people: Vec<Option<&Value>> = array_at(c, "members").iter().map(|m| m.get("id")).collect();
    let channels: Vec<[Option<&Value>; 4]> = array_at(c, "channels")
        .iter()
        .map(|ch| {
            [
                ch.get("id"),
                ch.get("kind"),
                ch.get("private"),
                ch.get("members"),
            ]
        })
        .collect();
    wb_sync::fnv(
        serde_json::to_string(&(people, channels))
            .unwrap_or_default()
            .as_bytes(),
    )
}
