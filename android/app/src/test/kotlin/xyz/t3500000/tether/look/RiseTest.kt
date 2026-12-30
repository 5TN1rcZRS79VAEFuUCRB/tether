package xyz.t3500000.tether.look

import androidx.compose.runtime.MonotonicFrameClock
import java.util.concurrent.CancellationException
import kotlin.math.abs
import kotlin.math.min
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** How a call comes up over everything, and goes down again. */
class RiseTest {
    /** A screen that shows a picture after so many milliseconds each, the last of them again and again. */
    private class Screen(private val rise: Rise<String>, private vararg val takes: Int, private val most: Int = 1000) : MonotonicFrameClock {
        /** How much of it there was in each, and whether it covered everything. */
        val seen = mutableListOf<Pair<Float, Boolean>>()
        private var now = 0

        override suspend fun <R> withFrameNanos(onFrame: (frameTimeNanos: Long) -> R): R {
            if (seen.size == most) throw CancellationException("Something else came.")
            now += takes[min(seen.size, takes.lastIndex)]
            return onFrame(now * 1_000_000L).also { seen += rise.part to rise.covers }
        }
    }

    private fun Rise<String>.show(vararg takes: Int, most: Int = 1000) = Screen(this, *takes, most = most).also { screen ->
        runCatching { runBlocking { withContext(screen) { run() } } }
    }.seen

    private fun List<Pair<Float, Boolean>>.leap() = zipWithNext { (one, _), (two, _) -> abs(two - one) }.max()

    @Test
    fun aCallComesUpAndGoesDownAgain() {
        val rise = Rise<String>(null)
        rise.go("call", still = false)
        assertEquals("it's drawn below the screen first", 0f, rise.part)
        val came = rise.show(8)
        assertTrue("never back", came.zipWithNext().all { (one, two) -> two.first >= one.first })
        assertTrue("most of it in a third of a second", came[330 / 8].first > 0.97f)
        assertEquals(1f, rise.part)
        rise.go(null, still = false)
        assertEquals("it's still to be seen on its way", "call", rise.page)
        val went = rise.show(8)
        assertTrue("never back", went.zipWithNext().all { (one, two) -> two.first <= one.first })
        assertTrue("most of it in a third of a second", went[330 / 8].first < 0.03f)
        assertNull("then it's gone", rise.page)
    }

    /** If the bar went before the call is over it, everything under it would jump up while that's to be seen. */
    @Test
    fun whatsUnderItChangesOnlyOutOfSight() {
        val rise = Rise<String>(null)
        rise.go("call", still = false)
        assertFalse(rise.show(8).any { it.second })
        assertTrue("now it's over everything", rise.covers)
        rise.go(null, still = false)
        assertFalse("from its first moment on there's something to be seen again", rise.covers)
        assertFalse(rise.show(8).any { it.second })
    }

    @Test
    fun itTurnsRoundOnTheWay() {
        val rise = Rise<String>(null)
        rise.go("call", still = false)
        rise.show(8, most = 12)
        val at = rise.part
        assertTrue("$at", at in 0.2f..0.8f)
        rise.go(null, still = false)
        val seen = rise.show(8)
        assertTrue("it goes on from where it was", abs(seen.first().first - at) < 0.08f)
        assertTrue("without a leap: ${seen.leap()}", seen.leap() < 0.1f)
        assertNull(rise.page)
    }

    @Test
    fun aPictureThatComesLateIsNoLeap() {
        val rise = Rise<String>(null)
        rise.go("call", still = false)
        val seen = rise.show(120, 60, 8, 8, 8, 8, 90, 8)
        assertTrue("${seen.leap()}", seen.leap() < 0.19f)
        assertEquals("nothing moves before it's drawn", 0f, seen[1].first)
    }

    /** Somebody calls, and it's answered: that's the same page to whoever sees it. */
    @Test
    fun anotherTakesItsPlaceWhereItIs() {
        val rise = Rise<String>("ringing")
        assertTrue("Tether was opened by it, and it's there", rise.covers)
        rise.go("call", still = false)
        assertEquals("call", rise.page)
        assertEquals(1f, rise.part)
        assertTrue(rise.covers)
    }

    @Test
    fun withoutMotionItsThereAtOnce() {
        val rise = Rise<String>(null)
        rise.go("call", still = true)
        assertEquals(1f, rise.part)
        assertTrue(rise.covers)
        rise.go(null, still = true)
        assertNull(rise.page)
        assertFalse(rise.covers)
    }
}
