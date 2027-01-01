package xyz.t3500000.tether.look

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import kotlin.math.abs
import kotlin.math.roundToInt
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import xyz.t3500000.tether.core.CallKnot
import xyz.t3500000.tether.core.CallPane
import xyz.t3500000.tether.core.CallPanes
import xyz.t3500000.tether.core.CallPiece
import xyz.t3500000.tether.core.PaneKind

/** Where everybody's picture is in a video call, how they get there, and the line between them. */
class StageTest {
    private val display = Size(400f, 800f)
    private val hues = listOf("bob", "robin", "sam", "you").withIndex().associate { (at, id) -> id to hueAt(at * 90) }

    private fun who(vararg ids: String) = ids.map { it to hues.getValue(it) }

    /** Where a piece is on somebody's right side, it has nearly reached the second of their colours. */
    private val right = spot(Offset(1f, 0f))
    private val left = spot(Offset(-1f, 0f))
    private val Stage.Wire.ends get() = colours.first() to colours.last()
    private fun ends(one: String, leaves: Float, other: String, comes: Float) =
        hues.getValue(one).at(leaves) to hues.getValue(other).at(comes)

    private fun pane(kind: PaneKind, x: Int, y: Int, width: Int, height: Int) =
        CallPane(kind, x.toDouble(), y.toDouble(), width.toDouble(), height.toDouble())

    private fun places(
        vararg people: CallPane, pieces: List<CallPiece> = emptyList(), knots: List<CallKnot> = emptyList(), strung: List<UInt> = emptyList(),
        beyond: UInt? = null,
    ) = CallPanes(people.toList(), null, pieces, knots, strung, beyond)

    private val corner = pane(PaneKind.SMALL, 300, 660, 86, 129)

    /** One other, and you in the corner. */
    private val two = places(pane(PaneKind.WHOLE, 0, 0, 400, 800), corner, strung = listOf(1u), beyond = 0u)

    /** One above the other, and you in the corner. */
    private val three = places(
        pane(PaneKind.FILLING, 0, 0, 400, 396), pane(PaneKind.FILLING, 0, 404, 400, 396), corner,
        pieces = listOf(CallPiece(0.0, 400.0, 400.0, 400.0, listOf(0u, 1u), null)), strung = listOf(2u),
    )

    /** The first one large, and everybody else on the line. */
    private val large = places(
        pane(PaneKind.WHOLE, 0, 0, 400, 800), pane(PaneKind.SMALL, 200, 690, 58, 87), corner, strung = listOf(1u, 2u), beyond = 0u,
    )

    private fun stage(places: CallPanes, vararg ids: String, still: Boolean = false) = Stage(::straight).apply { set(display, who(*ids), places, still) }

    private fun Stage.run(seconds: Double): Boolean {
        var busy = true
        repeat((seconds * 60).toInt()) { busy = step(1 / 60f) }
        return busy
    }

    private fun Stage.at(id: String) = pane(id)!!.place

    private fun assertAt(wanted: Rect, there: Rect) {
        val far = listOf(wanted.left - there.left, wanted.top - there.top, wanted.width - there.width, wanted.height - there.height)
        assertTrue("$there and not $wanted", far.all { abs(it) < 0.1f })
    }

    /** How far the piece goes away from its straight way at most. */
    private fun Stage.Wire.swing() = (0..60).maxOf { step ->
        val part = step / 60f
        (point(part) - (from + (to - from) * part + sag * (4 * part * (1 - part)))).getDistance()
    }

    @Test
    fun everythingIsThereWhenItBegins() {
        val stage = stage(three, "bob", "robin", "you")
        assertAt(Rect(0f, 404f, 400f, 800f), stage.at("robin"))
        assertAt(Rect(300f, 660f, 386f, 789f), stage.at("you"))
        assertTrue(stage.panes.all { it.there == 1f })
        assertEquals(1f, stage.come)
        assertFalse("there's nothing left to do", stage.run(0.1))
    }

    @Test
    fun whoeverComesIsWhereTheyBelongAndTheOthersMakeRoom() {
        val stage = stage(two, "bob", "you")
        stage.set(display, who("bob", "robin", "you"), three, false)
        assertAt(Rect(0f, 404f, 400f, 800f), stage.at("robin"))
        assertEquals(0f, stage.pane("robin")!!.there)
        assertAt(Rect(0f, 0f, 400f, 800f), stage.at("bob"))
        assertEquals(1f, stage.pane("bob")!!.there)
        assertTrue("they still cover who comes", stage.pane("bob")!!.shrinks)
        assertFalse(stage.pane("robin")!!.shrinks)

        assertTrue(stage.run(0.1))
        assertTrue("${stage.pane("robin")!!.there}", stage.pane("robin")!!.there in 0.3f..0.5f)
        assertTrue("${stage.at("bob")}", stage.at("bob").height in 420f..780f)
        assertFalse("it never stops", stage.run(2.0))
        assertAt(Rect(0f, 0f, 400f, 396f), stage.at("bob"))
        assertFalse(stage.pane("bob")!!.shrinks)
        assertEquals(1f, stage.pane("robin")!!.there)
    }

    /** The others spread out meanwhile, over where they were. */
    @Test
    fun whoeverLeavesFadesWhereTheyWere() {
        val stage = stage(three, "bob", "robin", "you")
        stage.setLoud("robin", 1f)
        stage.run(0.2)
        stage.set(display, who("bob", "you"), two, false)
        assertEquals(listOf("bob", "you"), stage.panes.map { it.id })
        assertEquals(setOf("bob", "you"), stage.spots().keys)
        val robin = stage.pane("robin")!!
        assertEquals(1f, robin.there)
        stage.run(0.1)
        assertTrue("${robin.there}", robin.there in 0.3f..0.7f)
        assertTrue("they aren't heard any more: ${robin.loud}", robin.loud < 0.5f)
        assertAt(Rect(0f, 404f, 400f, 800f), stage.at("robin"))
        assertTrue("${stage.at("bob")}", stage.at("bob").height in 420f..780f)
        stage.run(0.15)
        assertNull("they're gone", stage.pane("robin"))
        assertFalse("it never stops", stage.run(2.0))
        assertAt(Rect(0f, 0f, 400f, 800f), stage.at("bob"))
    }

    private fun Stage.depths(vararg ids: String) = ids.map { depth(pane(it)!!) }

    /** You filled the display until somebody answers. Whichever of you is smaller is in front: both are to be seen all the time. */
    @Test
    fun whoeverComesOutOverYouIsSeenFromTheStart() {
        val stage = stage(places(pane(PaneKind.WHOLE, 0, 0, 400, 800), beyond = 0u), "you")
        val called = Spot(Rect(150f, 110f, 249f, 209f), 86f, 3.5f, 1f, 49.5f)
        stage.set(display, who("bob", "you"), two, false, mapOf("bob" to called))
        val front = (0..120).map {
            val (bob, you) = stage.depths("bob", "you")
            val theirs = bob > you
            assertEquals(stage.at("bob").run { width * height } < stage.at("you").run { width * height }, theirs)
            stage.step(1 / 60f)
            theirs
        }
        assertEquals("they change places once", front.sortedDescending(), front)
        assertEquals(listOf(true, false), front.distinct())
    }

    /** Small ones aren't covered by somebody who's only getting there. */
    @Test
    fun aSmallOneStaysInFrontOfWhoGetsSmall() {
        val stage = stage(three, "bob", "robin", "you")
        stage.set(display, who("bob", "robin", "you"), large, false)
        repeat(60) {
            val depths = stage.depths("bob", "robin", "you")
            assertEquals(depths.distinct().sorted(), depths)
            stage.step(1 / 60f)
        }
        // Everybody is large again: who was small comes out over who had it all.
        stage.set(display, who("bob", "robin", "you"), three, false)
        val depths = stage.depths("bob", "robin", "you")
        assertEquals(depths.distinct().sorted(), depths)
        assertTrue("$depths", depths[0] < 0)
        stage.run(2.0)
        assertEquals(stage.depths("bob"), stage.depths("robin"))
    }

    /** Whoever leaves is behind the others like them: those spread out over them. A small one still lies on a large one. */
    @Test
    fun whoeverLeavesIsBehindTheOthers() {
        val halves = stage(three, "bob", "robin", "you")
        halves.set(display, who("robin", "you"), two, false)
        assertTrue(halves.depths("bob", "robin", "you").let { it.distinct().sorted() == it })
        // Somebody else has the display from now on, and nobody is small any more.
        val small = stage(large, "bob", "robin", "you")
        small.set(display, who("bob", "you"), two, false)
        assertTrue(small.depths("bob", "robin", "you").let { it.distinct().sorted() == it })
        // Or another small one gets their place.
        small.set(display, who("bob", "sam", "you"), large, false)
        assertTrue(small.depths("bob", "robin", "sam", "you").let { it.distinct().sorted() == it })
    }

    /** Somebody's camera goes off a moment before they do. */
    @Test
    fun whoeverWasAboutToGoSomewhereElseFadesWhereTheyAre() {
        val stage = stage(three, "bob", "robin", "you")
        val round = three.copy(people = listOf(three.people[0], pane(PaneKind.ROUND, 240, 700, 44, 44), corner))
        stage.set(display, who("bob", "robin", "you"), round, false)
        repeat(2) { stage.step(1 / 60f) }
        assertTrue("they're on their way: ${stage.at("robin")}", stage.at("robin").width in 300f..398f)
        stage.set(display, who("bob", "you"), two, false)
        val there = stage.at("robin")
        // Somebody else may come or go meanwhile.
        stage.set(display, who("bob", "you"), two, false)
        repeat(10) {
            stage.step(1 / 60f)
            // They don't stop dead.
            stage.pane("robin")?.let { assertTrue("${it.place} and not $there: ${it.round}", abs(it.width - there.width) < 40 && it.round < 0.3f) }
        }
    }

    @Test
    fun whoeverIsBackInAMomentGoesOnFromThere() {
        val stage = stage(three, "bob", "robin", "you")
        stage.set(display, who("bob", "you"), two, false)
        stage.run(0.1)
        val there = stage.pane("robin")!!.there
        // On the other side this time.
        stage.set(display, who("robin", "bob", "you"), three, false)
        assertEquals(there, stage.pane("robin")!!.there)
        assertAt(Rect(0f, 404f, 400f, 800f), stage.at("robin"))
        stage.step(1 / 60f)
        assertTrue(stage.pane("robin")!!.there > there)
        assertFalse("it never stops", stage.run(3.0))
        assertEquals(1f, stage.pane("robin")!!.there)
        assertAt(Rect(0f, 0f, 400f, 396f), stage.at("robin"))
        assertEquals("once", 3, stage.panes.size)
    }

    /** Also with a phone that has been turned: where they were is somewhere else now. */
    @Test
    fun whereNothingMovesWhoeverLeavesIsGoneAtOnce() {
        val still = stage(three, "bob", "robin", "you", still = true)
        still.set(display, who("bob", "you"), two, true)
        assertNull(still.pane("robin"))
        assertEquals(emptyList<Stage.Wire>(), still.between())
        val turned = stage(three, "bob", "robin", "you")
        turned.set(Size(800f, 400f), who("bob", "you"), places(pane(PaneKind.WHOLE, 0, 0, 800, 400), corner, strung = listOf(1u), beyond = 0u), false)
        assertNull(turned.pane("robin"))
        // And of somebody who's on their way out already, nothing is left either.
        val leaves = stage(three, "bob", "robin", "you")
        leaves.set(display, who("bob", "you"), two, false)
        leaves.clear()
        assertNull(leaves.pane("robin"))
        assertEquals(emptyList<Stage.Wire>(), leaves.between() + leaves.small())
    }

    /** What ran between two pictures isn't cut off when those go apart: it goes as the new one comes. */
    @Test
    fun theLineGoesWhereItIsntWantedAnyMore() {
        val stage = stage(three, "bob", "robin", "you")
        val lower = CallPiece(0.0, 500.0, 400.0, 500.0, listOf(0u, 1u), null)
        stage.set(display, who("bob", "robin", "you"), three.copy(pieces = listOf(lower)), false)
        fun there() = stage.between().associate { it.from.y to it.there }
        assertEquals(mapOf(400f to 1f, 500f to 0f), there())
        stage.step(1 / 60f)
        assertTrue("${there()}", there().getValue(400f) in 0.5f..0.95f)
        stage.run(0.2)
        assertEquals("the old one is gone", setOf(500f), there().keys)
        assertFalse("it never stops", stage.run(1.0))
        assertEquals(mapOf(500f to 1f), there())
        // Nobody is beside anybody any more.
        stage.set(display, who("bob", "you"), two, false)
        assertEquals(1f, stage.between().single().there)
        stage.run(0.2)
        assertEquals(emptyList<Stage.Wire>(), stage.between())
    }

    /** Between small ones nothing changes that's as it was. */
    @Test
    fun onlyWhoHasSomebodyElseBesideThemIsTiedAnew() {
        fun Stage.ties() = small().map { it.from.x.roundToInt() to it.there }
        val stage = stage(large, "bob", "robin", "you")
        assertEquals(listOf(258 to 1f, 386 to 1f), stage.ties())
        // Somebody comes, to the left of robin.
        val four = large.copy(people = listOf(large.people[0], pane(PaneKind.SMALL, 128, 690, 58, 87)) + large.people.drop(1), strung = listOf(1u, 2u, 3u))
        stage.set(display, who("bob", "sam", "robin", "you"), four, false)
        assertEquals(listOf(186 to 0f, 258 to 1f, 386 to 1f), stage.ties())
        assertFalse("it never stops", stage.run(2.0))
        assertEquals(listOf(186 to 1f, 258 to 1f, 386 to 1f), stage.ties())
        // Robin leaves from between the two.
        stage.set(display, who("bob", "sam", "you"), large, false)
        assertEquals("both of theirs go, one between the others comes", listOf(0f, 1f, 1f, 1f), stage.ties().map { it.second }.sorted())
        stage.run(0.1)
        val now = stage.small()
        assertEquals(4, now.size)
        assertEquals("only the one to the edge stays as it is", 1, now.count { it.there == 1f })
        assertFalse("it never stops", stage.run(2.0))
        assertEquals(listOf(258 to 1f, 386 to 1f), stage.ties())
    }

    /** Somebody is between two of them only for a moment: their line doesn't stay away. */
    @Test
    fun whoeverIsBesideThemAgainAtOnceIsTiedAgain() {
        val stage = stage(large, "bob", "robin", "you")
        val without = large.copy(people = listOf(large.people[0], pane(PaneKind.WHOLE, 0, 0, 400, 800), corner), strung = listOf(2u))
        stage.set(display, who("bob", "robin", "you"), without, false)
        stage.run(0.05)
        stage.set(display, who("bob", "robin", "you"), large, false)
        assertFalse("it never stops", stage.run(2.0))
        assertEquals(listOf(258 to 1f, 386 to 1f), stage.small().map { it.from.x.roundToInt() to it.there })
    }

    /** While you carry your picture across the display, nothing turns over. */
    @Test
    fun theLineLetsGoOfOneEdgeAndTakesTheOther() {
        val stage = stage(two, "bob", "you")
        stage.hold("you", Offset(300f, 300f))
        stage.run(1.0)
        assertEquals(403f, stage.small().single().to.x)
        var before = stage.small().associateBy { it.to.x }
        for (x in 300 downTo 20 step 4) {
            stage.hold("you", Offset(x.toFloat(), 300f))
            stage.step(1 / 60f)
            val now = stage.small().associateBy { it.to.x }
            for ((edge, rope) in now) {
                val last = before[edge]
                assertTrue("it's there at once: ${rope.there}", rope.there <= (last?.there ?: 0f) + 0.08f)
            }
            for ((edge, rope) in before) assertTrue("it's gone at once: ${rope.there}", (now[edge]?.there ?: 0f) >= rope.there - 0.15f)
            before = now
        }
        stage.run(1.0)
        assertEquals(-3f, stage.small().single().to.x)
        assertEquals(1f, stage.small().single().there)
    }

    /** When you belong somewhere else, the line's end at the edge goes there as you do. */
    @Test
    fun theLineGlidesAlongTheEdge() {
        val stage = stage(two, "bob", "you")
        val higher = two.copy(people = two.people.dropLast(1) + pane(PaneKind.SMALL, 300, 100, 86, 129))
        stage.set(display, who("bob", "you"), higher, false)
        var before = stage.small().single().to
        assertEquals(724.5f, before.y)
        repeat(60) {
            stage.step(1 / 60f)
            val rope = stage.small().single()
            assertTrue("$before and then ${rope.to}", abs(rope.to.y - before.y) < 60)
            assertEquals("it's level all the way", rope.from.y, rope.to.y, 1f)
            before = rope.to
        }
        assertFalse("it never stops", stage.run(1.0))
        assertEquals(164.5f, stage.small().single().to.y, 0.1f)
    }

    /** You carry yours past somebody else's: where the two are tied goes round both, and never over to the other side at once. */
    @Test
    fun wherePeopleAreTiedGoesRoundThem() {
        val stage = stage(large, "bob", "robin", "you")
        stage.hold("you", Offset(300f, 560f))
        stage.run(1.0)
        fun ends() = stage.small().first().let { listOf(it.from - stage.at("robin").center, it.to - stage.at("you").center) }
        var before = ends()
        assertTrue("$before", before[0].x > 0 && before[1].x < 0)
        for (x in 300 downTo 20 step 2) {
            stage.hold("you", Offset(x.toFloat(), 560f))
            stage.step(1 / 60f)
            val now = ends()
            for ((a, b) in before.zip(now)) assertTrue("$a and then $b", (a - b).getDistance() < 12)
            before = now
        }
        stage.run(1.0)
        assertTrue("${ends()}", ends()[0].x < 0 && ends()[1].x > 0)
    }

    /** A face with a ring is round, and a picture has corners. */
    @Test
    fun theLineIsTiedToTheirEdge() {
        val round = large.copy(people = listOf(large.people[0], pane(PaneKind.ROUND, 200, 700, 44, 44), corner))
        for ((places, far) in listOf<Pair<CallPanes, (Offset) -> Float>>(
            round to { it.getDistance() / 22 },
            large to { maxOf(abs(it.x) / 29, abs(it.y) / 43.5f) },
        )) {
            val stage = stage(places, "bob", "robin", "you")
            for (left in listOf(150f, 190f, 215f)) {
                stage.hold("you", Offset(left, 480f))
                stage.run(1.0)
                val off = stage.small().first().from - stage.at("robin").center
                assertTrue("it goes up from there, and to one side: $off", off.y < 0 && abs(off.x) > 1)
                assertEquals(1f, far(off), 0.01f)
            }
        }
    }

    /** They'd run right across them otherwise. */
    @Test
    fun theLineWaitsUntilThePicturesHaveMadeRoom() {
        val stage = stage(two, "bob", "you")
        stage.set(display, who("bob", "robin", "you"), three, false)
        assertEquals(0f, stage.come)
        stage.run(0.15)
        assertEquals(0f, stage.come)
        stage.run(0.1)
        assertTrue("${stage.come}", stage.come in 0.1f..0.9f)
        stage.run(0.3)
        assertEquals(1f, stage.come)
        // It stays when only something else is new.
        val left = pane(PaneKind.SMALL, 14, 660, 86, 129)
        stage.set(display, who("bob", "robin", "you"), three.copy(people = three.people.dropLast(1) + left), false)
        assertEquals(1f, stage.come)
        // At the same place, it's between others from now on, who aren't there yet.
        stage.set(display, who("robin", "bob", "you"), three, false)
        assertEquals(0f, stage.come)
    }

    /** Also when the pictures have hardly anywhere to go. */
    @Test
    fun itOnlyRestsOnceTheLineIsThere() {
        val stage = stage(three, "bob", "robin", "you")
        val lower = three.copy(pieces = listOf(CallPiece(0.0, 400.5, 400.0, 400.5, listOf(0u, 1u), null)))
        stage.set(display, who("bob", "robin", "you"), lower, false)
        var steps = 0
        while (stage.step(1 / 60f)) assertTrue("it never stops", steps++ < 100)
        assertEquals(1f, stage.come)
    }

    @Test
    fun aVoiceShakesWhatsBesideItInItsColour() {
        val stage = stage(three, "bob", "robin", "you")
        val calm = stage.between().single()
        assertFalse(calm.shakes)
        assertEquals(ends("bob", 0f, "robin", 1f), calm.ends)

        stage.setLoud("robin", 1f)
        assertTrue(stage.run(0.3))
        val wire = stage.between().single()
        assertTrue(wire.shakes)
        assertTrue("${wire.swing()}", wire.swing() in 3f..9f)
        for ((part, end) in listOf(0f to Offset(0f, 400f), 1f to Offset(400f, 400f))) {
            assertTrue("it's torn off at $part", (wire.point(part) - end).getDistance() < 0.1f)
        }
        assertEquals("all of it has the talker's colours", ends("robin", 0f, "robin", 1f), wire.ends)
        stage.step(1 / 60f)
        assertTrue("it stands still", (stage.between().single().point(0.5f) - wire.point(0.5f)).getDistance() > 0.2f)

        stage.setLoud("robin", 0f)
        assertFalse("it never stops", stage.run(1.0))
        assertFalse(stage.between().single().shakes)
        assertEquals(calm.ends, stage.between().single().ends)
    }

    /** With several of them, each piece belongs to those beside it. */
    @Test
    fun onlyWhatsBesideAVoiceShakes() {
        val halves = places(
            pane(PaneKind.FILLING, 0, 0, 400, 396), pane(PaneKind.FILLING, 0, 404, 196, 396), pane(PaneKind.FILLING, 204, 404, 196, 396),
            pieces = listOf(
                CallPiece(0.0, 400.0, 200.0, 400.0, listOf(0u, 1u), null), CallPiece(200.0, 400.0, 400.0, 400.0, listOf(0u, 2u), null),
                CallPiece(200.0, 400.0, 200.0, 800.0, listOf(1u, 2u), 2u),
            ),
            knots = listOf(CallKnot(200.0, 400.0, false, 0u)),
        )
        val stage = stage(halves, "bob", "robin", "you")
        stage.setLoud("robin", 0.8f)
        stage.run(0.3)
        assertEquals(listOf(true, false, true), stage.between().map { it.shakes })
        // It's in one person's colours where the core says whose it is.
        assertEquals(ends("you", 0f, "you", 1f), stage(halves, "bob", "robin", "you").between()[2].ends)
        val knot = stage.knots.single()
        assertEquals("bob", knot.by.id)
        assertEquals(Offset(200f, 400f), knot.at)
        assertFalse(knot.upright)
    }

    @Test
    fun theLineGoesFromYouToTheNearerEdge() {
        val stage = stage(two, "bob", "you")
        val edge = stage.small().single()
        assertEquals(Offset(386f, 724.5f), edge.from)
        assertEquals(Offset(403f, 724.5f), edge.to)
        // At its other end is whoever has the display.
        assertEquals(ends("you", right, "bob", left), edge.ends)

        stage.set(display, who("bob", "you"), two.copy(people = two.people.dropLast(1) + pane(PaneKind.SMALL, 14, 660, 86, 129)), false)
        stage.run(3.0)
        val other = stage.small().single()
        assertEquals(14f, other.from.x, 0.1f)
        assertEquals(-3f, other.to.x)
        assertEquals(ends("you", left, "bob", right), other.ends)
        // Between the others there's nobody at its other end.
        assertEquals(ends("you", right, "you", right), stage(three, "bob", "robin", "you").small().single().ends)
    }

    @Test
    fun smallOnesAreTiedToEachOther() {
        val stage = stage(large, "bob", "robin", "you")
        val (first, last) = stage.small()
        assertEquals(258f, first.from.x)
        assertEquals(300f, first.to.x)
        assertEquals(ends("robin", right, "you", left), first.ends)
        assertEquals(386f, last.from.x)
        // From right to left as well.
        val other = large.copy(
            people = listOf(large.people[0], pane(PaneKind.SMALL, 142, 690, 58, 87), pane(PaneKind.SMALL, 14, 660, 86, 129)),
        )
        val turned = stage(other, "bob", "robin", "you").small()
        assertEquals(142f, turned[0].from.x)
        assertEquals(100f, turned[0].to.x)
        assertEquals(14f, turned[1].from.x)
        assertEquals(-3f, turned[1].to.x)
    }

    /** Your rope shakes from the edge when it's whoever fills the display who talks. */
    @Test
    fun theLineShakesFromWhereTheVoiceIs() {
        fun shares(loud: String): Pair<Float, Float> {
            val far = two.copy(people = two.people.dropLast(1) + pane(PaneKind.SMALL, 14, 100, 86, 129))
            val stage = stage(far, "bob", "you")
            // In the middle between two corners, so that the rope is long.
            stage.hold("you", Offset(100f, 100f))
            stage.run(1.0)
            stage.setLoud(loud, 1f)
            var near = 0f
            var beyond = 0f
            repeat(60) {
                stage.step(1 / 60f)
                val rope = stage.small().single()
                assertTrue((rope.point(0f) - rope.from).getDistance() < 0.01f)
                assertTrue((rope.point(1f) - rope.to).getDistance() < 0.01f)
                fun swing(from: Int, to: Int) = (from..to).maxOf { step ->
                    val part = step / 60f
                    (rope.point(part) - (rope.from + (rope.to - rope.from) * part + rope.sag * (4 * part * (1 - part)))).getDistance()
                }
                near = maxOf(near, swing(1, 20))
                beyond = maxOf(beyond, swing(40, 59))
            }
            return near to beyond
        }
        shares("you").let { (near, beyond) -> assertTrue("$near $beyond", near > beyond * 1.3f) }
        shares("bob").let { (near, beyond) -> assertTrue("$near $beyond", beyond > near * 1.3f) }
    }

    @Test
    fun youGoWithAFingerAndOnToTheCornerFromThere() {
        val stage = stage(two, "bob", "you")
        assertFalse(stage.held)
        stage.hold("you", Offset(100f, 200f))
        assertTrue(stage.held)
        assertTrue("it rests under a finger", stage.run(3.0))
        assertTrue("${stage.at("you")}", (stage.at("you").topLeft - Offset(100f, 200f)).getDistance() < 1)
        // The line hangs from the edge meanwhile, but not without end.
        val rope = stage.small().single()
        assertEquals(26f, stage.apply { hold("you", Offset(120f, 100f)); run(0.5) }.small().single().sag.y)
        assertTrue(rope.sag.y > 10)

        stage.release("you", Offset(-900f, 0f))
        assertFalse(stage.held)
        assertFalse("it never stops", stage.run(3.0))
        assertAt(Rect(300f, 660f, 386f, 789f), stage.at("you"))
        // Nobody holds it, so there's nothing to let go of.
        stage.release("you", Offset(5000f, 0f))
        stage.step(1 / 60f)
        assertAt(Rect(300f, 660f, 386f, 789f), stage.at("you"))
    }

    @Test
    fun aThrowCarriesYouAlong() {
        fun soon(speed: Offset): Offset {
            val stage = stage(two, "bob", "you")
            stage.hold("you", Offset(100f, 200f))
            stage.run(0.5)
            stage.release("you", speed)
            stage.step(1 / 60f)
            return stage.at("you").topLeft
        }
        val by = soon(Offset(-900f, 600f)) - soon(Offset.Zero)
        assertTrue("$by", by.x in -15f..-6f && by.y in 4f..10f)
    }

    /** They were on the line: that's where they begin. */
    @Test
    fun everybodyGoesOnFromWhereTheyWereShown() {
        val bob = Spot(Rect(155f, 200f, 245f, 290f), face = 72f, ring = 5f, round = 1f, corner = 15f)
        val you = Spot(Rect(305f, 560f, 375f, 665f), face = 29f, ring = 4f, round = 0f, corner = 16f)
        val stage = Stage(::straight)
        stage.set(display, who("bob", "robin", "you"), three, still = false, from = mapOf("bob" to bob, "you" to you))
        assertAt(bob.place, stage.at("bob"))
        assertEquals(mapOf("bob" to bob, "you" to you), stage.spots() - "robin")
        stage.pane("bob")!!.let {
            assertEquals("round", 45f, it.corner(0))
            assertFalse(it.large)
            assertEquals("they've been there all the while", 1f, it.there)
        }
        assertEquals("whoever wasn't shown comes", 0f, stage.pane("robin")!!.there)
        assertEquals("names and signs wait", 0f, stage.beside)

        // The ring opens, and gets thinner.
        val rounds = mutableListOf<Float>()
        repeat(20) {
            stage.step(1 / 60f)
            rounds += stage.pane("bob")!!.round
        }
        assertTrue("$rounds", rounds.zipWithNext().all { (a, b) -> b <= a } && rounds.any { it in 0.2f..0.8f })
        assertTrue(stage.pane("bob")!!.corner(0) < 20)

        stage.run(3.0)
        assertAt(Rect(0f, 0f, 400f, 396f), stage.at("bob"))
        stage.pane("bob")!!.let {
            assertTrue("nothing is left of the ring", it.large)
            assertEquals(0f, it.corner(0))
            assertEquals(120f, it.face)
        }
        stage.pane("you")!!.let {
            assertEquals(16f, it.corner(2))
            assertEquals(2.5f, it.ring)
            assertEquals(8f, it.lift)
        }
        assertEquals(1f, stage.beside)

        // Nobody begins anew whose picture is there already.
        stage.set(display, who("bob", "robin", "you"), three, still = false, from = mapOf("bob" to bob))
        assertAt(Rect(0f, 0f, 400f, 396f), stage.at("bob"))
        // Once they're shown elsewhere, they do.
        stage.clear()
        assertTrue(stage.spots().isEmpty())
        stage.set(display, who("bob", "robin", "you"), three, still = false, from = mapOf("bob" to bob))
        assertAt(bob.place, stage.at("bob"))
        // With movement switched off everybody is there at once.
        stage.clear()
        stage.set(display, who("bob", "robin", "you"), three, still = true, from = mapOf("bob" to bob))
        assertAt(Rect(0f, 0f, 400f, 396f), stage.at("bob"))
        assertEquals(1f, stage.beside)
    }

    /** Android turns all of the display then. */
    @Test
    fun withAPhoneThatHasBeenTurnedEverybodyIsInTheirPlace() {
        val stage = stage(three, "bob", "robin", "you")
        val beside = places(
            pane(PaneKind.FILLING, 0, 0, 396, 400), pane(PaneKind.FILLING, 404, 0, 396, 400), pane(PaneKind.SMALL, 700, 260, 86, 129),
            pieces = listOf(CallPiece(400.0, 0.0, 400.0, 400.0, listOf(0u, 1u), null)), strung = listOf(2u),
        )
        stage.set(Size(800f, 400f), who("bob", "robin", "you"), beside, false)
        assertAt(Rect(404f, 0f, 800f, 400f), stage.at("robin"))
        assertEquals("the line as well", 1f, stage.come)
        assertFalse("there's nothing left to do", stage.run(0.1))
        // When there's only less room below, they glide.
        val lower = beside.copy(people = beside.people.dropLast(1) + pane(PaneKind.SMALL, 700, 160, 86, 129))
        stage.set(Size(800f, 300f), who("bob", "robin", "you"), lower, false)
        assertAt(Rect(700f, 260f, 786f, 389f), stage.at("you"))
    }

    @Test
    fun nothingMovesWhenItMayNot() {
        val stage = stage(two, "bob", "you", still = true)
        stage.set(display, who("bob", "robin", "you"), three, true)
        assertAt(Rect(0f, 0f, 400f, 396f), stage.at("bob"))
        assertEquals(1f, stage.pane("robin")!!.there)
        assertEquals(1f, stage.come)
        // Who talks is only seen by the colour, at once.
        stage.setLoud("robin", 1f)
        val wire = stage.between().single()
        assertFalse(wire.shakes)
        assertEquals(0f, wire.swing(), 0.01f)
        assertEquals(ends("robin", 0f, "robin", 1f), wire.ends)
        assertEquals(1f, stage.loud(stage.pane("robin")!!))
        // Also when that's chosen in the middle of a word.
        val talks = stage(three, "bob", "robin", "you")
        talks.setLoud("robin", 1f)
        talks.run(0.3)
        talks.set(display, who("bob", "robin", "you"), three, true)
        assertFalse(talks.between().single().shakes)
    }

    @Test
    fun aVoiceIsThereAtOnceAndGoesSlowly() {
        val stage = stage(three, "bob", "robin", "you")
        val bob = stage.pane("bob")!!
        stage.setLoud("bob", 3f)
        stage.run(0.1)
        assertTrue("${bob.loud}", bob.loud in 0.9f..1f)
        stage.setLoud("bob", 0f)
        stage.run(0.1)
        assertTrue("${bob.loud}", bob.loud in 0.3f..0.6f)
        // Somebody who isn't there makes no trouble.
        stage.setLoud("kim", 1f)
    }
}
