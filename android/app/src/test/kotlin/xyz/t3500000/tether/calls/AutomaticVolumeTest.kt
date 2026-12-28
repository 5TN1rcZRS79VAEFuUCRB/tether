package xyz.t3500000.tether.calls

import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.log10
import kotlin.math.max
import kotlin.math.min
import kotlin.math.pow
import kotlin.math.sin
import kotlin.math.sqrt
import kotlin.random.Random
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** That everybody is about as loud as the others, whatever their microphone is like. */
class AutomaticVolumeTest {
    private val random = Random(7)

    /** Somebody who talks: words of three or four syllables, some louder than others, with a hiss before each and a gap after the word. */
    private fun voice(seconds: Double, loud: Double, rate: Int = RATE, high: Double = 140.0): FloatArray {
        val sound = FloatArray((seconds * rate).toInt())
        var at = 0
        while (at < sound.size) {
            repeat(random.nextInt(3, 5)) {
                val hiss = (random.nextDouble(0.05, 0.12) * rate).toInt()
                for (one in 0 until hiss) {
                    if (at + one < sound.size) sound[at + one] = (random.nextDouble() * 2 - 1).toFloat()
                }
                at += hiss
                val length = (random.nextDouble(0.14, 0.26) * rate).toInt()
                val syllable = random.nextDouble(-4.0, 3.0)
                val tone = high * random.nextDouble(0.85, 1.2)
                for (one in 0 until length) {
                    if (at + one >= sound.size) break
                    var sum = 0.0
                    for (over in 1..12) sum += sin(2 * PI * tone * over * one / rate + over * over) / over
                    sound[at + one] = (sum * sin(PI * one / length) * of(syllable + 6.0)).toFloat()
                }
                at += length + (0.03 * rate).toInt()
            }
            at += (random.nextDouble(0.15, 0.6) * rate).toInt()
        }
        return sound.loud(loud, rate)
    }

    /** The same sound, this loud. */
    private fun FloatArray.loud(loud: Double, rate: Int = RATE): FloatArray {
        val much = of(loud - loud(this, rate = rate)).toFloat()
        for (at in indices) this[at] *= much
        return this
    }

    private fun noise(seconds: Double, loud: Double, rate: Int = RATE) =
        FloatArray((seconds * rate).toInt()) { ((random.nextDouble() * 2 - 1) * sqrt(3.0) * of(loud) * FULL).toFloat() }

    private fun tone(seconds: Double, high: Double, loud: Double) =
        FloatArray((seconds * RATE).toInt()) { (sin(2 * PI * high * it / RATE) * sqrt(2.0) * of(loud) * FULL).toFloat() }

    /** Breathing in and out, close to the microphone. The mouth gives it something like a tone. */
    private fun breath(seconds: Double, loud: Double) = noise(seconds, 0.0).let { sound ->
        val width = 1 - PI * 150 / RATE
        var last = 0.0
        var before = 0.0
        for (at in sound.indices) {
            val now = sound[at] / 100 + 2 * width * cos(2 * PI * 500 / RATE) * last - width * width * before
            before = last
            last = now
            sound[at] = (now * max(sin(2 * PI * at / RATE / 3.6), 0.0)).toFloat()
        }
        sound.loud(loud)
    }

    /** Beeps, too short for a word. */
    private fun beeps(seconds: Double, loud: Double) = tone(seconds, 300.0, loud).also { sound ->
        for (at in sound.indices) if (at % (RATE * 3 / 10) >= RATE * 8 / 100) sound[at] = 0f
    }

    /** What's left of the wind on a microphone, up and down in no time. */
    private fun wind(seconds: Double, loud: Double) = noise(seconds, 0.0).also { sound ->
        var low = 0f
        var lower = 0f
        for (at in sound.indices) {
            low += (sound[at] - low) * 0.0005f
            lower += (low - lower) * 0.0005f
            sound[at] = lower * if (at / (RATE * 4 / 10) % 2 == 0) 1f else 0.02f
        }
        sound.loud(loud)
    }

    /** A machine that hums: a low tone that goes on and on. */
    private fun hum(seconds: Double, loud: Double) = tone(seconds, 120.0, loud - 1) and tone(seconds, 240.0, loud - 7)

    /** Somebody who types. */
    private fun keys(seconds: Double, loud: Double) = noise(seconds, loud).also { sound ->
        var since = 0
        var next = 0
        for (at in sound.indices) {
            if (at == next) {
                since = at
                next += (random.nextDouble(0.06, 0.3) * RATE).toInt()
            }
            sound[at] *= of(-(at - since) / 100.0).toFloat()
        }
    }

    private infix fun FloatArray.and(other: FloatArray) = FloatArray(max(size, other.size)) { getOrElse(it) { 0f } + other.getOrElse(it) { 0f } }

    /** Time stands still, so that a busy computer makes no pause in the sound. */
    private fun volumeFrom(start: Double, clock: () -> Long = { 0 }, muted: () -> Boolean = { false }) = AutomaticVolume(start, clock, muted)

    /** What becomes of it, 10 ms at a time. */
    private fun AutomaticVolume.hear(sound: FloatArray, rate: Int = RATE, others: FloatArray? = null): FloatArray {
        val out = sound.copyOf()
        val piece = FloatArray(rate / 100)
        for (at in 0..out.size - piece.size step piece.size) {
            others?.let { play(it.copyOfRange(at, at + piece.size), piece.size) }
            out.copyInto(piece, 0, at, at + piece.size)
            process(piece, piece.size, rate)
            piece.copyInto(out, at)
        }
        return out
    }

    /** The same the way WebRTC does it, with something that goes out besides the voice. */
    private fun AutomaticVolume.goesOut(sound: FloatArray, beside: FloatArray?): FloatArray {
        var at = 0
        this.beside = beside?.let { { count -> it.copyOfRange(at, at + count) } }
        val processor = processors.capturePostProcessor!!
        val piece = ByteBuffer.allocateDirect(1_920).order(ByteOrder.nativeOrder())
        val out = FloatArray(sound.size)
        while (at < sound.size) {
            piece.asFloatBuffer().put(sound, at, 480)
            processor.processAudio(3, 480, piece)
            piece.asFloatBuffer().get(out, at, 480)
            at += 480
        }
        return out
    }

    /** How loud somebody talks in there: the mean of all that's no gap. */
    private fun loud(sound: FloatArray, from: Double = 0.0, rate: Int = RATE): Double {
        val pieces = sound.drop((from * rate).toInt()).chunked(rate / 100) { piece -> piece.sumOf { it.toDouble() * it } / piece.size }
        val most = pieces.sorted()[pieces.size * 95 / 100]
        return 10 * log10(pieces.filter { it > most / 100 }.average() / FULL / FULL)
    }

    private fun of(decibels: Double) = 10.0.pow(decibels / 20)

    @Test
    fun aQuietMicrophoneIsAsLoudAsALoudOne() {
        for (loud in listOf(-46.0, -38.0, -30.0, -22.0, -13.0)) {
            val out = volumeFrom(6.0).hear(voice(20.0, loud))
            assertEquals("a voice at $loud", ALIKE, loud(out, from = 10.0), 2.0)
        }
    }

    @Test
    fun soIsAHighVoiceAndADeepOne() {
        for (high in listOf(85.0, 230.0, 330.0)) {
            val out = volumeFrom(6.0).hear(voice(20.0, -38.0, high = high))
            assertEquals("a voice of $high Hz", ALIKE, loud(out, from = 10.0), 2.0)
        }
    }

    @Test
    fun itWorksAtOtherRatesToo() {
        for (rate in listOf(8_000, 16_000, 32_000, 44_100)) {
            val out = volumeFrom(6.0).hear(voice(20.0, -38.0, rate), rate)
            assertEquals("at $rate", ALIKE, loud(out, from = 10.0, rate), 2.0)
        }
    }

    @Test
    fun itKnowsAfterAFewWords() {
        val volume = volumeFrom(6.0)
        volume.hear(voice(3.0, -42.0))
        assertEquals(20.0, volume.gain, 3.0)
    }

    @Test
    fun aVoiceKeepsItsLoudsAndSofts() {
        val volume = volumeFrom(6.0)
        volume.hear(voice(10.0, -36.0))
        val gains = (1..20).map { volume.hear(voice(1.0, -36.0)); volume.gain }
        assertTrue("from ${gains.min()} to ${gains.max()}", gains.max() - gains.min() < 2.0)
        // It's only made louder, and nothing else: a high tone comes out as it was.
        val before = volume.gain
        val tone = tone(0.05, 6_000.0, -36.0)
        val out = volume.hear(tone)
        assertEquals(before, volume.gain, 0.0)
        assertEquals(tone.max() * of(before).toFloat(), out.max(), out.max() / 100)
        for (at in RATE / 50 until tone.size) assertEquals(tone[at - LATE] / tone.max(), out[at] / out.max(), 0.02f)
    }

    @Test
    fun whoMovesAwayIsLoudAgainSoon() {
        val volume = volumeFrom(6.0)
        volume.hear(voice(20.0, -26.0))
        val before = volume.gain
        volume.hear(voice(10.0, -36.0))
        assertEquals(before + 10, volume.gain, 2.5)
        volume.hear(voice(10.0, -26.0))
        assertEquals(before, volume.gain, 2.5)
    }

    @Test
    fun whoGetsLouderIsNotTooLoudForLong() {
        val volume = volumeFrom(6.0)
        volume.hear(voice(20.0, -38.0))
        val before = volume.gain
        volume.hear(voice(3.0, -26.0))
        assertTrue("${volume.gain} after $before", volume.gain < before - 8)
    }

    @Test
    fun oneSoftSoundDoesNotSayHowLoudSomebodyIs() {
        val volume = volumeFrom(6.0)
        volume.hear(voice(0.4, -50.0))
        assertEquals(6.0, volume.gain, 0.0)
    }

    @Test
    fun itIsOnlyMadeLouderWhileSomebodyTalks() {
        val volume = volumeFrom(0.0)
        // Enough to know, but not for all of the 24 dB.
        while (volume.gain < 2) volume.hear(voice(0.1, -46.0))
        volume.hear(noise(0.5, -76.0))
        val before = volume.gain
        volume.hear(noise(5.0, -76.0))
        assertEquals(before, volume.gain, 0.0)
        assertTrue(before < 12)
    }

    @Test
    fun aShoutChangesLittle() {
        val volume = volumeFrom(6.0)
        volume.hear(voice(20.0, -36.0))
        val before = volume.gain
        volume.hear(voice(0.6, -16.0))
        volume.hear(voice(2.0, -36.0))
        assertEquals(before, volume.gain, 5.0)
        volume.hear(voice(5.0, -36.0))
        assertEquals(before, volume.gain, 2.0)
    }

    @Test
    fun whatIsNoVoiceIsNotMadeLouder() {
        val others = listOf(
            "breath" to breath(60.0, -44.0), "keys" to keys(60.0, -40.0), "noise" to noise(60.0, -44.0),
            "beeps" to beeps(60.0, -44.0), "wind" to wind(60.0, -14.0), "hum" to hum(60.0, -46.0),
        )
        for ((what, sound) in others) {
            val volume = volumeFrom(6.0)
            volume.hear(voice(10.0, -26.0))
            val before = volume.gain
            volume.hear(sound and noise(60.0, -72.0))
            assertEquals(what, before, volume.gain, 0.5)
            // Nor do they say anything about somebody who hasn't talked yet.
            assertEquals(what, 6.0, volumeFrom(6.0).also { it.hear(sound) }.gain, 0.5)
        }
    }

    @Test
    fun norIsAVoiceThatIsHardlyThere() {
        val volume = volumeFrom(6.0)
        volume.hear(voice(20.0, -76.0))
        assertEquals(6.0, volume.gain, 0.0)
    }

    @Test
    fun theVolumeChangesWithoutSteps() {
        val volume = volumeFrom(26.0)
        volume.hear(voice(0.8, -20.0))
        val before = volume.gain
        // Eight samples are one swing.
        val out = volume.hear(tone(0.2, 6_000.0, -40.0))
        assertTrue("it doesn't change", volume.gain < before - 4)
        for (at in RATE / 10 until out.size - 8) if (abs(out[at]) > 1_000) assertEquals(1f, out[at + 8] / out[at], 0.004f)
        // And not so fast that it's heard as anything but somebody at a dial.
        assertEquals(before - 4.8, volume.gain, 0.01)
    }

    @Test
    fun aTelevisionStaysInTheBackground() {
        val volume = volumeFrom(6.0)
        volume.hear(voice(20.0, -26.0))
        val before = volume.gain
        volume.hear(voice(10.0, -56.0))
        assertEquals(before, volume.gain, 0.5)
        volume.hear(voice(50.0, -56.0))
        assertTrue("${volume.gain} after $before", volume.gain <= before + 12.5)
        // The voice is what it was again right away.
        volume.hear(voice(4.0, -26.0))
        assertEquals(before, volume.gain, 3.0)
    }

    @Test
    fun whoStaysFarAwayIsHeardInTheEnd() {
        val volume = volumeFrom(6.0)
        volume.hear(voice(10.0, -20.0))
        repeat(10) { volume.hear(voice(20.0, -44.0)) }
        assertEquals(22.0, volume.gain, 2.0)
    }

    @Test
    fun whatTheOthersSayIsNotTakenForOnesOwnVoice() {
        val others = voice(120.0, -20.0)
        // Through a headset it may come much later.
        val late = RATE * 4 / 10
        val echo = FloatArray(others.size) { if (it < late) 0f else others[it - late] * of(-36.0).toFloat() }
        fun after(microphone: AutomaticVolume.(FloatArray) -> Unit) = volumeFrom(6.0).run {
            hear(voice(10.0, -26.0))
            val before = gain
            microphone(echo and noise(120.0, -80.0))
            gain - before
        }
        assertEquals(0.0, after { hear(it, others = others) }, 0.5)
        // Nor what a game says that goes out as well.
        assertEquals(0.0, after { goesOut(it, beside = others) }, 0.5)
        // Or this would say nothing.
        assertTrue(after { hear(it) } > 5)
    }

    @Test
    fun aGameGoesOutBesideTheVoice() {
        fun game(loud: Double) = FloatArray(20 * RATE) { (sin(2 * PI * 300 * it / RATE) * of(loud) * FULL).toFloat() }
        // Half as loud and else as it is,
        val loud = game(0.0)
        val alone = volumeFrom(6.0).goesOut(FloatArray(loud.size), loud)
        for (at in loud.indices) assertEquals(loud[at] / 2, alone[at], 0.01f)
        // while the voice stays as loud as without it.
        val volume = volumeFrom(6.0)
        volume.goesOut(voice(20.0, -38.0), game(-12.0))
        assertEquals(ALIKE + 38, volume.gain, 1.5)
        // And if both are as loud as can be, nothing is cut off.
        val most = volumeFrom(6.0).goesOut(voice(20.0, -8.0), loud).maxOf { abs(it) }
        assertTrue("$most", most in 0.9f * FULL..FULL)
    }

    @Test
    fun aQuietVoiceIsHeardThoughTheOthersTalkToo() {
        val volume = volumeFrom(6.0)
        volume.hear(voice(20.0, -40.0), others = voice(20.0, -20.0))
        assertEquals(18.0, volume.gain, 4.0)
        // And once they're silent for a while, whatever comes.
        val later = volumeFrom(6.0)
        later.hear(noise(0.5, -120.0), others = voice(0.5, 0.0))
        later.hear(voice(20.0, -46.0))
        assertEquals(24.0, later.gain, 2.5)
    }

    @Test
    fun noiseIsNotMadeMuchLouder() {
        val volume = volumeFrom(6.0)
        volume.hear(voice(20.0, -44.0) and noise(20.0, -58.0))
        // 22 would be right for the voice.
        assertEquals(12.0, volume.gain, 0.6)
        val less = volumeFrom(6.0)
        less.hear(voice(20.0, -44.0) and noise(20.0, -64.0))
        assertEquals(16.0, less.gain, 1.0)
    }

    @Test
    fun nothingIsCutOff() {
        val volume = volumeFrom(26.0)
        val loudest = volume.hear(voice(3.0, -4.0)).maxOf { abs(it) }
        assertTrue("$loudest", loudest <= FULL / 2 * 1.001f && loudest > FULL / 2.2f)
    }

    @Test
    fun silenceStaysSilent() {
        val volume = volumeFrom(6.0)
        assertTrue(volume.hear(FloatArray(5 * RATE)).all { it == 0f })
        assertEquals(6.0, volume.gain, 0.0)
        volume.process(FloatArray(0), 0, 0)
        assertEquals(6.0, volume.gain, 0.0)
    }

    @Test
    fun whoIsMutedIsNotHeard() {
        var muted = false
        val volume = volumeFrom(6.0) { muted }
        volume.hear(voice(10.0, -32.0))
        val before = volume.gain
        val tone = tone(1.0, 300.0, -32.0)
        val rest = volume.hear(tone).copyOfRange(tone.size - 4_800, tone.size)
        muted = true
        val out = volume.hear(tone)
        // It fades out within 10 ms, rather than ending in the middle of a sound.
        assertTrue(out.drop(480 + LATE).all { it == 0f })
        assertTrue(out.take(480 + LATE).zipWithNext { one, next -> abs(next - one) }.max() < 1.1 * rest.asList().zipWithNext { one, next -> abs(next - one) }.max())
        // Whatever is said meanwhile, only what's beside the voice goes out.
        val game = voice(5.0, -20.0)
        val both = volume.goesOut(voice(5.0, -10.0), game)
        for (at in both.indices) assertEquals(game[at] / 2, both[at], 0.01f)
        // And after it the voice is as loud as before.
        assertEquals(before, volume.gain, 1.0)
        muted = false
        assertTrue(volume.hear(tone).drop(4_800).maxOf { abs(it) } > 0.9f * rest.maxOf { abs(it) })
    }

    @Test
    fun norWhenTheMicrophoneStartsAgain() {
        var now = 0L
        var pieces = 0
        // Eight at once: that's no pause.
        val clock = {
            if (++pieces % 8 == 0) now += 80_000_000
            now
        }
        var muted = false
        val volume = volumeFrom(6.0, clock) { muted }
        val tone = tone(1.0, 300.0, -32.0)
        volume.hear(tone)
        // Nothing is recorded while somebody is muted, until they share a screen.
        muted = true
        now += 5_000_000_000
        assertTrue(volume.hear(tone).all { it == 0f })
        // Nor from the start of a call.
        assertTrue(volumeFrom(6.0, clock) { true }.hear(tone).all { it == 0f })
        // Who talks again is heard at once, and without a click in the middle of a sound.
        muted = false
        volume.hear(tone)
        now += 5_000_000_000
        val out = volume.hear(tone.copyOfRange(40, 40 + 90 * 480))
        val loud = out.drop(480 + LATE).chunked(480).dropLast(1).map { AutomaticVolume.loudness(it.toFloatArray(), 480) }
        assertTrue(loud.zipWithNext().all { (one, next) -> min(one, next) > 0.95 * max(one, next) })
        assertEquals(-32 + volume.gain, AutomaticVolume.decibels(loud.last()), 0.3)
        fun step(sound: List<Float>) = sound.zipWithNext { one, next -> abs(next - one) }.max()
        assertTrue(step(out.take(960)) < 1.1f * step(out.drop(960)))
    }

    @Test
    fun withAnotherMicrophoneItLearnsAnew() {
        val volume = volumeFrom(6.0)
        volume.hear(voice(30.0, -16.0))
        val before = volume.gain
        volume.forget()
        volume.hear(noise(5.0, -70.0))
        assertEquals(before, volume.gain, 0.0)
        volume.hear(voice(5.0, -46.0))
        assertEquals(24.0, volume.gain, 2.5)
    }

    @Test
    fun theNextCallBeginsWithWhatTheLastOneLearnt() {
        volumeFrom(0.0).hear(voice(10.0, -32.0))
        assertEquals(10.0 - 3, AutomaticVolume().gain, 2.0)
        // It may be another microphone, and too loud is worse than too quiet.
        volumeFrom(0.0).hear(voice(20.0, -46.0))
        assertEquals(12.0, AutomaticVolume().gain, 0.0)
        // Whoever only listens says nothing about it.
        volumeFrom(0.0).hear(voice(10.0, -32.0))
        val before = AutomaticVolume().gain
        AutomaticVolume().hear(noise(5.0, -60.0))
        assertEquals(before, AutomaticVolume().gain, 0.0)
    }

    @Test
    fun webRtcGetsItsSoundBackInPlace() {
        // As WebRTC hands it over: in the phone's own order of bytes, in a buffer that doesn't say so, and with room to spare.
        fun buffer(sound: FloatArray) = ByteBuffer.allocateDirect(1_920).also { it.duplicate().order(ByteOrder.nativeOrder()).asFloatBuffer().put(sound) }
        fun ByteBuffer.sound() = FloatArray(480).also { duplicate().order(ByteOrder.nativeOrder()).asFloatBuffer().get(it) }

        val volume = volumeFrom(20.0)
        val processors = volume.processors
        val sound = FloatArray(480) { if (it < 441) 100f * (it % 2 * 2 - 1) else 5f }
        processors.capturePostProcessor!!.processAudio(3, 441, buffer(FloatArray(480)))
        val out = buffer(sound).also { processors.capturePostProcessor!!.processAudio(3, 441, it) }.sound()
        val late = (0.003 * 44_100).toInt()
        assertTrue(out.take(late).all { it == 0f })
        assertTrue(out.slice(late + 1 until 441).all { abs(it) in 950f..1_050f })
        assertTrue(out.drop(441).all { it == 5f })
        // What the others say is only listened to.
        val played = buffer(sound).also { processors.renderPreProcessor!!.processAudio(3, 480, it) }.sound()
        assertTrue(played.contentEquals(sound))
        // Longer pieces than usual, and fewer samples than it says.
        val long = ByteBuffer.allocateDirect(8_000)
        processors.capturePostProcessor!!.processAudio(3, 960, long)
        processors.capturePostProcessor!!.processAudio(3, 5_000, long)
        // A call that goes on with another sound begins nothing anew.
        volume.hear(voice(10.0, -32.0))
        val before = volume.gain
        processors.capturePostProcessor!!.initializeAudioProcessing(48_000, 1)
        processors.capturePostProcessor!!.resetAudioProcessing(32_000)
        assertEquals(before, volume.gain, 0.0)
        assertTrue(processors.capturePostProcessor!!.isEnabled())
    }

    @Test
    fun rumbleIsGoneAndADeepVoiceIsNot() {
        val rumble = Rumble()
        fun left(high: Double, rate: Int = RATE): Double {
            val sound = FloatArray(2 * rate) { (sin(2 * PI * high * it / rate) * 1_000).toFloat() }
            for (at in sound.indices step rate / 100) {
                val piece = sound.copyOfRange(at, at + rate / 100)
                rumble.process(piece, piece.size, rate)
                piece.copyInto(sound, at)
            }
            return 20 * log10(sound.drop(rate).maxOf { abs(it) } / 1_000.0)
        }
        for (rate in listOf(16_000, RATE)) {
            assertEquals(-16.0, left(20.0, rate), 0.5)
            assertEquals(-3.0, left(50.0, rate), 0.2)
            assertEquals(-0.5, left(85.0, rate), 0.2)
            assertEquals(0.0, left(200.0, rate), 0.1)
        }
        // A microphone whose silence isn't at zero.
        assertEquals(0f, volumeFrom(6.0).hear(FloatArray(RATE) { 3_000f }).last(), 1f)
    }

    @Test
    fun theCeilingOnlyTouchesWhatGoesOverIt() {
        val ceiling = Ceiling(1_000f)
        val low = FloatArray(RATE) { (sin(it / 20.0) * 999).toFloat() }
        val same = low.copyOf().also { ceiling.process(it, it.size, RATE) }
        for (at in LATE until low.size) assertEquals(low[at - LATE], same[at], 0.01f)

        // One loud moment: down in time, and up again after a while.
        val burst = FloatArray(2 * RATE) { (sin(it / 20.0) * if (it in 24_000 until 26_000) 4_000 else 900).toFloat() }
        val out = burst.copyOf().also { ceiling.process(it, it.size, RATE) }
        assertTrue(out.all { abs(it) <= 1_000.5f })
        assertTrue("it holds back too long", (80_000 until 96_000).all { abs(out[it] - burst[it - LATE]) < 9f })
        assertTrue("it lets go too early", (26_200 until 29_000).maxOf { abs(out[it]) } < 400f)
        assertTrue("it holds back too early", (0 until 23_900).all { it < LATE || abs(out[it] - burst[it - LATE]) < 0.01f })

        // A deep voice that's too loud all the time is only made quieter, not another one.
        val deep = FloatArray(RATE) { (sin(2 * PI * 90 * it / RATE) * 2_000).toFloat() }
        val quieter = deep.copyOf().also { Ceiling(1_000f).process(it, it.size, RATE) }
        for (at in RATE / 2 until RATE) assertEquals(deep[at - LATE] / 2, quieter[at], 0.1f)
    }

    private companion object {
        const val RATE = 48_000

        /** How loud these voices come out, whatever they were. */
        const val ALIKE = -21.5

        /** What it comes out later by. */
        const val LATE = 144
        const val FULL = 32_768f
    }
}
