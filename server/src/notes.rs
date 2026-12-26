// Meeting notes from a huddle: someone in a huddle presses Record, the
// server joins the call and records it, and when the recording ends it
// writes it down (whisper.cpp on this computer), has the AI sum it up, and
// puts the notes in a doc it posts in the conversation.
//
// Recording: `call_record {channel, on: true, lang}` from someone who may be
// in the huddle. The server joins the room as `wb_net::RECORDER_IDENTITY`
// (apps show "Recording" for it, so everyone in the call sees that it is
// being recorded) and only listens: each participant's audio goes to its own
// file in recordings/<id>/ in the workspace's folder, 16 kHz mono, lined up
// with the clock (silence where they said nothing). The workspace's own
// bot (hooks.rs `post_as_workboard`, named in Settings > General) says in
// the conversation that it started and who pressed it. The
// recording ends with `call_record {on: false}` from anyone in the
// conversation, when nobody else has been in the call for ALONE_SECS, after
// MAX_SECS, or when the server stops.
//
// Writing it down: the participants' files are mixed into one WAV and
// whisper.cpp (`whisper-cli`, set up in whisper.json: deploy/install-whisper.sh)
// writes it down once, with times. Who said each part comes from the
// separate files: the participant whose audio was loudest then. Only
// one recording is written down at a time on the whole server (it keeps
// the computer busy).
//
// Summing up: the transcript goes to the workspace's AI (ai.rs, the owner's
// key) with a request for meeting notes (summary, decisions, action items,
// discussion, open questions). The doc gets the notes and then the whole
// transcript; it is a meeting note owned by the person who pressed Record,
// open to everyone in a public channel and private to them in a DM or a
// private channel (they can share it). The bot's message in the
// conversation links the doc and carries the notes' summary. When the AI
// fails the doc still gets the transcript.
//
// While it is written down and summed up (minutes): as soon as a recording
// with someone in it ends, the bot posts "Recording ended. Writing the
// meeting notes..." for the person who pressed Record, marked with the event
// WRITING_EVENT (apps show it turning, and the huddle says so). When the
// notes are done that same message becomes the one linking them (or saying
// why there are none), without the event. A server stopped meanwhile loses
// the recording: when it starts again it says so in those messages
// (`Hub::finish_unwritten_notes`).
//
// The doc also goes with the meeting it was: the one that day held in that
// conversation (`meeting_of`), whose page then lists it. A private doc's id
// goes there too; only who can open the doc sees it on the page.
//
// The recording's files are removed as soon as the notes are written (or
// couldn't be), and any left over are removed when the server starts. The
// doc keeps the transcript; the audio itself isn't kept.

use super::*;
use ::livekit::prelude::*;
use ::livekit::webrtc::audio_stream::native::NativeAudioStream;
use std::collections::HashMap;
use std::io::{BufWriter, Read, Write};
use std::time::Instant;

/// How whisper.cpp is set up here (written by deploy/install-whisper.sh).
pub const WHISPER_FILE: &str = "whisper.json";
/// Recordings being made or written down, in the workspace's folder.
pub const RECORDINGS_DIR: &str = "recordings";
/// The longest recording: it stops by itself then.
pub const MAX_SECS: u64 = 3 * 3600;
/// Nobody else in the call for this long ends the recording.
pub const ALONE_SECS: u64 = 30;
/// The sample rate recordings are kept in (what whisper.cpp reads).
pub const RATE: u32 = 16_000;
/// What LiveKit delivers; each participant's audio is taken down to RATE.
const IN_RATE: u32 = 48_000;
/// Loudness is measured over windows this long (ms) to tell who spoke.
const WINDOW_MS: u64 = 100;
/// The transcript the AI reads at most (bytes of text).
const MAX_TRANSCRIPT: usize = 400_000;
/// The longest doc (characters), as in mcp.rs.
const MAX_DOC: usize = 400_000;
/// The longest summary the conversation's message carries (characters).
const MAX_SUMMARY: usize = 1_500;
/// The `event` of the message saying the notes are being written; it goes
/// when they are (the app's `chat::WRITING_NOTES`).
pub const WRITING_EVENT: &str = "writing_notes";
/// That message's text (`say` gives it in the asker's language).
pub const WRITING_TEXT: &str =
    "Recording ended. Writing the meeting notes; this takes a few minutes.";
/// What it becomes when the server stopped before they were written.
pub const LOST_TEXT: &str =
    "The meeting notes couldn't be written: the server restarted while writing them.";

// Why a recording can't start (the app shows them in its language).
pub const REC_NO_VOICE: &str = "Voice huddles aren't set up on this server yet.";
pub const REC_NO_AI: &str =
    "Meeting notes need the workspace's AI. Its owner can turn it on in Settings > AI.";
pub const REC_NO_WHISPER: &str =
    "This server can't write down recordings yet (whisper isn't set up on it).";
pub const REC_FAILED: &str = "The recording couldn't start. Try again in a moment.";

/// whisper.json: the whisper.cpp command and its models.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WhisperCfg {
    /// whisper-cli, e.g. /opt/homebrew/bin/whisper-cli
    pub command: String,
    /// The model, e.g. .../ggml-large-v3-turbo.bin
    pub model: String,
    /// A voice activity model (silero), which keeps whisper from making up
    /// words in silence; optional.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vad_model: Option<String>,
    /// Threads to use; whisper.cpp's own choice when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub threads: Option<u32>,
}

pub fn load_whisper(home: &Path) -> Option<WhisperCfg> {
    let text = std::fs::read_to_string(home.join(WHISPER_FILE)).ok()?;
    match serde_json::from_str::<WhisperCfg>(&text) {
        Ok(c) if Path::new(&c.model).exists() => Some(c),
        Ok(c) => {
            eprintln!("meeting notes: the whisper model {} isn't there", c.model);
            None
        }
        Err(e) => {
            eprintln!("meeting notes: {} can't be read: {}", WHISPER_FILE, e);
            None
        }
    }
}

/// A recording going on in a huddle.
pub(crate) struct Recording {
    /// true: stop it
    stop: watch::Sender<bool>,
}

/// One participant's audio in a recording, as it is written.
struct TrackOut {
    file: BufWriter<std::fs::File>,
    /// samples (at RATE) in the file so far
    written: u64,
    /// the remainder of the 48 kHz audio not yet taken down (under 3 samples)
    carry: Vec<i16>,
}

/// One participant's audio file once the recording ended.
#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub identity: String,
    /// what LiveKit calls them (their display name when they joined)
    pub name: String,
    pub path: PathBuf,
}

/// What a recording left.
#[derive(Clone, Debug)]
pub struct Recorded {
    pub tracks: Vec<Track>,
    pub secs: u64,
}

/// Who started a recording and where its notes go.
#[derive(Clone, Debug)]
struct Job {
    member: u64,
    channel: u64,
    lang: String,
    /// when it started (seconds since 1970)
    started: i64,
    dir: PathBuf,
}

/// Only one recording is written down at a time on the whole server.
static WRITING: Mutex<()> = Mutex::new(());

impl Hub {
    /// Whether this workspace's huddles can be recorded into meeting notes:
    /// voice, whisper and the AI are all set up.
    pub(crate) fn can_record(&self) -> bool {
        self.record_problem().is_none()
    }

    fn record_problem(&self) -> Option<&'static str> {
        if load_livekit(self.setup_home(LIVEKIT_FILE)).is_none() {
            return Some(REC_NO_VOICE);
        }
        if self.ai.locked().is_none() {
            return Some(REC_NO_AI);
        }
        if load_whisper(self.setup_home(WHISPER_FILE)).is_none() {
            return Some(REC_NO_WHISPER);
        }
        None
    }

    /// The conversation `channel` when `member` may be in its huddle.
    pub(crate) fn huddle_channel(&self, member: u64, channel: u64) -> Result<Value, String> {
        let g = self.state();
        let canon = g
            .canon
            .as_deref()
            .ok_or("There's no workspace on the server yet.")?;
        let ch = array_at(canon, "channels")
            .iter()
            .find(|c| c.get("id").and_then(|i| i.as_u64()) == Some(channel))
            .ok_or("That conversation isn't on the server yet. Try again in a moment.")?;
        if wb_sync::closed_to(ch, member) {
            return Err("You're not in that conversation.".into());
        }
        Ok(ch.clone())
    }

    /// `call_record`: start or stop recording `channel`'s huddle.
    pub(crate) fn call_record(
        self: &Arc<Self>,
        member: u64,
        channel: u64,
        on: bool,
        lang: &str,
    ) -> Result<(), String> {
        self.huddle_channel(member, channel)?;
        if !on {
            if let Some(r) = self.recordings.locked().get(&channel) {
                let _ = r.stop.send(true);
            }
            return Ok(());
        }
        if let Some(why) = self.record_problem() {
            return Err(why.into());
        }
        let cfg = load_livekit(self.setup_home(LIVEKIT_FILE)).ok_or(REC_NO_VOICE)?;
        let mut recordings = self.recordings.locked();
        if recordings.contains_key(&channel) {
            // already being recorded: pressing it twice does nothing
            return Ok(());
        }
        let started = now_ms() / 1000;
        let dir = self
            .home
            .join(RECORDINGS_DIR)
            .join(format!("{}-{}", channel, started));
        std::fs::create_dir_all(&dir).map_err(|e| {
            eprintln!("meeting notes: can't make {}: {}", dir.display(), e);
            REC_FAILED.to_string()
        })?;
        let token = call_token(
            &cfg,
            &self.room(channel),
            wb_net::RECORDER_IDENTITY,
            &say(lang, "Recording"),
            started,
        );
        let (stop_tx, stop_rx) = watch::channel(false);
        recordings.insert(channel, Arc::new(Recording { stop: stop_tx }));
        drop(recordings);
        println!(
            "meeting notes: member {} started recording the huddle of {}",
            member, channel
        );
        // the bot says it, naming who pressed Record
        let who = canon::shown_name(self.state().canon.as_deref(), member);
        self.post_as_workboard(member, channel, &started_text(lang, &who));
        let job = Job {
            member,
            channel,
            lang: lang.to_string(),
            started,
            dir: dir.clone(),
        };
        let hub = self.clone();
        let server_stop = self.stop.clone();
        let alone = self.record_alone;
        tokio::spawn(async move {
            let r = record(
                cfg.url,
                token,
                dir,
                stop_rx,
                server_stop,
                alone,
                Duration::from_secs(MAX_SECS),
            )
            .await;
            hub.recordings.locked().remove(&channel);
            let h = hub.clone();
            // writing it down takes minutes: off the async threads
            std::thread::spawn(move || h.write_notes(job, r));
        });
        Ok(())
    }

    /// Make `member`'s message `id` in `channel` say `text`, without an
    /// event. False when it isn't there any more (deleted).
    fn rewrite_message(self: &Arc<Self>, member: u64, channel: u64, id: u64, text: &str) -> bool {
        let text = text.to_string();
        self.server_edit(member, move |w| {
            let m = wb_sync::json::array_at_mut(w, "channels")
                .and_then(|cs| cs.iter_mut().find(|c| id_of(c) == Some(channel)))
                .and_then(|c| wb_sync::json::array_at_mut(c, "messages"))
                .and_then(|ms| ms.iter_mut().find(|m| id_of(m) == Some(id)))
                .and_then(|m| m.as_object_mut())
                .ok_or("The message isn't there any more.")?;
            m.insert("text".into(), json!(text));
            m.remove("event");
            Ok(())
        })
        .is_ok()
    }

    /// After a recording: say the notes are coming, write it down, sum it
    /// up, make the doc and put it in that message. Runs on its own thread;
    /// always removes the recording's files.
    fn write_notes(self: &Arc<Self>, job: Job, recorded: Result<Recorded, String>) {
        let lang = job.lang.as_str();
        // only when there is something to write down: otherwise the answer
        // comes at once
        let writing = match &recorded {
            Ok(r) if !r.tracks.is_empty() => self.post_as_workboard_with(
                job.member,
                job.channel,
                &say(lang, WRITING_TEXT),
                Some(WRITING_EVENT),
            ),
            _ => None,
        };
        let r = self.notes_from(&job, recorded);
        let _ = std::fs::remove_dir_all(&job.dir);
        let text = match r {
            Ok(Some((doc, title, summary))) => {
                self.add_to_meeting(&job, doc);
                // the doc's title already starts "Meeting notes:" (`notes_title`)
                let mut text = format!("[{}](workboard://doc/{})", title, doc);
                if !summary.is_empty() {
                    text.push_str("\n\n");
                    text.push_str(&summary);
                }
                text
            }
            Ok(None) => say(
                lang,
                "Nothing was said in the recording, so there are no meeting notes.",
            ),
            Err(why) => {
                eprintln!("meeting notes for {}: {}", job.channel, why);
                say(
                    lang,
                    "The meeting notes couldn't be written from the recording.",
                )
            }
        };
        let rewritten =
            writing.is_some_and(|id| self.rewrite_message(job.member, job.channel, id, &text));
        if !rewritten {
            self.post_as_workboard(job.member, job.channel, &text);
        }
    }

    /// Put the notes `doc` with the meeting that was recorded, if there is one.
    fn add_to_meeting(self: &Arc<Self>, job: &Job, doc: u64) {
        let meeting = {
            let g = self.state();
            let meetings = wb_sync::json::get_path(
                g.canon.as_deref().unwrap_or(&Value::Null),
                "extra.meetings",
            );
            meeting_of(
                meetings.and_then(|m| m.as_array()).map_or(&[], |m| m),
                job.channel,
                job.started,
            )
        };
        let Some(meeting) = meeting else { return };
        let r = self.server_edit(job.member, move |w| {
            let m = w
                .pointer_mut("/extra/meetings")
                .and_then(|m| m.as_array_mut())
                .and_then(|ms| ms.iter_mut().find(|m| id_of(m) == Some(meeting)))
                .and_then(|m| m.as_object_mut())
                .ok_or("The meeting isn't there any more.")?;
            let docs = m.entry("docs").or_insert_with(|| json!([]));
            if !docs.is_array() {
                *docs = json!([]);
            }
            if let Some(d) = docs.as_array_mut() {
                d.push(json!(doc));
            }
            Ok(())
        });
        if let Err(why) = r {
            // the doc and the message are there all the same
            eprintln!(
                "meeting notes for {}: not put with the meeting: {}",
                job.channel, why
            );
        }
    }

    /// When the server starts: the notes it was writing when it stopped
    /// are lost with their recordings (`clear_leftovers`), so their
    /// "Writing the meeting notes" messages say so instead.
    pub(crate) fn finish_unwritten_notes(self: &Arc<Self>) {
        let unwritten: Vec<(u64, u64, u64, String)> = {
            let g = self.state();
            array_at(g.canon.as_deref().unwrap_or(&Value::Null), "channels")
                .iter()
                .flat_map(|c| {
                    array_at(c, "messages")
                        .iter()
                        .filter(|m| m.get("event").and_then(|e| e.as_str()) == Some(WRITING_EVENT))
                        .filter_map(move |m| {
                            Some((
                                m.get("author")?.as_u64()?,
                                id_of(c)?,
                                id_of(m)?,
                                m.get("text")?.as_str()?.to_string(),
                            ))
                        })
                })
                .collect()
        };
        for (member, channel, id, text) in unwritten {
            // in the language it was written in
            let lang = if text == say("ko", WRITING_TEXT) {
                "ko"
            } else {
                "en"
            };
            if self.rewrite_message(member, channel, id, &say(lang, LOST_TEXT)) {
                println!(
                    "meeting notes: the notes for {} were lost in a restart",
                    channel
                );
            }
        }
    }

    /// The doc made from a recording: (its id, title, summary for the
    /// message); None when nothing was said.
    fn notes_from(
        self: &Arc<Self>,
        job: &Job,
        recorded: Result<Recorded, String>,
    ) -> Result<Option<(u64, String, String)>, String> {
        let recorded = recorded?;
        if recorded.tracks.is_empty() {
            return Ok(None);
        }
        let whisper =
            load_whisper(self.setup_home(WHISPER_FILE)).ok_or("whisper isn't set up any more")?;
        let _one = WRITING.locked();
        let began = Instant::now();
        let wav = job.dir.join("mix.wav");
        let paths: Vec<PathBuf> = recorded.tracks.iter().map(|t| t.path.clone()).collect();
        let energy = mix_files(&paths, &wav)?;
        let segments = transcribe(&whisper, &wav, &job.lang)?;
        let names = self.speaker_names(&recorded.tracks);
        let lines = attribute(&segments, &energy, &names);
        println!(
            "meeting notes: wrote down {}s of the huddle of {} in {}s ({} parts)",
            recorded.secs,
            job.channel,
            began.elapsed().as_secs(),
            lines.len()
        );
        if lines.is_empty() {
            return Ok(None);
        }
        let transcript = transcript_text(&lines);
        let channel_name = self
            .huddle_channel(job.member, job.channel)
            .map(|c| channel_label(&c, &self.names()))
            .unwrap_or_default();
        let notes = match self.ai.locked().clone() {
            Some(ai) => sum_up(&ai, &transcript, &channel_name, &job.lang),
            None => Err("the AI was turned off".to_string()),
        };
        let notes = match notes {
            Ok(n) => Some(n),
            Err(why) => {
                // the transcript is still worth keeping
                eprintln!("meeting notes for {}: no summary: {}", job.channel, why);
                None
            }
        };
        let title = notes_title(&job.lang, &channel_name, job.started);
        let body = doc_body(&job.lang, notes.as_deref(), &transcript);
        let summary = notes.as_deref().map(first_section).unwrap_or_default();
        let private = self
            .huddle_channel(job.member, job.channel)
            .map(|c| {
                c.get("kind").and_then(|k| k.as_str()) == Some("Direct")
                    || c.get("private").and_then(|p| p.as_bool()) == Some(true)
            })
            .unwrap_or(true);
        let id = self.make_notes_doc(job.member, &title, &body, private)?;
        Ok(Some((id, title, summary)))
    }

    /// Display names of the members, by id.
    fn names(&self) -> HashMap<u64, String> {
        let g = self.state();
        array_at(g.canon.as_deref().unwrap_or(&Value::Null), "members")
            .iter()
            .filter_map(|m| Some((m.get("id")?.as_u64()?, wb_sync::json::shown_name(m))))
            .collect()
    }

    /// What to call each track's speaker: the member's name now, else what
    /// LiveKit called them.
    fn speaker_names(&self, tracks: &[Track]) -> Vec<String> {
        let names = self.names();
        tracks
            .iter()
            .map(|t| {
                wb_net::identity_member(&t.identity)
                    .and_then(|m| names.get(&m).cloned())
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| t.name.clone())
            })
            .collect()
    }

    /// Add the meeting notes doc as `member`; its id.
    fn make_notes_doc(
        self: &Arc<Self>,
        member: u64,
        title: &str,
        body: &str,
        private: bool,
    ) -> Result<u64, String> {
        let id = wb_sync::random_u64() >> 12;
        let now = now_ms() / 1000;
        let doc = json!({
            "id": id,
            "space": null,
            "owner": member,
            "private": private,
            "archived": false,
            "meeting_note": true,
            // the AI wrote it: listed on the apps' Artifacts page
            "ai": "notes",
            "parent": null,
            "title": title,
            "body": body,
            "created": now,
            "updated": now,
            "versions": [{"id": wb_sync::random_u64() >> 12, "by": member, "at": now, "title": title, "body": body}],
        });
        self.mcp_edit(member, move |w| {
            wb_sync::json::array_at_mut(w, "docs")
                .ok_or("The workspace has no docs place.")?
                .push(doc);
            Ok(())
        })?;
        Ok(id)
    }
}

use wb_sync::json::{array_at, id_of};

/// The meeting a recording of `channel`'s huddle begun at `started` (seconds
/// since 1970) was: held in that conversation on that day (this computer's),
/// and starting an hour later at most. Of several, the nearest.
pub fn meeting_of(meetings: &[Value], channel: u64, started: i64) -> Option<u64> {
    use chrono::TimeZone;
    let at = chrono::Local
        .timestamp_opt(started, 0)
        .single()?
        .naive_local();
    let day = at.date().to_string();
    meetings
        .iter()
        .filter(|m| m.get("channel").and_then(|c| c.as_u64()) == Some(channel))
        .filter(|m| m.get("date").and_then(|d| d.as_str()) == Some(&day))
        .filter_map(|m| {
            let time = m.get("time").and_then(|t| t.as_str()).unwrap_or("");
            // (a time that can't be read could be any)
            let off = chrono::NaiveTime::parse_from_str(time.trim(), "%H:%M")
                .map_or(0, |t| (at - at.date().and_time(t)).num_seconds());
            (off >= -3600).then_some((off.abs(), id_of(m)?))
        })
        .min()
        .map(|(_, id)| id)
}

/// "#general", or the people's names for a DM.
fn channel_label(ch: &Value, names: &HashMap<u64, String>) -> String {
    if ch.get("kind").and_then(|k| k.as_str()) == Some("Direct") {
        let people: Vec<String> = array_at(ch, "members")
            .iter()
            .filter_map(|m| names.get(&m.as_u64()?).cloned())
            .collect();
        return people.join(", ");
    }
    format!("#{}", ch.get("name").and_then(|n| n.as_str()).unwrap_or(""))
}

// --------------------------------------------------------------- recording

/// Record the huddle at `url` (joining with `token`) into one file per
/// participant in `dir`, until `stop` says so, the server stops, nobody
/// else has been there for `alone`, or `max` has passed.
pub async fn record(
    url: String,
    token: String,
    dir: PathBuf,
    mut stop: watch::Receiver<bool>,
    mut server_stop: watch::Receiver<bool>,
    alone: Duration,
    max: Duration,
) -> Result<Recorded, String> {
    let mut options = RoomOptions::default();
    // audio only: video and screens would come all the way here for nothing
    options.auto_subscribe = false;
    let (room, mut events) = Room::connect(&url, &token, options)
        .await
        .map_err(|e| format!("couldn't join the huddle: {}", e))?;
    let start = Instant::now();
    let mut outs: HashMap<String, (Track, Arc<Mutex<TrackOut>>)> = HashMap::new();
    let mut tasks = vec![];
    for p in room.remote_participants().values() {
        for publication in p.track_publications().values() {
            if publication.kind() == TrackKind::Audio {
                publication.set_subscribed(true);
            }
        }
    }
    let mut alone_since: Option<Instant> = None;
    let mut tick = tokio::time::interval(Duration::from_millis(250));
    let mut failed = None;
    loop {
        tokio::select! {
            ev = events.recv() => match ev {
                None => break,
                Some(RoomEvent::Disconnected { reason }) => {
                    failed = Some(format!("left the huddle ({:?})", reason));
                    break;
                }
                Some(RoomEvent::TrackPublished { publication, .. }) => {
                    if publication.kind() == TrackKind::Audio {
                        publication.set_subscribed(true);
                    }
                }
                Some(RoomEvent::TrackSubscribed { track: RemoteTrack::Audio(t), participant, .. }) => {
                    let id = participant.identity().to_string();
                    if !outs.contains_key(&id) {
                        let path = dir.join(format!("track-{}.pcm", outs.len()));
                        let file = match std::fs::File::create(&path) {
                            Ok(f) => f,
                            Err(e) => {
                                failed = Some(format!("can't write {}: {}", path.display(), e));
                                break;
                            }
                        };
                        let track = Track { identity: id.clone(), name: participant.name(), path };
                        let out = TrackOut { file: BufWriter::new(file), written: 0, carry: vec![] };
                        outs.insert(id.clone(), (track, Arc::new(Mutex::new(out))));
                    }
                    let out = outs[&id].1.clone();
                    tasks.push(tokio::spawn(take_down(t, out, start)));
                }
                _ => {}
            },
            _ = tick.tick() => {
                if room.remote_participants().keys().any(|i| !wb_net::is_recorder(i.as_str())) {
                    alone_since = None;
                } else if alone_since.get_or_insert_with(Instant::now).elapsed() >= alone {
                    break;
                }
                if start.elapsed() >= max {
                    break;
                }
            }
            r = stop.changed() => if r.is_err() || *stop.borrow() { break },
            r = server_stop.changed() => if r.is_err() || *server_stop.borrow() { break },
        }
    }
    for t in &tasks {
        t.abort();
    }
    let _ = room.close().await;
    let secs = start.elapsed().as_secs();
    let mut tracks = vec![];
    for (track, out) in outs.into_values() {
        let mut o = out.locked();
        // everyone's file runs to the end, so they line up when mixed
        let end = secs * RATE as u64;
        let pad = end.saturating_sub(o.written);
        let _ = write_silence(&mut o, pad);
        o.file
            .flush()
            .map_err(|e| format!("can't write {}: {}", track.path.display(), e))?;
        tracks.push(track);
    }
    if let Some(why) = failed {
        // what was recorded until then still counts
        eprintln!("meeting notes: the recording ended early: {}", why);
        if tracks.is_empty() {
            return Err(why);
        }
    }
    tracks.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(Recorded { tracks, secs })
}

/// Write one participant's audio as it arrives, lined up with the clock:
/// where nothing came (muted, joined later) the file gets silence.
async fn take_down(track: RemoteAudioTrack, out: Arc<Mutex<TrackOut>>, start: Instant) {
    use futures_util::StreamExt;
    let mut stream = NativeAudioStream::new(track.rtc_track(), IN_RATE as i32, 1);
    while let Some(frame) = stream.next().await {
        let mut o = out.locked();
        let samples = down_sample(&mut o.carry, &frame.data);
        let n = samples.len() as u64;
        let now = (start.elapsed().as_millis() as u64) * RATE as u64 / 1000;
        let at = now.saturating_sub(n);
        // more than a tenth of a second missing: fill it with silence
        if at > o.written + RATE as u64 / 10 {
            let gap = at - o.written;
            if write_silence(&mut o, gap).is_err() {
                return;
            }
        }
        let mut bytes = Vec::with_capacity(samples.len() * 2);
        for s in &samples {
            bytes.extend_from_slice(&s.to_le_bytes());
        }
        if o.file.write_all(&bytes).is_err() {
            return;
        }
        o.written += n;
    }
}

fn write_silence(o: &mut TrackOut, samples: u64) -> std::io::Result<()> {
    let zeros = [0u8; 4096];
    let mut left = samples * 2;
    while left > 0 {
        let n = left.min(zeros.len() as u64) as usize;
        o.file.write_all(&zeros[..n])?;
        left -= n as u64;
    }
    o.written += samples;
    Ok(())
}

/// 48 kHz to 16 kHz: the mean of each three samples (`carry` keeps what
/// didn't make a whole three until the next frame).
pub fn down_sample(carry: &mut Vec<i16>, data: &[i16]) -> Vec<i16> {
    carry.extend_from_slice(data);
    let k = (IN_RATE / RATE) as usize;
    let whole = carry.len() / k * k;
    let out = carry[..whole]
        .chunks(k)
        .map(|c| (c.iter().map(|s| *s as i32).sum::<i32>() / k as i32) as i16)
        .collect();
    carry.drain(..whole);
    out
}

// ------------------------------------------------------- writing it down

/// Samples read from each track at a time while mixing (`mix_files`): ten
/// seconds, a whole number of loudness windows.
const MIX_CHUNK: usize = RATE as usize * 10;

/// Mix the tracks' PCM files (`Track::path`) into the WAV file `wav` and
/// measure how loud each track is on the way (`loudness`, per track). A
/// piece at a time: a long huddle of many people is gigabytes of samples,
/// which mustn't all be read in at once.
pub fn mix_files(tracks: &[PathBuf], wav: &Path) -> Result<Vec<Vec<f32>>, String> {
    let mut readers = tracks
        .iter()
        .map(|p| {
            std::fs::File::open(p)
                .map(std::io::BufReader::new)
                .map_err(|e| format!("can't read {}: {}", p.display(), e))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut energy = vec![vec![]; tracks.len()];
    let written = (|| -> std::io::Result<()> {
        let mut w = BufWriter::new(std::fs::File::create(wav)?);
        // the length goes in once the samples are written
        wav_header(&mut w, 0)?;
        let mut bytes = vec![0u8; MIX_CHUNK * 2];
        let mut samples_out: u64 = 0;
        loop {
            let mut chunks = Vec::with_capacity(readers.len());
            for (r, e) in readers.iter_mut().zip(energy.iter_mut()) {
                let n = fill(r, &mut bytes)?;
                let chunk: Vec<i16> = bytes[..n / 2 * 2]
                    .chunks_exact(2)
                    .map(|b| i16::from_le_bytes([b[0], b[1]]))
                    .collect();
                e.extend(loudness(&chunk));
                chunks.push(chunk);
            }
            let mixed = mix(&chunks);
            if mixed.is_empty() {
                break;
            }
            for s in &mixed {
                w.write_all(&s.to_le_bytes())?;
            }
            samples_out += mixed.len() as u64;
        }
        let mut f = w.into_inner().map_err(|e| e.into_error())?;
        use std::io::Seek;
        f.seek(std::io::SeekFrom::Start(0))?;
        wav_header(&mut f, samples_out)?;
        f.flush()
    })();
    written.map_err(|e| format!("can't write the mix: {}", e))?;
    Ok(energy)
}

/// Read `r` into `buf` until it is full or `r` ends: how many bytes.
fn fill(r: &mut impl Read, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match r.read(&mut buf[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(n)
}

/// Everyone's audio added together (held within range).
pub fn mix(tracks: &[Vec<i16>]) -> Vec<i16> {
    let len = tracks.iter().map(|t| t.len()).max().unwrap_or(0);
    (0..len)
        .map(|i| {
            let sum: i32 = tracks
                .iter()
                .filter_map(|t| t.get(i))
                .map(|s| *s as i32)
                .sum();
            sum.clamp(i16::MIN as i32, i16::MAX as i32) as i16
        })
        .collect()
}

/// A 16-bit mono WAV file at RATE.
pub fn write_wav(path: &Path, samples: &[i16]) -> std::io::Result<()> {
    let mut w = BufWriter::new(std::fs::File::create(path)?);
    wav_header(&mut w, samples.len() as u64)?;
    for s in samples {
        w.write_all(&s.to_le_bytes())?;
    }
    w.flush()
}

/// The 44 bytes before the samples of a 16-bit mono WAV at RATE with
/// `samples` of them.
fn wav_header(w: &mut impl Write, samples: u64) -> std::io::Result<()> {
    let data_len = (samples * 2).min(u32::MAX as u64 - 36) as u32;
    w.write_all(b"RIFF")?;
    w.write_all(&(36 + data_len).to_le_bytes())?;
    w.write_all(b"WAVEfmt ")?;
    w.write_all(&16u32.to_le_bytes())?;
    w.write_all(&1u16.to_le_bytes())?; // PCM
    w.write_all(&1u16.to_le_bytes())?; // mono
    w.write_all(&RATE.to_le_bytes())?;
    w.write_all(&(RATE * 2).to_le_bytes())?;
    w.write_all(&2u16.to_le_bytes())?;
    w.write_all(&16u16.to_le_bytes())?;
    w.write_all(b"data")?;
    w.write_all(&data_len.to_le_bytes())
}

/// How loud a track is in each WINDOW_MS window (root mean square, 0..1).
pub fn loudness(samples: &[i16]) -> Vec<f32> {
    let n = (RATE as u64 * WINDOW_MS / 1000) as usize;
    samples
        .chunks(n)
        .map(|c| {
            let sum: f32 = c.iter().map(|s| (*s as f32 / 32768.0).powi(2)).sum();
            (sum / c.len() as f32).sqrt()
        })
        .collect()
}

/// A part whisper wrote down: from and to (ms into the recording), and what was said.
#[derive(Clone, Debug, PartialEq)]
pub struct Segment {
    pub from: u64,
    pub to: u64,
    pub text: String,
}

/// Run whisper.cpp on `wav`; the parts it wrote down.
pub fn transcribe(cfg: &WhisperCfg, wav: &Path, lang: &str) -> Result<Vec<Segment>, String> {
    let out_base = wav.with_extension("");
    let language = match lang {
        "ko" | "en" | "ja" => lang,
        _ => "auto",
    };
    let wav_s = wav.to_string_lossy().to_string();
    let out_s = out_base.to_string_lossy().to_string();
    let threads = cfg.threads.map(|t| t.to_string());
    let mut args: Vec<&str> = vec![
        "-m", &cfg.model, "-f", &wav_s, "-l", language, "-oj", "-of", &out_s, "-np",
    ];
    if let Some(t) = &threads {
        args.extend(["-t", t]);
    }
    if let Some(v) = &cfg.vad_model {
        args.extend(["--vad", "-vm", v]);
    }
    let out = crate::curl::run(&cfg.command, &args, b"")?;
    if !out.status.success() {
        return Err(format!(
            "whisper failed ({:?}): {}",
            out.status.code(),
            String::from_utf8_lossy(&out.stderr)
                .lines()
                .rev()
                .take(5)
                .collect::<Vec<_>>()
                .join(" / ")
        ));
    }
    let json_path = out_base.with_extension("json");
    let text = std::fs::read(&json_path)
        .map_err(|e| format!("whisper wrote no {}: {}", json_path.display(), e))?;
    parse_whisper(&String::from_utf8_lossy(&text))
}

/// The parts in whisper.cpp's JSON output (`-oj`).
pub fn parse_whisper(text: &str) -> Result<Vec<Segment>, String> {
    let v: Value =
        serde_json::from_str(text).map_err(|e| format!("whisper's output can't be read: {}", e))?;
    Ok(array_at(&v, "transcription")
        .iter()
        .filter_map(|s| {
            let text = s.get("text")?.as_str()?.trim().to_string();
            let from = s["offsets"]["from"].as_u64()?;
            let to = s["offsets"]["to"].as_u64()?;
            (!text.is_empty() && !is_noise(&text)).then_some(Segment { from, to, text })
        })
        .collect())
}

/// What whisper writes for sounds rather than words: "[Music]", "(웃음)".
fn is_noise(text: &str) -> bool {
    let t = text.trim();
    (t.starts_with('[') && t.ends_with(']')) || (t.starts_with('(') && t.ends_with(')'))
}

/// A line of the transcript: when (ms), who, what.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub at: u64,
    pub who: String,
    pub text: String,
}

/// Who said each part: the track loudest over its time (`energy` per track
/// per WINDOW_MS, `names` per track). Parts in a row by the same person
/// become one line.
pub fn attribute(segments: &[Segment], energy: &[Vec<f32>], names: &[String]) -> Vec<Line> {
    let mut lines: Vec<Line> = vec![];
    let mut last: Option<usize> = None;
    for s in segments {
        let (a, b) = (
            (s.from / WINDOW_MS) as usize,
            ((s.to + WINDOW_MS - 1) / WINDOW_MS) as usize,
        );
        let loudest = energy
            .iter()
            .enumerate()
            .map(|(i, e)| {
                let sum: f32 = e.iter().skip(a).take(b.saturating_sub(a).max(1)).sum();
                (i, sum)
            })
            .filter(|(_, sum)| *sum > 0.0)
            .max_by(|x, y| x.1.total_cmp(&y.1))
            .map(|(i, _)| i);
        let who = loudest.or(last);
        last = who;
        let name = who
            .and_then(|i| names.get(i).cloned())
            .unwrap_or_else(|| "?".into());
        match lines.last_mut() {
            Some(l) if l.who == name => {
                l.text.push(' ');
                l.text.push_str(&s.text);
            }
            _ => lines.push(Line {
                at: s.from,
                who: name,
                text: s.text.clone(),
            }),
        }
    }
    lines
}

/// "[mm:ss] Name: what they said", a line each ("[h:mm:ss]" past an hour).
pub fn transcript_text(lines: &[Line]) -> String {
    lines
        .iter()
        .map(|l| format!("[{}] {}: {}", clock(l.at), l.who, l.text))
        .collect::<Vec<_>>()
        .join("\n")
}

fn clock(ms: u64) -> String {
    let s = ms / 1000;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}

// ------------------------------------------------------------- summing up

/// The meeting notes the AI writes from `transcript` (markdown).
pub fn sum_up(
    ai: &ai::AiSetup,
    transcript: &str,
    channel: &str,
    lang: &str,
) -> Result<String, String> {
    let body = notes_request(&ai.model, transcript, channel, lang);
    let mut out = String::new();
    let usage = ai
        .claude
        .stream(&body, &mut |t| out.push_str(t), &|| false)?;
    println!(
        "AI: meeting notes, {} tokens in ({} cached), {} out",
        usage.input, usage.cached, usage.output
    );
    let out = out.trim().to_string();
    if out.is_empty() {
        return Err("the AI wrote nothing".into());
    }
    Ok(out)
}

/// The request for meeting notes.
pub fn notes_request(model: &str, transcript: &str, channel: &str, lang: &str) -> Value {
    let headings = if lang == "ko" {
        "## 요약, ## 결정한 것, ## 할 일, ## 논의한 내용, ## 남은 질문"
    } else {
        "## Summary, ## Decisions, ## Action items, ## Discussion, ## Open questions"
    };
    let system = format!(
        "You write meeting notes from the transcript of a team's voice call in Workboard, \
         a work app. The transcript was written down by speech recognition: it has \
         mistakes, so read past them, and fix names and words that are clearly misheard. \
         Each line is \"[time] Name: what they said\"; the names come from who was \
         loudest, so a line now and then may be under the wrong name.\n\n\
         Write the notes in markdown with these headings, in this order: {}. \
         Under Summary: two to four sentences on what the call was about and where it \
         ended. Decisions: what was decided, one bullet each. Action items: \
         \"- [ ] Name: what to do\" with the date when one was said. Discussion: the \
         topics in the order they came up, a short ### heading each with bullets of \
         what was said. Open questions: what was left unanswered. Leave out a section \
         that would be empty, except Summary. Write only what was said: no guesses, no \
         advice, nothing about the transcript's quality. No title above the first \
         heading, and nothing after the notes. {}",
        headings,
        match lang {
            "ko" => "Write in Korean.",
            _ => "Write in the language of the transcript.",
        }
    );
    let transcript = cut_bytes(transcript, MAX_TRANSCRIPT);
    let user = format!(
        "The call was in {}.\n\n<transcript>\n{}\n</transcript>",
        if channel.is_empty() {
            "a conversation"
        } else {
            channel
        },
        transcript
    );
    ai::request(
        model,
        vec![json!({"type": "text", "text": system})],
        vec![json!({"role": "user", "content": user})],
        "medium",
        None,
    )
}

fn cut_bytes(s: &str, n: usize) -> &str {
    if s.len() <= n {
        return s;
    }
    let mut end = n;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// "Meeting notes: #general, 2026-11-29 14:05" in the server's time zone.
pub fn notes_title(lang: &str, channel: &str, started: i64) -> String {
    use chrono::TimeZone;
    let when = chrono::Local
        .timestamp_opt(started, 0)
        .single()
        .map(|t| t.format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_default();
    let label = if lang == "ko" {
        "회의록"
    } else {
        "Meeting notes"
    };
    if channel.is_empty() {
        format!("{}: {}", label, when)
    } else {
        format!("{}: {}, {}", label, channel, when)
    }
}

/// The doc: the notes (when the AI wrote them), then the whole transcript.
pub fn doc_body(lang: &str, notes: Option<&str>, transcript: &str) -> String {
    let heading = if lang == "ko" {
        "## 전체 기록"
    } else {
        "## Transcript"
    };
    let mut body = String::new();
    match notes {
        Some(n) => {
            body.push_str(n.trim());
            body.push_str("\n\n");
        }
        None => body.push_str(if lang == "ko" {
            "AI 요약을 만들지 못해 받아 적은 내용만 남겼습니다.\n\n"
        } else {
            "The AI couldn't sum this up, so here is what was said.\n\n"
        }),
    }
    body.push_str(heading);
    body.push_str("\n\n");
    // a line each (a blank line between, so each stays its own paragraph)
    body.push_str(&transcript.replace('\n', "\n\n"));
    if body.chars().count() > MAX_DOC {
        body = body.chars().take(MAX_DOC).collect();
    }
    body
}

/// The text under the notes' first heading (the summary), for the message.
pub fn first_section(notes: &str) -> String {
    let mut out = vec![];
    let mut inside = false;
    for line in notes.lines() {
        if line.starts_with("## ") {
            if inside {
                break;
            }
            inside = true;
            continue;
        }
        if inside {
            out.push(line);
        }
    }
    let text = out.join("\n").trim().to_string();
    if text.chars().count() > MAX_SUMMARY {
        let cut: String = text.chars().take(MAX_SUMMARY).collect();
        format!("{}\u{2026}", cut.trim_end())
    } else {
        text
    }
}

/// What the server writes in the conversation, in the asker's language.
pub fn say(lang: &str, en: &str) -> String {
    if lang != "ko" {
        return en.to_string();
    }
    match en {
        "Recording" => "녹음 중",
        "{} started recording this huddle. The meeting notes will follow when it ends." => {
            "{}님이 허들 녹음을 시작했습니다. 끝나면 회의록을 올리겠습니다."
        }
        "Started recording this huddle. The meeting notes will follow when it ends." => {
            "허들 녹음을 시작했습니다. 끝나면 회의록을 올리겠습니다."
        }
        "Nothing was said in the recording, so there are no meeting notes." => {
            "녹음에 말소리가 없어 회의록을 만들지 않았습니다."
        }
        "The meeting notes couldn't be written from the recording." => {
            "녹음으로 회의록을 만들지 못했습니다."
        }
        WRITING_TEXT => "녹음을 마쳤습니다. 회의록을 만드는 중입니다. 몇 분 걸립니다.",
        LOST_TEXT => "서버가 회의록을 만드는 중에 다시 시작되어 회의록을 만들지 못했습니다.",
        _ => en,
    }
    .to_string()
}

/// What the bot says when a recording starts, naming `who` pressed Record
/// (when they have a name).
pub fn started_text(lang: &str, who: &str) -> String {
    if who.is_empty() {
        return say(
            lang,
            "Started recording this huddle. The meeting notes will follow when it ends.",
        );
    }
    say(
        lang,
        "{} started recording this huddle. The meeting notes will follow when it ends.",
    )
    .replacen("{}", who, 1)
}

/// Remove recordings a stopped server left behind (none survive a restart).
pub(crate) fn clear_leftovers(home: &Path) {
    let dir = home.join(RECORDINGS_DIR);
    if dir.exists() {
        match std::fs::remove_dir_all(&dir) {
            Ok(()) => println!("meeting notes: removed recordings left from before"),
            Err(e) => eprintln!("meeting notes: can't remove {}: {}", dir.display(), e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn down_sampling_keeps_what_does_not_make_three() {
        let mut carry = vec![];
        assert_eq!(down_sample(&mut carry, &[3, 6, 9, 30]), vec![6]);
        assert_eq!(carry, vec![30]);
        assert_eq!(down_sample(&mut carry, &[60, 90]), vec![60]);
        assert!(carry.is_empty());
    }

    #[test]
    fn a_mix_adds_everyone_and_stays_in_range() {
        let m = mix(&[vec![100, 30_000, -30_000], vec![1, 30_000]]);
        assert_eq!(m, vec![101, i16::MAX, -30_000]);
    }

    /// Mixing a piece at a time from the files makes the same WAV and the
    /// same loudness as mixing everything at once: across pieces, with
    /// tracks of different lengths and a file cut mid-sample.
    #[test]
    fn mixing_from_files_a_piece_at_a_time_is_the_same_as_all_at_once() {
        let home = std::env::temp_dir().join(format!("wb-mixf-{:x}", wb_sync::random_u64()));
        std::fs::create_dir_all(&home).unwrap();
        let n = MIX_CHUNK * 2 + MIX_CHUNK / 2 + 7;
        let a: Vec<i16> = (0..n).map(|i| ((i * 37) % 40_000) as i32 as i16).collect();
        let b: Vec<i16> = (0..MIX_CHUNK + 1234)
            .map(|i| (((i * 91) % 50_000) as i32 - 20_000) as i16)
            .collect();
        let write = |name: &str, s: &[i16], extra: &[u8]| -> PathBuf {
            let p = home.join(name);
            let mut bytes: Vec<u8> = s.iter().flat_map(|x| x.to_le_bytes()).collect();
            bytes.extend_from_slice(extra);
            std::fs::write(&p, bytes).unwrap();
            p
        };
        let pa = write("a.pcm", &a, &[]);
        let pb = write("b.pcm", &b, &[9]);
        let streamed = home.join("streamed.wav");
        let energy = mix_files(&[pa, pb], &streamed).unwrap();
        let whole = home.join("whole.wav");
        write_wav(&whole, &mix(&[a.clone(), b.clone()])).unwrap();
        assert_eq!(
            std::fs::read(&streamed).unwrap(),
            std::fs::read(&whole).unwrap()
        );
        assert_eq!(energy, vec![loudness(&a), loudness(&b)]);
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn a_wav_has_its_header_and_samples() {
        let home = std::env::temp_dir().join(format!("wb-wav-{:x}", wb_sync::random_u64()));
        std::fs::create_dir_all(&home).unwrap();
        let p = home.join("a.wav");
        write_wav(&p, &[1, -1, 2]).unwrap();
        let b = std::fs::read(&p).unwrap();
        assert_eq!(&b[..4], b"RIFF");
        assert_eq!(&b[8..16], b"WAVEfmt ");
        assert_eq!(u32::from_le_bytes(b[24..28].try_into().unwrap()), RATE);
        assert_eq!(b.len(), 44 + 6);
        assert_eq!(i16::from_le_bytes([b[46], b[47]]), -1);
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn whisper_output_becomes_parts_without_sounds() {
        let text = r#"{"systeminfo": "x", "transcription": [
            {"timestamps": {"from": "00:00:00,000", "to": "00:00:02,500"}, "offsets": {"from": 0, "to": 2500}, "text": " 안녕하세요."},
            {"offsets": {"from": 2500, "to": 4000}, "text": " [음악]"},
            {"offsets": {"from": 4000, "to": 4100}, "text": "  "},
            {"offsets": {"from": 4100, "to": 7000}, "text": " 시작할게요"}
        ]}"#;
        let s = parse_whisper(text).unwrap();
        assert_eq!(
            s,
            vec![
                Segment {
                    from: 0,
                    to: 2500,
                    text: "안녕하세요.".into()
                },
                Segment {
                    from: 4100,
                    to: 7000,
                    text: "시작할게요".into()
                },
            ]
        );
        assert!(parse_whisper("not json").is_err());
    }

    #[test]
    fn the_loudest_track_said_each_part_and_runs_join_up() {
        // two tracks, 100 ms windows: Ann talks for the first second, Bo after
        let mut ann = vec![0.0f32; 30];
        let mut bo = vec![0.0f32; 30];
        for w in ann.iter_mut().take(10) {
            *w = 0.5;
        }
        for w in bo.iter_mut().skip(10) {
            *w = 0.4;
        }
        // Bo's microphone hears Ann a little too
        for w in bo.iter_mut().take(10) {
            *w = 0.05;
        }
        let names = vec!["Ann".to_string(), "Bo".to_string()];
        let seg = |from, to, t: &str| Segment {
            from,
            to,
            text: t.into(),
        };
        let lines = attribute(
            &[
                seg(0, 400, "Hi."),
                seg(400, 950, "Let's start."),
                seg(1000, 2000, "Sure."),
                // silence everywhere: whoever spoke last
                seg(3500, 3900, "Okay."),
            ],
            &[ann, bo],
            &names,
        );
        assert_eq!(
            lines,
            vec![
                Line {
                    at: 0,
                    who: "Ann".into(),
                    text: "Hi. Let's start.".into()
                },
                Line {
                    at: 1000,
                    who: "Bo".into(),
                    text: "Sure. Okay.".into()
                },
            ]
        );
        assert_eq!(
            transcript_text(&lines),
            "[00:00] Ann: Hi. Let's start.\n[00:01] Bo: Sure. Okay."
        );
        assert_eq!(clock(3_725_000), "1:02:05");
    }

    #[test]
    fn loudness_is_measured_per_window() {
        let mut s = vec![0i16; RATE as usize / 10];
        s.extend(vec![16384i16; RATE as usize / 10]);
        let l = loudness(&s);
        assert_eq!(l.len(), 2);
        assert_eq!(l[0], 0.0);
        assert!((l[1] - 0.5).abs() < 0.001);
    }

    #[test]
    fn the_doc_has_the_notes_then_the_transcript() {
        let notes = "## 요약\n회의 요약입니다.\n둘째 줄.\n\n## 할 일\n- [ ] Ann: 보고서";
        let body = doc_body("ko", Some(notes), "[00:00] Ann: 안녕\n[00:03] Bo: 네");
        assert!(body.starts_with("## 요약\n"));
        assert!(body.contains("## 전체 기록\n\n[00:00] Ann: 안녕\n\n[00:03] Bo: 네"));
        assert_eq!(first_section(notes), "회의 요약입니다.\n둘째 줄.");
        let no_ai = doc_body("en", None, "[00:00] Ann: hi");
        assert!(no_ai.starts_with("The AI couldn't sum this up"));
        assert!(no_ai.contains("## Transcript"));
        let long = format!("## Summary\n{}", "a".repeat(MAX_SUMMARY + 10));
        assert_eq!(first_section(&long).chars().count(), MAX_SUMMARY + 1);
    }

    #[test]
    fn the_request_asks_for_notes_in_the_language() {
        let b = notes_request("claude-opus-5-5", "[00:00] Ann: 안녕", "#general", "ko");
        let system = b["system"][0]["text"].as_str().unwrap();
        assert!(system.contains("## 요약, ## 결정한 것, ## 할 일"));
        assert!(system.contains("Write in Korean."));
        let user = b["messages"][0]["content"].as_str().unwrap();
        assert!(user.contains("#general"));
        assert!(user.contains("<transcript>\n[00:00] Ann: 안녕\n</transcript>"));
        assert_eq!(b["stream"], true);
        let en = notes_request("m", "x", "", "en");
        assert!(en["system"][0]["text"]
            .as_str()
            .unwrap()
            .contains("## Summary"));
    }

    #[test]
    fn titles_and_messages_follow_the_language() {
        let t = notes_title("ko", "#general", 0);
        assert!(t.starts_with("회의록: #general, "), "{}", t);
        assert!(notes_title("en", "", 0).starts_with("Meeting notes: "));
        assert_eq!(say("ko", "Recording"), "녹음 중");
        assert_eq!(say("en", "Recording"), "Recording");
        assert_eq!(say("ko", "something else"), "something else");
    }

    #[test]
    fn whisper_setup_needs_its_model() {
        let home = std::env::temp_dir().join(format!("wb-whisper-{:x}", wb_sync::random_u64()));
        std::fs::create_dir_all(&home).unwrap();
        assert_eq!(load_whisper(&home), None);
        let model = home.join("model.bin");
        let cfg = json!({"command": "whisper-cli", "model": model});
        std::fs::write(home.join(WHISPER_FILE), cfg.to_string()).unwrap();
        assert_eq!(load_whisper(&home), None, "no model file yet");
        std::fs::write(&model, b"m").unwrap();
        let c = load_whisper(&home).unwrap();
        assert_eq!(c.command, "whisper-cli");
        assert_eq!(c.vad_model, None);
        let _ = std::fs::remove_dir_all(home);
    }

    // When a recording with someone in it ends, the workspace's bot says
    // the notes are on the way, for the person who pressed Record and marked
    // for the apps to show it turning; when they are written that same
    // message links them, still the bot's, and is no longer marked. No livekit-server: the recording
    // is a file made here. The stand-in whisper is a shell script, so this runs on Unix only.
    #[cfg(unix)]
    #[test]
    fn the_notes_are_said_to_be_on_the_way_until_they_are_in() {
        let home = crate::testing::TempHome::new("ontheway");
        std::fs::create_dir_all(&*home).unwrap();
        let workspace = json!({
            "workspace": "Team", "spaces": [], "tasks": [], "docs": [], "me": 1, "next_id": 1,
            "favorites": [], "members": [{"id": 1, "name": "Ann"}],
            "channels": [{"id": 10, "name": "general", "kind": "Channel", "messages": []}],
            "extra": {"sync": {"stamps": {"1": 1, "10": 1}}}
        });
        std::fs::write(home.join(WORKSPACE_FILE), workspace.to_string()).unwrap();
        crate::testing::give_ai_key(&home);
        let ai = crate::testing::FakeClaude::new("## Summary\nThey said hello.");
        let options = Options {
            ai: Some(crate::testing::ai_setup(ai, 100)),
            ..Default::default()
        };
        let (_stop, stop) = watch::channel(false);
        let hub = Arc::new(
            Hub::open(
                home.to_path_buf(),
                home.to_path_buf(),
                None,
                &options,
                None,
                stop,
                Arc::new(crate::ws::Everyone::default()),
            )
            .unwrap(),
        );
        // whisper hears "hello", once `hold` is gone
        let hold = home.join("hold");
        std::fs::write(&hold, b"").unwrap();
        let script = home.join("whisper-cli");
        std::fs::write(
            &script,
            format!(
                "#!/bin/sh\nwhile [ -e '{}' ]; do sleep 0.05; done\n\
                 while [ $# -gt 0 ]; do [ \"$1\" = -of ] && out=\"$2\"; shift; done\n\
                 echo '{{\"transcription\": [{{\"offsets\": {{\"from\": 0, \"to\": 1500}}, \"text\": \" hello\"}}]}}' > \"$out.json\"\n",
                hold.display()
            ),
        )
        .unwrap();
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let model = home.join("model.bin");
        std::fs::write(&model, b"model").unwrap();
        let cfg = json!({"command": script, "model": model});
        std::fs::write(home.join(WHISPER_FILE), cfg.to_string()).unwrap();
        // Ann talked for two seconds
        let dir = home.join(RECORDINGS_DIR).join("10-1");
        std::fs::create_dir_all(&dir).unwrap();
        let ann = dir.join("ann.pcm");
        let pcm: Vec<u8> = (0..2 * RATE)
            .flat_map(|i| (((i as f32 * 0.05).sin() * 8000.0) as i16).to_le_bytes())
            .collect();
        std::fs::write(&ann, pcm).unwrap();
        let job = Job {
            member: 1,
            channel: 10,
            lang: "en".into(),
            started: 1_700_000_000,
            dir: dir.clone(),
        };
        let recorded = Recorded {
            tracks: vec![Track {
                identity: "1-dev1".into(),
                name: "Ann".into(),
                path: ann,
            }],
            secs: 2,
        };
        let messages = |hub: &Hub| -> Vec<Value> {
            let g = hub.state();
            array_at(
                &array_at(g.canon.as_deref().unwrap(), "channels")[0],
                "messages",
            )
            .to_vec()
        };
        let h = hub.clone();
        let writing = std::thread::spawn(move || h.write_notes(job, Ok(recorded)));
        let marked = |m: &Value| m["event"] == WRITING_EVENT;
        let began = Instant::now();
        while !messages(&hub).iter().any(marked) {
            assert!(began.elapsed() < Duration::from_secs(10), "no message");
            std::thread::sleep(Duration::from_millis(20));
        }
        let note = messages(&hub).into_iter().find(marked).unwrap();
        assert_eq!(note["text"], WRITING_TEXT);
        assert_eq!(note["author"], 1);
        assert_eq!(note["workboard_bot"], true, "{}", note);
        assert_eq!(note["bot"], wb_net::BOT_NAME);
        assert_eq!(messages(&hub).len(), 1);

        std::fs::remove_file(&hold).unwrap();
        writing.join().unwrap();
        let after = messages(&hub);
        assert_eq!(after.len(), 1, "the notes are in that message: {:?}", after);
        assert_eq!(after[0]["id"], note["id"]);
        let text = after[0]["text"].as_str().unwrap();
        assert!(text.starts_with("[Meeting notes: "), "{}", text);
        assert!(text.contains("](workboard://doc/"), "{}", text);
        assert!(text.contains("They said hello."), "{}", text);
        assert!(after[0].get("event").is_none(), "{}", after[0]);
        assert_eq!(after[0]["workboard_bot"], true, "{}", after[0]);
        assert!(!dir.exists(), "the recording is gone");
    }
}
