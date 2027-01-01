package xyz.t3500000.tether.look

import androidx.compose.ui.geometry.Offset
import kotlin.math.abs
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** How a piece of the line runs, and how it's cut into parts and put together again. */
class CourseTest {
    private val way = Course(Offset(0f, 0f), Offset(40f, 90f), Offset(150f, 120f), Offset(200f, 20f), leaves = 60f, comes = 110f)
    private val parts = (0..10).map { it / 10f }

    private fun near(wanted: Offset, there: Offset, off: Float = 0.05f) =
        assertTrue("$there and not $wanted", (wanted - there).getDistance() <= off)

    @Test
    fun aPartRunsWhereTheWholeDoes() {
        val part = way.part(0.3f, 0.8f)
        for (at in parts) near(way.at(0.3f + 0.5f * at), part.at(at))
        // There it leaves and comes the way it runs, and at the ends as it did.
        near(towards(part.leaves), way.way(0.3f).let { it / it.getDistance() }, 0.001f)
        near(towards(part.comes), way.way(0.8f).let { -it / it.getDistance() }, 0.001f)
        assertEquals(60f, way.part(0f, 0.8f).leaves)
        assertEquals(110f, way.part(0.3f, 1f).comes)
    }

    @Test
    fun itsPartsTogetherAreTheWholeAgain() {
        for (cut in listOf(0.2f, 0.5f, 0.85f)) {
            val whole = way.part(0f, cut).then(way.part(cut, 1f))
            for (at in parts) near(way.at(at), whole.at(at))
            assertEquals(way.leaves to way.comes, whole.leaves to whole.comes)
        }
    }

    @Test
    fun fromItsEndItRunsBack() {
        for (at in parts) near(way.at(1 - at), way.back().at(at))
        assertEquals(way.comes to way.leaves, way.back().let { it.leaves to it.comes })
    }

    @Test
    fun whatIsBesideItIsNearestToOnePointOfIt() {
        for (at in listOf(0.03f, 0.33f, 0.71f, 1f)) {
            val beside = way.way(at).let { Offset(-it.y, it.x) / it.getDistance() } * 9f
            assertEquals(at, way.nearest(way.at(at) + beside), 0.001f)
        }
        assertEquals(0f, way.nearest(Offset(-50f, -20f)))
    }

    @Test
    fun itComesOutOfAFaceAtItsEdge() {
        val face = way.at(0.4f)
        for (end in listOf(0f, 1f)) {
            val edge = way.edge(face, 22f, 0.4f, end)
            assertEquals(22f, (way.at(edge) - face).getDistance(), 0.1f)
            assertEquals(end > 0.4f, edge > 0.4f)
        }
        // Who it doesn't run through cuts nothing off.
        assertEquals(0.4f, way.edge(face + Offset(0f, 50f), 22f, 0.4f, 1f))
    }

    @Test
    fun aTurnIsTheShorterWayRound() {
        for ((turn, shorter) in listOf(10f to 10f, 350f to -10f, -350f to 10f, 190f to -170f, 720f to 0f)) assertTrue(abs(shortest(turn) - shorter) < 0.001f)
    }
}
