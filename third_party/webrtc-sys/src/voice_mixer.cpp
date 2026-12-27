/*
 * Tether: puts together what's heard in a call. Not part of LiveKit's crate.
 *
 * Licensed under the Apache License, Version 2.0, like the rest of it.
 */

#include "livekit/voice_mixer.h"

#include <algorithm>
#include <cmath>
#include <map>
#include <memory>
#include <mutex>
#include <utility>
#include <vector>

#include "api/audio/audio_frame.h"
#include "api/make_ref_counted.h"
#include "livekit/ceiling.h"
#include "modules/audio_mixer/audio_mixer_impl.h"

namespace livekit_ffi {
namespace {

using webrtc::AudioFrame;
using webrtc::AudioMixer;

// A bit above where Tether sends them, as they come out of the codec a little
// louder than they went in.
constexpr float kReceivedVoiceTop = kVoiceTop * 1.12f;

// One person's voice, or the sound of their screen.
class Track : public AudioMixer::Source {
 public:
  explicit Track(AudioMixer::Source* source) : source_(source) {}

  AudioFrameInfo GetAudioFrameWithInfo(int rate, AudioFrame* frame) override {
    const AudioFrameInfo info = source_->GetAudioFrameWithInfo(rate, frame);
    if (info == AudioFrameInfo::kNormal) {
      Process(frame);
    } else if (info == AudioFrameInfo::kMuted && ceiling_.HoldsSound()) {
      // The last of it.
      Process(frame);
      ceiling_.Forget();
      return AudioFrameInfo::kNormal;
    }
    return info;
  }
  int Ssrc() const override { return source_->Ssrc(); }
  int PreferredSampleRate() const override {
    return source_->PreferredSampleRate();
  }

 private:
  void Process(AudioFrame* frame) {
    const size_t channels = frame->num_channels();
    const size_t frames = frame->samples_per_channel();
    int16_t* const samples = frame->mutable_data();
    Tell(samples, channels, frames);
    ceiling_.set_top(apart_ < kSure ? kReceivedVoiceTop : 1.0f);
    sound_.resize(channels * frames);
    for (size_t i = 0; i < sound_.size(); ++i) {
      sound_[i] = samples[i] * (static_cast<float>(kLoudestTrack) / 32768.0f);
    }
    ceiling_.Process(sound_.data(), channels, frames, frame->sample_rate_hz());
    for (size_t i = 0; i < sound_.size(); ++i) {
      samples[i] = static_cast<int16_t>(
          std::clamp(std::round(sound_[i] * 32768.0f), -32768.0f, 32767.0f));
    }
  }

  // Whether it's a voice: music, games and films have something else for each
  // ear. Where some of a voice got lost, what stands in for it may too.
  void Tell(const int16_t* samples, size_t channels, size_t frames) {
    bool any = false;
    bool differs = false;
    for (size_t i = 0; i < frames * channels; ++i) {
      any |= samples[i] != 0;
      differs |= samples[i] != samples[i - i % channels];
    }
    if (differs) {
      apart_ = std::min(apart_ + 1, 10 * kSure);
    } else if (any && apart_ > 0) {
      --apart_;
    }
  }

  // Half a second, at 10 ms each.
  static constexpr int kSure = 50;
  AudioMixer::Source* const source_;
  Ceiling ceiling_{kReceivedVoiceTop};
  int apart_ = 0;
  std::vector<float> sound_;
};

class VoiceMixer : public AudioMixer {
 public:
  bool AddSource(Source* source) override {
    auto track = std::make_unique<Track>(source);
    std::lock_guard<std::mutex> lock(mutex_);
    if (tracks_.contains(source) || !mixer_->AddSource(track.get())) {
      return false;
    }
    tracks_.emplace(source, std::move(track));
    return true;
  }
  void RemoveSource(Source* source) override {
    std::lock_guard<std::mutex> lock(mutex_);
    const auto track = tracks_.find(source);
    if (track != tracks_.end()) {
      mixer_->RemoveSource(track->second.get());
      tracks_.erase(track);
    }
  }
  void Mix(size_t channels, AudioFrame* frame) override {
    mixer_->Mix(channels, frame);
  }

 private:
  // For what's in the map. The mixer has one of its own.
  std::mutex mutex_;
  std::map<Source*, std::unique_ptr<Track>> tracks_;
  const webrtc::scoped_refptr<webrtc::AudioMixerImpl> mixer_ =
      webrtc::AudioMixerImpl::Create();
};

}  // namespace

webrtc::scoped_refptr<webrtc::AudioMixer> CreateVoiceMixer() {
  return webrtc::make_ref_counted<VoiceMixer>();
}

}  // namespace livekit_ffi
