package xyz.t3500000.tether.calls

import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.PI
import kotlin.math.sin
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** How loud a voice is, from the sound as WebRTC hands it over. */
class ListeningTest {
    /** 10 ms as they come: the phone's own order of bytes, in a buffer that doesn't say so. */
    private fun piece(channels: Int = 1, sample: (at: Int, channel: Int) -> Int): ByteBuffer {
        val sound = ByteBuffer.allocateDirect(LENGTH * channels * 2)
        val samples = sound.duplicate().order(ByteOrder.nativeOrder()).asShortBuffer()
        for (at in 0 until LENGTH) for (channel in 0 until channels) samples.put(sample(at, channel).toShort())
        return sound
    }

    private fun tone(at: Int, high: Int = 16_000) = (sin(2 * PI * 400 * at / RATE) * high).toInt()

    private fun Listening.hear(sound: ByteBuffer, channels: Int = 1, bits: Int = 16, length: Int = LENGTH) =
        repeat(20) { onData(sound, bits, RATE, channels, length, 0) }

    @Test
    fun aLoudVoiceIsLoudAndSilenceIsNot() {
        val loud = Listening().apply { hear(piece { at, _ -> tone(at) }) }
        assertEquals(1f, loud.loudness!!, 0.01f)
        val silent = Listening().apply { hear(piece { _, _ -> 0 }) }
        assertEquals(0f, silent.loudness!!, 0f)
    }

    @Test
    fun aVoiceInBetweenIsInBetween() {
        // 32 decibels below the loudest, after a silence.
        val listening = Listening().apply {
            hear(piece { _, _ -> 0 })
            hear(piece { at, _ -> tone(at, high = 1164) })
        }
        assertEquals(0.5f, listening.loudness!!, 0.05f)
    }

    @Test
    fun aFaintSoundIsNotTakenForALoudOne() {
        // With its two bytes swapped, 16 is 4096.
        val faint = Listening().apply { hear(piece { at, _ -> if (at % 2 == 0) 16 else -16 }) }
        assertEquals(0f, faint.loudness!!, 0f)
    }

    @Test
    fun oneChannelIsEnough() {
        val first = Listening().apply { hear(piece(2) { at, channel -> if (channel == 0) tone(at) else 0 }, channels = 2) }
        assertEquals(1f, first.loudness!!, 0.01f)
        val second = Listening().apply { hear(piece(2) { at, channel -> if (channel == 0) 0 else tone(at) }, channels = 2) }
        assertEquals(0f, second.loudness!!, 0f)
    }

    @Test
    fun nothingComesOfWhatItCannotRead() {
        val sound = piece { at, _ -> tone(at) }
        assertNull(Listening().loudness)
        assertNull(Listening().apply { hear(sound, bits = 8) }.loudness)
        assertNull(Listening().apply { hear(sound, channels = 0) }.loudness)
        assertNull(Listening().apply { hear(sound, length = 0) }.loudness)
        // Said to be longer than it is.
        val listening = Listening().apply { hear(sound, length = 10 * LENGTH) }
        assertTrue(listening.loudness!! > 0.9f)
    }

    @Test
    fun othersCanReadTheSoundToo() {
        val sound = piece { at, _ -> tone(at) }
        Listening().hear(sound)
        assertEquals(0, sound.position())
        assertEquals(ByteOrder.BIG_ENDIAN, sound.order())
    }

    private companion object {
        const val RATE = 48_000
        const val LENGTH = 480
    }
}
