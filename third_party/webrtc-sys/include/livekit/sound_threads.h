/*
 * Tether: the threads a voice goes through. Not part of LiveKit's crate.
 *
 * Licensed under the Apache License, Version 2.0, like the rest of it.
 */

#pragma once

#include <memory>

#include "api/frame_transformer_interface.h"
#include "api/scoped_refptr.h"
#include "api/task_queue/task_queue_factory.h"
#include "rust/cxx.h"

namespace livekit_ffi {

// From now on, `start` is called once by each thread that a voice goes through
// on its way out or in: those that record and play, encode, encrypt and
// decrypt, and send and receive. WebRTC only has the first two go before
// others, and a voice is as late as the last of them.
void set_sound_thread_start(rust::Fn<void()> start);

// By such a thread, as often as it likes.
void CarriesSound();

// Makes WebRTC's task queues as ever, and has the one that encodes sound say
// that it carries it.
std::unique_ptr<webrtc::TaskQueueFactory> CreateSoundTaskQueueFactory();

// Does what `transformer` does, which encrypts or decrypts a voice, and has
// its thread say that it carries sound.
webrtc::scoped_refptr<webrtc::FrameTransformerInterface> OnSoundThread(
    webrtc::scoped_refptr<webrtc::FrameTransformerInterface> transformer);

}  // namespace livekit_ffi
