// Workboard patch: a filter over the microphone's sound (PATCHES.md).

#pragma once

#include <memory>

#include "api/audio/audio_processing.h"
#include "api/media_stream_interface.h"

namespace livekit_ffi {

// Runs last in WebRTC's own processing of the microphone (after echo
// cancellation). Does nothing until a filter is set (src/capture_filter.rs).
std::unique_ptr<webrtc::CustomProcessing> create_capture_filter();

// WebRTC's processing of the microphone with that filter in it. While a filter
// is set, WebRTC's own noise suppression is off: what it leaves of a key press
// no longer looks like noise to the filter, which then lets it through.
std::unique_ptr<webrtc::AudioProcessingBuilderInterface>
create_filtered_processing();

// The microphone as a track's source, asking for echo cancellation, gain
// control and (without a filter) noise suppression. WebRTC asks it again
// whenever a track starts to send, as on unmuting.
webrtc::scoped_refptr<webrtc::AudioSourceInterface> create_device_source();

}  // namespace livekit_ffi
