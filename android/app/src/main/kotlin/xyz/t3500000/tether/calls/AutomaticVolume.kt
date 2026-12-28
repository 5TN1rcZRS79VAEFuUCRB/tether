package xyz.t3500000.tether.calls

import io.livekit.android.audio.AudioProcessorInterface
import io.livekit.android.audio.AudioProcessorOptions
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.exp
import kotlin.math.log10
import kotlin.math.max
import kotlin.math.min
import kotlin.math.pow
import kotlin.math.roundToInt
import kotlin.math.sin
import kotlin.math.sqrt

/**
 * Makes everybody about as loud as the others, whatever their microphone is
 * like. The one WebRTC has for phones doesn't lift a quiet microphone by more
 * than 12 dB, and it squeezes every voice; the better one that Tether for
 * computers uses can't be switched on here. This does the same: it learns how
 * loud somebody talks and sets the volume by that, slowly, so that a voice
 * keeps its louds and softs.
 *
 * It gets the sound after the echo and the noise are gone. Levels are in
 * decibels below the loudest there can be, for 10 ms at a time.
 *
 * While somebody is [muted], nothing of their voice gets any further.
 */
class AutomaticVolume(
    start: Double = min(remembered - 3, 12.0),
    private val clock: () -> Long = System::nanoTime,
    private val muted: () -> Boolean = { false },
) {
    private val rumble = Rumble()
    @Volatile private var voice = VoiceLevel()
    private var ceiling = Ceiling(TOP * FULL)

    /** What the microphone's sound is made louder by. */
    var gain = start
        private set
    private var volume = 0f

    /** When there was something last. */
    private var heard = 0L

    /** How loud the others are played: the microphone may hear a little of that. */
    @Volatile private var others = SILENCE

    /**
     * What goes out besides the voice, 10 ms at a time: the sound of a shared
     * screen. It stays as it is, and a loud game doesn't make the voice quieter.
     */
    @Volatile var beside: ((count: Int) -> FloatArray?)? = null

    /** For LiveKit: the microphone's sound once it's done with it, and what the others say before it's played. */
    val processors
        get() = AudioProcessorOptions(
            capturePostProcessor = Passing("automatic volume", changes = true) { sound, count ->
                process(sound, count, count * 100)
                beside?.invoke(count)?.let { addTo(sound, it, count) }
            },
            renderPreProcessor = Passing("the others", changes = false, ::play),
        )

    /** There's another microphone now. The volume stays until somebody talks. */
    fun forget() {
        voice = VoiceLevel()
    }

    /** The next 10 ms of the microphone, from -[FULL] to [FULL]. They come out 3 ms later. */
    fun process(sound: FloatArray, count: Int, rate: Int) {
        // WebRTC records nothing while the microphone is off, and starts again
        // for a shared screen's sound, muted or not: so it begins with silence.
        val now = clock()
        if (now - heard > PAUSE) {
            volume = 0f
            ceiling = Ceiling(TOP * FULL)
        }
        heard = now
        val muted = muted()
        rumble.process(sound, count, rate)
        if (!muted) follow(sound, count, rate)
        others = max(others - FADES, SILENCE)
        val before = volume
        volume = if (muted) 0f else factor(gain)
        for (at in 0 until count) sound[at] *= before + (volume - before) * (at + 1) / count
        ceiling.process(sound, count, rate)
    }

    private fun follow(sound: FloatArray, count: Int, rate: Int) {
        val voice = voice
        val talks = voice.hear(sound, count, rate, others - ECHO)
        if (!voice.known) return
        val wished = wished(voice)
        gain += when {
            wished < gain -> max(wished - gain, -STEP)
            // What isn't a voice isn't made louder and louder.
            talks -> min(wished - gain, STEP)
            else -> 0.0
        }
        remembered = gain
    }

    /** The next 10 ms of what the others say. */
    fun play(sound: FloatArray, count: Int) {
        others = max(others, decibels(loudness(sound, count)))
    }

    private fun addTo(sound: FloatArray, other: FloatArray, count: Int) {
        // The microphone may hear that too, from the phone's speaker.
        play(other, count)
        // Together they never get louder than the loudest there can be.
        for (at in 0 until count) sound[at] += other[at] * (1 - TOP)
    }

    private fun wished(voice: VoiceLevel): Double {
        // A microphone that hears much besides the voice isn't turned up as far.
        val most = max(NOISE - voice.noise, LOUDER_ANYWAY)
        return min(TARGET - voice.level, min(MOST, most))
    }

    companion object {
        /** The loudest a sample can be. */
        const val FULL = 32_768f

        /** How loud a voice is to be, as from Tether for computers. */
        private const val TARGET = -21.5

        /** And its loudest moments, as a share of [FULL]: there it leaves room for what else plays. */
        private const val TOP = 0.5f

        private const val MOST = 26.0

        /** Not so loud that the noise between two words is louder than this, unless it's only turned up a little. */
        private const val NOISE = -48.0
        private const val LOUDER_ANYWAY = 12.0

        /** In nanoseconds, a tenth of a second. */
        private const val PAUSE = 100_000_000L

        /** The most it changes in 10 ms. */
        private const val STEP = 0.24

        /** What the microphone hears of the others is at least this much quieter than they are, and may come a moment later. */
        private const val ECHO = 30.0
        private const val FADES = 0.2

        /** What the last call ended with. */
        @Volatile private var remembered = 9.0

        internal const val SILENCE = -120.0

        /** From 0 to 1. */
        internal fun loudness(sound: FloatArray, count: Int): Double {
            var squares = 0.0
            for (at in 0 until count) squares += sound[at].toDouble() * sound[at]
            return if (count > 0) sqrt(squares / count) / FULL else 0.0
        }

        internal fun decibels(loudness: Double) = max(20 * log10(loudness), SILENCE)

        internal fun factor(decibels: Double) = 10.0.pow(decibels / 20).toFloat()
    }
}

/**
 * Takes out what's below any voice: rumble, breath on the microphone, a
 * constant offset. WebRTC's own filter reaches into the voice itself (28 dB off
 * at 70 Hz and 14 dB at 80 Hz, the pitch of many a man's), which leaves people
 * sounding thin. The same as in Tether for computers (RumbleFilter).
 */
internal class Rumble {
    private var rate = 0
    private var first = 0.0
    private var second = 0.0
    private var b = 1.0
    private var a1 = 0.0
    private var a2 = 0.0

    fun process(sound: FloatArray, count: Int, rate: Int) {
        if (rate != this.rate && rate > 0) {
            this.rate = rate
            first = 0.0
            second = 0.0
            // Second-order Butterworth: 3 dB off at 50 Hz, 1 dB at 70 Hz.
            val angle = 2 * PI * LOWEST / rate
            val alpha = sin(angle) / sqrt(2.0)
            b = (1 + cos(angle)) / 2 / (1 + alpha)
            a1 = -2 * cos(angle) / (1 + alpha)
            a2 = (1 - alpha) / (1 + alpha)
        }
        for (at in 0 until count) {
            val x = sound[at]
            val y = b * x + first
            first = -2 * b * x - a1 * y + second
            second = b * x - a2 * y
            sound[at] = y.toFloat()
        }
    }

    private companion object {
        const val LOWEST = 50.0
    }
}

/** Learns how loud somebody talks, and how loud it is while they don't. In decibels, 10 ms at a time. */
internal class VoiceLevel {
    /** Now: it goes by the last seconds of talk, or by the last one or two if those were louder or quieter. */
    private val now = Usually(400, 1_000)
    private val lately = Usually(150, 1_000)

    /** In this call. What's much quieter than that is rather somebody else in the room, or a television. */
    private val usual = Usually(6_000, 6_000)

    val known get() = now.heard >= ENOUGH
    var level = 0.0
        private set

    /** The least there was in this stretch of time and in the one before. */
    val noise get() = min(least, leastBefore)
    private var least = 0.0
    private var leastBefore = 0.0
    private var stretch = -1

    private val tone = Tone()

    /** For how long there has been a sound, and what isn't counted yet of its last moments: it may turn out to be a knock or a breath. */
    private var lasts = 0
    private val waiting = DoubleArray(LASTS)
    private var waits = 0

    /** The next 10 ms. Whether that's somebody talking, and louder than [echo]. */
    fun hear(sound: FloatArray, count: Int, rate: Int, echo: Double): Boolean {
        val loudness = AutomaticVolume.loudness(sound, count)
        val decibels = AutomaticVolume.decibels(loudness)
        tone.hear(sound, count, rate)
        if (stretch < 0) least = decibels
        if (++stretch % STRETCH == 0) {
            leastBefore = least
            least = decibels
        }
        least = min(least, decibels)
        if (decibels < max(noise, QUIET) + OVER_NOISE) {
            lasts = 0
            return false
        }
        lasts++
        waiting[waits++ % LASTS] = loudness
        if (lasts < LASTS || !tone.isThere || AutomaticVolume.decibels(waiting.average()) < echo) return false
        for (at in 0 until min(waits, LASTS)) learn(waiting[at])
        waits = 0
        return true
    }

    private fun learn(loudness: Double) {
        now.hear(loudness)
        lately.hear(loudness)
        usual.hear(loudness)
        if (lately.loudness !in now.loudness / CHANGED..now.loudness * CHANGED) now.becomes(lately.loudness)
        // After the television the voice is known at its first word.
        if (now.loudness < usual.loudness * MOST_BELOW && loudness > usual.loudness / CHANGED) {
            now.becomes(usual.loudness)
            lately.becomes(usual.loudness)
        }
        level = AutomaticVolume.decibels(max(now.loudness, usual.loudness * MOST_BELOW))
    }

    private companion object {
        /** What's quieter is no voice, and a voice is that much louder than the noise. */
        const val QUIET = -70.0
        const val OVER_NOISE = 10.0

        /** Nobody talks for 1.5 seconds without a gap between two sounds. */
        const val STRETCH = 150

        /** What's over sooner is a knock or a key. */
        const val LASTS = 12

        /** 3 dB more or less, and 12 dB less. */
        const val CHANGED = 1.41
        const val MOST_BELOW = 0.25
    }
}

/** How loud somebody talked in the last [remembers] times 10 ms of talk. */
private class Usually(private val remembers: Int, private val quieterFor: Int) {
    var loudness = 0.0
        private set
    var heard = 0
        private set

    /** The same for all that came since it was about as loud as that. */
    private var quieter = 0.0
    private var heardQuieter = 0

    fun hear(next: Double) {
        // The end of a word doesn't count, nor a shout for more than a loud word.
        if (heard < SURE || next > loudness * MUCH_QUIETER) {
            val counts = if (heard >= ENOUGH) min(next, loudness * MUCH_LOUDER) else next
            heard = min(heard + 1, remembers)
            loudness += (counts - loudness) / heard
        }
        if (next > loudness * QUIETER) {
            quieter = 0.0
            heardQuieter = 0
            return
        }
        // Unless nothing louder comes any more: then that's the voice.
        quieter += next
        if (++heardQuieter == quieterFor) becomes(quieter / heardQuieter)
    }

    /** Forgets what was before. */
    fun becomes(loudness: Double) {
        this.loudness = loudness
        heard = SURE
    }

    private companion object {
        const val SURE = 100

        /** 8 dB less, 16 dB less, and 10 dB more. */
        const val QUIETER = 0.4
        const val MUCH_QUIETER = 0.16
        const val MUCH_LOUDER = 3.2
    }
}

/** Before that much talk it isn't said how loud it is. */
private const val ENOUGH = 40

/**
 * Hears whether a sound has a tone. A voice repeats itself 80 to 400 times a
 * second, every now and then at least; a breath, a rustle or a key doesn't.
 */
internal class Tone {
    /** In a good part of the last moments. */
    val isThere get() = share > ENOUGH_OF_IT
    private var share = 0.0

    /** The last moments, 4000 samples a second. */
    private val past = FloatArray(WINDOW + LONGEST)

    fun hear(sound: FloatArray, count: Int, rate: Int) {
        val step = max(rate / 4_000, 1)
        val more = min(count / step, past.size)
        past.copyInto(past, 0, more)
        for (at in 0 until more) {
            var sum = 0f
            for (one in at * step until (at + 1) * step) sum += sound[one]
            past[past.size - more + at] = sum
        }
        share += ((if (repeats()) 1 else 0) - share) / GOES_BY
    }

    /** Whether the last 20 ms look like what was a little earlier, and less so what was in between. */
    private fun repeats(): Boolean {
        var here = 0f
        for (at in LONGEST until past.size) here += past[at] * past[at]
        if (here <= 0) return false
        var least = 1f
        for (earlier in SHORTEST / 2..LONGEST) {
            var both = 0f
            var there = 0f
            for (at in LONGEST until past.size) {
                val then = past[at - earlier]
                both += past[at] * then
                there += then * then
            }
            val alike = if (there > 0) both / sqrt(here * there) else 0f
            least = min(least, alike)
            if (earlier >= SHORTEST && min(alike, alike - least) > ALIKE) return true
        }
        return false
    }

    private companion object {
        const val WINDOW = 80

        /** Once in 80 to 160 Hz, twice or more often in what's higher. */
        const val SHORTEST = 25
        const val LONGEST = 50
        const val ALIKE = 0.7f

        /** The last fifth of a second. */
        const val GOES_BY = 20
        const val ENOUGH_OF_IT = 0.2
    }
}

/**
 * Makes a sound quieter just before it would go over [top], and lets go of it
 * slowly. All below that comes out as it was, only 3 ms later. The same as in
 * Tether for computers (ceiling.cpp), for one channel.
 */
internal class Ceiling(private val top: Float) {
    private var rate = 0
    private var now = 0L

    /** What has come in and not gone out yet. */
    private var waiting = FloatArray(0)

    /** The least volume that's needed from now on: at [first] for the next [lasts] samples, then what comes after that. */
    private var needed = FloatArray(0)
    private var since = LongArray(0)
    private var first = 0
    private var count = 0
    private var lasts = 0

    /** The volume, going down at once and up slowly, and its last values: the mean of them is what it's turned down by. */
    private var volume = 1f
    private var up = 0f
    private var volumes = FloatArray(0)
    private var sum = 0.0

    private fun start(rate: Int) {
        this.rate = rate
        val ahead = max((AHEAD * rate).roundToInt(), 1)
        lasts = ahead + (HOLDS * rate).roundToInt()
        now = 0
        waiting = FloatArray(ahead)
        needed = FloatArray(lasts + 1)
        since = LongArray(lasts + 1)
        first = 0
        count = 0
        volume = 1f
        up = (1 - exp(-1 / (LETS_GO * rate))).toFloat()
        volumes = FloatArray(ahead) { 1f }
        sum = ahead.toDouble()
    }

    fun process(sound: FloatArray, length: Int, rate: Int) {
        if (rate != this.rate) start(rate)
        val ahead = waiting.size
        val room = needed.size
        for (at in 0 until length) {
            // Whatever needs more than this one, and is over sooner, doesn't count.
            val loud = abs(sound[at])
            val volumeNeeded = if (loud > top) top / loud else 1f
            while (count > 0 && needed[(first + count - 1) % room] >= volumeNeeded) count--
            val last = (first + count) % room
            needed[last] = volumeNeeded
            since[last] = now
            count++
            if (now - since[first] >= lasts) {
                first = (first + 1) % room
                count--
            }

            val least = needed[first]
            volume = min(volume + (least - volume) * up, least)
            val place = (now % ahead).toInt()
            sum += volume.toDouble() - volumes[place]
            volumes[place] = volume
            val earlier = waiting[place]
            waiting[place] = sound[at]
            sound[at] = earlier * (sum / ahead).toFloat()
            now++
        }
    }

    private companion object {
        const val AHEAD = 0.003

        /** Longer than one swing of the deepest voice, or each of them would change the volume. */
        const val HOLDS = 0.012
        const val LETS_GO = 0.25
    }
}

/** Hands [use] one piece of sound after the other out of WebRTC's memory, and puts back what became of it if it [changes] them. */
private class Passing(private val name: String, private val changes: Boolean, private val use: (FloatArray, Int) -> Unit) :
    AudioProcessorInterface {
    private var sound = FloatArray(480)

    override fun isEnabled() = true
    override fun getName() = name

    // Both come in the middle of a call too: nothing begins anew.
    override fun initializeAudioProcessing(sampleRateHz: Int, numChannels: Int) = Unit
    override fun resetAudioProcessing(newRate: Int) = Unit

    override fun processAudio(numBands: Int, numFrames: Int, buffer: ByteBuffer) {
        val there = buffer.order(ByteOrder.nativeOrder()).asFloatBuffer()
        val count = min(numFrames, there.remaining())
        if (sound.size < count) sound = FloatArray(count)
        there.duplicate().get(sound, 0, count)
        use(sound, count)
        if (changes) there.put(sound, 0, count)
    }
}
