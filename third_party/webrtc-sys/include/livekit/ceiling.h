/*
 * Tether: keeps a sound from being cut off at the top. Not part of LiveKit's
 * crate.
 *
 * Licensed under the Apache License, Version 2.0, like the rest of it.
 */

#pragma once

#include <cstddef>
#include <cstdint>
#include <vector>

namespace livekit_ffi {

// How loud a voice gets at its loudest, 1 being what a sample can hold (that's
// 6 dB below it). A computer adds up everything that plays, and what gets too
// loud together is cut off, at least on Linux: a voice that goes all the way up
// crackles next to a film or a game. This leaves room for them. On the whole
// it's as loud as before, as voices are that loud only for moments.
inline constexpr float kVoiceTop = 0.5f;

// Makes a sound quieter just before it would go over a top, and lets go of it
// slowly. All below that comes out as it was, only 3 ms later.
class Ceiling {
 public:
  explicit Ceiling(float top) : top_(top) {}

  void set_top(float top) { top_ = top; }

  // In place: `frames` times one sample for each of the `channels`, which all
  // get quieter together.
  void Process(float* samples, size_t channels, size_t frames, int rate);

  // Whether some of the sound is still inside.
  bool HoldsSound() const { return rate_ != 0; }
  // Before the next sound that doesn't follow the last.
  void Forget() { rate_ = 0; }

 private:
  void Start(size_t channels, int rate);

  float top_;
  int rate_ = 0;
  size_t channels_ = 0;
  // How far it looks ahead, in frames.
  size_t ahead_ = 0;
  uint64_t now_ = 0;
  // What has come in and not gone out yet.
  std::vector<float> waiting_;
  // The least volume that's needed from now on: at the front for the next
  // `lasts_` frames, then what comes after that.
  struct Needed {
    uint64_t when;
    float volume;
  };
  std::vector<Needed> needed_;
  size_t first_ = 0;
  size_t count_ = 0;
  size_t lasts_ = 0;
  // The volume, going down at once and up slowly, and its last values: the
  // mean of them is what it's turned down by.
  float volume_ = 1.0f;
  float up_ = 0.0f;
  std::vector<float> volumes_;
  double sum_ = 0.0;
};

}  // namespace livekit_ffi
