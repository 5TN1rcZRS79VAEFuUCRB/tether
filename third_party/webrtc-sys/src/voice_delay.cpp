/*
 * Tether: see voice_delay.h.
 *
 * Licensed under the Apache License, Version 2.0, like the rest of it.
 */

#include "livekit/voice_delay.h"

#include <algorithm>
#include <array>
#include <cstdint>
#include <memory>
#include <utility>

#include "api/audio_codecs/audio_decoder_factory.h"
#include "api/environment/environment.h"
#include "api/neteq/delay_manager_interface.h"
#include "api/neteq/neteq.h"
#include "api/neteq/neteq_controller.h"
#include "api/neteq/neteq_controller_factory.h"
#include "api/neteq/tick_timer.h"
#include "api/scoped_refptr.h"
#include "modules/audio_coding/neteq/decision_logic.h"
#include "modules/audio_coding/neteq/neteq_impl.h"
#include "modules/audio_coding/neteq/reorder_optimizer.h"

namespace livekit_ffi {
namespace {

constexpr int kStepMs = 20;
constexpr int kLongestMs = 2000;
// Until something is known, as in WebRTC.
constexpr int kStartMs = 80;
constexpr size_t kStartPackets = 25;

// Two seconds of packets: what the network is like now.
constexpr size_t kRecentPackets = 100;

// Twenty seconds in tenths: what it's like again and again.
constexpr int kSlotMs = 100;
constexpr int kSlots = 200;
// Late moments closer together than this are heard as one, but no longer than
// two seconds each.
constexpr int kApartSlots = 5;
constexpr int kEventSlots = 20;
// A gap in the voice is as bad as this much more delay for twenty seconds.
constexpr int kEventCostMs = 250;

// WebRTC's own takes the latest moments of the last minute or so, and forgets
// them so slowly that after a single hiccup, like the one when somebody starts
// to share a screen over a slow upload, everybody heard them a second late for
// half a minute.
class VoiceDelay : public webrtc::DelayManagerInterface {
 public:
  explicit VoiceDelay(const webrtc::TickTimer* ticks)
      : ticks_(ticks), resent_((1 << 15) * 0.9993, 20, 2) {
    Reset();
  }

  void Update(int delay_ms,
              bool reordered,
              webrtc::NetEqController::PacketArrivedInfo) override {
    delay_ms = std::clamp(delay_ms, 0, kLongestMs - 1);
    if (!reordered) {
      recent_[packets_++ % kRecentPackets] = delay_ms;
      uint64_t slot = ticks_->ticks() * ticks_->ms_per_tick() / kSlotMs;
      if (slot != slot_) {
        for (uint64_t s = std::max(slot_ + 1,
                                   slot - std::min<uint64_t>(slot, kSlots - 1));
             s <= slot; s++) {
          latest_[s % kSlots] = 0;
        }
        slot_ = slot;
        again_ms_ = WorthHolding();
      }
      int& latest = latest_[slot % kSlots];
      if (delay_ms > latest) {
        latest = delay_ms;
      }
    }
    target_ms_ =
        packets_ < kStartPackets ? kStartMs : std::max(Now(), again_ms_);
    resent_.Update(delay_ms, reordered, target_ms_);
    target_ms_ = std::max(target_ms_, resent_.GetOptimalDelayMs().value_or(0));
  }

  void Reset() override {
    packets_ = 0;
    slot_ = 0;
    latest_.fill(0);
    again_ms_ = 0;
    target_ms_ = kStartMs;
    resent_.Reset();
  }

  int TargetDelayMs() const override { return target_ms_; }

 private:
  // In time for all but one in twenty of the last packets.
  int Now() const {
    size_t count = std::min(packets_, kRecentPackets);
    std::array<int, kRecentPackets> sorted = recent_;
    auto at = sorted.begin() + (count - 1) * 95 / 100;
    std::nth_element(sorted.begin(), at, sorted.begin() + count);
    return (*at / kStepMs + 1) * kStepMs;
  }

  // The delay at which waiting longer costs more than the gaps it'd avoid.
  int WorthHolding() const {
    int best = 0;
    int best_cost = INT32_MAX;
    int latest = *std::max_element(latest_.begin(), latest_.end());
    for (int held = kStepMs; held < best_cost; held += kStepMs) {
      int cost = held + kEventCostMs * Gaps(held);
      if (cost < best_cost) {
        best_cost = cost;
        best = held;
      }
      if (held > latest) {
        break;
      }
    }
    return best;
  }

  int Gaps(int held) const {
    int gaps = 0;
    int first = -1;
    int last = -1;
    for (int i = 0; i < kSlots; i++) {
      // From the oldest on.
      if (latest_[(slot_ + 1 + i) % kSlots] < held) {
        continue;
      }
      if (first >= 0 && i - last > kApartSlots) {
        gaps += (last - first) / kEventSlots + 1;
        first = -1;
      }
      if (first < 0) {
        first = i;
      }
      last = i;
    }
    return first < 0 ? gaps : gaps + (last - first) / kEventSlots + 1;
  }

  const webrtc::TickTimer* ticks_;
  std::array<int, kRecentPackets> recent_{};
  size_t packets_ = 0;
  // The latest packet of each slot.
  std::array<int, kSlots> latest_{};
  uint64_t slot_ = 0;
  int again_ms_ = 0;
  // Packets that were asked for again are late for another reason, which
  // WebRTC's own calculation is good at.
  webrtc::ReorderOptimizer resent_;
  int target_ms_ = kStartMs;
};

class VoiceDelayControllerFactory : public webrtc::NetEqControllerFactory {
 public:
  std::unique_ptr<webrtc::NetEqController> Create(
      const webrtc::Environment& env,
      const webrtc::NetEqController::Config& config) const override {
    return std::make_unique<webrtc::DecisionLogic>(
        env, config, std::make_unique<VoiceDelay>(config.tick_timer));
  }
};

class VoiceDelayNetEqFactory : public webrtc::NetEqFactory {
 public:
  std::unique_ptr<webrtc::NetEq> Create(
      const webrtc::Environment& env,
      const webrtc::NetEq::Config& config,
      webrtc::scoped_refptr<webrtc::AudioDecoderFactory> decoders)
      const override {
    webrtc::NetEq::Config faster = config;
    // When the voice is far behind, it catches up at once.
    faster.enable_fast_accelerate = true;
    return std::make_unique<webrtc::NetEqImpl>(
        faster,
        webrtc::NetEqImpl::Dependencies(env, faster, std::move(decoders),
                                        VoiceDelayControllerFactory()));
  }
};

}  // namespace

std::unique_ptr<webrtc::NetEqFactory> create_voice_delay_neteq_factory() {
  return std::make_unique<VoiceDelayNetEqFactory>();
}

}  // namespace livekit_ffi
