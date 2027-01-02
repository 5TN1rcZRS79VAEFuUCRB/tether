package xyz.t3500000.tether.calls

import android.Manifest
import android.annotation.SuppressLint
import android.app.Application
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.media.AudioAttributes
import android.media.AudioDeviceInfo
import android.media.AudioManager
import android.media.AudioRecordingConfiguration
import android.media.MediaRecorder
import android.media.Ringtone
import android.media.RingtoneManager
import android.media.ToneGenerator
import android.os.Build
import android.os.PowerManager
import android.os.SystemClock
import android.os.VibrationAttributes
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import android.util.Log
import android.widget.Toast
import androidx.core.content.ContextCompat
import com.twilio.audioswitch.AudioDevice
import io.livekit.android.AudioOptions
import io.livekit.android.ConnectOptions
import io.livekit.android.LiveKit
import io.livekit.android.LiveKitOverrides
import io.livekit.android.RoomOptions
import io.livekit.android.audio.AudioSwitchHandler
import io.livekit.android.e2ee.E2EEOptions
import io.livekit.android.e2ee.E2EEState
import io.livekit.android.events.DisconnectReason
import io.livekit.android.events.ParticipantEvent
import io.livekit.android.events.RoomEvent
import io.livekit.android.events.collect
import io.livekit.android.room.Room
import io.livekit.android.room.participant.AudioTrackPublishDefaults
import io.livekit.android.room.participant.VideoTrackPublishDefaults
import io.livekit.android.room.track.CustomVideoPreset
import io.livekit.android.room.track.LocalAudioTrackOptions
import io.livekit.android.room.track.LocalTrackPublication
import io.livekit.android.room.track.LocalVideoTrack
import io.livekit.android.room.track.RemoteTrackPublication
import io.livekit.android.room.track.Track
import io.livekit.android.room.track.TrackPublication
import io.livekit.android.room.track.VideoCaptureParameter
import io.livekit.android.room.track.VideoEncoding
import io.livekit.android.room.track.screencapture.ScreenCaptureParams
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.channelFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout
import livekit.org.webrtc.PeerConnection
import livekit.org.webrtc.PeerConnectionFactory
import livekit.org.webrtc.ScreenCapturerAndroid
import xyz.t3500000.tether.Tether
import xyz.t3500000.tether.core.CallJoin
import xyz.t3500000.tether.core.ConversationKind
import xyz.t3500000.tether.core.Event
import xyz.t3500000.tether.core.NotificationContent
import xyz.t3500000.tether.core.Person
import xyz.t3500000.tether.core.TetherException

private const val RING_SECONDS = 45L
private const val NO_ANSWER_SECONDS = 60L
/** How long a DM's call waits for the other side when their connection drops. */
private const val COME_BACK_SECONDS = 90L
/** Gone this long without a word that they hung up: say that their connection dropped. */
private const val SAY_LOST_SECONDS = 3L
/** That word is there sooner, most often. */
private const val GOODBYE_SECONDS = 1L
/**
 * LiveKit's own reconnecting gets this long before Tether joins afresh. It
 * can't manage by itself when the room is gone (the server restarted).
 */
private const val RECONNECT_SECONDS = 12L
/** How long to try joining again after losing the call, and how long one try may take. */
private const val REJOIN_SECONDS = 90L
private const val REJOIN_TRY_SECONDS = 20L
/** Getting in the first time: no more tries after this. */
private const val JOIN_SECONDS = 20L
/** Between muting and switching the microphone off. */
private const val FADES_OUT_MILLISECONDS = 200L
private const val WAITING = "Waiting for others…"

/** On the way into a call that others are in. */
internal const val JOINING = "Joining…"
private const val SHARE_LOST = "Screen sharing stopped: the call's connection was lost."
/** The notification Android shows while the screen is shared. */
private const val SCREEN_NOTIFICATION = 2

/** 1:05, or 1:02:05. */
fun clock(milliseconds: Long): String {
    val seconds = milliseconds / 1000
    val (hours, minutes) = seconds / 3600 to seconds / 60 % 60
    return if (hours > 0) "%d:%02d:%02d".format(hours, minutes, seconds % 60) else "%d:%02d".format(minutes, seconds % 60)
}

/** What Android has to be asked for before a call. Whatever it says, the call goes ahead: you can listen and watch without a microphone. */
internal fun Context.toAskForCall(video: Boolean): List<String> = buildList {
    add(Manifest.permission.RECORD_AUDIO)
    if (video) add(Manifest.permission.CAMERA)
    if (Build.VERSION.SDK_INT >= 33) add(Manifest.permission.POST_NOTIFICATIONS)
}.filter { ContextCompat.checkSelfPermission(this, it) != PackageManager.PERMISSION_GRANTED }

private val HEADSETS = listOf(AudioDevice.BluetoothHeadset::class.java, AudioDevice.WiredHeadset::class.java)

/** Not one of the phone's own. */
val AudioDevice.isHeadset get() = javaClass in HEADSETS

/**
 * The phone's sound devices, the one to use first: a headset wins over both
 * the speaker and the earpiece, unless another was [chosen].
 */
private fun soundDevices(speaker: Boolean, chosen: Class<out AudioDevice>?): List<Class<out AudioDevice>> {
    val phone = listOf(AudioDevice.Speakerphone::class.java, AudioDevice.Earpiece::class.java)
    val usual = HEADSETS + if (speaker) phone else phone.reversed()
    return listOfNotNull(chosen) + usual.filter { it != chosen }
}

/** Someone is calling this phone. */
data class Ringing(
    val conversationId: String,
    val callId: String,
    val caller: String,
    val video: Boolean,
    /** Whose picture to show. */
    val callerUserId: String = "",
    /** Their name alone; [caller] may say from which group too. */
    val name: String = caller,
)

/** Ringing, answering and being in calls. One call at a time. */
class Calls(private val app: Application, val tether: Tether, private val scope: CoroutineScope) {
    private val ringingState = MutableStateFlow<Ringing?>(null)
    private val activeState = MutableStateFlow<Call?>(null)
    val ringing: StateFlow<Ringing?> = ringingState
    val active: StateFlow<Call?> = activeState

    /** That one, or for a moment the one you've just left: its chat doesn't know at once what became of it, and would ask you to join. */
    val activeOrJustLeft: Flow<Call?> = active.lingering()

    private var ringtone: Ringtone? = null
    private var ringTimeout: Job? = null

    /** When the phone began to ring, and whether it was made quiet since. */
    private var rangAt = 0L
    private var hushed = false

    /** The notification rings and is there to answer. While Tether is in front, that's the ringing page, and Tether rings. */
    private var notified = false

    private val client get() = tether.client.value

    fun onEvent(event: Event) {
        if (event is Event.Ring || event is Event.CallEnded || event is Event.EpochChanged) Log.i("Tether", "call event: ${event::class.simpleName}")
        when (event) {
            is Event.Ring -> ring(event.conversationId, event.callId, event.fromUserId, event.video)
            is Event.CallHandled -> if (ringingState.value?.callId == event.callId) stopRinging()
            is Event.CallEnded -> ended(event.conversationId, event.callId, event.declined)
            is Event.Rung -> othersIn(event.conversationId, event.callId)?.let { others -> event.userIds.forEach { others.ring(it, fromHere = false) } }
            is Event.TurnedDown -> if (othersIn(event.conversationId, event.callId)?.turnedDown(event.userId) == true) {
                runCatching { client?.person(event.userId)?.username }.getOrNull()?.let { toast("$it declined.") }
            }
            is Event.EpochChanged -> epochChanged(event.conversationId)
            else -> Unit
        }
    }

    fun start(conversationId: String, video: Boolean) = open(conversationId, null, video)

    fun join(conversationId: String, callId: String, video: Boolean) {
        val rang = ringingState.value?.takeIf { it.callId == callId }
        if (rang != null) stopRinging()
        open(conversationId, callId, video, rang)
    }

    /**
     * "Answer" was tapped: quiet from here on, though Android may ask for the
     * microphone first. Whoever leaves Tether at that question finds the
     * notification again.
     */
    fun answering() {
        hushed = ringingState.value != null
        notified = false
        tether.notifications.stopRinging()
        silence()
    }

    fun answer(video: Boolean = ringingState.value?.video == true) {
        val ringing = ringingState.value ?: return
        stopRinging()
        open(ringing.conversationId, ringing.callId, video, ringing)
        // There's something to look at, camera or not: not one for the ear.
        if (ringing.video) activeState.value?.speaker?.value = true
    }

    fun decline() {
        val ringing = ringingState.value ?: return
        scope.launch { decline(ringing.conversationId, ringing.callId) }
    }

    /** Also from the notification, when Tether may have only just started. */
    suspend fun decline(conversationId: String, callId: String) {
        if (ringingState.value?.callId == callId || ringingState.value == null) stopRinging()
        val client = tether.awaitClient() ?: return
        runCatching { client.endCall(conversationId, callId, true) }
            .onFailure { Log.w("Tether", "couldn't decline the call", it) }
    }

    private fun open(conversationId: String, callId: String?, video: Boolean, rang: Ringing? = null) {
        if (activeState.value != null) return
        val client = client ?: return
        val conversation = runCatching { client.conversation(conversationId) }.getOrNull() ?: return
        val call = Call(conversationId, conversation.title, conversation.kind == ConversationKind.DM, video, rang)
        call.callId = callId
        if (callId != null) {
            call.joined = true
            val known = conversation.ongoingCall?.takeIf { it.callId == callId }?.people.orEmpty()
            call.company = if (call.dm) conversation.members else whoIsThere(conversation.members, known, rang?.callerUserId)
        }
        call.camera.value = video && granted(Manifest.permission.CAMERA)
        call.status.value = when {
            callId != null -> JOINING
            call.dm -> "Calling…"
            else -> WAITING
        }
        activeState.value = call
        CallService.show(app)
        // Got into it late, but not missed after all.
        tether.notifications.clearCalls(conversationId)
        call.others?.let { it.following = scope.launch { follow(call, it, conversation.members) } }
        scope.launch {
            try {
                val join = if (callId == null) client.startCall(conversationId, video) else null
                if (join != null) {
                    call.callId = join.callId
                    call.started = join.started
                    if (call.over) {
                        // Hung up before it got going.
                        if (call.dm || join.started) client.endCall(conversationId, join.callId, false)
                        return@launch
                    }
                }
                connect(call, join)
            } catch (error: Exception) {
                Log.w("Tether", "couldn't join the call", error)
                if (!call.over) {
                    val why = (error as? TetherException)?.message
                    toast(why ?: "Couldn't get into the call. Check your connection.")
                    hangUp()
                }
            }
        }
    }

    /** See who of a group isn't in its call, for as long as this phone is. */
    private suspend fun follow(call: Call, others: Others, members: List<Person>) {
        combine(tether.chats, call.tiles, others.changes) { chats, tiles, _ ->
            (chats?.find { it.id == call.conversationId }?.members ?: members) to tiles
        }.collect { (members, tiles) ->
            // Whoever joins learns who's there as they get in.
            if (call.joined && tiles.none { it.local }) return@collect
            val there = tiles.filter { !it.local }.map { it.userId }.toSet()
            others.look(members, there, scope)
            // Heard for as long as there's nobody to hear.
            if (call.connected && there.isEmpty() && others.ring) startRingback() else stopRingback()
        }
    }

    /** Have it ring where somebody of the group is. */
    fun ring(who: Away) {
        val call = activeState.value ?: return
        val others = call.others ?: return
        if (!others.ring(who.userId, fromHere = true)) return
        scope.launch {
            // Just started, it has no id yet.
            while (call.callId == null && !call.over) delay(50)
            val callId = call.callId
            val client = client
            if (call.over || callId == null || client == null) return@launch
            try {
                client.ring(call.conversationId, callId, who.userId)
            } catch (error: Exception) {
                Log.w("Tether", "couldn't ring somebody", error)
                others.stop(who.userId)
                toast((error as? TetherException)?.message?.let { "Couldn't ring ${who.name}: $it" } ?: "Couldn't ring ${who.name}.")
            }
        }
    }

    /** Whoever isn't in it, if that's the call this phone is in. */
    private fun othersIn(conversationId: String, callId: String) =
        activeState.value?.takeIf { it.conversationId == conversationId && it.callId == callId }?.others

    /** Get into the call the first time, which takes more than one try on a bad connection. */
    private suspend fun connect(call: Call, started: CallJoin?) {
        val until = SystemClock.elapsedRealtime() + JOIN_SECONDS * 1000
        var join = started
        var wait = 1_000L
        while (true) {
            try {
                withTimeout(REJOIN_TRY_SECONDS * 1000) {
                    val client = client ?: error("signed out")
                    enter(call, join ?: client.joinCall(call.conversationId, call.callId ?: error("no call")))
                }
                break
            } catch (error: Exception) {
                if (call.over) return
                // "No" from the server stays "no".
                if (error is TetherException && error !is TetherException.Network) throw error
                if (SystemClock.elapsedRealtime() >= until) throw error
                Log.i("Tether", "joining the call: $error")
            }
            leaveRoom(call)
            delay(wait)
            if (call.over) return
            wait = (wait * 2).coerceAtMost(5_000)
            join = null
        }
        if (call.over) return
        if (call.dm && !call.someoneCame) {
            scope.launch {
                delay(NO_ANSWER_SECONDS * 1000)
                if (!call.over && !call.someoneCame) {
                    toast("No answer.")
                    hangUp()
                }
            }
        }
    }

    /**
     * Some of WebRTC's switches, set as on the desktop. Each packet of a voice
     * carries the two before it as well (the default is one), so it takes
     * three lost in a row to hear a gap. And when the connection suddenly gets
     * slow, video that nobody needs any more isn't sent, and less is asked of
     * the encoder, instead of leaving out every second picture for ten
     * seconds. A voice that had to be held back for a while, so as not to
     * break up, is in time again within seconds, not after a minute.
     *
     * To find out how much the connection takes, WebRTC sends a quick burst at
     * the start. The voice's few small packets set it off and it came to
     * nothing: the camera took 20 seconds to get to its full size. Now it
     * waits for the camera's.
     *
     * WebRTC takes these as a whole, so LiveKit's own is in there.
     */
    private fun setSwitches() {
        PeerConnectionFactory.initialize(
            PeerConnectionFactory.InitializationOptions.builder(app)
                .setNativeLibraryName("lkjingle_peerconnection_so")
                .setFieldTrials(
                    "WebRTC-IceHandshakeDtls/Enabled/WebRTC-Audio-Red-For-Opus/Enabled-2/" +
                        "WebRTC-Pacer-KeyframeFlushing/Enabled/WebRTC-CongestionWindow/QueueSize:350,MinBitrate:30000/" +
                        "WebRTC-Audio-NetEqDelayManagerConfig/forget_factor:0.8/" +
                        "WebRTC-Bwe-ProbingBehavior/min_packet_size:700/" +
                        "WebRTC-Bwe-ProbingConfiguration/min_probe_delta:10ms/",
                )
                .createInitializationOptions(),
        )
    }

    /**
     * How WebRTC keeps up the connection; LiveKit fills in the rest. How long
     * the server takes to answer tells soonest that the connection is full, so
     * it's asked twice a second, not every two and a half. And a voice that's
     * late may catch up faster than usual.
     */
    private fun connection() = PeerConnection.RTCConfiguration(emptyList()).apply {
        stableWritableConnectionPingIntervalMs = 480
        audioJitterBufferFastAccelerate = true
    }

    /** The room of a call, not yet connected, and the keys to it. */
    private fun roomFor(join: CallJoin, volume: AutomaticVolume): Pair<CallKeys, Room> {
        // Loads WebRTC, which the keys live in.
        LiveKit.loggingLevel = io.livekit.android.util.LoggingLevel.INFO
        LiveKit.init(app)
        setSwitches()
        val keys = CallKeys(join.key, join.keyIndex.toInt())
        return keys to LiveKit.create(
            app,
            RoomOptions(
                // LiveKit would ask for videos as big as they're shown, but
                // not go by what the connection can take: Incoming does both.
                adaptiveStream = false,
                dynacast = true,
                e2eeOptions = E2EEOptions(keys), // AES-GCM, as on the desktop
                // Ours instead of WebRTC's (AutomaticVolume).
                audioTrackCaptureDefaults = LocalAudioTrackOptions(autoGainControl = false, highPassFilter = false),
                // Fuller than the default (48 kbit/s), and without DTX, which
                // thins quiet speech into comfort noise.
                audioTrackPublishDefaults = AudioTrackPublishDefaults(audioBitrate = 64_000, dtx = false),
                // The smaller pictures, for small windows and weak
                // connections, as smooth as the big one (default: 15 and 20
                // frames a second).
                videoTrackPublishDefaults = VideoTrackPublishDefaults(
                    simulcastLayers = listOf(
                        CustomVideoPreset(VideoCaptureParameter(320, 180, 30), VideoEncoding(160_000, 30)),
                        CustomVideoPreset(VideoCaptureParameter(640, 360, 30), VideoEncoding(450_000, 30)),
                    ),
                ),
            ),
            LiveKitOverrides(audioOptions = AudioOptions(audioProcessorOptions = volume.processors)),
        )
    }

    /** Get into the call's room, with the microphone and camera as they should be. */
    private suspend fun enter(call: Call, join: CallJoin) {
        // As the last room goes, WebRTC forgets its switches: only then are they set for the new one.
        leaving?.join()
        if (call.over) return
        val volume = AutomaticVolume { !call.microphone.value }
        // That takes a while, and the call's page is on its way up just now.
        val (keys, room) = withContext(Dispatchers.Default) { roomFor(join, volume) }
        call.keys = keys
        call.room = room
        val connection = connection()
        call.incoming = Incoming(app, scope, call, room, connection, quiet = { quiet(call, it) }) {
            Log.i("Tether", "nothing gets through any more, and LiveKit doesn't notice")
            scope.launch { rejoin(call) }
        }
        call.volume = volume
        if (call.over) {
            room.release()
            return
        }
        prepareSound(call, room)
        client?.let { client ->
            withContext(Dispatchers.IO) { runCatching { Volumes.recall(client.volumes()) } }
                .onFailure { Log.w("Tether", "couldn't read the volumes of earlier calls", it) }
        }
        scope.launch { room.events.collect { event -> onRoomEvent(call, event) } }
        scope.launch {
            room.localParticipant.events.collect { event ->
                if (event is ParticipantEvent.LocalTrackPublished) published(call, room, event.publication)
            }
        }
        room.connect(join.url, join.token, ConnectOptions(rtcConfig = connection))
        call.inside = true
        call.connected = true
        if (call.over) return
        if (!granted(Manifest.permission.RECORD_AUDIO)) call.microphone.value = false
        // Nobody would hear you, and nothing would tell you.
        if (!send(call, Track.Source.MICROPHONE)) error("the microphone doesn't get through")
        if (!granted(Manifest.permission.CAMERA)) call.camera.value = false
        val films = runCatching { send(call, Track.Source.CAMERA) }.onFailure { Log.w("Tether", "the camera didn't start", it) }
        // If it only took too long, the next try starts it.
        currentCoroutineContext().ensureActive()
        if (!films.getOrDefault(false)) {
            call.camera.value = false
            toast("The camera didn't start.")
        }
        if (call.over) return
        call.rejoining = false
        call.reconnecting = false
        keys.encryptWithCurrentKey(room)
        Volumes.apply(room)
        call.refresh()
        if (room.remoteParticipants.isNotEmpty()) {
            someoneCame(call)
        } else if (call.someoneCame) {
            nobodyLeft(call)
        } else {
            showStatus(call)
            // In a group it rings only where somebody is wanted.
            if (call.dm && !call.joined) startRingback()
        }
        call.others?.changed()
        announce(call)
        scope.launch { call.incoming?.look() }
    }

    /** In the notification, as it is now. It may be over by then, and Android closes an app that shows none after all. */
    private fun announce(call: Call) {
        if (active.value === call) CallService.show(app)
    }

    /** Whose picture stands for the call's conversation. */
    fun pictureId(call: Call): String? {
        if (!call.dm) return call.conversationId
        return runCatching { client?.conversation(call.conversationId)?.members?.firstOrNull()?.userId }.getOrNull()
    }

    private fun someoneCame(call: Call) {
        call.someoneCame = true
        call.comings++
        if (call.since.value == null) {
            call.since.value = SystemClock.elapsedRealtime()
            // The notification counts along.
            announce(call)
        }
        stopRingback()
        showStatus(call)
    }

    private fun showStatus(call: Call) {
        call.status.value = when {
            call.rejoining -> "Connection lost. Joining again…"
            call.reconnecting || call.quiet -> "Reconnecting…"
            !call.alone -> null
            !call.dm || call.joined || call.someoneCame -> WAITING
            else -> "Ringing…"
        }
    }

    /**
     * Everyone else is gone. A group's call goes on; a DM's is over if they
     * hung up, but not when their connection dropped: they get a while to
     * come back.
     */
    private fun nobodyLeft(call: Call) {
        call.comings++
        if (!call.dm) return showStatus(call)
        if (call.ended) {
            toast(endedText(call))
            return hangUp(sendEnd = false)
        }
        val coming = call.comings
        fun waiting() = !call.over && !call.reconnecting && !call.rejoining && call.comings == coming
        scope.launch {
            delay(SAY_LOST_SECONDS * 1000)
            if (waiting()) call.status.value = "They lost their connection. Waiting for them…"
            delay(COME_BACK_SECONDS * 1000)
            if (waiting()) {
                toast("Call ended: they didn't come back.")
                hangUp()
            }
        }
    }

    /**
     * The connection was lost and LiveKit couldn't get it back: join the same
     * call again with everything as it was, trying for a while.
     */
    private suspend fun rejoin(call: Call) {
        if (call.over || call.rejoining) return
        Log.i("Tether", "lost the call; joining it again")
        call.rejoining = true
        val until = SystemClock.elapsedRealtime() + REJOIN_SECONDS * 1000
        if (call.sharing.value) {
            call.sharing.value = false
            toast(SHARE_LOST)
        }
        leaveRoom(call)
        showStatus(call)
        // As the old room goes, a moment after it's left, WebRTC forgets its
        // switches (sendSpareCopies): only then are they set for the new one.
        delay(500)
        var wait = 1_000L
        while (!call.over) {
            try {
                withTimeout(REJOIN_TRY_SECONDS * 1000) {
                    val client = client ?: error("signed out")
                    enter(call, client.joinCall(call.conversationId, call.callId ?: error("no call")))
                }
                Log.i("Tether", "back in the call")
                return
            } catch (error: Exception) {
                Log.i("Tether", "joining the call again: $error")
            }
            if (call.over) return
            // It may have got as far as joining: not twice.
            call.rejoining = true
            leaveRoom(call)
            if (SystemClock.elapsedRealtime() >= until) {
                toast("The call dropped.")
                return hangUp(sendEnd = false)
            }
            delay(wait)
            wait = (wait * 2).coerceAtMost(5_000)
        }
    }

    private fun leaveRoom(call: Call) {
        val room = call.room ?: return
        letGoOfScreen(call)
        call.room = null
        call.inside = false
        call.quiet = false
        call.sent.clear()
        call.refresh()
        room.disconnect()
        room.release()
    }

    private fun onRoomEvent(call: Call, event: RoomEvent) {
        if (call.over || event.room !== call.room) return
        when (event) {
            is RoomEvent.Reconnecting -> if (!call.reconnecting && !call.rejoining) {
                Log.i("Tether", "the call is reconnecting")
                call.reconnecting = true
                showStatus(call)
                call.patience = scope.launch {
                    delay(RECONNECT_SECONDS * 1000)
                    if (call.reconnecting && call.room === event.room) scope.launch { rejoin(call) }
                }
            }
            is RoomEvent.Reconnected -> {
                Log.i("Tether", "the call reconnected")
                call.reconnecting = false
                // If it breaks once more, LiveKit gets all of its time again.
                call.patience?.cancel()
                call.keys?.encryptWithCurrentKey(event.room)
                scope.launch { settle(call) }
                if (event.room.remoteParticipants.isEmpty() && call.someoneCame) nobodyLeft(call) else showStatus(call)
                if (call.over) return
            }
            is RoomEvent.ParticipantConnected -> someoneCame(call)
            // A full reconnect starts with LiveKit saying that everyone left;
            // who's really gone shows once it's done.
            is RoomEvent.ParticipantDisconnected -> if (!call.reconnecting && !call.rejoining) {
                event.participant.identity?.value?.let { call.undecryptable.remove(it) }
                if (event.room.remoteParticipants.isEmpty()) {
                    nobodyLeft(call)
                    if (call.over) return
                }
            }
            is RoomEvent.TrackPublished -> call.keys?.encryptWithCurrentKey(event.room)
            is RoomEvent.TrackSubscribed -> {
                Log.i("Tether", "subscribed to ${event.publication.source} from ${event.participant.identity?.value}")
                (event.publication as? RemoteTrackPublication)?.let { call.incoming?.subscribed(event.participant, it) }
                Volumes.apply(event.room)
            }
            is RoomEvent.TrackUnpublished -> (event.publication as? RemoteTrackPublication)?.isTakenBack()
            is RoomEvent.TrackE2EEStateEvent -> {
                val identity = event.participant.identity?.value ?: return
                Log.i("Tether", "call encryption $identity ${event.publication.source}: ${event.state}")
                when (event.state) {
                    E2EEState.DECRYPTION_FAILED, E2EEState.MISSING_KEY -> call.undecryptable.add(identity)
                    E2EEState.OK -> call.undecryptable.remove(identity)
                    else -> Unit
                }
            }
            is RoomEvent.Disconnected -> {
                Log.i("Tether", "out of the call's room: ${event.reason}")
                // Joining, the first time or again, reports its own failures.
                if (call.rejoining || !call.connected) return
                when (event.reason) {
                    // Someone meant it, or this account's device joined from
                    // elsewhere (they'd throw each other out forever).
                    DisconnectReason.CLIENT_INITIATED, DisconnectReason.DUPLICATE_IDENTITY,
                    DisconnectReason.PARTICIPANT_REMOVED, DisconnectReason.ROOM_DELETED -> {
                        toast("The call dropped.")
                        hangUp(sendEnd = false)
                    }
                    else -> scope.launch { rejoin(call) }
                }
                return
            }
            else -> Unit
        }
        call.refresh()
        if (call.parting && call.goodbye?.isActive != true) call.goodbye = scope.launch {
            delay(GOODBYE_SECONDS * 1000)
            if (!call.over) call.refresh(sure = true)
        }
    }

    /** Play somebody, or the sound of the screen they share, this loud, also in the next calls. */
    fun setVolume(tile: Tile, level: Float) {
        Volumes.set(tile.identity, tile.screen, level)
        activeState.value?.room?.let { Volumes.apply(it) }
        val client = client ?: return
        scope.launch {
            delay(500)
            // It's still on its way.
            if (Volumes.get(Volumes.levels.value, tile.identity, tile.screen) != level) return@launch
            withContext(Dispatchers.IO) { runCatching { client.rememberVolume(Volumes.whose(tile.identity, tile.screen), level.toDouble()) } }
                .onFailure { Log.w("Tether", "couldn't remember a volume", it) }
        }
    }

    /** The microphone was on when deafening muted it: undeafening turns it back on. */
    private var micBeforeDeafen = false

    /** Hear nobody, and be muted too, as in other call apps; or hear everyone again. */
    fun setDeafened(on: Boolean) {
        val call = activeState.value ?: return
        Volumes.deafened.value = on
        call.room?.let { Volumes.apply(it) }
        if (on) {
            micBeforeDeafen = call.microphone.value
            if (call.microphone.value) setMicrophone(false)
        } else if (micBeforeDeafen) {
            micBeforeDeafen = false
            setMicrophone(true)
        }
    }

    fun setMicrophone(on: Boolean) {
        val call = activeState.value ?: return
        val room = call.room
        // Talking means listening too.
        if (on && Volumes.deafened.value) {
            micBeforeDeafen = false
            Volumes.deafened.value = false
            room?.let { Volumes.apply(it) }
        }
        if (on && !granted(Manifest.permission.RECORD_AUDIO)) {
            toast("Allow the microphone in Settings to talk.")
            return
        }
        call.microphone.value = on
        call.refresh()
        scope.launch {
            // AutomaticVolume leaves the voice out at once. If WebRTC stopped
            // before that has gone out, the others would hear the rest of a
            // word once the microphone is on again.
            if (!on) delay(FADES_OUT_MILLISECONDS)
            trySend(call, Track.Source.MICROPHONE)
        }
    }

    /** Film with the other camera, front or back. */
    fun switchCamera() {
        val call = activeState.value ?: return
        call.frontCamera.value = !call.frontCamera.value
        call.refresh()
        turnCamera(call)
    }

    /** It takes a moment to turn, and doesn't listen while it does. */
    private fun turnCamera(call: Call) {
        call.turning?.cancel()
        call.turning = scope.launch {
            repeat(5) {
                val track = call.sent[Track.Source.CAMERA]?.track as? LocalVideoTrack ?: return@launch
                if (track.options.position == call.position) return@launch
                track.switchCamera(position = call.position)
                delay(700)
            }
        }
    }

    fun setCamera(on: Boolean) {
        val call = activeState.value ?: return
        call.camera.value = on
        // Looking at the phone now, not holding it to the ear.
        if (on && !call.speaker.value) setSpeaker(true)
        call.refresh()
        scope.launch {
            trySend(call, Track.Source.CAMERA)
            announce(call)
        }
    }

    /**
     * Your microphone, camera or screen goes out, or doesn't any more, as you
     * want it by now. Returns whether that worked; if not, the server didn't
     * answer. On the way into the call, or back, there's nothing to be done
     * yet; it's asked for again then.
     *
     * When LiveKit has to connect anew, it puts aside what went out, and
     * publishes it again afterwards. In between it says that there's nothing.
     * So whoever switched their camera or microphone off then was seen and
     * heard again a moment later, while their phone said that they weren't;
     * and switching one on ended Tether.
     */
    private suspend fun send(call: Call, source: Track.Source): Boolean = call.sending.withLock {
        val room = call.room ?: return true
        val me = room.localParticipant
        val on = call.wants(source)
        val out = me.getTrackPublication(source)
        val aside = call.sent[source]
        when (toSend(on, out?.let { !it.muted }, aside?.let { !it.muted }, possible = canSend(call, room))) {
            Sending.NOTHING -> true
            Sending.TELL_ASIDE -> {
                aside?.muted = !on
                val video = aside?.track as? LocalVideoTrack
                if (on) video?.startCapture() else if (source == Track.Source.CAMERA) video?.stopCapture() else video?.stop()
                true
            }
            // It takes Android up to a tenth of a second to open them, in which nothing else could be drawn.
            Sending.SWITCH -> withContext(Dispatchers.Default) {
                when (source) {
                    Track.Source.CAMERA -> {
                        room.videoTrackCaptureDefaults = room.videoTrackCaptureDefaults.copy(position = call.position)
                        me.setCameraEnabled(on)
                    }
                    Track.Source.MICROPHONE -> me.setMicrophoneEnabled(on)
                    // Android would have to be asked once more.
                    else -> !on && me.setScreenShareEnabled(false)
                }
            }
        }
    }

    /** LiveKit isn't on the way into the call, or back. */
    private fun canSend(call: Call, room: Room) = call.inside && (room.state == Room.State.CONNECTED || room.state == Room.State.CONNECTING)

    /** The same, once the call goes on, and what's to be said if it doesn't work. */
    private suspend fun trySend(call: Call, source: Track.Source) {
        val room = call.room ?: return
        val done = runCatching { send(call, source) }.onFailure { Log.w("Tether", "couldn't switch $source on or off", it) }
        currentCoroutineContext().ensureActive()
        if (call.over || call.room !== room) return
        // If only the connection is gone, it's tried again once that's back.
        if (call.wants(source) && canSend(call, room)) {
            if (source == Track.Source.SCREEN_SHARE) {
                if (!done.getOrDefault(false)) {
                    stopScreenShare()
                    toast(SHARE_LOST)
                }
            } else if (done.isFailure) {
                val camera = source == Track.Source.CAMERA
                (if (camera) call.camera else call.microphone).value = false
                toast(if (camera) "The camera didn't start." else "The microphone didn't start.")
            }
        }
        call.keys?.encryptWithCurrentKey(room)
        call.refresh()
    }

    /** LiveKit has published something of yours, for the first time or once more. */
    private suspend fun published(call: Call, room: Room, publication: TrackPublication) {
        if (call.room !== room || publication !is LocalTrackPublication) return
        val again = call.sent.put(publication.source, publication) != null
        // Perhaps it was switched off just then.
        if (again) trySend(call, publication.source)
    }

    /**
     * LiveKit has connected anew, and publishes what it had put aside; not
     * what was off, that it forgets. What was switched on in the meantime for
     * the first time had to wait until now.
     */
    private suspend fun settle(call: Call) {
        call.sent.values.removeAll { it.muted }
        for (source in SOURCES) trySend(call, source)
    }

    /** Nothing comes from the server just now, or it does again. */
    private fun quiet(call: Call, on: Boolean) {
        if (call.quiet == on) return
        call.quiet = on
        showStatus(call)
    }

    /** Share this phone's screen, and its apps' sound; [permission] is Android's go-ahead. */
    fun startScreenShare(permission: Intent) {
        val call = activeState.value ?: return
        val room = call.room ?: return
        if (call.sharing.value) return
        scope.launch {
            val params = ScreenCaptureParams(
                permission,
                SCREEN_NOTIFICATION,
                CallService.sharingNotification(app, call.title),
            ) { scope.launch { stopScreenShare() } }
            val screen = SharedScreen(app, room)
            val started = call.sending.withLock {
                call.sent.remove(Track.Source.SCREEN_SHARE)
                runCatching { room.localParticipant.setScreenShareEnabled(true, params) }
                    .onFailure { Log.w("Tether", "couldn't share the screen", it) }
                    .getOrDefault(false)
                    .also { call.sharing.value = it }
            }
            if (!started || call.over) {
                screen.close()
                if (!call.over) toast("Couldn't share your screen.")
                return@launch
            }
            call.screen = screen
            startScreenSound(call, room)
            call.keys?.encryptWithCurrentKey(room)
            call.refresh()
        }
    }

    @SuppressLint("MissingPermission") // It looks for that first.
    private suspend fun startScreenSound(call: Call, room: Room) {
        // Before Android 10 no app gets to hear the others: the picture goes out alone.
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) return
        if (!granted(Manifest.permission.RECORD_AUDIO)) {
            toast("Allow the microphone in Settings to share your screen's sound too.")
            return
        }
        val screen = room.localParticipant.getTrackPublication(Track.Source.SCREEN_SHARE)?.track as? LocalVideoTrack
        val permission = (screen?.capturer as? ScreenCapturerAndroid)?.mediaProjection ?: return
        val sound = ScreenSound(permission)
        call.volume?.beside = sound::next
        call.screenSound = sound
        // The sound goes out mixed into the microphone track, so that has to
        // be on even if muted (muting then only leaves the voice out).
        trySend(call, Track.Source.MICROPHONE)
    }

    fun stopScreenShare() {
        val call = activeState.value ?: return
        if (!call.sharing.value) return
        call.sharing.value = false
        scope.launch {
            letGoOfScreen(call)
            trySend(call, Track.Source.SCREEN_SHARE)
            trySend(call, Track.Source.MICROPHONE)
        }
    }

    /** What there is besides its video while a screen is shared. */
    private fun letGoOfScreen(call: Call) {
        call.screen?.close()
        call.screen = null
        call.volume?.beside = null
        call.screenSound?.close()
        call.screenSound = null
    }

    /** The speaker or the earpiece; with a headset, for when it's gone or isn't used. */
    fun setSpeaker(on: Boolean) {
        val call = activeState.value ?: return
        setOutput(call, if (on) AudioDevice.Speakerphone::class.java else AudioDevice.Earpiece::class.java)
    }

    /** Where the sound comes from, of several there are with a headset. */
    fun setOutput(device: AudioDevice) {
        val call = activeState.value ?: return
        call.chosen = device.javaClass
        setOutput(call, device.javaClass)
    }

    private fun setOutput(call: Call, device: Class<out AudioDevice>) {
        if (device !in HEADSETS) {
            call.speaker.value = device == AudioDevice.Speakerphone::class.java
            // Not the headset was chosen: the other of the phone's own, then.
            if (call.chosen != null && call.chosen !in HEADSETS) call.chosen = device
        }
        applySpeaker(call)
    }

    /** There's one to choose besides the speaker. A call only finds out once it gets to the phone's sound, in the same way as here. */
    val earpiece by lazy {
        if (Build.VERSION.SDK_INT < 31) app.packageManager.hasSystemFeature(PackageManager.FEATURE_TELEPHONY)
        else app.getSystemService(AudioManager::class.java).availableCommunicationDevices.any { it.type == AudioDeviceInfo.TYPE_BUILTIN_EARPIECE }
    }

    /**
     * Where the sound comes from. LiveKit goes by this order whenever a device
     * comes or goes; one selected outright would stay when a headset connects.
     */
    private fun applySpeaker(call: Call) {
        (call.room?.audioHandler as? AudioSwitchHandler)?.preferredDeviceList = soundDevices(call.speaker.value, call.chosen)
    }

    /** Before getting into a room: how it uses the phone's sound. */
    private fun prepareSound(call: Call, room: Room) {
        val handler = room.audioHandler as? AudioSwitchHandler ?: return
        // Music pauses for the call, and goes on after it. By default, LiveKit ends it for good.
        handler.focusMode = AudioManager.AUDIOFOCUS_GAIN_TRANSIENT
        handler.registerAudioDeviceChangeListener { devices, device ->
            scope.launch {
                if (call.over || call.room !== room) return@launch
                val before = call.outputs.value
                // It has a microphone of its own, or the phone's sounds different with it.
                if (call.output.value?.let { it.javaClass != device?.javaClass } == true) call.volume?.forget()
                call.outputs.value = devices
                call.output.value = device
                darkenAtEar(device is AudioDevice.Earpiece)
                // Who connects a headset now wants to use it, whatever was chosen before.
                if (call.chosen != null && devices.any { it.isHeadset && it !in before }) {
                    call.chosen = null
                    applySpeaker(call)
                }
            }
        }
        applySpeaker(call)
        listenForSilence(call)
    }

    private var recordings: AudioManager.AudioRecordingCallback? = null

    /** Notice when Android lets nothing of the microphone through. */
    private fun listenForSilence(call: Call) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q || recordings != null) return
        val sound = app.getSystemService(AudioManager::class.java)
        val callback = object : AudioManager.AudioRecordingCallback() {
            override fun onRecordingConfigChanged(configs: List<AudioRecordingConfiguration>) {
                // The others are apps that listen for something else than a call.
                call.silenced.value = configs.any { it.clientAudioSource == MediaRecorder.AudioSource.VOICE_COMMUNICATION && it.isClientSilenced }
            }
        }
        recordings = callback
        sound.registerAudioRecordingCallback(callback, null)
    }

    private fun stopListeningForSilence() {
        recordings?.let { app.getSystemService(AudioManager::class.java).unregisterAudioRecordingCallback(it) }
        recordings = null
    }

    private val earLock by lazy {
        val power = app.getSystemService(PowerManager::class.java)
        if (!power.isWakeLockLevelSupported(PowerManager.PROXIMITY_SCREEN_OFF_WAKE_LOCK)) return@lazy null
        power.newWakeLock(PowerManager.PROXIMITY_SCREEN_OFF_WAKE_LOCK, "tether:call").apply { setReferenceCounted(false) }
    }

    /** Turn the screen off while the phone is at the ear, so the cheek presses nothing. */
    @SuppressLint("WakelockTimeout") // Until the call ends, however long.
    private fun darkenAtEar(on: Boolean) {
        val lock = earLock ?: return
        if (on) lock.acquire() else if (lock.isHeld) lock.release(PowerManager.RELEASE_FLAG_WAIT_FOR_NO_PROXIMITY)
    }

    /** Someone's picture has the whole display, or no longer. */
    fun setFullScreen(call: Call, on: Boolean) {
        if (call.fullScreen == on) return
        call.fullScreen = on
        announce(call)
    }

    /** The room of the last call is being left. */
    private var leaving: Job? = null

    /** Leave; in a DM, or as the last one out, tell the others it's over. */
    fun hangUp(sendEnd: Boolean = true) {
        val call = activeState.value ?: return
        // Who never got into someone else's call can't tell who's there.
        val alone = call.alone && (call.started || call.connected)
        call.over = true
        call.others?.over()
        stopRingback()
        activeState.value = null
        darkenAtEar(false)
        stopListeningForSilence()
        Volumes.deafened.value = false
        micBeforeDeafen = false
        CallService.stop(app)
        val room = call.room
        letGoOfScreen(call)
        // That takes a fifth of a second, in which nothing else could be drawn.
        if (room != null) leaving = scope.launch(Dispatchers.Default) {
            room.disconnect()
            // The rest holds up drawing, and the call's page is on its way down just now.
            delay(400)
            room.release()
        }
        val callId = call.callId
        val client = client
        if (sendEnd && callId != null && client != null && (call.dm || alone)) {
            scope.launch {
                runCatching { client.endCall(call.conversationId, callId, false) }
                    .onFailure { Log.w("Tether", "couldn't send the end of the call", it) }
            }
        } else if (!call.dm) {
            // The list says who's still in it.
            client?.leftCall(call.conversationId)
        }
        tether.callFinished()
    }

    private fun ring(conversationId: String, callId: String, fromUserId: String, video: Boolean) {
        val client = client ?: return
        val caller = runCatching { client.person(fromUserId).username }.getOrDefault("Someone")
        val conversation = runCatching { client.conversation(conversationId) }.getOrNull() ?: return
        val heading = if (conversation.kind == ConversationKind.GROUP) "$caller in ${conversation.title}" else caller
        val active = activeState.value
        if (active != null) {
            // Calling each other at once makes one call of it (the core's `start_call`).
            val same = if (active.callId == null) active.conversationId == conversationId else active.callId == callId
            if (!same) missed(conversationId, heading, video, "Called while you were in a call")
            return
        }
        stopRinging()
        val ringing = Ringing(conversationId, callId, heading, video, fromUserId, caller)
        ringingState.value = ringing
        rangAt = SystemClock.elapsedRealtime()
        // In the background (or with the screen off) the notification rings
        // and opens the ringing screen; in the app, the app does.
        if (tether.foreground) startRingtone() else notifyOf(ringing)
        ringTimeout = scope.launch {
            delay(RING_SECONDS * 1000)
            stopRinging()
            missed(conversationId, heading, video)
        }
    }

    private fun notifyOf(ringing: Ringing) {
        notified = true
        val left = RING_SECONDS * 1000 - (SystemClock.elapsedRealtime() - rangAt)
        if (left > 0) tether.notifications.incomingCall(ringing, left, quiet = hushed)
    }

    /** Tether isn't in front any more. If it rings, there must be something left to answer. */
    fun left() {
        val ringing = ringingState.value ?: return
        // The power button, as the ringing page keeps the screen on: that's to make it quiet.
        if (!app.getSystemService(PowerManager::class.java).isInteractive) hush()
        else if (!notified && tether.notifications.canRing) {
            silence()
            notifyOf(ringing)
        }
    }

    /** Make it quiet; it can still be answered. Whether there was anything to hear. */
    fun hush(): Boolean {
        val ringing = ringingState.value ?: return false
        if (hushed) return false
        hushed = true
        if (notified) notifyOf(ringing) else silence()
        return true
    }

    private fun missed(conversationId: String, heading: String, video: Boolean, text: String = if (video) "Missed video call" else "Missed call") {
        val hidden = runCatching { client?.notificationSettings()?.content }.getOrNull() == NotificationContent.NOTHING
        tether.notifications.missedCall(conversationId, heading.takeIf { !hidden }, text, video, free = activeState.value == null)
    }

    private fun ended(conversationId: String, callId: String, declined: Boolean) {
        val ringing = ringingState.value
        if (ringing != null && ringing.callId == callId) {
            stopRinging()
            missed(conversationId, ringing.caller, ringing.video)
        }
        val call = activeState.value ?: return
        if (call.conversationId != conversationId || call.callId != callId) return
        call.ended = true
        if (call.alone || (call.dm && call.rejoining)) {
            toast(if (declined) "Declined." else endedText(call))
            hangUp(sendEnd = false)
        }
    }

    /** The conversation's keys changed: the call switches to the new key. */
    private fun epochChanged(conversationId: String) {
        val call = activeState.value?.takeIf { it.conversationId == conversationId } ?: return
        val (callId, keys, room) = Triple(call.callId ?: return, call.keys ?: return, call.room ?: return)
        val key = runCatching { client?.callKey(conversationId, callId) }.getOrNull() ?: return
        keys.set(key.key, key.keyIndex.toInt())
        keys.encryptWithCurrentKey(room)
    }

    private fun stopRinging() {
        ringTimeout?.cancel()
        ringTimeout = null
        ringingState.value = null
        hushed = false
        notified = false
        tether.notifications.stopRinging()
        silence()
    }

    private fun silence() {
        ringtone?.stop()
        ringtone = null
        vibrator()?.cancel()
    }

    private fun startRingtone() {
        runCatching {
            val uri = RingtoneManager.getDefaultUri(RingtoneManager.TYPE_RINGTONE)
            ringtone = RingtoneManager.getRingtone(app, uri)?.apply {
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) isLooping = true
                play()
            }
            // As a call's: a phone that's set to silent stays still.
            val shaking = VibrationEffect.createWaveform(longArrayOf(0, 800, 800), 0)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                vibrator()?.vibrate(shaking, VibrationAttributes.createForUsage(VibrationAttributes.USAGE_RINGTONE))
            } else {
                @Suppress("DEPRECATION")
                vibrator()?.vibrate(shaking, AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_NOTIFICATION_RINGTONE).build())
            }
        }
    }

    /** What the caller hears while it rings at the other end. */
    private var ringback: ToneGenerator? = null

    private fun startRingback() {
        if (ringback != null) return
        // Android has no tone to spare now and then; the call goes on without.
        ringback = runCatching { ToneGenerator(AudioManager.STREAM_VOICE_CALL, 50) }.getOrNull()
        ringback?.startTone(ToneGenerator.TONE_SUP_RINGTONE)
    }

    private fun stopRingback() {
        ringback?.release()
        ringback = null
    }

    private fun vibrator(): Vibrator? = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
        (app.getSystemService(Context.VIBRATOR_MANAGER_SERVICE) as? VibratorManager)?.defaultVibrator
    } else {
        @Suppress("DEPRECATION")
        app.getSystemService(Context.VIBRATOR_SERVICE) as? Vibrator
    }

    private fun granted(permission: String) =
        ContextCompat.checkSelfPermission(app, permission) == PackageManager.PERMISSION_GRANTED

    private fun endedText(call: Call) =
        call.since.value?.let { "Call ended · ${clock(SystemClock.elapsedRealtime() - it)}" } ?: "Call ended."

    private fun toast(text: String) = Toast.makeText(app, text, Toast.LENGTH_SHORT).show()
}

/** What's there, and what was last for a [moment] longer once nothing is. */
internal fun <T : Any> Flow<T?>.lingering(moment: Long = 500): Flow<T?> = channelFlow {
    collectLatest { now ->
        if (now == null) delay(moment)
        send(now)
    }
}
