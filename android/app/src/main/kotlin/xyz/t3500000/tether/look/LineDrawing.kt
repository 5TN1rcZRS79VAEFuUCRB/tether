package xyz.t3500000.tether.look

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Outline
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.drawscope.withTransform
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.toPath
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.LayoutDirection
import kotlin.math.PI
import kotlin.math.atan2
import kotlin.math.ceil
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt
import kotlin.math.sign
import kotlinx.coroutines.channels.Channel

/** Two colours that are closer than this, in degrees, look like one that hardly changes. */
private const val ALIKE = 50

/** How round the corners of a moving picture are, by how high it is. */
fun corner(high: Float) = min(high * 0.17f, 16f)

/** What's drawn in here is in dp. */
fun DrawScope.inDp(draw: DrawScope.() -> Unit) = scale(density, Offset.Zero, draw)

/** The same, from the side that lines of text begin at. */
fun DrawScope.alongside(draw: DrawScope.() -> Unit) {
    if (layoutDirection == LayoutDirection.Ltr) inDp(draw)
    else scale(-density, density, Offset(size.width / 2, 0f)) { translate(size.width / 2 * (1 - 1 / density)) { draw() } }
}

/** What a line this thick is drawn with, and the knot it's tied with round what's as wide. All of it is to be used `inDp`. */
internal class Cord(val thick: Float) {
    private val knot = Hitch(thick, thick)
    private val pieces = knot.pieces.map { it.toPath() }
    private val half = knot.half
    private val wide = thick + 1.2f
    private val gap = Stroke(knot.gap * 2)
    val whole = Stroke(thick, cap = StrokeCap.Round, join = StrokeJoin.Round)
    val dots = Stroke(
        thick, cap = StrokeCap.Round, join = StrokeJoin.Round, pathEffect = PathEffect.dashPathEffect(floatArrayOf(0.1f, thick * 2.6f)),
    )

    /** The knot, there on that ground. The line leaves it that way: at 0 to the right, round something that stands upright. */
    fun tie(scope: DrawScope, at: Offset, angle: Float, colour: Color, ground: Color, grown: Float = 1f, alpha: Float = 1f) = scope.withTransform({
        translate(at.x, at.y)
        rotate(angle * 180 / PI.toFloat(), Offset.Zero)
        scale(grown, grown, Offset.Zero)
    }) {
        drawRect(ground, Offset(-wide / 2, -half), Size(wide, half * 2), alpha)
        for (piece in pieces) {
            drawPath(piece, ground, alpha, gap)
            drawPath(piece, colour, alpha)
        }
    }
}

/** Everything a line is drawn with, kept from one picture to the next. All of it is to be used `inDp`. */
class LineBrush(private val line: Line) {
    private var known: Cord? = null
    private val cord get() = known?.takeIf { it.thick == line.thick } ?: Cord(line.thick).also { known = it }
    private val path = Path()
    private val rings = HashMap<Hue, Ring>()

    /** Both of somebody's colours round something this large, the same wherever that is. */
    private class Ring(val size: Size, hue: Hue) {
        val brush = tilt(size).let { Brush.linearGradient(hue.both, -it, it) }
    }

    /** What's in somebody's picture as long as that has corners: the same as among the pictures. */
    fun inside(scope: DrawScope, knot: Line.Knot, hue: Hue) {
        if (knot.round == 1f) return
        val half = Offset(knot.width, knot.height) / 2f * knot.scale
        scope.drawRoundRect(hue.low, knot.at - half, Size(half.x * 2, half.y * 2), CornerRadius(knot.corner), alpha = 1 - knot.round)
    }

    /** The pieces of the line, and the knots round what they're tied to, on that ground. */
    fun draw(scope: DrawScope, ground: Color) {
        if (line.come == 0f) return
        for (at in line.links.indices) scope.piece(at)
        for (at in line.links.indices) {
            scope.knot(at, at, ground)
            scope.knot(at, at + 1, ground)
        }
    }

    /** The ring round somebody, or the frame of a moving picture, and a shine `most` wide while they talk. */
    fun ring(scope: DrawScope, knot: Line.Knot, hue: Hue, most: Float) {
        val scale = knot.scale
        val size = Size(knot.width, knot.height)
        val half = Offset(size.width, size.height) / 2f * scale
        val loud = line.loud(knot)
        val shine = loud * most
        val colours = (rings[hue]?.takeIf { it.size == size } ?: Ring(size, hue).also { rings[hue] = it }).brush
        if (loud > 0.01f) scope.edge(knot, half, shine / 2, colours, Stroke(shine), 0.28f)
        val thick = knot.ring * scale
        if (thick < 0.1f || min(half.x, half.y) * 2 <= thick) return
        if (knot.who.away) {
            val dots = PathEffect.dashPathEffect(floatArrayOf(0.1f, thick * 2.2f))
            scope.edge(knot, half, -thick / 2, colours, Stroke(thick * 0.8f, cap = StrokeCap.Round, pathEffect = dots), 0.6f)
        } else {
            scope.edge(knot, half, -thick / 2, colours, Stroke(thick))
        }
    }

    /** Round somebody, that far outside their edge. */
    private fun DrawScope.edge(knot: Line.Knot, half: Offset, out: Float, colours: Brush, stroke: Stroke, alpha: Float = 1f) =
        translate(knot.at.x, knot.at.y) {
            val from = -half - Offset(out, out)
            val size = Size(2 * (half.x + out), 2 * (half.y + out))
            if (knot.round == 1f) drawOval(colours, from, size, alpha, stroke)
            else drawRoundRect(colours, from, size, CornerRadius(max(knot.corner + out, 0f)), alpha, stroke)
        }

    /** From the colour of the ring that a piece is tied to where it begins to that where it ends. */
    private fun colours(at: Int): List<Color> {
        val a = line.knots[at]
        val b = line.knots[at + 1]
        val (one, other) = a.who.hue to b.who.hue
        // Where they belong, so that nothing flickers while they sway.
        val leaves = spot(line.from(at, home = true) - a.seat.at)
        val comes = spot(line.to(at, home = true) - b.seat.at)
        if (one != null && other != null) {
            // Between two that are alike it'd look like a single colour: it goes through the other one of whoever it comes to.
            if (apart(one.tone(leaves), other.tone(comes)) >= ALIKE) return way(one, leaves, other, comes)
            return way(one, leaves, other, 1 - comes) + way(other, 1 - comes, other, comes).drop(1)
        }
        return listOf(one?.at(leaves) ?: other?.at(comes) ?: Shade.ink)
    }

    private fun DrawScope.piece(at: Int) {
        val a = line.knots[at]
        val b = line.knots[at + 1]
        // It grows towards whoever has just come.
        val there = (if (b.end) a.grown else b.grown + 0.1f).coerceIn(0f, 1f)
        val from = line.from(at)
        val to = line.to(at)
        val one = line.bend(at, from, to)
        val two = line.bendBack(at, from, to)
        path.rewind()
        path.moveTo(from.x, from.y)
        val loud = max(a.loud, b.loud) > 0.02f
        if (loud || there < 1) {
            val count = if (loud) ((to - from).getDistance() / 3).coerceIn(48f, 170f).toInt() else 36
            val until = (count * there).roundToInt()
            if (until == 0) return
            for (step in 1..until) {
                val spot = line.point(at, step / count.toFloat(), from, one, two, to)
                path.lineTo(spot.x, spot.y)
            }
        } else {
            path.cubicTo(one.x, one.y, two.x, two.y, to.x, to.y)
        }
        val away = a.who.away || b.who.away
        val colours = colours(at)
        val brush = colours.singleOrNull()?.let(::SolidColor) ?: Brush.linearGradient(colours, from, to)
        drawPath(path, brush, (if (away) 0.5f else 1f) * line.come, if (away) cord.dots else cord.whole)
    }

    /** Where a piece meets somebody, it's tied to the ring round them. */
    private fun DrawScope.knot(link: Int, who: Int, ground: Color) {
        val knot = line.knots[who]
        val hue = knot.who.hue ?: return
        if (knot.end || knot.who.away || knot.grown < 0.75f) return
        val at = if (link == who) line.from(link) else line.to(link)
        val off = if (knot.round > 0.5f) at - knot.at else if (link == who) knot.seat.out else knot.seat.into
        val way = off / max(off.getDistance(), 0.001f)
        val grown = min((knot.grown - 0.75f) * 4, 1f)
        cord.tie(this, at - way * (cord.thick / 2), atan2(off.y, off.x), hue.at(spot(off)), ground, grown, alpha = line.come)
    }
}

/** Something that moves for as long as there's a reason to. */
abstract class Moves {
    private var last = 0L

    /** How many seconds it went on by then. */
    private var each = 0f
    private val woken = Channel<Unit>(Channel.CONFLATED)

    /** Asked before each picture, where voices make it tremble. Whether there are any. */
    var hears: (() -> Boolean)? = null

    /** Nothing moves. */
    var rests = true
        private set

    /** Another one with each picture there is: what shows it reads this, and is drawn again. */
    var picture by mutableLongStateOf(0)
        private set

    /** A finger is on it. */
    abstract val held: Boolean

    /** It's so many seconds later. Whether anything still moves. */
    protected abstract fun step(passed: Float): Boolean

    /** Something is new. */
    open fun wake() {
        picture++
        woken.trySend(Unit)
    }

    /** For as long as it's shown and may move. */
    suspend fun move() {
        try {
            while (true) {
                last = 0
                rests = false
                while (!rests) {
                    withFrameNanos { now ->
                        // More of them than this would only keep the phone busy, unless a finger is on it.
                        if (now - last < SHORTEST && !held) return@withFrameNanos
                        rests = !until(now)
                        picture++
                    }
                }
                woken.receive()
            }
        } finally {
            rests = true
        }
    }

    /** Goes on until then. Whether anything still moves. */
    private fun until(now: Long): Boolean {
        // When a picture takes long, because a lot is new, they go on from where they were seen last, and don't make up for it:
        // the next one is there as soon as ever, and it would look like a jump.
        val passed = if (last == 0L) 1 / 60f else min(((now - last) / 1e9f).coerceIn(0f, 0.035f), each * 1.25f)
        last = now
        each = max(passed, 1 / 120f)
        // In small steps, also where the screen is slower.
        val steps = max(ceil(passed / 0.02f).toInt(), 1)
        var busy = false
        repeat(steps) { busy = step(passed / steps) }
        return busy
    }

    private companion object {
        /** From one picture to the next, in nanoseconds. */
        const val SHORTEST = 10_000_000L
    }
}

/** Lets a line move for as long as something on it does. */
class Motion(
    val line: Line,
    /**
     * How much everybody sways by themselves, and for how many seconds after
     * somebody looked at them. All the time would be nice to look at, but
     * would keep the phone busy.
     */
    private val sways: Float,
    private val lasts: Float,
) : Moves() {
    private var alone = 0f
    override val held get() = line.held

    override fun wake() {
        alone = 0f
        super.wake()
    }

    override fun step(passed: Float): Boolean {
        if (hears?.invoke() == true) alone = 0f
        alone += passed
        // The last seconds of it, less and less.
        val left = ((lasts - alone) / 5).coerceIn(0f, 1f)
        return line.step(passed, sways * left * left * (3 - 2 * left))
    }
}

/**
 * Somebody's face, laid out [across] wide where they belong on the line, at
 * [seat]: drawn where they are just now, and as large as it is there.
 *
 * It isn't a layer that moves, as each move of one is reported to screen
 * readers and to whatever else helps people with the phone. With everybody
 * swaying, a screen reader falls behind by seconds.
 */
fun Modifier.faceOf(motion: Motion, id: String, seat: Offset, across: Float) =
    goesWith(motion, id, seat, { it.scale * it.face / across }).graphicsLayer { /* What's in it is drawn once. */ }

/** Words beside them, [edge] from their middle: as far from the edge of the picture as ever. */
fun Modifier.wordsOf(motion: Motion, id: String, seat: Offset, edge: Float = 0f) =
    goesWith(motion, id, seat, { 1f }) { if (edge == 0f) 0f else sign(edge) * it.height / 2 * it.scale - edge }.graphicsLayer {
        motion.picture
        alpha = min(motion.line.knot(id)?.scale ?: 1f, 1f) * motion.line.come
    }

/** A moving picture of theirs, beside their [seat]: nothing of it is seen outside the [window] it has. */
fun Modifier.filmOf(motion: Motion, id: String, seat: Line.Seat) = goesWith(motion, id, seat.at, { it.scale }).graphicsLayer {
    val window = motion.window(id, seat)
    shape = Window(Rect(window.topLeft * density, window.size * density), (motion.line.knot(id)?.corner ?: 0f) * density)
    clip = true
}

/** How large they are just now, in the middle of their [seat]. */
fun Motion.window(id: String, seat: Line.Seat): Rect {
    picture
    val size = line.knot(id)?.run { Size(width, height) } ?: Size(seat.width, seat.high)
    return Rect(Offset(seat.width - size.width, seat.high - size.height) / 2f, size)
}

/** That much of something, or beyond it, with round corners. */
internal data class Window(val part: Rect, val corner: Float) : Shape {
    override fun createOutline(size: Size, layoutDirection: LayoutDirection, density: Density) =
        Outline.Rounded(RoundRect(part, CornerRadius(corner)))
}

/** Laid out beside [seat], and drawn where [id] is on the line just now: that much larger, and that much further down. */
private fun Modifier.goesWith(
    motion: Motion, id: String, seat: Offset, larger: (Line.Knot) -> Float, down: (Line.Knot) -> Float = { 0f },
) = drawWithContent {
    motion.picture
    val knot = motion.line.knot(id)
    val beside = if (knot == null) Offset.Zero else (knot.at - seat + Offset(0f, down(knot))) * density
    withTransform({
        translate(beside.x, beside.y)
        if (knot != null) scale(larger(knot))
    }) { this@drawWithContent.drawContent() }
}
