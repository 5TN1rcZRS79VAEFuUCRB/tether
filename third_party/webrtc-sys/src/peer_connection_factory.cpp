/*
 * Copyright 2025 LiveKit, Inc.
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */

#include "livekit/peer_connection_factory.h"

#include <atomic>
#include <memory>
#include <mutex>
#include <utility>
#include <vector>

#include "api/audio_codecs/builtin_audio_decoder_factory.h"
#include "api/audio_codecs/builtin_audio_encoder_factory.h"
#include "api/create_modular_peer_connection_factory.h"
#include "api/environment/environment_factory.h"
#include "api/field_trials_view.h"
#include "api/peer_connection_interface.h"
#include "api/rtc_error.h"
#include "api/enable_media.h"
#include "api/rtc_event_log/rtc_event_log_factory.h"
#include "api/task_queue/default_task_queue_factory.h"
#include "api/video_codecs/builtin_video_decoder_factory.h"
#include "api/video_codecs/builtin_video_encoder_factory.h"
#include "api/audio/audio_device.h"
#include "api/audio/audio_processing.h"
#include "api/audio_options.h"
#include "livekit/adm_proxy.h"
#include "pc/local_audio_source.h"
#include "livekit/audio_track.h"
#include "livekit/microphone_processing.h"
#include "livekit/voice_delay.h"
#include "livekit/voice_mixer.h"
#include "livekit/voices_first.h"
#include "livekit/peer_connection.h"
#include "livekit/rtc_error.h"
#include "livekit/rtp_parameters.h"
#include "livekit/sound_threads.h"
#include "livekit/video_decoder_factory.h"
#include "livekit/video_encoder_factory.h"
#include "livekit/webrtc.h"
#include "rtc_base/thread.h"
#include "webrtc-sys/src/peer_connection.rs.h"
#include "webrtc-sys/src/peer_connection_factory.rs.h"

namespace livekit_ffi {
namespace {

// Tether: the microphone's settings, for every call in this process.
struct Microphone {
  std::atomic<bool> echo_cancellation{true};
  std::atomic<bool> noise_suppression{true};
  std::atomic<bool> auto_gain_control{true};
  std::atomic<bool> voice{true};
  std::atomic<float> volume{1.0f};
  std::mutex mutex;
  // The newest factory's; both guarded by `mutex`.
  webrtc::scoped_refptr<webrtc::AudioProcessing> processing;
  std::weak_ptr<RtcRuntime> runtime;
  AdmProxy* device = nullptr;
};

Microphone& microphone() {
  // Never destroyed: WebRTC's threads can outlive static destructors.
  static Microphone* settings = new Microphone();
  return *settings;
}

// Tether: what the newest call records and plays with, if there is one, and the
// runtime it needs.
webrtc::scoped_refptr<AdmProxy> newest_device(
    std::shared_ptr<RtcRuntime>& runtime) {
  std::lock_guard<std::mutex> lock(microphone().mutex);
  runtime = microphone().runtime.lock();
  return webrtc::scoped_refptr<AdmProxy>(runtime ? microphone().device
                                                 : nullptr);
}

// Tether: see microphone_processing.h.
class MicrophoneProcessingBuilder final
    : public webrtc::AudioProcessingBuilderInterface {
 public:
  webrtc::scoped_refptr<webrtc::AudioProcessing> Build(
      const webrtc::Environment& env) override {
    auto processing = CreateMicrophoneProcessing(env, microphone().volume);
    std::lock_guard<std::mutex> lock(microphone().mutex);
    microphone().processing = processing;
    return processing;
  }
};

// Tether: the microphone, with the options as they are now. WebRTC reads
// them when the track is sent and whenever it's enabled.
class MicrophoneSource : public webrtc::LocalAudioSource {
 public:
  const webrtc::AudioOptions options() const override {
    webrtc::AudioOptions options;
    options.echo_cancellation = microphone().echo_cancellation.load();
    options.noise_suppression = microphone().noise_suppression.load();
    options.auto_gain_control = microphone().auto_gain_control.load();
    options.highpass_filter = microphone().voice.load();
    return options;
  }
};

constexpr char kForcePlayoutDelayFieldTrial[] =
    "WebRTC-ForcePlayoutDelay/min_ms:0,max_ms:0/";
constexpr char kForcePlayoutDelayValue[] = "min_ms:0,max_ms:0";

class ZeroPlayoutDelayFieldTrials final : public webrtc::FieldTrialsView {
 public:
  std::string Lookup(absl::string_view key) const override {
    return key == "WebRTC-ForcePlayoutDelay" ? kForcePlayoutDelayValue : "";
  }

  std::unique_ptr<webrtc::FieldTrialsView> CreateCopy() const override {
    return std::make_unique<ZeroPlayoutDelayFieldTrials>();
  }
};

// Enables SPED (DTLS-in-STUN) via the WebRTC-IceHandshakeDtls field trial.
// SNAP (SCTP-INIT-in-SDP) is intentionally NOT set here: it maps to the
// immutable enable_sctp_snap RTCConfiguration field, so it must be carried on
// the RtcConfiguration (see RtcConfiguration.enable_sctp_snap) to stay
// consistent across create + set_configuration. Enabling it via a field trial
// makes set_configuration fail ("Modifying the configuration in an unsupported
// way").
class EnableWarpFieldTrials final : public webrtc::FieldTrialsView {
 public:
  std::string Lookup(absl::string_view key) const override {
    if (key == "WebRTC-IceHandshakeDtls") {
      return "Enabled";
    }
    return "";
  }

  std::unique_ptr<webrtc::FieldTrialsView> CreateCopy() const override {
    return std::make_unique<EnableWarpFieldTrials>();
  }
};

class TetherFieldTrials final : public webrtc::FieldTrialsView {
 public:
  std::string Lookup(absl::string_view key) const override {
    // Each packet of a voice carries the two before it as well (the default is
    // one), so it takes three lost in a row to hear a gap.
    if (key == "WebRTC-Audio-Red-For-Opus") {
      return "Enabled-2";
    }
    // LayeredVp9Encoder chooses the sizes. WebRTC would make the whole picture
    // smaller as well, and take up to ten seconds to notice anything.
    if (key == "WebRTC-Video-QualityScaling") {
      return "Disabled";
    }
    // When a whole picture follows because the connection got slower, what's
    // left of the big ones before it isn't sent any more. That's up to a
    // second of video nobody would see.
    if (key == "WebRTC-Pacer-KeyframeFlushing") {
      return "Enabled";
    }
    // How many milliseconds of video may be on their way before the picture
    // gets rougher. By default every second picture is left out as well then,
    // for about ten seconds. Don't leave out the last part: with it the
    // encoder is held back, without it the pacer is, and a stream can wait
    // forever for word of its last packets. The server only sends that when
    // more video comes, as it doesn't count the packets of a voice.
    if (key == "WebRTC-CongestionWindow") {
      return "QueueSize:350,MinBitrate:30000";
    }
    // Without these, create_voices_first_factory() isn't used, and it isn't
    // told how much video hasn't been sent yet.
    if (key == "WebRTC-Bwe-InjectedCongestionController" ||
        key == "WebRTC-AddPacingToCongestionWindowPushback") {
      return "Enabled";
    }
    return "";
  }

  std::unique_ptr<webrtc::FieldTrialsView> CreateCopy() const override {
    return std::make_unique<TetherFieldTrials>();
  }
};

// An Environment accepts a single FieldTrialsView, so to enable several
// independent trial groups (e.g. zero-playout-delay AND WARP) we combine their
// views into one: Lookup delegates to each sub-view and returns the first
// non-empty result. The groups' keys are disjoint, so ordering is irrelevant.
class CompositeFieldTrials final : public webrtc::FieldTrialsView {
 public:
  explicit CompositeFieldTrials(
      std::vector<std::unique_ptr<webrtc::FieldTrialsView>> views)
      : views_(std::move(views)) {}

  std::string Lookup(absl::string_view key) const override {
    for (const auto& view : views_) {
      std::string value = view->Lookup(key);
      if (!value.empty()) {
        return value;
      }
    }
    return "";
  }

  std::unique_ptr<webrtc::FieldTrialsView> CreateCopy() const override {
    std::vector<std::unique_ptr<webrtc::FieldTrialsView>> copies;
    copies.reserve(views_.size());
    for (const auto& view : views_) {
      copies.push_back(view->CreateCopy());
    }
    return std::make_unique<CompositeFieldTrials>(std::move(copies));
  }

 private:
  std::vector<std::unique_ptr<webrtc::FieldTrialsView>> views_;
};

// zero_playout_delay and enable_warp are independent and may both be enabled;
// their field-trial views are composed into one.
webrtc::Environment CreateEnvironment(bool zero_playout_delay,
                                      bool enable_warp) {
  std::vector<std::unique_ptr<webrtc::FieldTrialsView>> views;
  views.push_back(std::make_unique<TetherFieldTrials>());
  if (zero_playout_delay) {
    views.push_back(std::make_unique<ZeroPlayoutDelayFieldTrials>());
  }
  if (enable_warp) {
    views.push_back(std::make_unique<EnableWarpFieldTrials>());
  }

  return webrtc::CreateEnvironment(
      CreateSoundTaskQueueFactory(),  // Tether: was the default one.
      std::make_unique<CompositeFieldTrials>(std::move(views)));
}

}  // namespace

class PeerConnectionObserver;

PeerConnectionFactory::PeerConnectionFactory(
    std::shared_ptr<RtcRuntime> rtc_runtime)
    : PeerConnectionFactory(std::move(rtc_runtime), false, false) {}

PeerConnectionFactory::PeerConnectionFactory(
    std::shared_ptr<RtcRuntime> rtc_runtime,
    bool zero_playout_delay)
    : PeerConnectionFactory(std::move(rtc_runtime), zero_playout_delay, false) {}

PeerConnectionFactory::PeerConnectionFactory(
    std::shared_ptr<RtcRuntime> rtc_runtime,
    bool zero_playout_delay,
    bool enable_warp)
    : rtc_runtime_(rtc_runtime),
      env_(CreateEnvironment(zero_playout_delay, enable_warp)) {
  webrtc::PeerConnectionFactoryDependencies dependencies;
  dependencies.network_thread = rtc_runtime_->network_thread();
  dependencies.worker_thread = rtc_runtime_->worker_thread();
  dependencies.signaling_thread = rtc_runtime_->signaling_thread();
  dependencies.socket_factory = rtc_runtime_->network_thread()->socketserver();
  dependencies.event_log_factory = std::make_unique<webrtc::RtcEventLogFactory>();
  dependencies.env = env_;

  if (zero_playout_delay) {
    RTC_LOG(LS_INFO) << "WebRTC zero playout delay enabled with field trial: "
                     << kForcePlayoutDelayFieldTrial;
  }

  if (enable_warp) {
    RTC_LOG(LS_INFO) << "WebRTC WARP: SPED enabled via field trial "
                        "WebRTC-IceHandshakeDtls/Enabled/ (SNAP via "
                        "RtcConfiguration.enable_sctp_snap)";
  }

  // Create AdmProxy - it creates and initializes Platform ADM internally
  adm_proxy_ = rtc_runtime_->worker_thread()->BlockingCall([&] {
    return webrtc::make_ref_counted<livekit_ffi::AdmProxy>(
        env_, rtc_runtime_->worker_thread());
  });
  audio_device_ =
      std::make_shared<AudioDeviceController>(rtc_runtime_, adm_proxy_);

  dependencies.adm = adm_proxy_;

  auto video_encoder_factory =
      std::make_unique<livekit_ffi::VideoEncoderFactory>();
  video_encoder_factory_ = video_encoder_factory.get();
  dependencies.video_encoder_factory = std::move(video_encoder_factory);
  dependencies.video_decoder_factory =
      std::move(std::make_unique<livekit_ffi::VideoDecoderFactory>());
  dependencies.audio_encoder_factory = webrtc::CreateBuiltinAudioEncoderFactory();
  dependencies.audio_decoder_factory = webrtc::CreateBuiltinAudioDecoderFactory();
  dependencies.neteq_factory = create_voice_delay_neteq_factory();  // Tether
  dependencies.network_controller_factory =
      create_voices_first_factory();  // Tether
  dependencies.audio_mixer = CreateVoiceMixer();  // Tether
  // Tether: was webrtc::BuiltinAudioProcessingBuilder.
  dependencies.audio_processing_builder = std::make_unique<MicrophoneProcessingBuilder>();
  {
    std::lock_guard<std::mutex> lock(microphone().mutex);
    microphone().runtime = rtc_runtime_;
    microphone().device = adm_proxy_.get();
  }

  webrtc::EnableMedia(dependencies);
  peer_factory_ =
      webrtc::CreateModularPeerConnectionFactory(std::move(dependencies));

  if (peer_factory_.get() == nullptr) {
    RTC_LOG_ERR(LS_ERROR) << "Failed to create PeerConnectionFactory";
    return;
  }
}

PeerConnectionFactory::~PeerConnectionFactory() {
  RTC_LOG(LS_VERBOSE) << "PeerConnectionFactory::~PeerConnectionFactory()";

  {
    // Tether: nothing below may be reached from the microphone's settings.
    std::lock_guard<std::mutex> lock(microphone().mutex);
    if (microphone().device == adm_proxy_.get()) {
      microphone().device = nullptr;
      microphone().processing = nullptr;
    }
  }
  peer_factory_ = nullptr;
  audio_device_ = nullptr;
  rtc_runtime_->worker_thread()->BlockingCall(
      [this] { adm_proxy_ = nullptr; });
}

std::shared_ptr<PeerConnection> PeerConnectionFactory::create_peer_connection(
    RtcConfiguration config,
    rust::Box<PeerConnectionObserverWrapper> observer) const {
  std::shared_ptr<PeerConnection> pc = std::make_shared<PeerConnection>(
      rtc_runtime_, peer_factory_, std::move(observer));

  if (!pc->Initialize(to_native_rtc_configuration(config))) {
    throw BridgeException(serialize_error(to_error(webrtc::RTCError(
        webrtc::RTCErrorType::INTERNAL_ERROR, "failed to initialize pc"))));
  }

  return pc;
}

std::shared_ptr<VideoTrack> PeerConnectionFactory::create_video_track(
    rust::String label,
    std::shared_ptr<VideoTrackSource> source) const {
  return std::static_pointer_cast<VideoTrack>(
      rtc_runtime_->get_or_create_media_stream_track(
          peer_factory_->CreateVideoTrack(source->get(), label.c_str())));
}

std::shared_ptr<AudioTrack> PeerConnectionFactory::create_audio_track(
    rust::String label,
    std::shared_ptr<AudioTrackSource> source) const {
  return std::static_pointer_cast<AudioTrack>(
      rtc_runtime_->get_or_create_media_stream_track(
          peer_factory_->CreateAudioTrack(label.c_str(), source->get().get())));
}

std::shared_ptr<AudioTrack> PeerConnectionFactory::create_device_audio_track(
    rust::String label) const {
  // Create an audio source that uses the ADM for capture
  // Tether: with options that can change; was peer_factory_->CreateAudioSource.
  webrtc::scoped_refptr<webrtc::AudioSourceInterface> audio_source =
      webrtc::make_ref_counted<MicrophoneSource>();

  if (!audio_source) {
    RTC_LOG(LS_ERROR) << "Failed to create device audio source";
    return nullptr;
  }

  return std::static_pointer_cast<AudioTrack>(
      rtc_runtime_->get_or_create_media_stream_track(
          peer_factory_->CreateAudioTrack(label.c_str(), audio_source.get())));
}

RtpCapabilities PeerConnectionFactory::rtp_sender_capabilities(
    MediaType type) const {
  return to_rust_rtp_capabilities(peer_factory_->GetRtpSenderCapabilities(
      static_cast<webrtc::MediaType>(type)));
}

RtpCapabilities PeerConnectionFactory::rtp_receiver_capabilities(
    MediaType type) const {
  return to_rust_rtp_capabilities(peer_factory_->GetRtpReceiverCapabilities(
      static_cast<webrtc::MediaType>(type)));
}

rust::Vec<rust::String> PeerConnectionFactory::video_encoder_backend_codecs(
    VideoEncoderBackend backend) const {
  rust::Vec<rust::String> codecs;
  if (!peer_factory_) {
    return codecs;
  }
  for (const auto& codec : video_encoder_factory_->BackendCodecs(backend)) {
    codecs.push_back(codec);
  }
  return codecs;
}

std::shared_ptr<AudioDeviceController> PeerConnectionFactory::audio_device() const {
  return audio_device_;
}

bool PeerConnectionFactory::zero_playout_delay_enabled() const {
  return env_.field_trials().Lookup("WebRTC-ForcePlayoutDelay") ==
         kForcePlayoutDelayValue;
}

// Tether
void set_microphone_processing(bool echo_cancellation,
                               bool noise_suppression,
                               bool auto_gain_control,
                               bool voice) {
  microphone().echo_cancellation = echo_cancellation;
  microphone().noise_suppression = noise_suppression;
  microphone().auto_gain_control = auto_gain_control;
  microphone().voice = voice;
}

// Tether
void set_microphone_volume(float volume) {
  microphone().volume = volume;
  std::lock_guard<std::mutex> lock(microphone().mutex);
  if (microphone().processing) {
    microphone().processing->SetRuntimeSetting(
        webrtc::AudioProcessing::RuntimeSetting::CreateCapturePostGain(volume));
  }
}

#if defined(WEBRTC_WIN)
// Tether: something about the newest factory's devices, or `otherwise`.
template <typename Result, typename Ask>
static Result AskDevices(Result otherwise, Ask ask) {
  std::shared_ptr<RtcRuntime> runtime;
  webrtc::scoped_refptr<AdmProxy> device = newest_device(runtime);
  if (!device) {
    return otherwise;
  }
  Result result = ask(*device);
  // The proxy needs its runtime's threads to go away.
  device = nullptr;
  return result;
}

// Tether
bool choose_microphone(rust::Str device) {
  return AskDevices(false, [&](AdmProxy& devices) {
    return devices.ChooseRecordingDevice(std::string(device));
  });
}

// Tether
bool choose_speakers(rust::Str device) {
  return AskDevices(false, [&](AdmProxy& devices) {
    return devices.ChoosePlayoutDevice(std::string(device));
  });
}

// Tether
int32_t microphone_trouble() {
  return static_cast<int32_t>(AskDevices(
      SoundTrouble::kNone,
      [](AdmProxy& devices) { return devices.RecordingTrouble(); }));
}

// Tether: the everyday default, not the "communications" one: that can be a
// headset's low-quality call mode.
bool use_default_microphone() {
  return choose_microphone("");
}

// Tether
bool use_default_speakers() {
  return choose_speakers("");
}
#else
// Tether
bool choose_microphone(rust::Str) {
  return false;
}

// Tether
bool choose_speakers(rust::Str) {
  return false;
}

// Tether
int32_t microphone_trouble() {
  return 0;
}

// Tether: PulseAudio's list starts with the default.
static constexpr uint16_t kDefault = 0;

// Tether
bool use_default_microphone() {
  std::shared_ptr<RtcRuntime> runtime;
  webrtc::scoped_refptr<AdmProxy> device = newest_device(runtime);
  if (!device) {
    return false;
  }
  bool recording = device->RecordingIsInitialized();
  if (recording) {
    device->StopRecording();
  }
  bool done = device->ChooseRecordingDevice(kDefault) == 0;
  if (recording) {
    done = device->InitRecording() == 0 && device->StartRecording() == 0 && done;
  }
  // The proxy needs its runtime's threads to go away.
  device = nullptr;
  return done;
}

// Tether
bool use_default_speakers() {
  std::shared_ptr<RtcRuntime> runtime;
  webrtc::scoped_refptr<AdmProxy> device = newest_device(runtime);
  if (!device) {
    return false;
  }
  bool playing = device->PlayoutIsInitialized();
  if (playing) {
    device->StopPlayout();
  }
  bool done = device->ChoosePlayoutDevice(kDefault) == 0;
  if (playing) {
    done = device->InitPlayout() == 0 && device->StartPlayout() == 0 && done;
  }
  device = nullptr;
  return done;
}
#endif

std::shared_ptr<PeerConnectionFactory> create_peer_connection_factory() {
  return std::make_shared<PeerConnectionFactory>(RtcRuntime::create());
}

std::shared_ptr<PeerConnectionFactory>
create_peer_connection_factory_with_zero_playout_delay() {
  return std::make_shared<PeerConnectionFactory>(RtcRuntime::create(), true);
}

std::shared_ptr<PeerConnectionFactory>
create_peer_connection_factory_with_options(bool zero_playout_delay,
                                            bool enable_warp) {
  return std::make_shared<PeerConnectionFactory>(RtcRuntime::create(),
                                                 zero_playout_delay,
                                                 enable_warp);
}

}  // namespace livekit_ffi
