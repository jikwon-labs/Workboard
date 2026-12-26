// While the microphone goes through our noise filter, WebRTC's own noise
// suppression is off (run first, it spoils the filter), and it is back on
// without ours. In a call of its own, in a program of its own: the filter is
// one for the whole app. Skipped when livekit-server isn't installed.

use livekit::options::TrackPublishOptions;
use livekit::prelude::*;
use livekit::webrtc::audio_source::RtcAudioSource;
use std::time::Duration;
use wb_voice::noise::reduce;
use webrtc_sys::capture_filter::own_noise_suppression;
use workboard_server::testing::{livekit_bin, start_livekit, wait_until};

const SECRET: &str = "test-secret-test-secret-test-secret-0123";

fn becomes(on: bool, when: &str) {
    let ok = wait_until(Duration::from_secs(10), Duration::from_millis(20), || {
        own_noise_suppression() == on
    });
    assert!(ok, "WebRTC's own noise suppression isn't {on} {when}");
}

#[test]
fn webrtcs_own_noise_suppression_makes_way_for_ours() {
    let Some(bin) = livekit_bin() else {
        eprintln!("skipped: livekit-server isn't installed");
        return;
    };
    let lk = start_livekit(&bin, "testkey", SECRET).expect("start livekit-server");
    let cfg = workboard_server::LiveKitCfg {
        url: format!("ws://127.0.0.1:{}", lk.port),
        key: "testkey".into(),
        secret: SECRET.into(),
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let token = workboard_server::call_token(&cfg, "wb-noise", "1-d1", "Me", now);
    let rt = tokio::runtime::Runtime::new().unwrap();
    // (LiveKit's mute starts a task)
    let _in_rt = rt.enter();
    let (_room, publication) = rt.block_on(async {
        let (room, _) = Room::connect(&cfg.url, &token, RoomOptions::default())
            .await
            .expect("join");
        // the microphone's track, with no microphone opened behind it
        let track = LocalAudioTrack::create_audio_track("microphone", RtcAudioSource::Device);
        let publication = room
            .local_participant()
            .publish_track(LocalTrack::Audio(track), TrackPublishOptions::default())
            .await
            .expect("publish");
        (room, publication)
    });
    becomes(true, "in a call without ours");
    reduce(true);
    becomes(false, "once ours is on");
    // unmuting has WebRTC set its processing up again
    publication.mute();
    std::thread::sleep(Duration::from_millis(300));
    publication.unmute();
    std::thread::sleep(Duration::from_millis(300));
    becomes(false, "after unmuting with ours on");
    reduce(false);
    becomes(true, "once ours is off");
    publication.mute();
    std::thread::sleep(Duration::from_millis(300));
    publication.unmute();
    std::thread::sleep(Duration::from_millis(300));
    becomes(true, "after unmuting without ours");
}
