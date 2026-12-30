package xyz.t3500000.tether.look

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** Where one writes gets higher and lower little by little, and not before what's over it goes the other way. */
class EasedTest {
    private val height = Height()

    @Test
    fun whatIsThereFromTheStartHasItsHeightAtOnce() {
        assertFalse(height.wants(300))
        assertEquals(300, height.shown)
        assertFalse(height.moves)
        assertFalse("laid out once more as it was", height.wants(300))
    }

    @Test
    fun anotherLineIsOnItsWayFromWhereItWas() {
        height.wants(100)
        assertTrue(height.wants(160))
        assertEquals("not from one picture to the next", 100, height.shown)
        assertTrue(height.moves)
        assertFalse("it has set out already", height.wants(160))
        height.high = 130f
        assertTrue("one more on the way", height.wants(220))
        assertEquals(130, height.shown)
        height.high = 220f
        assertFalse(height.moves)
    }

    @Test
    fun itStaysHighUntilTheMessageIsInTheChat() {
        height.wants(220)
        assertFalse(height.wants(100, waits = true))
        assertEquals(220, height.shown)
        assertFalse("still not", height.wants(100, waits = true))
        assertTrue("now it is", height.wants(100, waits = false))
        assertEquals(100, height.goal)
    }

    @Test
    fun meanwhileItMayGetHigher() {
        height.wants(100)
        assertTrue(height.wants(160, waits = true))
        assertEquals(160, height.goal)
    }

    /** What's in it moves by itself: doing it twice would be late twice. */
    @Test
    fun itFollowsWhatMovesByItself() {
        height.wants(100)
        for (high in listOf(104, 113, 131)) {
            assertFalse(height.wants(high, follows = true))
            assertEquals(high, height.shown)
        }
        assertTrue("that comes in its place", height.wants(300))
        height.high = 170f
        assertTrue("on its way it doesn't leap there", height.wants(310, follows = true))
        assertEquals(170, height.shown)
        height.high = 310f
        assertFalse(height.wants(330, follows = true))
        assertEquals(330, height.shown)
    }

    /** A very long message and the box it's changed in: thousands of lines would rush past. */
    @Test
    fun whatIsTooFarIsThereAtOnce() {
        height.wants(20_000, most = 1000)
        assertFalse(height.wants(900, most = 1000))
        assertEquals(900, height.shown)
        assertFalse(height.moves)
        assertTrue("as far as that it goes", height.wants(1900, most = 1000))
        assertEquals(900, height.shown)
        assertFalse("from where it is by then", height.wants(1901, most = 1000))
        assertEquals(1901, height.shown)
        assertFalse(height.wants(20_000, most = 1000))
        assertEquals(20_000, height.shown)
    }

    @Test
    fun whereNothingMovesItIsThereAtOnce() {
        height.wants(100)
        height.wants(220)
        height.speed = 900f
        height.at(220)
        assertEquals(220, height.shown)
        assertFalse(height.moves)
        assertEquals(0f, height.speed)
    }
}
