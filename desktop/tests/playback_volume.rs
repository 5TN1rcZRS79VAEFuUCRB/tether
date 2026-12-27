//! The patched WebRTC bindings (third_party/) play a received audio track
//! louder or quieter, and don't cut it off when it gets too loud. Two peer
//! connections in this process: one sends a tone, the other receives it and
//! its volume is changed. WebRTC's audio device stand-in plays everything
//! received, and whoever looks for an echo gets to hear what's played.

use std::{
    sync::{
        Mutex,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};

use livekit::webrtc::{
    audio_source::native::NativeAudioSource,
    audio_track::RtcAudioTrack,
    ice_candidate::IceCandidate,
    media_stream_track::MediaStreamTrack,
    native::{
        audio_mixer::{AudioMixer, AudioMixerSource},
        microphone,
    },
    peer_connection::{AnswerOptions, OfferOptions, PeerConnection},
    peer_connection_factory::{PeerConnectionFactory, RtcConfiguration, native::PeerConnectionFactoryExt},
    prelude::{AudioFrame, AudioSourceOptions},
};

const RATE: usize = 48_000;
const PITCH: f32 = 440.;

/// How far the tone swings, 32 768 being the most there is.
static LOUDNESS: AtomicU32 = AtomicU32::new(6000);

/// What came out of the speakers.
static PLAYED: Mutex<Vec<f32>> = Mutex::new(Vec::new());

async fn tone(source: NativeAudioSource) {
    let mut phase = 0f32;
    let mut interval = tokio::time::interval(Duration::from_millis(10));
    loop {
        interval.tick().await;
        let samples: Vec<i16> = (0..480)
            .map(|_| {
                phase = (phase + PITCH / RATE as f32) % 1.0;
                ((phase * std::f32::consts::TAU).sin() * LOUDNESS.load(Ordering::Relaxed) as f32) as i16
            })
            .collect();
        let frame = AudioFrame { data: samples.into(), sample_rate: 48_000, num_channels: 1, samples_per_channel: 480 };
        if source.capture_frame(&frame).await.is_err() {
            break;
        }
    }
}

fn trickle(from: &PeerConnection, to: &PeerConnection) {
    let to = to.clone();
    let runtime = tokio::runtime::Handle::current();
    from.on_ice_candidate(Some(Box::new(move |candidate: IceCandidate| {
        let to = to.clone();
        let candidate = IceCandidate::parse(&candidate.sdp_mid(), candidate.sdp_mline_index(), &candidate.candidate())
            .expect("candidate");
        runtime.spawn(async move { to.add_ice_candidate(candidate).await });
    })));
}

/// How much of a tone of that pitch is in it: how far it swings, 1 being the
/// most there is.
fn swing(sound: &[f32], pitch: f32) -> f32 {
    let (sine, cosine) = sound.iter().enumerate().fold((0f64, 0f64), |(sine, cosine), (n, sample)| {
        let angle = n as f64 * f64::from(pitch) / RATE as f64 * std::f64::consts::TAU;
        (sine + f64::from(*sample) * angle.sin(), cosine + f64::from(*sample) * angle.cos())
    });
    (sine.hypot(cosine) * 2. / sound.len() as f64) as f32
}

#[tokio::test(flavor = "multi_thread")]
async fn received_audio_plays_at_the_volume_set() {
    microphone::set_echo_finder(
        |frame, rate| {
            assert_eq!(rate, RATE as u32);
            PLAYED.lock().unwrap().extend(frame);
        },
        |_, _| false,
    );
    let factory = PeerConnectionFactory::default();
    let sender = factory.create_peer_connection(RtcConfiguration::default()).unwrap();
    let receiver = factory.create_peer_connection(RtcConfiguration::default()).unwrap();
    trickle(&sender, &receiver);
    trickle(&receiver, &sender);
    let (tracks, mut received) = tokio::sync::mpsc::unbounded_channel::<RtcAudioTrack>();
    receiver.on_track(Some(Box::new(move |event| {
        if let MediaStreamTrack::Audio(track) = event.track {
            let _ = tracks.send(track);
        }
    })));

    // What's played is only listened to while there may be an echo to take out.
    let options = AudioSourceOptions { echo_cancellation: true, ..Default::default() };
    let source = NativeAudioSource::new(options, 48_000, 1, 100);
    let track = factory.create_audio_track("tone", source.clone());
    sender.add_track(MediaStreamTrack::Audio(track), &["call"]).unwrap();
    tokio::spawn(tone(source));

    let offer = sender.create_offer(OfferOptions::default()).await.unwrap();
    sender.set_local_description(offer.clone()).await.unwrap();
    receiver.set_remote_description(offer).await.unwrap();
    let answer = receiver.create_answer(AnswerOptions::default()).await.unwrap();
    receiver.set_local_description(answer.clone()).await.unwrap();
    sender.set_remote_description(answer).await.unwrap();

    let track = tokio::time::timeout(Duration::from_secs(10), received.recv()).await.unwrap().unwrap();
    let measure = async |volume: f64| {
        track.set_volume(volume);
        tokio::time::sleep(Duration::from_millis(1500)).await;
        PLAYED.lock().unwrap().clear();
        tokio::time::sleep(Duration::from_secs(1)).await;
        let played = std::mem::take(&mut *PLAYED.lock().unwrap());
        // Whole swings of the tone, so nothing else is taken for it.
        played[..played.len() / RATE.div_euclid(40) * RATE.div_euclid(40)].to_vec()
    };
    let sent = 6000. / 32_768.;
    for (volume, wanted) in [(1.0, sent), (0.5, sent / 2.), (2.0, sent * 2.), (0.0, 0.), (1.0, sent)] {
        let swing = swing(&measure(volume).await, PITCH);
        assert!((swing - wanted).abs() < 0.02, "at {volume} it swings by {swing} and not {wanted}");
    }

    // A loud one leaves room for what else plays, and isn't cut off, however
    // much louder it's made: that would add tones that weren't there.
    LOUDNESS.store(28_000, Ordering::Relaxed);
    for volume in [1.0, 2.0] {
        let played = measure(volume).await;
        let most = played.iter().fold(0f32, |most, sample| most.max(sample.abs()));
        assert!((0.5..0.6).contains(&most), "at {volume} it goes up to {most}");
        let added = swing(&played, PITCH * 3.) / swing(&played, PITCH);
        assert!(added < 0.01, "at {volume} {added} of a tone that isn't there");
    }
    sender.close();
    receiver.close();
}

/// A sound as WebRTC hands it over: only half as loud, so that it can be made
/// twice as loud as it came.
struct Track {
    sound: Mutex<Vec<i16>>,
    channels: usize,
}

impl Track {
    fn new(sound: &[f32], channels: usize) -> Self {
        Self { sound: Mutex::new(sound.iter().map(|sample| (sample * 16_384.) as i16).collect()), channels }
    }
}

impl AudioMixerSource for Track {
    fn ssrc(&self) -> i32 {
        1
    }
    fn preferred_sample_rate(&self) -> u32 {
        RATE as u32
    }
    fn get_audio_frame_with_info(&self, sample_rate: u32) -> Option<AudioFrame<'_>> {
        let mut sound = self.sound.lock().unwrap();
        let frame = sound.drain(..self.channels * RATE / 100).collect::<Vec<_>>();
        Some(AudioFrame {
            data: frame.into(),
            sample_rate,
            num_channels: self.channels as u32,
            samples_per_channel: sample_rate / 100,
        })
    }
}

/// `sound` as it's played, a voice in both ears.
fn played(sound: &[f32], channels: usize) -> Vec<f32> {
    let mut mixer = AudioMixer::new();
    mixer.add_source(Track::new(sound, channels));
    let frames = sound.len() / channels / (RATE / 100);
    (0..frames).flat_map(|_| mixer.mix(2).to_vec()).map(|sample| f32::from(sample) / 32_768.).collect()
}

/// Four seconds of a tone for each ear.
fn both_ears(left: f32, right: f32, loudness: f32) -> Vec<f32> {
    let swing = |n: usize, pitch: f32| (n as f32 * pitch / RATE as f32 * std::f32::consts::TAU).sin() * loudness;
    (0..4 * RATE).flat_map(|n| [swing(n, left), swing(n, right)]).collect()
}

#[test]
fn only_a_loud_voice_is_changed() {
    // How much later it comes: 3 ms.
    let late = RATE * 3 / 1000;
    let same = |played: &[f32], sound: &[f32], from: usize| {
        let far = played[from + 2 * late..].iter().zip(&sound[from..]).map(|(a, b)| (a - b).abs()).fold(0., f32::max);
        assert!(far < 1e-3, "{far} apart");
    };
    let voice = |loudness| both_ears(440., 440., loudness).iter().step_by(2).copied().collect::<Vec<_>>();

    same(&played(&voice(0.4), 1), &both_ears(440., 440., 0.4), 0);
    let loud = played(&voice(0.95), 1);
    let most = loud.iter().fold(0f32, |most, sample| most.max(sample.abs()));
    assert!((0.5..0.57).contains(&most), "it goes up to {most}");

    // Music has something else for each ear, and may be as loud as it's made.
    // That's known after half a second, and then it takes a while to get there.
    let music = both_ears(440., 660., 0.95);
    same(&played(&music, 2), &music, 2 * 3 * RATE);
}
