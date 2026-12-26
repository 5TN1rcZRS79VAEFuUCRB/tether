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
#include "modules/audio_coding/neteq/buffer_level_filter.h"
#include "modules/audio_coding/neteq/decision_logic.h"
#include "modules/audio_coding/neteq/neteq_impl.h"
#include "modules/audio_coding/neteq/packet_arrival_history.h"
#include "modules/audio_coding/neteq/reorder_optimizer.h"

namespace livekit_ffi {
namespace {

constexpr int kStepMs = 20;
constexpr int kLongestMs = 2000;
// Until something is known, as in WebRTC.
constexpr int kStartMs = 80;
constexpr size_t kStartPackets = 25;

// Twenty seconds in tenths: what the network is like again and again.
constexpr int kSlotMs = 100;
constexpr int kSlots = 200;
// The last half second: what it's like now.
constexpr int kNowSlots = 5;
// What's missing within half a second is heard as one gap, but no longer than
// for five seconds.
constexpr int kApartSlots = 5;
constexpr int kOneGapSlots = 50;
// A gap in the voice is as bad as this much more delay for twenty seconds, and
// each five milliseconds that are missing as one more.
constexpr int kGapCostMs = 100;
constexpr int kMissingCostOne = 5;
// A voice that's this much later than it has to be hurries.
constexpr int kHurryMs = 150;
// So much of what it's behind a voice makes up for in each tenth of a second,
// and so much when it hurries.
constexpr int kCatchUpMs = 8;
constexpr int kHurryingMs = 40;
// After a gap it's played again as soon as it's this much later than it has to
// be, if not before.
constexpr int kNoLaterMs = 500;

// As in WebRTC: how far back the network's fastest packet is looked for, and
// how exactly a voice's delay can be set.
constexpr int kFastestWithinMs = 2000;
constexpr int kExactMs = 20;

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
      packets_++;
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
        packets_ < kStartPackets
                     ? kStartMs
                     : std::max(Enough(kSlots - 1), again_ms_);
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
  // The latest packet of a tenth of a second, the oldest one being 0.
  int Latest(int slot) const { return latest_[(slot_ + 1 + slot) % kSlots]; }

  // In time for all but one of the five tenths of a second up to this one.
  // Everything that was stuck arrives in the same moment when the network goes
  // on, and it's over then.
  int Enough(int slot) const {
    int latest = 0;
    int second = 0;
    for (int i = std::max(slot - kNowSlots + 1, 0); i <= slot; i++) {
      second = std::max(second, std::min(latest, Latest(i)));
      latest = std::max(latest, Latest(i));
    }
    return (second / kStepMs + 1) * kStepMs;
  }

  // The delay at which waiting longer costs more than the gaps it'd avoid.
  int WorthHolding() {
    int latest = 0;
    for (int i = 0; i < kSlots; i++) {
      latest = std::max(latest, Latest(i));
      enough_[i] = Enough(i);
    }
    int best = 0;
    int best_cost = INT32_MAX;
    for (int held = kStepMs; held < best_cost; held += kStepMs) {
      int cost = Cost(held);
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

  // What the last twenty seconds would've been like with it: how late the
  // voice would've been, and what was missing. When packets come later and
  // later the voice does, too. When that's over nothing's missing, and the
  // voice makes up for it.
  int Cost(int held) const {
    int cost = 0;
    int sum = 0;
    int delay = held;
    int first = -kSlots;
    int last = -kSlots;
    for (int i = 0; i < kSlots; i++) {
      int enough = i > 0 ? std::max(held, enough_[i - 1]) : held;
      delay = std::max(
          delay - (delay - enough >= kHurryMs ? kHurryingMs : kCatchUpMs),
          enough);
      int latest = Latest(i);
      if (latest >= delay) {
        if (i - last > kApartSlots || i - first >= kOneGapSlots) {
          cost += kGapCostMs;
          first = i;
        }
        last = i;
        cost += (latest + kStepMs - delay) / kMissingCostOne;
        delay = latest + kStepMs;
      }
      sum += delay;
    }
    return cost + sum / kSlots;
  }

  const webrtc::TickTimer* ticks_;
  size_t packets_ = 0;
  // The latest packet of each slot.
  std::array<int, kSlots> latest_{};
  uint64_t slot_ = 0;
  // What was enough up to each of them, from the oldest on.
  std::array<int, kSlots> enough_{};
  int again_ms_ = 0;
  // Packets that were asked for again are late for another reason, which
  // WebRTC's own calculation is good at.
  webrtc::ReorderOptimizer resent_;
  int target_ms_ = kStartMs;
};

// WebRTC leaves a voice as late as it is while it's no later than the latest
// packet of the last two seconds would need. What was only late once doesn't
// count here.
class Arrivals : public webrtc::PacketArrivalHistory {
 public:
  Arrivals(const webrtc::TickTimer* ticks, const VoiceDelay* delay)
      : PacketArrivalHistory(ticks, kFastestWithinMs), delay_(delay) {}

  int GetMaxDelayMs() const override {
    return std::min(PacketArrivalHistory::GetMaxDelayMs(),
                    delay_->TargetDelayMs());
  }

 private:
  const VoiceDelay* delay_;
};

// WebRTC only makes a voice hurry when it's four times as late as it has to
// be. Below that it takes ten seconds for each second it has to catch up, and
// for so long people talked over each other.
class CatchingUp : public webrtc::DecisionLogic {
 public:
  static std::unique_ptr<CatchingUp> Create(
      const webrtc::NetEqController::Config& config) {
    auto delay = std::make_unique<VoiceDelay>(config.tick_timer);
    auto arrivals = std::make_unique<Arrivals>(config.tick_timer, delay.get());
    const Arrivals* seen = arrivals.get();
    return std::make_unique<CatchingUp>(config, std::move(delay),
                                        std::move(arrivals), seen);
  }

  CatchingUp(const webrtc::NetEqController::Config& config,
             std::unique_ptr<VoiceDelay> delay,
             std::unique_ptr<Arrivals> arrivals,
             const Arrivals* seen)
      : DecisionLogic(config, std::move(delay),
                      std::make_unique<webrtc::BufferLevelFilter>(),
                      std::move(arrivals)),
        arrivals_(seen),
        may_stretch_(config.allow_time_stretching) {}

  webrtc::NetEq::Operation GetDecision(const NetEqStatus& status,
                                       bool* reset_decoder) override {
    webrtc::NetEq::Operation next =
        DecisionLogic::GetDecision(status, reset_decoder);
    if (status.play_dtmf || !status.next_packet || status.next_packet->is_cng ||
        status.next_packet->timestamp != status.target_timestamp) {
      return next;
    }
    int late_ms = arrivals_->GetDelayMs(
        status.target_timestamp -
        static_cast<uint32_t>(status.sync_buffer_samples));
    if (status.last_mode == webrtc::NetEq::Mode::kExpand) {
      // WebRTC makes a longer gap last until half of the delay has come in, so
      // that there isn't another one at once. When the delay was two seconds,
      // that was one more second of silence.
      return next == webrtc::NetEq::Operation::kExpand &&
                     late_ms >= TargetLevelMs() + kNoLaterMs
                 ? webrtc::NetEq::Operation::kNormal
                 : next;
    }
    int enough_ms = TargetLevelMs() + arrivals_->GetMaxDelayMs() + kExactMs;
    if (may_stretch_ && late_ms >= enough_ms + kHurryMs &&
        (next == webrtc::NetEq::Operation::kNormal ||
         next == webrtc::NetEq::Operation::kAccelerate)) {
      return webrtc::NetEq::Operation::kFastAccelerate;
    }
    return next;
  }

 private:
  // It belongs to DecisionLogic.
  const Arrivals* arrivals_;
  bool may_stretch_;
};

class VoiceDelayControllerFactory : public webrtc::NetEqControllerFactory {
 public:
  std::unique_ptr<webrtc::NetEqController> Create(
      const webrtc::Environment&,
      const webrtc::NetEqController::Config& config) const override {
    return CatchingUp::Create(config);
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
    // Without it a voice that should hurry doesn't.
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
