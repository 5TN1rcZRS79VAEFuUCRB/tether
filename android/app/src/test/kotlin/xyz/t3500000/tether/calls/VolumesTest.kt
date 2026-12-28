package xyz.t3500000.tether.calls

import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Test

class VolumesTest {
    private fun now(identity: String, screen: Boolean = false) = Volumes.get(Volumes.levels.value, identity, screen)

    @After
    fun forget() {
        Volumes.levels.value = emptyMap()
    }

    @Test
    fun keptByPersonAndKind() {
        assertEquals(Volumes.NORMAL, now("alice:laptop"))
        Volumes.set("alice:laptop", true, 0.5f)
        assertEquals("her other devices too", 0.5f, now("alice:phone", screen = true))
        assertEquals("her voice is separate", Volumes.NORMAL, now("alice:phone"))
        Volumes.set("alice:laptop", false, 9f)
        assertEquals(Volumes.LOUDEST, now("alice:laptop"))
    }

    @Test
    fun asInEarlierCallsUnlessSetSince() {
        Volumes.set("bob:laptop", false, 0f)
        Volumes.recall(mapOf("bob" to 0.4, "bob/screen" to 1.4))
        assertEquals("silenced a moment ago", 0f, now("bob:laptop"))
        assertEquals(1.4f, now("bob:laptop", screen = true))
    }
}
