package xyz.t3500000.tether.look

import androidx.compose.ui.geometry.Offset
import kotlin.math.max
import kotlin.math.min

/**
 * The line through a chat: from whoever it's with, through everybody who
 * wrote something, down to you. What's said stands beside it. Each row of the
 * list draws its own piece, so only what's on the screen is ever drawn. In dp.
 */
object Strand {
    /** How far from the left it is: the middle of the pictures on it. */
    const val X = 28f
    const val THICK = 3.5f

    /** From where on there are words. */
    const val WORDS = 56f

    /** How large the pictures are of those who wrote something, and the signs of what happened. */
    const val FACE = 36f
    const val SIGN = 30f

    /** How far the middle of those is under the upper edge of their row, and that of a new day's mark. */
    const val FACE_AT = 37f
    const val SIGN_AT = 30f
    const val DAY_AT = 28f

    /** Half of how high that mark is. */
    const val DAY_HALF = 9.5f

    /** How much room there is under the newest message. */
    const val END = 26f

    /** How far it's aside, beside a few messages in a row from the same person. */
    const val ASIDE = 5f

    /**
     * The piece from what a row has on the line, `from` under its upper edge,
     * to what's next, which may be under its lower one. It's seen from `start`
     * on: before that it's behind a picture.
     */
    fun piece(tie: Tie, from: Float, start: Float, high: Float): Curve {
        val to = high + tie.below
        val long = to - from
        val side = if (tie.right) 1 else -1
        val away = side * ASIDE
        fun spot(aside: Float, y: Float) = Offset(X + aside, y)
        val whole = when {
            tie.first && tie.last -> {
                val bend = side * min(long * 0.055f, 6.5f) * 1.33f
                // At the lower end it's upright: from there it goes straight on to you.
                Curve(
                    spot(0f, from), spot(if (tie.ends) bend * 1.5f else bend, from + long * 0.3f),
                    spot(if (tie.ends) 0f else bend, to - long * 0.3f), spot(0f, to),
                )
            }
            // Out beside the first message, straight on beside those between, and back beside the last.
            tie.first -> Curve(
                spot(0f, from), spot(away * 0.8f, from + long * 0.35f), spot(away, to - long * 0.4f), spot(away, to),
            )
            !tie.last -> Curve(
                spot(away, from), spot(away, from + long / 3), spot(away, to - long / 3), spot(away, to),
            )
            else -> Curve(
                spot(away, from), spot(away, from + long * 0.4f),
                spot(if (tie.ends) 0f else away * 0.8f, to - long * 0.35f), spot(0f, to),
            )
        }
        return whole.under(start)
    }

    /** How far aside it is beside that row, so far over its lower end. */
    fun lean(tie: Tie, from: Float, high: Float, up: Float) = piece(tie, from, from, high).under(high - up).a.x - X

    /** From where to where the piece of a row goes that's so high, and has something on the line that's twice as high as `half`. */
    fun reach(tie: Tie, from: Float, half: Float, high: Float) = Reach(from, half, high + tie.below, tie.half)
}

/**
 * From where to where a piece of the line goes, and how much of it, at either
 * end, is behind something. What's between is seen. In dp.
 */
class Reach(val from: Float, behind: Float, to: Float, beneath: Float = 0f) {
    private val start = from + behind
    private val end = max(to - beneath, start + 1)
    val to = max(to, end)

    /**
     * How far along it that height is: what's seen goes from 0 to 1, and the
     * middles of what it's behind are at -1 and 2.
     */
    fun along(y: Float): Float = when {
        y < start -> if (start > from) max((y - start) / (start - from), -1f) else 0f
        y > end -> if (to > end) min(1 + (y - end) / (to - end), 2f) else 1f
        else -> (y - start) / (end - start)
    }

    /** And where that is, as a part of all of it. */
    fun part(along: Float): Float {
        val y = when {
            along < 0 -> start + (start - from) * along
            along > 1 -> end + (to - end) * (along - 1)
            else -> start + (end - start) * along
        }
        return (y - from) / (to - from)
    }
}

/** How the line goes on from one row of a chat to the next. */
data class Tie(
    /** Of a few messages in a row from the same person, this one is the first, and the last. */
    val first: Boolean = true,
    val last: Boolean = true,
    /** Which way it bends. */
    val right: Boolean = true,
    /** How far the middle of what's next is under this row, and half of how high that is. */
    val below: Float = 0f,
    val half: Float = 0f,
    /** Whose that is: their name, or none for you. */
    val next: String? = null,
    /** Nothing is: this is the newest message, and the line goes on to where you write. */
    val ends: Boolean = false,
    /** It goes back from the second of their colours to the first, as beside every other one of a few in a row. */
    val back: Boolean = false,
)

/** A curve downwards. */
data class Curve(val a: Offset, val b: Offset, val c: Offset, val d: Offset) {
    fun at(part: Float): Offset {
        val rest = 1 - part
        return a * (rest * rest * rest) + b * (3 * rest * rest * part) + c * (3 * rest * part * part) + d * (part * part * part)
    }

    /** Only what's under that height. */
    fun under(y: Float): Curve {
        if (y <= a.y) return this
        var above = 0f
        var part = 1f
        repeat(24) {
            val middle = (above + part) / 2
            if (at(middle).y < y) above = middle else part = middle
        }
        fun between(one: Offset, other: Offset) = one + (other - one) * part
        val ab = between(a, b)
        val bc = between(b, c)
        val cd = between(c, d)
        val bcd = between(bc, cd)
        return Curve(between(between(ab, bc), bcd), bcd, cd, d)
    }
}
