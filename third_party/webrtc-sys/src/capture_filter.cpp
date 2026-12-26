// Workboard patch: a filter over the microphone's sound (PATCHES.md).

#include "livekit/capture_filter.h"

#include <algorithm>
#include <array>
#include <atomic>
#include <cstddef>
#include <mutex>
#include <string>

#ifdef __APPLE__
#include <TargetConditionals.h>
#endif

#include "api/audio/builtin_audio_processing_builder.h"
#include "common_audio/resampler/push_sinc_resampler.h"
#include "modules/audio_processing/audio_buffer.h"
#include "pc/local_audio_source.h"

namespace {

// 10 ms at 48 kHz, what the filter takes.
constexpr size_t kFilterFrames = 480;

using Filter = void (*)(float* samples, size_t count);
std::atomic<Filter> g_filter{nullptr};

class CaptureFilter : public webrtc::CustomProcessing {
 public:
  void Initialize(int /*sample_rate_hz*/, int /*num_channels*/) override {
    frames_ = 0;
  }

  void Process(webrtc::AudioBuffer* audio) override {
    Filter filter = g_filter.load(std::memory_order_acquire);
    if (!filter) {
      return;
    }
    const size_t frames = audio->num_frames();
    const size_t channels = audio->num_channels();
    if (frames == 0 || channels == 0 || frames > kFilterFrames) {
      return;
    }
    // a Bluetooth headset's microphone gives 16 kHz, others 48
    if (frames != frames_) {
      frames_ = frames;
      up_.reset();
      down_.reset();
      if (frames != kFilterFrames) {
        up_ = std::make_unique<webrtc::PushSincResampler>(frames, kFilterFrames);
        down_ =
            std::make_unique<webrtc::PushSincResampler>(kFilterFrames, frames);
      }
    }
    float* const* data = audio->channels();
    // a voice is in every channel: one filtered copy goes to all of them
    for (size_t i = 0; i < frames; ++i) {
      float sum = 0.0f;
      for (size_t c = 0; c < channels; ++c) {
        sum += data[c][i];
      }
      mono_[i] = sum / static_cast<float>(channels);
    }
    if (up_) {
      up_->Resample(mono_.data(), frames, wide_.data(), kFilterFrames);
      filter(wide_.data(), kFilterFrames);
      down_->Resample(wide_.data(), kFilterFrames, mono_.data(), frames);
    } else {
      filter(mono_.data(), kFilterFrames);
    }
    for (size_t c = 0; c < channels; ++c) {
      std::copy_n(mono_.data(), frames, data[c]);
    }
  }

  std::string ToString() const override { return "WorkboardCaptureFilter"; }

 private:
  size_t frames_ = 0;
  std::array<float, kFilterFrames> mono_{};
  std::array<float, kFilterFrames> wide_{};
  std::unique_ptr<webrtc::PushSincResampler> up_;
  std::unique_ptr<webrtc::PushSincResampler> down_;
};

// The processing of the calls going on (one for the whole app).
std::mutex g_processing_mutex;
webrtc::scoped_refptr<webrtc::AudioProcessing>& processing() {
  // never destroyed: a call's threads may outlive static objects
  static auto* p = new webrtc::scoped_refptr<webrtc::AudioProcessing>();
  return *p;
}

class FilteredProcessingBuilder
    : public webrtc::AudioProcessingBuilderInterface {
 public:
  webrtc::scoped_refptr<webrtc::AudioProcessing> Build(
      const webrtc::Environment& env) override {
    auto built = webrtc::BuiltinAudioProcessingBuilder()
                     .SetCapturePostProcessing(std::make_unique<CaptureFilter>())
                     .Build(env);
    std::lock_guard<std::mutex> lock(g_processing_mutex);
    processing() = built;
    return built;
  }
};

class DeviceSource : public webrtc::LocalAudioSource {
 public:
  const webrtc::AudioOptions options() const override {
    webrtc::AudioOptions options;
    options.echo_cancellation = true;
    options.auto_gain_control = true;
    options.noise_suppression = g_filter.load() == nullptr;
    return options;
  }
};

}  // namespace

namespace livekit_ffi {

std::unique_ptr<webrtc::AudioProcessingBuilderInterface>
create_filtered_processing() {
  return std::make_unique<FilteredProcessingBuilder>();
}

webrtc::scoped_refptr<webrtc::AudioSourceInterface> create_device_source() {
  return webrtc::make_ref_counted<DeviceSource>();
}

std::unique_ptr<webrtc::CustomProcessing> create_capture_filter() {
  return std::make_unique<CaptureFilter>();
}

}  // namespace livekit_ffi

extern "C" void workboard_set_capture_filter(Filter filter) {
  g_filter.store(filter, std::memory_order_release);
  // for a call already going (one that starts asks DeviceSource). An iPad's
  // noise suppression is the system's own, which WebRTC leaves alone.
#if !(defined(TARGET_OS_IPHONE) && TARGET_OS_IPHONE)
  std::lock_guard<std::mutex> lock(g_processing_mutex);
  if (processing()) {
    auto config = processing()->GetConfig();
    config.noise_suppression.enabled = filter == nullptr;
    processing()->ApplyConfig(config);
  }
#endif
}

// Whether WebRTC's own noise suppression is on (for tests).
extern "C" bool workboard_own_noise_suppression() {
  std::lock_guard<std::mutex> lock(g_processing_mutex);
  return processing() && processing()->GetConfig().noise_suppression.enabled;
}
