package xyz.t3500000.tether.calls

import android.app.Application
import android.content.pm.ApplicationInfo
import android.graphics.Bitmap
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.os.SystemClock
import android.util.Log
import android.view.TextureView
import android.view.View
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntRect
import androidx.compose.ui.unit.IntSize
import io.livekit.android.annotations.Beta
import io.livekit.android.room.Room
import io.livekit.android.room.participant.AudioTrackPublishOptions
import io.livekit.android.room.participant.ConnectionQuality
import io.livekit.android.room.participant.RemoteParticipant
import io.livekit.android.room.track.LocalAudioTrack
import io.livekit.android.room.track.LocalTrackPublication
import io.livekit.android.room.track.RemoteTrackPublication
import io.livekit.android.room.track.Track
import io.livekit.android.room.track.VideoQuality
import io.livekit.android.room.track.VideoTrack
import kotlin.coroutines.resume
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.async
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import livekit.org.webrtc.PeerConnection
import livekit.org.webrtc.RTCStats
import livekit.org.webrtc.RTCStatsCollectorCallback
import livekit.org.webrtc.RTCStatsReport
import xyz.t3500000.tether.core.CallAsk
import xyz.t3500000.tether.core.CallConnection
import xyz.t3500000.tether.core.CallCounters
import xyz.t3500000.tether.core.CallSize
import xyz.t3500000.tether.core.CallSound
import xyz.t3500000.tether.core.CallSource
import xyz.t3500000.tether.core.CallTrack
import xyz.t3500000.tether.core.CallWatch
import xyz.t3500000.tether.core.CallWord

/** Where the videos of a call are on screen, and how big. For the main thread. */
object Shown {
    /**
     * Tells the video's shape, once it's known, how long the picture's shorter
     * side is in there, and where it's to be seen if the view goes on beyond that.
     */
    private class Place(val view: View, val shape: () -> Float?, val side: () -> Int, val seen: (() -> IntRect?)?)

    private val places = mutableMapOf<VideoTrack, List<Place>>()

    /** One has come into sight, or is shown in another size. */
    val changes = Channel<Unit>(Channel.CONFLATED)

    fun changed() {
        changes.trySend(Unit)
    }

    /** Until what it returns is called. */
    fun add(track: VideoTrack, view: View, shape: () -> Float?, seen: (() -> IntRect?)? = null, side: () -> Int): () -> Unit {
        val place = Place(view, shape, side, seen)
        places[track] = places[track].orEmpty() + place
        val resized = View.OnLayoutChangeListener { _, _, _, _, _, _, _, _, _ -> changed() }
        view.addOnLayoutChangeListener(resized)
        changed()
        return {
            view.removeOnLayoutChangeListener(resized)
            val left = places[track].orEmpty() - place
            if (left.isEmpty()) places.remove(track) else places[track] = left
        }
    }

    private fun shown(track: VideoTrack) = places[track]?.lastOrNull { it.view.isShown }

    /** Its width over its height, as far as it's known where it's shown. */
    fun shape(track: VideoTrack): Float? = places[track]?.firstNotNullOfOrNull { it.shape() }

    /** Where it's shown in Tether's window. */
    fun place(track: VideoTrack): IntRect? {
        val place = shown(track) ?: return null
        place.seen?.let { return it() }
        val view = place.view
        val at = IntArray(2).also(view::getLocationInWindow)
        return IntRect(IntOffset(at[0], at[1]), IntSize(view.width, view.height))
    }

    /** The last pictures of what was to be seen, for when it's shown again, there or somewhere else. */
    private var kept = emptyMap<VideoTrack, Bitmap>()

    /** What's to be seen now is about to go. */
    fun keep() {
        kept = kept + places.keys.mapNotNull { track -> view(track)?.let { track to it } }
    }

    fun forget() {
        kept = emptyMap()
    }

    /** There's a picture of it already. */
    fun has(track: VideoTrack) = shown(track) != null || track in kept

    /** What's to be seen of it just now, or was at last. */
    fun picture(track: VideoTrack): Bitmap? = view(track) ?: kept[track]

    private fun view(track: VideoTrack, most: Int = 960): Bitmap? {
        val view = shown(track)?.view as? TextureView ?: return null
        val part = minOf(1f, most / maxOf(view.width, view.height, 1).toFloat())
        val (width, height) = (view.width * part).toInt() to (view.height * part).toInt()
        return if (view.isAvailable && width > 0 && height > 0) view.getBitmap(width, height) else null
    }

    /**
     * Those whose first picture is waited for, to know their shape: until then there's no room for them anywhere. If
     * they counted as not to be seen, the server would be told to stop sending them, and that picture would never come.
     */
    var awaited = emptySet<VideoTrack>()
        set(value) {
            field = value
            changed()
        }

    /** How big it's shown at most, in pixels on its shorter side; 0 if nobody sees it. */
    fun side(track: VideoTrack): Int {
        val side = places[track].orEmpty().filter { it.view.isShown }.maxOfOrNull { it.side() } ?: 0
        return if (side == 0 && track in awaited) 1080 else side
    }
}

/** What WebRTC calls the network the phone uses. A VPN is one of its own there. */
fun kindOfNetwork(has: (Int) -> Boolean): PeerConnection.AdapterType = when {
    has(NetworkCapabilities.TRANSPORT_VPN) -> PeerConnection.AdapterType.VPN
    has(NetworkCapabilities.TRANSPORT_WIFI) -> PeerConnection.AdapterType.WIFI
    has(NetworkCapabilities.TRANSPORT_ETHERNET) -> PeerConnection.AdapterType.ETHERNET
    has(NetworkCapabilities.TRANSPORT_CELLULAR) -> PeerConnection.AdapterType.CELLULAR
    // No preference. It can't take null.
    else -> PeerConnection.AdapterType.UNKNOWN
}

/**
 * Looks after what comes in during a call, as the core says: videos no bigger
 * than they're shown and than the connection can take, so that the voices
 * come through; anew what has stopped for good; and a word about what can't
 * be decrypted. Where there's no room for whole voices either, your own goes
 * out smaller, and the others are asked for smaller ones. And after
 * [connection], which way it goes.
 */
class Incoming(
    private val app: Application,
    private val scope: CoroutineScope,
    private val call: Call,
    private val room: Room,
    private val connection: PeerConnection.RTCConfiguration,
    /** What there's to do while nothing comes from the server, or once it does again; and when it won't any more. */
    private val quiet: (Boolean) -> Unit,
    private val gone: () -> Unit,
) {
    private val watch = CallWatch()
    private val network = app.getSystemService(ConnectivityManager::class.java)
    private val debug = app.applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE != 0

    /** Whether to look again right away, and not only now and then. */
    private var soon = true

    /** Whether the call still goes on, once the phone is in it. */
    private var pulse: Pulse? = null

    /** The last word to the others, as long as it's on its way. */
    private var saying: Job? = null

    /**
     * When the phone gets into another network, Android closes what went over
     * the old one, and LiveKit connects anew at once. But WebRTC held on to a
     * Wi-Fi that was gone for three more seconds, as it costs less than mobile
     * data: nobody heard you for that long. So it's told which one the phone
     * uses. LiveKit hands that on whenever it connects anew.
     */
    private val inUse = object : ConnectivityManager.NetworkCallback() {
        override fun onCapabilitiesChanged(network: Network, capabilities: NetworkCapabilities) {
            connection.networkPreference = kindOfNetwork(capabilities::hasTransport)
        }
    }

    /** LiveKit has it now, for the first time or once more. */
    fun subscribed(someone: RemoteParticipant, publication: RemoteTrackPublication) {
        watch.subscribed(callTrack(someone, publication, counters = null) ?: return)
        Shown.changed()
    }

    /** The bits a second to publish the microphone's sound with. */
    fun sound(): Int = watch.sound().toInt()

    /** Somebody has come. */
    fun joined() {
        watch.joined(others())?.let(::resize)
    }

    /** One of the others has sent this to everybody. */
    fun said(identity: String, word: CallWord) {
        watch.heard(identity, word)?.let(::resize)
    }

    /** Whatever should go out is on its way by now, so from here on it's noticed if it isn't. */
    fun entered() {
        pulse = Pulse(SystemClock.uptimeMillis())
    }

    /** For as long as the call goes on. */
    suspend fun look() {
        network.registerDefaultNetworkCallback(inUse)
        try {
            lookUntilItsOver()
        } finally {
            network.unregisterNetworkCallback(inUse)
        }
    }

    private suspend fun lookUntilItsOver() {
        while (!call.over && call.room === room) {
            withTimeoutOrNull(if (soon) 500 else 1_500) {
                for (change in Shown.changes) askForWhatIsShown()
            }
            // What comes in and what goes out are two connections for LiveKit.
            val (comes, goes) = coroutineScope {
                val goes = async { statistics(room::getPublisherRTCStats) }
                statistics(room::getSubscriberRTCStats) to goes.await()
            }
            if (call.over || call.room !== room) return
            pulse?.let { pulse ->
                val connected = room.state == Room.State.CONNECTED
                pulse.look(connected, comes?.let(::heard), everythingGoesOut(), SystemClock.uptimeMillis())
                quiet(pulse.quiet)
                if (pulse.gone) return gone()
            }
            lookAt(comes ?: continue, goes ?: continue)
        }
    }

    /** All that has come from the server so far, its answers too: a silent call has nothing else. */
    private fun heard(report: RTCStatsReport): Long =
        report.statsMap.values.sumOf { it.whole(if (it.type == "candidate-pair") "responsesReceived" else "packetsReceived") }

    private fun everythingGoesOut() = SOURCES.none { call.wants(it) && room.localParticipant.getTrackPublication(it)?.muted != false }

    /** What has come into sight can't wait for the next look. */
    private fun askForWhatIsShown() {
        for ((someone, publication) in publications()) {
            val track = publication.track as? VideoTrack ?: continue
            if (someone.identity?.value in call.undecryptable) continue
            val ask = watch.shown(publication.sid, Shown.side(track).toUInt()) ?: continue
            Log.i("Tether", "in sight: asking for ${ask.size}")
            publication.ask(ask)
        }
    }

    private fun others() = room.remoteParticipants.keys.map { it.value }

    private fun publications(): List<Pair<RemoteParticipant, RemoteTrackPublication>> = room.remoteParticipants.values.flatMap { someone ->
        someone.trackPublications.values.mapNotNull { publication -> (publication as? RemoteTrackPublication)?.let { someone to it } }
    }

    private fun callTrack(someone: RemoteParticipant, publication: RemoteTrackPublication, counters: CallCounters?): CallTrack? {
        val identity = someone.identity?.value ?: return null
        val shown = (publication.track as? VideoTrack)?.let { Shown.side(it) } ?: 0
        return CallTrack(
            id = publication.sid,
            identity = identity,
            source = when (publication.source) {
                Track.Source.CAMERA -> CallSource.CAMERA
                Track.Source.SCREEN_SHARE -> CallSource.SCREEN
                Track.Source.SCREEN_SHARE_AUDIO -> CallSource.SCREEN_SOUND
                else -> CallSource.VOICE
            },
            mimeType = publication.mimeType.orEmpty(),
            simulcast = publication.simulcasted == true,
            width = (publication.dimensions?.width ?: 0).toUInt(),
            height = (publication.dimensions?.height ?: 0).toUInt(),
            shown = shown.toUInt().takeIf { identity !in call.undecryptable },
            quiet = publication.muted || someone.connectionQuality == ConnectionQuality.LOST,
            counters = counters,
        )
    }

    /** The microphone's, with a shared screen's in it. */
    private fun ownSound() = room.localParticipant.getTrackPublication(Track.Source.MICROPHONE) as? LocalTrackPublication

    /** Your own sound gets so many bits a second from now on. */
    private fun resize(bits: UInt) {
        val track = ownSound()?.track as? LocalAudioTrack ?: return
        Log.i("Tether", "the own sound gets $bits bit/s")
        SoundSender.resize(track, bits.toInt())
    }

    /** To everybody else. If it can't go out right away, the next word counts more. */
    @OptIn(Beta::class)
    private fun say(word: CallWord) {
        // LiveKit only encrypts these if it's told to, unlike on computers and iPhones.
        room.e2eeManager?.dataChannelEncryptionEnabled = true
        saying?.cancel()
        saying = scope.launch(Dispatchers.Default) {
            room.localParticipant.publishData(word.payload, topic = word.topic)
                .onFailure { Log.w("Tether", "couldn't ask for voices of another size", it) }
        }
    }

    private suspend fun statistics(ask: (RTCStatsCollectorCallback) -> Unit): RTCStatsReport? = withTimeoutOrNull(2_000) {
        withContext(Dispatchers.Default) {
            suspendCancellableCoroutine { waiting -> ask { if (waiting.isActive) waiting.resume(it) } }
        }
    }

    private fun lookAt(comes: RTCStatsReport, goes: RTCStatsReport) {
        val all = comes.statsMap.values
        val inbound = all.filter { it.type == "inbound-rtp" }.associateBy { it.members["trackIdentifier"] }
        val reports = all.filter { it.type == "remote-outbound-rtp" }.associateBy { it.members["ssrc"] }
        val pair = comes.pair()
        val publications = publications()
        val tracks = publications.mapNotNull { (someone, publication) ->
            // WebRTC's track may be gone already.
            val counted = publication.track?.let { inbound[runCatching { it.rtcTrack.id() }.getOrNull()] }
            callTrack(someone, publication, counters = publication.track?.let { counters(counted, reports[counted?.members?.get("ssrc")]) })
        }
        val connection = CallConnection(
            network = network.activeNetwork?.networkHandle?.toString().orEmpty(),
            connected = room.state == Room.State.CONNECTED,
            saving = network.isActiveNetworkMetered &&
                network.restrictBackgroundStatus != ConnectivityManager.RESTRICT_BACKGROUND_STATUS_DISABLED,
            pair = pair?.id.orEmpty(),
            responsesReceived = pair.whole("responsesReceived").toULong(),
            currentRoundTripTime = pair.number("currentRoundTripTime"),
            others = others(),
            sound = ownSound()?.let { sound ->
                val track = runCatching { sound.track?.rtcTrack?.id() }.getOrNull()
                goes.sound(track, sound.sid, published = (sound.options as? AudioTrackPublishOptions)?.audioBitrate ?: 0)
            },
            videoBytesSent = goes.videoBytesSent(),
            availableOutgoingBitrate = goes.pair().number("availableOutgoingBitrate"),
        )
        val care = watch.look(connection, tracks)

        care.notes.forEach { Log.i("Tether", it) }
        if (debug) {
            tracks.forEach { it.log() }
            connection.logSent()
        }
        soon = care.soon
        care.sound?.let(::resize)
        care.word?.let(::say)
        val byId = publications.associate { (_, publication) -> publication.sid to publication }
        care.asks.forEach { ask -> byId[ask.id]?.ask(ask) }
        for (id in care.stopped) {
            val publication = byId[id] ?: continue
            scope.launch {
                publication.setSubscribed(false)
                delay(500)
                publication.setSubscribed(true)
            }
        }
        call.tooSlow.value = care.tooSlow
        val changed = care.decryption.filter { if (it.works) call.undecryptable.remove(it.identity) else call.undecryptable.add(it.identity) }
        if (changed.isNotEmpty()) call.refresh()
    }
}

/**
 * The width of a computer's shared screen over its height, as it says itself,
 * which is known before its first picture is here. A phone may be held
 * upright, whatever is said of its camera and its screen (which come in
 * separate sizes).
 */
fun Room.shapeOf(track: VideoTrack): Float? {
    val publications = remoteParticipants.values.flatMap { it.trackPublications.values }
    val publication = publications.find { it.track === track && it.source == Track.Source.SCREEN_SHARE && it.simulcasted != true }
    val size = publication?.dimensions ?: return null
    return if (size.width > 0 && size.height > 0) size.width.toFloat() / size.height else null
}

/** LiveKit says only what has changed since it last did, though the server may have forgotten. */
private fun RemoteTrackPublication.ask(ask: CallAsk) {
    setEnabled(ask.size != null)
    val size = when (ask.size) {
        CallSize.LOW -> VideoQuality.LOW
        CallSize.MEDIUM -> VideoQuality.MEDIUM
        CallSize.HIGH -> VideoQuality.HIGH
        null -> return
    }
    // A limit can't be taken back, only be so high that it's none.
    setVideoFps(ask.pictures?.toInt() ?: Int.MAX_VALUE)
    // It all goes out together, a moment later.
    setVideoQuality(VideoQuality.entries.first { it != size })
    setVideoQuality(size)
}

/** The way to the server that's in use. */
internal fun RTCStatsReport.pair(): RTCStats? =
    statsMap.values.firstOrNull { it.type == "transport" }?.let { statsMap[it.members["selectedCandidatePairId"] as? String] }

/** What has been counted of a sound that goes out, and that LiveKit calls [id]. */
internal fun RTCStatsReport.sound(track: String?, id: String, published: Int): CallSound {
    val source = statsMap.values.firstOrNull { it.type == "media-source" && it.members["trackIdentifier"] == track }?.id
    val outbound = statsMap.values.firstOrNull { it.type == "outbound-rtp" && source != null && it.members["mediaSourceId"] == source }
    return CallSound(
        id = id,
        published = published.toUInt(),
        targetBitrate = outbound.whole("targetBitrate").toUInt(),
        packetsSent = outbound.whole("packetsSent").toULong(),
        packetsMissed = statsMap[outbound?.members?.get("remoteId") as? String].whole("packetsLost"),
    )
}

internal fun RTCStatsReport.videoBytesSent(): ULong {
    val videos = statsMap.values.filter { it.type == "outbound-rtp" && it.members["kind"] == "video" }
    return videos.sumOf { it.whole("bytesSent") + it.whole("headerBytesSent") }.toULong()
}

internal fun counters(inbound: RTCStats?, report: RTCStats?) = CallCounters(
    ssrc = inbound.whole("ssrc").toUInt(),
    countedAt = (inbound?.timestampUs ?: 0.0) / 1_000,
    bytesReceived = inbound.whole("bytesReceived").toULong(),
    headerBytesReceived = inbound.whole("headerBytesReceived").toULong(),
    packetsReceived = inbound.whole("packetsReceived").toULong(),
    packetsLost = inbound.whole("packetsLost"),
    framesDecoded = inbound.whole("framesDecoded").toULong(),
    frameWidth = inbound.whole("frameWidth").toUInt(),
    frameHeight = inbound.whole("frameHeight").toUInt(),
    totalSamplesReceived = inbound.whole("totalSamplesReceived").toULong(),
    concealedSamples = inbound.whole("concealedSamples").toULong(),
    jitterBufferEmittedCount = inbound.whole("jitterBufferEmittedCount").toULong(),
    jitterBufferMinimumDelay = inbound.number("jitterBufferMinimumDelay"),
    reportsSent = report.whole("reportsSent").toULong(),
    reportSentAt = report.number("remoteTimestamp"),
    reportCameAt = (report?.timestampUs ?: 0.0) / 1_000,
)

private fun RTCStats?.number(name: String): Double = (this?.members?.get(name) as? Number)?.toDouble() ?: 0.0

private fun RTCStats?.whole(name: String): Long = (this?.members?.get(name) as? Number)?.toLong() ?: 0

/** For the tests, which look at the log. */
private fun CallTrack.log() {
    val counters = counters ?: return
    Log.i(
        "Tether",
        "media from $identity $source: packets=${counters.packetsReceived} lost=${counters.packetsLost} " +
            "decoded=${counters.framesDecoded} ${counters.frameWidth}x${counters.frameHeight} shown=$shown " +
            "samples=${counters.totalSamplesReceived} concealed=${counters.concealedSamples} " +
            "held=${counters.jitterBufferEmittedCount}/${counters.jitterBufferMinimumDelay}",
    )
}

private fun CallConnection.logSent() {
    val sound = sound ?: return
    Log.i(
        "Tether",
        "media to the others: packets=${sound.packetsSent} missed=${sound.packetsMissed} bits=${sound.targetBitrate} " +
            "videos=$videoBytesSent room=${availableOutgoingBitrate.toInt()}",
    )
}
