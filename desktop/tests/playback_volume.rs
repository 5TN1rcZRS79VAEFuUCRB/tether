//! The patched WebRTC bindings (third_party/) play a received audio track
//! louder or quieter. Two peer connections in this process: one sends a
//! tone, the other receives it and its volume is changed. WebRTC's audio
//! device stand-in plays everything received, so the level it measures for
//! the track is after the volume.

use std::time::Duration;

use livekit::webrtc::{
    audio_source::native::NativeAudioSource,
    audio_track::RtcAudioTrack,
    ice_candidate::IceCandidate,
    media_stream_track::MediaStreamTrack,
    peer_connection::{AnswerOptions, OfferOptions, PeerConnection},
    peer_connection_factory::{PeerConnectionFactory, RtcConfiguration, native::PeerConnectionFactoryExt},
    prelude::{AudioFrame, AudioSourceOptions},
    stats::RtcStats,
};

async fn tone(source: NativeAudioSource) {
    let mut phase = 0f32;
    let mut interval = tokio::time::interval(Duration::from_millis(10));
    loop {
        interval.tick().await;
        let samples: Vec<i16> = (0..480)
            .map(|_| {
                phase = (phase + 440.0 / 48_000.0) % 1.0;
                ((phase * std::f32::consts::TAU).sin() * 6000.0) as i16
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

/// How loud the received track played over the last stretch, from the
/// receiver's energy counters (RMS, 0 to 1).
async fn level(receiver: &PeerConnection, since: &mut (f64, f64)) -> f64 {
    let (energy, duration) = receiver
        .get_stats()
        .await
        .unwrap()
        .into_iter()
        .find_map(|stats| match stats {
            RtcStats::InboundRtp(inbound) if inbound.stream.kind == "audio" => {
                Some((inbound.inbound.total_audio_energy, inbound.inbound.total_samples_duration))
            }
            _ => None,
        })
        .unwrap_or_default();
    let level = ((energy - since.0) / (duration - since.1).max(1e-9)).sqrt();
    *since = (energy, duration);
    level
}

#[tokio::test(flavor = "multi_thread")]
async fn received_audio_plays_at_the_volume_set() {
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

    let source = NativeAudioSource::new(AudioSourceOptions::default(), 48_000, 1, 100);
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
    let mut since = (0.0, 0.0);
    let mut measure = async |volume: f64| {
        track.set_volume(volume);
        tokio::time::sleep(Duration::from_millis(1500)).await;
        level(&receiver, &mut since).await;
        tokio::time::sleep(Duration::from_secs(2)).await;
        level(&receiver, &mut since).await
    };
    let normal = measure(1.0).await;
    let half = measure(0.5).await;
    let double = measure(2.0).await;
    let silent = measure(0.0).await;
    let again = measure(1.0).await;
    println!("normal {normal:.4}, half {half:.4}, double {double:.4}, silent {silent:.4}, again {again:.4}");
    assert!(normal > 0.05, "the tone arrives: {normal}");
    assert!((half / normal - 0.5).abs() < 0.1, "half as loud: {half} vs {normal}");
    assert!((double / normal - 2.0).abs() < 0.3, "twice as loud: {double} vs {normal}");
    assert!(silent < normal * 0.02, "silent: {silent}");
    assert!((again / normal - 1.0).abs() < 0.1, "back to normal: {again} vs {normal}");
    sender.close();
    receiver.close();
}
