# Third-party crates, patched

Copies of other people's crates, under their own licenses and not Tether's.

They are by LiveKit, Inc. from crates.io, used through `[patch.crates-io]` in
the workspace `Cargo.toml`, under the Apache License 2.0
(`LICENSE-Apache-2.0.txt`; their own notices are in `webrtc-sys/NOTICE.md`).

| Crate | Version | Source |
| --- | --- | --- |
| `webrtc-sys` | 0.3.55 | https://crates.io/crates/webrtc-sys |
| `libwebrtc` | 0.4.2 | https://crates.io/crates/libwebrtc |
| `livekit` | 0.12.1 | https://crates.io/crates/livekit |

## Changes

Each change is marked with a `Tether:` comment.

- `webrtc-sys`: `AudioTrack::set_volume` (`include/livekit/audio_track.h`,
  `src/audio_track.cpp`, `src/audio_track.rs`) sets a received audio track's
  playback volume, up to twice as loud as it was sent. WebRTC's
  `AudioSourceInterface::SetVolume` makes it quieter; louder is done by the
  mixer (below), as WebRTC cuts off what goes over the top.
- `webrtc-sys`: what's heard in a call is put together by `CreateVoiceMixer`
  (`include/livekit/voice_mixer.h`, `src/voice_mixer.cpp`,
  `src/peer_connection_factory.cpp`, `src/audio_mixer.cpp`): WebRTC's mixer,
  but nothing is cut off at the top anymore, and voices only go up to half of
  what fits, so that the system doesn't cut them off together with the game or
  film that plays besides. `Ceiling` (`include/livekit/ceiling.h`,
  `src/ceiling.cpp`) keeps a sound below a top by turning it down for a moment;
  it comes 3 ms later for that. Music, or whatever else is different in each
  ear, may go all the way up.
- `libwebrtc`: `RtcAudioTrack::set_volume` (`src/audio_track.rs`,
  `src/native/audio_track.rs`) makes it available from Rust.
- `webrtc-sys`: `set_microphone_processing`, `set_microphone_volume` and
  `use_default_microphone` (`include/livekit/peer_connection_factory.h`,
  `src/peer_connection_factory.cpp`, `src/peer_connection_factory.rs`) change
  the microphone's processing, volume and device, and `use_default_speakers`
  what calls play on.
- `libwebrtc`: `native::microphone` and `native::speakers`
  (`src/native/microphone.rs`, `src/native/speakers.rs`) make them available
  from Rust.
- `webrtc-sys`: on Windows the microphone and speakers go through
  `WindowsAudioDevice` (`include/livekit/windows_audio_device.h`,
  `src/windows_audio_device.cpp`) instead of WebRTC's own code for them, which
  opens only devices with a few common rates and numbers of channels, and stays
  with the one a call began with, even when that's gone. Windows converts from
  and to 48 kHz. A chosen device is used whenever it's there, the default one
  whenever it isn't. It takes the everyday default, not the "communications"
  one, so calls don't make Windows turn every other app down.
- `webrtc-sys`: `choose_microphone`, `choose_speakers` and `microphone_trouble`
  (`include/livekit/peer_connection_factory.h`,
  `src/peer_connection_factory.cpp`, `src/peer_connection_factory.rs`) choose
  the microphone and the speakers by id or name, there or not, and say why
  nothing is recorded: refused by Windows' privacy settings, none there, taken
  by another app, or broken. Only on Windows. `libwebrtc`: `choose` and
  `trouble` in the same two files make them available from Rust.
- `webrtc-sys`: the audio device proxy (`src/adm_proxy.cpp`) swaps Windows'
  "communications" device for the everyday default.
- `webrtc-sys`: the audio device proxy (`src/adm_proxy.cpp`) doesn't offer
  Windows' own echo canceller, which records at 16 kHz; WebRTC would turn it on
  for every call.
- `webrtc-sys`: a microphone or speakers chosen through the audio device proxy
  (`ChooseRecordingDevice`, `ChoosePlayoutDevice` in `src/adm_proxy.cpp`) stay
  the chosen ones. As a call connects, WebRTC selects the default devices, and
  did so over the app's choice. Nor does it matter anymore if others are plugged
  in or out before the device is opened. If it can't be opened, the default one
  is (`OpenRecordingDevice`, `OpenPlayoutDevice`).
- `webrtc-sys`: the audio device proxy starts the devices again (`Init` in
  `src/adm_proxy.cpp`). WebRTC ends them with its last connection. If the
  factory lives on, as it does while a lost call is joined again with a shared
  screen, the next connection had neither microphone nor speakers.
- `webrtc-sys`: a device's name may be too long for WebRTC, which cuts it, also
  in the middle of a character (`src/audio_device_controller.cpp`). That ended
  the app.
- `webrtc-sys`: the microphone goes through `MicrophoneProcessing`
  (`include/livekit/microphone_processing.h`, `src/microphone_processing.cpp`)
  instead of WebRTC's usual processing: echo removal at the full 48 kHz, then
  the app's own noise remover (`set_microphone_cleaner`), then the level, all of
  it in one channel, also when the microphone has two. The echo removal's result
  is only used while the app finds an echo (`set_echo_finder`). A gentler filter
  than WebRTC's takes out rumble and leaves deep voices be. The automatic volume
  gets there four times as fast as WebRTC's default, and starts where it was in
  the last call (`microphone_gain`, `set_microphone_gain`), and leaves room at
  the top (`Ceiling`, as above). It never touches the system's own microphone
  volume. The volume that's set comes last, and cuts nothing off. What isn't a
  voice from a microphone (`set_microphone_processing`) goes out untouched, in
  all its channels, unless there's an echo in it. The app gets what is sent
  (`set_microphone_listener`), to show how loud it is. `create_microphone_apm`
  (`include/livekit/apm.h`, `src/apm.cpp`, `src/apm.rs`) makes one for tests.
- `webrtc-sys`: each thread that a voice goes through says so as it starts
  (`include/livekit/sound_threads.h`, `src/sound_threads.cpp`, and where they
  are made: `src/webrtc.cpp`, `src/peer_connection_factory.cpp`,
  `src/frame_cryptor.cpp`), so that the app can have it go before others.
  `libwebrtc`: `native::sound_threads` makes that available from Rust.
- `webrtc-sys`: while the microphone is muted, `MicrophoneProcessing` only
  keeps listening for an echo; and the audio device that stands in for real
  ones (`src/synthetic_audio_device.cpp`) sleeps while there are some.
- `webrtc-sys`: what WebRTC says at its lowest level isn't put together any
  more (`LogSink` in `src/webrtc.cpp`): 400 lines a second in a call that
  nobody reads. Upstream has this since 0.4.1.
- `webrtc-sys`: some of WebRTC's switches are set (`TetherFieldTrials` in
  `src/peer_connection_factory.cpp`). Each packet of sound carries two spare
  copies of the ones before it, not one; the sizes of the video are chosen by
  `LayeredVp9Encoder` alone; and when a connection suddenly gets slow, pictures
  nobody needs anymore aren't sent, and less is asked of the encoder instead of
  leaving out every second picture for ten seconds.
- `webrtc-sys`: how long the voices that arrive are held back is worked out by
  `VoiceDelay` (`include/livekit/voice_delay.h`, `src/voice_delay.cpp`,
  `src/peer_connection_factory.cpp`), not WebRTC's own `DelayManager`: only
  what the network does again and again counts, so after a hiccup the voice
  soon comes without delay again. A voice that's more than 150 ms later than it
  has to be hurries (`CatchingUp`); WebRTC waits until it's four times as late.
  After a gap it goes on once it's half a second later than it has to be;
  WebRTC waits for half of the delay, a second at worst.
- `webrtc-sys`: a connection asks the server every half second, not every 2.5,
  whether it's still there (`to_native_rtc_configuration` in
  `src/peer_connection.cpp`): how long the answers take tells the app when the
  connection gets full.
- `webrtc-sys`, `libwebrtc`, `livekit`: while a call is connected anew, a path
  that doesn't answer is given up after 0.4 seconds
  (`RtcConfiguration::impatient`; `src/peer_connection.{cpp,rs}`,
  `libwebrtc/src/peer_connection_factory.rs`, `restart` and
  `wait_pc_reconnected` in `livekit/src/rtc_engine/rtc_session.rs`). WebRTC
  went on sending over a network that was gone for more than three seconds.
- `webrtc-sys`: how much video is sent is decided by `VoicesFirst`
  (`include/livekit/voices_first.h`, `src/voices_first.cpp`,
  `src/peer_connection_factory.cpp`) on top of WebRTC's own control, so that
  voices don't have to wait behind it. WebRTC only sees queues that grow, and
  takes half a second for it.
  - video goes out evenly, not 40 ms of it at once;
  - once packets have to wait somewhere on their way, it's known how much the
    connection carries. From then on there's a bit less video than voices leave
    room for, and a bit more every second. How many voices there are is counted
    where they're encrypted (`src/sound_threads.cpp`), as WebRTC doesn't say;
  - what's still under way is worked out all the time, as LiveKit's server only
    gives word of video once it has 21 packets of it, which takes seconds on a
    slow connection. When a voice would wait more than 100 ms behind it, no
    video is sent until that's through, nor made if it takes long;
  - nor when that word is overdue, so that the first pictures of a call don't
    fill a slow connection for seconds;
  - while pictures still have to be sent, `LayeredVp9Encoder` makes the next
    ones with fewer bits, but not smaller: the connection isn't any slower;
  - when the queue doesn't get shorter by that, and less and less comes out of
    it, it's someone else's, and WebRTC is left alone for a while. If all packets
    just take longer by the same time, there's no queue at all, but the way
    itself has got longer;
  - WebRTC isn't told what arrives while video waits. It would think that no
    more gets through, and take half a minute to find out that it does.
- `webrtc-sys`: VP9 video goes through `LayeredVp9Encoder`
  (`include/livekit/layered_vp9_encoder.h`, `src/layered_vp9_encoder.cpp`,
  `src/video_encoder_factory.cpp`): libvpx as WebRTC uses it, but
  - the biggest of several sizes in one stream gets all the bandwidth the
    others leave;
  - text and windows are told from games and films by what moves, and encoded
    accordingly;
  - it chooses by itself, within a second or two, how many sizes the bandwidth
    is enough for, by how coarse the pictures come out. WebRTC would do it for
    the whole picture, after ten seconds. Text and pictures that stand still
    keep their full size;
  - pictures never get coarser than one can bear to look at. Rather one is
    left out;
  - it goes by the time that has really passed between two pictures. WebRTC
    says how many came in the last second, and after a pause gives each of the
    next ones the bits of a whole second;
  - big pictures are encoded with up to eight threads, half as many as the
    computer has, instead of four;
  - pictures too small for libvpx, which crashes on them, are left out.
- `webrtc-sys`: libvpx makes the smallest size of a picture with libyuv
  (`src/vp9_resize.rs`, linked in place of two of libvpx's functions). Its own
  way, which it uses unless both sides can be divided by 16, took a third of the
  time a 1920x1080 picture needed.
- `libwebrtc`: `native::microphone::set_cleaner`, `set_echo_finder`,
  `set_listener`, `gain` and `set_gain`, and
  `native::apm::AudioProcessingModule::microphone` make those available from
  Rust.
- `livekit`: encrypted calls send spare copies of the sound too
  (`src/room/participant/local_participant.rs`), as LiveKit's phone SDKs do.
  Its examples and tests are left out.
- `livekit`: a sound with two channels is announced as one
  (`src/room/participant/local_participant.rs`), the microphone's if
  `TrackPublishOptions::stereo` (`src/room/options.rs`) says so. Otherwise the
  server has it sent in mono in most calls.
- `livekit`: switching to a microphone or speakers that have just gone
  (`src/platform_audio/mod.rs`) goes on with the ones from before instead of
  leaving the call without.
- `livekit`: what the server is told about muting (`tell_muted` in
  `src/room/participant/mod.rs`) goes out in the order it happened. Pressed
  twice quickly, the first could arrive last, and nobody heard someone who
  wasn't muted.
- `livekit`: when nobody watches a video at its full size, a stream with
  several sizes in it drops the bigger ones (`layered_encoding` in
  `src/room/track/local_video_track.rs`); LiveKit does that only for sizes
  sent apart.
- `livekit`: a video's packets that are sent again, and those that only fill
  up the connection, get a stream of their own (`create_sender_for_pc` in
  `src/rtc_engine/rtc_session.rs`), as in LiveKit's SDKs for phones and
  browsers. Without it, LiveKit's server passes on nothing more of a video
  with several sizes in one stream once an empty packet of it comes out of
  order, which happens within seconds on a connection that swaps packets.
- `livekit`: a shared screen starts as carefully as a camera, at 1 Mbit/s at
  most (`compute_start_bitrate_kbps` in `src/rtc_engine/peer_transport.rs`),
  and from then on `keep_trying_more` has WebRTC find out again and again how
  much more the connection carries: every few seconds after it got slower, and
  once a minute if it has always been like that. LiveKit starts it at its whole
  bitrate, which makes the voice late over a slow upload.
- `livekit`: `RemoteTrackPublication::request_video`
  (`src/room/publication/remote.rs`, `src/room/participant/remote_participant.rs`)
  asks the server for a smaller size of a video, for fewer of its pictures or
  for none, also if the video has only one size. LiveKit's `set_enabled` makes
  the picture black and forgets the size. Requests go out one at a time, so that
  the server stays with the newest.
- `livekit`: `LocalAudioTrack::set_max_bitrate`
  (`src/room/track/local_audio_track.rs`) makes a voice smaller or bigger in the
  middle of a call. In LiveKit that's only said once, when it's published.
- `livekit`: a track that's just being published doesn't keep a call from
  connecting anew (`publish_track` in `src/rtc_engine/mod.rs`,
  `src/room/participant/local_participant.rs`), and is published in the new
  session then. LiveKit waits ten seconds for the server's answer first and
  gives up on the track: when a connection broke twice in a row, nobody heard
  that computer any more for the rest of the call.
- `livekit`: getting into a call takes a fraction of what it took of the line.
  An offer names only the codecs that the server passes on and somebody in a
  call may send (`needed` in `src/rtc_engine/rtc_session.rs`), and begins with
  one place for a sound: the server asks for more by itself. That's 2 kB instead
  of 17, both when somebody joins and when a camera goes on, and on a slow line
  the voices don't have to wait behind it.
- `livekit`, `libwebrtc`, `webrtc-sys`: the microphone goes along with the
  request to join, which saves two trips to the server. It's encrypted before
  the connection is even offered (`E2eeOptions::ourselves` and `encrypt_early`
  in `src/room/e2ee`, with `RtpTransceiver::is` to tell whether the server's
  answer is about the same one).
- `livekit`, `webrtc-sys`: what comes in is decrypted from its first packet on.
  Each place for a sound or video has its decryption before the server knows of
  the place (`decrypt_early` in `src/room/e2ee/manager.rs`, `on_places` in
  `src/rtc_engine/peer_transport.rs`), and a sound is off until it's known whose
  it is. LiveKit waits for that before it decrypts, and whatever comes until
  then was played as it is: a shared screen's sound began with a loud crackle.
- `livekit`: a connection that's given up while it's being made is closed at
  once (`CloseOnDrop` in `src/rtc_engine/mod.rs`). Whoever hung up that early
  stayed in the call for some more seconds.
- `livekit`: when the server says that the room doesn't exist, there are no more
  attempts to get into it (`room_is_gone` in `src/rtc_engine/mod.rs`), and the
  app hears at once that the call is lost and can join it anew. LiveKit goes on
  for a minute, although a call server that was started again knows none of its
  rooms any more.

Tether uses these for its microphone settings, noise removal, sound that
survives lost packets and slow connections, video that suits each viewer's
connection, and each person's and each shared screen's volume in calls. When a
release of LiveKit's crates offers the same, drop the copies.
