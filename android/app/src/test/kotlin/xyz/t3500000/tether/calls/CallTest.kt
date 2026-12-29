package xyz.t3500000.tether.calls

import org.junit.Assert.assertEquals
import org.junit.Test

class CallTest {
    /** The server names them in any order each time this phone joins. */
    @Test
    fun everybodyKeepsTheirPlace() {
        val came = mutableListOf<String>()
        fun order(vararg now: String) = inTheirOrder(now.toList(), came) { it }
        assertEquals(listOf("bob", "kim", "sam"), order("bob", "kim", "sam"))
        assertEquals(listOf("bob", "kim", "sam"), order("sam", "bob", "kim"))
        assertEquals(listOf("bob", "sam", "leo"), order("leo", "sam", "bob"))
        // Whoever comes back is where they were.
        assertEquals(listOf("bob", "kim", "sam", "leo"), order("leo", "sam", "bob", "kim"))
        assertEquals(emptyList<String>(), order())
        assertEquals(4, came.size)
    }

    /** Whatever happens to the connection: what goes out in the end is what somebody wanted last. */
    @Test
    fun whatIsSwitchedOffStaysOff() {
        fun sending(on: Boolean, out: Boolean? = null, aside: Boolean? = null, possible: Boolean = true) = toSend(on, out, aside, possible)
        // As long as all is well, it's switched, if there's anything to switch.
        assertEquals(Sending.SWITCH, sending(on = true, out = false))
        assertEquals(Sending.SWITCH, sending(on = false, out = true, aside = true))
        assertEquals(Sending.NOTHING, sending(on = true, out = true, aside = true))
        assertEquals(Sending.NOTHING, sending(on = false, out = false))
        // Also when only the server doesn't answer just now.
        assertEquals(Sending.SWITCH, sending(on = false, out = true, possible = false))
        // For the first time.
        assertEquals(Sending.SWITCH, sending(on = true))
        assertEquals(Sending.NOTHING, sending(on = false))
        // LiveKit connects anew. It would publish it again, or not.
        assertEquals(Sending.TELL_ASIDE, sending(on = false, aside = true, possible = false))
        assertEquals(Sending.TELL_ASIDE, sending(on = true, aside = false, possible = false))
        assertEquals(Sending.NOTHING, sending(on = true, aside = true, possible = false))
        assertEquals(Sending.NOTHING, sending(on = false, aside = false, possible = false))
        // It has never been there: that has to wait.
        assertEquals(Sending.NOTHING, sending(on = true, possible = false))
        assertEquals(Sending.NOTHING, sending(on = false, possible = false))
        // Just connected: LiveKit is about to publish it again by itself, and left out what was off.
        assertEquals(Sending.NOTHING, sending(on = true, aside = true))
        assertEquals(Sending.TELL_ASIDE, sending(on = false, aside = true))
        assertEquals(Sending.SWITCH, sending(on = true, aside = false))
    }
}
