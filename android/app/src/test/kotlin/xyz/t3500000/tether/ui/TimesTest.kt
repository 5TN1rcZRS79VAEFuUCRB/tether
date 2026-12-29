package xyz.t3500000.tether.ui

import androidx.compose.runtime.derivedStateOf
import java.util.Calendar
import java.util.TimeZone
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test

class TimesTest {
    private val zone = TimeZone.getDefault()

    @Before
    fun inChicago() = TimeZone.setDefault(TimeZone.getTimeZone("America/Chicago"))

    @After
    fun home() = TimeZone.setDefault(zone)

    private fun at(year: Int, month: Int, day: Int, hour: Int, minute: Int = 0): Long =
        Calendar.getInstance().apply { clear(); set(year, month - 1, day, hour, minute) }.timeInMillis

    @Test
    fun daysAreCountedByMidnights() {
        Today.look(at(2026, 12, 27, 0, 1), false)
        assertEquals(0, Today.since(at(2026, 12, 27, 23, 59)))
        assertEquals(1, Today.since(at(2026, 12, 26, 23, 59)))
        assertEquals(1, Today.since(at(2026, 12, 26, 0, 0)))
        assertEquals(7, Today.since(at(2026, 12, 20, 12)))
        assertEquals(-1, Today.since(at(2026, 12, 28, 0, 0)))
        // The nights the clocks change are an hour shorter or longer.
        Today.look(at(2026, 3, 8, 23, 30), false)
        assertEquals(1, Today.since(at(2026, 3, 7, 0, 10)))
        assertEquals(-1, Today.since(at(2026, 3, 9, 0, 10)))
        Today.look(at(2026, 11, 1, 23, 30), false)
        assertEquals(1, Today.since(at(2026, 10, 31, 0, 10)))
        assertEquals(-1, Today.since(at(2026, 11, 2, 0, 10)))
    }

    @Test
    fun howLongACallHasBeenGoingOn() {
        fun after(minutes: Long, seconds: Long = 0) = goingFor((minutes * 60 + seconds) * 1000)
        assertEquals("now", after(0))
        assertEquals("now", after(0, 59))
        assertEquals("1 min", after(1))
        assertEquals("59 min", after(59, 59))
        assertEquals("1 h", after(60))
        assertEquals("1 h 1 min", after(61))
        assertEquals("25 h 30 min", after(25 * 60 + 30))
    }

    @Test
    fun theYearIsTheOneThatIsNow() {
        Today.look(at(2027, 1, 1, 0, 1), false)
        assertTrue(Today.sameYear(at(2027, 12, 31, 23)))
        assertTrue(!Today.sameYear(at(2026, 12, 31, 23, 59)))
    }

    /** What's on the screen is only written anew if it knows that what it read has changed. */
    @Test
    fun anotherDayIsNoticed() {
        val message = at(2026, 12, 26, 22, 16)
        Today.look(at(2026, 12, 26, 23, 59), false)
        val days = derivedStateOf { Today.since(message) }
        val year = derivedStateOf { Today.sameYear(message) }
        assertEquals(0, days.value)
        assertTrue(year.value)
        Today.look(at(2026, 12, 27, 0, 0), false)
        assertEquals(1, days.value)
        Today.look(at(2027, 1, 1, 8), false)
        assertEquals(6, days.value)
        assertTrue(!year.value)
    }

    /** The same moment is another time elsewhere, and may be read on another kind of clock. */
    @Test
    fun anotherClockIsNoticed() {
        val message = at(2026, 12, 26, 22, 16)
        Today.look(message, false)
        var asked = 0
        val said = derivedStateOf { Today.clock(message).also { asked++ } }
        val here = said.value
        assertEquals(1, asked)
        TimeZone.setDefault(TimeZone.getTimeZone("Europe/Berlin"))
        Today.look(message, false)
        assertNotEquals(here, said.value)
        assertEquals(2, asked)
        Today.look(message, true)
        said.value
        assertEquals(3, asked)
        // Nothing changed: nothing is asked again.
        Today.look(message + 1, true)
        said.value
        assertEquals(3, asked)
    }

    @Test
    fun saysHowLongInWholeMinutes() {
        val minute = 60_000L
        assertEquals(null, minutesSoFar(0))
        assertEquals(null, minutesSoFar(minute - 1))
        assertEquals("1 minute", minutesSoFar(minute))
        assertEquals("1 minute", minutesSoFar(2 * minute - 1))
        assertEquals("59 minutes", minutesSoFar(59 * minute))
        assertEquals("1 hour", minutesSoFar(60 * minute + 30_000))
        assertEquals("1 hour 1 minute", minutesSoFar(61 * minute))
        assertEquals("25 hours 20 minutes", minutesSoFar((25 * 60 + 20) * minute))
    }
}
