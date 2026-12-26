/*
 * Tether: how VP9 video is encoded. Not part of LiveKit's crate.
 *
 * Licensed under the Apache License, Version 2.0, like the rest of it.
 */

#include "livekit/layered_vp9_encoder.h"

#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <utility>
#include <vector>

#include "api/units/time_delta.h"
#include "api/video/video_frame.h"
#include "api/video/video_frame_buffer.h"
#include "livekit/voices_first.h"
#include "modules/video_coding/codecs/interface/libvpx_interface.h"
#include "modules/video_coding/codecs/vp9/libvpx_vp9_encoder.h"
#include "modules/video_coding/include/video_error_codes.h"
#include "rtc_base/logging.h"
#include "system_wrappers/include/clock.h"

namespace livekit_ffi {

namespace {
constexpr int kBlock = 16;
// libvpx crashes on pictures narrower or lower than this.
constexpr int kLeastSide = 48;
// The smallest size sent is a quarter of the whole picture.
constexpr int kLeastWholeSide = 4 * kLeastSide;
// What a size gets of the next bigger one's bits, which has four times as many
// pixels. With this all of them look about equally good.
constexpr double kShareOfBigger = 0.31;
// How rough a picture may get, of 63, before one is skipped instead. Rougher
// big ones get full of wrong colours; small ones are bad by then anyway, and
// better to watch when they move smoothly. WebRTC's 52 skips more, and looks
// no better.
constexpr int kRoughest = 56;
constexpr int kSmallRoughest = 60;
// WebRTC has at most four processors work on a picture. One this big is ready
// a quarter sooner with twice as many, for the same work.
constexpr int kBigSize = 1'400'000;
constexpr int kMostThreads = 8;
// A picture is left out if it'd be sent only after more than this.
constexpr webrtc::TimeDelta kLongWait = webrtc::TimeDelta::Millis(200);
// How much more or less the next picture may get than the last one. libvpx
// forgets that it has spent too much when it's half as much again, or less than
// half.
constexpr double kMostChange = 1.4;
}  // namespace

bool DrawnContentDetector::Look(const uint8_t* luma,
                                int stride,
                                int width,
                                int height,
                                int64_t at) {
  if (looked_ && at - *looked_ < kLookEvery && at >= *looked_) {
    return drawn_;
  }
  const bool first = !looked_;
  looked_ = at;
  const int across = width / kBlock / kBlockStep;
  const int down = height / kBlock / kBlockStep;
  const size_t size = static_cast<size_t>(across) * down * kBlock * kBlock;
  const bool comparable = last_.size() == size && last_width_ == width;
  last_.resize(size);
  last_width_ = width;

  // How many blocks are new, how many of those say something, and how many say
  // that they're drawn.
  int fresh = 0;
  int telling = 0;
  int drawn = 0;
  uint8_t* last = last_.data();
  for (int y = 0; y < down; ++y) {
    for (int x = 0; x < across; ++x) {
      const uint8_t* block =
          luma + static_cast<ptrdiff_t>(y) * kBlockStep * kBlock * stride +
          x * kBlockStep * kBlock;
      std::array<uint16_t, 256> counts{};
      int darkest = 255;
      int brightest = 0;
      bool same = true;
      for (int row = 0; row < kBlock; ++row, block += stride, last += kBlock) {
        same = same && std::equal(block, block + kBlock, last);
        std::copy(block, block + kBlock, last);
        for (int column = 0; column < kBlock; ++column) {
          ++counts[block[column]];
          darkest = std::min<int>(darkest, block[column]);
          brightest = std::max<int>(brightest, block[column]);
        }
      }
      if (same && !first) {
        continue;
      }
      ++fresh;
      // Drawn things are mostly one plain colour with something else on it; a
      // camera's or a game's pixels nearly all differ.
      const bool plain =
          *std::max_element(counts.begin(), counts.end()) * 100 >=
          kPlainPercent * kBlock * kBlock;
      if (!plain) {
        ++telling;
      } else if (brightest - darkest >= kContrast) {
        ++telling;
        ++drawn;
      }
    }
  }
  // Too little is new to tell, or the picture is too small to look at.
  if ((!comparable && !first) || telling == 0 ||
      telling * 100 < across * down * 2) {
    return drawn_;
  }
  const int percent = drawn * 100 / telling;
  if (first) {
    drawn_ = percent > 50;
    return drawn_;
  }
  const bool other = drawn_ ? percent < 50 : percent > 75;
  const bool sure = fresh * 2 > across * down && (percent < 20 || percent > 90);
  votes_ = other ? votes_ + (sure ? kVotes : 1) : 0;
  if (votes_ >= kVotes) {
    votes_ = 0;
    drawn_ = !drawn_;
  }
  return drawn_;
}

bool ChangeDetector::Look(const uint8_t* luma,
                          int stride,
                          int width,
                          int height) {
  const size_t rows = (height + kRowStep - 1) / kRowStep;
  bool fresh = last_width_ != width || last_.size() != rows * width;
  last_.resize(rows * width);
  last_width_ = width;
  uint8_t* last = last_.data();
  for (int y = 0; y < height; y += kRowStep, last += width) {
    const uint8_t* row = luma + static_cast<ptrdiff_t>(y) * stride;
    if (fresh || !std::equal(row, row + width, last)) {
      fresh = true;
      std::copy(row, row + width, last);
    }
  }
  return fresh;
}

double SizeChooser::Has() const {
  return std::max<int64_t>(bits_, 1000) * every_ / 1000;
}

double SizeChooser::Roughness(int pixels) const {
  // When half of them are skipped, each of the others takes twice as many.
  return *roughness_ + kFinerWithBits * std::log2(took_ / Has()) +
         kRougherWithPixels * std::log2(static_cast<double>(pixels) / of_);
}

double SizeChooser::TooRough(size_t size) const {
  const int pixels = pixels_[size];
  return Roughness(pixels) -
         (pixels > kSmallSize ? kTooRough : kSmallTooRough);
}

size_t SizeChooser::Best() const {
  if (!Knows()) {
    return std::max<size_t>(given_, 1);
  }
  size_t sizes = pixels_.size();
  while (sizes > 1 && TooRough(sizes - 1) > 0) {
    --sizes;
  }
  return sizes;
}

void SizeChooser::Send(size_t sizes) {
  if (sizes < sizes_) {
    too_few_ = bits_;
  }
  sizes_ = sizes;
  since_ = std::nullopt;
  if (roughness_) {
    // What's to be expected, until the first pictures tell.
    roughness_ = Roughness(pixels_[sizes - 1]);
    took_ = Has();
    of_ = pixels_[sizes - 1];
    looks_ = kGuess;
  }
}

void SizeChooser::Start(std::vector<int> pixels) {
  since_ = std::nullopt;
  if (pixels == pixels_) {
    return;
  }
  pixels_ = std::move(pixels);
  given_ = pixels_.size();
  Send(drawn_ || still_ ? given_ : Best());
  // If it's fewer than before, that's not because they were too big.
  too_few_ = 0;
  started_ = true;
}

void SizeChooser::Give(int64_t bits, size_t sizes) {
  bits_ = bits;
  if (sizes == 0) {
    return;
  }
  given_ = std::min(sizes, pixels_.size());
  if (drawn_ || still_) {
    return;
  }
  // Right after the start it's still what there was for the sizes of before.
  if (Knows() ? started_ && Best() > sizes_ : given_ != sizes_) {
    Send(Best());
  }
}

void SizeChooser::Forget() {
  roughness_ = std::nullopt;
  looks_ = 0;
}

void SizeChooser::Expect(int64_t at, bool fresh, bool drawn) {
  const bool all = drawn_ || still_;
  const int64_t after = at - last_.value_or(at);
  last_ = at;
  began_ = began_.value_or(at);
  every_ += (std::clamp<int64_t>(after, 1, kLongPause) - every_) / kLooks;
  if (fresh) {
    fresh_ = at;
    if (after < kMoves && ++moves_ >= kMoving) {
      still_ = false;
    }
  } else if (at - fresh_ >= kStill) {
    moves_ = 0;
    still_ = true;
  }
  // What was seen until now says nothing about something else.
  if (drawn != drawn_ || (still_ && moves_ == 0)) {
    drawn_ = drawn;
    Forget();
  }
  if ((drawn_ || still_) != all) {
    const size_t sizes = all ? Best() : pixels_.size();
    if (sizes != sizes_) {
      Send(sizes);
    }
  }
  since_ = since_.value_or(at);
}

void SizeChooser::Look(int64_t took, int roughness) {
  if (drawn_ || (still_ && moves_ == 0)) {
    return;
  }
  const int64_t age = *last_ - *since_;
  if (age >= kSettles) {
    started_ = false;
    looks_ = std::min(looks_ + 1, kLooks);
    if (took > 0) {
      if (!roughness_) {
        roughness_ = roughness;
        took_ = took;
      }
      *roughness_ += (roughness - *roughness_) / looks_;
      took_ += (took - took_) / looks_;
      of_ = pixels_[sizes_ - 1];
    }
  }
  if (still_ || !Knows() || *last_ - *began_ < kStarts) {
    return;
  }
  if (sizes_ > 1 && TooRough(sizes_ - 1) > 0) {
    // Twice as long if it was too early.
    patience_ = grew_ && age < 2 * patience_
                    ? std::min(2 * patience_, kMostPatience)
                    : kPatience;
    grew_ = false;
    Send(sizes_ - 1);
  } else if (sizes_ < pixels_.size() && age >= kSettles &&
             TooRough(sizes_) < -kFiner &&
             (age >= patience_ || bits_ * 2 > too_few_ * 3)) {
    grew_ = true;
    Send(sizes_ + 1);
  }
}

namespace {

// The libvpx functions WebRTC's encoder calls, but with more threads, and told
// more about each picture:
//
// Whether it's drawn (text, windows) or filmed (games, films, cameras). WebRTC
// only sets that for its own kind of screen sharing, which can't have layers
// of different sizes.
//
// And how much time there is for it. WebRTC says how many pictures came in the
// second before. After a pause that's one, so when a page moved again each of
// the next thirty pictures took a whole second's bits, and it arrived seconds
// late.
class ContentAwareVpx final : public webrtc::LibvpxInterface {
 public:
  ContentAwareVpx() : inner_(webrtc::LibvpxInterface::Create()) {}

  // About the next picture: how long after the last one it was taken, in
  // milliseconds, whether anything is new in it, and whether it's drawn.
  void Expect(int64_t after, bool fresh, bool drawn) {
    after_ = after;
    fresh_ = fresh;
    drawn_ = drawn;
  }

  vpx_codec_err_t codec_enc_init(vpx_codec_ctx_t* ctx,
                                 vpx_codec_iface_t* iface,
                                 const vpx_codec_enc_cfg_t* cfg,
                                 vpx_codec_flags_t flags) const override {
    tuned_for_drawn_ = false;
    const vpx_codec_enc_cfg_t faster = Faster(*cfg);
    return inner_->codec_enc_init(ctx, iface, &faster, flags);
  }
  vpx_codec_err_t codec_encode(vpx_codec_ctx_t* ctx,
                               const vpx_image_t* img,
                               vpx_codec_pts_t pts,
                               uint64_t duration,
                               vpx_enc_frame_flags_t flags,
                               uint64_t deadline) const override {
    if (img == nullptr) {
      return inner_->codec_encode(ctx, img, pts, duration, flags, deadline);
    }
    // As drawn, a picture can only get finer in small steps. So not when it's
    // the last one again, which is there for just that.
    const bool drawn = drawn_ && fresh_;
    if (drawn != tuned_for_drawn_ &&
        inner_->codec_control(ctx, VP9E_SET_TUNE_CONTENT,
                              static_cast<int>(drawn ? VP9E_CONTENT_SCREEN
                                                     : VP9E_CONTENT_DEFAULT)) ==
            VPX_CODEC_OK) {
      tuned_for_drawn_ = drawn;
    }
    began_ += lasts_ * kTicks;
    const bool whole = (flags & VPX_EFLAG_FORCE_KF) != 0;
    const double after = static_cast<double>(std::clamp<int64_t>(
        after_, 1, whole ? kWholeLasts : fresh_ ? kFreshLasts : kSameLasts));
    // Pictures never come quite regularly, but each should look alike.
    lasts_ = after > lasts_ * 1.7 || after * 1.7 < lasts_
                 ? after
                 : lasts_ + (after - lasts_) / 8;
    return inner_->codec_encode(ctx, img, static_cast<vpx_codec_pts_t>(began_),
                                static_cast<uint64_t>(lasts_ * kTicks), flags,
                                deadline);
  }

  vpx_image_t* img_alloc(vpx_image_t* img,
                         vpx_img_fmt_t fmt,
                         unsigned int d_w,
                         unsigned int d_h,
                         unsigned int align) const override {
    return inner_->img_alloc(img, fmt, d_w, d_h, align);
  }
  vpx_image_t* img_wrap(vpx_image_t* img,
                        vpx_img_fmt_t fmt,
                        unsigned int d_w,
                        unsigned int d_h,
                        unsigned int stride_align,
                        unsigned char* img_data) const override {
    return inner_->img_wrap(img, fmt, d_w, d_h, stride_align, img_data);
  }
  void img_free(vpx_image_t* img) const override {
    return inner_->img_free(img);
  }
  vpx_codec_err_t codec_enc_config_set(
      vpx_codec_ctx_t* ctx,
      const vpx_codec_enc_cfg_t* cfg) const override {
    const vpx_codec_enc_cfg_t faster = Faster(*cfg);
    return inner_->codec_enc_config_set(ctx, &faster);
  }
  vpx_codec_err_t codec_enc_config_default(vpx_codec_iface_t* iface,
                                           vpx_codec_enc_cfg_t* cfg,
                                           unsigned int usage) const override {
    return inner_->codec_enc_config_default(iface, cfg, usage);
  }
  vpx_codec_err_t codec_enc_init_multi(vpx_codec_ctx_t* ctx,
                                       vpx_codec_iface_t* iface,
                                       vpx_codec_enc_cfg_t* cfg,
                                       int num_enc,
                                       vpx_codec_flags_t flags,
                                       vpx_rational_t* dsf) const override {
    return inner_->codec_enc_init_multi(ctx, iface, cfg, num_enc, flags, dsf);
  }
  vpx_codec_err_t codec_destroy(vpx_codec_ctx_t* ctx) const override {
    return inner_->codec_destroy(ctx);
  }
  vpx_codec_err_t codec_control(vpx_codec_ctx_t* ctx,
                                vp8e_enc_control_id ctrl_id,
                                uint32_t param) const override {
    return inner_->codec_control(ctx, ctrl_id, param);
  }
  vpx_codec_err_t codec_control(vpx_codec_ctx_t* ctx,
                                vp8e_enc_control_id ctrl_id,
                                int param) const override {
    return inner_->codec_control(ctx, ctrl_id, param);
  }
  vpx_codec_err_t codec_control(vpx_codec_ctx_t* ctx,
                                vp8e_enc_control_id ctrl_id,
                                int* param) const override {
    return inner_->codec_control(ctx, ctrl_id, param);
  }
  vpx_codec_err_t codec_control(vpx_codec_ctx_t* ctx,
                                vp8e_enc_control_id ctrl_id,
                                vpx_roi_map* param) const override {
    return inner_->codec_control(ctx, ctrl_id, param);
  }
  vpx_codec_err_t codec_control(vpx_codec_ctx_t* ctx,
                                vp8e_enc_control_id ctrl_id,
                                vpx_active_map* param) const override {
    return inner_->codec_control(ctx, ctrl_id, param);
  }
  vpx_codec_err_t codec_control(vpx_codec_ctx_t* ctx,
                                vp8e_enc_control_id ctrl_id,
                                vpx_scaling_mode* param) const override {
    return inner_->codec_control(ctx, ctrl_id, param);
  }
  vpx_codec_err_t codec_control(vpx_codec_ctx_t* ctx,
                                vp8e_enc_control_id ctrl_id,
                                vpx_svc_extra_cfg_t* param) const override {
    if (param != nullptr) {
      std::copy(roughest_.begin(), roughest_.end(), param->max_quantizers);
    }
    return inner_->codec_control(ctx, ctrl_id, param);
  }
  vpx_codec_err_t codec_control(vpx_codec_ctx_t* ctx,
                                vp8e_enc_control_id ctrl_id,
                                vpx_svc_frame_drop_t* param) const override {
    return inner_->codec_control(ctx, ctrl_id, param);
  }
  vpx_codec_err_t codec_control(vpx_codec_ctx_t* ctx,
                                vp8e_enc_control_id ctrl_id,
                                void* param) const override {
    return inner_->codec_control(ctx, ctrl_id, param);
  }
  vpx_codec_err_t codec_control(vpx_codec_ctx_t* ctx,
                                vp8e_enc_control_id ctrl_id,
                                vpx_svc_layer_id_t* param) const override {
    return inner_->codec_control(ctx, ctrl_id, param);
  }
  vpx_codec_err_t codec_control(
      vpx_codec_ctx_t* ctx,
      vp8e_enc_control_id ctrl_id,
      vpx_svc_ref_frame_config_t* param) const override {
    return inner_->codec_control(ctx, ctrl_id, param);
  }
  vpx_codec_err_t codec_control(
      vpx_codec_ctx_t* ctx,
      vp8e_enc_control_id ctrl_id,
      vpx_svc_spatial_layer_sync_t* param) const override {
    return inner_->codec_control(ctx, ctrl_id, param);
  }
  vpx_codec_err_t codec_control(vpx_codec_ctx_t* ctx,
                                vp8e_enc_control_id ctrl_id,
                                vpx_rc_funcs_t* param) const override {
    return inner_->codec_control(ctx, ctrl_id, param);
  }
  const vpx_codec_cx_pkt_t* codec_get_cx_data(
      vpx_codec_ctx_t* ctx,
      vpx_codec_iter_t* iter) const override {
    return inner_->codec_get_cx_data(ctx, iter);
  }
  const char* codec_error_detail(vpx_codec_ctx_t* ctx) const override {
    return inner_->codec_error_detail(ctx);
  }
  const char* codec_error(vpx_codec_ctx_t* ctx) const override {
    return inner_->codec_error(ctx);
  }
  const char* codec_err_to_string(vpx_codec_err_t err) const override {
    return inner_->codec_err_to_string(err);
  }

  // For sizes of that many pixels, each in so many parts in time, on a computer
  // with so many processors.
  void SetSizes(const std::vector<int>& pixels, size_t parts, int processors) {
    threads_ = pixels.back() < kBigSize
                   ? 0
                   : std::min(processors / 2, kMostThreads);
    roughest_.fill(kRoughest);
    for (size_t layer = 0; layer < pixels.size() * parts; ++layer) {
      if (pixels[layer / parts] <= kSmallSize) {
        roughest_.at(layer) = kSmallRoughest;
      }
    }
  }

 private:
  vpx_codec_enc_cfg_t Faster(vpx_codec_enc_cfg_t cfg) const {
    cfg.g_threads = std::max<unsigned int>(cfg.g_threads, threads_);
    return cfg;
  }

  const std::unique_ptr<webrtc::LibvpxInterface> inner_;
  // WebRTC's encoder counts time in so many parts of a millisecond.
  static constexpr double kTicks = 90;
  // The most time a picture gets, in milliseconds. A whole one takes the bits of
  // three. One with something new should arrive soon, and gets finer with the
  // next ones. When it's the last one again, nothing else is waiting.
  static constexpr int64_t kWholeLasts = 100;
  static constexpr int64_t kFreshLasts = 200;
  static constexpr int64_t kSameLasts = 1000;

  std::array<int, VPX_MAX_LAYERS> roughest_{};
  int threads_ = 0;
  int64_t after_ = 0;
  bool fresh_ = true;
  bool drawn_ = false;
  // The interface's functions are const; the encoder calls them one at a time.
  mutable bool tuned_for_drawn_ = false;
  // When the last picture began, for libvpx, and how long it lasted.
  mutable double began_ = 0;
  mutable double lasts_ = 33;
};

class LayeredVp9Encoder final : public webrtc::LibvpxVp9Encoder,
                                private webrtc::EncodedImageCallback {
 public:
  explicit LayeredVp9Encoder(const webrtc::Environment& env)
      : LayeredVp9Encoder(env, new ContentAwareVpx()) {}

  int InitEncode(const webrtc::VideoCodec* codec,
                 const Settings& settings) override {
    if (codec == nullptr || codec->codecType != webrtc::kVideoCodecVP9) {
      return LibvpxVp9Encoder::InitEncode(codec, settings);
    }
    webrtc::VideoCodec changed = *codec;
    // Smears text, and costs more than it's worth in a well-lit room.
    changed.VP9()->denoisingOn = false;
    layers_ = std::max<size_t>(changed.VP9()->numberOfSpatialLayers, 1);
    most_ = static_cast<int64_t>(changed.maxBitrate) * 1000;
    int width = changed.width;
    int height = changed.height;
    std::vector<int> pixels{width * height};
    if (layers_ > 1) {
      width = changed.spatialLayers[0].width;
      height = changed.spatialLayers[0].height;
      pixels.clear();
      for (size_t size = 0; size < layers_; ++size) {
        pixels.push_back(changed.spatialLayers[size].width *
                         changed.spatialLayers[size].height);
      }
    }
    // Sends nothing until it's bigger. An error would make WebRTC go on with
    // another codec than the one that was agreed on.
    too_small_ = std::min(width, height) < kLeastSide;
    if (too_small_) {
      RTC_LOG(LS_WARNING) << "Too small a picture to encode: " << width << "x"
                          << height;
      return Release();
    }
    // A slow computer may make the picture smaller, but a long and narrow one
    // not by as much.
    least_pixels_ = kLeastWholeSide * kLeastWholeSide *
                    std::max(width, height) / std::min(width, height);
    vpx_->SetSizes(pixels,
                   std::max<size_t>(changed.VP9()->numberOfTemporalLayers, 1),
                   settings.number_of_cores);
    chooser_.Start(std::move(pixels));
    sizes_ = chooser_.sizes();
    anew_ = false;
    return LibvpxVp9Encoder::InitEncode(&changed, settings);
  }

  int RegisterEncodeCompleteCallback(
      webrtc::EncodedImageCallback* callback) override {
    callback_ = callback;
    return LibvpxVp9Encoder::RegisterEncodeCompleteCallback(
        callback == nullptr ? nullptr : this);
  }

  int Encode(const webrtc::VideoFrame& frame,
             const std::vector<webrtc::VideoFrameType>* types) override {
    if (too_small_) {
      return WEBRTC_VIDEO_CODEC_OK;
    }
    // One that would only wait isn't worth it. There'll be a newer one, and if
    // this had to be a whole one, that has to.
    if (video_waits(clock_.CurrentTime()) > kLongWait) {
      anew_ = anew_ || (types != nullptr && !types->empty() &&
                        types->front() == webrtc::VideoFrameType::kVideoFrameKey);
      return WEBRTC_VIDEO_CODEC_OK;
    }
    frame_ = &frame;
    took_ = 0;
    part_ = std::clamp(video_part(), part_ / kMostChange, part_ * kMostChange);
    Expect(*frame.video_frame_buffer(), frame.timestamp_us() / 1000);
    static const std::vector<webrtc::VideoFrameType> kWhole{
        webrtc::VideoFrameType::kVideoFrameKey};
    const int result = LibvpxVp9Encoder::Encode(frame, anew_ ? &kWhole : types);
    anew_ = anew_ && took_ == 0;
    if (result == WEBRTC_VIDEO_CODEC_OK && given_.bitrate.get_sum_bps() > 0) {
      chooser_.Look(took_, roughness_);
      ShareBitsAgain();
    }
    return result;
  }

  EncoderInfo GetEncoderInfo() const override {
    EncoderInfo info = LibvpxVp9Encoder::GetEncoderInfo();
    // `chooser_` does that.
    info.scaling_settings.thresholds = std::nullopt;
    info.scaling_settings.min_pixels_per_frame =
        std::max(info.scaling_settings.min_pixels_per_frame, least_pixels_);
    return info;
  }

  void SetRates(const RateControlParameters& parameters) override {
    if (too_small_) {
      return;
    }
    given_ = parameters;
    size_t sizes = 0;
    while (sizes < layers_ &&
           given_.bitrate.GetSpatialLayerSum(sizes) > 0) {
      ++sizes;
    }
    chooser_.Give(Bits(), sizes);
    ShareBits();
  }

 private:
  LayeredVp9Encoder(const webrtc::Environment& env, ContentAwareVpx* vpx)
      : LibvpxVp9Encoder(env, {}, std::unique_ptr<webrtc::LibvpxInterface>(vpx)),
        clock_(env.clock()),
        vpx_(vpx) {}

  // A picture taken at `at`, in milliseconds, comes next.
  void Expect(const webrtc::VideoFrameBuffer& picture, int64_t at) {
    bool fresh = true;
    bool drawn = false;
    const auto look = [&](const auto& planes) {
      fresh = changes_.Look(planes.DataY(), planes.StrideY(), planes.width(),
                            planes.height());
      drawn = drawings_.Look(planes.DataY(), planes.StrideY(), planes.width(),
                             planes.height(), at);
    };
    if (picture.type() == webrtc::VideoFrameBuffer::Type::kI420) {
      look(*picture.GetI420());
    } else if (picture.type() == webrtc::VideoFrameBuffer::Type::kNV12) {
      look(*picture.GetNV12());
    }
    vpx_->Expect(at - last_.value_or(at), fresh, drawn);
    last_ = at;
    chooser_.Expect(at, fresh, drawn);
    ShareBitsAgain();
  }

  // What the connection and the app's own limit allow, in bits a second.
  // `most_` is the limit of the last InitEncode; whatever changes the limit
  // must change the size or the layers too, as LocalVideoTrack does.
  int64_t Bits() const {
    return std::max<int64_t>(
        std::min<int64_t>(given_.bandwidth_allocation.bps(), most_),
        given_.bitrate.get_sum_bps());
  }

  void ShareBitsAgain() {
    if (chooser_.sizes() != sizes_ || part_ != shared_) {
      ShareBits();
    }
  }

  // WebRTC never gives a size more than a fixed amount, which is too little
  // for a moving screen, and least of all to the small ones: those skipped so
  // many pictures of a game, and the bigger ones with them, that everyone saw
  // it jerk. Here all there is goes to the sizes that are sent.
  void ShareBits() {
    if (given_.bitrate.get_sum_bps() == 0) {
      LibvpxVp9Encoder::SetRates(given_);
      return;
    }
    const size_t sizes = chooser_.sizes();
    if (sizes != sizes_) {
      RTC_LOG(LS_WARNING) << "Sending " << sizes << " of " << layers_
                          << " sizes with " << Bits() / 1000 << " kbit/s";
      // Whoever watches one that's gone needs a whole picture of a smaller
      // one. With one more, the encoder makes one itself.
      anew_ = sizes < sizes_;
      sizes_ = sizes;
    }
    shared_ = part_;
    RateControlParameters shared = given_;
    double share = 1;
    double shares = 0;
    for (size_t size = 0; size < sizes; ++size) {
      shares += share;
      share *= kShareOfBigger;
    }
    share = 1;
    for (size_t size = layers_; size-- > 0;) {
      double times = 0;
      // WebRTC may have left out this one, but never the smallest.
      const size_t like =
          given_.bitrate.GetSpatialLayerSum(size) > 0 ? size : 0;
      if (size < sizes) {
        times = Bits() * part_ * share / shares /
                std::max<uint32_t>(given_.bitrate.GetSpatialLayerSum(like), 1);
        share *= kShareOfBigger;
      }
      for (size_t part = 0; part < webrtc::kMaxTemporalStreams; ++part) {
        if (given_.bitrate.HasBitrate(like, part)) {
          shared.bitrate.SetBitrate(
              size, part,
              static_cast<uint32_t>(given_.bitrate.GetBitrate(like, part) *
                                    times));
        }
      }
    }
    LibvpxVp9Encoder::SetRates(shared);
  }

  // webrtc::EncodedImageCallback, for each size of a picture, small ones first.
  Result OnEncodedImage(const webrtc::EncodedImage& image,
                        const webrtc::CodecSpecificInfo* info) override {
    took_ += 8 * image.size();
    roughness_ = image.qp_;
    // WebRTC fills these in, but not for a size it would have left out.
    webrtc::EncodedImage whole = image;
    whole.capture_time_ms_ = frame_->render_time_ms();
    whole.ntp_time_ms_ = frame_->ntp_time_ms();
    whole.rotation_ = frame_->rotation();
    return callback_->OnEncodedImage(whole, info);
  }
  void OnFrameDropped(uint32_t rtp_timestamp,
                      int spatial_id,
                      bool is_end_of_temporal_unit) override {
    callback_->OnFrameDropped(rtp_timestamp, spatial_id,
                              is_end_of_temporal_unit);
  }

  webrtc::Clock& clock_;
  // The base class owns it.
  ContentAwareVpx* const vpx_;
  webrtc::EncodedImageCallback* callback_ = nullptr;
  size_t layers_ = 1;
  int64_t most_ = 0;
  int least_pixels_ = 0;
  bool too_small_ = false;
  // What WebRTC set last.
  RateControlParameters given_;
  ChangeDetector changes_;
  DrawnContentDetector drawings_;
  std::optional<int64_t> last_;
  SizeChooser chooser_;
  // How many sizes the encoder makes now, and whether the next picture has to
  // be a whole one.
  size_t sizes_ = 1;
  bool anew_ = false;
  // The part of the bits the next picture gets, and with which they were shared
  // last.
  double part_ = 1;
  double shared_ = 1;
  // Of the picture encoded last, and how many bits it took.
  const webrtc::VideoFrame* frame_ = nullptr;
  int64_t took_ = 0;
  int roughness_ = 0;
};

}  // namespace

std::unique_ptr<webrtc::VideoEncoder> CreateLayeredVp9Encoder(
    const webrtc::Environment& env) {
  return std::make_unique<LayeredVp9Encoder>(env);
}

}  // namespace livekit_ffi
