/*
 * Tether: how VP9 video is encoded. Not part of LiveKit's crate.
 *
 * Licensed under the Apache License, Version 2.0, like the rest of it.
 */

#pragma once

#include <cstddef>
#include <cstdint>
#include <memory>
#include <vector>

#include "api/environment/environment.h"
#include "api/video_codecs/video_encoder.h"

namespace livekit_ffi {

// Tells drawn pictures (text, windows, web pages) from filmed or rendered
// ones (cameras, games, films) by the parts of them that move.
class DrawnContentDetector {
 public:
  // Call with each picture's luma; returns whether it's drawn.
  bool Look(const uint8_t* luma, int stride, int width, int height);

 private:
  // Every so many pictures, one in so many blocks each way.
  static constexpr int kLookEvery = 10;
  static constexpr int kBlockStep = 3;
  static constexpr int kPlainPercent = 35;
  // Looks in a row that must disagree before it changes its mind.
  static constexpr int kVotes = 3;

  std::vector<uint8_t> last_;
  int last_width_ = 0;
  int looks_ = 0;
  int votes_ = 0;
  bool drawn_ = false;
};

// libvpx's VP9 encoder as Tether uses it, for a picture sent in several sizes.
std::unique_ptr<webrtc::VideoEncoder> CreateLayeredVp9Encoder(
    const webrtc::Environment& env);

}  // namespace livekit_ffi
