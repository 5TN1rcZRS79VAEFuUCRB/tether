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
#include "livekit/ceiling.h"
#include "livekit/sound_threads.h"
#include "modules/audio_processing/include/aec_dump.h"

namespace livekit_ffi {
namespace {

using webrtc::AudioProcessing;
using webrtc::StreamConfig;

struct Cleaner {
  std::mutex mutex;
  std::optional<MicrophoneCleaner> clean;
};

struct Finder {
  std::mutex mutex;
  std::optional<SpeakersPlayed> played;
  std::optional<MicrophoneHeard> heard;
};

struct Listener {
  std::mutex mutex;
  std::optional<MicrophoneSent> sent;
};

Cleaner& cleaner() {
  // Never destroyed: WebRTC's threads can outlive static destructors.
  static Cleaner* cleaner = new Cleaner();
  return *cleaner;
}

Finder& finder() {
  static Finder* finder = new Finder();
  return *finder;
}

Listener& listener() {
  static Listener* listener = new Listener();
  return *listener;
}

// How much louder the automatic volume makes a voice, in dB: found with one
// microphone's sound and what the next one starts with. Not a number while
// that isn't known.
std::atomic<float> known_gain{NAN};

// All channels in one, from -1 to 1.
void ToMono(const int16_t* samples,
            const StreamConfig& config,
            std::vector<float>& mono) {
  const size_t channels = config.num_channels();
  mono.resize(config.num_frames());
  for (size_t i = 0; i < mono.size(); ++i) {
    float sum = 0.0f;
    for (size_t channel = 0; channel < channels; ++channel) {
      sum += samples[i * channels + channel];
    }
    mono[i] = sum / (32768.0f * channels);
  }
}

// Takes out what's below any voice: rumble, breath on the microphone, a
// constant offset. WebRTC's own filter reaches into the voice itself (23 dB
// off at 70 Hz and 4 dB at 85 Hz, the pitch of many a man's), which left
// people sounding thin.
class RumbleFilter {
 public:
  void Process(int16_t* samples, const StreamConfig& config) {
    if (config.sample_rate_hz() != rate_) {
      rate_ = config.sample_rate_hz();
      first_ = second_ = 0.0;
      // Second-order Butterworth: 3 dB off at the cutoff, 1 dB at 70 Hz.
      const double angle = 2.0 * std::acos(-1.0) * kCutoffHz / rate_;
      const double alpha = std::sin(angle) / std::sqrt(2.0);
      const double a0 = 1.0 + alpha;
      b_ = (1.0 + std::cos(angle)) / 2.0 / a0;
      a1_ = -2.0 * std::cos(angle) / a0;
      a2_ = (1.0 - alpha) / a0;
    }
    for (size_t i = 0; i < config.num_frames(); ++i) {
      const double x = samples[i];
      const double y = b_ * x + first_;
      first_ = -2.0 * b_ * x - a1_ * y + second_;
      second_ = b_ * x - a2_ * y;
      samples[i] =
          static_cast<int16_t>(std::clamp(std::round(y), -32768.0, 32767.0));
    }
  }

 private:
  static constexpr double kCutoffHz = 50.0;
  int rate_ = 0;
  double first_ = 0.0;
  double second_ = 0.0;
  double b_ = 1.0;
  double a1_ = 0.0;
  double a2_ = 0.0;
};

// The voice as it was, for while there's no echo to take out of it, which
// doing that wouldn't leave whole. It comes as late as when it is taken out,
// and goes over into that and back without a click.
class UntouchedVoice {
 public:
  // All its channels, or in each the one of `processed` while there's an
  // `echo`. That can be where the result goes, if there's only one.
  void Process(const int16_t* voice,
               const StreamConfig& config,
               bool echo,
               const int16_t* processed,
               int16_t* result) {
    const size_t channels = config.num_channels();
    if (config.sample_rate_hz() != rate_ || channels != channels_) {
      rate_ = config.sample_rate_hz();
      channels_ = channels;
      waiting_.assign(EchoRemovalDelay(rate_) * channels, 0);
      processed_share_ = 1.0f;
    }
    const size_t count = config.num_samples();
    waiting_.insert(waiting_.end(), voice, voice + count);
    const float step = (echo ? 1.0f : -1.0f) / (kChangeSeconds * rate_);
    for (size_t i = 0; i < count; ++i) {
      if (i % channels == 0) {
        processed_share_ = std::clamp(processed_share_ + step, 0.0f, 1.0f);
      }
      result[i] = static_cast<int16_t>(
          std::lround(processed_share_ * processed[i / channels] +
                      (1.0f - processed_share_) * waiting_[i]));
    }
    waiting_.erase(waiting_.begin(), waiting_.begin() + count);
  }

  // Before the next sound that doesn't follow the last.
  void Forget() { rate_ = 0; }

 private:
  // How many samples WebRTC's echo removal takes, at the rates it knows:
  // 8 ms, and what splitting the sound up by pitch adds. Measured; see
  // desktop/tests/microphone_processing.rs.
  static size_t EchoRemovalDelay(int rate) {
    switch (rate) {
      case 48000:
        return 431;
      case 32000:
        return 260;
      default:
        return 128;
    }
  }

  static constexpr float kChangeSeconds = 0.01f;
  int rate_ = 0;
  size_t channels_ = 0;
  float processed_share_ = 1.0f;
  std::vector<int16_t> waiting_;
};

// How much louder a voice was made lately. WebRTC doesn't tell.
class LouderBy {
 public:
  void Heard(const std::vector<int16_t>& before,
             const std::vector<int16_t>& after) {
    float was = 0.0f;
    float is = 0.0f;
    float peak = 0.0f;
    for (size_t i = 0; i < before.size(); ++i) {
      const float sample = before[i];
      const float louder = after[i];
      was += sample * sample;
      is += louder * louder;
      peak = std::max(peak, std::abs(louder));
    }
    // Not what's hardly there, nor what the limiter made quieter again.
    if (was < kQuietest * kQuietest * before.size() || peak > kLoudest) {
      return;
    }
    was_ = was_ * kKept + was;
    is_ = is_ * kKept + is;
    if (++frames_ >= kEnough) {
      known_gain = 10.0f * std::log10(is_ / was_);
    }
  }

 private:
  static constexpr float kQuietest = 15.0f;
  static constexpr float kLoudest = 0.7f * 32768.0f;
  // The last three seconds of voice or so.
  static constexpr float kKept = 1.0f - 1.0f / 300.0f;
  static constexpr int kEnough = 300;
  float was_ = 0.0f;
  float is_ = 0.0f;
  int frames_ = 0;
};

// WebRTC's processing in two halves with the noise removal in between: first
// the echo goes, then the noise, and only then is the voice made as loud as
// it should be, so the noise isn't made louder with it.
//
// It differs from WebRTC's usual ways in three more things. The sound keeps
// its full range: WebRTC's default cuts off all above 16 kHz, and the deepest
// part of a voice (see `RumbleFilter`). The echo removal only touches a voice
// that has an echo in it (see `UntouchedVoice`). And nothing turns the
// system's own microphone volume up or down, which would stay changed for
// every other app; all of it happens to the sound itself.
//
// The volume that's set comes last, and what gets too loud is turned down for a
// moment (see `Ceiling`), not cut off. A voice that's evened out only goes up
// to `kVoiceTop`.
//
// One voice is one channel. The sound comes in two when the microphone has
// two and anything is sent in two, be it the sound of a shared screen; it's
// mixed down first, and goes out the same in both.
//
// What isn't a voice from a microphone, and has nothing asked for but what
// removes an echo, is left as it is (see `PassOn`). That's what no high-pass
// filter says.
class MicrophoneProcessing : public AudioProcessing {
 public:
  MicrophoneProcessing(webrtc::scoped_refptr<AudioProcessing> first,
                       webrtc::scoped_refptr<AudioProcessing> last,
                       float volume)
      : first_(std::move(first)), last_(std::move(last)) {
    const float gain = known_gain;
    if (!std::isnan(gain)) {
      // Rather too quiet at first than too loud.
      first_gain_ = std::clamp(gain - 3.0f, 0.0f, 30.0f);
    }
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
    CarriesSound();
    if (as_it_is_ && input_config == output_config) {
      return PassOn(src, input_config, dest);
    }
    const StreamConfig in(input_config.sample_rate_hz(), 1);
    const StreamConfig out(output_config.sample_rate_hz(), 1);
    MixDown(src, input_config);
    rumble_.Process(voice_.data(), in);
    // WebRTC writes nothing when there's nothing for it to do.
    processed_ = voice_;
    processed_.resize(out.num_frames());
    int result =
        first_->ProcessStream(voice_.data(), in, out, processed_.data());
    if (result != kNoError) {
      return result;
    }
    if (removing_echo_ && in == out) {
      untouched_.Process(voice_.data(), in, EchoIn(voice_.data(), in),
                         processed_.data(), processed_.data());
    } else {
      untouched_.Forget();
    }
    if (muted_) {
      // Nobody hears it, and the rest is most of the work.
      std::fill_n(dest, output_config.num_samples(), int16_t{0});
      ceiling_.Forget();
      return kNoError;
    }
    Clean(processed_.data(), out);
    if (making_louder_) {
      before_ = processed_;
    }
    result = last_->ProcessStream(processed_.data(), out, out,
                                  processed_.data());
    if (result != kNoError) {
      return result;
    }
    if (making_louder_) {
      louder_by_.Heard(before_, processed_);
    }
    SetVolume(processed_.data(), out, evens_out_ ? kVoiceTop : 1.0f);
    const size_t channels = output_config.num_channels();
    for (size_t i = 0; i < output_config.num_samples(); ++i) {
      dest[i] = processed_[i / channels];
    }
    Sent(processed_.data(), out);
    return kNoError;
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
      volume_ = asked_.capture_level_adjustment.post_gain_factor;
      return true;
    }
    if (setting.type() == RuntimeSetting::Type::kCaptureOutputUsed) {
      last_->PostRuntimeSetting(setting);
    }
    return first_->PostRuntimeSetting(setting);
  }
  void set_output_will_be_muted(bool muted) override {
    muted_ = muted;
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
    CarriesSound();
    if (removing_echo_) {
      ToMono(src, input_config, played_);
      std::lock_guard<std::mutex> lock(finder().mutex);
      if (finder().played) {
        (*finder().played)(
            rust::Slice<const float>(played_.data(), played_.size()),
            static_cast<uint32_t>(input_config.sample_rate_hz()));
      }
    }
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
    first.noise_suppression.enabled = false;
    first_->ApplyConfig(first);
    removing_echo_ = first.echo_canceller.enabled;

    Config last;
    last.pipeline = first.pipeline;
    last.noise_suppression = asked_.noise_suppression;
    last.noise_suppression.enabled =
        asked_.noise_suppression.enabled && !cleaning_;
    // WebRTC still asks for the older of its two gain controllers.
    const bool gain =
        asked_.gain_controller1.enabled || asked_.gain_controller2.enabled;
    last.gain_controller2.enabled = gain;
    last.gain_controller2.adaptive_digital.enabled = gain;
    last.gain_controller2.adaptive_digital.initial_gain_db = first_gain_;
    // The default, 6 dB, leaves someone with a quiet microphone hard to hear
    // for ten seconds. It isn't what keeps the volume from going up and down:
    // how loud the voice is taken to be changes far slower than either.
    last.gain_controller2.adaptive_digital.max_gain_change_db_per_second =
        24.0f;
    last.gain_controller2.adaptive_digital.headroom_db = 3.0f;
    last_->ApplyConfig(last);
    wanted_ = asked_.noise_suppression.enabled;
    volume_ = asked_.capture_level_adjustment.post_gain_factor;
    evens_out_ = gain;
    // WebRTC's noise removal changes how loud it is too.
    making_louder_ = gain && !last.noise_suppression.enabled;
    as_it_is_ = !asked_.high_pass_filter.enabled &&
                !asked_.noise_suppression.enabled && !gain;
  }

  // Music, say, that another app plays into a virtual cable, or a voice that
  // one has made ready already. All its channels go out as they came in, only
  // as loud as they're wanted. But what's played here can come back through a
  // cable just as it can through a microphone, and that's taken out.
  int PassOn(const int16_t* src, const StreamConfig& config, int16_t* dest) {
    if (removing_echo_) {
      const StreamConfig mono(config.sample_rate_hz(), 1);
      MixDown(src, config);
      processed_ = voice_;
      const int result = first_->ProcessStream(voice_.data(), mono, mono,
                                               processed_.data());
      if (result != kNoError) {
        return result;
      }
      untouched_.Process(src, config, EchoIn(voice_.data(), mono),
                         processed_.data(), dest);
    } else {
      untouched_.Forget();
      std::copy_n(src, config.num_samples(), dest);
    }
    if (muted_) {
      std::fill_n(dest, config.num_samples(), int16_t{0});
      ceiling_.Forget();
      return kNoError;
    }
    SetVolume(dest, config, 1.0f);
    Sent(dest, config);
    return kNoError;
  }

  // Makes it as loud as it's wanted, without a jump, but nothing of it louder
  // than `top`. WebRTC would cut that off.
  void SetVolume(int16_t* samples, const StreamConfig& config, float top) {
    const size_t channels = config.num_channels();
    const float volume = volume_;
    const float step = (volume - last_volume_) / config.num_frames();
    frame_.resize(config.num_samples());
    for (size_t i = 0; i < frame_.size(); ++i) {
      if (i % channels == 0) {
        last_volume_ += step;
      }
      frame_[i] = samples[i] * last_volume_ / 32768.0f;
    }
    last_volume_ = volume;
    ceiling_.set_top(top);
    ceiling_.Process(frame_.data(), channels, config.num_frames(),
                     config.sample_rate_hz());
    std::transform(frame_.begin(), frame_.end(), samples, [](float sample) {
      return static_cast<int16_t>(
          std::clamp(std::round(sample * 32768.0f), -32768.0f, 32767.0f));
    });
  }

  // For whoever shows how loud it is.
  void Sent(const int16_t* samples, const StreamConfig& config) {
    std::lock_guard<std::mutex> lock(listener().mutex);
    if (listener().sent) {
      ToMono(samples, config, sent_);
      (*listener().sent)(rust::Slice<const float>(sent_.data(), sent_.size()),
                         static_cast<uint32_t>(config.sample_rate_hz()));
    }
  }

  // All of the microphone's channels, in `voice_`.
  void MixDown(const int16_t* samples, const StreamConfig& config) {
    const size_t channels = config.num_channels();
    voice_.resize(config.num_frames());
    for (size_t i = 0; i < voice_.size(); ++i) {
      int sum = 0;
      for (size_t channel = 0; channel < channels; ++channel) {
        sum += samples[i * channels + channel];
      }
      voice_[i] = static_cast<int16_t>(sum / static_cast<int>(channels));
    }
  }

  // Whether there may be an echo in it. There may, as long as nobody knows.
  bool EchoIn(const int16_t* samples, const StreamConfig& config) {
    std::lock_guard<std::mutex> lock(finder().mutex);
    if (!finder().heard) {
      return true;
    }
    ToMono(samples, config, heard_);
    return (*finder().heard)(
        rust::Slice<const float>(heard_.data(), heard_.size()),
        static_cast<uint32_t>(config.sample_rate_hz()));
  }

  // The noise removal, when it's wanted. WebRTC's own takes over while it
  // can't, as when it's still starting or the computer is too slow.
  void Clean(int16_t* samples, const StreamConfig& config) {
    bool cleaned = false;
    if (wanted_) {
      std::lock_guard<std::mutex> lock(cleaner().mutex);
      if (cleaner().clean) {
        frame_.resize(config.num_frames());
        std::transform(samples, samples + frame_.size(), frame_.begin(),
                       [](int16_t sample) { return sample / 32768.0f; });
        cleaned = (*cleaner().clean)(
            rust::Slice<float>(frame_.data(), frame_.size()),
            static_cast<uint32_t>(config.sample_rate_hz()));
        // Also when it couldn't: it sees to it that the voice doesn't jump.
        std::transform(frame_.begin(), frame_.end(), samples,
                       [](float sample) {
                         return static_cast<int16_t>(std::clamp(
                             sample * 32768.0f, -32768.0f, 32767.0f));
                       });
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
  std::atomic<bool> removing_echo_{false};
  std::atomic<bool> evens_out_{false};
  std::atomic<bool> making_louder_{false};
  std::atomic<bool> as_it_is_{false};
  std::atomic<bool> muted_{false};
  std::atomic<float> volume_{1.0f};
  // WebRTC's default, 15 dB, is too loud a start for most microphones.
  float first_gain_ = 6.0f;
  // Only changed by the thread with the microphone's sound.
  std::atomic<bool> cleaning_{false};
  std::vector<int16_t> voice_;
  std::vector<int16_t> processed_;
  std::vector<float> frame_;
  std::vector<int16_t> before_;
  RumbleFilter rumble_;
  UntouchedVoice untouched_;
  LouderBy louder_by_;
  // How loud the last of it was made. It changes without a jump.
  float last_volume_ = 1.0f;
  Ceiling ceiling_{1.0f};
  std::vector<float> heard_;
  std::vector<float> sent_;
  // Only used by the thread with the speakers' sound.
  std::vector<float> played_;
};

}  // namespace

void set_microphone_cleaner(MicrophoneCleaner clean) {
  std::lock_guard<std::mutex> lock(cleaner().mutex);
  cleaner().clean = clean;
}

void set_echo_finder(SpeakersPlayed played, MicrophoneHeard heard) {
  std::lock_guard<std::mutex> lock(finder().mutex);
  finder().played = played;
  finder().heard = heard;
}

void set_microphone_listener(MicrophoneSent sent) {
  std::lock_guard<std::mutex> lock(listener().mutex);
  listener().sent = sent;
}

void set_microphone_gain(float db) {
  known_gain = db;
}

float microphone_gain() {
  return known_gain;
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
