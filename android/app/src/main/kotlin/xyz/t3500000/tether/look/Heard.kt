package xyz.t3500000.tether.look

import kotlin.math.log10
import kotlin.math.max
import kotlin.math.min
import kotlin.math.pow

/**
 * How loud a voice is, for the line that trembles with it. It's taken from
 * the sound itself, as it's played or sent: the server says it only a few
 * times a second, and late. The same as in Tether for computers.
 */
class Heard {
    /** How loud it was just now: a share of the loudest there can be. */
    private var level = 0.0

    /** The least there was in this stretch of time and in the one before, in decibels, and since when this one is. */
    private var least = 0.0
    private var leastBefore = 0.0
    private var since = Double.NaN
    private var at = Double.NaN

    /** A piece of it, that many seconds long. */
    fun sound(loud: Double, lasting: Double, now: Double) {
        at = now
        level = max(loud, level * LEFT.pow(lasting / 0.01))
        val decibels = decibels(loud)
        if (now - since < STRETCH) {
            least = min(least, decibels)
        } else {
            leastBefore = if (since.isNaN()) decibels else least
            least = decibels
            since = now
        }
    }

    /** From 0 to 1. None if there's nothing to go by. */
    fun loudness(now: Double): Float? {
        if (!(now - at <= OLD)) return null
        // A long loud note isn't noise.
        val quiet = (min(least, leastBefore) + OVER_NOISE).coerceIn(QUIET, FULL - 10)
        return ((decibels(level) - quiet) / (FULL - quiet)).coerceIn(0.0, 1.0).toFloat()
    }

    companion object {
        /** Less is silence, in decibels below the loudest there can be, and a voice doesn't get louder than the other. */
        private const val QUIET = -48.0
        private const val FULL = -16.0

        /** Something is a voice when it's this much louder than the noise there is. */
        private const val OVER_NOISE = 8.0

        /** Nobody talks this long without a gap between two sounds. The least there was in twice this time is the noise. */
        private const val STRETCH = 1.5

        /** What's left of a sound after each 10 ms of something quieter. It's asked for less often than that. */
        private const val LEFT = 0.85

        /** Nobody listens any more once there was nothing for this long. */
        private const val OLD = 0.5

        /** The same for what the server says somebody's level is. */
        fun said(level: Float): Float = ((decibels(level.toDouble()) - QUIET) / (FULL - QUIET)).coerceIn(0.0, 1.0).toFloat()

        private fun decibels(level: Double) = 20 * log10(max(level, 1e-5))
    }
}
