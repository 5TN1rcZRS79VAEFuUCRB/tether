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
}
