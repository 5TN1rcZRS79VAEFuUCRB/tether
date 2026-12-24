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

use std::{
    fmt::{Debug, Display},
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
};

use libwebrtc::{
    native::packet_trailer::{
        self, PacketTrailerHandler, PublishTimingObserver as RtcPublishTimingObserver,
    },
    prelude::*,
    stats::RtcStats,
};
use livekit_protocol as proto;
use parking_lot::Mutex;
use tokio::sync::broadcast;
use tokio_stream::{wrappers::BroadcastStream, Stream};

use super::TrackInner;
use crate::{prelude::*, rtc_engine::lk_runtime::LkRuntime};

pub use libwebrtc::native::packet_trailer::{PublishTimingEvent, PublishTimingStage};

const PUBLISH_TIMING_BUFFER: usize = 256;

/// A simulcast layer currently configured on a local video publisher.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublishingLayer {
    /// RTP stream identifier for this simulcast layer.
    pub rid: String,
    /// Video quality represented by this simulcast layer.
    pub quality: PublishingLayerQuality,
    /// Whether this simulcast layer is currently being published.
    pub active: bool,
}

/// Video quality for a publishing layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PublishingLayerQuality {
    /// Low video quality.
    Low,
    /// Medium video quality.
    Medium,
    /// High video quality.
    High,
    /// The layer is disabled and not being encoded/sent.
    ///
    /// Mirrors `VideoQuality::OFF` from the LiveKit protocol. In practice this
    /// is not emitted by [`LocalVideoTrack::publishing_layers`] (a disabled
    /// layer is instead reflected by [`PublishingLayer::active`] being
    /// `false`); it exists to fully model the protocol enum and for conversions
    /// to/from it.
    Off,
}

impl From<proto::VideoQuality> for PublishingLayerQuality {
    fn from(quality: proto::VideoQuality) -> Self {
        match quality {
            proto::VideoQuality::Low => Self::Low,
            proto::VideoQuality::Medium => Self::Medium,
            proto::VideoQuality::High => Self::High,
            proto::VideoQuality::Off => Self::Off,
        }
    }
}

impl From<PublishingLayerQuality> for proto::VideoQuality {
    fn from(quality: PublishingLayerQuality) -> Self {
        match quality {
            PublishingLayerQuality::Low => Self::Low,
            PublishingLayerQuality::Medium => Self::Medium,
            PublishingLayerQuality::High => Self::High,
            PublishingLayerQuality::Off => Self::Off,
        }
    }
}

impl Display for PublishingLayerQuality {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Low => write!(f, "low"),
            Self::Medium => write!(f, "medium"),
            Self::High => write!(f, "high"),
            Self::Off => write!(f, "off"),
        }
    }
}

#[derive(Clone)]
pub struct LocalVideoTrack {
    inner: Arc<TrackInner>,
    source: RtcVideoSource,
    packet_trailer_handler: Arc<Mutex<Option<PacketTrailerHandler>>>,
    publish_timing_tx: Arc<Mutex<Option<broadcast::Sender<PublishTimingEvent>>>>,
    /// Last qualities requested by dynacast, re-applied after renegotiation.
    subscribed_qualities: Arc<Mutex<Option<Vec<proto::SubscribedQuality>>>>,
    /// Tether: a single encoding with several sizes in it, as it was published.
    layered: Arc<Mutex<Option<RtpEncodingParameters>>>,
    /// The runtime whose factory created the native track. Its threads must outlive the track,
    /// which can be created before any room exists, e.g. for `RoomOptions::publish_tracks`.
    _runtime: Arc<LkRuntime>,
}

impl Debug for LocalVideoTrack {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LocalVideoTrack")
            .field("sid", &self.sid())
            .field("name", &self.name())
            .field("source", &self.source())
            .finish()
    }
}

/// A stream of native local video publish-pipeline timing events.
pub struct PublishTimingEventStream {
    inner: BroadcastStream<PublishTimingEvent>,
}

impl Stream for PublishTimingEventStream {
    type Item = PublishTimingEvent;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = self.get_mut();
        loop {
            match Pin::new(&mut this.inner).poll_next(cx) {
                Poll::Ready(Some(Ok(event))) => return Poll::Ready(Some(event)),
                Poll::Ready(Some(Err(_))) => continue,
                Poll::Ready(None) => return Poll::Ready(None),
                Poll::Pending => return Poll::Pending,
            }
        }
    }
}

impl LocalVideoTrack {
    pub fn new(name: String, rtc_track: RtcVideoTrack, source: RtcVideoSource) -> Self {
        Self::with_runtime(name, rtc_track, source, LkRuntime::instance())
    }

    fn with_runtime(
        name: String,
        rtc_track: RtcVideoTrack,
        source: RtcVideoSource,
        runtime: Arc<LkRuntime>,
    ) -> Self {
        Self {
            inner: Arc::new(super::new_inner(
                "TR_unknown".to_owned().try_into().unwrap(),
                name,
                TrackKind::Video,
                MediaStreamTrack::Video(rtc_track),
            )),
            source,
            packet_trailer_handler: Arc::new(Mutex::new(None)),
            publish_timing_tx: Arc::new(Mutex::new(None)),
            subscribed_qualities: Arc::new(Mutex::new(None)),
            layered: Arc::new(Mutex::new(None)),
            _runtime: runtime,
        }
    }

    pub fn create_video_track(name: &str, source: RtcVideoSource) -> LocalVideoTrack {
        let runtime = LkRuntime::instance();
        let rtc_track = match source.clone() {
            #[cfg(not(target_arch = "wasm32"))]
            RtcVideoSource::Native(native_source) => {
                use libwebrtc::peer_connection_factory::native::PeerConnectionFactoryExt;
                runtime
                    .pc_factory()
                    .create_video_track(&libwebrtc::native::create_random_uuid(), native_source)
            }
            _ => panic!("unsupported video source"),
        };

        Self::with_runtime(name.to_string(), rtc_track, source, runtime)
    }

    pub fn sid(&self) -> TrackSid {
        self.inner.info.read().sid.clone()
    }

    pub fn name(&self) -> String {
        self.inner.info.read().name.clone()
    }

    pub fn kind(&self) -> TrackKind {
        self.inner.info.read().kind
    }

    pub fn source(&self) -> TrackSource {
        self.inner.info.read().source
    }

    pub fn stream_state(&self) -> StreamState {
        self.inner.info.read().stream_state
    }

    pub fn is_enabled(&self) -> bool {
        self.inner.rtc_track.enabled()
    }

    pub fn enable(&self) {
        self.inner.rtc_track.set_enabled(true);
    }

    pub fn disable(&self) {
        self.inner.rtc_track.set_enabled(false);
    }

    pub fn is_muted(&self) -> bool {
        self.inner.info.read().muted
    }

    pub fn mute(&self) {
        super::set_muted(&self.inner, &Track::LocalVideo(self.clone()), true);
    }

    pub fn unmute(&self) {
        super::set_muted(&self.inner, &Track::LocalVideo(self.clone()), false);
    }

    pub fn rtc_track(&self) -> RtcVideoTrack {
        if let MediaStreamTrack::Video(video) = self.inner.rtc_track.clone() {
            return video;
        }
        unreachable!();
    }

    pub fn is_remote(&self) -> bool {
        false
    }

    pub fn rtc_source(&self) -> RtcVideoSource {
        self.source.clone()
    }

    /// Returns a stream of native local video publish-pipeline timing events.
    ///
    /// Multiple concurrent subscriptions are supported; each call returns an
    /// independent stream that begins with the next event observed after this
    /// call. Slow consumers will silently drop intermediate events when the
    /// internal buffer fills.
    ///
    /// The underlying transformer is allocated lazily on first call. If invoked
    /// before the track is published, instrumentation is enabled at publish time.
    pub fn publish_timing_events(&self) -> PublishTimingEventStream {
        let tx = {
            let mut publish_timing_tx = self.publish_timing_tx.lock();
            if let Some(tx) = publish_timing_tx.as_ref() {
                tx.clone()
            } else {
                let (tx, _) = broadcast::channel(PUBLISH_TIMING_BUFFER);
                *publish_timing_tx = Some(tx.clone());
                tx
            }
        };

        let handler = self.ensure_publish_timing_handler();
        if let Some(handler) = handler {
            self.apply_publish_timing_observer(&handler);
        }

        PublishTimingEventStream { inner: BroadcastStream::new(tx.subscribe()) }
    }

    /// Returns the packet trailer handler associated with this track, if any.
    /// When present on the sender side, callers can store per-frame user
    /// timestamps which will be embedded into encoded frames.
    pub(crate) fn packet_trailer_handler(&self) -> Option<PacketTrailerHandler> {
        self.packet_trailer_handler.lock().clone()
    }

    pub(crate) fn has_publish_timing_subscribers(&self) -> bool {
        self.publish_timing_tx.lock().is_some()
    }

    /// Internal: set the packet trailer handler used for this track.
    pub(crate) fn set_packet_trailer_handler(&self, handler: PacketTrailerHandler) {
        self.apply_publish_timing_observer(&handler);
        *self.packet_trailer_handler.lock() = Some(handler);
    }

    fn ensure_publish_timing_handler(&self) -> Option<PacketTrailerHandler> {
        if let Some(handler) = self.packet_trailer_handler.lock().clone() {
            return Some(handler);
        }

        let transceiver = self.transceiver()?;
        let handler = packet_trailer::create_sender_handler(
            LkRuntime::instance().pc_factory(),
            &transceiver.sender(),
        );
        handler.set_enabled(false);
        self.set_packet_trailer_handler(handler.clone());

        #[cfg(not(target_arch = "wasm32"))]
        if let RtcVideoSource::Native(ref native_source) = self.rtc_source() {
            native_source.set_packet_trailer_handler(handler.clone());
        }

        Some(handler)
    }

    fn apply_publish_timing_observer(&self, handler: &PacketTrailerHandler) {
        let tx = self.publish_timing_tx.lock().clone();
        let observer = tx.map(|tx| {
            Arc::new(move |event: PublishTimingEvent| {
                let _ = tx.send(event);
            }) as RtcPublishTimingObserver
        });
        handler.set_publish_timing_observer(observer);
    }

    pub async fn get_stats(&self) -> RoomResult<Vec<RtcStats>> {
        super::local_track::get_stats(&self.inner).await
    }

    pub(crate) fn on_muted(&self, f: impl Fn(Track) + Send + 'static) {
        self.inner.events.lock().muted.replace(Box::new(f));
    }

    pub(crate) fn on_unmuted(&self, f: impl Fn(Track) + Send + 'static) {
        self.inner.events.lock().unmuted.replace(Box::new(f));
    }

    pub(crate) fn transceiver(&self) -> Option<RtpTransceiver> {
        self.inner.info.read().transceiver.clone()
    }

    pub(crate) fn set_transceiver(&self, transceiver: Option<RtpTransceiver>) {
        // clear subscribed qualities on unpublish
        if transceiver.is_none() {
            *self.subscribed_qualities.lock() = None;
            *self.layered.lock() = None;
        }
        self.inner.info.write().transceiver = transceiver;
    }

    pub(crate) fn update_info(&self, info: proto::TrackInfo) {
        super::update_info(&self.inner, &Track::LocalVideo(self.clone()), info);
    }

    /// Returns a snapshot of each simulcast layer's RID, quality, and active state.
    /// Useful for diagnostics / HUD display.
    /// Returns an empty vec if no transceiver is set, or if the sender has no encodings yet.
    pub fn publishing_layers(&self) -> Vec<PublishingLayer> {
        let Some(transceiver) = self.transceiver() else {
            log::debug!("dynacast: no transceiver, returning empty layers");
            return Vec::new();
        };
        let params = transceiver.sender().parameters();
        params
            .encodings
            .iter()
            .map(|e| {
                let quality = crate::options::video_quality_for_rid_or_default(&e.rid);
                PublishingLayer { rid: e.rid.clone(), quality: quality.into(), active: e.active }
            })
            .collect()
    }

    /// Toggle simulcast encoding layers on/off based on subscriber demand.
    /// Used by dynacast: the SFU tells us which quality levels are needed,
    /// and we set `encoding.active` accordingly on the RTP sender.
    pub(crate) fn set_publishing_layers(
        &self,
        qualities: &[proto::SubscribedQuality],
    ) -> RoomResult<()> {
        merge_qualities(self.subscribed_qualities.lock().get_or_insert_with(Vec::new), qualities);
        self.apply_publishing_layers(qualities)
    }

    /// Re-applies the last dynacast qualities, since renegotiation re-enables paused layers.
    pub(crate) fn refresh_publishing_layers(&self) -> RoomResult<()> {
        let Some(qualities) = self.subscribed_qualities.lock().clone() else {
            return Ok(());
        };
        self.apply_publishing_layers(&qualities)
    }

    fn apply_publishing_layers(&self, qualities: &[proto::SubscribedQuality]) -> RoomResult<()> {
        let transceiver = self.transceiver().ok_or_else(|| {
            RoomError::Internal("cannot set publishing layers: no transceiver".into())
        })?;

        let sender = transceiver.sender();
        let mut params = sender.parameters();

        if params.encodings.is_empty() {
            log::debug!("dynacast: no sender encodings available, ignoring quality update");
            return Ok(());
        }

        // Tether: a single encoding with several sizes in it drops the ones
        // nobody watches, where LiveKit would only turn it on or off.
        if let [encoding] = params.encodings.as_mut_slice() {
            if encoding.scalability_mode.as_deref().is_some_and(|mode| layered_mode(mode).is_some())
                || self.layered.lock().is_some()
            {
                let full = self.layered.lock().get_or_insert_with(|| encoding.clone()).clone();
                let all = self.subscribed_qualities.lock().clone();
                let wanted = layered_encoding(&full, all.as_deref().unwrap_or(qualities));
                if encoding.active == wanted.active
                    && encoding.scalability_mode == wanted.scalability_mode
                {
                    return Ok(());
                }
                encoding.active = wanted.active;
                encoding.scalability_mode = wanted.scalability_mode;
                encoding.scale_resolution_down_by = wanted.scale_resolution_down_by;
                encoding.max_bitrate = wanted.max_bitrate;
                return sender.set_parameters(params).map_err(|e| {
                    RoomError::Internal(format!("failed to set sender parameters: {}", e))
                });
            }
        }

        let mut changed = false;
        for encoding in &mut params.encodings {
            // The SFU addresses layers by spatial index (0 = Low), so a
            // single rid-less encoding is addressed as Low, not High.
            let rid = if encoding.rid.is_empty() { "q" } else { encoding.rid.as_str() };
            let quality = crate::options::video_quality_for_rid_or_default(rid);

            // A quality missing from the update is left untouched.
            let Some(subscribed) = qualities.iter().find(|q| q.quality == quality as i32) else {
                continue;
            };

            if encoding.active != subscribed.enabled {
                changed = true;
                encoding.active = subscribed.enabled;
            }
        }

        let layers: Vec<String> = params
            .encodings
            .iter()
            .map(|e| {
                let quality = crate::options::video_quality_for_rid_or_default(&e.rid);
                let state = if e.active { "ON" } else { "off" };
                format!("{}({:?})={}", e.rid, quality, state)
            })
            .collect();

        if changed {
            sender.set_parameters(params).map_err(|e| {
                RoomError::Internal(format!("failed to set sender parameters: {}", e))
            })?;
            log::debug!("dynacast: layers changed -> [{}]", layers.join(", "));
        } else {
            log::debug!("dynacast: layers unchanged [{}]", layers.join(", "));
        }

        Ok(())
    }

    /// Applies publishing-layer quality state for end-to-end tests.
    #[doc(hidden)]
    #[cfg(feature = "__lk-e2e-test")]
    pub fn set_publishing_layers_for_test(
        &self,
        qualities: &[(PublishingLayerQuality, bool)],
    ) -> RoomResult<()> {
        let qualities: Vec<proto::SubscribedQuality> = qualities
            .iter()
            .map(|(quality, enabled)| proto::SubscribedQuality {
                quality: proto::VideoQuality::from(*quality) as i32,
                enabled: *enabled,
            })
            .collect();
        self.set_publishing_layers(&qualities)
    }
}

/// The sizes, frame rates and suffix of a scalability mode with several sizes, e.g. "L3T2_KEY".
fn layered_mode(mode: &str) -> Option<(u32, u32, &str)> {
    let (sizes, rest) = mode.strip_prefix('L')?.split_once('T')?;
    let (rates, suffix) = rest.split_at(rest.find('_').unwrap_or(rest.len()));
    let (sizes, rates) = (sizes.parse().ok()?, rates.parse().ok()?);
    (sizes > 1).then_some((sizes, rates, suffix))
}

/// `full`, an encoding with several sizes in it, without the sizes above the biggest one wanted.
/// The ones that stay keep their size and number, so the SFU needn't know.
fn layered_encoding(
    full: &RtpEncodingParameters,
    qualities: &[proto::SubscribedQuality],
) -> RtpEncodingParameters {
    let mut encoding = full.clone();
    let wanted = |quality: proto::VideoQuality| {
        // One that's never been mentioned counts as wanted.
        qualities.iter().find(|q| q.quality == quality as i32).map_or(true, |q| q.enabled)
    };
    let above = if wanted(proto::VideoQuality::High) {
        0
    } else if wanted(proto::VideoQuality::Medium) {
        1
    } else if wanted(proto::VideoQuality::Low) {
        2
    } else {
        encoding.active = false;
        return encoding;
    };
    let Some((sizes, rates, suffix)) = full.scalability_mode.as_deref().and_then(layered_mode)
    else {
        return encoding;
    };
    let left = sizes.saturating_sub(above).max(1);
    let dropped = sizes - left;
    if dropped > 0 {
        let suffix = if left > 1 { suffix } else { "" };
        encoding.scalability_mode = Some(format!("L{left}T{rates}{suffix}"));
        encoding.scale_resolution_down_by =
            Some(full.scale_resolution_down_by.unwrap_or(1.0) * f64::from(1u32 << dropped));
        encoding.max_bitrate = full.max_bitrate.map(|most| most / 3u64.pow(dropped));
    }
    encoding
}

/// Merges `update` into `cached` by quality, leaving qualities missing from an update untouched.
fn merge_qualities(
    cached: &mut Vec<proto::SubscribedQuality>,
    update: &[proto::SubscribedQuality],
) {
    for quality in update {
        match cached.iter_mut().find(|q| q.quality == quality.quality) {
            Some(existing) => existing.enabled = quality.enabled,
            None => cached.push(*quality),
        }
    }
}

#[cfg(test)]
mod tests {
    use libwebrtc::{prelude::VideoResolution, video_source::native::NativeVideoSource};

    use super::*;

    /// A track created before any room exists must keep its runtime, so the room reuses it
    /// instead of a new one whose threads the track does not belong to.
    #[cfg(not(target_arch = "wasm32"))]
    #[tokio::test]
    async fn track_keeps_the_runtime_that_created_it() {
        let source = NativeVideoSource::new(VideoResolution { width: 16, height: 16 }, false);
        let track = LocalVideoTrack::create_video_track("video", RtcVideoSource::Native(source));
        assert!(Arc::ptr_eq(&track._runtime, &LkRuntime::instance()));
    }

    fn quality(quality: proto::VideoQuality, enabled: bool) -> proto::SubscribedQuality {
        proto::SubscribedQuality { quality: quality as i32, enabled }
    }

    /// Tether: what's sent of an encoding with several sizes follows what's watched.
    #[test]
    fn a_layered_encoding_drops_the_sizes_nobody_watches() {
        use proto::VideoQuality::{High, Low, Medium};
        let full = RtpEncodingParameters {
            max_bitrate: Some(9_000),
            scalability_mode: Some("L3T2_KEY".into()),
            ..Default::default()
        };
        let sent = |low, medium, high| {
            let qualities = [quality(Low, low), quality(Medium, medium), quality(High, high)];
            let e = layered_encoding(&full, &qualities);
            (e.active, e.scalability_mode.unwrap(), e.scale_resolution_down_by, e.max_bitrate)
        };
        assert_eq!(sent(true, true, true), (true, "L3T2_KEY".into(), None, Some(9_000)));
        assert_eq!(sent(false, false, true), (true, "L3T2_KEY".into(), None, Some(9_000)));
        assert_eq!(sent(true, true, false), (true, "L2T2_KEY".into(), Some(2.0), Some(3_000)));
        assert_eq!(sent(true, false, false), (true, "L1T2".into(), Some(4.0), Some(1_000)));
        assert!(!sent(false, false, false).0);
        assert!(layered_encoding(&full, &[]).active);
        assert_eq!(layered_mode("L1T3"), None);
        assert_eq!(layered_mode("L2T3"), Some((2, 3, "")));
    }

    #[test]
    fn merge_qualities_keeps_earlier_layers() {
        let mut cached = Vec::new();
        merge_qualities(&mut cached, &[quality(proto::VideoQuality::Medium, false)]);
        merge_qualities(&mut cached, &[quality(proto::VideoQuality::High, false)]);
        merge_qualities(&mut cached, &[quality(proto::VideoQuality::Medium, true)]);
        assert_eq!(
            cached,
            [quality(proto::VideoQuality::Medium, true), quality(proto::VideoQuality::High, false)]
        );
    }
}
