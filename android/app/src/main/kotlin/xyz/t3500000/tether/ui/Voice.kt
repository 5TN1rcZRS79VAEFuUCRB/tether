package xyz.t3500000.tether.ui

import android.content.Context
import android.media.AudioAttributes
import android.media.MediaDataSource
import android.media.MediaPlayer
import android.media.MediaRecorder
import android.os.Build
import android.os.SystemClock
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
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
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import java.io.File
import kotlinx.coroutines.Dispatchers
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
            recorder.release()
            file.delete()
        }
    }

    fun cancel() {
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
 * One sound plays at a time. Voice messages play here rather than in their
 * row, so one keeps going when new messages push it off the screen or you
 * scroll away; its row shows it again when it's back.
 */
internal object Playback {
    var current: MediaPlayer? = null
    var stopCurrent: (() -> Unit)? = null

    fun claim(player: MediaPlayer, stop: () -> Unit) {
        if (current !== player) stopCurrent?.invoke()
        current = player
        stopCurrent = stop
    }

    fun release(player: MediaPlayer) {
        if (current === player) {
            current = null
            stopCurrent = null
        }
    }

    /** The voice message playing or paused, by its blob id. */
    var voiceId by mutableStateOf<String?>(null)
        private set
    var voicePlaying by mutableStateOf(false)
        private set
    var voicePosition by mutableIntStateOf(0)
        private set
    var voiceLength by mutableIntStateOf(0)
        private set
    private var voicePlayer: MediaPlayer? = null

    fun stopVoice() {
        voicePlayer?.let {
            release(it)
            it.release()
        }
        voicePlayer = null
        voiceId = null
        voicePlaying = false
        voicePosition = 0
    }

    fun startVoice(player: MediaPlayer, id: String, from: Int?) {
        stopVoice()
        claim(player, ::stopVoice)
        voicePlayer = player
        voiceId = id
        voiceLength = player.duration.coerceAtLeast(0)
        player.setOnCompletionListener { stopVoice() }
        if (from != null && from > 0) seekVoice(from)
        player.start()
        voicePlaying = true
    }

    fun toggleVoice() {
        val player = voicePlayer ?: return
        if (voicePlaying) {
            player.pause()
            voicePlaying = false
        } else {
            claim(player, ::stopVoice)
            player.start()
            voicePlaying = true
        }
    }

    fun seekVoice(to: Int) {
        val player = voicePlayer ?: return
        if (Build.VERSION.SDK_INT >= 26) player.seekTo(to.toLong(), MediaPlayer.SEEK_CLOSEST) else player.seekTo(to)
        voicePosition = to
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
    val scope = rememberCoroutineScope()
    var loading by remember { mutableStateOf(false) }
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

    fun play(from: Int?) {
        if (loading) return
        scope.launch {
            loading = true
            try {
                val bytes = client.downloadAttachment(attachment)
                val created = withContext(Dispatchers.IO) {
                    MediaPlayer().apply {
                        setAudioAttributes(
                            AudioAttributes.Builder()
                                .setUsage(AudioAttributes.USAGE_MEDIA)
                                .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH)
                                .build(),
                        )
                        setDataSource(BytesSource(bytes))
                        prepare()
                    }
                }
                Playback.startVoice(created, attachment.fileId, from)
            } catch (_: Exception) {
                // Couldn't fetch or read it; the button stays as it was.
            } finally {
                loading = false
            }
        }
    }

    Surface(Modifier.padding(vertical = 2.dp), RoundedCornerShape(16.dp), MaterialTheme.colorScheme.surfaceContainerHigh) {
    Row(Modifier.padding(start = 8.dp, end = 12.dp, top = 8.dp, bottom = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        FilledIconButton(onClick = { if (mine) Playback.toggleVoice() else play(null) }) {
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
                    if (mine) Playback.seekVoice(to) else play(to)
                },
                valueRange = 0f..length.coerceAtLeast(1).toFloat(),
                modifier = Modifier.height(28.dp).semantics { contentDescription = "Where it's at" },
            )
            val at = dragging?.toLong() ?: position.toLong()
            Text(
                if (mine || dragging != null) "${formatDuration(at)} / ${formatDuration(length.toLong())}" else formatDuration(length.toLong()),
                Modifier.padding(start = 8.dp),
                style = MaterialTheme.typography.labelMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
    }
}
