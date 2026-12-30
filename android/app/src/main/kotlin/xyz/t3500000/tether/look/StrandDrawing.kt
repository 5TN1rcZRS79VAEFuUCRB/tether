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
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.layout.layout
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import kotlin.math.abs

/** Higher than any screen: how far the line goes on beyond where a list ends. */
private const val BEYOND = 3000f

private val whole = Stroke(Strand.THICK, cap = StrokeCap.Round)

/**
 * A row's piece of the line through the chat, behind what's in the row: from
 * what it has on the line, `half` as high as that and `from` under the row's
 * upper edge, to what's next.
 */
internal fun Modifier.strand(
    tie: Tie,
    hue: Hue,
    next: Hue,
    from: Float = 0f,
    half: Float = 0f,
    /** There's no row above it: the line comes down to there from beyond the screen. */
    top: Float? = null,
    below: Below? = null,
): Modifier = told(below, tie, hue, next, from).drawWithCache {
    val high = size.height / density
    val to = high + tie.below
    val curve = Strand.piece(tie, from, if (half > 0) from + half + 1 else from, high)
    val path = Path().apply {
        moveTo(curve.a.x, curve.a.y)
        cubicTo(curve.b.x, curve.b.y, curve.c.x, curve.c.y, curve.d.x, curve.d.y)
    }
    val brush = if (!tie.last || next === hue) SolidColor(hue.line)
    else Brush.verticalGradient(Strand.EVEN to hue.line, 1 - Strand.EVEN to next.line, startY = from, endY = to)
    onDrawBehind {
        if (Looks.strung) alongside {
            if (top != null) drawLine(hue.line, Offset(Strand.X, -BEYOND), Offset(Strand.X, top), Strand.THICK)
            if (tie.ends) drawLine(next.line, Offset(Strand.X, to), Offset(Strand.X, to + BEYOND), Strand.THICK)
            drawPath(path, brush, style = whole)
        }
    }
}

/** The line at one spot: so far [aside], in dp, in that [colour]. */
internal data class LineAt(val aside: Float, val colour: Color)

/** The list knows how the line goes from when it's laid out: what's beside the list is drawn before it. */
private fun Modifier.told(below: Below?, tie: Tie, hue: Hue, next: Hue, from: Float) = if (below == null) this else layout { row, room ->
    val all = row.measure(room)
    val high = all.height / density
    below.line = { up ->
        LineAt(Strand.lean(tie, from, high, up / density), lerp(hue.line, next.line, Strand.turned(tie, from, high, up / density)))
    }
    layout(all.width, all.height) { all.place(0, 0) }
}

/** From the line to what a message answers, where there's no picture beside it. `right`: the side the line is on here. */
fun Modifier.hook(hue: Hue, right: Boolean): Modifier = drawWithCache {
    val x = Strand.X + if (right) Strand.ASIDE else -Strand.ASIDE
    val path = Path().apply {
        moveTo(x, -5f)
        lineTo(x, 2f)
        quadraticTo(x, 13f, x + 11, 13f)
        lineTo(Strand.WORDS - 6, 13f)
    }
    val style = Stroke(2.2f, cap = StrokeCap.Round)
    onDrawBehind { if (Looks.strung) alongside { drawPath(path, hue.line, 0.85f, style) } }
}

/** Your line, down to your own picture beside where you write, on [from] what the chat's is like where that's cut off. */
internal fun Modifier.strandEnd(hue: Hue, above: Float, from: () -> LineAt?): Modifier = drawBehind {
    if (Looks.strung) alongside {
        val from = from()
        val end = size.height / density - above
        val x = Strand.X + (from?.aside ?: 0f)
        val colour = from?.colour ?: hue.line
        val brush = if (colour == hue.line) SolidColor(colour) else Brush.verticalGradient(0f to colour, 0.85f to hue.line, startY = 0f, endY = end)
        if (abs(x - Strand.X) < 0.05f) drawLine(brush, Offset(Strand.X, 0f), Offset(Strand.X, end), Strand.THICK)
        else drawPath(Path().apply { moveTo(x, 0f); cubicTo(x, end / 2, Strand.X, end / 2, Strand.X, end) }, brush, style = Stroke(Strand.THICK))
    }
}

/** The line wound round itself: a new day. */
@Composable
private fun Wound(hue: Hue) = Box(
    Modifier.size(18.dp, 20.dp).drawBehind {
        if (Looks.strung) inDp {
            // Between the turns there's nothing.
            drawRect(Shade.ground, Offset(6.5f, 0.5f), Size(5f, 19f))
            for (y in floatArrayOf(4.5f, 10f, 15.5f)) {
                drawLine(hue.line, Offset(5.6f, y + 0.8f), Offset(12.4f, y - 0.8f), 4.3f, StrokeCap.Round)
            }
        }
    },
)

/** The day over its first message, and where what you haven't read begins. */
@Composable
fun ChatDivider(
    day: String?,
    new: Boolean,
    /** Of whoever's message is under it. */
    hue: Hue,
    /** How far the middle of what's next on the line is under this. */
    below: Float,
    /** There's nothing above it. */
    oldest: Boolean,
    modifier: Modifier = Modifier,
) {
    val mine = LocalMine.current
    val here = if (new) mine else hue
    Row(
        modifier.fillMaxWidth()
            .strand(Tie(below = below), here, hue, Strand.DAY_AT, 9.5f, if (oldest) Strand.DAY_AT - 9 else null)
            .padding(top = (Strand.DAY_AT - 10).dp, end = 14.dp).semantics(mergeDescendants = true) { heading() },
    ) {
        Box(Modifier.width((Strand.X * 2).dp), Alignment.TopCenter) { Wound(here) }
        Box(Modifier.heightIn(min = 20.dp), Alignment.CenterStart) {
            Text(
                listOfNotNull(day, "New".takeIf { new }).joinToString(" · "),
                color = if (new) mine.line else Shade.dim, style = dayWords,
            )
        }
    }
}

private val dayWords = look(13.0, FontWeight.SemiBold)
