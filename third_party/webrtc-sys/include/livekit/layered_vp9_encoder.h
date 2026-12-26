/*
 * Tether: how VP9 video is encoded. Not part of LiveKit's crate.
 *
 * Licensed under the Apache License, Version 2.0, like the rest of it.
 */

#pragma once

#include <cstddef>
#include <cstdint>
#include <memory>
#include <optional>
#include <vector>

#include "api/environment/environment.h"
#include "api/video_codecs/video_encoder.h"

namespace livekit_ffi {

// Tells drawn pictures (text, windows, web pages) from filmed or rendered
// ones (cameras, games, films) by the parts of them that move, and the first
// one by all of it.
class DrawnContentDetector {
 public:
  // Call with each picture's luma and when it was taken, in milliseconds;
  // returns whether it's drawn.
  bool Look(const uint8_t* luma, int stride, int width, int height, int64_t at);

 private:
  // Looks this often, at one in so many blocks each way.
  static constexpr int64_t kLookEvery = 300;
  static constexpr int kBlockStep = 3;
  static constexpr int kPlainPercent = 35;
  // Something plain with less contrast than this can be a wall or the dark.
  static constexpr int kContrast = 40;
  // Looks in a row that must disagree before it changes its mind, unless most
  // of the picture is new and leaves no doubt.
  static constexpr int kVotes = 3;

  std::vector<uint8_t> last_;
  int last_width_ = 0;
  std::optional<int64_t> looked_;
  int votes_ = 0;
  bool drawn_ = false;
};

// Tells whether anything is new in a picture.
class ChangeDetector {
 public:
  // Call with each picture's luma.
  bool Look(const uint8_t* luma, int stride, int width, int height);

 private:
  // Looks at one in so many rows.
  static constexpr int kRowStep = 8;

  std::vector<uint8_t> last_;
  int last_width_ = 0;
};

// The biggest of the sizes that count as small, in pixels.
inline constexpr int kSmallSize = 600'000;

// Decides how many of a picture's sizes are sent: all of them, or not the
// biggest while the connection is too slow for it.
//
// A big rough picture looks better than a small fine one made of as many bits,
// so a size is only too big when the encoder has to skip pictures for it. How
// rough each size gets with how many bits follows from the last pictures. So
// as soon as the connection carries more or less, it's clear what to send, and
// nothing has to be tried out.
//
// Text and windows always go out in all sizes: skipped pictures don't hurt
// there, but nobody can read them in a smaller size. So does a picture that
// holds still, as there's time for it.
class SizeChooser {
 public:
  // The encoder starts, for sizes of that many pixels, the smallest first.
  void Start(std::vector<int> pixels);

  // What the connection has for them, in bits a second, and how many of the
  // sizes WebRTC would send with that.
  void Give(int64_t bits, size_t sizes);

  // Call before each picture: when it was taken, in milliseconds, whether
  // anything is new in it, and whether it's drawn.
  void Expect(int64_t at, bool fresh, bool drawn);

  // Call after it: how many bits it took, 0 if it was skipped, and the quantizer
  // of the biggest size sent, 0 to 255.
  void Look(int64_t took, int roughness);

  // How many of the sizes to send, the smallest first.
  size_t sizes() const { return sizes_; }

 private:
  // Measured with games: this much finer with twice the bits, this much
  // rougher with twice the pixels.
  static constexpr double kFinerWithBits = 33;
  static constexpr double kRougherWithPixels = 31.5;
  // From where on a big size is too rough: the encoder makes it no rougher than
  // 224 and skips pictures instead, 2 of 10 with this.
  static constexpr double kTooRough = 236;
  // For a small one it's when half of the pictures are skipped, as the next
  // smaller one is only a blur.
  static constexpr double kSmallTooRough = 273;
  // It's sent again when it's less rough than that by so much.
  static constexpr double kFiner = 19;
  // How long it takes to know what the connection carries, at first.
  static constexpr int64_t kStarts = 1500;
  // The first picture of a size takes the bits of many, so some after it are
  // skipped on any connection. That passes.
  static constexpr int64_t kSettles = 1000;
  // How many of the last pictures count, and how many of them what's expected
  // of another size is worth. A pause between two isn't longer than this.
  static constexpr double kLooks = 40;
  static constexpr double kGuess = 10;
  static constexpr int64_t kLongPause = 200;
  // How long to wait before a size is sent again that was too big, unless the
  // connection got much better; twice as long each time that it is again.
  static constexpr int64_t kPatience = 5000;
  static constexpr int64_t kMostPatience = 300'000;
  // A picture holds still when nothing was new for so long, and moves again
  // after so many new ones that came quickly.
  static constexpr int64_t kStill = 700;
  static constexpr int64_t kMoves = 300;
  static constexpr int kMoving = 30;

  // How many bits the connection has for each picture.
  double Has() const;
  // How rough a size of that many pixels would be now if none were skipped.
  double Roughness(int pixels) const;
  // By how much one of the sizes is too rough now, or less than 0.
  double TooRough(size_t size) const;
  // How many are best while it moves, by all that's known.
  size_t Best() const;
  void Send(size_t sizes);
  // Whether enough pictures were seen to tell how rough the next ones get.
  bool Knows() const { return roughness_ && looks_ >= kGuess; }
  void Forget();

  std::vector<int> pixels_;
  // It hasn't run for long enough with these to know what they get.
  bool started_ = false;
  size_t sizes_ = 1;
  size_t given_ = 1;
  int64_t bits_ = 0;
  bool drawn_ = false;
  bool still_ = false;
  // When something was new last, and how many new ones came since it held still.
  int64_t fresh_ = 0;
  int moves_ = 0;

  // Of the last pictures that were sent, and how many bits one took. They had
  // `of_` pixels.
  std::optional<double> roughness_;
  double took_ = 0;
  double looks_ = 0;
  int of_ = 0;
  // How much time there is from one picture to the next, sent or not.
  double every_ = 33;

  // When the first picture was taken, the first one in these sizes, and the
  // last one.
  std::optional<int64_t> began_;
  std::optional<int64_t> since_;
  std::optional<int64_t> last_;
  // The bits with which the next bigger size was too big.
  int64_t too_few_ = 0;
  int64_t patience_ = kPatience;
  bool grew_ = false;
};

// libvpx's VP9 encoder as Tether uses it, for a picture sent in several sizes.
std::unique_ptr<webrtc::VideoEncoder> CreateLayeredVp9Encoder(
    const webrtc::Environment& env);

}  // namespace livekit_ffi
