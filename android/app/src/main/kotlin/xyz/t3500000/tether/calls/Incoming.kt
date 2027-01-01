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
import io.livekit.android.room.Room
import io.livekit.android.room.participant.ConnectionQuality
import io.livekit.android.room.participant.Participant
import io.livekit.android.room.participant.RemoteParticipant
import io.livekit.android.room.track.RemoteTrackPublication
import io.livekit.android.room.track.Track
import io.livekit.android.room.track.TrackPublication
import io.livekit.android.room.track.VideoQuality
import io.livekit.android.room.track.VideoTrack
import java.util.Collections
import java.util.WeakHashMap
import kotlin.coroutines.resume
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import livekit.org.webrtc.PeerConnection
import livekit.org.webrtc.RTCStats
import livekit.org.webrtc.RTCStatsReport
import xyz.t3500000.tether.core.CallAsk
import xyz.t3500000.tether.core.CallConnection
import xyz.t3500000.tether.core.CallCounters
import xyz.t3500000.tether.core.CallSize
import xyz.t3500000.tether.core.CallSource
import xyz.t3500000.tether.core.CallTrack
import xyz.t3500000.tether.core.CallWatch

/** For the main thread. */
private val takenBack: MutableSet<TrackPublication> = Collections.newSetFromMap(WeakHashMap())

/**
 * Whoever sent this doesn't any more. If that happens just as it comes in, LiveKit counts it among what they send all the
 * same, until there's other news of them: their face was all there was to see then, as if their camera were on.
 */
fun RemoteTrackPublication.isTakenBack() {
    takenBack += this
}

/** What somebody sends, or you do. */
val Participant.sends: List<TrackPublication> get() = trackPublications.values.filter { it !in takenBack }

fun Participant.sends(source: Track.Source): TrackPublication? = getTrackPublication(source)?.takeIf { it !in takenBack }

/** Where the videos of a call are on screen, and how big. For the main thread. */
object Shown {
    /** What a view shows until a picture of its own has come: the last one from where it was shown till then, if there's one. */
    class Before(val picture: Bitmap?)

    /**
     * Tells the video's shape, once it's known, how long the picture's shorter
     * side is in there, and where it's to be seen if the view goes on beyond
     * that; and what there was [before], until it's over with that.
     */
    private class Place(
        val view: View, val shape: () -> Float?, val side: () -> Int, val seen: (() -> IntRect?)?, val before: () -> Before?,
    )

    private val places = mutableMapOf<VideoTrack, List<Place>>()

    /** One has come into sight, or is shown in another size. */
    val changes = Channel<Unit>(Channel.CONFLATED)

    fun changed() {
        changes.trySend(Unit)
    }

    /** Until what it returns is called. */
    fun add(
        track: VideoTrack, view: View, shape: () -> Float?, before: () -> Before?, seen: (() -> IntRect?)? = null, side: () -> Int,
    ): () -> Unit {
        val place = Place(view, shape, side, seen, before)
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

    /** What's to be seen now is about to go. Returns how to be done with it. */
    fun keep(): () -> Unit {
        kept = kept + places.keys.mapNotNull { track -> shown(track)?.let(::pictureOf)?.let { track to it } }
        return ::forget
    }

    fun forget() {
        kept = emptyMap()
    }

    /** There's a picture of it already. */
    fun has(track: VideoTrack) = shown(track)?.let { place -> place.before()?.let { it.picture != null } ?: true } == true || track in kept

    /** What's to be seen of it just now, or was at last. */
    fun picture(track: VideoTrack): Bitmap? = shown(track)?.let(::pictureOf) ?: kept[track]

    private fun pictureOf(place: Place, most: Int = 960): Bitmap? {
        // A shared screen that doesn't change comes once a second. Until then the view itself is black.
        place.before()?.let { return it.picture }
        val view = place.view as? TextureView ?: return null
        val part = minOf(1f, most / maxOf(view.width, view.height, 1).toFloat())
        val (width, height) = (view.width * part).toInt() to (view.height * part).toInt()
        return if (view.isAvailable && width > 0 && height > 0) view.getBitmap(width, height) else null
    }

    /**
     * Those whose first picture is waited for, to know their shape: until then there's no room for them anywhere. If
     * they counted as not to be seen, the server would be told to stop sending them, and that picture would never come.
     * With how big they're probably going to be shown, like [side].
     */
    var awaited = emptyMap<VideoTrack, Int>()
        set(value) {
            field = value
            changed()
        }

    /** How big it's shown at most, in pixels on its shorter side; 0 if nobody sees it. */
    fun side(track: VideoTrack): Int {
        val side = places[track].orEmpty().filter { it.view.isShown }.maxOfOrNull { it.side() } ?: 0
        return if (side == 0) awaited[track] ?: 0 else side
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
 * be decrypted. And after [connection], which way it goes.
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

    /** For as long as the call goes on. */
    suspend fun look() {
        network.registerDefaultNetworkCallback(inUse)
        try {
            lookUntilItsOver()
        } finally {
            network.unregisterNetworkCallback(inUse)
            // None of it is shown again.
            Shown.forget()
        }
    }

    private suspend fun lookUntilItsOver() {
        val pulse = Pulse(SystemClock.uptimeMillis())
        while (!call.over && call.room === room) {
            val videos = publications().any { (_, publication) -> publication.track is VideoTrack && !publication.muted }
            // Without videos it's enough to learn how the connection usually is.
            withTimeoutOrNull(if (videos) 500 else 1_500) {
                for (change in Shown.changes) askForWhatIsShown()
            }
            val report = statistics()
            if (call.over || call.room !== room) return
            val connected = room.state == Room.State.CONNECTED
            pulse.look(connected, report?.let(::heard), everythingGoesOut(), SystemClock.uptimeMillis())
            quiet(pulse.quiet)
            if (pulse.gone) return gone()
            lookAt(report ?: continue)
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

    private fun publications(): List<Pair<RemoteParticipant, RemoteTrackPublication>> = room.remoteParticipants.values.flatMap { someone ->
        someone.sends.mapNotNull { publication -> (publication as? RemoteTrackPublication)?.let { someone to it } }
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

    private suspend fun statistics(): RTCStatsReport? = withTimeoutOrNull(2_000) {
        withContext(Dispatchers.Default) {
            suspendCancellableCoroutine { waiting -> room.getSubscriberRTCStats { if (waiting.isActive) waiting.resume(it) } }
        }
    }

    private fun lookAt(report: RTCStatsReport) {
        val all = report.statsMap.values
        val inbound = all.filter { it.type == "inbound-rtp" }.associateBy { it.members["trackIdentifier"] }
        val reports = all.filter { it.type == "remote-outbound-rtp" }.associateBy { it.members["ssrc"] }
        val pair = all.firstOrNull { it.type == "transport" }?.let { report.statsMap[it.members["selectedCandidatePairId"] as? String] }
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
        )
        val care = watch.look(connection, tracks)

        care.notes.forEach { Log.i("Tether", it) }
        if (debug) tracks.forEach { it.log() }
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
 * The width of a computer's shared screen over its height, as it says itself
 * before its first picture is here: most are like that, but not a window. A
 * phone may be held upright, whatever is said of its camera and its screen
 * (which come in separate sizes).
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

private fun counters(inbound: RTCStats?, report: RTCStats?) = CallCounters(
    ssrc = inbound.whole("ssrc").toUInt(),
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
