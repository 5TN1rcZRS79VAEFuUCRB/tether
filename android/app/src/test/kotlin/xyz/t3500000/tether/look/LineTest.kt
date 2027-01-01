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
}
