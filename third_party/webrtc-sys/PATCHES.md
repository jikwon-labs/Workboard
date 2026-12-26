# webrtc-sys 0.3.54, patched

Vendored from crates.io webrtc-sys 0.3.54 (Apache-2.0, LiveKit) so muting in a
huddle doesn't stop the microphone, and so noise can be taken out of its
sound. Used through `[patch.crates-io]` in the
root Cargo.toml. Every change is marked with "Workboard patch" in the code:

- `include/livekit/adm_proxy.h`: `IsStopOnMuteModeEnabled` says false. WebRTC's
  default stops the microphone device when you mute and starts it again when you
  unmute. Each time the sound being played broke up (measured on a Mac: gaps of
  20 to 60 ms, and the playback delay going from 30 to 80-110 ms), and a
  Bluetooth headset may change its sound mode.
- `src/adm_proxy.cpp`: `SetMicrophoneMute` does nothing. WebRTC calls it on mute
  instead of stopping the device, and on the Mac it mutes the microphone for all
  apps.
- `src/capture_filter.cpp`, `src/capture_filter.rs`,
  `include/livekit/capture_filter.h` (new files, listed in `build.rs` and
  `src/lib.rs`): the microphone's sound, after echo cancellation, goes through
  a function the app sets (`crates/wb-voice/src/noise.rs`). While one is set,
  WebRTC's own noise suppression is off: run first, it spoils the filter
  (typing got 2.5 dB quieter with both, 18 dB with the filter alone). Put in
  place in `src/peer_connection_factory.cpp` (the processing, and the
  microphone's source in `create_device_audio_track`), and in `src/apm.cpp` so
  a test can run sound through it without a microphone.

Left out of the copy: `libwebrtc/` (scripts that build WebRTC itself; a prebuilt
one is downloaded) and `test/`. When livekit is upgraded, copy the matching
webrtc-sys again and redo these changes.
