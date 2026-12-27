package xyz.t3500000.tether.look

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.vector.PathNode
import kotlin.math.acos
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.min
import kotlin.math.sqrt
import kotlin.math.tan

/**
 * The knot from the icon, a clove hitch, as it's tied round whatever the line
 * meets: at 0 0, where the line comes from the right and what it's tied round
 * stands upright. (design/icons has the same in the icon.) It's tied round
 * something `post` wide with a line that's `line` wide.
 */
class Hitch(post: Float, line: Float) {
    /** How wide the gaps are between the pieces. */
    val gap = line * 0.3f

    /** How much of what it's tied round it hides, up and down. */
    val half = 1.5f * line + 2 * gap

    /** In the order they're drawn in, each over the ones before. */
    val pieces: List<List<PathNode>>

    init {
        // How slanted the piece on top is, how round its bends and the ends are.
        val slant = line * 0.46f
        val bend = line * 0.62f
        val corner = line * 0.3f
        val half = line / 2
        val turn = line + gap
        val beside = half + gap
        val long = hypot(slant, turn)
        val sine = slant / long
        val cosine = turn / long
        val round = bend + beside
        val out = post / 2 + line * 0.55f
        val straight = bend / tan(acos(-sine) / 2)
        val middle = Offset(slant + straight, -turn + bend)
        // Round something thin there's less room for the corners next to the bends.
        val inner = min(corner, max(out - middle.x, 0f))
        // Where the gap beside the upper bend becomes straight.
        val from = middle - Offset(cosine, sine) * round
        fun cut(y: Float) = if (y >= from.y) {
            -slant / turn * y - beside * hypot(1f, slant / turn)
        } else {
            middle.x - sqrt(round * round - (y - middle.y) * (y - middle.y))
        }
        // A turn that comes from the left and ends at the piece on top; or the same upside down, on the other side.
        fun side(sign: Float): List<PathNode> {
            val top = -turn - half
            val bottom = -turn + half
            val left = -out
            val end = Offset(cut(bottom), bottom) * sign
            return drawn(Offset(left + corner, top) * sign) {
                line(Offset(cut(top), top) * sign)
                when {
                    top < from.y && bottom > from.y -> {
                        arc(from * sign, round, turns = false)
                        line(end)
                    }
                    top < from.y -> arc(end, round, turns = false)
                    else -> line(end)
                }
                line(Offset(left + corner, bottom) * sign)
                arc(Offset(left, bottom - corner) * sign, corner, turns = true)
                line(Offset(left, top + corner) * sign)
                arc(Offset(left + corner, top) * sign, corner, turns = true)
            }
        }
        fun Offset.off(by: Float) = this + Offset(cosine, sine) * by
        val upper = Offset(slant - sine * straight, -turn + cosine * straight)
        val lower = -upper
        val a = -half
        val z = half
        val over = drawn(Offset(out - corner, -turn + a)) {
            line(Offset(middle.x, -turn + a))
            arc(upper.off(a), bend - a, turns = false)
            line(lower.off(a))
            arc(Offset(-middle.x, turn + a), bend + a, turns = true)
            line(Offset(-out + inner, turn + a))
            arc(Offset(-out, turn + a + inner), inner, turns = false)
            line(Offset(-out, turn + z - corner))
            arc(Offset(-out + corner, turn + z), corner, turns = false)
            line(Offset(-middle.x, turn + z))
            arc(lower.off(z), bend + z, turns = false)
            line(upper.off(z))
            arc(Offset(middle.x, -turn + z), bend - z, turns = true)
            line(Offset(out - inner, -turn + z))
            arc(Offset(out, -turn + z - inner), inner, turns = false)
            line(Offset(out, -turn + a + corner))
            arc(Offset(out - corner, -turn + a), corner, turns = false)
        }
        pieces = listOf(side(-1f), side(1f), over)
    }

    /** Draws straight lines and parts of circles, the shorter way round. */
    private class Pen(val nodes: MutableList<PathNode>) {
        fun line(to: Offset) {
            nodes += PathNode.LineTo(to.x, to.y)
        }

        /** `turns` the way a clock does. */
        fun arc(to: Offset, radius: Float, turns: Boolean) {
            nodes += PathNode.ArcTo(radius, radius, 0f, isMoreThanHalf = false, isPositiveArc = turns, to.x, to.y)
        }
    }

    private fun drawn(from: Offset, draw: Pen.() -> Unit): List<PathNode> = buildList {
        add(PathNode.MoveTo(from.x, from.y))
        Pen(this).draw()
        add(PathNode.Close)
    }
}
