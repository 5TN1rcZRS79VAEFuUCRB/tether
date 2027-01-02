package xyz.t3500000.tether.look

import kotlin.math.abs
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

private const val PICTURE = 8_333_333L

/** What plays and what's recorded, picture by picture. */
class AlongTest {
    /** A player that only knows in steps of 23 milliseconds where it is, and starts a little late. */
    private fun says(now: Long, speed: Float) = (((now / 1e6f - 90).coerceAtLeast(0f) * speed) / 23).toInt() * 23

    @Test
    fun goesOnEvenly() {
        for (speed in listOf(1f, 2f)) {
            val head = Playhead()
            head.goesTo(0)
            val start = 5_000_000_000L
            val seen = (0..600).map { at ->
                val now = at * PICTURE
                head.next(start + now, speed) { says(now, speed) }
            }
            val steps = seen.zipWithNext { a, b -> b - a }
            val even = PICTURE / 1e6f * speed
            assertTrue("it went back", steps.all { it >= 0 })
            assertTrue("it jumped", steps.all { it <= even * 2.01f })
            // Once it's under way, no step is much longer or shorter than the others.
            steps.drop(120).forEach { assertEquals(even, it, even * 0.25f) }
            assertEquals(says(600 * PICTURE, speed).toFloat(), seen.last(), 40f * speed)
        }
    }

    @Test
    fun startsWhereItWasLeftAndWaits() {
        val head = Playhead()
        head.goesTo(4000)
        // It doesn't play yet: nothing moves, however long that takes.
        var now = 9_000_000_000L
        repeat(60) {
            now += PICTURE
            assertEquals(4000f, head.next(now, 1f) { 4000 }, 0f)
        }
        // Out of sight for a while, it's just there again.
        now += 800_000_000
        assertEquals(4800f, head.next(now, 1f) { 4800 }, 0f)
        // Elsewhere, as far as it knows nothing about that: there at once. Along makes that gentle.
        now += 110_000_000
        assertEquals(20_000f, head.next(now, 1f) { 20_000 }, 0f)
    }

    @Test
    fun aRecordingComesInLittleByLittle() {
        val lately = Lately()
        val said = mutableListOf<Float>()
        var asked = 0
        val start = 7_000_000_000L
        for (at in 0..480) lately.next(start + at * PICTURE) { (asked++ % 2).toFloat() }.also { said += lately.level(0) }
        // It's asked every 80 milliseconds, whatever the pictures do.
        assertEquals((480 * PICTURE / 80_000_000).toInt() + 1, asked)
        // From all to nothing and back: each picture goes a tenth of it, and never stands still for two.
        val steps = said.drop(10).zipWithNext { a, b -> abs(b - a) }
        assertTrue(steps.all { it < 0.11f })
        assertTrue(steps.zipWithNext().all { (a, b) -> a + b > 0.05f })
    }
}
