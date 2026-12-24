/*
 * Tether: what happens to the microphone's sound before it's sent. Not part
 * of LiveKit's crate.
 *
 * Licensed under the Apache License, Version 2.0, like the rest of it.
 */

#pragma once

#include <cstdint>

#include "api/audio/audio_processing.h"
#include "api/environment/environment.h"
#include "api/scoped_refptr.h"
#include "rust/cxx.h"

namespace livekit_ffi {

// Takes the noise out of 10 ms of mono sound (from -1 to 1) at the given
// rate, in place. False if it can't: the sound is then as it was.
using MicrophoneCleaner = rust::Fn<bool(rust::Slice<float>, uint32_t)>;

// For every microphone from now on. Without one, or while it can't, WebRTC's
// own noise suppression does the work.
void set_microphone_cleaner(MicrophoneCleaner clean);

webrtc::scoped_refptr<webrtc::AudioProcessing> CreateMicrophoneProcessing(
    const webrtc::Environment& env,
    float volume);

}  // namespace livekit_ffi
