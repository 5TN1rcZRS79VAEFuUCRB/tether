/*
 * Tether: how VP9 video is encoded. Not part of LiveKit's crate.
 *
 * Licensed under the Apache License, Version 2.0, like the rest of it.
 */

#include "livekit/layered_vp9_encoder.h"

#include <algorithm>
#include <array>
#include <cstdint>
#include <utility>
#include <vector>

#include "modules/video_coding/codecs/interface/libvpx_interface.h"
#include "modules/video_coding/codecs/vp9/libvpx_vp9_encoder.h"
#include "modules/video_coding/include/video_error_codes.h"
#include "rtc_base/logging.h"

namespace livekit_ffi {

namespace {
constexpr int kBlock = 16;
// libvpx crashes on pictures narrower or lower than this.
constexpr int kLeastSide = 48;
// The smallest size sent is a quarter of the whole picture.
constexpr int kLeastWholeSide = 4 * kLeastSide;
}  // namespace

bool DrawnContentDetector::Look(const uint8_t* luma,
                                int stride,
                                int width,
                                int height) {
  if (looks_++ % kLookEvery != 0) {
    return drawn_;
  }
  const int across = width / kBlock / kBlockStep;
  const int down = height / kBlock / kBlockStep;
  const size_t size = static_cast<size_t>(across) * down * kBlock * kBlock;
  const bool comparable = last_.size() == size && last_width_ == width;
  last_.resize(size);
  last_width_ = width;

  int changed = 0;
  int drawn = 0;
  uint8_t* last = last_.data();
  for (int y = 0; y < down; ++y) {
    for (int x = 0; x < across; ++x) {
      const uint8_t* block =
          luma + static_cast<ptrdiff_t>(y) * kBlockStep * kBlock * stride +
          x * kBlockStep * kBlock;
      std::array<uint16_t, 256> counts{};
      bool same = true;
      for (int row = 0; row < kBlock; ++row, block += stride, last += kBlock) {
        same = same && std::equal(block, block + kBlock, last);
        std::copy(block, block + kBlock, last);
        for (int column = 0; column < kBlock; ++column) {
          ++counts[block[column]];
        }
      }
      if (same) {
        continue;
      }
      ++changed;
      // Drawn things are mostly one plain colour; a camera's or a game's
      // pixels nearly all differ.
      if (*std::max_element(counts.begin(), counts.end()) * 100 >=
          kPlainPercent * kBlock * kBlock) {
        ++drawn;
      }
    }
  }
  // Too little moved to tell, or the picture is too small to look at.
  if (!comparable || changed == 0 || changed * 100 < across * down * 2) {
    return drawn_;
  }
  const int percent = drawn * 100 / changed;
  const bool other = drawn_ ? percent < 50 : percent > 75;
  votes_ = other ? votes_ + 1 : 0;
  if (votes_ >= kVotes) {
    votes_ = 0;
    drawn_ = !drawn_;
  }
  return drawn_;
}

namespace {

// The libvpx functions WebRTC's encoder calls, with one more setting: whether
// the picture is drawn (text, windows) or filmed (games, films, cameras).
// WebRTC only sets that for its own kind of screen sharing, which can't have
// layers of different sizes.
class ContentAwareVpx final : public webrtc::LibvpxInterface {
 public:
  ContentAwareVpx() : inner_(webrtc::LibvpxInterface::Create()) {}

  vpx_codec_err_t codec_enc_init(vpx_codec_ctx_t* ctx,
                                 vpx_codec_iface_t* iface,
                                 const vpx_codec_enc_cfg_t* cfg,
                                 vpx_codec_flags_t flags) const override {
    tuned_for_drawn_ = false;
    return inner_->codec_enc_init(ctx, iface, cfg, flags);
  }
  vpx_codec_err_t codec_encode(vpx_codec_ctx_t* ctx,
                               const vpx_image_t* img,
                               vpx_codec_pts_t pts,
                               uint64_t duration,
                               vpx_enc_frame_flags_t flags,
                               uint64_t deadline) const override {
    if (img != nullptr &&
        (img->fmt == VPX_IMG_FMT_I420 || img->fmt == VPX_IMG_FMT_NV12)) {
      const bool drawn =
          detector_.Look(img->planes[VPX_PLANE_Y], img->stride[VPX_PLANE_Y],
                         img->d_w, img->d_h);
      if (drawn != tuned_for_drawn_ &&
          inner_->codec_control(
              ctx, VP9E_SET_TUNE_CONTENT,
              static_cast<int>(drawn ? VP9E_CONTENT_SCREEN
                                     : VP9E_CONTENT_DEFAULT)) == VPX_CODEC_OK) {
        RTC_LOG(LS_INFO) << "encoding " << (drawn ? "drawn" : "filmed")
                         << " content";
        tuned_for_drawn_ = drawn;
      }
    }
    return inner_->codec_encode(ctx, img, pts, duration, flags, deadline);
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
    return inner_->codec_enc_config_set(ctx, cfg);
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

 private:
  const std::unique_ptr<webrtc::LibvpxInterface> inner_;
  // The interface's functions are const; the encoder calls them one at a time.
  mutable DrawnContentDetector detector_;
  mutable bool tuned_for_drawn_ = false;
};

class LayeredVp9Encoder final : public webrtc::LibvpxVp9Encoder {
 public:
  explicit LayeredVp9Encoder(const webrtc::Environment& env)
      : LibvpxVp9Encoder(env, {}, std::make_unique<ContentAwareVpx>()) {}

  int InitEncode(const webrtc::VideoCodec* codec,
                 const Settings& settings) override {
    if (codec == nullptr || codec->codecType != webrtc::kVideoCodecVP9) {
      return LibvpxVp9Encoder::InitEncode(codec, settings);
    }
    webrtc::VideoCodec changed = *codec;
    // Smears text, and costs more than it's worth in a well-lit room.
    changed.VP9()->denoisingOn = false;
    layers_ = changed.VP9()->numberOfSpatialLayers;
    most_ = static_cast<int64_t>(changed.maxBitrate) * 1000;
    int width = changed.width;
    int height = changed.height;
    if (layers_ > 1) {
      width = changed.spatialLayers[0].width;
      height = changed.spatialLayers[0].height;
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
    return LibvpxVp9Encoder::InitEncode(&changed, settings);
  }

  int Encode(const webrtc::VideoFrame& frame,
             const std::vector<webrtc::VideoFrameType>* types) override {
    return too_small_ ? WEBRTC_VIDEO_CODEC_OK
                      : LibvpxVp9Encoder::Encode(frame, types);
  }

  EncoderInfo GetEncoderInfo() const override {
    EncoderInfo info = LibvpxVp9Encoder::GetEncoderInfo();
    info.scaling_settings.min_pixels_per_frame =
        std::max(info.scaling_settings.min_pixels_per_frame, least_pixels_);
    return info;
  }

  // `most_` is the limit of the last InitEncode; whatever changes the limit
  // must change the size or the layers too, as LocalVideoTrack does.
  //
  // WebRTC never gives a layer more than a fixed amount for its size, which
  // is too little for a moving screen. What the connection and the app's own
  // limit leave over goes to the biggest picture.
  void SetRates(const RateControlParameters& parameters) override {
    if (too_small_) {
      return;
    }
    RateControlParameters raised = parameters;
    const size_t top = layers_ > 0 ? layers_ - 1 : 0;
    const int64_t given = parameters.bitrate.GetSpatialLayerSum(top);
    const int64_t spare =
        std::min(parameters.bandwidth_allocation.bps(), most_) -
        parameters.bitrate.get_sum_bps();
    if (top > 0 && given > 0 && spare > 0) {
      const double times = 1.0 + static_cast<double>(spare) / given;
      for (size_t part = 0; part < webrtc::kMaxTemporalStreams; ++part) {
        if (parameters.bitrate.HasBitrate(top, part)) {
          raised.bitrate.SetBitrate(
              top, part,
              static_cast<uint32_t>(parameters.bitrate.GetBitrate(top, part) *
                                    times));
        }
      }
    }
    LibvpxVp9Encoder::SetRates(raised);
  }

 private:
  size_t layers_ = 1;
  int64_t most_ = 0;
  int least_pixels_ = 0;
  bool too_small_ = false;
};

}  // namespace

std::unique_ptr<webrtc::VideoEncoder> CreateLayeredVp9Encoder(
    const webrtc::Environment& env) {
  return std::make_unique<LayeredVp9Encoder>(env);
}

}  // namespace livekit_ffi
