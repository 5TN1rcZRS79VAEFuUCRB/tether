package xyz.t3500000.tether.look

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import kotlin.math.abs
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** Everybody in a call on their line, and how they get there from where they were shown before. */
class LineTest {
    private val page = Size(400f, 600f)
    private val high = Line.Seat(Offset(200f, 150f), 90f).upright()
    private val low = Line.Seat(Offset(200f, 400f), 90f).upright()

    /** With a camera on. */
    private val filmed = Line.Seat(Offset(340f, 480f), 70f, 105f).upright()

    /** A picture over all of the display. */
    private val large = Spot(Rect(0f, 0f, 400f, 800f), face = 120f, ring = 0f, round = 0f, corner = 0f)

    /** Somebody's face at the top of it. */
    private val small = Spot(Rect(157f, 120f, 243f, 206f), face = 78f, ring = 3.5f, round = 1f, corner = 14f)

    private fun line(there: Boolean = true, calm: Boolean = false, from: Map<String, Spot> = emptyMap(), you: Line.Seat = low) =
        Line(5f, slack = 1.09f, room = 4f).apply { seats(you, calm, there, from) }

    private fun Line.seats(you: Line.Seat = low, calm: Boolean = false, there: Boolean = false, from: Map<String, Spot> = emptyMap()) =
        set(page, listOf(Line.Tied("bob") to high, Line.Tied("you") to you), calm = calm, there = there, from = from)

    /** Nobody sways by themselves. Whether anything still moves in the end. */
    private fun Line.run(seconds: Double, each: () -> Unit = {}): Boolean {
        var busy = true
        repeat((seconds * 60).toInt()) {
            busy = step(1 / 60f, sway = 0f)
            each()
        }
        return busy
    }

    private fun Line.of(id: String) = knot(id)!!

    private fun near(wanted: Offset, there: Offset, off: Float = 0.5f) =
        assertTrue("$there and not $wanted", abs(wanted.x - there.x) <= off && abs(wanted.y - there.y) <= off)

    @Test
    fun theFirstTimeEverybodyIsThereAtOnce() {
        val line = line()
        near(low.at, line.of("you").at, 0f)
        assertEquals(1f, line.come)
        assertEquals(1f, line.of("you").scale)
        assertEquals("the ring, and a little of the ground", 72f, line.of("you").face)
        assertEquals("round", 45f, line.of("you").corner)
        assertFalse(line.run(1.0))
    }

    /** Turning a camera on: a round picture becomes one with corners, and the other way round. */
    @Test
    fun aRingOpensAndCloses() {
        val line = line()
        line.seats(filmed)
        line.of("you").let {
            assertEquals("not at once", 90f, it.width)
            assertEquals(1f, it.round)
        }
        val seen = mutableListOf<Float>()
        line.run(0.25) { seen += line.of("you").round }
        assertTrue("$seen", seen.zipWithNext().all { (a, b) -> b <= a } && seen.any { it in 0.2f..0.8f })
        assertTrue(line.of("you").height in 90f..110f)
        assertFalse(line.run(4.0))
        line.of("you").let {
            assertEquals(filmed.width to 105f, it.width to it.height)
            assertEquals(0f, it.round)
            assertEquals(4f, it.ring)
            assertEquals(corner(105f), it.corner)
            near(filmed.at, it.at)
        }
        line.seats(low)
        line.run(4.0)
        assertEquals(45f, line.of("you").corner)
        assertEquals(72f, line.of("you").face)
    }

    /** They were among the pictures: that's where they begin. */
    @Test
    fun everybodyGoesOnFromWhereTheyWere() {
        val line = Line(5f, slack = 1.09f, room = 4f)
        line.lies(Offset(0f, 100f))
        line.seats(filmed, from = mapOf("bob" to small, "you" to large))
        near(Offset(200f, 300f), line.of("you").at, 0f)
        near(Offset(200f, 63f), line.of("bob").at, 0f)
        line.of("you").let {
            assertEquals(400f to 800f, it.width to it.height)
            assertEquals("corners as they were", 0f, it.corner)
            assertEquals("nobody grows out of nothing", 1f, it.scale)
        }
        assertEquals(43f, line.of("bob").corner)
        assertEquals(mapOf("bob" to small, "you" to large), line.spots())
        // It's nearly there after a third of a second, and doesn't go much too far.
        val ways = mutableListOf<Float>()
        line.run(0.35) { ways += line.of("you").width }
        assertTrue("$ways", ways.zipWithNext().all { (a, b) -> b < a } && ways.last() < 110)
        line.run(0.5) { ways += line.of("you").width }
        assertTrue("$ways", ways.min() > filmed.width - 12)
        assertFalse(line.run(4.0))
        near(filmed.at, line.of("you").at)
        near(high.at, line.of("bob").at)
        assertEquals(corner(105f), line.of("you").corner)
    }

    /** Where the line is on the page may only be known once it's laid out. Nobody has been drawn until then. */
    @Test
    fun theyGoOnFromThereAlsoWhenThePlaceIsKnownLater() {
        val line = Line(5f, slack = 1.09f, room = 4f)
        line.seats(filmed, from = mapOf("you" to large))
        assertTrue("it's to be drawn there", line.lies(Offset(0f, 100f)))
        near(Offset(200f, 300f), line.of("you").at, 0f)
        // Before anything has moved that's still so, and after that they stay on their way.
        line.lies(Offset(0f, 148f))
        near(Offset(200f, 252f), line.of("you").at, 0f)
        line.run(0.1)
        val there = line.of("you").at
        assertFalse("nothing is different", line.lies(Offset(0f, 148f)))
        near(there, line.of("you").at, 0f)
    }

    /** A note above the line makes it move down, but nobody on it jumps. */
    @Test
    fun nobodyJumpsWhenTheLineItselfMoves() {
        val line = line()
        line.lies(Offset(0f, 100f))
        val before = line.spots().getValue("you").place.center
        assertTrue(line.lies(Offset(0f, 148f)))
        near(before, line.spots().getValue("you").place.center, 0f)
        line.run(4.0)
        near(before + Offset(0f, 48f), line.spots().getValue("you").place.center)
        // With movement switched off they are where they belong.
        val calm = line(calm = true)
        calm.lies(Offset(0f, 100f))
        assertFalse(calm.lies(Offset(0f, 148f)))
        near(low.at, calm.of("you").at, 0f)
    }

    /** The line and the names come once everybody is nearly there, and the line doesn't pull at them before. */
    @Test
    fun theLineWaitsForThem() {
        val line = line(from = mapOf("bob" to small, "you" to large), you = filmed, there = false)
        assertEquals(0f, line.come)
        line.run(0.15)
        assertEquals(0f, line.come)
        line.run(0.15)
        assertTrue("${line.come}", line.come in 0.3f..0.8f)
        line.run(0.3)
        assertEquals(1f, line.come)

        // Whoever is there already isn't pulled along by somebody who comes from far away.
        val far = Line(5f, slack = 1.09f, room = 4f)
        far.seats(from = mapOf("bob" to small.copy(place = Rect(Offset(155f, 105f), Size(90f, 90f))), "you" to large.copy(place = Rect(0f, 2000f, 400f, 2800f))))
        var most = 0f
        far.run(0.3) { most = maxOf(most, (far.of("bob").at - high.at).getDistance()) }
        assertTrue("$most", most < 1)
        // Later it does, when somebody is pulled at.
        far.run(4.0)
        far.hold("you", Offset(200f, 560f))
        far.run(0.5)
        assertTrue("${far.of("bob").at}", far.of("bob").at.y > high.at.y + 10)
    }

    /** Whoever wasn't shown before grows out of nothing, as ever. */
    @Test
    fun somebodyNewGrows() {
        val line = line(from = mapOf("you" to large), you = filmed, there = false)
        assertEquals(0f, line.of("bob").scale)
        near(high.at, line.of("bob").at, 0f)
        line.run(0.5)
        assertEquals(1f, line.of("bob").scale)
        // And who's on the line already doesn't begin anew.
        line.seats(filmed, from = emptyMap())
        assertEquals(1f, line.of("bob").scale)
    }

    @Test
    fun withMovementSwitchedOffTheyAreThereAtOnce() {
        val line = line(calm = true, from = mapOf("bob" to small, "you" to large), you = filmed)
        near(filmed.at, line.of("you").at, 0f)
        assertEquals(70f, line.of("you").width)
        assertEquals(1f, line.come)
        assertFalse(line.run(0.1))
    }

    /** Android turns all of the display then, and the line is elsewhere on it. */
    @Test
    fun withAPhoneThatHasBeenTurnedTheyAreThereAtOnce() {
        val line = line()
        line.lies(Offset(0f, 100f))
        line.seats(filmed)
        line.run(0.05)
        line.set(Size(800f, 300f), listOf(Line.Tied("bob") to high, Line.Tied("you") to low), turned = true)
        assertFalse(line.lies(Offset(60f, 20f)))
        near(low.at, line.of("you").at, 0f)
        assertEquals(90f, line.of("you").width)
        assertEquals(1f, line.come)
        // From then on they stay where they're seen, as ever.
        assertTrue(line.lies(Offset(60f, 40f)))
        near(low.at - Offset(0f, 20f), line.of("you").at, 0f)
    }

    /** A picture that took long to draw doesn't throw anybody further than they belong. */
    @Test
    fun aSlowPictureIsNoJump() {
        val line = line(from = mapOf("you" to large), you = filmed, there = false)
        line.step(0.4f, sway = 0f)
        assertTrue("${line.of("you").width}", line.of("you").width > 300)
    }

    @Test
    fun whoeverIsGoneIsForgotten() {
        val line = line()
        line.clear()
        assertTrue(line.knots.isEmpty() && line.spots().isEmpty())
        // The next time they come from where they were shown in between.
        line.seats(filmed, from = mapOf("bob" to small, "you" to large))
        assertEquals(400f, line.of("you").width)
    }

    // Somebody comes, leaves, or gets another seat.

    private val room = Size(360f, 560f)

    private fun Line.everybody(vararg ids: String, size: Size = room, mine: Float? = null) =
        set(size, ids.toList().map { Line.Tied(it, away = it == "group") }.zip(Seats.inCall(ids.size, mine, size)))

    private fun inCall(vararg ids: String, mine: Float? = null) = Line(5f, slack = 1.09f, room = 4f, goodbye = true).apply {
        everybody(*ids, mine = mine)
        settle()
    }

    /** All there's to see of the line, from the first one to the last, in small steps. */
    private fun Line.rope() = links.indices.filter { links[it].grown > 0.1f }.flatMap { points(it, 200) }

    /** How far the one that's further from the other is from it. */
    private fun apart(one: List<Offset>, other: List<Offset>): Float {
        fun far(from: List<Offset>, to: List<Offset>) = from.maxOf { a -> to.minOf { (a - it).getDistance() } }
        return maxOf(far(one, other), far(other, one))
    }

    /** What's seen of everybody, by their id. */
    private fun Line.faces() = knots.associate { it.who.id to Triple(it.at, it.width * it.scale, it.height * it.scale) }

    /** Everybody who has been on a line of up to seven, one of them at a time, with your camera on and without. */
    private fun each(what: (all: List<String>, who: String, mine: Float?) -> Unit) {
        for (count in 3..7) for (mine in listOf(null, 16 / 9f)) {
            val all = (1 until count).map { "$it" } + "you"
            for (who in all - "you") what(all, who, mine)
        }
    }

    @Test
    fun nothingJumpsWhenSomebodyLeaves() = each { all, who, mine ->
        // All but two of them came later, out of the line.
        val line = inCall(all.first(), "you", mine = mine)
        line.everybody(*all.toTypedArray(), mine = mine)
        line.run(8.0)
        val (rope, faces) = line.rope() to line.faces()
        line.everybody(*(all - who).toTypedArray(), mine = mine)
        assertTrue("$who of $all: ${apart(rope, line.rope())}", apart(rope, line.rope()) < 1)
        assertEquals("$who of $all", faces, line.faces())
        // Later neither, when they aren't on it any more: then it goes no further than just before or after.
        val steps = mutableListOf<Float>()
        var last = line.rope()
        var dropped = 0
        line.run(0.6) {
            if (line.knot(who) != null) dropped = steps.size + 1
            val now = line.rope()
            steps += apart(last, now)
            last = now
        }
        assertEquals(all.size - 1, line.knots.size)
        assertTrue("$who of $all: $dropped of $steps", steps[dropped] < maxOf(steps[dropped - 1], steps[dropped + 1]) + 1)
        assertFalse("$who of $all", line.run(8.0))
        val alone = inCall(*(all - who).toTypedArray(), mine = mine)
        assertTrue("$who of $all: ${apart(alone.rope(), line.rope())}", apart(alone.rope(), line.rope()) < 1)
    }

    /** They glide to where the line will run without them, not past it, and it pulls at nobody who stays where they are. */
    @Test
    fun whoeverLeavesGlidesAway() = each { all, who, mine ->
        val line = inCall(*all.toTypedArray(), mine = mine)
        line.run(8.0)
        line.everybody(*(all - who).toTypedArray(), mine = mine)
        val (from, stay) = line.of(who).at to line.knots.filter { !it.goes && (it.at - it.seat.at).getDistance() < 1 }
        var (at, speed) = from to 0f
        var far = 0f
        var before = line.angles()
        line.run(0.6) {
            line.knot(who)?.let {
                val now = (it.at - at).getDistance()
                assertTrue("$who of $all jumps: $speed, and then $now", now < speed + 10)
                at = it.at
                speed = now
                far = maxOf(far, (at - from).getDistance())
            }
            for (knot in stay) near(knot.seat.at, knot.at)
            before = line.angles().also { it.turnsSlowly(before, 25) }
        }
        assertTrue("$who of $all: $far", far < (at - from).getDistance() + 1)
    }

    /** Each goes to where the line will be nearest to them. */
    @Test
    fun twoWhoLeaveAtOnceDoNotRunIntoEachOther() {
        val line = inCall("a", "b", "c", "d", "you", mine = 16 / 9f)
        line.everybody("a", "d", "you", mine = 16 / 9f)
        val (b, c) = line.of("b") to line.of("c")
        line.run(0.2) {
            assertTrue("${b.at} and ${c.at}", (b.at - c.at).getDistance() > b.width * b.scale * 0.8f)
        }
    }

    /** As long as there's something to see of them, the line stays tied to the sides of them it runs to. */
    @Test
    fun theLineDoesNotRunThroughWhoeverLeaves() {
        val line = inCall("a", "b", "c", "you")
        line.everybody("a", "b", "you")
        val leaves = line.of("c")
        line.run(0.2) {
            for (link in line.links) if (link.first == leaves || link.second == leaves) {
                val course = line.course(link)
                val nearest = (0..20).minOf { (course.at(it / 20f) - leaves.at).getDistance() }
                assertTrue("$nearest of ${leaves.width * leaves.scale / 2}", nearest > leaves.width * leaves.scale / 2 - 1)
            }
        }
    }

    /** Who's there is said again whenever anything changes. That's nothing to whoever is on their way out. */
    @Test
    fun whoeverLeavesGoesOnWhateverElseChanges() {
        val (one, other) = List(2) {
            inCall("a", "b", "c", "you", mine = 16 / 9f).apply {
                everybody("a", "c", "you", mine = 16 / 9f)
                run(0.1)
            }
        }
        other.everybody("a", "c", "you", mine = 16 / 9f)
        one.run(0.05)
        other.run(0.05)
        near(one.of("b").at, other.of("b").at, 0.1f)
        assertTrue(apart(one.rope(), other.rope()) < 0.1f)
    }

    /** The first of them is gone while the other one still goes, and takes the line along. */
    @Test
    fun nothingJumpsWhenOneOfTwoWhoLeaveIsGone() {
        val line = inCall("a", "b", "c", "you")
        line.everybody("a", "c", "you")
        line.run(0.12)
        line.everybody("a", "you")
        val steps = mutableListOf<Float>()
        val counts = mutableListOf<Int>()
        var last = line.rope()
        line.run(0.8) {
            val now = line.rope()
            steps += apart(last, now)
            counts += line.knots.size
            last = now
        }
        assertEquals(listOf(4, 3, 2), counts.distinct())
        // No further in any step than in those beside it.
        for ((before, now, after) in steps.windowed(3)) assertTrue("$now of $steps, $counts", now < maxOf(before, after) + 1)
    }

    /** You hold somebody far above the others, and the rows change. */
    @Test
    fun theLineIsNotWoundRoundAnybody() {
        val line = inCall("a", "b", "c", "d", "you")
        line.hold("d", Offset(300f, 30f))
        line.run(1.0)
        line.everybody("b", "c", "d", "you")
        var before = line.angles()
        line.run(0.5) { before = line.angles().also { it.turnsSlowly(before, 20) } }
    }

    /** Where the pieces between two of them are tied, to one and to the other. */
    private fun Line.angles() = links.associateBy({ it.first to it.second }) { listOf(leaves(it), comes(it)) }

    private fun Map<Pair<Line.Knot, Line.Knot>, List<Float>>.turnsSlowly(before: Map<Pair<Line.Knot, Line.Knot>, List<Float>>, most: Int) {
        for ((ends, turned) in this) before[ends]?.zip(turned) { a, b -> assertTrue("$a and then $b", abs(a - b) < most) }
    }

    /** Whoever is back before they were gone goes to their seat as fast as anybody who comes from somewhere else. */
    @Test
    fun whoeverIsBackInAMomentIsSoonWhereTheyBelong() {
        val line = inCall("a", "b", "you")
        line.everybody("a", "you")
        line.run(0.15)
        val off = (line.of("b").at - line.of("b").seat.at).getDistance()
        line.everybody("a", "b", "you")
        line.run(0.35)
        assertTrue("$off", off > 50)
        near(line.of("b").seat.at, line.of("b").at, 3f)
    }

    @Test
    fun nothingJumpsWhenSomebodyComes() = each { all, who, mine ->
        val line = inCall(*(all - who).toTypedArray(), mine = mine)
        val (rope, faces) = line.rope() to line.faces()
        line.everybody(*all.toTypedArray(), mine = mine)
        // In front of the first one there's no line yet.
        if (who != all.first()) assertTrue("$who of $all: ${apart(rope, line.rope())}", apart(rope, line.rope()) < 1)
        assertEquals("$who of $all", faces, line.faces() - who)
        assertEquals("they're still to grow", 0f, line.of(who).scale)
        if (who != all.first()) assertTrue("out of the line", rope.minOf { (it - line.of(who).at).getDistance() } < 1)
        // There it grows out of who was the first until now.
        if (who == all.first()) {
            line.run(0.1)
            assertTrue("$who of $all: ${line.links[0].there}", line.links[0].there.let { it.start in 0.5f..0.8f && it.endInclusive == 1f })
        }
        line.run(0.35)
        assertEquals(1f, line.of(who).scale)
        assertFalse("$who of $all", line.run(8.0))
        val alone = inCall(*all.toTypedArray(), mine = mine)
        assertTrue("$who of $all: ${apart(alone.rope(), line.rope())}", apart(alone.rope(), line.rope()) < 1)
    }

    /** Also while everything still moves from the last time, and they come back at once. */
    @Test
    fun nothingJumpsWhenTheyComeAndLeaveQuickly() {
        val line = inCall("a", "b", "c", "you")
        val waits = listOf(0.05, 0.12, 0.02, 0.2, 0.07, 0.3, 0.1)
        val sets = listOf("a c you", "a b c you", "a you", "a b you", "b c you", "a b c you", "you", "a you", "c you")
        sets.forEachIndexed { at, people ->
            val (rope, faces) = line.rope() to line.faces()
            line.everybody(*people.split(" ").toTypedArray())
            assertTrue("$people: ${apart(rope, line.rope())}", apart(rope, line.rope()) < 1)
            assertEquals(people, faces, line.faces().filter { (who, _) -> who in faces })
            var then = line.knots.associate { it to (it.at to 0f) }
            line.run(waits[at % waits.size]) {
                then = line.knots.associateWith { knot ->
                    val (last, speed) = then.getValue(knot)
                    val now = (knot.at - last).getDistance()
                    if (knot.goes) assertTrue("$people: ${knot.who.id} jumps: $speed, and then $now", now < speed + 15)
                    knot.at to now
                }
            }
        }
        assertFalse(line.run(8.0))
        assertEquals(listOf("c", "you"), line.knots.map { it.who.id })
        assertTrue(apart(inCall("c", "you").rope(), line.rope()) < 1)
    }

    /** The line doesn't pull everybody together when there are fewer of them: they go to their seats like anybody who's moved. */
    @Test
    fun nobodyIsThrownAbout() {
        val line = inCall("a", "b", "you")
        line.everybody("a", "you")
        val (from, to) = line.of("a").at to line.of("a").seat.at
        var most = 0f
        line.run(1.5) { most = maxOf(most, (line.of("a").at - from).getDistance()) }
        assertTrue("$most", most < (to - from).getDistance() * 1.1f)
    }

    /** The first one who answers in a group takes the place of its picture, and nothing of the line moves. */
    @Test
    fun whoeverAnswersTakesThePlaceOfTheGroup() {
        val line = inCall("group", "you")
        val (rope, place) = line.rope() to line.of("group").at
        line.everybody("bob", "you")
        assertEquals(rope, line.rope())
        assertEquals(listOf("bob", "you"), line.knots.map { it.who.id })
        near(place, line.of("bob").at, 0f)
        assertEquals(1f, line.of("bob").scale)
        // Until they've taken it, both are there.
        assertEquals(line.of("bob"), line.of("group"))
        assertEquals(0f to 1f, line.seen("bob") to line.seen("group"))
        assertEquals("still on dots", 0f, line.of("bob").here)
        line.run(0.1)
        assertTrue("${line.seen("bob")}", line.seen("bob") in 0.3f..0.6f)
        line.run(0.2)
        assertEquals(1f to 0f, line.seen("bob") to line.seen("group"))
        assertEquals(1f, line.of("bob").here)
        // And the other way round, when nobody else is left.
        line.everybody("group", "you")
        assertEquals(listOf("group", "you"), line.knots.map { it.who.id })
        line.run(0.3)
        assertEquals(0f, line.of("group").here)
    }

    /** Somebody who leaves can't be held, heard or plucked at any more, and isn't shown elsewhere. */
    @Test
    fun whoeverLeavesIsLeftInPeace() {
        val line = inCall("a", "b", "you")
        line.hold("b", Offset(200f, 400f))
        line.setLoud("b", 1f)
        line.run(0.1)
        line.everybody("a", "you")
        line.hold("b", Offset(10f, 10f))
        line.setLoud("b", 1f)
        assertFalse(line.held)
        assertEquals(0f, line.of("b").louder)
        assertEquals(setOf("a", "you"), line.spots().keys)
        line.run(0.3)
        assertEquals(0f, line.of("b").scale)
        // The rope has hung itself straight, too.
        line.run(0.7)
        assertEquals(null, line.knot("b"))
    }

    /** With movement switched off and on a phone that has been turned they're gone at once; also over the chats, where nobody would be shown. */
    @Test
    fun whoeverLeavesIsGoneAtOnceWhereNothingMoves() {
        fun left(change: Line.(List<Pair<Line.Tied, Line.Seat>>) -> Unit, goodbye: Boolean = true): List<String> {
            val line = Line(5f, slack = 1.09f, goodbye = goodbye)
            line.everybody("a", "b", "you")
            line.settle()
            line.change(listOf("a", "you").map { Line.Tied(it) }.zip(Seats.inCall(2, null, room)))
            return line.knots.map { it.who.id }
        }
        assertEquals(listOf("a", "b", "you"), left({ set(room, it) }))
        assertEquals(listOf("a", "you"), left({ set(room, it, calm = true) }))
        assertEquals(listOf("a", "you"), left({ set(Size(560f, 360f), it, turned = true) }))
        assertEquals(listOf("a", "you"), left({ set(room, it) }, goodbye = false))
        assertEquals(listOf("a", "you"), left({ set(room, it); settle() }))
    }

    /** When only all of it is elsewhere on the page from now on, the rope isn't thrown about: it goes along with everybody on it. */
    @Test
    fun theRopeGoesAlongWithAllOfIt() {
        val line = inCall("a", "b", "you")
        line.lies(Offset(0f, 100f))
        line.run(8.0)
        val rope = line.rope()
        line.lies(Offset(0f, 60f))
        line.step(1 / 60f, sway = 0f)
        val off = apart(rope.map { it + Offset(0f, 40f) }, line.rope())
        assertTrue("$off", off < 2)
    }

    /** Over the chats the line runs on past both ends, and nobody of the others jumps when the one who wrote last goes to the front. */
    @Test
    fun theLineOverTheChatsGoesOnToo() {
        val line = Line(3.2f, slack = 1.2f, deepest = 18f)
        fun order(vararg ids: String) {
            val seats = Seats.besideEachOther(ids.size)
            val (start, end) = Line.End(Offset(-12f, seats.first().at.y), null) to Line.End(Offset(500f, seats.last().at.y), null)
            line.set(Size(490f, 94f), ids.map { Line.Tied(it) }.zip(seats), start, end)
        }
        order("a", "b", "c", "d")
        line.settle()
        for (now in listOf("c a b d", "c a d", "c e a d", "d c e a")) {
            val rope = line.rope()
            order(*now.split(" ").toTypedArray())
            val off = line.rope().maxOf { a -> rope.minOf { (a - it).getDistance() } }
            // No further than from the middle of a face to its edge: it runs on over whoever isn't between two of them any more.
            assertTrue("$now: $off", off < 37)
            line.run(0.2)
        }
        assertFalse(line.run(8.0))
    }

    /** Two of them change places over the chats: what runs between them stays where it was, whoever it begins at now. */
    @Test
    fun theRopeBetweenTwoWhoChangePlacesStays() {
        val line = Line(3.2f, slack = 1.2f, deepest = 18f)
        fun order(vararg ids: String) = line.set(Size(490f, 94f), ids.map { Line.Tied(it) }.zip(Seats.besideEachOther(ids.size)))
        order("a", "b", "c")
        line.settle()
        val rope = line.points(0, 50)
        order("b", "a", "c")
        for ((was, now) in rope.zip(line.points(0, 50).reversed())) near(was, now)
    }
}
