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
    /** Whoever leaves shrinks away. Otherwise they're gone at once. */
    private val goodbye: Boolean = false,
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
            private set

        /** Who was here until a moment ago, or what they looked like, and how much of that is over, from 0 to 1. */
        var was: Tied? = null
            private set
        var turned = 1f
            private set

        var seat = seat
            private set
        var at = seat.at
            internal set
        internal var speed = Offset.Zero
        internal var force = Offset.Zero

        /** They come from somewhere else: until they're there, the line doesn't pull at anybody beside them. */
        internal var comes = false
            private set

        /** They've left, and shrink away. */
        internal var goes = false
            private set

        /** For that long the piece that runs without them from now on takes them along, if they were between two others. */
        internal var on: Link? = null
            private set

        /** How far along it they are, and how far beside it. */
        internal var along = 0f
            private set
        private val beside = Springs(2)

        /** They're there, as large as they should be, and stay. */
        internal val stays get() = end || !goes && grown >= 1

        /** How much of them is there, and not only hanging on dots. */
        internal val here: Float
            get() {
                val now = if (who.away) 0f else 1f
                val then = if ((was ?: who).away) 0f else 1f
                return then + (now - then) * turned
            }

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
            get() = (1 - (1 - grown.coerceIn(0f, 1f)).pow(3)) * (1 + loud * (0.006f + 0.024f * round))

        /** It's them from now on, or they look like that: [atOnce], or little by little. */
        internal fun turns(who: Tied, atOnce: Boolean) {
            if (who != this.who) {
                was = this.who.takeIf { !atOnce }
                turned = if (atOnce) 1f else 0f
                this.who = who
            }
            if (goes) comes = true
            goes = false
            on = null
        }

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

        /** That's where they go from now on, from where they are. */
        internal fun goesTo(at: Offset) {
            if ((at - seat.at).getDistance() > 0.5f) comes = true
            seat = seat.copy(at = at)
        }

        /** They come out of the line, there. */
        internal fun comesFrom(at: Offset) {
            this.at = at
            comes = true
        }

        /** They let go. */
        internal fun leaves() {
            goes = true
            held = null
            louder = 0f
        }

        /** And that piece takes them along, which runs like this now. */
        internal fun rides(link: Link, way: Course) {
            on = link
            along = way.nearest(at)
            val off = at - way.at(along)
            beside[0] = off.x
            beside[1] = off.y
        }

        /** It runs like that, `passed` seconds later. */
        internal fun goesWith(way: Course, passed: Float) {
            for (which in 0..1) beside.step(which, 0f, passed)
            at = way.at(along) + Offset(beside[0], beside[1])
        }

        /** They look as they should, at once. */
        internal fun settle() {
            for (which in 0 until ALL) looks[which] = goals[which]
            was = null
            turned = 1f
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
            var moves = was != null
            turned = min(turned + passed * 4.5f, 1f)
            if (turned == 1f) was = null
            grown = grown(grown, passed, goes)
            for (which in 0 until ALL) moves = looks.step(which, goals[which], passed) || moves
            return moves || grown < 1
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
    internal class Link(val first: Knot, val second: Knot) {
        /** How far its middle is from the straight way. */
        var off = Offset.Zero
        var speed = Offset.Zero

        /** How long it is without being pulled. */
        var rest = 0f
        var middle: Offset? = null

        /** It goes around, from one row to the next. */
        var turn = false

        /** How much of it is there, from 0 to 1: it grows towards who has just come at one of its ends, and goes with who leaves there. */
        var grown = min(first.grown, second.grown)

        /** As long as it isn't all there, it's seen from its end on, and not from where it begins. */
        private var back = first.grown < second.grown && !second.end

        /** From where to where it's to be seen. */
        val there get() = grown.coerceIn(0f, 1f).let { if (back) 1 - it..1f else 0f..it }

        /** That much of it was to be seen until now. */
        fun shows(seen: Seen) {
            grown = seen.until - seen.from
            back = seen.from > 0
        }

        /** It's only a part of this one for now: somebody at one of its ends, or at both, has left. */
        var on: Link? = null

        /**
         * How far it still is from how it should be: the angles at which it
         * leaves and comes, and the two points that it bends towards. So it
         * goes on from how it was seen when somebody comes, leaves, or gets
         * another seat.
         */
        val slips = Springs(ALL)
        fun slip(which: Int) = Offset(slips[which], slips[which + 1])

        /** Nothing of that is left that anybody could see. */
        val settled get() = (0 until ALL).all { abs(slips[it]) < 0.5f }

        fun shift(which: Int, by: Offset) {
            slips.shift(which, by.x)
            slips.shift(which + 1, by.y)
        }

        /** It's as it should be. */
        fun still() {
            speed = Offset.Zero
            for (which in 0 until ALL) slips[which] = 0f
        }

        /** `passed` seconds later. Whether it still changes. */
        fun goOn(passed: Float): Boolean {
            if (grown == 1f) back = first.goes
            grown = grown(grown, passed, goes = on == null && (first.goes || second.goes))
            var moves = grown < 1
            for (which in 0 until ALL) moves = slips.step(which, 0f, passed) || moves
            return moves
        }

        /** How far its middle hangs beside the straight way. */
        fun hang(from: Offset, to: Offset): Offset {
            val way = to - from
            val far = max(way.getDistance(), 1f)
            val sag = sqrt(max(0.375f * far * (rest - far), 0f))
            return if (turn) Offset(0f, min(sag * 0.2f, 10f)) else Offset(sag * 0.3f * abs(way.y) / far, sag * abs(way.x) / far)
        }

        companion object {
            const val LEAVES = 0
            const val COMES = 1
            const val ONE = 2
            const val TWO = 4
            const val ALL = 6
        }
    }

    /** How a piece was seen to run, and from where to where. */
    internal class Seen(val way: Course, val from: Float, val until: Float) {
        fun part(begin: Float, end: Float): Seen {
            fun there(at: Float) = ((at - begin) / (end - begin)).coerceIn(0f, 1f)
            return Seen(way.part(begin, end), there(from), there(until))
        }

        fun then(next: Seen) = Seen(way.then(next.way), 0f, 1f)
        fun back() = Seen(way.back(), 1 - until, 1 - from)
    }

    /** What was to be seen of the line before something changed, and how those ran that hung past somebody who had left. */
    private class Before(private val knots: List<Knot>, private val links: List<Seen>, val ropes: Map<Link, Course>) {
        operator fun contains(knot: Knot) = knot in knots

        /** From one to another, past everybody who was between them. */
        fun between(a: Knot, b: Knot): Seen? {
            val (one, other) = knots.indexOf(a) to knots.indexOf(b)
            if (one < 0 || other < 0 || one == other) return null
            val all = links.subList(min(one, other), max(one, other)).reduce(Seen::then)
            return if (one < other) all else all.back()
        }
    }

    var knots: List<Knot> = emptyList()
        private set
    internal var links: List<Link> = emptyList()
        private set

    /** Those that hang by themselves. Instead of the pieces beside somebody who has left it's what will be there without them. */
    private var ropes = emptyList<Link>()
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
        val before = seen().takeIf { !calm && !turned && come > 0 }
        val first = knots.all { it.end } && from.isEmpty()
        this.size = size
        this.calm = calm
        val known = knots.associateByTo(HashMap()) { it.who.id }
        fun edge(id: String, end: End) = (known[id] ?: Knot(Tied(id), Seat(end.at, 0f), end = true)).also {
            it.turns(Tied(id, end.hue), atOnce = true)
            it.belongs(Seat(end.at, 0f), 0f, 0f)
            it.at = end.at
        }
        // Who isn't there any more, by who's before them and stays.
        val stay = people.mapTo(HashSet()) { it.first.id }
        val left = HashMap<String?, MutableList<Knot>>()
        var last: String? = null
        if (goodbye && before != null) for (knot in knots) {
            if (knot.who.id in stay) last = knot.who.id else if (!knot.end) left.getOrPut(last, ::mutableListOf) += knot
        }
        last = null
        val all = mutableListOf<Knot>()
        start?.let { all += edge(START, it) }
        people.forEachIndexed { at, (who, seat) ->
            val round = seat.height == null
            val face = if (round) face(seat.width) else faceIn(PaneKind.SMALL, Size(seat.width, seat.high))
            val ring = if (round) thick else min(thick, 4f)
            val old = known[who.id]?.also {
                left.remove(last)?.forEach { knot -> all += knot.also(Knot::leaves) }
                last = who.id
            // Whoever is new has the place of somebody who has just left it.
            } ?: left[last]?.removeFirstOrNull()
            if (old != null) {
                old.turns(who, atOnce = before == null)
                if (before != null) old.goesTo(seat.at)
            }
            // One after the other, the first time.
            all += (old ?: Knot(who, seat, seed = at * 3.7f + 1, grown = if (first) -0.16f * at else 0f)).also {
                it.belongs(seat, face, ring)
                if (old == null) it.settle()
            }
        }
        left.remove(last)?.forEach { knot -> all += knot.also(Knot::leaves) }
        end?.let { all += edge(END, it) }
        tie(all, before)
        if (turned) lies = null
        if (calm || turned || first && there) {
            settle()
        } else if (from.isNotEmpty()) {
            this.from = from
            goOn()
        }
    }

    /** What's to be seen of all of it just now. */
    private fun seen() =
        Before(knots, links.map { Seen(course(it), it.there.start, it.there.endInclusive) }, ropes.filter { it !in links }.associateWith(::course))

    /** From each of them to the next. What was there of it [before] goes on from how it was seen. */
    private fun tie(all: List<Knot>, before: Before?) {
        val hung = ropes
        val old = hung + links
        fun between(a: Knot, b: Knot) = (old.firstOrNull { it.first === a && it.second === b } ?: Link(a, b)).also(::measure)
        knots = all
        links = all.zipWithNext(::between)
        ropes = links
        for (link in links) link.on = null
        if (before == null) return
        val seen = arrayOfNulls<Seen>(links.size)
        between({ it !in before }) { a, b ->
            val whole = before.between(all[a], all[b]) ?: return@between
            val count = (b - a).toFloat()
            for (at in a until b) seen[at] = if (count == 1f) whole else whole.part((at - a) / count, (at - a + 1) / count)
            // Whoever is new comes out of it.
            for (at in a + 1 until b) all[at].comesFrom(whole.way.at((at - a) / count))
        }
        for ((link, was) in links.zip(seen)) if (was != null) {
            if (link !in old) link.shows(was)
            begins(link, was.way, new = link !in hung)
        }
        between(Knot::goes) { a, b ->
            if (b - a == 1) return@between
            val ways = (a until b).map { seen[it]?.way ?: return@between }
            val rope = between(all[a], all[b])
            begins(rope, before.ropes[rope] ?: ways.reduce(Course::then), new = rope !in hung)
            ropes += rope
            val way = course(rope)
            for (at in a + 1 until b) if (all[at].on != rope) all[at].rides(rope, way)
            for (at in a until b) {
                links[at].on = rope
                begins(links[at], ways[at - a], new = false)
            }
        }
        ropes = ropes.filter { it.on == null }
    }

    /** Each one that isn't [inside] and the next such one, by where they are on the line. */
    private inline fun between(inside: (Knot) -> Boolean, both: (Int, Int) -> Unit) {
        var last = -1
        for (at in knots.indices) if (!inside(knots[at])) {
            if (last >= 0) both(last, at)
            last = at
        }
    }

    /** How long a piece is when nobody pulls at it. */
    private fun measure(link: Link) {
        val (out, into) = link.first.seat.out to link.second.seat.into
        link.turn = !link.first.end && !link.second.end && out.x * into.x + out.y * into.y > 0
        val far = max((to(link, home = true) - from(link, home = true)).getDistance(), 1f)
        // `hang`, the other way round.
        val most = 1 + deepest * deepest / (0.375f * far * far)
        link.rest = far * if (link.turn) 1.25f else min(slack, most)
    }

    /** That's how it has been [seen] until now: it goes on from there, also if it hangs by itself only from now on. */
    private fun begins(link: Link, seen: Course, new: Boolean) {
        course(link).let {
            link.slips.shift(Link.LEAVES, shortest(seen.leaves - it.leaves))
            link.slips.shift(Link.COMES, shortest(seen.comes - it.comes))
        }
        if (new) {
            val (from, to) = from(link) to to(link)
            link.middle = (from + to) / 2f
            link.off = link.hang(from, to)
        }
        course(link).let {
            link.shift(Link.ONE, seen.one - it.one)
            link.shift(Link.TWO, seen.two - it.two)
        }
    }

    private fun goOn() {
        for (knot in knots) if (!knot.goes) from[knot.who.id]?.let { knot.begins(it, it.place.center - (lies ?: Offset.Zero)) }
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
        if (from.isNotEmpty()) {
            goOn()
            return true
        }
        for (knot in knots) if (!knot.end) knot.at -= off
        for (rope in ropes) rope.middle = rope.middle?.minus(off)
        return true
    }

    /** Where everybody is on the page, and what they look like there. */
    fun spots(): Map<String, Spot> = knots.filter { !it.end && !it.goes }.associate { knot ->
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
        if (knots.any { it.goes }) tie(knots.filter { !it.goes }, null)
        for (knot in knots) {
            knot.at = knot.seat.at
            knot.speed = Offset.Zero
            knot.loud = 0f
            knot.grown = 1f
            knot.held = null
            knot.hasCome()
            knot.settle()
        }
        for (link in links) {
            link.still()
            link.grown = 1f
            link.off = link.hang(from(link), to(link))
            link.middle = null
        }
    }

    /** Where somebody is on it, also when somebody else has just got their place. */
    fun knot(id: String): Knot? = knots.firstOrNull { it.who.id == id } ?: knots.firstOrNull { it.was?.id == id }

    /** How much there's to see of them, if somebody else has just got their place, or they've got somebody's. */
    fun seen(id: String): Float {
        val knot = knot(id) ?: return 0f
        return if (knot.who.id != id) 1 - knot.turned else if ((knot.was?.id ?: id) != id) knot.turned else 1f
    }

    /** How loud somebody looks. */
    fun loud(knot: Knot) = if (calm) knot.louder else knot.loud

    fun setLoud(id: String, loud: Float) {
        knot(id)?.takeIf { it.who.id == id && !it.goes }?.louder = loud.coerceIn(0f, 1f)
    }

    /** Hold somebody there, or let go. */
    fun hold(id: String, at: Offset?) {
        knot(id)?.takeIf { it.who.id == id && !it.goes }?.held = at
    }

    /** Somebody is held. */
    val held get() = knots.any { it.held != null }

    /** Give the line a push where somebody is. */
    fun pluck(id: String, power: Float) {
        knot(id)?.let { it.speed += Offset(0f, power * 0.6f) }
        for (link in links) if (link.first.who.id == id || link.second.who.id == id) link.speed += Offset(0f, power)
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
        for (knot in knots) knot.force = Offset.Zero
        for (link in ropes) {
            val pull = pull(link) * 170f
            link.first.force += pull
            link.second.force -= pull
        }
        for (knot in knots) {
            if (knot.end) continue
            busy = knot.turn(step) || busy
            if (knot.on != null) continue
            val held = knot.held
            if (held != null) knot.hasCome()
            val to = held ?: (knot.seat.at + Offset(
                sway * sin(time * 0.55 + knot.seed).toFloat() * 3,
                sway * sin(time * 0.8 + knot.seed * 1.7).toFloat() * 4 - knot.loud * 3,
            ))
            // On the way from somewhere else they move as the pictures do.
            knot.force += if (knot.comes) (to - knot.at) * Springs.PULL - knot.speed * (2 * sqrt(Springs.PULL) * Springs.BRAKE)
            else (to - knot.at) * (if (held != null) 420f else 70f) - knot.speed * (if (held != null) 34f else 10f)
            knot.speed += knot.force * step
            knot.at += knot.speed * step
            if (knot.comes && (knot.at - to).sum() < 1 && knot.speed.sum() < 10) knot.hasCome()
            // It's there with the voice, and goes a little after it.
            knot.loud += (knot.louder - knot.loud) * min(step * (if (knot.louder > knot.loud) 40 else 9), 1f)
            busy = busy || held != null || knot.comes || knot.loud > 0.02f || (knot.at - to).sum() > 0.15f || knot.speed.sum() > 0.6f
        }
        for (link in links) if (link.on != null) busy = link.goOn(step) || busy
        for (link in ropes) {
            busy = link.goOn(step) || busy
            val from = from(link)
            val to = to(link)
            val wanted = link.hang(from, to)
            val middle = (from + to) / 2f
            // As long as there's nothing to see of it, it hangs as if they had always been there.
            if (come == 0f) {
                link.still()
                link.off = wanted
                link.middle = middle
                continue
            }
            // It's slow to follow when its ends move.
            link.middle?.let { link.off -= (middle - it).let { off -> Offset(off.x.coerceIn(-30f, 30f), off.y.coerceIn(-30f, 30f)) } * 0.5f }
            link.middle = middle
            link.speed += ((wanted - link.off) * (90 + pull(link).getDistance() * 9) - link.speed * 4.6f) * step
            link.off += link.speed * step
            busy = busy || link.speed.sum() > 1
        }
        for (knot in knots) knot.on?.let { knot.goesWith(course(it), step) }
        if (knots.any(::over)) tie(knots.filterNot(::over), seen())
        return busy
    }

    /** There's nothing left to see of somebody who has left, nor of them having been there. */
    private fun over(knot: Knot) = knot.goes && knot.grown <= 0 &&
        links.all { it.first !== knot && it.second !== knot || if (it.on != null) it.settled else it.grown <= 0 }

    /**
     * How much longer a piece is than it should be, and where to: it pulls at
     * both. That it's still tied to other sides of them doesn't count.
     */
    private fun pull(link: Link): Offset {
        val (a, b) = link.first to link.second
        if (a.comes || b.comes) return Offset.Zero
        val way = tip(b, angle(link, b, a, b.seat.into, home = false), home = false) - tip(a, angle(link, a, b, a.seat.out, home = false), home = false)
        val far = max(way.getDistance(), 1f)
        return way / far * max(far - link.rest, 0f)
    }

    /** The angle at which a piece leaves who it begins at; at `home`, where they belong. */
    internal fun leaves(link: Link, home: Boolean = false) =
        angle(link, link.first, link.second, link.first.seat.out, home) + if (home) 0f else link.slips[Link.LEAVES]

    /** And at which it comes to the next one. */
    internal fun comes(link: Link, home: Boolean = false) =
        angle(link, link.second, link.first, link.second.seat.into, home) + if (home) 0f else link.slips[Link.COMES]

    private fun angle(link: Link, knot: Knot, other: Knot, side: Offset, home: Boolean): Float {
        val round = if (!home) knot.round else if (knot.seat.height == null) 1f else 0f
        if (round == 0f || link.turn) return side.degrees
        // Of something round, the point that's nearest.
        val way = if (home) other.seat.at - knot.seat.at else other.at - knot.at
        return side.degrees + shortest(way.degrees - side.degrees) * round
    }

    /** Where a piece begins, at the edge of what it's tied to. */
    internal fun from(link: Link, home: Boolean = false) = tip(link.first, leaves(link, home), home)

    /** Where it ends. */
    internal fun to(link: Link, home: Boolean = false) = tip(link.second, comes(link, home), home)

    private fun tip(knot: Knot, angle: Float, home: Boolean): Offset {
        val middle = if (home) knot.seat.at else knot.at
        if (knot.end) return middle
        val (width, high) = if (home) knot.seat.width to knot.seat.high else knot.width * knot.scale to knot.height * knot.scale
        val round = if (!home) knot.round else if (knot.seat.height == null) 1f else 0f
        val way = towards(angle)
        val edge = Offset(way.x * width, way.y * high) / (2 * max(abs(way.x), abs(way.y)))
        return middle + edge + (way * (min(width, high) / 2) - edge) * round
    }

    /** How it runs just now. */
    internal fun course(link: Link): Course {
        link.on?.let { return course(link, it) }
        val from = from(link)
        val to = to(link)
        return Course(from, bend(link, from, to), bendBack(link, from, to), to, leaves(link), comes(link))
    }

    /** The same if it's only a part of another one: of that, what's between the edges of both. */
    private fun course(link: Link, all: Link): Course {
        val (a, b) = link.first to link.second
        val way = course(all)
        val begin = if (a.on == null) 0f else way.edge(a.at, min(a.width, a.height) / 2 * a.scale, a.along, 1f)
        val end = if (b.on == null) 1f else way.edge(b.at, min(b.width, b.height) / 2 * b.scale, b.along, 0f)
        val part = way.part(min(begin, end), max(begin, end))
        val leaves = (if (a.on == null) part.leaves else (part.from - a.at).degrees) + link.slips[Link.LEAVES]
        val comes = (if (b.on == null) part.comes else (part.to - b.at).degrees) + link.slips[Link.COMES]
        return Course(
            tip(a, leaves, home = false), part.one + link.slip(Link.ONE), part.two + link.slip(Link.TWO), tip(b, comes, home = false), leaves, comes,
        )
    }

    /** The first of the two points a piece bends towards. */
    private fun bend(link: Link, from: Offset, to: Offset): Offset = link.slip(Link.ONE) + if (link.turn) {
        val round = round(link, from, to)
        Offset(around(link, from, to, round, from.x) + link.off.x, from.y + link.first.seat.out.y * round + link.off.y).within(round)
    } else {
        from + (to - from) / 3f + link.off * (4 / 3f)
    }

    /** And the second. */
    private fun bendBack(link: Link, from: Offset, to: Offset): Offset = link.slip(Link.TWO) + if (link.turn) {
        val round = round(link, from, to)
        Offset(around(link, from, to, round, to.x) + link.off.x, to.y + link.second.seat.into.y * round + link.off.y).within(round)
    } else {
        from + (to - from) * (2 / 3f) + link.off * (4 / 3f)
    }

    /** How far a piece goes out beside what it goes around. */
    private fun round(link: Link, from: Offset, to: Offset): Float {
        val out = link.first.seat.out.x
        val room = when {
            out > 0 -> size.width - max(from.x, to.x)
            out < 0 -> min(from.x, to.x)
            else -> Float.MAX_VALUE
        }
        return min((to - from).getDistance() * 0.7f, (room - 12) * 1.33f).coerceIn(16f, 190f)
    }

    /** Around the one that's wider, too. */
    private fun around(link: Link, from: Offset, to: Offset, round: Float, straight: Float): Float {
        val out = link.first.seat.out.x
        return when {
            out > 0 -> max(from.x, to.x) + round
            out < 0 -> min(from.x, to.x) - round
            else -> straight
        }
    }

    private fun Offset.within(round: Float) = Offset(min(max(x, 6 - round * 0.3f), max(size.width - 6 + round * 0.3f, 6f)), y)

    /** One of the points along a piece that runs like that, `part` of the way, with the waves of whoever talks at its ends. */
    internal fun point(link: Link, course: Course, part: Float): Offset {
        val spot = course.at(part)
        val (a, b) = link.first to link.second
        if (a.loud < 0.02f && b.loud < 0.02f) return spot
        val way = course.way(part)
        val far = (course.to - course.from).getDistance()
        return spot + Offset(-way.y, way.x) / max(way.getDistance(), 0.001f) * (wave(a, part, far) + wave(b, 1 - part, far))
    }

    private fun wave(knot: Knot, part: Float, far: Float): Float {
        val along = part * far
        val fade = min(part * 7, 1f) * max(1 - part, 0f).pow(0.8f)
        val slow = sin(along * 0.085 - time * 23 + knot.seed) * 6
        val fast = sin(along * 0.16 - time * 37 + knot.seed * 2) * 3
        return knot.loud * fade * (slow + fast).toFloat() * (far / 150).coerceIn(0.25f, 1f)
    }

    /** Points along what there's to see of a piece. */
    internal fun points(at: Int, count: Int): List<Offset> {
        val (course, there) = course(links[at]) to links[at].there
        return (0..count).map { point(links[at], course, there.start + (there.endInclusive - there.start) * it / count) }
    }

    /** A piece as a part of another one, from there to there. */
    internal class Part(val all: Link, val begin: Float, val end: Float)

    /** What a piece is a part of while somebody at one of its ends has just come or leaves: of what runs without them. */
    internal fun part(link: Link): Part? {
        link.on?.let { return Part(it, if (link.first.on == null) 0f else link.first.along, if (link.second.on == null) 1f else link.second.along) }
        if (link.grown < 1 || link.first.stays && link.second.stays) return null
        val at = links.indexOf(link)
        val first = (at downTo 0).firstOrNull { links[it].first.stays } ?: return null
        val last = (at until links.size).firstOrNull { links[it].second.stays } ?: return null
        val many = (last - first + 1).toFloat()
        return Part(Link(links[first].first, links[last].second).also(::measure), (at - first) / many, (at - first + 1) / many)
    }

    private companion object {
        const val START = "\u0001"
        const val END = "\u0002"
    }
}

private fun Offset.sum() = abs(x) + abs(y)

/** How much is there of somebody, or of a piece of the line, `passed` seconds later. */
private fun grown(grown: Float, passed: Float, goes: Boolean) = if (goes) max(grown - passed * 4, 0f) else min(grown + passed * 3.4f, 1f)
