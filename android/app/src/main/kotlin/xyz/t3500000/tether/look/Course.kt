package xyz.t3500000.tether.look

import androidx.compose.ui.geometry.Offset
import kotlin.math.PI
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.max
import kotlin.math.sin

/**
 * How a piece of the line runs: from one point to another, bent towards two
 * more. And the angles at which it leaves and comes, in degrees: 0 is to the
 * right of whoever it's tied to, 90 below them.
 */
internal class Course(val from: Offset, val one: Offset, val two: Offset, val to: Offset, val leaves: Float, val comes: Float) {
    /** One of the points along it, `part` of the way. */
    fun at(part: Float): Offset {
        val rest = 1 - part
        return from * (rest * rest * rest) + one * (3 * rest * rest * part) + two * (3 * rest * part * part) + to * (part * part * part)
    }

    /** Which way it goes there, and how fast. */
    fun way(part: Float): Offset {
        val rest = 1 - part
        return (one - from) * (3 * rest * rest) + (two - one) * (6 * rest * part) + (to - two) * (3 * part * part)
    }

    /** Only what's between those two points of it. */
    fun part(begin: Float, end: Float): Course {
        val (a, b) = at(begin) to at(end)
        val third = (end - begin) / 3
        return Course(
            a, a + way(begin) * third, b - way(end) * third, b, leaves = if (begin == 0f) leaves else way(begin).degrees,
            comes = if (end == 1f) comes else way(end).degrees + 180,
        )
    }

    /** How far along it there is, where it's nearest to that. */
    fun nearest(there: Offset): Float {
        fun far(part: Float) = (at(part) - there).getDistance()
        var best = (0..STEPS).minBy { far(it / STEPS.toFloat()) } / STEPS.toFloat()
        var step = 0.5f / STEPS
        repeat(8) {
            best = listOf(best, (best - step).coerceAtLeast(0f), (best + step).coerceAtMost(1f)).minBy(::far)
            step /= 2
        }
        return best
    }

    /** Where it comes out of something round and that large, going on from [inside] it towards [end]. */
    fun edge(middle: Offset, round: Float, inside: Float, end: Float): Float {
        var (within, out) = inside to end
        if ((at(within) - middle).getDistance() >= round) return within
        repeat(12) {
            val part = (within + out) / 2
            if ((at(part) - middle).getDistance() < round) within = part else out = part
        }
        return out
    }

    /** The same, from its end. */
    fun back() = Course(to, two, one, from, comes, leaves)

    /** This one and the next as a single one, that goes through where they meet. */
    fun then(next: Course): Course {
        // What `part` does, the other way round: how far they bend there says where that was.
        val (before, after) = (to - two).getDistance() to (next.one - next.from).getDistance()
        val part = (before / max(before + after, 0.001f)).coerceIn(0.1f, 0.9f)
        val all = Course(from, from + (one - from) / part, next.to + (next.two - next.to) / (1 - part), next.to, leaves, next.comes)
        val off = ((to + next.from) / 2f - all.at(part)) / (3 * part * (1 - part))
        return Course(from, all.one + off, all.two + off, next.to, leaves, next.comes)
    }

    private companion object {
        const val STEPS = 24
    }
}

/** Which way that is. */
internal val Offset.degrees get() = atan2(y, x) * 180 / PI.toFloat()

/** One step that way. */
internal fun towards(degrees: Float) = (degrees * PI.toFloat() / 180).let { Offset(cos(it), sin(it)) }

/** The same turn, the shorter way round. */
internal fun shortest(degrees: Float) = (degrees + 180).mod(360f) - 180
