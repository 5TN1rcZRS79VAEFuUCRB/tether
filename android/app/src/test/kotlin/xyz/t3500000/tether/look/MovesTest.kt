package xyz.t3500000.tether.look

import androidx.compose.runtime.MonotonicFrameClock
import java.util.concurrent.CancellationException
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** How far something goes from one picture to the next. */
class MovesTest {
    /** It goes on by as much as there's time, and never arrives. */
    private class Walk(override val held: Boolean = false) : Moves() {
        var way = 0f

        override fun step(passed: Float): Boolean {
            way += passed
            return true
        }
    }

    /** How far it went in each picture, the next of which comes after so many milliseconds. */
    private fun Walk.show(takes: List<Int>): List<Float> {
        val ways = mutableListOf<Float>()
        val screen = object : MonotonicFrameClock {
            private var now = 1_000_000_000L

            override suspend fun <R> withFrameNanos(onFrame: (frameTimeNanos: Long) -> R): R {
                now += (takes.getOrNull(ways.size) ?: throw CancellationException("That's all.")) * 1_000_000L
                val before = way
                return onFrame(now).also { ways += way - before }
            }
        }
        runCatching { runBlocking { withContext(screen) { move() } } }
        return ways
    }

    @Test
    fun itKeepsTimeOnAnyScreen() {
        for (each in listOf(8, 11, 16, 33)) {
            val ways = Walk().show(List(40) { each })
            assertEquals("a picture every $each ms", 20 * each / 1000f, ways.takeLast(20).sum(), 0.0005f)
        }
        val held = Walk(held = true).show(List(40) { 8 })
        assertTrue("$held: a finger is on it, and it's there in each", held.all { it > 0.0079f })
        // Two at the same moment: it doesn't stand still from then on.
        assertEquals(0.008f, Walk(held = true).show(listOf(8, 8, 0, 8, 8)).last(), 0.0001f)
    }

    /** Nobody swings round to where they are on a phone that's held sideways now: they're just there. */
    @Test
    fun itKnowsWhenThePhoneIsTurned() {
        val motion = Motion(Line(thick = 5f, slack = 1.1f), sways = 0f, lasts = 0f)
        assertEquals(listOf(false, false, true, false, true), listOf(400, 400, 800, 800, 400).map(motion::turned))
    }

    /** The picture in which a lot is new takes long. Nothing is twice as far on its way in the next one. */
    @Test
    fun afterASlowPictureNothingJumps() {
        val ways = Walk().show(List(5) { 16 } + listOf(200) + List(10) { 16 })
        assertEquals(16, ways.size)
        assertTrue("$ways", ways.zipWithNext().all { (one, next) -> next <= one * 1.26f })
        assertEquals("and then it goes on as ever", 0.016f, ways.last(), 0.0001f)
    }
}
