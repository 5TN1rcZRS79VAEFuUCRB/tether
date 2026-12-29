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
#include <vector>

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
// all of them have for a while, more is sent than the connection carries. An
// unsteady Wi-Fi makes only some of them late.
constexpr TimeDelta kQueued = TimeDelta::Millis(20);
constexpr TimeDelta kForAWhile = TimeDelta::Millis(100);

// Voices take a part of what the connection carries, counted this often. Video
// gets a bit less than the rest, but always something. Until the queue is gone,
// it's slower still.
constexpr TimeDelta kCounted = TimeDelta::Millis(500);
constexpr double kBitLess = 0.9;
constexpr DataRate kNoLess = DataRate::KilobitsPerSec(15);
constexpr double kUntilGone = 0.8;
// At least this part of the connection is there to get rid of a queue.
constexpr double kLeftAtLeast = 0.1;
// With no queue there, the connection may carry more by now: that much more
// each second, and twice as much again every few seconds. There's never more
// video than this, so then it doesn't matter any more.
constexpr double kMoreEachSecond = 0.03;
constexpr double kMoreAtMost = 0.25;
constexpr TimeDelta kMoreAfter = TimeDelta::Seconds(5);
constexpr DataRate kPlenty = DataRate::KilobitsPerSec(20'000);
// How much faster than it's made video is sent. When more is made all the
// same, what's left over is to go out within this time. A picture takes a
// moment as well, that's nothing left over.
constexpr double kFaster = 1.1;
constexpr TimeDelta kPicture = TimeDelta::Millis(50);
constexpr TimeDelta kLeftOverIn = TimeDelta::Millis(500);
constexpr double kAtLeast = 0.5;
// Changes smaller than this aren't worth telling WebRTC.
constexpr double kWorthTelling = 0.03;

// It's measured anew what the connection carries when that's got much less, or
// when the queue is still there this long after it should be gone. If that's been
// done so many times, the queue still isn't gone, and much less comes out of it
// than at first, it isn't ours: someone else is sending something big. Next to
// them we get a share of what we send, so less video wouldn't help. The same goes
// if so little video is sent by then that there's nothing to measure for so long.
// WebRTC gets on with that best, for twice as long each time that's found out.
constexpr double kMuchLess = 0.8;
constexpr TimeDelta kGoneAfter = TimeDelta::Seconds(1);
constexpr int kTimes = 2;
constexpr TimeDelta kUnmeasured = TimeDelta::Seconds(2);
constexpr TimeDelta kLeftAloneFor = TimeDelta::Seconds(20);
constexpr TimeDelta kLeftAloneAtMost = TimeDelta::Seconds(160);

// Unless everything takes just as much longer all the time. Then there's no queue
// at all, but the way itself is longer by now, as when a phone gets from one mast
// to the next. That's rare, so when it seems to happen again soon, it's someone
// else after all.
constexpr TimeDelta kHardly = TimeDelta::Millis(15);
constexpr TimeDelta kRare = TimeDelta::Seconds(60);

// What's on its way already is too much when a voice has to wait this long
// behind it. Then no more video follows until next to nothing is left of it.
constexpr TimeDelta kTooLong = TimeDelta::Millis(100);
constexpr TimeDelta kShort = TimeDelta::Millis(20);
// But not for longer than this. What has been measured may be wrong, and only
// what's sent can tell.
constexpr TimeDelta kAtMost = TimeDelta::Seconds(6);

// LiveKit's server gives word of what arrived when that's this many packets of
// video, and at most this often. If there's none although there should have been,
// hardly anything gets through: a call begins on a slow connection, or it has
// suddenly become one. Then no more video follows either. As the word may never
// come, a bit is sent after a while all the same.
constexpr size_t kForAWord = 21;
constexpr TimeDelta kWordEvery = TimeDelta::Millis(100);
constexpr TimeDelta kOverdue = TimeDelta::Millis(100);
constexpr TimeDelta kTryAfter = TimeDelta::Seconds(1);

// How fast a queue moves is told by what arrived lately, and since the last
// pause: a Wi-Fi that stutters sends all that waited at once. A big packet on
// a slow connection is no pause.
constexpr TimeDelta kLately = TimeDelta::Millis(300);
constexpr size_t kEnoughPackets = 3;
constexpr TimeDelta kPause = TimeDelta::Millis(40);
constexpr DataRate kSlow = DataRate::KilobitsPerSec(200);

// The least time a packet needs is that of the last ten to twenty seconds.
constexpr TimeDelta kUsually = TimeDelta::Seconds(10);
constexpr TimeDelta kStood = TimeDelta::Millis(300);

// More than are ever under way while there's word of any.
constexpr size_t kMostUnderWay = 20'000;

// On a bad connection video waits again and again. The log has one line about
// all that happened in this time.
constexpr TimeDelta kLogEvery = TimeDelta::Seconds(10);

// What's around an encrypted voice in each packet, more or less.
constexpr size_t kAround = 70;

// When more video is sent, in microseconds, or 0. There's one call at a time,
// and only one of its connections has video to send.
std::atomic<int64_t> waits_until_us{0};
// The part of its bits the next picture should have.
std::atomic<double> next_part{1};
// How many bytes of voices have gone out so far. WebRTC doesn't say.
std::atomic<int64_t> voices_out{0};

DataSize VoicesOut() {
  return DataSize::Bytes(voices_out.load());
}

// The queue in front of the narrowest part of the way. All that goes into it is
// known, if it's ours, and packets that arrive tell how fast it moves. From then
// on it's known at any time how long what's sent now has to wait. The word of
// what arrived sets that right, but would be too late alone: on a slow connection
// there's some every second or two, and none of the last packets as long as no
// more follow.
class Queue {
 public:
  void Sent(const webrtc::SentPacket& packet) {
    Goes(packet.send_time);
    under_way_.push_back({packet.sequence_number, packet.size, voices_,
                          packet.send_time, wait_});
    wait_ += Takes(packet.size);
    if (under_way_.size() > kMostUnderWay) {
      under_way_.pop_front();
    }
  }

  // Time goes by, and voices go out.
  void Goes(Timestamp now) {
    DataSize voices = VoicesOut();
    if (now_.IsFinite()) {
      wait_ = After(wait_, now - now_) + Takes(voices - voices_);
    }
    now_ = now;
    voices_ = voices;
  }

  void Arrived(const webrtc::TransportPacketsFeedback& feedback) {
    std::vector<Arrival> arrived;
    for (const auto& packet : feedback.packet_feedbacks) {
      int64_t number = packet.sent_packet.sequence_number;
      while (!under_way_.empty() && under_way_.front().number < number) {
        under_way_.pop_front();
      }
      if (under_way_.empty() || under_way_.front().number != number) {
        continue;
      }
      if (packet.receive_time.IsFinite()) {
        arrived.push_back({under_way_.front(), packet.receive_time});
      }
      under_way_.pop_front();
    }
    if (arrived.empty()) {
      return;
    }
    std::stable_sort(
        arrived.begin(), arrived.end(),
        [](const Arrival& a, const Arrival& b) { return a.at < b.at; });
    for (Arrival& packet : arrived) {
      if (StoodStill(feedback.feedback_time - packet.at)) {
        queued_.clear();
        since_ = Timestamp::MinusInfinity();
      }
      Quickest one = {packet.at - packet.sent.at, packet.sent.size};
      Usual(feedback.feedback_time, one);
      const Quickest& least = usual();
      // A bigger packet takes longer by itself, that's no waiting. It can't be
      // taken off before they're compared: if the connection seems to carry less
      // than it does, a big one would seem the quickest, and all the others late.
      packet.waited =
          one.delay - least.delay -
          std::max(Takes(one.size) - Takes(least.size), TimeDelta::Zero());
      if (packet.waited < kQueued ||
          (!queued_.empty() && packet.at - queued_.back().at >
                                   kPause + packet.sent.size / kSlow)) {
        queued_.clear();
      }
      if (packet.waited < kQueued) {
        continue;
      }
      queued_.push_back(packet);
      while (packet.at - queued_.front().at > kLately &&
             queued_.size() > kEnoughPackets) {
        queued_.pop_front();
      }
    }
    last_ = arrived.back();
    soonest_ = std::min(soonest_, feedback.feedback_time - last_->at);
    word_ = feedback.feedback_time;
    // Without the time it has waited.
    word_takes_ = word_ - last_->sent.at - last_->waited;
    WorkOut(feedback.feedback_time);
  }

  // So much the connection carries, or infinite as long as nobody knows.
  void Carries(DataRate rate, Timestamp now) {
    carries_ = rate;
    WorkOut(now);
  }
  DataRate carries() const { return carries_; }

  // Whether the last packet that arrived was in it, and when that one was sent.
  bool there() const { return !queued_.empty(); }
  Timestamp last_sent() const { return last_->sent.at; }
  // How long that one was in it.
  TimeDelta waited() const { return last_->waited; }

  // How fast it moves, once that can be told. That's what the connection
  // carries.
  std::optional<DataRate> rate() const {
    // A short pause can only be told from a big packet on a slow connection by
    // the others: such a packet takes its part of the time, a pause much more.
    size_t first = 0;
    while (queued_.size() - first >= kEnoughPackets) {
      TimeDelta time = queued_.back().at - queued_[first].at;
      // All that came out of it after the first one.
      DataSize size = Out(first, queued_.size() - 1);
      if (time < kForAWhile || size.IsZero()) {
        break;
      }
      size_t longest = first + 1;
      for (size_t i = first + 2; i < queued_.size(); ++i) {
        if (Gap(i) > Gap(longest)) {
          longest = i;
        }
      }
      double part = std::min(Out(longest - 1, longest) / size, 1.0);
      if (Gap(longest) < time * part + kPause * (1 - part)) {
        return size / time;
      }
      first = longest;
    }
    return std::nullopt;
  }

  // Whether packets wait as long as a moment ago. An unsteady Wi-Fi only adds to
  // that, so it's the least that counts.
  bool steady() const {
    TimeDelta least[] = {TimeDelta::PlusInfinity(), TimeDelta::PlusInfinity()};
    for (size_t i = 0; i < queued_.size(); ++i) {
      TimeDelta& half = least[2 * i / queued_.size()];
      half = std::min(half, queued_[i].waited);
    }
    return (least[1] - least[0]).Abs() < kHardly;
  }
  // So long everything takes from now on, there's no queue.
  void TakesLonger() {
    quickest_ = usual();
    quickest_.delay += queued_.back().waited;
    quickest_before_ = Quickest();
    queued_.clear();
  }

  // How long what's sent now is going to wait in it.
  TimeDelta wait() const { return wait_; }

  // Whether there should have been word long ago.
  bool overdue(Timestamp now) const {
    if (under_way_.size() <= kForAWord) {
      return false;
    }
    const UnderWay& enough = under_way_[kForAWord];
    Timestamp due = std::max(enough.at + enough.waits + word_takes_,
                             word_ + kWordEvery);
    return now - due > kOverdue;
  }
  // As if there had been some.
  void WaitAnew(Timestamp now) { word_ = now; }
  // As if there were no queue any more.
  void IsGone() { wait_ = TimeDelta::Zero(); }

 private:
  struct UnderWay {
    int64_t number;
    DataSize size;
    // All the voices that had gone out by then.
    DataSize voices;
    Timestamp at;
    TimeDelta waits;
  };
  struct Arrival {
    UnderWay sent;
    Timestamp at;
    TimeDelta waited = TimeDelta::Zero();
  };
  struct Quickest {
    // Both clocks are in there, so it may be anything.
    TimeDelta delay = TimeDelta::PlusInfinity();
    DataSize size = DataSize::Zero();
  };

  // How long nothing came before this one, and all that came out of the queue
  // after one packet up to another.
  TimeDelta Gap(size_t i) const { return queued_[i].at - queued_[i - 1].at; }
  DataSize Out(size_t from, size_t to) const {
    // One may have overtaken another.
    DataSize before = queued_[from].sent.voices;
    DataSize size = std::max(queued_[to].sent.voices, before) - before;
    for (size_t i = from + 1; i <= to; ++i) {
      size += queued_[i].sent.size;
    }
    return size;
  }

  TimeDelta Takes(DataSize size) const {
    return carries_.IsFinite() ? size / carries_ : TimeDelta::Zero();
  }

  static TimeDelta After(TimeDelta wait, TimeDelta time) {
    return std::max(wait - time, TimeDelta::Zero());
  }

  // How long all that was sent after the last packet that arrived has to wait.
  // Voices go out all the time in between, not at its end.
  void WorkOut(Timestamp now) {
    if (!last_) {
      return;
    }
    TimeDelta wait = std::max(last_->waited, TimeDelta::Zero()) +
                     Takes(last_->sent.size);
    Timestamp at = last_->sent.at;
    DataSize voices = last_->sent.voices;
    for (UnderWay& packet : under_way_) {
      wait = After(wait + Takes(packet.voices - voices), packet.at - at);
      packet.waits = wait;
      wait += Takes(packet.size);
      at = packet.at;
      voices = packet.voices;
    }
    now_ = now;
    voices_ = VoicesOut();
    wait_ = After(wait + Takes(voices_ - voices), now - at);
  }

  // Word of a packet can't suddenly come much sooner than ever. When it seems
  // to, one of the two clocks stood still, as a laptop's does while it sleeps.
  bool StoodStill(TimeDelta word) const {
    TimeDelta soonest = std::min(soonest_, soonest_before_);
    return soonest.IsFinite() && word < soonest - kStood;
  }

  void Usual(Timestamp now, Quickest one) {
    if (now - since_ > kUsually) {
      // After a pause that's long ago, and the clocks may have moved apart.
      bool long_ago = now - since_ > 2 * kUsually;
      quickest_before_ = long_ago ? Quickest() : quickest_;
      soonest_before_ = long_ago ? TimeDelta::PlusInfinity() : soonest_;
      quickest_ = one;
      soonest_ = TimeDelta::PlusInfinity();
      since_ = now;
    }
    if (one.delay < quickest_.delay) {
      quickest_ = one;
    }
  }
  const Quickest& usual() const {
    return quickest_before_.delay < quickest_.delay ? quickest_before_
                                                    : quickest_;
  }

  DataRate carries_ = DataRate::PlusInfinity();
  std::deque<UnderWay> under_way_;
  std::optional<Arrival> last_;
  // Those that have been in the queue, since it's there.
  std::deque<Arrival> queued_;
  // How long what's sent then has to wait, and how many voices had gone out.
  Timestamp now_ = Timestamp::MinusInfinity();
  TimeDelta wait_ = TimeDelta::Zero();
  DataSize voices_ = DataSize::Zero();
  // When there was word the last time, and how long after the last packet it
  // told of was sent.
  Timestamp word_ = Timestamp::MinusInfinity();
  TimeDelta word_takes_ = TimeDelta::Zero();
  // Of the last ten seconds, and of those before.
  Quickest quickest_;
  Quickest quickest_before_;
  // The least time from when a packet arrived until there was word of it.
  TimeDelta soonest_ = TimeDelta::PlusInfinity();
  TimeDelta soonest_before_ = TimeDelta::PlusInfinity();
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
    Hold(packet.send_time);
    return With(rates_->OnSentPacket(packet));
  }

  NetworkControlUpdate OnTransportPacketsFeedback(
      webrtc::TransportPacketsFeedback feedback) override {
    queue_.Arrived(feedback);
    bool waited = waits_;
    Look(feedback.feedback_time);
    Hold(feedback.feedback_time, true);
    if (waited) {
      // Next to nothing was sent, but WebRTC would think that no more gets
      // through, and take half a minute to find out that it does.
      return With(NetworkControlUpdate());
    }
    return With(rates_->OnTransportPacketsFeedback(std::move(feedback)));
  }

  NetworkControlUpdate OnProcessInterval(
      webrtc::ProcessInterval interval) override {
    queue_.Goes(interval.at_time);
    if (interval.at_time - counted_ >= kCounted) {
      Count(interval.at_time);
    }
    Hold(interval.at_time);
    left_over_ = interval.pacer_queue.value_or(DataSize::Zero());
    // WebRTC would count that as sent.
    interval.pacer_queue.reset();
    return With(rates_->OnProcessInterval(interval));
  }

  NetworkControlUpdate OnNetworkRouteChange(
      webrtc::NetworkRouteChange change) override {
    queue_ = Queue();
    left_alone_until_.reset();
    left_alone_for_ = kLeftAloneFor;
    Forget(change.at_time);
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
  // How many voices there are, and whether there may be more video.
  void Count(Timestamp now) {
    DataSize voices = VoicesOut();
    if (counted_.IsFinite()) {
      voices_ = (voices - counted_voices_) / (now - counted_);
      if (queue_.carries().IsFinite() && !gone_by_) {
        double more = kMoreEachSecond *
                      std::exp2(std::max((now - gone_) / kMoreAfter - 1, 0.0));
        DataRate carries =
            queue_.carries() * (1 + std::min(more, kMoreAtMost) *
                                        (now - counted_).seconds<double>());
        queue_.Carries(carries < kPlenty ? carries : DataRate::PlusInfinity(),
                       now);
      }
    }
    counted_voices_ = voices;
    counted_ = now;
  }

  // How much video there may be.
  DataRate Limit() const {
    if (!queue_.carries().IsFinite()) {
      return DataRate::PlusInfinity();
    }
    DataRate room = kBitLess * queue_.carries();
    return room > voices_ + kNoLess ? room - voices_ : kNoLess;
  }

  // Whether there's a queue, and what to do about it.
  void Look(Timestamp now) {
    if (left_alone_until_ && now >= *left_alone_until_) {
      left_alone_until_.reset();
    }
    if (left_alone_until_) {
      return;
    }
    if (!queue_.there()) {
      if (gone_by_) {
        gone_by_.reset();
        gone_ = now;
        left_alone_for_ = kLeftAloneFor;
      }
      times_ = 0;
      return;
    }
    std::optional<DataRate> rate = queue_.rate();
    if (!rate) {
      if (gone_by_ && queue_.last_sent() > *gone_by_ + kUnmeasured &&
          queue_.waited() > kMuchLess * first_waited_) {
        LeaveAlone(now);
      }
      return;
    }
    if (gone_by_) {
      bool still = queue_.last_sent() > *gone_by_;
      if (!still && *rate > kMuchLess * queue_.carries()) {
        return;
      }
      if (times_ >= kTimes || left_alone_for_ > kLeftAloneFor) {
        if (still && *rate > kMuchLess * first_) {
          // It's ours after all, and measured anew from the beginning.
          gone_by_.reset();
          gone_ = now;
          times_ = 0;
        } else if (still && queue_.steady() && now - longer_ > kRare) {
          queue_.TakesLonger();
          longer_ = gone_ = now;
          Forget(now);
          queue_.Carries(sure_, now);
        } else if (still) {
          LeaveAlone(now);
        }
        return;
      }
      ++times_;
    } else {
      first_ = *rate;
      first_waited_ = queue_.waited();
    }
    if (!queue_.steady()) {
      sure_ = *rate;
    } else if (!gone_by_) {
      sure_ = queue_.carries();
    }
    queue_.Carries(*rate, now);
    double left = 1 - (voices_ + kUntilGone * Limit()) / *rate;
    gone_by_ = now + queue_.wait() / std::max(left, kLeftAtLeast) + kGoneAfter;
  }

  // Whether video has to wait. There's more known when there has just been word.
  void Hold(Timestamp now, bool word = false) {
    now_ = now;
    if (left_alone_until_ || !queue_.overdue(now)) {
      overdue_.reset();
    } else if (!overdue_) {
      overdue_ = now;
    } else if (now - *overdue_ > kTryAfter) {
      overdue_.reset();
      queue_.WaitAnew(now);
    }
    if (waits_ && !overdue_ && !word && now > until_) {
      queue_.IsGone();
    }
    bool waited = waits_;
    waits_ = overdue_ || (!left_alone_until_ &&
                          queue_.wait() > (waits_ ? kShort : kTooLong));
    if (waits_ && !waited) {
      ++waits_so_far_;
      if (now - logged_ > kLogEvery) {
        RTC_LOG(LS_WARNING) << "Video waits for " << queue_.wait().ms()
                            << " ms, the connection carries "
                            << queue_.carries().kbps_or(0) << " kbit/s ("
                            << waits_so_far_ << " times since the last line)";
        logged_ = now;
        waits_so_far_ = 0;
      }
    }
    // Voices may seem to take more than the connection carries, when that was
    // measured wrongly. Then the queue would only ever get longer, and without
    // any more video there'd be no word that it isn't there.
    if (word || !waited) {
      until_ = WaitsUntil();
    }
  }

  // Until when, as far as that's known. Voices go on, so the queue takes longer
  // to go.
  Timestamp WaitsUntil() const {
    if (overdue_) {
      return now_ + kTryAfter;
    }
    double left = std::max(1 - voices_ / queue_.carries(), kLeftAtLeast);
    return now_ + std::min((queue_.wait() - kShort) / left, kAtMost);
  }

  void LeaveAlone(Timestamp now) {
    left_alone_until_ = now + left_alone_for_;
    left_alone_for_ = std::min(2 * left_alone_for_, kLeftAloneAtMost);
    Forget(now);
  }

  // What has been measured was wrong.
  void Forget(Timestamp now) {
    queue_.Carries(DataRate::PlusInfinity(), now);
    gone_by_.reset();
    times_ = 0;
    overdue_.reset();
    waits_ = false;
  }

  NetworkControlUpdate With(NetworkControlUpdate update) {
    if (waits_) {
      waits_until_us = WaitsUntil().us();
    } else if (told_) {
      waits_until_us = 0;
    }
    // The pacer sends voices alone while more is under way than the congestion
    // window. That field is free: with MinBitrate in WebRTC-CongestionWindow,
    // WebRTC's own window only makes the encoder send less.
    update.congestion_window.reset();
    if (waits_ != told_) {
      update.congestion_window =
          waits_ ? DataSize::Zero() : DataSize::PlusInfinity();
      told_ = waits_;
    }

    DataRate limit = Limit();
    if (update.pacer_config) {
      paces_ = update.pacer_config;
    }
    if (paces_) {
      DataRate pace = paces_->data_rate();
      if (limit.IsFinite()) {
        pace = std::min(pace, limit * (gone_by_ ? kUntilGone : kFaster));
      }
      TimeDelta at_once = left_alone_until_ ? paces_->time_window : kAtOnce;
      if (update.pacer_config || pace != pace_ || at_once != at_once_) {
        update.pacer_config = webrtc::PacerConfig::Create(
            paces_->at_time, pace, paces_->pad_rate(), at_once);
        pace_ = pace;
        at_once_ = at_once;
      }
    }
    if (update.target_rate) {
      wants_ = update.target_rate;
    }
    if (wants_) {
      DataRate gets = std::min(wants_->target_rate, limit);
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
  // By when the queue should be gone, if it's ours, how many times it has been
  // measured anew, when the last one was gone, and when it was none. Then what
  // was known before counts again.
  std::optional<Timestamp> gone_by_;
  int times_ = 0;
  Timestamp gone_ = Timestamp::MinusInfinity();
  Timestamp longer_ = Timestamp::MinusInfinity();
  DataRate sure_ = DataRate::PlusInfinity();
  // How fast the queue moved when it was measured first, and how long the last
  // packet had been in it.
  DataRate first_ = DataRate::Zero();
  TimeDelta first_waited_ = TimeDelta::Zero();
  // Until when it's not looked at because it wasn't ours.
  std::optional<Timestamp> left_alone_until_;
  TimeDelta left_alone_for_ = kLeftAloneFor;
  // How much the voices take, and when and at how many that was counted.
  DataRate voices_ = DataRate::Zero();
  Timestamp counted_ = Timestamp::MinusInfinity();
  DataSize counted_voices_ = DataSize::Zero();
  // Whether video waits, until when at most, whether WebRTC knows, and since when
  // word is overdue.
  Timestamp now_ = Timestamp::MinusInfinity();
  bool waits_ = false;
  Timestamp until_ = Timestamp::MinusInfinity();
  bool told_ = false;
  std::optional<Timestamp> overdue_;
  int waits_so_far_ = 0;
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

void sound_goes_out(size_t bytes) {
  voices_out += bytes + kAround;
}

TimeDelta video_waits(Timestamp now) {
  return std::max(Timestamp::Micros(waits_until_us.load()) - now, TimeDelta::Zero());
}

double video_part() {
  return next_part;
}

}  // namespace livekit_ffi
