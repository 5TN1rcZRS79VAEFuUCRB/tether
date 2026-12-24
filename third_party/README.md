# Third-party crates, patched

Copies of other people's crates, under their own licenses and not Tether's.

Three are by LiveKit, Inc. from crates.io, used through `[patch.crates-io]` in
the workspace `Cargo.toml`, under the Apache License 2.0
(`LICENSE-Apache-2.0.txt`; their own notices are in `webrtc-sys/NOTICE.md`).
`deep_filter`, with the DeepFilterNet3 model in it, is by Hendrik Schröter,
under the MIT license or the Apache License 2.0 (`deep_filter/LICENSE-MIT`,
`deep_filter/LICENSE-APACHE`).

| Crate | Version | Source |
| --- | --- | --- |
| `webrtc-sys` | 0.3.55 | https://crates.io/crates/webrtc-sys |
| `libwebrtc` | 0.4.2 | https://crates.io/crates/libwebrtc |
| `livekit` | 0.12.1 | https://crates.io/crates/livekit |
| `deep_filter` | commit `7b14b89` | https://github.com/Rikorose/DeepFilterNet |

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
- `webrtc-sys`: the microphone goes through `MicrophoneProcessing`
  (`include/livekit/microphone_processing.h`, `src/microphone_processing.cpp`)
  instead of WebRTC's usual processing: echo removal at the full 48 kHz, then
  the app's own noise remover (`set_microphone_cleaner`), then the level. It
  never touches the system's own microphone volume. `create_microphone_apm`
  (`include/livekit/apm.h`, `src/apm.cpp`, `src/apm.rs`) makes one for tests.
- `webrtc-sys`: each packet of sound carries two spare copies of the ones
  before it, not one (`SpareCopiesFieldTrials` in
  `src/peer_connection_factory.cpp`).
- `libwebrtc`: `native::microphone::set_cleaner` and
  `native::apm::AudioProcessingModule::microphone` make those available from
  Rust.
- `livekit`: encrypted calls send spare copies of the sound too
  (`src/room/participant/local_participant.rs`), as LiveKit's phone SDKs do.
  Its examples and tests are left out.
- `deep_filter`: only what's needed to run DeepFilterNet3 is here. The model
  is read once and shared by every stream (`DfPlans` in `src/tract.rs`).

Tether uses these for its microphone settings, noise removal, sound that
survives lost packets, and each person's and each shared screen's volume in
calls. When a release of LiveKit's crates offers the same, drop the copies.
