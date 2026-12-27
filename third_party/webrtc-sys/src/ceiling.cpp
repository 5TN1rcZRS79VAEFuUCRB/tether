/*
 * Tether: keeps a sound from being cut off at the top. Not part of LiveKit's
 * crate.
 *
 * Licensed under the Apache License, Version 2.0, like the rest of it.
 */

#include "livekit/ceiling.h"

#include <algorithm>
#include <cmath>
#include <utility>

namespace livekit_ffi {
namespace {

constexpr double kAheadSeconds = 0.003;
// Longer than one period of the deepest voice, whose every swing would change
// the volume otherwise.
constexpr double kHoldsSeconds = 0.012;
constexpr double kLetsGoSeconds = 0.25;

}  // namespace

void Ceiling::Start(size_t channels, int rate) {
  rate_ = rate;
  channels_ = channels;
  ahead_ = std::max<size_t>(std::lround(kAheadSeconds * rate), 1);
  lasts_ = ahead_ + std::lround(kHoldsSeconds * rate);
  now_ = 0;
  waiting_.assign(ahead_ * channels, 0.0f);
  needed_.assign(lasts_ + 1, {});
  first_ = count_ = 0;
  volume_ = 1.0f;
  up_ = static_cast<float>(1.0 - std::exp(-1.0 / (kLetsGoSeconds * rate)));
  volumes_.assign(ahead_, 1.0f);
  sum_ = static_cast<double>(ahead_);
}

void Ceiling::Process(float* samples,
                      size_t channels,
                      size_t frames,
                      int rate) {
  if (rate != rate_ || channels != channels_) {
    Start(channels, rate);
  }
  for (size_t frame = 0; frame < frames; ++frame, ++now_) {
    float* const sound = samples + frame * channels;
    float loudest = 0.0f;
    for (size_t channel = 0; channel < channels; ++channel) {
      loudest = std::max(loudest, std::abs(sound[channel]));
    }

    // Whatever needs more than this one, and is over sooner, doesn't count.
    const float volume = loudest > top_ ? top_ / loudest : 1.0f;
    const size_t room = needed_.size();
    while (count_ > 0 &&
           needed_[(first_ + count_ - 1) % room].volume >= volume) {
      --count_;
    }
    needed_[(first_ + count_) % room] = {now_, volume};
    ++count_;
    if (now_ - needed_[first_].when >= lasts_) {
      first_ = (first_ + 1) % room;
      --count_;
    }

    const float least = needed_[first_].volume;
    volume_ += (least - volume_) * up_;
    // Down at once, and all the way up in the end.
    if (volume_ > least - 0.001f) {
      volume_ = least;
    }
    const size_t place = now_ % ahead_;
    sum_ += static_cast<double>(volume_) - volumes_[place];
    volumes_[place] = volume_;
    const float turned_down = static_cast<float>(sum_ / ahead_);
    for (size_t channel = 0; channel < channels; ++channel) {
      std::swap(waiting_[place * channels + channel], sound[channel]);
      sound[channel] *= turned_down;
    }
  }
}

}  // namespace livekit_ffi
