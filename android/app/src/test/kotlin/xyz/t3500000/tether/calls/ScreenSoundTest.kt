package xyz.t3500000.tether.calls

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ScreenSoundTest {
    private val reserve = Reserve()
    private var came = 0
    private var went = 0
    private var missed = 0

    /** Every sample tells which one it is. */
    private fun comes(count: Int) {
        reserve.put(ShortArray(count + 7) { ((came + it) % 30_000).toShort() }, count)
        came += count
    }

    /** 10 ms go out, or nothing. */
    private fun goes(): Boolean {
        val sound = reserve.take(480) ?: return false
        missed += (sound[0].toInt() - went % 30_000 + 30_000) % 30_000
        for (at in 0 until 480) assertEquals(((sound[0].toInt() + at) % 30_000).toFloat(), sound[at], 0f)
        went = came - (came - sound[0].toInt() - 480).mod(30_000)
        return true
    }

    @Test
    fun whatComesInLumpsGoesOutEvenly() {
        assertNull(reserve.take(480))
        // 20 ms at a time, every third of them 10 ms late.
        var began = -1
        for (turn in 0 until 3_000) {
            if (turn % 6 in listOf(0, 2, 5)) comes(960)
            val goes = goes()
            if (goes && began < 0) began = turn
            if (began >= 0) assertTrue("nothing at $turn", goes)
        }
        assertTrue("it began at $began", began in 1..5)
        assertEquals("nothing is left out", 0, missed)
        assertTrue("it's ${came - went} late", came - went <= 5 * 480)
    }

    @Test
    fun afterAGapMoreIsKept() {
        var gaps = 0
        var before = true
        for (turn in 0 until 20_000) {
            // Every five seconds, 70 ms come late.
            if (turn % 500 !in 1..7) comes(480)
            if (turn % 500 == 7) repeat(7) { comes(480) }
            val goes = goes()
            if (before && !goes) gaps++
            before = goes
        }
        assertTrue("$gaps gaps", gaps in 1..8)
    }

    @Test
    fun whatPilesUpIsLetGo() {
        for (turn in 0 until 6_000) {
            // The microphone stood still for half a second, and later for a tenth of one.
            if (turn == 1_000) comes(24_000)
            if (turn == 3_000) comes(4_800)
            if (turn % 6 in listOf(0, 2, 5)) comes(960)
            val goes = goes()
            if (turn > 10) assertTrue("nothing at $turn", goes)
            assertTrue("it's ${came - went} late at $turn", came - went <= 9_600)
            if (turn in listOf(999, 2_999, 5_999)) assertTrue("it's ${came - went} late at $turn", came - went <= 6 * 480)
        }
        assertTrue("$missed", missed in 24_000..28_800)
    }

    @Test
    fun whenNothingComesNothingGoesOut() {
        repeat(10) { comes(480) }
        var count = 0
        repeat(100) { if (goes()) count++ }
        assertEquals(10, count)
        // And it goes on when there's something again, though what's kept has its limit.
        repeat(1_000) {
            repeat(12) { comes(480) }
            repeat(100) { goes() }
        }
        assertEquals(came, went)
    }
}
