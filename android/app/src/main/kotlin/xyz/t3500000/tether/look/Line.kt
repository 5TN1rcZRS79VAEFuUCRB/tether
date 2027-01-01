package xyz.t3500000.tether.look

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import kotlin.math.pow
import kotlin.math.sin
import kotlin.math.sqrt
import xyz.t3500000.tether.core.PaneKind

/**
 * One line, and everybody is on it, one after the other. It sags between the
 * pictures and trembles when somebody talks, and when somebody is pulled at,
 * it takes the neighbours along. This is how it moves; what shows the
 * pictures says where everybody belongs, in dp. (The computers' one is
 * desktop/src/look/line.rs.)
 */
class Line(
    /** How thick it is, and how much longer than the straight way. */
    var thick: Float,
    private val slack: Float,
    /** How far the middle of a piece may hang down, however long it is. */
    private val deepest: Float = Float.POSITIVE_INFINITY,
    /** Between somebody's picture and the ring round it. */
    private val room: Float = 2f,
) {
    /** Where somebody belongs. */
    data class Seat(
        /** The middle. */
        val at: Offset,
        val width: Float,
        /** None: it's round. */
        val height: Float? = null,
        /** The sides where the line comes in and where it goes on, as directions. */
        val into: Offset = Offset(-1f, 0f),
        val out: Offset = Offset(1f, 0f),
    ) {
        val high get() = height ?: width

        /** The line comes from above and goes on below. */
        fun upright() = copy(into = Offset(0f, -1f), out = Offset(0f, 1f))
        val stands get() = into.y != 0f
    }

    /** Who's on the line. */
    data class Tied(
        val id: String,
        val hue: Hue? = null,
        /** Not there yet: with dots. */
        val away: Boolean = false,
    )

    /** Where the line comes from, or goes on to. */
    data class End(val at: Offset, val hue: Hue?)

    /** Somebody, and where they are at the moment. */
    class Knot internal constructor(
        who: Tied,
        seat: Seat,
        /** So not all sway alike. */
        internal val seed: Float = 0f,
        /** From 0, when they've just come, to 1. */
        internal var grown: Float = 1f,
        /** Not a person but where the line comes from or goes on to. */
        internal val end: Boolean = false,
    ) {
        var who = who
            internal set
        var seat = seat
            private set
        var at = seat.at
            internal set
        internal var speed = Offset.Zero

        /** They come from somewhere else: until they're there, the line doesn't pull at anybody beside them. */
        internal var comes = false
            private set

        // What they look like, as that changes on the way from one seat to another, and what it changes towards.
        private val looks = Springs(ALL)
        private val goals = FloatArray(ALL)
        val width get() = looks[WIDTH]
        val height get() = looks[HEIGHT]

        /** How large their face is in there. */
        val face get() = looks[FACE]

        /** From 0, a picture with corners, to 1: round. */
        val round get() = (looks[ROUND] / 100).coerceIn(0f, 1f)

        /** How thick the ring round them is. */
        val ring get() = max(looks[RING], 0f)

        /** How round their corners are, and how round those of a picture would be. */
        val corner: Float get() = cornered + (min(width, height) / 2 - cornered) * round
        internal val cornered get() = max(looks[CORNER], 0f)

        /** How loud they are, from 0 to 1, and what that's going towards. */
        internal var loud = 0f
        internal var louder = 0f
        internal var held: Offset? = null

        /** 1 when it's as large as it should be. */
        val scale: Float
            get() = (1 - (1 - grown.coerceIn(0f, 1f)).pow(3)) * (1 + loud * (if (seat.height == null) 0.03f else 0.006f))

        /** There, with a face that large and a ring that thick. */
        internal fun belongs(seat: Seat, face: Float, ring: Float) {
            this.seat = seat
            goals[WIDTH] = seat.width
            goals[HEIGHT] = seat.high
            goals[FACE] = face
            goals[ROUND] = if (seat.height == null) 100f else 0f
            goals[RING] = ring
            goals[CORNER] = corner(seat.high)
        }

        /** They look as they should, at once. */
        internal fun settle() {
            for (which in 0 until ALL) looks[which] = goals[which]
        }

        /** They go on from where they were shown till now: with their middle there. */
        internal fun begins(spot: Spot, at: Offset) {
            this.at = at
            speed = Offset.Zero
            grown = 1f
            held = null
            comes = true
            looks[WIDTH] = spot.place.width
            looks[HEIGHT] = spot.place.height
            looks[FACE] = spot.face
            looks[ROUND] = spot.round * 100
            looks[RING] = spot.ring
            looks[CORNER] = spot.corner
        }

        /** They're there, or somebody holds them. */
        internal fun hasCome() {
            comes = false
        }

        /** `passed` seconds later. Whether they still change. */
        internal fun turn(passed: Float): Boolean {
            var moves = false
            for (which in 0 until ALL) moves = looks.step(which, goals[which], passed) || moves
            return moves
        }

        private companion object {
            const val WIDTH = 0
            const val HEIGHT = 1
            const val FACE = 2
            const val ROUND = 3
            const val RING = 4
            const val CORNER = 5
            const val ALL = 6
        }
    }

    /** A piece of the line between two of them. */
    internal class Link(val first: String, val second: String) {
        /** How far its middle is from the straight way. */
        var off = Offset.Zero
        var speed = Offset.Zero

        /** How long it is without being pulled. */
        var rest = 0f
        var middle: Offset? = null

        /** It goes around, from one row to the next. */
        var turn = false

        /** How far its middle hangs beside the straight way. */
        fun hang(from: Offset, to: Offset): Offset {
            val way = to - from
            val far = max(way.getDistance(), 1f)
            val sag = sqrt(max(0.375f * far * (rest - far), 0f))
            return if (turn) Offset(0f, min(sag * 0.2f, 10f)) else Offset(sag * 0.3f * abs(way.y) / far, sag * abs(way.x) / far)
        }
    }

    var knots: List<Knot> = emptyList()
        private set
    internal var links: List<Link> = emptyList()
        private set
    private var time = 0.0
    var size = Size.Zero
        private set

    /** Where all of it is on the page, as far as somebody said so, and where everybody was there until now. */
    private var lies: Offset? = null
    private var from = emptyMap<String, Spot>()

    /** The line itself, and names, wait until those who come from somewhere else are nearly there. */
    private val rest = Later()
    val come get() = rest.come

    /** Nothing moves: whoever talks only shines. */
    private var calm = false

    /** How large the picture of somebody is whose seat is that wide. */
    fun face(wide: Float) = max(wide - 2 * (thick + room), 1f)

    /**
     * Everybody who should be on it, in their order, where they belong, and
     * where the line comes from and goes on to. With `calm` they're there at
     * once, and when the phone has been `turned`. With `there` those of the
     * first time are. Otherwise they go on `from` where they were shown till
     * now, if they were.
     */
    fun set(
        size: Size, people: List<Pair<Tied, Seat>>, start: End? = null, end: End? = null, calm: Boolean = false, there: Boolean = false,
        from: Map<String, Spot> = emptyMap(), turned: Boolean = false,
    ) {
        this.size = size
        this.calm = calm
        val before = knots.filter { !it.end }.associateByTo(HashMap()) { it.who.id }
        val first = before.isEmpty() && from.isEmpty()
        fun edge(id: String, end: End) = Knot(Tied(id, end.hue), Seat(end.at, 0f), end = true)
        knots = buildList {
            start?.let { add(edge(START, it)) }
            people.forEachIndexed { at, (who, seat) ->
                val round = seat.height == null
                val face = if (round) face(seat.width) else faceIn(PaneKind.SMALL, Size(seat.width, seat.high))
                val ring = if (round) thick else min(thick, 4f)
                val known = before.remove(who.id)
                known?.who = who
                known?.belongs(seat, face, ring)
                // One after the other, the first time.
                add(known ?: Knot(who, seat, seed = at * 3.7f + 1, grown = if (first) -0.16f * at else 0f).also {
                    it.belongs(seat, face, ring)
                    it.settle()
                })
            }
            end?.let { add(edge(END, it)) }
        }
        val old = links.toMutableList()
        links = knots.zipWithNext { a, b ->
            val known = old.firstOrNull { it.first == a.who.id && it.second == b.who.id }?.also(old::remove)
            (known ?: Link(a.who.id, b.who.id)).apply {
                turn = !a.end && !b.end && a.seat.out.x * b.seat.into.x + a.seat.out.y * b.seat.into.y > 0
            }
        }
        links.forEachIndexed { at, link ->
            val far = max((to(at, home = true) - from(at, home = true)).getDistance(), 1f)
            // `hang`, the other way round.
            val most = 1 + deepest * deepest / (0.375f * far * far)
            link.rest = far * if (link.turn) 1.25f else min(slack, most)
        }
        if (turned) lies = null
        if (calm || turned || first && there) {
            settle()
        } else if (from.isNotEmpty()) {
            this.from = from
            goOn()
        }
    }

    private fun goOn() {
        for (knot in knots) from[knot.who.id]?.let { knot.begins(it, it.place.center - (lies ?: Offset.Zero)) }
        rest.again()
    }

    /**
     * That's where all of it is on the page. If it was elsewhere before, they
     * stay where they are to be seen, and go to their seats from there.
     * Returns whether anything is to be drawn elsewhere now.
     */
    fun lies(at: Offset): Boolean {
        val off = at - (lies ?: at)
        lies = at
        if (calm || from.isEmpty() && off == Offset.Zero) return false
        // So far it was only known where they were on the page.
        if (from.isNotEmpty()) goOn() else for (knot in knots) if (!knot.end) knot.at -= off
        return true
    }

    /** Where everybody is on the page, and what they look like there. */
    fun spots(): Map<String, Spot> = knots.filter { !it.end }.associate { knot ->
        val half = Offset(knot.width, knot.height) / 2f * knot.scale
        val middle = (lies ?: Offset.Zero) + knot.at
        knot.who.id to Spot(Rect(middle - half, middle + half), knot.face * knot.scale, knot.ring * knot.scale, knot.round, knot.cornered)
    }

    /** Nobody is on it any more. */
    fun clear() {
        knots = emptyList()
        links = emptyList()
        from = emptyMap()
    }

    /** Everything is where it belongs, at once. */
    fun settle() {
        from = emptyMap()
        rest.atOnce()
        for (knot in knots) {
            knot.at = knot.seat.at
            knot.speed = Offset.Zero
            knot.loud = 0f
            knot.grown = 1f
            knot.held = null
            knot.hasCome()
            knot.settle()
        }
        links.forEachIndexed { at, link ->
            link.off = link.hang(from(at), to(at))
            link.speed = Offset.Zero
            link.middle = null
        }
    }

    fun knot(id: String): Knot? = knots.firstOrNull { it.who.id == id }

    /** How loud somebody looks. */
    fun loud(knot: Knot) = if (calm) knot.louder else knot.loud

    fun setLoud(id: String, loud: Float) {
        knot(id)?.louder = loud.coerceIn(0f, 1f)
    }

    /** Hold somebody there, or let go. */
    fun hold(id: String, at: Offset?) {
        knot(id)?.held = at
    }

    /** Somebody is held. */
    val held get() = knots.any { it.held != null }

    /** Give the line a push where somebody is. */
    fun pluck(id: String, power: Float) {
        knot(id)?.let { it.speed += Offset(0f, power * 0.6f) }
        for (link in links) if (link.first == id || link.second == id) link.speed += Offset(0f, power)
    }

    /**
     * `passed` seconds later; `sway` from 0 to 1 is how much they move by
     * themselves. Returns whether anything still moves.
     */
    fun step(passed: Float, sway: Float): Boolean {
        val step = passed.coerceIn(0f, 0.03f)
        time += step
        from = emptyMap()
        var busy = rest.step(step) || sway > 0
        // How far each piece is pulled, and where to.
        val pulls = FloatArray(links.size)
        val ways = Array(links.size) { at ->
            val way = to(at) - from(at)
            val far = max(way.getDistance(), 1f)
            pulls[at] = if (knots[at].comes || knots[at + 1].comes) 0f else max(far - links[at].rest, 0f)
            way / far
        }
        knots.forEachIndexed { at, knot ->
            if (knot.end) return@forEachIndexed
            // The link before this one ends here, the one after begins here.
            var force = Offset.Zero
            if (at > 0) force -= ways[at - 1] * (pulls[at - 1] * 170)
            if (at < pulls.size) force += ways[at] * (pulls[at] * 170)
            val held = knot.held
            if (held != null) knot.hasCome()
            val to = held ?: (knot.seat.at + Offset(
                sway * sin(time * 0.55 + knot.seed).toFloat() * 3,
                sway * sin(time * 0.8 + knot.seed * 1.7).toFloat() * 4 - knot.loud * 3,
            ))
            // On the way from somewhere else they move as the pictures do.
            force += if (knot.comes) (to - knot.at) * Springs.PULL - knot.speed * (2 * sqrt(Springs.PULL) * Springs.BRAKE)
            else (to - knot.at) * (if (held != null) 420f else 70f) - knot.speed * (if (held != null) 34f else 10f)
            knot.speed += force * step
            knot.at += knot.speed * step
            if (knot.comes && (knot.at - to).sum() < 1 && knot.speed.sum() < 10) knot.hasCome()
            // It's there with the voice, and goes a little after it.
            knot.loud += (knot.louder - knot.loud) * min(step * (if (knot.louder > knot.loud) 40 else 9), 1f)
            knot.grown = min(knot.grown + step * 3.4f, 1f)
            busy = knot.turn(step) || busy || held != null || knot.comes || knot.grown < 1 || knot.loud > 0.02f ||
                (knot.at - to).sum() > 0.15f || knot.speed.sum() > 0.6f
        }
        links.forEachIndexed { at, link ->
            val from = from(at)
            val to = to(at)
            val wanted = link.hang(from, to)
            val middle = (from + to) / 2f
            // As long as there's nothing to see of it, it hangs as if they had always been there.
            if (come == 0f) {
                link.off = wanted
                link.speed = Offset.Zero
                link.middle = middle
                return@forEachIndexed
            }
            // It's slow to follow when its ends move.
            link.middle?.let { link.off -= (middle - it).let { off -> Offset(off.x.coerceIn(-30f, 30f), off.y.coerceIn(-30f, 30f)) } * 0.5f }
            link.middle = middle
            link.speed += ((wanted - link.off) * (90 + pulls[at] * 9) - link.speed * 4.6f) * step
            link.off += link.speed * step
            busy = busy || link.speed.sum() > 1
        }
        return busy
    }

    /** Where a piece begins, at the edge of what it's tied to; at `home`, where that belongs. */
    internal fun from(at: Int, home: Boolean = false) = tip(at, knots[at], knots[at + 1], knots[at].seat.out, home)

    /** Where it ends. */
    internal fun to(at: Int, home: Boolean = false) = tip(at, knots[at + 1], knots[at], knots[at + 1].seat.into, home)

    private fun tip(link: Int, knot: Knot, other: Knot, side: Offset, home: Boolean): Offset {
        val seat = knot.seat
        val middle = if (home) seat.at else knot.at
        if (knot.end) return middle
        val (width, high) = if (home) seat.width to seat.high else knot.width * knot.scale to knot.height * knot.scale
        val edge = Offset(side.x * width, side.y * high) / 2f
        val round = if (!home) knot.round else if (seat.height == null) 1f else 0f
        if (round == 0f || links[link].turn) return middle + edge
        // Of something round, the point that's nearest.
        val way = (if (home) other.seat.at else other.at) - middle
        val near = way / max(way.getDistance(), 1f) * (min(width, high) / 2)
        return middle + edge + (near - edge) * round
    }

    /** The first of the two points a piece bends towards. */
    internal fun bend(at: Int, from: Offset, to: Offset): Offset {
        val link = links[at]
        if (!link.turn) return from + (to - from) / 3f + link.off * (4 / 3f)
        val round = round(at, from, to)
        return Offset(around(at, from, to, round, from.x) + link.off.x, from.y + knots[at].seat.out.y * round + link.off.y).within(round)
    }

    /** And the second. */
    internal fun bendBack(at: Int, from: Offset, to: Offset): Offset {
        val link = links[at]
        if (!link.turn) return from + (to - from) * (2 / 3f) + link.off * (4 / 3f)
        val round = round(at, from, to)
        return Offset(around(at, from, to, round, to.x) + link.off.x, to.y + knots[at + 1].seat.into.y * round + link.off.y).within(round)
    }

    /** How far a piece goes out beside what it goes around. */
    private fun round(at: Int, from: Offset, to: Offset): Float {
        val out = knots[at].seat.out.x
        val room = when {
            out > 0 -> size.width - max(from.x, to.x)
            out < 0 -> min(from.x, to.x)
            else -> Float.MAX_VALUE
        }
        return min((to - from).getDistance() * 0.7f, (room - 12) * 1.33f).coerceIn(16f, 190f)
    }

    /** Around the one that's wider, too. */
    private fun around(at: Int, from: Offset, to: Offset, round: Float, straight: Float): Float {
        val out = knots[at].seat.out.x
        return when {
            out > 0 -> max(from.x, to.x) + round
            out < 0 -> min(from.x, to.x) - round
            else -> straight
        }
    }

    private fun Offset.within(round: Float) = Offset(min(max(x, 6 - round * 0.3f), max(size.width - 6 + round * 0.3f, 6f)), y)

    /** One of the points along a piece, `part` of the way, with the waves of whoever talks at its ends. */
    internal fun point(at: Int, part: Float, from: Offset, one: Offset, two: Offset, to: Offset): Offset {
        val rest = 1 - part
        val spot = from * (rest * rest * rest) + one * (3 * rest * rest * part) + two * (3 * rest * part * part) + to * (part * part * part)
        val a = knots[at]
        val b = knots[at + 1]
        if (a.loud < 0.02f && b.loud < 0.02f) return spot
        val way = (one - from) * (3 * rest * rest) + (two - one) * (6 * rest * part) + (to - two) * (3 * part * part)
        val far = (to - from).getDistance()
        return spot + Offset(-way.y, way.x) / max(way.getDistance(), 0.001f) * (wave(a, part, far) + wave(b, rest, far))
    }

    private fun wave(knot: Knot, part: Float, far: Float): Float {
        val along = part * far
        val fade = min(part * 7, 1f) * max(1 - part, 0f).pow(0.8f)
        val slow = sin(along * 0.085 - time * 23 + knot.seed) * 6
        val fast = sin(along * 0.16 - time * 37 + knot.seed * 2) * 3
        return knot.loud * fade * (slow + fast).toFloat() * (far / 150).coerceIn(0.25f, 1f)
    }

    /** Points along a piece. */
    internal fun points(at: Int, count: Int): List<Offset> {
        val from = from(at)
        val to = to(at)
        val one = bend(at, from, to)
        val two = bendBack(at, from, to)
        return (0..count).map { point(at, it / count.toFloat(), from, one, two, to) }
    }

    private companion object {
        const val START = "\u0001"
        const val END = "\u0002"
    }
}

private fun Offset.sum() = abs(x) + abs(y)
