package xyz.t3500000.tether.look

import org.junit.Assert.assertEquals
import org.junit.Test

/** A message that gets something under its words goes to its new place with those over it. */
class BelowTest {
    private val below = Below()

    @Test
    fun aReactionThatWasAlwaysThereMovesNothing() {
        below.high = 35
        assertEquals(0, below.leap(1080))
        assertEquals("laid out once more as it was", 0, below.leap(1080))
    }

    @Test
    fun oneThatComesOrGoesDoes() {
        assertEquals(0, below.leap(1080))
        below.high = 35
        assertEquals("up by its height", 35, below.leap(1080))
        assertEquals("only once", 0, below.leap(1080))
        below.high = 70
        assertEquals("a second row of them", 35, below.leap(1080))
        below.high = 0
        assertEquals("and down again", -70, below.leap(1080))
    }

    /** Turned sideways, everything is somewhere else anyway. */
    @Test
    fun anotherWidthMovesNothing() {
        below.high = 70
        below.leap(1080)
        below.high = 35
        assertEquals(0, below.leap(2400))
        assertEquals(0, below.leap(2400))
    }
}
