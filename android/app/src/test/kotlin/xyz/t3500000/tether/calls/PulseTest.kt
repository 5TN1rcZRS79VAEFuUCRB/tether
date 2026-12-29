package xyz.t3500000.tether.calls

import org.junit.Assert.assertEquals
import org.junit.Test

class PulseTest {
    private var now = 5_000_000L
    private val pulse = Pulse(now)
    private var heard = 0L

    /** After how many seconds it's quiet, and gone, if that happens within [seconds]. It's looked at every half second. */
    private fun after(seconds: Int, connected: Boolean = true, everything: Boolean = true, comes: Long? = 1): Pair<Double?, Double?> {
        var quiet: Double? = null
        var gone: Double? = null
        for (look in 1..2 * seconds) {
            now += 500
            comes?.let { heard += it }
            pulse.look(connected, heard.takeIf { comes != null }, everything, now)
            if (pulse.quiet) quiet = quiet ?: (look / 2.0)
            if (pulse.gone) gone = gone ?: (look / 2.0)
        }
        return quiet to gone
    }

    private val fine = null to null

    @Test
    fun aSilentCallIsAliveAsLongAsTheServerAnswers() {
        assertEquals(fine, after(600))
    }

    @Test
    fun withoutAnAnswerItsGone() {
        after(60)
        assertEquals(3.0 to 10.0, after(30, comes = 0))
        // The server can be reached again.
        assertEquals(fine, after(30))
        assertEquals(3.0 to 10.0, after(30, comes = 0))
    }

    @Test
    fun alsoIfNothingIsCountedAnyMore() {
        assertEquals(3.0 to 10.0, after(30, comes = null))
        after(1)
        assertEquals(3.0 to 10.0, after(30, comes = null))
    }

    @Test
    fun whenWebRtcForgetsAWayThatIsNoSignOfLife() {
        after(60)
        assertEquals(3.0 to null, after(4, comes = 0))
        heard = 7
        assertEquals("it's been quiet for four seconds already", 0.5 to 6.0, after(20, comes = 0))
    }

    @Test
    fun aNewConnectionCountsFromTheBeginning() {
        after(600)
        assertEquals(fine, after(30, connected = false, comes = 0))
        heard = 0
        assertEquals(fine, after(30))
    }

    @Test
    fun asLongAsLiveKitKnowsItselfItGetsTime() {
        assertEquals(fine, after(60, connected = false, everything = false, comes = 0))
        assertEquals(3.0 to 10.0, after(30, comes = 0))
    }

    @Test
    fun whatShouldGoOutHasToWithinAWhile() {
        assertEquals(fine, after(9, everything = false))
        after(60)
        assertEquals("others are still heard", null to 10.0, after(30, everything = false))
    }

    @Test
    fun aShortGapIsNothing() {
        repeat(20) {
            assertEquals(fine, after(2, comes = 0))
            assertEquals(fine, after(1))
        }
    }
}
