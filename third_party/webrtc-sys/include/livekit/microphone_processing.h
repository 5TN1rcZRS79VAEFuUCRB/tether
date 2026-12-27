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
// rate, in place. False if it can't: the noise is then still in there.
using MicrophoneCleaner = rust::Fn<bool(rust::Slice<float>, uint32_t)>;

// For every microphone from now on. Without one, or while it can't, WebRTC's
// own noise suppression does the work.
void set_microphone_cleaner(MicrophoneCleaner clean);

// Listens for an echo. `played` gets 10 ms of what the speakers play and
// `heard` 10 ms of what the microphone hears (both mono, from -1 to 1, at the
// given rate), and tells whether there may be an echo in it. While there's
// none, the voice is left alone, which WebRTC's echo removal wouldn't.
using SpeakersPlayed = rust::Fn<void(rust::Slice<const float>, uint32_t)>;
using MicrophoneHeard = rust::Fn<bool(rust::Slice<const float>, uint32_t)>;

void set_echo_finder(SpeakersPlayed played, MicrophoneHeard heard);

// Gets 10 ms of the microphone's sound (mono, from -1 to 1, at the given rate)
// as it's sent. Not while it's muted.
using MicrophoneSent = rust::Fn<void(rust::Slice<const float>, uint32_t)>;

void set_microphone_listener(MicrophoneSent sent);

// How much louder the automatic volume makes a voice, in dB. It finds out by
// itself, which takes a few seconds, and the next microphone starts with what
// it found with the last. Not a number while that isn't known.
void set_microphone_gain(float db);
float microphone_gain();

webrtc::scoped_refptr<webrtc::AudioProcessing> CreateMicrophoneProcessing(
    const webrtc::Environment& env,
    float volume);

}  // namespace livekit_ffi
