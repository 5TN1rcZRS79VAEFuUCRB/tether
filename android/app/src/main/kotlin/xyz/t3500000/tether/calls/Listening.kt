package xyz.t3500000.tether.calls

import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.sqrt
import livekit.org.webrtc.AudioTrackSink
import xyz.t3500000.tether.look.Heard

/** Hears how loud somebody talks, for as long as it's kept. Nothing stays of what it hears. */
class Listening : AudioTrackSink {
    private val heard = Heard()

    /** From 0 to 1. None if nothing comes. */
    val loudness: Float?
        get() = now().let { now -> synchronized(heard) { heard.loudness(now) } }

    /** The next 10 ms, on a thread of WebRTC's. A voice is the same in every channel. */
    override fun onData(sound: ByteBuffer, bits: Int, rate: Int, channels: Int, length: Int, takenAt: Long) {
        if (bits != 16 || rate <= 0 || channels <= 0) return
        val samples = sound.duplicate().order(ByteOrder.nativeOrder()).asShortBuffer()
        val count = minOf(length, samples.remaining() / channels)
        if (count <= 0) return
        var squares = 0.0
        for (at in 0 until count) {
            val sample = samples[at * channels] / 32_768.0
            squares += sample * sample
        }
        val loud = sqrt(squares / count)
        val now = now()
        synchronized(heard) { heard.sound(loud, count / rate.toDouble(), now) }
    }

    private fun now() = System.nanoTime() / 1e9
}
