package xyz.t3500000.tether.ui

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.media.MediaDataSource
import android.media.MediaPlayer
import android.media.MediaRecorder
import android.os.Build
import android.os.SystemClock
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Pause
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.core.content.edit
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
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

/** Plays from memory, so decrypted voice messages never touch the disk. */
internal class BytesSource(private val bytes: ByteArray) : MediaDataSource() {
    override fun readAt(position: Long, buffer: ByteArray, offset: Int, size: Int): Int {
        if (position >= bytes.size) return -1
        val count = minOf(size.toLong(), bytes.size - position).toInt()
        System.arraycopy(bytes, position.toInt(), buffer, offset, count)
        return count
    }

    override fun getSize(): Long = bytes.size.toLong()
    override fun close() {}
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
                val bytes = client.downloadAttachment(attachment)
                withContext(Dispatchers.IO) {
                    MediaPlayer().apply {
                        setAudioAttributes(Sound.speech)
                        setDataSource(BytesSource(bytes))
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
