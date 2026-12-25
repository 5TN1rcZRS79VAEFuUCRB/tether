package xyz.t3500000.tether.ui

import kotlin.math.log10
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.Canvas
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
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowLeft
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.KeyboardArrowUp
import androidx.compose.material.icons.filled.Mic
import androidx.compose.material.icons.filled.Pause
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.outlined.Lock
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.Surface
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
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.graphicsLayer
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
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.core.content.edit
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import xyz.t3500000.tether.CoreSource
import xyz.t3500000.tether.core.Attachment
import xyz.t3500000.tether.core.TetherClient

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
        val most = runCatching { recorder.maxAmplitude }.getOrDefault(0)
        return if (most <= 0) 0f else (1f + 20f * log10(most / 32767f) / 50f).coerceIn(0f, 1f)
    }

    /** Stop and hand back the recording and how long it lasts; null if it was too short. */
    fun finish(): Pair<ByteArray, Long>? {
        val duration = elapsedMs()
        return try {
            recorder.stop()
            if (duration < SHORTEST_RECORDING_MS) null else file.readBytes() to duration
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

/** In place of the message box while it records: for how long, whether it hears you, and the way out. */
@Composable
internal fun RecordingBar(
    recorder: VoiceRecorder,
    /** The button is held down, and lets go to send. */
    held: Boolean,
    /** How far the finger has slid towards throwing it away, of 1. */
    slid: Float,
    onCancel: () -> Unit,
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
    val red = MaterialTheme.colorScheme.error
    val time = formatDuration(elapsed)
    Row(modifier.heightIn(min = 56.dp), verticalAlignment = Alignment.CenterVertically) {
        if (!held) IconButton(onCancel) { Icon(Icons.Default.Delete, "Throw Away the Recording") }
        Box(Modifier.padding(start = if (held) 16.dp else 4.dp).size(10.dp).background(red, CircleShape))
        Text(
            time,
            Modifier.padding(horizontal = 10.dp).semantics { contentDescription = "Recording, $time" },
            style = MaterialTheme.typography.bodyLarge.copy(fontFeatureSettings = "tnum"),
        )
        val color = MaterialTheme.colorScheme.primary
        Canvas(Modifier.weight(1f).height(32.dp)) {
            // The newest at the right, moving to the left.
            val step = 5.dp.toPx()
            val thick = 3.dp.toPx()
            levels.asReversed().forEachIndexed { index, level ->
                val x = size.width - thick / 2 - index * step
                if (x < 0f) return@forEachIndexed
                val tall = (size.height - thick) * level / 2
                drawLine(color, Offset(x, size.height / 2 - tall), Offset(x, size.height / 2 + tall), thick, StrokeCap.Round)
            }
        }
        if (held) {
            Row(
                Modifier.graphicsLayer {
                    translationX = -slid * 48.dp.toPx()
                    alpha = 1f - 0.7f * slid
                }.padding(start = 12.dp, end = 20.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(Icons.AutoMirrored.Filled.KeyboardArrowLeft, null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
                Text("Slide to cancel", color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium, maxLines = 1)
            }
        }
    }
}

/** As many as fit on the widest phone. */
private const val LEVELS = 160

/** Let go sooner than this, it was a tap. */
private const val TAP_MS = 350L

/**
 * Records while it's held down, and letting go sends it. Sliding away from it
 * throws the recording away, and sliding up lets it go on by itself, as a tap does.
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
    val large by animateFloatAsState(if (recording) 1f else 0f, label = "held")
    // Where the finger is on the screen: the button itself can move, as when the keyboard goes.
    val place = remember { arrayOfNulls<LayoutCoordinates>(1) }
    fun PointerInputChange.onScreen() = place[0]?.takeIf { it.isAttached }?.localToRoot(position) ?: position
    Box(
        modifier.size(48.dp).onPlaced { place[0] = it }.pointerInput(enabled, away) {
            if (!enabled) return@pointerInput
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
        if (recording) {
            // Over the messages, out of the way of the finger.
            Column(
                Modifier.offset(y = (-90).dp).requiredSize(40.dp, 76.dp)
                    .background(MaterialTheme.colorScheme.surfaceContainerHigh, CircleShape).padding(vertical = 10.dp),
                Arrangement.SpaceBetween,
                Alignment.CenterHorizontally,
            ) {
                Icon(Icons.Outlined.Lock, null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
                Icon(Icons.Default.KeyboardArrowUp, null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
        FilledIconButton(
            onRecord,
            Modifier.size(48.dp).graphicsLayer {
                scaleX = 1f + 0.3f * large
                scaleY = scaleX
            },
            enabled = enabled,
        ) { Icon(Icons.Default.Mic, "Record a Voice Message") }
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

    Surface(Modifier.padding(vertical = 2.dp), RoundedCornerShape(16.dp), MaterialTheme.colorScheme.surfaceContainerHigh) {
    Row(Modifier.padding(start = 8.dp, end = 12.dp, top = 8.dp, bottom = 4.dp), verticalAlignment = Alignment.CenterVertically) {
        FilledIconButton(onClick = { if (mine) Playback.toggleVoice() else Playback.playVoice(context, client, attachment) }) {
            Icon(if (playing) Icons.Default.Pause else Icons.Default.PlayArrow, if (playing) "Pause" else "Play")
        }
        Column(Modifier.padding(start = 4.dp).width(220.dp)) {
            Slider(
                value = (dragging ?: position.toFloat()).coerceIn(0f, length.coerceAtLeast(1).toFloat()),
                onValueChange = { dragging = it },
                onValueChangeFinished = {
                    val to = dragging?.toInt() ?: 0
                    dragging = null
                    // Moving it plays from there.
                    if (mine) Playback.seekVoice(to) else Playback.playVoice(context, client, attachment, to)
                },
                valueRange = 0f..length.coerceAtLeast(1).toFloat(),
                modifier = Modifier.height(28.dp).semantics { contentDescription = "Where it's at" },
            )
            val at = dragging?.toLong() ?: position.toLong()
            // As tall with the speed as without, so nothing moves.
            Row(Modifier.fillMaxWidth().height(28.dp).padding(start = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(
                    if (mine || dragging != null) "${formatDuration(at)} / ${formatDuration(length.toLong())}" else formatDuration(length.toLong()),
                    Modifier.weight(1f),
                    style = MaterialTheme.typography.labelMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                if (mine) SpeedButton()
            }
        }
    }
    }
}

/** How fast it plays; a tap goes on to the next speed. */
@Composable
private fun SpeedButton() {
    val shown = if (Playback.speed == 1.5f) "1.5×" else "${Playback.speed.toInt()}×"
    Box(
        Modifier
            .size(52.dp, 28.dp)
            .clip(CircleShape)
            .clickable(onClickLabel = "Change", role = Role.Button, onClick = Playback::nextSpeed)
            .semantics { contentDescription = "Speed $shown" }
            .padding(vertical = 2.dp)
            .background(MaterialTheme.colorScheme.secondaryContainer, CircleShape),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            shown,
            Modifier.clearAndSetSemantics {},
            style = MaterialTheme.typography.labelMedium,
            color = MaterialTheme.colorScheme.onSecondaryContainer,
        )
    }
}
