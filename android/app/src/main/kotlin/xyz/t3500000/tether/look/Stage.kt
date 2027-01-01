package xyz.t3500000.tether.look

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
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
class Stage(private val ways: Ways = ::lingering) : Moves() {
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

        /** From 0, when it has just come, to 1; and back again, once they've left. */
        var there by mutableFloatStateOf(0f)
            private set
        private var goes = false
        private var yours = false

        /** How loud they are, from 0 to 1, and what that's going towards. */
        var loud = 0f
            private set
        internal var louder = 0f

        /** Where a finger holds its upper left corner. */
        internal var held: Offset? = null

        // The same places again, and what it looks like, as they move; and what they move towards.
        private val moment = Springs(ALL)
        private val goals = FloatArray(ALL)

        /** Something of that is another than before. */
        private var turned by mutableIntStateOf(0)

        /** How large the face in it is. */
        val face: Float get() = looks(FACE)

        /** From 0, a picture with corners, to 1: round. */
        val round: Float get() = (looks(ROUND) / 100).coerceIn(0f, 1f)

        /** How thick the ring round it is, and how high it lies above the others. */
        val ring: Float get() = max(looks(RING), 0f)
        val lift: Float get() = max(looks(LIFT), 0f)

        /** How round its corners are: the upper left one, and on from there to the right. */
        fun corner(which: Int): Float {
            val cornered = max(looks(CORNERS + which), 0f)
            return cornered + (min(width, height) / 2 - cornered) * round
        }

        /** Where it is, and what it looks like there. */
        internal val spot get() = Spot(place, face, ring, round, corner = (CORNERS until ALL).maxOf { max(looks(it), 0f) })

        /** It's a large one, and looks like it: nothing is left of a small one's ring, shadow or shape. */
        val large get() = round == 0f && ring == 0f && lift == 0f

        /** How much room it takes just now. It's still larger than where it belongs: whoever gets that room comes out over it. */
        private val room get() = width * height
        val shrinks get() = room > 1.1f * home.width * home.height

        /** It lies over the large ones, which the line runs between. */
        val small get() = kind == PaneKind.ROUND || kind == PaneKind.SMALL

        /**
         * How far it's in front of the others. Small ones are in front of large
         * ones, and whoever leaves or makes room is behind the others like them.
         * But whoever gets small goes behind everybody, until nobody large is
         * smaller than they are.
         */
        internal fun depth(among: List<Pane>) = when {
            !small -> if (goes) -1f else if (shrinks) -0.5f else if (kind == PaneKind.FILLING) 1f else 0f
            goes -> 3.8f
            !shrinks -> if (yours) 5f else 4f
            among.any { !it.small && it.room < room } -> -0.6f
            else -> 3.9f
        }

        private fun looks(which: Int): Float {
            turned
            return moment[which]
        }

        /** So that not all of them tremble alike. */
        internal val seed = id.length * 2.3f + id.sumOf { it.code } % 50

        internal fun belongs(pane: CallPane, display: Size, yours: Boolean, shared: Boolean) {
            goes = false
            this.yours = yours
            home = Rect(Offset(pane.x.toFloat(), pane.y.toFloat()), Size(pane.width.toFloat(), pane.height.toFloat()))
            kind = pane.kind
            goals[X] = home.left
            goals[Y] = home.top
            goals[WIDTH] = home.width
            goals[HEIGHT] = home.height
            goals[FACE] = faceIn(kind, home.size)
            goals[ROUND] = if (kind == PaneKind.ROUND) 100f else 0f
            goals[RING] = if (small) 2.5f else 0f
            goals[LIFT] = if (small) 8f else 0f
            // Those of a large one are round where they aren't at the edge of the display.
            val (left, top) = (home.left > 1) to (home.top > 1)
            val (right, bottom) = (home.right < display.width - 1) to (home.bottom < display.height - 1)
            listOf(left && top, right && top, right && bottom, left && bottom).forEachIndexed { at, inside ->
                goals[CORNERS + at] = if (small) (if (yours) 16f else 13f) else if (inside && !shared) 20f else 0f
            }
        }

        /** It's for nobody any more, and goes where it is: also when they had just switched their camera off, and were on their way from there. */
        internal fun leaves() {
            if (goes) return
            goes = true
            held = null
            louder = 0f
            for (which in 0 until ALL) goals[which] = moment[which]
        }

        /** It's where it belongs, at once. */
        internal fun settle(there: Float = 1f) {
            held = null
            for (which in 0 until ALL) moment[which] = goals[which]
            this.there = there
            show()
        }

        /** It goes on from where they were shown till now. */
        internal fun begins(spot: Spot) {
            settle()
            moment[FACE] = spot.face
            moment[ROUND] = spot.round * 100
            moment[RING] = spot.ring
            moment[LIFT] = 0f
            for (which in CORNERS until ALL) moment[which] = spot.corner
            lies(spot.place)
        }

        /** That's where it's to be seen now. */
        internal fun lies(place: Rect) {
            moment[X] = place.left
            moment[Y] = place.top
            moment[WIDTH] = place.width
            moment[HEIGHT] = place.height
            show()
        }

        /** Let go, at this speed. */
        internal fun thrown(way: Offset) {
            held = null
            moment.push(X, way.x)
            moment.push(Y, way.y)
        }

        private fun show() {
            x = moment[X]
            y = moment[Y]
            width = max(moment[WIDTH], 1f)
            height = max(moment[HEIGHT], 1f)
            turned++
        }

        internal fun step(passed: Float): Boolean {
            val hand = held
            var moves = false
            for (which in 0 until ALL) {
                moves = when {
                    hand == null || which > HEIGHT -> moment.step(which, goals[which], passed)
                    // It doesn't lag behind a finger.
                    else -> moment.step(which, if (which == X) hand.x else if (which == Y) hand.y else goals[which], passed, 700f, 1f)
                } || moves
            }
            val busy = moves || hand != null || there < 1
            there = if (goes) max(there - passed * 5, 0f) else min(there + passed * 4, 1f)
            loud += (louder - loud) * min(passed * (if (louder > loud) 40 else 9), 1f)
            if (moves) show()
            return busy || loud > 0.02f
        }

        private companion object {
            const val X = 0
            const val Y = 1
            const val WIDTH = 2
            const val HEIGHT = 3
            const val FACE = 4
            const val ROUND = 5
            const val RING = 6
            const val LIFT = 7
            const val CORNERS = 8
            const val ALL = 12
        }
    }

    /** Where one piece of the line ends at another, and is tied round it. */
    class Tied internal constructor(val at: Offset, val upright: Boolean, val by: Pane, private val rest: Later) {
        val there get() = rest.come
    }

    /** Between two pictures; its colours are those `of` somebody, or go from one's to the other's. */
    private class Piece(val from: Offset, val to: Offset, val beside: List<Pane>, val of: Pane?)

    /** What runs between the pictures that fill the display. It waits until they've made room. */
    private class Net(val pieces: List<Piece> = emptyList(), val knots: List<Tied> = emptyList(), val rest: Later = Later())

    /** What runs from a small one to the [next], or to the edge of the display that's nearer. */
    private class Tie(val pane: Pane, val next: Pane?, val right: Boolean, val rest: Later) {
        /** Who's at the other end, beyond the edge. */
        var beyond: Pane? = null

        /** How far down it meets the edge: where the small one belongs, also while that's somewhere else. */
        private val down = Springs(1).also { it[0] = pane.home.center.y }
        val low get() = down[0]

        fun step(passed: Float): Boolean {
            val moves = down.step(0, pane.home.center.y, passed)
            return rest.step(passed) || moves
        }
    }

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
        /** Which way it leaves who it's tied to; at its end, too, unless that's the edge of the display. */
        val side: Offset = Offset.Zero,
        val edge: Boolean = false,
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

    /** Who has left, and is still to be seen for a moment. */
    private var left by mutableStateOf(emptyList<Pane>())

    /** The last one is how it is now. The others are what's still to be seen of how it was. */
    private var nets = listOf(Net())
    private var ties = emptyList<Tie>()
    private var size = Size.Zero
    private var time = 0.0

    /** Whatever is on the pictures and beside them waits until everybody has come. */
    private val rest = Later()

    /** Nothing moves: whoever talks is only seen. */
    private var still = false

    override val held get() = panes.any { it.held != null }

    fun pane(id: String): Pane? = panes.firstOrNull { it.id == id } ?: left.firstOrNull { it.id == id }

    /** How far somebody is in front of the others just now. */
    fun depth(pane: Pane) = pane.depth(panes)

    /**
     * Everybody has their place. [who], with their colours, goes by the core's
     * numbers: the others, then you, then what's shared, if something is. Those
     * who are new go on [from] where they were shown till now. With [still] all
     * of it is there at once, and when the phone has been turned.
     */
    fun set(size: Size, who: List<Pair<String, Hue>>, places: CallPanes, still: Boolean, from: Map<String, Spot> = emptyMap()) {
        val before = (left + panes).associateBy { it.id }
        val atOnce = still || if (panes.isEmpty()) from.isEmpty() else size.width != this.size.width
        this.size = size
        this.still = still
        val you = places.people.lastIndex
        val all = who.zip(places.people + listOfNotNull(places.screen)).mapIndexed { at, (one, place) ->
            val (id, hue) = one
            (before[id] ?: Pane(id, hue)).also {
                it.hue = hue
                it.belongs(place, size, yours = at == you, shared = at > you)
                val spot = from[id]
                when {
                    atOnce -> it.settle()
                    id in before -> {}
                    spot != null -> it.begins(spot)
                    else -> it.settle(there = 0f)
                }
            }
        }
        if (atOnce) rest.atOnce() else if (panes.isEmpty()) rest.again()
        left = if (atOnce) emptyList() else before.values.filter { it !in all }.onEach(Pane::leaves)
        panes = all
        val pieces = places.pieces.map { piece ->
            Piece(
                Offset(piece.fromX.toFloat(), piece.fromY.toFloat()), Offset(piece.toX.toFloat(), piece.toY.toFloat()),
                piece.beside.map { all[it.toInt()] }, piece.of?.let { all[it.toInt()] },
            )
        }
        val last = nets.last()
        val same = pieces.size == last.pieces.size && pieces.zip(last.pieces).all { (a, b) -> a.from == b.from && a.to == b.to && a.beside == b.beside }
        if (!same) last.rest.end()
        val come = if (same && !atOnce) last.rest else later(atOnce)
        val knots = places.knots.map { Tied(Offset(it.x.toFloat(), it.y.toFloat()), it.upright, all[it.of.toInt()], come) }
        nets = (if (atOnce) emptyList() else nets.filter { it.rest !== come }) + Net(pieces, knots, come)
        tie(places.strung.map { all[it.toInt()] }, places.beyond?.let { all[it.toInt()] }, atOnce)
    }

    /** Small ones that are beside each other as before stay tied. Others are once both are nearly there. */
    private fun tie(strung: List<Pane>, beyond: Pane?, atOnce: Boolean) {
        val before = if (atOnce) emptyList() else ties
        val now = strung.mapIndexed { at, pane ->
            val next = strung.getOrNull(at + 1)
            before.firstOrNull { !it.rest.ends && it.pane == pane && it.next == next } ?: Tie(pane, next, onRight(pane), later(atOnce))
        }
        now.lastOrNull()?.beyond = beyond
        ties = before.filter { it !in now }.onEach { it.rest.end() } + now
    }

    private fun later(atOnce: Boolean) = Later().also { if (!atOnce) it.again() }
    private fun onRight(pane: Pane) = pane.place.center.x > size.width / 2

    /** Nobody is there any more. */
    fun clear() {
        panes = emptyList()
        left = emptyList()
        nets = listOf(Net())
        ties = emptyList()
    }

    /** Somebody has zoomed into it: that's [where] it's to be seen, for where it is. It goes on from there. */
    fun lies(id: String, where: (Rect) -> Rect) {
        pane(id)?.run { lies(where(place)) }
    }

    /** Where everybody is, and what they look like there. */
    fun spots(): Map<String, Spot> = panes.associate { it.id to it.spot }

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
        var busy = rest.step(passed)
        for (pane in panes) busy = pane.step(passed) || busy
        for (pane in left) busy = pane.step(passed) || busy
        for (net in nets) busy = net.rest.step(passed) || busy
        for (tie in ties) {
            // From the middle of the display on, the other edge is nearer.
            if (tie.next == null && !tie.rest.ends && tie.right != onRight(tie.pane)) {
                tie.rest.end()
                ties = ties + Tie(tie.pane, null, !tie.right, later(atOnce = false)).also { it.beyond = tie.beyond }
            }
            busy = tie.step(passed) || busy
        }
        if (left.any { it.there == 0f }) left = left.filter { it.there > 0 }
        if (nets.any { it.rest.over }) nets = nets.filter { !it.rest.over }
        if (ties.any { it.rest.over }) ties = ties.filter { !it.rest.over }
        return busy
    }

    /** How much there's to see of what runs between the pictures, and of what's on them and beside them. */
    val come get() = nets.last().rest.come
    val beside get() = rest.come

    /** Where what runs between the pictures is tied. */
    val knots get() = nets.flatMap { it.knots }

    /** What runs between the pictures that fill the display. It's in the colours of whoever talks beside it. */
    fun between(): List<Wire> = nets.flatMap { net -> net.pieces.map { wire(it, net.rest.come) } }

    private fun wire(piece: Piece, there: Float): Wire {
        val talks = piece.beside.maxBy(::loud)
        val theirs = (loud(talks) * 1.6f).coerceAtMost(1f)
        val all = ways((piece.of ?: piece.beside.first()).hue, 0f, (piece.of ?: piece.beside.last()).hue, 1f)
        val colours = if (theirs == 0f) all else all.mapIndexed { at, one -> lerp(one, talks.hue.at(at / (all.size - 1f)), theirs) }
        return Wire(piece.from, piece.to, Offset.Zero, colours, there, beside = talks, time = time, still = still)
    }

    /** From each small one to the next, and from the last of them to the edge of the display. */
    fun small(): List<Wire> = ties.map { tie ->
        val (pane, next) = tie.pane to tie.next
        if (next == null) {
            val beyond = tie.beyond
            val side = Offset(if (tie.right) 1f else -1f, 0f)
            val from = pane.edge(side)
            val leaves = spot(side)
            val colours = ways(pane.hue, leaves, (beyond ?: pane).hue, if (beyond == null) leaves else 1 - leaves)
            val to = Offset(if (tie.right) size.width + 3 else -3f, tie.low)
            // While you hold it, it hangs.
            val sag = Offset(0f, min((to - from).getDistance() * 0.12f, 26f))
            Wire(from, to, sag, colours, min(pane.there, tie.rest.come), pane, beyond, time = time, still = still, side = side, edge = true)
        } else {
            val side = side(pane, next)
            val from = pane.edge(side)
            val to = next.edge(-side)
            val colours = ways(pane.hue, spot(side), next.hue, spot(-side))
            Wire(from, to, Offset(0f, 4f), colours, minOf(pane.there, next.there, tie.rest.come), pane, next, time = time, still = still, side = side)
        }
    }

    /** Where its edge is on that side, whatever its shape. */
    private fun Pane.edge(side: Offset): Offset {
        val out = max(abs(side.x), abs(side.y))
        return place.center + Offset(side.x * width, side.y * height) / (2 * (out + (1 - out) * round))
    }

    /** On which side of one the other is: to the right or to the left of it, and while one is over the other, round its edge up to there. */
    private fun side(one: Pane, other: Pane): Offset {
        val way = other.place.center - one.place.center
        val across = (way.x * 2 / (one.width + other.width)).coerceIn(-1f, 1f)
        return Offset(across, sqrt(1 - across * across) * if (way.y < 0) -1 else 1)
    }
}

/** How large somebody's face is in a picture of that size. A round one has a ring round it, and room between them. */
fun faceIn(kind: PaneKind, picture: Size): Float =
    max(if (kind == PaneKind.ROUND) picture.width - 9 else min(min(picture.width, picture.height) * 0.42f, 120f), 1f)

/** What a stage's line is drawn with, kept from one picture to the next. All of it is to be used `inDp`. */
class StageBrush(private val stage: Stage) {
    private val cord = Cord(5f)
    private val knot = Cord(8f)
    private val thin = Cord(3.6f)
    private val path = Path()

    /** What runs between the pictures, on that ground. */
    fun between(scope: DrawScope, ground: Color) {
        for (wire in stage.between()) scope.draw(wire, cord)
        for (tied in stage.knots) {
            if (tied.there > 0) knot.tie(scope, tied.at, if (tied.upright) 0f else PI.toFloat() / 2, tied.by.hue.line, ground, alpha = tied.there)
        }
    }

    /** What ties the small ones together. */
    fun small(scope: DrawScope, ground: Color) {
        val wires = stage.small()
        for (wire in wires) scope.draw(wire, thin)
        for (wire in wires) {
            if (wire.there == 0f) continue
            val in_ = wire.side * (thin.thick / 2)
            // To the edge it goes wherever that is.
            val angle = (if (wire.edge) wire.to - wire.from else wire.side).let { atan2(it.y, it.x) }
            thin.tie(scope, wire.from - in_, angle, wire.colours.first(), ground, alpha = wire.there)
            if (!wire.edge) thin.tie(scope, wire.to + in_, angle, wire.colours.last(), ground, alpha = wire.there)
        }
    }

    private fun DrawScope.draw(wire: Stage.Wire, cord: Cord) {
        if (wire.there == 0f) return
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
