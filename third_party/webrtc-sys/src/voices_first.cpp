/*
 * Tether: see voices_first.h.
 *
 * Licensed under the Apache License, Version 2.0, like the rest of it.
 */

#include "livekit/voices_first.h"

#include <algorithm>
#include <atomic>
#include <cmath>
#include <cstdint>
#include <deque>
#include <memory>
#include <optional>
#include <utility>

#include "api/transport/goog_cc_factory.h"
#include "api/transport/network_types.h"
#include "api/units/data_rate.h"
#include "api/units/data_size.h"
#include "api/units/time_delta.h"
#include "api/units/timestamp.h"
#include "rtc_base/logging.h"

namespace livekit_ffi {
namespace {

using webrtc::DataRate;
using webrtc::DataSize;
using webrtc::NetworkControlUpdate;
using webrtc::TimeDelta;
using webrtc::Timestamp;

// Video is sent bit by bit, at most this much at once. WebRTC would send 40 ms
// of it, and a voice waits behind all that where the way gets narrow. Next to
// someone else's queue that makes no difference, but video would get less.
constexpr TimeDelta kAtOnce = TimeDelta::Millis(5);

// A packet that took this much longer than usual has been in a queue. When
// all of them have for a while, there's more video than the connection
// carries. An unsteady Wi-Fi makes only some of them late.
constexpr TimeDelta kQueued = TimeDelta::Millis(20);
constexpr TimeDelta kForAWhile = TimeDelta::Millis(100);

// Video gets a bit less than what the connection carries then, and more again
// bit by bit: so much a second. Until the queue is gone, it's slower still.
constexpr double kBitLess = 0.9;
constexpr double kMoreEachSecond = 0.03;
constexpr double kUntilGone = 0.8;
// How much faster than it's made video is sent. When more is made all the
// same, what's left over is to go out within this time. A picture takes a
// moment as well, that's nothing left over.
constexpr double kFaster = 1.1;
constexpr TimeDelta kPicture = TimeDelta::Millis(50);
constexpr TimeDelta kLeftOverIn = TimeDelta::Millis(500);
constexpr double kAtLeast = 0.5;
// Changes smaller than this aren't worth telling WebRTC.
constexpr double kWorthTelling = 0.03;
// If WebRTC wants so much more at once, it has tried how much there is.
constexpr double kFoundMore = 1.2;

// A queue that's still there after this isn't ours. Someone else is sending
// something big, and less video wouldn't help. WebRTC gets on with that best,
// for twice as long each time that's found out.
constexpr TimeDelta kGoneAfter = TimeDelta::Seconds(1);
constexpr TimeDelta kLeftAloneFor = TimeDelta::Seconds(20);
constexpr TimeDelta kLeftAloneAtMost = TimeDelta::Seconds(160);

// What's on its way already is too much when a voice has to wait this long
// behind it. Then no more video follows until next to nothing is left of it.
constexpr TimeDelta kTooLong = TimeDelta::Millis(100);
constexpr TimeDelta kShort = TimeDelta::Millis(20);
// Without word for this long, nothing arrives any more. So there's no queue, or
// it was full, and the rest of what's under way got lost.
constexpr TimeDelta kNoWord = TimeDelta::Millis(200);

// How fast a queue moves is told by what arrived lately, and since the last
// pause: a Wi-Fi that stutters sends all that waited at once.
constexpr TimeDelta kLately = TimeDelta::Millis(300);
constexpr TimeDelta kPause = TimeDelta::Millis(40);
// A few packets are enough to tell when it grows this fast, for each second
// that passes. More than twice as much is sent then as the connection carries.
constexpr double kGrowsFast = 0.5;
constexpr TimeDelta kLongEnough = TimeDelta::Millis(40);
constexpr TimeDelta kEnough = TimeDelta::Millis(20);
constexpr size_t kEnoughPackets = 3;

// The least time a packet needs is that of the last ten to twenty seconds.
constexpr TimeDelta kUsually = TimeDelta::Seconds(10);

// More than are ever under way while there's word of any.
constexpr size_t kMostUnderWay = 20'000;

// On a bad connection video waits again and again. The log has one line about
// all that happened in this time.
constexpr TimeDelta kLogEvery = TimeDelta::Seconds(10);

// When more video is sent, in microseconds, or 0. There's one call at a time,
// and only one of its connections has video to send.
std::atomic<int64_t> waits_until_us{0};
// The part of its bits the next picture should have.
std::atomic<double> next_part{1};

// The queue in front of the narrowest part of the way, going by when packets
// arrived.
class Queue {
 public:
  void Sent(const webrtc::SentPacket& packet) {
    under_way_.push_back({packet.sequence_number, packet.size});
    under_way_size_ += packet.size;
    if (under_way_.size() > kMostUnderWay) {
      Forget(under_way_, under_way_size_);
    }
  }

  void Arrived(const webrtc::TransportPacketsFeedback& feedback) {
    for (const auto& packet : feedback.packet_feedbacks) {
      while (!under_way_.empty() &&
             under_way_.front().number <= packet.sent_packet.sequence_number) {
        Forget(under_way_, under_way_size_);
      }
    }
    auto packets = feedback.SortedByReceiveTime();
    for (const auto& packet : packets) {
      TimeDelta delay = packet.receive_time - packet.sent_packet.send_time;
      Usual(feedback.feedback_time, delay);
      waited_ = delay - std::min(least_before_, least_);
      if (waited_ < kQueued ||
          (!queued_.empty() &&
           packet.receive_time - queued_.back().at > kPause)) {
        queued_.clear();
        queued_size_ = DataSize::Zero();
      }
      if (waited_ < kQueued) {
        continue;
      }
      queued_.push_back({packet.receive_time, packet.sent_packet.size, waited_});
      queued_size_ += packet.sent_packet.size;
      while (packet.receive_time - queued_.front().at > kLately) {
        Forget(queued_, queued_size_);
      }
    }
    if (!packets.empty()) {
      last_sent_ = packets.back().sent_packet.send_time;
      since_last_ = feedback.feedback_time - last_sent_;
    }
  }

  // Whether the last packet that arrived was in it, for how long, and when
  // that one was sent.
  bool there() const { return !queued_.empty(); }
  TimeDelta waited() const { return waited_; }
  Timestamp last_sent() const { return last_sent_; }

  // For how long there's been one already.
  TimeDelta there_for() const {
    return queued_.empty() ? TimeDelta::Zero()
                           : queued_.back().at - queued_.front().at;
  }

  // How fast it moves. That's what the connection carries.
  DataRate rate() const {
    return (queued_size_ - queued_.front().size) / there_for();
  }

  // How long what's sent now is going to wait in it, if that can be told.
  std::optional<TimeDelta> wait() const {
    if (queued_.empty()) {
      return waited_;
    }
    bool grows_fast =
        waited_ > kLongEnough &&
        waited_ - queued_.front().waited > kGrowsFast * there_for();
    if (queued_.size() < kEnoughPackets ||
        there_for() < (grows_fast ? kEnough : kForAWhile)) {
      return std::nullopt;
    }
    // The last one that's under way arrives this long after the last one that
    // has, and some of that time is over.
    return waited_ + under_way_size_ / rate() - since_last_;
  }

 private:
  struct UnderWay {
    int64_t number;
    DataSize size;
  };
  struct Arrival {
    Timestamp at;
    DataSize size;
    TimeDelta waited;
  };

  void Usual(Timestamp now, TimeDelta delay) {
    if (now - since_ > kUsually) {
      // After a pause that's long ago, and the clocks may have moved apart.
      least_before_ =
          now - since_ > 2 * kUsually ? TimeDelta::PlusInfinity() : least_;
      least_ = delay;
      since_ = now;
    }
    least_ = std::min(least_, delay);
  }

  template <typename Packet>
  static void Forget(std::deque<Packet>& packets, DataSize& size) {
    size -= packets.front().size;
    packets.pop_front();
  }

  std::deque<UnderWay> under_way_;
  DataSize under_way_size_ = DataSize::Zero();
  // Those that have been in the queue, since it's there.
  std::deque<Arrival> queued_;
  DataSize queued_size_ = DataSize::Zero();
  TimeDelta waited_ = TimeDelta::Zero();
  Timestamp last_sent_ = Timestamp::MinusInfinity();
  TimeDelta since_last_ = TimeDelta::Zero();
  // Both clocks are in there, so it may be anything.
  TimeDelta least_ = TimeDelta::PlusInfinity();
  TimeDelta least_before_ = TimeDelta::PlusInfinity();
  Timestamp since_ = Timestamp::MinusInfinity();
};

// Voices aren't held back by WebRTC's pacer, but video that's gone out before
// them is in their way. WebRTC only sees queues that grow, and lets others be.
// When a connection suddenly carries only a fraction, it takes half a second
// to ask for less. All that was sent until then sits in the router, which can
// be for seconds, and nobody hears a word.
class VoicesFirst final : public webrtc::NetworkControllerInterface {
 public:
  explicit VoicesFirst(std::unique_ptr<webrtc::NetworkControllerInterface> rates)
      : rates_(std::move(rates)) {}
  ~VoicesFirst() override {
    if (told_) {
      waits_until_us = 0;
    }
    if (part_ != 1) {
      next_part = 1;
    }
  }

  NetworkControlUpdate OnSentPacket(webrtc::SentPacket packet) override {
    queue_.Sent(packet);
    return With(rates_->OnSentPacket(packet));
  }

  NetworkControlUpdate OnTransportPacketsFeedback(
      webrtc::TransportPacketsFeedback feedback) override {
    word_ = feedback.feedback_time;
    queue_.Arrived(feedback);
    Look(word_);
    return With(rates_->OnTransportPacketsFeedback(std::move(feedback)));
  }

  NetworkControlUpdate OnProcessInterval(
      webrtc::ProcessInterval interval) override {
    Timestamp now = interval.at_time;
    if (waits_until_ && (now >= *waits_until_ || now - word_ > kNoWord)) {
      GoOn(now);
    }
    if (looked_.IsFinite() && limit_.IsFinite()) {
      limit_ = limit_ * (1 + kMoreEachSecond * (now - looked_).seconds<double>());
    }
    looked_ = now;
    left_over_ = interval.pacer_queue.value_or(DataSize::Zero());
    // WebRTC would count that as sent.
    interval.pacer_queue.reset();
    return With(rates_->OnProcessInterval(interval));
  }

  NetworkControlUpdate OnNetworkRouteChange(
      webrtc::NetworkRouteChange change) override {
    queue_ = Queue();
    left_alone_ = false;
    left_alone_until_ = Timestamp::MinusInfinity();
    left_alone_for_ = kLeftAloneFor;
    Forget();
    return With(rates_->OnNetworkRouteChange(std::move(change)));
  }

  NetworkControlUpdate OnNetworkAvailability(
      webrtc::NetworkAvailability availability) override {
    return With(rates_->OnNetworkAvailability(availability));
  }
  NetworkControlUpdate OnRemoteBitrateReport(
      webrtc::RemoteBitrateReport report) override {
    return With(rates_->OnRemoteBitrateReport(report));
  }
  NetworkControlUpdate OnRoundTripTimeUpdate(
      webrtc::RoundTripTimeUpdate update) override {
    return With(rates_->OnRoundTripTimeUpdate(update));
  }
  NetworkControlUpdate OnReceivedPacket(
      webrtc::ReceivedPacket packet) override {
    return With(rates_->OnReceivedPacket(packet));
  }
  NetworkControlUpdate OnStreamsConfig(webrtc::StreamsConfig config) override {
    return With(rates_->OnStreamsConfig(std::move(config)));
  }
  NetworkControlUpdate OnTargetRateConstraints(
      webrtc::TargetRateConstraints constraints) override {
    return With(rates_->OnTargetRateConstraints(std::move(constraints)));
  }
  NetworkControlUpdate OnTransportLossReport(
      webrtc::TransportLossReport report) override {
    return With(rates_->OnTransportLossReport(report));
  }
  NetworkControlUpdate OnNetworkStateEstimate(
      webrtc::NetworkStateEstimate estimate) override {
    return With(rates_->OnNetworkStateEstimate(estimate));
  }
  bool SupportsEcnAdaptation() const override {
    return rates_->SupportsEcnAdaptation();
  }

 private:
  // Whether there's a queue, and what to do about it.
  void Look(Timestamp now) {
    left_alone_ = now < left_alone_until_;
    if (left_alone_) {
      return;
    }
    if (went_on_ && queue_.last_sent() > *went_on_) {
      went_on_.reset();
      // Nothing of ours was in front of that one.
      if (queue_.waited() > waited_for_ / 2) {
        LeaveAlone(now);
        return;
      }
    }
    std::optional<TimeDelta> wait = queue_.wait();
    if (!queue_.there()) {
      if (gone_by_) {
        gone_by_.reset();
        left_alone_for_ = kLeftAloneFor;
      }
    } else if (gone_by_ && now > *gone_by_) {
      LeaveAlone(now);
      return;
    } else if (!gone_by_ && wait && queue_.there_for() >= kForAWhile) {
      gone_by_ = now + *wait + kGoneAfter;
      limit_ = std::min(limit_, kBitLess * queue_.rate());
    }
    if (wait && *wait > (waits_until_ ? kShort : kTooLong)) {
      if (!waits_until_) {
        waited_for_ = *wait;
        ++waits_;
        if (now - logged_ > kLogEvery) {
          RTC_LOG(LS_WARNING) << "Video waits for " << wait->ms()
                              << " ms, the connection carries "
                              << queue_.rate().kbps() << " kbit/s ("
                              << waits_ << " times since the last line)";
          logged_ = now;
          waits_ = 0;
        }
      }
      sure_ = queue_.there_for() >= kForAWhile;
      waits_until_ = now + (sure_ ? *wait : std::min(*wait, kNoWord));
    } else if (waits_until_ && (wait || !sure_)) {
      GoOn(now);
    }
  }

  void GoOn(Timestamp now) {
    waits_until_.reset();
    if (sure_) {
      went_on_ = now;
    }
  }

  void LeaveAlone(Timestamp now) {
    left_alone_ = true;
    left_alone_until_ = now + left_alone_for_;
    left_alone_for_ = std::min(2 * left_alone_for_, kLeftAloneAtMost);
    Forget();
  }

  void Forget() {
    limit_ = DataRate::PlusInfinity();
    gone_by_.reset();
    waits_until_.reset();
    went_on_.reset();
  }

  NetworkControlUpdate With(NetworkControlUpdate update) {
    // The pacer sends voices alone while more is under way than the congestion
    // window. That field is free: with MinBitrate in WebRTC-CongestionWindow,
    // WebRTC's own window only makes the encoder send less.
    bool waits = waits_until_.has_value();
    if (waits) {
      waits_until_us = waits_until_->us();
      // To find out how much there is, more would be sent.
      update.probe_cluster_configs.clear();
    } else if (told_) {
      waits_until_us = 0;
    }
    update.congestion_window.reset();
    if (waits != told_) {
      update.congestion_window =
          waits ? DataSize::Zero() : DataSize::PlusInfinity();
      told_ = waits;
    }

    if (update.target_rate) {
      DataRate wants = update.target_rate->target_rate;
      if (wants_ && wants > kFoundMore * wants_->target_rate) {
        limit_ = std::max(limit_, wants);
      }
      if (limit_ > 2 * wants) {
        limit_ = DataRate::PlusInfinity();
      }
      wants_ = update.target_rate;
    }
    if (update.pacer_config) {
      paces_ = update.pacer_config;
    }
    if (paces_) {
      DataRate pace = paces_->data_rate();
      if (limit_.IsFinite()) {
        pace = std::min(pace, limit_ * (gone_by_ ? kUntilGone : kFaster));
      }
      TimeDelta at_once = left_alone_ ? paces_->time_window : kAtOnce;
      if (update.pacer_config || pace != pace_ || at_once != at_once_) {
        update.pacer_config = webrtc::PacerConfig::Create(
            paces_->at_time, pace, paces_->pad_rate(), at_once);
        pace_ = pace;
        at_once_ = at_once;
      }
    }
    if (wants_) {
      DataRate gets = std::min(wants_->target_rate, limit_);
      if (update.target_rate ||
          std::abs(gets / gets_ - 1) > kWorthTelling) {
        update.target_rate = wants_;
        update.target_rate->target_rate = gets;
        gets_ = gets;
      }
    }
    double part = 1;
    if (pace_ > DataRate::Zero() && left_over_ / pace_ > kPicture) {
      part = std::max(kAtLeast,
                      1 - (left_over_ / pace_ - kPicture) / kLeftOverIn);
    }
    if (part != part_) {
      part_ = part;
      next_part = part;
    }
    return update;
  }

  std::unique_ptr<webrtc::NetworkControllerInterface> rates_;
  Queue queue_;
  // By when the queue should be gone, if it's ours, and until when it's not
  // looked at because it wasn't.
  std::optional<Timestamp> gone_by_;
  bool left_alone_ = false;
  Timestamp left_alone_until_ = Timestamp::MinusInfinity();
  TimeDelta left_alone_for_ = kLeftAloneFor;
  // How much video there may be.
  DataRate limit_ = DataRate::PlusInfinity();
  Timestamp looked_ = Timestamp::MinusInfinity();
  // Until when no video is sent, whether that's for sure, for how long it was to
  // be at first, and when the last wait was over.
  std::optional<Timestamp> waits_until_;
  Timestamp word_ = Timestamp::MinusInfinity();
  bool sure_ = false;
  bool told_ = false;
  TimeDelta waited_for_ = TimeDelta::Zero();
  std::optional<Timestamp> went_on_;
  int waits_ = 0;
  Timestamp logged_ = Timestamp::MinusInfinity();
  // What WebRTC wants, and what was told instead.
  std::optional<webrtc::TargetTransferRate> wants_;
  std::optional<webrtc::PacerConfig> paces_;
  DataRate gets_ = DataRate::Zero();
  DataRate pace_ = DataRate::Zero();
  TimeDelta at_once_ = TimeDelta::Zero();
  // What's been made and not sent yet, and what the next picture gets for that.
  DataSize left_over_ = DataSize::Zero();
  double part_ = 1;
};

class VoicesFirstFactory final
    : public webrtc::NetworkControllerFactoryInterface {
 public:
  std::unique_ptr<webrtc::NetworkControllerInterface> Create(
      webrtc::NetworkControllerConfig config) override {
    return std::make_unique<VoicesFirst>(rates_.Create(std::move(config)));
  }
  TimeDelta GetProcessInterval() const override {
    return rates_.GetProcessInterval();
  }

 private:
  webrtc::GoogCcNetworkControllerFactory rates_;
};

}  // namespace

std::unique_ptr<webrtc::NetworkControllerFactoryInterface>
create_voices_first_factory() {
  return std::make_unique<VoicesFirstFactory>();
}

TimeDelta video_waits(Timestamp now) {
  return std::max(Timestamp::Micros(waits_until_us.load()) - now, TimeDelta::Zero());
}

double video_part() {
  return next_part;
}

}  // namespace livekit_ffi
