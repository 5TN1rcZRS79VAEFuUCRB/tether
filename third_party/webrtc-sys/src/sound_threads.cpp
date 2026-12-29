/*
 * Tether: the threads a voice goes through. Not part of LiveKit's crate.
 *
 * Licensed under the Apache License, Version 2.0, like the rest of it.
 */

#include "livekit/sound_threads.h"

#include <mutex>
#include <optional>
#include <utility>

#include "absl/strings/string_view.h"
#include "api/make_ref_counted.h"
#include "api/task_queue/default_task_queue_factory.h"
#include "api/task_queue/task_queue_base.h"
#include "livekit/voices_first.h"

namespace livekit_ffi {
namespace {

struct Start {
  std::mutex mutex;
  std::optional<rust::Fn<void()>> call;
};

Start& start() {
  // Never destroyed: WebRTC's threads can outlive static destructors.
  static Start* start = new Start();
  return *start;
}

class SoundTaskQueueFactory : public webrtc::TaskQueueFactory {
 public:
  std::unique_ptr<webrtc::TaskQueueBase, webrtc::TaskQueueDeleter>
  CreateTaskQueue(absl::string_view name, Priority priority) const override {
    auto queue = usual_->CreateTaskQueue(name, priority);
    if (priority == Priority::kAudio || name == "AudioEncoderQueue") {
      queue->PostTask([] { CarriesSound(); });
    }
    return queue;
  }

 private:
  const std::unique_ptr<webrtc::TaskQueueFactory> usual_ =
      webrtc::CreateDefaultTaskQueueFactory();
};

class SoundTransformer : public webrtc::FrameTransformerInterface,
                         public webrtc::TransformedFrameCallback {
 public:
  explicit SoundTransformer(
      webrtc::scoped_refptr<webrtc::FrameTransformerInterface> transformer)
      : transformer_(std::move(transformer)) {}

  void Transform(
      std::unique_ptr<webrtc::TransformableFrameInterface> frame) override {
    transformer_->Transform(std::move(frame));
  }

  // A stream can still have it when the next one in the same place gets it, and
  // gives it back only afterwards.
  void RegisterTransformedFrameCallback(
      webrtc::scoped_refptr<webrtc::TransformedFrameCallback> callback)
      override {
    {
      std::lock_guard<std::mutex> lock(mutex_);
      callback_ = std::move(callback);
      streams_ += 1;
    }
    transformer_->RegisterTransformedFrameCallback(
        webrtc::scoped_refptr<webrtc::TransformedFrameCallback>(this));
  }
  void UnregisterTransformedFrameCallback() override {
    {
      std::lock_guard<std::mutex> lock(mutex_);
      streams_ -= 1;
      if (streams_ > 0) {
        return;
      }
      callback_ = nullptr;
    }
    transformer_->UnregisterTransformedFrameCallback();
  }

  // Only video uses these.
  void RegisterTransformedFrameSinkCallback(
      webrtc::scoped_refptr<webrtc::TransformedFrameCallback> callback,
      uint32_t ssrc) override {
    transformer_->RegisterTransformedFrameSinkCallback(std::move(callback),
                                                       ssrc);
  }
  void UnregisterTransformedFrameSinkCallback(uint32_t ssrc) override {
    transformer_->UnregisterTransformedFrameSinkCallback(ssrc);
  }

  // On the thread that did the work.
  void OnTransformedFrame(
      std::unique_ptr<webrtc::TransformableFrameInterface> frame) override {
    CarriesSound();
    if (frame->GetDirection() ==
        webrtc::TransformableFrameInterface::Direction::kSender) {
      sound_goes_out(frame->GetData().size());
    }
    webrtc::scoped_refptr<webrtc::TransformedFrameCallback> callback;
    {
      std::lock_guard<std::mutex> lock(mutex_);
      callback = callback_;
    }
    if (callback) {
      callback->OnTransformedFrame(std::move(frame));
    }
  }

 private:
  const webrtc::scoped_refptr<webrtc::FrameTransformerInterface> transformer_;
  std::mutex mutex_;
  webrtc::scoped_refptr<webrtc::TransformedFrameCallback> callback_;
  int streams_ = 0;
};

}  // namespace

void set_sound_thread_start(rust::Fn<void()> call) {
  std::lock_guard<std::mutex> lock(start().mutex);
  start().call = call;
}

void CarriesSound() {
  thread_local bool said = false;
  if (said) {
    return;
  }
  said = true;
  std::optional<rust::Fn<void()>> call;
  {
    std::lock_guard<std::mutex> lock(start().mutex);
    call = start().call;
  }
  if (call) {
    (*call)();
  }
}

std::unique_ptr<webrtc::TaskQueueFactory> CreateSoundTaskQueueFactory() {
  return std::make_unique<SoundTaskQueueFactory>();
}

webrtc::scoped_refptr<webrtc::FrameTransformerInterface> OnSoundThread(
    webrtc::scoped_refptr<webrtc::FrameTransformerInterface> transformer) {
  return webrtc::make_ref_counted<SoundTransformer>(std::move(transformer));
}

}  // namespace livekit_ffi
