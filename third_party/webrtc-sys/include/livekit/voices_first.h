/*
 * Tether: video that doesn't get in the way of voices. Not part of LiveKit's
 * crate.
 *
 * Licensed under the Apache License, Version 2.0, like the rest of it.
 */

#pragma once

#include <cstddef>
#include <memory>

#include "api/transport/network_control.h"
#include "api/units/time_delta.h"
#include "api/units/timestamp.h"

namespace livekit_ffi {

// WebRTC's own control of how much is sent, and on top of it: video goes out
// evenly instead of in bursts, there's less of it as long as packets wait
// somewhere on their way, and none while a voice would have to wait behind them
// for long.
std::unique_ptr<webrtc::NetworkControllerFactoryInterface>
create_voices_first_factory();

// An encrypted packet of a voice, or of any other sound, goes out. That leaves
// less room for video, and WebRTC doesn't say.
void sound_goes_out(size_t bytes);

// How long it still takes until more video is sent; nothing as a rule.
webrtc::TimeDelta video_waits(webrtc::Timestamp now);

// The part of its bits the next picture should have: 1 as a rule, and less while
// what was made before it still has to be sent. The connection isn't any slower
// then, so that's no reason to send smaller pictures.
double video_part();

}  // namespace livekit_ffi
