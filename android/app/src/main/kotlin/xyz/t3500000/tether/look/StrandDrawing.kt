package xyz.t3500000.tether.look

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.TileMode
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.layout.layout
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import kotlin.math.abs
import kotlin.math.min

/** Higher than any screen: how far the line goes on beyond where a list ends. */
private const val BEYOND = 3000f

/** Above a chat's first message it goes once through its colours within so much. */
private const val ABOVE = 190f

private val whole = Stroke(Strand.THICK, cap = StrokeCap.Round)

/** The colours a piece of the line goes through, and how far along it each of them is, as a [Reach] counts that. */
internal class Turns private constructor(private val all: List<Pair<Float, Color>>) {
    fun at(along: Float): Color {
        val after = all.indexOfFirst { it.first >= along }
        if (after < 1) return if (after == 0) all.first().second else all.last().second
        val (one, other) = all[after - 1] to all[after]
        return lerp(one.second, other.second, (along - one.first) / (other.first - one.first))
    }

    /** All the way along there. */
    fun brush(reach: Reach, beyond: TileMode = TileMode.Clamp): Brush = Brush.verticalGradient(
        *Array(all.size) { reach.part(all[it].first) to all[it].second }, startY = reach.from, endY = reach.to, tileMode = beyond,
    )

    companion object {
        /**
         * Beside what somebody says, from one of their colours to the other,
         * and there and back if they go on. Then through both of whoever is
         * next, or to your second one if that's you, where you write.
         */
        fun beside(tie: Tie, hue: Hue, next: Hue, ways: Ways = ::way): Turns {
            val own = Leg(if (tie.back) hue.both.asReversed() else hue.both)
            val leaves = if (tie.back) 0f else 1f
            val behind = hue.takeIf { tie.first }
            return when {
                !tie.last -> through(behind, null, own)
                tie.ends -> through(behind, null, own, to(hue, leaves, next, 1f, ways))
                else -> through(behind, next, own, to(hue, leaves, next, 0f, ways), Leg(next.both))
            }
        }

        /**
         * From a day's mark, or a sign of somebody's, to what's next of theirs:
         * from another one's colours to both of theirs, or back.
         */
        fun between(other: Hue, hue: Hue, back: Boolean = false, ways: Ways = ::way): Turns {
            val legs = arrayOf(Leg(other.both), to(other, 1f, hue, 0f, ways), Leg(hue.both))
            if (back) legs.reverse()
            return through(hue, hue, *legs.map { if (back) Leg(it.colours.asReversed(), it.long) else it }.toTypedArray())
        }

        /** Beside where you write, from what it's like over that: to your second colour, the sooner the more alike those are, and to the first. */
        fun home(from: Color, hue: Hue): Turns {
            val to = hue.second
            val off = abs(from.red - to.red) + abs(from.green - to.green) + abs(from.blue - to.blue)
            return Turns(listOf(0f to from, 0.45f * min(off / 0.3f, 1f) to to, 1f to hue.line))
        }

        /** Some colours in a row, and how long they take. */
        private class Leg(val colours: List<Color>, val long: Float = 1f)

        /** Between two that are alike there's little to see, so it's short. */
        private fun to(from: Hue, leaves: Float, next: Hue, comes: Float, ways: Ways) =
            Leg(ways(from, leaves, next, comes), min(apart(from.tone(leaves), next.tone(comes)) / 46, 1.0).toFloat())

        /** One after the other. What's on the line at either end is somebody's: behind that it's between both of their colours. */
        private fun through(behind: Hue?, beneath: Hue?, vararg legs: Leg) = Turns(
            buildList {
                if (behind != null) add(-1f to behind.at(0.5f))
                val all = legs.sumOf { it.long.toDouble() }.toFloat()
                var gone = 0f
                for (leg in legs) {
                    leg.colours.forEachIndexed { at, colour -> add((gone + leg.long * at / leg.colours.lastIndex) / all to colour) }
                    gone += leg.long
                }
                if (beneath != null) add(2f to beneath.at(0.5f))
            },
        )
    }
}

/**
 * A row's piece of the line through the chat, behind what's in the row: from
 * what it has on the line, `half` as high as that and `from` under the row's
 * upper edge, to what's next.
 */
internal fun Modifier.strand(
    tie: Tie,
    turns: Turns,
    from: Float = 0f,
    half: Float = 0f,
    /** That's only about to appear: the line shows where it's going to be. */
    bare: Boolean = false,
    /** There's no row above it: the line comes down to there from beyond the screen, to and fro between these. */
    over: Turns? = null,
    tell: ((Told) -> Unit)? = null,
): Modifier = told(tell, tie, turns, from, half).drawWithCache {
    val high = size.height / density
    val to = high + tie.below
    val curve = Strand.piece(tie, from, if (half > 0 && !bare) from + half + 1 else from, high)
    val path = Path().apply {
        moveTo(curve.a.x, curve.a.y)
        cubicTo(curve.b.x, curve.b.y, curve.c.x, curve.c.y, curve.d.x, curve.d.y)
    }
    val brush = turns.brush(Strand.reach(tie, from, half, high))
    val top = from - half
    val above = over?.brush(Reach(top - ABOVE, 0f, top), TileMode.Mirror)
    onDrawBehind {
        if (Looks.strung) alongside {
            if (above != null) drawLine(above, Offset(Strand.X, -BEYOND), Offset(Strand.X, top), Strand.THICK)
            if (tie.ends) drawLine(turns.at(1f), Offset(Strand.X, to), Offset(Strand.X, to + BEYOND), Strand.THICK)
            drawPath(path, brush, style = whole)
        }
    }
}

/** The line at one spot: so far [aside], in dp, in that [colour]. */
internal data class LineAt(val aside: Float, val colour: Color)

/** What the line is like beside something this [high], so many pixels over its lower end. It's none where it's still the piece above. */
internal class Told(val high: Int, val at: (up: Float) -> LineAt?)

/** The list knows how the line goes from when it's laid out: what's beside the list is drawn before it. */
private fun Modifier.told(tell: ((Told) -> Unit)?, tie: Tie, turns: Turns, from: Float, half: Float) = if (tell == null) this else layout { row, room ->
    val all = row.measure(room)
    val high = all.height / density
    val reach = Strand.reach(tie, from, half, high)
    tell(
        Told(all.height) { up ->
            val y = high - up / density
            if (y < from) null else LineAt(Strand.lean(tie, from, high, up / density), turns.at(reach.along(y)))
        },
    )
    layout(all.width, all.height) { all.place(0, 0) }
}

/** From the line to what a message answers, where there's no picture beside it. */
fun Modifier.hook(hue: Hue, tie: Tie): Modifier = drawWithCache {
    val x = Strand.X + if (tie.right) Strand.ASIDE else -Strand.ASIDE
    val path = Path().apply {
        moveTo(x, -5f)
        lineTo(x, 2f)
        quadraticTo(x, 13f, x + 11, 13f)
        lineTo(Strand.WORDS - 6, 13f)
    }
    val style = Stroke(2.8f, cap = StrokeCap.Round)
    // As the line is there.
    val colour = if (tie.back) hue.second else hue.line
    onDrawBehind { if (Looks.strung) alongside { drawPath(path, colour, 0.85f, style) } }
}

/**
 * Your line, down to your own picture beside where you write, whose middle is
 * so far `above` the lower end, and `half` as high as that: on [from] what the
 * chat's is like where that's cut off.
 */
internal fun Modifier.strandEnd(hue: Hue, above: Float, half: Float, from: () -> LineAt?): Modifier = drawBehind {
    if (Looks.strung) alongside {
        val from = from()
        val end = size.height / density - above
        val x = Strand.X + (from?.aside ?: 0f)
        val brush = Turns.home(from?.colour ?: hue.second, hue).brush(Reach(0f, 0f, end, half))
        if (abs(x - Strand.X) < 0.05f) drawLine(brush, Offset(Strand.X, 0f), Offset(Strand.X, end), Strand.THICK)
        else drawPath(Path().apply { moveTo(x, 0f); cubicTo(x, end / 2, Strand.X, end / 2, Strand.X, end) }, brush, style = Stroke(Strand.THICK))
    }
}

/** The line wound round itself, each time in the next of these colours: a new day. */
@Composable
private fun Wound(colours: List<Color>) = Box(
    Modifier.size(18.dp, 20.dp).drawBehind {
        if (Looks.strung) inDp {
            // Between the turns there's nothing.
            drawRect(Shade.ground, Offset(6.5f, 0.5f), Size(5f, 19f))
            colours.forEachIndexed { at, colour ->
                val y = 4.5f + at * 5.5f
                drawLine(colour, Offset(5.6f, y + 0.8f), Offset(12.4f, y - 0.8f), 4.3f, StrokeCap.Round)
            }
        }
    },
)

/** The day over its first message, and where what you haven't read begins. */
@Composable
internal fun ChatDivider(
    day: String?,
    new: Boolean,
    /** Of whoever's message is under it, and of somebody else in the chat. */
    hue: Hue,
    other: Hue,
    /** How the line goes on from it. */
    tie: Tie,
    /** There's nothing above it. */
    oldest: Boolean,
    tell: ((Told) -> Unit)?,
    modifier: Modifier = Modifier,
) {
    val mine = LocalMine.current
    val turns = remember(hue, other) { Turns.between(other, hue) }
    // From what the line comes in to what it leaves in, but what's new is marked in your own.
    val round = remember(hue, other, new, mine) { if (new) mine.both.asReversed() else way(hue, 1f, other, 0f).let { listOf(it.first(), it[it.size / 2], it.last()) } }
    Row(
        modifier.fillMaxWidth()
            .strand(tie, turns, Strand.DAY_AT, Strand.DAY_HALF, over = turns.takeIf { oldest }, tell = tell)
            .padding(top = (Strand.DAY_AT - 10).dp, end = 14.dp).semantics(mergeDescendants = true) { heading() },
    ) {
        Box(Modifier.width((Strand.X * 2).dp), Alignment.TopCenter) { Wound(round) }
        Box(Modifier.heightIn(min = 20.dp), Alignment.CenterStart) {
            Text(
                listOfNotNull(day, "New".takeIf { new }).joinToString(" · "),
                color = if (new) mine.line else Shade.dim, style = dayWords,
            )
        }
    }
}

private val dayWords = look(13.0, FontWeight.SemiBold)
