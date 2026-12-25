/*
 * Tether: how long the voices that arrive are held back. Not part of
 * LiveKit's crate.
 *
 * Licensed under the Apache License, Version 2.0, like the rest of it.
 */

#pragma once

#include <memory>

#include "api/neteq/neteq_factory.h"

namespace livekit_ffi {

// Jitter buffers that hold a voice back for as long as the network keeps
// being late, not for as long as it once was.
std::unique_ptr<webrtc::NetEqFactory> create_voice_delay_neteq_factory();

}  // namespace livekit_ffi
