package xyz.t3500000.tether.look

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** All of a chat goes up when something new is said in it. How far its words are from its end, from the newest on. */
class ClimbTest {
    private val before = mapOf<Any, Float>("c" to 40f, "b" to 90f, "a" to 160f)

    @Test
    fun goesUpByAsMuchAsWhatWasThere() {
        val now = listOf("d" to 40f, "c" to 90f, "b" to 140f, "a" to 210f)
        assertEquals(50f, Climb.climbed(before, now))
        assertEquals("all of it together", emptyList<Any>(), Climb.apart(before, now))
        // Two at once.
        assertEquals(110f, Climb.climbed(before, listOf("e" to 40f, "d" to 100f, "c" to 150f)))
    }

    /** Something between them comes or goes: a day, what somebody thinks of one. They go to their places on the way. */
    @Test
    fun someComeCloserOnTheWay() {
        val now = listOf("d" to 40f, "c" to 90f, "b" to 120f, "a" to 190f)
        assertEquals(50f, Climb.climbed(before, now))
        assertEquals(listOf("b" to -20f, "a" to -20f), Climb.apart(before, now))
    }

    /** One that was late in coming stands between them. It comes along with the one under it. */
    @Test
    fun whatIsNewBetweenThemComesAlong() {
        val now = listOf("d" to 40f, "c" to 90f, "b" to 150f, "late" to 200f, "a" to 270f)
        assertEquals(listOf("b" to 10f, "late" to 10f, "a" to 60f), Climb.apart(before, now))
    }

    @Test
    fun goesAsFarAsItCanWhenNothingWasThere() {
        assertEquals(Float.MAX_VALUE, Climb.climbed(before, listOf("e" to 40f, "d" to 900f)))
    }

    /** That somebody writes stands under all messages, and mustn't be in the way of the next. */
    @Test
    fun whatStaysAtTheEndMakesWay() {
        val way = Glide(100f)
        var aside = 1f
        val seen = mutableListOf<Triple<Float, Float, Float>>()
        while (way.away > 0.5f) {
            way.step(Climb.QUICK, 1 / 120f)
            aside = Climb.aside(aside, 1 / 120f, way.away / 100)
            seen += Triple((seen.size + 1) / 120f, way.away, aside)
        }
        assertTrue("it's gone at once", seen.first { it.third == 0f }.first < 0.1f)
        assertTrue("as long as something passes", seen.filter { it.first > 0.1f && it.second > 10 }.all { it.third == 0f })
        assertEquals("and there again in the end", 1f, seen.last().third)
        assertTrue("never from one picture to the next", seen.zipWithNext { one, two -> kotlin.math.abs(one.third - two.third) }.max() < 0.2f)
    }
}
