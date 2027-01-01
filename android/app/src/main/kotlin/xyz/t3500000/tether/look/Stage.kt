package xyz.t3500000.tether.look

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.lerp
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.atan2
import kotlin.math.max
import kotlin.math.min
import kotlin.math.pow
import kotlin.math.sin
import kotlin.math.sqrt
import xyz.t3500000.tether.core.CallPane
import xyz.t3500000.tether.core.CallPanes
import xyz.t3500000.tether.core.PaneKind

/**
 * Where everybody's picture is in a video call just now, in dp. The core says
 * where each belongs (its call::panes), and they glide there. The line runs
 * between those that fill the display, and from one small one to the next, up
 * to the edge. (The iPhone's one is ios/Tether/Look/Stage.swift.)
 */
class Stage(private val ways: Ways = ::way) : Moves() {
    /** Somebody's picture, or a shared screen. */
    class Pane internal constructor(val id: String, hue: Hue) {
        /** Where it belongs, and what it is there. */
        var home by mutableStateOf(Rect.Zero)
            private set
        var kind by mutableStateOf(PaneKind.FILLING)
            private set

        /** Their colours. */
        var hue = hue
            internal set

        /** Where it is. What's laid out by one of these isn't laid out again when others change. */
        var x by mutableFloatStateOf(0f)
            private set
        var y by mutableFloatStateOf(0f)
            private set
        var width by mutableFloatStateOf(0f)
            private set
        var height by mutableFloatStateOf(0f)
            private set
        val place get() = Rect(Offset(x, y), Size(width, height))

        /** From 0, when it has just come, to 1. */
        var there by mutableFloatStateOf(0f)
            private set

        /** How loud they are, from 0 to 1, and what that's going towards. */
        var loud = 0f
            private set
        internal var louder = 0f

        /** Where a finger holds its upper left corner. */
        internal var held: Offset? = null

        // The same places again, and how fast each changes.
        private val at = FloatArray(4)
        private val speed = FloatArray(4)

        /** So that not all of them tremble alike. */
        internal val seed = id.length * 2.3f + id.sumOf { it.code } % 50

        internal fun belongs(pane: CallPane) {
            home = Rect(Offset(pane.x.toFloat(), pane.y.toFloat()), Size(pane.width.toFloat(), pane.height.toFloat()))
            kind = pane.kind
        }

        /** It's where it belongs, at once. */
        internal fun settle(there: Float = 1f) {
            for (which in at.indices) {
                at[which] = goal(which)
                speed[which] = 0f
            }
            held = null
            this.there = there
            show()
        }

        /** Let go, at this speed. */
        internal fun thrown(way: Offset) {
            held = null
            speed[0] = way.x
            speed[1] = way.y
        }

        private fun goal(which: Int) = when (which) {
            0 -> held?.x ?: home.left
            1 -> held?.y ?: home.top
            2 -> home.width
            else -> home.height
        }

        private fun show() {
            x = at[0]
            y = at[1]
            width = max(at[2], 1f)
            height = max(at[3], 1f)
        }

        internal fun step(passed: Float): Boolean {
            val pull = if (held != null) 700f else 190f
            val brake = 2 * sqrt(pull) * if (held != null) 1f else 0.86f
            var busy = held != null || there < 1
            for (which in at.indices) {
                val left = goal(which) - at[which]
                if (abs(left) < 0.05f && abs(speed[which]) < 1f) {
                    at[which] += left
                    speed[which] = 0f
                } else {
                    speed[which] += (left * pull - speed[which] * brake) * passed
                    at[which] += speed[which] * passed
                    busy = true
                }
            }
            there = min(there + passed * 4, 1f)
            loud += (louder - loud) * min(passed * (if (louder > loud) 40 else 9), 1f)
            show()
            return busy || loud > 0.02f
        }
    }

    /** Where one piece of the line ends at another, and is tied round it. */
    class Tied(val at: Offset, val upright: Boolean, val by: Pane)

    /** Between two pictures; its colours are those `of` somebody, or go from one's to the other's. */
    private class Piece(val from: Offset, val to: Offset, val beside: List<Pane>, val of: Pane?)

    /** A piece of the line, as it is just now. */
    class Wire internal constructor(
        val from: Offset,
        val to: Offset,
        /** How far its middle hangs beside the straight way. */
        val sag: Offset,
        /** From where it begins to its end, evenly. */
        val colours: List<Color>,
        val there: Float,
        /** Who shakes it: from where it begins, from its end, or all of it from beside. */
        private val begins: Pane? = null,
        private val ends: Pane? = null,
        private val beside: Pane? = null,
        private val time: Double = 0.0,
        still: Boolean = false,
    ) {
        private val far = max((to - from).getDistance(), 1f)

        /** It isn't just a bow. */
        val shakes = !still && listOf(begins, ends, beside).any { it != null && it.loud > 0.02f }

        /** One of the points along it, `part` of the way. */
        fun point(part: Float): Offset {
            val spot = from + (to - from) * part + sag * (4 * part * (1 - part))
            if (!shakes) return spot
            var off = 0f
            // It has to stay where it's tied.
            if (begins != null) off += wave(begins, part) * min(part * 7, 1f) * (1 - part).pow(0.8f)
            if (ends != null) off += wave(ends, part) * min((1 - part) * 7, 1f) * part.pow(0.8f)
            if (beside != null) off += wave(beside, part) * 0.8f * max(sin(PI.toFloat() * part), 0f).pow(0.7f)
            val way = (to - from) / far
            return spot + Offset(-way.y, way.x) * off
        }

        private fun wave(pane: Pane, part: Float): Float {
            val along = part * far
            val slow = sin(along * 0.085 - time * 23 + pane.seed) * 6
            val fast = sin(along * 0.16 - time * 37 + pane.seed * 2) * 3
            return pane.loud * (slow + fast).toFloat() * (far / 150).coerceIn(0.25f, 1f)
        }
    }

    /** Everybody who's there, and what's shared. */
    var panes by mutableStateOf(emptyList<Pane>())
        private set
    private var pieces = emptyList<Piece>()
    var knots = emptyList<Tied>()
        private set
    private var strung = emptyList<Pane>()
    private var beyond: Pane? = null
    private var size = Size.Zero
    private var time = 0.0

    /** Since when the pieces are where they are now, in seconds. They wait until the pictures have made room. */
    private var since = 0f

    /** Nothing moves: whoever talks is only seen. */
    private var still = false

    override val held get() = panes.any { it.held != null }

    fun pane(id: String): Pane? = panes.firstOrNull { it.id == id }

    /**
     * Everybody has their place. [who], with their colours, goes by the core's
     * numbers: the others, then you, then what's shared, if something is. With
     * [still] all of it is there at once.
     */
    fun set(size: Size, who: List<Pair<String, Hue>>, places: CallPanes, still: Boolean) {
        val before = panes.associateBy { it.id }
        val first = before.isEmpty()
        this.size = size
        this.still = still
        val all = who.zip(places.people + listOfNotNull(places.screen)) { (id, hue), place ->
            (before[id] ?: Pane(id, hue)).also {
                it.hue = hue
                it.belongs(place)
                if (still || first) it.settle() else if (id !in before) it.settle(there = 0f)
            }
        }
        val new = places.pieces.map { piece ->
            Piece(
                Offset(piece.fromX.toFloat(), piece.fromY.toFloat()), Offset(piece.toX.toFloat(), piece.toY.toFloat()),
                piece.beside.map { all[it.toInt()] }, piece.of?.let { all[it.toInt()] },
            )
        }
        val same = new.size == pieces.size && new.zip(pieces).all { (a, b) -> a.from == b.from && a.to == b.to }
        if (still || first) since = COMES + WAITS else if (!same) since = 0f
        pieces = new
        knots = places.knots.map { Tied(Offset(it.x.toFloat(), it.y.toFloat()), it.upright, all[it.of.toInt()]) }
        strung = places.strung.map { all[it.toInt()] }
        beyond = places.beyond?.let { all[it.toInt()] }
        panes = all
    }

    fun setLoud(id: String, loud: Float) {
        pane(id)?.louder = loud.coerceIn(0f, 1f)
    }

    /** How loud somebody looks. */
    fun loud(pane: Pane) = if (still) pane.louder else pane.loud

    /** A finger holds it, with its upper left corner there. */
    fun hold(id: String, corner: Offset) {
        pane(id)?.held = corner
        wake()
    }

    /** It goes on to where it belongs from now on, coming from that way. */
    fun release(id: String, speed: Offset) {
        pane(id)?.takeIf { it.held != null }?.thrown(speed)
        wake()
    }

    public override fun step(passed: Float): Boolean {
        hears?.invoke()
        time += passed
        since = min(since + passed, WAITS + COMES)
        var busy = since < WAITS + COMES
        for (pane in panes) busy = pane.step(passed) || busy
        return busy
    }

    /** How much there's to see of what runs between the pictures. */
    val come get() = ((since - WAITS) / COMES).coerceIn(0f, 1f)

    /** What runs between the pictures that fill the display. It's in the colours of whoever talks beside it. */
    fun between(): List<Wire> = pieces.map { piece ->
        val talks = piece.beside.maxBy(::loud)
        val theirs = (loud(talks) * 1.6f).coerceAtMost(1f)
        val all = ways((piece.of ?: piece.beside.first()).hue, 0f, (piece.of ?: piece.beside.last()).hue, 1f)
        val colours = if (theirs == 0f) all else all.mapIndexed { at, one -> lerp(one, talks.hue.at(at / (all.size - 1f)), theirs) }
        Wire(piece.from, piece.to, Offset.Zero, colours, come, beside = talks, time = time, still = still)
    }

    /** From each small one to the next, and from the last of them to the edge of the display. */
    fun small(): List<Wire> = strung.mapIndexed { at, pane ->
        val next = strung.getOrNull(at + 1)
        val middle = pane.place.center
        if (next == null) {
            val right = middle.x > size.width / 2
            val from = middle + Offset(if (right) pane.width / 2 else -pane.width / 2, 0f)
            val leaves = spot(from - middle)
            val colours = ways(pane.hue, leaves, (beyond ?: pane).hue, if (beyond == null) leaves else 1 - leaves)
            val to = Offset(if (right) size.width + 3 else -3f, pane.home.center.y)
            // While you hold it, it hangs.
            val sag = Offset(0f, min((to - from).getDistance() * 0.12f, 26f))
            Wire(from, to, sag, colours, pane.there, pane, beyond, time = time, still = still)
        } else {
            val there = next.place.center
            val side = if (there.x > middle.x) 0.5f else -0.5f
            val from = middle + Offset(side * pane.width, 0f)
            val to = there - Offset(side * next.width, 0f)
            val colours = ways(pane.hue, spot(from - middle), next.hue, spot(to - there))
            Wire(from, to, Offset(0f, 4f), colours, min(pane.there, next.there), pane, next, time = time, still = still)
        }
    }

    private companion object {
        /** Seconds until the pieces come, and how long that takes. */
        const val WAITS = 0.16f
        const val COMES = 0.26f
    }
}

/** What a stage's line is drawn with, kept from one picture to the next. All of it is to be used `inDp`. */
class StageBrush(private val stage: Stage) {
    private val cord = Cord(5f)
    private val knot = Cord(8f)
    private val thin = Cord(3.6f)
    private val path = Path()

    /** What runs between the pictures, on that ground. */
    fun between(scope: DrawScope, ground: Color) {
        if (stage.come == 0f) return
        for (wire in stage.between()) scope.draw(wire, cord)
        for (tied in stage.knots) {
            knot.tie(scope, tied.at, if (tied.upright) 0f else PI.toFloat() / 2, tied.by.hue.line, ground, alpha = stage.come)
        }
    }

    /** What ties the small ones together. */
    fun small(scope: DrawScope, ground: Color) {
        val wires = stage.small()
        for (wire in wires) scope.draw(wire, thin)
        wires.forEachIndexed { at, wire ->
            val way = wire.to - wire.from
            val last = at == wires.lastIndex
            // The last one goes wherever the edge is. Between two of them it's as good as level.
            val angle = if (last) atan2(way.y, way.x) else 0f
            val in_ = Offset(if (way.x > 0) thin.thick / 2 else -thin.thick / 2, 0f)
            thin.tie(scope, wire.from - in_, angle, wire.colours.first(), ground, alpha = wire.there)
            if (!last) thin.tie(scope, wire.to + in_, angle, wire.colours.last(), ground, alpha = wire.there)
        }
    }

    private fun DrawScope.draw(wire: Stage.Wire, cord: Cord) {
        path.rewind()
        path.moveTo(wire.from.x, wire.from.y)
        if (wire.shakes) {
            val count = ((wire.to - wire.from).getDistance() / 3).coerceIn(16f, 170f).toInt()
            for (step in 1..count) wire.point(step / count.toFloat()).let { path.lineTo(it.x, it.y) }
        } else {
            val bend = (wire.from + wire.to) / 2f + wire.sag * 2f
            path.quadraticTo(bend.x, bend.y, wire.to.x, wire.to.y)
        }
        drawPath(path, Brush.linearGradient(wire.colours, wire.from, wire.to), wire.there, cord.whole)
    }
}
