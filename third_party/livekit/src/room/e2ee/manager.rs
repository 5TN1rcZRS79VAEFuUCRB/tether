// Copyright 2025 LiveKit, Inc.
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

use std::{collections::HashMap, sync::Arc};

use libwebrtc::{
    media_stream_track::MediaStreamTrack,
    native::{
        frame_cryptor::{
            DataPacketCryptor, EncryptedPacket, EncryptionAlgorithm, EncryptionState, FrameCryptor,
        },
        packet_trailer,
    },
    rtp_receiver::RtpReceiver,
    rtp_sender::RtpSender,
    rtp_transceiver::{RtpTransceiver, RtpTransceiverDirection},
};
use livekit_protocol::PacketTrailerFeature;
use parking_lot::Mutex;

use super::{key_provider::KeyProvider, EncryptionType};
use crate::{
    e2ee::E2eeOptions,
    id::{ParticipantIdentity, TrackSid},
    participant::{LocalParticipant, RemoteParticipant},
    prelude::{LocalTrack, LocalTrackPublication, RemoteTrack, RemoteTrackPublication},
    rtc_engine::lk_runtime::LkRuntime,
};
use std::fmt::Debug;

type StateChangedHandler = Box<dyn Fn(ParticipantIdentity, EncryptionState) + Send>;

fn has_packet_trailer_features(features: &[i32]) -> bool {
    features.iter().any(|f| {
        *f == PacketTrailerFeature::PtfUserTimestamp as i32
            || *f == PacketTrailerFeature::PtfFrameId as i32
            || *f == PacketTrailerFeature::PtfUserData as i32
    })
}

fn needs_video_receiver_packet_trailer_handler(features: &[i32]) -> bool {
    has_packet_trailer_features(features)
}

/// Tether: a part of the connection in which others' tracks arrive, one after the other, and what
/// decrypts them there.
struct Place {
    transceiver: RtpTransceiver,
    frame_cryptor: FrameCryptor,
    arriving: Arc<Mutex<Arriving>>,
}

/// Tether: whose track arrives there, once that's known, and how its decryption goes.
#[derive(Default)]
struct Arriving {
    identity: Option<ParticipantIdentity>,
    state: Option<EncryptionState>,
}

struct ManagerInner {
    options: Option<E2eeOptions>, // If Some, it means the e2ee was initialized
    enabled: bool,                // Used to enable/disable e2ee
    dc_encryption_enabled: bool,
    frame_cryptors: HashMap<(ParticipantIdentity, TrackSid), FrameCryptor>,
    /// Tether: of tracks that travel with the join request, by what they're called here.
    early: HashMap<String, (RtpTransceiver, FrameCryptor)>,
    /// Tether: where others' tracks arrive.
    places: Vec<Place>,
    data_packet_cryptor: Option<DataPacketCryptor>,
}

#[derive(Clone)]
pub struct E2eeManager {
    inner: Arc<Mutex<ManagerInner>>,
    state_changed: Arc<Mutex<Option<StateChangedHandler>>>,
}

impl E2eeManager {
    /// E2eeOptions is an optional parameter. We may support to reconfigure e2ee after connect in
    /// the future.
    pub(crate) fn new(options: Option<E2eeOptions>, with_dc_encryption: bool) -> Self {
        // Create DataPacketCryptor whenever E2EE options are available
        // This allows for decryption even if we're not encrypting our own data
        let data_packet_cryptor = options.as_ref().map(|opts| {
            DataPacketCryptor::new(EncryptionAlgorithm::AesGcm, opts.key_provider.handle.clone())
        });

        Self {
            inner: Arc::new(Mutex::new(ManagerInner {
                enabled: options.is_some(), // Enabled by default if options is provided
                dc_encryption_enabled: options.is_some() && with_dc_encryption,
                options,
                frame_cryptors: HashMap::new(),
                early: HashMap::new(),
                places: Vec::new(),
                data_packet_cryptor,
            })),
            state_changed: Default::default(),
        }
    }

    pub(crate) fn cleanup(&self) {
        let mut inner = self.inner.lock();
        for cryptor in inner.frame_cryptors.values() {
            cryptor.set_enabled(false);
        }
        inner.frame_cryptors.clear();
        inner.early.clear();
        inner.places.clear();
    }

    /// Register to e2ee state changes
    /// Used by the room to dispatch the event to the room dispatcher
    pub(crate) fn on_state_changed(
        &self,
        handler: impl Fn(ParticipantIdentity, EncryptionState) + Send + 'static,
    ) {
        *self.state_changed.lock() = Some(Box::new(handler));
    }

    pub(crate) fn initialized(&self) -> bool {
        self.inner.lock().options.is_some()
    }

    pub(crate) fn on_track_subscribed(
        &self,
        track: RemoteTrack,
        publication: RemoteTrackPublication,
        participant: RemoteParticipant,
    ) {
        let identity = participant.identity();
        let transceiver = track.transceiver().unwrap();
        let receiver = transceiver.receiver();
        let mut packet_trailer_handler = None;

        let needs_packet_trailer_handler = needs_video_receiver_packet_trailer_handler(
            &publication.proto_info().packet_trailer_features,
        );

        if let RemoteTrack::Video(video_track) = &track {
            if needs_packet_trailer_handler {
                let handler = packet_trailer::create_receiver_handler(
                    LkRuntime::instance().pc_factory(),
                    &receiver,
                );
                video_track.set_packet_trailer_handler(handler.clone());
                packet_trailer_handler = Some(handler);
                log::info!(
                    "attached packet_trailer handler for subscribed track {} from {}",
                    publication.sid(),
                    identity,
                );
            } else {
                log::debug!(
                    "skipping packet_trailer handler for subscribed track {} from {} without advertised packet trailer support",
                    publication.sid(),
                    identity,
                );
            }
        }

        if !self.initialized() || publication.encryption_type() == EncryptionType::None {
            return;
        }

        // Tether: it has been decrypted since its first packet.
        let frame_cryptor = match self.arrives(&transceiver, &identity) {
            Some(frame_cryptor) if packet_trailer_handler.is_none() => frame_cryptor,
            _ => {
                let frame_cryptor = self.setup_rtp_receiver(&identity, receiver);
                if let Some(handler) = packet_trailer_handler.as_ref() {
                    frame_cryptor.set_packet_trailer_handler(handler);
                }
                self.setup_cryptor(&frame_cryptor);
                frame_cryptor
            }
        };

        let mut inner = self.inner.lock();
        inner.frame_cryptors.insert((identity, publication.sid()), frame_cryptor.clone());
    }

    pub(crate) fn on_local_track_published(
        &self,
        track: LocalTrack,
        publication: LocalTrackPublication,
        participant: LocalParticipant,
    ) {
        let identity = participant.identity();
        let transceiver = track.transceiver().unwrap();

        let packet_trailer_handler = if let LocalTrack::Video(video_track) = &track {
            let handler = video_track.packet_trailer_handler();
            if handler.is_some() {
                log::info!(
                    "packet_trailer enabled for published track {} from {}",
                    publication.sid(),
                    identity,
                );
            } else {
                log::info!(
                    "packet_trailer not enabled for published track {} from {}",
                    publication.sid(),
                    identity,
                );
            }
            handler
        } else {
            None
        };

        if !self.initialized() || publication.encryption_type() == EncryptionType::None {
            return;
        }

        // Tether: it may be encrypted already. If it's been published anew since then, on another
        // connection, it isn't.
        let early = self.inner.lock().early.remove(&track.rtc_track().id());
        let early = early.filter(|(before, _)| before.is(&transceiver)).map(|(_, cryptor)| cryptor);
        let frame_cryptor =
            early.unwrap_or_else(|| self.setup_rtp_sender(&identity, transceiver.sender()));
        if let Some(handler) = packet_trailer_handler.as_ref() {
            frame_cryptor.set_packet_trailer_handler(handler);
        }
        self.setup_cryptor(&frame_cryptor);

        let mut inner = self.inner.lock();
        inner.frame_cryptors.insert((identity, publication.sid()), frame_cryptor.clone());
    }

    /// Tether: whether tracks can be encrypted before the server has let us in.
    pub(crate) fn encrypts_early(&self) -> bool {
        self.inner.lock().options.as_ref().is_some_and(|options| options.ourselves.is_some())
    }

    /// Tether: what goes out through this is encrypted from the first frame on. To be called
    /// before its connection has been offered to anybody.
    pub(crate) fn encrypt_early(&self, track: &LocalTrack, transceiver: &RtpTransceiver) {
        let ourselves = |options: &E2eeOptions| options.ourselves.clone();
        let Some((identity, index)) = self.inner.lock().options.as_ref().and_then(ourselves) else {
            return;
        };
        let frame_cryptor = self.setup_rtp_sender(&identity, transceiver.sender());
        frame_cryptor.set_key_index(index);
        let early = (transceiver.clone(), frame_cryptor);
        self.inner.lock().early.insert(track.rtc_track().id(), early);
    }

    /// Tether: whatever comes in through these is decrypted from its first packet on, before it's
    /// known whose it is. The server sends it along with its answer, and as long as nothing
    /// decrypts it, it's played as it is: a burst of noise. What isn't encrypted at all isn't
    /// played either. To be told all of a connection's, each time that it has got new ones and
    /// before the server knows of them.
    pub(crate) fn decrypt_early(&self, transceivers: &[RtpTransceiver]) {
        if !self.encrypts_early() {
            return;
        }
        // Those of a connection that's been lost.
        let stays = |place: &Place| transceivers.iter().any(|one| one.is(&place.transceiver));
        self.inner.lock().places.retain(stays);
        for transceiver in transceivers {
            if transceiver.direction() != RtpTransceiverDirection::RecvOnly
                || self.inner.lock().places.iter().any(|place| place.transceiver.is(transceiver))
            {
                continue;
            }
            let receiver = transceiver.receiver();
            // Nobody has said yet how loud it's to be, or whether at all. It's switched on as
            // soon as it's known whose it is.
            if let Some(MediaStreamTrack::Audio(track)) = receiver.track() {
                track.set_enabled(false);
            }
            // They all have the same key.
            let frame_cryptor = self.setup_rtp_receiver(&"anybody".to_owned().into(), receiver);
            let arriving = Arc::new(Mutex::new(Arriving::default()));
            let (its_place, state_changed) = (arriving.clone(), self.state_changed.clone());
            frame_cryptor.on_state_change(Some(Box::new(move |_, state| {
                // That's only a packet that came late, after the end of its track.
                if state == EncryptionState::InternalError {
                    return;
                }
                let identity = {
                    let mut arriving = its_place.lock();
                    arriving.state = Some(state);
                    arriving.identity.clone()
                };
                if let (Some(identity), Some(state_changed)) =
                    (identity, state_changed.lock().as_ref())
                {
                    state_changed(identity, state);
                }
            })));
            let place = Place { transceiver: transceiver.clone(), frame_cryptor, arriving };
            self.inner.lock().places.push(place);
        }
    }

    /// Tether: it's known now whose track arrives there.
    fn arrives(
        &self,
        transceiver: &RtpTransceiver,
        identity: &ParticipantIdentity,
    ) -> Option<FrameCryptor> {
        let (frame_cryptor, state) = {
            let inner = self.inner.lock();
            let place = inner.places.iter().find(|place| place.transceiver.is(transceiver))?;
            let mut arriving = place.arriving.lock();
            arriving.identity = Some(identity.clone());
            (place.frame_cryptor.clone(), arriving.state)
        };
        if let (Some(state), Some(state_changed)) = (state, self.state_changed.lock().as_ref()) {
            state_changed(identity.clone(), state);
        }
        Some(frame_cryptor)
    }

    fn setup_cryptor(&self, frame_cryptor: &FrameCryptor) {
        let state_changed = self.state_changed.clone();
        frame_cryptor.on_state_change(Some(Box::new(move |participant_identity, state| {
            if let Some(state_changed) = state_changed.lock().as_ref() {
                state_changed(participant_identity.into(), state);
            }
        })));
    }

    /// Called by the room
    pub(crate) fn on_local_track_unpublished(
        &self,
        publication: LocalTrackPublication,
        participant: LocalParticipant,
    ) {
        self.remove_frame_cryptor(participant.identity(), publication.sid());
    }

    /// Called by the room
    pub(crate) fn on_track_unsubscribed(
        &self,
        track: RemoteTrack,
        publication: RemoteTrackPublication,
        participant: RemoteParticipant,
    ) {
        // Tether: somebody else's may be the next in the same place.
        if let Some(transceiver) = track.transceiver() {
            let inner = self.inner.lock();
            for place in inner.places.iter().filter(|place| place.transceiver.is(&transceiver)) {
                *place.arriving.lock() = Arriving::default();
            }
        }
        self.remove_frame_cryptor(participant.identity(), publication.sid());
    }

    pub fn frame_cryptors(&self) -> HashMap<(ParticipantIdentity, TrackSid), FrameCryptor> {
        self.inner.lock().frame_cryptors.clone()
    }

    pub fn enabled(&self) -> bool {
        self.inner.lock().enabled && self.initialized()
    }

    pub fn is_dc_encryption_enabled(&self) -> bool {
        self.inner.lock().dc_encryption_enabled
    }

    pub fn set_enabled(&self, enabled: bool) {
        let mut inner = self.inner.lock();
        if inner.enabled == enabled {
            return;
        }

        inner.enabled = enabled;
        for (_, cryptor) in inner.frame_cryptors.iter() {
            cryptor.set_enabled(enabled);
        }
        for place in &inner.places {
            place.frame_cryptor.set_enabled(enabled);
        }
    }

    pub fn key_provider(&self) -> Option<KeyProvider> {
        let inner = self.inner.lock();
        inner.options.as_ref().map(|opts| opts.key_provider.clone())
    }

    pub fn encryption_type(&self) -> EncryptionType {
        let inner = self.inner.lock();
        inner.options.as_ref().map(|opts| opts.encryption_type).unwrap_or(EncryptionType::None)
    }

    fn setup_rtp_sender(
        &self,
        participant_identity: &ParticipantIdentity,
        sender: RtpSender,
    ) -> FrameCryptor {
        let inner = self.inner.lock();
        let options = inner.options.as_ref().unwrap();

        let frame_cryptor = FrameCryptor::new_for_rtp_sender(
            LkRuntime::instance().pc_factory(),
            participant_identity.to_string(),
            EncryptionAlgorithm::AesGcm,
            options.key_provider.handle.clone(),
            sender,
        );
        frame_cryptor.set_enabled(inner.enabled);
        frame_cryptor
    }

    fn setup_rtp_receiver(
        &self,
        participant_identity: &ParticipantIdentity,
        receiver: RtpReceiver,
    ) -> FrameCryptor {
        let inner = self.inner.lock();
        let options = inner.options.as_ref().unwrap();

        let frame_cryptor = FrameCryptor::new_for_rtp_receiver(
            LkRuntime::instance().pc_factory(),
            participant_identity.to_string(),
            EncryptionAlgorithm::AesGcm,
            options.key_provider.handle.clone(),
            receiver,
        );
        frame_cryptor.set_enabled(inner.enabled);
        frame_cryptor
    }

    fn remove_frame_cryptor(&self, participant_identity: ParticipantIdentity, track_sid: TrackSid) {
        log::debug!("removing frame cryptor for {}", participant_identity);

        let mut inner = self.inner.lock();
        inner.frame_cryptors.remove(&(participant_identity, track_sid));
    }

    /// Decrypt data received from a data channel
    pub(crate) fn decrypt_data(
        &self,
        data: Vec<u8>,
        iv: Vec<u8>,
        key_index: u32,
        participant_identity: &str,
    ) -> Option<Vec<u8>> {
        let inner = self.inner.lock();

        let data_packet_cryptor = inner.data_packet_cryptor.as_ref()?;

        let encrypted_packet = EncryptedPacket { data, iv, key_index };
        match data_packet_cryptor.decrypt(participant_identity, &encrypted_packet) {
            Ok(decrypted_data) => Some(decrypted_data),
            Err(e) => {
                log::warn!("handle_encrypted_data error: {}", e);
                None
            }
        }
    }

    /// Encrypt data for transmission over a data channel
    pub(crate) fn encrypt_data(
        &self,
        data: Vec<u8>,
        participant_identity: &ParticipantIdentity,
        key_index: u32,
    ) -> Result<EncryptedPacket, Box<dyn std::error::Error>> {
        let inner = self.inner.lock();

        let data_packet_cryptor =
            inner.data_packet_cryptor.as_ref().ok_or("DataPacketCryptor is not initialized")?;

        data_packet_cryptor.encrypt(participant_identity.as_str(), key_index, &data)
    }
}

impl Debug for E2eeManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("E2eeManager")
            .field("enabled", &self.inner.lock().enabled)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn receiver_packet_trailer_handler_is_skipped_without_features() {
        assert!(!needs_video_receiver_packet_trailer_handler(&[]));
    }

    #[test]
    fn receiver_packet_trailer_handler_is_needed_for_user_timestamp() {
        let features = [PacketTrailerFeature::PtfUserTimestamp as i32];

        assert!(needs_video_receiver_packet_trailer_handler(&features));
    }

    #[test]
    fn receiver_packet_trailer_handler_is_needed_for_frame_id() {
        let features = [PacketTrailerFeature::PtfFrameId as i32];

        assert!(needs_video_receiver_packet_trailer_handler(&features));
    }

    #[test]
    fn receiver_packet_trailer_handler_is_needed_for_user_data() {
        let features = [PacketTrailerFeature::PtfUserData as i32];

        assert!(needs_video_receiver_packet_trailer_handler(&features));
    }
}
