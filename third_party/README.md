# Third-party crates, patched

Copies of two crates by LiveKit, Inc. from crates.io, used through
`[patch.crates-io]` in the workspace `Cargo.toml`. They are licensed under
the Apache License 2.0 (`LICENSE-Apache-2.0.txt`; their own notices are in
`webrtc-sys/NOTICE.md`), not under Tether's license.

| Crate | Version | Source |
| --- | --- | --- |
| `webrtc-sys` | 0.3.55 | https://crates.io/crates/webrtc-sys |
| `libwebrtc` | 0.4.2 | https://crates.io/crates/libwebrtc |

## Changes

Each change is marked with a `Tether:` comment.

- `webrtc-sys`: `AudioTrack::set_volume` (`include/livekit/audio_track.h`,
  `src/audio_track.cpp`, `src/audio_track.rs`) sets a received audio track's
  playback volume through WebRTC's `AudioSourceInterface::SetVolume`.
- `libwebrtc`: `RtcAudioTrack::set_volume` (`src/audio_track.rs`,
  `src/native/audio_track.rs`) makes it available from Rust.
- `webrtc-sys`: `set_microphone_processing`, `set_microphone_volume` and
  `use_default_microphone` (`include/livekit/peer_connection_factory.h`,
  `src/peer_connection_factory.cpp`, `src/peer_connection_factory.rs`) change
  the microphone's processing, volume and device.
- `libwebrtc`: `native::microphone` (`src/native/microphone.rs`) makes them
  available from Rust.
- `webrtc-sys`: the audio device proxy (`src/adm_proxy.cpp`) swaps Windows'
  "communications" device for the everyday default, so calls don't make
  Windows turn every other app down.

Tether uses these for its microphone settings, each person's volume and each shared screen's sound volume
in calls. When a release of these crates offers the same, drop the copies.
