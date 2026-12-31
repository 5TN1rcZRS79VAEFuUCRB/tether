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

    /** ann shares her screen, and you're in between. */
    @Test
    fun aVoiceAndTheScreenGoTogether() {
        fun tile(key: String, name: String, sound: Boolean = false) = Tile(
            key, name, local = key == "you:phone", screen = key.endsWith(Tile.SCREEN), video = null, on = true, muted = false,
            undecryptable = false, sound = sound,
        )
        val ann = tile("ann:laptop", "ann")
        val screen = tile("ann:laptop/screen", "ann's screen", sound = true)
        val ben = tile("ben:phone", "ben")
        val silent = tile("cat:phone/screen", "cat's screen")
        val cat = tile("cat:phone", "cat")
        val there = listOf(tile("you:phone", "You"), ann, screen, ben, silent, cat)
        assertEquals("what was asked for comes first", listOf(ann, screen), Volumes.together(there, ann))
        assertEquals(listOf(screen, ann), Volumes.together(there, screen))
        assertEquals("a phone's screen sounds with its voice", listOf(cat), Volumes.together(there, silent))
        assertEquals(listOf(screen, ann, ben, cat), Volumes.together(there, screen, everybody = true))
        assertEquals(listOf("You", "ann", "ann", "ben", "cat", "cat"), there.map { it.owner })
    }

    @Test
    fun asInEarlierCallsUnlessSetSince() {
        Volumes.set("bob:laptop", false, 0f)
        Volumes.recall(mapOf("bob" to 0.4, "bob/screen" to 1.4))
        assertEquals("silenced a moment ago", 0f, now("bob:laptop"))
        assertEquals(1.4f, now("bob:laptop", screen = true))
    }
}
