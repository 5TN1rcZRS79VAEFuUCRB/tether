package xyz.t3500000.tether.calls

import android.annotation.SuppressLint
import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioPlaybackCaptureConfiguration
import android.media.AudioRecord
import android.media.projection.MediaProjection
import android.os.Build
import android.os.Process
import android.util.Log
import androidx.annotation.RequiresApi
import kotlin.concurrent.thread
import kotlin.math.max
import kotlin.math.min

/**
 * What the phone's apps play while its screen is shared. It goes out with the
 * voice ([AutomaticVolume.beside]), but the voice never waits for it, as it
 * does with LiveKit's ScreenAudioCapturer: that makes it late, and it skips.
 */
@RequiresApi(Build.VERSION_CODES.Q)
class ScreenSound(private val projection: MediaProjection) : AutoCloseable {
    @Volatile private var record: AudioRecord? = null
    @Volatile private var closed = false
    private var listens = false
    private val reserve = Reserve()

    /** The next 10 ms, from -32768 to 32767, or null while there's nothing. */
    fun next(count: Int): FloatArray? {
        if (!listens) {
            listens = true
            thread(name = "screen sound") { listen(count) }
        }
        return synchronized(reserve) { reserve.take(count) }
    }

    /** Android can take its time: to begin, and to notice that the sharing was stopped. */
    private fun listen(count: Int) {
        Process.setThreadPriority(Process.THREAD_PRIORITY_URGENT_AUDIO)
        val record = runCatching { recordOf(count * 100).apply { startRecording() } }
            .onFailure { Log.w("Tether", "couldn't capture the screen's sound", it) }
            .getOrNull() ?: return
        this.record = record
        val some = ShortArray(count)
        while (!closed) {
            val came = record.read(some, 0, count)
            if (came < 0) break
            if (came == 0) Thread.sleep(10) else synchronized(reserve) { reserve.put(some, came) }
        }
        record.release()
    }

    @SuppressLint("MissingPermission") // Calls looks for that first.
    private fun recordOf(rate: Int): AudioRecord {
        val sound = AudioFormat.Builder()
            .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
            .setSampleRate(rate)
            .setChannelMask(AudioFormat.CHANNEL_IN_MONO)
            .build()
        val apps = AudioPlaybackCaptureConfiguration.Builder(projection)
            .addMatchingUsage(AudioAttributes.USAGE_MEDIA)
            .addMatchingUsage(AudioAttributes.USAGE_GAME)
            .addMatchingUsage(AudioAttributes.USAGE_UNKNOWN)
            .build()
        return AudioRecord.Builder().setAudioFormat(sound).setAudioPlaybackCaptureConfig(apps).build()
    }

    override fun close() {
        closed = true
        // Or it waits for more. Unless it's gone already.
        runCatching { record?.stop() }
    }
}

/**
 * Sound that comes in pieces of any size, some of them late, and is taken 10 ms
 * at a time. So a little of it is kept back, more if that wasn't enough.
 */
internal class Reserve {
    private var kept = ShortArray(0)
    private var holds = 0

    /** How many times 10 ms there must be before any of it is taken. */
    private var enough = 3
    private var flows = false

    /** The least that was left over lately. */
    private var least = Int.MAX_VALUE
    private var taken = 0

    fun put(sound: ShortArray, count: Int) {
        if (holds + count > kept.size) kept = kept.copyOf(holds + count)
        sound.copyInto(kept, holds, 0, count)
        holds += count
        // The call's sound stood still.
        drop(max(holds - LIMIT, 0))
    }

    fun take(count: Int): FloatArray? {
        if (!flows && holds < enough * count) return null
        flows = holds >= count
        if (!flows) {
            enough = min(enough + 1, MOST)
            return null
        }
        val sound = FloatArray(count) { kept[it].toFloat() }
        drop(count)
        least = min(least, holds)
        if (++taken == LOOKS) {
            // What's always left over only makes it late.
            drop(max(least - enough * count, 0))
            least = Int.MAX_VALUE
            taken = 0
        }
        return sound
    }

    private fun drop(count: Int) {
        kept.copyInto(kept, 0, count, holds)
        holds -= count
    }

    private companion object {
        const val MOST = 10

        /** Three seconds. */
        const val LOOKS = 300

        /** A fifth of a second. */
        const val LIMIT = 9_600
    }
}
