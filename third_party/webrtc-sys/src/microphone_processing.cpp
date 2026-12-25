/*
 * Tether: what happens to the microphone's sound before it's sent. Not part
 * of LiveKit's crate.
 *
 * Licensed under the Apache License, Version 2.0, like the rest of it.
 */

#include "livekit/microphone_processing.h"

#include <algorithm>
#include <atomic>
#include <cmath>
#include <memory>
#include <mutex>
#include <optional>
#include <span>
#include <string>
#include <utility>
#include <vector>

#include "api/audio/builtin_audio_processing_builder.h"
#include "api/make_ref_counted.h"
#include "modules/audio_processing/include/aec_dump.h"

namespace livekit_ffi {
namespace {

using webrtc::AudioProcessing;
using webrtc::StreamConfig;

struct Cleaner {
  std::mutex mutex;
  std::optional<MicrophoneCleaner> clean;
};

Cleaner& cleaner() {
  // Never destroyed: WebRTC's threads can outlive static destructors.
  static Cleaner* cleaner = new Cleaner();
  return *cleaner;
}

// Takes out what's below any voice: rumble, breath on the microphone, a
// constant offset. WebRTC's own filter reaches into the voice itself (23 dB
// off at 70 Hz and 4 dB at 85 Hz, the pitch of many a man's), which left
// people sounding thin.
class RumbleFilter {
 public:
  void Process(const int16_t* in, int16_t* out, const StreamConfig& config) {
    const size_t channels = config.num_channels();
    if (config.sample_rate_hz() != rate_ || channels != memory_.size()) {
      rate_ = config.sample_rate_hz();
      memory_.assign(channels, {});
      // Second-order Butterworth: 3 dB off at the cutoff, 1 dB at 70 Hz.
      const double angle = 2.0 * std::acos(-1.0) * kCutoffHz / rate_;
      const double alpha = std::sin(angle) / std::sqrt(2.0);
      const double a0 = 1.0 + alpha;
      b_ = (1.0 + std::cos(angle)) / 2.0 / a0;
      a1_ = -2.0 * std::cos(angle) / a0;
      a2_ = (1.0 - alpha) / a0;
    }
    for (size_t i = 0; i < config.num_samples(); ++i) {
      Memory& memory = memory_[i % channels];
      const double x = in[i];
      const double y = b_ * x + memory.first;
      memory.first = -2.0 * b_ * x - a1_ * y + memory.second;
      memory.second = b_ * x - a2_ * y;
      out[i] =
          static_cast<int16_t>(std::clamp(std::round(y), -32768.0, 32767.0));
    }
  }

 private:
  static constexpr double kCutoffHz = 50.0;
  struct Memory {
    double first = 0.0;
    double second = 0.0;
  };
  int rate_ = 0;
  // One for each channel.
  std::vector<Memory> memory_;
  double b_ = 1.0;
  double a1_ = 0.0;
  double a2_ = 0.0;
};

// WebRTC's processing in two halves with the noise removal in between: first
// the echo goes, then the noise, and only then is the voice made as loud as
// it should be, so the noise isn't made louder with it.
//
// It differs from WebRTC's usual ways in two more things. The sound keeps
// its full range: WebRTC's default cuts off all above 16 kHz, and the deepest
// part of a voice (see `RumbleFilter`). And it never turns the system's own microphone volume up or down, which it would leave
// changed for every other app; all of it happens to the sound itself.
class MicrophoneProcessing : public AudioProcessing {
 public:
  MicrophoneProcessing(webrtc::scoped_refptr<AudioProcessing> first,
                       webrtc::scoped_refptr<AudioProcessing> last,
                       float volume)
      : first_(std::move(first)), last_(std::move(last)) {
    asked_ = first_->GetConfig();
    asked_.capture_level_adjustment.enabled = true;
    asked_.capture_level_adjustment.post_gain_factor = volume;
    Configure();
  }

  int Initialize() override {
    last_->Initialize();
    return first_->Initialize();
  }
  int Initialize(const webrtc::ProcessingConfig& config) override {
    last_->Initialize();
    return first_->Initialize(config);
  }

  void ApplyConfig(const Config& config) override {
    std::lock_guard<std::mutex> lock(mutex_);
    asked_ = config;
    Configure();
  }
  Config GetConfig() const override {
    std::lock_guard<std::mutex> lock(mutex_);
    return asked_;
  }

  int ProcessStream(const int16_t* const src,
                    const StreamConfig& input_config,
                    const StreamConfig& output_config,
                    int16_t* const dest) override {
    without_rumble_.resize(input_config.num_samples());
    rumble_.Process(src, without_rumble_.data(), input_config);
    if (input_config == output_config) {
      // WebRTC writes nothing when there's nothing for it to do.
      std::copy(without_rumble_.begin(), without_rumble_.end(), dest);
    }
    int result = first_->ProcessStream(without_rumble_.data(), input_config,
                                       output_config, dest);
    if (result != kNoError) {
      return result;
    }
    Clean(dest, output_config);
    return last_->ProcessStream(dest, output_config, output_config, dest);
  }
  int ProcessStream(const float* const* src,
                    const StreamConfig& input_config,
                    const StreamConfig& output_config,
                    float* const* dest) override {
    // Not how calls hand over their sound.
    int result =
        first_->ProcessStream(src, input_config, output_config, dest);
    if (result != kNoError) {
      return result;
    }
    return last_->ProcessStream(dest, output_config, output_config, dest);
  }

  void SetRuntimeSetting(RuntimeSetting setting) override {
    PostRuntimeSetting(setting);
  }
  bool PostRuntimeSetting(RuntimeSetting setting) override {
    if (setting.type() == RuntimeSetting::Type::kCapturePostGain) {
      std::lock_guard<std::mutex> lock(mutex_);
      setting.GetFloat(&asked_.capture_level_adjustment.post_gain_factor);
      return last_->PostRuntimeSetting(setting);
    }
    if (setting.type() == RuntimeSetting::Type::kCaptureOutputUsed) {
      last_->PostRuntimeSetting(setting);
    }
    return first_->PostRuntimeSetting(setting);
  }
  void set_output_will_be_muted(bool muted) override {
    first_->set_output_will_be_muted(muted);
    last_->set_output_will_be_muted(muted);
  }

  // The rest is about the echo, so for the first half.
  int proc_sample_rate_hz() const override {
    return first_->proc_sample_rate_hz();
  }
  int proc_split_sample_rate_hz() const override {
    return first_->proc_split_sample_rate_hz();
  }
  size_t num_input_channels() const override {
    return first_->num_input_channels();
  }
  size_t num_proc_channels() const override {
    return first_->num_proc_channels();
  }
  size_t num_output_channels() const override {
    return first_->num_output_channels();
  }
  size_t num_reverse_channels() const override {
    return first_->num_reverse_channels();
  }
  bool get_output_will_be_muted() override {
    return first_->get_output_will_be_muted();
  }
  int ProcessReverseStream(const int16_t* const src,
                           const StreamConfig& input_config,
                           const StreamConfig& output_config,
                           int16_t* const dest) override {
    return first_->ProcessReverseStream(src, input_config, output_config, dest);
  }
  int ProcessReverseStream(const float* const* src,
                           const StreamConfig& input_config,
                           const StreamConfig& output_config,
                           float* const* dest) override {
    return first_->ProcessReverseStream(src, input_config, output_config, dest);
  }
  int AnalyzeReverseStream(const float* const* data,
                           const StreamConfig& reverse_config) override {
    return first_->AnalyzeReverseStream(data, reverse_config);
  }
  bool GetLinearAecOutput(
      std::span<std::array<float, 160>> linear_output) const override {
    return first_->GetLinearAecOutput(linear_output);
  }
  void set_stream_analog_level(int level) override {
    first_->set_stream_analog_level(level);
  }
  int recommended_stream_analog_level() const override {
    return first_->recommended_stream_analog_level();
  }
  int set_stream_delay_ms(int delay) override {
    return first_->set_stream_delay_ms(delay);
  }
  int stream_delay_ms() const override { return first_->stream_delay_ms(); }
  void set_stream_key_pressed(bool key_pressed) override {
    first_->set_stream_key_pressed(key_pressed);
  }
  bool CreateAndAttachAecDump(absl::string_view file_name,
                              int64_t max_log_size_bytes,
                              webrtc::TaskQueueBase* absl_nonnull
                                  worker_queue) override {
    return first_->CreateAndAttachAecDump(file_name, max_log_size_bytes,
                                          worker_queue);
  }
  bool CreateAndAttachAecDump(FILE* absl_nonnull handle,
                              int64_t max_log_size_bytes,
                              webrtc::TaskQueueBase* absl_nonnull
                                  worker_queue) override {
    return first_->CreateAndAttachAecDump(handle, max_log_size_bytes,
                                          worker_queue);
  }
  void AttachAecDump(std::unique_ptr<webrtc::AecDump> aec_dump) override {
    first_->AttachAecDump(std::move(aec_dump));
  }
  void DetachAecDump() override { first_->DetachAecDump(); }
  webrtc::AudioProcessingStats GetStatistics() override {
    return first_->GetStatistics();
  }
  webrtc::AudioProcessingStats GetStatistics(bool has_remote_tracks) override {
    return first_->GetStatistics(has_remote_tracks);
  }

 private:
  // Split what was asked for over the two halves. With `mutex_` held.
  void Configure() {
    Config first = asked_;
    first.pipeline.maximum_internal_processing_rate = 48000;
    // `RumbleFilter` does that.
    first.high_pass_filter.enabled = false;
    first.echo_canceller.enforce_high_pass_filtering = false;
    first.gain_controller1.enabled = false;
    first.gain_controller2.enabled = false;
    first.capture_level_adjustment.enabled = false;
    first.noise_suppression.enabled =
        asked_.noise_suppression.enabled && !cleaning_;
    first_->ApplyConfig(first);

    Config last;
    last.pipeline = first.pipeline;
    // WebRTC still asks for the older of its two gain controllers.
    bool gain =
        asked_.gain_controller1.enabled || asked_.gain_controller2.enabled;
    last.gain_controller2.enabled = gain;
    last.gain_controller2.adaptive_digital.enabled = gain;
    // The default, 15 dB, is too loud a start for most microphones.
    last.gain_controller2.adaptive_digital.initial_gain_db = 6.0f;
    last.gain_controller2.adaptive_digital.headroom_db = 3.0f;
    last.capture_level_adjustment = asked_.capture_level_adjustment;
    last_->ApplyConfig(last);
    wanted_ = asked_.noise_suppression.enabled;
  }

  // The noise removal, when it's wanted. WebRTC's own takes over while it
  // can't, as when it's still starting or the computer is too slow.
  void Clean(int16_t* samples, const StreamConfig& config) {
    bool cleaned = false;
    if (wanted_ && config.num_channels() == 1) {
      std::lock_guard<std::mutex> lock(cleaner().mutex);
      if (cleaner().clean) {
        frame_.resize(config.num_frames());
        std::transform(samples, samples + frame_.size(), frame_.begin(),
                       [](int16_t sample) { return sample / 32768.0f; });
        cleaned = (*cleaner().clean)(
            rust::Slice<float>(frame_.data(), frame_.size()),
            static_cast<uint32_t>(config.sample_rate_hz()));
        if (cleaned) {
          std::transform(frame_.begin(), frame_.end(), samples,
                         [](float sample) {
                           return static_cast<int16_t>(std::clamp(
                               sample * 32768.0f, -32768.0f, 32767.0f));
                         });
        }
      }
    }
    if (wanted_ && cleaned != cleaning_) {
      std::lock_guard<std::mutex> lock(mutex_);
      cleaning_ = cleaned;
      Configure();
    }
  }

  const webrtc::scoped_refptr<AudioProcessing> first_;
  const webrtc::scoped_refptr<AudioProcessing> last_;
  mutable std::mutex mutex_;
  Config asked_;
  std::atomic<bool> wanted_{false};
  // Only changed by the thread with the microphone's sound.
  std::atomic<bool> cleaning_{false};
  std::vector<float> frame_;
  RumbleFilter rumble_;
  std::vector<int16_t> without_rumble_;
};

}  // namespace

void set_microphone_cleaner(MicrophoneCleaner clean) {
  std::lock_guard<std::mutex> lock(cleaner().mutex);
  cleaner().clean = clean;
}

webrtc::scoped_refptr<webrtc::AudioProcessing> CreateMicrophoneProcessing(
    const webrtc::Environment& env,
    float volume) {
  auto first = webrtc::BuiltinAudioProcessingBuilder().Build(env);
  auto last = webrtc::BuiltinAudioProcessingBuilder().Build(env);
  if (!first || !last) {
    return nullptr;
  }
  return webrtc::make_ref_counted<MicrophoneProcessing>(
      std::move(first), std::move(last), volume);
}

}  // namespace livekit_ffi
