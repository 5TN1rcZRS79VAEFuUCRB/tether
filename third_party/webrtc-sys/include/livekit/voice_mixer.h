/*
 * Tether: puts together what's heard in a call. Not part of LiveKit's crate.
 *
 * Licensed under the Apache License, Version 2.0, like the rest of it.
 */

#pragma once

#include "api/audio/audio_mixer.h"
#include "api/scoped_refptr.h"

namespace livekit_ffi {

// How many times as loud as it came a track can be played.
inline constexpr double kLoudestTrack = 2.0;

// WebRTC's mixer, with two more things done to each track before it's mixed.
//
// Each is made `kLoudestTrack` times louder, as WebRTC cuts off what gets too
// loud when it does that itself: `AudioTrack::set_volume` only has it make them
// quieter.
//
// And voices are kept from going all the way up (see `kVoiceTop`), whatever
// they were sent with. Music, games and films go up as far as they came.
webrtc::scoped_refptr<webrtc::AudioMixer> CreateVoiceMixer();

}  // namespace livekit_ffi
