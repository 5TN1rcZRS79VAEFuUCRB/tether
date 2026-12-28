package xyz.t3500000.tether.ui

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.media.MediaPlayer
import android.media.MediaRecorder
import android.os.Build
import android.os.SystemClock
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.foundation.layout.requiredWidth
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.PointerInputChange
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.core.content.edit
import java.io.File
import kotlin.math.log10
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import xyz.t3500000.tether.CoreSource
import xyz.t3500000.tether.core.Attachment
import xyz.t3500000.tether.core.TetherClient
import xyz.t3500000.tether.look.Hue
import xyz.t3500000.tether.look.Icon
import xyz.t3500000.tether.look.Levels
import xyz.t3500000.tether.look.LocalMine
import xyz.t3500000.tether.look.Shade
import xyz.t3500000.tether.look.Sign
import xyz.t3500000.tether.look.SignButton
import xyz.t3500000.tether.look.Wave
import xyz.t3500000.tether.look.look
import xyz.t3500000.tether.look.saysButton
import xyz.t3500000.tether.look.saysWhere
import xyz.t3500000.tether.look.speaker

/** Recordings shorter than this are taken as a slip and dropped. */
const val SHORTEST_RECORDING_MS = 700L

/**
 * Records a voice message: Ogg Opus where the phone can (Android 10 and
 * later), MP4 AAC before that. The file sits in the app's private cache only
 * until it's sent or thrown away.
 */
class VoiceRecorder(context: Context) {
    private val file = File(context.cacheDir, "voice-recording")
    private val recorder: MediaRecorder =
        if (Build.VERSION.SDK_INT >= 31) MediaRecorder(context) else @Suppress("DEPRECATION") MediaRecorder()
    val mime: String = if (Build.VERSION.SDK_INT >= 29) "audio/ogg" else "audio/mp4"
    val startedAt: Long = SystemClock.elapsedRealtime()

    /** How loud it was whenever that was asked, as amplitudes of 1. */
    private val moments = mutableListOf<Float>()

    init {
        // It's quiet while you talk.
        Playback.pauseAll()
        Sound.take(context, AudioManager.AUDIOFOCUS_GAIN_TRANSIENT_EXCLUSIVE) {}
        recorder.setAudioSource(MediaRecorder.AudioSource.MIC)
        if (Build.VERSION.SDK_INT >= 29) {
            recorder.setOutputFormat(MediaRecorder.OutputFormat.OGG)
            recorder.setAudioEncoder(MediaRecorder.AudioEncoder.OPUS)
        } else {
            recorder.setOutputFormat(MediaRecorder.OutputFormat.MPEG_4)
            recorder.setAudioEncoder(MediaRecorder.AudioEncoder.AAC)
        }
        recorder.setAudioChannels(1)
        recorder.setAudioSamplingRate(48_000)
        recorder.setAudioEncodingBitRate(32_000)
        recorder.setOutputFile(file.path)
        try {
            recorder.prepare()
            recorder.start()
        } catch (failure: Exception) {
            Sound.giveBack()
            recorder.release()
            file.delete()
            throw failure
        }
    }

    fun elapsedMs(): Long = SystemClock.elapsedRealtime() - startedAt

    /** How loud it got since this was last asked, of 1: quiet talk is well above 0, as ears have it. */
    fun loudness(): Float {
        val most = runCatching { recorder.maxAmplitude }.getOrDefault(0) / 32767f
        moments += most
        return if (most <= 0) 0f else (1f + 20f * log10(most) / 50f).coerceIn(0f, 1f)
    }

    /** Stop and hand back the recording; null if it was too short. */
    fun finish(): Recording? {
        val duration = elapsedMs()
        return try {
            recorder.stop()
            if (duration < SHORTEST_RECORDING_MS) null else Recording(file.readBytes(), duration, moments.toList())
        } catch (failure: RuntimeException) {
            null // Stopped before anything was recorded.
        } finally {
            Sound.giveBack()
            recorder.release()
            file.delete()
        }
    }

    fun cancel() {
        Sound.giveBack()
        runCatching { recorder.stop() }
        recorder.release()
        file.delete()
    }
}

/** What was recorded, how long it lasts and how loud all its moments are, as amplitudes of 1. */
class Recording(val bytes: ByteArray, val milliseconds: Long, val moments: List<Float>)

/**
 * Asks other apps to be quiet while something plays or is recorded, and lets
 * them go on after it.
 */
internal object Sound {
    private var focus: AudioFocusRequest? = null
    private var taken: Context? = null
    private var pause: () -> Unit = {}

    /** Headphones came out: not on through the speaker, for all to hear. */
    private val unplugged = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) = pause()
    }

    /** `onLost` runs when something else needs to be heard, such as a call. */
    @Synchronized
    fun take(context: Context, how: Int = AudioManager.AUDIOFOCUS_GAIN_TRANSIENT, onLost: () -> Unit) {
        giveBack()
        // The app's own: only what asked for it can give it back.
        val app = context.applicationContext
        val audio = app.getSystemService(AudioManager::class.java)
        // On a call it's quiet already, and the call keeps the sound.
        if (audio.mode == AudioManager.MODE_IN_COMMUNICATION || audio.mode == AudioManager.MODE_IN_CALL) return
        pause = onLost
        taken = app
        app.registerReceiver(unplugged, IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY))
        focus = AudioFocusRequest.Builder(how)
            .setAudioAttributes(speech)
            .setOnAudioFocusChangeListener { change ->
                if (change == AudioManager.AUDIOFOCUS_LOSS || change == AudioManager.AUDIOFOCUS_LOSS_TRANSIENT) pause()
            }
            .build()
            .also(audio::requestAudioFocus)
    }

    @Synchronized
    fun giveBack() {
        val app = taken ?: return
        focus?.let { app.getSystemService(AudioManager::class.java).abandonAudioFocusRequest(it) }
        app.unregisterReceiver(unplugged)
        focus = null
        taken = null
        pause = {}
    }

    val speech: AudioAttributes = AudioAttributes.Builder()
        .setUsage(AudioAttributes.USAGE_MEDIA)
        .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH)
        .build()
}

/**
 * One sound plays at a time. Voice messages play here rather than in their
 * row, so one keeps going when new messages push it off the screen or you
 * scroll away; its row shows it again when it's back.
 */
internal object Playback {
    private val scope = MainScope()
    private var current: MediaPlayer? = null
    private var stopCurrent: (() -> Unit)? = null

    fun claim(player: MediaPlayer, stop: () -> Unit) {
        if (current !== player) stopCurrent?.invoke()
        current = player
        stopCurrent = stop
    }

    fun pauseAll() {
        stopCurrent?.invoke()
    }

    fun release(player: MediaPlayer) {
        if (current === player) {
            current = null
            stopCurrent = null
        }
    }

    /** The voice message playing or paused, by its file id. */
    var voiceId by mutableStateOf<String?>(null)
        private set
    var voicePlaying by mutableStateOf(false)
        private set
    var voicePosition by mutableIntStateOf(0)
        private set
    var voiceLength by mutableIntStateOf(0)
        private set

    /** The one being fetched, to play once it's here. */
    var voiceLoading by mutableStateOf<String?>(null)
        private set

    /** How fast they play: the next ones too, until you change it. */
    var speed by mutableFloatStateOf(1f)
        private set

    /** The one to go on with after this one, if any: the open chat knows. */
    var following: (String) -> Attachment? = { null }
    private var voicePlayer: MediaPlayer? = null
    private lateinit var context: Context

    private fun settings() = context.getSharedPreferences("ui", Context.MODE_PRIVATE)

    fun stopVoice() {
        voiceLoading = null
        voicePlayer?.let {
            release(it)
            it.release()
            Sound.giveBack()
        }
        voicePlayer = null
        voiceId = null
        voicePlaying = false
        voicePosition = 0
    }

    /** Fetch a voice message and play it, from there if given. */
    fun playVoice(context: Context, client: TetherClient, attachment: Attachment, from: Int? = null) {
        val id = attachment.fileId
        if (voiceLoading == id) return
        this.context = context.applicationContext
        voiceLoading = id
        scope.launch {
            // It stays as it was if it couldn't be fetched or read.
            val player = runCatching {
                val sound = CoreSource(client.openAttachment(attachment))
                withContext(Dispatchers.IO) {
                    MediaPlayer().apply {
                        setAudioAttributes(Sound.speech)
                        setDataSource(sound)
                        prepare()
                    }
                }
            }.getOrNull()
            // Another was chosen meanwhile, or the chat was left.
            if (voiceLoading != id) {
                player?.release()
                return@launch
            }
            voiceLoading = null
            if (player == null) return@launch
            stopVoice()
            claim(player, ::pauseVoice)
            voicePlayer = player
            voiceId = id
            voiceLength = player.duration.coerceAtLeast(0)
            speed = settings().getFloat("voice speed", 1f)
            player.setOnCompletionListener {
                val next = following(id)
                stopVoice()
                if (next != null) playVoice(context, client, next)
            }
            if (from != null && from > 0) seekVoice(from)
            resumeVoice()
        }
    }

    private fun resumeVoice() {
        val player = voicePlayer ?: return
        claim(player, ::pauseVoice)
        Sound.take(context, onLost = ::pauseVoice)
        // Setting the speed starts it, too.
        runCatching { player.playbackParams = player.playbackParams.setSpeed(speed) }
        player.start()
        voicePlaying = true
    }

    private fun pauseVoice() {
        if (!voicePlaying) return
        voicePlayer?.pause()
        voicePlaying = false
        Sound.giveBack()
    }

    fun toggleVoice() = if (voicePlaying) pauseVoice() else resumeVoice()

    fun seekVoice(to: Int) {
        voicePlayer?.seekTo(to.toLong(), MediaPlayer.SEEK_CLOSEST)
        voicePosition = to
    }

    fun nextSpeed() {
        speed = when (speed) { 1f -> 1.5f; 1.5f -> 2f; else -> 1f }
        settings().edit { putFloat("voice speed", speed) }
        val player = voicePlayer?.takeIf { voicePlaying } ?: return
        runCatching { player.playbackParams = player.playbackParams.setSpeed(speed) }
    }

    /** Catch up with where it's at; called while its row is on screen. */
    fun tick() {
        voicePlayer?.takeIf { voicePlaying }?.let { voicePosition = it.currentPosition }
    }
}

fun formatDuration(milliseconds: Long): String {
    val seconds = (milliseconds + 500) / 1000
    return "%d:%02d".format(seconds / 60, seconds % 60)
}

/** Over the message box while it records: for how long, and whether it hears you. */
@Composable
internal fun RecordingBar(
    recorder: VoiceRecorder,
    /** The button is held down, and lets go to send. */
    held: Boolean,
    /** How far the finger has slid towards throwing it away, of 1. */
    slid: Float,
    modifier: Modifier = Modifier,
) {
    var elapsed by remember(recorder) { mutableLongStateOf(0L) }
    val levels = remember(recorder) { mutableStateListOf<Float>() }
    LaunchedEffect(recorder) {
        while (true) {
            elapsed = recorder.elapsedMs()
            levels += recorder.loudness()
            if (levels.size > LEVELS) levels.removeAt(0)
            delay(80)
        }
    }
    val time = formatDuration(elapsed)
    val turn = if (LocalLayoutDirection.current == LayoutDirection.Rtl) -1 else 1
    Row(
        // What's under it is still there, but not to be tapped.
        modifier.pointerInput(Unit) { awaitPointerEventScope { while (true) awaitPointerEvent().changes.forEach { it.consume() } } }
            .padding(start = 10.dp),
        Arrangement.spacedBy(10.dp), Alignment.CenterVertically,
    ) {
        // What's read out is recorded, too.
        val says = minutesSoFar(elapsed)?.let { "Recording for $it" } ?: "Recording"
        Text(time, Modifier.clearAndSetSemantics { contentDescription = says }, Shade.dim, style = timeWords, maxLines = 1)
        if (held) {
            Row(
                Modifier.weight(1f).graphicsLayer {
                    translationX = -60.dp.toPx() * slid * turn
                    alpha = 1f - slid
                }.padding(end = 20.dp),
                Arrangement.spacedBy(4.dp, Alignment.CenterHorizontally), Alignment.CenterVertically,
            ) {
                Icon(Sign.ChevronLeft, null, tint = Shade.dim, across = 16.dp)
                Text("Slide to Cancel", color = Shade.dim, style = timeWords, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        } else Levels(levels, Modifier.weight(1f).padding(end = 10.dp))
    }
}

private val timeWords = look(14.0).copy(fontFeatureSettings = "tnum")

/** As many as fit on the widest screen. */
private const val LEVELS = 160

/** Let go sooner than this, it was a tap. */
private const val TAP_MS = 350L

/**
 * Records while it's held down, and letting go sends it. Sliding away from it
 * throws the recording away, and sliding up lets it go on by itself, as a tap
 * does: then it's the button that sends it.
 */
@Composable
internal fun RecordButton(
    /** What it's recording to: none if that didn't start. */
    recorder: VoiceRecorder?,
    held: Boolean,
    enabled: Boolean,
    onRecord: () -> Unit,
    onHeld: (Boolean) -> Unit,
    onSlid: (Float) -> Unit,
    onCancel: () -> Unit,
    onSend: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val touch = LocalHapticFeedback.current
    val now by rememberUpdatedState(recorder)
    val record by rememberUpdatedState(onRecord)
    val cancel by rememberUpdatedState(onCancel)
    val send by rememberUpdatedState(onSend)
    val away = if (LocalLayoutDirection.current == LayoutDirection.Rtl) 1f else -1f
    val recording = recorder != null && held
    val alone = recorder != null && !held
    val large by animateFloatAsState(if (recording) 1f else 0f, label = "held")
    // Where the finger is on the screen: the button itself can move, as when the keyboard goes.
    val place = remember { arrayOfNulls<LayoutCoordinates>(1) }
    fun PointerInputChange.onScreen() = place[0]?.takeIf { it.isAttached }?.localToRoot(position) ?: position
    Box(
        modifier.size(38.dp).onPlaced { place[0] = it }.then(
            if (alone) Modifier.saysButton("Send the Recording", does = onSend)
            else Modifier.saysButton("Record a Voice Message", enabled, onRecord),
        ).pointerInput(enabled, away, alone) {
            if (!enabled || alone) return@pointerInput
            awaitEachGesture {
                // Before the button gets it, which is there for keyboards and screen readers.
                val down = awaitFirstDown(pass = PointerEventPass.Initial)
                down.consume()
                val from = down.onScreen()
                touch.performHapticFeedback(HapticFeedbackType.ContextClick)
                onHeld(true)
                try {
                    record()
                    while (true) {
                        val change = awaitPointerEvent(PointerEventPass.Initial).changes.firstOrNull { it.id == down.id } ?: break
                        if (!change.pressed) {
                            // Taken away, by a call say, it goes on by itself.
                            val letGo = !change.isConsumed && change.uptimeMillis - down.uptimeMillis >= TAP_MS
                            if (letGo && now != null) send()
                            break
                        }
                        change.consume()
                        val moved = change.onScreen() - from
                        val slid = moved.x * away / CANCEL_AT.toPx()
                        onSlid(slid.coerceIn(0f, 1f))
                        if (slid >= 1f) {
                            touch.performHapticFeedback(HapticFeedbackType.Reject)
                            cancel()
                            break
                        }
                        if (-moved.y >= LOCK_AT.toPx()) {
                            touch.performHapticFeedback(HapticFeedbackType.ToggleOn)
                            break
                        }
                    }
                } finally {
                    onHeld(false)
                    onSlid(0f)
                }
            }
        },
        contentAlignment = Alignment.Center,
    ) {
        if (alone) return@Box SendButton(true, onSend)
        if (recording) {
            // Over the messages, out of the way of the finger.
            Column(
                Modifier.offset(y = (-90).dp).requiredWidth(38.dp).background(Shade.higher, CircleShape).padding(vertical = 11.dp),
                Arrangement.spacedBy(8.dp),
                Alignment.CenterHorizontally,
            ) {
                Icon(Sign.LockKeyhole, null, tint = Shade.dim, across = 18.dp)
                Icon(Sign.ChevronUp, null, tint = Shade.dim, across = 14.dp)
            }
        }
        val mine = LocalMine.current
        Box(
            Modifier.requiredSize(38.dp).graphicsLayer {
                scaleX = 0.6f + 1.1f * large
                scaleY = scaleX
                alpha = large
            }.background(mine.line, CircleShape),
        )
        SignButton(
            "Record a Voice Message", Sign.Mic, room = 38.dp, tint = lerp(Shade.dim, mine.on, large), enabled = enabled, onClick = onRecord,
        )
    }
}

/** How far to slide from the button to throw a recording away, */
private val CANCEL_AT = 120.dp

/** and up, to let it go on by itself. */
private val LOCK_AT = 72.dp

@Composable
fun VoiceMessage(client: TetherClient, attachment: Attachment) {
    val context = LocalContext.current
    // Where the slider is while you drag it.
    var dragging by remember { mutableStateOf<Float?>(null) }
    val mine = Playback.voiceId == attachment.fileId
    val playing = mine && Playback.voicePlaying
    val length = if (mine && Playback.voiceLength > 0) Playback.voiceLength else attachment.durationMs?.toInt() ?: 0
    val position = if (mine) Playback.voicePosition else 0
    LaunchedEffect(playing) {
        while (playing) {
            Playback.tick()
            delay(200)
        }
    }

    val hue = speaker
    fun part(milliseconds: Float) = if (length > 0) (milliseconds / length).coerceIn(0f, 1f) else 0f
    val at = dragging ?: position.toFloat()
    // As tall with the speed as without, so nothing moves.
    Row(Modifier.padding(vertical = 2.dp).heightIn(min = 40.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
        Box(
            Modifier.size(36.dp).clip(CircleShape).background(hue.middle)
                .clickable(role = Role.Button) { if (mine) Playback.toggleVoice() else Playback.playVoice(context, client, attachment) },
            Alignment.Center,
        ) {
            Icon(
                if (playing) Sign.Pause else Sign.Play, if (playing) "Pause" else "Play",
                if (playing) Modifier else Modifier.offset(x = 1.dp), hue.line, 17.dp,
            )
        }
        val (gone, whole) = formatDuration(at.toLong()) to formatDuration(length.toLong())
        // Moving it plays from there.
        fun move(part: Float) {
            dragging = null
            val to = (part * length).toInt()
            if (mine) Playback.seekVoice(to) else Playback.playVoice(context, client, attachment, to)
        }
        // The longer it takes, the longer the line, as far as there's room.
        val wide = (110 + 3 * (attachment.durationMs?.toLong() ?: 0) / 1000).coerceAtMost(190).toInt().dp
        Wave(
            part(at), hue, attachment.loudness,
            Modifier.weight(1f, fill = false).widthIn(max = wide).fillMaxWidth()
                .saysWhere(part(at), playing, { "${formatDuration((it * length).toLong())} of $whole" }) { move(it) },
            onMove = { dragging = it * length }, onEnd = { move(it) },
        )
        Text(
            if (mine || dragging != null) "$gone / $whole" else whole, Modifier.semantics { contentDescription = "Voice message, $whole" },
            Shade.dim, style = lengthWords, maxLines = 1, softWrap = false,
        )
        if (mine) SpeedButton(hue)
    }
}

private val lengthWords = look(13.0).copy(fontFeatureSettings = "tnum")
private val speedWords = look(13.0, FontWeight.SemiBold)

/** How fast it plays; a tap goes on to the next speed. */
@Composable
private fun SpeedButton(hue: Hue) {
    val shown = if (Playback.speed == 1.5f) "1.5×" else "${Playback.speed.toInt()}×"
    Box(
        Modifier.clip(RoundedCornerShape(9.dp)).background(hue.middle)
            .clickable(onClickLabel = "Change", role = Role.Button, onClick = Playback::nextSpeed)
            .semantics { contentDescription = "Speed $shown" }.defaultMinSize(40.dp, 27.dp).padding(horizontal = 6.dp),
        Alignment.Center,
    ) { Text(shown, Modifier.clearAndSetSemantics {}, hue.line, style = speedWords, maxLines = 1) }
}
