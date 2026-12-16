package xyz.t3500000.tether.calls

import android.Manifest
import android.app.Application
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.media.Ringtone
import android.media.RingtoneManager
import android.os.Build
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import android.util.Log
import android.widget.Toast
import androidx.core.content.ContextCompat
import com.twilio.audioswitch.AudioDevice
import io.livekit.android.LiveKit
import io.livekit.android.RoomOptions
import io.livekit.android.audio.AudioBufferCallback
import io.livekit.android.audio.AudioSwitchHandler
import io.livekit.android.audio.ScreenAudioCapturer
import io.livekit.android.e2ee.E2EEOptions
import io.livekit.android.e2ee.E2EEState
import io.livekit.android.events.RoomEvent
import io.livekit.android.events.collect
import io.livekit.android.room.Room
import io.livekit.android.room.track.CameraPosition
import io.livekit.android.room.track.LocalAudioTrack
import io.livekit.android.room.track.LocalVideoTrack
import io.livekit.android.room.track.Track
import io.livekit.android.room.track.screencapture.ScreenCaptureParams
import java.nio.ByteBuffer
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import xyz.t3500000.tether.Tether
import xyz.t3500000.tether.core.CallJoin
import xyz.t3500000.tether.core.ConversationKind
import xyz.t3500000.tether.core.Event

private const val RING_SECONDS = 45L
private const val NO_ANSWER_SECONDS = 60L
/** The notification Android shows while the screen is shared. */
private const val SCREEN_NOTIFICATION = 2

/**
 * Mixes the phone's app sound into what the microphone hears; while the
 * microphone is muted, only the app sound goes out.
 */
private class ScreenSound(private val screen: ScreenAudioCapturer, private val voice: () -> Boolean) : AudioBufferCallback {
    override fun onBuffer(
        buffer: ByteBuffer,
        audioFormat: Int,
        channelCount: Int,
        sampleRate: Int,
        bytesRead: Int,
        captureTimeNs: Long,
    ): Long {
        if (!voice()) for (i in 0 until bytesRead) buffer.put(i, 0)
        return screen.onBuffer(buffer, audioFormat, channelCount, sampleRate, bytesRead, captureTimeNs)
    }
}

/** Someone is calling this phone. */
data class Ringing(
    val conversationId: String,
    val callId: String,
    val caller: String,
    val video: Boolean,
    /** Whose picture to show. */
    val callerUserId: String = "",
)

/** Ringing, answering and being in calls. One call at a time. */
class Calls(private val app: Application, val tether: Tether, private val scope: CoroutineScope) {
    private val ringingState = MutableStateFlow<Ringing?>(null)
    private val activeState = MutableStateFlow<Call?>(null)
    val ringing: StateFlow<Ringing?> = ringingState
    val active: StateFlow<Call?> = activeState

    private var ringtone: Ringtone? = null
    private var ringTimeout: Job? = null

    private val client get() = tether.client.value

    fun onEvent(event: Event) {
        if (event is Event.Ring || event is Event.CallEnded || event is Event.EpochChanged) Log.i("Tether", "call event: ${event::class.simpleName}")
        when (event) {
            is Event.Ring -> ring(event.conversationId, event.callId, event.fromUserId, event.video)
            is Event.CallHandled -> if (ringingState.value?.callId == event.callId) stopRinging()
            is Event.CallEnded -> ended(event.conversationId, event.callId, event.declined)
            is Event.EpochChanged -> epochChanged(event.conversationId)
            else -> Unit
        }
    }

    fun start(conversationId: String, video: Boolean) = open(conversationId, null, video)

    fun join(conversationId: String, callId: String, video: Boolean) {
        if (ringingState.value?.callId == callId) stopRinging()
        open(conversationId, callId, video)
    }

    fun answer() {
        val ringing = ringingState.value ?: return
        stopRinging()
        open(ringing.conversationId, ringing.callId, ringing.video)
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

    private fun open(conversationId: String, callId: String?, video: Boolean) {
        if (activeState.value != null) return
        val client = client ?: return
        val conversation = runCatching { client.conversation(conversationId) }.getOrNull() ?: return
        val call = Call(conversationId, conversation.title, conversation.kind == ConversationKind.DM, video)
        call.callId = callId
        call.joined = callId != null
        call.status.value = if (callId == null) "Calling…" else "Joining…"
        activeState.value = call
        CallService.show(app)
        scope.launch {
            try {
                val join = if (callId == null) client.startCall(conversationId, video) else client.joinCall(conversationId, callId)
                call.callId = join.callId
                connect(call, join)
            } catch (error: Exception) {
                Log.w("Tether", "couldn't join the call", error)
                if (!call.over) {
                    toast(error.message ?: "Couldn't join the call.")
                    hangUp()
                }
            }
        }
    }

    private suspend fun connect(call: Call, join: CallJoin) {
        // Loads WebRTC, which the keys live in.
        LiveKit.loggingLevel = io.livekit.android.util.LoggingLevel.INFO
        LiveKit.init(app)
        val keys = CallKeys(join.key, join.keyIndex.toInt())
        val room = LiveKit.create(
            app,
            RoomOptions(
                adaptiveStream = false,
                dynacast = true,
                e2eeOptions = E2EEOptions(keys), // AES-GCM, as on the desktop
            ),
        )
        call.keys = keys
        call.room = room
        if (call.over) {
            room.release()
            return
        }
        scope.launch { room.events.collect { event -> onRoomEvent(call, event) } }
        room.connect(join.url, join.token)
        if (call.over) return
        call.status.value = when {
            room.remoteParticipants.isNotEmpty() -> null
            call.joined -> "Waiting for others…"
            else -> "Ringing…"
        }
        if (room.remoteParticipants.isNotEmpty()) call.someoneCame = true
        val microphone = granted(Manifest.permission.RECORD_AUDIO)
        call.microphone.value = microphone
        if (microphone) room.localParticipant.setMicrophoneEnabled(true)
        if (call.video && granted(Manifest.permission.CAMERA)) {
            call.camera.value = runCatching { room.localParticipant.setCameraEnabled(true) }
                .onFailure { Log.w("Tether", "the camera didn't start", it) }
                .getOrDefault(false)
        }
        keys.encryptWithCurrentKey(room)
        applySpeaker(call)
        call.refresh()
        CallService.show(app)
        scope.launch { watchDecryption(call, room) }
        if (!call.someoneCame) {
            scope.launch {
                delay(NO_ANSWER_SECONDS * 1000)
                if (!call.over && !call.someoneCame) {
                    toast("No answer.")
                    hangUp()
                }
            }
        }
    }

    private fun onRoomEvent(call: Call, event: RoomEvent) {
        if (call.over) return
        when (event) {
            is RoomEvent.ParticipantConnected -> {
                call.someoneCame = true
                call.status.value = null
            }
            is RoomEvent.ParticipantDisconnected -> {
                event.participant.identity?.value?.let { call.undecryptable.remove(it) }
                if (event.room.remoteParticipants.isEmpty()) {
                    if (call.dm) {
                        toast("Call ended.")
                        hangUp()
                        return
                    }
                    call.status.value = "Waiting for others…"
                }
            }
            is RoomEvent.TrackPublished -> call.keys?.encryptWithCurrentKey(event.room)
            is RoomEvent.TrackSubscribed -> {
                Log.i("Tether", "subscribed to ${event.publication.source} from ${event.participant.identity?.value}")
                Volumes.apply(event.room)
            }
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
                toast("The call dropped.")
                hangUp(sendEnd = false)
                return
            }
            else -> Unit
        }
        call.refresh()
    }

    /**
     * The encryption state can stay OK while a wrong key turns everything
     * into noise, so also watch what arrives: packets coming in with nothing
     * decoding from them means the media can't be decrypted.
     */
    private suspend fun watchDecryption(call: Call, room: io.livekit.android.room.Room) {
        val debug = app.applicationInfo.flags and android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE != 0
        val last = mutableMapOf<String, Pair<Long, Long>>()
        val stalled = mutableMapOf<String, Int>()
        while (!call.over) {
            delay(3_000)
            var changed = false
            for (participant in room.remoteParticipants.values) {
                val identity = participant.identity?.value ?: continue
                var broken = false
                var working = false
                for (publication in participant.trackPublications.values) {
                    val track = publication.track ?: continue
                    val report = runCatching { track.getRTCStats() }.getOrNull() ?: continue
                    val inbound = report.statsMap.values.firstOrNull { it.type == "inbound-rtp" } ?: continue
                    fun number(name: String) = (inbound.members[name] as? Number)?.toLong() ?: 0L
                    val packets = number("packetsReceived")
                    val decoded = if (inbound.members["kind"] == "video") {
                        number("framesDecoded")
                    } else {
                        number("totalSamplesReceived") - number("concealedSamples")
                    }
                    if (debug) {
                        Log.i("Tether", "media from $identity ${publication.source}: packets=$packets decoded=$decoded level=${inbound.members["audioLevel"]}")
                    }
                    val key = publication.sid
                    val (oldPackets, oldDecoded) = last[key] ?: (packets to decoded)
                    last[key] = packets to decoded
                    if (packets > oldPackets) {
                        if (decoded > oldDecoded) {
                            stalled[key] = 0
                            working = true
                        } else if ((stalled[key] ?: 0).inc().also { stalled[key] = it } >= 2) {
                            broken = true
                        }
                    }
                }
                if (broken && call.undecryptable.add(identity)) changed = true
                if (working && !broken && call.undecryptable.remove(identity)) changed = true
            }
            if (changed) call.refresh()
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
        val room = call.room ?: return
        // Talking means listening too.
        if (on && Volumes.deafened.value) {
            micBeforeDeafen = false
            Volumes.deafened.value = false
            Volumes.apply(room)
        }
        if (on && !granted(Manifest.permission.RECORD_AUDIO)) {
            toast("Allow the microphone in Settings to talk.")
            return
        }
        call.microphone.value = on
        if (call.screenSound != null) {
            // The microphone track carries the screen's sound too, so it
            // stays on; ScreenSound leaves the voice out while muted.
            call.refresh()
            return
        }
        scope.launch {
            room.localParticipant.setMicrophoneEnabled(on)
            call.keys?.encryptWithCurrentKey(room)
            call.refresh()
        }
    }

    /** Film with the other camera, front or back. */
    fun switchCamera() {
        val call = activeState.value ?: return
        val track = call.room?.localParticipant?.getTrackPublication(Track.Source.CAMERA)?.track as? LocalVideoTrack ?: return
        val front = !call.frontCamera.value
        track.switchCamera(position = if (front) CameraPosition.FRONT else CameraPosition.BACK)
        call.frontCamera.value = front
        call.refresh()
    }

    fun setCamera(on: Boolean) {
        val call = activeState.value ?: return
        val room = call.room ?: return
        call.camera.value = on
        scope.launch {
            runCatching { room.localParticipant.setCameraEnabled(on) }
                .onFailure { toast("The camera didn't start.") ; call.camera.value = false }
            call.keys?.encryptWithCurrentKey(room)
            call.refresh()
            CallService.show(app)
        }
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
            val started = runCatching { room.localParticipant.setScreenShareEnabled(true, params) }
                .onFailure { Log.w("Tether", "couldn't share the screen", it) }
                .getOrDefault(false)
            if (!started) {
                toast("Couldn't share your screen.")
                return@launch
            }
            call.sharing.value = true
            startScreenSound(call, room)
            call.keys?.encryptWithCurrentKey(room)
            call.refresh()
        }
    }

    private suspend fun startScreenSound(call: Call, room: Room) {
        if (!granted(Manifest.permission.RECORD_AUDIO)) {
            toast("Allow the microphone in Settings to share your screen's sound too.")
            return
        }
        val screen = room.localParticipant.getTrackPublication(Track.Source.SCREEN_SHARE)?.track ?: return
        val capturer = runCatching { ScreenAudioCapturer.createFromScreenShareTrack(screen) }
            .onFailure { Log.w("Tether", "couldn't capture the screen's sound", it) }
            .getOrNull() ?: return
        // The sound goes out mixed into the microphone track, so that has to
        // be on even if muted (muting then only leaves the voice out).
        room.localParticipant.setMicrophoneEnabled(true)
        val microphone = room.localParticipant.getTrackPublication(Track.Source.MICROPHONE)?.track as? LocalAudioTrack
        if (microphone == null) {
            capturer.releaseAudioResources()
            return
        }
        microphone.setAudioBufferCallback(ScreenSound(capturer) { call.microphone.value })
        call.screenSound = capturer
    }

    fun stopScreenShare() {
        val call = activeState.value ?: return
        if (!call.sharing.value) return
        call.sharing.value = false
        val room = call.room ?: return
        scope.launch {
            stopScreenSound(call, room)
            runCatching { room.localParticipant.setScreenShareEnabled(false) }
            if (!call.microphone.value) room.localParticipant.setMicrophoneEnabled(false)
            call.refresh()
        }
    }

    private fun stopScreenSound(call: Call, room: Room?) {
        val capturer = call.screenSound ?: return
        call.screenSound = null
        (room?.localParticipant?.getTrackPublication(Track.Source.MICROPHONE)?.track as? LocalAudioTrack)
            ?.setAudioBufferCallback(null)
        capturer.releaseAudioResources()
    }

    fun setSpeaker(on: Boolean) {
        val call = activeState.value ?: return
        call.speaker.value = on
        applySpeaker(call)
    }

    private fun applySpeaker(call: Call) {
        val handler = call.room?.audioHandler as? AudioSwitchHandler ?: return
        val devices = handler.availableAudioDevices
        // A headset wins over both; otherwise speaker or earpiece as asked.
        val wanted = devices.firstOrNull { it is AudioDevice.BluetoothHeadset || it is AudioDevice.WiredHeadset }
            ?: devices.firstOrNull { if (call.speaker.value) it is AudioDevice.Speakerphone else it is AudioDevice.Earpiece }
            ?: return
        handler.selectDevice(wanted)
    }

    /** Leave; in a DM, or as the last one out, tell the others it's over. */
    fun hangUp(sendEnd: Boolean = true) {
        val call = activeState.value ?: return
        call.over = true
        activeState.value = null
        Volumes.deafened.value = false
        micBeforeDeafen = false
        CallService.stop(app)
        val room = call.room
        stopScreenSound(call, room)
        val alone = room == null || room.remoteParticipants.isEmpty()
        room?.disconnect()
        room?.release()
        val callId = call.callId
        val client = client
        if (sendEnd && callId != null && client != null && (call.dm || alone)) {
            scope.launch {
                runCatching { client.endCall(call.conversationId, callId, false) }
                    .onFailure { Log.w("Tether", "couldn't send the end of the call", it) }
            }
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
            if (active.callId != callId) tether.notifications.missedCall("$heading called while you were in a call", conversationId)
            return
        }
        stopRinging()
        val ringing = Ringing(conversationId, callId, heading, video, fromUserId)
        ringingState.value = ringing
        // In the background (or with the screen off) the notification rings
        // and opens the ringing screen; in the app, the app does.
        if (tether.foreground) startRingtone() else tether.notifications.incomingCall(ringing, RING_SECONDS)
        ringTimeout = scope.launch {
            delay(RING_SECONDS * 1000)
            stopRinging()
            tether.notifications.missedCall("Missed call from $heading", conversationId)
        }
    }

    private fun ended(conversationId: String, callId: String, declined: Boolean) {
        val ringing = ringingState.value
        if (ringing != null && ringing.callId == callId) {
            stopRinging()
            tether.notifications.missedCall("Missed call from ${ringing.caller}", conversationId)
        }
        val call = activeState.value ?: return
        val room = call.room
        if (call.conversationId == conversationId && call.callId == callId && (room == null || room.remoteParticipants.isEmpty())) {
            toast(if (declined) "Declined." else "Call ended.")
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
        tether.notifications.stopRinging()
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
            vibrator()?.vibrate(VibrationEffect.createWaveform(longArrayOf(0, 800, 800), 0))
        }
    }

    private fun vibrator(): Vibrator? = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
        (app.getSystemService(Context.VIBRATOR_MANAGER_SERVICE) as? VibratorManager)?.defaultVibrator
    } else {
        @Suppress("DEPRECATION")
        app.getSystemService(Context.VIBRATOR_SERVICE) as? Vibrator
    }

    private fun granted(permission: String) =
        ContextCompat.checkSelfPermission(app, permission) == PackageManager.PERMISSION_GRANTED

    private fun toast(text: String) = Toast.makeText(app, text, Toast.LENGTH_SHORT).show()
}
